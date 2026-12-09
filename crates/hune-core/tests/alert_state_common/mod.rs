// SPDX-License-Identifier: MIT OR Apache-2.0
//! The fake store, the fake clock and the fake dispatcher of the state tests (32.3 item 3, 32.5 AL-R05 and AL-R06).
//!
//! [`Store`] holds the rows of one alert as the tables of 26.3. It applies the writes of the machine in their order
//! and checks the constraints of 26.3 that the writes touch: the keys, the foreign keys, the `CHECK` rules and the
//! unique `open_key`. A write that breaks one stops the test. [`Store::invariants`] checks the invariants of AL-R06
//! after each event.
//!
//! [`Harness`] runs the events of one alert: the runs, the versions of 25.14, the checks, the silences and the
//! dispatcher. The dispatcher renders each row at its due time and sends it with success, unless the test names
//! the row as a failure.

#![allow(dead_code)]

use hune_core::alert::document::Severity;
use hune_core::alert::expr::{Outcome, RunCode, RunFault};
use hune_core::alert::message::ChannelType;
use hune_core::alert::state::render::Render;
use hune_core::alert::state::{
    AlertState, Check, CheckFault, IncidentKind, Keys, LeaveReason, Member, Message, OpenIncident, OutboxRow, Pair,
    PairRows, RUN_KEY, RenderInput, RowId, RowKind, RowStatus, Run, RunClass, RunLogRow, RunRecord, SendResult,
    SeriesRow, SeriesState, Silence, StoredValue, Transition, TransitionKind, Write, apply_check_fault, apply_removal,
    apply_run, finish_attempt, render, repeat_rows, retry_attempt,
};
use hune_core::alert::state::{Incident, MAX_SERIES_ROWS_FACTOR, NOTIFY_MAX_ATTEMPTS};
use hune_core::alert::{Alert, AlertConfig, ChannelFacts, ChannelRole, SourceChecks, check_class_c};
use hune_core::etag::Etag;
use hune_core::sql::Dialect;
use hune_core::time::UtcMillis;
use std::collections::{BTreeMap, BTreeSet};

/// The rows of one alert, as the tables of 26.3.
#[derive(Debug, Clone, Default)]
pub struct Store {
    pub run: Option<RunRecord>,
    pub series: Vec<SeriesRow>,
    pub incidents: Vec<Incident>,
    pub members: Vec<Member>,
    pub pairs: Vec<Pair>,
    pub rows: Vec<OutboxRow>,
    pub transitions: Vec<Transition>,
    pub values: Vec<StoredValue>,
    pub run_log: Vec<RunLogRow>,
    /// The incidents that closed: a closed incident never opens again (25.4 rule 3).
    pub closed: BTreeSet<RowId>,
}

fn code_ok(c: &str) -> bool {
    let b = c.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && b[0].is_ascii_lowercase()
        && b.iter().all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || *x == b'_')
}

fn ref_ok(r: &str) -> bool {
    let b = r.as_bytes();
    !b.is_empty()
        && b.len() <= 16
        && b[0].is_ascii_alphabetic()
        && b.iter().all(|x| x.is_ascii_alphanumeric() || *x == b'_')
}

fn reason_ok(r: &str) -> bool {
    !r.is_empty() && r.len() <= 256 && r.bytes().all(|b| (b' '..=b'~').contains(&b))
}

fn key_ok(k: &str) -> bool {
    k.len() <= 512 && (k.is_empty() || k == RUN_KEY || k.contains('='))
}

impl Store {
    fn series_check(r: &SeriesRow) {
        assert!(key_ok(&r.key), "series key {:?}", r.key);
        assert_eq!(r.kind == IncidentKind::Error, r.key == RUN_KEY, "series kind and key: {r:?}");
        assert_eq!(r.state == SeriesState::Clearing, r.clear_since.is_some(), "clear_since: {r:?}");
        if let Some(c) = r.clear_since {
            assert!(c >= r.breach_since, "clear_since before breach_since: {r:?}");
        }
        assert!(r.kind == IncidentKind::Firing || r.last_value.is_none(), "value of run: {r:?}");
        assert!(r.last_value.is_none_or(f64::is_finite), "value not finite: {r:?}");
        assert_eq!(r.kind == IncidentKind::Error, r.failure.is_some(), "last_code: {r:?}");
        if let Some(f) = &r.failure {
            assert!(code_ok(&f.code) && reason_ok(&f.reason) && f.fault_ref.as_deref().is_none_or(ref_ok), "{f:?}");
        }
    }

    fn incident(&self, id: RowId) -> &Incident {
        self.incidents.iter().find(|i| i.id == id).unwrap_or_else(|| panic!("no incident {id:?}"))
    }

    fn incident_mut(&mut self, id: RowId) -> &mut Incident {
        self.incidents.iter_mut().find(|i| i.id == id).unwrap_or_else(|| panic!("no incident {id:?}"))
    }

    fn pair_mut(&mut self, incident: RowId, channel: &str, dest: &str) -> &mut Pair {
        self.pairs
            .iter_mut()
            .find(|p| p.incident == incident && p.channel == channel && p.dest == dest)
            .unwrap_or_else(|| panic!("no pair {incident:?} {channel}"))
    }

    pub fn row(&self, id: RowId) -> &OutboxRow {
        self.rows.iter().find(|r| r.id == id).unwrap_or_else(|| panic!("no row {id:?}"))
    }

    fn row_mut(&mut self, id: RowId) -> &mut OutboxRow {
        self.rows.iter_mut().find(|r| r.id == id).unwrap_or_else(|| panic!("no row {id:?}"))
    }

    /// Applies the writes of one transaction in their order, with the constraints of 26.3.
    pub fn apply(&mut self, writes: &[Write]) {
        for w in writes {
            self.apply_one(w);
        }
    }

    fn apply_one(&mut self, w: &Write) {
        match w {
            Write::PutSeries(r) => {
                Self::series_check(r);
                match self.series.iter_mut().find(|s| s.kind == r.kind && s.key == r.key) {
                    Some(s) => *s = r.clone(),
                    None => self.series.push(r.clone()),
                }
            }
            Write::RemoveSeries { kind, key } => {
                let n = self.series.len();
                self.series.retain(|s| !(s.kind == *kind && s.key == *key));
                assert_eq!(self.series.len() + 1, n, "remove of no series row {kind:?} {key:?}");
            }
            Write::InsertIncident(i) => {
                assert!(self.incidents.iter().all(|x| x.id != i.id), "incident id twice");
                assert!(i.closed_at.is_none());
                assert!(
                    self.incidents.iter().all(|x| !(x.kind == i.kind && x.closed_at.is_none())),
                    "open_key: a second open incident of the kind {:?}",
                    i.kind
                );
                self.incidents.push(i.clone());
            }
            Write::SetIncidentLevel { incident, level } => {
                let i = self.incident_mut(*incident);
                assert!(i.closed_at.is_none(), "level of a closed incident");
                i.level = *level;
            }
            Write::CloseIncident { incident, closed_at } => {
                let i = self.incident_mut(*incident);
                assert!(i.closed_at.is_none(), "close of a closed incident");
                assert!(*closed_at >= i.opened_at);
                i.closed_at = Some(*closed_at);
                self.closed.insert(*incident);
            }
            Write::PutMember(m) => {
                self.incident(m.incident);
                assert!(key_ok(&m.key));
                assert_eq!(m.key == RUN_KEY, m.failure.is_some(), "member last_code: {m:?}");
                assert!(m.key != RUN_KEY || m.last_value.is_none());
                if let Some(l) = m.left {
                    assert!(l.at >= m.joined_at, "left_at before joined_at: {m:?}");
                }
                match self.members.iter_mut().find(|x| x.incident == m.incident && x.key == m.key) {
                    Some(x) => {
                        assert_eq!(x.joined_at, m.joined_at, "joined_at changes: {m:?}");
                        *x = m.clone();
                    }
                    None => self.members.push(m.clone()),
                }
            }
            Write::InsertPair(p) => {
                self.incident(p.incident);
                assert!(
                    self.pairs
                        .iter()
                        .all(|x| !(x.incident == p.incident && x.channel == p.channel && x.dest == p.dest)),
                    "pair twice"
                );
                assert!((1..=4).contains(&p.step) && p.next_seq >= 1);
                self.pairs.push(p.clone());
            }
            Write::SetNextSeq { incident, channel, dest, next_seq } => {
                let p = self.pair_mut(*incident, channel, dest);
                assert!(*next_seq > p.next_seq, "next_seq does not grow");
                p.next_seq = *next_seq;
            }
            Write::SetRepeatFrom { incident, channel, dest, repeat_from } => {
                self.pair_mut(*incident, channel, dest).repeat_from = Some(*repeat_from);
            }
            Write::InsertRow(r) => {
                let pair = self
                    .pairs
                    .iter()
                    .find(|p| p.incident == r.incident && p.channel == r.channel && p.dest == r.dest)
                    .unwrap_or_else(|| panic!("row with no pair: {r:?}"));
                assert_eq!(pair.step, r.step);
                assert_eq!(r.kind == RowKind::Opened, r.seq == 0, "opened and seq 0: {r:?}");
                assert!(r.kind == RowKind::Opened || r.seq >= pair.next_seq, "seq below next_seq: {r:?}");
                assert!(
                    self.rows.iter().all(|x| !(x.incident == r.incident
                        && x.channel == r.channel
                        && x.dest == r.dest
                        && x.seq == r.seq)),
                    "row seq twice: {r:?}"
                );
                assert!(r.status == RowStatus::Pending && r.attempts == 0 && r.word.is_none());
                self.rows.push(r.clone());
            }
            Write::EndRow { row, status, detail, finished_at, final_failure } => {
                let r = self.row_mut(*row);
                assert_eq!(r.status, RowStatus::Pending, "end of an ended row");
                assert!(*status != RowStatus::Pending);
                assert_eq!(*status != RowStatus::Sent, detail.is_some(), "detail of {status:?}");
                assert!(detail.as_deref().is_none_or(code_ok));
                assert!(!*final_failure || *status == RowStatus::Failed);
                assert!(*status != RowStatus::Sent || r.attempts >= 1, "sent with no attempt");
                r.status = *status;
                r.detail.clone_from(detail);
                r.finished_at = Some(*finished_at);
                r.final_failure = *final_failure;
            }
            Write::StartAttempt { row, word, level, at, body } => {
                assert!(body.is_none(), "the machine gives no text: the dispatcher puts it in");
                let r = self.row_mut(*row);
                assert_eq!(r.status, RowStatus::Pending);
                assert!(r.attempts < NOTIFY_MAX_ATTEMPTS, "attempt above the bound");
                if r.attempts == 0 {
                    r.first_attempt_at = Some(*at);
                    r.word = Some(*word);
                    r.level = *level;
                } else {
                    assert_eq!(r.word, Some(*word), "a retry changes the word");
                }
                r.attempts += 1;
                r.last_attempt_at = Some(*at);
            }
            Write::SetSendFacts { row, last_status, remote_code, targets } => {
                let r = self.row_mut(*row);
                assert!(r.attempts >= 1, "send facts of a row with no attempt");
                assert!(last_status.is_none_or(|s| (100..=599).contains(&s)));
                assert!(remote_code.as_deref().is_none_or(|c| !c.is_empty() && c.len() <= 64));
                assert!(targets.is_none() || r.status == RowStatus::Sent, "targets of a row that is not sent");
            }
            Write::SetDue { row, due_at } => {
                let r = self.row_mut(*row);
                assert_eq!(r.status, RowStatus::Pending);
                r.due_at = *due_at;
            }
            Write::InsertTransition(t) => {
                self.incident(t.incident);
                use TransitionKind as K;
                assert_eq!(matches!(t.kind, K::Join | K::Leave), t.key.is_some(), "{t:?}");
                let message = matches!(
                    t.kind,
                    K::MessageCreated | K::MessageSent | K::MessageFailed | K::MessageCancelled | K::MessageSuppressed
                );
                assert_eq!(message, t.channel.is_some(), "{t:?}");
                assert_eq!(t.channel.is_some(), t.message.is_some(), "{t:?}");
                let detail = matches!(
                    t.kind,
                    K::Leave
                        | K::LevelRise
                        | K::LevelFall
                        | K::MessageCreated
                        | K::MessageFailed
                        | K::MessageCancelled
                        | K::MessageSuppressed
                );
                assert_eq!(detail, t.detail.is_some(), "{t:?}");
                assert!(t.detail.as_deref().is_none_or(code_ok));
                self.transitions.push(t.clone());
            }
            Write::InsertValue(v) => {
                assert!(v.value.is_finite());
                assert!(v.key.is_empty() || v.key.contains('='));
                assert!(self.values.iter().all(|x| !(x.at == v.at && x.key == v.key)), "value twice");
                self.values.push(v.clone());
            }
            Write::PutRunRecord(r) => {
                Self::record_check(r.class, r.effect, r.code.as_deref(), r.fault_ref.as_deref());
                assert_eq!(r.class == RunClass::Decided, r.reason.is_none());
                assert!(r.reason.as_deref().is_none_or(reason_ok));
                assert!(r.class != RunClass::Decided || r.failing_since.is_none());
                assert!(!matches!(r.class, RunClass::NoData | RunClass::Error) || r.failing_since.is_some());
                assert_eq!(r.last_decided_at.is_none(), r.items.is_none());
                if let Some(w) = &r.worst {
                    assert!(r.last_decided_at.is_some() && w.value.is_finite());
                    assert!(w.key.is_empty() || w.key.contains('='));
                }
                self.run = Some(r.clone());
            }
            Write::RemoveRunRecord => {
                assert!(self.run.take().is_some(), "remove of no run record");
            }
            Write::InsertRunLog(l) => {
                Self::record_check(l.class, l.effect, l.code.as_deref(), l.fault_ref.as_deref());
                assert!(self.run_log.iter().all(|x| x.run_at != l.run_at), "run log row twice at {:?}", l.run_at);
                self.run_log.push(l.clone());
            }
        }
    }

    fn record_check(class: RunClass, effect: hune_core::alert::state::Effect, code: Option<&str>, r: Option<&str>) {
        use hune_core::alert::state::Effect;
        assert_eq!(class == RunClass::Decided, code.is_none());
        assert_eq!(class == RunClass::Decided, effect == Effect::Decided);
        assert_eq!(class == RunClass::NotRun, effect == Effect::NotRun);
        assert!(class != RunClass::NoData || code == Some("no_data"));
        assert!(r.is_none() || code.is_some());
        assert!(code.is_none_or(code_ok) && r.is_none_or(ref_ok));
    }

    /// The stored state that a transaction reads first (26.12 step 1).
    pub fn snapshot(&self) -> AlertState {
        let incidents = self
            .incidents
            .iter()
            .filter(|i| i.closed_at.is_none())
            .map(|i| OpenIncident {
                incident: i.clone(),
                members: self.members.iter().filter(|m| m.incident == i.id).cloned().collect(),
                pairs: self.pairs_of(i.id),
            })
            .collect();
        AlertState { run: self.run.clone(), series: self.series.clone(), incidents }
    }

    pub fn pairs_of(&self, incident: RowId) -> Vec<PairRows> {
        self.pairs
            .iter()
            .filter(|p| p.incident == incident)
            .map(|p| PairRows {
                pair: p.clone(),
                rows: self
                    .rows
                    .iter()
                    .filter(|r| r.incident == incident && r.channel == p.channel && r.dest == p.dest)
                    .cloned()
                    .collect(),
            })
            .collect()
    }

    /// The rows of each pair.
    pub fn rows_by_pair(&self) -> BTreeMap<(RowId, &str, &str), Vec<&OutboxRow>> {
        let mut groups: BTreeMap<(RowId, &str, &str), Vec<&OutboxRow>> = BTreeMap::new();
        for r in &self.rows {
            groups.entry((r.incident, r.channel.as_str(), r.dest.as_str())).or_default().push(r);
        }
        groups
    }

    /// The series rows and the member rows that left of the open `firing` incident (25.2 rule 9).
    pub fn bound_count(&self) -> usize {
        let rows = self.series.iter().filter(|r| r.kind == IncidentKind::Firing).count();
        let left = self
            .incidents
            .iter()
            .filter(|i| i.kind == IncidentKind::Firing && i.closed_at.is_none())
            .map(|i| self.members.iter().filter(|m| m.incident == i.id && m.left.is_some()).count())
            .sum::<usize>();
        rows + left
    }

    /// The invariants of the state (AL-R06), and the agreement of the series, the members and the incidents.
    pub fn invariants(&self, max_series: u64) {
        for kind in [IncidentKind::Firing, IncidentKind::Error] {
            let open: Vec<&Incident> =
                self.incidents.iter().filter(|i| i.kind == kind && i.closed_at.is_none()).collect();
            assert!(open.len() <= 1, "two open incidents of the kind {kind:?}");
            let open_members: BTreeSet<&str> = open
                .first()
                .map(|i| {
                    self.members
                        .iter()
                        .filter(|m| m.incident == i.id && m.left.is_none())
                        .map(|m| m.key.as_str())
                        .collect()
                })
                .unwrap_or_default();
            let members_by_series: BTreeSet<&str> = self
                .series
                .iter()
                .filter(|r| r.kind == kind && r.state != SeriesState::Breach)
                .map(|r| r.key.as_str())
                .collect();
            assert_eq!(open_members, members_by_series, "the open members are the series in firing or clearing");
            if let Some(i) = open.first() {
                assert!(!open_members.is_empty(), "an open incident with no open member");
                let firing: Vec<Severity> = self
                    .series
                    .iter()
                    .filter(|r| r.kind == kind && r.state == SeriesState::Firing)
                    .map(|r| r.level)
                    .collect();
                if kind == IncidentKind::Firing && !firing.is_empty() {
                    let top = firing.iter().map(|s| s.rank()).max().unwrap();
                    assert_eq!(i.level.rank(), top, "the level of an incident is its highest firing member");
                }
            }
        }
        let closed: BTreeSet<RowId> = self.incidents.iter().filter(|i| i.closed_at.is_some()).map(|i| i.id).collect();
        assert!(closed.iter().all(|id| self.closed.contains(id)));
        assert!(
            self.members.iter().filter(|m| closed.contains(&m.incident)).all(|m| m.left.is_some()),
            "a closed incident with an open member"
        );
        for r in self.rows.iter().filter(|r| closed.contains(&r.incident)) {
            assert!(
                !(r.waits_for_first_attempt() && r.kind != RowKind::Recovered),
                "a closed incident keeps a row that waits: {r:?}"
            );
        }
        let groups = self.rows_by_pair();
        for p in &self.pairs {
            let rows: Vec<&OutboxRow> =
                groups.get(&(p.incident, p.channel.as_str(), p.dest.as_str())).cloned().unwrap_or_default();
            assert_eq!(rows.iter().filter(|r| r.kind == RowKind::Opened).count(), 1, "one opened row for each pair");
            assert!(rows.iter().all(|r| r.seq < p.next_seq || r.seq == 0), "seq at or above next_seq");
            for kind in [RowKind::Raised, RowKind::Repeat] {
                let waiting = rows.iter().filter(|r| r.kind == kind && r.waits_for_first_attempt()).count();
                assert!(waiting <= 1, "two {kind:?} rows that wait in one pair");
            }
            assert!(rows.iter().filter(|r| r.kind == RowKind::Recovered).count() <= 1, "two recovered rows");
            // The rows of a pair grow in seq with their creation.
            let mut by_creation: Vec<&&OutboxRow> = rows.iter().collect();
            by_creation.sort_by_key(|r| (r.created_at, r.seq));
            assert!(by_creation.windows(2).all(|w| w[0].seq < w[1].seq), "seq does not grow");
            for r in &rows {
                if r.kind == RowKind::Recovered {
                    // A recovered row goes out only to a pair with a sent row, and no silence suppresses it (D172).
                    assert!(r.detail.as_deref() != Some("silenced"), "a silence suppressed a recovered row");
                    if r.status == RowStatus::Sent {
                        assert!(rows.iter().any(|x| x.seq < r.seq && x.status == RowStatus::Sent));
                    }
                }
            }
        }
        let bound = usize::try_from(MAX_SERIES_ROWS_FACTOR * max_series).unwrap();
        assert!(self.bound_count() <= bound, "the bound of the series rows");
    }
}

/// The fake configuration of a check (22.5): the source `logs` of the kind `clickhouse` and each channel except the
/// missing ones.
pub struct FakeConfig<'a> {
    pub missing: &'a BTreeSet<String>,
    /// The blocks that are bots: `None` is a bot with no lock, `Some` is a block with a lock.
    pub blocks: &'a BTreeMap<String, Option<String>>,
}

impl AlertConfig for FakeConfig<'_> {
    fn source(&self, id: &str) -> Option<SourceChecks<'_>> {
        (id == "logs").then_some(SourceChecks::Sql(Dialect::ClickHouse))
    }
    fn channel(&self, name: &str) -> Option<ChannelFacts> {
        if self.missing.contains(name) {
            return None;
        }
        Some(match self.blocks.get(name) {
            None => ChannelFacts { kind: ChannelType::Webhook, role: ChannelRole::Fixed },
            Some(None) => ChannelFacts { kind: ChannelType::Telegram, role: ChannelRole::Bot },
            Some(Some(_)) => ChannelFacts { kind: ChannelType::Telegram, role: ChannelRole::Locked },
        })
    }
    fn min_interval_ms(&self) -> u64 {
        1000
    }
}

/// A row that the fake dispatcher touched in one event, with the message of its render.
#[derive(Debug, Clone)]
pub struct Touched {
    pub row: OutboxRow,
    pub message: Option<Message>,
}

/// A send failure that the test asks for: each attempt of the matching row fails with this class.
#[derive(Debug, Clone)]
pub struct SendFail {
    pub incident: String,
    pub channel: String,
    pub kind: RowKind,
    pub class: String,
    pub retry: bool,
}

/// A source of row ids: a counter.
pub fn ids(n: &mut u128) -> impl FnMut() -> RowId + '_ {
    move || {
        *n += 1;
        RowId(n.to_be_bytes())
    }
}

/// The events of one alert on the fake store.
pub struct Harness {
    pub uid: String,
    pub folder: String,
    pub alert: Alert,
    pub etag: Etag,
    pub enabled: bool,
    pub keys: Keys,
    pub store: Store,
    pub silences: Vec<Silence>,
    pub missing: BTreeSet<String>,
    /// The blocks that are bots (28.1): the name, and the lock of the operator, or `None` for a bot with no lock. A
    /// name that is not here is a fixed channel.
    pub blocks: BTreeMap<String, Option<String>>,
    pub fails: Vec<SendFail>,
    pub messages: BTreeMap<RowId, Message>,
    /// The destination of the request of each row that went out: the lock wins over `dest` (28.7 rule 10).
    pub sent_to: BTreeMap<RowId, String>,
    next_id: u128,
}

impl Harness {
    pub fn new(alert: Alert, etag: Etag, keys: Keys) -> Harness {
        Harness {
            uid: alert.uid.as_str().to_owned(),
            folder: "apps".to_owned(),
            alert,
            etag,
            enabled: true,
            keys,
            store: Store::default(),
            silences: Vec::new(),
            missing: BTreeSet::new(),
            blocks: BTreeMap::new(),
            fails: Vec::new(),
            messages: BTreeMap::new(),
            sent_to: BTreeMap::new(),
            next_id: 0,
        }
    }

    pub fn id(&mut self) -> RowId {
        self.next_id += 1;
        RowId(self.next_id.to_be_bytes())
    }

    /// The name of an incident in a vector: `F1`, `F2` for the kind `firing`, `E1` for the kind `error`, in the order
    /// of the opens.
    pub fn incident_name(&self, id: RowId) -> String {
        let i = self.store.incident(id);
        let n = self.store.incidents.iter().filter(|x| x.kind == i.kind).position(|x| x.id == id).unwrap() + 1;
        format!("{}{n}", if i.kind == IncidentKind::Firing { "F" } else { "E" })
    }

    /// The writes of one run, with no apply.
    pub fn run_writes(&mut self, t: UtcMillis, outcome: &Outcome) -> Vec<Write> {
        let snapshot = self.store.snapshot();
        let instance = RowId([7; 16]);
        let every = i64::try_from(self.alert.every.ms()).unwrap();
        let alert = self.alert.clone();
        let etag = self.etag;
        let keys = self.keys;
        let run = Run {
            alert: &alert,
            etag: &etag,
            t,
            duration_ms: 0,
            next_run_at: UtcMillis::from_millis(t.as_millis() + every),
            instance,
        };
        let mut ids = ids(&mut self.next_id);
        apply_run(&snapshot, &run, outcome, &keys, &mut ids)
    }

    pub fn run(&mut self, t: UtcMillis, outcome: &Outcome) {
        let writes = self.run_writes(t, outcome);
        self.store.apply(&writes);
    }

    /// A check of 25.14 rule 2 with the fake configuration. Gives `true` when the check passed.
    pub fn check(&mut self, t: UtcMillis) -> bool {
        let (errors, _) = check_class_c(&self.alert, &FakeConfig { missing: &self.missing, blocks: &self.blocks });
        let Some(first) = errors.first() else { return true };
        let fault = CheckFault::of(&self.alert, &self.folder, first).expect("a fault of a class C check");
        let snapshot = self.store.snapshot();
        let alert = self.alert.clone();
        let etag = self.etag;
        let keys = self.keys;
        let check = Check { alert: &alert, etag: &etag, t, fault: &fault, instance: RowId([7; 16]) };
        let mut ids = ids(&mut self.next_id);
        let writes = apply_check_fault(&snapshot, &check, &keys, &mut ids);
        self.store.apply(&writes);
        false
    }

    /// A version `disable` or `delete` (25.14).
    pub fn remove(&mut self, t: UtcMillis, reason: LeaveReason) {
        let snapshot = self.store.snapshot();
        let keys = self.keys;
        let mut ids = ids(&mut self.next_id);
        let writes = apply_removal(&snapshot, t, reason, &keys, &mut ids);
        self.store.apply(&writes);
    }

    fn failure_of(&self, row: &OutboxRow) -> Option<SendResult> {
        let name = self.incident_name(row.incident);
        self.fails
            .iter()
            .find(|f| f.incident == name && f.channel == row.channel && f.kind == row.kind)
            .map(|f| SendResult::Failed { class: f.class.clone(), retry: f.retry })
    }

    /// The destination of the request of a row (28.6 rule 10, 28.7 rule 10): the lock of the block wins over `dest`.
    /// `Some(None)` for a fixed channel, which has no destination. `None` for a bot with no lock when `dest` is not
    /// the id of a chat: the row ends `failed` with `unknown_channel` (26.13 check 5).
    pub fn destination(&self, row: &OutboxRow) -> Option<Option<String>> {
        match self.blocks.get(&row.channel) {
            None => Some(None),
            Some(Some(lock)) => Some(Some(lock.clone())),
            Some(None) => {
                let digits = row.dest.strip_prefix('-').unwrap_or(&row.dest);
                let id = (1..=20).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit());
                id.then(|| Some(row.dest.clone()))
            }
        }
    }

    /// One row that is due at `now`: the render and attempt 1, or a retry, then the send.
    fn send(&mut self, id: RowId, now: UtcMillis) {
        let row = self.store.row(id).clone();
        if row.attempts == 0 {
            let incident = self.store.incident(row.incident).clone();
            let members: Vec<Member> =
                self.store.members.iter().filter(|m| m.incident == incident.id).cloned().collect();
            let pairs = self.store.pairs_of(incident.id);
            let series = self.store.series.clone();
            let silences = self.silences.clone();
            let uid = self.uid.clone();
            let folder = self.folder.clone();
            let destination = self.destination(&row);
            let channel_known = !self.missing.contains(&row.channel) && destination.is_some();
            let input = RenderInput {
                uid: &uid,
                folder: &folder,
                incident: &incident,
                members: &members,
                series: &series,
                pairs: &pairs,
                silences: &silences,
                channel_known,
            };
            let mut ids = ids(&mut self.next_id);
            let (result, writes) = render(&row, &input, now, &mut ids);
            self.store.apply(&writes);
            match result {
                Render::Ended { .. } => return,
                Render::Send(message) => {
                    self.messages.insert(id, message);
                    if let Some(Some(to)) = destination {
                        self.sent_to.insert(id, to);
                    }
                }
            }
        } else {
            let writes = retry_attempt(&row, now);
            self.store.apply(&writes);
        }
        let row = self.store.row(id).clone();
        let result = self.failure_of(&row).unwrap_or(SendResult::Sent);
        let mut ids = ids(&mut self.next_id);
        let writes = finish_attempt(&row, &result, now, &mut ids);
        self.store.apply(&writes);
    }

    /// The next action of the dispatcher at or before `limit`: a row that is due (26.13 rules 1 and 2), or the
    /// repeat timer of an open incident (25.12).
    fn next_action(&self, limit: UtcMillis) -> Option<(UtcMillis, Option<RowId>, Option<RowId>)> {
        let groups = self.store.rows_by_pair();
        let mut best: Option<(UtcMillis, Option<RowId>, Option<RowId>)> = None;
        let mut consider = |t: UtcMillis, row: Option<RowId>, incident: Option<RowId>| {
            if t <= limit && best.is_none_or(|b| t < b.0) {
                best = Some((t, row, incident));
            }
        };
        let interval = i64::try_from(self.keys.repeat_interval_ms).unwrap();
        for p in &self.store.pairs {
            let open = self.store.incidents.iter().any(|i| i.id == p.incident && i.closed_at.is_none());
            let rows = groups.get(&(p.incident, p.channel.as_str(), p.dest.as_str())).map_or(&[][..], Vec::as_slice);
            let reached = rows.iter().any(|r| {
                r.kind == RowKind::Opened
                    && (matches!(r.status, RowStatus::Sent | RowStatus::Failed)
                        || (r.status == RowStatus::Pending && r.attempts >= 1))
            });
            let pending = rows.iter().any(|r| r.status == RowStatus::Pending);
            if let Some(from) = p.repeat_from
                && open
                && reached
                && !pending
            {
                consider(UtcMillis::from_millis(from.as_millis() + interval), None, Some(p.incident));
            }
        }
        // The first pending row of each pair goes (rule h of 25.9: no row of the pair with a lower seq is pending).
        // It goes at its due time, or later when a row of its pair with a lower seq ended after that time.
        let mut due: Vec<(UtcMillis, &OutboxRow)> = Vec::new();
        for rows in groups.values() {
            let Some(first) = rows.iter().filter(|r| r.status == RowStatus::Pending).min_by_key(|r| r.seq) else {
                continue;
            };
            let free = rows.iter().filter(|x| x.seq < first.seq).filter_map(|x| x.finished_at).max();
            due.push((free.map_or(first.due_at, |f| f.max(first.due_at)), first));
        }
        due.sort_by_key(|(t, r)| (*t, std::cmp::Reverse(r.level.rank()), r.id));
        if let Some((t, r)) = due.first() {
            consider(*t, Some(r.id), None);
        }
        best
    }

    /// Runs the dispatcher on each action at or before `limit`, in time order.
    pub fn dispatch(&mut self, limit: UtcMillis) {
        for _ in 0..20_000 {
            let Some((t, row, incident)) = self.next_action(limit) else { return };
            if let Some(id) = row {
                self.send(id, t);
            } else if let Some(incident) = incident {
                let inc = self.store.incident(incident).clone();
                let pairs = self.store.pairs_of(incident);
                let keys = self.keys;
                let mut ids = ids(&mut self.next_id);
                let writes = repeat_rows(&inc, &pairs, t, &keys, &mut ids);
                assert!(!writes.is_empty(), "the repeat timer made no row");
                self.store.apply(&writes);
            }
        }
        panic!("the dispatcher does not end");
    }

    /// The rows that changed from `before`: new rows, and rows with another status, attempts or due time.
    pub fn touched(&self, before: &[OutboxRow]) -> Vec<Touched> {
        self.store
            .rows
            .iter()
            .filter(|r| before.iter().find(|b| b.id == r.id).is_none_or(|b| b != *r))
            .map(|r| Touched { row: r.clone(), message: self.messages.get(&r.id).cloned() })
            .collect()
    }
}

/// A run of the class `error`.
pub fn error_outcome(code: RunCode, at: &str) -> Outcome {
    Outcome::Error(RunFault::at(code, at))
}

/// The time `12:00` or `12:00:30` of 2026-12-01 in UTC (25.17).
pub fn at(text: &str) -> UtcMillis {
    let parts: Vec<&str> = text.split(':').collect();
    let full = match parts.as_slice() {
        [h, m] => format!("2026-12-01T{h}:{m}:00.000Z"),
        [h, m, s] => format!("2026-12-01T{h}:{m}:{s}.000Z"),
        _ => panic!("time {text}"),
    };
    UtcMillis::parse_rfc3339(&full).unwrap_or_else(|| panic!("time {text}"))
}

/// The text `12:00` or `12:00:30` of a time of 2026-12-01.
pub fn hm(t: UtcMillis) -> String {
    let full = t.to_rfc3339();
    let (h, m, s) = (&full[11..13], &full[14..16], &full[17..19]);
    if s == "00" { format!("{h}:{m}") } else { format!("{h}:{m}:{s}") }
}

pub fn level_text(s: Option<Severity>) -> Option<&'static str> {
    use hune_core::document::TextEnum;
    s.map(TextEnum::as_str)
}
