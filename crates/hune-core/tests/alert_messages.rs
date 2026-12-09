// SPDX-License-Identifier: MIT OR Apache-2.0
//! The message texts of the channels: the vectors AL-N of 28.12 in their file of 32.3, and the rule of fit of 28.3
//! (AL-C11, AL-C12).
//!
//! Each case of `AL-N-messages.json` gives the type, the keys, the alert, the row and the facts of the render, or a
//! test send, and the expected text. The test fails on a member that it does not know and on a case with no expected
//! member (32.3, item 4).

use hune_core::alert::message::{
    AlertFacts, BOT_TEST_TEXT, ChannelType, DISCORD_LIMIT, Keys, RowFacts, TELEGRAM_LIMIT, Templates, alert_test_text,
    discord_escape, email_message_with, email_subject, message_text, render_text, subject_fallback, subject_line,
    test_text, units,
};
use hune_core::alert::state::{IncidentKind, LeaveReason, Listed, Message, RowKind, Word};
use hune_core::alert::template::{FaultKind, Member, parse as parse_template};
use hune_core::alert::{Level, LevelIs, Severity, read_stored_alert};
use hune_core::document::TextEnum;
use hune_core::time::UtcMillis;
use serde::Deserialize;
use std::collections::BTreeSet;

const VECTORS: &str = include_str!("../../../tests/golden/alert/AL-N-messages.json");
const SPEC: &str = include_str!("../../../docs/09-alerting.md");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    id: String,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    #[serde(rename = "type")]
    ty: String,
    keys: CaseKeys,
    templates: Option<CaseTemplates>,
    editor: Option<CaseEditor>,
    bot_test: Option<bool>,
    alert: Option<CaseAlert>,
    row: Option<CaseRow>,
    message: Option<CaseMessage>,
    test: Option<CaseTest>,
    email: Option<CaseEmail>,
    expect: Option<Expect>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CaseKeys {
    public_url: String,
    max_series_listed: u32,
}

/// The Message and the Line of the alert of a case (28.3 rules 20 to 28).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CaseTemplates {
    message: Option<String>,
    series_line: Option<String>,
}

/// A test of the alert editor (28.10 rule 6): the draft and the time of the request.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CaseEditor {
    uid: String,
    title: String,
    unit: String,
    steps: usize,
    message: Option<String>,
    series_line: Option<String>,
    at: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CaseAlert {
    uid: String,
    title: Option<String>,
    folder: Option<String>,
    unit: String,
    levels: Vec<CaseLevel>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CaseLevel {
    severity: String,
    is: String,
    values: Vec<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CaseRow {
    kind: String,
    incident: String,
    channel: String,
    at: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CaseMessage {
    word: String,
    level: String,
    kind: String,
    step: u8,
    steps: u8,
    opened_at: String,
    closed_at: Option<String>,
    closed_by: Option<String>,
    reason: Option<String>,
    series: Vec<CaseSeries>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CaseSeries {
    key: String,
    value: Option<f64>,
    level: Option<String>,
    firing: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CaseTest {
    channel: String,
    at: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CaseEmail {
    from: String,
    to: Vec<String>,
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Expect {
    text: Option<String>,
    listed: Option<usize>,
    more: Option<usize>,
    units: Option<usize>,
    subject: Option<String>,
    message: Option<String>,
    /// The text is above the limit of the type: the row ends `failed` with `text_too_long` (28.3 rule 31).
    too_long: Option<bool>,
    /// The first fault of the template at save (28.3 rule 22): the renderer is not called.
    template_fault: Option<String>,
}

fn time(s: &str) -> UtcMillis {
    UtcMillis::parse_rfc3339(s).unwrap_or_else(|| panic!("a time: {s}"))
}

fn parse<T: TextEnum>(s: &str) -> T {
    T::parse(s).unwrap_or_else(|| panic!("a value of {:?}: {s}", T::NAMES))
}

fn message(m: &CaseMessage) -> Message {
    Message {
        word: parse::<Word>(&m.word),
        level: parse::<Severity>(&m.level),
        kind: parse::<IncidentKind>(&m.kind),
        step: m.step,
        steps: m.steps,
        opened_at: time(&m.opened_at),
        closed_at: m.closed_at.as_deref().map(time),
        closed_by: m.closed_by.as_deref().map(parse::<LeaveReason>),
        reason: m.reason.clone(),
        series: m
            .series
            .iter()
            .map(|s| Listed {
                key: s.key.clone(),
                value: s.value,
                level: s.level.as_deref().map(parse::<Severity>),
                firing: s.firing,
            })
            .collect(),
    }
}

/// The alert of a test of the editor: a document with the members of the draft.
fn draft(e: &CaseEditor) -> hune_core::alert::Alert {
    let steps: Vec<serde_json::Value> = (0..e.steps)
        .map(|i| serde_json::json!({"after": if i == 0 { "0m".to_owned() } else { format!("{}m", i * 10) }, "channels": [format!("ops-{i}")]}))
        .collect();
    let mut doc = serde_json::json!({
        "format_version": 1, "uid": e.uid, "title": e.title, "enabled": true, "unit": e.unit, "every": "1m",
        "queries": [{"ref": "A", "source": "logs", "format": "table", "sql": ["SELECT host, v FROM t"],
                     "time_from": "now-5m", "min_interval": null, "max_data_points": 1}],
        "expressions": [{"ref": "B", "kind": "threshold", "input": "A",
                         "steps": [{"severity": "warning", "is": "above", "values": [20]}]}],
        "condition": "B", "fire_after": null, "keep_firing_for": null, "if_no_data": "error", "if_error": "error",
        "notify": steps
    });
    if let Some(m) = &e.message {
        doc["message"] = serde_json::json!(m);
    }
    if let Some(l) = &e.series_line {
        doc["series_line"] = serde_json::json!(l);
    }
    let bytes = serde_json::to_vec(&doc).unwrap();
    read_stored_alert(&bytes, None).unwrap_or_else(|e| panic!("the draft: {e:?}")).alert.alert().clone()
}

/// The text of a case, and the facts that the subject of an email needs. A text above the limit of its type is
/// `Err`.
fn render(c: &Case) -> Result<(String, String), String> {
    let ty = parse::<ChannelType>(&c.ty);
    let keys = Keys { public_url: &c.keys.public_url, max_series_listed: c.keys.max_series_listed };
    if c.bot_test == Some(true) {
        return Ok((BOT_TEST_TEXT.to_owned(), String::new()));
    }
    if let Some(e) = &c.editor {
        let text = alert_test_text(&draft(e), ty, &keys, time(&e.at)).map_err(|t| t.text)?;
        return Ok((text, String::new()));
    }
    if let Some(t) = &c.test {
        assert!(c.alert.is_none() && c.row.is_none() && c.message.is_none(), "{}: a test has no alert", c.id);
        return Ok((test_text(ty, &keys, &t.channel, time(&t.at)), String::new()));
    }
    let a = c.alert.as_ref().unwrap_or_else(|| panic!("{}: no alert", c.id));
    let r = c.row.as_ref().unwrap_or_else(|| panic!("{}: no row", c.id));
    let m = c.message.as_ref().unwrap_or_else(|| panic!("{}: no message", c.id));
    let levels: Vec<Level> = a
        .levels
        .iter()
        .map(|l| Level {
            severity: parse::<Severity>(&l.severity),
            is: parse::<LevelIs>(&l.is),
            values: l.values.clone(),
        })
        .collect();
    let alert = AlertFacts {
        uid: &a.uid,
        title: a.title.as_deref(),
        folder: a.folder.as_deref(),
        unit: &a.unit,
        first_level: levels.first(),
    };
    let row = RowFacts { kind: parse::<RowKind>(&r.kind), incident: &r.incident, channel: &r.channel, at: time(&r.at) };
    let message = message(m);
    let templates = Templates {
        message: c.templates.as_ref().and_then(|t| t.message.as_deref()),
        series_line: c.templates.as_ref().and_then(|t| t.series_line.as_deref()),
    };
    let text = render_text(ty, &keys, &alert, &row, &message, &templates).map_err(|t| t.text)?;
    // The text with no template is the fixed text of 28.3, as `message_text` gives it.
    if c.templates.is_none() {
        assert_eq!(text, message_text(ty, &keys, &alert, &row, &message), "{}: the fixed text", c.id);
    }
    Ok((text, subject_fallback(message.level, message.word.as_str(), &a.uid)))
}

#[test]
fn the_vectors_al_n_of_28_12() {
    let file: File = serde_json::from_str(VECTORS).expect("the vector file reads");
    assert_eq!(file.id, "AL-N");
    for c in &file.cases {
        let expect = c.expect.as_ref().unwrap_or_else(|| panic!("{}: a case with no expected member", c.id));
        if let Some(kind) = &expect.template_fault {
            // 28.3 rule 22: the save refuses the template, so the renderer is never called (AL-N33).
            let text = c.templates.as_ref().and_then(|t| t.message.as_deref()).expect("a template");
            let fault = parse_template(text, Member::Message).expect_err("the template is refused");
            let got = match fault.kind {
                FaultKind::NoVariable => "no_variable",
                FaultKind::StrayClose => "stray_close",
                FaultKind::UnknownName(_) => "unknown_name",
                FaultKind::OtherMember(_) => "other_member",
            };
            assert_eq!(got, kind, "{}: the fault of the template", c.id);
            continue;
        }
        let rendered = render(c);
        if expect.too_long == Some(true) {
            assert!(rendered.is_err(), "{}: a text above the limit of the type has no text", c.id);
            continue;
        }
        let (text, fallback) =
            rendered.unwrap_or_else(|t| panic!("{}: the text is above the limit: {} units", c.id, units(&t)));
        let mut checked = false;
        if let Some(want) = &expect.text {
            assert_eq!(&text, want, "{} ({})", c.id, c.ty);
            checked = true;
        }
        if let Some(n) = expect.units {
            assert_eq!(units(&text), n, "{}: units", c.id);
            checked = true;
        }
        if let Some(n) = expect.listed {
            assert_eq!(text.lines().filter(|l| l.starts_with("- ")).count(), n, "{}: listed", c.id);
            checked = true;
        }
        if let Some(n) = expect.more {
            assert!(text.lines().any(|l| l == format!("and {n} more")), "{}: and {n} more", c.id);
            checked = true;
        }
        if let Some(want) = &expect.subject {
            assert_eq!(&email_subject(subject_line(&text, &fallback)), want, "{}: subject", c.id);
            checked = true;
        }
        if let Some(want) = &expect.message {
            let e = c.email.as_ref().unwrap_or_else(|| panic!("{}: an email case needs `email`", c.id));
            let at = time(&c.row.as_ref().expect("a row").at);
            assert_eq!(&email_message_with(&text, &fallback, &e.from, &e.to, at, &e.id), want, "{}: message", c.id);
            checked = true;
        }
        assert!(checked, "{}: no expected value", c.id);
    }
}

#[test]
fn each_vector_of_the_specification_has_a_case() {
    let start = SPEC.find("### 28.12 ").expect("28.12 in the specification");
    let end = start + SPEC[start..].find("\n## ").expect("the end of section 28");
    let spec: BTreeSet<String> = SPEC[start..end]
        .lines()
        .filter_map(|l| l.strip_prefix("| AL-N"))
        .map(|rest| format!("AL-N{}", &rest[..2]))
        .collect();
    let file: File = serde_json::from_str(VECTORS).expect("the vector file reads");
    let cases: BTreeSet<String> = file.cases.iter().map(|c| c.id.clone()).collect();
    assert_eq!(spec.len(), 33);
    assert_eq!(cases, spec);
}

/// The fixture of 28.12 for the cases of fit.
fn fit_case(ty: ChannelType, keys: &[String], cap: u32, title: &str) -> String {
    let level = Level { severity: Severity::Warning, is: LevelIs::Above, values: vec![20.0] };
    let alert = AlertFacts {
        uid: "api-errors",
        title: Some(title),
        folder: Some("api"),
        unit: "percent",
        first_level: Some(&level),
    };
    let row = RowFacts {
        kind: RowKind::Opened,
        incident: "0192a1b2-0000-7000-8000-000000000001",
        channel: "ops",
        at: time("2026-12-01T12:03:30.000Z"),
    };
    let message = Message {
        word: Word::Firing,
        level: Severity::Critical,
        kind: IncidentKind::Firing,
        step: 1,
        steps: 2,
        opened_at: time("2026-12-01T12:03:00.000Z"),
        closed_at: None,
        closed_by: None,
        reason: None,
        series: keys
            .iter()
            .map(|k| Listed { key: k.clone(), value: Some(61.2), level: Some(Severity::Critical), firing: true })
            .collect(),
    };
    let k = Keys { public_url: "https://hune.example.org", max_series_listed: cap };
    message_text(ty, &k, &alert, &row, &message)
}

fn listed(text: &str) -> usize {
    text.lines().filter(|l| l.starts_with("- ")).count()
}

#[test]
fn al_c11_a_text_at_the_limit_goes_whole_and_one_unit_more_lists_one_series_less() {
    for (ty, limit) in [(ChannelType::Telegram, TELEGRAM_LIMIT), (ChannelType::Discord, DISCORD_LIMIT)] {
        // Two keys; the second key gets the length that puts the whole text at the limit.
        let base = fit_case(ty, &["k=a".to_owned(), "k=b".to_owned()], 2, "Fit");
        assert_eq!(listed(&base), 2);
        let pad = limit - units(&base);
        let at_limit = ["k=a".to_owned(), format!("k=b{}", "b".repeat(pad))];
        let text = fit_case(ty, &at_limit, 2, "Fit");
        assert_eq!(units(&text), limit, "{ty}: the text at the limit");
        assert_eq!(listed(&text), 2, "{ty}: the text at the limit goes whole");
        let above = ["k=a".to_owned(), format!("k=b{}", "b".repeat(pad + 1))];
        let text = fit_case(ty, &above, 2, "Fit");
        assert_eq!(listed(&text), 1, "{ty}: one unit more lists one series less");
        assert!(text.contains("\nand 1 more\n"));
        assert!(units(&text) <= limit);
        // A character outside the BMP counts two units: one such character in place of one `b` passes the limit.
        let wide = ["k=a".to_owned(), format!("k=b{}\u{1F600}", "b".repeat(pad - 1))];
        let text = fit_case(ty, &wide, 2, "Fit");
        assert_eq!(listed(&text), 1, "{ty}: a character outside the BMP counts two units");
        // No key is cut: each listed line holds a whole key.
        assert!(text.lines().filter(|l| l.starts_with("- ")).all(|l| l.starts_with("- k=a:")));
    }
}

#[test]
fn al_c11_the_escape_counts_in_the_fit_of_discord() {
    // A key of `-` characters: each one gets a backslash, so the key counts two units for each byte.
    let key = format!("k={}", "-".repeat(500));
    let keys: Vec<String> = (0..4).map(|i| format!("{key}{i}")).collect();
    let text = fit_case(ChannelType::Discord, &keys, 4, "Fit");
    assert!(units(&text) <= DISCORD_LIMIT);
    assert_eq!(listed(&text), 1);
    assert!(text.contains(&discord_escape(&keys[0])));
    let text = fit_case(ChannelType::Telegram, &keys, 4, "Fit");
    assert_eq!(listed(&text), 4);
}

#[test]
fn al_c12_the_longest_text_with_no_series_line_fits_the_limit_of_discord() {
    // `RECOVERED` of an `error` incident after a close by a disable: a title of 128 characters and a uid of 40 that
    // the escape doubles, a reason text of 200 escaped characters, and a `public_url` of 512 bytes.
    let title = "-".repeat(128);
    let uid = format!("a{}", "-".repeat(39));
    let reason = ":".repeat(200);
    let public_url = format!("https://{}", "h".repeat(512 - 8));
    let level = Level { severity: Severity::Info, is: LevelIs::Above, values: vec![1.0] };
    let alert =
        AlertFacts { uid: &uid, title: Some(&title), folder: Some("f"), unit: "none", first_level: Some(&level) };
    let at = time("2026-12-01T12:03:30.000Z");
    let row = RowFacts { kind: RowKind::Recovered, incident: "0192a1b2-0000-7000-8000-000000000001", channel: "c", at };
    let message = Message {
        word: Word::Recovered,
        level: Severity::Critical,
        kind: IncidentKind::Error,
        step: 4,
        steps: 4,
        opened_at: at,
        closed_at: Some(at),
        closed_by: Some(LeaveReason::Disabled),
        reason: Some(reason),
        series: Vec::new(),
    };
    let keys = Keys { public_url: &public_url, max_series_listed: 100 };
    let text = message_text(ChannelType::Discord, &keys, &alert, &row, &message);
    assert!(units(&text) <= 1458, "{} units", units(&text));
    assert!(units(&text) < DISCORD_LIMIT);
    assert_eq!(text.lines().count(), 7);
}

// ------------------------------------------------------------------ the template at the render (28.3 rules 20 to 31)

/// The render of the fixture of 28.12 with a template: the series `host=ch-1` and `host=ch-2` of an incident of the
/// kind `kind`, the row kind `row_kind` and the word `word`.
fn template_case(
    ty: ChannelType,
    kind: IncidentKind,
    row_kind: RowKind,
    word: Word,
    templates: &Templates<'_>,
    cap: u32,
) -> Result<String, hune_core::alert::message::TooLong> {
    let level = Level { severity: Severity::Warning, is: LevelIs::Above, values: vec![20.0] };
    let alert = AlertFacts {
        uid: "api-errors",
        title: Some("API error rate"),
        folder: Some("api"),
        unit: "percent",
        first_level: Some(&level),
    };
    let at = time("2026-12-01T12:03:30.000Z");
    let row = RowFacts { kind: row_kind, incident: "0192a1b2-0000-7000-8000-000000000001", channel: "ops", at };
    let recovered = word == Word::Recovered;
    let message = Message {
        word,
        level: Severity::Critical,
        kind,
        step: 2,
        steps: 3,
        opened_at: time("2026-12-01T12:03:00.000Z"),
        closed_at: recovered.then(|| time("2026-12-01T12:40:00.000Z")),
        closed_by: recovered.then_some(LeaveReason::Disabled),
        reason: (kind == IncidentKind::Error).then(|| "Query A failed: timeout".to_owned()),
        series: if kind == IncidentKind::Error {
            Vec::new()
        } else {
            vec![
                Listed {
                    key: "host=ch-1".to_owned(),
                    value: Some(61.2),
                    level: (!recovered).then_some(Severity::Critical),
                    firing: !recovered,
                },
                Listed { key: "host=ch-2".to_owned(), value: None, level: None, firing: false },
            ]
        },
    };
    let keys = Keys { public_url: "https://hune.example.org", max_series_listed: cap };
    render_text(ty, &keys, &alert, &row, &message, templates)
}

#[test]
fn an_empty_message_and_an_empty_line_give_the_fixed_text() {
    for ty in [ChannelType::Telegram, ChannelType::Discord, ChannelType::Email] {
        let none = Templates::default();
        let empty = Templates { message: Some(""), series_line: Some("") };
        for (kind, row_kind, word) in [
            (IncidentKind::Firing, RowKind::Opened, Word::Firing),
            (IncidentKind::Firing, RowKind::Raised, Word::Raised),
            (IncidentKind::Error, RowKind::Opened, Word::Error),
            (IncidentKind::Firing, RowKind::Recovered, Word::Recovered),
        ] {
            let a = template_case(ty, kind, row_kind, word, &none, 3).unwrap();
            let b = template_case(ty, kind, row_kind, word, &empty, 3).unwrap();
            assert_eq!(a, b, "{ty} {word:?}");
        }
    }
}

#[test]
fn a_message_keeps_the_lines_that_no_variable_gives() {
    let t = Templates { message: Some("{{word}} {{step}} {{level}} {{count}}"), series_line: None };
    // A `recovered` row keeps `until:` and `closed:`, and the series lines of the fixed form.
    let text =
        template_case(ChannelType::Telegram, IncidentKind::Firing, RowKind::Recovered, Word::Recovered, &t, 3).unwrap();
    assert_eq!(
        text,
        "RECOVERED 2 of 3 critical 2\nuntil: 2026-12-01T12:40:00.000Z\nclosed: alert disabled\n\
         - host=ch-1: 61.2%\n- host=ch-2: no value"
    );
    // An `error` incident keeps `reason:`, has no series line and no `and <M> more`; its count and its `max` are empty.
    let t = Templates { message: Some("{{count}}|{{max}}|{{max_key}}|{{since}}|{{at}}|{{link}}"), series_line: None };
    let text = template_case(ChannelType::Discord, IncidentKind::Error, RowKind::Opened, Word::Error, &t, 3).unwrap();
    assert_eq!(
        text,
        "0|||2026-12-01T12:03:00.000Z|2026-12-01T12:03:30.000Z|https://hune.example.org/alerts#alert=api-errors\n\
         reason: Query A failed\\: timeout"
    );
    // `and <M> more` stays with a Message, and the Line has the variables of the series.
    let t = Templates { message: Some("M"), series_line: Some("{{key}}={{value}} [{{level}}] {{label.host}}") };
    let text =
        template_case(ChannelType::Telegram, IncidentKind::Firing, RowKind::Opened, Word::Firing, &t, 1).unwrap();
    assert_eq!(text, "M\nhost=ch-1=61.2% [critical] ch-1\nand 1 more");
}

#[test]
fn the_variables_of_the_data_have_the_escape_of_the_type_and_the_text_of_the_author_has_none() {
    let t =
        Templates { message: Some("*{{title}}* {{uid}} {{max_key}}"), series_line: Some("_{{unit}}_ {{raw}} {{key}}") };
    let text = template_case(ChannelType::Discord, IncidentKind::Firing, RowKind::Opened, Word::Firing, &t, 3).unwrap();
    assert_eq!(text, "*API error rate* api\\-errors host=ch\\-1\n_percent_ 61.2 host=ch\\-1\n_percent_  host=ch\\-2");
    let text =
        template_case(ChannelType::Telegram, IncidentKind::Firing, RowKind::Opened, Word::Firing, &t, 3).unwrap();
    assert!(text.starts_with("*API error rate* api-errors host=ch-1\n"));
}

#[test]
fn a_message_above_the_limit_gives_no_text_and_the_limit_itself_is_allowed() {
    let at_limit = |n: usize| {
        // With two series and no listed line: the text is the Message, one line end and `and 2 more` of 10 units.
        let message = "x".repeat(n);
        let t = Templates { message: Some(&message), series_line: None };
        let r = template_case(ChannelType::Discord, IncidentKind::Firing, RowKind::Opened, Word::Firing, &t, 1);
        (message.len(), r)
    };
    let (_, ok) = at_limit(DISCORD_LIMIT - 11);
    let text = ok.unwrap();
    assert_eq!(units(&text), DISCORD_LIMIT);
    assert!(text.ends_with("\nand 2 more"));
    let (_, err) = at_limit(DISCORD_LIMIT - 10);
    let too_long = err.unwrap_err();
    assert_eq!(too_long.limit, DISCORD_LIMIT);
    assert_eq!(too_long.units(), DISCORD_LIMIT + 1);
    // `email` has no limit.
    let big = "x".repeat(10_000);
    let t = Templates { message: Some(&big), series_line: None };
    let text = template_case(ChannelType::Email, IncidentKind::Firing, RowKind::Opened, Word::Firing, &t, 1).unwrap();
    assert!(units(&text) > 10_000);
}

#[test]
fn the_fit_lists_fewer_series_with_a_line_and_counts_the_units_of_the_variables() {
    // A Line of 900 units on Discord: the text fits 1 line, not 2 (the Message and `and 1 more` take the rest).
    let line = "y".repeat(900);
    let t = Templates { message: Some("M"), series_line: Some(&line) };
    let text = template_case(ChannelType::Discord, IncidentKind::Firing, RowKind::Opened, Word::Firing, &t, 3).unwrap();
    assert_eq!(listed_lines(&text, &line), 2);
    let line = "y".repeat(1_000);
    let t = Templates { message: Some("M"), series_line: Some(&line) };
    let text = template_case(ChannelType::Discord, IncidentKind::Firing, RowKind::Opened, Word::Firing, &t, 3).unwrap();
    assert_eq!(listed_lines(&text, &line), 1);
    assert!(text.ends_with("\nand 1 more"));
    assert!(units(&text) <= DISCORD_LIMIT);
}

fn listed_lines(text: &str, line: &str) -> usize {
    text.lines().filter(|l| *l == line).count()
}
