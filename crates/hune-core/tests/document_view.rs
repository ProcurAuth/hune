// SPDX-License-Identifier: MIT OR Apache-2.0
//! The view of a document (6.14): the same document with no SQL text, for a subject that has no `dashboard.write`.

use hune_core::document::validate;
use hune_core::etag::Etag;
use hune_core::ids::Uid;
use serde_json::Value;

const NODES: &[u8] = include_bytes!("../../../tests/fixtures/dashboards/nodes.json");
const ALL_TYPES: &[u8] = include_bytes!("../../../tests/fixtures/dashboards/all_types.json");

/// The number of members named `sql` at any depth.
fn count_sql(v: &Value) -> usize {
    match v {
        Value::Object(m) => m.iter().map(|(k, x)| usize::from(k == "sql") + count_sql(x)).sum(),
        Value::Array(a) => a.iter().map(count_sql).sum(),
        _ => 0,
    }
}

/// The value with no member `sql`.
fn strip(v: &Value) -> Value {
    match v {
        Value::Object(m) => {
            Value::Object(m.iter().filter(|(k, _)| *k != "sql").map(|(k, x)| (k.clone(), strip(x))).collect())
        }
        Value::Array(a) => Value::Array(a.iter().map(strip).collect()),
        other => other.clone(),
    }
}

fn check(bytes: &[u8], uid: &str, expect_sql_at_least: usize) {
    let doc = validate(bytes, Some(&Uid::parse(uid).unwrap())).unwrap_or_else(|e| panic!("{e:#?}"));
    let full: Value = serde_json::from_slice(doc.bytes()).unwrap();
    let view: Value = serde_json::from_slice(doc.view_bytes()).unwrap();
    assert!(count_sql(&full) >= expect_sql_at_least, "the fixture holds {} sql members", count_sql(&full));
    assert_eq!(count_sql(&view), 0, "the view holds no sql member");
    assert!(!String::from_utf8_lossy(doc.view_bytes()).contains("\"sql\""), "the bytes hold no sql key");
    assert_eq!(view, strip(&full), "the view is the document minus the sql members, with the same other members");
    assert_ne!(Etag::of(doc.view_bytes()), *doc.etag(), "the view bytes are not the stored bytes");
    assert_eq!(doc.view_bytes().last(), Some(&b'\n'), "canonical layout: one line end at the end");
    assert_eq!(doc.view_bytes(), doc.view_bytes(), "the next call gives the same bytes");
}

#[test]
fn the_view_of_the_worked_example_has_no_sql() {
    check(NODES, "nodes", 3);
}

#[test]
fn the_view_of_all_types_has_no_sql() {
    check(ALL_TYPES, "all-types", 5);
}
