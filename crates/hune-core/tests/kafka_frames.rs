// SPDX-License-Identifier: MIT OR Apache-2.0
//! The frames of a Kafka result (7.16f, 7.41, 7.43, 8c.7), without a broker. The names start with `kf07_`
//! (the frame types part of the case KF07).

mod kafka_common;

use hune_core::frame::{Frame, FrameStats, Kind};
use hune_core::kafka::frame::{base64_encode, headers_text, seconds_text};
use hune_core::kafka::{
    BuildFault, FrameCaps, KafkaHeader, KafkaRecord, LagCommit, LagEnd, LagGroup, LagInput, LagPlan, LagTopic,
    MessagesFrameBuilder, MessagesPlan, PartitionOffsets, lag_frame, offsets_frame,
};
use kafka_common::messages;

const BIG: FrameCaps = FrameCaps { max_rows: 1_000_000, max_result_bytes: 1 << 30 };

fn caps(rows: u64, bytes: u64) -> FrameCaps {
    FrameCaps { max_rows: rows, max_result_bytes: bytes }
}

fn rec(partition: i32, offset: i64, time: Option<i64>) -> KafkaRecord {
    KafkaRecord { partition, offset, timestamp_ms: time, key: None, value: None, headers: Vec::new() }
}

fn with_value(mut r: KafkaRecord, v: &[u8]) -> KafkaRecord {
    r.value = Some(v.to_vec());
    r
}

fn with_key(mut r: KafkaRecord, k: &[u8]) -> KafkaRecord {
    r.key = Some(k.to_vec());
    r
}

fn with_header(mut r: KafkaRecord, name: &[u8], value: Option<&[u8]>) -> KafkaRecord {
    r.headers.push(KafkaHeader { name: name.to_vec(), value: value.map(<[u8]>::to_vec) });
    r
}

/// A plan from the members that replace or add to the members of the base query.
fn plan(members: &str) -> MessagesPlan {
    let mut q: serde_json::Value =
        serde_json::from_str(r#"{"topic":"orders","from":"earliest","until":"end","limit":100,"value":"text"}"#)
            .unwrap();
    if !members.is_empty() {
        let extra: serde_json::Value = serde_json::from_str(&format!("{{{members}}}")).unwrap();
        for (k, v) in extra.as_object().unwrap() {
            q[k] = v.clone();
        }
    }
    messages(&serde_json::json!({ "messages": q }).to_string())
}

fn stats() -> FrameStats {
    FrameStats { elapsed_ms: 7, read_rows: Some(99), read_bytes: Some(99), result_bytes: Some(99) }
}

fn build(p: &MessagesPlan, c: FrameCaps, records: Vec<KafkaRecord>) -> Result<Frame, BuildFault> {
    let mut b = MessagesFrameBuilder::new(p, c);
    for r in records {
        b.push("orders", r)?;
    }
    b.finish("q1".to_owned(), stats())
}

fn ok(p: &MessagesPlan, records: Vec<KafkaRecord>) -> Frame {
    build(p, BIG, records).unwrap_or_else(|e| panic!("{e:?}"))
}

fn column(f: &Frame, name: &str) -> usize {
    f.columns.iter().position(|c| c.name == name).unwrap_or_else(|| panic!("no column {name}"))
}

/// The values of a column as the JSON of the frame writes them.
fn cells(f: &Frame, name: &str) -> Vec<String> {
    let v: serde_json::Value = serde_json::from_str(&f.to_json()).unwrap();
    v["values"][column(f, name)].as_array().unwrap().iter().map(|x| x.to_string()).collect()
}

fn types(f: &Frame) -> Vec<(String, String, Kind)> {
    f.columns.iter().map(|c| (c.name.clone(), c.type_text.clone(), c.kind)).collect()
}

fn decode_message(r: Result<Frame, BuildFault>) -> String {
    match r {
        Err(BuildFault::Decode { message }) => message,
        other => panic!("expected a decode fault, got {other:?}"),
    }
}

// ---- the types of 7.16f ----

#[test]
fn kf07_each_type_of_the_table() {
    let p = plan(
        r#""value":"json","key":"base64","fields":[
            {"name":"s","path":"/s","type":"text"},{"name":"n","path":"/n","type":"number"},
            {"name":"b","path":"/b","type":"bool"},{"name":"tm","path":"/tm","type":"time_ms"},
            {"name":"ts","path":"/ts","type":"time_s"},{"name":"j","path":"/j","type":"json"}]"#,
    );
    let r = with_header(
        with_key(
            with_value(
                rec(2, 9_223_372_036_854_775_807, Some(1_794_211_200_125)),
                br#" {"s":"x\u00e9","n":1.50,"b":true,"tm":1794211200125,"ts":1794211200,"j":{"z":[1, 2],"a":null}} "#,
            ),
            &[0xff, 0x00],
        ),
        b"type",
        Some(b"order"),
    );
    let f = ok(&p, vec![r]);
    assert_eq!(
        types(&f),
        [
            ("time", "timestamp", Kind::Time),
            ("partition", "int32", Kind::Number),
            ("offset", "int64", Kind::NumberText),
            ("value", "json", Kind::Text),
            ("key", "base64", Kind::Text),
            ("headers", "headers", Kind::Text),
            ("s", "text", Kind::Text),
            ("n", "double", Kind::Number),
            ("b", "bool", Kind::Bool),
            ("tm", "timestamp", Kind::Time),
            ("ts", "timestamp", Kind::Time),
            ("j", "json", Kind::Text),
        ]
        .map(|(a, b, c)| (a.to_owned(), b.to_owned(), c))
    );
    assert_eq!(cells(&f, "time"), ["1794211200.125"]);
    assert_eq!(cells(&f, "partition"), ["2"]);
    assert_eq!(cells(&f, "offset"), [r#""9223372036854775807""#]);
    assert_eq!(
        cells(&f, "value"),
        [
            r#""{\"s\":\"x\\u00e9\",\"n\":1.50,\"b\":true,\"tm\":1794211200125,\"ts\":1794211200,\"j\":{\"z\":[1,2],\"a\":null}}""#
        ]
    );
    assert_eq!(cells(&f, "key"), [r#""/wA=""#]);
    assert_eq!(cells(&f, "headers"), [r#""[[\"type\",\"order\"]]""#]);
    assert_eq!(cells(&f, "s"), ["\"x\u{e9}\""]);
    assert_eq!(cells(&f, "n"), ["1.5"]);
    assert_eq!(cells(&f, "b"), ["true"]);
    assert_eq!(cells(&f, "tm"), ["1794211200.125"]);
    assert_eq!(cells(&f, "ts"), ["1794211200"]);
    assert_eq!(cells(&f, "j"), [r#""{\"z\":[1,2],\"a\":null}""#]);
    assert_eq!(f.rows, 1);
}

#[test]
fn kf07_the_frame_json_of_one_row() {
    let p = plan(r#""columns":["time","offset","value","key"]"#);
    let f = ok(&p, vec![with_key(with_value(rec(0, 5, Some(1_794_211_200_100)), b"hello"), b"k")]);
    assert_eq!(
        f.to_json(),
        r#"{"query_id":"q1","columns":[{"name":"time","type":"timestamp","kind":"time"},{"name":"offset","type":"int64","kind":"number_text"},{"name":"value","type":"text","kind":"text"},{"name":"key","type":"text","kind":"text"}],"values":[[1794211200.1],["5"],["hello"],["k"]],"rows":1,"stats":{"elapsed_ms":7,"read_rows":null,"read_bytes":null,"result_bytes":93}}"#
    );
}

#[test]
fn kf07_stats_read_rows_and_read_bytes_are_null_and_result_bytes_is_the_count() {
    let p = plan(r#""columns":["partition"]"#);
    let f = ok(&p, vec![rec(0, 0, None), rec(1, 0, None), rec(10, 0, None)]);
    // The cells "0", "1" and "10" count 1 + 1, 1 + 1 and 2 + 1. Each row adds 64 bytes (8c.7).
    assert_eq!(f.stats.result_bytes, Some(7 + 3 * 64));
    assert_eq!(f.stats.read_rows, None);
    assert_eq!(f.stats.read_bytes, None);
    assert_eq!(f.stats.elapsed_ms, 7);
    assert_eq!(f.query_id, "q1");
    assert_eq!(f.etag, None);
}

#[test]
fn kf07_timestamp_text() {
    assert_eq!(seconds_text(1_794_211_200_125), "1794211200.125");
    assert_eq!(seconds_text(1_794_211_200_120), "1794211200.12");
    assert_eq!(seconds_text(1_794_211_200_100), "1794211200.1");
    assert_eq!(seconds_text(1_794_211_200_007), "1794211200.007");
    assert_eq!(seconds_text(1_794_211_200_000), "1794211200");
    assert_eq!(seconds_text(0), "0");
    assert_eq!(seconds_text(253_402_300_799_999), "253402300799.999");
    let p = plan(r#""columns":["time"]"#);
    let f = ok(&p, vec![rec(0, 0, Some(0)), rec(0, 1, Some(1)), rec(0, 2, Some(253_402_300_799_999))]);
    assert_eq!(cells(&f, "time"), ["0", "0.001", "253402300799.999"]);
}

#[test]
fn kf07_int64_is_a_text_of_digits_and_int32_a_number() {
    let p = plan(r#""columns":["partition","offset"]"#);
    let f = ok(&p, vec![rec(i32::MAX, 0, None), rec(0, i64::MAX, None), rec(7, 12, None)]);
    // No record has a time, so the order is by partition.
    assert_eq!(cells(&f, "partition"), ["0", "7", "2147483647"].map(str::to_owned));
    assert_eq!(cells(&f, "offset"), [r#""9223372036854775807""#, r#""12""#, r#""0""#].map(str::to_owned));
}

#[test]
fn kf07_base64_has_padding() {
    for (bytes, want) in [
        (&b""[..], ""),
        (b"f", "Zg=="),
        (b"fo", "Zm8="),
        (b"foo", "Zm9v"),
        (b"\xff\x00", "/wA="),
        (b"\xfb\xff", "+/8="),
    ] {
        assert_eq!(base64_encode(bytes), want);
    }
    let p = plan(r#""value":"base64","key":"base64","columns":["value","key"]"#);
    let f = ok(&p, vec![with_key(with_value(rec(0, 0, None), &[0xff, 0xfe, 0x00]), b"fo")]);
    assert_eq!(cells(&f, "value"), [r#""//4A""#]);
    assert_eq!(cells(&f, "key"), [r#""Zm8=""#]);
    assert_eq!(f.columns[0].type_text, "base64");
}

#[test]
fn kf07_a_record_with_no_key_or_no_value_gives_null() {
    for value in ["text", "json", "base64"] {
        let p = plan(&format!(r#""value":"{value}","columns":["value","key","time"]"#));
        let f = ok(&p, vec![rec(0, 0, None)]);
        assert_eq!(cells(&f, "value"), ["null"], "{value}");
        assert_eq!(cells(&f, "key"), ["null"]);
        assert_eq!(cells(&f, "time"), ["null"]);
    }
    // A timestamp of -1 is no time.
    let p = plan(r#""columns":["time"]"#);
    assert_eq!(cells(&ok(&p, vec![rec(0, 0, Some(-1))]), "time"), ["null"]);
    // An empty value is not null.
    let p = plan(r#""columns":["value"]"#);
    assert_eq!(cells(&ok(&p, vec![with_value(rec(0, 0, None), b"")]), "value"), ["\"\""]);
}

#[test]
fn kf07_the_headers_rule() {
    let r = with_header(with_header(rec(0, 0, None), b"type", Some(b"order")), b"trace", Some(&[0xff, 0x00]));
    // The example of 7.16f.
    assert_eq!(headers_text(&r).unwrap(), r#"[["type","order"],["trace",{"base64":"/wA="}]]"#);
    assert_eq!(headers_text(&rec(0, 0, None)).unwrap(), "[]");
    let none = with_header(rec(0, 0, None), b"t", None);
    assert_eq!(headers_text(&none).unwrap(), r#"[["t",null]]"#);
    let empty = with_header(rec(0, 0, None), b"t", Some(b""));
    assert_eq!(headers_text(&empty).unwrap(), r#"[["t",""]]"#);
    // The order of the record, and a repeated name.
    let two =
        with_header(with_header(with_header(rec(0, 0, None), b"b", Some(b"1")), b"a", Some(b"2")), b"b", Some(b"3"));
    assert_eq!(headers_text(&two).unwrap(), r#"[["b","1"],["a","2"],["b","3"]]"#);
    // Escapes.
    let esc = with_header(rec(0, 0, None), b"q\"\\", Some("a\nb\u{e9}".as_bytes()));
    assert_eq!(headers_text(&esc).unwrap(), "[[\"q\\\"\\\\\",\"a\\nb\u{e9}\"]]");
    // A name that is not valid UTF-8.
    assert!(headers_text(&with_header(rec(0, 0, None), &[0xff], Some(b"x"))).is_none());
    let p = plan(r#""columns":["headers"]"#);
    let f = ok(&p, vec![r]);
    assert_eq!(f.columns[0].type_text, "headers");
    assert_eq!(cells(&f, "headers"), [r#""[[\"type\",\"order\"],[\"trace\",{\"base64\":\"/wA=\"}]]""#]);
}

#[test]
fn kf07_the_compact_json_text_keeps_order_numbers_and_escapes() {
    let p = plan(r#""value":"json","columns":["value"],"fields":[{"name":"j","path":"/d","type":"json"}]"#);
    let text =
        " { \"b\" : [ 1 , 2.50 , 1E+2 , -0 ] , \"a\" : \"x\\u00e9\\/\\n\" , \"b\" : null , \"d\" : { \"k\" : [ ] } } ";
    let f = ok(&p, vec![with_value(rec(0, 0, None), text.as_bytes())]);
    let want = r#"{"b":[1,2.50,1E+2,-0],"a":"x\u00e9\/\n","b":null,"d":{"k":[]}}"#;
    assert_eq!(serde_json::from_str::<String>(&cells(&f, "value")[0]).unwrap(), want);
    assert_eq!(serde_json::from_str::<String>(&cells(&f, "j")[0]).unwrap(), r#"{"k":[]}"#);
}

#[test]
fn kf07_a_json_scalar_is_a_valid_value() {
    let p = plan(r#""value":"json","columns":["value"]"#);
    let f = ok(
        &p,
        vec![
            with_value(rec(0, 0, None), b" 42 "),
            with_value(rec(0, 1, None), b"\"s\""),
            with_value(rec(0, 2, None), b"null"),
        ],
    );
    assert_eq!(cells(&f, "value"), [r#""42""#, r#""\"s\"""#, r#""null""#]);
}

// ---- the fields ----

#[test]
fn kf07_a_field_gives_null_for_no_value_and_for_json_null() {
    let p = plan(
        r#""value":"json","columns":["partition"],"fields":[{"name":"a","path":"/a","type":"text"},{"name":"n","path":"/n","type":"number"},
        {"name":"j","path":"/j","type":"json"},{"name":"t","path":"/t","type":"time_ms"}]"#,
    );
    let f = ok(
        &p,
        vec![
            with_value(rec(0, 0, None), br#"{"a":null,"n":null,"j":null,"t":null}"#),
            with_value(rec(0, 1, None), b"{}"),
            rec(0, 2, None),
        ],
    );
    for c in ["a", "n", "j", "t"] {
        assert_eq!(cells(&f, c), ["null", "null", "null"], "{c}");
    }
}

#[test]
fn kf07_a_field_of_the_wrong_json_type_is_a_decode_fault() {
    for (ty, value) in [
        ("text", r#"{"a":1}"#),
        ("text", r#"{"a":true}"#),
        ("text", r#"{"a":[]}"#),
        ("number", r#"{"a":"1"}"#),
        ("number", r#"{"a":true}"#),
        ("number", r#"{"a":{}}"#),
        ("number", r#"{"a":1e999}"#),
        ("bool", r#"{"a":"true"}"#),
        ("bool", r#"{"a":1}"#),
        ("time_ms", r#"{"a":1.5}"#),
        ("time_ms", r#"{"a":1e3}"#),
        ("time_ms", r#"{"a":1000.0}"#),
        ("time_ms", r#"{"a":-1}"#),
        ("time_ms", r#"{"a":253402300800000}"#),
        ("time_ms", r#"{"a":"1"}"#),
        ("time_ms", r#"{"a":99999999999999999999}"#),
        ("time_s", r#"{"a":253402300800}"#),
        ("time_s", r#"{"a":-5}"#),
        ("time_s", r#"{"a":2.5}"#),
        ("time_s", r#"{"a":true}"#),
    ] {
        let p = plan(&format!(r#""value":"json","fields":[{{"name":"a","path":"/a","type":"{ty}"}}]"#));
        let r = build(&p, BIG, vec![with_value(rec(3, 42, None), value.as_bytes())]);
        let m = decode_message(r);
        assert!(m.contains("orders/3/42"), "{m}");
        assert!(m.contains("field a"), "{m}");
        assert!(m.contains(ty), "{m}");
    }
    // The message holds no byte of the record.
    for (ty, value) in
        [("number", r#"{"a":"s3cr3t-marker"}"#), ("text", r#"{"a":424242}"#), ("bool", r#"{"a":"s3cr3t-marker"}"#)]
    {
        let p = plan(&format!(r#""value":"json","fields":[{{"name":"a","path":"/a","type":"{ty}"}}]"#));
        let m = decode_message(build(&p, BIG, vec![with_value(rec(3, 42, None), value.as_bytes())]));
        assert!(!m.contains("s3cr3t") && !m.contains("424242"), "{m}");
    }
    // The limits of the two time types are valid.
    let p = plan(
        r#""value":"json","fields":[{"name":"m","path":"/m","type":"time_ms"},{"name":"s","path":"/s","type":"time_s"}]"#,
    );
    let f = ok(
        &p,
        vec![
            with_value(rec(0, 0, None), br#"{"m":0,"s":0}"#),
            with_value(rec(0, 1, None), br#"{"m":253402300799999,"s":253402300799}"#),
            with_value(rec(0, 2, None), br#"{"m":-0,"s":-0}"#),
        ],
    );
    assert_eq!(cells(&f, "m"), ["0", "253402300799.999", "0"].map(str::to_owned));
    assert_eq!(cells(&f, "s"), ["0", "253402300799", "0"].map(str::to_owned));
}

#[test]
fn kf07_field_numbers_are_doubles() {
    let p = plan(r#""value":"json","columns":["partition"],"fields":[{"name":"n","path":"/n","type":"number"}]"#);
    let f = ok(
        &p,
        vec![
            with_value(rec(0, 0, None), br#"{"n":1}"#),
            with_value(rec(0, 1, None), br#"{"n":-2.5}"#),
            with_value(rec(0, 2, None), br#"{"n":1e3}"#),
            with_value(rec(0, 3, None), br#"{"n":9007199254740993}"#),
            with_value(rec(0, 4, None), br#"{"n":0.1}"#),
        ],
    );
    assert_eq!(cells(&f, "n"), ["1.0", "-2.5", "1000.0", "9007199254740992.0", "0.1"].map(str::to_owned));
    assert_eq!(f.columns[1].kind, Kind::Number);
}

#[test]
fn kf07_a_field_pointer_finds_the_first_member() {
    let p = plan(
        r#""value":"json","columns":["partition"],"fields":[{"name":"a","path":"/a","type":"json"},{"name":"i","path":"/l/1","type":"number"}]"#,
    );
    let f = ok(&p, vec![with_value(rec(0, 0, None), br#"{"a":{"x":1},"a":2,"l":[5,6,7]}"#)]);
    assert_eq!(cells(&f, "a"), [r#""{\"x\":1}""#]);
    assert_eq!(cells(&f, "i"), ["6.0"]);
}

// ---- the decode faults ----

#[test]
fn kf07_text_that_is_not_utf8_is_a_decode_fault() {
    let p = plan(r#""columns":["value"]"#);
    let m = decode_message(build(&p, BIG, vec![with_value(rec(2, 1234, Some(1)), &[0x66, 0xff, 0xfe])]));
    assert!(m.contains("orders/2/1234"), "{m}");
    assert!(m.contains("value"), "{m}");
    assert!(m.contains("not valid UTF-8"), "{m}");
    assert!(m.contains("mode text") && m.contains("base64"), "{m}");
    assert!(!m.contains('\u{fffd}') && !m.contains("ff"), "{m}");
    let p = plan(r#""key":"text","columns":["key"]"#);
    let m = decode_message(build(&p, BIG, vec![with_key(rec(1, 9, None), &[0xc3, 0x28])]));
    assert!(m.contains("The key at orders/1/9"), "{m}");
    // The mode base64 takes any bytes.
    let p = plan(r#""key":"base64","value":"base64","columns":["key","value"]"#);
    ok(&p, vec![with_key(with_value(rec(1, 9, None), &[0xff]), &[0xc3, 0x28])]);
}

#[test]
fn kf07_text_that_is_not_in_a_column_is_not_decoded() {
    // Only a column that the frame has is decoded. The columns of the query decide it.
    let p = plan(r#""columns":["offset"]"#);
    ok(&p, vec![with_key(with_value(rec(0, 0, None), &[0xff]), &[0xff])]);
}

#[test]
fn kf07_a_decode_fault_holds_for_each_record_that_passes_the_filter() {
    // The fault does not depend on the heap: a row that the heap would drop still faults.
    let p = plan(r#""order":"newest_first","limit":1,"columns":["value"]"#);
    let mut b = MessagesFrameBuilder::new(&p, BIG);
    b.push("orders", with_value(rec(0, 2, Some(300)), b"ok")).unwrap();
    let r = b.push("orders", with_value(rec(0, 1, Some(100)), &[0xff]));
    assert!(matches!(r, Err(BuildFault::Decode { .. })), "{r:?}");
}

#[test]
fn kf07_json_that_is_not_valid_is_a_decode_fault() {
    let p = plan(r#""value":"json","columns":["partition"]"#);
    let nest = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
    for bad in [
        &b"{"[..],
        b"",
        b"{\"a\":1,}",
        b"[1 2]",
        b"01",
        b"\"\\ud800\"",
        b"\xef\xbb\xbf{}",
        b"{\"a\":\xff}",
        b"{} {}",
        b"'a'",
        b"NaN",
        nest(65).as_bytes(),
    ] {
        let m = decode_message(build(&p, BIG, vec![with_value(rec(0, 77, None), bad)]));
        assert!(m.contains("orders/0/77") && m.contains("not valid JSON") && m.contains("mode json"), "{m}");
    }
    // Depth 64 is valid.
    ok(&p, vec![with_value(rec(0, 0, None), nest(64).as_bytes())]);
}

#[test]
fn kf07_json_is_decoded_for_a_record_that_the_filter_drops() {
    let p = plan(r#""value":"json","filter":{"key":{"eq":"keep"}},"columns":["partition"]"#);
    let r = build(&p, BIG, vec![with_key(with_value(rec(0, 0, None), b"{broken"), b"drop")]);
    assert!(matches!(r, Err(BuildFault::Decode { .. })), "{r:?}");
    // A record with no value has nothing to decode.
    ok(&p, vec![with_key(rec(0, 0, None), b"drop")]);
}

#[test]
fn kf07_bad_response_for_a_header_name_and_a_time() {
    let p = plan(r#""columns":["headers"]"#);
    let bad_name = with_header(rec(0, 0, None), &[0xff, 0x41], Some(b"x"));
    assert!(matches!(build(&p, BIG, vec![bad_name.clone()]), Err(BuildFault::BadResponse { .. })));
    // No column `headers`: the name is not read.
    let p2 = plan(r#""columns":["offset"]"#);
    ok(&p2, vec![bad_name]);
    // A time below -1 or above 253402300799999 is a bad response, with each set of columns.
    for t in [-2, i64::MIN, 253_402_300_800_000, i64::MAX] {
        for cols in ["partition", "time"] {
            let p = plan(&format!(r#""columns":["{cols}"]"#));
            match build(&p, BIG, vec![rec(1, 5, Some(t))]) {
                Err(BuildFault::BadResponse { message }) => assert!(message.contains("orders/1/5"), "{message}"),
                other => panic!("{t}: {other:?}"),
            }
        }
    }
    ok(&plan(r#""columns":["time"]"#), vec![rec(1, 5, Some(-1)), rec(1, 6, Some(253_402_300_799_999))]);
}

// ---- the range in time ----

#[test]
fn kf07_from_time_and_until_time_drop_records() {
    let p = plan(r#""from":{"time":1000},"until":{"time":2000},"columns":["offset"]"#);
    let f = ok(
        &p,
        vec![
            rec(0, 0, Some(999)),
            rec(0, 1, Some(1000)),
            rec(0, 2, Some(1500)),
            rec(0, 3, Some(2000)),
            rec(0, 4, Some(2001)),
            rec(0, 5, None),
        ],
    );
    // A record with no time is older than each time: `from.time` drops it, `until.time` keeps it.
    assert_eq!(cells(&f, "offset"), [r#""1""#, r#""2""#, r#""3""#]);
    let p = plan(r#""from":{"time":1000},"columns":["offset"]"#);
    assert_eq!(
        f_offsets(&ok(
            &p,
            vec![rec(0, 0, Some(999)), rec(0, 1, Some(1000)), rec(0, 2, None), rec(0, 3, Some(1 << 40))]
        )),
        ["1", "3"]
    );
    let p = plan(r#""until":{"time":2000},"columns":["offset"]"#);
    assert_eq!(
        f_offsets(&ok(&p, vec![rec(0, 0, Some(2001)), rec(0, 1, Some(2000)), rec(0, 2, None), rec(0, 3, Some(0))])),
        ["2", "3", "1"]
    );
    // The forms of offset and earliest drop nothing.
    let p = plan(r#""from":{"offset":0},"until":{"offset":99},"columns":["offset"]"#);
    assert_eq!(f_offsets(&ok(&p, vec![rec(0, 0, Some(0)), rec(0, 1, None)])), ["1", "0"]);
}

fn f_offsets(f: &Frame) -> Vec<String> {
    cells(f, "offset").iter().map(|c| c.trim_matches('"').to_owned()).collect()
}

#[test]
fn kf07_a_time_fault_is_checked_before_the_time_drop() {
    let p = plan(r#""from":{"time":1000},"columns":["offset"]"#);
    assert!(matches!(build(&p, BIG, vec![rec(0, 0, Some(-5))]), Err(BuildFault::BadResponse { .. })));
}

// ---- the filter in the builder ----

#[test]
fn kf07_the_filter_drops_rows() {
    let p = plan(r#""filter":{"key":{"prefix":"eu-"}},"columns":["offset"]"#);
    let f = ok(
        &p,
        vec![
            with_key(rec(0, 0, Some(1)), b"eu-1"),
            with_key(rec(0, 1, Some(2)), b"us-1"),
            rec(0, 2, Some(3)),
            with_key(rec(0, 3, Some(4)), b"eu-2"),
        ],
    );
    assert_eq!(f_offsets(&f), ["0", "3"]);
    let p = plan(r#""value":"json","filter":{"field":{"path":"/n","gt":1}},"columns":["offset"]"#);
    let f = ok(
        &p,
        vec![
            with_value(rec(0, 0, Some(1)), br#"{"n":1}"#),
            with_value(rec(0, 1, Some(2)), br#"{"n":2}"#),
            with_value(rec(0, 2, Some(3)), b"{}"),
        ],
    );
    assert_eq!(f_offsets(&f), ["1"]);
}

// ---- the order and the heap ----

fn times(f: &Frame) -> Vec<String> {
    cells(f, "time")
}

#[test]
fn kf07_the_order_is_time_partition_offset() {
    let p = plan(r#""columns":["time","partition","offset"]"#);
    let records = vec![
        rec(1, 5, Some(200)),
        rec(0, 9, Some(200)),
        rec(0, 3, Some(200)),
        rec(2, 0, Some(100)),
        rec(0, 1, None),
        rec(1, 0, None),
        rec(0, 0, Some(300)),
    ];
    let f = ok(&p, records.clone());
    let order: Vec<String> = (0..f.rows)
        .map(|i| format!("{}/{}/{}", times(&f)[i], cells(&f, "partition")[i], cells(&f, "offset")[i].trim_matches('"')))
        .collect();
    assert_eq!(order, ["null/0/1", "null/1/0", "0.1/2/0", "0.2/0/3", "0.2/0/9", "0.2/1/5", "0.3/0/0"]);
    let p = plan(r#""order":"newest_first","columns":["time","partition","offset"]"#);
    let f = ok(&p, records);
    let order: Vec<String> = (0..f.rows)
        .map(|i| format!("{}/{}/{}", times(&f)[i], cells(&f, "partition")[i], cells(&f, "offset")[i].trim_matches('"')))
        .collect();
    assert_eq!(order, ["0.3/0/0", "0.2/1/5", "0.2/0/9", "0.2/0/3", "0.1/2/0", "null/1/0", "null/0/1"]);
}

#[test]
fn kf07_the_limit_keeps_the_first_rows_of_the_order() {
    let records: Vec<KafkaRecord> = (0..50).map(|i| rec((i % 3) as i32, i, Some(1000 - (i % 7) * 10))).collect();
    for order in ["oldest_first", "newest_first"] {
        let all = ok(&plan(&format!(r#""order":"{order}","columns":["partition","offset"]"#)), records.clone());
        for limit in [1usize, 2, 7, 49, 50, 51, 500] {
            let p = plan(&format!(r#""order":"{order}","limit":{limit},"columns":["partition","offset"]"#));
            // Any arrival order gives the same rows.
            let mut shuffled = records.clone();
            shuffled.reverse();
            shuffled.rotate_left(17);
            let f = ok(&p, shuffled);
            let n = limit.min(50);
            assert_eq!(f.rows, n, "{order} {limit}");
            assert_eq!(cells(&f, "offset"), cells(&all, "offset")[..n], "{order} {limit}");
            assert_eq!(cells(&f, "partition"), cells(&all, "partition")[..n], "{order} {limit}");
        }
    }
}

#[test]
fn kf07_a_frame_with_no_row_keeps_its_columns() {
    let p = plan(r#""columns":["offset","key"]"#);
    let f = ok(&p, Vec::new());
    assert_eq!(f.rows, 0);
    assert_eq!(f.columns.len(), 2);
    assert!(f.columns[0].is_empty());
    assert_eq!(f.stats.result_bytes, Some(0));
}

// ---- the caps ----

#[test]
fn kf07_rows_r_and_r_plus_1() {
    let p = plan(r#""limit":1000,"columns":["offset"]"#);
    let rows = |n: i64| (0..n).map(|i| rec(0, i, Some(i))).collect::<Vec<_>>();
    // R rows pass. The row number R + 1 is the fault at once, and it names the effective R.
    assert_eq!(build(&p, caps(3, 1 << 20), rows(3)).unwrap().rows, 3);
    assert_eq!(build(&p, caps(3, 1 << 20), rows(4)).unwrap_err(), BuildFault::Rows { effective: 3 });
    assert_eq!(build(&p, caps(3, 1 << 20), rows(500)).unwrap_err(), BuildFault::Rows { effective: 3 });
    // The fault comes at the push of the row R + 1, not at the end.
    let mut b = MessagesFrameBuilder::new(&p, caps(3, 1 << 20));
    for i in 0..3 {
        b.push("orders", rec(0, i, Some(i))).unwrap();
    }
    assert_eq!(b.push("orders", rec(0, 3, Some(3))), Err(BuildFault::Rows { effective: 3 }));
    // R = 0: the first row is the fault.
    assert_eq!(build(&p, caps(0, 1 << 20), rows(1)).unwrap_err(), BuildFault::Rows { effective: 0 });
    assert_eq!(build(&p, caps(0, 1 << 20), rows(0)).unwrap().rows, 0);
}

#[test]
fn kf07_a_limit_at_or_below_r_is_never_a_row_fault() {
    let rows = |n: i64| (0..n).map(|i| rec(0, i, Some(i))).collect::<Vec<_>>();
    for order in ["oldest_first", "newest_first"] {
        // limit = R: the heap holds R rows and drops the rest.
        let p = plan(&format!(r#""order":"{order}","limit":3,"columns":["offset"]"#));
        let f = build(&p, caps(3, 1 << 20), rows(500)).unwrap();
        assert_eq!(f.rows, 3);
        // limit = R + 1: the heap holds R + 1 rows, so the result would have more than R rows.
        let p = plan(&format!(r#""order":"{order}","limit":4,"columns":["offset"]"#));
        assert_eq!(build(&p, caps(3, 1 << 20), rows(4)).unwrap_err(), BuildFault::Rows { effective: 3 });
        assert_eq!(build(&p, caps(3, 1 << 20), rows(3)).unwrap().rows, 3);
        // limit above R and fewer matching records than R + 1: no fault.
        let p = plan(&format!(r#""order":"{order}","limit":900,"filter":{{"key":{{"eq":"k"}}}},"columns":["offset"]"#));
        let recs: Vec<KafkaRecord> =
            (0..100).map(|i| if i < 3 { with_key(rec(0, i, Some(i)), b"k") } else { rec(0, i, Some(i)) }).collect();
        assert_eq!(build(&p, caps(3, 1 << 20), recs).unwrap().rows, 3);
    }
}

#[test]
fn kf07_the_byte_count_is_exact() {
    // Each row adds 64 bytes to the text of its cells (8c.7).
    const ROW: u64 = 64;
    // Columns offset and value: the cell "5" is a text `"5"` (3 bytes) and the value `hello` is 7 bytes.
    let p = plan(r#""columns":["offset","value"]"#);
    let r = || with_value(rec(0, 5, None), b"hello");
    // Each cell counts its length plus 1: (3 + 1) + (7 + 1) = 12.
    assert_eq!(build(&p, caps(10, 12 + ROW), vec![r()]).unwrap().stats.result_bytes, Some(12 + ROW));
    assert_eq!(build(&p, caps(10, 11 + ROW), vec![r()]).unwrap_err(), BuildFault::ResultBytes);
    // Two rows.
    assert_eq!(
        build(&p, caps(10, 24 + 2 * ROW), vec![r(), with_value(rec(0, 6, None), b"hello")]).unwrap().stats.result_bytes,
        Some(24 + 2 * ROW)
    );
    assert_eq!(
        build(&p, caps(10, 23 + 2 * ROW), vec![r(), with_value(rec(0, 6, None), b"hello")]).unwrap_err(),
        BuildFault::ResultBytes
    );
    // A null counts 4 + 1.
    let p = plan(r#""columns":["key"]"#);
    assert_eq!(build(&p, caps(10, 5 + ROW), vec![rec(0, 0, None)]).unwrap().stats.result_bytes, Some(5 + ROW));
    assert_eq!(build(&p, caps(10, 4 + ROW), vec![rec(0, 0, None)]).unwrap_err(), BuildFault::ResultBytes);
    // The count uses the text of the frame: an escape counts its bytes, and a text of the type json is quoted.
    let p = plan(r#""value":"json","columns":["value"]"#);
    // The value `{"a":1}` is 7 bytes, as a JSON string 7 + 2 + 2 escapes = 11, plus 1.
    assert_eq!(
        build(&p, caps(10, 12 + ROW), vec![with_value(rec(0, 0, None), br#"{"a":1}"#)]).unwrap().stats.result_bytes,
        Some(12 + ROW)
    );
    assert_eq!(
        build(&p, caps(10, 11 + ROW), vec![with_value(rec(0, 0, None), br#"{"a":1}"#)]).unwrap_err(),
        BuildFault::ResultBytes
    );
    // The time counts its text of seconds, the int32 its digits, the int64 a quoted text.
    let p = plan(r#""columns":["time","partition","offset"]"#);
    // 1794211200.125 is 14 bytes, "12" is 2, "\"34\"" is 4: (14 + 1) + (2 + 1) + (4 + 1) = 23.
    let r = || rec(12, 34, Some(1_794_211_200_125));
    assert_eq!(build(&p, caps(10, 23 + ROW), vec![r()]).unwrap().stats.result_bytes, Some(23 + ROW));
    assert_eq!(build(&p, caps(10, 22 + ROW), vec![r()]).unwrap_err(), BuildFault::ResultBytes);
}

#[test]
fn l2_11_500000_one_column_rows_are_above_one_mebibyte_with_the_row_overhead() {
    // A row of one cell "0" counts 2 bytes of text: 500,000 rows are 1,000,000 bytes, below 1 MiB. A held
    // row costs about 72 bytes and its line, so the count adds 64 bytes for each row (8c.7).
    let p = plan(r#""limit":1000000,"columns":["partition"]"#);
    let caps = FrameCaps { max_rows: 1_000_000, max_result_bytes: 1 << 20 };
    let mut b = MessagesFrameBuilder::new(&p, caps);
    let mut fault = None;
    for i in 0..500_000i64 {
        if let Err(e) = b.push("orders", rec(0, i, Some(i))) {
            fault = Some((i, e));
            break;
        }
    }
    let (at, e) = fault.expect("a fault");
    assert_eq!(e, BuildFault::ResultBytes);
    // 1 MiB holds 15,887 rows of 66 bytes.
    assert_eq!(at, 15_887);
    assert!(b.rows() <= 15_888);
}

#[test]
fn kf07_the_byte_check_runs_after_each_row_that_the_heap_takes() {
    let p = plan(r#""columns":["partition"]"#);
    // A row of one cell "1" counts 1 + 1 and 64 more (8c.7): the cap of 133 holds two rows, not three.
    let mut b = MessagesFrameBuilder::new(&p, caps(100, 133));
    b.push("orders", rec(1, 0, Some(1))).unwrap();
    b.push("orders", rec(2, 0, Some(2))).unwrap();
    assert_eq!(b.bytes(), 132);
    assert_eq!(b.push("orders", rec(3, 0, Some(3))), Err(BuildFault::ResultBytes));
}

#[test]
fn kf07_an_evicted_row_gives_its_bytes_back() {
    // newest_first with limit 1: each newer row evicts the older one. The cap holds one row only.
    let p = plan(r#""order":"newest_first","limit":1,"columns":["value"]"#);
    // The count is (8 + 2) + 1 = 11 for a quoted text of 8 bytes, plus 64: the cap holds one row and not two.
    let mut b = MessagesFrameBuilder::new(&p, caps(100, 75));
    for i in 0..50i64 {
        b.push("orders", with_value(rec(0, i, Some(i)), b"12345678")).unwrap();
        assert_eq!(b.bytes(), 75, "{i}");
        assert_eq!(b.rows(), 1);
    }
    // A text of 9 bytes counts 12 plus 64: above the cap of 75.
    let mut b = MessagesFrameBuilder::new(&p, caps(100, 75));
    assert_eq!(b.push("orders", with_value(rec(0, 0, Some(0)), b"123456789")), Err(BuildFault::ResultBytes));
    // A row that the heap does not take adds nothing and gives no fault, also when it is large.
    let mut b = MessagesFrameBuilder::new(&p, caps(100, 100));
    b.push("orders", with_value(rec(0, 1, Some(500)), b"x")).unwrap();
    let before = b.bytes();
    b.push("orders", with_value(rec(0, 2, Some(100)), &[b'y'; 5000])).unwrap();
    assert_eq!(b.bytes(), before);
    // A larger row that the heap takes and that goes over the cap is a fault.
    assert_eq!(b.push("orders", with_value(rec(0, 3, Some(900)), &[b'y'; 5000])), Err(BuildFault::ResultBytes));
}

#[test]
fn kf07_the_row_fault_comes_before_the_byte_fault() {
    let p = plan(r#""columns":["partition"]"#);
    let mut b = MessagesFrameBuilder::new(&p, caps(1, 0));
    b.push("orders", rec(1, 0, Some(1))).unwrap_err();
    let mut b = MessagesFrameBuilder::new(&p, caps(1, 200));
    b.push("orders", rec(1, 0, Some(1))).unwrap();
    assert_eq!(b.push("orders", rec(2, 0, Some(2))), Err(BuildFault::Rows { effective: 1 }));
}

// ---- the query offsets ----

#[test]
fn kf07_offsets_frame() {
    let rows = [
        PartitionOffsets { partition: 2, start: 5, end: 105 },
        PartitionOffsets { partition: 0, start: 0, end: 0 },
        PartitionOffsets { partition: 1, start: 10, end: 3_000_000_000 },
    ];
    let f = offsets_frame(&rows, BIG, "q2".into(), stats()).unwrap();
    assert_eq!(
        types(&f),
        [
            ("partition", "int32", Kind::Number),
            ("start", "int64", Kind::NumberText),
            ("end", "int64", Kind::NumberText),
            ("count", "int64", Kind::NumberText)
        ]
        .map(|(a, b, c)| (a.to_owned(), b.to_owned(), c))
    );
    assert_eq!(cells(&f, "partition"), ["0", "1", "2"]);
    assert_eq!(cells(&f, "start"), [r#""0""#, r#""10""#, r#""5""#]);
    assert_eq!(cells(&f, "end"), [r#""0""#, r#""3000000000""#, r#""105""#]);
    assert_eq!(cells(&f, "count"), [r#""0""#, r#""2999999990""#, r#""100""#]);
    assert_eq!(f.rows, 3);
    assert_eq!(f.query_id, "q2");
    assert_eq!(f.stats.read_rows, None);
    // The rows count 14, 33 and 18 bytes: each cell is its text plus 1.
    assert_eq!(f.stats.result_bytes, Some(65));
    // The count of a partition whose end is below its start is negative: the server does not change it.
    let f = offsets_frame(&[PartitionOffsets { partition: 0, start: 9, end: 4 }], BIG, "q".into(), stats()).unwrap();
    assert_eq!(cells(&f, "count"), [r#""-5""#]);
    // The extreme values do not overflow.
    let f =
        offsets_frame(&[PartitionOffsets { partition: 0, start: i64::MIN, end: i64::MAX }], BIG, "q".into(), stats())
            .unwrap();
    assert_eq!(cells(&f, "count"), [r#""18446744073709551615""#]);
    // No partition: no row.
    assert_eq!(offsets_frame(&[], BIG, "q".into(), stats()).unwrap().rows, 0);
}

#[test]
fn kf07_offsets_caps() {
    let rows: Vec<PartitionOffsets> = (0..4).map(|p| PartitionOffsets { partition: p, start: 0, end: 1 }).collect();
    assert_eq!(offsets_frame(&rows, caps(4, 1 << 20), "q".into(), stats()).unwrap().rows, 4);
    assert_eq!(
        offsets_frame(&rows, caps(3, 1 << 20), "q".into(), stats()).unwrap_err(),
        BuildFault::Rows { effective: 3 }
    );
    // A row: "0" (1) + "\"0\"" (3) + "\"1\"" (3) + "\"1\"" (3) + 4 = 14.
    assert!(offsets_frame(&rows[..1], caps(4, 14), "q".into(), stats()).is_ok());
    assert_eq!(offsets_frame(&rows[..1], caps(4, 13), "q".into(), stats()).unwrap_err(), BuildFault::ResultBytes);
}

// ---- the query lag ----

fn lag_plan(by: &str) -> LagPlan {
    let text = format!(r#"{{"lag":{{"groups":["billing","shipping"],"topics":["orders","refunds"],"by":"{by}"}}}}"#);
    match kafka_common::run_plain(&text).unwrap().body {
        hune_core::kafka::PlanBody::Lag(l) => l,
        other => panic!("{other:?}"),
    }
}

fn lag_input() -> LagInput {
    let ends =
        |v: &[(i32, i64)]| v.iter().map(|(partition, end)| LagEnd { partition: *partition, end: *end }).collect();
    let commit = |t: &str, p: i32, o: Option<i64>| LagCommit { topic: t.to_owned(), partition: p, offset: o };
    LagInput {
        topics: vec![
            LagTopic { topic: "refunds".into(), ends: ends(&[(1, 50), (0, 40)]) },
            LagTopic { topic: "orders".into(), ends: ends(&[(2, 300), (0, 100), (1, 200)]) },
        ],
        groups: vec![
            LagGroup {
                group: "shipping".into(),
                commits: vec![
                    commit("orders", 0, Some(100)),
                    commit("orders", 1, Some(250)),
                    commit("orders", 2, None),
                    commit("refunds", 0, Some(0)),
                ],
            },
            LagGroup {
                group: "billing".into(),
                commits: vec![
                    commit("orders", 0, Some(60)),
                    commit("orders", 1, Some(200)),
                    commit("orders", 2, Some(0)),
                    commit("refunds", 0, Some(40)),
                    commit("refunds", 1, Some(10)),
                ],
            },
        ],
    }
}

fn rows_text(f: &Frame) -> Vec<Vec<String>> {
    let v: Vec<Vec<String>> = f.columns.iter().map(|c| cells(f, &c.name)).collect();
    (0..f.rows).map(|i| v.iter().map(|c| c[i].trim_matches('"').to_owned()).collect()).collect()
}

#[test]
fn kf07_lag_by_partition() {
    let f = lag_frame(&lag_plan("partition"), &lag_input(), BIG, "q".into(), stats()).unwrap();
    assert_eq!(
        types(&f),
        [
            ("group", "text", Kind::Text),
            ("topic", "text", Kind::Text),
            ("partition", "int32", Kind::Number),
            ("committed", "int64", Kind::NumberText),
            ("end", "int64", Kind::NumberText),
            ("lag", "int64", Kind::NumberText)
        ]
        .map(|(a, b, c)| (a.to_owned(), b.to_owned(), c))
    );
    // The order is groups, then topics, then the partition. A negative lag stays negative, and a partition with
    // no commit has null in the committed offset and in the lag.
    let want: Vec<Vec<&str>> = vec![
        vec!["billing", "orders", "0", "60", "100", "40"],
        vec!["billing", "orders", "1", "200", "200", "0"],
        vec!["billing", "orders", "2", "0", "300", "300"],
        vec!["billing", "refunds", "0", "40", "40", "0"],
        vec!["billing", "refunds", "1", "10", "50", "40"],
        vec!["shipping", "orders", "0", "100", "100", "0"],
        vec!["shipping", "orders", "1", "250", "200", "-50"],
        vec!["shipping", "orders", "2", "null", "300", "null"],
        vec!["shipping", "refunds", "0", "0", "40", "40"],
        vec!["shipping", "refunds", "1", "null", "50", "null"],
    ];
    assert_eq!(rows_text(&f), want);
    assert_eq!(f.rows, 10);
}

#[test]
fn kf07_lag_by_topic() {
    let f = lag_frame(&lag_plan("topic"), &lag_input(), BIG, "q".into(), stats()).unwrap();
    assert_eq!(
        types(&f),
        [
            ("group", "text", Kind::Text),
            ("topic", "text", Kind::Text),
            ("lag", "int64", Kind::NumberText),
            ("partitions", "int32", Kind::Number),
            ("uncommitted", "int32", Kind::Number)
        ]
        .map(|(a, b, c)| (a.to_owned(), b.to_owned(), c))
    );
    // The sum of the lag counts the partitions that have a commit. A negative lag is in the sum.
    let want: Vec<Vec<&str>> = vec![
        vec!["billing", "orders", "340", "3", "0"],
        vec!["billing", "refunds", "40", "2", "0"],
        vec!["shipping", "orders", "-50", "3", "1"],
        vec!["shipping", "refunds", "40", "2", "1"],
    ];
    assert_eq!(rows_text(&f), want);
}

#[test]
fn kf07_lag_by_group() {
    let f = lag_frame(&lag_plan("group"), &lag_input(), BIG, "q".into(), stats()).unwrap();
    assert_eq!(
        types(&f),
        [
            ("group", "text", Kind::Text),
            ("lag", "int64", Kind::NumberText),
            ("partitions", "int32", Kind::Number),
            ("uncommitted", "int32", Kind::Number)
        ]
        .map(|(a, b, c)| (a.to_owned(), b.to_owned(), c))
    );
    let want: Vec<Vec<&str>> = vec![vec!["billing", "380", "5", "0"], vec!["shipping", "-10", "5", "2"]];
    assert_eq!(rows_text(&f), want);
    // The value column of a lag frame of one row is `lag`: a stat panel reads it.
    let one = LagPlan {
        groups: vec!["billing".into()],
        topics: vec!["orders".into(), "refunds".into()],
        by: hune_core::kafka::LagBy::Group,
    };
    let f = lag_frame(&one, &lag_input(), BIG, "q".into(), stats()).unwrap();
    assert_eq!(f.rows, 1);
    assert_eq!(cells(&f, "lag"), [r#""380""#]);
}

#[test]
fn kf07_lag_for_a_group_that_does_not_exist() {
    let mut input = lag_input();
    input.groups.clear();
    let f = lag_frame(&lag_plan("partition"), &input, BIG, "q".into(), stats()).unwrap();
    assert_eq!(f.rows, 10);
    assert!(cells(&f, "committed").iter().all(|c| c == "null"));
    assert!(cells(&f, "lag").iter().all(|c| c == "null"));
    let f = lag_frame(&lag_plan("topic"), &input, BIG, "q".into(), stats()).unwrap();
    let want: Vec<Vec<&str>> = vec![
        vec!["billing", "orders", "0", "3", "3"],
        vec!["billing", "refunds", "0", "2", "2"],
        vec!["shipping", "orders", "0", "3", "3"],
        vec!["shipping", "refunds", "0", "2", "2"],
    ];
    assert_eq!(rows_text(&f), want);
    let f = lag_frame(&lag_plan("group"), &input, BIG, "q".into(), stats()).unwrap();
    let want: Vec<Vec<&str>> = vec![vec!["billing", "0", "5", "5"], vec!["shipping", "0", "5", "5"]];
    assert_eq!(rows_text(&f), want);
}

#[test]
fn kf07_lag_with_a_topic_that_has_no_partition() {
    let mut input = lag_input();
    input.topics[1].ends.clear();
    let f = lag_frame(&lag_plan("topic"), &input, BIG, "q".into(), stats()).unwrap();
    assert!(rows_text(&f).contains(&["billing", "orders", "0", "0", "0"].map(str::to_owned).to_vec()));
    let f = lag_frame(&lag_plan("partition"), &input, BIG, "q".into(), stats()).unwrap();
    assert_eq!(f.rows, 4);
}

#[test]
fn kf07_lag_caps() {
    let by_partition = lag_plan("partition");
    assert_eq!(lag_frame(&by_partition, &lag_input(), caps(10, 1 << 20), "q".into(), stats()).unwrap().rows, 10);
    assert_eq!(
        lag_frame(&by_partition, &lag_input(), caps(9, 1 << 20), "q".into(), stats()).unwrap_err(),
        BuildFault::Rows { effective: 9 }
    );
    assert_eq!(lag_frame(&lag_plan("group"), &lag_input(), caps(2, 1 << 20), "q".into(), stats()).unwrap().rows, 2);
    assert_eq!(
        lag_frame(&lag_plan("group"), &lag_input(), caps(1, 1 << 20), "q".into(), stats()).unwrap_err(),
        BuildFault::Rows { effective: 1 }
    );
    // One row by group: ("billing" 9) + ("380" as a quoted text 5) + ("5" 1) + ("0" 1) + 4 = 20.
    let one = LagPlan {
        groups: vec!["billing".into()],
        topics: vec!["orders".into(), "refunds".into()],
        by: hune_core::kafka::LagBy::Group,
    };
    assert!(lag_frame(&one, &lag_input(), caps(5, 20), "q".into(), stats()).is_ok());
    assert_eq!(lag_frame(&one, &lag_input(), caps(5, 19), "q".into(), stats()).unwrap_err(), BuildFault::ResultBytes);
}
