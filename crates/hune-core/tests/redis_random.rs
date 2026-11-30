// SPDX-License-Identifier: MIT OR Apache-2.0
//! Seeded random tests of the expansion for the kind `redis` (16.4, property R12).
//!
//! The generator makes queries from the members of 7.82 to 7.86. It puts whole-leaf and embedded placeholders
//! in the key places, and placeholders in member names and in name places. The values of a request are
//! hostile: `*`, `?`, `[`, a quote mark, a JSON text, `$__from`, `${host}`, long texts, the names of redacted
//! keys and the names of keys that the lists do not hold. A seeded generator (splitmix64) gives the same cases on
//! each platform.
//!
//! Run one seed again: `HUNE_TEST_SEED=4242 cargo test -p hune-core --locked random_redis`. The variables
//! `HUNE_TEST_SEEDS` (the number of seeds, from 1) and `HUNE_TEST_CASES` (the cases of each seed) set a longer
//! run for a nightly job. The default is the seeds 1 to 64 with 3,000 cases each.
//!
//! R12 (the property PR of 7.87) has these parts, which this test checks. The encode part, where a real
//! encoder writes each key as one bulk string, is the test of lot B with the RESP writer.
//!
//! - PR1. The expansion gives an error, or a tree T1 with the member names and the structure of T0. A key
//!   becomes a string, and the array of a format `json` replaces the member `keys` of `get`.
//! - PR2. A placeholder in a member name or in a name place always gives an error, at save and at run time.
//! - PR3. Each key of the plan has 1 to 1,024 bytes and matches a pattern of `keys`. A key of a content query
//!   matches no pattern of `redact`.
//! - The exact bytes. Each key of T1 and of the plan equals the text of the template with the exact text of
//!   each value. The test computes the key independently of the engine.
//! - The oracle. With each variable present and with one value, the expansion succeeds exactly when each
//!   expected key passes the lists and no key repeats.
//! - The same inputs give the same bytes, the text T1 reads back to the same tree, and the parser never panics.

mod redis_common;
mod seed_threads;

use hune_core::error::ErrorCode;
use hune_core::mongo::DefNames;
use hune_core::redis::json::{KValue, parse_text, to_query_json};
use hune_core::redis::{InvalidKind, KeyLists, RedisExpandError, RedisPlan};
use hune_core::sql::{RequestValues, Selection};
use redis_common::*;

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

/// The values of a request. A part of them are keys that the lists hold: the others are hostile.
const VALUES: &[&str] = &[
    "hb:x",
    "hb:",
    "rpc:ban:a b*",
    "rpc:ban:x?[1]",
    "rpc:token:1",
    "cfg:secret",
    "cfg:main",
    "board:daily",
    "sess:abc",
    "x",
    "a b*",
    "*",
    "?",
    "[a-z]",
    "\\",
    "\"",
    "'",
    "\\\"",
    "{",
    "}",
    "\u{2028}",
    "\u{1f600}",
    "$",
    "$$ROOT",
    "$__from",
    "${host}",
    "$host",
    "[[host]]",
    r#"{"a": 1}"#,
    r#"x","limit":1,"y":""#,
    r#"hb:","columns":["value"],"z":""#,
    "12",
    "-3.5",
    "",
    " ",
    "outside:1",
    "HB:x",
    "hb",
];

fn hostile(rng: &mut Rng) -> String {
    match rng.below(14) {
        0 => "x".repeat(1 + rng.below(1_024)),
        1 => format!("hb:{}", "y".repeat(rng.below(1_021))),
        2 => format!("{}{}", rng.pick(&["$", "$$", "x", "a."]), "y".repeat(rng.below(40))),
        _ => (*rng.pick(VALUES)).to_owned(),
    }
}

fn make_request(rng: &mut Rng) -> RequestValues {
    let mut r = RequestValues::new();
    for name in ["host", "n"] {
        if rng.percent(94) {
            let v = hostile(rng);
            r.insert(name, false, &[v.as_str()]);
        }
    }
    if rng.percent(92) {
        if rng.percent(15) {
            r.insert("hosts", true, &[]);
        } else {
            let items: Vec<String> = (0..rng.below(5)).map(|_| hostile(rng)).collect();
            let refs: Vec<&str> = items.iter().map(String::as_str).collect();
            r.insert("hosts", false, &refs);
        }
    }
    if rng.percent(92) {
        if rng.percent(75) {
            let v = hostile(rng);
            r.insert("one", false, &[v.as_str()]);
        } else {
            r.insert("one", false, &[]);
        }
    }
    if rng.percent(92) {
        r.insert("env", false, &[rng.pick(&["prod", "$dev", "a.b"])]);
    }
    if rng.percent(92) {
        let mut items = Vec::new();
        for o in ["prod", "dev"] {
            if rng.percent(50) {
                items.push(o);
            }
        }
        r.insert("envs", false, &items);
    }
    r
}

// ---- the generator of key forms ----

/// One key leaf of a template.
#[derive(Clone)]
enum Form {
    /// A literal key.
    Lit(&'static str),
    /// `${var}` or `${var:text}`: the whole leaf.
    Whole(&'static str, bool),
    /// `prefix${var}suffix`.
    Emb(&'static str, &'static str, &'static str),
}

impl Form {
    fn text(&self) -> String {
        match self {
            Form::Lit(s) => (*s).to_owned(),
            Form::Whole(v, false) => format!("${{{v}}}"),
            Form::Whole(v, true) => format!("${{{v}:text}}"),
            Form::Emb(p, v, s) => format!("{p}${{{v}}}{s}"),
        }
    }

    fn var(&self) -> Option<&'static str> {
        match self {
            Form::Lit(_) => None,
            Form::Whole(v, _) | Form::Emb(_, v, _) => Some(v),
        }
    }
}

/// The variables with one value: `host`, `n`, `one` and `env`.
const SCALARS: &[&str] = &["host", "n", "one", "env"];

fn form(rng: &mut Rng, fit: bool) -> Form {
    const LITS: &[&str] = &["hb:a", "hb:b", "rpc:ban:1", "board:daily", "cfg:main", "rpc:token:2", "sess:1", "hb:é"];
    const PREFIXES: &[&str] = &["hb:", "rpc:ban:", "", "x", "sess:", "rpc:token:", "$", "a${"];
    const SUFFIXES: &[&str] = &["", ":1", "*", "$", "}"];
    let var = if fit || rng.percent(85) {
        *rng.pick(SCALARS)
    } else {
        *rng.pick(&["host", "n", "one", "env", "hosts", "envs"])
    };
    match rng.below(10) {
        0..=2 => Form::Lit(rng.pick(LITS)),
        3..=5 => Form::Whole(var, rng.percent(30)),
        _ => Form::Emb(rng.pick(PREFIXES), var, rng.pick(SUFFIXES)),
    }
}

/// A query that has key leaves: the leaves of the template, the text, and the way that each key is read.
struct Template {
    text: String,
    forms: Vec<Form>,
    /// True for the queries that read the content of the key.
    content: bool,
    /// True for the query `get`.
    get: bool,
}

fn quoted(s: &str) -> String {
    serde_json::to_string(s).unwrap()
}

fn template(rng: &mut Rng, fit: bool) -> Template {
    match rng.below(6) {
        0 | 1 => {
            let forms: Vec<Form> = (0..1 + rng.below(4)).map(|_| form(rng, fit)).collect();
            let items: Vec<String> = forms.iter().map(|f| quoted(&f.text())).collect();
            let cols = rng.pick(&[r#"["key"]"#, r#"["key","type","ttl_ms","redacted"]"#, r#"["redacted","key"]"#]);
            Template {
                text: format!(r#"{{"get":{{"keys":[{}],"columns":{cols}}}}}"#, items.join(",")),
                forms,
                content: false,
                get: true,
            }
        }
        2 => one_key(rng, fit, |k| format!(r#"{{"hash":{{"key":{k},"limit":10,"value":"text"}}}}"#)),
        3 => one_key(rng, fit, |k| {
            format!(
                r#"{{"hash":{{"key":{k},"fields":[{{"field":"a","type":"text"}},{{"field":"b c","type":"number"}}]}}}}"#
            )
        }),
        4 => one_key(rng, fit, |k| format!(r#"{{"list":{{"key":{k},"last":3,"value":"base64"}}}}"#)),
        _ => match rng.below(2) {
            0 => one_key(rng, fit, |k| format!(r#"{{"set":{{"key":{k},"limit":5,"value":"text"}}}}"#)),
            _ => one_key(rng, fit, |k| {
                format!(r#"{{"zset":{{"key":{k},"order":"highest_first","limit":5,"value":"text"}}}}"#)
            }),
        },
    }
}

fn one_key(rng: &mut Rng, fit: bool, make: impl Fn(&str) -> String) -> Template {
    let f = form(rng, fit);
    Template { text: make(&quoted(&f.text())), forms: vec![f], content: true, get: false }
}

/// A template with a placeholder in a member name or in a name place. The text always gives an error.
fn bad_template(rng: &mut Rng) -> String {
    let v =
        rng.pick(&["${host}", "$host", "${hosts:json}", "${n}", "x${host}", "${host:text}", "${n:number}", "$__from"]);
    match rng.below(18) {
        0 => format!(r#"{{"info":{{"section":"{v}"}}}}"#),
        1 => format!(r#"{{"info":{{"section":"stats","fields":"{v}"}}}}"#),
        2 => format!(r#"{{"info":{{"section":"stats","fields":[{{"field":"{v}","type":"number"}}]}}}}"#),
        3 => format!(r#"{{"info":{{"section":"stats","fields":[{{"field":"a","type":"{v}"}}]}}}}"#),
        4 => format!(r#"{{"slowlog":{{"count":"{v}"}}}}"#),
        5 => format!(r#"{{"get":{{"keys":["hb:a"],"columns":["{v}"]}}}}"#),
        6 => format!(r#"{{"get":{{"keys":["hb:a"],"columns":"{v}"}}}}"#),
        7 => format!(r#"{{"get":{{"keys":["hb:a"],"columns":["value"],"value":"{v}"}}}}"#),
        8 => format!(r#"{{"scan":{{"pattern":"{v}","limit":1,"columns":["key"]}}}}"#),
        9 => format!(r#"{{"scan":{{"pattern":"hb:*","type":"{v}","limit":1,"columns":["key"]}}}}"#),
        10 => format!(r#"{{"scan":{{"pattern":"hb:*","limit":"{v}","columns":["key"]}}}}"#),
        11 => format!(r#"{{"count":{{"pattern":"hb:{v}*"}}}}"#),
        12 => format!(r#"{{"hash":{{"key":"hb:h","limit":"{v}","value":"text"}}}}"#),
        13 => format!(r#"{{"hash":{{"key":"hb:h","fields":[{{"field":"a{v}","type":"text"}}]}}}}"#),
        14 => format!(r#"{{"list":{{"key":"hb:l","first":"{v}","value":"text"}}}}"#),
        15 => format!(r#"{{"zset":{{"key":"hb:z","order":"{v}","limit":1,"value":"text"}}}}"#),
        16 => format!(r#"{{"get":{{"keys":["hb:a"],"columns":["key"],"a{v}":1}}}}"#),
        _ => format!(r#"{{"set":{{"key":"hb:s","limit":1,"value":"{v}"}}}}"#),
    }
}

#[derive(Default)]
struct Stats {
    cases: usize,
    ok: usize,
    refused: usize,
    invalid: usize,
    bad_request: usize,
    json_lists: usize,
}

impl seed_threads::Merge for Stats {
    fn merge(&mut self, other: Self) {
        self.cases += other.cases;
        self.ok += other.ok;
        self.refused += other.refused;
        self.invalid += other.invalid;
        self.bad_request += other.bad_request;
        self.json_lists += other.json_lists;
    }
}

/// The value of a scalar variable of the request: `None` when the request has no member for it. The selection
/// of the variables `host`, `n`, `one` and `env` is one value, or empty.
fn scalar(req: &RequestValues, name: &str) -> Option<String> {
    let v = resolved(req);
    match &v.get(name)?.selection {
        Selection::Single { value, .. } => Some(value.clone()),
        Selection::Empty => Some(String::new()),
        other => panic!("{name}: {other:?}"),
    }
}

fn expected(form: &Form, req: &RequestValues) -> Option<String> {
    match form {
        Form::Lit(s) => Some((*s).to_owned()),
        Form::Whole(v, _) => scalar(req, v),
        Form::Emb(p, v, s) => scalar(req, v).map(|x| format!("{p}{x}{s}")),
    }
}

fn keys_of(plan: &RedisPlan) -> Vec<Vec<u8>> {
    use hune_core::redis::plan::HashPlan;
    match plan {
        RedisPlan::Get(g) => g.keys.iter().map(|k| k.as_bytes().to_vec()).collect(),
        RedisPlan::Hash(HashPlan::Scan { key, .. }) | RedisPlan::Hash(HashPlan::Fields { key, .. }) => {
            vec![key.as_bytes().to_vec()]
        }
        RedisPlan::List(l) => vec![l.key.as_bytes().to_vec()],
        RedisPlan::Set(s) => vec![s.key.as_bytes().to_vec()],
        RedisPlan::ZSet(z) => vec![z.key.as_bytes().to_vec()],
        other => panic!("{other:?}"),
    }
}

/// PR1: T1 has the names and the structure of T0. A string leaf becomes a string, or an array in the member `keys`.
fn same_structure(a: &KValue, b: &KValue, parent: &str) -> bool {
    match (a, b) {
        (KValue::Object(p), KValue::Object(q)) => {
            p.len() == q.len() && p.iter().zip(q).all(|((k1, v1), (k2, v2))| k1 == k2 && same_structure(v1, v2, k1))
        }
        (KValue::Array(p), KValue::Array(q)) => {
            p.len() == q.len() && p.iter().zip(q).all(|(x, y)| same_structure(x, y, parent))
        }
        (KValue::String(_), KValue::String(_)) => true,
        (KValue::String(_), KValue::Array(items)) => {
            parent == "keys" && items.iter().all(|i| matches!(i, KValue::String(_)))
        }
        (x, y) => x == y,
    }
}

fn run_case(rng: &mut Rng, seed: u64, case: usize, fit: bool, stats: &mut Stats) {
    stats.cases += 1;
    let _names = DefNames(&[]);
    let req = make_request(rng);
    let l = lists();
    let tag = |s: &str| format!("seed {seed} case {case}: {s}");
    if rng.percent(18) {
        // PR2: a placeholder in a member name or in a name place always gives an error.
        let text = bad_template(rng);
        let r = save(&text);
        assert!(!r.faults.is_empty(), "{}", tag(&format!("accepted at save: {text}")));
        match run(&text, &req) {
            Err(RedisExpandError::Invalid(_)) | Err(RedisExpandError::MissingVariable(_)) => {}
            other => panic!("{}", tag(&format!("{text}: {other:?}"))),
        }
        return;
    }
    // Sometimes the whole member `keys` is a placeholder of the format json.
    if rng.percent(10) {
        let var = *rng.pick(&["hosts", "host", "one", "envs"]);
        let text = format!(r#"{{"get":{{"keys":"${{{var}:json}}","columns":["key","redacted"]}}}}"#);
        let first = run(&text, &req);
        assert_eq!(first, run(&text, &req), "{}", tag("not deterministic"));
        assert!(save(&text).faults.is_empty(), "{}", tag(&text));
        if let Ok(p) = &first {
            stats.json_lists += 1;
            stats.ok += 1;
            let t0 = parse_text(&text).unwrap().value;
            let t1 = parse_text(&p.t1_json).unwrap().value;
            assert!(same_structure(&t0, &t1, ""), "{}", tag(&p.t1_json));
            for k in keys_of(&p.plan) {
                assert!(l.check(&k, false).is_ok(), "{}", tag("a key of the plan is not listed"));
            }
            // Each value gives one key, in the order of the selection.
            let v = resolved(&req);
            let want: Vec<String> = match v.get(var).map(|r| &r.selection) {
                Some(Selection::List { values, .. }) => values.clone(),
                Some(Selection::Single { value, .. }) => vec![value.clone()],
                Some(Selection::Empty) => Vec::new(),
                other => panic!("{other:?}"),
            };
            let got: Vec<String> = keys_of(&p.plan).into_iter().map(|k| String::from_utf8(k).unwrap()).collect();
            assert_eq!(got, want, "{}", tag("the keys are not the values"));
        } else {
            match &first {
                Err(RedisExpandError::ValueRefused(_)) => stats.refused += 1,
                Err(RedisExpandError::Invalid(_)) => stats.invalid += 1,
                Err(RedisExpandError::MissingVariable(_)) => stats.bad_request += 1,
                Ok(_) => {}
            }
        }
        return;
    }
    let t = template(rng, fit);
    let t0 = match parse_text(&t.text) {
        Ok(p) => p.value,
        Err(e) => panic!("{}", tag(&format!("the generator made a bad text: {e}: {}", t.text))),
    };
    let first = run(&t.text, &req);
    if case.is_multiple_of(4) {
        assert_eq!(first, run(&t.text, &req), "{}", tag(&format!("not deterministic: {}", t.text)));
    }
    // 16.4: the member `allow_custom_value` of a `query` variable changes nothing, at run and at save.
    for open in [false, true] {
        let defs_q: Vec<_> = defs()
            .into_iter()
            .map(|d| if matches!(d.name.as_str(), "hosts" | "one") { d.with_open(open) } else { d })
            .collect();
        assert_eq!(run_with(&t.text, &defs_q, &req, &l), first, "{}", tag(&format!("query flag {open}: {}", t.text)));
        assert_eq!(save_with(&t.text, &defs_q, &l), save(&t.text), "{}", tag(&format!("flag {open} at save")));
    }
    match &first {
        Ok(p) => {
            stats.ok += 1;
            // PR1.
            let t1 = parse_text(&p.t1_json)
                .unwrap_or_else(|e| panic!("{}", tag(&format!("T1 does not read back: {e}: {}", p.t1_json))))
                .value;
            assert!(same_structure(&t0, &t1, ""), "{}", tag(&format!("{} -> {}", t.text, p.t1_json)));
            // The text T1 is one fixed point.
            assert_eq!(to_query_json(&t1), p.t1_json, "{}", tag("T1 is not a fixed point"));
            // PR3 and the exact bytes.
            let keys = keys_of(&p.plan);
            assert_eq!(keys.len(), t.forms.len(), "{}", tag(&t.text));
            for (k, f) in keys.iter().zip(&t.forms) {
                assert!(!k.is_empty() && k.len() <= 1_024, "{}", tag("a key has a wrong length"));
                assert!(l.check(k, t.content).is_ok(), "{}", tag(&format!("a key breaks PR3: {}", t.text)));
                let want = expected(f, &req).unwrap_or_else(|| panic!("{}", tag("the request has no value")));
                assert_eq!(k.as_slice(), want.as_bytes(), "{}", tag(&format!("{} with {:?}", t.text, f.text())));
            }
        }
        Err(RedisExpandError::ValueRefused(_)) => stats.refused += 1,
        Err(RedisExpandError::Invalid(_)) => stats.invalid += 1,
        Err(RedisExpandError::MissingVariable(_)) => stats.bad_request += 1,
    }
    // The oracle: with each variable present and one value, the expansion succeeds exactly when each expected
    // key passes the lists and no key repeats.
    let vars: Vec<&str> = t.forms.iter().filter_map(Form::var).collect();
    if vars.iter().all(|v| SCALARS.contains(v)) {
        let keys: Vec<Option<String>> = t.forms.iter().map(|f| expected(f, &req)).collect();
        if keys.iter().all(Option::is_some) {
            let keys: Vec<String> = keys.into_iter().flatten().collect();
            let listed = keys.iter().all(|k| l.check(k.as_bytes(), t.content).is_ok());
            let distinct = keys.iter().collect::<std::collections::HashSet<_>>().len() == keys.len();
            // The key of each literal is listed by the generator, but a literal can be a redacted key.
            let lits_ok = t.forms.iter().all(|f| match f {
                Form::Lit(s) => l.check(s.as_bytes(), t.content).is_ok(),
                _ => true,
            });
            let want_ok = listed && distinct && lits_ok;
            assert_eq!(first.is_ok(), want_ok, "{}", tag(&format!("{} with {keys:?}: {first:?}", t.text)));
            if t.get && !want_ok && lits_ok {
                // The refusal of a key that a value gives has the reason of PR3, or the reason of a duplicate.
                if let Err(RedisExpandError::ValueRefused(r)) = &first {
                    assert!(
                        r.reason == "The value gives a key that the source does not list."
                            || r.reason.contains("two times"),
                        "{}",
                        tag(&r.reason)
                    );
                }
            }
        }
    }
    // A text that the save accepts has no fault of the document at run: only a fault of a value, a missing
    // value, or a list that a variable gives where one value fits.
    let saved = save(&t.text);
    if saved.faults.is_empty() {
        if let Err(RedisExpandError::Invalid(i)) = &first {
            assert_ne!(i.kind, InvalidKind::Guard, "{}", tag(&format!("{}: {i}", t.text)));
            assert!(
                matches!(i.kind, InvalidKind::Reference | InvalidKind::Grammar),
                "{}",
                tag(&format!("{}: {i}", t.text))
            );
        }
    } else {
        assert!(
            saved.faults.iter().all(|f| matches!(
                f.code,
                ErrorCode::BadFormat | ErrorCode::NotPermitted | ErrorCode::BadReference | ErrorCode::TooLarge
            )),
            "{}",
            tag("a code of a fault")
        );
    }
}

fn env_number(name: &str) -> Option<u64> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

#[test]
fn random_redis_r12_seeds() {
    let cases = env_number("HUNE_TEST_CASES").unwrap_or(3000) as usize;
    let seeds: Vec<u64> = match env_number("HUNE_TEST_SEED") {
        Some(s) => vec![s],
        None => (1..=env_number("HUNE_TEST_SEEDS").unwrap_or(64)).collect(),
    };
    let stats: Stats = seed_threads::run_seeds(&seeds, |seed, stats| {
        let mut rng = Rng(seed);
        for case in 0..cases {
            // Half of the cases use only the forms that fit their place: the others find the faults.
            run_case(&mut rng, seed, case, case.is_multiple_of(2), stats);
        }
    });
    eprintln!(
        "random R12: {} cases, {} expanded, {} refused, {} invalid, {} bad_request, {} lists in `keys`",
        stats.cases, stats.ok, stats.refused, stats.invalid, stats.bad_request, stats.json_lists
    );
    assert!(stats.ok * 100 >= stats.cases * 15, "too few expansions: {} of {}", stats.ok, stats.cases);
    assert!(stats.refused * 100 >= stats.cases, "too few refusals: {} of {}", stats.refused, stats.cases);
    if env_number("HUNE_TEST_SEED").is_none() {
        assert!(stats.json_lists > 0, "no list replaced `keys`: the test does not reach it");
    }
}

#[test]
fn random_redis_parser_and_checks_never_panic_on_hostile_text() {
    let mut rng = Rng(777);
    let pieces: &[&str] = &[
        "{",
        "}",
        "[",
        "]",
        ",",
        ":",
        "\"get\"",
        "\"scan\"",
        "\"hash\"",
        "\"info\"",
        "\"keys\"",
        "\"columns\"",
        "\"key\"",
        "\"pattern\"",
        "\"limit\"",
        "\"fields\"",
        "\"field\"",
        "\"type\"",
        "\"value\"",
        "\"hb:a\"",
        "\"hb:*\"",
        "1",
        "-1",
        "null",
        "\"${host}\"",
        "\"hb:${host}\"",
        "\"${hosts:json}\"",
        "\"$host\"",
        "\"$__from\"",
        "\"$\"",
        "\"\"",
        "9223372036854775808",
        "1e999",
    ];
    for _ in 0..30_000 {
        let n = rng.below(40);
        let s: String = (0..n).map(|_| *rng.pick(pieces)).collect();
        let _ = save(&s);
        let _ = run(&s, &request(&[("host", false, &["x"])]));
    }
}

#[test]
fn the_lists_of_the_tests_are_what_the_oracle_assumes() {
    let l: KeyLists = lists();
    assert!(l.check(b"hb:a", true).is_ok());
    assert!(l.check(b"rpc:token:2", true).is_err());
    assert!(l.check(b"rpc:token:2", false).is_ok());
}
