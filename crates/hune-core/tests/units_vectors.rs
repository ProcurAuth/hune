// SPDX-License-Identifier: MIT OR Apache-2.0
//! The shared vectors of the value text (9.15, 28.11, 32.4): FE-06 and FE-202.
//!
//! The front tests of the page read the same files as they are: `fe06_units.test.mjs`, `fe06_units_h.test.mjs` and
//! `fe202_alert_value_text.test.mjs`. Thus the Rust copy and `formatNumber` of the page cannot differ in silence
//! (T164). The test fails on a member that it does not know.
//!
//! - `FE-06-units.json`: each item of `cases` with no member `exact`, each item of `toFixed` and `autoDecimals`, and
//!   each item of `time` with `zone` = `utc`. The copy has no exact path (28.11, rule 3).
//! - `FE-06-units-h.json`: the table `units`. The list `display` needs the field display of the page, so the test
//!   skips it.
//! - `FE-202-alert-value-text.json`: the lists `cases` and `message`.
//!
//! A value in a file is a number, or the text `"NaN"`, `"Infinity"` or `"-Infinity"` of FE-06. The test reads each
//! number from its text with the parse of Rust, which gives the nearest double, as `JSON.parse` does.

use hune_core::units::{auto_decimals, format_number, format_time_utc, to_fixed, value_text};
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::value::RawValue;
use std::collections::BTreeMap;

const FE06: &str = include_str!("../../../tests/frontend/vectors/FE-06-units.json");
const FE06_H: &str = include_str!("../../../tests/frontend/vectors/FE-06-units-h.json");
const FE202: &str = include_str!("../../../tests/frontend/vectors/FE-202-alert-value-text.json");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fe06 {
    id: String,
    cases: Vec<Case06>,
    #[serde(rename = "toFixed")]
    to_fixed: Vec<Fixed>,
    #[serde(rename = "autoDecimals")]
    auto_decimals: Vec<Auto>,
    time: Vec<Time>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case06 {
    unit: String,
    v: Box<RawValue>,
    d: Option<u32>,
    expect: String,
    exact: Option<String>,
    /// The mark of the units of milestone F. The test runs these items as the others.
    #[serde(rename = "new")]
    _new: Option<IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fixed {
    v: Box<RawValue>,
    d: Option<u32>,
    expect: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Auto {
    v: Box<RawValue>,
    expect: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Time {
    ms: Box<RawValue>,
    zone: String,
    expect: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fe06H {
    id: String,
    #[serde(rename = "source")]
    _source: IgnoredAny,
    decimals: Vec<Option<u32>>,
    values: Vec<Box<RawValue>>,
    units: BTreeMap<String, Vec<Vec<String>>>,
    /// The field display of the page (a number, a text or a bool field with a unit): the Rust copy has none.
    #[serde(rename = "display")]
    _display: IgnoredAny,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fe202 {
    id: String,
    cases: Vec<Item202>,
    message: Vec<Item202>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Item202 {
    unit: String,
    v: Box<RawValue>,
    expect: String,
}

/// A value of a file: a number, or the text `"NaN"`, `"Infinity"` or `"-Infinity"`.
fn value(raw: &RawValue) -> f64 {
    match raw.get() {
        r#""NaN""# => f64::NAN,
        r#""Infinity""# => f64::INFINITY,
        r#""-Infinity""# => f64::NEG_INFINITY,
        text => text.parse().unwrap_or_else(|_| panic!("not a number: {text}")),
    }
}

#[test]
fn fe06_cases_to_fixed_auto_decimals_and_the_utc_times() {
    let file: Fe06 = serde_json::from_str(FE06).expect("FE-06-units.json");
    assert_eq!(file.id, "FE-06");
    let mut run = 0;
    for c in file.cases.iter().filter(|c| c.exact.is_none()) {
        let got = format_number(value(&c.v), &c.unit, c.d).joined();
        assert_eq!(got, c.expect, "{} {} {:?}", c.unit, c.v.get(), c.d);
        run += 1;
    }
    // The items with `exact` hold the exact path of a `number_text` value, which a message never has (28.11, rule 3).
    assert!(run > 0 && run < file.cases.len());
    for c in &file.to_fixed {
        assert_eq!(to_fixed(value(&c.v), c.d), c.expect, "toFixed {} {:?}", c.v.get(), c.d);
    }
    for c in &file.auto_decimals {
        assert_eq!(auto_decimals(value(&c.v)), c.expect, "autoDecimals {}", c.v.get());
    }
    let utc: Vec<&Time> = file.time.iter().filter(|c| c.zone == "utc").collect();
    assert!(!utc.is_empty());
    for c in utc {
        assert_eq!(format_time_utc(value(&c.ms)).as_deref(), Some(c.expect.as_str()), "time {}", c.ms.get());
    }
}

#[test]
fn fe06_h_the_table_units() {
    let file: Fe06H = serde_json::from_str(FE06_H).expect("FE-06-units-h.json");
    assert_eq!(file.id, "FE-06");
    assert!(!file.units.is_empty());
    for (unit, rows) in &file.units {
        assert_eq!(rows.len(), file.decimals.len(), "{unit}: one row for each decimals");
        for (row, d) in rows.iter().zip(&file.decimals) {
            assert_eq!(row.len(), file.values.len(), "{unit}: one text for each value");
            for (text, v) in row.iter().zip(&file.values) {
                assert_eq!(&format_number(value(v), unit, *d).joined(), text, "{unit} {} decimals {d:?}", v.get());
            }
        }
    }
}

#[test]
fn fe202_the_lists_cases_and_message() {
    let file: Fe202 = serde_json::from_str(FE202).expect("FE-202-alert-value-text.json");
    assert_eq!(file.id, "FE-202");
    assert!(!file.cases.is_empty() && !file.message.is_empty());
    // The page runs `cases` through `formatNumber` with no decimals: the copy gives the same text, and the message
    // gives it too.
    for c in &file.cases {
        let v = value(&c.v);
        assert_eq!(format_number(v, &c.unit, None).joined(), c.expect, "cases {} {}", c.unit, c.v.get());
        assert_eq!(value_text(v, &c.unit), c.expect, "cases {} {}", c.unit, c.v.get());
    }
    // `message` holds the rules of 28.11 that the page does not apply: rule 5 and the removal of the spaces of rule 1.
    for c in &file.message {
        assert_eq!(value_text(value(&c.v), &c.unit), c.expect, "message {} {}", c.unit, c.v.get());
    }
}
