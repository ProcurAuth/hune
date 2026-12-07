// SPDX-License-Identifier: MIT OR Apache-2.0
//! The container cases RD01 to RD18 of 16.9r that call the client of `hune-source` directly, on a real Redis server,
//! a real Valkey server and a real KeyDB server.
//!
//! Each test is `#[ignore]`: `tests/ci/redissource.sh` starts the servers, applies the fixture, sets the variables
//! `HUNE_TEST_RDS_*` and runs these tests with `--include-ignored`, once for each server. The cases that stop the
//! server or kill a process are in the crate `hune` (`crates/hune/tests/redissource_*.rs`), and the cases of the
//! server path are in `crates/hune/src/server/tests/redis_real.rs`.
//!
//! Most tests go through the proxy of the tests on the port with no TLS: the proxy records each command, and the
//! check of RD17 runs at the end of each of them. The tests RD03 and RD15 write keys as the administrator; they take
//! the lock of `rds::exclusive`, and the tests that count keys take `rds::shared`.
//!
//! A test cannot set a variable in its own process (`set_var` is `unsafe`, and the crate forbids `unsafe`). The test
//! of RD10 for the environment starts this test binary again with the variables set (the pattern of
//! `mongosource_hello.rs`).

mod rds;

use std::time::{Duration, Instant};

use hune_core::error::ErrorCode;
use hune_core::redis::grammar::KEY_REFUSED_REASON;
use hune_core::redis::{RedisExpandError, SaveContext, save_checks};
use hune_core::sql::{RequestValues, SqlUse, TextValueType, VariableDef};
use hune_source::{RedisAccountCheck, SourceError, SourceState};
use rds::proxy::Proxy;
use rds::*;

const IGNORE: &str = "needs a server: run tests/ci/redissource.sh";

/// A source of `hune_ro` behind a new proxy, with a passed probe.
async fn proxied() -> (Proxy, hune_source::RedisSource, hune_source::RedisSourceConfig) {
    proxied_with(|_| {}).await
}

async fn proxied_with(
    edit: impl FnOnce(&mut hune_source::RedisSourceConfig),
) -> (Proxy, hune_source::RedisSource, hune_source::RedisSourceConfig) {
    let proxy = Proxy::start(plain_port()).await;
    let mut config = plain_config(proxy.port());
    edit(&mut config);
    let source = up_source(config.clone()).await;
    (proxy, source, config)
}

// ---- The golden file (RD04, RD05, RD07, RD18) ----

const GOLDEN: &str = include_str!("../../../tests/golden/redis/server.json");

fn golden() -> Vec<serde_json::Value> {
    let doc: serde_json::Value = serde_json::from_str(GOLDEN).expect("the golden file is JSON");
    doc["cases"].as_array().expect("cases").clone()
}

/// Runs the queries of the golden file that belong to a case, and compares each frame with its golden form. A case
/// with the member `columns` compares the columns only (RD02).
async fn check_golden(source: &hune_source::RedisSource, config: &hune_source::RedisSourceConfig, case: &str) -> usize {
    let mut n = 0;
    let mut bad = Vec::new();
    for c in golden().iter().filter(|c| c["case"] == case) {
        let name = c["name"].as_str().expect("name");
        let f = ok(source, config, &c["query"].to_string()).await;
        let got = golden_form(&f);
        let want = if c.get("columns").is_some() { &c["columns"] } else { &c["expect"] };
        let got = if c.get("columns").is_some() { got["columns"].clone() } else { got };
        if &got != want {
            println!("GOLDEN-ACTUAL {name} {got}");
            bad.push(name.to_owned());
        }
        n += 1;
    }
    assert!(n > 0, "the golden file has no case {case}");
    assert!(bad.is_empty(), "{}: the golden cases {bad:?} differ (see the lines GOLDEN-ACTUAL)", server());
    n
}

// ---- RD01 ----

/// The first rule of R1 (8f.13) that a reason names, from its text.
fn rule_of(text: &str) -> u8 {
    match text {
        "the user does not exist" => 1,
        "nopass" | "allkeys" | "allcommands" | "the user is off" => 2,
        "a selector of the user" => 5,
        t if t.starts_with('+') => 3,
        _ => 4,
    }
}

/// The texts of the rule that the reason of a deviant user can name on this server.
fn marks_of(user: &str) -> Vec<&'static str> {
    let keydb = is_keydb();
    match user {
        "hune_bad_all" if keydb => vec!["allkeys", "allcommands"],
        "hune_bad_all" => vec!["+@all"],
        "hune_bad_nopass" => vec!["nopass"],
        "hune_bad_write" => vec!["+set"],
        "hune_bad_keys" if keydb => vec!["allkeys"],
        "hune_bad_keys" => vec!["~*"],
        "hune_bad_glob" if keydb => vec!["**"],
        "hune_bad_glob" => vec!["~**"],
        "hune_bad_extra" if keydb => vec!["outside:*"],
        "hune_bad_extra" => vec!["~outside:*"],
        "hune_bad_read" => vec!["+@read"],
        "hune_bad_wkeys" => vec!["%W~app:*"],
        "hune_bad_sel" => vec!["a selector of the user"],
        other => panic!("the deviant user {other} is not known"),
    }
}

/// RD01: the probe. The user `hune_ro` gives `up`. Each deviant user gives `misconfigured`, and the reason (the field
/// `reason` of the log line `source.misconfigured`) names the check R1 and the first rule that fails, which is the rule
/// of the variable `HUNE_TEST_RDS_BAD_USERS` for this server. A user with the rule `%RW~` gives `up` (8f.16).
#[tokio::test]
#[ignore = "needs a server: run tests/ci/redissource.sh"]
async fn rd01_hune_ro_gives_up_and_each_deviant_user_gives_misconfigured_with_r1_and_its_rule() {
    let _ = IGNORE;
    let _lock = shared().await;
    let source = make_source(ro_config());
    let p = source.probe().await;
    assert_eq!((p.state, p.detail.as_deref()), (SourceState::Up, None), "hune_ro: {p:?}");
    let users = bad_users();
    assert!(users.len() >= 7, "{users:?}");
    for (user, rule) in users {
        let password = if user == "hune_bad_nopass" { "any-password-at-all".to_owned() } else { bad_password() };
        let config = config_for(&user, &password);
        let source = make_source(config.clone());
        let p = source.probe().await;
        assert_eq!(p.state, SourceState::Misconfigured, "{}: {user}: {p:?}", server());
        let detail = p.detail.clone().expect("a reason");
        let text =
            detail.strip_prefix("R1: ").unwrap_or_else(|| panic!("{user}: the reason {detail} does not name R1"));
        assert_eq!(rule_of(text), rule, "{}: {user}: the reason {detail}", server());
        assert!(marks_of(&user).contains(&text), "{}: {user}: the reason {detail}", server());
        // A query on the source fails at once, and its text names no rule of the account.
        let e = err(&source, &config, r#"{"dbsize":{}}"#).await;
        assert_eq!(code(&e), "source_misconfigured", "{e:?}");
        assert!(!format!("{e:?}").contains(text), "{e:?}");
    }
    for user in blind_users() {
        let p = make_source(config_for(&user, &bad_password())).probe().await;
        assert_eq!(p.state, SourceState::Up, "{}: {user}: R1 cannot see %RW~ (8f.16): {p:?}", server());
    }
}

/// RD01: `account_check = "none"` sends no ACL GETUSER: a deviant user then gives `up`. With `acl`, the proxy sees
/// ACL GETUSER with the user of the block only.
#[tokio::test]
#[ignore = "needs a server: run tests/ci/redissource.sh"]
async fn rd01_account_check_none_sends_no_acl_getuser() {
    let _lock = shared().await;
    let proxy = Proxy::start(plain_port()).await;
    let mut config = plain_config(proxy.port());
    config.user = "hune_bad_all".to_owned();
    config.password = bad_password();
    config.account_check = RedisAccountCheck::None;
    let p = make_source(config.clone()).probe().await;
    assert_eq!(p.state, SourceState::Up, "{p:?}");
    assert_eq!(proxy.names(), ["AUTH", "INFO"]);
    assert_eq!(proxy.commands()[0].args, [b"hune_bad_all".to_vec()]);
    assert_eq!(proxy.commands()[1].args, [b"server".to_vec()]);
    // With `acl`, the probe reads the rules of the user of the block, and of no other user.
    proxy.clear();
    config.account_check = RedisAccountCheck::Acl;
    let p = make_source(config).probe().await;
    assert_eq!(p.state, SourceState::Misconfigured, "{p:?}");
    let acl: Vec<_> = proxy.commands().into_iter().filter(|c| c.name == "ACL GETUSER").collect();
    assert_eq!(acl.len(), 1);
    assert_eq!(acl[0].args, [b"GETUSER".to_vec(), b"hune_bad_all".to_vec()]);
    proxy.assert_closed_list(lists().keys());
}

/// RD01: the advice A1. A pattern of `keys` that the account does not list gives one advice change for two probes,
/// and the state stays `up`.
#[tokio::test]
#[ignore = "needs a server: run tests/ci/redissource.sh"]
async fn rd01_the_advice_a1_gives_one_change_for_two_probes() {
    let _lock = shared().await;
    let mut config = ro_config();
    let mut keys = keys();
    keys.push("extra:*".to_owned());
    config.key_lists = key_lists(&keys, &redact());
    let source = make_source(config);
    for _ in 0..2 {
        assert_eq!(source.probe().await.state, SourceState::Up);
    }
    let changes = source.take_advice_changes();
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!((changes[0].check, changes[0].names.clone()), ("A1", vec!["extra:*".to_owned()]));
    // The account of the fixture lists each pattern of the tests: no advice.
    let source = make_source(ro_config());
    assert_eq!(source.probe().await.state, SourceState::Up);
    assert!(source.take_advice_changes().is_empty());
}

// ---- RD02 ----

const SECTIONS: [&str; 10] = [
    "server",
    "clients",
    "memory",
    "persistence",
    "stats",
    "replication",
    "cpu",
    "commandstats",
    "errorstats",
    "keyspace",
];

/// RD02: the query `info` gives rows for each section of 7.84, and the fields of a section with `fields`: a number, a
/// text and a time. The field `db0.keys` of `keyspace` equals the query `dbsize`.
#[tokio::test]
#[ignore = "needs a server: run tests/ci/redissource.sh"]
async fn rd02_info_gives_each_section_and_typed_fields_and_db0_keys_equals_dbsize() {
    let _lock = shared().await;
    let (proxy, source, config) = proxied().await;
    for section in SECTIONS {
        let f = ok(&source, &config, &format!(r#"{{"info":{{"section":"{section}"}}}}"#)).await;
        assert_eq!(columns(&f), ["name", "value", "text"], "{section}");
        assert!(rows(&f) > 0, "{}: the section {section} has no row", server());
        // Each name has the form of 7.84, and each value of the number rule is a JSON number or a text of 7.88.
        for (name, value) in texts(&f, "name").iter().zip(column(&f, "value")) {
            assert!(name.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.|-".contains(&b)), "{section}: {name}");
            assert!(
                value.is_null() || value.is_number() || ["nan", "inf", "-inf"].contains(&value.as_str().unwrap_or("x"))
            );
        }
    }
    // The fields of a section, with their types: one row.
    let text = r#"{"info":{"section":"persistence","fields":[{"field":"loading","type":"number"},{"field":"rdb_last_bgsave_status","type":"text"},{"field":"rdb_last_save_time","type":"time_s"},{"field":"no_such_field","type":"text"}]}}"#;
    let f = ok(&source, &config, text).await;
    assert_eq!(columns(&f), ["loading", "rdb_last_bgsave_status", "rdb_last_save_time", "no_such_field"]);
    let doc = json(&f);
    let kinds: Vec<&str> = doc["columns"].as_array().unwrap().iter().map(|c| c["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["number", "text", "time", "text"]);
    assert_eq!(column(&f, "loading"), [serde_json::json!(0)]);
    assert_eq!(column(&f, "rdb_last_bgsave_status"), [serde_json::json!("ok")]);
    let saved = column(&f, "rdb_last_save_time")[0].as_f64().expect("a time");
    assert!(saved > 1_700_000_000.0 && saved < 4_000_000_000.0, "{saved}");
    assert_eq!(column(&f, "no_such_field"), [serde_json::Value::Null]);
    // A field of the type number whose value is a text gives `query_error` with `redis_code` null.
    let e = err(
        &source,
        &config,
        r#"{"info":{"section":"persistence","fields":[{"field":"rdb_last_bgsave_status","type":"number"}]}}"#,
    )
    .await;
    let (redis_code, message) = query_error(&e);
    assert_eq!(redis_code, None);
    assert!(message.contains("rdb_last_bgsave_status") && !message.contains("\"ok\""), "{message}");
    // The field `db0.keys` of the section `keyspace` equals the query `dbsize`, and the number of keys of the fixture.
    let f = ok(&source, &config, r#"{"info":{"section":"keyspace","fields":[{"field":"db0.keys","type":"number"}]}}"#)
        .await;
    let keyspace = column(&f, "db0.keys")[0].as_u64().expect("db0.keys");
    let f = ok(&source, &config, r#"{"dbsize":{}}"#).await;
    assert_eq!(columns(&f), ["keys"]);
    assert_eq!(column(&f, "keys")[0].as_u64(), Some(keyspace));
    assert_eq!(keyspace, dbsize(), "the fixture has {} keys", dbsize());
    check_golden(&source, &config, "rd02").await;
    proxy.assert_closed_list(config.key_lists.keys());
}

// ---- RD04 ----

/// RD04: the query `get`. Each column, each type, a key that does not exist, a time to live and no time to live, the
/// modes `text` and `base64`, a value of a type other than `string`. A redacted key gives `null` and `true` in
/// `redacted`, and the proxy sees no GETRANGE for it.
#[tokio::test]
#[ignore = "needs a server: run tests/ci/redissource.sh"]
async fn rd04_get_gives_each_column_and_a_redacted_key_gets_no_getrange() {
    let _lock = shared().await;
    let (proxy, source, config) = proxied().await;
    proxy.clear();
    check_golden(&source, &config, "rd04").await;
    // The redacted keys got TYPE and PTTL, and never GETRANGE.
    for key in ["secret:token", "secret:h", "secret:l"] {
        assert_eq!(proxy.with_key("GETRANGE", key.as_bytes()), 0, "GETRANGE of {key}");
    }
    assert!(proxy.with_key("TYPE", b"secret:token") > 0);
    // GETRANGE asks `max_value_bytes` plus 1 bytes at most: the end is `max_value_bytes`.
    let reads: Vec<_> = proxy.commands().into_iter().filter(|c| c.name == "GETRANGE").collect();
    assert!(!reads.is_empty());
    for c in &reads {
        assert_eq!(c.args[2], config.max_value_bytes.to_string().into_bytes(), "{c:?}");
    }
    // A key of another type than `string`, and a key that does not exist, get no GETRANGE.
    assert_eq!(proxy.with_key("GETRANGE", b"app:h"), 0);
    assert_eq!(proxy.with_key("GETRANGE", b"app:missing"), 0);
    // The time to live: one day at most for `app:ttl`, none for `app:str`.
    let f = ok(&source, &config, r#"{"get":{"keys":["app:ttl","app:str","app:missing"],"columns":["ttl_ms"]}}"#).await;
    let ttl = column(&f, "ttl_ms");
    let day = ttl[0].as_u64().expect("a time to live");
    assert!(day > 0 && day <= 86_400_000, "{day}");
    assert_eq!(&ttl[1..], [serde_json::Value::Null, serde_json::Value::Null]);
    // A value that is not UTF-8 in the mode `text` gives `query_error` with no byte of the value.
    let e = err(&source, &config, r#"{"get":{"keys":["bin:str"],"columns":["key","value"],"value":"text"}}"#).await;
    let (redis_code, message) = query_error(&e);
    assert_eq!(redis_code, None);
    assert!(message.contains("bin:str") && message.is_ascii() && !message.contains("ok"), "{message}");
    proxy.assert_closed_list(config.key_lists.keys());
}

// ---- RD05 ----

/// RD05: the queries `scan` and `count`. The pattern, the member `type`, the byte order and `limit`, each key one
/// time. The count equals the number of keys of the pattern. The walk of `big:*` with `max_scan_steps` = 10 gives
/// `422 query_limit`. A query `count` above `max_result_bytes` gives `422 query_limit`.
#[tokio::test]
#[ignore = "needs a server: run tests/ci/redissource.sh"]
async fn rd05_scan_and_count_give_each_key_once_in_byte_order_and_the_caps_hold() {
    let _lock = shared().await;
    let (proxy, source, config) = proxied().await;
    check_golden(&source, &config, "rd05").await;
    // Each key one time, in byte order, for each pattern; the count equals the keys of the pattern.
    for prefix in ["app", "bin", "secret", "big"] {
        // The pattern `big:*` has 200,000 keys: the row limit of the test is above it.
        let text = format!(r#"{{"scan":{{"pattern":"{prefix}:*","limit":1000000,"columns":["key"]}}}}"#);
        let f =
            run(&source, &config, &text, limits(1_000_000, 33_554_432, 120)).await.expect("the keys of the pattern");
        let keys = texts(&f, "key");
        let mut sorted = keys.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(keys, sorted, "{prefix}: the byte order, each key one time");
        assert_eq!(keys.len() as u64, count_of(prefix), "{prefix}");
        assert!(keys.iter().all(|k| k.starts_with(&format!("{prefix}:"))));
        let f = ok(&source, &config, &format!(r#"{{"count":{{"pattern":"{prefix}:*"}}}}"#)).await;
        assert_eq!(column(&f, "keys"), [serde_json::json!(count_of(prefix))], "{prefix}");
    }
    // The member `type` of `count`.
    let f = ok(&source, &config, r#"{"count":{"pattern":"app:*","type":"zset"}}"#).await;
    assert_eq!(column(&f, "keys"), [serde_json::json!(4)]);
    // The walk of `big:*` with 10 steps at most.
    let (proxy10, source10, config10) = proxied_with(|c| c.max_scan_steps = 10).await;
    let e = err(&source10, &config10, r#"{"count":{"pattern":"big:*"}}"#).await;
    assert_eq!(limit_of(&e), ("max_scan_steps", Some(10)));
    assert_eq!(proxy10.count("SCAN"), 10, "the walk stops at the cap");
    let e = err(&source10, &config10, r#"{"scan":{"pattern":"big:*","limit":5,"columns":["key"]}}"#).await;
    assert_eq!(limit_of(&e), ("max_scan_steps", Some(10)));
    // A query `count` above `max_result_bytes`: 200,000 keys of 10 bytes plus 64 bytes each.
    let e =
        run(&source, &config, r#"{"count":{"pattern":"big:*"}}"#, limits(100_000, 1_048_576, 60)).await.unwrap_err();
    assert_eq!(limit_of(&e), ("max_result_bytes", Some(1_048_576)));
    proxy.assert_closed_list(config.key_lists.keys());
    proxy10.assert_closed_list(config.key_lists.keys());
}

// ---- RD06 ----

/// RD06: the limits. A result of exactly `max_result_rows` rows passes, and one more gives `422 query_limit`. A result
/// above `max_result_bytes` gives its code. The string of 5 MiB passes with `max_value_bytes` of 8 MiB, and gives
/// `422 query_limit` with 1 MiB: the proxy sees a reply of 1 MiB plus 1 byte at most. The field of 5 MiB gives
/// `422 query_limit` with 1 MiB. Replies that the proxy delays give `504 query_timeout` at the deadline.
#[tokio::test]
#[ignore = "needs a server: run tests/ci/redissource.sh"]
async fn rd06_the_limits_give_their_codes() {
    let _lock = shared().await;
    let apps = count_of("app");
    let (proxy, source, config) = proxied().await;
    // The rows of a walk: exactly R passes, R - 1 fails; the same with the ceiling.
    let scan = r#"{"scan":{"pattern":"app:*","limit":1000,"columns":["key"]}}"#;
    let f = run(&source, &config, scan, limits(apps, 33_554_432, 60)).await.expect("exactly R rows");
    assert_eq!(rows(&f) as u64, apps);
    let e = run(&source, &config, scan, limits(apps - 1, 33_554_432, 60)).await.unwrap_err();
    assert_eq!(limit_of(&e), ("max_result_rows", Some(apps - 1)));
    let mut ceiling = limits(apps - 1, 33_554_432, 60);
    ceiling.rows_from_ceiling = true;
    let e = run(&source, &config, scan, ceiling).await.unwrap_err();
    assert!(matches!(e, SourceError::CeilingExceeded { limit, .. } if limit == apps - 1), "{e:?}");
    // The rows of a range: 1,000 items of a list.
    let list = r#"{"list":{"key":"app:lbig","first":1000,"value":"text"}}"#;
    let f = run(&source, &config, list, limits(1000, 33_554_432, 60)).await.expect("exactly R rows");
    assert_eq!(rows(&f), 1000);
    proxy.clear();
    let e = run(&source, &config, list, limits(999, 33_554_432, 60)).await.unwrap_err();
    assert_eq!(limit_of(&e), ("max_result_rows", Some(999)));
    // The range asks R + 1 items: `LRANGE app:lbig 0 999`.
    let lrange = proxy.commands().into_iter().find(|c| c.name == "LRANGE").expect("LRANGE");
    assert_eq!(lrange.args[1..], [b"0".to_vec(), b"999".to_vec()]);
    // The bytes of the result.
    let e = run(&source, &config, list, limits(100_000, 10_000, 60)).await.unwrap_err();
    assert_eq!(limit_of(&e), ("max_result_bytes", Some(10_000)));
    let e = run(&source, &config, scan, limits(100_000, 500, 60)).await.unwrap_err();
    assert_eq!(limit_of(&e), ("max_result_bytes", Some(500)));
    // The string and the field of 5 MiB pass with `max_value_bytes` of 8 MiB.
    let five = env("HUNE_TEST_RDS_STR5M_BYTES").parse::<u64>().expect("bytes");
    let str5m = env("HUNE_TEST_RDS_STR5M_KEY");
    let hash5m = env("HUNE_TEST_RDS_HASH5M_KEY");
    let get5m = format!(r#"{{"get":{{"keys":["{str5m}"],"columns":["key","value"],"value":"text"}}}}"#);
    let field5m = format!(
        r#"{{"hash":{{"key":"{hash5m}","fields":[{{"field":"f5m","type":"text"}},{{"field":"small","type":"text"}}]}}}}"#
    );
    let f = ok(&source, &config, &get5m).await;
    assert_eq!(texts(&f, "value")[0].len() as u64, five);
    let f = ok(&source, &config, &field5m).await;
    assert_eq!(texts(&f, "f5m")[0].len() as u64, five);
    assert_eq!(texts(&f, "small"), ["tiny"]);
    // With 1 MiB, both give `query_limit`. The server sends 1 MiB plus 1 byte at most for the string.
    let (proxy1, source1, config1) = proxied_with(|c| c.max_value_bytes = 1_048_576).await;
    proxy1.clear();
    let e = err(&source1, &config1, &get5m).await;
    assert_eq!(limit_of(&e), ("max_value_bytes", Some(1_048_576)));
    let getrange = proxy1.commands().into_iter().find(|c| c.name == "GETRANGE").expect("GETRANGE");
    assert_eq!(getrange.args[1..], [b"0".to_vec(), b"1048576".to_vec()]);
    let largest = proxy1.largest_bulk();
    assert!(largest <= 1_048_577 && largest > 1_048_576, "{}: the largest reply holds {largest} bytes", server());
    let e = err(&source1, &config1, &field5m).await;
    assert_eq!(limit_of(&e), ("max_value_bytes", Some(1_048_576)));
    // A connection that a cap stopped in a reply never goes back to the pool: the proxy sees its close.
    let stopped = proxy1.commands().into_iter().filter(|c| c.name == "GETRANGE" || c.name == "HMGET").map(|c| c.conn);
    let stopped: Vec<usize> = stopped.collect();
    assert_eq!(stopped.len(), 2);
    let took = proxy1.wait_closed(&stopped, Duration::from_secs(2)).await;
    assert!(took.is_ok(), "{}: the connections {took:?} of a stopped reply stay open", server());
    // Replies that the proxy delays give `504 query_timeout` at the deadline of 1 s.
    proxy.delay_replies(Duration::from_secs(4));
    let start = Instant::now();
    let e = run(&source, &config, r#"{"dbsize":{}}"#, limits(100_000, 33_554_432, 1)).await.unwrap_err();
    let took = start.elapsed();
    assert_eq!(code(&e), "query_timeout", "{e:?}");
    assert!(took >= Duration::from_millis(950) && took < Duration::from_secs(3), "the deadline was 1 s: {took:?}");
    let mut timed = limits(100_000, 33_554_432, 1);
    timed.time_from_ceiling = true;
    let e = run(&source, &config, r#"{"dbsize":{}}"#, timed).await.unwrap_err();
    assert!(matches!(e, SourceError::CeilingExceeded { limit: 1, .. }), "{e:?}");
    proxy.no_delay();
    assert_eq!(rows(&ok(&source, &config, r#"{"dbsize":{}}"#).await), 1, "the source works after the deadline");
    proxy.assert_closed_list(config.key_lists.keys());
    proxy1.assert_closed_list(config.key_lists.keys());
}

// ---- RD07 ----

/// RD07: the queries `hash`, `list`, `set` and `zset` give the frames of their golden files. A key of another type
/// gives `422 query_error` with `redis_code` `WRONGTYPE`. A member that is not UTF-8 in the mode `text` gives
/// `422 query_error` with no byte of the value in the message.
#[tokio::test]
#[ignore = "needs a server: run tests/ci/redissource.sh"]
async fn rd07_hash_list_set_and_zset_give_their_golden_frames_and_their_errors() {
    let _lock = shared().await;
    let (proxy, source, config) = proxied().await;
    check_golden(&source, &config, "rd07").await;
    // A key of another type.
    for text in [
        r#"{"list":{"key":"app:h","first":2,"value":"text"}}"#,
        r#"{"zset":{"key":"app:str","order":"lowest_first","limit":2,"value":"text"}}"#,
        r#"{"set":{"key":"app:l","limit":2,"value":"text"}}"#,
        r#"{"hash":{"key":"app:s","limit":2,"value":"text"}}"#,
        r#"{"hash":{"key":"app:z","fields":[{"field":"a","type":"text"}]}}"#,
    ] {
        let e = err(&source, &config, text).await;
        assert_eq!(query_error(&e).0.as_deref(), Some("WRONGTYPE"), "{text}");
    }
    // Bytes that are not UTF-8 in the mode `text`: a member, an item, a value of a hash. A field name that is not UTF-8
    // gives the same error in the mode `base64` (7.86). The message names the key of the query and holds no byte of
    // the value.
    for (text, key) in [
        (r#"{"set":{"key":"bin:s","limit":10,"value":"text"}}"#, "bin:s"),
        (r#"{"list":{"key":"bin:l","first":10,"value":"text"}}"#, "bin:l"),
        (r#"{"zset":{"key":"bin:z","order":"lowest_first","limit":10,"value":"text"}}"#, "bin:z"),
        (r#"{"hash":{"key":"bin:h","limit":10,"value":"base64"}}"#, "bin:h"),
        (r#"{"hash":{"key":"bin:h","limit":10,"value":"text"}}"#, "bin:h"),
    ] {
        let e = err(&source, &config, text).await;
        let (redis_code, message) = query_error(&e);
        assert_eq!(redis_code, None, "{text}");
        assert!(message.contains(key) && message.is_ascii(), "{text}: {message}");
        assert!(!message.contains("plain") && !message.contains('\u{fffd}'), "{text}: {message}");
    }
    // A key that does not exist: no row, or one row of `null` for `hash` with `fields`.
    for text in [
        r#"{"set":{"key":"app:missing","limit":10,"value":"text"}}"#,
        r#"{"list":{"key":"app:missing","last":10,"value":"text"}}"#,
        r#"{"zset":{"key":"app:missing","order":"highest_first","limit":10,"value":"text"}}"#,
        r#"{"hash":{"key":"app:missing","limit":10,"value":"text"}}"#,
    ] {
        assert_eq!(rows(&ok(&source, &config, text).await), 0, "{text}");
    }
    let f = ok(&source, &config, r#"{"hash":{"key":"app:missing","fields":[{"field":"a","type":"number"}]}}"#).await;
    assert_eq!(column(&f, "a"), [serde_json::Value::Null]);
    proxy.assert_closed_list(config.key_lists.keys());
}

// ---- RD03 ----

/// A random value with the hostile parts of 16.4 for a key: `$`, `*`, `?`, `[`, quote marks, backslashes, braces,
/// U+2028 and long texts. The value begins with its index, so each value is unique.
fn random_value(rng: &mut Lcg, index: usize) -> String {
    const PARTS: [&str; 26] = [
        "$",
        "*",
        "?",
        "[",
        "]",
        "[a-z]",
        "\"",
        "'",
        "\\",
        "\\\"",
        "{",
        "}",
        "${v}",
        "$v",
        "$$",
        "$__from",
        "\u{2028}",
        "\u{1f600}",
        "a b",
        "{\"a\":1}",
        "[\"$x\"]",
        "%",
        "&",
        "<>",
        "é",
        "*?[",
    ];
    let mut out = format!("{index}:");
    for _ in 0..1 + rng.below(6) {
        if rng.below(3) == 0 {
            out.push_str(PARTS[rng.below(PARTS.len())]);
        } else {
            for _ in 0..1 + rng.below(8) {
                out.push(char::from(b'a' + u8::try_from(rng.below(26)).unwrap()));
            }
        }
    }
    if rng.below(40) == 0 {
        // A long text of about 900 bytes: the key stays below MAX_KEY_BYTES (1,024 bytes).
        out.push_str(&"x$*\\".repeat(225));
    }
    out
}

/// The name places of 7.87, each with a placeholder.
const NAME_PLACES: [&str; 15] = [
    r#"{"info":{"section":"${v}"}}"#,
    r#"{"info":{"section":"server","fields":[{"field":"${v}","type":"text"}]}}"#,
    r#"{"info":{"section":"server","fields":[{"field":"uptime_in_seconds","type":"${v}"}]}}"#,
    r#"{"slowlog":{"count":"${v}"}}"#,
    r#"{"scan":{"pattern":"${v}","limit":5,"columns":["key"]}}"#,
    r#"{"scan":{"pattern":"app:*","type":"${v}","limit":5,"columns":["key"]}}"#,
    r#"{"scan":{"pattern":"app:*","limit":"${v}","columns":["key"]}}"#,
    r#"{"get":{"keys":["app:str"],"columns":["${v}"]}}"#,
    r#"{"get":{"keys":["app:str"],"columns":["value"],"value":"${v}"}}"#,
    r#"{"count":{"pattern":"${v}"}}"#,
    r#"{"hash":{"key":"app:h","fields":[{"field":"${v}","type":"text"}]}}"#,
    r#"{"list":{"key":"app:l","first":"${v}","value":"text"}}"#,
    r#"{"list":{"key":"app:l","last":"${v}","value":"text"}}"#,
    r#"{"zset":{"key":"app:z","order":"${v}","limit":5,"value":"text"}}"#,
    r#"{"set":{"key":"app:s","limit":5,"value":"${v}"}}"#,
];

/// RD03: for 2,000 random values of each run, a query `get` that holds the value in a whole-leaf placeholder and in an
/// embedded placeholder of a key finds the key whose name holds the value. The test writes one key for each value as
/// the administrator, and removes them at the end. A placeholder in each name place is refused at save and at run.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server: run tests/ci/redissource.sh"]
async fn rd03_a_random_value_in_a_placeholder_finds_exactly_its_key() {
    let _lock = exclusive().await;
    let seed = seed();
    println!("RD03 {} seed {seed}", server());
    let mut rng = Lcg(seed);
    let values: Vec<String> = (0..2000).map(|i| random_value(&mut rng, i)).collect();
    let prefix = format!("app:rd03:{}:", std::process::id());
    let key_of = |v: &str| format!("{prefix}{v}");
    let mut writes = Vec::new();
    for (i, v) in values.iter().enumerate() {
        writes.extend(resp(&[b"SET", key_of(v).as_bytes(), format!("v{i}").as_bytes()]));
    }
    admin_pipe(&writes, values.len());
    let source = up_source(plain_config(plain_port())).await;
    let defs = vec![VariableDef::text("v", TextValueType::Text)];
    let whole = r#"{"get":{"keys":["${v}"],"columns":["key","type","value"],"value":"text"}}"#.to_owned();
    let embedded =
        format!(r#"{{"get":{{"keys":["{prefix}${{v}}"],"columns":["key","type","value"],"value":"text"}}}}"#);
    let shared = std::sync::Arc::new((source, plain_config(plain_port()), defs, whole, embedded, values.clone()));
    let mut tasks = tokio::task::JoinSet::new();
    for worker in 0..8usize {
        let shared = std::sync::Arc::clone(&shared);
        let prefix = prefix.clone();
        tasks.spawn(async move {
            let (source, config, defs, whole, embedded, values) = &*shared;
            let mut checked = 0;
            for i in (worker..values.len()).step_by(8) {
                let key = format!("{prefix}{}", values[i]);
                for (text, value) in [(whole, key.as_str()), (embedded, values[i].as_str())] {
                    let mut request = RequestValues::new();
                    request.insert("v", false, &[value]);
                    let p = try_prepare(text, defs, &request, &config.key_lists)
                        .unwrap_or_else(|e| panic!("seed {seed}, value {i}: refused: {e}"));
                    let f = source
                        .query(hune_source::PreparedQuery::redis(p), wide(), ctx())
                        .await
                        .unwrap_or_else(|e| panic!("seed {seed}, value {i}: {e:?}"));
                    assert_eq!(texts(&f, "key"), std::slice::from_ref(&key), "seed {seed}, value {i} {:?}", values[i]);
                    assert_eq!(texts(&f, "type"), ["string"], "seed {seed}, value {i}");
                    assert_eq!(texts(&f, "value"), [format!("v{i}")], "seed {seed}, value {i}");
                    checked += 1;
                }
            }
            checked
        });
    }
    let mut total = 0;
    while let Some(done) = tasks.join_next().await {
        total += done.expect("a worker ended well");
    }
    let mut removes = Vec::new();
    for v in &values {
        removes.extend(resp(&[b"DEL", key_of(v).as_bytes()]));
    }
    admin_pipe(&removes, values.len());
    assert_eq!(total, 4000);
    assert_eq!(admin_dbsize(), dbsize(), "the keys of the test are gone");

    // A placeholder in each name place is refused at save (RQ6) and at run (`sql_invalid`).
    let lists = lists();
    let defs = vec![VariableDef::text("v", TextValueType::Text)];
    let mut request = RequestValues::new();
    request.insert("v", false, &["server"]);
    for text in NAME_PLACES {
        let saved = save_checks(&[text], &SaveContext { variables: &defs, lists: &lists, usage: SqlUse::Panel });
        let codes: Vec<ErrorCode> = saved.faults.iter().map(|f| f.code).collect();
        assert!(codes.contains(&ErrorCode::NotPermitted), "{text}: {codes:?}");
        let e = try_prepare(text, &defs, &request, &lists).unwrap_err();
        assert_eq!(e.api_code(), "sql_invalid", "{text}: {e}");
    }
}

// ---- RD08 ----

/// RD08: errors of names. A key of `outside:*` gives `sql_invalid` at run and `invalid_document` (`bad_reference`) at
/// save, and the proxy sees no command. A value that makes such a key gives `variable_value_refused`, and the proxy
/// sees no command. A query `hash` on a redacted key is refused the same way. (The server path is in the crate
/// `hune`: `rd08_*` of `redis_real.rs`.)
#[tokio::test]
#[ignore = "needs a server: run tests/ci/redissource.sh"]
async fn rd08_a_key_outside_the_lists_is_refused_at_save_and_at_run_with_no_command() {
    let _lock = shared().await;
    let (proxy, source, config) = proxied().await;
    proxy.clear();
    let defs = vec![VariableDef::text("v", TextValueType::Text)];
    let mut request = RequestValues::new();
    request.insert("v", false, &["x"]);
    let save = |text: &str| {
        save_checks(&[text], &SaveContext { variables: &defs, lists: &config.key_lists, usage: SqlUse::Panel })
    };
    for text in [
        r#"{"get":{"keys":["outside:1"],"columns":["key","value"],"value":"text"}}"#,
        r#"{"get":{"keys":["app:str","outside:1"],"columns":["key"]}}"#,
        r#"{"hash":{"key":"outside:h","limit":5,"value":"text"}}"#,
        r#"{"scan":{"pattern":"outside:*","limit":5,"columns":["key"]}}"#,
        r#"{"count":{"pattern":"outside:*"}}"#,
        r#"{"count":{"pattern":"app:s*"}}"#,
        r#"{"hash":{"key":"secret:h","limit":5,"value":"text"}}"#,
        r#"{"hash":{"key":"secret:h","fields":[{"field":"k","type":"text"}]}}"#,
        r#"{"list":{"key":"secret:l","first":5,"value":"text"}}"#,
    ] {
        let codes: Vec<ErrorCode> = save(text).faults.iter().map(|f| f.code).collect();
        assert_eq!(codes, [ErrorCode::BadReference], "{text}");
        let e = try_prepare(text, &defs, &request, &config.key_lists).unwrap_err();
        assert_eq!(e.api_code(), "sql_invalid", "{text}: {e}");
    }
    // A value that makes a key outside `keys`, or a redacted key of `hash`: the save passes, the run refuses the
    // value with the reason of PR3.
    for (text, value) in [
        (r#"{"get":{"keys":["${v}"],"columns":["key","value"],"value":"text"}}"#, "outside:1"),
        (r#"{"get":{"keys":["app:str","${v}"],"columns":["key"]}}"#, "outside:h"),
        (r#"{"hash":{"key":"${v}","limit":5,"value":"text"}}"#, "secret:h"),
        (r#"{"hash":{"key":"secret:${v}","fields":[{"field":"k","type":"text"}]}}"#, "h"),
        (r#"{"zset":{"key":"${v}","order":"lowest_first","limit":5,"value":"text"}}"#, "outside:z"),
    ] {
        assert!(save(text).faults.is_empty(), "{text}");
        let mut request = RequestValues::new();
        request.insert("v", false, &[value]);
        match try_prepare(text, &defs, &request, &config.key_lists) {
            Err(RedisExpandError::ValueRefused(r)) => {
                assert_eq!((r.variable.as_str(), r.reason.as_str()), ("v", KEY_REFUSED_REASON), "{text}");
            }
            other => panic!("{text}: {other:?}"),
        }
    }
    assert!(proxy.commands().is_empty(), "the proxy saw {:?}", proxy.names());
    // A get of a redacted key is not refused: it gives `null` with no GETRANGE (RD04).
    let f = ok(
        &source,
        &config,
        r#"{"get":{"keys":["secret:token"],"columns":["key","value","redacted"],"value":"text"}}"#,
    )
    .await;
    assert_eq!(column(&f, "value"), [serde_json::Value::Null]);
    assert_eq!(proxy.count("GETRANGE"), 0);
    proxy.assert_closed_list(config.key_lists.keys());
}

// ---- RD09 ----

/// RD09: the login. The right password gives `up`, on the port with TLS and on the port with no TLS. A wrong password
/// gives `misconfigured`, a query then gives `502 source_misconfigured`, and the proxy sees AUTH and no other
/// command. The user `default` stops the source at its start. (The check of 13.13 for the configuration file is
/// `rd09_*` of `crates/hune/tests/redissource_process.rs`.)
#[tokio::test]
#[ignore = "needs a server: run tests/ci/redissource.sh"]
async fn rd09_the_right_password_gives_up_and_a_wrong_password_gives_misconfigured() {
    let _lock = shared().await;
    let config = ro_config();
    let source = up_source(config.clone()).await;
    assert_eq!(rows(&ok(&source, &config, r#"{"dbsize":{}}"#).await), 1);
    let (proxy, source, config) = proxied().await;
    assert_eq!(rows(&ok(&source, &config, r#"{"dbsize":{}}"#).await), 1);
    drop(source);
    for (user, password) in [(ro_user(), "wrong-password".to_owned()), ("hune_no_such_user".to_owned(), ro_password())]
    {
        proxy.clear();
        let mut config = config.clone();
        config.user = user.clone();
        config.password = password;
        let source = make_source(config.clone());
        let p = source.probe().await;
        assert_eq!(p.state, SourceState::Misconfigured, "{user}: {p:?}");
        assert_eq!(proxy.names(), ["AUTH"], "{user}: no command after a failed login");
        let e = err(&source, &config, r#"{"dbsize":{}}"#).await;
        assert_eq!(code(&e), "source_misconfigured", "{e:?}");
        assert!(!format!("{e:?}{p:?}").contains(&ro_password()));
    }
    // The user `default` stops the source before any connection.
    let mut config = ro_config();
    config.user = "default".to_owned();
    config.password = env("HUNE_TEST_RDS_ADMIN_PASSWORD");
    let e = hune_source::RedisSource::new(config, hune_source::ResultMemoryBudget::new(1 << 32)).unwrap_err();
    assert!(format!("{e:?}").contains("default"), "{e:?}");
}

// ---- RD10 ----

/// The checks of RD10 on the link. They run in the test and in its child with the variables of 13.24.
async fn link_checks() {
    // The test CA, the name `localhost`: `up`, and a query works.
    let config = ro_config();
    let source = up_source(config.clone()).await;
    assert_eq!(rows(&ok(&source, &config, r#"{"dbsize":{}}"#).await), 1);
    // A CA that did not sign the certificate: `misconfigured`, and a query gives `source_misconfigured`.
    let mut wrong = ro_config();
    wrong.tls_ca_pem = Some(wrong_ca_pem());
    let source = make_source(wrong.clone());
    let p = source.probe().await;
    assert_eq!(p.state, SourceState::Misconfigured, "{p:?}");
    assert_eq!(code(&err(&source, &wrong, r#"{"dbsize":{}}"#).await), "source_misconfigured");
    // The address 127.0.0.1 with TLS: the certificate holds `localhost` only, so the name check fails.
    let mut by_ip = ro_config();
    by_ip.host = ip();
    let p = make_source(by_ip).probe().await;
    assert_eq!(p.state, SourceState::Misconfigured, "{p:?}");
    // `tls_mode = "disable"` on the loopback interface, by the address and by the name.
    for h in [ip(), host()] {
        let mut plain = plain_config(plain_port());
        plain.host = h.clone();
        let source = up_source(plain.clone()).await;
        assert_eq!(rows(&ok(&source, &plain, r#"{"dbsize":{}}"#).await), 1, "{h}");
    }
    // A mode that does not match the port gives no `up`.
    let mut cross = plain_config(tls_port());
    cross.limits.connect_timeout = Duration::from_secs(2);
    let p = make_source(cross).probe().await;
    assert_ne!(p.state, SourceState::Up, "no TLS on the port with TLS: {p:?}");
    let mut cross = ro_config();
    cross.port = plain_port();
    cross.limits.connect_timeout = Duration::from_secs(2);
    let p = make_source(cross).probe().await;
    assert_ne!(p.state, SourceState::Up, "TLS on the port with no TLS: {p:?}");
}

/// RD10: the link. The test CA succeeds. A CA that did not sign the certificate gives `misconfigured`. A connection to
/// `127.0.0.1` fails the name check, because the certificate holds `localhost` only. `tls_mode = "disable"` works on
/// the loopback interface.
#[tokio::test]
#[ignore = "needs a server: run tests/ci/redissource.sh"]
async fn rd10_the_link_checks_the_ca_and_the_name_and_disable_works_on_the_loopback() {
    let _lock = shared().await;
    link_checks().await;
}

/// The variables of the redis row of 13.24, with the values of the test.
const REDIS_ENV: [(&str, &str); 6] = [
    ("REDIS_URL", "redis://127.0.0.4:6379"),
    ("REDIS_HOST", "127.0.0.4"),
    ("REDIS_PORT", "6380"),
    ("REDIS_PASSWORD", "wrong"),
    ("REDISCLI_AUTH", "wrong"),
    ("VALKEYCLI_AUTH", "wrong"),
];

/// The child of the test of the environment: it runs with the variables of 13.24 set, and runs the checks of RD10
/// and a run behind the proxy.
#[tokio::test]
#[ignore = "needs a server: run tests/ci/redissource.sh"]
async fn child_rdenv_link() {
    if std::env::var("HUNE_TEST_RDS_ENV_CHILD").is_err() {
        return;
    }
    for (k, v) in REDIS_ENV {
        assert_eq!(std::env::var(k).as_deref(), Ok(v), "the child has {k}");
    }
    link_checks().await;
    // The connection goes to the host and the port of the block, with its user: the proxy gets it.
    let (proxy, source, config) = proxied().await;
    assert_eq!(rows(&ok(&source, &config, r#"{"dbsize":{}}"#).await), 1);
    assert_eq!(proxy.commands()[0].args, [ro_user().into_bytes()]);
    proxy.assert_closed_list(config.key_lists.keys());
    // A wrong password stays wrong: `REDIS_PASSWORD` and `REDISCLI_AUTH` give no other login.
    let mut wrong = ro_config();
    wrong.password = "x".to_owned();
    assert_eq!(make_source(wrong).probe().await.state, SourceState::Misconfigured);
}

/// RD10, the environment: the variables of 13.24 change nothing. The test starts this test binary again with the
/// variables set, and the child runs the checks of the link with them.
#[tokio::test]
#[ignore = "needs a server: run tests/ci/redissource.sh"]
async fn rd10_the_environment_variables_of_13_24_change_nothing() {
    let _lock = shared().await;
    let exe = std::env::current_exe().expect("the path of the test binary");
    let mut command = std::process::Command::new(exe);
    command.args(["child_rdenv_link", "--exact", "--include-ignored", "--nocapture", "--test-threads=1"]);
    for (k, v) in REDIS_ENV {
        command.env(k, v);
    }
    command.env("HUNE_TEST_RDS_ENV_CHILD", "1");
    let out = command.output().expect("the child starts");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "the child failed\n--- stdout\n{stdout}\n--- stderr\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

// ---- RD14 (the close of the client) ----

/// RD14, the close of the client: a walk of `big:*` with a small `scan_count`, behind the proxy, and the drop of the
/// future of the query. The proxy sees the close of the server connection within 2 s. (The part with the signal KILL
/// is `crates/hune/tests/redissource_kill.rs`.)
#[tokio::test]
#[ignore = "needs a server: run tests/ci/redissource.sh"]
async fn rd14_a_drop_of_a_walk_closes_the_server_connection_within_two_seconds() {
    let _lock = shared().await;
    let (proxy, source, config) = proxied_with(|c| {
        c.scan_count = 10;
        c.max_scan_steps = 1_000_000;
        c.limits.max_execution_time = Duration::from_secs(600);
    })
    .await;
    // Each block of a reply waits 50 ms: the walk of about 20,000 steps runs for minutes.
    proxy.delay_replies(Duration::from_millis(50));
    let query = run(&source, &config, r#"{"count":{"pattern":"big:*"}}"#, limits(100_000, 33_554_432, 600));
    let busy = async {
        assert!(proxy.wait_in_flight("SCAN", Duration::from_secs(30)).await, "no SCAN reached the server");
        tokio::time::sleep(Duration::from_millis(500)).await;
        proxy.in_flight()
    };
    let in_flight = tokio::select! {
        r = query => panic!("the walk ended before the test dropped it: {:?}", r.map(|_| ())),
        ids = busy => ids,
    };
    // The future of the query is dropped here: the client left.
    assert_eq!(in_flight.len(), 1, "one connection had a SCAN in flight");
    let scans = proxy.count("SCAN");
    assert!(scans > 1, "the walk was running: {scans} SCAN");
    let took = proxy
        .wait_closed(&in_flight, Duration::from_secs(2))
        .await
        .unwrap_or_else(|open| panic!("the connections {open:?} stayed open 2 s after the drop"));
    println!("{}: the close took {took:?} after {scans} SCAN", server());
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(proxy.count("SCAN"), scans, "no SCAN after the drop");
    // The source works after the cancel.
    proxy.no_delay();
    assert_eq!(rows(&ok(&source, &config, r#"{"dbsize":{}}"#).await), 1);
    proxy.assert_closed_list(config.key_lists.keys());
}

// ---- RD15 ----

/// Puts back the slow log of the server at the end of RD15, also after a failure.
struct SlowlogBack {
    threshold: String,
    key: String,
}

impl Drop for SlowlogBack {
    fn drop(&mut self) {
        admin(&format!("CONFIG SET slowlog-log-slower-than {}\nDEL {}\nSLOWLOG RESET\n", self.threshold, self.key));
    }
}

/// RD15: the slow log. The administrator sets `slowlog-log-slower-than` to 0 and writes a key with a secret value. The
/// query `slowlog` gives the name of the command and no argument. The answer holds no byte of the secret value.
#[tokio::test]
#[ignore = "needs a server: run tests/ci/redissource.sh"]
async fn rd15_slowlog_gives_the_name_of_each_command_and_no_argument() {
    let _lock = exclusive().await;
    let (proxy, source, config) = proxied().await;
    let secret = format!("rd15-secret-{:016x}", seed());
    let key = format!("outside:rd15:{}", std::process::id());
    let before = admin("CONFIG GET slowlog-log-slower-than\n");
    let threshold = before.lines().nth(1).expect("the value of slowlog-log-slower-than").trim().to_owned();
    let back = SlowlogBack { threshold, key: key.clone() };
    admin(&format!("CONFIG SET slowlog-log-slower-than 0\nSLOWLOG RESET\nSET {key} {secret}\n"));
    let f = ok(&source, &config, r#"{"slowlog":{"count":128}}"#).await;
    drop(back);
    assert_eq!(columns(&f), ["id", "time", "duration_us", "command"]);
    let commands: Vec<String> = texts(&f, "command").into_iter().map(|c| c.to_ascii_uppercase()).collect();
    assert!(commands.iter().any(|c| c == "SET"), "{}: the slow log has no SET: {commands:?}", server());
    assert!(commands.iter().all(|c| !c.contains(' ')), "{commands:?}");
    let text = json(&f).to_string();
    assert!(
        !text.contains(&secret) && !text.contains("rd15-secret"),
        "{}: the answer holds the secret value",
        server()
    );
    assert!(!text.contains(&key), "the answer holds an argument");
    let times = column(&f, "time");
    assert!(times.iter().all(|t| t.as_f64().is_some_and(|t| t > 1_700_000_000.0)), "{times:?}");
    // The newest entry comes first.
    let ids: Vec<u64> = column(&f, "id").iter().map(|v| v.as_u64().expect("an id")).collect();
    assert!(ids.windows(2).all(|w| w[0] > w[1]), "{ids:?}");
    proxy.assert_closed_list(config.key_lists.keys());
}

// ---- RD17 ----

/// Names of commands that write, or that 8f.5 lists as commands that do not exist in the code.
const REFUSED: [&str; 48] = [
    "SET",
    "SETEX",
    "SETNX",
    "PSETEX",
    "APPEND",
    "INCR",
    "DECR",
    "INCRBY",
    "DEL",
    "UNLINK",
    "EXPIRE",
    "PERSIST",
    "RENAME",
    "HSET",
    "HDEL",
    "LPUSH",
    "RPUSH",
    "LPOP",
    "SADD",
    "SREM",
    "ZADD",
    "ZREM",
    "XADD",
    "GETDEL",
    "GETEX",
    "COPY",
    "FLUSHALL",
    "FLUSHDB",
    "MIGRATE",
    "SHUTDOWN",
    "REPLICAOF",
    "SLAVEOF",
    "KEYS",
    "SORT",
    "HGETALL",
    "SMEMBERS",
    "MEMORY",
    "OBJECT",
    "EVAL",
    "EVALSHA",
    "FCALL",
    "FUNCTION",
    "SCRIPT",
    "MODULE",
    "MULTI",
    "EXEC",
    "SELECT",
    "HELLO",
];

/// RD17: the closed list of commands. The proxy records each command of a run of each query type. Each name is a
/// command of 8f.5, each key is a key of the patterns of the test, and the run uses each command of the table. The
/// constant of the encoder holds no name of a write. (The runs of RD02, RD04 to RD07 and RD15 check the same list at
/// their end.)
#[tokio::test]
#[ignore = "needs a server: run tests/ci/redissource.sh"]
async fn rd17_each_command_is_a_command_of_8f5_with_a_key_of_the_patterns() {
    let _lock = shared().await;
    let names = hune_source::redis::COMMAND_NAMES;
    for w in REFUSED.iter().chain(&["CONFIG", "DEBUG", "CLIENT", "MONITOR", "SUBSCRIBE", "PSUBSCRIBE", "ACL SETUSER"]) {
        assert!(!names.iter().any(|n| n == w || n.split(' ').next() == Some(w)), "the code has the command {w}");
    }
    let (proxy, source, config) = proxied().await;
    for q in [
        r#"{"info":{"section":"server","fields":[{"field":"uptime_in_seconds","type":"number"}]}}"#,
        r#"{"dbsize":{}}"#,
        r#"{"slowlog":{"count":5}}"#,
        r#"{"get":{"keys":["app:str","secret:token","app:h"],"columns":["key","type","ttl_ms","value","redacted"],"value":"text"}}"#,
        r#"{"scan":{"pattern":"bin:*","type":"string","limit":10,"columns":["key","value"],"value":"base64"}}"#,
        r#"{"count":{"pattern":"app:*"}}"#,
        r#"{"hash":{"key":"app:h","fields":[{"field":"a","type":"number"}]}}"#,
        r#"{"hash":{"key":"app:hbig","limit":5,"value":"text"}}"#,
        r#"{"list":{"key":"app:l","last":2,"value":"text"}}"#,
        r#"{"set":{"key":"app:sbig","limit":5,"value":"text"}}"#,
        r#"{"zset":{"key":"app:zinf","order":"highest_first","limit":5,"value":"text"}}"#,
    ] {
        ok(&source, &config, q).await;
    }
    proxy.assert_closed_list(config.key_lists.keys());
    let mut want: Vec<String> = names.iter().map(|n| (*n).to_owned()).collect();
    want.sort();
    assert_eq!(proxy.names(), want, "the run uses each command of 8f.5");
}

// ---- RD18 ----

/// RD18: the three servers give the same frames for the golden files of RD04, RD05 and RD07, and the same columns for
/// RD02. The golden file is one file for the three servers, so each run compares its frames with the same frames.
#[tokio::test]
#[ignore = "needs a server: run tests/ci/redissource.sh"]
async fn rd18_the_golden_frames_are_the_same_on_each_server() {
    let _lock = shared().await;
    let (proxy, source, config) = proxied().await;
    let mut n = 0;
    for case in ["rd02", "rd04", "rd05", "rd07"] {
        n += check_golden(&source, &config, case).await;
    }
    println!("{}: {n} golden frames", server());
    proxy.assert_closed_list(config.key_lists.keys());
}
