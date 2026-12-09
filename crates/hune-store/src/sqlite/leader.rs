// SPDX-License-Identifier: MIT OR Apache-2.0
//! The statements of the leader (26.9 to 26.13) on the writer connection. Each function has the meaning of the method
//! with the same name of `postgres::alert_state::StateTx`, and the same result. The dialect differs: a time is a
//! microsecond integer, an id is text, a list is read with `json_each`, and a write of the machine is one statement
//! (SQLite runs a statement in a cached plan, so no batch is needed).

use hune_core::alert::Severity;
use hune_core::alert::state::{
    AlertState, Incident, OpenIncident, OutboxRow, PairRows, RowId, RunClass, RunRecord, Silence, Worst, Write,
};
use hune_core::document::TextEnum;
use hune_core::time::UtcMillis;
use rusqlite::{Connection, ToSql};

use super::codec::{
    closed_incident_row, etag, execute, failure_columns, from_us, get, id_of, incident_row, json_list, member_row,
    opt_enum, opt_time, outbox_row, pair_row, query_all, series_row, system_us, text_enum, time, uint, us,
};
use super::engine::Ctx;
use super::error::Fail;
use crate::state::types::{
    DueRow, Gauges, MAX_PAIR_REPEAT_ROWS, RenderRows, RetentionRule, RowWaits, RunRow, parse_id,
};

type R<T> = Result<T, Fail>;

// ------------------------------------------------------------------ the reads of 26.11 and 26.12

const G1: &str = "SELECT (SELECT count(*) FROM hune_alert_incidents WHERE open_key IS NOT NULL AND kind = 'firing'),
       (SELECT count(*) FROM hune_alert_incidents WHERE open_key IS NOT NULL AND kind = 'error'),
       (SELECT count(*) FROM hune_alert_members m JOIN hune_alert_incidents i ON i.id = m.incident_id
         WHERE i.open_key IS NOT NULL AND m.left_at IS NULL),
       (SELECT count(*) FROM hune_alert_outbox WHERE status = 'pending'),
       (SELECT min(due_at) FROM hune_alert_outbox WHERE status = 'pending' AND due_at <= ?1)";
const S1: &str = "SELECT etag, last_run_at, duration_ms, class, code, ref, reason, effect, last_decided_at,
       failing_since, items, in_breach, firing, clearing, worst_key, worst_value, worst_level, next_run_at, instance
  FROM hune_alert_runs WHERE uid = ?1";
const S2: &str = "SELECT kind, series_key, state, level, breach_since, clear_since, last_value, last_code,
       last_ref, last_reason
  FROM hune_alert_series WHERE uid = ?1 ORDER BY kind, series_key";
const S3: &str = "SELECT id, kind, level, opened_at FROM hune_alert_incidents
 WHERE open_key IN (?1, ?2) ORDER BY kind";
const S4: &str = "SELECT incident_id, series_key, level, last_value, last_code, last_ref, last_reason,
       joined_at, left_at, leave_reason
  FROM hune_alert_members WHERE incident_id IN (SELECT value FROM json_each(?1))
 ORDER BY incident_id, series_key";
const S5: &str = "SELECT incident_id, channel, step, created_at, repeat_from, next_seq, dest, dest_label
  FROM hune_alert_incident_channels WHERE incident_id IN (SELECT value FROM json_each(?1))
 ORDER BY incident_id, channel, dest";
const S6: &str = "SELECT id, incident_id, channel, seq, kind, step, level, word, status, created_at,
       due_at, attempts, first_attempt_at, last_attempt_at, final_failure, detail, finished_at, dest
  FROM hune_alert_outbox
 WHERE incident_id IN (SELECT value FROM json_each(?1)) AND (kind = 'opened' OR status = 'pending')
 ORDER BY incident_id, channel, dest, seq";
const S7: &str = "SELECT uid, etag, next_run_at FROM hune_alert_runs ORDER BY uid";
const S8: &str = "SELECT uid FROM (SELECT uid FROM hune_alert_runs UNION SELECT uid FROM hune_alert_series
 UNION SELECT uid FROM hune_alert_incidents WHERE open_key IS NOT NULL) ORDER BY uid";
const S9: &str = "SELECT count(*) FROM hune_alert_incidents WHERE open_key IS NOT NULL";

const D1: &str = "SELECT o.id, o.incident_id, o.channel, o.seq, o.kind, o.step, o.level, o.word, o.status,
       o.created_at, o.due_at, o.attempts, o.first_attempt_at, o.last_attempt_at, o.final_failure, o.detail,
       o.finished_at, i.uid, o.body, o.dest
  FROM hune_alert_outbox o JOIN hune_alert_incidents i ON i.id = o.incident_id
 WHERE o.status = 'pending' AND o.due_at <= ?1
   AND NOT EXISTS (SELECT 1 FROM hune_alert_outbox p
                    WHERE p.incident_id = o.incident_id AND p.channel = o.channel AND p.dest = o.dest
                      AND p.status = 'pending' AND p.seq < o.seq)
 ORDER BY CASE o.level WHEN 'critical' THEN 0 WHEN 'warning' THEN 1 ELSE 2 END, o.due_at, o.id
 LIMIT ?2";
const D2: &str = "SELECT o.id, o.incident_id, o.channel, o.seq, o.kind, o.step, o.level, o.word, o.status,
       o.created_at, o.due_at, o.attempts, o.first_attempt_at, o.last_attempt_at, o.final_failure, o.detail,
       o.finished_at, i.uid, o.body, o.dest
  FROM hune_alert_outbox o JOIN hune_alert_incidents i ON i.id = o.incident_id
 WHERE o.id = ?1";
const D3: &str = "SELECT id, kind, level, opened_at, closed_at FROM hune_alert_incidents WHERE id = ?1";
const D4: &str = "SELECT id, incident_id, channel, seq, kind, step, level, word, status, created_at,
       due_at, attempts, first_attempt_at, last_attempt_at, final_failure, detail, finished_at, dest
  FROM hune_alert_outbox
 WHERE incident_id = ?1 AND (kind = 'opened' OR status IN ('pending', 'sent'))
 ORDER BY channel, dest, seq";
const D5: &str = "SELECT uid, folder_id, series_key, starts_at, ends_at, cancelled_at IS NOT NULL
  FROM hune_alert_silences
 WHERE (uid = ?1 OR folder_id = ?2) AND cancelled_at IS NULL AND starts_at <= ?3 AND ends_at > ?3
 ORDER BY id";
const D6: &str = "SELECT p.incident_id
  FROM hune_alert_incident_channels p JOIN hune_alert_incidents i ON i.id = p.incident_id
 WHERE i.open_key IS NOT NULL AND p.repeat_from IS NOT NULL AND p.repeat_from <= ?1
   AND EXISTS (SELECT 1 FROM hune_alert_outbox o
                WHERE o.incident_id = p.incident_id AND o.channel = p.channel AND o.dest = p.dest
                  AND o.kind = 'opened'
                  AND (o.status IN ('sent', 'failed') OR (o.status = 'pending' AND o.attempts >= 1)))
   AND NOT EXISTS (SELECT 1 FROM hune_alert_outbox o
                    WHERE o.incident_id = p.incident_id AND o.channel = p.channel AND o.dest = p.dest
                      AND o.status = 'pending')
 ORDER BY p.repeat_from, p.incident_id, p.channel, p.dest
 LIMIT ?2";
const D7: &str = "SELECT id, kind, level, opened_at, closed_at FROM hune_alert_incidents
 WHERE id IN (SELECT value FROM json_each(?1)) AND open_key IS NOT NULL ORDER BY id";
/// The bound of the due times (26.13 rule 10). The waits are in milliseconds, the times in microseconds.
const D8: &str = "UPDATE hune_alert_outbox AS o SET due_at = ?1 + w.wait * 1000
  FROM (SELECT id, (CASE WHEN attempts >= 1 THEN
                            (CASE min(attempts, 5) WHEN 1 THEN ?3 WHEN 2 THEN ?4 WHEN 3 THEN ?5 WHEN 4 THEN ?6 ELSE ?7 END)
                         WHEN kind = 'repeat' THEN 0
                         WHEN kind = 'opened' AND step > 1 THEN ?8 + ?2
                         ELSE ?2 END) AS wait
          FROM hune_alert_outbox WHERE status = 'pending' AND due_at > ?1) w
 WHERE o.id = w.id AND o.due_at > ?1 + w.wait * 1000";

// ------------------------------------------------------------------ the writes of the machine

const W_PUT_SERIES: &str = "INSERT INTO hune_alert_series (uid, kind, series_key, state, level, breach_since,
       clear_since, last_value, last_code, last_ref, last_reason)
  VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
  ON CONFLICT (uid, kind, series_key) DO UPDATE SET state = excluded.state, level = excluded.level,
       breach_since = excluded.breach_since, clear_since = excluded.clear_since, last_value = excluded.last_value,
       last_code = excluded.last_code, last_ref = excluded.last_ref, last_reason = excluded.last_reason";
const W_REMOVE_SERIES: &str = "DELETE FROM hune_alert_series WHERE uid = ?1 AND kind = ?2 AND series_key = ?3";
const W_INSERT_INCIDENT: &str =
    "INSERT INTO hune_alert_incidents (id, uid, kind, level, opened_at, closed_at, open_key)
  VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6)";
const W_SET_LEVEL: &str = "UPDATE hune_alert_incidents SET level = ?2 WHERE id = ?1";
const W_CLOSE: &str =
    "UPDATE hune_alert_incidents SET closed_at = ?2, open_key = NULL WHERE id = ?1 AND closed_at IS NULL";
const W_PUT_MEMBER: &str = "INSERT INTO hune_alert_members (incident_id, series_key, level, last_value, last_code,
       last_ref, last_reason, joined_at, left_at, leave_reason)
  VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
  ON CONFLICT (incident_id, series_key) DO UPDATE SET level = excluded.level, last_value = excluded.last_value,
       last_code = excluded.last_code, last_ref = excluded.last_ref, last_reason = excluded.last_reason,
       joined_at = excluded.joined_at, left_at = excluded.left_at, leave_reason = excluded.leave_reason";
const W_INSERT_PAIR: &str = "INSERT INTO hune_alert_incident_channels (incident_id, channel, step, created_at,
       repeat_from, next_seq, dest, dest_label)
  VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)";
const W_SET_NEXT_SEQ: &str =
    "UPDATE hune_alert_incident_channels SET next_seq = ?4 WHERE incident_id = ?1 AND channel = ?2 AND dest = ?3";
const W_SET_REPEAT_FROM: &str =
    "UPDATE hune_alert_incident_channels SET repeat_from = ?4 WHERE incident_id = ?1 AND channel = ?2 AND dest = ?3";
const W_INSERT_ROW: &str = "INSERT INTO hune_alert_outbox (id, incident_id, channel, seq, kind, step, level, word,
       status, created_at, due_at, attempts, first_attempt_at, last_attempt_at, last_status, remote_code,
       final_failure, targets, detail, body, finished_at, dest)
  VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, NULL, NULL, ?15, NULL, ?16, NULL, ?17, ?18)";
const W_END_ROW: &str = "UPDATE hune_alert_outbox SET status = ?2, detail = ?3, finished_at = ?4, final_failure = ?5
 WHERE id = ?1 AND status = 'pending'";
const W_SET_DUE: &str = "UPDATE hune_alert_outbox SET due_at = ?2 WHERE id = ?1 AND status = 'pending'";
const W_START_FIRST: &str = "UPDATE hune_alert_outbox SET attempts = attempts + 1, first_attempt_at = ?2,
       last_attempt_at = ?2, word = ?3, level = ?4, body = ?5
 WHERE id = ?1 AND status = 'pending' AND attempts = 0";
const W_START_RETRY: &str = "UPDATE hune_alert_outbox SET attempts = attempts + 1, last_attempt_at = ?2
 WHERE id = ?1 AND status = 'pending' AND attempts >= 1";
const W_SEND_FACTS: &str = "UPDATE hune_alert_outbox SET last_status = ?2, remote_code = ?3, targets = ?4
 WHERE id = ?1 AND attempts >= 1";
const W_INSERT_TRANSITION: &str = "INSERT INTO hune_alert_transitions (id, incident_id, happened_at, kind, series_key,
       channel, message_id, detail)
  VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)";
const W_INSERT_VALUE: &str = "INSERT INTO hune_alert_values (uid, run_at, series_key, input_value, level)
  VALUES (?1, ?2, ?3, ?4, ?5)";
const W_PUT_RUN: &str = "INSERT INTO hune_alert_runs (uid, etag, last_run_at, duration_ms, class, code, ref, reason,
       effect, last_decided_at, failing_since, items, in_breach, firing, clearing, worst_key, worst_value,
       worst_level, next_run_at, instance)
  VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)
  ON CONFLICT (uid) DO UPDATE SET etag = excluded.etag, last_run_at = excluded.last_run_at,
       duration_ms = excluded.duration_ms, class = excluded.class, code = excluded.code, ref = excluded.ref,
       reason = excluded.reason, effect = excluded.effect, last_decided_at = excluded.last_decided_at,
       failing_since = excluded.failing_since, items = excluded.items, in_breach = excluded.in_breach,
       firing = excluded.firing, clearing = excluded.clearing, worst_key = excluded.worst_key,
       worst_value = excluded.worst_value, worst_level = excluded.worst_level, next_run_at = excluded.next_run_at,
       instance = excluded.instance";
const W_REMOVE_RUN: &str = "DELETE FROM hune_alert_runs WHERE uid = ?1";
const W_INSERT_RUN_LOG: &str = "INSERT INTO hune_alert_run_log (uid, run_at, duration_ms, class, code, ref, effect)
  VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)";

// ------------------------------------------------------------------ gauges

/// The counts of the gauges of 26.20, with the due time of the oldest `pending` row that is due at `now`.
pub(super) fn gauges(c: &Connection, now: std::time::SystemTime) -> R<Gauges> {
    let mut stmt = c.prepare_cached(G1)?;
    let mut rows = stmt.query([system_us(now)])?;
    let row = rows.next()?.ok_or_else(|| Fail::Corrupt("the gauge query gave no row".to_owned()))?;
    let count = |i: usize| -> R<u64> { Ok(get::<i64>(row, i)?.unsigned_abs()) };
    Ok(Gauges {
        firing: count(0)?,
        error: count(1)?,
        members: count(2)?,
        pending: count(3)?,
        oldest_due: get::<Option<i64>>(row, 4)?.map(from_us),
    })
}

// ------------------------------------------------------------------ the transaction

/// A statement that MUST change one row: a key of the machine that the transaction does not find is a change outside
/// the leader.
fn one(c: &Connection, sql: &str, p: &[&dyn ToSql], what: &str) -> R<()> {
    match execute(c, sql, p)? {
        1 => Ok(()),
        n => Err(Fail::Corrupt(format!("{what}: the statement changed {n} rows, not 1"))),
    }
}

fn int(n: u32) -> i64 {
    i64::from(n)
}

/// Reads the stored state of one alert (26.12 step 1): its run row, its series rows, its open incidents by
/// `open_key`, their members, their pairs, and the `opened` and `pending` rows of the pairs.
pub(super) fn read_alert(c: &Connection, uid: &str) -> R<AlertState> {
    let mut runs = query_all(c, S1, &[&uid], run_record)?;
    let run = runs.pop();
    let series = query_all(c, S2, &[&uid], series_row)?;
    let (k1, k2) = (format!("{uid}|firing"), format!("{uid}|error"));
    let incidents = query_all(c, S3, &[&k1, &k2], incident_row)?;
    let ids: Vec<String> = incidents.iter().map(|i| id_of(i.id)).collect();
    let mut open: Vec<OpenIncident> = incidents
        .into_iter()
        .map(|incident| OpenIncident { incident, members: Vec::new(), pairs: Vec::new() })
        .collect();
    if !ids.is_empty() {
        let list = json_list(&ids);
        for m in query_all(c, S4, &[&list], member_row)? {
            if let Some(oi) = open.iter_mut().find(|o| o.incident.id == m.incident) {
                oi.members.push(m);
            }
        }
        for p in query_all(c, S5, &[&list], pair_row)? {
            if let Some(oi) = open.iter_mut().find(|o| o.incident.id == p.incident) {
                oi.pairs.push(PairRows { pair: p, rows: Vec::new() });
            }
        }
        for r in query_all(c, S6, &[&list], outbox_row)? {
            let pair = open
                .iter_mut()
                .find(|o| o.incident.id == r.incident)
                .and_then(|o| o.pairs.iter_mut().find(|p| p.pair.channel == r.channel && p.pair.dest == r.dest));
            match pair {
                Some(p) => p.rows.push(r),
                None => return Err(Fail::Corrupt("an outbox row has no pair".to_owned())),
            }
        }
    }
    Ok(AlertState { run, series, incidents: open })
}

fn run_record(row: &rusqlite::Row<'_>) -> R<RunRecord> {
    let worst_key: Option<String> = get(row, 14)?;
    let worst_value: Option<f64> = get(row, 15)?;
    let worst = match (worst_key, worst_value) {
        (Some(key), Some(value)) => Some(Worst { key, value, level: opt_enum::<Severity>(row, 16)? }),
        _ => None,
    };
    let items: Option<i64> = get(row, 10)?;
    let instance: String = get(row, 18)?;
    Ok(RunRecord {
        etag: etag(&get::<String>(row, 0)?)?,
        last_run_at: time(row, 1)?,
        duration_ms: uint(row, 2)?,
        class: text_enum::<RunClass>(row, 3)?,
        code: get(row, 4)?,
        fault_ref: get(row, 5)?,
        reason: get(row, 6)?,
        effect: text_enum(row, 7)?,
        last_decided_at: opt_time(row, 8)?,
        failing_since: opt_time(row, 9)?,
        items: items.map(|n| u32::try_from(n).unwrap_or(0)),
        in_breach: uint(row, 11)?,
        firing: uint(row, 12)?,
        clearing: uint(row, 13)?,
        worst,
        next_run_at: time(row, 17)?,
        instance: parse_id(&instance).ok_or_else(|| Fail::Decode("the instance is not a UUID".to_owned()))?,
    })
}

/// Sends the writes of the machine for one alert, in the order of the list (26.12): one statement for each write.
/// The bound of a statement starts again at each write.
pub(super) fn apply(c: &Ctx<'_>, uid: &str, writes: &[Write]) -> R<()> {
    for w in writes {
        c.rearm();
        apply_one(c, uid, w)?;
    }
    Ok(())
}

fn apply_one(c: &Connection, uid: &str, w: &Write) -> R<()> {
    match w {
        Write::PutSeries(s) => {
            let f = failure_columns(s.failure.as_ref());
            execute(
                c,
                W_PUT_SERIES,
                &[
                    &uid,
                    &s.kind.as_str(),
                    &s.key,
                    &s.state.as_str(),
                    &s.level.as_str(),
                    &us(s.breach_since),
                    &s.clear_since.map(us),
                    &s.last_value,
                    &f.0,
                    &f.1,
                    &f.2,
                ],
            )?;
        }
        Write::RemoveSeries { kind, key } => {
            one(c, W_REMOVE_SERIES, &[&uid, &kind.as_str(), key], "remove series rows")?;
        }
        Write::InsertIncident(i) => {
            let open_key = format!("{uid}|{}", i.kind.as_str());
            execute(
                c,
                W_INSERT_INCIDENT,
                &[&id_of(i.id), &uid, &i.kind.as_str(), &i.level.as_str(), &us(i.opened_at), &open_key],
            )?;
        }
        Write::SetIncidentLevel { incident, level } => {
            one(c, W_SET_LEVEL, &[&id_of(*incident), &level.as_str()], "set the level of an incident")?;
        }
        Write::CloseIncident { incident, closed_at } => {
            one(c, W_CLOSE, &[&id_of(*incident), &us(*closed_at)], "close an incident")?;
        }
        Write::PutMember(m) => {
            let f = failure_columns(m.failure.as_ref());
            execute(
                c,
                W_PUT_MEMBER,
                &[
                    &id_of(m.incident),
                    &m.key,
                    &m.level.as_str(),
                    &m.last_value,
                    &f.0,
                    &f.1,
                    &f.2,
                    &us(m.joined_at),
                    &m.left.map(|l| us(l.at)),
                    &m.left.map(|l| l.reason.as_str()),
                ],
            )?;
        }
        Write::InsertPair(p) => {
            execute(
                c,
                W_INSERT_PAIR,
                &[
                    &id_of(p.incident),
                    &p.channel,
                    &i64::from(p.step),
                    &us(p.created_at),
                    &p.repeat_from.map(us),
                    &int(p.next_seq),
                    &p.dest,
                    &p.dest_label,
                ],
            )?;
        }
        Write::SetNextSeq { incident, channel, dest, next_seq } => {
            one(c, W_SET_NEXT_SEQ, &[&id_of(*incident), channel, dest, &int(*next_seq)], "set next_seq")?;
        }
        Write::SetRepeatFrom { incident, channel, dest, repeat_from } => {
            one(c, W_SET_REPEAT_FROM, &[&id_of(*incident), channel, dest, &us(*repeat_from)], "set repeat_from")?;
        }
        Write::InsertRow(r) => {
            execute(
                c,
                W_INSERT_ROW,
                &[
                    &id_of(r.id),
                    &id_of(r.incident),
                    &r.channel,
                    &int(r.seq),
                    &r.kind.as_str(),
                    &i64::from(r.step),
                    &r.level.as_str(),
                    &r.word.map(TextEnum::as_str),
                    &r.status.as_str(),
                    &us(r.created_at),
                    &us(r.due_at),
                    &i64::from(r.attempts),
                    &r.first_attempt_at.map(us),
                    &r.last_attempt_at.map(us),
                    &i64::from(r.final_failure),
                    &r.detail,
                    &r.finished_at.map(us),
                    &r.dest,
                ],
            )?;
        }
        Write::EndRow { row, status, detail, finished_at, final_failure } => {
            one(
                c,
                W_END_ROW,
                &[&id_of(*row), &status.as_str(), detail, &us(*finished_at), &i64::from(*final_failure)],
                "end a pending row",
            )?;
        }
        Write::SetDue { row, due_at } => {
            one(c, W_SET_DUE, &[&id_of(*row), &us(*due_at)], "set the due time of a row")?;
        }
        Write::StartAttempt { row, word, level, at, body } => match body {
            // The first attempt freezes the text (26.13 rule 4). A first attempt with no text matches no row of the
            // statement of a retry, so the transaction fails.
            Some(body) => {
                one(
                    c,
                    W_START_FIRST,
                    &[&id_of(*row), &us(*at), &word.as_str(), &level.as_str(), body],
                    "start the first attempt of a row",
                )?;
            }
            None => one(c, W_START_RETRY, &[&id_of(*row), &us(*at)], "start a retry of a row")?,
        },
        Write::SetSendFacts { row, last_status, remote_code, targets } => {
            let status = last_status.map(i64::from);
            let targets = targets.map(int);
            one(c, W_SEND_FACTS, &[&id_of(*row), &status, remote_code, &targets], "set the send facts")?;
        }
        Write::PutRunRecord(r) => {
            let worst = r.worst.as_ref();
            execute(
                c,
                W_PUT_RUN,
                &[
                    &uid,
                    &r.etag.to_hex(),
                    &us(r.last_run_at),
                    &int(r.duration_ms),
                    &r.class.as_str(),
                    &r.code,
                    &r.fault_ref,
                    &r.reason,
                    &r.effect.as_str(),
                    &r.last_decided_at.map(us),
                    &r.failing_since.map(us),
                    &r.items.map(int),
                    &int(r.in_breach),
                    &int(r.firing),
                    &int(r.clearing),
                    &worst.map(|w| w.key.as_str()),
                    &worst.map(|w| w.value),
                    &worst.and_then(|w| w.level).map(Severity::as_str),
                    &us(r.next_run_at),
                    &id_of(r.instance),
                ],
            )?;
        }
        Write::RemoveRunRecord => one(c, W_REMOVE_RUN, &[&uid], "remove the run record")?,
        Write::InsertRunLog(l) => {
            execute(
                c,
                W_INSERT_RUN_LOG,
                &[
                    &uid,
                    &us(l.run_at),
                    &int(l.duration_ms),
                    &l.class.as_str(),
                    &l.code,
                    &l.fault_ref,
                    &l.effect.as_str(),
                ],
            )?;
        }
        Write::InsertTransition(t) => {
            execute(
                c,
                W_INSERT_TRANSITION,
                &[
                    &id_of(t.id),
                    &id_of(t.incident),
                    &us(t.at),
                    &t.kind.as_str(),
                    &t.key,
                    &t.channel,
                    &t.message.map(id_of),
                    &t.detail,
                ],
            )?;
        }
        Write::InsertValue(v) => {
            execute(c, W_INSERT_VALUE, &[&uid, &us(v.at), &v.key, &v.value, &v.level.map(Severity::as_str)])?;
        }
    }
    Ok(())
}

/// The bound of the due times (26.13 rule 10): each `pending` row whose `due_at` is later than `now` plus the longest
/// wait of its row gets `now` plus that wait. It gives the count of the rows that it moved.
pub(super) fn bound_due_times(c: &Connection, now: UtcMillis, waits: &RowWaits) -> R<u64> {
    let ms = |v: u64| i64::try_from(v).unwrap_or(i64::MAX);
    let b = waits.backoff_ms.map(ms);
    let n = execute(
        c,
        D8,
        &[&us(now), &ms(waits.group_window_ms), &b[0], &b[1], &b[2], &b[3], &b[4], &ms(waits.max_after_ms)],
    )?;
    Ok(n as u64)
}

fn due_row(row: &rusqlite::Row<'_>) -> R<DueRow> {
    Ok(DueRow { row: outbox_row(row)?, uid: get(row, 17)?, body: get(row, 18)? })
}

/// The rows that are due at `now` (26.13 rules 1 and 2): at most `limit` rows, one for each pair.
pub(super) fn due_rows(c: &Connection, now: UtcMillis, limit: i64) -> R<Vec<DueRow>> {
    query_all(c, D1, &[&us(now), &limit], due_row)
}

/// One row of the outbox with the uid of its incident and its text, or `None`.
pub(super) fn outbox_by_id(c: &Connection, id: RowId) -> R<Option<DueRow>> {
    Ok(query_all(c, D2, &[&id_of(id)], due_row)?.pop())
}

/// What the checks at render of 26.13 read for the row `row` of the alert `uid`, whose folder at the render is
/// `folder`.
pub(super) fn render_rows(c: &Connection, row: &OutboxRow, uid: &str, folder: &str, now: UtcMillis) -> R<RenderRows> {
    let id = id_of(row.incident);
    let incident = match query_all(c, D3, &[&id], closed_incident_row)?.pop() {
        Some(i) => i,
        None => return Err(Fail::Corrupt("an outbox row has no incident".to_owned())),
    };
    let list = json_list(std::slice::from_ref(&id));
    let members = query_all(c, S4, &[&list], member_row)?;
    let series = query_all(c, S2, &[&uid], series_row)?;
    let mut pairs: Vec<PairRows> =
        query_all(c, S5, &[&list], |r| Ok(PairRows { pair: pair_row(r)?, rows: Vec::new() }))?;
    for o in query_all(c, D4, &[&id], outbox_row)? {
        match pairs.iter_mut().find(|p| p.pair.channel == o.channel && p.pair.dest == o.dest) {
            Some(p) => p.rows.push(o),
            None => return Err(Fail::Corrupt("an outbox row has no pair".to_owned())),
        }
    }
    let silences = query_all(c, D5, &[&uid, &folder, &us(now)], |r| {
        Ok(Silence {
            uid: get(r, 0)?,
            folder: get(r, 1)?,
            series_key: get(r, 2)?,
            starts_at: time(r, 3)?,
            ends_at: time(r, 4)?,
            cancelled: super::codec::flag(r, 5)?,
        })
    })?;
    Ok(RenderRows { incident, members, series, pairs, silences })
}

/// The open incidents whose pairs the repeat timer can reach at `now` (25.12, 26.13 rule 8), with their pairs and
/// the `opened` and `pending` rows of the pairs.
pub(super) fn repeat_candidates(
    c: &Connection,
    now: UtcMillis,
    interval_ms: i64,
    limit: i64,
) -> R<Vec<(Incident, Vec<PairRows>)>> {
    let edge = UtcMillis::from_millis(now.as_millis().saturating_sub(interval_ms));
    let mut ids: Vec<String> = query_all(c, D6, &[&us(edge), &limit], |r| get(r, 0))?;
    ids.sort();
    ids.dedup();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let list = json_list(&ids);
    let incidents = query_all(c, D7, &[&list], closed_incident_row)?;
    let mut out: Vec<(Incident, Vec<PairRows>)> = incidents.into_iter().map(|i| (i, Vec::new())).collect();
    for p in query_all(c, S5, &[&list], pair_row)? {
        if let Some((_, pairs)) = out.iter_mut().find(|(i, _)| i.id == p.incident) {
            pairs.push(PairRows { pair: p, rows: Vec::new() });
        }
    }
    for o in query_all(c, S6, &[&list], outbox_row)? {
        let pair = out
            .iter_mut()
            .find(|(i, _)| i.id == o.incident)
            .and_then(|(_, pairs)| pairs.iter_mut().find(|p| p.pair.channel == o.channel && p.pair.dest == o.dest));
        if let Some(p) = pair {
            p.rows.push(o);
        }
    }
    Ok(out)
}

/// The run rows of all alerts (26.11 rule 1).
pub(super) fn run_rows(c: &Connection) -> R<Vec<RunRow>> {
    query_all(c, S7, &[], |row| {
        Ok(RunRow { uid: get(row, 0)?, etag: etag(&get::<String>(row, 1)?)?, next_run_at: time(row, 2)? })
    })
}

/// The uids that hold state: a run row, a series row or an open incident (26.11 rule 2, 25.14 rule 12).
pub(super) fn uids_with_state(c: &Connection) -> R<Vec<String>> {
    query_all(c, S8, &[], |row| get(row, 0))
}

/// The number of the open incidents.
pub(super) fn open_incidents(c: &Connection) -> R<u64> {
    let n = query_all(c, S9, &[], |row| get::<i64>(row, 0))?.pop().unwrap_or(0);
    Ok(n.unsigned_abs())
}

// ------------------------------------------------------------------ retention (26.9)

const D_VALUES: &str = "DELETE FROM hune_alert_values WHERE (uid, run_at, series_key) IN (
  SELECT uid, run_at, series_key FROM hune_alert_values WHERE run_at < ?1 ORDER BY run_at LIMIT ?2)";
const D_RUN_LOG: &str = "DELETE FROM hune_alert_run_log WHERE (uid, run_at) IN (
  SELECT uid, run_at FROM hune_alert_run_log WHERE run_at < ?1 ORDER BY run_at LIMIT ?2)";
const D_TRANSITIONS: &str = "DELETE FROM hune_alert_transitions WHERE id IN (
  SELECT id FROM hune_alert_transitions WHERE happened_at < ?1 ORDER BY happened_at LIMIT ?2)";
const D_SILENCES: &str = "DELETE FROM hune_alert_silences WHERE id IN (
  SELECT id FROM hune_alert_silences WHERE min(ends_at, COALESCE(cancelled_at, ends_at)) < ?1
   ORDER BY ends_at LIMIT ?2)";
/// The ended `raised` and `repeat` rows of the pairs of the open incidents, except the newest ended `raised` row, the
/// newest `sent` row and the newest `?1` ended `repeat` rows of each pair (26.9).
const D_PAIR_ROWS: &str = "WITH open_incidents AS (
  SELECT id FROM hune_alert_incidents WHERE open_key IS NOT NULL
), ranked AS (
  SELECT o.id AS id, o.kind AS kind,
         row_number() OVER (PARTITION BY o.incident_id, o.channel, o.dest, o.kind ORDER BY o.seq DESC) AS n
    FROM hune_alert_outbox o
   WHERE o.incident_id IN (SELECT id FROM open_incidents)
     AND o.kind IN ('raised', 'repeat') AND o.status <> 'pending'
), newest_sent AS (
  SELECT id FROM (
    SELECT id, row_number() OVER (PARTITION BY incident_id, channel, dest ORDER BY seq DESC) AS n
      FROM hune_alert_outbox
     WHERE incident_id IN (SELECT id FROM open_incidents) AND status = 'sent') WHERE n = 1
)
DELETE FROM hune_alert_outbox WHERE id IN (
  SELECT id FROM ranked
   WHERE ((kind = 'raised' AND n > 1) OR (kind = 'repeat' AND n > ?1))
     AND id NOT IN (SELECT id FROM newest_sent)
   LIMIT ?2)";
const D_INCIDENTS_PICK: &str = "SELECT i.id FROM hune_alert_incidents i
 WHERE i.closed_at < ?1
   AND NOT EXISTS (SELECT 1 FROM hune_alert_outbox o WHERE o.incident_id = i.id AND o.status = 'pending')
 ORDER BY i.closed_at LIMIT ?2";
const D_INCIDENT_TRANSITIONS: &str =
    "DELETE FROM hune_alert_transitions WHERE incident_id IN (SELECT value FROM json_each(?1))";
const D_INCIDENT_ROWS: &str = "DELETE FROM hune_alert_outbox WHERE incident_id IN (SELECT value FROM json_each(?1))";
const D_INCIDENT_PAIRS: &str =
    "DELETE FROM hune_alert_incident_channels WHERE incident_id IN (SELECT value FROM json_each(?1))";
const D_INCIDENT_MEMBERS: &str =
    "DELETE FROM hune_alert_members WHERE incident_id IN (SELECT value FROM json_each(?1))";
const D_INCIDENTS: &str = "DELETE FROM hune_alert_incidents WHERE id IN (SELECT value FROM json_each(?1))";

const O_VALUES: &str = "SELECT min(run_at) FROM hune_alert_values";
const O_RUN_LOG: &str = "SELECT min(run_at) FROM hune_alert_run_log";
const O_TRANSITIONS: &str = "SELECT min(happened_at) FROM hune_alert_transitions";
const O_INCIDENTS: &str = "SELECT min(closed_at) FROM hune_alert_incidents";
const O_SILENCES: &str = "SELECT min(ends_at) FROM hune_alert_silences";

/// Runs one delete batch of a rule of 26.9 and gives the rows that it deleted: the rows of the table of the rule, or
/// the incidents for [`RetentionRule::Incidents`]. `cutoff` is the time `now` minus the key of the rule;
/// [`RetentionRule::PairRows`] has no key and ignores it.
pub(super) fn retention_batch(c: &Ctx<'_>, rule: RetentionRule, cutoff: std::time::SystemTime, batch: i64) -> R<u64> {
    let cut = system_us(cutoff);
    let n = match rule {
        RetentionRule::Values => execute(c, D_VALUES, &[&cut, &batch])?,
        RetentionRule::RunLog => execute(c, D_RUN_LOG, &[&cut, &batch])?,
        RetentionRule::Transitions => execute(c, D_TRANSITIONS, &[&cut, &batch])?,
        RetentionRule::Silences => execute(c, D_SILENCES, &[&cut, &batch])?,
        RetentionRule::PairRows => execute(c, D_PAIR_ROWS, &[&MAX_PAIR_REPEAT_ROWS, &batch])?,
        RetentionRule::Incidents => {
            let ids: Vec<String> = query_all(c, D_INCIDENTS_PICK, &[&cut, &batch], |r| get(r, 0))?;
            if ids.is_empty() {
                return Ok(0);
            }
            let list = json_list(&ids);
            for sql in [D_INCIDENT_TRANSITIONS, D_INCIDENT_ROWS, D_INCIDENT_PAIRS, D_INCIDENT_MEMBERS] {
                c.rearm();
                execute(c, sql, &[&list])?;
            }
            c.rearm();
            execute(c, D_INCIDENTS, &[&list])?
        }
    };
    Ok(n as u64)
}

/// The time of the oldest row of the table of a rule: `run_at`, `happened_at`, `closed_at` or `ends_at`. `None` for an
/// empty table and for [`RetentionRule::PairRows`].
pub(super) fn oldest(c: &Connection, rule: RetentionRule) -> R<Option<UtcMillis>> {
    let sql = match rule {
        RetentionRule::Values => O_VALUES,
        RetentionRule::RunLog => O_RUN_LOG,
        RetentionRule::Transitions => O_TRANSITIONS,
        RetentionRule::Incidents => O_INCIDENTS,
        RetentionRule::Silences => O_SILENCES,
        RetentionRule::PairRows => return Ok(None),
    };
    let t = query_all(c, sql, &[], |r| get::<Option<i64>>(r, 0))?.pop().flatten();
    Ok(t.map(from_us))
}
