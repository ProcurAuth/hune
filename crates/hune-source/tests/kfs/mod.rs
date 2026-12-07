// SPDX-License-Identifier: MIT OR Apache-2.0
//! Helpers of the container tests of the Kafka source (16.9c).
//!
//! The script `tests/ci/kafkasource.sh` starts one Apache Kafka broker and one Redpanda broker on 127.0.0.1, applies
//! the fixture, and sets the variables `HUNE_TEST_KFS_*` for one broker at a time. The tests that need a broker are
//! `#[ignore]`: a plain `cargo test` skips them. Tests are not product code: they can read the environment, the
//! clock and the file system, and they can run `docker`.
#![allow(dead_code)]

pub mod proxy;

use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::Duration;

use hune_core::frame::Frame;
use hune_core::ids::SourceId;
use hune_core::kafka::{KafkaExpandError, KafkaExpandRequest, KafkaPlan, prepare};
use hune_core::sql::{RequestValues, ResolvedValues, VariableDef, check_time_range, resolve_values};
use hune_source::{
    EffectiveLimits, KafkaBroker, KafkaConnectOptions, KafkaIsolation, KafkaSaslMechanism, KafkaSource,
    KafkaSourceConfig, KafkaTlsMode, LogComment, LogKind, PreparedQuery, QueryCtx, QueryKind, QueueWait,
    ResultMemoryBudget, SourceError, SubjectId, Uuid, WireClient,
};

pub const REASON: &str = "needs a broker: run tests/ci/kafkasource.sh";

pub fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set: {REASON}"))
}

/// `kafka` or `redpanda`.
pub fn broker_kind() -> String {
    env("HUNE_TEST_KFS_BROKER")
}

pub fn is_redpanda() -> bool {
    broker_kind() == "redpanda"
}

pub fn host() -> String {
    env("HUNE_TEST_KFS_HOST")
}

pub fn ip() -> String {
    env("HUNE_TEST_KFS_IP")
}

pub fn port_of(name: &str) -> u16 {
    env(name).parse().unwrap_or_else(|_| panic!("{name} is a port"))
}

pub fn tls_port() -> u16 {
    port_of("HUNE_TEST_KFS_TLS_PORT")
}

pub fn plain_port() -> u16 {
    port_of("HUNE_TEST_KFS_PLAIN_PORT")
}

pub fn ca_file() -> String {
    env("HUNE_TEST_KFS_CA_FILE")
}

pub fn ca_pem() -> Vec<u8> {
    let f = ca_file();
    std::fs::read(&f).unwrap_or_else(|e| panic!("{f}: {e}"))
}

pub fn wrong_ca_pem() -> Vec<u8> {
    let f = env("HUNE_TEST_KFS_WRONG_CA_FILE");
    std::fs::read(&f).unwrap_or_else(|e| panic!("{f}: {e}"))
}

/// The folder of the test certificates.
pub fn tls_dir() -> PathBuf {
    PathBuf::from(ca_file()).parent().expect("the CA file has a folder").to_path_buf()
}

/// The mechanisms of `hune_ro` on this broker.
pub fn ro_mechanisms() -> Vec<KafkaSaslMechanism> {
    env("HUNE_TEST_KFS_RO_MECHANISMS").split_whitespace().map(mechanism).collect()
}

pub fn mechanism(name: &str) -> KafkaSaslMechanism {
    match name {
        "plain" => KafkaSaslMechanism::Plain,
        "scram-sha-256" => KafkaSaslMechanism::ScramSha256,
        "scram-sha-512" => KafkaSaslMechanism::ScramSha512,
        other => panic!("the mechanism {other} is not known"),
    }
}

/// The deviant users: `(user, check)`.
pub fn bad_users() -> Vec<(String, String)> {
    env("HUNE_TEST_KFS_BAD_USERS")
        .split_whitespace()
        .map(|p| {
            let (u, c) = p.split_once(':').expect("user:check");
            (u.to_owned(), c.to_owned())
        })
        .collect()
}

/// The topics of the key `topics`: each topic except `secret`.
pub fn topics() -> Vec<String> {
    env("HUNE_TEST_KFS_TOPICS").split_whitespace().map(str::to_owned).collect()
}

pub fn groups() -> Vec<String> {
    env("HUNE_TEST_KFS_GROUPS").split_whitespace().map(str::to_owned).collect()
}

pub const CLIENT_ID: &str = "hune-kfs-test";

/// The address of the listener with TLS, by the name of the certificate.
pub fn tls_broker() -> KafkaBroker {
    KafkaBroker { host: host(), port: tls_port() }
}

/// The address of the listener with no TLS.
pub fn plain_broker() -> KafkaBroker {
    KafkaBroker { host: host(), port: plain_port() }
}

/// The settings of a block for a user on the listener with TLS.
pub fn config_for(user: &str, password: &str, mech: KafkaSaslMechanism) -> KafkaSourceConfig {
    KafkaSourceConfig {
        id: SourceId::parse("kfs").expect("id"),
        label: "Test".to_owned(),
        brokers: vec![tls_broker()],
        tls_mode: KafkaTlsMode::VerifyFull,
        tls_ca_pem: Some(ca_pem()),
        sasl_mechanism: mech,
        user: Some(user.to_owned()),
        password: Some(password.to_owned()),
        client_id: CLIENT_ID.to_owned(),
        topics: topics(),
        groups: Some(groups()),
        isolation: KafkaIsolation::ReadCommitted,
        max_scan_offsets: 1_000_000,
        max_fetch_bytes: 268_435_456,
        max_batch_bytes: 8_388_608,
        max_partitions: 256,
        limits: hune_source::SourceLimits {
            connect_timeout: Duration::from_secs(5),
            max_execution_time: Duration::from_secs(60),
            max_result_rows: 100_000,
            max_result_bytes: 33_554_432,
            max_concurrent: 8,
            queue_wait: Duration::from_secs(10),
            max_concurrent_per_subject: None,
        },
    }
}

/// The settings of `hune_ro` on the listener with TLS, with SCRAM-SHA-512.
pub fn ro_config() -> KafkaSourceConfig {
    config_for(&env("HUNE_TEST_KFS_RO_USER"), &env("HUNE_TEST_KFS_RO_PASSWORD"), KafkaSaslMechanism::ScramSha512)
}

/// The settings of `hune_ro` on a listener with no TLS at `broker` (a proxy), with SCRAM-SHA-512.
pub fn plain_config(broker: KafkaBroker) -> KafkaSourceConfig {
    let mut c = ro_config();
    c.brokers = vec![broker];
    c.tls_mode = KafkaTlsMode::Disable;
    c.tls_ca_pem = None;
    c
}

pub fn make_source(config: KafkaSourceConfig) -> KafkaSource {
    KafkaSource::new(config, ResultMemoryBudget::new(1 << 32)).expect("the source builds")
}

pub fn limits(rows: u64, bytes: u64, secs: u64) -> EffectiveLimits {
    EffectiveLimits {
        max_execution_time: Duration::from_secs(secs),
        max_result_rows: rows,
        max_result_bytes: bytes,
        max_query_size: 0,
        rows_from_ceiling: false,
        time_from_ceiling: false,
    }
}

/// The limits of an ordinary query.
pub fn wide() -> EffectiveLimits {
    limits(100_000, 33_554_432, 60)
}

pub fn ctx() -> QueryCtx {
    QueryCtx {
        kind: QueryKind::Panel,
        query_id: Uuid::now_v7(),
        log_comment: LogComment {
            kind: LogKind::Panel,
            uid: Some("events".to_owned()),
            folder: None,
            panel: Some(1),
            query_ref: None,
            lookup: false,
            variable: None,
            request_id: Some("r-kfs".to_owned()),
            subject: Some("user:alice".to_owned()),
        },
        subject: SubjectId::new("user:alice"),
        traceparent: None,
        queue_wait: QueueWait::new(),
        keep_memory: None,
    }
}

/// An instant of the time range of the page for the macros: 2026-01-01 and one hour after.
pub const FROM_MS: i64 = 1_767_225_600_000;
pub const TO_MS: i64 = 1_767_229_200_000;

/// Expands the text of a query (7.46) for the range of the page.
pub fn plan(text: &str) -> KafkaPlan {
    plan_range(text, FROM_MS, TO_MS)
}

pub fn plan_range(text: &str, from_ms: i64, to_ms: i64) -> KafkaPlan {
    try_plan(text, &[], &RequestValues::new(), from_ms, to_ms)
        .unwrap_or_else(|e| panic!("the query is refused: {e}: {text}"))
}

/// Expands a text with the variables and the request values of a call.
pub fn try_plan(
    text: &str,
    defs: &[VariableDef],
    request: &RequestValues,
    from_ms: i64,
    to_ms: i64,
) -> Result<KafkaPlan, KafkaExpandError> {
    try_plan_lists(text, defs, request, from_ms, to_ms, &topics(), &groups())
}

/// Expands a text against given lists of topics and groups.
pub fn try_plan_lists(
    text: &str,
    defs: &[VariableDef],
    request: &RequestValues,
    from_ms: i64,
    to_ms: i64,
    topics: &[String],
    groups: &[String],
) -> Result<KafkaPlan, KafkaExpandError> {
    let values: ResolvedValues = resolve_values(defs, request).expect("the values of the request");
    let range = check_time_range(from_ms, to_ms).expect("range");
    prepare(&[text], &KafkaExpandRequest { values: &values, range, topics, groups: Some(groups) })
}

/// Expands a text against the lists of a block.
pub fn plan_for(text: &str, config: &KafkaSourceConfig) -> KafkaPlan {
    let groups = config.groups.clone().unwrap_or_default();
    try_plan_lists(text, &[], &RequestValues::new(), FROM_MS, TO_MS, &config.topics, &groups)
        .unwrap_or_else(|e| panic!("the query is refused: {e}: {text}"))
}

/// Runs a text against the lists of a block.
pub async fn run_cfg(
    source: &KafkaSource,
    config: &KafkaSourceConfig,
    text: &str,
    limits: EffectiveLimits,
) -> Result<Frame, SourceError> {
    source.query(PreparedQuery::KafkaQuery { plan: plan_for(text, config) }, limits, ctx()).await
}

pub async fn run(source: &KafkaSource, text: &str, limits: EffectiveLimits) -> Result<Frame, SourceError> {
    source.query(PreparedQuery::KafkaQuery { plan: plan(text) }, limits, ctx()).await
}

pub async fn run_plan(source: &KafkaSource, plan: KafkaPlan, limits: EffectiveLimits) -> Result<Frame, SourceError> {
    source.query(PreparedQuery::KafkaQuery { plan }, limits, ctx()).await
}

/// Runs a text and gives the frame, or panics with the error.
pub async fn ok(source: &KafkaSource, text: &str) -> Frame {
    run(source, text, wide()).await.unwrap_or_else(|e| panic!("{text}: {e:?}"))
}

/// The JSON of a frame (7.16).
pub fn json(frame: &Frame) -> serde_json::Value {
    let mut text = String::new();
    frame.write_json(&mut text);
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("the frame is not JSON: {e}: {text}"))
}

/// The names of the columns of a frame.
pub fn columns(frame: &Frame) -> Vec<String> {
    json(frame)["columns"]
        .as_array()
        .expect("columns")
        .iter()
        .map(|c| c["name"].as_str().expect("name").to_owned())
        .collect()
}

/// The number of rows of a frame.
pub fn rows(frame: &Frame) -> usize {
    let doc = json(frame);
    doc["values"].as_array().expect("values").first().map_or(0, |c| c.as_array().expect("column").len())
}

/// One column of a frame as JSON values.
pub fn column(frame: &Frame, name: &str) -> Vec<serde_json::Value> {
    let doc = json(frame);
    let index = doc["columns"]
        .as_array()
        .expect("columns")
        .iter()
        .position(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no column {name}: {doc}"));
    doc["values"][index].as_array().expect("column").clone()
}

/// A column as texts (each value is a string).
pub fn texts(frame: &Frame, name: &str) -> Vec<String> {
    column(frame, name).iter().map(|v| v.as_str().unwrap_or_else(|| panic!("{v} is not a string")).to_owned()).collect()
}

pub fn column_type(frame: &Frame, name: &str) -> String {
    let doc = json(frame);
    doc["columns"]
        .as_array()
        .expect("columns")
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no column {name}: {doc}"))["type"]
        .as_str()
        .expect("type text")
        .to_owned()
}

/// The frame without the column `time`, as `{"columns": [...], "values": [...]}`: the form of a golden file.
pub fn golden_form(frame: &Frame, drop: &[&str]) -> serde_json::Value {
    let doc = json(frame);
    let cols = doc["columns"].as_array().expect("columns");
    let mut out_cols = Vec::new();
    let mut out_vals = Vec::new();
    for (i, c) in cols.iter().enumerate() {
        let name = c["name"].as_str().expect("name");
        if drop.contains(&name) {
            continue;
        }
        out_cols.push(serde_json::json!({"name": name, "type": c["type"]}));
        out_vals.push(doc["values"][i].clone());
    }
    serde_json::json!({"columns": out_cols, "values": out_vals})
}

/// The kind and the code of an error, as the API gives them: `(code, extra)`.
pub fn api_code(e: &SourceError) -> String {
    format!("{e:?}").split(|c: char| !c.is_alphanumeric()).next().unwrap_or("").to_owned()
}

// ---- the plain tools of the image, as the administrator ----

fn docker_bin() -> String {
    env("HUNE_TEST_KFS_DOCKER")
}

pub fn container() -> String {
    env("HUNE_TEST_KFS_CONTAINER")
}

pub fn tools_container() -> String {
    env("HUNE_TEST_KFS_TOOLS_CONTAINER")
}

/// Runs a shell text in the container of the broker as the administrator. The scripts `/fixtures/kt.sh` (Apache
/// Kafka) and `/fixtures/rp.sh` (Redpanda) add the login. The password goes in the environment of the process.
/// The output is the standard output and the standard error.
pub fn admin_sh(script: &str) -> Output {
    Command::new(docker_bin())
        .env("KFS_PLAIN_PORT", plain_port().to_string())
        .env("KFS_ADMIN_PASSWORD", env("HUNE_TEST_KFS_ADMIN_PASSWORD"))
        .args([
            "exec",
            "-i",
            "-e",
            "KFS_PLAIN_PORT",
            "-e",
            "KFS_ADMIN_PASSWORD",
            &container(),
            "timeout",
            "120",
            "sh",
            "-c",
            script,
        ])
        .output()
        .expect("docker runs")
}

/// Runs a tool as the administrator: `kt` is the text for Apache Kafka after `/fixtures/kt.sh`, `rp` the text for
/// Redpanda after `/fixtures/rp.sh`. It gives the output and fails the test on a bad exit code.
pub fn admin_tool(kt: &str, rp: &str) -> String {
    let script = if is_redpanda() { format!("/fixtures/rp.sh {rp}") } else { format!("/fixtures/kt.sh {kt}") };
    let out = admin_sh(&script);
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "{script}\n{text}");
    text
}

/// Runs a shell text in the container of the broker as the administrator, with the input on its standard input.
pub fn admin_sh_input(script: &str, input: &str) -> String {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = Command::new(docker_bin())
        .env("KFS_PLAIN_PORT", plain_port().to_string())
        .env("KFS_ADMIN_PASSWORD", env("HUNE_TEST_KFS_ADMIN_PASSWORD"))
        .args([
            "exec",
            "-i",
            "-e",
            "KFS_PLAIN_PORT",
            "-e",
            "KFS_ADMIN_PASSWORD",
            &container(),
            "timeout",
            "300",
            "sh",
            "-c",
            script,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("docker runs");
    child.stdin.take().expect("stdin").write_all(input.as_bytes()).expect("write");
    let out = child.wait_with_output().expect("wait");
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "{script}\n{text}");
    text
}

/// The names of the groups of the broker, as the administrator sees them.
pub fn admin_groups() -> Vec<String> {
    let text = admin_tool("kafka-consumer-groups.sh --list", "group list");
    let mut names: Vec<String> = if is_redpanda() {
        text.lines().skip(1).filter_map(|l| l.split_whitespace().nth(1)).map(str::to_owned).collect()
    } else {
        text.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect()
    };
    names.sort();
    names
}

/// The text of the description of each group with its members, as the administrator sees it.
pub fn admin_group_members() -> String {
    let mut all = String::new();
    for g in admin_groups() {
        all.push_str(&admin_tool(
            &format!("kafka-consumer-groups.sh --describe --group {g} --members --verbose"),
            &format!("group describe {g}"),
        ));
    }
    all
}

// ---- the client of the administrator (reads only) ----

fn admin_options() -> KafkaConnectOptions {
    KafkaConnectOptions {
        brokers: vec![plain_broker()],
        tls_mode: KafkaTlsMode::Disable,
        tls_ca_pem: None,
        sasl_mechanism: KafkaSaslMechanism::ScramSha512,
        user: Some(env("HUNE_TEST_KFS_ADMIN_USER")),
        password: Some(env("HUNE_TEST_KFS_ADMIN_PASSWORD")),
        client_id: "kfs-admin-read".to_owned(),
        isolation: KafkaIsolation::ReadUncommitted,
        max_idle: 2,
        connect_timeout: Duration::from_secs(5),
    }
}

/// The offsets that the administrator reads: the start and the end of each partition of a topic.
pub async fn admin_offsets(topic: &str) -> Vec<(i32, i64, i64)> {
    use hune_source::{KafkaClient, KafkaListOffsetsPartition, KafkaListOffsetsRequest};
    let client = WireClient::connect(admin_options()).await.expect("the administrator logs in");
    let md = client.metadata(&[topic.to_owned()], false).await.expect("metadata");
    let mut out = Vec::new();
    for p in &md.topics[0].partitions {
        let leader = md.broker_of(p.leader).expect("a leader");
        let one = |timestamp: i64| KafkaListOffsetsRequest {
            partitions: vec![KafkaListOffsetsPartition { topic: topic.to_owned(), partition: p.index, timestamp }],
        };
        let start = client.list_offsets(leader, one(-2)).await.expect("start").topics[0].1[0].offset;
        let end = client.list_offsets(leader, one(-1)).await.expect("end").topics[0].1[0].offset;
        out.push((p.index, start, end));
    }
    out.sort_unstable();
    out
}

/// The committed offsets of a group on a topic, as the administrator reads them: `(partition, offset)`, with -1
/// for no commit.
pub async fn admin_committed(group: &str, topic: &str) -> Vec<(i32, i64)> {
    use hune_source::KafkaClient;
    let client = WireClient::connect(admin_options()).await.expect("the administrator logs in");
    let md = client.metadata(&[topic.to_owned()], false).await.expect("metadata");
    let partitions: Vec<i32> = md.topics[0].partitions.iter().map(|p| p.index).collect();
    let coordinator = client.find_coordinator(group).await.expect("coordinator");
    let answer =
        client.offset_fetch(coordinator, group, &[(topic.to_owned(), partitions)]).await.expect("offset_fetch");
    let mut out: Vec<(i32, i64)> = answer.topics[0].1.iter().map(|c| (c.partition, c.committed_offset)).collect();
    out.sort_unstable();
    out
}

/// The `docker` command with its arguments. It gives true when the command succeeds.
pub fn docker(args: &[&str]) -> bool {
    Command::new(docker_bin()).args(args).status().expect("docker runs").success()
}

/// A small pseudo-random generator for the tests (no `rand` crate). The sequence is the same for a seed.
pub struct Lcg(pub u64);

impl Lcg {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }

    pub fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next()).unwrap_or(0) % n.max(1)
    }
}

/// A seed from the clock, so each run has other values. The test prints it.
pub fn seed() -> u64 {
    if let Ok(s) = std::env::var("HUNE_TEST_SEED") {
        return s.parse().expect("HUNE_TEST_SEED is a number");
    }
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("clock").as_nanos() as u64
}
