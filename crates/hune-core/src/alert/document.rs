// SPDX-License-Identifier: MIT OR Apache-2.0
//! The alert document of the alert formats 1 and 2 (22.1, 22.2, 22.8): the typed model, the canonical writer (22.7) and the etag.
//!
//! Only the validation of [`super::validate`] makes a [`CanonicalAlert`]. The rest of the code reads the typed
//! [`Alert`]. Each type has the members of its table, in table order, which is the canonical order.

use super::math::MathTree;
use crate::document::canonical::{self, Out};
use crate::document::{QueryData, TextEnum, text_enum};
use crate::etag::Etag;
use crate::ids::Uid;

/// The highest alert format that this binary reads and writes (22.8). It does not follow the format of a dashboard.
/// The writer gives the lowest format that holds the document: 2 when an item of `notify` is a destination, else 1.
pub const ALERT_FORMAT_VERSION: u32 = 2;

/// The alert format of a document that holds no destination (22.8 rule 3).
pub const ALERT_FORMAT_1: u32 = 1;

text_enum! {
    /// The members `if_no_data` and `if_error` (24.7). No value is preselected.
    pub enum FailureOption { Error => "error", Firing => "firing", Ok => "ok", KeepState => "keep_state" }
}
text_enum! {
    /// The member `function` of a Reduce and of a Resample (23.14): the names of `reduce.calc` (4.26).
    pub enum ReduceFunction {
        Last => "last", Mean => "mean", Min => "min", Max => "max", Total => "total", Count => "count"
    }
}
text_enum! {
    /// The member `mode` of a Reduce (23.14). No value has a default.
    pub enum ReduceMode { Strict => "strict", DropNonNumeric => "drop_non_numeric" }
}
text_enum! {
    /// The severities of Hune, from the lowest to the highest (21.6, 23.19). The order of the values is this order.
    pub enum Severity { Info => "info", Warning => "warning", Critical => "critical" }
}
text_enum! {
    /// The member `is` of a level of the Threshold (23.19). The bounds are strict.
    pub enum LevelIs { Above => "above", Below => "below", Within => "within", Outside => "outside" }
}
text_enum! {
    /// The member `kind` of an expression (23.13).
    pub enum ExpressionKind { Reduce => "reduce", Math => "math", Resample => "resample", Threshold => "threshold" }
}

impl Severity {
    /// The rank of the severity: 0 for `info`, 2 for `critical`.
    pub fn rank(self) -> u8 {
        match self {
            Severity::Info => 0,
            Severity::Warning => 1,
            Severity::Critical => 2,
        }
    }
}

/// A duration of an alert: its text as the document holds it, and its value in milliseconds. The canonical form
/// writes the text, so `60s` and `1m` stay two texts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DurationText {
    text: String,
    ms: u64,
}

impl DurationText {
    pub(crate) fn new(text: String, ms: u64) -> DurationText {
        DurationText { text, ms }
    }

    /// Reads a duration of 4.4, for example the `window` of a Resample of a test vector. `None` for a text outside
    /// the grammar. The function checks no range: the checks at save of each member do.
    pub fn parse(text: &str) -> Option<DurationText> {
        crate::document::parse_duration_ms(text).map(|ms| DurationText { text: text.to_owned(), ms })
    }

    /// The text of the document, for example `5m`.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The value in milliseconds. The text `0m` of an escalation step 1 gives 0 (22.2).
    pub fn ms(&self) -> u64 {
        self.ms
    }
}

/// One level of the Threshold: an item of `steps` (23.19).
#[derive(Debug, Clone, PartialEq)]
pub struct Level {
    /// The severity of the level.
    pub severity: Severity,
    /// The operator. All the levels of a valid Threshold have the operator of the first level (C3).
    pub is: LevelIs,
    /// One finite number for `above` and `below`. Two for `within` and `outside`, the first lower than the second.
    pub values: Vec<f64>,
}

/// The members of an expression after `ref` and `kind`, for each kind of 23.13.
#[derive(Debug, Clone, PartialEq)]
pub enum ExpressionBody {
    /// A Reduce (23.14): a `series` ref to a `numbers` ref.
    Reduce {
        /// An earlier ref of the type `series`.
        input: String,
        /// The function.
        function: ReduceFunction,
        /// The mode.
        mode: ReduceMode,
    },
    /// A Math expression (23.15 to 23.17).
    Math {
        /// The text of the member `expression`.
        expression: String,
        /// The tree of the text and its `$REF`.
        tree: MathTree,
    },
    /// A Resample (23.18): a `series` ref to a `series` ref.
    Resample {
        /// An earlier ref of the type `series`.
        input: String,
        /// The window: 1s to 1d.
        window: DurationText,
        /// A function of Reduce. The mode is `strict`.
        function: ReduceFunction,
    },
    /// The Threshold (23.19): a `numbers` ref to a `numbers` ref with a level for each item.
    Threshold {
        /// An earlier ref of the type `numbers`.
        input: String,
        /// 1 to 3 levels, from the lowest severity to the highest.
        steps: Vec<Level>,
    },
}

impl ExpressionBody {
    /// The kind of the expression.
    pub fn kind(&self) -> ExpressionKind {
        match self {
            ExpressionBody::Reduce { .. } => ExpressionKind::Reduce,
            ExpressionBody::Math { .. } => ExpressionKind::Math,
            ExpressionBody::Resample { .. } => ExpressionKind::Resample,
            ExpressionBody::Threshold { .. } => ExpressionKind::Threshold,
        }
    }
}

/// One item of `expressions` (23.13).
#[derive(Debug, Clone, PartialEq)]
pub struct Expression {
    /// The ref (23.2). It is unique over the queries and the expressions.
    pub expr_ref: String,
    /// The members of the kind.
    pub body: ExpressionBody,
}

/// A destination: an object item of `channels` (22.2). It names a bot and the place where the bot sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destination {
    /// The name of a bot: a block `channel` of the configuration with no lock (28.1).
    pub channel: String,
    /// The id of the Discord channel or of the Telegram chat: `^-?[0-9]{1,20}$`. Never a public name.
    pub to: String,
    /// A text for readers, 1 to 100 characters. Hune never uses it to send.
    pub label: Option<String>,
}

/// One item of `channels` of an escalation step (22.2): a text, which names a fixed channel, or a destination of a
/// bot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotifyItem {
    /// A fixed channel, by its name.
    Channel(String),
    /// A destination of a bot. An alert with one such item has the format 2 (22.8).
    Destination(Destination),
}

impl NotifyItem {
    /// The channel name of the item: the fixed channel, or the bot.
    pub fn channel(&self) -> &str {
        match self {
            NotifyItem::Channel(name) => name,
            NotifyItem::Destination(d) => &d.channel,
        }
    }

    /// `to` of a destination, or `None` for a text item. The pair of an incident holds it as `dest` (26.3b).
    pub fn to(&self) -> Option<&str> {
        match self {
            NotifyItem::Channel(_) => None,
            NotifyItem::Destination(d) => Some(&d.to),
        }
    }

    /// `label` of a destination, or `None`.
    pub fn label(&self) -> Option<&str> {
        match self {
            NotifyItem::Channel(_) => None,
            NotifyItem::Destination(d) => d.label.as_deref(),
        }
    }
}

/// One escalation step: an item of `notify` (22.2, 25.8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotifyStep {
    /// `0m` for the escalation step 1. A duration from 1m to 7d for the next steps, later than the step before.
    pub after: DurationText,
    /// 1 to 8 items. A fixed channel is in one step only, one time. A destination (channel and `to`) occurs one time
    /// in the alert (22.2 rules 3 and 4).
    pub channels: Vec<NotifyItem>,
}

/// A valid alert document of the alert format 1 or 2 (22.2). The members are in canonical order.
#[derive(Debug, Clone, PartialEq)]
pub struct Alert {
    /// The uid. It equals the location of the alert (22.9).
    pub uid: Uid,
    /// 1 to 128 characters.
    pub title: String,
    /// `true`: the leader runs the alert (22.18).
    pub enabled: bool,
    /// A unit of 4.20.
    pub unit: String,
    /// The interval of the runs: 1s to 7d. Class C: at least `alerting.min_interval`.
    pub every: DurationText,
    /// 1 to 8 queries: the panel query object with the profile "alert" (23.3). `max_data_points` and `time_from` are
    /// always present, `hide` is `false`, and there is no lookup and no extra query.
    pub queries: Vec<QueryData>,
    /// 1 to 16 expressions. One of them is the Threshold.
    pub expressions: Vec<Expression>,
    /// The ref of the one Threshold (23.20).
    pub condition: String,
    /// `None`: fire at the first breach. Else 1s to 7d (25.2).
    pub fire_after: Option<DurationText>,
    /// `None`: no grace. Else 1s to 7d (25.2).
    pub keep_firing_for: Option<DurationText>,
    /// The failure option of a run with no data (24.7).
    pub if_no_data: FailureOption,
    /// The failure option of a run with an error (24.7).
    pub if_error: FailureOption,
    /// 1 to 4 escalation steps.
    pub notify: Vec<NotifyStep>,
    /// The Message of the alert (22.2, 28.3): 1 to [`MAX_TEMPLATE_CHARS`] characters, or `None`.
    pub message: Option<String>,
    /// The line of each series (22.2, 28.3): 1 to [`MAX_SERIES_LINE_CHARS`] characters, or `None`.
    pub series_line: Option<String>,
}

impl Alert {
    /// The Threshold of the alert: the expression that `condition` names.
    pub fn condition_expression(&self) -> Option<&Expression> {
        self.expressions.iter().find(|e| e.expr_ref == self.condition)
    }

    /// The source ids of the queries, in array order, each one time. The access questions of 27.7 read them.
    pub fn sources(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for q in &self.queries {
            if !out.contains(&q.source.as_str()) {
                out.push(q.source.as_str());
            }
        }
        out
    }

    /// The channel name of each item of `notify`, in document order. A fixed channel occurs one time in a valid alert
    /// (22.2 rule 3). A bot occurs once for each of its destinations, so a name can repeat.
    pub fn channels(&self) -> impl Iterator<Item = &str> {
        self.notify.iter().flat_map(|s| s.channels.iter().map(NotifyItem::channel))
    }

    /// The items of `notify`, in document order.
    pub fn items(&self) -> impl Iterator<Item = &NotifyItem> {
        self.notify.iter().flat_map(|s| s.channels.iter())
    }

    /// The alert format that the writer gives (22.8 rule 3): 2 if and only if an item of `notify` is a destination,
    /// else 1.
    pub fn format_version(&self) -> u32 {
        if self.items().any(|i| matches!(i, NotifyItem::Destination(_))) {
            ALERT_FORMAT_VERSION
        } else {
            ALERT_FORMAT_1
        }
    }
}

/// A valid alert: the canonical bytes, the etag, the uid, the title and the typed alert. Only the validation of
/// [`super::validate`] makes it. The store wraps it as a `CanonicalDocument` of the kind `alert` (22.14).
#[derive(Debug, Clone, PartialEq)]
pub struct CanonicalAlert {
    bytes: Vec<u8>,
    etag: Etag,
    alert: Alert,
}

impl CanonicalAlert {
    pub(crate) fn new(bytes: Vec<u8>, alert: Alert) -> CanonicalAlert {
        let etag = Etag::of(&bytes);
        CanonicalAlert { bytes, etag, alert }
    }

    /// The canonical bytes (22.7).
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The SHA-256 of the canonical bytes (22.7, 4.39).
    pub fn etag(&self) -> &Etag {
        &self.etag
    }

    /// The member `uid`.
    pub fn uid(&self) -> &Uid {
        &self.alert.uid
    }

    /// The member `title`.
    pub fn title(&self) -> &str {
        &self.alert.title
    }

    /// The typed alert.
    pub fn alert(&self) -> &Alert {
        &self.alert
    }

    /// The format version of the canonical bytes: 2 when an item of `notify` is a destination, else 1 (22.8 rule 3).
    pub fn format_version(&self) -> u32 {
        self.alert.format_version()
    }
}

/// A stored alert that the reader chain read (22.8): the alert and the format of the stored bytes.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredAlert {
    /// The alert. Its canonical bytes are in the lowest format that holds it.
    pub alert: CanonicalAlert,
    /// The format version of the stored bytes: 1 or 2. The chain has no step, because format 1 is a subset of
    /// format 2 (22.8 rule 7).
    pub format: u32,
}

// ------------------------------------------------------------------ the canonical writer (22.7)

fn s(v: &str) -> Out {
    Out::Str(v.to_owned())
}

fn e<T: TextEnum>(v: T) -> Out {
    Out::Str(v.as_str().to_owned())
}

fn texts(items: &[String]) -> Out {
    Out::Arr(items.iter().map(|v| s(v)).collect())
}

fn duration(v: Option<&DurationText>) -> Out {
    v.map_or(Out::Null, |d| s(d.text()))
}

/// The members of an alert query in the order of 23.3. The writer leaves out `instant` when it is `false` and
/// `time_shift` when it is absent, and it writes each other member, `"min_interval": null` included (22.7 rule 3).
fn query(q: &QueryData) -> Out {
    let mut m = vec![
        ("ref", s(&q.query_ref)),
        ("source", s(q.source.as_str())),
        ("format", e(q.format)),
        ("sql", texts(&q.sql)),
    ];
    if q.instant {
        m.push(("instant", Out::Bool(true)));
    }
    m.push(("time_from", q.time_from.as_deref().map_or(Out::Null, s)));
    if let Some(shift) = &q.time_shift {
        m.push(("time_shift", s(shift)));
    }
    m.push(("min_interval", q.min_interval.as_deref().map_or(Out::Null, s)));
    m.push(("max_data_points", q.max_data_points.map_or(Out::Null, |v| Out::Int(i64::from(v)))));
    Out::Obj(m)
}

/// The members of an expression in the order of 23.13.
fn expression(x: &Expression) -> Out {
    let mut m = vec![("ref", s(&x.expr_ref)), ("kind", e(x.body.kind()))];
    match &x.body {
        ExpressionBody::Reduce { input, function, mode } => {
            m.extend([("input", s(input)), ("function", e(*function)), ("mode", e(*mode))]);
        }
        ExpressionBody::Math { expression, .. } => m.push(("expression", s(expression))),
        ExpressionBody::Resample { input, window, function } => {
            m.extend([("input", s(input)), ("window", s(window.text())), ("function", e(*function))]);
        }
        ExpressionBody::Threshold { input, steps } => {
            m.push(("input", s(input)));
            m.push(("steps", Out::Arr(steps.iter().map(level).collect())));
        }
    }
    Out::Obj(m)
}

fn level(l: &Level) -> Out {
    Out::Obj(vec![
        ("severity", e(l.severity)),
        ("is", e(l.is)),
        ("values", Out::Arr(l.values.iter().map(|v| Out::Num(*v)).collect())),
    ])
}

fn notify_item(i: &NotifyItem) -> Out {
    match i {
        NotifyItem::Channel(name) => s(name),
        NotifyItem::Destination(d) => {
            let mut m = vec![("channel", s(&d.channel)), ("to", s(&d.to))];
            if let Some(label) = &d.label {
                m.push(("label", s(label)));
            }
            Out::Obj(m)
        }
    }
}

fn notify_step(n: &NotifyStep) -> Out {
    Out::Obj(vec![("after", s(n.after.text())), ("channels", Out::Arr(n.channels.iter().map(notify_item).collect()))])
}

/// Converts an alert to the value that the writer of 4.38 writes, with the member order of 22.2.
pub(crate) fn alert_out(a: &Alert) -> Out {
    let mut members = vec![
        ("format_version", Out::Int(i64::from(a.format_version()))),
        ("uid", s(a.uid.as_str())),
        ("title", s(&a.title)),
        ("enabled", Out::Bool(a.enabled)),
        ("unit", s(&a.unit)),
        ("every", s(a.every.text())),
        ("queries", Out::Arr(a.queries.iter().map(query).collect())),
        ("expressions", Out::Arr(a.expressions.iter().map(expression).collect())),
        ("condition", s(&a.condition)),
        ("fire_after", duration(a.fire_after.as_ref())),
        ("keep_firing_for", duration(a.keep_firing_for.as_ref())),
        ("if_no_data", e(a.if_no_data)),
        ("if_error", e(a.if_error)),
        ("notify", Out::Arr(a.notify.iter().map(notify_step).collect())),
    ];
    if let Some(message) = &a.message {
        members.push(("message", s(message)));
    }
    if let Some(line) = &a.series_line {
        members.push(("series_line", s(line)));
    }
    Out::Obj(members)
}

/// The length of the canonical bytes of an alert, with no buffer (22.4, step 9).
pub(crate) fn canonical_length(out: &Out) -> usize {
    canonical::length(out)
}

/// The canonical bytes of an alert whose length [`canonical_length`] gives.
pub(crate) fn canonical_bytes(out: &Out, len: usize) -> Vec<u8> {
    canonical::write_sized(out, len)
}
