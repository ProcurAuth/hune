// SPDX-License-Identifier: MIT OR Apache-2.0
//! The peak memory of a query `scan` against its reservation of `2 × max_result_bytes` (8f.7, V-02).
//!
//! The test is alone in its test binary: the peak of the resident memory of the process (`VmHWM`) is then the peak
//! of this query, with no other test in the same process. The client of the test keeps no reply and no command.
//!
//! The query reads 30,000 keys of 1,000 bytes and their values of 1,000 bytes, under `max_result_bytes` = 32 MiB.
//! Before the fix the set of the walk stayed alive while the rows and the frame were built: the peak was about
//! 89 MiB. Now the rows take the keys of the set, and the peak is the rows and the frame.

#![cfg(target_os = "linux")]

use std::time::Duration;

use hune_core::ids::SourceId;
use hune_core::redis::{KeyLists, KeyPattern, PatternUse, RedisExpandRequest, prepare};
use hune_core::sql::{RequestValues, resolve_values};
use hune_source::redis::{RedisClient, RedisCommand, RedisError, Reply, ReplyCaps};
use hune_source::{
    EffectiveLimits, LogComment, PreparedQuery, QueryCtx, QueryKind, QueueWait, RedisAccountCheck, RedisSource,
    RedisSourceConfig, RedisTlsMode, ResultMemoryBudget, SourceState, SubjectId, Uuid,
};

/// The count of keys of the pattern `app:*`.
const KEYS: u64 = 30_000;
/// The cap `max_result_bytes` of the query.
const MAX_RESULT_BYTES: u64 = 32 << 20;

fn key(i: u64) -> Vec<u8> {
    let mut k = format!("app:{i:08}").into_bytes();
    k.resize(1_000, b'k');
    k
}

/// A client that answers as a server with the keys `app:*`, each a string of 1,000 bytes. It records nothing.
struct Bare;

impl RedisClient for Bare {
    type Conn = ();

    async fn acquire(&self) -> Result<(), RedisError> {
        Ok(())
    }

    async fn run(&self, _conn: &mut (), commands: &[RedisCommand], _caps: ReplyCaps) -> Result<Vec<Reply>, RedisError> {
        Ok(commands
            .iter()
            .map(|c| match c {
                RedisCommand::Info { .. } => {
                    Reply::bulk(b"# Server\r\nredis_version:7.2.4\r\nredis_mode:standalone\r\n")
                }
                RedisCommand::Scan { cursor, .. } => {
                    let end = (cursor + 1_000).min(KEYS);
                    let next = if end >= KEYS { 0 } else { end };
                    Reply::Array(vec![
                        Reply::bulk(next.to_string().as_bytes()),
                        Reply::Array((*cursor..end).map(|i| Reply::bulk(&key(i))).collect()),
                    ])
                }
                RedisCommand::Type { .. } => Reply::simple("string"),
                RedisCommand::GetRange { .. } => Reply::bulk(&[b'v'; 1_000]),
                other => panic!("the test client does not answer {other:?}"),
            })
            .collect())
    }

    fn release(&self, _conn: ()) {}

    fn close_idle(&self) {}
}

fn lists() -> KeyLists {
    KeyLists::new(vec![KeyPattern::parse("app:*", PatternUse::Keys).unwrap()], vec![])
}

fn config() -> RedisSourceConfig {
    RedisSourceConfig {
        id: SourceId::parse("cache").unwrap(),
        label: "Cache".to_owned(),
        host: "127.0.0.1".to_owned(),
        port: 6379,
        tls_mode: RedisTlsMode::Disable,
        tls_ca_pem: None,
        user: "hune_ro".to_owned(),
        password: "not-used-by-the-test-client".to_owned(),
        account_check: RedisAccountCheck::None,
        key_lists: lists(),
        max_value_bytes: 1_024,
        max_scan_steps: 1_000,
        scan_count: 1_000,
        limits: hune_source::SourceLimits {
            connect_timeout: Duration::from_secs(5),
            max_execution_time: Duration::from_secs(60),
            max_result_rows: 1_000_000,
            max_result_bytes: MAX_RESULT_BYTES,
            max_concurrent: 4,
            queue_wait: Duration::from_secs(5),
            max_concurrent_per_subject: None,
        },
    }
}

/// The peak of the resident memory of the process, in KiB.
fn peak_kib() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = status.lines().find(|l| l.starts_with("VmHWM:")).unwrap();
    line.split_whitespace().nth(1).unwrap().parse().unwrap()
}

#[tokio::test(flavor = "current_thread")]
async fn v_scan_peak_memory_bare() {
    let s = RedisSource::with_client(config(), ResultMemoryBudget::new(1 << 30), Bare).unwrap();
    assert_eq!(s.probe().await.state, SourceState::Up);
    let values = resolve_values(&[], &RequestValues::new()).unwrap();
    let text = r#"{"scan":{"pattern":"app:*","limit":1000000,"columns":["value"],"value":"text"}}"#;
    let prepared = prepare(&[text], &RedisExpandRequest { values: &values }, &lists()).unwrap();
    let query = PreparedQuery::RedisQuery { plan: prepared.plan, t1_json: prepared.t1_json };
    let limits = EffectiveLimits {
        max_execution_time: Duration::from_secs(60),
        max_result_rows: 1_000_000,
        max_result_bytes: MAX_RESULT_BYTES,
        max_query_size: 0,
        rows_from_ceiling: false,
        time_from_ceiling: false,
    };
    let ctx = QueryCtx {
        kind: QueryKind::Panel,
        query_id: Uuid::now_v7(),
        log_comment: LogComment::probe(),
        subject: SubjectId::open(),
        traceparent: None,
        queue_wait: QueueWait::new(),
        keep_memory: None,
    };
    let before = peak_kib();
    let frame = s.query(query, limits, ctx).await.unwrap();
    let after = peak_kib();
    assert_eq!(frame.rows, KEYS as usize);
    let delta = (after - before) * 1_024;
    let bound = 2 * MAX_RESULT_BYTES + (1 << 20);
    assert!(delta <= bound, "the peak grew by {} MiB, above the bound of {} MiB", delta >> 20, bound >> 20);
}
