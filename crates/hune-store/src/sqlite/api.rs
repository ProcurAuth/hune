// SPDX-License-Identifier: MIT OR Apache-2.0
//! The statements of the routes (section 30) on a reader connection (one snapshot for each answer) or on the writer (the
//! three writes of the routes). Each function has the meaning of the method `alert_*` with the same name of `PgStore`,
//! with the same arguments and the same result. The dialect differs: a time is a microsecond integer, an id is text,
//! a list is read with `json_each`, and the aggregates that SQLite has not (`percentile_disc`, `array_agg`,
//! `DISTINCT ON`) are window functions.

use std::collections::HashMap;

use hune_core::alert::state::RowStatus;
use hune_core::document::TextEnum;
use hune_core::time::UtcMillis;
use rusqlite::types::Value;
use rusqlite::{Connection, Row, ToSql};

use super::codec::{flag, get, json_list, opt_time, query_all, small, time, us};
use super::error::Fail;
use crate::state::types::{
    Buckets, ChannelLast, ChannelTarget, Examined, FirstLevel, IncidentDetail, IncidentOrder, IncidentQuery,
    IncidentRow, KeyValue, LeaderFacts, ListedMembers, MemberRow, NewSilence, OpenIncidentRows, OpenedRow, OutboxRead,
    Point, RunBucket, RunSummary, SendRow, SeriesCounts, SeriesRank, SilenceCreated, SilenceQuery, SilenceRow,
    SilenceScope, SpanRows, StatusRows, TransitionRow,
};

type R<T> = Result<T, Fail>;

/// The rank of a level in SQL: 3 for `critical`, 2 for `warning`, 1 for `info` and 0 for no level.
const LEVEL_RANK: &str = "CASE level WHEN 'critical' THEN 3 WHEN 'warning' THEN 2 WHEN 'info' THEN 1 ELSE 0 END";

fn row_status(text: &str, i: usize) -> R<RowStatus> {
    RowStatus::parse(text).ok_or_else(|| Fail::Decode(format!("column {i}: not a row status")))
}

// ------------------------------------------------------------------ the leader (30.4, member `alerting`)

/// `LeaderFacts` of 30.4: this process holds the lock of the file, so `locked` is `true`.
pub(super) fn leader(c: &Connection) -> R<LeaderFacts> {
    let newest = query_all(c, "SELECT max(run_at) FROM hune_alert_run_log", &[], |r| opt_time(r, 0))?.pop().flatten();
    Ok(LeaderFacts { locked: true, newest_run: newest })
}

// ------------------------------------------------------------------ the status of the alerts (30.4)

const A_RUNS: &str = "SELECT uid, last_run_at, duration_ms, class, code, ref, reason, failing_since, items, in_breach,
       firing, worst_key, worst_value, worst_level, next_run_at
  FROM hune_alert_runs WHERE uid IN (SELECT value FROM json_each(?1))";
const A_SERIES: &str = "SELECT uid, series_key, last_value, level FROM (
  SELECT uid, series_key, last_value, level,
         row_number() OVER (PARTITION BY uid ORDER BY CASE level WHEN 'critical' THEN 3 WHEN 'warning' THEN 2 ELSE 1 END DESC,
                                                      series_key) AS n
    FROM hune_alert_series
   WHERE uid IN (SELECT value FROM json_each(?1)) AND kind = 'firing' AND state IN ('breach', 'firing')) s
 WHERE n <= ?2 ORDER BY uid, n";
const A_COUNTS: &str = "SELECT uid, min(breach_since) FILTER (WHERE state = 'breach'),
       count(*) FILTER (WHERE state = 'firing'), count(*) FILTER (WHERE state = 'clearing'),
       max(clear_since) FILTER (WHERE state = 'clearing')
  FROM hune_alert_series WHERE uid IN (SELECT value FROM json_each(?1)) AND kind = 'firing' GROUP BY uid";
const A_OPEN: &str = "SELECT id, uid, kind, level, opened_at FROM hune_alert_incidents
 WHERE open_key IN (SELECT value FROM json_each(?1)) ORDER BY uid, kind DESC";
const A_MEMBERS: &str = "SELECT incident_id, series_key, last_value, level, last_reason, total FROM (
  SELECT incident_id, series_key, last_value, level, last_reason,
         row_number() OVER (PARTITION BY incident_id
                            ORDER BY CASE level WHEN 'critical' THEN 3 WHEN 'warning' THEN 2 ELSE 1 END DESC,
                                     series_key) AS n,
         count(*) OVER (PARTITION BY incident_id) AS total
    FROM hune_alert_members WHERE incident_id IN (SELECT value FROM json_each(?1)) AND left_at IS NULL) m
 WHERE n <= ?2 ORDER BY incident_id, n";
const A_OPENED: &str = "SELECT incident_id, channel, step, due_at, status, detail FROM hune_alert_outbox
 WHERE incident_id IN (SELECT value FROM json_each(?1)) AND kind = 'opened' ORDER BY incident_id, step, channel";
const A_SILENCES_NOW: &str = "SELECT id, uid, folder_id, series_key, starts_at, ends_at, note, created_by, created_at,
       cancelled_at, cancelled_by
  FROM hune_alert_silences
 WHERE (uid IN (SELECT value FROM json_each(?1)) OR folder_id IN (SELECT value FROM json_each(?2)))
   AND cancelled_at IS NULL AND ends_at > ?3
 ORDER BY ends_at, id";
const A_CLOSED: &str = "SELECT uid, max(closed_at) FROM hune_alert_incidents
 WHERE uid IN (SELECT value FROM json_each(?1)) AND closed_at IS NOT NULL GROUP BY uid";
const A_OUTSIDE: &str = "SELECT count(*) FROM hune_alert_members
 WHERE incident_id = ?1 AND left_at IS NULL AND series_key NOT IN (SELECT value FROM json_each(?2))";

fn silence_row(row: &Row<'_>) -> R<SilenceRow> {
    Ok(SilenceRow {
        id: get(row, 0)?,
        uid: get(row, 1)?,
        folder: get(row, 2)?,
        series: get(row, 3)?,
        starts_at: time(row, 4)?,
        ends_at: time(row, 5)?,
        note: get(row, 6)?,
        created_by: get(row, 7)?,
        created_at: time(row, 8)?,
        cancelled_at: opt_time(row, 9)?,
        cancelled_by: get(row, 10)?,
    })
}

const SILENCE_COLUMNS: &str =
    "id, uid, folder_id, series_key, starts_at, ends_at, note, created_by, created_at, cancelled_at, cancelled_by";

/// Reads the state rows of the alerts `uids` in one snapshot (30.4). The field `toggles` stays empty: a volume keeps
/// the versions of an alert in its history, and `OpenStore` fills the field from it.
pub(super) fn status_rows(
    c: &Connection,
    uids: &[String],
    folders: &[String],
    now: UtcMillis,
    max_series: i64,
) -> R<StatusRows> {
    let mut out = StatusRows::default();
    if uids.is_empty() {
        return Ok(out);
    }
    let list = json_list(uids);
    for (uid, run) in query_all(c, A_RUNS, &[&list], |row| {
        Ok((
            get::<String>(row, 0)?,
            RunSummary {
                last_run_at: time(row, 1)?,
                duration_ms: get(row, 2)?,
                class: get(row, 3)?,
                code: get(row, 4)?,
                fault_ref: get(row, 5)?,
                reason: get(row, 6)?,
                failing_since: opt_time(row, 7)?,
                items: get(row, 8)?,
                in_breach: get(row, 9)?,
                firing: get(row, 10)?,
                worst_key: get(row, 11)?,
                worst_value: get(row, 12)?,
                worst_level: get(row, 13)?,
                next_run_at: time(row, 14)?,
            },
        ))
    })? {
        out.runs.insert(uid, run);
    }
    for (uid, kv) in query_all(c, A_SERIES, &[&list, &max_series], |row| {
        Ok((get::<String>(row, 0)?, KeyValue { key: get(row, 1)?, value: get(row, 2)?, level: get(row, 3)? }))
    })? {
        out.series.entry(uid).or_default().push(kv);
    }
    for (uid, counts) in query_all(c, A_COUNTS, &[&list], |row| {
        Ok((
            get::<String>(row, 0)?,
            SeriesCounts {
                breach_since: opt_time(row, 1)?,
                firing: get(row, 2)?,
                clearing: get(row, 3)?,
                clear_since: opt_time(row, 4)?,
            },
        ))
    })? {
        out.counts.insert(uid, counts);
    }
    let keys: Vec<String> = uids.iter().flat_map(|u| [format!("{u}|firing"), format!("{u}|error")]).collect();
    let mut open: Vec<OpenIncidentRows> = query_all(c, A_OPEN, &[&json_list(&keys)], |row| {
        Ok(OpenIncidentRows {
            id: get(row, 0)?,
            uid: get(row, 1)?,
            kind: get(row, 2)?,
            level: get(row, 3)?,
            opened_at: time(row, 4)?,
            members_open: 0,
            members: Vec::new(),
            run_reason: None,
            opened: Vec::new(),
        })
    })?;
    let ids: Vec<String> = open.iter().map(|i| i.id.clone()).collect();
    if !ids.is_empty() {
        let idl = json_list(&ids);
        for row in query_all(c, A_MEMBERS, &[&idl, &max_series], |row| {
            Ok((
                get::<String>(row, 0)?,
                KeyValue { key: get(row, 1)?, value: get(row, 2)?, level: get(row, 3)? },
                get::<Option<String>>(row, 4)?,
                get::<i64>(row, 5)?,
            ))
        })? {
            let (id, kv, reason, total) = row;
            let Some(inc) = open.iter_mut().find(|i| i.id == id) else { continue };
            if kv.key == "run" {
                inc.run_reason = reason;
            }
            inc.members_open = total;
            inc.members.push(kv);
        }
        for (id, o) in query_all(c, A_OPENED, &[&idl], |row| {
            Ok((
                get::<String>(row, 0)?,
                OpenedRow {
                    channel: get(row, 1)?,
                    step: get(row, 2)?,
                    due_at: time(row, 3)?,
                    status: get(row, 4)?,
                    detail: get(row, 5)?,
                },
            ))
        })? {
            if let Some(inc) = open.iter_mut().find(|i| i.id == id) {
                inc.opened.push(o);
            }
        }
    }
    for inc in open {
        out.incidents.entry(inc.uid.clone()).or_default().push(inc);
    }
    for s in query_all(c, A_SILENCES_NOW, &[&list, &json_list(folders), &us(now)], silence_row)? {
        out.silences.push(s);
    }
    for (uid, at) in query_all(c, A_CLOSED, &[&list], |row| Ok((get::<String>(row, 0)?, time(row, 1)?)))? {
        out.last_closed.insert(uid, at);
    }
    Ok(out)
}

/// The count of the members of an incident that did not leave and whose key is not in `keys`.
pub(super) fn members_outside(c: &Connection, incident: &str, keys: &[String]) -> R<i64> {
    Ok(query_all(c, A_OUTSIDE, &[&incident, &json_list(keys)], |r| get::<i64>(r, 0))?.pop().unwrap_or(0))
}

// ------------------------------------------------------------------ incidents (30.15)

const I_FILTER: &str = "(?1 IS NULL OR uid = ?1) AND (?2 IS NULL OR uid IN (SELECT value FROM json_each(?2)))
   AND (?3 IS NULL OR kind = ?3) AND (?4 IS NULL OR (open_key IS NOT NULL) = ?4)
   AND (?5 IS NULL OR (opened_at < ?6 AND COALESCE(closed_at, ?7) >= ?5))";
const I_PAGE_OPENED: &str = "SELECT id, uid, kind, level, opened_at, closed_at FROM hune_alert_incidents
 WHERE {F} AND (?8 IS NULL OR (opened_at, id) < (?8, ?9))
 ORDER BY opened_at DESC, id DESC LIMIT ?11 OFFSET ?10";
const I_PAGE_CLOSED: &str = "SELECT id, uid, kind, level, opened_at, closed_at FROM hune_alert_incidents
 WHERE {F} AND closed_at IS NOT NULL AND (?8 IS NULL OR (closed_at, id) < (?8, ?9))
 ORDER BY closed_at DESC, id DESC LIMIT ?11 OFFSET ?10";
const I_ONE: &str = "SELECT id, uid, kind, level, opened_at, closed_at FROM hune_alert_incidents WHERE id = ?1";
const I_LISTED: &str = "SELECT incident_id, series_key, last_reason, total FROM (
  SELECT incident_id, series_key, last_reason,
         row_number() OVER (PARTITION BY incident_id ORDER BY (left_at IS NULL) DESC, series_key) AS n,
         count(*) OVER (PARTITION BY incident_id) AS total
    FROM hune_alert_members WHERE incident_id IN (SELECT value FROM json_each(?1))) m
 WHERE n <= ?2 OR series_key = 'run' ORDER BY incident_id, n";

fn incident_row(row: &Row<'_>) -> R<IncidentRow> {
    Ok(IncidentRow {
        id: get(row, 0)?,
        uid: get(row, 1)?,
        kind: get(row, 2)?,
        level: get(row, 3)?,
        opened_at: time(row, 4)?,
        closed_at: opt_time(row, 5)?,
    })
}

/// The columns of an outbox row of the routes, with the alias `o`.
const OUTBOX_COLUMNS: &str = "o.id, o.incident_id, o.channel, o.seq, o.kind, o.step, o.level, o.word, o.status,
       o.created_at, o.due_at, o.attempts, o.first_attempt_at, o.last_attempt_at, o.last_status, o.remote_code,
       o.final_failure, o.targets, o.detail, o.body, o.finished_at";

fn outbox_read(row: &Row<'_>) -> R<OutboxRead> {
    Ok(OutboxRead {
        id: get(row, 0)?,
        incident: get(row, 1)?,
        channel: get(row, 2)?,
        seq: get(row, 3)?,
        kind: get(row, 4)?,
        step: get(row, 5)?,
        level: get(row, 6)?,
        word: get(row, 7)?,
        status: row_status(&get::<String>(row, 8)?, 8)?,
        created_at: time(row, 9)?,
        due_at: time(row, 10)?,
        attempts: small(row, 11)?,
        first_attempt_at: opt_time(row, 12)?,
        last_attempt_at: opt_time(row, 13)?,
        last_status: get::<Option<i64>>(row, 14)?
            .map(|n| u16::try_from(n).map_err(|_| Fail::Decode("column 14: out of range".to_owned())))
            .transpose()?,
        remote_code: get(row, 15)?,
        final_failure: flag(row, 16)?,
        targets: get(row, 17)?,
        detail: get(row, 18)?,
        body: get(row, 19)?,
        finished_at: opt_time(row, 20)?,
    })
}

/// Reads one page of incident rows from the position of `query`, at most `query.limit` rows (30.13, 30.15).
pub(super) fn incident_rows(c: &Connection, query: &IncidentQuery) -> R<Vec<IncidentRow>> {
    let sql = match query.order {
        IncidentOrder::Opened => I_PAGE_OPENED.replace("{F}", I_FILTER),
        IncidentOrder::Closed => I_PAGE_CLOSED.replace("{F}", I_FILTER),
    };
    let (from, to) = match query.range {
        Some((f, t)) => (Some(us(f)), Some(us(t))),
        None => (None, None),
    };
    let uids = query.uids.as_ref().map(|u| json_list(u));
    let after_t = query.after.as_ref().map(|(t, _)| us(*t));
    let after_id = query.after.as_ref().map(|(_, id)| id.clone());
    let open = query.open.map(i64::from);
    query_all(
        c,
        &sql,
        &[
            &query.uid,
            &uids,
            &query.kind,
            &open,
            &from,
            &to,
            &us(query.now),
            &after_t,
            &after_id,
            &query.skip,
            &query.limit,
        ],
        incident_row,
    )
}

/// Reads one incident row by its id, or `None` (27.13 rule 4).
pub(super) fn incident(c: &Connection, id: &str) -> R<Option<IncidentRow>> {
    Ok(query_all(c, I_ONE, &[&id], incident_row)?.pop())
}

/// The member keys of the items of a page of incidents (30.15).
pub(super) fn listed_members(c: &Connection, ids: &[String], max: i64) -> R<HashMap<String, ListedMembers>> {
    let mut out: HashMap<String, ListedMembers> = HashMap::new();
    if ids.is_empty() {
        return Ok(out);
    }
    let rows = query_all(c, I_LISTED, &[&json_list(ids), &max], |row| {
        Ok((get::<String>(row, 0)?, get::<String>(row, 1)?, get::<Option<String>>(row, 2)?, get::<i64>(row, 3)?))
    })?;
    for (id, key, reason, total) in rows {
        let entry = out.entry(id).or_default();
        entry.total = total;
        if key == "run" {
            entry.run_reason = reason;
        }
        if entry.keys.len() < usize::try_from(max).unwrap_or(0) {
            entry.keys.push(key);
        }
    }
    Ok(out)
}

const D_MEMBERS: &str = "SELECT series_key, level, last_value, joined_at, left_at, leave_reason, last_reason
  FROM hune_alert_members WHERE incident_id = ?1
 ORDER BY (left_at IS NULL) DESC,
          CASE WHEN left_at IS NULL THEN CASE level WHEN 'critical' THEN 3 WHEN 'warning' THEN 2 ELSE 1 END END DESC,
          left_at DESC, series_key
 LIMIT ?2";
const D_MEMBER_COUNT: &str = "SELECT count(*), (SELECT last_reason FROM hune_alert_members
   WHERE incident_id = ?1 AND series_key = 'run')
  FROM hune_alert_members WHERE incident_id = ?1";
const D_KINDS: &str = "('incident_open', 'incident_close', 'join', 'leave', 'level_rise', 'level_fall')";
const D_TRANSITIONS: &str = "SELECT happened_at, kind, series_key, detail FROM (
  SELECT happened_at, kind, series_key, detail, id FROM hune_alert_transitions
   WHERE incident_id = ?1 AND kind IN {K} ORDER BY happened_at DESC, id DESC LIMIT ?2) t
 ORDER BY happened_at, id";
const D_TRANSITION_COUNT: &str = "SELECT count(*) FROM hune_alert_transitions WHERE incident_id = ?1 AND kind IN {K}";
const D_MESSAGES: &str = "SELECT {C} FROM (
  SELECT * FROM hune_alert_outbox WHERE incident_id = ?1
   ORDER BY created_at DESC, channel DESC, seq DESC LIMIT ?2) o
 ORDER BY o.created_at, o.channel, o.seq";
const D_MESSAGE_COUNT: &str = "SELECT count(*) FROM hune_alert_outbox WHERE incident_id = ?1";

/// Reads the members, the transitions and the messages of one incident (30.15), each with its bound.
pub(super) fn incident_detail(
    c: &Connection,
    id: &str,
    max_members: i64,
    max_transitions: i64,
    max_messages: i64,
) -> R<IncidentDetail> {
    let members = query_all(c, D_MEMBERS, &[&id, &max_members], |row| {
        Ok(MemberRow {
            key: get(row, 0)?,
            level: get(row, 1)?,
            value: get(row, 2)?,
            joined_at: time(row, 3)?,
            left_at: opt_time(row, 4)?,
            leave_reason: get(row, 5)?,
        })
    })?;
    let (members_total, run_reason) =
        query_all(c, D_MEMBER_COUNT, &[&id], |row| Ok((get::<i64>(row, 0)?, get::<Option<String>>(row, 1)?)))?
            .pop()
            .unwrap_or((0, None));
    let transitions_sql = D_TRANSITIONS.replace("{K}", D_KINDS);
    let transitions = query_all(c, &transitions_sql, &[&id, &max_transitions], |row| {
        Ok(TransitionRow { at: time(row, 0)?, kind: get(row, 1)?, key: get(row, 2)?, detail: get(row, 3)? })
    })?;
    let transitions_total =
        query_all(c, &D_TRANSITION_COUNT.replace("{K}", D_KINDS), &[&id], |r| get::<i64>(r, 0))?.pop().unwrap_or(0);
    let messages = query_all(c, &D_MESSAGES.replace("{C}", OUTBOX_COLUMNS), &[&id, &max_messages], outbox_read)?;
    let messages_total = query_all(c, D_MESSAGE_COUNT, &[&id], |r| get::<i64>(r, 0))?.pop().unwrap_or(0);
    Ok(IncidentDetail { members_total, members, transitions_total, transitions, messages_total, messages, run_reason })
}

// ------------------------------------------------------------------ silences (30.16)

const S_COUNTS: &str = "SELECT count(*) FILTER (WHERE cancelled_at IS NULL AND ends_at > ?3),
       count(*) FILTER (WHERE created_at > ?4)
  FROM hune_alert_silences WHERE (?1 IS NOT NULL AND uid = ?1) OR (?2 IS NOT NULL AND folder_id = ?2)";
const S_INSERT: &str = "INSERT INTO hune_alert_silences (id, uid, folder_id, series_key, starts_at, ends_at, note,
       created_by, created_at)
VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)";
const S_CANCEL: &str = "UPDATE hune_alert_silences SET cancelled_at = ?2, cancelled_by = ?3
 WHERE id = ?1 AND cancelled_at IS NULL AND ends_at > ?2
RETURNING {S}";
const S_PAGE: &str = "SELECT {S} FROM hune_alert_silences
 WHERE (?1 IS NULL OR uid = ?1 OR (?2 IS NOT NULL AND folder_id = ?2))
   AND (?3 IS NULL OR folder_id = ?3)
   AND (?4 IS NULL
        OR (?4 = 'pending' AND cancelled_at IS NULL AND starts_at > ?5)
        OR (?4 = 'active' AND cancelled_at IS NULL AND starts_at <= ?5 AND ends_at > ?5)
        OR (?4 = 'ended' AND (cancelled_at IS NOT NULL OR ends_at <= ?5)))
   AND (?6 IS NULL OR (ends_at, id) < (?6, ?7))
 ORDER BY ends_at DESC, id DESC LIMIT ?9 OFFSET ?8";

/// Creates a silence in the transaction of the caller (`BEGIN IMMEDIATE`): the counts of `too_many`, then the row
/// (30.16). The one writer connection is the lock of the scope: two creates run one after the other, so the two
/// bounds are hard bounds. The caller holds the gate of the writer.
pub(super) fn silence_create(
    c: &Connection,
    new: &NewSilence,
    max_active: i64,
    max_per_hour: i64,
) -> R<SilenceCreated> {
    let (uid, folder, series) = match &new.scope {
        SilenceScope::Alert { uid, series } => (Some(uid.clone()), None, series.clone()),
        SilenceScope::Folder(f) => (None, Some(f.clone()), None),
    };
    let now = us(new.created_at);
    let hour_ago = us(UtcMillis::from_millis(new.created_at.as_millis().saturating_sub(3_600_000)));
    c.execute_batch("BEGIN IMMEDIATE")?;
    let work = (|| -> R<SilenceCreated> {
        let (active, recent) =
            query_all(c, S_COUNTS, &[&uid, &folder, &now, &hour_ago], |r| Ok((get::<i64>(r, 0)?, get::<i64>(r, 1)?)))?
                .pop()
                .unwrap_or((0, 0));
        if active >= max_active || recent >= max_per_hour {
            return Ok(SilenceCreated::TooMany);
        }
        super::codec::execute(
            c,
            S_INSERT,
            &[&new.id, &uid, &folder, &series, &us(new.starts_at), &us(new.ends_at), &new.note, &new.created_by, &now],
        )?;
        let written = query_all(
            c,
            &format!("SELECT {SILENCE_COLUMNS} FROM hune_alert_silences WHERE id = ?1"),
            &[&new.id],
            silence_row,
        )?
        .pop()
        .ok_or_else(|| Fail::Corrupt("the insert gave no row".to_owned()))?;
        Ok(SilenceCreated::Written(Box::new(written)))
    })();
    match work {
        Ok(SilenceCreated::TooMany) => {
            c.execute_batch("ROLLBACK")?;
            Ok(SilenceCreated::TooMany)
        }
        Ok(written) => {
            c.execute_batch("COMMIT").inspect_err(|_| drop(c.execute_batch("ROLLBACK")))?;
            Ok(written)
        }
        Err(e) => {
            drop(c.execute_batch("ROLLBACK"));
            Err(e)
        }
    }
}

/// Reads one silence by its id, or `None` (27.13 rule 4).
pub(super) fn silence(c: &Connection, id: &str) -> R<Option<SilenceRow>> {
    Ok(query_all(c, &format!("SELECT {SILENCE_COLUMNS} FROM hune_alert_silences WHERE id = ?1"), &[&id], silence_row)?
        .pop())
}

/// Cancels a silence that has not ended: it ends at `now` (30.16). `None` when the silence ended already. One
/// statement, so the cancel is atomic. The caller holds the gate of the writer.
pub(super) fn silence_cancel(c: &Connection, id: &str, by: &str, now: UtcMillis) -> R<Option<SilenceRow>> {
    let sql = S_CANCEL.replace("{S}", SILENCE_COLUMNS);
    Ok(query_all(c, &sql, &[&id, &us(now), &by], silence_row)?.pop())
}

/// Reads one page of silences from the position of `query` (30.13, 30.16).
pub(super) fn silence_rows(c: &Connection, query: &SilenceQuery) -> R<Vec<SilenceRow>> {
    let after_t = query.after.as_ref().map(|(t, _)| us(*t));
    let after_id = query.after.as_ref().map(|(_, id)| id.clone());
    let sql = S_PAGE.replace("{S}", SILENCE_COLUMNS);
    query_all(
        c,
        &sql,
        &[
            &query.uid,
            &query.uid_folder,
            &query.folder,
            &query.state,
            &us(query.now),
            &after_t,
            &after_id,
            &query.skip,
            &query.limit,
        ],
        silence_row,
    )
}

// ------------------------------------------------------------------ values, spans and runs (30.14)

/// The rows of the range, the newest first, at most the bound (30.14 rule 4). `?1` is the uid list, `?2` and `?3`
/// the range, `?4` the bound.
const V_ROWS: &str = "r0 AS (SELECT uid, run_at, series_key, input_value, level FROM hune_alert_values
   WHERE uid IN (SELECT value FROM json_each(?1)) AND run_at >= ?2 AND run_at < ?3
   ORDER BY run_at DESC, uid, series_key LIMIT ?4 + 1),
 r AS (SELECT * FROM r0 ORDER BY run_at DESC, uid, series_key LIMIT ?4)";
const V_EXAMINED: &str = "WITH {R} SELECT (SELECT count(*) FROM r0) > ?4, (SELECT min(run_at) FROM r)";
const V_RANK: &str = "WITH {R} SELECT series_key, top, input_value FROM (
  SELECT series_key, input_value,
         max({L}) OVER (PARTITION BY series_key) AS top,
         row_number() OVER (PARTITION BY series_key ORDER BY run_at DESC) AS n
    FROM r) WHERE n = 1 ORDER BY series_key";
const V_POINTS: &str = "WITH {R} SELECT series_key, run_at, input_value, level FROM (
  SELECT series_key, run_at, input_value, level,
         row_number() OVER (PARTITION BY series_key, b ORDER BY rk DESC, run_at DESC) AS n
    FROM (SELECT series_key, run_at, input_value, level, {L} AS rk, ((run_at / 1000) - ?5) / ?6 AS b
            FROM r WHERE series_key IN (SELECT value FROM json_each(?7)))) WHERE n = 1
 ORDER BY series_key, run_at";
/// The point of each alert and bucket: the highest level, then the greatest distance (24.9 rule 8), then the latest.
/// `{A}` is the list of the alerts with the operator and the two values of the first level.
const V_FOLDER: &str = "WITH {R}, a(uid, op, x0, x1) AS (VALUES {A})
SELECT uid, run_at, input_value, level FROM (
  SELECT uid, run_at, input_value, level,
         row_number() OVER (PARTITION BY uid, b ORDER BY rk DESC, d DESC, run_at DESC) AS n
    FROM (SELECT r.uid AS uid, r.run_at AS run_at, r.input_value AS input_value, r.level AS level,
                 {L2} AS rk, ((r.run_at / 1000) - ?5) / ?6 AS b,
                 CASE a.op WHEN 'above' THEN r.input_value - a.x0 WHEN 'below' THEN a.x0 - r.input_value
                           WHEN 'within' THEN min(r.input_value - a.x0, a.x1 - r.input_value)
                           WHEN 'outside' THEN max(a.x0 - r.input_value, r.input_value - a.x1) ELSE 0 END AS d
            FROM r JOIN a ON a.uid = r.uid)) WHERE n = 1
 ORDER BY uid, run_at";
const V_RUNS: &str = "WITH r0 AS (SELECT run_at, duration_ms, class, code FROM hune_alert_run_log
   WHERE uid = ?1 AND run_at >= ?2 AND run_at < ?3 ORDER BY run_at DESC LIMIT ?4 + 1),
 r AS (SELECT * FROM r0 ORDER BY run_at DESC LIMIT ?4),
 x AS (SELECT run_at, duration_ms, class, code, ((run_at / 1000) - ?5) / ?6 AS b FROM r),
 y AS (SELECT *, row_number() OVER (PARTITION BY b ORDER BY duration_ms) AS rn_dur,
              count(*) OVER (PARTITION BY b) AS cnt,
              row_number() OVER (PARTITION BY b, class ORDER BY run_at DESC) AS rn_class
         FROM x)
SELECT b, count(*), min(run_at), max(run_at), max(duration_ms),
       max(CASE WHEN rn_dur = (cnt + 1) / 2 THEN duration_ms END),
       count(*) FILTER (WHERE class = 'error'),
       max(CASE WHEN class = 'error' AND rn_class = 1 THEN code END),
       count(*) FILTER (WHERE class <> 'error' AND duration_ms > ?7)
  FROM y GROUP BY b ORDER BY b";
const V_RUNS_EXAMINED: &str = "WITH r0 AS (SELECT run_at FROM hune_alert_run_log
   WHERE uid = ?1 AND run_at >= ?2 AND run_at < ?3 ORDER BY run_at DESC LIMIT ?4 + 1),
 r AS (SELECT * FROM r0 ORDER BY run_at DESC LIMIT ?4)
SELECT (SELECT count(*) FROM r0) > ?4, (SELECT min(run_at) FROM r)";

fn with_rows(sql: &str) -> String {
    sql.replace("{R}", V_ROWS).replace("{L}", LEVEL_RANK)
}

const P_INCIDENTS: &str = "SELECT id, uid, kind, level, opened_at, closed_at FROM hune_alert_incidents
 WHERE uid = ?1 AND opened_at < ?3 AND (closed_at IS NULL OR closed_at >= ?2)
 ORDER BY opened_at DESC, id DESC LIMIT ?4";
const P_SILENCES: &str = "SELECT {S} FROM hune_alert_silences
 WHERE (uid = ?1 OR folder_id = ?5) AND starts_at < ?3 AND starts_at <= ?6
   AND min(ends_at, COALESCE(cancelled_at, ends_at)) >= ?2
 ORDER BY starts_at DESC, id DESC LIMIT ?4";
const P_OLDEST_RUN: &str = "SELECT min(run_at) FROM hune_alert_run_log WHERE uid = ?1";

fn examined_of(rows: Vec<(bool, Option<UtcMillis>)>) -> Examined {
    match rows.into_iter().next() {
        Some((truncated, from)) => Examined { truncated, read_from: if truncated { from } else { None } },
        None => Examined::default(),
    }
}

fn examined_rows(c: &Connection, sql: &str, p: &[&dyn ToSql]) -> R<Examined> {
    Ok(examined_of(query_all(c, sql, p, |row| Ok((flag(row, 0)?, opt_time(row, 1)?)))?))
}

/// The series of the range of one alert, with their rank (30.14 rules 3 and 4), and what the read examined.
pub(super) fn value_ranks(c: &Connection, uid: &str, b: &Buckets) -> R<(Vec<SeriesRank>, Examined)> {
    let list = json_list(&[uid]);
    let (from, to) = (us(b.from), us(b.to));
    let ranks = query_all(c, &with_rows(V_RANK), &[&list, &from, &to, &b.max_rows], |row| {
        let top: i64 = get(row, 1)?;
        Ok(SeriesRank {
            key: get(row, 0)?,
            top: i32::try_from(top).map_err(|_| Fail::Decode("column 1: out of range".to_owned()))?,
            newest_value: get(row, 2)?,
        })
    })?;
    let examined = examined_rows(c, &with_rows(V_EXAMINED), &[&list, &from, &to, &b.max_rows])?;
    Ok((ranks, examined))
}

fn points_of(rows: Vec<(String, Point)>) -> HashMap<String, Vec<Point>> {
    let mut out: HashMap<String, Vec<Point>> = HashMap::new();
    for (key, p) in rows {
        out.entry(key).or_default().push(p);
    }
    for points in out.values_mut() {
        points.sort_by_key(|p| p.at);
    }
    out
}

fn point_row(row: &Row<'_>) -> R<(String, Point)> {
    Ok((get(row, 0)?, Point { at: time(row, 1)?, value: get(row, 2)?, level: get(row, 3)? }))
}

/// The kept point of each bucket of the series `keys` of one alert (30.14 rule 2), in time order for each key.
pub(super) fn value_points(c: &Connection, uid: &str, b: &Buckets, keys: &[String]) -> R<HashMap<String, Vec<Point>>> {
    let list = json_list(&[uid]);
    let (from, to) = (us(b.from), us(b.to));
    let start = b.from.as_millis();
    let rows = query_all(
        c,
        &with_rows(V_POINTS),
        &[&list, &from, &to, &b.max_rows, &start, &b.width_ms, &json_list(keys)],
        point_row,
    )?;
    Ok(points_of(rows))
}

/// The kept point of each alert and bucket of a merged chart (30.14), and what the read examined.
pub(super) fn folder_points(
    c: &Connection,
    alerts: &[(String, Option<FirstLevel>)],
    b: &Buckets,
) -> R<(HashMap<String, Vec<Point>>, Examined)> {
    if alerts.is_empty() {
        return Ok((HashMap::new(), Examined::default()));
    }
    let uids: Vec<&str> = alerts.iter().map(|(u, _)| u.as_str()).collect();
    let list = json_list(&uids);
    let (from, to) = (us(b.from), us(b.to));
    let start = b.from.as_millis();
    // The list of the alerts: ?8 and the next numbers, four for each alert.
    let mut params: Vec<Value> = vec![
        Value::Text(list.clone()),
        Value::Integer(from),
        Value::Integer(to),
        Value::Integer(b.max_rows),
        Value::Integer(start),
        Value::Integer(b.width_ms),
    ];
    let mut tuples = Vec::new();
    for (n, (uid, level)) in alerts.iter().enumerate() {
        let at = 7 + 4 * n;
        tuples.push(format!("(?{at}, ?{}, ?{}, ?{})", at + 1, at + 2, at + 3));
        params.push(Value::Text(uid.clone()));
        params.push(level.as_ref().map_or(Value::Null, |l| Value::Text(l.is.clone())));
        params.push(Value::Real(level.as_ref().map_or(0.0, |l| l.x0)));
        params.push(Value::Real(level.as_ref().map_or(0.0, |l| l.x1)));
    }
    let l2 = LEVEL_RANK.replace("level", "r.level");
    let sql = with_rows(V_FOLDER).replace("{A}", &tuples.join(", ")).replace("{L2}", &l2);
    let refs: Vec<&dyn ToSql> = params.iter().map(|v| v as &dyn ToSql).collect();
    let rows = query_all(c, &sql, &refs, point_row)?;
    let examined = examined_rows(c, &with_rows(V_EXAMINED), &[&list, &from, &to, &b.max_rows])?;
    Ok((points_of(rows), examined))
}

/// The buckets of the run log of one alert (30.14), and what the read examined.
pub(super) fn run_buckets(c: &Connection, uid: &str, b: &Buckets, slow_ms: i32) -> R<(Vec<RunBucket>, Examined)> {
    let (from, to) = (us(b.from), us(b.to));
    let start = b.from.as_millis();
    let buckets = query_all(c, V_RUNS, &[&uid, &from, &to, &b.max_rows, &start, &b.width_ms, &slow_ms], |row| {
        Ok(RunBucket {
            index: get(row, 0)?,
            count: get(row, 1)?,
            first: time(row, 2)?,
            last: time(row, 3)?,
            max_ms: get(row, 4)?,
            median_ms: get(row, 5)?,
            failed: get(row, 6)?,
            failed_code: get(row, 7)?,
            slow: get(row, 8)?,
        })
    })?;
    let examined = examined_rows(c, V_RUNS_EXAMINED, &[&uid, &from, &to, &b.max_rows])?;
    Ok((buckets, examined))
}

/// The rows of the spans of one alert in its current folder (30.14). `max` bounds the incidents and the silences: the
/// read takes one more of each, so the caller can tell that more exist. The field `toggles` stays empty.
pub(super) fn span_rows(
    c: &Connection,
    uid: &str,
    folder: &str,
    from: UtcMillis,
    to: UtcMillis,
    now: UtcMillis,
    max: i64,
) -> R<SpanRows> {
    let (f, t, n) = (us(from), us(to), us(now));
    let limit = max.saturating_add(1);
    let incidents = query_all(c, P_INCIDENTS, &[&uid, &f, &t, &limit], incident_row)?;
    let silences =
        query_all(c, &P_SILENCES.replace("{S}", SILENCE_COLUMNS), &[&uid, &f, &t, &limit, &folder, &n], silence_row)?;
    let oldest_run = query_all(c, P_OLDEST_RUN, &[&uid], |r| opt_time(r, 0))?.pop().flatten();
    Ok(SpanRows { incidents, silences, toggles: Vec::new(), oldest_run })
}

// ------------------------------------------------------------------ channels (30.17)

const C_LAST: &str = "SELECT {C} FROM hune_alert_outbox o WHERE o.channel = ?1 AND o.status IN ('sent', 'failed')
 ORDER BY o.finished_at DESC, o.id DESC LIMIT 1";
const C_RECENT: &str =
    "SELECT s.status FROM hune_alert_outbox s WHERE s.channel = ?1 AND s.status IN ('sent', 'failed')
 ORDER BY s.finished_at DESC, s.id DESC LIMIT ?2";
const C_SENDS: &str = "SELECT i.uid, {C} FROM (
  SELECT * FROM hune_alert_outbox WHERE channel = ?1 AND status <> 'pending'
   ORDER BY finished_at DESC, id DESC LIMIT ?2) o
  JOIN hune_alert_incidents i ON i.id = o.incident_id
 WHERE (?3 = 0 OR o.status = 'failed')
 ORDER BY o.finished_at DESC, o.id DESC LIMIT ?4";

/// The last send and the recent statuses of each channel (30.17). `max` bounds the recent statuses.
pub(super) fn channel_last(c: &Connection, names: &[String], max: i64) -> R<Vec<ChannelLast>> {
    let last_sql = C_LAST.replace("{C}", OUTBOX_COLUMNS);
    let mut out = Vec::new();
    for name in names {
        let last = query_all(c, &last_sql, &[name], outbox_read)?.pop();
        let recent = query_all(c, C_RECENT, &[name, &max], |row| row_status(&get::<String>(row, 0)?, 0))?;
        out.push(ChannelLast { channel: name.clone(), last, recent });
    }
    Ok(out)
}

/// The last sends of one channel: its rows that ended, the newest end first, then the id (30.17, 28.9 rule 10).
pub(super) fn channel_sends(
    c: &Connection,
    channel: &str,
    failed_only: bool,
    limit: i64,
    max_examined: i64,
) -> R<Vec<SendRow>> {
    let sql = C_SENDS.replace("{C}", OUTBOX_COLUMNS);
    query_all(c, &sql, &[&channel, &max_examined, &i64::from(failed_only), &limit], |row| {
        // The outbox columns start at column 1: column 0 is the uid.
        Ok(SendRow { uid: get(row, 0)?, row: outbox_read_from(row, 1)? })
    })
}

/// Reads the columns of `OUTBOX_COLUMNS` from the column `at` of a row.
fn outbox_read_from(row: &Row<'_>, at: usize) -> R<OutboxRead> {
    let c = |i: usize| at + i;
    Ok(OutboxRead {
        id: get(row, c(0))?,
        incident: get(row, c(1))?,
        channel: get(row, c(2))?,
        seq: get(row, c(3))?,
        kind: get(row, c(4))?,
        step: get(row, c(5))?,
        level: get(row, c(6))?,
        word: get(row, c(7))?,
        status: row_status(&get::<String>(row, c(8))?, c(8))?,
        created_at: time(row, c(9))?,
        due_at: time(row, c(10))?,
        attempts: small(row, c(11))?,
        first_attempt_at: opt_time(row, c(12))?,
        last_attempt_at: opt_time(row, c(13))?,
        last_status: get::<Option<i64>>(row, c(14))?
            .map(|n| u16::try_from(n).map_err(|_| Fail::Decode(format!("column {}: out of range", c(14)))))
            .transpose()?,
        remote_code: get(row, c(15))?,
        final_failure: flag(row, c(16))?,
        targets: get(row, c(17))?,
        detail: get(row, c(18))?,
        body: get(row, c(19))?,
        finished_at: opt_time(row, c(20))?,
    })
}

// ------------------------------------------------------------------ the Discord channel of the page (28.7, 30.17)

const T_COLUMNS: &str = "channel, target_id, target_label, changed_by, changed_at";
const T_UPSERT: &str =
    "INSERT INTO hune_alert_channel_targets (channel, target_id, target_label, changed_by, changed_at)
VALUES (?1, ?2, ?3, ?4, ?5)
ON CONFLICT (channel) DO UPDATE SET target_id = excluded.target_id, target_label = excluded.target_label,
       changed_by = excluded.changed_by, changed_at = excluded.changed_at
RETURNING channel, target_id, target_label, changed_by, changed_at";

fn target_row(row: &Row<'_>) -> R<ChannelTarget> {
    Ok(ChannelTarget {
        channel: get(row, 0)?,
        target_id: get(row, 1)?,
        target_label: get(row, 2)?,
        changed_by: get(row, 3)?,
        changed_at: time(row, 4)?,
    })
}

/// The choice of one channel, or `None` when no person chose a Discord channel (28.7 rule 10).
pub(super) fn channel_target(c: &Connection, channel: &str) -> R<Option<ChannelTarget>> {
    let sql = format!("SELECT {T_COLUMNS} FROM hune_alert_channel_targets WHERE channel = ?1");
    Ok(query_all(c, &sql, &[&channel], target_row)?.pop())
}

/// The choices of the channels `names`, in byte order of the channel name. A channel with no choice gives no row.
pub(super) fn channel_targets(c: &Connection, names: &[String]) -> R<Vec<ChannelTarget>> {
    let sql = format!(
        "SELECT {T_COLUMNS} FROM hune_alert_channel_targets WHERE channel IN (SELECT value FROM json_each(?1)) ORDER BY channel"
    );
    query_all(c, &sql, &[&json_list(names)], target_row)
}

/// Writes the choice of one channel: an insert, or a replace of the row (30.17). The last write wins. One statement.
pub(super) fn channel_target_set(c: &Connection, new: &ChannelTarget) -> R<ChannelTarget> {
    query_all(
        c,
        T_UPSERT,
        &[&new.channel, &new.target_id, &new.target_label, &new.changed_by, &us(new.changed_at)],
        target_row,
    )?
    .pop()
    .ok_or_else(|| Fail::Corrupt("the upsert gave no row".to_owned()))
}
