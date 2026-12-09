// SPDX-License-Identifier: MIT OR Apache-2.0
//! The engine and the outbox with the destination of a bot, the template of an alert and the closed send classes (25.8,
//! 26.13, 28.3, 28.9), on a writable volume with the state in a SQLite file: no PostgreSQL server is needed. The
//! ClickHouse source and the Discord bot are fake servers on `127.0.0.1`.
//!
//! - AL-M46: one pair for each destination, and each request goes to the `dest` of its pair;
//! - AL-M49: the lock of the block wins over `dest`;
//! - AL-M48: a text item that names a bot with no lock ends `failed` with `unknown_channel`, with no request and no
//!   attempt;
//! - AL-C29: the Message and the Line are in the frozen text, and a text above the limit ends `failed` with
//!   `text_too_long`, with no request and no attempt.
//!
//! The fake servers are the files of `server/tests`, which this module includes by path: they use no other module.

#[allow(
    dead_code,
    clippy::duplicate_mod,
    reason = "The file is a test helper of server/tests: this module uses a part of it and does not edit server/"
)]
#[path = "../../server/tests/fake_ch.rs"]
mod fake_ch;
#[allow(
    dead_code,
    clippy::duplicate_mod,
    reason = "The file is a test helper of server/tests: this module uses a part of it and does not edit server/"
)]
#[path = "../../server/tests/fake_channels.rs"]
mod fake_channels;

use super::dispatch::tests_hook::TOO_LONG;
use crate::config::{
    AlertingConfig, AlertingEnabled, ChannelConfig, ChannelKind, Config, DiscordTarget, Secret, SqlitePathSource,
    SqliteState, StateConfig, VOLUME_STATE_FILE,
};
use crate::server::limits::Timing;
use crate::server::tests::harness::{Harness, get, test_timing, volume_mut};
use fake_ch::{Fake, healthy, ok};
use fake_channels::{CA, FakeHttp, Reply};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

const API: &str = "/api/v10";

/// A fake ClickHouse that gives `host=a` with `value`.
async fn fake_cpu(value: f64) -> Fake {
    let bits = Arc::new(AtomicU64::new(value.to_bits()));
    Fake::start(healthy(move |rec| {
        let v = f64::from_bits(bits.load(Ordering::SeqCst));
        ok(rec, &format!("[\"host\",\"value\"]\n[\"String\",\"Float64\"]\n[\"a\",{v}]\n"))
    }))
    .await
}

/// The bot `chat-bot` of the type `discord` on the fake Discord. `lock` is `channel_id` of the block.
fn bot(base_url: &str, lock: Option<&str>) -> ChannelConfig {
    ChannelConfig {
        name: "chat-bot".to_owned(),
        label: "Ops bot".to_owned(),
        timeout: Duration::from_secs(2),
        kind: ChannelKind::Discord {
            target: DiscordTarget::Bot {
                base_url: base_url.to_owned(),
                bot_token: Secret::new("bot-token-0001".to_owned()),
                channel_id: lock.map(str::to_owned),
            },
        },
    }
}

/// An alert on the source `prod` with `every` = `1s`: the value of `host=a` breaches above 90 (critical). `notify` has
/// one step. `items` are its items: texts, or destinations.
fn alert_file(uid: &str, items: &Value, templates: Option<(&str, &str)>) -> String {
    let format = if items.as_array().is_some_and(|a| a.iter().any(Value::is_object)) { 2 } else { 1 };
    let mut doc = json!({
        "format_version": format, "uid": uid, "title": format!("CPU {uid}"), "enabled": true, "unit": "percent",
        "every": "1s",
        "queries": [{"ref": "A", "source": "prod", "format": "table", "sql": ["SELECT host, value FROM cpu"],
                     "time_from": "now-5m", "min_interval": null, "max_data_points": 1}],
        "expressions": [{"ref": "B", "kind": "threshold", "input": "A",
                         "steps": [{"severity": "critical", "is": "above", "values": [90]}]}],
        "condition": "B", "fire_after": null, "keep_firing_for": null, "if_no_data": "error", "if_error": "error",
        "notify": [{"after": "0m", "channels": items}]
    });
    if let Some((message, line)) = templates {
        doc["message"] = json!(message);
        doc["series_line"] = json!(line);
    }
    doc.to_string()
}

fn keys(channels: Vec<ChannelConfig>) -> AlertingEnabled {
    AlertingEnabled {
        min_interval: Duration::from_secs(1),
        max_evaluation_time: Duration::from_secs(5),
        max_concurrent_evaluations: 4,
        max_series: 100,
        max_cells: 100_000,
        max_silence: Duration::from_secs(86_400),
        quick_silence: Duration::from_secs(3_600),
        value_retention: Duration::from_secs(86_400),
        incident_retention: Duration::from_secs(86_400),
        transition_retention: Duration::from_secs(86_400),
        repeat_interval: Duration::from_secs(3_600),
        group_window: Duration::from_secs(1),
        max_series_listed: 10,
        public_url: "https://hune.example.org".to_owned(),
        ca_file: Some("/run/secrets/ca.pem".into()),
        ca_pem: Some(CA.to_vec()),
        state: StateConfig::StorePostgres,
        channels,
    }
}

/// A server on a writable volume with the folder `ops`, the file of one alert, the fake ClickHouse and the bot on the
/// fake Discord. `armed` arms the hook of a text above the limit (AL-C29).
async fn pod(alert: (&str, String), lock: Option<&str>, armed: bool) -> (Harness, FakeHttp, Fake) {
    let ch = fake_cpu(95.0).await;
    let discord = FakeHttp::start(true, Reply::status(200, r#"{"id":"1"}"#)).await;
    let url = discord.url(true, API);
    let addr = ch.addr;
    let lock = lock.map(str::to_owned);
    let timing = Timing { probe_sources: true, ..test_timing() };
    let h = Harness::start_with(
        timing,
        move |root| {
            std::fs::create_dir_all(root.join("ops")).unwrap();
            std::fs::write(root.join("ops").join("_folder.json"), hune_core::document::folder_file_bytes("Ops"))
                .unwrap();
            std::fs::write(root.join("ops").join(format!("{}.alert.json", alert.0)), &alert.1).unwrap();
        },
        move |c: &mut Config| {
            let block = &mut c.clickhouse[0];
            block.url.host = addr.ip().to_string();
            block.url.port = addr.port();
            block.url.text = format!("http://{addr}");
            block.limits.connect_timeout = Duration::from_secs(2);
            let path = volume_mut(c).path.join(VOLUME_STATE_FILE);
            let mut k = keys(vec![bot(&url, lock.as_deref())]);
            k.state = StateConfig::Sqlite(SqliteState { path: path.clone(), source: SqlitePathSource::VolumeDefault });
            c.alerting = AlertingConfig::Enabled(k);
            if armed {
                TOO_LONG.lock().unwrap().push(path.display().to_string());
            }
        },
    )
    .await;
    (h, discord, ch)
}

fn events(h: &Harness, name: &str) -> Vec<Value> {
    h.logger
        .memory_lines()
        .iter()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter(|e| e["event"] == name)
        .collect()
}

async fn sends(h: &Harness) -> Vec<Value> {
    let r = get(h.addr, "/api/channels/chat-bot/sends?limit=10").await;
    r.json()["items"].as_array().cloned().unwrap_or_default()
}

/// Waits until the condition holds, for 30 s at most.
async fn eventually<F: std::future::Future<Output = bool>>(what: &str, mut f: impl FnMut() -> F) {
    let end = tokio::time::Instant::now() + Duration::from_secs(30);
    while tokio::time::Instant::now() < end {
        if f().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("not within 30 s: {what}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn al_m46_al_c29_each_destination_is_a_pair_and_its_request_goes_to_its_dest_with_the_text_of_the_template() {
    let items = json!([
        {"channel": "chat-bot", "to": "111", "label": "Ops"},
        {"channel": "chat-bot", "to": "222"}
    ]);
    let file = alert_file(
        "cpu-high",
        &items,
        Some(("{{title}}: {{count}} series, worst {{max}}", "{{key}} is {{value}} ({{level}})")),
    );
    let (mut h, discord, _ch) = pod(("cpu-high", file), None, false).await;
    eventually("two requests", || async { discord.requests().len() == 2 }).await;
    let mut paths: Vec<String> = discord.requests().iter().map(|r| r.path.clone()).collect();
    paths.sort();
    assert_eq!(paths, ["/api/v10/channels/111/messages", "/api/v10/channels/222/messages"]);
    // The Message replaces the header. The title has the escape of Discord, and the text of the author has none. The
    // Line replaces the fixed line of the series. `{{level}}` of the Line is the level of the series.
    let want = "CPU cpu\\-high: 1 series, worst 95%\nhost=a is 95% (critical)";
    for r in discord.requests() {
        assert_eq!(r.json()["content"], want, "{}", r.json());
    }
    eventually("two rows sent", || async {
        let s = sends(&h).await;
        s.len() == 2 && s.iter().all(|i| i["status"] == "sent")
    })
    .await;
    // The frozen text is in the row (28.3 rule 2).
    assert!(sends(&h).await.iter().all(|i| i["text"] == want && i["detail"] == "status 200, 1 attempt"));
    assert_eq!(h.stop().await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn al_m49_a_text_item_on_a_block_with_a_lock_goes_to_the_lock() {
    let (mut h, discord, _ch) =
        pod(("cpu-high", alert_file("cpu-high", &json!(["chat-bot"]), None)), Some("999"), false).await;
    eventually("a request", || async { !discord.requests().is_empty() }).await;
    assert_eq!(discord.requests()[0].path, "/api/v10/channels/999/messages");
    // No template: the fixed text of 28.3.
    let content = discord.requests()[0].json()["content"].as_str().unwrap().to_owned();
    assert!(content.starts_with("[critical] FIRING CPU cpu\\-high (cpu\\-high)\nstep: 1 of 1\n"), "{content}");
    assert_eq!(h.stop().await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn al_m48_a_text_item_that_names_a_bot_with_no_lock_ends_unknown_channel_with_no_request_and_no_attempt() {
    // 22.2 rule 8: a text item names a fixed channel only. The class C check fails, the `error` incident opens, and its
    // row has no destination: check 5 of 26.13 ends it.
    let (mut h, discord, _ch) =
        pod(("cpu-high", alert_file("cpu-high", &json!(["chat-bot"]), None)), None, false).await;
    eventually("the row failed", || async { sends(&h).await.iter().any(|i| i["status"] == "failed") }).await;
    let s = sends(&h).await;
    assert_eq!(s.len(), 1, "{s:?}");
    assert_eq!(s[0]["detail"], "unknown_channel, 0 attempts: final");
    assert!(s[0]["text"].is_null(), "no body for a row with no attempt");
    assert!(discord.requests().is_empty(), "no request");
    let failed = events(&h, "notification.failed");
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert_eq!(
        (failed[0]["class"].as_str(), failed[0]["attempt"].as_u64(), failed[0]["final"].as_bool()),
        (Some("unknown_channel"), Some(0), Some(true))
    );
    assert_eq!(h.stop().await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn al_c29_a_text_above_the_limit_ends_the_row_text_too_long_with_no_request_and_no_attempt() {
    let items = json!([{"channel": "chat-bot", "to": "111"}]);
    let file = alert_file("cpu-high", &items, Some(("{{title}}: {{count}}", "{{key}}")));
    let (mut h, discord, _ch) = pod(("cpu-high", file), None, true).await;
    eventually("the row failed", || async { sends(&h).await.iter().any(|i| i["status"] == "failed") }).await;
    let s = sends(&h).await;
    assert_eq!(s.len(), 1, "{s:?}");
    assert_eq!(s[0]["detail"], "text_too_long, 0 attempts: final");
    assert!(s[0]["text"].is_null(), "no body");
    assert!(discord.requests().is_empty(), "no request");
    let failed = events(&h, "notification.failed");
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert_eq!(
        (failed[0]["class"].as_str(), failed[0]["attempt"].as_u64(), failed[0]["final"].as_bool()),
        (Some("text_too_long"), Some(0), Some(true))
    );
    // No secret and no part of the text in the logs.
    for line in h.logger.memory_lines() {
        assert!(!line.contains("bot-token-0001") && !line.contains("host=a is"), "{line}");
    }
    assert_eq!(h.stop().await, 0);
}
