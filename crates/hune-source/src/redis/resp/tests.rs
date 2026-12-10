// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests of the RESP2 codec: the encoder vectors, the round trip of the property R13, the decoder vectors and
//! each cap of 8f.7.

use super::*;
use crate::redis::command::Secret;
use crate::redis::fake_server::parse_commands;
use crate::redis::iface::{RedisErrorClass, RedisLimit};
use hune_core::redis::limits::REPLY_ITEM_BYTES;
use hune_core::redis::{InfoSection, Key, KeyLists, KeyPattern, KeyType, PatternUse};

fn lists() -> KeyLists {
    KeyLists::new(vec![KeyPattern::parse("k:*", PatternUse::Keys).unwrap()], vec![])
}

fn key(bytes: &[u8]) -> Key {
    lists().check(bytes, false).unwrap()
}

fn pattern() -> KeyPattern {
    KeyPattern::parse("k:*", PatternUse::Keys).unwrap()
}

fn encode(c: &RedisCommand) -> Vec<u8> {
    let mut out = Vec::new();
    encode_command(c, &mut out).unwrap();
    out
}

#[test]
fn rd_encoder_vectors_of_the_14_forms() {
    let k = || key(b"k:a");
    let cases: Vec<(RedisCommand, &[u8])> = vec![
        (
            RedisCommand::Auth { user: "hune_ro".into(), password: Secret::new("pwd") },
            b"*3\r\n$4\r\nAUTH\r\n$7\r\nhune_ro\r\n$3\r\npwd\r\n",
        ),
        (RedisCommand::Info { section: InfoSection::Server }, b"*2\r\n$4\r\nINFO\r\n$6\r\nserver\r\n"),
        (RedisCommand::DbSize, b"*1\r\n$6\r\nDBSIZE\r\n"),
        (RedisCommand::SlowlogGet { count: 10 }, b"*3\r\n$7\r\nSLOWLOG\r\n$3\r\nGET\r\n$2\r\n10\r\n"),
        (
            RedisCommand::Scan { cursor: 0, pattern: pattern(), count: 100, key_type: None },
            b"*6\r\n$4\r\nSCAN\r\n$1\r\n0\r\n$5\r\nMATCH\r\n$3\r\nk:*\r\n$5\r\nCOUNT\r\n$3\r\n100\r\n",
        ),
        (
            RedisCommand::Scan { cursor: u64::MAX, pattern: pattern(), count: 5, key_type: Some(KeyType::Hash) },
            b"*8\r\n$4\r\nSCAN\r\n$20\r\n18446744073709551615\r\n$5\r\nMATCH\r\n$3\r\nk:*\r\n$5\r\nCOUNT\r\n$1\r\n5\r\n$4\r\nTYPE\r\n$4\r\nhash\r\n",
        ),
        (RedisCommand::Type { key: k() }, b"*2\r\n$4\r\nTYPE\r\n$3\r\nk:a\r\n"),
        (RedisCommand::Pttl { key: k() }, b"*2\r\n$4\r\nPTTL\r\n$3\r\nk:a\r\n"),
        (
            RedisCommand::GetRange { key: k(), end: 1_048_576 },
            b"*4\r\n$8\r\nGETRANGE\r\n$3\r\nk:a\r\n$1\r\n0\r\n$7\r\n1048576\r\n",
        ),
        (
            RedisCommand::HmGet { key: k(), fields: vec![Bytes::from_static(b"f1"), Bytes::from_static(b"f2")] },
            b"*4\r\n$5\r\nHMGET\r\n$3\r\nk:a\r\n$2\r\nf1\r\n$2\r\nf2\r\n",
        ),
        (
            RedisCommand::HScan { key: k(), cursor: 5, count: 10 },
            b"*5\r\n$5\r\nHSCAN\r\n$3\r\nk:a\r\n$1\r\n5\r\n$5\r\nCOUNT\r\n$2\r\n10\r\n",
        ),
        (
            RedisCommand::LRange { key: k(), start: 0, stop: -1 },
            b"*4\r\n$6\r\nLRANGE\r\n$3\r\nk:a\r\n$1\r\n0\r\n$2\r\n-1\r\n",
        ),
        (
            RedisCommand::SScan { key: k(), cursor: 7, count: 1 },
            b"*5\r\n$5\r\nSSCAN\r\n$3\r\nk:a\r\n$1\r\n7\r\n$5\r\nCOUNT\r\n$1\r\n1\r\n",
        ),
        (
            RedisCommand::ZRange { key: k(), stop: 99, rev: true },
            b"*6\r\n$6\r\nZRANGE\r\n$3\r\nk:a\r\n$1\r\n0\r\n$2\r\n99\r\n$3\r\nREV\r\n$10\r\nWITHSCORES\r\n",
        ),
        (
            RedisCommand::ZRange { key: k(), stop: 99, rev: false },
            b"*5\r\n$6\r\nZRANGE\r\n$3\r\nk:a\r\n$1\r\n0\r\n$2\r\n99\r\n$10\r\nWITHSCORES\r\n",
        ),
        (
            RedisCommand::AclGetUser { user: "hune_ro".into() },
            b"*3\r\n$3\r\nACL\r\n$7\r\nGETUSER\r\n$7\r\nhune_ro\r\n",
        ),
    ];
    for (command, want) in &cases {
        assert_eq!(encode(command), *want, "{command:?}");
    }
}

#[test]
fn a_key_with_resp_bytes_stays_one_bulk_string() {
    // CR LF, `*`, `$` and NUL inside a key never split or end the bulk.
    let raw: &[u8] = b"k:a\r\n*3\r\n$4\0\x01\xff";
    let c = RedisCommand::Type { key: key(raw) };
    let wire = encode(&c);
    let mut want = b"*2\r\n$4\r\nTYPE\r\n".to_vec();
    want.extend(format!("${}\r\n", raw.len()).as_bytes());
    want.extend_from_slice(raw);
    want.extend_from_slice(b"\r\n");
    assert_eq!(wire, want);
    let parsed = parse_commands(&wire).unwrap();
    assert_eq!(parsed, vec![vec![b"TYPE".to_vec(), raw.to_vec()]]);
}

#[test]
fn r13_the_written_request_reads_back_with_the_same_arguments() {
    let hostile: &[&[u8]] =
        &[b"k:", b"k:\r\n", b"k:*", b"k:$-1", b"k:\0\0", b"k:\xf0\x9f\x92\xa9", b"k:'\"\\", b"k:\n"];
    for raw in hostile {
        let k = key(raw);
        let commands = vec![
            RedisCommand::Type { key: k.clone() },
            RedisCommand::Pttl { key: k.clone() },
            RedisCommand::GetRange { key: k.clone(), end: 7 },
            RedisCommand::HmGet { key: k.clone(), fields: vec![Bytes::copy_from_slice(raw), Bytes::from_static(b"")] },
            RedisCommand::HScan { key: k.clone(), cursor: 1, count: 2 },
            RedisCommand::LRange { key: k.clone(), start: -5, stop: 5 },
            RedisCommand::SScan { key: k.clone(), cursor: 3, count: 4 },
            RedisCommand::ZRange { key: k.clone(), stop: 6, rev: true },
        ];
        let wire = encode_pipeline(&commands).unwrap();
        let parsed = parse_commands(&wire).unwrap();
        assert_eq!(parsed.len(), commands.len());
        for (args, command) in parsed.iter().zip(&commands) {
            let words = command.name().split(' ').count();
            assert_eq!(
                args[..words].iter().map(|w| String::from_utf8_lossy(w).into_owned()).collect::<Vec<_>>().join(" "),
                command.name()
            );
            // The key is the first argument after the name, with its exact bytes.
            assert_eq!(args[words], *raw, "{command:?}");
        }
        // The fields of HMGET keep their bytes.
        assert_eq!(parsed[3][2], *raw);
        assert_eq!(parsed[3][3], b"".to_vec());
    }
}

#[test]
fn the_encoder_refuses_a_form_outside_the_closed_commands() {
    let k = key(b"k:a");
    for bad in [
        RedisCommand::HmGet { key: k.clone(), fields: vec![] },
        RedisCommand::HmGet { key: k.clone(), fields: vec![Bytes::from_static(b"f"); 65] },
        RedisCommand::SlowlogGet { count: 0 },
        RedisCommand::SlowlogGet { count: 129 },
        RedisCommand::Scan { cursor: 0, pattern: pattern(), count: 0, key_type: None },
        RedisCommand::HScan { key: k.clone(), cursor: 0, count: 0 },
        RedisCommand::SScan { key: k.clone(), cursor: 0, count: 0 },
    ] {
        let mut out = Vec::new();
        let e = encode_command(&bad, &mut out).unwrap_err();
        assert_eq!(e.class, RedisErrorClass::Decode, "{bad:?}");
    }
    assert!(encode_pipeline(&[]).is_err());
    let many = vec![RedisCommand::DbSize; 65];
    assert!(encode_pipeline(&many).is_err());
    assert!(encode_pipeline(&many[..64]).is_ok());
    // 64 HMGET fields are the most.
    let full = RedisCommand::HmGet { key: k, fields: vec![Bytes::from_static(b"f"); 64] };
    assert!(encode_pipeline(&[full]).is_ok());
}

#[test]
fn the_encoder_refuses_a_value_read_of_a_redacted_key() {
    let lists = KeyLists::new(
        vec![KeyPattern::parse("k:*", PatternUse::Keys).unwrap()],
        vec![KeyPattern::parse("k:secret:*", PatternUse::Redact).unwrap()],
    );
    let secret = lists.check(b"k:secret:a", false).unwrap();
    assert!(secret.is_redacted());
    let f = || vec![Bytes::from_static(b"f")];
    for bad in [
        RedisCommand::GetRange { key: secret.clone(), end: 9 },
        RedisCommand::HmGet { key: secret.clone(), fields: f() },
        RedisCommand::HScan { key: secret.clone(), cursor: 0, count: 1 },
        RedisCommand::SScan { key: secret.clone(), cursor: 0, count: 1 },
        RedisCommand::LRange { key: secret.clone(), start: 0, stop: 1 },
        RedisCommand::ZRange { key: secret.clone(), stop: 1, rev: false },
    ] {
        let mut out = Vec::new();
        let e = encode_command(&bad, &mut out).unwrap_err();
        assert_eq!(e.class, RedisErrorClass::Decode, "{bad:?}");
        assert!(out.is_empty(), "{bad:?}");
        assert!(encode_pipeline(&[RedisCommand::DbSize, bad]).is_err());
    }
    // TYPE and PTTL read no value: a redacted key passes.
    assert!(encode_pipeline(&[RedisCommand::Type { key: secret.clone() }, RedisCommand::Pttl { key: secret }]).is_ok());
}

/// Each command of the closed enum writes an item of `COMMAND_NAMES` as its first words, and nothing else.
#[test]
fn each_command_writes_an_item_of_command_names_first() {
    let k = || key(b"k:a");
    let all = [
        RedisCommand::Auth { user: "u".into(), password: Secret::new("p") },
        RedisCommand::Info { section: InfoSection::Server },
        RedisCommand::DbSize,
        RedisCommand::SlowlogGet { count: 1 },
        RedisCommand::Scan { cursor: 0, pattern: pattern(), count: 1, key_type: Some(KeyType::String) },
        RedisCommand::Type { key: k() },
        RedisCommand::Pttl { key: k() },
        RedisCommand::GetRange { key: k(), end: 1 },
        RedisCommand::HmGet { key: k(), fields: vec![Bytes::from_static(b"f")] },
        RedisCommand::HScan { key: k(), cursor: 0, count: 1 },
        RedisCommand::LRange { key: k(), start: 0, stop: 1 },
        RedisCommand::SScan { key: k(), cursor: 0, count: 1 },
        RedisCommand::ZRange { key: k(), stop: 1, rev: true },
        RedisCommand::AclGetUser { user: "u".into() },
    ];
    let mut seen = Vec::new();
    for c in &all {
        let parsed = parse_commands(&encode(c)).unwrap();
        let args = &parsed[0];
        let one = String::from_utf8(args[0].clone()).unwrap();
        let two = args.get(1).map(|a| format!("{one} {}", String::from_utf8_lossy(a))).unwrap_or_default();
        let name = if crate::redis::COMMAND_NAMES.contains(&two.as_str()) { two } else { one };
        assert!(crate::redis::COMMAND_NAMES.contains(&name.as_str()), "{c:?} writes {name}");
        assert_eq!(name, c.name());
        seen.push(name);
    }
    assert_eq!(seen, crate::redis::COMMAND_NAMES);
}

fn control() -> ReplyCaps {
    ReplyCaps::control()
}

fn run(data: &[u8]) -> DecodeRun {
    decode_chunked(data, usize::MAX, &control())
}

fn one(data: &[u8]) -> Reply {
    let r = run(data);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert_eq!(r.replies.len(), 1);
    assert_eq!(r.unused, 0);
    r.replies.into_iter().next().unwrap()
}

fn fault(data: &[u8], caps: &ReplyCaps) -> RedisError {
    decode_chunked(data, usize::MAX, caps).error.expect("an error")
}

#[test]
fn decoder_vectors_of_the_five_types_and_the_nulls() {
    assert_eq!(one(b"+OK\r\n"), Reply::simple("OK"));
    assert_eq!(one(b"+\r\n"), Reply::simple(""));
    assert_eq!(one(b":0\r\n"), Reply::Integer(0));
    assert_eq!(one(b":-2\r\n"), Reply::Integer(-2));
    assert_eq!(one(b":9223372036854775807\r\n"), Reply::Integer(i64::MAX));
    assert_eq!(one(b":-9223372036854775808\r\n"), Reply::Integer(i64::MIN));
    assert_eq!(one(b"$3\r\nabc\r\n"), Reply::bulk(b"abc"));
    assert_eq!(one(b"$0\r\n\r\n"), Reply::bulk(b""));
    assert_eq!(one(b"$8\r\na\r\nb$1\r\n\r\n"), Reply::bulk(b"a\r\nb$1\r\n"));
    assert_eq!(one(b"$-1\r\n"), Reply::Null);
    assert_eq!(one(b"*-1\r\n"), Reply::Null);
    assert_eq!(one(b"*0\r\n"), Reply::Array(vec![]));
    let nested = one(b"*2\r\n$1\r\n0\r\n*2\r\n$1\r\na\r\n:7\r\n");
    assert_eq!(nested, Reply::Array(vec![Reply::bulk(b"0"), Reply::Array(vec![Reply::bulk(b"a"), Reply::Integer(7)])]));
    // A null item in an array.
    assert_eq!(one(b"*2\r\n$-1\r\n$1\r\nx\r\n"), Reply::Array(vec![Reply::Null, Reply::bulk(b"x")]));
}

#[test]
fn an_error_reply_keeps_its_prefix_and_drops_the_message() {
    let prefix = |line: &[u8]| match one(line) {
        Reply::Error(p) => p,
        other => panic!("{other:?}"),
    };
    assert_eq!(prefix(b"-ERR unknown command 'x' secret-value\r\n"), Some("ERR".into()));
    assert_eq!(prefix(b"-WRONGTYPE Operation against a key\r\n"), Some("WRONGTYPE".into()));
    assert_eq!(prefix(b"-LOADING\r\n"), Some("LOADING".into()));
    assert_eq!(prefix(b"-MASTER_DOWN x\r\n"), Some("MASTER_DOWN".into()));
    // The text before the first space MUST match ^[A-Z][A-Z_]{0,31}$.
    assert_eq!(prefix(b"-err lower\r\n"), None);
    assert_eq!(prefix(b"-Err mixed\r\n"), None);
    assert_eq!(prefix(b"-_ERR x\r\n"), None);
    assert_eq!(prefix(b"-ERR1 digit\r\n"), None);
    assert_eq!(prefix(b"- space first\r\n"), None);
    assert_eq!(prefix(b"-\r\n"), None);
    let long32 = format!("-{} x\r\n", "A".repeat(32));
    assert_eq!(prefix(long32.as_bytes()), Some("A".repeat(32)));
    let long33 = format!("-{} x\r\n", "A".repeat(33));
    assert_eq!(prefix(long33.as_bytes()), None);
    // The debug text of a reply holds no message.
    let r = one(b"-ERR the secret message\r\n");
    assert!(!format!("{r:?}").contains("secret"));
}

#[test]
fn lengths_and_counts_are_strict_decimals() {
    let caps = control();
    for bad in [
        &b"$03\r\nabc\r\n"[..],
        b"$+3\r\nabc\r\n",
        b"$-2\r\n",
        b"$-0\r\n",
        b"$ 3\r\nabc\r\n",
        b"$\r\n",
        b"$3x\r\nabc\r\n",
        b"*03\r\n",
        b"*+1\r\n",
        b"*-2\r\n",
        b"*00\r\n",
        b"$99999999999999999999\r\n",
        b":01\r\n",
        b":+1\r\n",
        b":-0\r\n",
        b":\r\n",
        b":1.5\r\n",
        b":9223372036854775808\r\n",
    ] {
        let e = fault(bad, &caps);
        assert_eq!(e.class, RedisErrorClass::Decode, "{:?}", String::from_utf8_lossy(bad));
    }
}

#[test]
fn a_type_byte_of_resp3_is_a_fault() {
    for byte in b"_#,(!=%|~>" {
        let data = [*byte, b'1', b'\r', b'\n'];
        let e = fault(&data, &control());
        assert_eq!(e.class, RedisErrorClass::Decode, "{}", *byte as char);
        // An item of an array too.
        let nested = [b"*1\r\n".as_slice(), &data].concat();
        assert_eq!(fault(&nested, &control()).class, RedisErrorClass::Decode);
    }
    // Any other byte is a fault too (an inline reply).
    assert_eq!(fault(b"PONG\r\n", &control()).class, RedisErrorClass::Decode);
    assert_eq!(fault(b"\r\n", &control()).class, RedisErrorClass::Decode);
}

#[test]
fn a_line_has_4096_bytes_at_most() {
    let line = |n: usize, kind: u8| {
        let mut v = vec![kind];
        v.extend(std::iter::repeat_n(b'a', n));
        v.extend_from_slice(b"\r\n");
        v
    };
    assert!(run(&line(4096, b'+')).error.is_none());
    assert_eq!(fault(&line(4097, b'+'), &control()).class, RedisErrorClass::Decode);
    assert_eq!(fault(&line(4097, b'-'), &control()).class, RedisErrorClass::Decode);
    // An integer line is also capped: 4,097 digits.
    let mut digits = vec![b':'];
    digits.extend(std::iter::repeat_n(b'1', 4097));
    digits.extend_from_slice(b"\r\n");
    assert_eq!(fault(&digits, &control()).class, RedisErrorClass::Decode);
    // A line with no end that goes on for ever stops at the cap, not at the end of memory.
    let endless = vec![b'+'; 100_000];
    assert_eq!(fault(&endless, &control()).class, RedisErrorClass::Decode);
    // A bare CR or LF inside a line is a fault.
    assert_eq!(fault(b"+a\nb\r\n", &control()).class, RedisErrorClass::Decode);
    assert_eq!(fault(b"+a\rb\r\n", &control()).class, RedisErrorClass::Decode);
    // The bulk string has its own cap, not the line cap.
    let mut bulk = format!("${}\r\n", 10_000).into_bytes();
    bulk.extend(std::iter::repeat_n(b'x', 10_000));
    bulk.extend_from_slice(b"\r\n");
    assert!(run(&bulk).error.is_none());
}

#[test]
fn an_array_has_four_levels_at_most() {
    fn nest(levels: usize) -> Vec<u8> {
        let mut v = Vec::new();
        for _ in 0..levels {
            v.extend_from_slice(b"*1\r\n");
        }
        v.extend_from_slice(b":1\r\n");
        v
    }
    assert!(run(&nest(4)).error.is_none());
    assert_eq!(fault(&nest(5), &control()).class, RedisErrorClass::Decode);
    // Depth 5 with an empty array at the bottom is a fault too.
    let mut v = nest(4);
    v.truncate(v.len() - 4);
    v.extend_from_slice(b"*0\r\n");
    assert_eq!(fault(&v, &control()).class, RedisErrorClass::Decode);
    // A deep text of 100,000 levels stops at level 5: no stack overflow.
    let deep = b"*1\r\n".repeat(100_000);
    assert_eq!(fault(&deep, &control()).class, RedisErrorClass::Decode);
    // Wide arrays at depth 4 are fine.
    assert!(run(b"*1\r\n*1\r\n*1\r\n*2\r\n:1\r\n:2\r\n").error.is_none());
}

#[test]
fn a_bulk_length_above_the_value_cap_is_refused_before_its_bytes() {
    let caps = ReplyCaps::data(1 << 20, 100);
    // Only the header: the reader gives the Limit at once. A reader that waited for the bytes would end with
    // the class Network at the end of the input.
    let e = fault(b"$101\r\n", &caps);
    assert_eq!(e.class, RedisErrorClass::Limit);
    assert_eq!(e.limit, Some(RedisLimit::MaxValueBytes));
    // 100 bytes pass, and 101 do not.
    let mut ok = b"$100\r\n".to_vec();
    ok.extend(std::iter::repeat_n(b'x', 100));
    ok.extend_from_slice(b"\r\n");
    assert!(decode_chunked(&ok, usize::MAX, &caps).error.is_none());
    // An item of an array has the same cap.
    let e = fault(b"*2\r\n$1\r\na\r\n$101\r\n", &caps);
    assert_eq!(e.limit, Some(RedisLimit::MaxValueBytes));
    // A length of 2^62 is above the cap too, with no allocation.
    let e = fault(b"$4611686018427387904\r\n", &caps);
    assert_eq!(e.class, RedisErrorClass::Decode, "19 digits are above the 18 digits that a length can have");
    let e = fault(b"$999999999999999999\r\n", &caps);
    assert_eq!(e.limit, Some(RedisLimit::MaxValueBytes));
    // With control caps the same fault is a Decode fault (502 source_bad_response).
    let e = fault(b"$4194305\r\n", &control());
    assert_eq!(e.class, RedisErrorClass::Decode);
}

#[test]
fn the_byte_cap_of_a_reply_has_a_margin_of_65536_bytes() {
    // max_result_bytes = 0: the cap of a reply is 65,536 bytes.
    let caps = ReplyCaps::data(0, 1000);
    assert_eq!(caps.reply_bytes(), 65_536);
    let item = |n: usize| {
        let mut v = format!("${n}\r\n").into_bytes();
        v.extend(std::iter::repeat_n(b'y', n));
        v.extend_from_slice(b"\r\n");
        v
    };
    let build = |items: usize| {
        let mut v = format!("*{items}\r\n").into_bytes();
        for _ in 0..items {
            v.extend(item(1000));
        }
        v
    };
    // 1,000 bytes and the header of 7 and the CR LF of 2: 1,009 bytes for each item, and 48 for the item
    // (REPLY_ITEM_BYTES): 1,057. The array header is 5, and 48 for the item: 53.
    assert!(decode_chunked(&build(61), usize::MAX, &caps).error.is_none(), "61 items count 64,530 bytes");
    let e = fault(&build(62), &caps);
    assert_eq!(e.class, RedisErrorClass::Limit, "62 items count 65,587 bytes");
    assert_eq!(e.limit, Some(RedisLimit::MaxResultBytes));
    // The cap holds for the sum of the replies of one pipeline: two replies of 61 items fail, and each one
    // alone in a pipeline of its own passes.
    let two = [build(61), build(61)].concat();
    let run = decode_chunked(&two, 4096, &caps);
    assert_eq!(run.replies.len(), 1);
    assert_eq!(run.error.map(|e| e.limit), Some(Some(RedisLimit::MaxResultBytes)));
    let mut reader = ReplyReader::new();
    let mut stream = &two[..];
    for _ in 0..2 {
        reader.begin_run();
        let mut fut = Box::pin(reader.read_reply(&mut stream, &caps));
        let r = loop {
            if let Poll::Ready(r) = fut.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
                break r;
            }
        };
        assert!(r.is_ok(), "{r:?}");
    }
    // A control reply above 4 MiB is a Decode fault.
    let mut big = Vec::new();
    big.extend_from_slice(b"*5\r\n");
    for _ in 0..5 {
        big.extend(format!("${}\r\n", 1_000_000).into_bytes());
        big.extend(std::iter::repeat_n(b'z', 1_000_000));
        big.extend_from_slice(b"\r\n");
    }
    assert_eq!(fault(&big, &control()).class, RedisErrorClass::Decode);
}

/// The decoder counts each item at its bytes on the wire plus `REPLY_ITEM_BYTES` (8f.7, L2-03). Before the fix,
/// 1,048,572 integers of 4 bytes fit a control reply of 4 MiB and took about 40 MiB of decoded items.
#[test]
fn each_item_counts_its_memory_and_not_only_its_bytes() {
    assert!(std::mem::size_of::<Reply>() <= REPLY_ITEM_BYTES, "a decoded item takes REPLY_ITEM_BYTES at most");
    let mut wire = b"*1048572\r\n".to_vec();
    for _ in 0..1_048_572 {
        wire.extend_from_slice(b":0\r\n");
    }
    assert!(wire.len() <= ReplyCaps::control().reply_bytes(), "the bytes on the wire fit 4 MiB");
    let run = decode_chunked(&wire, usize::MAX, &control());
    assert_eq!(run.error.map(|e| e.class), Some(RedisErrorClass::Decode));
    assert!(run.replies.is_empty());
    // The same with the caps of a query: the limit max_result_bytes.
    let e = fault(&wire, &ReplyCaps::data(4 << 20, 100));
    assert_eq!(e.limit, Some(RedisLimit::MaxResultBytes));
    // An array whose count passes the first check still stops at the cap, item by item: 70,000 short strings
    // are 70,000 x 51 bytes, above 3 MiB + 65,536.
    let mut wire = b"*70000\r\n".to_vec();
    for _ in 0..70_000 {
        wire.extend_from_slice(b"+\r\n");
    }
    let e = fault(&wire, &ReplyCaps::data(3 << 20, 100));
    assert_eq!(e.limit, Some(RedisLimit::MaxResultBytes));
}

/// One cap for the sum of the replies of a pipeline (8f.7, L2-02): 64 bulk strings of 1 MiB under the caps
/// `data(1 MiB, 1 MiB)` stop at the second one. Before the fix each reply had its own cap, and the pipeline held
/// 64 MiB.
#[test]
fn the_replies_of_one_pipeline_share_one_cap() {
    let caps = ReplyCaps::data(1 << 20, 1 << 20);
    let one = {
        let mut v = format!("${}\r\n", 1 << 20).into_bytes();
        v.resize(v.len() + (1 << 20), b'v');
        v.extend_from_slice(b"\r\n");
        v
    };
    let wire = one.repeat(64);
    let run = decode_chunked(&wire, 1 << 16, &caps);
    assert_eq!(run.replies.len(), 1, "the first reply fits, the second one breaks the cap of the pipeline");
    assert_eq!(run.error.map(|e| (e.class, e.limit)), Some((RedisErrorClass::Limit, Some(RedisLimit::MaxResultBytes))));
    // The control caps: the sum of a pipeline is 4 MiB at most too.
    let info = {
        let mut v = format!("${}\r\n", 1_500_000).into_bytes();
        v.resize(v.len() + 1_500_000, b'i');
        v.extend_from_slice(b"\r\n");
        v
    };
    let run = decode_chunked(&info.repeat(3), usize::MAX, &control());
    assert_eq!(run.replies.len(), 2);
    assert_eq!(run.error.map(|e| e.class), Some(RedisErrorClass::Decode));
}

/// TYPE and PTTL have 128 bytes at most for each reply (8f.7, `MAX_SMALL_REPLY_BYTES`).
#[test]
fn the_small_caps_of_type_and_pttl_are_128_bytes() {
    let small = ReplyCaps::small();
    assert_eq!((small.reply_bytes(), small.value_bytes(), small.is_data()), (128, 128, false));
    assert_eq!(small.run_bytes(), ReplyCaps::control().run_bytes());
    for ok in [&b"+string\r\n"[..], b":-2\r\n", b"$4\r\nhash\r\n"] {
        assert!(decode_chunked(ok, usize::MAX, &small).error.is_none(), "{:?}", String::from_utf8_lossy(ok));
    }
    // A simple string of 77 bytes counts 77 + 3 + 48 = 128: the cap. One byte more is a fault.
    let line = |n: usize| [b"+".as_slice(), &vec![b'a'; n], b"\r\n"].concat();
    assert!(decode_chunked(&line(77), usize::MAX, &small).error.is_none());
    assert_eq!(fault(&line(78), &small).class, RedisErrorClass::Decode);
    assert_eq!(fault(b"$129\r\n", &small).class, RedisErrorClass::Decode);
}

/// The body of a bulk string has one allocation of its length. A stream that gives one byte at a time costs one
/// byte for each read (L2-07). Before the fix each read filled 64 KiB with zeros: 2^20 reads of one byte filled
/// 64 GiB.
#[test]
fn timing_a_bulk_string_read_one_byte_at_a_time_costs_its_length() {
    let mut wire = format!("${}\r\n", 1 << 20).into_bytes();
    wire.resize(wire.len() + (1 << 20), b'b');
    wire.extend_from_slice(b"\r\n");
    let started = std::time::Instant::now();
    let run = decode_chunked(&wire, 1, &ReplyCaps::data(2 << 20, 1 << 20));
    let took = started.elapsed();
    assert!(run.error.is_none(), "{:?}", run.error);
    assert_eq!(run.replies[0].as_bytes().map(<[u8]>::len), Some(1 << 20));
    // The bound is wide: a debug build reads 2^20 bytes one at a time in well under a second.
    assert!(took < std::time::Duration::from_secs(5), "{took:?}");
}

#[test]
fn a_huge_count_reserves_no_memory() {
    // A count that the byte cap cannot hold is refused at once.
    let e = fault(b"*4611686018427387904\r\n", &ReplyCaps::data(1 << 20, 100));
    assert_eq!(e.class, RedisErrorClass::Decode, "19 digits are not a valid count");
    let e = fault(b"*999999999999999999\r\n", &ReplyCaps::data(1 << 20, 100));
    assert_eq!(e.class, RedisErrorClass::Limit);
    let e = fault(b"*999999999999999999\r\n", &control());
    assert_eq!(e.class, RedisErrorClass::Decode);
    // Each item counts 51 bytes at least (3 on the wire and REPLY_ITEM_BYTES): a count of 1,000,000 is above
    // 4 MiB, and it is refused at once.
    let e = fault(b"*1000000\r\n:1\r\n", &control());
    assert_eq!(e.class, RedisErrorClass::Decode);
    // A count that the cap can hold gets a reserve of 1,024 items, and then the input ends: a fault of the link.
    let e = fault(b"*80000\r\n:1\r\n", &control());
    assert_eq!(e.class, RedisErrorClass::Network);
}

#[test]
fn chunked_reads_give_the_same_replies_as_one_read() {
    let mut wire = Vec::new();
    wire.extend_from_slice(b"+OK\r\n:42\r\n$5\r\nhello\r\n*3\r\n$1\r\na\r\n*2\r\n:1\r\n$-1\r\n-ERR x\r\n$0\r\n\r\n");
    let whole = decode_chunked(&wire, usize::MAX, &control());
    assert!(whole.error.is_none());
    assert_eq!(whole.replies.len(), 5);
    for chunk in [1, 2, 3, 5, 7, 16, 100] {
        let c = decode_chunked(&wire, chunk, &control());
        assert_eq!(c.replies, whole.replies, "chunk {chunk}");
        assert!(c.error.is_none());
    }
    // A cut in each place gives a fault of the link, never a panic or a wrong reply.
    for cut in 1..wire.len() {
        let c = decode_chunked(&wire[..cut], 3, &control());
        if let Some(e) = &c.error {
            assert_eq!(e.class, RedisErrorClass::Network, "cut {cut}");
        }
        assert!(c.replies.len() <= 5);
    }
}

#[test]
fn a_large_reply_of_many_items_gives_the_runtime_a_turn() {
    // 10,000 items: the reader passes the count of 4,096 twice. The reply is right.
    let mut wire = b"*10000\r\n".to_vec();
    for i in 0..10_000 {
        wire.extend(format!(":{i}\r\n").into_bytes());
    }
    let run = decode_chunked(&wire, 1000, &ReplyCaps::data(1 << 20, 100));
    assert!(run.error.is_none());
    match &run.replies[0] {
        Reply::Array(a) => {
            assert_eq!(a.len(), 10_000);
            assert_eq!(a[9_999], Reply::Integer(9_999));
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn the_turn_of_the_runtime_lets_another_task_run_during_a_large_reply() {
    // A stream that is always ready. Without the turn every 4,096 items, the other task starves on a
    // current-thread runtime until the whole reply is read.
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let mut wire = b"*200000\r\n".to_vec();
    for _ in 0..200_000 {
        wire.extend_from_slice(b":1\r\n");
    }
    let flag = Arc::new(AtomicBool::new(false));
    let other = {
        let flag = flag.clone();
        tokio::spawn(async move { flag.store(true, Ordering::SeqCst) })
    };
    let mut stream = &wire[..];
    let mut reader = ReplyReader::new();
    let mut seen_before_end = false;
    let caps = ReplyCaps::data(10 << 20, 100);
    let fut = reader.read_reply(&mut stream, &caps);
    tokio::pin!(fut);
    // Poll the reader by hand: the first `Pending` is the turn that the reader gives.
    let mut polls = 0;
    let reply = std::future::poll_fn(|cx| {
        polls += 1;
        match fut.as_mut().poll(cx) {
            Poll::Pending => {
                seen_before_end = true;
                Poll::Pending
            }
            ready => ready,
        }
    })
    .await;
    assert!(reply.is_ok());
    assert!(seen_before_end, "the reader never gave a turn");
    assert!(polls > 40, "about 200000 / 4096 turns are expected, got {polls}");
    other.await.unwrap();
    assert!(flag.load(Ordering::SeqCst));
}

#[test]
fn two_replies_in_one_buffer_are_read_in_order_and_the_rest_is_counted() {
    let run = decode_chunked(b"+A\r\n+B\r\n", usize::MAX, &control());
    assert_eq!(run.replies, vec![Reply::simple("A"), Reply::simple("B")]);
    assert_eq!(run.unused, 0);
    // Trailing bytes that are not a reply stop the run with the fault of the next read.
    let run = decode_chunked(b"+A\r\nx", usize::MAX, &control());
    assert_eq!(run.replies.len(), 1);
    assert!(run.error.is_some());
}

/// The body of the fuzz target `redis_resp_decode` (16.16): the decoder never panics, gives the same replies
/// for any size of read, keeps the caps, and never gives an array of more than 4 levels. The mode 3 is the
/// encoder: the request reads back with the exact bytes of its key and its fields.
fn fuzz_body(data: &[u8]) {
    let Some((mode, rest)) = data.split_first() else { return };
    if mode % 4 == 3 {
        let mut raw = b"k:".to_vec();
        raw.extend_from_slice(&rest[..rest.len().min(1000)]);
        let Ok(k) = lists().check(&raw, false) else { return };
        let fields: Vec<Bytes> =
            rest.get(1000..).unwrap_or(&[]).chunks(16).take(64).map(Bytes::copy_from_slice).collect();
        let mut commands =
            vec![RedisCommand::Type { key: k.clone() }, RedisCommand::GetRange { key: k.clone(), end: 9 }];
        if !fields.is_empty() {
            commands.push(RedisCommand::HmGet { key: k, fields: fields.clone() });
        }
        let parsed = parse_commands(&encode_pipeline(&commands).unwrap()).unwrap();
        assert_eq!(parsed.len(), commands.len());
        assert!(parsed.iter().all(|a| a.contains(&raw)));
        if !fields.is_empty() {
            for (i, f) in fields.iter().enumerate() {
                assert_eq!(parsed[2][2 + i], f.as_ref());
            }
        }
        return;
    }
    let caps = match mode % 3 {
        0 => ReplyCaps::control(),
        1 => ReplyCaps::data(1 << 16, 1 << 10),
        _ => ReplyCaps::data(0, 16),
    };
    let whole = decode_chunked(rest, usize::MAX, &caps);
    let chunk = usize::from(mode / 4) % 9 + 1;
    let split = decode_chunked(rest, chunk, &caps);
    assert_eq!(format!("{:?}", whole.replies), format!("{:?}", split.replies));
    assert_eq!(whole.error.as_ref().map(|e| (e.class, e.limit)), split.error.as_ref().map(|e| (e.class, e.limit)));
    assert!(whole.unused <= rest.len());
    fn depth(r: &Reply) -> usize {
        match r {
            Reply::Array(a) => 1 + a.iter().map(depth).max().unwrap_or(0),
            _ => 0,
        }
    }
    fn bytes(r: &Reply) -> usize {
        match r {
            Reply::Bulk(b) => b.len(),
            Reply::Array(a) => a.iter().map(bytes).max().unwrap_or(0),
            _ => 0,
        }
    }
    for r in &whole.replies {
        assert!(depth(r) <= 4);
        assert!(bytes(r) <= caps.value_bytes());
    }
}

#[test]
fn the_fuzz_body_holds_on_pseudo_random_and_mutated_input() {
    // A small generator of the test: xorshift, with a fixed seed.
    let mut state = 0x2545_f491_4f6c_dd1du64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let seeds: &[&[u8]] = &[
        b"+OK\r\n",
        b"-ERR x\r\n",
        b":12\r\n",
        b"$5\r\nhello\r\n",
        b"*2\r\n$1\r\n0\r\n*2\r\n$1\r\na\r\n$1\r\nb\r\n",
        b"*-1\r\n$-1\r\n",
        b"_\r\n",
        b"*1\r\n*1\r\n*1\r\n*1\r\n*1\r\n:1\r\n",
    ];
    for i in 0..30_000u64 {
        let mut data = vec![(i % 251) as u8];
        if i % 3 == 0 {
            let len = (next() % 64) as usize;
            data.extend((0..len).map(|_| (next() & 0xff) as u8));
        } else {
            let seed = seeds[(next() % seeds.len() as u64) as usize];
            data.extend_from_slice(seed);
            for _ in 0..(next() % 4) {
                let at = (next() % data.len() as u64) as usize;
                data[at] = b"\r\n$*:+-_0123456789"[(next() % 18) as usize];
            }
        }
        fuzz_body(&data);
    }
}
