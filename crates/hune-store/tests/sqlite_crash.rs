// SPDX-License-Identifier: MIT OR Apache-2.0
//! The crash tests of the SQLite state file (26.1b, design 4.5): a second process holds the lock, and a process that
//! stops between two commit points leaves the state whole.
//!
//! The tests start this test binary again as a child process (the test `child` with an environment variable). They
//! live in their own test binary and run one after the other. A child started with `fork` holds a copy of each open
//! lock descriptor of the parent until it calls `exec`. A test in the same binary that opens and drops a state file
//! could then see the lock held for a short time.

mod sqlite_support;

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};

use hune_store::{SqliteOpenErrorKind, SqliteState};
use sqlite_support::{alert, count, opening_run, options, raw};

/// The tests of this binary run one after the other: see the top of the file.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn open_err(path: &Path) -> hune_store::SqliteOpenError {
    SqliteState::open(&options(path)).await.expect_err("the open must fail")
}

/// The child of the cross-process tests. It does nothing unless the parent sets the variables.
#[tokio::test]
async fn child() {
    let (Ok(path), Ok(mode)) = (std::env::var("HUNE_TEST_STATE_PATH"), std::env::var("HUNE_TEST_STATE_MODE")) else {
        return;
    };
    let state = SqliteState::open(&options(Path::new(&path))).await.expect("the child opens the state");
    let mut session = state.session().unwrap();
    let end = session.end_handle();
    let ready = || {
        println!("READY");
        std::io::Write::flush(&mut std::io::stdout()).unwrap();
    };
    match mode.as_str() {
        // Holds the lock until the parent kills the process.
        "hold" => {
            ready();
            std::thread::sleep(std::time::Duration::from_secs(60));
        }
        // Writes a run, never commits, and stops the process with the end handle of the session (26.10 rule 12).
        "uncommitted" => {
            let a = alert();
            let mut tx = session.begin().await.unwrap();
            let state = tx.read_alert("api-errors").await.unwrap();
            tx.apply("api-errors", &opening_run(&state, &a, 1_796_126_700_000)).await.unwrap();
            ready();
            end.end();
        }
        // Commits a run, then stops with no clean close: no drop, no checkpoint.
        "committed" => {
            let a = alert();
            let mut tx = session.begin().await.unwrap();
            let state = tx.read_alert("api-errors").await.unwrap();
            tx.apply("api-errors", &opening_run(&state, &a, 1_796_126_700_000)).await.unwrap();
            tx.commit().await.unwrap();
            ready();
            std::process::abort();
        }
        // A second transaction that does not commit after a first one that did.
        "second_uncommitted" => {
            let a = alert();
            let mut tx = session.begin().await.unwrap();
            let state = tx.read_alert("api-errors").await.unwrap();
            tx.apply("api-errors", &opening_run(&state, &a, 1_796_126_700_000)).await.unwrap();
            tx.commit().await.unwrap();
            let mut tx = session.begin().await.unwrap();
            tx.test_exec("DELETE FROM hune_alert_values; DELETE FROM hune_alert_incidents WHERE 0 = 1").await.unwrap();
            ready();
            std::process::abort();
        }
        other => panic!("{other}"),
    }
}

fn start_child(path: &Path, mode: &str) -> std::process::Child {
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "child", "--nocapture", "--test-threads=1"])
        .env("HUNE_TEST_STATE_PATH", path)
        .env("HUNE_TEST_STATE_MODE", mode)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

fn wait_ready(child: &mut std::process::Child) {
    let out = child.stdout.take().unwrap();
    let mut lines = BufReader::new(out).lines();
    loop {
        let line = lines.next().expect("the child ended before it was ready").unwrap();
        if line.trim_end().ends_with("READY") {
            break;
        }
    }
}

#[tokio::test]
async fn another_process_holds_the_lock_and_a_dead_process_frees_it() {
    let _one = ONE_AT_A_TIME.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.sqlite3");
    let mut child = start_child(&path, "hold");
    wait_ready(&mut child);
    let e = open_err(&path).await;
    assert_eq!(e.kind, SqliteOpenErrorKind::Locked, "{e}");
    assert!(e.message.contains(&child.id().to_string()), "the lock file names the holder: {e}");
    child.kill().unwrap();
    child.wait().unwrap();
    let state = SqliteState::open(&options(&path)).await.expect("the system freed the lock with the process");
    drop(state);
}

fn stopped_by_signal(status: std::process::ExitStatus) -> bool {
    use std::os::unix::process::ExitStatusExt;
    status.signal().is_some()
}

#[tokio::test]
async fn a_process_that_stops_before_the_commit_leaves_no_row() {
    let _one = ONE_AT_A_TIME.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.sqlite3");
    let mut child = start_child(&path, "uncommitted");
    wait_ready(&mut child);
    assert!(stopped_by_signal(child.wait().unwrap()), "the end handle aborts the process");
    let state = SqliteState::open(&options(&path)).await.expect("the open after the stop");
    assert_eq!(count(&path, "SELECT count(*) FROM hune_alert_runs"), 0);
    assert_eq!(count(&path, "SELECT count(*) FROM hune_alert_incidents"), 0);
    assert_eq!(count(&path, "SELECT count(*) FROM hune_alert_transitions"), 0);
    // The recovered file takes a new write.
    let mut s = state.session().unwrap();
    let mut tx = s.begin().await.unwrap();
    let st = tx.read_alert("api-errors").await.unwrap();
    tx.apply("api-errors", &opening_run(&st, &alert(), 1_796_126_700_000)).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(count(&path, "SELECT count(*) FROM hune_alert_incidents"), 1);
}

#[tokio::test]
async fn a_process_that_stops_after_the_commit_keeps_the_whole_transaction() {
    let _one = ONE_AT_A_TIME.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.sqlite3");
    let mut child = start_child(&path, "committed");
    wait_ready(&mut child);
    assert!(stopped_by_signal(child.wait().unwrap()));
    // The `-wal` file holds the commit: the file was never checkpointed.
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    assert!(std::fs::metadata(&wal).unwrap().len() > 0);
    let _state = SqliteState::open(&options(&path)).await.unwrap();
    assert_eq!(count(&path, "SELECT count(*) FROM hune_alert_runs"), 1);
    assert_eq!(count(&path, "SELECT count(*) FROM hune_alert_incidents"), 1);
    assert_eq!(count(&path, "SELECT count(*) FROM hune_alert_values"), 2);
    assert_eq!(count(&path, "SELECT count(*) FROM hune_alert_outbox"), 2);
    assert_eq!(count(&path, "SELECT count(*) FROM hune_alert_run_log"), 1);
    let check: String = raw(&path).query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
    assert_eq!(check, "ok");
}

#[tokio::test]
async fn a_process_that_stops_inside_the_second_transaction_keeps_the_first() {
    let _one = ONE_AT_A_TIME.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.sqlite3");
    let mut child = start_child(&path, "second_uncommitted");
    wait_ready(&mut child);
    assert!(stopped_by_signal(child.wait().unwrap()));
    let _state = SqliteState::open(&options(&path)).await.unwrap();
    assert_eq!(count(&path, "SELECT count(*) FROM hune_alert_values"), 2, "the delete was not committed");
    assert_eq!(count(&path, "SELECT count(*) FROM hune_alert_incidents"), 1);
}
