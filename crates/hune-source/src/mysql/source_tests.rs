// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests of the type `MySqlSource` against the fake server: the steps of 8e.6, the pool of 8e.10, the probe of
//! 8e.13, the error map of 8e.9 and the kill of 8e.8. The names give the case ids of 16.9d where they apply.

use std::time::Duration;

use hune_core::ids::SourceId;

use super::fake::{FakeAnswer, FakeColumn, FakeMySql, FakeValue, Script, Seen};
use super::source::MySqlSource;
use crate::budget::ResultMemoryBudget;
use crate::config::{MySqlAuthPlugin, MySqlSourceConfig, MySqlTlsMode};
use crate::error::SourceError;
use crate::types::{
    EffectiveLimits, LogComment, PreparedQuery, QueryCtx, QueryKind, QueueWait, SourceState, SubjectId, Uuid,
};

const PASSWORD: &str = "fake-test-password";
const SQL: &str = "SELECT ts AS time, v FROM metrics ORDER BY ts";

fn config(port: u16) -> MySqlSourceConfig {
    MySqlSourceConfig {
        id: SourceId::parse("shop").expect("id"),
        label: "Shop".to_owned(),
        host: "127.0.0.1".to_owned(),
        port,
        database: "shop".to_owned(),
        user: "hune".to_owned(),
        password: PASSWORD.to_owned(),
        auth_plugin: MySqlAuthPlugin::MysqlNativePassword,
        tls_mode: MySqlTlsMode::Disable,
        tls_ca_pem: None,
        max_query_size: 1 << 20,
        limits: crate::SourceLimits {
            connect_timeout: Duration::from_secs(2),
            max_execution_time: Duration::from_secs(30),
            max_result_rows: 1000,
            max_result_bytes: 1 << 20,
            max_concurrent: 2,
            queue_wait: Duration::from_secs(2),
            max_concurrent_per_subject: None,
        },
    }
}

fn limits(seconds: u64, rows: u64) -> EffectiveLimits {
    EffectiveLimits {
        max_execution_time: Duration::from_secs(seconds),
        max_result_rows: rows,
        max_result_bytes: 1 << 20,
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

fn rows_answer() -> FakeAnswer {
    FakeAnswer::Rows {
        columns: vec![FakeColumn::datetime("time"), FakeColumn::double("v"), FakeColumn::text("host")],
        rows: vec![
            vec![
                FakeValue::DateTime(2026, 11, 30, 8, 0, 0, 0),
                FakeValue::Double(1.5),
                FakeValue::Text("a".to_owned()),
            ],
            vec![FakeValue::DateTime(2026, 11, 30, 8, 1, 0, 0), FakeValue::Null, FakeValue::Text("b".to_owned())],
        ],
    }
}

fn source(fake: &FakeMySql) -> MySqlSource {
    MySqlSource::new(config(fake.port()), ResultMemoryBudget::new(1 << 30)).expect("source")
}

async fn run(s: &MySqlSource, sql: &str, l: EffectiveLimits) -> Result<hune_core::frame::Frame, SourceError> {
    s.query(PreparedQuery::MySqlSql { sql: sql.to_owned() }, l, ctx()).await
}

fn queries_of(seen: &[Seen], conn: u32) -> Vec<String> {
    seen.iter()
        .filter_map(|s| match s {
            Seen::Query(c, t) if *c == conn => Some(t.clone()),
            _ => None,
        })
        .collect()
}

fn logins(seen: &[Seen]) -> Vec<u32> {
    seen.iter()
        .filter_map(|s| match s {
            Seen::Login(c, ..) => Some(*c),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn my_fake_a_query_gives_the_frame_and_runs_the_steps_of_8e6_in_order() {
    let fake = FakeMySql::start(Script::mysql(PASSWORD).rule("FROM metrics", rows_answer())).await;
    let s = source(&fake);
    let frame = run(&s, SQL, limits(30, 1000)).await.expect("frame");
    assert_eq!(s.state(), SourceState::Up);
    assert_eq!(frame.rows, 2);
    let names: Vec<&str> = frame.columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["time", "v", "host"]);
    let seen = fake.seen();
    // The probe ran on its own connection, then the query opened one.
    let ids = logins(&seen);
    assert_eq!(ids.len(), 2, "{seen:?}");
    let q = queries_of(&seen, ids[1]);
    assert!(q[0].starts_with("SET SESSION sql_mode = "), "{q:?}");
    assert!(q[1].starts_with("SELECT @@version,"));
    assert_eq!(q[2], "SELECT @@server_uuid");
    assert_eq!(q[3], "SET SESSION max_execution_time = 30000");
    assert_eq!(q[4], "START TRANSACTION READ ONLY");
    assert_eq!(q[5], "ROLLBACK");
    // The SQL of the caller goes by COM_STMT_PREPARE only, with the attribution comment.
    assert!(queries_of(&seen, ids[1]).iter().all(|t| !t.contains("metrics")));
    let prepared: Vec<&String> = seen
        .iter()
        .filter_map(|x| match x {
            Seen::Prepare(_, t) => Some(t),
            _ => None,
        })
        .collect();
    assert_eq!(prepared.len(), 1);
    assert!(prepared[0].starts_with("/*hune {") && prepared[0].ends_with(SQL), "{}", prepared[0]);
    assert!(seen.contains(&Seen::Close(ids[1])));
    assert!(fake.killed().is_empty());
}

#[tokio::test]
async fn my_fake_a_second_query_reuses_the_session_with_a_reset_and_the_pins() {
    let fake = FakeMySql::start(Script::mysql(PASSWORD).rule("FROM metrics", rows_answer())).await;
    let s = source(&fake);
    run(&s, SQL, limits(30, 1000)).await.expect("first");
    assert_eq!(s.idle_connections(), 1);
    run(&s, SQL, limits(30, 1000)).await.expect("second");
    let seen = fake.seen();
    let ids = logins(&seen);
    assert_eq!(ids.len(), 2, "no new login: {seen:?}");
    let at = seen.iter().position(|x| *x == Seen::Reset(ids[1])).expect("a reset");
    let after: Vec<&Seen> = seen[at + 1..].iter().take(2).collect();
    assert!(matches!(after[0], Seen::Query(_, t) if t.starts_with("SET SESSION sql_mode")), "{after:?}");
    assert!(matches!(after[1], Seen::Query(_, t) if t.starts_with("SELECT @@version,")), "{after:?}");
}

#[tokio::test]
async fn my_fake_mariadb_takes_the_time_limit_in_seconds() {
    let fake = FakeMySql::start(Script::mariadb(PASSWORD).rule("FROM metrics", rows_answer())).await;
    let s = source(&fake);
    run(&s, SQL, limits(12, 1000)).await.expect("frame");
    let seen = fake.seen();
    assert!(seen.iter().any(|x| matches!(x, Seen::Query(_, t) if t == "SET SESSION max_statement_time = 12")));
}

#[tokio::test]
async fn my_fake_each_server_error_maps_to_its_code() {
    let script = Script::mysql(PASSWORD)
        .rule("missing_table", FakeAnswer::PrepareError(1146, "Table 'shop.missing_table' doesn't exist".to_owned()))
        .rule("denied", FakeAnswer::PrepareError(1142, "SELECT command denied".to_owned()))
        .rule("slow", FakeAnswer::ExecuteError(3024, "Query execution was interrupted".to_owned()))
        .rule("params", FakeAnswer::Params(1))
        .rule("blob", FakeAnswer::Rows { columns: vec![FakeColumn::blob("b")], rows: vec![] });
    let fake = FakeMySql::start(script).await;
    let s = source(&fake);
    let e = run(&s, "SELECT 1 FROM missing_table", limits(30, 10)).await.expect_err("1146");
    assert_eq!((e.code(), e.mysql_code()), ("query_error", Some(Some(1146))));
    assert!(e.message().contains("missing_table"));
    let e = run(&s, "SELECT 1 FROM denied", limits(30, 10)).await.expect_err("1142");
    assert_eq!(e.code(), "source_access_denied");
    let e = run(&s, "SELECT 1 FROM slow", limits(30, 10)).await.expect_err("3024");
    assert_eq!(e.code(), "query_timeout");
    let e = run(&s, "SELECT 1 FROM params", limits(30, 10)).await.expect_err("params");
    assert_eq!((e.code(), e.mysql_code()), ("query_error", Some(None)));
    let e = run(&s, "SELECT 1 FROM blob", limits(30, 10)).await.expect_err("blob");
    assert_eq!((e.code(), e.mysql_code()), ("query_error", Some(None)));
    assert!(e.message().contains("blob"));
    // No statement with parameters reached COM_STMT_EXECUTE.
    assert_eq!(s.state(), SourceState::Up);
}

#[tokio::test]
async fn my_fake_the_row_cap_stops_the_result_and_kills_the_statement() {
    let fake = FakeMySql::start(Script::mysql(PASSWORD).rule("FROM metrics", rows_answer())).await;
    let s = source(&fake);
    let e = run(&s, SQL, limits(30, 1)).await.expect_err("cap");
    assert_eq!(e.code(), "query_limit");
    let ids = logins(&fake.seen());
    assert!(fake.killed().contains(&ids[1]), "{:?}", fake.killed());
    assert_eq!(s.idle_connections(), 0, "a session after a kill never goes back to the pool");
}

#[tokio::test]
async fn my_fake_a_dropped_query_sends_kill_query_and_closes_the_session() {
    let script = Script::mysql(PASSWORD).rule("FROM metrics", FakeAnswer::Hang(vec![FakeColumn::bigint("n")]));
    let fake = FakeMySql::start(script).await;
    let s = source(&fake);
    let task = {
        let s = s.clone();
        tokio::spawn(async move { run(&s, SQL, limits(30, 10)).await })
    };
    assert!(wait_for(|| executes(&fake.seen()) == 1, Duration::from_secs(5)).await, "the query runs");
    task.abort();
    let _ = task.await;
    let ids = logins(&fake.seen());
    let target = ids[1];
    for _ in 0..100 {
        if fake.killed().contains(&target) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    assert!(fake.killed().contains(&target), "KILL QUERY {target}: {:?}", fake.seen());
    assert_eq!(s.admission_stats().in_flight, 0);
    assert_eq!(s.idle_connections(), 0);
}

#[tokio::test]
async fn my_fake_the_deadline_kills_the_statement_and_gives_query_timeout() {
    let script = Script::mysql(PASSWORD).rule("FROM metrics", FakeAnswer::Hang(vec![FakeColumn::bigint("n")]));
    let fake = FakeMySql::start(script).await;
    let s = source(&fake);
    let started = std::time::Instant::now();
    let e = run(&s, SQL, limits(1, 10)).await.expect_err("deadline");
    assert_eq!(e.code(), "query_timeout");
    // The deadline is max_execution_time plus 5 s (8e.8).
    assert!(started.elapsed() >= Duration::from_secs(6), "{:?}", started.elapsed());
    assert!(started.elapsed() < Duration::from_secs(10), "{:?}", started.elapsed());
    assert_eq!(fake.killed().len(), 1);
}

#[tokio::test]
async fn my01_the_fake_probe_reads_m1_m2_and_the_advice() {
    let fake = FakeMySql::start(Script::mysql(PASSWORD)).await;
    let s = source(&fake);
    let p = s.probe().await;
    assert_eq!(p.state, SourceState::Up);
    assert_eq!(p.version.as_deref(), Some("8.4.3"));
    assert!(s.take_advice_changes().is_empty());

    let mut script = Script::mysql(PASSWORD);
    script.a1 = "0".to_owned();
    script.a2 = "ON".to_owned();
    fake.set_script(script);
    assert_eq!(s.probe().await.state, SourceState::Up);
    let advice: Vec<&str> = s.take_advice_changes().iter().map(|a| a.check).collect();
    assert_eq!(advice, ["A1", "A2"]);
    s.probe().await;
    assert!(s.take_advice_changes().is_empty(), "an advice that still fails is not new");

    for (what, change) in [
        (
            "M1",
            Box::new(|s: &mut Script| s.grants.push("GRANT INSERT ON `shop`.* TO `hune`@`%`".to_owned()))
                as Box<dyn Fn(&mut Script)>,
        ),
        ("M2", Box::new(|s: &mut Script| s.role_count = "1".to_owned())),
        ("M2", Box::new(|s: &mut Script| s.current_role = Some("`r`@`%`".to_owned()))),
        ("M0", Box::new(|s: &mut Script| s.m0[6] = Some("0".to_owned()))),
        ("M0", Box::new(|s: &mut Script| s.m0[8] = Some("SERIALIZABLE".to_owned()))),
    ] {
        let mut script = Script::mysql(PASSWORD);
        change(&mut script);
        fake.set_script(script);
        let p = s.probe().await;
        assert_eq!(p.state, SourceState::Misconfigured, "{what}");
        let detail = p.detail.unwrap_or_default();
        assert!(detail.starts_with(what), "{what}: {detail}");
        assert!(!detail.contains("INSERT"), "the detail never holds a grant line: {detail}");
    }
    let e = run(&s, SQL, limits(30, 10)).await.expect_err("misconfigured");
    assert_eq!(e.code(), "source_misconfigured");
    fake.set_script(Script::mysql(PASSWORD));
    assert_eq!(s.probe().await.state, SourceState::Up);
}

#[tokio::test]
async fn my09_a_wrong_password_is_misconfigured_and_a_closed_port_is_down() {
    let fake = FakeMySql::start(Script::mysql("another-password")).await;
    let s = source(&fake);
    let p = s.probe().await;
    assert_eq!(p.state, SourceState::Misconfigured, "{:?}", p.detail);
    let e = run(&s, SQL, limits(30, 10)).await.expect_err("misconfigured");
    assert_eq!(e.code(), "source_misconfigured");
    assert!(!e.message().contains("another-password"));

    let port = fake.port();
    drop(fake);
    tokio::time::sleep(Duration::from_millis(50)).await;
    let s = MySqlSource::new(config(port), ResultMemoryBudget::new(1 << 30)).expect("source");
    let p = s.probe().await;
    assert_eq!(p.state, SourceState::Down, "{:?}", p.detail);
    let e = run(&s, SQL, limits(30, 10)).await.expect_err("down");
    assert_eq!(e.code(), "source_unavailable");
}

#[tokio::test]
async fn my_fake_the_ceilings_of_zero_and_the_size_refuse_before_the_network() {
    let fake = FakeMySql::start(Script::mysql(PASSWORD).rule("FROM metrics", rows_answer())).await;
    let s = source(&fake);
    assert_eq!(run(&s, SQL, limits(30, 0)).await.expect_err("rows").code(), "ceiling_exceeded");
    assert_eq!(run(&s, SQL, limits(0, 10)).await.expect_err("time").code(), "ceiling_exceeded");
    let mut l = limits(30, 10);
    l.max_query_size = 8;
    let e = run(&s, SQL, l).await.expect_err("size");
    assert_eq!((e.code(), e.mysql_code()), ("query_error", Some(None)));
    assert!(fake.seen().is_empty());
}

#[tokio::test]
async fn my_fake_a_lost_connection_at_execute_gives_source_unavailable() {
    let fake = FakeMySql::start(Script::mysql(PASSWORD).rule("FROM metrics", FakeAnswer::CloseAtExecute)).await;
    let s = source(&fake);
    let e = run(&s, SQL, limits(30, 10)).await.expect_err("lost");
    assert_eq!(e.code(), "source_unavailable");
    assert_eq!(s.idle_connections(), 0);
}

#[tokio::test]
async fn my13_a_request_for_a_local_file_closes_the_connection_and_sends_no_file() {
    let fake = FakeMySql::start(Script::mysql(PASSWORD).rule("FROM metrics", FakeAnswer::LocalInfile)).await;
    let s = source(&fake);
    let e = run(&s, SQL, limits(30, 10)).await.expect_err("infile");
    assert_eq!(e.code(), "source_bad_response");
    assert_eq!(s.idle_connections(), 0);
    let seen = fake.seen();
    let ids = logins(&seen);
    let at = seen.iter().position(|x| *x == Seen::Execute(ids[1])).expect("execute");
    // After the 0xFB answer, the client sent no packet on that connection (no file, no empty packet).
    assert!(
        seen[at + 1..].iter().all(|x| !matches!(x, Seen::Close(c) | Seen::Query(c, _) | Seen::Quit(c) if *c == ids[1])),
        "{seen:?}"
    );
}

#[tokio::test]
async fn my16_the_fake_server_versions_decide_the_state() {
    for (version, state) in [
        ("5.7.44", SourceState::Misconfigured),
        ("8.0.40", SourceState::Misconfigured),
        ("10.11.9-MariaDB", SourceState::Misconfigured),
        ("5.5.5-10.6.20-MariaDB", SourceState::Misconfigured),
        ("8.0.11-TiDB-v7.5.0", SourceState::Misconfigured),
        ("8.4.13", SourceState::Up),
        ("9.7.4", SourceState::Up),
        ("26.10.0", SourceState::Up),
        ("11.4.14-MariaDB-ubu2404", SourceState::Up),
    ] {
        let mut script = if version.contains("MariaDB") { Script::mariadb(PASSWORD) } else { Script::mysql(PASSWORD) };
        script.version = version.to_owned();
        let fake = FakeMySql::start(script).await;
        let p = source(&fake).probe().await;
        assert_eq!(p.state, state, "{version}: {:?}", p.detail);
    }
}

#[tokio::test]
async fn my_fake_a_packet_above_its_cap_outside_the_rows_gives_bad_response() {
    let long = "c".repeat(1_200_000);
    let answer = FakeAnswer::Rows { columns: vec![FakeColumn::bigint(&long)], rows: vec![] };
    let fake = FakeMySql::start(Script::mysql(PASSWORD).rule("FROM metrics", answer)).await;
    let s = source(&fake);
    let e = run(&s, SQL, limits(30, 10)).await.expect_err("large column definition");
    assert_eq!(e.code(), "source_bad_response", "{}", e.message());
}

#[tokio::test]
async fn my_fake_a_constant_statement_keeps_at_most_1_mib_of_rows() {
    let mut script = Script::mysql(PASSWORD);
    script.grants =
        (0..3).map(|i| format!("GRANT SELECT ON `shop`.`t{i}{}` TO `hune`@`%`", "x".repeat(500_000))).collect();
    let fake = FakeMySql::start(script).await;
    let connector = super::session::Connector::new(&config(fake.port())).expect("connector");
    let mut session = connector.open().await.expect("session");
    let r = session.conn.run_fixed(super::fixed::Fixed::M1).await;
    assert!(
        matches!(r, Err(super::conn::ConnError::Protocol(_))),
        "the answer of 1.5 MB is refused: {:?}",
        r.map(|_| "rows")
    );
}

#[tokio::test]
async fn my01_a_grant_to_public_on_mariadb_fails_m1() {
    let mut script = Script::mariadb(PASSWORD);
    let fake = FakeMySql::start(script.clone()).await;
    let s = source(&fake);
    assert_eq!(s.probe().await.state, SourceState::Up);
    assert!(fake.seen().iter().any(|x| matches!(x, Seen::Query(_, t) if t == "SHOW GRANTS FOR PUBLIC")));
    script.public_grants = vec!["GRANT SELECT ON `mysql`.* TO PUBLIC".to_owned()];
    fake.set_script(script);
    let p = s.probe().await;
    assert_eq!(p.state, SourceState::Misconfigured);
    let detail = p.detail.unwrap_or_default();
    assert!(detail.starts_with("M1") && !detail.contains("mysql"), "{detail}");
    // MySQL has no PUBLIC: the statement is not sent.
    let fake = FakeMySql::start(Script::mysql(PASSWORD)).await;
    assert_eq!(source(&fake).probe().await.state, SourceState::Up);
    assert!(!fake.seen().iter().any(|x| matches!(x, Seen::Query(_, t) if t == "SHOW GRANTS FOR PUBLIC")));
}

#[tokio::test]
async fn my12_the_pins_hold_the_isolation_of_the_session() {
    let fake = FakeMySql::start(Script::mysql(PASSWORD).rule("FROM metrics", rows_answer())).await;
    let s = source(&fake);
    run(&s, SQL, limits(30, 1000)).await.expect("frame");
    let pins = fake.seen().into_iter().find_map(|x| match x {
        Seen::Query(_, t) if t.starts_with("SET SESSION sql_mode") => Some(t),
        _ => None,
    });
    assert!(pins.is_some_and(|t| t.contains("transaction_isolation = 'REPEATABLE-READ'")));
}

fn logins_count(fake: &FakeMySql) -> usize {
    logins(&fake.seen()).len()
}

async fn wait_for(mut check: impl FnMut() -> bool, within: Duration) -> bool {
    let start = std::time::Instant::now();
    while start.elapsed() < within {
        if check() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    check()
}

#[tokio::test]
async fn my05_the_kills_of_queries_that_leave_together_share_one_kill_connection() {
    let script = Script::mysql(PASSWORD).rule("FROM metrics", FakeAnswer::Hang(vec![FakeColumn::bigint("n")]));
    let fake = FakeMySql::start(script).await;
    let mut c = config(fake.port());
    c.limits.max_concurrent = 4;
    let s = MySqlSource::new(c, ResultMemoryBudget::new(1 << 30)).expect("source");
    assert_eq!(s.probe().await.state, SourceState::Up);
    let before = logins_count(&fake);
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..4 {
        let s = s.clone();
        set.spawn(async move { run(&s, SQL, limits(30, 10)).await });
    }
    assert!(wait_for(|| logins_count(&fake) == before + 4, Duration::from_secs(3)).await, "four query sessions");
    tokio::time::sleep(Duration::from_millis(200)).await;
    set.abort_all();
    while set.join_next().await.is_some() {}
    let dropped = std::time::Instant::now();
    assert!(s.settle_kills(Duration::from_secs(2)).await, "the kills end");
    assert!(dropped.elapsed() < Duration::from_secs(2));
    assert_eq!(fake.killed().len(), 4, "{:?}", fake.killed());
    // One kill connection for the four kills.
    assert_eq!(logins_count(&fake), before + 5, "{:?}", fake.seen());
    assert!(wait_for(|| s.admission_stats().in_flight == 0, Duration::from_secs(2)).await);
}

#[tokio::test]
async fn my05_a_kill_that_the_server_refuses_keeps_the_permits_until_the_server_limit() {
    let mut script = Script::mysql(PASSWORD).rule("FROM metrics", FakeAnswer::Hang(vec![FakeColumn::bigint("n")]));
    script.kill_error = Some(1095);
    let fake = FakeMySql::start(script).await;
    let s = source(&fake);
    let task = {
        let s = s.clone();
        tokio::spawn(async move { run(&s, SQL, limits(2, 10)).await })
    };
    assert!(wait_for(|| executes(&fake.seen()) == 1, Duration::from_secs(5)).await, "the query runs");
    task.abort();
    let _ = task.await;
    assert!(s.settle_kills(Duration::from_secs(2)).await);
    // The kill failed: the statement can run until the time limit of the session (2 s plus 1 s).
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(s.admission_stats().in_flight, 1, "the permits stay with the statement");
    assert!(wait_for(|| s.admission_stats().in_flight == 0, Duration::from_secs(4)).await, "then they come back");
}

#[tokio::test]
async fn my05_the_kill_goes_to_the_address_of_the_query_connection() {
    // `localhost` gives `::1` first, then `127.0.0.1`. The query runs on 127.0.0.1; then a second fake opens on
    // `[::1]` with the same port. The kill MUST reach the server of the query.
    let script = Script::mysql(PASSWORD).rule("FROM metrics", FakeAnswer::Hang(vec![FakeColumn::bigint("n")]));
    let b = FakeMySql::start(script.clone()).await;
    let mut c = config(b.port());
    c.host = "localhost".to_owned();
    let s = MySqlSource::new(c, ResultMemoryBudget::new(1 << 30)).expect("source");
    let task = {
        let s = s.clone();
        tokio::spawn(async move { run(&s, SQL, limits(30, 10)).await })
    };
    assert!(wait_for(|| logins(&b.seen()).len() == 2, Duration::from_secs(3)).await, "{:?}", b.seen());
    if tokio::net::TcpListener::bind(("::1", 0)).await.is_err() {
        // The host has no IPv6 loopback: the case has no meaning here.
        task.abort();
        return;
    }
    let a = FakeMySql::start_at(script, &format!("[::1]:{}", b.port())).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    task.abort();
    let _ = task.await;
    assert!(s.settle_kills(Duration::from_secs(2)).await);
    let id = logins(&b.seen())[1];
    assert_eq!(b.killed(), vec![id]);
    assert!(a.killed().is_empty(), "{:?}", a.seen());
}

#[tokio::test]
async fn my12_timing_a_reset_that_hangs_gives_503_within_connect_timeout_and_clears_the_pool() {
    let fake = FakeMySql::start(Script::mysql(PASSWORD).rule("FROM metrics", rows_answer())).await;
    let mut c = config(fake.port());
    c.limits.connect_timeout = Duration::from_millis(500);
    c.limits.max_concurrent = 4;
    let s = MySqlSource::new(c, ResultMemoryBudget::new(1 << 30)).expect("source");
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..4 {
        let s = s.clone();
        set.spawn(async move { run(&s, SQL, limits(30, 1000)).await.map(|_| ()) });
    }
    while let Some(r) = set.join_next().await {
        r.expect("join").expect("query");
    }
    assert!(s.idle_connections() >= 2, "{}", s.idle_connections());
    let mut script = Script::mysql(PASSWORD).rule("FROM metrics", rows_answer());
    script.hang_reset = true;
    fake.set_script(script);
    let start = std::time::Instant::now();
    let e = run(&s, SQL, limits(30, 1000)).await.expect_err("hung reset");
    assert_eq!(e.code(), "source_unavailable");
    assert!(start.elapsed() < Duration::from_millis(900), "{:?}", start.elapsed());
    assert_eq!(s.idle_connections(), 0);
}

#[tokio::test]
async fn my01_a_database_that_no_grant_line_gives_and_a_read_of_mysql_user_fail_m1() {
    let mut script = Script::mysql(PASSWORD);
    script.schemata = vec!["information_schema".into(), "performance_schema".into(), "shop".into()];
    let fake = FakeMySql::start(script.clone()).await;
    let s = source(&fake);
    assert_eq!(s.probe().await.state, SourceState::Up);
    // A grant to the anonymous account: the database `mysql` is visible, and no line of M1 gives it.
    let mut wide = script.clone();
    wide.schemata.push("mysql".into());
    fake.set_script(wide);
    let p = s.probe().await;
    assert_eq!(p.state, SourceState::Misconfigured);
    assert!(p.detail.unwrap_or_default().starts_with("M1"));
    // The read of mysql.user passes: M1 fails.
    let mut reads = script.clone();
    reads.reads_users = true;
    fake.set_script(reads);
    let p = s.probe().await;
    assert_eq!(p.state, SourceState::Misconfigured);
    assert!(p.detail.unwrap_or_default().contains("mysql.user"));
    fake.set_script(script);
    assert_eq!(s.probe().await.state, SourceState::Up);
}

#[tokio::test]
async fn my06_a_result_of_more_than_4096_columns_gives_query_error_with_no_kill() {
    let columns: Vec<FakeColumn> = (0..5000).map(|i| FakeColumn::bigint(&format!("c{i}"))).collect();
    let answer = FakeAnswer::Rows { columns, rows: vec![] };
    let fake = FakeMySql::start(Script::mysql(PASSWORD).rule("FROM metrics", answer)).await;
    let s = source(&fake);
    let e = run(&s, SQL, limits(30, 10)).await.expect_err("too many columns");
    assert_eq!((e.code(), e.mysql_code()), ("query_error", Some(None)), "{}", e.message());
    assert!(s.settle_kills(Duration::from_secs(1)).await);
    assert!(fake.killed().is_empty());
}

/// A TCP balancer on 127.0.0.1 that sends each new connection to the next server of the list, and counts the open
/// connections.
async fn balancer(backends: Vec<u16>, open: std::sync::Arc<std::sync::atomic::AtomicUsize>) -> u16 {
    use std::sync::atomic::Ordering;
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = l.local_addr().expect("address").port();
    tokio::spawn(async move {
        let mut k = 0usize;
        while let Ok((mut c, _)) = l.accept().await {
            let b = backends[k % backends.len()];
            k += 1;
            let open = std::sync::Arc::clone(&open);
            tokio::spawn(async move {
                open.fetch_add(1, Ordering::AcqRel);
                if let Ok(mut s) = tokio::net::TcpStream::connect(("127.0.0.1", b)).await {
                    let _ = tokio::io::copy_bidirectional(&mut c, &mut s).await;
                }
                open.fetch_sub(1, Ordering::AcqRel);
            });
        }
    });
    port
}

fn executes(seen: &[Seen]) -> usize {
    seen.iter().filter(|s| matches!(s, Seen::Execute(_))).count()
}

#[tokio::test]
async fn my05_behind_a_balancer_the_kill_reaches_the_server_of_the_query() {
    let script = Script::mysql(PASSWORD).rule("FROM metrics", FakeAnswer::Hang(vec![FakeColumn::bigint("n")]));
    let a = FakeMySql::start(script.clone()).await;
    let b = FakeMySql::start(script).await;
    let open = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let port = balancer(vec![a.port(), b.port()], std::sync::Arc::clone(&open)).await;
    let mut c = config(port);
    c.limits.max_concurrent = 1;
    let s = MySqlSource::new(c, ResultMemoryBudget::new(1 << 30)).expect("source");
    // The probe takes the connection 1 (server A); the query takes the connection 2 (server B) and hangs.
    assert_eq!(s.probe().await.state, SourceState::Up);
    let task = {
        let s = s.clone();
        tokio::spawn(async move { run(&s, SQL, limits(30, 10)).await })
    };
    assert!(wait_for(|| executes(&b.seen()) == 1, Duration::from_secs(3)).await, "the query runs on B");
    task.abort();
    let _ = task.await;
    assert!(s.settle_kills(Duration::from_secs(3)).await);
    assert!(a.killed().is_empty(), "no kill reaches A: {:?}", a.killed());
    assert_eq!(b.killed().len(), 1, "B gets the kill");
    assert!(wait_for(|| s.admission_stats().in_flight == 0, Duration::from_secs(2)).await);
}

#[tokio::test]
async fn my05_the_kill_connection_closes_after_60_s_with_no_kill() {
    let script = Script::mysql(PASSWORD).rule("FROM metrics", FakeAnswer::Hang(vec![FakeColumn::bigint("n")]));
    let a = FakeMySql::start(script).await;
    let open = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let port = balancer(vec![a.port()], std::sync::Arc::clone(&open)).await;
    let s = MySqlSource::new(config(port), ResultMemoryBudget::new(1 << 30)).expect("source");
    assert_eq!(s.probe().await.state, SourceState::Up);
    let task = {
        let s = s.clone();
        tokio::spawn(async move { run(&s, SQL, limits(30, 10)).await })
    };
    assert!(wait_for(|| executes(&a.seen()) == 1, Duration::from_secs(3)).await);
    task.abort();
    let _ = task.await;
    assert!(s.settle_kills(Duration::from_secs(2)).await);
    assert_eq!(a.killed().len(), 1);
    let gone = || open.load(std::sync::atomic::Ordering::Acquire) == 0;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(!gone(), "the kill connection stays open after a kill");
    assert!(wait_for(gone, Duration::from_secs(64)).await, "the kill connection closes after 60 s with no kill");
}
