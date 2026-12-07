// SPDX-License-Identifier: MIT OR Apache-2.0
//! The open of the SQLite state file (26.1b, design 4.3 to 4.5): the lock file, the refusal of a file that is not a
//! state file, the refusal of a newer schema, the name of the file, the files that the backend writes, and the
//! end handle of a test.
//!
//! The tests that start a child process are in `sqlite_crash.rs`: see the top of that file.

mod sqlite_support;

use std::path::Path;

use hune_store::sqlite::{APPLICATION_ID, SCHEMA_VERSION};
use hune_store::{SqliteOpenErrorKind, SqliteState};
use rusqlite::Connection;
use sqlite_support::{alert, count, files, open, opening_run, options, raw};

fn lock_path(path: &Path) -> std::path::PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".lock");
    p.into()
}

async fn open_err(path: &Path) -> hune_store::SqliteOpenError {
    SqliteState::open(&options(path)).await.expect_err("the open must fail")
}

// ------------------------------------------------------------------ the lock

#[tokio::test]
async fn a_second_open_of_a_held_file_is_refused_with_the_code_of_the_lock() {
    let fx = open().await;
    let e = open_err(&fx.path).await;
    assert_eq!(e.kind, SqliteOpenErrorKind::Locked, "{e}");
    assert_eq!(e.code(), "alert_state.sqlite.locked");
    assert_eq!(e.key, "alerting.state_path");
    assert!(e.message.contains(&fx.path.display().to_string()), "{e}");
    // The text of the holder is in the lock file and in the message: the process number.
    assert!(e.message.contains(&std::process::id().to_string()), "{e}");
    // The lock stays with the last owner of the state, also a session.
    let session = fx.state.session().unwrap();
    let path = fx.path.clone();
    let dir = fx.dir;
    drop(fx.state);
    assert_eq!(open_err(&path).await.kind, SqliteOpenErrorKind::Locked);
    drop(session);
    // The last drop releases the lock, and a new open takes it.
    let again = SqliteState::open(&options(&path)).await.expect("the lock is free");
    drop(again);
    drop(dir);
}

#[tokio::test]
async fn the_key_of_the_error_names_the_default_file_of_a_volume() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join(".hune")).unwrap();
    let path = dir.path().join(".hune").join("state.sqlite3");
    let state = SqliteState::open(&options(&path)).await.unwrap();
    let e = open_err(&path).await;
    assert_eq!((e.kind, e.key), (SqliteOpenErrorKind::Locked, "storage.volume.path"));
    assert!(e.message.starts_with("storage.volume.path = "), "{e}");
    // The checks of the schema name the same key.
    let mut s = state.session().unwrap();
    raw(&path).execute_batch("UPDATE hune_meta SET version = 99, min_reader = 99").unwrap();
    let w = s.check_window().await.unwrap_err();
    assert_eq!(w.key, "storage.volume.path");
    assert!(w.message.starts_with("storage.volume.path: "), "{}", w.message);
    drop(s);
    drop(state);
    let e = open_err(&path).await;
    assert_eq!((e.kind, e.key), (SqliteOpenErrorKind::Refused, "storage.volume.path"));
    assert!(e.message.starts_with("storage.volume.path"), "{e}");
    // A file of another application in the place of the default file.
    let other = dir.path().join(".hune").join("other").join("state.sqlite3");
    std::fs::create_dir_all(other.parent().unwrap()).unwrap();
    std::fs::write(
        &other,
        b"not a database but longer than the header of one, it is a text of some length. ".repeat(3),
    )
    .unwrap();
    let e = open_err(&other).await;
    assert_eq!((e.kind, e.key), (SqliteOpenErrorKind::Refused, "alerting.state_path"));
}

#[tokio::test]
async fn the_end_handle_of_a_test_sets_a_flag_and_the_real_one_is_the_abort() {
    let fx = open().await;
    let s = fx.state.session().unwrap();
    let _ = s.end_handle();
    let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let end = hune_store::sqlite::SqliteEnd::flag(flag.clone());
    std::thread::spawn(move || end.end()).join().unwrap();
    assert!(flag.load(std::sync::atomic::Ordering::SeqCst));
}

// ------------------------------------------------------------------ a file that is not a state file

fn hash_of(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap()
}

/// The dir after a refused open: the file did not change, and there is no `-wal` or `-shm` file.
fn assert_untouched(dir: &Path, name: &str, before: &[u8]) {
    assert_eq!(hash_of(&dir.join(name)), before, "Hune never changes a file that it refuses");
    let got = files(dir);
    let allowed = [name.to_owned(), format!("{name}.lock")];
    assert!(got.iter().all(|f| allowed.contains(f)), "{got:?}");
}

#[tokio::test]
async fn a_sqlite_file_of_another_application_is_refused_and_not_changed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("other.db");
    {
        let c = Connection::open(&path).unwrap();
        c.execute_batch(
            "CREATE TABLE customers (id INTEGER PRIMARY KEY, name TEXT); INSERT INTO customers VALUES (1, 'x')",
        )
        .unwrap();
    }
    let before = hash_of(&path);
    let e = open_err(&path).await;
    assert_eq!(e.kind, SqliteOpenErrorKind::Refused, "{e}");
    assert_eq!(e.code(), "alert_state.schema.refused");
    assert!(e.message.contains("not a state file of Hune") && e.message.contains(&path.display().to_string()), "{e}");
    assert_untouched(dir.path(), "other.db", &before);
    // The check does not leave the lock.
    let again = open_err(&path).await;
    assert_eq!(again.kind, SqliteOpenErrorKind::Refused);
}

#[tokio::test]
async fn a_file_with_another_application_id_and_no_table_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("other.db");
    {
        let c = Connection::open(&path).unwrap();
        c.execute_batch("PRAGMA application_id = 1234; PRAGMA user_version = 7; CREATE TABLE t (a)").unwrap();
    }
    let before = hash_of(&path);
    assert_eq!(open_err(&path).await.kind, SqliteOpenErrorKind::Refused);
    assert_untouched(dir.path(), "other.db", &before);
}

#[tokio::test]
async fn a_file_that_is_not_a_database_is_refused_and_not_changed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.txt");
    std::fs::write(&path, b"This is not a database, it is a long text file of more than one hundred bytes. ".repeat(4))
        .unwrap();
    let before = hash_of(&path);
    let e = open_err(&path).await;
    assert_eq!(e.kind, SqliteOpenErrorKind::Refused, "{e}");
    assert_untouched(dir.path(), "notes.txt", &before);
}

#[tokio::test]
async fn an_empty_file_is_a_new_state_file_and_a_directory_is_unavailable() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("empty.db");
    std::fs::write(&path, b"").unwrap();
    let state = SqliteState::open(&options(&path)).await.expect("an empty file is new");
    assert_eq!(count(&path, "PRAGMA application_id"), i64::from(APPLICATION_ID));
    drop(state);
    // A directory in place of the file.
    let sub = dir.path().join("a-directory");
    std::fs::create_dir(&sub).unwrap();
    let e = open_err(&sub).await;
    assert_eq!(e.kind, SqliteOpenErrorKind::Unavailable, "{e}");
    assert_eq!(e.code(), "alert_state.sqlite.unavailable");
    // A directory that does not exist.
    let e = open_err(&dir.path().join("nothing").join("state.sqlite3")).await;
    assert_eq!(e.kind, SqliteOpenErrorKind::Unavailable, "{e}");
    assert!(e.message.contains("alerting.state_path"), "{e}");
}

#[tokio::test]
async fn a_state_file_with_a_version_that_the_header_contradicts_is_refused() {
    let fx = open().await;
    let (path, dir) = (fx.path.clone(), fx.dir);
    drop(fx.state);
    raw(&path).execute_batch(&format!("PRAGMA user_version = {}", SCHEMA_VERSION - 1)).unwrap();
    let e = open_err(&path).await;
    assert_eq!(e.kind, SqliteOpenErrorKind::Refused, "{e}");
    assert!(e.message.contains("user_version"), "{e}");
    drop(dir);
}

// ------------------------------------------------------------------ a newer schema

async fn closed_file_at_version(version: i32, min_reader: i32) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.sqlite3");
    drop(SqliteState::open(&options(&path)).await.unwrap());
    raw(&path)
        .execute_batch(&format!(
            "UPDATE hune_meta SET version = {version}, min_reader = {min_reader}; PRAGMA user_version = {version}"
        ))
        .unwrap();
    (dir, path)
}

#[tokio::test]
async fn a_file_of_a_newer_schema_that_this_binary_cannot_read_is_refused_and_not_changed() {
    for (version, k) in [(SCHEMA_VERSION + 1, SCHEMA_VERSION + 1), (SCHEMA_VERSION + 4, SCHEMA_VERSION + 2)] {
        let (dir, path) = closed_file_at_version(version, k).await;
        let before = hash_of(&path);
        let e = open_err(&path).await;
        assert_eq!(e.kind, SqliteOpenErrorKind::Refused, "{e}");
        assert!(e.message.contains(&format!("min_reader {k}")) && e.message.contains("alerting.state_path"), "{e}");
        assert_eq!(hash_of(&path), before);
        drop(dir);
    }
}

#[tokio::test]
async fn a_file_of_a_newer_schema_inside_the_window_opens() {
    // K <= M <= N: a newer binary wrote the file with only additions.
    let (dir, path) = closed_file_at_version(SCHEMA_VERSION + 1, SCHEMA_VERSION).await;
    let state = SqliteState::open(&options(&path)).await.expect("inside the window");
    let mut s = state.session().unwrap();
    s.check_window().await.unwrap();
    drop(s);
    // The open does not lower the version row.
    assert_eq!(count(&path, "SELECT version FROM hune_meta"), i64::from(SCHEMA_VERSION + 1));
    drop(dir);
}

#[tokio::test]
async fn a_file_with_a_missing_window_column_value_is_refused_as_partial() {
    let (dir, path) = closed_file_at_version(SCHEMA_VERSION, MIN).await;
    raw(&path).execute_batch("UPDATE hune_meta SET min_reader = NULL").unwrap();
    let e = open_err(&path).await;
    assert_eq!(e.kind, SqliteOpenErrorKind::Refused, "{e}");
    assert!(e.message.contains("min_reader"), "{e}");
    drop(dir);
}

const MIN: i32 = hune_store::sqlite::MIN_READER;

// ------------------------------------------------------------------ the name of the file and the files that it makes

#[tokio::test]
async fn a_path_that_starts_with_file_is_a_file_name_and_never_a_uri() {
    let dir = tempfile::tempdir().unwrap();
    let old = std::env::current_dir().unwrap();
    std::env::set_current_dir(dir.path()).unwrap();
    // With `SQLITE_OPEN_URI`, this name would open an in-memory database and make no file.
    let name = "file:state.db?mode=memory&cache=shared";
    let result = SqliteState::open(&options(Path::new(name))).await;
    std::env::set_current_dir(old).unwrap();
    let state = result.expect("a file name that has a colon and a query");
    drop(state);
    assert_eq!(
        files(dir.path()),
        [name.to_owned(), format!("{name}-shm"), format!("{name}-wal"), format!("{name}.lock")]
            .into_iter()
            .filter(|f| dir.path().join(f).exists())
            .collect::<Vec<_>>()
    );
    assert!(dir.path().join(name).exists());
    assert!(std::fs::metadata(dir.path().join(name)).unwrap().len() > 0);
}

#[tokio::test]
async fn the_backend_writes_only_the_database_the_log_the_shared_memory_and_the_lock_file() {
    let fx = open().await;
    let mut s = fx.state.session().unwrap();
    let mut tx = s.begin().await.unwrap();
    let st = tx.read_alert("api-errors").await.unwrap();
    tx.apply("api-errors", &opening_run(&st, &alert(), 1_796_126_700_000)).await.unwrap();
    tx.commit().await.unwrap();
    s.after_retention().await.unwrap();
    // Sorting and a big read use memory, never a temporary file (`SQLITE_TEMP_STORE=3`).
    let _ = fx.state.alert_incident_rows(&incident_query()).await.unwrap();
    let got = files(fx.dir.path());
    let allowed = ["state.sqlite3", "state.sqlite3-shm", "state.sqlite3-wal", "state.sqlite3.lock"];
    assert!(got.iter().all(|f| allowed.contains(&f.as_str())), "{got:?}");
    assert!(got.contains(&"state.sqlite3".to_owned()) && got.contains(&"state.sqlite3.lock".to_owned()), "{got:?}");
    // The lock file has the mode 0600, and the database file has no right for the others.
    use std::os::unix::fs::PermissionsExt;
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&lock_path(&fx.path)), 0o600);
    assert_eq!(mode(&fx.path), 0o600);
}

fn incident_query() -> hune_store::state::types::IncidentQuery {
    hune_store::state::types::IncidentQuery {
        uid: None,
        uids: None,
        kind: None,
        open: None,
        order: hune_store::state::types::IncidentOrder::Opened,
        range: None,
        after: None,
        now: sqlite_support::ms(1_796_126_700_000),
        skip: 0,
        limit: 10,
    }
}
