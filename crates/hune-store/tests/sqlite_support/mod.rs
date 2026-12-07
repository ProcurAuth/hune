// SPDX-License-Identifier: MIT OR Apache-2.0
//! The helpers of the tests of the SQLite state backend: a new state file in a temporary directory, a second
//! connection for the checks, and the ids and the times of the tests.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hune_core::alert::Severity;
use hune_core::alert::expr::{ConditionItem, Outcome};
use hune_core::alert::state::{AlertState, Keys, RowId, Run, Write, apply_run};
use hune_core::time::UtcMillis;
use hune_store::sqlite::{SqliteOptions, SqliteState};
use rusqlite::Connection;

pub const KEYS: Keys = Keys { group_window_ms: 30_000, repeat_interval_ms: 3_600_000, max_series: 100 };

/// A test row id: `00000000-0000-7000-8000-<n>` as a `RowId`.
pub fn id(n: u8) -> RowId {
    let mut b = [0u8; 16];
    b[6] = 0x70;
    b[8] = 0x80;
    b[15] = n;
    RowId(b)
}

pub fn ms(n: i64) -> UtcMillis {
    UtcMillis::from_millis(n)
}

pub fn system(t: i64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(u64::try_from(t).unwrap())
}

/// The id text of a test row: `00000000-0000-7000-<group>-<n>`.
pub fn tid(group: &str, n: u32) -> String {
    format!("00000000-0000-7000-{group}-{n:012x}")
}

/// The test alert: the worked example of 22.23 with `fire_after` = `null`, so a breach opens the incident at once.
pub fn alert() -> hune_core::alert::CanonicalAlert {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/alerts/api-errors.alert.json"
    ))
    .unwrap();
    let text = text.replace("\"fire_after\": \"3m\"", "\"fire_after\": null");
    hune_core::alert::read_stored_alert(text.as_bytes(), None).expect("valid alert").alert
}

/// The writes of a run that opens an incident on an alert with no state (26.12).
pub fn opening_run(state: &AlertState, a: &hune_core::alert::CanonicalAlert, t: i64) -> Vec<Write> {
    let run = Run {
        alert: a.alert(),
        etag: a.etag(),
        t: ms(t),
        duration_ms: 12,
        next_run_at: ms(t + 60_000),
        instance: id(99),
    };
    let items = vec![
        ConditionItem { key: "host=a".to_owned(), value: 25.0, breach: true, level: Some(Severity::Critical) },
        ConditionItem { key: "host=b".to_owned(), value: 1.0, breach: false, level: None },
    ];
    let mut n = 0u8;
    apply_run(state, &run, &Outcome::Decided(items), &KEYS, &mut || {
        n += 1;
        id(n)
    })
}

/// A new state file in a temporary directory.
pub struct Fixture {
    pub dir: tempfile::TempDir,
    pub path: PathBuf,
    pub state: SqliteState,
}

pub fn options(path: &Path) -> SqliteOptions {
    SqliteOptions { path: path.to_path_buf() }
}

pub async fn open() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.sqlite3");
    let state = SqliteState::open(&options(&path)).await.expect("open");
    Fixture { dir, path, state }
}

/// A second connection on the file, for the checks. It waits for a lock instead of failing.
pub fn raw(path: &Path) -> Connection {
    let c = Connection::open(path).unwrap();
    c.busy_timeout(Duration::from_secs(5)).unwrap();
    c
}

pub fn count(path: &Path, sql: &str) -> i64 {
    raw(path).query_row(sql, [], |r| r.get(0)).unwrap()
}

/// The names of the files in a directory.
pub fn files(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> =
        std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}
