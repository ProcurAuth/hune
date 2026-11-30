// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests of the plans of 8f.6 with the fake client of 8f.17 and with the real client on the fake server: each query
//! type to a frame, the commands and the pipelines, the redacted keys, the walks and their caps, the caps of the
//! replies, the deadline, the pool, and the error map of 8f.9 (RD04 to RD07, RD12, and RD06 with no server).

use std::time::Duration;

use bytes::Bytes;
use hune_core::redis::limits::MAX_PIPELINE;
use serde_json::json;

use super::*;
use crate::redis::client::WireClient;
use crate::redis::command::Secret;
use crate::redis::fake::{FakeRedis, Step};
use crate::redis::fake_server::{self, Action, FakeServer, handler, replies, with_login};
use crate::redis::iface::{ConnectOptions, RedisLimit};
use crate::redis::testkit::{Model, Val, config, limits, names, plan, random_text, values};

async fn exec_with<C: RedisClient>(
    client: &C,
    plan: &RedisPlan,
    limits: EffectiveLimits,
    config: &RedisSourceConfig,
) -> Result<Frame, SourceError> {
    let id = config.id.clone();
    let run = Run { source: &id, plan, limits: &limits, query_id: Uuid::now_v7(), config };
    super::run(client, &run).await
}

async fn exec(fake: &FakeRedis, text: &str) -> Result<Frame, SourceError> {
    exec_with(fake, &plan(text), limits(1_000, 1 << 20), &config()).await
}

fn s(text: &str) -> Val {
    Val::Str(text.as_bytes().to_vec())
}

fn b(text: &str) -> Vec<u8> {
    text.as_bytes().to_vec()
}

/// The keys of each type under `app:*`, a redacted string, and keys under `cache:*`.
fn model() -> Model {
    let mut m = Model::new();
    m.put("app:str", s("hello"), -1)
        .put("app:ttl", s("x"), 1500)
        .put("app:bin", Val::Str(vec![0xff, 0x00, 0x41]), -1)
        .put("app:hash", Val::Hash(vec![(b("f2"), b("v2")), (b("f1"), b("v1")), (b("n"), b("12.5"))]), -1)
        .put("app:list", Val::List(["a", "b", "c", "d"].iter().map(|x| b(x)).collect()), -1)
        .put("app:set", Val::Set(["m3", "m1", "m2"].iter().map(|x| b(x)).collect()), -1)
        .put(
            "app:zset",
            Val::ZSet(vec![
                (b("low"), b("-inf")),
                (b("c"), b("0.10000000000000001")),
                (b("a"), b("1")),
                (b("b"), b("1")),
                (b("top"), b("inf")),
            ]),
            -1,
        )
        .put("app:secret:token", s("s3cr3t-value"), -1)
        .put("cache:1", s("one"), -1)
        .put("cache:2", s("two"), -1);
    m
}

fn names_of(seen: &[Vec<RedisCommand>]) -> Vec<Vec<&'static str>> {
    seen.iter().map(|p| p.iter().map(RedisCommand::name).collect()).collect()
}

fn key_of(c: &RedisCommand) -> Option<&[u8]> {
    match c {
        RedisCommand::Type { key }
        | RedisCommand::Pttl { key }
        | RedisCommand::GetRange { key, .. }
        | RedisCommand::HmGet { key, .. }
        | RedisCommand::HScan { key, .. }
        | RedisCommand::LRange { key, .. }
        | RedisCommand::SScan { key, .. }
        | RedisCommand::ZRange { key, .. } => Some(key.as_bytes()),
        _ => None,
    }
}

/// The commands that read the value or the content of a key (7.83).
fn reads_content(c: &RedisCommand) -> bool {
    matches!(
        c,
        RedisCommand::GetRange { .. }
            | RedisCommand::HmGet { .. }
            | RedisCommand::HScan { .. }
            | RedisCommand::LRange { .. }
            | RedisCommand::SScan { .. }
            | RedisCommand::ZRange { .. }
    )
}

// ---- get (7.85) ----

#[tokio::test]
async fn rd04_get_gives_each_column_with_type_and_pttl_first_and_then_getrange() {
    let fake = model().fake();
    let q = r#"{"get":{"keys":["app:str","app:ttl","app:hash","app:none","app:secret:token"],"columns":["key","type","ttl_ms","value","redacted"],"value":"text"}}"#;
    let f = exec(&fake, q).await.unwrap();
    assert_eq!(names(&f), ["key", "type", "ttl_ms", "value", "redacted"]);
    assert_eq!(
        values(&f),
        json!([
            ["app:str", "app:ttl", "app:hash", "app:none", "app:secret:token"],
            ["string", "string", "hash", "none", "string"],
            [null, 1500, null, null, null],
            ["hello", "x", null, null, null],
            [false, false, false, false, true]
        ])
    );
    let types: Vec<&str> = f.columns.iter().map(|c| c.type_text.as_str()).collect();
    assert_eq!(types, ["text", "text", "number", "text", "bool"]);
    // One pipeline of TYPE and PTTL for the five keys, then one pipeline of GETRANGE for the two strings that are
    // not redacted. The redacted key gets no read of its value.
    let seen = fake.seen();
    assert_eq!(names_of(&seen), [["TYPE", "PTTL"].repeat(5), vec!["GETRANGE", "GETRANGE"]]);
    assert_eq!(key_of(&seen[1][0]), Some(&b"app:str"[..]));
    assert_eq!(key_of(&seen[1][1]), Some(&b"app:ttl"[..]));
    assert!(matches!(seen[1][0], RedisCommand::GetRange { end: 1_024, .. }));
    // The control caps for TYPE and PTTL, the caps of a query for GETRANGE. The connection goes back.
    let caps = fake.caps_seen();
    assert!(!caps[0].is_data());
    assert_eq!((caps[1].is_data(), caps[1].reply_bytes(), caps[1].value_bytes()), (true, (1 << 20) + 65_536, 1_024));
    assert_eq!((fake.acquired(), fake.released(), fake.closed()), (1, 1, 0));
}

/// TYPE and PTTL get the small caps of 8f.7 (128 bytes for a reply), GETRANGE the caps of a query.
#[tokio::test]
async fn type_and_pttl_have_the_small_caps_and_getrange_the_caps_of_a_query() {
    let fake = model().fake();
    exec(&fake, r#"{"get":{"keys":["app:str","app:ttl"],"columns":["key","type","ttl_ms","value"],"value":"text"}}"#)
        .await
        .unwrap();
    let pairs: Vec<(Vec<&str>, ReplyCaps)> =
        fake.seen().iter().map(|p| p.iter().map(RedisCommand::name).collect()).zip(fake.caps_seen()).collect();
    assert_eq!(pairs.len(), 2);
    assert_eq!(pairs[0].0, ["TYPE", "PTTL", "TYPE", "PTTL"]);
    assert_eq!(pairs[0].1, ReplyCaps::small());
    assert_eq!(pairs[1].0, ["GETRANGE", "GETRANGE"]);
    assert_eq!(pairs[1].1, ReplyCaps::data(1 << 20, config().max_value_bytes));
}

#[tokio::test]
async fn rd04_a_redacted_key_never_gets_a_read_of_its_value() {
    for q in [
        r#"{"get":{"keys":["app:secret:token"],"columns":["key","type","value","redacted"],"value":"base64"}}"#,
        r#"{"scan":{"pattern":"app:*","limit":100,"columns":["key","value","redacted"],"value":"base64"}}"#,
    ] {
        let fake = model().fake();
        let f = exec(&fake, q).await.unwrap();
        let v = values(&f);
        let keys = v[0].as_array().unwrap();
        let at = keys.iter().position(|k| k == "app:secret:token").unwrap();
        assert_eq!(v[v.as_array().unwrap().len() - 1][at], json!(true));
        assert!(v.as_array().unwrap().iter().all(|col| col[at] != json!("czNjcjN0LXZhbHVl")));
        for c in fake.seen().iter().flatten() {
            assert!(!(reads_content(c) && key_of(c) == Some(&b"app:secret:token"[..])), "{c:?}");
        }
    }
}

#[tokio::test]
async fn rd04_get_with_the_columns_key_and_redacted_only_sends_no_command() {
    let fake = model().fake();
    let f =
        exec(&fake, r#"{"get":{"keys":["app:secret:token","app:str"],"columns":["key","redacted"]}}"#).await.unwrap();
    assert_eq!(values(&f), json!([["app:secret:token", "app:str"], [true, false]]));
    assert!(fake.seen().is_empty());
    // The column ttl_ms needs PTTL only.
    let fake = model().fake();
    exec(&fake, r#"{"get":{"keys":["app:str"],"columns":["ttl_ms"]}}"#).await.unwrap();
    assert_eq!(names_of(&fake.seen()), [vec!["PTTL"]]);
}

#[tokio::test]
async fn rd04_the_modes_text_and_base64_and_a_value_that_is_not_utf8() {
    let fake = model().fake();
    let f = exec(&fake, r#"{"get":{"keys":["app:bin"],"columns":["value"],"value":"base64"}}"#).await.unwrap();
    assert_eq!(values(&f), json!([["/wBB"]]));
    assert_eq!(f.columns[0].type_text, "base64");
    let fake = model().fake();
    let e = exec(&fake, r#"{"get":{"keys":["app:bin"],"columns":["value"],"value":"text"}}"#).await.unwrap_err();
    assert_eq!((e.code(), e.redis_code()), ("query_error", Some(None)));
    assert!(e.message().contains("app:bin") && e.message().contains("base64"), "{}", e.message());
    // A fault of the frame after the whole reply keeps the connection: it goes back to the pool (8f.8).
    assert_eq!((fake.released(), fake.closed()), (1, 0));
}

#[tokio::test]
async fn rd06_a_reply_of_getrange_above_max_value_bytes_gives_query_limit() {
    let mut c = config();
    c.max_value_bytes = 4;
    // A value of exactly `max_value_bytes` bytes passes.
    let mut m = Model::new();
    m.put("app:a", s("abcd"), -1);
    let fake = m.fake();
    let p = plan(r#"{"get":{"keys":["app:a"],"columns":["value"],"value":"text"}}"#);
    let f = exec_with(&fake, &p, limits(10, 1 << 20), &c).await.unwrap();
    assert_eq!(values(&f), json!([["abcd"]]));
    assert!(matches!(fake.seen()[1][0], RedisCommand::GetRange { end: 4, .. }));
    // GETRANGE gives `max_value_bytes + 1` bytes for a longer value: `422 query_limit`.
    let mut m = Model::new();
    m.put("app:a", s("abcdefgh"), -1);
    let fake = m.fake();
    let e = exec_with(&fake, &p, limits(10, 1 << 20), &c).await.unwrap_err();
    assert_eq!((e.code(), e.limit_name(), e.limit_value()), ("query_limit", Some("max_value_bytes"), Some(4)));
    assert_eq!((fake.released(), fake.closed()), (0, 1));
}

#[tokio::test]
async fn rd06_get_with_more_keys_than_r_gives_the_row_error_before_a_command() {
    let fake = model().fake();
    let p = plan(r#"{"get":{"keys":["app:str","app:ttl","cache:1"],"columns":["key","type"]}}"#);
    let e = exec_with(&fake, &p, limits(2, 1 << 20), &config()).await.unwrap_err();
    assert_eq!((e.code(), e.limit_name(), e.limit_value()), ("query_limit", Some("max_result_rows"), Some(2)));
    assert!(fake.seen().is_empty());
    // The check comes before the connection (L2-09): the query takes none.
    assert_eq!(fake.acquired(), 0);
    let mut l = limits(2, 1 << 20);
    l.rows_from_ceiling = true;
    let e = exec_with(&fake, &p, l, &config()).await.unwrap_err();
    assert_eq!((e.code(), e.ceiling(), e.ceiling_limit()), ("ceiling_exceeded", Some("max_rows"), Some(2)));
    // Exactly R keys pass.
    let p = plan(r#"{"get":{"keys":["app:str","app:ttl"],"columns":["key","type"]}}"#);
    assert_eq!(exec_with(&fake, &p, limits(2, 1 << 20), &config()).await.unwrap().rows, 2);
}

#[tokio::test]
async fn rd06_a_result_above_max_result_bytes_gives_query_limit() {
    let fake = model().fake();
    let p = plan(r#"{"get":{"keys":["app:str","app:ttl"],"columns":["key","value"],"value":"text"}}"#);
    // Each row counts 64 bytes and its cells: the second row goes over 150 bytes.
    let e = exec_with(&fake, &p, limits(10, 150), &config()).await.unwrap_err();
    assert_eq!((e.code(), e.limit_name(), e.limit_value()), ("query_limit", Some("max_result_bytes"), Some(150)));
}

#[test]
fn the_pipelines_of_getrange_hold_about_max_result_bytes() {
    assert_eq!(getrange_batch(16 << 20, 1 << 20), 15);
    assert_eq!(getrange_batch(1 << 20, 1_024), MAX_PIPELINE);
    assert_eq!(getrange_batch(1 << 20, 1 << 20), 1);
    assert_eq!(getrange_batch(10, 1_000), 1);
}

#[tokio::test]
async fn the_pipelines_hold_at_most_64_commands_and_the_rows_keep_the_order_of_the_keys() {
    // 64 keys with TYPE and PTTL: two pipelines of 64 commands.
    let mut m = Model::new();
    let keys: Vec<String> = (0..64).map(|i| format!("app:k{i:02}")).collect();
    for k in &keys {
        m.put(k, s(k), -1);
    }
    let fake = m.clone().fake();
    let list = keys.iter().map(|k| format!("\"{k}\"")).collect::<Vec<_>>().join(",");
    let f = exec(&fake, &format!(r#"{{"get":{{"keys":[{list}],"columns":["key","type","ttl_ms"]}}}}"#)).await.unwrap();
    assert_eq!(f.rows, 64);
    let sizes: Vec<usize> = fake.seen().iter().map(Vec::len).collect();
    assert_eq!(sizes, [64, 64]);
    // A scan of 64 keys with `value`, and a cap of the bytes that holds 3 values in one pipeline of GETRANGE.
    let mut c = config();
    c.max_value_bytes = 300_000;
    let fake = m.fake();
    let p =
        plan(r#"{"scan":{"pattern":"app:*","limit":1000,"columns":["key","type","ttl_ms","value"],"value":"text"}}"#);
    let f = exec_with(&fake, &p, limits(1_000, 1 << 20), &c).await.unwrap();
    assert_eq!(values(&f)[0], json!(keys));
    assert_eq!(values(&f)[3], json!(keys));
    let seen = fake.seen();
    assert!(seen.iter().all(|p| !p.is_empty() && p.len() <= MAX_PIPELINE));
    let gets: Vec<usize> =
        seen.iter().filter(|p| matches!(p[0], RedisCommand::GetRange { .. })).map(Vec::len).collect();
    assert_eq!(gets.iter().sum::<usize>(), 64);
    assert!(gets.iter().all(|n| *n <= 3), "{gets:?}");
}

// ---- scan and count (7.85) ----

#[tokio::test]
async fn rd05_scan_walks_to_the_cursor_zero_and_keeps_each_key_once_in_byte_order() {
    let fake = FakeRedis::new();
    let k = |t: &str| Reply::bulk(t.as_bytes());
    let walk = |cursor: &str, keys: Vec<Reply>| Reply::Array(vec![Reply::bulk(cursor.as_bytes()), Reply::Array(keys)]);
    fake.push_replies(vec![walk("17", vec![k("app:c"), k("app:a")])])
        .push_replies(vec![walk("18446744073709551615", vec![])])
        .push_replies(vec![walk("0", vec![k("app:b"), k("app:a")])]);
    let f = exec(&fake, r#"{"scan":{"pattern":"app:*","type":"string","limit":10,"columns":["key"]}}"#).await.unwrap();
    assert_eq!(values(&f), json!([["app:a", "app:b", "app:c"]]));
    let seen = fake.seen();
    let cursors: Vec<u64> = seen
        .iter()
        .map(|p| match &p[0] {
            RedisCommand::Scan { cursor, pattern, count, key_type } => {
                assert_eq!((pattern.as_str(), *count, key_type.map(|t| t.as_str())), ("app:*", 10, Some("string")));
                *cursor
            }
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(cursors, [0, 17, u64::MAX]);
    assert!(fake.caps_seen().iter().all(ReplyCaps::is_data));
}

#[tokio::test]
async fn rd05_scan_with_a_limit_keeps_the_first_keys_and_count_counts_each_key_once() {
    let fake = model().fake();
    let f = exec(&fake, r#"{"scan":{"pattern":"app:*","limit":3,"columns":["key","type"]}}"#).await.unwrap();
    assert_eq!(values(&f), json!([["app:bin", "app:hash", "app:list"], ["string", "hash", "list"]]));
    // The commands of the rows go for the kept keys only.
    let seen = fake.seen();
    let typed: Vec<&[u8]> = seen
        .iter()
        .flatten()
        .filter_map(|c| match c {
            RedisCommand::Type { key } => Some(key.as_bytes()),
            _ => None,
        })
        .collect();
    assert_eq!(typed, [&b"app:bin"[..], b"app:hash", b"app:list"]);
    let fake = model().fake();
    let f = exec(&fake, r#"{"count":{"pattern":"app:*"}}"#).await.unwrap();
    assert_eq!((names(&f), values(&f)), (vec!["keys".to_owned()], json!([[8]])));
    let f = exec(&fake, r#"{"count":{"pattern":"app:*","type":"string"}}"#).await.unwrap();
    assert_eq!(values(&f), json!([[4]]));
}

#[tokio::test]
async fn rd05_the_set_of_count_above_max_result_bytes_gives_query_limit() {
    let fake = model().fake();
    // 8 keys of 7 to 16 bytes, plus 64 bytes for each: above 500 bytes.
    let e = exec_with(&fake, &plan(r#"{"count":{"pattern":"app:*"}}"#), limits(10, 500), &config()).await.unwrap_err();
    assert_eq!((e.code(), e.limit_name(), e.limit_value()), ("query_limit", Some("max_result_bytes"), Some(500)));
}

#[tokio::test]
async fn rd06_a_scan_with_more_keys_than_r_gives_the_row_error_and_no_command_of_a_row() {
    let fake = model().fake();
    let p = plan(r#"{"scan":{"pattern":"app:*","limit":100,"columns":["key","type"]}}"#);
    let e = exec_with(&fake, &p, limits(5, 1 << 20), &config()).await.unwrap_err();
    assert_eq!((e.code(), e.limit_name(), e.limit_value()), ("query_limit", Some("max_result_rows"), Some(5)));
    assert!(fake.seen().iter().flatten().all(|c| matches!(c, RedisCommand::Scan { .. })));
    // Exactly R keys pass, and a limit below R keeps the first keys with no error.
    let f = exec_with(&fake, &p, limits(8, 1 << 20), &config()).await.unwrap();
    assert_eq!(f.rows, 8);
    let p = plan(r#"{"scan":{"pattern":"app:*","limit":5,"columns":["key"]}}"#);
    assert_eq!(exec_with(&fake, &p, limits(5, 1 << 20), &config()).await.unwrap().rows, 5);
}

#[tokio::test]
async fn rd12_a_walk_that_needs_more_than_max_scan_steps_calls_gives_query_limit() {
    let mut c = config();
    c.max_scan_steps = 3;
    // A cursor that never ends: three calls, then the error, and no part of a result.
    let fake = FakeRedis::new();
    fake.set_handler(|_| Ok(vec![Reply::Array(vec![Reply::bulk(b"5"), Reply::Array(vec![Reply::bulk(b"app:x")])])]));
    for q in [
        r#"{"scan":{"pattern":"app:*","limit":10,"columns":["key"]}}"#,
        r#"{"count":{"pattern":"app:*"}}"#,
        r#"{"set":{"key":"app:set","limit":10,"value":"text"}}"#,
    ] {
        let before = fake.seen().len();
        let e = exec_with(&fake, &plan(q), limits(100, 1 << 20), &c).await.unwrap_err();
        assert_eq!(
            (e.code(), e.limit_name(), e.limit_value()),
            ("query_limit", Some("max_scan_steps"), Some(3)),
            "{q}"
        );
        assert_eq!(fake.seen().len() - before, 3, "{q}");
    }
    // A walk that ends at the third call passes.
    let mut m = model();
    m.put("cache:3", s("three"), -1);
    m.page = 1;
    let fake = m.fake();
    let f = exec_with(
        &fake,
        &plan(r#"{"scan":{"pattern":"cache:*","limit":10,"columns":["key"]}}"#),
        limits(100, 1 << 20),
        &c,
    )
    .await
    .unwrap();
    assert_eq!(values(&f), json!([["cache:1", "cache:2", "cache:3"]]));
    assert_eq!(fake.seen().len(), 3);
}

#[tokio::test]
async fn rd12_a_bad_cursor_a_bad_form_and_a_key_outside_the_prefix_give_source_bad_response() {
    let walk = |cursor: Reply, keys: Vec<Reply>| Reply::Array(vec![cursor, Reply::Array(keys)]);
    let cases = [
        walk(Reply::bulk(b"abc"), vec![]),
        walk(Reply::bulk(b"01"), vec![]),
        walk(Reply::bulk(b"-1"), vec![]),
        walk(Reply::bulk(b""), vec![]),
        walk(Reply::bulk(b"18446744073709551616"), vec![]),
        walk(Reply::Integer(0), vec![]),
        walk(Reply::bulk(b"0"), vec![Reply::bulk(b"other:x")]),
        walk(Reply::bulk(b"0"), vec![Reply::Integer(3)]),
        Reply::Array(vec![Reply::bulk(b"0")]),
        Reply::bulk(b"0"),
    ];
    for (i, reply) in cases.into_iter().enumerate() {
        let fake = FakeRedis::new();
        fake.push_replies(vec![reply]);
        let e = exec(&fake, r#"{"scan":{"pattern":"app:*","limit":10,"columns":["key"]}}"#).await.unwrap_err();
        assert_eq!((e.code(), e.http_status()), ("source_bad_response", 502), "case {i}");
        assert!(!e.message().contains("other:x"), "{}", e.message());
    }
    // A key that is not UTF-8 gives `query_error`, and the message names the pattern only.
    let fake = FakeRedis::new();
    fake.push_replies(vec![walk(Reply::bulk(b"0"), vec![Reply::bulk(b"app:\xff")])]);
    let e = exec(&fake, r#"{"scan":{"pattern":"app:*","limit":10,"columns":["key"]}}"#).await.unwrap_err();
    assert_eq!((e.code(), e.redis_code()), ("query_error", Some(None)));
    assert!(e.message().contains("app:*"), "{}", e.message());
    // An odd count of items in a reply of HSCAN.
    let fake = FakeRedis::new();
    fake.push_replies(vec![walk(Reply::bulk(b"0"), vec![Reply::bulk(b"f")])]);
    let e = exec(&fake, r#"{"hash":{"key":"app:hash","limit":10,"value":"text"}}"#).await.unwrap_err();
    assert_eq!(e.code(), "source_bad_response");
}

// ---- hash, list, set and zset (7.86) ----

#[tokio::test]
async fn rd07_hash_with_fields_sends_one_hmget_and_gives_one_row() {
    let fake = model().fake();
    let q = r#"{"hash":{"key":"app:hash","fields":[{"field":"f1","type":"text"},{"field":"n","type":"number"},{"field":"absent","type":"base64"}]}}"#;
    let f = exec(&fake, q).await.unwrap();
    assert_eq!(
        (names(&f), values(&f)),
        (vec!["f1".to_owned(), "n".to_owned(), "absent".to_owned()], json!([["v1"], [12.5], [null]]))
    );
    let seen = fake.seen();
    assert_eq!(names_of(&seen), [vec!["HMGET"]]);
    let RedisCommand::HmGet { fields, .. } = &seen[0][0] else { panic!() };
    assert_eq!(fields, &[Bytes::from_static(b"f1"), Bytes::from_static(b"n"), Bytes::from_static(b"absent")]);
    assert!(fake.caps_seen()[0].is_data());
    // A field of another type: `query_error` with `redis_code` null and no byte of the value.
    let e = exec(&fake, r#"{"hash":{"key":"app:hash","fields":[{"field":"f1","type":"number"}]}}"#).await.unwrap_err();
    assert_eq!((e.code(), e.redis_code()), ("query_error", Some(None)));
    assert!(!e.message().contains("v1"));
}

#[tokio::test]
async fn rd07_hash_without_fields_walks_hscan_in_byte_order() {
    let mut m = model();
    m.page = 1;
    let fake = m.fake();
    let f = exec(&fake, r#"{"hash":{"key":"app:hash","limit":2,"value":"text"}}"#).await.unwrap();
    assert_eq!(
        (names(&f), values(&f)),
        (vec!["field".to_owned(), "value".to_owned()], json!([["f1", "f2"], ["v1", "v2"]]))
    );
    let seen = fake.seen();
    assert_eq!(seen.len(), 3);
    assert!(matches!(&seen[1][0], RedisCommand::HScan { cursor: 1, count: 10, .. }));
    // A field that a walk gives two times gives one row, with the first value.
    let fake = FakeRedis::new();
    let pairs = |items: &[&str]| Reply::Array(items.iter().map(|x| Reply::bulk(x.as_bytes())).collect());
    fake.push_replies(vec![Reply::Array(vec![Reply::bulk(b"9"), pairs(&["f", "first"])])])
        .push_replies(vec![Reply::Array(vec![Reply::bulk(b"0"), pairs(&["f", "second", "e", "x"])])]);
    let f = exec(&fake, r#"{"hash":{"key":"app:hash","limit":10,"value":"text"}}"#).await.unwrap();
    assert_eq!(values(&f), json!([["e", "f"], ["x", "first"]]));
}

#[tokio::test]
async fn rd07_list_asks_min_n_r_plus_1_items_from_the_head_or_the_tail() {
    let fake = model().fake();
    let f = exec(&fake, r#"{"list":{"key":"app:list","first":2,"value":"text"}}"#).await.unwrap();
    assert_eq!((names(&f), values(&f)), (vec!["index".to_owned(), "value".to_owned()], json!([[0, 1], ["a", "b"]])));
    let f = exec(&fake, r#"{"list":{"key":"app:list","last":2,"value":"base64"}}"#).await.unwrap();
    assert_eq!(values(&f), json!([[-2, -1], ["Yw==", "ZA=="]]));
    let ranges: Vec<(i64, i64)> = fake
        .seen()
        .iter()
        .map(|p| match &p[0] {
            RedisCommand::LRange { start, stop, .. } => (*start, *stop),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(ranges, [(0, 1), (-2, -1)]);
    // N = 1,000,000,000 and R = 3: the range asks 4 items, and the fourth is the overflow.
    let fake = model().fake();
    let p = plan(r#"{"list":{"key":"app:list","first":1000000000,"value":"text"}}"#);
    let e = exec_with(&fake, &p, limits(3, 1 << 20), &config()).await.unwrap_err();
    assert_eq!((e.limit_name(), e.limit_value()), (Some("max_result_rows"), Some(3)));
    assert!(matches!(fake.seen()[0][0], RedisCommand::LRange { start: 0, stop: 3, .. }));
    assert_eq!(exec_with(&fake, &p, limits(4, 1 << 20), &config()).await.unwrap().rows, 4);
    // A reply with more items than the range asks is a bad reply.
    let fake = FakeRedis::new();
    fake.push_replies(vec![Reply::Array(vec![Reply::bulk(b"a"), Reply::bulk(b"b"), Reply::bulk(b"c")])]);
    let e = exec(&fake, r#"{"list":{"key":"app:list","first":2,"value":"text"}}"#).await.unwrap_err();
    assert_eq!(e.code(), "source_bad_response");
}

/// A range asks `min(N, R + 1, B + 1)` items, with `B` = `max_result_bytes` / 64: a row counts 64 bytes at least,
/// so the item `B + 1` always breaks the byte cap (8f.7, L2-08). Before the fix the range asked `R + 1` items.
#[tokio::test]
async fn a_range_asks_at_most_b_plus_1_items_for_the_byte_cap() {
    let mut m = Model::new();
    m.put("app:long", Val::List((0..50).map(|i| format!("i{i}").into_bytes()).collect()), -1);
    m.put("app:z", Val::ZSet((0..50).map(|i| (format!("m{i:02}").into_bytes(), b"1".to_vec())).collect()), -1);
    // R = 1,000 and max_result_bytes = 640: B = 10.
    let fake = m.clone().fake();
    for q in [
        r#"{"list":{"key":"app:long","first":1000,"value":"text"}}"#,
        r#"{"list":{"key":"app:long","last":1000,"value":"text"}}"#,
        r#"{"zset":{"key":"app:z","order":"lowest_first","limit":1000,"value":"text"}}"#,
        r#"{"zset":{"key":"app:z","order":"highest_first","limit":1000,"value":"text"}}"#,
    ] {
        let e = exec_with(&fake, &plan(q), limits(1_000, 640), &config()).await.unwrap_err();
        assert_eq!((e.limit_name(), e.limit_value()), (Some("max_result_bytes"), Some(640)), "{q}");
    }
    let asked: Vec<(i64, i64)> = fake
        .seen()
        .iter()
        .map(|p| match &p[0] {
            RedisCommand::LRange { start, stop, .. } => (*start, *stop),
            RedisCommand::ZRange { stop, .. } => (0, *stop),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(asked, [(0, 10), (-11, -1), (0, 10), (0, 10)]);
    // R + 1 is smaller than B + 1: R wins, as before.
    let fake = m.fake();
    let p = plan(r#"{"list":{"key":"app:long","first":1000,"value":"text"}}"#);
    exec_with(&fake, &p, limits(3, 1 << 20), &config()).await.unwrap_err();
    assert!(matches!(fake.seen()[0][0], RedisCommand::LRange { start: 0, stop: 3, .. }));
}

#[tokio::test]
async fn rd07_set_walks_sscan_and_zset_asks_one_range_in_both_orders() {
    let fake = model().fake();
    let f = exec(&fake, r#"{"set":{"key":"app:set","limit":10,"value":"text"}}"#).await.unwrap();
    assert_eq!((names(&f), values(&f)), (vec!["member".to_owned()], json!([["m1", "m2", "m3"]])));
    assert!(fake.seen().iter().all(|p| matches!(p[0], RedisCommand::SScan { count: 10, .. })));
    let fake = model().fake();
    let f =
        exec(&fake, r#"{"zset":{"key":"app:zset","order":"lowest_first","limit":3,"value":"text"}}"#).await.unwrap();
    assert_eq!(names(&f), ["rank", "member", "score"]);
    assert_eq!(values(&f), json!([[1, 2, 3], ["low", "c", "a"], ["-inf", 0.1, 1]]));
    let f =
        exec(&fake, r#"{"zset":{"key":"app:zset","order":"highest_first","limit":2,"value":"text"}}"#).await.unwrap();
    assert_eq!(values(&f), json!([[1, 2], ["top", "b"], ["inf", 1]]));
    let stops: Vec<(i64, bool)> = fake
        .seen()
        .iter()
        .map(|p| match &p[0] {
            RedisCommand::ZRange { stop, rev, .. } => (*stop, *rev),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(stops, [(2, false), (1, true)]);
    // limit above R: the range asks R + 1 members, and the last one is the overflow.
    let e = exec_with(
        &fake,
        &plan(r#"{"zset":{"key":"app:zset","order":"lowest_first","limit":100,"value":"text"}}"#),
        limits(2, 1 << 20),
        &config(),
    )
    .await
    .unwrap_err();
    assert_eq!((e.limit_name(), e.limit_value()), (Some("max_result_rows"), Some(2)));
    assert!(matches!(fake.seen().last().unwrap()[0], RedisCommand::ZRange { stop: 2, .. }));
}

#[tokio::test]
async fn rd07_a_key_of_another_type_gives_query_error_wrongtype_and_a_key_that_does_not_exist_no_row() {
    for q in [
        r#"{"hash":{"key":"app:list","limit":10,"value":"text"}}"#,
        r#"{"hash":{"key":"app:list","fields":[{"field":"a","type":"text"}]}}"#,
        r#"{"list":{"key":"app:hash","first":2,"value":"text"}}"#,
        r#"{"set":{"key":"app:str","limit":10,"value":"text"}}"#,
        r#"{"zset":{"key":"app:set","order":"lowest_first","limit":2,"value":"text"}}"#,
    ] {
        let fake = model().fake();
        let e = exec(&fake, q).await.unwrap_err();
        assert_eq!((e.code(), e.http_status(), e.redis_code()), ("query_error", 422, Some(Some("WRONGTYPE"))), "{q}");
        assert!(e.message().contains("on the key app:"), "{}", e.message());
        // The error reply came in full: the connection goes back to the pool (8f.8).
        assert_eq!((fake.released(), fake.closed()), (1, 0));
    }
    let fake = model().fake();
    for (q, rows) in [
        (r#"{"hash":{"key":"app:none","limit":10,"value":"text"}}"#, 0),
        (r#"{"hash":{"key":"app:none","fields":[{"field":"a","type":"text"}]}}"#, 1),
        (r#"{"list":{"key":"app:none","first":2,"value":"text"}}"#, 0),
        (r#"{"set":{"key":"app:none","limit":10,"value":"text"}}"#, 0),
        (r#"{"zset":{"key":"app:none","order":"lowest_first","limit":2,"value":"text"}}"#, 0),
    ] {
        assert_eq!(exec(&fake, q).await.unwrap().rows, rows, "{q}");
    }
}

#[tokio::test]
async fn rd07_a_member_that_is_not_utf8_in_the_mode_text_gives_query_error_with_no_byte_of_the_value() {
    let mut m = Model::new();
    m.put("app:s", Val::Set(vec![b"secret\xff".to_vec()]), -1);
    let fake = m.fake();
    let e = exec(&fake, r#"{"set":{"key":"app:s","limit":10,"value":"text"}}"#).await.unwrap_err();
    assert_eq!((e.code(), e.redis_code()), ("query_error", Some(None)));
    assert!(!e.message().contains("secret"), "{}", e.message());
    let f = exec(&fake, r#"{"set":{"key":"app:s","limit":10,"value":"base64"}}"#).await.unwrap();
    assert_eq!(values(&f), json!([["c2VjcmV0/w=="]]));
}

/// A key of a walk of SCAN comes from the server: an error of a command of its row, and a value that is not
/// UTF-8, name the pattern of the query and never the key (7.88, L3-01).
#[tokio::test]
async fn an_error_on_a_key_of_a_scan_names_the_pattern_and_never_the_key() {
    let hostile = "app:TOKEN\u{202e}x";
    let mut m = Model::new();
    m.put(hostile, Val::Str(vec![0xff]), -1);
    let fake = m.clone().fake();
    let e = exec(&fake, r#"{"scan":{"pattern":"app:*","limit":10,"columns":["key","value"],"value":"text"}}"#)
        .await
        .unwrap_err();
    assert_eq!((e.code(), e.redis_code()), ("query_error", Some(None)));
    assert!(!e.message().contains("TOKEN") && !e.message().contains('\u{202e}'), "{}", e.message());
    assert!(e.message().contains("app:*"), "{}", e.message());
    // An error reply on GETRANGE of a scanned key.
    m.put("app:a\u{1b}b", Val::Str(b"v".to_vec()), -1);
    let model = m.clone();
    let fake = FakeRedis::new();
    fake.set_handler(move |commands| {
        Ok(commands
            .iter()
            .map(|c| match c {
                RedisCommand::GetRange { .. } => Reply::error("WRONGTYPE"),
                other => model.answer(other),
            })
            .collect())
    });
    let e = exec(&fake, r#"{"scan":{"pattern":"app:*","limit":10,"columns":["key","value"],"value":"text"}}"#)
        .await
        .unwrap_err();
    assert_eq!((e.code(), e.redis_code()), ("query_error", Some(Some("WRONGTYPE"))));
    assert!(!e.message().contains("TOKEN") && !e.message().contains('\u{202e}'), "{}", e.message());
    assert!(e.message().contains("on a key of the pattern app:*"), "{}", e.message());
    // A key of the query `get` is named, in printable ASCII only.
    let e =
        exec(&fake, r#"{"get":{"keys":["app:a\u001bb"],"columns":["key","value"],"value":"text"}}"#).await.unwrap_err();
    assert!(e.message().contains("on the key app:a?b"), "{}", e.message());
}

// ---- info, dbsize and slowlog (7.84) ----

#[tokio::test]
async fn rd02_info_and_dbsize_give_their_frames_with_the_control_caps() {
    let fake = model().fake();
    let f = exec(&fake, r#"{"info":{"section":"server","fields":[{"field":"redis_version","type":"text"},{"field":"uptime_in_seconds","type":"number"}]}}"#)
        .await
        .unwrap();
    assert_eq!(values(&f), json!([["8.12.0"], [13]]));
    let f = exec(&fake, r#"{"info":{"section":"server"}}"#).await.unwrap();
    assert_eq!(names(&f), ["name", "value", "text"]);
    assert!(f.rows > 10);
    let f = exec(&fake, r#"{"dbsize":{}}"#).await.unwrap();
    assert_eq!(values(&f), json!([[10]]));
    assert_eq!(names_of(&fake.seen()), [vec!["INFO"], vec!["INFO"], vec!["DBSIZE"]]);
    assert!(fake.caps_seen().iter().all(|c| !c.is_data()));
    // Another form of a reply is a bad reply.
    let fake = FakeRedis::new();
    fake.push_replies(vec![Reply::Integer(1)]).push_replies(vec![Reply::bulk(b"1")]);
    assert_eq!(exec(&fake, r#"{"info":{"section":"server"}}"#).await.unwrap_err().code(), "source_bad_response");
    assert_eq!(exec(&fake, r#"{"dbsize":{}}"#).await.unwrap_err().code(), "source_bad_response");
}

fn slow_entry(id: i64, args: &[&[u8]]) -> Reply {
    Reply::Array(vec![
        Reply::Integer(id),
        Reply::Integer(1_700_000_000),
        Reply::Integer(25),
        Reply::Array(args.iter().map(|a| Reply::bulk(a)).collect()),
        Reply::bulk(b"10.0.0.7:5555"),
        Reply::bulk(b"client-name"),
    ])
}

#[tokio::test]
async fn rd15_slowlog_gives_the_name_of_the_command_and_no_argument() {
    let fake = FakeRedis::new();
    fake.push_replies(vec![Reply::Array(vec![
        slow_entry(7, &[b"SET", b"app:token", b"s3cr3t-value"]),
        slow_entry(6, &[b"GET", b"app:x"]),
    ])]);
    let f = exec(&fake, r#"{"slowlog":{"count":5}}"#).await.unwrap();
    assert_eq!(names(&f), ["id", "time", "duration_us", "command"]);
    assert_eq!(values(&f), json!([[7, 6], [1_700_000_000, 1_700_000_000], [25, 25], ["SET", "GET"]]));
    let text = f.to_json();
    for secret in ["s3cr3t", "app:token", "10.0.0.7", "client-name"] {
        assert!(!text.contains(secret), "{secret}");
    }
    assert!(matches!(fake.seen()[0][0], RedisCommand::SlowlogGet { count: 5 }));
    // An entry of another form: no argument, a name that is not UTF-8, or 3 items.
    for entry in [
        slow_entry(1, &[]),
        slow_entry(1, &[b"\xff"]),
        Reply::Array(vec![Reply::Integer(1), Reply::Integer(2), Reply::Integer(3)]),
        Reply::Array(vec![
            Reply::Integer(1),
            Reply::Integer(2),
            Reply::Integer(3),
            Reply::Array(vec![Reply::Integer(4)]),
        ]),
    ] {
        let fake = FakeRedis::new();
        fake.push_replies(vec![Reply::Array(vec![entry])]);
        let e = exec(&fake, r#"{"slowlog":{"count":5}}"#).await.unwrap_err();
        assert_eq!(e.code(), "source_bad_response");
    }
}

/// A reply of SLOWLOG GET with more entries than `count` gives `502 source_bad_response` (7.84, L2-11).
#[tokio::test]
async fn a_slow_log_with_more_entries_than_the_count_is_a_bad_reply() {
    let three = || Reply::Array((1..=3).map(|i| slow_entry(i, &[b"GET", b"app:x"])).collect());
    let fake = FakeRedis::new();
    fake.push_replies(vec![three()]);
    let e = exec(&fake, r#"{"slowlog":{"count":1}}"#).await.unwrap_err();
    assert_eq!(e.code(), "source_bad_response");
    // The count itself passes.
    let fake = FakeRedis::new();
    fake.push_replies(vec![three()]);
    assert_eq!(exec(&fake, r#"{"slowlog":{"count":3}}"#).await.unwrap().rows, 3);
}

/// A plan of a range of 0 items never sends `LRANGE <key> 0 -1` or `ZRANGE <key> 0 -1`: that range is the
/// whole list or set. The grammar never makes such a plan; the guard refuses it before a command.
#[tokio::test]
async fn a_plan_of_a_range_of_0_items_sends_no_command() {
    let key = || crate::redis::testkit::lists().check(b"app:list", true).unwrap();
    let plans = [
        RedisPlan::List(ListPlan { key: key(), range: ListRange::First(0), value: hune_core::redis::ValueMode::Text }),
        RedisPlan::List(ListPlan { key: key(), range: ListRange::Last(0), value: hune_core::redis::ValueMode::Text }),
        RedisPlan::ZSet(ZSetPlan {
            key: key(),
            order: ZOrder::LowestFirst,
            limit: 0,
            value: hune_core::redis::ValueMode::Text,
        }),
    ];
    for p in plans {
        let fake = model().fake();
        let e = exec_with(&fake, &p, limits(1_000, 1 << 20), &config()).await.unwrap_err();
        assert_eq!(e.code(), "source_bad_response", "{p:?}");
        assert!(fake.seen().is_empty(), "{p:?}");
    }
}

// ---- The error map of 8f.9 ----

#[tokio::test]
async fn rd12_the_error_prefixes_and_classes_give_the_codes_of_8f9() {
    let q = r#"{"hash":{"key":"app:hash","limit":10,"value":"text"}}"#;
    let reply_cases = [
        ("NOPERM", "source_access_denied", 502),
        ("WRONGPASS", "source_misconfigured", 502),
        ("NOAUTH", "source_misconfigured", 502),
        ("MOVED", "source_misconfigured", 502),
        ("ASK", "source_misconfigured", 502),
        ("CROSSSLOT", "source_misconfigured", 502),
        ("CLUSTERDOWN", "source_misconfigured", 502),
        ("LOADING", "source_unavailable", 503),
        ("BUSY", "source_unavailable", 503),
        ("MASTERDOWN", "source_unavailable", 503),
        ("TRYAGAIN", "source_unavailable", 503),
        ("ERR", "query_error", 422),
        ("SOMETHING_NEW", "query_error", 422),
    ];
    for (prefix, code, status) in reply_cases {
        let fake = FakeRedis::new();
        fake.push_replies(vec![Reply::error(prefix)]);
        let e = exec(&fake, q).await.unwrap_err();
        assert_eq!((e.code(), e.http_status()), (code, status), "{prefix}");
        assert!(!e.message().contains("message of the server"));
        if code == "query_error" {
            assert_eq!(e.redis_code(), Some(Some(prefix)));
        }
        if code == "source_access_denied" {
            assert!(e.query_id().is_some() && e.source_id().is_some());
        }
    }
    let fake = FakeRedis::new();
    fake.push_replies(vec![Reply::Error(None)]);
    assert_eq!(exec(&fake, q).await.unwrap_err().redis_code(), Some(None));
    let class_cases = [
        (RedisError::network("cut"), "source_unavailable"),
        (RedisError::new(RedisErrorClass::Tls, "tls"), "source_unavailable"),
        (RedisError::new(RedisErrorClass::Timeout, "slow"), "source_unavailable"),
        (RedisError::new(RedisErrorClass::Certificate, "cert"), "source_misconfigured"),
        (RedisError::new(RedisErrorClass::Auth, "login"), "source_misconfigured"),
        (RedisError::new(RedisErrorClass::Redirect, "moved"), "source_misconfigured"),
        (RedisError::decode("The Redis server sent a type of RESP3."), "source_bad_response"),
    ];
    for (error, code) in class_cases {
        let fake = FakeRedis::new();
        fake.push_error(error.clone());
        assert_eq!(exec(&fake, q).await.unwrap_err().code(), code, "{error:?}");
        // The same error at the connection.
        let fake = FakeRedis::new();
        fake.push_acquire_error(error.clone());
        assert_eq!(exec(&fake, q).await.unwrap_err().code(), code, "{error:?}");
    }
    // The caps of the client give `query_limit` with the name and the value of the key.
    for (limit, name, value) in [
        (RedisLimit::MaxValueBytes, "max_value_bytes", 1_024),
        (RedisLimit::MaxResultBytes, "max_result_bytes", 1 << 20),
    ] {
        let fake = FakeRedis::new();
        fake.push_error(RedisError::limit(limit));
        let e = exec(&fake, q).await.unwrap_err();
        assert_eq!((e.code(), e.limit_name(), e.limit_value()), ("query_limit", Some(name), Some(value)));
    }
}

// ---- The deadline and the pool (8f.8, 8f.10) ----

#[tokio::test]
async fn rd06_the_deadline_gives_query_timeout_and_closes_the_connection() {
    let fake = FakeRedis::new();
    fake.push(Step::replies(vec![Reply::Integer(1)]).after(Duration::from_secs(10)));
    let mut l = limits(10, 1 << 20);
    l.max_execution_time = Duration::from_millis(200);
    let started = std::time::Instant::now();
    let e = exec_with(&fake, &plan(r#"{"dbsize":{}}"#), l, &config()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("query_timeout", 504));
    assert!(started.elapsed() < Duration::from_secs(3));
    assert_eq!((fake.acquired(), fake.released(), fake.closed()), (1, 0, 1));
    // With the ceiling `max_duration`: `403 ceiling_exceeded`.
    fake.push(Step::replies(vec![Reply::Integer(1)]).after(Duration::from_secs(10)));
    l.time_from_ceiling = true;
    let e = exec_with(&fake, &plan(r#"{"dbsize":{}}"#), l, &config()).await.unwrap_err();
    assert_eq!((e.code(), e.ceiling()), ("ceiling_exceeded", Some("max_duration")));
}

/// On a runtime of one thread, another task runs between two replies of a walk: the plan gives the runtime a turn
/// after each reply (8f.8). The fake client answers at once, so only the turn of the plan lets the task run.
#[tokio::test(flavor = "current_thread")]
async fn the_plan_gives_the_runtime_a_turn_after_each_reply() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    let flag = Arc::new(AtomicBool::new(false));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let fake = FakeRedis::new();
    {
        let (flag, seen) = (flag.clone(), seen.clone());
        fake.set_handler(move |_| {
            let mut seen = seen.lock().unwrap();
            seen.push(flag.load(Ordering::SeqCst));
            let cursor: &[u8] = if seen.len() == 1 { b"1" } else { b"0" };
            Ok(vec![Reply::Array(vec![Reply::bulk(cursor), Reply::Array(vec![])])])
        });
    }
    let task_flag = flag.clone();
    let task = tokio::spawn(async move { task_flag.store(true, Ordering::SeqCst) });
    exec(&fake, r#"{"count":{"pattern":"app:*"}}"#).await.unwrap();
    assert_eq!(*seen.lock().unwrap(), [false, true]);
    task.await.unwrap();
}

// ---- The real client on the fake server (RD12) ----

fn wire_options(port: u16, password: &str) -> ConnectOptions {
    ConnectOptions {
        host: "127.0.0.1".to_owned(),
        port,
        tls_mode: crate::config::RedisTlsMode::Disable,
        tls_ca_pem: None,
        user: "hune_ro".to_owned(),
        password: Secret::new(password),
        max_idle: 4,
        connect_timeout: Duration::from_secs(5),
    }
}

/// A fake server with the login of `hune_ro` that answers each command after the login with `inner`.
async fn server(password: &str, inner: impl Fn(&fake_server::Request) -> Action + Send + Sync + 'static) -> FakeServer {
    FakeServer::start(with_login("hune_ro", password, handler(inner))).await
}

async fn wire_exec(
    server: &FakeServer,
    password: &str,
    text: &str,
    c: &RedisSourceConfig,
) -> Result<Frame, SourceError> {
    let client = WireClient::connect(wire_options(server.port(), password)).await.unwrap();
    exec_with(&client, &plan(text), limits(100, 1 << 20), c).await
}

#[tokio::test]
async fn rd12_the_fake_server_cases_through_the_plan() {
    let pw = random_text();
    let mut c = config();
    c.max_value_bytes = 16;
    c.max_scan_steps = 4;
    let scan = r#"{"scan":{"pattern":"app:*","limit":10,"columns":["key"]}}"#;
    let get = r#"{"get":{"keys":["app:a"],"columns":["value"],"value":"text"}}"#;
    let cases: Vec<(&str, Vec<u8>, &str, Option<&str>)> = vec![
        // A cut connection in a reply.
        (scan, b"*2\r\n$1\r\n0\r\n*1\r\n$5\r\napp".to_vec(), "source_unavailable", None),
        // A reply of a type of RESP3.
        (scan, b"%1\r\n+a\r\n+b\r\n".to_vec(), "source_bad_response", None),
        // A bulk length above `max_value_bytes`, before its bytes.
        (scan, b"*2\r\n$1\r\n0\r\n*1\r\n$100\r\n".to_vec(), "query_limit", Some("max_value_bytes")),
        // An array count of 2^62 has more than 18 digits: a fault of the format. A count of 2^40 is above the cap of
        // the reply. Neither reserves memory.
        (scan, b"*4611686018427387904\r\n".to_vec(), "source_bad_response", None),
        (scan, b"*1099511627776\r\n".to_vec(), "query_limit", Some("max_result_bytes")),
        // Five levels of arrays.
        (scan, b"*1\r\n*1\r\n*1\r\n*1\r\n*1\r\n:1\r\n".to_vec(), "source_bad_response", None),
        // A cursor that is not digits, and a key outside the prefix.
        (scan, replies::scan("x1", &[]), "source_bad_response", None),
        (scan, replies::scan("0", &[b"other:1".as_slice()]), "source_bad_response", None),
        // MOVED, NOPERM and LOADING.
        (scan, replies::error("MOVED 3999 10.0.0.9:6381"), "source_misconfigured", None),
        (
            scan,
            replies::error("NOPERM this user has no permissions to run the 'scan' command"),
            "source_access_denied",
            None,
        ),
        (scan, replies::error("LOADING Redis is loading the dataset in memory"), "source_unavailable", None),
    ];
    for (q, bytes, code, limit) in cases {
        let s = server(&pw, move |_| Action::ReplyAndClose(bytes.clone())).await;
        let e = wire_exec(&s, &pw, q, &c).await.unwrap_err();
        assert_eq!((e.code(), e.limit_name()), (code, limit), "{code}");
        assert!(!e.message().contains("10.0.0.9") && !e.message().contains("permissions"), "{}", e.message());
    }
    // A cursor that never ends: `max_scan_steps` calls on one connection, then `query_limit`.
    let s = server(&pw, |_| Action::Reply(replies::scan("7", &[b"app:x".as_slice()]))).await;
    let e = wire_exec(&s, &pw, scan, &c).await.unwrap_err();
    assert_eq!((e.limit_name(), e.limit_value()), (Some("max_scan_steps"), Some(4)));
    assert_eq!(s.requests_named("SCAN").len(), 4);
    let first = &s.requests_named("SCAN")[0];
    assert_eq!(
        first.args.iter().map(|a| String::from_utf8_lossy(a).into_owned()).collect::<Vec<_>>(),
        ["SCAN", "0", "MATCH", "app:*", "COUNT", "10"]
    );
    // A reply of GETRANGE of `max_value_bytes + 1` bytes: the decoder refuses it before its bytes.
    let s = server(&pw, |r| match r.name().as_str() {
        "TYPE" => Action::Reply(replies::simple("string")),
        _ => Action::Reply(replies::bulk(&[b'v'; 17])),
    })
    .await;
    let e = wire_exec(&s, &pw, get, &c).await.unwrap_err();
    assert_eq!((e.limit_name(), e.limit_value()), (Some("max_value_bytes"), Some(16)));
    let gr = s.requests_named("GETRANGE");
    assert_eq!(
        gr[0].args.iter().map(|a| String::from_utf8_lossy(a).into_owned()).collect::<Vec<_>>(),
        ["GETRANGE", "app:a", "0", "16"]
    );
}

#[tokio::test]
async fn rd12_a_slow_server_gives_query_timeout_the_server_sees_the_close_and_the_pool_stays_clean() {
    let pw = random_text();
    let s = server(&pw, |r| match r.name().as_str() {
        "DBSIZE" => Action::Hang,
        _ => Action::Reply(replies::integer(3)),
    })
    .await;
    let client = WireClient::connect(wire_options(s.port(), &pw)).await.unwrap();
    let mut l = limits(10, 1 << 20);
    l.max_execution_time = Duration::from_millis(300);
    let e = exec_with(&client, &plan(r#"{"dbsize":{}}"#), l, &config()).await.unwrap_err();
    assert_eq!(e.code(), "query_timeout");
    assert!(s.wait_closed(1).await, "the server sees the close of the connection");
    assert_eq!(client.idle(), 0);
    // A good query after it opens a new connection, and gives it back to the pool.
    let f =
        exec_with(&client, &plan(r#"{"get":{"keys":["app:a"],"columns":["ttl_ms"]}}"#), limits(10, 1 << 20), &config())
            .await
            .unwrap();
    assert_eq!(values(&f), json!([[3]]));
    assert_eq!((s.connections(), client.idle()), (2, 1));
}

#[tokio::test]
async fn a_cancelled_query_closes_its_connection_and_never_returns_it_to_the_pool() {
    let pw = random_text();
    let s = server(&pw, |r| match r.name().as_str() {
        "SCAN" => Action::Hang,
        _ => Action::Reply(replies::integer(1)),
    })
    .await;
    let client = std::sync::Arc::new(WireClient::connect(wire_options(s.port(), &pw)).await.unwrap());
    let task = {
        let client = client.clone();
        tokio::spawn(async move {
            exec_with(&*client, &plan(r#"{"count":{"pattern":"app:*"}}"#), limits(10, 1 << 20), &config()).await
        })
    };
    for _ in 0..200 {
        if !s.requests_named("SCAN").is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // The client leaves: the future drops.
    task.abort();
    let _ = task.await;
    assert!(s.wait_closed(1).await, "the server sees the close of the connection");
    assert_eq!(client.idle(), 0);
}
