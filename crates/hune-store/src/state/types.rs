// SPDX-License-Identifier: MIT OR Apache-2.0
//! The data types of the state database that the two backends share (26.3, 26.9, 26.13, 30.4 to 30.17): the rows
//! that the leader side reads, the rows that the routes read, and the queries of the routes. The PostgreSQL module
//! `postgres::alert_state` and `postgres::alert_api` re-export them, so the old paths stay valid.

use std::collections::HashMap;

use hune_core::alert::message::Delivery;
use hune_core::alert::state::{Incident, Member, OutboxRow, PairRows, RowId, RowStatus, SeriesRow, Silence};
use hune_core::etag::Etag;

use crate::types::UtcMillis;

/// The counts of the gauges of 26.20 that the state gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gauges {
    /// The open incidents of the kind `firing`.
    pub firing: u64,
    /// The open incidents of the kind `error`.
    pub error: u64,
    /// The members of the open incidents that did not leave.
    pub members: u64,
    /// The rows in the status `pending`.
    pub pending: u64,
    /// The oldest due time of a `pending` row that is due.
    pub oldest_due: Option<UtcMillis>,
}

/// One run row at the start of a leader (26.11 rule 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRow {
    /// The uid of the alert.
    pub uid: String,
    /// The etag of the version of the last run or check.
    pub etag: Etag,
    /// The next due time.
    pub next_run_at: UtcMillis,
}

/// A row of the outbox that the dispatcher reads (26.13): the row, the uid of the alert of its incident, and its frozen
/// text after its first attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueRow {
    /// The row.
    pub row: OutboxRow,
    /// The uid of the alert of the incident.
    pub uid: String,
    /// The column `body`.
    pub body: Option<String>,
}

/// The waits that give the longest wait of a `pending` row (25.10, 28.9): the bound of 26.13 rule 10.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowWaits {
    /// `alerting.group_window`: the wait of a `raised` row, of a `recovered` row and of an `opened` row of step 1.
    pub group_window_ms: u64,
    /// The longest `after` of an escalation step after the first (22.2).
    pub max_after_ms: u64,
    /// The waits of `NOTIFY_BACKOFF` after the attempts 1 to 5.
    pub backoff_ms: [u64; 5],
}

/// What the checks at render of 26.13 read for one row.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderRows {
    /// The incident of the row, open or closed.
    pub incident: Incident,
    /// Its members, open and left.
    pub members: Vec<Member>,
    /// The series rows of the alert.
    pub series: Vec<SeriesRow>,
    /// The pairs of the incident, with their `opened`, `pending` and `sent` rows.
    pub pairs: Vec<PairRows>,
    /// The silences of the alert and of its folder that are active at the render.
    pub silences: Vec<Silence>,
}

/// The ended `repeat` rows that a pair of an open incident keeps (26.2).
pub const MAX_PAIR_REPEAT_ROWS: i64 = 10;

/// A rule of the table of 26.9.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RetentionRule {
    /// `hune_alert_values`, on `run_at`.
    Values,
    /// `hune_alert_run_log`, on `run_at`.
    RunLog,
    /// `hune_alert_transitions`, on `happened_at`.
    Transitions,
    /// The closed incidents with no `pending` row, on `closed_at`, with their child rows.
    Incidents,
    /// The ended `raised` and `repeat` rows of the pairs of the open incidents: a count, no key.
    PairRows,
    /// `hune_alert_silences`, on the end or the cancel time.
    Silences,
}

impl RetentionRule {
    /// The rules, in the order of the table of 26.9.
    pub const ALL: [RetentionRule; 6] = [
        RetentionRule::Values,
        RetentionRule::RunLog,
        RetentionRule::Transitions,
        RetentionRule::Incidents,
        RetentionRule::PairRows,
        RetentionRule::Silences,
    ];

    /// The value of the label `table` (26.20) and of the field `table` of `alerting.retention` (26.19).
    pub fn table(self) -> &'static str {
        match self {
            RetentionRule::Values => "values",
            RetentionRule::RunLog => "run_log",
            RetentionRule::Transitions => "transitions",
            RetentionRule::Incidents => "incidents",
            RetentionRule::PairRows => "outbox",
            RetentionRule::Silences => "silences",
        }
    }
}

/// The canonical text of a row id: a UUID in lower-case hexadecimal.
pub fn id_text(id: RowId) -> String {
    let b = id.0;
    let mut s = String::with_capacity(36);
    for (i, byte) in b.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            s.push('-');
        }
        s.push_str(&format!("{byte:02x}"));
    }
    s
}

/// Reads the text of a UUID of the column `id::text`.
pub fn parse_id(s: &str) -> Option<RowId> {
    let hex: String = s.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 || s.len() != 36 {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, item) in out.iter_mut().enumerate() {
        *item = u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(RowId(out))
}

/// The facts of the member `alerting` of 30.4 that the state database gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaderFacts {
    /// A session holds the lock `LEADER_LOCK_KEY` (26.10), as the view `pg_locks` shows it.
    pub locked: bool,
    /// The start of the newest row of the run log (24.10).
    pub newest_run: Option<UtcMillis>,
}

/// The run record of one alert (24.10).
#[derive(Debug, Clone, PartialEq)]
pub struct RunSummary {
    pub last_run_at: UtcMillis,
    pub duration_ms: i64,
    pub class: String,
    pub code: Option<String>,
    pub fault_ref: Option<String>,
    pub reason: Option<String>,
    pub failing_since: Option<UtcMillis>,
    pub items: Option<i64>,
    pub in_breach: i64,
    pub firing: i64,
    pub worst_key: Option<String>,
    pub worst_value: Option<f64>,
    pub worst_level: Option<String>,
    pub next_run_at: UtcMillis,
}

/// A series key with its value and its level.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyValue {
    pub key: String,
    pub value: Option<f64>,
    pub level: String,
}

/// The counts of the series rows of the kind `firing` of one alert, for `fire_in_ms` and `clear_in_ms` (30.4).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SeriesCounts {
    /// The oldest `breach_since` of a row in the state `breach`.
    pub breach_since: Option<UtcMillis>,
    /// The rows in the state `firing`.
    pub firing: i64,
    /// The rows in the state `clearing`.
    pub clearing: i64,
    /// The newest `clear_since` of a row in the state `clearing`.
    pub clear_since: Option<UtcMillis>,
}

/// One `opened` row of an incident (25.10): the due time of its step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedRow {
    pub channel: String,
    pub step: i64,
    pub due_at: UtcMillis,
    pub status: String,
    pub detail: Option<String>,
}

/// One open incident of an alert, with its members and its `opened` rows (30.4).
#[derive(Debug, Clone, PartialEq)]
pub struct OpenIncidentRows {
    pub id: String,
    pub uid: String,
    pub kind: String,
    pub level: String,
    pub opened_at: UtcMillis,
    /// The members that did not leave.
    pub members_open: i64,
    /// At most `max_members` members that did not leave: the highest level first, then the key in byte order.
    pub members: Vec<KeyValue>,
    /// `last_reason` of the member `run`.
    pub run_reason: Option<String>,
    pub opened: Vec<OpenedRow>,
}

/// One silence row (26.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SilenceRow {
    pub id: String,
    pub uid: Option<String>,
    pub folder: Option<String>,
    pub series: Option<String>,
    pub starts_at: UtcMillis,
    pub ends_at: UtcMillis,
    pub note: String,
    pub created_by: String,
    pub created_at: UtcMillis,
    pub cancelled_at: Option<UtcMillis>,
    pub cancelled_by: Option<String>,
}

/// The state rows of a set of alerts (30.4).
#[derive(Debug, Clone, Default)]
pub struct StatusRows {
    /// The run record of each uid that has one.
    pub runs: HashMap<String, RunSummary>,
    /// The first series of each uid: the rows of the kind `firing` in the state `breach` or `firing`.
    pub series: HashMap<String, Vec<KeyValue>>,
    /// The counts of the series rows of each uid.
    pub counts: HashMap<String, SeriesCounts>,
    /// The open incidents of each uid, `firing` first.
    pub incidents: HashMap<String, Vec<OpenIncidentRows>>,
    /// The silences of the uids and of the folders that have no cancel and that end after now.
    pub silences: Vec<SilenceRow>,
    /// The newest `closed_at` of an incident of each uid.
    pub last_closed: HashMap<String, UtcMillis>,
    /// The `saved_at` of the newest version `disable` and of the newest version `enable` of each uid (22.15).
    pub toggles: HashMap<String, (Option<UtcMillis>, Option<UtcMillis>)>,
}

/// The order of a page of incidents (30.15).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IncidentOrder {
    /// By `opened_at`, the newest first, then by id.
    Opened,
    /// By `closed_at`, the newest first, then by id. Only with `open=false`.
    Closed,
}

/// The filters and the position of a page of incidents (30.15).
#[derive(Debug, Clone)]
pub struct IncidentQuery {
    pub uid: Option<String>,
    /// The alerts of a folder now: `Some` with the parameter `folder`.
    pub uids: Option<Vec<String>>,
    pub kind: Option<String>,
    pub open: Option<bool>,
    pub order: IncidentOrder,
    /// The range of 7.3: the incidents whose time overlaps it.
    pub range: Option<(UtcMillis, UtcMillis)>,
    /// The sort time and the id of the last visible item of the previous page.
    pub after: Option<(UtcMillis, String)>,
    /// The rows that the previous page examined and hid after its last visible item.
    pub skip: i64,
    /// The most rows to read.
    pub limit: i64,
    pub now: UtcMillis,
}

/// One incident row (26.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncidentRow {
    pub id: String,
    pub uid: String,
    pub kind: String,
    pub level: String,
    pub opened_at: UtcMillis,
    pub closed_at: Option<UtcMillis>,
}

impl IncidentRow {
    /// The sort time of the row in a page of the order.
    pub fn sort_time(&self, order: IncidentOrder) -> UtcMillis {
        match order {
            IncidentOrder::Opened => self.opened_at,
            IncidentOrder::Closed => self.closed_at.unwrap_or(self.opened_at),
        }
    }
}

/// The member keys of an item of the incident list (30.15).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ListedMembers {
    /// Each member of the incident.
    pub total: i64,
    /// At most `max` keys: the members that did not leave first, then the key in byte order.
    pub keys: Vec<String>,
    /// `last_reason` of the member `run`.
    pub run_reason: Option<String>,
}

/// One member of the read of one incident (30.15).
#[derive(Debug, Clone, PartialEq)]
pub struct MemberRow {
    pub key: String,
    pub level: String,
    pub value: Option<f64>,
    pub joined_at: UtcMillis,
    pub left_at: Option<UtcMillis>,
    pub leave_reason: Option<String>,
}

/// One transition of the read of one incident (25.15, 30.15).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransitionRow {
    pub at: UtcMillis,
    pub kind: String,
    pub key: Option<String>,
    pub detail: Option<String>,
}

/// One outbox row (26.3, 26.13): the facts of a message and of its send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutboxRead {
    pub id: String,
    pub incident: String,
    pub channel: String,
    pub seq: i64,
    pub kind: String,
    pub step: i64,
    pub level: String,
    pub word: Option<String>,
    pub status: RowStatus,
    pub created_at: UtcMillis,
    pub due_at: UtcMillis,
    pub attempts: u8,
    pub first_attempt_at: Option<UtcMillis>,
    pub last_attempt_at: Option<UtcMillis>,
    /// The HTTP status or the SMTP reply of the last attempt.
    pub last_status: Option<u16>,
    pub remote_code: Option<String>,
    pub final_failure: bool,
    pub targets: Option<i64>,
    pub detail: Option<String>,
    pub body: Option<String>,
    pub finished_at: Option<UtcMillis>,
}

impl OutboxRead {
    /// The facts of the delivery text of the row (28.9 rule 8). `smtp` is `true` for a channel of the type `email`.
    pub fn delivery(&self, smtp: bool) -> Delivery<'_> {
        Delivery {
            status: self.status,
            detail: self.detail.as_deref(),
            attempts: self.attempts,
            first_attempt_at: self.first_attempt_at,
            finished_at: self.finished_at,
            last_status: self.last_status,
            remote_code: self.remote_code.as_deref(),
            final_failure: self.final_failure,
            smtp,
        }
    }
}

/// The read of one incident (30.15).
#[derive(Debug, Clone, PartialEq)]
pub struct IncidentDetail {
    pub members_total: i64,
    pub members: Vec<MemberRow>,
    pub transitions_total: i64,
    pub transitions: Vec<TransitionRow>,
    pub messages_total: i64,
    pub messages: Vec<OutboxRead>,
    /// `last_reason` of the member `run`.
    pub run_reason: Option<String>,
}

/// The scope of a silence (25.13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SilenceScope {
    /// One alert, with or without one series.
    Alert { uid: String, series: Option<String> },
    /// One folder.
    Folder(String),
}

impl SilenceScope {
    /// The scope text of the lock of 30.16: `uid:<uid>` or `folder:<folder>`.
    pub fn lock_text(&self) -> String {
        match self {
            SilenceScope::Alert { uid, .. } => format!("uid:{uid}"),
            SilenceScope::Folder(f) => format!("folder:{f}"),
        }
    }
}

/// A new silence (30.16), checked by the route.
#[derive(Debug, Clone)]
pub struct NewSilence {
    pub id: String,
    pub scope: SilenceScope,
    pub starts_at: UtcMillis,
    pub ends_at: UtcMillis,
    pub note: String,
    pub created_by: String,
    pub created_at: UtcMillis,
}

/// The result of a create (30.16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SilenceCreated {
    /// The row is written.
    Written(Box<SilenceRow>),
    /// The scope holds `max_active` silences that are `pending` or `active`, or `max_per_hour` silences made in the
    /// last hour: `too_many`.
    TooMany,
}

/// The filters and the position of a page of silences (30.16).
#[derive(Debug, Clone)]
pub struct SilenceQuery {
    /// The silences that cover the alert: its own silences, and the silences of `uid_folder`, its folder now.
    pub uid: Option<String>,
    pub uid_folder: Option<String>,
    /// The silences of this folder only.
    pub folder: Option<String>,
    pub state: Option<String>,
    pub now: UtcMillis,
    /// `end_ms` and the id of the last visible item of the previous page.
    pub after: Option<(UtcMillis, String)>,
    pub skip: i64,
    pub limit: i64,
}

/// The range and the buckets of a chart read (30.14 rule 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Buckets {
    pub from: UtcMillis,
    pub to: UtcMillis,
    /// The width w of a bucket, in milliseconds.
    pub width_ms: i64,
    /// `MAX_VALUE_ROWS_EXAMINED`.
    pub max_rows: i64,
}

/// The first level of the Threshold of an alert, for the distance of 24.9 rule 8: the operator and its values.
#[derive(Debug, Clone, PartialEq)]
pub struct FirstLevel {
    /// `above`, `below`, `within` or `outside`.
    pub is: String,
    pub x0: f64,
    pub x1: f64,
}

/// One series of the range: the highest level of a point and the value of the newest point (30.14 rule 3).
#[derive(Debug, Clone, PartialEq)]
pub struct SeriesRank {
    pub key: String,
    /// 3 for `critical`, 2 for `warning`, 1 for `info`, 0 for no breach.
    pub top: i32,
    pub newest_value: f64,
}

/// One kept point: `[at_ms, value, level]` (30.14 rule 2).
#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    pub at: UtcMillis,
    pub value: f64,
    pub level: Option<String>,
}

/// The rows that a chart read examined (30.14 rule 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Examined {
    /// True when more rows than the bound are in the range.
    pub truncated: bool,
    /// The time of the oldest row that the read examined, when `truncated`.
    pub read_from: Option<UtcMillis>,
}

/// One bucket of the run log (30.14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunBucket {
    pub index: i64,
    pub count: i64,
    pub first: UtcMillis,
    pub last: UtcMillis,
    pub max_ms: i64,
    pub median_ms: i64,
    pub failed: i64,
    pub failed_code: Option<String>,
    pub slow: i64,
}

/// The rows of the state of one alert for its spans (30.14).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SpanRows {
    /// The incidents that overlap the range, the newest `opened_at` first, at most the bound plus one.
    pub incidents: Vec<IncidentRow>,
    /// The silences of the alert and of its folder now that overlap the range, the newest start first.
    pub silences: Vec<SilenceRow>,
    /// The versions `enable` and `disable` of the alert, in version order: the kind and `saved_at`.
    pub toggles: Vec<(String, UtcMillis)>,
    /// The start of the oldest row of the run log of the alert.
    pub oldest_run: Option<UtcMillis>,
}

/// The last send of one channel (28.9 rule 10) and the count of its failures in a row (30.17).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelLast {
    pub channel: String,
    /// The newest `sent` or `failed` row.
    pub last: Option<OutboxRead>,
    /// The statuses of the newest `sent` and `failed` rows, the newest first, at most the bound.
    pub recent: Vec<RowStatus>,
}

/// One send of a channel: an outbox row that ended, with the uid of the alert of its incident (30.17).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendRow {
    pub uid: String,
    pub row: OutboxRead,
}

/// The Discord channel that a person chose in the page for one channel of the configuration (28.7). The table is
/// `hune_alert_channel_targets`, with one row for each channel name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelTarget {
    /// The name of the channel of the configuration.
    pub channel: String,
    /// The id of the Discord channel: 1 to 20 digits.
    pub target_id: String,
    /// The label of the choice at the time of the write: `<guild> › #<channel>`.
    pub target_label: String,
    /// The subject that made the choice.
    pub changed_by: String,
    /// The time of the choice.
    pub changed_at: UtcMillis,
}
