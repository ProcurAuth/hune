// SPDX-License-Identifier: MIT OR Apache-2.0
//! Parity of the page and of the server for the Message template and the folder id.
//!
//! The page and this test read the same two vector files: `tests/frontend/vectors/FE-210-alert-message.json` (28.3
//! rules 18 to 31, AL-V73 to AL-V76, AL-N23 to AL-N30) and `tests/frontend/vectors/FE-211-folder-id.json` (22.17
//! rule 6, B814, B815). Each case must give the same result in the Rust code of `hune-core` as in the JavaScript of
//! the page. A file with a member that this test does not know fails the test.

use hune_core::alert::folder::{FolderIdFault, derive_folder_id, name_matches_folder};
use hune_core::alert::message::{
    AlertFacts, ChannelType, Keys, RowFacts, Templates, alert_test_text, render_text, subject_fallback, subject_line,
    units,
};
use hune_core::alert::state::{IncidentKind, Listed, Message, RowKind, Word};
use hune_core::alert::template::{
    MESSAGE_KEPT_UNITS, Member, Variable, parse as parse_template, template_limit, variable_bound, worst_units,
};
use hune_core::alert::{
    AlertConfig, ChannelFacts, ChannelRole, Severity, SourceChecks, read_stored_alert, validate_alert,
};
use hune_core::document::TextEnum;
use hune_core::error::ValidationError;
use hune_core::ids::FolderId;
use hune_core::sql::Dialect;
use hune_core::time::UtcMillis;
use hune_core::units::value_text;
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn read(name: &str) -> Value {
    let path = format!("{}/../../tests/frontend/vectors/{name}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_else(|| panic!("{v}: no text member {key}"))
}

/// The members of a case object. The test fails on a member that it does not know.
fn closed(case: &Value, allowed: &[&str]) {
    for key in case.as_object().expect("a case is an object").keys() {
        assert!(allowed.contains(&key.as_str()), "{}: unknown member {key}", case["id"]);
    }
}

fn ty_of(name: &str) -> ChannelType {
    ChannelType::parse(name).unwrap_or_else(|| panic!("a channel type: {name}"))
}

fn member_of(name: &str) -> Member {
    match name {
        "message" => Member::Message,
        "series_line" => Member::SeriesLine,
        other => panic!("a member: {other}"),
    }
}

fn time(s: &str) -> UtcMillis {
    UtcMillis::parse_rfc3339(s).unwrap_or_else(|| panic!("a time: {s}"))
}

// ------------------------------------------------------------------ the alert document with a template

/// The facts of the blocks `channel` and of the source that the class C checks read.
struct Config(Vec<(String, ChannelType)>);

impl AlertConfig for Config {
    fn source(&self, _: &str) -> Option<SourceChecks<'_>> {
        Some(SourceChecks::Sql(Dialect::ClickHouse))
    }

    fn channel(&self, name: &str) -> Option<ChannelFacts> {
        self.0.iter().find(|(n, _)| n == name).map(|(_, kind)| ChannelFacts { kind: *kind, role: ChannelRole::Fixed })
    }

    fn min_interval_ms(&self) -> u64 {
        1_000
    }
}

/// The bytes of an alert that has one escalation step for each channel, and the member `member` set to `text`.
fn document(member: &str, text: &str, channels: &[(String, ChannelType)]) -> Vec<u8> {
    let steps: Vec<Value> = channels
        .iter()
        .enumerate()
        .map(|(i, (name, _))| json!({"after": if i == 0 { "0m".to_owned() } else { format!("{}m", i * 10) }, "channels": [name]}))
        .collect();
    let mut doc = json!({
        "format_version": 1, "uid": "orders-backlog", "title": "Orders backlog", "enabled": true, "unit": "percent",
        "every": "1m",
        "queries": [{"ref": "A", "source": "logs", "format": "table", "sql": ["SELECT host, v FROM t"],
                     "time_from": "now-5m", "min_interval": null, "max_data_points": 1}],
        "expressions": [{"ref": "B", "kind": "threshold", "input": "A",
                         "steps": [{"severity": "warning", "is": "above", "values": [20]}]}],
        "condition": "B", "fire_after": null, "keep_firing_for": null, "if_no_data": "error", "if_error": "error",
        "notify": steps
    });
    doc[member] = json!(text);
    serde_json::to_vec(&doc).unwrap()
}

fn of_member<'a>(errors: &'a [ValidationError], member: &str) -> Vec<&'a ValidationError> {
    let pointer = format!("/{member}");
    errors.iter().filter(|e| e.pointer == pointer).collect()
}

// ------------------------------------------------------------------ FE-210

const FILE_210: &str = "FE-210-alert-message.json";

#[test]
fn fe_210_the_file_is_closed_and_the_bounds_are_the_table_of_rule_27() {
    let f = read(FILE_210);
    closed(&f, &["id", "paragraph", "note", "limits", "stay", "bounds", "sizes", "refusals", "grammar", "render"]);
    assert_eq!(f["stay"], MESSAGE_KEPT_UNITS);
    for (name, ty) in [("discord", ChannelType::Discord), ("telegram", ChannelType::Telegram)] {
        assert_eq!(f["limits"][name].as_u64().map(|n| n as usize), template_limit(ty), "limit of {name}");
        let table = f["bounds"][name].as_object().unwrap_or_else(|| panic!("no bounds of {name}"));
        let mut seen = BTreeSet::new();
        for (variable, bound) in table {
            let v = if variable == "label" { Variable::Label("a") } else { Variable::parse(variable).unwrap() };
            assert_eq!(bound.as_u64().map(|n| n as usize), variable_bound(&v, ty), "{name} {variable}");
            seen.insert(variable.as_str());
        }
        assert_eq!(seen.len(), 16, "the table of {name} has 16 variables");
    }
    assert_eq!(f["limits"].as_object().unwrap().len(), 2);
}

#[test]
fn fe_210_the_worst_case_size_of_each_template_for_each_type() {
    let f = read(FILE_210);
    let cases = f["sizes"].as_array().unwrap();
    for c in cases {
        closed(c, &["id", "vector", "member", "template", "type", "size"]);
        let member = member_of(str_of(c, "member"));
        let template = parse_template(str_of(c, "template"), member).unwrap_or_else(|e| panic!("{}: {e:?}", c["id"]));
        let got = worst_units(member, &template, ty_of(str_of(c, "type")));
        assert_eq!(got.map(|n| n as u64), c["size"].as_u64(), "{}", c["id"]);
    }
    assert_eq!(cases.len(), 14);
}

#[test]
fn fe_210_the_length_refusals_have_the_same_code_pointer_and_sentence() {
    let f = read(FILE_210);
    let cases = f["refusals"].as_array().unwrap();
    for c in cases {
        closed(c, &["id", "vector", "member", "template", "channels", "error", "note"]);
        let member = str_of(c, "member");
        let channels: Vec<(String, ChannelType)> = c["channels"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| (str_of(x, "name").to_owned(), ty_of(str_of(x, "type"))))
            .collect();
        let bytes = document(member, str_of(c, "template"), &channels);
        let got = match validate_alert(&bytes, None, &Config(channels)) {
            Ok(_) => Vec::new(),
            Err(errors) => of_member(&errors, member)
                .into_iter()
                .map(|e| (e.code.as_str().to_owned(), e.pointer.clone(), e.message.clone()))
                .collect(),
        };
        match c["error"].as_object() {
            None => assert!(got.is_empty(), "{}: {got:?}", c["id"]),
            Some(e) => {
                let want = (
                    e["code"].as_str().unwrap().to_owned(),
                    e["pointer"].as_str().unwrap().to_owned(),
                    e["message"].as_str().unwrap().to_owned(),
                );
                assert_eq!(got, vec![want], "{}", c["id"]);
            }
        }
    }
    assert_eq!(cases.len(), 8);
}

#[test]
fn fe_210_the_grammar_gives_the_same_code_line_and_column() {
    let f = read(FILE_210);
    let cases = f["grammar"].as_array().unwrap();
    for c in cases {
        closed(c, &["id", "vector", "member", "template", "errors", "note"]);
        let member = str_of(c, "member");
        let bytes = document(member, str_of(c, "template"), &[("ops".to_owned(), ChannelType::Telegram)]);
        let got: Vec<Value> = match read_stored_alert(&bytes, None) {
            Ok(_) => Vec::new(),
            Err(errors) => of_member(&errors, member)
                .into_iter()
                .map(|e| json!({"code": e.code.as_str(), "line": e.line, "column": e.column}))
                .collect(),
        };
        assert_eq!(Value::Array(got), c["errors"], "{}", c["id"]);
    }
    assert_eq!(cases.len(), 12);
}

// ------------------------------------------------------------------ the render

/// The facts of a row of the vector file, as the Rust renderer reads them.
struct Row {
    alert_title: String,
    uid: String,
    unit: String,
    link_base: String,
    at: UtcMillis,
    kind: RowKind,
    message: Message,
}

fn row_of(input: &Value) -> Row {
    closed(
        input,
        &[
            "kind",
            "row",
            "word",
            "level",
            "step",
            "since",
            "at",
            "title",
            "uid",
            "unit",
            "link",
            "max_listed",
            "series",
            "until",
            "reason",
        ],
    );
    let uid = str_of(input, "uid").to_owned();
    let link = str_of(input, "link");
    let (base, tail) = link.split_once("/alerts#alert=").unwrap_or_else(|| panic!("a link of an alert: {link}"));
    assert_eq!(tail, uid, "the link names the alert");
    // `TEST` is the word of a test of the editor: no row holds it (28.10), and the renderer sets it itself.
    let word = match str_of(input, "word") {
        "TEST" => Word::Firing,
        other => Word::parse(other).unwrap_or_else(|| panic!("a word: {other}")),
    };
    let unit = str_of(input, "unit").to_owned();
    let series = input["series"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            closed(s, &["key", "value_text", "raw", "level", "clearing"]);
            let value = s["raw"].as_f64();
            // The text of the value must be the text that the Rust code makes from the number.
            match value {
                Some(v) => assert_eq!(str_of(s, "value_text"), value_text(v, &unit), "{s}"),
                None => assert_eq!(str_of(s, "value_text"), "no value", "{s}"),
            }
            let clearing = s["clearing"].as_bool().unwrap();
            let level = Severity::parse(str_of(s, "level")).unwrap();
            // A series that clears has no level part, and no series of RECOVERED has one (28.3 rule 10).
            let part = (!clearing && word != Word::Recovered).then_some(level);
            Listed { key: str_of(s, "key").to_owned(), value, level: part, firing: !clearing }
        })
        .collect();
    let step = &input["step"];
    Row {
        alert_title: str_of(input, "title").to_owned(),
        uid,
        unit,
        link_base: base.to_owned(),
        at: time(str_of(input, "at")),
        kind: RowKind::parse(str_of(input, "row")).unwrap_or(RowKind::Opened),
        message: Message {
            word,
            level: Severity::parse(str_of(input, "level")).unwrap(),
            kind: IncidentKind::parse(str_of(input, "kind")).unwrap(),
            step: step["k"].as_u64().unwrap() as u8,
            steps: step["n"].as_u64().unwrap() as u8,
            opened_at: time(str_of(input, "since")),
            closed_at: input["until"].as_str().map(time),
            closed_by: None,
            reason: input["reason"].as_str().map(str::to_owned),
            series,
        },
    }
}

#[test]
fn fe_210_the_rendered_texts_are_the_same() {
    let f = read(FILE_210);
    let cases = f["render"].as_array().unwrap();
    for c in cases {
        closed(c, &["id", "vector", "type", "message", "series_line", "input", "subject", "expect", "note"]);
        let id = &c["id"];
        let ty = ty_of(str_of(c, "type"));
        let input = &c["input"];
        let row = row_of(input);
        let keys = Keys { public_url: &row.link_base, max_series_listed: input["max_listed"].as_u64().unwrap() as u32 };
        let templates = Templates { message: c["message"].as_str(), series_line: c["series_line"].as_str() };
        let text = if str_of(input, "row") == "test" {
            // The test of the editor (28.10 rule 6): the draft has `step.n` steps and the sample series.
            let channels: Vec<(String, ChannelType)> =
                (0..row.message.steps).map(|i| (format!("ops-{i}"), ChannelType::Telegram)).collect();
            let mut bytes = document("message", "x", &channels);
            let mut doc: Value = serde_json::from_slice(&bytes).unwrap();
            let object = doc.as_object_mut().unwrap();
            object.remove("message");
            for (name, text) in [("message", c["message"].as_str()), ("series_line", c["series_line"].as_str())] {
                if let Some(t) = text {
                    object.insert(name.to_owned(), json!(t));
                }
            }
            doc["title"] = json!(row.alert_title);
            doc["uid"] = json!(row.uid);
            doc["unit"] = json!(row.unit);
            bytes = serde_json::to_vec(&doc).unwrap();
            let alert = read_stored_alert(&bytes, None).unwrap_or_else(|e| panic!("{id}: {e:?}")).alert.alert().clone();
            alert_test_text(&alert, ty, &keys, row.at).unwrap_or_else(|e| panic!("{id}: too long {}", e.text))
        } else {
            let facts = AlertFacts {
                uid: &row.uid,
                title: Some(&row.alert_title),
                folder: None,
                unit: &row.unit,
                first_level: None,
            };
            let facts_row = RowFacts { kind: row.kind, incident: "", channel: "", at: row.at };
            render_text(ty, &keys, &facts, &facts_row, &row.message, &templates)
                .unwrap_or_else(|e| panic!("{id}: too long {}", e.text))
        };
        assert_eq!(text, str_of(c, "expect"), "{id}");
        if ty == ChannelType::Email {
            let fallback = subject_fallback(row.message.level, row.message.word.as_str(), &row.uid);
            assert_eq!(subject_line(&text, &fallback), str_of(c, "subject"), "{id}: the subject");
        } else {
            assert!(c.get("subject").is_none(), "{id}: only an email has a subject");
        }
        assert!(units(&text) > 0);
    }
    assert_eq!(cases.len(), 16);
}

// ------------------------------------------------------------------ FE-211

const FILE_211: &str = "FE-211-folder-id.json";

/// The id of a name, or the fault. The page and the server read the name as typed, with no space at its ends.
fn derive(name: &str) -> Result<String, FolderIdFault> {
    derive_folder_id(name)
}

/// The folder that a name matches: the first folder whose id or title equals the name, in lower case.
fn matching<'a>(name: &str, folders: &'a [Value]) -> Option<&'a Value> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    folders.iter().find(|f| name_matches_folder(name, str_of(f, "id"), str_of(f, "title")))
}

fn can_write(folder: &Value) -> bool {
    folder["access"]["write"] == true && folder["read_only"] == false
}

/// The state of the Folder field for a name, as `folderState` of the page gives it, from the functions of the server.
fn state(name: &str, folders: &[Value]) -> Value {
    let text = name.trim();
    if text.is_empty() {
        return json!("empty");
    }
    if let Some(found) = matching(text, folders) {
        let kind = if can_write(found) { "existing" } else { "no_right" };
        return json!({"kind": kind, "folderId": found["id"]});
    }
    let id = match derive(text) {
        Ok(id) => id,
        Err(FolderIdFault::NoId) => return json!({"kind": "error", "error": "no_id"}),
        Err(FolderIdFault::TooLong(_)) => return json!({"kind": "error", "error": "too_long"}),
    };
    assert!(FolderId::parse(&id).is_ok(), "a derived id is a folder id: {id}");
    if let Some(same) = folders.iter().find(|f| str_of(f, "id") == id) {
        let kind = if can_write(same) { "clash" } else { "no_right" };
        return json!({"kind": kind, "folderId": same["id"]});
    }
    // The title of a folder has 1 to 256 characters (4.41).
    if text.chars().count() > 256 {
        return json!({"kind": "error", "error": "title_long"});
    }
    json!({"kind": "new", "id": id, "title": text})
}

#[test]
fn fe_211_the_folder_ids_the_matches_and_the_states_are_the_same() {
    let f = read(FILE_211);
    closed(&f, &["id", "paragraph", "note", "folders", "cases"]);
    let folders = f["folders"].as_array().unwrap();
    let cases = f["cases"].as_array().unwrap();
    let (mut derived, mut matched, mut states) = (0, 0, 0);
    for c in cases {
        closed(c, &["id", "fn", "name", "expect", "vector", "note"]);
        let (id, name) = (&c["id"], str_of(c, "name"));
        match str_of(c, "fn") {
            "deriveFolderId" => {
                derived += 1;
                // The page returns the id with no cut and no check: the empty text for no id. The server refuses
                // an id of more than 40 characters, and it never cuts it.
                let want = str_of(c, "expect");
                match derive(name) {
                    Ok(got) => assert_eq!(got, want, "{id}"),
                    Err(FolderIdFault::NoId) => assert_eq!(want, "", "{id}"),
                    Err(FolderIdFault::TooLong(n)) => {
                        assert_eq!(want.chars().count(), n, "{id}: the length of the id");
                        assert!(want.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-'), "{id}: {want}");
                    }
                }
            }
            "matchFolder" => {
                matched += 1;
                assert_eq!(
                    matching(name, folders).map(|x| x["id"].clone()).unwrap_or(Value::Null),
                    c["expect"],
                    "{id}"
                );
            }
            "folderState" => {
                states += 1;
                assert_eq!(state(name, folders), c["expect"], "{id}");
            }
            other => panic!("{id}: unknown function {other}"),
        }
    }
    assert_eq!((derived, matched, states), (10, 5, 16));
    assert_eq!(cases.len(), 31);
}
