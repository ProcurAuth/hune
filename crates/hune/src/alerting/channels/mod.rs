// SPDX-License-Identifier: MIT OR Apache-2.0
//! The clients of the channel types (28.4 to 28.8) and the classes of an attempt (28.9).
//!
//! - [`discovery`]: the bounds, the failures and the names that the discovery of the two bots shares (28.6, 28.7).
//! - [`discord`]: the discovery of the Discord channels that a bot can use (28.7).
//! - [`telegram`]: the discovery of the Telegram chats that a bot can use, and the find of one chat (28.6).
//! - [`http`]: one request of the types `portal`, `webhook`, `telegram` and `discord`, with TLS or, for `portal` and
//!   `webhook` with an `http` URL, with no TLS layer (28.2 rules 4 and 11).
//! - [`smtp`]: the SMTP client of the type `email` (28.8).
//!
//! A [`Client`] sends one frozen text and gives an [`Attempt`]: the success or the class of the failure, the HTTP
//! status or the SMTP reply, the remote code of a closed form and, for `portal`, `targets`. No log line, no event and
//! no error text of this module holds a URL, a token, a header value, a password or a message text (28.2 rule 10).

pub(crate) mod discord;
#[allow(dead_code, reason = "The routes of the targets and the dispatcher call these items")]
pub(crate) mod discovery;
pub(crate) mod http;
pub(crate) mod smtp;
#[allow(dead_code, reason = "The routes of the targets call the discovery and the find")]
pub(crate) mod telegram;

use crate::config::{AlertingEnabled, ChannelConfig, ChannelKind, DiscordTarget, PortalRecipient};
use hune_core::alert::message::{
    ChannelType, PortalTarget, discord_body, email_message_with, portal_body, telegram_body, units,
};
use hune_core::document::TextEnum;
use hune_core::time::UtcMillis;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;
use tokio_rustls::TlsConnector;

/// `CHANNEL_RESPONSE_MAX`: the most bytes that Hune reads from the answer of a channel (26.2, 28.2 rule 7), and from
/// one SMTP reply (28.8 rule 3).
pub const CHANNEL_RESPONSE_MAX: usize = 65_536;

/// The class of a failed attempt (28.9 rule 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// The name does not resolve.
    Dns,
    /// The connection fails.
    Connect,
    /// The handshake or the check of the certificate fails, or the SMTP server offers no `STARTTLS`.
    Tls,
    /// The deadline `timeout` of the channel ends.
    Timeout,
    /// The answer is not HTTP or SMTP, a body has not the form of the type, or the answer is too long.
    Protocol,
    /// An HTTP status that is not a success of the type.
    Status,
    /// `telegram` answers `200` with `"ok": false`.
    Rejected,
    /// An SMTP reply `4xx` or `5xx`.
    Smtp,
    /// The pair has no destination: the block is a bot with no lock, and the row has no `dest`. Hune makes no
    /// request (28.9).
    UnknownChannel,
    /// The text is above the limit of the type (28.3 rule 31). Hune makes no request.
    TextTooLong,
    /// The remote service refuses the destination: Discord (28.7 rule 11) or Telegram (28.6 rule 19).
    DestinationGone,
}

impl Class {
    /// The text of the class: the `detail` of a `failed` row and the field `class` of `notification.failed`.
    pub fn as_str(self) -> &'static str {
        match self {
            Class::Dns => "dns",
            Class::Connect => "connect",
            Class::Tls => "tls",
            Class::Timeout => "timeout",
            Class::Protocol => "protocol",
            Class::Status => "status",
            Class::Rejected => "rejected",
            Class::Smtp => "smtp",
            Class::UnknownChannel => "unknown_channel",
            Class::TextTooLong => "text_too_long",
            Class::DestinationGone => "destination_gone",
        }
    }
}

/// A failed attempt: its class, and whether 28.9 rules 1 and 2 try it again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Failure {
    /// The class.
    pub class: Class,
    /// `true` when Hune tries the row again.
    pub retry: bool,
}

/// The result of one attempt (28.9 rules 1, 2, 6 and 7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
    /// `None` for a success.
    pub failure: Option<Failure>,
    /// The HTTP status or the SMTP reply, or `None` with no answer.
    pub status: Option<u16>,
    /// The remote code of the closed form of 28.9 rule 7, or `None`.
    pub remote_code: Option<String>,
    /// The phones of the answer `201` of a portal (28.4 rule 8).
    pub targets: Option<u32>,
}

impl Attempt {
    fn sent(status: u16) -> Attempt {
        Attempt { failure: None, status: Some(status), remote_code: None, targets: None }
    }

    fn failed(class: Class, retry: bool, status: Option<u16>, remote_code: Option<String>) -> Attempt {
        Attempt { failure: Some(Failure { class, retry }), status, remote_code, targets: None }
    }

    /// A destination that the remote service refuses (28.9): final. The attempt keeps no status, no remote code and no
    /// part of the answer, so the delivery text is `destination_gone, 1 attempt: final` (28.9 rule 8).
    pub fn gone() -> Attempt {
        Attempt::failed(Class::DestinationGone, false, None, None)
    }

    /// A failure with no answer: each such class is tried again (28.9 rule 1).
    pub fn no_answer(class: Class) -> Attempt {
        Attempt::failed(class, true, None, None)
    }
}

/// The message of one attempt: the frozen text, the key of a resend and the time of the first attempt.
#[derive(Debug, Clone, Copy)]
pub struct Outgoing<'a> {
    /// The frozen text of the row (28.3 rule 2), or of the test (28.10).
    pub text: &'a str,
    /// `hune-<row id>`, or `hune-test-<uuid>` for a test (28.4 rule 7, 28.10 rule 6): the header `Idempotency-Key`,
    /// and the part of `Message-ID` before its `@`.
    pub key: &'a str,
    /// The time `at:` of the text: the header `Date` of an email (28.8 rule 5).
    pub at: UtcMillis,
    /// `dest` of the row (26.3b): the id of the Discord channel or of the Telegram chat for a bot with no lock (28.6
    /// rule 10, 28.7 rule 10). The lock of the file wins over it. `None` for each other channel, and for a row with
    /// no `dest`.
    pub destination: Option<&'a str>,
}

/// The client of one channel.
pub struct Client {
    config: ChannelConfig,
    ty: ChannelType,
    tls: Option<TlsConnector>,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client").field("name", &self.config.name).field("type", &self.ty.as_str()).finish()
    }
}

/// The type of the block of a channel.
pub fn channel_type(kind: &ChannelKind) -> ChannelType {
    match kind {
        ChannelKind::Portal { .. } => ChannelType::Portal,
        ChannelKind::Webhook { .. } => ChannelType::Webhook,
        ChannelKind::Telegram { .. } => ChannelType::Telegram,
        ChannelKind::Discord { .. } => ChannelType::Discord,
        ChannelKind::Email { .. } => ChannelType::Email,
    }
}

/// Tells if the channel is a channel with TLS (28.2 rule 2).
fn uses_tls(kind: &ChannelKind) -> bool {
    match kind {
        ChannelKind::Portal { plain_http, .. } | ChannelKind::Webhook { plain_http, .. } => !plain_http,
        ChannelKind::Telegram { .. } | ChannelKind::Discord { .. } | ChannelKind::Email { .. } => true,
    }
}

/// The value of the header `User-Agent` (28.2 rule 9).
pub fn user_agent() -> String {
    format!("hune/{}", crate::server::build_info::VERSION)
}

/// The clients of the channels of the configuration, by name.
#[derive(Debug, Default)]
pub struct Channels {
    clients: BTreeMap<String, Arc<Client>>,
}

impl Channels {
    /// Makes the client of each block `channel`. The channels with TLS share one client configuration with the roots
    /// of `alerting.ca_file` (28.2 rule 2). A channel with an `http` URL builds no TLS configuration.
    pub fn new(keys: &AlertingEnabled) -> Result<Channels, String> {
        let needs_tls = keys.channels.iter().any(|c| uses_tls(&c.kind));
        let connector = match (needs_tls, keys.ca_pem.as_deref()) {
            (true, Some(pem)) => Some(TlsConnector::from(http::tls_config(pem)?)),
            (true, None) => return Err("alerting.ca_file: a channel with TLS needs the CA file".to_owned()),
            (false, _) => None,
        };
        let clients = keys
            .channels
            .iter()
            .map(|c| {
                let tls = if uses_tls(&c.kind) { connector.clone() } else { None };
                (c.name.clone(), Arc::new(Client { config: c.clone(), ty: channel_type(&c.kind), tls }))
            })
            .collect();
        Ok(Channels { clients })
    }

    /// The client of a channel, or `None` when the configuration has no block of this name.
    pub fn get(&self, name: &str) -> Option<Arc<Client>> {
        self.clients.get(name).cloned()
    }
}

impl Client {
    /// The type of the channel.
    pub fn channel_type(&self) -> ChannelType {
        self.ty
    }

    /// True for a bot with no lock: a block of the type `telegram` with no `chat_id`, or of the type `discord` with
    /// the bot form and no `channel_id` (28.1 rule 1). The destination of a send is then `dest` of the row.
    #[allow(dead_code, reason = "The engine calls this method")]
    pub fn is_bot(&self) -> bool {
        matches!(
            &self.config.kind,
            ChannelKind::Telegram { chat_id: None, .. }
                | ChannelKind::Discord { target: DiscordTarget::Bot { channel_id: None, .. } }
        )
    }

    /// True for a block of the type `telegram` with `chat_id`, or of the type `discord` with the bot form and
    /// `channel_id`: the lock of the operator (28.1 rule 3). An alert cannot choose another target for it.
    #[allow(dead_code, reason = "The routes of the targets and the engine call this method")]
    pub fn is_locked(&self) -> bool {
        matches!(
            &self.config.kind,
            ChannelKind::Telegram { chat_id: Some(_), .. }
                | ChannelKind::Discord { target: DiscordTarget::Bot { channel_id: Some(_), .. } }
        )
    }

    /// Tells if a row to this channel with `dest` equal to `dest` can send: the lock exists, or `dest` has the form
    /// of the type (28.6 rule 10, 28.7 rule 10). A channel with no bot form needs no destination.
    #[allow(dead_code, reason = "The routes of the targets and the engine call this method")]
    pub fn has_destination(&self, dest: Option<&str>) -> bool {
        match &self.config.kind {
            ChannelKind::Telegram { chat_id, .. } => chat_id.is_some() || dest.is_some_and(is_chat_id),
            ChannelKind::Discord { target: DiscordTarget::Bot { channel_id, .. } } => {
                channel_id.is_some() || dest.is_some_and(is_channel_id)
            }
            _ => true,
        }
    }

    /// Reads the Discord channels that the bot can use (28.7 rules 14 to 17). `None` for a channel that is not a
    /// Discord bot. A bot with a lock has no list: the route checks the lock first (30.17).
    pub async fn discover(&self, limits: &discovery::Limits) -> Option<Result<discord::Targets, discovery::Failure>> {
        let ChannelKind::Discord { target: DiscordTarget::Bot { base_url, bot_token, .. } } = &self.config.kind else {
            return None;
        };
        let api =
            discord::Api::new(base_url, bot_token.expose(), self.tls.clone(), self.config.timeout, limits.response);
        Some(discord::discover(&api, limits).await)
    }

    /// Reads the Telegram chats that the bot can use (28.6 rules 11 to 16). `None` for a channel that is not a
    /// Telegram bot.
    #[allow(dead_code, reason = "The routes of the targets and the engine call this method")]
    pub async fn discover_chats(
        &self,
        limits: &discovery::Limits,
    ) -> Option<Result<telegram::Targets, discovery::Failure>> {
        let api = self.telegram_api(limits)?;
        Some(telegram::discover(&api, &self.config.label, limits).await)
    }

    /// Finds one Telegram chat by `@name` or by id (28.6 rule 14). `None` for a channel that is not a Telegram bot.
    #[allow(dead_code, reason = "The routes of the targets and the engine call this method")]
    pub async fn find_chat(
        &self,
        query: &telegram::FindQuery,
        limits: &discovery::Limits,
    ) -> Option<Result<telegram::Chat, telegram::FindFailure>> {
        let api = self.telegram_api(limits)?;
        Some(telegram::find(&api, &self.config.label, query, limits).await)
    }

    #[allow(dead_code, reason = "The routes of the targets and the engine call this method")]
    fn telegram_api(&self, limits: &discovery::Limits) -> Option<telegram::Api> {
        let ChannelKind::Telegram { base_url, bot_token, .. } = &self.config.kind else { return None };
        Some(telegram::Api::new(base_url, bot_token.expose(), self.tls.clone(), self.config.timeout, limits.response))
    }

    /// Sends one attempt within the key `timeout` of the channel, on `mono()` (28.2 rule 5).
    #[allow(dead_code, reason = "The tests of the channels call it, and the dispatcher calls `send_with_subject`")]
    pub async fn send(&self, out: &Outgoing<'_>) -> Attempt {
        self.send_with_subject(out, "").await
    }

    /// [`Client::send`] with the subject `subject_fallback` for an `email` whose text has an empty first line (28.3
    /// rule 29). The other types ignore it.
    pub async fn send_with_subject(&self, out: &Outgoing<'_>, subject_fallback: &str) -> Attempt {
        // 28.3 rule 31: a text above the limit of the type never goes out. Hune never cuts it.
        let limit = match self.ty {
            ChannelType::Telegram | ChannelType::Discord => self.ty.limit(),
            ChannelType::Portal | ChannelType::Webhook | ChannelType::Email => None,
        };
        if limit.is_some_and(|limit| units(out.text) > limit) {
            return Attempt::failed(Class::TextTooLong, false, None, None);
        }
        let deadline = tokio::time::Instant::now() + self.config.timeout;
        if let ChannelKind::Email { smtp_host, smtp_port, tls, user, password, from, to } = &self.config.kind {
            let Some(connector) = &self.tls else { return Attempt::no_answer(Class::Tls) };
            let message = email_message_with(out.text, subject_fallback, from, to, out.at, out.key);
            let job = smtp::Job {
                host: smtp_host,
                port: *smtp_port,
                tls: *tls,
                user,
                password: password.expose(),
                from,
                to,
                message: &message,
            };
            let o = smtp::send(&job, connector, deadline).await;
            return match o.result {
                Ok(()) => Attempt::sent(250),
                Err(Class::Smtp) => {
                    let retry = o.reply.is_some_and(|r| (400..500).contains(&r));
                    Attempt::failed(Class::Smtp, retry, o.reply, o.enhanced)
                }
                Err(class) => Attempt::failed(class, true, o.reply, None),
            };
        }
        match tokio::time::timeout_at(deadline, self.post(out)).await {
            Ok(a) => a,
            Err(_) => Attempt::no_answer(Class::Timeout),
        }
    }

    /// One HTTP attempt of the types `portal`, `webhook`, `telegram` and `discord`.
    async fn post(&self, out: &Outgoing<'_>) -> Attempt {
        let ua = user_agent();
        let (url, body, headers): (String, String, Vec<(&str, String)>) = match &self.config.kind {
            ChannelKind::Portal { base_url, api_key, recipient, .. } => {
                let target = match recipient {
                    PortalRecipient::Group(g) => PortalTarget::Group(g),
                    PortalRecipient::User(u) => PortalTarget::User(u),
                };
                let headers = vec![
                    ("authorization", format!("Bearer {}", api_key.expose())),
                    ("idempotency-key", out.key.to_owned()),
                ];
                (format!("{}/api/v1/alerts", base_url.trim_end_matches('/')), portal_body(target, out.text), headers)
            }
            ChannelKind::Webhook { url, header_name, header_value, .. } => {
                let headers = vec![
                    ("idempotency-key", out.key.to_owned()),
                    (header_name.as_str(), header_value.expose().to_owned()),
                ];
                (url.expose().to_owned(), out.text.to_owned(), headers)
            }
            ChannelKind::Telegram { base_url, bot_token, chat_id } => {
                // The lock wins over `dest` (28.6 rule 10). With neither, no request goes out. The body never has
                // `message_thread_id` (28.6 rule 17).
                let chat = chat_id.as_deref().or_else(|| out.destination.filter(|d| is_chat_id(d)));
                let Some(chat) = chat else { return Attempt::failed(Class::UnknownChannel, false, None, None) };
                let url = format!("{}/bot{}/sendMessage", base_url.trim_end_matches('/'), bot_token.expose());
                (url, telegram_body(chat, out.text), Vec::new())
            }
            ChannelKind::Discord { target: DiscordTarget::Webhook { url } } => {
                (url.expose().to_owned(), discord_body(out.text), Vec::new())
            }
            ChannelKind::Discord { target: DiscordTarget::Bot { base_url, bot_token, channel_id } } => {
                // The lock wins over `dest` (28.7 rule 10). With neither, no request goes out. The id goes into
                // the path: it has 1 to 20 digits (22.2 rule 9).
                let id = channel_id.as_deref().or(out.destination);
                let Some(channel_id) = id.filter(|id| is_channel_id(id)) else {
                    return Attempt::failed(Class::UnknownChannel, false, None, None);
                };
                let url = format!("{}/channels/{channel_id}/messages", base_url.trim_end_matches('/'));
                let headers = vec![("authorization", format!("Bot {}", bot_token.expose()))];
                (url, discord_body(out.text), headers)
            }
            ChannelKind::Email { .. } => return Attempt::no_answer(Class::Protocol),
        };
        let Some(target) = http::Target::parse(&url) else {
            return Attempt::failed(Class::Protocol, false, None, None);
        };
        let pairs: Vec<(&str, &str)> = headers.iter().map(|(n, v)| (*n, v.as_str())).collect();
        match http::post(&target, self.tls.as_ref(), &ua, &pairs, body.into_bytes()).await {
            Ok(answer) => interpret(self.ty, answer.status, &answer.body),
            Err(f) => Attempt::failed(f.class, true, f.status, None),
        }
    }
}

/// True for the id of a Discord channel: 1 to 20 digits (22.2 rule 9, 29.7).
pub fn is_channel_id(id: &str) -> bool {
    (1..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

/// True for the id of a Telegram chat: `^-?[0-9]{1,20}$` (22.2 rule 9, 28.6 rule 10).
pub fn is_chat_id(id: &str) -> bool {
    let digits = id.strip_prefix('-').unwrap_or(id);
    is_channel_id(digits)
}

/// Reads a JSON body. A body that is not JSON, or that is deeper than the limit of the parser, gives `None`.
fn json(body: &[u8]) -> Option<Value> {
    serde_json::from_slice(body).ok()
}

/// The member `error.code` of an answer of a portal, of the form `^[a-z][a-z0-9_]{0,63}$` (28.9 rule 7).
fn portal_code(body: &[u8]) -> Option<String> {
    let v = json(body)?;
    let code = v.get("error")?.get("code")?.as_str()?;
    let mut bytes = code.bytes();
    let ok = code.len() <= 64
        && bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    ok.then(|| code.to_owned())
}

/// An integer member of an answer in a range, as text (28.9 rule 7).
fn int_code(v: Option<&Value>, low: u64, high: u64) -> Option<String> {
    v?.as_u64().filter(|n| (low..=high).contains(n)).map(|n| n.to_string())
}

/// True when Telegram refuses the chat (28.6 rule 19): the code 403, or the code 400 with a description that starts
/// with `Bad Request: chat not found`. `code` is the HTTP status or `error_code`. Hune reads the description for this
/// test only, and keeps no part of it.
fn telegram_destination_gone(code: Option<u64>, body: &Value) -> bool {
    match code {
        Some(403) => true,
        Some(400) => body
            .get("description")
            .and_then(Value::as_str)
            .is_some_and(|d| d.starts_with("Bad Request: chat not found")),
        _ => false,
    }
}

/// The status that each HTTP type tries again (28.9 rule 2): `408` for `portal` and `webhook`, `429` and 5xx for each.
fn retried(ty: ChannelType, status: u16) -> bool {
    status == 429
        || (500..=599).contains(&status)
        || (status == 408 && matches!(ty, ChannelType::Portal | ChannelType::Webhook))
}

/// The attempt of an HTTP answer, by the tables of 28.9 rules 1, 2 and 7. A status that is not a success of the type
/// and that the table does not try again is final.
pub fn interpret(ty: ChannelType, status: u16, body: &[u8]) -> Attempt {
    match ty {
        ChannelType::Portal => match status {
            201 => match json(body).as_ref().and_then(|v| v.get("targets")).and_then(Value::as_u64) {
                Some(n) if n <= 1_000_000 => Attempt { targets: u32::try_from(n).ok(), ..Attempt::sent(status) },
                _ => Attempt::failed(Class::Protocol, true, Some(status), None),
            },
            200 => {
                let duplicate = json(body).as_ref().and_then(|v| v.get("duplicate")).and_then(Value::as_bool);
                if duplicate == Some(true) {
                    Attempt::sent(status)
                } else {
                    Attempt::failed(Class::Protocol, true, Some(status), None)
                }
            }
            s => Attempt::failed(Class::Status, retried(ty, s), Some(s), portal_code(body)),
        },
        ChannelType::Webhook => match status {
            200..=299 => Attempt::sent(status),
            s => Attempt::failed(Class::Status, retried(ty, s), Some(s), None),
        },
        ChannelType::Telegram => match status {
            200 => {
                let Some(v) = json(body) else { return Attempt::failed(Class::Protocol, true, Some(status), None) };
                match v.get("ok").and_then(Value::as_bool) {
                    Some(true) => Attempt::sent(status),
                    Some(false) => {
                        let code = v.get("error_code").and_then(Value::as_u64);
                        if telegram_destination_gone(code, &v) {
                            return Attempt::gone();
                        }
                        let retry = code.is_some_and(|c| c == 429 || c >= 500);
                        let remote = int_code(v.get("error_code"), 100, 599);
                        Attempt::failed(Class::Rejected, retry, Some(status), remote)
                    }
                    None => Attempt::failed(Class::Protocol, true, Some(status), None),
                }
            }
            s => {
                if telegram_destination_gone(Some(u64::from(s)), &json(body).unwrap_or(Value::Null)) {
                    return Attempt::gone();
                }
                Attempt::failed(Class::Status, retried(ty, s), Some(s), None)
            }
        },
        ChannelType::Discord => match status {
            200..=299 => Attempt::sent(status),
            s => {
                let remote = json(body).and_then(|v| int_code(v.get("code"), 1, 999_999));
                // 28.7 rule 11: a `404`, or a `403` with the code 50001 or 50013.
                if s == 404 || (s == 403 && matches!(remote.as_deref(), Some("50001" | "50013"))) {
                    return Attempt::gone();
                }
                Attempt::failed(Class::Status, retried(ty, s), Some(s), remote)
            }
        },
        ChannelType::Email => Attempt::failed(Class::Protocol, true, Some(status), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_of_28_9_rule_2_for_each_http_type() {
        use ChannelType::*;
        let class = |a: &Attempt| a.failure.map(|f| (f.class.as_str(), f.retry));
        // Portal: 201 with targets, 200 with duplicate, 200 with no such member, 408, 429, 5xx, 3xx and 4xx.
        let a = interpret(Portal, 201, br#"{"id":"x","targets":3}"#);
        assert_eq!((class(&a), a.targets), (None, Some(3)));
        assert_eq!(class(&interpret(Portal, 201, b"{}")), Some(("protocol", true)));
        assert_eq!(class(&interpret(Portal, 201, br#"{"targets":1000001}"#)), Some(("protocol", true)));
        assert_eq!(class(&interpret(Portal, 200, br#"{"duplicate":true}"#)), None);
        assert_eq!(class(&interpret(Portal, 200, br#"{"duplicate":false}"#)), Some(("protocol", true)));
        assert_eq!(class(&interpret(Portal, 200, b"")), Some(("protocol", true)));
        for (s, retry) in [(408, true), (429, true), (500, true), (599, true), (302, false), (400, false), (404, false)]
        {
            assert_eq!(class(&interpret(Portal, s, b"")), Some(("status", retry)), "portal {s}");
            assert_eq!(class(&interpret(Webhook, s, b"")), Some(("status", retry)), "webhook {s}");
        }
        let a = interpret(Portal, 403, br#"{"error":{"code":"forbidden_group","message":"x"}}"#);
        assert_eq!((class(&a), a.remote_code.as_deref()), (Some(("status", false)), Some("forbidden_group")));
        assert_eq!(interpret(Portal, 403, br#"{"error":{"code":"Forbidden"}}"#).remote_code, None);
        assert_eq!(
            interpret(Portal, 403, format!(r#"{{"error":{{"code":"{}"}}}}"#, "a".repeat(65)).as_bytes()).remote_code,
            None
        );
        // Webhook: each 2xx, and no remote code.
        for s in [200, 202, 204, 299] {
            assert_eq!(class(&interpret(Webhook, s, b"")), None);
        }
        assert_eq!(interpret(Webhook, 500, br#"{"error":{"code":"x"}}"#).remote_code, None);
        // Telegram: 200 with ok, rejected, 429 and 5xx; 408 is final.
        assert_eq!(class(&interpret(Telegram, 200, br#"{"ok":true,"result":{}}"#)), None);
        let a = interpret(Telegram, 200, br#"{"ok":false,"error_code":400,"description":"x"}"#);
        assert_eq!((class(&a), a.remote_code.as_deref()), (Some(("rejected", false)), Some("400")));
        assert_eq!(class(&interpret(Telegram, 200, br#"{"ok":false,"error_code":429}"#)), Some(("rejected", true)));
        assert_eq!(class(&interpret(Telegram, 200, br#"{"ok":false,"error_code":502}"#)), Some(("rejected", true)));
        assert_eq!(interpret(Telegram, 200, br#"{"ok":false,"error_code":99}"#).remote_code, None);
        assert_eq!(class(&interpret(Telegram, 200, b"[]")), Some(("protocol", true)));
        for (s, retry) in [(429, true), (502, true), (408, false), (301, false), (400, false), (401, false)] {
            assert_eq!(class(&interpret(Telegram, s, b"")), Some(("status", retry)), "telegram {s}");
            assert_eq!(class(&interpret(Discord, s, b"")), Some(("status", retry)), "discord {s}");
        }
        // Discord: 204, and the member `code` of 1 to 999,999.
        assert_eq!(class(&interpret(Discord, 204, b"")), None);
        assert_eq!(interpret(Discord, 401, br#"{"code":50014,"message":"x"}"#).remote_code.as_deref(), Some("50014"));
        assert_eq!(interpret(Discord, 401, br#"{"code":1000000}"#).remote_code, None);
        assert_eq!(interpret(Discord, 401, br#"{"code":0}"#).remote_code, None);
    }

    /// AL-C24 for the two types: the table of 28.9 rule 2 and the rules 11 of 28.7 and 19 of 28.6.
    #[test]
    fn a_destination_that_the_service_refuses_is_final_and_keeps_no_part_of_the_answer() {
        use ChannelType::*;
        let gone = |a: &Attempt| {
            assert_eq!(a.failure, Some(Failure { class: Class::DestinationGone, retry: false }));
            assert_eq!((a.status, a.remote_code.as_deref(), a.targets), (None, None, None));
        };
        let status = |a: &Attempt| a.failure.map(|f| (f.class.as_str(), f.retry));
        // Discord: 404, and 403 with the code 50001 or 50013.
        gone(&interpret(Discord, 404, b""));
        gone(&interpret(Discord, 404, br#"{"code":10003,"message":"Unknown Channel"}"#));
        gone(&interpret(Discord, 403, br#"{"code":50001,"message":"Missing Access"}"#));
        gone(&interpret(Discord, 403, br#"{"code":50013,"message":"Missing Permissions"}"#));
        assert_eq!(status(&interpret(Discord, 403, br#"{"code":50007,"message":"x"}"#)), Some(("status", false)));
        assert_eq!(status(&interpret(Discord, 403, b"")), Some(("status", false)));
        assert_eq!(status(&interpret(Discord, 400, br#"{"code":50035}"#)), Some(("status", false)));
        // The other types keep the class `status` for a 404.
        assert_eq!(status(&interpret(Portal, 404, b"")), Some(("status", false)));
        // Telegram: 403, and 400 with a description that starts with `Bad Request: chat not found`.
        gone(&interpret(Telegram, 403, b""));
        gone(&interpret(Telegram, 403, br#"{"ok":false,"error_code":403,"description":"Forbidden: bot was kicked"}"#));
        gone(&interpret(
            Telegram,
            400,
            br#"{"ok":false,"error_code":400,"description":"Bad Request: chat not found"}"#,
        ));
        gone(&interpret(Telegram, 200, br#"{"ok":false,"error_code":403,"description":"x"}"#));
        gone(&interpret(
            Telegram,
            200,
            br#"{"ok":false,"error_code":400,"description":"Bad Request: chat not found!"}"#,
        ));
        let other =
            interpret(Telegram, 400, br#"{"ok":false,"error_code":400,"description":"Bad Request: text is empty"}"#);
        assert_eq!(status(&other), Some(("status", false)));
        assert_eq!(status(&interpret(Telegram, 400, b"")), Some(("status", false)));
        // Another 400 in an answer 200 stays `rejected` with its code.
        let other =
            interpret(Telegram, 200, br#"{"ok":false,"error_code":400,"description":"Bad Request: chat not found"#);
        assert_eq!(status(&other), Some(("protocol", true)), "a body that is not JSON");
        let other = interpret(Telegram, 200, br#"{"ok":false,"error_code":400,"description":"Bad Request: x"}"#);
        assert_eq!((status(&other), other.remote_code.as_deref()), (Some(("rejected", false)), Some("400")));
    }

    #[test]
    fn a_json_body_of_depth_1000_is_the_class_protocol() {
        let deep = format!("{}{}", "[".repeat(1000), "]".repeat(1000));
        let a = interpret(ChannelType::Telegram, 200, deep.as_bytes());
        assert_eq!(a.failure.map(|f| f.class), Some(Class::Protocol));
        let a = interpret(ChannelType::Portal, 201, deep.as_bytes());
        assert_eq!(a.failure.map(|f| f.class), Some(Class::Protocol));
    }
}
