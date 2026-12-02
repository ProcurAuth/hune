// SPDX-License-Identifier: MIT OR Apache-2.0
//! Golden vectors of the kind `kafka` (16.9c, KF01 without a broker): `tests/golden/kafka/queries.json`
//! and `tests/golden/kafka/expansion.json`.
//!
//! The query file holds one accepted text and one refused text for each row of 7.40 to 7.45, each item
//! KQ1 to KQ8 of 7.47 and each limit of 7.39. The test runs each text through the checks at save and
//! through the run, and it requires that both agree. An accepted text gives the compact text T1. A refused
//! text gives the code of 4.37, the item and the JSON pointer inside the query text.
//!
//! The expansion file holds each macro, each format and the injection vectors of 7.46. The expected text
//! is the compact text of the expanded query T1. A case that the file gives as an error names the API code,
//! and the variable and the reason when the code is `variable_value_refused`.

mod kafka_common;

use hune_core::kafka::grammar::{Check, Phase, check_top};
use hune_core::kafka::json::{JsonErrorKind, parse_text};
use hune_core::kafka::{KafkaExpandError, KafkaExpandRequest, prepare};
use hune_core::mongo::{DefNames, ResolvedNames};
use hune_core::sql::{
    RequestValues, SqlUse, TextValueType, ValuesError, VariableDef, check_time_range, resolve_values,
};
use kafka_common::{FROM_MS, TO_MS, defs, groups, save_with, topics};
use serde_json::Value;

const QUERIES: &str = include_str!("../../../tests/golden/kafka/queries.json");
const EXPANSION: &str = include_str!("../../../tests/golden/kafka/expansion.json");

fn text_lines(case: &Value) -> Vec<String> {
    case["lines"].as_array().unwrap().iter().map(|l| l.as_str().unwrap().to_owned()).collect()
}

#[test]
fn golden_query_vectors() {
    let doc: Value = serde_json::from_str(QUERIES).unwrap();
    let variables = defs();
    let (topics, groups) = (topics(), groups());
    let (mut total, mut accepted, mut refused) = (0, 0, 0);
    let mut items = std::collections::BTreeSet::new();
    for case in doc["cases"].as_array().unwrap() {
        total += 1;
        let id = case["id"].as_str().unwrap();
        let lines = text_lines(case);
        let joined = lines.join("\n");
        let saved = save_with(&joined, &variables, Some(&groups));
        // A list variable has a value at run time: the expansion refuses a list with no format.
        let mut request = RequestValues::new();
        request.insert("hosts", false, &["a", "b"]);
        let values = resolve_values(&variables, &request).unwrap();
        let range = check_time_range(FROM_MS, TO_MS).unwrap();
        let run =
            prepare(&lines, &KafkaExpandRequest { values: &values, range, topics: &topics, groups: Some(&groups) });
        match case["expect"].as_str().unwrap() {
            "accepted" => {
                accepted += 1;
                assert!(saved.faults.is_empty(), "{id}: refused at save: {:?}", saved.faults);
                match run {
                    Ok(plan) => assert_eq!(plan.t1_json, case["t1"].as_str().unwrap(), "{id}"),
                    Err(e) => panic!("{id}: refused at run: {e}"),
                }
            }
            "refused" => {
                refused += 1;
                let code = case["code"].as_str().unwrap();
                let item = case["item"].as_str().unwrap();
                items.insert(item.to_owned());
                let pointer = case.get("pointer").and_then(Value::as_str);
                let contains = case.get("contains").and_then(Value::as_str);
                assert!(
                    saved.faults.iter().any(|f| f.code.as_str() == code),
                    "{id}: expected {code} at save, got {:?}",
                    saved.faults
                );
                // The item and the pointer come from the grammar, which the save and the run share.
                match parse_text(&joined) {
                    Err(e) => {
                        assert_eq!(item, "KQ1", "{id}");
                        let want = match e.kind {
                            JsonErrorKind::BadFormat => "bad_format",
                            JsonErrorKind::TooDeep => "too_deep",
                            JsonErrorKind::TooLarge => "too_large",
                        };
                        assert_eq!(want, code, "{id}: {e}");
                        if let Some(c) = contains {
                            assert!(e.message.contains(c), "{id}: {e}");
                        }
                    }
                    Ok(parsed) => {
                        let names = DefNames(&variables);
                        let check = Check {
                            phase: Phase::Stored,
                            vars: &names,
                            topics: &topics,
                            groups: Some(&groups),
                            usage: SqlUse::Panel,
                        };
                        let faults = check_top(&parsed.value, &check).report.faults;
                        let hit = faults.iter().find(|f| {
                            f.item.as_str() == item
                                && f.code.as_str() == code
                                && pointer.is_none_or(|p| f.pointer() == p)
                                && contains.is_none_or(|c| f.message.contains(c))
                        });
                        assert!(hit.is_some(), "{id}: expected {item} {code} {pointer:?}, got {faults:?}");
                        if let Some(p) = pointer.filter(|p| !p.is_empty()) {
                            assert!(
                                saved.faults.iter().any(|f| f.message.starts_with(&format!("{p}: "))),
                                "{id}: the save has no fault at {p}: {:?}",
                                saved.faults
                            );
                        }
                    }
                }
                match run {
                    Err(KafkaExpandError::Invalid(i)) => {
                        if let Some(p) = pointer {
                            assert_eq!(i.pointer, p, "{id}: {i}");
                        }
                        if let Some(c) = contains {
                            assert!(i.message.contains(c), "{id}: {i}");
                        }
                        let in_expansion = case["tags"].as_array().unwrap().iter().any(|t| t == "run-expansion");
                        assert_eq!(i.line.is_some() && i.column.is_some(), !in_expansion, "{id}: position");
                    }
                    other => panic!("{id}: expected sql_invalid at run, got {other:?}"),
                }
            }
            other => panic!("{id}: expect {other}"),
        }
    }
    eprintln!("golden queries: {total} cases, {accepted} accepted, {refused} refused");
    for i in ["KQ1", "KQ2", "KQ3", "KQ4", "KQ5", "KQ6", "KQ7", "KQ8"] {
        assert!(items.contains(i), "no case of {i}");
    }
    assert!(total >= 400, "{total}");
}

fn def(v: &Value) -> VariableDef {
    let name = v["name"].as_str().unwrap();
    let all_value = v.get("all_value").and_then(Value::as_str);
    let flag = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
    match v["kind"].as_str().unwrap() {
        "query" => VariableDef::query(name, flag("multi"), flag("include_all"), all_value),
        "custom" => {
            let options: Vec<&str> = v["options"].as_array().unwrap().iter().map(|o| o.as_str().unwrap()).collect();
            VariableDef::custom(name, &options, flag("multi"), flag("include_all"), all_value)
        }
        "text" => {
            let t = if v["value_type"] == "number" { TextValueType::Number } else { TextValueType::Text };
            VariableDef::text(name, t)
        }
        other => panic!("kind {other}"),
    }
}

/// Runs a case of the expansion file. It gives the compact text of T1, or the error.
fn run_expansion(shared: &Value, case: &Value) -> Result<String, (String, String, String)> {
    // The file has one set of variables for all cases. A case can have a set of its own.
    let variables = case.get("variables").unwrap_or(shared);
    let defs: Vec<VariableDef> = variables.as_array().unwrap().iter().map(def).collect();
    let request = RequestValues::from_json(&case["values"]).expect("values");
    let lines = text_lines(case);
    let get = |k: &str, d: i64| case.get(k).and_then(Value::as_i64).unwrap_or(d);
    let range = check_time_range(get("from_ms", FROM_MS), get("to_ms", TO_MS)).unwrap();
    let values = match resolve_values(&defs, &request) {
        Ok(v) => v,
        Err(ValuesError::Refused(r)) => return Err(("variable_value_refused".into(), r.variable, r.reason)),
        Err(ValuesError::BadRequest(m)) => return Err(("bad_request".into(), m, String::new())),
    };
    let (topics, groups) = (topics(), groups());
    match prepare(&lines, &KafkaExpandRequest { values: &values, range, topics: &topics, groups: Some(&groups) }) {
        Ok(p) => Ok(p.t1_json),
        Err(e) => {
            let (variable, reason) = match &e {
                KafkaExpandError::ValueRefused(r) => (r.variable.clone(), r.reason.clone()),
                KafkaExpandError::MissingVariable(n) => (n.clone(), String::new()),
                KafkaExpandError::Invalid(i) => (i.pointer.clone(), i.message.clone()),
            };
            Err((e.api_code().to_owned(), variable, reason))
        }
    }
}

#[test]
fn golden_expansion_vectors() {
    let doc: Value = serde_json::from_str(EXPANSION).unwrap();
    let mut total = 0;
    let mut tags = std::collections::BTreeSet::new();
    for case in doc["cases"].as_array().unwrap() {
        total += 1;
        let id = case["id"].as_str().unwrap();
        for t in case["tags"].as_array().unwrap() {
            tags.insert(t.as_str().unwrap().to_owned());
        }
        let got = run_expansion(&doc["variables"], case);
        match (case.get("expected"), case.get("error")) {
            (Some(want), None) => match got {
                Ok(text) => assert_eq!(text, want.as_str().unwrap(), "{id}"),
                Err(e) => panic!("{id}: error {e:?}"),
            },
            (None, Some(err)) => {
                let code = err["code"].as_str().unwrap();
                match got {
                    Ok(text) => panic!("{id}: expected {code}, got {text}"),
                    Err((c, variable, reason)) => {
                        assert_eq!(c, code, "{id}: {variable} {reason}");
                        let name_key = if code == "sql_invalid" { "pointer" } else { "variable" };
                        if let Some(v) = err.get(name_key).and_then(Value::as_str) {
                            assert_eq!(variable, v, "{id}");
                        }
                        if let Some(r) = err.get("reason").and_then(Value::as_str) {
                            assert_eq!(reason, r, "{id}");
                        }
                    }
                }
            }
            _ => panic!("{id}: a case has one of expected and error"),
        }
    }
    for m in ["$__from", "$__to"] {
        assert!(tags.contains(&format!("macro:{m}")), "{m}");
    }
    for f in ["text", "number", "bool", "json", "json_number"] {
        assert!(tags.contains(&format!("whole:{f}")), "{f}");
    }
    for f in [
        "raw",
        "csv",
        "json",
        "pipe",
        "regex",
        "glob",
        "lucene",
        "percentencode",
        "queryparam",
        "distributed",
        "doublequote",
        "html",
        "text",
    ] {
        assert!(tags.contains(&format!("embedded:{f}")), "{f}");
    }
    eprintln!("golden expansion: {total} cases");
    assert!(total >= 80, "{total}");
}

#[test]
fn the_names_of_the_request_values_are_the_variables_of_the_document() {
    // A request value for a name that is not a variable of the document is a bad request, as for the other kinds.
    let values = resolve_values(&defs(), &RequestValues::new()).unwrap();
    let names = ResolvedNames(&values);
    use hune_core::mongo::VariableNames;
    assert_eq!(names.lookup("host"), Some(false));
    assert_eq!(names.lookup("nobody"), None);
}
