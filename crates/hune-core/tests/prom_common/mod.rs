// SPDX-License-Identifier: MIT OR Apache-2.0
//! Helpers that the PromQL tests share: variables of the document, requests and short calls of the engine.
#![allow(dead_code)]

use hune_core::prom::{PromExpandError, PromExpandRequest, PromPlan, PromUse, prepare};
use hune_core::sql::{
    RequestValues, ResolvedValues, TextValueType, VariableDef, check_time_range, resolve_values,
};

pub const FROM_MS: i64 = 1_794_211_200_000;
pub const TO_MS: i64 = 1_794_232_800_000;
pub const SCRAPE_MS: u64 = 15_000;
pub const BIG: u64 = 1_000_000;

/// The variables of the tests.
pub fn defs() -> Vec<VariableDef> {
    vec![
        // Free text.
        VariableDef::text("t", TextValueType::Text),
        VariableDef::query("m", true, false, None),
        VariableDef::query("q", false, false, None),
        VariableDef::query("qa", true, true, None),
        VariableDef::query("av", true, true, Some(".*")),
        // Author text.
        VariableDef::custom("c", &["prod", "a.b", "x`y"], false, false, None),
        VariableDef::custom("cm", &["prod", "a.b"], true, true, None),
        VariableDef::constant("k", "k.v"),
        VariableDef::interval("iv", &["1m", "5m"], None),
    ]
}

pub fn request(items: &[(&str, bool, &[&str])]) -> RequestValues {
    let mut r = RequestValues::new();
    for (n, a, v) in items {
        r.insert(n, *a, v);
    }
    r
}

pub fn resolved(req: &RequestValues) -> ResolvedValues {
    resolve_values(&defs(), req).expect("request values")
}

/// The usual request: `t`, `m`, `q`, `qa`, `av`, `c`, `cm` and `iv` with plain values.
pub fn usual() -> RequestValues {
    request(&[
        ("t", false, &["a.b"]),
        ("m", false, &["a.b", "c\"d"]),
        ("q", false, &["v"]),
        ("qa", false, &["x", "y"]),
        ("av", false, &["x"]),
        ("c", false, &["a.b"]),
        ("cm", false, &["prod", "a.b"]),
        ("iv", false, &["5m"]),
    ])
}

pub fn panel(max_data_points: u32, min_interval_ms: Option<u64>) -> PromUse {
    PromUse::Panel { instant: false, max_data_points, min_interval_ms }
}

pub fn run_full(
    text: &str,
    req: &RequestValues,
    usage: PromUse,
    from: i64,
    to: i64,
    max_query_size: u64,
) -> Result<PromPlan, PromExpandError> {
    let values = resolved(req);
    let range = check_time_range(from, to).unwrap();
    prepare(
        &[text],
        &PromExpandRequest { values: &values, range, usage, scrape_interval_ms: SCRAPE_MS, max_query_size },
    )
}

/// A panel query of 6 hours and 1,200 points.
pub fn run(text: &str, req: &RequestValues) -> Result<PromPlan, PromExpandError> {
    run_full(text, req, panel(1200, None), FROM_MS, TO_MS, BIG)
}

/// The final text of a query that expands with no error.
pub fn expand(text: &str, req: &RequestValues) -> String {
    match run(text, req) {
        Ok(p) => p.text(),
        Err(e) => panic!("{text}: {e}"),
    }
}

pub fn code(text: &str, req: &RequestValues) -> &'static str {
    match run(text, req) {
        Ok(p) => panic!("{text}: gives {}", p.text()),
        Err(e) => e.api_code(),
    }
}

pub fn variable(text: &str, req: &RequestValues) -> Result<PromPlan, PromExpandError> {
    run_full(text, req, PromUse::Variable, FROM_MS, TO_MS, BIG)
}
