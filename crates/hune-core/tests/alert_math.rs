// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Math parser of 23.16: the vectors AL-Q of 23.29 in their file of 32.3.

use hune_core::alert::math::parse;
use serde_json::Value;

const VECTORS: &str = include_str!("../../../tests/golden/alert/AL-Q-math.json");
const SPEC: &str = include_str!("../../../docs/09-alerting.md");

/// Reads an object of the vector file and fails on a member that the test does not know (32.3, item 4).
fn members<'a>(v: &'a Value, known: &[&str], what: &str) -> &'a serde_json::Map<String, Value> {
    let m = v.as_object().unwrap_or_else(|| panic!("{what} is not an object"));
    for k in m.keys() {
        assert!(known.contains(&k.as_str()), "{what}: unknown member {k}");
    }
    m
}

/// Gives the result of a text in the form of `expect`: the tree, or the code and the column of the first fault. A
/// `$REF` that is not in `refs` gives `bad_reference` at its column (23.16, rule 4).
fn result(text: &str, refs: &[&str]) -> Value {
    match parse(text) {
        Ok(tree) => match tree.refs.iter().find(|r| !refs.contains(&r.name.as_str())) {
            Some(r) => serde_json::json!({"code": "bad_reference", "column": r.column}),
            None => serde_json::json!({"tree": tree.root.to_string()}),
        },
        Err(fault) => serde_json::json!({"code": fault.code.as_str(), "column": fault.column}),
    }
}

fn cases() -> Vec<(String, String, Vec<String>, Value)> {
    let file: Value = serde_json::from_str(VECTORS).unwrap();
    let top = members(&file, &["cases"], "AL-Q-math.json");
    top["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let m = members(c, &["id", "text", "refs", "expect"], "a case");
            let id = m["id"].as_str().unwrap().to_owned();
            let refs = m["refs"].as_array().unwrap().iter().map(|r| r.as_str().unwrap().to_owned()).collect();
            let expect = m.get("expect").cloned().unwrap_or_else(|| panic!("{id}: no member expect"));
            match &expect {
                Value::Object(e) if e.len() == 1 && e.contains_key("tree") => {}
                Value::Object(e) if e.len() == 2 && e.contains_key("code") && e.contains_key("column") => {}
                other => panic!("{id}: expect {other}"),
            }
            (id, m["text"].as_str().unwrap().to_owned(), refs, expect)
        })
        .collect()
}

#[test]
fn the_vectors_al_q_of_23_29() {
    let all = cases();
    assert_eq!(all.len(), 36);
    let mut failures = Vec::new();
    for (id, text, refs, expect) in &all {
        let refs: Vec<&str> = refs.iter().map(String::as_str).collect();
        let got = result(text, &refs);
        if &got != expect {
            failures.push(format!("{id}: got {got}, want {expect}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn each_vector_of_the_specification_has_a_case() {
    let in_spec: Vec<String> = SPEC
        .lines()
        .filter_map(|l| l.strip_prefix("| AL-Q"))
        .filter(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
        .map(|rest| format!("AL-Q{}", rest.split(' ').next().unwrap()))
        .collect();
    let in_file: Vec<String> = cases().into_iter().map(|(id, ..)| id).collect();
    assert_eq!(in_spec, in_file);
}

#[test]
fn a_ref_outside_the_context_is_a_bad_reference_at_its_dollar() {
    assert_eq!(result("$A + $D", &["A", "B", "C"]), serde_json::json!({"code": "bad_reference", "column": 6}));
}
