// SPDX-License-Identifier: MIT OR Apache-2.0
//! The message texts of the channels: the vectors AL-N of 28.12 in their file of 32.3, and the rule of fit of 28.3
//! (AL-C11, AL-C12).
//!
//! Each case of `AL-N-messages.json` gives the type, the keys, the alert, the row and the facts of the render, or a
//! test send, and the expected text. The test fails on a member that it does not know and on a case with no expected
//! member (32.3, item 4).

use hune_core::alert::message::{
    AlertFacts, ChannelType, DISCORD_LIMIT, Keys, RowFacts, TELEGRAM_LIMIT, discord_escape, email_message,
    email_subject, message_text, test_text, units,
};
use hune_core::alert::state::{IncidentKind, LeaveReason, Listed, Message, RowKind, Word};
use hune_core::alert::{Level, LevelIs, Severity};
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

/// The text of a case, and its first line for the subject of an email.
fn render(c: &Case) -> String {
    let ty = parse::<ChannelType>(&c.ty);
    let keys = Keys { public_url: &c.keys.public_url, max_series_listed: c.keys.max_series_listed };
    if let Some(t) = &c.test {
        assert!(c.alert.is_none() && c.row.is_none() && c.message.is_none(), "{}: a test has no alert", c.id);
        return test_text(ty, &keys, &t.channel, time(&t.at));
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
    message_text(ty, &keys, &alert, &row, &message(m))
}

#[test]
fn the_vectors_al_n_of_28_12() {
    let file: File = serde_json::from_str(VECTORS).expect("the vector file reads");
    assert_eq!(file.id, "AL-N");
    for c in &file.cases {
        let expect = c.expect.as_ref().unwrap_or_else(|| panic!("{}: a case with no expected member", c.id));
        let text = render(c);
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
            assert_eq!(&email_subject(text.split('\n').next().unwrap_or("")), want, "{}: subject", c.id);
            checked = true;
        }
        if let Some(want) = &expect.message {
            let e = c.email.as_ref().unwrap_or_else(|| panic!("{}: an email case needs `email`", c.id));
            let at = time(&c.row.as_ref().expect("a row").at);
            assert_eq!(&email_message(&text, &e.from, &e.to, at, &e.id), want, "{}: message", c.id);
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
    assert_eq!(spec.len(), 22);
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
