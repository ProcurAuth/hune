// SPDX-License-Identifier: MIT OR Apache-2.0
//! The channel routes (30.17): the list of the channels with their use, and the last sends of one channel.
//!
//! The test route is in [`super::channel_test`], and the two routes of the picker are in [`super::targets`]. This module
//! also holds what these routes share: the role of a block (28.1), the sender trait that reaches the channel clients,
//! and the places of the tests and of the reads (30.21).
//!
//! The channel clients of section 28 do the sends and the reads. The routes reach them through the trait
//! [`TestSender`]: `alerting::start` gives the server state the sender of the channel clients
//! (`alerting::dispatch::ChannelTests`). Until then, the state holds [`NoTestSender`], whose send fails with the class
//! `connect`. The delivery text of 28.9 rule 8 is `hune_core::alert::message::delivery_text`.

use super::common::{self, rfc3339};
use super::gate;
use super::limits::{
    MAX_CHANNEL_SENDS, MAX_INFLIGHT_CHANNEL_DISCOVERIES, MAX_INFLIGHT_CHANNEL_TESTS, MAX_ROWS_EXAMINED, MAX_USED_BY,
    TEST_MIN_SPACING,
};
use super::status::{self, AlertingMember};
use crate::alerting::channels::discord;
use crate::alerting::channels::discovery::{self, DISCOVERY_MIN_SPACING, FIND_MIN_SPACING};
use crate::alerting::channels::telegram::{Chat, FindFailure, FindQuery, Targets as ChatTargets};
use crate::alerting::channels::{Attempt, Class, channel_type as type_of};
use crate::config::{ChannelConfig, ChannelKind, DiscordTarget};
use crate::server::ctx::{Ctx, Request};
use crate::server::error::{ApiError, Code};
use crate::server::response::{Response, json_response};
use crate::server::state::Services;
use http::StatusCode;
use hune_core::alert::message::{ChannelType, delivery_text};
use hune_core::alert::state::RowStatus;
use hune_core::document::TextEnum;
use hune_core::time::UtcMillis;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

// ------------------------------------------------------------------ the type and the role of a channel (28.1)

/// The type of the channel `name` (28.1), or `None` for a name that the configuration does not hold now.
pub fn channel_type(keys: &crate::config::AlertingEnabled, name: &str) -> Option<ChannelType> {
    keys.channels.iter().find(|c| c.name == name).map(|c| type_of(&c.kind))
}

/// The role of a block `channel` (28.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// A bot with no lock: a block of the type `telegram` with no `chat_id`, or of the type `discord` with the bot form
    /// and no `channel_id`. The destination is in the alert.
    Bot,
    /// A block of the type `telegram` or `discord` with a lock of the operator (`chat_id` or `channel_id`).
    Locked,
    /// Each other block: `portal`, `webhook`, `email`, and a Discord webhook.
    Fixed,
}

/// The role of a block (28.1).
pub fn role_of(c: &ChannelConfig) -> Role {
    match &c.kind {
        ChannelKind::Telegram { chat_id: None, .. }
        | ChannelKind::Discord { target: DiscordTarget::Bot { channel_id: None, .. } } => Role::Bot,
        ChannelKind::Telegram { chat_id: Some(_), .. }
        | ChannelKind::Discord { target: DiscordTarget::Bot { channel_id: Some(_), .. } } => Role::Locked,
        _ => Role::Fixed,
    }
}

/// The channel of the path, or `404 not_found` with no question for a name that the configuration does not hold
/// (27.13 rule 8).
pub fn path_channel<'a>(ctx: &Ctx, keys: &'a crate::config::AlertingEnabled) -> Result<&'a ChannelConfig, ApiError> {
    let name = ctx.params.get("name").unwrap_or("");
    keys.channels.iter().find(|c| c.name == name).ok_or_else(|| ApiError::not_found("No such channel."))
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

#[derive(Serialize)]
struct FolderRef {
    id: String,
    title: String,
}

/// One item of `used_by` (30.17): an alert, and the destination of the item of `notify` that names the channel.
#[derive(Serialize)]
struct UsedBy {
    uid: String,
    title: String,
    folder: FolderRef,
    to: Option<String>,
    label: Option<String>,
}

#[derive(Serialize)]
struct ChannelItem<'a> {
    name: &'a str,
    #[serde(rename = "type")]
    kind: &'static str,
    label: &'a str,
    role: &'static str,
    locked: bool,
    writable: bool,
    last_send: Option<LastSend>,
    used_by: Vec<UsedBy>,
    used_by_alerts: usize,
    used_by_destinations: usize,
    used_by_more: usize,
}

#[derive(Serialize)]
struct ChannelList<'a> {
    alerting: AlertingMember,
    items: Vec<ChannelItem<'a>>,
}

/// The use of each channel in the stored alerts that the subject can read (30.17): the items of `notify` that name the
/// channel, sorted by the folder id, the uid, then `to`, in byte order. A stored alert that is not valid is absent. An
/// alert that the display filter of 27.14 hides is absent, so the answer never names an alert that the subject cannot
/// read. One alert and one destination give one item.
async fn uses(
    ctx: &Ctx,
    services: &Services,
    shown: &[&ChannelConfig],
) -> Result<HashMap<String, Vec<UsedBy>>, ApiError> {
    let names: HashSet<&str> = shown.iter().map(|c| c.name.as_str()).collect();
    let entries: Vec<_> = services
        .catalog
        .alerts()
        .into_iter()
        .filter(|e| common::valid_alert(e).is_some_and(|a| a.channels().any(|c| names.contains(c))))
        .collect();
    let mut out: HashMap<String, Vec<UsedBy>> = HashMap::new();
    if entries.is_empty() {
        return Ok(out);
    }
    let readable = super::visibility::readable_uids(ctx, services, entries.iter().map(|e| e.uid().as_str())).await?;
    let titles: HashMap<String, String> = services
        .catalog
        .folders()
        .into_iter()
        .map(|f| (f.id.as_str().to_owned(), f.title.as_str().to_owned()))
        .collect();
    let mut rows: Vec<(String, String, String, UsedBy)> = Vec::new();
    for entry in &entries {
        if !readable.get(entry.uid().as_str()).copied().unwrap_or(false) {
            continue;
        }
        let Some(alert) = common::valid_alert(entry) else { continue };
        let folder = entry.folder().as_str();
        let folder_title = titles.get(folder).cloned().unwrap_or_else(|| folder.to_owned());
        for item in alert.items().filter(|i| names.contains(i.channel())) {
            let to = item.to().map(str::to_owned);
            rows.push((
                item.channel().to_owned(),
                to.clone().unwrap_or_default(),
                folder.to_owned(),
                UsedBy {
                    uid: entry.uid().as_str().to_owned(),
                    title: alert.title.clone(),
                    folder: FolderRef { id: folder.to_owned(), title: folder_title.clone() },
                    to,
                    label: item.label().map(str::to_owned),
                },
            ));
        }
    }
    // The order of 30.17: the folder id, the uid, then `to`, in byte order. One item for each alert and destination.
    rows.sort_by(|a, b| {
        (a.0.as_bytes(), a.2.as_bytes(), a.3.uid.as_bytes(), a.1.as_bytes()).cmp(&(
            b.0.as_bytes(),
            b.2.as_bytes(),
            b.3.uid.as_bytes(),
            b.1.as_bytes(),
        ))
    });
    rows.dedup_by(|b, a| a.0 == b.0 && a.1 == b.1 && a.3.uid == b.3.uid && a.3.to == b.3.to);
    for (channel, _, _, item) in rows {
        out.entry(channel).or_default().push(item);
    }
    Ok(out)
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
    let last: HashMap<String, hune_store::state::ChannelLast> = match ctx.state.alert_api() {
        Some(api) if alerting.readable() && !shown_names.is_empty() => {
            match common::state_result(&ctx, api.alert_channel_last(&shown_names, max).await) {
                Ok(list) => list.into_iter().map(|l| (l.channel.clone(), l)).collect(),
                Err(_) => HashMap::new(),
            }
        }
        _ => HashMap::new(),
    };
    // `writable` follows the display question `alert.channel.write` for a bot with no lock (27.14, 30.17).
    let bots: Vec<String> = shown.iter().filter(|c| role_of(c) == Role::Bot).map(|c| c.name.clone()).collect();
    let rights: HashMap<&str, bool> = if bots.is_empty() {
        HashMap::new()
    } else {
        bots.iter().map(String::as_str).zip(gate::channels_write(&ctx, &bots).await?).collect()
    };
    let mut used = match common::services(&ctx) {
        Ok(services) => uses(&ctx, services, &shown).await?,
        Err(_) => HashMap::new(),
    };
    let items = shown
        .iter()
        .map(|c| {
            let ty = type_of(&c.kind);
            let role = role_of(c);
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
            let all = used.remove(&c.name).unwrap_or_default();
            let used_by_alerts = all.iter().map(|u| u.uid.as_str()).collect::<HashSet<_>>().len();
            let used_by_destinations = all.iter().filter_map(|u| u.to.as_deref()).collect::<HashSet<_>>().len();
            let used_by_more = all.len().saturating_sub(MAX_USED_BY);
            let used_by: Vec<UsedBy> = all.into_iter().take(MAX_USED_BY).collect();
            ChannelItem {
                name: &c.name,
                kind: ty.as_str(),
                label: &c.label,
                role: if role == Role::Bot { "bot" } else { "fixed" },
                locked: role == Role::Locked,
                writable: role == Role::Bot && rights.get(c.name.as_str()).copied().unwrap_or(false),
                last_send,
                used_by,
                used_by_alerts,
                used_by_destinations,
                used_by_more,
            }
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
    destination: Option<SendDestination>,
    detail: Option<String>,
    text: Option<String>,
}

/// The destination that the pair of a row froze (30.17): `null` for a row of a fixed channel.
#[derive(Serialize)]
struct SendDestination {
    to: String,
    label: Option<String>,
}

#[derive(Serialize)]
struct SendList<'a> {
    channel: &'a str,
    items: Vec<SendItem>,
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
    let api = common::state_api(&ctx)?;
    let examined = i64::try_from(MAX_ROWS_EXAMINED).unwrap_or(5_000);
    let limit = i64::try_from(limit).unwrap_or(100);
    let rows = common::state_result(&ctx, api.alert_channel_sends(&channel.name, failed_only, limit, examined).await)?;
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
                destination: (!r.row.dest.is_empty())
                    .then(|| SendDestination { to: r.row.dest.clone(), label: r.row.dest_label.clone() }),
                detail: delivery_text(&r.row.delivery(email)),
                text: if read { r.row.body.clone() } else { None },
            }
        })
        .collect();
    Ok(json_response(StatusCode::OK, &SendList { channel: &channel.name, items }))
}

// ------------------------------------------------------------------ the sender of the channel clients (28.10, 28.6, 28.7)

/// The future of one test send: the success, or the class, the status and the remote code of the failure (28.10 rule
/// 7).
pub type TestFuture<'a> = Pin<Box<dyn Future<Output = Attempt> + Send + 'a>>;

/// What one test send puts in the message (28.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestSend<'a> {
    /// The fixed test text of a fixed channel (28.10 rule 4).
    Fixed,
    /// This text goes to the destination `to` of a bot. For a block with a lock and for a fixed channel, `to` is
    /// `None` and the target of the block applies.
    Text {
        /// The text: the fixed text of a bot page (28.10 rule 5), or the real message of a draft (28.10 rule 6).
        text: &'a str,
        /// The id of the Discord channel or of the Telegram chat for a bot with no lock.
        to: Option<&'a str>,
    },
}

/// The future of one read of the Discord targets of a bot: `None` for a name with no bot client.
pub type DiscoverFuture<'a> =
    Pin<Box<dyn Future<Output = Option<Result<discord::Targets, discovery::Failure>>> + Send + 'a>>;

/// The future of one read of the chats of a Telegram bot: `None` for a name with no Telegram client.
pub type ChatsFuture<'a> = Pin<Box<dyn Future<Output = Option<Result<ChatTargets, discovery::Failure>>> + Send + 'a>>;

/// The future of one find of a Telegram chat: `None` for a name with no Telegram client.
pub type FindFuture<'a> = Pin<Box<dyn Future<Output = Option<Result<Chat, FindFailure>>> + Send + 'a>>;

/// The reach of the routes to the channel clients of section 28. A route never holds a token: the sender does.
/// `alerting::dispatch::ChannelTests` is the sender of a pod with the module on.
pub trait TestSender: Send + Sync {
    /// Sends one test message of `channel` at the time `at`, with one attempt and the `timeout` of the channel. It
    /// writes no state (28.10 rule 2).
    fn send<'a>(&'a self, channel: &'a ChannelConfig, at: UtcMillis, what: TestSend<'a>) -> TestFuture<'a>;

    /// Reads the Discord channels that the bot of `channel` can use (28.7 rule 14). `None` when the sender has no
    /// client for the channel.
    fn discover<'a>(&'a self, _channel: &'a str) -> DiscoverFuture<'a> {
        Box::pin(async { None })
    }

    /// Reads the Telegram chats that the bot of `channel` can use (28.6 rule 11). `None` when the sender has no
    /// client for the channel.
    fn discover_chats<'a>(&'a self, _channel: &'a str) -> ChatsFuture<'a> {
        Box::pin(async { None })
    }

    /// Finds one Telegram chat for the bot of `channel` (28.6 rule 14). `None` when the sender has no client for the
    /// channel.
    fn find_chat<'a>(&'a self, _channel: &'a str, _query: &'a FindQuery) -> FindFuture<'a> {
        Box::pin(async { None })
    }
}

/// The sender of the state before `alerting::start` gives the sender of the channel clients: each test fails with the
/// class `connect`, and nothing leaves Hune.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoTestSender;

impl TestSender for NoTestSender {
    fn send<'a>(&'a self, _channel: &'a ChannelConfig, _at: UtcMillis, _what: TestSend<'a>) -> TestFuture<'a> {
        Box::pin(async { Attempt::no_answer(Class::Connect) })
    }
}

// ------------------------------------------------------------------ the places of the requests (30.21)

/// The places of one kind of request (30.21): a number for the instance, one for each channel, and the time of the last
/// accepted request of each channel on `mono()` for each kind of spacing (28.10 rule 10, 28.6, 28.7 rule 14). The
/// tests have one spacing. The reads of the targets have two: the list and the find share the place of the channel, and
/// each has its own spacing.
pub struct Places {
    instance: Arc<Semaphore>,
    spacings: &'static [Duration],
    what: &'static [&'static str],
    channels: Mutex<HashMap<String, Entry>>,
}

/// The state of one channel in [`Places`].
#[derive(Default)]
struct Entry {
    busy: bool,
    last: [Option<Instant>; 2],
}

/// The kind of a read of the targets: the list of the places, and the find of a chat.
pub const LIST: usize = 0;
/// The find of a chat (30.17).
pub const FIND: usize = 1;

/// The spacings of the reads of the targets: `DISCOVERY_MIN_SPACING` and `FIND_MIN_SPACING`.
static READ_SPACINGS: [Duration; 2] = [DISCOVERY_MIN_SPACING, FIND_MIN_SPACING];
/// The spacing of the tests: `TEST_MIN_SPACING`.
static TEST_SPACINGS: [Duration; 1] = [TEST_MIN_SPACING];

impl Places {
    /// The places of the tests: `MAX_INFLIGHT_CHANNEL_TESTS` and `TEST_MIN_SPACING`.
    pub fn tests() -> Places {
        Places::new(MAX_INFLIGHT_CHANNEL_TESTS, &TEST_SPACINGS, &["A test of this channel"])
    }

    /// The places of the reads of the targets: `MAX_INFLIGHT_CHANNEL_DISCOVERIES`, `DISCOVERY_MIN_SPACING` for the
    /// list and `FIND_MIN_SPACING` for the find.
    pub fn discoveries() -> Places {
        Places::new(
            MAX_INFLIGHT_CHANNEL_DISCOVERIES,
            &READ_SPACINGS,
            &["A read of the targets of this channel", "A find of a chat for this channel"],
        )
    }

    fn new(max: usize, spacings: &'static [Duration], what: &'static [&'static str]) -> Places {
        Places { instance: Arc::new(Semaphore::new(max)), spacings, what, channels: Mutex::new(HashMap::new()) }
    }
}

/// The places of one accepted request. The place of the channel is free again when the value drops.
pub struct Place<'a> {
    places: &'a Places,
    channel: String,
    _instance: OwnedSemaphorePermit,
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        let mut map = self.places.channels.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(entry) = map.get_mut(&self.channel) {
            entry.busy = false;
        }
    }
}

impl Places {
    /// Takes the places of a request of the kind `kind`, or gives `503 server_busy`: no place of the instance, a
    /// request of the channel in flight, or a request before the spacing of its kind, with the seconds that remain in
    /// `Retry-After`. The time of the last accepted request of the kind counts from the accept, and the module never
    /// enforces a spacing itself: the route does.
    pub fn take(&self, channel: &str, kind: usize) -> Result<Place<'_>, ApiError> {
        let what = self.what.get(kind).copied().unwrap_or("A request");
        let busy = || ApiError::new(Code::ServerBusy, format!("{what} is in flight, or the instance is busy."));
        let spacing = self.spacings.get(kind).copied().unwrap_or_default();
        let mut map = self.channels.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = map.entry(channel.to_owned()).or_default();
        if entry.busy {
            return Err(busy());
        }
        if let Some(last) = entry.last.get(kind).copied().flatten() {
            let gone = last.elapsed();
            if gone < spacing {
                let left = (spacing - gone).as_millis().div_ceil(1_000);
                let mut e = ApiError::new(
                    Code::ServerBusy,
                    format!("{what} was accepted less than {} s ago.", spacing.as_secs()),
                );
                e.retry_after = Some(u32::try_from(left).unwrap_or(u32::MAX).max(1));
                return Err(e);
            }
        }
        let permit = self.instance.clone().try_acquire_owned().map_err(|_| busy())?;
        // The request is accepted: the spacing counts from now (28.10 rule 10).
        entry.busy = true;
        if let Some(slot) = entry.last.get_mut(kind) {
            *slot = Some(Instant::now());
        }
        Ok(Place { places: self, channel: channel.to_owned(), _instance: permit })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spacing_of_the_tests_of_one_channel() {
        let places = Places::tests();
        let first = places.take("ops", 0).unwrap();
        // A test in flight holds the place of its channel.
        assert_eq!(places.take("ops", 0).err().unwrap().code, Code::ServerBusy);
        drop(first);
        let e = places.take("ops", 0).err().unwrap();
        assert_eq!(e.code, Code::ServerBusy);
        assert!((1..=10).contains(&e.retry_after.unwrap()));
        // Another channel has its own place, and the instance has four places.
        let a = places.take("a", 0).unwrap();
        let b = places.take("b", 0).unwrap();
        let c = places.take("c", 0).unwrap();
        let d = places.take("d", 0).unwrap();
        assert_eq!(places.take("e", 0).err().unwrap().code, Code::ServerBusy);
        drop((a, b, c, d));
    }

    #[test]
    fn the_list_and_the_find_share_the_place_and_keep_their_spacing() {
        let places = Places::discoveries();
        let list = places.take("bot", LIST).unwrap();
        // The find waits for the read in flight.
        assert_eq!(places.take("bot", FIND).err().unwrap().code, Code::ServerBusy);
        drop(list);
        // A second list is before its spacing of 5 s. The find has its own time, and it was never accepted.
        let e = places.take("bot", LIST).err().unwrap();
        assert!((1..=5).contains(&e.retry_after.unwrap()));
        let find = places.take("bot", FIND).unwrap();
        drop(find);
        let e = places.take("bot", FIND).err().unwrap();
        assert!((1..=2).contains(&e.retry_after.unwrap()));
        // The instance has two places.
        let a = places.take("a", LIST).unwrap();
        let b = places.take("b", LIST).unwrap();
        assert_eq!(places.take("c", LIST).err().unwrap().code, Code::ServerBusy);
        drop((a, b));
    }

    #[test]
    fn the_role_of_each_block_is_in_28_1() {
        use crate::config::Secret;
        let block =
            |kind| ChannelConfig { name: "x".to_owned(), label: "X".to_owned(), timeout: Duration::from_secs(5), kind };
        let telegram = |chat: Option<&str>| {
            block(ChannelKind::Telegram {
                base_url: "https://127.0.0.1:9".to_owned(),
                bot_token: Secret::new("t".to_owned()),
                chat_id: chat.map(str::to_owned),
            })
        };
        let discord = |id: Option<&str>| {
            block(ChannelKind::Discord {
                target: DiscordTarget::Bot {
                    base_url: "https://127.0.0.1:9".to_owned(),
                    bot_token: Secret::new("t".to_owned()),
                    channel_id: id.map(str::to_owned),
                },
            })
        };
        assert_eq!(role_of(&telegram(None)), Role::Bot);
        assert_eq!(role_of(&telegram(Some("-1"))), Role::Locked);
        assert_eq!(role_of(&discord(None)), Role::Bot);
        assert_eq!(role_of(&discord(Some("5"))), Role::Locked);
        let hook = block(ChannelKind::Discord {
            target: DiscordTarget::Webhook { url: Secret::new("https://127.0.0.1:9/api/webhooks/1/t".to_owned()) },
        });
        assert_eq!(role_of(&hook), Role::Fixed);
    }
}
