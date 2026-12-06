// SPDX-License-Identifier: MIT OR Apache-2.0
//! The PostgreSQL backend (5.23 to 5.32).
//!
//! The backend sends the statements of 5.26 in the transactions of 5.27. The application role
//! never changes the schema: [`prepare_schema`] does it with the owner role, before the pool opens.
//! The backend never sends a write again after an error (5.5, rule 11).

macro_rules! with_read {
    ($self:expr, |$c:ident| $body:expr) => {{
        let mut attempt = 0u8;
        loop {
            let mut obj = $self.conn().await?;
            let res = {
                let $c = &mut obj;
                $body.await
            };
            match $self.settle_read(obj, res, attempt == 0) {
                $crate::postgres::Settled::Done(r) => break r,
                $crate::postgres::Settled::Retry => attempt += 1,
            }
        }
    }};
}

pub mod alert_api;
pub mod alert_state;
mod conn;
#[cfg(test)]
mod lint;
mod read;
mod rows;
pub mod schema;
mod sql;
#[cfg(any(test, feature = "conformance"))]
pub mod testing;
mod transfer;
mod write;

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use deadpool_postgres::{Object, Pool};
use tokio_postgres::Row;
use tokio_postgres::types::ToSql;

pub use self::conn::{PgOptions, PgSslMode};
pub use self::schema::{
    MIN_READER, PgOwnerOptions, SCHEMA_VERSION, SchemaError, SchemaErrorKind, SchemaEvent, prepare_schema,
    prepare_schema_with,
};
pub(crate) use self::transfer::IMPORT_MESSAGE;
pub use self::transfer::{PgExporter, PgImporter};
use crate::store::{Delta, EntryProbe, Exporter, FolderMark, FolderState, Importer, Marks, Problem, Snapshot};
use crate::types::{
    CanonicalAlert, CanonicalDocument, Current, DocKind, Etag, FolderId, FolderTitle, Saved, StoreDocument, StoreError,
    Uid, ValidVersion, Version, VersionKind, VersionMeta, WriteMeta,
};

/// The cause of a start error of the PostgreSQL backend (5.29).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PgOpenErrorKind {
    /// A network failure, a timeout, SQLSTATE `57P03`, a node in recovery, or any database error that is not a
    /// permission or definition error: a statement cut by a timeout (`57014`), a lock wait (`55P03`), a deadlock
    /// (`40P01`) or a resource error (class `53`). `serve` waits and tries again.
    Temporary,
    /// A wrong role or password (class `28`), no `CONNECT` right (`42501`), no such database (`3D000`), no such
    /// schema (`3F000`), a missing right or object (class `42`), a failed certificate check, or a configuration
    /// that cannot work. The process stops.
    Permanent,
    /// The database encoding is not `UTF8`.
    Encoding,
    /// The database has no Hune schema.
    NoSchema,
    /// The schema number N of the database is lower than the schema number M of the binary.
    SchemaOlder,
    /// The schema is outside the window of the binary: `min_reader` K is higher than M.
    SchemaNewer,
    /// The role of `serve` is a superuser or owns the Hune tables (D76).
    RoleRefused,
}

/// A start error of the PostgreSQL backend. The message is the text of 5.29.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PgOpenError {
    /// The cause.
    pub kind: PgOpenErrorKind,
    /// The message for the operator. It can hold the text `<file>`: see [`PgOpenError::with_config_file`].
    pub message: String,
}

impl PgOpenError {
    /// Tells if the caller can wait and try again (5.29, step 1).
    pub fn is_temporary(&self) -> bool {
        self.kind == PgOpenErrorKind::Temporary
    }

    /// Replaces the text `<file>` of the message with the path of the configuration file.
    pub fn with_config_file(mut self, path: &str) -> Self {
        self.message = self.message.replace("<file>", path);
        self
    }
}

impl fmt::Display for PgOpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for PgOpenError {}

impl From<PgOpenError> for StoreError {
    fn from(e: PgOpenError) -> Self {
        StoreError::Unavailable(e.message)
    }
}

/// The place of the schema number M of a binary against the stored N and K.
enum Window {
    /// K <= M <= N.
    Inside,
    /// N < M.
    Older,
    /// M < K.
    Outside(i32),
    /// N is 3 or above and K is missing, or K is above N.
    Partial,
}

fn window(n: i32, k: Option<i32>, m: i32) -> Window {
    if n < m {
        return Window::Older;
    }
    if n < schema::FIRST_WINDOW {
        return Window::Inside;
    }
    match k {
        None => Window::Partial,
        Some(k) if k > n => Window::Partial,
        Some(k) if k > m => Window::Outside(k),
        Some(_) => Window::Inside,
    }
}

/// The answer of a read of the version row (P32) that failed (5.30). `Refused` only when the table `hune_schema` or the
/// schema `public` is missing (SQLSTATE `42P01`, `3F000`). Any other failure is `Temporary`.
pub(crate) fn version_read_failure(e: &tokio_postgres::Error) -> SchemaError {
    let code = e.code().map(|c| c.code().to_owned());
    let refused = |message: &str| SchemaError {
        kind: SchemaErrorKind::Refused,
        key: "storage.postgres.database",
        message: message.to_owned(),
        sqlstate: None,
    };
    match code.as_deref() {
        Some("42P01") => refused("storage.postgres.database: the table hune_schema is missing; the schema is gone"),
        Some("3F000") => refused("storage.postgres.database: the schema public is missing; the schema is gone"),
        _ => SchemaError {
            kind: SchemaErrorKind::Temporary,
            key: if code.as_deref() == Some("57014") {
                "storage.postgres.statement_timeout"
            } else {
                "storage.postgres.host"
            },
            message: format!("storage.postgres: the schema check failed: {}", conn::describe(e)),
            sqlstate: code,
        },
    }
}

/// The verdict of the window K <= M <= N on a version row that the read gave (5.30): `Refused` when the schema left
/// the window of the binary.
pub(crate) fn window_verdict(found: i32, reader: Option<i32>, m: i32) -> Result<(), SchemaError> {
    let refused = |message: String| SchemaError {
        kind: SchemaErrorKind::Refused,
        key: "storage.postgres.database",
        message,
        sqlstate: None,
    };
    match window(found, reader, m) {
        Window::Inside => Ok(()),
        Window::Older => Err(refused(format!(
            "storage.postgres.database: the schema number {found} is lower than the schema number {m} of this binary; the schema left the window"
        ))),
        Window::Outside(k) => Err(refused(format!(
            "storage.postgres.database: the schema number {found} has min_reader {k}, above the schema number {m} of this binary; the schema left the window"
        ))),
        Window::Partial => Err(refused(format!(
            "storage.postgres.database: the schema number {found} has no usable min_reader; the schema is partial"
        ))),
    }
}

/// The failure of a step in a transaction: a store error, or a database error to map.
pub(crate) enum Fail {
    Store(StoreError),
    Db(tokio_postgres::Error),
}

impl From<StoreError> for Fail {
    fn from(e: StoreError) -> Self {
        Fail::Store(e)
    }
}

impl From<tokio_postgres::Error> for Fail {
    fn from(e: tokio_postgres::Error) -> Self {
        Fail::Db(e)
    }
}

pub(crate) type R<T> = Result<T, Fail>;

/// The result of a read: an answer, or a request to send the read again on a new connection.
pub(crate) enum Settled<T> {
    Done(Result<T, StoreError>),
    Retry,
}

type Params<'a> = &'a [&'a (dyn ToSql + Sync)];

/// Runs a statement of 5.26 inside a transaction and gives the rows.
pub(crate) async fn tx_q(
    tx: &deadpool_postgres::Transaction<'_>,
    sql: &str,
    p: Params<'_>,
) -> Result<Vec<Row>, tokio_postgres::Error> {
    let st = tx.prepare_cached(sql).await?;
    tx.query(&st, p).await
}

/// Runs a statement inside a transaction and gives the first row, if any.
pub(crate) async fn tx_opt(
    tx: &deadpool_postgres::Transaction<'_>,
    sql: &str,
    p: Params<'_>,
) -> Result<Option<Row>, tokio_postgres::Error> {
    let st = tx.prepare_cached(sql).await?;
    tx.query_opt(&st, p).await
}

/// Runs a statement inside a transaction and gives the number of rows that it changed.
pub(crate) async fn tx_x(
    tx: &deadpool_postgres::Transaction<'_>,
    sql: &str,
    p: Params<'_>,
) -> Result<u64, tokio_postgres::Error> {
    let st = tx.prepare_cached(sql).await?;
    tx.execute(&st, p).await
}

/// Runs a statement on a connection and gives the rows.
pub(crate) async fn cl_q(c: &Object, sql: &str, p: Params<'_>) -> Result<Vec<Row>, tokio_postgres::Error> {
    let st = c.prepare_cached(sql).await?;
    c.query(&st, p).await
}

/// Runs a statement on a connection and gives the first row, if any.
pub(crate) async fn cl_opt(c: &Object, sql: &str, p: Params<'_>) -> Result<Option<Row>, tokio_postgres::Error> {
    let st = c.prepare_cached(sql).await?;
    c.query_opt(&st, p).await
}

/// The permits of the checks of stored documents in `spawn_blocking` (3.7). One backend runs in a process, so these
/// permits take the place of the 8 permits of the file work of the volume backend.
const CHECK_PERMITS: usize = 8;

struct Inner {
    pool: Pool,
    opts: PgOptions,
    /// The schema number M of the binary.
    binary: i32,
    /// The semaphore of the checks of stored documents (`CHECK_PERMITS`).
    checks: Arc<tokio::sync::Semaphore>,
    /// The number of versions that this store validated for a restore (see `PgStore::restore_checks`).
    restore_checks: std::sync::atomic::AtomicU64,
    #[cfg(any(test, feature = "conformance"))]
    faults: testing::PgFaults,
}

/// The PostgreSQL backend. A clone shares the pool.
#[derive(Clone)]
pub struct PgStore {
    inner: Arc<Inner>,
}

impl fmt::Debug for PgStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PgStore").field("opts", &self.inner.opts).finish()
    }
}

/// Reads N and K with one statement (P32), so the two numbers come from one snapshot. A missing row gives N = 0.
/// K is `None` for a schema without the column `min_reader`.
async fn read_version(obj: &Object) -> Result<(i32, Option<i32>), tokio_postgres::Error> {
    let Some(row) = cl_opt(obj, sql::P32, &[]).await? else { return Ok((0, None)) };
    Ok((row.try_get(0)?, row.try_get(1)?))
}

/// The error of a start check: the class of the cause and the message.
fn start_failure(e: tokio_postgres::Error) -> PgOpenError {
    PgOpenError {
        kind: conn::start_kind(e.code().map(|c| c.code())),
        message: format!("storage.postgres: start check failed: {}", conn::describe(&e)),
    }
}

impl PgStore {
    /// Opens the backend with the start checks of 5.29. The checks cover the connection, the
    /// encoding, the schema table and the window of the schema (K <= M <= N). With `check_role`
    /// they also cover the rights of the role. It never changes the schema.
    pub async fn open(opts: PgOptions) -> Result<PgStore, PgOpenError> {
        Self::open_expecting(opts, SCHEMA_VERSION).await
    }

    /// Like [`PgStore::open`] with another schema number M for the binary. For the tests of 5.36 (SP-02).
    #[doc(hidden)]
    pub async fn open_expecting(opts: PgOptions, expected: i32) -> Result<PgStore, PgOpenError> {
        let tls = conn::build_tls(&opts.sslmode)?;
        let pool = conn::build_pool(&opts, &tls)?;
        let store = PgStore {
            inner: Arc::new(Inner {
                pool,
                opts,
                binary: expected,
                checks: Arc::new(tokio::sync::Semaphore::new(CHECK_PERMITS)),
                restore_checks: std::sync::atomic::AtomicU64::new(0),
                #[cfg(any(test, feature = "conformance"))]
                faults: testing::PgFaults::default(),
            }),
        };
        store.check_start(expected).await?;
        Ok(store)
    }

    /// Opens the backend and waits while the failure is temporary (5.29, step 1). It calls
    /// `on_wait` with each temporary error, then sleeps `connect_timeout`. A permanent error, or
    /// a failed check, returns at once.
    pub async fn open_waiting(
        opts: PgOptions,
        mut on_wait: impl FnMut(&PgOpenError) + Send,
    ) -> Result<PgStore, PgOpenError> {
        let pause = opts.connect_timeout;
        loop {
            match Self::open(opts.clone()).await {
                Ok(s) => return Ok(s),
                Err(e) if e.is_temporary() => {
                    on_wait(&e);
                    tokio::time::sleep(pause).await;
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// The options of the store.
    pub fn options(&self) -> &PgOptions {
        &self.inner.opts
    }

    /// Runs the check of stored documents in `spawn_blocking`, behind the semaphore of `CHECK_PERMITS` (3.7). A
    /// check validates whole documents (4.36), so it never runs on an async worker. The permit moves into the task,
    /// so it stays taken until the check ends.
    pub(crate) async fn off_thread<T: Send + 'static>(
        &self,
        f: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, StoreError> {
        let permit = self
            .inner
            .checks
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| StoreError::Unavailable("check semaphore closed".to_owned()))?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            f()
        })
        .await
        .map_err(|e| StoreError::Unavailable(format!("check task failed: {e}")))
    }

    /// The period of the poll of the catalog.
    pub fn poll_interval(&self) -> Duration {
        self.inner.opts.poll_interval
    }

    /// The number of versions that this store validated for a restore since it opened. The tests read it: the
    /// restore of the API validates its version one time, before the store (6.18).
    #[doc(hidden)]
    pub fn restore_checks(&self) -> u64 {
        self.inner.restore_checks.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Counts one validation of a version for a restore.
    pub(crate) fn note_restore_check(&self) {
        self.inner.restore_checks.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    /// The backend gives no event for the log: the poll of PostgreSQL writes no `dashboard.changed` (5.30).
    pub fn drain_events(&self) -> Vec<crate::store::StoreEvent> {
        Vec::new()
    }

    /// The start checks of 5.29, steps 2 to 6, on one pooled connection.
    async fn check_start(&self, expected: i32) -> Result<(), PgOpenError> {
        let o = &self.inner.opts;
        let obj = self.inner.pool.get().await.map_err(|e| PgOpenError {
            kind: conn::classify_pool(&e),
            message: format!("storage.postgres: cannot connect to {}:{}: {}", o.host, o.port, conn::describe_pool(&e)),
        })?;
        let fail = start_failure;
        let encoding: String =
            cl_opt(&obj, sql::P1, &[]).await.map_err(fail)?.and_then(|r| r.try_get(0).ok()).unwrap_or_default();
        if !encoding.eq_ignore_ascii_case("UTF8") {
            return Err(PgOpenError {
                kind: PgOpenErrorKind::Encoding,
                message: format!("storage.postgres: database encoding is {encoding}; Hune needs UTF8"),
            });
        }
        // A role without USAGE on the schema `public` fails here, before it can read `hune_schema`: see SP-17.
        let has_table: bool = match cl_opt(&obj, sql::P2, &[]).await {
            Ok(r) => r.and_then(|r| r.try_get(0).ok()).unwrap_or(false),
            Err(e) => {
                if o.check_role && e.code() == Some(&tokio_postgres::error::SqlState::INSUFFICIENT_PRIVILEGE) {
                    self.check_role_rights(&obj).await?;
                }
                return Err(fail(e));
            }
        };
        if !has_table {
            return Err(PgOpenError {
                kind: PgOpenErrorKind::NoSchema,
                message: format!(
                    "storage.postgres: the database has no Hune schema; a start of serve, import or copy-store \
                     with a binary of schema number {expected} makes it"
                ),
            });
        }
        // A role without the right to read `hune_schema` can be a member of the owner role
        // without `INHERIT` (SP-17): `serve` then gives the message of step 6.
        let (found, reader) = match read_version(&obj).await {
            Ok(v) => v,
            Err(e) => {
                if o.check_role && e.code() == Some(&tokio_postgres::error::SqlState::INSUFFICIENT_PRIVILEGE) {
                    self.check_role_rights(&obj).await?;
                }
                return Err(fail(e));
            }
        };
        match window(found, reader, expected) {
            Window::Inside => {}
            Window::Older => {
                return Err(PgOpenError {
                    kind: PgOpenErrorKind::SchemaOlder,
                    message: format!(
                        "storage.postgres: database schema number {found} is lower than the schema number {expected} \
                         of this binary; a start of serve, import or copy-store with this binary upgrades it"
                    ),
                });
            }
            Window::Outside(k) => {
                return Err(PgOpenError {
                    kind: PgOpenErrorKind::SchemaNewer,
                    message: format!(
                        "storage.postgres: database schema number {found} is outside the window of this binary: its \
                         min_reader is {k} and this binary has schema number {expected}; use a binary of schema number {k} or newer"
                    ),
                });
            }
            Window::Partial => {
                return Err(PgOpenError {
                    kind: PgOpenErrorKind::Permanent,
                    message: format!(
                        "storage.postgres: database schema number {found} has no usable min_reader; the schema is partial"
                    ),
                });
            }
        }
        if o.check_role {
            self.check_role_rights(&obj).await?;
        }
        Ok(())
    }

    /// Reads N and K again and checks the window K <= M <= N. For each poll of the catalog. The application
    /// role reads; it never changes the schema. `Refused` only when the table `hune_schema` or the schema `public`
    /// is missing (SQLSTATE `42P01`, `3F000`), or when the read gives N and K and the schema left the window. Any
    /// other failure, such as a lock wait that cuts the statement (`57014`), a deadlock or a lost connection, is
    /// `Temporary`: a wait never stops the process.
    pub async fn check_schema(&self) -> Result<(), SchemaError> {
        let m = self.inner.binary;
        let obj = self.inner.pool.get().await.map_err(|e| SchemaError {
            kind: SchemaErrorKind::Temporary,
            key: "storage.postgres.host",
            message: format!("storage.postgres: the schema check has no connection: {}", conn::describe_pool(&e)),
            sqlstate: None,
        })?;
        let (found, reader) = match read_version(&obj).await {
            Ok(v) => v,
            Err(e) => {
                let failure = version_read_failure(&e);
                if failure.kind == SchemaErrorKind::Temporary && (conn::is_broken(&e) || obj.is_closed()) {
                    drop(Object::take(obj));
                }
                return Err(failure);
            }
        };
        window_verdict(found, reader, m)
    }

    /// Step 6 of 5.29: a superuser passes with no other check, because it has every right. Another role owns no Hune
    /// table, has no power and has no right that is not a role attribute (D76, P30).
    async fn check_role_rights(&self, obj: &Object) -> Result<(), PgOpenError> {
        let o = &self.inner.opts;
        let row = cl_opt(obj, sql::P30, &[]).await.map_err(start_failure)?;
        let (superuser, owner) = match row {
            Some(r) => (r.try_get::<_, bool>(0).unwrap_or(false), r.try_get::<_, bool>(1).unwrap_or(true)),
            None => (false, true),
        };
        if superuser {
            return Ok(());
        }
        if owner && !o.shared_owner {
            return Err(PgOpenError {
                kind: PgOpenErrorKind::RoleRefused,
                message: format!(
                    "storage.postgres: the role {} owns the Hune tables; serve needs a role with only SELECT, INSERT, \
                     UPDATE and DELETE (5.25, 12.13)",
                    o.user
                ),
            });
        }
        // The same powers as the schema work refuses for the application role.
        let rows = cl_q(obj, schema::ROLE_POWERS, &[&o.user]).await.map_err(start_failure)?;
        if let Some((text, rule)) = schema::first_power(&rows) {
            return Err(PgOpenError {
                kind: PgOpenErrorKind::RoleRefused,
                message: format!(
                    "storage.postgres: the role {} {text}; serve needs a role with only SELECT, INSERT, UPDATE and \
                     DELETE: the role {rule}",
                    o.user
                ),
            });
        }
        // The rights that are not role attributes: a parameter ACL or an EXECUTE on a function of `pg_catalog`.
        let rows = cl_q(obj, schema::ROLE_RIGHTS, &[&o.user]).await.map_err(start_failure)?;
        if let Some((text, rule)) = schema::first_right(&rows, &o.user) {
            return Err(PgOpenError {
                kind: PgOpenErrorKind::RoleRefused,
                message: format!(
                    "storage.postgres: the role {} {text}; serve needs a role with only SELECT, INSERT, UPDATE and \
                     DELETE: the role {rule}",
                    o.user
                ),
            });
        }
        Ok(())
    }

    /// Takes a connection from the pool. A failure gives `Unavailable`.
    pub(crate) async fn conn(&self) -> Result<Object, StoreError> {
        let obj = self
            .inner
            .pool
            .get()
            .await
            .map_err(|e| StoreError::Unavailable(format!("no connection: {}", conn::describe_pool(&e))))?;
        #[cfg(any(test, feature = "conformance"))]
        if let Some(sql) = self.inner.faults.take_session_sql() {
            obj.batch_execute(&sql)
                .await
                .map_err(|e| StoreError::Unavailable(format!("test session statement: {}", conn::describe(&e))))?;
        }
        Ok(obj)
    }

    /// Ends the use of a connection after a write. A connection error removes the connection
    /// from the pool (5.23). The answer is `Unavailable`, and the write is never sent again.
    pub(crate) fn settle<T>(&self, obj: Object, res: R<T>) -> Result<T, StoreError> {
        match res {
            Ok(v) => Ok(v),
            Err(Fail::Store(e)) => Err(e),
            Err(Fail::Db(e)) => {
                let text = conn::describe(&e);
                if conn::is_broken(&e) || obj.is_closed() {
                    drop(Object::take(obj));
                }
                Err(StoreError::Unavailable(text))
            }
        }
    }

    /// Ends the use of a connection after a read. A connection error gives one new try (5.23).
    pub(crate) fn settle_read<T>(&self, obj: Object, res: R<T>, can_retry: bool) -> Settled<T> {
        match res {
            Ok(v) => Settled::Done(Ok(v)),
            Err(Fail::Store(e)) => Settled::Done(Err(e)),
            Err(Fail::Db(e)) => {
                let broken = conn::is_broken(&e);
                let text = conn::describe(&e);
                if broken || obj.is_closed() {
                    drop(Object::take(obj));
                }
                if broken && can_retry { Settled::Retry } else { Settled::Done(Err(StoreError::Unavailable(text))) }
            }
        }
    }

    /// Runs the commit of a transaction. A fault of the tests can stop it before or after.
    pub(crate) async fn commit(&self, tx: deadpool_postgres::Transaction<'_>) -> R<()> {
        #[cfg(any(test, feature = "conformance"))]
        if self.inner.faults.take(testing::PgFaultPoint::BeforeCommit) {
            return Err(Fail::Store(StoreError::Unavailable("injected fault before the commit".to_owned())));
        }
        tx.commit().await?;
        #[cfg(any(test, feature = "conformance"))]
        if self.inner.faults.take(testing::PgFaultPoint::AfterCommit) {
            return Err(Fail::Store(StoreError::Unavailable("injected fault after the commit".to_owned())));
        }
        Ok(())
    }

    pub(crate) fn history_keep(&self) -> i64 {
        i64::from(self.inner.opts.history_keep)
    }

    // The methods of the trait `Store`.

    pub(crate) async fn load(&self) -> Result<Snapshot, StoreError> {
        self.load_impl().await
    }

    pub(crate) async fn poll(&self, marks: &Marks) -> Result<Delta, StoreError> {
        self.poll_impl(marks).await
    }

    pub(crate) async fn get(&self, kind: DocKind, uid: &Uid) -> Result<Current, StoreError> {
        self.get_impl(kind, uid).await
    }

    pub(crate) async fn raw_current(
        &self,
        kind: DocKind,
        uid: &Uid,
        folder: &FolderId,
    ) -> Result<(Vec<u8>, Etag), StoreError> {
        self.raw_current_impl(kind, uid, folder).await
    }

    pub(crate) async fn create<D: StoreDocument>(
        &self,
        folder: &FolderId,
        doc: &D,
        kind: VersionKind,
        meta: &WriteMeta,
    ) -> Result<Saved, StoreError> {
        self.create_impl(folder, doc, kind, meta).await
    }

    pub(crate) async fn save<D: StoreDocument>(
        &self,
        doc: &D,
        if_match: &Etag,
        expected_folder: &FolderId,
        kind: VersionKind,
        meta: &WriteMeta,
    ) -> Result<Saved, StoreError> {
        self.save_impl(doc, if_match, expected_folder, kind, meta).await
    }

    pub(crate) async fn move_to(
        &self,
        kind: DocKind,
        uid: &Uid,
        folder: &FolderId,
        if_match: &Etag,
        expected_folder: &FolderId,
        meta: &WriteMeta,
    ) -> Result<Saved, StoreError> {
        self.move_impl(kind, uid, folder, if_match, expected_folder, meta).await
    }

    pub(crate) async fn delete(
        &self,
        kind: DocKind,
        uid: &Uid,
        if_match: &Etag,
        expected_folder: &FolderId,
        meta: &WriteMeta,
    ) -> Result<Saved, StoreError> {
        self.delete_impl(kind, uid, if_match, expected_folder, meta).await
    }

    pub(crate) async fn restore(
        &self,
        kind: DocKind,
        uid: &Uid,
        version: u64,
        if_match: Option<&Etag>,
        expected_folder: Option<&FolderId>,
        meta: &WriteMeta,
    ) -> Result<Saved, StoreError> {
        match kind {
            DocKind::Dashboard => {
                self.restore_as::<CanonicalDocument>(uid, version, if_match, expected_folder, meta).await
            }
            DocKind::Alert => self.restore_as::<CanonicalAlert>(uid, version, if_match, expected_folder, meta).await,
        }
    }

    async fn restore_as<D: StoreDocument>(
        &self,
        uid: &Uid,
        version: u64,
        if_match: Option<&Etag>,
        expected_folder: Option<&FolderId>,
        meta: &WriteMeta,
    ) -> Result<Saved, StoreError> {
        // The read and the validation come before the transaction of the write, behind the permits of the checks.
        let read = self.version(D::KIND, uid, version).await?;
        let owned = uid.clone();
        self.note_restore_check();
        let checked = self.off_thread(move || ValidVersion::<D>::check_as(&owned, &read)).await??;
        self.restore_valid(&checked, if_match, expected_folder, meta).await
    }

    pub(crate) async fn restore_valid<D: StoreDocument>(
        &self,
        version: &ValidVersion<D>,
        if_match: Option<&Etag>,
        expected_folder: Option<&FolderId>,
        meta: &WriteMeta,
    ) -> Result<Saved, StoreError> {
        self.restore_impl(version, if_match, expected_folder, meta).await
    }

    pub(crate) async fn history(
        &self,
        kind: DocKind,
        uid: &Uid,
        before: Option<u64>,
        limit: u32,
    ) -> Result<Vec<VersionMeta>, StoreError> {
        self.history_impl(kind, uid, before, limit).await
    }

    pub(crate) async fn version(&self, kind: DocKind, uid: &Uid, version: u64) -> Result<Version, StoreError> {
        self.version_impl(kind, uid, version).await
    }

    pub(crate) async fn create_folder(&self, id: &FolderId, title: &FolderTitle) -> Result<(), StoreError> {
        self.create_folder_impl(id, title).await
    }

    pub(crate) async fn rename_folder(&self, id: &FolderId, title: &FolderTitle) -> Result<(), StoreError> {
        self.rename_folder_impl(id, title).await
    }

    pub(crate) async fn delete_folder(&self, id: &FolderId) -> Result<(), StoreError> {
        self.delete_folder_impl(id).await
    }

    pub(crate) async fn export_begin(&self) -> Result<Exporter, StoreError> {
        Ok(Exporter::Postgres(Box::new(PgExporter::begin(self).await?)))
    }

    pub(crate) async fn import_begin(&self) -> Result<Importer, StoreError> {
        Ok(Importer::Postgres(Box::new(PgImporter::begin(self).await?)))
    }

    pub(crate) async fn entry_probe<D: StoreDocument>(&self, uid: &Uid) -> Result<EntryProbe<D>, StoreError> {
        self.entry_probe_impl::<D>(uid).await
    }

    pub(crate) async fn folder_probe(&self) -> Result<Vec<(FolderState, FolderMark)>, StoreError> {
        self.folder_probe_impl().await
    }

    pub(crate) async fn check_consistency(&self) -> Result<Vec<Problem>, StoreError> {
        self.check_impl().await
    }
}
