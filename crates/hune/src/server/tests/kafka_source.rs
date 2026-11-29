// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Kafka source in the API: the cases A147 to A151 of 16.8, the dispatch by the kind of the source,
//! the errors of 6.8 and the log line of a query.
//!
//! The tests use the fake client of `hune-source` through `test_connectors`: they need no broker. The
//! tests with the real client are the ignored cases KF19 of `tests/ci/kafkasource.sh`.

use super::api::{JSON, NODES, etag_of, fill, key, post_body, put};
use super::authzen_pdp::*;
use super::harness::*;
use super::pg_source::doc_on;
use super::query::{draft_panel, panel_body, post_preview, preview_body};
use crate::server::limits::Timing;
use crate::server::sources::test_connectors;
use hune_core::ids::SourceId;
use hune_core::kafka::{KafkaHeader, KafkaRecord};
use hune_source::{
    FakeKafka, FakeKafkaReply as Reply, KafkaApiRange, KafkaApiVersionsAnswer, KafkaBrokerId, KafkaCommittedPartition,
    KafkaConnector, KafkaError, KafkaFetchAnswer, KafkaFetchedPartition, KafkaGroupAnswer, KafkaIsolation,
    KafkaListOffsetsAnswer, KafkaMetaBroker, KafkaMetaPartition, KafkaMetaTopic, KafkaMetadataAnswer,
    KafkaOffsetFetchAnswer, KafkaOffsetPartition, KafkaSaslMechanism, KafkaSourceConfig, KafkaTlsMode,
};
use hune_source::{KafkaBroker, kafka_probe::operation, kafka_wire::ApiKey};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::Duration;

const MESSAGES: &str =
    r#"{"messages":{"topic":"orders","partitions":[0],"from":"earliest","until":"end","limit":10,"value":"text"}}"#;
const OFFSETS: &str = r#"{"offsets":{"topic":"orders","partitions":[0]}}"#;
const LAG: &str = r#"{"lag":{"groups":["billing"],"topics":["orders"],"by":"partition"}}"#;

/// The settings of a `kafka` block that no broker serves: the tests give it a fake client.
pub(super) fn kafka_block(id: &str, label: &str) -> KafkaSourceConfig {
    KafkaSourceConfig {
        id: SourceId::parse(id).unwrap(),
        label: label.to_owned(),
        brokers: vec![KafkaBroker { host: "kafka-host-marker".to_owned(), port: 9092 }],
        tls_mode: KafkaTlsMode::Disable,
        tls_ca_pem: None,
        sasl_mechanism: KafkaSaslMechanism::ScramSha512,
        user: Some("kafka-user-marker".to_owned()),
        password: Some("kafka-password-marker".to_owned()),
        client_id: "hune-client-marker".to_owned(),
        topics: vec!["orders".to_owned(), "refunds".to_owned()],
        groups: Some(vec!["billing".to_owned()]),
        isolation: KafkaIsolation::ReadCommitted,
        connect_timeout: Duration::from_secs(2),
        max_execution_time: Duration::from_secs(30),
        max_result_rows: 50_000,
        max_result_bytes: 33_554_432,
        max_scan_offsets: 1_000_000,
        max_fetch_bytes: 268_435_456,
        max_batch_bytes: 8_388_608,
        max_partitions: 256,
        max_concurrent: 4,
        queue_wait: Duration::from_secs(1),
        max_concurrent_per_subject: None,
    }
}

fn partition(index: i32) -> KafkaMetaPartition {
    KafkaMetaPartition { error_code: 0, index, leader: 1 }
}

fn topic(name: &str, partitions: &[i32]) -> KafkaMetaTopic {
    KafkaMetaTopic {
        error_code: 0,
        name: name.to_owned(),
        partitions: partitions.iter().map(|p| partition(*p)).collect(),
        authorized_operations: operation::bit(operation::READ) | operation::bit(operation::DESCRIBE),
    }
}

/// A fake that passes the probe and knows the topics `orders` (partitions 0 and 1) and `refunds`.
pub(super) fn healthy() -> FakeKafka {
    let fake = FakeKafka::new();
    fake.default_api_versions(Reply::ok(KafkaApiVersionsAnswer {
        error_code: 0,
        apis: ApiKey::ALL.iter().map(|k| KafkaApiRange { key: k.code(), min: 0, max: k.version() + 2 }).collect(),
    }));
    fake.default_metadata(Reply::ok(KafkaMetadataAnswer {
        brokers: vec![KafkaMetaBroker {
            node_id: 1,
            host: "kafka-host-marker".to_owned(),
            port: 9092,
            listed: Some(KafkaBrokerId(0)),
        }],
        topics: vec![topic("orders", &[0, 1]), topic("refunds", &[0])],
        cluster_authorized_operations: 0,
    }));
    fake.default_describe_groups(Reply::ok(vec![KafkaGroupAnswer {
        error_code: 0,
        group_id: "billing".to_owned(),
        authorized_operations: operation::bit(operation::DESCRIBE),
    }]));
    fake.default_find_coordinator(Reply::ok(KafkaBrokerId(0)));
    fake
}

fn offsets_answer(ends: &[(i32, i64)]) -> Reply<KafkaListOffsetsAnswer> {
    Reply::ok(KafkaListOffsetsAnswer {
        topics: vec![(
            "orders".to_owned(),
            ends.iter()
                .map(|(partition, offset)| KafkaOffsetPartition {
                    partition: *partition,
                    error_code: 0,
                    timestamp: -1,
                    offset: *offset,
                })
                .collect(),
        )],
    })
}

fn record(offset: i64, value: &str) -> KafkaRecord {
    KafkaRecord {
        partition: 0,
        offset,
        timestamp_ms: Some(1_794_211_200_000 + offset * 1000),
        key: Some(format!("k{offset}").into_bytes()),
        value: Some(value.as_bytes().to_vec()),
        headers: vec![KafkaHeader { name: b"type".to_vec(), value: Some(b"order".to_vec()) }],
    }
}

/// Scripts the answers of one query `messages` on the partition 0 of `orders`: the start 0, the end `values.len()`
/// and one Fetch with the records.
fn script_messages(fake: &FakeKafka, values: &[&str]) {
    let end = values.len() as i64;
    fake.push_list_offsets(offsets_answer(&[(0, 0), (1, 0)]));
    fake.push_list_offsets(offsets_answer(&[(0, end), (1, 0)]));
    fake.push_fetch(Reply::ok(KafkaFetchAnswer {
        partitions: vec![KafkaFetchedPartition::with_records(
            "orders",
            0,
            values.iter().enumerate().map(|(i, v)| record(i as i64, v)).collect(),
            Some(end),
        )],
        answer_bytes: 100,
    }));
}

fn probing() -> Timing {
    Timing { probe_sources: true, ..test_timing() }
}

/// Starts a server with the block `id` and a fake client for it. The probe runs at once.
async fn start_kafka(id: &str, edit: impl FnOnce(&mut crate::config::Config)) -> (Harness, FakeKafka) {
    start_kafka_with(id, |_| {}, edit).await
}

async fn start_kafka_with(
    id: &str,
    fill_volume: impl FnOnce(&std::path::Path),
    edit: impl FnOnce(&mut crate::config::Config),
) -> (Harness, FakeKafka) {
    let block = kafka_block(id, "Events");
    let fake = healthy();
    test_connectors::put_kafka(id, connector(&fake));
    let h = Harness::start_with(
        probing(),
        |root| {
            fill(root);
            fill_volume(root);
        },
        |c| {
            c.kafka_sources.push(block);
            edit(c);
        },
    )
    .await;
    wait_up(&h, id).await;
    (h, fake)
}

fn connector(fake: &FakeKafka) -> KafkaConnector {
    let fake = fake.clone();
    KafkaConnector::from_fn(move |_options| {
        let f = fake.clone();
        async move { Ok::<FakeKafka, KafkaError>(f) }
    })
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

/// The text of a dashboard whose only variable is the `text` variable `account`.
fn doc_with_account(uid: &str, source: &str, sql: &str) -> String {
    let mut doc: Value = serde_json::from_str(&doc_on(uid, source, "table", &[sql])).unwrap();
    doc["variables"] = json!([{
        "kind": "text", "name": "account", "label": null, "hide": "none", "value_type": "text", "default": ""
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

fn column_names(j: &Value) -> Vec<&str> {
    j["columns"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect()
}

fn column_kinds(j: &Value) -> Vec<&str> {
    j["columns"].as_array().unwrap().iter().map(|c| c["kind"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn a147_a_panel_query_messages_gives_the_frame_of_7_16f_and_a_log_line_with_the_kind() {
    let (h, fake) = start_kafka("events147", |_| {}).await;
    script_messages(&fake, &["alpha", "beta", "gamma"]);
    let etag = create(&h, "kfmessages", "events147", &[MESSAGES]).await;
    let r = run_panel(&h, "kfmessages", &etag).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let j = r.json();
    assert_eq!(j["rows"], 3);
    assert_eq!(column_names(&j), ["time", "partition", "offset", "value", "key", "headers"]);
    assert_eq!(column_kinds(&j), ["time", "number", "number_text", "text", "text", "text"]);
    assert_eq!(j["values"][3], json!(["alpha", "beta", "gamma"]));
    assert_eq!(j["values"][2], json!(["0", "1", "2"]));
    assert_eq!(j["values"][5][0], r#"[["type","order"]]"#);
    let line = &runs(&h)[0];
    assert_eq!((line["source_kind"].as_str(), line["outcome"].as_str()), (Some("kafka"), Some("ok")));
    assert!(line["clickhouse_code"].is_null() && line["sqlstate"].is_null() && line["mongo_code"].is_null());
    assert!(line.get("kafka_code").is_some_and(Value::is_null));
    assert_eq!(line["sql_sha256"].as_str().map(str::len), Some(64));
}

#[tokio::test]
async fn a147_a_panel_query_offsets_and_a_panel_query_lag_give_their_frames() {
    let (h, fake) = start_kafka("events147o", |_| {}).await;
    fake.push_list_offsets(offsets_answer(&[(0, 5), (1, 0)]));
    fake.push_list_offsets(offsets_answer(&[(0, 15), (1, 7)]));
    let etag = create(&h, "kfoffsets", "events147o", &[OFFSETS]).await;
    let r = run_panel(&h, "kfoffsets", &etag).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let j = r.json();
    assert_eq!(j["rows"], 1);
    assert_eq!(column_names(&j), ["partition", "start", "end", "count"]);
    assert_eq!(column_kinds(&j), ["number", "number_text", "number_text", "number_text"]);
    assert_eq!(j["values"], json!([[0], ["5"], ["15"], ["10"]]));
    // The query `lag`: the committed offset 7 on the partition 0, and no commit on the partition 1.
    fake.push_list_offsets(offsets_answer(&[(0, 10), (1, 4)]));
    fake.push_offset_fetch(Reply::ok(KafkaOffsetFetchAnswer {
        topics: vec![(
            "orders".to_owned(),
            vec![
                KafkaCommittedPartition { partition: 0, committed_offset: 7, error_code: 0 },
                KafkaCommittedPartition { partition: 1, committed_offset: -1, error_code: 0 },
            ],
        )],
        error_code: 0,
    }));
    let etag = create(&h, "kflag", "events147o", &[LAG]).await;
    let r = run_panel(&h, "kflag", &etag).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let j = r.json();
    assert_eq!(j["rows"], 2);
    assert_eq!(column_names(&j), ["group", "topic", "partition", "committed", "end", "lag"]);
    assert_eq!(column_kinds(&j), ["text", "text", "number", "number_text", "number_text", "number_text"]);
    assert_eq!(j["values"][3], json!(["7", null]));
    assert_eq!(j["values"][5], json!(["3", null]));
    let lines = runs(&h);
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().all(|l| l["source_kind"] == "kafka" && l["outcome"] == "ok"));
}

#[tokio::test]
async fn a147_a_dashboard_with_a_panel_on_each_of_the_four_kinds_is_saved_and_read_back() {
    let (h, _fake) = start_kafka("events147k", |c| {
        c.postgres_sources.push(super::pg_source::pg_block("metrics", "Metrics"));
        c.mongo_sources.push(super::mongo_source::mongo_block("docs147", "Docs"));
    })
    .await;
    let mut doc: Value = serde_json::from_str(NODES).unwrap();
    doc["uid"] = json!("fourkinds");
    doc["title"] = json!("Four kinds");
    let mongo = r#"{"collection":"orders","aggregate":[{"$match":{"ts":{"$gte":"$__timeFrom","$lte":"$__timeTo"}}}]}"#;
    let panels = [("metrics", "SELECT 1 AS n"), ("docs147", mongo), ("events147k", MESSAGES)];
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
    let got = get(h.addr, "/api/dashboards/fourkinds").await.json();
    let sources: Vec<&str> = got["document"]["sections"][0]["panels"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p["data"]["query"]["source"].as_str())
        .collect();
    for want in ["prod", "metrics", "docs147", "events147k"] {
        assert!(sources.contains(&want), "{want}: {sources:?}");
    }
}

#[tokio::test]
async fn a148_the_sources_list_has_the_kind_kafka_and_no_broker_user_topic_group_or_secret() {
    let (h, _fake) = start_kafka("events148", |_| {}).await;
    let r = get(h.addr, "/api/sources").await;
    assert_eq!(r.status, 200);
    let items = r.json()["items"].clone();
    assert_eq!(items.as_array().unwrap().len(), 2);
    assert_eq!(items[0], json!({"id": "events148", "label": "Events", "kind": "kafka", "state": "up"}));
    assert_eq!((items[1]["id"].as_str(), items[1]["kind"].as_str()), (Some("prod"), Some("clickhouse")));
    assert_eq!(items[0].as_object().unwrap().len(), 4);
    let text = r.text();
    for secret in [
        "kafka-host-marker",
        "kafka-user-marker",
        "kafka-password-marker",
        "hune-client-marker",
        "orders",
        "refunds",
        "billing",
        "9092",
    ] {
        assert!(!text.contains(secret), "{secret}");
    }
    assert_eq!(get(h.ops, "/readyz").await.json()["sources"]["events148"], "up");
}

/// The texts that every route refuses, with the code of 7.47 of the item. The name `account` is a variable.
fn refused_set() -> Vec<(&'static str, String, &'static str)> {
    let messages = |extra: &str| {
        format!(
            r#"{{"messages":{{"topic":"orders","from":"earliest","until":"end","limit":5,"value":"text"{extra}}}}}"#
        )
    };
    vec![
        ("an unknown query type", r#"{"describe":{"topic":"orders"}}"#.to_owned(), "not_permitted"),
        ("an unknown member", messages(r#","bogus":1"#), "not_permitted"),
        ("an unlisted topic", messages("").replace("\"orders\"", "\"secret\""), "bad_reference"),
        ("an unlisted group", r#"{"lag":{"groups":["audit"],"topics":["orders"]}}"#.to_owned(), "bad_reference"),
        ("a placeholder in topic", messages("").replace("\"orders\"", "\"${account}\""), "not_permitted"),
        (
            "a placeholder in a group of lag",
            r#"{"lag":{"groups":["${account}"],"topics":["orders"]}}"#.to_owned(),
            "not_permitted",
        ),
        (
            "a placeholder in a topic of lag",
            r#"{"lag":{"groups":["billing"],"topics":["${account}"]}}"#.to_owned(),
            "not_permitted",
        ),
        (
            "a placeholder in a header name",
            messages(r#","filter":{"header":{"name":"${account}","eq":"x"}}"#),
            "not_permitted",
        ),
        (
            "a placeholder in a pointer",
            messages(r#","filter":{"field":{"path":"/${account}","eq":"x"}}"#)
                .replace("\"value\":\"text\"", "\"value\":\"json\""),
            "not_permitted",
        ),
        ("a macro in a text place", messages(r#","filter":{"key":{"eq":"$__from"}}"#), "bad_format"),
    ]
}

#[tokio::test]
async fn a149_save_create_and_preview_refuse_the_queries_that_break_7_39_to_7_44() {
    let (h, _fake) = start_kafka("events149", |_| {}).await;
    let e0 = etag_of(&get(h.addr, "/api/dashboards/nodes").await);
    for (name, text, code) in refused_set() {
        // The save: 422 with the pointer of the line.
        let doc = doc_with_account("nodes", "events149", &text);
        let r = put(&h, "nodes", &e0, &doc, &key()).await;
        assert_eq!((r.status, r.code().as_str()), (422, "invalid_document"), "{name}: {}", r.text());
        let list = pointers(&r);
        assert!(
            list.iter().any(|(p, c)| p == "/sections/0/panels/0/data/query/sql/0" && c == code),
            "{name}: {list:?}"
        );
        // The create, with `validate_only`.
        let doc = doc_with_account("created", "events149", &text);
        let r = call(h.addr, "POST", "/api/dashboards?validate_only=true", &[JSON], &post_body("transit", &doc)).await;
        assert_eq!((r.status, r.code().as_str()), (422, "invalid_document"), "{name}: {}", r.text());
        // The preview: the pointer is in the body.
        let mut panel = draft_panel(&text);
        panel["data"]["query"]["source"] = json!("events149");
        panel["data"]["query"]["format"] = json!("table");
        let variables = doc_with_account("p", "events149", "x");
        let variables: Value = serde_json::from_str(&variables).unwrap();
        let body = preview_body(json!({"panel": panel, "dashboard_variables": variables["variables"]}));
        let r = post_preview(&h, "events149", &body).await;
        assert_eq!((r.status, r.code().as_str()), (422, "invalid_document"), "{name}: {}", r.text());
        assert_eq!(r.json()["error"]["errors"][0]["pointer"], "/panel/data/query/sql/0", "{name}");
    }
    // A text that follows the grammar is saved.
    let ok = doc_with_account("nodes", "events149", MESSAGES);
    let r = put(&h, "nodes", &e0, &ok, &key()).await;
    assert_eq!(r.status, 200, "{}", r.text());
}

#[tokio::test]
async fn a149_a_query_lag_on_a_source_with_no_key_groups_is_refused_at_save_and_at_run() {
    let stored = doc_on("nogroups", "events149n", "table", &[LAG]);
    let (h, _fake) = start_kafka_with(
        "events149n",
        |root| std::fs::write(root.join("transit/nogroups.json"), &stored).unwrap(),
        |c| c.kafka_sources[0].groups = None,
    )
    .await;
    let e0 = etag_of(&get(h.addr, "/api/dashboards/nodes").await);
    let r = put(&h, "nodes", &e0, &doc_on("nodes", "events149n", "table", &[LAG]), &key()).await;
    assert_eq!((r.status, r.code().as_str()), (422, "invalid_document"), "{}", r.text());
    assert_eq!(pointers(&r)[0], ("/sections/0/panels/0/data/query/sql/0".to_owned(), "bad_reference".to_owned()));
    // The stored text is refused at run time with `sql_invalid`, and no request reaches the broker.
    let e1 = etag_of(&get(h.addr, "/api/dashboards/nogroups").await);
    let r = run_panel(&h, "nogroups", &e1).await;
    assert_eq!((r.status, r.code().as_str()), (422, "sql_invalid"), "{}", r.text());
    assert!(runs(&h).is_empty());
}

#[tokio::test]
async fn a149_a_restore_refuses_a_version_that_breaks_7_39_to_7_44() {
    let bad = doc_on("restored", "events149r", "table", &[r#"{"describe":{"topic":"orders"}}"#]);
    let (h, _fake) = start_kafka_with(
        "events149r",
        |root| std::fs::write(root.join("transit/restored.json"), &bad).unwrap(),
        |_| {},
    )
    .await;
    // Version 1 is the file. A good save makes version 2.
    let e0 = etag_of(&get(h.addr, "/api/dashboards/restored").await);
    let good = doc_on("restored", "events149r", "table", &[MESSAGES]);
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
    assert_eq!(pointers(&r)[0].0, "/sections/0/panels/0/data/query/sql/0");
}

#[tokio::test]
async fn a_stored_text_with_an_unlisted_topic_gives_sql_invalid_at_run_time_and_reaches_no_broker() {
    let stored = doc_on("stored", "events149s", "table", &[r#"{"offsets":{"topic":"secret"}}"#]);
    let (h, fake) = start_kafka_with(
        "events149s",
        |root| std::fs::write(root.join("transit/stored.json"), &stored).unwrap(),
        |_| {},
    )
    .await;
    let before = fake.seen().len();
    let etag = etag_of(&get(h.addr, "/api/dashboards/stored").await);
    let r = run_panel(&h, "stored", &etag).await;
    assert_eq!((r.status, r.code().as_str()), (422, "sql_invalid"), "{}", r.text());
    assert!(r.json()["error"]["message"].as_str().unwrap().contains("/offsets/topic"), "{}", r.text());
    assert_eq!(fake.seen().len(), before);
    assert!(runs(&h).is_empty());
}

#[tokio::test]
async fn the_save_warnings_of_7_47_come_in_the_answer() {
    let (h, _fake) = start_kafka("events149w", |_| {}).await;
    // The warning 1: a `${name}` that is no variable of the document.
    let text = MESSAGES.replace("\"limit\":10", "\"limit\":10,\"filter\":{\"key\":{\"eq\":\"${nope}\"}}");
    let doc = doc_on("warned", "events149w", "table", &[text.as_str()]);
    let r = call(h.addr, "POST", "/api/dashboards", &[JSON, ("Idempotency-Key", &key())], &post_body("transit", &doc))
        .await;
    assert_eq!(r.status, 201, "{}", r.text());
    let warnings = r.json()["warnings"].as_array().unwrap().clone();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0]["pointer"], "/sections/0/panels/0/data/query/sql/0");
}

#[tokio::test]
async fn a_variable_value_that_breaks_a_format_gives_variable_value_refused_before_the_broker() {
    let (h, fake) = start_kafka("events147v", |_| {}).await;
    let text = r#"{"messages":{"topic":"orders","partitions":[0],"from":"earliest","until":"end","limit":10,"value":"json","filter":{"field":{"path":"/n","eq":"${account:number}"}}}}"#;
    let doc = doc_with_account("kfvar", "events147v", text);
    let r = call(h.addr, "POST", "/api/dashboards", &[JSON, ("Idempotency-Key", &key())], &post_body("transit", &doc))
        .await;
    assert_eq!(r.status, 201, "{}", r.text());
    let etag = etag_of(&r);
    let body = panel_body(&etag, json!({"variables": {"account": {"all": false, "values": ["12abc"]}}}));
    let before = fake.seen().len();
    let r = call(h.addr, "POST", "/api/dashboards/kfvar/panels/1/query", &[JSON], &body).await;
    assert_eq!((r.status, r.code().as_str()), (422, "variable_value_refused"), "{}", r.text());
    assert_eq!(r.json()["error"]["variable"], "account");
    assert_eq!(fake.seen().len(), before, "no request reached the broker");
}

#[tokio::test]
async fn the_preview_of_a_panel_and_of_a_variable_on_a_kafka_source_runs_the_expansion() {
    let (h, fake) = start_kafka("events147p", |_| {}).await;
    script_messages(&fake, &["alpha", "beta"]);
    let mut panel = draft_panel(MESSAGES);
    panel["data"]["query"]["source"] = json!("events147p");
    panel["data"]["query"]["format"] = json!("table");
    let r = post_preview(&h, "events147p", &preview_body(json!({"panel": panel}))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["rows"], 2);
    assert!(r.json().get("sql").is_none(), "server.query_inspect is false");
    // The options of a draft variable: the first column is the value.
    script_messages(&fake, &["node-a", "node-b"]);
    let text = r#"{"messages":{"topic":"orders","partitions":[0],"from":"earliest","until":"end","limit":10,"value":"text","columns":["value"]}}"#;
    let variable = json!({
        "kind": "query", "name": "node", "label": null, "hide": "none", "source": "events147p",
        "sql": [text],
        "multi": false, "include_all": false, "all_value": null, "refresh": "load", "sort": "alpha_asc",
        "regex": null, "default": ["node-a"]
    });
    let body = json!({
        "uid": "nodes", "from_ms": 1_794_211_200_000_i64, "to_ms": 1_794_232_800_000_i64,
        "dashboard_variables": [variable], "variables": {"node": {"all": false, "values": ["node-a"]}},
        "variable": "node"
    });
    let r = post_preview(&h, "events147p", &serde_json::to_vec(&body).unwrap()).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let answer = r.json();
    let values: Vec<&str> =
        answer["options"].as_array().unwrap().iter().map(|o| o["value"].as_str().unwrap()).collect();
    assert_eq!(values, ["node-a", "node-b"]);
}

#[tokio::test]
async fn the_options_route_of_a_saved_variable_on_a_kafka_source_works() {
    let (h, fake) = start_kafka("events147o2", |_| {}).await;
    let text = r#"{"messages":{"topic":"orders","partitions":[0],"from":"earliest","until":"end","limit":10,"value":"text","columns":["value"]}}"#;
    let mut doc: Value = serde_json::from_str(&doc_on("kfopts", "events147o2", "table", &[MESSAGES])).unwrap();
    doc["variables"] = json!([{
        "kind": "query", "name": "node", "label": null, "hide": "none", "source": "events147o2",
        "sql": [text],
        "multi": false, "include_all": false, "all_value": null, "refresh": "load", "sort": "alpha_asc",
        "regex": null, "default": ["node-a"]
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
    script_messages(&fake, &["node-a", "node-b"]);
    let body = json!({
        "etag": etag, "from_ms": 1_794_211_200_000_i64, "to_ms": 1_794_232_800_000_i64,
        "variables": {"node": {"all": false, "values": ["node-a"]}}
    });
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards/kfopts/variables/node/options",
        &[JSON],
        &serde_json::to_vec(&body).unwrap(),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["options"].as_array().unwrap().len(), 2);
    let line = &runs(&h)[0];
    assert_eq!((line["kind"].as_str(), line["source_kind"].as_str()), (Some("options"), Some("kafka")));
}

#[tokio::test]
async fn an_annotation_query_on_a_kafka_source_gives_the_marks() {
    // The annotation reads the JSON value of each record: the roles `title` and `text` are fields, the time is
    // the time of the record.
    let text = r#"{"messages":{"topic":"orders","partitions":[0],"from":"earliest","until":"end","limit":10,"value":"json","columns":["time"],"fields":[{"name":"title","path":"/title","type":"text"},{"name":"text","path":"/text","type":"text"}]}}"#;
    let mut doc: Value = serde_json::from_str(&doc_on("kfnotes", "events147a", "table", &[MESSAGES])).unwrap();
    doc["annotations"] = json!([{"name": "Deploys", "source": "events147a", "color": "red", "sql": [text]}]);
    let stored = serde_json::to_string_pretty(&doc).unwrap();
    let (h, fake) = start_kafka_with(
        "events147a",
        |root| std::fs::write(root.join("transit/kfnotes.json"), &stored).unwrap(),
        |_| {},
    )
    .await;
    script_messages(&fake, &[r#"{"title":"Deploy","text":"v1.2"}"#, r#"{"title":"Rollback","text":"v1.1"}"#]);
    let etag = etag_of(&get(h.addr, "/api/dashboards/kfnotes").await);
    let body = json!({"etag": etag, "from_ms": 1_794_211_200_000_i64, "to_ms": 1_794_232_800_000_i64, "variables": {}});
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards/kfnotes/annotations/0/query",
        &[JSON],
        &serde_json::to_vec(&body).unwrap(),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let j = r.json();
    assert_eq!(j["rows"], 2);
    assert_eq!(j["annotations"][0], json!([1_794_211_200_000_i64, null, "Deploy", "v1.2", []]));
    assert_eq!(j["annotations"][1], json!([1_794_211_201_000_i64, null, "Rollback", "v1.1", []]));
    let line = &runs(&h)[0];
    assert_eq!(
        (line["kind"].as_str(), line["annotation"].as_u64(), line["source_kind"].as_str()),
        (Some("annotation"), Some(0), Some("kafka"))
    );
}

#[tokio::test]
async fn the_inspect_text_is_the_compact_json_of_the_expanded_tree_and_its_hash_is_in_the_log() {
    let (h, fake) = start_kafka("events147i", |c| c.server.query_inspect = true).await;
    script_messages(&fake, &["alpha"]);
    let text = MESSAGES.replace("\"limit\":10", "\"limit\":10,\"filter\":{\"key\":{\"eq\":\"k0\"}}");
    let etag = create(&h, "kfinspect", "events147i", &[text.as_str()]).await;
    let r = run_panel(&h, "kfinspect", &etag).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let shown = r.json()["sql"].as_str().expect("the member sql").to_owned();
    assert!(shown.starts_with(r#"{"messages":{"#), "{shown}");
    assert!(shown.contains(r#""topic":"orders""#), "{shown}");
    assert!(!shown.contains(char::is_whitespace), "{shown}");
    // The hash is the SHA-256 of this text. The text itself is in no log line.
    let want: String = Sha256::digest(shown.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(runs(&h)[0]["sql_sha256"], want);
    assert!(!h.logger.memory_lines().join("\n").contains("\"messages\""));
}

#[tokio::test]
async fn a_query_error_has_the_member_kafka_code_and_a_decode_fault_has_it_null() {
    let (h, fake) = start_kafka("events147e", |_| {}).await;
    let etag = create(&h, "kferr", "events147e", &[OFFSETS]).await;
    // The broker refuses with the code 3 `UNKNOWN_TOPIC_OR_PARTITION`.
    fake.push_metadata(Reply::err(KafkaError::broker(3)));
    let r = run_panel(&h, "kferr", &etag).await;
    assert_eq!((r.status, r.code().as_str()), (422, "query_error"), "{}", r.text());
    let err = r.json()["error"].clone();
    assert_eq!((err["kafka_code"].as_i64(), err["source"].as_str()), (Some(3), Some("events147e")));
    assert!(err.get("clickhouse_code").is_none() && err.get("sqlstate").is_none() && err.get("mongo_code").is_none());
    assert!(err["query_id"].is_string());
    // A value that is not UTF-8 in the mode `text`: a fault of Hune, and `kafka_code` is null.
    let messages = create(&h, "kfdecode", "events147e", &[MESSAGES]).await;
    let mut bad = record(0, "x");
    bad.value = Some(vec![0xFF, 0xFE]);
    fake.push_list_offsets(offsets_answer(&[(0, 0), (1, 0)]));
    fake.push_list_offsets(offsets_answer(&[(0, 1), (1, 0)]));
    fake.push_fetch(Reply::ok(KafkaFetchAnswer {
        partitions: vec![KafkaFetchedPartition::with_records("orders", 0, vec![bad], Some(1))],
        answer_bytes: 10,
    }));
    let r = run_panel(&h, "kfdecode", &messages).await;
    assert_eq!((r.status, r.code().as_str()), (422, "query_error"), "{}", r.text());
    assert!(r.json()["error"]["kafka_code"].is_null());
    let lines = runs(&h);
    assert_eq!(lines.len(), 2);
    assert_eq!((lines[0]["kafka_code"].as_i64(), lines[0]["outcome"].as_str()), (Some(3), Some("sql_error")));
    assert!(lines[1]["kafka_code"].is_null() && lines[1]["outcome"] == "sql_error");
    assert!(
        lines.iter().all(|l| l["clickhouse_code"].is_null() && l["sqlstate"].is_null() && l["mongo_code"].is_null())
    );
}

async fn start_authzen(rules: impl Fn(&Q) -> Ans + Send + Sync + 'static, id: &str) -> (Pdp, Harness, FakeKafka) {
    let pdp = Pdp::start(rules).await;
    let url = pdp.url();
    let block = kafka_block(id, "Events");
    let fake = healthy();
    test_connectors::put_kafka(id, connector(&fake));
    let h = Harness::start_with(
        probing(),
        |root| {
            fill(root);
            std::fs::write(root.join("transit/kfdash.json"), doc_on("kfdash", id, "table", &[MESSAGES])).unwrap();
        },
        |c| {
            authzen(c, &url, Duration::ZERO);
            c.kafka_sources.push(block);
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
async fn a150_the_ceilings_lower_the_limits_of_a_kafka_query() {
    let (_pdp, h, fake) = start_authzen(
        |q| {
            if q.action == "dashboard.read" && q.short().ends_with("dashboard:kfdash") {
                Ans::Yes(vec![("max_rows", json!(2)), ("max_duration", json!(1))])
            } else {
                Ans::yes()
            }
        },
        "events150",
    )
    .await;
    let e = etag_of(&authed(&h, "GET", "/api/dashboards/kfdash", b"").await);
    let body = panel_body(&e, json!({"variables": {}}));
    // The result has 5 rows and the ceiling is 2: 403 ceiling_exceeded, and nothing is cut.
    script_messages(&fake, &["a", "b", "c", "d", "e"]);
    let r = authed(&h, "POST", "/api/dashboards/kfdash/panels/1/query", &body).await;
    assert_eq!((r.status, r.code().as_str()), (403, "ceiling_exceeded"), "{}", r.text());
    let err = &r.json()["error"];
    assert_eq!(
        (err["action"].as_str(), err["ceiling"].as_str(), err["limit"].as_u64()),
        (Some("dashboard.read"), Some("max_rows"), Some(2))
    );
    let run = runs(&h).into_iter().next().unwrap();
    assert_eq!(
        (run["source_kind"].as_str(), run["outcome"].as_str(), run["ceiling"].as_bool()),
        (Some("kafka"), Some("ceiling"), Some(true))
    );
    assert_eq!(run["max_result_rows"], 2);
    // The time ceiling of 1 s stops a slow query: 403 ceiling_exceeded with `max_duration`.
    fake.push_metadata(Reply::ok(KafkaMetadataAnswer::default()).after(Duration::from_secs(10)));
    let started = std::time::Instant::now();
    let r = authed(&h, "POST", "/api/dashboards/kfdash/panels/1/query", &body).await;
    assert_eq!((r.status, r.code().as_str()), (403, "ceiling_exceeded"), "{}", r.text());
    assert_eq!(r.json()["error"]["ceiling"], "max_duration");
    assert!(started.elapsed() < Duration::from_secs(8));
}

#[tokio::test]
async fn a151_the_log_holds_no_query_text_no_record_and_the_action_document_holds_the_kafka_source() {
    let (_pdp, h, fake) = start_authzen(|_| Ans::yes(), "events151").await;
    let e = etag_of(&authed(&h, "GET", "/api/dashboards/kfdash", b"").await);
    let body = panel_body(&e, json!({"variables": {}}));
    script_messages(&fake, &["value-marker-7731"]);
    let r = authed(&h, "POST", "/api/dashboards/kfdash/panels/1/query", &body).await;
    assert_eq!(r.status, 200, "{}", r.text());
    fake.push_metadata(Reply::err(KafkaError::broker(3)));
    let r = authed(&h, "POST", "/api/dashboards/kfdash/panels/1/query", &body).await;
    assert_eq!((r.status, r.code().as_str()), (422, "query_error"), "{}", r.text());
    let lines = runs(&h);
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().all(|v| v["source_kind"] == "kafka"
        && v["clickhouse_code"].is_null()
        && v["sqlstate"].is_null()
        && v["mongo_code"].is_null()));
    assert!(lines[0]["kafka_code"].is_null() && lines[0]["outcome"] == "ok");
    assert_eq!((lines[1]["kafka_code"].as_i64(), lines[1]["outcome"].as_str()), (Some(3), Some("sql_error")));
    let all = h.logger.memory_lines().join("\n");
    for needle in [
        "value-marker-7731",
        "\"messages\"",
        "\"earliest\"",
        "orders",
        "refunds",
        "billing",
        "kafka-host-marker",
        "kafka-user-marker",
        "kafka-password-marker",
        "hune-client-marker",
    ] {
        assert!(!all.contains(needle), "{needle}");
    }
    let doc = get(h.addr, "/.well-known/procurauth/actions").await;
    assert_eq!(doc.status, 200);
    let doc = doc.json();
    let paths: Vec<&str> = doc["resources"].as_array().unwrap().iter().map(|r| r["path"].as_str().unwrap()).collect();
    assert!(paths.contains(&"source:events151") && paths.contains(&"source:prod"), "{paths:?}");
    assert!(!doc.to_string().contains("kafka"));
    // The log of the sources: the kind is in the line `source.up`.
    let up = log(&h).into_iter().find(|v| v["event"] == "source.up" && v["source"] == "events151");
    assert_eq!(up.unwrap()["source_kind"], "kafka");
}

#[tokio::test]
async fn a_kafka_source_with_no_fake_client_has_the_real_client_and_stays_unknown_until_a_probe() {
    // No connector is registered for this id and the probe loop is off: the source has the real client, which
    // opens no connection at the start.
    let h = Harness::start_with(test_timing(), fill, |c| c.kafka_sources.push(kafka_block("kfreal", "Real"))).await;
    let listed = get(h.addr, "/api/sources").await.json();
    let item = listed["items"].as_array().unwrap().iter().find(|i| i["id"] == "kfreal").unwrap().clone();
    assert_eq!((item["kind"].as_str(), item["state"].as_str()), (Some("kafka"), Some("unknown")));
}

/// Scripts the two ListOffsets answers of one query `messages` on `orders` with one record (the start 0, the end 1).
pub(super) fn offsets_answer_for_spans(fake: &FakeKafka) {
    fake.push_list_offsets(offsets_answer(&[(0, 0), (1, 0)]));
    fake.push_list_offsets(offsets_answer(&[(0, 1), (1, 0)]));
}

/// Scripts the Fetch answer with one record of the value `value` on the partition 0 of `orders`.
pub(super) fn push_fetch_for_spans(fake: &FakeKafka, value: Vec<u8>) {
    let mut one = record(0, "");
    one.value = Some(value);
    fake.push_fetch(Reply::ok(KafkaFetchAnswer {
        partitions: vec![KafkaFetchedPartition::with_records("orders", 0, vec![one], Some(1))],
        answer_bytes: 10,
    }));
}
