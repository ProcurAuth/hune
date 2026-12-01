// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests of the frame of 7.67 and of the rule of 7.68.

use super::*;
use hune_core::frame::Frame;

fn col(name: &str, type_code: u8, charset: u16, flags: u16, length: u32) -> Column {
    Column { name: name.to_owned(), charset, length, type_code, flags, decimals: 0 }
}

fn caps(rows: u64, bytes: u64) -> Caps {
    Caps { max_rows: rows, max_bytes: bytes }
}

fn dt(year: u16, month: u8, day: u8, hour: u8, minute: u8, second: u8, micro: u32) -> DateTime {
    DateTime { year, month, day, hour, minute, second, micro }
}

fn frame_of(columns: &[Column], rows: &[Vec<Value<'_>>]) -> Frame {
    let types = classify(columns).expect("supported");
    let mut b = MyFrameBuilder::new(types, caps(1000, 1 << 20)).expect("builder");
    for r in rows {
        b.push_row(r).expect("row");
    }
    b.finish("q".to_owned(), 1)
}

#[test]
fn each_type_of_7_67_gives_its_kind_and_value() {
    let columns = vec![
        col("i", ty::LONG, 63, colflag::UNSIGNED, 10),
        col("y", ty::YEAR, 63, colflag::UNSIGNED, 4),
        col("b", ty::LONGLONG, 63, colflag::UNSIGNED, 20),
        col("f", ty::FLOAT, 63, 0, 12),
        col("d", ty::NEWDECIMAL, 63, 0, 40),
        col("bit1", ty::BIT, 63, colflag::UNSIGNED, 1),
        col("bit64", ty::BIT, 63, colflag::UNSIGNED, 64),
        col("dt", ty::DATETIME, 63, 0, 26),
        col("day", ty::DATE, 63, 0, 10),
        col("t", ty::TIME, 63, 0, 17),
        col("s", ty::VAR_STRING, 45, 0, 40),
        col("e", ty::STRING, 224, colflag::ENUM, 4),
        col("j", ty::JSON, 63, 0, 0),
        col("n", ty::NULL, 63, 0, 0),
    ];
    let row = vec![
        Value::UInt(4_294_967_295),
        Value::Year(2026),
        Value::UInt(18_446_744_073_709_551_615),
        Value::Float(0.1),
        Value::Bytes(b"12.500000000"),
        Value::Bytes(&[1]),
        Value::Bytes(&[0xff; 8]),
        Value::DateTime(dt(2026, 11, 9, 8, 0, 0, 125_000)),
        Value::Date(dt(2026, 11, 9, 0, 0, 0, 0)),
        Value::Time(Time { negative: true, days: 34, hour: 22, minute: 59, second: 59, micro: 500_000 }),
        Value::Bytes("é \"q\"".as_bytes()),
        Value::Bytes(b"red"),
        Value::Bytes(b"{\"a\":1}"),
        Value::Null,
    ];
    let f = frame_of(&columns, &[row]);
    let kinds: Vec<Kind> = f.columns.iter().map(|c| c.kind).collect();
    assert_eq!(
        kinds,
        [
            Kind::Number,
            Kind::Number,
            Kind::NumberText,
            Kind::Number,
            Kind::NumberText,
            Kind::Number,
            Kind::NumberText,
            Kind::Time,
            Kind::Time,
            Kind::Text,
            Kind::Text,
            Kind::Text,
            Kind::Text,
            Kind::Null
        ]
    );
    let names: Vec<&str> = f.columns.iter().map(|c| c.type_text.as_str()).collect();
    assert_eq!(
        names,
        [
            "int unsigned",
            "year",
            "bigint unsigned",
            "float",
            "decimal",
            "bit",
            "bit",
            "datetime",
            "date",
            "time",
            "varchar",
            "enum",
            "json",
            "null"
        ]
    );
    let json = f.to_json();
    for want in [
        "[4294967295]",
        "[2026]",
        "[\"18446744073709551615\"]",
        "[0.1]",
        "[\"12.500000000\"]",
        "[1]",
        "[\"18446744073709551615\"]",
        "[1794211200.125]",
        "[1794182400]",
        "[\"-838:59:59.5\"]",
        "[\"é \\\"q\\\"\"]",
        "[\"red\"]",
        "[\"{\\\"a\\\":1}\"]",
        "[null]",
    ] {
        assert!(json.contains(want), "{want} not in {json}");
    }
}

#[test]
fn the_refused_types_are_named_before_the_run() {
    for (c, name) in [
        (col("x", ty::VAR_STRING, CHARSET_BINARY, 0, 4), "varbinary"),
        (col("x", ty::STRING, CHARSET_BINARY, 0, 4), "binary"),
        (col("x", ty::BLOB, CHARSET_BINARY, 0, 4), "blob"),
        (col("x", ty::GEOMETRY, CHARSET_BINARY, 0, 4), "geometry"),
        (col("x", ty::VECTOR, CHARSET_BINARY, 0, 4), "vector"),
        (col("x", 200, 45, 0, 4), "type 200"),
    ] {
        assert_eq!(classify_column(&c), Err(Unsupported { column: "x".to_owned(), type_name: name.to_owned() }));
    }
    // A text column of MariaDB JSON (a BLOB with a text charset) is a text.
    assert_eq!(classify_column(&col("j", ty::BLOB, 224, 0, 4)).map(|t| t.class), Ok(Class::Text));
}

#[test]
fn a_zero_date_gives_null() {
    let columns = vec![col("d", ty::DATE, 63, 0, 10), col("t", ty::DATETIME, 63, 0, 19)];
    let f =
        frame_of(&columns, &[vec![Value::Date(dt(0, 0, 0, 0, 0, 0, 0)), Value::DateTime(dt(2024, 0, 15, 0, 0, 0, 0))]]);
    assert!(f.to_json().contains("\"values\":[[null],[null]]"), "{}", f.to_json());
}

#[test]
fn the_row_cap_is_exact_and_the_byte_cap_counts_each_value() {
    let types = classify(&[col("i", ty::LONG, 63, 0, 10)]).expect("ok");
    let mut b = MyFrameBuilder::new(types.clone(), caps(2, 1 << 20)).expect("b");
    b.push_row(&[Value::Int(1)]).expect("1");
    b.push_row(&[Value::Int(2)]).expect("2");
    assert_eq!(b.push_row(&[Value::Int(3)]), Err(Fault::Rows));
    // "12" plus 1 is 3 bytes: a cap of 5 takes one row, not two.
    let mut b = MyFrameBuilder::new(types, caps(10, 5)).expect("b");
    b.push_row(&[Value::Int(12)]).expect("1");
    assert_eq!(b.bytes(), 3);
    assert_eq!(b.push_row(&[Value::Int(12)]), Err(Fault::Bytes));
}

#[test]
fn a_value_that_does_not_fit_is_a_bad_response_with_no_value_in_the_message() {
    let types = classify(&[col("s", ty::VAR_STRING, 45, 0, 4), col("d", ty::NEWDECIMAL, 63, 0, 4)]).expect("ok");
    let mut b = MyFrameBuilder::new(types, caps(10, 1 << 20)).expect("b");
    let e = b.push_row(&[Value::Bytes(&[0xff, 0xfe]), Value::Bytes(b"1")]).expect_err("bad utf8");
    assert!(matches!(&e, Fault::BadResponse(m) if !m.contains("\u{fffd}")));
    let e = b.push_row(&[Value::Bytes(b"ok"), Value::Bytes(b"1e5")]).expect_err("bad decimal");
    assert!(matches!(e, Fault::BadResponse(_)));
    let e = b.push_row(&[Value::Int(1), Value::Bytes(b"1")]).expect_err("wrong variant");
    assert!(matches!(e, Fault::BadResponse(_)));
}

#[test]
fn the_time_rule_takes_time_and_time_sec() {
    for name in ["time", "time_sec"] {
        let mut f =
            frame_of(&[col(name, ty::LONGLONG, 63, 0, 20)], &[vec![Value::Int(1_794_211_200)], vec![Value::Null]]);
        assert!(apply_time_series_rule(&mut f), "{name}");
        assert_eq!(f.columns[0].kind, Kind::Time);
    }
    let mut f = frame_of(&[col("Time", ty::LONGLONG, 63, 0, 20)], &[vec![Value::Int(1)]]);
    assert!(!apply_time_series_rule(&mut f));
    let mut f = frame_of(&[col("time", ty::NEWDECIMAL, 63, 0, 20)], &[vec![Value::Bytes(b"1794211200.123")]]);
    assert!(apply_time_series_rule(&mut f));
    let mut f = frame_of(&[col("time", ty::NEWDECIMAL, 63, 0, 20)], &[vec![Value::Bytes(b"1.1234567891")]]);
    assert!(!apply_time_series_rule(&mut f));
}

#[test]
fn the_json_length_of_a_text_equals_the_written_length() {
    for s in ["", "a", "é \"q\" \\ \n\r\t", "\u{1}\u{1f}\u{7f}", "日本語 ✓", "\u{2028}\u{a0}"] {
        let mut out = String::new();
        hune_core::frame::write_json_string(&mut out, s);
        assert_eq!(json_string_len(s), out.len() as u64, "{s:?}");
    }
}

#[test]
fn a_text_above_the_byte_cap_fails_before_its_json_text_is_written() {
    let columns = vec![col("t", ty::VAR_STRING, 45, 0, 40)];
    let types = classify(&columns).expect("supported");
    let mut b = MyFrameBuilder::new(types, caps(10, 100)).expect("builder");
    let text = "\u{1}".repeat(20);
    // The JSON text has 122 bytes: the count passes the cap of 100 before any write.
    assert_eq!(b.push_row(&[Value::Bytes(text.as_bytes())]), Err(Fault::Bytes));
    let mut b = MyFrameBuilder::new(classify(&columns).expect("supported"), caps(10, 100)).expect("builder");
    let text = "\u{1}".repeat(15);
    assert_eq!(b.push_row(&[Value::Bytes(text.as_bytes())]), Ok(()));
    assert_eq!(b.bytes(), 93);
}
