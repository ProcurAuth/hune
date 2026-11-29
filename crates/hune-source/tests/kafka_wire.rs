// SPDX-License-Identifier: MIT OR Apache-2.0
//! A smoke test of the Kafka wire client against a real broker (Apache Kafka or Redpanda), with no login
//! and no TLS. The tests are ignored: they need a broker that the caller starts.
//!
//! The variables of the test (the program of Hune reads none of them):
//!
//! - `HUNE_TEST_KFB_BROKER`: the address `host:port` of the broker. The broker MUST announce the same address.
//! - `HUNE_TEST_KFB_TOPIC`: a topic with the records `value-0`, `value-1` and so on, in one or more partitions.
//! - `HUNE_TEST_KFB_COUNT`: the number of records of the topic.
//! - `HUNE_TEST_KFB_CODEC_TOPICS`: optional, topics with 10 records `value-0` to `value-9`, one for each codec.
//! - `HUNE_TEST_KFB_GROUP`: optional, a group with commits on the topic.
//!
//! Run: `cargo test -p hune-source --features kafka-codecs --test kafka_wire -- --ignored --nocapture`.

use std::time::Duration;

use hune_source::{
    KafkaApiVersionsAnswer, KafkaBroker, KafkaBrokerId, KafkaClient, KafkaConnectOptions, KafkaFetchCaps,
    KafkaFetchPartition, KafkaFetchRequest, KafkaIsolation, KafkaListOffsetsPartition, KafkaListOffsetsRequest,
    KafkaPartitionData, KafkaSaslMechanism, KafkaTlsMode, WireClient,
    kafka_batch::{DecodeParams, PartitionDecoder},
    kafka_probe,
};

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn options(broker: &str, isolation: KafkaIsolation) -> KafkaConnectOptions {
    let (host, port) = broker.rsplit_once(':').expect("host:port");
    KafkaConnectOptions {
        brokers: vec![KafkaBroker { host: host.to_owned(), port: port.parse().expect("port") }],
        tls_mode: KafkaTlsMode::Disable,
        tls_ca_pem: None,
        sasl_mechanism: KafkaSaslMechanism::None,
        user: None,
        password: None,
        client_id: "hune-wire-smoke".to_owned(),
        isolation,
        max_idle: 2,
        connect_timeout: Duration::from_secs(5),
    }
}

async fn read_topic(client: &WireClient, topic: &str) -> Vec<(i32, i64, Option<String>, Option<String>, usize)> {
    let md = client.metadata(&[topic.to_owned()], true).await.expect("metadata");
    let t = &md.topics[0];
    assert_eq!(t.error_code, 0, "topic error");
    let mut out = Vec::new();
    for p in &t.partitions {
        assert!(p.leader >= 0, "no leader");
        let broker = md.broker_of(p.leader).expect("the leader is on the list");
        let one = |timestamp: i64| KafkaListOffsetsRequest {
            partitions: vec![KafkaListOffsetsPartition { topic: topic.to_owned(), partition: p.index, timestamp }],
        };
        let start = client.list_offsets(broker, one(-2)).await.expect("list_offsets").topics[0].1[0].offset;
        let end = client.list_offsets(broker, one(-1)).await.expect("list_offsets").topics[0].1[0].offset;
        println!("partition {} start {start} end {end}", p.index);
        let mut next = start;
        while next < end {
            let caps = KafkaFetchCaps { max_answer_bytes: (1 << 20) + 65_536 };
            let req = KafkaFetchRequest {
                max_bytes: 1 << 20,
                partitions: vec![KafkaFetchPartition {
                    topic: topic.to_owned(),
                    partition: p.index,
                    fetch_offset: next,
                    max_bytes: 1 << 20,
                }],
            };
            let answer = client.fetch(broker, req, caps).await.expect("fetch");
            let part = &answer.partitions[0];
            assert_eq!(part.error_code, 0);
            // The plan reads the batches one at a time. The test does the same.
            let KafkaPartitionData::Raw(raw) = &part.data else { panic!("the client gives the record bytes") };
            let params = DecodeParams {
                partition: p.index,
                fetch_offset: raw.fetch_offset,
                isolation: raw.isolation,
                aborted: &raw.aborted,
                max_batch_bytes: 1 << 20,
            };
            let mut decoder = PartitionDecoder::new(&raw.bytes, params);
            let mut budget = 1u64 << 28;
            let mut count = 0;
            while let Some(mut batch) = decoder.next_batch(&mut budget).expect("decode") {
                while let Some(r) = batch.next_record().expect("decode") {
                    count += 1;
                    out.push((
                        r.partition,
                        r.offset,
                        r.key.as_ref().map(|k| String::from_utf8_lossy(k).into_owned()),
                        r.value.as_ref().map(|v| String::from_utf8_lossy(v).into_owned()),
                        r.headers.len(),
                    ));
                }
            }
            println!(
                "fetch: {count} records, answer {} bytes, decompressed {} bytes, peak {} bytes",
                answer.answer_bytes,
                decoder.decoded_bytes(),
                decoder.peak_record_bytes()
            );
            let moved = decoder.next_offset().expect("the answer holds a batch");
            assert!(moved > next, "the next offset does not move");
            next = moved;
        }
    }
    out
}

#[tokio::test]
#[ignore = "needs a broker: see the header of this file"]
async fn a_real_broker_answers_the_nine_requests_and_the_records_decode() {
    let broker = env("HUNE_TEST_KFB_BROKER").expect("HUNE_TEST_KFB_BROKER");
    let topic = env("HUNE_TEST_KFB_TOPIC").expect("HUNE_TEST_KFB_TOPIC");
    let count: usize = env("HUNE_TEST_KFB_COUNT").expect("HUNE_TEST_KFB_COUNT").parse().unwrap();
    let client = WireClient::connect(options(&broker, KafkaIsolation::ReadCommitted)).await.unwrap();

    // ApiVersions and K0.
    let versions: KafkaApiVersionsAnswer = client.api_versions().await.expect("api_versions");
    for r in &versions.apis {
        if hune_source::kafka_wire::ApiKey::from_code(r.key).is_some() {
            println!("api {} {}..{}", r.key, r.min, r.max);
        }
    }
    kafka_probe::check_k0(&versions).expect("K0");

    // Metadata: K1, and the sets of operations as the broker gives them.
    let md = client.metadata(std::slice::from_ref(&topic), true).await.expect("metadata");
    kafka_probe::check_k1(&md).expect("K1");
    println!(
        "topic ops {:#x}, cluster ops {:#x}",
        md.topics[0].authorized_operations, md.cluster_authorized_operations
    );

    // ListOffsets and Fetch: all records of the topic.
    let rows = read_topic(&client, &topic).await;
    assert_eq!(rows.len(), count);
    for (partition, offset, _key, value, _headers) in &rows {
        assert!(value.as_deref().is_some_and(|v| v.starts_with("value-")), "p{partition} o{offset}: {value:?}");
    }
    println!("first row {:?}", rows[0]);

    // Both isolation levels give the same rows for a topic with no transaction.
    let uncommitted = WireClient::connect(options(&broker, KafkaIsolation::ReadUncommitted)).await.unwrap();
    assert_eq!(read_topic(&uncommitted, &topic).await.len(), count);

    // The codecs.
    if let Some(list) = env("HUNE_TEST_KFB_CODEC_TOPICS") {
        for t in list.split(',') {
            let rows = read_topic(&client, t).await;
            let mut values: Vec<String> = rows.into_iter().filter_map(|r| r.3).collect();
            values.sort();
            let mut want: Vec<String> = (0..10).map(|i| format!("value-{i}")).collect();
            want.sort();
            assert_eq!(values, want, "codec topic {t}");
            println!("codec topic {t}: 10 records");
        }
    }

    // Lag: FindCoordinator and OffsetFetch, with no join of the group.
    if let Some(group) = env("HUNE_TEST_KFB_GROUP") {
        let coordinator: KafkaBrokerId = client.find_coordinator(&group).await.expect("find_coordinator");
        let partitions: Vec<i32> = md.topics[0].partitions.iter().map(|p| p.index).collect();
        let committed =
            client.offset_fetch(coordinator, &group, &[(topic.clone(), partitions)]).await.expect("offset_fetch");
        println!("committed {:?}", committed.topics);
        let groups = client.describe_groups(std::slice::from_ref(&group)).await.expect("describe_groups");
        println!("group ops {:#x}", groups[0].authorized_operations);
    }
}
