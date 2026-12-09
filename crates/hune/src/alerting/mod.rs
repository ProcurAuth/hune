// SPDX-License-Identifier: MIT OR Apache-2.0
//! The alerting module at run time (sections 24 to 26): the leader, the scheduler, one run, the write of one run and
//! the retention. The pure parts are in `hune_core::alert`: the document, the expressions and the state machine. The
//! statements of the state tables are in `hune_store::state` (the contract of the two backends: PostgreSQL and SQLite).
//!
//! - [`leader`]: the schema work of `alerting.postgres` (26.1a), the lock session, the checks, the fence, the
//!   watchdog, the pause and the stop (26.10, 26.15, 26.18). With the SQLite state (26.1b) the process is the
//!   leader at once: there is no election.
//! - [`scheduler`]: the schedule in memory, the grid, the reconcile of 25.14 and the class C checks (26.11).
//! - [`run`]: one run of an alert: the clock, the ranges, the queries and the class of 24.5 (24.1 to 24.5).
//! - [`write`]: the transaction of one run (26.12), of a failed check and of a removal, and their events.
//! - [`retention`]: the delete batches of 26.9.
//!
//! - [`dispatch`]: the dispatcher of 26.13 and the test send of 28.10.
//! - [`channels`]: the clients of the channel types (28.4 to 28.8).
//! - [`render`]: the text of a test of the alert editor and the text of a test of a bot page (28.10).
//!
//! The dispatcher of 26.13 is behind the trait [`Dispatch`]: the leader calls one tick of it each `DISPATCH_TICK`.

pub(crate) mod channels;
pub(crate) mod dispatch;
pub(crate) mod leader;
pub(crate) mod render;
pub(crate) mod retention;
pub(crate) mod run;
pub(crate) mod scheduler;
#[cfg(test)]
mod tests;
pub(crate) mod write;

use crate::config::{AlertingConfig, AlertingEnabled, ChannelKind, Config, DiscordTarget, StateConfig};
use crate::server::lifecycle::StartError;
use crate::server::source_blocks;
use crate::server::state::AppState;
use hune_core::alert::message::ChannelType;
use hune_core::alert::state::RowId;
use hune_core::alert::{AlertConfig, ChannelFacts, ChannelRole, SourceChecks};
use hune_core::time::UtcMillis;
use hune_source::SourceKind;
use hune_store::state::{StateBlock, StateError};
use hune_store::{Catalog, OpenStore, SqliteOptions, StateCfg, StateDb, StateSession};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

/// The periods of 26.2 that the leader measures on `mono()`. The release uses [`Timing::RELEASE`]. A test gives
/// smaller values, as the hooks of 32.1 rule 3 do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// `LEADER_RETRY`: the period of the lock try of a follower (26.10 rule 3).
    pub leader_retry: Duration,
    /// `LEADER_CHECK`: the period of the check of the lock session (26.10 rule 9).
    pub leader_check: Duration,
    /// The deadline of the statement of the check (26.10 rule 9).
    pub check_deadline: Duration,
    /// `LEADER_STUCK`: the time with no complete tick after which the watchdog closes the session (26.10 rule 12).
    pub leader_stuck: Duration,
    /// `LEADER_REFUSED_WAIT`: the wait after a refused check of the lock (26.10 rule 4).
    pub leader_refused_wait: Duration,
    /// `SCHEDULER_TICK` (26.11).
    pub scheduler_tick: Duration,
    /// `DISPATCH_TICK` (26.13).
    pub dispatch_tick: Duration,
    /// `RETENTION_PERIOD` (26.9).
    pub retention_period: Duration,
    /// `NOTIFY_BACKOFF`: the waits after the attempts 1 to 5 of a row (28.9 rule 3).
    pub notify_backoff: [Duration; 5],
}

impl Timing {
    /// The values of 26.2.
    pub const RELEASE: Timing = Timing {
        leader_retry: Duration::from_secs(5),
        leader_check: Duration::from_secs(5),
        check_deadline: Duration::from_secs(5),
        leader_stuck: Duration::from_secs(30),
        leader_refused_wait: Duration::from_secs(60),
        scheduler_tick: Duration::from_secs(1),
        dispatch_tick: Duration::from_secs(1),
        retention_period: Duration::from_secs(60),
        notify_backoff: [
            Duration::from_secs(10),
            Duration::from_secs(30),
            Duration::from_secs(60),
            Duration::from_secs(120),
            Duration::from_secs(300),
        ],
    };
}

/// `MAX_IN_FLIGHT`: the most queries of one run in flight at one time (26.2, 24.3 rule 2).
pub const MAX_IN_FLIGHT: usize = 4;
/// `WRITE_RETRY`: the repeats of a state transaction that fails on a session that stays usable (26.2, 26.12 rule 1).
pub const WRITE_RETRY: u32 = 1;
/// `RETENTION_BATCH_ROWS`: the rows of one delete batch of a rule of 26.9, except the incidents (26.2).
pub const RETENTION_BATCH_ROWS: i64 = 1_000;
/// `RETENTION_BATCH_INCIDENTS`: the closed incidents of one delete batch (26.2).
pub const RETENTION_BATCH_INCIDENTS: i64 = 100;
/// `DISPATCH_BATCH`: the most rows of one tick of the dispatcher (26.2). The retention caps of 26.9 read it.
pub const DISPATCH_BATCH: u64 = 64;

/// The clock of the module (26.2): `wall()` gives the date. The deadlines and the periods use `tokio::time`, which
/// never goes back. A test gives its own clock.
pub trait Clock: Send + Sync {
    /// The date of now.
    fn wall(&self) -> UtcMillis;
}

/// The clock of the system.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn wall(&self) -> UtcMillis {
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
        UtcMillis::from_millis(ms)
    }
}

/// A new row id: a UUID version 7 (26.4 rule 2).
pub fn new_row_id() -> RowId {
    RowId(*hune_source::Uuid::now_v7().as_bytes())
}

/// The role of the pod in the module: the member `alerting` of the body of `/readyz` (26.16 rule 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// `alerting.enabled = false`.
    Off,
    /// The pod does not hold the lock.
    Follower,
    /// The pod holds the lock.
    Leader,
    /// The pod cannot reach the state database, or the schema work waits (26.15).
    Paused,
}

impl Role {
    /// The text of the member.
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Off => "off",
            Role::Follower => "follower",
            Role::Leader => "leader",
            Role::Paused => "paused",
        }
    }
}

/// The role of the pod, shared with `/readyz`. It never changes the status of `/readyz` (26.16 rule 1).
#[derive(Debug)]
pub struct Status(AtomicU8);

impl Status {
    /// The first role: `off` with the module off, else `follower`.
    pub fn new(config: &Config) -> Status {
        let role = match config.alerting {
            AlertingConfig::Disabled => Role::Off,
            AlertingConfig::Enabled(_) => Role::Follower,
        };
        Status(AtomicU8::new(role as u8))
    }

    /// The role.
    pub fn role(&self) -> Role {
        match self.0.load(Ordering::SeqCst) {
            0 => Role::Off,
            2 => Role::Leader,
            3 => Role::Paused,
            _ => Role::Follower,
        }
    }

    /// Sets the role.
    pub fn set(&self, role: Role) {
        self.0.store(role as u8, Ordering::SeqCst);
    }
}

/// The value of the field `reason` of `alerting.leader.lost` (26.19).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LostReason {
    /// The session ended.
    SessionLost,
    /// The check of 26.10 rule 9 failed.
    CheckFailed,
    /// A write failed again after `WRITE_RETRY` (26.12 rule 1), or its commit failed (rule 2).
    WriteFailed,
    /// The fence statement found no lock (26.10 rule 11).
    FenceFailed,
    /// The watchdog found no complete tick for `LEADER_STUCK` (26.10 rule 12).
    Stuck,
    /// A stop of the process.
    Stop,
}

impl LostReason {
    /// The text of the field.
    pub fn as_str(self) -> &'static str {
        match self {
            LostReason::SessionLost => "session_lost",
            LostReason::CheckFailed => "check_failed",
            LostReason::WriteFailed => "write_failed",
            LostReason::FenceFailed => "fence_failed",
            LostReason::Stuck => "stuck",
            LostReason::Stop => "stop",
        }
    }
}

/// The end of the leadership: the reason and the SQLSTATE of the error, when there is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lost {
    /// The reason.
    pub reason: LostReason,
    /// The SQLSTATE.
    pub sqlstate: Option<String>,
}

impl Lost {
    /// The end of the leadership for an error of the lock session that `reason` names, except the fence, which has
    /// its own reason.
    pub fn of(reason: LostReason, e: &StateError) -> Lost {
        match e {
            StateError::Fence => Lost { reason: LostReason::FenceFailed, sqlstate: None },
            other => Lost { reason, sqlstate: other.sqlstate().map(str::to_owned) },
        }
    }
}

/// The session of the leader behind the queue of 26.10 rule 7: a fair lock, so the transactions go one at a time in the
/// order of their arrival. The session is the lock session of PostgreSQL or the writer of the SQLite file. The holders
/// are the runs (at most `alerting.max_concurrent_evaluations`), the reconcile, the dispatcher, the retention and the
/// check.
pub type SessionQueue = tokio::sync::Mutex<StateSession>;

/// The future of one tick of the dispatcher.
pub type DispatchTick<'a> = Pin<Box<dyn Future<Output = Result<(), Lost>> + Send + 'a>>;

/// The dispatcher of 26.13. The leader calls [`Dispatch::tick`] each `DISPATCH_TICK` while it leads, and counts the
/// complete ticks for the watchdog (26.10 rule 12) and for `hune_alert_last_tick_timestamp_seconds`. A tick reads at
/// most `DISPATCH_BATCH` rows and sends its transactions through `queue`: each one starts with the fence of
/// [`StateSession::begin`]. A tick starts its sends in `sends` and does not wait for them, so a slow channel never
/// stops the tick. A tick that gives `Err` ends the leadership. At the end of the leadership, the leader drops
/// `sends` with the loop of the dispatcher: the sends in flight stop (26.10 rule 13).
pub trait Dispatch: Send + Sync {
    /// One tick.
    fn tick<'a>(
        &'a self,
        shared: &'a Arc<Shared>,
        queue: &'a Arc<SessionQueue>,
        sends: &'a mut dispatch::Sends,
    ) -> DispatchTick<'a>;
}

/// What the tasks of the module share.
pub struct Shared {
    /// The state of the server.
    pub state: Arc<AppState>,
    /// The one store.
    pub store: OpenStore,
    /// The catalog.
    pub catalog: Arc<Catalog>,
    /// The keys of the block `alerting`.
    pub keys: AlertingEnabled,
    /// What the configuration says about the state database (26.1a, 26.1b).
    pub db: StateCfg,
    /// The id of the pod (26.10 rule 15).
    pub instance: RowId,
    /// The clock.
    pub clock: Arc<dyn Clock>,
    /// The periods.
    pub timing: Timing,
    /// The dispatcher.
    pub dispatch: Arc<dyn Dispatch>,
}

impl Shared {
    /// The keys of the machine (25.11, 25.12, 25.2 rule 9).
    pub fn machine_keys(&self) -> hune_core::alert::state::Keys {
        hune_core::alert::state::Keys {
            group_window_ms: millis(self.keys.group_window),
            repeat_interval_ms: millis(self.keys.repeat_interval),
            max_series: u64::from(self.keys.max_series),
        }
    }
}

/// A duration in whole milliseconds.
pub fn millis(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

/// The view of the configuration that the class C checks of 22.5 read (22.4 steps 7 and 8).
pub struct ConfigChecks<'a> {
    config: &'a Config,
    min_interval_ms: u64,
}

impl<'a> ConfigChecks<'a> {
    /// The view of a configuration with the module on.
    pub fn new(config: &'a Config, keys: &AlertingEnabled) -> ConfigChecks<'a> {
        ConfigChecks { config, min_interval_ms: millis(keys.min_interval) }
    }
}

impl AlertConfig for ConfigChecks<'_> {
    fn source(&self, id: &str) -> Option<SourceChecks<'_>> {
        let block = source_blocks::find(self.config, id)?;
        Some(match block.kind {
            SourceKind::ClickHouse | SourceKind::Postgres | SourceKind::MySql => SourceChecks::Sql(block.dialect()?),
            SourceKind::Prometheus => SourceChecks::Prometheus,
            SourceKind::MongoDb => {
                let lists = block.mongo?;
                SourceChecks::MongoDb { collections: lists.collections, databases: lists.databases }
            }
            SourceKind::Kafka => {
                let lists = block.kafka?;
                SourceChecks::Kafka { topics: lists.topics, groups: lists.groups }
            }
            SourceKind::Redis => SourceChecks::Redis { lists: block.redis? },
        })
    }

    fn channel(&self, name: &str) -> Option<ChannelFacts> {
        let AlertingConfig::Enabled(a) = &self.config.alerting else { return None };
        let block = a.channels.iter().find(|c| c.name == name)?;
        // The role of a block (28.1): a bot has no lock. A Telegram block with no `chat_id` is a bot, and with one it is
        // locked. A Discord block with a bot and no `channel_id` is a bot, and with one it is locked.
        Some(match &block.kind {
            ChannelKind::Portal { .. } => ChannelFacts { kind: ChannelType::Portal, role: ChannelRole::Fixed },
            ChannelKind::Webhook { .. } => ChannelFacts { kind: ChannelType::Webhook, role: ChannelRole::Fixed },
            ChannelKind::Email { .. } => ChannelFacts { kind: ChannelType::Email, role: ChannelRole::Fixed },
            ChannelKind::Telegram { chat_id, .. } => ChannelFacts {
                kind: ChannelType::Telegram,
                role: if chat_id.is_some() { ChannelRole::Locked } else { ChannelRole::Bot },
            },
            ChannelKind::Discord { target } => ChannelFacts {
                kind: ChannelType::Discord,
                role: match target {
                    DiscordTarget::Webhook { .. } => ChannelRole::Fixed,
                    DiscordTarget::Bot { channel_id: None, .. } => ChannelRole::Bot,
                    DiscordTarget::Bot { channel_id: Some(_), .. } => ChannelRole::Locked,
                },
            },
        })
    }

    fn min_interval_ms(&self) -> u64 {
        self.min_interval_ms
    }
}

/// Starts the module of a pod with `alerting.enabled = true`, at step 9 of 14.12 (26.18 rule 1). The function sends
/// nothing on the network: the leader loop runs in a task, so the module never delays `/readyz` (26.16 rule 2).
///
/// The state database is one of three places (26.1a, 26.1b). With a SQLite file, the function opens it here: it takes
/// the lock of the file, so a second process on the same file refuses to start (`alert_state.sqlite.locked`), and the
/// routes of the state read through it at once. With the store `storage.postgres`, its database is the state database
/// (26.1a rule 1) and the pool of the store serves the routes at once. Else the leader loop gives the pool of
/// `alerting.postgres` to the routes after the schema work.
///
/// Each pod sends the tests of its requests (28.10 rule 1): the function gives the route of the test the clients of
/// the channels.
pub async fn start(state: Arc<AppState>, store: OpenStore, catalog: Arc<Catalog>) -> Result<(), StartError> {
    let AlertingConfig::Enabled(keys) = &state.config.alerting else { return Ok(()) };
    let cfg = state_cfg(&state.config).map_err(|e| StartError::new("alerting", e))?;
    let open = open_state(&cfg, &store).await?;
    if let Some(db) = &open {
        state.set_alert_api(db.api());
    }
    state.metrics.alert_state_backend(cfg.backend().as_str());
    let shared = Arc::new(Shared {
        keys: keys.clone(),
        state: state.clone(),
        store,
        catalog,
        db: cfg,
        instance: new_row_id(),
        clock: Arc::new(SystemClock),
        timing: state.timing.alerting,
        dispatch: Arc::new(dispatch::Dispatcher::new(keys).map_err(|e| StartError::new("alerting", e))?),
    });
    state.set_test_sender(Arc::new(dispatch::ChannelTests::new(keys).map_err(|e| StartError::new("alerting", e))?));
    let task = tokio::spawn(leader::run(shared, open));
    state.set_alerting_task(task);
    Ok(())
}

/// Opens the state database that exists at the start: the SQLite file, or the database of the PostgreSQL store. The
/// database of `alerting.postgres` opens in the leader loop after the schema work, so it gives `None`.
async fn open_state(cfg: &StateCfg, store: &OpenStore) -> Result<Option<StateDb>, StartError> {
    match cfg {
        StateCfg::Sqlite(options) => {
            let db = StateDb::open_sqlite(options).await.map_err(|e| StartError::new("alerting.state", e.message))?;
            Ok(Some(db))
        }
        StateCfg::Pg { options, block: StateBlock::Storage, .. } => {
            let pool = store.pg().ok_or_else(|| {
                StartError::new(
                    "alerting.state",
                    "storage.postgres: the state of the alerts needs the PostgreSQL store",
                )
            })?;
            Ok(Some(StateDb::pg(pool.clone(), options.clone(), StateBlock::Storage)))
        }
        StateCfg::Pg { block: StateBlock::Alerting, .. } => Ok(None),
    }
}

/// The state database of the configuration (26.1a rules 1 and 2, 26.1b): the typed state of the configuration mapped
/// to `hune_store::StateCfg`.
pub fn state_cfg(config: &Config) -> Result<StateCfg, String> {
    let Some(state) = config.state() else {
        return Err("alerting.enabled: the module is off, so it has no state database".to_owned());
    };
    match state {
        StateConfig::StorePostgres => {
            let Some(pg) = config.storage.postgres() else {
                return Err("storage.postgres: the block is necessary for the state of the store".to_owned());
            };
            Ok(StateCfg::Pg {
                options: crate::server::startup::pg_options(pg, true)?,
                owner: None,
                block: StateBlock::Storage,
            })
        }
        StateConfig::AlertingPostgres(conn) => Ok(StateCfg::Pg {
            options: crate::server::startup::state_pg_options(conn)?,
            owner: Some(crate::server::startup::owner_options(conn)),
            block: StateBlock::Alerting,
        }),
        StateConfig::Sqlite(sqlite) => Ok(StateCfg::Sqlite(SqliteOptions { path: sqlite.path.clone() })),
    }
}
