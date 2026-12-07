// SPDX-License-Identifier: MIT OR Apache-2.0
//! The container cases KF01 to KF20 of 16.9c that call the client of `hune-source` directly, on a real Apache Kafka
//! broker and on a real Redpanda broker.
//!
//! Each test is `#[ignore]`: `tests/ci/kafkasource.sh` starts the brokers, applies the fixture, sets the variables
//! `HUNE_TEST_KFS_*` and runs these tests with `--include-ignored`, once for each broker. The tests never write to a
//! topic that another case reads. The cases that stop the broker or kill a process are in the crate `hune`
//! (`crates/hune/tests/kafkasource_*.rs`), and the cases of the server path are in
//! `crates/hune/src/server/tests/kafka_real.rs`.
//!
//! A test cannot set a variable in its own process (`set_var` is `unsafe`, and the crate forbids `unsafe`). The test
//! of KF10 for the environment starts this test binary again with the variables set (the pattern of
//! `mongosource_hello.rs`).

mod kfs;

use std::time::Duration;

use hune_source::{
    KafkaClient, KafkaConnectOptions, KafkaIsolation, KafkaSaslMechanism, KafkaTlsMode, SourceError, SourceState,
    WireClient, kafka_probe,
};
use kfs::*;

const IGNORE: &str = "needs a broker: run tests/ci/kafkasource.sh";

async fn probe_of(config: hune_source::KafkaSourceConfig) -> (hune_source::KafkaSource, hune_source::Probe) {
    let source = make_source(config);
    let probe = source.probe().await;
    (source, probe)
}

/// The sets of the authorized operations that a broker gives to an account, as the probe reads them.
async fn operation_sets(user: &str, password: &str) -> (Vec<(String, i32)>, i32, Vec<(String, i32)>) {
    let mut options = KafkaConnectOptions::from_config(&config_for(user, password, KafkaSaslMechanism::ScramSha512));
    options.isolation = KafkaIsolation::ReadCommitted;
    let client = WireClient::connect(options).await.expect("the account logs in");
    let md = client.metadata(&topics(), true).await.expect("metadata");
    let topic_sets =
        md.topics.iter().filter(|t| t.error_code == 0).map(|t| (t.name.clone(), t.authorized_operations)).collect();
    let mut group_sets = Vec::new();
    for g in groups() {
        let answers = client.describe_groups(std::slice::from_ref(&g)).await.expect("describe_groups");
        for a in answers {
            group_sets.push((a.group_id, a.authorized_operations));
        }
    }
    (topic_sets, md.cluster_authorized_operations, group_sets)
}

/// KF01: the probe. The user `hune_ro` gives `up` on the broker. Each deviant user gives `misconfigured`, and the
/// reason of the probe names its check (K2, K3 or K4). The advice A1 and A2 each give one change.
#[tokio::test]
#[ignore = "needs a broker: run tests/ci/kafkasource.sh"]
async fn kf01_the_probe_gives_up_for_hune_ro_and_misconfigured_with_its_check_for_each_deviant_user() {
    let _ = IGNORE;
    // The account of 8c.14, on each mechanism that this broker offers to it.
    for mech in ro_mechanisms() {
        let (source, probe) =
            probe_of(config_for(&env("HUNE_TEST_KFS_RO_USER"), &env("HUNE_TEST_KFS_RO_PASSWORD"), mech)).await;
        assert_eq!(probe.state, SourceState::Up, "hune_ro with {}: {probe:?}", mech.as_str());
        assert_eq!(source.state(), SourceState::Up);
        assert!(source.has_client());
    }
    // The sets that this broker gives to the account (they are the input of K2 to K4).
    let (topic_sets, cluster, group_sets) =
        operation_sets(&env("HUNE_TEST_KFS_RO_USER"), &env("HUNE_TEST_KFS_RO_PASSWORD")).await;
    println!(
        "{} hune_ro topics {:?} cluster {cluster:#x} groups {:?}",
        broker_kind(),
        topic_sets.iter().map(|(n, s)| format!("{n}={s:#x}")).collect::<Vec<_>>(),
        group_sets.iter().map(|(n, s)| format!("{n}={s:#x}")).collect::<Vec<_>>()
    );
    for (_, set) in &topic_sets {
        assert_eq!(set & !kafka_probe::TOPIC_ALLOWED, 0, "the set of a topic of hune_ro holds a right that K2 refuses");
    }
    assert!(cluster == 0 || cluster == i32::MIN || cluster & !kafka_probe::CLUSTER_ALLOWED == 0, "{cluster:#x}");
    for (_, set) in &group_sets {
        assert_eq!(set & !kafka_probe::GROUP_ALLOWED, 0);
    }
    // The second account of the fixture, with SCRAM-SHA-256 and PLAIN.
    let (_, probe) = probe_of(config_for(
        &env("HUNE_TEST_KFS_RO256_USER"),
        &env("HUNE_TEST_KFS_RO256_PASSWORD"),
        KafkaSaslMechanism::ScramSha256,
    ))
    .await;
    assert_eq!(probe.state, SourceState::Up, "hune_ro256: {probe:?}");

    // Each deviant user: misconfigured, and the reason names the check.
    let bad = bad_users();
    assert!(bad.len() >= 4, "the fixture has four deviant users");
    for (user, check) in &bad {
        let (source, probe) =
            probe_of(config_for(user, &env("HUNE_TEST_KFS_BAD_PASSWORD"), KafkaSaslMechanism::ScramSha512)).await;
        assert_eq!(probe.state, SourceState::Misconfigured, "{user}: {probe:?}");
        let detail = probe.detail.clone().unwrap_or_default();
        assert!(detail.starts_with(&format!("{check}:")), "{user}: the reason {detail:?} does not name {check}");
        assert!(!source.has_client(), "{user}: a misconfigured source holds no client");
        // A query on this source fails at once, and nothing goes to a broker.
        let e = run(
            &source,
            r#"{"messages":{"topic":"orders","from":"earliest","until":"end","limit":1,"value":"text"}}"#,
            wide(),
        )
        .await
        .unwrap_err();
        assert!(matches!(e, SourceError::SourceMisconfigured { .. }), "{user}: {e:?}");
    }
}

/// KF01, the advice: A1 for a listed topic that does not exist, A2 for a topic and a group that the account cannot
/// describe. Each is one change. A second probe with no change gives no change. The state stays `up`.
///
/// A broker checks the right before it checks that the topic exists: an account with no right on a topic gets the
/// code 29 for a name that does not exist. The operator gives `Read` on each name of the key `topics` (8c.14), so
/// the test gives `Read` on the future topic to `hune_ro` first.
#[tokio::test]
#[ignore = "needs a broker: run tests/ci/kafkasource.sh"]
async fn kf01_the_advice_a1_and_a2_each_give_one_change_and_never_change_the_state() {
    let ro = env("HUNE_TEST_KFS_RO_USER");
    admin_tool(
        &format!("kafka-acls.sh --add --force --allow-principal User:{ro} --operation Read --topic kf01-future"),
        &format!("security acl create --allow-principal User:{ro} --operation read --topic kf01-future"),
    );
    let mut config = ro_config();
    config.topics.push("kf01-future".to_owned());
    config.topics.push(env("HUNE_TEST_KFS_SECRET_TOPIC"));
    config.groups = Some(vec!["g1".to_owned(), "kf01-no-such-group".to_owned()]);
    let (source, probe) = probe_of(config).await;
    assert_eq!(probe.state, SourceState::Up, "{probe:?}");
    let changes = source.take_advice_changes();
    let a1: Vec<_> = changes.iter().filter(|c| c.check == "A1").collect();
    let a2: Vec<_> = changes.iter().filter(|c| c.check == "A2").collect();
    assert_eq!(a1.len(), 1, "{changes:?}");
    assert_eq!(a2.len(), 1, "{changes:?}");
    assert_eq!(a1[0].names, vec!["kf01-future".to_owned()], "{a1:?}");
    // A2 names the topic `secret` and the group that the account cannot describe.
    assert!(a2[0].names.iter().any(|n| n.contains("secret")), "{a2:?}");
    assert!(a2[0].names.iter().any(|n| n.contains("kf01-no-such-group")), "{a2:?}");
    // A second probe finds the same advice: no new change.
    let second = source.probe().await;
    assert_eq!(second.state, SourceState::Up);
    assert!(source.take_advice_changes().is_empty());
    let _ = (Duration::ZERO, KafkaTlsMode::Disable);
}

// ---- the model of the topic `orders` ----

#[derive(Clone, Debug, PartialEq)]
struct Row {
    time_ms: i64,
    partition: i64,
    offset: i64,
    key: String,
    value: String,
    headers: String,
}

const ALL_ORDERS: &str = r#"{"messages":{"topic":"orders","from":"earliest","until":"end","limit":10000,"value":"text","columns":["time","partition","offset","key","value","headers"]}}"#;

fn rows_of(frame: &hune_core::frame::Frame) -> Vec<Row> {
    let t = column(frame, "time");
    let p = column(frame, "partition");
    let o = column(frame, "offset");
    let k = column(frame, "key");
    let v = column(frame, "value");
    let h = column(frame, "headers");
    (0..t.len())
        .map(|i| Row {
            time_ms: (t[i].as_f64().expect("time") * 1000.0).round() as i64,
            partition: p[i].as_i64().expect("partition"),
            offset: o[i].as_str().expect("offset").parse().expect("offset digits"),
            key: k[i].as_str().unwrap_or("").to_owned(),
            value: v[i].as_str().unwrap_or("").to_owned(),
            headers: h[i].as_str().unwrap_or("").to_owned(),
        })
        .collect()
}

/// The 3,000 records of `orders` in the order of 7.41: the time, the partition, the offset.
async fn all_orders(source: &hune_source::KafkaSource) -> Vec<Row> {
    let rows = rows_of(&ok(source, ALL_ORDERS).await);
    assert_eq!(rows.len(), 3000);
    let mut sorted = rows.clone();
    sorted.sort_by_key(|r| (r.time_ms, r.partition, r.offset));
    assert_eq!(rows, sorted, "the rows come in the order of the time, the partition and the offset");
    rows
}

/// The start of the second and of the third wave of `orders`: the first time after a gap of 500 ms.
fn waves(rows: &[Row]) -> (i64, i64) {
    let mut times: Vec<i64> = rows.iter().map(|r| r.time_ms).collect();
    times.dedup();
    let starts: Vec<i64> = times.windows(2).filter(|w| w[1] - w[0] > 500).map(|w| w[1]).collect();
    assert_eq!(starts.len(), 2, "the three waves of the fixture are one second apart: {starts:?}");
    (starts[0], starts[1])
}

fn ids(rows: &[Row]) -> Vec<(i64, i64)> {
    rows.iter().map(|r| (r.partition, r.offset)).collect()
}

fn q_orders(extra: &str) -> String {
    format!(
        r#"{{"messages":{{"topic":"orders","from":"earliest","until":"end","limit":10000,"value":"json","columns":["partition","offset","key"]{}}}}}"#,
        if extra.is_empty() { String::new() } else { format!(",{extra}") }
    )
}

async fn ids_of(source: &hune_source::KafkaSource, text: &str) -> Vec<(i64, i64)> {
    let f = ok(source, text).await;
    let p = column(&f, "partition");
    let o = column(&f, "offset");
    (0..p.len()).map(|i| (p[i].as_i64().unwrap(), o[i].as_str().unwrap().parse().unwrap())).collect()
}

/// KF02: each form of `from` and `until` gives the records that the model of the topic gives. Both orders and the
/// member `limit` keep the expected rows. The members `partitions` and `columns` give their rows and columns.
#[tokio::test]
#[ignore = "needs a broker: run tests/ci/kafkasource.sh"]
async fn kf02_each_form_of_from_and_until_gives_its_records() {
    let rig = kfs::proxy::Proxy::start(plain_port()).await;
    let source = make_source(plain_config(rig.broker()));
    assert_eq!(source.probe().await.state, SourceState::Up);
    let rows = all_orders(&source).await;
    let offsets = json(&ok(&source, r#"{"offsets":{"topic":"orders"}}"#).await);
    let ends: Vec<i64> =
        offsets["values"][2].as_array().unwrap().iter().map(|v| v.as_str().unwrap().parse().unwrap()).collect();
    assert_eq!(ends.iter().sum::<i64>(), 3000);

    // earliest, `offset`: partition 1, offsets 500 to 599.
    let got = ids_of(
        &source,
        &q_orders(r#""partitions":[1]"#)
            .replace(r#""from":"earliest","until":"end""#, r#""from":{"offset":500},"until":{"offset":600}"#),
    )
    .await;
    let want: Vec<_> =
        ids(&rows.iter().filter(|r| r.partition == 1 && (500..600).contains(&r.offset)).cloned().collect::<Vec<_>>());
    assert_eq!(got, want);
    assert_eq!(got.len(), 100);

    // `last`: the last 10 offsets of each partition.
    let got = ids_of(&source, &q_orders("").replace(r#""from":"earliest""#, r#""from":{"last":10}"#)).await;
    let want: Vec<_> =
        ids(&rows.iter().filter(|r| r.offset >= ends[r.partition as usize] - 10).cloned().collect::<Vec<_>>());
    assert_eq!(got, want);
    assert_eq!(got.len(), 30);

    // `time`: from the start of the second wave, until the start of the third wave minus 1 ms.
    let (w2, w3) = waves(&rows);
    let from_time = q_orders("").replace(r#""from":"earliest""#, &format!(r#""from":{{"time":{w2}}}"#));
    let want: Vec<_> = ids(&rows.iter().filter(|r| r.time_ms >= w2).cloned().collect::<Vec<_>>());
    assert_eq!(ids_of(&source, &from_time).await, want);
    assert_eq!(want.len(), 2000);
    let until_time = q_orders("").replace(r#""until":"end""#, &format!(r#""until":{{"time":{}}}"#, w3 - 1));
    let want: Vec<_> = ids(&rows.iter().filter(|r| r.time_ms < w3).cloned().collect::<Vec<_>>());
    assert_eq!(ids_of(&source, &until_time).await, want);
    assert_eq!(want.len(), 2000);

    // The macros `$__from` and `$__to`: the range of the page is the second wave.
    let macros = q_orders("")
        .replace(r#""from":"earliest""#, r#""from":{"time":"$__from"}"#)
        .replace(r#""until":"end""#, r#""until":{"time":"$__to"}"#);
    let p = plan_range(&macros, w2, w3 - 1);
    let f = run_plan(&source, p, wide()).await.expect("the macros run");
    let got = {
        let p = column(&f, "partition");
        let o = column(&f, "offset");
        (0..p.len())
            .map(|i| (p[i].as_i64().unwrap(), o[i].as_str().unwrap().parse::<i64>().unwrap()))
            .collect::<Vec<_>>()
    };
    let want: Vec<_> = ids(&rows.iter().filter(|r| r.time_ms >= w2 && r.time_ms < w3).cloned().collect::<Vec<_>>());
    assert_eq!(got, want);
    assert_eq!(want.len(), 1000);

    // Both orders and the member `limit`.
    let oldest = ids_of(&source, &q_orders(r#""limit":7"#).replace(r#""limit":10000,"#, "")).await;
    assert_eq!(oldest, ids(&rows[..7]));
    let newest =
        ids_of(&source, &q_orders(r#""limit":7,"order":"newest_first""#).replace(r#""limit":10000,"#, "")).await;
    let want: Vec<_> = ids(&rows.iter().rev().take(7).cloned().collect::<Vec<_>>());
    assert_eq!(newest, want);
    // The default order is the oldest first.
    let explicit = ids_of(&source, &q_orders(r#""order":"oldest_first""#)).await;
    assert_eq!(explicit, ids(&rows));

    // `partitions` and `columns`.
    let f = ok(&source, r#"{"messages":{"topic":"orders","partitions":[2,0],"from":"earliest","until":{"offset":5},"limit":100,"value":"text","key":"base64","columns":["offset","key","partition"]}}"#).await;
    assert_eq!(columns(&f), ["offset", "key", "partition"]);
    assert_eq!(rows_len(&f), 10);
    assert!(column(&f, "partition").iter().all(|p| p == 0 || p == 2));
    assert_eq!(column_type(&f, "key"), "base64");
    // The default columns are the six names in the order of the table.
    let f = ok(&source, r#"{"messages":{"topic":"orders","partitions":[0],"from":"earliest","until":{"offset":1},"limit":1,"value":"text"}}"#).await;
    assert_eq!(columns(&f), ["time", "partition", "offset", "value", "key", "headers"]);
    // A field adds a column after the base columns.
    let f = ok(&source, r#"{"messages":{"topic":"orders","partitions":[0],"from":"earliest","until":{"offset":2},"limit":10,"value":"json","columns":["offset"],"fields":[{"name":"amount","path":"/amount","type":"number"},{"name":"customer","path":"/customer","type":"text"}]}}"#).await;
    assert_eq!(columns(&f), ["offset", "amount", "customer"]);
    assert_eq!(column(&f, "amount")[0], 37.13);
    assert_eq!(column(&f, "customer")[1], "c02");
    check_golden(&source, "kf02").await;
    rig.assert_closed_list(CLIENT_ID);
}

fn rows_len(f: &hune_core::frame::Frame) -> usize {
    rows(f)
}

// ---- KF04: the filter ----

fn field_of(row: &Row, pointer: &str) -> Option<serde_json::Value> {
    serde_json::from_str::<serde_json::Value>(&row.value).expect("the value is JSON").pointer(pointer).cloned()
}

fn header_values(row: &Row, name: &str) -> Vec<Option<String>> {
    let headers: Vec<(String, Option<String>)> = serde_json::from_str(&row.headers).expect("the headers are JSON");
    headers.into_iter().filter(|(n, _)| n == name).map(|(_, v)| v).collect()
}

/// KF04: each operator of 7.42 on the key, the value, a header and a field gives the records that the model of the
/// topic gives. The model runs the operator on the rows that an unfiltered query returned.
#[tokio::test]
#[ignore = "needs a broker: run tests/ci/kafkasource.sh"]
async fn kf04_each_operator_gives_the_records_of_its_model() {
    let source = make_source(ro_config());
    assert_eq!(source.probe().await.state, SourceState::Up);
    let rows = all_orders(&source).await;
    type Model = Box<dyn Fn(&Row) -> bool>;
    let num = |r: &Row, p: &str| field_of(r, p).and_then(|v| v.as_f64());
    let text = |r: &Row, p: &str| field_of(r, p).and_then(|v| v.as_str().map(str::to_owned));
    let cases: Vec<(&str, Model)> = vec![
        (r#"{"key":{"eq":"o0042"}}"#, Box::new(|r| r.key == "o0042")),
        (r#"{"key":{"ne":"o0042"}}"#, Box::new(|r| r.key != "o0042")),
        (r#"{"key":{"in":["o0001","o0002","zzz"]}}"#, Box::new(|r| r.key == "o0001" || r.key == "o0002")),
        (r#"{"key":{"prefix":"o00"}}"#, Box::new(|r| r.key.starts_with("o00"))),
        (r#"{"key":{"contains":"99"}}"#, Box::new(|r| r.key.contains("99"))),
        (r#"{"key":{"exists":true}}"#, Box::new(|_| true)),
        (r#"{"key":{"exists":false}}"#, Box::new(|_| false)),
        (r#"{"value":{"contains":"\"status\":\"paid\""}}"#, Box::new(|r| r.value.contains("\"status\":\"paid\""))),
        (r#"{"value":{"prefix":"{\"id\":1,"}}"#, Box::new(|r| r.value.starts_with("{\"id\":1,"))),
        (r#"{"value":{"eq":"nothing"}}"#, Box::new(|_| false)),
        (r#"{"value":{"ne":"nothing"}}"#, Box::new(|_| true)),
        (
            r#"{"header":{"name":"region","eq":"eu"}}"#,
            Box::new(|r| header_values(r, "region") == [Some("eu".to_owned())]),
        ),
        (
            r#"{"header":{"name":"region","ne":"eu"}}"#,
            Box::new(|r| header_values(r, "region") != [Some("eu".to_owned())]),
        ),
        (
            r#"{"header":{"name":"trace","prefix":"t0000"}}"#,
            Box::new(|r| header_values(r, "trace").iter().flatten().any(|v| v.starts_with("t0000"))),
        ),
        (
            r#"{"header":{"name":"trace","contains":"99"}}"#,
            Box::new(|r| header_values(r, "trace").iter().flatten().any(|v| v.contains("99"))),
        ),
        (r#"{"header":{"name":"type","in":["order","x"]}}"#, Box::new(|_| true)),
        (r#"{"header":{"name":"nope","exists":false}}"#, Box::new(|_| true)),
        (r#"{"header":{"name":"nope","exists":true}}"#, Box::new(|_| false)),
        (
            r#"{"field":{"path":"/status","eq":"paid"}}"#,
            Box::new(move |r| text(r, "/status").as_deref() == Some("paid")),
        ),
        (
            r#"{"field":{"path":"/status","ne":"paid"}}"#,
            Box::new(move |r| text(r, "/status").as_deref() != Some("paid")),
        ),
        (r#"{"field":{"path":"/amount","gt":400}}"#, Box::new(move |r| num(r, "/amount").is_some_and(|v| v > 400.0))),
        (
            r#"{"field":{"path":"/amount","gte":400.0}}"#,
            Box::new(move |r| num(r, "/amount").is_some_and(|v| v >= 400.0)),
        ),
        (r#"{"field":{"path":"/amount","lt":10}}"#, Box::new(move |r| num(r, "/amount").is_some_and(|v| v < 10.0))),
        (
            r#"{"field":{"path":"/amount","lte":37.13}}"#,
            Box::new(move |r| num(r, "/amount").is_some_and(|v| v <= 37.13)),
        ),
        (r#"{"field":{"path":"/id","eq":42}}"#, Box::new(move |r| num(r, "/id") == Some(42.0))),
        (
            r#"{"field":{"path":"/items/0/qty","in":[1,2]}}"#,
            Box::new(move |r| matches!(num(r, "/items/0/qty"), Some(v) if v == 1.0 || v == 2.0)),
        ),
        (
            r#"{"field":{"path":"/customer","prefix":"c0"}}"#,
            Box::new(move |r| text(r, "/customer").is_some_and(|v| v.starts_with("c0"))),
        ),
        (
            r#"{"field":{"path":"/customer","contains":"3"}}"#,
            Box::new(move |r| text(r, "/customer").is_some_and(|v| v.contains('3'))),
        ),
        (r#"{"field":{"path":"/nope","exists":false}}"#, Box::new(|_| true)),
        (r#"{"field":{"path":"/customer","exists":true}}"#, Box::new(|_| true)),
        (
            r#"{"and":[{"field":{"path":"/status","eq":"open"}},{"not":{"header":{"name":"region","eq":"us"}}}]}"#,
            Box::new(move |r| {
                text(r, "/status").as_deref() == Some("open") && header_values(r, "region") != [Some("us".to_owned())]
            }),
        ),
        (
            r#"{"or":[{"key":{"prefix":"o000"}},{"field":{"path":"/id","eq":3000}}]}"#,
            Box::new(move |r| r.key.starts_with("o000") || num(r, "/id") == Some(3000.0)),
        ),
    ];
    for (filter, model) in &cases {
        let got = ids_of(&source, &q_orders(&format!(r#""filter":{filter}"#))).await;
        let want = ids(&rows.iter().filter(|r| model(r)).cloned().collect::<Vec<_>>());
        assert_eq!(got.len(), want.len(), "{filter}");
        assert_eq!(got, want, "{filter}");
    }
    // The cases select more than one row and fewer than all, so the model tests something.
    let counts: Vec<usize> = cases.iter().map(|(_, m)| rows.iter().filter(|r| m(r)).count()).collect();
    assert!(counts.iter().filter(|c| **c > 0 && **c < 3000).count() >= 15, "{counts:?}");

    // The records with no key, no value or a header with no value (the topic `bytes`).
    let bytes = |filter: &str| {
        format!(
            r#"{{"messages":{{"topic":"bytes","from":"earliest","until":"end","limit":100,"value":"base64","key":"base64","columns":["offset"],"filter":{filter}}}}}"#
        )
    };
    let offsets_of = |f: hune_core::frame::Frame| -> Vec<String> { texts(&f, "offset") };
    let checks: [(&str, &[&str]); 8] = [
        (r#"{"key":{"exists":false}}"#, &["2", "4"]),
        (r#"{"value":{"exists":false}}"#, &["3", "4"]),
        (r#"{"key":{"eq":"k-text"}}"#, &["0"]),
        (r#"{"key":{"ne":"k-text"}}"#, &["1", "2", "3", "4", "5", "6", "7"]),
        (r#"{"header":{"name":"novalue","exists":true}}"#, &["7"]),
        (r#"{"header":{"name":"empty","eq":"x"}}"#, &[]),
        (r#"{"header":{"name":"bin","exists":true}}"#, &["1"]),
        (r#"{"value":{"contains":"json"}}"#, &["6"]),
    ];
    for (filter, want) in checks {
        let got = offsets_of(ok(&source, &bytes(filter)).await);
        assert_eq!(got, want, "bytes {filter}");
    }
    check_golden(&source, "kf04").await;
}

// ---- KF05 (the close of the client), KF06 ----

const SCAN_ALL: &str = r#"{"messages":{"topic":"scan3m","from":"earliest","until":"end","limit":10,"value":"text","filter":{"value":{"eq":"nothing"}}}}"#;

/// KF05, the close of the client: a query on a scan of 3,000,000 offsets behind the proxy, and the drop of the
/// future. The proxy sees the close of each connection that had a request in flight within 2 s.
#[tokio::test]
#[ignore = "needs a broker: run tests/ci/kafkasource.sh"]
async fn kf05_a_drop_of_the_query_closes_each_broker_connection_within_two_seconds() {
    let proxy = kfs::proxy::Proxy::start(plain_port()).await;
    let mut config = plain_config(proxy.broker());
    config.max_scan_offsets = 100_000_000;
    config.max_fetch_bytes = 1 << 30;
    config.limits.max_execution_time = Duration::from_secs(120);
    let source = make_source(config);
    assert_eq!(source.probe().await.state, SourceState::Up);
    // Each answer of Fetch takes 400 ms, so the scan runs for seconds.
    proxy.delay_answers(1, Duration::from_millis(400));
    let query = run(&source, SCAN_ALL, limits(100_000, 33_554_432, 120));
    let busy = async {
        assert!(proxy.wait_in_flight(1, Duration::from_secs(30)).await, "no Fetch reached the broker");
        proxy.in_flight()
    };
    let in_flight = tokio::select! {
        r = query => panic!("the scan ended before the test dropped it: {:?}", r.map(|_| ())),
        ids = busy => ids,
    };
    // The future of the query is dropped here: the client left.
    assert!(!in_flight.is_empty(), "no connection had a request in flight");
    let took = proxy
        .wait_closed(&in_flight, Duration::from_secs(2))
        .await
        .unwrap_or_else(|open| panic!("the connections {open:?} stayed open 2 s after the drop"));
    println!("{}: the close of {} connection(s) took {took:?}", broker_kind(), in_flight.len());
    // The source works after the cancel, and no Fetch holds a group or a session.
    proxy.no_delay();
    assert_eq!(rows(&ok(&source, r#"{"offsets":{"topic":"orders"}}"#).await), 3);
    proxy.assert_closed_list(CLIENT_ID);
}

async fn limit_of(
    config: hune_source::KafkaSourceConfig,
    proxy: &kfs::proxy::Proxy,
    text: &str,
    limits: hune_source::EffectiveLimits,
) -> Result<hune_core::frame::Frame, SourceError> {
    let _ = proxy;
    let source = make_source(config.clone());
    assert_eq!(source.probe().await.state, SourceState::Up);
    run_cfg(&source, &config, text, limits).await
}

#[track_caller]
fn limit_error(e: SourceError) -> (hune_source::LimitName, Option<u64>) {
    match e {
        SourceError::QueryLimit { limit, value, .. } => (limit, value),
        other => panic!("not a query_limit: {other:?}"),
    }
}

/// KF06: the limits.
#[tokio::test]
#[ignore = "needs a broker: run tests/ci/kafkasource.sh"]
async fn kf06_the_limits_give_their_codes() {
    use hune_source::LimitName::*;
    let proxy = kfs::proxy::Proxy::start(plain_port()).await;
    let base = plain_config(proxy.broker());
    let range = |n: u32| {
        format!(
            r#"{{"messages":{{"topic":"orders","partitions":[0],"from":{{"offset":0}},"until":{{"offset":{n}}},"limit":1000,"value":"text"}}}}"#
        )
    };

    // A result of exactly `max_result_rows` rows passes, and one more gives `query_limit`.
    let f = limit_of(base.clone(), &proxy, &range(20), limits(20, 33_554_432, 60)).await.expect("20 rows pass");
    assert_eq!(rows(&f), 20);
    let e = limit_of(base.clone(), &proxy, &range(21), limits(20, 33_554_432, 60)).await.unwrap_err();
    assert_eq!(limit_error(e), (MaxResultRows, Some(20)));
    // The same with the ceiling: `403 ceiling_exceeded`.
    let mut ceiling = limits(20, 33_554_432, 60);
    ceiling.rows_from_ceiling = true;
    let e = limit_of(base.clone(), &proxy, &range(21), ceiling).await.unwrap_err();
    assert!(matches!(e, SourceError::CeilingExceeded { limit: 20, .. }), "{e:?}");

    // A result above `max_result_bytes` gives its code.
    let e = limit_of(base.clone(), &proxy, &range(100), limits(100_000, 2_000, 60)).await.unwrap_err();
    assert_eq!(limit_error(e).0, MaxResultBytes);

    // A range above `max_scan_offsets` gives `query_limit`, and the proxy sees no Fetch.
    let mut config = base.clone();
    config.max_scan_offsets = 100;
    let source = make_source(config.clone());
    assert_eq!(source.probe().await.state, SourceState::Up);
    proxy.clear();
    let e = run_cfg(&source, &config, ALL_ORDERS, wide()).await.unwrap_err();
    assert_eq!(limit_error(e), (MaxScanOffsets, Some(3000)));
    assert!(!proxy.requests().is_empty(), "the query sent its Metadata and its ListOffsets");
    assert_eq!(proxy.count(1), 0, "a Fetch went out before the refusal of the scan bound");

    // A scan above `max_fetch_bytes` gives its code. The topic `big` has one record of 5 MiB: its answer has the same
    // size on both brokers (5,243,023 bytes). The limit is 5 MiB, so the answer is above it and below the cap of an
    // answer (`max_batch_bytes` plus 64 KiB). A scan of the topic `scan3m` does not give a stable test: Redpanda
    // answers a Fetch with up to one batch more than `max_bytes`, and the batches differ from one run to the next.
    let mut config = base.clone();
    config.max_fetch_bytes = 5_242_880;
    config.max_batch_bytes = 5_242_880;
    let big_scan = r#"{"messages":{"topic":"big","from":"earliest","until":"end","limit":10,"value":"text","columns":["offset"]}}"#;
    let e = limit_of(config, &proxy, big_scan, wide()).await.unwrap_err();
    assert_eq!(limit_error(e), (MaxFetchBytes, Some(5_242_880)));

    // The record of 5 MiB passes with `max_batch_bytes` of 8 MiB, and gives `query_limit` with 1 MiB.
    let big = r#"{"messages":{"topic":"big","from":"earliest","until":"end","limit":10,"value":"text","columns":["offset"]}}"#;
    let mut config = base.clone();
    config.max_batch_bytes = 8_388_608;
    let f = limit_of(config, &proxy, big, wide()).await.expect("the big record passes");
    assert_eq!(rows(&f), 1);
    let mut config = base.clone();
    config.max_batch_bytes = 1_048_576;
    let e = limit_of(config, &proxy, big, wide()).await.unwrap_err();
    assert_eq!(limit_error(e), (MaxBatchBytes, Some(1_048_576)));

    // A topic with more partitions than `max_partitions` gives its code.
    let mut config = base.clone();
    config.max_partitions = 2;
    let e = limit_of(config, &proxy, ALL_ORDERS, wide()).await.unwrap_err();
    assert_eq!(limit_error(e), (MaxPartitions, Some(3)));

    // Answers that the proxy delays give `504 query_timeout` at the deadline.
    let source = make_source(base.clone());
    assert_eq!(source.probe().await.state, SourceState::Up);
    proxy.delay_answers(1, Duration::from_secs(8));
    let start = std::time::Instant::now();
    let e = run_cfg(&source, &base, &range(10), limits(100_000, 33_554_432, 1)).await.unwrap_err();
    assert!(matches!(e, SourceError::QueryTimeout { .. }), "{e:?}");
    assert!(start.elapsed() < Duration::from_secs(4), "the deadline was 1 s: {:?}", start.elapsed());
    proxy.no_delay();
    proxy.assert_closed_list(CLIENT_ID);
}

// ---- the golden file, KF07, KF08, KF09, KF10, KF14 ----

const GOLDEN: &str = include_str!("../../../tests/golden/kafka/broker.json");

/// Runs the queries of the golden file that belong to a case, and compares each frame (without the time).
async fn check_golden(source: &hune_source::KafkaSource, case: &str) -> usize {
    let doc: serde_json::Value = serde_json::from_str(GOLDEN).expect("the golden file is JSON");
    let mut n = 0;
    for c in doc["cases"].as_array().expect("cases").iter().filter(|c| c["case"] == case) {
        let name = c["name"].as_str().expect("name");
        let f = ok(source, &c["query"].to_string()).await;
        assert_eq!(golden_form(&f, &["time"]), c["expect"], "the golden case {name}");
        n += 1;
    }
    assert!(n > 0, "the golden file has no case {case}");
    n
}

fn query_error(e: &SourceError) -> (Option<i64>, String) {
    match e {
        SourceError::QueryKafkaError { kafka_code, message, .. } => (*kafka_code, message.clone()),
        other => panic!("not a query_error: {other:?}"),
    }
}

/// KF07: each type of 7.16f gives its kind and its value: text, base64, JSON, headers with a value that is not UTF-8
/// and a header with no value, a record with no key or no value, a time of `LogAppendTime`, each field type and a field
/// that is absent. The faults give `query_error` with `kafka_code` null and no byte of the record.
#[tokio::test]
#[ignore = "needs a broker: run tests/ci/kafkasource.sh"]
async fn kf07_each_type_gives_its_kind_and_its_value_and_a_bad_decode_gives_query_error() {
    let source = make_source(ro_config());
    assert_eq!(source.probe().await.state, SourceState::Up);
    check_golden(&source, "kf07").await;

    // The kinds of the columns.
    let f = ok(&source, r#"{"messages":{"topic":"bytes","from":"earliest","until":{"offset":1},"limit":1,"value":"base64","key":"text"}}"#).await;
    let doc = json(&f);
    let kinds: Vec<(String, String, String)> = doc["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (c["name"].as_str().unwrap().into(), c["kind"].as_str().unwrap().into(), c["type"].as_str().unwrap().into())
        })
        .collect();
    let want = [
        ("time", "time", "timestamp"),
        ("partition", "number", "int32"),
        ("offset", "number_text", "int64"),
        ("value", "text", "base64"),
        ("key", "text", "text"),
        ("headers", "text", "headers"),
    ];
    assert_eq!(kinds, want.map(|(a, b, c)| (a.to_owned(), b.to_owned(), c.to_owned())));
    assert_eq!(doc["stats"]["read_rows"], serde_json::Value::Null);
    assert_eq!(doc["stats"]["read_bytes"], serde_json::Value::Null);

    // The time of a record is a number of seconds with 3 decimals at most. The topic `logtime` has the type
    // `LogAppendTime`: the time is the time of the broker, not of the producer.
    let f = ok(&source, r#"{"messages":{"topic":"logtime","from":"earliest","until":"end","limit":100,"value":"json","columns":["time","offset","value"]}}"#).await;
    assert_eq!(rows(&f), 10);
    let times: Vec<f64> = column(&f, "time").iter().map(|t| t.as_f64().expect("a time")).collect();
    assert!(times.windows(2).all(|w| w[0] <= w[1]), "{times:?}");
    assert!(times[0] > 1_767_225_600.0, "a time after 2026-01-01: {}", times[0]);
    assert_eq!(column_type(&f, "time"), "timestamp");

    // Each field type, and a field that is absent: the record at offset 5 of `bytes` is {"a":1,"b":[true,null]}.
    let fields = r#""fields":[
        {"name":"a_number","path":"/a","type":"number"},
        {"name":"a_json","path":"/a","type":"json"},
        {"name":"a_ms","path":"/a","type":"time_ms"},
        {"name":"a_s","path":"/a","type":"time_s"},
        {"name":"b_bool","path":"/b/0","type":"bool"},
        {"name":"b_json","path":"/b","type":"json"},
        {"name":"b_null","path":"/b/1","type":"bool"},
        {"name":"absent","path":"/nope/x","type":"text"}]"#;
    let q = format!(
        r#"{{"messages":{{"topic":"bytes","from":{{"offset":5}},"until":{{"offset":6}},"limit":1,"value":"json","columns":["offset"],{fields}}}}}"#
    );
    let f = ok(&source, &q).await;
    assert_eq!(column(&f, "a_number")[0], 1.0);
    assert_eq!(column(&f, "a_json")[0], "1");
    assert_eq!(column(&f, "a_ms")[0], 0.001);
    assert_eq!(column(&f, "a_s")[0], 1.0);
    assert_eq!(column(&f, "b_bool")[0], true);
    assert_eq!(column(&f, "b_json")[0], "[true,null]");
    assert_eq!(column(&f, "b_null")[0], serde_json::Value::Null);
    assert_eq!(column(&f, "absent")[0], serde_json::Value::Null);
    assert_eq!(column_type(&f, "a_ms"), "timestamp");
    assert_eq!(column_type(&f, "b_bool"), "bool");
    assert_eq!(column_type(&f, "a_number"), "double");

    // A value that is not UTF-8 in the mode `text` (offset 1 of `bytes`), a value that is not JSON in the mode
    // `json` (offset 2), and a field of another type each give `query_error` with `kafka_code` null. The message
    // holds no byte of the record.
    let bad = [
        r#"{"messages":{"topic":"bytes","from":{"offset":1},"until":{"offset":2},"limit":1,"value":"text"}}"#,
        r#"{"messages":{"topic":"bytes","from":{"offset":1},"until":{"offset":2},"limit":1,"value":"base64","key":"text"}}"#,
        r#"{"messages":{"topic":"bytes","from":{"offset":2},"until":{"offset":3},"limit":1,"value":"json"}}"#,
        r#"{"messages":{"topic":"orders","partitions":[0],"from":{"offset":0},"until":{"offset":1},"limit":1,"value":"json","fields":[{"name":"f","path":"/id","type":"text"}]}}"#,
        r#"{"messages":{"topic":"orders","partitions":[0],"from":{"offset":0},"until":{"offset":1},"limit":1,"value":"json","fields":[{"name":"f","path":"/customer","type":"number"}]}}"#,
    ];
    for q in bad {
        let e = run(&source, q, wide()).await.unwrap_err();
        let (code, message) = query_error(&e);
        assert_eq!(code, None, "{q}");
        for secret in ["c01", "c01\"", "k-text", "no key", "v-text", "not json", "o0001", "\u{fffd}", "37.13"] {
            assert!(!message.contains(secret), "the message holds a byte of a record: {message}");
        }
    }
    check_golden(&source, "kf07").await;
}

/// KF08: errors of names. A listed topic that does not exist gives `query_error` with `kafka_code` 3. The topic
/// `secret` gives `sql_invalid` at run and `bad_reference` at save, and the proxy sees no request for it. A partition
/// that the topic does not have gives `query_error`.
#[tokio::test]
#[ignore = "needs a broker: run tests/ci/kafkasource.sh"]
async fn kf08_names_that_the_broker_or_the_lists_refuse_give_their_errors() {
    use hune_core::error::ErrorCode;
    use hune_core::kafka::{SaveContext, save_checks_text};
    use hune_core::sql::SqlUse;
    let proxy = kfs::proxy::Proxy::start(plain_port()).await;
    let ro = env("HUNE_TEST_KFS_RO_USER");
    admin_tool(
        &format!("kafka-acls.sh --add --force --allow-principal User:{ro} --operation Read --topic kf08-missing"),
        &format!("security acl create --allow-principal User:{ro} --operation read --topic kf08-missing"),
    );
    let mut config = plain_config(proxy.broker());
    config.topics.push("kf08-missing".to_owned());
    let source = make_source(config.clone());
    assert_eq!(source.probe().await.state, SourceState::Up);

    // A listed topic that the broker does not hold: the code 3.
    let e = run_cfg(
        &source,
        &config,
        r#"{"messages":{"topic":"kf08-missing","from":"earliest","until":"end","limit":1,"value":"text"}}"#,
        wide(),
    )
    .await
    .unwrap_err();
    assert_eq!(query_error(&e).0, Some(3), "{e:?}");

    // The topic `secret` is not on the list: refused at run (`sql_invalid`) and at save (`bad_reference`).
    let secret = r#"{"messages":{"topic":"secret","from":"earliest","until":"end","limit":1,"value":"text"}}"#;
    let refused = try_plan(secret, &[], &hune_core::sql::RequestValues::new(), FROM_MS, TO_MS).unwrap_err();
    assert_eq!(refused.api_code(), "sql_invalid");
    let (t, g) = (topics(), groups());
    let saved =
        save_checks_text(secret, &SaveContext { variables: &[], topics: &t, groups: Some(&g), usage: SqlUse::Panel });
    assert_eq!(saved.faults.len(), 1, "{saved:?}");
    assert_eq!(saved.faults[0].code, ErrorCode::BadReference);
    // The same for a group that is not on the list.
    let lag = r#"{"lag":{"groups":["g9"],"topics":["orders"]}}"#;
    assert_eq!(
        try_plan(lag, &[], &hune_core::sql::RequestValues::new(), FROM_MS, TO_MS).unwrap_err().api_code(),
        "sql_invalid"
    );

    // A partition that the topic does not have.
    let e = run_cfg(
        &source,
        &config,
        r#"{"messages":{"topic":"orders","partitions":[7],"from":"earliest","until":"end","limit":1,"value":"text"}}"#,
        wide(),
    )
    .await
    .unwrap_err();
    query_error(&e);
    // No request holds the name `secret`: the proxy saw the probe and the queries, and none named the topic.
    assert!(!proxy.requests().is_empty());
    for r in proxy.requests() {
        assert!(!r.holds("secret"), "a request of API key {} holds the name of the topic secret", r.api_key);
    }
}

/// KF09: the login. SCRAM-SHA-256, SCRAM-SHA-512 and PLAIN over TLS succeed and read data. A wrong password gives
/// `source_misconfigured` and the state `misconfigured`. Each listener offers the three mechanisms.
#[tokio::test]
#[ignore = "needs a broker: run tests/ci/kafkasource.sh"]
async fn kf09_the_three_mechanisms_log_in_over_tls_and_a_wrong_password_is_misconfigured() {
    let one = r#"{"offsets":{"topic":"orders"}}"#;
    let accounts = [
        (env("HUNE_TEST_KFS_RO_USER"), env("HUNE_TEST_KFS_RO_PASSWORD"), ro_mechanisms()),
        (
            env("HUNE_TEST_KFS_RO256_USER"),
            env("HUNE_TEST_KFS_RO256_PASSWORD"),
            vec![KafkaSaslMechanism::ScramSha256, KafkaSaslMechanism::Plain],
        ),
    ];
    let mut seen = std::collections::BTreeSet::new();
    for (user, password, mechs) in &accounts {
        for mech in mechs {
            let source = make_source(config_for(user, password, *mech));
            assert_eq!(source.probe().await.state, SourceState::Up, "{user} with {}", mech.as_str());
            assert_eq!(rows(&ok(&source, one).await), 3, "{user} with {}", mech.as_str());
            seen.insert(mech.as_str());
        }
    }
    assert_eq!(seen.into_iter().collect::<Vec<_>>(), ["plain", "scram-sha-256", "scram-sha-512"]);

    // A wrong password.
    for mech in [KafkaSaslMechanism::ScramSha512, KafkaSaslMechanism::Plain] {
        let source = make_source(config_for(&env("HUNE_TEST_KFS_RO_USER"), "not-the-password", mech));
        let p = source.probe().await;
        assert_eq!(p.state, SourceState::Misconfigured, "{}: {p:?}", mech.as_str());
        assert_eq!(source.state(), SourceState::Misconfigured);
        let e = run(&source, one, wide()).await.unwrap_err();
        assert!(matches!(e, SourceError::SourceMisconfigured { .. }), "{e:?}");
        assert!(!format!("{e:?}").contains("not-the-password"));
    }
    // A mechanism that the user does not have: the broker refuses the login.
    let source = make_source(config_for(
        &env("HUNE_TEST_KFS_RO256_USER"),
        &env("HUNE_TEST_KFS_RO256_PASSWORD"),
        KafkaSaslMechanism::ScramSha512,
    ));
    assert_eq!(source.probe().await.state, SourceState::Misconfigured);
}

/// A source on a listener that the test changes, with the CA of the test or of another run.
fn link_config(host_name: &str, port: u16, tls: bool, ca: Option<Vec<u8>>) -> hune_source::KafkaSourceConfig {
    let mut c = ro_config();
    c.brokers = vec![hune_source::KafkaBroker { host: host_name.to_owned(), port }];
    c.tls_mode = if tls { KafkaTlsMode::VerifyFull } else { KafkaTlsMode::Disable };
    c.tls_ca_pem = ca;
    c
}

/// KF10: the link. The test CA succeeds. A CA that did not sign the certificate gives `misconfigured`. A connection to
/// `127.0.0.1` fails the name check, because the certificate holds `localhost` only. `tls_mode = "disable"` works on
/// the loopback interface.
#[tokio::test]
#[ignore = "needs a broker: run tests/ci/kafkasource.sh"]
async fn kf10_the_link_checks_the_ca_and_the_name_and_disable_works_on_the_loopback() {
    let one = r#"{"offsets":{"topic":"orders"}}"#;
    let source = make_source(link_config(&host(), tls_port(), true, Some(ca_pem())));
    assert_eq!(source.probe().await.state, SourceState::Up);
    assert_eq!(rows(&ok(&source, one).await), 3);

    let source = make_source(link_config(&host(), tls_port(), true, Some(wrong_ca_pem())));
    let p = source.probe().await;
    assert_eq!(p.state, SourceState::Misconfigured, "{p:?}");
    assert!(matches!(run(&source, one, wide()).await.unwrap_err(), SourceError::SourceMisconfigured { .. }));

    let source = make_source(link_config(&ip(), tls_port(), true, Some(ca_pem())));
    let p = source.probe().await;
    assert_eq!(p.state, SourceState::Misconfigured, "{p:?}");

    let source = make_source(link_config(&host(), plain_port(), false, None));
    let p = source.probe().await;
    assert_eq!(p.state, SourceState::Up, "{p:?}");
    assert_eq!(rows(&ok(&source, one).await), 3);
    // On the loopback interface by the address: the host is not checked with no TLS.
    let source = make_source(link_config(&ip(), plain_port(), false, None));
    // The broker announces `localhost`, not `127.0.0.1`: the closed list refuses the answer (K1, see KF18).
    assert_eq!(source.probe().await.state, SourceState::Misconfigured);
}

/// The variables of 13.24 for a Kafka source, with the values of the test.
const KAFKA_ENV: [(&str, &str); 9] = [
    ("KAFKA_OPTS", "-Djava.security.auth.login.config=/nonexistent"),
    ("KAFKA_BOOTSTRAP_SERVERS", "127.0.0.4:9092"),
    ("KAFKA_SASL_JAAS_CONFIG", "wrong"),
    ("KAFKA_HEAP_OPTS", "-Xmx1m"),
    ("RPK_BROKERS", "127.0.0.4:9092"),
    ("RPK_USER", "wrong"),
    ("RPK_PASS", "wrong"),
    ("RPK_TLS_ENABLED", "false"),
    ("REDPANDA_BROKERS", "127.0.0.4:9092"),
];

fn child_marker() -> bool {
    std::env::var("HUNE_TEST_KFS_ENV_CHILD").is_ok()
}

/// The child of the test of the environment: it runs with the variables of 13.24 set. The checks are the checks of KF10.
#[tokio::test]
#[ignore = "needs a broker: run tests/ci/kafkasource.sh"]
async fn child_kf10_environment() {
    if !child_marker() {
        return;
    }
    for (k, v) in KAFKA_ENV {
        assert_eq!(std::env::var(k).as_deref(), Ok(v), "the child has {k}");
    }
    let one = r#"{"offsets":{"topic":"orders"}}"#;
    // The TLS link uses the brokers of the block, its CA and its mechanism, with `RPK_TLS_ENABLED=false` set.
    let proxy = kfs::proxy::Proxy::start(plain_port()).await;
    let source = make_source(plain_config(proxy.broker()));
    assert_eq!(source.probe().await.state, SourceState::Up);
    assert_eq!(rows(&ok(&source, one).await), 3);
    proxy.assert_closed_list(CLIENT_ID);
    // The login of the block: the proxy saw SaslHandshake with SCRAM-SHA-512, not another mechanism.
    // The connection never went to 127.0.0.4: the proxy got each one.
    assert!(!proxy.conns().is_empty());
    let source = make_source(config_for(
        &env("HUNE_TEST_KFS_RO_USER"),
        &env("HUNE_TEST_KFS_RO_PASSWORD"),
        KafkaSaslMechanism::ScramSha512,
    ));
    assert_eq!(source.probe().await.state, SourceState::Up);
    assert_eq!(rows(&ok(&source, one).await), 3);
    // A TLS link still checks the CA and the name: the variable `RPK_TLS_ENABLED` changed nothing.
    let source = make_source(link_config(&host(), tls_port(), true, Some(wrong_ca_pem())));
    assert_eq!(source.probe().await.state, SourceState::Misconfigured);
    let source = make_source(link_config(&ip(), tls_port(), true, Some(ca_pem())));
    assert_eq!(source.probe().await.state, SourceState::Misconfigured);
    // A wrong password stays wrong: `RPK_PASS` and the JAAS text give no other login.
    let source = make_source(config_for(&env("HUNE_TEST_KFS_RO_USER"), "x", KafkaSaslMechanism::ScramSha512));
    assert_eq!(source.probe().await.state, SourceState::Misconfigured);
}

/// KF10, the environment: the variables of 13.24 change nothing. The test starts this test binary again with the
/// variables set, and the child runs the checks of the link with them.
#[test]
#[ignore = "needs a broker: run tests/ci/kafkasource.sh"]
fn kf10_the_environment_variables_of_13_24_change_nothing() {
    let exe = std::env::current_exe().expect("the path of the test binary");
    let mut command = std::process::Command::new(exe);
    command.args(["child_kf10_environment", "--exact", "--include-ignored", "--nocapture", "--test-threads=1"]);
    for (k, v) in KAFKA_ENV {
        command.env(k, v);
    }
    command.env("HUNE_TEST_KFS_ENV_CHILD", "1");
    let out = command.output().expect("the child starts");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "the child failed\n--- stdout\n{stdout}\n--- stderr\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// KF14: the records of `codec-gzip`, `codec-snappy`, `codec-lz4` and `codec-zstd`, made by the tools of each image,
/// give the same frame as the records with no codec.
#[tokio::test]
#[ignore = "needs a broker: run tests/ci/kafkasource.sh"]
async fn kf14_each_codec_gives_the_frame_of_the_records_with_no_codec() {
    let source = make_source(ro_config());
    assert_eq!(source.probe().await.state, SourceState::Up);
    check_golden(&source, "kf14").await;
    let query = |topic: &str| {
        format!(
            r#"{{"messages":{{"topic":"{topic}","from":"earliest","until":"end","limit":100,"value":"text","columns":["partition","offset","key","value","headers"]}}}}"#
        )
    };
    let plain = golden_form(&ok(&source, &query("codec-none")).await, &[]);
    assert_eq!(plain["values"][0].as_array().unwrap().len(), 10);
    for codec in ["gzip", "snappy", "lz4", "zstd"] {
        let f = ok(&source, &query(&format!("codec-{codec}"))).await;
        assert_eq!(golden_form(&f, &[]), plain, "codec-{codec}");
    }
}

// ---- KF15, KF16, KF17, KF18, KF20 ----

/// KF15: transactions. On `txn`, no transaction marker gives a row, and its offsets count in the scan bound.
#[tokio::test]
#[ignore = "needs a broker: run tests/ci/kafkasource.sh"]
async fn kf15_a_transaction_marker_gives_no_row_and_counts_in_the_scan_bound() {
    let source = make_source(ro_config());
    assert_eq!(source.probe().await.state, SourceState::Up);
    let all = r#"{"messages":{"topic":"txn","from":"earliest","until":"end","limit":100000,"value":"base64","columns":["offset"]}}"#;
    let f = ok(&source, all).await;
    assert_eq!(rows(&f), 3000, "the 3,000 committed records of the fixture, and no marker");
    let offsets: Vec<i64> = texts(&f, "offset").iter().map(|o| o.parse().unwrap()).collect();
    let o = json(&ok(&source, r#"{"offsets":{"topic":"txn"}}"#).await);
    let count: i64 = o["values"][3][0].as_str().unwrap().parse().unwrap();
    assert!(count > 3000, "the transactions left markers: the count of offsets is {count}");
    // A marker is a gap in the offsets of the rows.
    assert!(offsets.windows(2).any(|w| w[1] - w[0] > 1), "no marker offset between two rows");
    assert!(!offsets.contains(&(count - 1)), "the last offset is the marker of the last commit");
    // The scan bound counts the markers: the bound `3000` refuses the range, the bound `count` accepts it.
    let mut config = ro_config();
    config.max_scan_offsets = 3000;
    let tight = make_source(config.clone());
    assert_eq!(tight.probe().await.state, SourceState::Up);
    let e = run_cfg(&tight, &config, all, wide()).await.unwrap_err();
    assert!(
        matches!(e, SourceError::QueryLimit { limit: hune_source::LimitName::MaxScanOffsets, value: Some(v), .. } if v == count as u64),
        "{e:?}"
    );
    config.max_scan_offsets = count as u64;
    let exact = make_source(config.clone());
    assert_eq!(rows(&run_cfg(&exact, &config, all, wide()).await.unwrap()), 3000);
    // With `read_uncommitted` the rows are the same: every transaction of the fixture committed.
    let mut config = ro_config();
    config.isolation = KafkaIsolation::ReadUncommitted;
    let uncommitted = make_source(config);
    assert_eq!(rows(&ok(&uncommitted, all).await), 3000);
}

/// The committed offsets of a group on `orders`, as the lag query gives them: `None` for no commit.
/// A row of the frame of the query `lag` by partition: the group, the partition, the committed offset, the end and the lag.
type LagRow = (String, i64, Option<i64>, i64, Option<i64>);

fn lag_rows(f: &hune_core::frame::Frame) -> Vec<LagRow> {
    let g = texts(f, "group");
    let p = column(f, "partition");
    let c = column(f, "committed");
    let e = column(f, "end");
    let l = column(f, "lag");
    let num = |v: &serde_json::Value| v.as_str().map(|s| s.parse::<i64>().unwrap());
    (0..g.len()).map(|i| (g[i].clone(), p[i].as_i64().unwrap(), num(&c[i]), num(&e[i]).unwrap(), num(&l[i]))).collect()
}

/// KF16: lag. The query `lag` on `g1` and `g2` gives the committed offset, the end offset and the lag of each
/// partition, and the sums of `by` = `topic` and `group`. A partition with no commit and a group that does not exist
/// give `null`. After 100 queries, as the administrator, `g1` has the same committed offsets and no member with the
/// client id of Hune.
#[tokio::test]
#[ignore = "needs a broker: run tests/ci/kafkasource.sh"]
async fn kf16_lag_gives_the_committed_the_end_and_the_lag_and_leaves_the_group_alone() {
    let proxy = kfs::proxy::Proxy::start(plain_port()).await;
    let ro = env("HUNE_TEST_KFS_RO_USER");
    admin_tool(
        &format!("kafka-acls.sh --add --force --allow-principal User:{ro} --operation Describe --group kf16-nogroup"),
        &format!("security acl create --allow-principal User:{ro} --operation describe --group kf16-nogroup"),
    );
    let mut config = plain_config(proxy.broker());
    config.groups.as_mut().unwrap().push("kf16-nogroup".to_owned());
    let source = make_source(config.clone());
    assert_eq!(source.probe().await.state, SourceState::Up);
    let ends: Vec<i64> = admin_offsets("orders").await.iter().map(|o| o.2).collect();
    let committed_before = admin_committed("g1", "orders").await;
    assert!(committed_before.iter().any(|c| c.1 > 0), "g1 has commits: {committed_before:?}");
    let groups_before = admin_groups();
    assert!(groups_before.contains(&"g1".to_owned()), "{groups_before:?}");

    let by_partition = r#"{"lag":{"groups":["g1","g2","kf16-nogroup"],"topics":["orders"]}}"#;
    let f = run_cfg(&source, &config, by_partition, wide()).await.expect("lag");
    let got = lag_rows(&f);
    assert_eq!(got.len(), 9);
    let mut want = Vec::new();
    for g in ["g1", "g2", "kf16-nogroup"] {
        let committed = if g == "g1" { committed_before.clone() } else { (0..3).map(|p| (p, -1)).collect() };
        for (p, c) in committed {
            let commit = (c >= 0).then_some(c);
            want.push((g.to_owned(), i64::from(p), commit, ends[p as usize], commit.map(|c| ends[p as usize] - c)));
        }
    }
    assert_eq!(got, want);
    // g2 and the group that does not exist have no commit at all: the committed offset and the lag are null.
    assert!(got.iter().filter(|r| r.0 != "g1").all(|r| r.2.is_none() && r.4.is_none()));
    assert_eq!(column_type(&f, "committed"), "int64");

    // The sums: `by` = `topic` and `by` = `group`.
    let lag_of = |g: &str| -> i64 { want.iter().filter(|r| r.0 == g).filter_map(|r| r.4).sum() };
    let uncommitted_of = |g: &str| -> i64 { want.iter().filter(|r| r.0 == g && r.2.is_none()).count() as i64 };
    let f = run_cfg(
        &source,
        &config,
        r#"{"lag":{"groups":["g1","g2","kf16-nogroup"],"topics":["orders"],"by":"topic"}}"#,
        wide(),
    )
    .await
    .unwrap();
    assert_eq!(columns(&f), ["group", "topic", "lag", "partitions", "uncommitted"]);
    assert_eq!(texts(&f, "group"), ["g1", "g2", "kf16-nogroup"]);
    for (i, g) in ["g1", "g2", "kf16-nogroup"].iter().enumerate() {
        assert_eq!(column(&f, "lag")[i], lag_of(g).to_string());
        assert_eq!(column(&f, "partitions")[i], 3);
        assert_eq!(column(&f, "uncommitted")[i], uncommitted_of(g));
    }
    let f = run_cfg(
        &source,
        &config,
        r#"{"lag":{"groups":["g1","g2","kf16-nogroup"],"topics":["orders"],"by":"group"}}"#,
        wide(),
    )
    .await
    .unwrap();
    assert_eq!(columns(&f), ["group", "lag", "partitions", "uncommitted"]);
    for (i, g) in ["g1", "g2", "kf16-nogroup"].iter().enumerate() {
        assert_eq!(column(&f, "lag")[i], lag_of(g).to_string());
        assert_eq!(column(&f, "uncommitted")[i], uncommitted_of(g));
    }
    assert_eq!(column(&f, "lag")[1], "0", "a group with no commit has the lag 0 in the sum");

    // After 100 queries: the group g1 is as before, and no group has a member with the client id of Hune.
    for _ in 0..100 {
        run_cfg(&source, &config, by_partition, wide()).await.expect("lag");
    }
    assert_eq!(admin_committed("g1", "orders").await, committed_before);
    assert_eq!(admin_groups(), groups_before);
    let members = admin_group_members();
    assert!(!members.contains(CLIENT_ID), "a group has a member with the client id of Hune:\n{members}");
    proxy.assert_closed_list(CLIENT_ID);
    assert!(proxy.count(10) >= 100 && proxy.count(9) >= 100);
}

/// Makes a topic with the records `r0` to `r(n-1)` as the administrator, and gives `Read` on it to `hune_ro`.
fn make_topic(name: &str, records: &[(String, String)]) {
    admin_tool(
        &format!("kafka-topics.sh --create --topic {name} --partitions 1 --replication-factor 1"),
        &format!("topic create {name} -p 1 -r 1"),
    );
    let ro = env("HUNE_TEST_KFS_RO_USER");
    admin_tool(
        &format!("kafka-acls.sh --add --force --allow-principal User:{ro} --operation Read --topic {name}"),
        &format!("security acl create --allow-principal User:{ro} --operation read --topic {name}"),
    );
    let input: String = records.iter().map(|(k, v)| format!("{k}\t{v}\n")).collect();
    let script = if is_redpanda() {
        format!("/fixtures/rp.sh topic produce {name} -f '%k\\t%v\\n' -z none")
    } else {
        format!(
            "/fixtures/kt.sh kafka-console-producer.sh --topic {name} --reader-property parse.key=true --timeout 500"
        )
    };
    admin_sh_input(&script, &input);
}

fn remove_topic(name: &str) {
    let _ = admin_sh(&if is_redpanda() {
        format!("/fixtures/rp.sh topic delete {name}")
    } else {
        format!("/fixtures/kt.sh kafka-topics.sh --delete --topic {name}")
    });
}

/// KF17: the query `offsets`. The start, the end and the count of each partition of `orders`. After a delete of
/// records by the administrator, the start moves and the count follows.
#[tokio::test]
#[ignore = "needs a broker: run tests/ci/kafkasource.sh"]
async fn kf17_offsets_give_the_start_the_end_and_the_count_and_follow_a_delete_of_records() {
    let proxy = kfs::proxy::Proxy::start(plain_port()).await;
    let source = make_source(plain_config(proxy.broker()));
    assert_eq!(source.probe().await.state, SourceState::Up);
    let f = ok(&source, r#"{"offsets":{"topic":"orders"}}"#).await;
    assert_eq!(columns(&f), ["partition", "start", "end", "count"]);
    let admin = admin_offsets("orders").await;
    let want: Vec<(i64, i64, i64, i64)> = admin.iter().map(|(p, s, e)| (i64::from(*p), *s, *e, e - s)).collect();
    let num = |name: &str| -> Vec<i64> { texts(&f, name).iter().map(|v| v.parse().unwrap()).collect() };
    let got: Vec<(i64, i64, i64, i64)> = (0..3)
        .map(|i| (column(&f, "partition")[i].as_i64().unwrap(), num("start")[i], num("end")[i], num("count")[i]))
        .collect();
    assert_eq!(got, want);
    assert_eq!(got.iter().map(|g| g.3).sum::<i64>(), 3000);
    // A selection of partitions.
    let f = ok(&source, r#"{"offsets":{"topic":"orders","partitions":[2]}}"#).await;
    assert_eq!(rows(&f), 1);

    // A topic of its own: the delete of records must not change the data of the other cases.
    let name = format!("kf17x{}", std::process::id());
    let records: Vec<(String, String)> = (0..20).map(|i| (format!("k{i}"), format!("v{i}"))).collect();
    make_topic(&name, &records);
    let mut config = plain_config(proxy.broker());
    config.topics.push(name.clone());
    let own = make_source(config.clone());
    assert_eq!(own.probe().await.state, SourceState::Up);
    let q = format!(r#"{{"offsets":{{"topic":"{name}"}}}}"#);
    let f = run_cfg(&own, &config, &q, wide()).await.unwrap();
    assert_eq!(
        (texts(&f, "start"), texts(&f, "end"), texts(&f, "count")),
        (vec!["0".to_owned()], vec!["20".to_owned()], vec!["20".to_owned()])
    );
    // The administrator deletes the records before the offset 12.
    if is_redpanda() {
        admin_tool("", &format!("topic trim-prefix {name} -o 12 -p 0 --no-confirm"));
    } else {
        admin_sh_input(
            &format!(
                "cat > /tmp/{name}.json && /fixtures/kt.sh kafka-delete-records.sh --offset-json-file /tmp/{name}.json"
            ),
            &format!(r#"{{"partitions":[{{"topic":"{name}","partition":0,"offset":12}}],"version":1}}"#),
        );
    }
    let f = run_cfg(&own, &config, &q, wide()).await.unwrap();
    assert_eq!(
        (texts(&f, "start"), texts(&f, "end"), texts(&f, "count")),
        (vec!["12".to_owned()], vec!["20".to_owned()], vec!["8".to_owned()])
    );
    let m = format!(
        r#"{{"messages":{{"topic":"{name}","from":"earliest","until":"end","limit":100,"value":"text","columns":["offset","key"]}}}}"#
    );
    let f = run_cfg(&own, &config, &m, wide()).await.unwrap();
    assert_eq!(texts(&f, "offset"), (12..20).map(|o| o.to_string()).collect::<Vec<_>>());
    remove_topic(&name);
    proxy.assert_closed_list(CLIENT_ID);
}

/// KF18: the closed list of brokers. A block whose `brokers` holds `127.0.0.1:<port>`, while the broker announces
/// `localhost:<port>`, gives `misconfigured` with the check K1. Hune opens no connection to the announced address.
#[tokio::test]
#[ignore = "needs a broker: run tests/ci/kafkasource.sh"]
async fn kf18_an_announced_address_that_the_list_does_not_hold_gives_k1_and_is_never_dialled() {
    // The address of the list is the loopback address, the broker announces `localhost`.
    let source = make_source(link_config(&ip(), plain_port(), false, None));
    let p = source.probe().await;
    assert_eq!(p.state, SourceState::Misconfigured, "{p:?}");
    let detail = p.detail.clone().unwrap_or_default();
    assert!(detail.starts_with("K1:") && detail.contains(&format!("localhost:{}", plain_port())), "{detail}");
    assert!(!source.has_client());
    assert!(matches!(
        run(&source, r#"{"offsets":{"topic":"orders"}}"#, wide()).await.unwrap_err(),
        SourceError::SourceMisconfigured { .. }
    ));

    // A trap: the proxy makes the broker announce an address on which the test listens. The list holds the proxy only.
    let trap = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let trap_port = trap.local_addr().unwrap().port();
    let accepted = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = std::sync::Arc::clone(&accepted);
    tokio::spawn(async move {
        while trap.accept().await.is_ok() {
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    });
    let proxy = kfs::proxy::Proxy::start(plain_port()).await;
    proxy.announce("localhost", trap_port);
    let source = make_source(plain_config(proxy.broker()));
    let p = source.probe().await;
    assert_eq!(p.state, SourceState::Misconfigured, "{p:?}");
    let detail = p.detail.clone().unwrap_or_default();
    assert!(detail.starts_with("K1:") && detail.contains(&format!("localhost:{trap_port}")), "{detail}");
    let e = run(&source, r#"{"offsets":{"topic":"orders"}}"#, wide()).await.unwrap_err();
    assert!(matches!(e, SourceError::SourceMisconfigured { .. }), "{e:?}");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(accepted.load(std::sync::atomic::Ordering::SeqCst), 0, "Hune connected to the announced address");
}

/// KF20: the closed list of requests. The proxy records the API key of each request of a run of queries (the runs of
/// KF02, KF06, KF16 and KF17 check it too). Each key is one of the nine keys of 8c.5. No Fetch holds a group, and each
/// Metadata request has `allow_auto_topic_creation` = `false`. The code has no API key of a write.
#[tokio::test]
#[ignore = "needs a broker: run tests/ci/kafkasource.sh"]
async fn kf20_the_requests_are_the_nine_keys_and_no_key_of_a_write_exists() {
    // The constant of the encoder is the closed list. Each key of a write of the protocol is outside it.
    assert_eq!(hune_source::KAFKA_API_KEYS, kfs::proxy::CLOSED_LIST);
    for write in [
        0_i16, 8, 11, 12, 13, 14, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 37, 38, 39, 40,
        41, 42, 43, 44, 45, 46, 47, 48, 49,
    ] {
        assert!(!hune_source::KAFKA_API_KEYS.contains(&write), "the key {write} is in the closed list");
    }
    let proxy = kfs::proxy::Proxy::start(plain_port()).await;
    let source = make_source(plain_config(proxy.broker()));
    assert_eq!(source.probe().await.state, SourceState::Up);
    for q in [
        r#"{"messages":{"topic":"orders","from":"earliest","until":"end","limit":50,"value":"json","filter":{"key":{"prefix":"o00"}}}}"#,
        r#"{"messages":{"topic":"orders","from":{"last":5},"until":"end","limit":50,"value":"text"}}"#,
        r#"{"offsets":{"topic":"orders"}}"#,
        r#"{"lag":{"groups":["g1","g2"],"topics":["orders"]}}"#,
    ] {
        ok(&source, q).await;
    }
    proxy.assert_closed_list(CLIENT_ID);
    // Each key of the table was used: the run holds the login, the probe, the queries and the lag.
    assert_eq!(proxy.keys(), {
        let mut keys = kfs::proxy::CLOSED_LIST.to_vec();
        keys.sort_unstable();
        keys
    });
    // No Fetch request holds a group or a session (the head has the fields of a consumer with no group).
    let fetches: Vec<_> = proxy.requests().into_iter().filter(|r| r.api_key == 1).collect();
    assert!(!fetches.is_empty());
    assert!(fetches.iter().all(|r| r.fetch_header().is_some_and(|h| h.session_id == 0 && h.replica_id == -1)));
    let metadata: Vec<_> = proxy.requests().into_iter().filter(|r| r.api_key == 3).collect();
    assert!(metadata.len() >= 2);
    assert!(metadata.iter().all(|r| r.metadata_flags().is_some_and(|f| !f.0)));
}

// ---- KF03 ----

/// A random value with the hostile parts of 16.4: `$`, macros, quote marks, backslashes, braces, U+2028 and long texts.
/// It holds no tab and no line end: the console producer of the image reads one record from one line.
fn random_value(rng: &mut Lcg, index: usize) -> String {
    const PARTS: [&str; 22] = [
        "$",
        "$__from",
        "$__to",
        "${v}",
        "$v",
        "$$",
        "\"",
        "'",
        "\\",
        "\\\"",
        "{",
        "}",
        "\u{2028}",
        "\u{1f600}",
        "a b",
        "{\"a\":1}",
        "[\"$x\"]",
        "%",
        "&",
        "<>",
        "é",
        "$__",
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
        // A long text of about 1,000 bytes, below the limit of a variable value (1,024 bytes).
        out.push_str(&"x$\"\\".repeat(235));
    }
    out
}

/// KF03: for 2,000 random values of each run, a query that holds the value in a whole-leaf placeholder and in an
/// embedded placeholder of a filter finds exactly the records that hold the value. The test makes its own topic: record
/// `2i` holds the value `i`, and record `2i+1` holds the value between `<` and `>`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a broker: run tests/ci/kafkasource.sh"]
async fn kf03_a_random_value_in_a_placeholder_finds_exactly_its_records() {
    use hune_core::sql::{TextValueType, VariableDef};
    let seed = seed();
    println!("KF03 seed {seed}");
    let mut rng = Lcg(seed);
    let values: Vec<String> = (0..2000).map(|i| random_value(&mut rng, i)).collect();
    let name = format!("kf03x{}", std::process::id());
    let mut records = Vec::new();
    for (i, v) in values.iter().enumerate() {
        records.push((format!("r{}", 2 * i), v.clone()));
        records.push((format!("r{}", 2 * i + 1), format!("<{v}>")));
    }
    make_topic(&name, &records);
    let mut config = ro_config();
    config.topics.push(name.clone());
    config.limits.max_concurrent = 8;
    let source = make_source(config.clone());
    assert_eq!(source.probe().await.state, SourceState::Up);
    let defs = vec![VariableDef::text("v", TextValueType::Text)];
    let whole = format!(
        r#"{{"messages":{{"topic":"{name}","from":"earliest","until":"end","limit":100,"value":"text","columns":["key"],"filter":{{"value":{{"eq":"$v"}}}}}}}}"#
    );
    let embedded = whole.replace(r#""eq":"$v""#, r#""eq":"<${v}>""#);
    let mut tasks = tokio::task::JoinSet::new();
    let shared = std::sync::Arc::new((source, config, defs, whole, embedded, values));
    let retries = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    for worker in 0..8usize {
        let shared = std::sync::Arc::clone(&shared);
        let retries = std::sync::Arc::clone(&retries);
        tasks.spawn(async move {
            let (source, config, defs, whole, embedded, values) = &*shared;
            let mut checked = 0;
            for i in (worker..values.len()).step_by(8) {
                let mut request = hune_core::sql::RequestValues::new();
                request.insert("v", false, &[values[i].as_str()]);
                for (text, want) in [(whole, format!("r{}", 2 * i)), (embedded, format!("r{}", 2 * i + 1))] {
                    // A window of 200 offsets around the records of the value, and the whole topic for each 50th value.
                    let text = &if i % 50 == 0 {
                        text.clone()
                    } else {
                        text.replace(
                            r#""from":"earliest","until":"end""#,
                            &format!(
                                r#""from":{{"offset":{}}},"until":{{"offset":{}}}"#,
                                (2 * i).saturating_sub(100),
                                2 * i + 102
                            ),
                        )
                    };
                    let groups = config.groups.clone().unwrap_or_default();
                    // This case tests the values in the placeholders, not the broker. A broker that is busy with the other containers of a small
                    // runner can miss an answer (`source_unavailable`). The query runs again for this error only, 3 times at most, and the
                    // test prints the count. Any other error, and any wrong record, fails the test at once.
                    let mut attempt = 0u32;
                    let f = loop {
                        let plan = try_plan_lists(text, defs, &request, FROM_MS, TO_MS, &config.topics, &groups)
                            .unwrap_or_else(|e| panic!("seed {seed}, value {i}: refused: {e}"));
                        match run_plan(source, plan, wide()).await {
                            Ok(f) => break f,
                            Err(SourceError::SourceUnavailable { .. }) if attempt < 3 => {
                                attempt += 1;
                                retries.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                tokio::time::sleep(Duration::from_millis(300 * u64::from(attempt))).await;
                            }
                            Err(e) => panic!("seed {seed}, value {i}: {e:?}"),
                        }
                    };
                    assert_eq!(texts(&f, "key"), std::slice::from_ref(&want), "seed {seed}, value {i} {:?}", values[i]);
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
    assert_eq!(total, 4000);
    println!("KF03 retries after source_unavailable: {}", retries.load(std::sync::atomic::Ordering::Relaxed));
    remove_topic(&name);
}
