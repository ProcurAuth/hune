// SPDX-License-Identifier: MIT OR Apache-2.0
//! The findings of the security reviews of the lookup join (4.25b, 7.90 to 7.99), in `hune-core`.
//!
//! Each test starts with the id of 16.3 that it extends. The tests build frames with `FrameBuilder`, as
//! `lookup_join.rs` does. A PostgreSQL frame keeps the type name of PostgreSQL in `type_text`.

use hune_core::frame::{Frame, FrameBuilder, FrameStats, FrameValue};
use hune_core::lookup::{LookupFault, LookupSpec, Part, Reason, extract_keys, join};
use serde_json::{Value, json};

/// A ClickHouse frame: `columns` are (name, type text), `rows` are JSON arrays.
fn frame(columns: &[(&str, &str)], rows: &[Value]) -> Frame {
    let mut b = FrameBuilder::new(
        columns.iter().map(|c| c.0.to_owned()).collect(),
        columns.iter().map(|c| c.1.to_owned()).collect(),
    )
    .expect("header");
    for row in rows {
        b.push_row(&row.to_string()).unwrap_or_else(|e| panic!("row {row}: {e}"));
    }
    b.finish("q".into(), FrameStats::default())
}

fn fields(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| (*s).to_owned()).collect()
}

fn spec(fields: &[String]) -> LookupSpec<'_> {
    LookupSpec { key: "user_id", match_field: "user_id", fields, sparse_b: false }
}

fn invalid(part: Part, reason: Reason, row: Option<u64>) -> LookupFault {
    LookupFault::Invalid { part, reason, row }
}

/// The text of each cell of a column.
fn cells(f: &Frame, column: &str) -> Vec<Value> {
    let c = f.columns.iter().find(|c| c.name == column).unwrap_or_else(|| panic!("column {column}"));
    c.values()
        .map(|v| match v {
            FrameValue::Null => Value::Null,
            FrameValue::Bool(b) => json!(b),
            FrameValue::Number(t) | FrameValue::Text(t) => json!(t),
        })
        .collect()
}

// ---- R5: a key of a 32-bit float column -------------------------------------------------------------------------

// LJ04 (7.94): above 2^24, the shortest text of a Float32 is not its value. `123456790.0` prints as the text of
// `123456792` too, so the key would join the row of another user. Each cell of a Float32, BFloat16 or float4 column is
// a bad key, with the row of the cell; a null cell of such a column stays "not a key".
#[test]
fn lj04_a_key_of_a_32_bit_float_column_is_a_bad_key() {
    let f = fields(&["email"]);
    for ty in ["Float32", "Nullable(Float32)", "LowCardinality(Nullable(Float32))", "BFloat16"] {
        let a = frame(&[("user_id", ty), ("n", "UInt32")], &[json!([123456790.0, 1])]);
        assert_eq!(extract_keys(&a, &spec(&f), 100), Err(invalid(Part::Query, Reason::BadKey, Some(1))), "{ty}");
    }
    // A null cell comes first: its row stays, and the next cell gives the fault with its row.
    let a = frame(&[("user_id", "Nullable(Float32)")], &[json!([null]), json!([123.0])]);
    assert_eq!(extract_keys(&a, &spec(&f), 100), Err(invalid(Part::Query, Reason::BadKey, Some(2))));
    // Only null cells: no key, and no fault.
    let a = frame(&[("user_id", "Nullable(Float32)")], &[json!([null])]);
    assert!(extract_keys(&a, &spec(&f), 100).expect("no key").is_empty());
    // A PostgreSQL `float4` column, with the type name of PostgreSQL.
    let mut a = frame(&[("user_id", "Float64")], &[json!([123456790.0])]);
    a.columns[0].type_text = "float4".to_owned();
    assert_eq!(extract_keys(&a, &spec(&f), 100), Err(invalid(Part::Query, Reason::BadKey, Some(1))));
    // A 64-bit float keeps the rule of the value: `123.0` gives `123`, and it joins the UInt64 key `123`.
    let b = frame(&[("user_id", "UInt64"), ("email", "String")], &[json!(["123", "low@example.test"])]);
    for ty in ["Float64", "Nullable(Float64)"] {
        let a = frame(&[("user_id", ty)], &[json!([123.0])]);
        let keys = extract_keys(&a, &spec(&f), 100).expect("keys");
        assert_eq!(keys.texts(), ["123"], "{ty}");
        let out = join(a, &keys, &b, &spec(&f), u64::MAX).expect("join");
        assert_eq!(cells(&out, "email"), [json!("low@example.test")], "{ty}");
    }
    // The names `float8` (PostgreSQL) and `double` keep the rule too.
    for name in ["float8", "double"] {
        let mut a = frame(&[("user_id", "Float64")], &[json!([123.0])]);
        a.columns[0].type_text = name.to_owned();
        assert_eq!(extract_keys(&a, &spec(&f), 100).expect("keys").texts(), ["123"], "{name}");
    }
}

// LJ07 (7.94): the same rule on the match column of B.
#[test]
fn lj07_a_match_value_of_a_32_bit_float_column_is_a_bad_key() {
    let f = fields(&["email"]);
    let a = frame(&[("user_id", "UInt64")], &[json!(["123456792"])]);
    for ty in ["Float32", "Nullable(Float32)", "BFloat16"] {
        let b = frame(&[("user_id", ty), ("email", "String")], &[json!([123456790.0, "third@example.test"])]);
        let keys = extract_keys(&a, &spec(&f), 100).expect("keys");
        assert_eq!(
            join(a.clone(), &keys, &b, &spec(&f), u64::MAX),
            Err(invalid(Part::Lookup, Reason::BadKey, Some(1))),
            "{ty}"
        );
    }
    let mut b = frame(&[("user_id", "Float64"), ("email", "String")], &[json!([123456792.0, "x@example.test"])]);
    b.columns[0].type_text = "float4".to_owned();
    let keys = extract_keys(&a, &spec(&f), 100).expect("keys");
    assert_eq!(join(a, &keys, &b, &spec(&f), u64::MAX), Err(invalid(Part::Lookup, Reason::BadKey, Some(1))));
}
