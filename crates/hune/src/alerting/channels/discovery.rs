// SPDX-License-Identifier: MIT OR Apache-2.0
//! What the discovery of a Discord bot (28.7) and of a Telegram bot (28.6) share: the bounds of 26.2, the failures, the
//! names of other people, the labels and one request with its limits.
//!
//! The module is strict and bounded. Each answer has at most [`DISCOVERY_RESPONSE_MAX`] bytes. A list that passes a
//! bound is an error, never a cut list. The names are text of other people: [`clean_name`] removes the control
//! characters and cuts the name to [`NAME_MAX_CHARS`] characters. No log line, no event and no error text of this
//! module holds a token, a name or an id (28.2 rule 10).

use super::http::{self, Answer, RequestError, Target};
use super::{Class, user_agent};
use crate::config::LogLevel;
use crate::log::Logger;
use serde_json::Value;
use std::future::Future;
use std::time::Duration;
use tokio_rustls::TlsConnector;

/// `DISCOVERY_MAX_GUILDS`: the most guilds of the bot that Hune accepts (26.2).
pub const DISCOVERY_MAX_GUILDS: usize = 100;
/// `DISCOVERY_MAX_CHANNELS`: the most channels that the discovery keeps, all guilds together (26.2). A category counts
/// when it holds a kept channel, and each channel of the category counts too.
pub const DISCOVERY_MAX_CHANNELS: usize = 1_000;
/// `DISCOVERY_MAX_CHATS`: the most chats that the list of a Telegram bot keeps (26.2).
pub const DISCOVERY_MAX_CHATS: usize = 200;
/// `DISCOVERY_RESPONSE_MAX`: the most bytes of one answer of Discord or of Telegram in the discovery (26.2).
pub const DISCOVERY_RESPONSE_MAX: usize = 2_097_152;
/// `DISCOVERY_BUDGET`: the longest time of one discovery, all its requests together (26.2).
pub const DISCOVERY_BUDGET: Duration = Duration::from_secs(30);
/// `DISCOVERY_RETRY_AFTER_MAX`: the largest `Retry-After` that the routes give for a `429`, in seconds (26.2).
pub const DISCOVERY_RETRY_AFTER_MAX: u32 = 60;
/// `DISCOVERY_MIN_SPACING`: the least time between two accepted reads of the targets of one channel (26.2).
pub const DISCOVERY_MIN_SPACING: Duration = Duration::from_secs(5);
/// `UPDATES_WINDOW`: the age of the updates that the list of a Telegram bot reads. The Bot API keeps an update for
/// this time (26.2, 28.6 rule 12). Hune reads no older update because the service keeps none.
pub const UPDATES_WINDOW: Duration = Duration::from_secs(24 * 3_600);
/// `FIND_MIN_SPACING`: the least time between two accepted finds of a chat for one channel (26.2).
pub const FIND_MIN_SPACING: Duration = Duration::from_secs(2);
/// `FIND_QUERY_MAX`: the most characters of the text of a find (26.2, 30.17).
pub const FIND_QUERY_MAX: usize = 64;
/// The most characters of the name of a guild, a channel, a category or a chat (28.6 rule 16, 28.7 rule 16).
pub const NAME_MAX_CHARS: usize = 100;
/// The most characters of a name in a label of Discord, and of the label of the bot in a label of Telegram (28.6 rule
/// 16, 28.7 rule 17).
pub const LABEL_PART_MAX: usize = 30;
/// The most characters of the title of a chat in a label of Telegram (28.6 rule 16).
pub const LABEL_TITLE_MAX: usize = 60;
/// The most updates that one read of the updates of a Telegram bot asks for (28.6 rule 11).
pub const UPDATES_LIMIT: usize = 100;
/// The most requests of one discovery that run at one time (28.6 rule 11, 28.7 rule 14).
pub const PARALLEL: usize = 4;

/// The bounds of one discovery. [`Limits::RELEASE`] has the values of 26.2; a test gives smaller values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The most guilds.
    pub guilds: usize,
    /// The most channels kept.
    pub channels: usize,
    /// The most chats.
    pub chats: usize,
    /// The most bytes of one answer.
    pub response: usize,
    /// The budget of the whole discovery.
    pub budget: Duration,
    /// The guilds of one page of the list of Discord.
    pub page: usize,
}

impl Limits {
    /// The values of the constants of 26.2.
    pub const RELEASE: Limits = Limits {
        guilds: DISCOVERY_MAX_GUILDS,
        channels: DISCOVERY_MAX_CHANNELS,
        chats: DISCOVERY_MAX_CHATS,
        response: DISCOVERY_RESPONSE_MAX,
        budget: DISCOVERY_BUDGET,
        page: 200,
    };
}

/// Why a discovery gave no list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// A request failed or the service refused it: the class of 28.9, the HTTP status and the remote code.
    Failed {
        /// The class.
        class: Class,
        /// The HTTP status, when the service answered.
        status: Option<u16>,
        /// The remote code of 28.9 rule 7.
        remote_code: Option<String>,
    },
    /// A bound of [`Limits`] is passed: the guilds, the channels, the chats or the bytes of one answer.
    TooLarge,
    /// The service answered `429`. The value is the seconds of `Retry-After`, from 1 to [`DISCOVERY_RETRY_AFTER_MAX`].
    /// A header that is absent or not a number gives 1 (28.7 rule 14).
    RateLimited(u32),
    /// Telegram answered `409` to `getUpdates`: the bot has a webhook, or another reader runs `getUpdates` (28.6 rule
    /// 13).
    UpdatesUnavailable,
}

impl Failure {
    /// A failure of one class with no answer.
    pub fn class(class: Class) -> Failure {
        Failure::Failed { class, status: None, remote_code: None }
    }

    /// The word of the member `reason` of `502 channel_failed` (30.17): the class, or `too_large`, or
    /// `updates_unavailable`. `RateLimited` has no reason: the route answers `503 server_busy`.
    pub fn reason(&self) -> Option<&'static str> {
        match self {
            Failure::Failed { class, .. } => Some(class.as_str()),
            Failure::TooLarge => Some("too_large"),
            Failure::UpdatesUnavailable => Some("updates_unavailable"),
            Failure::RateLimited(_) => None,
        }
    }
}

/// The identity of the bot that the discovery read (30.17): its id and its user name, cleaned as a title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bot {
    /// The id: 1 to 20 digits.
    pub id: String,
    /// The user name.
    pub name: String,
}

/// Why a list has no choice (28.7 rule 15, 28.6 rule 13). The page explains each reason (30a.18a).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::enum_variant_names, reason = "The variants are the words `no_guilds`, `no_channel` and `no_updates`")]
pub enum Empty {
    /// Discord: the bot is in no guild.
    NoGuilds,
    /// Discord: no guild holds a kept channel.
    NoChannel,
    /// Telegram: the list holds no chat.
    NoUpdates,
}

impl Empty {
    /// The word of the member `empty` of the answer (30.17).
    pub fn as_str(self) -> &'static str {
        match self {
            Empty::NoGuilds => "no_guilds",
            Empty::NoChannel => "no_channel",
            Empty::NoUpdates => "no_updates",
        }
    }
}

// ------------------------------------------------------------------ the names

/// A name of other people as Hune shows it: without control characters, at most [`NAME_MAX_CHARS`] characters. A name
/// with nothing visible gives `None`.
pub fn clean_name(name: &str) -> Option<String> {
    let cleaned: String = name.chars().filter(|c| !c.is_control()).take(NAME_MAX_CHARS).collect();
    (!cleaned.trim().is_empty()).then_some(cleaned)
}

/// The cleaned name, or the id for a name that is empty after the clean (28.6 rule 16, 28.7 rule 16).
pub fn name_or_id(name: &str, id: &str) -> String {
    clean_name(name).unwrap_or_else(|| id.to_owned())
}

/// A name cut to `max` characters for a label. A cut name ends with the character U+2026 and has `max` characters
/// (28.7 rule 17).
pub fn cut_name(name: &str, max: usize) -> String {
    if name.chars().count() <= max {
        return name.to_owned();
    }
    let mut out: String = name.chars().take(max.saturating_sub(1)).collect();
    out.push('\u{2026}');
    out
}

// ------------------------------------------------------------------ the request

/// The seconds of a `Retry-After`: a whole number or a decimal number, rounded up, from 1 to
/// [`DISCOVERY_RETRY_AFTER_MAX`]. A header that is absent or not a number gives 1 (28.7 rule 14).
pub fn retry_after(text: Option<&str>) -> u32 {
    let Some(seconds) = text.and_then(|t| t.trim().parse::<f64>().ok()) else { return 1 };
    if !seconds.is_finite() || seconds < 0.0 {
        return 1;
    }
    // The cap bounds the value before the conversion, so the cast never overflows.
    let capped = seconds.min(f64::from(DISCOVERY_RETRY_AFTER_MAX)).ceil();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    {
        (capped as u32).max(1)
    }
}

/// What one request needs: the method, the URL, the extra headers, the body and the rules of the channel.
pub(crate) struct Call<'a> {
    /// The method.
    pub method: ::http::Method,
    /// The URL with the path and the query.
    pub url: &'a str,
    /// The extra headers.
    pub headers: &'a [(&'a str, &'a str)],
    /// The body: empty for a `GET`.
    pub body: Vec<u8>,
    /// The connector of the channel.
    pub tls: Option<&'a TlsConnector>,
    /// The `timeout` of the channel, for this request.
    pub timeout: Duration,
    /// The most bytes of the answer.
    pub response_max: usize,
}

/// One request of a discovery. A failure with no answer, a timeout, a body above the bound and a `429` are the
/// failures of 28.7 rule 14. Any other status comes back with its body parsed as JSON, or `None`.
pub(crate) async fn call(c: Call<'_>) -> Result<(u16, Option<Value>), Failure> {
    // The query is not part of the URL of a channel (29.7): the module adds it after the check of the URL.
    let (base, query) = c.url.split_once('?').map_or((c.url, None), |(b, q)| (b, Some(q)));
    let Some(mut target) = Target::parse(base) else { return Err(Failure::class(Class::Protocol)) };
    if let Some(q) = query {
        target.path = format!("{}?{q}", target.path);
    }
    let ua = user_agent();
    let request = http::request(c.method, &target, c.tls, &ua, c.headers, c.body, c.response_max);
    let Answer { status, body, retry_after: header } = match tokio::time::timeout(c.timeout, request).await {
        Err(_) => return Err(Failure::class(Class::Timeout)),
        Ok(Err(RequestError::TooLarge { .. })) => return Err(Failure::TooLarge),
        Ok(Err(RequestError::Failed(f))) => {
            return Err(Failure::Failed { class: f.class, status: f.status, remote_code: None });
        }
        Ok(Ok(answer)) => answer,
    };
    if status == 429 {
        return Err(Failure::RateLimited(retry_after(header.as_deref())));
    }
    Ok((status, serde_json::from_slice::<Value>(&body).ok()))
}

/// Runs a discovery within `budget`. A discovery that lasts longer is the class `timeout` (28.7 rule 14).
pub(crate) async fn within<T>(budget: Duration, work: impl Future<Output = Result<T, Failure>>) -> Result<T, Failure> {
    match tokio::time::timeout(budget, work).await {
        Ok(result) => result,
        Err(_) => Err(Failure::class(Class::Timeout)),
    }
}

/// An id of Discord, or the id of a chat: 1 to 20 digits.
pub(crate) fn is_digits_id(text: &str) -> bool {
    (1..=20).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit())
}

/// A body that has not the form that the discovery reads is the class `protocol` (28.7 rule 14).
pub(crate) fn protocol<T>(value: Option<T>) -> Result<T, Failure> {
    value.ok_or(Failure::class(Class::Protocol))
}

// ------------------------------------------------------------------ the events

/// The facts of the event `alert.channel.discovery_done` (26.19): the counts of one read that worked, and no name and no
/// id of Discord or of Telegram (28.7 rule 18).
#[derive(Debug, Clone, Copy)]
pub struct Done<'a> {
    /// The id of the request (14.6).
    pub request_id: &'a str,
    /// The name of the channel block.
    pub channel: &'a str,
    /// `discord` or `telegram`.
    pub channel_type: &'a str,
    /// The subject of the request.
    pub subject: &'a str,
    /// The count of the guilds (`groups`), 0 for Telegram.
    pub groups: usize,
    /// The count of the kept channels, or of the chats (`targets`).
    pub targets: usize,
    /// The time of the read in milliseconds.
    pub duration_ms: u64,
}

/// Writes the event `alert.channel.discovery_done` at the level `info` (26.19).
pub fn log_done(logger: &Logger, d: &Done<'_>) {
    logger
        .event(LogLevel::Info, "alert.channel.discovery_done")
        .request_id(d.request_id)
        .field("channel", d.channel)
        .field("channel_type", d.channel_type)
        .field("subject", d.subject)
        .field("groups", d.groups)
        .field("targets", d.targets)
        .field("duration_ms", d.duration_ms)
        .emit();
}

/// Writes the event `alert.channel.discovery_failed` at the level `warn` (26.19). `class` is a class of 28.9,
/// `too_large`, `updates_unavailable` or `rate_limited`. The event holds no token, no name and no id.
pub fn log_failed(logger: &Logger, request_id: &str, channel: &str, failure: &Failure) {
    let (class, status, remote_code): (&str, Option<u16>, Option<&str>) = match failure {
        Failure::Failed { class, status, remote_code } => (class.as_str(), *status, remote_code.as_deref()),
        Failure::TooLarge => ("too_large", None, None),
        Failure::UpdatesUnavailable => ("updates_unavailable", None, None),
        Failure::RateLimited(_) => ("rate_limited", Some(429), None),
    };
    logger
        .event(LogLevel::Warn, "alert.channel.discovery_failed")
        .request_id(request_id)
        .field("channel", channel)
        .field("class", class)
        .field("status", status)
        .opt_str("remote_code", remote_code)
        .emit();
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_name_has_no_control_character_and_at_most_100_characters() {
        assert_eq!(clean_name("ops\u{0}\n\u{202e}x").as_deref(), Some("ops\u{202e}x"));
        assert_eq!(clean_name("a\u{7}b\u{9f}c").as_deref(), Some("abc"));
        assert_eq!(clean_name(&"\u{e9}".repeat(150)).unwrap().chars().count(), 100);
        assert_eq!(clean_name("\u{0}\u{1}"), None);
        assert_eq!(clean_name("   "), None);
        assert_eq!(name_or_id("\u{0}", "42"), "42");
        assert_eq!(name_or_id("ops", "42"), "ops");
    }

    #[test]
    fn a_cut_name_has_the_limit_and_ends_with_the_ellipsis() {
        assert_eq!(cut_name("alerts", 30), "alerts");
        let exact = "a".repeat(30);
        assert_eq!(cut_name(&exact, 30), exact);
        let cut = cut_name(&"b".repeat(31), 30);
        assert_eq!(cut.chars().count(), 30);
        assert!(cut.ends_with('\u{2026}'));
        // The count is in characters, not in bytes.
        let wide = cut_name(&"\u{e9}".repeat(40), 30);
        assert_eq!(wide.chars().count(), 30);
        assert_eq!(cut_name("", 30), "");
    }

    #[test]
    fn the_retry_after_is_rounded_up_and_capped() {
        assert_eq!(retry_after(Some("2")), 2);
        assert_eq!(retry_after(Some("0.3")), 1);
        assert_eq!(retry_after(Some("1.2")), 2);
        assert_eq!(retry_after(Some("9999")), DISCOVERY_RETRY_AFTER_MAX);
        assert_eq!(retry_after(None), 1);
        for bad in ["", "x", "-1", "NaN", "inf"] {
            assert_eq!(retry_after(Some(bad)), 1, "{bad}");
        }
    }

    #[test]
    fn the_events_hold_counts_and_codes_only() {
        let logger = Logger::memory(LogLevel::Debug);
        log_done(
            &logger,
            &Done {
                request_id: "r1",
                channel: "ops-bot",
                channel_type: "discord",
                subject: "ana",
                groups: 2,
                targets: 7,
                duration_ms: 31,
            },
        );
        log_failed(
            &logger,
            "r2",
            "ops-bot",
            &Failure::Failed { class: Class::Status, status: Some(401), remote_code: None },
        );
        log_failed(&logger, "r3", "ops-bot", &Failure::RateLimited(9));
        log_failed(&logger, "r4", "ops-bot", &Failure::UpdatesUnavailable);
        let lines: Vec<Value> = logger.memory_lines().iter().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(lines.len(), 4);
        let l = &lines[0];
        assert_eq!((l["event"].as_str(), l["level"].as_str()), (Some("alert.channel.discovery_done"), Some("info")));
        for (key, want) in
            [("channel", json!("ops-bot")), ("channel_type", json!("discord")), ("subject", json!("ana"))]
        {
            assert_eq!(l[key], want, "{key}");
        }
        assert_eq!(
            (l["groups"].as_u64(), l["targets"].as_u64(), l["duration_ms"].as_u64()),
            (Some(2), Some(7), Some(31))
        );
        assert_eq!(l["request_id"], "r1");
        let l = &lines[1];
        assert_eq!((l["event"].as_str(), l["level"].as_str()), (Some("alert.channel.discovery_failed"), Some("warn")));
        assert_eq!(
            (l["class"].as_str(), l["status"].as_u64(), l["remote_code"].is_null()),
            (Some("status"), Some(401), true)
        );
        assert_eq!((lines[2]["class"].as_str(), lines[2]["status"].as_u64()), (Some("rate_limited"), Some(429)));
        assert_eq!((lines[3]["class"].as_str(), lines[3]["status"].is_null()), (Some("updates_unavailable"), true));
    }

    #[test]
    fn a_failure_gives_its_reason() {
        assert_eq!(Failure::class(Class::Timeout).reason(), Some("timeout"));
        assert_eq!(Failure::TooLarge.reason(), Some("too_large"));
        assert_eq!(Failure::UpdatesUnavailable.reason(), Some("updates_unavailable"));
        assert_eq!(Failure::RateLimited(3).reason(), None);
        assert_eq!(Empty::NoUpdates.as_str(), "no_updates");
    }
}
