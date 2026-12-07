// SPDX-License-Identifier: MIT OR Apache-2.0
//! The state database of the alerting module (26.1a, 26.1b): the contract of its two backends.
//!
//! The state database holds the run state, the incidents, the silences, the outbox and the choice of the channels.
//! It is one of two backends: the PostgreSQL database of the store or of the block `alerting.postgres`, or one SQLite
//! file (`crate::sqlite`). The alert definitions are not here: they are documents of the store.
//!
//! The types of this module follow rule R8: each one is an enum with one `match` for each method, and no trait
//! object. The enums are:
//!
//! | Type | Side | Variants | Used by |
//! |---|---|---|---|
//! | [`StateCfg`] | start | `Pg`, `Sqlite` | the start of the server: what the configuration names |
//! | [`StateDb`] | start | `Pg`, `Sqlite` | the start of the server: the open handle, the source of the two below |
//! | [`StateSession`] | leader | `Pg(LockSession)`, `Sqlite(SqliteSession)` | the queue of 26.10 rule 7 |
//! | [`StateTxn`] | leader | `Pg(StateTx)`, `Sqlite(SqliteTx)` | one transaction of the leader |
//! | [`StateEnd`] | leader | `Pg(SessionEnd)`, `Sqlite(SqliteEnd)` | the watchdog of 26.10 rule 12 |
//! | [`AlertApi`] | routes | `Pg(PgStore)`, `Sqlite(SqliteState)` | the reads and writes of the routes (30.4 to 30.17) |
//!
//! The methods of the enums are in `forward.rs`: one forwarder for each method, with one line for each variant. The
//! PostgreSQL arms call the existing code. The SQLite arms call `crate::sqlite`.
//!
//! # Transactions
//!
//! The transaction methods are `async` for both backends, and they keep the shape of the PostgreSQL `StateTx`: the
//! caller holds the session (`&mut`) for the life of the transaction, calls `begin`, the reads and writes, and then
//! `commit`. A drop of the transaction with no `commit` rolls it back. The SQLite arm runs each call in a blocking
//! task of the runtime (`spawn_blocking`) on the one writer connection, so no call blocks a worker of the runtime.
//! A SQLite transaction starts with `BEGIN IMMEDIATE`.
//!
//! # Moved types
//!
//! The errors and the data types that the two backends share moved here from `postgres::alert_state` and
//! `postgres::alert_api`. The old paths re-export them, so the code that uses a path of the PostgreSQL module still
//! compiles.
//!
//! The enums `StateCfg`, `StateDb` and `StateSession` allow `clippy::large_enum_variant`: the PostgreSQL variant is
//! large, the SQLite variant is a handle, and each enum has one value for the life of the process, so a box adds an
//! indirection and gives nothing.

pub mod error;
mod forward;
pub mod toggles;
pub mod types;

use crate::postgres::alert_state::{LockSession, SessionEnd, StateTx};
use crate::postgres::{PgOptions, PgOwnerOptions, PgStore};
use crate::sqlite::{SqliteEnd, SqliteOptions, SqliteSession, SqliteState, SqliteTx};

pub use error::{StateBlock, StateError};
pub use types::{
    Buckets, ChannelLast, ChannelTarget, DueRow, Examined, FirstLevel, Gauges, IncidentDetail, IncidentOrder,
    IncidentQuery, IncidentRow, KeyValue, LeaderFacts, ListedMembers, MAX_PAIR_REPEAT_ROWS, MemberRow, NewSilence,
    OpenIncidentRows, OpenedRow, OutboxRead, Point, RenderRows, RetentionRule, RowWaits, RunBucket, RunRow, RunSummary,
    SendRow, SeriesCounts, SeriesRank, SilenceCreated, SilenceQuery, SilenceRow, SilenceScope, SpanRows, StatusRows,
    TransitionRow, id_text, parse_id,
};

/// The kind of the state database. The value of the label `backend` of `hune_alert_state_backend` (26.20) and of the
/// field `backend` of the start events: `postgres` or `sqlite`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StateBackend {
    /// A PostgreSQL database.
    Postgres,
    /// One SQLite file.
    Sqlite,
}

impl StateBackend {
    /// The name of the backend: `postgres` or `sqlite`.
    pub fn as_str(self) -> &'static str {
        match self {
            StateBackend::Postgres => "postgres",
            StateBackend::Sqlite => "sqlite",
        }
    }
}

/// What the configuration says about the state database (26.1a rules 1 and 2, 26.1b). The server builds it at the
/// start from the file. It replaces the struct `StateDb` of the module `alerting` of the crate `hune`.
#[allow(clippy::large_enum_variant)]
#[derive(Clone)]
pub enum StateCfg {
    /// A PostgreSQL database. For the store `storage.postgres` the block is [`StateBlock::Storage`] and `owner` is
    /// `None`: the open of the store did the schema work. For `alerting.postgres` the block is
    /// [`StateBlock::Alerting`] and `owner` holds the owner role for the schema work of the leader loop (26.1a rule 6).
    Pg {
        /// The connection of the application role: the lock session and the pool use it (26.10 rule 1).
        options: PgOptions,
        /// The owner role for the schema work.
        owner: Option<PgOwnerOptions>,
        /// The block of the configuration.
        block: StateBlock,
    },
    /// One SQLite file: the file at `alerting.state_path`, or `<volume>/.hune/state.sqlite3` (26.1b).
    Sqlite(SqliteOptions),
}

impl StateCfg {
    /// The kind of the backend.
    pub fn backend(&self) -> StateBackend {
        match self {
            StateCfg::Pg { .. } => StateBackend::Postgres,
            StateCfg::Sqlite(_) => StateBackend::Sqlite,
        }
    }
}

/// The PostgreSQL state database that is open: the pool of the application role, and what the lock session needs.
/// For [`StateBlock::Storage`] the pool is the pool of the store. For [`StateBlock::Alerting`] it is the pool that the
/// leader loop opens after the schema work (26.1a rule 10).
#[derive(Clone)]
pub struct PgState {
    /// The pool of the application role. The routes read and write through it.
    pub pool: PgStore,
    /// The connection of the application role: the lock session uses it (26.10 rule 1).
    pub options: PgOptions,
    /// The block of the configuration.
    pub block: StateBlock,
}

/// The state database that is open. A clone shares the pool or the connections.
///
/// It makes the two handles of the module: [`StateDb::api`] for the routes and [`StateDb::session`] for the leader.
/// For SQLite, `open_sqlite` does the whole open: the lock of the file, the checks of the file and the migrations.
/// For PostgreSQL, the caller opens the pool after the schema work (`prepare_state_schema`, `open_state_pool`) and
/// gives it to [`StateDb::pg`].
#[allow(clippy::large_enum_variant)]
#[derive(Clone)]
pub enum StateDb {
    /// A PostgreSQL database.
    Pg(PgState),
    /// One SQLite file.
    Sqlite(SqliteState),
}

/// The session of the leader (26.10): the one connection that writes the run state. The queue of 26.10 rule 7 is a
/// `tokio::sync::Mutex<StateSession>`.
///
/// For PostgreSQL it is the lock session: `try_lock` takes the advisory lock, and each transaction starts with the
/// fence statement. For SQLite the process is the leader (26.1b): the lock of the file was taken at the open, so
/// `try_lock` always grants, `check` and `unlock` do nothing that can fail, and a transaction has no fence.
#[allow(clippy::large_enum_variant)]
pub enum StateSession {
    /// The lock session of PostgreSQL.
    Pg(LockSession),
    /// The writer of the SQLite file.
    Sqlite(SqliteSession),
}

/// One transaction of the leader on a [`StateSession`]. A drop with no `commit` rolls back.
pub enum StateTxn<'a> {
    /// A transaction of the lock session.
    Pg(StateTx<'a>),
    /// A transaction of the SQLite writer.
    Sqlite(SqliteTx<'a>),
}

/// A handle that ends a session from any thread, for the watchdog of 26.10 rule 12. For PostgreSQL the call shuts the
/// socket down, so the server frees the lock. For SQLite there is no connection to cut: the call stops the process
/// (see `SqliteEnd`). The caller logs `alerting.leader.stuck` before the call.
#[derive(Clone)]
pub enum StateEnd {
    /// The end of a lock session.
    Pg(SessionEnd),
    /// The end of a SQLite session.
    Sqlite(SqliteEnd),
}

/// The reads and the writes of the routes on the state database (30.4 to 30.17): 21 methods, with the names, the
/// arguments and the results of the `alert_*` methods of `PgStore`. A clone shares the pool or the connections.
///
/// The field `toggles` of [`StatusRows`] and of [`SpanRows`] holds the versions `enable` and `disable` of the alerts.
/// For a PostgreSQL store the PostgreSQL arm reads them from `hune_alert_versions`. For a volume there is no such
/// table, and the arms leave `toggles` empty: the routes call `OpenStore::complete_status_toggles` and
/// `OpenStore::complete_span_toggles` after the read, and these methods fill the field from the history of the store.
#[derive(Clone)]
pub enum AlertApi {
    /// The pool of a PostgreSQL state database.
    Pg(PgStore),
    /// The one SQLite file.
    Sqlite(SqliteState),
}
