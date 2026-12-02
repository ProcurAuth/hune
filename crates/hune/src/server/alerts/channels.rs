// SPDX-License-Identifier: MIT OR Apache-2.0
//! The channel routes (30.17): the list of the channels, the last sends of one channel and the test of a channel.
//!
//! The test send is the work of the channel clients of section 28. The route reaches them through the trait
//! [`TestSender`]: `alerting::start` gives the server state the sender of the channel clients
//! (`alerting::dispatch::ChannelTests`). Until then, the state holds [`NoTestSender`], whose send fails with the class
//! `connect`. The delivery text of 28.9 rule 8 is `hune_core::alert::message::delivery_text`.

use super::common::{self, rfc3339};
use super::gate;
use super::limits::{MAX_CHANNEL_SENDS, MAX_INFLIGHT_CHANNEL_TESTS, MAX_ROWS_EXAMINED, TEST_MIN_SPACING};
use super::status::{self, AlertingMember};
use crate::alerting::channels::{Attempt, Class, channel_type as type_of};
use crate::config::ChannelConfig;
use crate::server::ctx::{Ctx, Request};
use crate::server::error::{ApiError, Code};
use crate::server::json::{Shape, parse_and_check};
use crate::server::response::{Response, json_response};
use http::StatusCode;
use hune_core::alert::message::{ChannelType, delivery_text};
use hune_core::alert::state::RowStatus;
use hune_core::document::TextEnum;
use hune_core::time::UtcMillis;
use serde::Serialize;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

// ------------------------------------------------------------------ the type of a channel (28.1)

/// The type of the channel `name` (28.1), or `None` for a name that the configuration does not hold now.
pub fn channel_type(keys: &crate::config::AlertingEnabled, name: &str) -> Option<ChannelType> {
    keys.channels.iter().find(|c| c.name == name).map(|c| type_of(&c.kind))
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
struct ChannelItem<'a> {
    name: &'a str,
    #[serde(rename = "type")]
    kind: &'static str,
    label: &'a str,
    last_send: Option<LastSend>,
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
    let items = shown
        .iter()
        .map(|c| {
            let ty = type_of(&c.kind);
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
            ChannelItem { name: &c.name, kind: ty.as_str(), label: &c.label, last_send }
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
    /// Sends the test message of `channel` at the time `at`.
    fn send<'a>(&'a self, channel: &'a ChannelConfig, at: UtcMillis) -> TestFuture<'a>;
}

/// The sender of the state before `alerting::start` gives the sender of the channel clients: each test fails with the
/// class `connect`, and nothing leaves Hune.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoTestSender;

impl TestSender for NoTestSender {
    fn send<'a>(&'a self, _channel: &'a ChannelConfig, _at: UtcMillis) -> TestFuture<'a> {
        Box::pin(async { Attempt::no_answer(Class::Connect) })
    }
}

/// The places of the tests (30.21): `MAX_INFLIGHT_CHANNEL_TESTS` for the instance, one for each channel, and the time
/// of the last accepted test of each channel on `mono()` (28.10 rule 8).
pub struct TestPlaces {
    instance: Arc<Semaphore>,
    channels: Mutex<HashMap<String, (bool, Option<Instant>)>>,
}

impl Default for TestPlaces {
    fn default() -> Self {
        TestPlaces {
            instance: Arc::new(Semaphore::new(MAX_INFLIGHT_CHANNEL_TESTS)),
            channels: Mutex::new(HashMap::new()),
        }
    }
}

/// The places of one accepted test. The place of the channel is free again when the value drops.
struct TestPlace<'a> {
    places: &'a TestPlaces,
    channel: String,
    _instance: OwnedSemaphorePermit,
}

impl Drop for TestPlace<'_> {
    fn drop(&mut self) {
        let mut map = self.places.channels.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(entry) = map.get_mut(&self.channel) {
            entry.0 = false;
        }
    }
}

impl TestPlaces {
    /// Takes the places of a test, or gives `503 server_busy`: no place of the instance, a test of the channel in
    /// flight, or a test before `TEST_MIN_SPACING` with the seconds that remain in `Retry-After`.
    fn take(&self, channel: &str) -> Result<TestPlace<'_>, ApiError> {
        let busy = || ApiError::new(Code::ServerBusy, "Too many tests of a channel are in flight.");
        let mut map = self.channels.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = map.entry(channel.to_owned()).or_insert((false, None));
        if entry.0 {
            return Err(busy());
        }
        if let Some(last) = entry.1 {
            let gone = last.elapsed();
            if gone < TEST_MIN_SPACING {
                let left = (TEST_MIN_SPACING - gone).as_millis().div_ceil(1_000);
                let mut e = ApiError::new(Code::ServerBusy, "A test of this channel was sent less than 10 s ago.");
                e.retry_after = Some(u32::try_from(left).unwrap_or(u32::MAX).max(1));
                return Err(e);
            }
        }
        let permit = self.instance.clone().try_acquire_owned().map_err(|_| busy())?;
        // The test is accepted: the spacing counts from now (28.10 rule 8).
        *entry = (true, Some(Instant::now()));
        Ok(TestPlace { places: self, channel: channel.to_owned(), _instance: permit })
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

/// `POST /api/channels/{name}/test` (30.17, 28.10): `channel.notify` on C(name). The body is the empty object.
pub async fn test(ctx: Ctx, req: Request) -> Result<Response, ApiError> {
    static EMPTY: Shape = Shape::Object(&[]);
    parse_and_check(&req.body, &EMPTY, &[])?;
    let keys = common::keys(&ctx)?;
    let channel = path_channel(&ctx, keys)?;
    gate::channel(&ctx, &channel.name).await?;
    let places = ctx.state.channel_tests();
    let _place = places.take(&channel.name)?;
    let at = common::now();
    let started = Instant::now();
    let attempt = ctx.state.test_sender().send(channel, at).await;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spacing_of_the_tests_of_one_channel() {
        let places = TestPlaces::default();
        let first = places.take("ops").unwrap();
        // A test in flight holds the place of its channel.
        assert_eq!(places.take("ops").err().unwrap().code, Code::ServerBusy);
        drop(first);
        let e = places.take("ops").err().unwrap();
        assert_eq!(e.code, Code::ServerBusy);
        assert!((1..=10).contains(&e.retry_after.unwrap()));
        // Another channel has its own place, and the instance has four places.
        let a = places.take("a").unwrap();
        let b = places.take("b").unwrap();
        let c = places.take("c").unwrap();
        let d = places.take("d").unwrap();
        assert_eq!(places.take("e").err().unwrap().code, Code::ServerBusy);
        drop((a, b, c, d));
    }
}
