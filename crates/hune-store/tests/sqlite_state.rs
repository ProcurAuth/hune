// SPDX-License-Identifier: MIT OR Apache-2.0
//! The state tables on the session of the leader, on the SQLite backend: the parity tests of `pg_alert_state.rs`. A
//! test here has the scenario and the expected values of the PostgreSQL test with the same meaning: the session and
//! the lock (AL-T12), the write of one run and the round trip of each write of the machine (AL-T14), the retention
//! (AL-T11), the plans of the hot reads (AL-T18), the dispatcher reads (AL-T15) and the bound of the due times.

mod sqlite_support;

use hune_core::alert::Severity;
use hune_core::alert::expr::{ConditionItem, Outcome};
use hune_core::alert::state::{
    AlertState, Effect, Incident, IncidentKind, Keys, Leave, LeaveReason, Member, OutboxRow, Pair, RowId, RowKind,
    RowStatus, Run, RunClass, RunLogRow, RunRecord, SeriesRow, SeriesState, StoredValue, Transition, TransitionKind,
    Write, apply_run,
};
use hune_core::etag::Etag;
use hune_core::time::UtcMillis;
use hune_store::postgres::alert_state::LockTry;
use hune_store::state::StateError;
use hune_store::state::types::{RetentionRule, RowWaits};
use sqlite_support::{KEYS, alert, count, id, ms, open, opening_run, raw, system, tid};

fn batch(path: &std::path::Path, sql: &str) {
    raw(path).execute_batch(sql).unwrap_or_else(|e| panic!("{e}\n{sql}"));
}

#[tokio::test]
async fn al_t12_one_session_holds_the_writer_and_a_closed_session_writes_nothing() {
    let fx = open().await;
    let mut a = fx.state.session().unwrap();
    // A second session while the first exists is refused.
    assert!(matches!(fx.state.session().err(), Some(StateError::Unsupported(_))));
    assert_eq!(a.try_lock().await.unwrap(), LockTry::Granted { pid: 0 });
    assert_eq!(a.pid(), None);
    a.check().await.unwrap();
    a.check_window().await.unwrap();
    a.unlock().await.unwrap();
    // The lock file of the open stays held: a session never gives it up.
    assert_eq!(a.try_lock().await.unwrap(), LockTry::Granted { pid: 0 });
    a.close();
    assert!(a.is_closed());
    assert!(matches!(a.begin().await.err(), Some(StateError::Unsupported(_))));
    assert!(matches!(a.check().await.err(), Some(StateError::Unsupported(_))));
    // The release lets a new session take the writer: also after a drop.
    let b = fx.state.session().unwrap();
    drop(b);
    let mut c = fx.state.session().unwrap();
    // A transaction that starts holds the writer until its drop.
    let tx = c.begin().await.unwrap();
    drop(tx);
    c.check().await.unwrap();
    // Nobody wrote.
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_runs"), 0);
}

#[tokio::test]
async fn the_check_of_the_session_sees_a_lost_lock_file_and_ends_the_leadership() {
    let fx = open().await;
    let mut s = fx.state.session().unwrap();
    s.check().await.unwrap();
    // Somebody removes the lock file: a second process could take a lock on a new file, so the check fails.
    let mut lock = fx.path.as_os_str().to_owned();
    lock.push(".lock");
    std::fs::remove_file(&lock).unwrap();
    let e = s.check().await.unwrap_err();
    assert!(e.ends_session(), "{e:?}");
    // The same for a database file that another file replaced.
    let fx = open().await;
    let mut s = fx.state.session().unwrap();
    std::fs::rename(&fx.path, fx.dir.path().join("moved.sqlite3")).unwrap();
    std::fs::write(&fx.path, b"").unwrap();
    let e = s.check().await.unwrap_err();
    assert!(e.ends_session(), "{e:?}");
}

#[tokio::test]
async fn the_window_read_on_the_session_refuses_a_schema_outside_the_window() {
    let fx = open().await;
    let mut s = fx.state.session().unwrap();
    s.check_window().await.unwrap();
    // A newer binary moved the window above the schema number of this binary (5.30 rule 2).
    batch(&fx.path, "UPDATE hune_meta SET version = 7, min_reader = 7");
    let e = s.check_window().await.unwrap_err();
    assert_eq!(e.kind, hune_store::SchemaErrorKind::Refused);
    assert_eq!(e.key, "alerting.state_path");
    assert!(e.message.starts_with("alerting.state_path: the schema number 7 has min_reader 7"), "{}", e.message);
    // A version row with a min_reader above the schema number is partial: a refusal too.
    batch(&fx.path, "UPDATE hune_meta SET version = 6, min_reader = 99");
    assert_eq!(s.check_window().await.unwrap_err().kind, hune_store::SchemaErrorKind::Refused);
    // A newer schema with a window that holds this binary is fine (K <= M <= N).
    batch(&fx.path, "UPDATE hune_meta SET version = 7, min_reader = 6");
    s.check_window().await.unwrap();
    // The version row is gone: a refusal.
    batch(&fx.path, "DELETE FROM hune_meta");
    assert_eq!(s.check_window().await.unwrap_err().kind, hune_store::SchemaErrorKind::Refused);
}

#[tokio::test]
async fn al_t14_the_write_of_one_run_is_one_transaction_and_reads_back() {
    let fx = open().await;
    let mut s = fx.state.session().unwrap();
    let a = alert();
    let t = 1_796_126_700_000;
    let writes = {
        let mut tx = s.begin().await.unwrap();
        let state = tx.read_alert("api-errors").await.unwrap();
        assert_eq!(state, AlertState::default());
        let writes = opening_run(&state, &a, t);
        tx.apply("api-errors", &writes).await.unwrap();
        // Before the commit, another connection sees no row.
        assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_incidents"), 0);
        tx.commit().await.unwrap();
        writes
    };
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_incidents"), 1);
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
                assert!(oi.pairs.iter().any(|x| x.pair.incident == p.incident && x.pair.channel == p.channel));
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
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_values"), 2);
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_run_log"), 1);
    let transitions = i64::try_from(writes.iter().filter(|w| matches!(w, Write::InsertTransition(_))).count()).unwrap();
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_transitions"), transitions);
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
#[allow(clippy::too_many_lines)]
async fn each_write_of_the_machine_reads_back_and_a_missing_row_is_an_error() {
    let fx = open().await;
    let mut s = fx.state.session().unwrap();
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
        failure: Some(failure),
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
            Write::PutMember(left),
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
    // Only the row of the outbox that is still pending can end: this row ended, so it changes nothing.
    assert!(matches!(e, StateError::Corrupt(_)), "{e:?}");
    drop(tx);
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_members WHERE left_at IS NOT NULL"), 1);
    assert_eq!(
        count(&fx.path, "SELECT count(*) FROM hune_alert_incidents WHERE closed_at IS NOT NULL AND open_key IS NULL"),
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
async fn the_rows_of_a_run_of_2500_series_write_and_read_back() {
    let fx = open().await;
    let mut s = fx.state.session().unwrap();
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
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_values"), 5_000);
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_transitions WHERE kind = 'join'"), 2_500);
    // One key two times: the writes run in their order, so the last one wins.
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
    // A removal of a row that is not there fails the transaction.
    let gone = [
        Write::RemoveSeries { kind: IncidentKind::Firing, key: first.key.clone() },
        Write::RemoveSeries { kind: IncidentKind::Firing, key: "host=none".to_owned() },
    ];
    let e = tx.apply("api-errors", &gone).await.unwrap_err();
    assert!(matches!(e, StateError::Corrupt(_)), "{e:?}");
}

/// One delete batch of a rule in one transaction.
async fn retention(
    s: &mut hune_store::sqlite::SqliteSession,
    cutoff: std::time::SystemTime,
    rule: RetentionRule,
    limit: i64,
) -> u64 {
    let mut tx = s.begin().await.unwrap();
    let n = tx.retention_batch(rule, cutoff, limit).await.unwrap();
    tx.commit().await.unwrap();
    n
}

/// The SQL of a date: microseconds since 1970 of a day at 00:00 UTC.
fn day(text: &str) -> String {
    format!("(unixepoch('{text}') * 1000000)")
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn al_t11_the_retention_deletes_old_rows_in_batches_and_keeps_the_rows_of_26_9() {
    let fx = open().await;
    let (j1, j6, j2, j3, m1) =
        (day("2026-01-01"), day("2026-06-01"), day("2026-01-02"), day("2026-01-03"), day("2026-05-01"));
    let j12 = day("2026-12-30");
    let i = |n: u32| tid("8000", n);
    // 2,500 old values and 10 new ones; 3 old run log rows; transitions of an old closed incident.
    batch(
        &fx.path,
        &format!(
            "WITH RECURSIVE n(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM n WHERE n < 2500)
             INSERT INTO hune_alert_values SELECT 'a1', {j1} + n * 1000000, 'k=' || n, 1, NULL FROM n;
             WITH RECURSIVE n(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM n WHERE n < 10)
             INSERT INTO hune_alert_values SELECT 'a1', {j6} + n * 1000000, 'k=' || n, 1, NULL FROM n;
             WITH RECURSIVE n(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM n WHERE n < 3)
             INSERT INTO hune_alert_run_log SELECT 'a1', {j1} + n * 1000000, 1, 'decided', NULL, NULL, 'decided' FROM n;
             INSERT INTO hune_alert_incidents VALUES
               ('{i1}', 'a1', 'firing', 'info', {j1}, {j2}, NULL),
               ('{i2}', 'a2', 'firing', 'info', {j1}, {j2}, NULL),
               ('{i3}', 'a3', 'firing', 'info', {j1}, NULL, 'a3|firing');
             INSERT INTO hune_alert_members VALUES
               ('{i1}', 'k=1', 'info', 1, NULL, NULL, NULL, {j1}, {j2}, 'recovered');
             INSERT INTO hune_alert_incident_channels (incident_id, channel, step, created_at, repeat_from, next_seq) VALUES
               ('{i1}', 'ops', 1, {j1}, NULL, 1),
               ('{i2}', 'ops', 1, {j1}, NULL, 1),
               ('{i3}', 'ops', 1, {j1}, NULL, 40);
             INSERT INTO hune_alert_outbox (id, incident_id, channel, seq, kind, step, level, word, status, created_at,
               due_at, attempts, first_attempt_at, last_attempt_at, final_failure, detail, body, finished_at) VALUES
               ('{a1}', '{i1}', 'ops', 0, 'opened', 1, 'info', NULL, 'cancelled', {j1}, {j1}, 0, NULL, NULL, 0,
                'incident_closed', NULL, {j2}),
               ('{a2}', '{i2}', 'ops', 0, 'opened', 1, 'info', NULL, 'pending', {j1}, {j1}, 0, NULL, NULL, 0, NULL,
                NULL, NULL);
             INSERT INTO hune_alert_transitions VALUES
               ('{b1}', '{i1}', {j2}, 'incident_close', NULL, NULL, NULL, NULL);
             WITH RECURSIVE n(n) AS (SELECT 0 UNION ALL SELECT n + 1 FROM n WHERE n < 32)
             INSERT INTO hune_alert_outbox (id, incident_id, channel, seq, kind, step, level, word, status, created_at,
               due_at, attempts, first_attempt_at, last_attempt_at, final_failure, detail, body, finished_at)
             SELECT printf('00000000-0000-7000-8000-0000000001%02x', n), '{i3}', 'ops', n,
                    CASE WHEN n = 0 THEN 'opened' WHEN n <= 15 THEN 'raised' WHEN n <= 30 THEN 'repeat'
                         WHEN n = 31 THEN 'raised' ELSE 'repeat' END,
                    1, 'info',
                    CASE WHEN n = 0 THEN 'FIRING' WHEN n <= 15 THEN 'RAISED' WHEN n <= 30 THEN 'REPEAT'
                         WHEN n = 31 THEN 'RAISED' ELSE NULL END,
                    CASE WHEN n <= 30 THEN 'sent' WHEN n = 31 THEN 'failed' ELSE 'pending' END,
                    {j1}, {j1},
                    CASE WHEN n <= 31 THEN 1 ELSE 0 END,
                    CASE WHEN n <= 31 THEN {j1} END, CASE WHEN n <= 31 THEN {j1} END,
                    0, CASE WHEN n = 31 THEN 'protocol' END, CASE WHEN n <= 31 THEN 'x' END,
                    CASE WHEN n <= 31 THEN {j1} END
               FROM n;
             INSERT INTO hune_alert_silences VALUES
               ('{c1}', 'a1', NULL, NULL, {j1}, {j2}, 'n', 'u', {j1}, NULL, NULL),
               ('{c2}', 'a1', NULL, NULL, {j1}, {j12}, 'n', 'u', {j1}, {j3}, 'u'),
               ('{c3}', 'a1', NULL, NULL, {m1}, {j12}, 'n', 'u', {m1}, NULL, NULL);",
            i1 = i(1),
            i2 = i(2),
            i3 = i(3),
            a1 = tid("8000", 0xa1),
            a2 = tid("8000", 0xa2),
            b1 = tid("8000", 0xb1),
            c1 = tid("8000", 0xc1),
            c2 = tid("8000", 0xc2),
            c3 = tid("8000", 0xc3),
        ),
    );
    let mut s = fx.state.session().unwrap();
    // 2026-05-28: after the old rows and before the new ones.
    let cutoff = system(1_780_000_000_000);
    // Batches of 1,000 rows, the oldest first: 1,000, 1,000, 500, then a batch that is not full stops the rule.
    assert_eq!(retention(&mut s, cutoff, RetentionRule::Values, 1_000).await, 1_000);
    assert_eq!(retention(&mut s, cutoff, RetentionRule::Values, 1_000).await, 1_000);
    assert_eq!(retention(&mut s, cutoff, RetentionRule::Values, 1_000).await, 500);
    assert_eq!(retention(&mut s, cutoff, RetentionRule::Values, 1_000).await, 0);
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_values"), 10);
    assert_eq!(retention(&mut s, cutoff, RetentionRule::RunLog, 1_000).await, 3);
    // The closed incident with no pending row goes with its children; the one with a pending row and the open one
    // stay. No orphan stays.
    assert_eq!(retention(&mut s, cutoff, RetentionRule::Incidents, 100).await, 1);
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_incidents"), 2);
    for table in ["hune_alert_members", "hune_alert_transitions", "hune_alert_outbox"] {
        let sql = format!("SELECT count(*) FROM {table} WHERE incident_id = '{}'", i(1));
        assert_eq!(count(&fx.path, &sql), 0, "{table}");
    }
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_incident_channels"), 2);
    // The pair of the open incident keeps the opened row, the newest ended raised row (seq 31), the newest sent row
    // (seq 30), the 10 newest ended repeat rows (21 to 30) and the pending row (32).
    assert_eq!(retention(&mut s, cutoff, RetentionRule::PairRows, 1_000).await, 33 - 1 - 1 - 10 - 1);
    let kept: Vec<i64> = {
        let c = raw(&fx.path);
        let mut q = c.prepare("SELECT seq FROM hune_alert_outbox WHERE incident_id = ?1 ORDER BY seq").unwrap();
        q.query_map([i(3)], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
    };
    let mut want = vec![0];
    want.extend(21..=32);
    assert_eq!(kept, want);
    assert_eq!(retention(&mut s, cutoff, RetentionRule::PairRows, 1_000).await, 0);
    // The silence that ended and the cancelled one go; the active one stays.
    assert_eq!(retention(&mut s, cutoff, RetentionRule::Silences, 1_000).await, 2);
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_silences"), 1);
    // The transitions rule deletes the old rows in batches too.
    batch(
        &fx.path,
        &format!(
            "INSERT INTO hune_alert_transitions VALUES ('{}', '{}', {j1}, 'incident_open', NULL, NULL, NULL, NULL),
               ('{}', '{}', {j6}, 'incident_open', NULL, NULL, NULL, NULL)",
            tid("8000", 0xb2),
            i(3),
            tid("8000", 0xb3),
            i(3)
        ),
    );
    assert_eq!(retention(&mut s, cutoff, RetentionRule::Transitions, 1_000).await, 1);
    // The oldest row of each table, with the index of 26.8.
    let mut tx = s.begin().await.unwrap();
    assert_eq!(tx.oldest(RetentionRule::RunLog).await.unwrap(), None);
    assert!(tx.oldest(RetentionRule::Values).await.unwrap().is_some());
    drop(tx);
    // After the retention: the checkpoint and the vacuum run, and the log file is empty.
    s.after_retention().await.unwrap();
    let mut wal = fx.path.as_os_str().to_owned();
    wal.push("-wal");
    assert_eq!(std::fs::metadata(&wal).map_or(0, |m| m.len()), 0);
    assert!(s.size_bytes().await.unwrap() > 0);
    assert_eq!(fx.state.size_bytes().unwrap(), s.size_bytes().await.unwrap());
}

#[tokio::test]
async fn al_t18_the_hot_reads_use_their_index_on_20000_rows() {
    let fx = open().await;
    let n = 20_000;
    let now = day("2026-06-01");
    let u = |g: &str| format!("printf('00000000-0000-7000-{g}-%012x', n)");
    let (id8, id9, ida) = (u("8000"), u("9000"), u("a000"));
    batch(
        &fx.path,
        &format!(
            "WITH RECURSIVE g(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM g WHERE n < {n})
             INSERT INTO hune_alert_runs SELECT 'a' || n, printf('%064d', 0), {now}, 1, 'decided', NULL, NULL, NULL,
               'decided', {now}, NULL, 1, 0, 0, 0, NULL, NULL, NULL, {now}, '00000000-0000-7000-8000-000000000001' FROM g;
             WITH RECURSIVE g(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM g WHERE n < {n})
             INSERT INTO hune_alert_series SELECT 'a' || (n % 1000), 'firing', 'k=' || n, 'firing', 'info', {now}, NULL, 1,
               NULL, NULL, NULL FROM g;
             WITH RECURSIVE g(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM g WHERE n < {n})
             INSERT INTO hune_alert_incidents SELECT {id8}, 'a' || n, 'firing', 'info', {now} - 86400000000,
               CASE WHEN n % 100 = 0 THEN NULL ELSE {now} END, CASE WHEN n % 100 = 0 THEN 'a' || n || '|firing' END FROM g;
             WITH RECURSIVE g(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM g WHERE n < {n})
             INSERT INTO hune_alert_members SELECT {id8}, 'k=1', 'info', 1, NULL, NULL, NULL, {now} - 86400000000, NULL,
               NULL FROM g;
             WITH RECURSIVE g(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM g WHERE n < {n})
             INSERT INTO hune_alert_incident_channels (incident_id, channel, step, created_at, repeat_from, next_seq) SELECT {id8}, 'ops', 1, {now}, NULL, 1 FROM g;
             WITH RECURSIVE g(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM g WHERE n < {n})
             INSERT INTO hune_alert_outbox (id, incident_id, channel, seq, kind, step, level, word, status, created_at,
               due_at, attempts, first_attempt_at, last_attempt_at, final_failure, detail, body, finished_at)
               SELECT {id9}, {id8}, 'ops', 0, 'opened', 1, 'info', 'FIRING', 'sent', {now}, {now}, 1, {now}, {now}, 0,
               NULL, 'x', {now} FROM g;
             WITH RECURSIVE g(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM g WHERE n < {n})
             INSERT INTO hune_alert_values SELECT 'a' || (n % 1000), {now} - n * 1000000, 'k=1', 1, NULL FROM g;
             WITH RECURSIVE g(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM g WHERE n < {n})
             INSERT INTO hune_alert_run_log SELECT 'a' || (n % 1000), {now} - n * 1000000, 1, 'decided', NULL, NULL,
               'decided' FROM g;
             WITH RECURSIVE g(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM g WHERE n < {n})
             INSERT INTO hune_alert_transitions SELECT {ida}, {id8}, {now} - n * 1000000, 'incident_open', NULL, NULL,
               NULL, NULL FROM g;
             ANALYZE;"
        ),
    );
    let c = raw(&fx.path);
    let plan = |sql: &str| -> String {
        let mut q = c.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        let rows: Vec<String> = q.query_map([], |r| r.get::<_, String>(3)).unwrap().map(Result::unwrap).collect();
        rows.join("\n")
    };
    let known = "'00000000-0000-7000-8000-000000000064'";
    let hour = format!("{now} - 3600000000");
    let reads: Vec<(String, &str)> = vec![
        ("SELECT * FROM hune_alert_runs WHERE uid = 'a5'".to_owned(), "sqlite_autoindex_hune_alert_runs_1"),
        ("SELECT * FROM hune_alert_series WHERE uid = 'a5'".to_owned(), "PRIMARY KEY"),
        (
            "SELECT * FROM hune_alert_incidents WHERE open_key IN (SELECT value FROM json_each('[\"a100|firing\",\"a100|error\"]'))"
                .to_owned(),
            "sqlite_autoindex_hune_alert_incidents_2",
        ),
        (format!("SELECT * FROM hune_alert_members WHERE incident_id = {known}"), "PRIMARY KEY"),
        (format!("SELECT * FROM hune_alert_incident_channels WHERE incident_id = {known}"), "PRIMARY KEY"),
        (
            format!("SELECT * FROM hune_alert_outbox WHERE incident_id = {known} ORDER BY channel, seq"),
            "sqlite_autoindex_hune_alert_outbox_2",
        ),
        (
            format!("SELECT * FROM hune_alert_outbox WHERE status = 'pending' AND due_at <= {now} ORDER BY due_at LIMIT 64"),
            "hune_alert_outbox_due",
        ),
        (
            format!("SELECT uid FROM hune_alert_values WHERE run_at < {hour} ORDER BY run_at LIMIT 1000"),
            "hune_alert_values_run_at",
        ),
        (
            format!("SELECT uid FROM hune_alert_run_log WHERE run_at < {hour} ORDER BY run_at LIMIT 1000"),
            "hune_alert_run_log_run_at",
        ),
        (
            format!("SELECT id FROM hune_alert_transitions WHERE happened_at < {hour} ORDER BY happened_at LIMIT 1000"),
            "hune_alert_transitions_happened",
        ),
        (
            format!("SELECT id FROM hune_alert_incidents WHERE closed_at < {hour} ORDER BY closed_at LIMIT 100"),
            "hune_alert_incidents_closed",
        ),
        ("SELECT min(run_at) FROM hune_alert_values".to_owned(), "hune_alert_values_run_at"),
        (
            format!("SELECT * FROM hune_alert_transitions WHERE incident_id = {known} ORDER BY happened_at"),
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
        let text = plan(&sql);
        assert!(text.contains(index), "{sql}\n{text}");
    }
}

fn now_ms() -> i64 {
    i64::try_from(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()).unwrap()
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn al_t15_the_dispatcher_reads_the_due_rows_in_the_order_of_26_13_and_the_sends_of_a_channel() {
    let fx = open().await;
    let now_i = now_ms();
    let at = |secs: i64| (now_i + secs * 1000) * 1000;
    let inc = tid("8000", 1);
    let row = |n: u32, channel: &str, seq: i32, kind: &str, level: &str, due: i64| {
        format!(
            "INSERT INTO hune_alert_outbox (id, incident_id, channel, seq, kind, step, level, word, status, created_at, \
             due_at, attempts, first_attempt_at, last_attempt_at, final_failure, detail, body, finished_at) VALUES \
             ('{}', '{inc}', '{channel}', {seq}, '{kind}', 1, '{level}', NULL, 'pending', {}, {}, \
             0, NULL, NULL, 0, NULL, NULL, NULL);",
            tid("9000", n),
            at(0),
            at(due)
        )
    };
    let mut sql = format!(
        "INSERT INTO hune_alert_incidents VALUES ('{inc}', 'a1', 'firing', 'critical', {}, NULL, 'a1|firing');
         INSERT INTO hune_alert_incident_channels (incident_id, channel, step, created_at, repeat_from, next_seq) VALUES
           ('{inc}', 'a', 1, {0}, NULL, 2), ('{inc}', 'b', 1, {0}, NULL, 2), ('{inc}', 'c', 1, {0}, NULL, 2),
           ('{inc}', 'd', 1, {0}, NULL, 2);",
        at(-3600)
    );
    // a: an `opened` row at the level warning, then a `raised` row at the level critical that waits for it (rule 2).
    sql.push_str(&row(1, "a", 0, "opened", "warning", -10));
    sql.push_str(&row(2, "a", 1, "raised", "critical", -20));
    // b: critical, the newest due time; c: warning, the oldest due time; d: not due.
    sql.push_str(&row(3, "b", 0, "opened", "critical", -5));
    sql.push_str(&row(4, "c", 0, "opened", "warning", -30));
    sql.push_str(&row(5, "d", 0, "opened", "critical", 3600));
    // Two rows of one level and one due time go by the id.
    sql.push_str(&format!(
        "INSERT INTO hune_alert_incidents VALUES ('{0}', 'a2', 'firing', 'info', {1}, NULL, 'a2|firing');
         INSERT INTO hune_alert_incident_channels (incident_id, channel, step, created_at, repeat_from, next_seq) VALUES ('{0}', 'e', 1, {1}, NULL, 1), ('{0}', 'f', 1, {1}, NULL, 1);
         INSERT INTO hune_alert_outbox (id, incident_id, channel, seq, kind, step, level, word, status, created_at, due_at,
           attempts, first_attempt_at, last_attempt_at, final_failure, detail, body, finished_at) VALUES
           ('{2}', '{0}', 'f', 0, 'opened', 1, 'info', NULL, 'pending', {1}, {3}, 0, NULL, NULL, 0, NULL, NULL, NULL),
           ('{4}', '{0}', 'e', 0, 'opened', 1, 'info', NULL, 'pending', {1}, {3}, 0, NULL, NULL, 0, NULL, NULL, NULL);",
        tid("8000", 2),
        at(0),
        tid("9000", 6),
        day("2000-01-01"),
        tid("9000", 7)
    ));
    batch(&fx.path, &sql);
    let mut s = fx.state.session().unwrap();
    let now = UtcMillis::from_millis(now_i);
    let mut tx = s.begin().await.unwrap();
    let due = tx.due_rows(now, 64).await.unwrap();
    let order: Vec<String> = due.iter().map(|d| hune_store::state::types::id_text(d.row.id)).collect();
    assert_eq!(order, [tid("9000", 3), tid("9000", 4), tid("9000", 1), tid("9000", 6), tid("9000", 7)]);
    assert!(due.iter().all(|d| d.body.is_none()));
    assert_eq!(due[0].uid, "a1");
    // The single row by id.
    let one = tx.outbox_row(due[0].row.id).await.unwrap().expect("the row");
    assert_eq!(one.row, due[0].row);
    assert!(tx.outbox_row(id(77)).await.unwrap().is_none());
    drop(tx);
    // The inputs of the checks at render: the incident, the pairs and their rows, and the active silences only.
    batch(
        &fx.path,
        &format!(
            "INSERT INTO hune_alert_silences VALUES
               ('{}', 'a1', NULL, NULL, {a}, {b}, 'n', 'u', {c}, NULL, NULL),
               ('{}', NULL, 'ops', NULL, {a}, {b}, 'n', 'u', {c}, NULL, NULL),
               ('{}', 'a1', NULL, NULL, {d}, {b}, 'n', 'u', {c}, NULL, NULL),
               ('{}', NULL, 'other', NULL, {a}, {b}, 'n', 'u', {c}, NULL, NULL);",
            tid("b000", 1),
            tid("b000", 2),
            tid("b000", 3),
            tid("b000", 4),
            a = at(-60),
            b = at(3600),
            c = at(0),
            d = at(60),
        ),
    );
    let mut tx = s.begin().await.unwrap();
    let rr = tx.render_rows(&due[0].row, "a1", "ops", now).await.unwrap();
    assert_eq!(rr.incident.closed_at, None);
    assert_eq!(rr.pairs.len(), 4);
    assert_eq!(rr.pairs.iter().map(|p| p.rows.len()).sum::<usize>(), 5);
    assert_eq!(rr.silences.len(), 2);
    drop(tx);
    // At most the limit in one read: 70 pairs with a due row each.
    batch(
        &fx.path,
        &format!(
            "INSERT INTO hune_alert_incidents VALUES ('{0}', 'a3', 'firing', 'info', {1}, NULL, 'a3|firing');
             WITH RECURSIVE g(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM g WHERE n < 70)
             INSERT INTO hune_alert_incident_channels (incident_id, channel, step, created_at, repeat_from, next_seq) SELECT '{0}', 'z' || n, 1, {1}, NULL, 1 FROM g;
             WITH RECURSIVE g(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM g WHERE n < 70)
             INSERT INTO hune_alert_outbox (id, incident_id, channel, seq, kind, step, level, word, status, created_at,
               due_at, attempts, first_attempt_at, last_attempt_at, final_failure, detail, body, finished_at)
               SELECT printf('00000000-0000-7000-c000-%012x', n), '{0}', 'z' || n, 0, 'opened', 1,
               'info', NULL, 'pending', {1}, {2}, 0, NULL, NULL, 0, NULL, NULL, NULL FROM g;",
            tid("8000", 3),
            at(0),
            at(-60)
        ),
    );
    let mut tx = s.begin().await.unwrap();
    assert_eq!(tx.due_rows(now, 64).await.unwrap().len(), 64);
    drop(tx);
    // The sends of a channel: the rows that ended, newest first, with the filter `failed` and the bound of the rows
    // that a read examines.
    batch(
        &fx.path,
        &format!(
            "UPDATE hune_alert_outbox SET status = 'sent', attempts = 1, first_attempt_at = {a},
               last_attempt_at = {a}, word = 'FIRING', body = 't1', last_status = 201,
               targets = 2, finished_at = {a} WHERE id = '{}';
             UPDATE hune_alert_outbox SET status = 'failed', attempts = 1, first_attempt_at = {b},
               last_attempt_at = {b}, word = 'RAISED', body = 't2', last_status = 403,
               remote_code = 'forbidden_group', final_failure = 1, detail = 'status',
               finished_at = {b} WHERE id = '{}';",
            tid("9000", 1),
            tid("9000", 2),
            a = at(-180),
            b = at(-120),
        ),
    );
    let all = fx.state.alert_channel_sends("a", false, 10, 1000).await.unwrap();
    assert_eq!(all.iter().map(|r| r.row.status).collect::<Vec<_>>(), [RowStatus::Failed, RowStatus::Sent]);
    let r = &all[0].row;
    assert_eq!(
        (r.word.as_deref(), r.remote_code.as_deref(), r.last_status, r.final_failure),
        (Some("RAISED"), Some("forbidden_group"), Some(403), true)
    );
    assert_eq!((all[1].uid.as_str(), all[1].row.body.as_deref()), ("a1", Some("t1")));
    let failed = fx.state.alert_channel_sends("a", true, 10, 1000).await.unwrap();
    assert_eq!(failed.len(), 1);
    assert_eq!(
        fx.state.alert_channel_sends("a", false, 10, 1).await.unwrap().len(),
        1,
        "the bound of the examined rows"
    );
    let last = fx.state.alert_channel_last(&["a".to_owned()], 10).await.unwrap();
    assert_eq!(last.len(), 1);
    assert_eq!(last[0].recent, [RowStatus::Failed, RowStatus::Sent]);
    assert_eq!(last[0].last.as_ref().map(|r| r.status), Some(RowStatus::Failed));
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn the_bound_of_the_due_times_moves_each_pending_row_to_its_longest_wait() {
    let fx = open().await;
    let now_i = now_ms();
    let at = |secs: i64| (now_i + secs * 1000) * 1000;
    let inc = tid("8000", 1);
    // One pair for each row: the channel, `seq`, the kind, the step, the attempts, the status and the due time.
    let rows: [(&str, i32, &str, i32, i32, &str, i64); 10] = [
        ("a", 0, "opened", 1, 0, "pending", 2 * 3600),
        ("b", 0, "opened", 2, 0, "pending", 2 * 3600),
        ("c", 0, "opened", 2, 0, "pending", 8 * 86_400),
        ("d", 1, "raised", 1, 0, "pending", 2 * 3600),
        ("e", 1, "recovered", 1, 0, "pending", 2 * 3600),
        ("f", 1, "repeat", 1, 0, "pending", 5),
        ("g", 0, "opened", 1, 2, "pending", 3600),
        ("h", 0, "opened", 1, 6, "pending", 3600),
        ("i", 0, "opened", 1, 0, "pending", 10),
        ("j", 0, "opened", 1, 1, "sent", 3600),
    ];
    let mut sql = format!(
        "INSERT INTO hune_alert_incidents VALUES ('{inc}', 'a1', 'firing', 'critical', {}, NULL, 'a1|firing');",
        at(0)
    );
    for (n, (channel, seq, kind, step, attempts, status, due)) in rows.iter().enumerate() {
        let word = match *kind {
            "raised" => "RAISED",
            "recovered" => "RECOVERED",
            "repeat" => "REPEAT",
            _ => "FIRING",
        };
        let (word, body, when) = if *attempts > 0 {
            (format!("'{word}'"), "'t'".to_owned(), at(0).to_string())
        } else {
            ("NULL".to_owned(), "NULL".to_owned(), "NULL".to_owned())
        };
        let finished = if *status == "sent" { at(0).to_string() } else { "NULL".to_owned() };
        sql.push_str(&format!(
            "INSERT INTO hune_alert_incident_channels (incident_id, channel, step, created_at, repeat_from, next_seq) VALUES ('{inc}', '{channel}', {step}, {0}, NULL, {seq} + 1);
             INSERT INTO hune_alert_outbox (id, incident_id, channel, seq, kind, step, level, word, status, created_at,
               due_at, attempts, first_attempt_at, last_attempt_at, final_failure, detail, body, finished_at) VALUES
               ('{1}', '{inc}', '{channel}', {seq}, '{kind}', {step}, 'critical', {word}, '{status}', {0},
                {2}, {attempts}, {when}, {when}, 0, NULL, {body}, {finished});",
            at(0),
            tid("9000", u32::try_from(n).unwrap() + 1),
            at(*due)
        ));
    }
    batch(&fx.path, &sql);
    let mut s = fx.state.session().unwrap();
    let now = UtcMillis::from_millis(now_i);
    let waits = RowWaits {
        group_window_ms: 30_000,
        max_after_ms: 7 * 86_400_000,
        backoff_ms: [10_000, 30_000, 60_000, 120_000, 300_000],
    };
    let mut tx = s.begin().await.unwrap();
    assert_eq!(tx.bound_due_times(now, &waits).await.unwrap(), 7);
    tx.commit().await.unwrap();
    // The wait of each row after the bound, in seconds after `now`.
    let c = raw(&fx.path);
    let mut q = c.prepare("SELECT channel, due_at FROM hune_alert_outbox ORDER BY channel").unwrap();
    let wait: Vec<(String, f64)> = q
        .query_map([], |r| Ok((r.get::<_, String>(0)?, (r.get::<_, i64>(1)? - now_i * 1000) as f64 / 1e6)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let of = |c: &str| wait.iter().find(|(ch, _)| ch == c).map(|(_, w)| *w).unwrap();
    // Moved: an `opened` row of step 1, a `raised` row and a `recovered` row get the group window. An `opened` row of
    // a later step gets 7 days plus the window. A `repeat` row is due now. After the attempt 2, the wait after it;
    // after the attempt 6, the wait after the attempt 5.
    for (ch, want) in [("a", 30.0), ("c", 604_830.0), ("d", 30.0), ("e", 30.0), ("f", 0.0), ("g", 30.0), ("h", 300.0)] {
        assert!((of(ch) - want).abs() < 0.01, "{ch}: {} s, not {want} s", of(ch));
    }
    // Not moved: a later step that waits less than 7 days, a row inside its window, and a row that ended.
    assert!((of("b") - 7_200.0).abs() < 0.01, "b: {}", of("b"));
    assert!((of("i") - 10.0).abs() < 0.01, "i: {}", of("i"));
    assert!((of("j") - 3_600.0).abs() < 0.01, "j: {}", of("j"));
    // A second pass moves nothing.
    let mut tx = s.begin().await.unwrap();
    assert_eq!(tx.bound_due_times(now, &waits).await.unwrap(), 0);
}

#[tokio::test]
async fn a_transaction_that_drops_rolls_back_and_the_next_one_starts_clean() {
    let fx = open().await;
    let mut s = fx.state.session().unwrap();
    let a = alert();
    let t = 1_796_126_700_000;
    {
        let mut tx = s.begin().await.unwrap();
        let state = tx.read_alert("api-errors").await.unwrap();
        tx.apply("api-errors", &opening_run(&state, &a, t)).await.unwrap();
        // Dropped with no commit.
    }
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_incidents"), 0);
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_runs"), 0);
    // The next transaction is a new one.
    let mut tx = s.begin().await.unwrap();
    assert_eq!(tx.read_alert("api-errors").await.unwrap(), AlertState::default());
    let state = AlertState::default();
    tx.apply("api-errors", &opening_run(&state, &a, t)).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_incidents"), 1);
    // A failed statement of a transaction leaves it usable for the rollback: a constraint error is class 23.
    let mut tx = s.begin().await.unwrap();
    let e = tx.test_exec("INSERT INTO hune_alert_runs (uid) VALUES ('zz')").await.unwrap_err();
    assert!(e.is_integrity() && !e.ends_session(), "{e:?}");
    drop(tx);
    // A reader sees the committed rows while the writer holds a transaction (WAL).
    let mut tx = s.begin().await.unwrap();
    tx.test_exec("DELETE FROM hune_alert_values").await.unwrap();
    assert!(fx.state.alert_leader().await.unwrap().locked);
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_values"), 2);
    drop(tx);
    assert_eq!(count(&fx.path, "SELECT count(*) FROM hune_alert_values"), 2);
}
