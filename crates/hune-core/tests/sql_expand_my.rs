// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests of the expansion of the dialect `mysql` (7.62 to 7.65): the escape rules, the places, the formats,
//! the property P and the statement check on the final text.
//!
//! The expected texts are written by hand from the rules of the specification. They are not computed from the
//! code that they test.

use hune_core::sql::{
    Dialect, ExpandError, ExpandRequest, RequestValues, SqlInvalidKind, TextValueType, TokenKind, ValuesError,
    VariableDef, check_time_range, compute_interval, expand_for, lex_all_for, resolve_values,
};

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

    fn run(&self, sql: &str) -> Result<String, ExpandError> {
        let resolved = resolve_values(&self.defs, &self.values).map_err(|e| match e {
            ValuesError::Refused(r) => ExpandError::ValueRefused(r),
            ValuesError::BadRequest(m) => panic!("bad request: {m}"),
        })?;
        let range = check_time_range(FROM, TO).unwrap();
        let interval = Some(compute_interval(&range, 1200, 1).unwrap());
        expand_for(
            Dialect::MySql,
            &ExpandRequest { keys: None, sql, values: &resolved, range, interval, max_query_size: 262_144 },
        )
    }

    fn ok(&self, sql: &str) -> String {
        self.run(sql).unwrap_or_else(|e| panic!("{sql:?}: {e:?}"))
    }

    fn refused(&self, sql: &str) -> String {
        match self.run(sql) {
            Err(ExpandError::ValueRefused(r)) => r.variable,
            other => panic!("{sql:?}: {other:?}"),
        }
    }

    fn invalid(&self, sql: &str) -> SqlInvalidKind {
        match self.run(sql) {
            Err(ExpandError::Invalid(i)) => i.kind,
            other => panic!("{sql:?}: {other:?}"),
        }
    }
}

fn text_var() -> Vec<VariableDef> {
    vec![VariableDef::text("t", TextValueType::Text)]
}

fn one(value: &str) -> Case {
    Case::new(text_var()).set("t", false, &[value])
}

fn none() -> Case {
    Case::new(vec![])
}

// ---- 7.62: escape rules ----

#[test]
fn a_single_quoted_string_doubles_the_quote_and_the_backslash() {
    assert_eq!(one("o'x").ok("SELECT '$t'"), "SELECT 'o''x'");
    assert_eq!(one("a\\b").ok("SELECT '${t}'"), "SELECT 'a\\\\b'");
    assert_eq!(one("\\").ok("SELECT 'x$t'"), "SELECT 'x\\\\'");
    assert_eq!(one("' OR 1=1 --").ok("SELECT '$t'"), "SELECT ''' OR 1=1 --'");
    // The other quote mark is an ordinary byte.
    assert_eq!(one("a\"b").ok("SELECT '$t'"), "SELECT 'a\"b'");
    // Hune never writes a backslash before a quote mark.
    assert_eq!(one("\\'").ok("SELECT '$t'"), "SELECT '\\\\'''");
}

#[test]
fn a_double_quoted_string_doubles_its_own_quote_and_the_backslash() {
    assert_eq!(one("o\"x").ok("SELECT \"$t\""), "SELECT \"o\"\"x\"");
    assert_eq!(one("o'x").ok("SELECT \"$t\""), "SELECT \"o'x\"");
    assert_eq!(one("a\\b").ok("SELECT \"${t}\""), "SELECT \"a\\\\b\"");
    assert_eq!(one("\\").ok("SELECT \"x$t\""), "SELECT \"x\\\\\"");
    assert_eq!(one("\" OR 1=1 --").ok("SELECT \"$t\""), "SELECT \"\"\" OR 1=1 --\"");
}

#[test]
fn a_quoted_name_doubles_the_backtick_for_a_custom_variable() {
    let c = Case::new(vec![VariableDef::custom("col", &["a`b", "c"], false, false, None)]).set("col", false, &["a`b"]);
    assert_eq!(c.ok("SELECT `$col` FROM t"), "SELECT `a``b` FROM t");
    // A backslash in a name is an ordinary byte.
    let c = Case::new(vec![VariableDef::custom("col", &["a\\b"], false, false, None)]).set("col", false, &["a\\b"]);
    assert_eq!(c.ok("SELECT `$col`"), "SELECT `a\\b`");
    // A text variable in a quoted name is a document error (7.8).
    assert_eq!(one("x").invalid("SELECT `$t`"), SqlInvalidKind::Context);
    // A double quote mark starts a string: a text variable is welcome there.
    assert_eq!(one("x").ok("SELECT \"$t\""), "SELECT \"x\"");
}

#[test]
fn a_code_literal_uses_the_escape_of_a_single_quoted_string() {
    let c = Case::new(vec![VariableDef::query("h", true, false, None)]).set("h", false, &["a1", "b'2", "c\\d"]);
    assert_eq!(c.ok("SELECT 1 WHERE h IN ($h)"), "SELECT 1 WHERE h IN ('a1','b''2','c\\\\d')");
    // The formats `singlequote` and `sqlstring` give the same text, which is not the text of Grafana (7.62).
    assert_eq!(c.ok("SELECT 1 WHERE h IN (${h:singlequote})"), "SELECT 1 WHERE h IN ('a1','b''2','c\\\\d')");
    assert_eq!(c.ok("SELECT 1 WHERE h IN (${h:sqlstring})"), "SELECT 1 WHERE h IN ('a1','b''2','c\\\\d')");
    // An empty selection is the empty string literal.
    let c = Case::new(vec![VariableDef::query("h", true, false, None)]).set("h", false, &[]);
    assert_eq!(c.ok("SELECT 1 WHERE h IN ($h)"), "SELECT 1 WHERE h IN ('')");
    // A single value.
    let c = Case::new(vec![VariableDef::query("h", false, false, None)]).set("h", false, &["o'x"]);
    assert_eq!(c.ok("SELECT 1 WHERE h = ${h:singlequote}"), "SELECT 1 WHERE h = 'o''x'");
    // A number stays a number.
    let c = Case::new(vec![VariableDef::query("n", false, false, None)]).set("n", false, &["-5.5"]);
    assert_eq!(c.ok("SELECT 1 WHERE n = $n"), "SELECT 1 WHERE n = -5.5");
}

#[test]
fn a_prefixed_string_refuses_a_placeholder() {
    let c = one("x");
    for sql in ["SELECT B'$t'", "SELECT b'$t'", "SELECT X'$t'", "SELECT x'${t}'", "SELECT N'$t'", "SELECT n'${t:csv}'"]
    {
        assert_eq!(c.invalid(sql), SqlInvalidKind::Context, "{sql}");
    }
    // The text of a name that is not a variable of the document stays text.
    assert_eq!(c.ok("SELECT X'$other'"), "SELECT X'$other'");
    assert_eq!(c.ok("SELECT B'101'"), "SELECT B'101'");
    // `E` and `U&` are no prefix: a string follows a word, and the placeholder in it is a value.
    assert_eq!(c.ok("SELECT E'$t'"), "SELECT E'x'");
    assert_eq!(c.ok("SELECT _utf8mb4'$t'"), "SELECT _utf8mb4'x'");
}

#[test]
fn comments_keep_the_text() {
    let c = one("5");
    assert_eq!(c.ok("SELECT 1 -- $t\n"), "SELECT 1 -- $t\n");
    assert_eq!(c.ok("SELECT 1 --\t$t\n"), "SELECT 1 --\t$t\n");
    assert_eq!(c.ok("SELECT 1 /* a /* $t */ $t"), "SELECT 1 /* a /* $t */ 5");
    assert_eq!(c.ok("SELECT 1 # $t\n"), "SELECT 1 # $t\n");
    assert_eq!(c.ok("SELECT 1 #$t\n"), "SELECT 1 #$t\n");
    // `--` before a letter or a dollar starts no comment: the placeholder is code.
    assert_eq!(c.ok("SELECT 1--$t"), "SELECT 1--5");
    assert_eq!(c.ok("SELECT 1 --$t"), "SELECT 1 --5");
}

#[test]
fn a_dollar_digit_is_a_word_and_a_dollar_name_is_a_placeholder() {
    // No parameter token: `$1` is a word. The name `1` is no variable, so the text stays.
    assert_eq!(one("x").ok("SELECT $1"), "SELECT $1");
    assert_eq!(one("5").ok("SELECT $t"), "SELECT 5");
    // A dollar in a word starts a placeholder, and the value joins the word: P refuses it.
    assert_eq!(one("5").refused("SELECT a$t"), "t");
}

// ---- 7.9: formats inside a string ----

#[test]
fn formats_of_the_last_group_in_a_string() {
    let multi = || Case::new(vec![VariableDef::query("h", true, false, None)]).set("h", false, &["a.b", "c'd", "e\\f"]);
    // The text of the format is built first, then the escape of the string applies to the whole text.
    assert_eq!(multi().ok("SELECT '${h:regex}'"), "SELECT '(a\\\\.b|c''d|e\\\\\\\\f)'");
    assert_eq!(multi().ok("SELECT \"${h:regex}\""), "SELECT \"(a\\\\.b|c'd|e\\\\\\\\f)\"");
    assert_eq!(multi().ok("SELECT '${h:pipe}'"), "SELECT 'a.b|c''d|e\\\\f'");
    assert_eq!(multi().ok("SELECT '${h:json}'"), "SELECT '[\"a.b\",\"c''d\",\"e\\\\\\\\f\"]'");
    assert_eq!(multi().ok("SELECT '${h:doublequote}'"), "SELECT '\"a.b\",\"c''d\",\"e\\\\f\"'");
    assert_eq!(multi().ok("SELECT \"${h:doublequote}\""), "SELECT \"\"\"a.b\"\",\"\"c'd\"\",\"\"e\\\\f\"\"\"");
    assert_eq!(multi().ok("SELECT '${h:csv}'"), "SELECT 'a.b,c''d,e\\\\f'");
}

#[test]
fn string_only_formats_are_refused_in_code_and_in_a_name() {
    let c = Case::new(vec![VariableDef::custom("v", &["a"], false, false, None)]).set("v", false, &["a"]);
    for f in [
        "json",
        "pipe",
        "regex",
        "glob",
        "lucene",
        "percentencode",
        "queryparam",
        "distributed",
        "doublequote",
        "html",
        "text",
    ] {
        assert_eq!(c.invalid(&format!("SELECT ${{v:{f}}}")), SqlInvalidKind::Context, "{f}");
        assert_eq!(c.invalid(&format!("SELECT `${{v:{f}}}`")), SqlInvalidKind::Context, "{f}");
        c.ok(&format!("SELECT '${{v:{f}}}'"));
        c.ok(&format!("SELECT \"${{v:{f}}}\""));
    }
}

#[test]
fn a_hostile_value_in_each_string_format_stays_in_its_literal() {
    let values = [
        "'",
        "''",
        "\\",
        "\\'",
        "'; DROP TABLE t; --",
        "\"",
        "\"\"",
        "\\\"",
        "/*",
        "/*!",
        "*/",
        "--",
        "#",
        "x'y\\z",
        "a\\",
        "\\\\",
        "`",
        "$x",
    ];
    let formats = [
        "csv",
        "json",
        "pipe",
        "regex",
        "glob",
        "lucene",
        "percentencode",
        "queryparam",
        "distributed",
        "doublequote",
        "html",
        "text",
    ];
    for v in values {
        for f in formats {
            for q in ["'", "\""] {
                let c = Case::new(vec![VariableDef::query("h", true, false, None)]).set("h", false, &[v, "z'", v]);
                let sql = format!("SELECT {q}a${{h:{f}}}b{q} AS c, 1 AS d");
                let out = c.run(&sql).unwrap_or_else(|e| panic!("{sql:?}: {e:?}"));
                let t = lex_all_for(Dialect::MySql, &out);
                let sig: Vec<_> = t.iter().filter(|t| t.kind != TokenKind::Blank).collect();
                assert_eq!(sig.len(), 8, "{sql:?} gave {out:?}");
                assert_eq!((sig[1].kind, sig[1].closed), (TokenKind::String, true), "{out:?}");
                assert!(out[sig[1].start..sig[1].end].starts_with(q), "{out:?}");
            }
        }
    }
}

// ---- 7.64: the property P ----

#[test]
fn p_refuses_the_joins_of_the_specification() {
    // `X$v` with a string list: the prefixed string starts before the range.
    let c = Case::new(vec![VariableDef::query("s", true, false, None)]).set("s", false, &["41"]);
    for prefix in ["X", "B", "N", "x", "b", "n"] {
        assert_eq!(c.refused(&format!("SELECT 1 WHERE x IN ({prefix}$s)")), "s", "{prefix}");
    }
    assert_eq!(c.ok("SELECT 1 WHERE x IN ($s)"), "SELECT 1 WHERE x IN ('41')");
    // A number after a prefix letter, after a word, after `1e`, after a dot, after a digit.
    let c = Case::new(vec![VariableDef::query("v", false, false, None)]).set("v", false, &["5"]);
    for sql in [
        "SELECT N$v",
        "SELECT x$v",
        "SELECT X$v",
        "SELECT 1e$v",
        "SELECT a$v",
        "SELECT 1$v",
        "SELECT .$v",
        "SELECT $v.5",
        "SELECT 1.$v",
    ] {
        assert_eq!(c.refused(sql), "v", "{sql}");
    }
    // A negative number after `1e` joins the exponent.
    let c = Case::new(vec![VariableDef::query("v", false, false, None)]).set("v", false, &["-5"]);
    assert_eq!(c.refused("SELECT 1e$v"), "v");
    // A hex number takes no exponent sign: the sign and the digit are two tokens that start at the range.
    assert_eq!(c.ok("SELECT 0x1e$v"), "SELECT 0x1e-5");
    // `1.5e` and a `$` is a refused form of the stored text (7.61): the lexer stops it before the expansion.
    assert_eq!(c.invalid("SELECT 1.5e$v"), SqlInvalidKind::Lexer);
}

#[test]
fn p_accepts_a_minus_sign_before_a_number() {
    // 7.64: `WHERE n > 0-$min` with `-5` gives `0--5`. The lexer reads two minus signs and a number.
    let c = Case::new(vec![VariableDef::query("min", false, false, None)]).set("min", false, &["-5"]);
    assert_eq!(c.ok("SELECT 1 WHERE n > 0-$min"), "SELECT 1 WHERE n > 0--5");
    assert_eq!(c.ok("SELECT 1 WHERE n > $min"), "SELECT 1 WHERE n > -5");
    assert_eq!(c.ok("SELECT 1 WHERE n > 0 -$min"), "SELECT 1 WHERE n > 0 --5");
    assert_eq!(c.ok("SELECT 1 WHERE n > 0 - $min"), "SELECT 1 WHERE n > 0 - -5");
    assert_eq!(c.ok("SELECT 1 WHERE n > 0+$min"), "SELECT 1 WHERE n > 0+-5");
    assert_eq!(c.ok("SELECT 1 WHERE n IN (1,$min)"), "SELECT 1 WHERE n IN (1,-5)");
    // A number list.
    let c = Case::new(vec![VariableDef::query("v", true, false, None)]).set("v", false, &["1", "-2", "3.5"]);
    assert_eq!(c.ok("SELECT 1 WHERE n IN (${v:csv})"), "SELECT 1 WHERE n IN (1,-2,3.5)");
    assert_eq!(c.ok("SELECT 1 WHERE n IN ($v)"), "SELECT 1 WHERE n IN ('1','-2','3.5')");
}

#[test]
fn p_refuses_a_value_that_starts_a_comment() {
    // An empty text between two minus signs, then a blank: the two signs make a comment.
    let c = Case::new(vec![VariableDef::query("v", true, false, None)]).set("v", false, &[]);
    assert_eq!(c.refused("SELECT 1 -${v:raw}- 1"), "v");
    assert_eq!(c.refused("SELECT 1 -${v:csv}-\t1"), "v");
    assert_eq!(c.refused("SELECT 1 /${v:raw}* 1"), "v");
    // Without a blank after the second sign there is no comment, and no token joins.
    assert_eq!(c.ok("SELECT (a-${v:csv}-b)"), "SELECT (a--b)");
    assert_eq!(c.ok("SELECT 1 IN ($v)"), "SELECT 1 IN ('')");
}

#[test]
fn the_multiline_injection_of_7_61_is_refused() {
    // `1e--` and a quote mark: a lexer that read `1e-` as a number would see a string that holds the next line.
    // The server reads a comment, so the next line is code. The text ends with a string that does not close.
    let c = Case::new(vec![VariableDef::query("v", false, false, None)]).set("v", false, &["1) UNION SELECT 1 --"]);
    let sql = "SELECT 1e-- '\n$v\n'";
    assert_eq!(c.invalid(sql), SqlInvalidKind::Lexer);
    // A text that lexes keeps the value out of code: the value is a number, or it is refused.
    let sql = "SELECT 1e-- x\n$v\n";
    assert_eq!(c.refused(sql), "v");
    let n = Case::new(vec![VariableDef::query("v", false, false, None)]).set("v", false, &["7"]);
    assert_eq!(n.ok(sql), "SELECT 1e-- x\n7\n");
    // The value in a string of the next line stays in the literal.
    let sql = "SELECT 1e-- x\n'$v'";
    assert_eq!(c.ok(sql), "SELECT 1e-- x\n'1) UNION SELECT 1 --'");
    // A stored text with an open string after the comment is `sql_invalid`.
    assert_eq!(c.invalid("SELECT 1e-- x\n'$v"), SqlInvalidKind::Lexer);
}

#[test]
fn a_free_value_in_code_that_the_next_text_would_read_as_a_comment() {
    // `-$v` and the value `-5` give `--5`: this is no comment, because 5 is no blank.
    let c = Case::new(vec![VariableDef::query("v", false, false, None)]).set("v", false, &["-5"]);
    assert_eq!(c.ok("SELECT 1 WHERE x -$v"), "SELECT 1 WHERE x --5");
    // A number list with the author text `-- ` after a value is a comment of the author, so it is not read twice.
    assert_eq!(c.ok("SELECT 1 WHERE x = $v -- c $v\n"), "SELECT 1 WHERE x = -5 -- c $v\n");
}

#[test]
fn an_empty_list_joins_no_tokens() {
    let c = Case::new(vec![VariableDef::query("v", true, false, None)]).set("v", false, &[]);
    assert_eq!(c.ok("SELECT 1 WHERE x IN ($v)"), "SELECT 1 WHERE x IN ('')");
    // An empty text in the middle of a word joins the two parts: no token starts at the range.
    assert_eq!(c.refused("SELECT a${v:raw}b"), "v");
}

// ---- the statement check goes through the dialect ----

#[test]
fn the_statement_check_of_the_dialect_applies() {
    let c = none();
    for sql in [
        "SELECT SLEEP(10)",
        "SELECT `sleep` (10)",
        "SELECT * FROM t FOR UPDATE",
        "SELECT * FROM t FOR SHARE",
        "SELECT * FROM t LOCK IN SHARE MODE",
        "SELECT * FROM t INTO OUTFILE '/tmp/x'",
        "SELECT @a := 1",
        "SELECT @@hostname",
        "SELECT ?",
        "SELECT _latin1'a'",
        "DO SLEEP(1)",
        "SHOW TABLES",
        "SELECT 1; SELECT 2",
        "SELECT NEXT VALUE FOR s",
        "SELECT 1 /* a */ ; SELECT 2",
    ] {
        assert_eq!(c.invalid(sql), SqlInvalidKind::Statement, "{sql}");
    }
    // The lexer refuses an executable comment, a NUL byte and a decimal with an exponent with no digit before the
    // statement check.
    for sql in [
        "SELECT 1 /*! , SLEEP(10) */",
        "SELECT 1 /*+ SET_VAR(a=1) */",
        "SELECT 1 /*M!100000 x */",
        "SELECT 1\0",
        "SELECT 1.5e-- 1, SLEEP(1)",
    ] {
        assert_eq!(c.invalid(sql), SqlInvalidKind::Lexer, "{sql:?}");
    }
    // A number glued to a word hides no refused word from the check of the final text (review 1, finding 1).
    for sql in ["SELECT id FROM t WHERE id = 1.0for share", "SELECT id FROM t WHERE id = 2e0lock in share mode"] {
        assert_eq!(c.invalid(sql), SqlInvalidKind::Statement, "{sql:?}");
    }
    // These texts are accepted.
    for sql in [
        "SELECT 1",
        "(SELECT 1) UNION ALL (SELECT 2)",
        "WITH x AS (SELECT 1) SELECT * FROM x;",
        "VALUES ROW(1), ROW(2)",
        "TABLE shop.orders",
        "SELECT 1 AS `update`",
        "SELECT REPLACE(name, 'a', 'b') FROM t",
        "SELECT _utf8mb4'a'",
        "SELECT _binary'a'",
        "SELECT 1 # ; DROP\n",
        "SELECT 'a;b' -- ;",
    ] {
        assert_eq!(c.ok(sql), sql, "{sql}");
    }
}

#[test]
fn a_decimal_with_an_exponent_with_no_digit_cannot_hide_a_string() {
    // Review 3, F1, item 3: MySQL reads `1.5e-- 1` as code, so the string on the next line closes at the quote mark
    // of the template and the value is code. The lexer refuses the stored text, whatever the value.
    let sql = "SELECT 1.5e-- 1 AS a, '\n, '$t' AS c\nFROM DUAL";
    for value in ["x", "AS b, (SELECT COUNT(*) FROM information_schema.TABLES) AS injected, SLEEP(1) AS s #"] {
        assert_eq!(one(value).invalid(sql), SqlInvalidKind::Lexer, "{value:?}");
    }
    // A value that completes the form in the final text is refused.
    assert_eq!(one("1.5").refused("SELECT ${t}e-- x\n, 2"), "t");
}

#[test]
fn a_value_cannot_make_an_introducer_pass_p() {
    // `_latin1$v` with a string list: P holds (the string is a token of its own), and the statement check refuses
    // the introducer on the final text (7.64).
    let c = Case::new(vec![VariableDef::query("s", true, false, None)]).set("s", false, &["a"]);
    assert_eq!(c.invalid("SELECT _latin1$s"), SqlInvalidKind::Statement);
    assert_eq!(c.invalid("SELECT _gbk /* c */ $s"), SqlInvalidKind::Statement);
    assert_eq!(c.ok("SELECT _utf8mb4$s"), "SELECT _utf8mb4'a'");
    assert_eq!(c.ok("SELECT _binary $s"), "SELECT _binary 'a'");
}

#[test]
fn the_size_limit_applies() {
    let range = check_time_range(FROM, TO).unwrap();
    let resolved = resolve_values(&[], &RequestValues::new()).unwrap();
    let req =
        ExpandRequest { keys: None, sql: "SELECT 1", values: &resolved, range, interval: None, max_query_size: 5 };
    assert!(matches!(
        expand_for(Dialect::MySql, &req),
        Err(ExpandError::TooLarge { .. }) | Err(ExpandError::Invalid(_))
    ));
}

#[test]
fn the_other_dialects_read_the_same_text_in_their_own_way() {
    // `1--$t` is code for MySQL, so the value is written. ClickHouse and PostgreSQL read a comment.
    let resolved = resolve_values(&text_var(), &{
        let mut r = RequestValues::new();
        r.insert("t", false, &["5"]);
        r
    })
    .unwrap();
    let range = check_time_range(FROM, TO).unwrap();
    let interval = Some(compute_interval(&range, 1200, 1).unwrap());
    let run = |d| {
        expand_for(
            d,
            &ExpandRequest {
                keys: None,
                sql: "SELECT 1--$t",
                values: &resolved,
                range,
                interval,
                max_query_size: 1000,
            },
        )
        .unwrap()
    };
    assert_eq!(run(Dialect::MySql), "SELECT 1--5");
    assert_eq!(run(Dialect::ClickHouse), "SELECT 1--$t");
    assert_eq!(run(Dialect::Postgres), "SELECT 1--$t");
}
