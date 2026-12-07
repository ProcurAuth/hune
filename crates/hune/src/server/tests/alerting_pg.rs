// SPDX-License-Identifier: MIT OR Apache-2.0
//! The leader of the alerting module in `serve`, with a real PostgreSQL server and a fake ClickHouse (32.6, AL-P):
//! the lock and the grid, two pods and a failover, a stop, PostgreSQL away, a check that fails, a class 23 error, the
//! changes of 25.14, and a read-only deployment with the state database of `alerting.postgres` (26.1a).
//!
//! The tests are in-process: each pod is a `serve` of this process. They are ignored without a server: start them
//! with `tests/ci/pgwire.sh`, which runs PostgreSQL in a container and sets the variables that `pg_env` reads.

use super::fake_ch::{Fake, Rec, Step, healthy, ok};
use super::harness::*;
use super::pg_env::PgEnv;
use crate::config::{
    AlertingConfig, AlertingEnabled, ChannelConfig, ChannelKind, Config, PostgresConfig, PostgresConnection,
    PostgresOwnerConfig, Secret, SslMode, StorageConfig,
};
use hune_store::{DocKey, FolderId, FolderTitle, Message, Store, Subject, Uid, VersionKind, WriteMeta};
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

pub(super) const FOLDER: &str = "ops";

/// The connection keys of a Hune database of the test server, with the application role and no TLS.
pub(super) fn connection(env: &PgEnv, database: &str, port: u16) -> PostgresConnection {
    PostgresConnection {
        host: env.host.clone(),
        port,
        database: database.to_owned(),
        user: env.app_user.clone(),
        password: Secret::new(env.app_password.clone()),
        sslmode: SslMode::Disable,
        tls: None,
        max_connections: 4,
        connect_timeout: Duration::from_millis(500),
        statement_timeout: Duration::from_secs(10),
        schema_lock_timeout: Duration::from_secs(1),
        owner: PostgresOwnerConfig {
            host: env.host.clone(),
            port: env.port,
            user: env.owner_user.clone(),
            password: Secret::new(env.owner_password.clone()),
            statement_timeout: Duration::from_secs(10),
        },
    }
}

/// The keys of the block `alerting` of a test: small values (32.1 rule 5) and the channel `ops`.
pub(super) fn keys(postgres: Option<PostgresConnection>) -> AlertingEnabled {
    AlertingEnabled {
        min_interval: Duration::from_secs(1),
        max_evaluation_time: Duration::from_secs(5),
        max_concurrent_evaluations: 4,
        max_series: 100,
        max_cells: 100_000,
        max_silence: Duration::from_secs(86_400),
        quick_silence: Duration::from_secs(3_600),
        value_retention: Duration::from_secs(86_400),
        incident_retention: Duration::from_secs(86_400),
        transition_retention: Duration::from_secs(86_400),
        repeat_interval: Duration::from_secs(60),
        // The rows of these tests never come due, so the dispatcher sends nothing: the tests of the dispatcher set a
        // window of 1 s (`alerting_dispatch`).
        group_window: Duration::from_secs(300),
        max_series_listed: 10,
        public_url: "https://hune.example.org".to_owned(),
        ca_file: None,
        ca_pem: None,
        state: match postgres {
            Some(connection) => crate::config::StateConfig::AlertingPostgres(connection),
            None => crate::config::StateConfig::StorePostgres,
        },
        channels: vec![ChannelConfig {
            name: "ops".to_owned(),
            label: "Ops".to_owned(),
            timeout: Duration::from_secs(5),
            // A plain channel on a closed port of the loopback: C40 needs no CA file, and no send leaves the host.
            kind: ChannelKind::Webhook {
                url: Secret::new("http://127.0.0.1:9/hune".to_owned()),
                plain_http: true,
                header_name: "Authorization".to_owned(),
                header_value: Secret::new("test-token-0001".to_owned()),
            },
        }],
    }
}

/// An alert on the source `prod` with `every` = `1s`: the value of `host=a` breaches above 90 (critical).
pub(super) fn alert_json(uid: &str, enabled: bool, channel: &str) -> String {
    format!(
        r#"{{"format_version": 1, "uid": "{uid}", "title": "CPU {uid}", "enabled": {enabled}, "unit": "percent",
 "every": "1s",
 "queries": [{{"ref": "A", "source": "prod", "format": "table", "sql": ["SELECT host, value FROM cpu"],
   "time_from": "now-5m", "min_interval": null, "max_data_points": 1}}],
 "expressions": [{{"ref": "B", "kind": "threshold", "input": "A",
   "steps": [{{"severity": "critical", "is": "above", "values": [90]}}]}}],
 "condition": "B", "fire_after": null, "keep_firing_for": null, "if_no_data": "error", "if_error": "error",
 "notify": [{{"after": "0m", "channels": ["{channel}"]}}]}}"#
    )
}

/// A fake ClickHouse whose table `cpu` gives `host=a` with the value of the cell.
pub(super) async fn fake_cpu(value: Arc<AtomicU64>) -> Fake {
    Fake::start(healthy(move |rec: &Rec| -> Vec<Step> {
        let v = f64::from_bits(value.load(Ordering::SeqCst));
        ok(rec, &format!("[\"host\",\"value\"]\n[\"String\",\"Float64\"]\n[\"a\",{v}]\n"))
    }))
    .await
}

pub(super) fn cell(v: f64) -> Arc<AtomicU64> {
    Arc::new(AtomicU64::new(v.to_bits()))
}

/// The block `storage.postgres` of a store on a database of the test server.
pub(super) fn store_config(env: &PgEnv, database: &str) -> PostgresConfig {
    PostgresConfig {
        seed_path: None,
        poll_interval: Duration::from_millis(200),
        history_keep: Some(100),
        connection: connection(env, database, env.port),
    }
}

/// A pod on a PostgreSQL store: the state database is the database of the store (26.1a rule 1).
async fn primary_pod(env: &PgEnv, database: &str, fake: &Fake) -> Harness {
    let pg = store_config(env, database);
    start_with_fake(fake, |_| {}, |c| primary_config(c, pg)).await
}

pub(super) fn primary_config(c: &mut Config, pg: PostgresConfig) {
    c.storage = StorageConfig { read_only: false, store: crate::config::StoreConfig::Postgres(pg) };
    c.alerting = AlertingConfig::Enabled(keys(None));
}

/// Writes the folder `ops` and an alert file into a volume (22.10).
fn write_alert_file(root: &Path, uid: &str, enabled: bool) {
    let folder = root.join(FOLDER);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("_folder.json"), "{\n  \"format_version\": 1,\n  \"title\": \"Ops\"\n}\n").unwrap();
    std::fs::write(folder.join(format!("{uid}.alert.json")), alert_json(uid, enabled, "ops")).unwrap();
}

/// A pod of a read-only deployment: the alert files of a read-only volume, and the state database of
/// `alerting.postgres` (26.1a rule 2). `port` is the port of the state database for the pod.
async fn read_only_pod(env: &PgEnv, database: &str, port: u16, fake: &Fake, fill: impl FnOnce(&Path)) -> Harness {
    let state = connection(env, database, port);
    start_with_fake(fake, fill, |c| {
        super::harness::make_read_only(c);
        c.alerting = AlertingConfig::Enabled(keys(Some(state)));
    })
    .await
}

pub(super) fn meta() -> WriteMeta {
    WriteMeta {
        saved_by: Subject::parse(Subject::ANONYMOUS).unwrap(),
        saved_at: hune_core::time::UtcMillis::from_millis(1_796_126_700_000),
        message: Message::default(),
        save_id: None,
    }
}

fn canonical(json: &str) -> hune_core::alert::CanonicalAlert {
    hune_core::alert::read_stored_alert(json.as_bytes(), None).expect("a valid alert").alert
}

/// Creates the folder `ops` and an alert in the store of a pod. It gives the etag.
pub(super) async fn create_alert(h: &Harness, json: &str) -> hune_store::Etag {
    let state = h.state();
    let store = &state.services().unwrap().store;
    let folder = FolderId::parse(FOLDER).unwrap();
    let _ = store.create_folder(&folder, &FolderTitle::parse("Ops").unwrap()).await;
    store.create(&folder, &canonical(json), VersionKind::Create, &meta()).await.expect("create").etag.expect("an etag")
}

/// Saves a version of an alert of the store. It gives the new etag.
pub(super) async fn save_alert(
    h: &Harness,
    json: &str,
    etag: &hune_store::Etag,
    kind: VersionKind,
) -> hune_store::Etag {
    let state = h.state();
    let store = &state.services().unwrap().store;
    let folder = FolderId::parse(FOLDER).unwrap();
    store.save(&canonical(json), etag, &folder, kind, &meta()).await.expect("save").etag.expect("an etag")
}

pub(super) fn events(h: &Harness) -> Vec<Value> {
    h.logger.memory_lines().iter().map(|l| serde_json::from_str(l).unwrap()).collect()
}

pub(super) fn named(h: &Harness, name: &str) -> Vec<Value> {
    events(h).into_iter().filter(|e| e["event"] == name).collect()
}

pub(super) async fn role(h: &Harness) -> String {
    let r = get(h.ops, "/readyz").await;
    assert_eq!(r.status, 200, "{}", r.text());
    r.json()["alerting"].as_str().unwrap().to_owned()
}

/// Waits until the condition holds, for `within` at most.
pub(super) async fn eventually<F: std::future::Future<Output = bool>>(
    what: &str,
    within: Duration,
    mut f: impl FnMut() -> F,
) {
    let end = tokio::time::Instant::now() + within;
    while tokio::time::Instant::now() < end {
        if f().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("not within {within:?}: {what}");
}

/// Waits until the pod leads. A failure shows the events of the module.
pub(super) async fn wait_leader(h: &Harness, within: Duration) {
    let end = tokio::time::Instant::now() + within;
    while tokio::time::Instant::now() < end {
        if role(h).await == "leader" {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let lines: Vec<String> = events(h)
        .into_iter()
        .filter(|e| e["event"].as_str().is_some_and(|n| n.starts_with("alerting.") || n.starts_with("store.schema")))
        .map(|e| e.to_string())
        .collect();
    panic!("the pod does not lead within {within:?}: {lines:#?}");
}

pub(super) fn number(env: &PgEnv, db: &str, sql: &str) -> i64 {
    env.query(db, sql).parse().unwrap_or_else(|_| panic!("not a number: {sql}"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_p01_al_p05_one_pod_leads_runs_on_its_grid_and_unlocks_at_a_stop() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_p01");
    let fake = fake_cpu(cell(95.0)).await;
    let mut h = primary_pod(&env, &db, &fake).await;
    wait_leader(&h, Duration::from_secs(10)).await;
    let acquired = named(&h, "alerting.leader.acquired");
    assert_eq!(acquired.len(), 1);
    assert!(acquired[0]["backend_pid"].is_i64() && acquired[0]["instance"].is_string(), "{}", acquired[0]);
    create_alert(&h, &alert_json("cpu-high", true, "ops")).await;
    eventually("three runs", Duration::from_secs(15), || async {
        number(&env, &db, "SELECT count(*) FROM hune_alert_run_log WHERE uid = 'cpu-high'") >= 3
    })
    .await;
    // 26.11 rule 5: after the first run (due at once), each run starts on the grid of the uid, with every = 1s.
    let offset = crate::alerting::scheduler::grid_offset("cpu-high", 1_000) as i64;
    let times: Vec<i64> = env
        .query(
            &db,
            "SELECT (extract(epoch FROM run_at) * 1000)::bigint FROM hune_alert_run_log WHERE uid = 'cpu-high' \
             ORDER BY run_at",
        )
        .lines()
        .map(|l| l.parse().unwrap())
        .collect();
    for t in &times[1..] {
        let late = (t - offset).rem_euclid(1_000);
        assert!(late < 500, "a run starts {late} ms after its time of the grid: {times:?}");
    }
    // The run opens the firing incident with its pair and its `opened` row (26.12).
    assert_eq!(
        env.query(&db, "SELECT kind || ' ' || level FROM hune_alert_incidents WHERE open_key IS NOT NULL"),
        "firing critical"
    );
    assert_eq!(number(&env, &db, "SELECT count(*) FROM hune_alert_outbox WHERE kind = 'opened'"), 1);
    assert_eq!(env.query(&db, "SELECT class || ' ' || effect FROM hune_alert_runs"), "decided decided");
    assert_eq!(named(&h, "incident.opened").len(), 1);
    // The queries of a run carry the identity of the alert (24.4).
    let q = fake.queries().into_iter().last().expect("a query");
    assert_eq!(q.param("log_comment").as_deref(), Some(r#"{"app":"hune","kind":"alert","uid":"cpu-high","ref":"A"}"#));
    let run_line = named(&h, "query.run").into_iter().find(|e| e["kind"] == "alert").expect("query.run of a run");
    assert!(run_line["request_id"].is_null() && run_line["subject"].is_null(), "{run_line}");
    // The metrics of 26.20.
    let metrics = get(h.ops, "/metrics").await.text();
    assert!(metrics.contains("hune_alert_leader 1\n"), "{metrics}");
    assert!(metrics.contains("hune_alert_alerts{state=\"enabled\"} 1\n"), "{metrics}");
    assert!(!metrics.contains("hune_alert_last_tick_timestamp_seconds 0\n"));
    // AL-P05: a stop unlocks and writes `alerting.leader.lost` with `stop`.
    assert_eq!(h.stop().await, 0);
    let lost = named(&h, "alerting.leader.lost");
    assert_eq!(lost.len(), 1);
    assert_eq!(lost[0]["reason"], "stop");
    assert_eq!(
        number(
            &env,
            &db,
            "SELECT count(*) FROM pg_locks WHERE locktype = 'advisory' AND objid = (8532464671393841155 & 4294967295)::oid \
             AND database = (SELECT oid FROM pg_database WHERE datname = current_database())"
        ),
        0
    );
    // The overdue alert runs one time after the start, with no catch-up of the missed times (26.11 rule 8). The next
    // run is the first time of the grid later than the end of that run (rule 6), so the gap between the first two
    // runs after the start is any value from 0 to `every`. The runs after it each take one time of the grid: no burst.
    let before = number(&env, &db, "SELECT count(*) FROM hune_alert_run_log");
    tokio::time::sleep(Duration::from_secs(3)).await;
    let h = primary_pod(&env, &db, &fake).await;
    eventually("three runs after the restart", Duration::from_secs(10), || async {
        number(&env, &db, "SELECT count(*) FROM hune_alert_run_log") >= before + 3
    })
    .await;
    let runs: Vec<(i64, i64)> = env
        .query(
            &db,
            &format!(
                "SELECT (extract(epoch FROM run_at) * 1000)::bigint || ' ' || duration_ms FROM hune_alert_run_log \
                 ORDER BY run_at OFFSET {before} LIMIT 3"
            ),
        )
        .lines()
        .map(|l| {
            let (t, d) = l.split_once(' ').unwrap();
            (t.parse().unwrap(), d.parse().unwrap())
        })
        .collect();
    let &[(t1, d1), (t2, _), (t3, _)] = &runs[..] else { panic!("three runs: {runs:?}") };
    assert!(t2 >= t1 + d1, "the second run after the start starts before the end of the first: {runs:?}");
    for t in [t2, t3] {
        let late = (t - offset).rem_euclid(1_000);
        assert!(late < 500, "a run after the start starts {late} ms after its time of the grid: {runs:?}");
    }
    assert!(t3 - t2 >= 500, "two runs after the start take one time of the grid: {runs:?}");
    drop(h);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_p02_al_p03_two_pods_have_one_leader_and_the_other_takes_over_after_a_kill() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_p02");
    let fake = fake_cpu(cell(95.0)).await;
    let a = primary_pod(&env, &db, &fake).await;
    let b = primary_pod(&env, &db, &fake).await;
    create_alert(&a, &alert_json("cpu-high", true, "ops")).await;
    eventually("one leader", Duration::from_secs(10), || async {
        let roles = [role(&a).await, role(&b).await];
        roles.iter().filter(|r| *r == "leader").count() == 1 && roles.iter().any(|r| r == "follower")
    })
    .await;
    // At each sample, at most one pod leads.
    for _ in 0..10 {
        let leaders = [role(&a).await, role(&b).await].iter().filter(|r| *r == "leader").count();
        assert_eq!(leaders, 1);
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    eventually("an open incident", Duration::from_secs(10), || async {
        number(&env, &db, "SELECT count(*) FROM hune_alert_incidents WHERE open_key IS NOT NULL") == 1
    })
    .await;
    let incident = env.query(&db, "SELECT id FROM hune_alert_incidents WHERE open_key IS NOT NULL");
    let (leader, follower) = if role(&a).await == "leader" { (a, b) } else { (b, a) };
    // The kill of the leader: its loop ends with no unlock, and the server ends its session.
    leader.state().wait_alerting(Duration::ZERO).await;
    let runs_before = number(&env, &db, "SELECT count(*) FROM hune_alert_run_log");
    eventually("the other pod leads", Duration::from_secs(10), || async { role(&follower).await == "leader" }).await;
    eventually("the new leader runs", Duration::from_secs(10), || async {
        number(&env, &db, "SELECT count(*) FROM hune_alert_run_log") > runs_before + 2
    })
    .await;
    // The incident stays open with its pair and its row: no second incident and no second `opened` row.
    assert_eq!(env.query(&db, "SELECT id FROM hune_alert_incidents WHERE open_key IS NOT NULL"), incident);
    assert_eq!(number(&env, &db, "SELECT count(*) FROM hune_alert_incidents"), 1);
    assert_eq!(number(&env, &db, "SELECT count(*) FROM hune_alert_outbox"), 1);
    assert_eq!(named(&follower, "alerting.leader.acquired").len(), 1);
    drop(leader);
}

/// A TCP relay to PostgreSQL that the test can cut: each connection ends, and new ones are refused, until the test
/// opens it again.
struct Relay {
    port: u16,
    open: Arc<std::sync::atomic::AtomicBool>,
    conns: Arc<Mutex<Vec<JoinHandle<()>>>>,
    task: JoinHandle<()>,
}

impl Relay {
    async fn start(target: u16) -> Relay {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let open = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let conns: Arc<Mutex<Vec<JoinHandle<()>>>> = Arc::new(Mutex::new(Vec::new()));
        let (o, c) = (open.clone(), conns.clone());
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut inbound, _)) = listener.accept().await else { return };
                if !o.load(Ordering::SeqCst) {
                    continue;
                }
                let h = tokio::spawn(async move {
                    if let Ok(mut outbound) = TcpStream::connect(("127.0.0.1", target)).await {
                        drop(tokio::io::copy_bidirectional(&mut inbound, &mut outbound).await);
                    }
                });
                c.lock().await.push(h);
            }
        });
        Relay { port, open, conns, task }
    }

    async fn cut(&self) {
        self.open.store(false, Ordering::SeqCst);
        for h in self.conns.lock().await.drain(..) {
            h.abort();
        }
    }

    fn reopen(&self) {
        self.open.store(true, Ordering::SeqCst);
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_p21_al_p06_a_read_only_deployment_runs_its_files_and_pauses_while_postgres_is_away() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_p21");
    let fake = fake_cpu(cell(95.0)).await;
    let relay = Relay::start(env.port).await;
    let h = read_only_pod(&env, &db, relay.port, &fake, |root| write_alert_file(root, "cpu-file", true)).await;
    // 26.1a: the schema work of the state database runs in the leader loop and writes its events with the block.
    wait_leader(&h, Duration::from_secs(15)).await;
    let created = named(&h, "store.schema.created");
    assert_eq!(created.len(), 1, "{:?}", events(&h));
    assert_eq!(created[0]["block"], "alerting.postgres");
    eventually("an open incident", Duration::from_secs(10), || async {
        number(&env, &db, "SELECT count(*) FROM hune_alert_incidents WHERE open_key IS NOT NULL") == 1
    })
    .await;
    // The tables of the documents stay empty (26.1a rule 4, AL-T19).
    for table in ["hune_folders", "hune_dashboards", "hune_versions", "hune_alerts", "hune_alert_versions"] {
        assert_eq!(number(&env, &db, &format!("SELECT count(*) FROM {table}")), 0, "{table}");
    }
    // AL-P06: PostgreSQL away. The pod pauses one time, `/readyz` stays 200 and the dashboards serve.
    relay.cut().await;
    eventually("the pause", Duration::from_secs(15), || async { role(&h).await == "paused" }).await;
    assert_eq!(get(h.addr, "/api/dashboards").await.status, 200);
    let runs_in_pause = number(&env, &db, "SELECT count(*) FROM hune_alert_run_log");
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(number(&env, &db, "SELECT count(*) FROM hune_alert_run_log"), runs_in_pause, "no run in a pause");
    let paused = named(&h, "alerting.paused");
    assert_eq!(paused.len(), 1, "{paused:?}");
    assert!(matches!(paused[0]["reason"].as_str(), Some("session_lost" | "connect_failed")), "{}", paused[0]);
    assert!(get(h.ops, "/metrics").await.text().contains("hune_alert_paused 1\n"));
    relay.reopen();
    eventually("the leader again", Duration::from_secs(15), || async { role(&h).await == "leader" }).await;
    let resumed = named(&h, "alerting.resumed");
    assert_eq!(resumed.len(), 1);
    assert!(resumed[0]["paused_seconds"].is_u64());
    eventually("runs after the pause", Duration::from_secs(10), || async {
        number(&env, &db, "SELECT count(*) FROM hune_alert_run_log") > runs_in_pause
    })
    .await;
    // 25.14 rule 10: `enabled` = `false` in the file is a disable: the incident closes and the state goes.
    let root = std::fs::canonicalize(h.dir.path()).unwrap();
    std::fs::write(root.join(FOLDER).join("cpu-file.alert.json"), alert_json("cpu-file", false, "ops")).unwrap();
    eventually("the close", Duration::from_secs(10), || async {
        number(&env, &db, "SELECT count(*) FROM hune_alert_incidents WHERE open_key IS NOT NULL") == 0
    })
    .await;
    assert_eq!(env.query(&db, "SELECT leave_reason FROM hune_alert_members"), "disabled");
    assert_eq!(number(&env, &db, "SELECT count(*) FROM hune_alert_runs"), 0);
    assert_eq!(number(&env, &db, "SELECT count(*) FROM hune_alert_series"), 0);
    assert_eq!(named(&h, "incident.closed")[0]["reason"], "disabled");
    // The file comes back enabled: a new alert with no state, then a new incident.
    std::fs::write(root.join(FOLDER).join("cpu-file.alert.json"), alert_json("cpu-file", true, "ops")).unwrap();
    eventually("a second incident", Duration::from_secs(10), || async {
        number(&env, &db, "SELECT count(*) FROM hune_alert_incidents WHERE open_key IS NOT NULL") == 1
    })
    .await;
    assert_eq!(number(&env, &db, "SELECT count(*) FROM hune_alert_incidents"), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_p22_the_schema_work_waits_in_the_leader_loop_and_never_delays_readyz() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_p22");
    let fake = fake_cpu(cell(1.0)).await;
    let holder = env.hold_schema_lock(&db);
    let h = read_only_pod(&env, &db, env.port, &fake, |root| write_alert_file(root, "cpu-wait", true)).await;
    // `/readyz` is 200 while the work waits, and the module pauses with `schema_waiting`.
    eventually("the pause", Duration::from_secs(10), || async { role(&h).await == "paused" }).await;
    let paused = named(&h, "alerting.paused");
    assert_eq!(paused[0]["reason"], "schema_waiting");
    let waiting = named(&h, "store.schema.waiting");
    assert!(!waiting.is_empty());
    assert_eq!(waiting[0]["block"], "alerting.postgres");
    assert!(waiting[0]["reason"].as_str().unwrap().starts_with("alerting.postgres"), "{}", waiting[0]);
    holder.release();
    wait_leader(&h, Duration::from_secs(15)).await;
    assert_eq!(named(&h, "alerting.resumed").len(), 1);
    // A clear value opens nothing.
    eventually("a decided run", Duration::from_secs(10), || async {
        env.query(&db, "SELECT class FROM hune_alert_runs") == "decided"
    })
    .await;
    assert_eq!(number(&env, &db, "SELECT count(*) FROM hune_alert_incidents"), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_p22_a_state_database_that_holds_a_foreign_table_stops_the_process() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_p22b");
    env.admin(&db, &format!("SET ROLE \"{}\"; CREATE TABLE public.not_hune (a int)", env.owner_user));
    let fake = fake_cpu(cell(1.0)).await;
    let h = read_only_pod(&env, &db, env.port, &fake, |root| write_alert_file(root, "cpu-x", true)).await;
    let mut exit = h.state().failure_exit_signal();
    tokio::time::timeout(Duration::from_secs(10), exit.wait_for(|asked| *asked)).await.expect("exit asked").unwrap();
    let refused = named(&h, "store.schema.refused");
    assert_eq!(refused.len(), 1);
    assert_eq!(refused[0]["block"], "alerting.postgres");
    assert_eq!(refused[0]["key"], "alerting.postgres.database");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_p24_a_schema_outside_the_window_stops_the_pod_at_the_next_check() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_p24");
    let fake = fake_cpu(cell(1.0)).await;
    let h = read_only_pod(&env, &db, env.port, &fake, |root| write_alert_file(root, "cpu-w", true)).await;
    wait_leader(&h, Duration::from_secs(15)).await;
    env.admin(&db, "UPDATE hune_schema SET version = 6, min_reader = 6");
    let mut exit = h.state().failure_exit_signal();
    tokio::time::timeout(Duration::from_secs(5), exit.wait_for(|asked| *asked)).await.expect("exit asked").unwrap();
    let refused = named(&h, "store.schema.refused");
    assert_eq!(refused[0]["block"], "alerting.postgres");
    assert!(refused[0]["reason"].as_str().unwrap().contains("left the window"), "{}", refused[0]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_p15_al_p16_a_check_that_fails_writes_not_run_once_and_opens_the_error_incident() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_p15");
    let fake = fake_cpu(cell(1.0)).await;
    let h = primary_pod(&env, &db, &fake).await;
    wait_leader(&h, Duration::from_secs(10)).await;
    // The channel `nope` is not a block of the configuration: a class C fault (22.5).
    create_alert(&h, &alert_json("cpu-c", true, "nope")).await;
    eventually("the record not_run", Duration::from_secs(10), || async {
        env.query(&db, "SELECT class FROM hune_alert_runs WHERE uid = 'cpu-c'") == "not_run"
    })
    .await;
    assert_eq!(
        env.query(&db, "SELECT code || '|' || reason FROM hune_alert_runs"),
        "bad_reference|Not run: notify names nope, which is not in hune.hcl"
    );
    // The member `run` fires at once and the `error` incident opens (25.3 rule 7).
    assert_eq!(env.query(&db, "SELECT kind FROM hune_alert_incidents WHERE open_key IS NOT NULL"), "error");
    let failed = named(&h, "alert.run.failed");
    assert_eq!(failed.len(), 1);
    assert_eq!((failed[0]["class"].as_str(), failed[0]["code"].as_str()), (Some("not_run"), Some("bad_reference")));
    // The same etag and the same code write nothing at the next ticks (26.11 rule 12).
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(number(&env, &db, "SELECT count(*) FROM hune_alert_run_log"), 1);
    assert_eq!(named(&h, "alert.run.failed").len(), 1);
    assert!(fake.queries().is_empty(), "an alert that fails a check is not scheduled");
    let metrics = get(h.ops, "/metrics").await.text();
    assert!(metrics.contains("hune_alert_alerts{state=\"not_run\"} 1\n"), "{metrics}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_p18_a_class_23_error_records_internal_error_and_keeps_the_leadership() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_p18");
    let fake = fake_cpu(cell(1.0)).await;
    let h = primary_pod(&env, &db, &fake).await;
    wait_leader(&h, Duration::from_secs(10)).await;
    crate::alerting::write::tests_hook::UNIQUE_VIOLATION.lock().unwrap().push("cpu-23".to_owned());
    create_alert(&h, &alert_json("cpu-23", true, "ops")).await;
    eventually("the second transaction of 26.12 rule 5", Duration::from_secs(10), || async {
        env.query(&db, "SELECT code FROM hune_alert_run_log WHERE uid = 'cpu-23' ORDER BY run_at LIMIT 1")
            == "internal_error"
    })
    .await;
    assert_eq!(
        env.query(&db, "SELECT class || ' ' || effect FROM hune_alert_run_log ORDER BY run_at LIMIT 1"),
        "error error"
    );
    // The member `run` got a breach result: with `fire_after` = `null`, the `error` incident opened at the time of
    // the failed run, with the member `run` only. No series of the condition joined it.
    let first = env.query(&db, "SELECT run_at FROM hune_alert_run_log WHERE uid = 'cpu-23' ORDER BY run_at LIMIT 1");
    assert_eq!(
        env.query(
            &db,
            &format!(
                "SELECT string_agg(m.series_key, ',') FROM hune_alert_incidents i JOIN hune_alert_members m \
                 ON m.incident_id = i.id WHERE i.kind = 'error' AND i.opened_at = '{first}'"
            )
        ),
        "run"
    );
    let failed = named(&h, "alert.run.failed");
    assert_eq!(failed[0]["code"], "internal_error");
    assert_eq!(failed[0]["detail"], "sqlstate 23505");
    assert!(get(h.ops, "/metrics").await.text().contains("hune_alert_state_write_failures_total 1\n"));
    // The leadership stays and the next runs are decided.
    eventually("a decided run", Duration::from_secs(10), || async {
        env.query(&db, "SELECT class FROM hune_alert_runs WHERE uid = 'cpu-23'") == "decided"
    })
    .await;
    assert_eq!(role(&h).await, "leader");
    assert!(named(&h, "alerting.leader.lost").is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_p19_a_disable_an_enable_and_a_delete_follow_25_14() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_p19");
    let value = cell(95.0);
    let fake = fake_cpu(value.clone()).await;
    let h = primary_pod(&env, &db, &fake).await;
    wait_leader(&h, Duration::from_secs(10)).await;
    let on = alert_json("cpu-d", true, "ops");
    let off = alert_json("cpu-d", false, "ops");
    let etag = create_alert(&h, &on).await;
    let open = "SELECT count(*) FROM hune_alert_incidents WHERE open_key IS NOT NULL";
    eventually("an open incident", Duration::from_secs(10), || async { number(&env, &db, open) == 1 }).await;
    // An edit keeps the incident (25.14).
    let edited = on.replace("\"title\": \"CPU cpu-d\"", "\"title\": \"CPU of D\"");
    let etag = save_alert(&h, &edited, &etag, VersionKind::Save).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(number(&env, &db, open), 1);
    // A disable closes it, removes the series rows and the run row, and cancels the row that never went out.
    let etag = save_alert(
        &h,
        &off.replace("\"title\": \"CPU cpu-d\"", "\"title\": \"CPU of D\""),
        &etag,
        VersionKind::Disable,
    )
    .await;
    eventually("the close", Duration::from_secs(10), || async { number(&env, &db, open) == 0 }).await;
    assert_eq!(env.query(&db, "SELECT leave_reason FROM hune_alert_members"), "disabled");
    assert_eq!(number(&env, &db, "SELECT count(*) FROM hune_alert_runs"), 0);
    assert_eq!(number(&env, &db, "SELECT count(*) FROM hune_alert_series"), 0);
    assert_eq!(env.query(&db, "SELECT status || ' ' || detail FROM hune_alert_outbox"), "cancelled incident_closed");
    // An enable gives an alert with no state; the next decided run opens a new incident.
    let etag = save_alert(&h, &edited, &etag, VersionKind::Enable).await;
    eventually("a second incident", Duration::from_secs(10), || async { number(&env, &db, open) == 1 }).await;
    // A delete closes it with `deleted`.
    let state = h.state();
    let store = &state.services().unwrap().store;
    store
        .delete(&DocKey::alert(Uid::parse("cpu-d").unwrap()), &etag, &FolderId::parse(FOLDER).unwrap(), &meta())
        .await
        .expect("delete");
    eventually("the second close", Duration::from_secs(10), || async { number(&env, &db, open) == 0 }).await;
    let closed = named(&h, "incident.closed");
    assert_eq!(closed.len(), 2);
    assert_eq!((closed[0]["reason"].as_str(), closed[1]["reason"].as_str()), (Some("disabled"), Some("deleted")));
    assert_eq!(number(&env, &db, "SELECT count(*) FROM hune_alert_runs"), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_p23_a_new_leader_applies_delete_to_a_run_row_whose_file_left() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_p23");
    let fake = fake_cpu(cell(95.0)).await;
    let mut h = read_only_pod(&env, &db, env.port, &fake, |root| {
        write_alert_file(root, "cpu-gone", true);
        write_alert_file(root, "cpu-stays", true);
    })
    .await;
    wait_leader(&h, Duration::from_secs(15)).await;
    eventually("two open incidents", Duration::from_secs(15), || async {
        number(&env, &db, "SELECT count(*) FROM hune_alert_incidents WHERE open_key IS NOT NULL") == 2
    })
    .await;
    assert_eq!(h.stop().await, 0);
    // The file leaves while no pod leads.
    let dir = h.dir.path().to_owned();
    let fill = move |root: &Path| {
        let src = std::fs::canonicalize(&dir).unwrap().join(FOLDER);
        std::fs::create_dir_all(root.join(FOLDER)).unwrap();
        for f in ["_folder.json", "cpu-stays.alert.json"] {
            std::fs::copy(src.join(f), root.join(FOLDER).join(f)).unwrap();
        }
    };
    let h2 = read_only_pod(&env, &db, env.port, &fake, fill).await;
    wait_leader(&h2, Duration::from_secs(15)).await;
    eventually("the row delete", Duration::from_secs(15), || async {
        number(&env, &db, "SELECT count(*) FROM hune_alert_incidents WHERE open_key IS NOT NULL") == 1
    })
    .await;
    assert_eq!(env.query(&db, "SELECT uid FROM hune_alert_incidents WHERE open_key IS NOT NULL"), "cpu-stays");
    assert_eq!(
        env.query(&db, "SELECT m.leave_reason FROM hune_alert_members m JOIN hune_alert_incidents i ON i.id = m.incident_id WHERE i.uid = 'cpu-gone'"),
        "deleted"
    );
    assert_eq!(number(&env, &db, "SELECT count(*) FROM hune_alert_runs WHERE uid = 'cpu-gone'"), 0);
    drop(h2);
}

/// An alert with eight queries `A` to `H` on the source `prod`: the Math adds them and the Threshold reads the sum.
fn eight_queries(uid: &str) -> String {
    let refs = ["A", "B", "C", "D", "E", "F", "G", "H"];
    let queries: Vec<String> = refs
        .iter()
        .map(|r| {
            format!(
                r#"{{"ref": "{r}", "source": "prod", "format": "table", "sql": ["SELECT host, value FROM cpu WHERE q = '{r}'"],
   "time_from": "now-5m", "min_interval": null, "max_data_points": 1}}"#
            )
        })
        .collect();
    let sum: Vec<String> = refs.iter().map(|r| format!("${r}")).collect();
    format!(
        r#"{{"format_version": 1, "uid": "{uid}", "title": "Eight", "enabled": true, "unit": "none", "every": "1s",
 "queries": [{}],
 "expressions": [{{"ref": "M", "kind": "math", "expression": "{}"}},
   {{"ref": "T", "kind": "threshold", "input": "M", "steps": [{{"severity": "warning", "is": "above", "values": [1000]}}]}}],
 "condition": "T", "fire_after": null, "keep_firing_for": null, "if_no_data": "error", "if_error": "error",
 "notify": [{{"after": "0m", "channels": ["ops"]}}]}}"#,
        queries.join(", "),
        sum.join(" + ")
    )
}

/// The ref of a query of `eight_queries`, from its SQL text.
fn query_ref(rec: &Rec) -> String {
    rec.sql().split("q = '").nth(1).map(|r| r[..1].to_owned()).unwrap_or_default()
}

fn uid_of(rec: &Rec) -> String {
    let comment: Value = serde_json::from_str(&rec.param("log_comment").unwrap_or_default()).unwrap_or(Value::Null);
    comment["uid"].as_str().unwrap_or_default().to_owned()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_p14_a_run_has_at_most_4_queries_in_flight_and_the_first_fault_in_ref_order_wins() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_p14");
    let arrivals: Arc<std::sync::Mutex<Vec<(String, std::time::Instant)>>> = Arc::default();
    let seen = arrivals.clone();
    let fake = Fake::start(healthy(move |rec: &Rec| -> Vec<Step> {
        let (uid, r) = (uid_of(rec), query_ref(rec));
        seen.lock().unwrap().push((format!("{uid}/{r}"), std::time::Instant::now()));
        let answer = ok(rec, "[\"host\",\"value\"]\n[\"String\",\"Float64\"]\n[\"a\",1]\n");
        match (uid.as_str(), r.as_str()) {
            // B fails after D in time, and comes first in ref order (24.5 rule 3).
            ("eight-fail", "B") => {
                let mut steps = vec![Step::Sleep(Duration::from_millis(600))];
                steps.extend(super::fake_ch::error(rec, 404, 60, "Code: 60. DB::Exception: Unknown table"));
                steps
            }
            ("eight-fail", "D") => super::fake_ch::error(rec, 404, 60, "Code: 60. DB::Exception: Unknown table"),
            ("eight-fail", _) => {
                let mut steps = vec![Step::Sleep(Duration::from_millis(300))];
                steps.extend(answer);
                steps
            }
            _ => {
                let mut steps = vec![Step::Sleep(Duration::from_millis(700))];
                steps.extend(answer);
                steps
            }
        }
    }))
    .await;
    let h = primary_pod(&env, &db, &fake).await;
    wait_leader(&h, Duration::from_secs(10)).await;
    create_alert(&h, &eight_queries("eight")).await;
    eventually("a decided run of eight queries", Duration::from_secs(15), || async {
        env.query(&db, "SELECT class FROM hune_alert_runs WHERE uid = 'eight'") == "decided"
    })
    .await;
    // The first run: A to D start together, E to H after the first answers (24.3 rule 2).
    let first: Vec<(String, std::time::Instant)> =
        arrivals.lock().unwrap().iter().filter(|(k, _)| k.starts_with("eight/")).take(8).cloned().collect();
    // The four start together, so they can reach the server in any order.
    let mut four: Vec<&str> = first.iter().take(4).map(|(k, _)| k.as_str()).collect();
    four.sort_unstable();
    assert_eq!(four, ["eight/A", "eight/B", "eight/C", "eight/D"]);
    let t0 = first.iter().map(|(_, t)| *t).min().unwrap();
    for (k, t) in &first[..4] {
        assert!(t.duration_since(t0) < Duration::from_millis(400), "{k} starts late");
    }
    for (k, t) in &first[4..] {
        assert!(t.duration_since(t0) >= Duration::from_millis(600), "{k} starts before a place is free");
    }
    create_alert(&h, &eight_queries("eight-fail")).await;
    eventually("the run of the faults", Duration::from_secs(15), || async {
        env.query(&db, "SELECT class FROM hune_alert_runs WHERE uid = 'eight-fail'") == "error"
    })
    .await;
    assert_eq!(
        env.query(
            &db,
            "SELECT code || ' ' || ref FROM hune_alert_run_log WHERE uid = 'eight-fail' ORDER BY run_at LIMIT 1"
        ),
        "query_error B"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_p13_the_run_deadline_gives_evaluation_timeout_and_the_query_deadline_gives_timeout() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_p13");
    let fake = Fake::start(healthy(move |rec: &Rec| -> Vec<Step> {
        let mut steps = vec![Step::Sleep(Duration::from_secs(if uid_of(rec) == "slow-run" { 3 } else { 10 }))];
        steps.extend(ok(rec, "[\"host\",\"value\"]\n[\"String\",\"Float64\"]\n[\"a\",1]\n"));
        steps
    }))
    .await;
    let pg = store_config(&env, &db);
    let h = start_with_fake(
        &fake,
        |_| {},
        |c| {
            primary_config(c, pg);
            // The deadline of 8.9 of the source: 1 s plus 5 s.
            c.clickhouse[0].limits.max_execution_time = Duration::from_secs(1);
            if let AlertingConfig::Enabled(a) = &mut c.alerting {
                a.max_evaluation_time = Duration::from_secs(1);
            }
        },
    )
    .await;
    wait_leader(&h, Duration::from_secs(10)).await;
    create_alert(&h, &alert_json("slow-run", true, "ops")).await;
    eventually("the run deadline", Duration::from_secs(10), || async {
        env.query(&db, "SELECT code FROM hune_alert_runs WHERE uid = 'slow-run'") == "evaluation_timeout"
    })
    .await;
    assert_eq!(env.query(&db, "SELECT coalesce(ref, 'null') FROM hune_alert_runs WHERE uid = 'slow-run'"), "null");
    eventually("the line of the dropped query", Duration::from_secs(5), || async {
        named(&h, "query.run").iter().any(|e| e["kind"] == "alert" && e["outcome"] == "cancelled" && e["status"] == 499)
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_p13_the_deadline_of_the_source_comes_first_and_gives_timeout_with_the_ref() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_p13b");
    let fake = Fake::start(healthy(move |rec: &Rec| -> Vec<Step> {
        let mut steps = vec![Step::Sleep(Duration::from_secs(20))];
        steps.extend(ok(rec, "[\"host\",\"value\"]\n[\"String\",\"Float64\"]\n[\"a\",1]\n"));
        steps
    }))
    .await;
    let pg = store_config(&env, &db);
    let h = start_with_fake(
        &fake,
        |_| {},
        |c| {
            primary_config(c, pg);
            c.clickhouse[0].limits.max_execution_time = Duration::from_secs(1);
            if let AlertingConfig::Enabled(a) = &mut c.alerting {
                a.max_evaluation_time = Duration::from_secs(30);
            }
        },
    )
    .await;
    wait_leader(&h, Duration::from_secs(10)).await;
    create_alert(&h, &alert_json("slow-source", true, "ops")).await;
    eventually("the deadline of the source", Duration::from_secs(15), || async {
        env.query(&db, "SELECT code || ' ' || coalesce(ref, 'null') FROM hune_alert_runs WHERE uid = 'slow-source'")
            == "timeout A"
    })
    .await;
    assert_eq!(env.query(&db, "SELECT reason FROM hune_alert_runs"), "Query A failed: timeout");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_p07_a_foreign_session_that_holds_the_lock_leaves_no_leader_until_it_ends() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_p07");
    let fake = fake_cpu(cell(1.0)).await;
    // The schema exists before the foreign session takes the lock. The first pod stops: it frees the lock.
    let mut h = primary_pod(&env, &db, &fake).await;
    wait_leader(&h, Duration::from_secs(10)).await;
    assert_eq!(h.stop().await, 0);
    let holder = env.hold_leader_lock(&db);
    let a = primary_pod(&env, &db, &fake).await;
    let b = primary_pod(&env, &db, &fake).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!((role(&a).await, role(&b).await), ("follower".to_owned(), "follower".to_owned()));
    for pod in [&a, &b] {
        assert!(get(pod.ops, "/metrics").await.text().contains("hune_alert_leader 0\n"));
    }
    holder.release();
    eventually("one leader after the release", Duration::from_secs(5), || async {
        [role(&a).await, role(&b).await].iter().filter(|r| *r == "leader").count() == 1
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_p10_the_watchdog_closes_the_session_of_a_stuck_scheduler() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_p10");
    let fake = fake_cpu(cell(1.0)).await;
    let h = primary_pod(&env, &db, &fake).await;
    wait_leader(&h, Duration::from_secs(10)).await;
    crate::alerting::leader::tests_hook::STALL_SCHEDULER.lock().unwrap().push(db.clone());
    // `LEADER_STUCK` of the tests is 3 s.
    eventually("the end of the leadership", Duration::from_secs(10), || async {
        named(&h, "alerting.leader.lost").iter().any(|e| e["reason"] == "stuck")
    })
    .await;
    crate::alerting::leader::tests_hook::STALL_SCHEDULER.lock().unwrap().retain(|d| d != &db);
    // The session ended on the server, so the lock was free; the pod leads again.
    eventually("a leader again", Duration::from_secs(10), || async {
        named(&h, "alerting.leader.acquired").len() >= 2 && role(&h).await == "leader"
    })
    .await;
}

/// The test double of the dispatcher of 26.13: it counts its ticks, runs one transaction of the queue with the
/// fence at each tick, and ends the leadership at the tick `fail_at`.
struct CountingDispatch {
    ticks: AtomicU64,
    fenced: AtomicU64,
    fail_at: u64,
}

impl crate::alerting::Dispatch for CountingDispatch {
    fn tick<'a>(
        &'a self,
        _shared: &'a Arc<crate::alerting::Shared>,
        queue: &'a Arc<crate::alerting::SessionQueue>,
        _sends: &'a mut crate::alerting::dispatch::Sends,
    ) -> crate::alerting::DispatchTick<'a> {
        Box::pin(async move {
            use crate::alerting::{Lost, LostReason};
            let n = self.ticks.fetch_add(1, Ordering::SeqCst) + 1;
            let mut session = queue.lock().await;
            let tx = session.begin().await.map_err(|e| Lost::of(LostReason::WriteFailed, &e))?;
            drop(tx);
            self.fenced.fetch_add(1, Ordering::SeqCst);
            if n == self.fail_at {
                return Err(Lost { reason: LostReason::WriteFailed, sqlstate: None });
            }
            Ok(())
        })
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn the_leader_calls_the_dispatcher_each_tick_through_the_queue_and_its_error_ends_the_leadership() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("dispatch");
    let fake = fake_cpu(cell(1.0)).await;
    // A pod gives the state, the stores and the catalog. Its module is off: the test runs its own leader loop.
    let h = start_with_fake(&fake, |_| {}, |_| {}).await;
    let state = h.state();
    let services = state.services().unwrap();
    let conn = connection(&env, &db, env.port);
    let dispatch = Arc::new(CountingDispatch { ticks: AtomicU64::new(0), fenced: AtomicU64::new(0), fail_at: 5 });
    let shared = Arc::new(crate::alerting::Shared {
        state: state.clone(),
        store: services.store.clone(),
        catalog: services.catalog.clone(),
        keys: keys(Some(conn.clone())),
        db: hune_store::StateCfg::Pg {
            options: crate::server::startup::state_pg_options(&conn).unwrap(),
            owner: Some(crate::server::startup::owner_options(&conn)),
            block: hune_store::postgres::alert_state::StateBlock::Alerting,
        },
        instance: crate::alerting::new_row_id(),
        clock: Arc::new(crate::alerting::SystemClock),
        timing: test_timing().alerting,
        dispatch: dispatch.clone(),
    });
    let task = tokio::spawn(crate::alerting::leader::run(shared, None));
    // `DISPATCH_TICK` of the tests is 100 ms: five ticks, each with a fenced transaction, then the error of the fifth.
    eventually("the end of the leadership by the dispatcher", Duration::from_secs(15), || async {
        named(&h, "alerting.leader.lost").iter().any(|e| e["reason"] == "write_failed")
    })
    .await;
    assert!(dispatch.ticks.load(Ordering::SeqCst) >= 5);
    assert_eq!(dispatch.fenced.load(Ordering::SeqCst), dispatch.ticks.load(Ordering::SeqCst));
    // The pod leads again after `LEADER_RETRY`, and the ticks go on.
    eventually("a second leadership", Duration::from_secs(10), || async {
        named(&h, "alerting.leader.acquired").len() >= 2 && dispatch.ticks.load(Ordering::SeqCst) > 6
    })
    .await;
    task.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_p17_a_stored_invalid_entry_is_not_scheduled_and_keeps_its_state() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_p17");
    let fake = fake_cpu(cell(95.0)).await;
    let h = primary_pod(&env, &db, &fake).await;
    wait_leader(&h, Duration::from_secs(10)).await;
    create_alert(&h, &alert_json("cpu-s", true, "ops")).await;
    let open = "SELECT count(*) FROM hune_alert_incidents WHERE open_key IS NOT NULL";
    eventually("an open incident", Duration::from_secs(10), || async { number(&env, &db, open) == 1 }).await;
    // A document that fails a class S check, written with SQL (26.11 rule 13).
    env.admin(
        &db,
        &format!("UPDATE hune_alerts SET document = '{{\"format_version\": 1}}', etag = '{}'", "b".repeat(64)),
    );
    eventually("the invalid entry", Duration::from_secs(10), || async {
        get(h.ops, "/metrics").await.text().contains("hune_alert_alerts{state=\"invalid\"} 1\n")
    })
    .await;
    let runs = number(&env, &db, "SELECT count(*) FROM hune_alert_run_log");
    let transitions = number(&env, &db, "SELECT count(*) FROM hune_alert_transitions");
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(number(&env, &db, "SELECT count(*) FROM hune_alert_run_log"), runs, "no run and no record");
    assert_eq!(number(&env, &db, "SELECT count(*) FROM hune_alert_transitions"), transitions);
    assert_eq!(number(&env, &db, open), 1, "the open incident stays");
    assert_eq!(number(&env, &db, "SELECT count(*) FROM hune_alert_series"), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_p12_the_slots_bound_the_runs_and_a_long_run_never_overlaps_the_next_one() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_p12");
    let fake = Fake::start(healthy(move |rec: &Rec| -> Vec<Step> {
        let mut steps = vec![Step::Sleep(Duration::from_millis(1_500))];
        steps.extend(ok(rec, "[\"host\",\"value\"]\n[\"String\",\"Float64\"]\n[\"a\",1]\n"));
        steps
    }))
    .await;
    let pg = store_config(&env, &db);
    let h = start_with_fake(
        &fake,
        |_| {},
        |c| {
            primary_config(c, pg);
            if let AlertingConfig::Enabled(a) = &mut c.alerting {
                a.max_concurrent_evaluations = 3;
            }
        },
    )
    .await;
    wait_leader(&h, Duration::from_secs(10)).await;
    for i in 0..10 {
        create_alert(&h, &alert_json(&format!("slot-{i}"), true, "ops")).await;
    }
    let mut highest = 0i64;
    for _ in 0..40 {
        let text = get(h.ops, "/metrics").await.text();
        let n: i64 = text
            .lines()
            .find_map(|l| l.strip_prefix("hune_alert_runs_in_flight "))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        highest = highest.max(n);
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!((1..=3).contains(&highest), "runs in flight: {highest}");
    eventually("two runs of one alert", Duration::from_secs(20), || async {
        number(&env, &db, "SELECT count(*) FROM hune_alert_run_log WHERE uid = 'slot-0'") >= 2
    })
    .await;
    // A run of 1.5 s with `every` = 1s: the next run starts at the first time of the grid after the end, never inside
    // the run before it (26.11 rules 4 and 6).
    let gaps = env.query(
        &db,
        "SELECT min(d) FROM (SELECT (extract(epoch FROM run_at - lag(run_at) OVER (PARTITION BY uid ORDER BY run_at)) * 1000)::bigint \
         AS d FROM hune_alert_run_log) g WHERE d IS NOT NULL",
    );
    let gap: i64 = gaps.parse().unwrap();
    assert!(gap >= 1_500, "a run starts {gap} ms after the start of the run before it");
}
