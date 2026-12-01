// SPDX-License-Identifier: MIT OR Apache-2.0
//! Fuzz target `redis_resp_decode` (16.16, 8f.2, 8f.7, 8f.17).
//!
//! The first byte of the input selects the caps of a query and a mode. The rest is the input.
//!
//! - Modes 0 to 2: the decoder of RESP2 replies. The caps are the control caps (4 MiB), the caps of a query
//!   with small limits, and the caps with `max_result_bytes` 0 and `max_value_bytes` 16.
//! - Mode 3: the encoder. The rest of the input gives a key, the fields of a hash read and the cursor of a walk.
//!   The test writes each command, reads the written request again, and compares the arguments (property R12).
//!
//! Property of the decoder: no input makes it panic. Reads of any size (one byte at a time, or the whole input)
//! give the same replies and the same fault. An array has 4 levels at most, a bulk string has at most
//! `max_value_bytes` bytes, and a count of the wire never makes a large allocation. Property of the encoder:
//! each command is an array of bulk strings with the exact bytes of its key and its fields.
#![no_main]

use hune_core::redis::{KeyLists, KeyPattern, PatternUse};
use hune_source::redis::command::{Bytes, RedisCommand};
use hune_source::redis::fake_server::parse_commands;
use hune_source::redis::iface::{Reply, ReplyCaps};
use hune_source::redis::resp::{decode_chunked, encode_pipeline};
use libfuzzer_sys::fuzz_target;

fn depth(r: &Reply) -> usize {
    match r {
        Reply::Array(a) => 1 + a.iter().map(depth).max().unwrap_or(0),
        _ => 0,
    }
}

fn longest_bulk(r: &Reply) -> usize {
    match r {
        Reply::Bulk(b) => b.len(),
        Reply::Array(a) => a.iter().map(longest_bulk).max().unwrap_or(0),
        _ => 0,
    }
}

fn decoder(mode: u8, rest: &[u8]) {
    let caps = match mode % 3 {
        0 => ReplyCaps::control(),
        1 => ReplyCaps::data(1 << 16, 1 << 10),
        _ => ReplyCaps::data(0, 16),
    };
    let whole = decode_chunked(rest, usize::MAX, &caps);
    let chunk = usize::from(mode / 4) % 9 + 1;
    let split = decode_chunked(rest, chunk, &caps);
    assert_eq!(format!("{:?}", whole.replies), format!("{:?}", split.replies), "the size of a read changed the replies");
    assert_eq!(whole.error.is_some(), split.error.is_some());
    assert_eq!(whole.error.as_ref().map(|e| (e.class, e.limit)), split.error.as_ref().map(|e| (e.class, e.limit)));
    assert!(whole.unused <= rest.len());
    for r in &whole.replies {
        assert!(depth(r) <= 4, "an array has more than 4 levels");
        assert!(longest_bulk(r) <= caps.value_bytes(), "a bulk string is above the cap");
    }
}

fn encoder(rest: &[u8]) {
    let pattern = KeyPattern::parse("k:*", PatternUse::Keys).unwrap();
    let lists = KeyLists::new(vec![pattern], vec![]);
    let mut raw = b"k:".to_vec();
    raw.extend_from_slice(&rest[..rest.len().min(1000)]);
    let Ok(key) = lists.check(&raw, false) else { return };
    let tail = rest.get(1000..).unwrap_or(&[]);
    let fields: Vec<Bytes> = tail.chunks(16).take(64).map(Bytes::copy_from_slice).collect();
    let cursor = tail.iter().take(8).fold(0u64, |acc, b| (acc << 8) | u64::from(*b));
    let mut commands = vec![
        RedisCommand::Type { key: key.clone() },
        RedisCommand::Pttl { key: key.clone() },
        RedisCommand::GetRange { key: key.clone(), end: cursor },
        RedisCommand::HScan { key: key.clone(), cursor, count: 10 },
        RedisCommand::SScan { key: key.clone(), cursor, count: 10 },
        RedisCommand::LRange { key: key.clone(), start: -(cursor as i64 >> 1), stop: cursor as i64 >> 1 },
        RedisCommand::ZRange { key: key.clone(), stop: 5, rev: cursor % 2 == 0 },
    ];
    if !fields.is_empty() {
        commands.push(RedisCommand::HmGet { key, fields: fields.clone() });
    }
    let wire = encode_pipeline(&commands).expect("a closed command encodes");
    assert_eq!(wire, encode_pipeline(&commands).unwrap(), "the same input gave other bytes");
    let parsed = parse_commands(&wire).expect("the request reads back");
    assert_eq!(parsed.len(), commands.len());
    for args in &parsed {
        assert!(args.contains(&raw), "a key lost bytes");
    }
    if let Some(last) = parsed.last().filter(|_| !fields.is_empty()) {
        for (i, f) in fields.iter().enumerate() {
            assert_eq!(last[2 + i], f.as_ref(), "a field lost bytes");
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((mode, rest)) = data.split_first() else { return };
    if mode % 4 == 3 {
        encoder(rest);
    } else {
        decoder(*mode, rest);
    }
});
