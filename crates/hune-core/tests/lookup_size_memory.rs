#![cfg(target_os = "linux")]
// SPDX-License-Identifier: MIT OR Apache-2.0
//! LJ09 of 16.3: the size check of a lookup builds no cell of the output (7.96).
//!
//! A frame of 1,000 rows of A with one key and one row of B with a text of 32 MiB give an output of about 32 GiB. The
//! join refuses it with `TooLarge` before it builds a cell. One cell of this output has 32 MiB.
//!
//! The workspace forbids unsafe code, so the test cannot install a counting global allocator. It reads the peak resident
//! memory of the process (`VmHWM`) instead, as `param_bind_alloc.rs` does. It sets the peak back to the resident memory
//! with `/proc/self/clear_refs` (Linux 4.0 and later), calls the join one time, and compares the peak with the resident
//! memory before the call. The kernel counts the resident pages of each CPU in batches, so the bound has room for some
//! batches. This file holds one test, because the peak of the process is global.

use hune_core::frame::{FrameBuilder, FrameStats};
use hune_core::lookup::{LookupFault, LookupSpec, extract_keys, join};

/// The bytes of the text of the cell of B.
const CELL_BYTES: usize = 32 << 20;

/// A value in bytes of `/proc/self/status`, for example `VmRSS` or `VmHWM`.
fn status_bytes(field: &str) -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").expect("/proc/self/status");
    let line = status.lines().find(|l| l.starts_with(field)).unwrap_or_else(|| panic!("{field}"));
    let kb: u64 = line.split_whitespace().nth(1).and_then(|v| v.parse().ok()).expect("a number of kB");
    kb * 1024
}

#[test]
fn lj09_a_cell_of_32_mib_and_1000_rows_of_a_are_refused_with_no_cell_built() {
    // B: one row whose text has 32 MiB. The texts of the row are freed before the measure.
    let mut b = FrameBuilder::new(vec!["user_id".into(), "blob".into()], vec!["UInt64".into(), "String".into()])
        .expect("header of B");
    b.push_row(&format!(r#"["7","{}"]"#, "x".repeat(CELL_BYTES))).expect("row of B");
    let b = b.finish("b".into(), FrameStats::default());
    // A: 1,000 rows with the key 7.
    let mut a = FrameBuilder::new(vec!["user_id".into(), "n".into()], vec!["UInt64".into(), "UInt8".into()])
        .expect("header of A");
    for _ in 0..1000 {
        a.push_row(r#"["7",1]"#).expect("row of A");
    }
    let a = a.finish("q".into(), FrameStats::default());
    let fields = vec!["blob".to_owned()];
    let spec = LookupSpec { key: "user_id", match_field: "user_id", fields: &fields, sparse_b: false };
    let keys = extract_keys(&a, &spec, 1000).expect("one key");
    // The lower `max_result_bytes` of S(A) and S(B): a cap far above one cell and far below the output.
    let cap: u64 = 256 << 20;
    // `5` sets the peak of the process back to its resident memory now.
    std::fs::write("/proc/self/clear_refs", "5").expect("/proc/self/clear_refs");
    let before = status_bytes("VmRSS");
    let result = join(a, &keys, &b, &spec, cap);
    let peak = status_bytes("VmHWM");
    match result {
        Err(LookupFault::TooLarge { size, limit }) => {
            assert_eq!(limit, cap);
            assert!(size > 1000 * CELL_BYTES as u64, "the size counts each cell of the output: {size}");
        }
        other => panic!("the size check must refuse the output: {:?}", other.map(|f| f.rows)),
    }
    let grown = peak.saturating_sub(before);
    println!("LJ09: the refused join of 1,000 rows and a cell of 32 MiB grows the peak by {grown} bytes");
    // A build of one cell of the output takes 32 MiB.
    assert!(grown < 4 << 20, "the peak grows by {grown} bytes");
}
