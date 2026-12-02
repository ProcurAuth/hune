#![cfg(target_os = "linux")]
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The memory of a Math expression is bounded by `alerting.max_cells` (23.23, B3 and B4) and by the label sets of its
//! refs, not by the copies that its text makes.
//!
//! `**` nests to the right with no `(` (23.16, P3), so `abs($A) ** abs($A) ** ...` holds one copy of A for each
//! `abs($A)` on the left while it computes the right side: 51 copies in 256 tokens. Two cases:
//!
//! - Labels: 100 items with a label value of 64 KiB and 10 points. A copy of an item shares its label set, so the 51
//!   copies add their points only. The chain fits in the budget, and the peak grows by far less than the labels of A.
//! - Points: one item with 200,000 points (3.2 MB) and `alerting.max_cells` = 1,000,000. The budget refuses the chain
//!   with `too_many_cells` before the copy that passes it, so the peak grows by at most 16 bytes for each cell of the
//!   budget (29.4), not by 51 copies of A.
//!
//! The workspace forbids unsafe code, so the test cannot install a counting global allocator. It reads the peak resident
//! memory of the process (`VmHWM`), as `lookup_size_memory.rs` does. It sets the peak back to the resident memory with
//! `/proc/self/clear_refs` (Linux 4.0 and later) before each case. This file holds one test, because the peak of the
//! process is global.

use hune_core::alert::expr::{Budgets, Evaluation, RefValue, RunCode, RunFault};
use hune_core::alert::frame::{LabelSet, Point, SeriesItem};
use hune_core::alert::{Expression, ExpressionBody};

/// The bytes of the label value of each item of the first case.
const LABEL_BYTES: usize = 64 << 10;

/// A value in bytes of `/proc/self/status`, for example `VmRSS` or `VmHWM`.
fn status_bytes(field: &str) -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").expect("/proc/self/status");
    let line = status.lines().find(|l| l.starts_with(field)).unwrap_or_else(|| panic!("{field}"));
    let kb: u64 = line.split_whitespace().nth(1).and_then(|v| v.parse().ok()).expect("a number of kB");
    kb * 1024
}

fn chain() -> Expression {
    let text = ["abs($A)"; 51].join(" ** ");
    let tree = hune_core::alert::math::parse(&text).expect("a text of 254 tokens");
    Expression { expr_ref: "B".to_owned(), body: ExpressionBody::Math { expression: text, tree } }
}

fn points(n: u32) -> Vec<Point> {
    (0..n).map(|i| Point { time_ms: 1000.0 * f64::from(i), value: -2.0 }).collect()
}

/// Runs the chain on A, and gives the result and the growth of the peak resident memory during the run.
fn run_chain(budgets: Budgets, a: RefValue) -> (Result<(), RunFault>, u64) {
    let mut run = Evaluation::new(budgets);
    run.add_ref("A", a).expect("A fits");
    let math = chain();
    // `5` sets the peak of the process back to its resident memory now.
    std::fs::write("/proc/self/clear_refs", "5").expect("/proc/self/clear_refs");
    let before = status_bytes("VmRSS");
    let result = run.add_expression(&math);
    let peak = status_bytes("VmHWM");
    (result, peak.saturating_sub(before))
}

#[test]
fn a_chain_of_51_copies_holds_the_budget_and_shares_the_label_sets() {
    // Labels: 100 items, 6.4 MiB of label values, 1,100 cells.
    let items: Vec<SeriesItem> = (0..100)
        .map(|i| SeriesItem {
            labels: LabelSet::from_pairs([("blob".to_owned(), format!("{i:03}{}", "x".repeat(LABEL_BYTES)))])
                .expect("one label"),
            points: points(10),
        })
        .collect();
    let label_bytes = (100 * LABEL_BYTES) as u64;
    let (result, grown) = run_chain(Budgets { max_series: 1000, max_cells: 1_000_000 }, RefValue::Series(items));
    println!("labels: the chain of 51 copies grows the peak by {grown} bytes; A has {label_bytes} bytes of labels");
    result.expect("51 x 1,100 cells fit in the budget");
    // 51 copies of the labels take 326 MiB. 51 copies of the items and their points take about 1 MiB.
    assert!(grown < label_bytes / 2, "the peak grows by {grown} bytes");

    // Points: one item of 200,000 points. The room of the budget is 800,000 cells, 12.8 MB.
    let max_cells = 1_000_000_u64;
    let one = vec![SeriesItem {
        labels: LabelSet::from_pairs([("host".to_owned(), "a".to_owned())]).expect("one label"),
        points: points(199_999),
    }];
    let (result, grown) = run_chain(Budgets { max_series: 1000, max_cells }, RefValue::Series(one));
    println!("points: the refused chain grows the peak by {grown} bytes; the budget is {} bytes", max_cells * 16);
    assert_eq!(result, Err(RunFault::at(RunCode::TooManyCells, "B")));
    // 51 copies of A take 163 MB.
    assert!(grown < max_cells * 16 + (4 << 20), "the peak grows by {grown} bytes");
}
