// SPDX-License-Identifier: MIT OR Apache-2.0
//! The placeholder `$__keys` of a lookup query for MongoDB (4.25b, 7.92, 7.98): the expansion (LJ15), the checks at
//! save (LJ12), and the use of a kafka source (LJ12) of 16.3. The seeded test of hostile keys (LJ16) is in
//! `mongo_random.rs`.

mod mongo_common;

use hune_core::error::ErrorCode;
use hune_core::kafka::{SaveContext as KafkaContext, save_checks as kafka_save_checks};
use hune_core::mongo::{
    InvalidKind, MongoExpandError, MongoExpandRequest, MongoQuery, MongoSaveResult, MongoValue, QueryBody, prepare,
};
use hune_core::sql::{RequestValues, SqlUse, VariableDef, check_time_range, compute_interval, resolve_values};
use mongo_common::*;

const MISSING: &str = "A lookup query must use $__keys.";
const OUTSIDE: &str = "$__keys is permitted only in the text of a lookup (4.25b).";

fn run_keys(text: &str, keys: Option<&[&str]>) -> Result<MongoQuery, MongoExpandError> {
    let keys: Option<Vec<String>> = keys.map(|k| k.iter().map(|s| (*s).to_owned()).collect());
    let values = resolve_values(&defs(), &RequestValues::new()).unwrap();
    let range = check_time_range(FROM_MS, TO_MS).unwrap();
    let interval = Some(compute_interval(&range, 1200, 1).unwrap());
    let (c, d) = (collections(), databases());
    prepare(
        &[text],
        &MongoExpandRequest {
            keys: keys.as_deref(),
            values: &values,
            range,
            interval,
            max_query_size: 262_144,
            collections: &c,
            databases: &d,
        },
    )
}

/// The query of the owner's case, with `leaf` as the value of `$in`.
fn find_text(leaf: &str) -> String {
    format!(
        r#"{{"collection":"hosts","find":{{"filter":{{"user_id":{{"$in":{leaf}}}}},"projection":{{"_id":0,"user_id":1,"email":1}}}}}}"#
    )
}

/// The value of `filter.user_id.$in` of the expanded query.
fn in_of(q: &MongoQuery) -> MongoValue {
    let QueryBody::Find(spec) = &q.body else { panic!("not a find") };
    let (_, user_id) = spec.filter.iter().find(|(k, _)| k == "user_id").expect("user_id");
    user_id.get("$in").expect("$in").clone()
}

fn keys_in(leaf: &str, keys: &[&str]) -> Result<MongoValue, MongoExpandError> {
    run_keys(&find_text(leaf), Some(keys)).map(|q| in_of(&q))
}

fn invalid_kind(r: Result<MongoValue, MongoExpandError>) -> InvalidKind {
    match r {
        Err(MongoExpandError::Invalid(i)) => i.kind,
        other => panic!("{other:?}"),
    }
}

// ---- LJ15: the expansion on the vectors ----

/// The vectors of the expansion (16.3, LJ15).
const VECTORS: &str = include_str!("../../../tests/golden/lookup/expand_mongo.json");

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

fn invalid_kind_of(name: &str, text: &str) -> InvalidKind {
    match text {
        "json" => InvalidKind::Json,
        "limit" => InvalidKind::Limit,
        "top" => InvalidKind::Top,
        "grammar" => InvalidKind::Grammar,
        "macro" => InvalidKind::Macro,
        "placeholder" => InvalidKind::Placeholder,
        "reference" => InvalidKind::Reference,
        "guard" => InvalidKind::Guard,
        other => panic!("{name}: the kind {other:?} is unknown"),
    }
}

/// Reads an expected value: a text of Extended JSON, so the keys of a document keep their order.
fn extended(name: &str, value: &serde_json::Value) -> MongoValue {
    let text = value.as_str().unwrap_or_else(|| panic!("{name}: an expected value is a text"));
    MongoValue::from_extended_json(text).unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

/// Checks the outcome of one case. `got` is the value of `$in` for a leaf case, or the whole tree for a text case.
fn check_outcome(
    name: &str,
    case: &serde_json::Map<String, serde_json::Value>,
    got: Result<MongoValue, MongoExpandError>,
    outcomes: &mut std::collections::BTreeSet<&'static str>,
) {
    let known = ["name", "leaf", "text", "keys", "array", "array_len", "tree", "refused", "reason", "reason_contains"];
    for member in case.keys() {
        assert!(known.contains(&member.as_str()) || member == "invalid", "{name}: the member {member:?} is unknown");
    }
    let count = ["array", "array_len", "tree", "refused", "invalid"].iter().filter(|m| case.contains_key(**m)).count();
    assert_eq!(count, 1, "{name}: a case has one outcome");
    if let Some(want) = case.get("array").or_else(|| case.get("tree")) {
        assert_eq!(got.as_ref().ok(), Some(&extended(name, want)), "{name}: {got:?}");
        outcomes.insert("value");
    } else if let Some(len) = case.get("array_len") {
        match got {
            Ok(MongoValue::Array(items)) => assert_eq!(Some(items.len() as u64), len.as_u64(), "{name}"),
            other => panic!("{name}: {other:?}"),
        }
        outcomes.insert("value");
    } else if let Some(variable) = case.get("refused") {
        let Err(MongoExpandError::ValueRefused(v)) = got else { panic!("{name}: {got:?}") };
        assert_eq!(Some(v.variable.as_str()), variable.as_str(), "{name}");
        if let Some(reason) = case.get("reason") {
            assert_eq!(Some(v.reason.as_str()), reason.as_str(), "{name}");
        }
        if let Some(part) = case.get("reason_contains") {
            assert!(v.reason.contains(part.as_str().expect("reason_contains")), "{name}: {}", v.reason);
        }
        outcomes.insert("refused");
    } else {
        let kind = invalid_kind_of(name, case["invalid"].as_str().expect("invalid"));
        let Err(MongoExpandError::Invalid(i)) = got else { panic!("{name}: {got:?}") };
        assert_eq!(i.kind, kind, "{name}: {i:?}");
        outcomes.insert("invalid");
    }
}

#[test]
fn lj15_the_vectors_of_expand_mongo_json() {
    let file: serde_json::Value = serde_json::from_str(VECTORS).expect("expand_mongo.json");
    let collections: Vec<String> =
        file["collections"].as_array().expect("collections").iter().map(|c| c.as_str().unwrap().to_owned()).collect();
    let run = |text: &str, keys: Option<&[String]>| {
        let values = resolve_values(&defs(), &RequestValues::new()).unwrap();
        let range = check_time_range(FROM_MS, TO_MS).unwrap();
        let interval = Some(compute_interval(&range, 1200, 1).unwrap());
        let d = databases();
        let request = MongoExpandRequest {
            keys,
            values: &values,
            range,
            interval,
            max_query_size: 262_144,
            collections: &collections,
            databases: &d,
        };
        prepare(&[text], &request)
    };
    let mut outcomes = std::collections::BTreeSet::new();
    for case in file["leaf_cases"].as_array().expect("leaf_cases") {
        let case = case.as_object().expect("a case is an object");
        let name = case["name"].as_str().expect("name");
        let keys = keys_of(name, &case["keys"]);
        let got = run(&find_text(case["leaf"].as_str().expect("leaf")), keys.as_deref()).map(|q| in_of(&q));
        check_outcome(name, case, got, &mut outcomes);
    }
    for case in file["text_cases"].as_array().expect("text_cases") {
        let case = case.as_object().expect("a case is an object");
        let name = case["name"].as_str().expect("name");
        let keys = keys_of(name, &case["keys"]);
        let got = run(case["text"].as_str().expect("text"), keys.as_deref()).map(|q| q.to_value());
        check_outcome(name, case, got, &mut outcomes);
    }
    assert_eq!(outcomes.len(), 3, "{outcomes:?}");
}

// ---- LJ12: the checks at save ----

fn save_use(text: &str, usage: SqlUse) -> MongoSaveResult {
    save_with(text, &defs(), usage)
}

fn lookup_text(leaf: &str) -> String {
    format!(r#"{{"collection":"hosts","aggregate":[{{"$match":{{"host":{{"$in":{leaf}}}}}}}]}}"#)
}

fn faults(r: &MongoSaveResult) -> Vec<(ErrorCode, usize, String)> {
    r.faults.iter().map(|f| (f.code, f.line_index, f.message.clone())).collect()
}

#[test]
fn lj12_a_lookup_text_with_keys_is_clean() {
    for format in ["json", "json_number", "json_oid"] {
        let r = save_use(&lookup_text(&format!(r#""${{__keys:{format}}}""#)), SqlUse::Lookup);
        assert!(r.faults.is_empty(), "{format}: {:?}", r.faults);
    }
    let r = save_use(&find_text(r#""${__keys:json_number}""#), SqlUse::Lookup);
    assert!(r.faults.is_empty(), "{:?}", r.faults);
    // A lookup has the interval of the panel.
    let text = r#"{"collection":"hosts","aggregate":[{"$match":{"h":{"$in":"${__keys:json}"},"i":"$__interval_ms"}}]}"#;
    let r = save_use(text, SqlUse::Lookup);
    assert!(r.faults.is_empty(), "{:?}", r.faults);
}

#[test]
fn lj12_a_lookup_text_must_use_keys_in_a_whole_leaf() {
    for text in [
        r#"{"collection":"hosts","aggregate":[{"$limit":1}]}"#.to_owned(),
        // A string that holds the name as text does not count.
        r#"{"collection":"hosts","aggregate":[{"$match":{"a":"x $__keys"}}]}"#.to_owned(),
    ] {
        let r = save_use(&text, SqlUse::Lookup);
        let missing = (ErrorCode::BadFormat, 0, MISSING.to_owned());
        assert!(faults(&r).contains(&missing), "{text}: {:?}", r.faults);
    }
    let r = save_use(r#"{"collection":"hosts","aggregate":[{"$limit":1}]}"#, SqlUse::Lookup);
    assert_eq!(faults(&r), [(ErrorCode::BadFormat, 0, MISSING.to_owned())]);
    let item = r.faults[0].to_validation_error("/sections/0/panels/2/data/query/lookup/sql");
    assert_eq!(item.pointer, "/sections/0/panels/2/data/query/lookup/sql/0");
}

#[test]
fn lj12_a_lookup_text_refuses_a_wrong_use_of_keys() {
    for leaf in [
        r#""$__keys""#,
        r#""${__keys}""#,
        r#""${__keys:number}""#,
        r#""${__keys:csv}""#,
        r#""a${__keys:json}""#,
        r#""${__keys:json}a""#,
    ] {
        let r = save_use(&lookup_text(leaf), SqlUse::Lookup);
        assert!(r.faults.iter().any(|f| f.code == ErrorCode::BadFormat && f.message.contains("__keys")));
        assert!(r.faults.iter().all(|f| f.code == ErrorCode::BadFormat), "{leaf}: {:?}", r.faults);
    }
}

#[test]
fn lj12_keys_outside_a_lookup_are_not_permitted() {
    for usage in [SqlUse::Panel, SqlUse::Variable, SqlUse::Annotation, SqlUse::LookupQuery] {
        // The use is checked before the format, so a wrong format gives the same fault.
        for leaf in [r#""${__keys:json}""#, r#""$__keys""#, r#""${__keys:number}""#] {
            let r = save_use(&lookup_text(leaf), usage);
            let got = faults(&r);
            assert_eq!(got.len(), 1, "{usage:?} {leaf}: {got:?}");
            assert_eq!(got[0].0, ErrorCode::NotPermitted, "{usage:?} {leaf}");
            assert!(got[0].2.ends_with(OUTSIDE), "{usage:?} {leaf}: {}", got[0].2);
        }
    }
}

#[test]
fn lj12_a_query_that_has_a_lookup_reads_as_a_panel() {
    let text = r#"{"collection":"hosts","aggregate":[{"$match":{"i":"$__interval_ms","h":"${hosts:json}"}}]}"#;
    let a = save_use(text, SqlUse::LookupQuery);
    assert!(a.faults.is_empty(), "{:?}", a.faults);
    assert_eq!(a, save_use(text, SqlUse::Panel));
    // The contrast that proves the arms differ: a variable has no interval.
    assert_eq!(save_use(text, SqlUse::Variable).faults.len(), 1);
}

// ---- LJ12: the kafka source ----

fn kafka(text: &str, usage: SqlUse) -> hune_core::kafka::KafkaSaveResult {
    let (t, g) = (vec!["orders".to_owned()], vec!["billing".to_owned()]);
    kafka_save_checks(&[text], &KafkaContext { variables: &[], topics: &t, groups: Some(&g), usage })
}

#[test]
fn lj12_a_kafka_source_is_never_the_source_of_a_lookup() {
    let text = r#"{"messages":{"topic":"orders","from":"earliest","until":"end","limit":5,"value":"text"}}"#;
    for usage in [SqlUse::Panel, SqlUse::Variable, SqlUse::Annotation, SqlUse::LookupQuery] {
        let r = kafka(text, usage);
        assert!(r.faults.is_empty(), "{usage:?}: {:?}", r.faults);
    }
    let r = kafka(text, SqlUse::Lookup);
    assert_eq!(r.faults.len(), 1);
    assert_eq!(r.faults[0].code, ErrorCode::NotPermitted);
    assert_eq!(r.faults[0].line_index, 0);
    assert_eq!(r.faults[0].message, "A kafka source cannot be the source of a lookup.");
    // The refusal does not depend on the text.
    let r = kafka("{", SqlUse::Lookup);
    assert_eq!(r.faults.len(), 1);
    assert_eq!(r.faults[0].code, ErrorCode::NotPermitted);
}

#[test]
fn lj12_variables_do_not_change_the_lookup_checks() {
    // A variable name in a lookup text works as in a panel.
    let text = r#"{"collection":"hosts","aggregate":[{"$match":{"h":"${host}","k":{"$in":"${__keys:json}"}}}]}"#;
    let v: Vec<VariableDef> = defs();
    let r = save_with(text, &v, SqlUse::Lookup);
    assert!(r.faults.is_empty(), "{:?}", r.faults);
}

// ---- 7.98 items 4, 7, 8 and 9: at save (LJ12, and LJ15 for L6 and L7) and at run (LJ15) ----

const WHOLE_ONLY_LEAVES: [&str; 5] = [
    r#""x $__keys""#,
    r#""a${__keys:json}""#,
    r#""$__keys y""#,
    r#""${__keys:json}${__keys:json}""#,
    r#""${__keys:json}a""#,
];

#[test]
fn lj12_keys_in_any_string_leaf_outside_a_lookup_are_not_permitted() {
    for usage in [SqlUse::Panel, SqlUse::Variable, SqlUse::Annotation, SqlUse::LookupQuery] {
        for leaf in WHOLE_ONLY_LEAVES.iter().copied().chain([r#""${__keys:json}""#, r#""$__keys""#]) {
            let r = save_use(&lookup_text(leaf), usage);
            let got = faults(&r);
            assert_eq!(got.len(), 1, "{usage:?} {leaf}: {got:?}");
            assert_eq!(got[0].0, ErrorCode::NotPermitted, "{usage:?} {leaf}");
            assert!(got[0].2.ends_with(OUTSIDE), "{usage:?} {leaf}: {}", got[0].2);
        }
        // A key and a name place give L6, which is `not_permitted` too.
        for text in [
            r#"{"collection":"hosts","aggregate":[{"$match":{"${__keys:json}":1}}]}"#,
            r#"{"collection":"${__keys:json}","aggregate":[{"$limit":1}]}"#,
        ] {
            let r = save_use(text, usage);
            assert!(
                !r.faults.is_empty() && r.faults.iter().all(|f| f.code == ErrorCode::NotPermitted),
                "{usage:?} {text}"
            );
        }
    }
}

#[test]
fn lj15_keys_in_a_lookup_text_give_l7_for_a_longer_string_and_l6_for_a_key_or_a_name() {
    for leaf in WHOLE_ONLY_LEAVES {
        let r = save_use(&lookup_text(leaf), SqlUse::Lookup);
        assert!(r.faults.iter().all(|f| f.code == ErrorCode::BadFormat), "{leaf}: {:?}", r.faults);
        assert!(!r.faults.is_empty(), "{leaf}");
    }
    let in_key = r#"{"collection":"hosts","aggregate":[{"$match":{"${__keys:json}":1,"k":"${__keys:json}"}}]}"#;
    let r = save_use(in_key, SqlUse::Lookup);
    assert_eq!(faults(&r).iter().map(|f| f.0).collect::<Vec<_>>(), [ErrorCode::NotPermitted]);
    let in_name = r#"{"collection":"${__keys:json}","aggregate":[{"$match":{"k":"${__keys:json}"}}]}"#;
    let r = save_use(in_name, SqlUse::Lookup);
    assert_eq!(faults(&r).iter().map(|f| f.0).collect::<Vec<_>>(), [ErrorCode::NotPermitted]);
}

#[test]
fn lj15_the_expansion_of_a_lookup_text_needs_one_whole_leaf_of_keys() {
    for text in [
        r#"{"collection":"hosts","aggregate":[{"$limit":1}]}"#.to_owned(),
        r#"{"collection":"hosts","aggregate":[{"$match":{"a":"$__timeFrom"}}]}"#.to_owned(),
    ] {
        match run_keys(&text, Some(&["1"])) {
            Err(e @ MongoExpandError::Invalid(_)) => {
                assert_eq!(e.api_code(), "sql_invalid");
                assert_eq!(e.to_string(), MISSING, "{text}");
            }
            other => panic!("{text}: {other:?}"),
        }
    }
    // A text with no `$__keys` is valid for a request with no keys.
    assert!(run_keys(r#"{"collection":"hosts","aggregate":[{"$limit":1}]}"#, None).is_ok());
    // Every wrong place fails at run.
    for leaf in WHOLE_ONLY_LEAVES {
        assert_eq!(invalid_kind(keys_in(leaf, &["1"])), InvalidKind::Placeholder, "{leaf}");
        assert_eq!(invalid_kind(run_keys(&find_text(leaf), None).map(|q| in_of(&q))), InvalidKind::Macro, "{leaf}");
    }
}

#[test]
fn lj15_keys_are_valid_as_the_operand_of_in_in_an_expression() {
    // 7.92: the usual place is the operand of `$in` in a filter (Q) or in an expression (E).
    let text =
        r#"{"collection":"hosts","aggregate":[{"$match":{"$expr":{"$in":["$user_id","${__keys:json_number}"]}}}]}"#;
    let r = save_use(text, SqlUse::Lookup);
    assert!(r.faults.is_empty(), "{:?}", r.faults);
    let q = run_keys(text, Some(&["1", "2"])).unwrap();
    let QueryBody::Aggregate(stages) = &q.body else { panic!() };
    let expr = stages[0].get("$match").unwrap().get("$expr").unwrap().get("$in").unwrap();
    let MongoValue::Array(items) = expr else { panic!("{expr:?}") };
    assert_eq!(items[1], MongoValue::Array(vec![MongoValue::Int32(1), MongoValue::Int32(2)]));
}
