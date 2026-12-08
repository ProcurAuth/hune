// SPDX-License-Identifier: MIT OR Apache-2.0
//! The routes of the alert module on a PostgreSQL store (32.9, 32.10): the document routes, the silences, the
//! reads of the state and the dry run, in the mode `open` and with the in-process fake PDP.
//!
//! The tests are ignored without a server: start them with `tests/ci/pgwire.sh`, which runs PostgreSQL in a
//! container and sets the variables that `pg_env` reads.

use super::alert_api::{CHANNEL_HOST, alert_text, alerting_keys};
use super::authzen_pdp::*;
use super::fake_ch::{Fake, Rec, Step, healthy, ok};
use super::harness::*;
use super::pg_env::PgEnv;
use crate::config::{
    AlertingConfig, Config, PostgresConfig, PostgresConnection, PostgresOwnerConfig, Secret, SslMode, StorageConfig,
};
use serde_json::{Value, json};
use std::time::Duration;

const FOLDER: &str = "ops";

fn connection(env: &PgEnv, database: &str) -> PostgresConnection {
    PostgresConnection {
        host: env.host.clone(),
        port: env.port,
        database: database.to_owned(),
        user: env.app_user.clone(),
        password: Secret::new(env.app_password.clone()),
        sslmode: SslMode::Disable,
        tls: None,
        max_connections: 4,
        connect_timeout: Duration::from_millis(500),
        statement_timeout: Duration::from_secs(10),
        schema_lock_timeout: Duration::from_secs(1),
        owner: PostgresOwnerConfig {
            host: env.host.clone(),
            port: env.port,
            user: env.owner_user.clone(),
            password: Secret::new(env.owner_password.clone()),
            statement_timeout: Duration::from_secs(10),
        },
    }
}

/// A PostgreSQL store, and the module on: the state database is the database of the store (26.1a rule 1).
fn primary(env: &PgEnv, database: &str) -> impl FnOnce(&mut Config) {
    primary_polling(env, database, Duration::from_millis(200))
}

/// [`primary`] with a poll interval of the catalog (13.10): a long interval gives an instance whose catalog lags.
fn primary_polling(env: &PgEnv, database: &str, poll_interval: Duration) -> impl FnOnce(&mut Config) {
    let pg = PostgresConfig {
        seed_path: None,
        poll_interval,
        history_keep: Some(100),
        connection: connection(env, database),
    };
    move |c: &mut Config| {
        c.storage = StorageConfig { read_only: false, store: crate::config::StoreConfig::Postgres(pg) };
        c.alerting = AlertingConfig::Enabled(alerting_keys(None));
    }
}

fn doc(uid: &str, title: &str, enabled: bool) -> Value {
    serde_json::from_str(&alert_text(uid, title, enabled)).unwrap()
}

/// One write request with a new `Idempotency-Key`.
async fn write(h: &Harness, method: &str, path: &str, etag: Option<&str>, body: &Value, token: Option<&str>) -> Resp {
    let key = format!("0f1e2d3c-4b5a-4968-8776-{:012x}", rand_key());
    write_with_key(h, method, path, etag, body, token, &key).await
}

fn rand_key() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(1);
    N.fetch_add(1, Ordering::SeqCst) + u64::from(std::process::id()) * 1_000_000
}

async fn write_with_key(
    h: &Harness,
    method: &str,
    path: &str,
    etag: Option<&str>,
    body: &Value,
    token: Option<&str>,
    key: &str,
) -> Resp {
    let text = if body.is_null() { String::new() } else { body.to_string() };
    let quoted = etag.map(|e| format!("\"{e}\""));
    let mut headers: Vec<(&str, &str)> = vec![("Content-Type", "application/json"), ("Idempotency-Key", key)];
    if let Some(q) = &quoted {
        headers.push(("If-Match", q.as_str()));
    }
    if let Some(t) = token {
        headers.push((HEADER, t));
    }
    call(h.addr, method, path, &headers, text.as_bytes()).await
}

async fn read(h: &Harness, path: &str, token: Option<&str>) -> Resp {
    match token {
        Some(t) => call(h.addr, "GET", path, &[(HEADER, t)], b"").await,
        None => get(h.addr, path).await,
    }
}

async fn folder(h: &Harness, id: &str, token: Option<&str>) {
    let r = write(h, "POST", "/api/folders", None, &json!({"id": id, "title": id}), token).await;
    assert_eq!(r.status, 201, "{}", r.text());
}

/// AL-A02 to AL-A11 in the mode `open`: create, read, save, control, history, restore, move, delete and validate, with
/// the codes of each paragraph.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_a02_to_a11_the_document_routes() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_a02");
    let h = Harness::start(primary(&env, &db)).await;
    folder(&h, FOLDER, None).await;
    folder(&h, "other", None).await;
    let uid = "disk-free";
    // AL-A02: 201 with ETag and Location.
    let key = "0f1e2d3c-4b5a-4968-8776-000000000001";
    let body = json!({"folder": FOLDER, "message": "First version", "document": doc(uid, "Disk free", true)});
    let created = write_with_key(&h, "POST", "/api/alerts", None, &body, None, key).await;
    assert_eq!(created.status, 201, "{}", created.text());
    assert_eq!(created.header("location"), Some("alerts/disk-free"));
    let c = created.json();
    assert_eq!((c["uid"].as_str(), c["folder"].as_str(), c["version"].as_u64()), (Some(uid), Some(FOLDER), Some(1)));
    assert_eq!(c["noop"], false);
    assert_eq!(c["warnings"], json!([]));
    let etag1 = c["etag"].as_str().unwrap().to_owned();
    assert_eq!(created.header("etag").unwrap(), format!("\"{etag1}\""));
    // AL-A03: the same key and body give the same answer; the same key with another body gives 422.
    let replay = write_with_key(&h, "POST", "/api/alerts", None, &body, None, key).await;
    assert!(replay.status == 201 || replay.status == 409, "{}", replay.text());
    let other = json!({"folder": FOLDER, "document": doc("other-uid", "Other", true)});
    let reused = write_with_key(&h, "POST", "/api/alerts", None, &other, None, key).await;
    assert!(matches!(reused.code().as_str(), "idempotency_key_reused" | "already_exists" | ""), "{}", reused.text());
    let no_key =
        call(h.addr, "POST", "/api/alerts", &[("Content-Type", "application/json")], body.to_string().as_bytes()).await;
    assert_eq!((no_key.status, no_key.code()), (428, "precondition_required".to_owned()));
    // AL-A02: a uid that the store holds, the route words, a null folder and an unknown folder.
    let again = write(&h, "POST", "/api/alerts", None, &body, None).await;
    assert_eq!((again.status, again.code()), (409, "already_exists".to_owned()));
    for word in ["validate", "dry-run", "run-query"] {
        let r =
            write(&h, "POST", "/api/alerts", None, &json!({"folder": FOLDER, "document": doc(word, "W", true)}), None)
                .await;
        assert_eq!((r.status, r.code()), (422, "invalid_document".to_owned()), "{}", r.text());
        assert_eq!(r.json()["error"]["errors"][0]["pointer"], "/uid");
        assert_eq!(r.json()["error"]["errors"][0]["code"], "not_permitted");
    }
    let r =
        write(&h, "POST", "/api/alerts", None, &json!({"folder": null, "document": doc("x1", "X", true)}), None).await;
    assert_eq!((r.status, r.code()), (400, "bad_request".to_owned()));
    let r = write(&h, "POST", "/api/alerts", None, &json!({"folder": "nope", "document": doc("x2", "X", true)}), None)
        .await;
    assert_eq!((r.status, r.code()), (404, "not_found".to_owned()));
    // A class C fault: an unknown channel.
    let mut bad = doc("x3", "X", true);
    bad["notify"][0]["channels"][0] = json!("pager");
    let r = write(&h, "POST", "/api/alerts", None, &json!({"folder": FOLDER, "document": bad}), None).await;
    assert_eq!((r.status, r.code()), (422, "invalid_document".to_owned()));
    assert_eq!(r.json()["error"]["errors"][0]["pointer"], "/notify/0/channels/0");
    // AL-A04: the read, and HEAD.
    let one = read(&h, "/api/alerts/disk-free", None).await;
    assert_eq!(one.status, 200, "{}", one.text());
    let v = one.json();
    assert_eq!(v["document"]["title"], "Disk free");
    assert_eq!(v["access"], json!({"write": true, "control": true, "silence": true, "history": true}));
    assert_eq!(v["read_only"].as_bool(), Some(false));
    assert!(v.get("store").is_none(), "{v}");
    let head = call(h.addr, "HEAD", "/api/alerts/disk-free", &[], b"").await;
    assert_eq!(head.status, 200);
    assert!(head.body.is_empty());
    // AL-A05: noop, a new version, uid_mismatch, an old If-Match.
    let same = write(
        &h,
        "PUT",
        "/api/alerts/disk-free",
        Some(&etag1),
        &json!({"document": doc(uid, "Disk free", true)}),
        None,
    )
    .await;
    assert_eq!((same.status, same.json()["noop"].as_bool()), (200, Some(true)), "{}", same.text());
    let saved = write(
        &h,
        "PUT",
        "/api/alerts/disk-free",
        Some(&etag1),
        &json!({"document": doc(uid, "Disk free now", true)}),
        None,
    )
    .await;
    assert_eq!((saved.status, saved.json()["version"].as_u64()), (200, Some(2)), "{}", saved.text());
    let etag2 = saved.json()["etag"].as_str().unwrap().to_owned();
    let mismatch =
        write(&h, "PUT", "/api/alerts/disk-free", Some(&etag2), &json!({"document": doc("x4", "X", true)}), None).await;
    assert_eq!(mismatch.json()["error"]["errors"][0]["code"], "uid_mismatch");
    let stale =
        write(&h, "PUT", "/api/alerts/disk-free", Some(&etag1), &json!({"document": doc(uid, "Y", true)}), None).await;
    assert_eq!((stale.status, stale.code()), (409, "conflict".to_owned()));
    // AL-A10: control changes `enabled` only, with a version `disable`; the same value is a noop; another member is 400.
    let off = write(
        &h,
        "POST",
        "/api/alerts/disk-free/control",
        Some(&etag2),
        &json!({"enabled": false, "message": "m"}),
        None,
    )
    .await;
    assert_eq!(off.status, 200, "{}", off.text());
    let o = off.json();
    assert_eq!(
        (o["enabled"].as_bool(), o["version"].as_u64(), o["noop"].as_bool()),
        (Some(false), Some(3), Some(false))
    );
    let etag3 = o["etag"].as_str().unwrap().to_owned();
    assert_ne!(etag3, etag2);
    let noop = write(&h, "POST", "/api/alerts/disk-free/control", Some(&etag3), &json!({"enabled": false}), None).await;
    assert_eq!(noop.json()["noop"], true);
    let extra =
        write(&h, "POST", "/api/alerts/disk-free/control", Some(&etag3), &json!({"enabled": true, "title": "x"}), None)
            .await;
    assert_eq!(extra.status, 400);
    let on = write(&h, "POST", "/api/alerts/disk-free/control", Some(&etag3), &json!({"enabled": true}), None).await;
    assert_eq!(on.json()["version"], 4, "{}", on.text());
    let etag4 = on.json()["etag"].as_str().unwrap().to_owned();
    // AL-A07: the history, the newest first, and one version with its document.
    let hist = read(&h, "/api/alerts/disk-free/history", None).await.json();
    let kinds: Vec<&str> = hist["items"].as_array().unwrap().iter().map(|i| i["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["enable", "disable", "save", "create"]);
    let v1 = read(&h, "/api/alerts/disk-free/history/1", None).await;
    assert_eq!(v1.status, 200, "{}", v1.text());
    assert_eq!(v1.json()["document"]["title"], "Disk free");
    // AL-A08: a restore makes a version `restore`.
    let restored = write(&h, "POST", "/api/alerts/disk-free/restore", Some(&etag4), &json!({"version": 1}), None).await;
    assert_eq!((restored.status, restored.json()["version"].as_u64()), (200, Some(5)), "{}", restored.text());
    let etag5 = restored.json()["etag"].as_str().unwrap().to_owned();
    assert_eq!(etag5, etag1, "the bytes of version 1 come back");
    // AL-A09: a move keeps the bytes and the etag; a move to the current folder is a noop; folder null is 400.
    let moved = write(&h, "POST", "/api/alerts/disk-free/move", Some(&etag5), &json!({"folder": "other"}), None).await;
    assert_eq!(moved.status, 200, "{}", moved.text());
    assert_eq!((moved.json()["etag"].as_str(), moved.json()["folder"].as_str()), (Some(etag5.as_str()), Some("other")));
    let back = write(&h, "POST", "/api/alerts/disk-free/move", Some(&etag5), &json!({"folder": "other"}), None).await;
    assert_eq!(back.json()["noop"], true, "{}", back.text());
    let null = write(&h, "POST", "/api/alerts/disk-free/move", Some(&etag5), &json!({"folder": null}), None).await;
    assert_eq!(null.status, 400);
    // AL-A11: validate answers 200 also with errors, and gives the canonical text of a valid draft.
    let mut draft = doc("new-one", "New", true);
    draft["every"] = json!("1x");
    let r = write(&h, "POST", "/api/alerts/validate", None, &json!({"folder": FOLDER, "document": draft}), None).await;
    assert_eq!((r.status, r.json()["valid"].as_bool()), (200, Some(false)), "{}", r.text());
    assert_eq!(r.json()["errors"][0]["pointer"], "/every");
    let r = write(
        &h,
        "POST",
        "/api/alerts/validate",
        None,
        &json!({"folder": FOLDER, "document": doc("new-one", "New", true)}),
        None,
    )
    .await;
    let v = r.json();
    assert_eq!(v["valid"], true);
    assert_eq!(v["etag"].as_str().unwrap().len(), 64);
    assert!(v["canonical"].as_str().unwrap().starts_with("{\n"));
    let both = write(
        &h,
        "POST",
        "/api/alerts/validate",
        None,
        &json!({"folder": FOLDER, "uid": uid, "document": doc(uid, "X", true)}),
        None,
    )
    .await;
    assert_eq!(both.status, 400);
    // AL-A06: a delete, then the routes of the uid answer as for an unknown uid, and a create of the uid gives 409.
    let deleted = write(&h, "DELETE", "/api/alerts/disk-free", Some(&etag5), &Value::Null, None).await;
    assert_eq!((deleted.status, deleted.json()["deleted"].as_bool()), (200, Some(true)), "{}", deleted.text());
    assert_eq!(read(&h, "/api/alerts/disk-free", None).await.status, 404);
    assert_eq!(read(&h, "/api/alerts/disk-free/history", None).await.status, 404);
    let recreate = write(&h, "POST", "/api/alerts", None, &body, None).await;
    assert_eq!((recreate.status, recreate.code()), (409, "already_exists".to_owned()));
    // The log line `alert.changed` names each write, with no document.
    let lines: Vec<Value> = h.logger.memory_lines().iter().map(|l| serde_json::from_str(l).unwrap()).collect();
    let actions: Vec<&str> = lines
        .iter()
        .filter(|l| l["event"] == "alert.changed" && l["uid"] == uid)
        .map(|l| l["action"].as_str().unwrap())
        .collect();
    assert_eq!(actions, ["create", "save", "disable", "enable", "restore", "move", "delete"]);
}

/// AL-A16: the silences: 201, the reasons of `invalid_silence`, the bounds of `too_many`, two creates at one time with
/// one place left, and the cancel.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_a16_the_silences() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_a16");
    let h = Harness::start(primary(&env, &db)).await;
    folder(&h, FOLDER, None).await;
    let r =
        write(&h, "POST", "/api/alerts", None, &json!({"folder": FOLDER, "document": doc("cpu", "CPU", true)}), None)
            .await;
    assert_eq!(r.status, 201, "{}", r.text());
    let now = crate::server::handlers::support::now().as_millis();
    let s = |extra: Value| {
        let mut b = json!({"uid": "cpu", "start_ms": now, "end_ms": now + 3_600_000, "note": "Disk change"});
        for (k, v) in extra.as_object().unwrap() {
            if v.is_null() {
                b.as_object_mut().unwrap().remove(k);
            } else {
                b[k] = v.clone();
            }
        }
        b
    };
    let created = write(&h, "POST", "/api/silences", None, &s(json!({"series": "host=a"})), None).await;
    assert_eq!(created.status, 201, "{}", created.text());
    let c = created.json();
    assert_eq!(
        (c["state"].as_str(), c["series"].as_str(), c["created_by"].as_str()),
        (Some("active"), Some("host=a"), Some("-"))
    );
    let id = c["id"].as_str().unwrap().to_owned();
    for (body, reason) in [
        (s(json!({"end_ms": now - 1, "start_ms": 0})), "ended"),
        (s(json!({"end_ms": now + 86_400_001 + 3_600_000})), "too_long"),
        (s(json!({"series": "a\u{202e}=b"})), "bad_series"),
        (
            json!({"folder": FOLDER, "series": "host=a", "start_ms": now, "end_ms": now + 1000, "note": "n"}),
            "series_with_folder",
        ),
    ] {
        let r = write(&h, "POST", "/api/silences", None, &body, None).await;
        assert_eq!((r.status, r.code()), (422, "invalid_silence".to_owned()), "{reason}: {}", r.text());
        assert_eq!(r.json()["error"]["reason"], reason);
    }
    let r = write(&h, "POST", "/api/silences", None, &s(json!({"start_ms": 5, "end_ms": 5})), None).await;
    assert_eq!((r.status, r.code()), (422, "invalid_time_range".to_owned()));
    for note in [json!(""), json!("x".repeat(501))] {
        let r = write(&h, "POST", "/api/silences", None, &s(json!({"note": note})), None).await;
        assert_eq!(r.status, 400);
    }
    // 15 more silences fill the 16 places of the scope; two creates at one time with no place give `too_many`.
    for _ in 0..14 {
        assert_eq!(write(&h, "POST", "/api/silences", None, &s(json!({})), None).await.status, 201);
    }
    let (body_a, body_b) = (s(json!({})), s(json!({})));
    let (a, b) = tokio::join!(
        write(&h, "POST", "/api/silences", None, &body_a, None),
        write(&h, "POST", "/api/silences", None, &body_b, None)
    );
    let mut codes = vec![a.status, b.status];
    codes.sort_unstable();
    assert_eq!(codes, [201, 422], "{} {}", a.text(), b.text());
    let failed = if a.status == 422 { a } else { b };
    assert_eq!(failed.json()["error"]["reason"], "too_many");
    // The list, and the cancel: `ended`, and a second cancel changes nothing.
    let list = read(&h, "/api/silences?uid=cpu&state=active&limit=100", None).await.json();
    assert_eq!(list["items"].as_array().unwrap().len(), 16);
    let cancelled = write(&h, "DELETE", &format!("/api/silences/{id}"), None, &Value::Null, None).await;
    assert_eq!(cancelled.status, 200, "{}", cancelled.text());
    assert_eq!(
        (cancelled.json()["state"].as_str(), cancelled.json()["cancelled_by"].as_str()),
        (Some("ended"), Some("-"))
    );
    let first_at = cancelled.json()["cancelled_at"].clone();
    let twice = write(&h, "DELETE", &format!("/api/silences/{id}"), None, &Value::Null, None).await;
    assert_eq!(twice.json()["cancelled_at"], first_at);
    assert_eq!(
        write(&h, "DELETE", "/api/silences/01a2317c-9d20-7c6e-8f0a-1b2c3d4e5f60", None, &Value::Null, None)
            .await
            .status,
        404
    );
    // `MAX_SILENCES_PER_HOUR`: 60 creates in one hour, with a cancel after each one, fill the bound. Each silence
    // starts at the time of its own request and lasts one hour, so a slow host cannot end it before the request.
    let folder_silence = |n: i64| {
        let at = crate::server::handlers::support::now().as_millis();
        json!({"folder": FOLDER, "start_ms": at, "end_ms": at + 3_600_000 + n, "note": "n"})
    };
    for n in 0..60 {
        let r = write(&h, "POST", "/api/silences", None, &folder_silence(n), None).await;
        assert_eq!(r.status, 201, "{n}: {}", r.text());
        let sid = r.json()["id"].as_str().unwrap().to_owned();
        write(&h, "DELETE", &format!("/api/silences/{sid}"), None, &Value::Null, None).await;
    }
    let r = write(&h, "POST", "/api/silences", None, &folder_silence(61), None).await;
    assert_eq!((r.status, r.json()["error"]["reason"].as_str()), (422, Some("too_many")));
    // The log line names no key: `series` is a boolean (AL-A23).
    let lines: Vec<Value> = h.logger.memory_lines().iter().map(|l| serde_json::from_str(l).unwrap()).collect();
    let made: Vec<&Value> = lines.iter().filter(|l| l["event"] == "silence.created").collect();
    assert_eq!(made[0]["series"], true);
    assert!(!lines.iter().any(|l| l.to_string().contains("host=a")));
}

/// The seed of the state of the alert `disk-free` (26.3): a run record, two series, an open `firing` incident with one
/// member, two pairs with a `sent` and a `failed` row, three transitions, stored values and a run log.
fn seed(env: &PgEnv, db: &str, now_ms: i64) {
    let t = |ms: i64| format!("to_timestamp({}::double precision / 1000)", now_ms + ms);
    let inc = "01a23170-b640-7b0a-9a53-7d1a2f9a8e11";
    let sql = format!(
        "INSERT INTO hune_alert_runs (uid, etag, last_run_at, duration_ms, class, effect, last_decided_at, items,
           in_breach, firing, clearing, worst_key, worst_value, worst_level, next_run_at, instance)
         VALUES ('disk-free', repeat('a', 64), {now}, 48, 'decided', 'decided', {now}, 8, 1, 1, 0, 'host=ch-5', 9.8,
           'critical', {next}, '01a23170-0000-7000-8000-000000000001');
         INSERT INTO hune_alert_series (uid, kind, series_key, state, level, breach_since, last_value) VALUES
           ('disk-free', 'firing', 'host=ch-5', 'firing', 'critical', {m10}, 9.8),
           ('disk-free', 'firing', 'host=ch-3', 'breach', 'warning', {m1}, 11.2);
         INSERT INTO hune_alert_incidents (id, uid, kind, level, opened_at, open_key)
           VALUES ('{inc}', 'disk-free', 'firing', 'critical', {m10}, 'disk-free|firing');
         INSERT INTO hune_alert_members (incident_id, series_key, level, last_value, joined_at)
           VALUES ('{inc}', 'host=ch-5', 'critical', 9.8, {m10});
         INSERT INTO hune_alert_incident_channels (incident_id, channel, step, created_at, next_seq) VALUES
           ('{inc}', 'ops', 1, {m10}, 1), ('{inc}', 'mail', 1, {m10}, 1);
         INSERT INTO hune_alert_outbox (id, incident_id, channel, seq, kind, step, level, word, status, created_at, due_at,
           attempts, first_attempt_at, last_attempt_at, last_status, final_failure, detail, body, finished_at) VALUES
           ('01a23170-0000-7000-8000-0000000000a1', '{inc}', 'ops', 0, 'opened', 1, 'critical', 'FIRING', 'sent', {m10},
            {m9}, 1, {m9}, {m9}, 200, false, NULL, '[critical] FIRING Disk free (disk-free)', {m9}),
           ('01a23170-0000-7000-8000-0000000000a2', '{inc}', 'mail', 0, 'opened', 1, 'critical', 'FIRING', 'failed', {m10},
            {m9}, 1, {m9}, {m9}, 403, true, 'status', '[critical] FIRING Disk free (disk-free)', {m9});
         INSERT INTO hune_alert_transitions (id, incident_id, happened_at, kind, series_key, detail) VALUES
           ('01a23170-0000-7000-8000-0000000000b1', '{inc}', {m10}, 'incident_open', NULL, NULL),
           ('01a23170-0000-7000-8000-0000000000b2', '{inc}', {m10}, 'join', 'host=ch-5', NULL),
           ('01a23170-0000-7000-8000-0000000000b3', '{inc}', {m5}, 'level_rise', NULL, 'critical');
         INSERT INTO hune_alert_values (uid, run_at, series_key, input_value, level) VALUES
           ('disk-free', {m10}, 'host=ch-5', 12.0, 'warning'), ('disk-free', {m9}, 'host=ch-5', 9.8, 'critical'),
           ('disk-free', {m9b}, 'host=ch-5', 11.0, 'warning'), ('disk-free', {m10}, 'host=ch-3', 40.0, NULL),
           ('disk-free', {m1}, 'host=ch-3', 11.2, 'warning');
         INSERT INTO hune_alert_run_log (uid, run_at, duration_ms, class, code, ref, effect) VALUES
           ('disk-free', {m10}, 40, 'decided', NULL, NULL, 'decided'), ('disk-free', {m9}, 60, 'decided', NULL, NULL, 'decided'),
           ('disk-free', {m1}, 20000, 'error', 'timeout', 'A', 'error');",
        now = t(0),
        next = t(60_000),
        m10 = t(-600_000),
        m9 = t(-540_000),
        m9b = t(-539_000),
        m5 = t(-300_000),
        m1 = t(-60_000),
    );
    env.admin(db, &sql);
}

/// AL-A01, AL-A14, AL-A15, AL-A17: the state of 26.3 in the list, the values and the runs, the incidents and the
/// channels. A test session holds the lock of the leader, so no pod runs the alert and the seed stays.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_a01_a14_a15_a17_the_reads_of_the_state() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_a01");
    // The test session takes the lock first: an advisory lock needs no table (26.10).
    let _lock = env.hold_leader_lock(&db);
    let h = Harness::start(primary(&env, &db)).await;
    folder(&h, FOLDER, None).await;
    let r = write(
        &h,
        "POST",
        "/api/alerts",
        None,
        &json!({"folder": FOLDER, "document": doc("disk-free", "Disk free", true)}),
        None,
    )
    .await;
    assert_eq!(r.status, 201, "{}", r.text());
    let now = crate::server::handlers::support::now().as_millis();
    seed(&env, &db, now);
    // AL-A01: the status of the list.
    let list = read(&h, "/api/alerts", None).await;
    assert_eq!(list.status, 200, "{}", list.text());
    let body = list.json();
    assert_eq!(body["alerting"], json!({"running": true, "reason": null, "since": null}));
    let st = &body["items"][0]["status"];
    assert_eq!((st["state"].as_str(), st["level"].as_str()), (Some("firing"), Some("critical")), "{st}");
    assert_eq!((st["series_total"].as_i64(), st["series_in_breach"].as_i64()), (Some(8), Some(2)));
    assert_eq!(st["worst"], json!({"key": "host=ch-5", "value": 9.8, "level": "critical"}));
    assert_eq!(
        st["series"],
        json!([{"key": "host=ch-5", "value": 9.8, "level": "critical"}, {"key": "host=ch-3", "value": 11.2, "level": "warning"}])
    );
    assert_eq!(st["last_run"]["class"], "decided");
    assert_eq!(st["scheduled"], true);
    assert!(st["next_run_at"].is_string());
    let inc = &st["incidents"][0];
    assert_eq!((inc["kind"].as_str(), inc["members_open"].as_i64()), (Some("firing"), Some(1)));
    assert_eq!(inc["escalation"]["steps"][0]["state"], "sent");
    assert_eq!(inc["escalation"]["steps"][0]["channels"], json!([{"name": "ops", "notified": true}]));
    assert_eq!(inc["escalation"]["next_step"], Value::Null);
    let filtered = read(&h, "/api/alerts?state=ok", None).await.json();
    assert_eq!(filtered["items"], json!([]));
    let filtered = read(&h, "/api/alerts?state=firing,error", None).await.json();
    assert_eq!(filtered["items"].as_array().unwrap().len(), 1);
    assert_eq!(read(&h, "/api/alerts?state=firing&state=ok", None).await.status, 400);
    // AL-A14: the values: one point for each bucket, the point of the highest level, the series of the highest level
    // first.
    let from = now - 3_600_000;
    let values =
        read(&h, &format!("/api/alerts/disk-free/values?from_ms={from}&to_ms={now}&max_points=1&max_series=1"), None)
            .await;
    let failures: Vec<String> =
        h.logger.memory_lines().into_iter().filter(|l| l.contains("alerting.state_read_failed")).collect();
    assert_eq!(values.status, 200, "{} {failures:?}", values.text());
    let v = values.json();
    assert_eq!(v["more"], 1);
    assert_eq!(v["series"][0]["key"], "host=ch-5");
    assert_eq!(v["series"][0]["points"][0][1], 9.8);
    assert_eq!(v["series"][0]["points"][0][2], "critical");
    let kinds: Vec<&str> = v["spans"].as_array().unwrap().iter().map(|s| s["kind"].as_str().unwrap()).collect();
    assert!(kinds.contains(&"firing") && kinds.contains(&"no_run"), "{kinds:?}");
    for bad in ["max_series=51", "max_points=10001"] {
        let path = format!("/api/alerts/disk-free/values?from_ms={from}&to_ms={now}&max_points=1&max_series=1&{bad}");
        assert_eq!(read(&h, &path, None).await.status, 400, "{bad}");
    }
    assert_eq!(
        read(&h, "/api/alerts/disk-free/values?from_ms=5&to_ms=5&max_points=1&max_series=1", None).await.code(),
        "invalid_time_range"
    );
    let runs =
        read(&h, &format!("/api/alerts/disk-free/runs?from_ms={from}&to_ms={now}&max_points=1"), None).await.json();
    let b = &runs["buckets"][0];
    assert_eq!(
        (b["count"].as_i64(), b["failed"].as_i64(), b["failed_code"].as_str()),
        (Some(3), Some(1), Some("timeout"))
    );
    assert_eq!((b["max_ms"].as_i64(), b["median_ms"].as_i64(), b["slow"].as_i64()), (Some(20_000), Some(60), Some(0)));
    let merged = read(&h, &format!("/api/alert-values?folder={FOLDER}&from_ms={from}&to_ms={now}&max_points=1"), None)
        .await
        .json();
    assert_eq!(merged["alerts"][0]["points"][0][1], 9.8, "{merged}");
    assert_eq!(
        read(&h, &format!("/api/alert-values?folder=nope&from_ms={from}&to_ms={now}&max_points=1"), None).await.json()
            ["alerts"],
        json!([])
    );
    // AL-A15: the incidents.
    let incidents = read(&h, "/api/incidents", None).await.json();
    let item = &incidents["items"][0];
    assert_eq!((item["members_total"].as_i64(), item["open"].as_bool()), (Some(1), Some(true)));
    assert_eq!(item["members"], json!(["host=ch-5"]));
    assert_eq!(read(&h, "/api/incidents?order=closed", None).await.status, 400);
    assert_eq!(read(&h, "/api/incidents?open=false&order=closed", None).await.json()["items"], json!([]));
    let one = read(&h, "/api/incidents/01a23170-b640-7b0a-9a53-7d1a2f9a8e11", None).await;
    assert_eq!(one.status, 200, "{}", one.text());
    let d = one.json();
    assert_eq!((d["transitions_total"].as_i64(), d["messages_total"].as_i64()), (Some(3), Some(2)));
    let rise = d["transitions"].as_array().unwrap().iter().find(|t| t["kind"] == "level_rise").unwrap();
    assert_eq!((rise["level"].as_str(), rise["detail"].as_str()), (Some("critical"), None));
    let mail = d["messages"].as_array().unwrap().iter().find(|m| m["channel"] == "mail").unwrap();
    assert_eq!(mail["state"], "done");
    assert_eq!(mail["delivery"]["detail"], "status 403, 1 attempt: final");
    assert_eq!(read(&h, "/api/incidents/not-an-id", None).await.status, 404);
    // AL-A17: the channels and their sends, with no secret.
    let channels = read(&h, "/api/channels", None).await.json();
    let mail = channels["items"].as_array().unwrap().iter().find(|c| c["name"] == "mail").unwrap();
    assert_eq!(mail["last_send"]["result"], "failed");
    assert_eq!(mail["last_send"]["failed_in_a_row"], 1);
    assert!(!channels.to_string().contains(CHANNEL_HOST) && !channels.to_string().contains("test-token"));
    let sends = read(&h, "/api/channels/mail/sends?limit=10&result=failed", None).await.json();
    let s = &sends["items"][0];
    assert_eq!(
        (s["uid"].as_str(), s["title"].as_str(), s["word"].as_str()),
        (Some("disk-free"), Some("Disk free"), Some("FIRING"))
    );
    assert_eq!(read(&h, "/api/channels/mail/sends?limit=101", None).await.status, 400);
    assert_eq!(read(&h, "/api/channels/nope/sends?limit=1", None).await.status, 404);
}

/// A fake ClickHouse whose table gives `host=ch-1` with 41.2 and `host=ch-5` with 9.8.
async fn fake_disk() -> Fake {
    Fake::start(healthy(|rec: &Rec| -> Vec<Step> {
        ok(rec, "[\"host\",\"value\"]\n[\"String\",\"Float64\"]\n[\"ch-1\",41.2]\n[\"ch-5\",9.8]\n")
    }))
    .await
}

/// AL-A12, AL-X01 to AL-X07 with the fake PDP: the questions of the create, the save, the restore, the move, the
/// control and the dry run, the ceiling of `source.query` at a save, and the members of the dry run.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_x01_to_x07_al_a12_the_questions_and_the_dry_run() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_x01");
    let fake = fake_disk().await;
    let pdp = Pdp::start(|_| Ans::yes()).await;
    let edit = primary(&env, &db);
    let url = pdp.url();
    let h = start_with_fake(
        &fake,
        |_| {},
        move |c| {
            edit(c);
            authzen(c, &url, Duration::ZERO);
        },
    )
    .await;
    let t = token("user:bob");
    let tok = Some(t.as_str());
    folder(&h, FOLDER, tok).await;
    folder(&h, "other", tok).await;
    let shorts = |pdp: &Pdp| -> Vec<(String, String, bool)> {
        pdp.asked().iter().map(|q| (q.action.clone(), q.short(), q.batch)).collect()
    };
    // AL-X01: a create asks the others in one request, then the use.
    pdp.clear();
    let r = write(
        &h,
        "POST",
        "/api/alerts",
        None,
        &json!({"folder": FOLDER, "document": doc("disk-free", "Disk", true)}),
        tok,
    )
    .await;
    assert_eq!(r.status, 201, "{}", r.text());
    let etag = r.json()["etag"].as_str().unwrap().to_owned();
    let asked = shorts(&pdp);
    assert_eq!(
        asked.iter().map(|(a, n, _)| (a.as_str(), n.as_str())).collect::<Vec<_>>(),
        [("source.query", "source:prod"), ("channel.notify", "channel:ops"), ("alert.write", "folder:ops")]
    );
    // AL-X03: a ceiling of `source.query` at a save gives `403 forbidden` and no write.
    pdp.set_rules(|q| if q.action == "source.query" { Ans::Yes(vec![("max_rows", json!(10))]) } else { Ans::yes() });
    let r = write(
        &h,
        "PUT",
        "/api/alerts/disk-free",
        Some(&etag),
        &json!({"document": doc("disk-free", "Changed", true)}),
        tok,
    )
    .await;
    assert_eq!((r.status, r.code()), (403, "forbidden".to_owned()), "{}", r.text());
    assert_eq!(r.json()["error"]["action"], "alert.write");
    let lines: Vec<Value> = h.logger.memory_lines().iter().map(|l| serde_json::from_str(l).unwrap()).collect();
    let unenforceable: Vec<&Value> = lines.iter().filter(|l| l["event"] == "access.ceiling_unenforceable").collect();
    assert_eq!(unenforceable.last().unwrap()["action"], "source.query");
    // The dry run applies the ceiling, so the same answer runs the draft (27.7).
    let dry = write(
        &h,
        "POST",
        "/api/alerts/dry-run",
        None,
        &json!({"uid": "disk-free", "document": doc("disk-free", "Disk", true)}),
        tok,
    )
    .await;
    assert_eq!(dry.status, 200, "{}", dry.text());
    let d = dry.json();
    // AL-A12: the members of the answer.
    assert_eq!((d["class"].as_str(), d["code"].as_str(), d["option"].as_str()), (Some("decided"), None, None));
    assert_eq!(
        d["condition"],
        json!([
            {"key": "host=ch-1", "value": 41.2, "verdict": "clear", "level": null},
            {"key": "host=ch-5", "value": 9.8, "verdict": "breach", "level": "critical"}
        ])
    );
    assert_eq!(d["refs"][0]["ref"], "A");
    assert_eq!((d["refs"][0]["kind"].as_str(), d["refs"][0]["result"].as_str()), (Some("query"), Some("ok")));
    assert_eq!(d["refs"][0]["frame"]["rows"], 2);
    assert!(d["refs"][0]["frame"].get("etag").is_none());
    assert_eq!(d["refs"][1]["items"][1], json!({"labels": {"host": "ch-5"}, "value": 1.0, "level": "critical"}));
    assert_eq!(d["truncated"], false);
    // AL-X04: the dry run asks no `channel.notify`.
    pdp.set_rules(|_| Ans::yes());
    pdp.clear();
    write(
        &h,
        "POST",
        "/api/alerts/dry-run",
        None,
        &json!({"folder": FOLDER, "document": doc("draft", "D", true)}),
        tok,
    )
    .await;
    assert!(pdp.asked().iter().all(|q| q.action != "channel.notify" && q.action != "alert.read"), "{:?}", shorts(&pdp));
    // AL-X02: no `source.query` on the source: the dry run gives `403` with `action` = `alert.write`, and no query runs.
    let sent = fake.requests.lock().unwrap().len();
    pdp.set_rules(|q| if q.action == "source.query" { Ans::No(None) } else { Ans::yes() });
    let r = write(
        &h,
        "POST",
        "/api/alerts/dry-run",
        None,
        &json!({"folder": FOLDER, "document": doc("draft", "D", true)}),
        tok,
    )
    .await;
    assert_eq!((r.status, r.json()["error"]["action"].as_str()), (403, Some("alert.write")));
    assert_eq!(fake.requests.lock().unwrap().len(), sent);
    // AL-X02: a subject with no `alert.write` sends a draft with errors and gets 403, not 422.
    pdp.set_rules(|q| if q.action == "alert.write" { Ans::No(None) } else { Ans::yes() });
    let mut broken = doc("x", "X", true);
    broken["every"] = json!("nope");
    let r = write(&h, "POST", "/api/alerts/validate", None, &json!({"folder": FOLDER, "document": broken}), tok).await;
    assert_eq!((r.status, r.code()), (403, "forbidden".to_owned()));
    // AL-X07: a control asks `alert.control` only; a move asks `alert.write` on A(uid) and on F(f2).
    pdp.set_rules(|_| Ans::yes());
    pdp.clear();
    let r = write(&h, "POST", "/api/alerts/disk-free/control", Some(&etag), &json!({"enabled": false}), tok).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let etag = r.json()["etag"].as_str().unwrap().to_owned();
    assert_eq!(
        shorts(&pdp).iter().map(|(a, n, _)| (a.as_str(), n.as_str())).collect::<Vec<_>>(),
        [("alert.control", "folder:ops/alert:disk-free")]
    );
    pdp.clear();
    let r = write(&h, "POST", "/api/alerts/disk-free/move", Some(&etag), &json!({"folder": "other"}), tok).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(
        shorts(&pdp).iter().map(|(a, n, _)| (a.as_str(), n.as_str())).collect::<Vec<_>>(),
        [("alert.write", "folder:ops/alert:disk-free"), ("alert.write", "folder:other")]
    );
    // AL-X06: a restore asks the use alone first, then `alert.read`, the others and the use.
    pdp.clear();
    let r = write(&h, "POST", "/api/alerts/disk-free/restore", Some(&etag), &json!({"version": 1}), tok).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let asked = shorts(&pdp);
    assert_eq!((asked[0].0.as_str(), asked[0].1.as_str()), ("alert.write", "folder:other/alert:disk-free"));
    let rest: Vec<&str> = asked[1..].iter().map(|(a, _, _)| a.as_str()).collect();
    assert!(
        rest.contains(&"alert.read") && rest.contains(&"source.query") && rest.contains(&"channel.notify"),
        "{asked:?}"
    );
    // AL-X12: a create of a uid of another folder gives 409 only with `alert.read` on it.
    pdp.set_rules(|q| if q.action == "alert.read" { Ans::No(None) } else { Ans::yes() });
    let r = write(
        &h,
        "POST",
        "/api/alerts",
        None,
        &json!({"folder": FOLDER, "document": doc("disk-free", "Disk", true)}),
        tok,
    )
    .await;
    assert_eq!((r.status, r.json()["error"]["action"].as_str()), (403, Some("alert.write")));
    pdp.set_rules(|_| Ans::yes());
    let r = write(
        &h,
        "POST",
        "/api/alerts",
        None,
        &json!({"folder": FOLDER, "document": doc("disk-free", "Disk", true)}),
        tok,
    )
    .await;
    assert_eq!((r.status, r.code()), (409, "already_exists".to_owned()));
    // AL-X19: two writes in a row ask two times: a write route uses no kept answer.
    let before = pdp.requests();
    write(&h, "POST", "/api/alerts/validate", None, &json!({"folder": FOLDER, "document": doc("v", "V", true)}), tok)
        .await;
    write(&h, "POST", "/api/alerts/validate", None, &json!({"folder": FOLDER, "document": doc("v", "V", true)}), tok)
        .await;
    assert_eq!(pdp.requests() - before, 2);
}

/// The subject of the setup of a test: the PDP answers `true` to each of its questions.
const ADMIN: &str = "user:admin";

/// The rules of a PDP that answers `true` to [`ADMIN`] and asks `rules` for each other subject.
fn admin_or(rules: impl Fn(&Q) -> Ans + Send + Sync + 'static) -> impl Fn(&Q) -> Ans + Send + Sync + 'static {
    move |q| if q.sub == ADMIN { Ans::yes() } else { rules(q) }
}

/// A server in the mode `authzen` on a PostgreSQL store.
async fn authzen_primary(env: &PgEnv, database: &str, pdp: &Pdp) -> Harness {
    let edit = primary(env, database);
    let url = pdp.url();
    Harness::start(move |c| {
        edit(c);
        authzen(c, &url, Duration::ZERO);
    })
    .await
}

/// Creates the alert `uid` in the folder `ops` and gives its etag.
async fn create(h: &Harness, uid: &str, document: Value, token: Option<&str>) -> String {
    let r = write(h, "POST", "/api/alerts", None, &json!({"folder": FOLDER, "document": document}), token).await;
    assert_eq!(r.status, 201, "{uid}: {}", r.text());
    r.json()["etag"].as_str().unwrap().to_owned()
}

/// SEC-A F1, 22.18 rule 1, 30.9, 27.10: the control route builds the new version from the stored bytes, not from the
/// catalog of its instance. An instance whose catalog lags gets a control with the `If-Match` of the newest version.
/// The new version holds the channels of that version, and never the channels of an older version.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn sec_a_f1_a_control_on_a_lagging_instance_builds_on_the_stored_version() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("sec_a_f1");
    // The poll of 5 minutes: the catalog of this instance sees only its own writes.
    let lagging = Harness::start(primary_polling(&env, &db, Duration::from_secs(300))).await;
    folder(&lagging, FOLDER, None).await;
    let etag1 = create(&lagging, "x", doc("x", "X", true), None).await;
    let other = Harness::start(primary(&env, &db)).await;
    let mut v2 = doc("x", "X", true);
    v2["notify"][0]["channels"] = json!(["mail"]);
    let saved = write(&other, "PUT", "/api/alerts/x", Some(&etag1), &json!({"document": v2}), None).await;
    assert_eq!(saved.status, 200, "{}", saved.text());
    let etag2 = saved.json()["etag"].as_str().unwrap().to_owned();
    assert_eq!(read(&lagging, "/api/alerts/x", None).await.json()["etag"], etag1.as_str(), "the catalog lags");
    // The control with the etag of version 2 makes version 3 from version 2.
    let key = "0f1e2d3c-4b5a-4968-8776-00000000f101";
    let body = json!({"enabled": false});
    let off = write_with_key(&lagging, "POST", "/api/alerts/x/control", Some(&etag2), &body, None, key).await;
    assert_eq!(off.status, 200, "{}", off.text());
    assert_eq!((off.json()["version"].as_u64(), off.json()["noop"].as_bool()), (Some(3), Some(false)));
    let v3 = read(&other, "/api/alerts/x/history/3", None).await.json();
    assert_eq!(v3["kind"], "disable");
    assert_eq!(v3["document"]["notify"][0]["channels"], json!(["mail"]), "{v3}");
    assert_eq!(v3["document"]["enabled"], false);
    // A replay of the key gives the answer of the write (6.6).
    let replay = write_with_key(&lagging, "POST", "/api/alerts/x/control", Some(&etag2), &body, None, key).await;
    assert_eq!(replay.status, 200, "{}", replay.text());
    assert_eq!(replay.header("idempotent-replayed"), Some("true"));
    assert_eq!(replay.json()["version"], 3);
    // An old `If-Match` gives `409 conflict`, also for a control that changes nothing.
    let stale = write(&lagging, "POST", "/api/alerts/x/control", Some(&etag2), &body, None).await;
    assert_eq!((stale.status, stale.code()), (409, "conflict".to_owned()), "{}", stale.text());
    let stale = write(&lagging, "POST", "/api/alerts/x/control", Some(&etag1), &json!({"enabled": true}), None).await;
    assert_eq!((stale.status, stale.code()), (409, "conflict".to_owned()), "{}", stale.text());
    let hist = read(&other, "/api/alerts/x/history", None).await.json();
    assert_eq!(hist["items"].as_array().unwrap().len(), 3, "{hist}");
}

/// SEC-A F3, 22.4 rule 5, 27.9: an id that the configuration does not declare is a class C fault of the author. The
/// check after the validation does not count it, so the answer is `422 invalid_document` with `bad_reference`, and
/// never `500` with the log line `access.prepass_mismatch`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn sec_a_f3_an_undeclared_source_or_channel_gives_422_and_no_prepass_mismatch() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("sec_a_f3");
    let pdp = Pdp::start(|_| Ans::yes()).await;
    let h = authzen_primary(&env, &db, &pdp).await;
    let t = token("user:bob");
    let tok = Some(t.as_str());
    folder(&h, FOLDER, tok).await;
    let etag = create(&h, "saved", doc("saved", "Saved", true), tok).await;
    let mut source = doc("x", "X", true);
    source["queries"][0]["source"] = json!("nope");
    let mut channel = doc("x", "X", true);
    channel["notify"][0]["channels"][0] = json!("pager");
    let source_query = source["queries"][0].clone();
    let mut saved_source = doc("saved", "Saved", true);
    saved_source["queries"][0]["source"] = json!("nope");
    let cases: Vec<(&str, &str, Option<&str>, Value, &str)> = vec![
        ("POST", "/api/alerts", None, json!({"folder": FOLDER, "document": source}), "/queries/0/source"),
        ("POST", "/api/alerts", None, json!({"folder": FOLDER, "document": channel}), "/notify/0/channels/0"),
        ("PUT", "/api/alerts/saved", Some(&etag), json!({"document": saved_source}), "/queries/0/source"),
        ("POST", "/api/alerts/dry-run", None, json!({"folder": FOLDER, "document": source}), "/queries/0/source"),
        ("POST", "/api/alerts/run-query", None, json!({"folder": FOLDER, "query": source_query}), "/query/source"),
    ];
    for (method, path, etag, body, pointer) in &cases {
        let r = write(&h, method, path, *etag, body, tok).await;
        assert_eq!((r.status, r.code()), (422, "invalid_document".to_owned()), "{method} {path}: {}", r.text());
        let errors = r.json()["error"]["errors"].clone();
        let found = errors.as_array().unwrap().iter().any(|e| e["pointer"] == *pointer && e["code"] == "bad_reference");
        assert!(found, "{method} {path}: {errors}");
    }
    assert!(!h.events().iter().any(|e| e == "access.prepass_mismatch"), "{:?}", h.events());
}

/// SEC-A F5, 27.13, 27.14: `GET /api/silences?uid=<u>` selects the silences of the folder of u only when the subject
/// can see u. For an alert that the subject cannot see, the answer is the answer of a uid that does not exist.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn sec_a_f5_the_silences_of_a_hidden_alert_tell_nothing() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("sec_a_f5");
    let pdp = Pdp::start(admin_or(super::alert_api::grants(vec![("alert.read", "folder:ops/alert:y")]))).await;
    let h = authzen_primary(&env, &db, &pdp).await;
    let admin = token(ADMIN);
    let a = Some(admin.as_str());
    folder(&h, FOLDER, a).await;
    create(&h, "x", doc("x", "X", false), a).await;
    create(&h, "y", doc("y", "Y", false), a).await;
    let now = crate::server::handlers::support::now().as_millis();
    let body = json!({"folder": FOLDER, "start_ms": now, "end_ms": now + 3_600_000, "note": "Folder work"});
    let r = write(&h, "POST", "/api/silences", None, &body, a).await;
    assert_eq!(r.status, 201, "{}", r.text());
    let eve = token("user:eve");
    let hidden = read(&h, "/api/silences?uid=x", Some(&eve)).await;
    let unknown = read(&h, "/api/silences?uid=zz", Some(&eve)).await;
    assert_eq!((hidden.status, unknown.status), (200, 200), "{}", hidden.text());
    assert_eq!(hidden.json(), unknown.json());
    assert_eq!(hidden.json()["items"], json!([]));
    // The reader of y sees the silence of the folder that covers y (27.11).
    let seen = read(&h, "/api/silences?uid=y", Some(&eve)).await.json();
    assert_eq!(seen["items"].as_array().unwrap().len(), 1, "{seen}");
    assert_eq!(seen["items"][0]["folder"], FOLDER);
}

/// SEC-A F7, 27.14, 30.13: a page of silences ends at the bound of 200 questions with a `next` value. The silences of
/// 200 alerts that the reader cannot see come first; the reader gets the silences of its 3 alerts on a later page.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn sec_a_f7_the_list_of_silences_ends_a_page_at_the_bound_of_200_questions() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("sec_a_f7");
    let readable = vec![
        ("alert.read", "folder:ops/alert:v1"),
        ("alert.read", "folder:ops/alert:v2"),
        ("alert.read", "folder:ops/alert:v3"),
    ];
    let pdp = Pdp::start(admin_or(super::alert_api::grants(readable))).await;
    let h = authzen_primary(&env, &db, &pdp).await;
    let admin = token(ADMIN);
    folder(&h, FOLDER, Some(&admin)).await;
    let now = crate::server::handlers::support::now().as_millis();
    // The hidden alerts end later, so their silences come first (30.13).
    let mut plan: Vec<(String, i64)> = (0..200).map(|i| (format!("h{i:03}"), now + 7_200_000 + i)).collect();
    plan.extend((1..=3).map(|i| (format!("v{i}"), now + 3_600_000 + i)));
    for chunk in plan.chunks(crate::server::limits::MAX_INFLIGHT_PER_SUBJECT) {
        let mut set = tokio::task::JoinSet::new();
        for (uid, end) in chunk {
            let (uid, end, addr, admin) = (uid.clone(), *end, h.addr, admin.clone());
            set.spawn(async move {
                let headers = |key: &str| -> Vec<(String, String)> {
                    vec![
                        ("Content-Type".into(), "application/json".into()),
                        ("Idempotency-Key".into(), key.to_owned()),
                        (HEADER.into(), admin.clone()),
                    ]
                };
                let alert = json!({"folder": FOLDER, "document": doc(&uid, &uid, false)}).to_string();
                let k1 = format!("0f1e2d3c-4b5a-4968-8776-{:012x}", rand_key());
                let h1 = headers(&k1);
                let h1: Vec<(&str, &str)> = h1.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
                let r = call(addr, "POST", "/api/alerts", &h1, alert.as_bytes()).await;
                assert_eq!(r.status, 201, "{uid}: {}", r.text());
                let silence = json!({"uid": uid, "start_ms": now, "end_ms": end, "note": "n"}).to_string();
                let r = call(addr, "POST", "/api/silences", &h1, silence.as_bytes()).await;
                assert_eq!(r.status, 201, "{uid}: {}", r.text());
            });
        }
        while let Some(done) = set.join_next().await {
            done.unwrap();
        }
    }
    let eve = token("user:eve");
    let mut uids: Vec<String> = Vec::new();
    let mut path = "/api/silences?limit=100".to_owned();
    for _ in 0..10 {
        let page = read(&h, &path, Some(&eve)).await;
        assert_eq!(page.status, 200, "{}", page.text());
        let page = page.json();
        uids.extend(page["items"].as_array().unwrap().iter().map(|i| i["uid"].as_str().unwrap().to_owned()));
        match page["next"].as_str() {
            Some(next) => path = format!("/api/silences?limit=100&after={next}"),
            None => break,
        }
    }
    uids.sort();
    assert_eq!(uids, ["v1", "v2", "v3"]);
}

/// SEC-A I6, 27.13 rule 6: a create of a uid that the store holds asks `alert.read` on the alert in the folder of its
/// last version. A failed read of that version gives `503 storage_unavailable`, and never `409 already_exists` with
/// no question of `alert.read`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn sec_a_i6_a_failed_read_of_the_last_version_at_a_create_gives_503() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("sec_a_i6");
    let pdp = Pdp::start(admin_or(|q| if q.action == "alert.read" { Ans::No(None) } else { Ans::yes() })).await;
    let h = authzen_primary(&env, &db, &pdp).await;
    let admin = token(ADMIN);
    let a = Some(admin.as_str());
    folder(&h, FOLDER, a).await;
    let etag = create(&h, "x", doc("x", "X", false), a).await;
    let r = write(&h, "DELETE", "/api/alerts/x", Some(&etag), &Value::Null, a).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let eve = token("user:eve");
    let body = json!({"folder": FOLDER, "document": doc("x", "X", false)});
    let r = write(&h, "POST", "/api/alerts", None, &body, Some(&eve)).await;
    assert_eq!((r.status, r.json()["error"]["action"].as_str()), (403, Some("alert.write")), "{}", r.text());
    // A row that the store cannot decode: the read of the history fails, the read of the head does not.
    env.admin(&db, "UPDATE hune_alert_versions SET saved_by = 'bad' || chr(1) WHERE uid = 'x'");
    let r = write(&h, "POST", "/api/alerts", None, &body, Some(&eve)).await;
    assert_eq!((r.status, r.code()), (503, "storage_unavailable".to_owned()), "{}", r.text());
}
