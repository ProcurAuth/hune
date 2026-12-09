// SPDX-License-Identifier: MIT OR Apache-2.0
//! The state machine of an alert (24.7 to 24.10, 25.2 to 25.16, the checks at render of 26.13).
//!
//! This module does no I/O. It reads no clock, no random source and no database (decision D5). The caller gives
//! the stored state of one alert as plain rows ([`AlertState`], the reads of 26.12 step 1), the result of a run, the
//! time `t` and a source of row ids. The module gives the writes of one transaction as an ordered list of
//! [`Write`]: the caller sends one statement for each item, in the order of the list.
//!
//! - [`machine`]: one run (24.7, 24.8, 25.2 to 25.12), the failed write of 26.12 rule 5, a failed check of 25.14
//!   rule 2 and the disable or the delete of an alert (25.14).
//! - [`render`](mod@render): the silences (25.13), the checks at render of 26.13, the attempts of a send, the repeat timer
//!   (25.12), the order of the series of a message (28.3 rule 8) and the state word (25.16).
//! - [`reason`]: the reason texts and the line texts of 24.12.
//!
//! The rows follow the tables of 26.3. A row keeps the columns that this module reads or writes. The columns of the
//! send facts of 28.9 (`body`, `last_status`, `remote_code`, `targets`) belong to the dispatcher.

pub mod machine;
pub mod reason;
pub mod render;

pub use machine::{
    Check, Keys, Run, apply_check_fault, apply_failed_write, apply_removal, apply_run, distance, worst_series,
};
pub use reason::{CheckFault, RefPlace, line_text, reason_text};
pub use render::{
    Listed, Message, Render, RenderInput, SendResult, Silence, StateWord, finish_attempt, finish_attempt_with,
    message_order, render, repeat_rows, retry_attempt, state_word, text_too_long,
};

use crate::alert::document::Severity;
use crate::document::{TextEnum, text_enum};
use crate::etag::Etag;
use crate::time::UtcMillis;

/// The bound of the series rows of one alert, in units of `alerting.max_series` (26.2, 25.2 rule 9).
pub const MAX_SERIES_ROWS_FACTOR: u64 = 4;
/// The most attempts for one row (26.2, 28.9).
pub const NOTIFY_MAX_ATTEMPTS: u8 = 6;
/// The waits after the attempts 1 to 5, in milliseconds (26.2, 28.9 rule 3).
pub const NOTIFY_BACKOFF_MS: [u64; 5] = [10_000, 30_000, 60_000, 120_000, 300_000];
/// The most characters of a reason text (26.2, 24.12).
pub const MAX_REASON_CHARS: usize = 200;
/// The series key of the incident member `run` of an `error` incident (25.3, 24.6 rule 9).
pub const RUN_KEY: &str = "run";

text_enum! {
    /// The kind of an incident and of a series row (25.4, 26.3). The kind `error` has one member: `run`.
    pub enum IncidentKind { Firing => "firing", Error => "error" }
}
text_enum! {
    /// The state of a series row (25.2). A series in the state clear has no row.
    pub enum SeriesState { Breach => "breach", Firing => "firing", Clearing => "clearing" }
}
text_enum! {
    /// The reason of a leave (25.6).
    pub enum LeaveReason { Recovered => "recovered", Disabled => "disabled", Deleted => "deleted" }
}
text_enum! {
    /// The kind of a row of the outbox (25.10).
    pub enum RowKind { Opened => "opened", Raised => "raised", Repeat => "repeat", Recovered => "recovered" }
}
text_enum! {
    /// The status of a row of the outbox (28.9 rule 5).
    pub enum RowStatus {
        Pending => "pending", Sent => "sent", Failed => "failed", Cancelled => "cancelled", Suppressed => "suppressed"
    }
}
text_enum! {
    /// The word of the first line of a message (25.10, 28.3 rule 4). A test send has the word `TEST`, which no row
    /// holds (28.10).
    pub enum Word { Firing => "FIRING", Error => "ERROR", Raised => "RAISED", Repeat => "REPEAT", Recovered => "RECOVERED" }
}
text_enum! {
    /// The class of a run record (24.5, 24.10). `not_run` is the record of a failed check of 25.14 rule 2.
    pub enum RunClass { Decided => "decided", NoData => "no_data", Error => "error", NotRun => "not_run" }
}
text_enum! {
    /// The effect of a run (24.7 rule 7, 24.10).
    pub enum Effect {
        Decided => "decided", Error => "error", Firing => "firing", Ok => "ok", KeepState => "keep_state",
        NotRun => "not_run"
    }
}
text_enum! {
    /// The kinds of the transitions (25.15). They are the only names of a transition.
    pub enum TransitionKind {
        IncidentOpen => "incident_open", IncidentClose => "incident_close", Join => "join", Leave => "leave",
        LevelRise => "level_rise", LevelFall => "level_fall", MessageCreated => "message_created",
        MessageSent => "message_sent", MessageFailed => "message_failed", MessageCancelled => "message_cancelled",
        MessageSuppressed => "message_suppressed"
    }
}
text_enum! {
    /// The detail of a row that a check at render, the text at the send or a close ends (26.13, 28.3 rule 31, 25.5 rule 6).
    pub enum EndDetail {
        IncidentClosed => "incident_closed", Silenced => "silenced", NeverOpened => "never_opened",
        LevelFell => "level_fell", UnknownChannel => "unknown_channel", TextTooLong => "text_too_long"
    }
}

/// The id of a state row (26.4 rule 2): the 16 bytes of a UUID version 7. The caller makes each id, because this
/// module reads no clock and no random source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RowId(pub [u8; 16]);

/// The higher of two severities (25.7 rule 4: `info`, then `warning`, then `critical`).
pub fn higher(a: Severity, b: Severity) -> Severity {
    if b.rank() > a.rank() { b } else { a }
}

/// The last failure of the incident member `run`: the columns `last_code`, `last_ref` and `last_reason` (25.3
/// rule 6). The code is a run code of 24.12, or a validation code of 22.5 for a failed check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunFailure {
    /// The code.
    pub code: String,
    /// The ref of the fault, or `None`.
    pub fault_ref: Option<String>,
    /// The reason text of 24.12.
    pub reason: String,
}

/// One row of `hune_alert_series` (26.3): a series in the state breach, `firing` or `clearing` (25.2), or the
/// incident member `run` (25.3).
#[derive(Debug, Clone, PartialEq)]
pub struct SeriesRow {
    /// `firing` for a series of the condition, `error` for the incident member `run`.
    pub kind: IncidentKind,
    /// The series key (24.6), or `run`.
    pub key: String,
    /// The state.
    pub state: SeriesState,
    /// The level of the last breach result (25.2 rule 4).
    pub level: Severity,
    /// The time `t` of the run that started the breach.
    pub breach_since: UtcMillis,
    /// The time `t` of the run that started the state `clearing`. `None` in the other states.
    pub clear_since: Option<UtcMillis>,
    /// The input value of the condition at the last decided run that gave the series (25.2 rule 5). `None` for the
    /// series `""` of the option `firing` and for `run`.
    pub last_value: Option<f64>,
    /// The last failure, for `run` only.
    pub failure: Option<RunFailure>,
}

/// One row of `hune_alert_incidents` (26.3). The column `open_key` is `<uid>|<kind>` while `closed_at` is `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Incident {
    /// The id.
    pub id: RowId,
    /// The kind.
    pub kind: IncidentKind,
    /// The level (25.7).
    pub level: Severity,
    /// The time `t` of the open.
    pub opened_at: UtcMillis,
    /// The time of the close, or `None` while the incident is open.
    pub closed_at: Option<UtcMillis>,
}

/// The leave of a member: the columns `left_at` and `leave_reason` (25.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Leave {
    /// The time of the leave.
    pub at: UtcMillis,
    /// The reason.
    pub reason: LeaveReason,
}

/// One row of `hune_alert_members` (26.3): an incident member (25.6).
#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    /// The incident.
    pub incident: RowId,
    /// The series key, or `run`.
    pub key: String,
    /// The level of the series (26.12 step 7).
    pub level: Severity,
    /// The last value of the series (24.9).
    pub last_value: Option<f64>,
    /// The last failure, for `run` only (25.3 rule 6).
    pub failure: Option<RunFailure>,
    /// The time of the first join. A join again keeps it (25.6 rule 2).
    pub joined_at: UtcMillis,
    /// The leave, or `None` for an open member.
    pub left: Option<Leave>,
}

/// One row of `hune_alert_incident_channels` (26.3, 26.3b): a pair (25.9). The pair is the triple of the incident, the
/// channel and the destination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pair {
    /// The incident.
    pub incident: RowId,
    /// The channel name.
    pub channel: String,
    /// The destination that the pair froze at the open of the incident (25.8 rule 12): the id of a Discord channel or
    /// of a Telegram chat. The empty text for a fixed channel.
    pub dest: String,
    /// The label of the destination at the open. `None` when `dest` is empty. Hune never sends to it.
    pub dest_label: Option<String>,
    /// The escalation step of the channel, from 1.
    pub step: u8,
    /// The time of the open of the incident.
    pub created_at: UtcMillis,
    /// The `finished_at` of the last row that ended `sent`, `failed` or `suppressed` (25.12 rule 2).
    pub repeat_from: Option<UtcMillis>,
    /// The `seq` of the next row of the pair. The `opened` row has `seq` 0, so a new pair has 1.
    pub next_seq: u32,
}

/// One row of `hune_alert_outbox` (26.3), with the columns that this module reads or writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutboxRow {
    /// The id. The idempotency key of a send is `hune-` and this id (28.9).
    pub id: RowId,
    /// The incident of the pair.
    pub incident: RowId,
    /// The channel of the pair.
    pub channel: String,
    /// The destination of the pair (26.3b). Each row of a pair holds the `dest` of the pair.
    pub dest: String,
    /// The order of the row in its pair: 0 for `opened` (25.9 rule a).
    pub seq: u32,
    /// The kind.
    pub kind: RowKind,
    /// The escalation step of the pair.
    pub step: u8,
    /// The level of the incident at the creation, then at the render (25.7 rule 8).
    pub level: Severity,
    /// The word, from the first attempt (26.13 rule 4).
    pub word: Option<Word>,
    /// The status.
    pub status: RowStatus,
    /// The time of the run, of the change or of the repeat timer that made the row (25.10 rule 6).
    pub created_at: UtcMillis,
    /// The due time (25.10), or the time of the next attempt (26.13 rule 6).
    pub due_at: UtcMillis,
    /// The attempts: 0 to [`NOTIFY_MAX_ATTEMPTS`].
    pub attempts: u8,
    /// The start of attempt 1.
    pub first_attempt_at: Option<UtcMillis>,
    /// The start of the last attempt.
    pub last_attempt_at: Option<UtcMillis>,
    /// `true` for a failure that is final by 28.9 rules 1 and 2.
    pub final_failure: bool,
    /// The detail of a row that ended `failed`, `cancelled` or `suppressed` (28.9, 26.13).
    pub detail: Option<String>,
    /// The end of the row. `None` while the row is `pending`.
    pub finished_at: Option<UtcMillis>,
}

impl OutboxRow {
    /// Tells if the row is `pending` with 0 attempts: a row that the close cancels (25.5 rule 6).
    pub fn waits_for_first_attempt(&self) -> bool {
        self.status == RowStatus::Pending && self.attempts == 0
    }
}

/// One row of `hune_alert_transitions` (25.15).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transition {
    /// The id.
    pub id: RowId,
    /// The incident.
    pub incident: RowId,
    /// The time of the transaction (25.15 rule 4).
    pub at: UtcMillis,
    /// The kind.
    pub kind: TransitionKind,
    /// The series key, for `join` and `leave`.
    pub key: Option<String>,
    /// The channel, for the kinds `message_*`.
    pub channel: Option<String>,
    /// The row, for the kinds `message_*`.
    pub message: Option<RowId>,
    /// The detail of the table of 25.15.
    pub detail: Option<String>,
}

/// One row of `hune_alert_values` (24.9 rule 2).
#[derive(Debug, Clone, PartialEq)]
pub struct StoredValue {
    /// The time `t` of the run.
    pub at: UtcMillis,
    /// The series key.
    pub key: String,
    /// The input value of the condition: a finite number.
    pub value: f64,
    /// The level, or `None` for a clear series.
    pub level: Option<Severity>,
}

/// The worst series of the last decided run (24.10).
#[derive(Debug, Clone, PartialEq)]
pub struct Worst {
    /// The series key.
    pub key: String,
    /// The input value.
    pub value: f64,
    /// The level, or `None` when the series is clear.
    pub level: Option<Severity>,
}

/// The row of `hune_alert_runs` of one alert: the run record (24.10).
#[derive(Debug, Clone, PartialEq)]
pub struct RunRecord {
    /// The etag of the version that the run or the check used.
    pub etag: Etag,
    /// `t`, or the time of the check.
    pub last_run_at: UtcMillis,
    /// The duration of steps 1 to 8 of 24.1. 0 for `not_run`.
    pub duration_ms: u32,
    /// The class.
    pub class: RunClass,
    /// The code of 24.5, or the validation code of the check. `None` for a decided run.
    pub code: Option<String>,
    /// The ref of the fault, or `None`.
    pub fault_ref: Option<String>,
    /// The reason text of 24.12. `None` for a decided run.
    pub reason: Option<String>,
    /// The effect.
    pub effect: Effect,
    /// `t` of the last decided run. `None` for an alert with no state (24.8).
    pub last_decided_at: Option<UtcMillis>,
    /// The time of the first failed run or check after the last decided run.
    pub failing_since: Option<UtcMillis>,
    /// The items of the condition at the last decided run.
    pub items: Option<u32>,
    /// The series rows in the state breach after the run.
    pub in_breach: u32,
    /// The series rows in the state `firing` after the run.
    pub firing: u32,
    /// The series rows in the state `clearing` after the run.
    pub clearing: u32,
    /// The worst series of the last decided run.
    pub worst: Option<Worst>,
    /// The next due time (26.11).
    pub next_run_at: UtcMillis,
    /// The id of the pod (26.10 rule 15).
    pub instance: RowId,
}

/// One row of `hune_alert_run_log` (24.10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunLogRow {
    /// `t`, or the time of the check.
    pub run_at: UtcMillis,
    /// The duration.
    pub duration_ms: u32,
    /// The class.
    pub class: RunClass,
    /// The code.
    pub code: Option<String>,
    /// The ref of the fault.
    pub fault_ref: Option<String>,
    /// The effect.
    pub effect: Effect,
}

/// The rows of one pair that the machine reads: the pair, and its rows that the store holds. The machine reads the
/// `opened` row (25.8 rule 7) and the `pending` rows. The reads of 26.12 step 1 can give these rows only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairRows {
    /// The pair.
    pub pair: Pair,
    /// Its rows.
    pub rows: Vec<OutboxRow>,
}

impl PairRows {
    /// Tells if the pair is reached (25.8 rule 7): its `opened` row ended `sent` or `failed`, or waits for a retry
    /// with 1 attempt or more.
    pub fn reached(&self) -> bool {
        self.rows.iter().any(|r| {
            r.kind == RowKind::Opened
                && match r.status {
                    RowStatus::Sent | RowStatus::Failed => true,
                    RowStatus::Pending => r.attempts >= 1,
                    RowStatus::Cancelled | RowStatus::Suppressed => false,
                }
        })
    }

    /// Tells if the pair has a row that is `pending` (25.12 rule 1).
    pub fn has_pending(&self) -> bool {
        self.rows.iter().any(|r| r.status == RowStatus::Pending)
    }
}

/// An open incident of the alert with its members and its pairs (26.12 step 1).
#[derive(Debug, Clone, PartialEq)]
pub struct OpenIncident {
    /// The incident. Its `closed_at` is `None`.
    pub incident: Incident,
    /// Its members, open and left.
    pub members: Vec<Member>,
    /// Its pairs.
    pub pairs: Vec<PairRows>,
}

/// The stored state of one alert that a transaction reads first (26.12 step 1).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AlertState {
    /// The run record, or `None` (24.8).
    pub run: Option<RunRecord>,
    /// The series rows of the alert, the row of `run` included, in any order.
    pub series: Vec<SeriesRow>,
    /// The open incidents: at most one of each kind (25.4).
    pub incidents: Vec<OpenIncident>,
}

impl AlertState {
    /// Tells if the alert has a state (24.8 rule 1): its run record holds a decided run.
    pub fn has_state(&self) -> bool {
        self.run.as_ref().is_some_and(|r| r.last_decided_at.is_some())
    }
}

/// One write of a transaction (26.12, 26.13). The caller sends one statement for each item, in the order of the
/// list. A "put" inserts the row, or updates the row with the same key.
#[derive(Debug, Clone, PartialEq)]
pub enum Write {
    /// Insert or update the series row with the key (kind, key).
    PutSeries(SeriesRow),
    /// Delete the series row with this key.
    RemoveSeries {
        /// The kind of the row.
        kind: IncidentKind,
        /// The key of the row.
        key: String,
    },
    /// Insert an incident, with `open_key` = `<uid>|<kind>`.
    InsertIncident(Incident),
    /// Set the level of an incident (25.7).
    SetIncidentLevel {
        /// The incident.
        incident: RowId,
        /// The new level.
        level: Severity,
    },
    /// Close an incident: `closed_at` and `open_key` = `null` (25.5 rule 5).
    CloseIncident {
        /// The incident.
        incident: RowId,
        /// The time of the close.
        closed_at: UtcMillis,
    },
    /// Insert or update the member row with the key (incident, key).
    PutMember(Member),
    /// Insert a pair.
    InsertPair(Pair),
    /// Set the `next_seq` of a pair.
    SetNextSeq {
        /// The incident of the pair.
        incident: RowId,
        /// The channel of the pair.
        channel: String,
        /// The destination of the pair.
        dest: String,
        /// The new value.
        next_seq: u32,
    },
    /// Set the `repeat_from` of a pair (26.13 rule 8).
    SetRepeatFrom {
        /// The incident of the pair.
        incident: RowId,
        /// The channel of the pair.
        channel: String,
        /// The destination of the pair.
        dest: String,
        /// The `finished_at` of the row that ended.
        repeat_from: UtcMillis,
    },
    /// Insert a row of the outbox.
    InsertRow(OutboxRow),
    /// End a `pending` row: set `status`, `detail`, `finished_at` and `final_failure`.
    EndRow {
        /// The row.
        row: RowId,
        /// The status: `sent`, `failed`, `cancelled` or `suppressed`.
        status: RowStatus,
        /// The detail, or `None` for `sent`.
        detail: Option<String>,
        /// The end time.
        finished_at: UtcMillis,
        /// The column `final_failure`.
        final_failure: bool,
    },
    /// Start an attempt of a row (26.13 rule 4): `attempts` + 1, `last_attempt_at`, and `first_attempt_at` at the
    /// first attempt. At the first attempt, also set `word`, `level` and `body`, the frozen text of the dispatcher.
    StartAttempt {
        /// The row.
        row: RowId,
        /// The word of the text.
        word: Word,
        /// The level of the incident at the render.
        level: Severity,
        /// The start of the attempt.
        at: UtcMillis,
        /// The frozen text of the message (28.3 rule 2) at the first attempt. `None` for a retry: the row keeps its
        /// text. [`render`](render::render) gives `None`, and the dispatcher puts its text in.
        body: Option<String>,
    },
    /// Set the facts of the answer of an attempt (26.13 rule 6, 28.9 rules 6 and 7): `last_status`, `remote_code`
    /// and, for a `sent` row of the type `portal`, `targets`. The dispatcher adds it after the writes of
    /// [`finish_attempt`].
    SetSendFacts {
        /// The row.
        row: RowId,
        /// The HTTP status or the SMTP reply of the attempt: 100 to 599. `None` with no answer.
        last_status: Option<u16>,
        /// The remote code of a closed form (28.9 rule 7), or `None`.
        remote_code: Option<String>,
        /// The phones of the answer `201` of a portal: 0 to 1,000,000. `None` for another row.
        targets: Option<u32>,
    },
    /// Set the due time of a row after a failure that Hune tries again (26.13 rule 6).
    SetDue {
        /// The row.
        row: RowId,
        /// The time of the next attempt.
        due_at: UtcMillis,
    },
    /// Insert a transition (25.15).
    InsertTransition(Transition),
    /// Insert a stored value (24.9).
    InsertValue(StoredValue),
    /// Insert or update the run record.
    PutRunRecord(RunRecord),
    /// Delete the run record (25.14).
    RemoveRunRecord,
    /// Insert a row of the run log.
    InsertRunLog(RunLogRow),
}

/// The text form of a severity, for the detail of a transition.
pub(crate) fn severity_text(s: Severity) -> String {
    s.as_str().to_owned()
}
