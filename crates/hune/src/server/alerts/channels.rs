// SPDX-License-Identifier: MIT OR Apache-2.0
//! The channel routes (30.17): the list of the channels, the last sends of one channel, the test of a channel, and for
//! a Discord channel with a bot, the list of the targets and the choice of one.
//!
//! The test send is the work of the channel clients of section 28. The route reaches them through the trait
//! [`TestSender`]: `alerting::start` gives the server state the sender of the channel clients
//! (`alerting::dispatch::ChannelTests`). Until then, the state holds [`NoTestSender`], whose send fails with the class
//! `connect`. The delivery text of 28.9 rule 8 is `hune_core::alert::message::delivery_text`.

use super::common::{self, rfc3339};
use super::gate;
use super::limits::{
    MAX_CHANNEL_SENDS, MAX_INFLIGHT_CHANNEL_DISCOVERIES, MAX_INFLIGHT_CHANNEL_TESTS, MAX_ROWS_EXAMINED,
    TEST_MIN_SPACING,
};
use super::status::{self, AlertingMember};
use crate::alerting::channels::discord::{self, DISCOVERY_MIN_SPACING};
use crate::alerting::channels::{Attempt, Class, channel_type as type_of};
use crate::config::{ChannelConfig, ChannelKind, DiscordTarget};
use crate::server::ctx::{Ctx, Request};
use crate::server::error::{ApiError, Code};
use crate::server::json::{Member, Shape, parse_and_check};
use crate::server::response::{Response, json_response};
use http::StatusCode;
use hune_core::alert::message::{ChannelType, delivery_text};
use hune_core::alert::state::RowStatus;
use hune_core::document::TextEnum;
use hune_core::time::UtcMillis;
use hune_store::postgres::alert_api::ChannelTarget;
use serde::Serialize;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

// ------------------------------------------------------------------ the type of a channel (28.1)

/// The type of the channel `name` (28.1), or `None` for a name that the configuration does not hold now.
pub fn channel_type(keys: &crate::config::AlertingEnabled, name: &str) -> Option<ChannelType> {
    keys.channels.iter().find(|c| c.name == name).map(|c| type_of(&c.kind))
}

/// The `channel_id` of the file for a channel of the type `discord` with a bot: `Some(None)` when the file fixes no
/// channel (28.7 rule 10), and `None` for each other channel.
fn bot_of(c: &ChannelConfig) -> Option<Option<&str>> {
    match &c.kind {
        ChannelKind::Discord { target: DiscordTarget::Bot { channel_id, .. } } => Some(channel_id.as_deref()),
        _ => None,
    }
}

// ------------------------------------------------------------------ the list (30.17)

#[derive(Serialize)]
struct LastSend {
    word: Option<String>,
    result: &'static str,
    ended_at: Option<String>,
    detail: Option<String>,
    failed_in_a_row: u64,
}

/// The member `destination` of an item of a Discord channel (30.17): the webhook, or the bot with the source of its
/// channel.
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum DestinationItem {
    Webhook,
    Bot {
        source: &'static str,
        id: Option<String>,
        label: Option<String>,
        changed_by: Option<String>,
        changed_at: Option<String>,
        writable: bool,
    },
}

#[derive(Serialize)]
struct ChannelItem<'a> {
    name: &'a str,
    #[serde(rename = "type")]
    kind: &'static str,
    label: &'a str,
    last_send: Option<LastSend>,
    #[serde(skip_serializing_if = "Option::is_none")]
    destination: Option<DestinationItem>,
}

/// The destination of a Discord channel with a bot, from the file and the state (28.7 rule 10). The file wins. A state
/// that is not readable gives `none`, and `writable` is false then.
fn bot_destination(
    config_id: Option<&str>,
    state: Option<&ChannelTarget>,
    can_write: bool,
    readable: bool,
) -> DestinationItem {
    match (config_id, state) {
        (Some(id), _) => DestinationItem::Bot {
            source: "config",
            id: Some(id.to_owned()),
            label: None,
            changed_by: None,
            changed_at: None,
            writable: false,
        },
        (None, Some(t)) => DestinationItem::Bot {
            source: "state",
            id: Some(t.target_id.clone()),
            label: Some(t.target_label.clone()),
            changed_by: Some(t.changed_by.clone()),
            changed_at: Some(rfc3339(t.changed_at)),
            writable: can_write && readable,
        },
        (None, None) => DestinationItem::Bot {
            source: "none",
            id: None,
            label: None,
            changed_by: None,
            changed_at: None,
            writable: can_write && readable,
        },
    }
}

#[derive(Serialize)]
struct ChannelList<'a> {
    alerting: AlertingMember,
    items: Vec<ChannelItem<'a>>,
}

/// `GET /api/channels` (30.17): the channels with `channel.notify`, in byte order of the name. It never fails for the
/// state: `last_send` is `null` while the state is not readable.
pub async fn list(ctx: Ctx, _req: Request) -> Result<Response, ApiError> {
    let keys = common::keys(&ctx)?;
    let mut channels: Vec<&ChannelConfig> = keys.channels.iter().collect();
    channels.sort_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));
    let names: Vec<String> = channels.iter().map(|c| c.name.clone()).collect();
    let visible = gate::channels(&ctx, &names).await?;
    let shown: Vec<&ChannelConfig> = channels.into_iter().zip(visible).filter(|(_, v)| *v).map(|(c, _)| c).collect();
    let alerting = status::alerting_member(&ctx).await;
    let shown_names: Vec<String> = shown.iter().map(|c| c.name.clone()).collect();
    let max = i64::try_from(MAX_CHANNEL_SENDS).unwrap_or(100);
    let last: HashMap<String, hune_store::postgres::alert_api::ChannelLast> = match ctx.state.state_pool() {
        Some(pool) if alerting.readable() && !shown_names.is_empty() => {
            match common::state_result(&ctx, pool.alert_channel_last(&shown_names, max).await) {
                Ok(list) => list.into_iter().map(|l| (l.channel.clone(), l)).collect(),
                Err(_) => HashMap::new(),
            }
        }
        _ => HashMap::new(),
    };
    // The destination of each Discord channel with a bot: the choices of the state, and the display question of
    // `alert.channel.write` (27.14). A reader with no such right sees `writable: false`.
    let bots: Vec<String> = shown.iter().filter(|c| bot_of(c).is_some()).map(|c| c.name.clone()).collect();
    let readable = alerting.readable();
    let chosen: HashMap<String, ChannelTarget> = match ctx.state.state_pool() {
        Some(pool) if readable && !bots.is_empty() => {
            match common::state_result(&ctx, pool.alert_channel_targets(&bots).await) {
                Ok(list) => list.into_iter().map(|t| (t.channel.clone(), t)).collect(),
                Err(_) => HashMap::new(),
            }
        }
        _ => HashMap::new(),
    };
    let rights: HashMap<&str, bool> = if bots.is_empty() {
        HashMap::new()
    } else {
        bots.iter().map(String::as_str).zip(gate::channels_write(&ctx, &bots).await?).collect()
    };
    let items = shown
        .iter()
        .map(|c| {
            let ty = type_of(&c.kind);
            let destination = match &c.kind {
                ChannelKind::Discord { target: DiscordTarget::Webhook { .. } } => Some(DestinationItem::Webhook),
                ChannelKind::Discord { target: DiscordTarget::Bot { channel_id, .. } } => {
                    let can = rights.get(c.name.as_str()).copied().unwrap_or(false);
                    Some(bot_destination(channel_id.as_deref(), chosen.get(&c.name), can, readable))
                }
                _ => None,
            };
            let last_send = last.get(&c.name).and_then(|l| {
                let row = l.last.as_ref()?;
                let failed_in_a_row = l.recent.iter().take_while(|s| **s == RowStatus::Failed).count() as u64;
                Some(LastSend {
                    word: row.word.clone(),
                    result: row.status.as_str(),
                    ended_at: row.finished_at.map(rfc3339),
                    detail: delivery_text(&row.delivery(ty == ChannelType::Email)),
                    failed_in_a_row,
                })
            });
            ChannelItem { name: &c.name, kind: ty.as_str(), label: &c.label, last_send, destination }
        })
        .collect();
    Ok(json_response(StatusCode::OK, &ChannelList { alerting, items }))
}

// ------------------------------------------------------------------ the sends of a channel (30.17)

#[derive(Serialize)]
struct SendItem {
    ended_at: Option<String>,
    status: &'static str,
    uid: String,
    title: Option<String>,
    word: Option<String>,
    detail: Option<String>,
    text: Option<String>,
}

#[derive(Serialize)]
struct SendList<'a> {
    channel: &'a str,
    items: Vec<SendItem>,
}

/// The channel of the path, or `404 not_found` with no question for a name that the configuration does not hold
/// (27.13 rule 8).
fn path_channel<'a>(ctx: &Ctx, keys: &'a crate::config::AlertingEnabled) -> Result<&'a ChannelConfig, ApiError> {
    let name = ctx.params.get("name").unwrap_or("");
    keys.channels.iter().find(|c| c.name == name).ok_or_else(|| ApiError::not_found("No such channel."))
}

/// `GET /api/channels/{name}/sends` (30.17): `channel.notify` on C(name). The title and the text of each item also
/// need `alert.read` on the alert, as display questions (27.12).
pub async fn sends(ctx: Ctx, _req: Request) -> Result<Response, ApiError> {
    let keys = common::keys(&ctx)?;
    let limit = match ctx.query.get("limit").map(str::parse::<u64>) {
        Some(Ok(n))
            if (1..=MAX_CHANNEL_SENDS).contains(&n) && ctx.query.get("limit").is_some_and(|t| !t.starts_with('0')) =>
        {
            n
        }
        _ => return Err(ApiError::bad_request("The query parameter limit must be a whole number from 1 to 100.")),
    };
    let failed_only = match ctx.query.get("result") {
        None => false,
        Some("failed") => true,
        Some(_) => return Err(ApiError::bad_request("The query parameter result takes the value failed only.")),
    };
    let channel = path_channel(&ctx, keys)?;
    gate::channel(&ctx, &channel.name).await?;
    let pool = common::state_pool(&ctx)?;
    let examined = i64::try_from(MAX_ROWS_EXAMINED).unwrap_or(5_000);
    let limit = i64::try_from(limit).unwrap_or(100);
    let rows = common::state_result(&ctx, pool.alert_channel_sends(&channel.name, failed_only, limit, examined).await)?;
    // The display questions of 27.12 for the alerts of the items: the procedure of 27.14, and `alert.read` on the
    // service (match `node`) for an alert that the catalog does not hold.
    let services = common::services(&ctx)?;
    let readable = super::visibility::readable_uids(&ctx, services, rows.iter().map(|r| r.uid.as_str())).await?;
    let email = type_of(&channel.kind) == ChannelType::Email;
    let items = rows
        .iter()
        .map(|r| {
            let read = readable.get(r.uid.as_str()).copied().unwrap_or(false);
            let title = if read {
                hune_core::ids::Uid::parse(&r.uid)
                    .ok()
                    .and_then(|u| common::entry(services, &u))
                    .and_then(|e| common::valid_alert(&e).map(|a| a.title.clone()))
            } else {
                None
            };
            SendItem {
                ended_at: r.row.finished_at.map(rfc3339),
                status: r.row.status.as_str(),
                uid: r.uid.clone(),
                title,
                word: r.row.word.clone(),
                detail: delivery_text(&r.row.delivery(email)),
                text: if read { r.row.body.clone() } else { None },
            }
        })
        .collect();
    Ok(json_response(StatusCode::OK, &SendList { channel: &channel.name, items }))
}

// ------------------------------------------------------------------ the test (28.10, 30.17)

/// The future of one test send: the success, or the class, the status and the remote code of the failure (28.10 rule
/// 7).
pub type TestFuture<'a> = Pin<Box<dyn Future<Output = Attempt> + Send + 'a>>;

/// The test send of 28.10: one attempt of the fixed test text with the key and the timeout of the channel. It writes
/// no state. The channel clients of section 28 give the sender (`alerting::dispatch::ChannelTests`).
pub trait TestSender: Send + Sync {
    /// Sends the test message of `channel` at the time `at`. `destination` is the Discord channel of the state
    /// database for a bot channel with no `channel_id` in the file (28.7 rule 10), else `None`.
    fn send<'a>(&'a self, channel: &'a ChannelConfig, at: UtcMillis, destination: Option<&'a str>) -> TestFuture<'a>;

    /// Reads the Discord channels that the bot of `channel` can use (28.7 rule 14). `None` when the sender has no
    /// client for the channel.
    fn discover<'a>(&'a self, _channel: &'a str) -> DiscoverFuture<'a> {
        Box::pin(async { None })
    }
}

/// The future of one discovery: `None` for a name with no bot client.
pub type DiscoverFuture<'a> =
    Pin<Box<dyn Future<Output = Option<Result<Vec<discord::Guild>, discord::Failure>>> + Send + 'a>>;

/// The sender of the state before `alerting::start` gives the sender of the channel clients: each test fails with the
/// class `connect`, and nothing leaves Hune.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoTestSender;

impl TestSender for NoTestSender {
    fn send<'a>(
        &'a self,
        _channel: &'a ChannelConfig,
        _at: UtcMillis,
        _destination: Option<&'a str>,
    ) -> TestFuture<'a> {
        Box::pin(async { Attempt::no_answer(Class::Connect) })
    }
}

/// The places of one kind of request (30.21): a number for the instance, one for each channel, and the time of the last
/// accepted request of each channel on `mono()` (28.10 rule 8, 28.7 rule 14). The tests and the discoveries each have
/// one value.
pub struct Places {
    instance: Arc<Semaphore>,
    spacing: Duration,
    what: &'static str,
    channels: Mutex<HashMap<String, (bool, Option<Instant>)>>,
}

impl Places {
    /// The places of the tests: `MAX_INFLIGHT_CHANNEL_TESTS` and `TEST_MIN_SPACING`.
    pub fn tests() -> Places {
        Places::new(MAX_INFLIGHT_CHANNEL_TESTS, TEST_MIN_SPACING, "A test of this channel")
    }

    /// The places of the discoveries: `MAX_INFLIGHT_CHANNEL_DISCOVERIES` and `DISCOVERY_MIN_SPACING`.
    pub fn discoveries() -> Places {
        Places::new(MAX_INFLIGHT_CHANNEL_DISCOVERIES, DISCOVERY_MIN_SPACING, "A read of the targets of this channel")
    }

    fn new(max: usize, spacing: Duration, what: &'static str) -> Places {
        Places { instance: Arc::new(Semaphore::new(max)), spacing, what, channels: Mutex::new(HashMap::new()) }
    }
}

/// The places of one accepted request. The place of the channel is free again when the value drops.
struct Place<'a> {
    places: &'a Places,
    channel: String,
    _instance: OwnedSemaphorePermit,
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        let mut map = self.places.channels.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(entry) = map.get_mut(&self.channel) {
            entry.0 = false;
        }
    }
}

impl Places {
    /// Takes the places of a request, or gives `503 server_busy`: no place of the instance, a request of the channel in
    /// flight, or, with `spaced`, a request before the spacing with the seconds that remain in `Retry-After`. A request
    /// with `spaced` false still waits for the request in flight, and it leaves the time of the last accepted request
    /// as it was.
    fn take(&self, channel: &str, spaced: bool) -> Result<Place<'_>, ApiError> {
        let busy = || ApiError::new(Code::ServerBusy, format!("{} is in flight, or the instance is busy.", self.what));
        let mut map = self.channels.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = map.entry(channel.to_owned()).or_insert((false, None));
        if entry.0 {
            return Err(busy());
        }
        if spaced && let Some(last) = entry.1 {
            let gone = last.elapsed();
            if gone < self.spacing {
                let left = (self.spacing - gone).as_millis().div_ceil(1_000);
                let mut e = ApiError::new(
                    Code::ServerBusy,
                    format!("{} was accepted less than {} s ago.", self.what, self.spacing.as_secs()),
                );
                e.retry_after = Some(u32::try_from(left).unwrap_or(u32::MAX).max(1));
                return Err(e);
            }
        }
        let permit = self.instance.clone().try_acquire_owned().map_err(|_| busy())?;
        // The request is accepted: the spacing counts from now (28.10 rule 8).
        entry.0 = true;
        if spaced {
            entry.1 = Some(Instant::now());
        }
        Ok(Place { places: self, channel: channel.to_owned(), _instance: permit })
    }
}

#[derive(Serialize)]
struct TestAnswer<'a> {
    channel: &'a str,
    #[serde(rename = "type")]
    kind: &'static str,
    sent: bool,
    at: String,
    elapsed_ms: u64,
}

/// `409 no_destination` (30.19): a bot channel that has no `channel_id` in the file and no choice in the state.
fn no_destination() -> ApiError {
    ApiError::new(Code::NoDestination, "This channel has no Discord channel to send to. Choose one in the page.")
}

/// The Discord channel of the state database for a bot channel with no `channel_id` in the file (28.7 rule 10). A
/// channel with no bot, and a channel that the file fixes, give `None`. A bot channel with no choice gives
/// `409 no_destination`.
async fn state_destination(ctx: &Ctx, channel: &ChannelConfig) -> Result<Option<String>, ApiError> {
    if bot_of(channel) != Some(None) {
        return Ok(None);
    }
    let pool = common::state_pool(ctx)?;
    match common::state_result(ctx, pool.alert_channel_target(&channel.name).await)? {
        Some(t) => Ok(Some(t.target_id)),
        None => Err(no_destination()),
    }
}

/// `POST /api/channels/{name}/test` (30.17, 28.10): `channel.notify` on C(name). The body is the empty object.
pub async fn test(ctx: Ctx, req: Request) -> Result<Response, ApiError> {
    static EMPTY: Shape = Shape::Object(&[]);
    parse_and_check(&req.body, &EMPTY, &[])?;
    let keys = common::keys(&ctx)?;
    let channel = path_channel(&ctx, keys)?;
    gate::channel(&ctx, &channel.name).await?;
    // 28.10 rule 11: a bot channel with no destination answers `409 no_destination` before any request to Discord.
    let destination = state_destination(&ctx, channel).await?;
    let places = ctx.state.channel_tests();
    let _place = places.take(&channel.name, true)?;
    let at = common::now();
    let started = Instant::now();
    let attempt = ctx.state.test_sender().send(channel, at, destination.as_deref()).await;
    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let kind = type_of(&channel.kind).as_str();
    let result = if attempt.failure.is_none() { "ok" } else { "failed" };
    ctx.state.metrics.alert.channel_tests.inc(&[channel.name.as_str(), result]);
    // 28.10 rule 9 and the fields of 26.19: a test has no incident, no message and no step, and one attempt.
    let event = |name: &'static str, level| {
        ctx.state
            .logger
            .event(level, name)
            .request_id(&ctx.request_id)
            .field("channel", channel.name.as_str())
            .field("channel_type", kind)
            .field("incident", serde_json::Value::Null)
            .field("message", serde_json::Value::Null)
            .field("kind", "test")
            .field("step", serde_json::Value::Null)
            .field("attempt", 1)
    };
    let status = attempt.status.map_or(serde_json::Value::Null, serde_json::Value::from);
    let Some(failure) = attempt.failure else {
        event("notification.sent", crate::config::LogLevel::Info)
            .field("status", status)
            .field("duration_ms", elapsed_ms)
            .emit();
        let answer = TestAnswer { channel: &channel.name, kind, sent: true, at: rfc3339(at), elapsed_ms };
        return Ok(json_response(StatusCode::OK, &answer));
    };
    let class = failure.class.as_str();
    event("notification.failed", crate::config::LogLevel::Warn)
        .field("final", true)
        .field("class", class)
        .field("status", status.clone())
        .opt_str("remote_code", attempt.remote_code.as_deref())
        .field("duration_ms", elapsed_ms)
        .emit();
    let message = match attempt.status {
        Some(s) => format!("The test message did not reach the channel: status {s}, class {class}."),
        None => format!("The test message did not reach the channel: class {class}."),
    };
    Err(ApiError::new(Code::ChannelFailed, message)
        .with("channel", channel.name.clone())
        .with("reason", class)
        .with("status", status)
        .with("remote_code", attempt.remote_code.map_or(serde_json::Value::Null, serde_json::Value::from)))
}

// ------------------------------------------------------------------ the targets (28.7, 30.17)

#[derive(Serialize)]
struct TargetChannel {
    id: String,
    name: String,
}

#[derive(Serialize)]
struct TargetGuild {
    id: String,
    name: String,
    channels: Vec<TargetChannel>,
}

#[derive(Serialize)]
struct TargetList {
    guilds: Vec<TargetGuild>,
}

/// The channel of the path for the two target routes (30.17): `alert.channel.write` on C(name), then `404 not_found`
/// for a channel with no bot, then `409 target_fixed` when the file fixes the channel. An unknown name is `404` before
/// any question (27.13 rule 8). The question comes before the type, so a reader with no right learns nothing of the
/// type of a channel.
async fn target_channel<'a>(
    ctx: &Ctx,
    keys: &'a crate::config::AlertingEnabled,
) -> Result<&'a ChannelConfig, ApiError> {
    let channel = path_channel(ctx, keys)?;
    gate::channel_write(ctx, &channel.name).await?;
    match bot_of(channel) {
        None => Err(ApiError::not_found("No such channel.")),
        Some(Some(_)) => Err(ApiError::new(
            Code::TargetFixed,
            "The configuration fixes the Discord channel of this channel (channel_id).",
        )),
        Some(None) => Ok(channel),
    }
}

/// Reads the guilds and the channels where the bot can send. The failures map to the codes of 30.19: a refusal or a
/// failed request is `502 channel_failed` with the class, a passed bound is `502 channel_failed` with the reason
/// `too_large`, and a `429` of Discord is `503 server_busy`.
async fn discover(ctx: &Ctx, channel: &ChannelConfig) -> Result<Vec<discord::Guild>, ApiError> {
    let result = ctx.state.test_sender().discover(&channel.name).await;
    let failure = match result {
        Some(Ok(guilds)) => return Ok(guilds),
        Some(Err(f)) => f,
        None => discord::Failure::Failed { class: Class::Connect, status: None, remote_code: None },
    };
    let (reason, status, remote_code) = match failure {
        discord::Failure::RateLimited(after) => {
            let mut e = ApiError::new(Code::ServerBusy, "Discord asks for a pause. Try again later.");
            e.retry_after = after;
            ctx.state
                .logger
                .event(crate::config::LogLevel::Warn, "alert.channel.discovery_failed")
                .request_id(&ctx.request_id)
                .field("channel", channel.name.as_str())
                .field("class", "rate_limited")
                .field("status", 429)
                .emit();
            return Err(e);
        }
        discord::Failure::TooLarge => ("too_large", None, None),
        discord::Failure::Failed { class, status, remote_code } => (class.as_str(), status, remote_code),
    };
    ctx.state
        .logger
        .event(crate::config::LogLevel::Warn, "alert.channel.discovery_failed")
        .request_id(&ctx.request_id)
        .field("channel", channel.name.as_str())
        .field("class", reason)
        .field("status", status)
        .opt_str("remote_code", remote_code.as_deref())
        .emit();
    let message = match status {
        Some(s) => format!("The list of the Discord channels was not read: status {s}, class {reason}."),
        None => format!("The list of the Discord channels was not read: class {reason}."),
    };
    Err(ApiError::new(Code::ChannelFailed, message)
        .with("channel", channel.name.clone())
        .with("reason", reason)
        .with("status", status.map_or(serde_json::Value::Null, serde_json::Value::from))
        .with("remote_code", remote_code.map_or(serde_json::Value::Null, serde_json::Value::from)))
}

/// `GET /api/channels/{name}/targets` (30.17, 28.7 rule 12): `alert.channel.write` on C(name). The answer lists the
/// guilds of the bot and, in each, the text channels where the bot can send.
pub async fn targets(ctx: Ctx, _req: Request) -> Result<Response, ApiError> {
    let keys = common::keys(&ctx)?;
    let channel = target_channel(&ctx, keys).await?;
    let _place = ctx.state.channel_discoveries().take(&channel.name, true)?;
    let guilds = discover(&ctx, channel).await?;
    let guilds = guilds
        .into_iter()
        .map(|g| TargetGuild {
            id: g.id,
            name: g.name,
            channels: g.channels.into_iter().map(|c| TargetChannel { id: c.id, name: c.name }).collect(),
        })
        .collect();
    Ok(json_response(StatusCode::OK, &TargetList { guilds }))
}

/// `PUT /api/channels/{name}/target` (30.17, 28.7 rule 12): `alert.channel.write` on C(name). The body is `{"id": "<digits>"}`.
/// Hune reads the targets again and refuses an id that the bot cannot send to. The last write wins.
pub async fn put_target(ctx: Ctx, req: Request) -> Result<Response, ApiError> {
    static MEMBERS: [Member; 1] =
        [Member { name: "id", shape: Shape::Str { min_chars: 1, max_chars: 20 }, required: true }];
    static SHAPE: Shape = Shape::Object(&MEMBERS);
    let body = parse_and_check(&req.body, &SHAPE, &[])?;
    let id = body.value["id"].as_str().ok_or_else(ApiError::internal)?.to_owned();
    if !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ApiError::bad_request_errors(
            "The body does not follow the schema.",
            &[hune_core::error::ValidationError::new(
                "/id",
                hune_core::error::ErrorCode::BadFormat,
                "the id matches ^[0-9]{1,20}$",
            )],
        ));
    }
    let keys = common::keys(&ctx)?;
    let channel = target_channel(&ctx, keys).await?;
    let pool = common::state_pool(&ctx)?;
    // The write needs no spacing: the page reads the targets, then writes one. It still takes the place of the channel,
    // so two reads of Discord for one channel never run at one time.
    let _place = ctx.state.channel_discoveries().take(&channel.name, false)?;
    let guilds = discover(&ctx, channel).await?;
    let found = guilds.iter().find_map(|g| g.channels.iter().find(|c| c.id == id).map(|c| (g, c)));
    let Some((guild, chosen)) = found else {
        return Err(ApiError::new(Code::BadTarget, "The bot cannot send to this Discord channel."));
    };
    let new = ChannelTarget {
        channel: channel.name.clone(),
        target_id: id,
        target_label: discord::label(&guild.name, &chosen.name),
        changed_by: ctx.subject.clone(),
        changed_at: common::now(),
    };
    let written = common::state_result(&ctx, pool.alert_channel_target_set(&new).await)?;
    ctx.state
        .logger
        .event(crate::config::LogLevel::Info, "alert.channel.target_changed")
        .request_id(&ctx.request_id)
        .field("channel", written.channel.as_str())
        .field("target_id", written.target_id.as_str())
        .field("subject", ctx.subject.as_str())
        .emit();
    let destination = bot_destination(None, Some(&written), true, true);
    Ok(json_response(StatusCode::OK, &PutAnswer { channel: &written.channel, destination }))
}

#[derive(Serialize)]
struct PutAnswer<'a> {
    channel: &'a str,
    destination: DestinationItem,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spacing_of_the_tests_of_one_channel() {
        let places = Places::tests();
        let first = places.take("ops", true).unwrap();
        // A test in flight holds the place of its channel.
        assert_eq!(places.take("ops", true).err().unwrap().code, Code::ServerBusy);
        drop(first);
        let e = places.take("ops", true).err().unwrap();
        assert_eq!(e.code, Code::ServerBusy);
        assert!((1..=10).contains(&e.retry_after.unwrap()));
        // Another channel has its own place, and the instance has four places.
        let a = places.take("a", true).unwrap();
        let b = places.take("b", true).unwrap();
        let c = places.take("c", true).unwrap();
        let d = places.take("d", true).unwrap();
        assert_eq!(places.take("e", true).err().unwrap().code, Code::ServerBusy);
        drop((a, b, c, d));
    }
}
