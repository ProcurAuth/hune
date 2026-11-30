// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Redis source in the API with the real client and a real server: the case RD16, the server path of RD08 and the
//! log lines of RD01 of 16.9r.
//!
//! Each test is `#[ignore]`: `tests/ci/redissource.sh` starts the servers and sets the variables `HUNE_TEST_RDS_*`, and
//! then it runs these tests with `cargo test -p hune --bin hune -- --ignored ::rd`. The server under test is a `Harness`
//! of this crate. No fake client is registered for the ids of these tests, so the source has the real client. The
//! helpers are the helpers of the tests of `hune-source` (`crates/hune-source/tests/rds`).

#[path = "../../../../hune-source/tests/rds/mod.rs"]
mod rds;

use super::api::{JSON, etag_of, fill, key, post_body};
use super::harness::*;
use super::pg_source::doc_on;
use super::query::{draft_panel, panel_body, post_preview, preview_body};
use crate::server::limits::Timing;
use hune_core::ids::SourceId;
use rds::proxy::Proxy;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};

fn probing() -> Timing {
    Timing { probe_sources: true, ..test_timing() }
}

/// The block of `hune_ro` on the port with TLS, with the id `id`.
fn block(id: &str) -> hune_source::RedisSourceConfig {
    let mut c = rds::ro_config();
    c.id = SourceId::parse(id).unwrap();
    c
}

async fn state_of(h: &Harness, id: &str) -> (u16, String) {
    let r = get(h.ops, "/readyz").await;
    (r.status, r.json()["sources"][id].as_str().unwrap_or("").to_owned())
}

async fn wait_state(h: &Harness, id: &str, state: &str, within: Duration) {
    let start = Instant::now();
    loop {
        if state_of(h, id).await.1 == state {
            return;
        }
        assert!(start.elapsed() < within, "the source {id} did not get the state {state}: {:?}", state_of(h, id).await);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn lines(h: &Harness) -> Vec<Value> {
    h.logger.memory_lines().iter().map(|l| serde_json::from_str(l).unwrap()).collect()
}

fn runs(h: &Harness) -> Vec<Value> {
    lines(h).into_iter().filter(|v| v["event"] == "query.run").collect()
}

async fn start_with(
    timing: Timing,
    config: hune_source::RedisSourceConfig,
    files: impl FnOnce(&std::path::Path),
    edit: impl FnOnce(&mut crate::config::Config),
) -> Harness {
    Harness::start_with(
        timing,
        |root| {
            fill(root);
            files(root);
        },
        |c| {
            c.redis_sources.push(config);
            edit(c);
        },
    )
    .await
}

async fn create(h: &Harness, doc: &str) -> Resp {
    call(h.addr, "POST", "/api/dashboards", &[JSON, ("Idempotency-Key", &key())], &post_body("transit", doc)).await
}

/// The text of a dashboard on `source` whose only variable is the `text` variable `name`.
fn doc_with_name(uid: &str, source: &str, sql: &str) -> String {
    let mut doc: Value = serde_json::from_str(&doc_on(uid, source, "table", &[sql])).unwrap();
    doc["variables"] = json!([{
        "kind": "text", "name": "name", "label": null, "hide": "none", "value_type": "text", "default": ""
    }]);
    serde_json::to_string(&doc).unwrap()
}

async fn run_with_name(h: &Harness, uid: &str, etag: &str, value: &str) -> Resp {
    let url = format!("/api/dashboards/{uid}/panels/1/query");
    let body = panel_body(etag, json!({"variables": {"name": {"all": false, "values": [value]}}}));
    call(h.addr, "POST", &url, &[JSON], &body).await
}

/// Writes entries in the slow log of the server: the administrator lowers the threshold for one command.
fn fill_slowlog() {
    let threshold = rds::admin("CONFIG GET slowlog-log-slower-than\n");
    let threshold = threshold.lines().nth(1).expect("the threshold").trim().to_owned();
    rds::admin(&format!(
        "CONFIG SET slowlog-log-slower-than 0\nDBSIZE\nCONFIG SET slowlog-log-slower-than {threshold}\n"
    ));
}

const GET: &str = r#"{"get":{"keys":["app:${name}"],"columns":["key","type","value"],"value":"text"}}"#;
const DBSIZE: &str = r#"{"dbsize":{}}"#;

/// RD16: the server path with the real client. An options query, a preview, an annotation query on `slowlog` and a
/// panel query run on a `redis` source. With `server.query_inspect = true`, the inspect text is the compact JSON of T1.
/// The line `query.run` has `source_kind` `redis`, the field `redis_code` and the SHA-256 of T1.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server: run tests/ci/redissource.sh"]
async fn rd16_the_four_routes_run_on_a_real_redis_source_with_the_inspect_text_and_the_log_line() {
    fill_slowlog();
    // The annotation reads the slow log.
    let mut doc: Value = serde_json::from_str(&doc_on("rd16notes", "rd16", "table", &[DBSIZE])).unwrap();
    doc["annotations"] =
        json!([{"name": "Slow", "source": "rd16", "color": "red", "sql": [r#"{"slowlog":{"count":10}}"#]}]);
    let notes = serde_json::to_string_pretty(&doc).unwrap();
    // A saved variable, for the route of the options: the keys of the hashes of `app:*`.
    let options = r#"{"scan":{"pattern":"app:*","type":"hash","limit":10,"columns":["key","type"]}}"#;
    let mut vdoc: Value = serde_json::from_str(&doc_on("rd16opts", "rd16", "table", &[DBSIZE])).unwrap();
    vdoc["variables"] = json!([{
        "kind": "query", "name": "k", "label": null, "hide": "none", "source": "rd16",
        "sql": [options], "multi": false, "include_all": false, "all_value": null, "refresh": "load",
        "sort": "alpha_asc", "regex": null, "default": ["app:h"]
    }]);
    let opts = serde_json::to_string_pretty(&vdoc).unwrap();
    let h = start_with(
        probing(),
        block("rd16"),
        |root| {
            std::fs::write(root.join("transit/rd16notes.json"), &notes).unwrap();
            std::fs::write(root.join("transit/rd16opts.json"), &opts).unwrap();
        },
        |c| c.server.query_inspect = true,
    )
    .await;
    wait_state(&h, "rd16", "up", Duration::from_secs(30)).await;

    // A panel query with a value in a key.
    let r = create(&h, &doc_with_name("rd16dash", "rd16", GET)).await;
    assert_eq!(r.status, 201, "{}", r.text());
    let etag = etag_of(&r);
    let r = run_with_name(&h, "rd16dash", &etag, "str").await;
    assert_eq!(r.status, 200, "{}", r.text());
    let j = r.json();
    assert_eq!(j["rows"], 1);
    assert_eq!(j["values"], json!([["app:str"], ["string"], ["hello"]]));
    // The inspect text is the compact JSON of the expanded tree T1, and the log line holds its SHA-256.
    let shown = j["sql"].as_str().expect("the member sql").to_owned();
    assert_eq!(shown, r#"{"get":{"keys":["app:str"],"columns":["key","type","value"],"value":"text"}}"#);
    let want: String = Sha256::digest(shown.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let panel_line = runs(&h).into_iter().find(|l| l["kind"] == "panel").expect("the line of the panel query");
    assert_eq!((panel_line["source_kind"].as_str(), panel_line["outcome"].as_str()), (Some("redis"), Some("ok")));
    assert_eq!(panel_line["sql_sha256"], want);
    assert!(panel_line.get("redis_code").is_some_and(Value::is_null), "{panel_line}");
    assert!(
        panel_line["clickhouse_code"].is_null()
            && panel_line["sqlstate"].is_null()
            && panel_line["mongo_code"].is_null()
            && panel_line["kafka_code"].is_null()
    );
    // A query error of the server: `422 query_error` with `redis_code`, in the answer and in the log line.
    let r = create(&h, &doc_on("rd16err", "rd16", "table", &[r#"{"list":{"key":"app:h","first":2,"value":"text"}}"#]))
        .await;
    assert_eq!(r.status, 201, "{}", r.text());
    let url = "/api/dashboards/rd16err/panels/1/query";
    let r = call(h.addr, "POST", url, &[JSON], &panel_body(&etag_of(&r), json!({"variables": {}}))).await;
    assert_eq!((r.status, r.code().as_str()), (422, "query_error"), "{}", r.text());
    assert_eq!(r.json()["error"]["redis_code"], "WRONGTYPE");
    let line = runs(&h).into_iter().find(|l| l["redis_code"] == "WRONGTYPE").expect("the line of the query error");
    assert_eq!((line["source_kind"].as_str(), line["outcome"].as_str()), (Some("redis"), Some("sql_error")));

    // A preview of a draft panel.
    let mut panel = draft_panel(DBSIZE);
    panel["data"]["query"]["source"] = json!("rd16");
    panel["data"]["query"]["format"] = json!("table");
    let r = post_preview(&h, "rd16", &preview_body(json!({"panel": panel}))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["rows"], 1);
    assert_eq!(r.json()["sql"], DBSIZE);

    // The options of a draft variable (a preview): the first column is the value, the second the text.
    let variable = json!({
        "kind": "query", "name": "k", "label": null, "hide": "none", "source": "rd16",
        "sql": [options], "multi": false, "include_all": false, "all_value": null, "refresh": "load",
        "sort": "alpha_asc", "regex": null, "default": ["app:h"]
    });
    let body = json!({
        "uid": "nodes", "from_ms": 1_794_211_200_000_i64, "to_ms": 1_794_232_800_000_i64,
        "dashboard_variables": [variable], "variables": {"k": {"all": false, "values": ["app:h"]}},
        "variable": "k"
    });
    let r = post_preview(&h, "rd16", &serde_json::to_vec(&body).unwrap()).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let hashes = json!([
        {"value": "app:h", "text": "hash"}, {"value": "app:hash5m", "text": "hash"},
        {"value": "app:hbig", "text": "hash"}, {"value": "app:ttl-h", "text": "hash"}
    ]);
    assert_eq!(r.json()["options"], hashes);

    // The options of the saved variable.
    let etag = etag_of(&get(h.addr, "/api/dashboards/rd16opts").await);
    let body = json!({
        "etag": etag, "from_ms": 1_794_211_200_000_i64, "to_ms": 1_794_232_800_000_i64,
        "variables": {"k": {"all": false, "values": ["app:h"]}}
    });
    let url = "/api/dashboards/rd16opts/variables/k/options";
    let r = call(h.addr, "POST", url, &[JSON], &serde_json::to_vec(&body).unwrap()).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["options"], hashes);

    // The annotation query on `slowlog`: a mark for each entry, and no argument of a command.
    let etag = etag_of(&get(h.addr, "/api/dashboards/rd16notes").await);
    let body = json!({"etag": etag, "from_ms": 1_794_211_200_000_i64, "to_ms": 1_794_232_800_000_i64, "variables": {}});
    let url = "/api/dashboards/rd16notes/annotations/0/query";
    let r = call(h.addr, "POST", url, &[JSON], &serde_json::to_vec(&body).unwrap()).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let j = r.json();
    assert!(j["rows"].as_u64().unwrap() >= 1, "{}", r.text());
    let time = j["annotations"][0][0].as_i64().expect("the time of a mark");
    assert!(time > 1_700_000_000_000, "{time}");
    assert!(!r.text().contains("slowlog-log-slower-than"), "an argument of a command is in the answer");

    // Each route wrote a line of the kind `redis` with the field `redis_code`, and no line holds the text of a query,
    // a key, a value or the password.
    let kinds: Vec<String> = runs(&h).iter().map(|l| l["kind"].as_str().unwrap().to_owned()).collect();
    for kind in ["panel", "preview", "options", "annotation"] {
        assert!(kinds.iter().any(|k| k == kind), "no line of the kind {kind}: {kinds:?}");
    }
    assert!(runs(&h).iter().all(|l| l["source_kind"] == "redis" && l.get("redis_code").is_some()));
    for line in h.logger.memory_lines() {
        for needle in ["\"get\"", "app:str", "hello", "app:hbig", "slowlog-log-slower-than"] {
            assert!(!line.contains(needle), "the log holds {needle}: {line}");
        }
    }
    let all = h.logger.memory_lines().join("\n");
    assert!(!all.contains(&rds::ro_password()), "the log holds the password");
}

/// RD08, the server path: a key of `outside:*` gives `422 invalid_document` (`bad_reference`) at save and
/// `422 sql_invalid` at run, and the proxy sees no command. A value that makes such a key gives
/// `422 variable_value_refused`, and the proxy sees no command. A query `hash` on a redacted key is refused the same
/// way.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server: run tests/ci/redissource.sh"]
async fn rd08_the_server_refuses_a_key_outside_the_lists_and_the_proxy_sees_no_command() {
    let proxy = Proxy::start(rds::plain_port()).await;
    let mut config = rds::plain_config(proxy.port());
    config.id = SourceId::parse("rd08").unwrap();
    let outside = r#"{"get":{"keys":["outside:1"],"columns":["key","value"],"value":"text"}}"#;
    let stored = doc_on("rd08stored", "rd08", "table", &[outside]);
    let h = start_with(
        probing(),
        config,
        |root| std::fs::write(root.join("transit/rd08stored.json"), &stored).unwrap(),
        |_| {},
    )
    .await;
    wait_state(&h, "rd08", "up", Duration::from_secs(30)).await;
    // The probe sends AUTH, INFO and ACL GETUSER. A query sends other commands.
    let queries =
        || proxy.commands().into_iter().filter(|c| !["AUTH", "INFO", "ACL GETUSER"].contains(&c.name.as_str()));

    // The save refuses a literal key outside `keys`, and a literal redacted key of `hash`.
    for text in [outside, r#"{"hash":{"key":"secret:h","limit":5,"value":"text"}}"#] {
        let r = create(&h, &doc_on("rd08bad", "rd08", "table", &[text])).await;
        assert_eq!((r.status, r.code().as_str()), (422, "invalid_document"), "{}", r.text());
        assert!(r.text().contains("bad_reference"), "{}", r.text());
    }
    // A stored text with such a key gives `sql_invalid` at run.
    let etag = etag_of(&get(h.addr, "/api/dashboards/rd08stored").await);
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards/rd08stored/panels/1/query",
        &[JSON],
        &panel_body(&etag, json!({"variables": {}})),
    )
    .await;
    assert_eq!((r.status, r.code().as_str()), (422, "sql_invalid"), "{}", r.text());
    // A value that makes a key outside `keys`, or a redacted key of `hash`.
    for (uid, text, value, made) in [
        (
            "rd08get",
            r#"{"get":{"keys":["${name}"],"columns":["key","value"],"value":"text"}}"#,
            "outside:1",
            "outside:1",
        ),
        ("rd08hash", r#"{"hash":{"key":"secret:${name}","limit":5,"value":"text"}}"#, "h", "secret:h"),
    ] {
        let r = create(&h, &doc_with_name(uid, "rd08", text)).await;
        assert_eq!(r.status, 201, "{}", r.text());
        let r = run_with_name(&h, uid, &etag_of(&r), value).await;
        assert_eq!((r.status, r.code().as_str()), (422, "variable_value_refused"), "{}", r.text());
        assert_eq!(r.json()["error"]["reason"], "The value gives a key that the source does not list.");
        assert!(!r.text().contains(made), "the error names the key: {}", r.text());
    }
    assert_eq!(queries().count(), 0, "the proxy saw {:?}", queries().map(|c| c.name).collect::<Vec<_>>());
    assert!(runs(&h).is_empty(), "a refused query writes no line query.run");
    // A value that gives a listed key runs, and the proxy sees its commands.
    let etag = etag_of(&get(h.addr, "/api/dashboards/rd08get").await);
    let r = run_with_name(&h, "rd08get", &etag, "app:str").await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert!(queries().count() > 0);
    proxy.assert_closed_list(rds::lists().keys());
}

/// RD01, the log lines of the server: the user `hune_ro` gives `source.up`. Each deviant user gives
/// `source.misconfigured` with the check R1 and the first rule in the field `reason`. The advice A1 writes one
/// `source.advice` line for one change, also after more probes.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server: run tests/ci/redissource.sh"]
async fn rd01_the_server_logs_up_misconfigured_with_r1_and_the_rule_and_one_advice_line() {
    let h = start_with(probing(), block("rd01ro"), |_| {}, |_| {}).await;
    wait_state(&h, "rd01ro", "up", Duration::from_secs(30)).await;
    let up = lines(&h).into_iter().find(|l| l["event"] == "source.up" && l["source"] == "rd01ro").expect("source.up");
    assert_eq!(up["source_kind"], "redis");
    assert!(!lines(&h).iter().any(|l| l["event"] == "source.misconfigured"));
    drop(h);

    for (n, (user, rule)) in rds::bad_users().into_iter().enumerate() {
        let password = if user == "hune_bad_nopass" { "any-password-at-all".to_owned() } else { rds::bad_password() };
        let mut config = rds::config_for(&user, &password);
        let id = format!("rd01bad{n}");
        config.id = SourceId::parse(&id).unwrap();
        let h = start_with(probing(), config, |_| {}, |_| {}).await;
        wait_state(&h, &id, "misconfigured", Duration::from_secs(30)).await;
        // The readiness stays 200: a misconfigured source does not stop the server (14.4).
        assert_eq!(state_of(&h, &id).await.0, 200);
        let line = lines(&h)
            .into_iter()
            .find(|l| l["event"] == "source.misconfigured" && l["source"] == id.as_str())
            .unwrap_or_else(|| panic!("{user}: no line source.misconfigured"));
        let reason = line["reason"].as_str().unwrap().to_owned();
        assert!(reason.starts_with("R1: ") && reason.len() > 4, "{user} (rule {rule}): the reason is {reason:?}");
        assert_eq!(line["source_kind"], "redis");
        assert!(line["redis_code"].is_null() && line["clickhouse_code"].is_null() && line["kafka_code"].is_null());
        // The viewer gets the fixed text, not the reason.
        let r = get(h.addr, "/api/sources").await;
        assert!(!r.text().contains(&reason), "the list of sources shows the reason");
        let all = h.logger.memory_lines().join("\n");
        assert!(!all.contains(&rds::bad_password()), "the log holds the password");
    }

    // The advice A1: a pattern of `keys` that the account does not list. Probes every 300 ms: one line.
    let mut config = block("rd01adv");
    let mut keys = rds::keys();
    keys.push("extra:*".to_owned());
    config.key_lists = rds::key_lists(&keys, &rds::redact());
    let fast = Timing { probe_interval: Duration::from_millis(300), ..probing() };
    let h = start_with(fast, config, |_| {}, |_| {}).await;
    wait_state(&h, "rd01adv", "up", Duration::from_secs(30)).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let advice: Vec<Value> = lines(&h).into_iter().filter(|l| l["event"] == "source.advice").collect();
    assert_eq!(advice.len(), 1, "{advice:?}");
    assert_eq!(
        (advice[0]["source"].as_str(), advice[0]["check"].as_str(), &advice[0]["names"]),
        (Some("rd01adv"), Some("A1"), &json!(["extra:*"]))
    );
    assert_eq!(state_of(&h, "rd01adv").await.1, "up", "an advice never changes the state");
}
