// SPDX-License-Identifier: MIT OR Apache-2.0
//! The key rule and the join of the lookup (4.25b, 7.94 to 7.97): the tests LJ04 to LJ11 and LJ27 of 16.3.
//!
//! The module is pure. The tests build frames with `FrameBuilder` (ClickHouse and PostgreSQL types) and with
//! `MongoFrameBuilder` (MongoDB), then call `extract_keys`, `without_b` and `join`.

use hune_core::frame::{Frame, FrameBuilder, FrameStats, FrameValue, Kind};
use hune_core::lookup::{
    LookupFault, LookupSpec, Part, Reason, canonical_key, extract_keys, join, output_size, without_b,
};
use hune_core::mongo::{FrameCaps, MongoFrameBuilder, MongoValue};
use serde_json::{Value, json};

const BIG: u64 = u64::MAX;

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

/// A MongoDB frame from documents in Extended JSON.
fn mongo(docs: &[&str]) -> Frame {
    let mut b = MongoFrameBuilder::new(FrameCaps { max_rows: 100_000, max_bytes: 1 << 30 });
    for d in docs {
        b.push_document(&MongoValue::document_from_extended_json(d).expect("document")).expect("push");
    }
    b.finish("b".into(), 1).expect("frame")
}

fn fields(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| (*s).to_owned()).collect()
}

fn spec<'a>(fields: &'a [String], sparse_b: bool) -> LookupSpec<'a> {
    LookupSpec { key: "user_id", match_field: "user_id", fields, sparse_b }
}

fn invalid(part: Part, reason: Reason, row: Option<u64>) -> LookupFault {
    LookupFault::Invalid { part, reason, row }
}

/// Runs both steps and gives the output frame, or the first fault.
fn run(a: Frame, b: &Frame, spec: &LookupSpec<'_>) -> Result<Frame, LookupFault> {
    let keys = extract_keys(&a, spec, 10_000)?;
    join(a, &keys, b, spec, BIG)
}

fn names(f: &Frame) -> Vec<&str> {
    f.columns.iter().map(|c| c.name.as_str()).collect()
}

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

// ---------------------------------------------------------------------------------------------------------
// LJ04: the key rule on the vectors (7.94, D163).
// ---------------------------------------------------------------------------------------------------------

/// The vectors of the key rule (16.3, LJ04): one row of the two tables of 7.94 or one extra row of 16.3 in each case.
const KEYS: &str = include_str!("../../../tests/golden/lookup/keys.json");

/// Gives the kind of a vector from its text (7.16).
fn kind_of(text: &str) -> Kind {
    match text {
        "time" => Kind::Time,
        "number" => Kind::Number,
        "number_text" => Kind::NumberText,
        "text" => Kind::Text,
        "bool" => Kind::Bool,
        "null" => Kind::Null,
        other => panic!("keys.json: the kind {other:?} is not a kind of 7.16"),
    }
}

/// The cell of a vector. The members `text`, `number`, `bool`, `null` and `text_repeat` give one cell.
enum Cell {
    Null,
    Bool(bool),
    Number(String),
    Text(String),
}

impl Cell {
    fn of(case: &serde_json::Map<String, Value>) -> Cell {
        let name = &case["name"];
        let cells: Vec<Cell> = case
            .iter()
            .filter_map(|(member, v)| match member.as_str() {
                "text" => Some(Cell::Text(v.as_str().unwrap_or_else(|| panic!("{name}: text")).to_owned())),
                "number" => Some(Cell::Number(v.as_str().unwrap_or_else(|| panic!("{name}: number")).to_owned())),
                "bool" => Some(Cell::Bool(v.as_bool().unwrap_or_else(|| panic!("{name}: bool")))),
                "null" => {
                    assert_eq!(v, &json!(true), "{name}: null");
                    Some(Cell::Null)
                }
                "text_repeat" => {
                    let unit = v["unit"].as_str().unwrap_or_else(|| panic!("{name}: unit"));
                    let count = v["count"].as_u64().unwrap_or_else(|| panic!("{name}: count")) as usize;
                    let prefix = v.get("prefix").map_or("", |p| p.as_str().unwrap_or_else(|| panic!("{name}: prefix")));
                    Some(Cell::Text(format!("{prefix}{}", unit.repeat(count))))
                }
                "name" | "kind" | "want" | "key" => None,
                other => panic!("{name}: the member {other:?} is unknown"),
            })
            .collect();
        assert_eq!(cells.len(), 1, "{name}: a case has one cell");
        cells.into_iter().next().unwrap_or(Cell::Null)
    }

    fn value(&self) -> FrameValue<'_> {
        match self {
            Cell::Null => FrameValue::Null,
            Cell::Bool(b) => FrameValue::Bool(*b),
            Cell::Number(t) => FrameValue::Number(t),
            Cell::Text(t) => FrameValue::Text(t),
        }
    }
}

#[test]
fn lj04_key_rule_vectors() {
    let file: Value = serde_json::from_str(KEYS).expect("keys.json");
    let cases = file["cases"].as_array().expect("cases");
    let mut wants = std::collections::BTreeMap::new();
    for case in cases {
        let case = case.as_object().expect("a case is an object");
        let name = case["name"].as_str().expect("name");
        let kind = kind_of(case["kind"].as_str().expect("kind"));
        let cell = Cell::of(case);
        let got = canonical_key(kind, cell.value());
        let want = case["want"].as_str().expect("want");
        *wants.entry(want).or_insert(0) += 1;
        match want {
            "key" => {
                let key = case["key"].as_str().unwrap_or_else(|| panic!("{name}: key"));
                assert_eq!(got.as_ref().map(|k| k.as_deref()), Ok(Some(key)), "{name}");
            }
            // The key of a long cell is the text of the cell.
            "key_repeat" => {
                let Cell::Text(text) = &cell else { panic!("{name}: key_repeat needs a text") };
                assert_eq!(got.as_ref().map(|k| k.as_deref()), Ok(Some(text.as_str())), "{name}");
            }
            "bad_key" => assert!(got.is_err(), "{name}: {kind} must be a bad key, got {got:?}"),
            "not_a_key" => assert_eq!(got, Ok(None), "{name}"),
            other => panic!("{name}: the want {other:?} is unknown"),
        }
        assert_eq!(case.contains_key("key"), want == "key", "{name}: only the want key has a member key");
    }
    // The file holds each outcome, and each control character of 7.94.
    assert!(wants.len() == 4 && wants.values().all(|n| *n > 0), "{wants:?}");
    let controls = cases.iter().filter(|c| c["name"].as_str().is_some_and(|n| n.contains("control character")));
    assert_eq!(controls.count(), 33);
    // The four forms of the same integer give one text.
    let same = [
        canonical_key(Kind::NumberText, FrameValue::Text("123")),
        canonical_key(Kind::Number, FrameValue::Number("123")),
        canonical_key(Kind::Number, FrameValue::Number("123.0")),
        canonical_key(Kind::Text, FrameValue::Text("123")),
    ];
    assert!(same.iter().all(|k| k.as_ref().map(|c| c.as_deref()) == Ok(Some("123"))));
}

// ---------------------------------------------------------------------------------------------------------
// LJ05: the extraction of the keys and the cap (7.94, 7.96).
// ---------------------------------------------------------------------------------------------------------

#[test]
fn lj05_the_cap_of_distinct_keys() {
    let f = fields(&["email"]);
    let sp = spec(&f, false);
    let rows = |n: usize| -> Vec<Value> { (0..n).map(|i| json!([i.to_string(), 1])).collect() };
    let a = frame(&[("user_id", "UInt64"), ("n", "UInt8")], &rows(5));
    assert_eq!(extract_keys(&a, &sp, 5).unwrap().len(), 5);
    assert_eq!(extract_keys(&a, &sp, 4).unwrap_err(), LookupFault::TooManyKeys { limit: 4 });
    assert_eq!(extract_keys(&a, &sp, 0).unwrap_err(), LookupFault::TooManyKeys { limit: 0 });
    // Duplicates and null keys do not count: 3 distinct keys in 9 rows.
    let a = frame(
        &[("user_id", "UInt64"), ("n", "UInt8")],
        &[
            json!(["1", 1]),
            json!(["1", 1]),
            json!([null, 1]),
            json!(["2", 1]),
            json!(["2", 1]),
            json!(["3", 1]),
            json!(["3", 1]),
            json!([null, 1]),
            json!(["1", 1]),
        ],
    );
    let keys = extract_keys(&a, &sp, 3).unwrap();
    assert_eq!(keys.texts(), ["1", "2", "3"]);
    assert_eq!(extract_keys(&a, &sp, 2).unwrap_err(), LookupFault::TooManyKeys { limit: 2 });
    // The function stops at the first key above the cap, before a later bad key.
    let a = frame(&[("user_id", "String"), ("n", "UInt8")], &[json!(["a", 1]), json!(["b", 1]), json!(["c\u{7}", 1])]);
    assert_eq!(extract_keys(&a, &sp, 1).unwrap_err(), LookupFault::TooManyKeys { limit: 1 });
}

#[test]
fn lj05_the_default_cap_of_1000_keys() {
    // `server.lookup_max_keys` has the default 1,000 (7.96). Each key comes two times, and a null key comes between.
    let f = fields(&["email"]);
    let sp = spec(&f, false);
    let mut rows: Vec<Value> = Vec::new();
    for i in 0..1000 {
        rows.extend([json!([i.to_string(), 1]), json!([null, 1]), json!([i.to_string(), 1])]);
    }
    let a = frame(&[("user_id", "UInt64"), ("n", "UInt8")], &rows);
    let keys = extract_keys(&a, &sp, 1000).expect("1,000 distinct keys pass");
    assert_eq!(keys.len(), 1000);
    assert_eq!(keys.texts()[..3], ["0", "1", "2"]);
    assert_eq!(keys.texts()[999], "999");
    // The next distinct key gives `query_limit` with `limit` = `lookup_max_keys`. The scan stops at that row, so the
    // bad key of the next row gives no error.
    rows.push(json!(["1000", 1]));
    let a = frame(&[("user_id", "UInt64"), ("n", "UInt8")], &rows);
    assert_eq!(extract_keys(&a, &sp, 1000).unwrap_err(), LookupFault::TooManyKeys { limit: 1000 });
    let mut texts: Vec<Value> = (0..=1000).map(|i| json!([i.to_string(), 1])).collect();
    texts.push(json!(["bad\u{7}", 1]));
    let a = frame(&[("user_id", "String"), ("n", "UInt8")], &texts);
    assert_eq!(extract_keys(&a, &sp, 1000).unwrap_err(), LookupFault::TooManyKeys { limit: 1000 });
    // With the cap 1,001, the scan reaches the bad key.
    assert_eq!(extract_keys(&a, &sp, 1001).unwrap_err(), invalid(Part::Query, Reason::BadKey, Some(1002)));
}

// ---------------------------------------------------------------------------------------------------------
// LJ06: the join (7.95): the order of A, the values of B, the owner's case (D161) and integers above 2^53.
// ---------------------------------------------------------------------------------------------------------

#[test]
fn lj06_integers_above_2_pow_53_stay_exact() {
    let a = frame(
        &[("user_id", "UInt64"), ("n", "UInt32")],
        &[json!(["9007199254740993", 1]), json!(["9007199254740992", 2]), json!(["9007199254740993", 3])],
    );
    let b = frame(
        &[("user_id", "UInt64"), ("email", "String")],
        &[json!(["9007199254740992", "low@example.test"]), json!(["9007199254740993", "high@example.test"])],
    );
    let f = fields(&["email"]);
    let out = run(a, &b, &spec(&f, false)).expect("join");
    assert_eq!(
        cells(&out, "email"),
        vec![json!("high@example.test"), json!("low@example.test"), json!("high@example.test")]
    );
}

fn owner_a() -> Frame {
    // The top 10 users by order count. Ids 7 and 18446744073709551615 are above and below the rest.
    let ids = ["42", "7", "18446744073709551615", "9007199254740993", "1001", "55", "3", "88", "2000000", "19"];
    let rows: Vec<Value> = ids.iter().enumerate().map(|(i, id)| json!([id, (100 - i).to_string()])).collect();
    frame(&[("user_id", "UInt64"), ("orders", "UInt64")], &rows)
}

#[test]
fn lj06_owner_case_with_a_mongodb_long_key() {
    let a = owner_a();
    // B is out of A's order. The users 55 and 18446744073709551615 have no document.
    let b = mongo(&[
        r#"{"user_id":{"$numberLong":"9007199254740993"},"email":"u9007199254740993@example.test"}"#,
        r#"{"user_id":{"$numberLong":"7"},"email":"u7@example.test"}"#,
        r#"{"user_id":{"$numberLong":"42"},"email":"u42@example.test"}"#,
        r#"{"user_id":{"$numberLong":"2000000"},"email":"u2000000@example.test"}"#,
    ]);
    assert_eq!(b.columns[0].type_text, "long");
    assert_eq!(b.columns[0].kind, Kind::NumberText);
    let f = fields(&["email"]);
    let sp = spec(&f, true);
    let keys = extract_keys(&a, &sp, 1000).expect("keys");
    assert_eq!(keys.len(), 10);
    assert_eq!(keys.texts()[0], "42");
    assert_eq!(keys.texts()[2], "18446744073709551615");
    let out = join(a, &keys, &b, &sp, BIG).expect("join");
    assert_eq!(names(&out), ["user_id", "email", "orders"]);
    assert_eq!(out.rows, 10);
    // A's order is kept.
    assert_eq!(
        cells(&out, "user_id"),
        ["42", "7", "18446744073709551615", "9007199254740993", "1001", "55", "3", "88", "2000000", "19"]
            .map(|s| json!(s))
    );
    let null = Value::Null;
    assert_eq!(
        cells(&out, "email"),
        vec![
            json!("u42@example.test"),
            json!("u7@example.test"),
            null.clone(),
            json!("u9007199254740993@example.test"),
            null.clone(),
            null.clone(),
            null.clone(),
            null.clone(),
            json!("u2000000@example.test"),
            null,
        ]
    );
    assert_eq!(cells(&out, "orders")[0], json!("100"));
    // The column `email` has the type text and the kind of B.
    let email = &out.columns[1];
    assert_eq!((email.type_text.as_str(), email.kind), ("string", Kind::Text));
    // A's query id, rows and stats stay.
    assert_eq!(out.query_id, "q");
}

#[test]
fn lj06_a_number_key_of_b_matches_a_number_text_key_of_a() {
    // B stores the id as an Int32 (kind `number`) and as a Double (kind `number`) in another run.
    let a = frame(&[("user_id", "UInt64"), ("orders", "UInt64")], &[json!(["42", "5"]), json!(["7", "4"])]);
    let b_int = mongo(&[r#"{"user_id":42,"email":"a@example.test"}"#, r#"{"user_id":7,"email":"b@example.test"}"#]);
    assert_eq!((b_int.columns[0].type_text.as_str(), b_int.columns[0].kind), ("int", Kind::Number));
    let b_double =
        mongo(&[r#"{"user_id":42.0,"email":"a@example.test"}"#, r#"{"user_id":7.0,"email":"b@example.test"}"#]);
    assert_eq!((b_double.columns[0].type_text.as_str(), b_double.columns[0].kind), ("double", Kind::Number));
    let f = fields(&["email"]);
    for b in [b_int, b_double] {
        let out = run(a.clone(), &b, &spec(&f, true)).expect("join");
        assert_eq!(cells(&out, "email"), vec![json!("a@example.test"), json!("b@example.test")]);
    }
}

#[test]
fn lj06_a_text_key_joins_a_string_of_b_and_the_key_column_is_not_a_field() {
    let a = frame(&[("name", "String"), ("n", "UInt8")], &[json!(["Ann", 1]), json!(["ann", 2]), json!([null, 3])]);
    let b = mongo(&[r#"{"who":"Ann","role":"admin","other":1}"#]);
    let f = fields(&["role", "absent"]);
    let sp = LookupSpec { key: "name", match_field: "who", fields: &f, sparse_b: true };
    let out = run(a, &b, &sp).expect("join");
    assert_eq!(names(&out), ["name", "role", "absent", "n"]);
    // The case is not folded: `ann` has no row. A null key has null cells.
    assert_eq!(cells(&out, "role"), vec![json!("admin"), Value::Null, Value::Null]);
    let absent = &out.columns[2];
    assert_eq!((absent.type_text.as_str(), absent.kind), ("null", Kind::Null));
    assert_eq!(cells(&out, "absent"), vec![Value::Null; 3]);
}

#[test]
fn lj06_timing_200000_rows_and_10000_keys_join_in_linear_time() {
    const ROWS: usize = 200_000;
    const KEYS: usize = 10_000;
    let mut ab = FrameBuilder::new(
        vec!["user_id".into(), "orders".into(), "label".into()],
        vec!["UInt64".into(), "UInt64".into(), "String".into()],
    )
    .unwrap();
    for i in 0..ROWS {
        // 10,000 distinct ids, spread over the rows, with some null keys.
        if i % 1000 == 7 && i >= KEYS {
            ab.push_row(&format!(r#"[null,"{i}","n{i}"]"#)).unwrap();
        } else {
            ab.push_row(&format!(r#"["{}","{i}","n{i}"]"#, (i * 7) % KEYS + 1_000_000_000_000)).unwrap();
        }
    }
    let a = ab.finish("q".into(), FrameStats::default());
    let mut bb = FrameBuilder::new(
        vec!["email".into(), "user_id".into(), "score".into()],
        vec!["String".into(), "UInt64".into(), "Float64".into()],
    )
    .unwrap();
    // B is in the reverse order. One key of A has no row in B.
    for k in (0..KEYS).rev() {
        if k == 3 {
            continue;
        }
        bb.push_row(&format!(r#"["e{k}@example.test","{}",{k}.5]"#, k as u64 + 1_000_000_000_000)).unwrap();
    }
    let b = bb.finish("b".into(), FrameStats::default());
    let f = fields(&["score", "email"]);
    let sp = spec(&f, false);
    let start = std::time::Instant::now();
    let keys = extract_keys(&a, &sp, KEYS).unwrap();
    let after_keys = start.elapsed();
    assert_eq!(keys.len(), KEYS);
    let out = join(a.clone(), &keys, &b, &sp, BIG).expect("join");
    let elapsed = start.elapsed();
    println!("LJ06 {ROWS} rows, {KEYS} keys: extract {after_keys:?}, extract and join {elapsed:?}");
    assert!(elapsed.as_secs_f64() < 2.0, "the join took {elapsed:?}");
    assert_eq!(names(&out), ["user_id", "score", "email", "orders", "label"]);
    assert_eq!(out.rows, ROWS);
    let (ids, scores, emails, orders) =
        (cells(&out, "user_id"), cells(&out, "score"), cells(&out, "email"), cells(&out, "orders"));
    for i in (0..ROWS).step_by(997).chain([0, 7, 1007, 10_007, ROWS - 1]) {
        assert_eq!(orders[i], json!(i.to_string()));
        if i % 1000 == 7 && i >= KEYS {
            assert_eq!((&ids[i], &scores[i], &emails[i]), (&Value::Null, &Value::Null, &Value::Null), "row {i}");
            continue;
        }
        let k = (i * 7) % KEYS;
        assert_eq!(ids[i], json!((k as u64 + 1_000_000_000_000).to_string()));
        if k == 3 {
            assert_eq!((&scores[i], &emails[i]), (&Value::Null, &Value::Null), "row {i}");
        } else {
            assert_eq!(scores[i], json!(format!("{k}.5")), "row {i}");
            assert_eq!(emails[i], json!(format!("e{k}@example.test")), "row {i}");
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// LJ07: the match values and the bad keys, with their rows (7.94).
// ---------------------------------------------------------------------------------------------------------

fn a_small() -> Frame {
    frame(&[("user_id", "UInt64"), ("n", "UInt8")], &[json!(["1", 1]), json!(["2", 2]), json!(["3", 3])])
}

fn b_small() -> Frame {
    frame(&[("user_id", "UInt64"), ("email", "String")], &[json!(["1", "a"]), json!(["2", "b"]), json!(["3", "c"])])
}

#[test]
fn lj07_bad_key_in_a_has_its_row() {
    let a = frame(
        &[("user_id", "Decimal(10, 2)"), ("n", "UInt8")],
        &[json!(["1", 1]), json!(["2", 2]), json!(["12.50", 3]), json!(["4", 4])],
    );
    let f = fields(&["email"]);
    assert_eq!(extract_keys(&a, &spec(&f, false), 10).unwrap_err(), invalid(Part::Query, Reason::BadKey, Some(3)));
    // A time and a bool are bad keys.
    let a = frame(&[("user_id", "DateTime"), ("n", "UInt8")], &[json!([null, 1]), json!(["1700000000", 2])]);
    assert_eq!(extract_keys(&a, &spec(&f, false), 10).unwrap_err(), invalid(Part::Query, Reason::BadKey, Some(2)));
    let a = frame(&[("user_id", "Bool"), ("n", "UInt8")], &[json!([true, 1])]);
    assert_eq!(extract_keys(&a, &spec(&f, false), 10).unwrap_err(), invalid(Part::Query, Reason::BadKey, Some(1)));
    // A float with a fraction.
    let a = frame(&[("user_id", "Float64"), ("n", "UInt8")], &[json!([1, 1]), json!([1.5, 2])]);
    assert_eq!(extract_keys(&a, &spec(&f, false), 10).unwrap_err(), invalid(Part::Query, Reason::BadKey, Some(2)));
}

#[test]
fn lj07_bad_key_duplicate_unknown_and_null_match_in_b_have_their_rows() {
    let a = a_small();
    let f = fields(&["email"]);
    let sp = spec(&f, false);
    let keys = extract_keys(&a, &sp, 10).unwrap();
    let b_of = |rows: &[Value]| frame(&[("user_id", "String"), ("email", "String")], rows);
    // A text key `1` of B joins a number_text key `1` of A: the same text.
    let ok = join(a.clone(), &keys, &b_of(&[json!(["1", "x"])]), &sp, BIG).unwrap();
    assert_eq!(cells(&ok, "email"), vec![json!("x"), Value::Null, Value::Null]);
    // Bad key: a control character in a text.
    assert_eq!(
        join(a.clone(), &keys, &b_of(&[json!(["1", "x"]), json!(["a\u{7}", "y"])]), &sp, BIG).unwrap_err(),
        invalid(Part::Lookup, Reason::BadKey, Some(2))
    );
    // Duplicate match: row 3 repeats row 1.
    assert_eq!(
        join(a.clone(), &keys, &b_of(&[json!(["1", "x"]), json!(["2", "y"]), json!(["1", "z"])]), &sp, BIG)
            .unwrap_err(),
        invalid(Part::Lookup, Reason::DuplicateMatch, Some(3))
    );
    // Unknown match: `99` is not a key of A.
    assert_eq!(
        join(a.clone(), &keys, &b_of(&[json!(["1", "x"]), json!(["99", "y"])]), &sp, BIG).unwrap_err(),
        invalid(Part::Lookup, Reason::UnknownMatch, Some(2))
    );
    // Null match.
    assert_eq!(
        join(a.clone(), &keys, &b_of(&[json!(["1", "x"]), json!(["2", "y"]), json!([null, "z"])]), &sp, BIG)
            .unwrap_err(),
        invalid(Part::Lookup, Reason::UnknownMatch, Some(3))
    );
    // An ObjectId in upper case comes back in lower case: an unknown match, not a silent miss.
    let a = frame(&[("user_id", "String"), ("n", "UInt8")], &[json!(["507F1F77BCF86CD799439011", 1])]);
    let keys = extract_keys(&a, &sp, 10).unwrap();
    let b = mongo(&[r#"{"user_id":{"$oid":"507f1f77bcf86cd799439011"},"email":"x"}"#]);
    assert_eq!(
        join(a, &keys, &b, &LookupSpec { sparse_b: true, ..sp }, BIG).unwrap_err(),
        invalid(Part::Lookup, Reason::UnknownMatch, Some(1))
    );
    // A bad match value of the kind bool.
    let b = frame(&[("user_id", "Bool"), ("email", "String")], &[json!([true, "x"])]);
    assert_eq!(
        join(a_small(), &keys_small(&sp), &b, &sp, BIG).unwrap_err(),
        invalid(Part::Lookup, Reason::BadKey, Some(1))
    );
}

fn keys_small(sp: &LookupSpec<'_>) -> hune_core::lookup::Keys {
    extract_keys(&a_small(), sp, 10).unwrap()
}

#[test]
fn lj07_a_match_value_of_the_kind_time_is_a_bad_key_at_its_row() {
    let f = fields(&["email"]);
    let sp = spec(&f, false);
    // B has a `DateTime` match column: the second row has a time, so the fault is at the row 2 of B.
    let b = frame(&[("user_id", "DateTime"), ("email", "String")], &[json!([null, "x"]), json!(["1700000000", "y"])]);
    assert_eq!(b.columns[0].kind, Kind::Time);
    assert_eq!(
        join(a_small(), &keys_small(&sp), &b, &sp, BIG).unwrap_err(),
        invalid(Part::Lookup, Reason::UnknownMatch, Some(1)),
        "a null match value comes first"
    );
    let b = frame(&[("user_id", "DateTime"), ("email", "String")], &[json!(["1700000000", "y"])]);
    assert_eq!(
        join(a_small(), &keys_small(&sp), &b, &sp, BIG).unwrap_err(),
        invalid(Part::Lookup, Reason::BadKey, Some(1))
    );
}

// ---------------------------------------------------------------------------------------------------------
// LJ08: the columns (7.95, checks 1 to 4).
// ---------------------------------------------------------------------------------------------------------

#[test]
fn lj08_no_key_column() {
    let f = fields(&["email"]);
    let sp = LookupSpec { key: "missing", match_field: "user_id", fields: &f, sparse_b: false };
    assert_eq!(run(a_small(), &b_small(), &sp).unwrap_err(), invalid(Part::Query, Reason::NoKeyColumn, None));
}

#[test]
fn lj08_two_key_columns() {
    let a = frame(&[("user_id", "UInt64"), ("user_id", "UInt64")], &[json!(["1", "1"])]);
    let f = fields(&["email"]);
    assert_eq!(extract_keys(&a, &spec(&f, false), 10).unwrap_err(), invalid(Part::Query, Reason::NoKeyColumn, None));
}

#[test]
fn lj08_no_match_column() {
    let f = fields(&["email"]);
    let sp = LookupSpec { key: "user_id", match_field: "uid", fields: &f, sparse_b: false };
    assert_eq!(run(a_small(), &b_small(), &sp).unwrap_err(), invalid(Part::Lookup, Reason::NoMatchColumn, None));
    // A sparse B with columns but without the match column is also a fault.
    let b = mongo(&[r#"{"x":1}"#]);
    let sp = LookupSpec { key: "user_id", match_field: "uid", fields: &f, sparse_b: true };
    assert_eq!(run(a_small(), &b, &sp).unwrap_err(), invalid(Part::Lookup, Reason::NoMatchColumn, None));
    // Two columns named `uid` in B.
    let b = frame(&[("uid", "UInt64"), ("uid", "UInt64"), ("email", "String")], &[json!(["1", "1", "a"])]);
    assert_eq!(run(a_small(), &b, &sp).unwrap_err(), invalid(Part::Lookup, Reason::NoMatchColumn, None));
    // A B with no column and a non-sparse source is a fault too.
    let empty = frame(&[("x", "UInt8")], &[]);
    let mut none = empty;
    none.columns.clear();
    assert_eq!(
        run(a_small(), &none, &spec(&f, false)).unwrap_err(),
        invalid(Part::Lookup, Reason::NoMatchColumn, None)
    );
}

#[test]
fn lj08_a_fields_name_that_a_clickhouse_b_lacks() {
    let f = fields(&["phone"]);
    assert_eq!(
        run(a_small(), &b_small(), &spec(&f, false)).unwrap_err(),
        invalid(Part::Lookup, Reason::NoColumn, None)
    );
    // B with two columns of the name.
    let b = frame(
        &[("user_id", "UInt64"), ("email", "String"), ("email", "String")],
        &[json!(["1", "a", "b"]), json!(["2", "a", "b"]), json!(["3", "a", "b"])],
    );
    let f = fields(&["email"]);
    assert_eq!(run(a_small(), &b, &spec(&f, false)).unwrap_err(), invalid(Part::Lookup, Reason::NoColumn, None));
    // The same with a sparse B: a name that B has two times is also a fault.
    assert_eq!(run(a_small(), &b, &spec(&f, true)).unwrap_err(), invalid(Part::Lookup, Reason::NoColumn, None));
}

#[test]
fn lj08_a_fields_name_that_a_mongodb_b_lacks_is_a_null_column() {
    let b =
        mongo(&[r#"{"user_id":{"$numberLong":"1"},"email":"a"}"#, r#"{"user_id":{"$numberLong":"2"},"email":"b"}"#]);
    let f = fields(&["phone", "email"]);
    let out = run(a_small(), &b, &spec(&f, true)).expect("join");
    assert_eq!(names(&out), ["user_id", "phone", "email", "n"]);
    assert_eq!((out.columns[1].type_text.as_str(), out.columns[1].kind), ("null", Kind::Null));
    assert_eq!(out.columns[1].len(), 3);
    assert_eq!(cells(&out, "phone"), vec![Value::Null; 3]);
    assert_eq!(cells(&out, "email"), vec![json!("a"), json!("b"), Value::Null]);
}

#[test]
fn lj08_duplicate_column() {
    let f = fields(&["n"]);
    assert_eq!(
        extract_keys(&a_small(), &spec(&f, false), 10).unwrap_err(),
        invalid(Part::Query, Reason::DuplicateColumn, None)
    );
    // `join` checks it too.
    let keys = extract_keys(&a_small(), &spec(&fields(&["email"]), false), 10).unwrap();
    assert_eq!(
        join(a_small(), &keys, &b_small(), &spec(&f, false), BIG).unwrap_err(),
        invalid(Part::Query, Reason::DuplicateColumn, None)
    );
}

#[test]
fn lj08_a_mongodb_b_with_no_column_gives_the_same_shape() {
    let a = a_small();
    let f = fields(&["email"]);
    let sp = spec(&f, true);
    let keys = extract_keys(&a, &sp, 10).unwrap();
    let b = mongo(&[]);
    assert!(b.columns.is_empty());
    let joined = join(a.clone(), &keys, &b, &sp, BIG).expect("no document is not a fault");
    let shaped = without_b(a, &sp);
    assert_eq!(joined, shaped);
    assert_eq!(cells(&joined, "email"), vec![Value::Null; 3]);
}

// ---------------------------------------------------------------------------------------------------------
// LJ09: the size check (7.96), and the size of the output before the build (step 8 of 7.93).
// ---------------------------------------------------------------------------------------------------------

#[test]
fn lj09_timing_the_size_check_runs_before_any_build() {
    // 1,000 A rows with one key, and one B cell of 1 MiB: the output would be 1 GiB.
    let a_rows: Vec<Value> = (0..1000).map(|_| json!(["7", 1])).collect();
    let a = frame(&[("user_id", "UInt64"), ("n", "UInt8")], &a_rows);
    let big = "x".repeat(1 << 20);
    let b = frame(&[("user_id", "UInt64"), ("blob", "String")], &[json!(["7", big])]);
    let f = fields(&["blob"]);
    let sp = spec(&f, false);
    let keys = extract_keys(&a, &sp, 10).unwrap();
    let cap = 64 << 20;
    let start = std::time::Instant::now();
    let result = join(a.clone(), &keys, &b, &sp, cap);
    let elapsed = start.elapsed();
    let size = match result {
        Err(LookupFault::TooLarge { size, limit }) => {
            assert_eq!(limit, cap);
            size
        }
        other => panic!("expected TooLarge, got {:?}", other.map(|f| f.rows)),
    };
    // The size counts each cell: the bytes of its JSON text plus 8 (7.96). The text `blob` has two quote marks.
    // The A cells are `"7"` (3 bytes) and `1` (1 byte).
    let a_size = 1000 * (3 + 8) + 1000 * (1 + 8);
    assert_eq!(size, 1000 * ((1 << 20) + 2 + 8) + a_size);
    println!("LJ09 size check: {elapsed:?} for a size of {size} bytes");
    assert!(elapsed.as_millis() < 50, "the size check took {elapsed:?}");
    // The cap is the limit: a size equal to the cap passes, one byte less fails.
    assert!(matches!(join(a.clone(), &keys, &b, &sp, size - 1), Err(LookupFault::TooLarge { .. })));
    let ok = join(a, &keys, &b, &sp, size).expect("a size equal to the cap passes");
    assert_eq!(ok.rows, 1000);
    assert_eq!(ok.columns[1].len(), 1000);
}

#[test]
fn lj09_the_size_counts_null_cells_bools_and_the_cells_of_a() {
    let a = frame(
        &[("user_id", "UInt64"), ("flag", "Bool"), ("note", "Nullable(String)")],
        &[json!(["1", true, "ab"]), json!(["2", false, null])],
    );
    let b = frame(&[("user_id", "UInt64"), ("email", "String")], &[json!(["1", "abc"])]);
    let f = fields(&["email"]);
    let sp = spec(&f, false);
    let keys = extract_keys(&a, &sp, 10).unwrap();
    // The JSON text of each cell, plus 8. A: user_id `"1"` and `"2"` (3+8, 3+8), flag `true` and `false` (4+8, 5+8),
    // note `"ab"` and `null` (4+8, 4+8). Email: `"abc"` and `null` (5+8, 4+8).
    let want = 11 + 11 + 12 + 13 + 12 + 12 + 13 + 12;
    assert_eq!(
        join(a.clone(), &keys, &b, &sp, want - 1).unwrap_err(),
        LookupFault::TooLarge { size: want, limit: want - 1 }
    );
    assert!(join(a, &keys, &b, &sp, want).is_ok());
}

/// Gives the bytes of the cells of the member `values` of the JSON of a frame, with no bracket and no comma, and
/// the count of cells. The frame MUST have at least one row.
fn values_json_bytes(f: &Frame) -> (u64, u64) {
    let json = f.to_json();
    let start = json.find("\"values\":").expect("values") + "\"values\":".len();
    let end = json.rfind(",\"rows\":").expect("rows");
    let values = &json[start..end];
    let (cols, rows) = (f.columns.len(), f.rows);
    // One pair of brackets for the whole array, a pair for each column, and the commas of the two levels.
    let separators = 2 + cols * 2 + (cols - 1) + cols * (rows - 1);
    ((values.len() - separators) as u64, (cols * rows) as u64)
}

#[test]
fn lj09_the_size_equals_the_json_of_the_values_plus_8_for_each_cell() {
    // Texts that need escapes: a quote mark, a backslash, a line end, a tab, a control character, a non-ASCII text.
    let tricky = "he said \"hi\"\\ \n\t\u{1} \u{e9}\u{20ac}";
    let a = frame(
        &[
            ("user_id", "String"),
            ("note", "Nullable(String)"),
            ("flag", "Nullable(Bool)"),
            ("ratio", "Nullable(Float64)"),
            ("big", "UInt64"),
            ("t", "Nullable(DateTime64(3))"),
        ],
        &[
            json!(["a\"b\\c", tricky, true, 1.5, "18446744073709551615", "1794211200.125"]),
            json!(["\u{e9}", null, false, null, "0", null]),
            json!(["a\"b\\c", "plain", null, "nan", "7", "1794211201"]),
            json!(["no-row-in-b", tricky, true, 2, "9007199254740993", "1"]),
            json!([null, null, null, null, "1", "2"]),
        ],
    );
    let b = frame(
        &[("user_id", "String"), ("email", "Nullable(String)"), ("score", "Float64"), ("ok", "Bool")],
        &[json!(["\u{e9}", tricky, 0.25, true]), json!(["a\"b\\c", null, -3, false])],
    );
    let f = fields(&["email", "score", "ok"]);
    let sp = spec(&f, false);
    let keys = extract_keys(&a, &sp, 10).unwrap();
    // The size that the join reports.
    let Err(LookupFault::TooLarge { size, .. }) = join(a.clone(), &keys, &b, &sp, 0) else {
        panic!("a cap of 0 must refuse");
    };
    let out = join(a, &keys, &b, &sp, size).expect("a cap equal to the size passes");
    // The same size, from the JSON that the frame writes.
    let (bytes, cells) = values_json_bytes(&out);
    assert_eq!(cells, 5 * 9);
    assert_eq!(size, bytes + 8 * cells);
    // The text of a cell is not the raw text: the escapes and the quote marks count.
    let raw: u64 = out
        .columns
        .iter()
        .flat_map(|c| c.values())
        .map(|v| match v {
            FrameValue::Text(t) | FrameValue::Number(t) => t.len() as u64,
            FrameValue::Bool(b) => {
                if b {
                    4
                } else {
                    5
                }
            }
            FrameValue::Null => 0,
        })
        .sum();
    assert!(bytes > raw, "the JSON text is longer than the raw text");
}

#[test]
fn lj09_output_size_is_the_size_of_the_join_and_builds_nothing() {
    let a = frame(
        &[("user_id", "UInt64"), ("note", "Nullable(String)")],
        &[json!(["1", "a\"b"]), json!(["2", null]), json!(["1", "x"]), json!([null, "y"])],
    );
    let b = frame(&[("user_id", "UInt64"), ("email", "String")], &[json!(["1", "ann@example.org"])]);
    let f = fields(&["email"]);
    let sp = spec(&f, false);
    let keys = extract_keys(&a, &sp, 10).unwrap();
    let size = output_size(&a, &keys, &b, &sp).expect("the checks pass");
    // The join reports the same size, and a cap equal to it passes.
    assert_eq!(join(a.clone(), &keys, &b, &sp, size - 1).unwrap_err(), LookupFault::TooLarge { size, limit: size - 1 });
    let out = join(a.clone(), &keys, &b, &sp, size).expect("a cap equal to the size passes");
    let (bytes, cells) = values_json_bytes(&out);
    assert_eq!(size, bytes + 8 * cells);
    // The checks of the join come first: a fault of B gives its fault and no size.
    let dup = frame(&[("user_id", "UInt64"), ("email", "String")], &[json!(["1", "a"]), json!(["1", "b"])]);
    assert_eq!(output_size(&a, &keys, &dup, &sp).unwrap_err(), invalid(Part::Lookup, Reason::DuplicateMatch, Some(2)));
    let no_match = frame(&[("id", "UInt64"), ("email", "String")], &[json!(["1", "a"])]);
    assert_eq!(output_size(&a, &keys, &no_match, &sp).unwrap_err(), invalid(Part::Lookup, Reason::NoMatchColumn, None));
}

// ---------------------------------------------------------------------------------------------------------
// LJ10: the shapes of `fields` and the JSON of the output (7.16).
// ---------------------------------------------------------------------------------------------------------

#[test]
fn lj10_the_json_of_the_output_keeps_kinds_and_digits() {
    let mut a = frame(
        &[("user_id", "UInt64"), ("t", "DateTime64(3)"), ("ok", "Bool"), ("price", "Decimal(20, 4)")],
        &[
            json!(["18446744073709551615", "1794211200.125", true, "12.5000"]),
            json!(["9007199254740993", "1794211201", false, "0.0001"]),
            json!([null, "1794211202", null, null]),
        ],
    );
    a.etag = Some("etag-1".into());
    a.interval_ms = Some(20_000);
    a.stats = FrameStats { elapsed_ms: 5, read_rows: Some(9), read_bytes: Some(10), result_bytes: Some(11) };
    let b = frame(
        &[
            ("user_id", "UInt64"),
            ("score", "Float64"),
            ("big", "Int64"),
            ("note", "Nullable(String)"),
            ("when", "DateTime"),
        ],
        &[
            json!(["18446744073709551615", 0.1, "-9223372036854775808", "he said \"hi\"\n", "1700000000"]),
            json!(["9007199254740993", 1e300, "9223372036854775807", null, "1700000001"]),
        ],
    );
    let f = fields(&["score", "big", "note", "when"]);
    let out = run(a, &b, &spec(&f, false)).expect("join");
    let json = out.to_json();
    let parsed: Value = serde_json::from_str(&json).expect("valid JSON");
    let cols: Vec<(String, String, String)> = parsed["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (c["name"].as_str().unwrap().into(), c["type"].as_str().unwrap().into(), c["kind"].as_str().unwrap().into())
        })
        .collect();
    let want: Vec<(&str, &str, &str)> = vec![
        ("user_id", "UInt64", "number_text"),
        ("score", "Float64", "number"),
        ("big", "Int64", "number_text"),
        ("note", "Nullable(String)", "text"),
        ("when", "DateTime", "time"),
        ("t", "DateTime64(3)", "time"),
        ("ok", "Bool", "bool"),
        ("price", "Decimal(20, 4)", "number_text"),
    ];
    assert_eq!(cols.iter().map(|c| (c.0.as_str(), c.1.as_str(), c.2.as_str())).collect::<Vec<_>>(), want);
    // The exact digits are in the text of the JSON, not rounded by a parse.
    for digits in [
        r#""18446744073709551615""#,
        r#""9007199254740993""#,
        r#""-9223372036854775808""#,
        r#""9223372036854775807""#,
        "0.1",
        "1e+300",
        "1794211200.125",
        r#""12.5000""#,
        r#""he said \"hi\"\n""#,
    ] {
        assert!(json.contains(digits), "the JSON lacks {digits}: {json}");
    }
    assert_eq!(parsed["rows"], 3);
    assert_eq!(parsed["etag"], "etag-1");
    assert_eq!(parsed["interval_ms"], 20_000);
    assert_eq!(parsed["stats"]["read_rows"], 9);
    assert_eq!(parsed["query_id"], "q");
    let values = parsed["values"].as_array().unwrap();
    assert_eq!(values.len(), 8);
    assert!(values.iter().all(|v| v.as_array().unwrap().len() == 3));
    // The row with the null key has null cells for the fields of B.
    for v in &values[1..5] {
        assert_eq!(v[2], Value::Null);
    }
    assert_eq!(values[3][1], Value::Null, "the null note of the second B row");
}

/// The name, the type text and the kind of each column.
fn shape(f: &Frame) -> Vec<(&str, &str, Kind)> {
    f.columns.iter().map(|c| (c.name.as_str(), c.type_text.as_str(), c.kind)).collect()
}

#[test]
fn lj10_a_field_of_each_kind_of_7_16_keeps_the_type_the_kind_and_the_text_of_b() {
    // A has the keys 1, 2 and 3. B has no row for the key 3.
    let a = frame(&[("user_id", "UInt64"), ("n", "UInt8")], &[json!(["1", 1]), json!(["2", 2]), json!(["3", 3])]);
    let b = frame(
        &[
            ("user_id", "UInt64"),
            ("t", "DateTime64(3)"),
            ("score", "Float64"),
            ("big", "UInt64"),
            ("name", "String"),
            ("ok", "Bool"),
            ("nothing", "Nullable(Nothing)"),
        ],
        &[
            json!(["1", "1794211200.125", 0.5, "18446744073709551615", "ann", true, null]),
            json!(["2", "1794211201", -2, "9007199254740993", "bob", false, null]),
        ],
    );
    let f = fields(&["t", "score", "big", "name", "ok", "nothing"]);
    let out = run(a, &b, &spec(&f, false)).expect("join");
    // Each kind of 7.16: the columns come after the key, in the order of `fields`, with the type and the kind of B.
    assert_eq!(
        shape(&out),
        [
            ("user_id", "UInt64", Kind::NumberText),
            ("t", "DateTime64(3)", Kind::Time),
            ("score", "Float64", Kind::Number),
            ("big", "UInt64", Kind::NumberText),
            ("name", "String", Kind::Text),
            ("ok", "Bool", Kind::Bool),
            ("nothing", "Nullable(Nothing)", Kind::Null),
            ("n", "UInt8", Kind::Number),
        ]
    );
    assert_eq!(cells(&out, "t"), [json!("1794211200.125"), json!("1794211201"), Value::Null]);
    assert_eq!(cells(&out, "score"), [json!("0.5"), json!("-2"), Value::Null]);
    // A `number_text` field above 2^53 keeps its text: no double rounds it.
    assert_eq!(cells(&out, "big"), [json!("18446744073709551615"), json!("9007199254740993"), Value::Null]);
    assert_eq!(cells(&out, "name"), [json!("ann"), json!("bob"), Value::Null]);
    assert_eq!(cells(&out, "ok"), [json!(true), json!(false), Value::Null]);
    assert_eq!(cells(&out, "nothing"), vec![Value::Null; 3]);
    let json = out.to_json();
    assert!(json.contains(r#"["18446744073709551615","9007199254740993",null]"#), "{json}");
    assert!(json.contains(r#"[true,false,null]"#), "{json}");
}

#[test]
fn lj10_one_field_and_16_fields_in_the_order_of_fields() {
    let a = a_small();
    // One field.
    let out = run(a.clone(), &b_small(), &spec(&fields(&["email"]), false)).expect("join");
    assert_eq!(names(&out), ["user_id", "email", "n"]);
    assert_eq!(cells(&out, "email"), [json!("a"), json!("b"), json!("c")]);
    // 16 fields, the most that 4.25b permits, in the reverse order of the columns of B. B has no row for the key 3.
    let types = ["String", "UInt8", "Int64", "Float64"];
    let mut columns: Vec<(String, String)> = vec![("user_id".to_owned(), "UInt64".to_owned())];
    columns.extend((0..16).map(|i| (format!("f{i:02}"), types[i % 4].to_owned())));
    let column_refs: Vec<(&str, &str)> = columns.iter().map(|(n, t)| (n.as_str(), t.as_str())).collect();
    let row = |key: &str| -> Value {
        let mut cells = vec![json!(key)];
        // A `String` is a text, an `Int64` a text of digits (8.4), and the other two types a JSON number.
        cells.extend((0..16).map(|i| match i % 4 {
            0 => json!(format!("v{i}")),
            2 => json!(i.to_string()),
            _ => json!(i),
        }));
        Value::Array(cells)
    };
    let b = frame(&column_refs, &[row("2"), row("1")]);
    let wanted: Vec<String> = (0..16).rev().map(|i| format!("f{i:02}")).collect();
    let out = run(a, &b, &spec(&wanted, false)).expect("join");
    let mut want_names = vec!["user_id".to_owned()];
    want_names.extend(wanted.iter().cloned());
    want_names.push("n".to_owned());
    assert_eq!(names(&out), want_names);
    for (i, name) in wanted.iter().enumerate() {
        let source = 15 - i;
        let column = &out.columns[1 + i];
        assert_eq!(column.type_text, types[source % 4], "{name}");
        let want = if source % 4 == 0 { json!(format!("v{source}")) } else { json!(source.to_string()) };
        assert_eq!(cells(&out, name), [want.clone(), want, Value::Null], "{name}");
    }
}

#[test]
fn lj10_a_sparse_mongodb_field_gives_null_cells_and_a_long_keeps_its_digits() {
    let b = mongo(&[
        r#"{"user_id":{"$numberLong":"1"},"phone":"p1","big":{"$numberLong":"9007199254740993"}}"#,
        r#"{"user_id":{"$numberLong":"2"},"big":{"$numberLong":"-9223372036854775808"}}"#,
    ]);
    let f = fields(&["phone", "big"]);
    let out = run(a_small(), &b, &spec(&f, true)).expect("join");
    assert_eq!(names(&out), ["user_id", "phone", "big", "n"]);
    // The field `phone` is absent in the second document: its cell is null, as for the key 3 that B lacks.
    assert_eq!(cells(&out, "phone"), [json!("p1"), Value::Null, Value::Null]);
    assert_eq!((out.columns[2].type_text.as_str(), out.columns[2].kind), ("long", Kind::NumberText));
    assert_eq!(cells(&out, "big"), [json!("9007199254740993"), json!("-9223372036854775808"), Value::Null]);
}

// ---------------------------------------------------------------------------------------------------------
// LJ11: zero keys (7.95).
// ---------------------------------------------------------------------------------------------------------

#[test]
fn lj11_without_b_puts_the_null_columns_after_the_key_column() {
    let a =
        frame(&[("n", "UInt8"), ("user_id", "UInt64"), ("m", "UInt8")], &[json!([1, null, 2]), json!([3, null, 4])]);
    let f = fields(&["email", "phone"]);
    let sp = spec(&f, false);
    let keys = extract_keys(&a, &sp, 10).unwrap();
    assert!(keys.is_empty());
    let out = without_b(a, &sp);
    assert_eq!(names(&out), ["n", "user_id", "email", "phone", "m"]);
    for c in &out.columns[2..4] {
        assert_eq!((c.type_text.as_str(), c.kind, c.len()), ("null", Kind::Null, 2));
    }
    assert_eq!(cells(&out, "email"), vec![Value::Null; 2]);
    assert_eq!(out.rows, 2);
    assert_eq!(cells(&out, "m"), vec![json!("2"), json!("4")]);
    // A has no row.
    let empty = frame(&[("user_id", "UInt64"), ("n", "UInt8")], &[]);
    let keys = extract_keys(&empty, &sp, 10).unwrap();
    assert!(keys.is_empty());
    let out = without_b(empty, &sp);
    assert_eq!((names(&out), out.rows), (vec!["user_id", "email", "phone", "n"], 0));
    assert!(out.to_json().contains(r#""rows":0"#));
}

#[test]
fn lj11_a_frame_of_a_with_no_column_stays_as_it_is() {
    // A `mongodb` A with no document has no column (7.16c, 7.95): no key, no check, and the frame does not change.
    let a = mongo(&[]);
    assert!(a.columns.is_empty());
    let f = fields(&["email"]);
    let sp = spec(&f, true);
    let keys = extract_keys(&a, &sp, 10).expect("no document is not a fault");
    assert!(keys.is_empty());
    assert_eq!(without_b(a.clone(), &sp), a);
    // The same with a `fields` name that is also a name of nothing: no `duplicate_column` on a frame with no column.
    // A frame with columns but no key column stays a fault.
    assert_eq!(
        extract_keys(&a_small(), &LookupSpec { key: "none", ..sp }, 10).unwrap_err(),
        invalid(Part::Query, Reason::NoKeyColumn, None)
    );
}

// ---------------------------------------------------------------------------------------------------------
// LJ27: the messages (7.97). The server has the other tests of LJ27.
// ---------------------------------------------------------------------------------------------------------

#[test]
fn lj27_a_fault_never_holds_a_cell_value() {
    // The reasons have fixed texts. The fault has no text field that could hold a key.
    for reason in Reason::ALL {
        assert!(!reason.message(Part::Query).is_empty() && !reason.as_str().is_empty());
    }
    let secret = "SECRET-VALUE-4711";
    let a = frame(&[("user_id", "String"), ("n", "UInt8")], &[json!([format!("{secret}\u{7}"), 1])]);
    let f = fields(&["email"]);
    let fault = extract_keys(&a, &spec(&f, false), 10).unwrap_err();
    assert!(!format!("{fault:?}").contains(secret));
}

#[test]
fn lj27_the_messages_are_the_sentences_of_the_table_of_7_97() {
    let key_a = "A key of the query is not a text, an integer text or an integer below 2^53.";
    let key_b = "A match value of the lookup is not a text, an integer text or an integer below 2^53.";
    // (reason, text of the member `reason`, the sentence for a fault of A, the sentence for a fault of B)
    let table = [
        (Reason::NoKeyColumn, "no_key_column", "The key of the lookup is not exactly one column of the query."),
        (Reason::DuplicateColumn, "duplicate_column", "A field of the lookup has the name of a column of the query."),
        (
            Reason::NoMatchColumn,
            "no_match_column",
            "The match of the lookup is not exactly one column of the lookup result.",
        ),
        (Reason::NoColumn, "no_column", "A field of the lookup is not exactly one column of the lookup result."),
        (Reason::DuplicateMatch, "duplicate_match", "Two rows of the lookup have the same match value."),
        (
            Reason::UnknownMatch,
            "unknown_match",
            "A row of the lookup has a match value that is not a key of the query.",
        ),
    ];
    for (reason, text, sentence) in table {
        assert_eq!(reason.as_str(), text);
        assert_eq!(reason.message(Part::Query), sentence, "{text}");
        assert_eq!(reason.message(Part::Lookup), sentence, "{text}");
    }
    assert_eq!(Reason::BadKey.as_str(), "bad_key");
    assert_eq!(Reason::BadKey.message(Part::Query), key_a);
    assert_eq!(Reason::BadKey.message(Part::Lookup), key_b);
    // The order of `ALL` is the order of the table.
    assert_eq!(
        Reason::ALL.map(Reason::as_str),
        [
            "no_key_column",
            "duplicate_column",
            "no_match_column",
            "no_column",
            "bad_key",
            "duplicate_match",
            "unknown_match"
        ]
    );
    // A fault of A and a fault of B pick their sentence with `part`. The member `part` of the HTTP error is `lookup`.
    let f = fields(&["email"]);
    let a = frame(&[("user_id", "Decimal(10, 2)")], &[json!(["1.50"])]);
    let Err(fault @ LookupFault::Invalid { part, reason, .. }) = extract_keys(&a, &spec(&f, false), 10) else {
        panic!("expected a bad key");
    };
    assert_eq!((part, reason.message(part)), (Part::Query, key_a));
    assert_eq!(fault.http_part(), "lookup");
    assert_eq!(LookupFault::TooManyKeys { limit: 1 }.http_part(), "lookup");
    assert_eq!(LookupFault::TooLarge { size: 2, limit: 1 }.http_part(), "lookup");
    let b = frame(&[("user_id", "Decimal(10, 2)"), ("email", "String")], &[json!(["1.50", "x"])]);
    let keys = extract_keys(&a_small(), &spec(&f, false), 10).unwrap();
    let Err(LookupFault::Invalid { part, reason, row }) = join(a_small(), &keys, &b, &spec(&f, false), BIG) else {
        panic!("expected a bad match value");
    };
    assert_eq!((part, reason, row, reason.message(part)), (Part::Lookup, Reason::BadKey, Some(1), key_b));
}
