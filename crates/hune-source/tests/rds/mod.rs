// SPDX-License-Identifier: MIT OR Apache-2.0
//! Helpers of the container tests of the Redis source (16.9r).
//!
//! The script `tests/ci/redissource.sh` starts one Redis, one Valkey and one KeyDB server on 127.0.0.1, applies the
//! fixture of `tests/fixtures/redis-source/`, and sets the variables `HUNE_TEST_RDS_*` for one server at a time. The
//! tests that need a server are `#[ignore]`: a plain `cargo test` skips them. Tests are not product code: they can
//! read the environment, the clock and the file system, and they can run `docker`.
//!
//! The administrator of the fixture (the user `default`) runs the client of the image in the container. Its password
//! goes in the variable `REDISCLI_AUTH` of `docker exec`, never in an argument.
#![allow(dead_code)]

pub mod proxy;

use std::collections::BTreeMap;
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::time::Duration;

use hune_core::frame::Frame;
use hune_core::ids::SourceId;
use hune_core::redis::{
    KeyLists, KeyPattern, PatternUse, RedisExpandError, RedisExpandRequest, RedisPrepared, prepare,
};
use hune_core::sql::{RequestValues, VariableDef, resolve_values};
use hune_source::{
    EffectiveLimits, LogComment, LogKind, PreparedQuery, QueryCtx, QueryKind, QueueWait, RedisAccountCheck,
    RedisSource, RedisSourceConfig, RedisTlsMode, ResultMemoryBudget, SourceError, SubjectId, Uuid,
};
use tokio::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};

pub const REASON: &str = "needs a server: run tests/ci/redissource.sh";

pub fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set: {REASON}"))
}

/// `redis`, `valkey` or `keydb`.
pub fn server() -> String {
    env("HUNE_TEST_RDS_SERVER")
}

pub fn is_keydb() -> bool {
    server() == "keydb"
}

/// The name of the certificate: `localhost`.
pub fn host() -> String {
    env("HUNE_TEST_RDS_HOST")
}

/// `127.0.0.1`: the certificate does not hold this name.
pub fn ip() -> String {
    env("HUNE_TEST_RDS_IP")
}

fn port_of(name: &str) -> u16 {
    env(name).parse().unwrap_or_else(|_| panic!("{name} is a port"))
}

pub fn tls_port() -> u16 {
    port_of("HUNE_TEST_RDS_TLS_PORT")
}

pub fn plain_port() -> u16 {
    port_of("HUNE_TEST_RDS_PLAIN_PORT")
}

pub fn ca_file() -> String {
    env("HUNE_TEST_RDS_CA_FILE")
}

pub fn ca_pem() -> Vec<u8> {
    let f = ca_file();
    std::fs::read(&f).unwrap_or_else(|e| panic!("{f}: {e}"))
}

pub fn wrong_ca_pem() -> Vec<u8> {
    let f = env("HUNE_TEST_RDS_WRONG_CA_FILE");
    std::fs::read(&f).unwrap_or_else(|e| panic!("{f}: {e}"))
}

pub fn ro_user() -> String {
    env("HUNE_TEST_RDS_RO_USER")
}

pub fn ro_password() -> String {
    env("HUNE_TEST_RDS_RO_PASSWORD")
}

pub fn bad_password() -> String {
    env("HUNE_TEST_RDS_BAD_PASSWORD")
}

/// The deviant users and the number of the first rule of R1 that each one breaks on this server.
pub fn bad_users() -> Vec<(String, u8)> {
    env("HUNE_TEST_RDS_BAD_USERS")
        .split_whitespace()
        .map(|p| {
            let (u, r) = p.split_once(':').expect("user:rule");
            (u.to_owned(), r.parse().expect("the rule is a number"))
        })
        .collect()
}

/// The users whose rule `%RW~` ACL GETUSER shows as `~`: check R1 cannot see it (8f.16).
pub fn blind_users() -> Vec<String> {
    env("HUNE_TEST_RDS_BLIND_USERS").split_whitespace().map(str::to_owned).collect()
}

/// The patterns of the key `keys` of the tests: exactly the key patterns of `hune_ro`.
pub fn keys() -> Vec<String> {
    env("HUNE_TEST_RDS_KEYS").split_whitespace().map(str::to_owned).collect()
}

/// The patterns of the key `redact` of the tests.
pub fn redact() -> Vec<String> {
    env("HUNE_TEST_RDS_REDACT").split_whitespace().map(str::to_owned).collect()
}

/// The keys of each pattern of the fixture, for example `app` -> 22.
pub fn counts() -> BTreeMap<String, u64> {
    env("HUNE_TEST_RDS_COUNTS")
        .split_whitespace()
        .map(|p| {
            let (k, v) = p.split_once('=').expect("name=count");
            (k.to_owned(), v.parse().expect("a count"))
        })
        .collect()
}

pub fn count_of(prefix: &str) -> u64 {
    *counts().get(prefix).unwrap_or_else(|| panic!("no count for {prefix}"))
}

/// The number of keys of the fixture.
pub fn dbsize() -> u64 {
    env("HUNE_TEST_RDS_DBSIZE").parse().expect("a number")
}

pub fn patterns(texts: &[String], usage: PatternUse) -> Vec<KeyPattern> {
    texts.iter().map(|t| KeyPattern::parse(t, usage).unwrap_or_else(|e| panic!("{t}: {e:?}"))).collect()
}

pub fn key_lists(keys: &[String], redact: &[String]) -> KeyLists {
    KeyLists::new(patterns(keys, PatternUse::Keys), patterns(redact, PatternUse::Redact))
}

/// The lists of the tests: `keys` and `redact` of the variables of the script.
pub fn lists() -> KeyLists {
    key_lists(&keys(), &redact())
}

/// The settings of a block for a user on the port with TLS, by the name of the certificate.
pub fn config_for(user: &str, password: &str) -> RedisSourceConfig {
    RedisSourceConfig {
        id: SourceId::parse("rds").expect("id"),
        label: "Cache".to_owned(),
        host: host(),
        port: tls_port(),
        tls_mode: RedisTlsMode::VerifyFull,
        tls_ca_pem: Some(ca_pem()),
        user: user.to_owned(),
        password: password.to_owned(),
        account_check: RedisAccountCheck::Acl,
        key_lists: lists(),
        max_value_bytes: 8_388_608,
        max_scan_steps: 10_000,
        scan_count: 1_000,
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

/// The settings of `hune_ro` on the port with TLS.
pub fn ro_config() -> RedisSourceConfig {
    config_for(&ro_user(), &ro_password())
}

/// The settings of `hune_ro` with no TLS, on `127.0.0.1:port`: the port of the server or of a proxy.
pub fn plain_config(port: u16) -> RedisSourceConfig {
    let mut c = ro_config();
    c.host = ip();
    c.port = port;
    c.tls_mode = RedisTlsMode::Disable;
    c.tls_ca_pem = None;
    c
}

pub fn make_source(config: RedisSourceConfig) -> RedisSource {
    RedisSource::new(config, ResultMemoryBudget::new(1 << 32)).expect("the source builds")
}

/// A source with a passed probe.
pub async fn up_source(config: RedisSourceConfig) -> RedisSource {
    let source = make_source(config);
    let probe = source.probe().await;
    assert_eq!(probe.state, hune_source::SourceState::Up, "{probe:?}");
    source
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

/// The limits of an ordinary query: the values of the block of the tests.
pub fn wide() -> EffectiveLimits {
    limits(100_000, 33_554_432, 60)
}

pub fn ctx() -> QueryCtx {
    QueryCtx {
        kind: QueryKind::Panel,
        query_id: Uuid::now_v7(),
        log_comment: LogComment {
            kind: LogKind::Panel,
            uid: Some("cache".to_owned()),
            folder: None,
            panel: Some(1),
            query_ref: None,
            lookup: false,
            variable: None,
            request_id: Some("r-rds".to_owned()),
            subject: Some("user:alice".to_owned()),
        },
        subject: SubjectId::new("user:alice"),
        traceparent: None,
        queue_wait: QueueWait::new(),
        keep_memory: None,
    }
}

/// Expands a text with the variables and the values of a request against the lists of a block (7.87).
pub fn try_prepare(
    text: &str,
    defs: &[VariableDef],
    request: &RequestValues,
    lists: &KeyLists,
) -> Result<RedisPrepared, RedisExpandError> {
    let values = resolve_values(defs, request).expect("the values of the request");
    prepare(&[text], &RedisExpandRequest { values: &values }, lists)
}

/// Expands a text with no variable against the lists of a block.
pub fn prepared(text: &str, config: &RedisSourceConfig) -> PreparedQuery {
    let p = try_prepare(text, &[], &RequestValues::new(), &config.key_lists)
        .unwrap_or_else(|e| panic!("the query is refused: {e}: {text}"));
    PreparedQuery::redis(p)
}

/// Runs a text on a source of the block `config`.
pub async fn run(
    source: &RedisSource,
    config: &RedisSourceConfig,
    text: &str,
    limits: EffectiveLimits,
) -> Result<Frame, SourceError> {
    source.query(prepared(text, config), limits, ctx()).await
}

/// Runs a text with the wide limits and gives the frame, or panics with the error.
pub async fn ok(source: &RedisSource, config: &RedisSourceConfig, text: &str) -> Frame {
    run(source, config, text, wide()).await.unwrap_or_else(|e| panic!("{}: {text}: {e:?}", server()))
}

/// Runs a text with the wide limits and gives the error, or panics with the frame.
pub async fn err(source: &RedisSource, config: &RedisSourceConfig, text: &str) -> SourceError {
    match run(source, config, text, wide()).await {
        Ok(f) => panic!("{}: {text}: a frame and no error: {}", server(), json(&f)),
        Err(e) => e,
    }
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
    frame.rows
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

/// The frame as `{"columns": [...], "values": [...]}`: the form of a golden file. Each value of the column `ttl_ms`
/// that is a positive number becomes the text `"positive"`: the time to live of a key goes down from one run to the
/// next.
pub fn golden_form(frame: &Frame) -> serde_json::Value {
    let doc = json(frame);
    let cols = doc["columns"].as_array().expect("columns");
    let mut out_cols = Vec::new();
    let mut out_vals = Vec::new();
    for (i, c) in cols.iter().enumerate() {
        let name = c["name"].as_str().expect("name");
        out_cols.push(serde_json::json!({"name": name, "type": c["type"], "kind": c["kind"]}));
        let mut values = doc["values"][i].clone();
        if name == "ttl_ms"
            && let Some(list) = values.as_array_mut()
        {
            for v in list.iter_mut() {
                if v.as_f64().is_some_and(|n| n > 0.0) {
                    *v = serde_json::json!("positive");
                }
            }
        }
        out_vals.push(values);
    }
    serde_json::json!({"columns": out_cols, "values": out_vals})
}

/// The text of the error code of the API for an error of a source.
pub fn code(e: &SourceError) -> &'static str {
    match e {
        SourceError::QueryTimeout { .. } => "query_timeout",
        SourceError::CeilingExceeded { .. } => "ceiling_exceeded",
        SourceError::QueryLimit { .. } => "query_limit",
        SourceError::SourceAccessDenied { .. } => "source_access_denied",
        SourceError::SourceMisconfigured { .. } => "source_misconfigured",
        SourceError::SourceUnavailable { .. } => "source_unavailable",
        SourceError::SourceBusy { .. } => "source_busy",
        SourceError::SourceBadResponse { .. } => "source_bad_response",
        SourceError::QueryRedisError { .. } => "query_error",
        _ => "other",
    }
}

/// The members `limit` and `value` of a `query_limit`, or a panic.
#[track_caller]
pub fn limit_of(e: &SourceError) -> (&'static str, Option<u64>) {
    match e {
        SourceError::QueryLimit { limit, value, .. } => (limit.as_str(), *value),
        other => panic!("not a query_limit: {other:?}"),
    }
}

/// The member `redis_code` and the message of a `query_error`, or a panic.
#[track_caller]
pub fn query_error(e: &SourceError) -> (Option<String>, String) {
    match e {
        SourceError::QueryRedisError { redis_code, message, .. } => (redis_code.clone(), message.clone()),
        other => panic!("not a query_error: {other:?}"),
    }
}

// ---- The order of the tests that write ----

/// The tests of one test binary run at the same time. The few tests that write keys (RD03, RD15) take this lock in
/// write mode, and the tests that count keys or read the slow log take it in read mode. Thus a count never sees the
/// keys of another test.
static WRITERS: LazyLock<RwLock<()>> = LazyLock::new(|| RwLock::new(()));

pub async fn shared() -> RwLockReadGuard<'static, ()> {
    WRITERS.read().await
}

pub async fn exclusive() -> RwLockWriteGuard<'static, ()> {
    WRITERS.write().await
}

// ---- The client of the image, as the administrator ----

fn docker_bin() -> String {
    env("HUNE_TEST_RDS_DOCKER")
}

pub fn container() -> String {
    env("HUNE_TEST_RDS_CONTAINER")
}

/// Runs the client of the image in the container as the user `default`, with `args` and the bytes of `input` on its
/// standard input. It gives the standard output, and fails the test on a bad exit code.
pub fn admin_with(args: &[&str], input: &[u8]) -> String {
    use std::io::Write;
    let cli = env("HUNE_TEST_RDS_CLI");
    let container = container();
    let mut all = vec!["exec", "-i", "-e", "REDISCLI_AUTH", container.as_str(), "timeout", "120", cli.as_str()];
    all.extend_from_slice(args);
    let mut child = Command::new(docker_bin())
        .env("REDISCLI_AUTH", env("HUNE_TEST_RDS_ADMIN_PASSWORD"))
        .args(&all)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("docker runs");
    let mut stdin = child.stdin.take().expect("stdin");
    let input = input.to_vec();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&input);
    });
    let out = child.wait_with_output().expect("wait");
    writer.join().expect("the writer ends");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(out.status.success(), "{args:?}: {text}{}", String::from_utf8_lossy(&out.stderr));
    text
}

/// Runs lines of commands as the administrator. Each line is one command of the client of the image.
pub fn admin(lines: &str) -> String {
    admin_with(&[], lines.as_bytes())
}

/// The number of keys of the server, as the administrator reads it.
pub fn admin_dbsize() -> u64 {
    admin("DBSIZE\n").trim().parse().expect("DBSIZE gives a number")
}

/// Encodes one command as an array of bulk strings, for `--pipe`.
pub fn resp(args: &[&[u8]]) -> Vec<u8> {
    let mut out = format!("*{}\r\n", args.len()).into_bytes();
    for a in args {
        out.extend_from_slice(format!("${}\r\n", a.len()).as_bytes());
        out.extend_from_slice(a);
        out.extend_from_slice(b"\r\n");
    }
    out
}

/// Sends RESP commands with `--pipe` as the administrator, and checks that no command failed.
pub fn admin_pipe(commands: &[u8], count: usize) {
    let out = admin_with(&["--pipe"], commands);
    assert!(out.contains("errors: 0,") && out.contains(&format!("replies: {count}")), "{out}");
}

/// The `docker` command with its arguments. It gives true when the command succeeds. The output is dropped.
pub fn docker(args: &[&str]) -> bool {
    Command::new(docker_bin()).args(args).output().expect("docker runs").status.success()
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
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("clock").as_nanos();
    u64::try_from(nanos % u128::from(u64::MAX)).unwrap_or(1)
}
