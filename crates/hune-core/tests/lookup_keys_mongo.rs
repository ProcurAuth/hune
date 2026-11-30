// SPDX-License-Identifier: MIT OR Apache-2.0
//! The placeholder `$__keys` of a lookup query for MongoDB (4.25b, 7.92, 7.98): the expansion (LJ14), the checks at
//! save (LJ16), and the use of a kafka source (LJ16). The seeded test of hostile keys (LJ15) is in `mongo_random.rs`.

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

fn refused(r: Result<MongoValue, MongoExpandError>) -> (String, String) {
    match r {
        Err(MongoExpandError::ValueRefused(v)) => (v.variable, v.reason),
        other => panic!("{other:?}"),
    }
}

fn invalid_kind(r: Result<MongoValue, MongoExpandError>) -> InvalidKind {
    match r {
        Err(MongoExpandError::Invalid(i)) => i.kind,
        other => panic!("{other:?}"),
    }
}

// ---- LJ14: the expansion ----

#[test]
fn lj14_json_number_gives_int32_and_int64_never_a_double() {
    let leaf = r#""${__keys:json_number}""#;
    assert_eq!(
        keys_in(leaf, &["1", "9223372036854775807"]).unwrap(),
        MongoValue::Array(vec![MongoValue::Int32(1), MongoValue::Int64(i64::MAX)])
    );
    assert_eq!(
        keys_in(leaf, &["-9223372036854775808", "-2147483648", "2147483648"]).unwrap(),
        MongoValue::Array(vec![
            MongoValue::Int64(i64::MIN),
            MongoValue::Int32(i32::MIN),
            MongoValue::Int64(2_147_483_648)
        ])
    );
    // Out of the range of Int64, a fraction, an exponent, a sign, a space or another base: the value is refused.
    for bad in ["9223372036854775808", "-9223372036854775809", "1.5", "1.0", "1e3", "+1", " 1", "0x10", "", "-", "a"] {
        let (variable, reason) = refused(keys_in(leaf, &["1", bad]));
        assert_eq!(variable, "__keys", "{bad:?}");
        assert!(reason.contains("integer"), "{bad:?}: {reason}");
    }
}

#[test]
fn lj14_json_gives_strings_and_refuses_a_key_that_starts_with_a_dollar() {
    let leaf = r#""${__keys:json}""#;
    assert_eq!(
        keys_in(leaf, &["a", "b$c", "{\"$out\":1}"]).unwrap(),
        MongoValue::Array(vec![
            MongoValue::String("a".into()),
            MongoValue::String("b$c".into()),
            MongoValue::String("{\"$out\":1}".into())
        ])
    );
    for hostile in ["$secret", "$", "$$ROOT", "$__timeFrom"] {
        let (variable, reason) = refused(keys_in(leaf, &["ok", hostile]));
        assert_eq!(variable, "__keys", "{hostile}");
        assert_eq!(reason, "The value changes the structure of the query.", "{hostile}");
    }
}

#[test]
fn lj14_json_oid_gives_object_ids() {
    let leaf = r#""${__keys:json_oid}""#;
    let hex = "507f1f77bcf86cd799439011";
    let v = keys_in(leaf, &[hex, "0123456789abcdef01234567"]).unwrap();
    let MongoValue::Array(items) = &v else { panic!("{v:?}") };
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].object_id_hex().as_deref(), Some(hex));
    assert_eq!(items[1].object_id_hex().as_deref(), Some("0123456789abcdef01234567"));
    // An upper-case key is refused (7.92): the frame of B gives the ObjectId in lower case.
    for bad in [
        "507f1f77bcf86cd79943901",
        "507f1f77bcf86cd7994390111",
        "zzzf1f77bcf86cd799439011",
        "",
        "0123456789ABCDEF01234567",
    ] {
        assert_eq!(refused(keys_in(leaf, &[hex, bad])).0, "__keys", "{bad:?}");
    }
}

#[test]
fn lj14_only_a_whole_leaf_with_a_format_of_a_list_is_valid() {
    // A longer string, also one that starts with `$__keys`, is an error of the grammar (L7).
    for leaf in [r#""a${__keys:json}""#, r#""${__keys:json}a""#, r#""${__keys:json}${__keys:json}""#] {
        assert_eq!(invalid_kind(keys_in(leaf, &["1"])), InvalidKind::Placeholder, "{leaf}");
    }
    // No format, or another format.
    for leaf in [
        r#""$__keys""#,
        r#""${__keys}""#,
        r#""${__keys:number}""#,
        r#""${__keys:text}""#,
        r#""${__keys:csv}""#,
        r#""${__keys:oid}""#,
        r#""${__keys:nothing}""#,
    ] {
        assert_eq!(invalid_kind(keys_in(leaf, &["1"])), InvalidKind::Placeholder, "{leaf}");
    }
    // A key of an object, and a name place, cannot hold the placeholder.
    let in_key = r#"{"collection":"hosts","aggregate":[{"$match":{"${__keys:json}":1}}]}"#;
    assert!(run_keys(in_key, Some(&["1"])).is_err());
    let in_name = r#"{"collection":"${__keys:json}","aggregate":[{"$limit":1}]}"#;
    assert!(run_keys(in_name, Some(&["1"])).is_err());
}

#[test]
fn lj14_without_keys_the_name_is_not_a_macro() {
    for leaf in [r#""${__keys:json}""#, r#""$__keys""#, r#""${__keys:json_number}""#] {
        assert_eq!(invalid_kind(run_keys(&find_text(leaf), None).map(|q| in_of(&q))), InvalidKind::Macro, "{leaf}");
    }
    // Another macro is still a macro.
    let other = r#"{"collection":"hosts","aggregate":[{"$match":{"ts":"$__timeFrom"}}]}"#;
    assert!(run_keys(other, None).is_ok());
}

#[test]
fn lj14_the_array_replaces_one_leaf_and_the_rest_of_the_query_stays() {
    let text = r#"{"collection":"events","aggregate":[{"$match":{"ts":{"$gte":"$__timeFrom"},"k":{"$in":"${__keys:json}"}}},{"$limit":5}]}"#;
    let q = run_keys(text, Some(&["a", "b"])).unwrap();
    let QueryBody::Aggregate(stages) = &q.body else { panic!() };
    assert_eq!(stages.len(), 2);
    let m = stages[0].get("$match").unwrap();
    assert_eq!(m.get("ts").unwrap().get("$gte"), Some(&MongoValue::DateMs(FROM_MS)));
    assert_eq!(
        m.get("k").unwrap().get("$in"),
        Some(&MongoValue::Array(vec![MongoValue::String("a".into()), MongoValue::String("b".into())]))
    );
}

#[test]
fn lj14_the_list_of_keys_has_the_cap_of_an_array() {
    let many: Vec<String> = (0..10_000).map(|i| i.to_string()).collect();
    let refs: Vec<&str> = many.iter().map(String::as_str).collect();
    let v = keys_in(r#""${__keys:json_number}""#, &refs).unwrap();
    let MongoValue::Array(items) = v else { panic!() };
    assert_eq!(items.len(), 10_000);
    let more: Vec<String> = (0..10_001).map(|i| i.to_string()).collect();
    let refs: Vec<&str> = more.iter().map(String::as_str).collect();
    assert_eq!(refused(keys_in(r#""${__keys:json_number}""#, &refs)).0, "__keys");
}

// ---- LJ16: the checks at save ----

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
fn lj16_a_lookup_text_with_keys_is_clean() {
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
fn lj16_a_lookup_text_must_use_keys_in_a_whole_leaf() {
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
fn lj16_a_lookup_text_refuses_a_wrong_use_of_keys() {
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
fn lj16_keys_outside_a_lookup_are_not_permitted() {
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
fn lj16_a_query_that_has_a_lookup_reads_as_a_panel() {
    let text = r#"{"collection":"hosts","aggregate":[{"$match":{"i":"$__interval_ms","h":"${hosts:json}"}}]}"#;
    let a = save_use(text, SqlUse::LookupQuery);
    assert!(a.faults.is_empty(), "{:?}", a.faults);
    assert_eq!(a, save_use(text, SqlUse::Panel));
    // The contrast that proves the arms differ: a variable has no interval.
    assert_eq!(save_use(text, SqlUse::Variable).faults.len(), 1);
}

// ---- LJ16: the kafka source ----

fn kafka(text: &str, usage: SqlUse) -> hune_core::kafka::KafkaSaveResult {
    let (t, g) = (vec!["orders".to_owned()], vec!["billing".to_owned()]);
    kafka_save_checks(&[text], &KafkaContext { variables: &[], topics: &t, groups: Some(&g), usage })
}

#[test]
fn lj16_a_kafka_source_is_never_the_source_of_a_lookup() {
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
fn lj16_variables_do_not_change_the_lookup_checks() {
    // A variable name in a lookup text works as in a panel.
    let text = r#"{"collection":"hosts","aggregate":[{"$match":{"h":"${host}","k":{"$in":"${__keys:json}"}}}]}"#;
    let v: Vec<VariableDef> = defs();
    let r = save_with(text, &v, SqlUse::Lookup);
    assert!(r.faults.is_empty(), "{:?}", r.faults);
}

// ---- 7.98 items 4, 7, 8 and 9 ----

const WHOLE_ONLY_LEAVES: [&str; 5] = [
    r#""x $__keys""#,
    r#""a${__keys:json}""#,
    r#""$__keys y""#,
    r#""${__keys:json}${__keys:json}""#,
    r#""${__keys:json}a""#,
];

#[test]
fn lj16_keys_in_any_string_leaf_outside_a_lookup_are_not_permitted() {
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
fn lj16_keys_in_a_lookup_text_give_l7_for_a_longer_string_and_l6_for_a_key_or_a_name() {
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
fn lj16_the_expansion_of_a_lookup_text_needs_one_whole_leaf_of_keys() {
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
fn lj14_json_number_follows_the_grammar_of_an_integer() {
    let leaf = r#""${__keys:json_number}""#;
    assert_eq!(
        keys_in(leaf, &["0", "-0", "-7"]).unwrap(),
        MongoValue::Array(vec![MongoValue::Int32(0), MongoValue::Int32(0), MongoValue::Int32(-7)])
    );
    for bad in ["007", "-007", "00", "01"] {
        assert_eq!(refused(keys_in(leaf, &["1", bad])).0, "__keys", "{bad}");
    }
}

#[test]
fn lj14_keys_are_valid_as_the_operand_of_in_in_an_expression() {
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
