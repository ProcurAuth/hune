// SPDX-License-Identifier: MIT OR Apache-2.0
//! The session of a MySQL connection: the login, the pins and the check M0 (8e.4, 8e.5, 8e.10).
//!
//! [`Connector::open`] connects, logs in, reads the product from the version text of the handshake,
//! sends the `SET SESSION` statement of 8e.5 and reads the values back (M0 of 8e.13). The whole
//! setup has the time limit `connect_timeout`. [`pin`] runs the pins and the check again after a
//! `COM_RESET_CONNECTION` (8e.10).

use std::time::{Duration, Instant};

use tokio::time::timeout;

use crate::config::{MySqlSourceConfig, MySqlTlsMode};
use crate::error::SourceSetupError;
use crate::mysql::conn::{Conn, ConnError, Reply, Target, tls_settings};
use crate::mysql::fixed::{Fixed, ISOLATION, SQL_MODE, SQL_SELECT_LIMIT};
use crate::mysql::version::{self, Product, Version, VersionError};
use crate::postgres::pool::Item;

/// One open connection with its pins.
#[derive(Debug)]
pub(crate) struct Session {
    /// The connection.
    pub conn: Conn,
    /// The product of the handshake.
    pub product: Product,
    /// The identity of the server (8e.8): the values of `Fixed::Identity`, joined.
    pub identity: Vec<u8>,
    opened: Instant,
}

impl Session {
    /// Tells if the connection can carry a command.
    pub(crate) fn is_open(&self) -> bool {
        !self.conn.is_broken()
    }

    /// Gives the age of the connection.
    pub(crate) fn age(&self) -> Duration {
        self.opened.elapsed()
    }
}

impl Item for Session {
    fn is_open(&self) -> bool {
        Session::is_open(self)
    }

    fn age(&self) -> Duration {
        Session::age(self)
    }
}

/// Why a new connection could not open. The text holds no secret and no text of a grant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OpenError {
    /// The server or the link is down: `503 source_unavailable` and the state `down`.
    Unavailable(String),
    /// The login, the certificate, the product, the version or a pin is wrong: `502 source_misconfigured`.
    Misconfigured(String),
}

/// The error numbers of the login that mean that the server is busy or going down (8e.9).
const LOGIN_UNAVAILABLE: [u16; 6] = [1040, 1203, 1226, 1053, 1927, 1290];

/// Maps a failure of the login or of the setup to the state of 8e.13.
pub(crate) fn open_error(e: &ConnError) -> OpenError {
    match e {
        ConnError::Lost(m) => OpenError::Unavailable(format!("The connection failed: {m}.")),
        ConnError::Server(s) if LOGIN_UNAVAILABLE.contains(&s.code) => {
            OpenError::Unavailable(format!("The server refused the connection with the error {}.", s.code))
        }
        ConnError::Server(s) => {
            OpenError::Misconfigured(format!("The server refused the login or the session with the error {}.", s.code))
        }
        ConnError::Certificate(m) => OpenError::Misconfigured(format!("The certificate check failed: {m}.")),
        ConnError::Refused(m) => OpenError::Misconfigured(format!("The client refused the server: {m}.")),
        ConnError::LocalInfile => OpenError::Misconfigured("The server asked for a local file.".to_owned()),
        ConnError::Protocol(m) => OpenError::Misconfigured(format!("The server broke the protocol: {m}.")),
        ConnError::TooLarge => OpenError::Misconfigured("The server sent a packet above its cap.".to_owned()),
        ConnError::TooManyColumns => OpenError::Misconfigured("The server sent more than 4096 columns.".to_owned()),
    }
}

/// Opens connections with the settings of one block.
#[derive(Clone)]
pub(crate) struct Connector {
    target: Target,
    connect_timeout: Duration,
}

impl std::fmt::Debug for Connector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connector").field("target", &self.target).finish()
    }
}

impl Connector {
    /// Makes the connector. It opens no connection.
    ///
    /// # Errors
    ///
    /// The CA file does not build a TLS setup, or the host is not a valid name for a certificate.
    pub(crate) fn new(cfg: &MySqlSourceConfig) -> Result<Connector, SourceSetupError> {
        let tls = match (cfg.tls_mode, &cfg.tls_ca_pem) {
            (MySqlTlsMode::VerifyFull, Some(pem)) => Some(tls_settings(pem, &cfg.host)?),
            (MySqlTlsMode::VerifyFull, None) => {
                return Err(SourceSetupError::new("tls.ca_file: verify-full needs the CA file"));
            }
            (MySqlTlsMode::Disable, None) => None,
            (MySqlTlsMode::Disable, Some(_)) => {
                return Err(SourceSetupError::new("tls.ca_file: the mode disable takes no CA file"));
            }
        };
        Ok(Connector {
            target: Target {
                host: cfg.host.clone(),
                port: cfg.port,
                user: cfg.user.clone(),
                password: cfg.password.as_bytes().to_vec(),
                database: cfg.database.clone(),
                plugin: cfg.auth_plugin.into(),
                tls,
            },
            connect_timeout: cfg.connect_timeout,
        })
    }

    /// Gives the time limit of a setup.
    pub(crate) fn connect_timeout(&self) -> Duration {
        self.connect_timeout
    }

    /// Connects and logs in, with no pin. The short connection of a kill uses it (8e.8).
    ///
    /// # Errors
    ///
    /// The setup fails or passes `connect_timeout`.
    pub(crate) async fn login(&self) -> Result<Conn, OpenError> {
        match timeout(self.connect_timeout, Conn::open(&self.target)).await {
            Ok(Ok(c)) => Ok(c),
            Ok(Err(e)) => Err(open_error(&e)),
            Err(_) => Err(OpenError::Unavailable("The connection setup passed connect_timeout.".to_owned())),
        }
    }

    /// Connects to one address and logs in, with no pin. The kill of a query uses it (8e.8).
    ///
    /// # Errors
    ///
    /// The setup fails or passes `connect_timeout`.
    pub(crate) async fn login_at(&self, addr: std::net::SocketAddr) -> Result<Conn, OpenError> {
        match timeout(self.connect_timeout, Conn::open_at(&self.target, addr)).await {
            Ok(Ok(c)) => Ok(c),
            Ok(Err(e)) => Err(open_error(&e)),
            Err(_) => Err(OpenError::Unavailable("The connection setup passed connect_timeout.".to_owned())),
        }
    }

    /// Connects, logs in, checks the product and the version, and pins the session (8e.4, 8e.5).
    ///
    /// # Errors
    ///
    /// The setup fails, the product or the version is not supported, a pin is wrong, or the setup passes
    /// `connect_timeout`.
    pub(crate) async fn open(&self) -> Result<Session, OpenError> {
        let setup = async {
            let mut conn = Conn::open(&self.target).await.map_err(|e| open_error(&e))?;
            let version = product_of(conn.server_version())?;
            pin(&mut conn).await?;
            let identity = read_identity(&mut conn, version.product).await?;
            Ok(Session { conn, product: version.product, identity, opened: Instant::now() })
        };
        match timeout(self.connect_timeout, setup).await {
            Ok(r) => r,
            Err(_) => Err(OpenError::Unavailable("The connection setup passed connect_timeout.".to_owned())),
        }
    }
}

/// Reads the product and checks the version (M0 of 8e.13, 8e.15).
///
/// # Errors
///
/// A text of another form, or a version below the oldest supported release.
pub(crate) fn product_of(text: &str) -> Result<Version, OpenError> {
    version::parse(text).map_err(|e| match e {
        VersionError::Form => OpenError::Misconfigured(format!(
            "M0: the version text {:?} is not the form of MySQL or of MariaDB.",
            version::clean_text(text)
        )),
        VersionError::TooOld(v) => OpenError::Misconfigured(format!(
            "M0: the version {v} of {} is below the oldest supported release.",
            v.product.as_str()
        )),
    })
}

/// Reads the identity of the server on a connection (8e.8): `@@server_uuid` on MySQL, `@@hostname` and
/// `@@server_id` on MariaDB, joined with a byte 0.
///
/// # Errors
///
/// The statement fails or gives no single row.
pub(crate) async fn read_identity(conn: &mut Conn, product: Product) -> Result<Vec<u8>, OpenError> {
    match conn.run_fixed(Fixed::Identity(product)).await.map_err(|e| open_error(&e))? {
        Reply::Rows(t) if t.rows.len() == 1 => {
            Ok(t.rows[0].iter().map(|v| v.clone().unwrap_or_default()).collect::<Vec<_>>().join(&0u8))
        }
        _ => Err(OpenError::Misconfigured("M0: the identity of the server gave no single row.".to_owned())),
    }
}

/// Sends the pins of 8e.5 and reads them back (M0).
///
/// # Errors
///
/// The server refuses the statement, the link fails, or a value differs from the pins.
pub(crate) async fn pin(conn: &mut Conn) -> Result<(), OpenError> {
    match conn.run_fixed(Fixed::SessionPins).await.map_err(|e| open_error(&e))? {
        Reply::Ok => {}
        Reply::Rows(_) => return Err(OpenError::Misconfigured("M0: the session statement gave rows.".to_owned())),
    }
    match conn.run_fixed(Fixed::M0).await.map_err(|e| open_error(&e))? {
        Reply::Rows(t) if t.rows.len() == 1 => check_m0(&t.rows[0]).map_err(OpenError::Misconfigured),
        _ => Err(OpenError::Misconfigured("M0: the check gave no single row.".to_owned())),
    }
}

fn text(v: Option<&Option<Vec<u8>>>) -> Option<&str> {
    v.and_then(|x| x.as_deref()).and_then(|b| std::str::from_utf8(b).ok())
}

/// The names of a `sql_mode` text, sorted, in upper case.
fn mode_set(s: &str) -> Vec<String> {
    let mut v: Vec<String> = s.split(',').filter(|x| !x.is_empty()).map(|x| x.trim().to_ascii_uppercase()).collect();
    v.sort();
    v.dedup();
    v
}

/// Checks the row of the statement M0 against the pins of 8e.5. The error names the variable, never its value.
///
/// # Errors
///
/// A value is absent or differs from its pin.
pub(crate) fn check_m0(row: &[Option<Vec<u8>>]) -> Result<(), String> {
    if row.len() != 9 {
        return Err("M0: the check gave a row of another shape.".to_owned());
    }
    let fail = |name: &str| Err(format!("M0: the session value {name} is not the value of Hune."));
    if text(row.get(1)).map(mode_set) != Some(mode_set(SQL_MODE)) {
        return fail("sql_mode");
    }
    for (i, name) in [(2, "character_set_client"), (3, "character_set_connection"), (4, "character_set_results")] {
        if text(row.get(i)) != Some("utf8mb4") {
            return fail(name);
        }
    }
    if text(row.get(5)) != Some("+00:00") {
        return fail("time_zone");
    }
    if text(row.get(6)) != Some("1") {
        return fail("transaction_read_only");
    }
    if text(row.get(7)) != Some(SQL_SELECT_LIMIT) {
        return fail("sql_select_limit");
    }
    if text(row.get(8)).map(str::to_ascii_uppercase).as_deref() != Some(ISOLATION) {
        return fail("transaction_isolation");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mysql::wire::ServerError;

    fn row(values: &[&str]) -> Vec<Option<Vec<u8>>> {
        values.iter().map(|v| Some(v.as_bytes().to_vec())).collect()
    }

    fn good() -> Vec<&'static str> {
        vec![
            "8.4.13",
            "ONLY_FULL_GROUP_BY,STRICT_TRANS_TABLES,NO_ZERO_IN_DATE,NO_ZERO_DATE,ERROR_FOR_DIVISION_BY_ZERO,NO_ENGINE_SUBSTITUTION",
            "utf8mb4",
            "utf8mb4",
            "utf8mb4",
            "+00:00",
            "1",
            "18446744073709551615",
            "REPEATABLE-READ",
        ]
    }

    #[test]
    fn m0_passes_the_pins_in_any_order() {
        assert_eq!(check_m0(&row(&good())), Ok(()));
        let mut v = good();
        v[1] = "NO_ENGINE_SUBSTITUTION,ERROR_FOR_DIVISION_BY_ZERO,NO_ZERO_DATE,NO_ZERO_IN_DATE,STRICT_TRANS_TABLES,ONLY_FULL_GROUP_BY";
        assert_eq!(check_m0(&row(&v)), Ok(()));
    }

    #[test]
    fn m0_refuses_each_value_that_differs() {
        let cases = [
            (
                1,
                "ANSI_QUOTES,ONLY_FULL_GROUP_BY,STRICT_TRANS_TABLES,NO_ZERO_IN_DATE,NO_ZERO_DATE,ERROR_FOR_DIVISION_BY_ZERO,NO_ENGINE_SUBSTITUTION",
                "sql_mode",
            ),
            (1, "STRICT_TRANS_TABLES", "sql_mode"),
            (2, "latin1", "character_set_client"),
            (3, "gbk", "character_set_connection"),
            (4, "binary", "character_set_results"),
            (5, "SYSTEM", "time_zone"),
            (6, "0", "transaction_read_only"),
            (7, "100", "sql_select_limit"),
            (8, "SERIALIZABLE", "transaction_isolation"),
        ];
        for (i, value, name) in cases {
            let mut v = good();
            v[i] = value;
            let e = check_m0(&row(&v)).expect_err(name);
            assert!(e.contains(name), "{e}");
            assert!(value.len() < 3 || !e.contains(value), "the message holds no value: {e}");
        }
        let mut r = row(&good());
        r[6] = None;
        assert!(check_m0(&r).is_err());
        assert!(check_m0(&row(&good()[..8])).is_err());
    }

    #[test]
    fn the_login_errors_map_to_the_states_of_8e13() {
        let server = |code| ConnError::Server(ServerError { code, state: "HY000".to_owned(), message: "x".to_owned() });
        for code in [1040, 1203, 1226, 1053, 1927, 1290] {
            assert!(matches!(open_error(&server(code)), OpenError::Unavailable(_)), "{code}");
        }
        for code in [1045, 1044, 1049, 1524, 3159] {
            assert!(matches!(open_error(&server(code)), OpenError::Misconfigured(_)), "{code}");
        }
        assert!(matches!(open_error(&ConnError::Lost("reset".to_owned())), OpenError::Unavailable(_)));
        assert!(matches!(open_error(&ConnError::Certificate("x".to_owned())), OpenError::Misconfigured(_)));
        assert!(matches!(open_error(&ConnError::Refused("plugin")), OpenError::Misconfigured(_)));
        // The message of a server error never holds the text of the server.
        let OpenError::Misconfigured(m) = open_error(&server(1045)) else { unreachable!() };
        assert!(!m.contains('x'), "{m}");
    }

    #[test]
    fn the_product_check_names_no_secret() {
        assert!(product_of("8.4.13").is_ok());
        assert!(matches!(product_of("8.0.40"), Err(OpenError::Misconfigured(m)) if m.contains("8.0.40")));
        assert!(matches!(product_of("8.0.11-TiDB-v7.5.0"), Err(OpenError::Misconfigured(m)) if m.starts_with("M0")));
    }
}
