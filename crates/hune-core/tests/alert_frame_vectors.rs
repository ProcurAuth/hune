// SPDX-License-Identifier: MIT OR Apache-2.0
//! The shared vectors of the long-to-wide and of the frame rules of an alert (23.12, 32.4).
//!
//! The front tests of the page read the same files as they are: `fe14_long_to_wide.test.mjs` and
//! `fe200_alert_frames.test.mjs`. Neither test holds its own copy of a case, so the two copies cannot differ in silence
//! (T164). Each test fails on a member of a case that it does not know, and on a case with no expected member.
//!
//! - FE-14: each case through the Rust long-to-wide. The member `names` holds the display names of 9.13, a rule of the
//!   page, so the test skips it. A case with no `expect` and no `error` keeps its fields (9.22, rule 2).
//! - FE-200: each case through the rule of 23.9: the member `wide`, then `series` or `code`.
//! - FE-201: each case through the rule of 23.10: `numbers` or `code`.
//!
//! NaN, +Inf and -Inf are the texts `"nan"`, `"inf"` and `"-inf"` in an expected member. A number compares by the bits
//! of its double, so the test reads each number from its text with the parse of Rust, which gives the nearest double.

use hune_core::alert::frame::{
    Budget, FrameFault, FrameRule, LongToWide, NumbersItem, SeriesItem, WideField, WideValue, numbers_ref, series_ref,
};
use hune_core::frame::{Frame, FrameBuilder, FrameStats};
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::value::RawValue;
use std::collections::BTreeMap;

const FE14: &str = include_str!("../../../tests/frontend/vectors/FE-14-long-to-wide.json");
const FE200: &str = include_str!("../../../tests/frontend/vectors/FE-200-alert-frames.json");
const FE201: &str = include_str!("../../../tests/frontend/vectors/FE-201-alert-table.json");

/// The widest budgets of 29.4. The vectors do not test the budgets: the unit tests of the module do.
const BUDGET: Budget = Budget { max_series: 10_000, max_cells: 100_000_000, cells_before: 0 };

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Col {
    name: String,
    kind: String,
    values: Vec<Box<RawValue>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Field {
    name: String,
    labels: Option<BTreeMap<String, String>>,
    values: Vec<Box<RawValue>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case14 {
    cols: Vec<Col>,
    expect: Option<Vec<Field>>,
    names: Option<IgnoredAny>,
    error: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Series {
    labels: BTreeMap<String, String>,
    points: Vec<(Box<RawValue>, Box<RawValue>)>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case200 {
    cols: Vec<Col>,
    wide: Option<Vec<Field>>,
    series: Option<Vec<Series>>,
    code: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Numbers {
    labels: BTreeMap<String, String>,
    value: Box<RawValue>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case201 {
    cols: Vec<Col>,
    numbers: Option<Vec<Numbers>>,
    code: Option<String>,
}

/// The cases of a file of the form of FE-14: one object with the member `id` and one member for each case.
fn cases<T: for<'de> Deserialize<'de>>(file: &str, id: &str) -> Vec<(String, T)> {
    let mut members: BTreeMap<String, Box<RawValue>> = serde_json::from_str(file).expect("a JSON object");
    let found: String = serde_json::from_str(members.remove("id").expect("the member id").get()).expect("a text");
    assert_eq!(found, id);
    assert!(!members.is_empty(), "{id} has no case");
    members
        .into_iter()
        .map(|(name, raw)| {
            let case = serde_json::from_str(raw.get()).unwrap_or_else(|e| panic!("{id} {name}: {e}"));
            (name, case)
        })
        .collect()
}

/// Builds the frame of 7.16 of the member `cols`. A type text of each kind gives the kind, and the builder checks
/// each value against the table of 7.16. A time is in Unix seconds.
fn frame_of(cols: &[Col]) -> Frame {
    if cols.is_empty() {
        // The frame of a MongoDB query with no row has no column (7.16c).
        return Frame {
            etag: None,
            delta: false,
            query_id: "q".to_owned(),
            interval_ms: None,
            columns: Vec::new(),
            rows: 0,
            stats: FrameStats::default(),
        };
    }
    let types = cols
        .iter()
        .map(|c| {
            match c.kind.as_str() {
                "time" => "DateTime64(9)",
                "number" => "Float64",
                "number_text" => "Decimal(76, 38)",
                "text" => "String",
                "bool" => "Bool",
                "null" => "Nothing",
                other => panic!("unknown kind {other}"),
            }
            .to_owned()
        })
        .collect();
    let mut builder = FrameBuilder::new(cols.iter().map(|c| c.name.clone()).collect(), types).expect("a header");
    let rows = cols[0].values.len();
    for c in cols {
        assert_eq!(c.values.len(), rows, "the column {} has another number of values", c.name);
    }
    for row in 0..rows {
        let line = format!("[{}]", cols.iter().map(|c| c.values[row].get()).collect::<Vec<_>>().join(","));
        builder.push_row(&line).unwrap_or_else(|e| panic!("row {row}: {e}"));
    }
    builder.finish("q".to_owned(), FrameStats::default())
}

/// An expected value: `null`, a boolean, a number, or the text `"nan"`, `"inf"` or `"-inf"`.
fn expected(raw: &RawValue) -> WideValue {
    match raw.get() {
        "null" => WideValue::Null,
        "true" => WideValue::Bool(true),
        "false" => WideValue::Bool(false),
        r#""nan""# => WideValue::Number(f64::NAN),
        r#""inf""# => WideValue::Number(f64::INFINITY),
        r#""-inf""# => WideValue::Number(f64::NEG_INFINITY),
        text => WideValue::Number(text.parse().unwrap_or_else(|_| panic!("not a value: {text}"))),
    }
}

fn number(raw: &RawValue) -> f64 {
    match expected(raw) {
        WideValue::Number(v) => v,
        other => panic!("not a number: {other:?}"),
    }
}

/// Two values are the same when they have the same bits. Two NaN are the same.
fn same(a: WideValue, b: WideValue) -> bool {
    match (a, b) {
        (WideValue::Number(x), WideValue::Number(y)) => x.to_bits() == y.to_bits() || (x.is_nan() && y.is_nan()),
        _ => a == b,
    }
}

fn check_values(what: &str, got: &[WideValue], want: &[Box<RawValue>]) {
    let want: Vec<WideValue> = want.iter().map(|r| expected(r)).collect();
    assert_eq!(got.len(), want.len(), "{what}: the number of values");
    for (i, (g, w)) in got.iter().zip(&want).enumerate() {
        assert!(same(*g, *w), "{what}: value {i}: {g:?}, expected {w:?}");
    }
}

/// Compares the long-to-wide of a frame with the fields of `expect`: the time field, then the other fields.
fn check_wide(what: &str, frame: &Frame, expect: &[Field]) {
    let wide = LongToWide::new(frame)
        .unwrap_or_else(|e| panic!("{what}: {e:?}"))
        .unwrap_or_else(|| panic!("{what}: the frame has no value field"));
    let (time, rest) = expect.split_first().expect("the time field");
    assert_eq!(wide.time_name(), time.name, "{what}: the name of the time field");
    assert!(time.labels.is_none(), "{what}: the time field has no labels");
    let times: Vec<WideValue> = wide.times().iter().map(|&t| WideValue::Number(t)).collect();
    check_values(&format!("{what} time"), &times, &time.values);
    let fields: Vec<WideField> = wide.fields().collect::<Result<_, _>>().unwrap_or_else(|e| panic!("{what}: {e:?}"));
    assert_eq!(fields.len(), wide.field_count());
    assert_eq!(fields.len(), rest.len(), "{what}: the number of fields");
    for (k, (got, want)) in fields.iter().zip(rest).enumerate() {
        assert_eq!(got.name, want.name, "{what}: field {k}");
        // The labels of the page are an object: the last label field of a name gives its value.
        let labels: BTreeMap<String, String> = got.labels.iter().cloned().collect();
        assert_eq!(Some(&labels), want.labels.as_ref(), "{what}: the labels of field {k}");
        check_values(&format!("{what} field {k}"), &got.values, &want.values);
    }
}

fn check_labels(what: &str, got: &hune_core::alert::frame::LabelSet, want: &BTreeMap<String, String>) {
    // A BTreeMap gives its members in byte order of the names: the order of a label set (23.8).
    let got: Vec<(&str, &str)> = got.labels().iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
    let want: Vec<(&str, &str)> = want.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
    assert_eq!(got, want, "{what}: the labels");
}

fn check_series(what: &str, got: &[SeriesItem], want: &[Series]) {
    assert_eq!(got.len(), want.len(), "{what}: the number of items");
    for (k, (g, w)) in got.iter().zip(want).enumerate() {
        check_labels(&format!("{what} item {k}"), &g.labels, &w.labels);
        assert_eq!(g.points.len(), w.points.len(), "{what} item {k}: the number of points");
        for (i, (p, (t, v))) in g.points.iter().zip(&w.points).enumerate() {
            assert_eq!(p.time_ms.to_bits(), number(t).to_bits(), "{what} item {k} point {i}: the time");
            assert!(same(WideValue::Number(p.value), expected(v)), "{what} item {k} point {i}: {}", p.value);
        }
    }
}

fn check_numbers(what: &str, got: &[NumbersItem], want: &[Numbers]) {
    assert_eq!(got.len(), want.len(), "{what}: the number of items");
    for (k, (g, w)) in got.iter().zip(want).enumerate() {
        check_labels(&format!("{what} item {k}"), &g.labels, &w.labels);
        let value = g.value.map_or(WideValue::Null, WideValue::Number);
        assert!(same(value, expected(&w.value)), "{what} item {k}: {value:?}");
    }
}

#[test]
fn fe14_each_case_through_the_rust_long_to_wide() {
    for (id, case) in cases::<Case14>(FE14, "FE-14") {
        let what = format!("FE-14 {id}");
        let frame = frame_of(&case.cols);
        match (&case.expect, &case.error) {
            (Some(expect), None) => check_wide(&what, &frame, expect),
            // The error of the page for a frame with no time column (9.22, rule 1). The Rust copy gives the fault of T2.
            (None, Some(error)) => {
                assert!(case.names.is_none() && !error.is_empty(), "{what}");
                assert_eq!(
                    LongToWide::new(&frame).err(),
                    Some(FrameFault::BadFrame(FrameRule::NoTimeColumn)),
                    "{what}"
                );
            }
            // No value field: the fields do not change (9.22, rule 2).
            (None, None) => {
                assert!(case.names.is_none(), "{what}: names with no expect");
                assert!(LongToWide::new(&frame).expect("no fault").is_none(), "{what}: the fields change");
            }
            (Some(_), Some(_)) => panic!("{what}: expect and error"),
        }
    }
}

#[test]
fn fe200_each_case_through_the_rule_of_23_9() {
    let mut wide = 0;
    for (id, case) in cases::<Case200>(FE200, "FE-200") {
        let what = format!("FE-200 {id}");
        let frame = frame_of(&case.cols);
        if let Some(expect) = &case.wide {
            check_wide(&what, &frame, expect);
            wide += 1;
        }
        match (&case.series, &case.code) {
            (Some(series), None) => {
                let got = series_ref(&frame, &BUDGET).unwrap_or_else(|e| panic!("{what}: {e:?}"));
                check_series(&what, &got, series);
            }
            (None, Some(code)) => {
                let fault = series_ref(&frame, &BUDGET).expect_err(&what);
                assert_eq!(fault.code(), code, "{what}: {fault:?}");
            }
            _ => panic!("{what}: a case has exactly one of series and code"),
        }
    }
    assert!(wide > 0);
}

#[test]
fn fe201_each_case_through_the_rule_of_23_10() {
    for (id, case) in cases::<Case201>(FE201, "FE-201") {
        let what = format!("FE-201 {id}");
        let frame = frame_of(&case.cols);
        match (&case.numbers, &case.code) {
            (Some(numbers), None) => {
                let got = numbers_ref(&frame, &BUDGET).unwrap_or_else(|e| panic!("{what}: {e:?}"));
                check_numbers(&what, &got, numbers);
            }
            (None, Some(code)) => {
                let fault = numbers_ref(&frame, &BUDGET).expect_err(&what);
                assert_eq!(fault.code(), code, "{what}: {fault:?}");
            }
            _ => panic!("{what}: a case has exactly one of numbers and code"),
        }
    }
}

/// The rule of each `bad_frame` case of FE-200 and FE-201, as the tables of 23.12 name it. The file gives the code
/// only, so this test checks that each case fails for its own reason.
#[test]
fn each_bad_frame_case_breaks_its_rule() {
    let fe200: BTreeMap<String, Case200> = cases(FE200, "FE-200").into_iter().collect();
    for (id, rule) in [
        ("two_value_columns", FrameRule::ValueColumns),
        ("bool_value", FrameRule::ValueColumns),
        ("second_time_column", FrameRule::ValueColumns),
        ("no_time_column", FrameRule::NoTimeColumn),
        ("text_only", FrameRule::ValueColumns),
        ("duplicate_label_name", FrameRule::DuplicateLabelName),
    ] {
        let frame = frame_of(&fe200[id].cols);
        assert_eq!(series_ref(&frame, &BUDGET), Err(FrameFault::BadFrame(rule)), "FE-200 {id}");
    }
    let fe201: BTreeMap<String, Case201> = cases(FE201, "FE-201").into_iter().collect();
    for (id, rule) in [
        ("two_rows_no_label", FrameRule::DuplicateLabelSet),
        ("duplicate_label_set", FrameRule::DuplicateLabelSet),
        ("null_and_empty_label", FrameRule::DuplicateLabelSet),
        ("two_number_columns", FrameRule::ValueColumns),
        ("bool_column", FrameRule::ValueColumns),
        ("kafka_lag_by_group", FrameRule::ValueColumns),
    ] {
        let frame = frame_of(&fe201[id].cols);
        assert_eq!(numbers_ref(&frame, &BUDGET), Err(FrameFault::BadFrame(rule)), "FE-201 {id}");
    }
}
