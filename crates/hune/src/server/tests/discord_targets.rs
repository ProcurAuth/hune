// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Discord channel of the bot form that a person chooses in the page (28.7 rules 10 to 15, 30.17): the client of
//! the discovery against a fake Discord (AL-C18 to AL-C20), the two routes of the targets and the destination of the
//! list of channels (AL-A28, AL-A29, AL-X21), and, with PostgreSQL, the choice in the state database and its use by
//! the dispatcher.
//!
//! No test connects to a real Discord: the fake HTTP server of `fake_channels` plays the API, and the routes use a
//! sender double. The tests with PostgreSQL are ignored without a server: start them with `tests/ci/pgwire.sh`.

use super::alert_api::{alerting_keys, fill, grants, read_only};
use super::alerting_channels::keys_with;
use super::alerting_pg::{
    alert_json, cell, create_alert, eventually, fake_cpu, keys as pg_keys, named, number, store_config, wait_leader,
};
use super::authzen_pdp::*;
use super::fake_channels::{CA, FakeHttp, Reply};
use super::harness::*;
use super::pg_env::PgEnv;
use crate::alerting::channels::discord::{Failure, Guild, Limits, TextChannel};
use crate::alerting::channels::{Channels, Class, Outgoing};
use crate::config::{
    AlertingConfig, AlertingEnabled, ChannelConfig, ChannelKind, Config, DiscordTarget, Secret, StorageConfig,
};
use crate::server::alerts::channels::{DiscoverFuture, TestFuture, TestSender};
use hune_core::time::UtcMillis;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

const TOKEN: &str = "test-token-bot-0001";
const FIXED_ID: &str = "123456789012345678";
const KEY: &str = "hune-0192a1b2-0000-7000-8000-00000000000a";
const API: &str = "/api/v10";

fn at() -> UtcMillis {
    UtcMillis::parse_rfc3339("2026-12-01T12:03:30.000Z").unwrap()
}

fn bot_channel(name: &str, base_url: &str, channel_id: Option<&str>, timeout: Duration) -> ChannelConfig {
    ChannelConfig {
        name: name.to_owned(),
        label: format!("Discord {name}"),
        timeout,
        kind: ChannelKind::Discord {
            target: DiscordTarget::Bot {
                base_url: base_url.to_owned(),
                bot_token: Secret::new(TOKEN.to_owned()),
                channel_id: channel_id.map(str::to_owned),
            },
        },
    }
}

// ------------------------------------------------------------------ the client of the discovery (AL-C18 to AL-C20)

/// One guild of the fake Discord: the three answers that the discovery reads.
struct FakeGuild {
    id: &'static str,
    channels: Value,
    roles: Value,
    member: Value,
}

/// The answers of the fake Discord: the bot `200`, the list of the guilds, and the three answers of each guild.
fn serve(fake: &FakeHttp, listed: &Value, guilds: &[FakeGuild]) {
    let ok = |v: &Value| Reply::status(200, &v.to_string());
    fake.route(&format!("{API}/users/@me"), ok(&json!({"id": "200", "username": "hune-bot"})));
    fake.route(&format!("{API}/users/@me/guilds?limit=200"), ok(listed));
    for g in guilds {
        fake.route(&format!("{API}/guilds/{}/channels", g.id), ok(&g.channels));
        fake.route(&format!("{API}/guilds/{}/roles", g.id), ok(&g.roles));
        fake.route(&format!("{API}/guilds/{}/members/200", g.id), ok(&g.member));
    }
}

fn overwrite(id: &str, kind: u8, allow: u64, deny: u64) -> Value {
    json!({"id": id, "type": kind, "allow": allow.to_string(), "deny": deny.to_string()})
}

fn text_channel(id: &str, kind: u8, name: &str, overwrites: Vec<Value>) -> Value {
    json!({"id": id, "type": kind, "name": name, "permission_overwrites": overwrites})
}

/// The guild of the worked example of 28.7 rule 13: `@everyone` has 3,072, the bot has the role 300 with 0.
fn acme() -> FakeGuild {
    FakeGuild {
        id: "100",
        channels: json!([
            text_channel("311", 0, "alerts", vec![]),
            text_channel("312", 0, "private", vec![overwrite("100", 0, 0, 1_024), overwrite("300", 0, 1_024, 0)]),
            text_channel("313", 5, "announce", vec![overwrite("100", 0, 0, 2_048), overwrite("200", 1, 2_048, 0)]),
            text_channel("314", 0, "readonly", vec![overwrite("100", 0, 0, 2_048)]),
            text_channel("315", 2, "voice", vec![]),
        ]),
        roles: json!([{"id": "100", "permissions": "3072"}, {"id": "300", "permissions": "0"}]),
        member: json!({"roles": ["300"]}),
    }
}

fn bot_client(fake: &FakeHttp, timeout: Duration) -> Channels {
    let channel = bot_channel("bot", &fake.url(true, API), None, timeout);
    Channels::new(&keys_with(vec![channel], Some(CA))).unwrap()
}

async fn discover(fake: &FakeHttp, limits: &Limits) -> Result<Vec<Guild>, Failure> {
    bot_client(fake, Duration::from_secs(2)).get("bot").unwrap().discover(limits).await.expect("a bot channel")
}

fn names(guilds: &[Guild]) -> Vec<(String, Vec<(String, String)>)> {
    guilds
        .iter()
        .map(|g| (g.name.clone(), g.channels.iter().map(|c| (c.id.clone(), c.name.clone())).collect()))
        .collect()
}

fn pair(id: &str, name: &str) -> (String, String) {
    (id.to_owned(), name.to_owned())
}

fn failed(class: Class, status: Option<u16>, remote_code: Option<&str>) -> Failure {
    Failure::Failed { class, status, remote_code: remote_code.map(str::to_owned) }
}

/// AL-C19: the worked example of 28.7 rule 13 through the requests of rule 14. The answer holds `alerts`, `announce`
/// and `private` in byte order of the name. Each request has the header of the bot, and no path holds the token.
#[tokio::test]
async fn al_c19_the_worked_example_of_the_permission_algorithm() {
    let fake = FakeHttp::start(true, Reply::status(404, "{}")).await;
    serve(&fake, &json!([{"id": "100", "name": "Acme Ops", "owner": false}]), &[acme()]);
    let guilds = discover(&fake, &Limits::RELEASE).await.unwrap();
    assert_eq!(
        names(&guilds),
        [("Acme Ops".to_owned(), vec![pair("311", "alerts"), pair("313", "announce"), pair("312", "private")])]
    );
    assert_eq!(guilds[0].id, "100");
    let requests = fake.requests();
    let paths: Vec<&str> = requests.iter().map(|r| r.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "/api/v10/users/@me",
            "/api/v10/users/@me/guilds?limit=200",
            "/api/v10/guilds/100/channels",
            "/api/v10/guilds/100/roles",
            "/api/v10/guilds/100/members/200",
        ]
    );
    for r in &requests {
        assert_eq!(r.method, "GET");
        assert_eq!(r.header("authorization"), Some(format!("Bot {TOKEN}").as_str()));
        assert_eq!(r.header("user-agent"), Some(format!("hune/{}", env!("CARGO_PKG_VERSION")).as_str()));
        assert!(!r.path.contains(TOKEN));
    }
}

/// AL-C19: the owner, `ADMINISTRATOR`, a guild that appears two times, a guild with no usable channel, and the names of
/// 28.7 rule 15: no control character, at most 100 characters, the id for an empty name, the byte order.
#[tokio::test]
async fn al_c19_the_owner_the_administrator_the_duplicates_and_the_names() {
    let fake = FakeHttp::start(true, Reply::status(404, "{}")).await;
    let long = "x".repeat(150);
    let beta = FakeGuild {
        id: "500",
        channels: json!([
            text_channel("511", 0, "ge\u{7}ne\u{0}ral", vec![overwrite("500", 0, 0, 3_072)]),
            text_channel("520", 0, "", vec![overwrite("500", 0, 0, 3_072)]),
            text_channel("530", 0, &long, vec![overwrite("500", 0, 0, 3_072)]),
            text_channel("540", 15, "forum", vec![]),
            text_channel("550", 4, "category", vec![]),
        ]),
        roles: json!([{"id": "500", "permissions": "0"}, {"id": "600", "permissions": "8"}]),
        member: json!({"roles": ["600"]}),
    };
    let zeta = FakeGuild {
        id: "400",
        channels: json!([text_channel("411", 0, "owner-sees", vec![overwrite("400", 0, 0, 3_072)])]),
        roles: json!([{"id": "400", "permissions": "0"}]),
        member: json!({"roles": []}),
    };
    let void = FakeGuild {
        id: "700",
        channels: json!([text_channel("711", 2, "voice", vec![])]),
        roles: json!([{"id": "700", "permissions": "3072"}]),
        member: json!({"roles": []}),
    };
    let listed = json!([
        {"id": "100", "name": "Acme Ops", "owner": false},
        {"id": "500", "name": "Beta", "owner": false},
        {"id": "400", "name": "Zeta", "owner": true},
        {"id": "700", "name": "Void", "owner": false},
        {"id": "100", "name": "Acme Ops", "owner": false},
    ]);
    serve(&fake, &listed, &[acme(), beta, zeta, void]);
    let guilds = discover(&fake, &Limits::RELEASE).await.unwrap();
    assert_eq!(
        names(&guilds),
        [
            ("Acme Ops".to_owned(), vec![pair("311", "alerts"), pair("313", "announce"), pair("312", "private")]),
            ("Beta".to_owned(), vec![pair("520", "520"), pair("511", "general"), pair("530", &"x".repeat(100))]),
            ("Zeta".to_owned(), vec![pair("411", "owner-sees")]),
        ]
    );
    // The guild 100 counts one time: 2 requests for the bot and the list, and 3 for each of the 4 guilds.
    assert_eq!(fake.requests().len(), 2 + 3 * 4);
}

/// The list of the guilds comes page by page with the parameter `after` (28.7 rule 14).
#[tokio::test]
async fn al_c19_the_list_of_the_guilds_has_pages() {
    let fake = FakeHttp::start(true, Reply::status(404, "{}")).await;
    let ok = |v: Value| Reply::status(200, &v.to_string());
    fake.route(&format!("{API}/users/@me"), ok(json!({"id": "200"})));
    fake.route(
        &format!("{API}/users/@me/guilds?limit=2"),
        ok(json!([{"id": "100", "name": "Acme Ops"}, {"id": "500", "name": "Beta"}])),
    );
    fake.route(&format!("{API}/users/@me/guilds?limit=2&after=500"), ok(json!([{"id": "400", "name": "Zeta"}])));
    let guild = |id: &'static str| FakeGuild {
        id,
        channels: json!([text_channel("9", 0, "main", vec![])]),
        roles: json!([{"id": id, "permissions": "3072"}]),
        member: json!({"roles": []}),
    };
    for g in [guild("100"), guild("500"), guild("400")] {
        fake.route(&format!("{API}/guilds/{}/channels", g.id), ok(g.channels));
        fake.route(&format!("{API}/guilds/{}/roles", g.id), ok(g.roles));
        fake.route(&format!("{API}/guilds/{}/members/200", g.id), ok(g.member));
    }
    let limits = Limits { page: 2, ..Limits::RELEASE };
    let guilds = discover(&fake, &limits).await.unwrap();
    let found: Vec<&str> = guilds.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(found, ["Acme Ops", "Beta", "Zeta"]);
}

fn simple_guild_list() -> Value {
    json!([{"id": "100", "name": "Acme Ops", "owner": false}])
}

/// AL-C20: a refusal, a redirect, a `429`, a body that is not JSON and a wrong form each give one failure of 28.7 rule
/// 14, with the status and the remote code of Discord.
#[tokio::test]
async fn al_c20_the_failures_of_the_discovery() {
    let fake = FakeHttp::start(true, Reply::status(404, "{}")).await;
    let guilds_route = format!("{API}/users/@me/guilds?limit=200");
    let reply = |status: u16, body: &str, headers: Vec<(&str, &str)>| Reply::Status {
        status,
        body: body.as_bytes().to_vec(),
        headers: headers.into_iter().map(|(n, v)| (n.to_owned(), v.to_owned())).collect(),
    };
    let cases: Vec<(Reply, Failure)> = vec![
        (reply(401, r#"{"message":"401: Unauthorized","code":0}"#, vec![]), failed(Class::Status, Some(401), None)),
        (
            reply(403, r#"{"message":"Missing Access","code":50001}"#, vec![]),
            failed(Class::Status, Some(403), Some("50001")),
        ),
        (reply(500, "oops", vec![]), failed(Class::Status, Some(500), None)),
        (reply(302, "", vec![("Location", "https://example.org/")]), failed(Class::Status, Some(302), None)),
        (reply(429, "{}", vec![("Retry-After", "2.3")]), Failure::RateLimited(Some(3))),
        (reply(429, "{}", vec![("Retry-After", "9999")]), Failure::RateLimited(Some(60))),
        (reply(429, "{}", vec![("Retry-After", "soon")]), Failure::RateLimited(None)),
        (reply(429, "{}", vec![]), Failure::RateLimited(None)),
        (reply(200, "<html>", vec![]), failed(Class::Protocol, None, None)),
        (reply(200, r#"{"id":"1"}"#, vec![]), failed(Class::Protocol, None, None)),
        (reply(200, r#"[{"id":"abc","name":"x"}]"#, vec![]), failed(Class::Protocol, None, None)),
        (reply(200, r#"[{"id":"123456789012345678901","name":"x"}]"#, vec![]), failed(Class::Protocol, None, None)),
        (reply(200, r#"[{"id":"100"}]"#, vec![]), failed(Class::Protocol, None, None)),
    ];
    for (answer, expected) in cases {
        serve(&fake, &simple_guild_list(), &[acme()]);
        fake.route(&guilds_route, answer.clone());
        assert_eq!(discover(&fake, &Limits::RELEASE).await.unwrap_err(), expected, "{answer:?}");
    }
    // A wrong form in the answers of a guild: a channel list that is not an array, a mask that is not a text, a
    // type of overwrite that is not 0 or 1, and a role that is not an id.
    let wrong: Vec<(&str, Value)> = vec![
        ("channels", json!({"id": "1"})),
        (
            "channels",
            json!([{"id": "1", "type": 0, "name": "a", "permission_overwrites": [overwrite("100", 2, 0, 0)]}]),
        ),
        ("roles", json!([{"id": "100", "permissions": 3072}])),
        ("roles", json!([{"id": "x", "permissions": "1"}])),
        ("members/200", json!({"roles": [7]})),
    ];
    for (route, body) in wrong {
        serve(&fake, &simple_guild_list(), &[acme()]);
        fake.route(&format!("{API}/guilds/100/{route}"), Reply::status(200, &body.to_string()));
        assert_eq!(
            discover(&fake, &Limits::RELEASE).await.unwrap_err(),
            failed(Class::Protocol, None, None),
            "{route}"
        );
    }
}

/// AL-C20: the bounds. More guilds, more kept channels or a larger answer than the bound give `too_large`, and Hune
/// never cuts a list. A slow answer is `timeout`, for one request and for the whole read.
#[tokio::test]
async fn al_c20_the_bounds_of_the_discovery() {
    let fake = FakeHttp::start(true, Reply::status(404, "{}")).await;
    let two = json!([{"id": "100", "name": "Acme Ops"}, {"id": "500", "name": "Beta"}]);
    let beta = FakeGuild {
        id: "500",
        channels: json!([text_channel("511", 0, "b", vec![])]),
        roles: json!([{"id": "500", "permissions": "3072"}]),
        member: json!({"roles": []}),
    };
    serve(&fake, &two, &[acme(), beta]);
    // The guilds: 2 is the bound, so 2 pass and 3 fail.
    let at_bound = Limits { guilds: 2, ..Limits::RELEASE };
    assert!(discover(&fake, &at_bound).await.is_ok());
    let past = Limits { guilds: 1, ..Limits::RELEASE };
    assert_eq!(discover(&fake, &past).await.unwrap_err(), Failure::TooLarge);
    // The channels kept: the guild 100 has 3 and the guild 500 has 1.
    assert!(discover(&fake, &Limits { channels: 4, ..Limits::RELEASE }).await.is_ok());
    assert_eq!(discover(&fake, &Limits { channels: 3, ..Limits::RELEASE }).await.unwrap_err(), Failure::TooLarge);
    // The bytes of one answer.
    assert_eq!(discover(&fake, &Limits { response: 64, ..Limits::RELEASE }).await.unwrap_err(), Failure::TooLarge);
    // One request that lasts more than the `timeout` of the channel.
    serve(&fake, &simple_guild_list(), &[acme()]);
    fake.route(
        &format!("{API}/guilds/100/roles"),
        Reply::Delay(Duration::from_secs(2), Box::new(Reply::status(200, "[]"))),
    );
    let quick = bot_client(&fake, Duration::from_millis(300));
    let failure = quick.get("bot").unwrap().discover(&Limits::RELEASE).await.unwrap().unwrap_err();
    assert_eq!(failure, failed(Class::Timeout, None, None));
    // The budget of the whole read, with a `timeout` per request that is longer.
    let slow = bot_client(&fake, Duration::from_secs(5));
    let budget = Limits { budget: Duration::from_millis(300), ..Limits::RELEASE };
    let failure = slow.get("bot").unwrap().discover(&budget).await.unwrap().unwrap_err();
    assert_eq!(failure, failed(Class::Timeout, None, None));
    // A channel with no bot has no discovery.
    let hook = ChannelConfig {
        name: "hook".to_owned(),
        label: "hook".to_owned(),
        timeout: Duration::from_secs(2),
        kind: ChannelKind::Discord {
            target: DiscordTarget::Webhook { url: Secret::new(fake.url(true, "/api/webhooks/1/test-token")) },
        },
    };
    let channels = Channels::new(&keys_with(vec![hook], Some(CA))).unwrap();
    assert!(channels.get("hook").unwrap().discover(&Limits::RELEASE).await.is_none());
}

/// AL-C18: the destination of a send (28.7 rules 10 and 11). The file wins over the state. With no `channel_id`, the id
/// of the state goes into the path. With neither, or with an id that is not 1 to 20 digits, no request goes out and the
/// attempt fails with `no_destination`, which is final.
#[tokio::test]
async fn al_c18_the_destination_of_a_send() {
    let fake = FakeHttp::start(true, Reply::status(200, r#"{"id":"1"}"#)).await;
    let send = |channel_id: Option<&'static str>, destination: Option<&'static str>| {
        let channel = bot_channel("bot", &fake.url(true, API), channel_id, Duration::from_secs(2));
        let channels = Channels::new(&keys_with(vec![channel], Some(CA))).unwrap();
        async move { channels.get("bot").unwrap().send(&Outgoing { text: "t", key: KEY, at: at(), destination }).await }
    };
    // A state choice with no `channel_id`.
    let a = send(None, Some("311")).await;
    assert!(a.failure.is_none(), "{a:?}");
    assert_eq!(fake.requests()[0].path, "/api/v10/channels/311/messages");
    // The file wins over the state.
    let a = send(Some(FIXED_ID), Some("311")).await;
    assert!(a.failure.is_none(), "{a:?}");
    assert_eq!(fake.requests()[1].path, format!("/api/v10/channels/{FIXED_ID}/messages"));
    // No destination, and a destination that is not an id: no request, a final failure.
    for destination in [None, Some(""), Some("../x"), Some("12a"), Some("123456789012345678901")] {
        let a = send(None, destination).await;
        let failure = a.failure.expect("a failure");
        assert_eq!((failure.class, failure.retry), (Class::NoDestination, false), "{destination:?}");
        assert_eq!((a.status, a.remote_code), (None, None));
    }
    assert_eq!(fake.requests().len(), 2, "no request for a send with no destination");
}

// ------------------------------------------------------------------ the routes (AL-A28, AL-A29, AL-X21)

/// The guilds of the sender double: the example of 28.7.
fn acme_guilds() -> Vec<Guild> {
    let c = |id: &str, name: &str| TextChannel { id: id.to_owned(), name: name.to_owned() };
    vec![Guild {
        id: "100".to_owned(),
        name: "Acme Ops".to_owned(),
        channels: vec![c("311", "alerts"), c("313", "announce"), c("312", "private")],
    }]
}

/// A sender whose discovery gives, for each channel, a list or a failure, and that records what it was asked.
#[derive(Default)]
struct Discovering {
    discoveries: Mutex<Vec<String>>,
    sends: Mutex<Vec<(String, Option<String>)>>,
}

impl Discovering {
    fn discovered(&self) -> Vec<String> {
        self.discoveries.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn sent(&self) -> Vec<(String, Option<String>)> {
        self.sends.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl TestSender for Discovering {
    fn send<'a>(&'a self, channel: &'a ChannelConfig, _at: UtcMillis, destination: Option<&'a str>) -> TestFuture<'a> {
        self.sends
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((channel.name.clone(), destination.map(str::to_owned)));
        Box::pin(async {
            crate::alerting::channels::Attempt { failure: None, status: Some(200), remote_code: None, targets: None }
        })
    }

    fn discover<'a>(&'a self, channel: &'a str) -> DiscoverFuture<'a> {
        self.discoveries.lock().unwrap_or_else(PoisonError::into_inner).push(channel.to_owned());
        let answer = match channel {
            "bot-b" => Err(failed(Class::Status, Some(401), None)),
            "bot-c" => Err(Failure::TooLarge),
            "bot-d" => Err(Failure::RateLimited(Some(7))),
            "bot-e" => Err(failed(Class::Timeout, None, None)),
            _ => Ok(acme_guilds()),
        };
        Box::pin(async move { Some(answer) })
    }
}

/// The channels of these tests: five bots with no `channel_id`, one bot that the file fixes, and one webhook.
fn add_channels(keys: &mut AlertingEnabled) {
    for name in ["bot-a", "bot-b", "bot-c", "bot-d", "bot-e"] {
        keys.channels.push(bot_channel(name, "https://127.0.0.1:9/api/v10", None, Duration::from_secs(5)));
    }
    keys.channels.push(bot_channel("fixed", "https://127.0.0.1:9/api/v10", Some(FIXED_ID), Duration::from_secs(5)));
    keys.channels.push(ChannelConfig {
        name: "hook".to_owned(),
        label: "Discord hook".to_owned(),
        timeout: Duration::from_secs(5),
        kind: ChannelKind::Discord {
            target: DiscordTarget::Webhook {
                url: Secret::new("https://127.0.0.1:9/api/webhooks/1/test-token-hook".to_owned()),
            },
        },
    });
}

fn with_bots(c: &mut Config) {
    read_only(c);
    if let AlertingConfig::Enabled(keys) = &mut c.alerting {
        add_channels(keys);
    }
}

async fn open_harness() -> (Harness, Arc<Discovering>) {
    let h = Harness::start_with(test_timing(), fill, with_bots).await;
    let sender = Arc::new(Discovering::default());
    h.state().set_test_sender(sender.clone());
    (h, sender)
}

async fn put(h: &Harness, path: &str, token: Option<&str>, body: &Value) -> Resp {
    let text = body.to_string();
    let mut headers: Vec<(&str, &str)> =
        vec![("Content-Type", "application/json"), ("Idempotency-Key", "0f1e2d3c-4b5a-4968-8776-655443322110")];
    if let Some(t) = token {
        headers.push((HEADER, t));
    }
    call(h.addr, "PUT", path, &headers, text.as_bytes()).await
}

async fn post(h: &Harness, path: &str, token: Option<&str>) -> Resp {
    let mut headers: Vec<(&str, &str)> = vec![("Content-Type", "application/json")];
    if let Some(t) = token {
        headers.push((HEADER, t));
    }
    call(h.addr, "POST", path, &headers, b"{}").await
}

async fn read(h: &Harness, path: &str, token: Option<&str>) -> Resp {
    match token {
        Some(t) => call(h.addr, "GET", path, &[(HEADER, t)], b"").await,
        None => get(h.addr, path).await,
    }
}

/// AL-A28: the list of the targets, with the shape of 30.17, the order of the checks, and the failures of the read.
#[tokio::test]
async fn al_a28_the_list_of_the_targets() {
    let (h, sender) = open_harness().await;
    let r = read(&h, "/api/channels/bot-a/targets", None).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(
        r.json(),
        json!({"guilds": [{"id": "100", "name": "Acme Ops", "channels": [
            {"id": "311", "name": "alerts"}, {"id": "313", "name": "announce"}, {"id": "312", "name": "private"}]}]})
    );
    for word in [TOKEN, "127.0.0.1:9", "permissions"] {
        assert!(!r.text().contains(word), "{word}");
    }
    // A second read of the channel, before `DISCOVERY_MIN_SPACING`, gives `503 server_busy` and asks Discord nothing.
    let again = read(&h, "/api/channels/bot-a/targets", None).await;
    assert_eq!((again.status, again.code()), (503, "server_busy".to_owned()));
    let wait: u64 = again.header("retry-after").unwrap().parse().unwrap();
    assert!((1..=5).contains(&wait), "{wait}");
    assert_eq!(sender.discovered(), ["bot-a"]);
    // The failures of the read: the class, the status and the remote code, and never a token or an address.
    let r = read(&h, "/api/channels/bot-b/targets", None).await;
    assert_eq!((r.status, r.code()), (502, "channel_failed".to_owned()), "{}", r.text());
    let e = &r.json()["error"];
    assert_eq!((e["channel"].as_str(), e["reason"].as_str()), (Some("bot-b"), Some("status")));
    assert_eq!((e["status"].as_u64(), e["remote_code"].clone()), (Some(401), Value::Null));
    let r = read(&h, "/api/channels/bot-c/targets", None).await;
    assert_eq!((r.status, r.code()), (502, "channel_failed".to_owned()));
    assert_eq!(r.json()["error"]["reason"], "too_large");
    let r = read(&h, "/api/channels/bot-e/targets", None).await;
    assert_eq!(r.json()["error"]["reason"], "timeout");
    assert!(r.json()["error"]["status"].is_null());
    let r = read(&h, "/api/channels/bot-d/targets", None).await;
    assert_eq!((r.status, r.code()), (503, "server_busy".to_owned()));
    assert_eq!(r.header("retry-after"), Some("7"));
    let r = read(&h, "/api/channels/bot-b/targets", None).await;
    assert!(!r.text().contains(TOKEN));
    // The events of the failures hold the class, and no token.
    let lines = h.logger.memory_lines();
    assert!(
        lines.iter().any(|l| l.contains("alert.channel.discovery_failed") && l.contains("\"class\":\"rate_limited\""))
    );
    assert!(
        lines.iter().any(|l| l.contains("alert.channel.discovery_failed") && l.contains("\"class\":\"too_large\""))
    );
    assert!(lines.iter().all(|l| !l.contains(TOKEN) && !l.contains("Acme Ops")));
    // The file fixes a channel: `409 target_fixed`. A webhook, a name that is not a channel and a name that is not a
    // name give `404 not_found`.
    let r = read(&h, "/api/channels/fixed/targets", None).await;
    assert_eq!((r.status, r.code()), (409, "target_fixed".to_owned()));
    for name in ["hook", "ops", "nope", "Bot-A"] {
        let r = read(&h, &format!("/api/channels/{name}/targets"), None).await;
        assert_eq!((r.status, r.code()), (404, "not_found".to_owned()), "{name}");
    }
    assert_eq!(sender.discovered().len(), 5, "a refused request asks Discord nothing");
}

/// AL-A28: the body of the choice is checked before the question, and a state database that is away gives
/// `503 alerting_unavailable` before any read of Discord.
#[tokio::test]
async fn al_a28_the_body_of_the_choice_and_a_state_database_that_is_away() {
    let (h, sender) = open_harness().await;
    let long = "1".repeat(21);
    let bad: Vec<Value> = vec![
        json!({}),
        json!({"id": 311}),
        json!({"id": ""}),
        json!({"id": "12a"}),
        json!({"id": "-1"}),
        json!({"id": long}),
        json!({"id": "311", "name": "alerts"}),
        json!([]),
    ];
    for body in bad {
        for path in ["/api/channels/bot-a/target", "/api/channels/fixed/target", "/api/channels/nope/target"] {
            let r = put(&h, path, None, &body).await;
            assert_eq!((r.status, r.code()), (400, "bad_request".to_owned()), "{path} {body}");
        }
    }
    let empty = call(h.addr, "PUT", "/api/channels/bot-a/target", &[("Content-Type", "application/json")], b"").await;
    assert_eq!(empty.status, 400);
    let text =
        call(h.addr, "PUT", "/api/channels/bot-a/target", &[("Content-Type", "text/plain")], br#"{"id":"311"}"#).await;
    assert_eq!(text.status, 415);
    // A good body: the file fixes `fixed`, `hook` has no bot, and the state database is away for the others.
    let good = json!({"id": "311"});
    let r = put(&h, "/api/channels/fixed/target", None, &good).await;
    assert_eq!((r.status, r.code()), (409, "target_fixed".to_owned()));
    let r = put(&h, "/api/channels/hook/target", None, &good).await;
    assert_eq!((r.status, r.code()), (404, "not_found".to_owned()));
    let r = put(&h, "/api/channels/bot-a/target", None, &good).await;
    assert_eq!((r.status, r.code()), (503, "alerting_unavailable".to_owned()), "{}", r.text());
    assert!(sender.discovered().is_empty());
    // The other methods of the two paths: no route gives `405`, and there is no delete (30.17).
    for (method, path) in [
        ("DELETE", "/api/channels/bot-a/target"),
        ("POST", "/api/channels/bot-a/target"),
        ("POST", "/api/channels/bot-a/targets"),
    ] {
        let r = call(h.addr, method, path, &[("Content-Type", "application/json")], b"").await;
        assert_eq!(r.status, 405, "{method} {path}");
    }
}

/// AL-C18 and the test route: a fixed channel sends the test with no state destination; a bot channel with no
/// `channel_id` needs the state, which is away here, so the route gives `503 alerting_unavailable` and sends nothing.
#[tokio::test]
async fn al_c18_the_test_route_reads_the_state_before_it_sends() {
    let (h, sender) = open_harness().await;
    let r = post(&h, "/api/channels/fixed/test", None).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(sender.sent(), [("fixed".to_owned(), None)]);
    let r = post(&h, "/api/channels/bot-a/test", None).await;
    assert_eq!((r.status, r.code()), (503, "alerting_unavailable".to_owned()), "{}", r.text());
    assert_eq!(sender.sent().len(), 1, "no send while the state is not readable");
}

/// AL-A29: the destination of each Discord channel in the list: `webhook`, `config`, and `none` with `writable` false
/// while the state database is not readable. No other type has the member, and no secret or address is in it.
#[tokio::test]
async fn al_a29_the_destination_in_the_list_of_channels() {
    let (h, _) = open_harness().await;
    let r = read(&h, "/api/channels", None).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let body = r.json();
    let item = |name: &str| body["items"].as_array().unwrap().iter().find(|i| i["name"] == name).unwrap().clone();
    assert_eq!(item("hook")["destination"], json!({"kind": "webhook"}));
    assert_eq!(
        item("fixed")["destination"],
        json!({"kind": "bot", "source": "config", "id": FIXED_ID, "label": null, "changed_by": null,
               "changed_at": null, "writable": false})
    );
    assert_eq!(
        item("bot-a")["destination"],
        json!({"kind": "bot", "source": "none", "id": null, "label": null, "changed_by": null,
               "changed_at": null, "writable": false})
    );
    assert_eq!(item("bot-a")["type"], "discord");
    assert!(item("ops").get("destination").is_none());
    for word in [TOKEN, "127.0.0.1:9", "test-token-hook"] {
        assert!(!r.text().contains(word), "{word}");
    }
}

/// AL-X21: the two routes ask `alert.channel.write` on the channel, and never `channel.notify`. A grant of
/// `channel.notify` gives `403`. A name that is not a channel gives `404` with no question. The question comes before
/// the type, so a subject with no right gets the same `403` for a bot, a webhook and a channel that the file fixes.
#[tokio::test]
async fn al_x21_the_routes_of_the_targets_ask_alert_channel_write() {
    let pdp =
        Pdp::start(grants(vec![("channel.notify", ""), ("alert.read", ""), ("alert.channel.write", "channel:bot-b")]))
            .await;
    let h = Harness::start_with(test_timing(), fill, |c| {
        with_bots(c);
        authzen(c, &pdp.url(), Duration::ZERO);
    })
    .await;
    let sender = Arc::new(Discovering::default());
    h.state().set_test_sender(sender.clone());
    let t = token("user:bob");
    let good = json!({"id": "311"});
    for name in ["bot-a", "hook", "fixed"] {
        pdp.clear();
        let r = read(&h, &format!("/api/channels/{name}/targets"), Some(&t)).await;
        assert_eq!((r.status, r.code()), (403, "forbidden".to_owned()), "{name}: {}", r.text());
        let asked = pdp.asked();
        assert_eq!(asked.len(), 1, "{name}: {asked:?}");
        assert_eq!((asked[0].action.as_str(), asked[0].short()), ("alert.channel.write", format!("channel:{name}")));
        assert!(!asked[0].subtree);
        let r = put(&h, &format!("/api/channels/{name}/target"), Some(&t), &good).await;
        assert_eq!((r.status, r.code()), (403, "forbidden".to_owned()), "{name}");
    }
    // An unknown name: `404` and no question.
    pdp.clear();
    let r = read(&h, "/api/channels/nope/targets", Some(&t)).await;
    assert_eq!((r.status, r.code()), (404, "not_found".to_owned()));
    assert!(pdp.asked().is_empty());
    // The right on `bot-b` opens the read, and the read of `bot-b` asks Discord.
    pdp.clear();
    let r = read(&h, "/api/channels/bot-b/targets", Some(&t)).await;
    assert_eq!((r.status, r.code()), (502, "channel_failed".to_owned()), "{}", r.text());
    assert!(pdp.asked().iter().all(|q| q.action == "alert.channel.write"));
    assert_eq!(sender.discovered(), ["bot-b"]);
    // The display answer: `writable` is false for each channel while the state database is away.
    let list = read(&h, "/api/channels", Some(&t)).await.json();
    for item in list["items"].as_array().unwrap() {
        if item["type"] == "discord" && item["destination"]["kind"] == "bot" {
            assert_eq!(item["destination"]["writable"], false, "{item}");
        }
    }
    // A subject with no `alert.channel.write` at all gets the same refusal for each of the two routes.
    let r = read(&h, "/api/channels/bot-b/targets", None).await;
    assert_eq!(r.status, 401, "no token");
}

// ------------------------------------------------------------------ with PostgreSQL

/// The block `storage.postgres` of a store, the module on, and the channels of these tests.
fn primary_with_bots(env: &PgEnv, db: &str) -> impl FnOnce(&mut Config) {
    let pg = store_config(env, db);
    move |c: &mut Config| {
        c.storage = StorageConfig { read_only: false, store: crate::config::StoreConfig::Postgres(pg) };
        let mut keys = alerting_keys(None);
        add_channels(&mut keys);
        c.alerting = AlertingConfig::Enabled(keys);
    }
}

/// AL-A28, AL-A29, AL-C18, AL-T20: the choice in the state database. A bot channel with no choice answers
/// `409 no_destination` for the test and sends nothing. `PUT` refuses an id that the bot cannot use, writes the row
/// with the label, replaces it at the next choice, and the next test goes to the chosen channel.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_a28_al_c18_the_choice_is_written_read_and_used() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_a28");
    let h = Harness::start(primary_with_bots(&env, &db)).await;
    let sender = Arc::new(Discovering::default());
    h.state().set_test_sender(sender.clone());
    // The list: `none`, and `writable` once the state is readable.
    let mut writable = false;
    for _ in 0..50 {
        let list = get(h.addr, "/api/channels").await.json();
        let item = list["items"].as_array().unwrap().iter().find(|i| i["name"] == "bot-a").unwrap().clone();
        assert_eq!(item["destination"]["source"], "none");
        writable = item["destination"]["writable"] == true;
        if writable {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(writable, "the state is readable");
    // No choice, no `channel_id`: `409 no_destination` and no send.
    let r = post(&h, "/api/channels/bot-a/test", None).await;
    assert_eq!((r.status, r.code()), (409, "no_destination".to_owned()), "{}", r.text());
    assert!(sender.sent().is_empty());
    // An id that the bot cannot use: `422 bad_target` and no row.
    let r = put(&h, "/api/channels/bot-a/target", None, &json!({"id": "999"})).await;
    assert_eq!((r.status, r.code()), (422, "bad_target".to_owned()), "{}", r.text());
    assert_eq!(number(&env, &db, "SELECT count(*) FROM hune_alert_channel_targets"), 0);
    // A listed id: the row, the answer and the event.
    let r = put(&h, "/api/channels/bot-a/target", None, &json!({"id": "311"})).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let body = r.json();
    assert_eq!(body["channel"], "bot-a");
    let d = &body["destination"];
    assert_eq!((d["kind"].as_str(), d["source"].as_str(), d["id"].as_str()), (Some("bot"), Some("state"), Some("311")));
    assert_eq!(d["label"], "Acme Ops \u{203a} #alerts");
    assert_eq!((d["changed_by"].as_str(), d["writable"].as_bool()), (Some("-"), Some(true)));
    assert!(d["changed_at"].as_str().is_some_and(|t| t.ends_with('Z')), "{d}");
    assert_eq!(
        env.query(&db, "SELECT target_id || ',' || target_label || ',' || changed_by FROM hune_alert_channel_targets"),
        "311,Acme Ops \u{203a} #alerts,-"
    );
    let events = named(&h, "alert.channel.target_changed");
    assert_eq!(events.len(), 1);
    assert_eq!(
        (events[0]["channel"].as_str(), events[0]["target_id"].as_str(), events[0]["subject"].as_str()),
        (Some("bot-a"), Some("311"), Some("-"))
    );
    // The list reads the choice, and the test goes to it.
    let list = get(h.addr, "/api/channels").await.json();
    let item = list["items"].as_array().unwrap().iter().find(|i| i["name"] == "bot-a").unwrap().clone();
    assert_eq!(item["destination"], *d);
    let r = post(&h, "/api/channels/bot-a/test", None).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(sender.sent(), [("bot-a".to_owned(), Some("311".to_owned()))]);
    // The last write wins: a second choice replaces the row.
    let r = put(&h, "/api/channels/bot-a/target", None, &json!({"id": "313"})).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["destination"]["label"], "Acme Ops \u{203a} #announce");
    assert_eq!(number(&env, &db, "SELECT count(*) FROM hune_alert_channel_targets"), 1);
    assert_eq!(env.query(&db, "SELECT target_id FROM hune_alert_channel_targets"), "313");
    // Two writes at one time leave one complete row: one may get `503 server_busy` for the place of the channel.
    let (first, second) = (json!({"id": "311"}), json!({"id": "312"}));
    let (a, b) = tokio::join!(
        put(&h, "/api/channels/bot-a/target", None, &first),
        put(&h, "/api/channels/bot-a/target", None, &second)
    );
    assert!(a.status == 200 || b.status == 200, "{} {}", a.text(), b.text());
    for r in [&a, &b] {
        assert!(r.status == 200 || (r.status, r.code()) == (503, "server_busy".to_owned()), "{}", r.text());
    }
    assert_eq!(number(&env, &db, "SELECT count(*) FROM hune_alert_channel_targets"), 1);
    // The file fixes `fixed`: no choice, and no row for it or for a webhook.
    let r = put(&h, "/api/channels/fixed/target", None, &json!({"id": "311"})).await;
    assert_eq!((r.status, r.code()), (409, "target_fixed".to_owned()));
    let r = put(&h, "/api/channels/hook/target", None, &json!({"id": "311"})).await;
    assert_eq!(r.status, 404);
    assert_eq!(number(&env, &db, "SELECT count(*) FROM hune_alert_channel_targets WHERE channel <> 'bot-a'"), 0);
}

/// AL-X21 with PostgreSQL: the member `writable` of the list follows the right `alert.channel.write` on each channel.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_x21_writable_follows_the_right() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_x21");
    let pdp = Pdp::start(grants(vec![("channel.notify", ""), ("alert.channel.write", "channel:bot-a")])).await;
    let edit = primary_with_bots(&env, &db);
    let url = pdp.url();
    let h = Harness::start(move |c| {
        edit(c);
        authzen(c, &url, Duration::ZERO);
    })
    .await;
    let t = token("user:bob");
    let mut seen = Value::Null;
    for _ in 0..50 {
        seen = read(&h, "/api/channels", Some(&t)).await.json();
        let a = seen["items"].as_array().unwrap().iter().find(|i| i["name"] == "bot-a").unwrap().clone();
        if a["destination"]["writable"] == true {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let item = |name: &str| seen["items"].as_array().unwrap().iter().find(|i| i["name"] == name).unwrap().clone();
    assert_eq!(item("bot-a")["destination"]["writable"], true, "{seen}");
    assert_eq!(item("bot-b")["destination"]["writable"], false);
    assert_eq!(item("fixed")["destination"]["writable"], false);
    assert!(pdp.asked().iter().all(|q| q.action == "channel.notify" || q.action == "alert.channel.write"));
}

/// AL-C18 with the dispatcher: a row for a bot channel with no choice ends `failed` at the first attempt with
/// `no_destination`, with no request to Discord. After a choice, the next row goes to the chosen channel.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
async fn al_c18_a_row_with_no_destination_fails_at_once_and_a_choice_gives_the_next_row_its_channel() {
    let env = PgEnv::from_env();
    let db = env.fresh_database("al_c18");
    let ch = fake_cpu(cell(95.0)).await;
    let discord = FakeHttp::start(true, Reply::status(200, r#"{"id":"1"}"#)).await;
    let pg = store_config(&env, &db);
    let base = discord.url(true, API);
    let h = start_with_fake(
        &ch,
        |_| {},
        move |c| {
            c.storage = StorageConfig { read_only: false, store: crate::config::StoreConfig::Postgres(pg) };
            let mut k = pg_keys(None);
            k.group_window = Duration::from_secs(1);
            k.channels = vec![bot_channel("bot", &base, None, Duration::from_secs(2))];
            k.ca_file = Some("/run/secrets/ca.pem".into());
            k.ca_pem = Some(CA.to_vec());
            c.alerting = AlertingConfig::Enabled(k);
        },
    )
    .await;
    wait_leader(&h, Duration::from_secs(10)).await;
    create_alert(&h, &alert_json("cpu-one", true, "bot")).await;
    eventually("the row ends", Duration::from_secs(20), || async {
        env.query(&db, "SELECT string_agg(status, ',') FROM hune_alert_outbox") == "failed"
    })
    .await;
    assert_eq!(
        env.query(&db, "SELECT attempts || ' ' || final_failure || ' ' || coalesce(detail, '') FROM hune_alert_outbox"),
        "1 true no_destination"
    );
    assert!(discord.requests().is_empty(), "no request without a destination");
    let failed = named(&h, "notification.failed");
    assert_eq!(failed.len(), 1);
    assert_eq!((failed[0]["class"].as_str(), failed[0]["final"].as_bool()), (Some("no_destination"), Some(true)));
    assert!(failed[0]["status"].is_null());
    // A choice in the state database: the next row goes to that channel.
    env.admin(
        &db,
        "INSERT INTO hune_alert_channel_targets (channel, target_id, target_label, changed_by, changed_at) \
         VALUES ('bot', '311', 'Acme Ops > #alerts', 'alice', now())",
    );
    create_alert(&h, &alert_json("cpu-two", true, "bot")).await;
    eventually("the second row is sent", Duration::from_secs(20), || async {
        env.query(&db, "SELECT count(*) FROM hune_alert_outbox WHERE status = 'sent'") == "1"
    })
    .await;
    let requests = discord.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].path, "/api/v10/channels/311/messages");
    assert_eq!(requests[0].header("authorization"), Some(format!("Bot {TOKEN}").as_str()));
    let lines = h.logger.memory_lines();
    assert!(lines.iter().all(|l| !l.contains(TOKEN)));
}
