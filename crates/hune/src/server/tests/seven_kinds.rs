// SPDX-License-Identifier: MIT OR Apache-2.0
//! A dashboard with one panel on each of the seven kinds of source, for the milestone cases A52, A147, A152 and A157 of 16.8.
//! A case starts the server with the block of its own source, and `add_other_kinds` adds a block of each other kind. No
//! server serves the added blocks: a save and a read back need none.

use super::api::{JSON, etag_of, key, post_body};
use super::harness::*;
use super::pg_source::doc_on;
use serde_json::{Value, json};

/// The seven kinds of source (8.2), in the order of the panels of `save_seven_kinds`.
pub(super) const KINDS: [&str; 7] = ["clickhouse", "postgres", "mongodb", "kafka", "prometheus", "mysql", "redis"];

/// Adds to `c` a block of each kind that `c` has no block of. The id of a new block is a short name of its kind and `tag`.
/// The harness always has the `clickhouse` source `prod`.
pub(super) fn add_other_kinds(c: &mut crate::config::Config, tag: &str) {
    let id = |short: &str| format!("{short}{tag}");
    if c.postgres_sources.is_empty() {
        c.postgres_sources.push(super::pg_source::pg_block(&id("pg"), "Metrics"));
    }
    if c.mongo_sources.is_empty() {
        c.mongo_sources.push(super::mongo_source::mongo_block(&id("mg"), "Docs"));
    }
    if c.kafka_sources.is_empty() {
        c.kafka_sources.push(super::kafka_source::kafka_block(&id("kf"), "Events"));
    }
    if c.prom_sources.is_empty() {
        c.prom_sources.push(super::prom_source::prom_block(&id("pm"), "Series"));
    }
    if c.mysql_sources.is_empty() {
        // No server listens on the port 9 of the tests.
        c.mysql_sources.push(super::mysql_source::mysql_block(&id("my"), "Shop", 9));
    }
    if c.redis_sources.is_empty() {
        c.redis_sources.push(super::redis_source::redis_block(&id("rd"), "Cache"));
    }
}

/// A query text of the kind `kind` that the checks at save accept with the blocks of the tests.
pub(super) fn text_of(kind: &str) -> &'static str {
    match kind {
        "mongodb" => {
            r#"{"collection":"orders","aggregate":[{"$match":{"ts":{"$gte":"$__timeFrom","$lte":"$__timeTo"}}}]}"#
        }
        "kafka" => r#"{"offsets":{"topic":"orders","partitions":[0]}}"#,
        "prometheus" => "up",
        "redis" => r#"{"dbsize":{}}"#,
        _ => "SELECT 1 AS n",
    }
}

/// Saves the dashboard `uid` with one panel on a source of each kind of `KINDS`, in that order, with the panel ids 90 to 96.
/// The sources come from `GET /api/sources`. The function reads the dashboard back and checks the kind of the source of
/// each panel. It gives the etag of the save and the source id of each panel.
pub(super) async fn save_seven_kinds(h: &Harness, uid: &str) -> (String, Vec<String>) {
    let items = get(h.addr, "/api/sources").await.json()["items"].clone();
    let items = items.as_array().expect("the list of the sources");
    let ids: Vec<String> = KINDS
        .iter()
        .map(|kind| {
            let item =
                items.iter().find(|i| i["kind"] == *kind).unwrap_or_else(|| panic!("no source of the kind {kind}"));
            item["id"].as_str().unwrap().to_owned()
        })
        .collect();
    let kind_of =
        |id: &str| items.iter().find(|i| i["id"] == id).and_then(|i| i["kind"].as_str()).unwrap_or("").to_owned();
    let mut doc: Value = serde_json::from_str(&doc_on(uid, "prod", "table", &["SELECT 1 AS n"])).unwrap();
    doc["title"] = json!("Seven kinds");
    doc["sections"][0]["panels"] = json!([]);
    for (id, (source, kind)) in (90_u32..).zip(ids.iter().zip(KINDS)) {
        let raw: Value = serde_json::from_str(&doc_on("x", source, "table", &[text_of(kind)])).unwrap();
        let mut panel = raw["sections"][0]["panels"][0].clone();
        panel["id"] = json!(id);
        panel["grid"]["y"] = json!(id * 10);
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
    let got = get(h.addr, &format!("/api/dashboards/{uid}")).await.json();
    let kinds: Vec<String> = got["document"]["sections"][0]["panels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| kind_of(p["data"]["query"]["source"].as_str().unwrap_or("")))
        .collect();
    assert_eq!(kinds, KINDS, "the kind of the source of each panel, in the order of the panels");
    (etag, ids)
}
