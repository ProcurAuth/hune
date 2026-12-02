// SPDX-License-Identifier: MIT OR Apache-2.0
//! Fuzz target `alert_math` (32.12, AL-F01; 23.15 to 23.17, 23.23).
//!
//! Input: a list of refs, a line end, then a Math text. The list holds names that blanks separate. An input with no
//! line end is a text, with the refs `A`, `B` and `C`.
//!
//! Property: the parser does not panic and does not loop. The result is a tree within the limits of 23.23 (at most
//! `MAX_MATH_TOKENS` nodes and a depth of `(` of `MAX_MATH_DEPTH` at most, with one `$REF` or more), or one error.
//! The column of an error is in the text or just after it. It is absent only for an empty text and for a text above
//! `MAX_MATH_BYTES` bytes. The evaluation of a tree on random `numbers` and `series` refs ends with a value that is
//! not a scalar, or with `label_join_ambiguous`. A value has at most as many items as the largest ref (23.15), and
//! two runs give the same result. A room of cells that is smaller gives the same result or `too_many_cells`, never
//! another value (23.23, B4 and B7).
#![no_main]

use hune_core::alert::expr::RefValue;
use hune_core::alert::expr::math_eval::{EvalFault, evaluate};
use hune_core::alert::frame::{LabelSet, NumbersItem, Point, SeriesItem};
use hune_core::alert::math::{Node, parse};
use hune_core::document::is_valid_query_ref;
use hune_core::limits::{MAX_MATH_BYTES, MAX_MATH_DEPTH, MAX_MATH_TOKENS};
use libfuzzer_sys::fuzz_target;

/// The label sets of the random refs: names with one value or another, and the empty set.
const SETS: [&[(&str, &str)]; 8] = [
    &[],
    &[("host", "a")],
    &[("host", "b")],
    &[("dc", "x"), ("host", "a")],
    &[("dc", "y"), ("host", "a")],
    &[("dc", "x")],
    &[("dc", "x"), ("host", "b")],
    &[("job", "api")],
];

const VALUES: [Option<f64>; 8] =
    [None, Some(f64::NAN), Some(f64::INFINITY), Some(-0.0), Some(0.0), Some(1.0), Some(-2.5), Some(1e308)];

/// splitmix64, seeded from the bytes of the input.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn label_set(pairs: &[(&str, &str)]) -> LabelSet {
    LabelSet::from_pairs(pairs.iter().map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))).expect("distinct names")
}

/// A ref of 0 to 4 items with distinct label sets: `numbers`, or `series` with 0 to 3 points.
fn random_ref(rng: &mut Rng) -> RefValue {
    let mut sets: Vec<usize> = Vec::new();
    for _ in 0..rng.below(5) {
        let s = rng.below(SETS.len());
        if !sets.contains(&s) {
            sets.push(s);
        }
    }
    if rng.below(2) == 0 {
        let items = sets.iter().map(|&s| NumbersItem { labels: label_set(SETS[s]), value: VALUES[rng.below(8)] });
        RefValue::Numbers(items.collect())
    } else {
        let items = sets.iter().map(|&s| {
            let mut t = 0.0;
            let points = (0..rng.below(4))
                .filter_map(|_| {
                    t += (1 + rng.below(2)) as f64 * 60_000.0;
                    VALUES[rng.below(8)].map(|value| Point { time_ms: t, value })
                })
                .collect();
            SeriesItem { labels: label_set(SETS[s]), points }
        });
        RefValue::Series(items.collect())
    }
}

fn nodes(n: &Node) -> usize {
    match n {
        Node::Number(_) | Node::Ref(_) => 1,
        Node::Unary(_, a) | Node::Call(_, a) => 1 + nodes(a),
        Node::Binary(_, l, r) => 1 + nodes(l) + nodes(r),
    }
}

fn paren_depth(text: &str) -> usize {
    let (mut depth, mut deepest) = (0_usize, 0);
    for c in text.chars() {
        match c {
            '(' => {
                depth += 1;
                deepest = deepest.max(depth);
            }
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    deepest
}

/// The bits of a value, so that two NaN compare equal.
fn bits(v: &Result<RefValue, EvalFault>) -> String {
    format!("{v:?}")
}

fuzz_target!(|data: &[u8]| {
    let Ok(input) = std::str::from_utf8(data) else { return };
    let (list, text) = input.split_once('\n').unwrap_or(("A B C", input));
    let names: Vec<&str> = list.split(' ').filter(|n| is_valid_query_ref(n)).collect();
    let tree = match parse(text) {
        Err(fault) => {
            match fault.column {
                None => assert!(text.is_empty() || text.len() > MAX_MATH_BYTES, "no column: {fault:?}"),
                Some(c) => {
                    assert!(!text.is_empty() && text.len() <= MAX_MATH_BYTES);
                    assert!((1..=text.chars().count() + 1).contains(&(c as usize)), "column {c}");
                }
            }
            return;
        }
        Ok(tree) => tree,
    };
    assert!(!text.is_empty() && text.len() <= MAX_MATH_BYTES);
    assert!(nodes(&tree.root) <= MAX_MATH_TOKENS);
    assert!(paren_depth(text) <= MAX_MATH_DEPTH);
    assert!(!tree.refs.is_empty());
    // Rule 4 of 23.16: each $REF names a ref of the list. Else the save refuses the text, and no run reads it.
    if tree.refs.iter().any(|r| !names.contains(&r.name.as_str())) {
        return;
    }
    let seed = data.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3));
    let mut rng = Rng(seed);
    let refs: Vec<(&str, RefValue)> = names.iter().map(|n| (*n, random_ref(&mut rng))).collect();
    let lookup = |name: &str| refs.iter().find(|(n, _)| *n == name).map(|(_, v)| v);
    let first = evaluate(&tree.root, &lookup, u64::MAX);
    assert_ne!(first, Err(EvalFault::Internal), "a tree whose refs exist has a value");
    assert_ne!(first, Err(EvalFault::TooManyCells), "no room is above u64::MAX");
    if let Ok(value) = &first {
        let largest = refs.iter().map(|(_, v)| v.items()).max().unwrap_or(0);
        assert!(value.items() <= largest, "{} items, the largest ref has {largest}", value.items());
    }
    assert_eq!(bits(&first), bits(&evaluate(&tree.root, &lookup, u64::MAX)), "two runs differ");
    let small = evaluate(&tree.root, &lookup, rng.next() % 64);
    if small != Err(EvalFault::TooManyCells) {
        assert_eq!(bits(&small), bits(&first), "a smaller room changes the result");
    }
});
