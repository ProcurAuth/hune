// SPDX-License-Identifier: MIT OR Apache-2.0
//! The placeholder `$__keys` of a lookup query for ClickHouse and PostgreSQL (4.25b, 7.91, 7.98): the expansion
//! (LJ10, LJ11, LJ12) and the checks at save (LJ16).

use hune_core::error::ErrorCode;
use hune_core::sql::{
    Dialect, ExpandError, ExpandRequest, ResolvedValues, SaveCheckResult, SqlInvalidKind, SqlUse, check_time_range,
    compute_interval, expand_for, save_checks_for,
};

const FROM: i64 = 1_794_211_200_000;
const TO: i64 = 1_794_232_800_000;

const MISSING: &str = "A lookup query must use $__keys.";
const ADHOC: &str = "$__adhocFilters is not permitted in a query that has a lookup.";
const OUTSIDE: &str = "$__keys is permitted only in the text of a lookup (4.25b).";

fn expand_keys(dialect: Dialect, sql: &str, keys: Option<&[&str]>) -> Result<String, ExpandError> {
    let keys: Option<Vec<String>> = keys.map(|k| k.iter().map(|s| (*s).to_owned()).collect());
    let values = ResolvedValues::default();
    let range = check_time_range(FROM, TO).unwrap();
    let interval = Some(compute_interval(&range, 1200, 1).unwrap());
    expand_for(
        dialect,
        &ExpandRequest { sql, values: &values, range, interval, max_query_size: 1 << 20, keys: keys.as_deref() },
    )
}

fn ch(sql: &str, keys: &[&str]) -> Result<String, ExpandError> {
    expand_keys(Dialect::ClickHouse, sql, Some(keys))
}

fn pg(sql: &str, keys: &[&str]) -> Result<String, ExpandError> {
    expand_keys(Dialect::Postgres, sql, Some(keys))
}

fn refused_variable(r: Result<String, ExpandError>) -> String {
    match r {
        Err(ExpandError::ValueRefused(v)) => v.variable,
        other => panic!("{other:?}"),
    }
}

fn invalid_kind(r: Result<String, ExpandError>) -> SqlInvalidKind {
    match r {
        Err(ExpandError::Invalid(i)) => i.kind,
        other => panic!("{other:?}"),
    }
}

// ---- LJ10: ClickHouse ----

#[test]
fn lj10_clickhouse_keys_are_string_literals_and_csv_keys_are_numbers() {
    let sql = "SELECT email FROM users WHERE id IN ($__keys)";
    assert_eq!(ch(sql, &["1", "2"]).unwrap(), "SELECT email FROM users WHERE id IN ('1','2')");
    assert_eq!(ch(sql, &["a'b"]).unwrap(), r"SELECT email FROM users WHERE id IN ('a\'b')");
    assert_eq!(ch(sql, &[r"a\b"]).unwrap(), r"SELECT email FROM users WHERE id IN ('a\\b')");
    // The braced form is the same as the plain form.
    assert_eq!(ch("SELECT 1 WHERE id IN (${__keys})", &["1", "2"]).unwrap(), "SELECT 1 WHERE id IN ('1','2')");
    // A UInt64 above 2^53 stays a text: no double.
    assert_eq!(
        ch(sql, &["18446744073709551615"]).unwrap(),
        "SELECT email FROM users WHERE id IN ('18446744073709551615')"
    );
    // The format csv: the keys as they are.
    let csv = "SELECT email FROM users WHERE id IN (${__keys:csv})";
    assert_eq!(ch(csv, &["1", "2"]).unwrap(), "SELECT email FROM users WHERE id IN (1,2)");
    assert_eq!(ch(csv, &["-3", "1.5"]).unwrap(), "SELECT email FROM users WHERE id IN (-3,1.5)");
    assert_eq!(refused_variable(ch(csv, &["1", "x"])), "__keys");
    assert_eq!(refused_variable(ch(csv, &["1 OR 1=1"])), "__keys");
    assert_eq!(refused_variable(ch(csv, &["1e5"])), "__keys");
}

#[test]
fn lj10_clickhouse_another_format_is_an_error_and_a_string_stays_text() {
    for format in ["json", "raw", "singlequote", "sqlstring", "pipe", "regex"] {
        let sql = format!("SELECT 1 WHERE id IN (${{__keys:{format}}})");
        assert_eq!(invalid_kind(ch(&sql, &["1"])), SqlInvalidKind::Macro, "{format}");
    }
    // In a string, a quoted name or a comment, the name stays text (7.6, 7.10).
    let sql = "SELECT '$__keys' AS a, `${__keys}` AS b FROM t -- $__keys\nWHERE id IN ($__keys)";
    assert_eq!(
        ch(sql, &["7"]).unwrap(),
        "SELECT '$__keys' AS a, `${__keys}` AS b FROM t -- $__keys\nWHERE id IN ('7')"
    );
    // A heredoc is opaque too.
    assert_eq!(ch("SELECT $$ $__keys $$, id IN ($__keys)", &["7"]).unwrap(), "SELECT $$ $__keys $$, id IN ('7')");
}

#[test]
fn lj10_clickhouse_two_uses_get_the_same_keys() {
    let sql = "SELECT 1 WHERE a IN ($__keys) OR b IN ($__keys)";
    assert_eq!(ch(sql, &["x", "y"]).unwrap(), "SELECT 1 WHERE a IN ('x','y') OR b IN ('x','y')");
}

// ---- LJ11: PostgreSQL ----

#[test]
fn lj11_postgres_keys_use_the_escapes_of_7_21() {
    let sql = "SELECT email FROM users WHERE id IN ($__keys)";
    assert_eq!(pg(sql, &["1", "2"]).unwrap(), "SELECT email FROM users WHERE id IN ('1','2')");
    assert_eq!(pg(sql, &["a'b"]).unwrap(), "SELECT email FROM users WHERE id IN ('a''b')");
    // A backslash is a plain character in a standard string.
    assert_eq!(pg(sql, &[r"a\b"]).unwrap(), r"SELECT email FROM users WHERE id IN ('a\b')");
    let csv = "SELECT email FROM users WHERE id IN (${__keys:csv})";
    assert_eq!(pg(csv, &["1", "2"]).unwrap(), "SELECT email FROM users WHERE id IN (1,2)");
    assert_eq!(refused_variable(pg(csv, &["1", "x"])), "__keys");
    assert_eq!(invalid_kind(pg("SELECT 1 WHERE id IN (${__keys:json})", &["1"])), SqlInvalidKind::Macro);
    let text = "SELECT '$__keys' AS a, \"${__keys}\" AS b FROM t -- $__keys\nWHERE id IN ($__keys)";
    assert_eq!(
        pg(text, &["7"]).unwrap(),
        "SELECT '$__keys' AS a, \"${__keys}\" AS b FROM t -- $__keys\nWHERE id IN ('7')"
    );
    // A dollar quote is opaque.
    assert_eq!(pg("SELECT $q$ $__keys $q$, id IN ($__keys)", &["7"]).unwrap(), "SELECT $q$ $__keys $q$, id IN ('7')");
}

#[test]
fn lj11_postgres_a_group_macro_interval_cannot_hold_the_keys() {
    let sql = "SELECT $__timeGroup(ts, $__keys) FROM t WHERE id IN ($__keys)";
    assert!(pg(sql, &["1"]).is_err());
}

// ---- LJ12: no keys ----

#[test]
fn lj12_without_keys_the_name_is_not_a_macro() {
    for dialect in [Dialect::ClickHouse, Dialect::Postgres] {
        for sql in ["SELECT 1 WHERE id IN ($__keys)", "SELECT 1 WHERE id IN (${__keys})"] {
            match expand_keys(dialect, sql, None) {
                Err(ExpandError::Invalid(i)) => {
                    assert_eq!(i.kind, SqlInvalidKind::Macro, "{dialect:?} {sql}");
                    assert_eq!(i.message, "$__keys is not a macro of Hune");
                }
                other => panic!("{dialect:?} {sql}: {other:?}"),
            }
        }
        // In a string it stays text, with keys or without.
        assert_eq!(expand_keys(dialect, "SELECT '$__keys'", None).unwrap(), "SELECT '$__keys'");
    }
}

// ---- LJ16: the checks at save ----

fn check(dialect: Dialect, sql: &str, usage: SqlUse) -> SaveCheckResult {
    save_checks_for(dialect, sql, usage, &[])
}

fn messages(r: &SaveCheckResult) -> Vec<(ErrorCode, usize, usize, &str)> {
    r.faults.iter().map(|f| (f.code, f.line_index, f.column, f.message.as_str())).collect()
}

const DIALECTS: [Dialect; 2] = [Dialect::ClickHouse, Dialect::Postgres];

#[test]
fn lj16_a_lookup_text_must_use_keys_in_code() {
    for d in DIALECTS {
        let r = check(d, "SELECT email FROM users WHERE id IN ($__keys)", SqlUse::Lookup);
        assert!(r.faults.is_empty(), "{d:?}: {:?}", r.faults);
        let r = check(d, "SELECT email FROM users WHERE id IN (${__keys:csv})", SqlUse::Lookup);
        assert!(r.faults.is_empty(), "{d:?}: {:?}", r.faults);
        // No `$__keys`: one fault at the first line.
        let r = check(d, "SELECT email\nFROM users", SqlUse::Lookup);
        assert_eq!(messages(&r), [(ErrorCode::BadFormat, 0, 1, MISSING)], "{d:?}");
        let item = r.faults[0].to_validation_error("/sections/0/panels/2/data/query/lookup/sql");
        assert_eq!(item.pointer, "/sections/0/panels/2/data/query/lookup/sql/0");
        // A string, a quoted name and a comment do not count.
        let r = check(d, "SELECT '$__keys', \"${__keys}\" FROM users -- $__keys", SqlUse::Lookup);
        assert_eq!(messages(&r), [(ErrorCode::BadFormat, 0, 1, MISSING)], "{d:?}");
        // The interval macros stay valid: a lookup has the interval of the panel.
        let r = check(d, "SELECT $__interval_s FROM users WHERE id IN ($__keys)", SqlUse::Lookup);
        assert!(r.faults.is_empty(), "{d:?}: {:?}", r.faults);
    }
}

#[test]
fn lj16_a_lookup_text_refuses_another_format_of_keys() {
    for d in DIALECTS {
        for format in ["json", "raw", "singlequote", "sqlstring", "pipe"] {
            let r = check(d, &format!("SELECT 1 WHERE id IN (${{__keys:{format}}})"), SqlUse::Lookup);
            assert!(r.faults.iter().any(|f| f.code == ErrorCode::BadFormat && f.message.contains(format)), "{d:?}");
            assert!(r.faults.iter().all(|f| f.code == ErrorCode::BadFormat), "{d:?} {format}");
        }
    }
}

#[test]
fn lj16_keys_outside_a_lookup_are_not_permitted() {
    for d in DIALECTS {
        for usage in [SqlUse::Panel, SqlUse::Variable, SqlUse::Annotation, SqlUse::LookupQuery] {
            let r = check(d, "SELECT 1 WHERE id IN ($__keys)", usage);
            assert_eq!(messages(&r), [(ErrorCode::NotPermitted, 0, 23, OUTSIDE)], "{d:?} {usage:?}");
            let r = check(d, "SELECT 1 WHERE id IN (${__keys:csv})", usage);
            assert_eq!(codes(&r), [ErrorCode::NotPermitted], "{d:?} {usage:?}");
            // A string stays text.
            let r = check(d, "SELECT '$__keys'", usage);
            assert!(r.faults.is_empty(), "{d:?} {usage:?}: {:?}", r.faults);
        }
    }
}

fn codes(r: &SaveCheckResult) -> Vec<ErrorCode> {
    r.faults.iter().map(|f| f.code).collect()
}

#[test]
fn lj16_ad_hoc_filters_are_not_permitted_with_a_lookup() {
    for d in DIALECTS {
        let r = check(d, "SELECT 1 FROM t WHERE $__adhocFilters AND id IN ($__keys)", SqlUse::Lookup);
        assert_eq!(messages(&r), [(ErrorCode::NotPermitted, 0, 23, ADHOC)], "{d:?}");
        let r = check(d, "SELECT 1 FROM t WHERE $__adhocFilters", SqlUse::LookupQuery);
        assert_eq!(messages(&r), [(ErrorCode::NotPermitted, 0, 23, ADHOC)], "{d:?}");
    }
}

#[test]
fn lj16_a_query_that_has_a_lookup_reads_as_a_panel() {
    for d in DIALECTS {
        let sql = "SELECT $__interval_s AS s, count() FROM t WHERE x = '$__keys' GROUP BY s";
        let panel = check(d, sql, SqlUse::Panel);
        let a = check(d, sql, SqlUse::LookupQuery);
        assert_eq!(panel, a, "{d:?}");
        assert!(a.faults.is_empty(), "{d:?}: {:?}", a.faults);
        // A variable has no interval: this is the contrast that proves the arms differ.
        let v = check(d, sql, SqlUse::Variable);
        assert_eq!(codes(&v), [ErrorCode::NotPermitted], "{d:?}");
    }
}
