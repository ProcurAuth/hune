// SPDX-License-Identifier: MIT OR Apache-2.0
//! The state tables on the lock session of the leader, on a real PostgreSQL server (32.8): the lock and the fence
//! (AL-T12), the write of one run and the round trip of each write of the machine (AL-T14), the retention (AL-T11),
//! the plans of the hot reads (AL-T18) and the state database of `alerting.postgres` (AL-T19).
//!
//! The tests are ignored without a server: run `tests/ci/store-pg.sh`.
#![cfg(feature = "conformance")]

mod pg_support;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hune_core::alert::Severity;
use hune_core::alert::expr::{ConditionItem, Outcome};
use hune_core::alert::state::{
    AlertState, Effect, Incident, IncidentKind, Keys, Leave, LeaveReason, Member, OutboxRow, Pair, RowId, RowKind,
    RowStatus, Run, RunClass, RunLogRow, RunRecord, SeriesRow, SeriesState, StoredValue, Transition, TransitionKind,
    Write, apply_run,
};
use hune_core::etag::Etag;
use hune_core::time::UtcMillis;
use hune_store::postgres::alert_state::{
    LEADER_LOCK_KEY, LockSession, LockTry, RetentionRule, RowWaits, StateBlock, StateError, open_state_pool,
    prepare_state_schema,
};
use hune_store::{SchemaErrorKind, SchemaEvent};
use pg_support::{backend, ca_pem, config, server_name, wrong_ca_pem};

const KEYS: Keys = Keys { group_window_ms: 30_000, repeat_interval_ms: 3_600_000, max_series: 100 };

fn id(n: u8) -> RowId {
    let mut b = [0u8; 16];
    b[6] = 0x70;
    b[8] = 0x80;
    b[15] = n;
    RowId(b)
}

fn ms(n: i64) -> UtcMillis {
    UtcMillis::from_millis(n)
}

/// The test alert: the worked example of 22.23 with `fire_after` = `null`, so a breach opens the incident at once.
fn alert() -> hune_core::alert::CanonicalAlert {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/alerts/api-errors.alert.json"
    ))
    .unwrap();
    let text = text.replace("\"fire_after\": \"3m\"", "\"fire_after\": null");
    hune_core::alert::read_stored_alert(text.as_bytes(), None).expect("valid alert").alert
}

/// A new migrated database and the options of the application role on it.
async fn database() -> (String, hune_store::PgOptions) {
    let name = backend().new_database().await;
    let options = config().options(&name, &config().app_user, &config().app_password, 100);
    (name, options)
}

async fn leader(options: &hune_store::PgOptions) -> LockSession {
    let mut s = LockSession::connect(options, StateBlock::Storage).await.expect("connect");
    assert!(matches!(s.try_lock().await.unwrap(), LockTry::Granted { .. }));
    s
}

async fn count(db: &str, sql: &str) -> i64 {
    let admin = config().admin(db).await;
    admin.client.query_one(sql, &[]).await.unwrap().get(0)
}

#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn al_t12_one_session_holds_the_lock_and_a_session_without_it_writes_nothing() {
    let (db, options) = database().await;
    let mut a = LockSession::connect(&options, StateBlock::Storage).await.unwrap();
    let mut b = LockSession::connect(&options, StateBlock::Storage).await.unwrap();
    let pid = match a.try_lock().await.unwrap() {
        LockTry::Granted { pid } => pid,
        other => panic!("{other:?}"),
    };
    assert_eq!(b.try_lock().await.unwrap(), LockTry::Follower);
    a.check().await.unwrap();
    // A follower has no lock: its first statement fails, and it writes nothing.
    assert_eq!(b.begin().await.err(), Some(StateError::Fence));
    assert_eq!(b.check().await.err(), Some(StateError::Fence));
    // The session of the lock loses its lock: the fence of the next transaction fails and rolls back (26.10 rule 11).
    a.test_statement(&format!("SELECT pg_advisory_unlock({LEADER_LOCK_KEY})")).await.unwrap();
    assert_eq!(a.check().await.err(), Some(StateError::Fence));
    assert_eq!(a.begin().await.err(), Some(StateError::Fence));
    assert_eq!(count(&db, "SELECT count(*) FROM hune_alert_runs").await, 0);
    // The other session takes the lock.
    assert!(matches!(b.try_lock().await.unwrap(), LockTry::Granted { .. }));
    // A leader whose session the server ended cannot commit (26.10 rule 8).
    let admin = config().admin(&db).await;
    let ended = admin
        .client
        .query_one(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = current_database() \
             AND application_name = 'hune-alerting' AND pid <> $1 AND pid IN (SELECT pid FROM pg_locks \
             WHERE locktype = 'advisory' AND granted AND objsubid = 1)",
            &[&pid],
        )
        .await
        .unwrap();
    assert!(ended.get::<_, bool>(0));
    tokio::time::sleep(Duration::from_millis(200)).await;
    let failed = b.begin().await.err().expect("an ended session cannot begin");
    assert!(failed.ends_session(), "{failed:?}");
    assert!(b.is_closed());
    // The lock is free: a new session takes it.
    let mut c = LockSession::connect(&options, StateBlock::Storage).await.unwrap();
    assert!(matches!(c.try_lock().await.unwrap(), LockTry::Granted { .. }));
}

#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn the_lock_session_has_the_settings_of_26_10() {
    let (db, options) = database().await;
    let s = leader(&options).await;
    drop(s);
    let s = leader(&options).await;
    let admin = config().admin(&db).await;
    let row = admin
        .client
        .query_one(
            "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() \
             AND application_name = 'hune-alerting'",
            &[],
        )
        .await
        .unwrap();
    assert_eq!(row.get::<_, i64>(0), 1);
    s.test_statement(
        "DO $$ BEGIN IF current_setting('tcp_user_timeout') <> '10000' OR current_setting('tcp_keepalives_idle') <> '10' \
         OR current_setting('client_connection_check_interval') <> '1s' OR current_setting('TimeZone') <> 'UTC' \
         THEN RAISE EXCEPTION 'settings'; END IF; END $$",
    )
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn the_lock_session_opens_its_own_socket_with_the_settings_of_5_23_and_its_end_handle_frees_the_lock() {
    let (db, options) = database().await;
    // 26.10 rules 2 and 12: Hune opens the socket, with the settings that tokio-postgres gives to its sockets (5.23).
    let mut s = leader(&options).await;
    let (nodelay, keepalive, idle, interval, probes, user) = s.socket_settings().unwrap();
    assert!(nodelay && keepalive);
    assert_eq!((idle, interval, probes), (Duration::from_secs(10), Duration::from_secs(5), 3));
    assert_eq!(user, Some(Duration::from_secs(10)));
    // The end handle ends the session from a plain thread, and the server frees the lock.
    let end = s.end_handle();
    std::thread::spawn(move || end.end()).join().unwrap();
    let held = "SELECT count(*) FROM pg_locks WHERE locktype = 'advisory' AND granted AND objsubid = 1 \
                AND database = (SELECT oid FROM pg_database WHERE datname = current_database())";
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while count(&db, held).await != 0 {
        assert!(std::time::Instant::now() < until, "the server keeps the lock after the end of the session");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(s.begin().await.err().is_some_and(|e| e.ends_session()), "an ended session cannot write");
    drop(s);
    // With TLS, the session checks the certificate of the server against the CA of the block.
    let tls = hune_store::PgOptions {
        sslmode: hune_store::PgSslMode::VerifyFull { ca_pem: ca_pem(), server_name: server_name() },
        ..options.clone()
    };
    let s = leader(&tls).await;
    s.test_statement(
        "DO $$ BEGIN IF NOT (SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid()) \
         THEN RAISE EXCEPTION 'no TLS'; END IF; END $$",
    )
    .await
    .unwrap();
    let end = s.end_handle();
    std::thread::spawn(move || end.end()).join().unwrap();
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while count(&db, held).await != 0 {
        assert!(std::time::Instant::now() < until, "the server keeps the lock after the end of the TLS session");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    drop(s);
    let wrong = hune_store::PgOptions {
        sslmode: hune_store::PgSslMode::VerifyFull { ca_pem: wrong_ca_pem(), server_name: server_name() },
        ..options.clone()
    };
    let e = LockSession::connect(&wrong, StateBlock::Storage).await.err().expect("a wrong CA refuses");
    assert!(e.ends_session() && e.sqlstate().is_none(), "{e:?}");
    // `target_session_attrs` = `read-write`: a server that does not allow writes is refused, as a standby.
    let admin = config().admin("postgres").await;
    admin
        .client
        .batch_execute(&format!("ALTER DATABASE \"{db}\" SET default_transaction_read_only = on"))
        .await
        .unwrap();
    let e = LockSession::connect(&options, StateBlock::Storage).await.err().expect("a read-only server refuses");
    assert!(e.ends_session() && e.sqlstate().is_none(), "{e:?}");
    assert!(e.to_string().contains("does not allow writes"), "{e}");
    admin.client.batch_execute(&format!("ALTER DATABASE \"{db}\" RESET default_transaction_read_only")).await.unwrap();
    leader(&options).await;
    // An address with no server gives the error of the connect.
    let closed = hune_store::PgOptions { port: 9, connect_timeout: Duration::from_secs(1), ..options.clone() };
    let e = LockSession::connect(&closed, StateBlock::Storage).await.err().expect("no server");
    assert!(e.ends_session() && e.sqlstate().is_none(), "{e:?}");
}

#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn the_window_read_on_the_lock_session_refuses_a_schema_outside_the_window() {
    let (db, options) = database().await;
    let mut s = LockSession::connect(&options, StateBlock::Alerting).await.unwrap();
    s.check_window().await.unwrap();
    let admin = config().admin(&db).await;
    // A newer binary moved the window above the schema number of this binary (5.30 rule 2).
    admin.client.batch_execute("UPDATE hune_schema SET version = 7, min_reader = 7").await.unwrap();
    let e = s.check_window().await.unwrap_err();
    assert_eq!(e.kind, SchemaErrorKind::Refused);
    assert_eq!(e.key, "alerting.postgres.database");
    assert!(e.message.starts_with("alerting.postgres.database: the schema number 7 has min_reader 7"), "{}", e.message);
    // A version row with a min_reader above the schema number is partial: a refusal too.
    admin.client.batch_execute("UPDATE hune_schema SET version = 6, min_reader = 99").await.unwrap();
    assert_eq!(s.check_window().await.unwrap_err().kind, SchemaErrorKind::Refused);
}

/// The writes of a run that opens an incident on an alert with no state (26.12).
fn opening_run(state: &AlertState, a: &hune_core::alert::CanonicalAlert, t: i64) -> Vec<Write> {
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

#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn al_t14_the_write_of_one_run_is_one_transaction_and_reads_back() {
    let (db, options) = database().await;
    let mut s = leader(&options).await;
    let a = alert();
    let t = 1_796_126_700_000;
    let writes = {
        let mut tx = s.begin().await.unwrap();
        let state = tx.read_alert("api-errors").await.unwrap();
        assert_eq!(state, AlertState::default());
        let writes = opening_run(&state, &a, t);
        tx.apply("api-errors", &writes).await.unwrap();
        // Before the commit, another session sees no row.
        assert_eq!(count(&db, "SELECT count(*) FROM hune_alert_incidents").await, 0);
        tx.commit().await.unwrap();
        writes
    };
    let mut tx = s.begin().await.unwrap();
    let state = tx.read_alert("api-errors").await.unwrap();
    drop(tx);
    // The run record, the series, the incident, its members, its pairs and its `opened` rows read back as written.
    let run = state.run.clone().expect("run record");
    assert_eq!((run.class, run.effect, run.last_run_at), (RunClass::Decided, Effect::Decided, ms(t)));
    assert_eq!(run.etag, *a.etag());
    assert_eq!(state.series.len(), 1);
    assert_eq!((state.series[0].key.as_str(), state.series[0].state), ("host=a", SeriesState::Firing));
    assert_eq!(state.incidents.len(), 1);
    let oi = &state.incidents[0];
    assert_eq!(
        (oi.incident.kind, oi.incident.level, oi.incident.opened_at),
        (IncidentKind::Firing, Severity::Critical, ms(t))
    );
    for w in &writes {
        match w {
            Write::InsertIncident(i) => assert_eq!(i, &oi.incident),
            Write::PutMember(m) => assert!(oi.members.contains(m), "{m:?}"),
            Write::InsertPair(p) => {
                assert!(oi.pairs.iter().any(|x| x.pair.incident == p.incident && x.pair.channel == p.channel))
            }
            Write::InsertRow(r) => {
                let got = oi.pairs.iter().flat_map(|p| p.rows.iter()).find(|x| x.id == r.id).expect("row");
                assert_eq!(got, r);
                // 25.10: the `opened` row of step 1 is due at the open plus `after` plus the grouping window.
                if r.step == 1 {
                    assert_eq!(r.due_at, ms(t + 30_000));
                } else {
                    assert_eq!(r.due_at, ms(t + 30 * 60_000 + 30_000));
                }
            }
            Write::PutSeries(x) => assert!(state.series.contains(x)),
            _ => {}
        }
    }
    // The pairs of the next run read the `next_seq` of the write.
    assert!(oi.pairs.iter().all(|p| p.pair.next_seq == 1 && p.rows.len() == 1));
    assert_eq!(count(&db, "SELECT count(*) FROM hune_alert_values").await, 2);
    assert_eq!(count(&db, "SELECT count(*) FROM hune_alert_run_log").await, 1);
    let transitions = writes.iter().filter(|w| matches!(w, Write::InsertTransition(_))).count() as i64;
    assert_eq!(count(&db, "SELECT count(*) FROM hune_alert_transitions").await, transitions);
    // The reads of the start of a leader (26.11 rules 1 and 2).
    let mut tx = s.begin().await.unwrap();
    let rows = tx.run_rows().await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].uid.as_str(), rows[0].etag, rows[0].next_run_at), ("api-errors", *a.etag(), ms(t + 60_000)));
    assert_eq!(tx.uids_with_state().await.unwrap(), vec!["api-errors".to_owned()]);
    assert_eq!(tx.open_incidents().await.unwrap(), 1);
    drop(tx);
    let g = s.gauges(system(t + 40_000)).await.unwrap();
    assert_eq!((g.firing, g.error, g.members, g.pending), (1, 0, 1, 2));
    // The `opened` row of step 1 is due at t + 30 s; the row of step 2 is not due yet.
    assert_eq!(g.oldest_due, Some(ms(t + 30_000)));
}

#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn each_write_of_the_machine_reads_back_and_a_missing_row_is_an_error() {
    let (db, options) = database().await;
    let mut s = leader(&options).await;
    let uid = "a1";
    let e = Etag::of(b"x");
    let (inc, row) = (id(1), id(2));
    let incident = Incident {
        id: inc,
        kind: IncidentKind::Error,
        level: Severity::Warning,
        opened_at: ms(1_000),
        closed_at: None,
    };
    let failure = hune_core::alert::state::RunFailure {
        code: "timeout".to_owned(),
        fault_ref: Some("A".to_owned()),
        reason: "Query A failed: timeout".to_owned(),
    };
    let series = SeriesRow {
        kind: IncidentKind::Error,
        key: "run".to_owned(),
        state: SeriesState::Clearing,
        level: Severity::Warning,
        breach_since: ms(1_000),
        clear_since: Some(ms(2_000)),
        last_value: None,
        failure: Some(failure.clone()),
    };
    let member = Member {
        incident: inc,
        key: "run".to_owned(),
        level: Severity::Warning,
        last_value: None,
        failure: Some(failure.clone()),
        joined_at: ms(1_000),
        left: None,
    };
    let pair = Pair {
        incident: inc,
        channel: "ops".to_owned(),
        dest: "1103456789012345678".to_owned(),
        dest_label: Some("Ops \u{203a} #alerts".to_owned()),
        step: 2,
        created_at: ms(1_000),
        repeat_from: None,
        next_seq: 1,
    };
    let outbox = OutboxRow {
        id: row,
        incident: inc,
        channel: "ops".to_owned(),
        dest: "1103456789012345678".to_owned(),
        seq: 0,
        kind: RowKind::Opened,
        step: 2,
        level: Severity::Warning,
        word: None,
        status: RowStatus::Pending,
        created_at: ms(1_000),
        due_at: ms(31_000),
        attempts: 0,
        first_attempt_at: None,
        last_attempt_at: None,
        final_failure: false,
        detail: None,
        finished_at: None,
    };
    let record = RunRecord {
        etag: e,
        last_run_at: ms(2_000),
        duration_ms: 7,
        class: RunClass::Error,
        code: Some("timeout".to_owned()),
        fault_ref: Some("A".to_owned()),
        reason: Some("Query A failed: timeout".to_owned()),
        effect: Effect::Error,
        last_decided_at: Some(ms(500)),
        failing_since: Some(ms(1_000)),
        items: Some(3),
        in_breach: 1,
        firing: 0,
        clearing: 2,
        worst: Some(hune_core::alert::state::Worst { key: "host=a".to_owned(), value: -0.5, level: None }),
        next_run_at: ms(62_000),
        instance: id(99),
    };
    let writes = vec![
        Write::PutSeries(series.clone()),
        Write::InsertIncident(incident.clone()),
        Write::PutMember(member.clone()),
        Write::InsertPair(pair.clone()),
        Write::InsertRow(outbox.clone()),
        Write::SetNextSeq {
            incident: inc,
            channel: "ops".to_owned(),
            dest: "1103456789012345678".to_owned(),
            next_seq: 5,
        },
        Write::SetRepeatFrom {
            incident: inc,
            channel: "ops".to_owned(),
            dest: "1103456789012345678".to_owned(),
            repeat_from: ms(1_500),
        },
        Write::SetDue { row, due_at: ms(40_000) },
        Write::SetIncidentLevel { incident: inc, level: Severity::Critical },
        Write::InsertTransition(Transition {
            id: id(3),
            incident: inc,
            at: ms(2_000),
            kind: TransitionKind::Join,
            key: Some("run".to_owned()),
            channel: None,
            message: None,
            detail: None,
        }),
        Write::InsertTransition(Transition {
            id: id(4),
            incident: inc,
            at: ms(2_000),
            kind: TransitionKind::MessageCreated,
            key: None,
            channel: Some("ops".to_owned()),
            message: Some(row),
            detail: Some("opened".to_owned()),
        }),
        Write::InsertValue(StoredValue { at: ms(2_000), key: String::new(), value: 1.25, level: Some(Severity::Info) }),
        Write::PutRunRecord(record.clone()),
        Write::InsertRunLog(RunLogRow {
            run_at: ms(2_000),
            duration_ms: 7,
            class: RunClass::Error,
            code: Some("timeout".to_owned()),
            fault_ref: Some("A".to_owned()),
            effect: Effect::Error,
        }),
    ];
    let mut tx = s.begin().await.unwrap();
    tx.apply(uid, &writes).await.unwrap();
    tx.commit().await.unwrap();
    let mut tx = s.begin().await.unwrap();
    let state = tx.read_alert(uid).await.unwrap();
    drop(tx);
    assert_eq!(state.run, Some(record));
    assert_eq!(state.series, vec![series]);
    assert_eq!(state.incidents.len(), 1);
    let oi = &state.incidents[0];
    assert_eq!(oi.incident, Incident { level: Severity::Critical, ..incident });
    assert_eq!(oi.members, vec![member.clone()]);
    assert_eq!(oi.pairs[0].pair, Pair { next_seq: 5, repeat_from: Some(ms(1_500)), ..pair });
    assert_eq!(oi.pairs[0].rows, vec![OutboxRow { due_at: ms(40_000), ..outbox.clone() }]);
    // The leave, the end of the row, the close and the removals.
    let left = Member { left: Some(Leave { at: ms(3_000), reason: LeaveReason::Deleted }), ..member };
    let mut tx = s.begin().await.unwrap();
    tx.apply(
        uid,
        &[
            Write::PutMember(left.clone()),
            Write::EndRow {
                row,
                status: RowStatus::Cancelled,
                detail: Some("incident_closed".to_owned()),
                finished_at: ms(3_000),
                final_failure: false,
            },
            Write::CloseIncident { incident: inc, closed_at: ms(3_000) },
            Write::RemoveSeries { kind: IncidentKind::Error, key: "run".to_owned() },
            Write::RemoveRunRecord,
        ],
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let mut tx = s.begin().await.unwrap();
    assert_eq!(tx.read_alert(uid).await.unwrap(), AlertState::default());
    // A write whose row is not there is a change outside the leader: the transaction fails.
    let e = tx
        .apply(
            uid,
            &[Write::EndRow {
                row,
                status: RowStatus::Sent,
                detail: None,
                finished_at: ms(4_000),
                final_failure: false,
            }],
        )
        .await
        .unwrap_err();
    assert!(matches!(e, StateError::Corrupt(_)), "{e:?}");
    drop(tx);
    assert_eq!(count(&db, "SELECT count(*) FROM hune_alert_members WHERE left_at IS NOT NULL").await, 1);
    assert_eq!(
        count(&db, "SELECT count(*) FROM hune_alert_incidents WHERE closed_at IS NOT NULL AND open_key IS NULL").await,
        1
    );
    // A second open incident of one kind breaks the unique key: an error of the class 23 (26.12 rule 4).
    let mut tx = s.begin().await.unwrap();
    let twice = [
        Write::InsertIncident(Incident { id: id(10), closed_at: None, ..incident.clone() }),
        Write::InsertIncident(Incident { id: id(11), closed_at: None, ..incident }),
    ];
    let e = tx.apply(uid, &twice).await.unwrap_err();
    assert!(e.is_integrity() && !e.ends_session(), "{e:?}");
}

/// A new id from a counter: the ids of `id` stop at 255.
fn counted(n: &mut u32) -> RowId {
    *n += 1;
    let mut b = id(0).0;
    b[12..16].copy_from_slice(&n.to_be_bytes());
    RowId(b)
}

#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn the_rows_of_a_run_of_2500_series_go_in_batches_and_read_back() {
    let (db, options) = database().await;
    let mut s = leader(&options).await;
    let a = alert();
    let keys = Keys { max_series: 2_500, ..KEYS };
    let mut n = 0u32;
    // Two decided runs: the first opens the incident with 2,500 members, the second changes each value.
    for (k, t) in [(0.0, 1_796_126_700_000), (1.0, 1_796_126_760_000)] {
        let run = Run {
            alert: a.alert(),
            etag: a.etag(),
            t: ms(t),
            duration_ms: 12,
            next_run_at: ms(t + 60_000),
            instance: id(99),
        };
        let items: Vec<ConditionItem> = (0..2_500)
            .map(|i| ConditionItem {
                key: format!("host=h{i:04}"),
                value: 25.0 + f64::from(i) + k,
                breach: true,
                level: Some(Severity::Critical),
            })
            .collect();
        let mut tx = s.begin().await.unwrap();
        let state = tx.read_alert("api-errors").await.unwrap();
        let writes = apply_run(&state, &run, &Outcome::Decided(items), &keys, &mut || counted(&mut n));
        tx.apply("api-errors", &writes).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = s.begin().await.unwrap();
        let state = tx.read_alert("api-errors").await.unwrap();
        drop(tx);
        // Each written row reads back as the machine gave it.
        for w in &writes {
            match w {
                Write::PutSeries(x) => assert!(state.series.contains(x), "{x:?}"),
                Write::PutMember(m) => assert!(state.incidents[0].members.contains(m), "{m:?}"),
                _ => {}
            }
        }
        assert_eq!(state.series.len(), 2_500);
        assert_eq!(state.incidents[0].members.len(), 2_500);
        assert!(state.series.iter().all(|x| x.last_value == Some(25.0 + k + x.key[6..].parse::<f64>().unwrap())));
    }
    assert_eq!(count(&db, "SELECT count(*) FROM hune_alert_values").await, 5_000);
    assert_eq!(count(&db, "SELECT count(*) FROM hune_alert_transitions WHERE kind = 'join'").await, 2_500);
    // One key two times: the second write of the key goes in a second statement, so the list acts as one statement for
    // each write, in its order.
    let mut tx = s.begin().await.unwrap();
    let state = tx.read_alert("api-errors").await.unwrap();
    let first = state.series[0].clone();
    let twice = [
        Write::PutSeries(SeriesRow { last_value: Some(1.5), ..first.clone() }),
        Write::PutSeries(SeriesRow { last_value: Some(2.5), ..first.clone() }),
    ];
    tx.apply("api-errors", &twice).await.unwrap();
    tx.commit().await.unwrap();
    let mut tx = s.begin().await.unwrap();
    let state = tx.read_alert("api-errors").await.unwrap();
    assert_eq!(state.series.iter().find(|x| x.key == first.key).unwrap().last_value, Some(2.5));
    // A removal of a row that is not there fails the transaction, also in a batch.
    let gone = [
        Write::RemoveSeries { kind: IncidentKind::Firing, key: first.key.clone() },
        Write::RemoveSeries { kind: IncidentKind::Firing, key: "host=none".to_owned() },
    ];
    let e = tx.apply("api-errors", &gone).await.unwrap_err();
    assert!(matches!(e, StateError::Corrupt(_)), "{e:?}");
}

fn system(t: i64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(t as u64)
}

/// One delete batch of a rule in one transaction.
async fn batch(s: &mut LockSession, cutoff: SystemTime, rule: RetentionRule, limit: i64) -> u64 {
    let mut tx = s.begin().await.unwrap();
    let n = tx.retention_batch(rule, cutoff, limit).await.unwrap();
    tx.commit().await.unwrap();
    n
}

#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn al_t11_the_retention_deletes_old_rows_in_batches_and_keeps_the_rows_of_26_9() {
    let (db, options) = database().await;
    let admin = config().admin(&db).await;
    // 2,500 old values and 10 new ones; 3 old run log rows; transitions of an old closed incident.
    admin
        .client
        .batch_execute(
            "INSERT INTO hune_alert_values SELECT 'a1', timestamptz '2026-01-01' + n * interval '1 second', 'k=' || n, 1, NULL \
               FROM generate_series(1, 2500) n;
             INSERT INTO hune_alert_values SELECT 'a1', timestamptz '2026-06-01' + n * interval '1 second', 'k=' || n, 1, NULL \
               FROM generate_series(1, 10) n;
             INSERT INTO hune_alert_run_log SELECT 'a1', timestamptz '2026-01-01' + n * interval '1 second', 1, 'decided', NULL, NULL, 'decided' \
               FROM generate_series(1, 3) n;
             -- I1: closed long ago, with children. I2: closed long ago, with a pending row. I3: open.
             INSERT INTO hune_alert_incidents VALUES
               ('00000000-0000-7000-8000-000000000001', 'a1', 'firing', 'info', '2026-01-01', '2026-01-02', NULL),
               ('00000000-0000-7000-8000-000000000002', 'a2', 'firing', 'info', '2026-01-01', '2026-01-02', NULL),
               ('00000000-0000-7000-8000-000000000003', 'a3', 'firing', 'info', '2026-01-01', NULL, 'a3|firing');
             INSERT INTO hune_alert_members VALUES
               ('00000000-0000-7000-8000-000000000001', 'k=1', 'info', 1, NULL, NULL, NULL, '2026-01-01', '2026-01-02', 'recovered');
             INSERT INTO hune_alert_incident_channels (incident_id, channel, step, created_at, repeat_from, next_seq) VALUES
               ('00000000-0000-7000-8000-000000000001', 'ops', 1, '2026-01-01', NULL, 1),
               ('00000000-0000-7000-8000-000000000002', 'ops', 1, '2026-01-01', NULL, 1),
               ('00000000-0000-7000-8000-000000000003', 'ops', 1, '2026-01-01', NULL, 40);
             INSERT INTO hune_alert_outbox (id, incident_id, channel, seq, kind, step, level, word, status, created_at, due_at,
               attempts, first_attempt_at, last_attempt_at, final_failure, detail, body, finished_at) VALUES
               ('00000000-0000-7000-8000-0000000000a1', '00000000-0000-7000-8000-000000000001', 'ops', 0, 'opened', 1, 'info',
                NULL, 'cancelled', '2026-01-01', '2026-01-01', 0, NULL, NULL, false, 'incident_closed', NULL, '2026-01-02'),
               ('00000000-0000-7000-8000-0000000000a2', '00000000-0000-7000-8000-000000000002', 'ops', 0, 'opened', 1, 'info',
                NULL, 'pending', '2026-01-01', '2026-01-01', 0, NULL, NULL, false, NULL, NULL, NULL);
             INSERT INTO hune_alert_transitions VALUES
               ('00000000-0000-7000-8000-0000000000b1', '00000000-0000-7000-8000-000000000001', '2026-01-02', 'incident_close', NULL, NULL, NULL, NULL);
             -- The pair of the open incident I3: the opened row, 15 sent raised rows, 15 sent repeat rows, a failed
             -- raised row after them, and a pending repeat row.
             INSERT INTO hune_alert_outbox (id, incident_id, channel, seq, kind, step, level, word, status, created_at, due_at,
               attempts, first_attempt_at, last_attempt_at, final_failure, detail, body, finished_at)
             SELECT ('00000000-0000-7000-8000-0000000001' || lpad(to_hex(n), 2, '0'))::uuid,
                    '00000000-0000-7000-8000-000000000003', 'ops', n,
                    CASE WHEN n = 0 THEN 'opened' WHEN n <= 15 THEN 'raised' WHEN n <= 30 THEN 'repeat'
                         WHEN n = 31 THEN 'raised' ELSE 'repeat' END,
                    1, 'info',
                    CASE WHEN n = 0 THEN 'FIRING' WHEN n <= 15 THEN 'RAISED' WHEN n <= 30 THEN 'REPEAT'
                         WHEN n = 31 THEN 'RAISED' ELSE NULL END,
                    CASE WHEN n <= 30 THEN 'sent' WHEN n = 31 THEN 'failed' ELSE 'pending' END,
                    '2026-01-01', '2026-01-01',
                    CASE WHEN n <= 31 THEN 1 ELSE 0 END,
                    CASE WHEN n <= 31 THEN timestamptz '2026-01-01' END, CASE WHEN n <= 31 THEN timestamptz '2026-01-01' END,
                    false, CASE WHEN n = 31 THEN 'protocol' END, CASE WHEN n <= 31 THEN 'x' END,
                    CASE WHEN n <= 31 THEN timestamptz '2026-01-01' END
               FROM generate_series(0, 32) n;
             INSERT INTO hune_alert_silences VALUES
               ('00000000-0000-7000-8000-0000000000c1', 'a1', NULL, NULL, '2026-01-01', '2026-01-02', 'n', 'u', '2026-01-01', NULL, NULL),
               ('00000000-0000-7000-8000-0000000000c2', 'a1', NULL, NULL, '2026-01-01', '2026-12-30', 'n', 'u', '2026-01-01', '2026-01-03', 'u'),
               ('00000000-0000-7000-8000-0000000000c3', 'a1', NULL, NULL, '2026-05-01', '2026-12-30', 'n', 'u', '2026-05-01', NULL, NULL);",
        )
        .await
        .unwrap();
    let mut s = leader(&options).await;
    // 2026-05-28: after the old rows and before the new ones.
    let cutoff = system(1_780_000_000_000);
    // Batches of 1,000 rows, the oldest first: 1,000, 1,000, 500, then a batch that is not full stops the rule.
    assert_eq!(batch(&mut s, cutoff, RetentionRule::Values, 1_000).await, 1_000);
    assert_eq!(batch(&mut s, cutoff, RetentionRule::Values, 1_000).await, 1_000);
    assert_eq!(batch(&mut s, cutoff, RetentionRule::Values, 1_000).await, 500);
    assert_eq!(batch(&mut s, cutoff, RetentionRule::Values, 1_000).await, 0);
    assert_eq!(count(&db, "SELECT count(*) FROM hune_alert_values").await, 10);
    assert_eq!(batch(&mut s, cutoff, RetentionRule::RunLog, 1_000).await, 3);
    // The closed incident with no pending row goes with its children; the one with a pending row and the open one
    // stay. No orphan stays.
    assert_eq!(batch(&mut s, cutoff, RetentionRule::Incidents, 100).await, 1);
    assert_eq!(count(&db, "SELECT count(*) FROM hune_alert_incidents").await, 2);
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM hune_alert_members WHERE incident_id = '00000000-0000-7000-8000-000000000001'"
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM hune_alert_transitions WHERE incident_id = '00000000-0000-7000-8000-000000000001'"
        )
        .await,
        0
    );
    assert_eq!(
        count(&db, "SELECT count(*) FROM hune_alert_outbox WHERE incident_id = '00000000-0000-7000-8000-000000000001'")
            .await,
        0
    );
    // The pair of the open incident keeps the opened row, the newest ended raised row (seq 31), the newest sent row
    // (seq 30), the 10 newest ended repeat rows (21 to 30) and the pending row (32).
    assert_eq!(batch(&mut s, cutoff, RetentionRule::PairRows, 1_000).await, 33 - 1 - 1 - 10 - 1);
    let kept: Vec<i32> = config()
        .admin(&db)
        .await
        .client
        .query(
            "SELECT seq FROM hune_alert_outbox WHERE incident_id = '00000000-0000-7000-8000-000000000003' ORDER BY seq",
            &[],
        )
        .await
        .unwrap()
        .iter()
        .map(|r| r.get(0))
        .collect();
    let mut want = vec![0];
    want.extend(21..=32);
    assert_eq!(kept, want);
    assert_eq!(batch(&mut s, cutoff, RetentionRule::PairRows, 1_000).await, 0);
    // The silence that ended and the cancelled one go; the active one stays.
    assert_eq!(batch(&mut s, cutoff, RetentionRule::Silences, 1_000).await, 2);
    assert_eq!(count(&db, "SELECT count(*) FROM hune_alert_silences").await, 1);
    // The oldest row of each table, with the index of 26.8.
    let mut tx = s.begin().await.unwrap();
    assert_eq!(tx.oldest(RetentionRule::RunLog).await.unwrap(), None);
    assert!(tx.oldest(RetentionRule::Values).await.unwrap().is_some());
}

/// AL-T48: the retention (26.9) with two destinations of one bot. A closed incident goes with its pairs and its rows,
/// children first. An open incident keeps its pairs, and the bounds of the pair rows hold for each destination.
#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn al_t48_the_retention_deletes_the_pairs_and_the_rows_of_two_destinations_children_first() {
    let (db, options) = database().await;
    let admin = config().admin(&db).await;
    let i1 = "'00000000-0000-7000-8000-000000000001'";
    let i3 = "'00000000-0000-7000-8000-000000000003'";
    admin
        .client
        .batch_execute(&format!(
            "INSERT INTO hune_alert_incidents VALUES
               ({i1}, 'a1', 'firing', 'info', '2026-01-01', '2026-01-02', NULL),
               ({i3}, 'a3', 'firing', 'info', '2026-01-01', NULL, 'a3|firing');
             INSERT INTO hune_alert_incident_channels (incident_id, channel, step, created_at, repeat_from, next_seq, dest, dest_label) VALUES
               ({i1}, 'bot', 1, '2026-01-01', NULL, 1, '111', 'Ops'),
               ({i1}, 'bot', 1, '2026-01-01', NULL, 1, '222', 'Dev'),
               ({i3}, 'bot', 1, '2026-01-01', NULL, 30, '111', 'Ops'),
               ({i3}, 'bot', 1, '2026-01-01', NULL, 30, '222', 'Dev');
             INSERT INTO hune_alert_outbox (id, incident_id, channel, dest, seq, kind, step, level, word, status, created_at,
               due_at, attempts, first_attempt_at, last_attempt_at, final_failure, detail, body, finished_at)
             SELECT ('00000000-0000-7000-8000-' || lpad(to_hex(d * 1000 + n), 12, '0'))::uuid, {i1}, 'bot', d::text, n,
                    'opened', 1, 'info', 'FIRING', 'sent', '2026-01-01', '2026-01-01', 1, '2026-01-01', '2026-01-01',
                    false, NULL, 'x', '2026-01-01'
               FROM generate_series(111, 222, 111) d, generate_series(0, 0) n;
             INSERT INTO hune_alert_outbox (id, incident_id, channel, dest, seq, kind, step, level, word, status, created_at,
               due_at, attempts, first_attempt_at, last_attempt_at, final_failure, detail, body, finished_at)
             SELECT ('00000000-0000-7000-8000-' || lpad(to_hex(d * 1000 + n + 500), 12, '0'))::uuid, {i3}, 'bot', d::text, n,
                    CASE WHEN n = 0 THEN 'opened' ELSE 'repeat' END, 1, 'info', CASE WHEN n = 0 THEN 'FIRING' ELSE 'REPEAT' END,
                    'sent', '2026-01-01', '2026-01-01', 1, '2026-01-01', '2026-01-01', false, NULL, 'x', '2026-01-01'
               FROM generate_series(111, 222, 111) d, generate_series(0, 25) n;"
        ))
        .await
        .unwrap();
    let mut s = leader(&options).await;
    let cutoff = system(1_780_000_000_000);
    // The open incident keeps both pairs, and each pair keeps the opened row, the newest sent row and the 10 newest
    // repeat rows: 25 repeat rows, so 15 go in each destination.
    assert_eq!(batch(&mut s, cutoff, RetentionRule::PairRows, 1_000).await, 2 * (25 - 10));
    for d in ["111", "222"] {
        let kept =
            count(&db, &format!("SELECT count(*) FROM hune_alert_outbox WHERE incident_id = {i3} AND dest = '{d}'"))
                .await;
        assert_eq!(kept, 1 + 10, "the rows of the destination {d}");
    }
    // The closed incident goes with its two pairs and its two rows. The foreign key would refuse a pair that goes first.
    assert_eq!(batch(&mut s, cutoff, RetentionRule::Incidents, 100).await, 1);
    assert_eq!(
        count(&db, &format!("SELECT count(*) FROM hune_alert_incident_channels WHERE incident_id = {i1}")).await,
        0
    );
    assert_eq!(count(&db, &format!("SELECT count(*) FROM hune_alert_outbox WHERE incident_id = {i1}")).await, 0);
    assert_eq!(
        count(&db, &format!("SELECT count(*) FROM hune_alert_incident_channels WHERE incident_id = {i3}")).await,
        2
    );
    // The pair is deleted before its incident: a delete of a pair with a row, in the other order, is refused.
    let e = admin
        .client
        .batch_execute(&format!("DELETE FROM hune_alert_incident_channels WHERE incident_id = {i3}"))
        .await
        .unwrap_err();
    assert!(matches!(e.code().map(|c| c.code()), Some("23503" | "23001")), "{e}");
}

#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn al_t18_the_hot_reads_use_their_index_on_100000_rows() {
    let (db, _) = database().await;
    let admin = config().admin(&db).await;
    admin
        .client
        .batch_execute(
            "INSERT INTO hune_alert_runs SELECT 'a' || n, repeat('a', 64), now(), 1, 'decided', NULL, NULL, NULL, 'decided', \
               now(), NULL, 1, 0, 0, 0, NULL, NULL, NULL, now(), '00000000-0000-7000-8000-000000000001' \
               FROM generate_series(1, 100000) n;
             INSERT INTO hune_alert_series SELECT 'a' || (n % 1000), 'firing', 'k=' || n, 'firing', 'info', now(), NULL, 1, \
               NULL, NULL, NULL FROM generate_series(1, 100000) n;
             INSERT INTO hune_alert_incidents SELECT ('00000000-0000-7000-8000-' || lpad(to_hex(n), 12, '0'))::uuid, \
               'a' || n, 'firing', 'info', now() - interval '1 day', CASE WHEN n % 100 = 0 THEN NULL ELSE now() END, \
               CASE WHEN n % 100 = 0 THEN 'a' || n || '|firing' END FROM generate_series(1, 100000) n;
             INSERT INTO hune_alert_members SELECT ('00000000-0000-7000-8000-' || lpad(to_hex(n), 12, '0'))::uuid, 'k=1', \
               'info', 1, NULL, NULL, NULL, now() - interval '1 day', NULL, NULL FROM generate_series(1, 100000) n;
             INSERT INTO hune_alert_incident_channels (incident_id, channel, step, created_at, repeat_from, next_seq) SELECT ('00000000-0000-7000-8000-' || lpad(to_hex(n), 12, '0'))::uuid, \
               'ops', 1, now(), NULL, 1 FROM generate_series(1, 100000) n;
             INSERT INTO hune_alert_outbox (id, incident_id, channel, seq, kind, step, level, word, status, created_at, \
               due_at, attempts, first_attempt_at, last_attempt_at, final_failure, detail, body, finished_at) \
               SELECT ('00000000-0000-7000-9000-' || lpad(to_hex(n), 12, '0'))::uuid, \
               ('00000000-0000-7000-8000-' || lpad(to_hex(n), 12, '0'))::uuid, 'ops', 0, 'opened', 1, 'info', 'FIRING', \
               'sent', now(), now(), 1, now(), now(), false, NULL, 'x', now() FROM generate_series(1, 100000) n;
             INSERT INTO hune_alert_values SELECT 'a' || (n % 1000), now() - n * interval '1 second', 'k=1', 1, NULL \
               FROM generate_series(1, 100000) n;
             INSERT INTO hune_alert_run_log SELECT 'a' || (n % 1000), now() - n * interval '1 second', 1, 'decided', NULL, \
               NULL, 'decided' FROM generate_series(1, 100000) n;
             INSERT INTO hune_alert_transitions SELECT ('00000000-0000-7000-a000-' || lpad(to_hex(n), 12, '0'))::uuid, \
               ('00000000-0000-7000-8000-' || lpad(to_hex(n), 12, '0'))::uuid, now() - n * interval '1 second', \
               'incident_open', NULL, NULL, NULL, NULL FROM generate_series(1, 100000) n;
             ANALYZE;",
        )
        .await
        .unwrap();
    let plan = |sql: String| {
        let admin = &admin;
        async move {
            let rows = admin.client.query(&format!("EXPLAIN {sql}"), &[]).await.unwrap();
            rows.iter().map(|r| r.get::<_, String>(0)).collect::<Vec<_>>().join("\n")
        }
    };
    let id = "'00000000-0000-7000-8000-000000000064'";
    let reads: Vec<(String, &str)> = vec![
        ("SELECT * FROM hune_alert_runs WHERE uid = 'a5'".to_owned(), "hune_alert_runs_pkey"),
        ("SELECT * FROM hune_alert_series WHERE uid = 'a5'".to_owned(), "hune_alert_series_pkey"),
        (
            "SELECT * FROM hune_alert_incidents WHERE open_key = ANY(ARRAY['a100|firing', 'a100|error'])".to_owned(),
            "hune_alert_incidents_open_key_key",
        ),
        (format!("SELECT * FROM hune_alert_members WHERE incident_id = {id}"), "hune_alert_members_pkey"),
        (format!("SELECT * FROM hune_alert_incident_channels WHERE incident_id = {id}"), "hune_alert_incident_channels_pkey"),
        (
            format!("SELECT * FROM hune_alert_outbox WHERE incident_id = {id} ORDER BY channel, dest, seq"),
            "hune_alert_outbox_incident_id_channel_dest_seq_key",
        ),
        (
            "SELECT * FROM hune_alert_outbox WHERE status = 'pending' AND due_at <= now() ORDER BY due_at LIMIT 64".to_owned(),
            "hune_alert_outbox_due",
        ),
        (
            "SELECT uid FROM hune_alert_values WHERE run_at < now() - interval '1 hour' ORDER BY run_at LIMIT 1000".to_owned(),
            "hune_alert_values_run_at",
        ),
        (
            "SELECT uid FROM hune_alert_run_log WHERE run_at < now() - interval '1 hour' ORDER BY run_at LIMIT 1000".to_owned(),
            "hune_alert_run_log_run_at",
        ),
        (
            "SELECT id FROM hune_alert_transitions WHERE happened_at < now() - interval '1 hour' ORDER BY happened_at LIMIT 1000"
                .to_owned(),
            "hune_alert_transitions_happened",
        ),
        (
            "SELECT id FROM hune_alert_incidents WHERE closed_at < now() - interval '1 hour' ORDER BY closed_at LIMIT 100".to_owned(),
            "hune_alert_incidents_closed",
        ),
        ("SELECT min(run_at) FROM hune_alert_values".to_owned(), "hune_alert_values_run_at"),
        (
            format!("SELECT * FROM hune_alert_transitions WHERE incident_id = {id} ORDER BY happened_at"),
            "hune_alert_transitions_incident",
        ),
        // The sends of a channel (30.17, AL-T15).
        (
            "SELECT * FROM hune_alert_outbox WHERE channel = 'ops' AND finished_at IS NOT NULL \
             ORDER BY finished_at DESC LIMIT 1000"
                .to_owned(),
            "hune_alert_outbox_channel",
        ),
    ];
    for (sql, index) in reads {
        let text = plan(sql.clone()).await;
        assert!(text.contains(index), "{sql}\n{text}");
    }
}

#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn al_t19_the_state_database_of_alerting_postgres_gets_the_schema_the_rights_and_the_texts_of_its_block() {
    let cfg = config();
    let name = backend().fresh_name();
    cfg.empty_database(&name).await;
    let app = cfg.app_options(&name, 1);
    let mut events = Vec::new();
    prepare_state_schema(&app, &cfg.owner_options(), &mut |e| events.push(e)).await.unwrap();
    assert!(events.iter().any(|e| matches!(e, SchemaEvent::Created { to: 6, .. })), "{events:?}");
    // The pool and the checks of 5.29; no catalog.
    let pool = open_state_pool(app.clone()).await.unwrap();
    drop(pool);
    // The rights of 26.7 on the state tables.
    let admin = cfg.admin(&name).await;
    for (table, update) in [
        ("hune_alert_runs", true),
        ("hune_alert_run_log", false),
        ("hune_alert_series", true),
        ("hune_alert_values", false),
        ("hune_alert_incidents", true),
        ("hune_alert_transitions", false),
        ("hune_alert_silences", true),
    ] {
        let row = admin
            .client
            .query_one(
                "SELECT has_table_privilege($1, $2, 'SELECT'), has_table_privilege($1, $2, 'INSERT'), \
                 has_table_privilege($1, $2, 'UPDATE'), has_table_privilege($1, $2, 'DELETE')",
                &[&cfg.app_user, &format!("public.{table}")],
            )
            .await
            .unwrap();
        assert_eq!(
            (row.get::<_, bool>(0), row.get::<_, bool>(1), row.get::<_, bool>(2), row.get::<_, bool>(3)),
            (true, true, update, true),
            "{table}"
        );
    }
    // Schema 6 has no table of the choices of a channel (26.3b).
    let gone: bool = admin
        .client
        .query_one("SELECT to_regclass('public.hune_alert_channel_targets') IS NULL", &[])
        .await
        .unwrap()
        .get(0);
    assert!(gone);
    // A second run finds the current schema.
    let mut again = Vec::new();
    prepare_state_schema(&app, &cfg.owner_options(), &mut |e| again.push(e)).await.unwrap();
    assert!(again.iter().any(|e| matches!(e, SchemaEvent::Current { version: 6, .. })), "{again:?}");
    // A database with a table that is not of Hune: a refusal that names the block alerting.postgres (T190).
    let other = backend().fresh_name();
    cfg.empty_database(&other).await;
    let owner_session = {
        let mut c = tokio_postgres::Config::new();
        c.host(&cfg.host).port(cfg.port).user(&cfg.owner_user).password(&cfg.owner_password).dbname(&other);
        let (client, conn) = c.connect(tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(conn);
        client
    };
    owner_session.batch_execute("CREATE TABLE public.foreign_table2 (a int)").await.unwrap();
    let e = prepare_state_schema(&cfg.app_options(&other, 1), &cfg.owner_options(), &mut |_| {}).await.unwrap_err();
    assert_eq!(e.kind, SchemaErrorKind::Refused);
    assert_eq!(e.key, "alerting.postgres.database");
    assert!(e.message.starts_with("alerting.postgres.database = "), "{}", e.message);
    assert!(!e.message.contains("storage.postgres"), "{}", e.message);
    // The pool of a role that the server refuses names the block too.
    let bad = hune_store::PgOptions { password: Some("wrong".to_owned()), ..app };
    let e = open_state_pool(bad).await.unwrap_err();
    assert!(e.message.starts_with("alerting.postgres"), "{}", e.message);
}

/// The id of a test row: `00000000-0000-7000-<group>-<n>`.
fn tid(group: &str, n: u32) -> String {
    format!("00000000-0000-7000-{group}-{n:012x}")
}

#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn al_t15_the_dispatcher_reads_the_due_rows_in_the_order_of_26_13_and_the_sends_of_a_channel_on_its_index() {
    let (db, options) = database().await;
    let admin = config().admin(&db).await;
    let inc = tid("8000", 1);
    let row = |id: u32, channel: &str, seq: i32, kind: &str, level: &str, due: &str| {
        format!(
            "INSERT INTO hune_alert_outbox (id, incident_id, channel, seq, kind, step, level, word, status, created_at, \
             due_at, attempts, first_attempt_at, last_attempt_at, final_failure, detail, body, finished_at) VALUES \
             ('{}', '{inc}', '{channel}', {seq}, '{kind}', 1, '{level}', NULL, 'pending', now(), now() + interval '{due}', \
             0, NULL, NULL, false, NULL, NULL, NULL);",
            tid("9000", id)
        )
    };
    let mut sql = format!(
        "INSERT INTO hune_alert_incidents VALUES ('{inc}', 'a1', 'firing', 'critical', now() - interval '1 hour', NULL, \
         'a1|firing');
         INSERT INTO hune_alert_incident_channels (incident_id, channel, step, created_at, repeat_from, next_seq) SELECT '{inc}', c, 1, now(), NULL, 2 FROM unnest(ARRAY['a', 'b', 'c', 'd']) c;"
    );
    // a: an `opened` row at the level warning, then a `raised` row at the level critical that waits for it (rule 2).
    sql.push_str(&row(1, "a", 0, "opened", "warning", "-10 seconds"));
    sql.push_str(&row(2, "a", 1, "raised", "critical", "-20 seconds"));
    // b: critical, the newest due time; c: warning, the oldest due time; d: not due.
    sql.push_str(&row(3, "b", 0, "opened", "critical", "-5 seconds"));
    sql.push_str(&row(4, "c", 0, "opened", "warning", "-30 seconds"));
    sql.push_str(&row(5, "d", 0, "opened", "critical", "1 hour"));
    // Two rows of one level and one due time go by the id.
    sql.push_str(&format!(
        "INSERT INTO hune_alert_incidents VALUES ('{}', 'a2', 'firing', 'info', now(), NULL, 'a2|firing');
         INSERT INTO hune_alert_incident_channels (incident_id, channel, step, created_at, repeat_from, next_seq) VALUES ('{0}', 'e', 1, now(), NULL, 1), ('{0}', 'f', 1, now(), NULL, 1);
         INSERT INTO hune_alert_outbox (id, incident_id, channel, seq, kind, step, level, word, status, created_at, due_at,
           attempts, first_attempt_at, last_attempt_at, final_failure, detail, body, finished_at) VALUES
           ('{1}', '{0}', 'f', 0, 'opened', 1, 'info', NULL, 'pending', now(), '2000-01-01', 0, NULL, NULL, false, NULL,
            NULL, NULL),
           ('{2}', '{0}', 'e', 0, 'opened', 1, 'info', NULL, 'pending', now(), '2000-01-01', 0, NULL, NULL, false, NULL,
            NULL, NULL);",
        tid("8000", 2),
        tid("9000", 6),
        tid("9000", 7)
    ));
    admin.client.batch_execute(&sql).await.unwrap();
    let mut s = leader(&options).await;
    let now = UtcMillis::from_millis(
        i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis()).unwrap(),
    );
    let mut tx = s.begin().await.unwrap();
    let due = tx.due_rows(now, 64).await.unwrap();
    let order: Vec<String> = due.iter().map(|d| hune_store::postgres::alert_state::id_text(d.row.id)).collect();
    assert_eq!(order, [tid("9000", 3), tid("9000", 4), tid("9000", 1), tid("9000", 6), tid("9000", 7)]);
    assert!(due.iter().all(|d| d.body.is_none()));
    assert_eq!(due[0].uid, "a1");
    // The inputs of the checks at render: the incident, the pairs and their rows, and the active silences only.
    admin
        .client
        .batch_execute(&format!(
            "INSERT INTO hune_alert_silences VALUES
               ('{}', 'a1', NULL, NULL, now() - interval '1 minute', now() + interval '1 hour', 'n', 'u', now(), NULL, NULL),
               ('{}', NULL, 'ops', NULL, now() - interval '1 minute', now() + interval '1 hour', 'n', 'u', now(), NULL, NULL),
               ('{}', 'a1', NULL, NULL, now() + interval '1 minute', now() + interval '1 hour', 'n', 'u', now(), NULL, NULL),
               ('{}', NULL, 'other', NULL, now() - interval '1 minute', now() + interval '1 hour', 'n', 'u', now(), NULL,
                NULL);",
            tid("b000", 1),
            tid("b000", 2),
            tid("b000", 3),
            tid("b000", 4)
        ))
        .await
        .unwrap();
    let rr = tx.render_rows(&due[0].row, "a1", "ops", now).await.unwrap();
    assert_eq!(rr.incident.closed_at, None);
    assert_eq!(rr.pairs.len(), 4);
    assert_eq!(rr.pairs.iter().map(|p| p.rows.len()).sum::<usize>(), 5);
    assert_eq!(rr.silences.len(), 2);
    drop(tx);
    // At most DISPATCH_BATCH rows in one read: 70 pairs with a due row each.
    admin
        .client
        .batch_execute(&format!(
            "INSERT INTO hune_alert_incidents VALUES ('{0}', 'a3', 'firing', 'info', now(), NULL, 'a3|firing');
             INSERT INTO hune_alert_incident_channels (incident_id, channel, step, created_at, repeat_from, next_seq) SELECT '{0}', 'z' || n, 1, now(), NULL, 1 FROM generate_series(1, 70) n;
             INSERT INTO hune_alert_outbox (id, incident_id, channel, seq, kind, step, level, word, status, created_at,
               due_at, attempts, first_attempt_at, last_attempt_at, final_failure, detail, body, finished_at)
               SELECT ('00000000-0000-7000-c000-' || lpad(to_hex(n), 12, '0'))::uuid, '{0}', 'z' || n, 0, 'opened', 1,
               'info', NULL, 'pending', now(), now() - interval '1 minute', 0, NULL, NULL, false, NULL, NULL, NULL
               FROM generate_series(1, 70) n;",
            tid("8000", 3)
        ))
        .await
        .unwrap();
    let mut tx = s.begin().await.unwrap();
    assert_eq!(tx.due_rows(now, 64).await.unwrap().len(), 64);
    drop(tx);
    // The sends of a channel: the rows that ended, newest first, with the filter `failed` and the bound of the rows
    // that a read examines.
    admin
        .client
        .batch_execute(&format!(
            "UPDATE hune_alert_outbox SET status = 'sent', attempts = 1, first_attempt_at = now() - interval '3 minutes',
               last_attempt_at = now() - interval '3 minutes', word = 'FIRING', body = 't1', last_status = 201,
               targets = 2, finished_at = now() - interval '3 minutes' WHERE id = '{}';
             UPDATE hune_alert_outbox SET status = 'failed', attempts = 1, first_attempt_at = now() - interval '2 minutes',
               last_attempt_at = now() - interval '2 minutes', word = 'RAISED', body = 't2', last_status = 403,
               remote_code = 'forbidden_group', final_failure = true, detail = 'status',
               finished_at = now() - interval '2 minutes' WHERE id = '{}';",
            tid("9000", 1),
            tid("9000", 2)
        ))
        .await
        .unwrap();
    let store = hune_store::PgStore::open(options.clone()).await.unwrap();
    let all = store.alert_channel_sends("a", false, 10, 1000).await.unwrap();
    assert_eq!(all.iter().map(|r| r.row.status).collect::<Vec<_>>(), [RowStatus::Failed, RowStatus::Sent]);
    let r = &all[0].row;
    assert_eq!(
        (r.word.as_deref(), r.remote_code.as_deref(), r.last_status, r.final_failure),
        (Some("RAISED"), Some("forbidden_group"), Some(403), true)
    );
    assert_eq!((all[1].uid.as_str(), all[1].row.body.as_deref()), ("a1", Some("t1")));
    let failed = store.alert_channel_sends("a", true, 10, 1000).await.unwrap();
    assert_eq!(failed.len(), 1);
    assert_eq!(store.alert_channel_sends("a", false, 10, 1).await.unwrap().len(), 1, "the bound of the examined rows");
    let last = store.alert_channel_last(&["a".to_owned()], 10).await.unwrap();
    assert_eq!(last.len(), 1);
    assert_eq!(last[0].recent, [RowStatus::Failed, RowStatus::Sent]);
    assert_eq!(last[0].last.as_ref().map(|r| r.status), Some(RowStatus::Failed));
}

#[tokio::test]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn the_bound_of_the_due_times_moves_each_pending_row_to_its_longest_wait() {
    let (db, options) = database().await;
    let admin = config().admin(&db).await;
    let inc = tid("8000", 1);
    // One pair for each row: the channel, `seq`, the kind, the step, the attempts, the status and the due time.
    let rows: [(&str, i32, &str, i32, i32, &str, &str); 10] = [
        ("a", 0, "opened", 1, 0, "pending", "2 hours"),
        ("b", 0, "opened", 2, 0, "pending", "2 hours"),
        ("c", 0, "opened", 2, 0, "pending", "8 days"),
        ("d", 1, "raised", 1, 0, "pending", "2 hours"),
        ("e", 1, "recovered", 1, 0, "pending", "2 hours"),
        ("f", 1, "repeat", 1, 0, "pending", "5 seconds"),
        ("g", 0, "opened", 1, 2, "pending", "1 hour"),
        ("h", 0, "opened", 1, 6, "pending", "1 hour"),
        ("i", 0, "opened", 1, 0, "pending", "10 seconds"),
        ("j", 0, "opened", 1, 1, "sent", "1 hour"),
    ];
    let mut sql = format!(
        "INSERT INTO hune_alert_incidents VALUES ('{inc}', 'a1', 'firing', 'critical', now(), NULL, 'a1|firing');"
    );
    for (n, (channel, seq, kind, step, attempts, status, due)) in rows.iter().enumerate() {
        let word = match *kind {
            "raised" => "RAISED",
            "recovered" => "RECOVERED",
            "repeat" => "REPEAT",
            _ => "FIRING",
        };
        let (word, body, at) =
            if *attempts > 0 { (format!("'{word}'"), "'t'", "now()") } else { ("NULL".into(), "NULL", "NULL") };
        let finished = if *status == "sent" { "now()" } else { "NULL" };
        sql.push_str(&format!(
            "INSERT INTO hune_alert_incident_channels (incident_id, channel, step, created_at, repeat_from, next_seq) VALUES ('{inc}', '{channel}', {step}, now(), NULL, {seq} + 1);
             INSERT INTO hune_alert_outbox (id, incident_id, channel, seq, kind, step, level, word, status, created_at,
               due_at, attempts, first_attempt_at, last_attempt_at, final_failure, detail, body, finished_at) VALUES
               ('{}', '{inc}', '{channel}', {seq}, '{kind}', {step}, 'critical', {word}, '{status}', now(),
                now() + interval '{due}', {attempts}, {at}, {at}, false, NULL, {body}, {finished});",
            tid("9000", u32::try_from(n).unwrap() + 1)
        ));
    }
    admin.client.batch_execute(&sql).await.unwrap();
    let mut s = leader(&options).await;
    let now = UtcMillis::from_millis(
        i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis()).unwrap(),
    );
    let waits = RowWaits {
        group_window_ms: 30_000,
        max_after_ms: 7 * 86_400_000,
        backoff_ms: [10_000, 30_000, 60_000, 120_000, 300_000],
    };
    let mut tx = s.begin().await.unwrap();
    assert_eq!(tx.bound_due_times(now, &waits).await.unwrap(), 7);
    tx.commit().await.unwrap();
    // The wait of each row after the bound, in seconds after `now`.
    let at = now.as_millis() as f64 / 1000.0;
    let waited = admin
        .client
        .query(
            "SELECT channel, extract(epoch from due_at)::float8 - $1 FROM hune_alert_outbox ORDER BY channel",
            &[&at],
        )
        .await
        .unwrap();
    let wait: Vec<(String, f64)> = waited.iter().map(|r| (r.get(0), r.get(1))).collect();
    let of = |c: &str| wait.iter().find(|(ch, _)| ch == c).map(|(_, w)| *w).unwrap();
    // Moved: an `opened` row of step 1, a `raised` row and a `recovered` row get the group window. An `opened` row of
    // a later step gets 7 days plus the window. A `repeat` row is due now. After the attempt 2, the wait after it;
    // after the attempt 6, the wait after the attempt 5.
    for (c, want) in [("a", 30.0), ("c", 604_830.0), ("d", 30.0), ("e", 30.0), ("f", 0.0), ("g", 30.0), ("h", 300.0)] {
        assert!((of(c) - want).abs() < 0.01, "{c}: {} s, not {want} s", of(c));
    }
    // Not moved: a later step that waits less than 7 days, a row inside its window, and a row that ended.
    assert!((of("b") - 7_200.0).abs() < 5.0, "b: {}", of("b"));
    assert!((of("i") - 10.0).abs() < 5.0, "i: {}", of("i"));
    assert!((of("j") - 3_600.0).abs() < 5.0, "j: {}", of("j"));
    // A second pass moves nothing.
    let mut tx = s.begin().await.unwrap();
    assert_eq!(tx.bound_due_times(now, &waits).await.unwrap(), 0);
}
