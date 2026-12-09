// SPDX-License-Identifier: MIT OR Apache-2.0
//! The silences (25.13), the checks at render of 26.13, the attempts of a send (26.13 rules 4 to 8), the repeat
//! timer (25.12), the order of the series of a message (28.3 rule 8) and the state word (25.16 rules 1 and 2).
//!
//! The dispatcher reads the row, its incident, the members, the series rows, the pairs of the incident with their
//! rows, the silences and the configuration. [`render`] applies the checks at render in their order. When no check
//! ends the row, it gives the facts of the message ([`Message`]): the text of 28.3 is the work of the renderer.

use super::machine::{Keys, distance};
use super::{
    EndDetail, Incident, IncidentKind, LeaveReason, Member, NOTIFY_BACKOFF_MS, NOTIFY_MAX_ATTEMPTS, OutboxRow,
    PairRows, RUN_KEY, RowId, RowKind, RowStatus, SeriesRow, SeriesState, Transition, TransitionKind, Word, Write,
};
use crate::alert::document::{Level, Severity};
use crate::document::TextEnum;
use crate::time::UtcMillis;
use std::cmp::Ordering;

/// A silence (25.13): one row of `hune_alert_silences` (26.3), with the columns that the checks read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Silence {
    /// The uid of a silence of one alert.
    pub uid: Option<String>,
    /// The folder of a silence of one folder.
    pub folder: Option<String>,
    /// The series key of a silence of one series of one alert.
    pub series_key: Option<String>,
    /// `start_ms`.
    pub starts_at: UtcMillis,
    /// `end_ms`.
    pub ends_at: UtcMillis,
    /// `true` when the silence has a cancel.
    pub cancelled: bool,
}

impl Silence {
    /// Tells if the silence is active at `t` (25.13 rule 1).
    pub fn active_at(&self, t: UtcMillis) -> bool {
        self.starts_at <= t && t < self.ends_at && !self.cancelled
    }

    /// Tells if the silence covers the member `key` of an incident of the kind `kind` of the alert `uid`, whose folder
    /// at the render is `folder` (25.13 rules 2 to 4). A `series` silence never covers the incident member `run`.
    pub fn covers(&self, uid: &str, folder: &str, kind: IncidentKind, key: &str) -> bool {
        match (&self.uid, &self.folder, &self.series_key) {
            (Some(u), None, None) => u == uid,
            (Some(u), None, Some(k)) => u == uid && kind == IncidentKind::Firing && k == key,
            (None, Some(f), None) => f == folder,
            // A row that the CHECK of 26.3 refuses covers nothing.
            _ => false,
        }
    }
}

/// What the checks at render read for one row (26.13).
#[derive(Debug, Clone, Copy)]
pub struct RenderInput<'a> {
    /// The uid of the alert.
    pub uid: &'a str,
    /// The folder of the alert at the time of the render (25.13 rule 3).
    pub folder: &'a str,
    /// The incident of the row.
    pub incident: &'a Incident,
    /// The members of the incident, open and left.
    pub members: &'a [Member],
    /// The series rows of the alert: they give the state of each open member.
    pub series: &'a [SeriesRow],
    /// The pairs of the incident with their rows: the pair of the row and the number `n` of `step: k of n`.
    pub pairs: &'a [PairRows],
    /// The silences of the alert and of its folder.
    pub silences: &'a [Silence],
    /// `false` when check 5 ends the row: the channel of the row is not a block of the configuration, or its block is
    /// a bot with no lock and the pair has no destination that can send (28.6 rule 10, 28.7 rule 10).
    pub channel_known: bool,
}

/// One series of a message (28.3 rules 7 to 11).
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    /// The series key.
    pub key: String,
    /// The last value of the series, or `None`: the value text `no value`.
    pub value: Option<f64>,
    /// The level of the part `(<level>)`: the level of a series in the state `firing`. `None` for a series that is
    /// `clearing` and for each series of `RECOVERED`.
    pub level: Option<Severity>,
    /// `true` for a series in the state `firing`.
    pub firing: bool,
}

/// The facts of a message that the checks at render did not end (25.10, 28.3).
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    /// The word of the first line.
    pub word: Word,
    /// The level of the incident at the render (25.7 rule 8).
    pub level: Severity,
    /// The kind of the incident: `firing` has the series lines, `error` has the line `reason:`.
    pub kind: IncidentKind,
    /// The escalation step `k` of the pair.
    pub step: u8,
    /// The highest step `n` of the pairs of the incident.
    pub steps: u8,
    /// The line `since:`.
    pub opened_at: UtcMillis,
    /// The line `until:`, for `RECOVERED`.
    pub closed_at: Option<UtcMillis>,
    /// The line `closed: alert disabled` or `closed: alert deleted`, for `RECOVERED` after such a close (25.14).
    pub closed_by: Option<LeaveReason>,
    /// The line `reason:` of an `error` incident: `last_reason` of the member `run` (25.10 rule 3).
    pub reason: Option<String>,
    /// The series of a `firing` incident (25.10 rules 1 and 2), in byte order of the keys. [`message_order`] gives
    /// the order of 28.3 rule 8.
    pub series: Vec<Listed>,
}

/// The result of the checks at render.
#[derive(Debug, Clone, PartialEq)]
pub enum Render {
    /// A check ended the row (26.13 rule 3).
    Ended {
        /// `cancelled`, `suppressed` or `failed`.
        status: RowStatus,
        /// The detail.
        detail: EndDetail,
    },
    /// No check ended the row: the dispatcher renders this message and starts attempt 1.
    Send(Message),
}

fn transition(
    ids: &mut dyn FnMut() -> RowId,
    row: &OutboxRow,
    at: UtcMillis,
    kind: TransitionKind,
    detail: Option<String>,
) -> Transition {
    Transition {
        id: ids(),
        incident: row.incident,
        at,
        kind,
        key: None,
        channel: Some(row.channel.clone()),
        message: Some(row.id),
        detail,
    }
}

/// The writes of a row that ends at `now`: the row, `repeat_from` of its pair for `sent`, `failed` and `suppressed`
/// (26.13 rule 8), and the transition (25.15).
fn end(
    row: &OutboxRow,
    status: RowStatus,
    detail: Option<String>,
    final_failure: bool,
    now: UtcMillis,
    ids: &mut dyn FnMut() -> RowId,
) -> Vec<Write> {
    let mut out = vec![Write::EndRow { row: row.id, status, detail: detail.clone(), finished_at: now, final_failure }];
    if status != RowStatus::Cancelled {
        out.push(Write::SetRepeatFrom {
            incident: row.incident,
            channel: row.channel.clone(),
            dest: row.dest.clone(),
            repeat_from: now,
        });
    }
    let kind = match status {
        RowStatus::Sent => TransitionKind::MessageSent,
        RowStatus::Failed => TransitionKind::MessageFailed,
        RowStatus::Cancelled => TransitionKind::MessageCancelled,
        RowStatus::Suppressed | RowStatus::Pending => TransitionKind::MessageSuppressed,
    };
    out.push(Write::InsertTransition(transition(ids, row, now, kind, detail)));
    out
}

/// The open members of a `firing` incident at the render (25.10 rule 1), with their state from the series rows. An
/// open member with no series row counts as `firing`.
fn open_members(input: &RenderInput<'_>) -> Vec<Listed> {
    let mut out: Vec<Listed> = input
        .members
        .iter()
        .filter(|m| m.left.is_none())
        .map(|m| {
            let firing = input
                .series
                .iter()
                .find(|r| r.kind == IncidentKind::Firing && r.key == m.key)
                .is_none_or(|r| r.state == SeriesState::Firing);
            Listed { key: m.key.clone(), value: m.last_value, level: firing.then_some(m.level), firing }
        })
        .collect();
    out.sort_by(|a, b| a.key.as_bytes().cmp(b.key.as_bytes()));
    out
}

/// Applies the checks at render of 26.13 to a `pending` row with 0 attempts, at `now`, in their order:
///
/// 1. the incident is closed (`opened`, `raised`, `repeat`): `cancelled`, `incident_closed`;
/// 2. a silence covers each series of the row, or the alert for an `error` incident (`opened`, `raised`,
///    `repeat`): `suppressed`, `silenced`;
/// 3. the pair has no `sent` row (`raised`, `recovered`): `suppressed`, `never_opened`;
/// 4. the level of the incident is not above the `level` of the last `sent` row of the pair (`raised`):
///    `suppressed`, `level_fell`;
/// 5. the channel is not a block of the configuration, or its block is a bot with no lock and the pair has no
///    destination that can send (each kind): `failed`, `unknown_channel`, with `final_failure`.
///
/// A row that a check ends gets its writes. Else the result holds the message, and the writes start attempt 1 with
/// the word and the level of the render. The text of the message is the work of the renderer. When it is above the
/// limit of the type, the caller gives [`text_too_long`] in place of these writes (28.3 rule 31).
pub fn render(
    row: &OutboxRow,
    input: &RenderInput<'_>,
    now: UtcMillis,
    ids: &mut dyn FnMut() -> RowId,
) -> (Render, Vec<Write>) {
    let inc = input.incident;
    let notice = matches!(row.kind, RowKind::Opened | RowKind::Raised | RowKind::Repeat);
    let pair_rows: &[OutboxRow] = input
        .pairs
        .iter()
        .find(|p| p.pair.channel == row.channel && p.pair.dest == row.dest)
        .map_or(&[], |p| p.rows.as_slice());
    let last_sent = pair_rows.iter().filter(|r| r.status == RowStatus::Sent).max_by_key(|r| r.seq);
    let mut ended = |status: RowStatus, detail: EndDetail| {
        let final_failure = detail == EndDetail::UnknownChannel;
        let writes = end(row, status, Some(detail.as_str().to_owned()), final_failure, now, ids);
        (Render::Ended { status, detail }, writes)
    };
    if notice && inc.closed_at.is_some() {
        return ended(RowStatus::Cancelled, EndDetail::IncidentClosed);
    }
    let active: Vec<&Silence> = input.silences.iter().filter(|s| s.active_at(now)).collect();
    let mut listed = match (inc.kind, row.kind) {
        (IncidentKind::Error, _) => Vec::new(),
        (IncidentKind::Firing, RowKind::Recovered) => {
            let mut all: Vec<Listed> = input
                .members
                .iter()
                .map(|m| Listed { key: m.key.clone(), value: m.last_value, level: None, firing: false })
                .collect();
            all.sort_by(|a, b| a.key.as_bytes().cmp(b.key.as_bytes()));
            all
        }
        (IncidentKind::Firing, _) => open_members(input),
    };
    if notice {
        let covered = |key: &str| active.iter().any(|s| s.covers(input.uid, input.folder, inc.kind, key));
        let silenced = match inc.kind {
            IncidentKind::Firing => {
                listed.retain(|l| !covered(&l.key));
                listed.is_empty()
            }
            IncidentKind::Error => covered(RUN_KEY),
        };
        if silenced {
            return ended(RowStatus::Suppressed, EndDetail::Silenced);
        }
    }
    if matches!(row.kind, RowKind::Raised | RowKind::Recovered) && last_sent.is_none() {
        return ended(RowStatus::Suppressed, EndDetail::NeverOpened);
    }
    if row.kind == RowKind::Raised
        && let Some(sent) = last_sent
        && inc.level.rank() <= sent.level.rank()
    {
        return ended(RowStatus::Suppressed, EndDetail::LevelFell);
    }
    if !input.channel_known {
        return ended(RowStatus::Failed, EndDetail::UnknownChannel);
    }
    let incident_word = match inc.kind {
        IncidentKind::Firing => Word::Firing,
        IncidentKind::Error => Word::Error,
    };
    let word = match row.kind {
        RowKind::Opened => incident_word,
        RowKind::Raised => Word::Raised,
        // 25.12 rule 4: `REPEAT` when the pair has a `sent` row.
        RowKind::Repeat => {
            if last_sent.is_some() {
                Word::Repeat
            } else {
                incident_word
            }
        }
        RowKind::Recovered => Word::Recovered,
    };
    let closed_by = if row.kind == RowKind::Recovered {
        input
            .members
            .iter()
            .filter_map(|m| m.left.map(|l| l.reason))
            .find(|r| matches!(r, LeaveReason::Disabled | LeaveReason::Deleted))
    } else {
        None
    };
    let reason = match inc.kind {
        IncidentKind::Error => {
            input.members.iter().find(|m| m.key == RUN_KEY).and_then(|m| m.failure.as_ref()).map(|f| f.reason.clone())
        }
        IncidentKind::Firing => None,
    };
    let message = Message {
        word,
        level: inc.level,
        kind: inc.kind,
        step: row.step,
        steps: input.pairs.iter().map(|p| p.pair.step).max().unwrap_or(row.step),
        opened_at: inc.opened_at,
        closed_at: inc.closed_at,
        closed_by,
        reason,
        series: listed,
    };
    let writes = vec![Write::StartAttempt { row: row.id, word, level: inc.level, at: now, body: None }];
    (Render::Send(message), writes)
}

/// The writes of a row whose rendered text is above the limit of its type (28.3 rule 31, 26.13 rule 4): the row ends
/// `failed` with the class `text_too_long`, with 0 attempts and `final_failure` = `true`. Hune sends no request.
/// The caller gives these writes in place of the writes that [`render`] gave for the message.
pub fn text_too_long(row: &OutboxRow, now: UtcMillis, ids: &mut dyn FnMut() -> RowId) -> Vec<Write> {
    end(row, RowStatus::Failed, Some(EndDetail::TextTooLong.as_str().to_owned()), true, now, ids)
}

/// The result of one attempt of a send (28.9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendResult {
    /// The attempt ended in success.
    Sent,
    /// The attempt failed with a class of 28.9 rule 1. `retry` tells if 28.9 tries the class again.
    Failed {
        /// The class: `dns`, `connect`, `tls`, `timeout`, `protocol`, `status`, `rejected` or `smtp`.
        class: String,
        /// `true` when 28.9 rules 1 and 2 try this failure again.
        retry: bool,
    },
}

/// The writes of the second transaction of a send (26.13 rules 6 to 8), at `now`. `row` is the row after the start
/// of its attempt: `attempts` counts this attempt.
///
/// - A success ends the row `sent` and sets `repeat_from` of the pair.
/// - A failure that Hune tries again, before attempt [`NOTIFY_MAX_ATTEMPTS`], sets the due time to `now` plus the
///   wait of `NOTIFY_BACKOFF` for this attempt.
/// - Else the row ends `failed` with the class as its detail. `final_failure` is `true` when the failure is final by
///   28.9 rules 1 and 2.
pub fn finish_attempt(
    row: &OutboxRow,
    result: &SendResult,
    now: UtcMillis,
    ids: &mut dyn FnMut() -> RowId,
) -> Vec<Write> {
    finish_attempt_with(row, result, now, &NOTIFY_BACKOFF_MS, ids)
}

/// [`finish_attempt`] with the waits `backoff_ms` in place of `NOTIFY_BACKOFF`. The release uses the waits of 26.2; a
/// test gives smaller waits, as the hooks of 32.1 rule 3 scale the constants of 26.2 (AL-C07).
pub fn finish_attempt_with(
    row: &OutboxRow,
    result: &SendResult,
    now: UtcMillis,
    backoff_ms: &[u64; 5],
    ids: &mut dyn FnMut() -> RowId,
) -> Vec<Write> {
    match result {
        SendResult::Sent => end(row, RowStatus::Sent, None, false, now, ids),
        SendResult::Failed { class, retry } => {
            if *retry && row.attempts < NOTIFY_MAX_ATTEMPTS {
                let wait = backoff_ms[usize::from(row.attempts.max(1) - 1).min(backoff_ms.len() - 1)];
                let due_at = UtcMillis::from_millis(now.as_millis().saturating_add(i64::try_from(wait).unwrap_or(0)));
                vec![Write::SetDue { row: row.id, due_at }]
            } else {
                end(row, RowStatus::Failed, Some(class.clone()), !*retry, now, ids)
            }
        }
    }
}

/// The start of a retry (26.13 rule 4): the row keeps its word and its level, and no check runs again. No write for
/// a row that has no word: such a row never had an attempt.
pub fn retry_attempt(row: &OutboxRow, now: UtcMillis) -> Vec<Write> {
    row.word.map_or_else(Vec::new, |word| {
        vec![Write::StartAttempt { row: row.id, word, level: row.level, at: now, body: None }]
    })
}

/// The repeat timer of an open incident at `now` (25.12, 26.13 rule 8). A pair gets one `repeat` row when it is
/// reached, has no `pending` row, and `repeat_from` plus `alerting.repeat_interval` is at or before `now`. The row is
/// due at that time. The pairs go in the order of the step, then of the channel name in byte order.
pub fn repeat_rows(
    incident: &Incident,
    pairs: &[PairRows],
    now: UtcMillis,
    keys: &Keys,
    ids: &mut dyn FnMut() -> RowId,
) -> Vec<Write> {
    if incident.closed_at.is_some() {
        return Vec::new();
    }
    let mut order: Vec<&PairRows> = pairs.iter().collect();
    order.sort_by(|a, b| {
        a.pair
            .step
            .cmp(&b.pair.step)
            .then_with(|| a.pair.channel.as_bytes().cmp(b.pair.channel.as_bytes()))
            .then_with(|| a.pair.dest.as_bytes().cmp(b.pair.dest.as_bytes()))
    });
    let interval = i64::try_from(keys.repeat_interval_ms).unwrap_or(i64::MAX);
    let mut rows = Vec::new();
    let mut seqs = Vec::new();
    let mut transitions = Vec::new();
    for p in order {
        let Some(from) = p.pair.repeat_from else { continue };
        let due_at = UtcMillis::from_millis(from.as_millis().saturating_add(interval));
        if !p.reached() || p.has_pending() || due_at > now {
            continue;
        }
        let row = OutboxRow {
            id: ids(),
            incident: incident.id,
            channel: p.pair.channel.clone(),
            dest: p.pair.dest.clone(),
            seq: p.pair.next_seq,
            kind: RowKind::Repeat,
            step: p.pair.step,
            level: incident.level,
            word: None,
            status: RowStatus::Pending,
            created_at: now,
            due_at,
            attempts: 0,
            first_attempt_at: None,
            last_attempt_at: None,
            final_failure: false,
            detail: None,
            finished_at: None,
        };
        let detail = Some(RowKind::Repeat.as_str().to_owned());
        transitions.push(Write::InsertTransition(transition(ids, &row, now, TransitionKind::MessageCreated, detail)));
        seqs.push(Write::SetNextSeq {
            incident: incident.id,
            channel: p.pair.channel.clone(),
            dest: p.pair.dest.clone(),
            next_seq: p.pair.next_seq.saturating_add(1),
        });
        rows.push(Write::InsertRow(row));
    }
    rows.extend(seqs);
    rows.extend(transitions);
    rows
}

/// Sorts the series of a message (28.3 rule 8). The series in the state `firing` come first, by level from
/// `critical` to `info`. Then the distance of 24.9 rule 8 from `first`, the level 1 of the condition, the largest
/// first, with a series with no value first in its level. Then the key in byte order. `RECOVERED` uses the byte
/// order of the key only.
pub fn message_order(series: &mut [Listed], first: Option<&Level>, recovered: bool) {
    if recovered {
        series.sort_by(|a, b| a.key.as_bytes().cmp(b.key.as_bytes()));
        return;
    }
    let rank = |l: &Listed| l.level.map_or(0, |s| u16::from(s.rank()) + 1);
    series.sort_by(|a, b| {
        b.firing
            .cmp(&a.firing)
            .then_with(|| rank(b).cmp(&rank(a)))
            .then_with(|| match (a.value, b.value) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Less,
                (Some(_), None) => Ordering::Greater,
                (Some(x), Some(y)) => {
                    let (dx, dy) = first.map_or((0.0, 0.0), |l| (distance(l, x), distance(l, y)));
                    dy.partial_cmp(&dx).unwrap_or(Ordering::Equal)
                }
            })
            .then_with(|| a.key.as_bytes().cmp(b.key.as_bytes()))
    });
}

/// The state word of an alert and its level word (25.16 rules 1 and 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateWord {
    /// `Disabled`.
    Disabled,
    /// `Error`, with the level of the open `error` incident. A class S fault with no open `error` incident has no
    /// level word.
    Error(Option<Severity>),
    /// `Firing`, with the level of the open `firing` incident.
    Firing(Severity),
    /// `OK`.
    Ok,
}

/// The state word of an alert (25.16 rule 1): the first of `Disabled`, `Error`, `Firing` and `OK` that holds.
/// `enabled` is `None` for a stored document that fails a class S check: Hune cannot read its `enabled`.
pub fn state_word(enabled: Option<bool>, open: &[Incident]) -> StateWord {
    let level = |kind: IncidentKind| open.iter().find(|i| i.kind == kind && i.closed_at.is_none()).map(|i| i.level);
    if enabled == Some(false) {
        return StateWord::Disabled;
    }
    match (enabled, level(IncidentKind::Error), level(IncidentKind::Firing)) {
        (None, error, _) => StateWord::Error(error),
        (_, Some(error), _) => StateWord::Error(Some(error)),
        (_, None, Some(firing)) => StateWord::Firing(firing),
        (_, None, None) => StateWord::Ok,
    }
}
