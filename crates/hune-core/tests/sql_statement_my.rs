// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests of the MySQL statement check (7.65, test MY-statement of 16.9d).
//!
//! The file has every example of the table of 7.65, each of the 13 rules, each refused function, each
//! character set of rule 9, and the bypass attempts: comments between tokens, case, quoted names, nested
//! queries, prefixes and strings. The tokens come from the lexer of the dialect `mysql` (7.61).

use hune_core::sql::lexer::lex_all_for;
use hune_core::sql::statement::{
    MYSQL_PERMITTED_CHARSETS, MYSQL_REFUSED_CHARSETS, MYSQL_REFUSED_FUNCTIONS, MYSQL_REFUSED_NAMES,
    MYSQL_REFUSED_WORDS, check_statement_for, check_statement_mysql,
};
use hune_core::sql::{Dialect, StatementFault, Token};

fn lex(src: &str) -> Vec<Token> {
    lex_all_for(Dialect::MySql, src)
}

fn my(src: &str) -> Result<(), StatementFault> {
    check_statement_mysql(src, &lex(src)).map_err(|e| e.fault)
}

fn accepted(src: &str) {
    assert_eq!(my(src), Ok(()), "must be accepted: {src:?}");
}

fn refused(src: &str) -> StatementFault {
    match my(src) {
        Ok(()) => panic!("must be refused: {src:?}"),
        Err(f) => f,
    }
}

fn refused_word(src: &str, word: &str) {
    match refused(src) {
        StatementFault::RefusedWord(r) => assert_eq!(r.name, word, "{src:?}"),
        f => panic!("{src:?}: expected the word {word}, got {f:?}"),
    }
}

fn refused_function(src: &str, name: &str) {
    match refused(src) {
        StatementFault::RefusedFunction(r) => assert_eq!(r.name, name, "{src:?}"),
        f => panic!("{src:?}: expected the function {name}, got {f:?}"),
    }
}

// ---- the examples table of 7.65, row by row ----

#[test]
fn table_of_7_65_accepted() {
    accepted("SELECT 1");
    accepted("(SELECT 1) UNION ALL (SELECT 2)");
    accepted("WITH x AS (SELECT 1) SELECT * FROM x;");
    accepted("VALUES ROW(1), ROW(2)");
    accepted("TABLE shop.orders");
    accepted("SELECT 1 AS `update`");
    accepted("SELECT REPLACE(name, 'a', 'b') FROM t");
    accepted("SELECT _utf8mb4'a'");
}

#[test]
fn table_of_7_65_refused() {
    assert_eq!(refused("SELECT 1; SELECT 2"), StatementFault::SecondStatement);
    for first in [
        "SHOW TABLES",
        "EXPLAIN SELECT 1",
        "DESCRIBE t",
        "SET @a = 1",
        "SET STATEMENT max_statement_time = 0 FOR SELECT 1",
        "DO SLEEP(1)",
        "CALL p()",
        "HANDLER t OPEN",
        "LOAD DATA INFILE 'x' INTO TABLE t",
    ] {
        assert_eq!(refused(first), StatementFault::FirstWordMysql, "{first:?}");
    }
    refused_word("SELECT * FROM t INTO OUTFILE '/tmp/x'", "into");
    refused_word("SELECT * FROM t FOR UPDATE", "update");
    assert_eq!(refused("SELECT * FROM t FOR SHARE"), StatementFault::LockingRead);
    assert_eq!(refused("SELECT * FROM t LOCK IN SHARE MODE"), StatementFault::LockingRead);
    assert_eq!(refused("SELECT @a := 1"), StatementFault::AtSign);
    assert_eq!(refused("SELECT @@hostname"), StatementFault::AtSign);
    assert_eq!(refused("SELECT ?"), StatementFault::Placeholder);
    refused_function("SELECT SLEEP(10)", "sleep");
    refused_function("SELECT `sleep` (10)", "sleep");
    assert_eq!(refused("SELECT _latin1'a'"), StatementFault::Introducer("latin1"));
    assert_eq!(refused("SELECT _filename'a'"), StatementFault::Introducer(""));
    assert!(matches!(
        refused("SELECT INFO FROM information_schema.PROCESSLIST"),
        StatementFault::RefusedName(r) if r.name == "processlist"
    ));
    assert_eq!(refused("SELECT id FROM t WHERE id = 1.0for share"), StatementFault::LockingRead);
    assert_eq!(refused("-- only a comment"), StatementFault::NoFirstWord);
    // The row `SELECT 1 /*! , SLEEP(10) */` is a lexer error. The check refuses it too, as a second guard.
    assert_eq!(refused("SELECT 1 /*! , SLEEP(10) */"), StatementFault::RefusedForm);
}

// ---- rule 1: the first word ----

#[test]
fn rule_1_the_first_word() {
    accepted("select 1");
    accepted("  \n\t-- c\n /* c */ # c\n (( (SELECT 1)))");
    accepted("values row(1)");
    accepted("table t");
    accepted("TaBlE t");
    assert_eq!(refused(""), StatementFault::NoFirstWord);
    assert_eq!(refused("  ((  "), StatementFault::NoFirstWord);
    assert_eq!(refused("/* a */"), StatementFault::NoFirstWord);
    assert_eq!(refused("# a"), StatementFault::NoFirstWord);
    // A Unicode space is a word byte (7.61), so it joins the first word.
    assert_eq!(refused("\u{a0}SELECT 1"), StatementFault::FirstWordMysql);
    // A `$__x` macro that was not expanded is not a first word.
    assert_eq!(refused("$__x SELECT 1"), StatementFault::FirstWordMysql);
    for first in [
        "INSERT INTO t VALUES (1)",
        "UPDATE t SET a = 1",
        "DELETE FROM t",
        "REPLACE INTO t VALUES (1)",
        "TRUNCATE t",
        "CREATE TABLE t (a int)",
        "DROP TABLE t",
        "ALTER TABLE t ADD c int",
        "GRANT SELECT ON t TO u",
        "USE db",
        "BEGIN",
        "COMMIT",
        "ROLLBACK",
        "LOCK TABLES t READ",
        "UNLOCK TABLES",
        "PREPARE p FROM 'SELECT 1'",
        "EXECUTE p",
        "XA START 'a'",
        "KILL 1",
        "FLUSH TABLES",
        "SELECTX 1",
        "'SELECT' 1",
        "`select` 1",
        "\"select\" 1",
        "1 SELECT",
        "(( 1 ))",
        "/* a */ WITHX 1",
    ] {
        assert_eq!(refused(first), StatementFault::FirstWordMysql, "{first:?}");
    }
}

// ---- rule 2: one statement ----

#[test]
fn rule_2_one_statement() {
    accepted("SELECT 1;");
    accepted("SELECT 1 ; -- c\n /* d */ # e");
    assert_eq!(refused("SELECT 1;;"), StatementFault::SecondStatement);
    assert_eq!(refused("SELECT 1; ;"), StatementFault::SecondStatement);
    assert_eq!(refused("SELECT 1; SELECT 2"), StatementFault::SecondStatement);
    assert_eq!(refused("SELECT 1; /* c */ x"), StatementFault::SecondStatement);
    // A `;` inside a bracket is refused.
    assert_eq!(refused("(SELECT 1; SELECT 2)"), StatementFault::SecondStatement);
    assert_eq!(refused("SELECT (1; 2)"), StatementFault::SecondStatement);
    assert_eq!(refused("SELECT [1;]"), StatementFault::SecondStatement);
    assert_eq!(refused("SELECT {1;}"), StatementFault::SecondStatement);
    assert_eq!(refused("SELECT f(1;)"), StatementFault::SecondStatement);
    // A `;` in a string, a name or a comment is no token.
    accepted("SELECT ';', \";\", `;` /* ; */ -- ;\n");
    accepted("SELECT X';' ");
    // The extra closing bracket does not hide the next statement.
    assert_eq!(refused("SELECT 1 )) ; SELECT 2"), StatementFault::SecondStatement);
}

// ---- rule 3: the refused words ----

#[test]
fn rule_3_refused_words_at_any_depth() {
    refused_word("SELECT * FROM t INTO OUTFILE '/tmp/x'", "into");
    refused_word("SELECT * FROM t INTO DUMPFILE '/tmp/x'", "into");
    refused_word("SELECT 1 INTO @x", "into");
    refused_word("SELECT 1 INTO x", "into");
    refused_word("SELECT a INTO OUTFILE 'x' FROM t", "into");
    refused_word("SELECT * FROM (SELECT 1 INTO @x) q", "into");
    refused_word("SELECT * FROM t FOR UPDATE", "update");
    refused_word("SELECT * FROM t FOR UPDATE NOWAIT", "update");
    refused_word("SELECT * FROM t FOR /* c */ UPDATE", "update");
    refused_word("WITH x AS (INSERT INTO t VALUES (1)) SELECT 1", "insert");
    refused_word("SELECT 1 FROM t WHERE a IN (DELETE FROM t)", "delete");
    refused_word("SELECT * FROM t PROCEDURE ANALYSE()", "procedure");
    refused_word("SELECT (UPDATE)", "update");
    refused_word("SELECT 1 UNION SELECT 2 INTO OUTFILE 'x'", "into");
    // Case and comments do not hide a word.
    refused_word("SELECT 1 InTo OUTFILE 'x'", "into");
    refused_word("SELECT 1 /**/INTO/**/ OUTFILE 'x'", "into");
    // A quoted name is a name, not a word.
    accepted("SELECT 1 AS `into`, 2 AS `insert`, 3 AS `update`, 4 AS `delete`, 5 AS `procedure`");
    // A string holds no word.
    accepted("SELECT 'INTO OUTFILE', \"FOR UPDATE\"");
    // `REPLACE`, `MERGE`, `CALL`, `DO` and the like are no refused word: the function REPLACE is a read.
    accepted("SELECT REPLACE(a, 'b', 'c'), 1 AS merge FROM t");
    // The words come from a closed list.
    let names: Vec<&str> = MYSQL_REFUSED_WORDS.iter().map(|r| r.name).collect();
    assert_eq!(names, ["into", "insert", "update", "delete", "procedure"]);
}

// ---- rule 4: the locking reads ----

#[test]
fn rule_4_locking_reads() {
    assert_eq!(refused("SELECT * FROM t FOR SHARE"), StatementFault::LockingRead);
    assert_eq!(refused("SELECT * FROM t FOR SHARE NOWAIT"), StatementFault::LockingRead);
    assert_eq!(refused("SELECT * FROM t for share skip locked"), StatementFault::LockingRead);
    assert_eq!(refused("SELECT * FROM t FOR /* c */ SHARE"), StatementFault::LockingRead);
    assert_eq!(refused("SELECT * FROM t FOR -- c\n SHARE"), StatementFault::LockingRead);
    assert_eq!(refused("SELECT * FROM t LOCK IN SHARE MODE"), StatementFault::LockingRead);
    assert_eq!(refused("SELECT * FROM t lock in share mode"), StatementFault::LockingRead);
    assert_eq!(refused("SELECT * FROM (SELECT * FROM t FOR SHARE) q"), StatementFault::LockingRead);
    assert_eq!(refused("SELECT * FROM t LOCK /**/ IN SHARE MODE"), StatementFault::LockingRead);
    // `FOR` and `LOCK` alone are no lock.
    accepted("SELECT SUBSTRING('abc' FROM 1 FOR 2)");
    accepted("SELECT 1 AS lock, 2 AS `for`");
    accepted("SELECT a FROM t WHERE lock_col = 1");
}

// ---- rules 5 to 8: the punctuation ----

#[test]
fn rule_5_at_signs() {
    for sql in [
        "SELECT @a",
        "SELECT @a := 1",
        "SELECT @'a'",
        "SELECT @`a`",
        "SELECT @@a",
        "SELECT @@global.x",
        "SELECT @@session.sql_mode",
        "SELECT a@b",
        "SELECT 1 FROM t WHERE x = @v",
        "SELECT (SELECT @a)",
        "SELECT 1 /* c */ @",
    ] {
        assert_eq!(refused(sql), StatementFault::AtSign, "{sql}");
    }
    // An at sign in a string, a name or a comment is no token.
    accepted("SELECT '@a', \"@@b\", `@c` /* @d */ -- @e\n");
    accepted("SELECT 'user@host'");
}

#[test]
fn rule_6_assignment() {
    assert_eq!(refused("SELECT a := 1"), StatementFault::Assignment);
    assert_eq!(refused("SELECT (a:=1)"), StatementFault::Assignment);
    // The two bytes of `:=` have no byte between them. A blank gives two tokens that the server reads as an error.
    accepted("SELECT a : = 1 FROM t WHERE 1 = 0");
    accepted("SELECT ':=', \":=\", `:=` /* := */");
    accepted("SELECT a FROM t WHERE x = 1 AND y <=> 2");
    accepted("SELECT a FROM t WHERE x >= 1 AND y <= 2 AND z != 3");
}

#[test]
fn rule_7_question_mark() {
    assert_eq!(refused("SELECT ?"), StatementFault::Placeholder);
    assert_eq!(refused("SELECT a FROM t WHERE x = ?"), StatementFault::Placeholder);
    assert_eq!(refused("SELECT (?)"), StatementFault::Placeholder);
    accepted("SELECT '?', \"?\", `?` /* ? */");
}

#[test]
fn rule_8_backslash() {
    assert_eq!(refused("SELECT \\N"), StatementFault::Backslash);
    assert_eq!(refused("SELECT 1 \\"), StatementFault::Backslash);
    assert_eq!(refused("SELECT a\\b"), StatementFault::Backslash);
    accepted("SELECT '\\n', \"\\\\\", `a\\b` /* \\ */");
}

// ---- rule 9: the introducers ----

#[test]
fn rule_9_permitted_introducers() {
    for sql in [
        "SELECT _utf8mb4'a'",
        "SELECT _UTF8MB4'a'",
        "SELECT _utf8mb4 'a'",
        "SELECT _utf8mb4/**/'a'",
        "SELECT _utf8mb4 -- c\n 'a'",
        "SELECT _utf8mb4\"a\"",
        "SELECT _binary'a'",
        "SELECT _Binary X'41'",
        "SELECT _utf8mb4 X'41'",
        "SELECT _utf8mb4 N'a'",
        "SELECT _utf8mb4'a' COLLATE utf8mb4_bin",
    ] {
        accepted(sql);
    }
    assert_eq!(MYSQL_PERMITTED_CHARSETS, ["utf8mb4", "binary"]);
}

#[test]
fn rule_9_each_refused_character_set() {
    assert_eq!(MYSQL_REFUSED_CHARSETS.len(), 40, "the table of 7.65 has 40 refused names");
    for set in MYSQL_REFUSED_CHARSETS {
        for sql in [
            format!("SELECT _{set}'a'"),
            format!("SELECT _{}'a'", set.to_ascii_uppercase()),
            format!("SELECT _{set} 'a'"),
            format!("SELECT _{set}/* c */\"a\""),
            format!("SELECT _{set} -- c\n X'41'"),
            format!("SELECT _{set} N'a'"),
            format!("SELECT (_{set}'a')"),
            format!("SELECT 1 WHERE x = _{set}'a'"),
        ] {
            match refused(&sql) {
                StatementFault::Introducer(name) => assert_eq!(&name, set, "{sql:?}"),
                f => panic!("{sql:?}: {f:?}"),
            }
        }
        // The name without a string after it is a name: a column can have it.
        accepted(&format!("SELECT _{set} FROM t"));
        accepted(&format!("SELECT _{set}, 'a' FROM t"));
        accepted(&format!("SELECT `_{set}`'a'"));
    }
    // The names are the names of the table, each one once, in lower case.
    let mut sorted = MYSQL_REFUSED_CHARSETS.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), 40);
    assert!(MYSQL_REFUSED_CHARSETS.iter().all(|s| s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())));
    for hazard in ["gbk", "big5", "sjis", "cp932", "gb18030", "ucs2", "utf16", "utf32", "latin1", "utf8", "utf8mb3"] {
        assert!(MYSQL_REFUSED_CHARSETS.contains(&hazard), "{hazard}");
    }
}

#[test]
fn rule_9_is_an_allow_list() {
    // Review 3, F5: MariaDB accepts `_filename'a'`, and `filename` is in no list of character sets. Each name other
    // than `utf8mb4` and `binary` is refused, and the failure names a character set of the table only.
    for (sql, name) in [
        ("SELECT _filename'a'", ""),
        ("SELECT _FILENAME 'a'", ""),
        ("SELECT _filename/* c */X'41'", ""),
        ("SELECT _nosuchset'a'", ""),
        ("SELECT _x \"a\"", ""),
        ("SELECT _'a'", ""),
        ("SELECT _latin1'a'", "latin1"),
    ] {
        assert_eq!(refused(sql), StatementFault::Introducer(name), "{sql:?}");
    }
    // A name that starts with `_` and no string after it is a name.
    accepted("SELECT _filename FROM t");
    accepted("SELECT _x, 'a' FROM t");
    accepted("SELECT _x AS 'a' FROM t");
}

// ---- rule 10: the refused functions ----

#[test]
fn rule_10_each_refused_function() {
    let table = [
        "sleep",
        "benchmark",
        "get_lock",
        "release_lock",
        "release_all_locks",
        "is_free_lock",
        "is_used_lock",
        "master_pos_wait",
        "source_pos_wait",
        "master_gtid_wait",
        "wait_for_executed_gtid_set",
        "wait_until_sql_thread_after_gtids",
        "load_file",
        "last_insert_id",
        "nextval",
        "setval",
        "lastval",
    ];
    let names: Vec<&str> = MYSQL_REFUSED_FUNCTIONS.iter().map(|r| r.name).collect();
    assert_eq!(names, table, "the closed list of 7.65");
    for name in table {
        let upper = name.to_ascii_uppercase();
        let mixed: String =
            name.chars().enumerate().map(|(i, c)| if i % 2 == 0 { c.to_ascii_uppercase() } else { c }).collect();
        for sql in [
            format!("SELECT {name}(1)"),
            format!("SELECT {upper}(1)"),
            format!("SELECT {mixed}(1)"),
            format!("SELECT {name} (1)"),
            format!("SELECT {name}/**/(1)"),
            format!("SELECT {name} -- c\n (1)"),
            format!("SELECT {name} # c\n (1)"),
            format!("SELECT `{name}`(1)"),
            format!("SELECT `{upper}` (1)"),
            format!("SELECT `{mixed}`/* c */(1)"),
            format!("SELECT mysql.{name}(1)"),
            format!("SELECT mysql.`{name}`(1)"),
            format!("SELECT 1 WHERE x = {name}()"),
            format!("SELECT * FROM (SELECT {name}()) q"),
            format!("WITH x AS (SELECT {name}()) SELECT * FROM x"),
            format!("SELECT {name}"),
        ] {
            // The last text has no call: it is accepted. Each other text names the function.
            if sql == format!("SELECT {name}") {
                accepted(&sql);
            } else {
                refused_function(&sql, name);
            }
        }
        // A string, a comment and a name without a call do not count.
        accepted(&format!("SELECT '{name}(1)', \"{name}(1)\" /* {name}(1) */ -- {name}(1)\n"));
        accepted(&format!("SELECT 1 AS {name}"));
        accepted(&format!("SELECT `{name}` FROM t"));
    }
    // A longer name or a prefix is not the function.
    accepted("SELECT sleeper(1), my_sleep(1), sleep2(1), benchmarks(1), xget_lock(1)");
    accepted("SELECT user(), current_user(), session_user(), system_user(), database(), version(), connection_id()");
}

// ---- rule 11: the sequence values ----

#[test]
fn rule_11_sequence_values() {
    assert_eq!(refused("SELECT NEXT VALUE FOR s"), StatementFault::SequenceValue);
    assert_eq!(refused("SELECT next value for s"), StatementFault::SequenceValue);
    assert_eq!(refused("SELECT PREVIOUS VALUE FOR s"), StatementFault::SequenceValue);
    assert_eq!(refused("SELECT NEXT /* c */ VALUE FOR s"), StatementFault::SequenceValue);
    assert_eq!(refused("SELECT (SELECT NEXT VALUE FOR s)"), StatementFault::SequenceValue);
    accepted("SELECT 1 AS next, 2 AS previous, 3 AS value");
    accepted("SELECT next, value FROM t");
    accepted("SELECT `next` `value` FROM t");
}

// ---- rule 12: a token that does not close ----

#[test]
fn rule_12_unclosed_tokens() {
    for sql in [
        "SELECT 'a",
        "SELECT \"a",
        "SELECT `a",
        "SELECT /* a",
        "SELECT X'41",
        "SELECT 'a\\'",
        "SELECT 1 FROM t WHERE x = 'a",
    ] {
        assert_eq!(refused(sql), StatementFault::UnclosedToken, "{sql}");
    }
}

// ---- rule 13: the refused names ----

#[test]
fn rule_13_refused_names() {
    // Review 3, F3: `information_schema.PROCESSLIST` shows the SQL text of the other sessions of the account.
    let names: Vec<&str> = MYSQL_REFUSED_NAMES.iter().map(|r| r.name).collect();
    assert_eq!(names, ["processlist"]);
    for sql in [
        "SELECT INFO FROM information_schema.PROCESSLIST",
        "SELECT * FROM information_schema.`processlist`",
        "SELECT * FROM INFORMATION_SCHEMA.ProcessList",
        "SELECT * FROM `information_schema`.`PROCESSLIST`",
        "SELECT ID, USER, LEFT(INFO,160) FROM information_schema.PROCESSLIST WHERE INFO LIKE '/*hune %'",
        "SELECT (SELECT COUNT(*) FROM information_schema . processlist)",
        "SELECT * FROM information_schema /* c */ . /* d */ `ProcessList`",
        "WITH p AS (TABLE information_schema.processlist) SELECT * FROM p",
        "TABLE information_schema.PROCESSLIST",
        "SELECT * FROM performance_schema.processlist",
        // MySQL 8.4 reads `ı` as `I` and `ſ` as `S` in this name, and MariaDB 11.4 reads `İ` as `I` (measured).
        "SELECT * FROM information_schema.PROCESSLıST",
        "SELECT * FROM information_schema.PROCEſSLIST",
        "SELECT * FROM information_schema.`PROCESSLİST`",
        "SELECT * FROM information_schema.`processlıst`",
        // The check does not copy the fold of each server: each character from U+0080 matches each letter.
        "SELECT * FROM information_schema.PRÖCESSLIST",
    ] {
        match refused(sql) {
            StatementFault::RefusedName(r) => assert_eq!(r.name, "processlist", "{sql:?}"),
            f => panic!("{sql:?}: {f:?}"),
        }
    }
    // A string, a comment, a longer name and a prefix are no refused name.
    accepted("SELECT 'processlist', \"PROCESSLIST\" /* processlist */ -- processlist\n");
    accepted("SELECT processlist_id, `processlist ids`, xprocesslist FROM t");
    // A name with another length is no refused name: the servers fold one character to one character.
    accepted("SELECT 1 AS `PROCESS\u{200b}LIST`, 2 AS `PROCEßLIST`, 3 AS `processlist `");
    assert!(refused("SELECT * FROM information_schema.PROCESSLIST").message().contains("processlist"));
}

// ---- the refused forms of the lexer ----

#[test]
fn a_refused_form_of_the_lexer_fails_the_check() {
    for sql in [
        "SELECT 1 /*! x */",
        "SELECT 1 /*!50000 x */",
        "SELECT 1 /*M!100000 x */",
        "SELECT 1 /*m!100000 x */",
        "SELECT /*+ MAX_EXECUTION_TIME(1) */ 1",
        "SELECT 1\0",
        "SELECT '\0'",
        "SELECT 1.5e-- 1",
    ] {
        assert_eq!(refused(sql), StatementFault::RefusedForm, "{sql:?}");
    }
}

// ---- a number glued to a word (review 1, finding 1; review 3, F1) ----

#[test]
fn a_number_glued_to_a_word_hides_no_word() {
    // The servers end a number after a decimal part or a complete exponent (7.61). The word after it is visible.
    for sql in [
        "SELECT id FROM t WHERE id = 1.0for share",
        "SELECT id FROM t WHERE id = .5for share",
        "SELECT id FROM t WHERE id = 1E+5for SHARE",
        "SELECT id FROM t WHERE id = 1.0e1for share",
        "SELECT id FROM t WHERE id = 2e0lock in share mode",
        "SELECT COUNT(*) AS n FROM orders a WHERE a.id = 1.0lock in share mode",
        "SELECT id FROM t WHERE id = 0x1.5for share",
    ] {
        assert_eq!(refused(sql), StatementFault::LockingRead, "{sql:?}");
    }
    refused_word("SELECT 'x' FROM t WHERE id = 1.0into outfile '/tmp/x'", "into");
    refused_word("SELECT * FROM t WHERE 1 = 1.0procedure analyse()", "procedure");
    refused_word("SELECT * FROM t WHERE 1 = 1e1update", "update");
    // A name that starts with digits holds its letters: the servers read `1for` as one name.
    accepted("SELECT 1for FROM t");
}

#[test]
fn a_decimal_with_an_exponent_with_no_digit_fails_the_check() {
    // Review 3, F1: MySQL reads `1.5e-- 1` as code, so a lexer that read a comment let `SLEEP` and `@@` run.
    for sql in [
        "SELECT 1.5e-- 1, SLEEP(1)",
        "SELECT 1.5e-- 1 AS a, SLEEP(1) AS s, @@hostname IS NOT NULL AS h",
        "SELECT id FROM shop.orders WHERE id = 1.5e-- 1 OR id = 1 FOR SHARE",
        "SELECT .5e-- 1\n, 2",
        "SELECT 1.e",
        "SELECT pi(1.e)",
    ] {
        assert_eq!(refused(sql), StatementFault::RefusedForm, "{sql:?}");
    }
}

// ---- bypass attempts ----

#[test]
fn bypass_attempts() {
    // Blanks of every kind between the words of a rule.
    for b in [" ", "\t", "\n", "\r", "\u{b}", "\u{c}", "/**/", "/* a */", "# c\n", "-- c\n", "--\tc\n"] {
        refused_word(&format!("SELECT 1{b}INTO{b}OUTFILE 'x'"), "into");
        assert_eq!(refused(&format!("SELECT 1 FROM t FOR{b}SHARE")), StatementFault::LockingRead, "{b:?}");
        assert_eq!(refused(&format!("SELECT 1 FROM t LOCK{b}IN{b}SHARE MODE")), StatementFault::LockingRead);
        refused_function(&format!("SELECT sleep{b}(1)"), "sleep");
    }
    // A comment before the first word, and a second statement after a comment.
    accepted("/* a */ # b\n -- c\n SELECT 1");
    assert_eq!(refused("SELECT 1 /* a */ ; /* b */ SELECT 2"), StatementFault::SecondStatement);
    // A quote mark of the other kind does not close a string, so the words in it are text.
    accepted("SELECT 'a\"INTO\"b', \"a'INTO'b\"");
    // A doubled quote mark does not end a string.
    accepted("SELECT 'it''s INTO OUTFILE'");
    // A backslash escapes the quote mark, so the text after it is in the string.
    accepted("SELECT 'a\\' INTO OUTFILE'");
    // A comment mark in a string is text: the words after the string are code.
    refused_word("SELECT '--' INTO OUTFILE 'x'", "into");
    refused_word("SELECT '#' INTO OUTFILE 'x'", "into");
    refused_word("SELECT '/*' INTO OUTFILE 'x' -- */", "into");
    // The number rule: `1e-- x` is a comment, and the next line is code.
    refused_word("SELECT 1e-- x\n INTO OUTFILE 'x'", "into");
    accepted("SELECT 1e-5, 1e+5, 0x1e-5");
    // A line comment ends at an LF only: the text after a CR is still in the comment.
    accepted("SELECT 1 -- x\r INTO OUTFILE 'x'");
    refused_word("SELECT 1 -- x\n INTO OUTFILE 'x'", "into");
    // A Unicode space joins the word: it is no blank.
    accepted("SELECT 1\u{a0}INTO");
    // The words of a rule from a prefixed string or a number are no words.
    accepted("SELECT X'41', B'1', N'a', 0x41, 0b1, 1e3");
}

#[test]
fn the_dispatch_picks_the_check_of_the_dialect() {
    let src = "SELECT SLEEP(1)";
    let tokens = lex(src);
    assert_eq!(check_statement_for(Dialect::MySql, src, &tokens).map_err(|e| e.fault), my(src));
    // The same text is accepted by the check of ClickHouse (7.12), which has no list of functions.
    let ch = hune_core::sql::lex_all(src);
    assert!(check_statement_for(Dialect::ClickHouse, src, &ch).is_ok());
    // `SELECT 1 INTO x` is accepted by 7.12 and refused by 7.65.
    let src = "SELECT 1 INTO x";
    assert!(check_statement_for(Dialect::ClickHouse, src, &hune_core::sql::lex_all(src)).is_ok());
    assert!(check_statement_for(Dialect::MySql, src, &lex(src)).is_err());
}

#[test]
fn the_position_of_a_failure() {
    let src = "SELECT 1\nFROM t INTO x";
    let e = check_statement_mysql(src, &lex(src)).unwrap_err();
    assert_eq!((e.position.line, e.position.column), (2, 8));
    let src = "SELECT 1\n   ";
    assert!(check_statement_mysql(src, &lex(src)).is_ok());
    let src = "/* c */\n  ";
    let e = check_statement_mysql(src, &lex(src)).unwrap_err();
    assert_eq!(e.fault, StatementFault::NoFirstWord);
    assert!(e.to_string().contains("first word"));
}

#[test]
fn the_message_names_the_function_and_the_word() {
    for (src, part) in [
        ("SELECT SLEEP(1)", "sleep"),
        ("SELECT load_file('x')", "load_file"),
        ("SELECT 1 INTO x", "into"),
        ("SELECT 1 FOR UPDATE", "update"),
    ] {
        let e = check_statement_mysql(src, &lex(src)).unwrap_err();
        assert!(e.fault.message().contains(part), "{src}: {}", e.fault.message());
    }
}
