// SPDX-License-Identifier: MIT OR Apache-2.0
//! The findings of the security reviews of the lookup join (4.25b, 7.90 to 7.99), in `hune-core`.
//!
//! Each test starts with the id of 16.3 that it extends. The tests build frames with `FrameBuilder`, as
//! `lookup_join.rs` does. A PostgreSQL frame keeps the type name of PostgreSQL in `type_text`.

mod mongo_common;

use hune_core::frame::{Frame, FrameBuilder, FrameStats, FrameValue, Kind};
use hune_core::lookup::{
    BadKey, LookupFault, LookupSpec, Part, Reason, canonical_key, extract_keys, join, output_size,
    output_size_without_b, without_b,
};
use hune_core::mongo::{MongoExpandError, MongoExpandRequest, MongoValue, QueryBody, prepare};
use hune_core::sql::{RequestValues, check_time_range, compute_interval, resolve_values};
use mongo_common::{FROM_MS, TO_MS, collections, databases, defs};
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

// ---- R6: an ObjectId key in upper case ---------------------------------------------------------------------------

/// Expands the lookup text of the owner's case on `hosts`, with `leaf` as the value of `$in` and with `keys`.
fn keys_in(leaf: &str, keys: &[&str]) -> Result<MongoValue, MongoExpandError> {
    let text = format!(
        r#"{{"collection":"hosts","find":{{"filter":{{"user_id":{{"$in":{leaf}}}}},"projection":{{"_id":0,"email":1}}}}}}"#
    );
    let keys: Vec<String> = keys.iter().map(|s| (*s).to_owned()).collect();
    let values = resolve_values(&defs(), &RequestValues::new()).expect("values");
    let range = check_time_range(FROM_MS, TO_MS).expect("range");
    let interval = Some(compute_interval(&range, 1200, 1).expect("interval"));
    let (c, d) = (collections(), databases());
    let request = MongoExpandRequest {
        keys: Some(&keys),
        values: &values,
        range,
        interval,
        max_query_size: 262_144,
        collections: &c,
        databases: &d,
    };
    let q = prepare(&[text.as_str()], &request)?;
    let QueryBody::Find(spec) = &q.body else { panic!("not a find") };
    let (_, user_id) = spec.filter.iter().find(|(k, _)| k == "user_id").expect("user_id");
    Ok(user_id.get("$in").expect("$in").clone())
}

// LJ15 (7.92, 7.94): the frame of B gives an ObjectId in lower case. An upper-case key would go to S(B) as the same
// ObjectId, and its match value would then not be a key of A. Thus `json_oid` takes only 24 lower-case hexadecimal
// digits. Another key gives `variable_value_refused` with `variable` = `__keys` and a fixed reason.
#[test]
fn lj15_json_oid_takes_only_lower_case_hexadecimal_digits() {
    let leaf = r#""${__keys:json_oid}""#;
    let low = "507f1f77bcf86cd799439011";
    let got = keys_in(leaf, &[low, "0123456789abcdef01234567"]).expect("lower case");
    let MongoValue::Array(items) = &got else { panic!("{got:?}") };
    assert_eq!(items[0].object_id_hex().as_deref(), Some(low));
    for bad in ["507F1F77BCF86CD799439011", "507f1f77bcf86cd79943901A", "0123456789ABCDEF01234567"] {
        match keys_in(leaf, &[low, bad]) {
            Err(MongoExpandError::ValueRefused(v)) => {
                assert_eq!(v.variable, "__keys", "{bad}");
                assert_eq!(v.reason, "A key is not an ObjectId of 24 lower-case hexadecimal digits.", "{bad}");
                assert!(!v.reason.contains(bad), "the reason holds no key");
            }
            other => panic!("{bad}: {other:?}"),
        }
    }
}

// ---- R3: the size of the answer of zero keys ---------------------------------------------------------------------

// LJ11 (7.95, 7.96): the answer of zero keys has the size rule of the join. Each cell of A and each null cell of the
// fields count the bytes of their JSON text plus 8, and the count builds no cell.
#[test]
fn lj11_the_size_of_the_answer_of_zero_keys_counts_the_null_fields() {
    let f = fields(&["e1", "e2", "e3"]);
    let a = frame(&[("user_id", "Nullable(UInt64)"), ("n", "String")], &[json!([null, "ab"]), json!([null, "c\"d"])]);
    // `user_id`: 2 × (4 + 8). `n`: 4 + 6 + 2 × 8. The fields: 3 × 2 × (4 + 8).
    assert_eq!(output_size_without_b(&a, &spec(&f)), 24 + 26 + 72);
    // The JSON text of the values of the answer is shorter than the size.
    let out = without_b(a.clone(), &spec(&f));
    let json = out.to_json();
    let values = &json[json.find("\"values\":").unwrap()..json.find(",\"rows\":").unwrap()];
    assert!(values.len() as u64 <= 24 + 26 + 72, "{values}");
    // The same count as `output_size` for a B with no row: each row of A gets null cells.
    let a = frame(&[("user_id", "UInt64"), ("n", "String")], &[json!(["1", "ab"]), json!(["2", "c\"d"])]);
    let b = frame(&[("user_id", "UInt64"), ("e1", "String"), ("e2", "UInt8"), ("e3", "String")], &[]);
    let keys = extract_keys(&a, &spec(&f), 100).expect("keys");
    let joined = output_size(&a, &keys, &b, &spec(&f)).expect("size");
    assert_eq!(output_size_without_b(&a, &spec(&f)), joined);
    // A frame of A with no column has no field and a size of 0.
    let empty = Frame {
        etag: None,
        delta: false,
        query_id: "q".into(),
        interval_ms: None,
        columns: vec![],
        rows: 0,
        stats: FrameStats::default(),
    };
    assert_eq!(output_size_without_b(&empty, &spec(&f)), 0);
}

// ---- V2: a fraction or an exponent of a type that is not a known 64-bit float ---------------------------------------

// LJ04 (7.94): a PostgreSQL domain over `real` keeps the name of the domain, with the kind `number` of `float4`. The f32
// `123456792` prints as `123456790.0`, the text of the int8 user `123456790`. The rule is closed: a `number` text with
// `.`, `e` or `E` is a key only in a column of `Float64`, `float8` or `double`. Each other type gives `bad_key`.
#[test]
fn lj04_a_fraction_key_needs_a_known_64_bit_float_type() {
    let f = fields(&["email"]);
    let printed = serde_json::to_string(&123_456_792f32).expect("f32");
    assert_eq!(printed, "123456790.0");
    let value: Value = printed.parse().expect("a number");
    for (name, text) in [("score", value.clone()), ("score", json!(1e3)), ("Nullable(score)", json!(123.0))] {
        let mut a = frame(&[("user_id", "Float64"), ("n", "Int32")], &[json!([text, 1])]);
        a.columns[0].type_text = name.to_owned();
        assert_eq!(extract_keys(&a, &spec(&f), 100), Err(invalid(Part::Query, Reason::BadKey, Some(1))), "{name}");
    }
    // A plain integer text keeps the rule of `number`, whatever the type: a domain over `int4`.
    let mut a = frame(&[("user_id", "Int32")], &[json!([123])]);
    a.columns[0].type_text = "score".to_owned();
    assert_eq!(extract_keys(&a, &spec(&f), 100).expect("keys").texts(), ["123"]);
    // The known 64-bit floats keep the rule of the value.
    for name in ["Float64", "Nullable(Float64)", "LowCardinality(Float64)", "float8", "double"] {
        let mut a = frame(&[("user_id", "Float64")], &[json!([123.0]), json!([1e3])]);
        a.columns[0].type_text = name.to_owned();
        assert_eq!(extract_keys(&a, &spec(&f), 100).expect("keys").texts(), ["123", "1000"], "{name}");
    }
    // The same rule on the match column of B.
    let a = frame(&[("user_id", "UInt64")], &[json!(["123456790"])]);
    let keys = extract_keys(&a, &spec(&f), 100).expect("keys");
    let mut b = frame(&[("user_id", "Float64"), ("email", "String")], &[json!([value, "other@example.test"])]);
    b.columns[0].type_text = "score".to_owned();
    assert_eq!(join(a, &keys, &b, &spec(&f), u64::MAX), Err(invalid(Part::Lookup, Reason::BadKey, Some(1))));
}

// ---- V3: the bound of a `number` key is 2^53 - 1 ----------------------------------------------------------------------

// LJ04 (7.94): the id 2^53 + 1 rounds to the Double 2^53 (ties to even). A Double key of 2^53 can thus name two users,
// so the largest `number` key is 2^53 - 1 in absolute value. A `number_text` keeps its digits at any size.
#[test]
fn lj04_a_double_key_of_2_pow_53_is_a_bad_key() {
    let f = fields(&["email"]);
    let double = 9_007_199_254_740_993u64 as f64;
    assert_eq!(double, 9_007_199_254_740_992f64, "2^53 + 1 rounds to 2^53");
    let a = frame(&[("user_id", "Float64"), ("n", "Int32")], &[json!([double, 1])]);
    assert_eq!(extract_keys(&a, &spec(&f), 100), Err(invalid(Part::Query, Reason::BadKey, Some(1))));
    for text in ["9007199254740992", "-9007199254740992", "9007199254740992.0", "9.007199254740992e15"] {
        assert_eq!(canonical_key(Kind::Number, FrameValue::Number(text)), Err(BadKey), "{text}");
    }
    for (text, key) in [
        ("9007199254740991", "9007199254740991"),
        ("-9007199254740991", "-9007199254740991"),
        ("9007199254740991.0", "9007199254740991"),
    ] {
        let got = canonical_key(Kind::Number, FrameValue::Number(text)).expect(text).expect("a key");
        assert_eq!(got.as_ref(), key);
    }
    // The match value of B: the Double 2^53 is a bad key at its row.
    let a = frame(&[("user_id", "UInt64")], &[json!(["9007199254740992"]), json!(["9007199254740993"])]);
    let keys = extract_keys(&a, &spec(&f), 100).expect("two keys");
    let b = frame(&[("user_id", "Float64"), ("email", "String")], &[json!([double, "x@example.test"])]);
    assert_eq!(join(a, &keys, &b, &spec(&f), u64::MAX), Err(invalid(Part::Lookup, Reason::BadKey, Some(1))));
    // The fixed messages of `bad_key` (7.97).
    assert_eq!(
        Reason::BadKey.message(Part::Query),
        "A key of the query is not a text, an integer text or an integer below 2^53."
    );
    assert_eq!(
        Reason::BadKey.message(Part::Lookup),
        "A match value of the lookup is not a text, an integer text or an integer below 2^53."
    );
}
