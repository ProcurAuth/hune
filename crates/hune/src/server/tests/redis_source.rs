// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Redis source in the API: the cases A157 to A161 of 16.9r, the dispatch by the kind of the source,
//! the errors of 6.8, the probe lines and the log line of a query.
//!
//! The tests use the fake client of `hune-source` through `test_connectors`: they need no server. A small model
//! answers the commands of 8f.5 as a server does. The tests with the real client are the ignored cases RD16 of
//! `tests/ci/redissource.sh`.

use super::api::{JSON, NODES, etag_of, fill, key, post_body, put};
use super::authzen_pdp::*;
use super::harness::*;
use super::pg_source::doc_on;
use super::query::{draft_panel, panel_body, post_preview, preview_body};
use crate::server::limits::Timing;
use crate::server::sources::test_connectors;
use hune_core::ids::SourceId;
use hune_core::redis::{InfoSection, KeyLists, KeyPattern, PatternUse};
use hune_source::redis::{FakeRedis, RedisCommand, RedisError, Reply, Step};
use hune_source::{RedisAccountCheck, RedisSourceConfig, RedisTlsMode, Uuid};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

const SCAN: &str = r#"{"scan":{"pattern":"app:*","limit":100,"columns":["key","type"]}}"#;
const DBSIZE: &str = r#"{"dbsize":{}}"#;

/// The rules of the account of 8f.14: the closed list of read commands.
const READ_ONLY: &str =
    "-@all +info +dbsize +scan +type +pttl +getrange +hscan +hmget +lrange +sscan +zrange +slowlog|get +acl|getuser";

/// A text that stands for the hash of the password in the reply of ACL GETUSER. No log line holds it.
const HASH_MARKER: &str = "feedfacefeedfacefeedfacefeedfacefeedfacefeedfacefeedfacefeedface";

/// The settings of a `redis` block that no server serves: the tests give it a fake client. The password is random.
pub(super) fn redis_block(id: &str, label: &str) -> RedisSourceConfig {
    let pattern = |p: &str, u: PatternUse| KeyPattern::parse(p, u).unwrap();
    RedisSourceConfig {
        id: SourceId::parse(id).unwrap(),
        label: label.to_owned(),
        host: "redis-host-marker".to_owned(),
        port: 6379,
        tls_mode: RedisTlsMode::Disable,
        tls_ca_pem: None,
        user: "redis-user-marker".to_owned(),
        password: format!("pw-{}", Uuid::now_v7()),
        account_check: RedisAccountCheck::Acl,
        key_lists: KeyLists::new(
            ["app:*", "cache:*", "hb:a"].iter().map(|p| pattern(p, PatternUse::Keys)).collect(),
            vec![pattern("app:secret:*", PatternUse::Redact)],
        ),
        connect_timeout: Duration::from_secs(2),
        max_execution_time: Duration::from_secs(30),
        max_result_rows: 50_000,
        max_result_bytes: 1 << 20,
        max_value_bytes: 4_096,
        max_scan_steps: 100,
        scan_count: 10,
        max_concurrent: 4,
        queue_wait: Duration::from_secs(1),
        max_concurrent_per_subject: None,
    }
}

/// One value of the model.
#[derive(Debug, Clone)]
enum Val {
    Str(&'static str),
    Hash(Vec<(&'static str, &'static str)>),
    List(Vec<&'static str>),
    Set(Vec<&'static str>),
    /// The members with their scores, by score.
    ZSet(Vec<(&'static str, &'static str)>),
}

impl Val {
    fn type_name(&self) -> &'static str {
        match self {
            Val::Str(_) => "string",
            Val::Hash(_) => "hash",
            Val::List(_) => "list",
            Val::Set(_) => "set",
            Val::ZSet(_) => "zset",
        }
    }
}

/// A model of a server: its keys, and the rules and the key patterns of the account.
struct Model {
    keys: BTreeMap<&'static str, (Val, i64)>,
    commands: String,
    account_keys: String,
}

fn bulks<'a>(items: impl IntoIterator<Item = &'a str>) -> Reply {
    Reply::Array(items.into_iter().map(|i| Reply::bulk(i.as_bytes())).collect())
}

impl Model {
    fn new() -> Model {
        let mut keys = BTreeMap::new();
        keys.insert("app:s1", (Val::Str("hello"), -1));
        keys.insert("app:s2", (Val::Str("world"), 5_000));
        keys.insert("app:secret:t", (Val::Str("secret-value-marker"), -1));
        keys.insert("app:h", (Val::Hash(vec![("f1", "10"), ("f2", "two")]), -1));
        keys.insert("app:l", (Val::List(vec!["a", "b", "c"]), -1));
        keys.insert("app:set", (Val::Set(vec!["x", "y"]), -1));
        keys.insert("app:z", (Val::ZSet(vec![("m1", "1"), ("m2", "2.5")]), -1));
        keys.insert("cache:n", (Val::Str("7"), -1));
        Model { keys, commands: READ_ONLY.to_owned(), account_keys: "~app:* ~cache:* ~hb:a".to_owned() }
    }

    fn acl_reply(&self) -> Reply {
        Reply::Array(vec![
            Reply::bulk(b"flags"),
            bulks(["on", "sanitize-payload"]),
            Reply::bulk(b"passwords"),
            bulks([HASH_MARKER]),
            Reply::bulk(b"commands"),
            Reply::bulk(self.commands.as_bytes()),
            Reply::bulk(b"keys"),
            Reply::bulk(self.account_keys.as_bytes()),
            Reply::bulk(b"channels"),
            Reply::bulk(b""),
            Reply::bulk(b"selectors"),
            Reply::Array(vec![]),
        ])
    }

    fn walk(next: usize, items: Vec<&str>) -> Reply {
        Reply::Array(vec![Reply::bulk(next.to_string().as_bytes()), bulks(items)])
    }

    /// One page of 2 items from `cursor`, in the reverse order: a test sees the sort of the walk.
    fn page<T: Clone>(items: &[T], cursor: u64) -> (usize, Vec<T>) {
        let start = usize::try_from(cursor).unwrap_or(usize::MAX).min(items.len());
        let end = (start + 2).min(items.len());
        (if end >= items.len() { 0 } else { end }, items[start..end].iter().rev().cloned().collect())
    }

    fn answer(&self, c: &RedisCommand) -> Reply {
        let wrong = || Reply::error("WRONGTYPE");
        let get = |key: &[u8]| self.keys.iter().find(|(k, _)| k.as_bytes() == key).map(|(_, v)| v);
        match c {
            RedisCommand::Info { section: InfoSection::Server } => {
                Reply::bulk(b"# Server\r\nredis_version:8.12.0\r\nredis_mode:standalone\r\ntcp_port:6379\r\n\r\n")
            }
            RedisCommand::Info { .. } => Reply::bulk(b"# Memory\r\nused_memory:1024\r\nused_memory_human:1.00K\r\n"),
            RedisCommand::AclGetUser { .. } => self.acl_reply(),
            RedisCommand::DbSize => Reply::Integer(self.keys.len() as i64),
            RedisCommand::SlowlogGet { .. } => Reply::Array(vec![Reply::Array(vec![
                Reply::Integer(12),
                Reply::Integer(1_794_211_300),
                Reply::Integer(1_500),
                bulks(["GET", "arg-marker-5531"]),
                Reply::bulk(b"127.0.0.1:5555"),
                Reply::bulk(b"client-name-marker"),
            ])]),
            RedisCommand::Type { key } => Reply::simple(get(key.as_bytes()).map_or("none", |(v, _)| v.type_name())),
            RedisCommand::Pttl { key } => Reply::Integer(get(key.as_bytes()).map_or(-2, |(_, t)| *t)),
            RedisCommand::GetRange { key, end } => match get(key.as_bytes()) {
                None => Reply::bulk(b""),
                Some((Val::Str(s), _)) => {
                    let n = usize::try_from(*end).unwrap_or(usize::MAX).saturating_add(1).min(s.len());
                    Reply::bulk(&s.as_bytes()[..n])
                }
                Some(_) => wrong(),
            },
            RedisCommand::Scan { cursor, pattern, key_type, .. } => {
                let all: Vec<&str> = self
                    .keys
                    .iter()
                    .filter(|(k, (v, _))| {
                        pattern.matches(k.as_bytes()) && key_type.is_none_or(|t| t.as_str() == v.type_name())
                    })
                    .map(|(k, _)| *k)
                    .collect();
                let (next, items) = Model::page(&all, *cursor);
                Model::walk(next, items)
            }
            RedisCommand::HmGet { key, fields } => match get(key.as_bytes()) {
                None => Reply::Array(fields.iter().map(|_| Reply::Null).collect()),
                Some((Val::Hash(h), _)) => Reply::Array(
                    fields
                        .iter()
                        .map(|f| {
                            h.iter()
                                .find(|(k, _)| k.as_bytes() == &f[..])
                                .map_or(Reply::Null, |(_, v)| Reply::bulk(v.as_bytes()))
                        })
                        .collect(),
                ),
                Some(_) => wrong(),
            },
            RedisCommand::HScan { key, cursor, .. } => match get(key.as_bytes()) {
                None => Model::walk(0, vec![]),
                Some((Val::Hash(h), _)) => {
                    let (next, pairs) = Model::page(h, *cursor);
                    Model::walk(next, pairs.into_iter().flat_map(|(k, v)| [k, v]).collect())
                }
                Some(_) => wrong(),
            },
            RedisCommand::SScan { key, cursor, .. } => match get(key.as_bytes()) {
                None => Model::walk(0, vec![]),
                Some((Val::Set(s), _)) => {
                    let (next, items) = Model::page(s, *cursor);
                    Model::walk(next, items)
                }
                Some(_) => wrong(),
            },
            RedisCommand::LRange { key, start, stop } => match get(key.as_bytes()) {
                None => Reply::Array(vec![]),
                Some((Val::List(l), _)) => {
                    let len = l.len() as i64;
                    let s = if *start < 0 { (len + start).max(0) } else { *start };
                    let e = if *stop < 0 { len + stop } else { (*stop).min(len - 1) };
                    if s > e || s >= len {
                        return Reply::Array(vec![]);
                    }
                    bulks(l[usize::try_from(s).unwrap()..=usize::try_from(e).unwrap()].iter().copied())
                }
                Some(_) => wrong(),
            },
            RedisCommand::ZRange { key, stop, rev } => match get(key.as_bytes()) {
                None => Reply::Array(vec![]),
                Some((Val::ZSet(z), _)) => {
                    let mut items = z.clone();
                    if *rev {
                        items.reverse();
                    }
                    let n = usize::try_from(*stop + 1).unwrap_or(0).min(items.len());
                    bulks(items[..n].iter().flat_map(|(m, s)| [*m, *s]))
                }
                Some(_) => wrong(),
            },
            RedisCommand::Auth { .. } => Reply::error("ERR"),
        }
    }

    /// A fake client that answers with this model.
    fn fake(self) -> FakeRedis {
        let fake = FakeRedis::new();
        let model = Arc::new(Mutex::new(self));
        fake.set_handler(move |commands| {
            let m = model.lock().unwrap_or_else(PoisonError::into_inner);
            Ok(commands.iter().map(|c| m.answer(c)).collect())
        });
        fake
    }
}

/// A fake client of a server that passes the probe and holds the keys of the model.
pub(super) fn healthy() -> FakeRedis {
    Model::new().fake()
}

fn probing() -> Timing {
    Timing { probe_sources: true, ..test_timing() }
}

/// Starts a server with the block `id` and a fake client for it. The probe runs at once.
async fn start_redis(id: &str, edit: impl FnOnce(&mut crate::config::Config)) -> (Harness, FakeRedis) {
    start_redis_with(id, Model::new(), |_| {}, edit).await
}

async fn start_redis_with(
    id: &str,
    model: Model,
    fill_volume: impl FnOnce(&std::path::Path),
    edit: impl FnOnce(&mut crate::config::Config),
) -> (Harness, FakeRedis) {
    let fake = model.fake();
    test_connectors::put_redis(id, fake.clone());
    let h = Harness::start_with(
        probing(),
        |root| {
            fill(root);
            fill_volume(root);
        },
        |c| {
            c.redis_sources.push(redis_block(id, "Cache"));
            edit(c);
        },
    )
    .await;
    wait_state(&h, id, "up").await;
    (h, fake)
}

async fn wait_state(h: &Harness, id: &str, state: &str) {
    for _ in 0..200 {
        if get(h.ops, "/readyz").await.json()["sources"][id] == state {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the source {id} never got the state {state}");
}

fn log(h: &Harness) -> Vec<Value> {
    h.logger.memory_lines().iter().map(|l| serde_json::from_str(l).unwrap()).collect()
}

fn runs(h: &Harness) -> Vec<Value> {
    log(h).into_iter().filter(|v| v["event"] == "query.run").collect()
}

/// Creates a dashboard on the source `source` and gives its etag.
async fn create(h: &Harness, uid: &str, source: &str, sql: &[&str]) -> String {
    let doc = doc_on(uid, source, "table", sql);
    let r = call(h.addr, "POST", "/api/dashboards", &[JSON, ("Idempotency-Key", &key())], &post_body("transit", &doc))
        .await;
    assert_eq!(r.status, 201, "{uid}: {}", r.text());
    etag_of(&r)
}

/// The text of a dashboard whose only variable is the `text` variable `name`.
fn doc_with_name(uid: &str, source: &str, sql: &str) -> String {
    let mut doc: Value = serde_json::from_str(&doc_on(uid, source, "table", &[sql])).unwrap();
    doc["variables"] = json!([{
        "kind": "text", "name": "name", "label": null, "hide": "none", "value_type": "text", "default": ""
    }]);
    serde_json::to_string(&doc).unwrap()
}

async fn run_panel(h: &Harness, uid: &str, etag: &str) -> Resp {
    let url = format!("/api/dashboards/{uid}/panels/1/query");
    call(h.addr, "POST", &url, &[JSON], &panel_body(etag, json!({"variables": {}}))).await
}

fn pointers(r: &Resp) -> Vec<(String, String)> {
    r.json()["error"]["errors"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|e| (e["pointer"].as_str().unwrap().to_owned(), e["code"].as_str().unwrap().to_owned()))
                .collect()
        })
        .unwrap_or_default()
}

fn columns(j: &Value) -> Vec<(String, String, String)> {
    j["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["name"].as_str().unwrap().to_owned(),
                c["type"].as_str().unwrap().to_owned(),
                c["kind"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn cols(list: &[(&str, &str, &str)]) -> Vec<(String, String, String)> {
    list.iter().map(|(n, t, k)| ((*n).to_owned(), (*t).to_owned(), (*k).to_owned())).collect()
}

/// A query text, the name, the type and the kind of each column, and the values of the frame.
type Case = (&'static str, Vec<(&'static str, &'static str, &'static str)>, Value);

#[tokio::test]
async fn a157_a_panel_query_of_each_query_type_gives_its_frame_and_its_kinds() {
    let (h, fake) = start_redis("cache152", |_| {}).await;
    let cases: Vec<Case> = vec![
        (
            r#"{"info":{"section":"memory","fields":[{"field":"used_memory","type":"number"},{"field":"used_memory_human","type":"text"}]}}"#,
            vec![("used_memory", "number", "number"), ("used_memory_human", "text", "text")],
            json!([[1024], ["1.00K"]]),
        ),
        (DBSIZE, vec![("keys", "number", "number")], json!([[8]])),
        (
            r#"{"slowlog":{"count":10}}"#,
            vec![
                ("id", "number", "number"),
                ("time", "time", "time"),
                ("duration_us", "number", "number"),
                ("command", "text", "text"),
            ],
            json!([[12], [1_794_211_300], [1500], ["GET"]]),
        ),
        (
            r#"{"get":{"keys":["app:s1","app:secret:t","app:missing"],"columns":["key","type","ttl_ms","value","redacted"],"value":"text"}}"#,
            vec![
                ("key", "text", "text"),
                ("type", "text", "text"),
                ("ttl_ms", "number", "number"),
                ("value", "text", "text"),
                ("redacted", "bool", "bool"),
            ],
            json!([
                ["app:s1", "app:secret:t", "app:missing"],
                ["string", "string", "none"],
                [null, null, null],
                ["hello", null, null],
                [false, true, false]
            ]),
        ),
        (
            SCAN,
            vec![("key", "text", "text"), ("type", "text", "text")],
            json!([
                ["app:h", "app:l", "app:s1", "app:s2", "app:secret:t", "app:set", "app:z"],
                ["hash", "list", "string", "string", "string", "set", "zset"]
            ]),
        ),
        (r#"{"count":{"pattern":"app:*"}}"#, vec![("keys", "number", "number")], json!([[7]])),
        (
            r#"{"hash":{"key":"app:h","fields":[{"field":"f1","type":"number"},{"field":"f2","type":"text"}]}}"#,
            vec![("f1", "number", "number"), ("f2", "text", "text")],
            json!([[10], ["two"]]),
        ),
        (
            r#"{"hash":{"key":"app:h","limit":10,"value":"text"}}"#,
            vec![("field", "text", "text"), ("value", "text", "text")],
            json!([["f1", "f2"], ["10", "two"]]),
        ),
        (
            r#"{"list":{"key":"app:l","first":2,"value":"text"}}"#,
            vec![("index", "number", "number"), ("value", "text", "text")],
            json!([[0, 1], ["a", "b"]]),
        ),
        (
            r#"{"set":{"key":"app:set","limit":10,"value":"base64"}}"#,
            vec![("member", "base64", "text")],
            json!([["eA==", "eQ=="]]),
        ),
        (
            r#"{"zset":{"key":"app:z","order":"highest_first","limit":10,"value":"text"}}"#,
            vec![("rank", "number", "number"), ("member", "text", "text"), ("score", "number", "number")],
            json!([[1, 2], ["m2", "m1"], [2.5, 1]]),
        ),
    ];
    for (i, (text, want_cols, want_values)) in cases.iter().enumerate() {
        let uid = format!("rd152q{i}");
        let etag = create(&h, &uid, "cache152", &[text]).await;
        let r = run_panel(&h, &uid, &etag).await;
        assert_eq!(r.status, 200, "{text}: {}", r.text());
        let j = r.json();
        assert_eq!(columns(&j), cols(want_cols), "{text}");
        assert_eq!(&j["values"], want_values, "{text}");
        assert!(j["stats"]["read_rows"].is_null() && j["stats"]["read_bytes"].is_null(), "{text}");
    }
    // The value of the redacted key never reached Hune: no GETRANGE named it (7.83).
    let reads: Vec<String> = fake
        .seen()
        .iter()
        .flatten()
        .filter_map(|c| match c {
            RedisCommand::GetRange { key, .. } => Some(String::from_utf8_lossy(key.as_bytes()).into_owned()),
            _ => None,
        })
        .collect();
    assert_eq!(reads, ["app:s1"]);
    let lines = runs(&h);
    assert_eq!(lines.len(), cases.len());
    for line in &lines {
        assert_eq!((line["source_kind"].as_str(), line["outcome"].as_str()), (Some("redis"), Some("ok")), "{line}");
        for field in ["clickhouse_code", "sqlstate", "mongo_code", "kafka_code", "redis_code"] {
            assert!(line.get(field).is_some_and(Value::is_null), "{field}: {line}");
        }
        assert_eq!(line["sql_sha256"].as_str().map(str::len), Some(64));
    }
}

#[tokio::test]
async fn a157_a_dashboard_with_a_panel_on_each_kind_of_source_is_saved_and_read_back() {
    let (h, _fake) = start_redis("cache152k", |c| {
        c.postgres_sources.push(super::pg_source::pg_block("metrics", "Metrics"));
        c.mongo_sources.push(super::mongo_source::mongo_block("docs152", "Docs"));
        c.kafka_sources.push(super::kafka_source::kafka_block("events152", "Events"));
    })
    .await;
    let mut doc: Value = serde_json::from_str(NODES).unwrap();
    doc["uid"] = json!("fivekinds");
    doc["title"] = json!("Five kinds");
    let mongo = r#"{"collection":"orders","aggregate":[{"$match":{"ts":{"$gte":"$__timeFrom","$lte":"$__timeTo"}}}]}"#;
    let kafka = r#"{"offsets":{"topic":"orders","partitions":[0]}}"#;
    let panels = [("metrics", "SELECT 1 AS n"), ("docs152", mongo), ("events152", kafka), ("cache152k", DBSIZE)];
    for (next_id, (source, sql)) in (90..).zip(panels) {
        let raw: Value = serde_json::from_str(&doc_on("x", source, "table", &[sql])).unwrap();
        let mut panel = raw["sections"][0]["panels"][0].clone();
        panel["id"] = json!(next_id);
        panel["grid"]["y"] = json!(next_id * 10);
        doc["sections"][0]["panels"].as_array_mut().unwrap().push(panel);
    }
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards",
        &[JSON, ("Idempotency-Key", &key())],
        &post_body("transit", &serde_json::to_string(&doc).unwrap()),
    )
    .await;
    assert_eq!(r.status, 201, "{}", r.text());
    let etag = etag_of(&r);
    let got = get(h.addr, "/api/dashboards/fivekinds").await.json();
    let sources: Vec<&str> = got["document"]["sections"][0]["panels"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p["data"]["query"]["source"].as_str())
        .collect();
    for want in ["prod", "metrics", "docs152", "events152", "cache152k"] {
        assert!(sources.contains(&want), "{want}: {sources:?}");
    }
    // The panel on the Redis source runs.
    let url = "/api/dashboards/fivekinds/panels/93/query";
    let r = call(h.addr, "POST", url, &[JSON], &panel_body(&etag, json!({"variables": {}}))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["values"], json!([[8]]));
}

#[tokio::test]
async fn a158_the_sources_list_has_the_kind_redis_and_no_host_user_key_or_secret() {
    let (h, _fake) = start_redis("cache153", |_| {}).await;
    let r = get(h.addr, "/api/sources").await;
    assert_eq!(r.status, 200);
    let items = r.json()["items"].clone();
    assert_eq!(items.as_array().unwrap().len(), 2);
    assert_eq!(items[0], json!({"id": "cache153", "label": "Cache", "kind": "redis", "state": "up"}));
    assert_eq!((items[1]["id"].as_str(), items[1]["kind"].as_str()), (Some("prod"), Some("clickhouse")));
    let text = r.text();
    for secret in ["redis-host-marker", "redis-user-marker", "pw-", "app:", "cache:*", "hb:a", "6379", HASH_MARKER] {
        assert!(!text.contains(secret), "{secret}");
    }
    assert_eq!(get(h.ops, "/readyz").await.json()["sources"]["cache153"], "up");
}

#[tokio::test]
async fn a158_a_query_on_a_misconfigured_source_fails_at_once_and_the_server_gets_no_command() {
    // The account can run every command: R1 fails and the source is `misconfigured` (8f.13).
    let mut model = Model::new();
    model.commands = "+@all".to_owned();
    model.account_keys = "~*".to_owned();
    let fake = model.fake();
    test_connectors::put_redis("cache153m", fake.clone());
    let h = Harness::start_with(probing(), fill, |c| c.redis_sources.push(redis_block("cache153m", "Cache"))).await;
    wait_state(&h, "cache153m", "misconfigured").await;
    let line = log(&h).into_iter().find(|v| v["event"] == "source.misconfigured").expect("a misconfigured line");
    assert_eq!((line["source_kind"].as_str(), line["source"].as_str()), (Some("redis"), Some("cache153m")));
    assert!(line["reason"].as_str().unwrap().starts_with("R1: "), "{line}");
    for field in ["clickhouse_code", "sqlstate", "mongo_code", "kafka_code", "redis_code"] {
        assert!(line.get(field).is_some_and(Value::is_null), "{field}: {line}");
    }
    let probe = fake.seen().len();
    let etag = create(&h, "rdmis", "cache153m", &[DBSIZE]).await;
    let started = std::time::Instant::now();
    let r = run_panel(&h, "rdmis", &etag).await;
    assert_eq!((r.status, r.code().as_str()), (502, "source_misconfigured"), "{}", r.text());
    assert!(started.elapsed() < Duration::from_secs(1));
    assert_eq!(fake.seen().len(), probe, "the server got no command");
    assert!(runs(&h).is_empty(), "a query that never reaches the source writes no query.run line");
    // The answer and the log hold no rule of the account, no password hash and no secret.
    let all = h.logger.memory_lines().join("\n") + &r.text();
    for needle in [HASH_MARKER, "redis-user-marker", "redis-host-marker", "pw-"] {
        assert!(!all.contains(needle), "{needle}");
    }
    assert!(!r.text().contains("R1"), "{}", r.text());
}

#[tokio::test]
async fn the_advice_a1_of_the_probe_gives_one_line_source_advice() {
    // The account does not list the pattern `hb:a` with the same text: the advice A1 names it (8f.13).
    let mut model = Model::new();
    model.account_keys = "~app:* ~cache:*".to_owned();
    let (h, _fake) = start_redis_with("cache153a", model, |_| {}, |_| {}).await;
    let advice: Vec<Value> = log(&h).into_iter().filter(|v| v["event"] == "source.advice").collect();
    assert_eq!(advice.len(), 1, "{advice:?}");
    assert_eq!(
        (advice[0]["source"].as_str(), advice[0]["check"].as_str(), &advice[0]["names"]),
        (Some("cache153a"), Some("A1"), &json!(["hb:a"]))
    );
    assert!(log(&h).iter().all(|v| v["event"] != "source.version_unsupported"));
}

/// The texts that every route refuses, with the code of 7.89 of the item. The name `name` is a variable.
fn refused_set() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        ("an unknown query type", r#"{"keys":{"pattern":"app:*"}}"#, "not_permitted"),
        ("an unknown member", r#"{"dbsize":{"bogus":1}}"#, "not_permitted"),
        (
            "a key outside keys",
            r#"{"get":{"keys":["other:x"],"columns":["key","value"],"value":"text"}}"#,
            "bad_reference",
        ),
        ("a redacted key in hash", r#"{"hash":{"key":"app:secret:t","limit":5,"value":"text"}}"#, "bad_reference"),
        ("a pattern that is not an item of keys", r#"{"count":{"pattern":"app:s*"}}"#, "bad_reference"),
        ("a placeholder in section", r#"{"info":{"section":"${name}"}}"#, "not_permitted"),
        ("a placeholder in pattern", r#"{"count":{"pattern":"${name}"}}"#, "not_permitted"),
        ("a placeholder in a column", r#"{"get":{"keys":["app:s1"],"columns":["${name}"]}}"#, "not_permitted"),
        ("a placeholder in value", r#"{"set":{"key":"app:set","limit":5,"value":"${name}"}}"#, "not_permitted"),
        (
            "a placeholder in order",
            r#"{"zset":{"key":"app:z","order":"${name}","limit":5,"value":"text"}}"#,
            "not_permitted",
        ),
        (
            "a placeholder in a field",
            r#"{"hash":{"key":"app:h","fields":[{"field":"${name}","type":"text"}]}}"#,
            "not_permitted",
        ),
        ("a placeholder in type", r#"{"count":{"pattern":"app:*","type":"${name}"}}"#, "not_permitted"),
        ("a $__ text", r#"{"get":{"keys":["app:$__from"],"columns":["key"]}}"#, "bad_format"),
    ]
}

#[tokio::test]
async fn a159_save_create_and_preview_refuse_the_queries_that_break_7_82_to_7_87() {
    let (h, fake) = start_redis("cache154", |_| {}).await;
    let before = fake.seen().len();
    let e0 = etag_of(&get(h.addr, "/api/dashboards/nodes").await);
    for (name, text, code) in refused_set() {
        // The save: 422 with the pointer of the line.
        let doc = doc_with_name("nodes", "cache154", text);
        let r = put(&h, "nodes", &e0, &doc, &key()).await;
        assert_eq!((r.status, r.code().as_str()), (422, "invalid_document"), "{name}: {}", r.text());
        let list = pointers(&r);
        assert!(
            list.iter().any(|(p, c)| p == "/sections/0/panels/0/data/query/sql/0" && c == code),
            "{name}: {list:?}"
        );
        // The create, with `validate_only`.
        let doc = doc_with_name("created", "cache154", text);
        let r = call(h.addr, "POST", "/api/dashboards?validate_only=true", &[JSON], &post_body("transit", &doc)).await;
        assert_eq!((r.status, r.code().as_str()), (422, "invalid_document"), "{name}: {}", r.text());
        // The preview: the pointer is in the body.
        let mut panel = draft_panel(text);
        panel["data"]["query"]["source"] = json!("cache154");
        panel["data"]["query"]["format"] = json!("table");
        let variables: Value = serde_json::from_str(&doc_with_name("p", "cache154", "x")).unwrap();
        let body = preview_body(json!({"panel": panel, "dashboard_variables": variables["variables"]}));
        let r = post_preview(&h, "cache154", &body).await;
        assert_eq!((r.status, r.code().as_str()), (422, "invalid_document"), "{name}: {}", r.text());
        assert_eq!(r.json()["error"]["errors"][0]["pointer"], "/panel/data/query/sql/0", "{name}");
    }
    // A text that follows the grammar is saved, with a key that a value gives.
    let ok = doc_with_name(
        "nodes",
        "cache154",
        r#"{"get":{"keys":["app:${name}"],"columns":["key","value"],"value":"text"}}"#,
    );
    let r = put(&h, "nodes", &e0, &ok, &key()).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(fake.seen().len(), before, "no check sent a command");
}

#[tokio::test]
async fn a159_a_restore_refuses_a_version_that_breaks_7_82_to_7_87() {
    let bad = doc_on("restored", "cache154r", "table", &[r#"{"get":{"keys":["other:x"],"columns":["key"]}}"#]);
    let (h, _fake) = start_redis_with(
        "cache154r",
        Model::new(),
        |root| std::fs::write(root.join("transit/restored.json"), &bad).unwrap(),
        |_| {},
    )
    .await;
    let e0 = etag_of(&get(h.addr, "/api/dashboards/restored").await);
    let good = doc_on("restored", "cache154r", "table", &[DBSIZE]);
    let r = put(&h, "restored", &e0, &good, &key()).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let e1 = etag_of(&r);
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards/restored/restore",
        &[JSON, ("If-Match", &format!("\"{e1}\"")), ("Idempotency-Key", &key())],
        br#"{"version":1}"#,
    )
    .await;
    assert_eq!((r.status, r.code().as_str()), (422, "invalid_document"), "{}", r.text());
    assert_eq!(pointers(&r)[0], ("/sections/0/panels/0/data/query/sql/0".to_owned(), "bad_reference".to_owned()));
}

#[tokio::test]
async fn a159_a_stored_text_with_a_key_outside_keys_gives_sql_invalid_at_run_time_and_no_command() {
    let stored = doc_on("stored", "cache154s", "table", &[r#"{"get":{"keys":["other:x"],"columns":["key"]}}"#]);
    let (h, fake) = start_redis_with(
        "cache154s",
        Model::new(),
        |root| std::fs::write(root.join("transit/stored.json"), &stored).unwrap(),
        |_| {},
    )
    .await;
    let before = fake.seen().len();
    let etag = etag_of(&get(h.addr, "/api/dashboards/stored").await);
    let r = run_panel(&h, "stored", &etag).await;
    assert_eq!((r.status, r.code().as_str()), (422, "sql_invalid"), "{}", r.text());
    assert!(r.json()["error"]["message"].as_str().unwrap().contains("/get/keys/0"), "{}", r.text());
    assert!(r.json()["error"]["line"].is_number(), "{}", r.text());
    assert_eq!(fake.seen().len(), before);
    assert!(runs(&h).is_empty());
}

#[tokio::test]
async fn a159_a_value_that_makes_a_key_outside_keys_gives_variable_value_refused_and_no_command() {
    let (h, fake) = start_redis("cache154v", |_| {}).await;
    let doc = doc_with_name(
        "rdvar",
        "cache154v",
        r#"{"get":{"keys":["app:${name}","${name}"],"columns":["key","value"],"value":"text"}}"#,
    );
    let r = call(h.addr, "POST", "/api/dashboards", &[JSON, ("Idempotency-Key", &key())], &post_body("transit", &doc))
        .await;
    assert_eq!(r.status, 201, "{}", r.text());
    let etag = etag_of(&r);
    let url = "/api/dashboards/rdvar/panels/1/query";
    let before = fake.seen().len();
    // `${name}` alone gives the key `other:x`, outside `keys`.
    let body = panel_body(&etag, json!({"variables": {"name": {"all": false, "values": ["other:x"]}}}));
    let r = call(h.addr, "POST", url, &[JSON], &body).await;
    assert_eq!((r.status, r.code().as_str()), (422, "variable_value_refused"), "{}", r.text());
    assert_eq!(r.json()["error"]["variable"], "name");
    assert_eq!(r.json()["error"]["reason"], "The value gives a key that the source does not list.");
    assert!(!r.text().contains("other:x"), "{}", r.text());
    assert_eq!(fake.seen().len(), before, "no command reached the server");
    assert!(runs(&h).is_empty());
    // A value that gives listed keys runs: `app:s1` gives the keys `app:app:s1` and `app:s1`.
    let body = panel_body(&etag, json!({"variables": {"name": {"all": false, "values": ["app:s1"]}}}));
    let r = call(h.addr, "POST", url, &[JSON], &body).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["values"][0], json!(["app:app:s1", "app:s1"]));
    assert_eq!(r.json()["values"][1], json!([null, "hello"]));
}

#[tokio::test]
async fn a159_a_value_that_makes_a_redacted_key_of_hash_is_refused_with_no_command() {
    let (h, fake) = start_redis("cache154h", |_| {}).await;
    let doc = doc_with_name("rdhash", "cache154h", r#"{"hash":{"key":"app:${name}","limit":5,"value":"text"}}"#);
    let r = call(h.addr, "POST", "/api/dashboards", &[JSON, ("Idempotency-Key", &key())], &post_body("transit", &doc))
        .await;
    assert_eq!(r.status, 201, "{}", r.text());
    let etag = etag_of(&r);
    let before = fake.seen().len();
    let body = panel_body(&etag, json!({"variables": {"name": {"all": false, "values": ["secret:t"]}}}));
    let r = call(h.addr, "POST", "/api/dashboards/rdhash/panels/1/query", &[JSON], &body).await;
    assert_eq!((r.status, r.code().as_str()), (422, "variable_value_refused"), "{}", r.text());
    assert_eq!(fake.seen().len(), before);
}

#[tokio::test]
async fn the_save_warnings_of_7_89_come_in_the_answer() {
    let (h, _fake) = start_redis("cache154w", |_| {}).await;
    // The warning 1: a `${name}` that is no variable of the document.
    let text = r#"{"get":{"keys":["app:${nope}"],"columns":["key"]}}"#;
    let doc = doc_on("warned", "cache154w", "table", &[text]);
    let r = call(h.addr, "POST", "/api/dashboards", &[JSON, ("Idempotency-Key", &key())], &post_body("transit", &doc))
        .await;
    assert_eq!(r.status, 201, "{}", r.text());
    let warnings = r.json()["warnings"].as_array().unwrap().clone();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0]["pointer"], "/sections/0/panels/0/data/query/sql/0");
}

#[tokio::test]
async fn the_preview_of_a_panel_and_of_a_variable_on_a_redis_source_runs_the_expansion() {
    let (h, _fake) = start_redis("cache152p", |_| {}).await;
    let mut panel = draft_panel(SCAN);
    panel["data"]["query"]["source"] = json!("cache152p");
    panel["data"]["query"]["format"] = json!("table");
    let r = post_preview(&h, "cache152p", &preview_body(json!({"panel": panel}))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["rows"], 7);
    assert!(r.json().get("sql").is_none(), "server.query_inspect is false");
    // The options of a draft variable: the first column is the value.
    let text = r#"{"scan":{"pattern":"cache:*","limit":10,"columns":["key"]}}"#;
    let variable = json!({
        "kind": "query", "name": "k", "label": null, "hide": "none", "source": "cache152p",
        "sql": [text],
        "multi": false, "include_all": false, "all_value": null, "refresh": "load", "sort": "alpha_asc",
        "regex": null, "default": ["cache:n"]
    });
    let body = json!({
        "uid": "nodes", "from_ms": 1_794_211_200_000_i64, "to_ms": 1_794_232_800_000_i64,
        "dashboard_variables": [variable], "variables": {"k": {"all": false, "values": ["cache:n"]}},
        "variable": "k"
    });
    let r = post_preview(&h, "cache152p", &serde_json::to_vec(&body).unwrap()).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["options"], json!([{"value": "cache:n", "text": "cache:n"}]));
    let kinds: Vec<String> = runs(&h).iter().map(|l| l["kind"].as_str().unwrap().to_owned()).collect();
    assert_eq!(kinds, ["preview", "preview"]);
}

#[tokio::test]
async fn the_options_route_of_a_saved_variable_on_a_redis_source_works() {
    let (h, _fake) = start_redis("cache152o", |_| {}).await;
    let mut doc: Value = serde_json::from_str(&doc_on("rdopts", "cache152o", "table", &[DBSIZE])).unwrap();
    doc["variables"] = json!([{
        "kind": "query", "name": "k", "label": null, "hide": "none", "source": "cache152o",
        "sql": [r#"{"scan":{"pattern":"app:*","limit":10,"columns":["key","type"]}}"#],
        "multi": false, "include_all": false, "all_value": null, "refresh": "load", "sort": "alpha_asc",
        "regex": null, "default": ["app:s1"]
    }]);
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards",
        &[JSON, ("Idempotency-Key", &key())],
        &post_body("transit", &serde_json::to_string(&doc).unwrap()),
    )
    .await;
    assert_eq!(r.status, 201, "{}", r.text());
    let etag = etag_of(&r);
    let body = json!({
        "etag": etag, "from_ms": 1_794_211_200_000_i64, "to_ms": 1_794_232_800_000_i64,
        "variables": {"k": {"all": false, "values": ["app:s1"]}}
    });
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards/rdopts/variables/k/options",
        &[JSON],
        &serde_json::to_vec(&body).unwrap(),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let options = r.json()["options"].clone();
    assert_eq!(options.as_array().unwrap().len(), 7);
    // The second column is the text of an option.
    assert_eq!(options[0], json!({"value": "app:h", "text": "hash"}));
    let line = &runs(&h)[0];
    assert_eq!((line["kind"].as_str(), line["source_kind"].as_str()), (Some("options"), Some("redis")));
}

#[tokio::test]
async fn an_annotation_query_on_slowlog_gives_the_marks() {
    let text = r#"{"slowlog":{"count":5}}"#;
    let mut doc: Value = serde_json::from_str(&doc_on("rdnotes", "cache152a", "table", &[DBSIZE])).unwrap();
    doc["annotations"] = json!([{"name": "Slow", "source": "cache152a", "color": "red", "sql": [text]}]);
    let stored = serde_json::to_string_pretty(&doc).unwrap();
    let (h, _fake) = start_redis_with(
        "cache152a",
        Model::new(),
        |root| std::fs::write(root.join("transit/rdnotes.json"), &stored).unwrap(),
        |_| {},
    )
    .await;
    let etag = etag_of(&get(h.addr, "/api/dashboards/rdnotes").await);
    let body = json!({"etag": etag, "from_ms": 1_794_211_200_000_i64, "to_ms": 1_794_232_800_000_i64, "variables": {}});
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards/rdnotes/annotations/0/query",
        &[JSON],
        &serde_json::to_vec(&body).unwrap(),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let j = r.json();
    assert_eq!(j["rows"], 1);
    assert_eq!(j["annotations"][0][0], json!(1_794_211_300_000_i64));
    assert!(!r.text().contains("arg-marker-5531") && !r.text().contains("client-name-marker"));
    let line = &runs(&h)[0];
    assert_eq!(
        (line["kind"].as_str(), line["annotation"].as_u64(), line["source_kind"].as_str()),
        (Some("annotation"), Some(0), Some("redis"))
    );
}

#[tokio::test]
async fn the_inspect_text_is_the_compact_json_of_t1_and_its_hash_is_in_the_log() {
    let (h, _fake) = start_redis("cache152i", |c| c.server.query_inspect = true).await;
    let text = r#"{ "get": { "keys": [ "app:${name}" ], "columns": [ "key", "value" ], "value": "text" } }"#;
    let doc = doc_with_name("rdinspect", "cache152i", text);
    let r = call(h.addr, "POST", "/api/dashboards", &[JSON, ("Idempotency-Key", &key())], &post_body("transit", &doc))
        .await;
    assert_eq!(r.status, 201, "{}", r.text());
    let etag = etag_of(&r);
    let body = panel_body(&etag, json!({"variables": {"name": {"all": false, "values": ["s1"]}}}));
    let r = call(h.addr, "POST", "/api/dashboards/rdinspect/panels/1/query", &[JSON], &body).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let shown = r.json()["sql"].as_str().expect("the member sql").to_owned();
    assert_eq!(shown, r#"{"get":{"keys":["app:s1"],"columns":["key","value"],"value":"text"}}"#);
    // The hash is the SHA-256 of this text (8f.12). The text itself is in no log line.
    let want: String = Sha256::digest(shown.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(want, hune_source::redis::t1_sha256(&shown));
    assert_eq!(runs(&h)[0]["sql_sha256"], want);
    let all = h.logger.memory_lines().join("\n");
    assert!(!all.contains("\"get\"") && !all.contains("app:s1") && !all.contains("hello"));
}

#[tokio::test]
async fn a_query_error_has_the_member_redis_code_and_a_decode_fault_has_it_null() {
    let (h, fake) = start_redis("cache152e", |_| {}).await;
    // The key changed its type after TYPE: the server answers WRONGTYPE (7.85).
    let etag = create(&h, "rderr", "cache152e", &[r#"{"list":{"key":"app:s1","first":2,"value":"text"}}"#]).await;
    let r = run_panel(&h, "rderr", &etag).await;
    assert_eq!((r.status, r.code().as_str()), (422, "query_error"), "{}", r.text());
    let err = r.json()["error"].clone();
    assert_eq!((err["redis_code"].as_str(), err["source"].as_str()), (Some("WRONGTYPE"), Some("cache152e")));
    assert!(err.get("clickhouse_code").is_none() && err.get("sqlstate").is_none() && err.get("kafka_code").is_none());
    assert!(err["query_id"].is_string());
    // A value that is not valid UTF-8 in the mode `text`: a fault of the decode, and `redis_code` is null (7.88).
    let decode = create(&h, "rddecode", "cache152e", &[r#"{"list":{"key":"app:l","first":1,"value":"text"}}"#]).await;
    fake.push(Step::replies(vec![Reply::Array(vec![Reply::bulk(&[0xFF, 0xFE])])]));
    let r = run_panel(&h, "rddecode", &decode).await;
    assert_eq!((r.status, r.code().as_str()), (422, "query_error"), "{}", r.text());
    assert!(r.json()["error"]["redis_code"].is_null(), "{}", r.text());
    let lines = runs(&h);
    assert_eq!(lines.len(), 2);
    assert_eq!((lines[0]["redis_code"].as_str(), lines[0]["outcome"].as_str()), (Some("WRONGTYPE"), Some("sql_error")));
    assert!(lines[1]["redis_code"].is_null() && lines[1]["outcome"] == "sql_error");
    assert!(lines.iter().all(|l| l["clickhouse_code"].is_null()
        && l["sqlstate"].is_null()
        && l["mongo_code"].is_null()
        && l["kafka_code"].is_null()));
    // A network fault of a query: `503 source_unavailable`, and the field is null.
    fake.push(Step::error(RedisError::network("cut")));
    let r = run_panel(&h, "rderr", &etag).await;
    assert_eq!(r.status, 503, "{}", r.text());
}

async fn start_authzen(rules: impl Fn(&Q) -> Ans + Send + Sync + 'static, id: &str) -> (Pdp, Harness, FakeRedis) {
    let pdp = Pdp::start(rules).await;
    let url = pdp.url();
    let fake = Model::new().fake();
    test_connectors::put_redis(id, fake.clone());
    let h = Harness::start_with(
        probing(),
        |root| {
            fill(root);
            std::fs::write(root.join("transit/rddash.json"), doc_on("rddash", id, "table", &[SCAN])).unwrap();
        },
        |c| {
            authzen(c, &url, Duration::ZERO);
            c.redis_sources.push(redis_block(id, "Cache"));
        },
    )
    .await;
    wait_state(&h, id, "up").await;
    (pdp, h, fake)
}

async fn authed(h: &Harness, method: &str, path: &str, body: &[u8]) -> Resp {
    let t = token("user:alice");
    call(h.addr, method, path, &[JSON, (HEADER, t.as_str())], body).await
}

#[tokio::test]
async fn a160_the_ceilings_lower_the_limits_of_a_redis_query() {
    let (_pdp, h, fake) = start_authzen(
        |q| {
            if q.action == "dashboard.read" && q.short().ends_with("dashboard:rddash") {
                Ans::Yes(vec![("max_rows", json!(2)), ("max_duration", json!(1))])
            } else {
                Ans::yes()
            }
        },
        "cache155",
    )
    .await;
    let e = etag_of(&authed(&h, "GET", "/api/dashboards/rddash", b"").await);
    let body = panel_body(&e, json!({"variables": {}}));
    // The walk gives 7 keys and the ceiling is 2: 403 ceiling_exceeded, and nothing is cut.
    let r = authed(&h, "POST", "/api/dashboards/rddash/panels/1/query", &body).await;
    assert_eq!((r.status, r.code().as_str()), (403, "ceiling_exceeded"), "{}", r.text());
    let err = &r.json()["error"];
    assert_eq!(
        (err["action"].as_str(), err["ceiling"].as_str(), err["limit"].as_u64()),
        (Some("dashboard.read"), Some("max_rows"), Some(2))
    );
    let run = runs(&h).into_iter().next().unwrap();
    assert_eq!(
        (run["source_kind"].as_str(), run["outcome"].as_str(), run["ceiling"].as_bool()),
        (Some("redis"), Some("ceiling"), Some(true))
    );
    assert_eq!(run["max_result_rows"], 2);
    // The time ceiling of 1 s stops a slow query: 403 ceiling_exceeded with `max_duration`.
    fake.push(Step::replies(vec![Model::walk(0, vec![])]).after(Duration::from_secs(10)));
    let started = std::time::Instant::now();
    let r = authed(&h, "POST", "/api/dashboards/rddash/panels/1/query", &body).await;
    assert_eq!((r.status, r.code().as_str()), (403, "ceiling_exceeded"), "{}", r.text());
    assert_eq!(r.json()["error"]["ceiling"], "max_duration");
    assert!(started.elapsed() < Duration::from_secs(8));
}

#[tokio::test]
async fn a160_a_ceiling_of_0_stops_the_query_before_a_command() {
    let (pdp, h, fake) = start_authzen(|_| Ans::yes(), "cache155z").await;
    let e = etag_of(&authed(&h, "GET", "/api/dashboards/rddash", b"").await);
    let body = panel_body(&e, json!({"variables": {}}));
    let before = fake.seen().len();
    // Through the PDP: the action document gives each ceiling the minimum 1, so the PEP refuses the answer (11.24)
    // before the source sees the query.
    for ceiling in ["max_rows", "max_duration"] {
        pdp.set_rules(
            move |q| {
                if q.action == "dashboard.read" { Ans::Yes(vec![(ceiling, json!(0))]) } else { Ans::yes() }
            },
        );
        let r = authed(&h, "POST", "/api/dashboards/rddash/panels/1/query", &body).await;
        assert_eq!((r.status, r.code().as_str()), (503, "pdp_unavailable"), "{ceiling}: {}", r.text());
    }
    assert_eq!(fake.seen().len(), before, "no command reached the server");
    // In the source that the server built: a limit of 0 gives `403 ceiling_exceeded` before a command (8f.9).
    let state = h.running.as_ref().unwrap().state.clone();
    let block = crate::server::source_blocks::find(&state.config, "cache155z").unwrap();
    let source = state.source("cache155z").unwrap().clone();
    for (rows, seconds) in [(0, 30), (100, 0)] {
        let limits = hune_source::EffectiveLimits {
            max_execution_time: Duration::from_secs(seconds),
            max_result_rows: rows,
            max_result_bytes: block.max_result_bytes,
            max_query_size: 0,
            rows_from_ceiling: true,
            time_from_ceiling: true,
        };
        let lists = block.redis.unwrap();
        let values = hune_core::sql::resolve_values(&[], &hune_core::sql::RequestValues::new()).unwrap();
        let prepared =
            hune_core::redis::prepare(&[DBSIZE], &hune_core::redis::RedisExpandRequest { values: &values }, lists)
                .unwrap();
        let ctx = hune_source::QueryCtx {
            kind: hune_source::QueryKind::Panel,
            query_id: Uuid::now_v7(),
            log_comment: hune_source::LogComment::probe(),
            subject: hune_source::SubjectId::open(),
            traceparent: None,
            queue_wait: hune_source::QueueWait::new(),
            keep_memory: None,
        };
        let e = source.query(hune_source::PreparedQuery::redis(prepared), limits, ctx).await.unwrap_err();
        assert_eq!((e.code(), e.http_status()), ("ceiling_exceeded", 403), "{rows} {seconds}");
    }
    assert_eq!(fake.seen().len(), before, "no command reached the server");
}

#[tokio::test]
async fn a160_a_source_with_no_grant_gets_403_and_an_unknown_source_never_goes_to_the_pdp() {
    // 11.20 and 11.21 give the answers: a source with no grant of `source.query` gets `403 forbidden`. An unknown
    // source id never goes to the PDP: the preview gets `404` and the save gets `422 bad_reference`.
    let (pdp, h, fake) =
        start_authzen(|q| if q.action == "source.query" { Ans::No(None) } else { Ans::yes() }, "cache155g").await;
    let before = fake.seen().len();
    let e0 = etag_of(&authed(&h, "GET", "/api/dashboards/rddash", b"").await);
    let t = token("user:alice");
    let save = |source: &'static str| {
        let doc = doc_on("rddash", source, "table", &[DBSIZE]);
        let e0 = e0.clone();
        let t = t.clone();
        let addr = h.addr;
        async move {
            call(
                addr,
                "PUT",
                "/api/dashboards/rddash",
                &[JSON, (HEADER, t.as_str()), ("If-Match", &format!("\"{e0}\"")), ("Idempotency-Key", &key())],
                &super::api::put_body(&doc, "m"),
            )
            .await
        }
    };
    let refused = save("cache155g").await;
    assert_eq!((refused.status, refused.code().as_str()), (403, "forbidden"), "{}", refused.text());
    // The member `action` is the use of the route (11.30). The decision asked `source.query` on the source.
    assert_eq!(refused.json()["error"]["action"], "dashboard.write");
    assert!(
        pdp.asked().iter().any(|q| q.action == "source.query" && q.resource.ends_with("source:cache155g")),
        "{:?}",
        pdp.asked()
    );
    let unknown = save("nosuch").await;
    assert_eq!((unknown.status, unknown.code().as_str()), (422, "invalid_document"), "{}", unknown.text());
    // The preview of a draft panel.
    let mut panel = draft_panel(DBSIZE);
    panel["data"]["query"]["format"] = json!("table");
    for source in ["cache155g", "nosuch"] {
        panel["data"]["query"]["source"] = json!(source);
        let body = preview_body(json!({"panel": panel.clone()}));
        let r = authed(&h, "POST", &format!("/api/sources/{source}/preview"), &body).await;
        let want = if source == "nosuch" { (404, "not_found") } else { (403, "forbidden") };
        assert_eq!((r.status, r.code().as_str()), want, "{source}: {}", r.text());
    }
    assert!(pdp.asked().iter().all(|q| !q.resource.contains("nosuch")), "{:?}", pdp.asked());
    assert_eq!(fake.seen().len(), before, "no command reached the server");
}

#[tokio::test]
async fn a161_the_log_holds_no_query_text_no_key_and_no_value_and_the_action_document_holds_the_redis_source() {
    let (_pdp, h, fake) = start_authzen(|_| Ans::yes(), "cache156").await;
    let e = etag_of(&authed(&h, "GET", "/api/dashboards/rddash", b"").await);
    let body = panel_body(&e, json!({"variables": {}}));
    let r = authed(&h, "POST", "/api/dashboards/rddash/panels/1/query", &body).await;
    assert_eq!(r.status, 200, "{}", r.text());
    // The next walk gets an error reply of the server.
    fake.push(Step::replies(vec![Reply::error("ERR")]));
    let r = authed(&h, "POST", "/api/dashboards/rddash/panels/1/query", &body).await;
    assert_eq!((r.status, r.code().as_str()), (422, "query_error"), "{}", r.text());
    let lines = runs(&h);
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().all(|v| v["source_kind"] == "redis"
        && v["clickhouse_code"].is_null()
        && v["sqlstate"].is_null()
        && v["mongo_code"].is_null()
        && v["kafka_code"].is_null()));
    assert!(lines[0].get("redis_code").is_some_and(Value::is_null) && lines[0]["outcome"] == "ok");
    assert_eq!((lines[1]["redis_code"].as_str(), lines[1]["outcome"].as_str()), (Some("ERR"), Some("sql_error")));
    let all = h.logger.memory_lines().join("\n");
    for needle in [
        "\"scan\"",
        "app:",
        "cache:*",
        "hello",
        "secret-value-marker",
        "redis-host-marker",
        "redis-user-marker",
        "pw-",
        HASH_MARKER,
    ] {
        assert!(!all.contains(needle), "{needle}");
    }
    let doc = get(h.addr, "/.well-known/procurauth/actions").await;
    assert_eq!(doc.status, 200);
    let doc = doc.json();
    let paths: Vec<&str> = doc["resources"].as_array().unwrap().iter().map(|r| r["path"].as_str().unwrap()).collect();
    assert!(paths.contains(&"source:cache156") && paths.contains(&"source:prod"), "{paths:?}");
    assert!(!doc.to_string().contains("redis"));
    // The log of the sources: the kind is in the line `source.up`.
    let up = log(&h).into_iter().find(|v| v["event"] == "source.up" && v["source"] == "cache156");
    assert_eq!(up.unwrap()["source_kind"], "redis");
}

#[tokio::test]
async fn a_redis_source_with_no_fake_client_has_the_real_client_and_stays_unknown_until_a_probe() {
    // No fake client is registered for this id and the probe loop is off: the source has the real client, which
    // opens no connection at the start.
    let h = Harness::start_with(test_timing(), fill, |c| c.redis_sources.push(redis_block("rdreal", "Real"))).await;
    let listed = get(h.addr, "/api/sources").await.json();
    let item = listed["items"].as_array().unwrap().iter().find(|i| i["id"] == "rdreal").unwrap().clone();
    assert_eq!((item["kind"].as_str(), item["state"].as_str()), (Some("redis"), Some("unknown")));
}
