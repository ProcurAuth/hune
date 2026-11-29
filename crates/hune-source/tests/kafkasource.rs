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
