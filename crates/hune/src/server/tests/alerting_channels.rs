// SPDX-License-Identifier: MIT OR Apache-2.0
//! The clients of the channel types against one fake server for each type (32.7, AL-C), with no database: the
//! requests and the answers of 28.4 to 28.8, the classes of 28.9, TLS (28.2), plain HTTP (28.2 rule 11) and the test
//! send of 28.10. The dispatcher with its outbox is in `alerting_dispatch`.

use super::alert_api::{closed_state_database, fill, read_only};
use super::fake_channels::{CA, FakeHttp, FakeSmtp, OTHER_CA, Reply, SmtpMode};
use super::harness::{Harness, call, test_timing};
use crate::alerting::channels::{Attempt, Channels, Class, Outgoing};
use crate::config::{
    AlertingConfig, AlertingEnabled, ChannelConfig, ChannelKind, DiscordTarget, PortalRecipient, Secret, SmtpTls,
};
use hune_core::alert::message::{AlertFacts, ChannelType, Keys, RowFacts, email_message, message_text};
use hune_core::alert::state::{IncidentKind, Listed, Message, RowKind, Word};
use hune_core::alert::{Level, LevelIs, Severity};
use hune_core::time::UtcMillis;
use serde_json::Value;
use std::time::Duration;

const KEY: &str = "hune-0192a1b2-0000-7000-8000-00000000000a";
const PORTAL_KEY: &str = "portal-key-0001";
const HEADER_VALUE: &str = "webhook-secret-0001";
const BOT_TOKEN: &str = "123456:bot-token-0001";
const SMTP_PASSWORD: &str = "smtp-password-0001";

fn at() -> UtcMillis {
    UtcMillis::parse_rfc3339("2026-12-01T12:03:30.000Z").unwrap()
}

/// The keys of the block `alerting` with the channels and the CA bytes of a test.
pub(super) fn keys_with(channels: Vec<ChannelConfig>, ca_pem: Option<&[u8]>) -> AlertingEnabled {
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
        max_series_listed: 3,
        public_url: "https://hune.example.org".to_owned(),
        ca_file: ca_pem.map(|_| "/run/secrets/ca.pem".into()),
        ca_pem: ca_pem.map(<[u8]>::to_vec),
        state: crate::config::StateConfig::StorePostgres,
        channels,
    }
}

fn channel(name: &str, kind: ChannelKind) -> ChannelConfig {
    ChannelConfig { name: name.to_owned(), label: name.to_owned(), timeout: Duration::from_secs(2), kind }
}

pub(super) fn portal(base_url: &str, plain_http: bool) -> ChannelKind {
    ChannelKind::Portal {
        base_url: base_url.to_owned(),
        plain_http,
        api_key: Secret::new(PORTAL_KEY.to_owned()),
        recipient: PortalRecipient::Group("ops".to_owned()),
    }
}

pub(super) fn webhook(url: &str, plain_http: bool) -> ChannelKind {
    ChannelKind::Webhook {
        url: Secret::new(url.to_owned()),
        plain_http,
        header_name: "X-Hune-Key".to_owned(),
        header_value: Secret::new(HEADER_VALUE.to_owned()),
    }
}

fn telegram(base_url: &str) -> ChannelKind {
    ChannelKind::Telegram {
        base_url: base_url.to_owned(),
        bot_token: Secret::new(BOT_TOKEN.to_owned()),
        chat_id: Some("-1001234567890".to_owned()),
    }
}

fn discord_bot(base_url: &str) -> ChannelKind {
    ChannelKind::Discord {
        target: DiscordTarget::Bot {
            base_url: base_url.to_owned(),
            bot_token: Secret::new(BOT_TOKEN.to_owned()),
            channel_id: Some("123456789012345678".to_owned()),
        },
    }
}

fn discord(url: &str) -> ChannelKind {
    ChannelKind::Discord { target: DiscordTarget::Webhook { url: Secret::new(url.to_owned()) } }
}

fn email(host: &str, port: u16, tls: SmtpTls) -> ChannelKind {
    ChannelKind::Email {
        smtp_host: host.to_owned(),
        smtp_port: port,
        tls,
        user: "hune".to_owned(),
        password: Secret::new(SMTP_PASSWORD.to_owned()),
        from: "hune@example.org".to_owned(),
        to: vec!["ops@example.org".to_owned(), "oncall@example.org".to_owned()],
    }
}

/// Sends one attempt of `text` through a channel of the kind `kind`.
async fn send(kind: ChannelKind, ca: Option<&[u8]>, text: &str) -> Attempt {
    let channels = Channels::new(&keys_with(vec![channel("c", kind)], ca)).unwrap();
    channels.get("c").unwrap().send(&Outgoing { text, key: KEY, at: at(), destination: None }).await
}

fn class(a: &Attempt) -> Option<(Class, bool)> {
    a.failure.map(|f| (f.class, f.retry))
}

/// The input of AL-N01 (28.12), or of AL-N09 with `hostile`.
fn message(hostile: bool) -> (String, Message) {
    let key = if hostile { "host=<b>x</b>, owner=@everyone, team=*ops*" } else { "host=ch-1" };
    let m = Message {
        word: Word::Firing,
        level: Severity::Critical,
        kind: IncidentKind::Firing,
        step: 1,
        steps: 2,
        opened_at: UtcMillis::parse_rfc3339("2026-12-01T12:03:00.000Z").unwrap(),
        closed_at: None,
        closed_by: None,
        reason: None,
        series: vec![Listed { key: key.to_owned(), value: Some(61.2), level: Some(Severity::Critical), firing: true }],
    };
    (key.to_owned(), m)
}

fn text_of(ty: ChannelType, m: &Message) -> String {
    let level = Level { severity: Severity::Warning, is: LevelIs::Above, values: vec![20.0] };
    let alert = AlertFacts {
        uid: "api-errors",
        title: Some("API error rate while the API answers"),
        folder: Some("api"),
        unit: "percent",
        first_level: Some(&level),
    };
    let row =
        RowFacts { kind: RowKind::Opened, incident: "0192a1b2-0000-7000-8000-000000000001", channel: "c", at: at() };
    message_text(ty, &Keys { public_url: "https://hune.example.org", max_series_listed: 3 }, &alert, &row, m)
}

#[tokio::test]
async fn al_c01_portal_sends_the_title_with_the_bearer_key_and_the_idempotency_key() {
    let fake = FakeHttp::start(true, Reply::status(201, r#"{"id":"i1","targets":2}"#)).await;
    let title = "[critical] FIRING API error rate while the API answers (api-errors)";
    let a = send(portal(&fake.url(true, ""), false), Some(CA), title).await;
    assert_eq!((class(&a), a.status, a.targets), (None, Some(201), Some(2)));
    let r = &fake.requests()[0];
    assert_eq!((r.method.as_str(), r.path.as_str()), ("POST", "/api/v1/alerts"));
    assert_eq!(r.header("authorization"), Some(format!("Bearer {PORTAL_KEY}").as_str()));
    assert_eq!(r.header("idempotency-key"), Some(KEY));
    assert_eq!(r.header("user-agent"), Some(format!("hune/{}", env!("CARGO_PKG_VERSION")).as_str()));
    assert_eq!(r.header("content-type"), Some("application/json"));
    assert_eq!(String::from_utf8_lossy(&r.body), format!(r#"{{"group":"ops","title":"{title}"}}"#));
    // A resend: `200` with `"duplicate": true` is a success; `200` with no such member is the class `protocol`.
    fake.push(Reply::status(200, r#"{"duplicate":true}"#));
    let a = send(portal(&fake.url(true, ""), false), Some(CA), title).await;
    assert_eq!((class(&a), a.status, a.targets), (None, Some(200), None));
    fake.push(Reply::status(200, r#"{"id":"i1"}"#));
    let a = send(portal(&fake.url(true, ""), false), Some(CA), title).await;
    assert_eq!((class(&a), a.status), (Some((Class::Protocol, true)), Some(200)));
    // A key with no `alert.send` on the group: `403` and the code of the portal, final.
    fake.push(Reply::status(403, r#"{"error":{"code":"forbidden_group","message":"no"}}"#));
    let a = send(portal(&fake.url(true, ""), false), Some(CA), title).await;
    assert_eq!(
        (class(&a), a.status, a.remote_code.as_deref()),
        (Some((Class::Status, false)), Some(403), Some("forbidden_group"))
    );
    assert!(fake.requests().iter().all(|r| r.header("idempotency-key") == Some(KEY)));
}

#[tokio::test]
async fn al_c02_webhook_sends_the_frozen_body_with_the_header_of_the_channel() {
    let fake = FakeHttp::start(true, Reply::status(204, "")).await;
    let body = r#"{"schema":"hune.alert.v1","word":"FIRING","kind":"firing","channel":"billing-webhook","incident_id":"0192a1b2-0000-7000-8000-000000000001","alert":{"uid":"api-errors","title":"API error rate while the API answers","folder":"api"},"level":"critical","step":1,"steps":2,"opened_at":"2026-12-01T12:03:00.000Z","closed_at":null,"close_reason":null,"at":"2026-12-01T12:03:30.000Z","series":[{"key":"host=ch-1","labels":{"host":"ch-1"},"value":61.2,"value_text":"61.2%","level":"critical"},{"key":"host=ch-2","labels":{"host":"ch-2"},"value":22,"value_text":"22%","level":"warning"}],"more":0,"reason":null,"url":"https://hune.example.org/alerts#alert=api-errors"}"#;
    let url = fake.url(true, "/hooks/hune");
    for _ in 0..2 {
        let a = send(webhook(&url, false), Some(CA), body).await;
        assert_eq!((class(&a), a.status, a.remote_code), (None, Some(204), None));
    }
    let rs = fake.requests();
    assert_eq!(rs.len(), 2);
    for r in &rs {
        assert_eq!(r.path, "/hooks/hune");
        assert_eq!(r.body, body.as_bytes(), "the body is the frozen text");
        assert_eq!(r.header("x-hune-key"), Some(HEADER_VALUE));
        assert_eq!(r.header("idempotency-key"), Some(KEY), "each attempt has the same key");
        assert_eq!(r.header("content-type"), Some("application/json"));
    }
}

#[tokio::test]
async fn al_c03_telegram_sends_plain_text_with_the_token_in_the_path() {
    let fake = FakeHttp::start(true, Reply::status(200, r#"{"ok":true,"result":{"message_id":1}}"#)).await;
    let (_, m) = message(true);
    let text = text_of(ChannelType::Telegram, &m);
    let a = send(telegram(&fake.url(true, "")), Some(CA), &text).await;
    assert_eq!((class(&a), a.status), (None, Some(200)));
    let r = &fake.requests()[0];
    assert_eq!(r.path, format!("/bot{BOT_TOKEN}/sendMessage"));
    let j = r.json();
    assert_eq!(j["chat_id"], "-1001234567890");
    assert_eq!(j["text"], text.as_str());
    assert_eq!(j["link_preview_options"], serde_json::json!({"is_disabled": true}));
    assert!(j.get("parse_mode").is_none() && j.get("entities").is_none());
    assert!(r.header("idempotency-key").is_none());
    // `200` with `"ok": false`: `rejected`, final for 400 and tried again for 429 and 502.
    for (code, retry) in [(400, false), (429, true), (502, true)] {
        fake.push(Reply::status(200, &format!(r#"{{"ok":false,"error_code":{code},"description":"x"}}"#)));
        let a = send(telegram(&fake.url(true, "")), Some(CA), &text).await;
        assert_eq!((class(&a), a.remote_code), (Some((Class::Rejected, retry)), Some(code.to_string())));
    }
}

#[tokio::test]
async fn al_c04_discord_sends_the_escaped_text_with_no_mention_and_no_embed() {
    let fake = FakeHttp::start(true, Reply::status(204, "")).await;
    let (_, m) = message(true);
    let text = text_of(ChannelType::Discord, &m);
    let vectors: Value =
        serde_json::from_str(include_str!("../../../../../tests/golden/alert/AL-N-messages.json")).unwrap();
    let n10 = vectors["cases"].as_array().unwrap().iter().find(|c| c["id"] == "AL-N10").unwrap();
    assert_eq!(text, n10["expect"]["text"].as_str().unwrap());
    let a = send(discord(&fake.url(true, "/api/webhooks/42/hook-token")), Some(CA), &text).await;
    assert_eq!((class(&a), a.status), (None, Some(204)));
    let r = &fake.requests()[0];
    assert_eq!(r.path, "/api/webhooks/42/hook-token");
    let j = r.json();
    assert_eq!(j["content"], text.as_str());
    assert_eq!(j["allowed_mentions"], serde_json::json!({"parse": []}));
    assert_eq!(j["flags"], 4);
}

/// The bot form of the type `discord` (28.7): the same body as the webhook, a request to the channel, and the
/// header `Authorization: Bot <token>`.
#[tokio::test]
async fn al_c04a_discord_with_a_bot_sends_the_same_body_to_the_channel_with_the_bot_header() {
    let fake = FakeHttp::start(true, Reply::status(200, r#"{"id":"1","channel_id":"123456789012345678"}"#)).await;
    let (_, m) = message(true);
    let text = text_of(ChannelType::Discord, &m);
    let a = send(discord_bot(&fake.url(true, "/api/v10")), Some(CA), &text).await;
    assert_eq!((class(&a), a.status), (None, Some(200)));
    let r = &fake.requests()[0];
    assert_eq!(r.path, "/api/v10/channels/123456789012345678/messages");
    assert_eq!(r.header("authorization"), Some(format!("Bot {BOT_TOKEN}").as_str()));
    assert_eq!(r.header("content-type"), Some("application/json"));
    assert_eq!(r.header("user-agent"), Some(format!("hune/{}", env!("CARGO_PKG_VERSION")).as_str()));
    let j = r.json();
    assert_eq!(j["content"], text.as_str());
    assert_eq!(j["allowed_mentions"], serde_json::json!({"parse": []}));
    assert_eq!(j["flags"], 4);
    // A refusal of the bot gives the status and the remote code, as the webhook does (28.9).
    for (status, code, retry) in
        [(401, 0, false), (403, 50007, false), (400, 50035, false), (429, 0, true), (502, 0, true)]
    {
        let body =
            if code == 0 { r#"{"message":"x"}"#.to_owned() } else { format!(r#"{{"code":{code},"message":"x"}}"#) };
        fake.push(Reply::status(status, &body));
        let a = send(discord_bot(&fake.url(true, "/api/v10")), Some(CA), &text).await;
        assert_eq!(class(&a), Some((Class::Status, retry)), "{status}");
        assert_eq!(a.remote_code, (code != 0).then(|| code.to_string()), "{status}");
    }
}

fn auth_line() -> String {
    format!("AUTH PLAIN {}", hune_core::kafka::frame::base64_encode(format!("\0hune\0{SMTP_PASSWORD}").as_bytes()))
}

#[tokio::test]
async fn al_c05_email_with_implicit_tls_and_with_starttls_sends_the_commands_of_rule_3() {
    let (_, m) = message(false);
    let text = text_of(ChannelType::Email, &m);
    let to = vec!["ops@example.org".to_owned(), "oncall@example.org".to_owned()];
    let data = email_message(&text, "hune@example.org", &to, at(), KEY);
    for (mode, tls) in [(SmtpMode::Implicit, SmtpTls::Implicit), (SmtpMode::Starttls, SmtpTls::Starttls)] {
        let fake = FakeSmtp::start(mode).await;
        let a = send(email("127.0.0.1", fake.addr.port(), tls), Some(CA), &text).await;
        assert_eq!((class(&a), a.status), (None, Some(250)), "{mode:?}");
        let mut want = match mode {
            SmtpMode::Implicit => vec!["<tls>".to_owned(), "EHLO example.org".to_owned()],
            _ => ["EHLO example.org", "STARTTLS", "<tls>", "EHLO example.org"].map(str::to_owned).to_vec(),
        };
        want.extend([
            auth_line(),
            "MAIL FROM:<hune@example.org>".to_owned(),
            "RCPT TO:<ops@example.org>".to_owned(),
            "RCPT TO:<oncall@example.org>".to_owned(),
            "DATA".to_owned(),
            format!("<data>{data}"),
            "QUIT".to_owned(),
        ]);
        assert_eq!(fake.log(), want, "{mode:?}");
        // The headers in the order of rule 5.
        let names: Vec<&str> = data
            .split("\r\n\r\n")
            .next()
            .unwrap()
            .split("\r\n")
            .filter_map(|l| l.split(':').next())
            .filter(|n| !n.starts_with(' '))
            .collect();
        assert_eq!(
            names,
            [
                "From",
                "To",
                "Subject",
                "Date",
                "Message-ID",
                "MIME-Version",
                "Content-Type",
                "Content-Transfer-Encoding",
                "Auto-Submitted"
            ]
        );
    }
}

#[tokio::test]
async fn al_c05_a_refused_address_stops_before_data_and_4xx_is_tried_again_and_5xx_is_final() {
    let fake = FakeSmtp::start(SmtpMode::Implicit).await;
    fake.reply("RCPT TO:<oncall", "550 5.1.1 No such user");
    let a = send(email("127.0.0.1", fake.addr.port(), SmtpTls::Implicit), Some(CA), "x").await;
    assert_eq!((class(&a), a.status, a.remote_code.as_deref()), (Some((Class::Smtp, false)), Some(550), Some("5.1.1")));
    let log = fake.log();
    assert!(!log.iter().any(|l| l == "DATA" || l.starts_with("<data>")), "{log:?}");
    assert_eq!(log.last().map(String::as_str), Some("QUIT"));
    let fake = FakeSmtp::start(SmtpMode::Implicit).await;
    fake.reply("MAIL FROM:", "451 4.3.0 Try again later");
    let a = send(email("127.0.0.1", fake.addr.port(), SmtpTls::Implicit), Some(CA), "x").await;
    assert_eq!((class(&a), a.status, a.remote_code.as_deref()), (Some((Class::Smtp, true)), Some(451), Some("4.3.0")));
    let fake = FakeSmtp::start(SmtpMode::Starttls).await;
    fake.reply("DATA.", "554 5.7.1 Rejected for policy");
    let a = send(email("127.0.0.1", fake.addr.port(), SmtpTls::Starttls), Some(CA), "x").await;
    assert_eq!((class(&a), a.status, a.remote_code.as_deref()), (Some((Class::Smtp, false)), Some(554), Some("5.7.1")));
    // A reply with no enhanced code of the closed form keeps no remote code.
    let fake = FakeSmtp::start(SmtpMode::Implicit).await;
    fake.reply("AUTH PLAIN", "535 Authentication failed");
    let a = send(email("127.0.0.1", fake.addr.port(), SmtpTls::Implicit), Some(CA), "x").await;
    assert_eq!((class(&a), a.status, a.remote_code), (Some((Class::Smtp, false)), Some(535), None));
}

#[tokio::test]
async fn al_c05_a_server_with_no_starttls_gives_tls_and_gets_no_other_command() {
    let fake = FakeSmtp::start(SmtpMode::NoStarttls).await;
    let a = send(email("127.0.0.1", fake.addr.port(), SmtpTls::Starttls), Some(CA), "x").await;
    assert_eq!(class(&a), Some((Class::Tls, true)));
    assert_eq!(fake.log(), vec!["EHLO example.org".to_owned()]);
}

#[tokio::test]
async fn al_c06_another_ca_or_another_name_gives_the_class_tls_for_each_type() {
    let http = FakeHttp::start(true, Reply::status(201, r#"{"targets":1}"#)).await;
    let smtp = FakeSmtp::start(SmtpMode::Implicit).await;
    let port = http.addr.port();
    let kinds = |host: &str| {
        vec![
            portal(&format!("https://{host}:{port}"), false),
            webhook(&format!("https://{host}:{port}/h"), false),
            telegram(&format!("https://{host}:{port}")),
            discord(&format!("https://{host}:{port}/api/webhooks/1/t")),
            email(host, smtp.addr.port(), SmtpTls::Implicit),
        ]
    };
    // Another CA.
    for kind in kinds("127.0.0.1") {
        assert_eq!(class(&send(kind, Some(OTHER_CA), "x").await), Some((Class::Tls, true)));
    }
    // Another name: the certificate holds `clickhouse-test` and `127.0.0.1`, not `localhost`.
    for kind in kinds("localhost") {
        assert_eq!(class(&send(kind, Some(CA), "x").await), Some((Class::Tls, true)));
    }
    assert!(http.requests().is_empty());
    assert!(smtp.log().iter().all(|l| l == "<tls>"), "{:?}", smtp.log());
}

#[tokio::test]
async fn al_c08_a_status_3xx_is_final_and_hune_follows_no_redirect() {
    let fake = FakeHttp::start(true, Reply::status(204, "")).await;
    let location = fake.url(true, "/other");
    fake.push(Reply::Status { status: 302, body: Vec::new(), headers: vec![("Location".to_owned(), location)] });
    let a = send(webhook(&fake.url(true, "/h"), false), Some(CA), "{}").await;
    assert_eq!((class(&a), a.status), (Some((Class::Status, false)), Some(302)));
    assert_eq!(fake.requests().len(), 1);
    // 5xx and 429 are tried again, another 4xx is final.
    for (s, retry) in [(500, true), (503, true), (429, true), (408, true), (404, false)] {
        fake.push(Reply::status(s, ""));
        let a = send(webhook(&fake.url(true, "/h"), false), Some(CA), "{}").await;
        assert_eq!(class(&a), Some((Class::Status, retry)), "{s}");
    }
}

#[tokio::test]
async fn a_status_outside_100_to_599_is_not_http_and_gives_protocol_with_no_status() {
    // RFC 9110 section 15: a status is a number of 100 to 599. A status line of 600 to 999 is not an HTTP answer
    // (28.9 rule 1, class `protocol`), and `last_status` keeps only 100 to 599 (26.3).
    let fake = FakeHttp::start(true, Reply::status(204, "")).await;
    let url = fake.url(true, "");
    for s in [600, 999] {
        let kinds = [
            portal(&url, false),
            webhook(&fake.url(true, "/h"), false),
            telegram(&url),
            discord(&fake.url(true, "/d")),
        ];
        for kind in kinds {
            fake.push(Reply::status(s, r#"{"ok":true,"targets":1}"#));
            let a = send(kind, Some(CA), "{}").await;
            assert_eq!(
                (class(&a), a.status, a.remote_code.as_deref()),
                (Some((Class::Protocol, true)), None, None),
                "{s}"
            );
        }
    }
}

#[tokio::test]
async fn al_c09_the_bounds_of_an_answer_give_protocol_or_timeout() {
    let fake = FakeHttp::start(true, Reply::status(204, "")).await;
    let url = fake.url(true, "");
    // A body of CHANNEL_RESPONSE_MAX + 1 bytes, and a body of CHANNEL_RESPONSE_MAX bytes.
    let max = crate::alerting::channels::CHANNEL_RESPONSE_MAX;
    fake.push(Reply::Status { status: 200, body: vec![b' '; max + 1], headers: Vec::new() });
    assert_eq!(class(&send(telegram(&url), Some(CA), "x").await), Some((Class::Protocol, true)));
    let mut fits = br#"{"ok":true}"#.to_vec();
    fits.resize(max, b' ');
    fake.push(Reply::Status { status: 200, body: fits, headers: Vec::new() });
    assert_eq!(class(&send(telegram(&url), Some(CA), "x").await), None);
    // An answer that is not HTTP.
    fake.push(Reply::Raw(b"SSH-2.0-OpenSSH_9.6\r\n".to_vec()));
    assert_eq!(class(&send(telegram(&url), Some(CA), "x").await), Some((Class::Protocol, true)));
    // A JSON body of depth 1,000.
    fake.push(Reply::status(200, &format!("{}{}", "[".repeat(1000), "]".repeat(1000))));
    assert_eq!(class(&send(telegram(&url), Some(CA), "x").await), Some((Class::Protocol, true)));
    // A body that stops for longer than `timeout` (2 s), and an answer that comes after it.
    fake.push(Reply::SlowBody { status: 200 });
    let started = std::time::Instant::now();
    assert_eq!(class(&send(telegram(&url), Some(CA), "x").await), Some((Class::Timeout, true)));
    assert!(started.elapsed() < Duration::from_secs(10));
    fake.push(Reply::Delay(Duration::from_secs(5), Box::new(Reply::status(200, r#"{"ok":true}"#))));
    assert_eq!(class(&send(telegram(&url), Some(CA), "x").await), Some((Class::Timeout, true)));
}

#[tokio::test]
async fn al_c17_plain_http_portal_and_webhook_need_no_ca_and_never_give_tls() {
    let fake = FakeHttp::start(false, Reply::status(201, r#"{"targets":1}"#)).await;
    let portal_kind = portal(&fake.url(false, ""), true);
    let webhook_kind = webhook(&fake.url(false, "/v1/alerts"), true);
    // No channel uses TLS, so the keys have no CA file (C40).
    let keys = keys_with(vec![channel("p", portal_kind.clone()), channel("w", webhook_kind.clone())], None);
    let channels = Channels::new(&keys).unwrap();
    let a = channels.get("p").unwrap().send(&Outgoing { text: "t", key: KEY, at: at(), destination: None }).await;
    assert_eq!((class(&a), a.targets), (None, Some(1)));
    let a = channels.get("w").unwrap().send(&Outgoing { text: "{}", key: KEY, at: at(), destination: None }).await;
    assert_eq!(class(&a), None);
    let rs = fake.requests();
    assert_eq!(rs[0].header("authorization"), Some(format!("Bearer {PORTAL_KEY}").as_str()));
    assert_eq!(rs[0].header("idempotency-key"), Some(KEY));
    assert_eq!(rs[1].header("x-hune-key"), Some(HEADER_VALUE));
    assert_eq!(rs[1].path, "/v1/alerts");
    // A retry works as with TLS: a 502 is tried again.
    fake.push(Reply::status(502, ""));
    let a = channels.get("w").unwrap().send(&Outgoing { text: "{}", key: KEY, at: at(), destination: None }).await;
    assert_eq!(class(&a), Some((Class::Status, true)));
    // A closed port gives `connect`, and a name that does not resolve gives `dns`: never `tls`.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let a = send(webhook(&format!("http://127.0.0.1:{closed}/h"), true), None, "{}").await;
    assert_eq!(class(&a), Some((Class::Connect, true)));
    let a = send(portal("http://no-such-host.invalid", true), None, "t").await;
    assert_eq!(class(&a), Some((Class::Dns, true)));
    // A channel with TLS and no CA file does not start: C40 never lets it happen.
    assert!(Channels::new(&keys_with(vec![channel("w", webhook("https://x.example.org/h", false))], None)).is_err());
}

/// AL-C14 through the route `POST /api/channels/{name}/test` (30.17) of a pod that `serve` started: the start gives
/// the route the clients of the channels (28.10 rule 1), and no test double takes their place.
#[tokio::test]
async fn al_c14_the_test_send_has_the_fixed_text_one_attempt_and_a_key_of_its_own() {
    let tg = FakeHttp::start(true, Reply::status(200, r#"{"ok":true}"#)).await;
    let wh = FakeHttp::start(false, Reply::status(502, "")).await;
    let mut keys = keys_with(
        vec![
            channel("ops-telegram", telegram(&tg.url(true, ""))),
            channel("billing-webhook", webhook(&wh.url(false, "/h"), true)),
        ],
        Some(CA),
    );
    keys.state = crate::config::StateConfig::AlertingPostgres(closed_state_database());
    // A read-only deployment with the alert files of a volume (29.11), as in `alert_api`.
    let h = Harness::start_with(test_timing(), fill, move |c| {
        read_only(c);
        c.alerting = AlertingConfig::Enabled(keys);
    })
    .await;
    let state = h.state();
    let test = |name: &str| {
        let path = format!("/api/channels/{name}/test");
        async move { call(h.addr, "POST", &path, &[("Content-Type", "application/json")], b"{}").await }
    };
    let sent = test("ops-telegram").await;
    assert_eq!(sent.status, 200, "{}", sent.text());
    let answer = sent.json();
    assert_eq!((answer["sent"].as_bool(), answer["type"].as_str()), (Some(true), Some("telegram")));
    let at = answer["at"].as_str().unwrap();
    assert_eq!(
        tg.requests()[0].json()["text"],
        format!(
            "[info] TEST Hune test message (ops-telegram)\nat: {at}\nlink: https://hune.example.org/alerts#channel=ops-telegram"
        )
    );
    // A second test of the channel within TEST_MIN_SPACING is refused, with the seconds that remain.
    let again = test("ops-telegram").await;
    assert_eq!((again.status, again.code()), (503, "server_busy".to_owned()));
    assert!(matches!(again.header("retry-after"), Some("9" | "10")), "{:?}", again.header("retry-after"));
    assert_eq!(tg.requests().len(), 1);
    // A failure: one attempt, the class and the status, and the key `hune-test-` with a UUID version 7.
    let failed = test("billing-webhook").await;
    assert_eq!((failed.status, failed.code()), (502, "channel_failed".to_owned()), "{}", failed.text());
    let e = &failed.json()["error"];
    assert_eq!(
        (e["reason"].as_str(), e["status"].as_u64(), e["remote_code"].is_null()),
        (Some("status"), Some(502), true)
    );
    let rs = wh.requests();
    assert_eq!(rs.len(), 1, "one attempt only");
    let key = rs[0].header("idempotency-key").unwrap();
    let uuid = key.strip_prefix("hune-test-").expect("the key of a test");
    assert!(uuid.len() == 36 && uuid.as_bytes()[14] == b'7', "{key}");
    let body = rs[0].json();
    assert_eq!(
        (body["word"].as_str(), body["kind"].as_str(), body["alert"].is_null()),
        (Some("TEST"), Some("test"), true)
    );
    assert_eq!(test("nope").await.status, 404);
    // The events and the metric of 28.10 rule 9 with the fields of 26.19, and no secret and no URL.
    let lines = h.logger.memory_lines();
    let tested: Vec<Value> =
        lines.iter().map(|l| serde_json::from_str::<Value>(l).unwrap()).filter(|e| e["kind"] == "test").collect();
    assert_eq!(tested.len(), 2);
    assert_eq!((tested[0]["event"].as_str(), tested[0]["status"].as_u64()), (Some("notification.sent"), Some(200)));
    assert_eq!(
        (tested[1]["event"].as_str(), tested[1]["class"].as_str(), tested[1]["final"].as_bool()),
        (Some("notification.failed"), Some("status"), Some(true))
    );
    for e in &tested {
        assert_eq!((e["incident"].is_null(), e["message"].is_null(), e["step"].is_null()), (true, true, true));
        assert_eq!(e["attempt"], 1);
    }
    let (tg_addr, wh_addr) = (tg.addr.to_string(), wh.addr.to_string());
    for l in &lines {
        for secret in [BOT_TOKEN, HEADER_VALUE, tg_addr.as_str(), wh_addr.as_str(), "Hune test message"] {
            assert!(!l.contains(secret), "{secret} in {l}");
        }
    }
    let m = &state.metrics.alert.channel_tests;
    assert_eq!((m.get(&["ops-telegram", "ok"]), m.get(&["billing-webhook", "failed"])), (1, 1));
}
