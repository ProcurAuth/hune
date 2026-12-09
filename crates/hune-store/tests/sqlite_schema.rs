// SPDX-License-Identifier: MIT OR Apache-2.0
//! The schema of the SQLite state file (26.1b, 26.3, 26.3a): the lint of the steps, the parity with the PostgreSQL
//! schema, the constraints (the port of AL-T04), the creation of a new file and the migration step by step.

mod sqlite_support;

use std::collections::{BTreeMap, BTreeSet};

use hune_store::sqlite::{APPLICATION_ID, MIN_READER, SCHEMA_VERSION, STEP_SQL};
use rusqlite::{Connection, ErrorCode};
use sqlite_support::{open, options, raw};

const PG_BASE: &str = include_str!("../schema/base.sql");

// ------------------------------------------------------------------ the text of the steps

fn strip_comments(sql: &str) -> String {
    sql.lines().map(|l| l.split("--").next().unwrap_or("")).collect::<Vec<_>>().join("\n")
}

fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The text between the parenthesis that opens at `open` and its mate.
fn balanced(text: &str, open: usize) -> &str {
    let mut depth = 0;
    let mut in_string = false;
    for (i, ch) in text[open..].char_indices() {
        match ch {
            '\'' => in_string = !in_string,
            '(' if !in_string => depth += 1,
            ')' if !in_string => {
                depth -= 1;
                if depth == 0 {
                    return &text[open + 1..open + i];
                }
            }
            _ => {}
        }
    }
    panic!("no closing parenthesis");
}

/// The items of a list at the depth zero, split at the commas.
fn split_top(text: &str) -> Vec<String> {
    let (mut depth, mut in_string, mut start) = (0, false, 0);
    let mut out = Vec::new();
    for (i, ch) in text.char_indices() {
        match ch {
            '\'' => in_string = !in_string,
            '(' if !in_string => depth += 1,
            ')' if !in_string => depth -= 1,
            ',' if !in_string && depth == 0 => {
                out.push(squash(&text[start..i]));
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(squash(&text[start..]));
    out
}

/// The body of each `CREATE TABLE` of a text, by table name (without the schema prefix).
fn tables(sql: &str) -> BTreeMap<String, String> {
    let sql = strip_comments(sql);
    let mut out = BTreeMap::new();
    let mut at = 0;
    while let Some(i) = sql[at..].find("CREATE TABLE ") {
        let start = at + i + "CREATE TABLE ".len();
        let open = start + sql[start..].find('(').unwrap();
        let name = sql[start..open].trim().trim_start_matches("public.").to_owned();
        let body = balanced(&sql, open).to_owned();
        at = open + body.len();
        out.insert(name, body);
    }
    out
}

/// The text of each `CHECK (...)` of a table body.
fn checks(body: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = body[at..].find("CHECK (") {
        let open = at + i + "CHECK ".len();
        let text = balanced(body, open);
        out.push(squash(text));
        at = open + text.len();
    }
    out
}

/// The column names of a table body.
fn columns(body: &str) -> Vec<String> {
    split_top(body)
        .into_iter()
        .filter(|item| !["CONSTRAINT", "CHECK", "PRIMARY", "UNIQUE", "FOREIGN"].iter().any(|k| item.starts_with(k)))
        .map(|item| item.split(' ').next().unwrap().to_owned())
        .collect()
}

/// The state tables of PostgreSQL: the tables of `base.sql` of schema 6, less the tables of the documents.
fn state_tables_of_pg() -> BTreeMap<String, String> {
    let mut all = tables(PG_BASE);
    for name in
        ["hune_schema", "hune_folders", "hune_dashboards", "hune_versions", "hune_alerts", "hune_alert_versions"]
    {
        all.remove(name);
    }
    all
}

/// The state tables of SQLite as the steps leave them: step 6 makes two tables with the suffix `_new` and renames them,
/// and it drops `hune_alert_channel_targets`.
fn state_tables_of_sqlite() -> BTreeMap<String, String> {
    let mut all = tables(STEP_SQL[3].1);
    all.extend(tables(STEP_SQL[4].1));
    all.remove("hune_alert_channel_targets");
    for (name, body) in tables(STEP_SQL[5].1) {
        all.insert(name.trim_end_matches("_new").to_owned(), body);
    }
    all
}

#[test]
fn the_steps_have_the_numbers_of_the_postgresql_steps() {
    assert_eq!(SCHEMA_VERSION, hune_store::SCHEMA_VERSION);
    assert_eq!(MIN_READER, hune_store::MIN_READER);
    let numbers: Vec<i32> = STEP_SQL.iter().map(|(n, _)| *n).collect();
    assert_eq!(numbers, (1..=SCHEMA_VERSION).collect::<Vec<_>>());
    assert_eq!(APPLICATION_ID.to_be_bytes(), *b"HUNE");
    // The PostgreSQL steps are the files `base.sql` (step 1) and `step-000N.sql`.
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/schema");
    let mut pg: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".sql"))
        .collect();
    pg.sort();
    assert_eq!(
        pg,
        ["base.sql", "step-0002.sql", "step-0003.sql", "step-0004.sql", "step-0005.sql", "step-0006.sql"],
        "a new PostgreSQL step needs a SQLite step with the same number"
    );
    let own = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/schema/sqlite")).unwrap().count();
    assert_eq!(own, STEP_SQL.len());
}

/// The lint of 26.1b: a step only adds. It has `CREATE TABLE` (STRICT), `CREATE INDEX` and `ALTER TABLE ... ADD COLUMN`.
#[test]
fn the_steps_only_add_and_every_table_is_strict() {
    // Step 6 is the one rebuild: its list of statements has its own test.
    for (n, sql) in STEP_SQL.iter().filter(|(n, _)| *n < 6) {
        let code = strip_comments(sql);
        // `ON DELETE RESTRICT` is the one use of the word that a step may have.
        let lower = code.to_lowercase().replace("on delete restrict", "");
        for banned in [
            "drop ",
            "rename ",
            "delete ",
            "update ",
            "insert ",
            "replace ",
            "trigger",
            "view ",
            "pragma",
            "attach",
            "vacuum",
            "reindex",
            "alter column",
            "drop column",
            "begin",
            "commit",
            "rollback",
            "savepoint",
        ] {
            assert!(!lower.contains(banned), "step {n} has `{banned}`");
        }
        for statement in code.split(';').map(squash).filter(|s| !s.is_empty()) {
            let ok = statement.starts_with("CREATE TABLE ")
                || statement.starts_with("CREATE INDEX ")
                || (statement.starts_with("ALTER TABLE ") && statement.contains(" ADD COLUMN "));
            assert!(ok, "step {n}: a statement that does not only add: {statement}");
            if statement.starts_with("CREATE TABLE ") {
                assert!(
                    statement.ends_with(") STRICT") || statement.ends_with(") STRICT, WITHOUT ROWID"),
                    "step {n}: {statement}"
                );
            }
            // No default that depends on the clock, no `IF NOT EXISTS`: a step runs once, on a known schema.
            assert!(!statement.contains("IF NOT EXISTS") && !statement.contains("DEFAULT"), "step {n}: {statement}");
        }
    }
}

/// Step 6 rebuilds two tables and drops three (26.3b rule 8, 26.5): it holds a closed list of statements, in this order.
#[test]
fn step_6_has_a_closed_list_of_statements() {
    let code = strip_comments(STEP_SQL[5].1);
    let statements: Vec<String> = code.split(';').map(squash).filter(|s| !s.is_empty()).collect();
    let head = |s: &str| s.split(" (").next().unwrap().split(" SELECT ").next().unwrap().to_owned();
    let got: Vec<String> = statements.iter().map(|s| head(s)).collect();
    assert_eq!(
        got,
        [
            "CREATE TABLE hune_alert_incident_channels_new",
            "INSERT INTO hune_alert_incident_channels_new",
            "CREATE TABLE hune_alert_outbox_new",
            "INSERT INTO hune_alert_outbox_new",
            "DROP TABLE hune_alert_outbox",
            "DROP TABLE hune_alert_incident_channels",
            "DROP TABLE hune_alert_channel_targets",
            "ALTER TABLE hune_alert_incident_channels_new RENAME TO hune_alert_incident_channels",
            "ALTER TABLE hune_alert_outbox_new RENAME TO hune_alert_outbox",
            "CREATE INDEX hune_alert_outbox_due ON hune_alert_outbox",
            "CREATE INDEX hune_alert_outbox_channel ON hune_alert_outbox",
        ]
    );
    for s in &statements {
        if s.starts_with("CREATE TABLE ") {
            assert!(s.ends_with(") STRICT") || s.ends_with(") STRICT, WITHOUT ROWID"), "{s}");
        }
        for banned in ["trigger", "view ", "pragma", "attach", "vacuum", "begin", "commit", "rollback", "savepoint"] {
            assert!(!s.to_lowercase().contains(banned), "step 6 has `{banned}`: {s}");
        }
    }
}

#[test]
fn the_tables_have_the_columns_and_the_checks_of_the_postgresql_tables() {
    let (pg, lite) = (state_tables_of_pg(), state_tables_of_sqlite());
    assert_eq!(pg.keys().collect::<Vec<_>>(), lite.keys().collect::<Vec<_>>());
    assert_eq!(pg.len(), 10);
    let mut total = 0;
    for (name, pg_body) in &pg {
        let lite_body = &lite[name];
        // The SQLite names of the columns are the PostgreSQL names (`ref`, `series_key`, `input_value`).
        // The order of the columns of the two rebuilt tables differs between the backends (26.3b rule 9).
        let (mut a, mut b) = (columns(pg_body), columns(lite_body));
        if ["hune_alert_incident_channels", "hune_alert_outbox"].contains(&name.as_str()) {
            a.sort();
            b.sort();
        }
        assert_eq!(a, b, "{name}: the columns");
        // A column of the type `uuid` has no CHECK in PostgreSQL: SQLite has one CHECK for the form of the text. The
        // column `incident_id` has none: its foreign key makes sure that the value is the id of an incident.
        let uuids = split_top(pg_body)
            .iter()
            .filter(|c| {
                c.split(' ').nth(1) == Some("uuid") && !c.starts_with("incident_id ") && !c.contains("REFERENCES")
            })
            .count();
        // A column of the type `boolean` has the CHECK `IN (0, 1)` in SQLite.
        let booleans = split_top(pg_body).iter().filter(|c| c.split(' ').nth(1) == Some("boolean")).count();
        assert_eq!(checks(pg_body).len() + uuids + booleans, checks(lite_body).len(), "{name}: the number of CHECKs");
        total += checks(lite_body).len();
    }
    // The CHECKs of PostgreSQL, less the 18 of the two alert document tables, and one more for each `uuid` column.
    assert!(total >= 135, "{total}");
}

#[test]
fn the_columns_of_the_database_are_the_columns_of_the_steps() {
    let c = Connection::open_in_memory().unwrap();
    for (_, sql) in STEP_SQL {
        c.execute_batch(sql).unwrap();
    }
    for (name, body) in state_tables_of_sqlite() {
        let mut q = c.prepare(&format!("SELECT name FROM pragma_table_info('{name}')")).unwrap();
        let got: Vec<String> = q.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(got, columns(&body), "{name}");
        assert_eq!(c.query_row(&format!("SELECT count(*) FROM {name}"), [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }
}

// ------------------------------------------------------------------ the constraints (AL-T04)

const T0: &str = "1767312000000000";
const T1: &str = "1767315600000000";
const BEFORE: &str = "1767225600000000";
const I1: &str = "'00000000-0000-7000-8000-000000000001'";
const I2: &str = "'00000000-0000-7000-8000-000000000002'";
const UNKNOWN: &str = "'00000000-0000-7000-8000-000000000099'";
const MID: &str = "'00000000-0000-7000-8000-000000000007'";
const BIG_DOC: &str = "replace(hex(zeroblob(524289)), '0', 'x')";
const LONG_KEY: &str = "replace(hex(zeroblob(257)), '00', 'a=')";
const INF: &str = "9e999";

type Row = Vec<(&'static str, String)>;

fn base_rows() -> BTreeMap<&'static str, Row> {
    let e = format!("'{}'", "a".repeat(64));
    let r = |pairs: &[(&'static str, &str)]| pairs.iter().map(|(c, v)| (*c, (*v).to_owned())).collect::<Row>();
    let mut m = BTreeMap::new();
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
            ("final_failure", "0"),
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

type Case = (&'static str, Row);

fn case(table: &'static str, changes: &[(&'static str, &str)]) -> Case {
    (table, changes.iter().map(|(c, v)| (*c, (*v).to_owned())).collect())
}

fn plus(base: &[(&'static str, &str)], extra: &[(&'static str, &'static str)]) -> Vec<(&'static str, String)> {
    let mut v: Vec<(&'static str, String)> = base.iter().map(|(c, v)| (*c, (*v).to_owned())).collect();
    v.extend(extra.iter().map(|(c, v)| (*c, (*v).to_owned())));
    v
}

fn with_changes(table: &'static str, v: Vec<(&'static str, String)>) -> Case {
    (table, v)
}

/// The rows that break each `CHECK` of 26.3, one row for each `CHECK`: a row breaks only its constraint.
#[allow(clippy::too_many_lines)]
fn cases() -> Vec<Case> {
    let attempted: &[(&str, &str)] =
        &[("attempts", "1"), ("first_attempt_at", T0), ("last_attempt_at", T0), ("body", "'b'"), ("word", "'RAISED'")];
    let error_run: &[(&str, &str)] =
        &[("class", "'error'"), ("code", "'e'"), ("reason", "'r'"), ("effect", "'error'"), ("failing_since", T0)];
    let error_series: &[(&str, &str)] = &[
        ("kind", "'error'"),
        ("series_key", "'run'"),
        ("last_code", "'e'"),
        ("last_reason", "'r'"),
        ("last_value", "NULL"),
    ];
    let run_member: &[(&str, &str)] =
        &[("series_key", "'run'"), ("last_code", "'e'"), ("last_reason", "'r'"), ("last_value", "NULL")];
    let with = |extra: &[(&'static str, &'static str)]| plus(attempted, extra);
    let run = |extra: &[(&'static str, &'static str)]| plus(error_run, extra);
    let series = |extra: &[(&'static str, &'static str)]| plus(error_series, extra);
    let member = |extra: &[(&'static str, &'static str)]| plus(run_member, extra);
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
        // The run record.
        case(r, &[("code", "'x'")]),
        case(r, &[("reason", "'r'")]),
        case(r, &[("effect", "'ok'")]),
        with_changes(r, run(&[("effect", "'not_run'")])),
        with_changes(r, run(&[("class", "'no_data'"), ("code", "'other'")])),
        case(r, &[("ref", "'A'")]),
        case(r, &[("failing_since", T0)]),
        with_changes(r, run(&[("failing_since", "NULL")])),
        case(r, &[("items", "NULL")]),
        case(r, &[("last_decided_at", "NULL"), ("items", "NULL")]),
        case(r, &[("worst_value", "NULL")]),
        case(r, &[("worst_key", "NULL"), ("worst_value", "NULL")]),
        with_changes(r, run(&[("class", "'x'"), ("code", "'x'")])),
        case(r, &[("clearing", "-1")]),
        with_changes(r, run(&[("code", "'BAD'")])),
        case(r, &[("duration_ms", "-1")]),
        with_changes(r, run(&[("effect", "'x'")])),
        case(r, &[("etag", "'x'")]),
        case(r, &[("firing", "-1")]),
        case(r, &[("in_breach", "-1")]),
        case(r, &[("items", "-1")]),
        with_changes(r, run(&[("reason", "'\u{e9}'")])),
        with_changes(r, run(&[("ref", "'1bad'")])),
        case(r, &[("uid", "'A'")]),
        case(r, &[("worst_key", LONG_KEY)]),
        case(r, &[("worst_key", "'nokey'")]),
        case(r, &[("worst_level", "'x'")]),
        case(r, &[("worst_value", INF)]),
        case(r, &[("instance", "'x'")]),
        // The run log.
        case(l, &[("code", "'x'")]),
        case(l, &[("effect", "'ok'")]),
        case(l, &[("class", "'error'"), ("code", "'e'"), ("effect", "'not_run'")]),
        case(l, &[("class", "'no_data'"), ("code", "'other'"), ("effect", "'error'")]),
        case(l, &[("ref", "'A'")]),
        case(l, &[("class", "'x'"), ("code", "'x'"), ("effect", "'error'")]),
        case(l, &[("class", "'error'"), ("code", "'BAD'"), ("effect", "'error'")]),
        case(l, &[("duration_ms", "-1")]),
        case(l, &[("class", "'error'"), ("code", "'e'"), ("effect", "'x'")]),
        case(l, &[("class", "'error'"), ("code", "'e'"), ("effect", "'error'"), ("ref", "'1bad'")]),
        case(l, &[("uid", "'A'")]),
        // The series.
        case(s, &[("series_key", "'run'")]),
        case(s, &[("state", "'clearing'")]),
        case(s, &[("state", "'clearing'"), ("clear_since", BEFORE)]),
        with_changes(s, series(&[("last_value", "1.0")])),
        case(s, &[("last_code", "'e'"), ("last_reason", "'r'")]),
        with_changes(s, series(&[("last_reason", "NULL")])),
        case(s, &[("last_ref", "'A'")]),
        case(s, &[("kind", "'x'"), ("last_value", "NULL")]),
        with_changes(s, series(&[("last_code", "'BAD'")])),
        with_changes(s, series(&[("last_reason", "'\u{e9}'")])),
        with_changes(s, series(&[("last_ref", "'1bad'")])),
        case(s, &[("last_value", INF)]),
        case(s, &[("level", "'x'")]),
        case(s, &[("series_key", LONG_KEY)]),
        case(s, &[("series_key", "'nokey'")]),
        case(s, &[("state", "'x'")]),
        case(s, &[("uid", "'A'")]),
        // The values.
        case(x, &[("input_value", INF)]),
        case(x, &[("level", "'x'")]),
        case(x, &[("series_key", LONG_KEY)]),
        case(x, &[("series_key", "'nokey'")]),
        case(x, &[("uid", "'A'")]),
        // The incidents.
        case(i, &[("closed_at", T1)]),
        case(i, &[("closed_at", BEFORE), ("open_key", "NULL")]),
        case(i, &[("open_key", "'a2|error'")]),
        case(i, &[("kind", "'x'"), ("open_key", "'a2|x'")]),
        case(i, &[("level", "'x'")]),
        case(i, &[("uid", "'A'"), ("open_key", "'A|firing'")]),
        case(i, &[("id", "'not-an-id'")]),
        // The members.
        case(m, &[("series_key", "'run'")]),
        with_changes(m, member(&[("last_value", "1.0")])),
        with_changes(m, member(&[("last_reason", "NULL")])),
        case(m, &[("last_ref", "'A'")]),
        case(m, &[("left_at", T1)]),
        case(m, &[("left_at", BEFORE), ("leave_reason", "'recovered'")]),
        with_changes(m, member(&[("last_code", "'BAD'")])),
        with_changes(m, member(&[("last_reason", "'\u{e9}'")])),
        with_changes(m, member(&[("last_ref", "'1bad'")])),
        case(m, &[("last_value", INF)]),
        case(m, &[("left_at", T1), ("leave_reason", "'x'")]),
        case(m, &[("level", "'x'")]),
        case(m, &[("series_key", LONG_KEY)]),
        case(m, &[("series_key", "'nokey'")]),
        // The pairs.
        case(c, &[("channel", "'BAD!'")]),
        case(c, &[("next_seq", "0")]),
        case(c, &[("step", "5")]),
        case(c, &[("dest", "'12a'")]),
        case(c, &[("dest_label", "'Ops'")]),
        // The outbox.
        with_changes(o, with(&[("attempts", "7")])),
        with_changes(o, with(&[("body", BIG_DOC)])),
        case(o, &[("channel", "'BAD!'")]),
        case(o, &[("dest", "'12a'")]),
        case(o, &[("kind", "'opened'")]),
        with_changes(o, with(&[("status", "'sent'")])),
        case(o, &[("final_failure", "1")]),
        case(o, &[("final_failure", "2")]),
        case(o, &[("remote_code", "'500'")]),
        case(o, &[("targets", "1")]),
        case(o, &[("first_attempt_at", T0)]),
        case(o, &[("last_attempt_at", T0)]),
        with_changes(o, with(&[("first_attempt_at", T1)])),
        with_changes(o, with(&[("body", "NULL"), ("word", "NULL")])),
        case(o, &[("word", "'RAISED'")]),
        with_changes(o, with(&[("word", "'RECOVERED'")])),
        case(o, &[("status", "'sent'"), ("finished_at", T0)]),
        case(o, &[("status", "'failed'"), ("finished_at", T0)]),
        case(o, &[("status", "'failed'"), ("finished_at", T0), ("detail", "'BAD'")]),
        case(o, &[("kind", "'x'")]),
        with_changes(o, with(&[("last_status", "99")])),
        case(o, &[("level", "'x'")]),
        with_changes(o, with(&[("remote_code", "'0bad'")])),
        case(o, &[("seq", "-1")]),
        case(o, &[("status", "'x'"), ("finished_at", T0)]),
        case(o, &[("step", "0")]),
        with_changes(o, with(&[("status", "'sent'"), ("finished_at", T0), ("targets", "-1")])),
        with_changes(o, with(&[("word", "'X'")])),
        case(o, &[("id", "'x'")]),
        // The transitions.
        case(t, &[("kind", "'message_sent'"), ("channel", "'BAD!'"), ("message_id", MID)]),
        case(t, &[("kind", "'join'")]),
        case(t, &[("kind", "'message_sent'")]),
        case(t, &[("message_id", MID)]),
        case(t, &[("kind", "'level_rise'")]),
        case(t, &[("kind", "'level_rise'"), ("detail", "'BAD'")]),
        case(t, &[("kind", "'x'")]),
        case(t, &[("kind", "'join'"), ("series_key", LONG_KEY)]),
        case(t, &[("kind", "'join'"), ("series_key", "'nokey'")]),
        case(t, &[("id", "'x'")]),
        case(t, &[("kind", "'message_sent'"), ("channel", "'ops'"), ("message_id", "'x'")]),
        // The silences.
        case(si, &[("cancelled_at", T1), ("cancelled_by", "''")]),
        case(si, &[("uid", "NULL")]),
        case(si, &[("uid", "NULL"), ("folder_id", "'f'"), ("series_key", "'host=a'")]),
        case(si, &[("ends_at", T0)]),
        case(si, &[("cancelled_at", T1)]),
        case(si, &[("cancelled_at", BEFORE), ("cancelled_by", "'u'")]),
        case(si, &[("created_by", "''")]),
        case(si, &[("uid", "NULL"), ("folder_id", "'F!'")]),
        case(si, &[("note", "''")]),
        case(si, &[("series_key", LONG_KEY)]),
        case(si, &[("series_key", "'nokey'")]),
        case(si, &[("uid", "'A'")]),
        case(si, &[("id", "'x'")]),
    ]
}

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
    format!("INSERT INTO {table} ({}) VALUES ({})", cols.join(", "), vals.join(", "))
}

/// The result of one statement in its own savepoint: `Ok`, or the extended code and the text of the error.
fn try_row(c: &Connection, sql: &str) -> Result<(), (ErrorCode, i32, String)> {
    c.execute_batch("SAVEPOINT row").unwrap();
    let r = c.execute_batch(sql);
    c.execute_batch("ROLLBACK TO SAVEPOINT row; RELEASE SAVEPOINT row").unwrap();
    match r {
        Ok(()) => Ok(()),
        Err(rusqlite::Error::SqliteFailure(e, text)) => Err((e.code, e.extended_code, text.unwrap_or_default())),
        Err(other) => panic!("{sql}: {other}"),
    }
}

const CHECK_FAILED: i32 = rusqlite::ffi::SQLITE_CONSTRAINT_CHECK;

/// AL-T04: each `CHECK` refuses a row that breaks it, with one row for each `CHECK`. The text of the refusal names the
/// `CHECK` that failed, so a test sees that each `CHECK` of each table has its case, and that no case is a duplicate.
#[tokio::test]
async fn al_t04_each_check_of_the_state_tables_refuses_a_bad_row() {
    let fx = open().await;
    let c = raw(&fx.path);
    c.execute_batch(&format!(
        "INSERT INTO hune_alert_incidents (id, uid, kind, level, opened_at, closed_at, open_key) \
         VALUES ({I1}, 'a1', 'firing', 'warning', {T0}, NULL, 'a1|firing'); \
         INSERT INTO hune_alert_incident_channels (incident_id, channel, step, created_at, repeat_from, next_seq) \
         VALUES ({I1}, 'ops', 1, {T0}, NULL, 1)"
    ))
    .expect("the parent rows");
    let base = base_rows();
    for (table, row) in &base {
        assert_eq!(try_row(&c, &insert(table, row, &[])), Ok(()), "AL-T04: the valid row of {table}");
    }
    let all = cases();
    let mut seen: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for (table, changes) in &all {
        let sql = insert(table, &base[table], changes);
        let (code, extended, text) = try_row(&c, &sql).expect_err(&sql);
        assert_eq!((code, extended), (ErrorCode::ConstraintViolation, CHECK_FAILED), "AL-T04: {sql}: {text}");
        let named = squash(text.strip_prefix("CHECK constraint failed: ").unwrap_or_else(|| panic!("{text}")));
        assert!(seen.entry(table).or_default().insert(named.clone()), "AL-T04: two cases for {named}\n{sql}");
        *count.entry(table).or_default() += 1;
    }
    // Each CHECK of each table has a case, and each case names a CHECK of the table.
    let mut total = 0;
    for (table, body) in state_tables_of_sqlite() {
        let in_schema: BTreeSet<String> = checks(&body).into_iter().collect();
        let n = checks(&body).len();
        assert_eq!(in_schema.len(), n, "{table}: two equal CHECKs");
        assert_eq!(seen.get(table.as_str()), Some(&in_schema), "AL-T04: one case for each CHECK of {table}");
        assert_eq!(count[table.as_str()], n, "AL-T04: {table}");
        total += n;
    }
    assert_eq!(total, all.len());
    // A child row with no parent: an error of the class foreign key.
    let fk = rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY;
    for table in ["hune_alert_members", "hune_alert_incident_channels", "hune_alert_transitions"] {
        let sql = insert(table, &base[table], &[("incident_id", UNKNOWN.to_owned())]);
        assert_eq!(try_row(&c, &sql).map_err(|e| e.1), Err(fk), "AL-T04: {sql}");
    }
    let sql = insert("hune_alert_outbox", &base["hune_alert_outbox"], &[("channel", "'nopair'".to_owned())]);
    assert_eq!(try_row(&c, &sql).map_err(|e| e.1), Err(fk), "AL-T04: an outbox row needs its pair");
    // The pair is the triple: the same channel with another destination is another pair, with no pair for the row.
    let sql = insert("hune_alert_outbox", &base["hune_alert_outbox"], &[("dest", "'5'".to_owned())]);
    assert_eq!(try_row(&c, &sql).map_err(|e| e.1), Err(fk), "AL-T04: an outbox row needs the pair of its destination");
    // One open incident of each alert and kind (26.4 rule 5).
    let sql = insert(
        "hune_alert_incidents",
        &base["hune_alert_incidents"],
        &[("id", UNKNOWN.to_owned()), ("uid", "'a1'".to_owned()), ("open_key", "'a1|firing'".to_owned())],
    );
    assert_eq!(try_row(&c, &sql).map_err(|e| e.1), Err(rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE), "AL-T04: {sql}");
    // The same key of a table with a primary key.
    let sql = insert("hune_alert_run_log", &base["hune_alert_run_log"], &[]);
    c.execute_batch(&sql).unwrap();
    assert_eq!(try_row(&c, &sql).map_err(|e| e.1), Err(rusqlite::ffi::SQLITE_CONSTRAINT_PRIMARYKEY));
    // A parent with a child cannot go: the retention deletes the children first (26.4 rule 4).
    let got = try_row(&c, &format!("DELETE FROM hune_alert_incidents WHERE id = {I1}")).map_err(|e| e.1);
    // SQLite reports the action RESTRICT with the code of a trigger (1811) or of a foreign key (787).
    assert!(matches!(got, Err(787 | 1811)), "ON DELETE RESTRICT: {got:?}");
    // A text in an integer column is an error, not a conversion: the tables are STRICT.
    let sql = insert("hune_alert_run_log", &base["hune_alert_run_log"], &[("run_at", "'soon'".to_owned())]);
    let e = try_row(&c, &sql).expect_err("STRICT");
    assert_eq!(e.0, ErrorCode::ConstraintViolation, "{e:?}");
    assert_eq!(e.1, rusqlite::ffi::SQLITE_CONSTRAINT_DATATYPE, "{e:?}");
}

// ------------------------------------------------------------------ a new file, and the migration

fn pragma(c: &Connection, name: &str) -> i64 {
    c.query_row(&format!("PRAGMA {name}"), [], |r| r.get(0)).unwrap()
}

#[tokio::test]
async fn a_new_file_gets_the_application_id_the_version_row_the_journal_and_the_vacuum_mode() {
    let fx = open().await;
    let c = raw(&fx.path);
    assert_eq!(pragma(&c, "application_id"), i64::from(APPLICATION_ID));
    assert_eq!(pragma(&c, "user_version"), i64::from(SCHEMA_VERSION));
    assert_eq!(pragma(&c, "auto_vacuum"), 2, "incremental");
    let mode: String = c.query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
    assert_eq!(mode, "wal");
    let (id, version, min_reader): (i64, i32, i32) = c
        .query_row("SELECT id, version, min_reader FROM hune_meta", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap();
    assert_eq!((id, version, min_reader), (1, SCHEMA_VERSION, MIN_READER));
    let tables: Vec<String> = {
        let mut q = c.prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name").unwrap();
        q.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
    };
    let mut want: Vec<String> = state_tables_of_sqlite().into_keys().collect();
    want.push("hune_meta".to_owned());
    want.sort();
    assert_eq!(tables, want);
    let check: String = c.query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
    assert_eq!(check, "ok");
}

/// The schema of a file: the tables and the indexes, in the text of SQLite.
fn schema_of(c: &Connection) -> Vec<(String, String)> {
    let mut q = c.prepare("SELECT name, sql FROM sqlite_master WHERE sql IS NOT NULL ORDER BY name").unwrap();
    q.query_map([], |r| Ok((r.get(0)?, squash(&r.get::<_, String>(1)?)))).unwrap().map(Result::unwrap).collect()
}

/// A file as the binary of the schema number `n` leaves it.
fn file_at(path: &std::path::Path, n: i32) {
    let c = Connection::open(path).unwrap();
    c.execute_batch(&format!("PRAGMA application_id = {APPLICATION_ID}; PRAGMA auto_vacuum = INCREMENTAL")).unwrap();
    c.execute_batch("PRAGMA journal_mode = WAL").unwrap_or(());
    for (number, sql) in STEP_SQL {
        if *number <= n {
            c.execute_batch(sql).unwrap();
        }
    }
    if n >= 3 {
        c.execute("INSERT INTO hune_meta (id, version, updated_at, min_reader) VALUES (1, ?1, 1, 3)", [n]).unwrap();
    } else {
        c.execute("INSERT INTO hune_meta (id, version, updated_at) VALUES (1, ?1, 1)", [n]).unwrap();
    }
    c.execute_batch(&format!("PRAGMA user_version = {n}")).unwrap();
}

#[tokio::test]
async fn a_file_of_each_older_step_migrates_to_the_current_schema_in_one_open() {
    let fresh = open().await;
    let want = schema_of(&raw(&fresh.path));
    for n in 1..SCHEMA_VERSION {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.sqlite3");
        file_at(&path, n);
        let state = hune_store::SqliteState::open(&options(&path)).await.unwrap_or_else(|e| panic!("step {n}: {e}"));
        let c = raw(&path);
        assert_eq!(pragma(&c, "user_version"), i64::from(SCHEMA_VERSION), "from {n}");
        let version: i32 = c.query_row("SELECT version FROM hune_meta", [], |r| r.get(0)).unwrap();
        assert_eq!(version, SCHEMA_VERSION, "from {n}");
        assert_eq!(schema_of(&c), want, "the schema after the migration from {n}");
        let mode: String = c.query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
        assert_eq!(mode, "wal", "from {n}");
        // The window row after the migration.
        let k: i32 = c.query_row("SELECT min_reader FROM hune_meta", [], |r| r.get(0)).unwrap();
        assert_eq!(k, MIN_READER, "from {n}");
        // The state works on the migrated file.
        let mut s = state.session().unwrap();
        s.check_window().await.unwrap();
        let mut tx = s.begin().await.unwrap();
        assert_eq!(tx.open_incidents().await.unwrap(), 0);
        drop(tx);
        drop(s);
        drop(state);
        // A second open finds the current schema and changes nothing.
        let before = schema_of(&raw(&path));
        drop(hune_store::SqliteState::open(&options(&path)).await.unwrap());
        assert_eq!(schema_of(&raw(&path)), before);
    }
}

/// A step that fails leaves the old schema: the migration is one transaction.
#[tokio::test]
async fn a_migration_that_fails_leaves_the_old_schema() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.sqlite3");
    file_at(&path, 3);
    // A table with the name of step 4 makes the step fail after it made some tables.
    raw(&path).execute_batch("CREATE TABLE hune_alert_transitions (a INTEGER)").unwrap();
    let e = hune_store::SqliteState::open(&options(&path)).await.expect_err("the step fails");
    assert_eq!(e.kind, hune_store::SqliteOpenErrorKind::Unavailable, "{e}");
    let c = raw(&path);
    assert_eq!(pragma(&c, "user_version"), 3);
    let n: i64 = c
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE name LIKE 'hune_alert_%' AND name <> 'hune_alert_transitions'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 0, "the tables of the failed step are gone");
}

// ------------------------------------------------------------------ step 6 (AL-T43, AL-T47)

const O3: &str = "'00000000-0000-7000-8000-000000000003'";
const O4: &str = "'00000000-0000-7000-8000-000000000004'";
const O5: &str = "'00000000-0000-7000-8000-000000000005'";
const OUTBOX_COLUMNS: &str = "(id, incident_id, channel, seq, kind, step, level, word, status, created_at, due_at, \
     attempts, first_attempt_at, last_attempt_at, last_status, remote_code, final_failure, targets, detail, body, \
     finished_at)";

/// A file of schema 5 with an incident, a pair, a `sent` row, a `pending` row and a choice of the table of step 5.
fn file_5_with_rows(path: &std::path::Path) {
    file_at(path, 5);
    Connection::open(path)
        .unwrap()
        .execute_batch(&format!(
            "INSERT INTO hune_alert_incidents (id, uid, kind, level, opened_at, closed_at, open_key) \
               VALUES ({I1}, 'a1', 'firing', 'warning', {T0}, NULL, 'a1|firing'); \
             INSERT INTO hune_alert_incident_channels (incident_id, channel, step, created_at, repeat_from, next_seq) \
               VALUES ({I1}, 'ops', 1, {T0}, NULL, 3); \
             INSERT INTO hune_alert_outbox {OUTBOX_COLUMNS} VALUES \
               ({O3}, {I1}, 'ops', 0, 'opened', 1, 'warning', 'FIRING', 'sent', {T0}, {T0}, 1, {T0}, {T0}, 200, NULL, \
                0, NULL, NULL, 'body', {T1}), \
               ({O4}, {I1}, 'ops', 1, 'raised', 1, 'warning', NULL, 'pending', {T0}, {T0}, 0, NULL, NULL, NULL, NULL, \
                0, NULL, NULL, NULL, NULL); \
             INSERT INTO hune_alert_channel_targets (channel, target_id, target_label, changed_by, changed_at) \
               VALUES ('chat', '123', 'Acme', 'u', {T0})"
        ))
        .expect("the rows of schema 5");
}

/// AL-T43 and AL-T47: step 6 on a file with rows. Each row stays with `dest` = the empty text and `dest_label` null.
/// The foreign keys hold, the indexes exist, the table of step 5 is gone, and the columns are read by name.
#[tokio::test]
async fn al_t47_step_6_keeps_each_row_and_rebuilds_the_keys() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.sqlite3");
    file_5_with_rows(&path);
    drop(hune_store::SqliteState::open(&options(&path)).await.expect("the migration"));
    let c = raw(&path);
    assert_eq!(pragma(&c, "user_version"), 6);
    let (version, k): (i32, i32) =
        c.query_row("SELECT version, min_reader FROM hune_meta", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!((version, k), (6, 6));
    let pairs: Vec<(String, String, String, Option<String>, i64, i64)> = {
        let mut q = c
            .prepare("SELECT incident_id, channel, dest, dest_label, step, next_seq FROM hune_alert_incident_channels")
            .unwrap();
        q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    assert_eq!(pairs, [("00000000-0000-7000-8000-000000000001".to_owned(), "ops".into(), String::new(), None, 1, 3)]);
    let rows: Vec<(String, i64, String, String, Option<String>)> = {
        let mut q = c.prepare("SELECT id, seq, dest, status, body FROM hune_alert_outbox ORDER BY seq").unwrap();
        q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    assert_eq!(
        rows,
        [
            (
                "00000000-0000-7000-8000-000000000003".to_owned(),
                0,
                String::new(),
                "sent".to_owned(),
                Some("body".into())
            ),
            ("00000000-0000-7000-8000-000000000004".to_owned(), 1, String::new(), "pending".to_owned(), None),
        ]
    );
    let incidents: i64 = c.query_row("SELECT count(*) FROM hune_alert_incidents", [], |r| r.get(0)).unwrap();
    assert_eq!(incidents, 1);
    // PRAGMA foreign_key_check gives no row.
    let mut q = c.prepare("PRAGMA foreign_key_check").unwrap();
    assert!(q.query([]).unwrap().next().unwrap().is_none());
    // The indexes of the outbox exist, and the table of step 5 does not.
    let names: BTreeSet<String> = {
        let mut q = c.prepare("SELECT name FROM sqlite_master WHERE type IN ('index', 'table')").unwrap();
        q.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
    };
    assert!(names.contains("hune_alert_outbox_due") && names.contains("hune_alert_outbox_channel"), "{names:?}");
    assert!(!names.contains("hune_alert_channel_targets") && !names.contains("hune_alert_outbox_new"), "{names:?}");
    let e = c.prepare("SELECT * FROM hune_alert_channel_targets").unwrap_err();
    assert!(e.to_string().contains("no such table"), "{e}");
    // The state works on the migrated file.
    drop(hune_store::SqliteState::open(&options(&path)).await.expect("a second open"));
}

/// AL-T47: the keys of step 6 give the results of AL-T44, with the code of a constraint (SQLSTATE 23000).
#[tokio::test]
async fn al_t47_the_keys_of_step_6_accept_two_destinations_of_one_bot_and_refuse_the_rest() {
    let fx = open().await;
    let c = raw(&fx.path);
    c.execute_batch("PRAGMA foreign_keys = ON").unwrap();
    c.execute_batch(&format!(
        "INSERT INTO hune_alert_incidents (id, uid, kind, level, opened_at, closed_at, open_key) \
         VALUES ({I1}, 'a1', 'firing', 'warning', {T0}, NULL, 'a1|firing')"
    ))
    .unwrap();
    let pair = |dest: &str, label: &str| {
        format!(
            "INSERT INTO hune_alert_incident_channels (incident_id, channel, dest, dest_label, step, created_at, \
             repeat_from, next_seq) VALUES ({I1}, 'bot', '{dest}', {label}, 1, {T0}, NULL, 1)"
        )
    };
    let row = |id: &str, dest: &str, seq: u32| {
        format!(
            "INSERT INTO hune_alert_outbox (id, incident_id, channel, dest, seq, kind, step, level, status, created_at, \
             due_at, attempts, final_failure) VALUES ({id}, {I1}, 'bot', '{dest}', {seq}, 'raised', 1, 'warning', \
             'pending', {T0}, {T0}, 0, 0)"
        )
    };
    // Two pairs of one bot with two destinations are valid. The id of a Telegram chat can have a sign.
    for (dest, label) in [("111", "'Ops'"), ("-1001234567890", "NULL")] {
        c.execute_batch(&pair(dest, label)).unwrap();
    }
    // A second pair with the same triple.
    let e = try_row(&c, &pair("111", "'Other'")).unwrap_err();
    assert_eq!(e.1, rusqlite::ffi::SQLITE_CONSTRAINT_PRIMARYKEY, "{e:?}");
    // A row with a triple that has no pair.
    let e = try_row(&c, &row(O3, "222", 1)).unwrap_err();
    assert_eq!(e.1, rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY, "{e:?}");
    // The same `seq` in two destinations is valid, and in one destination it is a duplicate.
    c.execute_batch(&row(O3, "111", 1)).unwrap();
    c.execute_batch(&row(O4, "-1001234567890", 1)).unwrap();
    let e = try_row(&c, &row(O5, "111", 1)).unwrap_err();
    assert_eq!(e.1, rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE, "{e:?}");
    // A `dest` that breaks its CHECK, and a label with an empty `dest` or of 101 characters.
    for bad in ["12a", "@ops", "1234567890123456789012", "--5", "-", "5-"] {
        let e = try_row(&c, &pair(bad, "NULL")).unwrap_err();
        assert_eq!(e.1, CHECK_FAILED, "{bad}: {e:?}");
    }
    let long = format!("'{}'", "a".repeat(101));
    for (dest, label) in [("", "'Ops'"), ("5", long.as_str()), ("5", "''")] {
        let e = try_row(&c, &pair(dest, label)).unwrap_err();
        assert_eq!(e.1, CHECK_FAILED, "{dest}: {label}: {e:?}");
    }
    assert_eq!(try_row(&c, &pair("12345678901234567890", &format!("'{}'", "a".repeat(100)))), Ok(()));
    let e = try_row(&c, &row(O5, "12a", 5)).unwrap_err();
    assert_eq!(e.1, CHECK_FAILED, "{e:?}");
    // A pair with an outbox row cannot go: the retention deletes the rows first.
    let got = try_row(
        &c,
        &format!(
            "DELETE FROM hune_alert_incident_channels WHERE incident_id = {I1} AND channel = 'bot' AND dest = '111'"
        ),
    )
    .map_err(|e| e.1);
    assert!(matches!(got, Err(787 | 1811)), "{got:?}");
}

/// AL-T47: a step that fails rolls the file back to schema 5. A row of the outbox with no pair (a damaged file) is
/// found by `PRAGMA foreign_key_check` before the commit, so the file keeps its old tables and its rows.
#[tokio::test]
async fn al_t47_a_failure_of_step_6_rolls_the_file_back_to_schema_5() {
    for damage in [
        // A leftover table with the name that the step makes.
        "CREATE TABLE hune_alert_outbox_new (a INTEGER)".to_owned(),
        // An outbox row with no pair: the check of the foreign keys fails after the copy.
        format!(
            "INSERT INTO hune_alert_outbox {OUTBOX_COLUMNS} VALUES ({O5}, {I1}, 'lost', 1, 'raised', 1, 'warning', NULL, \
             'pending', {T0}, {T0}, 0, NULL, NULL, NULL, NULL, 0, NULL, NULL, NULL, NULL)"
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.sqlite3");
        file_5_with_rows(&path);
        raw(&path).execute_batch(&format!("PRAGMA foreign_keys = OFF; {damage}")).unwrap();
        let before = schema_of(&raw(&path));
        let e = hune_store::SqliteState::open(&options(&path)).await.expect_err("step 6 fails");
        assert!(e.to_string().contains("alerting.state_path"), "{e}");
        let c = raw(&path);
        assert_eq!(pragma(&c, "user_version"), 5, "{damage}");
        let version: i32 = c.query_row("SELECT version FROM hune_meta", [], |r| r.get(0)).unwrap();
        assert_eq!(version, 5);
        assert_eq!(schema_of(&c), before, "the schema is as it was");
        let targets: i64 = c.query_row("SELECT count(*) FROM hune_alert_channel_targets", [], |r| r.get(0)).unwrap();
        assert_eq!(targets, 1, "the table of step 5 is still there");
        let pairs: i64 = c.query_row("SELECT count(*) FROM hune_alert_incident_channels", [], |r| r.get(0)).unwrap();
        assert_eq!(pairs, 1);
    }
}
