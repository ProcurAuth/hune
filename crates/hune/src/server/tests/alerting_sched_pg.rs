// SPDX-License-Identifier: MIT OR Apache-2.0
//! The scheduler of 26.11 tick by tick on a real PostgreSQL server: the reconcile of 25.14 against a catalog that the
//! test refreshes, a new leader on an invalid entry, a run task that panics, and a removal or a check whose transaction
//! fails with an error of the class `23`. Then the load of one session: alerts with many series that change at each
//! run, and the ticks of the dispatcher that the watchdog of 26.10 rule 12 reads.
//!
//! For the tick tests, a pod gives the state, the sources and the stores. The test stops the leader loop of the pod,
//! and it leads with its own lock session, its own catalog and a clock whose offset it sets.
//!
//! The tests are ignored without a server: start them with `tests/ci/pgwire.sh`.

use super::alerting_pg::{
    FOLDER, cell, create_alert, fake_cpu, keys, meta, named, number, primary_config, save_alert, store_config,
    wait_leader,
};
use super::fake_ch::{Fake, Rec, Step, healthy, ok};
use super::harness::*;
use super::pg_env::PgEnv;
use crate::alerting::scheduler::Scheduler;
use crate::alerting::{Clock, Dispatch, DispatchTick, SessionQueue, Shared, SystemClock};
use crate::config::AlertingConfig;
use hune_core::time::UtcMillis;
use hune_store::postgres::alert_state::{LockSession, LockTry, StateBlock};
use hune_store::{Catalog, DocKey, FolderId, Store, Uid, VersionKind};
use hune_store::{StateCfg, StateDb};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::time::Duration;
use tokio::time::Instant;

const OPEN: &str = "SELECT count(*) FROM hune_alert_incidents WHERE open_key IS NOT NULL";

/// An alert on the source `prod` with `every` = `1h`: after its first run, it runs again only when its etag changes
/// (26.11 rule 7), so each run of a test is one that the test starts. The value of `host=a` breaches above 90.
fn alert(uid: &str, enabled: bool, channel: &str) -> String {
    format!(
        r#"{{"format_version": 1, "uid": "{uid}", "title": "CPU {uid}", "enabled": {enabled}, "unit": "percent",
 "every": "1h",
 "queries": [{{"ref": "A", "source": "prod", "format": "table", "sql": ["SELECT host, value FROM cpu"],
   "time_from": "now-5m", "min_interval": null, "max_data_points": 1}}],
 "expressions": [{{"ref": "B", "kind": "threshold", "input": "A",
   "steps": [{{"severity": "critical", "is": "above", "values": [90]}}]}}],
 "condition": "B", "fire_after": null, "keep_firing_for": null, "if_no_data": "error", "if_error": "error",
 "notify": [{{"after": "0m", "channels": ["{channel}"]}}]}}"#
    )
}

/// The clock of the module with an offset that the test sets.
#[derive(Default)]
struct TestClock {
    offset_ms: AtomicI64,
}

impl Clock for TestClock {
    fn wall(&self) -> UtcMillis {
        UtcMillis::from_millis(SystemClock.wall().as_millis() + self.offset_ms.load(Ordering::SeqCst))
    }
}

/// A dispatcher that does nothing: the tick tests read the state rows, not the sends.
struct NoDispatch;

impl Dispatch for NoDispatch {
    fn tick<'a>(
        &'a self,
        _shared: &'a Arc<Shared>,
        _queue: &'a Arc<SessionQueue>,
        _sends: &'a mut crate::alerting::dispatch::Sends,
    ) -> DispatchTick<'a> {
        Box::pin(async { Ok(()) })
    }
}

/// A pod whose leader the test drives.
struct Driven {
    env: PgEnv,
    db: String,
    h: Harness,
    shared: Arc<Shared>,
    catalog: Arc<Catalog>,
    clock: Arc<TestClock>,
    leader: Option<(Arc<SessionQueue>, Scheduler)>,
}

impl Driven {
    /// Starts a pod on a new database with a primary PostgreSQL store, and stops its leader loop.
    async fn start(env: &PgEnv, name: &str, fake: &Fake) -> Driven {
        let db = env.fresh_database(name);
        let pg = store_config(env, &db);
        let options = crate::server::startup::pg_options(&pg, true).unwrap();
        let h = start_with_fake(fake, |_| {}, |c| primary_config(c, pg)).await;
        let state = h.state();
        state.wait_alerting(Duration::ZERO).await;
        let services = state.services().unwrap();
        let catalog = Arc::new(Catalog::load(&services.store).await.unwrap());
        let clock = Arc::new(TestClock::default());
        let shared = Arc::new(Shared {
            state: state.clone(),
            store: services.store.clone(),
            catalog: catalog.clone(),
            keys: keys(None),
            db: StateCfg::Pg { options, owner: None, block: StateBlock::Storage },
            instance: crate::alerting::new_row_id(),
            clock: clock.clone(),
            timing: test_timing().alerting,
            dispatch: Arc::new(NoDispatch),
        });
        Driven { env: env.clone(), db, h, shared, catalog, clock, leader: None }
    }

    /// The state database of the pod: the pool of the store and the connection of the application role.
    fn state_db(&self) -> StateDb {
        let StateCfg::Pg { options, block, .. } = &self.shared.db else { panic!("a PostgreSQL state") };
        StateDb::pg(self.shared.store.pg().expect("a PostgreSQL store").clone(), options.clone(), *block)
    }

    /// Ends the leadership of the test, if any, and starts a new one: the start of a leader of 26.10 rule 6.
    async fn lead(&mut self) {
        self.leader = None;
        let end = Instant::now() + Duration::from_secs(15);
        loop {
            let mut session = self.state_db().session().await.unwrap();
            if let Ok(LockTry::Granted { .. }) = session.try_lock().await {
                let queue = Arc::new(tokio::sync::Mutex::new(session));
                let started = Scheduler::start(self.shared.clone(), queue.clone()).await.expect("the start");
                self.leader = Some((queue, started.scheduler));
                return;
            }
            assert!(Instant::now() < end, "the test does not get the lock");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    async fn tick(&mut self) {
        let (_, scheduler) = self.leader.as_mut().expect("a leader");
        scheduler.tick().await.expect("the tick keeps the leadership");
    }

    /// Ticks until the condition holds.
    async fn until(&mut self, what: &str, within: Duration, f: impl Fn(&PgEnv, &str) -> bool) {
        let end = Instant::now() + within;
        loop {
            self.tick().await;
            if f(&self.env, &self.db) {
                return;
            }
            assert!(Instant::now() < end, "not within {within:?}: {what}");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    fn n(&self, sql: &str) -> i64 {
        number(&self.env, &self.db, sql)
    }

    fn q(&self, sql: &str) -> String {
        self.env.query(&self.db, sql)
    }

    fn store(&self) -> hune_store::OpenStore {
        self.h.state().services().unwrap().store.clone()
    }

    /// The poll of the catalog of the leader for the folders and one alert (5.8).
    async fn refresh(&self, uid: &str) {
        assert!(self.catalog.refresh_folders(&self.store()).await);
        assert!(self.catalog.refresh_alert(&self.store(), &Uid::parse(uid).unwrap()).await);
    }
}

fn etag_of_run(e: &PgEnv, db: &str, uid: &str) -> String {
    e.query(db, &format!("SELECT etag FROM hune_alert_runs WHERE uid = '{uid}'"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn m2_the_reconcile_applies_no_version_after_the_catalog_and_a_disable_one_time() {
    let env = PgEnv::from_env();
    let fake = fake_cpu(cell(95.0)).await;
    let mut d = Driven::start(&env, "sec_m2", &fake).await;
    let on = alert("cpu-m2", true, "ops");
    let v1 = create_alert(&d.h, &on).await;
    d.refresh("cpu-m2").await;
    d.lead().await;
    d.until("the first run opens the incident", Duration::from_secs(15), |e, db| number(e, db, OPEN) == 1).await;
    // V2, an edit: the poll of the catalog gives it to the leader.
    let edited = on.replace("\"title\": \"CPU cpu-m2\"", "\"title\": \"CPU of M2\"");
    let v2 = save_alert(&d.h, &edited, &v1, VersionKind::Save).await;
    d.refresh("cpu-m2").await;
    // V3, a disable, before the next poll: the history of the store has it, and the catalog does not.
    let off = alert("cpu-m2", false, "ops").replace("\"title\": \"CPU cpu-m2\"", "\"title\": \"CPU of M2\"");
    save_alert(&d.h, &off, &v2, VersionKind::Disable).await;
    // The reconcile applies V2 only. The etag of V2 differs from the run row, so V2 runs at once (26.11 rule 7).
    let v2_hex = v2.to_hex();
    d.until("the run of V2", Duration::from_secs(15), |e, db| etag_of_run(e, db, "cpu-m2") == v2_hex).await;
    assert_eq!(d.n(OPEN), 1, "the edit keeps the incident (25.14)");
    // The poll gives V3: the disable applies one time, in its version order, and closes the incident.
    d.refresh("cpu-m2").await;
    d.until("the close", Duration::from_secs(15), |e, db| number(e, db, OPEN) == 0).await;
    for _ in 0..5 {
        d.tick().await;
    }
    assert_eq!(d.n("SELECT count(*) FROM hune_alert_incidents"), 1, "no incident opens after the disable");
    assert_eq!(d.q("SELECT string_agg(DISTINCT leave_reason, ',') FROM hune_alert_members"), "disabled");
    let closed = named(&d.h, "incident.closed");
    assert_eq!(closed.len(), 1, "{closed:?}");
    assert_eq!(d.n("SELECT count(*) FROM hune_alert_runs"), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn m3_a_new_leader_applies_a_delete_and_a_disable_of_an_entry_that_was_invalid_at_its_start() {
    let env = PgEnv::from_env();
    let fake = fake_cpu(cell(95.0)).await;
    let mut d = Driven::start(&env, "sec_m3", &fake).await;
    create_alert(&d.h, &alert("cpu-x", true, "ops")).await;
    create_alert(&d.h, &alert("cpu-y", true, "ops")).await;
    d.refresh("cpu-x").await;
    d.refresh("cpu-y").await;
    d.lead().await;
    d.until("two open incidents", Duration::from_secs(15), |e, db| number(e, db, OPEN) == 2).await;
    // Both stored documents fail a class S check (26.11 rule 13), then a new leader starts.
    let bad = "b".repeat(64);
    env.admin(
        &d.db,
        &format!(
            "UPDATE hune_alerts SET document = '{{\"format_version\": 1}}', etag = '{bad}' \
             WHERE uid IN ('cpu-x', 'cpu-y')"
        ),
    );
    d.refresh("cpu-x").await;
    d.refresh("cpu-y").await;
    d.lead().await;
    for _ in 0..3 {
        d.tick().await;
    }
    assert_eq!(d.n(OPEN), 2, "an invalid entry keeps its state");
    // The author deletes X, and saves a valid Y with `enabled` = `false`.
    let etag = hune_store::Etag::parse_hex(&bad).unwrap();
    let folder = FolderId::parse(FOLDER).unwrap();
    d.store().delete(&DocKey::alert(Uid::parse("cpu-x").unwrap()), &etag, &folder, &meta()).await.expect("delete");
    save_alert(&d.h, &alert("cpu-y", false, "ops"), &etag, VersionKind::Save).await;
    d.refresh("cpu-x").await;
    d.refresh("cpu-y").await;
    d.until("the two closes", Duration::from_secs(15), |e, db| number(e, db, OPEN) == 0).await;
    let reason = |uid: &str| {
        d.q(&format!(
            "SELECT string_agg(DISTINCT m.leave_reason, ',') FROM hune_alert_members m \
             JOIN hune_alert_incidents i ON i.id = m.incident_id WHERE i.uid = '{uid}'"
        ))
    };
    assert_eq!((reason("cpu-x"), reason("cpu-y")), ("deleted".to_owned(), "disabled".to_owned()));
    assert_eq!(d.n("SELECT count(*) FROM hune_alert_runs"), 0);
    assert_eq!(d.n("SELECT count(*) FROM hune_alert_series"), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn l1_a_run_task_that_panics_does_not_block_its_alert() {
    let env = PgEnv::from_env();
    let fake = fake_cpu(cell(95.0)).await;
    let mut d = Driven::start(&env, "sec_l1", &fake).await;
    crate::alerting::scheduler::tests_hook::PANIC_RUN.lock().unwrap().push("cpu-l1".to_owned());
    let v1 = create_alert(&d.h, &alert("cpu-l1", true, "ops")).await;
    d.refresh("cpu-l1").await;
    d.lead().await;
    // The first run panics and writes nothing. The alert has no run row, so it is due at once again (26.11 rule 1).
    d.until("a run after the panic", Duration::from_secs(10), |e, db| number(e, db, OPEN) == 1).await;
    assert!(crate::alerting::scheduler::tests_hook::PANIC_RUN.lock().unwrap().is_empty(), "the hook panicked");
    assert_eq!(d.q("SELECT kind FROM hune_alert_incidents"), "firing");
    // A disable of the alert applies (25.14).
    save_alert(&d.h, &alert("cpu-l1", false, "ops"), &v1, VersionKind::Disable).await;
    d.refresh("cpu-l1").await;
    d.until("the close", Duration::from_secs(10), |e, db| number(e, db, OPEN) == 0).await;
    // The task that panicked left `hune_alert_runs_in_flight` (26.20).
    let metrics = get(d.h.ops, "/metrics").await.text();
    assert!(metrics.contains("hune_alert_runs_in_flight 0\n"), "{metrics}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn l2_a_removal_that_fails_on_a_clock_behind_the_open_applies_at_a_later_tick() {
    let env = PgEnv::from_env();
    let fake = fake_cpu(cell(95.0)).await;
    let mut d = Driven::start(&env, "sec_l2", &fake).await;
    let v1 = create_alert(&d.h, &alert("cpu-l2", true, "ops")).await;
    d.refresh("cpu-l2").await;
    d.lead().await;
    d.until("the open", Duration::from_secs(15), |e, db| number(e, db, OPEN) == 1).await;
    // The clock steps back by 10 min (24.2 rule 8). The leave and the close at this time are before the join and the
    // open, so the transaction of the disable fails a CHECK of 26.3 (23514).
    d.clock.offset_ms.store(-600_000, Ordering::SeqCst);
    save_alert(&d.h, &alert("cpu-l2", false, "ops"), &v1, VersionKind::Disable).await;
    d.refresh("cpu-l2").await;
    for _ in 0..3 {
        d.tick().await;
    }
    assert_eq!(d.n(OPEN), 1, "the close before the open fails");
    let metrics = get(d.h.ops, "/metrics").await.text();
    assert!(!metrics.contains("hune_alert_state_write_failures_total 0\n"), "{metrics}");
    // The clock comes back: the disable is still to apply, and a later tick applies it.
    d.clock.offset_ms.store(0, Ordering::SeqCst);
    d.until("the close", Duration::from_secs(10), |e, db| number(e, db, OPEN) == 0).await;
    assert_eq!(d.q("SELECT string_agg(DISTINCT leave_reason, ',') FROM hune_alert_members"), "disabled");
    assert_eq!(d.n("SELECT count(*) FROM hune_alert_runs"), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn l2_a_removal_at_the_start_of_a_leader_with_a_clock_behind_applies_at_a_later_tick() {
    let env = PgEnv::from_env();
    let fake = fake_cpu(cell(95.0)).await;
    let mut d = Driven::start(&env, "sec_l2s", &fake).await;
    let x = create_alert(&d.h, &alert("cpu-x", true, "ops")).await;
    let y = create_alert(&d.h, &alert("cpu-y", true, "ops")).await;
    d.refresh("cpu-x").await;
    d.refresh("cpu-y").await;
    d.lead().await;
    d.until("two open incidents", Duration::from_secs(15), |e, db| number(e, db, OPEN) == 2).await;
    // While no leader runs, X gets a disable and Y a delete. The next leader has a clock 10 min behind the last one:
    // its removals at the start fail a CHECK of 26.3 (25.14 rule 12, 24.2 rule 8).
    d.leader = None;
    save_alert(&d.h, &alert("cpu-x", false, "ops"), &x, VersionKind::Disable).await;
    let folder = FolderId::parse(FOLDER).unwrap();
    d.store().delete(&DocKey::alert(Uid::parse("cpu-y").unwrap()), &y, &folder, &meta()).await.expect("delete");
    d.refresh("cpu-x").await;
    d.refresh("cpu-y").await;
    d.clock.offset_ms.store(-600_000, Ordering::SeqCst);
    d.lead().await;
    for _ in 0..3 {
        d.tick().await;
    }
    assert_eq!(d.n(OPEN), 2, "the closes before the opens fail");
    // The clock comes back: a later tick applies the two removals.
    d.clock.offset_ms.store(0, Ordering::SeqCst);
    d.until("the two closes", Duration::from_secs(10), |e, db| number(e, db, OPEN) == 0).await;
    let reason = |uid: &str| {
        d.q(&format!(
            "SELECT string_agg(DISTINCT m.leave_reason, ',') FROM hune_alert_members m \
             JOIN hune_alert_incidents i ON i.id = m.incident_id WHERE i.uid = '{uid}'"
        ))
    };
    assert_eq!((reason("cpu-x"), reason("cpu-y")), ("disabled".to_owned(), "deleted".to_owned()));
    assert_eq!(d.n("SELECT count(*) FROM hune_alert_runs"), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn l2_a_check_fault_whose_write_fails_is_written_at_a_later_tick() {
    let env = PgEnv::from_env();
    let fake = fake_cpu(cell(95.0)).await;
    let mut d = Driven::start(&env, "sec_l2c", &fake).await;
    // The channel `nope` is not a block of the configuration: a class C fault (22.5). Its first write gets `23505`.
    crate::alerting::write::tests_hook::UNIQUE_VIOLATION.lock().unwrap().push("cpu-l2c".to_owned());
    create_alert(&d.h, &alert("cpu-l2c", true, "nope")).await;
    d.refresh("cpu-l2c").await;
    d.lead().await;
    d.until("the record not_run", Duration::from_secs(10), |e, db| {
        e.query(db, "SELECT class FROM hune_alert_runs WHERE uid = 'cpu-l2c'") == "not_run"
    })
    .await;
    assert!(crate::alerting::write::tests_hook::UNIQUE_VIOLATION.lock().unwrap().is_empty(), "the hook acted");
    assert_eq!(d.q("SELECT kind FROM hune_alert_incidents WHERE open_key IS NOT NULL"), "error");
    assert_eq!(d.n("SELECT count(*) FROM hune_alert_run_log WHERE uid = 'cpu-l2c'"), 1);
}

// ------------------------------------------------------------------ a leader with a clock ahead (M4)

/// The run log rows of `cpu-m4` that a leader with a correct clock wrote: their `run_at` is before now plus 1 min.
const RUNS_OF_B: &str =
    "SELECT count(*) FROM hune_alert_run_log WHERE uid = 'cpu-m4' AND run_at < now() + interval '1 minute'";
/// The `pending` rows that wait longer than the group window of the test (300 s), plus 1 s.
const LATE_ROWS: &str =
    "SELECT count(*) FROM hune_alert_outbox WHERE status = 'pending' AND due_at > now() + interval '301 seconds'";

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn m4_after_a_leader_with_a_clock_ahead_the_alert_runs_within_every_and_its_rows_wait_their_bound() {
    let env = PgEnv::from_env();
    let fake = fake_cpu(cell(95.0)).await;
    let mut d = Driven::start(&env, "sec_m4", &fake).await;
    // Leader A has a clock 1 h ahead. Its runs store `next_run_at` 1 h late, and the `opened` row of the incident is due
    // 1 h late.
    d.clock.offset_ms.store(3_600_000, Ordering::SeqCst);
    let every_2s = alert("cpu-m4", true, "ops").replace("\"every\": \"1h\"", "\"every\": \"2s\"");
    create_alert(&d.h, &every_2s).await;
    d.refresh("cpu-m4").await;
    d.lead().await;
    d.until("the open", Duration::from_secs(15), |e, db| number(e, db, OPEN) == 1).await;
    assert_eq!(d.n(RUNS_OF_B), 0);
    assert_eq!(d.n(LATE_ROWS), 1, "the opened row of A is due 1 h late");
    // A stops, and leader B with a correct clock starts. 26.11 rule 9: the stored `next_run_at` is later than now plus
    // `every`, so it becomes the next time of the grid, and the alert runs within `every`.
    d.leader = None;
    d.clock.offset_ms.store(0, Ordering::SeqCst);
    d.lead().await;
    d.until("a run of leader B within every", Duration::from_secs(8), |e, db| number(e, db, RUNS_OF_B) >= 1).await;
    // 26.13 rule 10: one tick of the dispatcher moves the `opened` row to now plus its longest wait, the group window.
    let queue = d.leader.as_ref().expect("a leader").0.clone();
    let dispatcher = crate::alerting::dispatch::Dispatcher::new(&d.shared.keys).unwrap();
    let mut sends = crate::alerting::dispatch::Sends::default();
    dispatcher.tick(&d.shared, &queue, &mut sends).await.expect("the tick keeps the leadership");
    assert_eq!(d.n(LATE_ROWS), 0, "the guard moved the row");
    let waits = "SELECT count(*) FROM hune_alert_outbox WHERE status = 'pending' AND attempts = 0 \
                 AND due_at > now() + interval '290 seconds'";
    assert_eq!(d.n(waits), 1, "the row still waits its group window");
    let metrics = get(d.h.ops, "/metrics").await.text();
    assert!(metrics.contains("hune_alert_clock_skew_total{table=\"runs\"} 1\n"), "{metrics}");
    assert!(metrics.contains("hune_alert_clock_skew_total{table=\"outbox\"} 1\n"), "{metrics}");
}

// ------------------------------------------------------------------ the watchdog and a stuck runtime (L3)

/// The pids of the sessions that hold an advisory lock of the database, or "" for none.
const HOLDER: &str = "SELECT coalesce(string_agg(pid::text, ','), '') FROM pg_locks WHERE locktype = 'advisory' \
     AND granted AND objsubid = 1 AND database = (SELECT oid FROM pg_database WHERE datname = current_database())";

/// Sets the flag of the hook on drop, also when an assertion fails: the blocked worker then goes on.
struct Release(Arc<std::sync::atomic::AtomicBool>);

impl Drop for Release {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// 26.10 rule 12: the leader runs in a runtime with one worker, and a hook blocks this worker at the first tick of
/// the scheduler. No task of the runtime runs, the connection task of the lock session too. The watchdog thread must
/// still end the session, so that the server frees the lock and a second session takes it.
async fn the_watchdog_ends_the_session_of_a_stuck_runtime(name: &str, tls: bool) {
    let env = PgEnv::from_env();
    let fake = fake_cpu(cell(95.0)).await;
    let d = Driven::start(&env, name, &fake).await;
    let StateCfg::Pg { options, .. } = &d.shared.db else { panic!("a PostgreSQL state") };
    let mut options = options.clone();
    if tls {
        let ca_pem = std::fs::read(&env.ca_file).expect("the CA file of the test server");
        options.sslmode = hune_store::PgSslMode::VerifyFull { ca_pem, server_name: env.server_name.clone() };
    }
    let shared = Arc::new(Shared {
        state: d.shared.state.clone(),
        store: d.shared.store.clone(),
        catalog: d.shared.catalog.clone(),
        keys: d.shared.keys.clone(),
        db: StateCfg::Pg { options: options.clone(), owner: None, block: StateBlock::Storage },
        instance: crate::alerting::new_row_id(),
        clock: Arc::new(SystemClock),
        timing: test_timing().alerting,
        dispatch: Arc::new(NoDispatch),
    });
    let open =
        StateDb::pg(d.shared.store.pg().expect("a PostgreSQL store").clone(), options.clone(), StateBlock::Storage);
    let flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let release = Release(flag.clone());
    let hook = &crate::alerting::leader::tests_hook::BLOCK_WORKER;
    hook.lock().unwrap().push((d.db.clone(), flag.clone()));
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let leader = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        rt.block_on(async move {
            tokio::select! {
                () = crate::alerting::leader::run(shared, Some(open)) => {}
                _ = stop_rx => {}
            }
        });
        rt.shutdown_background();
    });
    // The hook disarms itself when it blocks the worker.
    let end = Instant::now() + Duration::from_secs(20);
    while hook.lock().unwrap().iter().any(|(db, _)| *db == d.db) {
        assert!(Instant::now() < end, "the leader does not start");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let blocked = Instant::now();
    let old = d.q(HOLDER);
    assert!(!old.is_empty() && !old.contains(','), "the blocked leader holds the lock: {old:?}");
    // `LEADER_STUCK` is 3 s in the tests. The server ends a session at the end of its connection.
    let within = test_timing().alerting.leader_stuck + Duration::from_secs(10);
    loop {
        let mut s = LockSession::connect(&options, StateBlock::Storage).await.expect("a second session");
        if let Ok(LockTry::Granted { .. }) = s.try_lock().await {
            break;
        }
        drop(s);
        let held = d.q(HOLDER);
        assert!(blocked.elapsed() < within, "the lock of the stuck leader stays held by {held} after {within:?}");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert!(!flag.load(Ordering::SeqCst), "the worker is still blocked");
    assert_eq!(d.n(&format!("SELECT count(*) FROM pg_stat_activity WHERE pid = {old}")), 0, "the session ended");
    drop(release);
    let _ = stop_tx.send(());
    leader.join().unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn l3_the_watchdog_ends_the_lock_session_of_a_stuck_runtime() {
    the_watchdog_ends_the_session_of_a_stuck_runtime("sec_l3", false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn l3_the_watchdog_ends_the_lock_session_of_a_stuck_runtime_with_tls() {
    the_watchdog_ends_the_session_of_a_stuck_runtime("sec_l3t", true).await;
}

// ------------------------------------------------------------------ the load of one session (M1)

/// The series of each alert of the load test.
const LOAD_SERIES: usize = 2_000;

/// An alert of the load test: `every` = `2s`, and the query of the table `load`.
fn load_alert(uid: &str) -> String {
    alert(uid, true, "ops").replace("\"every\": \"1h\"", "\"every\": \"2s\"").replace("FROM cpu", "FROM load")
}

/// A fake ClickHouse: the table `load` gives `LOAD_SERIES` hosts in breach, with a value that changes at each query,
/// so each decided run writes each series row, each member row and each value (26.12 steps 2, 7 and 9). The table
/// `cpu` gives one host in breach.
async fn fake_load() -> Fake {
    let n = Arc::new(AtomicU64::new(0));
    Fake::start(healthy(move |rec: &Rec| -> Vec<Step> {
        let mut body = String::from("[\"host\",\"value\"]\n[\"String\",\"Float64\"]\n");
        if rec.sql().contains("FROM load") {
            let v = 91 + n.fetch_add(1, Ordering::SeqCst) % 7;
            for i in 0..LOAD_SERIES {
                body.push_str(&format!("[\"h{i:05}\",{v}]\n"));
            }
        } else {
            body.push_str("[\"a\",95]\n");
        }
        ok(rec, &body)
    }))
    .await
}

/// The dispatcher of 26.13 with the time of its longest tick: the watchdog of 26.10 rule 12 reads the complete ticks.
struct TimedDispatch {
    inner: crate::alerting::dispatch::Dispatcher,
    longest_ms: AtomicU64,
}

impl Dispatch for TimedDispatch {
    fn tick<'a>(
        &'a self,
        shared: &'a Arc<Shared>,
        queue: &'a Arc<SessionQueue>,
        sends: &'a mut crate::alerting::dispatch::Sends,
    ) -> DispatchTick<'a> {
        Box::pin(async move {
            let started = Instant::now();
            let done = self.inner.tick(shared, queue, sends).await;
            let ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            self.longest_ms.fetch_max(ms, Ordering::SeqCst);
            done
        })
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn m1_alerts_with_many_series_keep_the_ticks_of_the_leader_under_leader_stuck() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("sec_m1");
    let fake = fake_load().await;
    let pg = store_config(&env, &db);
    let options = crate::server::startup::pg_options(&pg, true).unwrap();
    // The shape of the reference load of 26.9 (A alerts of S series each E seconds) at a small scale: 2 alerts of
    // 2,000 series with `every` = `2s`, so 2,000 series rows, member rows and values for each second, on one lock
    // session. With one statement for each row, the write of one run took 2.3 s to 3 s on the test host, and the
    // dispatcher waited behind it: `LEADER_STUCK` is 3 s.
    let h = start_with_fake(
        &fake,
        |_| {},
        |c| {
            primary_config(c, pg);
            if let AlertingConfig::Enabled(a) = &mut c.alerting {
                a.max_series = u32::try_from(LOAD_SERIES).unwrap();
            }
        },
    )
    .await;
    // The leader of the test: the leader loop of 26.10 with the dispatcher of 26.13 in a timer.
    let state = h.state();
    state.wait_alerting(Duration::ZERO).await;
    let AlertingConfig::Enabled(keys) = &state.config.alerting else { panic!("alerting is on") };
    let dispatch = Arc::new(TimedDispatch {
        inner: crate::alerting::dispatch::Dispatcher::new(keys).unwrap(),
        longest_ms: AtomicU64::new(0),
    });
    let services = state.services().unwrap();
    let shared = Arc::new(Shared {
        state: state.clone(),
        store: services.store.clone(),
        catalog: services.catalog.clone(),
        keys: keys.clone(),
        db: StateCfg::Pg { options: options.clone(), owner: None, block: StateBlock::Storage },
        instance: crate::alerting::new_row_id(),
        clock: Arc::new(SystemClock),
        timing: test_timing().alerting,
        dispatch: dispatch.clone(),
    });
    let open =
        StateDb::pg(services.store.pg().expect("a PostgreSQL store").clone(), options.clone(), StateBlock::Storage);
    let leader = tokio::spawn(crate::alerting::leader::run(shared, Some(open)));
    wait_leader(&h, Duration::from_secs(15)).await;
    for i in 0..2 {
        create_alert(&h, &load_alert(&format!("load-{i}"))).await;
    }
    create_alert(&h, &alert("small", true, "ops")).await;
    let end = Instant::now() + Duration::from_secs(60);
    while number(&env, &db, OPEN) < 3 {
        assert!(Instant::now() < end, "the incidents of the load alerts do not open");
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    let before = number(&env, &db, "SELECT count(*) FROM hune_alert_run_log WHERE uid LIKE 'load-%'");
    dispatch.longest_ms.store(0, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_secs(20)).await;
    let longest = dispatch.longest_ms.load(Ordering::SeqCst);
    let runs = number(&env, &db, "SELECT count(*) FROM hune_alert_run_log WHERE uid LIKE 'load-%'") - before;
    eprintln!("m1: the longest tick of the dispatcher took {longest} ms; the load alerts ran {runs} times in 20 s");
    let lost = named(&h, "alerting.leader.lost");
    assert!(lost.is_empty(), "the leadership ended: {lost:?}; the longest tick took {longest} ms");
    assert!(longest < 3_000, "the longest tick of the dispatcher took {longest} ms: LEADER_STUCK is 3 s");
    assert!(runs >= 2 * 5, "the load alerts ran {runs} times in 20 s");
    assert_eq!(number(&env, &db, "SELECT count(*) FROM hune_alert_members"), 2 * 2_000 + 1);
    leader.abort();
}

/// AL-P27, found by the load test of 32.13. The leader started at most `alerting.max_concurrent_evaluations` runs at
/// each `SCHEDULER_TICK`. A run takes a few milliseconds, so the slots stood free until the next tick. With the
/// default of 8 slots and a tick of 1 s, that gives 8 runs each second. 1,000 alerts with `every` = `1m` need 17.
/// Now the leader starts an alert in line when a run ends (26.11 rule 3).
///
/// Here there are 2 slots, a tick of 2 s and 12 alerts that are due at once. With one start for each slot at each
/// tick, the 12 first runs need 12 s. Now they need less than 2 s.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn l4_a_run_that_ends_starts_an_alert_that_waits_for_a_slot_before_the_next_tick() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("sec_l4");
    let fake = Fake::start(healthy(|rec: &Rec| -> Vec<Step> {
        ok(rec, "[\"host\",\"value\"]\n[\"String\",\"Float64\"]\n[\"a\",50]\n")
    }))
    .await;
    let pg = store_config(&env, &db);
    let options = crate::server::startup::pg_options(&pg, true).unwrap();
    let h = start_with_fake(
        &fake,
        |_| {},
        |c| {
            primary_config(c, pg);
            if let AlertingConfig::Enabled(a) = &mut c.alerting {
                a.max_concurrent_evaluations = 2;
            }
        },
    )
    .await;
    let state = h.state();
    state.wait_alerting(Duration::ZERO).await;
    let AlertingConfig::Enabled(keys) = &state.config.alerting else { panic!("alerting is on") };
    let services = state.services().unwrap();
    let mut timing = test_timing().alerting;
    timing.scheduler_tick = Duration::from_secs(2);
    let shared = Arc::new(Shared {
        state: state.clone(),
        store: services.store.clone(),
        catalog: services.catalog.clone(),
        keys: keys.clone(),
        db: StateCfg::Pg { options: options.clone(), owner: None, block: StateBlock::Storage },
        instance: crate::alerting::new_row_id(),
        clock: Arc::new(SystemClock),
        timing,
        dispatch: Arc::new(NoDispatch),
    });
    // The alerts exist before the leader starts, so all of them are due at its first tick.
    for i in 0..12 {
        create_alert(&h, &alert(&format!("wait-{i:02}"), true, "ops")).await;
    }
    let open =
        StateDb::pg(services.store.pg().expect("a PostgreSQL store").clone(), options.clone(), StateBlock::Storage);
    let leader = tokio::spawn(crate::alerting::leader::run(shared, Some(open)));
    wait_leader(&h, Duration::from_secs(15)).await;
    let end = Instant::now() + Duration::from_secs(6);
    let mut ran = 0;
    while Instant::now() < end {
        ran = number(&env, &db, "SELECT count(*) FROM hune_alert_runs WHERE uid LIKE 'wait-%'");
        if ran == 12 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    leader.abort();
    assert_eq!(ran, 12, "after 6 s, only {ran} of 12 alerts that were due at once ran: one start for each tick of 2 s");
}
