// SPDX-License-Identifier: MIT OR Apache-2.0
//! Helpers that the Kafka tests share: a source with known lists, and short calls of the engine.
#![allow(dead_code)]

use hune_core::error::ErrorCode;
use hune_core::kafka::{
    KafkaExpandError, KafkaExpandRequest, KafkaPlan, KafkaSaveResult, MessagesPlan, PlanBody, SaveContext, prepare,
    save_checks,
};
use hune_core::mongo::WarnKind;
use hune_core::sql::{
    RequestValues, ResolvedValues, SqlUse, TextValueType, VariableDef, check_time_range, resolve_values,
};

pub const TOPICS: [&str; 3] = ["orders", "refunds", "audit"];
pub const GROUPS: [&str; 2] = ["billing", "shipping"];
pub const FROM_MS: i64 = 1_794_211_200_000;
pub const TO_MS: i64 = 1_794_232_800_000;

pub fn topics() -> Vec<String> {
    TOPICS.iter().map(|s| (*s).to_owned()).collect()
}

pub fn groups() -> Vec<String> {
    GROUPS.iter().map(|s| (*s).to_owned()).collect()
}

/// The variables that the tests use.
pub fn defs() -> Vec<VariableDef> {
    vec![
        VariableDef::text("host", TextValueType::Text),
        VariableDef::text("n", TextValueType::Text),
        VariableDef::query("hosts", true, true, None),
        VariableDef::query("one", false, false, None),
        VariableDef::custom("env", &["prod", "$dev", "a.b"], false, false, None),
        VariableDef::custom("envs", &["prod", "dev"], true, true, None),
    ]
}

pub fn save(text: &str) -> KafkaSaveResult {
    save_with(text, &defs(), Some(&groups()))
}

pub fn save_with(text: &str, variables: &[VariableDef], groups: Option<&[String]>) -> KafkaSaveResult {
    let t = topics();
    save_checks(&[text], &SaveContext { variables, topics: &t, groups, usage: SqlUse::Panel })
}

/// The codes of the faults of a save, in order.
pub fn save_codes(text: &str) -> Vec<ErrorCode> {
    save(text).faults.iter().map(|f| f.code).collect()
}

pub fn warning_kinds(text: &str) -> Vec<WarnKind> {
    save(text).warnings.iter().map(|w| w.kind).collect()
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

/// Runs the whole expansion on one text.
pub fn run_with(
    text: &str,
    defs: &[VariableDef],
    req: &RequestValues,
    groups: Option<&[String]>,
) -> Result<KafkaPlan, KafkaExpandError> {
    let values = resolve_values(defs, req).expect("request values");
    let range = check_time_range(FROM_MS, TO_MS).unwrap();
    let t = topics();
    prepare(&[text], &KafkaExpandRequest { values: &values, range, topics: &t, groups })
}

pub fn run(text: &str, req: &RequestValues) -> Result<KafkaPlan, KafkaExpandError> {
    run_with(text, &defs(), req, Some(&groups()))
}

pub fn run_plain(text: &str) -> Result<KafkaPlan, KafkaExpandError> {
    run(text, &RequestValues::new())
}

/// The messages plan of a text that expands with no error.
pub fn messages(text: &str) -> MessagesPlan {
    match run_plain(text).unwrap_or_else(|e| panic!("{text}: {e}")).body {
        PlanBody::Messages(m) => m,
        other => panic!("{other:?}"),
    }
}
