// SPDX-License-Identifier: MIT OR Apache-2.0
//! `serve` on the PostgreSQL backend (5.23 to 5.31, 14.12 steps 6 to 8).
//!
//! The tests of the option mapping run always. The tests with a server are ignored. Start them
//! with `tests/ci/pgwire.sh`, which runs PostgreSQL 15 and 18 in containers and sets the variables
//! that `pg_env` reads. The databases are empty and owned by the owner role: the start makes the schema (5.28).

use super::api::{JSON, doc_text, etag_of, key, post_body, put};
use super::harness::*;
use super::pg_env::{ALL_ROWS, PgEnv, Role, legacy_rows};
use crate::config::{
    Config, PostgresConfig, PostgresConnection, PostgresOwnerConfig, Secret, SslMode, StorageConfig, TlsConfig,
};
use crate::log::Logger;
use crate::server::lifecycle::{self, Running};
use crate::server::startup::{self, pg_options};
use hune_store::PgSslMode;
use serde_json::{Value, json};
use std::net::{SocketAddr, TcpListener as StdListener};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::copy_bidirectional;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

/// A configuration of `storage.postgres` for a test. The poll is fast.
fn pg_config(env: &PgEnv, database: &str, role: Role, tls: bool) -> PostgresConfig {
    let (user, password) = env.credentials(role);
    let (owner_user, owner_password) = env.credentials(Role::Owner);
    PostgresConfig {
        seed_path: None,
        poll_interval: Duration::from_millis(200),
        history_keep: Some(100),
        connection: PostgresConnection {
            host: env.host.clone(),
            port: env.port,
            database: database.to_owned(),
            user: user.to_owned(),
            password: Secret::new(password.to_owned()),
            sslmode: if tls { SslMode::VerifyFull } else { SslMode::Disable },
            tls: tls.then(|| TlsConfig {
                ca_file: env.ca_file.clone(),
                ca_pem: std::fs::read(&env.ca_file).unwrap(),
                server_name: env.server_name.clone(),
            }),
            max_connections: 4,
            connect_timeout: Duration::from_secs(2),
            statement_timeout: Duration::from_secs(10),
            schema_lock_timeout: Duration::from_secs(2),
            owner: PostgresOwnerConfig {
                host: env.host.clone(),
                port: env.port,
                user: owner_user.to_owned(),
                password: Secret::new(owner_password.to_owned()),
                statement_timeout: Duration::from_secs(10),
            },
        },
    }
}

/// The configuration of a server on PostgreSQL.
fn config_for(pg: PostgresConfig) -> Config {
    let dir = tempfile::tempdir().unwrap();
    let mut config = test_config(dir.path());
    config.storage = StorageConfig { read_only: false, store: crate::config::StoreConfig::Postgres(pg) };
    config
}

/// The configuration of a server on PostgreSQL with a known address of the ops listener, so a test can ask
/// `/readyz` while the start is not finished.
fn config_with_ops(pg: PostgresConfig) -> (Arc<Config>, SocketAddr) {
    let mut config = config_for(pg);
    let ops: SocketAddr = format!("127.0.0.1:{}", free_port()).parse().unwrap();
    config.server.ops_listen = ops;
    (Arc::new(config), ops)
}

/// Starts the server and gives the error of the start, if any.
async fn try_start(pg: PostgresConfig) -> (Result<Running, lifecycle::StartError>, Arc<Logger>) {
    let logger = Logger::memory(crate::config::LogLevel::Debug);
    let result = lifecycle::start(Arc::new(config_for(pg)), logger.clone(), test_timing(), startup::open_store).await;
    (result, logger)
}

async fn start_pg(pg: PostgresConfig) -> Harness {
    Harness::start_with(
        test_timing(),
        |_| {},
        |c| c.storage = StorageConfig { read_only: false, store: crate::config::StoreConfig::Postgres(pg) },
    )
    .await
}

fn events_of(logger: &Logger) -> Vec<Value> {
    logger.memory_lines().iter().map(|l| serde_json::from_str(l).unwrap()).collect()
}

fn count(events: &[Value], name: &str) -> usize {
    events.iter().filter(|e| e["event"] == name).count()
}

// ---- The option mapping (always run) ----

fn sample(sslmode: SslMode, tls: Option<TlsConfig>) -> PostgresConfig {
    PostgresConfig {
        seed_path: None,
        poll_interval: Duration::from_secs(4),
        history_keep: Some(42),
        connection: PostgresConnection {
            host: "pg.example.internal".to_owned(),
            port: 5433,
            database: "hune_db".to_owned(),
            user: "hune_app".to_owned(),
            password: Secret::new("s3cret".to_owned()),
            sslmode,
            tls,
            max_connections: 7,
            connect_timeout: Duration::from_secs(3),
            statement_timeout: Duration::from_secs(11),
            schema_lock_timeout: Duration::from_secs(60),
            owner: PostgresOwnerConfig {
                host: "pg.example.internal".to_owned(),
                port: 5433,
                user: "hune_owner".to_owned(),
                password: Secret::new("0wner-s3cret".to_owned()),
                statement_timeout: Duration::from_secs(120),
            },
        },
    }
}

#[test]
fn pg_options_maps_each_key_without_a_change() {
    let o = pg_options(&sample(SslMode::Disable, None), true).unwrap();
    assert_eq!(
        (o.host.as_str(), o.port, o.database.as_str(), o.user.as_str()),
        ("pg.example.internal", 5433, "hune_db", "hune_app")
    );
    assert_eq!(o.password.as_deref(), Some("s3cret"));
    assert_eq!(o.sslmode, PgSslMode::Disable);
    assert_eq!(o.max_connections, 7);
    assert_eq!(o.connect_timeout, Duration::from_secs(3));
    assert_eq!(o.statement_timeout, Duration::from_secs(11));
    assert_eq!(o.poll_interval, Duration::from_secs(4));
    assert_eq!(o.history_keep, 42);
    assert!(o.check_role);
    assert!(!pg_options(&sample(SslMode::Disable, None), false).unwrap().check_role);
    // The debug text hides the password.
    assert!(!format!("{o:?}").contains("s3cret"));
}

#[test]
fn pg_options_verify_full_carries_the_ca_bytes_and_the_name() {
    let tls = TlsConfig {
        ca_file: "/nonexistent/ca.pem".into(),
        ca_pem: b"-----BEGIN CERTIFICATE-----\n".to_vec(),
        server_name: "pg.example.internal".to_owned(),
    };
    let o = pg_options(&sample(SslMode::VerifyFull, Some(tls)), false).unwrap();
    assert_eq!(
        o.sslmode,
        PgSslMode::VerifyFull {
            ca_pem: b"-----BEGIN CERTIFICATE-----\n".to_vec(),
            server_name: "pg.example.internal".to_owned()
        }
    );
}

#[test]
fn pg_options_verify_full_needs_the_ca_file() {
    let e = pg_options(&sample(SslMode::VerifyFull, None), false).unwrap_err();
    assert!(e.starts_with("storage.postgres.ca_file:"), "{e}");
}

#[test]
fn pg_options_ignore_the_ca_file_with_tls_mode_disable() {
    let tls = TlsConfig { ca_file: "/x".into(), ca_pem: b"x".to_vec(), server_name: "n".to_owned() };
    let o = pg_options(&sample(SslMode::Disable, Some(tls)), false).unwrap();
    assert_eq!(o.sslmode, PgSslMode::Disable);
}

#[test]
fn owner_options_map_each_key_without_a_change() {
    let o = startup::owner_options(&sample(SslMode::Disable, None).connection);
    assert_eq!((o.host.as_str(), o.port, o.user.as_str()), ("pg.example.internal", 5433, "hune_owner"));
    assert_eq!(o.password.as_deref(), Some("0wner-s3cret"));
    assert_eq!(o.statement_timeout, Duration::from_secs(120));
    assert_eq!(o.lock_timeout, Duration::from_secs(60));
    // The owner block has its own host and port: the owner connection never uses the pool address.
    let mut pg = sample(SslMode::Disable, None);
    pg.connection.owner.host = "pg-direct.example.internal".to_owned();
    pg.connection.owner.port = 5432;
    let o = startup::owner_options(&pg.connection);
    assert_eq!((o.host.as_str(), o.port), ("pg-direct.example.internal", 5432));
    assert_eq!(pg_options(&pg, false).unwrap().host, "pg.example.internal");
    // The debug text hides the password.
    assert!(!format!("{o:?}").contains("0wner-s3cret"));
}

/// A task that asks for the failure exit stops the server with the stop of 14.13, and the exit code is 1. The reason
/// is in the field `signal` of `server.stopping`. A signal gives the code 0 (see the tests of the stop).
#[tokio::test]
async fn a_failure_exit_request_stops_the_server_with_1() {
    let dir = tempfile::tempdir().unwrap();
    let config = Arc::new(test_config(dir.path()));
    let logger = Logger::memory(crate::config::LogLevel::Debug);
    let (_tx, rx) = mpsc::unbounded_channel();
    let hook = |state: Arc<crate::server::state::AppState>| async move {
        let services = startup::open_store(state.clone()).await?;
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            state.request_failure_exit();
        });
        Ok(services)
    };
    let code =
        tokio::time::timeout(Duration::from_secs(20), lifecycle::run(config, logger.clone(), test_timing(), hook, rx))
            .await
            .expect("the server stops");
    assert_eq!(code, 1);
    let events = events_of(&logger);
    assert_eq!(find(&events, "server.stopping")["signal"], "store.schema.refused");
    assert_eq!(count(&events, "server.stopped"), 1);
}

// ---- A TCP forward (ignored tests) ----

/// Forwards each connection on `127.0.0.1:listen` to `127.0.0.1:target`.
async fn forward(listen: u16, target: u16) -> JoinHandle<()> {
    let listener = TcpListener::bind(("127.0.0.1", listen)).await.expect("bind the forward");
    tokio::spawn(async move {
        loop {
            let Ok((mut inbound, _)) = listener.accept().await else { return };
            tokio::spawn(async move {
                if let Ok(mut outbound) = TcpStream::connect(("127.0.0.1", target)).await {
                    drop(copy_bidirectional(&mut inbound, &mut outbound).await);
                }
            });
        }
    })
}

fn free_port() -> u16 {
    StdListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

// ---- The tests with a server (ignored) ----

#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn pg_serve_over_tls_runs_the_api_on_postgres() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("serve_api");
    let mut h = start_pg(pg_config(&env, &db, Role::App, true)).await;
    let ready = get(h.ops, "/readyz").await;
    assert_eq!(ready.status, 200, "{}", ready.text());
    let events = events_of(&h.logger);
    let listening = events.iter().find(|e| e["event"] == "server.listening").expect("server.listening");
    assert_eq!(listening["storage_backend"], "postgres");
    let loaded = events.iter().find(|e| e["event"] == "store.loaded").expect("store.loaded");
    assert_eq!(
        (loaded["backend"].as_str(), loaded["dashboards"].as_u64(), loaded["folders"].as_u64()),
        (Some("postgres"), Some(0), Some(0))
    );
    assert_eq!(count(&events, "store.sync_failed"), 0);
    // A folder, then a dashboard in it.
    let r = call(h.addr, "POST", "/api/folders", &[JSON], br#"{"id":"transit","title":"Transit desk"}"#).await;
    assert_eq!(r.status, 201, "{}", r.text());
    let body = post_body("transit", &doc_text("pgdash", "First"));
    let created = call(h.addr, "POST", "/api/dashboards", &[JSON, ("Idempotency-Key", &key())], &body).await;
    assert_eq!(created.status, 201, "{}", created.text());
    assert_eq!(created.json()["version"], 1);
    let e1 = etag_of(&created);
    // The save with the current etag gives version 2.
    let saved = put(&h, "pgdash", &e1, &doc_text("pgdash", "Second"), &key()).await;
    assert_eq!(saved.status, 200, "{}", saved.text());
    assert_eq!(saved.json()["version"], 2);
    let e2 = etag_of(&saved);
    assert_ne!(e1, e2);
    // A save with the old etag is a conflict that carries the current state.
    let stale = put(&h, "pgdash", &e1, &doc_text("pgdash", "Third"), &key()).await;
    assert_eq!((stale.status, stale.code().as_str()), (409, "conflict"));
    let err = stale.json()["error"].clone();
    assert_eq!((err["current_etag"].as_str(), err["current_version"].as_u64()), (Some(e2.as_str()), Some(2)));
    // The history lists both versions, newest first.
    let hist = get(h.addr, "/api/dashboards/pgdash/history").await.json();
    let versions: Vec<u64> = hist["items"].as_array().unwrap().iter().map(|i| i["version"].as_u64().unwrap()).collect();
    assert_eq!(versions, [2, 1]);
    assert_eq!(hist["items"][0]["kind"], "save");
    assert_eq!(hist["items"][1]["kind"], "create");
    let v1 = get(h.addr, "/api/dashboards/pgdash/history/1").await;
    assert_eq!(v1.json()["document"]["title"], "First");
    // The delete writes a tombstone. The dashboard is gone from the list.
    let del = call(
        h.addr,
        "DELETE",
        "/api/dashboards/pgdash",
        &[("If-Match", &format!("\"{e2}\"")), ("Idempotency-Key", &key())],
        b"",
    )
    .await;
    assert_eq!(del.status, 200, "{}", del.text());
    assert_eq!(get(h.addr, "/api/dashboards/pgdash").await.status, 404);
    assert_eq!(get(h.addr, "/api/dashboards").await.json()["items"], json!([]));
    let metrics = get(h.ops, "/metrics").await.text();
    assert!(metrics.contains("hune_store_up 1\n"), "{metrics}");
    assert!(metrics.contains("backend=\"postgres\""), "{metrics}");
    assert!(metrics.contains("hune_store_conflicts_total 1\n"), "{metrics}");
    let lines = h.logger.memory_lines().join("\n");
    assert!(!lines.contains("apppw"), "the log holds no password");
    assert_eq!(h.stop().await, 0);
}

/// The lines of the schema work in the log, in order: the names of the events `store.schema.*`.
fn schema_events(logger: &Logger) -> Vec<String> {
    events_of(logger)
        .iter()
        .filter_map(|e| e["event"].as_str().filter(|n| n.starts_with("store.schema.")).map(str::to_owned))
        .collect()
}

fn find<'a>(events: &'a [Value], name: &str) -> &'a Value {
    events.iter().find(|e| e["event"] == name).unwrap_or_else(|| panic!("no {name} in {events:?}"))
}

/// `serve` on an empty database that the owner role owns makes the schema before `/readyz` answers 200. The log
/// has `store.schema.plan` and then `store.schema.created`.
#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn pg_serve_on_an_empty_database_makes_the_schema() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("serve_empty");
    let mut h = start_pg(pg_config(&env, &db, Role::App, false)).await;
    assert_eq!(get(h.ops, "/readyz").await.status, 200);
    let events = events_of(&h.logger);
    assert_eq!(schema_events(&h.logger), ["store.schema.plan", "store.schema.created"], "{events:?}");
    let plan = find(&events, "store.schema.plan");
    assert_eq!(plan["level"], "info");
    assert_eq!(
        (plan["from"].as_i64(), plan["to"].as_i64(), plan["min_reader"].as_i64(), plan["steps"].as_str()),
        (Some(0), Some(5), Some(3), Some(""))
    );
    assert!(plan["wal_lsn"].as_str().is_some_and(|l| l.contains('/')), "{plan}");
    let created = find(&events, "store.schema.created");
    assert_eq!(created["level"], "info");
    assert_eq!(
        (created["from"].as_i64(), created["to"].as_i64(), created["min_reader"].as_i64()),
        (Some(0), Some(5), Some(3))
    );
    assert!(created["duration_ms"].is_u64(), "{created}");
    let names: Vec<&str> = events.iter().map(|e| e["event"].as_str().unwrap()).collect();
    let at = |n: &str| names.iter().position(|x| *x == n).unwrap();
    assert!(at("store.schema.plan") < at("store.schema.created") && at("store.schema.created") < at("store.loaded"));
    assert!(at("store.loaded") < at("server.ready"));
    assert_eq!(env.query(&db, "SELECT version || ',' || min_reader FROM public.hune_schema"), "5,3");
    assert_eq!(h.stop().await, 0);
}

/// `serve` two times on one database: the second start changes nothing and writes `store.schema.current`.
#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn pg_serve_twice_gives_current_the_second_time() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("serve_twice");
    let mut first = start_pg(pg_config(&env, &db, Role::App, false)).await;
    assert_eq!(schema_events(&first.logger), ["store.schema.plan", "store.schema.created"]);
    assert_eq!(first.stop().await, 0);
    let mut second = start_pg(pg_config(&env, &db, Role::App, false)).await;
    assert_eq!(schema_events(&second.logger), ["store.schema.plan", "store.schema.current"]);
    let events = events_of(&second.logger);
    let current = find(&events, "store.schema.current");
    assert_eq!(
        (current["from"].as_i64(), current["to"].as_i64(), current["min_reader"].as_i64(), current["binary"].as_i64()),
        (Some(5), Some(5), Some(3), Some(5))
    );
    assert!(current["duration_ms"].is_u64());
    let plan = find(&events, "store.schema.plan");
    assert_eq!((plan["from"].as_i64(), plan["steps"].as_str()), (Some(5), Some("")));
    assert_eq!(second.stop().await, 0);
}

/// `serve` on a store of schema 2 that the released SQL made, with rows: the start applies the steps 3, 4 and 5, the
/// rows stay byte-identical and the API serves the old dashboard.
#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn pg_serve_upgrades_a_store_of_schema_2_and_serves_its_dashboards() {
    let env = PgEnv::from_env();
    let (rows, etag) = legacy_rows();
    let db = env.legacy_database("serve_old", 2, &rows);
    let before = env.query(&db, ALL_ROWS);
    assert!(before.contains("Transit desk") && before.contains(&etag), "{before}");
    assert_eq!(env.query(&db, "SELECT version FROM public.hune_schema"), "2");
    let mut h = start_pg(pg_config(&env, &db, Role::App, false)).await;
    assert_eq!(
        schema_events(&h.logger),
        ["store.schema.plan", "store.schema.migrated", "store.schema.migrated", "store.schema.migrated"],
        "{:?}",
        events_of(&h.logger)
    );
    let events = events_of(&h.logger);
    let plan = find(&events, "store.schema.plan");
    assert_eq!((plan["from"].as_i64(), plan["to"].as_i64(), plan["steps"].as_str()), (Some(2), Some(5), Some("3,4,5")));
    let migrated = find(&events, "store.schema.migrated");
    assert_eq!(
        (migrated["from"].as_i64(), migrated["to"].as_i64(), migrated["step"].as_i64()),
        (Some(2), Some(3), Some(3))
    );
    assert!(migrated["duration_ms"].is_u64());
    assert_eq!(env.query(&db, "SELECT version || ',' || min_reader FROM public.hune_schema"), "5,3");
    assert_eq!(env.query(&db, ALL_ROWS), before, "the rows are byte-identical after the upgrade");
    // The API serves the old dashboard with its stored etag.
    let got = get(h.addr, "/api/dashboards/nodes").await;
    assert_eq!(got.status, 200, "{}", got.text());
    assert_eq!(etag_of(&got), etag);
    assert_eq!(get(h.addr, "/api/dashboards").await.json()["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(h.stop().await, 0);
}

/// A lock that a foreign session holds (the key of the schema lock) stops the start from going on. The ops listener
/// answers 503 and `store.schema.waiting` has the SQLSTATE 55P03 one time. The wait writes no plan. The process does not
/// stop. After the release the log has one plan, the start ends and `/readyz` answers 200.
#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn pg_serve_waits_while_a_foreign_session_holds_the_schema_lock() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("serve_lock");
    let mut pg = pg_config(&env, &db, Role::App, false);
    pg.connection.schema_lock_timeout = Duration::from_secs(1);
    pg.connection.connect_timeout = Duration::from_millis(300);
    let holder = env.hold_schema_lock(&db);
    let logger = Logger::memory(crate::config::LogLevel::Debug);
    let (config, ops) = config_with_ops(pg);
    let task: JoinHandle<Result<Running, lifecycle::StartError>> =
        tokio::spawn(lifecycle::start(config, logger.clone(), test_timing(), startup::open_store));
    tokio::time::sleep(Duration::from_millis(4500)).await;
    assert!(!task.is_finished(), "the start waits and does not stop");
    let ready = get(ops, "/readyz").await;
    assert_eq!(ready.status, 503, "{}", ready.text());
    let events = events_of(&logger);
    assert_eq!(count(&events, "store.schema.waiting"), 1, "one line for one cause: {events:?}");
    let waiting = find(&events, "store.schema.waiting");
    assert_eq!((waiting["level"].as_str(), waiting["sqlstate"].as_str()), (Some("warn"), Some("55P03")));
    let reason = waiting["reason"].as_str().unwrap();
    assert!(reason.contains("storage.postgres.schema_lock_timeout") && reason.contains("55P03"), "{reason}");
    assert!(!reason.contains("DETAIL"), "{reason}");
    assert_eq!(count(&events, "store.schema.plan"), 0, "a wait for the lock writes no plan: {events:?}");
    assert_eq!(count(&events, "store.schema.created"), 0);
    assert_eq!((count(&events, "server.start_failed"), count(&events, "server.ready")), (0, 0));
    holder.release();
    let running = tokio::time::timeout(Duration::from_secs(20), task).await.expect("the start ends").unwrap().unwrap();
    assert_eq!(get(running.ops_addr, "/readyz").await.status, 200);
    let events = events_of(&logger);
    assert_eq!(count(&events, "store.schema.waiting"), 1);
    assert_eq!(count(&events, "store.schema.plan"), 1, "the plan comes one time, after the lock is free");
    assert_eq!(count(&events, "store.schema.created"), 1);
    assert_eq!(schema_events(&logger), ["store.schema.waiting", "store.schema.plan", "store.schema.created"]);
    let (_tx, mut rx) = mpsc::unbounded_channel();
    assert_eq!(running.stop("SIGTERM", &mut rx).await, 0);
}

/// An owner connection that does not answer is a temporary error: `store.schema.waiting` one time, no stop, and the
/// start ends when the connection works.
#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn pg_serve_waits_for_the_owner_connection() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("serve_owner_wait");
    let port = free_port();
    let mut pg = pg_config(&env, &db, Role::App, false);
    pg.connection.owner.port = port;
    pg.connection.connect_timeout = Duration::from_millis(300);
    let logger = Logger::memory(crate::config::LogLevel::Debug);
    let (config, ops) = config_with_ops(pg);
    let task: JoinHandle<Result<Running, lifecycle::StartError>> =
        tokio::spawn(lifecycle::start(config, logger.clone(), test_timing(), startup::open_store));
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(!task.is_finished(), "the start waits and does not stop");
    assert_eq!(get(ops, "/readyz").await.status, 503);
    let events = events_of(&logger);
    assert_eq!(count(&events, "store.schema.waiting"), 1, "{events:?}");
    let waiting = find(&events, "store.schema.waiting");
    assert!(waiting["sqlstate"].is_null(), "{waiting}");
    assert!(waiting["reason"].as_str().unwrap().starts_with("storage.postgres.owner: cannot connect to 127.0.0.1:"));
    assert!(!waiting["reason"].as_str().unwrap().contains("ownerpw"));
    assert_eq!((count(&events, "store.schema.refused"), count(&events, "server.start_failed")), (0, 0));
    let relay = forward(port, env.port).await;
    let running = tokio::time::timeout(Duration::from_secs(15), task).await.expect("the start ends").unwrap().unwrap();
    assert_eq!(get(running.ops_addr, "/readyz").await.status, 200);
    assert_eq!(count(&events_of(&logger), "store.schema.waiting"), 1);
    let (_tx, mut rx) = mpsc::unbounded_channel();
    assert_eq!(running.stop("SIGTERM", &mut rx).await, 0);
    relay.abort();
}

/// A refusal stops the start at once: `store.schema.refused` with the key, then `server.start_failed`, and no retry.
/// A refused run writes no plan.
#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn pg_serve_stops_at_once_on_a_foreign_table_in_public() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("serve_foreign");
    env.admin(&db, "CREATE TABLE public.not_hune (id integer)");
    let (result, logger) = try_start(pg_config(&env, &db, Role::App, false)).await;
    let e = result.err().expect("the start is refused");
    assert_eq!(e.step, "store.open");
    assert!(e.error.starts_with("storage.postgres.database"), "{}", e.error);
    assert!(e.error.contains("not_hune"), "{}", e.error);
    let events = events_of(&logger);
    let refused = find(&events, "store.schema.refused");
    assert_eq!(refused["level"], "error");
    assert_eq!(refused["key"], "storage.postgres.database");
    assert_eq!(refused["reason"], e.error.as_str());
    let failed = find(&events, "server.start_failed");
    assert_eq!((failed["step"].as_str(), failed["error"].as_str()), (Some("store.open"), Some(e.error.as_str())));
    assert_eq!(schema_events(&logger), ["store.schema.refused"], "one try, no plan, no waiting, no retry");
    assert_eq!(count(&events, "store.sync_failed"), 0);
    assert_eq!(env.query(&db, "SELECT count(*) FROM pg_tables WHERE tablename LIKE 'hune_%'"), "0", "nothing is made");
}

/// The owner role that is a member of the application role is a refusal that names `storage.postgres.owner.user`.
#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn pg_serve_stops_at_once_when_the_owner_is_a_member_of_the_application_role() {
    let env = PgEnv::from_env().with_roles("member");
    let db = env.fresh_database("serve_member");
    env.admin("postgres", &format!("GRANT \"{}\" TO \"{}\"", env.app_user, env.owner_user));
    let (result, logger) = try_start(pg_config(&env, &db, Role::App, false)).await;
    let e = result.err().expect("the start is refused");
    assert!(e.error.starts_with("storage.postgres.owner.user"), "{}", e.error);
    let events = events_of(&logger);
    assert_eq!(find(&events, "store.schema.refused")["key"], "storage.postgres.owner.user");
    assert_eq!(find(&events, "server.start_failed")["step"], "store.open");
    assert_eq!(count(&events, "store.schema.waiting"), 0);
    assert_eq!(env.query(&db, "SELECT count(*) FROM pg_tables WHERE tablename LIKE 'hune_%'"), "0");
}

#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn pg_serve_stops_at_once_on_a_permanent_error() {
    let env = PgEnv::from_env();
    let empty = env.fresh_database("serve_perm");
    // A wrong password of the application role: the schema work passes, the open fails with the class 28.
    let mut wrong = pg_config(&env, &empty, Role::App, false);
    wrong.connection.password = Secret::new("not-the-password".to_owned());
    let (result, logger) = try_start(wrong).await;
    let e = result.err().expect("wrong password");
    assert!(e.error.starts_with("storage.postgres: cannot connect to "), "{}", e.error);
    assert!(!e.error.contains("not-the-password"));
    let events = events_of(&logger);
    assert_eq!(count(&events, "store.sync_failed"), 0);
    assert_eq!(schema_events(&logger), ["store.schema.plan", "store.schema.created"]);
    // A wrong password of the owner role: SQLSTATE class 28 is a refusal that names the owner user.
    let mut wrong_owner = pg_config(&env, &empty, Role::App, false);
    wrong_owner.connection.owner.password = Secret::new("not-the-owner-password".to_owned());
    let (result, logger) = try_start(wrong_owner).await;
    let e = result.err().expect("wrong owner password");
    assert!(e.error.starts_with("storage.postgres.owner.user: the server refused the owner role"), "{}", e.error);
    assert!(!e.error.contains("not-the-owner-password"));
    let events = events_of(&logger);
    assert_eq!(find(&events, "store.schema.refused")["key"], "storage.postgres.owner.user");
    assert_eq!(count(&events, "store.schema.waiting"), 0);
    // No such database (SQLSTATE 3D000) and an owner role that is not a superuser: the owner role cannot make it.
    let (result, logger) = try_start(pg_config(&env, "vgw_no_such_database", Role::App, false)).await;
    let e = result.err().expect("no database").error;
    assert!(e.starts_with("storage.postgres.owner.user") && e.contains("does not exist"), "{e}");
    assert!(e.contains("superuser owner role"), "{e}");
    assert_eq!(find(&events_of(&logger), "store.schema.refused")["key"], "storage.postgres.owner.user");
    // A CA that did not sign the certificate.
    let mut bad_ca = pg_config(&env, &empty, Role::App, true);
    let wrong_ca = std::env::var("HUNE_PGW_WRONG_CA_FILE").expect("HUNE_PGW_WRONG_CA_FILE");
    bad_ca.connection.tls.as_mut().unwrap().ca_pem = std::fs::read(wrong_ca).unwrap();
    let (result, logger) = try_start(bad_ca).await;
    result.err().expect("the certificate check fails");
    let events = events_of(&logger);
    assert_eq!(count(&events, "store.schema.waiting") + count(&events, "store.sync_failed"), 0);
    assert_eq!(find(&events, "store.schema.refused")["key"], "storage.postgres.ca_file");
    // A schema that left the window of the binary: K is above M.
    env.admin(&empty, "UPDATE public.hune_schema SET version = 6, min_reader = 6");
    let (result, logger) = try_start(pg_config(&env, &empty, Role::App, false)).await;
    let e = result.err().expect("outside the window");
    assert!(e.error.starts_with("storage.postgres.database"), "{}", e.error);
    assert!(e.error.contains("min_reader is 6") && e.error.contains("schema number 5"), "{}", e.error);
    assert_eq!(find(&events_of(&logger), "store.schema.refused")["key"], "storage.postgres.database");
}

/// One role for both (5.25, item 2): the owner role is the application role. The schema work passes, `serve` starts
/// and is ready, and the store works. No contradiction names the two users.
#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn pg_serve_starts_with_the_owner_role_as_the_application_role() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("serve_owner");
    let mut h = start_pg(pg_config(&env, &db, Role::Owner, false)).await;
    assert_eq!(get(h.ops, "/readyz").await.status, 200);
    let events = events_of(&h.logger);
    assert_eq!(count(&events, "store.schema.refused"), 0);
    assert_eq!(count(&events, "store.sync_failed"), 0);
    assert_eq!(schema_events(&h.logger), ["store.schema.plan", "store.schema.created"], "{events:?}");
    assert_eq!(h.stop().await, 0);
}

/// Drops the seventeen tables of schema 5 (26.4 rule 1).
const DROP_ALL_TABLES: &str = "DROP TABLE public.hune_alert_outbox, public.hune_alert_incident_channels, public.hune_alert_members, \
     public.hune_alert_transitions, public.hune_alert_incidents, public.hune_alert_series, public.hune_alert_values, \
     public.hune_alert_run_log, public.hune_alert_runs, public.hune_alert_silences, public.hune_alert_versions, \
     public.hune_alerts, public.hune_alert_channel_targets, public.hune_versions, public.hune_dashboards, public.hune_folders, \
     public.hune_schema";

/// Starts `run` (the loop of `serve` with the exit code) on PostgreSQL. It gives the task, the logger, the addresses
/// and the sender of the signals.
async fn run_pg(pg: PostgresConfig) -> (JoinHandle<u8>, Arc<Logger>, SocketAddr, mpsc::UnboundedSender<&'static str>) {
    let logger = Logger::memory(crate::config::LogLevel::Debug);
    let (config, ops) = config_with_ops(pg);
    let (tx, rx) = mpsc::unbounded_channel();
    let task = tokio::spawn(lifecycle::run(config, logger.clone(), test_timing(), startup::open_store, rx));
    for _ in 0..200 {
        if matches!(try_get(ops, "/readyz").await, Some(r) if r.status == 200) {
            return (task, logger, ops, tx);
        }
        assert!(!task.is_finished(), "the server stopped before it was ready: {:?}", logger.memory_lines());
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the server is not ready");
}

/// Asks the ops listener. It gives `None` while nothing listens on the address.
async fn try_get(addr: SocketAddr, path: &str) -> Option<Resp> {
    TcpStream::connect(addr).await.ok()?;
    tokio::time::timeout(Duration::from_secs(2), get(addr, path)).await.ok()
}

async fn wait_for_end(task: JoinHandle<u8>) -> u8 {
    tokio::time::timeout(Duration::from_secs(15), task).await.expect("the process ends").unwrap()
}

/// The schema of a running server moves to N = 6 and K = 3 (a newer binary made an expand-only step 6): the window
/// holds, so the server keeps serving, and it writes no `store.schema.refused`. Then K moves to 6: the next poll
/// writes `store.schema.refused` and the exit code is 1 after the stop.
#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn pg_a_running_server_follows_the_window_of_its_schema() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("serve_window");
    let (task, logger, ops, _tx) = run_pg(pg_config(&env, &db, Role::App, false)).await;
    // The expand-only step 6 of a newer binary: a new table, then N = 6 and K = 3.
    env.admin(
        &db,
        "CREATE TABLE public.hune_x (id integer); UPDATE public.hune_schema SET version = 6, min_reader = 3",
    );
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert_eq!(get(ops, "/readyz").await.status, 200, "the old server keeps serving inside the window");
    assert!(!task.is_finished());
    assert_eq!(count(&events_of(&logger), "store.schema.refused"), 0);
    // The server still writes through the API.
    let state_ok = get(ops, "/readyz").await.json();
    assert_eq!(state_ok["store"]["state"], "up", "{state_ok}");
    // K moves above the number of the binary: the schema leaves the window.
    env.admin(&db, "UPDATE public.hune_schema SET min_reader = 6");
    assert_eq!(wait_for_end(task).await, 1);
    let events = events_of(&logger);
    let refused = find(&events, "store.schema.refused");
    assert_eq!(
        (refused["level"].as_str(), refused["key"].as_str()),
        (Some("error"), Some("storage.postgres.database"))
    );
    let reason = refused["reason"].as_str().unwrap();
    assert!(reason.contains("min_reader 6") && reason.contains("left the window"), "{reason}");
    assert_eq!(count(&events, "store.schema.refused"), 1, "one line");
    let names: Vec<&str> = events.iter().map(|e| e["event"].as_str().unwrap()).collect();
    let at = |n: &str| names.iter().position(|x| *x == n).unwrap();
    assert!(at("store.schema.refused") < at("server.stopping") && at("server.stopping") < at("server.stopped"));
    assert_eq!(find(&events, "server.stopping")["signal"], "store.schema.refused");
}

/// A foreign session holds `ACCESS EXCLUSIVE` on `hune_schema` for 3 times the statement timeout of the application
/// role. Each schema check of the poll runs into the statement timeout (SQLSTATE 57014): the check is a failed poll, not a
/// refusal. The process does not stop, `/readyz` answers 200, `store.schema.refused` is not written, and after the
/// release the poll sees the changes of the database again.
#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn pg_a_running_server_survives_a_lock_on_the_version_table_longer_than_its_statement_timeout() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("serve_vlock");
    let mut pg = pg_config(&env, &db, Role::App, false);
    pg.connection.statement_timeout = Duration::from_secs(1);
    let (task, logger, ops, tx) = run_pg(pg).await;
    let holder = env.hold_schema_table_exclusive(&db);
    // 3 times the statement timeout: at least two checks of the poll run into it.
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(!task.is_finished(), "the process does not stop: {:?}", logger.memory_lines());
    assert_eq!(get(ops, "/readyz").await.status, 200, "the server stays ready");
    assert_eq!(count(&events_of(&logger), "store.schema.refused"), 0, "a lock wait is not a refusal");
    holder.release();
    // The poll works again: it sees a dashboard that the administrator writes now.
    let (rows, _) = legacy_rows();
    env.admin(&db, &rows);
    let mut seen = false;
    for _ in 0..100 {
        let metrics = get(ops, "/metrics").await.text();
        if metrics.contains("hune_documents{state=\"valid\"} 1\n") {
            seen = true;
            break;
        }
        assert!(!task.is_finished(), "the process stopped: {:?}", logger.memory_lines());
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(seen, "the poll sees the new dashboard after the release");
    assert_eq!(count(&events_of(&logger), "store.schema.refused"), 0);
    tx.send("SIGTERM").unwrap();
    assert_eq!(wait_for_end(task).await, 0);
}

/// The table `hune_schema` is dropped under a running server: the next poll writes `store.schema.refused`, the server
/// stops and the exit code is 1. It never makes the schema again (S5).
#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn pg_a_running_server_exits_with_1_when_the_schema_is_dropped() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("serve_dropped");
    let (task, logger, _ops, _tx) = run_pg(pg_config(&env, &db, Role::App, false)).await;
    env.admin(&db, DROP_ALL_TABLES);
    assert_eq!(wait_for_end(task).await, 1);
    let events = events_of(&logger);
    let refused = find(&events, "store.schema.refused");
    assert_eq!(refused["key"], "storage.postgres.database");
    assert!(refused["reason"].as_str().unwrap().contains("hune_schema"), "{refused}");
    assert_eq!(count(&events, "store.schema.created"), 1, "only the first start made the schema");
    assert_eq!(env.query(&db, "SELECT count(*) FROM pg_tables WHERE tablename LIKE 'hune_%'"), "0", "no repair");
}

/// A signal still stops a running server with 0 (the failure exit is only for a refusal).
#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn pg_a_signal_stops_a_running_server_with_0() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("serve_signal");
    let (task, _logger, _ops, tx) = run_pg(pg_config(&env, &db, Role::App, false)).await;
    tx.send("SIGTERM").unwrap();
    assert_eq!(wait_for_end(task).await, 0);
}

#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn pg_serve_waits_for_postgres_and_logs_one_sync_failed() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("serve_wait");
    // Nothing listens on the port that the configuration names.
    let port = free_port();
    let mut pg = pg_config(&env, &db, Role::App, false);
    pg.connection.port = port;
    pg.connection.connect_timeout = Duration::from_millis(300);
    let logger = Logger::memory(crate::config::LogLevel::Debug);
    let config = Arc::new(config_for(pg));
    let task: JoinHandle<Result<Running, lifecycle::StartError>> =
        tokio::spawn(lifecycle::start(config, logger.clone(), test_timing(), startup::open_store));
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(!task.is_finished(), "the start waits and does not stop");
    let events = events_of(&logger);
    assert_eq!(count(&events, "store.sync_failed"), 1, "one line for one change of state: {events:?}");
    let failed = events.iter().find(|e| e["event"] == "store.sync_failed").unwrap();
    assert_eq!(failed["backend"], "postgres");
    assert_eq!(count(&events, "server.start_failed"), 0);
    assert_eq!(count(&events, "server.ready"), 0);
    // PostgreSQL comes back: the start goes on to `/readyz` 200.
    let relay = forward(port, env.port).await;
    let running = tokio::time::timeout(Duration::from_secs(15), task).await.expect("the start ends").unwrap().unwrap();
    let ready = get(running.ops_addr, "/readyz").await;
    assert_eq!(ready.status, 200, "{}", ready.text());
    let events = events_of(&logger);
    assert_eq!(count(&events, "store.sync_failed"), 1);
    assert_eq!(count(&events, "store.sync_recovered"), 1);
    assert_eq!(count(&events, "server.ready"), 1);
    let (_tx, mut rx) = mpsc::unbounded_channel();
    assert_eq!(running.stop("SIGTERM", &mut rx).await, 0);
    relay.abort();
}

#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn pg_two_instances_share_the_store_through_the_poll() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("serve_two");
    let mut a = start_pg(pg_config(&env, &db, Role::App, false)).await;
    let mut b = start_pg(pg_config(&env, &db, Role::App, false)).await;
    let r = call(a.addr, "POST", "/api/folders", &[JSON], br#"{"id":"shared","title":"Shared"}"#).await;
    assert_eq!(r.status, 201, "{}", r.text());
    let body = post_body("shared", &doc_text("seen-by-b", "Seen"));
    let r = call(a.addr, "POST", "/api/dashboards", &[JSON, ("Idempotency-Key", &key())], &body).await;
    assert_eq!(r.status, 201, "{}", r.text());
    // Instance B has no `dashboard.changed` for it: it learns the change by the poll (5.30).
    let mut seen = false;
    for _ in 0..100 {
        if get(b.addr, "/api/dashboards/seen-by-b").await.status == 200 {
            seen = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(seen, "B sees the dashboard of A after the poll");
    assert_eq!(count(&events_of(&b.logger), "dashboard.changed"), 0);
    // B saves with the etag that A made: the store accepts it, and A sees the new etag later.
    let etag = etag_of(&get(b.addr, "/api/dashboards/seen-by-b").await);
    let saved = put(&b, "seen-by-b", &etag, &doc_text("seen-by-b", "Seen twice"), &key()).await;
    assert_eq!(saved.status, 200, "{}", saved.text());
    let mut synced = false;
    for _ in 0..100 {
        let got = get(a.addr, "/api/dashboards/seen-by-b").await;
        if got.status == 200 && got.json()["version"] == 2 {
            synced = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(synced, "A sees the version of B after the poll");
    assert_eq!(a.stop().await, 0);
    assert_eq!(b.stop().await, 0);
}

/// One restore of the API validates its version one time on PostgreSQL too (6.18). The handler
/// validates the version, and the transaction of the store validates nothing. Before the fix: 2 validations.
#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn pg_serve_a_restore_validates_its_version_one_time() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("serve_restore_once");
    let mut h = start_pg(pg_config(&env, &db, Role::App, false)).await;
    let r = call(h.addr, "POST", "/api/folders", &[JSON], br#"{"id":"transit","title":"Transit desk"}"#).await;
    assert_eq!(r.status, 201, "{}", r.text());
    let body = post_body("transit", &doc_text("pgrestore", "First"));
    let created = call(h.addr, "POST", "/api/dashboards", &[JSON, ("Idempotency-Key", &key())], &body).await;
    assert_eq!(created.status, 201, "{}", created.text());
    let e1 = etag_of(&created);
    let saved = put(&h, "pgrestore", &e1, &doc_text("pgrestore", "Second"), &key()).await;
    assert_eq!(saved.status, 200, "{}", saved.text());
    let e2 = format!("\"{}\"", etag_of(&saved));
    let counts = |h: &Harness| {
        let state = h.state();
        let store = state.services().expect("the store is open").store.restore_checks();
        (state.validations_run.load(std::sync::atomic::Ordering::SeqCst), store)
    };
    for (if_match, status) in [(super::api::ZERO_ETAG, 409), (e2.as_str(), 200)] {
        let before = counts(&h);
        let r = call(
            h.addr,
            "POST",
            "/api/dashboards/pgrestore/restore",
            &[JSON, ("If-Match", if_match), ("Idempotency-Key", &key())],
            br#"{"version":1}"#,
        )
        .await;
        assert_eq!(r.status, status, "{}", r.text());
        let after = counts(&h);
        assert_eq!((after.0 - before.0, after.1 - before.1), (1, 0), "validations of the handler and of the store");
    }
    assert_eq!(etag_of(&get(h.addr, "/api/dashboards/pgrestore").await), e1);
    assert_eq!(h.stop().await, 0);
}

// ---- The seed of `storage.postgres.seed_path` (5.45) ----

/// A seed directory: the folders `ops` and `spare`, the dashboards `seed-one` (in `ops`) and `seed-root`, and the
/// alert `seed-alert` (in `ops`).
fn seed_directory() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("ops")).unwrap();
    std::fs::create_dir_all(root.join("spare")).unwrap();
    std::fs::write(root.join("ops/_folder.json"), hune_core::document::folder_file_bytes("Seed ops")).unwrap();
    std::fs::write(root.join("spare/_folder.json"), hune_core::document::folder_file_bytes("Spare")).unwrap();
    std::fs::write(root.join("ops/seed-one.json"), doc_text("seed-one", "Seed one")).unwrap();
    std::fs::write(root.join("seed-root.json"), doc_text("seed-root", "Seed root")).unwrap();
    std::fs::write(root.join("ops/seed-alert.alert.json"), super::alerting_pg::alert_json("seed-alert", true, "ops"))
        .unwrap();
    dir
}

/// A server on the database with the seed directory and the alert module on the state of the store.
async fn start_seeded(env: &PgEnv, db: &str, seed: &std::path::Path) -> Harness {
    let mut pg = pg_config(env, db, Role::App, false);
    pg.seed_path = Some(seed.to_owned());
    Harness::start_with(
        test_timing(),
        |_| {},
        |c| {
            c.storage = StorageConfig { read_only: false, store: crate::config::StoreConfig::Postgres(pg) };
            c.alerting = crate::config::AlertingConfig::Enabled(super::alerting_pg::keys(None));
        },
    )
    .await
}

fn seed_done(h: &Harness) -> Value {
    let events = events_of(&h.logger);
    assert_eq!(count(&events, "store.seed.done"), 1, "{events:?}");
    find(&events, "store.seed.done").clone()
}

/// The seed makes what the store never held, before the first load, with the author `seed`. A second start counts the
/// documents as unchanged. A change and a delete of a person stay: the seed never touches them.
#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn pg_serve_with_a_seed_makes_the_documents_once_and_never_touches_a_change_or_a_delete() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("seed_once");
    let seed = seed_directory();
    let seed_path = std::fs::canonicalize(seed.path()).unwrap();
    let mut h = start_seeded(&env, &db, &seed_path).await;
    let done = seed_done(&h);
    assert_eq!(
        (
            done["folders_created"].as_u64(),
            done["created"].as_u64(),
            done["unchanged"].as_u64(),
            done["kept"].as_u64(),
            done["deleted"].as_u64()
        ),
        (Some(1), Some(3), Some(0), Some(0), Some(0)),
        "{done}"
    );
    // The line comes after the schema work and before the first load.
    let names = h.events();
    let at = |n: &str| names.iter().position(|x| x == n).unwrap();
    assert!(at("store.schema.created") < at("store.seed.done") && at("store.seed.done") < at("store.loaded"));
    let list = get(h.addr, "/api/dashboards").await.json();
    let mut uids: Vec<&str> = list["items"].as_array().unwrap().iter().map(|i| i["uid"].as_str().unwrap()).collect();
    uids.sort_unstable();
    assert_eq!(uids, ["seed-one", "seed-root"]);
    let history = get(h.addr, "/api/dashboards/seed-one/history").await.json();
    assert_eq!(history["items"][0]["saved_by"], "seed", "{history}");
    assert_eq!(history["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(get(h.addr, "/api/alerts/seed-alert").await.status, 200);
    assert_eq!(env.query(&db, "SELECT count(*) FROM hune_alert_versions WHERE saved_by = 'seed'"), "1");
    // A person saves another content of `seed-one` and deletes `seed-root`.
    let one = get(h.addr, "/api/dashboards/seed-one").await;
    let saved = put(&h, "seed-one", &etag_of(&one), &doc_text("seed-one", "Changed by a person"), &key()).await;
    assert_eq!(saved.status, 200, "{}", saved.text());
    let root_etag = etag_of(&get(h.addr, "/api/dashboards/seed-root").await);
    let r = call(
        h.addr,
        "DELETE",
        "/api/dashboards/seed-root",
        &[("If-Match", &format!("\"{root_etag}\"")), ("Idempotency-Key", &key())],
        b"",
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(h.stop().await, 0);
    let mut again = start_seeded(&env, &db, &seed_path).await;
    let done = seed_done(&again);
    assert_eq!(
        (
            done["folders_created"].as_u64(),
            done["created"].as_u64(),
            done["unchanged"].as_u64(),
            done["kept"].as_u64(),
            done["deleted"].as_u64()
        ),
        (Some(0), Some(0), Some(1), Some(1), Some(1)),
        "{done}"
    );
    assert_eq!(done["kept_ids"], json!(["dashboard:seed-one"]));
    let one = get(again.addr, "/api/dashboards/seed-one").await.json();
    assert_eq!(one["document"]["title"], "Changed by a person");
    assert_eq!(get(again.addr, "/api/dashboards/seed-root").await.status, 404);
    assert_eq!(again.stop().await, 0);
}

/// Two replicas start at once on one empty database with the same seed: each document has one version 1, whichever
/// replica makes it, and no start fails.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn pg_serve_two_replicas_with_one_seed_make_one_version_one_of_each_document() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("seed_race");
    let seed = seed_directory();
    let seed_path = std::fs::canonicalize(seed.path()).unwrap();
    let (mut a, mut b) = tokio::join!(start_seeded(&env, &db, &seed_path), start_seeded(&env, &db, &seed_path));
    for h in [&a, &b] {
        let done = seed_done(h);
        let made = done["created"].as_u64().unwrap() + done["unchanged"].as_u64().unwrap();
        assert_eq!(made, 3, "{done}");
    }
    let list = get(a.addr, "/api/dashboards").await.json();
    assert_eq!(list["items"].as_array().map(Vec::len), Some(2));
    for uid in ["seed-one", "seed-root"] {
        let history = get(b.addr, &format!("/api/dashboards/{uid}/history")).await.json();
        assert_eq!(history["items"].as_array().map(Vec::len), Some(1), "{uid}: {history}");
    }
    assert_eq!(a.stop().await, 0);
    assert_eq!(b.stop().await, 0);
}

/// A seed with a file that is not valid stops the start before any connection: the database has no schema.
#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn pg_serve_stops_for_a_seed_that_is_not_valid_before_it_connects() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("seed_bad");
    let seed = seed_directory();
    std::fs::write(seed.path().join("ops/broken.json"), b"{ not json").unwrap();
    let mut pg = pg_config(&env, &db, Role::App, false);
    pg.seed_path = Some(std::fs::canonicalize(seed.path()).unwrap());
    let (result, logger) = try_start(pg).await;
    let e = result.err().expect("the start stops");
    assert_eq!(e.step, "store.seed");
    assert!(e.error.starts_with("storage.postgres.seed_path: ") && e.error.contains("broken.json"), "{}", e.error);
    assert!(schema_events(&logger).is_empty(), "no schema work: {:?}", schema_events(&logger));
    assert_eq!(env.query(&db, "SELECT count(*) FROM information_schema.tables WHERE table_name = 'hune_schema'"), "0");
}
