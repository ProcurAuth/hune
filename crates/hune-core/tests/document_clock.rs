// SPDX-License-Identifier: MIT OR Apache-2.0
//! The panel type `clock` (4.33i): the fixture and its canonical form, the closed options, each range and each
//! grammar, the pattern vectors that the page also reads (FE-105), the members that a clock MUST NOT have, and the
//! rule of `reuse`. The type joins format 3 with no change of the version (4.42).

use hune_core::document::{
    ClockCountUnit, ClockMode, ClockPatternFault, ClockTick, ClockZoneFormat, FORMAT_VERSION, PanelData, PanelOptions,
    PanelType, TextEnum, check_clock_pattern, validate,
};
use hune_core::error::{ErrorCode, ValidationError};
use hune_core::limits::{MAX_CLOCK_PATTERN_BYTES, MAX_CLOCK_TARGET_BYTES, MAX_CLOCK_TEXT_CHARS};
use serde_json::{Value, json};

const FIXTURE: &[u8] = include_bytes!("../../../tests/fixtures/dashboards/clock_panel.json");
const VECTORS: &str = include_str!("../../../tests/frontend/vectors/FE-105-clock-patterns.json");
const DOC_FORMAT: &str = include_str!("../../../docs/02-format-and-storage.md");

fn invalid_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/dashboards/invalid")
}

fn errors_of(v: &Value) -> Vec<ValidationError> {
    validate(&serde_json::to_vec(v).unwrap(), None).err().unwrap_or_default()
}

fn base() -> Value {
    serde_json::from_slice(FIXTURE).unwrap()
}

/// The clock of the example of 4.33i: the panel 3 of the fixture, the third panel of the first section.
const P: &str = "/sections/0/panels/2";

fn options(v: &mut Value) -> &mut Value {
    &mut v["sections"][0]["panels"][2]["options"]
}

fn with(member: &str, value: Value) -> Value {
    let mut v = base();
    options(&mut v)[member] = value;
    v
}

fn expect(v: &Value, pointer: &str, code: ErrorCode) -> ValidationError {
    let e = errors_of(v);
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!((e[0].pointer.as_str(), e[0].code), (pointer, code), "{e:#?}");
    e.into_iter().next().unwrap()
}

fn clock_at(v: &Value, index: usize) -> hune_core::document::ClockOptions {
    let doc = validate(&serde_json::to_vec(v).unwrap(), None).unwrap_or_else(|e| panic!("{e:#?}"));
    let p = &doc.document().sections[0].panels[index];
    assert_eq!(p.panel_type, PanelType::Clock);
    match &p.options {
        PanelOptions::Clock(o) => o.clone(),
        other => panic!("not a clock: {other:?}"),
    }
}

/// Each file of `invalid/clock_*.json` has one error: its name, its code and its pointer (4.33i).
const REFUSALS: &[(&str, ErrorCode, &str)] = &[
    ("pattern_letter", ErrorCode::BadFormat, "/sections/0/panels/2/options/time_format"),
    ("pattern_65_bytes", ErrorCode::TooLarge, "/sections/0/panels/2/options/time_format"),
    ("pattern_empty_bracket", ErrorCode::BadFormat, "/sections/0/panels/2/options/date_format"),
    ("pattern_unclosed", ErrorCode::BadFormat, "/sections/0/panels/2/options/date_format"),
    ("zone_bad", ErrorCode::BadFormat, "/sections/0/panels/2/options/timezone"),
    ("zone_placeholder_mixed", ErrorCode::BadFormat, "/sections/0/panels/2/options/timezone"),
    ("target_bad_date", ErrorCode::BadFormat, "/sections/0/panels/2/options/target"),
    ("target_129_bytes", ErrorCode::TooLarge, "/sections/0/panels/2/options/target"),
    ("size_0", ErrorCode::OutOfRange, "/sections/0/panels/2/options/time_size"),
    ("size_201", ErrorCode::OutOfRange, "/sections/0/panels/2/options/date_size"),
    ("caption_empty", ErrorCode::OutOfRange, "/sections/0/panels/2/options/caption"),
    ("caption_257_chars", ErrorCode::TooLarge, "/sections/0/panels/2/options/caption"),
    ("background_bad", ErrorCode::BadFormat, "/sections/0/panels/2/options/background"),
    ("member_absent", ErrorCode::MissingMember, "/sections/0/panels/2/options"),
    ("member_unknown", ErrorCode::UnknownMember, "/sections/0/panels/2/options/zone_size"),
    ("has_data", ErrorCode::NotPermitted, "/sections/0/panels/2/data"),
    ("has_repeat", ErrorCode::NotPermitted, "/sections/0/panels/2/repeat"),
    ("reuse_of_clock", ErrorCode::BadReference, "/sections/0/panels/2/data/reuse/panel"),
];

#[test]
fn each_refusal_gives_its_one_error() {
    for (name, code, pointer) in REFUSALS {
        let bytes =
            std::fs::read(invalid_dir().join(format!("clock_{name}.json"))).unwrap_or_else(|e| panic!("{name}: {e}"));
        let e = validate(&bytes, None).unwrap_err();
        assert_eq!(e.len(), 1, "{name}: {e:#?}");
        assert_eq!((e[0].code, e[0].pointer.as_str()), (*code, *pointer), "{name}");
    }
    let mut files: Vec<String> = std::fs::read_dir(invalid_dir())
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().to_str().map(str::to_owned))
        .filter(|n| n.starts_with("clock_"))
        .collect();
    files.sort();
    let mut names: Vec<String> = REFUSALS.iter().map(|(n, _, _)| format!("clock_{n}.json")).collect();
    names.sort();
    assert_eq!(files, names, "a file that the table does not name, or a name with no file");
}

#[test]
fn the_messages_name_the_rule_and_the_value() {
    let read =
        |n: &str| validate(&std::fs::read(invalid_dir().join(format!("clock_{n}.json"))).unwrap(), None).unwrap_err();
    let e = read("pattern_letter");
    assert!(e[0].message.contains("letter x") && e[0].message.contains("position 7"), "{}", e[0].message);
    assert!(read("has_data")[0].message.contains("a clock panel has no query"));
    assert!(read("reuse_of_clock")[0].message.contains("a clock panel has no query"));
    assert!(read("zone_bad")[0].message.contains("UTC"));
}

#[test]
fn the_fixture_is_valid_and_canonical() {
    let doc = validate(FIXTURE, None).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(doc.bytes(), FIXTURE, "the golden canonical form");
    assert_eq!(doc.format_version(), FORMAT_VERSION);
    assert_eq!(FORMAT_VERSION, 3, "the type clock adds no format version (4.42)");
    assert_eq!(PanelType::Clock.as_str(), "clock");
    assert!(!PanelType::Clock.has_query() && !PanelType::Text.has_query() && PanelType::Table.has_query());
}

#[test]
fn the_typed_options_keep_their_values() {
    let v = base();
    let paris = clock_at(&v, 2);
    assert_eq!(paris.mode, ClockMode::Countdown);
    assert_eq!((paris.timezone.as_str(), paris.tick), ("Europe/Paris", ClockTick::Second));
    assert_eq!(paris.zone_format, Some(ClockZoneFormat::Name));
    assert_eq!((paris.target.as_deref(), paris.count_unit), (Some("$release_time"), ClockCountUnit::Dthms));
    assert_eq!((paris.caption.as_deref(), paris.edge_text.as_str()), (Some("Release"), "Done"));
    let limits = clock_at(&v, 3);
    assert_eq!((limits.time_size, limits.date_size), (Some(1), Some(200)));
    assert_eq!(limits.caption.as_ref().map(|c| c.chars().count()), Some(MAX_CLOCK_TEXT_CHARS));
    assert_eq!(limits.time_format.len(), MAX_CLOCK_PATTERN_BYTES);
    assert_eq!(limits.target.as_ref().map(String::len), Some(MAX_CLOCK_TARGET_BYTES));
    assert_eq!(limits.zone_format, Some(ClockZoneFormat::NameOffset));
    assert_eq!(limits.background.as_deref(), Some("#12345678"));
    let twelve = clock_at(&v, 4);
    assert_eq!(twelve.target.as_deref(), Some("2026-12-01 09:00:00"));
    let doc = validate(FIXTURE, None).unwrap();
    for (_, p) in doc.document().panels() {
        if p.panel_type == PanelType::Clock {
            assert!(matches!(p.data, PanelData::None));
            assert!(p.transforms.is_empty() && p.repeat.is_none());
        }
    }
}

#[test]
fn the_canonical_form_has_the_order_of_the_table() {
    let o = json!({
        "background": null, "font_mono": false, "edge_text": "x", "count_unit": "dthms", "target": null, "caption": null,
        "zone_format": "offset", "date_bold": true, "date_size": null, "date_format": "YYYY", "time_bold": false,
        "time_size": 10, "time_format": "HH", "tick": "dashboard", "timezone": "utc", "mode": "countup"
    });
    let mut v = base();
    *options(&mut v) = o;
    let doc = validate(&serde_json::to_vec(&v).unwrap(), None).unwrap();
    let text = String::from_utf8(doc.bytes().to_vec()).unwrap();
    let panel = &text[text.find("\"mode\": \"countup\"").unwrap()..];
    let order = [
        "\"mode\"",
        "\"timezone\"",
        "\"tick\"",
        "\"time_format\"",
        "\"time_size\"",
        "\"time_bold\"",
        "\"date_format\"",
        "\"date_size\"",
        "\"date_bold\"",
        "\"zone_format\"",
        "\"caption\"",
        "\"target\"",
        "\"count_unit\"",
        "\"edge_text\"",
        "\"font_mono\"",
        "\"background\"",
    ];
    let mut from = 0;
    for part in order {
        let at = panel[from..].find(part).unwrap_or_else(|| panic!("{part} after {from}"));
        from += at + part.len();
    }
    assert_eq!(validate(doc.bytes(), None).unwrap().bytes(), doc.bytes());
}

#[test]
fn the_options_are_closed_and_each_member_is_necessary() {
    let mut v = base();
    options(&mut v).as_object_mut().unwrap().insert("zone_bold".into(), json!(false));
    expect(&v, &format!("{P}/options/zone_bold"), ErrorCode::UnknownMember);
    for member in options(&mut base()).as_object().unwrap().keys() {
        let mut v = base();
        options(&mut v).as_object_mut().unwrap().remove(member);
        expect(&v, &format!("{P}/options"), ErrorCode::MissingMember);
    }
    expect(&with("mode", json!("clock")), &format!("{P}/options/mode"), ErrorCode::BadFormat);
    expect(&with("tick", json!("minute")), &format!("{P}/options/tick"), ErrorCode::BadFormat);
    expect(&with("zone_format", json!("abbv")), &format!("{P}/options/zone_format"), ErrorCode::BadFormat);
    expect(&with("count_unit", json!("s")), &format!("{P}/options/count_unit"), ErrorCode::BadFormat);
    expect(&with("time_bold", json!("true")), &format!("{P}/options/time_bold"), ErrorCode::WrongType);
}

#[test]
fn a_type_name_with_one_more_letter_is_bad_format() {
    let mut v = base();
    v["sections"][0]["panels"][2]["type"] = json!("clocks");
    let e = errors_of(&v);
    assert!(e.iter().any(|e| e.pointer == format!("{P}/type") && e.code == ErrorCode::BadFormat), "{e:#?}");
}

#[test]
fn each_size_has_its_bounds() {
    for member in ["time_size", "date_size"] {
        for ok in [json!(1), json!(200), json!(60), Value::Null] {
            assert!(errors_of(&with(member, ok.clone())).is_empty(), "{member} {ok}");
        }
        for bad in [json!(0), json!(201), json!(-1)] {
            expect(&with(member, bad), &format!("{P}/options/{member}"), ErrorCode::OutOfRange);
        }
        for bad in [json!(1.5), json!("12"), json!(true)] {
            expect(&with(member, bad), &format!("{P}/options/{member}"), ErrorCode::WrongType);
        }
    }
}

#[test]
fn the_texts_have_their_bounds() {
    let n = MAX_CLOCK_TEXT_CHARS;
    for ok in ["a".repeat(n), "é".repeat(n), "tab\there".to_owned()] {
        assert!(errors_of(&with("caption", json!(ok))).is_empty());
        assert!(errors_of(&with("edge_text", json!(ok))).is_empty());
    }
    assert!(errors_of(&with("edge_text", json!(""))).is_empty());
    expect(&with("edge_text", json!("a".repeat(n + 1))), &format!("{P}/options/edge_text"), ErrorCode::TooLarge);
    expect(&with("caption", json!("é".repeat(n + 1))), &format!("{P}/options/caption"), ErrorCode::TooLarge);
    expect(&with("caption", json!("")), &format!("{P}/options/caption"), ErrorCode::OutOfRange);
    for bad in ["a\nb", "a\u{0}b", "a\u{7f}b", "a\rb"] {
        expect(&with("caption", json!(bad)), &format!("{P}/options/caption"), ErrorCode::BadFormat);
        expect(&with("edge_text", json!(bad)), &format!("{P}/options/edge_text"), ErrorCode::BadFormat);
    }
    expect(&with("caption", json!(7)), &format!("{P}/options/caption"), ErrorCode::WrongType);
}

#[test]
fn the_zone_is_a_fixed_value_a_name_or_one_placeholder() {
    for ok in [
        "browser",
        "utc",
        "dashboard",
        "Europe/Paris",
        "America/Argentina/Buenos_Aires",
        "Etc/GMT+5",
        "$tz",
        "${tz}",
        "$a_1",
    ] {
        assert!(errors_of(&with("timezone", json!(ok))).is_empty(), "{ok}");
    }
    for bad in [
        "UTC",
        "GMT",
        "",
        "Europe/",
        "Europe/New York",
        "$a$b",
        "x$a",
        "$",
        "${}",
        "${a:text}",
        "Browser",
        "$a b",
        "europe",
    ] {
        expect(&with("timezone", json!(bad)), &format!("{P}/options/timezone"), ErrorCode::BadFormat);
    }
    expect(&with("timezone", json!(3)), &format!("{P}/options/timezone"), ErrorCode::WrongType);
}

#[test]
fn a_placeholder_name_has_1_to_64_characters_as_a_variable_name_does() {
    for n in [1, 63, 64] {
        for form in [format!("${}", "a".repeat(n)), format!("${{{}}}", "a".repeat(n))] {
            assert!(errors_of(&with("timezone", json!(form))).is_empty(), "{form}");
        }
    }
    for form in [format!("${}", "a".repeat(65)), format!("${{{}}}", "a".repeat(65))] {
        expect(&with("timezone", json!(form)), &format!("{P}/options/timezone"), ErrorCode::BadFormat);
    }
}

#[test]
fn the_message_of_a_control_character_in_a_pattern_gives_its_place() {
    for (pattern, at) in [("H\tH", 1), ("\u{7f}", 0), ("[a\nb]", 2), ("HH:\u{0}", 3)] {
        for member in ["time_format", "date_format"] {
            let e = expect(&with(member, json!(pattern)), &format!("{P}/options/{member}"), ErrorCode::BadFormat);
            assert!(e.message.contains(&format!("control character at position {at}")), "{pattern:?}: {}", e.message);
        }
    }
}

#[test]
fn the_target_follows_the_grammar_or_has_a_placeholder() {
    for ok in [
        "2026-12-01T09:00:00",
        "2026-12-01 09:00:00",
        "2028-02-29T23:59:59",
        "1970-01-01T00:00:00",
        "2099-12-31T23:59:59",
        "$x",
        "a $x b",
    ] {
        assert!(errors_of(&with("target", json!(ok))).is_empty(), "{ok}");
    }
    assert!(errors_of(&with("target", Value::Null)).is_empty());
    for bad in [
        "2026-02-29T00:00:00",
        "2026-13-01T00:00:00",
        "2026-00-10T00:00:00",
        "2026-04-31T00:00:00",
        "2026-12-01T24:00:00",
        "2026-12-01T09:60:00",
        "2026-12-01T09:00:60",
        "1969-12-31T23:59:59",
        "2100-01-01T00:00:00",
        "2026-12-01T09:00",
        "2026-12-01T09:00:00Z",
        "2026-12-01T09:00:00+01:00",
        "2026-12-01",
        "now",
        " 2026-12-01T09:00:00",
    ] {
        expect(&with("target", json!(bad)), &format!("{P}/options/target"), ErrorCode::BadFormat);
    }
    // An empty text has no `$`, so it has to match the grammar (4.33i, rule 5).
    expect(&with("target", json!("")), &format!("{P}/options/target"), ErrorCode::BadFormat);
    let at = |n: usize| format!("${}", "a".repeat(n - 1));
    assert!(errors_of(&with("target", json!(at(MAX_CLOCK_TARGET_BYTES)))).is_empty());
    expect(&with("target", json!(at(MAX_CLOCK_TARGET_BYTES + 1))), &format!("{P}/options/target"), ErrorCode::TooLarge);
}

#[test]
fn the_background_is_a_colour_of_4_19() {
    for ok in [
        "red",
        "semi-dark-blue",
        "text",
        "transparent",
        "#abc",
        "#aabbcc",
        "#aabbccdd",
        "rgb(1, 2, 3)",
        "rgba(1, 2, 3, 0.5)",
    ] {
        assert!(errors_of(&with("background", json!(ok))).is_empty(), "{ok}");
    }
    for bad in ["chartreuse", "", "#abcd1", "rgb(1,2,3)", "#ff0000; position: fixed", "red "] {
        expect(&with("background", json!(bad)), &format!("{P}/options/background"), ErrorCode::BadFormat);
    }
}

// ---------------------------------------------------------- patterns (FE-105)

fn fault_name(f: ClockPatternFault) -> &'static str {
    match f {
        ClockPatternFault::Letter => "letter",
        ClockPatternFault::Unclosed => "unclosed",
        ClockPatternFault::EmptyBracket => "empty_bracket",
        ClockPatternFault::LoneClose => "lone_close",
        ClockPatternFault::Control => "control",
    }
}

#[test]
fn the_pattern_vectors_give_the_verdict_of_the_grammar() {
    let v: Value = serde_json::from_str(VECTORS).unwrap();
    let valid = v["valid"].as_array().unwrap();
    assert_eq!(valid.len(), 40);
    for item in valid {
        let p = item["pattern"].as_str().unwrap();
        assert!(check_clock_pattern(p).is_ok(), "{p:?}");
        for member in ["time_format", "date_format"] {
            assert!(errors_of(&with(member, json!(p))).is_empty(), "{member} {p:?}");
        }
    }
    let invalid = v["invalid"].as_array().unwrap();
    assert!(invalid.len() >= 29);
    for item in invalid {
        let p = item["pattern"].as_str().unwrap();
        let c = item["char"].as_str().unwrap().chars().next().unwrap();
        let at = usize::try_from(item["at"].as_u64().unwrap()).unwrap();
        let got = check_clock_pattern(p).unwrap_err();
        assert_eq!((fault_name(got.0), got.1, got.2), (item["fault"].as_str().unwrap(), at, c), "{p:?}");
        for member in ["time_format", "date_format"] {
            let e = errors_of(&with(member, json!(p)));
            assert_eq!(e.len(), 1, "{p:?}: {e:#?}");
            assert_eq!(
                (e[0].pointer.as_str(), e[0].code),
                (format!("{P}/options/{member}").as_str(), ErrorCode::BadFormat),
                "{p:?}"
            );
        }
    }
    for item in v["length"].as_array().unwrap() {
        let p = item["pattern"].as_str().unwrap();
        assert_eq!(p.len(), usize::try_from(item["bytes"].as_u64().unwrap()).unwrap());
        let e = errors_of(&with("time_format", json!(p)));
        match item["fault"].as_str() {
            None => assert!(e.is_empty(), "{e:#?}"),
            Some(_) => assert_eq!((e[0].code, e.len()), (ErrorCode::TooLarge, 1), "{e:#?}"),
        }
    }
    expect(&with("time_format", json!("")), &format!("{P}/options/time_format"), ErrorCode::OutOfRange);
    expect(&with("date_format", json!(5)), &format!("{P}/options/date_format"), ErrorCode::WrongType);
}

// ------------------------------------------------------ a panel with no query

#[test]
fn a_clock_gives_not_permitted_for_each_query_member_at_once() {
    let mut v = base();
    let p = &mut v["sections"][0]["panels"][2];
    p["data"] = json!({"reuse": {"panel": 1, "with_transforms": false}});
    p["transforms"] = json!([]);
    p["fields"] = json!({"defaults": {}, "overrides": []});
    p["repeat"] = json!({"variable": "region", "direction": "h"});
    let e = errors_of(&v);
    let got: Vec<_> = e.iter().map(|e| (e.pointer.as_str(), e.code)).collect();
    for member in ["data", "transforms", "fields", "repeat"] {
        let pointer = format!("{P}/{member}");
        assert!(got.contains(&(pointer.as_str(), ErrorCode::NotPermitted)), "{member}: {e:#?}");
    }
    assert_eq!(e.len(), 4, "{e:#?}");
}

#[test]
fn a_repeated_section_can_hold_a_clock() {
    // 4.33i, rule 2: a clock does not repeat, and a section that repeats can hold it.
    let mut v = base();
    v["variables"] = json!([{
        "kind": "custom", "name": "host", "label": null, "hide": "none",
        "options": [{"text": "Alpha", "value": "a"}, {"text": "Bravo", "value": "b"}],
        "multi": true, "include_all": true, "all_value": null, "default": ["$__all"]
    }]);
    v["sections"][0]["title"] = json!("Host ${host}");
    v["sections"][0]["repeat"] = json!({"variable": "host"});
    let e = errors_of(&v);
    assert!(e.is_empty(), "{e:#?}");
    // The same section with a clock that repeats gives the refusal of the clock.
    v["sections"][0]["panels"][2]["repeat"] = json!({"variable": "host", "direction": "h"});
    let e = errors_of(&v);
    assert!(e.iter().any(|e| e.pointer == format!("{P}/repeat") && e.code == ErrorCode::NotPermitted), "{e:#?}");
}

#[test]
fn a_clock_has_the_ids_the_places_and_the_links_of_every_panel() {
    let mut v = base();
    v["sections"][0]["panels"][2]["id"] = json!(2);
    let e = errors_of(&v);
    assert!(e.iter().any(|e| e.code == ErrorCode::NotUnique), "{e:#?}");
    let mut v = base();
    v["sections"][0]["panels"][2]["grid"]["w"] = json!(25);
    expect(&v, &format!("{P}/grid/w"), ErrorCode::OutOfRange);
    let mut v = base();
    v["sections"][0]["panels"][2]["links"] =
        json!([{"title": "x", "url": "https://example.com", "target_blank": false}]);
    assert!(errors_of(&v).is_empty());
}

#[test]
fn the_constants_of_the_table_of_4_35_are_in_the_document() {
    for (name, value) in [
        ("MAX_CLOCK_PATTERN_BYTES", MAX_CLOCK_PATTERN_BYTES),
        ("MAX_CLOCK_TEXT_CHARS", MAX_CLOCK_TEXT_CHARS),
        ("MAX_CLOCK_TARGET_BYTES", MAX_CLOCK_TARGET_BYTES),
    ] {
        let row =
            DOC_FORMAT.lines().find(|l| l.starts_with(&format!("| `{name}` |"))).unwrap_or_else(|| panic!("{name}"));
        assert!(row.contains(&format!("| {value} |")), "{row}");
    }
}
