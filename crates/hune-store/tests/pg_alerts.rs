// SPDX-License-Identifier: MIT OR Apache-2.0
//! The tests of schema step 4 on a real PostgreSQL server (32.8): the constraints of the twelve tables (AL-T04), the
//! rights of the application role on them (AL-T03) and the check of the objects (AL-T06). The tests of the alert
//! documents of the store are in `pg_suite.rs`, and the tools in `pg_transfer.rs`.
//!
//! The tests are ignored without a server: run `tests/ci/store-pg.sh`.
#![cfg(feature = "conformance")]

mod pg_support;

use std::collections::{BTreeMap, BTreeSet};

use hune_store::SchemaErrorKind;
use pg_support::{backend, config};

const T0: &str = "'2026-01-02 00:00:00+00'";
const T1: &str = "'2026-01-02 01:00:00+00'";
const BEFORE: &str = "'2026-01-01 00:00:00+00'";
const I1: &str = "'00000000-0000-7000-8000-000000000001'";
const I2: &str = "'00000000-0000-7000-8000-000000000002'";
const UNKNOWN: &str = "'00000000-0000-7000-8000-000000000099'";
const MID: &str = "'00000000-0000-7000-8000-000000000007'";
const BIG_DOC: &str = "repeat('x', 1048577)";
const LONG_KEY: &str = "repeat('a=', 257)";
const NAN: &str = "'NaN'::double precision";

/// A valid row of each table of step 4, as columns and SQL values. The rows of the child tables refer to the
/// incident `I1` and to its pair with the channel `ops`, which the test makes first.
fn base_rows() -> BTreeMap<&'static str, Vec<(&'static str, String)>> {
    let e = format!("'{}'", "a".repeat(64));
    let r = |pairs: &[(&'static str, &str)]| pairs.iter().map(|(c, v)| (*c, (*v).to_owned())).collect::<Vec<_>>();
    let mut m = BTreeMap::new();
    m.insert(
        "hune_alerts",
        r(&[
            ("uid", "'a1'"),
            ("folder_id", "'f'"),
            ("version", "1"),
            ("etag", &e),
            ("format_version", "1"),
            ("title", "'T'"),
            ("document", "'{}'"),
            ("updated_at", T0),
            ("updated_by", "'u'"),
        ]),
    );
    m.insert(
        "hune_alert_versions",
        r(&[
            ("uid", "'a1'"),
            ("version", "1"),
            ("kind", "'create'"),
            ("folder_id", "'f'"),
            ("document", "'{}'"),
            ("etag", &e),
            ("saved_at", T0),
            ("saved_by", "'u'"),
            ("message", "''"),
            ("save_id", "NULL"),
        ]),
    );
    m.insert(
        "hune_alert_runs",
        r(&[
            ("uid", "'a1'"),
            ("etag", &e),
            ("last_run_at", T0),
            ("duration_ms", "10"),
            ("class", "'decided'"),
            ("code", "NULL"),
            ("ref", "NULL"),
            ("reason", "NULL"),
            ("effect", "'decided'"),
            ("last_decided_at", T0),
            ("failing_since", "NULL"),
            ("items", "1"),
            ("in_breach", "0"),
            ("firing", "0"),
            ("clearing", "0"),
            ("worst_key", "'host=a'"),
            ("worst_value", "1.0"),
            ("worst_level", "'warning'"),
            ("next_run_at", T1),
            ("instance", MID),
        ]),
    );
    m.insert(
        "hune_alert_run_log",
        r(&[
            ("uid", "'a1'"),
            ("run_at", T0),
            ("duration_ms", "10"),
            ("class", "'decided'"),
            ("code", "NULL"),
            ("ref", "NULL"),
            ("effect", "'decided'"),
        ]),
    );
    m.insert(
        "hune_alert_series",
        r(&[
            ("uid", "'a1'"),
            ("kind", "'firing'"),
            ("series_key", "'host=a'"),
            ("state", "'breach'"),
            ("level", "'warning'"),
            ("breach_since", T0),
            ("clear_since", "NULL"),
            ("last_value", "1.0"),
            ("last_code", "NULL"),
            ("last_ref", "NULL"),
            ("last_reason", "NULL"),
        ]),
    );
    m.insert(
        "hune_alert_values",
        r(&[
            ("uid", "'a1'"),
            ("run_at", T0),
            ("series_key", "'host=a'"),
            ("input_value", "1.0"),
            ("level", "'warning'"),
        ]),
    );
    m.insert(
        "hune_alert_incidents",
        r(&[
            ("id", I2),
            ("uid", "'a2'"),
            ("kind", "'firing'"),
            ("level", "'warning'"),
            ("opened_at", T0),
            ("closed_at", "NULL"),
            ("open_key", "'a2|firing'"),
        ]),
    );
    m.insert(
        "hune_alert_members",
        r(&[
            ("incident_id", I1),
            ("series_key", "'host=b'"),
            ("level", "'warning'"),
            ("last_value", "1.0"),
            ("last_code", "NULL"),
            ("last_ref", "NULL"),
            ("last_reason", "NULL"),
            ("joined_at", T0),
            ("left_at", "NULL"),
            ("leave_reason", "NULL"),
        ]),
    );
    m.insert(
        "hune_alert_incident_channels",
        r(&[
            ("incident_id", I1),
            ("channel", "'ch2'"),
            ("step", "1"),
            ("created_at", T0),
            ("repeat_from", "NULL"),
            ("next_seq", "1"),
            ("dest", "''"),
            ("dest_label", "NULL"),
        ]),
    );
    m.insert(
        "hune_alert_outbox",
        r(&[
            ("id", "'00000000-0000-7000-8000-000000000003'"),
            ("incident_id", I1),
            ("channel", "'ops'"),
            ("dest", "''"),
            ("seq", "1"),
            ("kind", "'raised'"),
            ("step", "1"),
            ("level", "'warning'"),
            ("word", "NULL"),
            ("status", "'pending'"),
            ("created_at", T0),
            ("due_at", T0),
            ("attempts", "0"),
            ("first_attempt_at", "NULL"),
            ("last_attempt_at", "NULL"),
            ("last_status", "NULL"),
            ("remote_code", "NULL"),
            ("final_failure", "false"),
            ("targets", "NULL"),
            ("detail", "NULL"),
            ("body", "NULL"),
            ("finished_at", "NULL"),
        ]),
    );
    m.insert(
        "hune_alert_transitions",
        r(&[
            ("id", "'00000000-0000-7000-8000-000000000004'"),
            ("incident_id", I1),
            ("happened_at", T0),
            ("kind", "'incident_open'"),
            ("series_key", "NULL"),
            ("channel", "NULL"),
            ("message_id", "NULL"),
            ("detail", "NULL"),
        ]),
    );
    m.insert(
        "hune_alert_silences",
        r(&[
            ("id", "'00000000-0000-7000-8000-000000000005'"),
            ("uid", "'a1'"),
            ("folder_id", "NULL"),
            ("series_key", "NULL"),
            ("starts_at", T0),
            ("ends_at", T1),
            ("note", "'n'"),
            ("created_by", "'u'"),
            ("created_at", T0),
            ("cancelled_at", "NULL"),
            ("cancelled_by", "NULL"),
        ]),
    );
    m
}

/// One case of AL-T04: the table, the constraint that the row breaks (its name without the table prefix), and the
/// columns that change in the valid row.
type Case = (&'static str, &'static str, Vec<(&'static str, String)>);

fn case(table: &'static str, constraint: &'static str, changes: &[(&'static str, &str)]) -> Case {
    (table, constraint, changes.iter().map(|(c, v)| (*c, (*v).to_owned())).collect())
}

/// The rows that break each `CHECK` of 26.3, one row for each constraint. A row breaks only its constraint: PostgreSQL
/// checks the constraints of a table in the order of their names and names the first that fails.
fn cases() -> Vec<Case> {
    let attempted: &[(&str, &str)] =
        &[("attempts", "1"), ("first_attempt_at", T0), ("last_attempt_at", T0), ("body", "'b'"), ("word", "'RAISED'")];
    let with = |extra: &[(&'static str, &'static str)]| {
        let mut v: Vec<(&'static str, &str)> = attempted.iter().map(|(c, v)| (*c, *v)).collect();
        v.extend_from_slice(extra);
        v
    };
    let error_run: &[(&str, &str)] =
        &[("class", "'error'"), ("code", "'e'"), ("reason", "'r'"), ("effect", "'error'"), ("failing_since", T0)];
    let run = |extra: &[(&'static str, &'static str)]| {
        let mut v: Vec<(&'static str, &str)> = error_run.iter().map(|(c, v)| (*c, *v)).collect();
        v.extend_from_slice(extra);
        v
    };
    let error_series: &[(&str, &str)] = &[
        ("kind", "'error'"),
        ("series_key", "'run'"),
        ("last_code", "'e'"),
        ("last_reason", "'r'"),
        ("last_value", "NULL"),
    ];
    let series = |extra: &[(&'static str, &'static str)]| {
        let mut v: Vec<(&'static str, &str)> = error_series.iter().map(|(c, v)| (*c, *v)).collect();
        v.extend_from_slice(extra);
        v
    };
    let run_member: &[(&str, &str)] =
        &[("series_key", "'run'"), ("last_code", "'e'"), ("last_reason", "'r'"), ("last_value", "NULL")];
    let member = |extra: &[(&'static str, &'static str)]| {
        let mut v: Vec<(&'static str, &str)> = run_member.iter().map(|(c, v)| (*c, *v)).collect();
        v.extend_from_slice(extra);
        v
    };
    let a = "hune_alerts";
    let v = "hune_alert_versions";
    let r = "hune_alert_runs";
    let l = "hune_alert_run_log";
    let s = "hune_alert_series";
    let x = "hune_alert_values";
    let i = "hune_alert_incidents";
    let m = "hune_alert_members";
    let c = "hune_alert_incident_channels";
    let o = "hune_alert_outbox";
    let t = "hune_alert_transitions";
    let si = "hune_alert_silences";
    vec![
        case(a, "document_check", &[("document", BIG_DOC)]),
        case(a, "etag_check", &[("etag", "'x'")]),
        case(a, "folder_id_check", &[("folder_id", "'F!'")]),
        case(a, "format_version_check", &[("format_version", "0")]),
        case(a, "title_check", &[("title", "''")]),
        case(a, "uid_check", &[("uid", "'A'")]),
        case(a, "updated_by_check", &[("updated_by", "''")]),
        case(a, "version_check", &[("version", "0")]),
        case(v, "check", &[("document", "NULL")]),
        case(v, "check1", &[("etag", "NULL")]),
        case(v, "document_check", &[("document", BIG_DOC)]),
        case(v, "etag_check", &[("etag", "'x'")]),
        case(v, "folder_id_check", &[("folder_id", "'F!'")]),
        case(v, "kind_check", &[("kind", "'import'")]),
        case(v, "message_check", &[("message", "repeat('m', 501)")]),
        case(v, "saved_by_check", &[("saved_by", "''")]),
        case(v, "uid_check", &[("uid", "'A'")]),
        case(v, "version_check", &[("version", "0")]),
        case(r, "check", &[("code", "'x'")]),
        case(r, "check1", &[("reason", "'r'")]),
        case(r, "check2", &[("effect", "'ok'")]),
        case(r, "check3", &run(&[("effect", "'not_run'")])),
        case(r, "check4", &run(&[("class", "'no_data'"), ("code", "'other'")])),
        case(r, "check5", &[("ref", "'A'")]),
        case(r, "check6", &[("failing_since", T0)]),
        case(r, "check7", &run(&[("failing_since", "NULL")])),
        case(r, "check8", &[("items", "NULL")]),
        case(r, "check9", &[("last_decided_at", "NULL"), ("items", "NULL")]),
        case(r, "check10", &[("worst_value", "NULL")]),
        case(r, "check11", &[("worst_key", "NULL"), ("worst_value", "NULL")]),
        case(r, "class_check", &run(&[("class", "'x'"), ("code", "'x'")])),
        case(r, "clearing_check", &[("clearing", "-1")]),
        case(r, "code_check", &run(&[("code", "'BAD'")])),
        case(r, "duration_ms_check", &[("duration_ms", "-1")]),
        case(r, "effect_check", &run(&[("effect", "'x'")])),
        case(r, "etag_check", &[("etag", "'x'")]),
        case(r, "firing_check", &[("firing", "-1")]),
        case(r, "in_breach_check", &[("in_breach", "-1")]),
        case(r, "items_check", &[("items", "-1")]),
        case(r, "reason_check", &run(&[("reason", "'\u{e9}'")])),
        case(r, "ref_check", &run(&[("ref", "'1bad'")])),
        case(r, "uid_check", &[("uid", "'A'")]),
        case(r, "worst_key_check", &[("worst_key", LONG_KEY)]),
        case(r, "worst_key_check1", &[("worst_key", "'nokey'")]),
        case(r, "worst_level_check", &[("worst_level", "'x'")]),
        case(r, "worst_value_check", &[("worst_value", NAN)]),
        case(l, "check", &[("code", "'x'")]),
        case(l, "check1", &[("effect", "'ok'")]),
        case(l, "check2", &[("class", "'error'"), ("code", "'e'"), ("effect", "'not_run'")]),
        case(l, "check3", &[("class", "'no_data'"), ("code", "'other'"), ("effect", "'error'")]),
        case(l, "check4", &[("ref", "'A'")]),
        case(l, "class_check", &[("class", "'x'"), ("code", "'x'"), ("effect", "'error'")]),
        case(l, "code_check", &[("class", "'error'"), ("code", "'BAD'"), ("effect", "'error'")]),
        case(l, "duration_ms_check", &[("duration_ms", "-1")]),
        case(l, "effect_check", &[("class", "'error'"), ("code", "'e'"), ("effect", "'x'")]),
        case(l, "ref_check", &[("class", "'error'"), ("code", "'e'"), ("effect", "'error'"), ("ref", "'1bad'")]),
        case(l, "uid_check", &[("uid", "'A'")]),
        case(s, "check", &[("series_key", "'run'")]),
        case(s, "check1", &[("state", "'clearing'")]),
        case(s, "check2", &[("state", "'clearing'"), ("clear_since", BEFORE)]),
        case(s, "check3", &series(&[("last_value", "1.0")])),
        case(s, "check4", &[("last_code", "'e'"), ("last_reason", "'r'")]),
        case(s, "check5", &series(&[("last_reason", "NULL")])),
        case(s, "check6", &[("last_ref", "'A'")]),
        case(s, "kind_check", &[("kind", "'x'"), ("last_value", "NULL")]),
        case(s, "last_code_check", &series(&[("last_code", "'BAD'")])),
        case(s, "last_reason_check", &series(&[("last_reason", "'\u{e9}'")])),
        case(s, "last_ref_check", &series(&[("last_ref", "'1bad'")])),
        case(s, "last_value_check", &[("last_value", NAN)]),
        case(s, "level_check", &[("level", "'x'")]),
        case(s, "series_key_check", &[("series_key", LONG_KEY)]),
        case(s, "series_key_check1", &[("series_key", "'nokey'")]),
        case(s, "state_check", &[("state", "'x'")]),
        case(s, "uid_check", &[("uid", "'A'")]),
        case(x, "input_value_check", &[("input_value", "'Infinity'::double precision")]),
        case(x, "level_check", &[("level", "'x'")]),
        case(x, "series_key_check", &[("series_key", LONG_KEY)]),
        case(x, "series_key_check1", &[("series_key", "'nokey'")]),
        case(x, "uid_check", &[("uid", "'A'")]),
        case(i, "check", &[("closed_at", T1)]),
        case(i, "check1", &[("closed_at", BEFORE), ("open_key", "NULL")]),
        case(i, "check2", &[("open_key", "'a2|error'")]),
        case(i, "kind_check", &[("kind", "'x'"), ("open_key", "'a2|x'")]),
        case(i, "level_check", &[("level", "'x'")]),
        case(i, "uid_check", &[("uid", "'A'"), ("open_key", "'A|firing'")]),
        case(m, "check", &[("series_key", "'run'")]),
        case(m, "check1", &member(&[("last_value", "1.0")])),
        case(m, "check2", &member(&[("last_reason", "NULL")])),
        case(m, "check3", &[("last_ref", "'A'")]),
        case(m, "check4", &[("left_at", T1)]),
        case(m, "check5", &[("left_at", BEFORE), ("leave_reason", "'recovered'")]),
        case(m, "last_code_check", &member(&[("last_code", "'BAD'")])),
        case(m, "last_reason_check", &member(&[("last_reason", "'\u{e9}'")])),
        case(m, "last_ref_check", &member(&[("last_ref", "'1bad'")])),
        case(m, "last_value_check", &[("last_value", NAN)]),
        case(m, "leave_reason_check", &[("left_at", T1), ("leave_reason", "'x'")]),
        case(m, "level_check", &[("level", "'x'")]),
        case(m, "series_key_check", &[("series_key", LONG_KEY)]),
        case(m, "series_key_check1", &[("series_key", "'nokey'")]),
        case(c, "channel_check", &[("channel", "'BAD!'")]),
        case(c, "dest_check", &[("dest", "'12a'")]),
        case(c, "dest_label_check", &[("dest", "'1'"), ("dest_label", "''")]),
        case(c, "next_seq_check", &[("next_seq", "0")]),
        case(c, "step_check", &[("step", "5")]),
        case(o, "attempts_check", &with(&[("attempts", "7")])),
        case(o, "body_check", &with(&[("body", BIG_DOC)])),
        case(o, "channel_check", &[("channel", "'BAD!'")]),
        case(o, "dest_check", &[("dest", "'-'")]),
        case(o, "check", &[("kind", "'opened'")]),
        case(o, "check1", &with(&[("status", "'sent'")])),
        case(o, "check10", &[("final_failure", "true")]),
        case(o, "check11", &[("remote_code", "'500'")]),
        case(o, "check12", &[("targets", "1")]),
        case(o, "check2", &[("first_attempt_at", T0)]),
        case(o, "check3", &[("last_attempt_at", T0)]),
        case(o, "check4", &with(&[("first_attempt_at", T1)])),
        case(o, "check5", &with(&[("body", "NULL"), ("word", "NULL")])),
        case(o, "check6", &[("word", "'RAISED'")]),
        case(o, "check7", &with(&[("word", "'RECOVERED'")])),
        case(o, "check8", &[("status", "'sent'"), ("finished_at", T0)]),
        case(o, "check9", &[("status", "'failed'"), ("finished_at", T0)]),
        case(o, "detail_check", &[("status", "'failed'"), ("finished_at", T0), ("detail", "'BAD'")]),
        case(o, "kind_check", &[("kind", "'x'")]),
        case(o, "last_status_check", &with(&[("last_status", "99")])),
        case(o, "level_check", &[("level", "'x'")]),
        case(o, "remote_code_check", &with(&[("remote_code", "'0bad'")])),
        case(o, "seq_check", &[("seq", "-1")]),
        case(o, "status_check", &[("status", "'x'"), ("finished_at", T0)]),
        case(o, "step_check", &[("step", "0")]),
        case(o, "targets_check", &with(&[("status", "'sent'"), ("finished_at", T0), ("targets", "-1")])),
        case(t, "channel_check", &[("kind", "'message_sent'"), ("channel", "'BAD!'"), ("message_id", MID)]),
        case(t, "check", &[("kind", "'join'")]),
        case(t, "check1", &[("kind", "'message_sent'")]),
        case(t, "check2", &[("message_id", MID)]),
        case(t, "check3", &[("kind", "'level_rise'")]),
        case(t, "detail_check", &[("kind", "'level_rise'"), ("detail", "'BAD'")]),
        case(t, "kind_check", &[("kind", "'x'")]),
        case(t, "series_key_check", &[("kind", "'join'"), ("series_key", LONG_KEY)]),
        case(t, "series_key_check1", &[("kind", "'join'"), ("series_key", "'nokey'")]),
        case(si, "cancelled_by_check", &[("cancelled_at", T1), ("cancelled_by", "''")]),
        case(si, "check", &[("uid", "NULL")]),
        case(si, "check1", &[("uid", "NULL"), ("folder_id", "'f'"), ("series_key", "'host=a'")]),
        case(si, "check2", &[("ends_at", T0)]),
        case(si, "check3", &[("cancelled_at", T1)]),
        case(si, "check4", &[("cancelled_at", BEFORE), ("cancelled_by", "'u'")]),
        case(si, "created_by_check", &[("created_by", "''")]),
        case(si, "folder_id_check", &[("uid", "NULL"), ("folder_id", "'F!'")]),
        case(si, "note_check", &[("note", "''")]),
        case(si, "series_key_check", &[("series_key", LONG_KEY)]),
        case(si, "series_key_check1", &[("series_key", "'nokey'")]),
        case(si, "uid_check", &[("uid", "'A'")]),
    ]
}

/// The constraints of 26.3 that a row cannot break alone: a word outside the list of `word_check` also breaks
/// `check7`, which lists the word of each kind of row. PostgreSQL names `check7` first.
const SHADOWED: &[(&str, &str, &str)] = &[("hune_alert_outbox", "word_check", "check7")];

/// The text of an insert of a row: the valid row with the changes.
fn insert(table: &str, base: &[(&'static str, String)], changes: &[(&'static str, String)]) -> String {
    let mut cols = Vec::new();
    let mut vals = Vec::new();
    for (col, val) in base {
        cols.push(*col);
        // The last change of a column wins: a case adds its own change after the changes that it shares.
        vals.push(changes.iter().rev().find(|(c, _)| c == col).map_or(val.clone(), |(_, v)| v.clone()));
    }
    for (c, _) in changes {
        assert!(base.iter().any(|(b, _)| b == c), "{table}: the column {c} is not in the valid row");
    }
    format!("INSERT INTO public.{table} ({}) VALUES ({})", cols.join(", "), vals.join(", "))
}

/// The result of one statement in its own savepoint: `Ok` or the SQLSTATE and the name of the constraint.
async fn try_row(c: &tokio_postgres::Client, sql: &str) -> Result<(), (String, String)> {
    c.batch_execute("SAVEPOINT row").await.expect("savepoint");
    let r = c.batch_execute(sql).await;
    c.batch_execute("ROLLBACK TO SAVEPOINT row").await.expect("rollback to the savepoint");
    match r {
        Ok(()) => Ok(()),
        Err(e) => {
            let db = e.as_db_error().unwrap_or_else(|| panic!("{sql}: {e}"));
            Err((db.code().code().to_owned(), db.constraint().unwrap_or_default().to_owned()))
        }
    }
}

/// AL-T04: each `CHECK` of 26.3 refuses a row that breaks it with SQLSTATE `23514`, with one row for each `CHECK`. A
/// null `folder_id` of a document table gives `23502`, and a child row with no parent gives `23503` (26.4 rule 13).
/// The valid rows of the test insert without an error, so each refusal comes from its constraint.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn al_t04_each_check_of_step_4_refuses_a_bad_row() {
    let cfg = config();
    let db = backend().new_database().await;
    let admin = cfg.admin(&db).await;
    let c = &admin.client;
    c.batch_execute(&format!(
        "INSERT INTO public.hune_alert_incidents (id, uid, kind, level, opened_at, closed_at, open_key) \
         VALUES ({I1}, 'a1', 'firing', 'warning', {T0}, NULL, 'a1|firing'); \
         INSERT INTO public.hune_alert_incident_channels (incident_id, channel, step, created_at, repeat_from, next_seq) \
         VALUES ({I1}, 'ops', 1, {T0}, NULL, 1)"
    ))
    .await
    .expect("the parent rows");
    c.batch_execute("BEGIN").await.unwrap();
    let base = base_rows();
    // Each valid row inserts.
    for (table, row) in &base {
        assert_eq!(try_row(c, &insert(table, row, &[])).await, Ok(()), "AL-T04: the valid row of {table}");
    }
    // Each CHECK of the database has a case, and each case names a CHECK of the database.
    let rows = c
        .query(
            "SELECT conname::text FROM pg_constraint WHERE contype = 'c' AND conrelid::regclass::text LIKE 'hune_alert%'",
            &[],
        )
        .await
        .unwrap();
    let in_db: BTreeSet<String> = rows.iter().map(|r| r.get::<_, String>(0)).collect();
    let cases = cases();
    let mut covered: BTreeSet<String> = cases.iter().map(|(t, k, _)| format!("{t}_{k}")).collect();
    covered.extend(SHADOWED.iter().map(|(t, k, _)| format!("{t}_{k}")));
    assert_eq!(in_db, covered, "AL-T04: one case for each CHECK of step 4");
    assert_eq!(in_db.len(), 152, "AL-T04: the CHECKs of 26.3, 26.3a and 26.3b");
    for (table, constraint, changes) in &cases {
        let sql = insert(table, &base[table], changes);
        let got = try_row(c, &sql).await;
        assert_eq!(got, Err(("23514".to_owned(), format!("{table}_{constraint}"))), "AL-T04: {sql}");
    }
    // A shadowed CHECK still refuses the row, with the name of the constraint that comes first.
    let word = insert(
        "hune_alert_outbox",
        &base["hune_alert_outbox"],
        &[
            ("attempts", "1".to_owned()),
            ("first_attempt_at", T0.to_owned()),
            ("last_attempt_at", T0.to_owned()),
            ("body", "'b'".to_owned()),
            ("word", "'X'".to_owned()),
        ],
    );
    assert_eq!(try_row(c, &word).await, Err(("23514".to_owned(), "hune_alert_outbox_check7".to_owned())));
    // A null folder of a document table (22.17).
    for table in ["hune_alerts", "hune_alert_versions"] {
        let sql = insert(table, &base[table], &[("folder_id", "NULL".to_owned())]);
        assert_eq!(try_row(c, &sql).await.map_err(|e| e.0), Err("23502".to_owned()), "AL-T04: {sql}");
    }
    // A child row with no parent (26.4 rule 4).
    for table in ["hune_alert_members", "hune_alert_incident_channels", "hune_alert_transitions"] {
        let sql = insert(table, &base[table], &[("incident_id", UNKNOWN.to_owned())]);
        assert_eq!(try_row(c, &sql).await.map_err(|e| e.0), Err("23503".to_owned()), "AL-T04: {sql}");
    }
    let sql = insert("hune_alert_outbox", &base["hune_alert_outbox"], &[("channel", "'nopair'".to_owned())]);
    assert_eq!(
        try_row(c, &sql).await.map_err(|e| e.0),
        Err("23503".to_owned()),
        "AL-T04: an outbox row needs its pair"
    );
    // One open incident of each alert and kind (26.4 rule 5).
    let sql = insert(
        "hune_alert_incidents",
        &base["hune_alert_incidents"],
        &[("id", UNKNOWN.to_owned()), ("uid", "'a1'".to_owned()), ("open_key", "'a1|firing'".to_owned())],
    );
    assert_eq!(try_row(c, &sql).await.map_err(|e| e.0), Err("23505".to_owned()), "AL-T04: one open incident");
    // A parent with a child cannot go: the retention deletes the children first (26.4 rule 4).
    let sql = format!("DELETE FROM public.hune_alert_incidents WHERE id = {I1}");
    let got = try_row(c, &sql).await.map_err(|e| e.0);
    assert!(
        matches!(got.as_ref().map_err(String::as_str), Err("23001" | "23503")),
        "AL-T04: ON DELETE RESTRICT: {got:?}"
    );
    c.batch_execute("ROLLBACK").await.unwrap();
}

/// AL-T03: the application role has the rights of 26.7 on the twelve tables, `PUBLIC` has none, and the role cannot run
/// DDL on a table of step 4 (SP-42).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn al_t03_the_rights_of_the_application_role() {
    let cfg = config();
    let db = backend().new_database().await;
    let admin = cfg.admin(&db).await;
    let rows = admin
        .client
        .query(
            "SELECT c.relname::text, a.privilege_type::text, COALESCE(pg_get_userbyid(NULLIF(a.grantee, 0)), 'PUBLIC') \
               FROM pg_class c, LATERAL aclexplode(COALESCE(c.relacl, acldefault('r', c.relowner))) a \
              WHERE c.relnamespace = 'public'::regnamespace AND c.relkind = 'r' AND c.relname LIKE 'hune_alert%' \
                AND a.grantee <> c.relowner ORDER BY 1, 2",
            &[],
        )
        .await
        .unwrap();
    let got: BTreeSet<(String, String, String)> = rows.iter().map(|r| (r.get(0), r.get(1), r.get(2))).collect();
    let mut want = BTreeSet::new();
    for (table, update) in [
        ("hune_alerts", true),
        ("hune_alert_versions", false),
        ("hune_alert_runs", true),
        ("hune_alert_run_log", false),
        ("hune_alert_series", true),
        ("hune_alert_values", false),
        ("hune_alert_incidents", true),
        ("hune_alert_members", true),
        ("hune_alert_incident_channels", true),
        ("hune_alert_outbox", true),
        ("hune_alert_transitions", false),
        ("hune_alert_silences", true),
    ] {
        for right in ["SELECT", "INSERT", "UPDATE", "DELETE"] {
            if update || right != "UPDATE" {
                want.insert((table.to_owned(), right.to_owned(), cfg.app_user.clone()));
            }
        }
    }
    assert_eq!(got, want, "AL-T03: the ACLs of the twelve tables equal 26.7, and PUBLIC has no right");
    let mut c = tokio_postgres::Config::new();
    c.host(&cfg.host).port(cfg.port).user(&cfg.app_user).password(&cfg.app_password).dbname(&db);
    let (client, conn) = c.connect(tokio_postgres::NoTls).await.expect("the application role");
    let task = tokio::spawn(async move { drop(conn.await) });
    for sql in [
        "ALTER TABLE public.hune_alerts ADD COLUMN x int",
        "DROP TABLE public.hune_alert_silences",
        "TRUNCATE public.hune_alert_outbox",
        "CREATE INDEX x_idx ON public.hune_alert_runs (uid)",
        "UPDATE public.hune_alert_versions SET message = ''",
        "UPDATE public.hune_alert_transitions SET detail = NULL",
    ] {
        let e = client.batch_execute(sql).await.expect_err(sql);
        assert_eq!(e.code().map(|c| c.code()), Some("42501"), "AL-T03 {sql}: {e}");
    }
    task.abort();
}

/// AL-T06: the check of the objects refuses a trigger, a rule, a policy and a changed column on a table of step 4. The
/// internal triggers of the foreign keys pass (26.5 rule 1).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn al_t06_a_changed_table_of_step_4_is_refused() {
    let cfg = config();
    // The internal triggers of the foreign keys: a second start finds the schema current.
    let db = backend().new_database().await;
    let n: i64 = cfg
        .admin(&db)
        .await
        .client
        .query_one(
            "SELECT count(*) FROM pg_trigger WHERE tgisinternal AND tgrelid::regclass::text LIKE 'hune_alert%'",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert!(n > 0, "AL-T06: the foreign keys of step 4 make internal triggers");
    cfg.prepare(&db).await.expect("AL-T06: the internal triggers pass");
    for (sql, needle) in [
        (
            "CREATE FUNCTION public.t_x() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NEW; END$$; \
             CREATE TRIGGER t_x BEFORE INSERT ON public.hune_alert_outbox FOR EACH ROW EXECUTE FUNCTION public.t_x()",
            "trigger t_x on public.hune_alert_outbox",
        ),
        ("CREATE RULE r_x AS ON UPDATE TO public.hune_alerts DO ALSO NOTHING", "rule r_x on public.hune_alerts"),
        ("CREATE POLICY p_x ON public.hune_alert_silences USING (true)", "policy p_x on public.hune_alert_silences"),
        (
            "ALTER TABLE public.hune_alert_runs ADD COLUMN extra integer",
            "public.hune_alert_runs does not match schema 6",
        ),
        (
            "ALTER TABLE public.hune_alert_outbox ADD COLUMN extra integer",
            "public.hune_alert_outbox does not match schema 6",
        ),
        (
            "ALTER TABLE public.hune_alert_incident_channels ALTER COLUMN dest DROP DEFAULT",
            "public.hune_alert_incident_channels does not match schema 6",
        ),
        (
            "ALTER TABLE public.hune_alert_values ALTER COLUMN level SET DEFAULT 'info'",
            "public.hune_alert_values does not match schema 6",
        ),
    ] {
        let db = backend().new_database().await;
        cfg.admin(&db).await.client.batch_execute(sql).await.expect(sql);
        let e = cfg.prepare(&db).await.expect_err(sql);
        assert_eq!(e.kind, SchemaErrorKind::Refused, "{sql}: {e}");
        assert_eq!(e.key, "storage.postgres.database", "{sql}: {e}");
        assert!(e.message.contains(needle), "AL-T06 {sql}: {e}");
    }
}

/// AL-T43 and AL-T42: a database of schema 5 gets step 6. Each row stays with `dest` = the empty text and `dest_label`
/// null, and the rows of the other tables do not change. The catalog then equals the catalog of a new database, and
/// the table of the choices is gone.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn al_t42_and_al_t43_step_6_runs_on_a_database_of_schema_5_and_keeps_each_row() {
    let cfg = config();
    let old = backend().fresh_name();
    cfg.empty_database(&old).await;
    let mut events = Vec::new();
    hune_store::postgres::prepare_schema_with(
        &cfg.app_options(&old, 100),
        &cfg.owner_options(),
        &pg_support::plan5(),
        &mut |e| events.push(e),
    )
    .await
    .expect("a database of schema 5");
    assert!(events.iter().any(|e| matches!(e, hune_store::SchemaEvent::Created { to: 5, .. })), "{events:?}");
    let admin = cfg.admin(&old).await;
    admin
        .client
        .batch_execute(&format!(
            "INSERT INTO public.hune_alert_incidents (id, uid, kind, level, opened_at, closed_at, open_key) \
               VALUES ({I1}, 'a1', 'firing', 'warning', {T0}, NULL, 'a1|firing'); \
             INSERT INTO public.hune_alert_incident_channels (incident_id, channel, step, created_at, repeat_from, next_seq) \
               VALUES ({I1}, 'ops', 1, {T0}, NULL, 3); \
             INSERT INTO public.hune_alert_outbox (id, incident_id, channel, seq, kind, step, level, word, status, created_at, \
               due_at, attempts, first_attempt_at, last_attempt_at, final_failure, detail, body, finished_at) VALUES \
               ('00000000-0000-7000-8000-0000000000a1', {I1}, 'ops', 1, 'raised', 1, 'warning', 'RAISED', 'sent', {T0}, {T0}, \
                1, {T0}, {T0}, false, NULL, 'x', {T0}), \
               ('00000000-0000-7000-8000-0000000000a2', {I1}, 'ops', 2, 'repeat', 1, 'warning', NULL, 'pending', {T0}, {T0}, \
                0, NULL, NULL, false, NULL, NULL, NULL); \
             INSERT INTO public.hune_alert_channel_targets (channel, target_id, target_label, changed_by, changed_at) \
               VALUES ('chat-discord', '123', 'Acme', 'u', {T0})"
        ))
        .await
        .expect("the rows of schema 5");
    let others = "SELECT count(*) FROM public.hune_alert_incidents";
    let before: i64 = admin.client.query_one(others, &[]).await.unwrap().get(0);
    let events = cfg.prepare(&old).await.expect("step 6");
    assert!(events.iter().any(|e| matches!(e, hune_store::SchemaEvent::Migrated { from: 5, to: 6, .. })), "{events:?}");
    let pair = admin
        .client
        .query_one("SELECT dest, dest_label, next_seq FROM public.hune_alert_incident_channels", &[])
        .await
        .unwrap();
    assert_eq!(
        (pair.get::<_, String>(0), pair.get::<_, Option<String>>(1), pair.get::<_, i32>(2)),
        (String::new(), None, 3)
    );
    let rows =
        admin.client.query("SELECT seq, dest, status FROM public.hune_alert_outbox ORDER BY seq", &[]).await.unwrap();
    let got: Vec<(i32, String, String)> = rows.iter().map(|r| (r.get(0), r.get(1), r.get(2))).collect();
    assert_eq!(got, [(1, String::new(), "sent".to_owned()), (2, String::new(), "pending".to_owned())]);
    assert_eq!(before, admin.client.query_one(others, &[]).await.unwrap().get::<_, i64>(0));
    let gone: bool = admin
        .client
        .query_one("SELECT to_regclass('public.hune_alert_channel_targets') IS NULL", &[])
        .await
        .unwrap()
        .get(0);
    assert!(gone, "AL-T42: step 6 drops the table of the choices");
    let version = admin.client.query_one("SELECT version, min_reader FROM public.hune_schema", &[]).await.unwrap();
    assert_eq!((version.get::<_, i32>(0), version.get::<_, i32>(1)), (6, 6));
    // The catalog of the migrated database equals the catalog of a new one, for each table of schema 6.
    let fresh = backend().new_database().await;
    let catalog = |db: String| async move {
        let a = config().admin(&db).await;
        let mut lines = Vec::new();
        for q in [
            "SELECT 'column ' || c.relname || ' ' || a.attname || ' ' || format_type(a.atttypid, a.atttypmod) || ' ' || a.attnotnull || ' ' || COALESCE(pg_get_expr(d.adbin, d.adrelid), '-') \
               FROM pg_class c JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped \
               LEFT JOIN pg_attrdef d ON d.adrelid = c.oid AND d.adnum = a.attnum \
              WHERE c.relnamespace = 'public'::regnamespace AND c.relkind = 'r' ORDER BY 1",
            "SELECT 'constraint ' || conrelid::regclass || ' ' || conname || ' ' || pg_get_constraintdef(oid) \
               FROM pg_constraint WHERE connamespace = 'public'::regnamespace ORDER BY 1",
            "SELECT 'index ' || indexdef FROM pg_indexes WHERE schemaname = 'public' ORDER BY 1",
        ] {
            let rows = a.client.query(q, &[]).await.unwrap();
            lines.extend(rows.iter().map(|r| r.get::<_, String>(0)));
        }
        lines
    };
    assert_eq!(catalog(old.clone()).await, catalog(fresh).await, "AL-T42: the two catalogs are the same");
}

/// AL-T44: the keys of step 6 (26.3b rules 1 to 3).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn al_t44_the_keys_of_step_6() {
    let cfg = config();
    let db = backend().new_database().await;
    let admin = cfg.admin(&db).await;
    let c = &admin.client;
    c.batch_execute(&format!(
        "INSERT INTO public.hune_alert_incidents (id, uid, kind, level, opened_at, closed_at, open_key) \
         VALUES ({I1}, 'a1', 'firing', 'warning', {T0}, NULL, 'a1|firing')"
    ))
    .await
    .unwrap();
    c.batch_execute("BEGIN").await.unwrap();
    let pair = |dest: &str, label: &str| {
        format!(
            "INSERT INTO public.hune_alert_incident_channels (incident_id, channel, step, created_at, repeat_from, next_seq, dest, dest_label) \
             VALUES ({I1}, 'bot', 1, {T0}, NULL, 1, {dest}, {label})"
        )
    };
    let row = |dest: &str, seq: i32, id: i32| {
        format!(
            "INSERT INTO public.hune_alert_outbox (id, incident_id, channel, dest, seq, kind, step, level, word, status, created_at, due_at, \
             attempts, first_attempt_at, last_attempt_at, final_failure, detail, body, finished_at) \
             VALUES ('00000000-0000-7000-8000-{id:012x}', {I1}, 'bot', {dest}, {seq}, 'raised', 1, 'warning', NULL, 'pending', {T0}, {T0}, \
             0, NULL, NULL, false, NULL, NULL, NULL)"
        )
    };
    // Two pairs of one bot with two destinations are valid; the same triple gives 23505.
    assert_eq!(try_row(c, &pair("'111'", "'Ops'")).await, Ok(()));
    c.batch_execute(&pair("'111'", "'Ops'")).await.unwrap();
    c.batch_execute(&pair("'-222'", "'Dev'")).await.unwrap();
    c.batch_execute(&pair("''", "NULL")).await.unwrap();
    let e = try_row(c, &pair("'111'", "'Other'")).await.unwrap_err();
    assert_eq!(e, ("23505".to_owned(), "hune_alert_incident_channels_pkey".to_owned()));
    // An outbox row with a triple that has no pair gives 23503 (the same code of the key, never a sibling pair).
    let e = try_row(c, &row("'333'", 1, 1)).await.unwrap_err();
    assert_eq!(e, ("23503".to_owned(), "hune_alert_outbox_incident_id_channel_dest_fkey".to_owned()));
    // The same seq in two destinations is valid; in one destination it gives 23505.
    c.batch_execute(&row("'111'", 1, 1)).await.unwrap();
    c.batch_execute(&row("'-222'", 1, 2)).await.unwrap();
    let e = try_row(c, &row("'111'", 1, 3)).await.unwrap_err();
    assert_eq!(e, ("23505".to_owned(), "hune_alert_outbox_incident_id_channel_dest_seq_key".to_owned()));
    // A dest that breaks its CHECK, and a label with an empty dest or of 101 characters, give 23514.
    for (sql, name) in [
        (row("'12a'", 9, 4), "hune_alert_outbox_dest_check"),
        (row("'-'", 9, 4), "hune_alert_outbox_dest_check"),
        (row("'123456789012345678901'", 9, 4), "hune_alert_outbox_dest_check"),
        (pair("'x'", "NULL").replace("'bot'", "'bot2'"), "hune_alert_incident_channels_dest_check"),
        (pair("''", "'Label'").replace("'bot'", "'bot2'"), "hune_alert_incident_channels_dest_label_check"),
        (pair("'1'", "repeat('a', 101)").replace("'bot'", "'bot2'"), "hune_alert_incident_channels_dest_label_check"),
        (pair("'1'", "''").replace("'bot'", "'bot2'"), "hune_alert_incident_channels_dest_label_check"),
    ] {
        assert_eq!(try_row(c, &sql).await, Err(("23514".to_owned(), name.to_owned())), "{sql}");
    }
    // A label of 100 characters is valid.
    assert_eq!(try_row(c, &pair("'1'", "repeat('a', 100)").replace("'bot'", "'bot2'")).await, Ok(()));
    // A delete of a pair that has an outbox row gives 23503, or 23001 on PostgreSQL 18.
    let e = try_row(
        c,
        &format!("DELETE FROM public.hune_alert_incident_channels WHERE incident_id = {I1} AND dest = '111'"),
    )
    .await
    .unwrap_err();
    assert!(matches!(e.0.as_str(), "23503" | "23001"), "{e:?}");
    // A pair with no row can go, and the other pair of the bot stays.
    c.batch_execute(&format!("DELETE FROM public.hune_alert_incident_channels WHERE incident_id = {I1} AND dest = ''"))
        .await
        .unwrap();
    c.batch_execute("ROLLBACK").await.unwrap();
    // A read of the table of the choices gives 42P01.
    let e = c.query("SELECT * FROM public.hune_alert_channel_targets", &[]).await.unwrap_err();
    assert_eq!(e.code().map(|c| c.code()), Some("42P01"), "{e}");
}
