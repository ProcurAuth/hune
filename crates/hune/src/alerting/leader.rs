// SPDX-License-Identifier: MIT OR Apache-2.0
//! The leader loop of a pod (26.10, 26.15, 26.18, and 26.1a rules 6 to 12).
//!
//! 1. With the block `alerting.postgres`, the loop first runs the schema work of 5.28 and opens the pool with the
//!    checks of 5.29. While the work waits, the module pauses with the reason `schema_waiting`.
//! 2. The loop opens the session. With PostgreSQL it is the lock session, and the loop tries the lock each
//!    `LEADER_RETRY`. Each try reads the version row first.
//! 3. A pod that gets the lock runs the scheduler, the dispatcher, the retention and the check of the session, until
//!    one of them ends the leadership, the watchdog finds no complete tick, or the process stops.
//!
//! With the SQLite state (26.1b) there is no election: the process holds the lock of the file since the start, so it is
//! the leader at once. The loop skips step 2 and goes to step 3. A stuck scheduler gives the line
//! `alerting.leader.stuck`, then the stop of the process by `StateEnd::end`.
//!
//! No step of the loop delays `/readyz`, and no state of the loop changes its status (26.16).

use super::scheduler::Scheduler;
use super::{Lost, LostReason, Role, SessionQueue, Shared, retention};
use crate::config::LogLevel;
use crate::server::state::StopStage;
use hune_store::postgres::alert_state::{LockTry, open_state_pool, prepare_state_schema};
use hune_store::state::{StateBlock, id_text};
use hune_store::{SchemaError, SchemaErrorKind, StateBackend, StateCfg, StateDb, StateEnd, StateSession};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::time::Duration;
use tokio::sync::watch;
use tokio::task::JoinSet;

/// The pause of 26.15: one line `alerting.paused` for each change of state, and `alerting.resumed` after it.
struct Pause {
    since: Option<(tokio::time::Instant, &'static str)>,
}

impl Pause {
    fn enter(&mut self, shared: &Shared, reason: &'static str, sqlstate: Option<&str>) {
        if self.since.is_some_and(|(_, r)| r == reason) {
            return;
        }
        let since = self.since.map_or_else(tokio::time::Instant::now, |(t, _)| t);
        self.since = Some((since, reason));
        shared
            .state
            .logger
            .event(LogLevel::Warn, "alerting.paused")
            .field("reason", reason)
            .opt_str("sqlstate", sqlstate)
            .emit();
        shared.state.alerting.set(Role::Paused);
        shared.state.metrics.alert.paused.set(1);
    }

    /// A lock try worked, whatever its result (26.15 rule 3).
    fn resume(&mut self, shared: &Shared) {
        if let Some((since, _)) = self.since.take() {
            shared
                .state
                .logger
                .event(LogLevel::Info, "alerting.resumed")
                .field("paused_seconds", since.elapsed().as_secs())
                .emit();
            shared.state.metrics.alert.paused.set(0);
        }
    }
}

/// Tells if the stop of the process reached the steps that end the module (14.13 steps 5 and 6).
fn stopped(shared: &Shared) -> bool {
    *shared.state.stop_signal().borrow() != StopStage::Running
}

/// Waits `d`, or less when the process stops. It gives `true` on a stop.
async fn wait(shared: &Shared, d: Duration) -> bool {
    let mut stop = shared.state.stop_signal();
    if *stop.borrow() != StopStage::Running {
        return true;
    }
    tokio::select! {
        () = tokio::time::sleep(d) => false,
        _ = stop.wait_for(|s| *s != StopStage::Running) => true,
    }
}

/// A refusal of the schema work, or a schema outside the window: `store.schema.refused`, then the stop of the
/// process with the exit code 1 (26.1a rules 9 and 12, 5.30 rule 2).
fn refuse(shared: &Shared, e: &SchemaError) {
    shared.state.logger.store_schema_refused(e.key, &e.message, block_name(&shared.db));
    shared.state.request_failure_exit();
}

/// The name of the block of the state database for the events `store.schema.*`: `storage.postgres`,
/// `alerting.postgres`, or `alerting.state_path` for the SQLite file.
fn block_name(db: &StateCfg) -> &'static str {
    match db {
        StateCfg::Pg { block, .. } => block.name(),
        StateCfg::Sqlite(_) => "alerting.state_path",
    }
}

/// The leader loop of the pod, until the stop of the process or a refusal. `open` is the state database that the start
/// opened: the SQLite file, or the database of the store. For `alerting.postgres` it is `None`: the loop makes it
/// after the schema work.
pub async fn run(shared: Arc<Shared>, open: Option<StateDb>) {
    let mut pause = Pause { since: None };
    // 26.1a rules 6 to 10: the state database of `alerting.postgres` needs the schema work and the pool first. The
    // pool stays open for the reads of the state.
    let db = match (open, &shared.db) {
        (Some(db), _) => db,
        (None, StateCfg::Pg { options, owner: Some(owner), block }) => {
            if !schema_work(&shared, owner, &mut pause).await {
                return;
            }
            let Some(pool) = open_pool(&shared, &mut pause).await else { return };
            let db = StateDb::pg(pool, options.clone(), *block);
            // The routes of the state read and write through this pool from now on (30.1 rule 6).
            shared.state.set_alert_api(db.api());
            db
        }
        // The start opens each other state database before it starts the loop.
        (None, _) => return,
    };
    let mut had_session = false;
    loop {
        if stopped(&shared) {
            break;
        }
        let session = match db.session().await {
            Ok(s) => s,
            Err(e) => {
                pause.enter(&shared, if had_session { "session_lost" } else { "connect_failed" }, e.sqlstate());
                if wait(&shared, shared.timing.leader_retry).await {
                    break;
                }
                continue;
            }
        };
        had_session = true;
        match follow(&shared, session, &mut pause).await {
            Next::Reconnect => {}
            Next::RetryWait => {
                if wait(&shared, shared.timing.leader_retry).await {
                    break;
                }
            }
            Next::RefusedWait => {
                if wait(&shared, shared.timing.leader_refused_wait).await {
                    break;
                }
            }
            Next::Exit => break,
        }
    }
    shared.state.metrics.alert.leader.set(0);
}

/// The schema work of the state database of `alerting.postgres` in the leader loop (26.1a rules 6 to 9). A temporary
/// error writes `store.schema.waiting` one time for each change of the cause, pauses the module with the reason
/// `schema_waiting`, and tries again after `connect_timeout`. It gives `false` on a refusal or a stop.
async fn schema_work(shared: &Shared, owner: &hune_store::PgOwnerOptions, pause: &mut Pause) -> bool {
    let log = shared.state.logger.clone();
    let block = block_name(&shared.db);
    let StateCfg::Pg { options, .. } = &shared.db else { return true };
    let mut waiting: Option<SchemaError> = None;
    loop {
        if stopped(shared) {
            return false;
        }
        let result = prepare_state_schema(options, owner, &mut |e| log.store_schema_event(&e, block)).await;
        let e = match result {
            Ok(()) => return true,
            Err(e) => e,
        };
        if e.kind == SchemaErrorKind::Refused {
            refuse(shared, &e);
            return false;
        }
        if !waiting.as_ref().is_some_and(|w| w.sqlstate == e.sqlstate && w.message == e.message) {
            log.store_schema_waiting(&e.message, e.sqlstate.as_deref(), block);
        }
        pause.enter(shared, "schema_waiting", e.sqlstate.as_deref());
        waiting = Some(e);
        if wait(shared, options.connect_timeout).await {
            return false;
        }
    }
}

/// Opens the pool of the application role on the state database of `alerting.postgres` and runs the checks of 5.29
/// (26.1a rule 10). A temporary failure pauses the module and tries again. A permanent failure stops the process as
/// a refusal of the schema work does. `None` on a refusal or a stop.
async fn open_pool(shared: &Shared, pause: &mut Pause) -> Option<hune_store::PgStore> {
    let StateCfg::Pg { options, .. } = &shared.db else { return None };
    loop {
        if stopped(shared) {
            return None;
        }
        match open_state_pool(options.clone()).await {
            Ok(pool) => return Some(pool),
            Err(e) if e.is_temporary() => {
                pause.enter(shared, "connect_failed", None);
                if wait(shared, options.connect_timeout).await {
                    return None;
                }
            }
            Err(e) => {
                let key = StateBlock::Alerting.key("storage.postgres.user");
                refuse(
                    shared,
                    &SchemaError { kind: SchemaErrorKind::Refused, key, message: e.message, sqlstate: None },
                );
                return None;
            }
        }
    }
}

/// What the loop does after a session.
enum Next {
    /// Open a new session.
    Reconnect,
    /// The leadership ended: the pod is a follower, and its next try comes after `LEADER_RETRY` (26.10 rule 3).
    RetryWait,
    /// Wait `LEADER_REFUSED_WAIT`, then open a new session (26.10 rule 4).
    RefusedWait,
    /// The process stops, or it refused the schema.
    Exit,
}

/// The follower part of the loop on one session: the window read and the lock try, each `LEADER_RETRY` (26.10 rule 3,
/// 26.1a rule 12). The drop of the session closes it.
async fn follow(shared: &Arc<Shared>, mut session: StateSession, pause: &mut Pause) -> Next {
    if session.backend() == StateBackend::Sqlite {
        return lead_sqlite(shared, session, pause).await;
    }
    loop {
        if stopped(shared) {
            return Next::Exit;
        }
        match session.check_window().await {
            Ok(()) => {}
            Err(e) if e.kind == SchemaErrorKind::Refused => {
                refuse(shared, &e);
                return Next::Exit;
            }
            Err(_) if session.is_closed() => return Next::Reconnect,
            Err(_) => {
                if wait(shared, shared.timing.leader_retry).await {
                    return Next::Exit;
                }
                continue;
            }
        }
        let attempt = session.try_lock().await;
        match attempt {
            Err(e) if e.ends_session() || session.is_closed() => return Next::Reconnect,
            Err(_) => {}
            Ok(LockTry::Follower) => {
                pause.resume(shared);
                shared.state.alerting.set(Role::Follower);
            }
            Ok(LockTry::NotGranted) => {
                pause.resume(shared);
                shared.state.alerting.set(Role::Follower);
                shared
                    .state
                    .logger
                    .event(LogLevel::Error, "alerting.leader.refused")
                    .field("instance", id_text(shared.instance))
                    .field("reason", "lock_not_granted")
                    .emit();
                return Next::RefusedWait;
            }
            Ok(LockTry::Granted { pid }) => {
                pause.resume(shared);
                let reason = lead(shared, session, Some(pid)).await;
                return if reason == LostReason::Stop { Next::Exit } else { Next::RetryWait };
            }
        }
        if wait(shared, shared.timing.leader_retry).await {
            return Next::Exit;
        }
    }
}

/// The SQLite state (26.1b): there is no election. The process holds the lock of the file since the start, so it is the
/// leader. The loop reads the window of the schema one time, then leads.
async fn lead_sqlite(shared: &Arc<Shared>, mut session: StateSession, pause: &mut Pause) -> Next {
    match session.check_window().await {
        Ok(()) => {}
        Err(e) if e.kind == SchemaErrorKind::Refused => {
            refuse(shared, &e);
            return Next::Exit;
        }
        Err(_) => return Next::RetryWait,
    }
    pause.resume(shared);
    let reason = lead(shared, session, None).await;
    if reason == LostReason::Stop { Next::Exit } else { Next::RetryWait }
}

/// The complete ticks of the scheduler and of the dispatcher, for the watchdog and for
/// `hune_alert_last_tick_timestamp_seconds` (26.10 rule 12, 26.20).
struct Ticks {
    base: std::time::Instant,
    /// The milliseconds after `base` of the last complete tick.
    scheduler: AtomicU64,
    dispatch: AtomicU64,
    /// The Unix seconds of the last complete tick.
    scheduler_unix: AtomicI64,
    dispatch_unix: AtomicI64,
}

fn unix_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

impl Ticks {
    fn new() -> Ticks {
        let now = unix_seconds();
        Ticks {
            base: std::time::Instant::now(),
            scheduler: AtomicU64::new(0),
            dispatch: AtomicU64::new(0),
            scheduler_unix: AtomicI64::new(now),
            dispatch_unix: AtomicI64::new(now),
        }
    }

    fn elapsed_ms(&self) -> u64 {
        u64::try_from(self.base.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// Records a complete tick and sets the gauge to the older of the two last ticks.
    fn done(&self, shared: &Shared, dispatch: bool) {
        let (mono, unix) =
            if dispatch { (&self.dispatch, &self.dispatch_unix) } else { (&self.scheduler, &self.scheduler_unix) };
        mono.store(self.elapsed_ms(), Ordering::SeqCst);
        unix.store(unix_seconds(), Ordering::SeqCst);
        let older = self.scheduler_unix.load(Ordering::SeqCst).min(self.dispatch_unix.load(Ordering::SeqCst));
        shared.state.metrics.alert.last_tick.set(older);
    }

    /// The milliseconds since the older of the two last complete ticks.
    fn age_ms(&self) -> u64 {
        let older = self.scheduler.load(Ordering::SeqCst).min(self.dispatch.load(Ordering::SeqCst));
        self.elapsed_ms().saturating_sub(older)
    }
}

/// The watchdog of 26.10 rule 12: a plain thread, so a stuck async runtime does not stop the check. When the scheduler
/// or the dispatcher has no complete tick for `LEADER_STUCK`, it shuts the TCP socket of the lock session down and
/// stops its connection task. The shutdown needs no worker of the runtime: the server reads the end of the connection,
/// ends the session and frees the lock.
///
/// A SQLite session has no connection to cut (26.1b). The watchdog writes the line `alerting.leader.stuck`, then calls
/// `StateEnd::end`, which stops the process: a stuck scheduler on the only instance is an outage either way, and a
/// supervisor restarts the process.
struct Watchdog {
    stuck: Arc<AtomicBool>,
    ended: Arc<AtomicBool>,
}

impl Watchdog {
    fn spawn(shared: &Shared, ticks: Arc<Ticks>, session: StateEnd, limit: Duration) -> Watchdog {
        Watchdog::start(shared.state.logger.clone(), id_text(shared.instance), ticks, session, limit)
    }

    /// The watchdog thread of an instance. The tests give a handle that sets a flag in place of the end of the process.
    fn start(
        log: Arc<crate::log::Logger>,
        instance: String,
        ticks: Arc<Ticks>,
        session: StateEnd,
        limit: Duration,
    ) -> Watchdog {
        let stuck = Arc::new(AtomicBool::new(false));
        let ended = Arc::new(AtomicBool::new(false));
        let (s, e) = (stuck.clone(), ended.clone());
        let limit_ms = u64::try_from(limit.as_millis()).unwrap_or(u64::MAX);
        let period = (limit / 10).clamp(Duration::from_millis(10), Duration::from_secs(1));
        let spawned = std::thread::Builder::new().name("hune-alert-watchdog".to_owned()).spawn(move || {
            while !e.load(Ordering::SeqCst) {
                std::thread::sleep(period);
                if ticks.age_ms() > limit_ms {
                    s.store(true, Ordering::SeqCst);
                    if matches!(session, StateEnd::Sqlite(_)) {
                        log.event(LogLevel::Error, "alerting.leader.stuck")
                            .field("instance", instance)
                            .field("backend", "sqlite")
                            .field("stuck_ms", ticks.age_ms())
                            .emit();
                    }
                    session.end();
                    return;
                }
            }
        });
        // A thread that cannot start is a stuck leader from its start: the leadership ends.
        if spawned.is_err() {
            stuck.store(true, Ordering::SeqCst);
        }
        Watchdog { stuck, ended }
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        self.ended.store(true, Ordering::SeqCst);
    }
}

/// Sends the first end of the leadership; a later one changes nothing.
fn report(tx: &watch::Sender<Option<Lost>>, lost: Lost) {
    tx.send_if_modified(|current| {
        if current.is_some() {
            return false;
        }
        *current = Some(lost);
        true
    });
}

/// The leadership on one session (26.10 rules 6 to 13). It gives the reason of its end.
async fn lead(shared: &Arc<Shared>, session: StateSession, pid: Option<i32>) -> LostReason {
    let end_handle = session.end_handle();
    let queue: Arc<SessionQueue> = Arc::new(tokio::sync::Mutex::new(session));
    let started = match Scheduler::start(shared.clone(), queue.clone()).await {
        Ok(s) => s,
        Err(lost) => return end(shared, &queue, lost).await,
    };
    shared
        .state
        .logger
        .event(LogLevel::Info, "alerting.leader.acquired")
        .field("instance", id_text(shared.instance))
        .field("backend_pid", pid.map_or(serde_json::Value::Null, |p| serde_json::Value::from(i64::from(p))))
        .field("runs", started.runs)
        .field("open_incidents", started.open_incidents)
        .emit();
    shared.state.alerting.set(Role::Leader);
    shared.state.metrics.alert.leader.set(1);
    let ticks = Arc::new(Ticks::new());
    let (lost_tx, mut lost_rx) = watch::channel::<Option<Lost>>(None);
    let lost_tx = Arc::new(lost_tx);
    let mut tasks = JoinSet::new();
    tasks.spawn(scheduler_loop(shared.clone(), started.scheduler, ticks.clone(), lost_tx.clone()));
    tasks.spawn(dispatch_loop(shared.clone(), queue.clone(), ticks.clone(), lost_tx.clone()));
    tasks.spawn(retention_loop(shared.clone(), queue.clone(), lost_tx.clone()));
    tasks.spawn(check_loop(shared.clone(), queue.clone(), lost_tx.clone()));
    let watchdog = Watchdog::spawn(shared, ticks, end_handle, shared.timing.leader_stuck);
    let mut stop = shared.state.stop_signal();
    let lost = loop {
        if watchdog.stuck.load(Ordering::SeqCst) {
            break Lost { reason: LostReason::Stuck, sqlstate: None };
        }
        if *stop.borrow() != StopStage::Running {
            break Lost { reason: LostReason::Stop, sqlstate: None };
        }
        if let Some(lost) = lost_rx.borrow().clone() {
            break lost;
        }
        tokio::select! {
            _ = lost_rx.changed() => {}
            _ = stop.changed() => {}
            () = tokio::time::sleep(Duration::from_millis(100)) => {}
        }
    };
    // The watchdog ends the session, so a task can see the end of the session before this loop sees the flag: the
    // reason of the end is then `stuck`.
    let lost =
        if watchdog.stuck.load(Ordering::SeqCst) { Lost { reason: LostReason::Stuck, sqlstate: None } } else { lost };
    // 26.10 rule 13: stop the scheduler, the runs, the sends in flight and the other tasks. The drop of the scheduler
    // drops its runs.
    tasks.abort_all();
    while tasks.join_next().await.is_some() {}
    drop(watchdog);
    end(shared, &queue, lost).await
}

/// The end of the leadership (26.10 rule 13, 26.18 rule 3): at a stop, `pg_advisory_unlock`; then the close of the
/// session, `alerting.leader.lost` and the gauges.
async fn end(shared: &Shared, queue: &Arc<SessionQueue>, lost: Lost) -> LostReason {
    {
        let mut session = queue.lock().await;
        if lost.reason == LostReason::Stop && !session.is_closed() {
            let _ = tokio::time::timeout(Duration::from_secs(1), session.unlock()).await;
        }
        session.close();
    }
    shared
        .state
        .logger
        .event(LogLevel::Warn, "alerting.leader.lost")
        .field("instance", id_text(shared.instance))
        .field("reason", lost.reason.as_str())
        .opt_str("sqlstate", lost.sqlstate.as_deref())
        .emit();
    shared.state.alerting.set(Role::Follower);
    let m = &shared.state.metrics.alert;
    m.leader.set(0);
    m.last_tick.set(0);
    lost.reason
}

/// The scheduler, each `SCHEDULER_TICK` (26.11 rule 3).
async fn scheduler_loop(
    shared: Arc<Shared>,
    mut scheduler: Scheduler,
    ticks: Arc<Ticks>,
    lost: Arc<watch::Sender<Option<Lost>>>,
) {
    let mut every = tokio::time::interval(shared.timing.scheduler_tick);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        // The end of a run starts an alert that waits for a slot (26.11 rule 3). The tick alone starts at most
        // `alerting.max_concurrent_evaluations` runs each `SCHEDULER_TICK`, and AL-L01 needs more.
        tokio::select! {
            _ = every.tick() => {}
            ended = scheduler.next_end(), if scheduler.has_runs() => {
                if let Err(l) = ended {
                    report(&lost, l);
                    return;
                }
                continue;
            }
        }
        #[cfg(test)]
        if tests_hook::stalled(&tests_hook::key(&shared.db)) {
            std::future::pending::<()>().await;
        }
        #[cfg(test)]
        tests_hook::block_worker(&tests_hook::key(&shared.db));
        if let Err(l) = scheduler.tick().await {
            report(&lost, l);
            return;
        }
        ticks.done(&shared, false);
    }
}

/// The dispatcher, each `DISPATCH_TICK` (26.13 rule 1). From the signal of a stop it starts no send (26.18 rule 2).
async fn dispatch_loop(
    shared: Arc<Shared>,
    queue: Arc<SessionQueue>,
    ticks: Arc<Ticks>,
    lost: Arc<watch::Sender<Option<Lost>>>,
) {
    let mut every = tokio::time::interval(shared.timing.dispatch_tick);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // The sends in flight of this leadership: the abort of this task drops them (26.10 rule 13).
    let mut sends = super::dispatch::Sends::default();
    loop {
        every.tick().await;
        if !shared.state.stopping()
            && let Err(l) = shared.dispatch.tick(&shared, &queue, &mut sends).await
        {
            report(&lost, l);
            return;
        }
        ticks.done(&shared, true);
    }
}

/// The retention task, each `RETENTION_PERIOD` after the end of its last run (26.9).
async fn retention_loop(shared: Arc<Shared>, queue: Arc<SessionQueue>, lost: Arc<watch::Sender<Option<Lost>>>) {
    let caps = retention::Caps::of(&shared);
    loop {
        tokio::time::sleep(shared.timing.retention_period).await;
        if let Err(l) = retention::run_once(&shared, &queue, &caps).await {
            report(&lost, l);
            return;
        }
    }
}

/// Reads the counts of the state for the gauges of 26.20 after a check. A failed read keeps the last values: the next
/// check reads them again.
async fn publish_gauges(shared: &Shared, session: &mut StateSession) {
    let now = shared.clock.wall();
    let at = std::time::UNIX_EPOCH + Duration::from_millis(u64::try_from(now.as_millis()).unwrap_or(0));
    let Ok(Ok(g)) = tokio::time::timeout(shared.timing.check_deadline, session.gauges(at)).await else { return };
    let m = &shared.state.metrics.alert;
    let signed = |n: u64| i64::try_from(n).unwrap_or(i64::MAX);
    m.incidents_open.set(&["firing"], signed(g.firing));
    m.incidents_open.set(&["error"], signed(g.error));
    m.members_open.set(signed(g.members));
    m.outbox_pending.set(signed(g.pending));
    m.outbox_oldest_pending.set(g.oldest_due.map_or(0, |t| (now.as_millis() - t.as_millis()).max(0) / 1000));
}

/// The check of the lock session each `LEADER_CHECK`, with a deadline (26.10 rule 9): the fence statement, then the
/// read of the version row (26.1a rule 12). A schema outside the window stops the process.
async fn check_loop(shared: Arc<Shared>, queue: Arc<SessionQueue>, lost: Arc<watch::Sender<Option<Lost>>>) {
    loop {
        tokio::time::sleep(shared.timing.leader_check).await;
        let mut session = queue.lock().await;
        if session.is_closed() {
            report(&lost, Lost { reason: LostReason::SessionLost, sqlstate: None });
            return;
        }
        let checked = tokio::time::timeout(shared.timing.check_deadline, async {
            session.check().await.map_err(|e| (e.sqlstate().map(str::to_owned), None))?;
            session.check_window().await.map_err(|e| (e.sqlstate.clone(), Some(e)))
        })
        .await;
        match checked {
            Ok(Ok(())) => publish_gauges(&shared, &mut session).await,
            Ok(Err((sqlstate, window))) => {
                if let Some(e) = window.filter(|e| e.kind == SchemaErrorKind::Refused) {
                    refuse(&shared, &e);
                }
                report(&lost, Lost { reason: LostReason::CheckFailed, sqlstate });
                return;
            }
            Err(_) => {
                report(&lost, Lost { reason: LostReason::CheckFailed, sqlstate: None });
                return;
            }
        }
    }
}

/// The stop of the ticks of the scheduler, for the tests of the watchdog (32.1 rule 3, AL-P10 and AL-P26).
#[cfg(test)]
pub(crate) mod tests_hook {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::{Duration, Instant};

    /// The state databases whose leader stops its scheduler at its next tick. The name keeps the hook of one test
    /// apart from the leaders of the other tests of the binary.
    pub static STALL_SCHEDULER: Mutex<Vec<String>> = Mutex::new(Vec::new());

    /// The state databases whose scheduler blocks its worker thread at its next tick, until the test sets the flag:
    /// a stuck async runtime when the runtime has one worker. A blocked worker runs no other task of the runtime.
    pub static BLOCK_WORKER: Mutex<Vec<(String, Arc<AtomicBool>)>> = Mutex::new(Vec::new());

    /// The key of the hooks for a state database: the name of the database for PostgreSQL, the path of the file for
    /// SQLite.
    pub fn key(db: &hune_store::StateCfg) -> String {
        match db {
            hune_store::StateCfg::Pg { options, .. } => options.database.clone(),
            hune_store::StateCfg::Sqlite(o) => o.path.display().to_string(),
        }
    }

    /// Tells if the scheduler of a leader of this database stops.
    pub fn stalled(database: &str) -> bool {
        STALL_SCHEDULER.lock().unwrap_or_else(PoisonError::into_inner).iter().any(|d| d == database)
    }

    /// Blocks the thread until the flag of this database is set, for 60 s at most, and disarms the hook.
    pub fn block_worker(database: &str) {
        let flag = {
            let mut armed = BLOCK_WORKER.lock().unwrap_or_else(PoisonError::into_inner);
            let at = armed.iter().position(|(d, _)| d == database);
            at.map(|i| armed.remove(i).1)
        };
        let Some(flag) = flag else { return };
        let end = Instant::now() + Duration::from_secs(60);
        while !flag.load(Ordering::SeqCst) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[cfg(test)]
mod watchdog_tests {
    use super::*;
    use hune_store::sqlite::SqliteEnd;

    fn lines(log: &crate::log::Logger) -> Vec<serde_json::Value> {
        log.memory_lines().iter().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    /// A SQLite session that has no complete tick for `LEADER_STUCK`: the watchdog writes `alerting.leader.stuck`
    /// before it calls the end handle, and the handle runs one time.
    #[test]
    fn a_stuck_sqlite_leader_logs_the_line_and_then_calls_the_end_handle() {
        let log = crate::log::Logger::memory(LogLevel::Debug);
        let flag = Arc::new(AtomicBool::new(false));
        let end = StateEnd::Sqlite(SqliteEnd::flag(flag.clone()));
        let ticks = Arc::new(Ticks::new());
        let watchdog = Watchdog::start(log.clone(), "i-1".to_owned(), ticks, end, Duration::from_millis(100));
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while !flag.load(Ordering::SeqCst) && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(flag.load(Ordering::SeqCst), "the end handle ran");
        assert!(watchdog.stuck.load(Ordering::SeqCst));
        let stuck: Vec<_> = lines(&log).into_iter().filter(|l| l["event"] == "alerting.leader.stuck").collect();
        assert_eq!(stuck.len(), 1, "{stuck:?}");
        assert_eq!((stuck[0]["backend"].as_str(), stuck[0]["instance"].as_str()), (Some("sqlite"), Some("i-1")));
        assert!(stuck[0]["stuck_ms"].as_u64().unwrap() >= 100, "{}", stuck[0]);
    }

    /// A leader that ticks in time is never ended, and the end of the watchdog by a drop stops its thread.
    #[test]
    fn a_leader_that_ticks_and_a_dropped_watchdog_never_call_the_end_handle() {
        let log = crate::log::Logger::memory(LogLevel::Debug);
        let flag = Arc::new(AtomicBool::new(false));
        let end = StateEnd::Sqlite(SqliteEnd::flag(flag.clone()));
        let ticks = Arc::new(Ticks::new());
        let watchdog = Watchdog::start(log.clone(), "i-2".to_owned(), ticks, end, Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(300));
        drop(watchdog);
        std::thread::sleep(Duration::from_millis(300));
        assert!(!flag.load(Ordering::SeqCst));
        assert!(lines(&log).iter().all(|l| l["event"] != "alerting.leader.stuck"));
    }
}
