// SPDX-License-Identifier: MIT OR Apache-2.0
//! The text of a message (28.3 to 28.8, 28.10) and the delivery text of a row (28.9 rule 8).
//!
//! The functions are pure. The dispatcher gives the facts of the render ([`Message`]), the alert at the render, the
//! row and the keys of `alerting`. The result is the frozen text of the row: each attempt sends these bytes.
//!
//! | Type | Frozen text |
//! |---|---|
//! | `telegram` | The text of 28.3, with no escape, fitted to 4,096 units |
//! | `discord` | The text of 28.3, with the escape of 28.7 rule 4 on each data text, fitted to 2,000 units |
//! | `email` | The text of 28.3, with no escape and no fit. [`email_message`] gives the message of 28.8 |
//! | `portal` | The title of 28.4: form A or form B |
//! | `webhook` | The compact JSON body of 28.5 |
//!
//! An alert can set a Message and a Line (28.3 rules 20 to 31). [`render_text`] applies them for the types
//! `telegram`, `discord` and `email`. A text that is above the limit of its type is never cut: [`render_text`] gives
//! [`TooLong`], and the row ends `failed` with the class `text_too_long` (28.3 rule 31). [`message_text`] gives the
//! fixed text of 28.3 only. [`alert_test_text`] gives the text of a test of the alert editor (28.10 rule 6).
//!
//! A unit is a UTF-16 code unit (28.1).

use super::document::{Alert, ExpressionBody, Level, Severity};
use super::state::{IncidentKind, LeaveReason, Listed, Message, RowKind, RowStatus, Word, message_order};
use super::template::{Member, Part, Template, Variable, parse};
use crate::document::{TextEnum, number_text, string_text, text_enum};
use crate::kafka::frame::base64_encode;
use crate::time::UtcMillis;
use crate::units::value_text;

text_enum! {
    /// The type of a channel (28.1).
    pub enum ChannelType {
        Portal => "portal", Webhook => "webhook", Telegram => "telegram", Discord => "discord", Email => "email"
    }
}

/// The limit of a text of the type `telegram`, in units (28.1).
pub const TELEGRAM_LIMIT: usize = 4096;
/// The limit of a text of the type `discord`, in units (28.1).
pub const DISCORD_LIMIT: usize = 2000;
/// The limit of the title of the type `portal`, in units (28.4).
pub const PORTAL_LIMIT: usize = 128;
/// The value of the member `schema` of a body of the type `webhook` (28.5).
pub const WEBHOOK_SCHEMA: &str = "hune.alert.v1";
/// The characters that the type `discord` escapes in a data text (28.7 rule 4).
pub const DISCORD_SPECIAL: [char; 16] =
    ['\\', '*', '_', '~', '`', '|', '>', '<', '#', '-', '[', ']', '(', ')', '@', ':'];
/// The most bytes of UTF-8 in one encoded word of the subject (28.8 rule 6).
pub const SUBJECT_WORD_BYTES: usize = 39;

impl ChannelType {
    /// The limit of the text of the type in units (28.1). `None` for the types with `alerting.max_series_listed` as
    /// their only limit.
    pub fn limit(self) -> Option<usize> {
        match self {
            ChannelType::Telegram => Some(TELEGRAM_LIMIT),
            ChannelType::Discord => Some(DISCORD_LIMIT),
            ChannelType::Portal => Some(PORTAL_LIMIT),
            ChannelType::Webhook | ChannelType::Email => None,
        }
    }
}

/// The keys of the block `alerting` that a message reads (29.4).
#[derive(Debug, Clone, Copy)]
pub struct Keys<'a> {
    /// `alerting.public_url`, with no `/` at its end.
    pub public_url: &'a str,
    /// `alerting.max_series_listed`: 1 to 100.
    pub max_series_listed: u32,
}

/// The alert of a message, from its document at the render (28.3 rule 16).
#[derive(Debug, Clone, Copy)]
pub struct AlertFacts<'a> {
    /// The uid.
    pub uid: &'a str,
    /// The title of the current document, or of the newest version that holds a valid document. `None` with no such
    /// document: the first line is then `[<level>] <WORD> (<uid>)`.
    pub title: Option<&'a str>,
    /// The folder of the alert. `None` when Hune knows no folder of the alert.
    pub folder: Option<&'a str>,
    /// The unit of the alert (4.20).
    pub unit: &'a str,
    /// The level 1 of the condition, for the order of the series (28.3 rule 8).
    pub first_level: Option<&'a Level>,
}

/// The row of a message.
#[derive(Debug, Clone, Copy)]
pub struct RowFacts<'a> {
    /// The kind of the row (25.10).
    pub kind: RowKind,
    /// The id of the incident, in the text form of a UUID.
    pub incident: &'a str,
    /// The name of the channel.
    pub channel: &'a str,
    /// The time of the first attempt of the row: the line `at:` (25.10 rule 6).
    pub at: UtcMillis,
}

/// The length of a text in UTF-16 code units (28.1, 28.3 rule 12).
pub fn units(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// The escape of a data text of the type `discord` (28.7 rule 4): a backslash before each character of
/// [`DISCORD_SPECIAL`].
pub fn discord_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        if DISCORD_SPECIAL.contains(&c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The escape of a data text for a type (28.3 rule 13). The escape of `webhook` is the JSON string of its body, so a
/// text of this function has no escape for it.
fn escape(ty: ChannelType, s: &str) -> String {
    match ty {
        ChannelType::Discord => discord_escape(s),
        ChannelType::Telegram | ChannelType::Email | ChannelType::Portal | ChannelType::Webhook => s.to_owned(),
    }
}

/// The lines of the text of 28.3, before the fit.
struct Parts {
    /// The lines before the series lines. With a Message, the Message and the lines that stay (28.3 rule 24).
    head: Vec<String>,
    /// The line `<N> series:` of a `firing` incident. Absent with a Message (28.3 rule 24).
    count_line: Option<String>,
    /// The series lines that the message can list: at most `alerting.max_series_listed`, in the order of rule 8.
    lines: Vec<String>,
    /// `true` for a `firing` incident: the line `and <M> more` applies.
    firing: bool,
    /// `<N>`: the series that the message can list.
    n: usize,
    /// The line `link:`. Absent with a Message (28.3 rule 24).
    link: Option<String>,
}

impl Parts {
    fn more_line(&self, listed: usize) -> Option<String> {
        let more = self.n.saturating_sub(listed);
        (self.firing && more >= 1).then(|| format!("and {more} more"))
    }

    /// The units of the whole text with `listed` series lines, with the line ends.
    fn units(&self, listed: usize) -> usize {
        let mut count = 0usize;
        let mut total = 0usize;
        let mut add = |s: &str| {
            count += 1;
            total += units(s);
        };
        self.head.iter().for_each(|l| add(l));
        if let Some(l) = &self.count_line {
            add(l);
        }
        self.lines.iter().take(listed).for_each(|l| add(l));
        if let Some(l) = self.more_line(listed) {
            add(&l);
        }
        if let Some(l) = &self.link {
            add(l);
        }
        total + count.saturating_sub(1)
    }

    /// The rule of fit (28.3 rules 14 and 15): the largest count of series lines that keeps the text at the limit or
    /// below it. `None` when the text with no series line is above the limit: a Message can be that long, and Hune
    /// never cuts it (28.3 rule 31).
    fn fit(&self, limit: Option<usize>) -> Option<usize> {
        let cap = self.lines.len();
        match limit {
            None => Some(cap),
            Some(limit) => (0..=cap).rev().find(|&l| self.units(l) <= limit),
        }
    }

    fn text(&self, listed: usize) -> String {
        let mut lines: Vec<&str> = self.head.iter().map(String::as_str).collect();
        if let Some(l) = &self.count_line {
            lines.push(l);
        }
        lines.extend(self.lines.iter().take(listed).map(String::as_str));
        let more = self.more_line(listed);
        if let Some(l) = &more {
            lines.push(l);
        }
        if let Some(l) = &self.link {
            lines.push(l);
        }
        lines.join("\n")
    }
}

/// The first line of 28.3: `[<level>] <WORD> <title> (<uid>)`, or `[<level>] <WORD> (<uid>)` with no title. The title
/// and the uid are data texts.
fn first_line(ty: ChannelType, level: Severity, word: &str, title: Option<&str>, id: &str) -> String {
    match title {
        Some(t) => format!("[{}] {word} {} ({})", level.as_str(), escape(ty, t), escape(ty, id)),
        None => format!("[{}] {word} ({})", level.as_str(), escape(ty, id)),
    }
}

/// The series of a message in the order of 28.3 rule 8, from the series of the render.
fn ordered(alert: &AlertFacts<'_>, message: &Message) -> Vec<Listed> {
    let mut series = message.series.clone();
    message_order(&mut series, alert.first_level, message.word == Word::Recovered);
    series
}

/// The text of the key of a series (28.3 rule 9): the key, or `(no labels)` for the empty key. `(no labels)` is form
/// text.
fn key_text(ty: ChannelType, key: &str) -> String {
    if key.is_empty() { "(no labels)".to_owned() } else { escape(ty, key) }
}

/// The value text of a series (28.3 rule 10, 28.11): a data text, or `no value`, which is form text.
fn value_part(ty: ChannelType, unit: &str, value: Option<f64>) -> String {
    match value {
        Some(v) => escape(ty, &value_text(v, unit)),
        None => "no value".to_owned(),
    }
}

/// The variables of a template for one row (28.3 rule 23). The values of the data texts have the escape of the type
/// (rule 26).
struct Values<'a> {
    ty: ChannelType,
    alert: &'a AlertFacts<'a>,
    message: &'a Message,
    word: &'a str,
    at: UtcMillis,
    link: &'a str,
    count: usize,
    /// The first series of the list (rule 8).
    first: Option<&'a Listed>,
}

impl Values<'_> {
    /// The value text of a series: the text of 28.11, or `no value`.
    fn value(&self, series: &Listed) -> String {
        value_part(self.ty, self.alert.unit, series.value)
    }

    /// The text of a variable. `series` is the series of a Line, or `None` in a Message. A variable of a Line has no
    /// value in a Message: the check at save refuses it, so this case does not happen.
    fn get(&self, variable: &Variable<'_>, series: Option<&Listed>) -> String {
        let ty = self.ty;
        match (variable, series) {
            (Variable::Title, _) => self.alert.title.map_or_else(String::new, |t| escape(ty, t)),
            (Variable::Uid, _) => escape(ty, self.alert.uid),
            (Variable::Word, _) => self.word.to_owned(),
            (Variable::Step, _) => format!("{} of {}", self.message.step, self.message.steps),
            (Variable::Since, _) => self.message.opened_at.to_rfc3339(),
            (Variable::At, _) => self.at.to_rfc3339(),
            (Variable::Link, _) => self.link.to_owned(),
            (Variable::Count, _) => self.count.to_string(),
            (Variable::Max, _) => self.first.map_or_else(String::new, |s| self.value(s)),
            (Variable::MaxKey, _) => self.first.map_or_else(String::new, |s| key_text(ty, &s.key)),
            (Variable::Level, None) => self.message.level.as_str().to_owned(),
            (Variable::Level, Some(s)) => s.level.map_or_else(String::new, |l| l.as_str().to_owned()),
            (Variable::Key, Some(s)) => key_text(ty, &s.key),
            (Variable::Value, Some(s)) => self.value(s),
            (Variable::Raw, Some(s)) => s.value.map_or_else(String::new, |v| escape(ty, &number_text(v))),
            (Variable::Unit, Some(_)) => escape(ty, self.alert.unit),
            (Variable::Label(name), Some(s)) => {
                labels_of(&s.key).into_iter().find(|(n, _)| n == name).map_or_else(String::new, |(_, v)| escape(ty, &v))
            }
            (Variable::Key | Variable::Value | Variable::Raw | Variable::Unit | Variable::Label(_), None) => {
                String::new()
            }
        }
    }

    /// The text of a template with each variable replaced (28.3 rule 25). The text of the author stays as it is.
    fn expand(&self, template: &Template<'_>, series: Option<&Listed>) -> String {
        template
            .parts
            .iter()
            .map(|p| match p {
                Part::Text(t) => (*t).to_owned(),
                Part::Variable(v) => self.get(v, series),
            })
            .collect()
    }
}

/// The templates of an alert (28.3 rules 20 to 28), as the text of the members `message` and `series_line`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Templates<'a> {
    /// The Message: it replaces the fixed header. An empty text gives the fixed header, as no Message does.
    pub message: Option<&'a str>,
    /// The Line of each listed series. An empty text gives the fixed line.
    pub series_line: Option<&'a str>,
}

/// A text that the type of the channel cannot hold (28.3 rule 31). Hune never cuts it: the row ends `failed` with the
/// class `text_too_long`, 0 attempts and no request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TooLong {
    /// The text with no series line, above the limit. A sender that gets it refuses it with the same class.
    pub text: String,
    /// The limit of the type in units (28.1).
    pub limit: usize,
}

impl TooLong {
    /// The units of the text.
    pub fn units(&self) -> usize {
        units(&self.text)
    }
}

/// The template of a member, or `None` for no template. A text that fails the grammar of 28.3 rule 21 is treated as
/// no template: the save refuses such a text, and a stored alert with it takes the template of its newest valid
/// version (28.12 AL-N33), so the renderer never gets it.
fn template_of(text: Option<&str>, member: Member) -> Option<Template<'_>> {
    text.filter(|t| !t.is_empty()).and_then(|t| parse(t, member).ok())
}

/// The word of the first line and the kind of the text: a row, or a test of the alert editor.
#[derive(Clone, Copy)]
struct Mode<'a> {
    /// The word of the row, or `TEST`.
    word: &'a str,
    /// `true` puts `[TEST] ` before a Message (28.10 rule 6).
    test: bool,
}

/// The lines of the text of 28.3 for a row.
fn parts(
    ty: ChannelType,
    keys: &Keys<'_>,
    alert: &AlertFacts<'_>,
    row: &RowFacts<'_>,
    message: &Message,
    templates: &Templates<'_>,
    mode: Mode<'_>,
) -> Parts {
    let Mode { word, test } = mode;
    let link = format!("{}/alerts#alert={}", keys.public_url, alert.uid);
    let series = match message.kind {
        IncidentKind::Error => Vec::new(),
        IncidentKind::Firing => ordered(alert, message),
    };
    let values =
        Values { ty, alert, message, word, at: row.at, link: &link, count: series.len(), first: series.first() };
    let head_template = template_of(templates.message, Member::Message);
    let mut head = Vec::new();
    if let Some(t) = &head_template {
        // 28.3 rule 24: the Message, then the lines that no variable gives.
        let prefix = if test { "[TEST] " } else { "" };
        head.push(format!("{prefix}{}", values.expand(t, None)));
    } else {
        head.push(first_line(ty, message.level, word, alert.title, alert.uid));
        if row.kind == RowKind::Opened {
            head.push(format!("step: {} of {}", message.step, message.steps));
        }
        if message.word == Word::Raised {
            head.push(format!("level: raised to {}", message.level.as_str()));
        }
        head.push(format!("since: {}", message.opened_at.to_rfc3339()));
    }
    if message.word == Word::Recovered {
        if let Some(t) = message.closed_at {
            head.push(format!("until: {}", t.to_rfc3339()));
        }
        match message.closed_by {
            Some(LeaveReason::Disabled) => head.push("closed: alert disabled".to_owned()),
            Some(LeaveReason::Deleted) => head.push("closed: alert deleted".to_owned()),
            Some(LeaveReason::Recovered) | None => {}
        }
    }
    if head_template.is_none() {
        head.push(format!("at: {}", row.at.to_rfc3339()));
    }
    let firing = message.kind == IncidentKind::Firing;
    if !firing && let Some(r) = &message.reason {
        head.push(format!("reason: {}", escape(ty, r)));
    }
    let line_template = template_of(templates.series_line, Member::SeriesLine);
    let cap = series.len().min(usize::try_from(keys.max_series_listed).unwrap_or(usize::MAX));
    let lines = series
        .iter()
        .take(cap)
        .map(|s| match &line_template {
            Some(t) => values.expand(t, Some(s)),
            None => {
                let level = s.level.map_or(String::new(), |l| format!(" ({})", l.as_str()));
                format!("- {}: {}{level}", key_text(ty, &s.key), value_part(ty, alert.unit, s.value))
            }
        })
        .collect();
    let count_line = (firing && head_template.is_none()).then(|| format!("{} series:", series.len()));
    let link = head_template.is_none().then(|| format!("link: {link}"));
    Parts { head, count_line, lines, firing, n: series.len(), link }
}

/// The title of the type `portal` (28.4 rules 2 and 3): form A when it has 128 units or fewer, else form B.
fn portal_title(level: Severity, word: &str, title: Option<&str>, id: &str) -> String {
    let a = first_line(ChannelType::Portal, level, word, title, id);
    if units(&a) <= PORTAL_LIMIT { a } else { first_line(ChannelType::Portal, level, word, None, id) }
}

/// The frozen text of a row for a channel of the type `ty` (28.3 to 28.8), with the Message and the Line of the alert
/// (28.3 rules 20 to 31). The text is the same for each attempt. The types `portal` and `webhook` have no template.
///
/// A text above the limit of the type gives [`TooLong`]: Hune never cuts, clamps or repairs a text.
pub fn render_text(
    ty: ChannelType,
    keys: &Keys<'_>,
    alert: &AlertFacts<'_>,
    row: &RowFacts<'_>,
    message: &Message,
    templates: &Templates<'_>,
) -> Result<String, TooLong> {
    render_with_mode(ty, keys, alert, row, message, templates, Mode { word: message.word.as_str(), test: false })
}

fn render_with_mode(
    ty: ChannelType,
    keys: &Keys<'_>,
    alert: &AlertFacts<'_>,
    row: &RowFacts<'_>,
    message: &Message,
    templates: &Templates<'_>,
    mode: Mode<'_>,
) -> Result<String, TooLong> {
    match ty {
        ChannelType::Portal => Ok(portal_title(message.level, mode.word, alert.title, alert.uid)),
        ChannelType::Webhook => Ok(webhook_body(keys, alert, row, message)),
        ChannelType::Telegram | ChannelType::Discord | ChannelType::Email => {
            let p = parts(ty, keys, alert, row, message, templates, mode);
            match (p.fit(ty.limit()), ty.limit()) {
                (Some(listed), _) => Ok(p.text(listed)),
                (None, limit) => Err(TooLong { text: p.text(0), limit: limit.unwrap_or(usize::MAX) }),
            }
        }
    }
}

/// The frozen text of a row for a channel of the type `ty` (28.3 to 28.8), with the fixed text of 28.3 and no
/// template. The fixed text always fits its type (28.3 rule 15). [`render_text`] applies the template of an alert.
pub fn message_text(
    ty: ChannelType,
    keys: &Keys<'_>,
    alert: &AlertFacts<'_>,
    row: &RowFacts<'_>,
    message: &Message,
) -> String {
    render_text(ty, keys, alert, row, message, &Templates::default()).unwrap_or_else(|e| e.text)
}

/// The text of the test of the page of a bot (28.10 rule 5). It is the same for `telegram` and `discord`.
pub const BOT_TEST_TEXT: &str = "Test from Hune";

/// The prefix of the test of a Message (28.10 rule 6).
pub const TEST_PREFIX: &str = "[TEST] ";

/// The text of the test of the alert editor (28.10 rule 6): the real message of the draft `alert` with its Message and
/// its Line, the word `TEST`, the level `warning`, and the step `1 of <n>` with `<n>` the escalation steps of the
/// draft. The message has one sample series: the key `sample=1`, the value 42 and the level `warning`. `since` and
/// `at` are `at`, and `link` is the page of the alert. A Message gets the prefix [`TEST_PREFIX`].
///
/// The types `telegram`, `discord` and `email` have a template. A text above the limit of the type gives
/// [`TooLong`], as for a row.
pub fn alert_test_text(alert: &Alert, ty: ChannelType, keys: &Keys<'_>, at: UtcMillis) -> Result<String, TooLong> {
    let first_level = match alert.condition_expression().map(|e| &e.body) {
        Some(ExpressionBody::Threshold { steps, .. }) => steps.first(),
        _ => None,
    };
    let facts =
        AlertFacts { uid: alert.uid.as_str(), title: Some(&alert.title), folder: None, unit: &alert.unit, first_level };
    let row = RowFacts { kind: RowKind::Opened, incident: "", channel: "", at };
    let message = Message {
        word: Word::Firing,
        level: Severity::Warning,
        kind: IncidentKind::Firing,
        step: 1,
        steps: u8::try_from(alert.notify.len()).unwrap_or(u8::MAX),
        opened_at: at,
        closed_at: None,
        closed_by: None,
        reason: None,
        series: vec![Listed {
            key: "sample=1".to_owned(),
            value: Some(42.0),
            level: Some(Severity::Warning),
            firing: true,
        }],
    };
    let templates = Templates { message: alert.message.as_deref(), series_line: alert.series_line.as_deref() };
    render_with_mode(ty, keys, &facts, &row, &message, &templates, Mode { word: "TEST", test: true })
}

/// The frozen text of a test send of the channel `channel` (28.10).
pub fn test_text(ty: ChannelType, keys: &Keys<'_>, channel: &str, at: UtcMillis) -> String {
    let link = format!("{}/alerts#channel={channel}", keys.public_url);
    match ty {
        ChannelType::Portal => first_line(ty, Severity::Info, "TEST", Some("Hune test message"), channel),
        ChannelType::Webhook => {
            let mut o = Json::new();
            o.text("schema", WEBHOOK_SCHEMA);
            o.text("word", "TEST");
            o.text("kind", "test");
            o.text("channel", channel);
            for name in ["incident_id", "alert"] {
                o.raw(name, "null");
            }
            o.text("level", Severity::Info.as_str());
            for name in ["step", "steps", "opened_at", "closed_at", "close_reason"] {
                o.raw(name, "null");
            }
            o.text("at", &at.to_rfc3339());
            o.raw("series", "[]");
            o.raw("more", "0");
            o.raw("reason", "null");
            o.text("url", &link);
            o.end()
        }
        ChannelType::Telegram | ChannelType::Discord | ChannelType::Email => [
            first_line(ty, Severity::Info, "TEST", Some("Hune test message"), channel),
            format!("at: {}", at.to_rfc3339()),
            format!("link: {link}"),
        ]
        .join("\n"),
    }
}

/// A compact JSON object: the members in the order of the calls, with no space and no line end (28.5 rule 2).
struct Json(String);

impl Json {
    fn new() -> Json {
        Json(String::from("{"))
    }

    fn raw(&mut self, name: &str, value: &str) {
        if self.0.len() > 1 {
            self.0.push(',');
        }
        self.0.push_str(&string_text(name));
        self.0.push(':');
        self.0.push_str(value);
    }

    fn text(&mut self, name: &str, value: &str) {
        self.raw(name, &string_text(value));
    }

    fn opt_text(&mut self, name: &str, value: Option<&str>) {
        match value {
            Some(v) => self.text(name, v),
            None => self.raw(name, "null"),
        }
    }

    fn end(mut self) -> String {
        self.0.push('}');
        self.0
    }
}

/// The label set of a series key for the member `labels` of 28.5. The key has no escape (24.6), so this function reads
/// it with one rule: the key splits at each `, `, and a part starts a new label when it holds `=` and the text before
/// its first `=` is a name above the name before it in byte order. Another part goes on the value before it. A key
/// whose label values hold no `, ` and whose names hold no `=` and no `, ` gives its label set.
pub fn labels_of(key: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    if key.is_empty() {
        return out;
    }
    let mut prefix = String::new();
    for part in key.split(", ") {
        let starts = part.split_once('=').filter(|(name, _)| {
            let name = format!("{prefix}{name}");
            !name.is_empty() && out.last().is_none_or(|(last, _)| last.as_bytes() < name.as_bytes())
        });
        match (starts, out.last_mut()) {
            (Some((name, value)), _) => {
                out.push((format!("{prefix}{name}"), value.to_owned()));
                prefix.clear();
            }
            (None, Some((_, value))) => {
                value.push_str(", ");
                value.push_str(part);
            }
            (None, None) => {
                prefix.push_str(part);
                prefix.push_str(", ");
            }
        }
    }
    out
}

/// The body of the type `webhook` (28.5).
fn webhook_body(keys: &Keys<'_>, alert: &AlertFacts<'_>, row: &RowFacts<'_>, message: &Message) -> String {
    let recovered = message.word == Word::Recovered;
    let series = match message.kind {
        IncidentKind::Firing => ordered(alert, message),
        IncidentKind::Error => Vec::new(),
    };
    let listed = series.len().min(usize::try_from(keys.max_series_listed).unwrap_or(usize::MAX));
    let mut o = Json::new();
    o.text("schema", WEBHOOK_SCHEMA);
    o.text("word", message.word.as_str());
    o.text("kind", message.kind.as_str());
    o.text("channel", row.channel);
    o.text("incident_id", row.incident);
    let mut a = Json::new();
    a.text("uid", alert.uid);
    a.opt_text("title", alert.title);
    a.opt_text("folder", alert.folder);
    o.raw("alert", &a.end());
    o.text("level", message.level.as_str());
    o.raw("step", &message.step.to_string());
    o.raw("steps", &message.steps.to_string());
    o.text("opened_at", &message.opened_at.to_rfc3339());
    let closed = if recovered { message.closed_at.map(|t| t.to_rfc3339()) } else { None };
    o.opt_text("closed_at", closed.as_deref());
    let reason = recovered.then(|| message.closed_by.unwrap_or(LeaveReason::Recovered).as_str());
    o.opt_text("close_reason", reason);
    o.text("at", &row.at.to_rfc3339());
    let items: Vec<String> = series
        .iter()
        .take(listed)
        .map(|s| {
            let mut item = Json::new();
            item.text("key", &s.key);
            let mut labels = Json::new();
            for (name, value) in labels_of(&s.key) {
                labels.text(&name, &value);
            }
            item.raw("labels", &labels.end());
            item.raw("value", &s.value.map_or_else(|| "null".to_owned(), number_text));
            let text = s.value.map_or_else(|| "no value".to_owned(), |v| value_text(v, alert.unit));
            item.text("value_text", &text);
            item.opt_text("level", s.level.map(Severity::as_str));
            item.end()
        })
        .collect();
    o.raw("series", &format!("[{}]", items.join(",")));
    o.raw("more", &(series.len() - listed).to_string());
    let reason = match message.kind {
        IncidentKind::Error => message.reason.as_deref(),
        IncidentKind::Firing => None,
    };
    o.opt_text("reason", reason);
    o.text("url", &format!("{}/alerts#alert={}", keys.public_url, alert.uid));
    o.end()
}

/// The target of a channel of the type `portal` (28.4): one group or one account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortalTarget<'a> {
    /// The id of an Inbox group.
    Group(&'a str),
    /// The login of an account.
    User(&'a str),
}

/// The body of the type `portal` (28.4): the target and the title.
pub fn portal_body(target: PortalTarget<'_>, title: &str) -> String {
    let mut o = Json::new();
    match target {
        PortalTarget::Group(g) => o.text("group", g),
        PortalTarget::User(u) => o.text("user", u),
    }
    o.text("title", title);
    o.end()
}

/// The body of the type `telegram` (28.6): no `parse_mode`, no `entities`, and no preview.
pub fn telegram_body(chat_id: &str, text: &str) -> String {
    let mut o = Json::new();
    o.text("chat_id", chat_id);
    o.text("text", text);
    o.raw("link_preview_options", r#"{"is_disabled":true}"#);
    o.end()
}

/// The body of the type `discord` (28.7): no mention and no embed.
pub fn discord_body(text: &str) -> String {
    let mut o = Json::new();
    o.text("content", text);
    o.raw("allowed_mentions", r#"{"parse":[]}"#);
    o.raw("flags", "4");
    o.end()
}

// ------------------------------------------------------------------ email (28.8)

/// The domain of an address: the text after its `@`.
pub fn domain_of(address: &str) -> &str {
    address.rsplit_once('@').map_or("", |(_, d)| d)
}

/// The header `Subject` of 28.8 rule 6, with no line end at its end: encoded words of RFC 2047 of 39 bytes of UTF-8 at
/// most, each one after the first on its own folded line.
pub fn email_subject(first_line: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    let mut chunk = String::new();
    for c in first_line.chars() {
        if chunk.len() + c.len_utf8() > SUBJECT_WORD_BYTES {
            words.push(format!("=?UTF-8?B?{}?=", base64_encode(chunk.as_bytes())));
            chunk.clear();
        }
        chunk.push(c);
    }
    if !chunk.is_empty() || words.is_empty() {
        words.push(format!("=?UTF-8?B?{}?=", base64_encode(chunk.as_bytes())));
    }
    format!("Subject: {}", words.join("\r\n "))
}

/// The date of RFC 5322 in UTC: `Tue, 01 Dec 2026 12:03:30 +0000`. The milliseconds go.
pub fn email_date(at: UtcMillis) -> String {
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let text = at.to_rfc3339();
    let days = at.as_millis().div_euclid(86_400_000);
    let day = DAYS[usize::try_from(days.rem_euclid(7)).unwrap_or(0)];
    let month: usize = text.get(5..7).and_then(|m| m.parse().ok()).unwrap_or(1);
    format!(
        "{day}, {} {} {} {} +0000",
        text.get(8..10).unwrap_or("01"),
        MONTHS[month.clamp(1, 12) - 1],
        text.get(0..4).unwrap_or("1970"),
        text.get(11..19).unwrap_or("00:00:00")
    )
}

/// The subject line of an `email` text (28.3 rule 29): the first line of the text, or `fallback` when this line is
/// empty. `fallback` is [`subject_fallback`].
pub fn subject_line<'a>(text: &'a str, fallback: &'a str) -> &'a str {
    match text.split('\n').next() {
        Some(first) if !first.is_empty() => first,
        _ => fallback,
    }
}

/// The subject of an `email` whose Message gives an empty first line (28.3 rule 29): `[<level>] <WORD> (<uid>)`.
pub fn subject_fallback(level: Severity, word: &str, uid: &str) -> String {
    first_line(ChannelType::Email, level, word, None, uid)
}

/// The message of the type `email` (28.8 rules 5 to 9), with CRLF line ends: the headers in their order, an empty
/// line, and the text of 28.3 with CRLF in base64, in lines of 76 characters. `id` is the part of `Message-ID` before
/// its `@`: `hune-<row id>`, or `hune-test-<uuid>` for a test. Each address of `To` after the first goes on its own
/// folded line. The subject is the first line of the text.
pub fn email_message(text: &str, from: &str, to: &[String], at: UtcMillis, id: &str) -> String {
    email_message_with(text, "", from, to, at, id)
}

/// [`email_message`] with the subject `fallback` for a text whose first line is empty (28.3 rule 29).
pub fn email_message_with(text: &str, fallback: &str, from: &str, to: &[String], at: UtcMillis, id: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2 + 512);
    out.push_str(&format!("From: {from}\r\n"));
    out.push_str(&format!("To: {}\r\n", to.join(",\r\n ")));
    out.push_str(&email_subject(subject_line(text, fallback)));
    out.push_str("\r\n");
    out.push_str(&format!("Date: {}\r\n", email_date(at)));
    out.push_str(&format!("Message-ID: <{id}@{}>\r\n", domain_of(from)));
    out.push_str("MIME-Version: 1.0\r\n");
    out.push_str("Content-Type: text/plain; charset=utf-8\r\n");
    out.push_str("Content-Transfer-Encoding: base64\r\n");
    out.push_str("Auto-Submitted: auto-generated\r\n");
    out.push_str("\r\n");
    let body = base64_encode(text.replace('\n', "\r\n").as_bytes());
    for line in body.as_bytes().chunks(76) {
        out.push_str(std::str::from_utf8(line).unwrap_or(""));
        out.push_str("\r\n");
    }
    out
}

// ------------------------------------------------------------------ the delivery text (28.9 rule 8)

/// The facts of a row that the delivery text reads (28.9 rules 6 and 8).
#[derive(Debug, Clone, Copy)]
pub struct Delivery<'a> {
    /// The status of the row.
    pub status: RowStatus,
    /// The detail: the class of a `failed` row, or the detail of a `suppressed` or `cancelled` row.
    pub detail: Option<&'a str>,
    /// The attempts.
    pub attempts: u8,
    /// The start of attempt 1.
    pub first_attempt_at: Option<UtcMillis>,
    /// The end of the row.
    pub finished_at: Option<UtcMillis>,
    /// The HTTP status or the SMTP reply of the last attempt.
    pub last_status: Option<u16>,
    /// The remote code of the last attempt (28.9 rule 7).
    pub remote_code: Option<&'a str>,
    /// `final_failure`.
    pub final_failure: bool,
    /// `true` when the channel has the type `email`: the answer is an SMTP reply.
    pub smtp: bool,
}

/// The delivery text of a row that ended (28.9 rule 8). `None` for a `pending` row.
pub fn delivery_text(d: &Delivery<'_>) -> Option<String> {
    match d.status {
        RowStatus::Pending => return None,
        RowStatus::Suppressed | RowStatus::Cancelled => {
            return Some(format!("not sent: {}", d.detail.unwrap_or("")));
        }
        RowStatus::Sent | RowStatus::Failed => {}
    }
    let mut out = match d.last_status {
        Some(s) => {
            let word = if d.smtp { "SMTP" } else { "status" };
            match d.remote_code {
                Some(code) => format!("{word} {s} {code}"),
                None => format!("{word} {s}"),
            }
        }
        None => d.detail.unwrap_or("").to_owned(),
    };
    if d.attempts == 1 {
        out.push_str(", 1 attempt");
    } else {
        out.push_str(&format!(", {} attempts", d.attempts));
    }
    if d.attempts >= 2
        && let (Some(a), Some(b)) = (d.first_attempt_at, d.finished_at)
    {
        let ms = (b.as_millis() - a.as_millis()).max(0);
        if ms < 60_000 {
            out.push_str(&format!(" in {} s", (ms + 500) / 1000));
        } else {
            out.push_str(&format!(" in {} min", (ms + 30_000) / 60_000));
        }
    }
    if d.status == RowStatus::Failed && d.final_failure {
        out.push_str(": final");
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_date_of_rfc_5322_has_the_day_of_the_week() {
        let at = UtcMillis::parse_rfc3339("2026-12-01T12:03:30.000Z").unwrap();
        assert_eq!(email_date(at), "Tue, 01 Dec 2026 12:03:30 +0000");
        let at = UtcMillis::parse_rfc3339("1970-01-01T00:00:00.999Z").unwrap();
        assert_eq!(email_date(at), "Thu, 01 Jan 1970 00:00:00 +0000");
        let at = UtcMillis::parse_rfc3339("2024-02-29T23:59:59.000Z").unwrap();
        assert_eq!(email_date(at), "Thu, 29 Feb 2024 23:59:59 +0000");
    }

    #[test]
    fn a_word_of_the_subject_ends_between_two_characters() {
        // 38 ASCII bytes, then a character of 4 bytes: the second word starts with it.
        let line = format!("{}\u{1F600}x", "a".repeat(38));
        let s = email_subject(&line);
        let words: Vec<&str> = s.trim_start_matches("Subject: ").split("\r\n ").collect();
        assert_eq!(words.len(), 2);
        assert!(s.lines().all(|l| l.trim_end_matches('\r').len() <= 73), "{s}");
        assert!(s.is_ascii());
    }

    #[test]
    fn the_labels_of_a_key_follow_the_byte_order_of_the_names() {
        assert_eq!(labels_of(""), Vec::<(String, String)>::new());
        assert_eq!(labels_of("host=ch-1"), vec![("host".to_owned(), "ch-1".to_owned())]);
        assert_eq!(
            labels_of("Host=y, host=x"),
            vec![("Host".to_owned(), "y".to_owned()), ("host".to_owned(), "x".to_owned())]
        );
        // A value with `, ` and no `=` after it stays one value.
        assert_eq!(labels_of("a=1, 2"), vec![("a".to_owned(), "1, 2".to_owned())]);
        // A part whose name is not above the name before it goes on the value: the names stay unique.
        assert_eq!(labels_of("b=1, a=2"), vec![("b".to_owned(), "1, a=2".to_owned())]);
        assert_eq!(labels_of("x, y=1"), vec![("x, y".to_owned(), "1".to_owned())]);
    }

    #[test]
    fn the_delivery_text_has_the_forms_of_28_9() {
        let t = |s: &str| UtcMillis::parse_rfc3339(s).unwrap();
        let base = Delivery {
            status: RowStatus::Sent,
            detail: None,
            attempts: 1,
            first_attempt_at: Some(t("2026-12-01T12:00:00.000Z")),
            finished_at: Some(t("2026-12-01T12:00:00.400Z")),
            last_status: Some(201),
            remote_code: None,
            final_failure: false,
            smtp: false,
        };
        assert_eq!(delivery_text(&base).unwrap(), "status 201, 1 attempt");
        let smtp = Delivery { last_status: Some(250), smtp: true, ..base };
        assert_eq!(delivery_text(&smtp).unwrap(), "SMTP 250, 1 attempt");
        let forbidden = Delivery {
            status: RowStatus::Failed,
            detail: Some("status"),
            last_status: Some(403),
            remote_code: Some("forbidden_group"),
            final_failure: true,
            ..base
        };
        assert_eq!(delivery_text(&forbidden).unwrap(), "status 403 forbidden_group, 1 attempt: final");
        let six = Delivery {
            status: RowStatus::Failed,
            detail: Some("status"),
            attempts: 6,
            finished_at: Some(t("2026-12-01T12:08:42.000Z")),
            last_status: Some(502),
            ..base
        };
        assert_eq!(delivery_text(&six).unwrap(), "status 502, 6 attempts in 9 min");
        let timeout = Delivery {
            status: RowStatus::Failed,
            detail: Some("timeout"),
            attempts: 2,
            finished_at: Some(t("2026-12-01T12:00:10.600Z")),
            last_status: None,
            ..base
        };
        assert_eq!(delivery_text(&timeout).unwrap(), "timeout, 2 attempts in 11 s");
        let unknown = Delivery {
            status: RowStatus::Failed,
            detail: Some("unknown_channel"),
            attempts: 0,
            first_attempt_at: None,
            last_status: None,
            final_failure: true,
            ..base
        };
        assert_eq!(delivery_text(&unknown).unwrap(), "unknown_channel, 0 attempts: final");
        let silenced = Delivery { status: RowStatus::Suppressed, detail: Some("silenced"), attempts: 0, ..base };
        assert_eq!(delivery_text(&silenced).unwrap(), "not sent: silenced");
        assert_eq!(delivery_text(&Delivery { status: RowStatus::Pending, ..base }), None);
        // The span below 60 s rounds a half up.
        let half = Delivery {
            attempts: 2,
            first_attempt_at: Some(t("2026-12-01T12:00:00.000Z")),
            finished_at: Some(t("2026-12-01T12:00:10.500Z")),
            ..base
        };
        assert_eq!(delivery_text(&half).unwrap(), "status 201, 2 attempts in 11 s");
    }
}
