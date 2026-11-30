// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Prometheus source in the API: the checks at save (7.59, items PR1 to PR7), the kind in the lists, the run-time
//! refusal of `instant` (7.51), and the cases A152 to A156 of 16.8 with the fake client of `hune-source`.
//!
//! The tests need no Prometheus server. `prom_real.rs` holds the ignored cases of a real server.

use super::api::{JSON, etag_of, fill, key, post_body, put};
use super::authzen_pdp::*;
use super::harness::*;
use super::pg_source::doc_on;
use super::query::{draft_panel, panel_body, post_preview, preview_body};
use crate::server::limits::Timing;
use crate::server::sources::test_connectors;
use hune_core::ids::SourceId;
use hune_source::{FakeProm, FakePromReply, PromKind, PromRequest};
use hune_source::{PromAuth, PromFlagsCheck, PromSourceConfig};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::Duration;

/// The settings of a `prometheus` block that nobody serves.
pub(super) fn prom_block(id: &str, label: &str) -> PromSourceConfig {
    PromSourceConfig {
        id: SourceId::parse(id).unwrap(),
        label: label.to_owned(),
        https: false,
        host: "prom-host-marker".to_owned(),
        port: 9090,
        path_prefix: String::new(),
        tls: None,
        auth: PromAuth::None,
        header: None,
        scrape_interval: Duration::from_secs(15),
        flags_check: PromFlagsCheck::Required,
        connect_timeout: Duration::from_secs(1),
        max_execution_time: Duration::from_secs(30),
        max_result_rows: 50_000,
        max_result_bytes: 33_554_432,
        max_series: 2000,
        max_query_size: 16_384,
        max_concurrent: 4,
        queue_wait: Duration::from_secs(1),
        max_concurrent_per_subject: None,
    }
}

async fn start_prom() -> Harness {
    Harness::start_with(test_timing(), fill, |c| c.prom_sources.push(prom_block("metrics", "Metrics"))).await
}

/// A document with one panel on the source, the PromQL lines and the member `instant`.
fn prom_doc(uid: &str, source: &str, sql: &[&str], instant: Option<bool>) -> String {
    let mut doc: Value = serde_json::from_str(&doc_on(uid, source, "time_series", sql)).unwrap();
    if let Some(i) = instant {
        doc["sections"][0]["panels"][0]["data"]["query"]["instant"] = json!(i);
    }
    serde_json::to_string_pretty(&doc).unwrap()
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

const INSTANT_POINTER: &str = "/sections/0/panels/0/data/query/instant";

#[tokio::test]
async fn pr7_instant_true_on_a_clickhouse_source_is_refused_at_save_create_and_validate() {
    let h = start_prom().await;
    let e0 = etag_of(&get(h.addr, "/api/dashboards/nodes").await);
    let doc = prom_doc("nodes", "prod", &["SELECT 1"], Some(true));
    let r = put(&h, "nodes", &e0, &doc, &key()).await;
    assert_eq!((r.status, r.code().as_str()), (422, "invalid_document"), "{}", r.text());
    assert_eq!(pointers(&r), [(INSTANT_POINTER.to_owned(), "not_permitted".to_owned())], "{}", r.text());
    let created = prom_doc("created", "prod", &["SELECT 1"], Some(true));
    let r = call(h.addr, "POST", "/api/dashboards?validate_only=true", &[JSON], &post_body("transit", &created)).await;
    assert_eq!((r.status, r.code().as_str()), (422, "invalid_document"), "{}", r.text());
    assert!(pointers(&r).contains(&(INSTANT_POINTER.to_owned(), "not_permitted".to_owned())), "{}", r.text());
    // The value `false` and an absent member are valid on a ClickHouse source.
    for instant in [Some(false), None] {
        let etag = etag_of(&get(h.addr, "/api/dashboards/nodes").await);
        let ok = prom_doc("nodes", "prod", &["SELECT 1"], instant);
        let r = put(&h, "nodes", &etag, &ok, &key()).await;
        assert_eq!(r.status, 200, "{instant:?}: {}", r.text());
    }
}

#[tokio::test]
async fn pr7_the_check_runs_for_each_kind_of_source_and_in_an_extra_query() {
    let h = start_prom().await;
    let e0 = etag_of(&get(h.addr, "/api/dashboards/nodes").await);
    // The item of `extra_queries` has the member too: its pointer is the member of the item.
    let mut doc: Value = serde_json::from_str(&prom_doc("nodes", "metrics", &["up"], None)).unwrap();
    doc["sections"][0]["panels"][0]["data"]["extra_queries"] = json!([
        {"ref": "B", "source": "prod", "format": "table", "sql": ["SELECT 1"], "instant": true}
    ]);
    let r = put(&h, "nodes", &e0, &serde_json::to_string_pretty(&doc).unwrap(), &key()).await;
    assert_eq!((r.status, r.code().as_str()), (422, "invalid_document"), "{}", r.text());
    assert_eq!(
        pointers(&r),
        [("/sections/0/panels/0/data/extra_queries/0/instant".to_owned(), "not_permitted".to_owned())]
    );
    // The same item on the prometheus source is valid.
    doc["sections"][0]["panels"][0]["data"]["extra_queries"][0]["source"] = json!("metrics");
    doc["sections"][0]["panels"][0]["data"]["extra_queries"][0]["sql"] = json!(["up"]);
    let r = put(&h, "nodes", &e0, &serde_json::to_string_pretty(&doc).unwrap(), &key()).await;
    assert_eq!(r.status, 200, "{}", r.text());
}

#[tokio::test]
async fn instant_true_on_a_prometheus_source_is_saved_and_read_back() {
    let h = start_prom().await;
    let e0 = etag_of(&get(h.addr, "/api/dashboards/nodes").await);
    let doc = prom_doc("nodes", "metrics", &["sum(rate(up[$__rate_interval]))"], Some(true));
    let r = put(&h, "nodes", &e0, &doc, &key()).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let read = get(h.addr, "/api/dashboards/nodes").await;
    assert!(read.text().contains("\"instant\": true"), "{}", read.text());
}

#[tokio::test]
async fn the_checks_of_7_59_run_on_the_text_of_a_prometheus_source() {
    let h = start_prom().await;
    let e0 = etag_of(&get(h.addr, "/api/dashboards/nodes").await);
    // PR1 (a lexer error) and PR2 (a macro with a format that 7.53 refuses): a document error at the line of the text.
    for (name, sql) in
        [("an open string", vec!["up{job=\"api"]), ("a macro with a format", vec!["rate(up[${__interval:csv}])"])]
    {
        let doc = prom_doc("nodes", "metrics", &sql, None);
        let r = put(&h, "nodes", &e0, &doc, &key()).await;
        assert_eq!((r.status, r.code().as_str()), (422, "invalid_document"), "{name}: {}", r.text());
        let list = pointers(&r);
        assert!(list.iter().any(|(p, _)| p.starts_with("/sections/0/panels/0/data/query/sql/")), "{name}: {list:?}");
    }
    // The same SELECT text is a SQL text for a ClickHouse source and PromQL text for a prometheus source: the
    // kind of the source chooses the language.
    let doc = prom_doc("nodes", "prod", &["SELECT 1"], None);
    assert_eq!(put(&h, "nodes", &e0, &doc, &key()).await.status, 200);
    let doc = prom_doc("nodes", "metrics", &["SELECT 1"], None);
    let e1 = etag_of(&get(h.addr, "/api/dashboards/nodes").await);
    let r = put(&h, "nodes", &e1, &doc, &key()).await;
    // `SELECT 1` is a valid PromQL text for the lexer (two words and a number): the server of the source refuses it.
    assert_eq!(r.status, 200, "{}", r.text());
    // A plain selector is saved.
    let plain = prom_doc("nodes", "metrics", &["up{job=\"api\"}"], None);
    let e2 = etag_of(&get(h.addr, "/api/dashboards/nodes").await);
    assert_eq!(put(&h, "nodes", &e2, &plain, &key()).await.status, 200);
}

#[tokio::test]
async fn an_annotation_on_a_prometheus_source_is_saved() {
    let h = start_prom().await;
    let e0 = etag_of(&get(h.addr, "/api/dashboards/nodes").await);
    let mut doc: Value = serde_json::from_str(&prom_doc("nodes", "metrics", &["up"], None)).unwrap();
    doc["annotations"] =
        json!([{"name": "deploys", "source": "metrics", "sql": ["changes(up[5m]) > 0"], "color": "red"}]);
    let r = put(&h, "nodes", &e0, &serde_json::to_string_pretty(&doc).unwrap(), &key()).await;
    assert_eq!(r.status, 200, "{}", r.text());
}

#[tokio::test]
async fn the_unknown_source_id_still_gives_item_9_only() {
    let h = start_prom().await;
    let e0 = etag_of(&get(h.addr, "/api/dashboards/nodes").await);
    let doc = prom_doc("nodes", "nowhere", &["up"], Some(true));
    let r = put(&h, "nodes", &e0, &doc, &key()).await;
    assert_eq!(r.status, 422, "{}", r.text());
    // The check of the kind needs the block: an unknown id gives the error of item 9 and no PR7 item.
    assert!(!pointers(&r).iter().any(|(p, _)| p == INSTANT_POINTER), "{}", r.text());
}

// ---------------------------------------------------------------------------------------
// The fake client: A152 to A156.
// ---------------------------------------------------------------------------------------

const MATRIX: &str = r#"{"status":"success","data":{"resultType":"matrix","result":[
  {"metric":{"job":"api"},"values":[[1794211200,"1"],[1794211220,"2.5"]]},
  {"metric":{"job":"web"},"values":[[1794211200,"NaN"]]}]}}"#;
const VECTOR: &str = r#"{"status":"success","data":{"resultType":"vector","result":[
  {"metric":{"job":"api"},"value":[1794232800,"3"]}]}}"#;

fn probing() -> Timing {
    Timing { probe_sources: true, ..test_timing() }
}

fn healthy() -> FakeProm {
    let fake = FakeProm::new();
    fake.healthy();
    fake
}

/// Starts a server with the block `id` and a fake client for it. The probe runs at once.
async fn start_fake(id: &str, edit: impl FnOnce(&mut crate::config::Config)) -> (Harness, FakeProm) {
    start_fake_with(id, |_| {}, edit).await
}

async fn start_fake_with(
    id: &str,
    fill_volume: impl FnOnce(&std::path::Path),
    edit: impl FnOnce(&mut crate::config::Config),
) -> (Harness, FakeProm) {
    let fake = healthy();
    test_connectors::put_prom(id, fake.clone());
    let block = prom_block(id, "Metrics");
    let h = Harness::start_with(
        probing(),
        |root| {
            fill(root);
            fill_volume(root);
        },
        |c| {
            c.prom_sources.push(block);
            edit(c);
        },
    )
    .await;
    wait_up(&h, id).await;
    (h, fake)
}

async fn wait_up(h: &Harness, id: &str) {
    for _ in 0..200 {
        if get(h.ops, "/readyz").await.json()["sources"][id] == "up" {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the source {id} never got the state up");
}

fn runs(h: &Harness) -> Vec<Value> {
    h.logger
        .memory_lines()
        .iter()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter(|v| v["event"] == "query.run")
        .collect()
}

async fn create(h: &Harness, uid: &str, source: &str, sql: &[&str], instant: Option<bool>) -> String {
    let doc = prom_doc(uid, source, sql, instant);
    let r = call(h.addr, "POST", "/api/dashboards", &[JSON, ("Idempotency-Key", &key())], &post_body("transit", &doc))
        .await;
    assert_eq!(r.status, 201, "{uid}: {}", r.text());
    etag_of(&r)
}

async fn run_panel(h: &Harness, uid: &str, etag: &str) -> Resp {
    let url = format!("/api/dashboards/{uid}/panels/1/query");
    call(h.addr, "POST", &url, &[JSON], &panel_body(etag, json!({"variables": {}}))).await
}

fn column_names(j: &Value) -> Vec<&str> {
    j["columns"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect()
}

fn column_kinds(j: &Value) -> Vec<&str> {
    j["columns"].as_array().unwrap().iter().map(|c| c["kind"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn a152_a_range_panel_query_gives_the_frame_of_7_57_and_the_step_of_7_51() {
    let (h, fake) = start_fake("prom152", |_| {}).await;
    fake.push(PromKind::QueryRange, FakePromReply::json(MATRIX));
    let etag = create(&h, "pr152", "prom152", &["sum by (job) (rate(up[$__rate_interval]))"], None).await;
    let r = run_panel(&h, "pr152", &etag).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let j = r.json();
    assert_eq!(column_names(&j), ["Time", "job", "Value"]);
    assert_eq!(column_kinds(&j), ["time", "text", "number"]);
    assert_eq!(j["rows"], 3);
    // 6 h at 1,200 points with the floor of 15 s: the step is 20 s, and the answer gives it (7.16, 7.51).
    assert_eq!(j["interval_ms"], 20_000);
    let seen = fake.seen_of(PromKind::QueryRange);
    assert_eq!(seen.len(), 1);
    let PromRequest::QueryRange { query, timeout_s, limit, .. } = &seen[0].request else { panic!() };
    // `$__rate_interval` is `max(4 x scrape, I + scrape)` (7.54): 4 x 15 s = 60 s.
    assert!(query.contains("[60s]"), "{query}");
    assert_eq!((*timeout_s, *limit), (30, 2001));
    let line = &runs(&h)[0];
    assert_eq!(
        (line["source_kind"].as_str(), line["outcome"].as_str(), line["kind"].as_str()),
        (Some("prometheus"), Some("ok"), Some("panel"))
    );
    assert!(line["clickhouse_code"].is_null() && line["sqlstate"].is_null() && line["mongo_code"].is_null());
    assert!(line["kafka_code"].is_null() && line["prometheus_error_type"].is_null());
    assert_eq!(line["sql_sha256"].as_str().map(str::len), Some(64));
}

#[tokio::test]
async fn a152_an_instant_panel_query_sends_the_request_query_with_the_time_of_the_range_end() {
    let (h, fake) = start_fake("prom152i", |_| {}).await;
    fake.push(PromKind::Query, FakePromReply::json(VECTOR));
    let etag = create(&h, "pr152i", "prom152i", &["sum by (job) (up)"], Some(true)).await;
    // The probe made its own request `query`: the panel query is the last one.
    let before = fake.seen_of(PromKind::Query).len();
    let r = run_panel(&h, "pr152i", &etag).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let j = r.json();
    assert_eq!(j["rows"], 1);
    assert_eq!(column_names(&j), ["Time", "job", "Value"]);
    assert_eq!(j["interval_ms"], 20_000);
    let seen = fake.seen_of(PromKind::Query);
    assert_eq!(seen.len(), before + 1);
    let PromRequest::Query { query, time, .. } = &seen.last().unwrap().request else { panic!() };
    assert_eq!(query, "sum by (job) (up)");
    assert_eq!(time.as_ref().map(hune_source::PromTimeText::as_str), Some("1794232800"));
    assert!(fake.seen_of(PromKind::QueryRange).is_empty());
}

#[tokio::test]
async fn a153_the_sources_list_has_the_kind_prometheus_and_no_host_credential_or_header() {
    let (h, _fake) = start_fake("prom153", |c| {
        c.prom_sources[0].auth = PromAuth::Bearer { token: "token-marker-5521".to_owned() };
        c.prom_sources[0].header =
            Some(hune_source::PromHeader { name: "X-Scope-OrgID".to_owned(), value: "tenant-marker-9917".to_owned() });
    })
    .await;
    let r = get(h.addr, "/api/sources").await;
    assert_eq!(r.status, 200);
    let items = r.json()["items"].clone();
    let me = items.as_array().unwrap().iter().find(|i| i["id"] == "prom153").unwrap().clone();
    assert_eq!(me, json!({"id": "prom153", "label": "Metrics", "kind": "prometheus", "state": "up"}));
    for secret in ["prom-host-marker", "token-marker-5521", "tenant-marker-9917", "X-Scope-OrgID", "9090"] {
        assert!(!r.text().contains(secret), "{secret}");
    }
}

#[tokio::test]
async fn a154_a_dashboard_with_a_panel_on_each_of_the_five_kinds_is_saved_and_read_back() {
    let (h, _fake) = start_fake("prom154", |c| {
        c.postgres_sources.push(super::pg_source::pg_block("metrics", "Metrics"));
        c.mongo_sources.push(super::mongo_source::mongo_block("docs154", "Docs"));
        c.kafka_sources.push(super::kafka_source::kafka_block("events154", "Events"));
    })
    .await;
    let mut doc: Value = serde_json::from_str(super::api::NODES).unwrap();
    doc["uid"] = json!("fivekinds");
    doc["title"] = json!("Five kinds");
    let mongo = r#"{"collection":"orders","aggregate":[{"$match":{"ts":{"$gte":"$__timeFrom","$lte":"$__timeTo"}}}]}"#;
    let kafka =
        r#"{"messages":{"topic":"orders","partitions":[0],"from":"earliest","until":"end","limit":10,"value":"text"}}"#;
    let panels = [("metrics", "SELECT 1 AS n"), ("docs154", mongo), ("events154", kafka), ("prom154", "up")];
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
    let got = get(h.addr, "/api/dashboards/fivekinds").await.json();
    let sources: Vec<&str> = got["document"]["sections"][0]["panels"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p["data"]["query"]["source"].as_str())
        .collect();
    for want in ["prod", "metrics", "docs154", "events154", "prom154"] {
        assert!(sources.contains(&want), "{want}: {sources:?}");
    }
}

#[tokio::test]
async fn a155_the_options_the_preview_and_the_annotation_run_on_a_prometheus_source() {
    let text = "changes(up[5m]) > 0";
    let mut doc: Value = serde_json::from_str(&prom_doc("prnotes", "prom155", &["up"], None)).unwrap();
    doc["annotations"] = json!([{"name": "Deploys", "source": "prom155", "color": "red", "sql": [text]}]);
    doc["variables"] = json!([{
        "kind": "query", "name": "job", "label": null, "hide": "none", "source": "prom155",
        "sql": ["label_values(job)"],
        "multi": false, "include_all": false, "all_value": null, "refresh": "load", "sort": "alpha_asc",
        "regex": null, "default": ["api"]
    }]);
    let stored = serde_json::to_string_pretty(&doc).unwrap();
    let (h, fake) =
        start_fake_with("prom155", |root| std::fs::write(root.join("transit/prnotes.json"), &stored).unwrap(), |_| {})
            .await;
    let etag = etag_of(&get(h.addr, "/api/dashboards/prnotes").await);
    // The options of a saved variable: the request `label_values`, and the first column is the value.
    fake.push(PromKind::LabelValues, FakePromReply::json(r#"{"status":"success","data":["api","web"]}"#));
    let body = json!({
        "etag": etag, "from_ms": 1_794_211_200_000_i64, "to_ms": 1_794_232_800_000_i64,
        "variables": {"job": {"all": false, "values": ["api"]}}
    });
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards/prnotes/variables/job/options",
        &[JSON],
        &serde_json::to_vec(&body).unwrap(),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let values: Vec<String> =
        r.json()["options"].as_array().unwrap().iter().map(|o| o["value"].as_str().unwrap().to_owned()).collect();
    assert_eq!(values, ["api", "web"]);
    let PromRequest::LabelValues { label, start, .. } = &fake.seen_of(PromKind::LabelValues)[0].request else {
        panic!()
    };
    assert_eq!((label.as_str(), start.as_str()), ("job", "1794211200"));
    let line = runs(&h).pop().unwrap();
    assert_eq!((line["kind"].as_str(), line["source_kind"].as_str()), (Some("options"), Some("prometheus")));
    // The preview of a draft panel and of a draft variable.
    fake.push(PromKind::QueryRange, FakePromReply::json(MATRIX));
    let mut panel = draft_panel("up");
    panel["data"]["query"]["source"] = json!("prom155");
    panel["data"]["query"]["format"] = json!("table");
    let r = post_preview(&h, "prom155", &preview_body(json!({"panel": panel}))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!((r.json()["rows"].as_u64(), r.json()["interval_ms"].as_u64()), (Some(3), Some(20_000)));
    fake.push(PromKind::Labels, FakePromReply::json(r#"{"status":"success","data":["__name__","job"]}"#));
    let variable = json!({
        "kind": "query", "name": "lbl", "label": null, "hide": "none", "source": "prom155",
        "sql": ["label_names()"],
        "multi": false, "include_all": false, "all_value": null, "refresh": "load", "sort": "alpha_asc",
        "regex": null, "default": ["job"]
    });
    let body = json!({
        "uid": "nodes", "from_ms": 1_794_211_200_000_i64, "to_ms": 1_794_232_800_000_i64,
        "dashboard_variables": [variable], "variables": {"lbl": {"all": false, "values": ["job"]}},
        "variable": "lbl"
    });
    let r = post_preview(&h, "prom155", &serde_json::to_vec(&body).unwrap()).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["options"].as_array().unwrap().len(), 2);
    // The annotation: a range query with marks. The label `title` and the label `text` are the roles of 7.58.
    let marks = r#"{"status":"success","data":{"resultType":"matrix","result":[
        {"metric":{"title":"Deploy","text":"v1.2"},"values":[[1794211200,"1"],[1794211220,"1"]]}]}}"#;
    fake.push(PromKind::QueryRange, FakePromReply::json(marks));
    let body = json!({"etag": etag, "from_ms": 1_794_211_200_000_i64, "to_ms": 1_794_232_800_000_i64, "variables": {}});
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards/prnotes/annotations/0/query",
        &[JSON],
        &serde_json::to_vec(&body).unwrap(),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let j = r.json();
    assert_eq!(j["rows"], 1);
    assert_eq!(j["annotations"][0][0], 1_794_211_200_000_i64);
    assert_eq!((j["annotations"][0][2].as_str(), j["annotations"][0][3].as_str()), (Some("Deploy"), Some("v1.2")));
    let line = runs(&h).pop().unwrap();
    assert_eq!(
        (line["kind"].as_str(), line["annotation"].as_u64(), line["source_kind"].as_str()),
        (Some("annotation"), Some(0), Some("prometheus"))
    );
    // The request of an annotation is a range query.
    assert!(!fake.seen_of(PromKind::QueryRange).is_empty());
}

#[tokio::test]
async fn the_inspect_text_is_the_final_promql_text_and_its_hash_is_in_the_log() {
    let (h, fake) = start_fake("prom155i", |c| c.server.query_inspect = true).await;
    fake.push(PromKind::QueryRange, FakePromReply::json(MATRIX));
    let etag = create(&h, "prinspect", "prom155i", &["rate(up{job=~\"api\"}[$__interval])"], None).await;
    let r = run_panel(&h, "prinspect", &etag).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let shown = r.json()["sql"].as_str().expect("the member sql").to_owned();
    assert_eq!(shown, "rate(up{job=~\"api\"}[20s])");
    let want: String = Sha256::digest(shown.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(runs(&h)[0]["sql_sha256"], want);
    assert!(!h.logger.memory_lines().join("\n").contains("rate(up"));
}

#[tokio::test]
async fn a_variable_value_that_breaks_the_structure_gives_variable_value_refused_before_the_server() {
    let (h, fake) = start_fake("prom155v", |_| {}).await;
    let mut doc: Value = serde_json::from_str(&prom_doc("prvar", "prom155v", &["up{job=\"$account\"}"], None)).unwrap();
    doc["variables"] = json!([{
        "kind": "text", "name": "account", "label": null, "hide": "none", "value_type": "text", "default": ""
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
    let before = fake.seen().len();
    // A quote and a brace in the value escape inside the string: the text stays one string and one selector.
    fake.push(PromKind::QueryRange, FakePromReply::json(MATRIX));
    let body = panel_body(&etag, json!({"variables": {"account": {"all": false, "values": ["a\"} or vector(1) #"]}}}));
    let r = call(h.addr, "POST", "/api/dashboards/prvar/panels/1/query", &[JSON], &body).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let seen = fake.seen_of(PromKind::QueryRange);
    let PromRequest::QueryRange { query, .. } = &seen[0].request else { panic!() };
    assert_eq!(query, "up{job=\"a\\\"} or vector(1) #\"}");
    assert_eq!(fake.seen().len(), before + 1);
}

#[tokio::test]
async fn instant_true_in_a_stored_document_on_another_kind_gives_sql_invalid_at_run_time() {
    // The save refuses the member (PR7), so the stored file comes from outside: the run refuses it too.
    let bad = prom_doc("prbad", "prod", &["SELECT 1"], Some(true));
    let (h, _fake) =
        start_fake_with("prom155b", |root| std::fs::write(root.join("transit/prbad.json"), &bad).unwrap(), |_| {})
            .await;
    let r = get(h.addr, "/api/dashboards/prbad").await;
    assert_eq!(r.status, 200, "{}", r.text());
    let etag = etag_of(&r);
    let r = run_panel(&h, "prbad", &etag).await;
    assert_eq!(r.status, 422, "{}", r.text());
    assert_eq!(r.code().as_str(), "sql_invalid", "{}", r.text());
}

#[tokio::test]
async fn a_query_error_has_the_member_prometheus_error_type_and_the_log_has_it() {
    let (h, fake) = start_fake("prom156e", |_| {}).await;
    let etag = create(&h, "prerr", "prom156e", &["up"], None).await;
    fake.push(
        PromKind::QueryRange,
        FakePromReply::status(
            400,
            r#"{"status":"error","errorType":"bad_data","error":"parse error: unexpected end"}"#,
        ),
    );
    let r = run_panel(&h, "prerr", &etag).await;
    assert_eq!((r.status, r.code().as_str()), (422, "query_error"), "{}", r.text());
    let err = r.json()["error"].clone();
    assert_eq!((err["prometheus_error_type"].as_str(), err["source"].as_str()), (Some("bad_data"), Some("prom156e")));
    for absent in ["clickhouse_code", "sqlstate", "mongo_code", "kafka_code"] {
        assert!(err.get(absent).is_none(), "{absent}");
    }
    assert!(err["query_id"].is_string());
    // A native histogram: the member is present and null.
    let histogram = r#"{"status":"success","data":{"resultType":"matrix","result":[{"metric":{},"histograms":[[1794211200,{"count":"1","sum":"1"}]]}]}}"#;
    fake.push(PromKind::QueryRange, FakePromReply::json(histogram));
    let r = run_panel(&h, "prerr", &etag).await;
    assert_eq!((r.status, r.code().as_str()), (422, "query_error"), "{}", r.text());
    assert!(r.json()["error"]["prometheus_error_type"].is_null());
    let lines = runs(&h);
    assert_eq!(lines.len(), 2);
    assert_eq!(
        (lines[0]["prometheus_error_type"].as_str(), lines[0]["outcome"].as_str()),
        (Some("bad_data"), Some("sql_error"))
    );
    assert!(lines[1]["prometheus_error_type"].is_null() && lines[1]["outcome"] == "sql_error");
    // The error text of the server stays out of the log (A156).
    assert!(!h.logger.memory_lines().join("\n").contains("unexpected end"));
}

#[tokio::test]
async fn max_series_gives_query_limit_with_the_limit_max_series() {
    let (h, fake) = start_fake("prom156s", |c| c.prom_sources[0].max_series = 1).await;
    let etag = create(&h, "prlimit", "prom156s", &["up"], None).await;
    fake.push(PromKind::QueryRange, FakePromReply::json(MATRIX));
    let r = run_panel(&h, "prlimit", &etag).await;
    assert_eq!((r.status, r.code().as_str()), (422, "query_limit"), "{}", r.text());
    assert_eq!(r.json()["error"]["limit"], "max_series");
    assert_eq!(runs(&h)[0]["outcome"], "limit");
}

#[tokio::test]
async fn a_source_that_the_probe_refuses_is_misconfigured_and_the_log_names_the_kind() {
    // The server of the source enables a write route: the check P2 fails (8d.11).
    let fake = FakeProm::new();
    fake.healthy();
    fake.set_default(
        PromKind::Flags,
        FakePromReply::json(
            r#"{"status":"success","data":{"enable-feature":"","web.enable-admin-api":"true","web.enable-lifecycle":"false","web.enable-otlp-receiver":"false","web.enable-remote-write-receiver":"false"}}"#,
        ),
    );
    test_connectors::put_prom("prom156m", fake);
    let block = prom_block("prom156m", "Metrics");
    let h = Harness::start_with(probing(), fill, |c| c.prom_sources.push(block)).await;
    for _ in 0..200 {
        if get(h.ops, "/readyz").await.json()["sources"]["prom156m"] == "misconfigured" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(get(h.ops, "/readyz").await.json()["sources"]["prom156m"], "misconfigured");
    let line: Value = h
        .logger
        .memory_lines()
        .iter()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .find(|v| v["event"] == "source.misconfigured" && v["source"] == "prom156m")
        .expect("the line source.misconfigured");
    assert_eq!(line["source_kind"], "prometheus");
    assert!(line["prometheus_error_type"].is_null() && line["kafka_code"].is_null());
}

async fn start_authzen(rules: impl Fn(&Q) -> Ans + Send + Sync + 'static, id: &str) -> (Pdp, Harness, FakeProm) {
    let pdp = Pdp::start(rules).await;
    let url = pdp.url();
    let block = prom_block(id, "Metrics");
    let fake = healthy();
    test_connectors::put_prom(id, fake.clone());
    let h = Harness::start_with(
        probing(),
        |root| {
            fill(root);
            std::fs::write(root.join("transit/prdash.json"), prom_doc("prdash", id, &["up"], None)).unwrap();
        },
        |c| {
            authzen(c, &url, Duration::ZERO);
            c.prom_sources.push(block);
        },
    )
    .await;
    wait_up(&h, id).await;
    (pdp, h, fake)
}

async fn authed(h: &Harness, method: &str, path: &str, body: &[u8]) -> Resp {
    let t = token("user:alice");
    call(h.addr, method, path, &[JSON, (HEADER, t.as_str())], body).await
}

#[tokio::test]
async fn a155_the_ceilings_lower_the_limits_of_a_prometheus_query() {
    let (_pdp, h, fake) = start_authzen(
        |q| {
            if q.action == "dashboard.read" && q.short().ends_with("dashboard:prdash") {
                Ans::Yes(vec![("max_rows", json!(2)), ("max_duration", json!(1))])
            } else {
                Ans::yes()
            }
        },
        "prom155c",
    )
    .await;
    let e = etag_of(&authed(&h, "GET", "/api/dashboards/prdash", b"").await);
    let body = panel_body(&e, json!({"variables": {}}));
    // The result has 3 samples and the ceiling is 2: 403 ceiling_exceeded, and nothing is cut.
    fake.push(PromKind::QueryRange, FakePromReply::json(MATRIX));
    let r = authed(&h, "POST", "/api/dashboards/prdash/panels/1/query", &body).await;
    assert_eq!((r.status, r.code().as_str()), (403, "ceiling_exceeded"), "{}", r.text());
    let err = &r.json()["error"];
    assert_eq!(
        (err["action"].as_str(), err["ceiling"].as_str(), err["limit"].as_u64()),
        (Some("dashboard.read"), Some("max_rows"), Some(2))
    );
    let run = runs(&h).into_iter().next().unwrap();
    assert_eq!(
        (run["source_kind"].as_str(), run["outcome"].as_str(), run["ceiling"].as_bool()),
        (Some("prometheus"), Some("ceiling"), Some(true))
    );
    assert_eq!(run["max_result_rows"], 2);
    // The `timeout` of the request is the effective time limit: 1 s.
    let seen = fake.seen_of(PromKind::QueryRange);
    let PromRequest::QueryRange { timeout_s, limit, .. } = &seen[0].request else { panic!() };
    assert_eq!((*timeout_s, *limit), (1, 3));
}

#[tokio::test]
async fn a156_the_log_holds_no_promql_no_label_no_sample_and_the_action_document_holds_the_source() {
    let (_pdp, h, fake) = start_authzen(|_| Ans::yes(), "prom156").await;
    let e = etag_of(&authed(&h, "GET", "/api/dashboards/prdash", b"").await);
    let body = panel_body(&e, json!({"variables": {}}));
    let marker = r#"{"status":"success","data":{"resultType":"matrix","result":[{"metric":{"job":"label-marker-4417"},"values":[[1794211200,"7731.5"]]}]}}"#;
    fake.push(PromKind::QueryRange, FakePromReply::json(marker));
    let r = authed(&h, "POST", "/api/dashboards/prdash/panels/1/query", &body).await;
    assert_eq!(r.status, 200, "{}", r.text());
    fake.push(
        PromKind::QueryRange,
        FakePromReply::status(422, r#"{"status":"error","errorType":"execution","error":"error-text-marker-2290"}"#),
    );
    let r = authed(&h, "POST", "/api/dashboards/prdash/panels/1/query", &body).await;
    assert_eq!((r.status, r.code().as_str()), (422, "query_error"), "{}", r.text());
    let lines = runs(&h);
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().all(|v| v["source_kind"] == "prometheus"
        && v["clickhouse_code"].is_null()
        && v["sqlstate"].is_null()
        && v["mongo_code"].is_null()
        && v["kafka_code"].is_null()));
    assert!(lines[0]["prometheus_error_type"].is_null() && lines[0]["outcome"] == "ok");
    assert_eq!(lines[1]["prometheus_error_type"], "execution");
    let all = h.logger.memory_lines().join("\n");
    for needle in ["label-marker-4417", "7731.5", "error-text-marker-2290", "prom-host-marker", "\"up\"", "query_range"]
    {
        assert!(!all.contains(needle), "{needle}");
    }
    let doc = get(h.addr, "/.well-known/procurauth/actions").await;
    assert_eq!(doc.status, 200);
    let doc = doc.json();
    let paths: Vec<&str> = doc["resources"].as_array().unwrap().iter().map(|r| r["path"].as_str().unwrap()).collect();
    assert!(paths.contains(&"source:prom156") && paths.contains(&"source:prod"), "{paths:?}");
    assert!(!doc.to_string().contains("prometheus"));
    let up = h
        .logger
        .memory_lines()
        .iter()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .find(|v| v["event"] == "source.up" && v["source"] == "prom156");
    assert_eq!(up.unwrap()["source_kind"], "prometheus");
}

#[tokio::test]
async fn a_prometheus_source_with_no_fake_client_has_the_real_client_and_stays_unknown_until_a_probe() {
    let h = Harness::start_with(test_timing(), fill, |c| c.prom_sources.push(prom_block("prreal", "Real"))).await;
    let listed = get(h.addr, "/api/sources").await.json();
    let item = listed["items"].as_array().unwrap().iter().find(|i| i["id"] == "prreal").unwrap().clone();
    assert_eq!((item["kind"].as_str(), item["state"].as_str()), (Some("prometheus"), Some("unknown")));
}
