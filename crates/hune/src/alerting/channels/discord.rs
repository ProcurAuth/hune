// SPDX-License-Identifier: MIT OR Apache-2.0
//! The discovery of the Discord channels that a bot can use (28.7 rules 13 to 18).
//!
//! With the token and the `base_url` of a channel of the bot form, the module reads, in this order, the bot
//! (`GET /users/@me`), its guilds (`GET /users/@me/guilds`, with the paging by `after`) and, for each guild, its
//! channels, its roles and the member of the bot. It keeps the text channels (type 0) and the announcement channels
//! (type 5) where the bot has `VIEW_CHANNEL` and `SEND_MESSAGES` by the algorithm of Discord ([`channel_permissions`]).
//! A category (type 4) is a group and never a target. A channel of another type is absent.
//!
//! The answer is a [`Targets`]: the guilds in the order of Discord, in each guild the loose channels and the
//! categories by `position` then id, the count `hidden` of the channels that the bot cannot use, and the reason
//! `empty` (28.7 rules 15 and 16). The bounds, the failures and the names are those of [`super::discovery`]. No log
//! line, no event and no error text of this module holds a token, a name or an id (28.2 rule 10).

use super::discovery::{
    self, Bot, Empty, Failure, LABEL_PART_MAX, Limits, PARALLEL, cut_name, is_digits_id, name_or_id, protocol, within,
};
use super::{Class, int_code};
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;
use tokio::task::JoinSet;
use tokio_rustls::TlsConnector;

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
/// The type of a category. A category holds channels and is not a place to send.
const TYPE_CATEGORY: u64 = 4;

/// A Discord channel where the bot can send: a text channel or an announcement channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Channel {
    /// The id: 1 to 20 digits.
    pub id: String,
    /// The name, cleaned (28.7 rule 16).
    pub name: String,
    /// The type of Discord: 0 for a text channel, 5 for an announcement channel.
    pub kind: u8,
    /// The label of the choice: `<guild> \u{203a} <category> \u{203a} #<channel>`, or `<guild> \u{203a} #<channel>`
    /// for a loose channel (28.7 rule 17). The alert holds it for the page. Hune never uses it to send.
    pub label: String,
}

/// A category of a guild with at least one kept channel (28.7 rule 15).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Category {
    /// The id: 1 to 20 digits.
    pub id: String,
    /// The name, cleaned.
    pub name: String,
    /// The kept channels of the category, by `position` then id.
    pub channels: Vec<Channel>,
}

/// A guild of the bot (28.7 rule 15). A guild with no kept channel stays in the list: the page explains it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guild {
    /// The id: 1 to 20 digits.
    pub id: String,
    /// The name, cleaned.
    pub name: String,
    /// The count of the channels of the type 0 or 5 that the bot cannot use.
    pub hidden: usize,
    /// The kept channels with no category, by `position` then id.
    pub channels: Vec<Channel>,
    /// The categories with a kept channel, by `position` then id.
    pub categories: Vec<Category>,
}

impl Guild {
    /// The count of the kept channels of the guild.
    pub fn usable(&self) -> usize {
        self.channels.len() + self.categories.iter().map(|c| c.channels.len()).sum::<usize>()
    }
}

/// The answer of a discovery of a Discord bot (30.17).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Targets {
    /// The bot that Hune read.
    pub bot: Bot,
    /// `no_guilds` for a bot in no guild, `no_channel` when no guild holds a kept channel, else `None`.
    pub empty: Option<Empty>,
    /// The guilds, in the order of `GET /users/@me/guilds`.
    pub guilds: Vec<Guild>,
}

impl Targets {
    /// The count of the guilds: the member `groups` of the event `alert.channel.discovery_done` (26.19).
    #[allow(dead_code, reason = "The routes of the targets call this method")]
    pub fn groups(&self) -> usize {
        self.guilds.len()
    }

    /// The count of the kept channels: the member `targets` of the event `alert.channel.discovery_done` (26.19).
    #[allow(dead_code, reason = "The routes of the targets call this method")]
    pub fn targets(&self) -> usize {
        self.guilds.iter().map(Guild::usable).sum()
    }
}

/// The label of a choice (28.7 rule 17): each name is cut to [`LABEL_PART_MAX`] characters. The category is `None` for
/// a loose channel.
pub fn label(guild: &str, category: Option<&str>, channel: &str) -> String {
    let guild = cut_name(guild, LABEL_PART_MAX);
    let channel = cut_name(channel, LABEL_PART_MAX);
    match category {
        Some(c) => format!("{guild} \u{203a} {} \u{203a} #{channel}", cut_name(c, LABEL_PART_MAX)),
        None => format!("{guild} \u{203a} #{channel}"),
    }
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

    /// One `GET`. `path` starts with `/`; `query` is the text after `?`, or empty. The request has the `timeout` of the
    /// channel. A status that is not a success, a body that is not JSON and a body above the bound are failures (28.7
    /// rule 14).
    async fn get(&self, path: &str, query: &str) -> Result<Value, Failure> {
        let a = &*self.inner;
        let url =
            if query.is_empty() { format!("{}{path}", a.base_url) } else { format!("{}{path}?{query}", a.base_url) };
        let header = format!("Bot {}", a.token);
        let headers = [("authorization", header.as_str())];
        let call = discovery::Call {
            method: ::http::Method::GET,
            url: &url,
            headers: &headers,
            body: Vec::new(),
            tls: a.tls.as_ref(),
            timeout: a.timeout,
            response_max: a.response_max,
        };
        let (status, json) = discovery::call(call).await?;
        match status {
            200..=299 => json.ok_or(Failure::class(Class::Protocol)),
            status => Err(Failure::Failed {
                class: Class::Status,
                status: Some(status),
                remote_code: json.and_then(|v| int_code(v.get("code"), 1, 999_999)),
            }),
        }
    }
}

// ------------------------------------------------------------------ the readers of the answers

/// An id of Discord: 1 to 20 digits.
fn id_of(v: Option<&Value>) -> Result<String, Failure> {
    let text = protocol(v.and_then(Value::as_str))?;
    protocol(is_digits_id(text).then(|| text.to_owned()))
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

/// The order of two ids of Discord: the number order, as an id is a decimal number of at most 20 digits.
fn id_order(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.trim_start_matches('0'), b.trim_start_matches('0'));
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

/// The `position` of a channel: a whole number, or 0 when Discord gives none.
fn position_of(c: &Value) -> Result<i64, Failure> {
    match c.get("position") {
        None | Some(Value::Null) => Ok(0),
        Some(v) => protocol(v.as_i64()),
    }
}

/// A kept channel, with the keys of its order.
struct Kept {
    position: i64,
    parent: Option<String>,
    channel: Channel,
}

/// The order of the channels and of the categories: `position`, then the id as a number (28.7 rule 16).
fn by_position(a: (i64, &str), b: (i64, &str)) -> Ordering {
    a.0.cmp(&b.0).then_with(|| id_order(a.1, b.1))
}

/// What the reading of the channels of one guild gives, before the labels.
struct ChannelsRead {
    kept: Vec<Kept>,
    /// The categories of the guild: id, name and `position`.
    categories: Vec<(String, String, i64)>,
    hidden: usize,
}

/// The channels of one guild where the bot can send, and the count of the channels that it cannot use, from the three
/// answers of Discord.
fn read_channels(standing: &Standing, channels: &Value) -> Result<ChannelsRead, Failure> {
    let mut read = ChannelsRead { kept: Vec::new(), categories: Vec::new(), hidden: 0 };
    for c in array_of(channels)? {
        let kind = protocol(c.get("type").and_then(Value::as_u64))?;
        if kind == TYPE_CATEGORY {
            let id = id_of(c.get("id"))?;
            let name = protocol(c.get("name").and_then(Value::as_str))?;
            read.categories.push((id.clone(), name_or_id(name, &id), position_of(c)?));
            continue;
        }
        if kind != TYPE_TEXT && kind != TYPE_ANNOUNCEMENT {
            continue;
        }
        let id = id_of(c.get("id"))?;
        let overwrites = overwrites_of(c)?;
        if !can_send(standing, &overwrites) {
            read.hidden += 1;
            continue;
        }
        let name = protocol(c.get("name").and_then(Value::as_str))?;
        let parent = match c.get("parent_id") {
            None | Some(Value::Null) => None,
            Some(parent) => Some(id_of(Some(parent))?),
        };
        read.kept.push(Kept {
            position: position_of(c)?,
            parent,
            channel: Channel {
                name: name_or_id(name, &id),
                id,
                kind: if kind == TYPE_TEXT { 0 } else { 5 },
                label: String::new(),
            },
        });
    }
    Ok(read)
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

/// Builds the guild of the answer from the kept channels: the loose channels, then the categories that hold a kept
/// channel, each in the order of 28.7 rule 16, with the labels. A channel whose `parent_id` is no category of the guild
/// is loose.
fn build_guild(id: String, name: &str, read: ChannelsRead) -> Guild {
    let name = name_or_id(name, &id);
    let known: HashSet<&str> = read.categories.iter().map(|(id, _, _)| id.as_str()).collect();
    let mut loose: Vec<Kept> = Vec::new();
    let mut grouped: HashMap<String, Vec<Kept>> = HashMap::new();
    for k in read.kept {
        match k.parent.clone() {
            Some(p) if known.contains(p.as_str()) => grouped.entry(p).or_default().push(k),
            _ => loose.push(k),
        }
    }
    let finish = |mut list: Vec<Kept>, category: Option<&str>| -> Vec<Channel> {
        list.sort_by(|a, b| by_position((a.position, &a.channel.id), (b.position, &b.channel.id)));
        list.into_iter().map(|k| Channel { label: label(&name, category, &k.channel.name), ..k.channel }).collect()
    };
    let channels = finish(loose, None);
    let mut cats = read.categories;
    cats.sort_by(|a, b| by_position((a.2, &a.0), (b.2, &b.0)));
    let categories = cats
        .into_iter()
        .filter_map(|(cid, cname, _)| {
            let list = grouped.remove(&cid)?;
            Some(Category { channels: finish(list, Some(&cname)), id: cid, name: cname })
        })
        .collect();
    Guild { id, name, hidden: read.hidden, channels, categories }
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

/// Reads the guilds of the bot and the channels where it can send (28.7 rules 14 to 16). The guilds come in the order
/// of the list of Discord. A guild with no usable channel stays in the list.
pub(crate) async fn discover(api: &Api, limits: &Limits) -> Result<Targets, Failure> {
    within(limits.budget, discover_all(api, limits)).await
}

async fn discover_all(api: &Api, limits: &Limits) -> Result<Targets, Failure> {
    let me = api.get("/users/@me", "").await?;
    let bot_id = id_of(me.get("id"))?;
    let bot_name = protocol(me.get("username").and_then(Value::as_str))?;
    let bot = Bot { name: name_or_id(bot_name, &bot_id), id: bot_id };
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
    // A guild that appears two times in the list counts one time.
    let mut seen = HashSet::new();
    listed.retain(|g| seen.insert(g.0.clone()));
    // Each guild: three requests. At most `PARALLEL` guilds run at one time. The drop of the set stops the rest when
    // one guild fails.
    let order: HashMap<String, usize> = listed.iter().enumerate().map(|(i, g)| (g.0.clone(), i)).collect();
    let mut pending = listed.into_iter();
    let mut set: JoinSet<Result<GuildRead, Failure>> = JoinSet::new();
    let mut read = Vec::new();
    loop {
        while set.len() < PARALLEL {
            let Some((id, name, owner)) = pending.next() else { break };
            let (api, bot) = (api.clone(), bot.id.clone());
            set.spawn(async move { read_guild(&api, &bot, &id, &name, owner).await });
        }
        let Some(done) = set.join_next().await else { break };
        match done {
            Ok(Ok(g)) => read.push(g),
            Ok(Err(f)) => return Err(f),
            Err(_) => return Err(Failure::class(Class::Protocol)),
        }
    }
    // The guilds come in the order of the list of Discord, so the count of `limits.channels` does not depend on the
    // order in which the requests ended.
    read.sort_by_key(|g| order.get(&g.id).copied().unwrap_or(usize::MAX));
    let mut counted = 0usize;
    let mut guilds = Vec::new();
    for g in read {
        let channels = read_channels(&g.standing, &g.channels)?;
        let guild = build_guild(g.id, &g.name, channels);
        // A category counts when it holds a kept channel, and each channel counts (26.2).
        counted += guild.usable() + guild.categories.len();
        if counted > limits.channels {
            return Err(Failure::TooLarge);
        }
        guilds.push(guild);
    }
    let empty = if guilds.is_empty() {
        Some(Empty::NoGuilds)
    } else if guilds.iter().all(|g| g.usable() == 0) {
        Some(Empty::NoChannel)
    } else {
        None
    };
    Ok(Targets { bot, empty, guilds })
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

    fn kept(id: &str, position: i64, parent: Option<&str>) -> Kept {
        Kept {
            position,
            parent: parent.map(str::to_owned),
            channel: Channel { id: id.to_owned(), name: format!("c{id}"), kind: 0, label: String::new() },
        }
    }

    /// 28.7 rule 16: the ids compare as numbers, and the channels and the categories sort by `position` then id.
    #[test]
    fn the_order_follows_the_positions_and_the_ids_as_numbers() {
        assert_eq!(id_order("99", "100"), Ordering::Less);
        assert_eq!(id_order("0100", "99"), Ordering::Greater);
        assert_eq!(id_order("7", "7"), Ordering::Equal);
        let read = ChannelsRead {
            kept: vec![
                kept("5", 0, Some("30")),
                kept("100", 1, Some("20")),
                kept("99", 1, Some("20")),
                kept("8", 7, None),
                kept("6", 7, None),
                kept("4", 0, Some("20")),
                kept("9", 0, Some("10")),
                // A parent that is no category of the guild: the channel is loose.
                kept("3", 9, Some("777")),
            ],
            categories: vec![
                ("30".to_owned(), "C30".to_owned(), 2),
                ("20".to_owned(), "C20".to_owned(), 1),
                ("10".to_owned(), "C10".to_owned(), 1),
                ("40".to_owned(), "Empty".to_owned(), 0),
            ],
            hidden: 2,
        };
        let g = build_guild("1".to_owned(), "Guild", read);
        let ids = |l: &[Channel]| l.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
        // The loose channels first (position 7: 6 and 8; position 9: 3), then the categories 10 and 20 (same position,
        // the id breaks the tie), then 30. The category 40 holds no kept channel: it is absent.
        assert_eq!(ids(&g.channels), ["6", "8", "3"]);
        let cats: Vec<(&str, Vec<String>)> = g.categories.iter().map(|c| (c.id.as_str(), ids(&c.channels))).collect();
        assert_eq!(
            cats,
            [
                ("10", vec!["9".to_owned()]),
                ("20", vec!["4".into(), "99".into(), "100".into()]),
                ("30", vec!["5".into()])
            ]
        );
        assert_eq!((g.hidden, g.usable()), (2, 8));
        assert_eq!(g.channels[0].label, "Guild \u{203a} #c6");
        assert_eq!(g.categories[0].channels[0].label, "Guild \u{203a} C10 \u{203a} #c9");
    }

    #[test]
    fn a_label_cuts_each_name_to_30_characters() {
        assert_eq!(label("Ops", None, "alerts"), "Ops \u{203a} #alerts");
        assert_eq!(label("Ops", Some("Inc"), "alerts"), "Ops \u{203a} Inc \u{203a} #alerts");
        let long = "x".repeat(60);
        let l = label(&long, Some(&long), &long);
        // 3 names of 30 characters, the two separators with their spaces, and the `#`: 97 at most (28.7 rule 17).
        assert_eq!(l.chars().count(), 30 * 3 + 6 + 1);
        assert_eq!(l.chars().filter(|c| *c == '\u{2026}').count(), 3);
    }

    #[test]
    fn the_debug_text_of_the_api_hides_the_token() {
        let api = Api::new("https://example.org/api/v10", "SECRET-TOKEN", None, Duration::from_secs(1), 10);
        assert!(!format!("{api:?}").contains("SECRET"));
    }
}
