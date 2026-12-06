// SPDX-License-Identifier: MIT OR Apache-2.0
//! The reads and the writes of the routes of the alert module (section 30) on the pool of the state database (26.1a,
//! 30.1 rule 6). The leader writes the run state on its lock session (`alert_state`). The routes read that state here,
//! and write only the silences (25.13 rule 10).
//!
//! Each read examines a bounded number of rows: the caller gives the bound (30.13, 30.14, 30.21). The values are plain
//! rows: the server makes the answers of 30.4 to 30.17 from them. A failure of the database is `Unavailable`; the
//! routes answer `503 alerting_unavailable` for it (30.19).

use std::collections::HashMap;
use std::time::SystemTime;

use deadpool_postgres::Transaction;
use hune_core::alert::message::Delivery;
use hune_core::alert::state::RowStatus;
use hune_core::document::TextEnum;
use tokio_postgres::{IsolationLevel, Row};

use super::alert_state::LEADER_LOCK_KEY;
use super::rows::{from_system, to_system};
use super::{PgStore, conn};
use crate::types::{StoreError, UtcMillis};

// ------------------------------------------------------------------ helpers

fn db(e: &tokio_postgres::Error) -> StoreError {
    StoreError::Unavailable(conn::describe(e))
}

fn col<'a, T: tokio_postgres::types::FromSql<'a>>(row: &'a Row, i: usize) -> Result<T, StoreError> {
    row.try_get(i).map_err(|e| StoreError::Unavailable(format!("a state row cannot be decoded: column {i}: {e}")))
}

fn time(row: &Row, i: usize) -> Result<UtcMillis, StoreError> {
    Ok(from_system(col::<SystemTime>(row, i)?))
}

fn opt_time(row: &Row, i: usize) -> Result<Option<UtcMillis>, StoreError> {
    Ok(col::<Option<SystemTime>>(row, i)?.map(from_system))
}

/// The status of an outbox row (26.3).
fn row_status(text: &str, i: usize) -> Result<RowStatus, StoreError> {
    RowStatus::parse(text)
        .ok_or_else(|| StoreError::Unavailable(format!("a state row cannot be decoded: column {i}: not a row status")))
}

fn out_of_range(i: usize) -> StoreError {
    StoreError::Unavailable(format!("a state row cannot be decoded: column {i}: out of range"))
}

/// An integer column in the range of `T`, for the CHECK bounds of 26.3.
fn small<T: TryFrom<i32>>(row: &Row, i: usize) -> Result<T, StoreError> {
    T::try_from(col::<i32>(row, i)?).map_err(|_| out_of_range(i))
}

fn opt_small<T: TryFrom<i32>>(row: &Row, i: usize) -> Result<Option<T>, StoreError> {
    col::<Option<i32>>(row, i)?.map(|n| T::try_from(n).map_err(|_| out_of_range(i))).transpose()
}

fn ts(t: UtcMillis) -> SystemTime {
    to_system(t)
}

/// The rank of a level in SQL: 3 for `critical`, 2 for `warning`, 1 for `info` and 0 for no level.
const LEVEL_RANK: &str = "CASE level WHEN 'critical' THEN 3 WHEN 'warning' THEN 2 WHEN 'info' THEN 1 ELSE 0 END";

/// Opens a read-only transaction of the level `REPEATABLE READ`: the reads of one answer see one snapshot. A drop of
/// the transaction ends it.
async fn begin_read(obj: &mut deadpool_postgres::Object) -> Result<Transaction<'_>, StoreError> {
    obj.build_transaction()
        .isolation_level(IsolationLevel::RepeatableRead)
        .read_only(true)
        .start()
        .await
        .map_err(|e| db(&e))
}

async fn q(
    tx: &Transaction<'_>,
    sql: &str,
    p: &[&(dyn tokio_postgres::types::ToSql + Sync)],
) -> Result<Vec<Row>, StoreError> {
    let st = tx.prepare_cached(sql).await.map_err(|e| db(&e))?;
    tx.query(&st, p).await.map_err(|e| db(&e))
}

// ------------------------------------------------------------------ the leader (30.4, member `alerting`)

/// The facts of the member `alerting` of 30.4 that the state database gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaderFacts {
    /// A session holds the lock `LEADER_LOCK_KEY` (26.10), as the view `pg_locks` shows it.
    pub locked: bool,
    /// The start of the newest row of the run log (24.10).
    pub newest_run: Option<UtcMillis>,
}

const A_LEADER: &str = "SELECT EXISTS (
  SELECT 1 FROM pg_locks l
   WHERE l.locktype = 'advisory' AND l.granted AND l.objsubid = 1
     AND l.database = (SELECT oid FROM pg_database WHERE datname = current_database())
     AND l.classid = (($1::bigint >> 32) & 4294967295)::oid AND l.objid = ($1::bigint & 4294967295)::oid),
  (SELECT max(run_at) FROM hune_alert_run_log)";

impl PgStore {
    /// Reads the lock of the leader in `pg_locks`, one time for each request (30.4).
    pub async fn alert_leader(&self) -> Result<LeaderFacts, StoreError> {
        {
            let mut obj = self.conn().await?;
            let tx = begin_read(&mut obj).await?;
            let tx = &tx;
            let rows = q(tx, A_LEADER, &[&LEADER_LOCK_KEY]).await?;
            let row = rows.first().ok_or_else(|| StoreError::Unavailable("no row".to_owned()))?;
            Ok(LeaderFacts { locked: col(row, 0)?, newest_run: opt_time(row, 1)? })
        }
    }
}

// ------------------------------------------------------------------ the status of the alerts (30.4)

/// The run record of one alert (24.10).
#[derive(Debug, Clone, PartialEq)]
pub struct RunSummary {
    pub last_run_at: UtcMillis,
    pub duration_ms: i64,
    pub class: String,
    pub code: Option<String>,
    pub fault_ref: Option<String>,
    pub reason: Option<String>,
    pub failing_since: Option<UtcMillis>,
    pub items: Option<i64>,
    pub in_breach: i64,
    pub firing: i64,
    pub worst_key: Option<String>,
    pub worst_value: Option<f64>,
    pub worst_level: Option<String>,
    pub next_run_at: UtcMillis,
}

/// A series key with its value and its level.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyValue {
    pub key: String,
    pub value: Option<f64>,
    pub level: String,
}

/// The counts of the series rows of the kind `firing` of one alert, for `fire_in_ms` and `clear_in_ms` (30.4).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SeriesCounts {
    /// The oldest `breach_since` of a row in the state `breach`.
    pub breach_since: Option<UtcMillis>,
    /// The rows in the state `firing`.
    pub firing: i64,
    /// The rows in the state `clearing`.
    pub clearing: i64,
    /// The newest `clear_since` of a row in the state `clearing`.
    pub clear_since: Option<UtcMillis>,
}

/// One `opened` row of an incident (25.10): the due time of its step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedRow {
    pub channel: String,
    pub step: i64,
    pub due_at: UtcMillis,
    pub status: String,
    pub detail: Option<String>,
}

/// One open incident of an alert, with its members and its `opened` rows (30.4).
#[derive(Debug, Clone, PartialEq)]
pub struct OpenIncidentRows {
    pub id: String,
    pub uid: String,
    pub kind: String,
    pub level: String,
    pub opened_at: UtcMillis,
    /// The members that did not leave.
    pub members_open: i64,
    /// At most `max_members` members that did not leave: the highest level first, then the key in byte order.
    pub members: Vec<KeyValue>,
    /// `last_reason` of the member `run`.
    pub run_reason: Option<String>,
    pub opened: Vec<OpenedRow>,
}

/// One silence row (26.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SilenceRow {
    pub id: String,
    pub uid: Option<String>,
    pub folder: Option<String>,
    pub series: Option<String>,
    pub starts_at: UtcMillis,
    pub ends_at: UtcMillis,
    pub note: String,
    pub created_by: String,
    pub created_at: UtcMillis,
    pub cancelled_at: Option<UtcMillis>,
    pub cancelled_by: Option<String>,
}

/// The state rows of a set of alerts (30.4).
#[derive(Debug, Clone, Default)]
pub struct StatusRows {
    /// The run record of each uid that has one.
    pub runs: HashMap<String, RunSummary>,
    /// The first series of each uid: the rows of the kind `firing` in the state `breach` or `firing`.
    pub series: HashMap<String, Vec<KeyValue>>,
    /// The counts of the series rows of each uid.
    pub counts: HashMap<String, SeriesCounts>,
    /// The open incidents of each uid, `firing` first.
    pub incidents: HashMap<String, Vec<OpenIncidentRows>>,
    /// The silences of the uids and of the folders that have no cancel and that end after now.
    pub silences: Vec<SilenceRow>,
    /// The newest `closed_at` of an incident of each uid.
    pub last_closed: HashMap<String, UtcMillis>,
    /// The `saved_at` of the newest version `disable` and of the newest version `enable` of each uid (22.15).
    pub toggles: HashMap<String, (Option<UtcMillis>, Option<UtcMillis>)>,
}

const A_RUNS: &str = "SELECT uid, last_run_at, duration_ms, class, code, ref, reason, failing_since, items, in_breach,
       firing, worst_key, worst_value, worst_level, next_run_at
  FROM hune_alert_runs WHERE uid = ANY($1::text[])";
const A_SERIES: &str = r#"SELECT uid, series_key, last_value, level FROM (
  SELECT uid, series_key, last_value, level,
         row_number() OVER (PARTITION BY uid ORDER BY CASE level WHEN 'critical' THEN 3 WHEN 'warning' THEN 2 ELSE 1 END DESC,
                                                      series_key COLLATE "C") AS n
    FROM hune_alert_series WHERE uid = ANY($1::text[]) AND kind = 'firing' AND state IN ('breach', 'firing')) s
 WHERE n <= $2 ORDER BY uid, n"#;
const A_COUNTS: &str = "SELECT uid, min(breach_since) FILTER (WHERE state = 'breach'),
       count(*) FILTER (WHERE state = 'firing'), count(*) FILTER (WHERE state = 'clearing'),
       max(clear_since) FILTER (WHERE state = 'clearing')
  FROM hune_alert_series WHERE uid = ANY($1::text[]) AND kind = 'firing' GROUP BY uid";
const A_OPEN: &str = "SELECT id::text, uid, kind, level, opened_at FROM hune_alert_incidents
 WHERE open_key = ANY($1::text[]) ORDER BY uid, kind DESC";
const A_MEMBERS: &str = r#"SELECT incident_id::text, series_key, last_value, level, last_reason, total FROM (
  SELECT incident_id, series_key, last_value, level, last_reason,
         row_number() OVER (PARTITION BY incident_id
                            ORDER BY CASE level WHEN 'critical' THEN 3 WHEN 'warning' THEN 2 ELSE 1 END DESC,
                                     series_key COLLATE "C") AS n,
         count(*) OVER (PARTITION BY incident_id) AS total
    FROM hune_alert_members WHERE incident_id = ANY($1::text[]::uuid[]) AND left_at IS NULL) m
 WHERE n <= $2 ORDER BY incident_id, n"#;
const A_OPENED: &str = r#"SELECT incident_id::text, channel, step, due_at, status, detail FROM hune_alert_outbox
 WHERE incident_id = ANY($1::text[]::uuid[]) AND kind = 'opened' ORDER BY incident_id, step, channel COLLATE "C""#;
const A_SILENCES_NOW: &str =
    "SELECT id::text, uid, folder_id, series_key, starts_at, ends_at, note, created_by, created_at,
       cancelled_at, cancelled_by
  FROM hune_alert_silences
 WHERE (uid = ANY($1::text[]) OR folder_id = ANY($2::text[])) AND cancelled_at IS NULL AND ends_at > $3
 ORDER BY ends_at, id";
const A_CLOSED: &str = "SELECT uid, max(closed_at) FROM hune_alert_incidents
 WHERE uid = ANY($1::text[]) AND closed_at IS NOT NULL GROUP BY uid";
const A_TOGGLES: &str =
    "SELECT uid, max(saved_at) FILTER (WHERE kind = 'disable'), max(saved_at) FILTER (WHERE kind = 'enable')
  FROM hune_alert_versions WHERE uid = ANY($1::text[]) AND kind IN ('enable', 'disable') GROUP BY uid";
const A_OUTSIDE: &str = "SELECT count(*) FROM hune_alert_members
 WHERE incident_id = $1::text::uuid AND left_at IS NULL AND series_key <> ALL($2::text[])";

fn silence_row(row: &Row) -> Result<SilenceRow, StoreError> {
    Ok(SilenceRow {
        id: col(row, 0)?,
        uid: col(row, 1)?,
        folder: col(row, 2)?,
        series: col(row, 3)?,
        starts_at: time(row, 4)?,
        ends_at: time(row, 5)?,
        note: col(row, 6)?,
        created_by: col(row, 7)?,
        created_at: time(row, 8)?,
        cancelled_at: opt_time(row, 9)?,
        cancelled_by: col(row, 10)?,
    })
}

impl PgStore {
    /// Reads the state rows of the alerts `uids` in one snapshot (30.4). `folders` are the folders of the alerts now,
    /// for the silences of a folder. `max_series` bounds the series of each alert and the members of each incident.
    pub async fn alert_status_rows(
        &self,
        uids: &[String],
        folders: &[String],
        now: UtcMillis,
        max_series: i64,
    ) -> Result<StatusRows, StoreError> {
        if uids.is_empty() {
            return Ok(StatusRows::default());
        }
        {
            let mut obj = self.conn().await?;
            let tx = begin_read(&mut obj).await?;
            let tx = &tx;
            let mut out = StatusRows::default();
            for row in q(tx, A_RUNS, &[&uids]).await? {
                let uid: String = col(&row, 0)?;
                let run = RunSummary {
                    last_run_at: time(&row, 1)?,
                    duration_ms: i64::from(col::<i32>(&row, 2)?),
                    class: col(&row, 3)?,
                    code: col(&row, 4)?,
                    fault_ref: col(&row, 5)?,
                    reason: col(&row, 6)?,
                    failing_since: opt_time(&row, 7)?,
                    items: col::<Option<i32>>(&row, 8)?.map(i64::from),
                    in_breach: i64::from(col::<i32>(&row, 9)?),
                    firing: i64::from(col::<i32>(&row, 10)?),
                    worst_key: col(&row, 11)?,
                    worst_value: col(&row, 12)?,
                    worst_level: col(&row, 13)?,
                    next_run_at: time(&row, 14)?,
                };
                out.runs.insert(uid, run);
            }
            for row in q(tx, A_SERIES, &[&uids, &max_series]).await? {
                let uid: String = col(&row, 0)?;
                let kv = KeyValue { key: col(&row, 1)?, value: col(&row, 2)?, level: col(&row, 3)? };
                out.series.entry(uid).or_default().push(kv);
            }
            for row in q(tx, A_COUNTS, &[&uids]).await? {
                let uid: String = col(&row, 0)?;
                let counts = SeriesCounts {
                    breach_since: opt_time(&row, 1)?,
                    firing: col(&row, 2)?,
                    clearing: col(&row, 3)?,
                    clear_since: opt_time(&row, 4)?,
                };
                out.counts.insert(uid, counts);
            }
            let keys: Vec<String> = uids.iter().flat_map(|u| [format!("{u}|firing"), format!("{u}|error")]).collect();
            let mut open: Vec<OpenIncidentRows> = Vec::new();
            for row in q(tx, A_OPEN, &[&keys]).await? {
                open.push(OpenIncidentRows {
                    id: col(&row, 0)?,
                    uid: col(&row, 1)?,
                    kind: col(&row, 2)?,
                    level: col(&row, 3)?,
                    opened_at: time(&row, 4)?,
                    members_open: 0,
                    members: Vec::new(),
                    run_reason: None,
                    opened: Vec::new(),
                });
            }
            let ids: Vec<String> = open.iter().map(|i| i.id.clone()).collect();
            if !ids.is_empty() {
                for row in q(tx, A_MEMBERS, &[&ids, &max_series]).await? {
                    let id: String = col(&row, 0)?;
                    let Some(inc) = open.iter_mut().find(|i| i.id == id) else { continue };
                    let key: String = col(&row, 1)?;
                    if key == "run" {
                        inc.run_reason = col(&row, 4)?;
                    }
                    inc.members_open = col(&row, 5)?;
                    inc.members.push(KeyValue { key, value: col(&row, 2)?, level: col(&row, 3)? });
                }
                for row in q(tx, A_OPENED, &[&ids]).await? {
                    let id: String = col(&row, 0)?;
                    let Some(inc) = open.iter_mut().find(|i| i.id == id) else { continue };
                    inc.opened.push(OpenedRow {
                        channel: col(&row, 1)?,
                        step: i64::from(col::<i32>(&row, 2)?),
                        due_at: time(&row, 3)?,
                        status: col(&row, 4)?,
                        detail: col(&row, 5)?,
                    });
                }
            }
            for inc in open {
                out.incidents.entry(inc.uid.clone()).or_default().push(inc);
            }
            let now_ts = ts(now);
            for row in q(tx, A_SILENCES_NOW, &[&uids, &folders, &now_ts]).await? {
                out.silences.push(silence_row(&row)?);
            }
            for row in q(tx, A_CLOSED, &[&uids]).await? {
                out.last_closed.insert(col(&row, 0)?, time(&row, 1)?);
            }
            for row in q(tx, A_TOGGLES, &[&uids]).await? {
                out.toggles.insert(col(&row, 0)?, (opt_time(&row, 1)?, opt_time(&row, 2)?));
            }
            Ok(out)
        }
    }

    /// The count of the members of an incident that did not leave and whose key is not in `keys`: 0 when the
    /// `series` silences of `keys` cover each member (30.4, `stopped_by_silence`).
    pub async fn alert_members_outside(&self, incident: &str, keys: &[String]) -> Result<i64, StoreError> {
        {
            let mut obj = self.conn().await?;
            let tx = begin_read(&mut obj).await?;
            let tx = &tx;
            let rows = q(tx, A_OUTSIDE, &[&incident, &keys]).await?;
            rows.first().map_or(Ok(0), |r| col(r, 0))
        }
    }
}

// ------------------------------------------------------------------ incidents (30.15)

/// The order of a page of incidents (30.15).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IncidentOrder {
    /// By `opened_at`, the newest first, then by id.
    Opened,
    /// By `closed_at`, the newest first, then by id. Only with `open=false`.
    Closed,
}

/// The filters and the position of a page of incidents (30.15).
#[derive(Debug, Clone)]
pub struct IncidentQuery {
    pub uid: Option<String>,
    /// The alerts of a folder now: `Some` with the parameter `folder`.
    pub uids: Option<Vec<String>>,
    pub kind: Option<String>,
    pub open: Option<bool>,
    pub order: IncidentOrder,
    /// The range of 7.3: the incidents whose time overlaps it.
    pub range: Option<(UtcMillis, UtcMillis)>,
    /// The sort time and the id of the last visible item of the previous page.
    pub after: Option<(UtcMillis, String)>,
    /// The rows that the previous page examined and hid after its last visible item.
    pub skip: i64,
    /// The most rows to read.
    pub limit: i64,
    pub now: UtcMillis,
}

/// One incident row (26.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncidentRow {
    pub id: String,
    pub uid: String,
    pub kind: String,
    pub level: String,
    pub opened_at: UtcMillis,
    pub closed_at: Option<UtcMillis>,
}

impl IncidentRow {
    /// The sort time of the row in a page of the order.
    pub fn sort_time(&self, order: IncidentOrder) -> UtcMillis {
        match order {
            IncidentOrder::Opened => self.opened_at,
            IncidentOrder::Closed => self.closed_at.unwrap_or(self.opened_at),
        }
    }
}

const I_FILTER: &str = "($1::text IS NULL OR uid = $1) AND ($2::text[] IS NULL OR uid = ANY($2))
   AND ($3::text IS NULL OR kind = $3) AND ($4::bool IS NULL OR (open_key IS NOT NULL) = $4)
   AND ($5::timestamptz IS NULL OR (opened_at < $6 AND COALESCE(closed_at, $7) >= $5))";
const I_PAGE_OPENED: &str = "SELECT id::text, uid, kind, level, opened_at, closed_at FROM hune_alert_incidents
 WHERE {F} AND ($8::timestamptz IS NULL OR (opened_at, id) < ($8, $9::text::uuid))
 ORDER BY opened_at DESC, id DESC OFFSET $10 LIMIT $11";
const I_PAGE_CLOSED: &str = "SELECT id::text, uid, kind, level, opened_at, closed_at FROM hune_alert_incidents
 WHERE {F} AND closed_at IS NOT NULL AND ($8::timestamptz IS NULL OR (closed_at, id) < ($8, $9::text::uuid))
 ORDER BY closed_at DESC, id DESC OFFSET $10 LIMIT $11";
const I_ONE: &str = "SELECT id::text, uid, kind, level, opened_at, closed_at FROM hune_alert_incidents
 WHERE id = $1::text::uuid";
const I_LISTED: &str = r#"SELECT incident_id::text, series_key, last_reason, total FROM (
  SELECT incident_id, series_key, last_reason,
         row_number() OVER (PARTITION BY incident_id ORDER BY (left_at IS NULL) DESC, series_key COLLATE "C") AS n,
         count(*) OVER (PARTITION BY incident_id) AS total
    FROM hune_alert_members WHERE incident_id = ANY($1::text[]::uuid[])) m
 WHERE n <= $2 OR series_key = 'run' ORDER BY incident_id, n"#;

fn incident_row(row: &Row) -> Result<IncidentRow, StoreError> {
    Ok(IncidentRow {
        id: col(row, 0)?,
        uid: col(row, 1)?,
        kind: col(row, 2)?,
        level: col(row, 3)?,
        opened_at: time(row, 4)?,
        closed_at: opt_time(row, 5)?,
    })
}

/// The member keys of an item of the incident list (30.15).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ListedMembers {
    /// Each member of the incident.
    pub total: i64,
    /// At most `max` keys: the members that did not leave first, then the key in byte order.
    pub keys: Vec<String>,
    /// `last_reason` of the member `run`.
    pub run_reason: Option<String>,
}

/// One member of the read of one incident (30.15).
#[derive(Debug, Clone, PartialEq)]
pub struct MemberRow {
    pub key: String,
    pub level: String,
    pub value: Option<f64>,
    pub joined_at: UtcMillis,
    pub left_at: Option<UtcMillis>,
    pub leave_reason: Option<String>,
}

/// One transition of the read of one incident (25.15, 30.15).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransitionRow {
    pub at: UtcMillis,
    pub kind: String,
    pub key: Option<String>,
    pub detail: Option<String>,
}

/// One outbox row (26.3, 26.13): the facts of a message and of its send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutboxRead {
    pub id: String,
    pub incident: String,
    pub channel: String,
    pub seq: i64,
    pub kind: String,
    pub step: i64,
    pub level: String,
    pub word: Option<String>,
    pub status: RowStatus,
    pub created_at: UtcMillis,
    pub due_at: UtcMillis,
    pub attempts: u8,
    pub first_attempt_at: Option<UtcMillis>,
    pub last_attempt_at: Option<UtcMillis>,
    /// The HTTP status or the SMTP reply of the last attempt.
    pub last_status: Option<u16>,
    pub remote_code: Option<String>,
    pub final_failure: bool,
    pub targets: Option<i64>,
    pub detail: Option<String>,
    pub body: Option<String>,
    pub finished_at: Option<UtcMillis>,
}

const OUTBOX_COLUMNS: &str =
    "o.id::text, o.incident_id::text, o.channel, o.seq, o.kind, o.step, o.level, o.word, o.status,
       o.created_at, o.due_at, o.attempts, o.first_attempt_at, o.last_attempt_at, o.last_status, o.remote_code,
       o.final_failure, o.targets, o.detail, o.body, o.finished_at";

fn outbox_read(row: &Row) -> Result<OutboxRead, StoreError> {
    outbox_read_at(row, 0)
}

impl OutboxRead {
    /// The facts of the delivery text of the row (28.9 rule 8). `smtp` is `true` for a channel of the type `email`.
    pub fn delivery(&self, smtp: bool) -> Delivery<'_> {
        Delivery {
            status: self.status,
            detail: self.detail.as_deref(),
            attempts: self.attempts,
            first_attempt_at: self.first_attempt_at,
            finished_at: self.finished_at,
            last_status: self.last_status,
            remote_code: self.remote_code.as_deref(),
            final_failure: self.final_failure,
            smtp,
        }
    }
}

/// The read of one incident (30.15).
#[derive(Debug, Clone, PartialEq)]
pub struct IncidentDetail {
    pub members_total: i64,
    pub members: Vec<MemberRow>,
    pub transitions_total: i64,
    pub transitions: Vec<TransitionRow>,
    pub messages_total: i64,
    pub messages: Vec<OutboxRead>,
    /// `last_reason` of the member `run`.
    pub run_reason: Option<String>,
}

const D_MEMBERS: &str = r#"SELECT series_key, level, last_value, joined_at, left_at, leave_reason, last_reason
  FROM hune_alert_members WHERE incident_id = $1::text::uuid
 ORDER BY (left_at IS NULL) DESC,
          CASE WHEN left_at IS NULL THEN CASE level WHEN 'critical' THEN 3 WHEN 'warning' THEN 2 ELSE 1 END END DESC,
          left_at DESC, series_key COLLATE "C"
 LIMIT $2"#;
const D_MEMBER_COUNT: &str = "SELECT count(*), (SELECT last_reason FROM hune_alert_members
   WHERE incident_id = $1::text::uuid AND series_key = 'run')
  FROM hune_alert_members WHERE incident_id = $1::text::uuid";
const D_KINDS: &str = "('incident_open', 'incident_close', 'join', 'leave', 'level_rise', 'level_fall')";
const D_TRANSITIONS: &str = "SELECT happened_at, kind, series_key, detail FROM (
  SELECT happened_at, kind, series_key, detail, id FROM hune_alert_transitions
   WHERE incident_id = $1::text::uuid AND kind IN {K} ORDER BY happened_at DESC, id DESC LIMIT $2) t
 ORDER BY happened_at, id";
const D_TRANSITION_COUNT: &str =
    "SELECT count(*) FROM hune_alert_transitions WHERE incident_id = $1::text::uuid AND kind IN {K}";
const D_MESSAGES: &str = r#"SELECT {C} FROM (
  SELECT * FROM hune_alert_outbox WHERE incident_id = $1::text::uuid
   ORDER BY created_at DESC, channel COLLATE "C" DESC, seq DESC LIMIT $2) o
 ORDER BY o.created_at, o.channel COLLATE "C", o.seq"#;
const D_MESSAGE_COUNT: &str = "SELECT count(*) FROM hune_alert_outbox WHERE incident_id = $1::text::uuid";

impl PgStore {
    /// Reads one page of incident rows from the position of `q`, at most `q.limit` rows (30.13, 30.15).
    pub async fn alert_incident_rows(&self, query: &IncidentQuery) -> Result<Vec<IncidentRow>, StoreError> {
        let sql = match query.order {
            IncidentOrder::Opened => I_PAGE_OPENED.replace("{F}", I_FILTER),
            IncidentOrder::Closed => I_PAGE_CLOSED.replace("{F}", I_FILTER),
        };
        let (from, to) = match query.range {
            Some((f, t)) => (Some(ts(f)), Some(ts(t))),
            None => (None, None),
        };
        let now = ts(query.now);
        let after_t = query.after.as_ref().map(|(t, _)| ts(*t));
        let after_id = query.after.as_ref().map(|(_, id)| id.clone());
        {
            let mut obj = self.conn().await?;
            let tx = begin_read(&mut obj).await?;
            let tx = &tx;
            let rows = q(
                tx,
                &sql,
                &[
                    &query.uid,
                    &query.uids,
                    &query.kind,
                    &query.open,
                    &from,
                    &to,
                    &now,
                    &after_t,
                    &after_id,
                    &query.skip,
                    &query.limit,
                ],
            )
            .await?;
            rows.iter().map(incident_row).collect()
        }
    }

    /// Reads one incident row by its id, or `None` (27.13 rule 4).
    pub async fn alert_incident(&self, id: &str) -> Result<Option<IncidentRow>, StoreError> {
        let mut obj = self.conn().await?;
        let tx = begin_read(&mut obj).await?;
        let rows = q(&tx, I_ONE, &[&id]).await?;
        rows.first().map(incident_row).transpose()
    }

    /// The member keys of the items of a page of incidents (30.15).
    pub async fn alert_listed_members(
        &self,
        ids: &[String],
        max: i64,
    ) -> Result<HashMap<String, ListedMembers>, StoreError> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        {
            let mut obj = self.conn().await?;
            let tx = begin_read(&mut obj).await?;
            let tx = &tx;
            let mut out: HashMap<String, ListedMembers> = HashMap::new();
            for row in q(tx, I_LISTED, &[&ids, &max]).await? {
                let id: String = col(&row, 0)?;
                let key: String = col(&row, 1)?;
                let entry = out.entry(id).or_default();
                entry.total = col(&row, 3)?;
                if key == "run" {
                    entry.run_reason = col(&row, 2)?;
                }
                if entry.keys.len() < usize::try_from(max).unwrap_or(0) {
                    entry.keys.push(key);
                }
            }
            Ok(out)
        }
    }

    /// Reads the members, the transitions and the messages of one incident (30.15), each with its bound.
    pub async fn alert_incident_detail(
        &self,
        id: &str,
        max_members: i64,
        max_transitions: i64,
        max_messages: i64,
    ) -> Result<IncidentDetail, StoreError> {
        let transitions_sql = D_TRANSITIONS.replace("{K}", D_KINDS);
        let transition_count = D_TRANSITION_COUNT.replace("{K}", D_KINDS);
        let messages_sql = D_MESSAGES.replace("{C}", OUTBOX_COLUMNS);
        {
            let mut obj = self.conn().await?;
            let tx = begin_read(&mut obj).await?;
            let tx = &tx;
            let mut members = Vec::new();
            for row in q(tx, D_MEMBERS, &[&id, &max_members]).await? {
                members.push(MemberRow {
                    key: col(&row, 0)?,
                    level: col(&row, 1)?,
                    value: col(&row, 2)?,
                    joined_at: time(&row, 3)?,
                    left_at: opt_time(&row, 4)?,
                    leave_reason: col(&row, 5)?,
                });
            }
            let counts = q(tx, D_MEMBER_COUNT, &[&id]).await?;
            let (members_total, run_reason) = match counts.first() {
                Some(r) => (col::<i64>(r, 0)?, col::<Option<String>>(r, 1)?),
                None => (0, None),
            };
            let mut transitions = Vec::new();
            for row in q(tx, &transitions_sql, &[&id, &max_transitions]).await? {
                transitions.push(TransitionRow {
                    at: time(&row, 0)?,
                    kind: col(&row, 1)?,
                    key: col(&row, 2)?,
                    detail: col(&row, 3)?,
                });
            }
            let transitions_total = q(tx, &transition_count, &[&id]).await?.first().map_or(Ok(0), |r| col(r, 0))?;
            let messages = q(tx, &messages_sql, &[&id, &max_messages])
                .await?
                .iter()
                .map(outbox_read)
                .collect::<Result<Vec<_>, _>>()?;
            let messages_total = q(tx, D_MESSAGE_COUNT, &[&id]).await?.first().map_or(Ok(0), |r| col(r, 0))?;
            Ok(IncidentDetail {
                members_total,
                members,
                transitions_total,
                transitions,
                messages_total,
                messages,
                run_reason,
            })
        }
    }
}

// ------------------------------------------------------------------ silences (30.16)

/// The scope of a silence (25.13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SilenceScope {
    /// One alert, with or without one series.
    Alert { uid: String, series: Option<String> },
    /// One folder.
    Folder(String),
}

impl SilenceScope {
    /// The scope text of the lock of 30.16: `uid:<uid>` or `folder:<folder>`.
    pub fn lock_text(&self) -> String {
        match self {
            SilenceScope::Alert { uid, .. } => format!("uid:{uid}"),
            SilenceScope::Folder(f) => format!("folder:{f}"),
        }
    }
}

/// A new silence (30.16), checked by the route.
#[derive(Debug, Clone)]
pub struct NewSilence {
    pub id: String,
    pub scope: SilenceScope,
    pub starts_at: UtcMillis,
    pub ends_at: UtcMillis,
    pub note: String,
    pub created_by: String,
    pub created_at: UtcMillis,
}

/// The result of a create (30.16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SilenceCreated {
    /// The row is written.
    Written(Box<SilenceRow>),
    /// The scope holds `max_active` silences that are `pending` or `active`, or `max_per_hour` silences made in the
    /// last hour: `too_many`.
    TooMany,
}

const S_LOCK: &str = "SELECT pg_advisory_xact_lock(hashtextextended('alert-silence:' || $1, 0))";
const S_COUNTS: &str = "SELECT count(*) FILTER (WHERE cancelled_at IS NULL AND ends_at > $3),
       count(*) FILTER (WHERE created_at > $4)
  FROM hune_alert_silences WHERE ($1::text IS NOT NULL AND uid = $1) OR ($2::text IS NOT NULL AND folder_id = $2)";
const S_INSERT: &str = "INSERT INTO hune_alert_silences (id, uid, folder_id, series_key, starts_at, ends_at, note,
       created_by, created_at)
VALUES ($1::text::uuid, $2, $3, $4, $5, $6, $7, $8, $9)
RETURNING id::text, uid, folder_id, series_key, starts_at, ends_at, note, created_by, created_at, cancelled_at,
          cancelled_by";
const S_ONE: &str = "SELECT id::text, uid, folder_id, series_key, starts_at, ends_at, note, created_by, created_at,
       cancelled_at, cancelled_by FROM hune_alert_silences WHERE id = $1::text::uuid";
const S_CANCEL: &str = "UPDATE hune_alert_silences SET cancelled_at = $2, cancelled_by = $3
 WHERE id = $1::text::uuid AND cancelled_at IS NULL AND ends_at > $2
RETURNING id::text, uid, folder_id, series_key, starts_at, ends_at, note, created_by, created_at, cancelled_at,
          cancelled_by";
/// The filter of the states of 30.16 at the time `$5`: `pending`, `active` or `ended`.
const S_PAGE: &str = "SELECT id::text, uid, folder_id, series_key, starts_at, ends_at, note, created_by, created_at,
       cancelled_at, cancelled_by
  FROM hune_alert_silences
 WHERE ($1::text IS NULL OR uid = $1 OR ($2::text IS NOT NULL AND folder_id = $2))
   AND ($3::text IS NULL OR folder_id = $3)
   AND ($4::text IS NULL
        OR ($4 = 'pending' AND cancelled_at IS NULL AND starts_at > $5)
        OR ($4 = 'active' AND cancelled_at IS NULL AND starts_at <= $5 AND ends_at > $5)
        OR ($4 = 'ended' AND (cancelled_at IS NOT NULL OR ends_at <= $5)))
   AND ($6::timestamptz IS NULL OR (ends_at, id) < ($6, $7::text::uuid))
 ORDER BY ends_at DESC, id DESC OFFSET $8 LIMIT $9";

/// The filters and the position of a page of silences (30.16).
#[derive(Debug, Clone)]
pub struct SilenceQuery {
    /// The silences that cover the alert: its own silences, and the silences of `uid_folder`, its folder now.
    pub uid: Option<String>,
    pub uid_folder: Option<String>,
    /// The silences of this folder only.
    pub folder: Option<String>,
    pub state: Option<String>,
    pub now: UtcMillis,
    /// `end_ms` and the id of the last visible item of the previous page.
    pub after: Option<(UtcMillis, String)>,
    pub skip: i64,
    pub limit: i64,
}

impl PgStore {
    /// Creates a silence in one transaction: the lock of its scope, the counts of `too_many`, then the row (30.16).
    /// Two creates for one scope thus run one after the other, and the two bounds are hard bounds.
    pub async fn alert_silence_create(
        &self,
        new: &NewSilence,
        max_active: i64,
        max_per_hour: i64,
    ) -> Result<SilenceCreated, StoreError> {
        let (uid, folder, series) = match &new.scope {
            SilenceScope::Alert { uid, series } => (Some(uid.clone()), None, series.clone()),
            SilenceScope::Folder(f) => (None, Some(f.clone()), None),
        };
        let lock = new.scope.lock_text();
        let now = ts(new.created_at);
        let hour_ago = ts(UtcMillis::from_millis(new.created_at.as_millis().saturating_sub(3_600_000)));
        let mut obj = self.conn().await?;
        let tx = obj.transaction().await.map_err(|e| db(&e))?;
        q(&tx, S_LOCK, &[&lock]).await?;
        let counts = q(&tx, S_COUNTS, &[&uid, &folder, &now, &hour_ago]).await?;
        let (active, recent): (i64, i64) = match counts.first() {
            Some(r) => (col(r, 0)?, col(r, 1)?),
            None => (0, 0),
        };
        if active >= max_active || recent >= max_per_hour {
            tx.rollback().await.map_err(|e| db(&e))?;
            return Ok(SilenceCreated::TooMany);
        }
        let rows = q(
            &tx,
            S_INSERT,
            &[&new.id, &uid, &folder, &series, &ts(new.starts_at), &ts(new.ends_at), &new.note, &new.created_by, &now],
        )
        .await?;
        let row = rows.first().ok_or_else(|| StoreError::Unavailable("the insert gave no row".to_owned()))?;
        let written = silence_row(row)?;
        tx.commit().await.map_err(|e| db(&e))?;
        Ok(SilenceCreated::Written(Box::new(written)))
    }

    /// Reads one silence by its id, or `None` (27.13 rule 4).
    pub async fn alert_silence(&self, id: &str) -> Result<Option<SilenceRow>, StoreError> {
        let mut obj = self.conn().await?;
        let tx = begin_read(&mut obj).await?;
        let rows = q(&tx, S_ONE, &[&id]).await?;
        rows.first().map(silence_row).transpose()
    }

    /// Cancels a silence that has not ended: it ends at `now` (30.16). `None` when the silence ended already.
    pub async fn alert_silence_cancel(
        &self,
        id: &str,
        by: &str,
        now: UtcMillis,
    ) -> Result<Option<SilenceRow>, StoreError> {
        let obj = self.conn().await?;
        let st = obj.prepare_cached(S_CANCEL).await.map_err(|e| db(&e))?;
        let rows = obj.query(&st, &[&id, &ts(now), &by]).await.map_err(|e| db(&e))?;
        rows.first().map(silence_row).transpose()
    }

    /// Reads one page of silences from the position of `query` (30.13, 30.16).
    pub async fn alert_silence_rows(&self, query: &SilenceQuery) -> Result<Vec<SilenceRow>, StoreError> {
        let after_t = query.after.as_ref().map(|(t, _)| ts(*t));
        let after_id = query.after.as_ref().map(|(_, id)| id.clone());
        let now = ts(query.now);
        {
            let mut obj = self.conn().await?;
            let tx = begin_read(&mut obj).await?;
            let tx = &tx;
            let rows = q(
                tx,
                S_PAGE,
                &[
                    &query.uid,
                    &query.uid_folder,
                    &query.folder,
                    &query.state,
                    &now,
                    &after_t,
                    &after_id,
                    &query.skip,
                    &query.limit,
                ],
            )
            .await?;
            rows.iter().map(silence_row).collect()
        }
    }
}

// ------------------------------------------------------------------ values, spans and runs (30.14)

/// The range and the buckets of a chart read (30.14 rule 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Buckets {
    pub from: UtcMillis,
    pub to: UtcMillis,
    /// The width w of a bucket, in milliseconds.
    pub width_ms: i64,
    /// `MAX_VALUE_ROWS_EXAMINED`.
    pub max_rows: i64,
}

/// The first level of the Threshold of an alert, for the distance of 24.9 rule 8: the operator and its values.
#[derive(Debug, Clone, PartialEq)]
pub struct FirstLevel {
    /// `above`, `below`, `within` or `outside`.
    pub is: String,
    pub x0: f64,
    pub x1: f64,
}

/// One series of the range: the highest level of a point and the value of the newest point (30.14 rule 3).
#[derive(Debug, Clone, PartialEq)]
pub struct SeriesRank {
    pub key: String,
    /// 3 for `critical`, 2 for `warning`, 1 for `info`, 0 for no breach.
    pub top: i32,
    pub newest_value: f64,
}

/// One kept point: `[at_ms, value, level]` (30.14 rule 2).
#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    pub at: UtcMillis,
    pub value: f64,
    pub level: Option<String>,
}

/// The rows that a chart read examined (30.14 rule 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Examined {
    /// True when more rows than the bound are in the range.
    pub truncated: bool,
    /// The time of the oldest row that the read examined, when `truncated`.
    pub read_from: Option<UtcMillis>,
}

/// The rows of the range, the newest first, at most the bound (30.14 rule 4). `$1` is the uid list, `$2` and `$3`
/// the range, `$4` the bound.
const V_ROWS: &str = "r0 AS (SELECT uid, run_at, series_key, input_value, level FROM hune_alert_values
   WHERE uid = ANY($1::text[]) AND run_at >= $2 AND run_at < $3
   ORDER BY run_at DESC, uid, series_key LIMIT $4::bigint + 1),
 r AS (SELECT * FROM r0 ORDER BY run_at DESC, uid, series_key LIMIT $4)";
const V_EXAMINED: &str = "WITH {R} SELECT (SELECT count(*) FROM r0) > $4, (SELECT min(run_at) FROM r)";
const V_RANK: &str = "WITH {R} SELECT series_key, max({L}), (array_agg(input_value ORDER BY run_at DESC))[1]
  FROM r GROUP BY series_key";
const V_POINTS: &str = "WITH {R} SELECT DISTINCT ON (series_key, b) series_key, run_at, input_value, level FROM (
  SELECT series_key, run_at, input_value, level, {L} AS rk,
         ((EXTRACT(EPOCH FROM run_at) * 1000)::bigint - $5) / $6 AS b
    FROM r WHERE series_key = ANY($7::text[])) x
 ORDER BY series_key, b, rk DESC, run_at DESC";
/// The point of each alert and bucket: the highest level, then the greatest distance (24.9 rule 8), then the latest.
const V_FOLDER: &str = "WITH {R}, a AS (SELECT * FROM unnest($1::text[], $7::text[], $8::float8[], $9::float8[])
   AS a(uid, op, x0, x1))
SELECT DISTINCT ON (uid, b) uid, run_at, input_value, level FROM (
  SELECT r.uid, r.run_at, r.input_value, r.level, {L} AS rk,
         ((EXTRACT(EPOCH FROM r.run_at) * 1000)::bigint - $5) / $6 AS b,
         CASE a.op WHEN 'above' THEN r.input_value - a.x0 WHEN 'below' THEN a.x0 - r.input_value
                   WHEN 'within' THEN least(r.input_value - a.x0, a.x1 - r.input_value)
                   WHEN 'outside' THEN greatest(a.x0 - r.input_value, r.input_value - a.x1) ELSE 0 END AS d
    FROM r JOIN a ON a.uid = r.uid) x
 ORDER BY uid, b, rk DESC, d DESC, run_at DESC";
const V_RUNS: &str = "WITH r0 AS (SELECT run_at, duration_ms, class, code FROM hune_alert_run_log
   WHERE uid = $1 AND run_at >= $2 AND run_at < $3 ORDER BY run_at DESC LIMIT $4::bigint + 1),
 r AS (SELECT * FROM r0 ORDER BY run_at DESC LIMIT $4)
SELECT b, count(*), min(run_at), max(run_at), max(duration_ms),
       percentile_disc(0.5) WITHIN GROUP (ORDER BY duration_ms),
       count(*) FILTER (WHERE class = 'error'),
       (array_agg(code ORDER BY run_at DESC) FILTER (WHERE class = 'error'))[1],
       count(*) FILTER (WHERE class <> 'error' AND duration_ms > $7)
  FROM (SELECT *, ((EXTRACT(EPOCH FROM run_at) * 1000)::bigint - $5) / $6 AS b FROM r) x
 GROUP BY b ORDER BY b";
const V_RUNS_EXAMINED: &str = "WITH r0 AS (SELECT run_at FROM hune_alert_run_log
   WHERE uid = $1 AND run_at >= $2 AND run_at < $3 ORDER BY run_at DESC LIMIT $4::bigint + 1),
 r AS (SELECT * FROM r0 ORDER BY run_at DESC LIMIT $4)
SELECT (SELECT count(*) FROM r0) > $4, (SELECT min(run_at) FROM r)";

fn with_rows(sql: &str) -> String {
    sql.replace("{R}", V_ROWS).replace("{L}", LEVEL_RANK)
}

/// One bucket of the run log (30.14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunBucket {
    pub index: i64,
    pub count: i64,
    pub first: UtcMillis,
    pub last: UtcMillis,
    pub max_ms: i64,
    pub median_ms: i64,
    pub failed: i64,
    pub failed_code: Option<String>,
    pub slow: i64,
}

/// The rows of the state of one alert for its spans (30.14).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SpanRows {
    /// The incidents that overlap the range, the newest `opened_at` first, at most the bound plus one.
    pub incidents: Vec<IncidentRow>,
    /// The silences of the alert and of its folder now that overlap the range, the newest start first.
    pub silences: Vec<SilenceRow>,
    /// The versions `enable` and `disable` of the alert, in version order: the kind and `saved_at`.
    pub toggles: Vec<(String, UtcMillis)>,
    /// The start of the oldest row of the run log of the alert.
    pub oldest_run: Option<UtcMillis>,
}

const P_INCIDENTS: &str = "SELECT id::text, uid, kind, level, opened_at, closed_at FROM hune_alert_incidents
 WHERE uid = $1 AND opened_at < $3 AND (closed_at IS NULL OR closed_at >= $2)
 ORDER BY opened_at DESC, id DESC LIMIT $4";
const P_SILENCES: &str =
    "SELECT id::text, uid, folder_id, series_key, starts_at, ends_at, note, created_by, created_at,
       cancelled_at, cancelled_by FROM hune_alert_silences
 WHERE (uid = $1 OR folder_id = $5) AND starts_at < $3 AND starts_at <= $6
   AND LEAST(ends_at, COALESCE(cancelled_at, ends_at)) >= $2
 ORDER BY starts_at DESC, id DESC LIMIT $4";
const P_TOGGLES: &str = "SELECT kind, saved_at FROM hune_alert_versions
 WHERE uid = $1 AND kind IN ('enable', 'disable') ORDER BY version";
const P_OLDEST_RUN: &str = "SELECT min(run_at) FROM hune_alert_run_log WHERE uid = $1";

impl PgStore {
    /// The series of the range of one alert, with their rank (30.14 rules 3 and 4), and what the read examined.
    pub async fn alert_value_ranks(&self, uid: &str, b: &Buckets) -> Result<(Vec<SeriesRank>, Examined), StoreError> {
        let uids = vec![uid.to_owned()];
        let rank_sql = with_rows(V_RANK);
        let examined_sql = with_rows(V_EXAMINED);
        let (from, to) = (ts(b.from), ts(b.to));
        {
            let mut obj = self.conn().await?;
            let tx = begin_read(&mut obj).await?;
            let tx = &tx;
            let mut ranks = Vec::new();
            for row in q(tx, &rank_sql, &[&uids, &from, &to, &b.max_rows]).await? {
                ranks.push(SeriesRank { key: col(&row, 0)?, top: col(&row, 1)?, newest_value: col(&row, 2)? });
            }
            let examined = examined_of(&q(tx, &examined_sql, &[&uids, &from, &to, &b.max_rows]).await?)?;
            Ok((ranks, examined))
        }
    }

    /// The kept point of each bucket of the series `keys` of one alert (30.14 rule 2), in time order for each key.
    pub async fn alert_value_points(
        &self,
        uid: &str,
        b: &Buckets,
        keys: &[String],
    ) -> Result<HashMap<String, Vec<Point>>, StoreError> {
        let uids = vec![uid.to_owned()];
        let sql = with_rows(V_POINTS);
        let (from, to) = (ts(b.from), ts(b.to));
        let start = b.from.as_millis();
        {
            let mut obj = self.conn().await?;
            let tx = begin_read(&mut obj).await?;
            let tx = &tx;
            let mut out: HashMap<String, Vec<Point>> = HashMap::new();
            for row in q(tx, &sql, &[&uids, &from, &to, &b.max_rows, &start, &b.width_ms, &keys]).await? {
                let key: String = col(&row, 0)?;
                out.entry(key).or_default().push(Point {
                    at: time(&row, 1)?,
                    value: col(&row, 2)?,
                    level: col(&row, 3)?,
                });
            }
            for points in out.values_mut() {
                points.sort_by_key(|p| p.at);
            }
            Ok(out)
        }
    }

    /// The kept point of each alert and bucket of a merged chart (30.14), and what the read examined. `alerts` gives
    /// each uid with the first level of its Threshold, or `None` for an alert with no valid document.
    pub async fn alert_folder_points(
        &self,
        alerts: &[(String, Option<FirstLevel>)],
        b: &Buckets,
    ) -> Result<(HashMap<String, Vec<Point>>, Examined), StoreError> {
        let uids: Vec<String> = alerts.iter().map(|(u, _)| u.clone()).collect();
        let ops: Vec<Option<String>> = alerts.iter().map(|(_, l)| l.as_ref().map(|l| l.is.clone())).collect();
        let x0: Vec<f64> = alerts.iter().map(|(_, l)| l.as_ref().map_or(0.0, |l| l.x0)).collect();
        let x1: Vec<f64> = alerts.iter().map(|(_, l)| l.as_ref().map_or(0.0, |l| l.x1)).collect();
        let sql = with_rows(V_FOLDER);
        let examined_sql = with_rows(V_EXAMINED);
        let (from, to) = (ts(b.from), ts(b.to));
        let start = b.from.as_millis();
        {
            let mut obj = self.conn().await?;
            let tx = begin_read(&mut obj).await?;
            let tx = &tx;
            let mut out: HashMap<String, Vec<Point>> = HashMap::new();
            for row in q(tx, &sql, &[&uids, &from, &to, &b.max_rows, &start, &b.width_ms, &ops, &x0, &x1]).await? {
                let uid: String = col(&row, 0)?;
                out.entry(uid).or_default().push(Point {
                    at: time(&row, 1)?,
                    value: col(&row, 2)?,
                    level: col(&row, 3)?,
                });
            }
            for points in out.values_mut() {
                points.sort_by_key(|p| p.at);
            }
            let examined = examined_of(&q(tx, &examined_sql, &[&uids, &from, &to, &b.max_rows]).await?)?;
            Ok((out, examined))
        }
    }

    /// The buckets of the run log of one alert (30.14), and what the read examined. `slow_ms` is the half of
    /// `alerting.max_evaluation_time`.
    pub async fn alert_run_buckets(
        &self,
        uid: &str,
        b: &Buckets,
        slow_ms: i32,
    ) -> Result<(Vec<RunBucket>, Examined), StoreError> {
        let (from, to) = (ts(b.from), ts(b.to));
        let start = b.from.as_millis();
        {
            let mut obj = self.conn().await?;
            let tx = begin_read(&mut obj).await?;
            let tx = &tx;
            let mut buckets = Vec::new();
            for row in q(tx, V_RUNS, &[&uid, &from, &to, &b.max_rows, &start, &b.width_ms, &slow_ms]).await? {
                buckets.push(RunBucket {
                    index: col(&row, 0)?,
                    count: col(&row, 1)?,
                    first: time(&row, 2)?,
                    last: time(&row, 3)?,
                    max_ms: i64::from(col::<i32>(&row, 4)?),
                    median_ms: i64::from(col::<i32>(&row, 5)?),
                    failed: col(&row, 6)?,
                    failed_code: col(&row, 7)?,
                    slow: col(&row, 8)?,
                });
            }
            let examined = examined_of(&q(tx, V_RUNS_EXAMINED, &[&uid, &from, &to, &b.max_rows]).await?)?;
            Ok((buckets, examined))
        }
    }

    /// The rows of the spans of one alert in its current folder (30.14). `max` bounds the incidents and the
    /// silences: the read takes one more of each, so the caller can tell that more exist.
    pub async fn alert_span_rows(
        &self,
        uid: &str,
        folder: &str,
        from: UtcMillis,
        to: UtcMillis,
        now: UtcMillis,
        max: i64,
    ) -> Result<SpanRows, StoreError> {
        let (f, t, n) = (ts(from), ts(to), ts(now));
        let limit = max.saturating_add(1);
        {
            let mut obj = self.conn().await?;
            let tx = begin_read(&mut obj).await?;
            let tx = &tx;
            let incidents = q(tx, P_INCIDENTS, &[&uid, &f, &t, &limit])
                .await?
                .iter()
                .map(incident_row)
                .collect::<Result<_, _>>()?;
            let silences = q(tx, P_SILENCES, &[&uid, &f, &t, &limit, &folder, &n])
                .await?
                .iter()
                .map(silence_row)
                .collect::<Result<_, _>>()?;
            let mut toggles = Vec::new();
            for row in q(tx, P_TOGGLES, &[&uid]).await? {
                toggles.push((col::<String>(&row, 0)?, time(&row, 1)?));
            }
            let oldest_run = match q(tx, P_OLDEST_RUN, &[&uid]).await?.first() {
                Some(r) => opt_time(r, 0)?,
                None => None,
            };
            Ok(SpanRows { incidents, silences, toggles, oldest_run })
        }
    }
}

fn examined_of(rows: &[Row]) -> Result<Examined, StoreError> {
    let Some(row) = rows.first() else { return Ok(Examined::default()) };
    let truncated: bool = col(row, 0)?;
    Ok(Examined { truncated, read_from: if truncated { opt_time(row, 1)? } else { None } })
}

// ------------------------------------------------------------------ channels (30.17)

/// The last send of one channel (28.9 rule 10) and the count of its failures in a row (30.17).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelLast {
    pub channel: String,
    /// The newest `sent` or `failed` row.
    pub last: Option<OutboxRead>,
    /// The statuses of the newest `sent` and `failed` rows, the newest first, at most the bound.
    pub recent: Vec<RowStatus>,
}

/// One send of a channel: an outbox row that ended, with the uid of the alert of its incident (30.17).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendRow {
    pub uid: String,
    pub row: OutboxRead,
}

const C_LAST: &str = "SELECT c.name, {C},
       ARRAY(SELECT s.status FROM hune_alert_outbox s WHERE s.channel = c.name AND s.status IN ('sent', 'failed')
              ORDER BY s.finished_at DESC, s.id DESC LIMIT $2)
  FROM unnest($1::text[]) AS c(name)
  LEFT JOIN LATERAL (SELECT * FROM hune_alert_outbox x WHERE x.channel = c.name AND x.status IN ('sent', 'failed')
                     ORDER BY x.finished_at DESC, x.id DESC LIMIT 1) o ON true";
const C_SENDS: &str = "SELECT i.uid, {C} FROM (
  SELECT * FROM hune_alert_outbox WHERE channel = $1 AND status <> 'pending'
   ORDER BY finished_at DESC, id DESC LIMIT $2) o
  JOIN hune_alert_incidents i ON i.id = o.incident_id
 WHERE ($3 = false OR o.status = 'failed')
 ORDER BY o.finished_at DESC, o.id DESC LIMIT $4";

impl PgStore {
    /// The last send and the recent statuses of each channel (30.17). `max` bounds the recent statuses.
    pub async fn alert_channel_last(&self, names: &[String], max: i64) -> Result<Vec<ChannelLast>, StoreError> {
        // The columns of the row start at 1: column 0 is the name. A channel with no send has a null id.
        let sql = C_LAST.replace("{C}", OUTBOX_COLUMNS);
        {
            let mut obj = self.conn().await?;
            let tx = begin_read(&mut obj).await?;
            let tx = &tx;
            let mut out = Vec::new();
            for row in q(tx, &sql, &[&names, &max]).await? {
                let channel: String = col(&row, 0)?;
                let id: Option<String> = col(&row, 1)?;
                let last = match id {
                    Some(_) => Some(outbox_read_at(&row, 1)?),
                    None => None,
                };
                let recent =
                    col::<Vec<String>>(&row, 22)?.iter().map(|t| row_status(t, 22)).collect::<Result<Vec<_>, _>>()?;
                out.push(ChannelLast { channel, last, recent });
            }
            Ok(out)
        }
    }

    /// The last sends of one channel: its rows that ended, the newest end first, then the id (30.17, 28.9 rule 10).
    /// The read examines at most `max_examined` rows, and gives at most `limit` rows.
    pub async fn alert_channel_sends(
        &self,
        channel: &str,
        failed_only: bool,
        limit: i64,
        max_examined: i64,
    ) -> Result<Vec<SendRow>, StoreError> {
        let sql = C_SENDS.replace("{C}", OUTBOX_COLUMNS);
        {
            let mut obj = self.conn().await?;
            let tx = begin_read(&mut obj).await?;
            let tx = &tx;
            let mut out = Vec::new();
            for row in q(tx, &sql, &[&channel, &max_examined, &failed_only, &limit]).await? {
                out.push(SendRow { uid: col(&row, 0)?, row: outbox_read_at(&row, 1)? });
            }
            Ok(out)
        }
    }
}

/// Reads the columns of `OUTBOX_COLUMNS` from the column `at` of a row.
fn outbox_read_at(row: &Row, at: usize) -> Result<OutboxRead, StoreError> {
    let c = |i: usize| at + i;
    Ok(OutboxRead {
        id: col(row, c(0))?,
        incident: col(row, c(1))?,
        channel: col(row, c(2))?,
        seq: i64::from(col::<i32>(row, c(3))?),
        kind: col(row, c(4))?,
        step: i64::from(col::<i32>(row, c(5))?),
        level: col(row, c(6))?,
        word: col(row, c(7))?,
        status: row_status(&col::<String>(row, c(8))?, c(8))?,
        created_at: time(row, c(9))?,
        due_at: time(row, c(10))?,
        attempts: small(row, c(11))?,
        first_attempt_at: opt_time(row, c(12))?,
        last_attempt_at: opt_time(row, c(13))?,
        last_status: opt_small(row, c(14))?,
        remote_code: col(row, c(15))?,
        final_failure: col(row, c(16))?,
        targets: col::<Option<i32>>(row, c(17))?.map(i64::from),
        detail: col(row, c(18))?,
        body: col(row, c(19))?,
        finished_at: opt_time(row, c(20))?,
    })
}

// ------------------------------------------------------------------ the Discord channel of the page (28.7, 30.17)

/// The Discord channel that a person chose in the page for one channel of the configuration (28.7). The table is
/// `hune_alert_channel_targets`, with one row for each channel name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelTarget {
    /// The name of the channel of the configuration.
    pub channel: String,
    /// The id of the Discord channel: 1 to 20 digits.
    pub target_id: String,
    /// The label of the choice at the time of the write: `<guild> › #<channel>`.
    pub target_label: String,
    /// The subject that made the choice.
    pub changed_by: String,
    /// The time of the choice.
    pub changed_at: UtcMillis,
}

const T_ONE: &str = "SELECT channel, target_id, target_label, changed_by, changed_at
  FROM hune_alert_channel_targets WHERE channel = $1";
const T_MANY: &str = "SELECT channel, target_id, target_label, changed_by, changed_at
  FROM hune_alert_channel_targets WHERE channel = ANY($1) ORDER BY channel";
const T_UPSERT: &str =
    "INSERT INTO hune_alert_channel_targets (channel, target_id, target_label, changed_by, changed_at)
VALUES ($1, $2, $3, $4, $5)
ON CONFLICT (channel) DO UPDATE SET target_id = EXCLUDED.target_id, target_label = EXCLUDED.target_label,
       changed_by = EXCLUDED.changed_by, changed_at = EXCLUDED.changed_at
RETURNING channel, target_id, target_label, changed_by, changed_at";

fn target_row(row: &Row) -> Result<ChannelTarget, StoreError> {
    Ok(ChannelTarget {
        channel: col(row, 0)?,
        target_id: col(row, 1)?,
        target_label: col(row, 2)?,
        changed_by: col(row, 3)?,
        changed_at: time(row, 4)?,
    })
}

impl PgStore {
    /// The choice of one channel, or `None` when no person chose a Discord channel (28.7 rule 10). The dispatcher and
    /// the test send read it with one indexed read, at each attempt.
    pub async fn alert_channel_target(&self, channel: &str) -> Result<Option<ChannelTarget>, StoreError> {
        let obj = self.conn().await?;
        let st = obj.prepare_cached(T_ONE).await.map_err(|e| db(&e))?;
        let rows = obj.query(&st, &[&channel]).await.map_err(|e| db(&e))?;
        rows.first().map(target_row).transpose()
    }

    /// The choices of the channels `names`, in byte order of the channel name. A channel with no choice gives no row.
    pub async fn alert_channel_targets(&self, names: &[String]) -> Result<Vec<ChannelTarget>, StoreError> {
        let obj = self.conn().await?;
        let st = obj.prepare_cached(T_MANY).await.map_err(|e| db(&e))?;
        let rows = obj.query(&st, &[&names]).await.map_err(|e| db(&e))?;
        rows.iter().map(target_row).collect()
    }

    /// Writes the choice of one channel: an insert, or a replace of the row (30.17). The last write wins. The write
    /// is one statement, so two writes at one time leave one complete row.
    pub async fn alert_channel_target_set(&self, new: &ChannelTarget) -> Result<ChannelTarget, StoreError> {
        let obj = self.conn().await?;
        let st = obj.prepare_cached(T_UPSERT).await.map_err(|e| db(&e))?;
        let params: [&(dyn tokio_postgres::types::ToSql + Sync); 5] =
            [&new.channel, &new.target_id, &new.target_label, &new.changed_by, &ts(new.changed_at)];
        let rows = obj.query(&st, &params).await.map_err(|e| db(&e))?;
        let row = rows.first().ok_or_else(|| StoreError::Unavailable("the upsert gave no row".to_owned()))?;
        target_row(row)
    }
}
