// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Prometheus source in the API, the parts that need no client: the checks at save (7.59, items PR1 to PR7), the
//! kind in the lists, and the run-time refusal of `instant` (7.51).
//!
//! The tests with the fake client of the source (A152 to A156) need the client of lot B: see `prom_real.rs` for the
//! ignored cases of a real server.

use super::api::{JSON, etag_of, fill, key, post_body, put};
use super::harness::*;
use super::pg_source::doc_on;
use hune_core::ids::SourceId;
use hune_source::{PromAuth, PromFlagsCheck, PromSourceConfig};
use serde_json::{Value, json};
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
