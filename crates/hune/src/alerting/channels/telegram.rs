// SPDX-License-Identifier: MIT OR Apache-2.0
//! The discovery of the Telegram chats that a bot can use, and the find of one chat (28.6 rules 11 to 18).
//!
//! The list reads `getMe`, then `getUpdates` and, for each chat that is not a private chat, `getChatMember` (at most 4
//! requests at one time). It reads `getUpdates` with no `offset`, so it never confirms an update, and it reads the
//! oldest 100 updates only. The chats of these updates are the chats that wrote to the bot, or that added it, in the
//! last [`UPDATES_WINDOW`](super::discovery::UPDATES_WINDOW). The answer is one list in the order of the title, then the
//! id (28.6 rule 16). Hune sends no `message_thread_id`, so the list shows no forum topic (28.6 rule 17).
//!
//! The find reads one chat by `@name` or by id with `getChat`, then `getChatMember` (28.6 rule 14).
//!
//! The token is in the URL path (28.6 rule 7). Hune builds each failure from the class, the status and the remote code
//! only. The text of an error of the HTTP client and the member `description` of Telegram never leave this module, so no
//! answer, log line, event or span holds the token (28.6 rule 18, T178).

use super::discovery::{
    self, Bot, Empty, Failure, LABEL_PART_MAX, LABEL_TITLE_MAX, Limits, PARALLEL, UPDATES_LIMIT, clean_name, cut_name,
    protocol, within,
};
use super::{Class, is_chat_id};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;
use tokio::task::JoinSet;
use tokio_rustls::TlsConnector;

/// The update types that the list reads (28.6 rule 11).
const ALLOWED_UPDATES: [&str; 5] =
    ["message", "edited_message", "channel_post", "edited_channel_post", "my_chat_member"];

/// The right of the bot in a chat: `can_post` and `reason` (28.6 rule 15).
type Right = (bool, Option<Reason>);

/// The type of a chat (28.6 rule 13).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatType {
    /// A chat with one person.
    Private,
    /// A group.
    Group,
    /// A supergroup.
    Supergroup,
    /// A channel.
    Channel,
}

impl ChatType {
    /// The word of the member `type` of the answer (30.17).
    pub fn as_str(self) -> &'static str {
        match self {
            ChatType::Private => "private",
            ChatType::Group => "group",
            ChatType::Supergroup => "supergroup",
            ChatType::Channel => "channel",
        }
    }

    fn parse(text: &str) -> Option<ChatType> {
        match text {
            "private" => Some(ChatType::Private),
            "group" => Some(ChatType::Group),
            "supergroup" => Some(ChatType::Supergroup),
            "channel" => Some(ChatType::Channel),
            _ => None,
        }
    }
}

/// Why the bot cannot post in a chat (28.6 rule 15).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The bot is a member of a channel, or an administrator of a channel with no `can_post_messages`.
    NoPostRight,
    /// The bot is restricted with no `can_send_messages`.
    Restricted,
    /// The bot left the chat, or Telegram removed it.
    NotMember,
}

impl Reason {
    /// The word of the member `reason` of the answer (30.17).
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::NoPostRight => "no_post_right",
            Reason::Restricted => "restricted",
            Reason::NotMember => "not_member",
        }
    }
}

/// A chat of the answer (28.6 rule 16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chat {
    /// The id, as a text of the form `^-?[0-9]{1,20}$`.
    pub id: String,
    /// The title, cleaned: no control character, at most 100 characters, the id for an empty title.
    pub title: String,
    /// The public name without the `@`, when it matches `^[A-Za-z][A-Za-z0-9_]{4,31}$`, else `None`.
    pub username: Option<String>,
    /// The type.
    pub kind: ChatType,
    /// True when the bot can post in the chat.
    pub can_post: bool,
    /// Why the bot cannot post, or `None` when it can.
    pub reason: Option<Reason>,
    /// The label of the choice: `<label of the bot> \u{203a} <title>`. Hune never uses it to send.
    pub label: String,
}

/// The answer of a discovery of a Telegram bot (30.17).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Targets {
    /// The bot that Hune read.
    pub bot: Bot,
    /// `no_updates` when the list holds no chat, else `None`.
    pub empty: Option<Empty>,
    /// True when the read returned 100 updates: older chats of the window can be absent (28.6 rule 12).
    pub partial: bool,
    /// The chats, in the byte order of the title, then the id.
    pub chats: Vec<Chat>,
}

impl Targets {
    /// The member `groups` of the event `alert.channel.discovery_done` (26.19): 0, because a Telegram list has no
    /// group.
    pub fn groups(&self) -> usize {
        0
    }

    /// The count of the chats: the member `targets` of the event `alert.channel.discovery_done` (26.19).
    pub fn targets(&self) -> usize {
        self.chats.len()
    }
}

/// The text of a find: `@name` of 5 to 32 characters, or an id (28.6 rule 14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindQuery(String);

impl FindQuery {
    /// Reads the text. `^@[A-Za-z][A-Za-z0-9_]{4,31}$` or `^-?[0-9]{1,20}$`. Another text gives `None`: the route
    /// answers `400 bad_request`.
    pub fn parse(text: &str) -> Option<FindQuery> {
        let name = text.strip_prefix('@').is_some_and(is_username);
        (name || is_chat_id(text)).then(|| FindQuery(text.to_owned()))
    }

    /// The text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Why a find gave no chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FindFailure {
    /// Telegram has no chat for the text, or the bot cannot read it: `400` or `403` of `getChat` (28.6 rule 14). The
    /// route answers `404 chat_not_found`.
    NotFound,
    /// Another failure of the read.
    Failed(Failure),
}

impl From<Failure> for FindFailure {
    fn from(f: Failure) -> FindFailure {
        FindFailure::Failed(f)
    }
}

/// `^[A-Za-z][A-Za-z0-9_]{4,31}$`: the public name of a chat, without the `@`.
fn is_username(name: &str) -> bool {
    let mut bytes = name.bytes();
    (5..=32).contains(&name.len())
        && bytes.next().is_some_and(|b| b.is_ascii_alphabetic())
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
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

/// Why a method gave no result.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Refusal {
    /// A failure of the request, a `429`, a body above the bound, or a body that has not the form of the Bot API.
    Failure(Failure),
    /// Telegram refused the call: the HTTP status, or the member `error_code` of an answer `200` with `"ok": false`.
    Code {
        /// The code.
        code: u16,
        /// True for an answer `200` with `"ok": false` (the class `rejected`).
        rejected: bool,
    },
}

impl Refusal {
    /// The failure of the discovery for a refusal that has no special meaning.
    fn into_failure(self) -> Failure {
        match self {
            Refusal::Failure(f) => f,
            Refusal::Code { code, rejected: true } => {
                Failure::Failed { class: Class::Rejected, status: Some(200), remote_code: Some(code.to_string()) }
            }
            Refusal::Code { code, rejected: false } => {
                Failure::Failed { class: Class::Status, status: Some(code), remote_code: None }
            }
        }
    }

    fn code(&self) -> Option<u16> {
        match self {
            Refusal::Code { code, .. } => Some(*code),
            Refusal::Failure(_) => None,
        }
    }
}

impl From<Failure> for Refusal {
    fn from(f: Failure) -> Refusal {
        Refusal::Failure(f)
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

    /// One call of a method of the Bot API: `POST <base_url>/bot<token>/<method>` with a JSON body, and the member
    /// `result` of the answer.
    async fn method(&self, name: &str, body: &Value) -> Result<Value, Refusal> {
        let a = &*self.inner;
        let url = format!("{}/bot{}/{name}", a.base_url, a.token);
        let call = discovery::Call {
            method: ::http::Method::POST,
            url: &url,
            headers: &[],
            body: body.to_string().into_bytes(),
            tls: a.tls.as_ref(),
            timeout: a.timeout,
            response_max: a.response_max,
        };
        let (status, json) = discovery::call(call).await?;
        if status != 200 {
            return Err(Refusal::Code { code: status, rejected: false });
        }
        let json = json.ok_or(Failure::class(Class::Protocol))?;
        match json.get("ok").and_then(Value::as_bool) {
            Some(true) => json.get("result").cloned().ok_or_else(|| Failure::class(Class::Protocol).into()),
            Some(false) => {
                let code = json.get("error_code").and_then(Value::as_u64).and_then(|c| u16::try_from(c).ok());
                match code.filter(|c| (100..=599).contains(c)) {
                    Some(code) => Err(Refusal::Code { code, rejected: true }),
                    None => Err(Failure::class(Class::Protocol).into()),
                }
            }
            None => Err(Failure::class(Class::Protocol).into()),
        }
    }

    /// `getMe`: the id and the user name of the bot.
    async fn me(&self) -> Result<Bot, Refusal> {
        let result = self.method("getMe", &json!({})).await?;
        let id = protocol(result.get("id").and_then(Value::as_i64).filter(|id| *id > 0))?.to_string();
        let name = protocol(result.get("username").and_then(Value::as_str))?;
        Ok(Bot { name: clean_name(name).unwrap_or_else(|| id.clone()), id })
    }
}

// ------------------------------------------------------------------ the readers of the answers

/// The chat of an object `chat` of an update, or of the answer of `getChat`: its id and its facts, before the right of
/// the bot.
#[derive(Clone)]
struct Facts {
    id: i64,
    kind: ChatType,
    title: String,
    username: Option<String>,
}

/// The title of a chat (28.6 rule 16). A `private` chat has `first_name`, a space and `last_name`, or `@username`, or the
/// id. Another chat has `title`, or the id. The title has no control character and at most 100 characters.
fn title_of(chat: &Value, kind: ChatType, id: &str) -> String {
    let text = |key: &str| chat.get(key).and_then(Value::as_str).map(str::to_owned);
    let raw = if kind == ChatType::Private {
        match (text("first_name"), text("last_name"), text("username")) {
            (Some(first), Some(last), _) => Some(format!("{first} {last}")),
            (Some(first), None, _) => Some(first),
            (None, _, Some(user)) => Some(format!("@{user}")),
            (None, _, None) => None,
        }
    } else {
        text("title")
    };
    raw.and_then(|t| clean_name(&t)).unwrap_or_else(|| id.to_owned())
}

fn facts_of(chat: &Value) -> Result<Facts, Failure> {
    let id = protocol(chat.get("id").and_then(Value::as_i64))?;
    let kind = protocol(chat.get("type").and_then(Value::as_str).and_then(ChatType::parse))?;
    let id_text = id.to_string();
    let username = chat.get("username").and_then(Value::as_str).filter(|u| is_username(u)).map(str::to_owned);
    Ok(Facts { id, kind, title: title_of(chat, kind, &id_text), username })
}

/// The right of the bot in a chat (28.6 rule 15) from the answer of `getChatMember`.
fn right_of(kind: ChatType, member: &Value) -> Result<Right, Failure> {
    let status = protocol(member.get("status").and_then(Value::as_str))?;
    let flag = |key: &str| member.get(key).and_then(Value::as_bool) == Some(true);
    let channel = kind == ChatType::Channel;
    Ok(match status {
        "creator" => (true, None),
        "administrator" if channel && !flag("can_post_messages") => (false, Some(Reason::NoPostRight)),
        "administrator" => (true, None),
        "member" if channel => (false, Some(Reason::NoPostRight)),
        "member" => (true, None),
        "restricted" if flag("can_send_messages") => (true, None),
        "restricted" => (false, Some(Reason::Restricted)),
        "left" | "kicked" => (false, Some(Reason::NotMember)),
        _ => return Err(Failure::class(Class::Protocol)),
    })
}

/// The chat of the answer, with the right of the bot.
fn chat_of(facts: Facts, bot_label: &str, right: Right) -> Chat {
    let id = facts.id.to_string();
    let label = format!("{} \u{203a} {}", cut_name(bot_label, LABEL_PART_MAX), cut_name(&facts.title, LABEL_TITLE_MAX));
    Chat {
        id,
        title: facts.title,
        username: facts.username,
        kind: facts.kind,
        can_post: right.0,
        reason: right.1,
        label,
    }
}

/// The right of the bot in one chat. A `private` chat is sendable: a person started it. For another chat, `getChatMember`
/// answers. A `400` or a `403` of Telegram means that the bot has no place in the chat: it is `not_member` (28.6 rule
/// 15). Another refusal fails the read.
async fn right_in(api: &Api, bot: &str, facts: &Facts) -> Result<Right, Failure> {
    if facts.kind == ChatType::Private {
        return Ok((true, None));
    }
    let body = json!({ "chat_id": facts.id, "user_id": bot.parse::<i64>().unwrap_or(0) });
    match api.method("getChatMember", &body).await {
        Ok(member) => right_of(facts.kind, &member),
        Err(r) if matches!(r.code(), Some(400 | 403)) => Ok((false, Some(Reason::NotMember))),
        Err(r) => Err(r.into_failure()),
    }
}

// ------------------------------------------------------------------ the list

/// Reads the chats of a bot (28.6 rules 11 to 16). `bot_label` is the label of the block, for the label of each choice.
pub(crate) async fn discover(api: &Api, bot_label: &str, limits: &Limits) -> Result<Targets, Failure> {
    within(limits.budget, discover_all(api, bot_label, limits)).await
}

async fn discover_all(api: &Api, bot_label: &str, limits: &Limits) -> Result<Targets, Failure> {
    let bot = api.me().await.map_err(Refusal::into_failure)?;
    let request = json!({ "limit": UPDATES_LIMIT, "timeout": 0, "allowed_updates": ALLOWED_UPDATES });
    let updates = match api.method("getUpdates", &request).await {
        Ok(v) => v,
        // The bot has a webhook, or another reader runs `getUpdates` (28.6 rule 13).
        Err(r) if r.code() == Some(409) => return Err(Failure::UpdatesUnavailable),
        Err(r) => return Err(r.into_failure()),
    };
    let updates = protocol(updates.as_array())?;
    if updates.len() > UPDATES_LIMIT {
        return Err(Failure::class(Class::Protocol));
    }
    let partial = updates.len() == UPDATES_LIMIT;
    // The chats of the updates, unique by id.
    let mut seen = HashSet::new();
    let mut chats: Vec<Facts> = Vec::new();
    for update in updates {
        protocol(update.is_object().then_some(()))?;
        for key in ALLOWED_UPDATES {
            let Some(chat) = update.get(key).and_then(|u| u.get("chat")) else { continue };
            let facts = facts_of(chat)?;
            if seen.insert(facts.id) {
                chats.push(facts);
                if chats.len() > limits.chats {
                    return Err(Failure::TooLarge);
                }
            }
        }
    }
    // The right of the bot in each chat, at most `PARALLEL` requests at one time.
    let mut set: JoinSet<(usize, Result<Right, Failure>)> = JoinSet::new();
    let mut rights: Vec<Option<Right>> = vec![None; chats.len()];
    let mut next = 0usize;
    loop {
        while set.len() < PARALLEL && next < chats.len() {
            let (api, bot, facts, index) = (api.clone(), bot.id.clone(), chats[next].clone(), next);
            set.spawn(async move { (index, right_in(&api, &bot, &facts).await) });
            next += 1;
        }
        let Some(done) = set.join_next().await else { break };
        match done {
            Ok((index, Ok(right))) => rights[index] = Some(right),
            Ok((_, Err(f))) => return Err(f),
            Err(_) => return Err(Failure::class(Class::Protocol)),
        }
    }
    let mut list: Vec<Chat> = Vec::new();
    for (facts, right) in chats.into_iter().zip(rights) {
        list.push(chat_of(facts, bot_label, right.ok_or(Failure::class(Class::Protocol))?));
    }
    // The byte order of the title, then the id (28.6 rule 16).
    list.sort_by(|a, b| a.title.as_bytes().cmp(b.title.as_bytes()).then_with(|| a.id.cmp(&b.id)));
    let empty = list.is_empty().then_some(Empty::NoUpdates);
    Ok(Targets { bot, empty, partial, chats: list })
}

// ------------------------------------------------------------------ the find

/// Finds one chat (28.6 rule 14): `getChat`, then, for a chat that is not private, `getMe` and `getChatMember`. A `400`
/// or a `403` of `getChat` is [`FindFailure::NotFound`].
pub(crate) async fn find(api: &Api, bot_label: &str, query: &FindQuery, limits: &Limits) -> Result<Chat, FindFailure> {
    within(limits.budget, async {
        let text = query.as_str();
        // A numeric text goes as a number when it fits. The value of an id of 20 digits goes as a text.
        let chat_id = match text.parse::<i64>() {
            Ok(n) => json!(n),
            Err(_) => json!(text),
        };
        let found = match api.method("getChat", &json!({ "chat_id": chat_id })).await {
            Ok(v) => v,
            Err(r) if matches!(r.code(), Some(400 | 403)) => return Ok(Err(FindFailure::NotFound)),
            Err(r) => return Err(r.into_failure()),
        };
        let facts = facts_of(&found)?;
        let right = if facts.kind == ChatType::Private {
            (true, None)
        } else {
            let bot = api.me().await.map_err(Refusal::into_failure)?;
            right_in(api, &bot.id, &facts).await?
        };
        Ok(Ok(chat_of(facts, bot_label, right)))
    })
    .await?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_find_accepts_a_name_or_an_id_only() {
        for good in ["@shop_alerts", "@abcde", "-1001234567890", "42", "12345678901234567890", "-1"] {
            assert!(FindQuery::parse(good).is_some(), "{good}");
        }
        for bad in [
            "",
            "@",
            "@abcd",
            "@1abcde",
            "@ab cde",
            "shop",
            "--1",
            "1.5",
            "123456789012345678901",
            "@é1234",
            &format!("@a{}", "b".repeat(32)),
        ] {
            assert!(FindQuery::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn the_right_of_the_bot_follows_the_rules_of_28_6_rule_15() {
        let right = |kind, member: Value| right_of(kind, &member).unwrap();
        use ChatType::*;
        assert_eq!(right(Supergroup, json!({"status": "creator"})), (true, None));
        assert_eq!(right(Channel, json!({"status": "creator"})), (true, None));
        assert_eq!(right(Group, json!({"status": "administrator"})), (true, None));
        assert_eq!(right(Channel, json!({"status": "administrator", "can_post_messages": true})), (true, None));
        for member in
            [json!({"status": "administrator"}), json!({"status": "administrator", "can_post_messages": false})]
        {
            assert_eq!(right(Channel, member), (false, Some(Reason::NoPostRight)));
        }
        assert_eq!(right(Group, json!({"status": "member"})), (true, None));
        assert_eq!(right(Supergroup, json!({"status": "member"})), (true, None));
        assert_eq!(right(Channel, json!({"status": "member"})), (false, Some(Reason::NoPostRight)));
        assert_eq!(right(Supergroup, json!({"status": "restricted", "can_send_messages": true})), (true, None));
        assert_eq!(
            right(Supergroup, json!({"status": "restricted", "can_send_messages": false})),
            (false, Some(Reason::Restricted))
        );
        assert_eq!(right(Supergroup, json!({"status": "restricted"})), (false, Some(Reason::Restricted)));
        for status in ["left", "kicked"] {
            assert_eq!(right(Group, json!({ "status": status })), (false, Some(Reason::NotMember)));
        }
        assert!(right_of(Group, &json!({"status": "wizard"})).is_err());
        assert!(right_of(Group, &json!({})).is_err());
    }

    #[test]
    fn the_title_of_a_chat_follows_28_6_rule_16() {
        let t = |chat: Value, kind| title_of(&chat, kind, "77");
        assert_eq!(t(json!({"first_name": "Ana", "last_name": "Diaz"}), ChatType::Private), "Ana Diaz");
        assert_eq!(t(json!({"first_name": "Ana"}), ChatType::Private), "Ana");
        assert_eq!(t(json!({"username": "ana_d"}), ChatType::Private), "@ana_d");
        assert_eq!(t(json!({}), ChatType::Private), "77");
        assert_eq!(t(json!({"title": "Ops\u{0} on\ncall"}), ChatType::Supergroup), "Ops oncall");
        assert_eq!(t(json!({"title": "\u{0}"}), ChatType::Group), "77");
        assert_eq!(t(json!({}), ChatType::Channel), "77");
        assert_eq!(t(json!({"title": "x".repeat(150)}), ChatType::Channel).chars().count(), 100);
        // A title of a group is never taken from the name of a person.
        assert_eq!(t(json!({"first_name": "Ana"}), ChatType::Group), "77");
    }

    #[test]
    fn the_public_name_of_a_chat_has_the_form_of_telegram() {
        let facts =
            |username: Value| facts_of(&json!({"id": -5, "type": "channel", "title": "T", "username": username}));
        assert_eq!(facts(json!("acme_status")).unwrap().username.as_deref(), Some("acme_status"));
        assert_eq!(facts(json!("abc")).unwrap().username, None);
        assert_eq!(facts(json!("1abcde")).unwrap().username, None);
        assert_eq!(facts(json!(5)).unwrap().username, None);
        assert!(facts_of(&json!({"id": "1", "type": "channel"})).is_err());
        assert!(facts_of(&json!({"id": 1, "type": "bot"})).is_err());
    }

    #[test]
    fn a_label_cuts_the_bot_and_the_title() {
        let facts = Facts { id: 5, kind: ChatType::Group, title: "t".repeat(70), username: None };
        let chat = chat_of(facts, &"b".repeat(40), (true, None));
        let (bot, title) = chat.label.split_once(" \u{203a} ").unwrap();
        assert_eq!((bot.chars().count(), title.chars().count()), (30, 60));
        assert!(bot.ends_with('\u{2026}') && title.ends_with('\u{2026}'));
        assert_eq!(chat.id, "5");
    }

    #[test]
    fn the_debug_text_of_the_api_hides_the_token() {
        let api = Api::new("https://example.org", "SECRET-TOKEN", None, Duration::from_secs(1), 10);
        assert!(!format!("{api:?}").contains("SECRET"));
    }

    #[test]
    fn an_id_of_20_digits_is_not_a_telegram_number() {
        assert!(discovery::is_digits_id("12345678901234567890"));
        assert!("12345678901234567890".parse::<i64>().is_err());
    }
}
