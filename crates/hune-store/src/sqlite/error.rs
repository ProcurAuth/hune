// SPDX-License-Identifier: MIT OR Apache-2.0
//! The failures of the SQLite state backend, and their mapping to the errors of the contract (`crate::state::error`).
//!
//! A statement fails with a [`Fail`]. The leader side turns it into a [`StateError`] with the table of
//! `crate::state::error`, and the routes turn it into a `StoreError::Unavailable`. The texts never hold a value of a
//! row: SQLite names a table and a column in the text of a constraint error, never a value.

use rusqlite::ffi::ErrorCode;

use crate::state::error::StateError;
use crate::types::StoreError;

/// A failure of one operation on a connection.
#[derive(Debug)]
pub(super) enum Fail {
    /// SQLite refused a statement.
    Db(rusqlite::Error),
    /// A stored value that does not read back: a type or a form that 26.3 does not allow.
    Decode(String),
    /// A row that the transaction expected and did not find: a change outside the leader.
    Corrupt(String),
    /// The transaction ended: a drop, a commit or a rollback of SQLite (a statement bound, for example).
    Ended,
    /// The blocking task of the operation failed: a panic.
    Task(String),
}

impl From<rusqlite::Error> for Fail {
    fn from(e: rusqlite::Error) -> Self {
        Fail::Db(e)
    }
}

/// The text of a SQLite error for the log. It holds the message of SQLite and the extended result code.
pub(super) fn describe(e: &rusqlite::Error) -> String {
    match e {
        rusqlite::Error::SqliteFailure(err, message) => {
            let text = message.clone().unwrap_or_else(|| err.to_string());
            format!("sqlite: {text} (result code {})", err.extended_code)
        }
        other => format!("sqlite: {other}"),
    }
}

/// The error of a failed statement on the leader side: the table of `crate::state::error`.
pub(super) fn state_error(e: &rusqlite::Error) -> StateError {
    let (sqlstate, broken) = match e {
        rusqlite::Error::SqliteFailure(err, _) => match err.code {
            ErrorCode::ConstraintViolation => (Some("23000"), false),
            ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked => (Some("40001"), false),
            ErrorCode::OperationInterrupted => (Some("57014"), false),
            ErrorCode::DiskFull
            | ErrorCode::SystemIoFailure
            | ErrorCode::DatabaseCorrupt
            | ErrorCode::NotADatabase
            | ErrorCode::ReadOnly
            | ErrorCode::CannotOpen => (None, true),
            _ => (None, false),
        },
        _ => (None, false),
    };
    StateError::Db { sqlstate: sqlstate.map(str::to_owned), message: describe(e), broken }
}

impl From<Fail> for StateError {
    fn from(f: Fail) -> Self {
        match f {
            Fail::Db(e) => state_error(&e),
            Fail::Decode(m) | Fail::Corrupt(m) => StateError::Corrupt(m),
            Fail::Ended => StateError::Db {
                sqlstate: None,
                message: "sqlite: the transaction ended before the call".to_owned(),
                broken: false,
            },
            Fail::Task(m) => StateError::Db { sqlstate: None, message: format!("sqlite: {m}"), broken: false },
        }
    }
}

impl From<Fail> for StoreError {
    fn from(f: Fail) -> Self {
        StoreError::Unavailable(match f {
            Fail::Db(e) => describe(&e),
            Fail::Decode(m) => format!("a state row cannot be decoded: {m}"),
            Fail::Corrupt(m) => format!("a state row is not as expected: {m}"),
            Fail::Ended => "sqlite: the transaction ended before the call".to_owned(),
            Fail::Task(m) => format!("sqlite: {m}"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failure(code: i32) -> rusqlite::Error {
        rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(code), Some("text".to_owned()))
    }

    #[test]
    fn the_codes_map_as_the_table_of_the_contract() {
        use rusqlite::ffi as f;
        let of = |code: i32| state_error(&failure(code));
        let shape = |e: StateError| match e {
            StateError::Db { sqlstate, broken, .. } => (sqlstate, broken),
            other => panic!("{other:?}"),
        };
        let want = |s: Option<&str>, b: bool| (s.map(str::to_owned), b);
        for code in [f::SQLITE_CONSTRAINT, f::SQLITE_CONSTRAINT_UNIQUE, f::SQLITE_CONSTRAINT_CHECK] {
            assert_eq!(shape(of(code)), want(Some("23000"), false), "{code}");
        }
        for code in [f::SQLITE_BUSY, f::SQLITE_LOCKED, f::SQLITE_BUSY_SNAPSHOT] {
            assert_eq!(shape(of(code)), want(Some("40001"), false), "{code}");
        }
        assert_eq!(shape(of(f::SQLITE_INTERRUPT)), want(Some("57014"), false));
        for code in [
            f::SQLITE_FULL,
            f::SQLITE_IOERR,
            f::SQLITE_IOERR_FSYNC,
            f::SQLITE_CORRUPT,
            f::SQLITE_NOTADB,
            f::SQLITE_READONLY,
            f::SQLITE_CANTOPEN,
        ] {
            assert_eq!(shape(of(code)), want(None, true), "{code}");
        }
        assert_eq!(shape(of(f::SQLITE_ERROR)), want(None, false));
        assert_eq!(shape(of(f::SQLITE_MISUSE)), want(None, false));
        assert!(of(f::SQLITE_CONSTRAINT_UNIQUE).is_integrity());
        assert!(of(f::SQLITE_BUSY).is_retryable());
        assert!(of(f::SQLITE_INTERRUPT).is_retryable());
        assert!(of(f::SQLITE_IOERR).ends_session());
        assert!(!of(f::SQLITE_CONSTRAINT).ends_session());
    }
}
