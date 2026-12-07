// SPDX-License-Identifier: MIT OR Apache-2.0
//! The container tests of the MySQL and MariaDB source (16.9d) with the client of `hune-source`.
//!
//! Each test is ignored: it needs a server of `tests/ci/mysqlsource.sh`, which gives the connection in the
//! variables `HUNE_TEST_MYS_*`. The program of Hune reads none of these variables. The name of each test starts
//! with its case id. The administrator statements go through the command line client of the image
//! (`docker exec`), with the password in the environment of the command and never in an argument.
//!
//! A test that changes a global variable of the server, or stops the server, takes the lock `GLOBALS` for
//! writing. Each other test takes it for reading, so it never sees such a change.

use std::process::Command;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use hune_core::frame::{Frame, FrameValue, Kind};
use hune_core::ids::SourceId;
use hune_source::{
    EffectiveLimits, FakeMySql, FakeMySqlScript, LogComment, MySqlAuthPlugin, MySqlSource, MySqlSourceConfig,
    MySqlTlsMode, PreparedQuery, QueryCtx, QueryKind, QueueWait, ResultMemoryBudget, SourceError, SourceState,
    SubjectId, Uuid, apply_mysql_time_series_rule,
};
use tokio::sync::RwLock;

static GLOBALS: RwLock<()> = RwLock::const_new(());

/// The connection of the run, from the variables of the script.
struct Env {
    product: String,
    host: String,
    ip: String,
    port: u16,
    database: String,
    admin_password: String,
    ro_user: String,
    ro_password: String,
    good_users: Vec<String>,
    bad_users: Vec<(String, String)>,
    bad_password: String,
    sha2_user: String,
    ed_user: String,
    sha256_user: String,
    nossl_user: String,
    plugin_password: String,
    ca: Vec<u8>,
    wrong_ca: Vec<u8>,
    orders: u64,
    docker: String,
    container: String,
    client: String,
}

fn var(name: &str) -> String {
    std::env::var(format!("HUNE_TEST_MYS_{name}"))
        .unwrap_or_else(|_| panic!("HUNE_TEST_MYS_{name} is not set: run tests/ci/mysqlsource.sh"))
}

fn env() -> &'static Env {
    static ENV: OnceLock<Env> = OnceLock::new();
    ENV.get_or_init(|| Env {
        product: var("PRODUCT"),
        host: var("HOST"),
        ip: var("IP"),
        port: var("PORT").parse().expect("port"),
        database: var("DATABASE"),
        admin_password: var("ADMIN_PASSWORD"),
        ro_user: var("RO_USER"),
        ro_password: var("RO_PASSWORD"),
        good_users: var("GOOD_USERS").split_whitespace().map(str::to_owned).collect(),
        bad_users: var("BAD_USERS")
            .split_whitespace()
            .map(|p| {
                let (u, c) = p.split_once(':').expect("user:check");
                (u.to_owned(), c.to_owned())
            })
            .collect(),
        bad_password: var("BAD_PASSWORD"),
        sha2_user: var("SHA2_USER"),
        ed_user: var("ED_USER"),
        sha256_user: var("SHA256_USER"),
        nossl_user: var("NOSSL_USER"),
        plugin_password: var("PLUGIN_PASSWORD"),
        ca: std::fs::read(var("CA_FILE")).expect("CA file"),
        wrong_ca: std::fs::read(var("WRONG_CA_FILE")).expect("wrong CA file"),
        orders: var("ORDERS_ROWS").parse().expect("orders"),
        docker: var("DOCKER"),
        container: var("CONTAINER"),
        client: var("CLIENT"),
    })
}

fn mariadb() -> bool {
    env().product == "mariadb"
}

/// Runs one statement as the administrator and gives the output lines (tab-separated values).
fn admin(sql: &str) -> Vec<String> {
    let e = env();
    let out = Command::new(&e.docker)
        .args(["exec", "-e", "MYSQL_PWD", &e.container, &e.client, "--user=root", "--host=127.0.0.1"])
        .args(["--protocol=tcp", "-N", "-B", "-e", sql])
        .env("MYSQL_PWD", &e.admin_password)
        .output()
        .expect("docker exec");
    assert!(out.status.success(), "admin statement failed: {sql}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).lines().map(str::to_owned).collect()
}

fn admin_one(sql: &str) -> String {
    admin(sql).into_iter().next().unwrap_or_default()
}

fn docker(args: &[&str]) {
    let e = env();
    let st = Command::new(&e.docker).args(args).status().expect("docker");
    assert!(st.success(), "docker {args:?}");
}

fn config(user: &str, password: &str) -> MySqlSourceConfig {
    let e = env();
    let plugin = if mariadb() { MySqlAuthPlugin::MysqlNativePassword } else { MySqlAuthPlugin::CachingSha2Password };
    MySqlSourceConfig {
        id: SourceId::parse("shop").expect("id"),
        label: "Shop".to_owned(),
        host: e.host.clone(),
        port: e.port,
        database: e.database.clone(),
        user: user.to_owned(),
        password: password.to_owned(),
        auth_plugin: plugin,
        tls_mode: MySqlTlsMode::VerifyFull,
        tls_ca_pem: Some(e.ca.clone()),
        max_query_size: 1 << 20,
        limits: hune_source::SourceLimits {
            connect_timeout: Duration::from_secs(5),
            max_execution_time: Duration::from_secs(30),
            max_result_rows: 100_000,
            max_result_bytes: 64 << 20,
            max_concurrent: 4,
            queue_wait: Duration::from_secs(10),
            max_concurrent_per_subject: None,
        },
    }
}

fn ro_config() -> MySqlSourceConfig {
    config(&env().ro_user, &env().ro_password)
}

fn source_of(c: MySqlSourceConfig) -> MySqlSource {
    MySqlSource::new(c, ResultMemoryBudget::new(1 << 30)).expect("source")
}

fn limits(seconds: u64, rows: u64, bytes: u64) -> EffectiveLimits {
    EffectiveLimits {
        max_execution_time: Duration::from_secs(seconds),
        max_result_rows: rows,
        max_result_bytes: bytes,
        max_query_size: 1 << 20,
        rows_from_ceiling: false,
        time_from_ceiling: false,
    }
}

fn ctx() -> QueryCtx {
    QueryCtx {
        kind: QueryKind::Panel,
        query_id: Uuid::now_v7(),
        log_comment: LogComment::probe(),
        subject: SubjectId::open(),
        traceparent: None,
        queue_wait: QueueWait::new(),
        keep_memory: None,
    }
}

async fn run(s: &MySqlSource, sql: &str, l: EffectiveLimits) -> Result<Frame, SourceError> {
    s.query(PreparedQuery::MySqlSql { sql: sql.to_owned() }, l, ctx()).await
}

async fn ok(s: &MySqlSource, sql: &str) -> Frame {
    run(s, sql, limits(30, 100_000, 64 << 20)).await.unwrap_or_else(|e| panic!("{sql}: {} {}", e.code(), e.message()))
}

fn text(f: &Frame, column: usize, row: usize) -> Option<String> {
    match f.columns[column].value(row) {
        Some(FrameValue::Text(s) | FrameValue::Number(s)) => Some(s.to_owned()),
        Some(FrameValue::Bool(b)) => Some(b.to_string()),
        Some(FrameValue::Null) | None => None,
    }
}

/// The number of statements of the account `hune_ro` that hold `marker` in the process list.
fn running(marker: &str) -> u64 {
    let sql = format!(
        "SELECT COUNT(*) FROM information_schema.PROCESSLIST WHERE USER = 'hune_ro' AND INFO LIKE '%{marker}%' \
         AND INFO NOT LIKE '%PROCESSLIST%'"
    );
    admin_one(&sql).trim().parse().unwrap_or(u64::MAX)
}

async fn wait_gone(marker: &str, within: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < within {
        if running(marker) == 0 {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    running(marker) == 0
}

/// A heavy query: a cross join of 10,000 rows three times. The marker is in a column alias.
fn heavy(marker: &str) -> String {
    format!("SELECT COUNT(*) AS {marker} FROM orders a, orders b, orders c WHERE a.amount + b.amount > c.amount")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server of tests/ci/mysqlsource.sh"]
async fn my01_each_account_gives_its_state() {
    let _g = GLOBALS.read().await;
    let e = env();
    let p = source_of(ro_config()).probe().await;
    assert_eq!(p.state, SourceState::Up, "hune_ro: {:?}", p.detail);
    for u in &e.good_users {
        let p = source_of(config(u, &e.ro_password)).probe().await;
        assert_eq!(p.state, SourceState::Up, "{u}: {:?}", p.detail);
    }
    for (u, check) in &e.bad_users {
        let p = source_of(config(u, &e.bad_password)).probe().await;
        assert_eq!(p.state, SourceState::Misconfigured, "{u}: {:?}", p.detail);
        let detail = p.detail.unwrap_or_default();
        assert!(detail.starts_with(check.as_str()), "{u}: {detail}");
        // The detail is a fixed text of Hune: it holds no part of a line of the server.
        assert!(!detail.contains(u.as_str()) && !detail.contains('`'), "{u}: the detail holds no grant text: {detail}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server of tests/ci/mysqlsource.sh"]
async fn my01_a_mandatory_role_fails_m2_and_the_advice_changes_once() {
    let _g = GLOBALS.write().await;
    let s = source_of(ro_config());
    if !mariadb() {
        admin("SET GLOBAL mandatory_roles = 'r_write'");
        let p = s.probe().await;
        admin("SET GLOBAL mandatory_roles = ''");
        assert_eq!(p.state, SourceState::Misconfigured, "{:?}", p.detail);
        let detail = p.detail.unwrap_or_default();
        assert!(detail.starts_with("M2") || detail.starts_with("M1"), "{detail}");
        assert_eq!(s.probe().await.state, SourceState::Up);
    }
    let a1 = if mariadb() { "max_statement_time" } else { "max_execution_time" };
    let a1_on = if mariadb() { "60" } else { "60000" };
    let a1_before = admin_one(&format!("SELECT @@global.{a1}"));
    let a2_before = admin_one("SELECT @@global.local_infile");
    admin(&format!("SET GLOBAL {a1} = {a1_on}"));
    admin("SET GLOBAL local_infile = OFF");
    assert_eq!(s.probe().await.state, SourceState::Up);
    s.take_advice_changes();
    admin(&format!("SET GLOBAL {a1} = 0"));
    admin("SET GLOBAL local_infile = ON");
    s.probe().await;
    let first: Vec<&str> = s.take_advice_changes().iter().map(|a| a.check).collect();
    s.probe().await;
    let second = s.take_advice_changes();
    admin(&format!("SET GLOBAL {a1} = {a1_before}"));
    admin(&format!("SET GLOBAL local_infile = {}", if a2_before == "1" { "ON" } else { "OFF" }));
    assert_eq!(first, ["A1", "A2"]);
    assert!(second.is_empty(), "{second:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server of tests/ci/mysqlsource.sh"]
async fn my04_the_time_limit_of_the_session_stops_a_heavy_query() {
    let _g = GLOBALS.read().await;
    let s = source_of(ro_config());
    let start = Instant::now();
    let e = run(&s, &heavy("my04_marker"), limits(1, 100, 1 << 20)).await.expect_err("timeout");
    assert_eq!(e.code(), "query_timeout", "{}", e.message());
    assert!(start.elapsed() < Duration::from_secs(5), "the server stopped it: {:?}", start.elapsed());
    assert!(wait_gone("my04_marker", Duration::from_secs(3)).await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server of tests/ci/mysqlsource.sh"]
async fn my05_a_dropped_query_and_a_row_cap_leave_the_process_list_within_2_s() {
    let _g = GLOBALS.read().await;
    let s = source_of(ro_config());
    let q = heavy("my05_marker");
    let r = tokio::time::timeout(Duration::from_millis(1500), run(&s, &q, limits(60, 100, 1 << 20))).await;
    assert!(r.is_err(), "the query is still running at the drop");
    assert!(wait_gone("my05_marker", Duration::from_secs(2)).await, "the statement left the process list");
    let e = run(&s, "SELECT a.id AS my05_cap FROM orders a, orders b", limits(60, 10, 1 << 20)).await.expect_err("cap");
    assert_eq!(e.code(), "query_limit");
    assert!(wait_gone("my05_cap", Duration::from_secs(2)).await);
    // The source still runs queries after the kills.
    assert_eq!(ok(&s, "SELECT 1 AS n").await.rows, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server of tests/ci/mysqlsource.sh"]
async fn my06_row_limit_is_exact_and_the_byte_limits_apply() {
    let _g = GLOBALS.read().await;
    let s = source_of(ro_config());
    let n = env().orders;
    let f = run(&s, "SELECT id FROM orders", limits(30, n, 64 << 20)).await.expect("exact");
    assert_eq!(f.rows as u64, n);
    let e = run(&s, "SELECT id FROM orders", limits(30, n - 1, 64 << 20)).await.expect_err("one more");
    assert_eq!(e.code(), "query_limit");
    let e = run(&s, "SELECT customer FROM orders", limits(30, n, 1000)).await.expect_err("bytes");
    assert_eq!(e.code(), "query_limit");
    let e = run(&s, "SELECT REPEAT('x', 12000000) AS big", limits(30, 10, 1 << 20)).await.expect_err("big row");
    assert_eq!(e.code(), "query_limit");
    let mut l = limits(30, 5, 64 << 20);
    l.rows_from_ceiling = true;
    let e = run(&s, "SELECT id FROM orders", l).await.expect_err("ceiling");
    assert_eq!(e.code(), "ceiling_exceeded");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server of tests/ci/mysqlsource.sh"]
async fn my07_each_type_gives_its_kind_and_each_refused_type_gives_query_error() {
    let _g = GLOBALS.read().await;
    let s = source_of(ro_config());
    let f = ok(&s, "SELECT * FROM types ORDER BY id").await;
    assert_eq!(f.rows, 5);
    let col = |name: &str| f.columns.iter().position(|c| c.name == name).unwrap_or_else(|| panic!("{name}"));
    assert_eq!(f.columns[col("c_int")].kind, Kind::Number);
    assert_eq!(f.columns[col("c_datetime6")].kind, Kind::Time);
    assert_eq!(f.columns[col("c_varchar")].kind, Kind::Text);
    assert_eq!(text(&f, col("c_bigint_u"), 1).as_deref(), Some("18446744073709551615"));
    assert_eq!(text(&f, col("c_varchar"), 2).as_deref(), Some("héllo wörld ✓ 日本語"));
    // A zero date gives null.
    assert_eq!(text(&f, col("c_date"), 3), None);
    assert_eq!(text(&f, col("c_int"), 4), None);
    for c in ["c_binary", "c_varbinary", "c_blob", "c_geometry", "c_point"] {
        let e = run(&s, &format!("SELECT {c} FROM types_refused"), limits(30, 10, 1 << 20)).await.expect_err(c);
        assert_eq!((e.code(), e.mysql_code()), ("query_error", Some(None)), "{c}: {}", e.message());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server of tests/ci/mysqlsource.sh"]
async fn my08_a_write_through_a_view_fails_and_the_globals_do_not_change_a_query() {
    let _g = GLOBALS.write().await;
    let s = source_of(ro_config());
    let e = run(&s, "SELECT n FROM v", limits(30, 10, 1 << 20)).await.expect_err("1792");
    assert_eq!((e.code(), e.mysql_code()), ("query_error", Some(Some(1792))), "{}", e.message());
    assert_eq!(admin_one("SELECT COUNT(*) FROM shop.audit"), "0");
    let mode = admin_one("SELECT @@global.sql_mode");
    let zone = admin_one("SELECT @@global.time_zone");
    admin("SET GLOBAL sql_mode = 'ANSI_QUOTES,NO_BACKSLASH_ESCAPES'");
    admin("SET GLOBAL time_zone = '+05:00'");
    let fresh = source_of(ro_config());
    let r = run(
        &fresh,
        "SELECT \"a\" AS s, 'a\\\\b' AS b, TIMESTAMPDIFF(SECOND, UTC_TIMESTAMP(), NOW()) AS d",
        limits(30, 10, 1 << 20),
    )
    .await;
    admin(&format!("SET GLOBAL sql_mode = '{mode}'"));
    admin(&format!("SET GLOBAL time_zone = '{zone}'"));
    let f = r.unwrap_or_else(|e| panic!("{} {}", e.code(), e.message()));
    assert_eq!(text(&f, 0, 0).as_deref(), Some("a"));
    assert_eq!(text(&f, 1, 0).as_deref(), Some("a\\b"));
    assert_eq!(text(&f, 2, 0).as_deref(), Some("0"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server of tests/ci/mysqlsource.sh"]
async fn my09_the_login_paths_and_the_refused_plugins() {
    let _g = GLOBALS.write().await;
    let e = env();
    if !mariadb() {
        // FLUSH PRIVILEGES empties the cache of caching_sha2_password: the first login takes the full path.
        admin("FLUSH PRIVILEGES");
    }
    let s = source_of(ro_config());
    assert_eq!(s.probe().await.state, SourceState::Up, "full path");
    assert_eq!(s.probe().await.state, SourceState::Up, "fast path");
    let p = source_of(config(&e.ro_user, "a-wrong-password")).probe().await;
    assert_eq!(p.state, SourceState::Misconfigured);
    let s = source_of(config(&e.ro_user, "a-wrong-password"));
    let err = run(&s, "SELECT 1", limits(30, 10, 1 << 20)).await.expect_err("wrong password");
    assert_eq!(err.code(), "source_misconfigured");
    assert!(!err.message().contains("denied"), "no text of the server: {}", err.message());
    for user in [&e.ed_user, &e.sha256_user] {
        if !user.is_empty() {
            let p = source_of(config(user, &e.plugin_password)).probe().await;
            assert_eq!(p.state, SourceState::Misconfigured, "{user}: {:?}", p.detail);
        }
    }
    if !e.sha2_user.is_empty() {
        let mut c = config(&e.sha2_user, &e.plugin_password);
        c.auth_plugin = MySqlAuthPlugin::CachingSha2Password;
        let p = source_of(c).probe().await;
        assert_eq!(p.state, SourceState::Up, "{}: {:?}", e.sha2_user, p.detail);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server of tests/ci/mysqlsource.sh"]
async fn my10_the_link_checks_the_ca_and_the_name() {
    let _g = GLOBALS.read().await;
    let e = env();
    let mut c = ro_config();
    c.tls_ca_pem = Some(e.wrong_ca.clone());
    assert_eq!(source_of(c).probe().await.state, SourceState::Misconfigured, "wrong CA");
    let mut c = ro_config();
    c.host = e.ip.clone();
    assert_eq!(source_of(c).probe().await.state, SourceState::Misconfigured, "name check");
    if !e.nossl_user.is_empty() {
        let mut c = config(&e.nossl_user, &e.plugin_password);
        c.tls_mode = MySqlTlsMode::Disable;
        c.tls_ca_pem = None;
        c.auth_plugin = MySqlAuthPlugin::MysqlNativePassword;
        let p = source_of(c).probe().await;
        assert_eq!(p.state, SourceState::Up, "disable: {:?}", p.detail);
    }
    // A server with no TLS and `verify-full`: the fake server offers no TLS.
    let fake = FakeMySql::start(FakeMySqlScript::mysql("x")).await;
    let mut c = ro_config();
    c.host = "localhost".to_owned();
    c.port = fake.port();
    assert_eq!(source_of(c).probe().await.state, SourceState::Misconfigured, "no TLS on the server");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server of tests/ci/mysqlsource.sh"]
async fn my11_a_stopped_server_is_down_and_comes_back_up() {
    let _g = GLOBALS.write().await;
    let e = env();
    let s = source_of(ro_config());
    assert_eq!(s.probe().await.state, SourceState::Up);
    docker(&["stop", "-t", "5", &e.container]);
    let p = s.probe().await;
    let q = run(&s, "SELECT 1", limits(30, 10, 1 << 20)).await;
    docker(&["start", &e.container]);
    assert_eq!(p.state, SourceState::Down, "{:?}", p.detail);
    assert_eq!(q.expect_err("down").code(), "source_unavailable");
    let start = Instant::now();
    loop {
        if s.probe().await.state == SourceState::Up {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(120), "the server did not come back");
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    assert_eq!(ok(&s, "SELECT 1 AS n").await.rows, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server of tests/ci/mysqlsource.sh"]
async fn my12_each_pooled_session_has_the_pins() {
    let _g = GLOBALS.write().await;
    let s = source_of(ro_config());
    let sql = "SELECT @@session.sql_mode AS m, @@session.time_zone AS tz, @@session.transaction_read_only AS ro, \
               @@session.sql_select_limit AS l, @@session.character_set_results AS cs, CONNECTION_ID() AS c";
    let check = |f: &Frame| {
        let mode = text(f, 0, 0).unwrap_or_default();
        assert!(mode.contains("STRICT_TRANS_TABLES") && !mode.contains("ANSI_QUOTES"), "{mode}");
        assert_eq!(text(f, 1, 0).as_deref(), Some("+00:00"));
        assert_eq!(text(f, 2, 0).as_deref(), Some("1"));
        assert_eq!(text(f, 3, 0).as_deref(), Some("18446744073709551615"));
        assert_eq!(text(f, 4, 0).as_deref(), Some("utf8mb4"));
        text(f, 5, 0).unwrap_or_default()
    };
    let mut ids = std::collections::BTreeSet::new();
    for _ in 0..10 {
        let mut set = tokio::task::JoinSet::new();
        for _ in 0..5 {
            let s = s.clone();
            set.spawn(async move { ok(&s, sql).await });
        }
        while let Some(f) = set.join_next().await {
            ids.insert(check(&f.expect("task")));
        }
    }
    assert!(ids.len() <= 4, "the pool has at most 4 sessions: {ids:?}");
    let mode = admin_one("SELECT @@global.sql_mode");
    admin("SET GLOBAL sql_mode = 'ANSI_QUOTES'");
    let f = run(&s, sql, limits(30, 10, 1 << 20)).await;
    admin(&format!("SET GLOBAL sql_mode = '{mode}'"));
    check(&f.unwrap_or_else(|e| panic!("{} {}", e.code(), e.message())));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server of tests/ci/mysqlsource.sh"]
async fn my16_the_server_passes_m0_with_its_product() {
    let _g = GLOBALS.read().await;
    let p = source_of(ro_config()).probe().await;
    assert_eq!(p.state, SourceState::Up);
    let v = p.version.unwrap_or_default();
    assert_eq!(v.to_ascii_lowercase().contains("mariadb"), mariadb(), "{v}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server of tests/ci/mysqlsource.sh"]
async fn my17_a_time_sec_column_of_unix_seconds_becomes_time() {
    let _g = GLOBALS.read().await;
    let s = source_of(ro_config());
    let mut f = ok(&s, "SELECT UNIX_TIMESTAMP(created) AS time_sec, amount FROM orders ORDER BY id LIMIT 3").await;
    assert!(apply_mysql_time_series_rule(&mut f));
    assert_eq!(f.columns[0].kind, Kind::Time);
    let mut f = ok(&s, "SELECT id AS time, amount FROM orders ORDER BY id LIMIT 3").await;
    assert!(apply_mysql_time_series_rule(&mut f));
    let mut f = ok(&s, "SELECT id AS t, amount FROM orders ORDER BY id LIMIT 3").await;
    assert!(!apply_mysql_time_series_rule(&mut f));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server of tests/ci/mysqlsource.sh"]
async fn my18_the_server_errors_give_their_codes() {
    let _g = GLOBALS.read().await;
    let s = source_of(ro_config());
    for (sql, code, number) in [
        ("SELEC 1", "query_error", Some(1064)),
        ("SELECT * FROM no_such_table", "query_error", Some(1146)),
        ("SELECT * FROM v", "query_error", Some(1792)),
    ] {
        let e = run(&s, sql, limits(30, 10, 1 << 20)).await.expect_err(sql);
        assert_eq!((e.code(), e.mysql_code()), (code, Some(number)), "{sql}: {}", e.message());
    }
    let e = run(&s, "SELECT * FROM other.t", limits(30, 10, 1 << 20)).await.expect_err("1142");
    assert_eq!(e.code(), "source_access_denied", "{}", e.message());
    assert_eq!(s.state(), SourceState::Up);
}

/// A small seeded generator for MY03.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// The pieces of the values of MY03 (16.9d): quote marks, backslashes, comments, executable comments, `$`,
/// backticks, `\N`, Unicode spaces, and plain text.
const PIECES: [&str; 24] = [
    "'", "\"", "\\", "\\'", "--", "-- ", "#", "/*!", "/*+", "*/", "/*", "$", "`", "\\N", "\u{a0}", "\u{2028}",
    "\u{3000}", "a", "1", "-", "x y", "é", ";", "%",
];

fn hostile(r: &mut Rng) -> String {
    let n = 1 + r.below(6);
    (0..n).map(|_| PIECES[r.below(PIECES.len())]).collect()
}

/// Gives the expanded SQL, or `None` when Hune refuses the value or the expansion.
fn expanded(template: &str, value: &str) -> Option<String> {
    use hune_core::sql::{
        Dialect, ExpandRequest, RequestValues, TextValueType, VariableDef, check_time_range, expand_for, resolve_values,
    };
    let defs = vec![VariableDef::text("v", TextValueType::Text)];
    let mut request = RequestValues::new();
    request.insert("v", false, &[value]);
    let resolved = resolve_values(&defs, &request).ok()?;
    let range = check_time_range(0, 1000).expect("range");
    expand_for(
        Dialect::MySql,
        &ExpandRequest { keys: None, sql: template, values: &resolved, range, interval: None, max_query_size: 1 << 20 },
    )
    .ok()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server of tests/ci/mysqlsource.sh"]
async fn my03_random_values_come_back_exactly_or_are_refused() {
    let _g = GLOBALS.read().await;
    let seed = std::env::var("HUNE_TEST_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or_else(|| {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_secs())
    });
    eprintln!("MY03 seed {seed} (set HUNE_TEST_SEED to run it again)");
    let mut r = Rng(seed);
    let values: Vec<String> = (0..2000).map(|_| hostile(&mut r)).collect();
    // A placeholder in a prefixed string is refused (7.62).
    for t in ["SELECT X'$v' AS v", "SELECT B'$v' AS v", "SELECT N'$v' AS v"] {
        assert!(expanded(t, "41").is_none(), "{t}");
    }
    let s = source_of(ro_config());
    let templates = ["SELECT '$v' AS v", "SELECT \"$v\" AS v", "SELECT ${v:sqlstring} AS v"];
    let mut set = tokio::task::JoinSet::new();
    let (mut ran, mut refused) = (0u32, 0u32);
    for v in values {
        for t in templates {
            let Some(sql) = expanded(t, &v) else {
                refused += 1;
                continue;
            };
            ran += 1;
            let s = s.clone();
            let v = v.clone();
            set.spawn(async move {
                let f = run(&s, &sql, limits(30, 10, 1 << 20)).await;
                (v, sql, f.map(|f| text(&f, 0, 0)).map_err(|e| format!("{} {}", e.code(), e.message())))
            });
            while set.len() >= 8 {
                check_value(set.join_next().await.expect("task").expect("join"));
            }
        }
    }
    while let Some(x) = set.join_next().await {
        check_value(x.expect("join"));
    }
    eprintln!("MY03: {ran} queries ran, {refused} expansions refused");
    assert!(ran > 3000, "most values run: {ran}");
}

fn check_value((v, sql, got): (String, String, Result<Option<String>, String>)) {
    match got {
        Ok(Some(back)) => assert_eq!(back, v, "the value changed: sql {sql:?}"),
        Ok(None) => panic!("NULL for the value {v:?}: sql {sql:?}"),
        Err(e) => panic!("the query of the value {v:?} failed: {e}: sql {sql:?}"),
    }
}

/// The stored SQL of the worked example of 7.63, on the table of the fixture.
const WORKED: &str = "SELECT $__timeGroupAlias(created_at, $__interval), host, AVG(`load`) AS `load`\nFROM node_load\nWHERE $__timeFilter(created_at) AND host IN ($host) AND env = '$env'\nGROUP BY 1, host\nORDER BY 1";

/// The final SQL of the worked example of 7.63.
const WORKED_FINAL: &str = "SELECT UNIX_TIMESTAMP(created_at) DIV 20 * 20 AS \"time\", host, AVG(`load`) AS `load`\nFROM node_load\nWHERE created_at BETWEEN FROM_UNIXTIME(1794211200) AND FROM_UNIXTIME(1794232800) AND host IN ('a1','b''2') AND env = 'prod'\nGROUP BY 1, host\nORDER BY 1";

fn worked_sql() -> String {
    use hune_core::sql::{
        Dialect, ExpandRequest, RequestValues, VariableDef, check_time_range, compute_interval, expand_for,
        resolve_values,
    };
    let defs = vec![
        VariableDef::query("host", true, false, None),
        VariableDef::custom("env", &["prod", "dev"], false, false, None),
    ];
    let mut request = RequestValues::new();
    request.insert("host", false, &["a1", "b'2"]);
    request.insert("env", false, &["prod"]);
    let resolved = resolve_values(&defs, &request).expect("values");
    let range = check_time_range(1_794_211_200_000, 1_794_232_800_000).expect("range");
    let interval = compute_interval(&range, 1200, 0).ok();
    expand_for(
        Dialect::MySql,
        &ExpandRequest { keys: None, sql: WORKED, values: &resolved, range, interval, max_query_size: 1 << 20 },
    )
    .expect("expansion")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server of tests/ci/mysqlsource.sh"]
async fn my14_the_worked_example_gives_its_rows_in_utc() {
    let _g = GLOBALS.write().await;
    let sql = worked_sql();
    assert_eq!(sql, WORKED_FINAL);
    let s = source_of(ro_config());
    let first = ok(&s, &sql).await;
    // Two hosts of `prod`, 2,161 samples each from 08:00:00 to 14:00:00, in buckets of 20 s: 1,081 buckets each.
    assert_eq!(first.rows, 2162);
    assert_eq!(first.columns[0].name, "time");
    assert_eq!(text(&first, 0, 0).as_deref(), Some("1794211200"));
    assert_eq!(text(&first, 0, first.rows - 1).as_deref(), Some("1794232800"));
    // The global time zone of the server changes nothing: the session has `+00:00` (8e.5).
    let zone = admin_one("SELECT @@global.time_zone");
    admin("SET GLOBAL time_zone = '+05:00'");
    let again = run(&source_of(ro_config()), &sql, limits(30, 100_000, 64 << 20)).await;
    admin(&format!("SET GLOBAL time_zone = '{zone}'"));
    let again = again.unwrap_or_else(|e| panic!("{} {}", e.code(), e.message()));
    assert_eq!(again.rows, first.rows);
    for c in 0..first.columns.len() {
        assert_eq!(again.columns[c].kind, first.columns[c].kind);
        for r in 0..first.rows {
            assert_eq!(text(&again, c, r), text(&first, c, r), "column {c}, row {r}");
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server of tests/ci/mysqlsource.sh"]
async fn my01_a_grant_to_public_fails_m1_on_mariadb() {
    if !mariadb() {
        return;
    }
    let _g = GLOBALS.write().await;
    let s = source_of(ro_config());
    assert_eq!(s.probe().await.state, SourceState::Up);
    admin("GRANT SELECT ON mysql.* TO PUBLIC");
    let p = s.probe().await;
    admin("REVOKE SELECT ON mysql.* FROM PUBLIC");
    assert_eq!(p.state, SourceState::Misconfigured, "{:?}", p.detail);
    assert!(p.detail.unwrap_or_default().starts_with("M1"));
    assert_eq!(s.probe().await.state, SourceState::Up);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server of tests/ci/mysqlsource.sh"]
async fn my12_a_global_serializable_isolation_does_not_reach_the_session() {
    let _g = GLOBALS.write().await;
    let before = admin_one("SELECT @@global.transaction_isolation");
    admin("SET GLOBAL transaction_isolation = 'SERIALIZABLE'");
    let r = run(&source_of(ro_config()), "SELECT @@session.transaction_isolation AS i", limits(30, 10, 1 << 20)).await;
    admin(&format!("SET GLOBAL transaction_isolation = '{before}'"));
    let f = r.unwrap_or_else(|e| panic!("{} {}", e.code(), e.message()));
    assert_eq!(text(&f, 0, 0).as_deref(), Some("REPEATABLE-READ"));
}

/// What the recording proxy of MY13 saw from the client: the capability flags of each login, and the command byte of
/// each packet with the sequence id 0.
#[derive(Default)]
struct Recorded {
    flags: Vec<u32>,
    commands: Vec<u8>,
}

/// A TCP proxy on 127.0.0.1 in front of the server. It reads the packets of the client in clear text: the link MUST
/// have no TLS.
async fn recording_proxy(server_port: u16) -> (u16, std::sync::Arc<std::sync::Mutex<Recorded>>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind the proxy");
    let port = listener.local_addr().expect("address").port();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Recorded::default()));
    let seen2 = std::sync::Arc::clone(&seen);
    tokio::spawn(async move {
        while let Ok((client, _)) = listener.accept().await {
            let seen = std::sync::Arc::clone(&seen2);
            tokio::spawn(async move {
                let Ok(server) = tokio::net::TcpStream::connect(("127.0.0.1", server_port)).await else { return };
                let (mut cr, mut cw) = client.into_split();
                let (mut sr, mut sw) = server.into_split();
                tokio::spawn(async move {
                    let _ = tokio::io::copy(&mut sr, &mut cw).await;
                });
                let mut first = true;
                loop {
                    let mut h = [0u8; 4];
                    if cr.read_exact(&mut h).await.is_err() {
                        break;
                    }
                    let len = u32::from_le_bytes([h[0], h[1], h[2], 0]) as usize;
                    let mut body = vec![0u8; len];
                    if cr.read_exact(&mut body).await.is_err() {
                        break;
                    }
                    {
                        let mut s = seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        if first && body.len() >= 4 {
                            s.flags.push(u32::from_le_bytes([body[0], body[1], body[2], body[3]]));
                        } else if h[3] == 0 && !body.is_empty() {
                            s.commands.push(body[0]);
                        }
                    }
                    first = false;
                    if sw.write_all(&h).await.is_err() || sw.write_all(&body).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    (port, seen)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server of tests/ci/mysqlsource.sh"]
async fn my13_a_proxy_sees_only_the_closed_list_of_commands_and_no_refused_flag() {
    let _g = GLOBALS.write().await;
    let e = env();
    // The link of the proxy has no TLS. MariaDB has the account `hune_nossl` with `mysql_native_password`. MySQL has
    // no such plugin: the test makes an account with `caching_sha2_password` and no `REQUIRE SSL`, and a first login
    // with TLS fills the cache of the server, so the login through the proxy takes the fast path.
    let (user, password, plugin) = if mariadb() {
        (e.nossl_user.clone(), e.plugin_password.clone(), MySqlAuthPlugin::MysqlNativePassword)
    } else {
        admin(&format!(
            "CREATE USER IF NOT EXISTS 'hune_my13'@'%' IDENTIFIED WITH caching_sha2_password BY '{}'",
            e.plugin_password
        ));
        admin("GRANT SELECT ON shop.* TO 'hune_my13'@'%'");
        let mut c = config("hune_my13", &e.plugin_password);
        c.auth_plugin = MySqlAuthPlugin::CachingSha2Password;
        assert_eq!(source_of(c).probe().await.state, SourceState::Up, "the login with TLS fills the cache");
        ("hune_my13".to_owned(), e.plugin_password.clone(), MySqlAuthPlugin::CachingSha2Password)
    };
    let (port, seen) = recording_proxy(e.port).await;
    let mut c = config(&user, &password);
    c.host = "127.0.0.1".to_owned();
    c.port = port;
    c.tls_mode = MySqlTlsMode::Disable;
    c.tls_ca_pem = None;
    c.auth_plugin = plugin;
    c.limits.max_concurrent = 2;
    let s = source_of(c);
    assert_eq!(s.probe().await.state, SourceState::Up);
    // The work of MY06, MY07 and MY12: rows, types, a refused type, a cap with a kill, and the reuse of the pool.
    for _ in 0..3 {
        ok(&s, "SELECT id FROM orders").await;
        ok(&s, "SELECT * FROM types ORDER BY id").await;
    }
    let _ = run(&s, "SELECT c_blob FROM types_refused", limits(30, 10, 1 << 20)).await.expect_err("refused type");
    let _ = run(&s, "SELECT a.id FROM orders a, orders b", limits(30, 10, 1 << 20)).await.expect_err("cap");
    assert!(s.settle_kills(Duration::from_secs(5)).await);
    if !mariadb() {
        admin("DROP USER 'hune_my13'@'%'");
    }
    let r = seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    const ALLOWED: [u8; 6] = [0x01, 0x03, 0x16, 0x17, 0x19, 0x1f];
    assert!(r.commands.iter().all(|b| ALLOWED.contains(b)), "a command outside 8e.17: {:?}", r.commands);
    for b in [0x03, 0x16, 0x17, 0x19, 0x1f] {
        assert!(r.commands.contains(&b), "the run sent no command {b:#04x}: {:?}", r.commands);
    }
    // CLIENT_COMPRESS, CLIENT_LOCAL_FILES, CLIENT_MULTI_STATEMENTS, CLIENT_MULTI_RESULTS, CLIENT_CONNECT_ATTRS.
    let refused: u32 = (1 << 5) | (1 << 7) | (1 << 16) | (1 << 17) | (1 << 20);
    assert!(!r.flags.is_empty());
    assert!(r.flags.iter().all(|f| f & refused == 0), "a refused flag: {:x?}", r.flags);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server of tests/ci/mysqlsource.sh"]
async fn my01_a_grant_to_the_anonymous_account_fails_m1() {
    let _g = GLOBALS.write().await;
    let e = env();
    admin("DROP USER IF EXISTS ''@'%'");
    admin(&format!("CREATE USER ''@'%' IDENTIFIED BY '{}'", e.plugin_password));
    admin("GRANT SELECT ON mysql.* TO ''@'%'");
    let s = source_of(ro_config());
    let p = s.probe().await;
    let q = run(&s, "SELECT COUNT(*) AS n FROM mysql.user", limits(30, 1000, 1 << 20)).await;
    admin("DROP USER IF EXISTS ''@'%'");
    assert_eq!(p.state, SourceState::Misconfigured, "{:?}", p.detail);
    assert!(p.detail.unwrap_or_default().starts_with("M1"));
    assert!(q.is_err(), "a query of mysql.user gives no rows");
    assert_eq!(source_of(ro_config()).probe().await.state, SourceState::Up);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server of tests/ci/mysqlsource.sh"]
async fn my01_a_second_account_with_the_same_user_name_fails_m1() {
    let _g = GLOBALS.write().await;
    let e = env();
    let f = ok(&source_of(ro_config()), "SELECT SUBSTRING_INDEX(USER(), '@', -1) AS h").await;
    let host = text(&f, 0, 0).expect("the host of Hune");
    let Some(dot) = host.rfind('.') else {
        // The server sees an IPv6 address: a pattern of the same user name needs an IPv4 host.
        return;
    };
    let pattern = format!("{}%", &host[..=dot]);
    let pw = &e.plugin_password;
    admin(&format!("DROP USER IF EXISTS 'my01_h'@'{host}', 'my01_h'@'{pattern}'"));
    admin(&format!("CREATE USER 'my01_h'@'{host}' IDENTIFIED BY '{pw}'"));
    admin(&format!("GRANT SELECT ON shop.* TO 'my01_h'@'{host}'"));
    admin(&format!("CREATE USER 'my01_h'@'{pattern}' IDENTIFIED BY '{pw}'"));
    admin(&format!("GRANT SELECT ON mysql.* TO 'my01_h'@'{pattern}'"));
    let mut c = config("my01_h", pw);
    if mariadb() {
        c.auth_plugin = MySqlAuthPlugin::MysqlNativePassword;
    }
    let p = source_of(c).probe().await;
    admin(&format!("DROP USER IF EXISTS 'my01_h'@'{host}', 'my01_h'@'{pattern}'"));
    assert_eq!(p.state, SourceState::Misconfigured, "{:?}", p.detail);
    assert!(p.detail.unwrap_or_default().starts_with("M1"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server of tests/ci/mysqlsource.sh"]
async fn my06_a_select_of_5000_columns_gives_query_error() {
    let _g = GLOBALS.read().await;
    let s = source_of(ro_config());
    let sql = format!("SELECT {}", (0..5000).map(|i| format!("1 AS c{i}")).collect::<Vec<_>>().join(", "));
    let e = run(&s, &sql, limits(30, 1000, 64 << 20)).await.expect_err("above 4096 columns");
    assert_eq!((e.code(), e.mysql_code()), ("query_error", Some(None)), "{}", e.message());
    assert_eq!(ok(&s, "SELECT 1 AS n").await.rows, 1);
}
