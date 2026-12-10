// SPDX-License-Identifier: MIT OR Apache-2.0
//! The checks at save for the kind `prometheus` (7.59): the items PR1 to PR6, the item PR7 helper and the warnings
//! 1 to 3. The save and the run agree: a text that the save accepts is not refused by the run for a document fault.

mod prom_common;

use hune_core::error::ErrorCode;
use hune_core::limits::{MAX_ERRORS, MAX_WARNINGS};
use hune_core::prom::{
    PromItem, PromSaveResult, PromWarning, SaveContext, instant_fault, save_checks, save_checks_adhoc, save_checks_into,
};
use hune_core::report::SaveReport;
use hune_core::sql::{SqlUse, TextValueType, VariableDef};
use prom_common::defs;

const PANEL: &str = "/sections/0/panels/2/data/query/sql";

fn save_as(lines: &[&str], usage: SqlUse) -> PromSaveResult {
    let d = defs();
    save_checks(lines, &SaveContext { variables: &d, usage })
}

fn save(text: &str) -> PromSaveResult {
    save_as(&[text], SqlUse::Panel)
}

fn items(text: &str) -> Vec<(PromItem, ErrorCode)> {
    save(text).faults.iter().map(|(i, f)| (*i, f.code)).collect()
}

fn warnings(text: &str) -> Vec<PromWarning> {
    save(text).warnings.iter().map(|w| w.kind).collect()
}

use ErrorCode::{BadFormat, NotPermitted};
use PromItem::*;

#[test]
fn a_good_text_has_no_item_and_no_warning() {
    for t in [
        "up",
        "sum by (instance) (rate(http_requests_total{job=~\"$m\", code!=\"500\"}[$__rate_interval]))",
        "up{a=\"$t\", b=~\"$m\", c='$c', d=`$q`}",
        "up{a=\"${t:raw}\", b=~\"${m:pipe}\", c=\"${m:csv}\"}",
        "x[$__interval:$__interval_ms] # $t \"\n",
        "label_replace(up, \"d\", \"$1\", \"s\", \"(.*)\")",
        "${__interval}",
    ] {
        let r = save(t);
        assert!(r.faults.is_empty() && r.warnings.is_empty(), "{t}: {r:?}");
    }
}

#[test]
fn pr1_a_lexer_error() {
    for t in ["up ;", "up{a=\"b}", "up{a=`b}", "up $", "up ${", "up ${a:date}", "up \u{a0}", "up !", "up ?", "up \\"] {
        let got = items(t);
        assert!(got.iter().any(|(i, c)| *i == Pr1 && *c == BadFormat), "{t}: {got:?}");
    }
    // The pointer and the position name the SQL line.
    let r = save_as(&["up", "  + ;"], SqlUse::Panel);
    assert_eq!(r.faults.len(), 1);
    let f = &r.faults[0].1;
    assert_eq!((f.line_index, f.column), (1, 5));
    let e = f.to_validation_error(PANEL);
    assert_eq!(e.pointer, format!("{PANEL}/1"));
    assert_eq!(e.code, BadFormat);
    assert!(e.message.starts_with("column 5: "), "{}", e.message);
}

#[test]
fn pr2_a_macro_or_a_name_that_is_not_valid_in_code() {
    for t in [
        "$__from",
        "$__timeFilter",
        "$__",
        "${__interval:csv}",
        "$__interval(",
        "${__range}(1)",
        "$nope",
        "${nope}",
        "${nope:csv}",
        "$1",
    ] {
        assert_eq!(items(t), [(Pr2, BadFormat)], "{t}");
    }
    assert!(items("$__interval (1)").is_empty());
    assert!(items("x $__interval_ms $__rate_interval_ms $__range $__range_s $__range_ms").is_empty());
}

#[test]
fn pr3_a_placeholder_of_a_variable_outside_a_matcher_value() {
    for t in [
        "$t",
        "${t:csv}",
        "up{$t=\"b\"}",
        "up[$t]",
        "up offset $t",
        "up{\"$t\"=\"b\"}",
        "{\"$t\"}",
        "f(\"$t\")",
        "label_replace(up, \"d\", \"$t\", \"s\", \"(.*)\")",
        "up == \"$t\"",
        "up{a=(\"$t\")}",
        "up[5m:\"$t\"]",
        "up{a=\"b\"} == bool `$t`",
    ] {
        assert_eq!(items(t), [(Pr3, NotPermitted)], "{t}");
    }
    // A matcher value is the one place.
    assert!(items("up{a=\"$t\"}").is_empty());
    assert!(items("up{a!=\"$t\", b=~'$t', c!~`$t`}").is_empty());
    assert!(items("up{a=\n# c\n\"$t\"}").is_empty());
}

#[test]
fn pr4_a_format_that_the_table_refuses() {
    // singlequote and sqlstring for each operator and variable.
    for op in ["=", "!=", "=~", "!~"] {
        for f in ["singlequote", "sqlstring"] {
            let t = format!("up{{a{op}\"${{t:{f}}}\"}}");
            assert_eq!(items(&t), [(Pr4, NotPermitted)], "{t}");
        }
    }
    // A list in `=` and `!=` with no format or with raw.
    for t in ["up{a=\"$m\"}", "up{a!=\"$m\"}", "up{a=\"${m:raw}\"}", "up{a=\"$qa\"}", "up{a=\"$cm\"}", "up{a=\"$av\"}"]
    {
        assert_eq!(items(t), [(Pr4, NotPermitted)], "{t}");
    }
    // A list with raw in `=~`.
    for t in ["up{a=~\"${m:raw}\"}", "up{a!~\"${cm:raw}\"}", "up{a=~\"${av:raw}\"}"] {
        assert_eq!(items(t), [(Pr4, NotPermitted)], "{t}");
    }
    // A format that 7.9 does not list.
    for t in ["up{a=\"${t:date}\"}", "up{a=~\"${m:uriencode}\"}"] {
        assert_eq!(items(t), [(Pr4, NotPermitted)], "{t}");
    }
    // What the table accepts.
    for t in [
        "up{a=\"$t\"}",
        "up{a=\"${t:raw}\"}",
        "up{a=\"${m:csv}\"}",
        "up{a=\"${m:json}\"}",
        "up{a=\"${m:pipe}\"}",
        "up{a=~\"$m\"}",
        "up{a=~\"${m:regex}\"}",
        "up{a=~\"${t:raw}\"}",
        "up{a=\"${t:regex}\"}",
        "up{a=\"${av:csv}\"}",
        "up{a=\"$c\"}",
        "up{a=\"$k\"}",
        "up{a=\"$iv\"}",
    ] {
        assert!(items(t).is_empty(), "{t}: {:?}", items(t));
    }
}

#[test]
fn pr4_a_placeholder_of_an_adhoc_variable() {
    let d = defs();
    let ctx = SaveContext { variables: &d, usage: SqlUse::Panel };
    for t in ["up{a=\"$filters\"}", "up{a=~\"${filters}\"}", "$filters", "f(\"$filters\")"] {
        let r = save_checks_adhoc(&[t], &ctx, &["filters"]);
        assert_eq!(r.faults.iter().map(|(i, f)| (*i, f.code)).collect::<Vec<_>>(), [(Pr4, NotPermitted)], "{t}");
    }
    // Without the name, the string only gets the warning 1.
    let r = save_checks_adhoc(&["up{a=\"$filters\"}"], &ctx, &[]);
    assert!(r.faults.is_empty());
}

#[test]
fn pr5_the_query_of_a_variable() {
    let ok = [
        "label_names()",
        "label_values(job)",
        "label_values(up, job)",
        "label_values(up{a=\"$t\", b=~\"$m\"}, job)",
        "label_values({__name__=~\"a.*\"}, __name__)",
        " label_values( # c\n up , job ) ",
    ];
    for t in ok {
        let r = save_as(&[t], SqlUse::Variable);
        assert!(r.faults.is_empty(), "{t}: {r:?}");
    }
    let bad = [
        "up",
        "",
        "label_names(x)",
        "label_values()",
        "label_values(up{}, job)",
        "label_values(up, \"job\")",
        "label_values(up, a:b)",
        "metrics(up)",
        "query_result(up)",
        "label_values(up, job) + 1",
        "label_values(up{a=1}, job)",
        "label_values(up{a=\"b\" b=\"c\"}, job)",
    ];
    for t in bad {
        let r = save_as(&[t], SqlUse::Variable);
        assert!(r.faults.iter().any(|(i, f)| *i == Pr5 && f.code == BadFormat), "{t}: {r:?}");
    }
    // A placeholder in the label, a macro anywhere and a placeholder in code: PR5, with bad_format.
    for t in [
        "label_values(up, $t)",
        "label_values(up, ${t})",
        "label_values($t)",
        "label_values(up, $__interval)",
        "label_values(up{a=\"b\"}[$__range], job)",
        "label_values(up{a=$__interval}, job)",
        "label_values($nope, job)",
    ] {
        let r = save_as(&[t], SqlUse::Variable);
        assert!(!r.faults.is_empty(), "{t}");
        assert!(r.faults.iter().all(|(i, f)| *i == Pr5 && f.code == BadFormat), "{t}: {r:?}");
    }
    // The macros are valid for a panel and for an annotation.
    assert!(save_as(&["x[$__interval]"], SqlUse::Annotation).faults.is_empty());
    // 32 matchers pass and 33 do not.
    let m = |n: usize| format!("label_values(up{{{}}}, job)", vec!["a=\"b\""; n].join(","));
    assert!(save_as(&[&m(32)], SqlUse::Variable).faults.is_empty());
    assert_eq!(save_as(&[&m(33)], SqlUse::Variable).faults.len(), 1);
    // A form that is wrong in a text with several lines gives the line.
    let r = save_as(&["label_values(up,", "  job) x"], SqlUse::Variable);
    assert_eq!(r.faults.len(), 1);
    assert_eq!((r.faults[0].1.line_index, r.faults[0].1.column), (1, 8));
}

#[test]
fn pr6_a_raw_string_with_author_text_that_holds_a_backslash_or_a_backtick() {
    let d = vec![
        VariableDef::custom("co", &["a", "b`c"], false, false, None),
        VariableDef::custom("open", &["a", "b`c"], false, false, None).with_open(true),
        VariableDef::query("av", true, true, Some("x`y")),
        VariableDef::constant("kc", "k`v"),
        VariableDef::text("t", TextValueType::Text),
        VariableDef::custom("fine", &["a"], false, false, None),
        VariableDef::custom("cb", &["a", "b\\"], false, false, None),
        VariableDef::query("avb", true, true, Some("x\\y")),
        VariableDef::constant("kb", "k\\v"),
    ];
    let ctx = SaveContext { variables: &d, usage: SqlUse::Panel };
    let run = |t: &str| save_checks(&[t], &ctx).faults.iter().map(|(i, f)| (*i, f.code)).collect::<Vec<_>>();
    assert_eq!(run("up{a=`$co`}"), [(Pr6, BadFormat)]);
    assert_eq!(run("up{a=~`${co:raw}`}"), [(Pr6, BadFormat)]);
    assert_eq!(run("up{a=~`$av`}"), [(Pr6, BadFormat)]);
    assert_eq!(run("up{a=`$kc`}"), [(Pr6, BadFormat)]);
    // A backslash in the author text is the same fault: VictoriaMetrics reads it as an escape in a raw string.
    assert_eq!(run("up{a=`$cb`}"), [(Pr6, BadFormat)]);
    assert_eq!(run("up{a=~`$avb`}"), [(Pr6, BadFormat)]);
    assert_eq!(run("up{a=`$kb`}"), [(Pr6, BadFormat)]);
    assert!(run("up{a=\"$cb\"}").is_empty());
    assert!(run("up{a='$kb'}").is_empty());
    let msg = save_checks(&["up{a=`$kb`}"], &ctx).faults[0].1.message.clone();
    assert!(msg.contains("backslash or a backtick"), "{msg}");
    // The other two forms of string take the backtick. An open variable, a text variable and a clean option are fine.
    assert!(run("up{a=\"$co\"}").is_empty());
    assert!(run("up{a='$kc'}").is_empty());
    assert!(run("up{a=`$open`}").is_empty());
    assert!(run("up{a=`$t`}").is_empty());
    assert!(run("up{a=`$fine`}").is_empty());
}

#[test]
fn pr6_timing_reads_the_author_text_of_a_variable_one_time() {
    // 5,000 placeholders of a closed custom variable with 10,000 options of 300 bytes in a raw string. The check reads
    // the options one time for the variable, not one time for each placeholder.
    let owned: Vec<String> = (0..10_000).map(|i| format!("{i:0300}")).collect();
    let options: Vec<&str> = owned.iter().map(String::as_str).collect();
    let mut with_tick = owned.clone();
    with_tick.push("a`b".to_owned());
    let tick_options: Vec<&str> = with_tick.iter().map(String::as_str).collect();
    let d = vec![
        VariableDef::custom("c", &options, false, false, None),
        VariableDef::custom("ct", &tick_options, false, false, None),
    ];
    let ctx = SaveContext { variables: &d, usage: SqlUse::Panel };
    let text = format!("x{{a=~`{}`}}", "$c".repeat(5000));
    let start = std::time::Instant::now();
    let r = save_checks(&[text.as_str()], &ctx);
    let took = start.elapsed();
    assert!(r.faults.is_empty(), "{:?}", r.faults.first());
    assert!(took.as_millis() < 500, "save_checks took {took:?}");
    // The result for each placeholder stays the same: each one gives its item.
    let text = format!("x{{a=~`{}`}}", "$ct".repeat(5000));
    let start = std::time::Instant::now();
    let r = save_checks(&[text.as_str()], &ctx);
    let took = start.elapsed();
    assert!(r.faults.iter().all(|(i, f)| *i == Pr6 && f.code == BadFormat));
    assert_eq!(r.faults.len(), MAX_ERRORS - 1);
    assert!(r.more_faults);
    assert!(took.as_millis() < 500, "save_checks took {took:?}");
}

#[test]
fn pr7_the_item_for_instant_on_another_kind() {
    let e = instant_fault("/sections/0/panels/2/data/query/instant");
    assert_eq!(e.pointer, "/sections/0/panels/2/data/query/instant");
    assert_eq!(e.code, NotPermitted);
    assert!(e.message.contains("instant"));
}

#[test]
fn warning_1_a_name_in_a_string_that_is_not_a_variable() {
    assert_eq!(warnings("up{a=\"$nope\"}"), [PromWarning::UnknownVariable]);
    assert_eq!(warnings("up{a=~\"${nope}\"}"), [PromWarning::UnknownVariable]);
    assert_eq!(warnings("f(\"$nope\")"), [PromWarning::UnknownVariable]);
    assert_eq!(warnings("up{a=`$nope`}"), [PromWarning::UnknownVariable]);
    // A `$` with digits only gives no warning: a group of `label_replace`.
    assert!(warnings("label_replace(up, \"d\", \"$1\", \"s\", \"(.*)\")").is_empty());
    assert!(warnings("f(\"$12\")").is_empty());
    // A name that starts with `__` is not a placeholder of a variable.
    assert!(warnings("f(\"$__from\")").is_empty());
    // A comment is not read.
    assert!(warnings("up # \"$nope\"\n").is_empty());
    let r = save("up{a=\"b\",\n  c=\"$nope\"}");
    assert_eq!((r.warnings[0].line_index, r.warnings[0].column), (1, 6));
    let (pointer, message) = r.warnings[0].to_pointer_message(PANEL);
    assert_eq!(pointer, format!("{PANEL}/1"));
    assert_eq!(message, "column 6: $nope is not a variable of the document");
}

#[test]
fn warning_2_a_double_bracket_with_the_name_of_a_variable() {
    assert_eq!(warnings("up{a=\"[[t]]\"}"), [PromWarning::DoubleBracket]);
    assert_eq!(warnings("f(\"[[m]]\")"), [PromWarning::DoubleBracket]);
    assert_eq!(warnings("up[[t]]"), [PromWarning::DoubleBracket]);
    assert!(warnings("up{a=\"[[nope]]\"}").is_empty());
    assert!(warnings("up # [[t]]\n").is_empty());
}

#[test]
fn warning_3_a_macro_name_in_a_string_or_a_comment() {
    for t in [
        "up{a=\"$__interval\"}",
        "up{a=\"${__rate_interval_ms}\"}",
        "f(\"$__range\")",
        "up # $__range_ms\n",
        "up{a=`$__interval`}",
    ] {
        assert_eq!(warnings(t), [PromWarning::MacroInText], "{t}");
    }
    assert!(warnings("up{a=\"$__from\"}").is_empty());
    assert!(warnings("up # $__intervalx").is_empty());
    assert!(warnings("[$__interval]").is_empty());
    let r = save("up # $__interval\n");
    assert_eq!((r.warnings[0].line_index, r.warnings[0].column), (0, 6));
}

#[test]
fn the_items_come_in_the_order_of_their_position() {
    let r = save_as(&["$nope ;", "up{a=\"$m\"} $__x"], SqlUse::Panel);
    let got: Vec<(usize, usize, PromItem)> = r.faults.iter().map(|(i, f)| (f.line_index, f.column, *i)).collect();
    assert_eq!(got, [(0, 1, Pr2), (0, 7, Pr1), (1, 7, Pr4), (1, 12, Pr2)]);
}

#[test]
fn the_lists_stop_at_their_caps() {
    // One text with many faults: the report keeps the first ones and one last item.
    let text = "$a ".repeat(MAX_ERRORS * 3);
    let d = defs();
    let ctx = SaveContext { variables: &d, usage: SqlUse::Panel };
    let mut report = SaveReport::new();
    save_checks_into(&[text.as_str()], &ctx, PANEL, &mut report);
    assert_eq!(report.errors().len(), MAX_ERRORS);
    assert_eq!(report.errors().last().unwrap().code, ErrorCode::TooManyErrors);
    assert_eq!(report.errors()[0].pointer, format!("{PANEL}/0"));
    assert!(report.errors()[..MAX_ERRORS - 1].iter().all(|e| e.code == BadFormat));
    // The warnings.
    let text = "f(\"$nope\") ".repeat(MAX_WARNINGS * 3);
    let mut report = SaveReport::new();
    save_checks_into(&[text.as_str()], &ctx, PANEL, &mut report);
    assert_eq!(report.warnings().len(), MAX_WARNINGS);
    assert!(report.warnings().last().unwrap().is_list_stop());
    assert!(report.errors().is_empty());
    // A list that is full makes more room for nothing: a second text adds no item.
    save_checks_into(&[text.as_str()], &ctx, PANEL, &mut report);
    assert_eq!(report.warnings().len(), MAX_WARNINGS);
    // Items of the lowest positions stay, also when a late fault comes first in the walk.
    let late = format!("{}{}", "f(\"$nope\") ".repeat(MAX_WARNINGS * 2), "$__interval(");
    let r = save_checks(&[late.as_str()], &SaveContext { variables: &d, usage: SqlUse::Panel });
    assert_eq!(r.faults.len(), 1);
    assert!(r.more_warnings);
    assert_eq!(r.warnings.len(), MAX_WARNINGS - 1);
}

#[test]
fn timing_the_checks_are_linear_in_the_length_of_the_text() {
    let d = defs();
    let ctx = SaveContext { variables: &d, usage: SqlUse::Panel };
    let hostile = ["$ ", "${a", "[[t]]", "\"$t", "`$m", "# $__interval\n", "x{a=\"$t\"}", "$$$", "\"\\"];
    for piece in hostile {
        let text = piece.repeat(200_000 / piece.len());
        let start = std::time::Instant::now();
        let _ = save_checks(&[text.as_str()], &ctx);
        let _ = save_checks(&[text.as_str()], &SaveContext { variables: &d, usage: SqlUse::Variable });
        assert!(start.elapsed().as_secs() < 10, "{piece:?}");
    }
}

#[test]
fn the_save_and_the_run_agree_on_the_document_faults() {
    // A text that the save accepts is never refused by the run with `sql_invalid`, for a document fault.
    use prom_common::{request, run};
    let r = request(&[
        ("t", false, &["a"]),
        ("m", false, &["a", "b"]),
        ("q", false, &["v"]),
        ("qa", true, &["x", "y"]),
        ("av", true, &[]),
        ("c", false, &["a.b"]),
        ("cm", true, &[]),
        ("iv", false, &["5m"]),
    ]);
    let texts = [
        "up{a=\"$t\"}",
        "up{a=~\"$m\"}",
        "up{a=\"${m:csv}\"}",
        "up{a=~\"${qa}\"}",
        "up{a=~\"$av\"}",
        "up{a=\"$c\", b=\"$iv\", c=~\"$cm\"}",
        "up{a=\"$nope\"} # $t\n",
        "x[$__interval] + $__range_ms",
        "up{a=\"${t:raw}\"}",
        "up{a=~'${m:pipe}'}",
        "up{a=`$q`}",
    ];
    for t in texts {
        let s = save(t);
        assert!(s.faults.is_empty(), "{t}: {s:?}");
        run(t, &r).unwrap_or_else(|e| panic!("{t}: {e}"));
    }
    let refused = [
        "$t",
        "up{a=\"$m\"}",
        "up{a=\"${t:singlequote}\"}",
        "f(\"$t\")",
        "$__from",
        "$__interval(",
        "up ;",
        "up{a=\"${t:date}\"}",
    ];
    for t in refused {
        assert!(!save(t).faults.is_empty(), "{t}");
        assert_eq!(run(t, &r).unwrap_err().api_code(), "sql_invalid", "{t}");
    }
}
