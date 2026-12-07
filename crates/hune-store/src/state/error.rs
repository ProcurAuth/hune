// SPDX-License-Identifier: MIT OR Apache-2.0
//! The error of a statement of the state database and the block that names it (26.1a, 26.10 to 26.12). Both backends
//! of the state use them: the PostgreSQL lock session and the SQLite session.
//!
//! A SQLite error maps to the same variants. The mapping is fixed, so the code of the alerting module (`Lost::of`,
//! `is_retryable`, `is_integrity`, `ends_session`) reads one error type:
//!
//! | SQLite result code | [`StateError`] |
//! |---|---|
//! | `SQLITE_CONSTRAINT*` | `Db { sqlstate: Some("23000"), broken: false }` (the class `23`) |
//! | `SQLITE_BUSY`, `SQLITE_LOCKED` | `Db { sqlstate: Some("40001"), broken: false }` (a bug in a one-process design) |
//! | `SQLITE_INTERRUPT` (the statement bound) | `Db { sqlstate: Some("57014"), broken: false }` |
//! | `SQLITE_FULL`, `SQLITE_IOERR*`, `SQLITE_CORRUPT`, `SQLITE_NOTADB`, `SQLITE_READONLY`, `SQLITE_CANTOPEN` | `Db { sqlstate: None, broken: true }` |
//! | any other code | `Db { sqlstate: None, broken: false }` |
//! | a value that breaks the form of 26.3 | `Corrupt` |
//!
//! The `message` never holds a value of a row.

use crate::postgres::{PgOpenError, SchemaError};

/// The block of the configuration that names the state database (26.1a rules 1 and 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateBlock {
    /// The database of the store `storage.postgres`.
    Storage,
    /// The database of the block `alerting.postgres`: not a store.
    Alerting,
}

impl StateBlock {
    /// The name of the block: the value of the field `block` of the events `store.schema.*` (26.19).
    pub fn name(self) -> &'static str {
        match self {
            StateBlock::Storage => "storage.postgres",
            StateBlock::Alerting => "alerting.postgres",
        }
    }

    /// The text of a check of the schema work or of the start checks, for this block. These texts name the keys of
    /// `storage.postgres`. The block `alerting.postgres` has the same keys (29.4a), and each text names only keys of
    /// the block that the check reads, so the name of the block changes and nothing else.
    pub fn text(self, text: &str) -> String {
        match self {
            StateBlock::Storage => text.to_owned(),
            StateBlock::Alerting => text.replace("storage.postgres", "alerting.postgres"),
        }
    }

    /// The configuration key of an error of the schema work, for this block. A key that the table does not hold
    /// gives the name of the block.
    pub fn key(self, key: &'static str) -> &'static str {
        if self == StateBlock::Storage {
            return key;
        }
        match key {
            "storage.postgres.host" => "alerting.postgres.host",
            "storage.postgres.user" => "alerting.postgres.user",
            "storage.postgres.database" => "alerting.postgres.database",
            "storage.postgres.statement_timeout" => "alerting.postgres.statement_timeout",
            "storage.postgres.schema_lock_timeout" => "alerting.postgres.schema_lock_timeout",
            "storage.postgres.ca_file" => "alerting.postgres.ca_file",
            "storage.postgres.owner.host" => "alerting.postgres.owner.host",
            "storage.postgres.owner.user" => "alerting.postgres.owner.user",
            "storage.postgres.owner.statement_timeout" => "alerting.postgres.owner.statement_timeout",
            _ => "alerting.postgres",
        }
    }

    /// A schema error with the key and the text of this block.
    pub fn schema_error(self, e: SchemaError) -> SchemaError {
        SchemaError { key: self.key(e.key), message: self.text(&e.message), ..e }
    }

    /// A start error with the text of this block.
    pub fn open_error(self, e: PgOpenError) -> PgOpenError {
        PgOpenError { message: self.text(&e.message), ..e }
    }
}

/// An error of a statement of the lock session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateError {
    /// The fence statement found that this session does not hold the lock (26.10 rule 11).
    Fence,
    /// A database error, or a failure of the connection.
    Db {
        /// The SQLSTATE, or `None` for a failure of the network or of the client.
        sqlstate: Option<String>,
        /// The text for the log. It never holds a value of a row.
        message: String,
        /// `true` when the session cannot go on (5.23): the leadership ends.
        broken: bool,
    },
    /// A row that breaks the form of 26.3, or a row that the transaction expected and did not find: a change
    /// outside the leader.
    Corrupt(String),
    /// A write that the lock session of the leader does not send.
    Unsupported(&'static str),
}

impl StateError {
    /// The SQLSTATE of a database error.
    pub fn sqlstate(&self) -> Option<&str> {
        match self {
            StateError::Db { sqlstate, .. } => sqlstate.as_deref(),
            _ => None,
        }
    }

    /// An error that leaves the session usable and that a repeat can pass (26.12 rule 1): `40001`, `40P01`, `57014`.
    pub fn is_retryable(&self) -> bool {
        matches!(self, StateError::Db { broken: false, .. })
            && matches!(self.sqlstate(), Some("40001" | "40P01" | "57014"))
    }

    /// An error of the SQLSTATE class `23` (26.12 rule 4): the same input gives the same error.
    pub fn is_integrity(&self) -> bool {
        self.sqlstate().is_some_and(|s| s.starts_with("23"))
    }

    /// An error that ends the session (5.23) or the fence (26.10 rule 11): the leadership ends.
    pub fn ends_session(&self) -> bool {
        matches!(self, StateError::Fence | StateError::Db { broken: true, .. })
    }
}

impl std::fmt::Display for StateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StateError::Fence => f.write_str("the lock session does not hold the lock of the leader"),
            StateError::Db { message, .. } => f.write_str(message),
            StateError::Corrupt(m) => write!(f, "a state row is not as the leader expects: {m}"),
            StateError::Unsupported(m) => write!(f, "the lock session does not send this write: {m}"),
        }
    }
}

impl std::error::Error for StateError {}
