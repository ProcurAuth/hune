// SPDX-License-Identifier: MIT OR Apache-2.0
//! The two routes of the picker of a bot (30.17): the list of the places where the bot can send, and the find of one
//! Telegram chat.
//!
//! Each route reads the remote service at each request and keeps no copy. The route writes no state. The checks come in
//! the order of 30.17 and 30.20 rule 6: the name, the question `alert.channel.write`, the type of the channel, the lock
//! of the file, then the request itself. The module of the channel does not enforce the spacing between two reads: this
//! route does, with [`Places`](super::channels::Places).
//!
//! The answer holds no token, no permission mask and no URL. The text of an error comes from the class, the status and
//! the remote code only (28.6 rule 18, 28.7 rule 18).

use super::channels::{FIND, LIST, Role, path_channel, role_of};
use super::common;
use super::gate;
use crate::alerting::channels::discord;
use crate::alerting::channels::discovery::{self, Bot, Done, FIND_QUERY_MAX, Failure};
use crate::alerting::channels::telegram::{self, FindFailure, FindQuery};
use crate::alerting::channels::{Class, channel_type as type_of};
use crate::config::{ChannelConfig, ChannelKind, DiscordTarget};
use crate::server::ctx::{Ctx, Request};
use crate::server::error::{ApiError, Code};
use crate::server::response::{Response, json_response};
use http::StatusCode;
use hune_core::alert::message::ChannelType;
use hune_core::document::TextEnum;
use hune_core::error::{ErrorCode, ValidationError};
use serde::Serialize;
use std::time::Instant;

#[derive(Serialize)]
struct BotItem {
    id: String,
    name: String,
}

impl From<Bot> for BotItem {
    fn from(b: Bot) -> BotItem {
        BotItem { id: b.id, name: b.name }
    }
}

// ------------------------------------------------------------------ the shapes of the answers (30.17)

#[derive(Serialize)]
struct DiscordChannel {
    id: String,
    name: String,
    #[serde(rename = "type")]
    kind: u8,
    label: String,
}

#[derive(Serialize)]
struct DiscordCategory {
    id: String,
    name: String,
    channels: Vec<DiscordChannel>,
}

#[derive(Serialize)]
struct DiscordGuild {
    id: String,
    name: String,
    hidden: usize,
    channels: Vec<DiscordChannel>,
    categories: Vec<DiscordCategory>,
}

#[derive(Serialize)]
struct DiscordList {
    kind: &'static str,
    bot: BotItem,
    empty: Option<&'static str>,
    guilds: Vec<DiscordGuild>,
}

#[derive(Serialize)]
struct ChatItem {
    id: String,
    title: String,
    username: Option<String>,
    #[serde(rename = "type")]
    kind: &'static str,
    can_post: bool,
    reason: Option<&'static str>,
    label: String,
}

#[derive(Serialize)]
struct TelegramList {
    kind: &'static str,
    bot: BotItem,
    empty: Option<&'static str>,
    partial: bool,
    chats: Vec<ChatItem>,
}

#[derive(Serialize)]
struct TelegramFound {
    kind: &'static str,
    chat: ChatItem,
}

fn chat_item(c: telegram::Chat) -> ChatItem {
    ChatItem {
        id: c.id,
        title: c.title,
        username: c.username,
        kind: c.kind.as_str(),
        can_post: c.can_post,
        reason: c.reason.map(telegram::Reason::as_str),
        label: c.label,
    }
}

fn discord_channel(c: discord::Channel) -> DiscordChannel {
    DiscordChannel { id: c.id, name: c.name, kind: c.kind, label: c.label }
}

fn discord_list(t: discord::Targets) -> DiscordList {
    DiscordList {
        kind: "discord",
        bot: t.bot.into(),
        empty: t.empty.map(discovery::Empty::as_str),
        guilds: t
            .guilds
            .into_iter()
            .map(|g| DiscordGuild {
                id: g.id,
                name: g.name,
                hidden: g.hidden,
                channels: g.channels.into_iter().map(discord_channel).collect(),
                categories: g
                    .categories
                    .into_iter()
                    .map(|c| DiscordCategory {
                        id: c.id,
                        name: c.name,
                        channels: c.channels.into_iter().map(discord_channel).collect(),
                    })
                    .collect(),
            })
            .collect(),
    }
}

// ------------------------------------------------------------------ the checks and the failures

/// The channel of the path for the two routes (30.17, 30.20 rule 6): `404 not_found` for an unknown name with no
/// question, `alert.channel.write` on C(name), then the type, then the lock. A subject with no right gets `403` for
/// each channel and learns nothing of its type. A block that is not a bot of the type `discord` or `telegram` gives
/// `404 not_found`, and a block with a lock gives `409 target_fixed`.
async fn bot_channel<'a>(ctx: &Ctx, keys: &'a crate::config::AlertingEnabled) -> Result<&'a ChannelConfig, ApiError> {
    let channel = path_channel(ctx, keys)?;
    gate::channel_write(ctx, &channel.name).await?;
    match role_of(channel) {
        Role::Fixed => Err(ApiError::not_found("No such channel.")),
        Role::Locked => Err(ApiError::new(
            Code::TargetFixed,
            "The configuration fixes the target of this channel (channel_id or chat_id).",
        )),
        Role::Bot => Ok(channel),
    }
}

/// The type word of a bot block for the events.
fn type_word(channel: &ChannelConfig) -> &'static str {
    match &channel.kind {
        ChannelKind::Telegram { .. } => ChannelType::Telegram.as_str(),
        ChannelKind::Discord { target: DiscordTarget::Bot { .. } } => ChannelType::Discord.as_str(),
        other => type_of(other).as_str(),
    }
}

/// The failure of a read as an answer (30.19): a `429` is `503 server_busy` with `Retry-After`, and each other
/// failure is `502 channel_failed` with the reason, the status and the remote code. The event
/// `alert.channel.discovery_failed` goes out for each failure (26.19). The text holds no name and no id.
fn failure(ctx: &Ctx, channel: &ChannelConfig, f: &Failure, find: bool) -> ApiError {
    discovery::log_failed(&ctx.state.logger, &ctx.request_id, &channel.name, f);
    let what = if find { "The chat was not read" } else { "The list of the places was not read" };
    let (reason, status, remote_code) = match f {
        Failure::RateLimited(after) => {
            let mut e = ApiError::new(Code::ServerBusy, "The service asks for a pause. Try again later.");
            e.retry_after = Some(*after);
            return e;
        }
        Failure::TooLarge => ("too_large", None, None),
        Failure::UpdatesUnavailable => ("updates_unavailable", None, None),
        Failure::Failed { class, status, remote_code } => (class.as_str(), *status, remote_code.clone()),
    };
    let message = match status {
        Some(s) => format!("{what}: status {s}, class {reason}."),
        None => format!("{what}: class {reason}."),
    };
    ApiError::new(Code::ChannelFailed, message)
        .with("channel", channel.name.clone())
        .with("reason", reason)
        .with("status", status.map_or(serde_json::Value::Null, serde_json::Value::from))
        .with("remote_code", remote_code.map_or(serde_json::Value::Null, serde_json::Value::from))
}

/// The failure of a sender with no client for the channel: the class `connect`.
fn no_client() -> Failure {
    Failure::class(Class::Connect)
}

/// Writes the event `alert.channel.discovery_done` after a read that worked (26.19).
fn done(ctx: &Ctx, channel: &ChannelConfig, started: Instant, groups: usize, targets: usize) {
    discovery::log_done(
        &ctx.state.logger,
        &Done {
            request_id: &ctx.request_id,
            channel: &channel.name,
            channel_type: type_word(channel),
            subject: &ctx.subject,
            groups,
            targets,
            duration_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        },
    );
}

// ------------------------------------------------------------------ the list (30.17)

/// `GET /api/channels/{name}/targets` (30.17, 28.6 rules 11 to 16, 28.7 rules 13 to 17): `alert.channel.write` on
/// C(name). The answer follows the type of the bot: the servers and the channels of a Discord bot, or the chats of a
/// Telegram bot in one list.
pub async fn targets(ctx: Ctx, _req: Request) -> Result<Response, ApiError> {
    let keys = common::keys(&ctx)?;
    let channel = bot_channel(&ctx, keys).await?;
    let _place = ctx.state.channel_discoveries().take(&channel.name, LIST)?;
    let started = Instant::now();
    let sender = ctx.state.test_sender();
    if matches!(channel.kind, ChannelKind::Telegram { .. }) {
        let found = sender.discover_chats(&channel.name).await.unwrap_or(Err(no_client()));
        let t = found.map_err(|f| failure(&ctx, channel, &f, false))?;
        done(&ctx, channel, started, t.groups(), t.targets());
        let answer = TelegramList {
            kind: "telegram",
            bot: t.bot.into(),
            empty: t.empty.map(discovery::Empty::as_str),
            partial: t.partial,
            chats: t.chats.into_iter().map(chat_item).collect(),
        };
        return Ok(json_response(StatusCode::OK, &answer));
    }
    let found = sender.discover(&channel.name).await.unwrap_or(Err(no_client()));
    let t = found.map_err(|f| failure(&ctx, channel, &f, false))?;
    done(&ctx, channel, started, t.groups(), t.targets());
    Ok(json_response(StatusCode::OK, &discord_list(t)))
}

// ------------------------------------------------------------------ the find (30.17)

/// The text of the parameter `q`: `@name` or an id (28.6 rule 14), with `FIND_QUERY_MAX` characters at most. A text of
/// another form, a text that is absent and a text that is too long give `400 bad_request`.
fn read_query(ctx: &Ctx) -> Result<FindQuery, ApiError> {
    let bad = |text: &str| {
        ApiError::bad_request_errors(
            "The query parameter q must be @name or a chat id.",
            &[ValidationError::new("/q", ErrorCode::BadFormat, text)],
        )
    };
    let Some(text) = ctx.query.get("q") else { return Err(bad("q is necessary")) };
    if text.chars().count() > FIND_QUERY_MAX {
        return Err(bad(&format!("q has {FIND_QUERY_MAX} characters at most")));
    }
    FindQuery::parse(text).ok_or_else(|| bad("q must match ^@[A-Za-z][A-Za-z0-9_]{4,31}$ or ^-?[0-9]{1,20}$"))
}

/// `GET /api/channels/{name}/targets/find?q=` (30.17, 28.6 rule 14): `alert.channel.write` on C(name). The channel is a
/// Telegram bot with no lock. A chat that Telegram does not know gives `404 chat_not_found`. A chat that the bot cannot
/// post to is in the answer with `can_post` = `false` and its reason.
pub async fn find(ctx: Ctx, _req: Request) -> Result<Response, ApiError> {
    let keys = common::keys(&ctx)?;
    let channel = bot_channel(&ctx, keys).await?;
    // A Discord bot has no find: the answer is the one of a block that is not a Telegram bot (30.17).
    if !matches!(channel.kind, ChannelKind::Telegram { .. }) {
        return Err(ApiError::not_found("No such channel."));
    }
    let query = read_query(&ctx)?;
    let _place = ctx.state.channel_discoveries().take(&channel.name, FIND)?;
    let started = Instant::now();
    let found = ctx.state.test_sender().find_chat(&channel.name, &query).await;
    match found {
        Some(Ok(chat)) => {
            done(&ctx, channel, started, 0, 1);
            Ok(json_response(StatusCode::OK, &TelegramFound { kind: "telegram", chat: chat_item(chat) }))
        }
        Some(Err(FindFailure::NotFound)) => {
            // The read worked: Telegram has no such chat for this bot. The route gives no chat it did not read.
            done(&ctx, channel, started, 0, 0);
            Err(ApiError::new(Code::ChatNotFound, "Telegram has no chat for this text, or the bot cannot read it."))
        }
        Some(Err(FindFailure::Failed(f))) => Err(failure(&ctx, channel, &f, true)),
        None => Err(failure(&ctx, channel, &no_client(), true)),
    }
}
