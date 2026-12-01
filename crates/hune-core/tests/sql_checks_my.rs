// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests of the checks at save for the dialect `mysql` (7.66): the changes of the items and of the warnings,
//! and the agreement of the checks with the expansion.

use hune_core::error::ErrorCode;
use hune_core::sql::{
    Dialect, ExpandError, ExpandRequest, RequestValues, SaveCheckResult, SqlInvalidKind, SqlUse, TextValueType,
    VariableDef, WarningKind, check_time_range, compute_interval, expand_for, resolve_values, save_checks,
    save_checks_for,
};

fn vars() -> Vec<VariableDef> {
    vec![
        VariableDef::text("t", TextValueType::Text),
        VariableDef::query("q", false, false, None),
        VariableDef::query("qm", true, true, None),
        VariableDef::custom("c", &["a", "b"], false, false, None),
        VariableDef::custom("cm", &["a", "b"], true, false, None),
    ]
}

fn check_use(sql: &str, usage: SqlUse) -> SaveCheckResult {
    save_checks_for(Dialect::MySql, sql, usage, &vars())
}

fn check(sql: &str) -> SaveCheckResult {
    check_use(sql, SqlUse::Panel)
}

fn codes(r: &SaveCheckResult) -> Vec<ErrorCode> {
    r.faults.iter().map(|f| f.code).collect()
}

fn clean(sql: &str) {
    let r = check(sql);
    assert!(r.faults.is_empty(), "{sql:?}: {:?}", r.faults);
}

fn fault(sql: &str, code: ErrorCode) {
    let r = check(sql);
    assert_eq!(codes(&r), vec![code], "{sql:?}: {:?}", r.faults);
}

#[test]
fn a_good_text_has_no_fault() {
    clean(
        "SELECT $__timeGroupAlias(ts, $__interval), COUNT(*) FROM x WHERE $__timeFilter(ts) AND a IN ($qm) \
         AND b = '$t' AND c = \"${c}\" GROUP BY 1",
    );
    clean("SELECT `${c}` FROM t WHERE x = ${t} AND y = '${qm:csv}' AND w REGEXP '${t:regex}'");
    clean("SELECT $__timeFrom, $__timeTo(), $__unixEpochFrom(), $__interval_s -- $__bad $t ${\n/* $__bad $t */");
    clean("SELECT $__timeGroup(ts, '5m'), $__unixEpochGroupAlias(n, '$q'), $__timeGroup(ts, '$__interval')");
    clean("WITH x AS (SELECT 1) SELECT * FROM x;");
    clean("SELECT 1 # 2");
    clean("VALUES ROW(1), ROW(2)");
}

#[test]
fn the_other_dialects_do_not_change() {
    let r = save_checks("SELECT $__timeInterval(ts) FROM t", SqlUse::Panel, &vars());
    assert!(r.faults.is_empty());
    // The same text is a fault for `mysql`.
    fault("SELECT $__timeInterval(ts) FROM t", ErrorCode::BadFormat);
    // A text that is a clean text for ClickHouse and not for MySQL, and the other way round.
    let mine = save_checks_for(Dialect::MySql, "SELECT 1 /*! x */", SqlUse::Panel, &vars());
    let theirs = save_checks_for(Dialect::ClickHouse, "SELECT 1 /*! x */", SqlUse::Panel, &vars());
    assert!(!mine.faults.is_empty() && theirs.faults.is_empty());
}

#[test]
fn item_1_lexer_errors() {
    for sql in [
        "SELECT 'a",
        "SELECT \"a",
        "SELECT `a",
        "SELECT /* a",
        "SELECT X'41",
        "SELECT 'a\\'",
        "SELECT 1 /*! x */",
        "SELECT 1 /*!50000 x */",
        "SELECT 1 /*M!100000 x */",
        "SELECT 1 /*m!100000 x */",
        "SELECT /*+ SET_VAR(a=1) */ 1",
        "SELECT 1\0",
    ] {
        let r = check(sql);
        assert!(
            !r.faults.is_empty() && r.faults.iter().all(|f| f.code == ErrorCode::BadFormat),
            "{sql:?}: {:?}",
            r.faults
        );
    }
    // The message names the refused form.
    let r = check("SELECT 1 /*! x */");
    assert!(r.faults.iter().any(|f| f.message.contains("/*!")), "{:?}", r.faults);
    let r = check("SELECT 1\0");
    assert!(r.faults.iter().any(|f| f.message.contains("NUL")), "{:?}", r.faults);
    // A backslash outside a string is a statement fault, a backtick name has no backslash escape.
    clean("SELECT 'a\\'' || 'b'");
    clean("SELECT `a\\` FROM t");
    // The position of the fault.
    let r = check("SELECT 1\nFROM 'abc");
    let f = &r.faults[0];
    assert_eq!((f.code, f.line_index, f.column), (ErrorCode::BadFormat, 1, 6));
    let r = check("SELECT 1\nFROM t /*+ x */");
    let f = r.faults.iter().find(|f| f.message.contains("/*+")).unwrap();
    assert_eq!((f.line_index, f.column), (1, 8));
}

#[test]
fn item_2_statement_check_of_7_65() {
    for sql in [
        "SHOW TABLES",
        "SELECT 1; SELECT 2",
        "SELECT * FROM t INTO OUTFILE '/tmp/x'",
        "SELECT * FROM t FOR UPDATE",
        "SELECT * FROM t FOR SHARE",
        "SELECT * FROM t LOCK IN SHARE MODE",
        "SELECT SLEEP(1)",
        "SELECT `sleep` (1)",
        "SELECT @a := 1",
        "SELECT @@hostname",
        "SELECT ?",
        "SELECT _latin1'a'",
        "SELECT NEXT VALUE FOR s",
        "DO SLEEP(1)",
        "-- only a comment",
        "SELECT \\N",
    ] {
        fault(sql, ErrorCode::BadFormat);
    }
    clean("(SELECT 1) UNION ALL (SELECT 2)");
    clean("TABLE shop.orders");
    clean("SELECT 1 AS `update`");
    clean("SELECT REPLACE(name, 'a', 'b') FROM t");
    clean("SELECT _utf8mb4'a'");
}

#[test]
fn item_3_a_name_that_the_table_does_not_list() {
    for sql in [
        "SELECT $__timeFilter_ms(ts)",
        "SELECT $__timeInterval(ts)",
        "SELECT $__fromTime",
        "SELECT $__dateFilter(ts)",
        "SELECT $__nothing",
        "SELECT $__interval",
        "SELECT x > $__interval",
        "SELECT ${__from:csv}",
        "SELECT $__timefilter(ts)",
    ] {
        fault(sql, ErrorCode::BadFormat);
    }
    let r = check("SELECT $__fromTime");
    assert_eq!(r.faults[0].message, "$__fromTime is not a macro of Hune");
    // The ad hoc filters are a form of ClickHouse.
    let r = check("SELECT 1 WHERE $__adhocFilters");
    assert_eq!(codes(&r), vec![ErrorCode::NotPermitted]);
}

#[test]
fn item_4_the_arguments() {
    for sql in [
        "SELECT $__timeFilter()",
        "SELECT $__timeFilter(a, b)",
        "SELECT $__timeFilter",
        "SELECT $__time",
        "SELECT $__timeGroup(ts)",
        "SELECT $__timeGroup(ts, '5m', 0)",
        "SELECT $__timeGroupAlias(ts, '5m', previous)",
        "SELECT $__unixEpochGroup(ts, '5m', NULL)",
        "SELECT $__timeFrom(1)",
        "SELECT $__interval_s()",
        "SELECT $__from()",
        "SELECT $__timeGroup(ts, 5m)",
        "SELECT $__timeGroup(ts, '1h30m')",
        "SELECT $__timeGroup(ts, '1.5s')",
        "SELECT $__timeGroup(ts, '0s')",
        "SELECT $__timeGroup(ts, '2y')",
        "SELECT $__timeGroup(ts, 'x')",
        "SELECT $__timeGroup(ts, '5m' '1')",
        "SELECT $__timeGroup(ts, \"5m\")",
        "SELECT $__timeGroup(ts, X'35')",
        "SELECT $__timeGroup(ts, ${__interval:csv})",
        "SELECT $__timeGroup(ts, $q)",
        "SELECT $__conditionalAll(a, $t)",
    ] {
        fault(sql, ErrorCode::BadFormat);
    }
    clean("SELECT $__timeFrom ()");
    clean("SELECT $__timeFrom( )");
    clean("SELECT $__unixEpochNanoTo()");
}

#[test]
fn item_5_the_interval_in_the_sql_of_a_variable_and_of_an_annotation() {
    for sql in [
        "SELECT $__interval_s",
        "SELECT $__interval_ms",
        "SELECT $__timeGroup(ts, $__interval)",
        "SELECT $__timeGroup(ts, ${__interval})",
        "SELECT $__unixEpochGroupAlias(ts, '$__interval')",
    ] {
        for usage in [SqlUse::Variable, SqlUse::Annotation] {
            let r = check_use(sql, usage);
            assert_eq!(codes(&r), vec![ErrorCode::NotPermitted], "{sql}: {:?}", r.faults);
        }
        // In a panel the same text is good.
        clean(sql);
    }
    let r = check_use("SELECT $__timeGroup(ts, '5m'), $__timeFrom, $__from", SqlUse::Variable);
    assert!(r.faults.is_empty(), "{:?}", r.faults);
}

#[test]
fn item_6_does_not_apply_and_item_8_covers_a_prefixed_string() {
    // The dialect has no dollar quote: `$$` and `$tag$` are words, and the text between them is code.
    clean("SELECT $$ $t $$");
    clean("SELECT $tag$ ${q} $tag$");
    // A placeholder of a variable of the document in a prefixed string is a document error.
    for sql in ["SELECT B'$t'", "SELECT b'${t}'", "SELECT X'${t}'", "SELECT x'$q'", "SELECT N'$t'", "SELECT n'${c}'"] {
        let r = check(sql);
        assert_eq!(codes(&r), vec![ErrorCode::NotPermitted], "{sql}: {:?}", r.faults);
    }
    // A name that is not a variable of the document is warning 1 and no fault.
    let r = check("SELECT X'$nothing'");
    assert!(r.faults.is_empty());
    assert!(r.warnings.iter().any(|w| w.kind == WarningKind::UnknownVariable), "{:?}", r.warnings);
    // `E'..'` and `U&'..'` are a word and a string: the placeholder is a value.
    clean("SELECT E'$t', _utf8mb4'$t'");
}

#[test]
fn item_8_the_table_of_7_8_in_a_string_and_a_name() {
    fault("SELECT '$qm'", ErrorCode::NotPermitted);
    fault("SELECT \"$qm\"", ErrorCode::NotPermitted);
    clean("SELECT '${qm:csv}'");
    clean("SELECT \"${qm:csv}\"");
    fault("SELECT '${t:singlequote}'", ErrorCode::NotPermitted);
    fault("SELECT \"${t:sqlstring}\"", ErrorCode::NotPermitted);
    // A double quote mark starts a string, not a name.
    clean("SELECT \"$t\"");
    fault("SELECT `$t`", ErrorCode::NotPermitted);
    clean("SELECT `$c`");
    fault("SELECT `$cm`", ErrorCode::NotPermitted);
    fault("SELECT ${t:regex}", ErrorCode::NotPermitted);
    fault("SELECT `${c:json}`", ErrorCode::NotPermitted);
    clean("SELECT '${t:json}', \"${t:pipe}\"");
}

#[test]
fn items_10_to_16_and_19_do_not_apply_but_16_and_19_do() {
    // A candidate of 7.6a gives `not_permitted` (item 16).
    for sql in ["SELECT {id:UInt32}", "SELECT {a:String} FROM t", "SELECT x FROM t WHERE y = {b:Int64}"] {
        let r = check(sql);
        assert!(
            !r.faults.is_empty() && r.faults.iter().all(|f| f.code == ErrorCode::NotPermitted),
            "{sql}: {:?}",
            r.faults
        );
    }
    // The macro of the ad hoc filters gives `not_permitted` (item 19).
    let r = check("SELECT 1 WHERE $__adhocFilters");
    assert_eq!(codes(&r), vec![ErrorCode::NotPermitted]);
}

#[test]
fn warnings() {
    let r = check("SELECT '$__timeFrom', \"$__from\", `$__interval` -- x\n, '${nope}' /* $z */, '[[t]]' , '${t:date}'");
    let kinds: Vec<WarningKind> = r.warnings.iter().map(|w| w.kind).collect();
    assert!(r.faults.is_empty(), "{:?}", r.faults);
    assert_eq!(
        kinds,
        vec![
            WarningKind::MacroInLiteral,
            WarningKind::MacroInLiteral,
            WarningKind::MacroInLiteral,
            WarningKind::UnknownVariable,
            WarningKind::DoubleBracket,
            WarningKind::UnknownFormatInString,
        ]
    );
    // The interval of a group macro is no text: no warning.
    let r = check("SELECT $__timeGroup(ts, '$__interval'), $__timeGroup(ts, $__interval)");
    assert!(r.faults.is_empty() && r.warnings.is_empty(), "{:?} {:?}", r.faults, r.warnings);
    // Warning 3 of 7.18 does not apply.
    let r = check("SELECT 1 FROM t FINAL SETTINGS x");
    assert!(r.warnings.iter().all(|w| w.kind != WarningKind::FinalOrSettings));
    let r = save_checks("SELECT 1 FROM t FINAL", SqlUse::Panel, &vars());
    assert!(r.warnings.iter().any(|w| w.kind == WarningKind::FinalOrSettings));
}

#[test]
fn the_comment_rules_of_the_dialect_apply_to_the_checks() {
    // `--` and a letter is code: the macro is checked. `-- ` is a comment: the macro is not read.
    fault("SELECT 1--$__nothing", ErrorCode::BadFormat);
    clean("SELECT 1 -- $__nothing\n");
    clean("SELECT 1 # $__nothing\n");
    fault("SELECT 1 #\n$__nothing", ErrorCode::BadFormat);
    // `1e--` and a space start a comment: the macro after it on the same line is a comment.
    clean("SELECT 1e-- $__nothing\n");
    // A block comment does not nest: the text after the first closing mark is code.
    fault("SELECT /* a /* b */ $__nothing */ 1", ErrorCode::BadFormat);
}

/// A document fault of the expansion is a fault of the checks at save.
#[test]
fn the_expansion_and_the_checks_agree() {
    let defs = vars();
    let mut request = RequestValues::new();
    request.insert("t", false, &["x"]);
    request.insert("q", false, &["x"]);
    request.insert("qm", false, &["x"]);
    request.insert("c", false, &["a"]);
    request.insert("cm", false, &["a"]);
    let resolved = resolve_values(&defs, &request).unwrap();
    let range = check_time_range(1_794_211_200_000, 1_794_232_800_000).unwrap();
    let interval = compute_interval(&range, 1200, 1).unwrap();
    for sql in [
        "SELECT B'$t'",
        "SELECT n'${t}'",
        "SELECT `$t`",
        "SELECT '${t:singlequote}'",
        "SELECT ${t:json}",
        "SELECT $__nothing",
        "SELECT $__timeInterval(ts)",
        "SELECT $__timeFilter()",
        "SELECT $__timeGroup(ts, 5m)",
        "SELECT $__timeGroup(ts, '2y')",
        "SELECT $__timeGroup(ts, '5m', 0)",
        "SELECT $__interval",
        "SELECT ${nope:zz}",
        "SELECT '$qm'",
        "SELECT \"$qm\"",
    ] {
        let req = ExpandRequest {
            keys: None,
            sql,
            values: &resolved,
            range,
            interval: Some(interval),
            max_query_size: 10_000,
        };
        match expand_for(Dialect::MySql, &req) {
            Err(ExpandError::Invalid(i)) if i.kind != SqlInvalidKind::Statement && i.kind != SqlInvalidKind::Lexer => {
                assert!(!check(sql).faults.is_empty(), "{sql}");
            }
            other => panic!("{sql}: {other:?}"),
        }
    }
    // The faults of the lexer and of the statement check agree too.
    for sql in ["SELECT 'a", "SELECT 1 /*! x */", "SELECT SLEEP(1)", "SHOW TABLES", "SELECT 1\0"] {
        let req = ExpandRequest {
            keys: None,
            sql,
            values: &resolved,
            range,
            interval: Some(interval),
            max_query_size: 10_000,
        };
        assert!(matches!(expand_for(Dialect::MySql, &req), Err(ExpandError::Invalid(_))), "{sql:?}");
        assert!(!check(sql).faults.is_empty(), "{sql:?}");
    }
}
