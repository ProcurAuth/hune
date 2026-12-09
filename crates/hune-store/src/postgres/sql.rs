// SPDX-License-Identifier: MIT OR Apache-2.0
//! The statements of 5.26. The backend sends only these statements and the transaction
//! control of 5.27. The names P1 to P32 are the names of 5.26. There is no P3 and no P31: P32 reads N and K.
//!
//! The statements of the alert documents have the form of P5 to P27 on the tables `hune_alerts` and
//! `hune_alert_versions` (22.13, 5.26). Their names are `A` and the number of the statement of the same form. The
//! struct [`Statements`] gives the statements of one kind of document.
//!
//! A statement can differ from the text of 5.26 in these ways:
//! - It selects more columns, so that one statement gives what a later check needs.
//! - It joins the head version, so that `Current` comes from one snapshot (P5, P7, P8).
//! - It converts the save id with `$n::text::uuid`, because the client has no UUID type.

/// P1: encoding of the database.
pub(super) const P1: &str = "SHOW server_encoding";
/// P2: the schema table exists.
pub(super) const P2: &str = "SELECT to_regclass('public.hune_schema') IS NOT NULL";
/// P4: all folders.
pub(super) const P4: &str = r#"SELECT id, title FROM hune_folders ORDER BY id COLLATE "C""#;
/// P5: all current dashboards, with the head version of each.
pub(super) const P5: &str = r#"SELECT d.uid, d.folder_id, d.version, d.etag, d.document, d.updated_at, d.updated_by,
       h.version AS h_version, h.etag AS h_etag
  FROM hune_dashboards d
  LEFT JOIN LATERAL (SELECT v.version, v.etag FROM hune_versions v
                      WHERE v.uid = d.uid ORDER BY v.version DESC LIMIT 1) h ON true
 ORDER BY d.uid COLLATE "C""#;
/// P6: marks of the current dashboards.
pub(super) const P6: &str = r#"SELECT uid, folder_id, etag FROM hune_dashboards ORDER BY uid COLLATE "C""#;
/// P7: changed dashboards, at most 1000 uids in `$1`.
pub(super) const P7: &str = r#"SELECT d.uid, d.folder_id, d.version, d.etag, d.document, d.updated_at, d.updated_by,
       h.version AS h_version, h.etag AS h_etag
  FROM hune_dashboards d
  LEFT JOIN LATERAL (SELECT v.version, v.etag FROM hune_versions v
                      WHERE v.uid = d.uid ORDER BY v.version DESC LIMIT 1) h ON true
 WHERE d.uid = ANY($1::text[]) ORDER BY d.uid COLLATE "C""#;
/// P8: one current dashboard, with its head version.
pub(super) const P8: &str = r#"SELECT d.uid, d.folder_id, d.version, d.etag, d.document, d.updated_at, d.updated_by,
       h.version AS h_version, h.etag AS h_etag
  FROM hune_dashboards d
  LEFT JOIN LATERAL (SELECT v.version, v.etag FROM hune_versions v
                      WHERE v.uid = d.uid ORDER BY v.version DESC LIMIT 1) h ON true
 WHERE d.uid = $1"#;
/// P9: lock of one current dashboard.
pub(super) const P9: &str = "SELECT folder_id, version, etag, document, updated_at, updated_by
  FROM hune_dashboards WHERE uid = $1 FOR UPDATE";
/// P10: version with this save id.
pub(super) const P10: &str = "SELECT version, kind, folder_id, etag FROM hune_versions
 WHERE uid = $1 AND save_id = $2::text::uuid";
/// P11: head version.
pub(super) const P11: &str = "SELECT version, etag, folder_id FROM hune_versions
 WHERE uid = $1 ORDER BY version DESC LIMIT 1";
/// P12: lock of the creates.
pub(super) const P12: &str = "SELECT pg_advisory_xact_lock(8532464671393841154)";
/// P13: counts.
pub(super) const P13: &str = "SELECT (SELECT count(*) FROM hune_dashboards), (SELECT count(*) FROM hune_folders)";
/// P14: the folder exists.
pub(super) const P14: &str = "SELECT 1 FROM hune_folders WHERE id = $1 FOR SHARE";
/// P15: insert a version.
pub(super) const P15: &str = "INSERT INTO hune_versions (uid, version, kind, folder_id, document, etag,
                            saved_at, saved_by, message, save_id)
  VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10::text::uuid)";
/// P16: insert a current dashboard.
pub(super) const P16: &str = "INSERT INTO hune_dashboards (uid, folder_id, version, etag, format_version, title,
                              document, updated_at, updated_by)
  VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) ON CONFLICT (uid) DO NOTHING";
/// P17: update a current dashboard.
pub(super) const P17: &str = "UPDATE hune_dashboards SET folder_id = $2, version = $3, etag = $4, format_version = $5,
       title = $6, document = $7, updated_at = $8, updated_by = $9 WHERE uid = $1";
/// P18: remove a current dashboard.
pub(super) const P18: &str = "DELETE FROM hune_dashboards WHERE uid = $1";
/// P19: retention.
pub(super) const P19: &str = "DELETE FROM hune_versions WHERE uid = $1 AND version <= $2";
/// P20: one page of history.
pub(super) const P20: &str = "SELECT version, kind, folder_id, etag, saved_at, saved_by, message, save_id::text,
       octet_length(document)
  FROM hune_versions WHERE uid = $1 AND version < $2 ORDER BY version DESC LIMIT $3";
/// P21: one version.
pub(super) const P21: &str = "SELECT kind, folder_id, document, etag, saved_at, saved_by, message, save_id::text
  FROM hune_versions WHERE uid = $1 AND version = $2";
/// P22: create a folder.
pub(super) const P22: &str = "INSERT INTO hune_folders (id, title, created_at, updated_at) VALUES ($1, $2, $3, $3)
  ON CONFLICT (id) DO NOTHING";
/// P23: rename a folder. The same title leaves `updated_at` as it is.
pub(super) const P23: &str = "UPDATE hune_folders SET title = $2,
       updated_at = CASE WHEN title = $2 THEN updated_at ELSE $3 END WHERE id = $1";
/// P24: delete a folder.
pub(super) const P24: &str = "DELETE FROM hune_folders WHERE id = $1";
/// P25: all uids with a current dashboard or a version.
pub(super) const P25: &str = r#"SELECT uid FROM (SELECT uid FROM hune_versions UNION SELECT uid FROM hune_dashboards) u
 ORDER BY uid COLLATE "C""#;
/// P26: all versions of one uid.
pub(super) const P26: &str =
    "SELECT version, kind, folder_id, document, etag, saved_at, saved_by, message, save_id::text
  FROM hune_versions WHERE uid = $1 ORDER BY version";
/// P27: the store is empty. It counts the rows of the twelve tables of step 4, the state included (22.20 item 4). Step 6
/// dropped the table of step 5, so it counts no row of it.
pub(super) const P27: &str = "SELECT (SELECT count(*) FROM hune_folders) + (SELECT count(*) FROM hune_dashboards)
     + (SELECT count(*) FROM hune_versions) + (SELECT count(*) FROM hune_alerts)
     + (SELECT count(*) FROM hune_alert_versions) + (SELECT count(*) FROM hune_alert_runs)
     + (SELECT count(*) FROM hune_alert_run_log) + (SELECT count(*) FROM hune_alert_series)
     + (SELECT count(*) FROM hune_alert_values) + (SELECT count(*) FROM hune_alert_incidents)
     + (SELECT count(*) FROM hune_alert_members) + (SELECT count(*) FROM hune_alert_incident_channels)
     + (SELECT count(*) FROM hune_alert_outbox) + (SELECT count(*) FROM hune_alert_transitions)
     + (SELECT count(*) FROM hune_alert_silences)";
/// P30: rights of the role.
pub(super) const P30: &str = "SELECT r.rolsuper,
       EXISTS (SELECT 1 FROM pg_tables t
                WHERE t.schemaname = 'public'
                  AND t.tablename IN ('hune_schema', 'hune_folders', 'hune_dashboards', 'hune_versions',
                                      'hune_alerts', 'hune_alert_versions', 'hune_alert_runs',
                                      'hune_alert_run_log', 'hune_alert_series', 'hune_alert_values',
                                      'hune_alert_incidents', 'hune_alert_members',
                                      'hune_alert_incident_channels', 'hune_alert_outbox',
                                      'hune_alert_transitions', 'hune_alert_silences')
                  AND pg_has_role(current_user, t.tableowner, 'MEMBER'))
  FROM pg_roles r WHERE r.rolname = current_user";
/// P32: schema version N and `min_reader` K in one statement, so the two numbers come from one snapshot. A schema
/// below 3 has no column `min_reader`: the JSON form of the row gives no key, and K is null.
pub(super) const P32: &str = "SELECT s.version, (to_jsonb(s) ->> 'min_reader')::integer FROM hune_schema s WHERE s.id";
/// The folder of the current dashboard of one uid. Used for the `Exists` answer of a `create`.
pub(super) const P_FOLDER_OF: &str = "SELECT folder_id FROM hune_dashboards WHERE uid = $1";
/// The uid has a current dashboard or a version. Used for an empty page of `history`.
pub(super) const P_UID_KNOWN: &str = "SELECT EXISTS (SELECT 1 FROM hune_dashboards WHERE uid = $1)
    OR EXISTS (SELECT 1 FROM hune_versions WHERE uid = $1)";

/// A5: all current alerts, with the head version of each.
pub(super) const A5: &str = r#"SELECT d.uid, d.folder_id, d.version, d.etag, d.document, d.updated_at, d.updated_by,
       h.version AS h_version, h.etag AS h_etag
  FROM hune_alerts d
  LEFT JOIN LATERAL (SELECT v.version, v.etag FROM hune_alert_versions v
                      WHERE v.uid = d.uid ORDER BY v.version DESC LIMIT 1) h ON true
 ORDER BY d.uid COLLATE "C""#;
/// A6: marks of the current alerts.
pub(super) const A6: &str = r#"SELECT uid, folder_id, etag FROM hune_alerts ORDER BY uid COLLATE "C""#;
/// A7: changed alerts, at most 1000 uids in `$1`.
pub(super) const A7: &str = r#"SELECT d.uid, d.folder_id, d.version, d.etag, d.document, d.updated_at, d.updated_by,
       h.version AS h_version, h.etag AS h_etag
  FROM hune_alerts d
  LEFT JOIN LATERAL (SELECT v.version, v.etag FROM hune_alert_versions v
                      WHERE v.uid = d.uid ORDER BY v.version DESC LIMIT 1) h ON true
 WHERE d.uid = ANY($1::text[]) ORDER BY d.uid COLLATE "C""#;
/// A8: one current alert, with its head version.
pub(super) const A8: &str = r#"SELECT d.uid, d.folder_id, d.version, d.etag, d.document, d.updated_at, d.updated_by,
       h.version AS h_version, h.etag AS h_etag
  FROM hune_alerts d
  LEFT JOIN LATERAL (SELECT v.version, v.etag FROM hune_alert_versions v
                      WHERE v.uid = d.uid ORDER BY v.version DESC LIMIT 1) h ON true
 WHERE d.uid = $1"#;
/// A9: lock of one current alert.
pub(super) const A9: &str = "SELECT folder_id, version, etag, document, updated_at, updated_by
  FROM hune_alerts WHERE uid = $1 FOR UPDATE";
/// A10: alert version with this save id.
pub(super) const A10: &str = "SELECT version, kind, folder_id, etag FROM hune_alert_versions
 WHERE uid = $1 AND save_id = $2::text::uuid";
/// A11: head version of an alert.
pub(super) const A11: &str = "SELECT version, etag, folder_id FROM hune_alert_versions
 WHERE uid = $1 ORDER BY version DESC LIMIT 1";
/// A13: counts of the alerts and of the folders (22.13 item 6).
pub(super) const A13: &str = "SELECT (SELECT count(*) FROM hune_alerts), (SELECT count(*) FROM hune_folders)";
/// A15: insert an alert version.
pub(super) const A15: &str = "INSERT INTO hune_alert_versions (uid, version, kind, folder_id, document, etag,
                                  saved_at, saved_by, message, save_id)
  VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10::text::uuid)";
/// A16: insert a current alert.
pub(super) const A16: &str = "INSERT INTO hune_alerts (uid, folder_id, version, etag, format_version, title,
                          document, updated_at, updated_by)
  VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) ON CONFLICT (uid) DO NOTHING";
/// A17: update a current alert.
pub(super) const A17: &str = "UPDATE hune_alerts SET folder_id = $2, version = $3, etag = $4, format_version = $5,
       title = $6, document = $7, updated_at = $8, updated_by = $9 WHERE uid = $1";
/// A18: remove a current alert.
pub(super) const A18: &str = "DELETE FROM hune_alerts WHERE uid = $1";
/// A19: retention of the alert versions (22.19).
pub(super) const A19: &str = "DELETE FROM hune_alert_versions WHERE uid = $1 AND version <= $2";
/// A20: one page of the history of an alert.
pub(super) const A20: &str = "SELECT version, kind, folder_id, etag, saved_at, saved_by, message, save_id::text,
       octet_length(document)
  FROM hune_alert_versions WHERE uid = $1 AND version < $2 ORDER BY version DESC LIMIT $3";
/// A21: one alert version.
pub(super) const A21: &str = "SELECT kind, folder_id, document, etag, saved_at, saved_by, message, save_id::text
  FROM hune_alert_versions WHERE uid = $1 AND version = $2";
/// A25: all uids with a current alert or an alert version.
pub(super) const A25: &str = r#"SELECT uid FROM (SELECT uid FROM hune_alert_versions UNION SELECT uid FROM hune_alerts) u
 ORDER BY uid COLLATE "C""#;
/// A26: all versions of one alert.
pub(super) const A26: &str =
    "SELECT version, kind, folder_id, document, etag, saved_at, saved_by, message, save_id::text
  FROM hune_alert_versions WHERE uid = $1 ORDER BY version";
/// The folder of the current alert of one uid. Used for the `Exists` answer of a `create`.
pub(super) const A_FOLDER_OF: &str = "SELECT folder_id FROM hune_alerts WHERE uid = $1";
/// The uid has a current alert or an alert version. Used for an empty page of `history`.
pub(super) const A_UID_KNOWN: &str = "SELECT EXISTS (SELECT 1 FROM hune_alerts WHERE uid = $1)
    OR EXISTS (SELECT 1 FROM hune_alert_versions WHERE uid = $1)";
/// One current alert in a folder: the read of `delete_folder` after P24 (26.6). The folder has no foreign key from
/// `hune_alerts`, so this read in the transaction of the delete refuses a folder that holds an alert.
pub(super) const A_IN_FOLDER: &str = "SELECT uid FROM hune_alerts WHERE folder_id = $1 LIMIT 1";

/// The statements of one kind of document (22.13): the dashboard tables or the alert tables.
pub(super) struct Statements {
    pub changed: &'static str,
    pub one: &'static str,
    pub lock: &'static str,
    pub save_id: &'static str,
    pub head: &'static str,
    pub counts: &'static str,
    pub insert_version: &'static str,
    pub insert_current: &'static str,
    pub update_current: &'static str,
    pub remove: &'static str,
    pub retention: &'static str,
    pub page: &'static str,
    pub version: &'static str,
    pub uids: &'static str,
    pub versions: &'static str,
    pub folder_of: &'static str,
    pub uid_known: &'static str,
    /// The table of the current documents, for the messages.
    pub table: &'static str,
}

/// The statements of the dashboards (5.26).
pub(super) const DASHBOARD: Statements = Statements {
    changed: P7,
    one: P8,
    lock: P9,
    save_id: P10,
    head: P11,
    counts: P13,
    insert_version: P15,
    insert_current: P16,
    update_current: P17,
    remove: P18,
    retention: P19,
    page: P20,
    version: P21,
    uids: P25,
    versions: P26,
    folder_of: P_FOLDER_OF,
    uid_known: P_UID_KNOWN,
    table: "hune_dashboards",
};

/// The statements of the alerts (22.13).
pub(super) const ALERT: Statements = Statements {
    changed: A7,
    one: A8,
    lock: A9,
    save_id: A10,
    head: A11,
    counts: A13,
    insert_version: A15,
    insert_current: A16,
    update_current: A17,
    remove: A18,
    retention: A19,
    page: A20,
    version: A21,
    uids: A25,
    versions: A26,
    folder_of: A_FOLDER_OF,
    uid_known: A_UID_KNOWN,
    table: "hune_alerts",
};

/// The statements of a kind of document.
pub(super) fn of(kind: crate::types::DocKind) -> &'static Statements {
    match kind {
        crate::types::DocKind::Dashboard => &DASHBOARD,
        crate::types::DocKind::Alert => &ALERT,
    }
}

/// The statements of schema 6: the ids and the texts of the DML fixture `tests/fixtures/dml/schema-6.sql`.
#[cfg(test)]
pub(super) const ALL: &[(&str, &str)] = &[
    ("P1", P1),
    ("P2", P2),
    ("P4", P4),
    ("P5", P5),
    ("P6", P6),
    ("P7", P7),
    ("P8", P8),
    ("P9", P9),
    ("P10", P10),
    ("P11", P11),
    ("P12", P12),
    ("P13", P13),
    ("P14", P14),
    ("P15", P15),
    ("P16", P16),
    ("P17", P17),
    ("P18", P18),
    ("P19", P19),
    ("P20", P20),
    ("P21", P21),
    ("P22", P22),
    ("P23", P23),
    ("P24", P24),
    ("P25", P25),
    ("P26", P26),
    ("P27", P27),
    ("P30", P30),
    ("P32", P32),
    ("P_FOLDER_OF", P_FOLDER_OF),
    ("P_UID_KNOWN", P_UID_KNOWN),
    ("A5", A5),
    ("A6", A6),
    ("A7", A7),
    ("A8", A8),
    ("A9", A9),
    ("A10", A10),
    ("A11", A11),
    ("A13", A13),
    ("A15", A15),
    ("A16", A16),
    ("A17", A17),
    ("A18", A18),
    ("A19", A19),
    ("A20", A20),
    ("A21", A21),
    ("A25", A25),
    ("A26", A26),
    ("A_FOLDER_OF", A_FOLDER_OF),
    ("A_UID_KNOWN", A_UID_KNOWN),
    ("A_IN_FOLDER", A_IN_FOLDER),
];

#[cfg(test)]
mod tests {
    /// The entries of a DML fixture: the id and the SQL text of each `-- @stmt` block.
    fn entries(text: &str) -> Vec<(String, String)> {
        let mut out: Vec<(String, Vec<&str>)> = Vec::new();
        for line in text.lines() {
            if let Some(id) = line.strip_prefix("-- @stmt ") {
                out.push((id.trim().to_owned(), Vec::new()));
            } else if let Some((_, lines)) = out.last_mut()
                && !line.starts_with("-- @param ")
                && !line.starts_with("-- @result ")
                && !line.starts_with("-- @gone-in ")
                && line != "-- @set"
            {
                lines.push(line);
            }
        }
        out.into_iter().map(|(id, lines)| (id, lines.join("\n").trim().to_owned())).collect()
    }

    /// The DML fixture of schema 6 holds exactly the statements of the binary. A change of a statement
    /// needs a new fixture file, so that the fixtures of the older schemas stay as the old binaries sent them.
    #[test]
    fn the_fixture_of_schema_6_is_the_set_of_statements_of_the_binary() {
        let fixture = entries(include_str!("../../tests/fixtures/dml/schema-6.sql"));
        let mut have: Vec<(String, String)> = fixture.clone();
        have.sort();
        let mut want: Vec<(String, String)> =
            super::ALL.iter().map(|(id, sql)| ((*id).to_owned(), sql.trim().to_owned())).collect();
        want.sort();
        assert_eq!(have, want);
    }

    /// The DML fixture of schema 5 keeps the statements of the binary of schema 5. It differs from the fixture of
    /// schema 6 in P27 and P30 only: these two name the table of step 5, which step 6 dropped. The fixture marks them
    /// with `-- @gone-in 6` (26.17 rule 6, AL-T45).
    #[test]
    fn the_fixture_of_schema_5_differs_from_schema_6_in_the_two_statements_of_the_dropped_table() {
        let five_text = include_str!("../../tests/fixtures/dml/schema-5.sql");
        let five = entries(five_text);
        let six = entries(include_str!("../../tests/fixtures/dml/schema-6.sql"));
        assert_eq!(five.len(), six.len());
        let differ: Vec<&str> = five.iter().zip(&six).filter(|(a, b)| a != b).map(|(a, _)| a.0.as_str()).collect();
        assert_eq!(differ, ["P27", "P30"]);
        for (id, sql) in &five {
            let marked = five_text.contains(&format!("-- @stmt {id}\n-- @gone-in 6\n"));
            assert_eq!(marked, sql.contains("hune_alert_channel_targets"), "{id}: the mark of the dropped table");
        }
    }

    /// The DML fixture of schema 4 keeps the statements of the binary of schema 4. It differs from the fixture of
    /// schema 5 in P27 and P30 only: these two name the table of step 5 in the new binary (26.17 rule 9).
    #[test]
    fn the_fixture_of_schema_4_has_the_statements_of_the_old_binary() {
        let four = entries(include_str!("../../tests/fixtures/dml/schema-4.sql"));
        let five = entries(include_str!("../../tests/fixtures/dml/schema-5.sql"));
        assert_eq!(four.len(), five.len());
        let differ: Vec<&str> = four.iter().zip(&five).filter(|(a, b)| a != b).map(|(a, _)| a.0.as_str()).collect();
        assert_eq!(differ, ["P27", "P30"]);
        assert!(four.iter().all(|(_, sql)| !sql.contains("hune_alert_channel_targets")), "no table of step 5");
    }

    /// The DML fixture of schema 3 keeps the statements of the binary of schema 3: the four tables of schema 3 and no
    /// table of step 4 (26.17 rule 1).
    #[test]
    fn the_fixture_of_schema_3_has_the_statements_of_the_old_binary() {
        let fixture = entries(include_str!("../../tests/fixtures/dml/schema-3.sql"));
        assert_eq!(fixture.len(), 30);
        assert!(fixture.iter().all(|(_, sql)| !sql.contains("hune_alert")), "no alert table in schema 3");
        let p27 = fixture.iter().find(|(id, _)| id == "P27").expect("P27");
        assert!(p27.1.ends_with("+ (SELECT count(*) FROM hune_versions)"), "{}", p27.1);
    }

    #[test]
    fn the_fixture_of_schema_2_has_the_statements_of_the_old_binary() {
        let fixture = entries(include_str!("../../tests/fixtures/dml/schema-2.sql"));
        assert_eq!(fixture.len(), 30);
        assert!(fixture.iter().all(|(id, _)| id != "P28" && id != "P29"), "no statement of the old session lock");
        assert!(fixture.iter().any(|(id, sql)| id == "P3" && sql == "SELECT version FROM hune_schema WHERE id"));
    }
}
