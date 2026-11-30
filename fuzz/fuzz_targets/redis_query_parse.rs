// SPDX-License-Identifier: MIT OR Apache-2.0
//! Fuzz target `redis_query_parse` (16.16, 7.81 to 7.89, 7.88).
//!
//! The first byte of the input selects a reader, and the rest is its input.
//!
//! - 0: the text of a query. The parser (7.81), the checks at save (7.89) and the expansion (7.87) read it, with
//!   a fixed source: the lists `keys` and `redact` and a request with hostile values.
//! - 1: the bytes of the reply of INFO for each section. The reader (7.84) and the frame of `info` read them.
//! - 2: a number text, a decode of bytes in both modes, a slow log entry and the score of a sorted set (7.88).
//!
//! Properties: no input makes a reader panic. The checks at save and the expansion agree: a text that the save
//! accepts has no fault of the document at run time, except a literal key or a duplicate that the lists decide.
//! A text T1 reads back to a tree that the writer gives again as the same text. Each key of a plan matches the
//! lists (PR3). A number cell is valid JSON for `serde_json`.
#![no_main]

use hune_core::frame::FrameStats;
use hune_core::redis::pattern::{KeyPattern, PatternUse};
use hune_core::redis::{
    FrameCaps, InfoPlan, InfoSection, KeyLists, ListBuilder, ListRange, RedisExpandError, RedisExpandRequest,
    RedisPlan, SaveContext, SlowlogEntry, ValueMode, ZSetBuilder, info_frame, number_cell, parse_info, prepare,
    save_checks, slowlog_frame,
};
use hune_core::redis::json::{parse_text, to_query_json};
use hune_core::sql::{RequestValues, SqlUse, TextValueType, VariableDef, resolve_values};
use libfuzzer_sys::fuzz_target;

fn lists() -> KeyLists {
    let keys = ["rpc:ban:*", "rpc:token:*", "hb:*", "board:daily"]
        .iter()
        .filter_map(|p| KeyPattern::parse(p, PatternUse::Keys).ok())
        .collect();
    let redact = ["rpc:token:*"].iter().filter_map(|p| KeyPattern::parse(p, PatternUse::Redact).ok()).collect();
    KeyLists::new(keys, redact)
}

fn variables() -> Vec<VariableDef> {
    vec![
        VariableDef::text("host", TextValueType::Text),
        VariableDef::query("hosts", true, true, None),
        VariableDef::query("one", false, false, None),
    ]
}

fn caps() -> FrameCaps {
    FrameCaps { max_rows: 100, max_result_bytes: 1 << 20, rows_from_ceiling: false }
}

fn query(text: &str) {
    let defs = variables();
    let l = lists();
    let saved = save_checks(&[text], &SaveContext { variables: &defs, lists: &l, usage: SqlUse::Panel });
    for host in ["hb:x", "$__from", "rpc:token:1", "x\",\"limit\":1", "*"] {
        let mut request = RequestValues::new();
        request.insert("host", false, &[host]);
        request.insert("hosts", false, &["hb:a", "$b"]);
        request.insert("one", false, &["board:daily"]);
        let Ok(values) = resolve_values(&defs, &request) else { return };
        let run = prepare(&[text], &RedisExpandRequest { values: &values }, &l);
        if saved.faults.is_empty()
            && let Err(RedisExpandError::Invalid(i)) = &run
        {
            assert!(
                matches!(i.kind, hune_core::redis::InvalidKind::Reference | hune_core::redis::InvalidKind::Grammar),
                "the save accepts a text that the run refuses: {i}"
            );
        }
        if let Ok(p) = &run {
            let t1 = parse_text(&p.t1_json).expect("T1 does not read back").value;
            assert_eq!(to_query_json(&t1), p.t1_json, "T1 is not a fixed point of the writer");
            if let RedisPlan::Get(g) = &p.plan {
                for k in &g.keys {
                    assert!(l.check(k.as_bytes(), false).is_ok(), "a key of the plan breaks PR3");
                }
            }
        }
    }
}

fn info(bytes: &[u8]) {
    let Some((section, reply)) = bytes.split_first() else { return };
    let section = InfoSection::ALL[usize::from(*section) % InfoSection::ALL.len()];
    let parsed = parse_info(section, reply);
    let plan = InfoPlan { section, fields: None };
    let frame = info_frame(&plan, reply, caps(), "q".to_owned(), FrameStats::default());
    if let Ok(entries) = &parsed
        && let Ok(f) = &frame
    {
        assert_eq!(f.rows, entries.len(), "one row for each field");
    }
    assert_eq!(parsed.is_ok(), parse_info(section, reply).is_ok(), "the reader is not deterministic");
}

fn values(bytes: &[u8]) {
    if let Some(cell) = number_cell(bytes) {
        let s = String::from_utf8(bytes.to_vec()).unwrap_or_default();
        assert!(
            serde_json::from_str::<serde_json::Value>(&cell).is_ok(),
            "a number cell is not JSON: {cell} for {s}"
        );
    }
    let l = lists();
    let Ok(key) = l.check(b"hb:k", true) else { return };
    for mode in [ValueMode::Text, ValueMode::Base64] {
        let mut b = ListBuilder::new(&key, ListRange::Last(3), mode, 1, caps());
        let _ = b.push(bytes);
        let mut z = ZSetBuilder::new(&key, mode, caps());
        let _ = z.push(bytes, bytes);
        let _ = z.finish("q".to_owned(), FrameStats::default());
    }
    let head: i64 = bytes.iter().take(8).fold(0, |a, b| a.wrapping_mul(31).wrapping_add(i64::from(*b)));
    if let Ok(e) = SlowlogEntry::from_reply(head, head.rem_euclid(300_000_000_000), head, Some(bytes)) {
        let _ = slowlog_frame(&[e], caps(), "q".to_owned(), FrameStats::default());
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((mode, rest)) = data.split_first() else { return };
    match mode % 3 {
        0 => {
            if let Ok(text) = std::str::from_utf8(rest) {
                query(text);
            }
        }
        1 => info(rest),
        _ => values(rest),
    }
});
