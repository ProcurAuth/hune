// SPDX-License-Identifier: MIT OR Apache-2.0
//! Connection settings, TLS and the pool of the PostgreSQL backend (5.23).

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use deadpool_postgres::{Hook, HookError, Manager, ManagerConfig, Pool, PoolError, RecyclingMethod, Runtime};
use rustls::pki_types::CertificateDer;
use rustls::pki_types::pem::PemObject;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_postgres::config::{ChannelBinding, SslMode, TargetSessionAttrs};
use tokio_postgres::tls::MakeTlsConnect;
use tokio_postgres::{Config, NoTls};
use tokio_postgres_rustls::MakeRustlsConnect;

use super::{PgOpenError, PgOpenErrorKind};

/// The TLS mode of the connection (5.23, items 3 and 4).
#[derive(Clone, PartialEq, Eq)]
pub enum PgSslMode {
    /// Plain TCP.
    Disable,
    /// TLS 1.2 or 1.3. The root store holds only the certificates of `ca_pem`. The server
    /// certificate MUST hold `server_name`.
    VerifyFull {
        /// The content of the PEM file `storage.postgres.tls.ca_file`.
        ca_pem: Vec<u8>,
        /// The name that the certificate must hold (`storage.postgres.tls.server_name`).
        server_name: String,
    },
}

impl fmt::Debug for PgSslMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PgSslMode::Disable => f.write_str("Disable"),
            PgSslMode::VerifyFull { ca_pem, server_name } => {
                write!(f, "VerifyFull {{ ca_pem: {} bytes, server_name: {server_name:?} }}", ca_pem.len())
            }
        }
    }
}

/// The options of the PostgreSQL backend (13.10, block `storage.postgres`).
#[derive(Clone)]
pub struct PgOptions {
    /// `storage.postgres.host`.
    pub host: String,
    /// `storage.postgres.port`.
    pub port: u16,
    /// `storage.postgres.database`.
    pub database: String,
    /// `storage.postgres.user`.
    pub user: String,
    /// The password, read from `password_env` or `password_file` by the caller. `None` sends none.
    pub password: Option<String>,
    /// `storage.postgres.sslmode` with the CA bytes and the server name.
    pub sslmode: PgSslMode,
    /// `storage.postgres.max_connections`: the size of the pool.
    pub max_connections: usize,
    /// `storage.postgres.connect_timeout`.
    pub connect_timeout: Duration,
    /// `storage.postgres.statement_timeout`. It also bounds the wait for a pooled connection.
    pub statement_timeout: Duration,
    /// `storage.postgres.poll_interval`.
    pub poll_interval: Duration,
    /// `storage.postgres.history_keep`.
    pub history_keep: u32,
    /// `true` for `serve`: the start checks include step 6 of 5.29 (the role).
    pub check_role: bool,
    /// `true` when the owner role of the block is this role: one role does the schema work and the service (5.25,
    /// item 2). The check of step 6 of 5.29 then lets the role own the Hune tables.
    pub shared_owner: bool,
}

impl fmt::Debug for PgOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PgOptions")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("database", &self.database)
            .field("user", &self.user)
            .field("password", &self.password.as_ref().map(|_| "<hidden>"))
            .field("sslmode", &self.sslmode)
            .field("max_connections", &self.max_connections)
            .field("connect_timeout", &self.connect_timeout)
            .field("statement_timeout", &self.statement_timeout)
            .field("poll_interval", &self.poll_interval)
            .field("history_keep", &self.history_keep)
            .field("check_role", &self.check_role)
            .field("shared_owner", &self.shared_owner)
            .finish()
    }
}

/// A TLS connector that always checks one server name, whatever host the client dials.
/// So `host` can be an address or a service name while the certificate holds `server_name`.
#[derive(Clone)]
pub(crate) struct FixedNameTls {
    inner: MakeRustlsConnect,
    name: String,
}

impl<S> MakeTlsConnect<S> for FixedNameTls
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    type Stream = <MakeRustlsConnect as MakeTlsConnect<S>>::Stream;
    type TlsConnect = <MakeRustlsConnect as MakeTlsConnect<S>>::TlsConnect;
    type Error = <MakeRustlsConnect as MakeTlsConnect<S>>::Error;

    fn make_tls_connect(&mut self, _domain: &str) -> Result<Self::TlsConnect, Self::Error> {
        <MakeRustlsConnect as MakeTlsConnect<S>>::make_tls_connect(&mut self.inner, &self.name)
    }
}

/// The TLS setting of a backend, built one time.
#[derive(Clone)]
pub(crate) enum Tls {
    None,
    Rustls(FixedNameTls),
}

/// The TCP keepalive of each connection (5.23): the first probe after 10 s with no traffic, then one probe each 5 s,
/// and the end of the connection after 3 probes with no answer.
pub(crate) const KEEPALIVE_IDLE: Duration = Duration::from_secs(10);
pub(crate) const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(5);
pub(crate) const KEEPALIVE_RETRIES: u32 = 3;
/// `TCP_USER_TIMEOUT` of each connection (5.23): the end of the connection when sent data has no acknowledgement for
/// 10 s.
pub(crate) const TCP_USER_TIMEOUT: Duration = Duration::from_secs(10);

fn config_error(message: String) -> PgOpenError {
    PgOpenError { kind: PgOpenErrorKind::Permanent, message }
}

/// Builds the rustls client configuration of R6. It uses the ring provider and TLS 1.2 and 1.3.
/// The root store holds only the certificates of the configured PEM bytes. It never reads the system roots.
pub(crate) fn build_tls(mode: &PgSslMode) -> Result<Tls, PgOpenError> {
    let PgSslMode::VerifyFull { ca_pem, server_name } = mode else { return Ok(Tls::None) };
    let mut roots = rustls::RootCertStore::empty();
    let mut count = 0usize;
    for item in CertificateDer::pem_slice_iter(ca_pem) {
        let cert =
            item.map_err(|e| config_error(format!("storage.postgres.tls.ca_file: not a PEM certificate: {e}")))?;
        roots
            .add(cert)
            .map_err(|e| config_error(format!("storage.postgres.tls.ca_file: a certificate is not usable: {e}")))?;
        count += 1;
    }
    if count == 0 {
        return Err(config_error("storage.postgres.tls.ca_file: the file holds no certificate".to_owned()));
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS12, &rustls::version::TLS13])
        .map_err(|e| config_error(format!("storage.postgres: TLS versions: {e}")))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Tls::Rustls(FixedNameTls { inner: MakeRustlsConnect::new(config), name: server_name.clone() }))
}

/// The parts of a connection that differ between the pool and the owner session.
struct Target<'a> {
    host: &'a str,
    port: u16,
    database: &'a str,
    user: &'a str,
    password: Option<&'a str>,
    connect_timeout: Duration,
    attrs: TargetSessionAttrs,
}

fn config_of(t: &Target<'_>, sslmode: &PgSslMode, binding: ChannelBinding) -> Config {
    let mut c = Config::new();
    c.host(t.host);
    c.port(t.port);
    c.dbname(t.database);
    c.user(t.user);
    if let Some(p) = t.password {
        c.password(p);
    }
    c.application_name("hune");
    c.connect_timeout(t.connect_timeout);
    c.keepalives(true);
    c.keepalives_idle(KEEPALIVE_IDLE);
    c.keepalives_interval(KEEPALIVE_INTERVAL);
    c.keepalives_retries(KEEPALIVE_RETRIES);
    c.tcp_user_timeout(TCP_USER_TIMEOUT);
    c.target_session_attrs(t.attrs);
    c.ssl_mode(match sslmode {
        PgSslMode::Disable => SslMode::Disable,
        PgSslMode::VerifyFull { .. } => SslMode::Require,
    });
    // With TLS, `binding` tells if the SCRAM exchange must be tied to the TLS session. Without TLS there is nothing
    // to tie it to.
    if matches!(sslmode, PgSslMode::VerifyFull { .. }) {
        c.channel_binding(binding);
    }
    c
}

/// Builds the `tokio-postgres` configuration of 5.23.
///
/// The settings: `application_name` `hune`, `target_session_attrs` `read-write`, the connect
/// timeout, TCP keepalive (idle 10 s, interval 5 s, 3 probes) and `tcp_user_timeout` 10 s. With TLS, the channel
/// binding is `prefer`: the pool can go through a pooler in session mode, and such a pooler never offers
/// `SCRAM-SHA-256-PLUS`. The server certificate check of `verify-full` still holds.
pub(crate) fn build_config(opts: &PgOptions) -> Config {
    let target = Target {
        host: &opts.host,
        port: opts.port,
        database: &opts.database,
        user: &opts.user,
        password: opts.password.as_deref(),
        connect_timeout: opts.connect_timeout,
        attrs: TargetSessionAttrs::ReadWrite,
    };
    config_of(&target, &opts.sslmode, ChannelBinding::Prefer)
}

/// The configuration of the owner session. It takes any node, so that the schema work can name a
/// standby in its own message. The database, the TLS settings and the connect timeout are those of `app`. With TLS, the
/// channel binding is `require`: the owner session always goes direct to PostgreSQL, and a server that offers no
/// channel binding is refused.
pub(super) fn build_owner_config(app: &PgOptions, owner: &super::PgOwnerOptions) -> Config {
    let target = Target {
        host: &owner.host,
        port: owner.port,
        database: &app.database,
        user: &owner.user,
        password: owner.password.as_deref(),
        connect_timeout: app.connect_timeout,
        attrs: TargetSessionAttrs::Any,
    };
    config_of(&target, &app.sslmode, ChannelBinding::Require)
}

/// The batch that each new connection receives (5.23, item 1).
pub(crate) fn session_batch(opts: &PgOptions) -> String {
    let ms = opts.statement_timeout.as_millis().max(1);
    format!(
        "SET statement_timeout = {ms}; SET idle_in_transaction_session_timeout = {ms}; \
         SET search_path = public; SET timezone = 'UTC'"
    )
}

/// Builds the pool. It sends nothing on the network.
pub(crate) fn build_pool(opts: &PgOptions, tls: &Tls) -> Result<Pool, PgOpenError> {
    let cfg = build_config(opts);
    let mgr_cfg = ManagerConfig { recycling_method: RecyclingMethod::Fast };
    let manager = match tls {
        Tls::None => Manager::from_config(cfg, NoTls, mgr_cfg),
        Tls::Rustls(t) => Manager::from_config(cfg, t.clone(), mgr_cfg),
    };
    let batch = session_batch(opts);
    Pool::builder(manager)
        .max_size(opts.max_connections.max(1))
        .wait_timeout(Some(opts.statement_timeout))
        .create_timeout(Some(opts.connect_timeout))
        .runtime(Runtime::Tokio1)
        .post_create(Hook::async_fn(move |client, _| {
            let batch = batch.clone();
            Box::pin(async move { client.batch_execute(&batch).await.map_err(HookError::Backend) })
        }))
        .build()
        .map_err(|e| config_error(format!("storage.postgres: the pool cannot be built: {e}")))
}

/// One direct session, outside the pool. The connection task stops on drop.
pub(crate) struct Direct {
    pub client: tokio_postgres::Client,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Direct {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// The batch of the owner session: a fixed search path, `row_security = off` (a statement that a row level security
/// policy would change fails, so no policy of a foreign role runs as the owner role), the timeouts of the schema
/// work, and the settings that
/// make the server end a dead session quickly. The owner session never idles on purpose, so
/// `idle_in_transaction_session_timeout` is the connect timeout. The server settings repeat the keepalive values
/// of the client (5.23), and `client_connection_check_interval` lets a backend that waits for a lock notice a
/// closed client connection.
fn owner_session_batch(app: &PgOptions, owner: &super::PgOwnerOptions) -> String {
    let statement = owner.statement_timeout.as_millis().max(1);
    let lock = owner.lock_timeout.as_millis().max(1);
    let idle = app.connect_timeout.as_millis().max(1);
    format!(
        "SET search_path = pg_catalog, pg_temp; SET row_security = off; SET statement_timeout = {statement}; \
         SET lock_timeout = {lock}; SET idle_in_transaction_session_timeout = {idle}; SET timezone = 'UTC'; \
         SET client_connection_check_interval = 1000; SET tcp_keepalives_idle = 10; SET tcp_keepalives_interval = 5; \
         SET tcp_keepalives_count = 3; SET tcp_user_timeout = 10000"
    )
}

/// The statement that removes the transaction timeout of the role, for a server that has the setting (PostgreSQL 17
/// and later). A server before 17 has no such setting, so the statement does nothing there.
const OWNER_TRANSACTION_TIMEOUT: &str = "SELECT pg_catalog.set_config('transaction_timeout', '0', false) \
     WHERE pg_catalog.current_setting('server_version_num')::integer >= 170000";

/// Opens the direct session of the owner role and sends the session batch.
pub(crate) async fn connect_owner(
    app: &PgOptions,
    owner: &super::PgOwnerOptions,
    tls: &Tls,
) -> Result<Direct, tokio_postgres::Error> {
    let cfg = build_owner_config(app, owner);
    let (client, task) = match tls {
        Tls::None => {
            let (client, conn) = cfg.connect(NoTls).await?;
            (client, tokio::spawn(async move { drop(conn.await) }))
        }
        Tls::Rustls(t) => {
            let (client, conn) = cfg.connect(t.clone()).await?;
            (client, tokio::spawn(async move { drop(conn.await) }))
        }
    };
    let direct = Direct { client, task };
    direct.client.batch_execute(&owner_session_batch(app, owner)).await?;
    direct.client.simple_query(OWNER_TRANSACTION_TIMEOUT).await?;
    Ok(direct)
}

/// Tells if an error leaves the connection unusable (5.23, table of errors). This is the case
/// for an I/O error, a timeout, a TLS error, a closed connection, SQLSTATE class 08, `57P01`,
/// `57P02`, `57P03` and `25006`. An error without SQLSTATE is of this kind.
pub(crate) fn is_broken(e: &tokio_postgres::Error) -> bool {
    match e.code() {
        Some(c) => {
            let s = c.code();
            s.starts_with("08") || matches!(s, "57P01" | "57P02" | "57P03" | "25006")
        }
        None => true,
    }
}

/// Tells if the server did not use channel binding for a connection that required it: the authentication method of the
/// server is `password`, `md5` or `trust`, or the server offers no `SCRAM-SHA-256-PLUS`, or the certificate of the server
/// has a signature algorithm without a channel binding digest. The error has no SQLSTATE: the client ends the
/// exchange before the server answers.
pub(crate) fn is_channel_binding_failure(e: &tokio_postgres::Error) -> bool {
    if e.code().is_some() {
        return false;
    }
    let mut cur: Option<&(dyn std::error::Error + 'static)> = Some(e);
    while let Some(err) = cur {
        if err.to_string().contains(CHANNEL_BINDING_TEXT) {
            return true;
        }
        cur = err.source();
    }
    false
}

/// The text of the error of `tokio-postgres` for a server without channel binding.
const CHANNEL_BINDING_TEXT: &str = "server did not use channel binding";

/// Tells if the error chain holds a rustls error (a failed certificate check, for example).
fn is_tls_failure(e: &tokio_postgres::Error) -> bool {
    let mut cur: Option<&(dyn std::error::Error + 'static)> = Some(e);
    while let Some(err) = cur {
        if err.downcast_ref::<rustls::Error>().is_some() {
            return true;
        }
        if let Some(io) = err.downcast_ref::<std::io::Error>()
            && io.get_ref().is_some_and(|inner| inner.downcast_ref::<rustls::Error>().is_some())
        {
            return true;
        }
        cur = err.source();
    }
    let text = e.to_string();
    text.contains("TLS") || text.contains("certificate")
}

/// The class of an error of a start check (5.29, steps 2 to 6). A permission or definition error is permanent:
/// SQLSTATE class `28` (authorization), `3D000` (no database), `3F000` (no schema) and class `42` (a right, a name
/// or a statement that is wrong, for example `42501` and `42P01`). Any other database error is temporary: a
/// statement cut by a timeout (`57014`), a lock wait (`55P03`), a deadlock (`40P01`), a serialization failure
/// (`40001`) and a resource error (class `53`) pass when the load passes. An error without SQLSTATE is a
/// network failure: it is temporary.
pub(crate) fn start_kind(sqlstate: Option<&str>) -> PgOpenErrorKind {
    match sqlstate {
        Some(s) if s.starts_with("28") || s.starts_with("42") || s == "3D000" || s == "3F000" => {
            PgOpenErrorKind::Permanent
        }
        _ => PgOpenErrorKind::Temporary,
    }
}

/// Classifies a connect error as temporary or permanent (5.29, step 1). The SQLSTATE `42501` (no `CONNECT`
/// right on the database) is permanent, as class `28` is. A server without channel binding for a connection that
/// requires it is permanent: the server does not change until an operator changes it.
pub(crate) fn classify_connect(e: &tokio_postgres::Error) -> PgOpenErrorKind {
    if is_channel_binding_failure(e) {
        return PgOpenErrorKind::Permanent;
    }
    if let Some(c) = e.code() {
        let s = c.code();
        if s.starts_with("28") || s == "3D000" || s == "42501" {
            return PgOpenErrorKind::Permanent;
        }
        return PgOpenErrorKind::Temporary;
    }
    if is_tls_failure(e) { PgOpenErrorKind::Permanent } else { PgOpenErrorKind::Temporary }
}

/// Tells if a character must not reach a log line or a terminal: a control character, a line or paragraph
/// separator, a bidirectional control or a zero-width mark.
fn is_unsafe_char(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
}

/// Replaces each unsafe character of a text from the database by its code, for example `\u{1b}`.
pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if is_unsafe_char(c) {
            out.push_str(&format!("\\u{{{:x}}}", u32::from(c)));
        } else {
            out.push(c);
        }
    }
    out
}

/// The text of a database error with its SQLSTATE, for the log. A name in the message cannot hold a line end or
/// an escape sequence: each unsafe character shows as its code.
pub(crate) fn describe(e: &tokio_postgres::Error) -> String {
    use std::error::Error as _;
    escape(&match e.as_db_error() {
        Some(db) => format!("{} (SQLSTATE {})", db.message(), db.code().code()),
        None => match e.source() {
            Some(s) => format!("{e}: {s}"),
            None => e.to_string(),
        },
    })
}

/// Classifies the error of the pool: the cause of a failed connection.
pub(crate) fn classify_pool(e: &PoolError) -> PgOpenErrorKind {
    match e {
        PoolError::Backend(pe) => classify_connect(pe),
        PoolError::PostCreateHook(HookError::Backend(pe)) => classify_connect(pe),
        _ => PgOpenErrorKind::Temporary,
    }
}

/// The text of a pool error, for the log.
pub(crate) fn describe_pool(e: &PoolError) -> String {
    match e {
        PoolError::Backend(pe) => describe(pe),
        PoolError::PostCreateHook(HookError::Backend(pe)) => describe(pe),
        PoolError::Timeout(t) => format!("timeout while waiting for a connection ({t:?})"),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_check_error_is_permanent_only_for_a_right_or_a_definition() {
        for code in ["28P01", "28000", "3D000", "3F000", "42501", "42P01", "42703"] {
            assert_eq!(start_kind(Some(code)), PgOpenErrorKind::Permanent, "{code}");
        }
        for code in ["57014", "55P03", "40P01", "40001", "53300", "53200", "08006", "57P01", "57P03", "25006"] {
            assert_eq!(start_kind(Some(code)), PgOpenErrorKind::Temporary, "{code}");
        }
        assert_eq!(start_kind(None), PgOpenErrorKind::Temporary);
    }
}
