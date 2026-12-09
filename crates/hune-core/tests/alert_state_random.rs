// SPDX-License-Identifier: MIT OR Apache-2.0
//! Seeded random properties of the state machine of an alert (32.5, AL-R05 and AL-R06).
//!
//! - AL-R05: the state machine agrees with a model. The generator makes 1 to 200 events for one alert: decided
//!   runs with 0 to 8 series, failed runs and runs with no data, each failure option, each value class of
//!   `fire_after` and `keep_firing_for`, silences, a disable, an edit of the levels and of `notify`, a failed
//!   check and a failed write. A model in the test applies the table of 25.2 row by row, with no store. After each
//!   event, the series, the incidents with their levels, and the outbox rows of the event equal the model. The model
//!   reads one fact of the store: which pairs are reached, because the fake dispatcher decides it.
//! - AL-R06: the invariants of the state hold after each event ([`Store::invariants`], and the constraints of 26.3 on
//!   each write). At most one incident of each kind is open, and a closed incident never opens again. A pair has one
//!   `opened` row, and the `seq` of its rows grows. A `recovered` row goes out only to a pair with a `sent` row, and
//!   no silence suppresses it. The series rows stay within `MAX_SERIES_ROWS_FACTOR` times `alerting.max_series`.
//!
//! A seeded generator (splitmix64) gives the same cases on each platform. Run one seed again:
//! `HUNE_TEST_SEED=4242 cargo test -p hune-core --locked random_alert_r05`. The variables `HUNE_TEST_SEEDS` and
//! `HUNE_TEST_CASES` set a longer run for a nightly job. The default is the seeds 1 to 64 with 5,000 cases each
//! (32.5). A case is one event: the alerts of a seed take 1 to 200 events each, until the seed has its cases.

mod alert_state_common;
mod seed_threads;

use alert_state_common::{Harness, SendFail, Store, error_outcome};
use hune_core::alert::document::{
    DurationText, ExpressionBody, FailureOption, Level, LevelIs, NotifyItem, NotifyStep, Severity,
};
use hune_core::alert::expr::threshold::condition;
use hune_core::alert::expr::{Outcome, RunCode};
use hune_core::alert::frame::{LabelSet, NumbersItem};
use hune_core::alert::state::{
    IncidentKind, Keys, LeaveReason, MAX_SERIES_ROWS_FACTOR, RowId, RowKind, Run, SeriesState, Silence,
    apply_failed_write, higher,
};
use hune_core::alert::{Alert, read_stored_alert};
use hune_core::document::TextEnum;
use hune_core::etag::Etag;
use hune_core::time::UtcMillis;
use std::collections::BTreeMap;

const DOC: &str = r#"{"format_version": 1, "uid": "v", "title": "Random alert", "enabled": true, "unit": "none",
"every": "1m", "queries": [{"ref": "A", "source": "logs", "format": "table", "sql": ["SELECT host, v FROM t"],
"time_from": "now-5m", "min_interval": null, "max_data_points": 1}], "expressions": [{"ref": "B", "kind": "threshold",
"input": "A", "steps": [{"severity": "warning", "is": "above", "values": [20]}, {"severity": "critical",
"is": "above", "values": [50]}]}], "condition": "B", "fire_after": null, "keep_firing_for": null,
"if_no_data": "error", "if_error": "error", "notify": [{"after": "0m", "channels": ["chat"]}]}"#;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn percent(&mut self, p: usize) -> bool {
        self.below(100) < p
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

fn env_number(name: &str) -> Option<u64> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

/// The seeds and the cases of each seed (32.5).
fn seeds_and_cases() -> (Vec<u64>, usize) {
    let cases = env_number("HUNE_TEST_CASES").unwrap_or(5000) as usize;
    let seeds = match env_number("HUNE_TEST_SEED") {
        Some(s) => vec![s],
        None => (1..=env_number("HUNE_TEST_SEEDS").unwrap_or(64)).collect(),
    };
    (seeds, cases)
}

#[derive(Default)]
struct Stats {
    cases: usize,
    events: usize,
    decided: usize,
    failed: usize,
    bound: usize,
    opens: usize,
    closes: usize,
    rises: usize,
    rows: usize,
    sent: usize,
    suppressed: usize,
}

impl seed_threads::Merge for Stats {
    fn merge(&mut self, o: Stats) {
        self.cases += o.cases;
        self.events += o.events;
        self.decided += o.decided;
        self.failed += o.failed;
        self.bound += o.bound;
        self.opens += o.opens;
        self.closes += o.closes;
        self.rises += o.rises;
        self.rows += o.rows;
        self.sent += o.sent;
        self.suppressed += o.suppressed;
    }
}

// ------------------------------------------------------------------ the model of 25.2 to 25.12

#[derive(Debug, Clone, PartialEq)]
struct MSeries {
    state: SeriesState,
    level: Severity,
    breach_since: i64,
    clear_since: Option<i64>,
}

#[derive(Debug, Clone, Copy)]
enum MRes {
    Breach(Severity),
    Clear,
}

#[derive(Debug, Clone)]
struct MIncident {
    kind: IncidentKind,
    open: bool,
    level: Severity,
    /// Each member and `true` while it is open.
    members: BTreeMap<String, bool>,
    /// The pairs: (channel, step).
    pairs: Vec<(String, u8)>,
}

#[derive(Debug, Clone, Default)]
struct Model {
    series: BTreeMap<(bool, String), MSeries>,
    incidents: Vec<MIncident>,
    has_state: bool,
}

/// A row that an event made: (incident number, channel, kind).
type MadeRow = (usize, String, RowKind);

/// The table of 25.2, one row for each line. Gives the series after the result, and the join or the leave.
fn table(from: Option<&MSeries>, res: MRes, t: i64, fire_after: i64, keep: i64) -> (Option<MSeries>, Option<bool>) {
    use SeriesState::{Breach, Clearing, Firing};
    match (from.map(|s| s.state), res) {
        // clear | a breach result | t - breach_since >= fire_after, with breach_since = t | firing | join
        // `t` minus `breach_since`, with `breach_since` = `t`, is 0.
        (None, MRes::Breach(l)) if 0 >= fire_after => {
            (Some(MSeries { state: Firing, level: l, breach_since: t, clear_since: None }), Some(true))
        }
        // clear | a breach result | else | breach
        (None, MRes::Breach(l)) => {
            (Some(MSeries { state: Breach, level: l, breach_since: t, clear_since: None }), None)
        }
        // clear | a clear result | none | clear
        (None, MRes::Clear) => (None, None),
        (Some(Breach), MRes::Breach(l)) => {
            let s = from.unwrap();
            if t - s.breach_since >= fire_after {
                (Some(MSeries { state: Firing, level: l, ..s.clone() }), Some(true))
            } else {
                (Some(MSeries { level: l, ..s.clone() }), None)
            }
        }
        (Some(Breach), MRes::Clear) => (None, None),
        (Some(Firing), MRes::Breach(l)) => (Some(MSeries { level: l, ..from.unwrap().clone() }), None),
        (Some(Firing), MRes::Clear) => {
            // `t` minus `clear_since`, with `clear_since` = `t`, is 0.
            if 0 >= keep {
                (None, Some(false))
            } else {
                (Some(MSeries { state: Clearing, clear_since: Some(t), ..from.unwrap().clone() }), None)
            }
        }
        (Some(Clearing), MRes::Breach(l)) => {
            (Some(MSeries { state: Firing, level: l, clear_since: None, ..from.unwrap().clone() }), None)
        }
        (Some(Clearing), MRes::Clear) => {
            let s = from.unwrap();
            if t - s.clear_since.unwrap() >= keep { (None, Some(false)) } else { (Some(s.clone()), None) }
        }
    }
}

/// What the model reads from the store: tells if a pair is reached, and if it has a `raised` row that waits.
trait Pairs {
    fn reached(&self, incident: usize, channel: &str) -> bool;
    fn raised_waits(&self, incident: usize, channel: &str) -> bool;
}

impl Pairs for Store {
    fn reached(&self, incident: usize, channel: &str) -> bool {
        let id = self.incidents[incident].id;
        self.pairs_of(id).iter().any(|p| p.pair.channel == channel && p.reached())
    }
    fn raised_waits(&self, incident: usize, channel: &str) -> bool {
        let id = self.incidents[incident].id;
        self.rows.iter().any(|r| {
            r.incident == id && r.channel == channel && r.kind == RowKind::Raised && r.waits_for_first_attempt()
        })
    }
}

fn steps_of(alert: &Alert) -> Vec<Level> {
    match alert.condition_expression().map(|e| &e.body) {
        Some(ExpressionBody::Threshold { steps, .. }) => steps.clone(),
        _ => panic!("no Threshold"),
    }
}

fn highest(alert: &Alert) -> Severity {
    steps_of(alert).iter().map(|l| l.severity).reduce(higher).unwrap()
}

fn ms(d: Option<&DurationText>) -> i64 {
    d.map_or(0, |d| i64::try_from(d.ms()).unwrap())
}

impl Model {
    fn open_of(&self, kind: IncidentKind) -> Option<usize> {
        self.incidents.iter().position(|i| i.kind == kind && i.open)
    }

    /// The incidents of one kind after the joins and the leaves of a run (25.5 to 25.8).
    fn incident(
        &mut self,
        kind: IncidentKind,
        joins: &[String],
        leaves: &[String],
        alert: &Alert,
        store: &dyn Pairs,
        made: &mut Vec<MadeRow>,
    ) {
        let is_error = kind == IncidentKind::Error;
        let series_level = |m: &Model, key: &str| m.series.get(&(is_error, key.to_owned())).map(|s| (s.state, s.level));
        match self.open_of(kind) {
            None => {
                if joins.is_empty() {
                    return;
                }
                let level = if is_error {
                    highest(alert)
                } else {
                    joins.iter().filter_map(|k| series_level(self, k)).map(|(_, l)| l).reduce(higher).unwrap()
                };
                let mut pairs = Vec::new();
                for (i, step) in alert.notify.iter().enumerate() {
                    for c in &step.channels {
                        pairs.push((c.channel().to_owned(), u8::try_from(i + 1).unwrap()));
                    }
                }
                let n = self.incidents.len();
                for (c, _) in &pairs {
                    made.push((n, c.clone(), RowKind::Opened));
                }
                self.incidents.push(MIncident {
                    kind,
                    open: true,
                    level,
                    members: joins.iter().map(|k| (k.clone(), true)).collect(),
                    pairs,
                });
            }
            Some(n) => {
                for k in joins {
                    self.incidents[n].members.insert(k.clone(), true);
                }
                for k in leaves {
                    self.incidents[n].members.insert(k.clone(), false);
                }
                let inc = &self.incidents[n];
                if inc.members.values().all(|open| !open) {
                    self.close(n, store, made);
                    return;
                }
                let new = if is_error {
                    Some(highest(alert))
                } else {
                    inc.members
                        .iter()
                        .filter(|(_, open)| **open)
                        .filter_map(|(k, _)| series_level(self, k))
                        .filter(|(s, _)| *s == SeriesState::Firing)
                        .map(|(_, l)| l)
                        .reduce(higher)
                };
                let Some(new) = new else { return };
                let old = self.incidents[n].level;
                if new.rank() > old.rank() {
                    for (c, _) in self.incidents[n].pairs.clone() {
                        if store.reached(n, &c) && !store.raised_waits(n, &c) {
                            made.push((n, c, RowKind::Raised));
                        }
                    }
                }
                self.incidents[n].level = new;
            }
        }
    }

    fn close(&mut self, n: usize, store: &dyn Pairs, made: &mut Vec<MadeRow>) {
        self.incidents[n].open = false;
        for (c, _) in self.incidents[n].pairs.clone() {
            if store.reached(n, &c) {
                made.push((n, c, RowKind::Recovered));
            }
        }
    }

    /// Applies the results of one run (25.2) with `fire_after` of `run`, and gives the rows that it made.
    fn apply(
        &mut self,
        results: &BTreeMap<String, MRes>,
        run: Option<(MRes, i64)>,
        t: i64,
        alert: &Alert,
        store: &dyn Pairs,
    ) -> Vec<MadeRow> {
        let (fa, kf) = (ms(alert.fire_after.as_ref()), ms(alert.keep_firing_for.as_ref()));
        let mut made = Vec::new();
        for (kind, items, fire_after) in [
            (IncidentKind::Firing, results.clone(), fa),
            (
                IncidentKind::Error,
                run.map(|(r, _)| BTreeMap::from([("run".to_owned(), r)])).unwrap_or_default(),
                run.map_or(fa, |(_, f)| f),
            ),
        ] {
            let is_error = kind == IncidentKind::Error;
            if is_error && run.is_none() {
                // `keep_state`: nothing changes (24.7).
                continue;
            }
            let (mut joins, mut leaves) = (Vec::new(), Vec::new());
            for (key, res) in &items {
                let id = (is_error, key.clone());
                let (after, moved) = table(self.series.get(&id), *res, t, fire_after, kf);
                match after {
                    Some(s) => self.series.insert(id, s),
                    None => self.series.remove(&id),
                };
                match moved {
                    Some(true) => joins.push(key.clone()),
                    Some(false) => leaves.push(key.clone()),
                    None => {}
                }
            }
            self.incident(kind, &joins, &leaves, alert, store, &mut made);
        }
        made
    }

    /// The series rows and the left members of the open `firing` incident after the results (25.2 rule 9).
    fn bound_after(&self, results: &BTreeMap<String, MRes>, t: i64, alert: &Alert) -> usize {
        let (fa, kf) = (ms(alert.fire_after.as_ref()), ms(alert.keep_firing_for.as_ref()));
        let mut rows = self.series.keys().filter(|(e, _)| !e).count();
        let open = self.open_of(IncidentKind::Firing).map(|n| self.incidents[n].members.clone());
        let mut members = open.clone().unwrap_or_default();
        for (key, res) in results {
            let id = (false, key.clone());
            let before = self.series.contains_key(&id);
            let (after, moved) = table(self.series.get(&id), *res, t, fa, kf);
            match (before, after.is_some()) {
                (false, true) => rows += 1,
                (true, false) => rows -= 1,
                _ => {}
            }
            match moved {
                Some(true) => members.insert(key.clone(), true),
                Some(false) => members.insert(key.clone(), false),
                None => None,
            };
        }
        let left =
            if open.is_some() && members.values().any(|o| *o) { members.values().filter(|o| !**o).count() } else { 0 };
        rows + left
    }

    /// One run (24.5 rule 7, 24.7, 24.8, 25.2). `class` is `None` for a decided run.
    fn run(
        &mut self,
        outcome: &Outcome,
        t: i64,
        alert: &Alert,
        max_series: u64,
        store: &dyn Pairs,
    ) -> (Vec<MadeRow>, bool) {
        let top = highest(alert);
        let mut failed: Option<bool> = None;
        let mut results: BTreeMap<String, MRes> = BTreeMap::new();
        match outcome {
            Outcome::Decided(items) => {
                for i in items {
                    results.insert(i.key.clone(), if i.breach { MRes::Breach(i.level.unwrap()) } else { MRes::Clear });
                }
                for (_, key) in self.series.keys().filter(|(e, _)| !e) {
                    results.entry(key.clone()).or_insert(MRes::Clear);
                }
                let bound = usize::try_from(MAX_SERIES_ROWS_FACTOR * max_series).unwrap();
                if self.bound_after(&results, t, alert) > bound {
                    failed = Some(false);
                }
            }
            Outcome::NoData(_) => failed = Some(true),
            Outcome::Error(_) => failed = Some(false),
        }
        let Some(no_data) = failed else {
            self.has_state = true;
            return (self.apply(&results, Some((MRes::Clear, ms(alert.fire_after.as_ref()))), t, alert, store), false);
        };
        let option = if no_data { alert.if_no_data } else { alert.if_error };
        let option = if option == FailureOption::KeepState && !self.has_state { FailureOption::Error } else { option };
        let fa = ms(alert.fire_after.as_ref());
        let mut results = BTreeMap::new();
        let made = match option {
            FailureOption::Error => self.apply(&results, Some((MRes::Breach(top), fa)), t, alert, store),
            FailureOption::Firing => {
                for ((_, key), s) in self.series.iter().filter(|((e, _), _)| !e) {
                    results.insert(key.clone(), MRes::Breach(s.level));
                }
                if results.is_empty() {
                    results.insert(String::new(), MRes::Breach(top));
                }
                self.apply(&results, Some((MRes::Clear, fa)), t, alert, store)
            }
            FailureOption::Ok => {
                for (_, key) in self.series.keys().filter(|(e, _)| !e) {
                    results.insert(key.clone(), MRes::Clear);
                }
                self.apply(&results, Some((MRes::Clear, fa)), t, alert, store)
            }
            FailureOption::KeepState => Vec::new(),
        };
        (made, true)
    }

    /// A version `disable` (25.14).
    fn disable(&mut self, store: &dyn Pairs) -> Vec<MadeRow> {
        let mut made = Vec::new();
        self.series.clear();
        for n in 0..self.incidents.len() {
            if self.incidents[n].open {
                for open in self.incidents[n].members.values_mut() {
                    *open = false;
                }
                self.close(n, store, &mut made);
            }
        }
        self.has_state = false;
        made
    }
}

// ------------------------------------------------------------------ the generator

fn base_alert() -> Alert {
    read_stored_alert(DOC.as_bytes(), None).unwrap().alert.alert().clone()
}

fn duration(rng: &mut Rng) -> Option<DurationText> {
    rng.pick(&[None, Some("1m"), Some("3m"), Some("90s")]).map(|t| DurationText::parse(t).unwrap())
}

fn option(rng: &mut Rng) -> FailureOption {
    *rng.pick(&[FailureOption::Error, FailureOption::Firing, FailureOption::Ok, FailureOption::KeepState])
}

fn notify(rng: &mut Rng) -> Vec<NotifyStep> {
    let channels = ["chat", "pager", "mail", "hook"];
    let steps = 1 + rng.below(3);
    let afters = ["0m", "10m", "30m"];
    let mut out = Vec::new();
    let mut used = 0;
    for (i, after) in afters.iter().take(steps).enumerate() {
        let n = 1 + rng.below(2);
        let mut names = Vec::new();
        for _ in 0..n {
            if used < channels.len() {
                names.push(NotifyItem::Channel(channels[used].to_owned()));
                used += 1;
            }
        }
        if names.is_empty() {
            break;
        }
        // The text `0m` of escalation step 1 is not a duration of 4.4: the base alert holds it (22.2).
        let after = if i == 0 { base_alert().notify[0].after.clone() } else { DurationText::parse(after).unwrap() };
        out.push(NotifyStep { after, channels: names });
    }
    out
}

fn levels(rng: &mut Rng) -> Vec<Level> {
    let l = |severity, x: f64| Level { severity, is: LevelIs::Above, values: vec![x] };
    match rng.below(3) {
        0 => vec![l(Severity::Warning, 20.0), l(Severity::Critical, 50.0)],
        1 => vec![l(Severity::Warning, 40.0), l(Severity::Critical, 50.0)],
        _ => vec![l(Severity::Info, 10.0), l(Severity::Warning, 20.0), l(Severity::Critical, 60.0)],
    }
}

fn set_levels(alert: &mut Alert, steps: Vec<Level>) {
    for e in &mut alert.expressions {
        if let ExpressionBody::Threshold { steps: s, .. } = &mut e.body {
            *s = steps.clone();
        }
    }
}

const HOSTS: [&str; 9] = ["a", "b", "c", "d", "e", "f", "g", "h", ""];

fn decided_items(rng: &mut Rng) -> Vec<NumbersItem> {
    let n = rng.below(9);
    let mut hosts: Vec<&str> = HOSTS.to_vec();
    let mut out = Vec::new();
    for _ in 0..n {
        let h = hosts.remove(rng.below(hosts.len()));
        let labels = if h.is_empty() {
            LabelSet::default()
        } else {
            LabelSet::from_pairs([("host".to_owned(), h.to_owned())]).unwrap()
        };
        let value = *rng.pick(&[5.0, 15.0, 25.0, 45.0, 55.0, 70.0]) + rng.below(4) as f64 * 0.25;
        out.push(NumbersItem { labels, value: Some(value) });
    }
    out
}

fn new_etag(n: &mut u64) -> Etag {
    *n += 1;
    Etag::of(&n.to_be_bytes())
}

/// One case: an alert and its events, against the model and the invariants.
fn one_case(rng: &mut Rng, seed: u64, case: usize, stats: &mut Stats) {
    // `case` counts the alerts of the seed.
    let mut alert = base_alert();
    alert.fire_after = duration(rng);
    alert.keep_firing_for = duration(rng);
    alert.if_no_data = option(rng);
    alert.if_error = option(rng);
    alert.notify = notify(rng);
    set_levels(&mut alert, levels(rng));
    let mut versions = 0_u64;
    let max_series = *rng.pick(&[1000_u64, 2, 1]);
    let keys = Keys { group_window_ms: 30_000, repeat_interval_ms: 3_600_000, max_series };
    let mut h = Harness::new(alert.clone(), new_etag(&mut versions), keys);
    for channel in ["chat", "pager", "mail", "hook"] {
        for incident in ["F1", "F2", "E1", "E2"] {
            if rng.percent(10) {
                h.fails.push(SendFail {
                    incident: incident.to_owned(),
                    channel: channel.to_owned(),
                    kind: *rng.pick(&[RowKind::Opened, RowKind::Raised, RowKind::Repeat]),
                    class: "connect".to_owned(),
                    retry: rng.percent(50),
                });
            }
        }
    }
    let mut model = Model::default();
    let events = 1 + rng.below(200);
    let mut t = UtcMillis::parse_rfc3339("2026-12-01T12:00:00.000Z").unwrap().as_millis();
    let what = |event: usize, text: &str| format!("seed {seed} alert {case} event {event}: {text}");
    for event in 0..events {
        t += *rng.pick(&[10_000_i64, 30_000, 60_000, 60_000, 60_000, 600_000]);
        let at = UtcMillis::from_millis(t);
        h.dispatch(UtcMillis::from_millis(t - 1));
        let rows_before = h.store.rows.len();
        let incidents_before = h.store.incidents.iter().filter(|i| i.closed_at.is_none()).count();
        let kind = rng.below(100);
        let made: Vec<MadeRow> = if kind < 50 {
            let outcome = match condition(&decided_items(rng), &steps_of(&h.alert)) {
                Ok(items) if items.is_empty() => Outcome::NoData(h.alert.condition.clone()),
                Ok(items) => Outcome::Decided(items),
                Err(code) => error_outcome(code, "B"),
            };
            let (made, failed) = model.run(&outcome, t, &h.alert, max_series, &h.store);
            if failed {
                stats.failed += 1;
                if matches!(outcome, Outcome::Decided(_)) {
                    stats.bound += 1;
                }
            } else {
                stats.decided += 1;
            }
            h.run(at, &outcome);
            made
        } else if kind < 65 {
            let outcome = error_outcome(*rng.pick(&[RunCode::Timeout, RunCode::Connect]), "A");
            let (made, _) = model.run(&outcome, t, &h.alert, max_series, &h.store);
            stats.failed += 1;
            h.run(at, &outcome);
            made
        } else if kind < 75 {
            let outcome = Outcome::NoData("A".to_owned());
            let (made, _) = model.run(&outcome, t, &h.alert, max_series, &h.store);
            stats.failed += 1;
            h.run(at, &outcome);
            made
        } else if kind < 80 {
            let start = UtcMillis::from_millis(t - 60_000 + rng.below(4) as i64 * 60_000);
            let s = match rng.below(3) {
                0 => Silence {
                    uid: Some("v".into()),
                    folder: None,
                    series_key: None,
                    starts_at: start,
                    ends_at: UtcMillis::from_millis(start.as_millis() + 1_800_000),
                    cancelled: rng.percent(20),
                },
                1 => Silence {
                    uid: Some("v".into()),
                    folder: None,
                    series_key: Some(format!("host={}", rng.pick(&HOSTS[..8]))),
                    starts_at: start,
                    ends_at: UtcMillis::from_millis(start.as_millis() + 3_600_000),
                    cancelled: false,
                },
                _ => Silence {
                    uid: None,
                    folder: Some("apps".into()),
                    series_key: None,
                    starts_at: start,
                    ends_at: UtcMillis::from_millis(start.as_millis() + 600_000),
                    cancelled: false,
                },
            };
            h.silences.push(s);
            Vec::new()
        } else if kind < 83 {
            // A disable and an enable inside one poll (25.14, AL-M45).
            let made = model.disable(&h.store);
            h.remove(at, LeaveReason::Disabled);
            made
        } else if kind < 88 {
            // An edit: the levels, `notify`, a timer or an option.
            let mut a = h.alert.clone();
            match rng.below(4) {
                0 => set_levels(&mut a, levels(rng)),
                1 => a.notify = notify(rng),
                2 => {
                    a.fire_after = duration(rng);
                    a.keep_firing_for = duration(rng);
                }
                _ => {
                    a.if_error = option(rng);
                    a.if_no_data = option(rng);
                }
            }
            h.alert = a;
            h.etag = new_etag(&mut versions);
            Vec::new()
        } else if kind < 93 {
            // A check of 25.14 rule 2: a channel of `notify` is missing, or each channel is back.
            h.missing.clear();
            if rng.percent(60) {
                let all: Vec<String> = h.alert.channels().map(str::to_owned).collect();
                h.missing.insert(rng.pick(&all).clone());
            }
            let fails = h.store.run.as_ref().is_some_and(|r| {
                r.class == hune_core::alert::state::RunClass::NotRun
                    && r.etag == h.etag
                    && r.code.as_deref() == Some("bad_reference")
            });
            let mut made = Vec::new();
            if !h.missing.is_empty() && !fails {
                let top = highest(&h.alert);
                made = model.apply(&BTreeMap::new(), Some((MRes::Breach(top), 0)), t, &h.alert, &h.store);
            }
            h.check(at);
            made
        } else {
            // The second transaction of 26.12 rule 5.
            let top = highest(&h.alert);
            let fa = ms(h.alert.fire_after.as_ref());
            let made = model.apply(&BTreeMap::new(), Some((MRes::Breach(top), fa)), t, &h.alert, &h.store);
            let snapshot = h.store.snapshot();
            let alert = h.alert.clone();
            let etag = h.etag;
            let run =
                Run { alert: &alert, etag: &etag, t: at, duration_ms: 1, next_run_at: at, instance: RowId([7; 16]) };
            let mut n = (1_u128 << 100) + (event as u128) * 1000;
            let mut ids = || {
                n += 1;
                RowId(n.to_be_bytes())
            };
            let writes = apply_failed_write(&snapshot, &run, &keys, &mut ids);
            h.store.apply(&writes);
            made
        };
        stats.events += 1;
        // AL-R05: the series, the incidents and the rows of the event equal the model.
        let got_series: BTreeMap<(bool, String), MSeries> = h
            .store
            .series
            .iter()
            .map(|r| {
                let s = MSeries {
                    state: r.state,
                    level: r.level,
                    breach_since: r.breach_since.as_millis(),
                    clear_since: r.clear_since.map(|c| c.as_millis()),
                };
                ((r.kind == IncidentKind::Error, r.key.clone()), s)
            })
            .collect();
        assert_eq!(got_series, model.series, "{}", what(event, "the series"));
        let got_incidents: Vec<(IncidentKind, bool, Severity)> =
            h.store.incidents.iter().map(|i| (i.kind, i.closed_at.is_none(), i.level)).collect();
        let want_incidents: Vec<(IncidentKind, bool, Severity)> =
            model.incidents.iter().map(|i| (i.kind, i.open, i.level)).collect();
        assert_eq!(got_incidents, want_incidents, "{}", what(event, "the incidents"));
        let mut got_rows: Vec<MadeRow> = h.store.rows[rows_before..]
            .iter()
            .map(|r| (h.store.incidents.iter().position(|i| i.id == r.incident).unwrap(), r.channel.clone(), r.kind))
            .collect();
        let mut want_rows = made;
        let order = |r: &MadeRow| (r.0, r.1.clone(), r.2.as_str());
        got_rows.sort_by_key(order);
        want_rows.sort_by_key(order);
        assert_eq!(got_rows, want_rows, "{}", what(event, "the rows of the event"));
        // AL-R06: the invariants, after the dispatcher too.
        h.dispatch(at);
        h.store.invariants(max_series);
        let open_after = h.store.incidents.iter().filter(|i| i.closed_at.is_none()).count();
        stats.opens += open_after.saturating_sub(incidents_before);
        stats.rows += h.store.rows.len() - rows_before;
    }
    stats.closes += h.store.incidents.iter().filter(|i| i.closed_at.is_some()).count();
    stats.rises += h.store.transitions.iter().filter(|t| t.kind.as_str() == "level_rise").count();
    stats.sent += h.store.rows.iter().filter(|r| r.status.as_str() == "sent").count();
    stats.suppressed += h.store.rows.iter().filter(|r| r.status.as_str() == "suppressed").count();
    stats.cases += 1;
}

#[test]
fn random_alert_r05_r06_the_state_machine_agrees_with_a_model() {
    let (seeds, cases) = seeds_and_cases();
    let stats: Stats = seed_threads::run_seeds(&seeds, |seed, stats: &mut Stats| {
        let mut rng = Rng(seed);
        let start = stats.events;
        let mut alert = 0;
        // Each event is one case of the seed: an alert takes 1 to 200 of them.
        while stats.events - start < cases {
            one_case(&mut rng, seed, alert, stats);
            alert += 1;
        }
    });
    eprintln!(
        "AL-R05/AL-R06: {} alerts, {} events, {} decided, {} failed ({} at the bound), {} opens, {} closes, {} rises, \
         {} rows, {} sent, {} suppressed",
        stats.cases,
        stats.events,
        stats.decided,
        stats.failed,
        stats.bound,
        stats.opens,
        stats.closes,
        stats.rises,
        stats.rows,
        stats.sent,
        stats.suppressed
    );
    // The generator reaches each part of the machine.
    assert!(stats.bound > 0 && stats.closes > 0 && stats.rises > 0 && stats.suppressed > 0);
}
