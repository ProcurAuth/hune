// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Kafka source in the API with the real client and a real broker: the cases KF19 and the log lines of KF01 of
//! 16.9c.
//!
//! Each test is `#[ignore]`: `tests/ci/kafkasource.sh` starts the brokers and sets the variables `HUNE_TEST_KFS_*`, and
//! then it runs these tests with `cargo test -p hune --bin hune -- --ignored ::kf`. The server under test is a
//! `Harness` of this crate. No fake client is registered for the ids of these tests, so the source has the real client.
//! The helpers are the helpers of the tests of `hune-source` (`crates/hune-source/tests/kfs`).

#[path = "../../../../hune-source/tests/kfs/mod.rs"]
mod kfs;

use super::api::{JSON, etag_of, fill, key, post_body};
use super::harness::*;
use super::pg_source::doc_on;
use super::query::{draft_panel, panel_body, post_preview, preview_body};
use crate::server::limits::Timing;
use hune_core::ids::SourceId;
use hune_source::KafkaSaslMechanism;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};

fn probing() -> Timing {
    Timing { probe_sources: true, ..test_timing() }
}

/// The block of `hune_ro` on the listener with TLS, with the id `id`.
fn block(id: &str) -> hune_source::KafkaSourceConfig {
    let mut c = kfs::ro_config();
    c.id = SourceId::parse(id).unwrap();
    c.label = "Events".to_owned();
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
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn lines(h: &Harness) -> Vec<Value> {
    h.logger.memory_lines().iter().map(|l| serde_json::from_str(l).unwrap()).collect()
}

fn runs(h: &Harness) -> Vec<Value> {
    lines(h).into_iter().filter(|v| v["event"] == "query.run").collect()
}

async fn start_with_files(
    config: hune_source::KafkaSourceConfig,
    files: impl FnOnce(&std::path::Path),
    edit: impl FnOnce(&mut crate::config::Config),
) -> Harness {
    Harness::start_with(
        probing(),
        |root| {
            fill(root);
            files(root);
        },
        |c| {
            c.kafka_sources.push(config);
            edit(c);
        },
    )
    .await
}

async fn create(h: &Harness, uid: &str, source: &str, sql: &str) -> String {
    let doc = doc_on(uid, source, "table", &[sql]);
    let r = call(h.addr, "POST", "/api/dashboards", &[JSON, ("Idempotency-Key", &key())], &post_body("transit", &doc))
        .await;
    assert_eq!(r.status, 201, "{uid}: {}", r.text());
    etag_of(&r)
}

const FIVE: &str = r#"{"messages":{"topic":"orders","partitions":[0],"from":{"offset":0},"until":{"offset":5},"limit":10,"value":"text"}}"#;

/// KF19: the server path with the real client. An options query, a preview, an annotation query and a panel query run
/// on a `kafka` source. With `server.query_inspect = true`, the inspect text is the compact JSON of T1. The line
/// `query.run` has `source_kind` `kafka`, the field `kafka_code` and the SHA-256 of T1.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a broker: run tests/ci/kafkasource.sh"]
async fn kf19_the_four_routes_run_on_a_real_kafka_source_with_the_inspect_text_and_the_log_line() {
    // The annotation reads two records of the topic: the roles `title` and `text` are the fields of the same names.
    let annotation = r#"{"messages":{"topic":"orders","partitions":[0],"from":{"offset":0},"until":{"offset":2},"limit":10,"value":"json","columns":["time"],"fields":[{"name":"title","path":"/status","type":"text"},{"name":"text","path":"/customer","type":"text"}]}}"#;
    let mut doc: Value = serde_json::from_str(&doc_on("kf19notes", "kf19", "table", &[FIVE])).unwrap();
    doc["annotations"] = json!([{"name": "Orders", "source": "kf19", "color": "red", "sql": [annotation]}]);
    let stored = serde_json::to_string_pretty(&doc).unwrap();
    // A saved variable, for the route of the options.
    let options = r#"{"messages":{"topic":"orders","partitions":[0],"from":{"offset":0},"until":{"offset":3},"limit":10,"value":"text","columns":["key"]}}"#;
    let mut vdoc: Value = serde_json::from_str(&doc_on("kf19opts", "kf19", "table", &[FIVE])).unwrap();
    vdoc["variables"] = json!([{
        "kind": "query", "name": "order", "label": null, "hide": "none", "source": "kf19",
        "sql": [options], "multi": false, "include_all": false, "all_value": null, "refresh": "load",
        "sort": "alpha_asc", "regex": null, "default": ["o0001"]
    }]);
    let vstored = serde_json::to_string_pretty(&vdoc).unwrap();
    let h = start_with_files(
        block("kf19"),
        |root| {
            std::fs::write(root.join("transit/kf19notes.json"), &stored).unwrap();
            std::fs::write(root.join("transit/kf19opts.json"), &vstored).unwrap();
        },
        |c| c.server.query_inspect = true,
    )
    .await;
    wait_state(&h, "kf19", "up", Duration::from_secs(90)).await;

    // A panel query.
    let etag = create(&h, "kf19dash", "kf19", FIVE).await;
    let url = "/api/dashboards/kf19dash/panels/1/query";
    let r = call(h.addr, "POST", url, &[JSON], &panel_body(&etag, json!({"variables": {}}))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let j = r.json();
    assert_eq!(j["rows"], 5);
    assert_eq!(j["columns"].as_array().unwrap().len(), 6);
    assert_eq!(j["values"][2], json!(["0", "1", "2", "3", "4"]));
    // The inspect text is the compact JSON of the expanded tree T1, and the log line holds its SHA-256.
    let shown = j["sql"].as_str().expect("the member sql").to_owned();
    assert!(!shown.contains(char::is_whitespace), "{shown}");
    assert_eq!(serde_json::from_str::<Value>(&shown).unwrap(), serde_json::from_str::<Value>(FIVE).unwrap());
    assert_eq!(shown, kfs::plan(FIVE).t1_json);
    let want: String = Sha256::digest(shown.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let panel_line = runs(&h).into_iter().find(|l| l["kind"] == "panel").expect("the line of the panel query");
    assert_eq!(panel_line["source_kind"], "kafka");
    assert_eq!(panel_line["sql_sha256"], want);
    assert_eq!(panel_line["outcome"], "ok");
    assert!(panel_line.get("kafka_code").is_some_and(Value::is_null), "{panel_line}");
    assert!(
        panel_line["clickhouse_code"].is_null()
            && panel_line["sqlstate"].is_null()
            && panel_line["mongo_code"].is_null()
    );

    // The topic `secret` is not on the list: the save refuses it (`invalid_document`, `bad_reference`).
    let refused = FIVE.replace("orders", "secret");
    let doc = doc_on("kf19bad", "kf19", "table", &[refused.as_str()]);
    let r = call(h.addr, "POST", "/api/dashboards", &[JSON, ("Idempotency-Key", &key())], &post_body("transit", &doc))
        .await;
    assert_eq!((r.status, r.code().as_str()), (422, "invalid_document"), "{}", r.text());
    assert!(r.text().contains("bad_reference"));

    // A preview of a draft panel.
    let mut panel = draft_panel(FIVE);
    panel["data"]["query"]["source"] = json!("kf19");
    panel["data"]["query"]["format"] = json!("table");
    let r = post_preview(&h, "kf19", &preview_body(json!({"panel": panel}))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["rows"], 5);
    assert_eq!(r.json()["sql"], shown, "the preview shows the same T1");

    // The options of a draft variable (a preview): the first column is the value.
    let variable = json!({
        "kind": "query", "name": "order", "label": null, "hide": "none", "source": "kf19",
        "sql": [options], "multi": false, "include_all": false, "all_value": null, "refresh": "load",
        "sort": "alpha_asc", "regex": null, "default": ["o0001"]
    });
    let body = json!({
        "uid": "nodes", "from_ms": 1_794_211_200_000_i64, "to_ms": 1_794_232_800_000_i64,
        "dashboard_variables": [variable], "variables": {"order": {"all": false, "values": ["o0001"]}},
        "variable": "order"
    });
    let r = post_preview(&h, "kf19", &serde_json::to_vec(&body).unwrap()).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let answer = r.json();
    let values: Vec<&str> =
        answer["options"].as_array().unwrap().iter().map(|o| o["value"].as_str().unwrap()).collect();
    assert_eq!(values, ["o0001", "o0002", "o0004"]);

    // The options of the saved variable.
    let etag = etag_of(&get(h.addr, "/api/dashboards/kf19opts").await);
    let body = json!({
        "etag": etag, "from_ms": 1_794_211_200_000_i64, "to_ms": 1_794_232_800_000_i64,
        "variables": {"order": {"all": false, "values": ["o0001"]}}
    });
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards/kf19opts/variables/order/options",
        &[JSON],
        &serde_json::to_vec(&body).unwrap(),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let values: Vec<String> =
        r.json()["options"].as_array().unwrap().iter().map(|o| o["value"].as_str().unwrap().to_owned()).collect();
    assert_eq!(values, ["o0001", "o0002", "o0004"]);

    // The annotation query.
    let etag = etag_of(&get(h.addr, "/api/dashboards/kf19notes").await);
    let body = json!({"etag": etag, "from_ms": 1_794_211_200_000_i64, "to_ms": 1_794_232_800_000_i64, "variables": {}});
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards/kf19notes/annotations/0/query",
        &[JSON],
        &serde_json::to_vec(&body).unwrap(),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let j = r.json();
    assert_eq!(j["rows"], 2);
    assert_eq!((j["annotations"][0][2].as_str(), j["annotations"][0][3].as_str()), (Some("open"), Some("c01")));
    assert_eq!((j["annotations"][1][2].as_str(), j["annotations"][1][3].as_str()), (Some("void"), Some("c02")));

    // Each route wrote a line of the kind `kafka`, and no line holds the text of a query or a value of a record.
    let kinds: Vec<String> = runs(&h).iter().map(|l| l["kind"].as_str().unwrap().to_owned()).collect();
    for kind in ["panel", "preview", "options", "annotation"] {
        assert!(kinds.iter().any(|k| k == kind), "no line of the kind {kind}: {kinds:?}");
    }
    assert!(runs(&h).iter().all(|l| l["source_kind"] == "kafka"));
    for line in h.logger.memory_lines() {
        for needle in ["\"messages\"", "o0001", "customer", "\"void\""] {
            assert!(!line.contains(needle), "the log holds {needle}: {line}");
        }
    }
    let all = h.logger.memory_lines().join("\n");
    assert!(!all.contains(&kfs::env("HUNE_TEST_KFS_RO_PASSWORD")), "the log holds the password");
}

/// KF01, the log lines of the server: the user `hune_ro` gives `source.up`. Each deviant user gives
/// `source.misconfigured` with the check in the field `reason` (K2, K3 or K4). The advice A1 and A2 each write one
/// `source.advice` line for one change.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a broker: run tests/ci/kafkasource.sh"]
async fn kf01_the_server_logs_up_misconfigured_with_the_check_and_one_advice_line_for_each_change() {
    let h = start_with_files(block("kf01ro"), |_| {}, |_| {}).await;
    wait_state(&h, "kf01ro", "up", Duration::from_secs(90)).await;
    let up = lines(&h).into_iter().find(|l| l["event"] == "source.up" && l["source"] == "kf01ro").expect("source.up");
    assert_eq!(up["source_kind"], "kafka");
    assert!(!lines(&h).iter().any(|l| l["event"] == "source.misconfigured"));

    for (user, check) in kfs::bad_users() {
        let mut config =
            kfs::config_for(&user, &kfs::env("HUNE_TEST_KFS_BAD_PASSWORD"), KafkaSaslMechanism::ScramSha512);
        let id = format!("kf01{}", check.to_lowercase());
        config.id = SourceId::parse(&id).unwrap();
        let h = start_with_files(config, |_| {}, |_| {}).await;
        wait_state(&h, &id, "misconfigured", Duration::from_secs(90)).await;
        // The readiness stays 200: a misconfigured source does not stop the server (14.4).
        assert_eq!(state_of(&h, &id).await.0, 200);
        let line = lines(&h)
            .into_iter()
            .find(|l| l["event"] == "source.misconfigured" && l["source"] == id.as_str())
            .unwrap_or_else(|| panic!("{user}: no line source.misconfigured"));
        let reason = line["reason"].as_str().unwrap();
        assert!(reason.starts_with(&format!("{check}:")), "{user}: the reason is {reason:?}");
        assert_eq!(line["source_kind"], "kafka");
        assert!(line["kafka_code"].is_null() && line["clickhouse_code"].is_null() && line["mongo_code"].is_null());
        // The viewer gets the fixed text, not the reason.
        let r = get(h.addr, "/api/sources").await;
        assert!(!r.text().contains(reason), "the list of sources shows the reason");
    }

    // The advice: A1 for a topic that does not exist, A2 for a topic and a group that the account cannot describe.
    let ro = kfs::env("HUNE_TEST_KFS_RO_USER");
    kfs::admin_tool(
        &format!("kafka-acls.sh --add --force --allow-principal User:{ro} --operation Read --topic kf01-future"),
        &format!("security acl create --allow-principal User:{ro} --operation read --topic kf01-future"),
    );
    let mut config = block("kf01adv");
    config.topics.push("kf01-future".to_owned());
    config.topics.push(kfs::env("HUNE_TEST_KFS_SECRET_TOPIC"));
    config.groups = Some(vec!["g1".to_owned(), "kf01-no-such-group".to_owned()]);
    let h = start_with_files(config, |_| {}, |_| {}).await;
    wait_state(&h, "kf01adv", "up", Duration::from_secs(90)).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let advice: Vec<Value> = lines(&h).into_iter().filter(|l| l["event"] == "source.advice").collect();
    let a1: Vec<&Value> = advice.iter().filter(|l| l["check"] == "A1").collect();
    let a2: Vec<&Value> = advice.iter().filter(|l| l["check"] == "A2").collect();
    assert_eq!((a1.len(), a2.len()), (1, 1), "{advice:?}");
    assert_eq!(a1[0]["names"], json!(["kf01-future"]));
    let names = a2[0]["names"].to_string();
    assert!(names.contains("secret") && names.contains("kf01-no-such-group"), "{names}");
    assert_eq!(a1[0]["source"], "kf01adv");
}
