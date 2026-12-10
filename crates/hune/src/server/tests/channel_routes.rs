// SPDX-License-Identifier: MIT OR Apache-2.0
//! The routes of the bots and of the destinations (30.17) against a fake Discord and a fake Telegram: the picker (AL-A28),
//! the removed target route (AL-A29), the test forms (AL-A18, AL-X23, AL-C26, AL-C28), the channel list (AL-A17, AL-X24),
//! the rights of the picker (AL-X21) and the folder on the fly (AL-A32).
//!
//! The volume is writable, the state is the SQLite file of the volume, and the two bots talk to the fake server of
//! `fake_channels` with TLS. No test reaches a real service.

use super::alert_api::grants;
use super::alert_sqlite::{channel, ops_folder, sqlite_alerting};
use super::alerting_pg::{cell, eventually, fake_cpu, named, wait_leader};
use super::api::{etag_of, key};
use super::authzen_pdp::*;
use super::fake_ch::Fake;
use super::fake_channels::{CA, FakeHttp, Reply};
use super::harness::*;
use crate::config::{AlertingConfig, ChannelConfig, ChannelKind, Config, DiscordTarget, Secret};
use serde_json::{Value, json};
use std::time::Duration;

pub(super) const DISCORD_TOKEN: &str = "test-token-bot-0001";
pub(super) const TELEGRAM_TOKEN: &str = "7001:telegram-bot-token-0001";
const API: &str = "/api/v10";
const FOLDER: &str = "ops";

fn discord(name: &str, base_url: &str, channel_id: Option<&str>) -> ChannelConfig {
    ChannelConfig {
        name: name.to_owned(),
        label: format!("Discord {name}"),
        timeout: Duration::from_secs(2),
        kind: ChannelKind::Discord {
            target: DiscordTarget::Bot {
                base_url: base_url.to_owned(),
                bot_token: Secret::new(DISCORD_TOKEN.to_owned()),
                channel_id: channel_id.map(str::to_owned),
            },
        },
    }
}

fn telegram(name: &str, base_url: &str, chat_id: Option<&str>) -> ChannelConfig {
    ChannelConfig {
        name: name.to_owned(),
        label: format!("Telegram {name}"),
        timeout: Duration::from_secs(2),
        kind: ChannelKind::Telegram {
            base_url: base_url.to_owned(),
            bot_token: Secret::new(TELEGRAM_TOKEN.to_owned()),
            chat_id: chat_id.map(str::to_owned),
        },
    }
}

/// The channels of the tests: two bots with no lock of each type, one bot of each type with a lock, and a portal.
/// Each route test uses its own channel when it needs a fresh spacing (30.21).
fn channels(fake: &FakeHttp, hook: &FakeHttp) -> Vec<ChannelConfig> {
    let d = fake.url(true, API);
    let t = fake.url(true, "");
    vec![
        discord("dbot", &d, None),
        discord("dbot2", &d, None),
        discord("dbot3", &d, None),
        discord("dlock", &d, Some("311")),
        telegram("tbot", &t, None),
        telegram("tbot2", &t, None),
        telegram("tbot3", &t, None),
        telegram("tlock", &t, Some("-100")),
        channel("hook", &hook.url(false, "")),
    ]
}

pub(super) struct Rig {
    pub h: Harness,
    pub bots: FakeHttp,
    pub hook: FakeHttp,
    pub source: Fake,
}

fn ok(v: &Value) -> Reply {
    Reply::status(200, &v.to_string())
}

fn tg(method: &str) -> String {
    format!("/bot{TELEGRAM_TOKEN}/{method}")
}

fn tg_ok(result: &Value) -> Reply {
    ok(&json!({"ok": true, "result": result}))
}

fn tg_err(status: u16, description: &str) -> Reply {
    Reply::status(status, &json!({"ok": false, "error_code": status, "description": description}).to_string())
}

/// The answers of the fake Discord: the bot `hune-bot`, one guild `Acme Ops` and its channel `alerts` that the bot can post to.
fn serve_discord(fake: &FakeHttp) {
    fake.route(&format!("{API}/users/@me"), ok(&json!({"id": "200", "username": "hune-bot"})));
    fake.route(
        &format!("{API}/users/@me/guilds?limit=200"),
        ok(&json!([{"id": "100", "name": "Acme Ops", "owner": false}])),
    );
    fake.route(
        &format!("{API}/guilds/100/channels"),
        ok(&json!([{"id": "311", "type": 0, "name": "alerts", "position": 0, "parent_id": null, "permission_overwrites": []}])),
    );
    fake.route(&format!("{API}/guilds/100/roles"), ok(&json!([{"id": "100", "permissions": "3072"}])));
    fake.route(&format!("{API}/guilds/100/members/200"), ok(&json!({"roles": []})));
    fake.route(&format!("{API}/channels/311/messages"), ok(&json!({"id": "9001"})));
    fake.route(
        &format!("{API}/channels/999/messages"),
        Reply::status(404, r#"{"code": 10003, "message": "Unknown Channel secret detail"}"#),
    );
}

/// The answers of the fake Telegram: the bot `hune_ops_bot`, two chats in the updates, and the chat of the find.
fn serve_telegram(fake: &FakeHttp) {
    fake.route(&tg("getMe"), tg_ok(&json!({"id": 7001, "is_bot": true, "username": "hune_ops_bot"})));
    let chat = |id: i64, title: &str| json!({"id": id, "type": "supergroup", "title": title});
    fake.route(
        &tg("getUpdates"),
        tg_ok(&json!([
            {"update_id": 1, "message": {"chat": chat(-100, "Ops on call")}},
            {"update_id": 2, "message": {"chat": chat(-200, "Shop alerts")}},
        ])),
    );
    for id in [-100, -200] {
        fake.route_body(
            &tg("getChatMember"),
            &format!("\"chat_id\":{id},"),
            tg_ok(&json!({"status": "administrator", "user": {"id": 7001}})),
        );
    }
    fake.route_body(
        &tg("getChat"),
        "\"@shop_alerts\"",
        tg_ok(&json!({"id": -200, "type": "supergroup", "title": "Shop alerts", "username": "shop_alerts"})),
    );
    fake.route_body(&tg("getChat"), "\"@nobody_here\"", tg_err(400, "Bad Request: chat not found"));
    fake.route_body(&tg("getChat"), "\"@broken_one\"", tg_err(500, "Internal secret detail"));
    fake.route(&tg("sendMessage"), tg_ok(&json!({"message_id": 1})));
    fake.route_body(&tg("sendMessage"), "\"chat_id\":\"-999\"", tg_err(400, "Bad Request: chat not found"));
}

/// A writable volume with the folder `ops`, the fake source, the two bots and the portal. With a PDP, the mode is `authzen`.
pub(super) async fn start(pdp: Option<&Pdp>) -> Rig {
    let source = fake_cpu(cell(95.0)).await;
    let bots = FakeHttp::start(true, Reply::status(404, "{}")).await;
    let hook = FakeHttp::start(false, Reply::status(201, r#"{"id":"m1","targets":1}"#)).await;
    serve_discord(&bots);
    serve_telegram(&bots);
    let list = channels(&bots, &hook);
    let pdp_url = pdp.map(Pdp::url);
    let h = start_with_fake(&source, ops_folder, |c: &mut Config| {
        sqlite_alerting(c, None, list);
        if let AlertingConfig::Enabled(k) = &mut c.alerting {
            k.ca_file = Some("/run/secrets/ca.pem".into());
            k.ca_pem = Some(CA.to_vec());
        }
        if let Some(url) = &pdp_url {
            authzen(c, url, Duration::ZERO);
        }
    })
    .await;
    Rig { h, bots, hook, source }
}

pub(super) async fn send(h: &Harness, method: &str, path: &str, token: Option<&str>, body: &Value) -> Resp {
    let text = if body.is_null() { String::new() } else { body.to_string() };
    let k = key();
    let mut headers: Vec<(&str, &str)> = vec![("Content-Type", "application/json"), ("Idempotency-Key", &k)];
    if let Some(t) = token {
        headers.push((HEADER, t));
    }
    call(h.addr, method, path, &headers, text.as_bytes()).await
}

async fn read(h: &Harness, path: &str, token: Option<&str>) -> Resp {
    send(h, "GET", path, token, &Value::Null).await
}

fn error(r: &Resp) -> (u16, String) {
    (r.status, r.code())
}

/// The text of each request that the fake got, for the check that the token never leaves (28.2 rule 10).
fn no_token(r: &Resp) {
    let text = r.text();
    assert!(
        !text.contains(DISCORD_TOKEN) && !text.contains("telegram-bot-token") && !text.contains("secret detail"),
        "{text}"
    );
}

/// AL-A28: the list of the targets of a Discord bot and of a Telegram bot, with the shape of 30.17.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn al_a28_the_lists_of_the_two_bots() {
    let rig = start(None).await;
    let h = &rig.h;
    let d = read(h, "/api/channels/dbot/targets", None).await;
    assert_eq!(d.status, 200, "{}", d.text());
    let d = d.json();
    assert_eq!(d["kind"], "discord");
    assert_eq!(d["bot"], json!({"id": "200", "name": "hune-bot"}));
    assert_eq!(d["empty"], Value::Null);
    assert_eq!(d["guilds"][0]["id"], "100");
    assert_eq!(d["guilds"][0]["name"], "Acme Ops");
    assert_eq!(d["guilds"][0]["hidden"], 0);
    assert_eq!(d["guilds"][0]["categories"], json!([]));
    let c = &d["guilds"][0]["channels"][0];
    assert_eq!((c["id"].as_str(), c["name"].as_str(), c["type"].as_u64()), (Some("311"), Some("alerts"), Some(0)));
    assert!(c["label"].as_str().unwrap().contains("alerts"), "{c}");
    // No mask and no token.
    assert!(!d.to_string().contains("permissions") && !d.to_string().contains(DISCORD_TOKEN));
    let t = read(h, "/api/channels/tbot/targets", None).await;
    assert_eq!(t.status, 200, "{}", t.text());
    let t = t.json();
    assert_eq!(t["kind"], "telegram");
    assert_eq!(t["bot"], json!({"id": "7001", "name": "hune_ops_bot"}));
    assert_eq!((t["empty"].clone(), t["partial"].clone()), (Value::Null, json!(false)));
    let ids: Vec<&str> = t["chats"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["-100", "-200"]);
    let first = &t["chats"][0];
    assert_eq!(
        (first["title"].as_str(), first["type"].as_str(), first["can_post"].as_bool(), first["username"].clone()),
        (Some("Ops on call"), Some("supergroup"), Some(true), Value::Null)
    );
    assert_eq!(first["reason"], Value::Null);
    assert!(!t.to_string().contains("telegram-bot-token"));
    // Each success writes the event of the read, with no name and no id.
    let done = named(h, "alert.channel.discovery_done");
    assert_eq!(done.len(), 2, "{done:?}");
    assert_eq!(done[0]["channel"], "dbot");
    assert_eq!(done[1]["channel"], "tbot");
    assert!(!done.iter().any(|e| e.to_string().contains("Acme") || e.to_string().contains("Ops on call")));
}

/// AL-A28: the order of the checks, the lock, the type, and the failures of the service.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn al_a28_the_checks_the_locks_and_the_failures() {
    let rig = start(None).await;
    let h = &rig.h;
    // A lock closes the choice for the list and for the find.
    for path in [
        "/api/channels/dlock/targets",
        "/api/channels/tlock/targets",
        "/api/channels/tlock/targets/find?q=@shop_alerts",
    ] {
        assert_eq!(error(&read(h, path, None).await), (409, "target_fixed".to_owned()), "{path}");
    }
    // A channel that is not a bot, and an unknown name.
    for path in
        ["/api/channels/hook/targets", "/api/channels/hook/targets/find?q=@shop_alerts", "/api/channels/nope/targets"]
    {
        assert_eq!(error(&read(h, path, None).await), (404, "not_found".to_owned()), "{path}");
    }
    // The find is for a Telegram bot only.
    assert_eq!(
        error(&read(h, "/api/channels/dbot/targets/find?q=@shop_alerts", None).await),
        (404, "not_found".to_owned())
    );
    // The find: a chat, a chat that Telegram does not know, a query of a bad form, and a failure.
    let f = read(h, "/api/channels/tbot/targets/find?q=@shop_alerts", None).await;
    assert_eq!(f.status, 200, "{}", f.text());
    let f = f.json();
    assert_eq!(f["kind"], "telegram");
    assert_eq!(
        (f["chat"]["id"].as_str(), f["chat"]["username"].as_str(), f["chat"]["can_post"].as_bool()),
        (Some("-200"), Some("shop_alerts"), Some(true))
    );
    let none = read(h, "/api/channels/tbot2/targets/find?q=@nobody_here", None).await;
    assert_eq!(error(&none), (404, "chat_not_found".to_owned()), "{}", none.text());
    for (q, channel) in [("", "tbot"), ("shop_alerts", "tbot2"), ("%40ab", "tbot2")] {
        let r = read(h, &format!("/api/channels/{channel}/targets/find?q={q}"), None).await;
        assert_eq!(error(&r), (400, "bad_request".to_owned()), "q={q}: {}", r.text());
    }
    assert_eq!(error(&read(h, "/api/channels/tbot2/targets/find", None).await).0, 400);
    let broken = read(h, "/api/channels/tbot3/targets/find?q=@broken_one", None).await;
    assert_eq!(error(&broken), (502, "channel_failed".to_owned()), "{}", broken.text());
    no_token(&broken);
    let e = &broken.json()["error"];
    assert_eq!(
        (e["channel"].as_str(), e["reason"].as_str(), e["status"].as_u64()),
        (Some("tbot3"), Some("status"), Some(500))
    );
    assert_eq!(named(h, "alert.channel.discovery_failed").len(), 1);
    // A failure of Discord: 502 with the reason. A 429 is a 503 with the seconds to wait.
    rig.bots.route(&format!("{API}/users/@me"), Reply::status(500, r#"{"message":"secret detail"}"#));
    let failed = read(h, "/api/channels/dbot2/targets", None).await;
    assert_eq!(error(&failed), (502, "channel_failed".to_owned()), "{}", failed.text());
    no_token(&failed);
    assert_eq!(failed.json()["error"]["status"], 500);
    rig.bots.route(
        &format!("{API}/users/@me"),
        Reply::Status {
            status: 429,
            body: br#"{"retry_after":3}"#.to_vec(),
            headers: vec![("Retry-After".to_owned(), "3".to_owned())],
        },
    );
    let busy = read(h, "/api/channels/dbot/targets", None).await;
    assert_eq!(error(&busy).0, 503, "{}", busy.text());
    // The second read of one channel before the spacing gives 503 server_busy with Retry-After.
    let again = read(h, "/api/channels/dbot/targets", None).await;
    assert_eq!(error(&again), (503, "server_busy".to_owned()), "{}", again.text());
    let wait: u64 = again.header("retry-after").expect("Retry-After").parse().unwrap();
    assert!((1..=5).contains(&wait), "{wait}");
    // No token in the logs.
    for line in h.logger.memory_lines() {
        assert!(!line.contains(DISCORD_TOKEN) && !line.contains("telegram-bot-token"), "{line}");
    }
}

/// AL-A29: the route `PUT /api/channels/{name}/target` is removed, and the list has no member `destination`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn al_a29_the_target_route_is_removed() {
    let rig = start(None).await;
    let h = &rig.h;
    let r = send(h, "PUT", "/api/channels/dbot/target", None, &json!({"id": "311"})).await;
    assert_eq!(error(&r), (404, "not_found".to_owned()), "{}", r.text());
    let list = read(h, "/api/channels", None).await.json();
    for item in list["items"].as_array().unwrap() {
        assert!(item.get("destination").is_none(), "{item}");
    }
    assert!(named(h, "alert.channel.target_changed").is_empty());
}

/// The requests of the fake that went to the path.
fn hits(fake: &FakeHttp, path: &str) -> Vec<Value> {
    fake.requests().iter().filter(|r| r.path == path).map(|r| r.json()).collect()
}

fn draft(extra: Value) -> Value {
    let mut v = json!({"uid": "orders-backlog", "title": "Orders backlog", "steps": 2});
    for (k, x) in extra.as_object().cloned().unwrap_or_default() {
        v[k.as_str()] = x;
    }
    v
}

/// AL-A18, AL-C28: the three forms of the test, the refusals of 28.10 rule 13, the spacing and the failure of a send.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn al_a18_al_c28_the_forms_of_the_test() {
    let rig = start(None).await;
    let h = &rig.h;
    let t = |name: &str| format!("/api/channels/{name}/test");
    // The form `fixed`: a channel that is not a bot, then a lock.
    let r = send(h, "POST", &t("hook"), None, &json!({})).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let a = r.json();
    assert_eq!(
        (a["channel"].as_str(), a["type"].as_str(), a["form"].as_str(), a["sent"].as_bool()),
        (Some("hook"), Some("portal"), Some("fixed"), Some(true))
    );
    assert!(a["at"].is_string() && a["elapsed_ms"].is_u64());
    assert!(a.get("to").is_none() && a.get("text").is_none(), "{a}");
    assert_eq!(rig.hook.requests().len(), 1);
    // The spacing: a second test of the channel gives 503 with the seconds that remain.
    let again = send(h, "POST", &t("hook"), None, &json!({})).await;
    assert_eq!(error(&again), (503, "server_busy".to_owned()));
    let wait: u64 = again.header("retry-after").unwrap().parse().unwrap();
    assert!((1..=10).contains(&wait), "{wait}");
    assert_eq!(rig.hook.requests().len(), 1);
    let r = send(h, "POST", &t("dlock"), None, &json!({})).await;
    assert_eq!((r.status, r.json()["form"].clone()), (200, json!("fixed")), "{}", r.text());
    // The form `bot`: the fixed text of a bot page, to the destination of `to`.
    let r = send(h, "POST", &t("dbot"), None, &json!({"to": "311"})).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!((r.json()["form"].clone(), r.json()["type"].clone()), (json!("bot"), json!("discord")));
    let sent = hits(&rig.bots, &format!("{API}/channels/311/messages"));
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert_eq!(sent[1]["content"], "Test from Hune");
    let r = send(h, "POST", &t("tbot"), None, &json!({"to": "-200"})).await;
    assert_eq!((r.status, r.json()["form"].clone()), (200, json!("bot")), "{}", r.text());
    assert_eq!(hits(&rig.bots, &tg("sendMessage"))[0]["chat_id"], "-200");
    let r = send(h, "POST", &t("tlock"), None, &json!({})).await;
    assert_eq!((r.status, r.json()["form"].clone()), (200, json!("fixed")), "{}", r.text());
    // The form `alert`: the draft is checked, then sent to the destination.
    let r = send(
        h,
        "POST",
        &t("dbot2"),
        None,
        &json!({"to": "311", "alert": draft(json!({"message": "{{title}}: {{count}}"}))}),
    )
    .await;
    assert_eq!((r.status, r.json()["form"].clone()), (200, json!("alert")), "{}", r.text());
    // The refusals of 28.10 rule 13: each one is a 400 and uses no place and no spacing.
    let bad = |name: &'static str, body: Value, pointer: &'static str| {
        let t = t(name);
        async move {
            let r = send(h, "POST", &t, None, &body).await;
            assert_eq!(error(&r), (400, "bad_request".to_owned()), "{name} {body}: {}", r.text());
            let e = r.json()["error"]["errors"][0]["pointer"].as_str().map(str::to_owned);
            assert_eq!(e.as_deref(), Some(pointer), "{name} {body}: {}", r.text());
        }
    };
    bad("dbot3", json!({}), "/to").await;
    bad("dbot3", json!({"to": "abc"}), "/to").await;
    bad("tbot", json!({"to": "@name"}), "/to").await;
    bad("hook", json!({"to": "311"}), "/to").await;
    bad("dlock", json!({"to": "311"}), "/to").await;
    bad("hook", json!({"alert": draft(json!({}))}), "/alert").await;
    bad("dbot3", json!({"to": "311", "alert": draft(json!({"uid": "Bad Uid"}))}), "/alert/uid").await;
    bad("dbot3", json!({"to": "311", "alert": draft(json!({"message": "{{lag}}"}))}), "/alert/message").await;
    bad("dbot3", json!({"to": "311", "alert": draft(json!({"message": "x".repeat(501)}))}), "/alert/message").await;
    bad("dbot3", json!({"to": "311", "alert": draft(json!({"title": ""}))}), "/alert/title").await;
    bad("dbot3", json!({"to": "311", "text": "free text"}), "/text").await;
    // A test of an id that the bot cannot reach: 502 with `destination_gone`, and no token.
    let r = send(h, "POST", &t("dbot3"), None, &json!({"to": "999"})).await;
    assert_eq!(error(&r), (502, "channel_failed".to_owned()), "{}", r.text());
    assert_eq!(r.json()["error"]["reason"], "destination_gone");
    no_token(&r);
    let r = send(h, "POST", &t("tbot2"), None, &json!({"to": "-999"})).await;
    assert_eq!(
        (error(&r), r.json()["error"]["reason"].clone()),
        ((502, "channel_failed".to_owned()), json!("destination_gone")),
        "{}",
        r.text()
    );
    no_token(&r);
    // An unknown name gives 404.
    assert_eq!(send(h, "POST", &t("nope"), None, &json!({})).await.status, 404);
    // A test writes no row: the sends of the channel are empty.
    let sends = read(h, "/api/channels/hook/sends?limit=10", None).await;
    assert_eq!(sends.json()["items"], json!([]), "{}", sends.text());
    // AL-C26: no token and no part of a description in the logs.
    for line in h.logger.memory_lines() {
        assert!(
            !line.contains(DISCORD_TOKEN) && !line.contains("telegram-bot-token") && !line.contains("secret detail"),
            "{line}"
        );
    }
}

/// An alert on the source `prod` with the given `notify` and the given format version.
fn alert2(uid: &str, title: &str, version: u32, notify: &Value) -> Value {
    json!({"format_version": version, "uid": uid, "title": title, "enabled": false, "unit": "percent", "every": "1m",
        "queries": [{"ref": "A", "source": "prod", "format": "table", "sql": ["SELECT host, value FROM cpu"],
            "time_from": "now-5m", "min_interval": null, "max_data_points": 1}],
        "expressions": [{"ref": "B", "kind": "threshold", "input": "A",
            "steps": [{"severity": "critical", "is": "above", "values": [90]}]}],
        "condition": "B", "fire_after": null, "keep_firing_for": null, "if_no_data": "error", "if_error": "error",
        "notify": notify})
}

fn to_two() -> Value {
    json!([{"after": "0m", "channels": [
        {"channel": "dbot", "to": "311", "label": "Acme Ops > alerts"}, {"channel": "dbot", "to": "312"}, "hook"]}])
}

async fn create(h: &Harness, token: Option<&str>, doc: &Value) -> Resp {
    send(h, "POST", "/api/alerts", token, &json!({"folder": FOLDER, "document": doc})).await
}

/// A `PUT` with the etag of the stored version.
async fn save(h: &Harness, token: Option<&str>, uid: &str, etag: &str, doc: &Value) -> Resp {
    let k = key();
    let quoted = format!("\"{etag}\"");
    let body = json!({"document": doc}).to_string();
    let mut headers: Vec<(&str, &str)> =
        vec![("Content-Type", "application/json"), ("Idempotency-Key", &k), ("If-Match", &quoted)];
    if let Some(t) = token {
        headers.push((HEADER, t));
    }
    call(h.addr, "PUT", &format!("/api/alerts/{uid}"), &headers, body.as_bytes()).await
}

fn pointers(r: &Resp) -> Vec<(String, String)> {
    r.json()["error"]["errors"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|e| (e["pointer"].as_str().unwrap().to_owned(), e["code"].as_str().unwrap().to_owned()))
                .collect()
        })
        .unwrap_or_default()
}

/// AL-A30: the save of an alert with destinations: the format version, the mismatch, a text item that names a bot.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn al_a30_the_save_of_an_alert_with_destinations() {
    let rig = start(None).await;
    let h = &rig.h;
    let r = create(h, None, &alert2("with-dest", "With destinations", 2, &to_two())).await;
    assert_eq!(r.status, 201, "{}", r.text());
    let stored = read(h, "/api/alerts/with-dest", None).await.json();
    assert_eq!(stored["document"]["format_version"], 2);
    assert_eq!(
        stored["document"]["notify"][0]["channels"][0],
        json!({"channel": "dbot", "to": "311", "label": "Acme Ops > alerts"})
    );
    assert_eq!(stored["document"]["notify"][0]["channels"][2], "hook");
    // A document with texts only stays at 1.
    let r = create(h, None, &alert2("texts-only", "Texts", 1, &json!([{"after": "0m", "channels": ["hook"]}]))).await;
    assert_eq!(r.status, 201, "{}", r.text());
    assert_eq!(read(h, "/api/alerts/texts-only", None).await.json()["document"]["format_version"], 1);
    // A mismatch gives bad_format, in each direction.
    let r = create(h, None, &alert2("m1", "M1", 2, &json!([{"after": "0m", "channels": ["hook"]}]))).await;
    assert_eq!(error(&r), (422, "invalid_document".to_owned()), "{}", r.text());
    assert!(pointers(&r).iter().any(|(_, c)| c == "bad_format"), "{:?}", pointers(&r));
    let r = create(h, None, &alert2("m2", "M2", 1, &to_two())).await;
    assert_eq!(r.status, 422, "{}", r.text());
    assert!(pointers(&r).iter().any(|(_, c)| c == "bad_format"), "{:?}", pointers(&r));
    // A text item that names a bot gives not_permitted at the item. A destination for a fixed channel and a lock too.
    let r = create(h, None, &alert2("m3", "M3", 1, &json!([{"after": "0m", "channels": ["dbot"]}]))).await;
    assert_eq!(pointers(&r), [("/notify/0/channels/0".to_owned(), "not_permitted".to_owned())], "{}", r.text());
    for (channel, to) in [("hook", "311"), ("dlock", "311")] {
        let notify = json!([{"after": "0m", "channels": [{"channel": channel, "to": to}]}]);
        let r = create(h, None, &alert2("m4", "M4", 2, &notify)).await;
        assert_eq!(r.status, 422, "{channel}: {}", r.text());
        assert!(
            pointers(&r).iter().any(|(p, c)| p.starts_with("/notify/0/channels/0") && c == "not_permitted"),
            "{:?}",
            pointers(&r)
        );
    }
    // A `to` of a bad form is refused at its pointer.
    let notify = json!([{"after": "0m", "channels": [{"channel": "dbot", "to": "not-an-id"}]}]);
    let r = create(h, None, &alert2("m5", "M5", 2, &notify)).await;
    assert_eq!(r.status, 422, "{}", r.text());
    assert!(pointers(&r).iter().any(|(p, _)| p == "/notify/0/channels/0/to"), "{:?}", pointers(&r));
    // The validate route and the dry run give the same refusal as the save, and write nothing.
    let r = send(
        h,
        "POST",
        "/api/alerts/validate",
        None,
        &json!({"folder": FOLDER, "document": alert2("m1", "M1", 2, &json!([{"after": "0m", "channels": ["hook"]}]))}),
    )
    .await;
    assert_eq!((r.status, r.json()["valid"].clone()), (200, json!(false)), "{}", r.text());
    assert_eq!(r.json()["errors"][0]["code"], "bad_format");
    // The limits of 22.22 at the route: a Message of 501 characters is out_of_range at /message, a Line of 201 at /series_line.
    let mut doc = alert2("m6", "M6", 1, &json!([{"after": "0m", "channels": ["hook"]}]));
    doc["message"] = json!("x".repeat(501));
    doc["series_line"] = json!("y".repeat(201));
    let r = create(h, None, &doc).await;
    let p = pointers(&r);
    assert!(p.contains(&("/message".to_owned(), "out_of_range".to_owned())), "{p:?} {}", r.text());
    assert!(p.contains(&("/series_line".to_owned(), "out_of_range".to_owned())), "{p:?}");
    // A save that changes only the title keeps the destinations.
    let etag = etag_of(&read(h, "/api/alerts/with-dest", None).await);
    let mut doc = alert2("with-dest", "A new title", 2, &to_two());
    doc["title"] = json!("A new title");
    let r = save(h, None, "with-dest", &etag, &doc).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let stored = read(h, "/api/alerts/with-dest", None).await.json();
    assert_eq!(stored["document"]["notify"][0]["channels"][1], json!({"channel": "dbot", "to": "312"}));
}

fn bob_grants(extra: Vec<(&'static str, &'static str)>) -> impl Fn(&Q) -> Ans + Send + Sync + 'static {
    let mut list = vec![
        ("alert.read", ""),
        ("alert.write", ""),
        ("source.query", ""),
        ("channel.notify", ""),
        ("dashboard.write", ""),
    ];
    list.extend(extra);
    grants(list)
}

fn writes(pdp: &Pdp) -> Vec<String> {
    let mut v: Vec<String> =
        pdp.asked().iter().filter(|q| q.action == "alert.channel.write").map(|q| q.short()).collect();
    v.sort();
    v.dedup();
    v
}

/// AL-X22: the question 4 of the save: a create asks `alert.channel.write` for each channel with a destination, a save
/// asks it for a new destination only, and an edit of the label asks nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn al_x22_the_question_four_of_the_save() {
    let pdp = Pdp::start(bob_grants(vec![("alert.channel.write", "")])).await;
    let rig = start(Some(&pdp)).await;
    let h = &rig.h;
    let t = token("user:bob");
    pdp.clear();
    let r = create(h, Some(&t), &alert2("x22", "X22", 2, &to_two())).await;
    assert_eq!(r.status, 201, "{}", r.text());
    assert_eq!(writes(&pdp), ["channel:dbot"], "a create asks it for the bot only: {:?}", pdp.asked());
    let etag = etag_of(&read(h, "/api/alerts/x22", Some(&t)).await);
    // A subject that has no `alert.channel.write` saves the alert with the same destinations, and an edit of the label.
    pdp.set_rules(bob_grants(vec![]));
    pdp.clear();
    let relabel = json!([{"after": "0m", "channels": [
        {"channel": "dbot", "to": "311", "label": "Another label"}, {"channel": "dbot", "to": "312"}, "hook"]}]);
    let r = save(h, Some(&t), "x22", &etag, &alert2("x22", "X22 again", 2, &relabel)).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert!(writes(&pdp).is_empty(), "{:?}", pdp.asked());
    let etag = r.json()["etag"].as_str().unwrap().to_owned();
    // A new destination needs the right, and the refusal names the action.
    let more = json!([{"after": "0m", "channels": [
        {"channel": "dbot", "to": "311"}, {"channel": "dbot", "to": "313"}, "hook"]}]);
    pdp.clear();
    let r = save(h, Some(&t), "x22", &etag, &alert2("x22", "X22 again", 2, &more)).await;
    assert_eq!(error(&r), (403, "forbidden".to_owned()), "{}", r.text());
    assert_eq!(r.json()["error"]["action"], "alert.write", "27.19: the action of the use of the route");
    assert_eq!(writes(&pdp), ["channel:dbot"]);
    // The right on the channel `dbot` is enough, and a right on another channel is not.
    pdp.set_rules(bob_grants(vec![("alert.channel.write", "channel:dbot2")]));
    let r = save(h, Some(&t), "x22", &etag, &alert2("x22", "X22 again", 2, &more)).await;
    assert_eq!(r.status, 403, "{}", r.text());
    pdp.set_rules(bob_grants(vec![("alert.channel.write", "channel:dbot")]));
    let r = save(h, Some(&t), "x22", &etag, &alert2("x22", "X22 again", 2, &more)).await;
    assert_eq!(r.status, 200, "{}", r.text());
    // A create with a destination and no right is refused, and nothing is stored.
    pdp.set_rules(bob_grants(vec![]));
    let r = create(h, Some(&t), &alert2("x22b", "X22b", 2, &to_two())).await;
    assert_eq!(r.status, 403, "{}", r.text());
    assert_eq!(read(h, "/api/alerts/x22b", Some(&t)).await.status, 404);
    // A create with texts only asks no `alert.channel.write`.
    pdp.clear();
    let r = create(h, Some(&t), &alert2("x22c", "X22c", 1, &json!([{"after": "0m", "channels": ["hook"]}]))).await;
    assert_eq!(r.status, 201, "{}", r.text());
    assert!(writes(&pdp).is_empty());
}

/// AL-X21: the two routes of the picker ask `alert.channel.write`, and never `channel.notify`. The display answer of
/// `writable` follows the right.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn al_x21_the_picker_routes_ask_alert_channel_write() {
    let pdp =
        Pdp::start(grants(vec![("channel.notify", ""), ("alert.read", ""), ("alert.channel.write", "channel:dbot2")]))
            .await;
    let rig = start(Some(&pdp)).await;
    let h = &rig.h;
    let t = token("user:bob");
    // A subject with `channel.notify` only gets 403 for each channel and each of the two routes, whatever its type.
    for path in [
        "/api/channels/dbot/targets",
        "/api/channels/hook/targets",
        "/api/channels/dlock/targets",
        "/api/channels/tbot/targets",
        "/api/channels/tbot/targets/find?q=@shop_alerts",
        "/api/channels/hook/targets/find?q=@shop_alerts",
    ] {
        pdp.clear();
        let r = read(h, path, Some(&t)).await;
        assert_eq!(error(&r), (403, "forbidden".to_owned()), "{path}: {}", r.text());
        assert_eq!(r.json()["error"]["action"], "alert.channel.write");
        let asked = pdp.asked();
        assert_eq!(asked.len(), 1, "{path}: {asked:?}");
        assert_eq!(asked[0].action, "alert.channel.write");
        assert!(!asked[0].subtree && !asked.iter().any(|q| q.action == "channel.notify"));
    }
    // An unknown name gives 404 and no question.
    pdp.clear();
    assert_eq!(error(&read(h, "/api/channels/nope/targets", Some(&t)).await), (404, "not_found".to_owned()));
    assert!(pdp.asked().is_empty());
    // The right on `dbot2` opens its list, and the type of another channel stays hidden behind the 403.
    let r = read(h, "/api/channels/dbot2/targets", Some(&t)).await;
    assert_eq!(r.status, 200, "{}", r.text());
    // `writable` follows the display answer: true for `dbot2` only. A lock and a fixed channel are false.
    let list = read(h, "/api/channels", Some(&t)).await.json();
    let writable: Vec<&str> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["writable"] == true)
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    assert_eq!(writable, ["dbot2"], "{list}");
    // A PDP that is down gives 503.
    pdp.set_fault(Fault::Status503);
    let r = read(h, "/api/channels/dbot/targets", Some(&t)).await;
    assert_eq!(r.status, 503, "{}", r.text());
    assert_eq!(r.code(), "pdp_unavailable");
}

/// AL-X23: the test route asks `channel.notify` only.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn al_x23_the_test_route_asks_channel_notify_only() {
    let pdp = Pdp::start(grants(vec![("channel.notify", "channel:dbot")])).await;
    let rig = start(Some(&pdp)).await;
    let h = &rig.h;
    let t = token("user:bob");
    pdp.clear();
    let r = send(h, "POST", "/api/channels/dbot/test", Some(&t), &json!({"to": "311"})).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let asked = pdp.asked();
    assert!(asked.iter().all(|q| q.action == "channel.notify" && q.short() == "channel:dbot"), "{asked:?}");
    // The reverse: `alert.channel.write` without `channel.notify` gives 403.
    pdp.set_rules(grants(vec![("alert.channel.write", "")]));
    let r = send(h, "POST", "/api/channels/dbot2/test", Some(&t), &json!({"to": "311"})).await;
    assert_eq!((r.status, r.json()["error"]["action"].clone()), (403, json!("channel.notify")), "{}", r.text());
}

/// AL-X24: `used_by` holds the alerts that the subject can read, and the counts cover them only.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn al_x24_used_by_follows_the_alerts_that_the_subject_reads() {
    let pdp = Pdp::start(bob_grants(vec![("alert.channel.write", "")])).await;
    let rig = start(Some(&pdp)).await;
    let h = &rig.h;
    let t = token("user:bob");
    assert_eq!(create(h, Some(&t), &alert2("seen", "Seen", 2, &to_two())).await.status, 201);
    let other = json!([{"after": "0m", "channels": [{"channel": "dbot", "to": "400"}]}]);
    assert_eq!(create(h, Some(&t), &alert2("hidden", "Hidden", 2, &other)).await.status, 201);
    let item = |list: &Value, name: &str| {
        list["items"].as_array().unwrap().iter().find(|c| c["name"] == name).unwrap().clone()
    };
    let full = read(h, "/api/channels", Some(&t)).await.json();
    let dbot = item(&full, "dbot");
    assert_eq!((dbot["used_by_alerts"].clone(), dbot["used_by_destinations"].clone()), (json!(2), json!(3)), "{dbot}");
    // The subject reads `seen` only.
    pdp.set_rules(grants(vec![("alert.read", "folder:ops/alert:seen"), ("channel.notify", "")]));
    let part = read(h, "/api/channels", Some(&t)).await.json();
    let dbot = item(&part, "dbot");
    let uids: Vec<&str> = dbot["used_by"].as_array().unwrap().iter().map(|u| u["uid"].as_str().unwrap()).collect();
    assert_eq!(uids, ["seen", "seen"], "{dbot}");
    assert_eq!(
        (dbot["used_by_alerts"].clone(), dbot["used_by_destinations"].clone(), dbot["used_by_more"].clone()),
        (json!(1), json!(2), json!(0))
    );
    // A subject with no `alert.read` gets `used_by` = [] and counts of zero.
    pdp.set_rules(grants(vec![("channel.notify", "")]));
    let none = read(h, "/api/channels", Some(&t)).await.json();
    for c in none["items"].as_array().unwrap() {
        assert_eq!(
            (c["used_by"].clone(), c["used_by_alerts"].clone(), c["used_by_destinations"].clone()),
            (json!([]), json!(0), json!(0)),
            "{c}"
        );
    }
}

/// AL-A32: the folder on the fly. `POST /api/folders` asks `dashboard.write`, and the create of the alert asks
/// `alert.write`. A second folder with the same id gives `409 already_exists`, and a failed create keeps the folder.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn al_a32_the_folder_on_the_fly() {
    let pdp = Pdp::start(grants(vec![("dashboard.write", ""), ("dashboard.read", ""), ("alert.read", "")])).await;
    let rig = start(Some(&pdp)).await;
    let h = &rig.h;
    let t = token("user:bob");
    let doc = alert2("fly", "Fly", 1, &json!([{"after": "0m", "channels": ["hook"]}]));
    let folder = |id: &str| json!({"id": id, "title": "Orders on call"});
    // `dashboard.write` only: the folder is made, the alert is refused.
    let r = send(h, "POST", "/api/folders", Some(&t), &folder("orders-on-call")).await;
    assert_eq!((r.status, r.json()["id"].clone()), (201, json!("orders-on-call")), "{}", r.text());
    let r = send(h, "POST", "/api/alerts", Some(&t), &json!({"folder": "orders-on-call", "document": doc})).await;
    assert_eq!(r.status, 403, "{}", r.text());
    // The folder stays after the refused create.
    let list = read(h, "/api/folders", Some(&t)).await.json();
    assert!(list.to_string().contains("orders-on-call"), "{list}");
    // The same id twice.
    let r = send(h, "POST", "/api/folders", Some(&t), &folder("orders-on-call")).await;
    assert_eq!(error(&r), (409, "already_exists".to_owned()), "{}", r.text());
    // `alert.write` only: the folder is refused.
    pdp.set_rules(grants(vec![
        ("alert.write", ""),
        ("source.query", ""),
        ("channel.notify", ""),
        ("alert.read", ""),
        ("dashboard.read", ""),
    ]));
    let r = send(h, "POST", "/api/folders", Some(&t), &folder("another")).await;
    assert_eq!(r.status, 403, "{}", r.text());
    // Both rights: the create works in the folder that the page made.
    pdp.set_rules(bob_grants(vec![]));
    let r = send(h, "POST", "/api/alerts", Some(&t), &json!({"folder": "orders-on-call", "document": doc})).await;
    assert_eq!(r.status, 201, "{}", r.text());
    // The server never makes a folder at the create of an alert: an unknown folder is refused.
    let r = send(h, "POST", "/api/alerts", Some(&t), &json!({"folder": "never-made", "document": alert2("fly2", "Fly 2", 1, &json!([{"after": "0m", "channels": ["hook"]}]))})).await;
    assert!(matches!(r.status, 403 | 404), "{}", r.text());
    assert!(!read(h, "/api/folders", Some(&t)).await.json().to_string().contains("never-made"));
}

/// AL-A31, AL-C27 at the route level: an alert with two destinations of one bot in one step. The engine sends one message to
/// each destination, and the incident routes show the pair of each message, the escalation with `to` and `label`, and
/// the names of the channels in `next_step`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn al_a31_al_c27_the_incident_routes_with_destinations() {
    let rig = start(None).await;
    let h = &rig.h;
    wait_leader(h, Duration::from_secs(10)).await;
    let notify = json!([
        {"after": "0m", "channels": [
            {"channel": "dbot", "to": "311", "label": "Acme Ops > alerts"}, {"channel": "dbot", "to": "312"}, "hook"]},
        {"after": "1h", "channels": ["dlock", {"channel": "dbot", "to": "313"}]}]);
    let mut doc = alert2("two-dest", "Two destinations", 2, &notify);
    doc["enabled"] = json!(true);
    doc["every"] = json!("1s");
    let r = create(h, None, &doc).await;
    assert_eq!(r.status, 201, "{}", r.text());
    let path311 = format!("{API}/channels/311/messages");
    let path312 = format!("{API}/channels/312/messages");
    rig.bots.route(&path312, ok(&json!({"id": "9002"})));
    eventually("a message for each destination", Duration::from_secs(30), || async {
        !hits(&rig.bots, &path311).is_empty()
            && !hits(&rig.bots, &path312).is_empty()
            && !rig.hook.requests().is_empty()
    })
    .await;
    eventually("the incident", Duration::from_secs(10), || async {
        read(h, "/api/incidents", None).await.json()["items"].as_array().is_some_and(|a| !a.is_empty())
    })
    .await;
    let list = read(h, "/api/incidents", None).await.json();
    let id = list["items"][0]["id"].as_str().unwrap().to_owned();
    let one = read(h, &format!("/api/incidents/{id}"), None).await.json();
    // `messages[].destination` is null for a fixed channel and `{to, label}` for a bot. Each pair has its own message.
    let pairs: Vec<(u64, String, Value)> = one["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| (m["step"].as_u64().unwrap(), m["channel"].as_str().unwrap().to_owned(), m["destination"].clone()))
        .collect();
    assert_eq!(pairs.len(), 5, "{pairs:?}");
    for want in [
        (1, "dbot", json!({"to": "311", "label": "Acme Ops > alerts"})),
        (1, "dbot", json!({"to": "312", "label": null})),
        (1, "hook", Value::Null),
        (2, "dbot", json!({"to": "313", "label": null})),
        (2, "dlock", Value::Null),
    ] {
        assert!(pairs.contains(&(want.0, want.1.to_owned(), want.2.clone())), "{want:?} not in {pairs:?}");
    }
    // The text of a message holds no destination and no label.
    assert!(!one.to_string().contains("\"to\":\"311\",\"text\""));
    // `next_step.channels` holds the names, each one time.
    assert_eq!(one["next_step"]["channels"], json!(["dlock", "dbot"]), "{}", one["next_step"]);
    assert_eq!(one["next_step"]["step"], 2);
    // `escalation.steps[].channels[]` has `name`, `to`, `label` and `notified`: one item for each pair.
    let status = read(h, "/api/alerts/two-dest", None).await.json();
    let steps = &status["status"]["incidents"][0]["escalation"]["steps"];
    assert_eq!(
        steps[0]["channels"][0],
        json!({"name": "dbot", "to": "311", "label": "Acme Ops > alerts", "notified": true})
    );
    assert_eq!(steps[0]["channels"][1], json!({"name": "dbot", "to": "312", "label": null, "notified": true}));
    assert_eq!(steps[0]["channels"][2], json!({"name": "hook", "to": null, "label": null, "notified": true}));
    assert_eq!(steps[1]["channels"][0], json!({"name": "dlock", "to": null, "label": null, "notified": false}));
    assert_eq!(steps[1]["channels"][1], json!({"name": "dbot", "to": "313", "label": null, "notified": false}));
    assert_eq!(steps[1]["state"], "later");
    // AL-C27 at the route: one request for each destination, to its own path.
    assert_eq!(hits(&rig.bots, &path311).len(), 1);
    assert_eq!(hits(&rig.bots, &path312).len(), 1);
    // The list of the channel `dbot`: the sends carry the destination of each row. The bot server records a request
    // before the engine writes its row, so the list can have one row less for a short time.
    eventually("the two sends of the channel dbot", Duration::from_secs(10), || async {
        read(h, "/api/channels/dbot/sends?limit=10", None).await.json()["items"]
            .as_array()
            .is_some_and(|a| a.len() == 2)
    })
    .await;
    let sends = read(h, "/api/channels/dbot/sends?limit=10", None).await.json();
    let mut to: Vec<Value> = sends["items"].as_array().unwrap().iter().map(|i| i["destination"].clone()).collect();
    to.sort_by_key(Value::to_string);
    assert_eq!(to, [json!({"to": "311", "label": "Acme Ops > alerts"}), json!({"to": "312", "label": null})]);
}

/// AL-X22, AL-A30: a restore compares the destinations of the restored version with the current version, and a
/// restore of a deleted alert counts each destination as new.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn al_x22_a_restore_compares_with_the_current_version() {
    let pdp = Pdp::start(bob_grants(vec![("alert.channel.write", ""), ("alert.read", "")])).await;
    let rig = start(Some(&pdp)).await;
    let h = &rig.h;
    let t = token("user:bob");
    let one = |to: &str| json!([{"after": "0m", "channels": [{"channel": "dbot", "to": to}]}]);
    assert_eq!(create(h, Some(&t), &alert2("rest", "Rest", 2, &one("311"))).await.status, 201);
    let etag = etag_of(&read(h, "/api/alerts/rest", Some(&t)).await);
    let r = save(h, Some(&t), "rest", &etag, &alert2("rest", "Rest", 2, &one("313"))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let etag = r.json()["etag"].as_str().unwrap().to_owned();
    let restore = |token: String, etag: String| {
        let k = key();
        async move {
            let body = json!({"version": 1}).to_string();
            let quoted = format!("\"{etag}\"");
            let headers: Vec<(&str, &str)> = vec![
                ("Content-Type", "application/json"),
                ("Idempotency-Key", &k),
                ("If-Match", &quoted),
                (HEADER, &token),
            ];
            call(h.addr, "POST", "/api/alerts/rest/restore", &headers, body.as_bytes()).await
        }
    };
    // The version 1 has the destination 311, and the current version has 313: 311 is new, so the right is needed.
    pdp.set_rules(bob_grants(vec![("alert.read", "")]));
    pdp.clear();
    let r = restore(t.clone(), etag.clone()).await;
    assert_eq!(error(&r), (403, "forbidden".to_owned()), "{}", r.text());
    assert_eq!(writes(&pdp), ["channel:dbot"]);
    pdp.set_rules(bob_grants(vec![("alert.read", ""), ("alert.channel.write", "")]));
    let r = restore(t.clone(), etag).await;
    assert_eq!(r.status, 200, "{}", r.text());
    // A restore of a version whose destinations equal the current ones asks no `alert.channel.write`.
    let etag = r.json()["etag"].as_str().unwrap().to_owned();
    pdp.set_rules(bob_grants(vec![("alert.read", "")]));
    pdp.clear();
    let r = restore(t.clone(), etag).await;
    assert!(matches!(r.status, 200 | 409), "{}", r.text());
    assert!(writes(&pdp).is_empty(), "{:?}", pdp.asked());
}

/// AL-A17: `used_by` is cut at `MAX_USED_BY` items, and `used_by_more` counts the items that the cap left out. The
/// counts `used_by_alerts` and `used_by_destinations` cover all the visible items.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn al_a17_used_by_is_cut_at_the_cap() {
    let rig = start(None).await;
    let h = &rig.h;
    let total = crate::server::alerts::limits::MAX_USED_BY + 3;
    for i in 0..total {
        let notify = json!([{"after": "0m", "channels": [{"channel": "dbot2", "to": format!("{}", 500 + i)}]}]);
        let r = create(h, None, &alert2(&format!("cap-{i:03}"), &format!("Cap {i:03}"), 2, &notify)).await;
        assert_eq!(r.status, 201, "{i}: {}", r.text());
    }
    let list = read(h, "/api/channels", None).await.json();
    let item = list["items"].as_array().unwrap().iter().find(|c| c["name"] == "dbot2").unwrap().clone();
    assert_eq!(item["used_by"].as_array().unwrap().len(), crate::server::alerts::limits::MAX_USED_BY);
    assert_eq!(
        (item["used_by_alerts"].clone(), item["used_by_destinations"].clone(), item["used_by_more"].clone()),
        (json!(total), json!(total), json!(3))
    );
    // The list is in the byte order of the name, and no secret, URL or address is in it.
    let names: Vec<&str> = list["items"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    assert_eq!(names, sorted);
    let text = list.to_string();
    assert!(
        !text.contains(DISCORD_TOKEN) && !text.contains("127.0.0.1") && !text.contains("telegram-bot-token"),
        "{text}"
    );
    // `last_send` is null for a channel with no send; the sends route holds `limit` and a bound.
    assert_eq!(item["last_send"], Value::Null);
    assert_eq!(read(h, "/api/channels/hook/sends?limit=101", None).await.status, 400);
    assert_eq!(read(h, "/api/channels/nope/sends?limit=10", None).await.status, 404);
}
