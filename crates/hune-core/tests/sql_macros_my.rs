// SPDX-License-Identifier: MIT OR Apache-2.0
//! The macros of the dialect `mysql` (7.63) and the interval argument of a group macro (7.23).
//!
//! Each row of the table of 7.63 is a test with its exact text. The worked example of 7.63 runs byte for
//! byte. The known differences from Grafana that 7.63 lists are tests too. The texts are written here by hand
//! from the table of the specification: they are not computed from the code.

use hune_core::sql::macros::{AnyMacro, MyMacro, PgMacro, lookup};
use hune_core::sql::{
    Dialect, ExpandError, ExpandRequest, RequestValues, SqlInvalidKind, TextValueType, VariableDef, check_time_range,
    compute_interval, expand_for, resolve_values,
};

/// 2026-11-09T08:00:00Z and 2026-11-09T14:00:00Z, the range of 7.3.
const FROM: i64 = 1_794_211_200_000;
const TO: i64 = 1_794_232_800_000;

struct Case {
    defs: Vec<VariableDef>,
    values: RequestValues,
}

impl Case {
    fn new(defs: Vec<VariableDef>) -> Case {
        Case { defs, values: RequestValues::new() }
    }

    fn set(mut self, name: &str, all: bool, values: &[&str]) -> Case {
        self.values.insert(name, all, values);
        self
    }

    fn run_with(&self, sql: &str, max_points: u32, with_interval: bool) -> Result<String, ExpandError> {
        let resolved = resolve_values(&self.defs, &self.values).map_err(|e| match e {
            hune_core::sql::ValuesError::Refused(r) => ExpandError::ValueRefused(r),
            hune_core::sql::ValuesError::BadRequest(m) => panic!("bad request: {m}"),
        })?;
        let range = check_time_range(FROM, TO).unwrap();
        let interval = with_interval.then(|| compute_interval(&range, max_points, 1).unwrap());
        expand_for(
            Dialect::MySql,
            &ExpandRequest { keys: None, sql, values: &resolved, range, interval, max_query_size: 262_144 },
        )
    }

    fn ok(&self, sql: &str) -> String {
        self.run_with(sql, 1200, true).unwrap_or_else(|e| panic!("{sql:?}: {e:?}"))
    }

    fn invalid(&self, sql: &str) -> SqlInvalidKind {
        match self.run_with(sql, 1200, true) {
            Err(ExpandError::Invalid(i)) => i.kind,
            other => panic!("{sql:?}: {other:?}"),
        }
    }

    fn refused(&self, sql: &str) -> String {
        match self.run_with(sql, 1200, true) {
            Err(ExpandError::ValueRefused(r)) => r.variable,
            other => panic!("{sql:?}: {other:?}"),
        }
    }
}

fn none() -> Case {
    Case::new(vec![])
}

// ---- the table of 7.63, one test for each row ----

const F: &str = "1794211200";
const T: &str = "1794232800";

#[test]
fn row_time() {
    assert_eq!(none().ok("SELECT $__time(created_at)"), "SELECT UNIX_TIMESTAMP(created_at) as time_sec");
    assert_eq!(none().ok("SELECT $__time(a + b)"), "SELECT UNIX_TIMESTAMP(a + b) as time_sec");
}

#[test]
fn row_time_epoch() {
    assert_eq!(none().ok("SELECT $__timeEpoch(created_at)"), "SELECT UNIX_TIMESTAMP(created_at) as time_sec");
}

#[test]
fn row_time_filter() {
    assert_eq!(
        none().ok("SELECT 1 WHERE $__timeFilter(created_at)"),
        format!("SELECT 1 WHERE created_at BETWEEN FROM_UNIXTIME({F}) AND FROM_UNIXTIME({T})")
    );
    // The argument is written one time, with its own expansion.
    assert_eq!(
        none().ok("SELECT 1 WHERE $__timeFilter(t.`a b`)"),
        format!("SELECT 1 WHERE t.`a b` BETWEEN FROM_UNIXTIME({F}) AND FROM_UNIXTIME({T})")
    );
}

#[test]
fn row_time_from_and_to() {
    assert_eq!(none().ok("SELECT $__timeFrom"), format!("SELECT FROM_UNIXTIME({F})"));
    assert_eq!(none().ok("SELECT $__timeTo"), format!("SELECT FROM_UNIXTIME({T})"));
    // Empty parentheses are accepted, with blanks inside (7.22, 7.63).
    assert_eq!(none().ok("SELECT $__timeFrom()"), format!("SELECT FROM_UNIXTIME({F})"));
    assert_eq!(none().ok("SELECT $__timeTo( )"), format!("SELECT FROM_UNIXTIME({T})"));
}

#[test]
fn row_time_group() {
    assert_eq!(none().ok("SELECT $__timeGroup(ts, '5m')"), "SELECT UNIX_TIMESTAMP(ts) DIV 300 * 300");
    assert_eq!(none().ok("SELECT $__timeGroup(ts, '1h')"), "SELECT UNIX_TIMESTAMP(ts) DIV 3600 * 3600");
    assert_eq!(none().ok("SELECT $__timeGroup(ts, $__interval)"), "SELECT UNIX_TIMESTAMP(ts) DIV 20 * 20");
}

#[test]
fn row_time_group_alias() {
    assert_eq!(none().ok("SELECT $__timeGroupAlias(ts, '5m')"), "SELECT UNIX_TIMESTAMP(ts) DIV 300 * 300 AS \"time\"");
    assert_eq!(
        none().ok("SELECT $__timeGroupAlias(ts, '1d')"),
        "SELECT UNIX_TIMESTAMP(ts) DIV 86400 * 86400 AS \"time\""
    );
}

#[test]
fn row_unix_epoch_filter() {
    assert_eq!(none().ok("SELECT 1 WHERE $__unixEpochFilter(ts)"), format!("SELECT 1 WHERE ts >= {F} AND ts <= {T}"));
}

#[test]
fn row_unix_epoch_from_and_to() {
    assert_eq!(none().ok("SELECT $__unixEpochFrom"), format!("SELECT {F}"));
    assert_eq!(none().ok("SELECT $__unixEpochTo"), format!("SELECT {T}"));
    assert_eq!(none().ok("SELECT $__unixEpochFrom()"), format!("SELECT {F}"));
    assert_eq!(none().ok("SELECT $__unixEpochTo( )"), format!("SELECT {T}"));
}

#[test]
fn row_unix_epoch_nano_filter() {
    assert_eq!(
        none().ok("SELECT 1 WHERE $__unixEpochNanoFilter(ts)"),
        "SELECT 1 WHERE ts >= 1794211200000000000 AND ts <= 1794232800000000000"
    );
}

#[test]
fn row_unix_epoch_nano_from_and_to() {
    assert_eq!(none().ok("SELECT $__unixEpochNanoFrom"), "SELECT 1794211200000000000");
    assert_eq!(none().ok("SELECT $__unixEpochNanoTo"), "SELECT 1794232800000000000");
    assert_eq!(none().ok("SELECT $__unixEpochNanoFrom()"), "SELECT 1794211200000000000");
}

#[test]
fn row_unix_epoch_group() {
    assert_eq!(none().ok("SELECT $__unixEpochGroup(ts, '5m')"), "SELECT ts DIV 300 * 300");
    assert_eq!(none().ok("SELECT $__unixEpochGroup(ts, $__interval)"), "SELECT ts DIV 20 * 20");
    // The text is the text of Grafana: the argument has no parentheses around it.
    assert_eq!(none().ok("SELECT $__unixEpochGroup(n + 1, '5m')"), "SELECT n + 1 DIV 300 * 300");
}

#[test]
fn row_unix_epoch_group_alias() {
    assert_eq!(none().ok("SELECT $__unixEpochGroupAlias(ts, '5m')"), "SELECT ts DIV 300 * 300 AS \"time\"");
}

#[test]
fn row_builtins() {
    assert_eq!(none().ok("SELECT $__interval_s, $__interval_ms"), "SELECT 20, 20000");
    assert_eq!(none().ok("SELECT $__from, $__to"), format!("SELECT {FROM}, {TO}"));
}

#[test]
fn row_conditional_all() {
    let c = Case::new(vec![VariableDef::query("h", true, true, None)]).set("h", true, &[]);
    assert_eq!(c.ok("SELECT 1 WHERE $__conditionalAll(h IN ($h), $h)"), "SELECT 1 WHERE 1=1");
    let c = Case::new(vec![VariableDef::query("h", true, true, None)]).set("h", false, &["a", "b'c"]);
    assert_eq!(c.ok("SELECT 1 WHERE $__conditionalAll(h IN ($h), $h)"), "SELECT 1 WHERE h IN ('a','b''c')");
}

// ---- the worked example of 7.63, byte for byte ----

#[test]
fn the_worked_example_of_7_63() {
    let sql = "SELECT $__timeGroupAlias(created_at, $__interval), host, AVG(`load`) AS `load`\n\
               FROM metrics.node_load\n\
               WHERE $__timeFilter(created_at) AND host IN ($host) AND env = '$env'\n\
               GROUP BY 1, host\n\
               ORDER BY 1";
    let want = "SELECT UNIX_TIMESTAMP(created_at) DIV 20 * 20 AS \"time\", host, AVG(`load`) AS `load`\n\
                FROM metrics.node_load\n\
                WHERE created_at BETWEEN FROM_UNIXTIME(1794211200) AND FROM_UNIXTIME(1794232800) AND host IN ('a1','b''2') AND env = 'prod'\n\
                GROUP BY 1, host\n\
                ORDER BY 1";
    let c = Case::new(vec![
        VariableDef::query("host", true, false, None),
        VariableDef::custom("env", &["prod", "dev"], false, false, None),
    ])
    .set("host", false, &["a1", "b'2"])
    .set("env", false, &["prod"]);
    assert_eq!(c.ok(sql), want);
}

// ---- the rules of 7.10, 7.22 and 7.63 ----

#[test]
fn the_set_is_the_table_of_7_63() {
    let names: Vec<&str> = MyMacro::all().map(MyMacro::name).collect();
    assert_eq!(
        names,
        [
            "$__time",
            "$__timeEpoch",
            "$__timeFilter",
            "$__timeFrom",
            "$__timeTo",
            "$__timeGroup",
            "$__timeGroupAlias",
            "$__unixEpochFilter",
            "$__unixEpochFrom",
            "$__unixEpochTo",
            "$__unixEpochNanoFilter",
            "$__unixEpochNanoFrom",
            "$__unixEpochNanoTo",
            "$__unixEpochGroup",
            "$__unixEpochGroupAlias",
            "$__interval_s",
            "$__interval_ms",
            "$__from",
            "$__to",
            "$__conditionalAll",
        ]
    );
    for m in MyMacro::all() {
        let name = m.name().trim_start_matches('$');
        assert_eq!(lookup(Dialect::MySql, name), Some(AnyMacro::MySql(m)), "{name}");
        // The other two dialects name the same macro with their own type.
        assert_eq!(MyMacro::from_name(name), Some(m));
    }
    // A name of the dialect `clickhouse` that 7.63 does not list.
    for name in [
        "__timeFilter_ms",
        "__timeInterval",
        "__timeInterval_ms",
        "__fromTime",
        "__toTime",
        "__dateFilter",
        "__dateTimeFilter",
        "__dt",
        "__adhocFilters",
        "__timefilter",
        "__TimeFilter",
    ] {
        assert_eq!(lookup(Dialect::MySql, name), None, "{name}");
    }
    // The shape of a macro is the shape of the macro of 7.22 with the same name.
    assert_eq!(MyMacro::from_name("__timeGroup").map(MyMacro::shape), Some(PgMacro::TimeGroup));
}

#[test]
fn the_texts_differ_from_the_texts_of_postgres() {
    let range = check_time_range(FROM, TO).unwrap();
    for m in MyMacro::all() {
        let pg = PgMacro::from_name(m.name().trim_start_matches('$')).unwrap();
        if m.takes_argument() {
            let (a, b) = (m.expand_call(&range, "x", Some("5")), pg.expand_call(&range, "x", Some("5")));
            assert_eq!(a.is_some(), b.is_some(), "{}", m.name());
        } else {
            let (a, b) = (m.expand_value(&range, None), pg.expand_value(&range, None));
            assert_eq!(a.is_some(), b.is_some(), "{}", m.name());
        }
    }
    let a = MyMacro::from_name("__timeFilter").unwrap().expand_call(&range, "x", None).unwrap();
    let b = PgMacro::TimeFilter.expand_call(&range, "x", None).unwrap();
    assert_ne!(a, b);
}

#[test]
fn a_macro_expands_only_in_code() {
    let c = none();
    assert_eq!(
        c.ok("SELECT '$__timeFrom', \"$__timeTo\", `$__from` /* $__to */ -- $__interval_s\n"),
        "SELECT '$__timeFrom', \"$__timeTo\", `$__from` /* $__to */ -- $__interval_s\n"
    );
    // A `#` comment hides a macro too.
    assert_eq!(c.ok("SELECT 1 # $__timeFilter(x\n"), "SELECT 1 # $__timeFilter(x\n");
    // After `--` and a blank there is a comment. After `--` and a letter there is code.
    assert_eq!(c.ok("SELECT 1 -- $__to\n"), "SELECT 1 -- $__to\n");
    assert_eq!(c.ok("SELECT 1--$__interval_s"), "SELECT 1--20");
    // A macro in a prefixed string is not read, and it is no document error: it names no variable.
    assert_eq!(c.ok("SELECT X'$__timeFrom'"), "SELECT X'$__timeFrom'");
}

#[test]
fn a_macro_with_no_argument_takes_empty_parentheses_only_when_the_table_says_so() {
    let c = none();
    for sql in ["SELECT $__interval_s()", "SELECT $__interval_ms()", "SELECT $__from()", "SELECT $__to()"] {
        assert_eq!(c.invalid(sql), SqlInvalidKind::Macro, "{sql}");
    }
    for sql in [
        "SELECT $__timeFrom(1)",
        "SELECT $__unixEpochTo(x)",
        "SELECT $__timeFrom( ,)",
        "SELECT $__timeFilter",
        "SELECT $__timeFilter()",
        "SELECT $__timeFilter(a, b)",
        "SELECT $__time",
        "SELECT $__time(a",
        "SELECT $__timeGroup(a)",
        "SELECT $__timeGroup(a, '5m', 0)",
        "SELECT $__timeGroupAlias(a, '5m', 'NULL')",
        "SELECT $__unixEpochGroup(a, '5m', 0)",
        "SELECT $__unixEpochGroupAlias(a)",
        "SELECT $__unixEpochFilter( )",
    ] {
        assert_eq!(c.invalid(sql), SqlInvalidKind::Macro, "{sql}");
    }
}

#[test]
fn an_unknown_macro_is_a_document_error() {
    let c = none();
    for sql in [
        "SELECT $__timeFilter_ms(ts)",
        "SELECT $__timeInterval(ts)",
        "SELECT $__fromTime",
        "SELECT $__dateFilter(ts)",
        "SELECT $__nothing",
        "SELECT $__timefilter(ts)",
        "SELECT $__adhocFilters",
        "SELECT ${__from:csv}",
        "SELECT ${__timeFrom:raw}",
    ] {
        assert_eq!(c.invalid(sql), SqlInvalidKind::Macro, "{sql}");
    }
}

#[test]
fn macros_nest_and_hold_commas_and_parentheses() {
    let c = none();
    assert_eq!(
        c.ok("SELECT 1 WHERE $__timeFilter(COALESCE(a, b))"),
        format!("SELECT 1 WHERE COALESCE(a, b) BETWEEN FROM_UNIXTIME({F}) AND FROM_UNIXTIME({T})")
    );
    assert_eq!(c.ok("SELECT $__time($__timeFrom)"), format!("SELECT UNIX_TIMESTAMP(FROM_UNIXTIME({F})) as time_sec"));
    assert_eq!(c.ok("SELECT $__unixEpochGroup(IF(a > 1, a, 0), '5m')"), "SELECT IF(a > 1, a, 0) DIV 300 * 300");
}

// ---- the known differences from Grafana (7.63) ----

#[test]
fn a_comment_is_kept_and_a_macro_in_it_stays_text() {
    // Grafana removes each comment before it reads the macros. Hune keeps the comment.
    assert_eq!(none().ok("SELECT 1 /* c */ # d\n, 2"), "SELECT 1 /* c */ # d\n, 2");
}

#[test]
fn the_third_argument_of_a_group_macro_is_refused() {
    for sql in [
        "SELECT $__timeGroup(ts, '5m', 0)",
        "SELECT $__timeGroup(ts, '5m', NULL)",
        "SELECT $__timeGroupAlias(ts, '5m', previous)",
    ] {
        assert_eq!(none().invalid(sql), SqlInvalidKind::Macro, "{sql}");
    }
}

#[test]
fn g_has_up_to_three_decimals_and_no_exponent() {
    // Grafana writes `G` of `$__timeGroup` with no decimal, so `500ms` gives `DIV 0`. Hune gives `0.5`.
    assert_eq!(none().ok("SELECT $__timeGroup(ts, '500ms')"), "SELECT UNIX_TIMESTAMP(ts) DIV 0.5 * 0.5");
    assert_eq!(none().ok("SELECT $__timeGroup(ts, '1ms')"), "SELECT UNIX_TIMESTAMP(ts) DIV 0.001 * 0.001");
    assert_eq!(none().ok("SELECT $__timeGroup(ts, '1M')"), "SELECT UNIX_TIMESTAMP(ts) DIV 2592000 * 2592000");
    assert_eq!(none().ok("SELECT $__timeGroup(ts, '365d')"), "SELECT UNIX_TIMESTAMP(ts) DIV 31536000 * 31536000");
}

#[test]
fn the_current_user_functions_are_not_refused() {
    // Grafana refuses `user()`, `current_user()`, `session_user()` and `system_user()`. Hune permits them (7.63).
    for f in ["user", "current_user", "session_user", "system_user"] {
        let sql = format!("SELECT {f}()");
        assert_eq!(none().ok(&sql), sql, "{f}");
    }
    // `SHOW` is refused by its first word.
    assert_eq!(none().invalid("SHOW GRANTS"), SqlInvalidKind::Statement);
}

// ---- 7.23: the interval argument ----

fn plain() -> Case {
    Case::new(vec![VariableDef::custom("step", &["5m", "1h"], false, false, None)]).set("step", false, &["5m"])
}

#[test]
fn the_interval_argument_end_to_end() {
    let c = plain();
    assert_eq!(c.ok("SELECT $__timeGroup(ts, '5m')"), "SELECT UNIX_TIMESTAMP(ts) DIV 300 * 300");
    assert_eq!(c.ok("SELECT $__timeGroup(ts, ${__interval})"), "SELECT UNIX_TIMESTAMP(ts) DIV 20 * 20");
    assert_eq!(c.ok("SELECT $__timeGroup(ts, '$__interval')"), "SELECT UNIX_TIMESTAMP(ts) DIV 20 * 20");
    assert_eq!(c.ok("SELECT $__timeGroup(ts, '$step')"), "SELECT UNIX_TIMESTAMP(ts) DIV 300 * 300");
    assert_eq!(c.ok("SELECT $__unixEpochGroup(n, '500ms')"), "SELECT n DIV 0.5 * 0.5");
    assert_eq!(c.ok("SELECT $__unixEpochGroupAlias(n, '1ms')"), "SELECT n DIV 0.001 * 0.001 AS \"time\"");
}

#[test]
fn the_interval_argument_refusals() {
    let c = plain();
    for sql in [
        "SELECT $__timeGroup(ts, 5m)",
        "SELECT $__timeGroup(ts, 300)",
        "SELECT $__timeGroup(ts, '1h30m')",
        "SELECT $__timeGroup(ts, '2y')",
        "SELECT $__timeGroup(ts, $step)",
        "SELECT $__timeGroup(ts, '5m' '1')",
        "SELECT $__timeGroup(ts, ${__interval:csv})",
        "SELECT $__timeGroup(ts, $__interval_s)",
        "SELECT $__timeGroup(ts, $__timeFrom)",
        "SELECT $__timeGroup(ts, X'35')",
        "SELECT $__timeGroup(ts, \"5m\")",
        "SELECT $__timeGroup(ts)",
        "SELECT $__interval",
        "SELECT 1 WHERE x > $__interval",
    ] {
        assert_eq!(c.invalid(sql), SqlInvalidKind::Macro, "{sql}");
    }
}

#[test]
fn a_bad_interval_from_a_variable_is_a_refused_value() {
    for bad in ["5m'); DROP TABLE t; --", "1h30m", "2y", "x", "", "0s", "5 m", "'5m'", "5m\\"] {
        let c =
            Case::new(vec![VariableDef::custom("step", &["5m", bad], false, false, None)]).set("step", false, &[bad]);
        assert_eq!(c.refused("SELECT $__timeGroup(ts, '$step')"), "step", "{bad:?}");
    }
    let c = Case::new(vec![VariableDef::text("t", TextValueType::Text)]).set("t", false, &["5m'); DROP TABLE x; --"]);
    assert_eq!(c.refused("SELECT $__timeGroup(ts, '$t')"), "t");
    let c = Case::new(vec![VariableDef::text("t", TextValueType::Text)]).set("t", false, &["15m"]);
    assert_eq!(c.ok("SELECT $__timeGroup(ts, '$t')"), "SELECT UNIX_TIMESTAMP(ts) DIV 900 * 900");
}

#[test]
fn a_variable_query_has_no_interval() {
    let c = plain();
    for sql in [
        "SELECT $__interval_s",
        "SELECT $__interval_ms",
        "SELECT $__timeGroup(ts, $__interval)",
        "SELECT $__timeGroup(ts, '$__interval')",
    ] {
        match c.run_with(sql, 1200, false) {
            Err(ExpandError::Invalid(i)) => assert_eq!(i.kind, SqlInvalidKind::Macro, "{sql}"),
            other => panic!("{sql}: {other:?}"),
        }
    }
    assert_eq!(
        c.run_with("SELECT $__timeGroup(ts, '5m'), $__timeFrom", 1200, false).unwrap(),
        format!("SELECT UNIX_TIMESTAMP(ts) DIV 300 * 300, FROM_UNIXTIME({F})")
    );
}

#[test]
fn the_builtin_interval_is_range_checked() {
    let range = check_time_range(FROM, TO).unwrap();
    let resolved = resolve_values(&[], &RequestValues::new()).unwrap();
    // I = 366 days is over the limit of 7.23.
    let mut interval = compute_interval(&range, 1200, 1).unwrap();
    interval.ms = 366 * 86_400_000;
    interval.seconds = interval.ms / 1000;
    let req = ExpandRequest {
        keys: None,
        sql: "SELECT $__timeGroup(ts, $__interval)",
        values: &resolved,
        range,
        interval: Some(interval),
        max_query_size: 1000,
    };
    assert!(matches!(expand_for(Dialect::MySql, &req), Err(ExpandError::Invalid(_))));
}
