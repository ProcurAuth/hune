// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests of `RedisSource`: the setup, the state machine of 8f.13, the probe through the source on the replies of
//! the three servers (RD01), the login (RD09), the admission of 8f.11 and the real client on the fake server.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use hune_core::redis::InfoSection;

use super::*;
use crate::config::RedisAccountCheck;
use crate::redis::command::RedisCommand;
use crate::redis::fake::{FakeConn, FakeRedis, Step};
use crate::redis::fake_server::{Action, FakeServer, handler, replies, with_login};
use crate::redis::iface::{RedisErrorClass, Reply};
use crate::redis::probe::fixtures::*;
use crate::redis::testkit::{Model, Val, config, ctx, limits, prepared, random_text, values, wire_reply};
use crate::types::SubjectId;
use crate::{AnySource, ResultMemoryBudget};

/// The fake client and a count of the calls of `close_idle`.
#[derive(Clone)]
struct Counting {
    fake: FakeRedis,
    closes: Arc<AtomicUsize>,
}

impl RedisClient for Counting {
    type Conn = FakeConn;

    async fn acquire(&self) -> Result<FakeConn, RedisError> {
        self.fake.acquire().await
    }

    async fn run(
        &self,
        conn: &mut FakeConn,
        commands: &[RedisCommand],
        caps: ReplyCaps,
    ) -> Result<Vec<crate::redis::iface::Reply>, RedisError> {
        self.fake.run(conn, commands, caps).await
    }

    fn release(&self, conn: FakeConn) {
        self.fake.release(conn);
    }

    fn close_idle(&self) {
        self.closes.fetch_add(1, Ordering::SeqCst);
    }
}

const SERVERS: [&str; 3] = ["redis", "valkey", "keydb"];

fn info_fixture(server: &str) -> &'static [u8] {
    match server {
        "redis" => REDIS_INFO_SERVER,
        "valkey" => VALKEY_INFO_SERVER,
        _ => KEYDB_INFO_SERVER,
    }
}

fn user_fixture(server: &str, user: &str) -> &'static [u8] {
    match (server, user) {
        ("redis", "hune_ro") => REDIS_HUNE_RO,
        ("redis", "hune_read") => REDIS_HUNE_READ,
        ("redis", "bad_all") => REDIS_BAD_ALL,
        ("redis", "bad_nopass") => REDIS_BAD_NOPASS,
        ("redis", "bad_write") => REDIS_BAD_WRITE,
        ("redis", "bad_sel") => REDIS_BAD_SEL,
        ("valkey", "hune_ro") => VALKEY_HUNE_RO,
        ("valkey", "hune_read") => VALKEY_HUNE_READ,
        ("valkey", "bad_all") => VALKEY_BAD_ALL,
        ("valkey", "bad_nopass") => VALKEY_BAD_NOPASS,
        ("valkey", "bad_write") => VALKEY_BAD_WRITE,
        ("valkey", "bad_sel") => VALKEY_BAD_SEL,
        ("keydb", "hune_ro") => KEYDB_HUNE_RO,
        ("keydb", "hune_read") => KEYDB_HUNE_READ,
        ("keydb", "bad_all") => KEYDB_BAD_ALL,
        ("keydb", "bad_nopass") => KEYDB_BAD_NOPASS,
        ("keydb", "bad_write") => KEYDB_BAD_WRITE,
        ("keydb", "bad_sel") => KEYDB_NULL_USER,
        other => panic!("no fixture for {other:?}"),
    }
}

/// Keys for the queries of the tests.
fn model() -> Model {
    let mut m = Model::new();
    m.put("app:a", Val::Str(b"alpha".to_vec()), -1).put("cache:1", Val::Str(b"one".to_vec()), 2500);
    m
}

/// A fake client that answers the probe with the replies of a server for a user, and the queries with the model.
fn scripted(server: &'static str, user: &'static str) -> FakeRedis {
    let fake = FakeRedis::new();
    let m = model();
    fake.set_handler(move |commands| {
        Ok(commands
            .iter()
            .map(|c| match c {
                RedisCommand::Info { section: InfoSection::Server } => wire_reply(info_fixture(server)),
                RedisCommand::AclGetUser { .. } => wire_reply(user_fixture(server, user)),
                other => m.answer(other),
            })
            .collect())
    });
    fake
}

fn budget() -> ResultMemoryBudget {
    ResultMemoryBudget::new(1 << 30)
}

fn source_with(config: RedisSourceConfig, fake: &FakeRedis) -> RedisSource {
    RedisSource::with_client(config, budget(), fake.clone()).unwrap()
}

fn counting(config: RedisSourceConfig, fake: &FakeRedis) -> (RedisSource, Arc<AtomicUsize>) {
    let closes = Arc::new(AtomicUsize::new(0));
    let client = Counting { fake: fake.clone(), closes: closes.clone() };
    (RedisSource::with_client(config, budget(), client).unwrap(), closes)
}

fn query(text: &str) -> PreparedQuery {
    let (plan, t1_json) = prepared(text);
    PreparedQuery::RedisQuery { plan, t1_json }
}

const GET: &str = r#"{"get":{"keys":["app:a","cache:1"],"columns":["key","ttl_ms","value"],"value":"text"}}"#;

/// The reply of ACL GETUSER of an account that passes R1 and lists the keys `keys` with the same texts.
fn account(keys: &str) -> Reply {
    let text = |t: &str| Reply::bulk(t.as_bytes());
    Reply::Array(vec![
        text("flags"),
        Reply::Array(vec![text("on")]),
        text("commands"),
        text("-@all +info +dbsize +scan +type +pttl +getrange +acl|getuser"),
        text("keys"),
        text(keys),
        text("selectors"),
        Reply::Array(vec![]),
    ])
}

// ---- Setup ----

#[test]
fn a_new_source_is_an_unknown_redis_source_and_opens_no_connection() {
    let s = RedisSource::new(config(), budget()).unwrap();
    assert_eq!((s.kind(), s.kind().as_str()), (SourceKind::Redis, "redis"));
    assert_eq!((s.state(), s.label(), s.id().as_str()), (SourceState::Unknown, "Cache", "cache"));
    assert_eq!(s.key_lists().keys().len(), 3);
    let any = AnySource::from(s);
    assert_eq!((any.kind(), any.id().as_str(), any.label()), (SourceKind::Redis, "cache", "Cache"));
    assert!(any.last_probe().is_none());
    assert_eq!(any.admission_stats().in_flight, 0);
    assert!(any.take_advice_changes().is_empty());
    assert!(any.take_version_unsupported().is_empty());
    assert_eq!(*any.watch_state().borrow(), SourceState::Unknown);
}

#[test]
fn a_value_out_of_range_is_a_setup_error() {
    type Edit = fn(&mut RedisSourceConfig);
    let cases: [(Edit, &str); 17] = [
        (|c| c.host.clear(), "host"),
        (|c| c.port = 0, "port"),
        (|c| c.tls_mode = RedisTlsMode::VerifyFull, "ca_file"),
        (|c| c.user.clear(), "user"),
        (|c| c.user = "default".to_owned(), "user"),
        (|c| c.password.clear(), "password"),
        (|c| c.key_lists = KeyLists::new(vec![], vec![]), "keys"),
        (|c| c.limits.connect_timeout = Duration::ZERO, "connect_timeout"),
        (|c| c.limits.max_execution_time = Duration::from_millis(500), "max_execution_time"),
        (|c| c.limits.max_result_rows = 0, "max_result_rows"),
        (|c| c.limits.max_result_bytes = u64::MAX, "max_result_bytes"),
        (|c| c.max_value_bytes = 0, "max_value_bytes"),
        (|c| c.max_value_bytes = c.limits.max_result_bytes + 1, "max_value_bytes"),
        (|c| c.max_scan_steps = 0, "max_scan_steps"),
        (|c| c.scan_count = 0, "scan_count"),
        (|c| c.limits.max_concurrent = 0, "max_concurrent"),
        (|c| c.limits.max_concurrent_per_subject = Some(0), "max_concurrent_per_subject"),
    ];
    for (edit, key) in cases {
        let mut c = config();
        edit(&mut c);
        let e = RedisSource::with_client(c, budget(), FakeRedis::new()).unwrap_err();
        assert!(e.message().starts_with(key), "{key}: {}", e.message());
    }
}

#[test]
fn debug_hides_the_password() {
    let c = config();
    let password = c.password.clone();
    let s = RedisSource::new(c.clone(), budget()).unwrap();
    let text = format!("{s:?} {c:?}");
    assert!(!text.contains(&password));
}

// ---- The probe (RD01, RD09) ----

#[tokio::test]
async fn rd01_the_probe_gives_up_for_hune_ro_on_the_three_servers_and_takes_no_permit() {
    for server in SERVERS {
        let fake = scripted(server, "hune_ro");
        let s = source_with(config(), &fake);
        let p = s.probe().await;
        assert_eq!(
            (p.state, p.previous, p.detail.as_deref()),
            (SourceState::Up, SourceState::Unknown, None),
            "{server}"
        );
        assert!(p.changed());
        assert_eq!(s.state(), SourceState::Up);
        assert_eq!(s.last_probe(), Some(p));
        // INFO server, then ACL GETUSER of the configured user only, on one connection that goes back.
        assert_eq!(
            fake.seen(),
            vec![
                vec![RedisCommand::Info { section: InfoSection::Server }],
                vec![RedisCommand::AclGetUser { user: "hune_ro".to_owned() }]
            ]
        );
        assert_eq!((fake.acquired(), fake.released()), (1, 1));
        assert_eq!(s.admission_stats().in_flight, 0);
    }
}

#[tokio::test]
async fn rd01_a_deviant_user_gives_misconfigured_with_the_check_and_the_rule() {
    for server in SERVERS {
        for user in ["hune_read", "bad_all", "bad_nopass", "bad_write", "bad_sel"] {
            let fake = scripted(server, user);
            let s = source_with(config(), &fake);
            let p = s.probe().await;
            assert_eq!(p.state, SourceState::Misconfigured, "{server} {user}");
            let detail = p.detail.unwrap();
            assert!(detail.starts_with("R1: "), "{server} {user}: {detail}");
            // The reason never holds a hash of a password.
            assert!(!detail.contains("0123456789abcdef"), "{detail}");
        }
    }
    let fake = scripted("redis", "bad_all");
    let s = source_with(config(), &fake);
    assert_eq!(s.probe().await.detail.as_deref(), Some("R1: +@all"));
}

#[tokio::test]
async fn rd01_r0_refuses_an_old_version_and_a_mode_other_than_standalone() {
    let fake = scripted("redis", "hune_ro");
    fake.push_replies(vec![Reply::bulk(b"# Server\r\nredis_version:6.0.9\r\nredis_mode:standalone\r\n")]);
    let s = source_with(config(), &fake);
    let p = s.probe().await;
    assert_eq!(
        (p.state, p.detail.as_deref()),
        (SourceState::Misconfigured, Some("R0: redis_version 6.0.9 is below 6.2.0"))
    );
    assert_eq!(fake.seen().len(), 1, "R1 does not run after a failure of R0");
    fake.push_replies(vec![Reply::bulk(b"# Server\r\nredis_version:7.2.4\r\nredis_mode:cluster\r\n")]);
    let p = s.probe().await;
    assert_eq!(p.detail.as_deref(), Some("R0: the mode of the server is cluster"));
    // The source never writes `source.version_unsupported`.
    assert!(s.take_version_unsupported().is_empty());
}

#[tokio::test]
async fn rd01_account_check_none_sends_no_acl_getuser() {
    let mut c = config();
    c.account_check = RedisAccountCheck::None;
    let fake = scripted("redis", "bad_all");
    let s = source_with(c, &fake);
    assert_eq!(s.probe().await.state, SourceState::Up);
    assert!(fake.seen().iter().flatten().all(|c| !matches!(c, RedisCommand::AclGetUser { .. })));
    assert!(s.take_advice_changes().is_empty());
}

#[tokio::test]
async fn rd01_the_advice_a1_comes_one_time_for_each_change() {
    // The account lists `app:*` and `cache:*`: the pattern `hb:a` of the block is the advice.
    let fake = scripted("valkey", "hune_ro");
    let s = source_with(config(), &fake);
    assert_eq!(s.probe().await.state, SourceState::Up);
    let first = s.take_advice_changes();
    assert_eq!(first.len(), 1);
    assert_eq!((first[0].check, first[0].names.as_slice()), ("A1", &["hb:a".to_owned()][..]));
    // The same advice at the next probe gives no line.
    s.probe().await;
    assert!(s.take_advice_changes().is_empty());
    // An account with each pattern ends the advice, and the same advice later is a new change.
    fake.push_replies(vec![wire_reply(VALKEY_INFO_SERVER)]).push_replies(vec![account("~app:* ~cache:* ~hb:a")]);
    assert_eq!(s.probe().await.state, SourceState::Up);
    assert!(s.take_advice_changes().is_empty());
    s.probe().await;
    assert_eq!(s.take_advice_changes().len(), 1);
    // A probe that fails keeps the advice of the last probe that read it.
    fake.push_acquire_error(RedisError::network("cut"));
    assert_eq!(s.probe().await.state, SourceState::Down);
    s.probe().await;
    assert!(s.take_advice_changes().is_empty());
}

#[tokio::test]
async fn rd09_a_failed_login_a_redirect_and_a_certificate_fault_give_misconfigured() {
    let cases = [
        (RedisError::new(RedisErrorClass::Auth, "login"), "The Redis server refused the login."),
        (RedisError::from_reply_prefix(Some("WRONGPASS".to_owned())), "The Redis server refused the login."),
        (
            RedisError::new(RedisErrorClass::Certificate, "cert"),
            "The certificate of the Redis server failed the check.",
        ),
    ];
    for (error, reason) in cases {
        let fake = scripted("redis", "hune_ro");
        fake.push_acquire_error(error);
        let s = source_with(config(), &fake);
        let p = s.probe().await;
        assert_eq!((p.state, p.detail.as_deref()), (SourceState::Misconfigured, Some(reason)));
        assert!(fake.seen().is_empty(), "no command before the login");
    }
    let fake = scripted("redis", "hune_ro");
    fake.push_replies(vec![Reply::error("MOVED")]);
    let p = source_with(config(), &fake).probe().await;
    assert_eq!(p.state, SourceState::Misconfigured);
    assert!(p.detail.unwrap().contains("another host"));
    // NOPERM on INFO: the account cannot run the probe.
    let fake = scripted("redis", "hune_ro");
    fake.push_replies(vec![Reply::error("NOPERM")]);
    let p = source_with(config(), &fake).probe().await;
    assert_eq!(p.detail.as_deref(), Some("R0: the account cannot run INFO"));
}

// ---- The state machine (8f.13) ----

#[tokio::test]
async fn a_misconfigured_source_sends_nothing_closes_its_idle_connections_and_leaves_the_state_by_a_probe_only() {
    let fake = scripted("redis", "bad_write");
    let (s, closes) = counting(config(), &fake);
    assert_eq!(s.probe().await.state, SourceState::Misconfigured);
    assert_eq!(closes.load(Ordering::SeqCst), 1, "the pool closes its idle connections at the change");
    let before = fake.seen().len();
    let e = s.query(query(GET), limits(100, 1 << 20), ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("source_misconfigured", 502));
    assert!(!e.message().contains("+set") && !e.message().contains("R1"), "the reason stays in the log line");
    assert_eq!(fake.seen().len(), before, "nothing goes to the server");
    // A fault of the link keeps `misconfigured`: only a probe that passes leaves the state.
    fake.push_acquire_error(RedisError::network("cut"));
    let p = s.probe().await;
    assert_eq!(p.state, SourceState::Misconfigured);
    assert!(p.detail.unwrap().contains("stays misconfigured"));
    fake.push_replies(vec![wire_reply(REDIS_INFO_SERVER)]).push_replies(vec![wire_reply(REDIS_HUNE_RO)]);
    assert_eq!(s.probe().await.state, SourceState::Up);
    // The source is `up` again: a query reaches the server.
    let f = s.query(query(GET), limits(100, 1 << 20), ctx()).await.unwrap();
    assert_eq!(values(&f), serde_json::json!([["app:a", "cache:1"], [null, 2500], ["alpha", "one"]]));
}

/// A query that ends after the change to `misconfigured` never gives its connection back: the pool refuses a
/// connection of an older generation (8f.10, L1-06). Before the fix the next probe reused it, with no login and no
/// check of the certificate.
#[tokio::test]
async fn a_query_that_ends_after_the_change_to_misconfigured_does_not_give_its_connection_back() {
    let fake = scripted("redis", "hune_ro");
    let s = source_with(config(), &fake);
    assert_eq!(s.probe().await.state, SourceState::Up);
    let released = fake.released();
    // Query A: a slow DBSIZE.
    fake.push(Step::replies(vec![Reply::Integer(5)]).after(Duration::from_millis(300)));
    let a = tokio::spawn({
        let s = s.clone();
        async move { s.query(query(r#"{"dbsize":{}}"#), limits(100, 1 << 20), ctx()).await }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    // Query B: the login fails, and the source becomes misconfigured while A runs.
    fake.push_acquire_error(RedisError::new(RedisErrorClass::Auth, "login"));
    let e = s.query(query(r#"{"dbsize":{}}"#), limits(100, 1 << 20), ctx()).await.unwrap_err();
    assert_eq!(e.code(), "source_misconfigured");
    // A ends with its frame, and its connection is closed, not released.
    let closed = fake.closed();
    assert!(a.await.unwrap().is_ok());
    assert_eq!(fake.released(), released, "the connection of A went back to the pool");
    assert_eq!(fake.closed(), closed + 1);
}

#[tokio::test]
async fn a_query_on_an_unknown_source_waits_for_the_first_probe() {
    let fake = scripted("keydb", "hune_ro");
    let s = source_with(config(), &fake);
    let c = ctx();
    let wait = c.queue_wait.clone();
    let f = s.query(query(GET), limits(100, 1 << 20), c).await.unwrap();
    assert_eq!(f.rows, 2);
    assert_eq!(s.state(), SourceState::Up);
    let names: Vec<Vec<&str>> = fake.seen().iter().map(|p| p.iter().map(RedisCommand::name).collect()).collect();
    assert_eq!(names[..2], [vec!["INFO"], vec!["ACL GETUSER"]]);
    assert!(wait.get().is_some_and(|w| w < Duration::from_secs(5)));
    // A first probe that fails a check stops the query at once.
    let fake = scripted("keydb", "bad_all");
    let s = source_with(config(), &fake);
    let e = s.query(query(GET), limits(100, 1 << 20), ctx()).await.unwrap_err();
    assert_eq!(e.code(), "source_misconfigured");
    assert_eq!(fake.seen().len(), 2);
}

#[tokio::test]
async fn the_wait_for_the_first_probe_ends_at_queue_wait() {
    let mut c = config();
    c.limits.queue_wait = Duration::from_millis(150);
    let fake = scripted("redis", "hune_ro");
    fake.push(Step::replies(vec![wire_reply(REDIS_INFO_SERVER)]).after(Duration::from_secs(5)));
    let s = source_with(c, &fake);
    let started = std::time::Instant::now();
    let e = s.query(query(GET), limits(100, 1 << 20), ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("source_busy", 503));
    assert!(started.elapsed() < Duration::from_secs(3));
    assert_eq!(s.state(), SourceState::Unknown);
}

#[tokio::test]
async fn a_fault_of_the_link_gives_down_and_a_passing_probe_gives_up_again() {
    let fake = scripted("redis", "hune_ro");
    fake.push_acquire_error(RedisError::network("refused"));
    let s = source_with(config(), &fake);
    let p = s.probe().await;
    assert_eq!(p.state, SourceState::Down);
    assert!(p.detail.unwrap().starts_with("The probe did not get a good answer"));
    // A source that passed no probe sends nothing.
    let e = s.query(query(GET), limits(100, 1 << 20), ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.retryable()), ("source_unavailable", true));
    assert!(fake.seen().is_empty());
    assert_eq!(s.probe().await.state, SourceState::Up);
    // A query that gets `source_unavailable` sets `down`, and a query that succeeds sets `up` again.
    fake.push_error(RedisError::network("reset"));
    assert_eq!(s.query(query(GET), limits(100, 1 << 20), ctx()).await.unwrap_err().code(), "source_unavailable");
    assert_eq!(s.state(), SourceState::Down);
    assert!(s.query(query(GET), limits(100, 1 << 20), ctx()).await.is_ok());
    assert_eq!(s.state(), SourceState::Up);
    // After a probe that failed, a query that succeeds keeps `down`: only a probe that passes gives `up`.
    fake.push_acquire_error(RedisError::network("refused"));
    assert_eq!(s.probe().await.state, SourceState::Down);
    assert!(s.query(query(GET), limits(100, 1 << 20), ctx()).await.is_ok());
    assert_eq!(s.state(), SourceState::Down);
    assert_eq!(s.probe().await.state, SourceState::Up);
}

#[tokio::test]
async fn a_query_that_meets_moved_sets_misconfigured_and_keeps_the_reason() {
    let fake = scripted("redis", "hune_ro");
    let (s, closes) = counting(config(), &fake);
    assert_eq!(s.probe().await.state, SourceState::Up);
    fake.push_replies(vec![Reply::error("MOVED"), Reply::Integer(1), Reply::Integer(1), Reply::Integer(1)]);
    let e = s.query(query(GET), limits(100, 1 << 20), ctx()).await.unwrap_err();
    assert_eq!(e.code(), "source_misconfigured");
    assert_eq!(s.state(), SourceState::Misconfigured);
    assert!(s.last_probe().unwrap().detail.unwrap().contains("another host"));
    assert_eq!(closes.load(Ordering::SeqCst), 1);
    // The next query sends nothing.
    let before = fake.seen().len();
    assert_eq!(s.query(query(GET), limits(100, 1 << 20), ctx()).await.unwrap_err().code(), "source_misconfigured");
    assert_eq!(fake.seen().len(), before);
}

/// At each change of the state, the watcher of the server reads the reason in `last_probe` for its log line. The
/// source writes `last_probe` before it changes the state (L1-07, L3-04): before the fix the watcher could read the
/// last probe of the earlier state, and log a fallback text in place of "R1: +@all".
#[tokio::test]
async fn the_reason_is_in_last_probe_at_the_change_of_the_state() {
    let seen = |s: &RedisSource| s.inner.seen_at_change.lock().unwrap().clone();
    // A probe that fails R1.
    let fake = scripted("redis", "bad_all");
    let s = source_with(config(), &fake);
    s.probe().await;
    assert_eq!(seen(&s), [(SourceState::Misconfigured, Some("R1: +@all".to_owned()))]);
    // A query that meets MOVED, on an `up` source.
    let fake = scripted("redis", "hune_ro");
    let s = source_with(config(), &fake);
    assert_eq!(s.probe().await.state, SourceState::Up);
    fake.push_replies(vec![Reply::error("MOVED"), Reply::Integer(1), Reply::Integer(1), Reply::Integer(1)]);
    s.query(query(GET), limits(100, 1 << 20), ctx()).await.unwrap_err();
    let changes = seen(&s);
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0], (SourceState::Up, None));
    assert_eq!(changes[1].0, SourceState::Misconfigured);
    assert!(changes[1].1.as_deref().is_some_and(|d| d.contains("another host")), "{changes:?}");
    // A fault of the link: the reason of `down`.
    let fake = scripted("redis", "hune_ro");
    fake.push_acquire_error(RedisError::network("cut"));
    let s = source_with(config(), &fake);
    s.probe().await;
    let changes = seen(&s);
    assert_eq!(changes[0].0, SourceState::Down);
    assert!(changes[0].1.as_deref().is_some_and(|d| d.contains("cut")), "{changes:?}");
}

/// L1-01 end to end: a probe whose ACL GETUSER gives an error reply other than the four prefixes of `down`, or a
/// reply that the check cannot read, gives the state `misconfigured` with the reason of R1, not `down`. The
/// queries then send nothing.
#[tokio::test]
async fn an_error_reply_or_an_unreadable_reply_of_acl_getuser_gives_misconfigured_through_the_source() {
    for acl in [
        Reply::error("ERR"),
        Reply::Error(None),
        Reply::bulk(b"flags"),
        Reply::Array(vec![Reply::bulk(b"flags")]),
        Reply::Integer(7),
    ] {
        let fake = FakeRedis::new();
        fake.push_replies(vec![wire_reply(REDIS_INFO_SERVER)]).push_replies(vec![acl.clone()]);
        let s = source_with(config(), &fake);
        let p = s.probe().await;
        assert_eq!(
            (p.state, p.detail.as_deref()),
            (SourceState::Misconfigured, Some("R1: the rules of the account cannot be read")),
            "{acl:?}"
        );
        let before = fake.seen().len();
        assert_eq!(s.query(query(GET), limits(100, 1 << 20), ctx()).await.unwrap_err().code(), "source_misconfigured");
        assert_eq!(fake.seen().len(), before);
    }
    // The same for INFO: the reason of R0.
    let fake = FakeRedis::new();
    fake.push_replies(vec![Reply::error("ERR")]);
    let p = source_with(config(), &fake).probe().await;
    assert_eq!(
        (p.state, p.detail.as_deref()),
        (SourceState::Misconfigured, Some("R0: the reply of INFO cannot be read"))
    );
}

#[tokio::test]
async fn a_query_of_another_kind_and_a_ceiling_of_zero_fail_before_a_command() {
    let fake = scripted("redis", "hune_ro");
    let s = source_with(config(), &fake);
    s.probe().await;
    let before = fake.seen().len();
    let other = PreparedQuery::PostgresSql { sql: "select 1".to_owned() };
    assert_eq!(s.query(other, limits(100, 1 << 20), ctx()).await.unwrap_err().code(), "source_bad_response");
    let e = s.query(query(GET), limits(0, 1 << 20), ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.ceiling(), e.ceiling_limit()), ("ceiling_exceeded", Some("max_rows"), Some(0)));
    let mut l = limits(100, 1 << 20);
    l.max_execution_time = Duration::ZERO;
    let e = s.query(query(GET), l, ctx()).await.unwrap_err();
    assert_eq!((e.http_status(), e.ceiling(), e.ceiling_limit()), (403, Some("max_duration"), Some(0)));
    assert_eq!(fake.seen().len(), before);
}

// ---- The admission (8f.11) and the deadline (8f.8) ----

#[tokio::test]
async fn the_admission_limits_the_queries_reserves_twice_max_result_bytes_and_a_dropped_query_gives_all_back() {
    let mut c = config();
    c.limits.max_concurrent = 1;
    c.limits.queue_wait = Duration::from_millis(150);
    let fake = scripted("redis", "hune_ro");
    let s = source_with(c.clone(), &fake);
    s.probe().await;
    // The first query waits at the server. The second gets `source_busy` after `queue_wait`.
    fake.push(Step::replies(vec![Reply::Integer(1)]).after(Duration::from_secs(10)));
    let first = {
        let s = s.clone();
        tokio::spawn(async move { s.query(query(r#"{"dbsize":{}}"#), limits(100, 1 << 20), ctx()).await })
    };
    for _ in 0..100 {
        if s.admission_stats().in_flight == 1 && fake.seen().len() == 3 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(s.admission_stats().in_flight, 1);
    assert_eq!(s.admission_stats().memory_in_use, 2 * c.limits.max_result_bytes);
    let e = s.query(query(GET), limits(100, 1 << 20), ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status(), e.retry_after_secs()), ("source_busy", 503, Some(1)));
    // The client leaves: the future drops, the connection closes, and the permits and the memory come back.
    first.abort();
    let _ = first.await;
    assert_eq!((s.admission_stats().in_flight, s.admission_stats().memory_in_use), (0, 0));
    assert_eq!(fake.closed(), 1);
    assert_eq!(fake.released(), 1, "only the connection of the probe went back");
}

#[tokio::test]
async fn the_limit_of_one_subject_and_a_budget_too_small() {
    let mut c = config();
    c.limits.max_concurrent_per_subject = Some(1);
    c.limits.queue_wait = Duration::from_millis(100);
    let fake = scripted("redis", "hune_ro");
    let s = source_with(c.clone(), &fake);
    s.probe().await;
    fake.push(Step::replies(vec![Reply::Integer(1)]).after(Duration::from_secs(10)));
    let subject = |name: &str| {
        let mut x = ctx();
        x.subject = SubjectId::new(name);
        x
    };
    let first = {
        let s = s.clone();
        let x = subject("user:a");
        tokio::spawn(async move { s.query(query(r#"{"dbsize":{}}"#), limits(100, 1 << 20), x).await })
    };
    for _ in 0..100 {
        if s.admission_stats().in_flight == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(s.query(query(GET), limits(100, 1 << 20), subject("user:a")).await.unwrap_err().code(), "source_busy");
    assert!(s.query(query(GET), limits(100, 1 << 20), subject("user:b")).await.is_ok());
    first.abort();
    let _ = first.await;
    // A budget that cannot hold `2 × max_result_bytes` refuses each query.
    let small =
        RedisSource::with_client(c.clone(), ResultMemoryBudget::new(c.limits.max_result_bytes), fake.clone()).unwrap();
    small.probe().await;
    assert_eq!(small.query(query(GET), limits(100, 1 << 20), ctx()).await.unwrap_err().code(), "source_busy");
}

#[tokio::test]
async fn rd06_the_deadline_through_the_source_gives_query_timeout_and_gives_the_permits_back() {
    let fake = scripted("redis", "hune_ro");
    let s = source_with(config(), &fake);
    s.probe().await;
    fake.push(Step::replies(vec![Reply::Integer(1)]).after(Duration::from_secs(10)));
    let mut l = limits(100, 1 << 20);
    l.max_execution_time = Duration::from_millis(200);
    let e = s.query(query(r#"{"dbsize":{}}"#), l, ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("query_timeout", 504));
    assert_eq!(s.admission_stats().in_flight, 0);
    // A timeout does not change the state.
    assert_eq!(s.state(), SourceState::Up);
    assert_eq!(fake.closed(), 1);
}

// ---- The real client through the source (RD09, RD12) ----

/// A fake server that logs in `hune_ro` with the password and answers as Redis 8.12.
async fn redis_like(password: &str) -> FakeServer {
    FakeServer::start(with_login(
        "hune_ro",
        password,
        handler(|r| match r.name().as_str() {
            "INFO" => Action::Reply(REDIS_INFO_SERVER.to_vec()),
            "ACL" => Action::Reply(REDIS_HUNE_RO.to_vec()),
            "DBSIZE" => Action::Reply(replies::integer(42)),
            _ => Action::Reply(replies::error("ERR unknown command")),
        }),
    ))
    .await
}

#[tokio::test]
async fn rd12_the_real_client_runs_the_probe_and_a_query_through_the_source() {
    let password = random_text();
    let server = redis_like(&password).await;
    let mut c = config();
    c.port = server.port();
    c.password = password.clone();
    let s = RedisSource::new(c.clone(), budget()).unwrap();
    assert_eq!(s.probe().await.state, SourceState::Up);
    let f = s.query(query(r#"{"dbsize":{}}"#), limits(100, 1 << 20), ctx()).await.unwrap();
    assert_eq!(values(&f), serde_json::json!([[42]]));
    // The probe and the query share the pool: one connection serves both.
    assert_eq!(server.connections(), 1);
    let names: Vec<String> = server.requests().iter().map(|r| r.name()).collect();
    assert_eq!(names, ["AUTH", "INFO", "ACL", "DBSIZE"]);
    // A wrong password gives `misconfigured`, and the queries send nothing.
    c.password = random_text();
    let s = RedisSource::new(c, budget()).unwrap();
    let p = s.probe().await;
    assert_eq!(
        (p.state, p.detail.as_deref()),
        (SourceState::Misconfigured, Some("The Redis server refused the login."))
    );
    let before = server.requests().len();
    assert_eq!(
        s.query(query(r#"{"dbsize":{}}"#), limits(100, 1 << 20), ctx()).await.unwrap_err().code(),
        "source_misconfigured"
    );
    assert_eq!(server.requests().len(), before);
}

/// `-ERR max number of clients reached` and a close at the login of a new connection give `503 source_unavailable`
/// and the state `down`, and the next query that gets a connection succeeds (8f.4, L2-10). Before the fix the
/// login gave `misconfigured`, which stays until a probe passes, for all the users of the source.
#[tokio::test]
async fn a_login_refused_at_maxclients_gives_down_and_the_next_query_succeeds() {
    let password = random_text();
    let inner = with_login(
        "hune_ro",
        &password,
        handler(|r| match r.name().as_str() {
            "INFO" => Action::Reply(REDIS_INFO_SERVER.to_vec()),
            "ACL" => Action::Reply(REDIS_HUNE_RO.to_vec()),
            "DBSIZE" => Action::Reply(replies::integer(42)),
            _ => Action::Reply(replies::error("ERR unknown command")),
        }),
    );
    let server = FakeServer::start(handler(move |r| {
        if r.is("AUTH") && r.connection == 1 {
            Action::ReplyAndClose(replies::error("ERR max number of clients reached"))
        } else {
            inner(r)
        }
    }))
    .await;
    let mut c = config();
    c.port = server.port();
    c.password = password;
    let s = RedisSource::new(c, budget()).unwrap();
    assert_eq!(s.probe().await.state, SourceState::Up);
    // The server closes the idle connection: the next query opens the connection 1.
    server.close_connections();
    assert!(server.wait_closed(1).await);
    tokio::time::sleep(Duration::from_millis(50)).await;
    let e = s.query(query(r#"{"dbsize":{}}"#), limits(100, 1 << 20), ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.retryable()), ("source_unavailable", true));
    assert_eq!(s.state(), SourceState::Down);
    let f = s.query(query(r#"{"dbsize":{}}"#), limits(100, 1 << 20), ctx()).await.unwrap();
    assert_eq!(values(&f), serde_json::json!([[42]]));
    assert_eq!(s.state(), SourceState::Up);
    assert_eq!(server.connections(), 3);
}

/// A connection whose pipeline ended with each reply read in full goes back to the pool, also after an error reply
/// of the server or a fault of the frame (8f.8, L2-09). Before the fix each failed query closed a clean connection:
/// 200 queries that meet WRONGTYPE opened 200 connections, each with TLS and the login.
#[tokio::test]
async fn failed_queries_keep_their_clean_connection() {
    let password = random_text();
    let server = FakeServer::start(with_login(
        "hune_ro",
        &password,
        handler(|r| match r.name().as_str() {
            "INFO" => Action::Reply(REDIS_INFO_SERVER.to_vec()),
            "ACL" => Action::Reply(REDIS_HUNE_RO.to_vec()),
            "HSCAN" => {
                Action::Reply(replies::error("WRONGTYPE Operation against a key holding the wrong kind of value"))
            }
            // A set member that is not UTF-8: a fault of the frame after the whole reply.
            "SSCAN" => Action::Reply(replies::scan("0", &[b"\xff"])),
            _ => Action::Reply(replies::error("ERR unknown command")),
        }),
    ))
    .await;
    let mut c = config();
    c.port = server.port();
    c.password = password;
    c.limits.max_concurrent = 1;
    let s = RedisSource::new(c, budget()).unwrap();
    assert_eq!(s.probe().await.state, SourceState::Up);
    for i in 0..200 {
        let (q, code) = if i % 2 == 0 {
            (r#"{"hash":{"key":"app:h","limit":10,"value":"text"}}"#, "query_error")
        } else {
            (r#"{"set":{"key":"app:s","limit":10,"value":"text"}}"#, "query_error")
        };
        let e = s.query(query(q), limits(100, 1 << 20), ctx()).await.unwrap_err();
        assert_eq!(e.code(), code, "query {i}");
    }
    assert_eq!(server.connections(), 1, "one connection served the probe and the 200 queries");
    assert_eq!(server.requests_named("AUTH").len(), 1);
    assert_eq!(s.state(), SourceState::Up);
}

/// The rate of new connections through the source (8f.10, L2-09): with `max_concurrent` 1, a query that needs a
/// second new connection in the same second waits `queue_wait`, and then gets `503 source_busy`. The state does
/// not change, and a query after the second succeeds.
#[tokio::test]
async fn a_query_past_the_rate_of_new_connections_gets_source_busy() {
    let password = random_text();
    let server = FakeServer::start(with_login(
        "hune_ro",
        &password,
        handler(|r| match r.name().as_str() {
            "INFO" => Action::Reply(REDIS_INFO_SERVER.to_vec()),
            "ACL" => Action::Reply(REDIS_HUNE_RO.to_vec()),
            "DBSIZE" => Action::Reply(replies::integer(42)),
            "TYPE" => Action::Reply(replies::simple("string")),
            // Above max_value_bytes: the cap stops the reply, and the connection closes.
            "GETRANGE" => Action::Reply(replies::bulk(&[b'v'; 2_000])),
            _ => Action::Reply(replies::error("ERR unknown command")),
        }),
    ))
    .await;
    let mut c = config();
    c.port = server.port();
    c.password = password;
    c.limits.max_concurrent = 1;
    c.limits.queue_wait = Duration::from_millis(300);
    let s = RedisSource::new(c, budget()).unwrap();
    assert_eq!(s.probe().await.state, SourceState::Up);
    let get = r#"{"get":{"keys":["app:a"],"columns":["value"],"value":"text"}}"#;
    let e = s.query(query(get), limits(100, 1 << 20), ctx()).await.unwrap_err();
    assert_eq!(e.limit_name(), Some("max_value_bytes"));
    let e = s.query(query(r#"{"dbsize":{}}"#), limits(100, 1 << 20), ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("source_busy", 503));
    assert_eq!(s.state(), SourceState::Up);
    assert_eq!(server.connections(), 1);
    tokio::time::sleep(Duration::from_millis(1_100)).await;
    let f = s.query(query(r#"{"dbsize":{}}"#), limits(100, 1 << 20), ctx()).await.unwrap();
    assert_eq!(values(&f), serde_json::json!([[42]]));
    assert_eq!(server.connections(), 2);
}

#[tokio::test]
async fn rd11_a_stopped_server_gives_down_and_a_retryable_source_unavailable() {
    // A port with no server: the connection is refused.
    let port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let mut c = config();
    c.port = port;
    let s = RedisSource::new(c, budget()).unwrap();
    let p = s.probe().await;
    assert_eq!(p.state, SourceState::Down);
    let e = s.query(query(r#"{"dbsize":{}}"#), limits(100, 1 << 20), ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.retryable()), ("source_unavailable", true));
}

// ---- A probe in flight across a change to misconfigured (V-01) ----

/// A probe that started before a change to `misconfigured` and passes on its old connection does not set `up`:
/// its result is dropped, and the state stays `misconfigured` until a probe that started after the change passes.
#[tokio::test]
async fn v_probe_in_flight_across_misconfigured_sets_up() {
    let fake = scripted("redis", "hune_ro");
    let s = source_with(config(), &fake);
    assert_eq!(s.probe().await.state, SourceState::Up);
    // The next probe: a slow INFO.
    fake.push(Step::replies(vec![wire_reply(REDIS_INFO_SERVER)]).after(Duration::from_millis(300)));
    let p = tokio::spawn({
        let s = s.clone();
        async move { s.probe().await }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    fake.push_acquire_error(RedisError::new(RedisErrorClass::Auth, "login"));
    let e = s.query(query(GET), limits(100, 1 << 20), ctx()).await.unwrap_err();
    assert_eq!(e.code(), "source_misconfigured");
    assert_eq!(s.state(), SourceState::Misconfigured);
    p.await.unwrap();
    assert_eq!(s.state(), SourceState::Misconfigured, "the old probe moved the source out of misconfigured");
    // The queries still send nothing.
    let before = fake.seen().len();
    let e = s.query(query(GET), limits(100, 1 << 20), ctx()).await.unwrap_err();
    assert_eq!((e.code(), fake.seen().len()), ("source_misconfigured", before));
    assert!(s.last_probe().unwrap().detail.is_some_and(|d| d.contains("refused the login")));
    // A probe that starts after the change and passes moves the source out of misconfigured.
    assert_eq!(s.probe().await.state, SourceState::Up);
    assert_eq!(s.state(), SourceState::Up);
}

/// A probe that started on an `up` source and passes after a query got `source_unavailable` does not set `up`: its
/// answer is older than the failure. The state stays `down` until a probe that started after the failure passes (RD11).
#[tokio::test]
async fn v_probe_that_passes_after_a_failed_query_leaves_down() {
    let fake = scripted("redis", "hune_ro");
    let s = source_with(config(), &fake);
    assert_eq!(s.probe().await.state, SourceState::Up);
    // The next probe: a slow INFO that passes.
    fake.push(Step::replies(vec![wire_reply(REDIS_INFO_SERVER)]).after(Duration::from_millis(300)));
    let p = tokio::spawn({
        let s = s.clone();
        async move { s.probe().await }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    fake.push_error(RedisError::network("reset"));
    let e = s.query(query(GET), limits(100, 1 << 20), ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.retryable()), ("source_unavailable", true));
    assert_eq!(s.state(), SourceState::Down);
    p.await.unwrap();
    assert_eq!(s.state(), SourceState::Down, "an older probe moved the source from down to up");
    // A probe that starts after the failure and passes sets `up`.
    assert_eq!(s.probe().await.state, SourceState::Up);
    assert_eq!(s.state(), SourceState::Up);
}

/// A probe that started on an `up` source and ends with a fault does not replace the state `misconfigured` that a
/// query set meanwhile.
#[tokio::test]
async fn v_probe_fault_in_flight_overwrites_misconfigured_with_down() {
    let fake = scripted("redis", "hune_ro");
    let s = source_with(config(), &fake);
    assert_eq!(s.probe().await.state, SourceState::Up);
    fake.push(Step::error(RedisError::network("cut")).after(Duration::from_millis(300)));
    let p = tokio::spawn({
        let s = s.clone();
        async move { s.probe().await }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    fake.push_acquire_error(RedisError::new(RedisErrorClass::Auth, "login"));
    let e = s.query(query(GET), limits(100, 1 << 20), ctx()).await.unwrap_err();
    assert_eq!(e.code(), "source_misconfigured");
    p.await.unwrap();
    assert_eq!(s.state(), SourceState::Misconfigured, "a probe with a fault replaced misconfigured");
    assert!(s.last_probe().unwrap().detail.is_some_and(|d| d.contains("refused the login")));
}
