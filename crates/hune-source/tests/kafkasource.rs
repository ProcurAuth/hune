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
}
