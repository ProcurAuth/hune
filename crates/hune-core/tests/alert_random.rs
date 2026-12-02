// SPDX-License-Identifier: MIT OR Apache-2.0
//! Seeded random properties of the expressions of an alert (32.5, AL-R01 to AL-R04).
//!
//! - AL-R01: the Math parser is total (23.16). Each text gives one tree within the limits, or one error with a code
//!   of 23.25 and a column from 1 to the length plus 1. The column is `null` only for an empty text and for a text
//!   above 1,024 bytes.
//! - AL-R02: a Math tree within the limits, printed with parentheses around each operation and with the fewest
//!   parentheses that the precedence needs, parses back to the tree. The printers are a part of the test.
//! - AL-R03: the evaluator gives the bits of a direct evaluation on `numbers` items with no labels: the operations of
//!   IEEE 754, `%` with the sign of the left operand, `round` half away from zero, `null` through each operator
//!   except the `is_` functions, and 1 or 0 for a comparison. The trees of the vectors AL-Q of 23.29 run too.
//! - AL-R04: Reduce and Resample give the value of a plain loop on series of 0 to 300 samples with NaN, infinities
//!   and `null` cells, for each function and each mode. Half of the series come from a frame (23.9).
//!
//! A seeded generator (splitmix64) gives the same cases on each platform. Run one seed again:
//! `HUNE_TEST_SEED=4242 cargo test -p hune-core --locked random_alert`. The variables `HUNE_TEST_SEEDS` (the number
//! of seeds, from 1) and `HUNE_TEST_CASES` (the cases of each seed) set a longer run for a nightly job. The default
//! is the seeds 1 to 64 with 5,000 cases each (32.5).

mod seed_threads;

use hune_core::alert::document::{ReduceFunction, ReduceMode};
use hune_core::alert::expr::RefValue;
use hune_core::alert::expr::math_eval::evaluate;
use hune_core::alert::expr::reduce::reduce_ref;
use hune_core::alert::expr::resample::resample_ref;
use hune_core::alert::frame::{Budget, LabelSet, NumbersItem, Point, SeriesItem, series_ref};
use hune_core::alert::math::{BinaryOp, Function, Node, UnaryOp, parse};
use hune_core::error::ErrorCode;
use hune_core::frame::{FrameBuilder, FrameStats};
use hune_core::limits::{MAX_MATH_BYTES, MAX_MATH_DEPTH, MAX_MATH_TOKENS};

const AL_Q: &str = include_str!("../../../tests/golden/alert/AL-Q-math.json");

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

    fn percent(&mut self, p: usize) -> bool {
        self.below(100) < p
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

fn env_number(name: &str) -> Option<u64> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

/// The seeds and the cases of each seed (32.5).
fn seeds_and_cases() -> (Vec<u64>, usize) {
    let cases = env_number("HUNE_TEST_CASES").unwrap_or(5000) as usize;
    let seeds = match env_number("HUNE_TEST_SEED") {
        Some(s) => vec![s],
        None => (1..=env_number("HUNE_TEST_SEEDS").unwrap_or(64)).collect(),
    };
    (seeds, cases)
}

#[derive(Default)]
struct Stats {
    cases: usize,
    trees: usize,
    faults: usize,
    skipped: usize,
}

impl seed_threads::Merge for Stats {
    fn merge(&mut self, o: Self) {
        self.cases += o.cases;
        self.trees += o.trees;
        self.faults += o.faults;
        self.skipped += o.skipped;
    }
}

// ------------------------------------------------------------------ the trees and their printers

const REFS: [&str; 4] = ["A", "B", "C", "Long_name_15chr"];
const BINARY: [BinaryOp; 14] = [
    BinaryOp::Or,
    BinaryOp::And,
    BinaryOp::Eq,
    BinaryOp::Ne,
    BinaryOp::Lt,
    BinaryOp::Le,
    BinaryOp::Gt,
    BinaryOp::Ge,
    BinaryOp::Add,
    BinaryOp::Sub,
    BinaryOp::Mul,
    BinaryOp::Div,
    BinaryOp::Rem,
    BinaryOp::Pow,
];

/// A number of a text: finite and not negative. The text of the tree is its shortest decimal text.
fn number(rng: &mut Rng) -> f64 {
    match rng.below(6) {
        0 => rng.below(4) as f64,
        1 => rng.below(1000) as f64 / 8.0,
        2 => *rng.pick(&[0.1, 0.5, 2.5, 1e21, 1.5e300, 5e-324, 1e-7, 123_456_789.0]),
        3 => f64::from_bits(rng.next() >> 2).abs(),
        _ => rng.below(100) as f64,
    }
}

fn ref_node(rng: &mut Rng) -> Node {
    let name = (*rng.pick(&REFS)).to_owned();
    Node::Ref(hune_core::alert::math::MathRef { name, column: 0 })
}

/// A random tree of at most `depth` levels of operations.
fn tree(rng: &mut Rng, depth: usize) -> Node {
    if depth == 0 || rng.percent(25) {
        return if rng.percent(60) { ref_node(rng) } else { Node::Number(number(rng)) };
    }
    match rng.below(10) {
        0 => Node::Unary(*rng.pick(&[UnaryOp::Neg, UnaryOp::Not]), Box::new(tree(rng, depth - 1))),
        1 => Node::Call(*rng.pick(&Function::ALL), Box::new(tree(rng, depth - 1))),
        _ => Node::Binary(*rng.pick(&BINARY), Box::new(tree(rng, depth - 1)), Box::new(tree(rng, depth - 1))),
    }
}

/// A tree with one `$REF` or more (23.16, rule 5).
fn tree_with_ref(rng: &mut Rng, depth: usize) -> Node {
    let t = tree(rng, depth);
    if refs(&t) > 0 { t } else { Node::Binary(BinaryOp::Add, Box::new(t), Box::new(ref_node(rng))) }
}

fn refs(n: &Node) -> usize {
    match n {
        Node::Number(_) => 0,
        Node::Ref(_) => 1,
        Node::Unary(_, a) | Node::Call(_, a) => refs(a),
        Node::Binary(_, l, r) => refs(l) + refs(r),
    }
}

fn nodes(n: &Node) -> usize {
    match n {
        Node::Number(_) | Node::Ref(_) => 1,
        Node::Unary(_, a) | Node::Call(_, a) => 1 + nodes(a),
        Node::Binary(_, l, r) => 1 + nodes(l) + nodes(r),
    }
}

/// A printed text with its token count and its depth of `(`.
#[derive(Default)]
struct Text {
    s: String,
    tokens: usize,
}

impl Text {
    fn token(&mut self, t: &str) {
        self.s.push_str(t);
        self.tokens += 1;
    }
}

fn leaf(n: &Node) -> Option<String> {
    match n {
        // The prefix form of a number is its shortest text (4.38, rule 9), which the grammar of 23.16 reads.
        Node::Number(_) => Some(n.to_string()),
        Node::Ref(r) => Some(format!("${}", r.name)),
        _ => None,
    }
}

fn unary_text(op: UnaryOp) -> &'static str {
    match op {
        UnaryOp::Neg => "-",
        UnaryOp::Not => "!",
    }
}

/// Prints each operation with parentheses: `((-$A) + (abs(2)))`.
fn print_full(n: &Node, out: &mut Text) {
    if let Some(t) = leaf(n) {
        out.token(&t);
        return;
    }
    match n {
        Node::Unary(op, a) => {
            out.token("(");
            out.token(unary_text(*op));
            print_full(a, out);
            out.token(")");
        }
        Node::Call(f, a) => {
            out.token(f.as_str());
            out.token("(");
            print_full(a, out);
            out.token(")");
        }
        Node::Binary(op, l, r) => {
            out.token("(");
            print_full(l, out);
            out.s.push(' ');
            out.token(op.as_str());
            out.s.push(' ');
            print_full(r, out);
            out.token(")");
        }
        Node::Number(_) | Node::Ref(_) => {}
    }
}

/// The precedence of a binary operator (23.15). `**` is 8.
fn precedence(op: BinaryOp) -> u8 {
    match op {
        BinaryOp::Or => 1,
        BinaryOp::And => 2,
        BinaryOp::Eq | BinaryOp::Ne => 3,
        BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => 4,
        BinaryOp::Add | BinaryOp::Sub => 5,
        BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem => 6,
        BinaryOp::Pow => 8,
    }
}

fn print_group(n: &Node, group: bool, out: &mut Text) {
    if group {
        out.token("(");
        print_min(n, out);
        out.token(")");
    } else {
        print_min(n, out);
    }
}

/// Prints a tree with the fewest parentheses that the grammar of 23.16 needs.
fn print_min(n: &Node, out: &mut Text) {
    if let Some(t) = leaf(n) {
        out.token(&t);
        return;
    }
    let binary_below = |x: &Node, p: u8| matches!(x, Node::Binary(op, ..) if precedence(*op) < p);
    match n {
        Node::Call(f, a) => {
            out.token(f.as_str());
            out.token("(");
            print_min(a, out);
            out.token(")");
        }
        // `unary = ( "-" / "!" ) unary / power`: a binary operation other than `**` needs `(`.
        Node::Unary(op, a) => {
            out.token(unary_text(*op));
            print_group(a, binary_below(a, 8), out);
        }
        // `power = primary [ "**" unary ]`: the base is a primary, the exponent a unary.
        Node::Binary(BinaryOp::Pow, l, r) => {
            print_group(l, !matches!(**l, Node::Number(_) | Node::Ref(_) | Node::Call(..)), out);
            out.s.push(' ');
            out.token("**");
            out.s.push(' ');
            print_group(r, binary_below(r, 8), out);
        }
        // Left associative: the left operand needs `(` below the precedence, the right operand at it too.
        Node::Binary(op, l, r) => {
            let p = precedence(*op);
            print_group(l, binary_below(l, p), out);
            out.s.push(' ');
            out.token(op.as_str());
            out.s.push(' ');
            print_group(r, binary_below(r, p + 1), out);
        }
        Node::Number(_) | Node::Ref(_) => {}
    }
}

/// The deepest nest of `(` in a text.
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

// ------------------------------------------------------------------ AL-R01

/// The pieces of the texts of AL-R01.
const PIECES: &[&str] = &[
    "0",
    "1",
    "7",
    "42",
    "007",
    "1.5",
    "2e3",
    "1e400",
    "1e-400",
    "1e",
    "5.",
    ".5",
    "0x1F",
    "1_000",
    "$",
    "$A",
    "$B",
    "$C",
    "$Long_name_15chr",
    "$A_very_long_name_x",
    "$1A",
    "${A}",
    "+",
    "-",
    "*",
    "/",
    "%",
    "**",
    "<",
    "<=",
    ">",
    ">=",
    "==",
    "!=",
    "!",
    "&&",
    "||",
    "=",
    "&",
    "|",
    "(",
    "(",
    ")",
    ")",
    "abs",
    "ceil",
    "floor",
    "round",
    "log",
    "is_nan",
    "is_inf",
    "is_null",
    "is_number",
    "inf",
    "nan",
    "Abs",
    "_x",
    ".",
    "e",
    "E",
    " ",
    " ",
    " ",
    "\t",
    "é",
    "中",
    "\u{2028}",
    "\u{1f600}",
    ",",
    "{",
];

fn random_text(rng: &mut Rng) -> String {
    let target = match rng.below(10) {
        0 => rng.below(4),
        1 => 1000 + rng.below(101),
        _ => rng.below(400),
    };
    let mut s = String::new();
    while s.len() < target {
        s.push_str(rng.pick(PIECES));
    }
    s
}

/// A text of a valid tree with one change: a piece added, a character removed, or nothing.
fn near_text(rng: &mut Rng) -> String {
    let mut out = Text::default();
    let depth = 1 + rng.below(8);
    let t = tree_with_ref(rng, depth);
    print_min(&t, &mut out);
    let mut s = out.s;
    match rng.below(3) {
        0 => {
            let at = (0..=s.len()).filter(|&i| s.is_char_boundary(i)).nth(rng.below(s.chars().count() + 1));
            s.insert_str(at.unwrap_or(0), rng.pick(PIECES));
        }
        1 if !s.is_empty() => {
            let at = s.char_indices().nth(rng.below(s.chars().count())).map_or(0, |(i, _)| i);
            s.remove(at);
        }
        _ => {}
    }
    s
}

fn r01_case(rng: &mut Rng, seed: u64, case: usize, stats: &mut Stats) {
    let text = if rng.percent(50) { random_text(rng) } else { near_text(rng) };
    let tag = || format!("seed {seed} case {case} text {text:?}");
    stats.cases += 1;
    match parse(&text) {
        Ok(tree) => {
            stats.trees += 1;
            assert!(!text.is_empty() && text.len() <= MAX_MATH_BYTES, "{}", tag());
            assert!(nodes(&tree.root) <= MAX_MATH_TOKENS, "{}", tag());
            assert!(paren_depth(&text) <= MAX_MATH_DEPTH, "{}", tag());
            assert!(!tree.refs.is_empty(), "{}", tag());
            assert_eq!(tree.refs.len(), refs(&tree.root), "{}", tag());
        }
        Err(fault) => {
            stats.faults += 1;
            let codes = [ErrorCode::OutOfRange, ErrorCode::TooLarge, ErrorCode::TooDeep, ErrorCode::BadFormat];
            assert!(codes.contains(&fault.code), "{}: {:?}", tag(), fault.code);
            let chars = text.chars().count();
            match fault.column {
                None => assert!(
                    (text.is_empty() && fault.code == ErrorCode::OutOfRange)
                        || (text.len() > MAX_MATH_BYTES && fault.code == ErrorCode::TooLarge),
                    "{}",
                    tag()
                ),
                Some(c) => {
                    assert!(!text.is_empty() && text.len() <= MAX_MATH_BYTES, "{}", tag());
                    assert!((1..=chars + 1).contains(&(c as usize)), "{}: column {c}", tag());
                }
            }
        }
    }
}

#[test]
fn random_alert_r01_the_math_parser_is_total() {
    let (seeds, cases) = seeds_and_cases();
    let stats: Stats = seed_threads::run_seeds(&seeds, |seed, stats| {
        let mut rng = Rng(seed);
        for case in 0..cases {
            r01_case(&mut rng, seed, case, stats);
        }
    });
    eprintln!("random AL-R01: {} texts, {} trees, {} faults", stats.cases, stats.trees, stats.faults);
    assert!(stats.trees * 10 >= stats.cases, "too few trees: {} of {}", stats.trees, stats.cases);
    assert!(stats.faults * 10 >= stats.cases, "too few faults: {} of {}", stats.faults, stats.cases);
}

// ------------------------------------------------------------------ AL-R02

fn within_limits(t: &Text) -> bool {
    t.s.len() <= MAX_MATH_BYTES && t.tokens <= MAX_MATH_TOKENS && paren_depth(&t.s) <= MAX_MATH_DEPTH
}

fn r02_case(rng: &mut Rng, seed: u64, case: usize, stats: &mut Stats) {
    let depth = 1 + rng.below(12);
    let t = tree_with_ref(rng, depth);
    let want = t.to_string();
    stats.cases += 1;
    for full in [true, false] {
        let mut out = Text::default();
        if full {
            print_full(&t, &mut out);
        } else {
            print_min(&t, &mut out);
        }
        if !within_limits(&out) {
            stats.skipped += 1;
            continue;
        }
        stats.trees += 1;
        let got = parse(&out.s).unwrap_or_else(|e| panic!("seed {seed} case {case} text {:?}: {e:?}", out.s));
        assert_eq!(got.root.to_string(), want, "seed {seed} case {case} text {:?}", out.s);
    }
}

#[test]
fn random_alert_r02_a_math_tree_reads_back_from_both_printers() {
    let (seeds, cases) = seeds_and_cases();
    let stats: Stats = seed_threads::run_seeds(&seeds, |seed, stats| {
        let mut rng = Rng(seed);
        for case in 0..cases {
            r02_case(&mut rng, seed, case, stats);
        }
    });
    eprintln!("random AL-R02: {} trees, {} texts parsed, {} above the limits", stats.cases, stats.trees, stats.skipped);
    assert!(stats.trees >= stats.cases, "too many texts above the limits: {} of {}", stats.skipped, 2 * stats.cases);
}

// ------------------------------------------------------------------ AL-R03

/// `round` of 23.17 with no call of `f64::round`: a half goes away from zero.
fn model_round(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    let t = x.trunc();
    // x - trunc(x) is exact for each double.
    if (x - t).abs() >= 0.5 { t + x.signum() } else { t }
}

fn flag(c: bool) -> f64 {
    if c { 1.0 } else { 0.0 }
}

/// A direct evaluation of a tree on one value for each ref: `None` is `null`.
fn model(n: &Node, values: &dyn Fn(&str) -> Option<f64>) -> Option<f64> {
    match n {
        Node::Number(v) => Some(*v),
        Node::Ref(r) => values(&r.name),
        Node::Unary(op, a) => {
            let x = model(a, values)?;
            Some(match op {
                UnaryOp::Neg => -x,
                UnaryOp::Not => flag(x == 0.0),
            })
        }
        Node::Call(f, a) => {
            let x = model(a, values);
            match (f, x) {
                (Function::IsNan, x) => Some(flag(x.is_some_and(f64::is_nan))),
                (Function::IsInf, x) => Some(flag(x.is_some_and(f64::is_infinite))),
                (Function::IsNull, x) => Some(flag(x.is_none())),
                (Function::IsNumber, x) => Some(flag(x.is_some_and(f64::is_finite))),
                (_, None) => None,
                (Function::Abs, Some(x)) => Some(if x < 0.0 || (x == 0.0 && x.is_sign_negative()) { -x } else { x }),
                (Function::Ceil, Some(x)) => Some(x.ceil()),
                (Function::Floor, Some(x)) => Some(x.floor()),
                (Function::Round, Some(x)) => Some(model_round(x)),
                (Function::Log, Some(x)) => Some(x.ln()),
            }
        }
        Node::Binary(op, l, r) => {
            let (a, b) = (model(l, values), model(r, values));
            let (a, b) = (a?, b?);
            let truthy = |x: f64| x != 0.0 || x.is_nan();
            Some(match op {
                BinaryOp::Or => flag(truthy(a) || truthy(b)),
                BinaryOp::And => flag(truthy(a) && truthy(b)),
                BinaryOp::Eq => flag(a == b),
                BinaryOp::Ne => flag(!(a == b)),
                BinaryOp::Lt => flag(a < b),
                BinaryOp::Le => flag(a <= b),
                BinaryOp::Gt => flag(a > b),
                BinaryOp::Ge => flag(a >= b),
                BinaryOp::Add => a + b,
                BinaryOp::Sub => a - b,
                BinaryOp::Mul => a * b,
                BinaryOp::Div => a / b,
                BinaryOp::Rem => {
                    let m = a % b;
                    // The sign of the remainder is the sign of the left operand (fmod).
                    assert!(m.is_nan() || m == 0.0 || m.is_sign_negative() == a.is_sign_negative());
                    m
                }
                BinaryOp::Pow => a.powf(b),
            })
        }
    }
}

fn same(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => x.to_bits() == y.to_bits() || (x.is_nan() && y.is_nan()),
        (None, None) => true,
        _ => false,
    }
}

const VALUES: [Option<f64>; 16] = [
    None,
    Some(f64::NAN),
    Some(f64::INFINITY),
    Some(f64::NEG_INFINITY),
    Some(0.0),
    Some(-0.0),
    Some(1.0),
    Some(-1.0),
    Some(2.5),
    Some(-2.5),
    Some(0.499_999_999_999_999_94),
    Some(3.0),
    Some(-7.0),
    Some(1e308),
    Some(5e-324),
    Some(0.1),
];

/// Evaluates a tree on `numbers` refs of one item with no labels, and compares it with the model.
fn check_values(tree: &Node, values: &[Option<f64>], tag: &dyn Fn() -> String) {
    let refs: Vec<(&str, RefValue)> = REFS
        .iter()
        .zip(values)
        .map(|(name, v)| (*name, RefValue::Numbers(vec![NumbersItem { labels: LabelSet::default(), value: *v }])))
        .collect();
    let lookup = |name: &str| refs.iter().find(|(n, _)| *n == name).map(|(_, v)| v);
    let got = evaluate(tree, &lookup, u64::MAX).unwrap_or_else(|e| panic!("{}: {e:?}", tag()));
    let RefValue::Numbers(items) = got else { panic!("{}: a series", tag()) };
    assert_eq!(items.len(), 1, "{}", tag());
    assert!(items[0].labels.is_empty(), "{}", tag());
    let by_name = |name: &str| REFS.iter().position(|n| *n == name).and_then(|i| values[i]);
    let want = model(tree, &by_name);
    assert!(same(items[0].value, want), "{}: got {:?}, want {want:?}", tag(), items[0].value);
}

fn r03_case(rng: &mut Rng, seed: u64, case: usize, stats: &mut Stats) {
    let depth = 1 + rng.below(8);
    let t = tree_with_ref(rng, depth);
    let values: Vec<Option<f64>> = (0..REFS.len())
        .map(|_| if rng.percent(80) { *rng.pick(&VALUES) } else { Some(f64::from_bits(rng.next())) })
        .collect();
    stats.cases += 1;
    check_values(&t, &values, &|| format!("seed {seed} case {case} tree {t} values {values:?}"));
}

#[test]
fn random_alert_r03_the_math_values_agree_with_a_model() {
    let (seeds, cases) = seeds_and_cases();
    let stats: Stats = seed_threads::run_seeds(&seeds, |seed, stats| {
        let mut rng = Rng(seed);
        for case in 0..cases {
            r03_case(&mut rng, seed, case, stats);
        }
    });
    eprintln!("random AL-R03: {} trees", stats.cases);
}

#[test]
fn the_trees_of_the_vectors_al_q_agree_with_the_model() {
    let file: serde_json::Value = serde_json::from_str(AL_Q).unwrap();
    let mut trees = 0;
    for case in file["cases"].as_array().unwrap() {
        let Ok(tree) = parse(case["text"].as_str().unwrap()) else { continue };
        trees += 1;
        for a in VALUES {
            for b in [None, Some(f64::NAN), Some(0.0), Some(2.5), Some(-1.0)] {
                for c in [None, Some(-0.0), Some(f64::INFINITY), Some(3.0)] {
                    let id = case["id"].as_str().unwrap();
                    check_values(&tree.root, &[a, b, c, None], &|| format!("{id} with {a:?} {b:?} {c:?}"));
                }
            }
        }
    }
    assert_eq!(trees, 15);
}

// ------------------------------------------------------------------ AL-R04

const FUNCTIONS: [ReduceFunction; 6] = [
    ReduceFunction::Last,
    ReduceFunction::Mean,
    ReduceFunction::Min,
    ReduceFunction::Max,
    ReduceFunction::Total,
    ReduceFunction::Count,
];
const WINDOWS: [u64; 6] = [1_000, 5_000, 60_000, 300_000, 3_600_000, 86_400_000];

/// A plain loop of 23.14 on the samples of one item.
fn model_reduce(samples: &[f64], f: ReduceFunction, mode: ReduceMode) -> Option<f64> {
    let kept: Vec<f64> = match mode {
        ReduceMode::Strict => samples.to_vec(),
        ReduceMode::DropNonNumeric => samples.iter().copied().filter(|v| v.is_finite()).collect(),
    };
    if kept.is_empty() {
        return if f == ReduceFunction::Count { Some(0.0) } else { None };
    }
    if kept.iter().any(|v| !v.is_finite()) {
        return Some(f64::NAN);
    }
    let mut total = kept[0];
    let (mut low, mut high) = (kept[0], kept[0]);
    for &v in &kept[1..] {
        total += v;
        if v < low {
            low = v;
        }
        if v > high {
            high = v;
        }
    }
    Some(match f {
        ReduceFunction::Last => kept[kept.len() - 1],
        ReduceFunction::Mean => total / kept.len() as f64,
        ReduceFunction::Min => low,
        ReduceFunction::Max => high,
        ReduceFunction::Total => total,
        ReduceFunction::Count => kept.len() as f64,
    })
}

/// A plain loop of 23.18: the window of each sample from its whole millisecond, then the strict function.
fn model_resample(points: &[Point], w: u64, f: ReduceFunction) -> Vec<Point> {
    let mut out: Vec<(i64, Vec<f64>)> = Vec::new();
    for p in points {
        let k = (p.time_ms.floor() as i64).div_euclid(w as i64);
        match out.last_mut() {
            Some((last, values)) if *last == k => values.push(p.value),
            _ => out.push((k, vec![p.value])),
        }
    }
    out.into_iter()
        .map(|(k, values)| Point {
            time_ms: (k * w as i64) as f64,
            value: model_reduce(&values, f, ReduceMode::Strict).expect("a window with a sample"),
        })
        .collect()
}

/// A cell of a series: a value, or `null` (no sample).
fn cell(rng: &mut Rng) -> Option<f64> {
    match rng.below(12) {
        0 => None,
        1 => Some(f64::NAN),
        2 => Some(f64::INFINITY),
        3 => Some(f64::NEG_INFINITY),
        4 => Some(f64::MAX),
        5 => Some(-0.0),
        _ => Some((rng.below(2001) as f64 - 1000.0) / 4.0),
    }
}

/// A series item from the cells, as a frame of 7.16 through the rule of 23.9, or directly.
fn series_of(cells: &[(i64, Option<f64>)], frame: bool) -> SeriesItem {
    if !frame {
        let points = cells.iter().filter_map(|&(t, v)| v.map(|value| Point { time_ms: t as f64 / 2.0, value }));
        return SeriesItem { labels: LabelSet::default(), points: points.collect() };
    }
    let mut b = FrameBuilder::new(
        vec!["t".into(), "host".into(), "v".into()],
        vec!["DateTime64(9)".into(), "String".into(), "Float64".into()],
    )
    .unwrap();
    for &(t, v) in cells {
        // t is in units of 0.5 ms and is not negative in a frame: the seconds have 4 decimals.
        let text = match v {
            None => "null".to_owned(),
            Some(v) if v.is_nan() => "\"nan\"".to_owned(),
            Some(v) if v == f64::INFINITY => "\"inf\"".to_owned(),
            Some(v) if v == f64::NEG_INFINITY => "\"-inf\"".to_owned(),
            Some(v) => format!("{v:?}"),
        };
        let row = format!("[{}.{:04},\"x\",{text}]", t / 2000, (t % 2000) * 5);
        b.push_row(&row).unwrap_or_else(|e| panic!("{row}: {e}"));
    }
    let f = b.finish("q".into(), FrameStats::default());
    let budget = Budget { max_series: 1, max_cells: 1_000_000, cells_before: 0 };
    let mut items = series_ref(&f, &budget).unwrap();
    items.pop().unwrap_or(SeriesItem { labels: LabelSet::default(), points: Vec::new() })
}

fn r04_case(rng: &mut Rng, seed: u64, case: usize, stats: &mut Stats) {
    let frame = rng.percent(50);
    let n = rng.below(301);
    // Times in units of 0.5 ms that increase strictly. A frame starts at 0, a direct series can start before the
    // epoch.
    let mut t: i64 = if frame { rng.below(1_000_000) as i64 } else { rng.below(2_000_000_000) as i64 - 1_000_000_000 };
    let mut cells = Vec::with_capacity(n);
    for _ in 0..n {
        cells.push((t, cell(rng)));
        t += 1 + *rng.pick(&[0, 1, 1_999, 120_000, 600_000, 7_200_000]) as i64 + rng.below(3) as i64;
    }
    let item = series_of(&cells, frame);
    let tag = || format!("seed {seed} case {case} frame {frame} cells {cells:?}");
    // R1: the samples are the cells that are not null, in time order.
    let samples: Vec<f64> = cells.iter().filter_map(|c| c.1).collect();
    assert_eq!(item.points.len(), samples.len(), "{}", tag());
    stats.cases += 1;
    let items = [item];
    for f in FUNCTIONS {
        for mode in [ReduceMode::Strict, ReduceMode::DropNonNumeric] {
            let got = reduce_ref(&items, f, mode);
            assert!(same(got[0].value, model_reduce(&samples, f, mode)), "{} {f} {mode}", tag());
        }
        let w = *rng.pick(&WINDOWS);
        let got = resample_ref(&items, w, f);
        let want = model_resample(&items[0].points, w, f);
        assert_eq!(got[0].points.len(), want.len(), "{} {f} {w}", tag());
        for (p, q) in got[0].points.iter().zip(&want) {
            assert_eq!(p.time_ms.to_bits(), q.time_ms.to_bits(), "{} {f} {w}", tag());
            assert_eq!(p.time_ms.rem_euclid(w as f64), 0.0, "{} {f} {w}", tag());
            assert!(same(Some(p.value), Some(q.value)), "{} {f} {w}", tag());
        }
    }
}

#[test]
fn random_alert_r04_reduce_and_resample_agree_with_a_model() {
    let (seeds, cases) = seeds_and_cases();
    let stats: Stats = seed_threads::run_seeds(&seeds, |seed, stats| {
        let mut rng = Rng(seed);
        for case in 0..cases {
            r04_case(&mut rng, seed, case, stats);
        }
    });
    eprintln!("random AL-R04: {} series", stats.cases);
}
