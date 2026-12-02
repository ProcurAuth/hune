// SPDX-License-Identifier: MIT OR Apache-2.0
//! The alert document (sections 22 and 23): the worked example of 22.23, the vectors AL-V of 23.27, the canonical
//! form and the etag (22.7), the steps of 22.4, the reader chain of 22.8 and the limits of 22.22 and 23.23.

use hune_core::alert::{
    ALERT_FORMAT_VERSION, AlertConfig, ExpressionBody, FailureOption, LevelIs, Severity, SourceChecks, check_class_c,
    folder_gone, read_stored_alert, validate_alert,
};
use hune_core::error::{ErrorCode, ValidationError};
use hune_core::ids::Uid;
use hune_core::limits::*;
use hune_core::sql::Dialect;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const FIXTURE: &[u8] = include_bytes!("../../../tests/fixtures/alerts/api-errors.alert.json");
const SPEC: &str = include_str!("../../../docs/09-alerting.md");

/// The configuration of 23.27: the source `logs` (kind `clickhouse`), the source `metrics` (kind `prometheus`), the
/// channels `ops-telegram` and `portal-oncall`, and `alerting.min_interval` = `30s`.
struct Config;

impl AlertConfig for Config {
    fn source(&self, id: &str) -> Option<SourceChecks<'_>> {
        match id {
            "logs" => Some(SourceChecks::Sql(Dialect::ClickHouse)),
            "metrics" => Some(SourceChecks::Prometheus),
            _ => None,
        }
    }

    fn has_channel(&self, name: &str) -> bool {
        matches!(name, "ops-telegram" | "portal-oncall")
    }

    fn min_interval_ms(&self) -> u64 {
        30_000
    }
}

fn location() -> Uid {
    Uid::parse("api-errors").unwrap()
}

fn base() -> Value {
    serde_json::from_slice(FIXTURE).unwrap()
}

fn check(v: &Value) -> Result<hune_core::alert::ValidatedAlert, Vec<ValidationError>> {
    validate_alert(&serde_json::to_vec(v).unwrap(), Some(&location()), &Config)
}

/// Gives each error as (code, pointer, column).
fn errors(v: &Value) -> Vec<(String, String, Option<u32>)> {
    match check(v) {
        Ok(_) => Vec::new(),
        Err(e) => e.into_iter().map(|e| (e.code.as_str().to_owned(), e.pointer, e.column)).collect(),
    }
}

fn at<'a>(v: &'a mut Value, pointer: &str) -> &'a mut Value {
    v.pointer_mut(pointer).unwrap_or_else(|| panic!("no member {pointer}"))
}

fn set(v: &mut Value, pointer: &str, value: Value) {
    *at(v, pointer) = value;
}

/// `add P = v`: adds a member to an object, or appends an item to an array.
fn add(v: &mut Value, pointer: &str, value: Value) {
    let (parent, last) = pointer.rsplit_once('/').unwrap();
    match at(v, parent) {
        Value::Object(m) => {
            m.insert(last.to_owned(), value);
        }
        Value::Array(a) => {
            assert_eq!(last.parse::<usize>().unwrap(), a.len(), "{pointer}");
            a.push(value);
        }
        other => panic!("{parent} is {other}"),
    }
}

fn remove(v: &mut Value, pointer: &str) {
    let (parent, last) = pointer.rsplit_once('/').unwrap();
    at(v, parent).as_object_mut().unwrap().remove(last).unwrap();
}

/// A level written `severity is values` (23.27).
fn lv(severity: &str, is: &str, values: &[f64]) -> Value {
    json!({ "severity": severity, "is": is, "values": values })
}

type Expect = &'static [(&'static str, &'static str, Option<u32>)];

/// The vectors AL-V of 23.27. Each vector changes the base alert and gives the errors in the order of the result.
#[allow(clippy::type_complexity)]
fn vectors() -> Vec<(&'static str, Box<dyn Fn(&mut Value)>, Expect)> {
    const MATH: &str = "/expressions/1/expression";
    const STEPS: &str = "/expressions/2/steps";
    vec![
        ("AL-V01", Box::new(|_| {}), &[]),
        ("AL-V02", Box::new(|v| set(v, "/format_version", json!(2))), &[("format_version", "/format_version", None)]),
        ("AL-V03", Box::new(|v| add(v, "/severity", json!("critical"))), &[("unknown_member", "/severity", None)]),
        ("AL-V04", Box::new(|v| remove(v, "/if_error")), &[("missing_member", "/if_error", None)]),
        ("AL-V05", Box::new(|v| set(v, "/if_no_data", json!("nodata"))), &[("bad_format", "/if_no_data", None)]),
        ("AL-V06", Box::new(|v| add(v, "/queries/0/hide", json!(true))), &[("not_permitted", "/queries/0/hide", None)]),
        ("AL-V07", Box::new(|v| add(v, "/queries/0/lookup", json!({}))), &[("not_permitted", "/queries/0/lookup", None)]),
        (
            "AL-V08",
            Box::new(|v| add(v, "/queries/0/extra_queries", json!([]))),
            &[("unknown_member", "/queries/0/extra_queries", None)],
        ),
        (
            "AL-V09",
            Box::new(|v| remove(v, "/queries/1/ref")),
            &[("missing_member", "/queries/1/ref", None), ("bad_reference", MATH, Some(7))],
        ),
        ("AL-V10", Box::new(|v| set(v, "/queries/0/format", json!("logs"))), &[("not_permitted", "/queries/0/format", None)]),
        ("AL-V11", Box::new(|v| set(v, "/queries/0/format", json!("table"))), &[("wrong_type", "/expressions/0/input", None)]),
        (
            "AL-V12",
            Box::new(|v| set(v, "/queries/0/max_data_points", Value::Null)),
            &[("wrong_type", "/queries/0/max_data_points", None)],
        ),
        (
            "AL-V13",
            Box::new(|v| set(v, "/queries/0/max_data_points", json!(10001))),
            &[("out_of_range", "/queries/0/max_data_points", None)],
        ),
        (
            "AL-V14",
            Box::new(|v| set(v, "/queries/0/min_interval", json!("2d"))),
            &[("out_of_range", "/queries/0/min_interval", None)],
        ),
        ("AL-V15", Box::new(|v| set(v, "/queries/0/time_from", json!("now"))), &[("bad_format", "/queries/0/time_from", None)]),
        ("AL-V16", Box::new(|v| add(v, "/queries/0/time_shift", json!("1d"))), &[]),
        (
            "AL-V17",
            Box::new(|v| add(v, "/queries/0/time_shift", json!("-1d"))),
            &[("bad_format", "/queries/0/time_shift", None)],
        ),
        (
            "AL-V18",
            Box::new(|v| set(v, "/queries/0/sql/2", json!("WHERE $__timeFilter(ts) AND service = '$service'"))),
            &[("not_permitted", "/queries/0/sql/2", None)],
        ),
        (
            "AL-V19",
            Box::new(|v| set(v, "/queries/0/sql/2", json!("WHERE $__timeFilter(ts) AND service = {service:String}"))),
            &[("bad_reference", "/queries/0/sql/2", None)],
        ),
        (
            "AL-V20",
            Box::new(|v| set(v, "/queries/0/sql/2", json!("WHERE ts > now() - $__range_s"))),
            &[("bad_format", "/queries/0/sql/2", None)],
        ),
        ("AL-V21", Box::new(|v| add(v, "/queries/0/instant", json!(true))), &[("not_permitted", "/queries/0/instant", None)]),
        ("AL-V22", Box::new(|v| set(v, "/queries/0/source", json!("nope"))), &[("bad_reference", "/queries/0/source", None)]),
        (
            "AL-V23",
            Box::new(|v| set(v, "/queries/1/sql/0", json!("min(up{job=\"$job\"})"))),
            &[("not_permitted", "/queries/1/sql/0", None)],
        ),
        (
            "AL-V24",
            Box::new(|v| set(v, "/expressions/0/ref", json!("B"))),
            &[("not_unique", "/expressions/0/ref", None), ("bad_reference", MATH, Some(1))],
        ),
        (
            "AL-V25",
            Box::new(|v| set(v, "/expressions/0/input", json!("D"))),
            &[("bad_reference", "/expressions/0/input", None), ("not_used", "/queries/0/ref", None)],
        ),
        ("AL-V26", Box::new(|v| set(v, "/expressions/0/function", json!("sum"))), &[("bad_format", "/expressions/0/function", None)]),
        (
            "AL-V27",
            Box::new(|v| set(v, "/expressions/0/mode", json!("replace_non_numeric"))),
            &[("bad_format", "/expressions/0/mode", None)],
        ),
        (
            "AL-V28",
            Box::new(|v| add(v, "/expressions/0/replace_with", json!(0))),
            &[("unknown_member", "/expressions/0/replace_with", None)],
        ),
        (
            "AL-V29",
            Box::new(|v| set(v, "/expressions/0/kind", json!("classic_condition"))),
            &[("not_permitted", "/expressions/0/kind", None)],
        ),
        ("AL-V30", Box::new(|v| set(v, "/expressions/0/kind", json!("hysteresis"))), &[("bad_format", "/expressions/0/kind", None)]),
        ("AL-V31", Box::new(|v| set(v, MATH, json!("$C * ($B == 1"))), &[("bad_format", MATH, Some(14))]),
        ("AL-V32", Box::new(|v| set(v, MATH, json!("$C * ($B == 0x1)"))), &[("bad_format", MATH, Some(14))]),
        (
            "AL-V33",
            Box::new(|v| set(v, MATH, json!("$C * ($E == 1)"))),
            &[("bad_reference", MATH, Some(7)), ("not_used", "/queries/1/ref", None)],
        ),
        (
            "AL-V34",
            Box::new(|v| set(v, MATH, json!(format!("$C * ($B == 1){}", " ".repeat(1011))))),
            &[("too_large", MATH, None)],
        ),
        (
            "AL-V35",
            Box::new(|v| set(v, MATH, json!(format!("$C * ($B == 1){}", " + 0".repeat(125))))),
            &[("too_large", MATH, Some(514))],
        ),
        (
            "AL-V36",
            Box::new(|v| set(v, MATH, json!(format!("{}$C * ($B == 1){}", "(".repeat(32), ")".repeat(32))))),
            &[("too_deep", MATH, Some(38))],
        ),
        (
            "AL-V37",
            Box::new(|v| {
                let r = json!({"ref": "C", "kind": "resample", "input": "A", "window": "500ms", "function": "mean"});
                set(v, "/expressions/0", r);
            }),
            &[("out_of_range", "/expressions/0/window", None), ("wrong_type", "/expressions/2/input", None)],
        ),
        (
            "AL-V38",
            Box::new(|v| set(v, STEPS, json!([lv("critical", "above", &[5.0]), lv("warning", "above", &[20.0])]))),
            &[("not_ordered", "/expressions/2/steps/1/severity", None)],
        ),
        (
            "AL-V39",
            Box::new(|v| set(v, STEPS, json!([lv("warning", "above", &[5.0]), lv("warning", "above", &[20.0])]))),
            &[("not_unique", "/expressions/2/steps/1/severity", None)],
        ),
        (
            "AL-V40",
            Box::new(|v| set(v, STEPS, json!([lv("warning", "above", &[5.0]), lv("critical", "below", &[1.0])]))),
            &[("mixed_direction", "/expressions/2/steps/1/is", None)],
        ),
        (
            "AL-V41",
            Box::new(|v| set(v, STEPS, json!([lv("warning", "above", &[20.0]), lv("critical", "above", &[20.0])]))),
            &[("not_stricter", "/expressions/2/steps/1/values", None)],
        ),
        (
            "AL-V42",
            Box::new(|v| {
                set(v, STEPS, json!([lv("warning", "outside", &[10.0, 90.0]), lv("critical", "outside", &[0.0, 100.0])]))
            }),
            &[],
        ),
        (
            "AL-V43",
            Box::new(|v| set(v, STEPS, json!([lv("warning", "within", &[100.0, 0.0])]))),
            &[("out_of_range", "/expressions/2/steps/0/values/1", None)],
        ),
        (
            "AL-V44",
            Box::new(|v| set(v, STEPS, json!([lv("warning", "above", &[5.0, 6.0])]))),
            &[("out_of_range", "/expressions/2/steps/0/values", None)],
        ),
        (
            "AL-V45",
            Box::new(|v| set(v, "/expressions/2/steps/0/values/0", json!("5"))),
            &[("wrong_type", "/expressions/2/steps/0/values/0", None)],
        ),
        (
            "AL-V46",
            Box::new(|v| {
                let levels = [
                    lv("info", "above", &[1.0]),
                    lv("warning", "above", &[2.0]),
                    lv("critical", "above", &[3.0]),
                    lv("critical", "above", &[4.0]),
                    lv("critical", "above", &[5.0]),
                ];
                set(v, STEPS, json!(levels));
            }),
            &[("out_of_range", STEPS, None)],
        ),
        (
            "AL-V47",
            Box::new(|v| {
                let f = json!({"ref": "F", "kind": "threshold", "input": "D", "steps": [lv("warning", "above", &[5.0])]});
                add(v, "/expressions/3", f);
            }),
            &[("not_permitted", "/expressions/3/kind", None), ("not_used", "/expressions/3/ref", None)],
        ),
        (
            "AL-V48",
            Box::new(|v| set(v, "/condition", json!("D"))),
            &[("not_threshold", "/condition", None), ("not_used", "/expressions/2/ref", None)],
        ),
        (
            "AL-V49",
            Box::new(|v| set(v, "/condition", json!("Z"))),
            &[("bad_reference", "/condition", None), ("not_used", "/expressions/2/ref", None)],
        ),
        (
            "AL-V50",
            Box::new(|v| {
                let mut g = v.pointer("/queries/1").unwrap().clone();
                g["ref"] = json!("G");
                add(v, "/queries/2", g);
            }),
            &[("not_used", "/queries/2/ref", None)],
        ),
        ("AL-V51", Box::new(|v| set(v, "/notify/0/after", json!("5m"))), &[("out_of_range", "/notify/0/after", None)]),
        (
            "AL-V52",
            Box::new(|v| set(v, "/notify/1/channels", json!(["ops-telegram"]))),
            &[("not_unique", "/notify/1/channels/0", None)],
        ),
        (
            "AL-V53",
            Box::new(|v| set(v, "/notify/1/channels", json!(["ops-pager"]))),
            &[("bad_reference", "/notify/1/channels/0", None)],
        ),
        ("AL-V54", Box::new(|v| set(v, "/every", json!("20s"))), &[("out_of_range", "/every", None)]),
        (
            "AL-V55",
            Box::new(|v| add(v, "/notify/0/url", json!("https://example.org/hook"))),
            &[("unknown_member", "/notify/0/url", None)],
        ),
        ("AL-V56", Box::new(|v| set(v, MATH, json!(format!("$C * ($B == 1){}", " ".repeat(1010))))), &[]),
    ]
}

#[test]
fn the_vectors_al_v_of_23_27() {
    let all = vectors();
    assert_eq!(all.len(), 56);
    let mut failures = Vec::new();
    for (id, change, expected) in &all {
        let mut v = base();
        change(&mut v);
        let got = errors(&v);
        let want: Vec<(String, String, Option<u32>)> =
            expected.iter().map(|(c, p, col)| ((*c).to_owned(), (*p).to_owned(), *col)).collect();
        if got != want {
            failures.push(format!("{id}: got {got:?}, want {want:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn each_vector_of_the_specification_has_a_case() {
    // The table of 23.27 and the cases of this file have the same ids, so a new row cannot pass in silence.
    let in_spec: Vec<&str> = SPEC
        .lines()
        .filter_map(|l| l.strip_prefix("| AL-V"))
        .filter(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
        .map(|rest| rest.split(' ').next().unwrap())
        .collect();
    let in_tests: Vec<String> = vectors().iter().map(|(id, _, _)| id.trim_start_matches("AL-V").to_owned()).collect();
    assert_eq!(in_spec, in_tests);
}

#[test]
fn the_math_errors_have_a_column_and_no_line() {
    let mut v = base();
    set(&mut v, "/expressions/1/expression", json!("$C * ($B == 1"));
    let e = check(&v).unwrap_err();
    assert_eq!((e[0].line, e[0].column), (None, Some(14)));
    assert!(e[0].message.contains("column 14"), "{}", e[0].message);
    // A query fault of 7.18 has `line` and `column` null; its message gives the column in the line.
    let mut v = base();
    set(&mut v, "/queries/0/sql/2", json!("WHERE $__timeFilter(ts) AND service = '$service'"));
    let e = check(&v).unwrap_err();
    assert_eq!((e[0].line, e[0].column), (None, None));
    assert!(e[0].message.starts_with("column 40:"), "{}", e[0].message);
}

// ------------------------------------------------------------------ the worked example of 22.23

#[test]
fn the_worked_example_is_valid_and_canonical() {
    // Step 1 of 22.23.
    assert_eq!(FIXTURE.len(), 1_738);
    let valid = validate_alert(FIXTURE, Some(&location()), &Config).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(valid.warnings.is_empty(), "{:?}", valid.warnings);
    let alert = valid.alert;
    assert_eq!(alert.bytes(), FIXTURE);
    // Step 2: the SHA-256 of a library that is not the code of Hune.
    let digest = Sha256::digest(FIXTURE);
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(alert.etag().to_hex(), hex);
    assert_eq!(alert.uid().as_str(), "api-errors");
    assert_eq!(alert.title(), "API error rate while the API answers");
    assert_eq!(alert.format_version(), ALERT_FORMAT_VERSION);
    let a = alert.alert();
    assert!(a.enabled);
    assert_eq!((a.every.ms(), a.fire_after.as_ref().map(|d| d.ms()), a.keep_firing_for.as_ref().map(|d| d.ms())), (60_000, Some(180_000), Some(300_000)));
    assert_eq!((a.if_no_data, a.if_error), (FailureOption::Error, FailureOption::Error));
    assert_eq!(a.sources(), ["logs", "metrics"]);
    assert_eq!(a.channels().collect::<Vec<_>>(), ["ops-telegram", "portal-oncall"]);
    assert_eq!(a.notify[1].after.ms(), 1_800_000);
    assert!(a.queries[1].instant && !a.queries[0].instant);
    assert_eq!(a.queries[1].min_interval, None);
    assert_eq!(a.queries[0].max_data_points, Some(60));
    let Some(ExpressionBody::Threshold { input, steps }) = a.condition_expression().map(|e| &e.body) else {
        panic!("the condition is not the Threshold")
    };
    assert_eq!(input, "D");
    assert_eq!(steps.iter().map(|l| (l.severity, l.is)).collect::<Vec<_>>(), [
        (Severity::Warning, LevelIs::Above),
        (Severity::Critical, LevelIs::Above)
    ]);
    let ExpressionBody::Math { tree, .. } = &a.expressions[1].body else { panic!("D is not a Math") };
    assert_eq!(tree.root.to_string(), "(* $C (== $B 1))");
}

#[test]
fn the_canonical_writer_is_idempotent_and_reads_any_layout() {
    // Compact JSON with another member order gives the canonical bytes of the fixture.
    let compact = serde_json::to_vec(&base()).unwrap();
    assert_ne!(compact.as_slice(), FIXTURE);
    let alert = validate_alert(&compact, Some(&location()), &Config).unwrap().alert;
    assert_eq!(alert.bytes(), FIXTURE);
    // The canonical form of canonical bytes is the same bytes (22.7, rule 8).
    let again = validate_alert(alert.bytes(), Some(&location()), &Config).unwrap().alert;
    assert_eq!(again.bytes(), alert.bytes());
    assert_eq!(again.etag(), alert.etag());
}

#[test]
fn the_writer_leaves_out_instant_false_and_an_absent_time_shift_only() {
    let mut v = base();
    set(&mut v, "/queries/1/instant", json!(false));
    add(&mut v, "/queries/0/time_shift", json!("1h"));
    add(&mut v, "/queries/0/instant", json!(false));
    set(&mut v, "/fire_after", Value::Null);
    let bytes = check(&v).unwrap().alert.bytes().to_vec();
    let text = String::from_utf8(bytes).unwrap();
    assert!(!text.contains("\"instant\""), "{text}");
    assert!(text.contains("      \"time_from\": \"now-10m\",\n      \"time_shift\": \"1h\",\n      \"min_interval\": \"1m\",\n"));
    assert!(text.contains("  \"fire_after\": null,\n"));
    assert!(text.contains("      \"min_interval\": null,\n"));
}

#[test]
fn a_change_of_enabled_changes_its_line_only() {
    let mut v = base();
    set(&mut v, "/enabled", json!(false));
    let bytes = check(&v).unwrap().alert.bytes().to_vec();
    // A change of `enabled` to `false` adds one byte (22.23).
    assert_eq!(bytes.len(), FIXTURE.len() + 1);
    let old: Vec<&[u8]> = FIXTURE.split(|b| *b == b'\n').collect();
    let new: Vec<&[u8]> = bytes.split(|b| *b == b'\n').collect();
    let changed: Vec<usize> = (0..old.len()).filter(|&i| old[i] != new[i]).collect();
    assert_eq!(changed, [4]);
    assert_eq!(new[4], b"  \"enabled\": false,");
    assert_eq!(old[4], b"  \"enabled\": true,");
}

#[test]
fn the_numbers_of_the_levels_follow_rule_9_of_4_38() {
    let mut v = base();
    set(&mut v, "/expressions/2/steps", json!([lv("warning", "above", &[5.0]), lv("critical", "above", &[1e21])]));
    set(&mut v, "/expressions/2/steps/0/values/0", serde_json::from_str("5.000").unwrap());
    let text = String::from_utf8(check(&v).unwrap().alert.bytes().to_vec()).unwrap();
    assert!(text.contains("            5\n"), "{text}");
    assert!(text.contains("            1e+21\n"), "{text}");
}

// ------------------------------------------------------------------ the steps of 22.4

fn one(bytes: &[u8]) -> (ErrorCode, String) {
    let e = validate_alert(bytes, Some(&location()), &Config).unwrap_err();
    assert_eq!(e.len(), 1, "{e:#?}");
    (e[0].code, e[0].pointer.clone())
}

#[test]
fn steps_2_to_4_stop_at_their_first_error() {
    // Step 2: the size, the encoding and the byte order mark.
    let big = vec![b' '; MAX_ALERT_BYTES + 1];
    assert_eq!(one(&big).0, ErrorCode::TooLarge);
    let mut bom = vec![0xEF, 0xBB, 0xBF];
    bom.extend_from_slice(FIXTURE);
    assert_eq!(one(&bom).0, ErrorCode::Encoding);
    assert_eq!(one(b"{\"title\": \"\xFF\"}").0, ErrorCode::Encoding);
    // Step 3: the JSON, the depth and a duplicate member.
    assert_eq!(one(b"{\"uid\": ").0, ErrorCode::Syntax);
    assert_eq!(one(b"{\"uid\": \"a\", \"uid\": \"b\"}").0, ErrorCode::DuplicateMember);
    let deep = format!("{{\"format_version\": 1, \"x\": {}1{}}}", "[".repeat(40), "]".repeat(40));
    assert_eq!(one(deep.as_bytes()).0, ErrorCode::TooDeep);
    // Step 4: an absent format, another format, and a text.
    assert_eq!(one(b"{\"uid\": \"api-errors\"}"), (ErrorCode::FormatVersion, "/format_version".to_owned()));
    assert_eq!(one(b"{\"format_version\": 0}").0, ErrorCode::FormatVersion);
    assert_eq!(one(b"{\"format_version\": \"1\"}").0, ErrorCode::FormatVersion);
    // A dashboard of format 3 is not an alert of format 1.
    assert_eq!(one(b"{\"format_version\": 3}").0, ErrorCode::FormatVersion);
}

#[test]
fn a_document_of_more_than_one_mib_is_too_large_even_when_a_dashboard_could_hold_it() {
    let mut v = base();
    // A valid SQL text with a long comment: more than 1 MiB in all, less than the 4 MiB of a dashboard.
    set(&mut v, "/queries/0/sql/1", json!(format!("FROM http_log -- {}", "x".repeat(200_000))));
    for i in 0..6 {
        let mut q = v.pointer("/queries/0").unwrap().clone();
        q["ref"] = json!(format!("Q{i}"));
        add(&mut v, &format!("/queries/{}", i + 2), q);
    }
    let bytes = serde_json::to_vec(&v).unwrap();
    assert!(bytes.len() > MAX_ALERT_BYTES && bytes.len() < MAX_DOCUMENT_BYTES);
    assert_eq!(one(&bytes), (ErrorCode::TooLarge, String::new()));
}

#[test]
fn step_9_refuses_canonical_bytes_above_the_limit() {
    // 131,072 lines of one character: the input fits in 1 MiB, the canonical form with its indentation does not.
    let mut v = base();
    set(&mut v, "/queries/0/sql", json!(vec!["a"; 131_072]));
    let bytes = serde_json::to_vec(&v).unwrap();
    assert!(bytes.len() <= MAX_ALERT_BYTES);
    // The class S checks alone, so that the checks of the kind of the source do not stop first.
    let e = read_stored_alert(&bytes, Some(&location())).unwrap_err();
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!((e[0].code, e[0].pointer.as_str()), (ErrorCode::TooLarge, ""));
    assert!(e[0].message.starts_with("canonical alert must have at most 1048576 bytes"), "{}", e[0].message);
}

#[test]
fn the_uid_must_equal_the_location() {
    let other = Uid::parse("other").unwrap();
    let e = validate_alert(FIXTURE, Some(&other), &Config).unwrap_err();
    assert_eq!((e[0].code, e[0].pointer.as_str()), (ErrorCode::UidMismatch, "/uid"));
    assert!(validate_alert(FIXTURE, None, &Config).is_ok());
}

#[test]
fn the_list_stops_at_max_errors() {
    let mut v = base();
    for i in 0..300 {
        add(&mut v, &format!("/x{i:03}"), json!(1));
    }
    let e = check(&v).unwrap_err();
    assert_eq!(e.len(), MAX_ERRORS);
    assert_eq!(e[MAX_ERRORS - 2].code, ErrorCode::UnknownMember);
    assert_eq!(e[MAX_ERRORS - 1].code, ErrorCode::TooManyErrors);
}

#[test]
fn the_class_c_checks_run_only_after_a_valid_class_s() {
    // A class S error hides the class C errors of the same alert (22.4, rule 3).
    let mut v = base();
    set(&mut v, "/every", json!("20s"));
    set(&mut v, "/title", json!(""));
    assert_eq!(errors(&v), [("out_of_range".to_owned(), "/title".to_owned(), None)]);
}

#[test]
fn the_class_c_errors_come_in_the_order_of_the_document() {
    let mut v = base();
    set(&mut v, "/queries/1/source", json!("nope"));
    set(&mut v, "/queries/0/sql/2", json!("WHERE $__timeFilter(ts) AND service = '$service'"));
    add(&mut v, "/queries/0/instant", json!(true));
    set(&mut v, "/every", json!("10s"));
    set(&mut v, "/notify/0/channels", json!(["ops-pager"]));
    let got: Vec<(String, String)> = errors(&v).into_iter().map(|(c, p, _)| (c, p)).collect();
    let want = [
        ("not_permitted", "/queries/0/sql/2"),
        ("not_permitted", "/queries/0/instant"),
        ("bad_reference", "/queries/1/source"),
        ("out_of_range", "/every"),
        ("bad_reference", "/notify/0/channels/0"),
    ];
    assert_eq!(got, want.map(|(c, p)| (c.to_owned(), p.to_owned())));
}

#[test]
fn the_warnings_of_the_kind_stay_warnings() {
    // A3: warning 3 of 7.18 (FINAL) stays a warning in an alert.
    let mut v = base();
    set(&mut v, "/queries/0/sql/1", json!("FROM http_log FINAL"));
    let valid = check(&v).unwrap();
    assert_eq!(valid.warnings.len(), 1, "{:?}", valid.warnings);
    assert_eq!(valid.warnings[0].pointer, "/queries/0/sql/1");
}

#[test]
fn the_leader_runs_the_class_c_checks_and_the_folder_check() {
    let alert = read_stored_alert(FIXTURE, Some(&location())).unwrap().alert;
    assert_eq!(check_class_c(alert.alert(), &Config), (Vec::new(), Vec::new()));
    struct Strict;
    impl AlertConfig for Strict {
        fn source(&self, _: &str) -> Option<SourceChecks<'_>> {
            Some(SourceChecks::Sql(Dialect::Postgres))
        }
        fn has_channel(&self, _: &str) -> bool {
            true
        }
        fn min_interval_ms(&self) -> u64 {
            120_000
        }
    }
    let (errors, _) = check_class_c(alert.alert(), &Strict);
    let pointers: Vec<&str> = errors.iter().map(|e| e.pointer.as_str()).collect();
    // The ClickHouse text and the PromQL text break the dialect `postgres`, `instant` needs a `prometheus` source, and
    // `every` is below the key.
    assert!(pointers.contains(&"/queries/1/instant") && pointers.contains(&"/every"), "{errors:#?}");
    let e = folder_gone("api");
    assert_eq!((e.code, e.pointer.as_str()), (ErrorCode::BadReference, ""));
}

// ------------------------------------------------------------------ the member rules of 22.2

#[test]
fn the_title_rules() {
    for (title, code) in [
        ("", ErrorCode::OutOfRange),
        (" leading", ErrorCode::BadFormat),
        ("trailing ", ErrorCode::BadFormat),
        ("a\tb", ErrorCode::BadFormat),
        ("a\u{202e}b", ErrorCode::BadFormat),
        ("a<b>c", ErrorCode::BadFormat),
        ("a\u{200b}b", ErrorCode::BadFormat),
    ] {
        let mut v = base();
        set(&mut v, "/title", json!(title));
        assert_eq!(errors(&v), [(code.as_str().to_owned(), "/title".to_owned(), None)], "{title:?}");
    }
    let mut v = base();
    set(&mut v, "/title", json!("é".repeat(128)));
    assert!(check(&v).is_ok());
    set(&mut v, "/title", json!("é".repeat(129)));
    assert_eq!(errors(&v)[0].0, "out_of_range");
    set(&mut v, "/title", json!("a < b"));
    assert!(check(&v).is_ok());
}

#[test]
fn the_unit_rules() {
    for (unit, ok) in [("percent", true), ("suffix: req", true), ("prefix:<b>", false), ("suffix:\u{2066}x", false), ("bogus", false)] {
        let mut v = base();
        set(&mut v, "/unit", json!(unit));
        assert_eq!(check(&v).is_ok(), ok, "{unit}");
    }
}

#[test]
fn the_durations_of_the_top_level() {
    for (pointer, value, code) in [
        ("/every", "1d", None),
        ("/every", "7d", None),
        ("/every", "8d", Some("out_of_range")),
        ("/every", "999ms", Some("out_of_range")),
        ("/every", "1w", Some("bad_format")),
        ("/fire_after", "7d", None),
        ("/fire_after", "500ms", Some("out_of_range")),
        ("/keep_firing_for", "0s", Some("bad_format")),
        ("/keep_firing_for", "1s", None),
    ] {
        let mut v = base();
        set(&mut v, pointer, json!(value));
        let got: Vec<String> = errors(&v).into_iter().map(|(c, _, _)| c).collect();
        let want: Vec<String> = code.into_iter().map(str::to_owned).collect();
        assert_eq!(got, want, "{pointer} = {value}");
    }
}

#[test]
fn the_notify_rules() {
    let cases: [(Value, Expect); 7] = [
        (json!([{"after": "0m", "channels": ["ops-telegram"]}]), &[]),
        (json!([]), &[("out_of_range", "/notify", None)]),
        (
            json!([{"after": "0m", "channels": ["ops-telegram"]}, {"after": "30s", "channels": ["portal-oncall"]}]),
            &[("out_of_range", "/notify/1/after", None)],
        ),
        (
            json!([{"after": "0m", "channels": ["ops-telegram"]}, {"after": "0m", "channels": ["portal-oncall"]}]),
            &[("bad_format", "/notify/1/after", None)],
        ),
        (
            json!([
                {"after": "0m", "channels": ["ops-telegram"]},
                {"after": "1h", "channels": ["portal-oncall"]},
                {"after": "30m", "channels": ["x"]}
            ]),
            &[("out_of_range", "/notify/2/after", None)],
        ),
        (
            json!([{"after": "0m", "channels": ["ops-telegram", "Bad"]}]),
            &[("bad_format", "/notify/0/channels/1", None)],
        ),
        (json!([{"after": "0m", "channels": []}]), &[("out_of_range", "/notify/0/channels", None)]),
    ];
    for (notify, want) in cases {
        let mut v = base();
        set(&mut v, "/notify", notify.clone());
        let want: Vec<(String, String, Option<u32>)> =
            want.iter().map(|(c, p, col)| ((*c).to_owned(), (*p).to_owned(), *col)).collect();
        let got: Vec<_> = errors(&v).into_iter().filter(|(c, _, _)| c != "bad_reference").collect();
        assert_eq!(got, want, "{notify}");
    }
    // Nine channels in one step, and five steps.
    let mut v = base();
    let nine: Vec<String> = (0..9).map(|i| format!("c{i}")).collect();
    set(&mut v, "/notify/0/channels", json!(nine));
    assert_eq!(errors(&v), [("out_of_range".to_owned(), "/notify/0/channels".to_owned(), None)]);
    let mut v = base();
    let steps: Vec<Value> =
        (0..5).map(|i| json!({"after": if i == 0 { "0m".to_owned() } else { format!("{i}h") }, "channels": [format!("c{i}")]})).collect();
    set(&mut v, "/notify", json!(steps));
    assert_eq!(errors(&v), [("out_of_range".to_owned(), "/notify".to_owned(), None)]);
}

#[test]
fn the_counts_of_queries_and_expressions() {
    let mut v = base();
    set(&mut v, "/queries", json!([]));
    assert_eq!(errors(&v)[0], ("out_of_range".to_owned(), "/queries".to_owned(), None));
    let mut v = base();
    let q = v.pointer("/queries/1").unwrap().clone();
    for i in 2..=MAX_ALERT_QUERIES {
        let mut g = q.clone();
        g["ref"] = json!(format!("G{i}"));
        add(&mut v, &format!("/queries/{i}"), g);
    }
    assert_eq!(errors(&v), [("out_of_range".to_owned(), "/queries".to_owned(), None)]);
    let mut v = base();
    set(&mut v, "/expressions", json!(vec![json!({}); MAX_ALERT_EXPRESSIONS + 1]));
    assert_eq!(errors(&v)[0], ("out_of_range".to_owned(), "/expressions".to_owned(), None));
    // No expression: the condition names no ref, and the queries feed nothing.
    let mut v = base();
    set(&mut v, "/expressions", json!([]));
    let got: Vec<(String, String)> = errors(&v).into_iter().map(|(c, p, _)| (c, p)).collect();
    let want = [("bad_reference", "/condition"), ("not_used", "/queries/0/ref"), ("not_used", "/queries/1/ref")];
    assert_eq!(got, want.map(|(c, p)| (c.to_owned(), p.to_owned())));
}

#[test]
fn an_alert_query_refuses_hide_time_override_and_reads_its_members_in_table_order() {
    let mut v = base();
    add(&mut v, "/queries/0/hide_time_override", json!(false));
    add(&mut v, "/queries/0/reuse", json!({}));
    remove(&mut v, "/queries/0/time_from");
    remove(&mut v, "/queries/0/source");
    let got: Vec<(String, String)> = errors(&v).into_iter().map(|(c, p, _)| (c, p)).collect();
    // The missing members in table order, then the other members in input order (sorted here by the JSON writer).
    let want = [
        ("missing_member", "/queries/0/source"),
        ("missing_member", "/queries/0/time_from"),
        ("not_permitted", "/queries/0/hide_time_override"),
        ("unknown_member", "/queries/0/reuse"),
    ];
    assert_eq!(got, want.map(|(c, p)| (c.to_owned(), p.to_owned())));
}

#[test]
fn the_static_types_of_23_21() {
    // A Math with one `$REF` of the type `series` is a `series`: the Threshold then refuses it.
    let mut v = base();
    set(&mut v, "/expressions/1/expression", json!("$C * ($B == 1) + $A"));
    assert_eq!(errors(&v), [("wrong_type".to_owned(), "/expressions/2/input".to_owned(), None)]);
    // A Reduce of a `numbers` ref is a save error.
    let mut v = base();
    set(&mut v, "/expressions/0/input", json!("B"));
    let got: Vec<(String, String)> = errors(&v).into_iter().map(|(c, p, _)| (c, p)).collect();
    let want = [("wrong_type", "/expressions/0/input"), ("not_used", "/queries/0/ref")];
    assert_eq!(got, want.map(|(c, p)| (c.to_owned(), p.to_owned())));
    // A query with a bad format has no known type: the check against it gives no second error.
    let mut v = base();
    set(&mut v, "/queries/0/format", json!("wide"));
    assert_eq!(errors(&v), [("bad_format".to_owned(), "/queries/0/format".to_owned(), None)]);
}

#[test]
fn a_math_text_with_no_ref_and_an_empty_text() {
    let mut v = base();
    set(&mut v, "/expressions/1/expression", json!("1 + 1"));
    // The text reads no ref, so B feeds nothing. C is read by no expression now.
    let got = errors(&v);
    assert_eq!(got[0], ("bad_format".to_owned(), "/expressions/1/expression".to_owned(), Some(1)));
    let mut v = base();
    set(&mut v, "/expressions/1/expression", json!(""));
    assert_eq!(errors(&v)[0], ("out_of_range".to_owned(), "/expressions/1/expression".to_owned(), None));
    let mut v = base();
    set(&mut v, "/expressions/1/expression", json!(5));
    assert_eq!(errors(&v)[0], ("wrong_type".to_owned(), "/expressions/1/expression".to_owned(), None));
}

#[test]
fn the_levels_of_the_table_of_23_19() {
    let cases: [(Value, Value, Option<(&str, &str)>); 12] = [
        (lv("warning", "above", &[20.0]), lv("critical", "above", &[50.0]), None),
        (lv("warning", "above", &[20.0]), lv("critical", "above", &[20.0]), Some(("not_stricter", "values"))),
        (lv("info", "below", &[10.0]), lv("warning", "below", &[5.0]), None),
        (lv("warning", "within", &[0.0, 100.0]), lv("critical", "within", &[40.0, 60.0]), None),
        (lv("warning", "within", &[0.0, 100.0]), lv("critical", "within", &[0.0, 60.0]), None),
        (lv("warning", "within", &[0.0, 100.0]), lv("critical", "within", &[0.0, 100.0]), Some(("not_stricter", "values"))),
        (lv("warning", "within", &[0.0, 100.0]), lv("critical", "within", &[-10.0, 60.0]), Some(("not_stricter", "values"))),
        (lv("warning", "outside", &[10.0, 90.0]), lv("critical", "outside", &[0.0, 100.0]), None),
        (lv("warning", "outside", &[10.0, 90.0]), lv("critical", "outside", &[20.0, 80.0]), Some(("not_stricter", "values"))),
        (lv("critical", "above", &[5.0]), lv("warning", "above", &[20.0]), Some(("not_ordered", "severity"))),
        (lv("warning", "above", &[5.0]), lv("warning", "above", &[20.0]), Some(("not_unique", "severity"))),
        (lv("warning", "above", &[5.0]), lv("critical", "below", &[1.0]), Some(("mixed_direction", "is"))),
    ];
    for (low, high, want) in cases {
        let mut v = base();
        set(&mut v, "/expressions/2/steps", json!([low.clone(), high.clone()]));
        let want: Vec<(String, String, Option<u32>)> = want
            .into_iter()
            .map(|(c, m)| (c.to_owned(), format!("/expressions/2/steps/1/{m}"), None))
            .collect();
        assert_eq!(errors(&v), want, "{low} then {high}");
    }
    // Three levels: the level under a level is the nearest earlier level that passed its member checks.
    let mut v = base();
    let levels = [lv("info", "above", &[1.0]), lv("warning", "above", &["x".len() as f64]), lv("critical", "above", &[3.0])];
    set(&mut v, "/expressions/2/steps", json!(levels));
    set(&mut v, "/expressions/2/steps/1/values/0", json!("x"));
    assert_eq!(errors(&v), [("wrong_type".to_owned(), "/expressions/2/steps/1/values/0".to_owned(), None)]);
    // A level with no member.
    let mut v = base();
    set(&mut v, "/expressions/2/steps/0", json!({}));
    let got: Vec<String> = errors(&v).into_iter().map(|(_, p, _)| p).collect();
    assert_eq!(got, ["/expressions/2/steps/0/severity", "/expressions/2/steps/0/is", "/expressions/2/steps/0/values"]);
}

#[test]
fn the_resample_window_and_the_reduce_function_of_a_resample() {
    let mut v = base();
    let r = json!({"ref": "C", "kind": "resample", "input": "A", "window": "1d", "function": "last"});
    set(&mut v, "/expressions/0", r);
    let r2 = json!({"ref": "R", "kind": "reduce", "input": "C", "function": "max", "mode": "strict"});
    add(&mut v, "/expressions/3", r2);
    // C is a `series` now, so D is a `series`; E refuses it. R reads C, and R itself feeds nothing.
    let got: Vec<(String, String)> = errors(&v).into_iter().map(|(c, p, _)| (c, p)).collect();
    let want = [("wrong_type", "/expressions/2/input"), ("not_used", "/expressions/3/ref")];
    assert_eq!(got, want.map(|(c, p)| (c.to_owned(), p.to_owned())));
    let mut v = base();
    set(&mut v, "/expressions/0", json!({"ref": "C", "kind": "resample", "input": "A", "window": "2d", "function": "x"}));
    let got: Vec<(String, String)> = errors(&v).into_iter().map(|(c, p, _)| (c, p)).collect();
    let want = [
        ("out_of_range", "/expressions/0/window"),
        ("bad_format", "/expressions/0/function"),
        ("wrong_type", "/expressions/2/input"),
    ];
    assert_eq!(got, want.map(|(c, p)| (c.to_owned(), p.to_owned())));
}

// ------------------------------------------------------------------ the reader chain of 22.8

#[test]
fn the_reader_chain_reads_the_format_1_and_refuses_a_later_format() {
    let stored = read_stored_alert(FIXTURE, Some(&location())).unwrap();
    assert_eq!(stored.format, 1);
    assert_eq!(stored.alert.bytes(), FIXTURE);
    let mut v = base();
    set(&mut v, "/format_version", json!(2));
    let e = read_stored_alert(&serde_json::to_vec(&v).unwrap(), None).unwrap_err();
    assert_eq!(e.len(), 1);
    assert_eq!((e[0].code, e[0].pointer.as_str()), (ErrorCode::FormatVersion, "/format_version"));
    assert_eq!(e[0].message, "not loadable: format 2");
}

#[test]
fn a_stored_alert_needs_the_class_s_checks_only() {
    // A source and a channel that the configuration does not declare: the stored alert stays a valid document (22.5).
    let mut v = base();
    set(&mut v, "/queries/0/source", json!("gone"));
    set(&mut v, "/notify/1/channels", json!(["gone"]));
    set(&mut v, "/every", json!("1s"));
    let bytes = serde_json::to_vec(&v).unwrap();
    assert!(read_stored_alert(&bytes, None).is_ok());
    assert!(validate_alert(&bytes, None, &Config).is_err());
}

// ------------------------------------------------------------------ the limits of 22.22 and 23.23

/// Gives the number of the row `| \`NAME\` | value |` of the specification.
fn spec_value(name: &str) -> usize {
    let row = SPEC
        .lines()
        .find(|l| l.starts_with(&format!("| `{name}` |")))
        .unwrap_or_else(|| panic!("{name} has no row in 22.22 or 23.23"));
    let cell = row.split('|').nth(2).unwrap().trim();
    cell.split(' ').next().unwrap().replace(',', "").parse().unwrap()
}

#[test]
fn the_constants_equal_the_tables_of_22_22_and_23_23() {
    for (name, value) in [
        ("MAX_ALERT_BYTES", MAX_ALERT_BYTES),
        ("MAX_ALERT_QUERIES", MAX_ALERT_QUERIES),
        ("MAX_ALERT_EXPRESSIONS", MAX_ALERT_EXPRESSIONS),
        ("MAX_MATH_BYTES", MAX_MATH_BYTES),
        ("MAX_MATH_TOKENS", MAX_MATH_TOKENS),
        ("MAX_MATH_DEPTH", MAX_MATH_DEPTH),
        ("MAX_ALERT_LEVELS", MAX_ALERT_LEVELS),
        ("MAX_NOTIFY_STEPS", MAX_NOTIFY_STEPS),
        ("MAX_STEP_CHANNELS", MAX_STEP_CHANNELS),
        ("ALERT_FORMAT_VERSION", ALERT_FORMAT_VERSION as usize),
    ] {
        assert_eq!(spec_value(name), value, "{name}");
    }
    assert_eq!(MAX_ALERT_QUERIES, MAX_QUERIES_PER_PANEL);
    assert_eq!(MAX_MATH_DEPTH, MAX_JSON_DEPTH);
    assert_eq!(hune_core::alert::MAX_ALERT_TITLE_CHARS, 128);
}
