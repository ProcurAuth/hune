// SPDX-License-Identifier: MIT OR Apache-2.0
//! The dispatcher of 26.13 in `serve`, with a real PostgreSQL server, a fake ClickHouse and the fake channel servers
//! (32.7, 32.8): the send facts of a row (AL-C10), the retry (AL-C07), the checks at render (AL-C16, a silence), the
//! repeat timer, no secret in the logs (AL-C15), a crash at each point of 26.14 (AL-T13) and a failover after a send.
//!
//! The tests are ignored without a server: start them with `tests/ci/pgwire.sh`.

use super::alerting_channels::{portal, webhook};
use super::alerting_pg::{
    alert_json, cell, create_alert, eventually, fake_cpu, keys, named, number, store_config, wait_leader,
};
use super::fake_ch::Fake;
use super::fake_channels::{FakeHttp, Reply};
use super::harness::*;
use super::pg_env::PgEnv;
use crate::alerting::dispatch::tests_hook::{CRASH, Point};
use crate::config::{AlertingConfig, AlertingEnabled, ChannelConfig, ChannelKind, StorageConfig};
use hune_core::alert::message::{Delivery, delivery_text};
use hune_store::AnyStore;
use std::time::Duration;

fn channel(name: &str, kind: ChannelKind) -> ChannelConfig {
    ChannelConfig { name: name.to_owned(), label: name.to_owned(), timeout: Duration::from_secs(2), kind }
}

/// A pod on a PostgreSQL primary store with the channels of a test.
async fn pod(
    env: &PgEnv,
    db: &str,
    fake: &Fake,
    channels: Vec<ChannelConfig>,
    edit: impl FnOnce(&mut AlertingEnabled),
) -> Harness {
    let pg = store_config(env, db);
    start_with_fake(
        fake,
        |_| {},
        move |c| {
            c.storage = StorageConfig { read_only: false, volumes: Vec::new(), postgres: Some(pg) };
            let mut k = keys(None);
            k.group_window = Duration::from_secs(1);
            k.channels = channels;
            edit(&mut k);
            c.alerting = AlertingConfig::Enabled(k);
        },
    )
    .await
}

fn text(env: &PgEnv, db: &str, sql: &str) -> String {
    env.query(db, sql)
}

/// The delivery text of the newest row of a channel that ended, from the read of 30.17.
async fn delivery(h: &Harness, channel: &str) -> String {
    let state = h.state();
    let Some(AnyStore::Postgres(pg)) = state.services().unwrap().store.primary() else { panic!("a PostgreSQL store") };
    let rows = pg.channel_sends(channel, 1, 1000, false).await.unwrap();
    let r = rows.first().expect("a row that ended");
    delivery_text(&Delivery {
        status: r.status,
        detail: r.detail.as_deref(),
        attempts: r.attempts,
        first_attempt_at: r.first_attempt_at,
        finished_at: Some(r.finished_at),
        last_status: r.last_status,
        remote_code: r.remote_code.as_deref(),
        final_failure: r.final_failure,
        smtp: false,
    })
    .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_c10_al_c15_a_row_goes_out_once_with_its_frozen_text_and_its_facts_and_a_new_leader_sends_it_no_more() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_c10");
    let ch = fake_cpu(cell(95.0)).await;
    let fake = FakeHttp::start(false, Reply::status(201, r#"{"id":"m1","targets":3}"#)).await;
    let ops = channel("ops", portal(&fake.url(false, ""), true));
    let mut h = pod(&env, &db, &ch, vec![ops.clone()], |_| {}).await;
    wait_leader(&h, Duration::from_secs(10)).await;
    create_alert(&h, &alert_json("cpu-high", true, "ops")).await;
    eventually("the row is sent", Duration::from_secs(20), || async {
        text(&env, &db, "SELECT string_agg(status, ',') FROM hune_alert_outbox") == "sent"
    })
    .await;
    let row = text(
        &env,
        &db,
        "SELECT id || ' ' || attempts || ' ' || last_status || ' ' || targets || ' ' || word || ' ' || final_failure \
         || ' ' || (remote_code IS NULL) || ' ' || (first_attempt_at IS NOT NULL) FROM hune_alert_outbox",
    );
    let id = row.split(' ').next().unwrap().to_owned();
    assert_eq!(row, format!("{id} 1 201 3 FIRING false true true"));
    assert_eq!(text(&env, &db, "SELECT body FROM hune_alert_outbox"), "[critical] FIRING CPU cpu-high (cpu-high)");
    let rs = fake.requests();
    assert_eq!(rs.len(), 1);
    assert_eq!(rs[0].header("idempotency-key"), Some(format!("hune-{id}").as_str()));
    assert_eq!(rs[0].json()["title"], "[critical] FIRING CPU cpu-high (cpu-high)");
    assert_eq!(number(&env, &db, "SELECT count(*) FROM hune_alert_transitions WHERE kind = 'message_sent'"), 1);
    let sent = named(&h, "notification.sent");
    assert_eq!(sent.len(), 1);
    assert_eq!(
        (
            sent[0]["channel"].as_str(),
            sent[0]["channel_type"].as_str(),
            sent[0]["attempt"].as_u64(),
            sent[0]["status"].as_u64()
        ),
        (Some("ops"), Some("portal"), Some(1), Some(201))
    );
    assert_eq!(h.state().metrics.alert.notifications.get(&["ops", "opened", "sent"]), 1);
    assert_eq!(delivery(&h, "ops").await, "status 201, 1 attempt");
    // AL-C15: no key, no channel URL, no message text and no series key in the logs or the metrics.
    let metrics = get(h.ops, "/metrics").await.text();
    let addr = fake.addr.to_string();
    for line in h.logger.memory_lines().iter().chain(std::iter::once(&metrics)) {
        for secret in ["portal-key-0001", "Bearer", addr.as_str(), "FIRING CPU", "host=a"] {
            assert!(!line.contains(secret), "{secret} in {line}");
        }
    }
    // A new leader after the second transaction: the row ended, so nothing goes out again (26.14).
    assert_eq!(h.stop().await, 0);
    let b = pod(&env, &db, &ch, vec![ops], |_| {}).await;
    wait_leader(&b, Duration::from_secs(10)).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(fake.requests().len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_c07_a_row_has_six_attempts_at_the_waits_of_notify_backoff_with_the_same_bytes_then_fails() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_c07");
    let ch = fake_cpu(cell(95.0)).await;
    let fallback = Reply::Status {
        status: 502,
        body: b"bad gateway".to_vec(),
        headers: vec![("Retry-After".to_owned(), "3600".to_owned())],
    };
    let fake = FakeHttp::start(false, fallback).await;
    let h = pod(&env, &db, &ch, vec![channel("ops", webhook(&fake.url(false, "/hook"), true))], |_| {}).await;
    wait_leader(&h, Duration::from_secs(10)).await;
    create_alert(&h, &alert_json("cpu-high", true, "ops")).await;
    let started = std::time::Instant::now();
    let mut seen: Vec<std::time::Instant> = Vec::new();
    // The waits of the tests are NOTIFY_BACKOFF / 100: 0.1 s, 0.3 s, 0.6 s, 1.2 s and 3 s.
    while started.elapsed() < Duration::from_secs(60) && seen.len() < 6 {
        let n = fake.requests().len();
        while seen.len() < n {
            seen.push(std::time::Instant::now());
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    eventually("the row fails", Duration::from_secs(20), || async {
        text(&env, &db, "SELECT string_agg(status, ',') FROM hune_alert_outbox") == "failed"
    })
    .await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let rs = fake.requests();
    assert_eq!(rs.len(), 6, "NOTIFY_MAX_ATTEMPTS");
    assert!(rs.iter().all(|r| r.body == rs[0].body), "each attempt sends the same frozen bytes");
    assert!(rs.iter().all(|r| r.header("idempotency-key") == rs[0].header("idempotency-key")));
    let waits = [100u128, 300, 600, 1_200, 3_000];
    for (k, w) in waits.iter().enumerate() {
        let gap = seen[k + 1].duration_since(seen[k]).as_millis();
        assert!(gap + 60 >= *w, "the wait after attempt {} is {gap} ms, below {w} ms", k + 1);
        assert!(gap < 3_600_000, "Retry-After changes nothing");
    }
    assert_eq!(
        text(
            &env,
            &db,
            "SELECT attempts || ' ' || detail || ' ' || final_failure || ' ' || last_status FROM hune_alert_outbox"
        ),
        "6 status false 502"
    );
    let failed = named(&h, "notification.failed");
    assert_eq!(failed.len(), 6);
    assert!(failed[..5].iter().all(|e| e["level"] == "warn" && e["final"] == false), "{failed:?}");
    assert_eq!((failed[5]["level"].as_str(), failed[5]["final"].as_bool()), (Some("error"), Some(true)));
    assert_eq!((failed[5]["class"].as_str(), failed[5]["attempt"].as_u64()), (Some("status"), Some(6)));
    let d = delivery(&h, "ops").await;
    assert!(d.starts_with("status 502, 6 attempts in ") && d.ends_with(" s"), "{d}");
    assert_eq!(h.state().metrics.alert.notifications.get(&["ops", "opened", "failed"]), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_c10_al_c16_a_final_status_a_silence_and_a_channel_that_left_the_file() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_c16");
    let ch = fake_cpu(cell(95.0)).await;
    let forbidding = FakeHttp::start(false, Reply::status(403, r#"{"error":{"code":"forbidden_group"}}"#)).await;
    let quiet = FakeHttp::start(false, Reply::status(204, "")).await;
    let channels = vec![
        channel("ops", portal(&forbidding.url(false, ""), true)),
        channel("quiet", webhook(&quiet.url(false, "/h"), true)),
    ];
    let h = pod(&env, &db, &ch, channels, |_| {}).await;
    wait_leader(&h, Duration::from_secs(10)).await;
    // A silence of the alert `cpu-b` before its first run: its row ends `suppressed` at the render (25.13).
    env.admin(
        &db,
        "INSERT INTO hune_alert_silences VALUES ('00000000-0000-7000-b000-000000000001', 'cpu-b', NULL, NULL, \
         now() - interval '1 minute', now() + interval '1 hour', 'maintenance', 'tester', now(), NULL, NULL)",
    );
    // A row of a channel that the file does not hold, for an alert that the catalog does not hold (AL-C16).
    env.admin(
        &db,
        "INSERT INTO hune_alert_incidents VALUES ('00000000-0000-7000-8000-0000000000aa', 'gone-alert', 'firing', \
         'critical', now() - interval '1 minute', NULL, 'gone-alert|firing'); \
         INSERT INTO hune_alert_members VALUES ('00000000-0000-7000-8000-0000000000aa', 'host=a', 'critical', 95, NULL, \
         NULL, NULL, now() - interval '1 minute', NULL, NULL); \
         INSERT INTO hune_alert_incident_channels VALUES ('00000000-0000-7000-8000-0000000000aa', 'gone', 1, now(), NULL, 1); \
         INSERT INTO hune_alert_outbox (id, incident_id, channel, seq, kind, step, level, word, status, created_at, due_at, \
         attempts, first_attempt_at, last_attempt_at, final_failure, detail, body, finished_at) VALUES \
         ('00000000-0000-7000-9000-0000000000aa', '00000000-0000-7000-8000-0000000000aa', 'gone', 0, 'opened', 1, \
         'critical', NULL, 'pending', now(), now(), 0, NULL, NULL, false, NULL, NULL, NULL)",
    );
    create_alert(&h, &alert_json("cpu-a", true, "ops")).await;
    create_alert(&h, &alert_json("cpu-b", true, "quiet")).await;
    eventually("three rows ended", Duration::from_secs(20), || async {
        number(&env, &db, "SELECT count(*) FROM hune_alert_outbox WHERE status <> 'pending'") == 3
    })
    .await;
    assert_eq!(delivery(&h, "ops").await, "status 403 forbidden_group, 1 attempt: final");
    assert_eq!(
        text(
            &env,
            &db,
            "SELECT remote_code || ' ' || final_failure || ' ' || detail FROM hune_alert_outbox WHERE channel = 'ops'"
        ),
        "forbidden_group true status"
    );
    assert_eq!(delivery(&h, "quiet").await, "not sent: silenced");
    assert!(quiet.requests().is_empty());
    assert_eq!(delivery(&h, "gone").await, "unknown_channel, 0 attempts: final");
    assert_eq!(
        text(&env, &db, "SELECT attempts || ' ' || (body IS NULL) FROM hune_alert_outbox WHERE channel = 'gone'"),
        "0 true"
    );
    let failed: Vec<_> = named(&h, "notification.failed").into_iter().filter(|e| e["channel"] == "gone").collect();
    assert_eq!(failed.len(), 1);
    assert_eq!(
        (
            failed[0]["class"].as_str(),
            failed[0]["attempt"].as_u64(),
            failed[0]["final"].as_bool(),
            failed[0]["level"].as_str()
        ),
        (Some("unknown_channel"), Some(0), Some(true), Some("error"))
    );
    let m = &h.state().metrics.alert.notifications;
    assert_eq!((m.get(&["quiet", "opened", "suppressed"]), m.get(&["gone", "opened", "failed"])), (1, 1));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn the_repeat_timer_sends_repeat_after_the_interval_with_its_own_key() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("repeat");
    let ch = fake_cpu(cell(95.0)).await;
    let fake = FakeHttp::start(false, Reply::status(204, "")).await;
    let h = pod(&env, &db, &ch, vec![channel("ops", webhook(&fake.url(false, "/h"), true))], |k| {
        k.repeat_interval = Duration::from_secs(2);
    })
    .await;
    wait_leader(&h, Duration::from_secs(10)).await;
    create_alert(&h, &alert_json("cpu-high", true, "ops")).await;
    eventually("a repeat", Duration::from_secs(20), || async { fake.requests().len() >= 2 }).await;
    let rs = fake.requests();
    let words: Vec<String> = rs.iter().map(|r| r.json()["word"].as_str().unwrap().to_owned()).collect();
    assert_eq!(&words[..2], ["FIRING", "REPEAT"]);
    assert_ne!(rs[0].header("idempotency-key"), rs[1].header("idempotency-key"));
    assert!(number(&env, &db, "SELECT count(*) FROM hune_alert_outbox WHERE kind = 'repeat' AND status = 'sent'") >= 1);
}

/// Runs the alert `cpu-high` on a pod with the crash hook at `point`, and gives the requests of the channel after the
/// row ended `sent`.
async fn crash_at(point: Point, label: &str) -> (Vec<super::fake_channels::Request>, String) {
    let env = PgEnv::from_env();
    let db = env.fresh_database(label);
    let ch = fake_cpu(cell(95.0)).await;
    let fake = FakeHttp::start(false, Reply::status(204, "")).await;
    let h = pod(&env, &db, &ch, vec![channel("ops", webhook(&fake.url(false, "/h"), true))], |_| {}).await;
    wait_leader(&h, Duration::from_secs(10)).await;
    CRASH.lock().unwrap().push((db.clone(), point));
    create_alert(&h, &alert_json("cpu-high", true, "ops")).await;
    eventually("the end of the leadership at the crash point", Duration::from_secs(20), || async {
        named(&h, "alerting.leader.lost").iter().any(|e| e["reason"] == "write_failed")
    })
    .await;
    eventually("the next leader ends the row", Duration::from_secs(20), || async {
        text(&env, &db, "SELECT string_agg(status, ',') FROM hune_alert_outbox") == "sent"
    })
    .await;
    let attempts = text(&env, &db, "SELECT attempts FROM hune_alert_outbox");
    (fake.requests(), attempts)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_t13_a_crash_after_the_first_transaction_sends_one_time_and_after_the_send_sends_again() {
    // After the first transaction, before the send: `pending` with one attempt more; the next leader sends one time.
    let (rs, attempts) = crash_at(Point::AfterFirst, "al_t13_first").await;
    assert_eq!(rs.len(), 1);
    assert_eq!(attempts, "2");
    // After the send, before the second transaction: the next leader sends again, with the same text and key.
    let (rs, attempts) = crash_at(Point::AfterSend, "al_t13_send").await;
    assert_eq!(rs.len(), 2);
    assert_eq!(rs[0].body, rs[1].body);
    assert_eq!(rs[0].header("idempotency-key"), rs[1].header("idempotency-key"));
    assert_eq!(attempts, "2");
}
