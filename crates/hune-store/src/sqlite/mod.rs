// SPDX-License-Identifier: MIT OR Apache-2.0
//! The SQLite backend of the alert state (26.1b): one database file, owned by one process.
//!
//! # What the module owns (rule R4)
//!
//! This module writes the one state database file and its sidecar files: `-wal`, `-shm` and the lock file
//! `<path>.lock`. They are at the path of the configuration (`alerting.state_path`, or `<volume>/.hune/state.sqlite3`).
//! No other module writes a file. SQLite makes no temporary file: `SQLITE_TEMP_STORE=3` (see below).
//!
//! # The library
//!
//! The SQLite library is the C source of `vendor/libsqlite3-sys`, compiled static with these fixed options (the
//! build script `vendor/libsqlite3-sys/build.rs` holds the list and the reasons): serialized threading, no loadable
//! extension (`SQLITE_OMIT_LOAD_EXTENSION`: `load_extension()` does not exist), no shared cache, no deprecated
//! interface, `SQLITE_DQS=0`, foreign keys on, `SQLITE_TRUSTED_SCHEMA=0`, temporary storage in memory only, and
//! `SQLITE_ENABLE_API_ARMOR`. SQLite has no network code. The binary calls `getenv` only for the C library, and
//! `main` clears the environment first (13.23).
//!
//! # Journal mode and synchronous mode
//!
//! The file uses `journal_mode = WAL` and `synchronous = FULL`.
//!
//! - WAL lets the reader connections of the routes read a snapshot while the one writer writes, so a slow chart
//!   query never blocks the leader. A rollback journal would block the readers during a commit.
//! - `synchronous = FULL` syncs the log at each commit. A transaction that returned from `commit` survives a power
//!   loss. The state is small and the writes are a few transactions each second, so the cost is acceptable. With
//!   `NORMAL`, a power loss could lose the last commits: a notification could then be sent twice (the outbox row
//!   would show `pending` again). The notification contract (26.13) needs the commit to hold.
//! - `wal_checkpoint(TRUNCATE)` runs after each retention tick (`StateSession::after_retention`), so the `-wal` file
//!   does not grow without bound. `auto_vacuum = INCREMENTAL` is set when the file is created, and
//!   `incremental_vacuum` runs after the retention deletes.
//! - A WAL database needs shared memory (`-shm`) on a local file system. A network file system is not supported: the
//!   open checks the lock and gives `alert_state.sqlite.locked` or `store.lock_unsupported` when the file system has
//!   no `flock`.
//!
//! # Open, lock and bounds (design 4.3 to 4.6)
//!
//! One writer connection behind a mutex, and a fixed pool of reader connections (the constant `READERS`, not a key).
//! The connections open the file with `OpenFlags` without `SQLITE_OPEN_URI`: a path that starts with `file:` is a file
//! name, never a URI. Statement bounds use `Connection::get_interrupt_handle` and a watchdog thread, never a hook
//! that needs `unsafe` (R5). The lock file is held with `flock` (`rustix`) for the life of the [`SqliteState`].
//!
//! # Mapping of the errors
//!
//! See `crate::state::error`: a `rusqlite::Error` maps to a [`crate::state::StateError`] for the leader side and to
//! a [`crate::types::StoreError`] (`Unavailable`) for the routes.

mod api;
mod codec;
mod engine;
mod error;
mod leader;
mod lock;
mod schema;

use std::collections::HashMap;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use hune_core::alert::state::{AlertState, Incident, OutboxRow, PairRows, RowId, Write};
use hune_core::time::UtcMillis;
use rusqlite::{Connection, OpenFlags};

use self::engine::{Ctx, Inner, Watchdog};
use self::error::Fail;
use self::lock::{LockFail, LockFile};
use crate::postgres::alert_state::LockTry;
use crate::postgres::{SchemaError, SchemaErrorKind};
use crate::state::error::StateError;
use crate::state::types::{
    Buckets, ChannelLast, ChannelTarget, DueRow, Examined, FirstLevel, Gauges, IncidentDetail, IncidentQuery,
    IncidentRow, LeaderFacts, ListedMembers, NewSilence, Point, RenderRows, RetentionRule, RowWaits, RunBucket, RunRow,
    SendRow, SeriesRank, SilenceCreated, SilenceQuery, SilenceRow, SpanRows, StatusRows,
};
use crate::types::StoreError;

pub use self::engine::{MAINTENANCE_TIMEOUT, READERS, STATEMENT_TIMEOUT, VACUUM_PAGES};
pub use self::schema::{APPLICATION_ID, MIN_READER, SCHEMA_VERSION, STEP_SQL};

/// The open of the state file: what the configuration names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqliteOptions {
    /// The path of the database file. The lock file is `<path>.lock`. The parent directory exists: the
    /// configuration check made sure of it (C47). The open creates the file when it does not exist.
    pub path: PathBuf,
}

/// The kind of an open error of the SQLite state file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SqliteOpenErrorKind {
    /// Another process holds the lock file: the code `alert_state.sqlite.locked`.
    Locked,
    /// The file is not a state file of Hune, or its schema is newer than the binary reads, or it is damaged:
    /// the code `alert_state.schema.refused`. A start refusal that a retry does not change.
    Refused,
    /// The file or its directory cannot be read or written, or the file system has no `flock`
    /// (`store.lock_unsupported`): the code `alert_state.sqlite.unavailable`.
    Unavailable,
}

/// An error of the open of the state file. The start of the server stops with it, before it serves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqliteOpenError {
    /// The cause.
    pub kind: SqliteOpenErrorKind,
    /// The configuration key that names the file: `alerting.state_path`, or `storage.volume.path` for the default
    /// file in the volume.
    pub key: &'static str,
    /// The text of the error. It names the key, the path and the reason, and never holds a value of a row.
    pub message: String,
}

impl SqliteOpenError {
    /// The code of the log event of the error.
    pub fn code(&self) -> &'static str {
        match self.kind {
            SqliteOpenErrorKind::Locked => "alert_state.sqlite.locked",
            SqliteOpenErrorKind::Refused => "alert_state.schema.refused",
            SqliteOpenErrorKind::Unavailable => "alert_state.sqlite.unavailable",
        }
    }
}

impl std::fmt::Display for SqliteOpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SqliteOpenError {}

/// The open state file. A clone shares the connections and the lock. The last drop releases the lock.
#[derive(Debug, Clone)]
pub struct SqliteState {
    inner: Arc<Inner>,
}

/// The configuration key of the state file for a path: the default file of a volume or the key `alerting.state_path`.
fn key_of(path: &Path) -> &'static str {
    if path.ends_with(".hune/state.sqlite3") { "storage.volume.path" } else { schema::KEY }
}

fn open_error(kind: SqliteOpenErrorKind, key: &'static str, message: String) -> SqliteOpenError {
    SqliteOpenError { kind, key, message }
}

/// The flags of every connection. There is no `SQLITE_OPEN_URI`: a path that starts with `file:` is a file name.
fn open_flags() -> OpenFlags {
    OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_NO_MUTEX
}

/// The blocking work of the open.
fn open_blocking(path: PathBuf) -> Result<SqliteState, SqliteOpenError> {
    let key = key_of(&path);
    let unavailable = |message: String| open_error(SqliteOpenErrorKind::Unavailable, key, message);
    let lock = match LockFile::acquire(&path) {
        Ok(lock) => lock,
        Err(LockFail::Held(m)) => {
            return Err(open_error(SqliteOpenErrorKind::Locked, key, format!("{key} = {}: {m}", path.display())));
        }
        Err(LockFail::Unsupported(m)) => return Err(unavailable(format!("{key} = {}: {m}", path.display()))),
        Err(LockFail::Io(m)) => return Err(unavailable(format!("{key} = {}: {m}", path.display()))),
    };
    // The file is made here with the mode 0600: the state holds the values of the series. SQLite gives the same mode to
    // the `-wal` and `-shm` files.
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(&path)
        .map_err(|e| unavailable(format!("{key} = {}: cannot open the state file: {e}", path.display())))?;
    let writer = Connection::open_with_flags(&path, open_flags()).map_err(|e| {
        unavailable(format!("{key} = {}: cannot open the state file: {}", path.display(), error::describe(&e)))
    })?;
    if let Err(fail) = schema::prepare_writer(&writer, &path, key) {
        let kind = if fail.refused { SqliteOpenErrorKind::Refused } else { SqliteOpenErrorKind::Unavailable };
        return Err(open_error(kind, key, fail.message));
    }
    let mut readers = Vec::with_capacity(READERS);
    for _ in 0..READERS {
        let reader = Connection::open_with_flags(&path, open_flags()).map_err(|e| {
            unavailable(format!("{key} = {}: cannot open a reader: {}", path.display(), error::describe(&e)))
        })?;
        schema::reader_pragmas(&reader).map_err(|e| {
            unavailable(format!(
                "{key} = {}: cannot set the pragmas of a reader: {}",
                path.display(),
                error::describe(&e)
            ))
        })?;
        readers.push(reader);
    }
    let identity = rustix::fs::stat(&path)
        .map(|s| (s.st_dev, s.st_ino))
        .map_err(|e| unavailable(format!("{key} = {}: cannot read the state file: {e}", path.display())))?;
    let wd = Watchdog::start()
        .map_err(|e| unavailable(format!("{key} = {}: cannot start the statement watchdog: {e}", path.display())))?;
    Ok(SqliteState { inner: Arc::new(Inner::new(path, key, writer, readers, wd, identity, lock)) })
}

/// The size of the database file and of its `-wal` file.
fn file_bytes(path: &Path) -> Result<u64, StateError> {
    let size = |p: &Path, must: bool| match std::fs::metadata(p) {
        Ok(m) => Ok(m.len()),
        Err(e) if !must && e.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(StateError::Db {
            sqlstate: None,
            message: format!("cannot read the size of {}: {e}", p.display()),
            broken: false,
        }),
    };
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    Ok(size(path, true)? + size(Path::new(&wal), false)?)
}

/// The result of a blocking task, or the failure of the task.
fn joined<T>(r: Result<Result<T, Fail>, tokio::task::JoinError>) -> Result<T, Fail> {
    r.map_err(|e| Fail::Task(format!("the blocking task failed: {e}")))?
}

impl SqliteState {
    /// Opens the file: takes the lock `<path>.lock` (`LOCK_EX | LOCK_NB`), checks `application_id`, creates or
    /// migrates the schema in one transaction (4.5), and sets the pragmas (4.1). The work is blocking and runs in
    /// `spawn_blocking`.
    ///
    /// The key of an error is `storage.volume.path` when the path ends with `.hune/state.sqlite3`, else
    /// `alerting.state_path`. `SqliteOptions` has no key field: a caller that knows the key sets the public field
    /// `key` of the error.
    pub async fn open(options: &SqliteOptions) -> Result<SqliteState, SqliteOpenError> {
        let path = options.path.clone();
        let key = key_of(&path);
        match tokio::task::spawn_blocking(move || open_blocking(path)).await {
            Ok(result) => result,
            Err(e) => Err(open_error(
                SqliteOpenErrorKind::Unavailable,
                key,
                format!("{key}: the open of the state file failed: {e}"),
            )),
        }
    }

    /// The path of the database file.
    pub fn path(&self) -> &std::path::Path {
        &self.inner.path
    }

    /// The size of the database file and of its `-wal` file, in bytes: the gauge `hune_alert_state_bytes`.
    pub fn size_bytes(&self) -> Result<u64, StateError> {
        file_bytes(&self.inner.path)
    }

    /// The writer of the leader. There is one session: a second call while a session exists gives
    /// `StateError::Unsupported("a session of the state file exists")`. The session releases the writer when it drops.
    pub fn session(&self) -> Result<SqliteSession, StateError> {
        if self.inner.session_taken.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err() {
            return Err(StateError::Unsupported("a session of the state file exists"));
        }
        Ok(SqliteSession { inner: self.inner.clone(), closed: false })
    }

    /// Runs a read on a reader connection: one snapshot, one blocking task.
    async fn read<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Ctx<'_>) -> Result<T, Fail> + Send + 'static,
    ) -> Result<T, StoreError> {
        let permit = self.inner.reader_permit().await;
        let inner = self.inner.clone();
        let task = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            inner.run_reader(f)
        });
        Ok(joined(task.await)?)
    }

    /// Runs a write of a route on the writer. The write waits on the gate: it never runs inside a transaction of the
    /// leader, and the leader never waits for it inside a transaction.
    async fn write<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Ctx<'_>) -> Result<T, Fail> + Send + 'static,
    ) -> Result<T, StoreError> {
        let gate = self.inner.gate.clone().lock_owned().await;
        let inner = self.inner.clone();
        let limit = inner.timeout();
        let task = tokio::task::spawn_blocking(move || {
            let _gate = gate;
            inner.run_writer(limit, f)
        });
        Ok(joined(task.await)?)
    }

    /// Sets the bound of the statements. A test makes it short to see the interrupt.
    #[doc(hidden)]
    pub fn set_statement_timeout(&self, bound: std::time::Duration) {
        self.inner.set_timeout(bound);
    }

    /// Runs one query on a reader connection and gives the first column of the first row. A test uses it to see
    /// the bound of a read.
    #[doc(hidden)]
    pub async fn test_read(&self, sql: &str) -> Result<i64, StoreError> {
        let sql = sql.to_owned();
        self.read(move |c| Ok(c.query_row(&sql, [], |r| r.get::<_, i64>(0))?)).await
    }

    /// Runs one statement batch on the writer, as a write of a route. A test uses it to see the bound of a write.
    #[doc(hidden)]
    pub async fn test_write(&self, sql: &str) -> Result<(), StoreError> {
        let sql = sql.to_owned();
        self.write(move |c| Ok(c.execute_batch(&sql)?)).await
    }

    // ------------------------------------------------------------------ the routes (the 21 methods of AlertApi)

    /// `LeaderFacts` of 30.4: `locked` is `true` (this process holds the lock of the file).
    pub async fn alert_leader(&self) -> Result<LeaderFacts, StoreError> {
        self.read(|c| api::leader(c)).await
    }

    /// See `PgStore::alert_status_rows`. The field `toggles` stays empty (see `AlertApi`).
    pub async fn alert_status_rows(
        &self,
        uids: &[String],
        folders: &[String],
        now: UtcMillis,
        max_series: i64,
    ) -> Result<StatusRows, StoreError> {
        let (uids, folders) = (uids.to_vec(), folders.to_vec());
        self.read(move |c| api::status_rows(c, &uids, &folders, now, max_series)).await
    }

    /// See `PgStore::alert_members_outside`.
    pub async fn alert_members_outside(&self, incident: &str, keys: &[String]) -> Result<i64, StoreError> {
        let (incident, keys) = (incident.to_owned(), keys.to_vec());
        self.read(move |c| api::members_outside(c, &incident, &keys)).await
    }

    /// See `PgStore::alert_incident_rows`.
    pub async fn alert_incident_rows(&self, query: &IncidentQuery) -> Result<Vec<IncidentRow>, StoreError> {
        let query = query.clone();
        self.read(move |c| api::incident_rows(c, &query)).await
    }

    /// See `PgStore::alert_incident`.
    pub async fn alert_incident(&self, id: &str) -> Result<Option<IncidentRow>, StoreError> {
        let id = id.to_owned();
        self.read(move |c| api::incident(c, &id)).await
    }

    /// See `PgStore::alert_listed_members`.
    pub async fn alert_listed_members(
        &self,
        ids: &[String],
        max: i64,
    ) -> Result<HashMap<String, ListedMembers>, StoreError> {
        let ids = ids.to_vec();
        self.read(move |c| api::listed_members(c, &ids, max)).await
    }

    /// See `PgStore::alert_incident_detail`.
    pub async fn alert_incident_detail(
        &self,
        id: &str,
        max_members: i64,
        max_transitions: i64,
        max_messages: i64,
    ) -> Result<IncidentDetail, StoreError> {
        let id = id.to_owned();
        self.read(move |c| api::incident_detail(c, &id, max_members, max_transitions, max_messages)).await
    }

    /// See `PgStore::alert_silence_create`.
    pub async fn alert_silence_create(
        &self,
        new: &NewSilence,
        max_active: i64,
        max_per_hour: i64,
    ) -> Result<SilenceCreated, StoreError> {
        let new = new.clone();
        self.write(move |c| api::silence_create(c, &new, max_active, max_per_hour)).await
    }

    /// See `PgStore::alert_silence`.
    pub async fn alert_silence(&self, id: &str) -> Result<Option<SilenceRow>, StoreError> {
        let id = id.to_owned();
        self.read(move |c| api::silence(c, &id)).await
    }

    /// See `PgStore::alert_silence_cancel`.
    pub async fn alert_silence_cancel(
        &self,
        id: &str,
        by: &str,
        now: UtcMillis,
    ) -> Result<Option<SilenceRow>, StoreError> {
        let (id, by) = (id.to_owned(), by.to_owned());
        self.write(move |c| api::silence_cancel(c, &id, &by, now)).await
    }

    /// See `PgStore::alert_silence_rows`.
    pub async fn alert_silence_rows(&self, query: &SilenceQuery) -> Result<Vec<SilenceRow>, StoreError> {
        let query = query.clone();
        self.read(move |c| api::silence_rows(c, &query)).await
    }

    /// See `PgStore::alert_value_ranks`.
    pub async fn alert_value_ranks(&self, uid: &str, b: &Buckets) -> Result<(Vec<SeriesRank>, Examined), StoreError> {
        let (uid, b) = (uid.to_owned(), *b);
        self.read(move |c| api::value_ranks(c, &uid, &b)).await
    }

    /// See `PgStore::alert_value_points`.
    pub async fn alert_value_points(
        &self,
        uid: &str,
        b: &Buckets,
        keys: &[String],
    ) -> Result<HashMap<String, Vec<Point>>, StoreError> {
        let (uid, b, keys) = (uid.to_owned(), *b, keys.to_vec());
        self.read(move |c| api::value_points(c, &uid, &b, &keys)).await
    }

    /// See `PgStore::alert_folder_points`.
    pub async fn alert_folder_points(
        &self,
        alerts: &[(String, Option<FirstLevel>)],
        b: &Buckets,
    ) -> Result<(HashMap<String, Vec<Point>>, Examined), StoreError> {
        let (alerts, b) = (alerts.to_vec(), *b);
        self.read(move |c| api::folder_points(c, &alerts, &b)).await
    }

    /// See `PgStore::alert_run_buckets`.
    pub async fn alert_run_buckets(
        &self,
        uid: &str,
        b: &Buckets,
        slow_ms: i32,
    ) -> Result<(Vec<RunBucket>, Examined), StoreError> {
        let (uid, b) = (uid.to_owned(), *b);
        self.read(move |c| api::run_buckets(c, &uid, &b, slow_ms)).await
    }

    /// See `PgStore::alert_span_rows`. The field `toggles` stays empty (see `AlertApi`).
    pub async fn alert_span_rows(
        &self,
        uid: &str,
        folder: &str,
        from: UtcMillis,
        to: UtcMillis,
        now: UtcMillis,
        max: i64,
    ) -> Result<SpanRows, StoreError> {
        let (uid, folder) = (uid.to_owned(), folder.to_owned());
        self.read(move |c| api::span_rows(c, &uid, &folder, from, to, now, max)).await
    }

    /// See `PgStore::alert_channel_last`.
    pub async fn alert_channel_last(&self, names: &[String], max: i64) -> Result<Vec<ChannelLast>, StoreError> {
        let names = names.to_vec();
        self.read(move |c| api::channel_last(c, &names, max)).await
    }

    /// See `PgStore::alert_channel_sends`.
    pub async fn alert_channel_sends(
        &self,
        channel: &str,
        failed_only: bool,
        limit: i64,
        max_examined: i64,
    ) -> Result<Vec<SendRow>, StoreError> {
        let channel = channel.to_owned();
        self.read(move |c| api::channel_sends(c, &channel, failed_only, limit, max_examined)).await
    }

    /// See `PgStore::alert_channel_target`.
    pub async fn alert_channel_target(&self, channel: &str) -> Result<Option<ChannelTarget>, StoreError> {
        let channel = channel.to_owned();
        self.read(move |c| api::channel_target(c, &channel)).await
    }

    /// See `PgStore::alert_channel_targets`.
    pub async fn alert_channel_targets(&self, names: &[String]) -> Result<Vec<ChannelTarget>, StoreError> {
        let names = names.to_vec();
        self.read(move |c| api::channel_targets(c, &names)).await
    }

    /// See `PgStore::alert_channel_target_set`.
    pub async fn alert_channel_target_set(&self, new: &ChannelTarget) -> Result<ChannelTarget, StoreError> {
        let new = new.clone();
        self.write(move |c| api::channel_target_set(c, &new)).await
    }
}

/// What a [`SqliteEnd`] does when the watchdog calls it.
#[derive(Debug, Clone)]
enum EndAction {
    /// Stops the process with `std::process::abort()`.
    Abort,
    /// Sets the flag (tests).
    Flag(Arc<AtomicBool>),
}

/// The end handle of a SQLite session, for the watchdog of 26.10 rule 12. There is no connection to cut, so a stuck
/// scheduler on the only instance is an outage either way (decision Q4 of the design): [`SqliteEnd::end`] stops the
/// process with `std::process::abort()`, and a supervisor restarts it. The caller logs `alerting.leader.stuck` first.
#[derive(Debug, Clone)]
pub struct SqliteEnd {
    action: EndAction,
}

impl SqliteEnd {
    /// The handle of the real process: [`SqliteEnd::end`] aborts.
    pub fn abort() -> SqliteEnd {
        SqliteEnd { action: EndAction::Abort }
    }

    /// A handle for the tests: [`SqliteEnd::end`] sets `flag` and returns.
    pub fn flag(flag: Arc<AtomicBool>) -> SqliteEnd {
        SqliteEnd { action: EndAction::Flag(flag) }
    }

    /// Ends the session: aborts the process, or sets the flag of a test handle.
    pub fn end(&self) {
        match &self.action {
            EndAction::Abort => std::process::abort(),
            EndAction::Flag(flag) => flag.store(true, std::sync::atomic::Ordering::SeqCst),
        }
    }
}

/// The writer of the leader on the open file. The queue of 26.10 rule 7 holds it. It owns the right to use the
/// writer connection: the transactions of the routes (`alert_silence_create`, `alert_silence_cancel`,
/// `alert_channel_target_set`) wait for it with an async gate, so they never run inside a transaction of the leader.
#[derive(Debug)]
pub struct SqliteSession {
    inner: Arc<Inner>,
    closed: bool,
}

/// The error of a call on a closed session.
fn closed() -> StateError {
    StateError::Unsupported("the session of the state file is closed")
}

impl SqliteSession {
    /// Runs `f` on the writer outside a transaction, after the gate. The session is `&mut`, so no transaction is open.
    async fn run<T: Send + 'static>(
        &mut self,
        limit: Option<std::time::Duration>,
        f: impl FnOnce(&Ctx<'_>) -> Result<T, Fail> + Send + 'static,
    ) -> Result<T, StateError> {
        if self.closed {
            return Err(closed());
        }
        let gate = self.inner.gate.clone().lock_owned().await;
        let inner = self.inner.clone();
        let limit = limit.unwrap_or_else(|| inner.timeout());
        let task = tokio::task::spawn_blocking(move || {
            let _gate = gate;
            inner.run_writer(limit, f)
        });
        Ok(joined(task.await)?)
    }

    /// `false` while the writer is usable. `true` after `close`.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// The end handle for the watchdog: [`SqliteEnd::abort`].
    pub fn end_handle(&self) -> SqliteEnd {
        SqliteEnd::abort()
    }

    /// Releases the writer. The lock file stays held by the [`SqliteState`].
    pub fn close(&mut self) {
        if !self.closed {
            self.closed = true;
            self.inner.session_taken.store(false, Ordering::SeqCst);
        }
    }

    /// The counts of the gauges of 26.20, outside a transaction. See `LockSession::gauges`.
    pub async fn gauges(&mut self, now: SystemTime) -> Result<Gauges, StateError> {
        self.run(None, move |c| leader::gauges(c, now)).await
    }

    /// Always `None`: the process has no backend pid.
    pub fn pid(&self) -> Option<i32> {
        None
    }

    /// Reads the version row and checks the window of the binary (4.5). A file outside the window gives
    /// `Refused` with the key `alerting.state_path`. A failed read gives `Temporary`.
    pub async fn check_window(&mut self) -> Result<(), SchemaError> {
        let key = self.inner.key;
        match self.run(None, move |c| Ok(schema::check_window(c, key))).await {
            Ok(verdict) => verdict,
            Err(e) => Err(SchemaError {
                kind: SchemaErrorKind::Temporary,
                key,
                message: format!("{key}: the schema check failed: {e}"),
                sqlstate: None,
            }),
        }
    }

    /// Always `Granted { pid: 0 }`: the process holds the lock of the file since the open.
    pub async fn try_lock(&mut self) -> Result<LockTry, StateError> {
        if self.closed {
            return Err(closed());
        }
        Ok(LockTry::Granted { pid: 0 })
    }

    /// Checks that the writer answers (`SELECT 1` on the writer connection) and that the lock file is still held.
    pub async fn check(&mut self) -> Result<(), StateError> {
        let inner = self.inner.clone();
        let files = self
            .run(None, move |c| {
                c.query_row("SELECT 1", [], |r| r.get::<_, i64>(0))?;
                Ok(inner.check_files())
            })
            .await?;
        files.map_err(|message| StateError::Db { sqlstate: None, message, broken: true })
    }

    /// Does nothing: the lock is held until the last drop of the [`SqliteState`].
    pub async fn unlock(&mut self) -> Result<(), StateError> {
        Ok(())
    }

    /// Starts a transaction with `BEGIN IMMEDIATE` on the writer.
    pub async fn begin(&mut self) -> Result<SqliteTx<'_>, StateError> {
        if self.closed {
            return Err(closed());
        }
        let gate = self.inner.gate.clone().lock_owned().await;
        let inner = self.inner.clone();
        let task = {
            let inner = inner.clone();
            tokio::task::spawn_blocking(move || inner.begin())
        };
        // A failed begin drops the gate here, so the writer is free again.
        let id = joined(task.await)?;
        Ok(SqliteTx { _session: self, inner, id, _gate: gate })
    }

    /// After a retention tick: `PRAGMA incremental_vacuum` and `PRAGMA wal_checkpoint(TRUNCATE)` (4.6). The vacuum
    /// comes first: it writes pages to the log, and the checkpoint then empties the log.
    pub async fn after_retention(&mut self) -> Result<(), StateError> {
        self.run(Some(MAINTENANCE_TIMEOUT), |c| {
            c.execute_batch(&format!("PRAGMA incremental_vacuum({VACUUM_PAGES})"))?;
            // The checkpoint answers busy (1) when a reader holds a snapshot: the next tick tries again.
            c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get::<_, i64>(0))?;
            Ok(())
        })
        .await
    }

    /// The size of the database file and of its `-wal` file in bytes (`hune_alert_state_bytes`).
    pub async fn size_bytes(&mut self) -> Result<u64, StateError> {
        if self.closed {
            return Err(closed());
        }
        file_bytes(&self.inner.path)
    }
}

impl Drop for SqliteSession {
    fn drop(&mut self) {
        self.close();
    }
}

/// One transaction of the leader on the writer. A drop with no `commit` rolls back (the drop runs `ROLLBACK`
/// itself: it is short, and the next `BEGIN IMMEDIATE` must see the rollback done).
#[derive(Debug)]
pub struct SqliteTx<'a> {
    _session: &'a mut SqliteSession,
    inner: Arc<Inner>,
    id: u64,
    /// The gate of the writer. It drops after the rollback of the `Drop` below.
    _gate: tokio::sync::OwnedMutexGuard<()>,
}

impl Drop for SqliteTx<'_> {
    fn drop(&mut self) {
        // A no-op after a commit, or when SQLite ended the transaction.
        self.inner.rollback(self.id);
    }
}

impl SqliteTx<'_> {
    /// Runs `f` in this transaction, in one blocking task.
    async fn run<T: Send + 'static>(
        &mut self,
        f: impl FnOnce(&Ctx<'_>) -> Result<T, Fail> + Send + 'static,
    ) -> Result<T, StateError> {
        let inner = self.inner.clone();
        let id = self.id;
        let task = tokio::task::spawn_blocking(move || inner.run_tx(id, f));
        Ok(joined(task.await)?)
    }

    /// Commits the transaction. An error here has an unknown outcome (26.12 rule 2).
    pub async fn commit(self) -> Result<(), StateError> {
        let inner = self.inner.clone();
        let id = self.id;
        let task = tokio::task::spawn_blocking(move || inner.commit(id));
        Ok(joined(task.await)?)
    }

    /// See `StateTx::read_alert`.
    pub async fn read_alert(&mut self, uid: &str) -> Result<AlertState, StateError> {
        let uid = uid.to_owned();
        self.run(move |c| leader::read_alert(c, &uid)).await
    }

    /// See `StateTx::apply`.
    pub async fn apply(&mut self, uid: &str, writes: &[Write]) -> Result<(), StateError> {
        let (uid, writes) = (uid.to_owned(), writes.to_vec());
        self.run(move |c| leader::apply(c, &uid, &writes)).await
    }

    /// See `StateTx::bound_due_times`.
    pub async fn bound_due_times(&mut self, now: UtcMillis, waits: &RowWaits) -> Result<u64, StateError> {
        let waits = *waits;
        self.run(move |c| leader::bound_due_times(c, now, &waits)).await
    }

    /// See `StateTx::due_rows`.
    pub async fn due_rows(&mut self, now: UtcMillis, limit: i64) -> Result<Vec<DueRow>, StateError> {
        self.run(move |c| leader::due_rows(c, now, limit)).await
    }

    /// See `StateTx::outbox_row`.
    pub async fn outbox_row(&mut self, id: RowId) -> Result<Option<DueRow>, StateError> {
        self.run(move |c| leader::outbox_by_id(c, id)).await
    }

    /// See `StateTx::render_rows`.
    pub async fn render_rows(
        &mut self,
        row: &OutboxRow,
        uid: &str,
        folder: &str,
        now: UtcMillis,
    ) -> Result<RenderRows, StateError> {
        let (row, uid, folder) = (row.clone(), uid.to_owned(), folder.to_owned());
        self.run(move |c| leader::render_rows(c, &row, &uid, &folder, now)).await
    }

    /// See `StateTx::repeat_candidates`.
    pub async fn repeat_candidates(
        &mut self,
        now: UtcMillis,
        interval_ms: i64,
        limit: i64,
    ) -> Result<Vec<(Incident, Vec<PairRows>)>, StateError> {
        self.run(move |c| leader::repeat_candidates(c, now, interval_ms, limit)).await
    }

    /// See `StateTx::run_rows`.
    pub async fn run_rows(&mut self) -> Result<Vec<RunRow>, StateError> {
        self.run(|c| leader::run_rows(c)).await
    }

    /// See `StateTx::uids_with_state`.
    pub async fn uids_with_state(&mut self) -> Result<Vec<String>, StateError> {
        self.run(|c| leader::uids_with_state(c)).await
    }

    /// See `StateTx::open_incidents`.
    pub async fn open_incidents(&mut self) -> Result<u64, StateError> {
        self.run(|c| leader::open_incidents(c)).await
    }

    /// See `StateTx::retention_batch`.
    pub async fn retention_batch(
        &mut self,
        rule: RetentionRule,
        cutoff: SystemTime,
        batch: i64,
    ) -> Result<u64, StateError> {
        self.run(move |c| leader::retention_batch(c, rule, cutoff, batch)).await
    }

    /// See `StateTx::oldest`.
    pub async fn oldest(&mut self, rule: RetentionRule) -> Result<Option<UtcMillis>, StateError> {
        self.run(move |c| leader::oldest(c, rule)).await
    }

    /// Runs one statement batch in the transaction. A test uses it to see the bound and the rollback.
    #[doc(hidden)]
    pub async fn test_exec(&mut self, sql: &str) -> Result<(), StateError> {
        let sql = sql.to_owned();
        self.run(move |c| Ok(c.execute_batch(&sql)?)).await
    }
}
