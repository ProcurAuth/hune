// SPDX-License-Identifier: MIT OR Apache-2.0
//! The filter of a Kafka query (7.42), without a broker: the part of the case KF04 that needs no server.
//!
//! Each test parses a filter from query text, so the vectors also read the grammar. A record has a key, a
//! value and headers as bytes. The names start with `kf04_`.

mod kafka_common;

use hune_core::kafka::{JsonDoc, KafkaHeader, KafkaRecord, filter_holds};
use kafka_common::messages;

fn record(key: Option<&[u8]>, value: Option<&[u8]>, headers: &[(&[u8], Option<&[u8]>)]) -> KafkaRecord {
    KafkaRecord {
        partition: 0,
        offset: 1,
        timestamp_ms: Some(1),
        key: key.map(<[u8]>::to_vec),
        value: value.map(<[u8]>::to_vec),
        headers: headers.iter().map(|(n, v)| KafkaHeader { name: n.to_vec(), value: v.map(<[u8]>::to_vec) }).collect(),
    }
}

/// Runs a filter on a record. `json` selects the mode `json` for the value, and the value is then decoded one
/// time as the builder does.
fn holds(filter: &str, json: bool, rec: &KafkaRecord) -> bool {
    let text = format!(
        r#"{{"messages":{{"topic":"orders","from":"earliest","until":"end","limit":10,"value":"{}","filter":{filter}}}}}"#,
        if json { "json" } else { "base64" }
    );
    let plan = messages(&text);
    let doc = match (json, &rec.value) {
        (true, Some(v)) => Some(JsonDoc::parse(v).expect("the test value is JSON")),
        _ => None,
    };
    filter_holds(plan.filter.as_ref().unwrap(), rec, doc.as_ref())
}

fn on_value(filter: &str, value: &str) -> bool {
    holds(filter, true, &record(None, Some(value.as_bytes()), &[]))
}

// ---- key and value: bytes ----

#[test]
fn kf04_bytes_eq_compares_exact_bytes() {
    for (op, operand, bytes, want) in [
        ("eq", "abc", Some(&b"abc"[..]), true),
        ("eq", "abc", Some(&b"abcd"[..]), false),
        ("eq", "abc", Some(&b"ABC"[..]), false),
        ("eq", "abc", Some(&b"ab"[..]), false),
        ("eq", "", Some(&b""[..]), true),
        ("eq", "", Some(&b"a"[..]), false),
        ("eq", "\u{e9}", Some("\u{e9}".as_bytes()), true),
        // No normalisation: e + combining acute is not the precomposed character.
        ("eq", "\u{e9}", Some("e\u{301}".as_bytes()), false),
        ("eq", "abc", None, false),
        ("eq", "", None, false),
        ("ne", "abc", Some(&b"abc"[..]), false),
        ("ne", "abc", Some(&b"abd"[..]), true),
        ("ne", "abc", None, true),
        ("ne", "", None, true),
        ("ne", "", Some(&b""[..]), false),
    ] {
        let f = format!(r#"{{"key":{{"{op}":"{operand}"}}}}"#);
        assert_eq!(holds(&f, false, &record(bytes, None, &[])), want, "key {op} {operand:?} on {bytes:?}");
        let f = format!(r#"{{"value":{{"{op}":"{operand}"}}}}"#);
        assert_eq!(holds(&f, false, &record(None, bytes, &[])), want, "value {op} {operand:?} on {bytes:?}");
    }
}

#[test]
fn kf04_bytes_match_bytes_that_are_not_utf8() {
    let rec = record(Some(&[0xff, 0x00, 0x61]), Some(&[0xc3, 0x28]), &[]);
    // The operand is text, so it cannot hold these bytes: eq is false, ne is true, and prefix finds the ASCII part.
    assert!(!holds(r#"{"key":{"eq":"a"}}"#, false, &rec));
    assert!(holds(r#"{"key":{"ne":"a"}}"#, false, &rec));
    assert!(holds(r#"{"key":{"contains":"a"}}"#, false, &rec));
    assert!(!holds(r#"{"key":{"prefix":"a"}}"#, false, &rec));
    assert!(holds(r#"{"value":{"exists":true}}"#, false, &rec));
    assert!(!holds(r#"{"value":{"prefix":"Ã"}}"#, false, &rec));
}

#[test]
fn kf04_bytes_in_holds_for_one_item() {
    let rec = |k: Option<&[u8]>| record(k, None, &[]);
    assert!(holds(r#"{"key":{"in":["a","b"]}}"#, false, &rec(Some(b"b"))));
    assert!(!holds(r#"{"key":{"in":["a","b"]}}"#, false, &rec(Some(b"c"))));
    assert!(!holds(r#"{"key":{"in":["a","b"]}}"#, false, &rec(None)));
    assert!(holds(r#"{"key":{"in":["", "b"]}}"#, false, &rec(Some(b""))));
    assert!(!holds(r#"{"key":{"in":["", "b"]}}"#, false, &rec(None)));
}

#[test]
fn kf04_in_with_no_item_holds_for_no_record() {
    // An empty list comes from the expansion of a variable with no value. Build the filter from T1 text.
    use hune_core::kafka::{BytesMatch, Filter, JsonMatch};
    let empty_bytes = Filter::Key(BytesMatch::In(Vec::new()));
    let empty_json = Filter::Field {
        pointer: hune_core::kafka::Pointer { text: "/a".into(), steps: vec!["a".into()] },
        matcher: JsonMatch::In(Vec::new()),
    };
    let doc = JsonDoc::parse(br#"{"a":null}"#).unwrap();
    for rec in [record(Some(b"k"), Some(b"{}"), &[]), record(None, None, &[]), record(Some(b""), None, &[])] {
        assert!(!filter_holds(&empty_bytes, &rec, Some(&doc)));
        assert!(!filter_holds(&empty_json, &rec, Some(&doc)));
        // `not` of it holds for each record.
        assert!(filter_holds(&Filter::Not(Box::new(empty_bytes.clone())), &rec, Some(&doc)));
    }
}

#[test]
fn kf04_bytes_prefix_and_contains() {
    for (op, operand, bytes, want) in [
        ("prefix", "eu-", Some(&b"eu-west"[..]), true),
        ("prefix", "eu-", Some(&b"EU-west"[..]), false),
        ("prefix", "eu-", Some(&b"eu"[..]), false),
        ("prefix", "eu-", Some(&b"xeu-"[..]), false),
        ("prefix", "a", Some(&b""[..]), false),
        ("prefix", "a", None, false),
        ("contains", "wes", Some(&b"eu-west"[..]), true),
        ("contains", "west", Some(&b"eu-west"[..]), true),
        ("contains", "eu-west!", Some(&b"eu-west"[..]), false),
        ("contains", "a", Some(&b""[..]), false),
        ("contains", "a", None, false),
        ("contains", "aab", Some(&b"aaaab"[..]), true),
        ("contains", "abab", Some(&b"abaabab"[..]), true),
    ] {
        let f = format!(r#"{{"key":{{"{op}":"{operand}"}}}}"#);
        assert_eq!(holds(&f, false, &record(bytes, None, &[])), want, "{op} {operand:?} on {bytes:?}");
        let f = format!(r#"{{"value":{{"{op}":"{operand}"}}}}"#);
        assert_eq!(holds(&f, false, &record(None, bytes, &[])), want, "value {op} {operand:?} on {bytes:?}");
    }
}

#[test]
fn kf04_contains_is_linear_on_a_hard_input() {
    // A quadratic search takes minutes on this input. The linear search takes milliseconds.
    let hay = vec![b'a'; 4_000_000];
    let rec = record(None, Some(&hay), &[]);
    let needle = format!("{}b", "a".repeat(2000));
    let f = format!(r#"{{"value":{{"contains":"{needle}"}}}}"#);
    let t = std::time::Instant::now();
    assert!(!holds(&f, false, &rec));
    assert!(t.elapsed().as_secs() < 5, "too slow: {:?}", t.elapsed());
}

#[test]
fn kf04_bytes_exists() {
    let with = record(Some(b""), Some(b""), &[]);
    let without = record(None, None, &[]);
    for part in ["key", "value"] {
        let t = format!(r#"{{"{part}":{{"exists":true}}}}"#);
        let f = format!(r#"{{"{part}":{{"exists":false}}}}"#);
        assert!(holds(&t, false, &with), "{part}: an empty one exists");
        assert!(!holds(&f, false, &with));
        assert!(!holds(&t, false, &without));
        assert!(holds(&f, false, &without));
    }
}

// ---- header ----

fn hdrs(h: &[(&[u8], Option<&[u8]>)]) -> KafkaRecord {
    record(None, None, h)
}

#[test]
fn kf04_header_matches_the_exact_name() {
    let rec = hdrs(&[(b"type", Some(b"order")), (b"trace", Some(&[0xff, 0x00]))]);
    assert!(holds(r#"{"header":{"name":"type","eq":"order"}}"#, false, &rec));
    assert!(!holds(r#"{"header":{"name":"Type","eq":"order"}}"#, false, &rec));
    assert!(!holds(r#"{"header":{"name":"typ","eq":"order"}}"#, false, &rec));
    assert!(!holds(r#"{"header":{"name":"type","eq":"orde"}}"#, false, &rec));
    assert!(holds(r#"{"header":{"name":"type","prefix":"ord"}}"#, false, &rec));
    assert!(holds(r#"{"header":{"name":"type","contains":"rd"}}"#, false, &rec));
    assert!(holds(r#"{"header":{"name":"type","in":["x","order"]}}"#, false, &rec));
    assert!(!holds(r#"{"header":{"name":"type","in":["x","y"]}}"#, false, &rec));
    assert!(holds(r#"{"header":{"name":"trace","exists":true}}"#, false, &rec));
}

#[test]
fn kf04_header_with_two_headers_of_one_name_holds_when_one_matches() {
    let rec = hdrs(&[(b"t", Some(b"a")), (b"x", Some(b"1")), (b"t", Some(b"b"))]);
    assert!(holds(r#"{"header":{"name":"t","eq":"a"}}"#, false, &rec));
    assert!(holds(r#"{"header":{"name":"t","eq":"b"}}"#, false, &rec));
    assert!(!holds(r#"{"header":{"name":"t","eq":"c"}}"#, false, &rec));
    assert!(holds(r#"{"header":{"name":"t","in":["z","b"]}}"#, false, &rec));
    // ne holds when no header of this name has the value: it is `not eq`.
    assert!(!holds(r#"{"header":{"name":"t","ne":"a"}}"#, false, &rec));
    assert!(!holds(r#"{"header":{"name":"t","ne":"b"}}"#, false, &rec));
    assert!(holds(r#"{"header":{"name":"t","ne":"c"}}"#, false, &rec));
}

#[test]
fn kf04_header_that_is_absent_or_has_no_value() {
    let none = hdrs(&[]);
    let nov = hdrs(&[(b"t", None)]);
    // No header of the name.
    assert!(!holds(r#"{"header":{"name":"t","eq":"a"}}"#, false, &none));
    assert!(holds(r#"{"header":{"name":"t","ne":"a"}}"#, false, &none));
    assert!(!holds(r#"{"header":{"name":"t","prefix":"a"}}"#, false, &none));
    assert!(!holds(r#"{"header":{"name":"t","in":["a"]}}"#, false, &none));
    assert!(!holds(r#"{"header":{"name":"t","exists":true}}"#, false, &none));
    assert!(holds(r#"{"header":{"name":"t","exists":false}}"#, false, &none));
    // A header with no value exists, and it matches no operand.
    assert!(holds(r#"{"header":{"name":"t","exists":true}}"#, false, &nov));
    assert!(!holds(r#"{"header":{"name":"t","exists":false}}"#, false, &nov));
    assert!(!holds(r#"{"header":{"name":"t","eq":""}}"#, false, &nov));
    assert!(holds(r#"{"header":{"name":"t","ne":""}}"#, false, &nov));
    assert!(!holds(r#"{"header":{"name":"t","in":[""]}}"#, false, &nov));
    // A header with an empty value matches the empty text.
    let empty = hdrs(&[(b"t", Some(b""))]);
    assert!(holds(r#"{"header":{"name":"t","eq":""}}"#, false, &empty));
    assert!(!holds(r#"{"header":{"name":"t","ne":""}}"#, false, &empty));
}

// ---- field: JSON ----

#[test]
fn kf04_field_eq_has_the_type_of_the_operand() {
    for (value, op_json, want) in [
        (r#"{"a":"x"}"#, r#""eq":"x""#, true),
        (r#"{"a":"x"}"#, r#""eq":"y""#, false),
        (r#"{"a":"1"}"#, r#""eq":1"#, false),
        (r#"{"a":1}"#, r#""eq":"1""#, false),
        (r#"{"a":1}"#, r#""eq":1"#, true),
        (r#"{"a":1.0}"#, r#""eq":1"#, true),
        (r#"{"a":1e0}"#, r#""eq":1"#, true),
        (r#"{"a":10}"#, r#""eq":1e1"#, true),
        (r#"{"a":-0}"#, r#""eq":0"#, true),
        (r#"{"a":1.5}"#, r#""eq":1.5"#, true),
        (r#"{"a":1.5}"#, r#""eq":1.50"#, true),
        // Two numbers compare as doubles: 2^53 and 2^53 + 1 are the same double.
        (r#"{"a":9007199254740993}"#, r#""eq":9007199254740992"#, true),
        (r#"{"a":true}"#, r#""eq":true"#, true),
        (r#"{"a":true}"#, r#""eq":false"#, false),
        (r#"{"a":true}"#, r#""eq":"true""#, false),
        (r#"{"a":"true"}"#, r#""eq":true"#, false),
        (r#"{"a":false}"#, r#""eq":0"#, false),
        (r#"{"a":null}"#, r#""eq":null"#, true),
        (r#"{"a":0}"#, r#""eq":null"#, false),
        (r#"{"a":""}"#, r#""eq":null"#, false),
        (r#"{"a":null}"#, r#""eq":"""#, false),
        (r#"{"b":1}"#, r#""eq":null"#, false),
        (r#"{"a":[1]}"#, r#""eq":1"#, false),
        (r#"{"a":{"b":1}}"#, r#""eq":1"#, false),
        (r#"{"a":"é"}"#, "\"eq\":\"\u{e9}\"", true),
        (r#"{"a":"😀"}"#, "\"eq\":\"\u{1f600}\"", true),
        (r#"{"a":"a\nb"}"#, r#""eq":"a\nb""#, true),
    ] {
        let f = format!(r#"{{"field":{{"path":"/a",{op_json}}}}}"#);
        assert_eq!(on_value(&f, value), want, "{value} {op_json}");
    }
}

#[test]
fn kf04_field_ne_is_not_eq() {
    for (value, operand, eq) in [
        (r#"{"a":"x"}"#, r#""x""#, true),
        (r#"{"a":"x"}"#, r#""y""#, false),
        (r#"{"a":1}"#, r#""1""#, false),
        (r#"{"a":null}"#, "null", true),
        (r#"{"b":1}"#, "null", false),
        (r#"{"b":1}"#, r#""x""#, false),
        (r#"{"a":[1]}"#, "1", false),
    ] {
        let e = format!(r#"{{"field":{{"path":"/a","eq":{operand}}}}}"#);
        let n = format!(r#"{{"field":{{"path":"/a","ne":{operand}}}}}"#);
        assert_eq!(on_value(&e, value), eq, "eq {value} {operand}");
        assert_eq!(on_value(&n, value), !eq, "ne {value} {operand}");
    }
}

#[test]
fn kf04_field_in_holds_for_one_item() {
    let f = r#"{"field":{"path":"/a","in":["x",2,true,null,1.5]}}"#;
    for (value, want) in [
        (r#"{"a":"x"}"#, true),
        (r#"{"a":2}"#, true),
        (r#"{"a":2.0}"#, true),
        (r#"{"a":true}"#, true),
        (r#"{"a":null}"#, true),
        (r#"{"a":1.5}"#, true),
        (r#"{"a":"2"}"#, false),
        (r#"{"a":false}"#, false),
        (r#"{"a":3}"#, false),
        (r#"{"b":null}"#, false),
        (r#"{"a":[2]}"#, false),
    ] {
        assert_eq!(on_value(f, value), want, "{value}");
    }
}

#[test]
fn kf04_field_prefix_and_contains_need_a_string() {
    for (value, op, operand, want) in [
        (r#"{"a":"error: disk"}"#, "prefix", "error", true),
        (r#"{"a":"error: disk"}"#, "prefix", "Error", false),
        (r#"{"a":"error: disk"}"#, "prefix", "disk", false),
        (r#"{"a":"error: disk"}"#, "contains", "disk", true),
        (r#"{"a":"error: disk"}"#, "contains", ": ", true),
        (r#"{"a":"error: disk"}"#, "contains", "full", false),
        (r#"{"a":"été"}"#, "contains", "t\u{e9}", true),
        (r#"{"a":12}"#, "prefix", "1", false),
        (r#"{"a":12}"#, "contains", "2", false),
        (r#"{"a":null}"#, "prefix", "n", false),
        (r#"{"a":true}"#, "contains", "t", false),
        (r#"{"a":["abc"]}"#, "contains", "abc", false),
        (r#"{"b":"abc"}"#, "prefix", "a", false),
    ] {
        let f = format!(r#"{{"field":{{"path":"/a","{op}":"{operand}"}}}}"#);
        assert_eq!(on_value(&f, value), want, "{value} {op} {operand}");
    }
}

#[test]
fn kf04_field_exists_counts_null() {
    let t = r#"{"field":{"path":"/a","exists":true}}"#;
    let f = r#"{"field":{"path":"/a","exists":false}}"#;
    for (value, exists) in [
        (r#"{"a":1}"#, true),
        (r#"{"a":null}"#, true),
        (r#"{"a":""}"#, true),
        (r#"{"a":[]}"#, true),
        (r#"{"a":{}}"#, true),
        (r#"{"b":1}"#, false),
        (r#"{}"#, false),
        (r#"[1]"#, false),
        (r#"5"#, false),
        (r#"null"#, false),
    ] {
        assert_eq!(on_value(t, value), exists, "{value}");
        assert_eq!(on_value(f, value), !exists, "{value}");
    }
}

#[test]
fn kf04_field_comparisons_are_for_numbers_only() {
    for (op, operand, value, want) in [
        ("gt", "5", r#"{"a":6}"#, true),
        ("gt", "5", r#"{"a":5}"#, false),
        ("gt", "5", r#"{"a":4.99}"#, false),
        ("gte", "5", r#"{"a":5}"#, true),
        ("gte", "5", r#"{"a":4}"#, false),
        ("lt", "5", r#"{"a":4}"#, true),
        ("lt", "5", r#"{"a":5}"#, false),
        ("lte", "5", r#"{"a":5.0}"#, true),
        ("lte", "5", r#"{"a":6}"#, false),
        ("gt", "-1.5", r#"{"a":-1}"#, true),
        ("lt", "0", r#"{"a":-0.0}"#, false),
        ("gte", "0", r#"{"a":-0.0}"#, true),
        ("gt", "1e2", r#"{"a":101}"#, true),
        ("gt", "5", r#"{"a":"6"}"#, false),
        ("lt", "5", r#"{"a":"4"}"#, false),
        ("gte", "5", r#"{"a":true}"#, false),
        ("lte", "5", r#"{"a":null}"#, false),
        ("gt", "5", r#"{"a":[6]}"#, false),
        ("gt", "5", r#"{"b":6}"#, false),
        ("lt", "5", r#"{"b":4}"#, false),
        // A literal above the range of a double is infinity: it is above each operand.
        ("gt", "5", r#"{"a":1e999}"#, true),
        ("lt", "5", r#"{"a":-1e999}"#, true),
        ("gt", "9007199254740992", r#"{"a":9007199254740993}"#, false),
    ] {
        let f = format!(r#"{{"field":{{"path":"/a","{op}":{operand}}}}}"#);
        assert_eq!(on_value(&f, value), want, "{value} {op} {operand}");
    }
}

#[test]
fn kf04_field_pointer_steps() {
    let doc = r#"{"a":{"b":[10,{"c":"deep"}]},"x/y":1,"m~n":2,"":3,"0":"zero","a":"second","k":[[1,2],[3]]}"#;
    for (path, operand, want) in [
        ("/a/b/0", "10", true),
        ("/a/b/1/c", r#""deep""#, true),
        ("/a/b/2", "10", false),
        ("/a/b/01", "10", false),
        ("/a/b/-", "10", false),
        ("/a/b/1/c/d", r#""deep""#, false),
        ("/x~1y", "1", true),
        ("/m~0n", "2", true),
        ("/", "3", true),
        ("/0", r#""zero""#, true),
        ("/k/0/1", "2", true),
        ("/k/1/0", "3", true),
        ("/k/1/1", "3", false),
        ("/nope", "1", false),
        ("/a/b/x", "10", false),
    ] {
        let f = format!(r#"{{"field":{{"path":"{path}","eq":{operand}}}}}"#);
        assert_eq!(on_value(&f, doc), want, "{path}");
    }
    // The first member with the name wins: "a" is the object, not the string.
    assert!(!on_value(r#"{"field":{"path":"/a","eq":"second"}}"#, doc));
    assert!(on_value(r#"{"field":{"path":"/a","exists":true}}"#, doc));
    assert!(on_value(r#"{"field":{"path":"/a/b/0","eq":10}}"#, doc));
}

#[test]
fn kf04_field_on_a_record_with_no_value() {
    let rec = record(Some(b"k"), None, &[]);
    assert!(!holds(r#"{"field":{"path":"/a","eq":"x"}}"#, true, &rec));
    assert!(holds(r#"{"field":{"path":"/a","ne":"x"}}"#, true, &rec));
    assert!(holds(r#"{"field":{"path":"/a","exists":false}}"#, true, &rec));
    assert!(!holds(r#"{"field":{"path":"/a","exists":true}}"#, true, &rec));
    assert!(!holds(r#"{"field":{"path":"/a","gt":1}}"#, true, &rec));
    assert!(!holds(r#"{"field":{"path":"/a","in":["x"]}}"#, true, &rec));
}

#[test]
fn kf04_the_value_of_a_json_record_is_a_scalar_or_a_document() {
    assert!(on_value(r#"{"value":{"eq":"42"}}"#, "42"));
    assert!(on_value(r#"{"value":{"eq":"\"x\""}}"#, "\"x\""));
    assert!(on_value(r#"{"value":{"prefix":"{"}}"#, r#"{"a":1}"#));
    // The bytes are the original bytes, with the blanks, not the compact text.
    assert!(on_value(r#"{"value":{"eq":"{ \"a\" : 1 }"}}"#, r#"{ "a" : 1 }"#));
    assert!(!on_value(r#"{"value":{"eq":"{\"a\":1}"}}"#, r#"{ "a" : 1 }"#));
}

// ---- logic ----

#[test]
fn kf04_logic_and_or_not() {
    let rec = record(Some(b"eu-1"), Some(br#"{"level":"error","n":5}"#), &[(b"type", Some(b"order"))]);
    let t = r#"{"key":{"prefix":"eu-"}}"#;
    let f = r#"{"key":{"prefix":"us-"}}"#;
    assert!(holds(&format!(r#"{{"and":[{t},{t}]}}"#), true, &rec));
    assert!(!holds(&format!(r#"{{"and":[{t},{f}]}}"#), true, &rec));
    assert!(holds(&format!(r#"{{"or":[{f},{t}]}}"#), true, &rec));
    assert!(!holds(&format!(r#"{{"or":[{f},{f}]}}"#), true, &rec));
    assert!(holds(&format!(r#"{{"not":{f}}}"#), true, &rec));
    assert!(!holds(&format!(r#"{{"not":{t}}}"#), true, &rec));
    assert!(holds(&format!(r#"{{"and":[{t}]}}"#), true, &rec));
    assert!(holds(&format!(r#"{{"or":[{t}]}}"#), true, &rec));
    // The example of 7.42: the key starts with eu- and the header type is not test.
    assert!(holds(
        r#"{"and":[{"key":{"prefix":"eu-"}},{"not":{"header":{"name":"type","eq":"test"}}}]}"#,
        true,
        &rec
    ));
    // A deep mix of the four sources.
    assert!(holds(
        r#"{"and":[{"or":[{"field":{"path":"/level","in":["warn","error"]}},{"key":{"eq":"x"}}]},{"field":{"path":"/n","gte":5}},{"not":{"or":[{"header":{"name":"type","eq":"test"}},{"value":{"exists":false}}]}}]}"#,
        true,
        &rec
    ));
    assert!(!holds(
        r#"{"and":[{"field":{"path":"/n","gt":5}},{"key":{"exists":true}}]}"#,
        true,
        &rec
    ));
    // `not` keeps the rule of a missing part: a missing key is not equal to anything.
    let nokey = record(None, Some(b"{}"), &[]);
    assert!(holds(r#"{"not":{"key":{"eq":"a"}}}"#, true, &nokey));
    assert!(!holds(r#"{"not":{"key":{"ne":"a"}}}"#, true, &nokey));
}
