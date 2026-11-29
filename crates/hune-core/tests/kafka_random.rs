// SPDX-License-Identifier: MIT OR Apache-2.0
//! Seeded random tests of the expansion for the kind `kafka` (16.4, property R11).
//!
//! The generator makes query trees from the members of 7.40 to 7.43. It puts whole-leaf and embedded
//! placeholders and macros at operand places, and placeholders in member names and in name places. The
//! values of a request are hostile: `$`, `$$ROOT`, a JSON text, quote marks, U+2028, `$__from`, long texts and
//! texts that look like numbers. A seeded generator (splitmix64) gives the same cases on each platform.
//!
//! Run one seed again: `HUNE_TEST_SEED=4242 cargo test -p hune-core --locked random_kafka`. The variables
//! `HUNE_TEST_SEEDS` (the number of seeds, from 1) and `HUNE_TEST_CASES` (the cases of each seed) set a
//! longer run for a nightly job. The default is the seeds 1 to 64 with 3,000 cases each.
//!
//! R11 (the property PK of 7.46) has three parts. (a) The expansion gives an error, or a tree T1 with the
//! member names and the structure of T0: a leaf becomes a typed value, and a list replaces the operand of one
//! `in`. (b) A free value stays inside its leaf: a whole-leaf `text` placeholder gives the exact text of the
//! value, and the formats `number` and `bool` give their types. (c) A placeholder in a member name or in a
//! name place always gives an error, at save and at run time. Also: the same inputs give the same bytes, the
//! text T1 reads back to the same tree, and the parser never panics.

mod kafka_common;
mod seed_threads;

use hune_core::error::ErrorCode;
use hune_core::kafka::grammar::{Class, Part, classify};
use hune_core::kafka::{InvalidKind, KValue, KafkaExpandError, PlanBody, parse_text};
use hune_core::mongo::DefNames;
use hune_core::sql::RequestValues;
use kafka_common::*;

struct Rng(u64, bool);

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

const HOSTILE: &[&str] = &[
    "$",
    "$$ROOT",
    "$secret",
    "$a.b",
    ".",
    r#"{"a": 1}"#,
    r#"["$secret", {"limit": 1}]"#,
    "\"",
    "'",
    "\\",
    "\\\"",
    "{",
    "}",
    "\u{2028}",
    "\u{1f600}",
    "a$b",
    "$__from",
    "${host}",
    "$host",
    "text",
    "a.b",
    "true",
    "12",
    "-3.5",
    "3000000000",
    "12abc",
    "",
    " ",
    "^$",
    "a|b",
    "\", \"limit\": 1, \"x\": \"",
    "]}}",
];

fn hostile(rng: &mut Rng) -> String {
    match rng.below(12) {
        0 => "x".repeat(1 + rng.below(1024)),
        1 => format!("{}{}", rng.pick(&["$", "$$", "x", "a."]), "y".repeat(rng.below(40))),
        _ => (*rng.pick(HOSTILE)).to_owned(),
    }
}

fn make_request(rng: &mut Rng) -> RequestValues {
    let mut r = RequestValues::new();
    if rng.percent(92) {
        let v = hostile(rng);
        r.insert("host", false, &[v.as_str()]);
    }
    if rng.percent(92) {
        let v = if rng.percent(25) {
            (*rng.pick(&["12", "-3", "1.5", "3000000000", "0", "1", "-1", "007"])).to_owned()
        } else {
            hostile(rng)
        };
        r.insert("n", false, &[v.as_str()]);
    }
    if rng.percent(92) {
        if rng.percent(15) {
            let shown: Vec<String> = (0..rng.below(4)).map(|_| hostile(rng)).collect();
            let refs: Vec<&str> = shown.iter().map(String::as_str).collect();
            r.insert("hosts", true, &refs);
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
        if rng.percent(30) {
            r.insert("envs", true, &[]);
        } else {
            let mut items = Vec::new();
            for o in ["prod", "dev"] {
                if rng.percent(50) {
                    items.push(o);
                }
            }
            r.insert("envs", false, &items);
        }
    }
    r
}

// ---- the generator of templates ----

fn quoted(s: &str) -> String {
    format!("\"{s}\"")
}

/// A text operand (the operand of `eq`, `ne`, `prefix` and `contains`).
fn text_operand(rng: &mut Rng) -> String {
    const FIT: &[&str] = &[
        "abc",
        "$host",
        "${host}",
        "${host:text}",
        "x${host}y",
        "x${hosts:csv}y",
        "x${envs:json}",
        "${one}",
        "$env",
        "p-${n}-s",
    ];
    const ANY: &[&str] = &[
        "abc",
        "$host",
        "${host}",
        "${host:number}",
        "${host:bool}",
        "${host:json}",
        "${hosts}",
        "${hosts:csv}",
        "x${hosts}",
        "x${hosts:csv}",
        "x${host:number}",
        "x${host:singlequote}",
        "$__from",
        "x$__from",
        "$__nothing",
        "${nosuch}",
        "$nosuch",
        "",
        "[[host]]",
        "x${host:regex}",
        "${host:date}",
    ];
    quoted(if rng.1 { rng.pick(FIT) } else { rng.pick(ANY) })
}

fn scalar_operand(rng: &mut Rng) -> String {
    if rng.1 {
        return match rng.below(10) {
            0..=4 => text_operand(rng),
            5 => rng.pick(&["5", "1.5", "true", "null", "-3"]).to_string(),
            6 => quoted("${n:number}"),
            7 => quoted("${host:bool}"),
            8 => quoted("$__from"),
            _ => quoted("${__to}"),
        };
    }
    match rng.below(14) {
        0..=3 => text_operand(rng),
        4 => rng.pick(&["5", "1.5", "true", "null", "-3", "[1]", "{}"]).to_string(),
        5 => quoted("${n:number}"),
        6 => quoted("${host:bool}"),
        7 => quoted("$__from"),
        8 => quoted("${__to}"),
        9 => quoted("${n:json_number}"),
        _ => text_operand(rng),
    }
}

fn number_operand(rng: &mut Rng) -> String {
    if rng.1 {
        return rng.pick(&["3", "1.5", "-2", "\"${n:number}\"", "\"$__from\"", "\"${__to}\""]).to_string();
    }
    rng.pick(&[
        "3",
        "1.5",
        "\"${n:number}\"",
        "\"$__from\"",
        "\"${host}\"",
        "\"${host:number}\"",
        "\"x${n:number}\"",
        "\"abc\"",
        "true",
        "\"${n:json_number}\"",
    ])
    .to_string()
}

fn bytes_in_operand(rng: &mut Rng) -> String {
    if rng.1 {
        return match rng.below(4) {
            0 => r#"["a","b"]"#.to_owned(),
            1 => quoted("${hosts:json}"),
            2 => quoted("${envs:json}"),
            _ => quoted("${host:json}"),
        };
    }
    rng.pick(&[
        r#"["a","b"]"#,
        "\"${hosts:json}\"",
        "\"${host:json}\"",
        "\"${hosts}\"",
        "\"a${hosts:json}\"",
        r#"["${host}"]"#,
        r#"["a", 1]"#,
        "[]",
        "\"$__from\"",
        "\"${hosts:json_number}\"",
    ])
    .to_string()
}

fn json_in_operand(rng: &mut Rng) -> String {
    if rng.1 {
        return match rng.below(6) {
            0 => r#"[1,"a",true,null]"#.to_owned(),
            1 => r#"["${host}","${n:number}","$__from"]"#.to_owned(),
            2 => quoted("${hosts:json}"),
            3 => quoted("${hosts:json_number}"),
            4 => quoted("${envs:json}"),
            _ => r#"["x${host}", "${host:bool}"]"#.to_owned(),
        };
    }
    rng.pick(&[
        r#"[1,"a",true,null]"#,
        r#"["${host}","${n:number}"]"#,
        "\"${hosts:json}\"",
        "\"${hosts:json_number}\"",
        "\"${host}\"",
        "\"${hosts}\"",
        "[]",
        "\"a${hosts:json}\"",
        r#"["${hosts:json}"]"#,
    ])
    .to_string()
}

fn time_value(rng: &mut Rng) -> String {
    if rng.1 {
        return rng.pick(&["1700000000000", "\"$__from\"", "\"${__to}\"", "0"]).to_string();
    }
    rng.pick(&[
        "1700000000000",
        "\"$__from\"",
        "\"${__to}\"",
        "\"$host\"",
        "\"$__nothing\"",
        "-1",
        "\"abc\"",
        "\"${__from:csv}\"",
    ])
    .to_string()
}

fn leaf_filter(rng: &mut Rng, json: bool) -> String {
    let which = rng.below(if json { 4 } else { 3 });
    let head = match which {
        0 => "\"key\":{".to_owned(),
        1 => "\"value\":{".to_owned(),
        2 => format!("\"header\":{{\"name\":{},", quoted(rng.pick(&["h", "type", "x-trace"]))),
        _ => format!("\"field\":{{\"path\":{},", quoted(rng.pick(&["/a", "/a/b", "/items/0", "/x~1y"]))),
    };
    let field = which == 3;
    let op = rng.below(if field { 10 } else { 6 });
    let body = match op {
        0 => format!("\"eq\":{}", if field { scalar_operand(rng) } else { text_operand(rng) }),
        1 => format!("\"ne\":{}", if field { scalar_operand(rng) } else { text_operand(rng) }),
        2 => format!("\"prefix\":{}", text_operand(rng)),
        3 => format!("\"contains\":{}", text_operand(rng)),
        4 => format!("\"in\":{}", if field { json_in_operand(rng) } else { bytes_in_operand(rng) }),
        5 => format!("\"exists\":{}", rng.pick(&["true", "false"])),
        6 => format!("\"gt\":{}", number_operand(rng)),
        7 => format!("\"gte\":{}", number_operand(rng)),
        8 => format!("\"lt\":{}", number_operand(rng)),
        _ => format!("\"lte\":{}", number_operand(rng)),
    };
    format!("{{{head}{body}}}}}")
}

fn filter(rng: &mut Rng, json: bool, depth: usize) -> String {
    if depth == 0 || rng.percent(45) {
        return leaf_filter(rng, json);
    }
    match rng.below(3) {
        0 => {
            let n = 1 + rng.below(3);
            let items: Vec<String> = (0..n).map(|_| filter(rng, json, depth - 1)).collect();
            format!("{{\"and\":[{}]}}", items.join(","))
        }
        1 => {
            let n = 1 + rng.below(3);
            let items: Vec<String> = (0..n).map(|_| filter(rng, json, depth - 1)).collect();
            format!("{{\"or\":[{}]}}", items.join(","))
        }
        _ => format!("{{\"not\":{}}}", filter(rng, json, depth - 1)),
    }
}

fn template(rng: &mut Rng) -> String {
    match rng.below(10) {
        0 => return r#"{"offsets":{"topic":"orders","partitions":[0,1]}}"#.to_owned(),
        1 => {
            return format!(
                "{{\"lag\":{{\"groups\":[\"billing\"],\"topics\":[\"orders\",\"refunds\"],\"by\":{}}}}}",
                quoted(rng.pick(&["partition", "topic", "group"]))
            );
        }
        _ => {}
    }
    let json = rng.percent(50);
    let value = if json { "json" } else { *rng.pick(&["text", "base64"]) };
    let mut members = vec![
        format!("\"topic\":{}", quoted(rng.pick(&["orders", "refunds", "audit"]))),
        format!(
            "\"from\":{}",
            if rng.percent(50) { quoted("earliest") } else { format!("{{\"time\":{}}}", time_value(rng)) }
        ),
        format!(
            "\"until\":{}",
            if rng.percent(50) { quoted("end") } else { format!("{{\"time\":{}}}", time_value(rng)) }
        ),
        format!("\"limit\":{}", 1 + rng.below(500)),
        format!("\"value\":{}", quoted(value)),
    ];
    if rng.percent(70) {
        members.push(format!("\"filter\":{}", filter(rng, json, 3)));
    }
    if rng.percent(30) {
        members.push(format!("\"order\":{}", quoted(rng.pick(&["oldest_first", "newest_first"]))));
    }
    if json && rng.percent(40) {
        members.push(r#""fields":[{"name":"amount","path":"/amount","type":"number"}]"#.to_owned());
    }
    format!("{{\"messages\":{{{}}}}}", members.join(","))
}

/// A text with a placeholder in a member name or in a name place (R11 (c)).
fn bad_template(rng: &mut Rng) -> String {
    let p = *rng.pick(&[
        "\"$host\"",
        "\"${host}\"",
        "\"a${host}\"",
        "\"${hosts:json}\"",
        "\"${n:number}\"",
        "\"$one\"",
        "\"$env\"",
    ]);
    let k = *rng.pick(&["a${host}", "${host}", "a${n}b", "x${one}"]);
    let base = |m: &str| {
        format!(
            "{{\"messages\":{{\"topic\":\"orders\",\"from\":\"earliest\",\"until\":\"end\",\"limit\":10,\"value\":\"json\"{m}}}}}"
        )
    };
    match rng.below(24) {
        0 => format!(
            "{{\"messages\":{{\"topic\":{p},\"from\":\"earliest\",\"until\":\"end\",\"limit\":10,\"value\":\"text\"}}}}"
        ),
        1 => format!("{{\"offsets\":{{\"topic\":\"orders\",\"partitions\":[{p}]}}}}"),
        2 => format!("{{\"lag\":{{\"groups\":[{p}],\"topics\":[\"orders\"]}}}}"),
        3 => format!("{{\"lag\":{{\"groups\":[\"billing\"],\"topics\":[{p}]}}}}"),
        4 => format!("{{\"lag\":{{\"groups\":[\"billing\"],\"topics\":[\"orders\"],\"by\":{p}}}}}"),
        5 => base(&format!(",\"order\":{p}")),
        6 => base(&format!(",\"key\":{p}")),
        7 => base(&format!(",\"columns\":[{p}]")),
        8 => base(&format!(",\"partitions\":[{p}]")),
        9 => base(&format!(",\"fields\":[{{\"name\":{p},\"path\":\"/a\",\"type\":\"text\"}}]")),
        10 => base(&format!(",\"fields\":[{{\"name\":\"a\",\"path\":{p},\"type\":\"text\"}}]")),
        11 => base(&format!(",\"fields\":[{{\"name\":\"a\",\"path\":\"/a\",\"type\":{p}}}]")),
        12 => base(&format!(",\"filter\":{{\"header\":{{\"name\":{p},\"eq\":\"x\"}}}}")),
        13 => base(&format!(",\"filter\":{{\"field\":{{\"path\":{p},\"eq\":\"x\"}}}}")),
        14 => base(&format!(",\"filter\":{{\"key\":{{\"exists\":{p}}}}}")),
        15 => base(&format!(",\"filter\":{{\"key\":{{\"in\":[{p}]}}}}")),
        16 => base(&format!(",\"{k}\":1")),
        17 => base(&format!(",\"filter\":{{\"{k}\":{{\"eq\":\"x\"}}}}")),
        18 => base(&format!(",\"filter\":{{\"key\":{{\"{k}\":\"x\"}}}}")),
        19 => format!("{{\"{k}\":{{}}}}"),
        20 => format!(
            "{{\"messages\":{{\"topic\":\"orders\",\"from\":{{\"time\":{p}}},\"until\":\"end\",\"limit\":10,\"value\":\"text\"}}}}"
        ),
        21 => format!(
            "{{\"messages\":{{\"topic\":\"orders\",\"from\":{{\"offset\":{p}}},\"until\":\"end\",\"limit\":10,\"value\":\"text\"}}}}"
        ),
        22 => format!(
            "{{\"messages\":{{\"topic\":\"orders\",\"from\":\"earliest\",\"until\":{p},\"limit\":10,\"value\":\"text\"}}}}"
        ),
        _ => format!(
            "{{\"messages\":{{\"topic\":\"orders\",\"from\":\"earliest\",\"until\":\"end\",\"limit\":{p},\"value\":\"text\"}}}}"
        ),
    }
}

#[derive(Default)]
struct Stats {
    cases: usize,
    ok: usize,
    refused: usize,
    invalid: usize,
    bad_request: usize,
    in_lists: usize,
}

impl seed_threads::Merge for Stats {
    fn merge(&mut self, other: Self) {
        self.cases += other.cases;
        self.ok += other.ok;
        self.refused += other.refused;
        self.invalid += other.invalid;
        self.bad_request += other.bad_request;
        self.in_lists += other.in_lists;
    }
}

/// R11 (a) and (b): T1 has the names and the structure of T0, and each leaf has the type of its format.
struct Ctx<'a> {
    defs: &'a DefNames<'a>,
    host: Option<&'a str>,
    seed: u64,
    case: usize,
}

fn compare(cx: &Ctx<'_>, stats: &mut Stats, t0: &KValue, t1: &KValue, path: &str, parent: &str) {
    let (seed, case) = (cx.seed, cx.case);
    let fail = |m: &str| panic!("seed {seed} case {case}: {m} at {path}");
    match (t0, t1) {
        (KValue::Object(a), KValue::Object(b)) => {
            if a.len() != b.len() {
                fail("the count of members changed");
            }
            for ((k1, v1), (k2, v2)) in a.iter().zip(b) {
                if k1 != k2 {
                    fail("a member name changed");
                }
                compare(cx, stats, v1, v2, &format!("{path}/{k1}"), k1);
            }
        }
        (KValue::Array(a), KValue::Array(b)) => {
            if a.len() != b.len() {
                fail("the length of an array changed");
            }
            for (i, (v1, v2)) in a.iter().zip(b).enumerate() {
                compare(cx, stats, v1, v2, &format!("{path}/{i}"), parent);
            }
        }
        (KValue::String(s), after) => {
            if matches!(after, KValue::Object(_)) {
                fail("a string became an object");
            }
            if matches!(after, KValue::Array(_)) {
                if parent != "in" {
                    fail("a string became an array outside an in");
                }
                stats.in_lists += 1;
            }
            let mut warns = Vec::new();
            match classify(s, cx.defs, true, &mut warns) {
                Class::Text => {
                    if after != t0 {
                        fail("a text that holds no placeholder changed");
                    }
                }
                Class::Macro(_) => {
                    if !matches!(after, KValue::Int(_)) {
                        fail("a macro is not an Int64");
                    }
                }
                Class::Whole { name, format } => {
                    use hune_core::kafka::grammar::WholeFormat as W;
                    let ok = match format {
                        W::Text => match after {
                            // A free value stays inside its leaf: the exact text.
                            KValue::String(x) => name != "host" || cx.host == Some(x.as_str()),
                            _ => false,
                        },
                        W::Number => matches!(after, KValue::Int(_) | KValue::Double(_)),
                        W::Bool => matches!(after, KValue::Bool(_)),
                        W::Json => {
                            matches!(after, KValue::Array(items) if items.iter().all(|i| matches!(i, KValue::String(_))))
                        }
                        W::JsonNumber => {
                            matches!(after, KValue::Array(items) if items.iter().all(|i| matches!(i, KValue::Int(_) | KValue::Double(_))))
                        }
                    };
                    if !ok {
                        fail(&format!("the leaf of {s} has a wrong type: {after:?}"));
                    }
                }
                Class::Embedded(parts) => {
                    if !matches!(after, KValue::String(_)) {
                        fail("an embedded placeholder is not a string");
                    }
                    let _ = parts.iter().any(|p| matches!(p, Part::Var { .. }));
                }
                Class::Bad(_) => fail("a bad leaf was accepted"),
            }
        }
        (a, b) => {
            if a != b {
                fail("a leaf that is not a string changed");
            }
        }
    }
}

fn host_value(req: &RequestValues) -> Option<String> {
    let v = resolved(req);
    match v.get("host").map(|r| &r.selection) {
        Some(hune_core::sql::Selection::Single { value, .. }) => Some(value.clone()),
        _ => None,
    }
}

fn run_case(rng: &mut Rng, seed: u64, case: usize, stats: &mut Stats) {
    stats.cases += 1;
    let defs_v = defs();
    let names = DefNames(&defs_v);
    let req = make_request(rng);
    if rng.percent(20) {
        // R11 (c): a placeholder in a member name or in a name place always gives an error.
        let text = bad_template(rng);
        let r = save(&text);
        assert!(!r.faults.is_empty(), "seed {seed} case {case}: accepted at save: {text}");
        match run(&text, &req) {
            Err(KafkaExpandError::Invalid(_)) | Err(KafkaExpandError::MissingVariable(_)) => {}
            other => panic!("seed {seed} case {case}: {text}: {other:?}"),
        }
        return;
    }
    let text = template(rng);
    let t0 = match parse_text(&text) {
        Ok(p) => p.value,
        Err(e) => panic!("seed {seed} case {case}: the generator made a bad text: {e}: {text}"),
    };
    let first = run(&text, &req);
    if case.is_multiple_of(4) {
        assert_eq!(first, run(&text, &req), "seed {seed} case {case}: not deterministic: {text}");
    }
    // 16.4: the member `allow_custom_value` of a `query` variable changes nothing, at run and at save.
    for open in [false, true] {
        let defs_q: Vec<_> = defs()
            .into_iter()
            .map(|d| if matches!(d.name.as_str(), "hosts" | "one") { d.with_open(open) } else { d })
            .collect();
        assert_eq!(
            run_with(&text, &defs_q, &req, Some(&groups())),
            first,
            "seed {seed} case {case}: query flag {open}: {text}"
        );
        assert_eq!(
            save_with(&text, &defs_q, Some(&groups())),
            save(&text),
            "seed {seed} case {case}: flag {open} at save"
        );
    }
    match &first {
        Ok(plan) => {
            stats.ok += 1;
            let t1 = parse_text(&plan.t1_json)
                .unwrap_or_else(|e| panic!("seed {seed} case {case}: T1 does not read back: {e}: {}", plan.t1_json))
                .value;
            let host = host_value(&req);
            compare(&Ctx { defs: &names, host: host.as_deref(), seed, case }, stats, &t0, &t1, "", "");
            // The text T1 is one fixed point: the writer gives the same text for the tree that it read.
            assert_eq!(hune_core::kafka::to_query_json(&t1), plan.t1_json, "seed {seed} case {case}");
            // The plan holds the topic of the text.
            if let (Some(KValue::Object(m)), PlanBody::Messages(p)) = (t0.get("messages"), &plan.body) {
                let topic = m.iter().find(|(k, _)| k == "topic").map(|(_, v)| v);
                assert_eq!(topic, Some(&KValue::String(p.topic.clone())), "seed {seed} case {case}");
            }
        }
        Err(KafkaExpandError::ValueRefused(_)) => stats.refused += 1,
        Err(KafkaExpandError::Invalid(_)) => stats.invalid += 1,
        Err(KafkaExpandError::MissingVariable(_)) => stats.bad_request += 1,
    }
    // A text that the save accepts has no fault of the document at run: only a fault of a value, or a list
    // with no format (the selection decides it). The guard of step 6 never fires for such a text.
    let saved = save(&text);
    if saved.faults.is_empty() {
        if let Err(KafkaExpandError::Invalid(i)) = &first {
            assert_ne!(i.kind, InvalidKind::Guard, "seed {seed} case {case}: {text}: {i}");
            assert!(matches!(i.kind, InvalidKind::Placeholder), "seed {seed} case {case}: {text}: {i}");
        }
    } else {
        assert!(
            saved.faults.iter().all(|f| matches!(
                f.code,
                ErrorCode::BadFormat
                    | ErrorCode::NotPermitted
                    | ErrorCode::BadReference
                    | ErrorCode::TooLarge
                    | ErrorCode::TooDeep
            )),
            "seed {seed} case {case}"
        );
        assert!(
            first.is_err() || saved.faults.iter().all(|f| f.code == ErrorCode::BadFormat),
            "seed {seed} case {case}: {text}"
        );
    }
}

fn env_number(name: &str) -> Option<u64> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

#[test]
fn random_kafka_r11_seeds() {
    let cases = env_number("HUNE_TEST_CASES").unwrap_or(3000) as usize;
    let seeds: Vec<u64> = match env_number("HUNE_TEST_SEED") {
        Some(s) => vec![s],
        None => (1..=env_number("HUNE_TEST_SEEDS").unwrap_or(64)).collect(),
    };
    let stats: Stats = seed_threads::run_seeds(&seeds, |seed, stats| {
        let mut rng = Rng(seed, false);
        for case in 0..cases {
            // Half of the cases use only the forms that fit their place: the others find the faults.
            rng.1 = case.is_multiple_of(2);
            run_case(&mut rng, seed, case, stats);
        }
    });
    eprintln!(
        "random R11: {} cases, {} expanded, {} refused, {} invalid, {} bad_request, {} lists in `in`",
        stats.cases, stats.ok, stats.refused, stats.invalid, stats.bad_request, stats.in_lists
    );
    assert!(stats.ok * 100 >= stats.cases * 15, "too few expansions: {} of {}", stats.ok, stats.cases);
    assert!(stats.refused * 100 >= stats.cases, "too few refusals: {} of {}", stats.refused, stats.cases);
    if env_number("HUNE_TEST_SEED").is_none() {
        assert!(stats.in_lists > 0, "no list replaced an `in`: the test does not reach it");
    }
}

#[test]
fn random_kafka_parser_and_checks_never_panic_on_hostile_text() {
    let mut rng = Rng(777, false);
    let pieces: &[&str] = &[
        "{",
        "}",
        "[",
        "]",
        ",",
        ":",
        "\"messages\"",
        "\"offsets\"",
        "\"lag\"",
        "\"topic\"",
        "\"orders\"",
        "\"filter\"",
        "\"and\"",
        "\"key\"",
        "\"eq\"",
        "\"in\"",
        "\"field\"",
        "\"path\"",
        "\"/a\"",
        "1",
        "-1",
        "null",
        "\"${host}\"",
        "\"$host\"",
        "\"$__from\"",
        "\"$\"",
        "\"\"",
        "\"a.b\"",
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
