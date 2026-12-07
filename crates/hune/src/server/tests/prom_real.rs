// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Prometheus source in the API with the real client and a real Prometheus: the case PQ15 of 16.9p.
//!
//! Each test is `#[ignore]`: `tests/ci/promsource.sh` starts the servers of the fixture and sets the variable
//! `HUNE_TEST_PQS_PROM_URL` (a Prometheus with the four write flags off, for example `http://127.0.0.1:9090`). It then
//! runs these tests with `cargo test -p hune --bin hune -- --ignored prom_real`. The server under test is a `Harness` of
//! this crate. No fake client is registered for the ids of these tests, so the source has the real client. The
//! samples are the samples of `tests/fixtures/prometheus-source/backfill.om`.

use super::api::{JSON, etag_of, fill, key, post_body};
use super::harness::*;
use super::pg_source::doc_on;
use super::prom_source::prom_block;
use super::query::{draft_panel, panel_body, post_preview, preview_body};
use crate::server::limits::Timing;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};

const FROM_MS: i64 = 1_794_211_200_000;
const TO_MS: i64 = 1_794_213_000_000;

fn probing() -> Timing {
    Timing { probe_sources: true, ..test_timing() }
}

/// The block of the Prometheus of the variable `HUNE_TEST_PQS_PROM_URL`, with the id `id`.
fn block(id: &str) -> hune_source::PromSourceConfig {
    let url = std::env::var("HUNE_TEST_PQS_PROM_URL").expect("the variable HUNE_TEST_PQS_PROM_URL");
    let rest = url.strip_prefix("http://").expect("an http URL");
    let (host, port) = rest.trim_end_matches('/').rsplit_once(':').expect("a host and a port");
    let mut c = prom_block(id, "Metrics");
    c.host = host.to_owned();
    c.port = port.parse().expect("a port");
    c.limits.connect_timeout = Duration::from_secs(5);
    c.limits.max_execution_time = Duration::from_secs(30);
    c
}

async fn wait_up(h: &Harness, id: &str) {
    let start = Instant::now();
    loop {
        if get(h.ops, "/readyz").await.json()["sources"][id] == "up" {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "the source {id} did not get the state up");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn runs(h: &Harness) -> Vec<Value> {
    h.logger
        .memory_lines()
        .iter()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter(|v| v["event"] == "query.run")
        .collect()
}

async fn create(h: &Harness, doc: &str) -> String {
    let r =
        call(h.addr, "POST", "/api/dashboards", &[JSON, ("Idempotency-Key", &key())], &post_body("transit", doc)).await;
    assert_eq!(r.status, 201, "{}", r.text());
    etag_of(&r)
}

fn body(etag: &str) -> Vec<u8> {
    panel_body(etag, json!({"from_ms": FROM_MS, "to_ms": TO_MS, "variables": {}}))
}

/// PQ15: the server path with the real client. An options query, a preview, an annotation query and a panel query run
/// on a `prometheus` source. With `server.query_inspect = true`, the inspect text is the final PromQL text. The line
/// `query.run` has `source_kind` `prometheus`, the field `prometheus_error_type` and the SHA-256 of the final text.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a Prometheus: run tests/ci/promsource.sh"]
async fn pq15_the_four_routes_run_on_a_real_prometheus_source_with_the_inspect_text_and_the_log_line() {
    let panel_text = "sum by (host) (fx_load)";
    let mut doc: Value = serde_json::from_str(&doc_on("pq15", "pq15", "table", &[panel_text])).unwrap();
    doc["annotations"] = json!([{"name": "Marks", "source": "pq15", "color": "red", "sql": ["fx_marks{kind=\"a\"}"]}]);
    doc["variables"] = json!([{
        "kind": "query", "name": "host", "label": null, "hide": "none", "source": "pq15",
        "sql": ["label_values(fx_load, host)"], "multi": false, "include_all": false, "all_value": null,
        "refresh": "load", "sort": "alpha_asc", "regex": null, "default": ["h1"]
    }]);
    let stored = serde_json::to_string_pretty(&doc).unwrap();
    let h = Harness::start_with(
        probing(),
        |root| {
            fill(root);
            std::fs::write(root.join("transit/pq15.json"), &stored).unwrap();
        },
        |c| {
            c.server.query_inspect = true;
            c.prom_sources.push(block("pq15"));
        },
    )
    .await;
    wait_up(&h, "pq15").await;
    let listed = get(h.addr, "/api/sources").await.json();
    let item = listed["items"].as_array().unwrap().iter().find(|i| i["id"] == "pq15").unwrap().clone();
    assert_eq!((item["kind"].as_str(), item["state"].as_str()), (Some("prometheus"), Some("up")));
    let etag = etag_of(&get(h.addr, "/api/dashboards/pq15").await);
    // The panel query: a range query with a time column, a label column and a value column.
    let r = call(h.addr, "POST", "/api/dashboards/pq15/panels/1/query", &[JSON], &body(&etag)).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let j = r.json();
    let names: Vec<&str> = j["columns"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Time", "host", "Value"]);
    assert!(j["rows"].as_u64().unwrap() >= 2, "{j}");
    // The inspect text is the final PromQL text, and the log line has its hash.
    assert_eq!(j["sql"], panel_text);
    let want: String = Sha256::digest(panel_text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let line = runs(&h).into_iter().next().unwrap();
    assert_eq!((line["source_kind"].as_str(), line["outcome"].as_str()), (Some("prometheus"), Some("ok")));
    assert_eq!(line["sql_sha256"], want);
    assert!(line.get("prometheus_error_type").is_some_and(Value::is_null));
    // An options query: the values of the label `host`.
    let options = json!({"etag": etag, "from_ms": FROM_MS, "to_ms": TO_MS, "variables": {"host": {"all": false, "values": ["h1"]}}});
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards/pq15/variables/host/options",
        &[JSON],
        &serde_json::to_vec(&options).unwrap(),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let answer = r.json();
    let values: Vec<&str> =
        answer["options"].as_array().unwrap().iter().map(|o| o["value"].as_str().unwrap()).collect();
    assert_eq!(values, ["h1", "h2"]);
    // A preview of a draft panel.
    let mut draft = draft_panel("fx_load");
    draft["data"]["query"]["source"] = json!("pq15");
    draft["data"]["query"]["format"] = json!("table");
    let preview = preview_body(json!({"panel": draft, "from_ms": FROM_MS, "to_ms": TO_MS}));
    let r = post_preview(&h, "pq15", &preview).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["sql"], "fx_load");
    // An annotation query: the series `a` of `fx_marks` has the regions of the example of 7.58.
    let marks = json!({"etag": etag, "from_ms": FROM_MS, "to_ms": TO_MS, "variables": {}});
    let r =
        call(h.addr, "POST", "/api/dashboards/pq15/annotations/0/query", &[JSON], &serde_json::to_vec(&marks).unwrap())
            .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["annotations"].as_array().unwrap().len(), 2, "{}", r.text());
    // A query that the server refuses: `prometheus_error_type` is in the error and in the log line.
    let bad = doc_on("pq15bad", "pq15", "table", &["sum("]);
    let etag_bad = create(&h, &bad).await;
    let r = call(h.addr, "POST", "/api/dashboards/pq15bad/panels/1/query", &[JSON], &body(&etag_bad)).await;
    assert_eq!((r.status, r.code().as_str()), (422, "query_error"), "{}", r.text());
    assert_eq!(r.json()["error"]["prometheus_error_type"], "bad_data");
    let last = runs(&h).into_iter().last().unwrap();
    assert_eq!(last["prometheus_error_type"], "bad_data");
}
