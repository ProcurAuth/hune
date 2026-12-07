// SPDX-License-Identifier: MIT OR Apache-2.0
//! The case MY02 of 16.9d: the lexer of the dialect `mysql` (7.61) and the lexer of the server read each form in the
//! same way.
//!
//! Each row of the table has a text, the letters of the tokens of Hune (7.61), and the answer of the server: the
//! column names of the result, or the error number. The test sends each text with `MySqlSource::query` and the
//! account `hune_ro`, and it compares the answer with the row. The rows are written by hand from the measures of
//! 2026-11-30 and from the rules of 7.61. They are not the output of the code. A row that a product reads in another
//! way names the answer of each product.
//!
//! Each answer agrees with the letters of the row: a comment where Hune reads a comment, and code where Hune reads
//! code. The test also checks this rule with no row: for a result, the server gives one column more than the commas
//! that Hune reads in code at depth 0. A comma in a comment or in a string is no column.
//!
//! A refused form of 7.61 gives a lexer error in Hune. The test sends it to the server too, because each refused text
//! of the table is a `SELECT` of literals with no table: it reads no data and takes no lock.
//!
//! The test is ignored: it needs a server of `tests/ci/mysqlsource.sh`, which gives the connection in the variables
//! `HUNE_TEST_MYS_*`. The program of Hune reads none of these variables.

use std::sync::OnceLock;
use std::time::Duration;

use hune_core::ids::SourceId;
use hune_core::sql::{Dialect, Token, TokenKind, lex_all_for, lex_for};
use hune_source::{
    EffectiveLimits, LogComment, MySqlAuthPlugin, MySqlSource, MySqlSourceConfig, MySqlTlsMode, PreparedQuery,
    QueryCtx, QueryKind, QueueWait, ResultMemoryBudget, SourceError, SubjectId, Uuid,
};

/// The connection of the run, from the variables of the script.
struct Env {
    product: String,
    host: String,
    port: u16,
    database: String,
    ro_user: String,
    ro_password: String,
    ca: Vec<u8>,
}

fn var(name: &str) -> String {
    std::env::var(format!("HUNE_TEST_MYS_{name}"))
        .unwrap_or_else(|_| panic!("HUNE_TEST_MYS_{name} is not set: run tests/ci/mysqlsource.sh"))
}

fn env() -> &'static Env {
    static ENV: OnceLock<Env> = OnceLock::new();
    ENV.get_or_init(|| Env {
        product: var("PRODUCT"),
        host: var("HOST"),
        port: var("PORT").parse().expect("port"),
        database: var("DATABASE"),
        ro_user: var("RO_USER"),
        ro_password: var("RO_PASSWORD"),
        ca: std::fs::read(var("CA_FILE")).expect("CA file"),
    })
}

fn mariadb() -> bool {
    env().product == "mariadb"
}

fn ro_source() -> MySqlSource {
    let e = env();
    let plugin = if mariadb() { MySqlAuthPlugin::MysqlNativePassword } else { MySqlAuthPlugin::CachingSha2Password };
    let config = MySqlSourceConfig {
        id: SourceId::parse("shop").expect("id"),
        label: "Shop".to_owned(),
        host: e.host.clone(),
        port: e.port,
        database: e.database.clone(),
        user: e.ro_user.clone(),
        password: e.ro_password.clone(),
        auth_plugin: plugin,
        tls_mode: MySqlTlsMode::VerifyFull,
        tls_ca_pem: Some(e.ca.clone()),
        max_query_size: 1 << 20,
        limits: hune_source::SourceLimits {
            connect_timeout: Duration::from_secs(5),
            max_execution_time: Duration::from_secs(30),
            max_result_rows: 1000,
            max_result_bytes: 1 << 20,
            max_concurrent: 4,
            queue_wait: Duration::from_secs(10),
            max_concurrent_per_subject: None,
        },
    };
    MySqlSource::new(config, ResultMemoryBudget::new(1 << 30)).expect("source")
}

fn limits() -> EffectiveLimits {
    EffectiveLimits {
        max_execution_time: Duration::from_secs(10),
        max_result_rows: 1000,
        max_result_bytes: 1 << 20,
        max_query_size: 1 << 20,
        rows_from_ceiling: false,
        time_from_ceiling: false,
    }
}

fn ctx() -> QueryCtx {
    QueryCtx {
        kind: QueryKind::Panel,
        query_id: Uuid::now_v7(),
        log_comment: LogComment::probe(),
        subject: SubjectId::open(),
        traceparent: None,
        queue_wait: QueueWait::new(),
        keep_memory: None,
    }
}

/// The answer of a server: the column names of the result, or the error number.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Answer {
    Columns(Vec<String>),
    Error(i64),
}

fn cols(names: &[&str]) -> Answer {
    Answer::Columns(names.iter().map(|n| (*n).to_owned()).collect())
}

async fn answer(s: &MySqlSource, sql: &str) -> Answer {
    match s.query(PreparedQuery::MySqlSql { sql: sql.to_owned() }, limits(), ctx()).await {
        Ok(f) => Answer::Columns(f.columns.iter().map(|c| c.name.clone()).collect()),
        Err(SourceError::QueryMySqlError { mysql_code: Some(code), .. }) => Answer::Error(code),
        Err(e) => panic!("{sql:?}: an answer that is no result and no error number: {} {}", e.code(), e.message()),
    }
}

/// The letters of 7.61 for a token: `!` is a refused form.
fn letter(t: &Token) -> char {
    let (open, shut) = match t.kind {
        TokenKind::Blank => return '_',
        TokenKind::LineComment => return 'L',
        TokenKind::BlockComment => ('b', 'B'),
        TokenKind::Word => return 'W',
        TokenKind::QuotedName => ('q', 'Q'),
        TokenKind::String => ('s', 'S'),
        TokenKind::PrefixedString => ('x', 'X'),
        TokenKind::Number => return 'N',
        TokenKind::Punct => return 'P',
        TokenKind::ExecutableComment | TokenKind::NulByte | TokenKind::IncompleteExponent => return '!',
        other => panic!("the mysql lexer never makes {other:?}"),
    };
    if t.closed { shut } else { open }
}

fn letters(sql: &str) -> String {
    lex_all_for(Dialect::MySql, sql).iter().map(letter).collect()
}

/// The commas that Hune reads in code at depth 0. The server gives one column more than these commas.
fn code_commas(sql: &str) -> usize {
    let mut depth = 0usize;
    let mut commas = 0;
    for t in lex_all_for(Dialect::MySql, sql).iter().filter(|t| t.kind == TokenKind::Punct) {
        match &sql[t.start..t.end] {
            "(" => depth += 1,
            ")" => depth = depth.saturating_sub(1),
            "," if depth == 0 => commas += 1,
            _ => {}
        }
    }
    commas
}

/// One row: the text, the letters of Hune, the answer of MySQL and the answer of MariaDB.
struct Row {
    sql: &'static str,
    letters: &'static str,
    mysql: Answer,
    mariadb: Answer,
}

fn same(sql: &'static str, letters: &'static str, answer: Answer) -> Row {
    Row { sql, letters, mysql: answer.clone(), mariadb: answer }
}

fn each(sql: &'static str, letters: &'static str, mysql: Answer, mariadb: Answer) -> Row {
    Row { sql, letters, mysql, mariadb }
}

/// The table of MY02. The rows with `!` in the letters are the refused forms of 7.61.
fn rows() -> Vec<Row> {
    use Answer::Error;
    vec![
        // The number forms. A number ends after a decimal part or a complete exponent, so the letters after it are
        // a name: an alias here (measures L7.09, L7.27, L7.41).
        same("SELECT 1e5x", "W_NW", cols(&["x"])),
        same("SELECT 1.a", "W_NW", cols(&["a"])),
        same("SELECT 1e5e", "W_NW", cols(&["e"])),
        same("SELECT .5x", "W_NW", cols(&["x"])),
        same("SELECT 1.0e5x", "W_NW", cols(&["x"])),
        same("SELECT 1.e2x", "W_NW", cols(&["x"])),
        same("SELECT 1e-5x", "W_NW", cols(&["x"])),
        // A binary value is no type of 7.67, so the hex number is in a sum.
        same("SELECT 0x41 + 0 x", "W_N_P_N_W", cols(&["x"])),
        // The words after a number are keywords: `1.0 FOR UPDATE` and `2e0 LOCK IN SHARE MODE` with no table.
        same("SELECT 1.0for update", "W_NW_W", cols(&["1.0"])),
        same("SELECT 2e0lock in share mode", "W_NW_W_W_W", cols(&["2e0"])),
        // Digits and a letter that starts no complete exponent are one name (measures L7.06, L7.10, L7.11, L7.15).
        same("SELECT 1 AS 1a", "W_N_W_N", cols(&["1a"])),
        same("SELECT 1 AS 1e", "W_N_W_N", cols(&["1e"])),
        same("SELECT 1 AS 0x1g", "W_N_W_N", cols(&["0x1g"])),
        same("SELECT 1a", "W_N", Error(1054)),
        same("SELECT 1e", "W_N", Error(1054)),
        same("SELECT 0x1g", "W_N", Error(1054)),
        same("SELECT 0x41x", "W_N", Error(1054)),
        // Two numbers side by side are a syntax error (measure L7.25).
        same("SELECT 1.5.5", "W_NN", Error(1064)),
        same("SELECT 0x1.5", "W_NN", Error(1064)),
        same("SELECT 1e5.5", "W_NN", Error(1064)),
        // The line comments: `#`, and `--` before a blank, a control byte or the end of the text. A comment ends at
        // an LF only (measures L1 and L2).
        same("SELECT 1 # x\n, 2", "W_N_L_P_N", cols(&["1", "2"])),
        same("SELECT 1 #, 2", "W_N_L", cols(&["1"])),
        same("SELECT 1#x\n, 2", "W_NL_P_N", cols(&["1", "2"])),
        same("SELECT 1 -- x\n, 2", "W_N_L_P_N", cols(&["1", "2"])),
        same("SELECT 1 -- , 2", "W_N_L", cols(&["1"])),
        same("SELECT 1--\t, 2", "W_NL", cols(&["1"])),
        same("SELECT 1--\u{1}, 2", "W_NL", cols(&["1"])),
        same("SELECT 1--", "W_NL", cols(&["1"])),
        same("SELECT 1 -- x\r, 2", "W_N_L", cols(&["1"])),
        same("SELECT 1 AS 1e-- x\n, 2", "W_N_W_NL_P_N", cols(&["1e", "2"])),
        // `--` before another byte is two minus signs: code.
        same("SELECT 1--1, 2", "W_NPPNP_N", cols(&["1--1", "2"])),
        same("SELECT 1 --1, 2", "W_N_PPNP_N", cols(&["1 --1", "2"])),
        same("SELECT 1--\u{a0}x", "W_NPPW", Error(1054)),
        // The block comments do not nest.
        same("SELECT 1 /* , 2 */, 3", "W_N_BP_N", cols(&["1", "3"])),
        same("SELECT 1 /* /* */, 2", "W_N_BP_N", cols(&["1", "2"])),
        // The strings `"..."`: a doubled quote mark and a backslash escape. A comment mark in a string is text.
        same("SELECT \"a\"\"b\", 2", "W_SP_N", cols(&["a\"b", "2"])),
        same("SELECT \"a\\\"b\", 2", "W_SP_N", cols(&["a\"b", "2"])),
        same("SELECT 'a\\'b', 2", "W_SP_N", cols(&["a'b", "2"])),
        same("SELECT 'a\\\\', 2", "W_SP_N", cols(&["a\\", "2"])),
        same("SELECT \"x -- y\", '#z', 2", "W_SP_SP_N", cols(&["x -- y", "#z", "2"])),
        // The backtick names: a doubled backtick is one backtick, and a backslash is an ordinary byte.
        same("SELECT 1 AS `a``b`, 2", "W_N_W_QP_N", cols(&["a`b", "2"])),
        same("SELECT 1 AS `a\\`, 2", "W_N_W_QP_N", cols(&["a\\", "2"])),
        same("SELECT 1 AS `#x -- y`, 2", "W_N_W_QP_N", cols(&["#x -- y", "2"])),
        same("SELECT X'41' = 'A', 2", "W_X_P_SP_N", cols(&["X'41' = 'A'", "2"])),
        // The refused forms of 7.61. MySQL reads `1.5e-- 1, 2` as code: two columns, where a comment would hide the
        // second one. MariaDB refuses the text (review 3, F1).
        each("SELECT 1.5e-- 1, 2", "W_!P_NP_N", cols(&["1.5e-- 1", "2"]), Error(1064)),
        each("SELECT .5e-- 1, 2", "W_!P_NP_N", cols(&[".5e-- 1", "2"]), Error(1064)),
        each("SELECT 1.5E--\t1, 2", "W_!P_NP_N", cols(&["1.5E--\t1", "2"]), Error(1064)),
        each("SELECT 1.5e-- 1\n, 2", "W_!P_N_P_N", cols(&["1.5e-- 1", "2"]), Error(1064)),
        same("SELECT 1.5e+-- 1\n, 2", "W_!L_P_N", Error(1064)),
        same("SELECT 1.e", "W_!", Error(1064)),
        each("SELECT pi(1.e)", "W_WP!P", cols(&["pi(1.e)"]), Error(1064)),
        same("SELECT 1 /*! , 2 */", "W_N_!", cols(&["1", "2"])),
        same("SELECT /*+ BKA(t) */ 1", "W_!_N", cols(&["1"])),
        each("SELECT 1 /*M! , 2 */", "W_N_!", cols(&["1"]), cols(&["1", "2"])),
        same("SELECT 'a", "W_s", Error(1064)),
        same("SELECT \"a", "W_s", Error(1064)),
        same("SELECT 1 AS `a", "W_N_W_q", Error(1064)),
        same("SELECT 1 /* a", "W_N_b", Error(1064)),
    ]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server of tests/ci/mysqlsource.sh"]
async fn my02_the_lexer_and_the_server_read_each_form_in_the_same_way() {
    let s = ro_source();
    let mut faults = Vec::new();
    let table = rows();
    for row in &table {
        let got_letters = letters(row.sql);
        if got_letters != row.letters {
            faults.push(format!("{:?}: Hune letters {got_letters}, the row has {}", row.sql, row.letters));
        }
        let refused = row.letters.contains('!') || row.letters.chars().any(|c| c.is_ascii_lowercase());
        if refused != lex_for(Dialect::MySql, row.sql).is_err() {
            faults.push(format!("{:?}: a refused form must give a lexer error, and no other row", row.sql));
        }
        let want = if mariadb() { &row.mariadb } else { &row.mysql };
        let got = answer(&s, row.sql).await;
        if &got != want {
            faults.push(format!("{:?}: the server gives {got:?}, the row has {want:?}", row.sql));
        }
        // A comment where Hune reads a comment, code where Hune reads code: the server gives one column for each
        // comma in code, and one more.
        if let (false, Answer::Columns(names)) = (refused, &got)
            && names.len() != code_commas(row.sql) + 1
        {
            faults.push(format!(
                "{:?}: {} columns, and Hune reads {} commas in code",
                row.sql,
                names.len(),
                code_commas(row.sql)
            ));
        }
    }
    assert!(
        faults.is_empty(),
        "MY02 on {}: {} faults of {} rows:\n{}",
        env().product,
        faults.len(),
        table.len(),
        faults.join("\n")
    );
}

/// Review 3, F3: the statement check refuses each spelling of `PROCESSLIST` that the server reads as the table. The
/// servers fold the letter case of the name with their own tables, also for some characters from U+0080.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server of tests/ci/mysqlsource.sh"]
async fn processlist_each_spelling_that_the_server_reads_is_refused() {
    use hune_core::sql::StatementFault;
    use hune_core::sql::statement::check_statement_mysql;
    let s = ro_source();
    let mut read = Vec::new();
    let mut faults = Vec::new();
    for name in [
        "PROCESSLIST",
        "processlist",
        "ProcessList",
        "`PROCESSLIST`",
        "PROCESSL\u{131}ST",
        "PROCE\u{17f}SLIST",
        "`PROCESSL\u{130}ST`",
        "PR\u{d6}CESSLIST",
        "`PROCE\u{df}LIST`",
        "`PROCESS\u{200b}LIST`",
        "`PROCESSLI\u{301}ST`",
        "`PROCESSLIST `",
    ] {
        let sql = format!("SELECT COUNT(*) AS n FROM information_schema.{name}");
        let refused = matches!(
            check_statement_mysql(&sql, &lex_all_for(Dialect::MySql, &sql)).map_err(|e| e.fault),
            Err(StatementFault::RefusedName(_))
        );
        if let Answer::Columns(_) = answer(&s, &sql).await {
            read.push(name);
            if !refused {
                faults.push(name);
            }
        }
    }
    assert!(read.contains(&"PROCESSLIST"), "the account reads the table: {read:?}");
    assert!(faults.is_empty(), "{}: the server reads {faults:?}, and the check accepts it", env().product);
    eprintln!("{}: the server reads the table with the names {read:?}", env().product);
}
