#![cfg(target_os = "linux")]
// SPDX-License-Identifier: MIT OR Apache-2.0
//! LJ09 of 16.3: the join drops the frame of B before the server builds the text of the answer (7.96).
//!
//! The reservation of a lookup holds the hold of A, `2 × max_result_bytes` of S(B) and the room of the text. The frame
//! of B, the output and the text do not fit in it together. B can hold columns that `fields` does not name, so its
//! frame can be near `max_result_bytes` while the output is small. Thus [`join_owned`] takes the frame of B and the
//! keys by value and drops them before it returns.
//!
//! The workspace forbids unsafe code, so the test cannot install a counting global allocator. It reads the resident
//! memory of the process (`VmRSS`) before and after the join, as `lookup_size_memory.rs` does with `VmHWM`. A column
//! buffer of 48 MiB is above the mmap threshold of the allocator, so its drop gives its pages back at once. The kernel
//! counts the resident pages of each CPU in batches, so the bound has room for some batches. This file holds one test,
//! because the resident memory of the process is global.

use hune_core::frame::{FrameBuilder, FrameStats};
use hune_core::lookup::{LookupSpec, extract_keys, join_owned};

/// The bytes of the text of the column `blob` of B, which `fields` does not name.
const BLOB_BYTES: usize = 48 << 20;

/// A value in bytes of `/proc/self/status`, for example `VmRSS`.
fn status_bytes(field: &str) -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").expect("/proc/self/status");
    let line = status.lines().find(|l| l.starts_with(field)).unwrap_or_else(|| panic!("{field}"));
    let kb: u64 = line.split_whitespace().nth(1).and_then(|v| v.parse().ok()).expect("a number of kB");
    kb * 1024
}

#[test]
fn lj09_the_join_drops_the_frame_of_b_and_the_keys_before_the_text() {
    // B: one row with the field `email` and a column of 48 MiB that `fields` does not name. The texts of the row are
    // freed before the measure.
    let mut b = FrameBuilder::new(
        vec!["user_id".into(), "email".into(), "blob".into()],
        vec!["UInt64".into(), "String".into(), "String".into()],
    )
    .expect("header of B");
    b.push_row(&format!(r#"["7","b7@example.test","{}"]"#, "x".repeat(BLOB_BYTES))).expect("row of B");
    let stats = FrameStats { elapsed_ms: 12, read_rows: Some(1), read_bytes: Some(64), result_bytes: Some(96) };
    let b = b.finish("query-id-of-b".into(), stats);
    // A: 1,000 rows with the key 7.
    let mut a = FrameBuilder::new(vec!["user_id".into(), "n".into()], vec!["UInt64".into(), "UInt8".into()])
        .expect("header of A");
    for _ in 0..1000 {
        a.push_row(r#"["7",1]"#).expect("row of A");
    }
    let a = a.finish("query-id-of-a".into(), FrameStats::default());
    let fields = vec!["email".to_owned()];
    let spec = LookupSpec { key: "user_id", match_field: "user_id", fields: &fields, sparse_b: false };
    let keys = extract_keys(&a, &spec, 1000).expect("one key");
    let before = status_bytes("VmRSS");
    let (out, summary) = join_owned(a, keys, b, &spec, 1 << 30).expect("the join");
    let after = status_bytes("VmRSS");
    let freed = before.saturating_sub(after);
    println!("LJ09: the join frees {freed} bytes of resident memory");
    assert!(freed > (BLOB_BYTES as u64) * 2 / 3, "the frame of B is still in memory: {freed} bytes freed");
    // The answer keeps what the member `lookup` needs (7.95), and the output has the field of B.
    assert_eq!((summary.query_id.as_str(), summary.rows, summary.stats), ("query-id-of-b", 1, stats));
    assert_eq!((out.query_id.as_str(), out.rows), ("query-id-of-a", 1000));
    let names: Vec<&str> = out.columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["user_id", "email", "n"]);
}
