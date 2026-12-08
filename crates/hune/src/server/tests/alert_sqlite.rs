// SPDX-License-Identifier: MIT OR Apache-2.0
//! The alert module with the state in a SQLite file (26.1b, release 0.10.0), with no PostgreSQL server: the process is
//! the leader, the routes read and write the file, and a read-only volume keeps its alert state in `alerting.state_path`.
//! The ClickHouse source and the channel are fake servers on `127.0.0.1`: a test reaches no real network.
//!
//! The tests cover the leader from the start to a send (AL-C10 on SQLite), the routes of the alert files on a writable
//! volume, the refusal on a read-only volume, the state writes of a read-only volume, the toggles of the charts for a
//! volume store, and the three refusals to start when a lock is held.

use super::alerting_channels::portal;
use super::alerting_pg::{alert_json, cell, eventually, fake_cpu, keys, named, wait_leader};
use super::api::{etag_of, key};
use super::fake_ch::Fake;
use super::fake_channels::{FakeHttp, Reply};
use super::harness::*;
use crate::config::{AlertingConfig, ChannelConfig, Config, SqlitePathSource, SqliteState, StateConfig};
use crate::server::lifecycle;
use crate::server::startup;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const FOLDER: &str = "ops";

/// The folder `ops` of a volume, with one dashboard (a read-only volume must hold a document).
pub(super) fn ops_folder(root: &Path) {
    std::fs::create_dir_all(root.join(FOLDER)).unwrap();
    std::fs::write(root.join(FOLDER).join("_folder.json"), hune_core::document::folder_file_bytes("Ops")).unwrap();
    std::fs::write(root.join(FOLDER).join("d.json"), super::api::doc_text("d", "D")).unwrap();
}

pub(super) fn channel(name: &str, base_url: &str) -> ChannelConfig {
    ChannelConfig {
        name: name.to_owned(),
        label: name.to_owned(),
        timeout: Duration::from_secs(2),
        kind: portal(base_url, true),
    }
}

/// The alert module with the state in a SQLite file. The path is the default of a writable volume when `path` is
/// `None`, and `alerting.state_path` with the path otherwise.
pub(super) fn sqlite_alerting(c: &mut Config, path: Option<&Path>, channels: Vec<ChannelConfig>) {
    let state = match path {
        Some(p) => SqliteState { path: p.to_owned(), source: SqlitePathSource::Key },
        None => SqliteState {
            path: volume_mut(c).path.join(crate::config::VOLUME_STATE_FILE),
            source: SqlitePathSource::VolumeDefault,
        },
    };
    let mut k = keys(None);
    k.group_window = Duration::from_secs(1);
    k.channels = channels;
    k.state = StateConfig::Sqlite(state);
    c.alerting = AlertingConfig::Enabled(k);
}

/// A writable volume with the folder `ops` and the state in the default SQLite file, a fake ClickHouse that gives
/// 95 percent and a fake channel `ops`.
async fn writable(ch: &Fake, http: &FakeHttp) -> Harness {
    let url = http.url(false, "");
    start_with_fake(ch, ops_folder, move |c| sqlite_alerting(c, None, vec![channel("ops", &url)])).await
}

async fn send(h: &Harness, method: &str, path: &str, if_match: Option<&str>, body: &Value) -> Resp {
    let text = if body.is_null() { String::new() } else { body.to_string() };
    let k = key();
    let quoted = if_match.map(|e| format!("\"{e}\""));
    let mut headers: Vec<(&str, &str)> = vec![("Content-Type", "application/json"), ("Idempotency-Key", &k)];
    if let Some(q) = &quoted {
        headers.push(("If-Match", q));
    }
    call(h.addr, method, path, &headers, text.as_bytes()).await
}

fn document(uid: &str, enabled: bool) -> Value {
    serde_json::from_str(&alert_json(uid, enabled, "ops")).unwrap()
}

fn metric_line(metrics: &str, name: &str) -> Vec<String> {
    metrics.lines().filter(|l| l.starts_with(name)).map(str::to_owned).collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_sqlite_leader_leads_at_once_evaluates_and_sends_one_message_through_the_fake_channel() {
    let ch = fake_cpu(cell(95.0)).await;
    let http = FakeHttp::start(false, Reply::status(201, r#"{"id":"m1","targets":2}"#)).await;
    let mut h = writable(&ch, &http).await;
    wait_leader(&h, Duration::from_secs(10)).await;
    // The process is the leader with no election: no lock session, so no backend pid.
    let acquired = named(&h, "alerting.leader.acquired");
    assert_eq!(acquired.len(), 1, "{acquired:?}");
    assert!(acquired[0]["backend_pid"].is_null(), "{}", acquired[0]);
    let metrics = get(h.ops, "/metrics").await.text();
    assert_eq!(
        metric_line(&metrics, "hune_alert_state_backend"),
        ["hune_alert_state_backend{backend=\"postgres\"} 0", "hune_alert_state_backend{backend=\"sqlite\"} 1"]
    );
    // The file is in the volume, with its lock file.
    let root = std::fs::canonicalize(h.dir.path()).unwrap();
    assert!(root.join(".hune/state.sqlite3").is_file());
    assert!(root.join(".hune/lock").exists(), "the volume lock of a writable volume");
    // A create over HTTP, then the evaluation of the fake source gives a critical value and one send.
    let r =
        send(&h, "POST", "/api/alerts", None, &json!({"folder": FOLDER, "document": document("cpu-high", true)})).await;
    assert_eq!(r.status, 201, "{}", r.text());
    eventually("the message is sent", Duration::from_secs(20), || async { http.requests().len() == 1 }).await;
    let rs = http.requests();
    assert!(rs[0].json()["title"].as_str().unwrap().contains("FIRING"), "{}", rs[0].json());
    // The fake channel sees the request before the module logs the event: wait for the event.
    eventually("the event notification.sent", Duration::from_secs(10), || async {
        named(&h, "notification.sent").len() == 1
    })
    .await;
    let sent = named(&h, "notification.sent");
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!((sent[0]["channel"].as_str(), sent[0]["status"].as_u64()), (Some("ops"), Some(201)));
    // The routes read the state of the file: the status of the alert, an incident and the send of the channel.
    eventually("the status of the alert", Duration::from_secs(10), || async {
        let one = get(h.addr, "/api/alerts/cpu-high").await.json();
        one["status"]["state"] == "firing"
    })
    .await;
    let incidents = get(h.addr, "/api/incidents").await;
    assert_eq!(incidents.status, 200, "{}", incidents.text());
    assert_eq!(incidents.json()["items"].as_array().map(Vec::len), Some(1), "{}", incidents.text());
    let sends = get(h.addr, "/api/channels/ops/sends?limit=10").await;
    assert_eq!(sends.status, 200, "{}", sends.text());
    assert_eq!(sends.json()["items"].as_array().map(Vec::len), Some(1), "{}", sends.text());
    // No secret and no URL of the channel in the logs.
    let addr = http.addr.to_string();
    for line in h.logger.memory_lines() {
        assert!(!line.contains(addr.as_str()) && !line.contains("portal-key-0001"), "{line}");
    }
    assert_eq!(h.stop().await, 0);
    // The leadership ends at the stop and for no other reason.
    assert!(h.events().iter().all(|e| e != "alerting.leader.stuck"), "{:?}", h.events());
    let lost = named(&h, "alerting.leader.lost");
    assert_eq!(lost.len(), 1, "{lost:?}");
    assert_eq!(lost[0]["reason"], "stop", "{}", lost[0]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_alert_routes_create_read_save_control_and_delete_a_file_of_a_writable_volume() {
    let ch = fake_cpu(cell(50.0)).await;
    let http = FakeHttp::start(false, Reply::status(201, r#"{"id":"m1","targets":1}"#)).await;
    let h = writable(&ch, &http).await;
    wait_leader(&h, Duration::from_secs(10)).await;
    let root = std::fs::canonicalize(h.dir.path()).unwrap();
    // Create: the file is `<folder>/<uid>.alert.json`.
    let r = send(&h, "POST", "/api/alerts", None, &json!({"folder": FOLDER, "document": document("disk", true)})).await;
    assert_eq!(r.status, 201, "{}", r.text());
    assert!(root.join("ops/disk.alert.json").is_file());
    let etag = etag_of(&r);
    let one = get(h.addr, "/api/alerts/disk").await;
    assert_eq!(one.status, 200, "{}", one.text());
    let j = one.json();
    assert_eq!((j["read_only"].as_bool(), j["access"]["write"].as_bool()), (Some(false), Some(true)));
    assert!(j.get("store").is_none(), "{j}");
    // The list shows the alert, with no member `store`.
    let list = get(h.addr, "/api/alerts").await.json();
    assert_eq!(list["items"][0]["uid"], "disk");
    assert!(list["items"][0].get("store").is_none() && list["folders"][0].get("store").is_none(), "{list}");
    // Save with the etag, and a save with an old etag gives 409.
    let mut changed = document("disk", true);
    changed["title"] = json!("Disk changed");
    let r = send(&h, "PUT", "/api/alerts/disk", Some(&etag), &json!({"document": changed, "message": "m"})).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let etag2 = etag_of(&r);
    assert_ne!(etag, etag2);
    let r = send(&h, "PUT", "/api/alerts/disk", Some(&etag), &json!({"document": changed})).await;
    assert_eq!((r.status, r.code().as_str()), (409, "conflict"), "{}", r.text());
    // The history of a writable volume.
    let history = get(h.addr, "/api/alerts/disk/history").await;
    assert_eq!(history.status, 200, "{}", history.text());
    assert_eq!(history.json()["items"].as_array().map(Vec::len), Some(2));
    // Control: a disable, an enable, then the toggles are in the chart of the values as one `disabled` span.
    let before = crate::server::handlers::support::now().as_millis();
    let r = send(&h, "POST", "/api/alerts/disk/control", Some(&etag2), &json!({"enabled": false})).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let etag3 = etag_of(&r);
    tokio::time::sleep(Duration::from_millis(1_100)).await;
    let r = send(&h, "POST", "/api/alerts/disk/control", Some(&etag3), &json!({"enabled": true})).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let etag4 = etag_of(&r);
    let after = crate::server::handlers::support::now().as_millis();
    let values = get(
        h.addr,
        &format!(
            "/api/alerts/disk/values?from_ms={}&to_ms={}&max_points=60&max_series=5",
            before - 60_000,
            after + 60_000
        ),
    )
    .await;
    assert_eq!(values.status, 200, "{}", values.text());
    let spans = values.json()["spans"].clone();
    let disabled: Vec<&Value> = spans.as_array().unwrap().iter().filter(|s| s["kind"] == "disabled").collect();
    assert_eq!(disabled.len(), 1, "the toggles of the volume history make one span: {spans}");
    let (from, to) = (disabled[0]["from_ms"].as_i64().unwrap(), disabled[0]["to_ms"].as_i64().unwrap());
    assert!(from >= before - 1_000 && to > from && to <= after + 1_000, "{spans}");
    // Delete: the file goes away and the uid is unknown.
    let r = send(&h, "DELETE", "/api/alerts/disk", Some(&etag4), &Value::Null).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert!(!root.join("ops/disk.alert.json").exists());
    assert_eq!(get(h.addr, "/api/alerts/disk").await.status, 404);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_read_only_volume_refuses_each_alert_write_and_keeps_its_alert_state_in_state_path() {
    let ch = fake_cpu(cell(95.0)).await;
    let http = FakeHttp::start(false, Reply::status(201, r#"{"id":"m1","targets":1}"#)).await;
    let state_dir = tempfile::tempdir().unwrap();
    let state_path = std::fs::canonicalize(state_dir.path()).unwrap().join("alerts.sqlite3");
    let url = http.url(false, "");
    let sp = state_path.clone();
    let h = start_with_fake(
        &ch,
        |root| {
            ops_folder(root);
            std::fs::write(root.join("ops/cpu-file.alert.json"), alert_json("cpu-file", true, "ops")).unwrap();
        },
        move |c| {
            make_read_only(c);
            sqlite_alerting(c, Some(&sp), vec![channel("ops", &url)]);
        },
    )
    .await;
    let root = std::fs::canonicalize(h.dir.path()).unwrap();
    wait_leader(&h, Duration::from_secs(10)).await;
    // The volume stays as it was: no `.hune`, no history directory, and no state file in it.
    let mut names: Vec<String> =
        std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    assert_eq!(names, ["ops"], "a read-only volume gets no file");
    assert!(state_path.is_file());
    // The alert file is evaluated and sends through the fake channel: the alert state writes work on a read-only volume.
    eventually("the message is sent", Duration::from_secs(20), || async { http.requests().len() == 1 }).await;
    let one = get(h.addr, "/api/alerts/cpu-file").await.json();
    assert_eq!((one["read_only"].as_bool(), one["access"]["write"].as_bool()), (Some(true), Some(false)), "{one}");
    // Each write of a definition gives `403 read_only_store`.
    let doc = document("cpu-file", true);
    let cases: Vec<(&str, String, Value)> = vec![
        ("POST", "/api/alerts".into(), json!({"folder": FOLDER, "document": document("fresh", true)})),
        ("PUT", "/api/alerts/cpu-file".into(), json!({"document": doc})),
        ("DELETE", "/api/alerts/cpu-file".into(), Value::Null),
        ("POST", "/api/alerts/cpu-file/move".into(), json!({"folder": FOLDER})),
        ("POST", "/api/alerts/cpu-file/control".into(), json!({"enabled": false})),
    ];
    let etag = one["etag"].as_str().unwrap().to_owned();
    for (method, path, body) in &cases {
        let r = send(&h, method, path, Some(&etag), body).await;
        assert_eq!((r.status, r.code().as_str()), (403, "read_only_store"), "{method} {path}: {}", r.text());
    }
    assert!(!root.join("ops/fresh.alert.json").exists());
    // A silence is a state row: it works on a read-only volume and the list shows it.
    let now = crate::server::handlers::support::now().as_millis();
    let silence = json!({"uid": "cpu-file", "start_ms": now, "end_ms": now + 3_600_000, "note": "maintenance"});
    let r = send(&h, "POST", "/api/silences", None, &silence).await;
    assert_eq!(r.status, 201, "{}", r.text());
    let list = get(h.addr, "/api/silences").await;
    assert_eq!(list.status, 200, "{}", list.text());
    assert_eq!(list.json()["items"].as_array().map(Vec::len), Some(1), "{}", list.text());
    // The values of the chart read the file: a read-only volume has no toggle, and the route works.
    let values = get(
        h.addr,
        &format!(
            "/api/alerts/cpu-file/values?from_ms={}&to_ms={}&max_points=60&max_series=5",
            now - 60_000,
            now + 60_000
        ),
    )
    .await;
    assert_eq!(values.status, 200, "{}", values.text());
}

// ---- The three refusals to start when a lock is held ----

async fn start_error(root: &Path, edit: impl FnOnce(&mut Config)) -> lifecycle::StartError {
    let mut config = test_config(root);
    edit(&mut config);
    let logger = crate::log::Logger::memory(crate::config::LogLevel::Debug);
    match lifecycle::start(Arc::new(config), logger, test_timing(), startup::open_store).await {
        Ok(_) => panic!("the second start must stop"),
        Err(e) => e,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_second_serve_on_a_writable_volume_stops_at_start_and_names_the_key_and_the_path() {
    let h = Harness::start_with(test_timing(), ops_folder, |_| {}).await;
    let root = std::fs::canonicalize(h.dir.path()).unwrap();
    let e = start_error(&root, |_| {}).await;
    assert_eq!(e.step, "store.open");
    assert!(e.error.starts_with("storage.volume.path: "), "{}", e.error);
    assert!(e.error.contains(&root.display().to_string()), "{}", e.error);
    // The first server still works.
    assert_eq!(get(h.addr, "/api/dashboards").await.status, 200);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_second_serve_on_a_read_only_volume_stops_at_start_and_a_tool_can_still_read_it() {
    let h = Harness::start_with(test_timing(), ops_folder, make_read_only).await;
    let root = std::fs::canonicalize(h.dir.path()).unwrap();
    let e = start_error(&root, make_read_only).await;
    assert_eq!(e.step, "store.open");
    assert!(e.error.starts_with("storage.volume.path: "), "{}", e.error);
    assert!(e.error.contains(&root.display().to_string()), "{}", e.error);
    // A tool opens the volume with no lock: the read works while `serve` holds it.
    let tool = hune_store::VolumeStore::open(hune_store::VolumeOptions {
        root: root.clone(),
        read_only: true,
        rescan_interval: Duration::from_secs(60),
        history_keep: 1,
        alerts: true,
    })
    .await
    .expect("a tool opens the volume while serve runs");
    drop(tool);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_second_serve_on_the_same_state_file_stops_at_start_and_names_the_key() {
    let ch = fake_cpu(cell(50.0)).await;
    let state_dir = tempfile::tempdir().unwrap();
    let state_path: PathBuf = std::fs::canonicalize(state_dir.path()).unwrap().join("shared.sqlite3");
    let sp = state_path.clone();
    let first = start_with_fake(&ch, ops_folder, move |c| {
        make_read_only(c);
        sqlite_alerting(c, Some(&sp), vec![])
    })
    .await;
    wait_leader(&first, Duration::from_secs(10)).await;
    // Another volume, the same state file.
    let other = tempfile::tempdir().unwrap();
    let other_root = std::fs::canonicalize(other.path()).unwrap();
    ops_folder(&other_root);
    let sp = state_path.clone();
    let e = start_error(&other_root, move |c| {
        make_read_only(c);
        sqlite_alerting(c, Some(&sp), vec![])
    })
    .await;
    assert!(
        e.error.starts_with("alerting.state_path: ") || e.error.contains("alerting.state_path"),
        "{}: {}",
        e.step,
        e.error
    );
    assert!(e.error.contains(&state_path.display().to_string()), "{}", e.error);
    assert_eq!(get(first.ops, "/readyz").await.status, 200);
}
