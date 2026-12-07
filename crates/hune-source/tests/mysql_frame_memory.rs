// SPDX-License-Identifier: MIT OR Apache-2.0
//! The memory of one MySQL value above the byte cap (8e.7), measured with the peak resident memory of the process.
//!
//! A text of control characters has a JSON text 6 times its size. The source MUST check the byte cap before it writes
//! that JSON text, so a value above the cap never takes the memory of its JSON text. This file holds one test only,
//! so no other test changes the peak. The test reads `VmHWM` of `/proc/self/status` and resets it through
//! `/proc/self/clear_refs` (Linux).

use std::time::Duration;

use hune_core::ids::SourceId;
use hune_source::{
    EffectiveLimits, FakeMySql, FakeMySqlAnswer, FakeMySqlColumn, FakeMySqlScript, FakeMySqlValue, LogComment,
    MySqlAuthPlugin, MySqlSource, MySqlSourceConfig, MySqlTlsMode, PreparedQuery, QueryCtx, QueryKind, QueueWait,
    ResultMemoryBudget, SubjectId, Uuid,
};

/// The peak resident memory of the process, in bytes.
fn peak() -> usize {
    let status = std::fs::read_to_string("/proc/self/status").expect("/proc/self/status");
    let line = status.lines().find(|l| l.starts_with("VmHWM:")).expect("VmHWM");
    let kb: usize = line.split_whitespace().nth(1).and_then(|n| n.parse().ok()).expect("a number of kB");
    kb * 1024
}

const PASSWORD: &str = "fake-test-password";

#[tokio::test]
async fn a_text_above_the_byte_cap_never_takes_the_memory_of_its_json_text() {
    // One value of 1 MiB of the byte 0x01: its JSON text has 6 MiB. The cap is 512 KiB, and the row cap is 1.5 MiB.
    let value: String = "\u{1}".repeat(1 << 20);
    let script = FakeMySqlScript::mysql(PASSWORD).rule(
        "FROM t",
        FakeMySqlAnswer::Rows {
            columns: vec![FakeMySqlColumn::text("t")],
            rows: vec![vec![FakeMySqlValue::Text(value)]],
        },
    );
    let fake = FakeMySql::start(script).await;
    let config = MySqlSourceConfig {
        id: SourceId::parse("shop").expect("id"),
        label: "Shop".to_owned(),
        host: "127.0.0.1".to_owned(),
        port: fake.port(),
        database: "shop".to_owned(),
        user: "hune".to_owned(),
        password: PASSWORD.to_owned(),
        auth_plugin: MySqlAuthPlugin::MysqlNativePassword,
        tls_mode: MySqlTlsMode::Disable,
        tls_ca_pem: None,
        max_query_size: 1 << 20,
        limits: hune_source::SourceLimits {
            connect_timeout: Duration::from_secs(2),
            max_execution_time: Duration::from_secs(30),
            max_result_rows: 10,
            max_result_bytes: 512 << 10,
            max_concurrent: 1,
            queue_wait: Duration::from_secs(2),
            max_concurrent_per_subject: None,
        },
    };
    let source = MySqlSource::new(config, ResultMemoryBudget::new(1 << 30)).expect("source");
    assert_eq!(source.probe().await.state.as_str(), "up");
    let limits = EffectiveLimits {
        max_execution_time: Duration::from_secs(30),
        max_result_rows: 10,
        max_result_bytes: 512 << 10,
        max_query_size: 1 << 20,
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
    // The value 5 resets the peak to the current resident memory.
    std::fs::write("/proc/self/clear_refs", "5").expect("reset the peak");
    let base = peak();
    let e = source.query(PreparedQuery::MySqlSql { sql: "SELECT t FROM t".to_owned() }, limits, ctx).await;
    let growth = peak().saturating_sub(base);
    assert_eq!(e.expect_err("above the cap").code(), "query_limit");
    // The fake server and the client each hold the packet of 1 MiB, with their buffers. The JSON text (6 MiB, in a
    // buffer of 8 MiB) is never built.
    assert!(growth < 6 << 20, "the peak memory grew by {growth} bytes");
}
