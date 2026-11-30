// SPDX-License-Identifier: MIT OR Apache-2.0
//! Fuzz target `lookup_join` (16.16, 7.94 to 7.97).
//!
//! The input is one flag byte, then the text of two answers of ClickHouse in the format of 8.4, as for
//! `frame_decode`. A line `---` ends the first answer (frame A). The rest is frame B. In each answer, line 1
//! holds the column names, line 2 holds the type texts, and each next line is one row. Bit 0 of the flag
//! byte sets `sparse_b`. Bits 1 to 4 set `max_keys` (0 to 15) and bit 5 sets a low cap of the output size.
//! The lookup is fixed: key `k`, match `m`, fields `f` and `g`.
//!
//! Property: no input makes `extract_keys`, `join` or `without_b` panic. A fault names a row that exists, or
//! no row. A result has the rows of A, the columns of A with `f` and `g` directly after `k`, and the cells of
//! A as they were. Each cell of `f` and `g` is the cell of the row of B that has the key of the row, or null.
//! The JSON of the result is valid JSON. The result is the same in two runs.
#![no_main]

use hune_core::frame::{Frame, FrameBuilder, FrameStats, FrameValue};
use hune_core::lookup::{LookupFault, LookupSpec, canonical_key, extract_keys, join, without_b};
use libfuzzer_sys::fuzz_target;

fn build(text: &str) -> Option<Frame> {
    let mut lines = text.split('\n');
    let (names, types) = (lines.next()?, lines.next()?);
    let mut builder = FrameBuilder::from_header_lines(names, types).ok()?;
    for line in lines {
        if line.is_empty() {
            continue;
        }
        // A builder that gave an error MUST NOT be used again (8.4): stop here.
        builder.push_row(line).ok()?;
    }
    Some(builder.finish("q".to_owned(), FrameStats::default()))
}

/// Gives the canonical key text of the cell `row` of the column `name`, when it is a key.
fn key_of(frame: &Frame, name: &str, row: usize) -> Option<String> {
    let column = frame.columns.iter().find(|c| c.name == name)?;
    let value = column.value(row)?;
    canonical_key(column.kind, value).ok().flatten().map(|k| k.into_owned())
}

fn check_fault(fault: LookupFault, a_rows: usize, b_rows: usize) {
    if let LookupFault::Invalid { row: Some(row), .. } = fault {
        assert!(row >= 1 && row <= a_rows.max(b_rows) as u64, "the fault names the row {row}");
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((&flags, rest)) = data.split_first() else {
        return;
    };
    let Ok(text) = std::str::from_utf8(rest) else {
        return;
    };
    let (a_text, b_text) = text.split_once("\n---\n").unwrap_or((text, ""));
    let (Some(a), b) = (build(a_text), build(b_text)) else {
        return;
    };
    let fields = vec!["f".to_owned(), "g".to_owned()];
    let spec = LookupSpec { key: "k", match_field: "m", fields: &fields, sparse_b: flags & 1 == 1 };
    let max_keys = usize::from((flags >> 1) & 15);
    let b_rows = b.as_ref().map_or(0, |b| b.rows);
    let keys = match extract_keys(&a, &spec, max_keys) {
        Ok(keys) => keys,
        Err(fault) => {
            assert_eq!(Err(fault), extract_keys(&a, &spec, max_keys).map(|_| ()), "not deterministic");
            check_fault(fault, a.rows, b_rows);
            return;
        }
    };
    assert!(keys.len() <= max_keys);
    let mut distinct = keys.texts().to_vec();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(distinct.len(), keys.len(), "the keys are not distinct");
    let cap = if flags & 32 == 32 { 64 } else { u64::MAX };
    let out = if keys.is_empty() {
        without_b(a.clone(), &spec)
    } else {
        let Some(b) = &b else {
            return;
        };
        match join(a.clone(), &keys, b, &spec, cap) {
            Ok(out) => {
                assert_eq!(out.to_json(), join(a.clone(), &keys, b, &spec, cap).unwrap().to_json(), "not deterministic");
                out
            }
            Err(fault) => {
                check_fault(fault, a.rows, b.rows);
                if let LookupFault::TooLarge { size, limit } = fault {
                    assert!(size > limit);
                }
                return;
            }
        }
    };
    assert_eq!(out.rows, a.rows);
    assert_eq!(out.columns.len(), a.columns.len() + 2);
    let key_at = a.columns.iter().position(|c| c.name == "k").expect("the key column");
    assert_eq!(out.columns[key_at + 1].name, "f");
    assert_eq!(out.columns[key_at + 2].name, "g");
    for (i, column) in a.columns.iter().enumerate() {
        let at = if i > key_at { i + 2 } else { i };
        assert_eq!(&out.columns[at], column, "a column of A changed");
    }
    for column in &out.columns {
        assert_eq!(column.len(), a.rows);
    }
    // Each field cell is the cell of the row of B that has the key of the row, or null.
    for (slot, name) in [(key_at + 1, "f"), (key_at + 2, "g")] {
        for row in 0..a.rows {
            let got = out.columns[slot].value(row);
            let want = match (&b, key_of(&a, "k", row)) {
                (Some(b), Some(key)) if !keys.is_empty() => {
                    let from = b.columns.iter().find(|c| c.name == name);
                    let hit = (0..b.rows).find(|r| key_of(b, "m", *r).as_deref() == Some(key.as_str()));
                    match (from, hit) {
                        (Some(column), Some(r)) => column.value(r),
                        _ => Some(FrameValue::Null),
                    }
                }
                _ => Some(FrameValue::Null),
            };
            assert_eq!(got, want, "the cell {name} of the row {}", row + 1);
        }
    }
    serde_json::from_str::<serde_json::Value>(&out.to_json()).expect("the JSON of the frame is valid");
});
