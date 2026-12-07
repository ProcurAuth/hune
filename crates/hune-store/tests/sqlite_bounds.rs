// SPDX-License-Identifier: MIT OR Apache-2.0
//! The bounds and the concurrency of the SQLite state backend (design 4.3, 4.4): the bound of a statement with the
//! interrupt handle, the single writer behind the async gate, the readers that go on during a write, and the
//! cancel of a call.

mod sqlite_support;

use std::time::{Duration, Instant};

use hune_store::StoreError;
use hune_store::state::StateError;
use hune_store::state::types::{NewSilence, SilenceCreated, SilenceScope};
use sqlite_support::{alert, count, ms, open, opening_run};

/// A statement that runs until the bound of the test interrupts it.
const FOREVER: &str = "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c) SELECT count(*) FROM c";

fn silence(n: u8) -> NewSilence {
    NewSilence {
        id: hune_store::state::types::id_text(sqlite_support::id(n)),
        scope: SilenceScope::Alert { uid: "a1".to_owned(), series: None },
        starts_at: ms(1_000_000),
        ends_at: ms(9_000_000),
        note: "n".to_owned(),
        created_by: "u".to_owned(),
        created_at: ms(1_000_000),
    }
}

#[test]
fn the_constants_of_the_bounds_are_the_values_of_the_design() {
    assert_eq!(hune_store::sqlite::READERS, 2);
    assert_eq!(hune_store::sqlite::STATEMENT_TIMEOUT, Duration::from_secs(10));
    assert_eq!(hune_store::sqlite::MAINTENANCE_TIMEOUT, Duration::from_secs(60));
    assert_eq!(hune_store::sqlite::VACUUM_PAGES, 4096);
}

#[tokio::test]
async fn a_read_that_runs_too_long_is_interrupted_and_the_reader_is_free_again() {
    let fx = open().await;
    fx.state.set_statement_timeout(Duration::from_millis(150));
    let start = Instant::now();
    let e = fx.state.test_read(FOREVER).await.unwrap_err();
    assert!(start.elapsed() < Duration::from_secs(5), "the bound stops the statement");
    match e {
        StoreError::Unavailable(text) => assert!(text.contains("interrupt"), "{text}"),
        other => panic!("{other:?}"),
    }
    // The next reads on every reader work: the interrupt did not reach them.
    for _ in 0..6 {
        assert_eq!(fx.state.test_read("SELECT 41 + 1").await.unwrap(), 42);
    }
    // Two reads in parallel, each with its own bound.
    let (a, b) = tokio::join!(fx.state.test_read(FOREVER), fx.state.test_read(FOREVER));
    assert!(a.is_err() && b.is_err());
    assert_eq!(fx.state.test_read("SELECT 1").await.unwrap(), 1);
}

#[tokio::test]
async fn a_write_of_a_route_that_runs_too_long_is_interrupted_and_the_writer_is_free_again() {
    let fx = open().await;
    fx.state.set_statement_timeout(Duration::from_millis(150));
    let e = fx.state.test_write(&format!("{FOREVER};")).await.unwrap_err();
    assert!(matches!(e, StoreError::Unavailable(ref t) if t.contains("interrupt")), "{e:?}");
    fx.state.set_statement_timeout(Duration::from_secs(10));
    match fx.state.alert_silence_create(&silence(1), 10, 10).await.unwrap() {
        SilenceCreated::Written(row) => assert_eq!(row.id, silence(1).id),
        other => panic!("{other:?}"),
    }
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_silences"), 1);
}

#[tokio::test]
async fn a_statement_of_the_leader_that_runs_too_long_gives_the_class_57014_and_the_drop_rolls_back() {
    let fx = open().await;
    let mut s = fx.state.session().unwrap();
    let mut tx = s.begin().await.unwrap();
    let st = tx.read_alert("api-errors").await.unwrap();
    tx.apply("api-errors", &opening_run(&st, &alert(), 1_796_126_700_000)).await.unwrap();
    fx.state.set_statement_timeout(Duration::from_millis(150));
    let e = tx.test_exec(&format!("{FOREVER};")).await.unwrap_err();
    assert_eq!(e.sqlstate(), Some("57014"), "{e:?}");
    assert!(e.is_retryable() && !e.ends_session(), "{e:?}");
    // An interrupted read leaves the transaction open: the leader drops it, and the drop rolls back (26.12 rule 1).
    fx.state.set_statement_timeout(Duration::from_secs(10));
    tx.read_alert("api-errors").await.unwrap();
    drop(tx);
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_incidents"), 0);
    // An interrupted write: SQLite rolls the whole transaction back, and the transaction is over.
    let mut tx = s.begin().await.unwrap();
    let st = tx.read_alert("api-errors").await.unwrap();
    tx.apply("api-errors", &opening_run(&st, &alert(), 1_796_126_700_000)).await.unwrap();
    fx.state.set_statement_timeout(Duration::from_millis(150));
    let long_write = "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 1000000000) \
                      INSERT INTO hune_alert_values SELECT 'a9', x, 'k=1', 1.0, NULL FROM c";
    let e = tx.test_exec(long_write).await.unwrap_err();
    assert_eq!(e.sqlstate(), Some("57014"), "{e:?}");
    fx.state.set_statement_timeout(Duration::from_secs(10));
    let e = tx.read_alert("api-errors").await.unwrap_err();
    assert!(matches!(e, StateError::Db { broken: false, .. }), "{e:?}");
    assert!(tx.commit().await.is_err(), "a commit of an ended transaction fails");
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_incidents"), 0);
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_values"), 0);
    // The session starts a new transaction, and that one commits.
    let mut tx = s.begin().await.unwrap();
    let st = tx.read_alert("api-errors").await.unwrap();
    tx.apply("api-errors", &opening_run(&st, &alert(), 1_796_126_700_000)).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_incidents"), 1);
}

#[tokio::test]
async fn a_route_write_waits_for_the_transaction_of_the_leader_and_never_runs_inside_it() {
    let fx = open().await;
    let mut s = fx.state.session().unwrap();
    let mut tx = s.begin().await.unwrap();
    tx.test_exec("INSERT INTO hune_alert_channel_targets VALUES ('ops', '1', 'L', 'u', 1)").await.unwrap();
    let state = fx.state.clone();
    let write = tokio::spawn(async move { state.alert_silence_create(&silence(1), 10, 10).await });
    let target = {
        let state = fx.state.clone();
        tokio::spawn(async move {
            state
                .alert_channel_target_set(&hune_store::state::types::ChannelTarget {
                    channel: "chat".to_owned(),
                    target_id: "123".to_owned(),
                    target_label: "L".to_owned(),
                    changed_by: "u".to_owned(),
                    changed_at: ms(5),
                })
                .await
        })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!write.is_finished() && !target.is_finished(), "the writes of the routes wait on the gate");
    // The reads of the routes go on during the transaction, and they see the committed rows only.
    assert_eq!(fx.state.alert_channel_targets(&["ops".to_owned()]).await.unwrap().len(), 0);
    assert!(fx.state.alert_leader().await.unwrap().locked);
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_silences"), 0);
    tx.commit().await.unwrap();
    let done = tokio::time::timeout(Duration::from_secs(5), write).await.expect("the write goes on").unwrap();
    assert!(matches!(done.unwrap(), SilenceCreated::Written(_)));
    tokio::time::timeout(Duration::from_secs(5), target).await.unwrap().unwrap().unwrap();
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_silences"), 1);
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_channel_targets"), 2);
    // The next transaction of the leader waits for a write of a route that is running, and then starts.
    let mut tx = s.begin().await.unwrap();
    assert_eq!(tx.open_incidents().await.unwrap(), 0);
}

#[tokio::test]
async fn a_dropped_transaction_gives_the_writer_back_and_the_drop_waits_for_the_rollback() {
    let fx = open().await;
    let mut s = fx.state.session().unwrap();
    for _ in 0..20 {
        let mut tx = s.begin().await.unwrap();
        tx.test_exec("INSERT INTO hune_alert_channel_targets VALUES ('ops', '1', 'L', 'u', 1)").await.unwrap();
        drop(tx);
        // A route write started at once after the drop sees the rollback done: it takes the writer.
        let t = fx
            .state
            .alert_channel_target_set(&hune_store::state::types::ChannelTarget {
                channel: "ops".to_owned(),
                target_id: "2".to_owned(),
                target_label: "L2".to_owned(),
                changed_by: "u".to_owned(),
                changed_at: ms(9),
            })
            .await
            .unwrap();
        assert_eq!(t.target_id, "2");
        raw_delete(&fx.path);
    }
}

fn raw_delete(path: &std::path::Path) {
    sqlite_support::raw(path).execute_batch("DELETE FROM hune_alert_channel_targets").unwrap();
}

#[tokio::test]
async fn a_cancelled_call_leaves_the_writer_in_a_clean_state() {
    let fx = open().await;
    let mut s = fx.state.session().unwrap();
    let mut tx = s.begin().await.unwrap();
    let st = tx.read_alert("api-errors").await.unwrap();
    let writes = opening_run(&st, &alert(), 1_796_126_700_000);
    // The future of the call drops at once: the blocking task may still run, and the transaction stays usable.
    let cancelled = tokio::time::timeout(Duration::ZERO, tx.apply("api-errors", &writes)).await;
    drop(cancelled);
    drop(tx);
    // The transaction was never committed, so nothing is in the file, and the next one starts clean.
    let mut tx = s.begin().await.unwrap();
    let st = tx.read_alert("api-errors").await.unwrap();
    assert!(st.incidents.is_empty());
    drop(tx);
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_incidents"), 0);
    // A read that is cancelled frees its reader.
    for _ in 0..10 {
        let r = tokio::time::timeout(Duration::ZERO, fx.state.test_read("SELECT 1")).await;
        drop(r);
    }
    assert_eq!(fx.state.test_read("SELECT 7").await.unwrap(), 7);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn many_reads_and_writes_in_parallel_all_finish_with_the_right_counts() {
    let fx = open().await;
    let mut tasks = Vec::new();
    for n in 1..=40u8 {
        let state = fx.state.clone();
        tasks.push(tokio::spawn(async move {
            let created = state.alert_silence_create(&silence(n), 1_000, 1_000).await.unwrap();
            assert!(matches!(created, SilenceCreated::Written(_)));
            for _ in 0..5 {
                assert_eq!(state.test_read("SELECT 1").await.unwrap(), 1);
            }
        }));
    }
    for t in tasks {
        t.await.unwrap();
    }
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_silences"), 40);
    // A leader transaction among the writes of the routes.
    let mut s = fx.state.session().unwrap();
    let writer = {
        let state = fx.state.clone();
        tokio::spawn(async move {
            for n in 41..=60u8 {
                state.alert_silence_create(&silence(n), 1_000, 1_000).await.unwrap();
            }
        })
    };
    for _ in 0..20 {
        let mut tx = s.begin().await.unwrap();
        tx.test_exec("INSERT INTO hune_alert_run_log VALUES ('a1', abs(random() % 1000000000), 1, 'decided', NULL, NULL, 'decided') ON CONFLICT DO NOTHING").await.unwrap();
        tx.commit().await.unwrap();
    }
    writer.await.unwrap();
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_silences"), 60);
}
