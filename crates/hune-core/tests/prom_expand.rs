// SPDX-License-Identifier: MIT OR Apache-2.0
//! The expansion of a PromQL text (7.51 to 7.56, 7.58): the step, the macros, the matcher values, the property PP,
//! the queries of the variables and the caps. The tests named `pq05_*` are the part of PQ05 that needs no server.

mod prom_common;

use hune_core::prom::{
    InstantPlan, LabelValuesPlan, LabelsPlan, MAX_PROM_URL_QUERY_BYTES, PromExpandError, PromPlan, PromUse, RangePlan,
};
use prom_common::*;

fn range(p: PromPlan) -> RangePlan {
    match p {
        PromPlan::Range(r) => r,
        other => panic!("{other:?}"),
    }
}

// ---- 7.51: the step ----

fn step(from: i64, len: i64, d: u32, min: Option<u64>) -> RangePlan {
    range(run_full("up", &request(&[]), panel(d, min), from, from + len, BIG).unwrap())
}

#[test]
fn row_1_of_the_table_of_7_51() {
    // 6 h, D 1,200, L = 15 s (the key): I0 = 20,000, G = 1,964.
    let r = step(1_794_211_200_000, 21_600_000, 1200, None);
    assert_eq!((r.step_ms, r.start_ms, r.end_ms), (20_000, 1_794_211_200_000, 1_794_232_800_000));
    assert!(!r.marks);
}

#[test]
fn row_2_of_the_table_of_7_51() {
    // 30 d, D 10,000, L = 15 s: I0 = 300,000, G = 235,637.
    let from = 1_794_211_200_000 + 123_456;
    let len = 2_592_000_000;
    let r = step(from, len, 10_000, None);
    assert_eq!(r.step_ms, 300_000);
    assert_eq!(r.start_ms, from - from % 300_000);
    assert_eq!(r.end_ms, (from + len) - (from + len) % 300_000);
    assert_eq!((len + 10_999) / 11_000, 235_637);
}

#[test]
fn row_3_of_the_table_of_7_51() {
    // 34,990,000 ms, D 10,000, min_interval 1 s: I0 = 2,000, G = 3,181, I = 3,181.
    let from = 1_794_211_200_000;
    let r = step(from, 34_990_000, 10_000, Some(1000));
    assert_eq!(r.step_ms, 3181);
    assert_eq!(r.start_ms, 1_794_211_198_647);
    assert_eq!(r.end_ms, 1_794_246_189_647);
    // The quotient stays at 11,000 or below (8d.6).
    assert!((r.end_ms - r.start_ms) / r.step_ms as i64 <= 11_000);
}

#[test]
fn row_4_of_the_table_of_7_51() {
    // 2 h from 1794211200125, D 1,000, min_interval 1 s: I0 = 5,000, G = 655.
    let r = step(1_794_211_200_125, 7_200_000, 1000, Some(1000));
    assert_eq!((r.step_ms, r.start_ms, r.end_ms), (5000, 1_794_211_200_000, 1_794_218_400_000));
}

#[test]
fn min_interval_replaces_the_scrape_interval_as_the_floor() {
    // L = 60 s from the panel: I0 = max(60,000, 20,000).
    assert_eq!(step(1_794_211_200_000, 21_600_000, 1200, Some(60_000)).step_ms, 60_000);
    // `min_interval` of 0 is a value: the floor of the key does not apply.
    assert_eq!(step(1_794_211_200_000, 21_600_000, 1200, Some(0)).step_ms, 20_000);
}

#[test]
fn an_instant_query_has_the_time_of_the_range_and_the_same_interval() {
    let usage = PromUse::Panel { instant: true, max_data_points: 1200, min_interval_ms: None };
    let p = run_full("up", &request(&[]), usage, FROM_MS + 7, TO_MS + 7, BIG).unwrap();
    assert_eq!(p, PromPlan::Instant(InstantPlan { query: "up".into(), time_ms: TO_MS + 7, interval_ms: 20_000 }));
    let p = run_full("$__interval_ms", &request(&[]), usage, FROM_MS, TO_MS, BIG).unwrap();
    assert_eq!(p.text(), "20000");
}

#[test]
fn a_bad_max_data_points_is_an_error_and_not_a_panic() {
    for d in [0, 10_001] {
        assert!(run_full("up", &request(&[]), panel(d, None), FROM_MS, TO_MS, BIG).is_err());
    }
}

// ---- 7.58: the annotation ----

fn annotation(text: &str, scrape_ms: u64, len: i64) -> RangePlan {
    let values = resolved(&request(&[]));
    let range = hune_core::sql::check_time_range(FROM_MS, FROM_MS + len).unwrap();
    let req = hune_core::prom::PromExpandRequest {
        values: &values,
        range,
        usage: PromUse::Annotation,
        scrape_interval_ms: scrape_ms,
        max_query_size: BIG,
    };
    match hune_core::prom::prepare(&[text], &req).unwrap() {
        PromPlan::Range(r) => r,
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_annotation_step_is_the_largest_of_60_s_the_scrape_interval_and_g() {
    let r = annotation("ALERTS", 15_000, 21_600_000);
    assert_eq!((r.step_ms, r.marks), (60_000, true));
    assert_eq!(r.start_ms % 60_000, 0);
    assert_eq!(annotation("ALERTS", 90_000, 21_600_000).step_ms, 90_000);
    // G of 30 d is 235,637 ms.
    assert_eq!(annotation("ALERTS", 15_000, 2_592_000_000).step_ms, 235_637);
    // The macros use this I (7.58): 60 s, and the rate interval max(60 + 15, 4 x 15) = 75 s.
    let r = annotation("x[$__interval] y[$__rate_interval]", 15_000, 21_600_000);
    assert_eq!(r.query, "x[60s] y[75s]");
}

// ---- 7.54: the macros ----

#[test]
fn the_worked_example_of_7_54_byte_for_byte() {
    let text = "sum by (instance) (\n  rate(http_requests_total{job=~\"$job\", code!=\"500\"}[$__rate_interval])\n)";
    let req = request(&[("job", false, &["api", "web.v2"])]);
    let defs = vec![hune_core::sql::VariableDef::query("job", true, false, None)];
    let values = hune_core::sql::resolve_values(&defs, &req).unwrap();
    let range = hune_core::sql::check_time_range(FROM_MS, TO_MS).unwrap();
    let plan = hune_core::prom::prepare(
        &[text],
        &hune_core::prom::PromExpandRequest {
            values: &values,
            range,
            usage: panel(1200, None),
            scrape_interval_ms: 15_000,
            max_query_size: BIG,
        },
    )
    .unwrap();
    let want = "sum by (instance) (\n  rate(http_requests_total{job=~\"(api|web\\\\.v2)\", code!=\"500\"}[60s])\n)";
    assert_eq!(plan.text(), want);
    let r = range_of(plan);
    assert_eq!((r.step_ms, r.start_ms, r.end_ms), (20_000, 1_794_211_200_000, 1_794_232_800_000));
}

fn range_of(p: PromPlan) -> RangePlan {
    range(p)
}

#[test]
fn each_macro() {
    let r = request(&[]);
    // I = 20,000, C = 15,000, W = 21,600,000.
    assert_eq!(expand("[$__interval]", &r), "[20s]");
    assert_eq!(expand("$__interval_ms", &r), "20000");
    assert_eq!(expand("[$__rate_interval]", &r), "[60s]");
    assert_eq!(expand("$__rate_interval_ms", &r), "60000");
    assert_eq!(expand("[$__range]", &r), "[21600s]");
    assert_eq!(expand("$__range_s", &r), "21600");
    assert_eq!(expand("$__range_ms", &r), "21600000");
    // The braced form.
    assert_eq!(expand("[${__interval}]", &r), "[20s]");
    assert_eq!(expand("${__range_ms}", &r), "21600000");
}

#[test]
fn a_duration_with_a_fraction_of_a_second_uses_milliseconds() {
    // G = 3,181 gives I = 3,181 ms.
    let p = run_full("[$__interval]", &request(&[]), panel(10_000, Some(1000)), FROM_MS, FROM_MS + 34_990_000, BIG)
        .unwrap();
    assert_eq!(p.text(), "[3181ms]");
    // The rate interval is max(3,181 + 15,000, 60,000) = 60,000.
    let p =
        run_full("[$__rate_interval]", &request(&[]), panel(10_000, Some(1000)), FROM_MS, FROM_MS + 34_990_000, BIG)
            .unwrap();
    assert_eq!(p.text(), "[60s]");
    // The rate interval from I + C when I is large: I = 300,000 gives 315,000 ms = 315 s.
    let p = run_full("[$__rate_interval]", &request(&[]), panel(10_000, None), FROM_MS, FROM_MS + 2_592_000_000, BIG)
        .unwrap();
    assert_eq!(p.text(), "[315s]");
}

#[test]
fn range_rounds_half_up() {
    let r = request(&[]);
    for (w, want) in [(1499, "1"), (1500, "2"), (500, "1"), (499, "0"), (2500, "3")] {
        let p = run_full("$__range_s", &r, panel(1200, None), FROM_MS, FROM_MS + w, BIG).unwrap();
        assert_eq!(p.text(), want, "W = {w}");
        let p = run_full("$__range", &r, panel(1200, None), FROM_MS, FROM_MS + w, BIG).unwrap();
        assert_eq!(p.text(), format!("{want}s"), "W = {w}");
    }
}

#[test]
fn macro_faults_are_sql_invalid() {
    let r = request(&[]);
    for text in [
        "$__from",
        "$__to",
        "$__timeFilter",
        "$__auto",
        "$__",
        "$__intervalx",
        "${__interval:csv}",
        "${__interval:raw}",
        "$__interval(",
        "$__interval()",
        "${__range}(1)",
    ] {
        assert_eq!(code(text, &r), "sql_invalid", "{text}");
    }
    // A blank before the parenthesis is not "directly".
    assert_eq!(expand("$__interval (1)", &r), "20s (1)");
}

#[test]
fn a_macro_stays_text_in_a_string_and_in_a_comment() {
    let r = request(&[]);
    assert_eq!(expand("x{a=\"$__interval\"}", &r), "x{a=\"$__interval\"}");
    assert_eq!(expand("x # $__interval\n", &r), "x # $__interval\n");
    assert!(expand("label_replace(x, \"a\", \"$__range\", \"b\", \"c\")", &r).contains("$__range"));
}

// ---- 7.53: where a placeholder can stand ----

#[test]
fn a_placeholder_in_code_or_a_name_place_is_sql_invalid() {
    let r = usual();
    for text in [
        "$t",
        "up + $t",
        "$q{a=\"b\"}",
        "up{$t=\"b\"}",
        "sum by ($t) (up)",
        "rate(up[$t])",
        "${t}",
        "${t:csv}",
        "$nope",
        "up{a=\"b\"} offset $t",
        "label_replace(up, \"d\", \"$t\", \"s\", \"(.*)\")",
        "{\"$t\"}",
        "up{\"$t\"=\"b\"}",
        "up == bool \"$t\"",
        "up{a=\"b\"}[\"$t\"]",
        "up{a=(\"$t\")}",
        "f(\"$t\")",
    ] {
        assert_eq!(code(text, &r), "sql_invalid", "{text}");
    }
}

#[test]
fn a_name_that_is_not_a_variable_stays_text_in_a_string_and_in_a_comment() {
    let r = usual();
    assert_eq!(expand("up{a=\"$nope\"}", &r), "up{a=\"$nope\"}");
    assert_eq!(expand("up{a=\"${nope:csv}\"}", &r), "up{a=\"${nope:csv}\"}");
    assert!(expand("label_replace(up, \"d\", \"$1\", \"s\", \"(.*)\")", &r).contains("\"$1\""));
    assert_eq!(expand("f(\"$nope\")", &r), "f(\"$nope\")");
    assert_eq!(expand("up # $t \"$t\n", &r), "up # $t \"$t\n");
    // A `${` that matches no form stays text in a string.
    assert_eq!(expand("up{a=\"${\"}", &r), "up{a=\"${\"}");
    assert_eq!(expand("up{a=\"${t\"}", &r), "up{a=\"${t\"}");
    // But in code it is a lexer error.
    assert_eq!(code("up ${", &r), "sql_invalid");
    assert_eq!(code("up $", &r), "sql_invalid");
}

#[test]
fn an_unknown_format_of_a_variable_in_a_matcher_value_is_sql_invalid() {
    let r = usual();
    assert_eq!(code("up{a=\"${t:date}\"}", &r), "sql_invalid");
    assert_eq!(code("up{a=\"${t:uriencode}\"}", &r), "sql_invalid");
}

#[test]
fn a_missing_member_is_bad_request() {
    let r = request(&[("t", false, &["x"])]);
    assert_eq!(code("up{a=\"$m\"}", &r), "bad_request");
    assert_eq!(run("up{a=\"$m\"}", &r).unwrap_err(), PromExpandError::MissingVariable("m".to_owned()));
    // The name that is not a variable of the document is text and needs no member.
    assert_eq!(expand("up{a=\"$z\"}", &r), "up{a=\"$z\"}");
}

// ---- 7.53: the matcher table ----

fn one(selection: (&str, bool, &[&str])) -> hune_core::sql::RequestValues {
    request(&[selection])
}

#[test]
fn pq05_single_value_for_each_operator_and_quote_kind() {
    let r = one(("t", false, &[r#"a.b"c'd\e"#]));
    // `=` and `!=`: the value, then the escape of the quote kind.
    assert_eq!(expand(r#"x{a="$t"}"#, &r), r#"x{a="a.b\"c'd\\e"}"#);
    assert_eq!(expand(r#"x{a!="$t"}"#, &r), r#"x{a!="a.b\"c'd\\e"}"#);
    assert_eq!(expand("x{a='$t'}", &r), r#"x{a='a.b"c\'d\\e'}"#);
    // `=~` and `!~`: the regex format, then the escape.
    assert_eq!(expand(r#"x{a=~"$t"}"#, &r), r#"x{a=~"a\\.b\"c'd\\\\e"}"#);
    assert_eq!(expand(r#"x{a!~"$t"}"#, &r), r#"x{a!~"a\\.b\"c'd\\\\e"}"#);
    assert_eq!(expand("x{a=~'$t'}", &r), r#"x{a=~'a\\.b"c\'d\\\\e'}"#);
    // A raw string has no escape. Its value holds no backslash (7.53).
    assert_eq!(expand("x{a=`$t`}", &one(("t", false, &["a.b\"c'd e"]))), "x{a=`a.b\"c'd e`}");
    assert_eq!(expand("x{a=~`$t`}", &one(("t", false, &["a.b"]))), "x{a=~`a\\.b`}");
}

#[test]
fn pq05_the_value_inside_a_longer_string() {
    let r = one(("t", false, &["a.b"]));
    assert_eq!(expand(r#"x{a="pre-$t-${t}-post"}"#, &r), r#"x{a="pre-a.b-a.b-post"}"#);
    assert_eq!(expand(r#"x{a=~"^${t}$"}"#, &r), r#"x{a=~"^a\\.b$"}"#);
    let r = one(("t", false, &[""]));
    assert_eq!(expand(r#"x{a="$t"}"#, &r), r#"x{a=""}"#);
}

#[test]
fn pq05_a_list_for_each_operator() {
    let r = one(("m", false, &["a.b", "c\"d"]));
    assert_eq!(expand(r#"x{a=~"$m"}"#, &r), r#"x{a=~"(a\\.b|c\"d)"}"#);
    assert_eq!(expand(r#"x{a!~"${m:regex}"}"#, &r), r#"x{a!~"(a\\.b|c\"d)"}"#);
    assert_eq!(expand(r#"x{a=~"${m:pipe}"}"#, &r), r#"x{a=~"a.b|c\"d"}"#);
    assert_eq!(expand(r#"x{a="${m:csv}"}"#, &r), r#"x{a="a.b,c\"d"}"#);
    assert_eq!(expand(r#"x{a=~"${m:csv}"}"#, &r), r#"x{a=~"a.b,c\"d"}"#);
    assert_eq!(expand(r#"x{a="${m:glob}"}"#, &r), r#"x{a="{a.b,c\"d}"}"#);
    assert_eq!(expand(r#"x{a="${m:text}"}"#, &r), r#"x{a="a.b + c\"d"}"#);
    assert_eq!(expand(r#"x{a="${m:json}"}"#, &r), r#"x{a="[\"a.b\",\"c\\\"d\"]"}"#);
    assert_eq!(expand(r#"x{a="${m:doublequote}"}"#, &r), r#"x{a="\"a.b\",\"c\\\"d\""}"#);
    // One value in a list gives the text of the value.
    let r = one(("m", false, &["a.b"]));
    assert_eq!(expand(r#"x{a=~"$m"}"#, &r), r#"x{a=~"a\\.b"}"#);
    assert_eq!(expand(r#"x{a=~"${m:pipe}"}"#, &r), r#"x{a=~"a.b"}"#);
    // An empty list.
    let r = one(("m", false, &[]));
    assert_eq!(expand(r#"x{a=~"$m"}"#, &r), r#"x{a=~"()"}"#);
    assert_eq!(expand(r#"x{a="${m:csv}"}"#, &r), r#"x{a=""}"#);
    // The quote kind `'`.
    let r = one(("m", false, &["it's", "b"]));
    assert_eq!(expand("x{a=~'$m'}", &r), r"x{a=~'(it\'s|b)'}");
    assert_eq!(expand("x{a='${m:csv}'}", &r), r"x{a='it\'s,b'}");
}

#[test]
fn pq05_a_list_without_a_format_in_an_equality_matcher_is_refused() {
    let r = one(("m", false, &["a", "b"]));
    for text in [r#"x{a="$m"}"#, r#"x{a!="$m"}"#, r#"x{a="${m:raw}"}"#, r#"x{a=~"${m:raw}"}"#, r#"x{a!~"${m:raw}"}"#] {
        assert_eq!(code(text, &r), "sql_invalid", "{text}");
    }
    // A single value of a `multi` variable is a list too.
    let r = one(("m", false, &["a"]));
    assert_eq!(code(r#"x{a="$m"}"#, &r), "sql_invalid");
    // The list "All" of a variable with no all_value is a list.
    let r = one(("qa", true, &["x", "y"]));
    assert_eq!(code(r#"x{a="$qa"}"#, &r), "sql_invalid");
    assert_eq!(expand(r#"x{a=~"$qa"}"#, &r), r#"x{a=~"(x|y)"}"#);
}

#[test]
fn pq05_the_formats_that_write_sql_quotes_are_refused() {
    let r = usual();
    for f in ["singlequote", "sqlstring"] {
        for op in ["=", "!=", "=~", "!~"] {
            for var in ["t", "m", "c"] {
                let text = format!("x{{a{op}\"${{{var}:{f}}}\"}}");
                assert_eq!(code(&text, &r), "sql_invalid", "{text}");
            }
        }
    }
}

#[test]
fn pq05_raw_and_regex_formats_of_a_single_value() {
    let r = one(("t", false, &["a.b"]));
    assert_eq!(expand(r#"x{a="${t:raw}"}"#, &r), r#"x{a="a.b"}"#);
    assert_eq!(expand(r#"x{a=~"${t:raw}"}"#, &r), r#"x{a=~"a.b"}"#);
    assert_eq!(expand(r#"x{a=~"${t:regex}"}"#, &r), r#"x{a=~"a\\.b"}"#);
    assert_eq!(expand(r#"x{a="${t:regex}"}"#, &r), r#"x{a="a\\.b"}"#);
    assert_eq!(expand(r#"x{a=~"${t:pipe}"}"#, &r), r#"x{a=~"a.b"}"#);
    assert_eq!(expand(r#"x{a="${t:percentencode}"}"#, &r), r#"x{a="a.b"}"#);
    let r = one(("t", false, &["a b/c"]));
    assert_eq!(expand(r#"x{a="${t:percentencode}"}"#, &r), r#"x{a="a%20b%2Fc"}"#);
    assert_eq!(expand(r#"x{a="${t:lucene}"}"#, &r), r#"x{a="a\\ b\\/c"}"#);
    assert_eq!(expand(r#"x{a="${t:html}"}"#, &r), r#"x{a="a b/c"}"#);
}

#[test]
fn pq05_the_all_value_stays_as_it_is() {
    let r = one(("av", true, &[]));
    assert_eq!(expand(r#"x{a=~"$av"}"#, &r), r#"x{a=~".*"}"#);
    assert_eq!(expand(r#"x{a=~"${av:regex}"}"#, &r), r#"x{a=~".*"}"#);
    assert_eq!(expand(r#"x{a=~"${av:raw}"}"#, &r), r#"x{a=~".*"}"#);
    assert_eq!(expand(r#"x{a=~"${av:pipe}"}"#, &r), r#"x{a=~".*"}"#);
    assert_eq!(expand(r#"x{a="$av"}"#, &r), r#"x{a=".*"}"#);
    assert_eq!(expand(r#"x{a="${av:csv}"}"#, &r), r#"x{a=".*"}"#);
    assert_eq!(expand(r#"x{a=~"${av:text}"}"#, &r), r#"x{a=~"All"}"#);
    // The all_value is author text: it goes through the escape too.
    let defs = vec![hune_core::sql::VariableDef::query("av", true, true, Some("a\"b\\"))];
    let req = request(&[("av", true, &[])]);
    let values = hune_core::sql::resolve_values(&defs, &req).unwrap();
    let range = hune_core::sql::check_time_range(FROM_MS, TO_MS).unwrap();
    let plan = hune_core::prom::prepare(
        &[r#"x{a=~"$av"}"#],
        &hune_core::prom::PromExpandRequest {
            values: &values,
            range,
            usage: panel(1200, None),
            scrape_interval_ms: 15_000,
            max_query_size: BIG,
        },
    )
    .unwrap();
    assert_eq!(plan.text(), r#"x{a=~"a\"b\\"}"#);
}

#[test]
fn pq05_the_all_list_of_a_variable_with_no_all_value() {
    let r = one(("cm", true, &[]));
    assert_eq!(expand(r#"x{a=~"$cm"}"#, &r), r#"x{a=~"(prod|a\\.b)"}"#);
    assert_eq!(expand(r#"x{a=~"${cm:text}"}"#, &r), r#"x{a=~"All"}"#);
}

#[test]
fn pq05_author_text_and_constants_go_through_the_escape() {
    let r = one(("c", false, &["a.b"]));
    assert_eq!(expand(r#"x{a=~"$c"}"#, &r), r#"x{a=~"a\\.b"}"#);
    assert_eq!(expand(r#"x{a="$c"}"#, &r), r#"x{a="a.b"}"#);
    let r = one(("iv", false, &["5m"]));
    assert_eq!(expand(r#"x{a="$iv"}"#, &r), r#"x{a="5m"}"#);
    let r = request(&[]);
    assert_eq!(expand(r#"x{a="$k"}"#, &r), r#"x{a="k.v"}"#);
    assert_eq!(expand(r#"x{a=~"$k"}"#, &r), r#"x{a=~"k\\.v"}"#);
}

#[test]
fn pq05_a_backtick_in_a_value_of_a_raw_string_is_refused() {
    for (var, vals) in [("t", "a`b"), ("c", "x`y")] {
        let r = one((var, false, &[vals]));
        let e = run(&format!("x{{a=`${var}`}}"), &r).unwrap_err();
        match e {
            PromExpandError::ValueRefused(v) => {
                assert_eq!(v.variable, var);
                assert_eq!(v.reason, "The value holds a backslash or a backtick, and a raw string cannot hold it.");
            }
            other => panic!("{other:?}"),
        }
    }
    // A backtick is a plain character in the other two forms.
    let r = one(("t", false, &["a`b"]));
    assert_eq!(expand(r#"x{a="$t"}"#, &r), "x{a=\"a`b\"}");
    assert_eq!(expand("x{a='$t'}", &r), "x{a='a`b'}");
    // A list with a backtick.
    let r = one(("m", false, &["a", "b`"]));
    assert_eq!(code("x{a=~`$m`}", &r), "variable_value_refused");
}

#[test]
fn pq05_a_backslash_in_a_value_of_a_raw_string_is_refused() {
    let refused_var = |e: PromExpandError| match e {
        PromExpandError::ValueRefused(v) => {
            assert_eq!(v.reason, "The value holds a backslash or a backtick, and a raw string cannot hold it.");
            v.variable
        }
        other => panic!("{other:?}"),
    };
    // VictoriaMetrics reads a backslash before a backtick as an escape: a value that ends with `\` would move the end
    // of the raw string to the next one, and the second value would be code.
    let r = request(&[("t", false, &["a\\"]), ("q", false, &["} or vector(7) #"])]);
    assert_eq!(refused_var(run("x{a=`$t`, b=`$q`}", &r).unwrap_err()), "t");
    // A backslash at any place of a value, in a single value, in a list and with each operator.
    for (var, vals) in [("t", &["\\"][..]), ("t", &["a\\b"]), ("m", &["a", "b\\c"]), ("q", &["\\`"])] {
        let r = one((var, false, vals));
        for op in ["=", "!=", "=~", "!~"] {
            let fmt = if var == "m" && !op.contains('~') { format!("${{{var}:csv}}") } else { format!("${var}") };
            assert_eq!(refused_var(run(&format!("x{{a{op}`{fmt}`}}"), &r).unwrap_err()), var, "{op} {vals:?}");
        }
    }
    // The other two forms of string escape the backslash.
    let r = one(("t", false, &["a\\"]));
    assert_eq!(expand(r#"x{a="$t"}"#, &r), r#"x{a="a\\"}"#);
    assert_eq!(expand("x{a='$t'}", &r), r"x{a='a\\'}");
    // The rule reads the values. The backslashes of the format `regex` come before a character of the value, so a
    // regex matcher in a raw string keeps its escapes.
    let r = one(("m", false, &["a.b", "c"]));
    assert_eq!(expand("x{a=~`$m`}", &r), r"x{a=~`(a\.b|c)`}");
}

#[test]
fn pq05_hostile_values_stay_inside_the_string() {
    let hostile = [
        "a\"} or vector(1) #",
        "a'} or vector(1) #",
        "\\",
        "\\\\\"",
        "}{",
        "# comment",
        "$t",
        "$__interval",
        "${__range}",
        "`",
        "\u{2028}\u{2029}",
        "é\"",
        "\\\"",
        "'\"`",
    ];
    for v in hostile {
        let r = one(("t", false, &[v]));
        for text in [r#"x{a="$t"}"#, "x{a='$t'}", r#"x{a=~"$t"}"#, "x{a=~'$t'}", r#"x{a!="pre${t}post"}"#, "x{a=`$t`}"]
        {
            match run(text, &r) {
                Ok(p) => {
                    // The final text lexes, with the same token kinds as the stored text.
                    let out = p.text();
                    let a = hune_core::prom::lexer::lex(text).unwrap();
                    let b = hune_core::prom::lexer::lex(&out).unwrap_or_else(|e| panic!("{out:?}: {e:?}"));
                    let ka: String = a.iter().map(|t| t.kind.letter()).collect();
                    let kb: String = b.iter().map(|t| t.kind.letter()).collect();
                    assert_eq!(ka, kb, "{text} with {v:?}");
                }
                Err(e) => assert_eq!(e.api_code(), "variable_value_refused", "{text} with {v:?}: {e}"),
            }
        }
    }
    // The measured case of 7.55.
    let r = one(("t", false, &["a\"} or vector(1) #"]));
    assert_eq!(expand(r#"up{job="$t"}"#, &r), r#"up{job="a\"} or vector(1) #"}"#);
}

#[test]
fn pq05_pp_fails_for_author_text_that_joins_tokens() {
    let r = request(&[]);
    // `5$__interval` gives one number `520s` in place of two tokens: `sql_invalid`.
    assert_eq!(code("5$__interval", &r), "sql_invalid");
    assert_eq!(code("up[5$__interval]", &r), "sql_invalid");
    assert_eq!(code("x$__interval", &r), "sql_invalid");
    assert_eq!(code("$__interval$__interval", &r), "sql_invalid");
    assert_eq!(code("$__interval_ms.5", &r), "sql_invalid");
    assert_eq!(code("1.$__range_ms", &r), "sql_invalid");
    // Tokens that stay apart are fine.
    assert_eq!(expand("5 $__interval", &r), "5 20s");
    assert_eq!(expand("[$__interval:$__interval]", &r), "[20s:20s]");
    assert_eq!(expand("up[$__interval]", &r), "up[20s]");
}

#[test]
fn pq05_a_free_value_never_changes_the_other_tokens() {
    // The text of two matcher values of the same query.
    let r = request(&[("t", false, &["x\"y"]), ("m", false, &["a", "b"])]);
    let out = expand(r#"f(x{a="$t", b=~"$m"}, "$nope") # "$t""#, &r);
    assert_eq!(out, "f(x{a=\"x\\\"y\", b=~\"(a|b)\"}, \"$nope\") # \"$t\"");
}

// ---- 7.56: the query of a variable ----

fn labels(p: PromPlan) -> LabelsPlan {
    match p {
        PromPlan::LabelNames(l) => l,
        other => panic!("{other:?}"),
    }
}

fn values_plan(p: PromPlan) -> LabelValuesPlan {
    match p {
        PromPlan::LabelValues(l) => l,
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_three_forms_of_a_variable_query() {
    let r = request(&[]);
    let l = labels(variable("label_names()", &r).unwrap());
    assert_eq!((l.start_ms, l.end_ms), (FROM_MS, TO_MS));
    let v = values_plan(variable("label_values(job)", &r).unwrap());
    assert_eq!((v.label.as_str(), v.selector.as_deref(), v.start_ms, v.end_ms), ("job", None, FROM_MS, TO_MS));
    let v = values_plan(variable("label_values(up, instance)", &r).unwrap());
    assert_eq!((v.label.as_str(), v.selector.as_deref()), ("instance", Some("up")));
    let v = values_plan(variable("label_values({__name__=~\"a.*\"}, __name__)", &r).unwrap());
    assert_eq!((v.label.as_str(), v.selector.as_deref()), ("__name__", Some("{__name__=~\"a.*\"}")));
    // Blanks and comments between the tokens.
    let v = values_plan(variable(" label_values( # c\n up{a=\"b\"} # d\n , job ) ", &r).unwrap());
    assert_eq!(v.label, "job");
    assert_eq!(v.selector.as_deref(), Some("up{a=\"b\"}"));
    assert_eq!(PromPlan::LabelNames(l).text(), "label_names()");
}

#[test]
fn the_example_of_7_56() {
    let r = request(&[("job", false, &["api"])]);
    let defs = vec![hune_core::sql::VariableDef::query("job", false, false, None)];
    let values = hune_core::sql::resolve_values(&defs, &r).unwrap();
    let range = hune_core::sql::check_time_range(FROM_MS, TO_MS).unwrap();
    let plan = hune_core::prom::prepare(
        &["label_values(up{job=~\"$job\"}, instance)"],
        &hune_core::prom::PromExpandRequest {
            values: &values,
            range,
            usage: PromUse::Variable,
            scrape_interval_ms: 15_000,
            max_query_size: BIG,
        },
    )
    .unwrap();
    assert_eq!(values_plan(plan.clone()).selector.as_deref(), Some("up{job=~\"api\"}"));
    assert_eq!(plan.text(), "label_values(up{job=~\"api\"}, instance)");
}

#[test]
fn a_variable_query_takes_the_matcher_rules_of_7_53() {
    let r = request(&[("m", false, &["a.b", "c\"d"]), ("t", false, &["x"])]);
    let v = values_plan(variable("label_values(up{job=~\"$m\", a='$t'}, instance)", &r).unwrap());
    assert_eq!(v.selector.as_deref(), Some("up{job=~\"(a\\\\.b|c\\\"d)\", a='x'}"));
    // A list in an equality matcher: refused.
    assert_eq!(variable("label_values(up{job=\"$m\"}, instance)", &r).unwrap_err().api_code(), "sql_invalid");
}

#[test]
fn a_variable_query_refuses_each_other_text() {
    let r = request(&[("t", false, &["x"])]);
    for text in [
        "",
        "up",
        "label_names",
        "label_names(x)",
        "label_values()",
        "label_values(up{}, job)",
        "label_values(up, $t)",
        "label_values($t)",
        "label_values(up, ${t})",
        "label_values(up, $__interval)",
        "label_values(up{a=\"b\"}[$__interval], job)",
        "label_values(up{a=$__interval}, job)",
        "label_values($t, job)",
        "label_values(up{$t=\"b\"}, job)",
        "label_values(up{\"$t\"=\"b\"}, job)",
        "label_values(up, \"job\")",
        "label_values(up, a:b)",
        "label_values(up{a=\"b\"}, job) + 1",
        "metrics(up)",
        "query_result(up)",
        "label_values(up{a=1}, job)",
        "label_values(up{a=\"b\" b=\"c\"}, job)",
        "label_values(up, job",
        "label_values(up{a=\"b\"}",
    ] {
        match variable(text, &r) {
            Err(PromExpandError::Invalid(_)) => {}
            other => panic!("{text:?}: {other:?}"),
        }
    }
    // Faults at the selector size: 32 matchers pass, 33 fail.
    let m = |n: usize| format!("label_values(up{{{}}}, job)", vec!["a=\"b\""; n].join(","));
    assert!(variable(&m(32), &r).is_ok());
    assert!(variable(&m(33), &r).is_err());
    // The label has 1,024 bytes at most.
    let l = |n: usize| format!("label_values(up, {})", "a".repeat(n));
    assert!(variable(&l(1024), &r).is_ok());
    assert!(variable(&l(1025), &r).is_err());
}

#[test]
fn the_selector_of_a_label_values_request_is_bounded_after_the_percent_escapes() {
    // `a` is not escaped: 16,384 bytes at most.
    let long = |n: usize| {
        let t = "a".repeat(n);
        let r = request(&[("t", false, &[t.as_str()])]);
        variable("label_values(up{job=\"$t\"}, job)", &r)
    };
    // `up{job="` is 3 + 4 + 1 + 3 + 3 = escaped, and `"}` is 6 more: count the exact size.
    let fixed = hune_core::prom::expand::escaped_len("up{job=\"\"}");
    let room = MAX_PROM_URL_QUERY_BYTES - fixed;
    assert!(long(room.min(1024)).is_ok());
    // A value of 1,024 bytes in 17 matchers is 17 x 1,024 bytes at least.
    let t = "a".repeat(1024);
    let r = request(&[("t", false, &[t.as_str()])]);
    let many = |n: usize| format!("label_values(up{{{}}}, job)", vec!["a=\"$t\""; n].join(","));
    assert!(variable(&many(10), &r).is_ok());
    match variable(&many(17), &r) {
        Err(PromExpandError::TooLarge { size, limit }) => {
            assert_eq!(limit, MAX_PROM_URL_QUERY_BYTES as u64);
            assert!(size > limit);
        }
        other => panic!("{other:?}"),
    }
    // A byte that is escaped counts three: 6,000 `"` in a value is too large only after the escapes.
    let t = "\"".repeat(1024);
    let r = request(&[("t", false, &[t.as_str()])]);
    // Each `"` gives `\"`, 2 bytes in the text and 6 after the percent escapes.
    assert!(matches!(variable(&many(5), &r), Err(PromExpandError::TooLarge { .. })));
}

#[test]
fn a_variable_query_has_no_step_and_no_macro() {
    let r = request(&[]);
    assert!(variable("label_names()", &r).unwrap().interval_ms().is_none());
}

// ---- 7.55 step 6: the size ----

#[test]
fn the_final_text_above_max_query_size_is_too_large() {
    let r = one(("t", false, &["abcdefghij"]));
    let ok = run_full("x{a=\"$t\"}", &r, panel(1200, None), FROM_MS, TO_MS, 17).unwrap();
    assert_eq!(ok.text().len(), 17);
    match run_full("x{a=\"$t\"}", &r, panel(1200, None), FROM_MS, TO_MS, 16) {
        Err(PromExpandError::TooLarge { size, limit }) => {
            assert_eq!(limit, 16);
            assert!(size > 16);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        run_full("x{a=\"$t\"}", &r, panel(1200, None), FROM_MS, TO_MS, 16).unwrap_err().api_code(),
        "sql_too_large"
    );
    // A stored text above the limit.
    assert!(matches!(
        run_full(&"a".repeat(50), &request(&[]), panel(1200, None), FROM_MS, TO_MS, 49),
        Err(PromExpandError::TooLarge { .. })
    ));
    // A list of 10,000 long values: the expansion stops at the limit.
    let big: Vec<String> = (0..10_000).map(|i| format!("{i:0>1000}")).collect();
    let refs: Vec<&str> = big.iter().map(String::as_str).collect();
    let r = one(("m", false, &refs));
    assert!(matches!(
        run_full("x{a=~\"$m\"}", &r, panel(1200, None), FROM_MS, TO_MS, 262_144),
        Err(PromExpandError::TooLarge { .. })
    ));
}

#[test]
fn timing_many_placeholders_of_a_long_list_stop_at_the_size_at_once() {
    // 1,000 placeholders of one `multi` variable with 10,000 values. The check and the copy build the text of one
    // placeholder form one time, and the copy stops at the limit: no work of 1,000 x 10,000 values.
    let owned: Vec<String> = (0..10_000).map(|i| format!("v{i:019}")).collect();
    let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
    let r = one(("m", false, &refs));
    for quote in ['"', '\'', '`'] {
        let text = format!("x{{a=~{quote}{}{quote}}}", "$m".repeat(1000));
        let start = std::time::Instant::now();
        let e = run_full(&text, &r, panel(1200, None), FROM_MS, TO_MS, 16_384).unwrap_err();
        let took = start.elapsed();
        assert!(matches!(e, PromExpandError::TooLarge { limit: 16_384, .. }), "{quote}: {e:?}");
        assert!(took.as_millis() < 500, "{quote}: prepare took {took:?} before sql_too_large");
    }
    // With room for the text, each placeholder gets the same text.
    let r = one(("m", false, &["a.b", "c"]));
    let text = format!("x{{a=~\"{}\"}}", "$m".repeat(1000));
    let out = run_full(&text, &r, panel(1200, None), FROM_MS, TO_MS, BIG).unwrap().text();
    assert_eq!(out, format!("x{{a=~\"{}\"}}", r"(a\\.b|c)".repeat(1000)));
}

// ---- Errors keep the place of the stored text ----

#[test]
fn a_fault_of_the_stored_text_has_a_line_and_a_column() {
    let r = request(&[]);
    let e = run("up\n  + $__from", &r).unwrap_err();
    match e {
        PromExpandError::Invalid(i) => assert_eq!((i.line, i.column), (Some(2), Some(5))),
        other => panic!("{other:?}"),
    }
    let e = run("up # é\n{a=\"b\"} ;", &r).unwrap_err();
    match e {
        PromExpandError::Invalid(i) => assert_eq!((i.line, i.column), (Some(2), Some(9))),
        other => panic!("{other:?}"),
    }
    // The lines are joined with LF.
    let values = resolved(&r);
    let range = hune_core::sql::check_time_range(FROM_MS, TO_MS).unwrap();
    let plan = hune_core::prom::prepare(
        &["sum(", "  up", ")"],
        &hune_core::prom::PromExpandRequest {
            values: &values,
            range,
            usage: panel(1200, None),
            scrape_interval_ms: 15_000,
            max_query_size: BIG,
        },
    )
    .unwrap();
    assert_eq!(plan.text(), "sum(\n  up\n)");
}

#[test]
fn the_messages_hold_no_value_of_a_variable() {
    let secret = "SeCrEt-VaLuE";
    let r = one(("m", false, &[secret, "b"]));
    for text in ["x{a=\"$m\"}", "$m", "x{a=\"${m:singlequote}\"}", "x{a=`${m:csv}x`;}"] {
        if let Err(e) = run(text, &r) {
            assert!(!e.to_string().contains(secret), "{text}: {e}");
        }
    }
}
