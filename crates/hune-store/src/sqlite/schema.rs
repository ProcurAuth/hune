// SPDX-License-Identifier: MIT OR Apache-2.0
//! The schema work of the state file (26.1b, design 4.5): the steps, the version row, the window of the readers and
//! the pragmas of the first connection.
//!
//! The steps are the files `schema/sqlite/step-000N.sql`. They have the numbers of the PostgreSQL steps. Each step
//! before step 6 only adds (expand only), and a test lints the text. Step 6 makes two tables again and drops one
//! (26.3b): the runner turns the foreign keys off for the work and checks them before the commit. A new file gets
//! every step in one transaction. An older file gets the missing steps in one transaction. The runner writes the version row and `PRAGMA user_version` in that
//! transaction, so a crash leaves the old schema or the new one, never a part.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::Connection;
use rusqlite::ffi::ErrorCode;

use crate::postgres::{SchemaError, SchemaErrorKind};

/// The schema number of this binary (M). It equals the schema number of PostgreSQL: a test checks it.
pub const SCHEMA_VERSION: i32 = 6;

/// The lowest schema number that can use the schema that this binary makes (K). Steps 4 and 5 only add. Step 6 drops a
/// table that a binary of schema 5 reads, so K is 6 (26.1b rule 10).
pub const MIN_READER: i32 = 6;

/// The first schema number that has the column `min_reader`.
const FIRST_WINDOW: i32 = 3;

/// The value of `PRAGMA application_id` of a state file: the four bytes `HUNE`.
pub const APPLICATION_ID: i32 = 0x4855_4e45;

/// The SQL of each step: the step number and its text.
#[doc(hidden)]
pub const STEP_SQL: &[(i32, &str)] = &[
    (1, include_str!("../../schema/sqlite/step-0001.sql")),
    (2, include_str!("../../schema/sqlite/step-0002.sql")),
    (3, include_str!("../../schema/sqlite/step-0003.sql")),
    (4, include_str!("../../schema/sqlite/step-0004.sql")),
    (5, include_str!("../../schema/sqlite/step-0005.sql")),
    (6, include_str!("../../schema/sqlite/step-0006.sql")),
];

/// The first step that needs the foreign keys off, because it makes tables again (26.3b rule 8).
const FIRST_REBUILD_STEP: i32 = 6;

/// The key that the errors of the schema work name.
pub(super) const KEY: &str = "alerting.state_path";

/// A failure of the open of the file.
#[derive(Debug)]
pub(super) struct OpenFail {
    /// `true` for a refusal that a retry does not change: a foreign file, a newer schema, a damaged file.
    pub refused: bool,
    pub message: String,
}

impl OpenFail {
    fn refused(message: String) -> OpenFail {
        OpenFail { refused: true, message }
    }

    fn unavailable(message: String) -> OpenFail {
        OpenFail { refused: false, message }
    }
}

/// The class of a SQLite failure at the open: a refusal for a file that is not a state file, else unavailable.
fn classify(key: &str, path: &Path, what: &str, e: &rusqlite::Error) -> OpenFail {
    let text = super::error::describe(e);
    let refused = matches!(
        e,
        rusqlite::Error::SqliteFailure(err, _)
            if matches!(
                err.code,
                ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt | ErrorCode::Unknown | ErrorCode::ConstraintViolation
            )
    );
    let message = format!("{key} = {}: {what}: {text}", path.display());
    if refused { OpenFail::refused(message) } else { OpenFail::unavailable(message) }
}

/// The microseconds since 1970-01-01T00:00:00Z at this moment.
fn now_us() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_micros()).unwrap_or(i64::MAX))
}

/// What the file holds, read before any change.
enum Found {
    /// No object, no application id: a new file, or a file that an open left empty.
    Fresh,
    /// A state file of Hune.
    Ours,
    /// A file of another application, or a SQLite file that holds other tables.
    Foreign { application_id: i64, objects: i64 },
}

fn inspect(conn: &Connection) -> Result<(Found, i64), rusqlite::Error> {
    let application_id: i64 = conn.query_row("PRAGMA application_id", [], |r| r.get(0))?;
    let user_version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let objects: i64 = conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get(0))?;
    let found = if application_id == i64::from(APPLICATION_ID) {
        Found::Ours
    } else if application_id == 0 && user_version == 0 && objects == 0 {
        Found::Fresh
    } else {
        Found::Foreign { application_id, objects }
    };
    Ok((found, user_version))
}

/// Reads the version row: the schema number, and `min_reader` when the schema has the column.
fn read_version(conn: &Connection) -> Result<(i32, Option<i32>), rusqlite::Error> {
    let version: i32 = conn.query_row("SELECT version FROM hune_meta WHERE id = 1", [], |r| r.get(0))?;
    let reader = if version >= FIRST_WINDOW {
        conn.query_row("SELECT min_reader FROM hune_meta WHERE id = 1", [], |r| r.get::<_, Option<i32>>(0))?
    } else {
        None
    };
    Ok((version, reader))
}

/// The verdict of the window K <= M <= N on a version row (26.1b, 5.30): `Refused` when the schema left the window of
/// the binary. N is the schema number of the file, K its `min_reader`, and M the schema number of the binary.
pub(super) fn window_verdict(key: &'static str, found: i32, reader: Option<i32>, m: i32) -> Result<(), SchemaError> {
    let refused = |message: String| SchemaError {
        kind: SchemaErrorKind::Refused,
        key,
        message: format!("{key}: {message}"),
        sqlstate: None,
    };
    if found < m {
        return Err(refused(format!(
            "the schema number {found} is lower than the schema number {m} of this binary; the schema left the window"
        )));
    }
    if found < FIRST_WINDOW {
        return Ok(());
    }
    match reader {
        None => Err(refused(format!("the schema number {found} has no usable min_reader; the schema is partial"))),
        Some(k) if k > found => {
            Err(refused(format!("the schema number {found} has no usable min_reader; the schema is partial")))
        }
        Some(k) if k > m => Err(refused(format!(
            "the schema number {found} has min_reader {k}, above the schema number {m} of this binary; the schema left the window"
        ))),
        Some(_) => Ok(()),
    }
}

/// The window check of a session (26.1a rule 12): reads the version row on `conn`.
pub(super) fn check_window(conn: &Connection, key: &'static str) -> Result<(), SchemaError> {
    match read_version(conn) {
        Ok((found, reader)) => window_verdict(key, found, reader, SCHEMA_VERSION),
        Err(e) => {
            let missing = matches!(&e, rusqlite::Error::QueryReturnedNoRows)
                || matches!(&e, rusqlite::Error::SqliteFailure(err, Some(m))
                    if err.code == ErrorCode::Unknown && m.contains("no such table"));
            let kind = if missing { SchemaErrorKind::Refused } else { SchemaErrorKind::Temporary };
            let what = if missing { "the version row of the state file is gone" } else { "the schema check failed" };
            Err(SchemaError {
                kind,
                key,
                message: format!("{key}: {what}: {}", super::error::describe(&e)),
                sqlstate: None,
            })
        }
    }
}

/// Runs the steps after `from` and writes the version row, in the transaction of the caller.
fn run_steps(conn: &Connection, from: i32) -> Result<(), rusqlite::Error> {
    for (number, sql) in STEP_SQL {
        if *number > from {
            conn.execute_batch(sql)?;
        }
    }
    conn.execute(
        "INSERT INTO hune_meta (id, version, updated_at, min_reader) VALUES (1, ?1, ?2, ?3)
         ON CONFLICT (id) DO UPDATE SET version = excluded.version, updated_at = excluded.updated_at,
                                        min_reader = max(coalesce(hune_meta.min_reader, 0), excluded.min_reader)",
        rusqlite::params![SCHEMA_VERSION, now_us(), MIN_READER],
    )?;
    conn.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION}"))
}

/// Checks the foreign keys of the whole file (`PRAGMA foreign_key_check`). A row in the result is a failure: the
/// text names the table, never a value (26.3b rule 8).
fn check_foreign_keys(conn: &Connection) -> Result<(), rusqlite::Error> {
    let mut statement = conn.prepare("PRAGMA foreign_key_check")?;
    let mut rows = statement.query([])?;
    if let Some(row) = rows.next()? {
        let table: String = row.get(0)?;
        return Err(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY),
            Some(format!("the foreign key check after the steps found a row of the table {table} with no parent")),
        ));
    }
    Ok(())
}

/// One transaction: the steps after `from` (0 for a new file), the version row and the application id. A run that
/// reaches step 6 turns the foreign keys off outside the transaction (the pragma has no effect inside it), checks them
/// before the commit, and turns them on again.
fn migrate(conn: &Connection, from: i32, fresh: bool) -> Result<(), rusqlite::Error> {
    let rebuild = from < FIRST_REBUILD_STEP;
    if rebuild {
        conn.execute_batch("PRAGMA foreign_keys = OFF")?;
    }
    let result = (|| {
        conn.execute_batch("BEGIN IMMEDIATE")?;
        let work = (|| {
            if fresh {
                conn.execute_batch(&format!("PRAGMA application_id = {APPLICATION_ID}"))?;
            }
            run_steps(conn, from)?;
            if rebuild { check_foreign_keys(conn) } else { Ok(()) }
        })();
        match work {
            Ok(()) => conn.execute_batch("COMMIT").inspect_err(|_| drop(conn.execute_batch("ROLLBACK"))),
            Err(e) => {
                // A failed statement can leave the transaction open: the rollback is the clean state.
                drop(conn.execute_batch("ROLLBACK"));
                Err(e)
            }
        }
    })();
    if rebuild {
        conn.execute_batch("PRAGMA foreign_keys = ON")?;
    }
    result
}

/// The pragmas that every connection of the file sets, except the journal mode and the mode of the file.
pub(super) fn connection_pragmas(conn: &Connection) -> Result<(), rusqlite::Error> {
    // The default busy handler of the binding waits 5 s. One process owns the file, so a busy error is a bug.
    conn.busy_timeout(std::time::Duration::ZERO)?;
    conn.set_prepared_statement_cache_capacity(128);
    conn.execute_batch(
        "PRAGMA foreign_keys = ON; PRAGMA trusted_schema = OFF; PRAGMA cell_size_check = ON; \
         PRAGMA secure_delete = OFF; PRAGMA synchronous = FULL",
    )
}

/// The work of the first connection: reads the file, refuses a file that is not a state file, sets the journal mode
/// and the pragmas, and creates or migrates the schema in one transaction (design 4.5).
pub(super) fn prepare_writer(conn: &Connection, path: &Path, key: &'static str) -> Result<(), OpenFail> {
    connection_pragmas(conn).map_err(|e| classify(key, path, "cannot set the pragmas", &e))?;
    let (found, user_version) = inspect(conn).map_err(|e| classify(key, path, "cannot read the file", &e))?;
    let (from, fresh) = match found {
        Found::Foreign { application_id, objects } => {
            return Err(OpenFail::refused(format!(
                "{key} = {}: the file is not a state file of Hune: the application id is {application_id} and the \
                 file holds {objects} objects; Hune never changes a file of another application",
                path.display()
            )));
        }
        Found::Fresh => {
            // The auto vacuum mode is fixed when the first page is written: it comes before the journal mode.
            conn.execute_batch("PRAGMA auto_vacuum = INCREMENTAL")
                .map_err(|e| classify(key, path, "cannot set the auto vacuum mode", &e))?;
            (0, true)
        }
        Found::Ours => {
            let (version, reader) = read_version(conn).map_err(|e| {
                OpenFail::refused(format!(
                    "{key} = {}: the version row of the state file cannot be read: {}",
                    path.display(),
                    super::error::describe(&e)
                ))
            })?;
            if i64::from(version) != user_version {
                return Err(OpenFail::refused(format!(
                    "{key} = {}: user_version {user_version} differs from the schema number {version} of hune_meta; the file is partial",
                    path.display()
                )));
            }
            // An older file is not a refusal: the steps below bring it to this binary. A file at this number or
            // above must be inside the window.
            if version >= SCHEMA_VERSION {
                window_verdict(key, version, reader, SCHEMA_VERSION)
                    .map_err(|e| OpenFail::refused(format!("{} (file {})", e.message, path.display())))?;
            }
            (version, false)
        }
    };
    let mode: String = conn
        .query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))
        .map_err(|e| classify(key, path, "cannot set the journal mode", &e))?;
    if !mode.eq_ignore_ascii_case("wal") {
        return Err(OpenFail::unavailable(format!(
            "{key} = {}: the journal mode is {mode}, not wal; the file system does not support the write-ahead log",
            path.display()
        )));
    }
    if fresh {
        let vacuum: i64 = conn
            .query_row("PRAGMA auto_vacuum", [], |r| r.get(0))
            .map_err(|e| classify(key, path, "cannot read the auto vacuum mode", &e))?;
        if vacuum != 2 {
            // A file that an open left empty, with another mode: no table yet, so the rebuild is short.
            conn.execute_batch("PRAGMA auto_vacuum = INCREMENTAL; VACUUM")
                .map_err(|e| classify(key, path, "cannot set the auto vacuum mode", &e))?;
        }
    }
    if from < SCHEMA_VERSION {
        migrate(conn, from, fresh).map_err(|e| classify(key, path, "the schema work failed", &e))?;
    }
    Ok(())
}

/// The pragmas of a reader connection, after the schema work.
pub(super) fn reader_pragmas(conn: &Connection) -> Result<(), rusqlite::Error> {
    connection_pragmas(conn)?;
    conn.execute_batch("PRAGMA query_only = ON")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_numbers_are_the_numbers_of_postgresql() {
        assert_eq!(SCHEMA_VERSION, crate::postgres::SCHEMA_VERSION);
        assert_eq!(MIN_READER, crate::postgres::MIN_READER);
        const { assert!(MIN_READER <= SCHEMA_VERSION) };
        assert_eq!(STEP_SQL.len(), usize::try_from(SCHEMA_VERSION).unwrap());
    }

    #[test]
    fn the_window_k_m_n_decides_the_verdict() {
        let m = SCHEMA_VERSION;
        // N = M with a K that fits, and a newer file whose K is not above M.
        assert!(window_verdict(KEY, m, Some(MIN_READER), m).is_ok());
        assert!(window_verdict(KEY, m + 3, Some(m), m).is_ok());
        // K above M: a newer binary needs more than this one has.
        assert!(window_verdict(KEY, m + 1, Some(m + 1), m).is_err());
        // A file below M left the window; a version row with no K, or a K above N, is partial.
        assert!(window_verdict(KEY, m - 1, Some(MIN_READER), m).is_err());
        assert!(window_verdict(KEY, m, None, m).is_err());
        assert!(window_verdict(KEY, m, Some(m + 1), m).is_err());
    }
}
