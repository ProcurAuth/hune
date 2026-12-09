// SPDX-License-Identifier: MIT OR Apache-2.0
//! The state machine of an alert: the vectors AL-M of 25.17 in their file of 32.3, the scenario of 25.18, and the
//! rules that the vectors do not show.
//!
//! Each case of `AL-M-state.json` gives the changes of the defaults of 25.17 and a list of events. The test runs the
//! events on a fake store with the fake clock and a fake dispatcher (32.3 item 3). Before an event at the time `T`,
//! the dispatcher does each action before `T`. After the event, it does each action at `T`. Then the test compares
//! the members of the event:
//!
//! - `series`: each series row after the event, the series of the condition in byte order of the keys, then `run`;
//! - `incidents`: each incident of the alert after the event, with its joins, its leaves and its level change at
//!   this event (an absent member means none), and the kinds of its transitions at this event when the member
//!   `transitions` is present;
//! - `rows`: each row that the event made or changed, with the facts of its message when the event rendered it;
//! - `record`: the run record (`null` when the alert has none), `word`: the state word of 25.16, `values`: the stored
//!   values that the event wrote.
//!
//! The test fails on a member that it does not know, and on an event with no expected member (32.3 item 4). The
//! file names the series `host=<name>`, the levels of 25.17 and NaN as the text `"nan"` (32.3 item 2).

mod alert_state_common;

use alert_state_common::{Harness, SendFail, Touched, at, error_outcome, hm, level_text};
use hune_core::alert::document::Severity;
use hune_core::alert::expr::threshold::condition;
use hune_core::alert::expr::{Budgets, ConditionItem, Outcome, RunCode, evaluate};
use hune_core::alert::frame::{LabelSet, NumbersItem};
use hune_core::alert::state::{
    Check, CheckFault, IncidentKind, Keys, LeaveReason, Listed, RefPlace, RowId, RowKind, RowStatus, Run, RunClass,
    Silence, StateWord, TransitionKind, apply_check_fault, apply_failed_write, distance, line_text, message_order,
    state_word,
};
use hune_core::alert::{Alert, ExpressionBody, Level, LevelIs, read_stored_alert};
use hune_core::document::TextEnum;
use hune_core::error::{ErrorCode, ValidationError};
use hune_core::etag::Etag;
use hune_core::frame::{Frame, FrameBuilder, FrameStats};
use hune_core::time::UtcMillis;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const VECTORS: &str = include_str!("../../../tests/golden/alert/AL-M-state.json");
const SPEC: &str = include_str!("../../../docs/09-alerting.md");

/// The keys of 25.17: `alerting.group_window` = `30s`, `alerting.repeat_interval` = `1h`. `alerting.max_series`
/// takes the reference value of 29.4.
const KEYS: Keys = Keys { group_window_ms: 30_000, repeat_interval_ms: 3_600_000, max_series: 1000 };

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    alert: Option<Patch>,
    silences: Option<Vec<SilenceSpec>>,
    sends: Option<Vec<SendSpec>>,
    /// The blocks that are bots at the start (28.1): the name, and the lock `channel_id` or `chat_id`, or `null` for a
    /// bot with no lock. A name that is not here is a fixed channel.
    blocks: Option<BTreeMap<String, Option<String>>>,
    events: Vec<Event>,
}

/// An item of a step of `notify` in a vector: the name of a fixed channel, or a destination of a bot (22.2).
#[derive(Deserialize, Clone)]
#[serde(untagged)]
enum NotifyItemSpec {
    Text(String),
    Destination { channel: String, to: String },
}

impl From<&str> for NotifyItemSpec {
    fn from(name: &str) -> NotifyItemSpec {
        NotifyItemSpec::Text(name.to_owned())
    }
}

/// Reads a member that is present, also with the value `null`.
fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

#[derive(Deserialize, Clone, Default)]
#[serde(deny_unknown_fields)]
struct Patch {
    every: Option<String>,
    #[serde(default, deserialize_with = "present")]
    fire_after: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    keep_firing_for: Option<Option<String>>,
    if_no_data: Option<String>,
    if_error: Option<String>,
    notify: Option<Vec<(String, Vec<NotifyItemSpec>)>>,
    steps: Option<Vec<(String, String, Vec<f64>)>>,
    queries: Option<Vec<String>>,
    message: Option<String>,
    series_line: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SilenceSpec {
    name: String,
    uid: Option<String>,
    folder: Option<String>,
    series: Option<String>,
    from: String,
    until: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SendSpec {
    incident: String,
    channel: String,
    kind: String,
    fail: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    at: String,
    event: Action,
    series: Option<Vec<ExpSeries>>,
    incidents: Option<Vec<ExpIncident>>,
    rows: Option<Vec<ExpRow>>,
    #[serde(default, deserialize_with = "present")]
    record: Option<Option<ExpRecord>>,
    word: Option<String>,
    values: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Action {
    run: Option<Vec<(String, f64)>>,
    items: Option<Vec<ItemSpec>>,
    error: Option<(String, String)>,
    no_data: Option<String>,
    answers: Option<Vec<Option<AnswerSpec>>>,
    dispatch: Option<String>,
    silence: Option<SilenceSpec>,
    version: Option<VersionSpec>,
    check: Option<CheckSpec>,
    block: Option<BlockSpec>,
    commit: Option<bool>,
}

/// A change of a block of the configuration: it becomes a bot with the lock `lock`, or with no lock when `lock` is
/// `null` (28.1).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BlockSpec {
    name: String,
    lock: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ItemSpec {
    labels: BTreeMap<String, String>,
    value: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AnswerSpec {
    values: Option<Vec<f64>>,
    code: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VersionSpec {
    kind: String,
    alert: Option<Patch>,
    folder: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckSpec {
    missing_channels: Vec<String>,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct ExpSeries {
    key: String,
    state: String,
    level: Option<String>,
    since: Option<String>,
    clear_since: Option<String>,
    #[serde(default, deserialize_with = "present")]
    value: Option<Option<f64>>,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct ExpIncident {
    name: String,
    state: String,
    level: String,
    joins: Option<Vec<String>>,
    leaves: Option<Vec<(String, String)>>,
    change: Option<String>,
    transitions: Option<Vec<String>>,
}

/// A series of a message: the key, the value and the level.
type ListedText = (String, Option<f64>, Option<String>);

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct ExpRow {
    incident: String,
    channel: String,
    /// The `dest` of the pair. The empty text for a text item, and when the member is absent.
    dest: Option<String>,
    kind: String,
    status: String,
    step: Option<u8>,
    steps: Option<u8>,
    due: Option<String>,
    detail: Option<String>,
    word: Option<String>,
    level: Option<String>,
    series: Option<Vec<ListedText>>,
    reason: Option<String>,
    attempts: Option<u8>,
    final_failure: Option<bool>,
    /// The id that the request of the row went to (28.7 rule 10).
    sent_to: Option<String>,
    closed_by: Option<String>,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct ExpRecord {
    class: Option<String>,
    code: Option<String>,
    #[serde(rename = "ref")]
    fault_ref: Option<String>,
    effect: Option<String>,
    reason: Option<String>,
    failing_since: Option<String>,
    line: Option<String>,
}

// ------------------------------------------------------------------ the alert of a vector

/// The alert of 25.17: uid `v`, `every` = `1m`, the condition `B`: Threshold of `A`, `warning` above 20,
/// `critical` above 50, `fire_after` and `keep_firing_for` `null`, both options `error`, `notify` with `chat`.
fn base_document() -> Value {
    json!({
        "format_version": 1,
        "uid": "v",
        "title": "Vector alert",
        "enabled": true,
        "unit": "none",
        "every": "1m",
        "queries": [],
        "expressions": [],
        "condition": "B",
        "fire_after": null,
        "keep_firing_for": null,
        "if_no_data": "error",
        "if_error": "error",
        "notify": [{"after": "0m", "channels": ["chat"]}],
        "x_queries": ["A"],
        "x_steps": [["warning", "above", [20.0]], ["critical", "above", [50.0]]]
    })
}

fn patch(doc: &mut Value, p: &Patch) {
    if let Some(v) = &p.every {
        doc["every"] = json!(v);
    }
    if let Some(v) = &p.fire_after {
        doc["fire_after"] = json!(v);
    }
    if let Some(v) = &p.keep_firing_for {
        doc["keep_firing_for"] = json!(v);
    }
    if let Some(v) = &p.if_no_data {
        doc["if_no_data"] = json!(v);
    }
    if let Some(v) = &p.if_error {
        doc["if_error"] = json!(v);
    }
    if let Some(v) = &p.notify {
        let item = |i: &NotifyItemSpec| match i {
            NotifyItemSpec::Text(name) => json!(name),
            NotifyItemSpec::Destination { channel, to } => json!({"channel": channel, "to": to}),
        };
        doc["notify"] = Value::Array(
            v.iter()
                .map(|(after, ch)| json!({"after": after, "channels": ch.iter().map(item).collect::<Vec<_>>()}))
                .collect(),
        );
        // 22.8: the alert format is 2 when an item is a destination.
        let format =
            if v.iter().flat_map(|(_, c)| c).any(|i| matches!(i, NotifyItemSpec::Destination { .. })) { 2 } else { 1 };
        doc["format_version"] = json!(format);
    }
    if let Some(v) = &p.steps {
        doc["x_steps"] = json!(v);
    }
    if let Some(v) = &p.queries {
        doc["x_queries"] = json!(v);
    }
    if let Some(v) = &p.message {
        doc["message"] = json!(v);
    }
    if let Some(v) = &p.series_line {
        doc["series_line"] = json!(v);
    }
}

/// The stored alert of a document: one `table` query for each ref of `x_queries`, then the Threshold `B` of `A`,
/// or for several queries a Math `D` of their sum and the Threshold `E` of `D`.
fn read_alert(doc: &Value) -> (Alert, Etag) {
    let mut d = doc.clone();
    let refs: Vec<String> = serde_json::from_value(d["x_queries"].clone()).unwrap();
    let steps: Vec<(String, String, Vec<f64>)> = serde_json::from_value(d["x_steps"].clone()).unwrap();
    let steps: Vec<Value> =
        steps.iter().map(|(s, is, values)| json!({"severity": s, "is": is, "values": values})).collect();
    let o = d.as_object_mut().unwrap();
    o.remove("x_queries");
    o.remove("x_steps");
    let queries: Vec<Value> = refs
        .iter()
        .map(|r| {
            json!({"ref": r, "source": "logs", "format": "table", "sql": ["SELECT host, v FROM t"],
                   "time_from": "now-5m", "min_interval": null, "max_data_points": 1})
        })
        .collect();
    let (expressions, cond) = if refs.len() == 1 {
        (vec![json!({"ref": "B", "kind": "threshold", "input": "A", "steps": steps})], "B")
    } else {
        let sum = refs.iter().map(|r| format!("${r}")).collect::<Vec<_>>().join(" + ");
        (
            vec![
                json!({"ref": "D", "kind": "math", "expression": sum}),
                json!({"ref": "E", "kind": "threshold", "input": "D", "steps": steps}),
            ],
            "E",
        )
    };
    o.insert("queries".into(), Value::Array(queries));
    o.insert("expressions".into(), Value::Array(expressions));
    o.insert("condition".into(), json!(cond));
    let bytes = serde_json::to_vec(&d).unwrap();
    let stored = read_stored_alert(&bytes, None).unwrap_or_else(|e| panic!("the alert of the vector: {e:?}"));
    (stored.alert.alert().clone(), *stored.alert.etag())
}

fn steps_of(alert: &Alert) -> Vec<Level> {
    match alert.condition_expression().map(|e| &e.body) {
        Some(ExpressionBody::Threshold { steps, .. }) => steps.clone(),
        _ => panic!("no Threshold"),
    }
}

fn code(text: &str) -> RunCode {
    *RunCode::ALL.iter().find(|c| c.as_str() == text).unwrap_or_else(|| panic!("run code {text}"))
}

fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Null => None,
        Value::String(s) if s == "nan" => Some(f64::NAN),
        Value::String(s) if s == "inf" => Some(f64::INFINITY),
        Value::String(s) if s == "-inf" => Some(f64::NEG_INFINITY),
        Value::Number(n) => n.as_f64(),
        other => panic!("value {other}"),
    }
}

/// The class of a run whose condition gets these input items: the checks of 23.20 and 24.6 of the expressions.
fn condition_outcome(alert: &Alert, items: Vec<NumbersItem>) -> Outcome {
    match condition(&items, &steps_of(alert)) {
        Ok(rows) if rows.is_empty() => Outcome::NoData(alert.condition.clone()),
        Ok(rows) => Outcome::Decided(rows),
        Err(c) => error_outcome(c, &alert.condition),
    }
}

fn host_items(values: &[(String, f64)]) -> Vec<NumbersItem> {
    values
        .iter()
        .map(|(h, v)| NumbersItem {
            labels: LabelSet::from_pairs([("host".to_owned(), h.clone())]).unwrap(),
            value: Some(*v),
        })
        .collect()
}

fn table_frame(values: &[f64]) -> Frame {
    let mut b = FrameBuilder::new(vec!["v".to_owned()], vec!["Float64".to_owned()]).unwrap();
    for v in values {
        b.push_row(&format!("[{v}]")).unwrap();
    }
    b.finish("q".to_owned(), FrameStats::default())
}

fn silence(s: &SilenceSpec) -> Silence {
    assert!(!s.name.is_empty());
    Silence {
        uid: s.uid.clone(),
        folder: s.folder.clone(),
        series_key: s.series.clone(),
        starts_at: at(&s.from),
        ends_at: at(&s.until),
        cancelled: false,
    }
}

// ------------------------------------------------------------------ the runner

struct Runner {
    h: Harness,
    doc: Value,
}

impl Runner {
    fn new(case_patch: Option<&Patch>) -> Runner {
        let mut doc = base_document();
        if let Some(p) = case_patch {
            patch(&mut doc, p);
        }
        let (alert, etag) = read_alert(&doc);
        Runner { h: Harness::new(alert, etag, KEYS), doc }
    }

    fn act(&mut self, id: &str, t: UtcMillis, a: &Action) {
        let actions = [
            a.run.is_some(),
            a.items.is_some(),
            a.error.is_some(),
            a.no_data.is_some(),
            a.answers.is_some(),
            a.dispatch.is_some(),
            a.silence.is_some(),
            a.version.is_some(),
            a.check.is_some(),
            a.block.is_some(),
        ];
        assert_eq!(actions.iter().filter(|x| **x).count(), 1, "{id}: one action in each event");
        assert!(a.commit.is_none() || a.run.is_some(), "{id}: commit is for a run");
        let alert = self.h.alert.clone();
        let outcome = if let Some(values) = &a.run {
            Some(condition_outcome(&alert, host_items(values)))
        } else if let Some(items) = &a.items {
            let items = items
                .iter()
                .map(|i| NumbersItem {
                    labels: LabelSet::from_pairs(i.labels.iter().map(|(k, v)| (k.clone(), v.clone()))).unwrap(),
                    value: number(&i.value),
                })
                .collect();
            Some(condition_outcome(&alert, items))
        } else if let Some((c, r)) = &a.error {
            Some(error_outcome(code(c), r))
        } else if let Some(r) = &a.no_data {
            Some(Outcome::NoData(r.clone()))
        } else if let Some(answers) = &a.answers {
            let frames: Vec<Option<Frame>> =
                answers.iter().map(|x| x.as_ref().and_then(|x| x.values.as_deref().map(table_frame))).collect();
            let mut list: Vec<Result<&Frame, RunCode>> = Vec::new();
            for (answer, frame) in answers.iter().zip(&frames) {
                match (answer, frame) {
                    (None, _) => break,
                    (Some(_), Some(f)) => list.push(Ok(f)),
                    (Some(x), None) => list.push(Err(code(x.code.as_deref().expect("a code or values")))),
                }
            }
            let budgets = Budgets { max_series: 1000, max_cells: 1_000_000 };
            Some(evaluate(&alert, &list, budgets, &mut || false).1)
        } else {
            None
        };
        if let Some(outcome) = outcome {
            if a.commit == Some(false) {
                // 24.1 rule 2: a run that loses the leadership before its commit writes nothing.
                let _ = self.h.run_writes(t, &outcome);
            } else {
                self.h.run(t, &outcome);
            }
            return;
        }
        if let Some(s) = &a.silence {
            self.h.silences.push(silence(s));
        } else if let Some(v) = &a.version {
            match v.kind.as_str() {
                "disable" => {
                    self.h.remove(t, LeaveReason::Disabled);
                    self.h.enabled = false;
                }
                "delete" => {
                    self.h.remove(t, LeaveReason::Deleted);
                    self.h.enabled = false;
                }
                "enable" => self.h.enabled = true,
                "save" => {
                    if let Some(p) = &v.alert {
                        patch(&mut self.doc, p);
                    }
                    let (alert, etag) = read_alert(&self.doc);
                    self.h.alert = alert;
                    self.h.etag = etag;
                }
                "move" => self.h.folder = v.folder.clone().expect("the folder of a move"),
                other => panic!("{id}: version {other}"),
            }
        } else if let Some(c) = &a.check {
            self.h.missing = c.missing_channels.iter().cloned().collect();
            self.h.check(t);
        } else if let Some(b) = &a.block {
            self.h.blocks.insert(b.name.clone(), b.lock.clone());
        }
    }
}

fn state_text(s: StateWord) -> String {
    match s {
        StateWord::Disabled => "Disabled".to_owned(),
        StateWord::Error(Some(l)) => format!("Error, {}", l.as_str()),
        StateWord::Error(None) => "Error".to_owned(),
        StateWord::Firing(l) => format!("Firing, {}", l.as_str()),
        StateWord::Ok => "OK".to_owned(),
    }
}

fn check_series(id: &str, h: &Harness, expected: &[ExpSeries]) {
    let mut rows = h.store.series.clone();
    rows.sort_by(|a, b| {
        (a.kind == IncidentKind::Error)
            .cmp(&(b.kind == IncidentKind::Error))
            .then_with(|| a.key.as_bytes().cmp(b.key.as_bytes()))
    });
    let got: Vec<String> = rows.iter().map(|r| format!("{} {}", r.key, r.state.as_str())).collect();
    let want: Vec<String> = expected.iter().map(|e| format!("{} {}", e.key, e.state)).collect();
    assert_eq!(got, want, "{id}: the series rows");
    for (r, e) in rows.iter().zip(expected) {
        if let Some(l) = &e.level {
            assert_eq!(r.level.as_str(), l, "{id}: the level of {}", e.key);
        }
        if let Some(s) = &e.since {
            assert_eq!(r.breach_since, at(s), "{id}: breach_since of {}", e.key);
        }
        if let Some(s) = &e.clear_since {
            assert_eq!(r.clear_since, Some(at(s)), "{id}: clear_since of {}", e.key);
        }
        if let Some(v) = e.value {
            assert_eq!(r.last_value, v, "{id}: last_value of {}", e.key);
        }
    }
}

fn check_incidents(id: &str, h: &Harness, from: usize, expected: &[ExpIncident]) {
    assert_eq!(h.store.incidents.len(), expected.len(), "{id}: the incidents");
    let new = &h.store.transitions[from..];
    for e in expected {
        let inc = h
            .store
            .incidents
            .iter()
            .find(|i| h.incident_name(i.id) == e.name)
            .unwrap_or_else(|| panic!("{id}: no incident {}", e.name));
        let state = if inc.closed_at.is_some() { "closed" } else { "open" };
        assert_eq!(state, e.state, "{id}: the state of {}", e.name);
        assert_eq!(inc.level.as_str(), e.level, "{id}: the level of {}", e.name);
        let mine: Vec<_> = new.iter().filter(|t| t.incident == inc.id).collect();
        let joins: Vec<String> =
            mine.iter().filter(|t| t.kind == TransitionKind::Join).map(|t| t.key.clone().unwrap()).collect();
        assert_eq!(joins, e.joins.clone().unwrap_or_default(), "{id}: the joins of {}", e.name);
        let leaves: Vec<(String, String)> = mine
            .iter()
            .filter(|t| t.kind == TransitionKind::Leave)
            .map(|t| (t.key.clone().unwrap(), t.detail.clone().unwrap()))
            .collect();
        assert_eq!(leaves, e.leaves.clone().unwrap_or_default(), "{id}: the leaves of {}", e.name);
        let change: Vec<&str> = mine
            .iter()
            .filter(|t| matches!(t.kind, TransitionKind::LevelRise | TransitionKind::LevelFall))
            .map(|t| t.kind.as_str())
            .collect();
        assert_eq!(change, e.change.as_deref().into_iter().collect::<Vec<_>>(), "{id}: the level change of {}", e.name);
        if let Some(kinds) = &e.transitions {
            let got: Vec<&str> = mine.iter().map(|t| t.kind.as_str()).collect();
            assert_eq!(got, *kinds, "{id}: the transitions of {}", e.name);
        }
    }
}

fn check_rows(id: &str, h: &Harness, touched: &[Touched], expected: &[ExpRow]) {
    let name = |t: &Touched| {
        (h.incident_name(t.row.incident), t.row.channel.clone(), t.row.dest.clone(), t.row.kind.as_str().to_owned())
    };
    let key = |e: &ExpRow| (e.incident.clone(), e.channel.clone(), e.dest.clone().unwrap_or_default(), e.kind.clone());
    let mut got: Vec<_> = touched.iter().map(|t| format!("{:?}", name(t))).collect();
    let mut want: Vec<_> = expected.iter().map(|e| format!("{:?}", key(e))).collect();
    got.sort();
    want.sort();
    assert_eq!(got, want, "{id}: the rows that the event made or changed");
    let first = steps_of(&h.alert).first().cloned();
    for e in expected {
        let t = touched.iter().find(|t| name(t) == key(e)).unwrap();
        let what = format!("{id}: the row {} {} {}", e.incident, e.channel, e.kind);
        assert_eq!(t.row.status.as_str(), e.status, "{what}: status");
        if let Some(s) = e.step {
            assert_eq!(t.row.step, s, "{what}: step");
        }
        if let Some(d) = &e.due {
            assert_eq!(t.row.due_at, at(d), "{what}: due_at");
        }
        assert_eq!(t.row.detail.as_deref(), e.detail.as_deref(), "{what}: detail");
        if let Some(w) = &e.word {
            assert_eq!(t.row.word.map(|w| w.as_str()), Some(w.as_str()), "{what}: word");
        }
        if let Some(l) = &e.level {
            assert_eq!(t.row.level.as_str(), l, "{what}: level");
        }
        if let Some(a) = e.attempts {
            assert_eq!(t.row.attempts, a, "{what}: attempts");
        }
        if let Some(f) = e.final_failure {
            assert_eq!(t.row.final_failure, f, "{what}: final_failure");
        }
        if let Some(to) = &e.sent_to {
            assert_eq!(h.sent_to.get(&t.row.id), Some(to), "{what}: the request goes to this id");
        }
        let needs_message = e.series.is_some() || e.reason.is_some() || e.closed_by.is_some() || e.steps.is_some();
        if !needs_message {
            continue;
        }
        let m = t.message.as_ref().unwrap_or_else(|| panic!("{what}: no message"));
        if let Some(series) = &e.series {
            let mut listed: Vec<Listed> = m.series.clone();
            message_order(&mut listed, first.as_ref(), t.row.kind == RowKind::Recovered);
            let got: Vec<ListedText> =
                listed.iter().map(|l| (l.key.clone(), l.value, level_text(l.level).map(str::to_owned))).collect();
            assert_eq!(got, *series, "{what}: the series of the message");
        }
        if let Some(r) = &e.reason {
            assert_eq!(m.reason.as_deref(), Some(r.as_str()), "{what}: reason");
        }
        if let Some(c) = &e.closed_by {
            assert_eq!(m.closed_by.map(|c| c.as_str()), Some(c.as_str()), "{what}: closed");
        }
        if let Some(n) = e.steps {
            assert_eq!(m.steps, n, "{what}: steps");
        }
    }
}

fn check_record(id: &str, h: &Harness, expected: Option<&ExpRecord>) {
    let Some(e) = expected else {
        assert!(h.store.run.is_none(), "{id}: the alert has a run record");
        return;
    };
    let r = h.store.run.as_ref().unwrap_or_else(|| panic!("{id}: no run record"));
    if let Some(c) = &e.class {
        assert_eq!(r.class.as_str(), c, "{id}: class");
    }
    if let Some(c) = &e.code {
        assert_eq!(r.code.as_deref(), Some(c.as_str()), "{id}: code");
    }
    if let Some(c) = &e.fault_ref {
        assert_eq!(r.fault_ref.as_deref(), Some(c.as_str()), "{id}: ref");
    }
    if let Some(c) = &e.effect {
        assert_eq!(r.effect.as_str(), c, "{id}: effect");
    }
    if let Some(c) = &e.reason {
        assert_eq!(r.reason.as_deref(), Some(c.as_str()), "{id}: reason");
    }
    if let Some(c) = &e.failing_since {
        assert_eq!(r.failing_since, Some(at(c)), "{id}: failing_since");
    }
    if let Some(c) = &e.line {
        let run_code = code(r.code.as_deref().unwrap());
        let place = RefPlace::of(&h.alert, r.fault_ref.as_deref());
        assert_eq!(line_text(run_code, place, r.fault_ref.as_deref()), *c, "{id}: line text");
    }
}

fn run_case(case: &Case) {
    let mut runner = Runner::new(case.alert.as_ref());
    runner.h.blocks = case.blocks.clone().unwrap_or_default();
    for s in case.silences.iter().flatten() {
        runner.h.silences.push(silence(s));
    }
    for s in case.sends.iter().flatten() {
        runner.h.fails.push(SendFail {
            incident: s.incident.clone(),
            channel: s.channel.clone(),
            kind: RowKind::parse(&s.kind).unwrap(),
            class: s.fail.clone(),
            retry: true,
        });
    }
    for (n, e) in case.events.iter().enumerate() {
        let id = format!("{} event {} at {}", case.id, n + 1, e.at);
        let expects = [
            e.series.is_some(),
            e.incidents.is_some(),
            e.rows.is_some(),
            e.record.is_some(),
            e.word.is_some(),
            e.values.is_some(),
        ];
        assert!(expects.iter().any(|x| *x), "{id}: no expected member");
        let t = at(&e.at);
        runner.h.dispatch(UtcMillis::from_millis(t.as_millis() - 1));
        let before = runner.h.store.rows.clone();
        let transitions = runner.h.store.transitions.len();
        let values = runner.h.store.values.len();
        runner.h.messages.clear();
        runner.act(&id, t, &e.event);
        runner.h.dispatch(t);
        runner.h.store.invariants(KEYS.max_series);
        let h = &runner.h;
        if let Some(s) = &e.series {
            check_series(&id, h, s);
        }
        if let Some(i) = &e.incidents {
            check_incidents(&id, h, transitions, i);
        }
        if let Some(r) = &e.rows {
            check_rows(&id, h, &h.touched(&before), r);
        }
        if let Some(r) = &e.record {
            check_record(&id, h, r.as_ref());
        }
        if let Some(w) = &e.word {
            assert_eq!(state_text(state_word(Some(h.enabled), &h.store.incidents)), *w, "{id}: state word");
        }
        if let Some(v) = e.values {
            assert_eq!(h.store.values.len() - values, v, "{id}: stored values");
        }
    }
}

#[test]
fn the_vectors_al_m_of_25_17() {
    let file: File = serde_json::from_str(VECTORS).expect("AL-M-state.json");
    for case in &file.cases {
        run_case(case);
    }
}

#[test]
fn each_vector_of_the_specification_has_a_case() {
    let start = SPEC.find("### 25.17 Conformance vectors").unwrap();
    let end = SPEC.find("### 25.18 Scenarios").unwrap();
    let ids: Vec<&str> = SPEC[start..end].lines().filter_map(|l| l.strip_prefix("| AL-M")).map(|l| &l[..2]).collect();
    let file: File = serde_json::from_str(VECTORS).unwrap();
    let got: Vec<String> = file.cases.iter().map(|c| c.id.clone()).collect();
    let want: Vec<String> = ids.iter().map(|n| format!("AL-M{n}")).collect();
    assert_eq!(got, want);
    assert_eq!(want.len(), 49);
}

// ------------------------------------------------------------------ the scenario of 25.18

/// The scenario of 25.18: escalation in 3 escalation steps with a silence. Each run every 5 min gives the values of
/// the row above it in the table.
#[test]
fn the_scenario_of_25_18() {
    let p = Patch {
        every: Some("5m".into()),
        keep_firing_for: Some(Some("30m".into())),
        steps: Some(vec![
            ("warning".into(), "below".into(), vec![15.0]),
            ("critical".into(), "below".into(), vec![10.0]),
        ]),
        notify: Some(vec![
            ("0m".into(), vec!["ops-telegram".into()]),
            ("10m".into(), vec!["portal-oncall".into()]),
            ("30m".into(), vec!["mail-data".into()]),
        ]),
        ..Patch::default()
    };
    let mut r = Runner::new(Some(&p));
    let first = steps_of(&r.h.alert)[0].clone();
    let v =
        |pairs: &[(&str, f64)]| -> Vec<(String, f64)> { pairs.iter().map(|(h, x)| ((*h).to_owned(), *x)).collect() };
    let mut values = v(&[("ch-3", 11.2), ("ch-5", 13.0), ("ch-9", 20.0)]);
    let mut log: Vec<String> = Vec::new();
    let mut silence_from = None;
    // The events of the table, then each run of 5 min, until 14:30.
    let mut t = at("12:00");
    let end = at("14:30");
    let mut next_run = t;
    while t <= end {
        let before = r.h.store.rows.clone();
        r.h.messages.clear();
        if t == next_run {
            match hm(t).as_str() {
                "12:05" => values = v(&[("ch-3", 11.2), ("ch-5", 9.8), ("ch-7", 13.9), ("ch-9", 20.0)]),
                "13:40" => values = v(&[("ch-3", 16.0), ("ch-5", 15.0), ("ch-7", 17.0), ("ch-9", 20.0)]),
                _ => {}
            }
            let outcome = condition_outcome(&r.h.alert, host_items(&values));
            r.h.run(t, &outcome);
            next_run = UtcMillis::from_millis(t.as_millis() + 300_000);
        }
        if hm(t) == "12:15" {
            r.h.silences.push(Silence {
                uid: Some("v".into()),
                folder: None,
                series_key: None,
                starts_at: t,
                ends_at: at("13:00"),
                cancelled: false,
            });
            silence_from = Some(t);
        }
        r.h.dispatch(t);
        r.h.store.invariants(KEYS.max_series);
        for touched in r.h.touched(&before) {
            let row = &touched.row;
            let mut line = format!("{} {} {} {}", hm(t), row.channel, row.kind.as_str(), row.status.as_str());
            if let Some(d) = &row.detail {
                line.push_str(&format!(" {d}"));
            }
            if let Some(m) = &touched.message {
                let mut listed = m.series.clone();
                message_order(&mut listed, Some(&first), row.kind == RowKind::Recovered);
                let keys: Vec<&str> = listed.iter().map(|l| l.key.as_str()).collect();
                line.push_str(&format!(" [{}] {} {}", m.level.as_str(), m.word.as_str(), keys.join(" ")));
            }
            log.push(line);
        }
        if hm(t) == "12:00" {
            let inc = &r.h.store.incidents[0];
            assert_eq!(inc.level, Severity::Warning, "the incident opens at warning");
        }
        if hm(t) == "13:40" {
            let states: Vec<&str> = r.h.store.series.iter().map(|s| s.state.as_str()).collect();
            assert_eq!(states, ["clearing"; 3], "the three series are clearing since 13:40");
        }
        t = UtcMillis::from_millis(t.as_millis() + 30_000);
    }
    assert_eq!(silence_from, Some(at("12:15")));
    let want = [
        "12:00 ops-telegram opened pending",
        "12:00 portal-oncall opened pending",
        "12:00 mail-data opened pending",
        "12:00:30 ops-telegram opened sent [warning] FIRING host=ch-3 host=ch-5",
        "12:05 ops-telegram raised pending",
        "12:05:30 ops-telegram raised sent [critical] RAISED host=ch-5 host=ch-3 host=ch-7",
        "12:10:30 portal-oncall opened sent [critical] FIRING host=ch-5 host=ch-3 host=ch-7",
        "12:30:30 mail-data opened suppressed silenced",
        "13:05:30 ops-telegram repeat sent [critical] REPEAT host=ch-5 host=ch-3 host=ch-7",
        "13:10:30 portal-oncall repeat sent [critical] REPEAT host=ch-5 host=ch-3 host=ch-7",
        "14:05:30 ops-telegram repeat sent [critical] REPEAT host=ch-5 host=ch-3 host=ch-7",
        "14:10 ops-telegram recovered pending",
        "14:10 portal-oncall recovered pending",
        "14:10:30 ops-telegram recovered sent [critical] RECOVERED host=ch-3 host=ch-5 host=ch-7",
        "14:10:30 portal-oncall recovered sent [critical] RECOVERED host=ch-3 host=ch-5 host=ch-7",
    ];
    let mut got = log.clone();
    let mut sorted_want: Vec<String> = want.iter().map(|s| (*s).to_owned()).collect();
    got.sort();
    sorted_want.sort();
    assert_eq!(got, sorted_want, "{log:#?}");
    let inc = &r.h.store.incidents[0];
    assert_eq!(hm(inc.closed_at.unwrap()), "14:10", "the incident closes at 14:10");
    assert_eq!(r.h.store.incidents.len(), 1);
    // 12:00:30: `host=ch-3` (distance 3.8), then `host=ch-5` (2).
    assert!((distance(&first, 11.2) - 3.8).abs() < 1e-9 && distance(&first, 13.0) == 2.0);
}

// ------------------------------------------------------------------ the rules that the vectors do not show

fn decided(h: &Harness, values: &[(&str, f64)]) -> Outcome {
    let v: Vec<(String, f64)> = values.iter().map(|(k, x)| ((*k).to_owned(), *x)).collect();
    condition_outcome(&h.alert, host_items(&v))
}

/// 25.5 rule 4, 25.15 rule 2: a series that joins and a series that leaves in one run keep the incident open,
/// whatever the byte order of their keys. The joins come before the leaves.
#[test]
fn a_join_and_a_leave_in_one_run_keep_the_incident_open() {
    let mut r = Runner::new(None);
    r.h.run(at("12:00"), &decided(&r.h, &[("a", 31.0)]));
    r.h.dispatch(at("12:00:30"));
    let from = r.h.store.transitions.len();
    r.h.run(at("12:01"), &decided(&r.h, &[("a", 10.0), ("b", 31.0)]));
    r.h.store.invariants(KEYS.max_series);
    assert_eq!(r.h.store.incidents.len(), 1);
    assert!(r.h.store.incidents[0].closed_at.is_none());
    let kinds: Vec<(&str, Option<&str>)> =
        r.h.store.transitions[from..].iter().map(|t| (t.kind.as_str(), t.key.as_deref())).collect();
    assert_eq!(kinds, [("join", Some("host=b")), ("leave", Some("host=a"))]);
    assert!(r.h.store.rows.iter().all(|x| x.kind != RowKind::Recovered));
}

/// 25.2 rule 9 and 24.5 rule 7: a decided run that would pass the bound of the series rows is the run fault
/// `too_many_series` at the condition. It stores no value, and the series do not change.
#[test]
fn the_bound_of_the_series_rows_makes_an_error_run() {
    let p = Patch { keep_firing_for: Some(Some("1h".into())), ..Patch::default() };
    let mut r = Runner::new(Some(&p));
    r.h.keys.max_series = 1;
    for (i, key) in ["a", "b", "c", "d"].iter().enumerate() {
        let t = UtcMillis::from_millis(at("12:00").as_millis() + 60_000 * i as i64);
        r.h.run(t, &decided(&r.h, &[(key, 31.0)]));
    }
    assert_eq!(r.h.store.bound_count(), 4, "4 rows: the bound of 4 x 1");
    let values = r.h.store.values.len();
    r.h.run(at("12:04"), &decided(&r.h, &[("e", 31.0)]));
    r.h.store.invariants(1);
    let rec = r.h.store.run.as_ref().unwrap();
    assert_eq!(
        (rec.class, rec.code.as_deref(), rec.fault_ref.as_deref()),
        (RunClass::Error, Some("too_many_series"), Some("B"))
    );
    assert_eq!(rec.reason.as_deref(), Some("Condition B failed: too_many_series"));
    assert_eq!(r.h.store.values.len(), values, "a failed run stores no value");
    assert!(r.h.store.series.iter().all(|s| s.key != "host=e"));
    // `if_error` = `error`: the incident member `run` is in breach, and it fires at once.
    assert!(r.h.store.series.iter().any(|s| s.key == "run" && s.state.as_str() == "firing"));
    // A run below the bound is decided again.
    r.h.run(at("12:05"), &decided(&r.h, &[("a", 31.0)]));
    assert_eq!(r.h.store.run.as_ref().unwrap().class, RunClass::Decided);
}

/// 26.12 rule 5: the second transaction after a failed write gives the incident member `run` a breach, whatever
/// `if_error` says. No series changes.
#[test]
fn a_failed_write_gives_the_member_run_a_breach() {
    let p = Patch { if_error: Some("ok".into()), ..Patch::default() };
    let mut r = Runner::new(Some(&p));
    r.h.run(at("12:00"), &decided(&r.h, &[("a", 31.0)]));
    let series = r.h.store.series.clone();
    let snapshot = r.h.store.snapshot();
    let alert = r.h.alert.clone();
    let etag = r.h.etag;
    let run = Run {
        alert: &alert,
        etag: &etag,
        t: at("12:01"),
        duration_ms: 3,
        next_run_at: at("12:02"),
        instance: RowId([7; 16]),
    };
    let mut n = 1_u128 << 64;
    let mut ids = || {
        n += 1;
        RowId(n.to_be_bytes())
    };
    let writes = apply_failed_write(&snapshot, &run, &KEYS, &mut ids);
    r.h.store.apply(&writes);
    r.h.store.invariants(KEYS.max_series);
    let rec = r.h.store.run.as_ref().unwrap();
    assert_eq!(rec.class, RunClass::Error);
    assert_eq!((rec.code.as_deref(), rec.fault_ref.as_deref()), (Some("internal_error"), None));
    assert_eq!(rec.effect.as_str(), "error");
    assert_eq!(rec.reason.as_deref(), Some("The run failed: internal_error"));
    assert_eq!(rec.items, Some(1), "a failed run keeps the items of the last decided run");
    let firing: Vec<_> = r.h.store.series.iter().filter(|s| s.kind == IncidentKind::Firing).cloned().collect();
    assert_eq!(firing, series);
    let run_row = r.h.store.series.iter().find(|s| s.key == "run").unwrap();
    assert_eq!(run_row.failure.as_ref().unwrap().reason, "The run failed: internal_error");
    assert_eq!(r.h.store.incidents.len(), 2, "the error incident opens: fire_after is null");
}

/// 26.11 rule 12: a later check with the same etag and the same code writes nothing. A check with another code
/// writes again.
#[test]
fn a_check_with_the_same_etag_and_code_writes_nothing() {
    let p = Patch { notify: Some(vec![("0m".into(), vec!["chat".into(), "ops-pager".into()])]), ..Patch::default() };
    let mut r = Runner::new(Some(&p));
    r.h.missing.insert("ops-pager".into());
    assert!(!r.h.check(at("12:00")));
    let log = r.h.store.run_log.len();
    let snapshot = r.h.store.snapshot();
    let fault = CheckFault::Channel { name: "ops-pager".into() };
    let alert = r.h.alert.clone();
    let etag = r.h.etag;
    let check = Check { alert: &alert, etag: &etag, t: at("12:01"), fault: &fault, instance: RowId([7; 16]) };
    let mut ids = || RowId([9; 16]);
    assert!(apply_check_fault(&snapshot, &check, &KEYS, &mut ids).is_empty());
    let other = CheckFault::Every;
    let check = Check { fault: &other, ..check };
    let mut n = 1_u128 << 65;
    let mut ids = || {
        n += 1;
        RowId(n.to_be_bytes())
    };
    let writes = apply_check_fault(&snapshot, &check, &KEYS, &mut ids);
    r.h.store.apply(&writes);
    assert_eq!(r.h.store.run_log.len(), log + 1);
    let rec = r.h.store.run.as_ref().unwrap();
    assert_eq!(
        (rec.code.as_deref(), rec.reason.as_deref()),
        (Some("out_of_range"), Some("Not run: every is below alerting.min_interval"))
    );
    assert_eq!(rec.failing_since, Some(at("12:00")), "the first failed check after the last decided run");
}

/// 25.7 rule 3 and 25.14 rule 6: the level of the `error` incident comes from the version that the run used. An
/// edit of the levels changes it at the next run.
#[test]
fn an_edit_of_the_levels_changes_the_level_of_the_error_incident() {
    let mut r = Runner::new(None);
    r.h.run(at("12:00"), &error_outcome(RunCode::Timeout, "A"));
    assert_eq!(r.h.store.incidents[0].level, Severity::Critical);
    patch(&mut r.doc, &Patch { steps: Some(vec![("warning".into(), "above".into(), vec![20.0])]), ..Patch::default() });
    let (alert, etag) = read_alert(&r.doc);
    r.h.alert = alert;
    r.h.etag = etag;
    let from = r.h.store.transitions.len();
    r.h.run(at("12:01"), &error_outcome(RunCode::Timeout, "A"));
    assert_eq!(r.h.store.incidents[0].level, Severity::Warning);
    assert_eq!(r.h.store.transitions[from].kind, TransitionKind::LevelFall);
    let run_row = r.h.store.series.iter().find(|s| s.key == "run").unwrap();
    assert_eq!(run_row.level, Severity::Warning, "the row of run has the level of 25.7 rule 3");
}

/// 24.10: the counts, the items and the worst series of the run record. The worst series has the greatest distance,
/// then the first key in byte order.
#[test]
fn the_run_record_of_a_decided_run() {
    let p = Patch { fire_after: Some(Some("5m".into())), ..Patch::default() };
    let mut r = Runner::new(Some(&p));
    r.h.run(at("12:00"), &decided(&r.h, &[("a", 31.0), ("b", 61.0), ("c", 10.0), ("d", 61.0)]));
    let rec = r.h.store.run.clone().unwrap();
    assert_eq!((rec.items, rec.in_breach, rec.firing, rec.clearing), (Some(4), 3, 0, 0));
    let worst = rec.worst.unwrap();
    assert_eq!((worst.key.as_str(), worst.value, worst.level), ("host=b", 61.0, Some(Severity::Critical)));
    assert_eq!((rec.last_decided_at, rec.failing_since), (Some(at("12:00")), None));
    assert_eq!(r.h.store.values.len(), 4);
    assert_eq!(r.h.store.values.iter().find(|v| v.key == "host=c").unwrap().level, None);
    // A failed run keeps the items and the worst series, and sets `failing_since`.
    r.h.run(at("12:01"), &Outcome::NoData("A".into()));
    let after = r.h.store.run.clone().unwrap();
    assert_eq!((after.items, after.worst.map(|w| w.key)), (Some(4), Some("host=b".to_owned())));
    assert_eq!((after.class, after.failing_since), (RunClass::NoData, Some(at("12:01"))));
    // A run with all the items clear has the worst series with no level.
    r.h.run(at("12:02"), &decided(&r.h, &[("a", 1.0), ("b", 2.0)]));
    let rec = r.h.store.run.clone().unwrap();
    assert_eq!(rec.worst.map(|w| (w.key, w.level)), Some(("host=b".to_owned(), None)));
}

/// The table of 24.9 rule 8.
#[test]
fn the_distance_of_each_operator() {
    let l = |is: LevelIs, values: &[f64]| Level { severity: Severity::Warning, is, values: values.to_vec() };
    assert_eq!(distance(&l(LevelIs::Above, &[20.0]), 31.0), 11.0);
    assert_eq!(distance(&l(LevelIs::Below, &[15.0]), 13.0), 2.0);
    assert_eq!(distance(&l(LevelIs::Within, &[0.0, 100.0]), 30.0), 30.0);
    assert_eq!(distance(&l(LevelIs::Within, &[0.0, 100.0]), 90.0), 10.0);
    assert_eq!(distance(&l(LevelIs::Outside, &[10.0, 90.0]), 5.0), 5.0);
    assert_eq!(distance(&l(LevelIs::Outside, &[10.0, 90.0]), 95.0), 5.0);
    assert_eq!(distance(&l(LevelIs::Outside, &[10.0, 90.0]), 50.0), -40.0);
    assert_eq!(
        distance(&l(LevelIs::Above, &[0.0]), f64::MAX) + distance(&l(LevelIs::Above, &[0.0]), f64::MAX),
        f64::INFINITY
    );
}

/// 28.3 rule 8: `firing` before `clearing`, then the level from `critical`, then no value first, then the distance,
/// then the key. `RECOVERED` uses the key only.
#[test]
fn the_order_of_the_series_of_a_message() {
    let first = Level { severity: Severity::Warning, is: LevelIs::Above, values: vec![20.0] };
    let s = |key: &str, value: Option<f64>, level: Option<Severity>, firing: bool| Listed {
        key: key.into(),
        value,
        level,
        firing,
    };
    let mut list = vec![
        s("k=1", Some(25.0), Some(Severity::Warning), true),
        s("k=2", Some(5.0), None, false),
        s("k=3", Some(60.0), Some(Severity::Critical), true),
        s("k=4", Some(30.0), Some(Severity::Warning), true),
        s("k=5", None, Some(Severity::Warning), true),
        s("k=6", Some(30.0), Some(Severity::Warning), true),
        s("k=0", Some(9.0), None, false),
    ];
    message_order(&mut list, Some(&first), false);
    let keys: Vec<&str> = list.iter().map(|l| l.key.as_str()).collect();
    assert_eq!(keys, ["k=3", "k=5", "k=4", "k=6", "k=1", "k=0", "k=2"]);
    message_order(&mut list, Some(&first), true);
    let keys: Vec<&str> = list.iter().map(|l| l.key.as_str()).collect();
    assert_eq!(keys, ["k=0", "k=1", "k=2", "k=3", "k=4", "k=5", "k=6"]);
}

/// 25.13 rules 1 to 4: the window, the cancel and the scope of a silence.
#[test]
fn the_scope_and_the_window_of_a_silence() {
    let base = Silence {
        uid: Some("v".into()),
        folder: None,
        series_key: None,
        starts_at: at("12:00"),
        ends_at: at("13:00"),
        cancelled: false,
    };
    assert!(base.active_at(at("12:00")) && base.active_at(at("12:59:59")));
    assert!(!base.active_at(at("13:00")) && !base.active_at(at("11:59:59")));
    assert!(!Silence { cancelled: true, ..base.clone() }.active_at(at("12:30")));
    assert!(base.covers("v", "apps", IncidentKind::Error, "run") && base.covers("v", "apps", IncidentKind::Firing, ""));
    assert!(!base.covers("w", "apps", IncidentKind::Firing, "host=a"));
    let series = Silence { series_key: Some("".into()), ..base.clone() };
    assert!(series.covers("v", "apps", IncidentKind::Firing, ""));
    assert!(!series.covers("v", "apps", IncidentKind::Firing, "host=a"));
    assert!(!series.covers("v", "apps", IncidentKind::Error, "run"), "a series silence never covers run");
    let folder = Silence { uid: None, folder: Some("ops".into()), ..base };
    assert!(
        folder.covers("v", "ops", IncidentKind::Error, "run")
            && !folder.covers("v", "apps", IncidentKind::Error, "run")
    );
}

/// 25.16 rules 1 and 2.
#[test]
fn the_state_word_of_25_16() {
    let inc = |kind, level, open: bool| hune_core::alert::state::Incident {
        id: RowId([1; 16]),
        kind,
        level,
        opened_at: at("12:00"),
        closed_at: (!open).then(|| at("12:01")),
    };
    let f = inc(IncidentKind::Firing, Severity::Warning, true);
    let e = inc(IncidentKind::Error, Severity::Critical, true);
    let closed = inc(IncidentKind::Error, Severity::Critical, false);
    assert_eq!(state_word(Some(true), &[]), StateWord::Ok);
    assert_eq!(state_word(Some(true), std::slice::from_ref(&f)), StateWord::Firing(Severity::Warning));
    assert_eq!(state_word(Some(true), &[f.clone(), e.clone()]), StateWord::Error(Some(Severity::Critical)));
    assert_eq!(state_word(Some(false), &[f.clone(), e.clone()]), StateWord::Disabled);
    assert_eq!(state_word(None, std::slice::from_ref(&f)), StateWord::Error(None), "a class S fault has no level word");
    assert_eq!(state_word(None, &[e]), StateWord::Error(Some(Severity::Critical)));
    assert_eq!(state_word(Some(true), &[closed, f]), StateWord::Firing(Severity::Warning));
}

/// The faults of a check (25.14 rule 2) from the errors of the class C checks, and their reason texts (24.12).
#[test]
fn the_fault_of_each_class_c_error() {
    let r = Runner::new(Some(&Patch {
        notify: Some(vec![("0m".into(), vec!["chat".into()]), ("10m".into(), vec!["ops-pager".into()])]),
        ..Patch::default()
    }));
    let alert = &r.h.alert;
    let e = |pointer: &str, code: ErrorCode| ValidationError::new(pointer, code, "m");
    let of = |err: ValidationError| CheckFault::of(alert, "apps", &err).unwrap();
    let f = of(e("/notify/1/channels/0", ErrorCode::BadReference));
    assert_eq!(
        (f.code(), f.fault_ref(), f.reason()),
        ("bad_reference", None, "Not run: notify names ops-pager, which is not in hune.hcl".to_owned())
    );
    let f = of(e("/queries/0/source", ErrorCode::BadReference));
    assert_eq!(
        (f.fault_ref(), f.reason()),
        (Some("A"), "Not run: query A names the source logs, which is not in hune.hcl".to_owned())
    );
    let f = of(e("/queries/0/sql/0", ErrorCode::NotPermitted));
    assert_eq!(
        (f.code(), f.reason()),
        ("not_permitted", "Not run: the stored alert fails the check not_permitted".to_owned())
    );
    let f = of(e("", ErrorCode::BadReference));
    assert_eq!(f.reason(), "Not run: the folder apps does not exist");
    let f = of(e("/every", ErrorCode::OutOfRange));
    assert_eq!((f.code(), f.reason()), ("out_of_range", "Not run: every is below alerting.min_interval".to_owned()));
    assert!(CheckFault::of(alert, "apps", &e("/notify/7/channels/0", ErrorCode::BadReference)).is_none());
    assert!(CheckFault::of(alert, "apps", &e("/title", ErrorCode::BadFormat)).is_none());
    // The faults of a destination and of a template (22.5, 28.3 rule 28) take the row of the codes of K2 and K3.
    for (pointer, code) in [
        ("/notify/1/channels/0", ErrorCode::NotPermitted),
        ("/notify/1/channels/0/channel", ErrorCode::NotPermitted),
        ("/notify/1/channels/0/to", ErrorCode::BadFormat),
        ("/message", ErrorCode::OutOfRange),
        ("/series_line", ErrorCode::OutOfRange),
    ] {
        let f = of(e(pointer, code));
        assert_eq!(
            (f.code(), f.fault_ref(), f.reason()),
            (code.as_str(), None, format!("Not run: the stored alert fails the check {}", code.as_str())),
            "{pointer}"
        );
    }
}

/// 22.5 rules 4 and 5: a stored alert whose destination or template breaks a class C rule does not run. The `error`
/// incident opens, as for a channel that the file lacks.
#[test]
fn a_destination_or_a_template_that_breaks_a_class_c_rule_opens_the_error_incident() {
    let dest = |channel: &str, to: &str| NotifyItemSpec::Destination { channel: channel.into(), to: to.into() };
    let cases = [
        // A destination on a fixed channel.
        (vec![dest("chat", "111")], BTreeMap::new(), "not_permitted"),
        // A text item that names a bot.
        (vec!["chat-bot".into()], BTreeMap::from([("chat-bot".to_owned(), None)]), "not_permitted"),
        // A destination on a block with a lock.
        (
            vec![dest("chat-bot", "111")],
            BTreeMap::from([("chat-bot".to_owned(), Some("999".to_owned()))]),
            "not_permitted",
        ),
    ];
    for (items, blocks, code) in cases {
        let patch = Patch { notify: Some(vec![("0m".into(), items)]), ..Patch::default() };
        let mut r = Runner::new(Some(&patch));
        r.h.blocks = blocks;
        assert!(!r.h.check(at("12:00")), "{code}: the check fails");
        let run = r.h.store.run.clone().expect("a run record");
        assert_eq!((run.class.as_str(), run.code.as_deref()), ("not_run", Some(code)));
        assert!(r.h.store.incidents.iter().any(|i| i.kind == IncidentKind::Error && i.closed_at.is_none()));
    }
    // A template that can be too long for a Telegram bot (4,096 units): `{{max_key}}` has 512 units.
    let patch = Patch {
        notify: Some(vec![("0m".into(), vec![dest("chat-bot", "111")])]),
        message: Some(["{{max_key}}"; 9].join(" ")),
        ..Patch::default()
    };
    let mut r = Runner::new(Some(&patch));
    r.h.blocks = BTreeMap::from([("chat-bot".to_owned(), None)]);
    assert!(!r.h.check(at("12:00")));
    let run = r.h.store.run.clone().expect("a run record");
    assert_eq!((run.class.as_str(), run.code.as_deref()), ("not_run", Some("out_of_range")));
    // The same alert with a short Message passes.
    let patch = Patch { message: Some("{{title}}".into()), ..patch };
    let mut r = Runner::new(Some(&patch));
    r.h.blocks = BTreeMap::from([("chat-bot".to_owned(), None)]);
    assert!(r.h.check(at("12:00")));
}

/// 24.8: `keep_state` on an alert with no state counts as `error`, and its run record has the effect `error`.
/// A run of the class `no_data` takes `if_no_data`, not `if_error`.
#[test]
fn keep_state_with_no_state_and_the_option_of_each_class() {
    let p = Patch { if_no_data: Some("keep_state".into()), if_error: Some("ok".into()), ..Patch::default() };
    let mut r = Runner::new(Some(&p));
    r.h.run(at("12:00"), &Outcome::NoData("A".into()));
    let rec = r.h.store.run.clone().unwrap();
    assert_eq!((rec.class, rec.effect.as_str(), rec.last_decided_at), (RunClass::NoData, "error", None));
    assert!(r.h.store.series.iter().any(|s| s.key == "run"));
    r.h.run(at("12:01"), &decided(&r.h, &[("a", 1.0)]));
    r.h.run(at("12:02"), &Outcome::NoData("A".into()));
    assert_eq!(r.h.store.run.clone().unwrap().effect.as_str(), "keep_state");
    r.h.run(at("12:03"), &error_outcome(RunCode::Timeout, "A"));
    assert_eq!(r.h.store.run.clone().unwrap().effect.as_str(), "ok");
}

/// 25.12 rule 4 and 26.13 rule 7: a pair whose `opened` row failed gets a `repeat` row with the word of the
/// incident, and a final failure sets `final_failure`.
#[test]
fn a_repeat_after_a_failed_opened_row_has_the_word_of_the_incident() {
    let mut r = Runner::new(None);
    r.h.fails.push(SendFail {
        incident: "F1".into(),
        channel: "chat".into(),
        kind: RowKind::Opened,
        class: "status".into(),
        retry: false,
    });
    r.h.run(at("12:00"), &decided(&r.h, &[("a", 31.0)]));
    r.h.dispatch(at("12:00:30"));
    let opened = r.h.store.rows[0].clone();
    assert_eq!((opened.status, opened.attempts, opened.final_failure), (RowStatus::Failed, 1, true));
    assert_eq!(opened.detail.as_deref(), Some("status"));
    r.h.dispatch(at("13:00:30"));
    r.h.store.invariants(KEYS.max_series);
    let repeat = r.h.store.rows.iter().find(|x| x.kind == RowKind::Repeat).unwrap();
    assert_eq!((repeat.status, repeat.word.map(|w| w.as_str())), (RowStatus::Sent, Some("FIRING")));
    assert_eq!((repeat.seq, repeat.due_at), (1, at("13:00:30")));
}

/// `ConditionItem` comes from the expressions (23.20). The worst series of an empty list is `None`.
#[test]
fn the_worst_series_of_no_item() {
    let items: Vec<ConditionItem> = Vec::new();
    assert!(hune_core::alert::state::worst_series(&items, None).is_none());
}

/// 25.8 rule 7 and 25.5 rule 6: an `opened` row that waits for a retry makes its pair reached. The close keeps
/// the row, with its attempts, and makes a `recovered` row for the pair.
#[test]
fn a_row_in_retry_makes_its_pair_reached() {
    let mut r = Runner::new(None);
    r.h.fails.push(SendFail {
        incident: "F1".into(),
        channel: "chat".into(),
        kind: RowKind::Opened,
        class: "connect".into(),
        retry: true,
    });
    r.h.run(at("12:00"), &decided(&r.h, &[("a", 31.0)]));
    r.h.dispatch(at("12:00:59"));
    let opened = r.h.store.rows[0].clone();
    assert_eq!((opened.status, opened.attempts, opened.due_at), (RowStatus::Pending, 2, at("12:01:10")));
    r.h.run(at("12:01"), &decided(&r.h, &[("a", 10.0)]));
    r.h.store.invariants(KEYS.max_series);
    let opened = r.h.store.rows[0].clone();
    assert_eq!((opened.status, opened.attempts), (RowStatus::Pending, 2), "the close keeps a row in retry");
    let recovered = r.h.store.rows.iter().find(|x| x.kind == RowKind::Recovered).expect("a recovered row");
    assert_eq!((recovered.seq, recovered.due_at), (1, at("12:01:30")));
    // Rule h of 25.9: the recovered row waits while the opened row is in retry. The opened row ends after its
    // sixth attempt, at 12:09:10, and the recovered row then goes: the pair has no sent row.
    r.h.dispatch(at("12:30"));
    let recovered = r.h.store.rows.iter().find(|x| x.kind == RowKind::Recovered).unwrap();
    assert_eq!((recovered.status, recovered.detail.as_deref()), (RowStatus::Suppressed, Some("never_opened")));
    assert_eq!(recovered.finished_at, Some(at("12:09:10")));
}

/// 28.3 rule 31 and 28.9: a rendered text above the limit ends the row `failed` with the class `text_too_long`, 0
/// attempts and `final_failure` = `true`. The pair is reached, as for `unknown_channel`, so it gets its `repeat` row.
#[test]
fn a_text_above_the_limit_ends_the_row_with_the_class_text_too_long() {
    use hune_core::alert::state::text_too_long;
    let mut r = Runner::new(None);
    r.h.run(at("12:00"), &decided(&r.h, &[("a", 31.0)]));
    let row = r.h.store.rows[0].clone();
    let mut n = 1000u128;
    let mut ids = || {
        n += 1;
        hune_core::alert::state::RowId(n.to_be_bytes())
    };
    let writes = text_too_long(&row, at("12:00:30"), &mut ids);
    r.h.store.apply(&writes);
    let ended = r.h.store.rows[0].clone();
    assert_eq!((ended.status, ended.detail.as_deref()), (RowStatus::Failed, Some("text_too_long")));
    assert_eq!((ended.attempts, ended.final_failure, ended.finished_at), (0, true, Some(at("12:00:30"))));
    assert_eq!(r.h.store.pairs[0].repeat_from, Some(at("12:00:30")));
    r.h.store.invariants(KEYS.max_series);
}

/// 25.13 rule 5: a row of an `error` incident is `suppressed` when an active `uid` or `folder` silence covers the
/// alert. A `series` silence never covers the incident member `run` (rule 4).
#[test]
fn a_silence_of_the_alert_suppresses_a_row_of_the_error_incident() {
    let cases = [
        (Some("v"), None, Some("host=a"), RowStatus::Sent, None),
        (Some("v"), None, None, RowStatus::Suppressed, Some("silenced")),
        (None, Some("apps"), None, RowStatus::Suppressed, Some("silenced")),
        (None, Some("ops"), None, RowStatus::Sent, None),
    ];
    for (uid, folder, series, status, detail) in cases {
        let mut r = Runner::new(None);
        r.h.silences.push(Silence {
            uid: uid.map(str::to_owned),
            folder: folder.map(str::to_owned),
            series_key: series.map(str::to_owned),
            starts_at: at("12:00"),
            ends_at: at("13:00"),
            cancelled: false,
        });
        r.h.run(at("12:00"), &error_outcome(RunCode::Timeout, "A"));
        r.h.dispatch(at("12:00:30"));
        r.h.store.invariants(KEYS.max_series);
        let opened = &r.h.store.rows[0];
        assert_eq!((opened.status, opened.detail.as_deref()), (status, detail), "{uid:?} {folder:?} {series:?}");
        let pair = &r.h.store.pairs[0];
        assert_eq!(pair.repeat_from, Some(at("12:00:30")), "a suppressed row sets repeat_from");
    }
}
