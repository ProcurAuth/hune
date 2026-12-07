// SPDX-License-Identifier: MIT OR Apache-2.0
//! The SQLite library that `vendor/libsqlite3-sys` builds (26.1b): the version of the source, and the fixed compile
//! options of its build script. These tests use the library through `rusqlite` directly and test the build, not the
//! code of `hune-store`.

use rusqlite::{Connection, OpenFlags};

/// The version of the SQLite source in `vendor/libsqlite3-sys` 0.40.0. A new copy of the source changes it.
const SQLITE_VERSION: &str = "3.54.1";

fn one_text(conn: &Connection, sql: &str) -> String {
    conn.query_row(sql, [], |row| row.get::<_, String>(0)).expect("a text answer")
}

fn one_int(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |row| row.get::<_, i64>(0)).expect("an integer answer")
}

#[test]
fn the_library_is_the_vendored_source() {
    assert_eq!(rusqlite::version(), SQLITE_VERSION);
    let conn = Connection::open_in_memory().expect("an in-memory database");
    assert_eq!(one_text(&conn, "SELECT sqlite_version()"), SQLITE_VERSION);
}

#[test]
fn the_compile_options_are_the_fixed_list() {
    let conn = Connection::open_in_memory().expect("an in-memory database");
    let mut stmt = conn.prepare("PRAGMA compile_options").expect("the pragma");
    let options: Vec<String> =
        stmt.query_map([], |row| row.get::<_, String>(0)).expect("rows").map(|r| r.expect("a text")).collect();
    for want in [
        "THREADSAFE=1",
        "OMIT_LOAD_EXTENSION",
        "OMIT_SHARED_CACHE",
        "OMIT_DEPRECATED",
        "DQS=0",
        "TEMP_STORE=3",
        "DEFAULT_FOREIGN_KEYS",
        "DEFAULT_SYNCHRONOUS=2",
        "DEFAULT_WAL_SYNCHRONOUS=2",
        "ENABLE_API_ARMOR",
    ] {
        assert!(options.iter().any(|o| o == want), "the option {want} is not in {options:?}");
    }
    // The options that the list leaves out stay out.
    for refused in
        ["ENABLE_LOAD_EXTENSION", "ENABLE_FTS3", "ENABLE_FTS5", "ENABLE_RTREE", "USE_URI", "ENABLE_MATH_FUNCTIONS"]
    {
        assert!(!options.iter().any(|o| o.starts_with(refused)), "the option {refused} is in {options:?}");
    }
}

#[test]
fn no_extension_can_load() {
    let conn = Connection::open_in_memory().expect("an in-memory database");
    // The function does not exist when the library is built with SQLITE_OMIT_LOAD_EXTENSION.
    let err =
        conn.query_row("SELECT load_extension('/nonexistent/lib')", [], |row| row.get::<_, String>(0)).unwrap_err();
    let text = err.to_string();
    assert!(text.contains("no such function"), "unexpected error: {text}");
}

#[test]
fn double_quotes_are_for_identifiers_only() {
    let conn = Connection::open_in_memory().expect("an in-memory database");
    let err = conn.query_row("SELECT \"not_a_column\"", [], |row| row.get::<_, String>(0)).unwrap_err();
    assert!(err.to_string().contains("no such column"), "unexpected error: {err}");
}

#[test]
fn the_defaults_are_the_safe_ones() {
    let conn = Connection::open_in_memory().expect("an in-memory database");
    assert_eq!(one_int(&conn, "PRAGMA foreign_keys"), 1);
    // `SQLITE_TRUSTED_SCHEMA=0` is not in the list of the compile options, so the pragma shows it.
    assert_eq!(one_int(&conn, "PRAGMA trusted_schema"), 0);
    // JSON is in the core of the library: the schema of the state file uses `json_valid`.
    assert_eq!(one_int(&conn, "SELECT json_valid('{\"a\":1}')"), 1);
    assert_eq!(one_int(&conn, "SELECT json_valid('{')"), 0);
}

#[test]
fn the_wal_mode_with_full_sync_works_on_a_file() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("probe.sqlite3");
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(&path, flags).expect("a file database");
    assert_eq!(one_text(&conn, "PRAGMA journal_mode = WAL"), "wal");
    assert_eq!(one_int(&conn, "PRAGMA synchronous"), 2);
    conn.execute_batch(
        "CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT NOT NULL) STRICT; INSERT INTO t (v) VALUES ('a')",
    )
    .expect("a write");
    assert_eq!(one_int(&conn, "SELECT count(*) FROM t"), 1);
    // The log file exists next to the database while the connection is open: the module of the SQLite state owns it.
    assert!(dir.path().join("probe.sqlite3-wal").exists());
}
