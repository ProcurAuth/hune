// SPDX-License-Identifier: MIT OR Apache-2.0
//! One run of an alert on its stored state (24.7 to 24.10, 25.2 to 25.12), the failed write of 26.12 rule 5, a
//! failed check of 25.14 rule 2 and the disable or the delete of 25.14.
//!
//! Each function reads the stored state of one alert ([`AlertState`]) and gives the writes of one transaction, in
//! the order of the steps of 26.12:
//!
//! 1. the series rows (step 2), the series of the condition in byte order of their keys, then `run`;
//! 2. the incidents that open, their pairs and their `opened` rows (steps 3 and 4);
//! 3. the closes: the incident, the cancelled rows, then the `recovered` rows (steps 5 and 6);
//! 4. the member rows (steps 3 and 7);
//! 5. the levels and the `raised` rows (step 8);
//! 6. the `next_seq` of the pairs, the transitions in the order of 25.15 and the stored values (step 9);
//! 7. the run record and the run log row (step 10).
//!
//! The kind `firing` comes before the kind `error` in each step. Inside one incident, the joins come before the
//! leaves, and the close comes after both. So a series that joins and a series that leaves in one run keep the
//! incident open, whatever the byte order of their keys.

use super::reason::{CheckFault, RefPlace, reason_text};
use super::{
    AlertState, Effect, EndDetail, Incident, IncidentKind, Leave, LeaveReason, MAX_SERIES_ROWS_FACTOR, Member,
    OpenIncident, OutboxRow, Pair, PairRows, RUN_KEY, RowId, RowKind, RowStatus, RunClass, RunFailure, RunLogRow,
    RunRecord, SeriesRow, SeriesState, StoredValue, Transition, TransitionKind, Worst, Write, higher, severity_text,
};
use crate::alert::document::{Alert, ExpressionBody, FailureOption, Level, LevelIs, NotifyStep, Severity};
use crate::alert::expr::{ConditionItem, Outcome, RunCode};
use crate::document::TextEnum;
use crate::etag::Etag;
use crate::time::UtcMillis;
use std::collections::{BTreeMap, BTreeSet};

/// The keys of the block `alerting` that the machine reads (29.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keys {
    /// `alerting.group_window`, in milliseconds (25.11).
    pub group_window_ms: u64,
    /// `alerting.repeat_interval`, in milliseconds (25.12).
    pub repeat_interval_ms: u64,
    /// `alerting.max_series`: the unit of the bound of the series rows (25.2 rule 9).
    pub max_series: u64,
}

/// A check of 25.14 rule 2 that failed (26.11 rules 10 to 12).
#[derive(Debug, Clone, Copy)]
pub struct Check<'a> {
    /// The stored version that the check read (25.5 rule 3).
    pub alert: &'a Alert,
    /// The etag of that version.
    pub etag: &'a Etag,
    /// `wall()` at the start of the transaction (26.11 rule 12).
    pub t: UtcMillis,
    /// The first fault of the check.
    pub fault: &'a CheckFault,
    /// The id of the pod (26.10 rule 15).
    pub instance: RowId,
}

/// One run of an alert, with the facts that the leader measures (24.1, 24.10).
#[derive(Debug, Clone, Copy)]
pub struct Run<'a> {
    /// The stored version that the run used (24.1 step 2).
    pub alert: &'a Alert,
    /// The etag of that version.
    pub etag: &'a Etag,
    /// The start time of the run (24.2).
    pub t: UtcMillis,
    /// The time from step 1 to the end of step 8 of 24.1, on `mono()`.
    pub duration_ms: u32,
    /// The next due time (26.11 rule 6).
    pub next_run_at: UtcMillis,
    /// The id of the pod (26.10 rule 15).
    pub instance: RowId,
}

/// The distance of a value from level 1 of the condition (24.9 rule 8). A value in breach has a positive distance.
/// A level of a valid alert has 1 value for `above` and `below`, 2 for `within` and `outside` (23.19). Another level
/// gives 0.
pub fn distance(first: &Level, v: f64) -> f64 {
    match (first.is, first.values.as_slice()) {
        (LevelIs::Above, [x]) => v - x,
        (LevelIs::Below, [x]) => x - v,
        (LevelIs::Within, [x0, x1]) => (v - x0).min(x1 - v),
        (LevelIs::Outside, [x0, x1]) => (x0 - v).max(v - x1),
        _ => 0.0,
    }
}

/// The worst series of the items of a decided run (24.10): the greatest distance, then the first key in byte order.
/// `None` for no item.
pub fn worst_series(items: &[ConditionItem], first: Option<&Level>) -> Option<Worst> {
    let mut best: Option<(&ConditionItem, f64)> = None;
    for item in items {
        let d = first.map_or(0.0, |l| distance(l, item.value));
        let better = match best {
            None => true,
            Some((b, bd)) => d > bd || (d == bd && item.key.as_bytes() < b.key.as_bytes()),
        };
        if better {
            best = Some((item, d));
        }
    }
    best.map(|(i, _)| Worst { key: i.key.clone(), value: i.value, level: i.level })
}

/// The levels of the condition of a version (23.19).
fn condition_steps(alert: &Alert) -> &[Level] {
    match alert.condition_expression().map(|e| &e.body) {
        Some(ExpressionBody::Threshold { steps, .. }) => steps,
        _ => &[],
    }
}

/// The highest severity of the levels of the condition (24.7 rule 2, 25.7 rule 3). A valid alert has 1 level or
/// more. With no level, the result is `critical`: the closed choice.
fn highest_severity(steps: &[Level]) -> Severity {
    steps.iter().map(|l| l.severity).reduce(higher).unwrap_or(Severity::Critical)
}

fn ms(d: Option<&crate::alert::document::DurationText>) -> u64 {
    d.map_or(0, |d| d.ms())
}

fn plus(t: UtcMillis, ms: u64) -> UtcMillis {
    UtcMillis::from_millis(t.as_millis().saturating_add(i64::try_from(ms).unwrap_or(i64::MAX)))
}

/// Tells if `t` minus `since` is at least `limit` (25.2). A negative difference is below each limit (24.2 rule 8).
fn reached(t: UtcMillis, since: UtcMillis, limit: u64) -> bool {
    let elapsed = i128::from(t.as_millis()) - i128::from(since.as_millis());
    elapsed >= i128::from(limit)
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The result of a run for one series (21.6).
#[derive(Debug, Clone)]
enum Res {
    /// A breach result with its level. `value` is the input value of a decided run, else `None` (no change of
    /// `last_value`). `failure` is the failure of the run, for `run` only.
    Breach { level: Severity, value: Option<f64>, failure: Option<RunFailure> },
    /// A clear result. `value` is the input value of a decided run that gave the series, else `None`.
    Clear { value: Option<f64> },
}

/// The move of a series in the table of 25.2 that changes the members (25.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Move {
    Stay,
    Join,
    Leave,
}

/// What the table of 25.2 gives for one series.
#[derive(Debug, Clone)]
struct Moved {
    key: String,
    old: Option<SeriesRow>,
    /// The row after the run, or `None` when the series is clear.
    new: Option<SeriesRow>,
    /// The row with the level, the value and the failure of the result, also when the table removes it (26.12 step
    /// 7: a series whose row step 2 removed gets them too).
    last: Option<SeriesRow>,
    moved: Move,
}

/// The table of 25.2 for one series and one result. `fire_after` and `keep` are in milliseconds, 0 for `null`.
fn table(
    kind: IncidentKind,
    key: &str,
    old: Option<&SeriesRow>,
    res: &Res,
    t: UtcMillis,
    fire_after: u64,
    keep: u64,
) -> Moved {
    let mut out = Moved { key: key.to_owned(), old: old.cloned(), new: None, last: None, moved: Move::Stay };
    let Some(old) = old else {
        // From clear: a breach result makes the row with `breach_since` = `t`.
        if let Res::Breach { level, value, failure } = res {
            let mut row = SeriesRow {
                kind,
                key: key.to_owned(),
                state: SeriesState::Breach,
                level: *level,
                breach_since: t,
                clear_since: None,
                last_value: *value,
                failure: failure.clone(),
            };
            if reached(t, t, fire_after) {
                row.state = SeriesState::Firing;
                out.moved = Move::Join;
            }
            out.last = Some(row.clone());
            out.new = Some(row);
        }
        return out;
    };
    let mut row = old.clone();
    match res {
        Res::Breach { level, value, failure } => {
            row.level = *level;
            if value.is_some() {
                row.last_value = *value;
            }
            if failure.is_some() {
                row.failure = failure.clone();
            }
            match old.state {
                SeriesState::Breach => {
                    if reached(t, old.breach_since, fire_after) {
                        row.state = SeriesState::Firing;
                        out.moved = Move::Join;
                    }
                }
                SeriesState::Firing => {}
                // No join: the series is a member (Grafana rule).
                SeriesState::Clearing => {
                    row.state = SeriesState::Firing;
                    row.clear_since = None;
                }
            }
            out.last = Some(row.clone());
            out.new = Some(row);
        }
        Res::Clear { value } => {
            if value.is_some() {
                row.last_value = *value;
            }
            match old.state {
                // A breach that waits never sends a message: the row goes with no leave.
                SeriesState::Breach => out.last = Some(row),
                SeriesState::Firing => {
                    if reached(t, t, keep) {
                        out.moved = Move::Leave;
                        out.last = Some(row);
                    } else {
                        row.state = SeriesState::Clearing;
                        row.clear_since = Some(t);
                        out.last = Some(row.clone());
                        out.new = Some(row);
                    }
                }
                SeriesState::Clearing => {
                    let since = old.clear_since.unwrap_or(t);
                    if reached(t, since, keep) {
                        out.moved = Move::Leave;
                        out.last = Some(row);
                    } else {
                        out.last = Some(row.clone());
                        out.new = Some(row);
                    }
                }
            }
        }
    }
    out
}

/// The transitions of one incident, in the groups of 25.15 rule 2.
#[derive(Default)]
struct Trans {
    open: Vec<Transition>,
    joins: Vec<Transition>,
    leaves: Vec<Transition>,
    level: Vec<Transition>,
    close: Vec<Transition>,
    cancels: Vec<Transition>,
    creates: Vec<Transition>,
}

impl Trans {
    fn into_writes(self) -> impl Iterator<Item = Write> {
        self.open
            .into_iter()
            .chain(self.joins)
            .chain(self.leaves)
            .chain(self.level)
            .chain(self.close)
            .chain(self.cancels)
            .chain(self.creates)
            .map(Write::InsertTransition)
    }
}

/// The writes of one transaction, in the groups of the steps of 26.12.
struct Tx<'a> {
    t: UtcMillis,
    keys: &'a Keys,
    ids: &'a mut dyn FnMut() -> RowId,
    series: Vec<Write>,
    opens: Vec<Write>,
    closes: Vec<Write>,
    members: Vec<Write>,
    levels: Vec<Write>,
    seqs: Vec<Write>,
    transitions: Vec<Write>,
    values: Vec<Write>,
    record: Vec<Write>,
}

/// A pair with the `seq` of its next row (26.12 step 9).
struct PairWork<'s> {
    rows: &'s PairRows,
    next_seq: u32,
}

impl<'a> Tx<'a> {
    fn new(t: UtcMillis, keys: &'a Keys, ids: &'a mut dyn FnMut() -> RowId) -> Tx<'a> {
        Tx {
            t,
            keys,
            ids,
            series: Vec::new(),
            opens: Vec::new(),
            closes: Vec::new(),
            members: Vec::new(),
            levels: Vec::new(),
            seqs: Vec::new(),
            transitions: Vec::new(),
            values: Vec::new(),
            record: Vec::new(),
        }
    }

    fn finish(self) -> Vec<Write> {
        let mut out = self.series;
        out.extend(self.opens);
        out.extend(self.closes);
        out.extend(self.members);
        out.extend(self.levels);
        out.extend(self.seqs);
        out.extend(self.transitions);
        out.extend(self.values);
        out.extend(self.record);
        out
    }

    fn transition(
        &mut self,
        incident: RowId,
        kind: TransitionKind,
        key: Option<&str>,
        row: Option<(&str, RowId)>,
        detail: Option<String>,
    ) -> Transition {
        Transition {
            id: (self.ids)(),
            incident,
            at: self.t,
            kind,
            key: key.map(str::to_owned),
            channel: row.map(|(c, _)| c.to_owned()),
            message: row.map(|(_, id)| id),
            detail,
        }
    }

    /// The writes of the series rows that changed (26.12 step 2).
    fn series_writes(&mut self, moves: &[Moved]) {
        for m in moves {
            match (&m.old, &m.new) {
                (_, Some(new)) if m.old.as_ref() != Some(new) => self.series.push(Write::PutSeries(new.clone())),
                (Some(old), None) => {
                    self.series.push(Write::RemoveSeries { kind: old.kind, key: old.key.clone() });
                }
                _ => {}
            }
        }
    }

    /// A row of a pair with the next `seq` of the pair (26.12 step 9).
    fn row(&mut self, pair: &mut PairWork<'_>, kind: RowKind, level: Severity, due_at: UtcMillis) -> OutboxRow {
        let seq = pair.next_seq;
        pair.next_seq = pair.next_seq.saturating_add(1);
        let p = &pair.rows.pair;
        OutboxRow {
            id: (self.ids)(),
            incident: p.incident,
            channel: p.channel.clone(),
            dest: p.dest.clone(),
            seq,
            kind,
            step: p.step,
            level,
            word: None,
            status: RowStatus::Pending,
            created_at: self.t,
            due_at,
            attempts: 0,
            first_attempt_at: None,
            last_attempt_at: None,
            final_failure: false,
            detail: None,
            finished_at: None,
        }
    }

    /// Opens an incident of a kind for the series that join (25.5 rules 1 to 3, 25.8 rule 1): the incident, one pair
    /// for each channel of each escalation step of `notify`, one `opened` row for each pair, and the members.
    fn open(&mut self, kind: IncidentKind, level: Severity, joins: &[&Moved], notify: &[NotifyStep]) {
        let incident = Incident { id: (self.ids)(), kind, level, opened_at: self.t, closed_at: None };
        let mut tr = Trans::default();
        tr.open.push(self.transition(incident.id, TransitionKind::IncidentOpen, None, None, None));
        self.opens.push(Write::InsertIncident(incident.clone()));
        // One pair for each item: the triple of the channel, the destination and the step (25.8 rule 1). The pair
        // freezes the destination and its label (25.8 rule 12). A text item has the empty destination.
        let mut pairs: Vec<(u8, &str, &str, Option<&str>, u64)> = Vec::new();
        for (i, step) in notify.iter().enumerate() {
            let k = u8::try_from(i + 1).unwrap_or(u8::MAX);
            for item in &step.channels {
                pairs.push((k, item.channel(), item.to().unwrap_or(""), item.label(), step.after.ms()));
            }
        }
        pairs.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| a.1.as_bytes().cmp(b.1.as_bytes()))
                .then_with(|| a.2.as_bytes().cmp(b.2.as_bytes()))
        });
        for (step, channel, dest, label, _) in &pairs {
            let pair = Pair {
                incident: incident.id,
                channel: (*channel).to_owned(),
                dest: (*dest).to_owned(),
                dest_label: (!dest.is_empty()).then(|| label.map(str::to_owned)).flatten(),
                step: *step,
                created_at: self.t,
                repeat_from: None,
                next_seq: 1,
            };
            self.opens.push(Write::InsertPair(pair));
        }
        for (step, channel, dest, _, after) in &pairs {
            let row = OutboxRow {
                id: (self.ids)(),
                incident: incident.id,
                channel: (*channel).to_owned(),
                dest: (*dest).to_owned(),
                seq: 0,
                kind: RowKind::Opened,
                step: *step,
                level,
                word: None,
                status: RowStatus::Pending,
                created_at: self.t,
                due_at: plus(plus(self.t, *after), self.keys.group_window_ms),
                attempts: 0,
                first_attempt_at: None,
                last_attempt_at: None,
                final_failure: false,
                detail: None,
                finished_at: None,
            };
            let created = self.transition(
                incident.id,
                TransitionKind::MessageCreated,
                None,
                Some((channel, row.id)),
                Some(RowKind::Opened.as_str().to_owned()),
            );
            tr.creates.push(created);
            self.opens.push(Write::InsertRow(row));
        }
        for j in joins {
            let Some(src) = &j.new else { continue };
            let member = Member {
                incident: incident.id,
                key: j.key.clone(),
                level: src.level,
                last_value: src.last_value,
                failure: src.failure.clone(),
                joined_at: self.t,
                left: None,
            };
            tr.joins.push(self.transition(incident.id, TransitionKind::Join, Some(&j.key), None, None));
            self.members.push(Write::PutMember(member));
        }
        self.transitions.extend(tr.into_writes());
    }

    /// Closes an incident (25.5 rules 5 to 7): it lists the reached pairs first, then cancels each `opened`,
    /// `raised` and `repeat` row that is `pending` with 0 attempts, then makes one `recovered` row for each reached
    /// pair.
    fn close(&mut self, incident: &Incident, pairs: &mut [PairWork<'_>], tr: &mut Trans) {
        tr.close.push(self.transition(incident.id, TransitionKind::IncidentClose, None, None, None));
        self.closes.push(Write::CloseIncident { incident: incident.id, closed_at: self.t });
        let reached: Vec<bool> = pairs.iter().map(|p| p.rows.reached()).collect();
        for p in pairs.iter() {
            let mut rows: Vec<&OutboxRow> =
                p.rows.rows.iter().filter(|r| r.waits_for_first_attempt() && r.kind != RowKind::Recovered).collect();
            rows.sort_by_key(|r| r.seq);
            for r in rows {
                let detail = EndDetail::IncidentClosed.as_str().to_owned();
                self.closes.push(Write::EndRow {
                    row: r.id,
                    status: RowStatus::Cancelled,
                    detail: Some(detail.clone()),
                    finished_at: self.t,
                    final_failure: false,
                });
                let cancelled = self.transition(
                    incident.id,
                    TransitionKind::MessageCancelled,
                    None,
                    Some((&r.channel, r.id)),
                    Some(detail),
                );
                tr.cancels.push(cancelled);
            }
        }
        let due = plus(self.t, self.keys.group_window_ms);
        for (p, reached) in pairs.iter_mut().zip(reached) {
            if !reached {
                continue;
            }
            let row = self.row(p, RowKind::Recovered, incident.level, due);
            let created = self.transition(
                incident.id,
                TransitionKind::MessageCreated,
                None,
                Some((&row.channel, row.id)),
                Some(RowKind::Recovered.as_str().to_owned()),
            );
            tr.creates.push(created);
            self.closes.push(Write::InsertRow(row));
        }
    }

    /// Sets a new level of an open incident (25.7 rules 5 and 6). A rise makes one `raised` row for each reached
    /// pair that has no `raised` row `pending` with 0 attempts (25.8 rule 8, 25.9 rule d).
    fn level(&mut self, incident: &Incident, new: Severity, pairs: &mut [PairWork<'_>], tr: &mut Trans) {
        if new == incident.level {
            return;
        }
        self.levels.push(Write::SetIncidentLevel { incident: incident.id, level: new });
        if new.rank() < incident.level.rank() {
            tr.level.push(self.transition(
                incident.id,
                TransitionKind::LevelFall,
                None,
                None,
                Some(severity_text(new)),
            ));
            return;
        }
        tr.level.push(self.transition(incident.id, TransitionKind::LevelRise, None, None, Some(severity_text(new))));
        let due = plus(self.t, self.keys.group_window_ms);
        for p in pairs.iter_mut() {
            let waiting = p.rows.rows.iter().any(|r| r.kind == RowKind::Raised && r.waits_for_first_attempt());
            if !p.rows.reached() || waiting {
                continue;
            }
            let row = self.row(p, RowKind::Raised, new, due);
            let created = self.transition(
                incident.id,
                TransitionKind::MessageCreated,
                None,
                Some((&row.channel, row.id)),
                Some(RowKind::Raised.as_str().to_owned()),
            );
            tr.creates.push(created);
            self.levels.push(Write::InsertRow(row));
        }
    }

    /// The `next_seq` of the pairs that got rows.
    fn seqs(&mut self, pairs: &[PairWork<'_>]) {
        for p in pairs {
            if p.next_seq != p.rows.pair.next_seq {
                self.seqs.push(Write::SetNextSeq {
                    incident: p.rows.pair.incident,
                    channel: p.rows.pair.channel.clone(),
                    dest: p.rows.pair.dest.clone(),
                    next_seq: p.next_seq,
                });
            }
        }
    }

    /// The incident of one kind after the moves of its series (25.5 to 25.8): open, join, leave, the copy of the
    /// member columns (26.12 step 7), close, level. `level` gives the level of the incident from its series after
    /// the run, or `None` when the level stays (25.7 rule 1).
    fn incident(
        &mut self,
        kind: IncidentKind,
        open: Option<&OpenIncident>,
        moves: &[Moved],
        notify: &[NotifyStep],
        level: &dyn Fn(&BTreeMap<String, Member>) -> Option<Severity>,
    ) {
        let joins: Vec<&Moved> = moves.iter().filter(|m| m.moved == Move::Join).collect();
        let leaves: Vec<&Moved> = moves.iter().filter(|m| m.moved == Move::Leave).collect();
        let Some(oi) = open else {
            // With no open incident, no series is a member: a series in the state `firing` or `clearing` always has
            // an open member row (25.6). A leave here has no row to change.
            if !joins.is_empty() {
                let members: BTreeMap<String, Member> = joins
                    .iter()
                    .filter_map(|j| j.new.as_ref())
                    .map(|r| {
                        let m = Member {
                            incident: RowId([0; 16]),
                            key: r.key.clone(),
                            level: r.level,
                            last_value: r.last_value,
                            failure: None,
                            joined_at: self.t,
                            left: None,
                        };
                        (r.key.clone(), m)
                    })
                    .collect();
                // 25.7 rule 2: the highest level of the series that join; rule 3 for the kind `error`.
                let first = joins.first().and_then(|j| j.new.as_ref()).map_or(Severity::Info, |r| r.level);
                self.open(kind, level(&members).unwrap_or(first), &joins, notify);
            }
            return;
        };
        let incident = &oi.incident;
        let mut tr = Trans::default();
        let before: BTreeMap<String, &Member> = oi.members.iter().map(|m| (m.key.clone(), m)).collect();
        let mut members: BTreeMap<String, Member> = oi.members.iter().map(|m| (m.key.clone(), m.clone())).collect();
        for j in &joins {
            let Some(src) = &j.new else { continue };
            members.entry(j.key.clone()).and_modify(|m| m.left = None).or_insert_with(|| Member {
                incident: incident.id,
                key: j.key.clone(),
                level: src.level,
                last_value: src.last_value,
                failure: src.failure.clone(),
                joined_at: self.t,
                left: None,
            });
            tr.joins.push(self.transition(incident.id, TransitionKind::Join, Some(&j.key), None, None));
        }
        for l in &leaves {
            if let Some(m) = members.get_mut(&l.key) {
                m.left = Some(Leave { at: self.t, reason: LeaveReason::Recovered });
            }
            let detail = Some(LeaveReason::Recovered.as_str().to_owned());
            tr.leaves.push(self.transition(incident.id, TransitionKind::Leave, Some(&l.key), None, detail));
        }
        // 26.12 step 7: the level, the value and the failure of each open member, and of each member that left in
        // this run, come from the result of step 2.
        let sources: BTreeMap<&str, &SeriesRow> =
            moves.iter().filter_map(|m| m.last.as_ref().map(|r| (m.key.as_str(), r))).collect();
        let leaving: BTreeSet<&str> = leaves.iter().map(|l| l.key.as_str()).collect();
        for m in members.values_mut() {
            if m.left.is_some() && !leaving.contains(m.key.as_str()) {
                continue;
            }
            if let Some(src) = sources.get(m.key.as_str()) {
                m.level = src.level;
                m.last_value = src.last_value;
                m.failure = src.failure.clone();
            }
        }
        for (key, m) in &members {
            if before.get(key).is_none_or(|b| *b != m) {
                self.members.push(Write::PutMember(m.clone()));
            }
        }
        let mut pairs: Vec<PairWork<'_>> =
            oi.pairs.iter().map(|p| PairWork { rows: p, next_seq: p.pair.next_seq }).collect();
        pairs.sort_by(|a, b| {
            a.rows
                .pair
                .step
                .cmp(&b.rows.pair.step)
                .then_with(|| a.rows.pair.channel.as_bytes().cmp(b.rows.pair.channel.as_bytes()))
        });
        if members.values().all(|m| m.left.is_some()) {
            // 25.5 rule 4: the last member left. The level stays the level at the close.
            self.close(incident, &mut pairs, &mut tr);
        } else if let Some(new) = level(&members) {
            self.level(incident, new, &mut pairs, &mut tr);
        }
        self.seqs(&pairs);
        self.transitions.extend(tr.into_writes());
    }

    /// Makes each open member leave with a reason, and closes the incident (25.14).
    fn remove_incident(&mut self, oi: &OpenIncident, reason: LeaveReason) {
        let mut tr = Trans::default();
        let mut members: Vec<&Member> = oi.members.iter().filter(|m| m.left.is_none()).collect();
        members.sort_by(|a, b| a.key.as_bytes().cmp(b.key.as_bytes()));
        for m in members {
            let mut left = m.clone();
            left.left = Some(Leave { at: self.t, reason });
            let detail = Some(reason.as_str().to_owned());
            tr.leaves.push(self.transition(oi.incident.id, TransitionKind::Leave, Some(&m.key), None, detail));
            self.members.push(Write::PutMember(left));
        }
        let mut pairs: Vec<PairWork<'_>> =
            oi.pairs.iter().map(|p| PairWork { rows: p, next_seq: p.pair.next_seq }).collect();
        pairs.sort_by(|a, b| {
            a.rows
                .pair
                .step
                .cmp(&b.rows.pair.step)
                .then_with(|| a.rows.pair.channel.as_bytes().cmp(b.rows.pair.channel.as_bytes()))
        });
        self.close(&oi.incident, &mut pairs, &mut tr);
        self.seqs(&pairs);
        self.transitions.extend(tr.into_writes());
    }
}

/// The series rows of one kind, by key in byte order.
fn rows_of(state: &AlertState, kind: IncidentKind) -> BTreeMap<String, &SeriesRow> {
    state.series.iter().filter(|r| r.kind == kind).map(|r| (r.key.clone(), r)).collect()
}

fn open_of(state: &AlertState, kind: IncidentKind) -> Option<&OpenIncident> {
    state.incidents.iter().find(|i| i.incident.kind == kind && i.incident.closed_at.is_none())
}

/// Applies the table of 25.2 to the series of the kind `firing`, in byte order of their keys (25.2 rule 6).
fn plan(
    rows: &BTreeMap<String, &SeriesRow>,
    results: &BTreeMap<String, Res>,
    t: UtcMillis,
    alert: &Alert,
) -> Vec<Moved> {
    let (fire_after, keep) = (ms(alert.fire_after.as_ref()), ms(alert.keep_firing_for.as_ref()));
    let keys: BTreeSet<&String> = rows.keys().chain(results.keys()).collect();
    let mut out = Vec::with_capacity(keys.len());
    for key in keys {
        let old = rows.get(key).copied();
        match results.get(key) {
            Some(res) => out.push(table(IncidentKind::Firing, key, old, res, t, fire_after, keep)),
            None => out.push(Moved {
                key: key.clone(),
                old: old.cloned(),
                new: old.cloned(),
                last: old.cloned(),
                moved: Move::Stay,
            }),
        }
    }
    out
}

/// The member rows that left of the open `firing` incident after the moves, while it stays open (25.2 rule 9).
fn left_after(open: Option<&OpenIncident>, moves: &[Moved]) -> usize {
    let Some(oi) = open else { return 0 };
    let mut open_keys: BTreeSet<&str> =
        oi.members.iter().filter(|m| m.left.is_none()).map(|m| m.key.as_str()).collect();
    let mut left: BTreeSet<&str> = oi.members.iter().filter(|m| m.left.is_some()).map(|m| m.key.as_str()).collect();
    for m in moves {
        match m.moved {
            Move::Join => {
                left.remove(m.key.as_str());
                open_keys.insert(m.key.as_str());
            }
            Move::Leave => {
                open_keys.remove(m.key.as_str());
                left.insert(m.key.as_str());
            }
            Move::Stay => {}
        }
    }
    if open_keys.is_empty() { 0 } else { left.len() }
}

/// The level of a `firing` incident after the run (25.7 rule 1): the highest level of its open members in the state
/// `firing`. `None` when each open member is `clearing`: the level stays.
fn firing_level(members: &BTreeMap<String, Member>, after: &BTreeMap<String, SeriesRow>) -> Option<Severity> {
    members
        .values()
        .filter(|m| m.left.is_none())
        .filter_map(|m| after.get(&m.key))
        .filter(|r| r.state == SeriesState::Firing)
        .map(|r| r.level)
        .reduce(higher)
}

/// The class of a run (24.5) after rule 7, the state bound.
enum Class<'o> {
    Decided(&'o [ConditionItem]),
    Failed { class: RunClass, code: RunCode, fault_ref: Option<String> },
}

/// The results of a decided run for the series of the condition (25.2): a breach result with the level of the item,
/// or a clear result, for each item; a clear result for each other series with a row (rule 7).
fn decided_results(
    items: &[ConditionItem],
    rows: &BTreeMap<String, &SeriesRow>,
    steps: &[Level],
) -> BTreeMap<String, Res> {
    let lowest = steps.first().map_or(Severity::Info, |l| l.severity);
    let mut out: BTreeMap<String, Res> = BTreeMap::new();
    for item in items {
        let res = if item.breach {
            Res::Breach { level: item.level.unwrap_or(lowest), value: Some(item.value), failure: None }
        } else {
            Res::Clear { value: Some(item.value) }
        };
        out.insert(item.key.clone(), res);
    }
    for key in rows.keys() {
        out.entry(key.clone()).or_insert(Res::Clear { value: None });
    }
    out
}

/// The run record after a run or a check (24.10). `decided` holds the items of a decided run.
#[allow(clippy::too_many_arguments)]
fn record(
    prev: Option<&RunRecord>,
    etag: &Etag,
    t: UtcMillis,
    duration_ms: u32,
    class: RunClass,
    failure: Option<&RunFailure>,
    effect: Effect,
    decided: Option<(&[ConditionItem], Option<&Level>)>,
    after: &[&SeriesRow],
    next_run_at: UtcMillis,
    instance: RowId,
) -> RunRecord {
    let states = |s: SeriesState| count(after.iter().filter(|r| r.state == s).count());
    let (last_decided_at, failing_since, items, worst) = match decided {
        Some((items, first)) => (Some(t), None, Some(count(items.len())), worst_series(items, first)),
        None => (
            prev.and_then(|p| p.last_decided_at),
            Some(prev.and_then(|p| p.failing_since).unwrap_or(t)),
            prev.and_then(|p| p.items),
            prev.and_then(|p| p.worst.clone()),
        ),
    };
    RunRecord {
        etag: *etag,
        last_run_at: t,
        duration_ms,
        class,
        code: failure.map(|f| f.code.clone()),
        fault_ref: failure.and_then(|f| f.fault_ref.clone()),
        reason: failure.map(|f| f.reason.clone()),
        effect,
        last_decided_at,
        failing_since,
        items,
        in_breach: states(SeriesState::Breach),
        firing: states(SeriesState::Firing),
        clearing: states(SeriesState::Clearing),
        worst,
        next_run_at,
        instance,
    }
}

fn log_row(r: &RunRecord) -> RunLogRow {
    RunLogRow {
        run_at: r.last_run_at,
        duration_ms: r.duration_ms,
        class: r.class,
        code: r.code.clone(),
        fault_ref: r.fault_ref.clone(),
        effect: r.effect,
    }
}

/// The parts of a transaction that change the series: the results of the series of the condition and of `run`.
struct Results {
    firing: BTreeMap<String, Res>,
    run: Option<Res>,
    /// `fire_after` of `run`: 0 for a failed check (25.3 rule 7).
    run_fire_after: u64,
}

/// Applies the results to the series and to the incidents (26.12 steps 2 to 9, without the values and the record).
/// Gives the series rows of the kind `firing` after the transaction.
fn apply_results(tx: &mut Tx<'_>, state: &AlertState, alert: &Alert, results: &Results) -> Vec<SeriesRow> {
    let t = tx.t;
    let steps = condition_steps(alert);
    let firing_rows = rows_of(state, IncidentKind::Firing);
    let moves = plan(&firing_rows, &results.firing, t, alert);
    let run_rows = rows_of(state, IncidentKind::Error);
    let run_old = run_rows.get(RUN_KEY).copied();
    let run_moves: Vec<Moved> = match &results.run {
        Some(res) => vec![table(
            IncidentKind::Error,
            RUN_KEY,
            run_old,
            res,
            t,
            results.run_fire_after,
            ms(alert.keep_firing_for.as_ref()),
        )],
        None => Vec::new(),
    };
    tx.series_writes(&moves);
    tx.series_writes(&run_moves);
    let after: BTreeMap<String, SeriesRow> =
        moves.iter().filter_map(|m| m.new.clone().map(|r| (r.key.clone(), r))).collect();
    let firing = |members: &BTreeMap<String, Member>| firing_level(members, &after);
    tx.incident(IncidentKind::Firing, open_of(state, IncidentKind::Firing), &moves, &alert.notify, &firing);
    // `keep_state` gives `run` no result, and nothing changes (24.7): the level of the `error` incident stays too.
    if results.run.is_some() {
        let error_level = highest_severity(steps);
        let error = |_: &BTreeMap<String, Member>| Some(error_level);
        tx.incident(IncidentKind::Error, open_of(state, IncidentKind::Error), &run_moves, &alert.notify, &error);
    }
    after.into_values().collect()
}

/// Applies one run to the stored state of its alert (24.5 rule 7, 24.7 to 24.10, 25.2 to 25.12) and gives the writes
/// of its transaction (26.12).
///
/// `outcome` is the class of the run before rule 7 of 24.5 ([`crate::alert::expr::evaluate`]). A decided run that
/// would make the alert pass the bound of 25.2 rule 9 becomes an `error` run with the code `too_many_series` at the
/// condition. `ids` gives a new row id at each call.
pub fn apply_run(
    state: &AlertState,
    run: &Run<'_>,
    outcome: &Outcome,
    keys: &Keys,
    ids: &mut dyn FnMut() -> RowId,
) -> Vec<Write> {
    let alert = run.alert;
    let steps = condition_steps(alert);
    let firing_rows = rows_of(state, IncidentKind::Firing);
    let mut class = match outcome {
        Outcome::Decided(items) => Class::Decided(items),
        Outcome::NoData(r) => {
            Class::Failed { class: RunClass::NoData, code: RunCode::NoData, fault_ref: Some(r.clone()) }
        }
        Outcome::Error(f) => Class::Failed { class: RunClass::Error, code: f.code, fault_ref: f.at.clone() },
    };
    if let Class::Decided(items) = class {
        // 24.5 rule 7 and 25.2 rule 9: the series rows and the member rows that left of the open `firing` incident.
        let moves = plan(&firing_rows, &decided_results(items, &firing_rows, steps), run.t, alert);
        let rows = moves.iter().filter(|m| m.new.is_some()).count();
        let total = u64::try_from(rows + left_after(open_of(state, IncidentKind::Firing), &moves)).unwrap_or(u64::MAX);
        if total > MAX_SERIES_ROWS_FACTOR.saturating_mul(keys.max_series) {
            class = Class::Failed {
                class: RunClass::Error,
                code: RunCode::TooManySeries,
                fault_ref: Some(alert.condition.clone()),
            };
        }
    }
    let highest = highest_severity(steps);
    let mut tx = Tx::new(run.t, keys, ids);
    let (results, effect, failure) = match &class {
        Class::Decided(items) => {
            let results = Results {
                firing: decided_results(items, &firing_rows, steps),
                run: Some(Res::Clear { value: None }),
                run_fire_after: ms(alert.fire_after.as_ref()),
            };
            (results, Effect::Decided, None)
        }
        Class::Failed { class, code, fault_ref } => {
            let option = if *class == RunClass::NoData { alert.if_no_data } else { alert.if_error };
            // 24.8 rule 3: `keep_state` on an alert with no state counts as `error`.
            let option =
                if option == FailureOption::KeepState && !state.has_state() { FailureOption::Error } else { option };
            let place = RefPlace::of(alert, fault_ref.as_deref());
            let failure = RunFailure {
                code: code.as_str().to_owned(),
                fault_ref: fault_ref.clone(),
                reason: reason_text(*code, place, fault_ref.as_deref()),
            };
            let mut firing: BTreeMap<String, Res> = BTreeMap::new();
            let (run_res, effect) = match option {
                FailureOption::Error => {
                    (Some(Res::Breach { level: highest, value: None, failure: Some(failure.clone()) }), Effect::Error)
                }
                FailureOption::Firing => {
                    for (key, row) in &firing_rows {
                        firing.insert(key.clone(), Res::Breach { level: row.level, value: None, failure: None });
                    }
                    if firing.is_empty() {
                        firing.insert(String::new(), Res::Breach { level: highest, value: None, failure: None });
                    }
                    (Some(Res::Clear { value: None }), Effect::Firing)
                }
                FailureOption::Ok => {
                    for key in firing_rows.keys() {
                        firing.insert(key.clone(), Res::Clear { value: None });
                    }
                    (Some(Res::Clear { value: None }), Effect::Ok)
                }
                FailureOption::KeepState => (None, Effect::KeepState),
            };
            let results = Results { firing, run: run_res, run_fire_after: ms(alert.fire_after.as_ref()) };
            (results, effect, Some(failure))
        }
    };
    let after = apply_results(&mut tx, state, alert, &results);
    let after_refs: Vec<&SeriesRow> = after.iter().collect();
    let (run_class, decided) = match &class {
        Class::Decided(items) => {
            let mut values: Vec<&ConditionItem> = items.iter().collect();
            values.sort_by(|a, b| a.key.as_bytes().cmp(b.key.as_bytes()));
            for item in values {
                tx.values.push(Write::InsertValue(StoredValue {
                    at: run.t,
                    key: item.key.clone(),
                    value: item.value,
                    level: item.level,
                }));
            }
            (RunClass::Decided, Some((*items, steps.first())))
        }
        Class::Failed { class, .. } => (*class, None),
    };
    let rec = record(
        state.run.as_ref(),
        run.etag,
        run.t,
        run.duration_ms,
        run_class,
        failure.as_ref(),
        effect,
        decided,
        &after_refs,
        run.next_run_at,
        run.instance,
    );
    let log = log_row(&rec);
    tx.record.push(Write::PutRunRecord(rec));
    tx.record.push(Write::InsertRunLog(log));
    tx.finish()
}

/// The second transaction of 26.12 rule 5, after a write that failed with an error of the class `23`: the run record
/// and the run log row with the class `error`, the code `internal_error`, no ref and the effect `error`. The
/// incident member `run` gets a breach result, whatever `if_error` says, and no series changes.
pub fn apply_failed_write(
    state: &AlertState,
    run: &Run<'_>,
    keys: &Keys,
    ids: &mut dyn FnMut() -> RowId,
) -> Vec<Write> {
    let alert = run.alert;
    let failure = RunFailure {
        code: RunCode::InternalError.as_str().to_owned(),
        fault_ref: None,
        reason: reason_text(RunCode::InternalError, RefPlace::None, None),
    };
    let results = Results {
        firing: BTreeMap::new(),
        run: Some(Res::Breach {
            level: highest_severity(condition_steps(alert)),
            value: None,
            failure: Some(failure.clone()),
        }),
        run_fire_after: ms(alert.fire_after.as_ref()),
    };
    let mut tx = Tx::new(run.t, keys, ids);
    let after = apply_results(&mut tx, state, alert, &results);
    let after_refs: Vec<&SeriesRow> = after.iter().collect();
    let rec = record(
        state.run.as_ref(),
        run.etag,
        run.t,
        run.duration_ms,
        RunClass::Error,
        Some(&failure),
        Effect::Error,
        None,
        &after_refs,
        run.next_run_at,
        run.instance,
    );
    tx.record.push(Write::PutRunRecord(rec.clone()));
    tx.record.push(Write::InsertRunLog(log_row(&rec)));
    tx.finish()
}

/// A check of 25.14 rule 2 that fails, at the time `t` of its transaction (26.11 rules 11 and 12). The incident
/// member `run` moves to the state `firing` at once, whatever `fire_after` says (25.3 rule 7), and the `error`
/// incident opens when none is open. The run record gets the class `not_run`.
///
/// A run record of the class `not_run` with the same etag and the same code gives no write (26.11 rule 12).
pub fn apply_check_fault(
    state: &AlertState,
    check: &Check<'_>,
    keys: &Keys,
    ids: &mut dyn FnMut() -> RowId,
) -> Vec<Write> {
    let Check { alert, etag, t, fault, instance } = *check;
    if let Some(prev) = &state.run
        && prev.class == RunClass::NotRun
        && prev.etag == *etag
        && prev.code.as_deref() == Some(fault.code())
    {
        return Vec::new();
    }
    let failure = RunFailure {
        code: fault.code().to_owned(),
        fault_ref: fault.fault_ref().map(str::to_owned),
        reason: fault.reason(),
    };
    let results = Results {
        firing: BTreeMap::new(),
        run: Some(Res::Breach {
            level: highest_severity(condition_steps(alert)),
            value: None,
            failure: Some(failure.clone()),
        }),
        run_fire_after: 0,
    };
    let mut tx = Tx::new(t, keys, ids);
    let after = apply_results(&mut tx, state, alert, &results);
    let after_refs: Vec<&SeriesRow> = after.iter().collect();
    let rec = record(
        state.run.as_ref(),
        etag,
        t,
        0,
        RunClass::NotRun,
        Some(&failure),
        Effect::NotRun,
        None,
        &after_refs,
        t,
        instance,
    );
    tx.record.push(Write::PutRunRecord(rec.clone()));
    tx.record.push(Write::InsertRunLog(log_row(&rec)));
    tx.finish()
}

/// A version `disable` or `delete` at the time `t` of the transaction of the poll (25.14): the series rows go, each
/// member of each open incident leaves with the reason, so each open incident closes, and the run record goes.
/// `reason` is [`LeaveReason::Disabled`] or [`LeaveReason::Deleted`].
pub fn apply_removal(
    state: &AlertState,
    t: UtcMillis,
    reason: LeaveReason,
    keys: &Keys,
    ids: &mut dyn FnMut() -> RowId,
) -> Vec<Write> {
    let mut tx = Tx::new(t, keys, ids);
    let mut rows: Vec<&SeriesRow> = state.series.iter().collect();
    rows.sort_by(|a, b| {
        (a.kind == IncidentKind::Error)
            .cmp(&(b.kind == IncidentKind::Error))
            .then_with(|| a.key.as_bytes().cmp(b.key.as_bytes()))
    });
    for r in rows {
        tx.series.push(Write::RemoveSeries { kind: r.kind, key: r.key.clone() });
    }
    for kind in [IncidentKind::Firing, IncidentKind::Error] {
        if let Some(oi) = open_of(state, kind) {
            tx.remove_incident(oi, reason);
        }
    }
    if state.run.is_some() {
        tx.record.push(Write::RemoveRunRecord);
    }
    tx.finish()
}
