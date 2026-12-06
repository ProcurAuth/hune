// SPDX-License-Identifier: MIT OR Apache-2.0
//! The discovery of the Discord channels that a bot can use (28.7).
//!
//! With the token and the `base_url` of a channel of the bot form, the module reads, in this order, the bot
//! (`GET /users/@me`), its guilds (`GET /users/@me/guilds`, with the paging by `after`) and, for each guild, its
//! channels, its roles and the member of the bot. It keeps the text channels and the announcement channels where the
//! bot has `VIEW_CHANNEL` and `SEND_MESSAGES` by the algorithm of Discord ([`channel_permissions`]).
//!
//! The module is strict and bounded. Each answer has at most [`DISCOVERY_RESPONSE_MAX`] bytes. A guild list, a channel
//! list or a time above its bound is an error, never a cut list. The names are text of other people: [`clean_name`]
//! removes the control characters and cuts the name to [`NAME_MAX_CHARS`] characters. No log line, no event and no
//! error text of this module holds a token, a name or an id (28.2 rule 10).

use super::http::{self, RequestError, Target};
use super::{Class, int_code, user_agent};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;
use tokio::task::JoinSet;
use tokio_rustls::TlsConnector;

/// `DISCOVERY_MAX_GUILDS`: the most guilds of the bot that Hune accepts (26.2).
pub const DISCOVERY_MAX_GUILDS: usize = 100;
/// `DISCOVERY_MAX_CHANNELS`: the most channels that the discovery keeps, all guilds together (26.2).
pub const DISCOVERY_MAX_CHANNELS: usize = 1_000;
/// `DISCOVERY_RESPONSE_MAX`: the most bytes of one answer of Discord to the discovery (26.2).
pub const DISCOVERY_RESPONSE_MAX: usize = 2_097_152;
/// `DISCOVERY_BUDGET`: the longest time of one discovery, all its requests together (26.2).
pub const DISCOVERY_BUDGET: Duration = Duration::from_secs(30);
/// `DISCOVERY_RETRY_AFTER_MAX`: the largest `Retry-After` that the route gives for a `429` of Discord, in seconds.
pub const DISCOVERY_RETRY_AFTER_MAX: u32 = 60;
/// `DISCOVERY_MIN_SPACING`: the least time between two accepted reads of the targets of one channel (26.2).
pub const DISCOVERY_MIN_SPACING: Duration = Duration::from_secs(5);
/// The most characters of the name of a guild or of a channel.
pub const NAME_MAX_CHARS: usize = 100;
/// The guilds that one request of the list asks for (the limit of Discord).
const GUILD_PAGE: usize = 200;
/// The guilds that the discovery reads at one time.
const GUILD_PARALLEL: usize = 4;

/// `ADMINISTRATOR`.
pub const ADMINISTRATOR: u64 = 1 << 3;
/// `VIEW_CHANNEL`.
pub const VIEW_CHANNEL: u64 = 1 << 10;
/// `SEND_MESSAGES`.
pub const SEND_MESSAGES: u64 = 1 << 11;
/// The type of a text channel.
const TYPE_TEXT: u64 = 0;
/// The type of an announcement channel.
const TYPE_ANNOUNCEMENT: u64 = 5;

/// The bounds of one discovery. [`Limits::RELEASE`] has the values of 26.2; a test gives smaller values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The most guilds.
    pub guilds: usize,
    /// The most channels kept.
    pub channels: usize,
    /// The most bytes of one answer.
    pub response: usize,
    /// The budget of the whole discovery.
    pub budget: Duration,
    /// The guilds of one page of the list.
    pub page: usize,
}

impl Limits {
    /// The values of the constants of 26.2.
    pub const RELEASE: Limits = Limits {
        guilds: DISCOVERY_MAX_GUILDS,
        channels: DISCOVERY_MAX_CHANNELS,
        response: DISCOVERY_RESPONSE_MAX,
        budget: DISCOVERY_BUDGET,
        page: GUILD_PAGE,
    };
}

/// A text channel where the bot can send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextChannel {
    /// The id: 1 to 20 digits.
    pub id: String,
    /// The name, cleaned by [`clean_name`].
    pub name: String,
}

/// A guild of the bot with the channels where the bot can send. A guild with no such channel is not in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guild {
    /// The id: 1 to 20 digits.
    pub id: String,
    /// The name, cleaned by [`clean_name`].
    pub name: String,
    /// The channels, by name in byte order, then by id.
    pub channels: Vec<TextChannel>,
}

/// Why a discovery gave no list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// A request failed or Discord refused it: the class of 28.9, the HTTP status and the remote code.
    Failed {
        /// The class.
        class: Class,
        /// The HTTP status, when Discord answered.
        status: Option<u16>,
        /// The remote code of 28.9 rule 7.
        remote_code: Option<String>,
    },
    /// A bound of [`Limits`] is passed: the guilds, the channels or the bytes of one answer.
    TooLarge,
    /// Discord answered `429`. The value is the seconds of `Retry-After`, at most [`DISCOVERY_RETRY_AFTER_MAX`].
    RateLimited(Option<u32>),
}

impl Failure {
    fn class(class: Class) -> Failure {
        Failure::Failed { class, status: None, remote_code: None }
    }
}

// ------------------------------------------------------------------ the names

/// A name of Discord as Hune shows it: without control characters, at most [`NAME_MAX_CHARS`] characters. An empty
/// result gives `None`.
pub fn clean_name(name: &str) -> Option<String> {
    let cleaned: String = name.chars().filter(|c| !c.is_control()).take(NAME_MAX_CHARS).collect();
    (!cleaned.trim().is_empty()).then_some(cleaned)
}

/// The label of a choice: `<guild> › #<channel>` (30.17).
pub fn label(guild: &str, channel: &str) -> String {
    format!("{guild} \u{203a} #{channel}")
}

// ------------------------------------------------------------------ the permissions

/// The kind of a permission overwrite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverwriteKind {
    /// `type` 0: the overwrite of a role.
    Role,
    /// `type` 1: the overwrite of a member.
    Member,
}

/// One permission overwrite of a channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overwrite {
    /// The id of the role or of the member.
    pub id: String,
    /// The kind.
    pub kind: OverwriteKind,
    /// The bits that the overwrite allows.
    pub allow: u64,
    /// The bits that the overwrite denies.
    pub deny: u64,
}

/// The facts of the bot in one guild that the permission algorithm needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Standing {
    /// The id of the guild. The role with this id is `@everyone`.
    pub guild: String,
    /// The id of the bot.
    pub bot: String,
    /// True when the bot owns the guild.
    pub owner: bool,
    /// The permission bits of each role of the guild, by role id.
    pub roles: HashMap<String, u64>,
    /// The ids of the roles of the bot in the guild. It does not hold `@everyone`.
    pub member_roles: Vec<String>,
}

/// The permissions of the bot in a guild, before the overwrites of a channel (28.7 rule 13). The owner has all bits. The
/// base is `@everyone` with the roles of the bot. `ADMINISTRATOR` gives all bits.
pub fn base_permissions(s: &Standing) -> u64 {
    if s.owner {
        return u64::MAX;
    }
    let mut base = s.roles.get(&s.guild).copied().unwrap_or(0);
    for id in &s.member_roles {
        base |= s.roles.get(id).copied().unwrap_or(0);
    }
    if base & ADMINISTRATOR != 0 { u64::MAX } else { base }
}

/// The permissions of the bot in a channel (28.7 rule 13). `ADMINISTRATOR` and the owner keep all bits. Else the
/// overwrites apply in this order: the one of `@everyone`, then the union of the overwrites of the roles of the bot,
/// then the one of the bot. Each step removes its `deny` bits first, then adds its `allow` bits.
pub fn channel_permissions(s: &Standing, overwrites: &[Overwrite]) -> u64 {
    let base = base_permissions(s);
    if base == u64::MAX {
        return base;
    }
    let mut perms = base;
    if let Some(o) = overwrites.iter().find(|o| o.kind == OverwriteKind::Role && o.id == s.guild) {
        perms = (perms & !o.deny) | o.allow;
    }
    let (mut allow, mut deny) = (0u64, 0u64);
    for o in overwrites {
        if o.kind == OverwriteKind::Role && o.id != s.guild && s.member_roles.contains(&o.id) {
            allow |= o.allow;
            deny |= o.deny;
        }
    }
    perms = (perms & !deny) | allow;
    if let Some(o) = overwrites.iter().find(|o| o.kind == OverwriteKind::Member && o.id == s.bot) {
        perms = (perms & !o.deny) | o.allow;
    }
    perms
}

/// True when the bot can see the channel and send a message in it.
pub fn can_send(s: &Standing, overwrites: &[Overwrite]) -> bool {
    let perms = channel_permissions(s, overwrites);
    perms & VIEW_CHANNEL != 0 && perms & SEND_MESSAGES != 0
}

// ------------------------------------------------------------------ the requests

/// What a request needs: the server, the token and the rules of 28.2. The value is cheap to clone.
#[derive(Clone)]
pub(crate) struct Api {
    inner: Arc<ApiInner>,
}

struct ApiInner {
    base_url: String,
    token: String,
    tls: Option<TlsConnector>,
    timeout: Duration,
    response_max: usize,
}

impl std::fmt::Debug for Api {
    // The token and the URL are never in a debug text (28.2 rule 10).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Api(value hidden)")
    }
}

impl Api {
    pub(crate) fn new(
        base_url: &str,
        token: &str,
        tls: Option<TlsConnector>,
        timeout: Duration,
        response_max: usize,
    ) -> Api {
        Api {
            inner: Arc::new(ApiInner {
                base_url: base_url.trim_end_matches('/').to_owned(),
                token: token.to_owned(),
                tls,
                timeout,
                response_max,
            }),
        }
    }

    /// One `GET`. `path` starts with `/` and has no query; `query` is the text after `?`, or empty. The request has the
    /// `timeout` of the channel. A status that is not a success, a body that is not JSON and a body above the bound are
    /// failures (28.7 rule 14).
    async fn get(&self, path: &str, query: &str) -> Result<Value, Failure> {
        let a = &*self.inner;
        let Some(mut target) = Target::parse(&format!("{}{path}", a.base_url)) else {
            return Err(Failure::class(Class::Protocol));
        };
        if !query.is_empty() {
            target.path = format!("{}?{query}", target.path);
        }
        let header = format!("Bot {}", a.token);
        let headers = [("authorization", header.as_str())];
        let ua = user_agent();
        let request =
            http::request(::http::Method::GET, &target, a.tls.as_ref(), &ua, &headers, Vec::new(), a.response_max);
        let answer = match tokio::time::timeout(a.timeout, request).await {
            Err(_) => return Err(Failure::class(Class::Timeout)),
            Ok(Err(RequestError::TooLarge { .. })) => return Err(Failure::TooLarge),
            Ok(Err(RequestError::Failed(f))) => {
                return Err(Failure::Failed { class: f.class, status: f.status, remote_code: None });
            }
            Ok(Ok(answer)) => answer,
        };
        let json = serde_json::from_slice::<Value>(&answer.body).ok();
        match answer.status {
            200..=299 => json.ok_or(Failure::class(Class::Protocol)),
            429 => Err(Failure::RateLimited(answer.retry_after.as_deref().and_then(retry_after))),
            status => Err(Failure::Failed {
                class: Class::Status,
                status: Some(status),
                remote_code: json.and_then(|v| int_code(v.get("code"), 1, 999_999)),
            }),
        }
    }
}

/// The seconds of a `Retry-After` of Discord: a whole number or a decimal number, rounded up, from 1 to the cap.
fn retry_after(text: &str) -> Option<u32> {
    let seconds: f64 = text.trim().parse().ok()?;
    if !seconds.is_finite() || seconds < 0.0 {
        return None;
    }
    // The cap bounds the value before the conversion, so the cast never overflows.
    let capped = seconds.min(f64::from(DISCOVERY_RETRY_AFTER_MAX)).ceil();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Some((capped as u32).max(1))
}

// ------------------------------------------------------------------ the readers of the answers

fn protocol<T>(value: Option<T>) -> Result<T, Failure> {
    value.ok_or(Failure::class(Class::Protocol))
}

/// An id of Discord: 1 to 20 digits.
fn id_of(v: Option<&Value>) -> Result<String, Failure> {
    let text = protocol(v.and_then(Value::as_str))?;
    let digits = (1..=20).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
    protocol(digits.then(|| text.to_owned()))
}

/// A permission mask: a decimal text of an unsigned 64 bit integer.
fn bits_of(v: Option<&Value>) -> Result<u64, Failure> {
    let text = protocol(v.and_then(Value::as_str))?;
    protocol(text.parse::<u64>().ok())
}

fn array_of(v: &Value) -> Result<&Vec<Value>, Failure> {
    protocol(v.as_array())
}

fn overwrites_of(channel: &Value) -> Result<Vec<Overwrite>, Failure> {
    let mut out = Vec::new();
    for o in array_of(protocol(channel.get("permission_overwrites"))?)? {
        let kind = match protocol(o.get("type").and_then(Value::as_u64))? {
            0 => OverwriteKind::Role,
            1 => OverwriteKind::Member,
            _ => return Err(Failure::class(Class::Protocol)),
        };
        out.push(Overwrite {
            id: id_of(o.get("id"))?,
            kind,
            allow: bits_of(o.get("allow"))?,
            deny: bits_of(o.get("deny"))?,
        });
    }
    Ok(out)
}

/// The text channels of one guild where the bot can send, from the three answers of Discord.
fn usable_channels(
    standing: &Standing,
    channels: &Value,
    kept: &mut usize,
    limits: &Limits,
) -> Result<Vec<TextChannel>, Failure> {
    let mut out = Vec::new();
    for c in array_of(channels)? {
        let kind = protocol(c.get("type").and_then(Value::as_u64))?;
        if kind != TYPE_TEXT && kind != TYPE_ANNOUNCEMENT {
            continue;
        }
        let id = id_of(c.get("id"))?;
        let overwrites = overwrites_of(c)?;
        if !can_send(standing, &overwrites) {
            continue;
        }
        let name = protocol(c.get("name").and_then(Value::as_str))?;
        out.push(TextChannel { name: clean_name(name).unwrap_or_else(|| id.clone()), id });
        *kept += 1;
        if *kept > limits.channels {
            return Err(Failure::TooLarge);
        }
    }
    Ok(out)
}

/// The standing of the bot in one guild, from the answers for the roles and for the member.
fn standing_of(guild: &str, bot: &str, owner: bool, roles: &Value, member: &Value) -> Result<Standing, Failure> {
    let mut by_id = HashMap::new();
    for r in array_of(roles)? {
        by_id.insert(id_of(r.get("id"))?, bits_of(r.get("permissions"))?);
    }
    let mut member_roles = Vec::new();
    for r in array_of(protocol(member.get("roles"))?)? {
        member_roles.push(id_of(Some(r))?);
    }
    Ok(Standing { guild: guild.to_owned(), bot: bot.to_owned(), owner, roles: by_id, member_roles })
}

/// The three answers of Discord for one guild, and the standing of the bot in it.
struct GuildRead {
    id: String,
    name: String,
    channels: Value,
    standing: Standing,
}

/// The three requests of one guild.
async fn read_guild(api: &Api, bot: &str, id: &str, name: &str, owner: bool) -> Result<GuildRead, Failure> {
    let channels = api.get(&format!("/guilds/{id}/channels"), "").await?;
    let roles = api.get(&format!("/guilds/{id}/roles"), "").await?;
    let member = api.get(&format!("/guilds/{id}/members/{bot}"), "").await?;
    let standing = standing_of(id, bot, owner, &roles, &member)?;
    Ok(GuildRead { id: id.to_owned(), name: name.to_owned(), channels, standing })
}

/// Reads the guilds of the bot and the channels where it can send. The result is sorted by name in byte order, then by
/// id, for the guilds and for the channels.
pub(crate) async fn discover(api: &Api, limits: &Limits) -> Result<Vec<Guild>, Failure> {
    match tokio::time::timeout(limits.budget, discover_all(api, limits)).await {
        Ok(result) => result,
        Err(_) => Err(Failure::class(Class::Timeout)),
    }
}

async fn discover_all(api: &Api, limits: &Limits) -> Result<Vec<Guild>, Failure> {
    let me = api.get("/users/@me", "").await?;
    let bot = id_of(me.get("id"))?;
    // The list of the guilds, page by page. A page that holds `limits.page` guilds can have a next page.
    let mut listed: Vec<(String, String, bool)> = Vec::new();
    let mut after: Option<String> = None;
    loop {
        let query = match &after {
            Some(a) => format!("limit={}&after={a}", limits.page),
            None => format!("limit={}", limits.page),
        };
        let page = api.get("/users/@me/guilds", &query).await?;
        let items = array_of(&page)?;
        for g in items {
            let id = id_of(g.get("id"))?;
            let name = protocol(g.get("name").and_then(Value::as_str))?;
            let owner = g.get("owner").and_then(Value::as_bool).unwrap_or(false);
            listed.push((id, name.to_owned(), owner));
            if listed.len() > limits.guilds {
                return Err(Failure::TooLarge);
            }
        }
        if items.len() < limits.page || items.is_empty() {
            break;
        }
        after = listed.last().map(|g| g.0.clone());
    }
    let mut seen = HashSet::new();
    listed.retain(|g| seen.insert(g.0.clone()));
    // Each guild: three requests. At most `GUILD_PARALLEL` guilds run at one time. The drop of the set stops the rest
    // when one guild fails.
    let mut pending = listed.into_iter();
    let mut set: JoinSet<Result<GuildRead, Failure>> = JoinSet::new();
    let mut read = Vec::new();
    loop {
        while set.len() < GUILD_PARALLEL {
            let Some((id, name, owner)) = pending.next() else { break };
            let (api, bot) = (api.clone(), bot.clone());
            set.spawn(async move { read_guild(&api, &bot, &id, &name, owner).await });
        }
        let Some(done) = set.join_next().await else { break };
        match done {
            Ok(Ok(g)) => read.push(g),
            Ok(Err(f)) => return Err(f),
            Err(_) => return Err(Failure::class(Class::Protocol)),
        }
    }
    let mut kept = 0usize;
    let mut guilds = Vec::new();
    // The channels of each guild come in the order of the ids of the guilds, so the count of `limits.channels` does
    // not depend on the order in which the requests ended.
    read.sort_by(|a, b| a.id.cmp(&b.id));
    for g in read {
        let mut channels = usable_channels(&g.standing, &g.channels, &mut kept, limits)?;
        if channels.is_empty() {
            continue;
        }
        channels.sort_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()).then_with(|| a.id.cmp(&b.id)));
        guilds.push(Guild { name: clean_name(&g.name).unwrap_or_else(|| g.id.clone()), id: g.id, channels });
    }
    guilds.sort_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()).then_with(|| a.id.cmp(&b.id)));
    Ok(guilds)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GUILD: &str = "100";
    const BOT: &str = "200";
    const MOD: &str = "300";
    const OTHER: &str = "400";

    fn standing(owner: bool, everyone: u64, roles: &[(&str, u64)], member_roles: &[&str]) -> Standing {
        let mut by_id: HashMap<String, u64> = roles.iter().map(|(i, b)| ((*i).to_owned(), *b)).collect();
        by_id.insert(GUILD.to_owned(), everyone);
        Standing {
            guild: GUILD.to_owned(),
            bot: BOT.to_owned(),
            owner,
            roles: by_id,
            member_roles: member_roles.iter().map(|r| (*r).to_owned()).collect(),
        }
    }

    fn role(id: &str, allow: u64, deny: u64) -> Overwrite {
        Overwrite { id: id.to_owned(), kind: OverwriteKind::Role, allow, deny }
    }

    fn member(id: &str, allow: u64, deny: u64) -> Overwrite {
        Overwrite { id: id.to_owned(), kind: OverwriteKind::Member, allow, deny }
    }

    const BOTH: u64 = VIEW_CHANNEL | SEND_MESSAGES;

    /// The permission algorithm of 28.7 rule 13, as a table: the standing of the bot, the overwrites of the channel
    /// and the answer.
    #[test]
    fn the_permission_algorithm_of_discord() {
        let table: Vec<(&str, Standing, Vec<Overwrite>, bool)> = vec![
            ("no right at all", standing(false, 0, &[], &[]), vec![], false),
            ("everyone has both", standing(false, BOTH, &[], &[]), vec![], true),
            ("everyone can see, not send", standing(false, VIEW_CHANNEL, &[], &[]), vec![], false),
            (
                "a role of the bot adds the right",
                standing(false, VIEW_CHANNEL, &[(MOD, SEND_MESSAGES)], &[MOD]),
                vec![],
                true,
            ),
            (
                "a role that the bot has not gives nothing",
                standing(false, VIEW_CHANNEL, &[(OTHER, SEND_MESSAGES)], &[MOD]),
                vec![],
                false,
            ),
            (
                "administrator sees every channel",
                standing(false, 0, &[(MOD, ADMINISTRATOR)], &[MOD]),
                vec![role(GUILD, 0, BOTH)],
                true,
            ),
            ("administrator of everyone", standing(false, ADMINISTRATOR, &[], &[]), vec![member(BOT, 0, BOTH)], true),
            (
                "the owner has all bits",
                standing(true, 0, &[], &[]),
                vec![role(GUILD, 0, BOTH), member(BOT, 0, BOTH)],
                true,
            ),
            // A private channel: @everyone is denied, and a role of the bot is allowed.
            (
                "private channel with an allow for a role of the bot",
                standing(false, BOTH, &[(MOD, 0)], &[MOD]),
                vec![role(GUILD, 0, VIEW_CHANNEL), role(MOD, VIEW_CHANNEL, 0)],
                true,
            ),
            (
                "private channel with no allow for the bot",
                standing(false, BOTH, &[(MOD, 0)], &[MOD]),
                vec![role(GUILD, 0, VIEW_CHANNEL), role(OTHER, VIEW_CHANNEL, 0)],
                false,
            ),
            // The order: @everyone, then the roles, then the member.
            (
                "the member overwrite beats the roles",
                standing(false, BOTH, &[(MOD, 0)], &[MOD]),
                vec![role(MOD, 0, SEND_MESSAGES), member(BOT, SEND_MESSAGES, 0)],
                true,
            ),
            (
                "the member deny beats the role allow",
                standing(false, BOTH, &[(MOD, 0)], &[MOD]),
                vec![role(MOD, BOTH, 0), member(BOT, 0, SEND_MESSAGES)],
                false,
            ),
            (
                "the role allow beats the everyone deny",
                standing(false, BOTH, &[(MOD, 0)], &[MOD]),
                vec![role(GUILD, 0, SEND_MESSAGES), role(MOD, SEND_MESSAGES, 0)],
                true,
            ),
            (
                "the role deny beats the everyone allow",
                standing(false, VIEW_CHANNEL, &[(MOD, 0)], &[MOD]),
                vec![role(GUILD, SEND_MESSAGES, 0), role(MOD, 0, SEND_MESSAGES)],
                false,
            ),
            (
                "the roles are one union: an allow and a deny of two roles give the allow",
                standing(false, BOTH, &[(MOD, 0), (OTHER, 0)], &[MOD, OTHER]),
                vec![role(MOD, 0, SEND_MESSAGES), role(OTHER, SEND_MESSAGES, 0)],
                true,
            ),
            (
                "an overwrite of another member counts for nothing",
                standing(false, BOTH, &[], &[]),
                vec![member(OTHER, 0, BOTH)],
                true,
            ),
            (
                "an overwrite of a member with the id of a role counts for nothing",
                standing(false, 0, &[], &[]),
                vec![member(GUILD, BOTH, 0)],
                false,
            ),
            (
                "an overwrite of a role with the id of the bot counts for nothing",
                standing(false, 0, &[], &[]),
                vec![role(BOT, BOTH, 0)],
                false,
            ),
        ];
        for (name, s, o, want) in table {
            assert_eq!(can_send(&s, &o), want, "{name}");
        }
    }

    #[test]
    fn the_base_permissions_of_the_bot() {
        assert_eq!(base_permissions(&standing(false, 1, &[(MOD, 2), (OTHER, 4)], &[MOD])), 3);
        assert_eq!(base_permissions(&standing(true, 0, &[], &[])), u64::MAX);
        assert_eq!(base_permissions(&standing(false, 0, &[(MOD, ADMINISTRATOR)], &[MOD])), u64::MAX);
        // A role id that the guild does not list adds nothing.
        assert_eq!(base_permissions(&standing(false, 5, &[], &["999"])), 5);
    }

    #[test]
    fn a_name_has_no_control_character_and_at_most_100_characters() {
        assert_eq!(clean_name("ops\u{0}\n\u{202e}x").as_deref(), Some("ops\u{202e}x"));
        assert_eq!(clean_name("a\u{7}b\u{9f}c").as_deref(), Some("abc"));
        assert_eq!(clean_name(&"é".repeat(150)).unwrap().chars().count(), 100);
        assert_eq!(clean_name("\u{0}\u{1}"), None);
        assert_eq!(clean_name("   "), None);
        assert_eq!(label("Ops", "alerts"), "Ops \u{203a} #alerts");
    }

    #[test]
    fn the_retry_after_is_rounded_up_and_capped() {
        assert_eq!(retry_after("2"), Some(2));
        assert_eq!(retry_after("0.3"), Some(1));
        assert_eq!(retry_after("1.2"), Some(2));
        assert_eq!(retry_after("9999"), Some(DISCOVERY_RETRY_AFTER_MAX));
        for bad in ["", "x", "-1", "NaN", "inf"] {
            assert_eq!(retry_after(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_readers_refuse_a_wrong_form() {
        use serde_json::json;
        assert!(id_of(Some(&json!("123"))).is_ok());
        for bad in [json!(123), json!(""), json!("12a"), json!("123456789012345678901")] {
            assert!(id_of(Some(&bad)).is_err(), "{bad}");
        }
        assert_eq!(bits_of(Some(&json!("1024"))).unwrap(), 1024);
        assert!(bits_of(Some(&json!(1024))).is_err());
        assert!(bits_of(Some(&json!("-1"))).is_err());
        assert!(bits_of(Some(&json!("18446744073709551616"))).is_err());
        let wrong_kind = json!({"permission_overwrites":[{"id":"1","type":2,"allow":"0","deny":"0"}]});
        assert!(overwrites_of(&wrong_kind).is_err());
    }

    #[test]
    fn the_debug_text_of_the_api_hides_the_token() {
        let api = Api::new("https://example.org/api/v10", "SECRET-TOKEN", None, Duration::from_secs(1), 10);
        assert!(!format!("{api:?}").contains("SECRET"));
    }
}
