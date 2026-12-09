// SPDX-License-Identifier: MIT OR Apache-2.0
//! The routes of the alert module with no database (32.9, 32.10): the module off (AL-A20), the session (AL-A19), and a
//! read-only deployment with the alert files of a volume (AL-A27, AL-X13, AL-X20) in the mode `open` and with the
//! in-process fake PDP. The state database of `alerting.postgres` is a closed port, so the state routes answer
//! `503 alerting_unavailable` and the lists give `status` = `null` (30.1 rule 6).

use super::authzen_pdp::*;
use super::harness::*;
use crate::alerting::channels::{Attempt, Class, Failure};
use crate::config::{
    AlertingConfig, AlertingEnabled, ChannelConfig, ChannelKind, Config, PostgresConnection, PostgresOwnerConfig,
    Secret, SslMode,
};
use crate::server::alerts::channels::{TestFuture, TestSend, TestSender};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

const FOLDER: &str = "ops";
/// The host and the port of the test channels: no server listens there.
pub const CHANNEL_HOST: &str = "127.0.0.1:9";
const UID: &str = "disk-free";

/// A connection to a port with no server: the leader loop pauses, and no pool of the state opens.
pub(super) fn closed_state_database() -> PostgresConnection {
    PostgresConnection {
        host: "127.0.0.1".to_owned(),
        port: 9,
        database: "hune_alerting".to_owned(),
        user: "hune_app".to_owned(),
        password: Secret::new("test-password".to_owned()),
        sslmode: SslMode::Disable,
        tls: None,
        max_connections: 2,
        connect_timeout: Duration::from_millis(200),
        statement_timeout: Duration::from_secs(5),
        schema_lock_timeout: Duration::from_secs(1),
        owner: PostgresOwnerConfig {
            host: "127.0.0.1".to_owned(),
            port: 9,
            user: "hune_owner".to_owned(),
            password: Secret::new("test-password".to_owned()),
            statement_timeout: Duration::from_secs(5),
        },
    }
}

/// The keys of the block `alerting` of the tests (32.1 rule 5), with the channels `ops` and `mail`. The channels point
/// to a closed port of `127.0.0.1`: a send of the dispatcher fails with `connect`, and no test reaches the network.
pub fn alerting_keys(postgres: Option<PostgresConnection>) -> AlertingEnabled {
    let webhook = |name: &str| ChannelConfig {
        name: name.to_owned(),
        label: format!("Channel {name}"),
        timeout: Duration::from_secs(5),
        kind: ChannelKind::Webhook {
            url: Secret::new(format!("https://{CHANNEL_HOST}/hune")),
            plain_http: false,
            header_name: "Authorization".to_owned(),
            header_value: Secret::new("test-token-0001".to_owned()),
        },
    };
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
        repeat_interval: Duration::from_secs(60),
        group_window: Duration::from_secs(1),
        max_series_listed: 10,
        public_url: "https://hune.example.org".to_owned(),
        // A channel with TLS needs the CA file (C40): the start makes the clients of the channels.
        ca_file: Some("/run/secrets/ca.pem".into()),
        ca_pem: Some(super::fake_channels::CA.to_vec()),
        state: match postgres {
            Some(connection) => crate::config::StateConfig::AlertingPostgres(connection),
            None => crate::config::StateConfig::StorePostgres,
        },
        channels: vec![webhook("ops"), webhook("mail")],
    }
}

/// An alert document on the source `prod` with the channel `ops`.
pub fn alert_text(uid: &str, title: &str, enabled: bool) -> String {
    format!(
        r#"{{"format_version": 1, "uid": "{uid}", "title": "{title}", "enabled": {enabled}, "unit": "percent",
 "every": "1m",
 "queries": [{{"ref": "A", "source": "prod", "format": "table", "sql": ["SELECT host, value FROM cpu"],
   "time_from": "now-5m", "min_interval": null, "max_data_points": 1}}],
 "expressions": [{{"ref": "B", "kind": "threshold", "input": "A",
   "steps": [{{"severity": "warning", "is": "below", "values": [15]}}, {{"severity": "critical", "is": "below", "values": [10]}}]}}],
 "condition": "B", "fire_after": null, "keep_firing_for": "30m", "if_no_data": "error", "if_error": "error",
 "notify": [{{"after": "0m", "channels": ["ops"]}}]}}"#
    )
}

/// Writes the folder `ops` and the alert file `disk-free` (22.10).
pub(super) fn fill(root: &Path) {
    let folder = root.join(FOLDER);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("_folder.json"), "{\n  \"format_version\": 1,\n  \"title\": \"Ops\"\n}\n").unwrap();
    std::fs::write(folder.join(format!("{UID}.alert.json")), alert_text(UID, "Disk free", true)).unwrap();
}

/// A read-only deployment (29.11): `storage.read_only = true`, the files of a volume, `server.history = false` (C17)
/// and the state database of `alerting.postgres`.
pub(super) fn read_only(c: &mut Config) {
    super::harness::make_read_only(c);
    c.alerting = AlertingConfig::Enabled(alerting_keys(Some(closed_state_database())));
}

/// A test sender that answers with a success and counts its sends.
struct Double(std::sync::atomic::AtomicUsize);

impl TestSender for Double {
    fn send<'a>(
        &'a self,
        _channel: &'a ChannelConfig,
        _at: hune_core::time::UtcMillis,
        _what: TestSend<'a>,
    ) -> TestFuture<'a> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Box::pin(async { Attempt { failure: None, status: Some(200), remote_code: None, targets: None } })
    }
}

async fn send(h: &Harness, method: &str, path: &str, token: Option<&str>, body: &Value) -> Resp {
    let text = if body.is_null() { String::new() } else { body.to_string() };
    let mut headers: Vec<(&str, &str)> = vec![("Content-Type", "application/json")];
    if let Some(t) = token {
        headers.push((HEADER, t));
    }
    headers.push(("If-Match", "\"1b4f0e9870cf6b5e3a5b8c2d6e7f8a9b0c1d2e3f4a5b6c7d8e9f0a1b2c3d4e5f\""));
    headers.push(("Idempotency-Key", "0f1e2d3c-4b5a-4968-8776-655443322110"));
    call(h.addr, method, path, &headers, text.as_bytes()).await
}

/// The body of a silence of one hour of the alert, from now.
fn silence_body() -> Value {
    let now = crate::server::handlers::support::now().as_millis();
    json!({"uid": UID, "start_ms": now, "end_ms": now + 3_600_000, "note": "n"})
}

/// The routes of 30.3 with one sample path each, with each method of 6.2.
const PATHS: [&str; 19] = [
    "/api/alerts",
    "/api/alerts/validate",
    "/api/alerts/dry-run",
    "/api/alerts/run-query",
    "/api/alerts/disk-free",
    "/api/alerts/disk-free/history",
    "/api/alerts/disk-free/history/1",
    "/api/alerts/disk-free/restore",
    "/api/alerts/disk-free/move",
    "/api/alerts/disk-free/control",
    "/api/alerts/disk-free/values",
    "/api/alert-values",
    "/api/incidents/01a23170-b640-7b0a-9a53-7d1a2f9a8e11",
    "/api/silences",
    "/api/channels",
    "/api/channels/ops/sends",
    "/api/channels/ops/targets",
    "/api/channels/ops/targets/find",
    "/api/alerts/x/y/z",
];

/// AL-A20: with the module off, each method on each path of 30.3 gives `404 alerting_disabled` before the token check,
/// with no token, and never `405`. The page route `/alerts` still serves the shell.
#[tokio::test]
async fn al_a20_the_module_off_gives_alerting_disabled_before_the_token() {
    let pdp = Pdp::start(|_| Ans::yes()).await;
    let h = Harness::start(|c| authzen(c, &pdp.url(), Duration::ZERO)).await;
    for path in PATHS {
        for method in ["GET", "HEAD", "POST", "PUT", "DELETE", "PATCH"] {
            let r = call(h.addr, method, path, &[("Content-Type", "application/json")], b"").await;
            assert_eq!(r.status, 404, "{method} {path}");
            if method != "HEAD" {
                assert_eq!(r.code(), "alerting_disabled", "{method} {path}");
            }
        }
    }
    assert!(pdp.asked().is_empty());
    let t = token("user:bob");
    let page = call(h.addr, "GET", "/alerts", &[(HEADER, t.as_str())], b"").await;
    assert_eq!(page.status, 200);
    assert!(page.text().contains("js/alert/page.js"), "the shell preloads the alerts page");
    // The other paths stay: `api/alertsx` is not a path of 30.3.
    let other = call(h.addr, "GET", "/api/alertsx", &[(HEADER, t.as_str())], b"").await;
    assert_eq!((other.status, other.code().as_str()), (404, "not_found"));
}

/// AL-A19: the member `alerting` of the session, and `{"enabled": false}` with the module off.
#[tokio::test]
async fn al_a19_the_session_member() {
    let h = Harness::start_with(test_timing(), fill, read_only).await;
    let s = get(h.addr, "/api/session").await.json();
    let a = &s["alerting"];
    assert_eq!(a["enabled"], true);
    assert_eq!(a["min_interval_ms"], 1_000);
    assert_eq!(a["max_evaluation_time_ms"], 5_000);
    assert_eq!(a["group_window_ms"], 1_000);
    assert_eq!(a["repeat_interval_ms"], 60_000);
    assert_eq!(a["max_silence_ms"], 86_400_000);
    assert_eq!(a["quick_silence_ms"], 3_600_000);
    assert_eq!(a["max_series"], 100);
    assert_eq!(a["parse_limits"]["queries"], 8);
    // No channel, no source and no `alerting.public_url` (30.18).
    let text = a.to_string();
    for word in ["ops", "prod", "hune.example.org", "hooks"] {
        assert!(!text.contains(word), "{word}");
    }
    assert_eq!(s["editing"], false);
    let off = Harness::start(|_| {}).await;
    assert_eq!(get(off.addr, "/api/session").await.json()["alerting"], json!({"enabled": false}));
}

/// The page route of 30a.2 with the module on: the shell with the preload list of the alerts page, and `405` for
/// another method (6.25).
#[tokio::test]
async fn the_page_route_of_the_alerts() {
    let h = Harness::start_with(test_timing(), fill, read_only).await;
    let page = get(h.addr, "/alerts").await;
    assert_eq!(page.status, 200);
    assert_eq!(page.header("cache-control"), Some("no-cache"));
    assert!(page.text().contains("js/alert/page.js"));
    let list = get(h.addr, "/").await.text();
    assert!(!list.contains("js/alert/page.js"), "the list page does not preload the alerts page");
    assert_eq!(get(h.addr, "/alerts/x").await.status, 404);
}

/// AL-A27 in the mode `open`: each write and each draft gives `403 read_only_store`, the history routes give
/// `403 history_disabled`, and each item of the list has `access.write` = `false`, `access.control` = `false` and
/// `access.silence` = `true`. The state routes answer `503 alerting_unavailable` while the state database is away.
#[tokio::test]
async fn al_a27_a_read_only_deployment_in_the_mode_open() {
    let h = Harness::start_with(test_timing(), fill, read_only).await;
    let list = get(h.addr, "/api/alerts").await;
    assert_eq!(list.status, 200, "{}", list.text());
    let body = list.json();
    let item = &body["items"][0];
    assert_eq!(item["uid"], UID);
    assert_eq!(item["access"], json!({"write": false, "control": false, "silence": true, "history": false}));
    assert_eq!(item["read_only"], true);
    assert_eq!(item["version"], 0);
    assert_eq!(item["updated_by"], "external");
    assert_eq!(item["steps"][1], json!({"severity": "critical", "is": "below", "values": [10.0]}));
    assert_eq!(item["notify"], json!([{"after": "0m", "channels": ["ops"]}]));
    assert_eq!(item["status"], Value::Null);
    assert_eq!(body["alerting"]["running"], false);
    assert_eq!(body["alerting"]["reason"], "state_unavailable");
    assert_eq!(body["folders"][0]["id"], FOLDER);
    assert_eq!(body["folders"][0]["access"], json!({"write": false, "silence": true, "rename": false}));
    let doc = json!({"document": serde_json::from_str::<Value>(&alert_text("new-one", "New", true)).unwrap(), "folder": FOLDER});
    let cases: Vec<(&str, String, Value)> = vec![
        ("POST", "/api/alerts".into(), doc.clone()),
        (
            "PUT",
            format!("/api/alerts/{UID}"),
            json!({"document": serde_json::from_str::<Value>(&alert_text(UID, "X", true)).unwrap()}),
        ),
        ("DELETE", format!("/api/alerts/{UID}"), Value::Null),
        ("POST", format!("/api/alerts/{UID}/move"), json!({"folder": FOLDER})),
        ("POST", format!("/api/alerts/{UID}/control"), json!({"enabled": false})),
        ("POST", "/api/alerts/validate".into(), json!({"uid": UID, "document": doc["document"]})),
        ("POST", "/api/alerts/dry-run".into(), json!({"folder": FOLDER, "document": doc["document"]})),
        (
            "POST",
            "/api/alerts/run-query".into(),
            json!({"folder": FOLDER, "query": json!({"ref": "A", "source": "prod", "format": "table", "sql": ["SELECT 1"], "time_from": "now-5m", "min_interval": null, "max_data_points": 1})}),
        ),
    ];
    for (method, path, body) in &cases {
        let r = send(&h, method, path, None, body).await;
        assert_eq!((r.status, r.code()), (403, "read_only_store".to_owned()), "{method} {path}: {}", r.text());
    }
    for path in [format!("/api/alerts/{UID}/history"), format!("/api/alerts/{UID}/history/1")] {
        let r = get(h.addr, &path).await;
        assert_eq!((r.status, r.code()), (403, "history_disabled".to_owned()), "{path}");
    }
    let r = send(&h, "POST", &format!("/api/alerts/{UID}/restore"), None, &json!({"version": 1})).await;
    assert_eq!((r.status, r.code()), (403, "history_disabled".to_owned()));
    // A silence is a state row: it works for a read-only store, and gives 503 while the state database is away.
    let r = send(&h, "POST", "/api/silences", None, &silence_body()).await;
    assert_eq!((r.status, r.code()), (503, "alerting_unavailable".to_owned()), "{}", r.text());
    assert_eq!(r.header("retry-after"), Some("5"));
    for path in [
        format!("/api/alerts/{UID}/values?from_ms=0&to_ms=10&max_points=1&max_series=1"),
        "/api/incidents".into(),
        "/api/silences".into(),
    ] {
        let r = get(h.addr, &path).await;
        assert_eq!((r.status, r.code()), (503, "alerting_unavailable".to_owned()), "{path}");
    }
    // The read of the alert: the document in canonical order, the flags and `status` = `null`.
    let one = get(h.addr, &format!("/api/alerts/{UID}")).await;
    assert_eq!(one.status, 200, "{}", one.text());
    let v = one.json();
    assert_eq!(v["document"]["uid"], UID);
    assert_eq!(v["access"], json!({"write": false, "control": false, "silence": true, "history": false}));
    assert_eq!(v["status"], Value::Null);
    assert!(one.header("etag").is_some());
    assert_eq!(get(h.addr, "/api/alerts/nope").await.status, 404);
    // The channels: the list with `last_send` = `null`, and a test through the sender of the build.
    let channels = get(h.addr, "/api/channels").await.json();
    let names: Vec<&str> = channels["items"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["mail", "ops"]);
    assert_eq!(
        channels["items"][1],
        json!({"name": "ops", "type": "webhook", "label": "Channel ops", "role": "fixed", "locked": false,
            "writable": false, "last_send": null, "used_by": [{"uid": UID, "title": "Disk free",
            "folder": {"id": FOLDER, "title": "Ops"}, "to": null, "label": null}],
            "used_by_alerts": 1, "used_by_destinations": 0, "used_by_more": 0})
    );
    assert!(!channels.to_string().contains(CHANNEL_HOST));
    let double = Arc::new(Double(std::sync::atomic::AtomicUsize::new(0)));
    h.state().set_test_sender(double.clone());
    let r = send(&h, "POST", "/api/channels/ops/test", None, &json!({})).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["sent"], true);
    let again = send(&h, "POST", "/api/channels/ops/test", None, &json!({})).await;
    assert_eq!((again.status, again.code()), (503, "server_busy".to_owned()));
    let wait: u64 = again.header("retry-after").unwrap().parse().unwrap();
    assert!((1..=10).contains(&wait), "{wait}");
    assert_eq!(send(&h, "POST", "/api/channels/nope/test", None, &json!({})).await.status, 404);
    assert_eq!(double.0.load(std::sync::atomic::Ordering::SeqCst), 1);
}

/// A test sender whose attempt fails with an HTTP status.
struct Failing;

impl TestSender for Failing {
    fn send<'a>(
        &'a self,
        _channel: &'a ChannelConfig,
        _at: hune_core::time::UtcMillis,
        _what: TestSend<'a>,
    ) -> TestFuture<'a> {
        Box::pin(async {
            Attempt {
                failure: Some(Failure { class: Class::Status, retry: false }),
                status: Some(403),
                remote_code: Some("forbidden_group".to_owned()),
                targets: None,
            }
        })
    }
}

/// AL-A18: a failed test gives `502 channel_failed` with the class, the status and the remote code, and with no URL
/// and no key.
#[tokio::test]
async fn al_a18_a_failed_test_gives_channel_failed() {
    let h = Harness::start_with(test_timing(), fill, read_only).await;
    h.state().set_test_sender(Arc::new(Failing));
    let r = send(&h, "POST", "/api/channels/mail/test", None, &json!({})).await;
    assert_eq!((r.status, r.code()), (502, "channel_failed".to_owned()), "{}", r.text());
    let e = &r.json()["error"];
    assert_eq!((e["channel"].as_str(), e["reason"].as_str()), (Some("mail"), Some("status")));
    assert_eq!((e["status"].as_u64(), e["remote_code"].as_str()), (Some(403), Some("forbidden_group")));
    assert!(!r.text().contains(CHANNEL_HOST) && !r.text().contains("test-token"));
    // A body other than the empty object is refused.
    let r = send(&h, "POST", "/api/channels/ops/test", None, &json!({"text": "x"})).await;
    assert_eq!(r.status, 400);
}

/// The grants of a subject: `(action, node below the service)`. A `subtree` question is `true` when a grant is on the
/// node or below it.
pub(super) fn grants(list: Vec<(&'static str, &'static str)>) -> impl Fn(&Q) -> Ans + Send + Sync + 'static {
    move |q| {
        let qp = q.short();
        for (action, g) in &list {
            if *action != q.action {
                continue;
            }
            let covers = g.is_empty() || qp == *g || qp.starts_with(&format!("{g}/"));
            let below = q.subtree
                && (qp.is_empty() || (g.starts_with(&qp) && (g.len() == qp.len() || g.as_bytes()[qp.len()] == b'/')));
            if covers || below {
                return Ans::yes();
            }
        }
        Ans::No(None)
    }
}

fn shorts(pdp: &Pdp) -> Vec<(String, String)> {
    pdp.asked().iter().map(|q| (q.action.clone(), q.short())).collect()
}

async fn authzen_read_only(pdp: &Pdp) -> Harness {
    Harness::start_with(test_timing(), fill, |c| {
        read_only(c);
        authzen(c, &pdp.url(), Duration::ZERO);
    })
    .await
}

/// AL-X13, AL-X20: in the mode `authzen`, a write route on an alert of a read-only store asks `alert.read` only, then
/// gives `403 read_only_store`; a subject that cannot read it gets the `403 forbidden` of the route. Hune never asks
/// `alert.write` or `alert.control` for it, and its flags are `false`.
#[tokio::test]
async fn al_x13_al_x20_a_write_into_a_read_only_store_asks_alert_read_only() {
    let pdp = Pdp::start(grants(vec![("alert.read", "")])).await;
    let h = authzen_read_only(&pdp).await;
    let t = token("user:bob");
    let doc = serde_json::from_str::<Value>(&alert_text(UID, "X", true)).unwrap();
    let cases: Vec<(&str, String, Value, &str)> = vec![
        ("PUT", format!("/api/alerts/{UID}"), json!({"document": doc}), "alert.write"),
        ("DELETE", format!("/api/alerts/{UID}"), Value::Null, "alert.write"),
        ("POST", format!("/api/alerts/{UID}/control"), json!({"enabled": false}), "alert.control"),
        ("POST", "/api/alerts/validate".into(), json!({"uid": UID, "document": doc}), "alert.write"),
        ("POST", "/api/alerts/dry-run".into(), json!({"uid": UID, "document": doc}), "alert.write"),
        (
            "POST",
            "/api/alerts/run-query".into(),
            json!({"uid": UID, "query": json!({"ref": "A", "source": "prod", "format": "table", "sql": ["SELECT 1"], "time_from": "now-5m", "min_interval": null, "max_data_points": 1})}),
            "alert.write",
        ),
        ("POST", format!("/api/alerts/{UID}/move"), json!({"folder": FOLDER}), "alert.write"),
    ];
    for (method, path, body, action) in &cases {
        pdp.clear();
        let r = send(&h, method, path, Some(&t), body).await;
        assert_eq!((r.status, r.code()), (403, "read_only_store".to_owned()), "{method} {path}: {}", r.text());
        let asked = pdp.asked();
        assert!(!asked.is_empty(), "{method} {path}");
        for q in &asked {
            assert_eq!(q.action, "alert.read", "{method} {path}: {asked:?}");
            assert!(!q.subtree, "{method} {path}");
        }
        // A subject with no right gets the refusal of the route, with the action of 27.19.
        pdp.set_rules(|_| Ans::No(None));
        let r = send(&h, method, path, Some(&token("user:eve")), body).await;
        assert_eq!((r.status, r.code()), (403, "forbidden".to_owned()), "{method} {path}");
        assert_eq!(r.json()["error"]["action"], *action, "{method} {path}");
        pdp.set_rules(grants(vec![("alert.read", "")]));
    }
    // The create into a folder of a read-only store asks `alert.read` on the folder.
    pdp.clear();
    let r = send(&h, "POST", "/api/alerts", Some(&t), &json!({"folder": FOLDER, "document": doc})).await;
    assert_eq!((r.status, r.code()), (403, "read_only_store".to_owned()), "{}", r.text());
    assert_eq!(shorts(&pdp), [("alert.read".to_owned(), format!("folder:{FOLDER}"))]);
    // The read of the alert: the use, then `alert.control` for the flag `silence`, and no `alert.write`.
    pdp.clear();
    let r = send(&h, "GET", &format!("/api/alerts/{UID}"), Some(&t), &Value::Null).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["access"], json!({"write": false, "control": false, "silence": false, "history": false}));
    let actions: Vec<String> = pdp.asked().iter().map(|q| q.action.clone()).collect();
    assert_eq!(actions, ["alert.read", "alert.control"]);
}

/// AL-X02, AL-X12: an unknown uid asks `alert.read` on the service (match `node`): `false` gives the `403` of the
/// route, byte for byte the `403` of a uid that exists, and `true` gives `404`.
#[tokio::test]
async fn al_x12_an_unknown_uid_and_a_uid_that_exists_give_the_same_refusal() {
    let pdp = Pdp::start(|_| Ans::No(None)).await;
    let h = authzen_read_only(&pdp).await;
    let t = token("user:eve");
    let known = send(&h, "GET", &format!("/api/alerts/{UID}"), Some(&t), &Value::Null).await;
    let unknown = send(&h, "GET", "/api/alerts/no-such-alert", Some(&t), &Value::Null).await;
    assert_eq!((known.status, unknown.status), (403, 403));
    assert_eq!(known.body, unknown.body);
    assert_eq!(known.json()["error"]["action"], "alert.read");
    pdp.clear();
    pdp.set_rules(grants(vec![("alert.read", "")]));
    let unknown = send(&h, "GET", "/api/alerts/no-such-alert", Some(&t), &Value::Null).await;
    assert_eq!(unknown.status, 404);
    let asked = pdp.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!((asked[0].action.as_str(), asked[0].short()), ("alert.read", String::new()));
    // An incident id that is not the text form of a UUID follows the same rule.
    pdp.set_rules(|_| Ans::No(None));
    let r = send(&h, "GET", "/api/incidents/xyz", Some(&t), &Value::Null).await;
    assert_eq!((r.status, r.json()["error"]["action"].as_str()), (403, Some("alert.read")));
}

/// AL-X09: the display filter of the list. A folder with `false` hides its alerts; a grant on the alert alone shows it
/// with the flags of its folder.
#[tokio::test]
async fn al_x09_the_display_filter_of_the_list() {
    let pdp = Pdp::start(|_| Ans::No(None)).await;
    let h = authzen_read_only(&pdp).await;
    let t = token("user:eve");
    let r = send(&h, "GET", "/api/alerts", Some(&t), &Value::Null).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["items"], json!([]));
    assert_eq!(r.json()["folders"], json!([]));
    // A grant on the alert alone: the folder shows by the `subtree` question, the alert by its own question.
    pdp.set_rules(grants(vec![("alert.read", "folder:ops/alert:disk-free"), ("alert.control", "folder:ops")]));
    pdp.clear();
    let r = send(&h, "GET", "/api/alerts", Some(&t), &Value::Null).await;
    let body = r.json();
    assert_eq!(body["items"][0]["uid"], UID);
    assert_eq!(
        body["items"][0]["access"],
        json!({"write": false, "control": false, "silence": true, "history": false})
    );
    assert_eq!(body["folders"][0]["access"], json!({"write": false, "silence": true, "rename": false}));
    // No `alert.write` and no `dashboard.write` question for a folder of a read-only store (27.14 step 3).
    for q in pdp.asked() {
        assert!(q.action != "alert.write" && q.action != "dashboard.write", "{q:?}");
    }
}

/// AL-X17, AL-X20: the options route has the types `alert` and `channel`; the type `folder` asks only the actions
/// that the document publishes, so no `alert.write` and no `dashboard.write` in a read-only deployment.
#[tokio::test]
async fn al_x17_al_x20_the_options_route() {
    let pdp = Pdp::start(|q| if q.action == "alert.control" { Ans::yes() } else { Ans::No(None) }).await;
    let h = authzen_read_only(&pdp).await;
    let t = token("user:bob");
    let r = send(&h, "GET", "/.well-known/procurauth/resources?type=folder", Some(&t), &Value::Null).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let actions: Vec<String> = pdp.asked().iter().map(|q| q.action.clone()).collect();
    assert!(actions.contains(&"alert.control".to_owned()), "{actions:?}");
    assert!(!actions.iter().any(|a| a == "alert.write" || a == "dashboard.write"), "{actions:?}");
    pdp.clear();
    let r = send(&h, "GET", "/.well-known/procurauth/resources?type=alert&parent=folder%3Aops", Some(&t), &Value::Null)
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["items"], json!([{"id": UID, "label": "Disk free", "has_children": false}]));
    let r = send(&h, "GET", "/.well-known/procurauth/resources?type=channel", Some(&t), &Value::Null).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let r = send(&h, "GET", "/.well-known/procurauth/actions", None, &Value::Null).await;
    let doc = r.json();
    let names: Vec<&str> = doc["actions"].as_array().unwrap().iter().map(|a| a["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "dashboard.read",
            "dashboard.export",
            "dashboard.view_query",
            "alert.read",
            "alert.control",
            "channel.notify",
            "alert.channel.write"
        ]
    );
    // With the module off, the two types are unknown types (27.15).
    let off_pdp = Pdp::start(|_| Ans::yes()).await;
    let off = Harness::start(|c| authzen(c, &off_pdp.url(), Duration::ZERO)).await;
    for q in ["type=alert&parent=folder%3Aops", "type=channel"] {
        let r = send(&off, "GET", &format!("/.well-known/procurauth/resources?{q}"), Some(&t), &Value::Null).await;
        assert_eq!((r.status, r.code()), (400, "invalid_options_request".to_owned()), "{q}");
    }
}

/// AL-X08: a silence of a read-only alert asks `alert.control` on A(uid) only, and the channel routes ask
/// `channel.notify` on C(name) (27.12). An unknown channel gives `404` and no question.
#[tokio::test]
async fn al_x08_the_silence_and_the_channel_questions() {
    let pdp = Pdp::start(grants(vec![("alert.control", "folder:ops"), ("channel.notify", "channel:ops")])).await;
    let h = authzen_read_only(&pdp).await;
    let t = token("user:bob");
    let r = send(&h, "POST", "/api/silences", Some(&t), &silence_body()).await;
    // The decision passes, then the state database is away.
    assert_eq!(r.code(), "alerting_unavailable", "{}", r.text());
    assert_eq!(shorts(&pdp), [("alert.control".to_owned(), format!("folder:{FOLDER}/alert:{UID}"))]);
    pdp.clear();
    let r = send(&h, "POST", "/api/channels/mail/test", Some(&t), &json!({})).await;
    assert_eq!((r.status, r.json()["error"]["action"].as_str()), (403, Some("channel.notify")));
    assert_eq!(shorts(&pdp), [("channel.notify".to_owned(), "channel:mail".to_owned())]);
    pdp.clear();
    let r = send(&h, "POST", "/api/channels/nope/test", Some(&t), &json!({})).await;
    assert_eq!(r.status, 404);
    assert!(pdp.asked().is_empty());
    // The channel list asks `channel.notify` on each channel as display questions, and shows only `ops`.
    let r = send(&h, "GET", "/api/channels", Some(&t), &Value::Null).await;
    let body = r.json();
    let names: Vec<&str> = body["items"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["ops"]);
}

/// AL-X14: the PDP down. A write route gives `503 pdp_unavailable` and writes nothing.
#[tokio::test]
async fn al_x14_the_pdp_down_on_a_write_route() {
    let pdp = Pdp::start(|_| Ans::yes()).await;
    pdp.set_fault(Fault::Status503);
    let h = authzen_read_only(&pdp).await;
    let t = token("user:bob");
    let r = send(&h, "POST", "/api/silences", Some(&t), &silence_body()).await;
    assert_eq!((r.status, r.code()), (503, "pdp_unavailable".to_owned()));
    let r = send(&h, "GET", "/api/alerts", Some(&t), &Value::Null).await;
    assert_eq!((r.status, r.code()), (503, "pdp_unavailable".to_owned()));
}

/// SEC-A F2, 27.13, 27.18, 27.2: in a read-only deployment, a write route or a draft on a uid or a folder that does not
/// exist gives the `403` of one that exists. Hune never asks an action that the action document does not publish, so
/// no question gives `500 internal_error`.
#[tokio::test]
async fn sec_a_f2_an_unknown_item_of_a_read_only_deployment_gives_the_refusal_of_a_known_one() {
    let pdp = Pdp::start(|_| Ans::No(None)).await;
    let h = authzen_read_only(&pdp).await;
    let t = token("user:eve");
    let doc = |uid: &str| serde_json::from_str::<Value>(&alert_text(uid, "X", true)).unwrap();
    let pairs: Vec<(&str, &str, Value, &str, Value)> = vec![
        (
            "PUT",
            "/api/alerts/no-such-alert",
            json!({"document": doc("no-such-alert")}),
            "/api/alerts/disk-free",
            json!({"document": doc(UID)}),
        ),
        (
            "POST",
            "/api/alerts",
            json!({"folder": "nope", "document": doc("n1")}),
            "/api/alerts",
            json!({"folder": FOLDER, "document": doc("n1")}),
        ),
        (
            "POST",
            "/api/alerts/dry-run",
            json!({"folder": "nope", "document": doc("n1")}),
            "/api/alerts/dry-run",
            json!({"folder": FOLDER, "document": doc("n1")}),
        ),
        (
            "POST",
            "/api/alerts/run-query",
            json!({"folder": "nope", "query": json!({"ref": "A", "source": "prod", "format": "table", "sql": ["SELECT 1"], "time_from": "now-5m", "min_interval": null, "max_data_points": 1})}),
            "/api/alerts/run-query",
            json!({"folder": FOLDER, "query": json!({"ref": "A", "source": "prod", "format": "table", "sql": ["SELECT 1"], "time_from": "now-5m", "min_interval": null, "max_data_points": 1})}),
        ),
        (
            "POST",
            "/api/alerts/disk-free/move",
            json!({"folder": "nope"}),
            "/api/alerts/disk-free/move",
            json!({"folder": FOLDER}),
        ),
    ];
    for (method, unknown_path, unknown_body, known_path, known_body) in &pairs {
        let unknown = send(&h, method, unknown_path, Some(&t), unknown_body).await;
        let known = send(&h, method, known_path, Some(&t), known_body).await;
        assert_eq!(
            (unknown.status, unknown.code()),
            (403, "forbidden".to_owned()),
            "{method} {unknown_path}: {}",
            unknown.text()
        );
        assert_eq!(unknown.json()["error"]["action"], "alert.write", "{method} {unknown_path}");
        assert_eq!(unknown.body, known.body, "{method} {unknown_path}");
    }
    assert!(!h.events().iter().any(|e| e == "http.access_internal"), "{:?}", h.events());
    // A subject that can read each alert and use each channel gets `404` for the unknown uid: the others of 27.13
    // rule 5 keep `channel.notify`, which the document publishes.
    pdp.set_rules(grants(vec![("alert.read", ""), ("channel.notify", "")]));
    pdp.clear();
    let r = send(&h, "PUT", "/api/alerts/no-such-alert", Some(&t), &json!({"document": doc("no-such-alert")})).await;
    assert_eq!((r.status, r.code()), (404, "not_found".to_owned()), "{}", r.text());
    let asked: Vec<(String, String)> = shorts(&pdp);
    assert_eq!(
        asked,
        [("channel.notify".to_owned(), "channel:ops".to_owned()), ("alert.read".to_owned(), String::new())]
    );
}

/// SEC-A F4, 11.21, 27.13 rule 3: `GET /api/alerts?folder=<f>` gives the same answer for a folder that the subject
/// cannot see and for a folder that does not exist. With the parameter, the member `folders` holds that folder only.
#[tokio::test]
async fn sec_a_f4_a_hidden_folder_and_an_unknown_folder_give_the_same_list() {
    let pdp = Pdp::start(grants(vec![("alert.read", "folder:ops")])).await;
    let fill_two = |root: &Path| {
        fill(root);
        let secret = root.join("secret");
        std::fs::create_dir_all(&secret).unwrap();
        std::fs::write(secret.join("_folder.json"), "{\n  \"format_version\": 1,\n  \"title\": \"Secret\"\n}\n")
            .unwrap();
        std::fs::write(secret.join("hidden-one.alert.json"), alert_text("hidden-one", "Hidden", true)).unwrap();
    };
    let h = Harness::start_with(test_timing(), fill_two, |c| {
        read_only(c);
        authzen(c, &pdp.url(), Duration::ZERO);
    })
    .await;
    let t = token("user:eve");
    let hidden = send(&h, "GET", "/api/alerts?folder=secret", Some(&t), &Value::Null).await;
    let unknown = send(&h, "GET", "/api/alerts?folder=nope", Some(&t), &Value::Null).await;
    assert_eq!((hidden.status, unknown.status), (200, 200), "{}", hidden.text());
    for member in ["folders", "items", "next"] {
        assert_eq!(hidden.json()[member], unknown.json()[member], "{member}");
    }
    assert_eq!(hidden.json()["folders"], json!([]));
    let own = send(&h, "GET", "/api/alerts?folder=ops", Some(&t), &Value::Null).await.json();
    let ids: Vec<&str> = own["folders"].as_array().unwrap().iter().map(|f| f["id"].as_str().unwrap()).collect();
    assert_eq!(ids, [FOLDER]);
    assert_eq!(own["items"][0]["uid"], UID);
    // With no parameter, the member `folders` lists each visible folder.
    let all = send(&h, "GET", "/api/alerts", Some(&t), &Value::Null).await.json();
    assert_eq!(all["folders"].as_array().unwrap().len(), 1, "{all}");
}

/// SEC-A F8, 30.13, 30.21: a cursor whose count of hidden rows is not below `MAX_ROWS_EXAMINED` is not a cursor of
/// Hune, so no page of the incidents or of the silences skips more rows than one page examines.
#[tokio::test]
async fn sec_a_f8_a_cursor_past_the_bound_gives_400() {
    let h = Harness::start_with(test_timing(), fill, read_only).await;
    let cursor = |text: &str| crate::server::handlers::paging::b64url_encode(text.as_bytes());
    for skip in ["999999999", "5000"] {
        for route in ["/api/incidents", "/api/silences"] {
            let r = get(h.addr, &format!("{route}?after={}", cursor(&format!("\n\n{skip}")))).await;
            assert_eq!((r.status, r.code()), (400, "bad_request".to_owned()), "{route} {skip}: {}", r.text());
        }
    }
    // A cursor in the bound passes the parse; then the state database is away.
    let r = get(h.addr, &format!("/api/incidents?after={}", cursor("\n\n4999"))).await;
    assert_eq!(r.code(), "alerting_unavailable");
}
