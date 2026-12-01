// SPDX-License-Identifier: MIT OR Apache-2.0
//! The placeholder `$__keys` of a lookup query for ClickHouse and PostgreSQL (4.25b, 7.91, 7.98): the expansion
//! (LJ13) and the checks at save (LJ12) of 16.3.

use hune_core::error::ErrorCode;
use hune_core::sql::{
    Dialect, ExpandError, ExpandRequest, ResolvedValues, SaveCheckResult, SqlInvalidKind, SqlUse, check_time_range,
    compute_interval, expand_for, save_checks_for,
};

const FROM: i64 = 1_794_211_200_000;
const TO: i64 = 1_794_232_800_000;

const MISSING: &str = "A lookup query must use $__keys.";
const ADHOC: &str = "$__adhocFilters is not permitted in a query that has a lookup.";
const OUTSIDE: &str = "$__keys is permitted only in the text of a lookup (4.25b).";

fn expand_keys(dialect: Dialect, sql: &str, keys: Option<&[&str]>) -> Result<String, ExpandError> {
    let keys: Option<Vec<String>> = keys.map(|k| k.iter().map(|s| (*s).to_owned()).collect());
    let values = ResolvedValues::default();
    let range = check_time_range(FROM, TO).unwrap();
    let interval = Some(compute_interval(&range, 1200, 1).unwrap());
    expand_for(
        dialect,
        &ExpandRequest { sql, values: &values, range, interval, max_query_size: 1 << 20, keys: keys.as_deref() },
    )
}

/// The vectors of the expansion (16.3, LJ13) and the places of 7.98 item 6.
const VECTORS: &str = include_str!("../../../tests/golden/lookup/expand_sql.json");

fn vectors() -> serde_json::Value {
    serde_json::from_str(VECTORS).expect("expand_sql.json")
}

fn dialect_of(text: &str) -> Dialect {
    match text {
        "clickhouse" => Dialect::ClickHouse,
        "postgres" => Dialect::Postgres,
        other => panic!("expand_sql.json: the dialect {other:?} is unknown"),
    }
}

/// The keys of a case: a list, `null` (no keys) or `{first, count}` (the decimal texts from `first`).
fn keys_of(name: &str, keys: &serde_json::Value) -> Option<Vec<String>> {
    match keys {
        serde_json::Value::Null => None,
        serde_json::Value::Array(items) => Some(
            items.iter().map(|k| k.as_str().unwrap_or_else(|| panic!("{name}: a key is a text")).to_owned()).collect(),
        ),
        serde_json::Value::Object(range) => {
            let first = range["first"].as_u64().unwrap_or_else(|| panic!("{name}: first"));
            let count = range["count"].as_u64().unwrap_or_else(|| panic!("{name}: count"));
            Some((first..first + count).map(|k| k.to_string()).collect())
        }
        other => panic!("{name}: keys {other}"),
    }
}

fn kind_of(name: &str, text: &str) -> SqlInvalidKind {
    match text {
        "lexer" => SqlInvalidKind::Lexer,
        "statement" => SqlInvalidKind::Statement,
        "macro" => SqlInvalidKind::Macro,
        "placeholder" => SqlInvalidKind::Placeholder,
        "context" => SqlInvalidKind::Context,
        "parameter" => SqlInvalidKind::Parameter,
        other => panic!("{name}: the kind {other:?} is unknown"),
    }
}

// ---- LJ13: the expansion on the vectors ----

#[test]
fn lj13_the_vectors_of_expand_sql_json() {
    let file = vectors();
    let cases = file["cases"].as_array().expect("cases");
    let mut seen = std::collections::BTreeSet::new();
    for case in cases {
        let case = case.as_object().expect("a case is an object");
        let name = case["name"].as_str().expect("name");
        for member in case.keys() {
            assert!(
                ["name", "dialect", "sql", "keys", "out", "each", "refused", "invalid", "message"]
                    .contains(&member.as_str()),
                "{name}: the member {member:?} is unknown"
            );
        }
        let dialect = dialect_of(case["dialect"].as_str().expect("dialect"));
        let sql = case["sql"].as_str().expect("sql");
        let keys = keys_of(name, &case["keys"]);
        let refs: Option<Vec<&str>> = keys.as_ref().map(|k| k.iter().map(String::as_str).collect());
        let got = expand_keys(dialect, sql, refs.as_deref());
        let outcomes = ["out", "refused", "invalid"].iter().filter(|m| case.contains_key(**m)).count();
        assert_eq!(outcomes, 1, "{name}: a case has one outcome");
        if let Some(out) = case.get("out") {
            let mut want = out.as_str().expect("out").to_owned();
            if let Some(each) = case.get("each") {
                let each = each.as_str().expect("each");
                let list: Vec<String> = keys.iter().flatten().map(|k| each.replace("{}", k)).collect();
                want = want.replace("{keys}", &list.join(","));
            }
            assert_eq!(got.as_deref(), Ok(want.as_str()), "{name}");
            seen.insert(format!("{dialect:?} out"));
        } else if let Some(variable) = case.get("refused") {
            match got {
                Err(ExpandError::ValueRefused(v)) => assert_eq!(Some(v.variable.as_str()), variable.as_str(), "{name}"),
                other => panic!("{name}: {other:?}"),
            }
            seen.insert(format!("{dialect:?} refused"));
        } else {
            let kind = case["invalid"].as_str().expect("invalid");
            match got {
                Err(ExpandError::Invalid(i)) => {
                    assert_eq!(i.kind, kind_of(name, kind), "{name}");
                    if let Some(message) = case.get("message") {
                        assert_eq!(Some(i.message.as_str()), message.as_str(), "{name}");
                    }
                }
                other => panic!("{name}: {other:?}"),
            }
            seen.insert(format!("{dialect:?} invalid"));
        }
    }
    // Each dialect has each outcome.
    assert_eq!(seen.len(), 6, "{seen:?}");
}

// ---- LJ12: the checks at save ----

fn check(dialect: Dialect, sql: &str, usage: SqlUse) -> SaveCheckResult {
    save_checks_for(dialect, sql, usage, &[])
}

fn messages(r: &SaveCheckResult) -> Vec<(ErrorCode, usize, usize, &str)> {
    r.faults.iter().map(|f| (f.code, f.line_index, f.column, f.message.as_str())).collect()
}

const DIALECTS: [Dialect; 2] = [Dialect::ClickHouse, Dialect::Postgres];

#[test]
fn lj12_a_lookup_text_must_use_keys_in_code() {
    for d in DIALECTS {
        let r = check(d, "SELECT email FROM users WHERE id IN ($__keys)", SqlUse::Lookup);
        assert!(r.faults.is_empty(), "{d:?}: {:?}", r.faults);
        let r = check(d, "SELECT email FROM users WHERE id IN (${__keys:csv})", SqlUse::Lookup);
        assert!(r.faults.is_empty(), "{d:?}: {:?}", r.faults);
        // No `$__keys`: one fault at the first line.
        let r = check(d, "SELECT email\nFROM users", SqlUse::Lookup);
        assert_eq!(messages(&r), [(ErrorCode::BadFormat, 0, 1, MISSING)], "{d:?}");
        let item = r.faults[0].to_validation_error("/sections/0/panels/2/data/query/lookup/sql");
        assert_eq!(item.pointer, "/sections/0/panels/2/data/query/lookup/sql/0");
        // A comment does not count.
        let r = check(d, "SELECT 1 FROM users -- $__keys", SqlUse::Lookup);
        assert_eq!(messages(&r), [(ErrorCode::BadFormat, 0, 1, MISSING)], "{d:?}");
        // The interval macros stay valid: a lookup has the interval of the panel.
        let r = check(d, "SELECT $__interval_s FROM users WHERE id IN ($__keys)", SqlUse::Lookup);
        assert!(r.faults.is_empty(), "{d:?}: {:?}", r.faults);
    }
}

#[test]
fn lj12_a_lookup_text_refuses_another_format_of_keys() {
    for d in DIALECTS {
        for format in ["json", "raw", "singlequote", "sqlstring", "pipe"] {
            let r = check(d, &format!("SELECT 1 WHERE id IN (${{__keys:{format}}})"), SqlUse::Lookup);
            assert!(r.faults.iter().any(|f| f.code == ErrorCode::BadFormat && f.message.contains(format)), "{d:?}");
            assert!(r.faults.iter().all(|f| f.code == ErrorCode::BadFormat), "{d:?} {format}");
        }
    }
}

#[test]
fn lj12_keys_outside_a_lookup_are_not_permitted() {
    for d in DIALECTS {
        for usage in [SqlUse::Panel, SqlUse::Variable, SqlUse::Annotation, SqlUse::LookupQuery] {
            let r = check(d, "SELECT 1 WHERE id IN ($__keys)", usage);
            assert_eq!(messages(&r), [(ErrorCode::NotPermitted, 0, 23, OUTSIDE)], "{d:?} {usage:?}");
            let r = check(d, "SELECT 1 WHERE id IN (${__keys:csv})", usage);
            assert_eq!(codes(&r), [ErrorCode::NotPermitted], "{d:?} {usage:?}");
            // A comment stays text. A string and a quoted name do not (7.98 item 9).
            let r = check(d, "SELECT 1 -- $__keys\n/* $__keys */", usage);
            assert!(r.faults.is_empty(), "{d:?} {usage:?}: {:?}", r.faults);
            for sql in ["SELECT '$__keys'", "SELECT \"x${__keys}\"", "SELECT 'a' -- $__keys\n, '${__keys:csv}'"] {
                let r = check(d, sql, usage);
                assert!(!r.faults.is_empty(), "{d:?} {usage:?} {sql}");
                assert!(r.faults.iter().all(|f| f.code == ErrorCode::NotPermitted && f.message == OUTSIDE), "{sql}");
            }
        }
    }
}

fn codes(r: &SaveCheckResult) -> Vec<ErrorCode> {
    r.faults.iter().map(|f| f.code).collect()
}

#[test]
fn lj12_ad_hoc_filters_are_not_permitted_with_a_lookup() {
    for d in DIALECTS {
        let r = check(d, "SELECT 1 FROM t WHERE $__adhocFilters AND id IN ($__keys)", SqlUse::Lookup);
        assert_eq!(messages(&r), [(ErrorCode::NotPermitted, 0, 23, ADHOC)], "{d:?}");
        let r = check(d, "SELECT 1 FROM t WHERE $__adhocFilters", SqlUse::LookupQuery);
        assert_eq!(messages(&r), [(ErrorCode::NotPermitted, 0, 23, ADHOC)], "{d:?}");
    }
}

#[test]
fn lj12_a_query_that_has_a_lookup_reads_as_a_panel() {
    for d in DIALECTS {
        let sql = "SELECT $__interval_s AS s, count() FROM t WHERE x = 1 GROUP BY s -- $__keys";
        let panel = check(d, sql, SqlUse::Panel);
        let a = check(d, sql, SqlUse::LookupQuery);
        assert_eq!(panel, a, "{d:?}");
        assert!(a.faults.is_empty(), "{d:?}: {:?}", a.faults);
        // A variable has no interval: this is the contrast that proves the arms differ.
        let v = check(d, sql, SqlUse::Variable);
        assert_eq!(codes(&v), [ErrorCode::NotPermitted], "{d:?}");
    }
}

// ---- 7.98 items 4, 6 and 9: the places of `$__keys`, at save (LJ12) and at run (LJ13) ----

const CODE_ONLY: &str = "$__keys is permitted only in code, outside the argument of a macro (4.25b).";

/// The texts of `forbidden_places` of the vectors: the first `$__keys` is in a place other than code, or in a macro
/// argument, and the second is code (7.98 item 6).
fn bad_places(dialect: Dialect) -> Vec<String> {
    let name = match dialect {
        Dialect::ClickHouse => "clickhouse",
        Dialect::Postgres => "postgres",
        // D169: a `mysql` source is not a kind of B, so the vectors of 7.91 hold no text for its dialect.
        Dialect::MySql => panic!("no vectors of 7.91 for the dialect mysql (D169)"),
    };
    let file = vectors();
    let texts = file["forbidden_places"][name].as_array().unwrap_or_else(|| panic!("forbidden_places.{name}"));
    let texts: Vec<String> = texts.iter().map(|t| t.as_str().expect("a text").to_owned()).collect();
    assert!(texts.len() >= 5, "{name}: {texts:?}");
    texts
}

#[test]
fn lj12_keys_in_a_lookup_text_are_valid_in_code_outside_a_macro_argument_only() {
    for d in DIALECTS {
        for sql in bad_places(d).iter().map(String::as_str) {
            let r = check(d, sql, SqlUse::Lookup);
            let faults = messages(&r);
            assert_eq!(faults.len(), 1, "{d:?} {sql}: {faults:?}");
            assert_eq!((faults[0].0, faults[0].3), (ErrorCode::NotPermitted, CODE_ONLY), "{d:?} {sql}");
            // The fault is at a `$` of a `$__keys`.
            let at = faults[0].2 - 1;
            assert_eq!(sql.chars().nth(at), Some('$'), "{d:?} {sql}");
            assert!(
                sql[sql.char_indices().nth(at).unwrap().0..].starts_with("$__keys")
                    || sql[sql.char_indices().nth(at).unwrap().0..].starts_with("${__keys")
            );
        }
    }
}

#[test]
fn lj12_keys_in_every_place_but_a_comment_are_not_permitted_outside_a_lookup() {
    for d in DIALECTS {
        for usage in [SqlUse::Panel, SqlUse::Variable, SqlUse::Annotation, SqlUse::LookupQuery] {
            for sql in bad_places(d).iter().map(String::as_str) {
                let r = check(d, sql, usage);
                // Each `$__keys` of the text is a fault.
                assert_eq!(r.faults.len(), sql.matches("__keys").count(), "{d:?} {usage:?} {sql}");
                assert!(
                    r.faults.iter().all(|f| f.code == ErrorCode::NotPermitted && f.message == OUTSIDE),
                    "{d:?} {usage:?} {sql}: {:?}",
                    r.faults
                );
            }
        }
    }
}

#[test]
fn lj13_the_expansion_refuses_keys_in_a_forbidden_place() {
    for d in DIALECTS {
        for sql in bad_places(d).iter().map(String::as_str) {
            match expand_keys(d, sql, Some(&["1", "2"])) {
                Err(ExpandError::Invalid(i)) => {
                    assert!(matches!(i.kind, SqlInvalidKind::Context | SqlInvalidKind::Macro), "{d:?} {sql}: {i:?}");
                    assert_eq!(i.message, CODE_ONLY, "{d:?} {sql}");
                    assert_eq!(i.stage, hune_core::sql::Stage::Stored);
                    assert!(i.line.is_some() && i.column.is_some());
                }
                other => panic!("{d:?} {sql}: {other:?}"),
            }
            // The same text without keys is refused too: the name is valid only in a lookup.
            let e = expand_keys(d, sql, None).unwrap_err();
            assert_eq!(e.api_code(), "sql_invalid", "{d:?} {sql}");
            assert!(e.is_document_fault(), "{d:?} {sql}");
        }
    }
}

#[test]
fn lj13_the_expansion_of_a_lookup_text_needs_one_keys_in_code() {
    for d in DIALECTS {
        for sql in ["SELECT 1", "SELECT 1 -- $__keys", "SELECT 1 /* ${__keys} */ FROM t"] {
            match expand_keys(d, sql, Some(&["1"])) {
                Err(e @ ExpandError::Invalid(_)) => {
                    assert_eq!(e.api_code(), "sql_invalid");
                    assert!(e.is_document_fault());
                    assert_eq!(e.to_string(), MISSING, "{d:?} {sql}");
                }
                other => panic!("{d:?} {sql}: {other:?}"),
            }
        }
        // A text with no `$__keys` needs no keys when the request has none: the text is the text of a query.
        assert_eq!(expand_keys(d, "SELECT 1", None).unwrap(), "SELECT 1");
    }
}

#[test]
fn lj13_a_request_member_named_keys_is_a_bad_request() {
    // 7.91: the request has no member for the keys, so a member `__keys` names no variable of the document.
    let mut values = hune_core::sql::RequestValues::new();
    values.insert("__keys", false, &["1"]);
    match hune_core::sql::resolve_values(&[], &values) {
        Err(hune_core::sql::ValuesError::BadRequest(_)) => {}
        other => panic!("{other:?}"),
    }
}

#[test]
fn lj13_the_query_parameter_form_of_keys_is_a_document_error() {
    // 7.91: 7.6a refuses a name that starts with `__`.
    let r = expand_keys(
        Dialect::ClickHouse,
        "SELECT 1 WHERE id IN ($__keys) AND x IN {__keys:Array(String)}",
        Some(&["1"]),
    );
    assert!(r.is_err(), "{r:?}");
    let r = save_checks_for(
        Dialect::ClickHouse,
        "SELECT 1 WHERE x IN {__keys:Array(String)} AND id IN ($__keys)",
        SqlUse::Lookup,
        &[],
    );
    assert!(!r.faults.is_empty());
}

#[test]
fn lj12_keys_in_the_interval_argument_of_a_group_macro_are_refused() {
    let sql = "SELECT $__timeGroup(ts, $__keys) FROM t WHERE id IN ($__keys)";
    let r = check(Dialect::Postgres, sql, SqlUse::Lookup);
    assert!(r.faults.iter().any(|f| f.code == ErrorCode::NotPermitted && f.message == CODE_ONLY), "{:?}", r.faults);
    assert!(expand_keys(Dialect::Postgres, sql, Some(&["1"])).is_err());
}
