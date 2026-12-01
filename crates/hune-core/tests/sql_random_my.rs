// SPDX-License-Identifier: MIT OR Apache-2.0
//! Seeded random tests of the dialect `mysql` (7.64, test MYR01 of 16.9d).
//!
//! The generator makes SQL templates with variable references in a string `'...'`, in a string `"..."`, in a
//! quoted name, as a number in code and as a string literal in code. The text around a reference in code holds
//! hostile pieces: `-`, `--`, `e`, `1e`, `0x`, prefixes, introducers, `@`, `#`, `/*`. The values hold the hostile
//! pieces of 7.64: `#`, `--`, `/*!`, `/*+`, nested comments, quote marks of both kinds, a backslash before a quote
//! mark, backticks, prefixes, `@` and Unicode spaces.
//!
//! The property: for each SQL and each value, the expansion is an error, or the property P holds AND an
//! independent check holds. The independent check has three parts. The test writes the expected final text with
//! its own escape code, and the output equals it. A second tokenizer, written in this file from 7.61, reads the
//! output: each value is inside one string token or one name token, or it is one number token or a minus sign and
//! a number token. The tokenizer and the lexer of Hune agree on each token of the output.
//!
//! Run one seed again: `HUNE_TEST_SEED=4242 cargo test -p hune-core --locked myr01`.
//! The variables `HUNE_TEST_SEEDS` and `HUNE_TEST_CASES` set a longer run.

mod seed_threads;

use hune_core::sql::{
    Dialect, ExpandError, ExpandRequest, RequestValues, TextValueType, TokenKind, VariableDef, check_time_range,
    expand_for, lex_all_for, resolve_values,
};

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

// ---- the independent tokenizer (7.61, written again from the specification) ----

/// A token of the independent tokenizer: the class letter, the start, the end and the flag `closed`.
/// Letters: `b` blank, `c` comment, `w` word, `n` number, `p` punctuation, `s` string, `q` quoted name, `x`
/// prefixed string, `!` a refused number.
type T2 = (char, usize, usize, bool);

fn tokenize(src: &str) -> Vec<T2> {
    let s = src.as_bytes();
    let n = s.len();
    let at = |i: usize| s.get(i).copied();
    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        let c = s[i];
        let start = i;
        let mut closed = true;
        let class;
        if matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c) {
            while i < n && matches!(s[i], b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c) {
                i += 1;
            }
            class = 'b';
        } else if c == b'#'
            || (c == b'-' && at(i + 1) == Some(b'-') && at(i + 2).is_none_or(|d| d <= 0x20 || d == 0x7f))
        {
            while i < n && s[i] != b'\n' {
                i += 1;
            }
            class = 'c';
        } else if c == b'/' && at(i + 1) == Some(b'*') {
            i += 2;
            closed = false;
            while i < n {
                if s[i] == b'*' && at(i + 1) == Some(b'/') {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            class = 'c';
        } else if c == b'\''
            || c == b'"'
            || (matches!(c, b'x' | b'X' | b'b' | b'B' | b'n' | b'N') && at(i + 1) == Some(b'\''))
        {
            let prefixed = c != b'\'' && c != b'"';
            if prefixed {
                i += 1;
            }
            let q = s[i];
            i += 1;
            closed = false;
            while i < n {
                if s[i] == b'\\' {
                    i += 2;
                } else if s[i] == q {
                    if at(i + 1) == Some(q) {
                        i += 2;
                    } else {
                        i += 1;
                        closed = true;
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            i = i.min(n);
            class = if prefixed { 'x' } else { 's' };
        } else if c == b'`' {
            i += 1;
            closed = false;
            while i < n {
                if s[i] == b'`' {
                    if at(i + 1) == Some(b'`') {
                        i += 2;
                    } else {
                        i += 1;
                        closed = true;
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            class = 'q';
        } else if c.is_ascii_digit() || (c == b'.' && at(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            (i, class) = number(s, i);
        } else if c.is_ascii_alphabetic() || matches!(c, b'_' | b'$') || c >= 0x80 {
            while i < n && (s[i].is_ascii_alphanumeric() || matches!(s[i], b'_' | b'$') || s[i] >= 0x80) {
                i += 1;
            }
            class = 'w';
        } else {
            i += 1;
            class = 'p';
        }
        out.push((class, start, i, closed));
    }
    out
}

/// Reads a number of 7.61 from `start`, and gives its end and its class: `n`, or `!` for a refused form. The parts
/// are read one after the other: the integer digits or a radix prefix, the fraction, the exponent, and a name tail.
fn number(s: &[u8], start: usize) -> (usize, char) {
    let at = |i: usize| s.get(i).copied();
    let is_digit = |i: usize| at(i).is_some_and(|d| d.is_ascii_digit());
    let name_byte = |i: usize| at(i).is_some_and(|d| d.is_ascii_alphanumeric() || d == b'_' || d == b'$');
    let skip = |mut i: usize, f: &dyn Fn(u8) -> bool| {
        while at(i).is_some_and(f) {
            i += 1;
        }
        i
    };
    let tail = |i: usize| skip(i, &|d: u8| d.is_ascii_alphanumeric() || d == b'_' || d == b'$');
    // `0x` and `0b`, lower case only: the digits, then the end, or a name when no digit or a name byte follows.
    if at(start) == Some(b'0') && matches!(at(start + 1), Some(b'x' | b'b')) {
        let hex = at(start + 1) == Some(b'x');
        let end = skip(start + 2, &|d: u8| if hex { d.is_ascii_hexdigit() } else { d == b'0' || d == b'1' });
        return if end > start + 2 && !name_byte(end) { (end, 'n') } else { (tail(end), 'n') };
    }
    let mut i = skip(start, &|d: u8| d.is_ascii_digit());
    let fraction = at(i) == Some(b'.');
    if fraction {
        i = skip(i + 1, &|d: u8| d.is_ascii_digit());
    }
    if matches!(at(i), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(at(i + 1), Some(b'+' | b'-')));
        if is_digit(i + 1 + sign) {
            return (skip(i + 1 + sign, &|d: u8| d.is_ascii_digit()), 'n');
        }
        if fraction {
            return (i + 1 + sign, '!');
        }
    }
    if fraction { (i, 'n') } else { (tail(i), 'n') }
}

fn class_of(kind: TokenKind) -> char {
    match kind {
        TokenKind::Blank => 'b',
        TokenKind::LineComment | TokenKind::BlockComment | TokenKind::ExecutableComment => 'c',
        TokenKind::Word => 'w',
        TokenKind::Number => 'n',
        TokenKind::Punct => 'p',
        TokenKind::String => 's',
        TokenKind::QuotedName => 'q',
        TokenKind::PrefixedString => 'x',
        TokenKind::IncompleteExponent => '!',
        other => panic!("the mysql lexer never makes {other:?}"),
    }
}

fn agree(src: &str) -> Result<(), String> {
    let mine = tokenize(src);
    let theirs: Vec<T2> =
        lex_all_for(Dialect::MySql, src).iter().map(|t| (class_of(t.kind), t.start, t.end, t.closed)).collect();
    // A block comment that does not close has the flag `closed` false in both.
    if mine == theirs { Ok(()) } else { Err(format!("tokenizers differ on {src:?}:\n{mine:?}\n{theirs:?}")) }
}

const SOUP: &[&str] = &[
    "'",
    "''",
    "\"",
    "`",
    "``",
    "\\",
    "$",
    "$a",
    "-",
    "--",
    "-- ",
    "--\t",
    "--\x01",
    "--\x7f",
    "#",
    "/",
    "*",
    "/*",
    "*/",
    "/*!",
    "/*+",
    "/*M!",
    "+",
    "=",
    ":",
    ";",
    ",",
    ".",
    "(",
    ")",
    " ",
    "\n",
    "\r",
    "\t",
    "\u{b}",
    "\u{c}",
    "\u{1}",
    "\u{a0}",
    "\u{3000}",
    "\u{e9}",
    "\u{1f600}",
    "a",
    "e",
    "E",
    "x",
    "X",
    "b",
    "B",
    "n",
    "N",
    "X'",
    "b'",
    "N'",
    "1",
    "0",
    "0x",
    "1e",
    "e-",
    "e+",
    "1e-",
    "0x1e",
    ".5",
    "1.",
    "1.0",
    "1.e",
    "e5",
    "for",
    "_",
    "@",
    "?",
];

#[test]
fn myr01_the_lexer_and_the_independent_tokenizer_agree() {
    let cases = env_number("HUNE_TEST_CASES").unwrap_or(4000) as usize;
    let seeds: Vec<u64> = match env_number("HUNE_TEST_SEED") {
        Some(s) => vec![s],
        None => (1..=env_number("HUNE_TEST_SEEDS").unwrap_or(32)).collect(),
    };
    #[derive(Default)]
    struct N(usize);
    impl seed_threads::Merge for N {
        fn merge(&mut self, other: Self) {
            self.0 += other.0;
        }
    }
    let total: N = seed_threads::run_seeds(&seeds, |seed, n: &mut N| {
        let mut rng = Rng(seed ^ 0x4d59);
        for case in 0..cases {
            let len = 1 + rng.below(22);
            let src: String = (0..len).map(|_| *rng.pick(SOUP)).collect();
            if let Err(e) = agree(&src) {
                panic!("seed {seed} case {case}: {e}");
            }
            n.0 += 1;
        }
    });
    assert!(total.0 >= cases);
}

// ---- the templates ----

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ctx {
    Single,
    Double,
    Name,
    Number,
    Literal,
    /// A reference where the dialect refuses it: a prefixed string.
    Bad,
}

struct Piece {
    ctx: Ctx,
    var: String,
    before: &'static str,
    after: &'static str,
    glue_before: &'static str,
    glue_after: &'static str,
    open: &'static str,
}

const AFFIX: &[&str] = &["", "", "p", "-", "e", "\\"];
const GLUE: &[&str] = &[
    " ", " ", " ", "\n", "", "-", "--", "- ", "e", "1e", "1e-", "0x", "x", "X", "N", "B", "_latin1", "_utf8mb4", ".",
    "@", "/", "*", "#", "$", "(", ")", ",", "+", "'", "-- x\n", "1e-- x\n", "/* x */", "_gbk", ":", "1.", "1.5e",
    "for", "e5",
];
const SEPARATORS: &[&str] = &[" ", "\n", " /* c */ ", " -- c\n", "  ", " # c\n"];

fn reference(p: &Piece) -> String {
    match p.ctx {
        Ctx::Literal => format!("${{{}:singlequote}}", p.var),
        _ => format!("${{{}}}", p.var),
    }
}

/// The escape of the test, written from 7.62.
fn esc(v: &str, quote: char) -> String {
    let mut out = String::new();
    for c in v.chars() {
        if c == '\\' {
            out.push_str("\\\\");
        } else if c == quote {
            out.push(quote);
            out.push(quote);
        } else {
            out.push(c);
        }
    }
    out
}

/// The template and the expected output for the values `values`. The expected output has each value written
/// with the escape of the test.
fn build(pieces: &[Piece], seps: &[&str], values: &[String]) -> (String, String) {
    let mut template = String::from("SELECT 1");
    let mut expected = String::from("SELECT 1");
    for (k, p) in pieces.iter().enumerate() {
        template.push_str(seps[k]);
        expected.push_str(seps[k]);
        template.push_str(p.glue_before);
        expected.push_str(p.glue_before);
        let v = &values[k];
        match p.ctx {
            Ctx::Single | Ctx::Double => {
                let q = if p.ctx == Ctx::Single { '\'' } else { '"' };
                template.push_str(&format!("{q}{}{}{}{q}", p.before, reference(p), p.after));
                expected.push(q);
                expected.push_str(p.before);
                expected.push_str(&esc(v, q));
                expected.push_str(p.after);
                expected.push(q);
            }
            Ctx::Name => {
                template.push_str(&format!("`{}{}{}`", p.before, reference(p), p.after));
                expected.push('`');
                expected.push_str(p.before);
                expected.push_str(&v.replace('`', "``"));
                expected.push_str(p.after);
                expected.push('`');
            }
            Ctx::Number => {
                template.push_str(&reference(p));
                expected.push_str(v);
            }
            Ctx::Literal => {
                template.push_str(&reference(p));
                expected.push('\'');
                expected.push_str(&esc(v, '\''));
                expected.push('\'');
            }
            Ctx::Bad => {
                template.push_str(&format!("{}{}{}{}'", p.open, p.before, reference(p), p.after));
                expected.push_str(&format!("{}{}{}{}'", p.open, p.before, v, p.after));
            }
        }
        template.push_str(p.glue_after);
        expected.push_str(p.glue_after);
    }
    (template, expected)
}

const VALUE_PIECES: &[&str] = &[
    "'",
    "''",
    "\"",
    "\"\"",
    "`",
    "``",
    "\\",
    "\\'",
    "\\\"",
    "\\\\",
    "-",
    "--",
    "-- ",
    "#",
    "/*",
    "*/",
    "/*!",
    "/*+",
    "/*M!",
    "/* /* */ */",
    "X'",
    "N'",
    "B'",
    "_latin1",
    "_utf8mb4",
    "@",
    "@@",
    ":=",
    "?",
    ";",
    "$",
    "${x}",
    "$t",
    "\u{a0}",
    "\u{3000}",
    "\u{e9}",
    "\u{1f600}",
    " ",
    "a",
    "1",
    "e",
    "e-",
    "+",
    ".",
    "0x",
    "' OR 1=1 --",
    "'; DROP TABLE t; --",
    "\\' OR 1=1 -- ",
    "1e-- ",
];

fn hostile_value(rng: &mut Rng) -> String {
    let n = 1 + rng.below(5);
    let mut s: String = (0..n).map(|_| *rng.pick(VALUE_PIECES)).collect();
    while s.len() > 1024 {
        s.pop();
    }
    s
}

const NUMBERS: &[&str] = &["0", "7", "-5", "1.5", "-0.25", "10", "007", "-0", "123456789", "0.0", "-12.50"];

fn make_pieces(rng: &mut Rng) -> Vec<Piece> {
    let count = 1 + rng.below(4);
    (0..count)
        .map(|k| {
            let ctx = match rng.below(100) {
                0..=19 => Ctx::Single,
                20..=39 => Ctx::Double,
                40..=49 => Ctx::Name,
                50..=69 => Ctx::Number,
                70..=94 => Ctx::Literal,
                _ => Ctx::Bad,
            };
            let code = matches!(ctx, Ctx::Number | Ctx::Literal);
            Piece {
                ctx,
                var: format!("v{k}"),
                before: if code { "" } else { rng.pick(AFFIX) },
                after: if code { "" } else { rng.pick(AFFIX) },
                glue_before: if code { rng.pick(GLUE) } else { " " },
                glue_after: if code { rng.pick(GLUE) } else { " " },
                open: rng.pick(&["X'", "x'", "B'", "N'", "n'"]),
            }
        })
        .collect()
}

fn expand(pieces: &[Piece], template: &str, values: &[String]) -> Result<String, ExpandError> {
    let defs: Vec<VariableDef> = pieces
        .iter()
        .zip(values)
        .map(|(p, v)| match p.ctx {
            Ctx::Name => VariableDef::custom(&p.var, &[v.as_str()], false, false, None),
            _ => VariableDef::text(&p.var, TextValueType::Text),
        })
        .collect();
    let mut request = RequestValues::new();
    for (p, v) in pieces.iter().zip(values) {
        request.insert(&p.var, false, &[v.as_str()]);
    }
    let resolved = match resolve_values(&defs, &request) {
        Ok(r) => r,
        Err(hune_core::sql::ValuesError::Refused(r)) => return Err(ExpandError::ValueRefused(r)),
        Err(e) => panic!("{e}"),
    };
    let range = check_time_range(0, 1000).unwrap();
    let req =
        ExpandRequest { keys: None, sql: template, values: &resolved, range, interval: None, max_query_size: 1 << 20 };
    expand_for(Dialect::MySql, &req)
}

#[derive(Default)]
struct Stats {
    cases: usize,
    skipped: usize,
    ok: usize,
    refused: usize,
    bad: usize,
}

impl seed_threads::Merge for Stats {
    fn merge(&mut self, o: Self) {
        self.cases += o.cases;
        self.skipped += o.skipped;
        self.ok += o.ok;
        self.refused += o.refused;
        self.bad += o.bad;
    }
}

/// The shape of a text for the independent check: each token of the independent tokenizer with its class, and its
/// text unless it is a string or a quoted name. Two texts with the same shape differ only inside their literals.
fn shape(out: &str) -> Vec<(char, String)> {
    tokenize(out)
        .into_iter()
        .map(|(c, a, b, _)| if c == 's' || c == 'q' { (c, String::new()) } else { (c, out[a..b].to_owned()) })
        .collect()
}

fn run_case(rng: &mut Rng, seed: u64, case: usize, stats: &mut Stats) {
    stats.cases += 1;
    let pieces = make_pieces(rng);
    let seps: Vec<&str> = pieces.iter().map(|_| *rng.pick(SEPARATORS)).collect();
    let hostile: Vec<String> = pieces
        .iter()
        .map(|p| match p.ctx {
            Ctx::Number if rng.percent(75) => (*rng.pick(NUMBERS)).to_owned(),
            _ => hostile_value(rng),
        })
        .collect();
    // The neutral values: a plain word for a text, and the hostile value itself for a number of the number grammar
    // (a number cannot change the shape). A value that is no number gets the number 7.
    let neutral: Vec<String> = pieces
        .iter()
        .zip(&hostile)
        .enumerate()
        .map(|(i, (p, v))| match p.ctx {
            Ctx::Number if hune_core::sql::is_number_text(v) => v.clone(),
            Ctx::Number => "7".to_owned(),
            _ => format!("QQ{i}"),
        })
        .collect();
    let (template, _) = build(&pieces, &seps, &neutral);
    let has_bad = pieces.iter().any(|p| p.ctx == Ctx::Bad);
    let neutral_out = expand(&pieces, &template, &neutral);
    let result = expand(&pieces, &template, &hostile);
    if has_bad {
        // A placeholder in a prefixed string is a document error, whatever the value. When the glue hides it in a
        // comment, both runs give the same answer.
        if neutral_out.is_err() {
            assert!(result.is_err(), "seed {seed} case {case}: {template:?} gave {result:?}");
        }
        stats.bad += 1;
        return;
    }
    let Ok(neutral_out) = neutral_out else {
        // A template that the glue breaks is no case.
        stats.skipped += 1;
        return;
    };
    match result {
        Err(ExpandError::MissingVariable(n)) => panic!("seed {seed} case {case}: missing {n}"),
        Err(_) => stats.refused += 1,
        Ok(out) => {
            stats.ok += 1;
            if let Err(e) = agree(&out) {
                panic!("seed {seed} case {case}: {template:?} with {hostile:?}: {e}");
            }
            // The independent property: the hostile values change no token outside a literal.
            assert_eq!(
                shape(&out),
                shape(&neutral_out),
                "seed {seed} case {case}: a value changed the structure: {template:?} with {hostile:?} gave {out:?}"
            );
        }
    }
}

#[test]
fn myr01_a_value_stays_in_its_token_or_the_expansion_is_refused() {
    let cases = env_number("HUNE_TEST_CASES").unwrap_or(3000) as usize;
    let seeds: Vec<u64> = match env_number("HUNE_TEST_SEED") {
        Some(s) => vec![s],
        None => (1..=env_number("HUNE_TEST_SEEDS").unwrap_or(32)).collect(),
    };
    let stats: Stats = seed_threads::run_seeds(&seeds, |seed, stats| {
        let mut rng = Rng(seed ^ 0x4d_5952_3031);
        for case in 0..cases {
            run_case(&mut rng, seed, case, stats);
        }
    });
    eprintln!(
        "random mysql: {} cases, {} expanded, {} refused, {} prefixed, {} skipped",
        stats.cases, stats.ok, stats.refused, stats.bad, stats.skipped
    );
    assert!(stats.ok * 100 >= stats.cases * 10, "too few expansions: {} of {}", stats.ok, stats.cases);
    assert!(stats.refused > 0, "the property P never fired");
    assert!(stats.bad > 0);
}

/// The cases of 7.64 and 7.61 that a random run can miss, with the exact answer.
#[test]
fn myr01_fixed_cases() {
    let one = |ctx: Ctx, glue_b: &'static str, glue_a: &'static str, value: &str| -> Result<String, ExpandError> {
        let pieces = vec![Piece {
            ctx,
            var: "v0".into(),
            before: "",
            after: "",
            glue_before: glue_b,
            glue_after: glue_a,
            open: "X'",
        }];
        let (template, _) = build(&pieces, &[" "], &[value.to_owned()]);
        expand(&pieces, &template, &[value.to_owned()])
    };
    // `0-$v` and `-5`: two minus signs and a number.
    assert_eq!(one(Ctx::Number, "0-", "", "-5").unwrap(), "SELECT 1 0--5");
    // Prefix letters and exponents join the range.
    for (glue, value) in [("X", "a"), ("N", "a"), ("B", "1"), ("x", "a")] {
        assert!(matches!(one(Ctx::Literal, glue, "", value), Err(ExpandError::ValueRefused(_))), "{glue}");
    }
    for (glue, value) in [("1e", "5"), ("1e", "-5"), ("x", "5"), ("N", "5"), (".", "5"), ("1.", "5")] {
        assert!(matches!(one(Ctx::Number, glue, "", value), Err(ExpandError::ValueRefused(_))), "{glue}{value}");
    }
    // `1.5e` before the placeholder is a refused form of the stored text (7.61): the lexer stops it first.
    assert!(matches!(one(Ctx::Number, "1.5e", "", "-3"), Err(ExpandError::Invalid(_))));
    // A value that is no number never goes into code.
    for value in ["a", "1; DROP TABLE t", "1e5", "0x1", "--5", "- 5", "", "5 "] {
        assert!(matches!(one(Ctx::Number, " ", "", value), Err(ExpandError::ValueRefused(_))), "{value:?}");
    }
    // An introducer before a literal is refused by the statement check.
    assert!(matches!(one(Ctx::Literal, "_latin1", "", "a"), Err(ExpandError::Invalid(_))));
    assert!(matches!(one(Ctx::Literal, "_gbk ", "", "a"), Err(ExpandError::Invalid(_))));
    assert_eq!(one(Ctx::Literal, "_utf8mb4", "", "a'b").unwrap(), "SELECT 1 _utf8mb4'a''b'");
    // The two strings hold any value.
    assert_eq!(one(Ctx::Single, "", "", "\\' OR 1=1 -- ").unwrap(), "SELECT 1 '\\\\'' OR 1=1 -- '");
    assert_eq!(one(Ctx::Double, "", "", "\\\" OR 1=1 -- ").unwrap(), "SELECT 1 \"\\\\\"\" OR 1=1 -- \"");
    assert_eq!(one(Ctx::Name, "", "", "a`b").unwrap(), "SELECT 1 `a``b`");
    // A number ends after a decimal part, so the word after the value is a word of its own.
    assert_eq!(one(Ctx::Number, " ", "for", "1.5").unwrap(), "SELECT 1  1.5for");
    // A decimal with an exponent with no digit is a refused form, also when a value completes it (review 3, F1).
    assert!(matches!(one(Ctx::Number, "1.5e-- x\n", "\n", "7"), Err(ExpandError::Invalid(_))));
    assert!(matches!(one(Ctx::Number, " ", "e-- x\n", "1.5"), Err(ExpandError::ValueRefused(_))));
    // The multiline form of 7.61.
    assert!(matches!(one(Ctx::Number, "1e-- '\n", "\n'", "7"), Err(ExpandError::Invalid(_))));
    assert_eq!(one(Ctx::Number, "1e-- x\n", "\n", "7").unwrap(), "SELECT 1 1e-- x\n7\n");
}
