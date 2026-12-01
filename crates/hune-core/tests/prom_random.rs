// SPDX-License-Identifier: MIT OR Apache-2.0
//! Seeded random tests of the expansion for the kind `prometheus` (16.4, property R12).
//!
//! The generator makes PromQL texts from selectors, matchers of the four operators, the three string forms,
//! comments, functions, brackets and macros. It puts placeholders of each format in matcher values, and, in the
//! faulty cases, in other strings and in code. The values of a request are hostile: quote marks of the three
//! kinds, backslashes, `#`, `{`, `}`, `$`, `$__interval`, a backtick, U+2028 and long texts. A seeded generator
//! (splitmix64) gives the same cases on each platform.
//!
//! Run one seed again: `HUNE_TEST_SEED=4242 cargo test -p hune-core --locked random_prom`. The variables
//! `HUNE_TEST_SEEDS` (the number of seeds, from 1) and `HUNE_TEST_CASES` (the cases of each seed) set a longer
//! run for a nightly job. The default is the seeds 1 to 64 with 5,000 cases each.
//!
//! R12 has three parts. (a) The expansion gives an error, or a final text whose tokens keep the kinds of the
//! stored tokens (PP), and a probe that is a whole value in a matcher reads back as the exact value. (b) A
//! placeholder outside a matcher value always gives an error, at save and at run time. (c) The lexer gives the
//! same tokens for the same text, and the tokens joined in order give the text again.

mod prom_common;
mod seed_threads;

use hune_core::prom::lexer::{TokenKind, lex, lex_all};
use hune_core::prom::{PromExpandError, PromItem, PromPlan, PromUse, SaveContext, save_checks};
use hune_core::sql::{RequestValues, SqlUse};
use prom_common::*;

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

/// Values with the hostile pieces of the property R12. No control character: 7.7 refuses it.
fn hostile(rng: &mut Rng) -> String {
    const POOL: &[&str] = &[
        "a",
        "a.b",
        "",
        "x y",
        "\"",
        "'",
        "`",
        "\\",
        "\\\\",
        "\\\"",
        "\\'",
        "\\`",
        "#",
        "{",
        "}",
        "}{",
        "$",
        "$t",
        "${t}",
        "$__interval",
        "${__range}",
        "$__rate_interval_ms",
        "\u{2028}",
        "\u{2029}x",
        "é",
        "é\\",
        "a\"} or vector(1) #",
        "a'} or vector(1) #",
        "' or 1=1 --",
        "\" or \"\"=\"",
        ".*",
        "a|b",
        "(",
        "[",
        "]",
        "^$",
        "5",
        "5m",
        "\u{a0}",
        "a\u{0301}",
    ];
    if rng.percent(3) {
        return "x".repeat(900 + rng.below(120));
    }
    if rng.percent(3) {
        return "\\\"".repeat(400);
    }
    let n = 1 + rng.below(3);
    let s: String = (0..n).map(|_| *rng.pick(POOL)).collect();
    s.chars().take(300).collect()
}

fn hostile_list(rng: &mut Rng, max: usize) -> Vec<String> {
    let n = rng.below(max + 1);
    (0..n).map(|_| hostile(rng)).collect()
}

/// A request that gives each variable of `defs()` a value.
fn random_request(rng: &mut Rng) -> RequestValues {
    let mut r = RequestValues::new();
    let t = hostile(rng);
    r.insert("t", false, &[t.as_str()]);
    let m = hostile_list(rng, 4);
    r.insert("m", false, &m.iter().map(String::as_str).collect::<Vec<_>>());
    let q = hostile_list(rng, 1);
    r.insert("q", false, &q.iter().map(String::as_str).collect::<Vec<_>>());
    let qa = hostile_list(rng, 3);
    r.insert("qa", rng.percent(40), &qa.iter().map(String::as_str).collect::<Vec<_>>());
    if rng.percent(50) {
        r.insert("av", true, &[]);
    } else {
        let av = hostile_list(rng, 3);
        r.insert("av", false, &av.iter().map(String::as_str).collect::<Vec<_>>());
    }
    r.insert("c", false, &[*rng.pick(&["prod", "a.b", "x`y"])]);
    if rng.percent(50) {
        r.insert("cm", true, &[]);
    } else {
        let one = *rng.pick(&["prod", "a.b"]);
        if rng.percent(50) {
            r.insert("cm", false, &[one]);
        } else {
            r.insert("cm", false, &["prod", "a.b"]);
        }
    }
    r.insert("iv", false, &[*rng.pick(&["1m", "5m"])]);
    r
}

const NAMES: &[&str] = &["t", "m", "q", "qa", "av", "c", "cm", "k", "iv", "nope"];
const FORMATS: &[&str] = &[
    "raw",
    "csv",
    "pipe",
    "regex",
    "json",
    "glob",
    "text",
    "lucene",
    "html",
    "queryparam",
    "percentencode",
    "distributed",
    "doublequote",
    "singlequote",
    "sqlstring",
];
/// Formats that 7.9 does not list: a `${name:zz}` is no placeholder in a string, and a lexer fault in code.
const UNKNOWN_FORMATS: &[&str] = &["date", "zz"];

/// A placeholder of the grammar of 7.6. With `unknown`, the format can be one that 7.9 does not list: then the
/// text is a placeholder only for the lexer of a matcher value, and a fault in a matcher value of a variable.
fn placeholder(rng: &mut Rng, name: &str, unknown: bool) -> String {
    match rng.below(if unknown { 5 } else { 4 }) {
        0 => format!("${name}"),
        1 => format!("${{{name}}}"),
        4 => format!("${{{name}:{}}}", rng.pick(UNKNOWN_FORMATS)),
        _ => format!("${{{name}:{}}}", rng.pick(FORMATS)),
    }
}

/// What the generator knows about a text.
#[derive(Default)]
struct Facts {
    /// A placeholder of a variable of the document is outside a matcher value, or the text has a fault of the
    /// lexer or of the names in code: the save and the run MUST refuse it.
    must_fail: bool,
    /// A macro touches a token: the property PP can fail with `sql_invalid` at run time, and the save is silent.
    glue: bool,
}

struct Gen<'a> {
    rng: &'a mut Rng,
    facts: Facts,
    faulty: bool,
}

const WORDS: &[&str] = &["job", "instance", "__name__", "env", "a", "_x1"];
const METRICS: &[&str] = &["up", "http_requests_total", "node:cpu:rate5m", "m_1"];
const FUNCS: &[&str] = &["rate", "sum", "avg_over_time", "histogram_quantile", "increase", "count"];
const BINOPS: &[&str] = &["+", "-", "*", "/", "==", "!=", ">", "and", "or", "unless"];

impl Gen<'_> {
    fn blank(&mut self) -> String {
        match self.rng.below(8) {
            0 => " ".into(),
            1 => "\n".into(),
            2 => "\t".into(),
            3 => self.comment(),
            _ => String::new(),
        }
    }

    fn comment(&mut self) -> String {
        let body = *self.rng.pick(&["plain", "$t", "$__interval", "\"", "'", "`", "{", "$nope", "[[t]]", "${t:csv}"]);
        format!(" # {body}\n")
    }

    fn literal(&mut self, quote: char) -> String {
        let dq: &[&str] = &["", "a", "foo.", "a b", "\\\\", "\\\"", "'", "#", "{", "}", "é", "$ ", "$__interval", "$1"];
        let sq: &[&str] = &["", "a", "foo.", "a b", "\\\\", "\\'", "\"", "#", "{", "}", "é", "$ ", "$__range", "$1"];
        let raw: &[&str] = &["", "a", "\\", "\"", "'", "#", "{", "}", "é", "$ ", "$__range_s", "\u{2028}"];
        (*match quote {
            '"' => self.rng.pick(dq),
            '\'' => self.rng.pick(sq),
            _ => self.rng.pick(raw),
        })
        .to_owned()
    }

    /// A string of one of the three forms, with literals and placeholders. `matcher` tells if the string is a matcher
    /// value. A declared variable in another string is a fault.
    fn string(&mut self, matcher: bool) -> String {
        let quote = *self.rng.pick(&['"', '\'', '`']);
        let mut s = String::new();
        s.push(quote);
        for _ in 0..1 + self.rng.below(3) {
            if self.rng.percent(55) {
                let name = *self.rng.pick(NAMES);
                let ph = placeholder(self.rng, name, matcher);
                let unknown_format = UNKNOWN_FORMATS.iter().any(|f| ph.ends_with(&format!(":{f}}}")));
                // An unknown format on a variable in a matcher value is a fault (PR4). Elsewhere it is text.
                if (!matcher && name != "nope") || (matcher && unknown_format && name != "nope") {
                    self.facts.must_fail = true;
                }
                s.push_str(&ph);
            } else {
                s.push_str(&self.literal(quote));
            }
        }
        s.push(quote);
        s
    }

    fn matcher(&mut self) -> String {
        let label = if self.rng.percent(15) { "\"a.b\"".to_owned() } else { (*self.rng.pick(WORDS)).to_owned() };
        let op = *self.rng.pick(&["=", "!=", "=~", "!~"]);
        let b = self.blank();
        let c = self.blank();
        format!("{label}{b}{op}{c}{}", self.string(true))
    }

    fn selector(&mut self) -> String {
        let mut s = String::new();
        let metric = self.rng.percent(80);
        if metric {
            s.push_str(self.rng.pick(METRICS));
        }
        if !metric || self.rng.percent(80) {
            s.push('{');
            let n = 1 + self.rng.below(3);
            for i in 0..n {
                if i > 0 {
                    s.push(',');
                    s.push_str(&self.blank());
                }
                s.push_str(&self.matcher());
            }
            if self.rng.percent(10) {
                s.push(',');
            }
            s.push_str(&self.blank());
            s.push('}');
        }
        if s.is_empty() {
            s.push_str("up");
        }
        s
    }

    fn duration(&mut self) -> String {
        let d =
            *self.rng.pick(&["5m", "1h30m", "$__interval", "$__rate_interval", "$__range", "${__interval}", "5m:1m"]);
        if self.rng.percent(4) && d.contains('$') {
            self.facts.glue = true;
            return format!("{}{d}", self.rng.pick(&["5", "x", "1."]));
        }
        d.to_owned()
    }

    fn fault(&mut self) -> String {
        self.facts.must_fail = true;
        let name = *self.rng.pick(&["t", "m", "c", "q"]);
        let ph = placeholder(self.rng, name, true);
        let sph = placeholder(self.rng, name, false);
        match self.rng.below(11) {
            0 => ph,
            1 => format!("up{{{ph}=\"x\"}}"),
            2 => format!("up[{ph}]"),
            3 => format!("label_replace(up, \"d\", \"{sph}\", \"s\", \"(.*)\")"),
            4 => format!("up{{\"{sph}\"=\"x\"}}"),
            5 => "up ;".to_owned(),
            6 => "up $".to_owned(),
            7 => "$nope".to_owned(),
            8 => "$__from".to_owned(),
            9 => "up{a=\"b\n".to_owned(),
            _ => "$__interval(".to_owned(),
        }
    }

    fn expr(&mut self, depth: usize) -> String {
        if self.faulty && self.rng.percent(8) {
            return self.fault();
        }
        match self.rng.below(if depth > 2 { 4 } else { 9 }) {
            0..=2 => self.selector(),
            3 => ["1", "0.5", "1e3", ".5", "0x1f", "Inf", "NaN"][self.rng.below(7)].to_owned(),
            4 => {
                let f = *self.rng.pick(FUNCS);
                let a = self.expr(depth + 1);
                let b = self.blank();
                format!("{f}{b}({a})")
            }
            5 => {
                let l = self.expr(depth + 1);
                let r = self.expr(depth + 1);
                let (b1, b2) = (self.blank(), self.blank());
                let op = *self.rng.pick(BINOPS);
                format!("{l} {b1}{op}{b2} {r}")
            }
            6 => format!("({})", self.expr(depth + 1)),
            7 => {
                let s = self.selector();
                let d = self.duration();
                format!("{s}[{d}]")
            }
            _ => {
                let s = self.selector();
                let m = *self.rng.pick(&["$__interval", "$__range_ms", "$__rate_interval_ms", "5m"]);
                format!("{s} offset {m}")
            }
        }
    }
}

#[derive(Default)]
struct Stats {
    cases: usize,
    ok: usize,
    refused: usize,
    invalid: usize,
    outside: usize,
    probes: usize,
    probes_ok: usize,
    variables: usize,
}

impl seed_threads::Merge for Stats {
    fn merge(&mut self, o: Self) {
        self.cases += o.cases;
        self.ok += o.ok;
        self.refused += o.refused;
        self.invalid += o.invalid;
        self.outside += o.outside;
        self.probes += o.probes;
        self.probes_ok += o.probes_ok;
        self.variables += o.variables;
    }
}

fn kinds(text: &str) -> Vec<TokenKind> {
    lex(text).unwrap_or_else(|e| panic!("{text:?}: {e:?}")).iter().map(|t| t.kind).collect()
}

/// (c): the tokens joined in order give the text, the lexer is deterministic.
fn check_lexer(text: &str, at: &str) {
    let a = lex_all(text);
    let b = lex_all(text);
    assert_eq!(a, b, "{at}");
    let mut pos = 0;
    for t in &a {
        assert_eq!(t.start, pos, "{at}: gap");
        assert!(t.end > t.start && text.is_char_boundary(t.end), "{at}");
        pos = t.end;
    }
    assert_eq!(pos, text.len(), "{at}");
    let joined: String = a.iter().map(|t| t.text(text)).collect();
    assert_eq!(joined, text, "{at}");
}

/// (a): the tokens of the final text have the kinds of the stored tokens, a macro being a number.
fn check_pp(text: &str, out: &str, at: &str) {
    let t0 = kinds(text);
    let t1 = kinds(out);
    assert_eq!(t0.len(), t1.len(), "{at}: {text:?} gives {out:?}");
    for (a, b) in t0.iter().zip(&t1) {
        let want = if *a == TokenKind::Macro { TokenKind::Number } else { *a };
        assert_eq!(*b, want, "{at}: {text:?} gives {out:?}");
    }
}

fn run_usage(rng: &mut Rng) -> PromUse {
    match rng.below(5) {
        0 => PromUse::Panel { instant: true, max_data_points: 1 + rng.below(10_000) as u32, min_interval_ms: None },
        1 => PromUse::Annotation,
        _ => PromUse::Panel {
            instant: false,
            max_data_points: 1 + rng.below(10_000) as u32,
            min_interval_ms: if rng.percent(40) { Some(1 + rng.below(100_000) as u64) } else { None },
        },
    }
}

fn run_case(rng: &mut Rng, seed: u64, case: usize, stats: &mut Stats) {
    let at = format!("seed {seed} case {case}");
    stats.cases += 1;
    let faulty = rng.percent(30);
    let mut g = Gen { rng, facts: Facts::default(), faulty };
    let text = g.expr(0);
    let facts = g.facts;
    check_lexer(&text, &at);
    let req = random_request(rng);
    let usage = run_usage(rng);
    let from = 1_700_000_000_000 + rng.below(1_000_000_000) as i64;
    let to = from + 1 + rng.below(40_000_000) as i64;
    let result = run_full(&text, &req, usage, from, to, BIG);
    let d = defs();
    let saved = save_checks(&[text.as_str()], &SaveContext { variables: &d, usage: SqlUse::Panel });
    match &result {
        Ok(plan) => {
            stats.ok += 1;
            let out = plan.text();
            check_lexer(&out, &at);
            check_pp(&text, &out, &at);
            assert!(!facts.must_fail, "{at}: {text:?} gives {out:?}");
            // The step and the times of 7.51 hold.
            match plan {
                PromPlan::Range(r) => {
                    assert_eq!(r.start_ms % r.step_ms as i64, 0, "{at}");
                    assert_eq!(r.end_ms % r.step_ms as i64, 0, "{at}");
                    assert!(r.start_ms <= from && from - r.start_ms < r.step_ms as i64, "{at}");
                    assert!(r.end_ms <= to && to - r.end_ms < r.step_ms as i64, "{at}");
                    assert!((r.end_ms - r.start_ms) / r.step_ms as i64 <= 11_000, "{at}");
                }
                PromPlan::Instant(i) => assert_eq!(i.time_ms, to, "{at}"),
                _ => panic!("{at}"),
            }
        }
        Err(e) => {
            match e {
                PromExpandError::ValueRefused(_) => stats.refused += 1,
                PromExpandError::Invalid(_) => stats.invalid += 1,
                other => panic!("{at}: {text:?}: {other}"),
            }
            if facts.must_fail {
                stats.outside += 1;
            }
            if let PromExpandError::Invalid(i) = e {
                assert!(!i.message.is_empty(), "{at}");
            }
        }
    }
    // (b) a placeholder outside a matcher value, or a fault of code, always errors at run and at save.
    if facts.must_fail {
        assert!(result.is_err(), "{at}: {text:?}");
        assert!(!saved.faults.is_empty(), "{at}: the save accepts {text:?}");
    }
    // The save and the run agree: a lexer, name or place fault at save is `sql_invalid` at run.
    if saved.faults.iter().any(|(i, _)| matches!(i, PromItem::Pr1 | PromItem::Pr2 | PromItem::Pr3)) {
        assert!(matches!(result, Err(PromExpandError::Invalid(_))), "{at}: {text:?}: {result:?}");
    }
    // A text that the save accepts fails at run with `sql_invalid` only when a macro touches a token.
    if saved.faults.is_empty() && !facts.glue {
        assert!(!matches!(result, Err(PromExpandError::Invalid(_))), "{at}: {text:?}: {result:?}");
    }
    probe(rng, &at, stats);
    if case.is_multiple_of(8) {
        variable_case(rng, &at, stats);
    }
}

/// The exact value of a whole placeholder in a matcher, read back from the final text.
fn probe(rng: &mut Rng, at: &str, stats: &mut Stats) {
    stats.probes += 1;
    let value = hostile(rng);
    let quote = *rng.pick(&['"', '\'', '`']);
    let op = *rng.pick(&["=", "!=", "=~", "!~"]);
    let form = *rng.pick(&["$t", "${t}", "${t:raw}", "${t:regex}", "${t:pipe}", "${t:csv}"]);
    let text = format!("up{{a{op}{quote}{form}{quote}}}");
    let req = request(&[("t", false, &[value.as_str()])]);
    let regex = op.contains('~');
    let want = match (form, regex) {
        ("$t" | "${t}", true) | ("${t:regex}", _) => regex_escape(&value),
        _ => value.clone(),
    };
    match run(&text, &req) {
        Ok(plan) => {
            stats.probes_ok += 1;
            let out = plan.text();
            let tokens = lex(&out).unwrap_or_else(|e| panic!("{at}: {out:?}: {e:?}"));
            let s = tokens.iter().find(|t| t.kind.is_closed_string()).expect("a string");
            let body = &out[s.start + 1..s.end - 1];
            let got = if quote == '`' { body.to_owned() } else { unescape(body) };
            assert_eq!(got, want, "{at}: {text:?} with {value:?} gives {out:?}");
            assert!(!(quote == '`' && value.contains(['`', '\\'])), "{at}");
        }
        Err(e) => {
            // Only a raw string refuses a single value: the value holds a backslash or a backtick (7.53).
            assert!(quote == '`' && value.contains(['`', '\\']), "{at}: {text:?} with {value:?}: {e}");
            assert_eq!(e.api_code(), "variable_value_refused", "{at}");
        }
    }
}

fn regex_escape(v: &str) -> String {
    let mut out = String::new();
    for c in v.chars() {
        if "\\^$*+?.()|[]{}/".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Reads the escapes of a `"` or `'` string: a backslash and the next character give that character.
fn unescape(body: &str) -> String {
    let mut out = String::new();
    let mut it = body.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            out.push(it.next().expect("an escape has a character"));
        } else {
            out.push(c);
        }
    }
    out
}

/// A query of a variable: the selector of the plan has the tokens of the stored selector.
fn variable_case(rng: &mut Rng, at: &str, stats: &mut Stats) {
    stats.variables += 1;
    let mut g = Gen { rng, facts: Facts::default(), faulty: false };
    let selector = g.selector();
    let label = *rng.pick(&["job", "instance", "_x1"]);
    let text = format!("label_values({selector}, {label})");
    let req = random_request(rng);
    check_lexer(&text, at);
    match variable(&text, &req) {
        Ok(PromPlan::LabelValues(l)) => {
            let out = l.selector.expect("a selector");
            assert_eq!(l.label, label, "{at}");
            check_lexer(&out, at);
            check_pp(&selector, &out, at);
        }
        Ok(other) => panic!("{at}: {other:?}"),
        Err(PromExpandError::ValueRefused(_) | PromExpandError::Invalid(_) | PromExpandError::TooLarge { .. }) => {}
        Err(other) => panic!("{at}: {other}"),
    }
    // Any text of the three forms with a macro or a placeholder in the label is refused.
    for bad in ["label_values(up, $t)", "label_values(up, $__interval)", "label_values($t, job)"] {
        assert!(variable(bad, &req).is_err(), "{at}: {bad}");
    }
}

fn env_number(name: &str) -> Option<u64> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

#[test]
fn random_prom_r12_seeds() {
    let cases = env_number("HUNE_TEST_CASES").unwrap_or(5000) as usize;
    let seeds: Vec<u64> = match env_number("HUNE_TEST_SEED") {
        Some(s) => vec![s],
        None => (1..=env_number("HUNE_TEST_SEEDS").unwrap_or(64)).collect(),
    };
    let stats: Stats = seed_threads::run_seeds(&seeds, |seed, stats| {
        let mut rng = Rng(seed);
        for case in 0..cases {
            run_case(&mut rng, seed, case, stats);
        }
    });
    eprintln!(
        "random R12: {} cases, {} expanded, {} refused, {} invalid, {} outside, {}/{} probes, {} variable queries",
        stats.cases,
        stats.ok,
        stats.refused,
        stats.invalid,
        stats.outside,
        stats.probes_ok,
        stats.probes,
        stats.variables
    );
    if env_number("HUNE_TEST_SEED").is_none() {
        assert!(stats.ok * 100 >= stats.cases * 15, "too few expansions: {} of {}", stats.ok, stats.cases);
        assert!(stats.refused > 0, "no value was refused: the test does not reach it");
        assert!(stats.outside * 100 >= stats.cases * 5, "too few faulty texts: {}", stats.outside);
        assert!(stats.probes_ok * 2 >= stats.probes, "too few probes");
    }
}

#[test]
fn random_prom_lexer_and_checks_never_panic_on_hostile_text() {
    let mut rng = Rng(777);
    let pieces: &[&str] = &[
        "{",
        "}",
        "[",
        "]",
        "(",
        ")",
        ",",
        ":",
        "\"",
        "'",
        "`",
        "\\",
        "#",
        "\n",
        "\r",
        " ",
        "$",
        "${",
        "${t}",
        "$t",
        "${t:csv}",
        "${t:zz}",
        "$__interval",
        "${__range}",
        "$__x",
        "=",
        "!=",
        "=~",
        "!~",
        "!",
        "~",
        "==",
        "up",
        "a:b",
        "5m",
        "1e-3",
        "0x1f",
        ".5",
        ";",
        "\u{2028}",
        "é",
        "\u{a0}",
        "[[t]]",
        "label_values",
        "label_names",
        "\"$t\"",
        "'$m'",
        "`$q`",
        "# $t\n",
    ];
    let d = defs();
    for _ in 0..30_000 {
        let n = rng.below(40);
        let s: String = (0..n).map(|_| *rng.pick(pieces)).collect();
        check_lexer(&s, "hostile");
        for usage in [SqlUse::Panel, SqlUse::Variable, SqlUse::Annotation] {
            let _ = save_checks(&[s.as_str()], &SaveContext { variables: &d, usage });
        }
        let req = request(&[
            ("t", false, &["a\"b"]),
            ("m", false, &["a", "b'"]),
            ("q", false, &[]),
            ("qa", true, &["x"]),
            ("av", true, &[]),
            ("c", false, &["prod"]),
            ("cm", true, &[]),
            ("iv", false, &["1m"]),
        ]);
        let _ = run(&s, &req);
        let _ = variable(&s, &req);
        let _ = run_full(&s, &req, PromUse::Annotation, FROM_MS, TO_MS, BIG);
    }
}
