// SPDX-License-Identifier: MIT OR Apache-2.0
//! The channel routes (30.17): the list of the channels, the last sends of one channel and the test of a channel, and
//! the delivery text of 28.9 rule 8.
//!
//! The test send is the work of the channel clients of section 28. The route reaches them through the trait
//! [`TestSender`]: the server state holds the sender of the build. A build with no channel client has
//! [`NoTestSender`], whose send fails with the class `connect`.

use super::common::{self, rfc3339};
use super::gate;
use super::limits::{MAX_CHANNEL_SENDS, MAX_INFLIGHT_CHANNEL_TESTS, MAX_ROWS_EXAMINED, TEST_MIN_SPACING};
use super::status::{self, AlertingMember};
use crate::config::{ChannelConfig, ChannelKind};
use crate::server::ctx::{Ctx, Request};
use crate::server::error::{ApiError, Code};
use crate::server::json::{Shape, parse_and_check};
use crate::server::response::{Response, json_response};
use http::StatusCode;
use hune_core::time::UtcMillis;
use hune_store::postgres::alert_api::OutboxRead;
use serde::Serialize;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

// ------------------------------------------------------------------ the delivery text (28.9 rule 8)

/// The type of a channel (28.1), or `None` for a name that the configuration does not hold now.
pub fn channel_type(keys: &crate::config::AlertingEnabled, name: &str) -> Option<&'static str> {
    keys.channels.iter().find(|c| c.name == name).map(|c| kind_name(&c.kind))
}

/// The name of the type of a channel (28.1).
pub fn kind_name(kind: &ChannelKind) -> &'static str {
    match kind {
        ChannelKind::Portal { .. } => "portal",
        ChannelKind::Webhook { .. } => "webhook",
        ChannelKind::Telegram { .. } => "telegram",
        ChannelKind::Discord { .. } => "discord",
        ChannelKind::Email { .. } => "email",
    }
}

/// The span of the attempts of a row (28.9 rule 8): `<n> s` below 60 s, else `<n> min`, rounded to the nearest whole
/// number, a half up.
fn span_text(ms: i64) -> String {
    let ms = ms.max(0);
    if ms < 60_000 { format!("{} s", (ms + 500) / 1_000) } else { format!("{} min", (ms + 30_000) / 60_000) }
}

/// The delivery text of a row that ended (28.9 rule 8), or `None` for a row that waits. `email` is true for a row of a
/// channel of the type `email`: its answer is an SMTP reply.
pub fn delivery_text(row: &OutboxRead, email: bool) -> Option<String> {
    match row.status.as_str() {
        "suppressed" | "cancelled" => return Some(format!("not sent: {}", row.detail.as_deref().unwrap_or(""))),
        "sent" | "failed" => {}
        _ => return None,
    }
    let answer = match row.last_status {
        Some(s) => {
            let word = if email { "SMTP" } else { "status" };
            match &row.remote_code {
                Some(code) => format!("{word} {s} {code}"),
                None => format!("{word} {s}"),
            }
        }
        None => row.detail.clone().unwrap_or_default(),
    };
    let k = row.attempts;
    let attempts = if k == 1 { "1 attempt".to_owned() } else { format!("{k} attempts") };
    let span = match (k >= 2, row.first_attempt_at, row.finished_at) {
        (true, Some(first), Some(end)) => format!(" in {}", span_text(end.as_millis() - first.as_millis())),
        _ => String::new(),
    };
    let last = if row.status == "failed" && row.final_failure { ": final" } else { "" };
    Some(format!("{answer}, {attempts}{span}{last}"))
}

// ------------------------------------------------------------------ the list (30.17)

#[derive(Serialize)]
struct LastSend {
    word: Option<String>,
    result: String,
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
            let kind = kind_name(&c.kind);
            let last_send = last.get(&c.name).and_then(|l| {
                let row = l.last.as_ref()?;
                let failed_in_a_row = l.recent.iter().take_while(|s| *s == "failed").count() as u64;
                Some(LastSend {
                    word: row.word.clone(),
                    result: row.status.clone(),
                    ended_at: row.finished_at.map(rfc3339),
                    detail: delivery_text(row, kind == "email"),
                    failed_in_a_row,
                })
            });
            ChannelItem { name: &c.name, kind, label: &c.label, last_send }
        })
        .collect();
    Ok(json_response(StatusCode::OK, &ChannelList { alerting, items }))
}

// ------------------------------------------------------------------ the sends of a channel (30.17)

#[derive(Serialize)]
struct SendItem {
    ended_at: Option<String>,
    status: String,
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
    let email = kind_name(&channel.kind) == "email";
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
                status: r.row.status.clone(),
                uid: r.uid.clone(),
                title,
                word: r.row.word.clone(),
                detail: delivery_text(&r.row, email),
                text: if read { r.row.body.clone() } else { None },
            }
        })
        .collect();
    Ok(json_response(StatusCode::OK, &SendList { channel: &channel.name, items }))
}

// ------------------------------------------------------------------ the test (28.10, 30.17)

/// The outcome of one test attempt (28.10 rule 7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TestOutcome {
    /// The channel took the message.
    Sent,
    /// The attempt failed: the class of 28.9, the HTTP status or the SMTP reply, and the remote code of 28.9 rule 7.
    Failed { class: String, status: Option<u16>, remote_code: Option<String> },
}

/// The future of one test send.
pub type TestFuture<'a> = Pin<Box<dyn Future<Output = TestOutcome> + Send + 'a>>;

/// The test send of 28.10: one attempt of the fixed test text with the key and the timeout of the channel. It writes
/// no state. The channel clients of section 28 give the sender of the build.
pub trait TestSender: Send + Sync {
    /// Sends the test message of `channel` at the time `at`.
    fn send<'a>(&'a self, channel: &'a ChannelConfig, at: UtcMillis) -> TestFuture<'a>;
}

/// The sender of a build with no channel client: each test fails with the class `connect`, and nothing leaves Hune.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoTestSender;

impl TestSender for NoTestSender {
    fn send<'a>(&'a self, _channel: &'a ChannelConfig, _at: UtcMillis) -> TestFuture<'a> {
        Box::pin(async { TestOutcome::Failed { class: "connect".to_owned(), status: None, remote_code: None } })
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
    let outcome = ctx.state.test_sender().send(channel, at).await;
    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let kind = kind_name(&channel.kind);
    let result = if matches!(outcome, TestOutcome::Sent) { "ok" } else { "failed" };
    ctx.state.metrics.alert.channel_tests.inc(&[channel.name.as_str(), result]);
    let event = |name: &'static str, level| {
        ctx.state
            .logger
            .event(level, name)
            .request_id(&ctx.request_id)
            .field("channel", channel.name.as_str())
            .field("channel_type", kind)
            .field("kind", "test")
            .field("duration_ms", elapsed_ms)
    };
    match outcome {
        TestOutcome::Sent => {
            event("notification.sent", crate::config::LogLevel::Info).emit();
            let answer = TestAnswer { channel: &channel.name, kind, sent: true, at: rfc3339(at), elapsed_ms };
            Ok(json_response(StatusCode::OK, &answer))
        }
        TestOutcome::Failed { class, status, remote_code } => {
            event("notification.failed", crate::config::LogLevel::Warn)
                .field("final", true)
                .field("class", class.as_str())
                .field("status", status.map_or(serde_json::Value::Null, serde_json::Value::from))
                .field("remote_code", remote_code.as_deref().map_or(serde_json::Value::Null, serde_json::Value::from))
                .emit();
            let message = match status {
                Some(s) => format!("The test message did not reach the channel: status {s}, class {class}."),
                None => format!("The test message did not reach the channel: class {class}."),
            };
            Err(ApiError::new(Code::ChannelFailed, message)
                .with("channel", channel.name.clone())
                .with("reason", class)
                .with("status", status.map_or(serde_json::Value::Null, serde_json::Value::from))
                .with("remote_code", remote_code.map_or(serde_json::Value::Null, serde_json::Value::from)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(
        status: &str,
        attempts: i64,
        last_status: Option<i64>,
        code: Option<&str>,
        detail: Option<&str>,
    ) -> OutboxRead {
        OutboxRead {
            id: "x".into(),
            incident: "y".into(),
            channel: "c".into(),
            seq: 0,
            kind: "opened".into(),
            step: 1,
            level: "warning".into(),
            word: Some("FIRING".into()),
            status: status.into(),
            created_at: UtcMillis::from_millis(0),
            due_at: UtcMillis::from_millis(0),
            attempts,
            first_attempt_at: (attempts > 0).then(|| UtcMillis::from_millis(1_000)),
            last_attempt_at: (attempts > 0).then(|| UtcMillis::from_millis(1_000)),
            last_status,
            remote_code: code.map(str::to_owned),
            final_failure: false,
            targets: None,
            detail: detail.map(str::to_owned),
            body: None,
            finished_at: Some(UtcMillis::from_millis(1_000)),
        }
    }

    /// The examples of 28.9 rule 8.
    #[test]
    fn the_delivery_texts_of_28_9() {
        assert_eq!(delivery_text(&row("sent", 1, Some(201), None, None), false).unwrap(), "status 201, 1 attempt");
        assert_eq!(delivery_text(&row("sent", 1, Some(250), None, None), true).unwrap(), "SMTP 250, 1 attempt");
        let mut r = row("failed", 1, Some(403), Some("forbidden_group"), Some("status"));
        r.final_failure = true;
        assert_eq!(delivery_text(&r, false).unwrap(), "status 403 forbidden_group, 1 attempt: final");
        let mut r = row("failed", 6, Some(502), None, Some("status"));
        r.finished_at = Some(UtcMillis::from_millis(1_000 + 9 * 60_000 + 10_000));
        assert_eq!(delivery_text(&r, false).unwrap(), "status 502, 6 attempts in 9 min");
        let mut r = row("failed", 2, None, None, Some("timeout"));
        r.finished_at = Some(UtcMillis::from_millis(1_000 + 10_500));
        assert_eq!(delivery_text(&r, false).unwrap(), "timeout, 2 attempts in 11 s");
        let mut r = row("failed", 0, None, None, Some("unknown_channel"));
        r.final_failure = true;
        r.first_attempt_at = None;
        assert_eq!(delivery_text(&r, false).unwrap(), "unknown_channel, 0 attempts: final");
        assert_eq!(
            delivery_text(&row("suppressed", 0, None, None, Some("silenced")), false).unwrap(),
            "not sent: silenced"
        );
        assert_eq!(delivery_text(&row("pending", 0, None, None, None), false), None);
    }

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
