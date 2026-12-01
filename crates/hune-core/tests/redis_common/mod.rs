// SPDX-License-Identifier: MIT OR Apache-2.0
//! Helpers that the Redis tests share: a source with known lists, and short calls of the engine.
#![allow(dead_code)]

use hune_core::error::ErrorCode;
use hune_core::mongo::WarnKind;
use hune_core::redis::pattern::{KeyPattern, PatternUse};
use hune_core::redis::{
    KeyLists, RedisExpandError, RedisExpandRequest, RedisPlan, RedisPrepared, RedisSaveResult, SaveContext, prepare,
    save_checks,
};
use hune_core::sql::{RequestValues, ResolvedValues, SqlUse, TextValueType, VariableDef, resolve_values};

/// The lists of the test source: the patterns of `keys`, then the patterns of `redact`.
pub const KEYS: [&str; 7] = ["rpc:ban:*", "rpc:token:*", "hb:*", "board:daily", "cfg:main", "sess:*", "cfg:secret"];
pub const REDACT: [&str; 2] = ["rpc:token:*", "cfg:secret"];

pub fn lists() -> KeyLists {
    let keys = KEYS.iter().map(|p| KeyPattern::parse(p, PatternUse::Keys).unwrap()).collect();
    let redact = REDACT.iter().map(|p| KeyPattern::parse(p, PatternUse::Redact).unwrap()).collect();
    KeyLists::new(keys, redact)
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

pub fn save(text: &str) -> RedisSaveResult {
    save_with(text, &defs(), &lists())
}

pub fn save_with(text: &str, variables: &[VariableDef], lists: &KeyLists) -> RedisSaveResult {
    save_checks(&[text], &SaveContext { variables, lists, usage: SqlUse::Panel })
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
    lists: &KeyLists,
) -> Result<RedisPrepared, RedisExpandError> {
    let values = resolve_values(defs, req).expect("request values");
    prepare(&[text], &RedisExpandRequest { values: &values }, lists)
}

pub fn run(text: &str, req: &RequestValues) -> Result<RedisPrepared, RedisExpandError> {
    run_with(text, &defs(), req, &lists())
}

pub fn run_plain(text: &str) -> Result<RedisPrepared, RedisExpandError> {
    run(text, &RequestValues::new())
}

/// The plan of a text that expands with no error.
pub fn plan(text: &str) -> RedisPlan {
    run_plain(text).unwrap_or_else(|e| panic!("{text}: {e}")).plan
}
