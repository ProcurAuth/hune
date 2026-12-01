// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests of the codec: the byte vectors of the measures M1 and M3, the NULL bitmap, the 16 MiB join, the
//! cap, the sequence id, the request for a file and the ERR packet.

use super::*;

#[path = "wire_vectors.rs"]
mod vectors;

use vectors::{HELLOS, VECTORS};

fn unhex(s: &str) -> Vec<u8> {
    assert!(s.len().is_multiple_of(2), "odd hex text");
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex")).collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The notation of the harness of the measure M3.
fn notation(v: &Value<'_>) -> String {
    match v {
        Value::Null => "NULL".into(),
        Value::Int(i) => format!("i{i}"),
        Value::UInt(u) => format!("u{u}"),
        Value::Float(f) => format!("f32 {f:e}"),
        Value::Double(f) => format!("f64 {f:e}"),
        Value::Bytes(b) => match std::str::from_utf8(b) {
            Ok(s) if s.chars().all(|c| !c.is_control()) => format!("{s:?}"),
            _ => format!("0x{}", hex(b)),
        },
        Value::Date(d) => format!("date {:04}-{:02}-{:02}", d.year, d.month, d.day),
        Value::DateTime(d) => format!(
            "dt {:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:06}",
            d.year, d.month, d.day, d.hour, d.minute, d.second, d.micro
        ),
        Value::Time(t) => format!(
            "time {}{}d {:02}:{:02}:{:02}.{:06}",
            if t.negative { "-" } else { "" },
            t.days,
            t.hour,
            t.minute,
            t.second,
            t.micro
        ),
        Value::Year(y) => format!("year {y}"),
    }
}

fn column(type_code: u8, flags: u16, charset: u16, length: u32, decimals: u8) -> Column {
    Column { name: "c".to_owned(), charset, length, type_code, flags, decimals }
}

#[test]
fn each_measured_row_decodes_to_the_value_of_the_measure() {
    let mut rows = 0;
    for v in VECTORS {
        let col = column(v.type_code, v.flags, v.charset, v.length, v.decimals);
        for (payload, expected) in v.rows {
            let bytes = unhex(payload);
            let got = parse_binary_row(&bytes, std::slice::from_ref(&col))
                .unwrap_or_else(|e| panic!("{} {}: {e}", v.server, v.case));
            assert_eq!(got.len(), 1);
            assert_eq!(notation(&got[0]), *expected, "{} {}", v.server, v.case);
            rows += 1;
        }
    }
    assert!(rows > 200, "the vectors hold {rows} rows");
}

#[test]
fn the_measured_cases_cover_the_types_of_7_67_on_both_products() {
    for server in ["my84", "my97", "ma114", "ma118"] {
        assert!(VECTORS.iter().any(|v| v.server == server), "{server}");
    }
    for code in [
        ty::TINY,
        ty::SHORT,
        ty::INT24,
        ty::LONG,
        ty::LONGLONG,
        ty::YEAR,
        ty::FLOAT,
        ty::DOUBLE,
        ty::NEWDECIMAL,
        ty::BIT,
        ty::DATE,
        ty::DATETIME,
        ty::TIMESTAMP,
        ty::TIME,
        ty::VAR_STRING,
        ty::STRING,
        ty::BLOB,
        ty::JSON,
    ] {
        assert!(VECTORS.iter().any(|v| v.type_code == code), "type {code}");
    }
    // MariaDB has its own flags and character set for text and for TIMESTAMP.
    assert!(VECTORS.iter().any(|v| v.server.starts_with("ma") && v.charset == 224));
    assert!(VECTORS.iter().any(|v| v.server.starts_with("my") && v.charset == 45));
}

#[test]
fn the_handshake_of_each_server_decodes() {
    for (server, version, id, plugin, raw) in HELLOS {
        let Initial::Hello(h) = parse_initial(&unhex(raw)).unwrap_or_else(|e| panic!("{server}: {e}")) else {
            panic!("{server}: not a handshake");
        };
        assert_eq!(h.server_version, *version, "{server}");
        assert_eq!(h.connection_id, *id, "{server}");
        assert_eq!(h.plugin, *plugin, "{server}");
        assert_eq!(h.scramble.len(), 20, "{server}");
        assert_eq!(h.caps & cap::REQUIRED, cap::REQUIRED, "{server} offers each required flag");
        assert_ne!(h.caps & cap::SSL, 0, "{server}");
    }
}

fn hello_bytes(version: u8, auth_len: u8, part2: usize) -> Vec<u8> {
    let mut p = vec![version];
    p.extend_from_slice(b"8.4.13\0");
    p.extend_from_slice(&5u32.to_le_bytes());
    p.extend_from_slice(&[1u8; 8]);
    p.push(0);
    p.extend_from_slice(&0xffffu16.to_le_bytes());
    p.push(255);
    p.extend_from_slice(&2u16.to_le_bytes());
    p.extend_from_slice(&0xdfffu16.to_le_bytes());
    p.push(auth_len);
    p.extend_from_slice(&[0u8; 10]);
    p.extend_from_slice(&vec![2u8; part2]);
    p.extend_from_slice(b"mysql_native_password\0");
    p
}

#[test]
fn a_handshake_with_another_protocol_version_or_scramble_is_refused() {
    assert!(matches!(parse_initial(&hello_bytes(10, 21, 13)), Ok(Initial::Hello(h)) if h.scramble.len() == 20));
    assert_eq!(parse_initial(&hello_bytes(9, 21, 13)), Err(WireError::Version(9)));
    assert_eq!(parse_initial(&hello_bytes(11, 21, 13)), Err(WireError::Version(11)));
    // The server says that the scramble has 29 bytes: Hune expects 20.
    assert!(matches!(parse_initial(&hello_bytes(10, 30, 22)), Err(WireError::Bad(_))));
    // The second part is cut short.
    assert!(matches!(parse_initial(&hello_bytes(10, 21, 6)[..45]), Err(WireError::Short(_))));
    assert!(parse_initial(&[]).is_err());
    // An ERR packet in place of the handshake.
    let err = [&[0xFFu8, 0x10, 0x04][..], b"#08004", b"Too many connections"].concat();
    match parse_initial(&err).expect("an ERR packet") {
        Initial::Err(e) => assert_eq!((e.code, e.state.as_str()), (1040, "08004")),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_server_without_a_required_flag_is_not_accepted_by_the_flag_check() {
    // The check itself is `caps & REQUIRED == REQUIRED`. MariaDB and MySQL pass it, an old server does not.
    for (_, _, _, _, raw) in HELLOS {
        let Ok(Initial::Hello(h)) = parse_initial(&unhex(raw)) else { panic!() };
        assert_eq!(h.caps & cap::REQUIRED, cap::REQUIRED);
    }
    assert_ne!(0x0000_fffe & cap::REQUIRED, cap::REQUIRED);
}

#[test]
fn my13_the_flags_of_the_two_login_packets_are_equal_and_never_hold_a_refused_flag() {
    for tls in [false, true] {
        let flags = cap::client_flags(tls);
        assert_eq!(flags & cap::REFUSED, 0);
        assert_eq!(flags & cap::SSL != 0, tls);
        for need in [
            cap::PROTOCOL_41,
            cap::SECURE_CONNECTION,
            cap::PLUGIN_AUTH,
            cap::PLUGIN_AUTH_LENENC_CLIENT_DATA,
            cap::CONNECT_WITH_DB,
            cap::TRANSACTIONS,
            cap::DEPRECATE_EOF,
        ] {
            assert_ne!(flags & need, 0);
        }
        let ssl = ssl_request(flags);
        let resp = handshake_response(&Login {
            caps: flags,
            user: "hune_ro",
            auth: &[1, 2, 3],
            database: "shop",
            plugin: "p",
        })
        .expect("builds");
        assert_eq!(ssl.len(), 32);
        assert_eq!(&ssl[..4], &resp[..4], "the first four bytes are the flags");
        assert_eq!(&ssl[..32], &resp[..32], "the header of the response is the SSLRequest");
        assert_eq!(ssl[8], COLLATION_UTF8MB4_GENERAL_CI);
        assert_eq!(u32::from_le_bytes([ssl[0], ssl[1], ssl[2], ssl[3]]), flags);
    }
    // The values of the measure: 0x0128aa08 with TLS and 0x0128a208 without TLS.
    assert_eq!(cap::client_flags(true), 0x0128_aa08);
    assert_eq!(cap::client_flags(false), 0x0128_a208);
}

#[test]
fn the_response_holds_the_fields_in_order() {
    let r = handshake_response(&Login {
        caps: 0x0128_aa08,
        user: "u",
        auth: &[9; 32],
        database: "shop",
        plugin: "mysql_native_password",
    })
    .expect("builds");
    let tail = &r[32..];
    assert_eq!(&tail[..2], b"u\0");
    assert_eq!(tail[2], 32);
    assert_eq!(&tail[3..35], &[9u8; 32]);
    assert_eq!(&tail[35..41], b"shop\0m");
    assert!(tail.ends_with(b"mysql_native_password\0"));
    let bad = handshake_response(&Login { caps: 0, user: "a\0b", auth: &[], database: "d", plugin: "p" });
    assert!(bad.is_err());
}

#[test]
fn my13_the_list_of_commands_is_closed() {
    assert_eq!(COMMANDS, [0x01, 0x03, 0x16, 0x17, 0x19, 0x1f]);
    assert_eq!(com_text(com::QUERY, "SELECT 1")[0], 0x03);
    assert_eq!(com_text(com::STMT_PREPARE, "x")[0], 0x16);
    assert_eq!(com_execute(7), [0x17, 7, 0, 0, 0, 0, 1, 0, 0, 0]);
    assert_eq!(com_close(7), [0x19, 7, 0, 0, 0]);
}

fn nulls(n: usize, null_at: Option<usize>) -> (Vec<Column>, Vec<u8>) {
    let columns: Vec<Column> = (0..n).map(|_| column(ty::TINY, 0, 63, 4, 0)).collect();
    let mut bitmap = vec![0u8; (n + 9) / 8];
    if let Some(i) = null_at {
        let bit = i + 2;
        bitmap[bit / 8] |= 1 << (bit % 8);
    }
    let mut row = vec![0u8];
    row.extend_from_slice(&bitmap);
    for i in 0..n {
        if Some(i) != null_at {
            row.push(i as u8 + 1);
        }
    }
    (columns, row)
}

#[test]
fn the_null_bitmap_has_the_offset_2_at_7_8_and_9_columns() {
    for n in [1usize, 5, 6, 7, 8, 9, 14, 15, 16, 17] {
        for null_at in std::iter::once(None).chain((0..n).map(Some)) {
            let (columns, row) = nulls(n, null_at);
            let got = parse_binary_row(&row, &columns).unwrap_or_else(|e| panic!("n={n} null={null_at:?}: {e}"));
            for (i, v) in got.iter().enumerate() {
                if Some(i) == null_at {
                    assert_eq!(*v, Value::Null, "n={n} column {i}");
                } else {
                    assert_eq!(*v, Value::Int(i as i64 + 1), "n={n} column {i}");
                }
            }
        }
    }
    // With 7 columns the bitmap has 2 bytes: the rule `(n + 7) / 8` of the MariaDB page would read 1 byte.
    assert_eq!((7 + 9) / 8, 2);
    assert_eq!((7 + 7) / 8, 1);
    // A row with the wrong bitmap length does not decode.
    let (columns, mut row) = nulls(7, None);
    // A bitmap with a third byte leaves one byte after the last value.
    row.insert(1, 0);
    assert!(parse_binary_row(&row, &columns).is_err());
}

#[test]
fn a_binary_row_with_a_wrong_shape_is_refused() {
    let cols = [column(ty::TINY, 0, 63, 4, 0)];
    assert!(parse_binary_row(&[1, 0, 1], &cols).is_err(), "header is not 0");
    assert!(parse_binary_row(&[0, 0, 1, 9], &cols).is_err(), "a byte follows the last value");
    assert!(parse_binary_row(&[0, 0], &cols).is_err(), "a value is missing");
    assert!(parse_binary_row(&[], &cols).is_err());
    let unknown = [column(99, 0, 63, 4, 0)];
    assert_eq!(parse_binary_row(&[0, 0, 1], &unknown), Err(WireError::UnknownType(99)));
    // A date with a length byte that is not 0, 4, 7 or 11, a month of 13, a time of 35 days.
    let date = [column(ty::DATE, 0x80, 63, 10, 0)];
    assert!(parse_binary_row(&[0, 0, 5, 0, 0, 0, 0, 0], &date).is_err());
    assert!(parse_binary_row(&[0, 0, 4, 0xe8, 7, 13, 1], &date).is_err());
    let time = [column(ty::TIME, 0x80, 63, 10, 0)];
    assert!(parse_binary_row(&[0, 0, 8, 0, 35, 0, 0, 0, 0, 0, 0], &time).is_err());
    assert!(parse_binary_row(&[0, 0, 8, 0, 34, 0, 0, 0, 22, 59, 59], &time).is_ok());
}

#[test]
fn the_text_row_reader_reads_null_and_refuses_extra_bytes() {
    let row = [3u8, b'a', b'b', b'c', 0xFB, 0];
    assert_eq!(parse_text_row(&row, 3).expect("row"), vec![Some(&b"abc"[..]), None, Some(&b""[..])]);
    assert!(parse_text_row(&row, 2).is_err(), "a value follows the last column");
    assert!(parse_text_row(&row, 4).is_err(), "a column has no value");
    assert!(parse_text_row(&[0xFC, 0xFF, 0xFF], 1).is_err(), "the length is above the bytes left");
}

#[test]
fn a_packet_above_its_cap_is_refused_at_the_header() {
    // The header names 20,000,011 bytes in two parts. The cap of 16 MiB stops at the second header, the cap of
    // 1 MiB stops at the first one. No body is read in either case.
    let mut a = Assembler::new(1 << 20, 0);
    assert_eq!(a.header([0xFF, 0xFF, 0xFF, 0]), Err(WireError::TooLarge { cap: 1 << 20, seen: MAX_PART }));
    let mut b = Assembler::new(16 * 1024 * 1024, 0);
    assert_eq!(b.header([0xFF, 0xFF, 0xFF, 0]), Ok(MAX_PART));
    let rest = 20_000_011 - MAX_PART;
    let h = (rest as u32).to_le_bytes();
    assert_eq!(b.header([h[0], h[1], h[2], 1]), Err(WireError::TooLarge { cap: 16 * 1024 * 1024, seen: 20_000_011 }));
    // The sum of the parts counts, not the size of each part.
    let mut c = Assembler::new(MAX_PART + 10, 0);
    assert_eq!(c.header([0xFF, 0xFF, 0xFF, 0]), Ok(MAX_PART));
    assert_eq!(c.header([10, 0, 0, 1]), Ok(10));
    assert!(!Assembler::more(10));
    assert!(Assembler::more(MAX_PART));
}

#[test]
fn the_parts_of_16_mib_join_and_the_sequence_id_advances() {
    let mut a = Assembler::new(64 * 1024 * 1024, 3);
    assert_eq!(a.header([0xFF, 0xFF, 0xFF, 3]), Ok(MAX_PART));
    assert_eq!(a.seq(), 4);
    assert_eq!(a.header([5, 0, 0, 4]), Ok(5));
    assert_eq!(a.seq(), 5);
    // The id wraps from 255 to 0.
    let mut w = Assembler::new(100, 255);
    assert_eq!(w.header([1, 0, 0, 255]), Ok(1));
    assert_eq!(w.seq(), 0);
}

#[test]
fn a_wrong_sequence_id_is_refused() {
    let mut a = Assembler::new(100, 1);
    assert_eq!(a.header([2, 0, 0, 0]), Err(WireError::Sequence { expected: 1, got: 0 }));
    assert_eq!(a.header([2, 0, 0, 2]), Err(WireError::Sequence { expected: 1, got: 2 }));
    assert_eq!(a.header([2, 0, 0, 1]), Ok(2));
    // A second part with a repeated id is refused too.
    assert_eq!(a.header([2, 0, 0, 1]), Err(WireError::Sequence { expected: 2, got: 1 }));
}

#[test]
fn the_writer_splits_at_16_mib_and_ends_an_exact_multiple_with_an_empty_packet() {
    let mut out = Vec::new();
    let mut seq = 0u8;
    put_packets(&mut out, &mut seq, b"abc");
    assert_eq!(out, [3, 0, 0, 0, b'a', b'b', b'c']);
    assert_eq!(seq, 1);
    let mut out = Vec::new();
    let mut seq = 0u8;
    put_packets(&mut out, &mut seq, &[]);
    assert_eq!(out, [0, 0, 0, 0]);
    let payload = vec![7u8; MAX_PART];
    let mut out = Vec::new();
    let mut seq = 0u8;
    put_packets(&mut out, &mut seq, &payload);
    assert_eq!(out.len(), 4 + MAX_PART + 4);
    assert_eq!(&out[..4], &[0xFF, 0xFF, 0xFF, 0]);
    assert_eq!(&out[out.len() - 4..], &[0, 0, 0, 1], "the empty packet ends the message");
    assert_eq!(seq, 2);
    let payload = vec![7u8; MAX_PART + 1];
    let mut out = Vec::new();
    let mut seq = 0u8;
    put_packets(&mut out, &mut seq, &payload);
    assert_eq!(out.len(), 4 + MAX_PART + 4 + 1);
    assert_eq!(&out[4 + MAX_PART..4 + MAX_PART + 4], &[1, 0, 0, 1]);
}

#[test]
fn a_request_for_a_local_file_is_its_own_head() {
    assert_eq!(parse_head(&[0xFB, b'/', b'e', b't', b'c']), Ok(Head::LocalInfile));
    assert_eq!(parse_head(&[0xFB]), Ok(Head::LocalInfile));
    // A column count of 0, above 4096, or with bytes after it, is not a result set.
    assert!(parse_head(&[0]).is_err(), "an OK packet needs its fields");
    assert!(parse_head(&[0xFC, 0x01, 0x10]).is_err());
    assert!(parse_head(&[2, 9]).is_err());
    assert_eq!(parse_head(&[3]), Ok(Head::ResultSet(3)));
    assert_eq!(parse_head(&[0xFC, 0x00, 0x10]), Ok(Head::ResultSet(4096)));
    assert!(parse_head(&[]).is_err());
}

#[test]
fn an_err_packet_gives_its_number_and_state() {
    let p = [&[0xFFu8, 0x28, 0x04][..], b"#42S02", b"Table 'shop.nope' doesn't exist"].concat();
    let e = parse_err(&p).expect("ERR");
    assert_eq!((e.code, e.state.as_str(), e.message.as_str()), (1064, "42S02", "Table 'shop.nope' doesn't exist"));
    // The packet without the marker `#` (the form before the login).
    let p = [&[0xFFu8, 0x0F, 0x10][..], b"Access denied"].concat();
    let e = parse_err(&p).expect("ERR");
    assert_eq!((e.code, e.state.as_str(), e.message.as_str()), (4111, "", "Access denied"));
    assert!(parse_err(&[0xFF, 0x01]).is_err());
    assert!(parse_err(&[0x00, 0x01, 0x00]).is_err());
    // The Debug text never holds the message of the server.
    let text = format!("{e:?}");
    assert!(!text.contains("Access denied"), "{text}");
}

#[test]
fn the_ok_packet_and_the_end_marker_decode() {
    let ok = [0u8, 0, 0, 0x02, 0x00, 0, 0];
    assert_eq!(parse_ok(&ok).expect("ok").status, 2);
    let end = [0xFEu8, 0, 0, 0x08, 0x00, 1, 0];
    let e = parse_end(&end).expect("end");
    assert_eq!((e.status & status::MORE_RESULTS_EXISTS, e.warnings), (8, 1));
    assert!(is_end_marker(&end));
    assert!(!is_end_marker(&[0u8; 9]));
    // A row that starts with 0xFE but fills a 16 MiB part is a row, not an end marker.
    let big = vec![0xFEu8; MAX_PART];
    assert!(!is_end_marker(&big));
    assert!(parse_end(&ok).is_err(), "an OK packet with the header 0 is not an end marker");
    assert!(parse_ok(&[5]).is_err());
}

#[test]
fn the_login_replies_decode() {
    assert!(matches!(parse_auth_reply(&[0, 0, 0, 2, 0, 0, 0]), Ok(AuthReply::Ok(_))));
    assert_eq!(parse_auth_reply(&[1, 3]), Ok(AuthReply::More(&[3])));
    assert_eq!(parse_auth_reply(&[1, 4]), Ok(AuthReply::More(&[4])));
    let switch = [&[0xFEu8][..], b"mysql_native_password\0", &[7u8; 21]].concat();
    match parse_auth_reply(&switch).expect("switch") {
        AuthReply::Switch { plugin, data } => {
            assert_eq!(plugin, b"mysql_native_password");
            assert_eq!(data, &[7u8; 21]);
        }
        other => panic!("{other:?}"),
    }
    assert!(parse_auth_reply(&[0xFE]).is_err(), "the old switch");
    assert!(parse_auth_reply(&[0x77]).is_err());
    assert!(parse_auth_reply(&[]).is_err());
    let err = [&[0xFFu8, 0x15, 0x04][..], b"#28000", b"Access denied"].concat();
    assert!(matches!(parse_auth_reply(&err), Ok(AuthReply::Err(e)) if e.code == 1045));
}

fn lenenc(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    put_lenenc(&mut out, s.len() as u64);
    out.extend_from_slice(s);
    out
}

fn column_packet(name: &str, charset: u16, length: u32, type_code: u8, flags: u16, decimals: u8) -> Vec<u8> {
    let mut p = Vec::new();
    for part in [&b"def"[..], b"shop", b"t", b"t", name.as_bytes(), name.as_bytes()] {
        p.extend_from_slice(&lenenc(part));
    }
    p.push(0x0c);
    p.extend_from_slice(&charset.to_le_bytes());
    p.extend_from_slice(&length.to_le_bytes());
    p.push(type_code);
    p.extend_from_slice(&flags.to_le_bytes());
    p.push(decimals);
    p.extend_from_slice(&[0, 0]);
    p
}

#[test]
fn a_column_definition_decodes() {
    let p = column_packet("price", 63, 40, ty::NEWDECIMAL, 0x20, 9);
    let c = parse_column(&p).expect("column");
    assert_eq!(
        (c.name.as_str(), c.charset, c.length, c.type_code, c.flags, c.decimals),
        ("price", 63, 40, 246, 0x20, 9)
    );
    assert!(c.is_binary() && c.is_unsigned());
    assert!(parse_column(&p[..p.len() - 8]).is_err());
    let mut short_block = column_packet("a", 45, 1, ty::TINY, 0, 0);
    let at = short_block.len() - 13 - 2;
    short_block[at] = 5;
    assert!(parse_column(&short_block).is_err());
}

#[test]
fn the_readers_never_read_past_the_bytes_and_never_allocate_for_a_length() {
    // A length of 2^60 in a length-encoded string, with 3 bytes left.
    let mut p = vec![0xFEu8];
    p.extend_from_slice(&(1u64 << 60).to_le_bytes());
    p.extend_from_slice(b"abc");
    let mut r = Reader::new(&p);
    assert!(r.lenenc_bytes("x").is_err());
    let mut r = Reader::new(&[0xFB]);
    assert!(r.lenenc_int("x").is_err());
    let mut r = Reader::new(&[0xFF]);
    assert!(r.lenenc_int("x").is_err());
    for n in [0u64, 250, 251, 65_535, 65_536, 16_777_215, 16_777_216, u64::MAX] {
        let mut out = Vec::new();
        put_lenenc(&mut out, n);
        assert_eq!(Reader::new(&out).lenenc_int("x"), Ok(n));
    }
    // A text row of 4096 columns claims more columns than bytes: the reader stops.
    assert!(parse_text_row(&[1, b'a'], 4096).is_err());
}

#[test]
fn the_prepare_answer_decodes() {
    let p = [0u8, 9, 0, 0, 0, 2, 0, 0, 0, 0, 1, 0];
    let ok = parse_prepare_ok(&p).expect("prepare ok");
    assert_eq!((ok.stmt_id, ok.columns, ok.params, ok.warnings), (9, 2, 0, 1));
    assert!(parse_prepare_ok(&[1, 0, 0]).is_err());
    assert!(parse_prepare_ok(&p[..8]).is_err());
}
