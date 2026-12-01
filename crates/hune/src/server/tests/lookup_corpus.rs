// SPDX-License-Identifier: MIT OR Apache-2.0
//! LJ21: the corpus test of the sources (7.99, guard 3 of D168).
//!
//! The test walks the JSON of each valid fixture of `tests/fixtures/dashboards/` with no typed model. It collects the
//! `source` of each object that has a member `sql`, at any depth, and the `source` of each `adhoc` variable. The set
//! MUST equal the list of the pre-pass and the list of `gate::document_sources`. Thus a source that a later member
//! nests in a new place fails this test until the pre-pass and `Document::sql_texts()` read it.

use crate::server::handlers::gate::document_sources;
use crate::server::handlers::prepass::declared_sources;
use serde_json::Value;
use std::collections::BTreeSet;

/// Collects the sources of `value`: each object with a member `sql` gives its `source`, and each object with the kind
/// `adhoc` gives its `source`. The walk knows no schema.
fn walk(value: &Value, out: &mut BTreeSet<String>, counts: &mut Counts) {
    match value {
        Value::Object(map) => {
            let source = map.get("source").and_then(Value::as_str);
            if let Some(source) = source
                && (map.contains_key("sql") || map.get("kind").and_then(Value::as_str) == Some("adhoc"))
            {
                out.insert(source.to_owned());
            }
            // A query with a lookup: an item of `extra_queries` has a `ref`, and a hidden query has `hide`.
            if map.get("lookup").is_some_and(|l| l.get("sql").is_some()) {
                counts.lookups += 1;
                counts.in_extra_query += usize::from(map.contains_key("ref"));
                counts.in_hidden_query += usize::from(map.get("hide") == Some(&Value::Bool(true)));
            }
            for v in map.values() {
                walk(v, out, counts);
            }
        }
        Value::Array(items) => {
            for v in items {
                walk(v, out, counts);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

#[derive(Default)]
struct Counts {
    lookups: usize,
    in_extra_query: usize,
    in_hidden_query: usize,
}

#[test]
fn lj21_the_sources_of_a_schema_free_walk_equal_the_pre_pass_and_document_sources() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/dashboards");
    let mut valid = 0;
    let mut counts = Counts::default();
    let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries.into_iter().filter(|p| p.is_file()) {
        let bytes = std::fs::read(&path).unwrap();
        let Ok(doc) = hune_core::document::validate(&bytes, None) else { continue };
        valid += 1;
        let json: Value = serde_json::from_slice(&bytes).unwrap();
        let mut walked = BTreeSet::new();
        walk(&json, &mut walked, &mut counts);
        let name = path.display().to_string();
        let typed: BTreeSet<String> = document_sources(doc.document()).into_iter().collect();
        assert_eq!(walked, typed, "{name}: the walk and gate::document_sources");
        // Each id declared: the pre-pass gives the same set.
        let all: Vec<&str> = walked.iter().map(String::as_str).collect();
        let pre: BTreeSet<String> =
            declared_sources(&bytes, &all).expect("the pre-pass reads it").into_iter().collect();
        assert_eq!(walked, pre, "{name}: the walk and the pre-pass");
    }
    assert!(valid >= 15, "the corpus has {valid} valid documents");
    // The corpus holds a lookup in `data.query`, in an item of `extra_queries` and in a hidden query.
    assert!(counts.lookups >= 3, "{} lookups", counts.lookups);
    assert!(counts.in_extra_query >= 1 && counts.in_hidden_query >= 1);
}
