// SPDX-License-Identifier: MIT OR Apache-2.0
//! The channel modules of the two bots against a fake Discord and a fake Telegram (32.7): the send to a destination
//! with the lock of the file (AL-C18, AL-C21), the permission algorithm and the discovery of Discord (AL-C19, AL-C20),
//! the list and the find of the chats of Telegram (AL-C22, AL-C23), the class `destination_gone` (AL-C24), the token
//! that never leaves (AL-C26), two destinations of one bot (AL-C27) and the limit of the text (28.3 rule 31).
//!
//! No test connects to a real service: the fake HTTP server of `fake_channels` plays the two APIs.

use super::alerting_channels::keys_with;
use super::fake_channels::{CA, FakeHttp, Reply};
use crate::alerting::channels::discord::{Channel, Guild, Targets};
use crate::alerting::channels::discovery::{Bot, Empty, Failure, Limits};
use crate::alerting::channels::telegram::{Chat, ChatType, FindFailure, FindQuery, Reason};
use crate::alerting::channels::{Attempt, Channels, Class, Outgoing};
use crate::config::{ChannelConfig, ChannelKind, DiscordTarget, Secret};
use hune_core::time::UtcMillis;
use serde_json::{Value, json};
use std::time::Duration;

const DISCORD_TOKEN: &str = "test-token-bot-0001";
const TELEGRAM_TOKEN: &str = "7001:telegram-bot-token-0001";
const FIXED_ID: &str = "123456789012345678";
const KEY: &str = "hune-0192a1b2-0000-7000-8000-00000000000a";
const API: &str = "/api/v10";

fn at() -> UtcMillis {
    UtcMillis::parse_rfc3339("2026-12-01T12:03:30.000Z").unwrap()
}

fn failed(class: Class, status: Option<u16>, remote_code: Option<&str>) -> Failure {
    Failure::Failed { class, status, remote_code: remote_code.map(str::to_owned) }
}

fn reply(status: u16, body: &str, headers: &[(&str, &str)]) -> Reply {
    Reply::Status {
        status,
        body: body.as_bytes().to_vec(),
        headers: headers.iter().map(|(n, v)| ((*n).to_owned(), (*v).to_owned())).collect(),
    }
}

fn ok(v: &Value) -> Reply {
    Reply::status(200, &v.to_string())
}

// ------------------------------------------------------------------ the fake Discord

fn discord_channel(base_url: &str, channel_id: Option<&str>, timeout: Duration) -> ChannelConfig {
    ChannelConfig {
        name: "bot".to_owned(),
        label: "Ops bot".to_owned(),
        timeout,
        kind: ChannelKind::Discord {
            target: DiscordTarget::Bot {
                base_url: base_url.to_owned(),
                bot_token: Secret::new(DISCORD_TOKEN.to_owned()),
                channel_id: channel_id.map(str::to_owned),
            },
        },
    }
}

/// One guild of the fake Discord: the three answers that the discovery reads.
struct FakeGuild {
    id: &'static str,
    channels: Value,
    roles: Value,
    member: Value,
}

/// The answers of the fake Discord: the bot, the list of the guilds, and the three answers of each guild.
fn serve(fake: &FakeHttp, listed: &Value, guilds: &[FakeGuild]) {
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

/// A channel of the answer of Discord, with its `position`, its category and its overwrites.
fn dc(id: &str, kind: u8, name: &str, position: i64, parent: Option<&str>, overwrites: Vec<Value>) -> Value {
    json!({"id": id, "type": kind, "name": name, "position": position, "parent_id": parent,
           "permission_overwrites": overwrites})
}

/// The guild of the worked example of 28.7 rule 13: `@everyone` has 3,072, the bot has the role 300 with 0.
fn acme() -> FakeGuild {
    FakeGuild {
        id: "100",
        channels: json!([
            dc("311", 0, "alerts", 0, None, vec![]),
            dc("312", 0, "private", 2, None, vec![overwrite("100", 0, 0, 1_024), overwrite("300", 0, 1_024, 0)]),
            dc("313", 5, "announce", 1, None, vec![overwrite("100", 0, 0, 2_048), overwrite("200", 1, 2_048, 0)]),
            dc("314", 0, "readonly", 3, None, vec![overwrite("100", 0, 0, 2_048)]),
            dc("315", 2, "voice", 4, None, vec![]),
        ]),
        roles: json!([{"id": "100", "permissions": "3072"}, {"id": "300", "permissions": "0"}]),
        member: json!({"roles": ["300"]}),
    }
}

fn simple_guild_list() -> Value {
    json!([{"id": "100", "name": "Acme Ops", "owner": false}])
}

fn discord_client(fake: &FakeHttp, channel_id: Option<&str>, timeout: Duration) -> Channels {
    let channel = discord_channel(&fake.url(true, API), channel_id, timeout);
    Channels::new(&keys_with(vec![channel], Some(CA))).unwrap()
}

async fn discover(fake: &FakeHttp, limits: &Limits) -> Result<Targets, Failure> {
    let c = discord_client(fake, None, Duration::from_secs(2));
    c.get("bot").unwrap().discover(limits).await.expect("a bot channel")
}

/// The channels of a list: the id and the name of each loose channel, then of each category.
type Named = Vec<(String, String)>;

fn shape(g: &Guild) -> (Named, Vec<(String, Named)>) {
    let pairs = |l: &[Channel]| l.iter().map(|c| (c.id.clone(), c.name.clone())).collect::<Vec<_>>();
    (pairs(&g.channels), g.categories.iter().map(|c| (c.name.clone(), pairs(&c.channels))).collect())
}

fn pair(id: &str, name: &str) -> (String, String) {
    (id.to_owned(), name.to_owned())
}

fn send_with(client: &Channels, dest: Option<&str>) -> impl std::future::Future<Output = Attempt> {
    let c = client.get("bot").unwrap();
    let dest = dest.map(str::to_owned);
    async move { c.send(&Outgoing { text: "t", key: KEY, at: at(), destination: dest.as_deref() }).await }
}

/// AL-C18: the destination of a send (28.7 rule 10). The id in the path is `dest` of the row. The lock of the file wins.
/// With neither, or with an id that is not 1 to 20 digits, no request goes out and the attempt fails with
/// `unknown_channel`, which is final.
#[tokio::test]
async fn al_c18_the_destination_of_a_discord_send() {
    let fake = FakeHttp::start(true, Reply::status(200, r#"{"id":"1"}"#)).await;
    let a = send_with(&discord_client(&fake, None, Duration::from_secs(2)), Some("311")).await;
    assert_eq!((a.failure, a.status), (None, Some(200)));
    let r = &fake.requests()[0];
    assert_eq!((r.method.as_str(), r.path.as_str()), ("POST", "/api/v10/channels/311/messages"));
    assert_eq!(r.header("authorization"), Some(format!("Bot {DISCORD_TOKEN}").as_str()));
    assert_eq!(r.header("user-agent"), Some(format!("hune/{}", env!("CARGO_PKG_VERSION")).as_str()));
    let j = r.json();
    assert_eq!(j["content"], "t");
    assert_eq!(j["allowed_mentions"], json!({"parse": []}));
    assert_eq!(j["flags"], 4);
    // The lock wins over `dest`, and the row keeps its `dest` (the engine never changes it).
    let locked = discord_client(&fake, Some(FIXED_ID), Duration::from_secs(2));
    let a = send_with(&locked, Some("311")).await;
    assert!(a.failure.is_none(), "{a:?}");
    assert_eq!(fake.requests()[1].path, format!("/api/v10/channels/{FIXED_ID}/messages"));
    let a = send_with(&locked, None).await;
    assert!(a.failure.is_none(), "{a:?}");
    assert_eq!(fake.requests()[2].path, format!("/api/v10/channels/{FIXED_ID}/messages"));
    // No destination, and a destination that is not an id: no request, a final failure.
    let bot = discord_client(&fake, None, Duration::from_secs(2));
    for dest in [None, Some(""), Some("../x"), Some("12a"), Some("-1"), Some("123456789012345678901")] {
        let a = send_with(&bot, dest).await;
        let failure = a.failure.expect("a failure");
        assert_eq!((failure.class, failure.retry), (Class::UnknownChannel, false), "{dest:?}");
        assert_eq!((a.status, a.remote_code), (None, None));
    }
    assert_eq!(fake.requests().len(), 3, "no request for a send with no destination");
    let c = bot.get("bot").unwrap();
    assert!(c.is_bot() && !c.is_locked() && c.has_destination(Some("311")) && !c.has_destination(Some("x")));
    let c = locked.get("bot").unwrap();
    assert!(!c.is_bot() && c.is_locked() && c.has_destination(None));
}

/// AL-C19: the worked example of 28.7 rule 13 through the requests of rule 14. The loose channels come in the order of
/// `position`, and `hidden` counts the channel that the bot cannot use. The type 2 is absent and not in `hidden`. Each
/// request has the header of the bot, and no path holds the token.
#[tokio::test]
async fn al_c19_the_worked_example_of_the_permission_algorithm() {
    let fake = FakeHttp::start(true, Reply::status(404, "{}")).await;
    serve(&fake, &simple_guild_list(), &[acme()]);
    let t = discover(&fake, &Limits::RELEASE).await.unwrap();
    assert_eq!(t.bot, Bot { id: "200".to_owned(), name: "hune-bot".to_owned() });
    assert_eq!(t.empty, None);
    assert_eq!(t.guilds.len(), 1);
    let g = &t.guilds[0];
    assert_eq!((g.id.as_str(), g.name.as_str(), g.hidden), ("100", "Acme Ops", 1));
    assert_eq!(shape(g), (vec![pair("311", "alerts"), pair("313", "announce"), pair("312", "private")], vec![]));
    let kinds: Vec<u8> = g.channels.iter().map(|c| c.kind).collect();
    assert_eq!(kinds, [0, 5, 0]);
    let labels: Vec<&str> = g.channels.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, ["Acme Ops \u{203a} #alerts", "Acme Ops \u{203a} #announce", "Acme Ops \u{203a} #private"]);
    assert_eq!((t.groups(), t.targets()), (1, 3));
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
        assert_eq!(r.header("authorization"), Some(format!("Bot {DISCORD_TOKEN}").as_str()));
        assert_eq!(r.header("user-agent"), Some(format!("hune/{}", env!("CARGO_PKG_VERSION")).as_str()));
        assert!(!r.path.contains(DISCORD_TOKEN));
    }
}

/// AL-C19: the owner, `ADMINISTRATOR`, a guild that appears two times, a guild with no usable channel, the order of the
/// guilds of Discord, and the names of 28.7 rule 16: no control character, at most 100 characters, the id for an empty
/// name. A channel of the type 4 is a group, and a channel of the type 15 is absent.
#[tokio::test]
async fn al_c19_the_owner_the_administrator_the_duplicates_and_the_names() {
    let fake = FakeHttp::start(true, Reply::status(404, "{}")).await;
    let long = "x".repeat(150);
    let deny = vec![overwrite("500", 0, 0, 3_072)];
    let beta = FakeGuild {
        id: "500",
        channels: json!([
            dc("511", 0, "ge\u{7}ne\u{0}ral", 1, None, deny.clone()),
            dc("520", 0, "", 0, None, deny.clone()),
            dc("530", 0, &long, 2, None, deny.clone()),
            dc("540", 15, "forum", 3, None, vec![]),
            dc("550", 4, "category", 4, None, vec![]),
        ]),
        roles: json!([{"id": "500", "permissions": "0"}, {"id": "600", "permissions": "8"}]),
        member: json!({"roles": ["600"]}),
    };
    let zeta = FakeGuild {
        id: "400",
        channels: json!([dc("411", 0, "owner-sees", 0, None, vec![overwrite("400", 0, 0, 3_072)])]),
        roles: json!([{"id": "400", "permissions": "0"}]),
        member: json!({"roles": []}),
    };
    let void = FakeGuild {
        id: "700",
        channels: json!([
            dc("711", 2, "voice", 0, None, vec![]),
            dc("712", 0, "locked", 1, None, vec![overwrite("700", 0, 0, 1_024)])
        ]),
        roles: json!([{"id": "700", "permissions": "3072"}]),
        member: json!({"roles": []}),
    };
    let listed = json!([
        {"id": "500", "name": "Beta", "owner": false},
        {"id": "100", "name": "Acme Ops", "owner": false},
        {"id": "400", "name": "Zeta", "owner": true},
        {"id": "700", "name": "Void", "owner": false},
        {"id": "100", "name": "Acme Ops", "owner": false},
    ]);
    serve(&fake, &listed, &[acme(), beta, zeta, void]);
    let t = discover(&fake, &Limits::RELEASE).await.unwrap();
    // The guilds keep the order of Discord, and a guild with no kept channel stays in the list with its `hidden`.
    let names: Vec<(&str, usize, usize)> = t.guilds.iter().map(|g| (g.name.as_str(), g.usable(), g.hidden)).collect();
    assert_eq!(names, [("Beta", 3, 0), ("Acme Ops", 3, 1), ("Zeta", 1, 0), ("Void", 0, 1)]);
    // The channels of Beta come in the order of `position`. The empty name gets the id. The control characters go and
    // a name of 150 characters has 100.
    assert_eq!(shape(&t.guilds[0]).0, [pair("520", "520"), pair("511", "general"), pair("530", &"x".repeat(100))]);
    // The label cuts each name to 30 characters, with the character U+2026 at the end of a cut name.
    let cut = &t.guilds[0].channels[2].label;
    assert_eq!(cut.chars().count(), "Beta \u{203a} #".chars().count() + 30);
    assert!(cut.ends_with('\u{2026}'), "{cut}");
    assert_eq!(shape(&t.guilds[2]).0, [pair("411", "owner-sees")]);
    assert_eq!(shape(&t.guilds[3]).0, []);
    assert_eq!(t.empty, None);
    // The guild 100 counts one time: 2 requests for the bot and the list, and 3 for each of the 4 guilds.
    assert_eq!(fake.requests().len(), 2 + 3 * 4);
}

/// AL-C19: the categories. A channel names its category with `parent_id`. The loose channels come first, then the
/// categories, by `position` and then by id as numbers. A category with no kept channel is absent. A value of
/// `permissions` above 2^53 in decimal text is exact.
#[tokio::test]
async fn al_c19_the_categories_the_positions_and_the_masks() {
    let fake = FakeHttp::start(true, Reply::status(404, "{}")).await;
    // The role of @everyone holds the bits 10 and 11 and a bit above 2^53; a deny of the bit 10 removes only it.
    let big = (1u64 << 60) | (1 << 54) | 3_072;
    let guild = FakeGuild {
        id: "100",
        channels: json!([
            dc("90", 4, "Incidents", 5, None, vec![]),
            dc("91", 4, "Noise", 1, None, vec![]),
            dc("92", 4, "Nothing here", 0, None, vec![]),
            dc("20", 0, "pager", 2, Some("90"), vec![]),
            dc("100", 0, "oncall", 1, Some("90"), vec![]),
            dc("99", 0, "oncall-b", 1, Some("90"), vec![]),
            dc("30", 5, "news", 0, Some("91"), vec![]),
            dc("31", 0, "hidden-in-noise", 1, Some("91"), vec![overwrite("100", 0, 0, 1_024)]),
            dc("32", 0, "hidden-alone", 0, Some("92"), vec![overwrite("100", 0, 0, 2_048)]),
            dc("40", 0, "general", 9, None, vec![]),
            dc("41", 0, "lost", 8, Some("777"), vec![]),
            dc("42", 15, "forum", 0, Some("90"), vec![]),
        ]),
        roles: json!([{"id": "100", "permissions": big.to_string()}]),
        member: json!({"roles": []}),
    };
    serve(&fake, &simple_guild_list(), &[guild]);
    let t = discover(&fake, &Limits::RELEASE).await.unwrap();
    let g = &t.guilds[0];
    // Loose: `lost` (its category is not in the guild) at 8 and `general` at 9. The category `Noise` (1) comes before
    // `Incidents` (5), and `Nothing here` is absent.
    assert_eq!(
        shape(g),
        (
            vec![pair("41", "lost"), pair("40", "general")],
            vec![
                ("Noise".to_owned(), vec![pair("30", "news")]),
                // At the same position the ids are compared as numbers: 99 before 100.
                ("Incidents".to_owned(), vec![pair("99", "oncall-b"), pair("100", "oncall"), pair("20", "pager")]),
            ]
        )
    );
    assert_eq!(g.hidden, 2);
    assert_eq!(g.categories[1].channels[0].label, "Acme Ops \u{203a} Incidents \u{203a} #oncall-b");
    assert_eq!(g.categories[0].channels[0].kind, 5);
    // The bound counts the kept channels and the categories that hold one: 6 channels and 2 categories make 8.
    assert_eq!(g.usable(), 6);
    assert!(discover(&fake, &Limits { channels: 8, ..Limits::RELEASE }).await.is_ok());
    assert_eq!(discover(&fake, &Limits { channels: 7, ..Limits::RELEASE }).await.unwrap_err(), Failure::TooLarge);
}

/// AL-C19: `empty` is `no_guilds` for a bot in no guild, and `no_channel` when no guild holds a kept channel. Else it is
/// `null`.
#[tokio::test]
async fn al_c19_the_empty_states() {
    let fake = FakeHttp::start(true, Reply::status(404, "{}")).await;
    serve(&fake, &json!([]), &[]);
    let t = discover(&fake, &Limits::RELEASE).await.unwrap();
    assert_eq!((t.empty.map(Empty::as_str), t.guilds.len(), t.targets()), (Some("no_guilds"), 0, 0));
    let voice = FakeGuild {
        id: "100",
        channels: json!([
            dc("1", 2, "voice", 0, None, vec![]),
            dc("2", 0, "x", 1, None, vec![overwrite("100", 0, 0, 2_048)])
        ]),
        roles: json!([{"id": "100", "permissions": "3072"}]),
        member: json!({"roles": []}),
    };
    serve(&fake, &simple_guild_list(), &[voice]);
    let t = discover(&fake, &Limits::RELEASE).await.unwrap();
    assert_eq!(t.empty.map(Empty::as_str), Some("no_channel"));
    assert_eq!((t.guilds.len(), t.guilds[0].hidden, t.targets()), (1, 1, 0));
    serve(&fake, &simple_guild_list(), &[acme()]);
    assert_eq!(discover(&fake, &Limits::RELEASE).await.unwrap().empty, None);
}

/// The list of the guilds comes page by page with the parameter `after` (28.7 rule 14).
#[tokio::test]
async fn al_c19_the_list_of_the_guilds_has_pages() {
    let fake = FakeHttp::start(true, Reply::status(404, "{}")).await;
    fake.route(&format!("{API}/users/@me"), ok(&json!({"id": "200", "username": "b"})));
    fake.route(
        &format!("{API}/users/@me/guilds?limit=2"),
        ok(&json!([{"id": "100", "name": "Acme Ops"}, {"id": "500", "name": "Beta"}])),
    );
    fake.route(&format!("{API}/users/@me/guilds?limit=2&after=500"), ok(&json!([{"id": "400", "name": "Zeta"}])));
    for id in ["100", "500", "400"] {
        fake.route(&format!("{API}/guilds/{id}/channels"), ok(&json!([dc("9", 0, "main", 0, None, vec![])])));
        fake.route(&format!("{API}/guilds/{id}/roles"), ok(&json!([{"id": id, "permissions": "3072"}])));
        fake.route(&format!("{API}/guilds/{id}/members/200"), ok(&json!({"roles": []})));
    }
    let t = discover(&fake, &Limits { page: 2, ..Limits::RELEASE }).await.unwrap();
    let found: Vec<&str> = t.guilds.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(found, ["Acme Ops", "Beta", "Zeta"]);
}

/// AL-C20 for Discord: a refusal, a redirect, a `429`, a body that is not JSON and a wrong form each give one failure of
/// 28.7 rule 14, with the status and the remote code of Discord.
#[tokio::test]
async fn al_c20_the_failures_of_the_discovery_of_discord() {
    let fake = FakeHttp::start(true, Reply::status(404, "{}")).await;
    let guilds_route = format!("{API}/users/@me/guilds?limit=200");
    let cases: Vec<(Reply, Failure)> = vec![
        (reply(401, r#"{"message":"401: Unauthorized","code":0}"#, &[]), failed(Class::Status, Some(401), None)),
        (
            reply(403, r#"{"message":"Missing Access","code":50001}"#, &[]),
            failed(Class::Status, Some(403), Some("50001")),
        ),
        (reply(500, "oops", &[]), failed(Class::Status, Some(500), None)),
        (reply(404, "{}", &[]), failed(Class::Status, Some(404), None)),
        (reply(302, "", &[("Location", "https://example.org/")]), failed(Class::Status, Some(302), None)),
        (reply(429, "{}", &[("Retry-After", "2.3")]), Failure::RateLimited(3)),
        (reply(429, "{}", &[("Retry-After", "9999")]), Failure::RateLimited(60)),
        (reply(429, "{}", &[("Retry-After", "soon")]), Failure::RateLimited(1)),
        (reply(429, "{}", &[]), Failure::RateLimited(1)),
        (reply(200, "<html>", &[]), failed(Class::Protocol, None, None)),
        (reply(200, r#"{"id":"1"}"#, &[]), failed(Class::Protocol, None, None)),
        (reply(200, r#"[{"id":"abc","name":"x"}]"#, &[]), failed(Class::Protocol, None, None)),
        (reply(200, r#"[{"id":"123456789012345678901","name":"x"}]"#, &[]), failed(Class::Protocol, None, None)),
        (reply(200, r#"[{"id":"100"}]"#, &[]), failed(Class::Protocol, None, None)),
    ];
    for (answer, expected) in cases {
        serve(&fake, &simple_guild_list(), &[acme()]);
        fake.route(&guilds_route, answer.clone());
        assert_eq!(discover(&fake, &Limits::RELEASE).await.unwrap_err(), expected, "{answer:?}");
    }
    // A wrong form in the answers of a guild: a channel list that is not an array, a mask that is not a text, a type of
    // overwrite that is not 0 or 1, and a role that is not an id.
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
async fn al_c20_the_bounds_of_the_discovery_of_discord() {
    let fake = FakeHttp::start(true, Reply::status(404, "{}")).await;
    let two = json!([{"id": "100", "name": "Acme Ops"}, {"id": "500", "name": "Beta"}]);
    let beta = FakeGuild {
        id: "500",
        channels: json!([dc("511", 0, "b", 0, None, vec![])]),
        roles: json!([{"id": "500", "permissions": "3072"}]),
        member: json!({"roles": []}),
    };
    serve(&fake, &two, &[acme(), beta]);
    // The guilds: 2 is the bound, so 2 pass and 3 fail.
    assert!(discover(&fake, &Limits { guilds: 2, ..Limits::RELEASE }).await.is_ok());
    assert_eq!(discover(&fake, &Limits { guilds: 1, ..Limits::RELEASE }).await.unwrap_err(), Failure::TooLarge);
    // The channels kept: the guild 100 has 3 and the guild 500 has 1.
    assert!(discover(&fake, &Limits { channels: 4, ..Limits::RELEASE }).await.is_ok());
    assert_eq!(discover(&fake, &Limits { channels: 3, ..Limits::RELEASE }).await.unwrap_err(), Failure::TooLarge);
    // The bytes of one answer.
    assert_eq!(discover(&fake, &Limits { response: 64, ..Limits::RELEASE }).await.unwrap_err(), Failure::TooLarge);
    // One request that lasts more than the `timeout` of the channel.
    serve(&fake, &simple_guild_list(), &[acme()]);
    fake.route(&format!("{API}/guilds/100/roles"), Reply::Delay(Duration::from_secs(2), Box::new(ok(&json!([])))));
    let quick = discord_client(&fake, None, Duration::from_millis(300));
    let failure = quick.get("bot").unwrap().discover(&Limits::RELEASE).await.unwrap().unwrap_err();
    assert_eq!(failure, failed(Class::Timeout, None, None));
    // The budget of the whole read, with a `timeout` per request that is longer.
    let slow = discord_client(&fake, None, Duration::from_secs(5));
    let budget = Limits { budget: Duration::from_millis(300), ..Limits::RELEASE };
    let failure = slow.get("bot").unwrap().discover(&budget).await.unwrap().unwrap_err();
    assert_eq!(failure, failed(Class::Timeout, None, None));
    // A channel with no bot has no discovery, and a Telegram bot has no Discord discovery.
    let hook = ChannelConfig {
        name: "hook".to_owned(),
        label: "hook".to_owned(),
        timeout: Duration::from_secs(2),
        kind: ChannelKind::Discord {
            target: DiscordTarget::Webhook { url: Secret::new(fake.url(true, "/api/webhooks/1/test-token")) },
        },
    };
    let channels = Channels::new(&keys_with(vec![hook], Some(CA))).unwrap();
    let c = channels.get("hook").unwrap();
    assert!(c.discover(&Limits::RELEASE).await.is_none());
    assert!(!c.is_bot() && !c.is_locked());
}

// ------------------------------------------------------------------ the fake Telegram

fn tg(method: &str) -> String {
    format!("/bot{TELEGRAM_TOKEN}/{method}")
}

fn tg_ok(result: &Value) -> Reply {
    ok(&json!({"ok": true, "result": result}))
}

fn tg_err(status: u16, description: &str) -> Reply {
    reply(status, &json!({"ok": false, "error_code": status, "description": description}).to_string(), &[])
}

fn telegram_channel(fake: &FakeHttp, chat_id: Option<&str>, timeout: Duration) -> ChannelConfig {
    ChannelConfig {
        name: "bot".to_owned(),
        label: "Ops bot".to_owned(),
        timeout,
        kind: ChannelKind::Telegram {
            base_url: fake.url(true, ""),
            bot_token: Secret::new(TELEGRAM_TOKEN.to_owned()),
            chat_id: chat_id.map(str::to_owned),
        },
    }
}

fn telegram_client(fake: &FakeHttp, chat_id: Option<&str>, timeout: Duration) -> Channels {
    Channels::new(&keys_with(vec![telegram_channel(fake, chat_id, timeout)], Some(CA))).unwrap()
}

async fn chats(fake: &FakeHttp, limits: &Limits) -> Result<crate::alerting::channels::telegram::Targets, Failure> {
    let c = telegram_client(fake, None, Duration::from_secs(2));
    c.get("bot").unwrap().discover_chats(limits).await.expect("a Telegram bot")
}

fn message(chat: &Value) -> Value {
    json!({"message": {"message_id": 1, "date": 1_800_000_000, "chat": chat, "text": "hi"}})
}

fn serve_telegram(fake: &FakeHttp, updates: &[Value]) {
    fake.route(&tg("getMe"), tg_ok(&json!({"id": 7001, "is_bot": true, "username": "hune_ops_bot"})));
    fake.route(&tg("getUpdates"), tg_ok(&json!(updates)));
}

fn member(chat: i64, status: &str, extra: Value) -> (i64, Reply) {
    let mut m = json!({"status": status, "user": {"id": 7001}});
    for (k, v) in extra.as_object().cloned().unwrap_or_default() {
        m[k] = v;
    }
    (chat, tg_ok(&m))
}

fn serve_members(fake: &FakeHttp, members: Vec<(i64, Reply)>) {
    for (chat, answer) in members {
        fake.route_body(&tg("getChatMember"), &format!("\"chat_id\":{chat},"), answer);
    }
}

/// AL-C21: the destination of a Telegram send (28.6 rule 10). The body of `sendMessage` has `chat_id` equal to `dest`.
/// The lock wins over `dest`. With neither, or with a text that is not an id, no request goes out. The body never has
/// `message_thread_id`.
#[tokio::test]
async fn al_c21_the_destination_of_a_telegram_send() {
    let fake = FakeHttp::start(true, Reply::status(200, r#"{"ok":true,"result":{"message_id":1}}"#)).await;
    let bot = telegram_client(&fake, None, Duration::from_secs(2));
    let a = send_with(&bot, Some("-1001234567890")).await;
    assert_eq!((a.failure, a.status), (None, Some(200)));
    let r = &fake.requests()[0];
    assert_eq!((r.method.as_str(), r.path.as_str()), ("POST", tg("sendMessage").as_str()));
    let j = r.json();
    assert_eq!(j["chat_id"], "-1001234567890");
    assert_eq!(j["text"], "t");
    assert_eq!(j["link_preview_options"], json!({"is_disabled": true}));
    for member in ["parse_mode", "entities", "message_thread_id"] {
        assert!(j.get(member).is_none(), "{member}");
    }
    // The lock wins over `dest`, and the lock can have the form `@name`.
    for lock in ["-1009876543210", "@ops_channel"] {
        let locked = telegram_client(&fake, Some(lock), Duration::from_secs(2));
        let a = send_with(&locked, Some("-1001234567890")).await;
        assert!(a.failure.is_none(), "{a:?}");
        assert_eq!(fake.requests().last().unwrap().json()["chat_id"], lock);
    }
    let sent = fake.requests().len();
    // No destination, and a destination that is not an id: no request, a final failure.
    for dest in [None, Some(""), Some("@ops_channel"), Some("12a"), Some("--1"), Some("123456789012345678901")] {
        let a = send_with(&bot, dest).await;
        let failure = a.failure.expect("a failure");
        assert_eq!((failure.class, failure.retry), (Class::UnknownChannel, false), "{dest:?}");
        assert_eq!((a.status, a.remote_code), (None, None));
    }
    assert_eq!(fake.requests().len(), sent, "no request for a send with no destination");
    let c = bot.get("bot").unwrap();
    assert!(c.is_bot() && !c.is_locked() && c.has_destination(Some("-5")) && !c.has_destination(Some("@x")));
    let locked = telegram_client(&fake, Some("-1"), Duration::from_secs(2));
    assert!(locked.get("bot").unwrap().is_locked());
}

/// AL-C22: the list of the chats of a Telegram bot (28.6 rules 11 to 13, 15, 16). The requests are `getMe`,
/// `getUpdates` with `limit` 100, `timeout` 0, no `offset` and the list `allowed_updates`, and `getChatMember` for each
/// chat except a private chat. The chats are unique by id, in the byte order of the title, then the id.
#[tokio::test]
async fn al_c22_the_list_of_the_chats() {
    let fake = FakeHttp::start(true, Reply::status(404, "{}")).await;
    let group = |id: i64, kind: &str, title: &str| json!({"id": id, "type": kind, "title": title});
    let updates = vec![
        json!({"update_id": 1, "message": {"chat": group(-100, "supergroup", "Ops on call")}}),
        // The same chat again, in an edited message and in a member change: one chat.
        json!({"update_id": 2, "edited_message": {"chat": group(-100, "supergroup", "Ops on call")}}),
        json!({"update_id": 3, "my_chat_member": {"chat": group(-100, "supergroup", "Ops on call")}}),
        json!({"update_id": 4, "channel_post": {"chat": {"id": -200, "type": "channel", "title": "Status feed", "username": "acme_status"}}}),
        json!({"update_id": 5, "message": {"chat": {"id": 42, "type": "private", "first_name": "Ana", "last_name": "Diaz"}}}),
        json!({"update_id": 6, "message": {"chat": group(-300, "group", "Zed\u{0}\u{7} team")}}),
        json!({"update_id": 7, "edited_channel_post": {"chat": {"id": -400, "type": "channel", "title": "Read only"}}}),
        json!({"update_id": 8, "message": {"chat": group(-500, "group", "Left group")}}),
        json!({"update_id": 9, "message": {"chat": group(-600, "supergroup", "Muted")}}),
        json!({"update_id": 10, "message": {"chat": group(-700, "group", "")}}),
        // The same title as another chat.
        json!({"update_id": 11, "message": {"chat": group(-90, "group", "Ops on call")}}),
    ];
    serve_telegram(&fake, &updates);
    serve_members(
        &fake,
        vec![
            member(-100, "administrator", json!({})),
            member(-200, "administrator", json!({"can_post_messages": true})),
            member(-300, "member", json!({})),
            member(-400, "member", json!({})),
            member(-500, "left", json!({})),
            member(-600, "restricted", json!({"can_send_messages": false})),
            member(-700, "creator", json!({})),
            member(-90, "kicked", json!({})),
        ],
    );
    let t = chats(&fake, &Limits::RELEASE).await.unwrap();
    assert_eq!(t.bot, Bot { id: "7001".to_owned(), name: "hune_ops_bot".to_owned() });
    assert_eq!((t.empty, t.partial, t.groups(), t.targets()), (None, false, 0, 9));
    type Row<'a> = (&'a str, &'a str, Option<&'a str>, &'a str, bool, Option<&'a str>);
    let rows: Vec<Row<'_>> = t
        .chats
        .iter()
        .map(|c: &Chat| {
            (
                c.id.as_str(),
                c.title.as_str(),
                c.username.as_deref(),
                c.kind.as_str(),
                c.can_post,
                c.reason.map(Reason::as_str),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            // Byte order of the title: "-700" has the title "-700" (the id), then the titles that start with a letter.
            ("-700", "-700", None, "group", true, None),
            ("42", "Ana Diaz", None, "private", true, None),
            ("-500", "Left group", None, "group", false, Some("not_member")),
            ("-600", "Muted", None, "supergroup", false, Some("restricted")),
            // The same title: the id breaks the tie, as text. So "-100" comes before "-90".
            ("-100", "Ops on call", None, "supergroup", true, None),
            ("-90", "Ops on call", None, "group", false, Some("not_member")),
            ("-400", "Read only", None, "channel", false, Some("no_post_right")),
            ("-200", "Status feed", Some("acme_status"), "channel", true, None),
            ("-300", "Zed team", None, "group", true, None),
        ]
    );
    assert_eq!(t.chats[1].kind, ChatType::Private);
    assert_eq!(t.chats[4].label, "Ops bot \u{203a} Ops on call");
    // The requests: `getMe`, `getUpdates`, then `getChatMember` for the 8 chats that are not private chats.
    let requests = fake.requests();
    assert_eq!(requests[0].path, tg("getMe"));
    assert_eq!(requests[1].path, tg("getUpdates"));
    let body = requests[1].json();
    assert_eq!(body["limit"], 100);
    assert_eq!(body["timeout"], 0);
    assert!(body.get("offset").is_none());
    assert_eq!(
        body["allowed_updates"],
        json!(["message", "edited_message", "channel_post", "edited_channel_post", "my_chat_member"])
    );
    let members: Vec<&super::fake_channels::Request> =
        requests.iter().filter(|r| r.path == tg("getChatMember")).collect();
    assert_eq!(members.len(), 8);
    assert!(members.iter().all(|r| r.json()["user_id"] == 7001));
    assert!(requests.iter().all(|r| r.method == "POST" && !r.path.contains("sendMessage")));
    // No call confirms an update: no `offset` anywhere.
    assert!(requests.iter().all(|r| !String::from_utf8_lossy(&r.body).contains("offset")));
}

/// AL-C22: 100 updates give `partial`, no chat gives `no_updates`, a `409` gives `updates_unavailable`, and a chat that
/// Telegram refuses at `getChatMember` is not a member. More chats than the bound give `too_large`.
#[tokio::test]
async fn al_c22_partial_empty_conflict_and_bounds() {
    let fake = FakeHttp::start(true, Reply::status(404, "{}")).await;
    let many: Vec<Value> = (1..=100)
        .map(|n| json!({"update_id": n, "message": {"chat": {"id": 42, "type": "private", "first_name": "Ana"}}}))
        .collect();
    serve_telegram(&fake, &many);
    let t = chats(&fake, &Limits::RELEASE).await.unwrap();
    assert_eq!((t.partial, t.chats.len()), (true, 1));
    // More than 100 updates is not a form that Telegram gives.
    let more: Vec<Value> = (1..=101).map(|n| json!({"update_id": n})).collect();
    serve_telegram(&fake, &more);
    assert_eq!(chats(&fake, &Limits::RELEASE).await.unwrap_err(), failed(Class::Protocol, None, None));
    serve_telegram(&fake, &[]);
    let t = chats(&fake, &Limits::RELEASE).await.unwrap();
    assert_eq!((t.empty.map(Empty::as_str), t.partial, t.chats.len()), (Some("no_updates"), false, 0));
    // An update with no chat is not a chat.
    serve_telegram(&fake, &[json!({"update_id": 1, "poll": {}})]);
    assert_eq!(chats(&fake, &Limits::RELEASE).await.unwrap().empty, Some(Empty::NoUpdates));
    // A webhook, or another reader: 409.
    serve_telegram(&fake, &[]);
    fake.route(&tg("getUpdates"), tg_err(409, "Conflict: terminated by other getUpdates request"));
    assert_eq!(chats(&fake, &Limits::RELEASE).await.unwrap_err(), Failure::UpdatesUnavailable);
    // A bot that left a chat that Telegram forgot: 400 or 403 at `getChatMember` is `not_member`.
    let updates: Vec<Value> = [(-1, "gone"), (-2, "kicked")]
        .iter()
        .map(|(id, title)| message(&json!({"id": id, "type": "group", "title": title})))
        .collect();
    serve_telegram(&fake, &updates);
    serve_members(
        &fake,
        vec![(-1, tg_err(400, "Bad Request: chat not found")), (-2, tg_err(403, "Forbidden: bot was kicked"))],
    );
    let t = chats(&fake, &Limits::RELEASE).await.unwrap();
    assert!(t.chats.iter().all(|c| !c.can_post && c.reason == Some(Reason::NotMember)));
    // Another refusal at `getChatMember` fails the read, with no part of the description.
    serve_members(&fake, vec![(-2, tg_err(500, "Internal secret detail"))]);
    assert_eq!(chats(&fake, &Limits::RELEASE).await.unwrap_err(), failed(Class::Status, Some(500), None));
    // The bound of the chats.
    let three: Vec<Value> =
        (1..=3).map(|n| message(&json!({"id": 100 + n, "type": "private", "first_name": "A"}))).collect();
    serve_telegram(&fake, &three);
    assert!(chats(&fake, &Limits { chats: 3, ..Limits::RELEASE }).await.is_ok());
    assert_eq!(chats(&fake, &Limits { chats: 2, ..Limits::RELEASE }).await.unwrap_err(), Failure::TooLarge);
    // A `200` with `"ok": false` is the class `rejected` with its code.
    fake.route(&tg("getUpdates"), tg_err_in_200(401));
    assert_eq!(chats(&fake, &Limits::RELEASE).await.unwrap_err(), failed(Class::Rejected, Some(200), Some("401")));
    // A Telegram bot has no Discord discovery.
    let locked = telegram_client(&fake, Some("-1"), Duration::from_secs(2));
    assert!(locked.get("bot").unwrap().discover(&Limits::RELEASE).await.is_none());
}

fn tg_err_in_200(code: u16) -> Reply {
    ok(&json!({"ok": false, "error_code": code, "description": "x"}))
}

/// AL-C20 for Telegram: `401`, `403`, `500` and a redirect give `status`. A `429` gives the seconds of `Retry-After`, or
/// 1. A body that is not JSON and a bad form give `protocol`. A slow server gives `timeout`, at `timeout` for one
/// request and at `DISCOVERY_BUDGET` for the whole read. A body above the bound gives `too_large`.
#[tokio::test]
async fn al_c20_the_failures_and_the_bounds_of_the_discovery_of_telegram() {
    let fake = FakeHttp::start(true, Reply::status(404, "{}")).await;
    let cases: Vec<(Reply, Failure)> = vec![
        (tg_err(401, "Unauthorized"), failed(Class::Status, Some(401), None)),
        (tg_err(403, "Forbidden"), failed(Class::Status, Some(403), None)),
        (reply(500, "oops", &[]), failed(Class::Status, Some(500), None)),
        (reply(302, "", &[("Location", "https://example.org/")]), failed(Class::Status, Some(302), None)),
        (reply(429, "{}", &[("Retry-After", "4")]), Failure::RateLimited(4)),
        (reply(429, "{}", &[("Retry-After", "9999")]), Failure::RateLimited(60)),
        (reply(429, "{}", &[("Retry-After", "later")]), Failure::RateLimited(1)),
        (reply(429, "{}", &[]), Failure::RateLimited(1)),
        (reply(200, "<html>", &[]), failed(Class::Protocol, None, None)),
        (ok(&json!({"ok": true})), failed(Class::Protocol, None, None)),
        (ok(&json!({"ok": "yes", "result": {}})), failed(Class::Protocol, None, None)),
        (ok(&json!({"result": {}})), failed(Class::Protocol, None, None)),
        (tg_ok(&json!({"id": "7001", "username": "b"})), failed(Class::Protocol, None, None)),
        (tg_ok(&json!({"id": 7001})), failed(Class::Protocol, None, None)),
        (tg_ok(&json!({"id": -5, "username": "b"})), failed(Class::Protocol, None, None)),
    ];
    for (answer, expected) in cases {
        serve_telegram(&fake, &[]);
        fake.route(&tg("getMe"), answer.clone());
        assert_eq!(chats(&fake, &Limits::RELEASE).await.unwrap_err(), expected, "{answer:?}");
    }
    // A wrong form in the updates.
    let wrong: Vec<Value> = vec![
        json!({"result": 1}),
        json!(["x"]),
        json!([message(&json!({"id": "1", "type": "group"}))]),
        json!([message(&json!({"id": 1, "type": "bot"}))]),
        json!([message(&json!({"id": 1}))]),
    ];
    for updates in wrong {
        serve_telegram(&fake, &[]);
        fake.route(&tg("getUpdates"), tg_ok(&updates));
        assert_eq!(chats(&fake, &Limits::RELEASE).await.unwrap_err(), failed(Class::Protocol, None, None), "{updates}");
    }
    // A body above the bound.
    serve_telegram(&fake, &[]);
    assert_eq!(chats(&fake, &Limits { response: 30, ..Limits::RELEASE }).await.unwrap_err(), Failure::TooLarge);
    // One request that lasts more than the `timeout` of the channel, and the budget of the whole read.
    fake.route(&tg("getUpdates"), Reply::Delay(Duration::from_secs(2), Box::new(tg_ok(&json!([])))));
    let quick = telegram_client(&fake, None, Duration::from_millis(300));
    let failure = quick.get("bot").unwrap().discover_chats(&Limits::RELEASE).await.unwrap().unwrap_err();
    assert_eq!(failure, failed(Class::Timeout, None, None));
    let slow = telegram_client(&fake, None, Duration::from_secs(5));
    let budget = Limits { budget: Duration::from_millis(300), ..Limits::RELEASE };
    let failure = slow.get("bot").unwrap().discover_chats(&budget).await.unwrap().unwrap_err();
    assert_eq!(failure, failed(Class::Timeout, None, None));
}

/// AL-C23: the find of a chat (28.6 rule 14). `@name` and an id read `getChat`, then `getMe` and `getChatMember` for a
/// chat that is not private. A text of another form is not a query. A `400` or a `403` of `getChat` is `NotFound`.
#[tokio::test]
async fn al_c23_the_find_of_a_chat() {
    let fake = FakeHttp::start(true, Reply::status(404, "{}")).await;
    serve_telegram(&fake, &[]);
    fake.route_body(
        &tg("getChat"),
        "\"@shop_alerts\"",
        tg_ok(
            &json!({"id": -1001122334455i64, "type": "supergroup", "title": "Shop alerts", "username": "shop_alerts"}),
        ),
    );
    fake.route_body(
        &tg("getChat"),
        "-1001122334455",
        tg_ok(&json!({"id": -1001122334455i64, "type": "supergroup", "title": "Shop alerts"})),
    );
    fake.route_body(
        &tg("getChat"),
        "\"chat_id\":42",
        tg_ok(&json!({"id": 42, "type": "private", "first_name": "Ana"})),
    );
    fake.route_body(&tg("getChat"), "\"@nobody_here\"", tg_err(400, "Bad Request: chat not found"));
    fake.route_body(&tg("getChat"), "\"@forbidden\"", tg_err(403, "Forbidden: bot was kicked"));
    fake.route_body(&tg("getChat"), "\"@broken_one\"", tg_err(500, "Internal secret detail"));
    serve_members(&fake, vec![member(-1001122334455, "administrator", json!({}))]);
    let client = telegram_client(&fake, None, Duration::from_secs(2));
    let find = |q: &str| {
        let query = FindQuery::parse(q).expect("a query");
        let c = client.get("bot").unwrap();
        async move { c.find_chat(&query, &Limits::RELEASE).await.expect("a Telegram bot") }
    };
    let chat = find("@shop_alerts").await.unwrap();
    assert_eq!(
        (chat.id.as_str(), chat.title.as_str(), chat.username.as_deref(), chat.kind, chat.can_post, chat.reason),
        ("-1001122334455", "Shop alerts", Some("shop_alerts"), ChatType::Supergroup, true, None)
    );
    assert_eq!(chat.label, "Ops bot \u{203a} Shop alerts");
    let paths: Vec<String> = fake.requests().iter().map(|r| r.path.clone()).collect();
    assert_eq!(paths, [tg("getChat"), tg("getMe"), tg("getChatMember")]);
    assert_eq!(fake.requests()[0].json()["chat_id"], "@shop_alerts");
    // An id goes as a number, and the same answer comes.
    let chat = find("-1001122334455").await.unwrap();
    assert_eq!(chat.id, "-1001122334455");
    assert_eq!(fake.requests()[3].json()["chat_id"], -1001122334455i64);
    // A private chat needs no other request.
    let before = fake.requests().len();
    let chat = find("42").await.unwrap();
    assert_eq!((chat.title.as_str(), chat.kind, chat.can_post), ("Ana", ChatType::Private, true));
    assert_eq!(fake.requests().len(), before + 1);
    // A chat that Telegram does not know, or that the bot cannot read.
    assert_eq!(find("@nobody_here").await.unwrap_err(), FindFailure::NotFound);
    assert_eq!(find("@forbidden").await.unwrap_err(), FindFailure::NotFound);
    // Another failure keeps the class and the status only.
    assert_eq!(find("@broken_one").await.unwrap_err(), FindFailure::Failed(failed(Class::Status, Some(500), None)));
    // The text of a find has one of two forms (28.6 rule 14).
    for bad in ["", "shop_alerts", "@abc", "@1shop_alerts", "12a", "--1", "1.5", "@shop alerts"] {
        assert!(FindQuery::parse(bad).is_none(), "{bad:?}");
    }
    // A locked channel and a Discord bot have no find.
    let locked = telegram_client(&fake, Some("-1"), Duration::from_secs(2));
    let query = FindQuery::parse("42").unwrap();
    assert!(locked.get("bot").unwrap().find_chat(&query, &Limits::RELEASE).await.is_some());
    let discord = discord_client(&fake, None, Duration::from_secs(2));
    assert!(discord.get("bot").unwrap().find_chat(&query, &Limits::RELEASE).await.is_none());
}

// ------------------------------------------------------------------ the class destination_gone and the limits

/// AL-C24: `destination_gone` (28.9). The attempt is final, with no status, no remote code and no part of the answer, so
/// the delivery text is `destination_gone, 1 attempt: final`. Another `403` and another `4xx` stay `status`. For
/// Telegram, another `400` stays `status`, and a `200` with another `error_code` stays `rejected`.
#[tokio::test]
async fn al_c24_destination_gone_from_real_answers() {
    let fake = FakeHttp::start(true, Reply::status(404, "{}")).await;
    let discord = discord_client(&fake, None, Duration::from_secs(2));
    let telegram = telegram_client(&fake, None, Duration::from_secs(2));
    let gone = |a: &Attempt| {
        assert_eq!(a.failure.map(|f| (f.class, f.retry)), Some((Class::DestinationGone, false)), "{a:?}");
        assert_eq!((a.status, a.remote_code.as_deref()), (None, None));
    };
    let class = |a: &Attempt| a.failure.map(|f| (f.class, f.retry));
    for (status, code) in [(404, 10003), (403, 50001), (403, 50013)] {
        fake.push(reply(status, &json!({"code": code, "message": "secret words"}).to_string(), &[]));
        gone(&send_with(&discord, Some("311")).await);
    }
    for (status, code, retry) in
        [(403, 50007, false), (401, 0, false), (400, 50035, false), (429, 0, true), (502, 0, true)]
    {
        fake.push(reply(status, &json!({"code": code}).to_string(), &[]));
        let a = send_with(&discord, Some("311")).await;
        assert_eq!(class(&a), Some((Class::Status, retry)), "{status} {code}");
        assert_eq!(a.status, Some(status));
    }
    fake.push(tg_err(403, "Forbidden: bot was blocked by the user"));
    gone(&send_with(&telegram, Some("-5")).await);
    fake.push(tg_err(400, "Bad Request: chat not found"));
    gone(&send_with(&telegram, Some("-5")).await);
    fake.push(tg_err_in_200(403));
    gone(&send_with(&telegram, Some("-5")).await);
    fake.push(tg_err(400, "Bad Request: text is empty"));
    let a = send_with(&telegram, Some("-5")).await;
    assert_eq!((class(&a), a.status), (Some((Class::Status, false)), Some(400)));
    fake.push(ok(&json!({"ok": false, "error_code": 400, "description": "Bad Request: wrong file"})));
    let a = send_with(&telegram, Some("-5")).await;
    assert_eq!((class(&a), a.remote_code.as_deref()), (Some((Class::Rejected, false)), Some("400")));
}

/// 28.3 rule 31: a text above the limit of the type never goes out. The limit is in UTF-16 units: 4,096 for Telegram and
/// 2,000 for Discord. A character outside the BMP counts two units. Hune never cuts the text.
#[tokio::test]
async fn a_text_above_the_limit_of_the_type_is_not_sent() {
    let fake = FakeHttp::start(true, Reply::status(200, r#"{"ok":true,"result":{}}"#)).await;
    for (client, limit) in [
        (telegram_client(&fake, Some("-1"), Duration::from_secs(2)), 4_096usize),
        (discord_client(&fake, Some(FIXED_ID), Duration::from_secs(2)), 2_000),
    ] {
        let c = client.get("bot").unwrap();
        let send = |text: String| {
            let c = c.clone();
            async move { c.send(&Outgoing { text: &text, key: KEY, at: at(), destination: None }).await }
        };
        let before = fake.requests().len();
        let a = send("a".repeat(limit)).await;
        assert!(a.failure.is_none(), "{a:?}");
        assert_eq!(fake.requests().len(), before + 1);
        let a = send("a".repeat(limit + 1)).await;
        assert_eq!(a.failure.map(|f| (f.class, f.retry)), Some((Class::TextTooLong, false)));
        assert_eq!((a.status, a.remote_code), (None, None));
        // A character outside the BMP counts two units.
        let a = send(format!("{}\u{1f600}", "a".repeat(limit - 1))).await;
        assert_eq!(a.failure.map(|f| f.class), Some(Class::TextTooLong));
        let a = send(format!("{}\u{1f600}", "a".repeat(limit - 2))).await;
        assert!(a.failure.is_none(), "{a:?}");
        assert_eq!(fake.requests().len(), before + 2, "a text that is too long makes no request");
    }
}

/// AL-C27 for the module: two destinations of one bot in one step get one request each, to their own destination, in the
/// order of the sends. A failure of one destination never changes the other.
#[tokio::test]
async fn al_c27_two_destinations_of_one_bot() {
    let fake = FakeHttp::start(true, Reply::status(200, r#"{"id":"1"}"#)).await;
    let bot = discord_client(&fake, None, Duration::from_secs(2));
    fake.push(reply(404, r#"{"code":10003}"#, &[]));
    let first = send_with(&bot, Some("311")).await;
    let second = send_with(&bot, Some("312")).await;
    assert_eq!(first.failure.map(|f| f.class), Some(Class::DestinationGone));
    assert!(second.failure.is_none());
    let paths: Vec<String> = fake.requests().iter().map(|r| r.path.clone()).collect();
    assert_eq!(paths, ["/api/v10/channels/311/messages", "/api/v10/channels/312/messages"]);
}

// ------------------------------------------------------------------ the secrets

/// AL-C26: the token never leaves the request path (28.6 rule 18). A fake server that echoes the path and the token in
/// its error text and in `description` gives answers, failures, `Debug` texts and events that hold no token and no part of
/// the description. The failures hold the class, the status and the remote code only.
#[tokio::test]
async fn al_c26_the_token_never_leaves_the_request() {
    let fake = FakeHttp::start(true, Reply::status(404, "{}")).await;
    let echo = format!("echo {TELEGRAM_TOKEN} {} /bot{TELEGRAM_TOKEN}/getMe", fake.addr);
    let mut texts: Vec<String> = Vec::new();
    for answer in [
        tg_err(401, &echo),
        tg_err(403, &echo),
        tg_err(400, &echo),
        reply(500, &echo, &[]),
        ok(&json!({"ok": false, "error_code": 502, "description": echo})),
        ok(&json!({"ok": true, "result": {"id": 7001, "username": "x", "first_name": echo}})),
    ] {
        serve_telegram(&fake, &[message(&json!({"id": -1, "type": "group", "title": "G"}))]);
        fake.route(&tg("getMe"), answer.clone());
        fake.route_body(&tg("getChatMember"), "\"chat_id\":-1,", tg_err(400, &echo));
        match chats(&fake, &Limits::RELEASE).await {
            Err(f) => texts.push(format!("{f:?}")),
            Ok(t) => texts.push(format!("{t:?}")),
        }
        let a = send_with(&telegram_client(&fake, Some("-1"), Duration::from_secs(2)), None).await;
        texts.push(format!("{a:?}"));
    }
    // The find and the list with the description in the answers.
    serve_telegram(&fake, &[message(&json!({"id": -1, "type": "group", "title": "G"}))]);
    fake.route(&tg("getChat"), tg_err(500, &echo));
    let client = telegram_client(&fake, None, Duration::from_secs(2));
    let query = FindQuery::parse("@shop_alerts").unwrap();
    let found = client.get("bot").unwrap().find_chat(&query, &Limits::RELEASE).await.unwrap();
    texts.push(format!("{found:?}"));
    fake.route(&tg("getChat"), tg_err(400, &echo));
    texts.push(format!("{:?}", client.get("bot").unwrap().find_chat(&query, &Limits::RELEASE).await.unwrap()));
    texts.push(format!("{:?} {:?}", client.get("bot"), client));
    // The same for Discord, with the token of the bot in the header.
    let discord = discord_client(&fake, None, Duration::from_secs(2));
    serve(&fake, &simple_guild_list(), &[acme()]);
    fake.route(
        &format!("{API}/users/@me"),
        reply(403, &format!(r#"{{"code":50001,"message":"{DISCORD_TOKEN}"}}"#), &[]),
    );
    texts.push(format!("{:?}", discord.get("bot").unwrap().discover(&Limits::RELEASE).await));
    fake.push(reply(404, &format!(r#"{{"code":10003,"message":"{DISCORD_TOKEN}"}}"#), &[]));
    texts.push(format!("{:?}", send_with(&discord, Some("311")).await));
    for text in &texts {
        assert!(!text.contains(TELEGRAM_TOKEN) && !text.contains("7001:"), "{text}");
        assert!(!text.contains(DISCORD_TOKEN), "{text}");
        assert!(!text.contains("echo ") && !text.contains(&fake.addr.to_string()), "{text}");
        assert!(!text.contains("secret"), "{text}");
    }
}
