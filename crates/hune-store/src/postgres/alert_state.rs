// SPDX-License-Identifier: MIT OR Apache-2.0
//! The state tables of the alerting module (26.3) on the lock session of the leader (26.10 to 26.12), the retention
//! of 26.9, and the open of the state database of the block `alerting.postgres` (26.1a).
//!
//! The leader writes all run state through one direct session of the application role: the lock session. The session
//! is not in the pool. Each transaction starts with the fence statement (26.10 rule 11). The state machine of
//! `hune_core::alert::state` gives the writes of a transaction as a list of [`Write`]. [`StateTx::apply`] sends them in
//! the order of the list: the rows of one table that follow each other go in one statement of a batch.
//!
//! The client has no UUID type: an id goes as text with `$n::text::uuid`, and comes back with `id::text`.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::SystemTime;

use hune_core::alert::Severity;
use hune_core::alert::state::{
    AlertState, Effect, Incident, IncidentKind, Leave, LeaveReason, Member, OpenIncident, OutboxRow, Pair, PairRows,
    RowId, RowKind, RowStatus, RunClass, RunFailure, RunRecord, SeriesRow, SeriesState, Silence, StoredValue,
    Transition, Word, Worst, Write,
};
use hune_core::document::TextEnum;
use hune_core::etag::Etag;
use hune_core::time::UtcMillis;
use tokio_postgres::tls::MakeTlsConnect;
use tokio_postgres::types::ToSql;
use tokio_postgres::{IsolationLevel, NoTls, Row, SimpleQueryMessage, Statement};

use super::conn::{self, Tls};
use super::rows::{from_system, to_system};
use super::schema::{PgOwnerOptions, SchemaError, SchemaEvent};
use super::{PgOpenError, PgOptions, PgStore, SCHEMA_VERSION, sql};

/// The key of the session lock of the leader (26.2): the key of the schema work plus 2 (5.26).
pub const LEADER_LOCK_KEY: i64 = 8_532_464_671_393_841_155;

/// The `application_name` of the lock session (26.10 rule 1).
const LOCK_SESSION_NAME: &str = "hune-alerting";

/// The settings of the lock session after the batch of 5.23 item 1 (26.10 rule 2). The server then ends the session
/// of a dead client in about 25 s.
const LOCK_SESSION_SETTINGS: &str = "SET tcp_keepalives_idle = 10; SET tcp_keepalives_interval = 5; \
     SET tcp_keepalives_count = 3; SET tcp_user_timeout = 10000; SET client_connection_check_interval = 1000";

// ------------------------------------------------------------------ the block of the state database (26.1a)

/// The block of the configuration that names the state database (26.1a rules 1 and 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateBlock {
    /// The database of the store `storage.postgres`.
    Storage,
    /// The database of the block `alerting.postgres`: not a store.
    Alerting,
}

impl StateBlock {
    /// The name of the block: the value of the field `block` of the events `store.schema.*` (26.19).
    pub fn name(self) -> &'static str {
        match self {
            StateBlock::Storage => "storage.postgres",
            StateBlock::Alerting => "alerting.postgres",
        }
    }

    /// The text of a check of the schema work or of the start checks, for this block. These texts name the keys of
    /// `storage.postgres`. The block `alerting.postgres` has the same keys (29.4a), and each text names only keys of
    /// the block that the check reads, so the name of the block changes and nothing else.
    pub fn text(self, text: &str) -> String {
        match self {
            StateBlock::Storage => text.to_owned(),
            StateBlock::Alerting => text.replace("storage.postgres", "alerting.postgres"),
        }
    }

    /// The configuration key of an error of the schema work, for this block. A key that the table does not hold
    /// gives the name of the block.
    pub fn key(self, key: &'static str) -> &'static str {
        if self == StateBlock::Storage {
            return key;
        }
        match key {
            "storage.postgres.host" => "alerting.postgres.host",
            "storage.postgres.user" => "alerting.postgres.user",
            "storage.postgres.database" => "alerting.postgres.database",
            "storage.postgres.statement_timeout" => "alerting.postgres.statement_timeout",
            "storage.postgres.schema_lock_timeout" => "alerting.postgres.schema_lock_timeout",
            "storage.postgres.tls.ca_file" => "alerting.postgres.tls.ca_file",
            "storage.postgres.owner.host" => "alerting.postgres.owner.host",
            "storage.postgres.owner.user" => "alerting.postgres.owner.user",
            "storage.postgres.owner.statement_timeout" => "alerting.postgres.owner.statement_timeout",
            _ => "alerting.postgres",
        }
    }

    /// A schema error with the key and the text of this block.
    pub fn schema_error(self, e: SchemaError) -> SchemaError {
        SchemaError { key: self.key(e.key), message: self.text(&e.message), ..e }
    }

    /// A start error with the text of this block.
    pub fn open_error(self, e: PgOpenError) -> PgOpenError {
        PgOpenError { message: self.text(&e.message), ..e }
    }
}

/// The schema work of 5.28 on the state database of the block `alerting.postgres` (26.1a rule 6), with one attempt.
/// The errors name the keys of that block.
pub async fn prepare_state_schema(
    app: &PgOptions,
    owner: &PgOwnerOptions,
    on_event: &mut (dyn FnMut(SchemaEvent) + Send),
) -> Result<(), SchemaError> {
    super::prepare_schema(app, owner, on_event).await.map_err(|e| StateBlock::Alerting.schema_error(e))
}

/// Opens the pool of the application role on the state database of the block `alerting.postgres` and runs the checks
/// of 5.29 (26.1a rule 10). The value is a [`PgStore`] for its pool and its checks only: the caller never puts it in
/// the stores and never loads a catalog from it (26.1a rule 5).
pub async fn open_state_pool(opts: PgOptions) -> Result<PgStore, PgOpenError> {
    PgStore::open(opts).await.map_err(|e| StateBlock::Alerting.open_error(e))
}

// ------------------------------------------------------------------ errors

/// An error of a statement of the lock session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateError {
    /// The fence statement found that this session does not hold the lock (26.10 rule 11).
    Fence,
    /// A database error, or a failure of the connection.
    Db {
        /// The SQLSTATE, or `None` for a failure of the network or of the client.
        sqlstate: Option<String>,
        /// The text for the log. It never holds a value of a row.
        message: String,
        /// `true` when the session cannot go on (5.23): the leadership ends.
        broken: bool,
    },
    /// A row that breaks the form of 26.3, or a row that the transaction expected and did not find: a change
    /// outside the leader.
    Corrupt(String),
    /// A write that the lock session of the leader does not send.
    Unsupported(&'static str),
}

impl StateError {
    fn db(e: &tokio_postgres::Error) -> StateError {
        StateError::Db {
            sqlstate: e.code().map(|c| c.code().to_owned()),
            message: conn::describe(e),
            broken: conn::is_broken(e),
        }
    }

    /// The SQLSTATE of a database error.
    pub fn sqlstate(&self) -> Option<&str> {
        match self {
            StateError::Db { sqlstate, .. } => sqlstate.as_deref(),
            _ => None,
        }
    }

    /// An error that leaves the session usable and that a repeat can pass (26.12 rule 1): `40001`, `40P01`, `57014`.
    pub fn is_retryable(&self) -> bool {
        matches!(self, StateError::Db { broken: false, .. })
            && matches!(self.sqlstate(), Some("40001" | "40P01" | "57014"))
    }

    /// An error of the SQLSTATE class `23` (26.12 rule 4): the same input gives the same error.
    pub fn is_integrity(&self) -> bool {
        self.sqlstate().is_some_and(|s| s.starts_with("23"))
    }

    /// An error that ends the session (5.23) or the fence (26.10 rule 11): the leadership ends.
    pub fn ends_session(&self) -> bool {
        matches!(self, StateError::Fence | StateError::Db { broken: true, .. })
    }
}

impl std::fmt::Display for StateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StateError::Fence => f.write_str("the lock session does not hold the lock of the leader"),
            StateError::Db { message, .. } => f.write_str(message),
            StateError::Corrupt(m) => write!(f, "a state row is not as the leader expects: {m}"),
            StateError::Unsupported(m) => write!(f, "the lock session does not send this write: {m}"),
        }
    }
}

impl std::error::Error for StateError {}

type R<T> = Result<T, StateError>;

// ------------------------------------------------------------------ the statements

/// L1: one try of the lock, with the pid of the backend of the same statement (26.10 rules 3 and 4).
const L1: &str = "SELECT pg_try_advisory_lock($1), pg_backend_pid()";
/// L2: the fence statement (26.10 rules 4 and 11): the backend of this statement is the pid of the lock, and
/// `pg_locks` grants the lock to this pid in this database.
const L2: &str = "SELECT pg_backend_pid() = $1 AND EXISTS (
  SELECT 1 FROM pg_locks l
   WHERE l.locktype = 'advisory' AND l.granted AND l.objsubid = 1 AND l.pid = $1
     AND l.database = (SELECT oid FROM pg_database WHERE datname = current_database())
     AND l.classid = (($2::bigint >> 32) & 4294967295)::oid AND l.objid = ($2::bigint & 4294967295)::oid)";
/// G1: the counts of the gauges of 26.20: the open incidents of each kind, the members of the open incidents that
/// did not leave, the `pending` rows, and the oldest due time of a `pending` row that is due.
const G1: &str = "SELECT (SELECT count(*) FROM hune_alert_incidents WHERE open_key IS NOT NULL AND kind = 'firing'),
       (SELECT count(*) FROM hune_alert_incidents WHERE open_key IS NOT NULL AND kind = 'error'),
       (SELECT count(*) FROM hune_alert_members m JOIN hune_alert_incidents i ON i.id = m.incident_id
         WHERE i.open_key IS NOT NULL AND m.left_at IS NULL),
       (SELECT count(*) FROM hune_alert_outbox WHERE status = 'pending'),
       (SELECT min(due_at) FROM hune_alert_outbox WHERE status = 'pending' AND due_at <= $1)";
/// L3: the release of the lock at a stop (26.18 rule 3).
const L3: &str = "SELECT pg_advisory_unlock($1)";

/// S1: the run record of one alert.
const S1: &str = "SELECT etag, last_run_at, duration_ms, class, code, ref, reason, effect, last_decided_at,
       failing_since, items, in_breach, firing, clearing, worst_key, worst_value, worst_level, next_run_at,
       instance::text
  FROM hune_alert_runs WHERE uid = $1";
/// S2: the series rows of one alert.
const S2: &str = r#"SELECT kind, series_key, state, level, breach_since, clear_since, last_value, last_code,
       last_ref, last_reason
  FROM hune_alert_series WHERE uid = $1 ORDER BY kind, series_key COLLATE "C""#;
/// S3: the open incidents of one alert, by `open_key` (26.8).
const S3: &str = "SELECT id::text, kind, level, opened_at FROM hune_alert_incidents
 WHERE open_key = ANY($1::text[]) ORDER BY kind";
/// S4: the members of the incidents.
const S4: &str = r#"SELECT incident_id::text, series_key, level, last_value, last_code, last_ref, last_reason,
       joined_at, left_at, leave_reason
  FROM hune_alert_members WHERE incident_id = ANY($1::text[]::uuid[])
 ORDER BY incident_id, series_key COLLATE "C""#;
/// S5: the pairs of the incidents.
const S5: &str = r#"SELECT incident_id::text, channel, step, created_at, repeat_from, next_seq
  FROM hune_alert_incident_channels WHERE incident_id = ANY($1::text[]::uuid[])
 ORDER BY incident_id, channel COLLATE "C""#;
/// S6: the rows of the pairs that the machine reads: the `opened` rows and the `pending` rows (26.12 step 1).
const S6: &str = r#"SELECT id::text, incident_id::text, channel, seq, kind, step, level, word, status, created_at,
       due_at, attempts, first_attempt_at, last_attempt_at, final_failure, detail, finished_at
  FROM hune_alert_outbox
 WHERE incident_id = ANY($1::text[]::uuid[]) AND (kind = 'opened' OR status = 'pending')
 ORDER BY incident_id, channel COLLATE "C", seq"#;
/// S7: the run rows of all alerts, at the start of a leader (26.11 rule 1).
const S7: &str = r#"SELECT uid, etag, next_run_at FROM hune_alert_runs ORDER BY uid COLLATE "C""#;
/// S8: the uids that hold state: a run row, a series row or an open incident (26.11 rule 2).
const S8: &str = r#"SELECT uid FROM (SELECT uid FROM hune_alert_runs UNION SELECT uid FROM hune_alert_series
 UNION SELECT uid FROM hune_alert_incidents WHERE open_key IS NOT NULL) u ORDER BY uid COLLATE "C""#;
/// S9: the count of the open incidents (26.19, `alerting.leader.acquired`).
const S9: &str = "SELECT count(*) FROM hune_alert_incidents WHERE open_key IS NOT NULL";

/// D1: the rows that are due, in the order of 26.13 rule 1: the level (`critical` first), `due_at`, then the id. A row
/// waits while a row of its pair with a lower `seq` is `pending` (rule 2). The read uses `hune_alert_outbox_due`.
const D1: &str = "SELECT o.id::text, o.incident_id::text, o.channel, o.seq, o.kind, o.step, o.level, o.word, o.status,
       o.created_at, o.due_at, o.attempts, o.first_attempt_at, o.last_attempt_at, o.final_failure, o.detail,
       o.finished_at, i.uid, o.body
  FROM hune_alert_outbox o JOIN hune_alert_incidents i ON i.id = o.incident_id
 WHERE o.status = 'pending' AND o.due_at <= $1
   AND NOT EXISTS (SELECT 1 FROM hune_alert_outbox p
                    WHERE p.incident_id = o.incident_id AND p.channel = o.channel AND p.status = 'pending'
                      AND p.seq < o.seq)
 ORDER BY CASE o.level WHEN 'critical' THEN 0 WHEN 'warning' THEN 1 ELSE 2 END, o.due_at, o.id
 LIMIT $2";
/// D2: one row with the uid of its incident and its text, in the first transaction of a send.
const D2: &str = "SELECT o.id::text, o.incident_id::text, o.channel, o.seq, o.kind, o.step, o.level, o.word, o.status,
       o.created_at, o.due_at, o.attempts, o.first_attempt_at, o.last_attempt_at, o.final_failure, o.detail,
       o.finished_at, i.uid, o.body
  FROM hune_alert_outbox o JOIN hune_alert_incidents i ON i.id = o.incident_id
 WHERE o.id = $1::text::uuid";
/// D3: one incident, open or closed.
const D3: &str =
    "SELECT id::text, kind, level, opened_at, closed_at FROM hune_alert_incidents WHERE id = $1::text::uuid";
/// D4: the rows of the pairs of one incident that the checks at render read: the `opened` rows, the `pending` rows and
/// the `sent` rows (26.13: the last `sent` row of a pair and its level).
const D4: &str = r#"SELECT id::text, incident_id::text, channel, seq, kind, step, level, word, status, created_at,
       due_at, attempts, first_attempt_at, last_attempt_at, final_failure, detail, finished_at
  FROM hune_alert_outbox
 WHERE incident_id = $1::text::uuid AND (kind = 'opened' OR status IN ('pending', 'sent'))
 ORDER BY channel COLLATE "C", seq"#;
/// D5: the silences of an alert and of its folder that are active at `$3` (25.13 rule 1).
const D5: &str = "SELECT uid, folder_id, series_key, starts_at, ends_at, cancelled_at IS NOT NULL
  FROM hune_alert_silences
 WHERE (uid = $1 OR folder_id = $2) AND cancelled_at IS NULL AND starts_at <= $3 AND ends_at > $3
 ORDER BY id";
/// D6: the pairs of the open incidents that the repeat timer can reach (25.12, 26.13 rule 8): `repeat_from` plus
/// `alerting.repeat_interval` is past (`$1` is now less the interval), the `opened` row reached its channel (25.8 rule
/// 7), and the pair has no `pending` row. At most `$2` pairs.
const D6: &str = "SELECT p.incident_id::text
  FROM hune_alert_incident_channels p JOIN hune_alert_incidents i ON i.id = p.incident_id
 WHERE i.open_key IS NOT NULL AND p.repeat_from IS NOT NULL AND p.repeat_from <= $1
   AND EXISTS (SELECT 1 FROM hune_alert_outbox o
                WHERE o.incident_id = p.incident_id AND o.channel = p.channel AND o.kind = 'opened'
                  AND (o.status IN ('sent', 'failed') OR (o.status = 'pending' AND o.attempts >= 1)))
   AND NOT EXISTS (SELECT 1 FROM hune_alert_outbox o
                    WHERE o.incident_id = p.incident_id AND o.channel = p.channel AND o.status = 'pending')
 ORDER BY p.repeat_from, p.incident_id, p.channel
 LIMIT $2";
/// D7: open incidents by id.
const D7: &str = "SELECT id::text, kind, level, opened_at, closed_at FROM hune_alert_incidents
 WHERE id = ANY($1::text[]::uuid[]) AND open_key IS NOT NULL ORDER BY id";
/// D8: the bound of the due times (26.13 rule 10). A `pending` row whose `due_at` is later than `$1` plus the longest
/// wait of its row gets `$1` plus that wait. The longest wait in milliseconds: after the attempt `n`, the wait of
/// `NOTIFY_BACKOFF` after it (`$3`, with the wait after the attempt 5 for the attempt 6); for a `repeat` row, 0; for an
/// `opened` row of a later step, the longest `after` (`$4`) plus `alerting.group_window` (`$2`); else the group window.
/// The read uses `hune_alert_outbox_due`.
const D8: &str = "UPDATE hune_alert_outbox o SET due_at = $1 + w.wait
  FROM (SELECT id, (CASE WHEN attempts >= 1 THEN ($3::bigint[])[least(attempts, 5)]
                         WHEN kind = 'repeat' THEN 0
                         WHEN kind = 'opened' AND step > 1 THEN $4::bigint + $2::bigint
                         ELSE $2::bigint END) * interval '1 millisecond' AS wait
          FROM hune_alert_outbox WHERE status = 'pending' AND due_at > $1) w
 WHERE o.id = w.id AND o.due_at > $1 + w.wait";
// The writes of the rows of a run come in batches (`StateTx::apply`): one array for each column, with one item for
// each row, and `unnest` makes the rows.
const W_PUT_SERIES: &str = "INSERT INTO hune_alert_series (uid, kind, series_key, state, level, breach_since,
       clear_since, last_value, last_code, last_ref, last_reason)
  SELECT $1::text, u.* FROM unnest($2::text[], $3::text[], $4::text[], $5::text[], $6::timestamptz[],
       $7::timestamptz[], $8::float8[], $9::text[], $10::text[], $11::text[])
    AS u(kind, series_key, state, level, breach_since, clear_since, last_value, last_code, last_ref, last_reason)
  ON CONFLICT (uid, kind, series_key) DO UPDATE SET state = EXCLUDED.state, level = EXCLUDED.level,
       breach_since = EXCLUDED.breach_since, clear_since = EXCLUDED.clear_since, last_value = EXCLUDED.last_value,
       last_code = EXCLUDED.last_code, last_ref = EXCLUDED.last_ref, last_reason = EXCLUDED.last_reason";
const W_REMOVE_SERIES: &str =
    "DELETE FROM hune_alert_series s USING unnest($2::text[], $3::text[]) AS d(kind, series_key)
 WHERE s.uid = $1 AND s.kind = d.kind AND s.series_key = d.series_key";
const W_INSERT_INCIDENT: &str =
    "INSERT INTO hune_alert_incidents (id, uid, kind, level, opened_at, closed_at, open_key)
  VALUES ($1::text::uuid, $2, $3, $4, $5, NULL, $6)";
const W_SET_LEVEL: &str = "UPDATE hune_alert_incidents SET level = $2 WHERE id = $1::text::uuid";
const W_CLOSE: &str =
    "UPDATE hune_alert_incidents SET closed_at = $2, open_key = NULL WHERE id = $1::text::uuid AND closed_at IS NULL";
const W_PUT_MEMBER: &str = "INSERT INTO hune_alert_members (incident_id, series_key, level, last_value, last_code,
       last_ref, last_reason, joined_at, left_at, leave_reason)
  SELECT u.incident_id::uuid, u.series_key, u.level, u.last_value, u.last_code, u.last_ref, u.last_reason, u.joined_at,
       u.left_at, u.leave_reason
    FROM unnest($1::text[], $2::text[], $3::text[], $4::float8[], $5::text[], $6::text[], $7::text[],
         $8::timestamptz[], $9::timestamptz[], $10::text[])
      AS u(incident_id, series_key, level, last_value, last_code, last_ref, last_reason, joined_at, left_at,
           leave_reason)
  ON CONFLICT (incident_id, series_key) DO UPDATE SET level = EXCLUDED.level, last_value = EXCLUDED.last_value,
       last_code = EXCLUDED.last_code, last_ref = EXCLUDED.last_ref, last_reason = EXCLUDED.last_reason,
       joined_at = EXCLUDED.joined_at, left_at = EXCLUDED.left_at, leave_reason = EXCLUDED.leave_reason";
const W_INSERT_PAIR: &str = "INSERT INTO hune_alert_incident_channels (incident_id, channel, step, created_at,
       repeat_from, next_seq)
  VALUES ($1::text::uuid, $2, $3, $4, $5, $6)";
const W_SET_NEXT_SEQ: &str =
    "UPDATE hune_alert_incident_channels SET next_seq = $3 WHERE incident_id = $1::text::uuid AND channel = $2";
const W_SET_REPEAT_FROM: &str =
    "UPDATE hune_alert_incident_channels SET repeat_from = $3 WHERE incident_id = $1::text::uuid AND channel = $2";
const W_INSERT_ROW: &str = "INSERT INTO hune_alert_outbox (id, incident_id, channel, seq, kind, step, level, word,
       status, created_at, due_at, attempts, first_attempt_at, last_attempt_at, last_status, remote_code,
       final_failure, targets, detail, body, finished_at)
  VALUES ($1::text::uuid, $2::text::uuid, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, NULL, NULL, $15,
          NULL, $16, NULL, $17)";
const W_END_ROW: &str = "UPDATE hune_alert_outbox SET status = $2, detail = $3, finished_at = $4, final_failure = $5
 WHERE id = $1::text::uuid AND status = 'pending'";
const W_SET_DUE: &str = "UPDATE hune_alert_outbox SET due_at = $2 WHERE id = $1::text::uuid AND status = 'pending'";
/// The start of the first attempt of a row (26.13 rule 4): the attempt, the word, the level and the frozen text.
const W_START_FIRST: &str = "UPDATE hune_alert_outbox SET attempts = attempts + 1, first_attempt_at = $2,
       last_attempt_at = $2, word = $3, level = $4, body = $5
 WHERE id = $1::text::uuid AND status = 'pending' AND attempts = 0";
/// The start of a retry (26.13 rule 4): the row keeps its word, its level and its text.
const W_START_RETRY: &str = "UPDATE hune_alert_outbox SET attempts = attempts + 1, last_attempt_at = $2
 WHERE id = $1::text::uuid AND status = 'pending' AND attempts >= 1";
/// The facts of the answer of an attempt (26.13 rule 6, 28.9 rules 6 and 7).
const W_SEND_FACTS: &str = "UPDATE hune_alert_outbox SET last_status = $2, remote_code = $3, targets = $4
 WHERE id = $1::text::uuid AND attempts >= 1";
const W_INSERT_TRANSITION: &str = "INSERT INTO hune_alert_transitions (id, incident_id, happened_at, kind, series_key,
       channel, message_id, detail)
  SELECT u.id::uuid, u.incident_id::uuid, u.happened_at, u.kind, u.series_key, u.channel, u.message_id::uuid, u.detail
    FROM unnest($1::text[], $2::text[], $3::timestamptz[], $4::text[], $5::text[], $6::text[], $7::text[], $8::text[])
      AS u(id, incident_id, happened_at, kind, series_key, channel, message_id, detail)";
const W_INSERT_VALUE: &str = "INSERT INTO hune_alert_values (uid, run_at, series_key, input_value, level)
  SELECT $1::text, u.* FROM unnest($2::timestamptz[], $3::text[], $4::float8[], $5::text[])
    AS u(run_at, series_key, input_value, level)";
const W_PUT_RUN: &str = "INSERT INTO hune_alert_runs (uid, etag, last_run_at, duration_ms, class, code, ref, reason,
       effect, last_decided_at, failing_since, items, in_breach, firing, clearing, worst_key, worst_value,
       worst_level, next_run_at, instance)
  VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20::text::uuid)
  ON CONFLICT (uid) DO UPDATE SET etag = EXCLUDED.etag, last_run_at = EXCLUDED.last_run_at,
       duration_ms = EXCLUDED.duration_ms, class = EXCLUDED.class, code = EXCLUDED.code, ref = EXCLUDED.ref,
       reason = EXCLUDED.reason, effect = EXCLUDED.effect, last_decided_at = EXCLUDED.last_decided_at,
       failing_since = EXCLUDED.failing_since, items = EXCLUDED.items, in_breach = EXCLUDED.in_breach,
       firing = EXCLUDED.firing, clearing = EXCLUDED.clearing, worst_key = EXCLUDED.worst_key,
       worst_value = EXCLUDED.worst_value, worst_level = EXCLUDED.worst_level, next_run_at = EXCLUDED.next_run_at,
       instance = EXCLUDED.instance";
const W_REMOVE_RUN: &str = "DELETE FROM hune_alert_runs WHERE uid = $1";
const W_INSERT_RUN_LOG: &str = "INSERT INTO hune_alert_run_log (uid, run_at, duration_ms, class, code, ref, effect)
  VALUES ($1, $2, $3, $4, $5, $6, $7)";

// ------------------------------------------------------------------ the lock session

/// The result of one try of the lock (26.10 rules 3 and 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockTry {
    /// `false`: another session holds the lock. The pod is a follower.
    Follower,
    /// `true`, and `pg_locks` grants the lock to the backend of the statement. The pod is the leader.
    Granted {
        /// The pid of the backend that holds the lock.
        pid: i32,
    },
    /// `true`, but `pg_locks` does not grant the lock to the backend of the statement: a pooler is in front of the
    /// server (`alerting.leader.refused`, `lock_not_granted`).
    NotGranted,
}

/// The lock session: one dedicated connection of the application role (26.10 rule 1). It is not in the pool and does
/// not count in `max_connections`. Hune opens its TCP socket and keeps a second descriptor of it (26.10 rule 2). A
/// drop or a close shuts the socket down and stops the connection task, and the server then frees the lock.
pub struct LockSession {
    client: tokio_postgres::Client,
    task: tokio::task::JoinHandle<()>,
    socket: Arc<socket2::Socket>,
    statements: HashMap<&'static str, Statement>,
    pid: Option<i32>,
    block: StateBlock,
}

impl Drop for LockSession {
    fn drop(&mut self) {
        self.end_handle().end();
    }
}

/// A handle that ends a lock session from any thread: the watchdog of 26.10 rule 12 uses it. It shuts the TCP socket
/// down through the second descriptor, so the end needs no worker of the async runtime. The server reads the end of
/// the connection, also through TLS, ends the session and frees the lock. The handle also stops the connection task.
#[derive(Clone)]
pub struct SessionEnd {
    socket: Arc<socket2::Socket>,
    task: tokio::task::AbortHandle,
}

impl SessionEnd {
    /// Ends the session. The call does not wait, and a second call changes nothing.
    pub fn end(&self) {
        // A socket that is already shut down, or that the server closed, gives an error: the session has ended.
        let _ = self.socket.shutdown(std::net::Shutdown::Both);
        self.task.abort();
    }
}

/// An error of the connect of the lock session that has no SQLSTATE: the network, the socket or the server role.
fn connect_error(text: &str) -> StateError {
    StateError::Db {
        sqlstate: None,
        message: conn::escape(&format!("error connecting to server: {text}")),
        broken: true,
    }
}

/// Opens the TCP socket of a lock session to one address with the settings that `tokio-postgres` gives to the
/// sockets that it opens (5.23): the connect timeout, `TCP_NODELAY`, the keepalive and `TCP_USER_TIMEOUT`. It gives
/// the stream and a second descriptor of the socket.
async fn open_socket(addr: std::net::SocketAddr, opts: &PgOptions) -> R<(tokio::net::TcpStream, socket2::Socket)> {
    let stream = match tokio::time::timeout(opts.connect_timeout, tokio::net::TcpStream::connect(addr)).await {
        Ok(Ok(stream)) => stream,
        Ok(Err(e)) => return Err(connect_error(&e.to_string())),
        Err(_) => return Err(connect_error("connection timed out")),
    };
    let set = |what: &str, r: std::io::Result<()>| r.map_err(|e| connect_error(&format!("{what}: {e}")));
    set("TCP_NODELAY", stream.set_nodelay(true))?;
    let sock = socket2::SockRef::from(&stream);
    set("TCP_USER_TIMEOUT", sock.set_tcp_user_timeout(Some(conn::TCP_USER_TIMEOUT)))?;
    let keepalive = socket2::TcpKeepalive::new()
        .with_time(conn::KEEPALIVE_IDLE)
        .with_interval(conn::KEEPALIVE_INTERVAL)
        .with_retries(conn::KEEPALIVE_RETRIES);
    set("SO_KEEPALIVE", sock.set_tcp_keepalive(&keepalive))?;
    let second = sock.try_clone().map_err(|e| connect_error(&format!("a second descriptor of the socket: {e}")))?;
    Ok((stream, second))
}

fn params<'a>(p: &'a [&'a (dyn ToSql + Sync)]) -> &'a [&'a (dyn ToSql + Sync)] {
    p
}

impl LockSession {
    /// Opens the session with the settings of 5.23 of the block, `application_name` = `hune-alerting`, the batch of
    /// 5.23 item 1 and the settings of 26.10 rule 2. Hune opens the TCP socket itself (26.10 rule 12): it tries each
    /// address of the host in turn, as `tokio-postgres` does, and it refuses a server that does not allow writes, as
    /// `target_session_attrs` = `read-write` does (5.23).
    pub async fn connect(opts: &PgOptions, block: StateBlock) -> R<LockSession> {
        let tls = conn::build_tls(&opts.sslmode).map_err(|e| StateError::Db {
            sqlstate: None,
            message: block.text(&e.message),
            broken: true,
        })?;
        let mut cfg = conn::build_config(opts);
        cfg.application_name(LOCK_SESSION_NAME);
        let addrs = tokio::net::lookup_host((opts.host.as_str(), opts.port))
            .await
            .map_err(|e| connect_error(&format!("{}: {e}", opts.host)))?;
        let mut last = None;
        for addr in addrs {
            match LockSession::connect_to(addr, opts, &cfg, &tls, block).await {
                Ok(session) => return Ok(session),
                Err(e) => last = Some(e),
            }
        }
        Err(last.unwrap_or_else(|| connect_error(&format!("{}: no address", opts.host))))
    }

    /// Opens the session on one address of the host.
    async fn connect_to(
        addr: std::net::SocketAddr,
        opts: &PgOptions,
        cfg: &tokio_postgres::Config,
        tls: &Tls,
        block: StateBlock,
    ) -> R<LockSession> {
        let (stream, second) = open_socket(addr, opts).await?;
        let (client, task) = match tls {
            Tls::None => {
                let (client, connection) = cfg.connect_raw(stream, NoTls).await.map_err(|e| StateError::db(&e))?;
                (client, tokio::spawn(async move { drop(connection.await) }))
            }
            Tls::Rustls(t) => {
                let mut make = t.clone();
                let Ok(tls) = MakeTlsConnect::<tokio::net::TcpStream>::make_tls_connect(&mut make, &opts.host);
                let (client, connection) = cfg.connect_raw(stream, tls).await.map_err(|e| StateError::db(&e))?;
                (client, tokio::spawn(async move { drop(connection.await) }))
            }
        };
        let session =
            LockSession { client, task, socket: Arc::new(second), statements: HashMap::new(), pid: None, block };
        // `target_session_attrs` = `read-write` checks only the connections that `tokio-postgres` opens.
        let read_only =
            session.client.simple_query("SHOW transaction_read_only").await.map_err(|e| StateError::db(&e))?;
        let on = read_only.iter().any(|m| matches!(m, SimpleQueryMessage::Row(r) if r.get(0) == Some("on")));
        if on {
            return Err(connect_error("the server does not allow writes"));
        }
        let batch = format!("{}; {LOCK_SESSION_SETTINGS}", conn::session_batch(opts));
        session.client.batch_execute(&batch).await.map_err(|e| StateError::db(&e))?;
        Ok(session)
    }

    /// Tells if the connection ended: the connection task stopped or the client is closed (26.10 rule 9).
    pub fn is_closed(&self) -> bool {
        self.client.is_closed() || self.task.is_finished()
    }

    /// A handle that ends the session from any thread, also when no worker of the async runtime is free: the watchdog
    /// of 26.10 rule 12 uses it.
    pub fn end_handle(&self) -> SessionEnd {
        SessionEnd { socket: self.socket.clone(), task: self.task.abort_handle() }
    }

    /// Closes the session: the socket shuts down, the connection task stops, and the server frees the lock (26.10 rule
    /// 13).
    pub fn close(&mut self) {
        self.end_handle().end();
        self.pid = None;
    }

    /// Reads the counts of the gauges of 26.20 that the state gives, outside a transaction. `now` is the time of
    /// the read: a row with `due_at` after it is not due.
    pub async fn gauges(&mut self, now: SystemTime) -> R<Gauges> {
        let st = self.statement(G1).await?;
        let row = self.client.query_one(&st, &[&now]).await.map_err(|e| StateError::db(&e))?;
        let count = |i: usize| -> R<u64> { Ok(get::<i64>(&row, i)?.unsigned_abs()) };
        Ok(Gauges {
            firing: count(0)?,
            error: count(1)?,
            members: count(2)?,
            pending: count(3)?,
            oldest_due: get::<Option<SystemTime>>(&row, 4)?.map(from_system),
        })
    }

    /// Sends a statement on the session outside the leader code: the tests of the fence use it (5.33 item 3).
    #[cfg(any(test, feature = "conformance"))]
    pub async fn test_statement(&self, sql: &str) -> R<()> {
        self.client.batch_execute(sql).await.map_err(|e| StateError::db(&e))
    }

    /// The settings of the TCP socket of the session, read from the socket: `TCP_NODELAY`, `SO_KEEPALIVE`, the idle
    /// time, the interval and the probes of the keepalive, and `TCP_USER_TIMEOUT`. The tests of 26.10 rule 2 read
    /// them (5.33 item 3).
    #[cfg(any(test, feature = "conformance"))]
    #[allow(clippy::type_complexity)]
    pub fn socket_settings(
        &self,
    ) -> std::io::Result<(bool, bool, std::time::Duration, std::time::Duration, u32, Option<std::time::Duration>)> {
        let s = &self.socket;
        Ok((
            s.tcp_nodelay()?,
            s.keepalive()?,
            s.tcp_keepalive_time()?,
            s.tcp_keepalive_interval()?,
            s.tcp_keepalive_retries()?,
            s.tcp_user_timeout()?,
        ))
    }

    /// The pid of the backend that holds the lock, after a granted try.
    pub fn pid(&self) -> Option<i32> {
        self.pid
    }

    /// The block of the state database.
    pub fn block(&self) -> StateBlock {
        self.block
    }

    async fn statement(&mut self, sql: &'static str) -> R<Statement> {
        if let Some(s) = self.statements.get(sql) {
            return Ok(s.clone());
        }
        let s = self.client.prepare(sql).await.map_err(|e| StateError::db(&e))?;
        self.statements.insert(sql, s.clone());
        Ok(s)
    }

    /// Reads the version row (P32) on this session and checks the window of the binary (26.1a rule 12, 5.30). A
    /// schema outside the window gives `Refused`, with the keys of the block. A failure of the read is `Temporary`.
    pub async fn check_window(&mut self) -> Result<(), SchemaError> {
        let block = self.block;
        let read = match self.statement(sql::P32).await {
            Ok(st) => self.client.query_opt(&st, &[]).await,
            Err(StateError::Db { sqlstate, message, .. }) => {
                return Err(block.schema_error(SchemaError {
                    kind: super::SchemaErrorKind::Temporary,
                    key: "storage.postgres.host",
                    message: format!("storage.postgres: the schema check failed: {message}"),
                    sqlstate,
                }));
            }
            Err(other) => {
                return Err(block.schema_error(SchemaError {
                    kind: super::SchemaErrorKind::Temporary,
                    key: "storage.postgres.host",
                    message: format!("storage.postgres: the schema check failed: {other}"),
                    sqlstate: None,
                }));
            }
        };
        let (found, reader) = match read {
            Ok(None) => (0, None),
            Ok(Some(row)) => match (row.try_get::<_, i32>(0), row.try_get::<_, Option<i32>>(1)) {
                (Ok(n), Ok(k)) => (n, k),
                _ => (0, None),
            },
            Err(e) => return Err(block.schema_error(super::version_read_failure(&e))),
        };
        super::window_verdict(found, reader, SCHEMA_VERSION).map_err(|e| block.schema_error(e))
    }

    /// One try of the lock (26.10 rules 3 and 4). After `true`, the fence statement checks that `pg_locks` grants
    /// the lock to the pid of the same statement.
    pub async fn try_lock(&mut self) -> R<LockTry> {
        let st = self.statement(L1).await?;
        let row = self.client.query_one(&st, params(&[&LEADER_LOCK_KEY])).await.map_err(|e| StateError::db(&e))?;
        let got: bool = row.try_get(0).map_err(|e| StateError::db(&e))?;
        let pid: i32 = row.try_get(1).map_err(|e| StateError::db(&e))?;
        if !got {
            return Ok(LockTry::Follower);
        }
        let st = self.statement(L2).await?;
        let row =
            self.client.query_one(&st, params(&[&pid, &LEADER_LOCK_KEY])).await.map_err(|e| StateError::db(&e))?;
        if row.try_get::<_, Option<bool>>(0).map_err(|e| StateError::db(&e))? == Some(true) {
            self.pid = Some(pid);
            Ok(LockTry::Granted { pid })
        } else {
            Ok(LockTry::NotGranted)
        }
    }

    /// The fence statement outside a transaction: the check of 26.10 rule 9. `Fence` when the session does not hold
    /// the lock.
    pub async fn check(&mut self) -> R<()> {
        let pid = self.pid.ok_or(StateError::Fence)?;
        let st = self.statement(L2).await?;
        let row =
            self.client.query_one(&st, params(&[&pid, &LEADER_LOCK_KEY])).await.map_err(|e| StateError::db(&e))?;
        if row.try_get::<_, Option<bool>>(0).map_err(|e| StateError::db(&e))? == Some(true) {
            Ok(())
        } else {
            Err(StateError::Fence)
        }
    }

    /// Sends `pg_advisory_unlock` (26.18 rule 3). The caller closes the session after it.
    pub async fn unlock(&mut self) -> R<()> {
        let st = self.statement(L3).await?;
        self.client.query_one(&st, params(&[&LEADER_LOCK_KEY])).await.map_err(|e| StateError::db(&e))?;
        self.pid = None;
        Ok(())
    }

    /// Starts one transaction at the level `READ COMMITTED` and sends the fence statement (26.10 rule 11, 26.12).
    /// A false fence rolls the transaction back and gives `Fence`.
    pub async fn begin(&mut self) -> R<StateTx<'_>> {
        let pid = self.pid.ok_or(StateError::Fence)?;
        // The statements are prepared before the transaction, so a failed prepare never leaves a transaction open.
        let fence = self.statement(L2).await?;
        let LockSession { client, statements, .. } = self;
        let tx = client
            .build_transaction()
            .isolation_level(IsolationLevel::ReadCommitted)
            .start()
            .await
            .map_err(|e| StateError::db(&e))?;
        let row = tx.query_one(&fence, params(&[&pid, &LEADER_LOCK_KEY])).await.map_err(|e| StateError::db(&e))?;
        if row.try_get::<_, Option<bool>>(0).map_err(|e| StateError::db(&e))? != Some(true) {
            // The drop of the transaction sends ROLLBACK.
            return Err(StateError::Fence);
        }
        Ok(StateTx { tx, statements })
    }
}

// ------------------------------------------------------------------ one transaction

/// `WRITE_BATCH_ROWS` (26.2): the most rows of one statement of a batch of [`StateTx::apply`]. One statement of a
/// batch holds the rows of one table, so a run of `MAX_SERIES_ROWS_FACTOR` x 10,000 series sends some tens of
/// statements, and each one stays short under the `statement_timeout` of the lock session (5.23).
const WRITE_BATCH_ROWS: usize = 1_000;

/// The key of the row of a write that [`StateTx::apply`] sends in a batch. Each variant is one kind of write.
#[derive(Debug, PartialEq, Eq, Hash)]
enum BatchKey<'a> {
    PutSeries(&'static str, &'a str),
    RemoveSeries(&'static str, &'a str),
    PutMember(RowId, &'a str),
    Transition(RowId),
    Value(i64, &'a str),
}

fn batch_key(w: &Write) -> Option<BatchKey<'_>> {
    Some(match w {
        Write::PutSeries(s) => BatchKey::PutSeries(s.kind.as_str(), &s.key),
        Write::RemoveSeries { kind, key } => BatchKey::RemoveSeries(kind.as_str(), key),
        Write::PutMember(m) => BatchKey::PutMember(m.incident, &m.key),
        Write::InsertTransition(t) => BatchKey::Transition(t.id),
        Write::InsertValue(v) => BatchKey::Value(v.at.as_millis(), &v.key),
        _ => return None,
    })
}

/// The writes at the start of `writes` that go in one statement: the writes of one kind of [`BatchKey`] that follow
/// each other, at most `WRITE_BATCH_ROWS`, up to the first key that comes a second time. With no key two times, one
/// statement gives the same rows as one statement for each write in the order of the list, or an error of the same
/// SQLSTATE class (26.12 rule 4). 0 when the first write has no batch.
fn batch_len(writes: &[Write]) -> usize {
    let mut keys: HashSet<BatchKey<'_>> = HashSet::new();
    let mut kind = None;
    for w in writes.iter().take(WRITE_BATCH_ROWS) {
        let Some(key) = batch_key(w) else { break };
        let this = std::mem::discriminant(&key);
        if *kind.get_or_insert(this) != this || !keys.insert(key) {
            break;
        }
    }
    keys.len()
}

/// One transaction of the leader on the lock session. The drop without [`StateTx::commit`] sends `ROLLBACK`.
pub struct StateTx<'a> {
    tx: tokio_postgres::Transaction<'a>,
    statements: &'a mut HashMap<&'static str, Statement>,
}

/// The counts of the gauges of 26.20 that the state gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gauges {
    /// The open incidents of the kind `firing`.
    pub firing: u64,
    /// The open incidents of the kind `error`.
    pub error: u64,
    /// The members of the open incidents that did not leave.
    pub members: u64,
    /// The rows in the status `pending`.
    pub pending: u64,
    /// The oldest due time of a `pending` row that is due.
    pub oldest_due: Option<UtcMillis>,
}

/// One run row at the start of a leader (26.11 rule 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRow {
    /// The uid of the alert.
    pub uid: String,
    /// The etag of the version of the last run or check.
    pub etag: Etag,
    /// The next due time.
    pub next_run_at: UtcMillis,
}

/// A row of the outbox that the dispatcher reads (26.13): the row, the uid of the alert of its incident, and its frozen
/// text after its first attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueRow {
    /// The row.
    pub row: OutboxRow,
    /// The uid of the alert of the incident.
    pub uid: String,
    /// The column `body`.
    pub body: Option<String>,
}

/// The waits that give the longest wait of a `pending` row (25.10, 28.9): the bound of 26.13 rule 10.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowWaits {
    /// `alerting.group_window`: the wait of a `raised` row, of a `recovered` row and of an `opened` row of step 1.
    pub group_window_ms: u64,
    /// The longest `after` of an escalation step after the first (22.2).
    pub max_after_ms: u64,
    /// The waits of `NOTIFY_BACKOFF` after the attempts 1 to 5.
    pub backoff_ms: [u64; 5],
}

/// What the checks at render of 26.13 read for one row.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderRows {
    /// The incident of the row, open or closed.
    pub incident: Incident,
    /// Its members, open and left.
    pub members: Vec<Member>,
    /// The series rows of the alert.
    pub series: Vec<SeriesRow>,
    /// The pairs of the incident, with their `opened`, `pending` and `sent` rows.
    pub pairs: Vec<PairRows>,
    /// The silences of the alert and of its folder that are active at the render.
    pub silences: Vec<Silence>,
}

impl StateTx<'_> {
    async fn statement(&mut self, sql: &'static str) -> R<Statement> {
        if let Some(s) = self.statements.get(sql) {
            return Ok(s.clone());
        }
        let s = self.tx.prepare(sql).await.map_err(|e| StateError::db(&e))?;
        self.statements.insert(sql, s.clone());
        Ok(s)
    }

    async fn q(&mut self, sql: &'static str, p: &[&(dyn ToSql + Sync)]) -> R<Vec<Row>> {
        let st = self.statement(sql).await?;
        self.tx.query(&st, p).await.map_err(|e| StateError::db(&e))
    }

    async fn x(&mut self, sql: &'static str, p: &[&(dyn ToSql + Sync)]) -> R<u64> {
        let st = self.statement(sql).await?;
        self.tx.execute(&st, p).await.map_err(|e| StateError::db(&e))
    }

    /// Like [`StateTx::x`], for a statement that MUST change one row: a key of the machine that the transaction
    /// does not find is a change outside the leader.
    async fn x1(&mut self, sql: &'static str, p: &[&(dyn ToSql + Sync)], what: &str) -> R<()> {
        match self.x(sql, p).await? {
            1 => Ok(()),
            n => Err(StateError::Corrupt(format!("{what}: the statement changed {n} rows, not 1"))),
        }
    }

    /// Commits the transaction. An error here has an unknown outcome (26.12 rule 2).
    pub async fn commit(self) -> R<()> {
        self.tx.commit().await.map_err(|e| StateError::db(&e))
    }

    /// Reads the stored state of one alert (26.12 step 1): its run row, its series rows, its open incidents by
    /// `open_key`, their members, their pairs, and the `opened` and `pending` rows of the pairs.
    pub async fn read_alert(&mut self, uid: &str) -> R<AlertState> {
        let run = match self.q(S1, &[&uid]).await?.first() {
            Some(row) => Some(run_record(row)?),
            None => None,
        };
        let series = self.q(S2, &[&uid]).await?.iter().map(series_row).collect::<R<Vec<_>>>()?;
        let keys = vec![format!("{uid}|firing"), format!("{uid}|error")];
        let incidents = self.q(S3, &[&keys]).await?.iter().map(incident_row).collect::<R<Vec<_>>>()?;
        let ids: Vec<String> = incidents.iter().map(|i| id_text(i.id)).collect();
        let mut open: Vec<OpenIncident> = incidents
            .into_iter()
            .map(|incident| OpenIncident { incident, members: Vec::new(), pairs: Vec::new() })
            .collect();
        if !ids.is_empty() {
            for row in self.q(S4, &[&ids]).await? {
                let m = member_row(&row)?;
                if let Some(oi) = open.iter_mut().find(|o| o.incident.id == m.incident) {
                    oi.members.push(m);
                }
            }
            for row in self.q(S5, &[&ids]).await? {
                let p = pair_row(&row)?;
                if let Some(oi) = open.iter_mut().find(|o| o.incident.id == p.incident) {
                    oi.pairs.push(PairRows { pair: p, rows: Vec::new() });
                }
            }
            for row in self.q(S6, &[&ids]).await? {
                let r = outbox_row(&row)?;
                let pair = open
                    .iter_mut()
                    .find(|o| o.incident.id == r.incident)
                    .and_then(|o| o.pairs.iter_mut().find(|p| p.pair.channel == r.channel));
                match pair {
                    Some(p) => p.rows.push(r),
                    None => return Err(StateError::Corrupt("an outbox row has no pair".to_owned())),
                }
            }
        }
        Ok(AlertState { run, series, incidents: open })
    }

    /// Sends the writes of the machine for one alert, in the order of the list (26.12). The writes of the series rows,
    /// the member rows, the transitions and the values that follow each other in the list go in batches of at most
    /// `WRITE_BATCH_ROWS` rows, one statement each (see [`batch_len`]). Thus the statements of one run do not grow
    /// with its series, and the transaction holds the lock session for a short time (26.10 rule 7).
    pub async fn apply(&mut self, uid: &str, writes: &[Write]) -> R<()> {
        let mut rest = writes;
        while let Some(first) = rest.first() {
            let n = batch_len(rest);
            if n == 0 {
                self.apply_one(uid, first).await?;
                rest = &rest[1..];
            } else {
                self.apply_batch(uid, &rest[..n]).await?;
                rest = &rest[n..];
            }
        }
        Ok(())
    }

    /// Sends one batch of [`batch_len`]: the writes of one kind, with no row key two times.
    async fn apply_batch(&mut self, uid: &str, batch: &[Write]) -> R<()> {
        match batch.first() {
            Some(Write::PutSeries(_)) => {
                let rows: Vec<&SeriesRow> =
                    batch.iter().filter_map(|w| if let Write::PutSeries(s) = w { Some(s) } else { None }).collect();
                let failures: Vec<_> = rows.iter().map(|s| failure_columns(s.failure.as_ref())).collect();
                self.x(
                    W_PUT_SERIES,
                    &[
                        &uid,
                        &rows.iter().map(|s| s.kind.as_str()).collect::<Vec<_>>(),
                        &rows.iter().map(|s| s.key.as_str()).collect::<Vec<_>>(),
                        &rows.iter().map(|s| s.state.as_str()).collect::<Vec<_>>(),
                        &rows.iter().map(|s| s.level.as_str()).collect::<Vec<_>>(),
                        &rows.iter().map(|s| to_system(s.breach_since)).collect::<Vec<_>>(),
                        &rows.iter().map(|s| s.clear_since.map(to_system)).collect::<Vec<_>>(),
                        &rows.iter().map(|s| s.last_value).collect::<Vec<_>>(),
                        &failures.iter().map(|f| f.0).collect::<Vec<_>>(),
                        &failures.iter().map(|f| f.1).collect::<Vec<_>>(),
                        &failures.iter().map(|f| f.2).collect::<Vec<_>>(),
                    ],
                )
                .await?;
            }
            Some(Write::RemoveSeries { .. }) => {
                let keys: Vec<(&str, &str)> = batch
                    .iter()
                    .filter_map(|w| match w {
                        Write::RemoveSeries { kind, key } => Some((kind.as_str(), key.as_str())),
                        _ => None,
                    })
                    .collect();
                let kinds: Vec<&str> = keys.iter().map(|k| k.0).collect();
                let names: Vec<&str> = keys.iter().map(|k| k.1).collect();
                // Each key is one row (the batch holds no key two times): each row MUST be there.
                let n = self.x(W_REMOVE_SERIES, &[&uid, &kinds, &names]).await?;
                if n != keys.len() as u64 {
                    let m = keys.len();
                    return Err(StateError::Corrupt(format!(
                        "remove series rows: the statement changed {n} rows, not {m}"
                    )));
                }
            }
            Some(Write::PutMember(_)) => {
                let rows: Vec<&Member> =
                    batch.iter().filter_map(|w| if let Write::PutMember(m) = w { Some(m) } else { None }).collect();
                let failures: Vec<_> = rows.iter().map(|m| failure_columns(m.failure.as_ref())).collect();
                self.x(
                    W_PUT_MEMBER,
                    &[
                        &rows.iter().map(|m| id_text(m.incident)).collect::<Vec<_>>(),
                        &rows.iter().map(|m| m.key.as_str()).collect::<Vec<_>>(),
                        &rows.iter().map(|m| m.level.as_str()).collect::<Vec<_>>(),
                        &rows.iter().map(|m| m.last_value).collect::<Vec<_>>(),
                        &failures.iter().map(|f| f.0).collect::<Vec<_>>(),
                        &failures.iter().map(|f| f.1).collect::<Vec<_>>(),
                        &failures.iter().map(|f| f.2).collect::<Vec<_>>(),
                        &rows.iter().map(|m| to_system(m.joined_at)).collect::<Vec<_>>(),
                        &rows.iter().map(|m| m.left.map(|l| to_system(l.at))).collect::<Vec<_>>(),
                        &rows.iter().map(|m| m.left.map(|l| l.reason.as_str())).collect::<Vec<_>>(),
                    ],
                )
                .await?;
            }
            Some(Write::InsertTransition(_)) => {
                let rows: Vec<&Transition> = batch
                    .iter()
                    .filter_map(|w| if let Write::InsertTransition(t) = w { Some(t) } else { None })
                    .collect();
                self.x(
                    W_INSERT_TRANSITION,
                    &[
                        &rows.iter().map(|t| id_text(t.id)).collect::<Vec<_>>(),
                        &rows.iter().map(|t| id_text(t.incident)).collect::<Vec<_>>(),
                        &rows.iter().map(|t| to_system(t.at)).collect::<Vec<_>>(),
                        &rows.iter().map(|t| t.kind.as_str()).collect::<Vec<_>>(),
                        &rows.iter().map(|t| t.key.as_deref()).collect::<Vec<_>>(),
                        &rows.iter().map(|t| t.channel.as_deref()).collect::<Vec<_>>(),
                        &rows.iter().map(|t| t.message.map(id_text)).collect::<Vec<_>>(),
                        &rows.iter().map(|t| t.detail.as_deref()).collect::<Vec<_>>(),
                    ],
                )
                .await?;
            }
            Some(Write::InsertValue(_)) => {
                let rows: Vec<&StoredValue> =
                    batch.iter().filter_map(|w| if let Write::InsertValue(v) = w { Some(v) } else { None }).collect();
                self.x(
                    W_INSERT_VALUE,
                    &[
                        &uid,
                        &rows.iter().map(|v| to_system(v.at)).collect::<Vec<_>>(),
                        &rows.iter().map(|v| v.key.as_str()).collect::<Vec<_>>(),
                        &rows.iter().map(|v| v.value).collect::<Vec<_>>(),
                        &rows.iter().map(|v| v.level.map(Severity::as_str)).collect::<Vec<_>>(),
                    ],
                )
                .await?;
            }
            Some(_) => return Err(StateError::Unsupported("a write that has no batch")),
            None => {}
        }
        Ok(())
    }

    async fn apply_one(&mut self, uid: &str, w: &Write) -> R<()> {
        match w {
            Write::PutSeries(_)
            | Write::RemoveSeries { .. }
            | Write::PutMember(_)
            | Write::InsertTransition(_)
            | Write::InsertValue(_) => {
                return self.apply_batch(uid, std::slice::from_ref(w)).await;
            }
            Write::InsertIncident(i) => {
                let open_key = format!("{uid}|{}", i.kind.as_str());
                self.x(
                    W_INSERT_INCIDENT,
                    &[&id_text(i.id), &uid, &i.kind.as_str(), &i.level.as_str(), &to_system(i.opened_at), &open_key],
                )
                .await?;
            }
            Write::SetIncidentLevel { incident, level } => {
                self.x1(W_SET_LEVEL, &[&id_text(*incident), &level.as_str()], "set the level of an incident").await?;
            }
            Write::CloseIncident { incident, closed_at } => {
                self.x1(W_CLOSE, &[&id_text(*incident), &to_system(*closed_at)], "close an incident").await?;
            }
            Write::InsertPair(p) => {
                self.x(
                    W_INSERT_PAIR,
                    &[
                        &id_text(p.incident),
                        &p.channel,
                        &i32::from(p.step),
                        &to_system(p.created_at),
                        &p.repeat_from.map(to_system),
                        &int(p.next_seq)?,
                    ],
                )
                .await?;
            }
            Write::SetNextSeq { incident, channel, next_seq } => {
                self.x1(W_SET_NEXT_SEQ, &[&id_text(*incident), channel, &int(*next_seq)?], "set next_seq").await?;
            }
            Write::SetRepeatFrom { incident, channel, repeat_from } => {
                self.x1(
                    W_SET_REPEAT_FROM,
                    &[&id_text(*incident), channel, &to_system(*repeat_from)],
                    "set repeat_from",
                )
                .await?;
            }
            Write::InsertRow(r) => {
                self.x(
                    W_INSERT_ROW,
                    &[
                        &id_text(r.id),
                        &id_text(r.incident),
                        &r.channel,
                        &int(r.seq)?,
                        &r.kind.as_str(),
                        &i32::from(r.step),
                        &r.level.as_str(),
                        &r.word.map(TextEnum::as_str),
                        &r.status.as_str(),
                        &to_system(r.created_at),
                        &to_system(r.due_at),
                        &i32::from(r.attempts),
                        &r.first_attempt_at.map(to_system),
                        &r.last_attempt_at.map(to_system),
                        &r.final_failure,
                        &r.detail,
                        &r.finished_at.map(to_system),
                    ],
                )
                .await?;
            }
            Write::EndRow { row, status, detail, finished_at, final_failure } => {
                self.x1(
                    W_END_ROW,
                    &[&id_text(*row), &status.as_str(), detail, &to_system(*finished_at), final_failure],
                    "end a pending row",
                )
                .await?;
            }
            Write::SetDue { row, due_at } => {
                self.x1(W_SET_DUE, &[&id_text(*row), &to_system(*due_at)], "set the due time of a row").await?;
            }
            Write::StartAttempt { row, word, level, at, body } => match body {
                // The first attempt freezes the text (26.13 rule 4). A first attempt with no text matches no row of
                // the statement of a retry, so the transaction fails.
                Some(body) => {
                    self.x1(
                        W_START_FIRST,
                        &[&id_text(*row), &to_system(*at), &word.as_str(), &level.as_str(), body],
                        "start the first attempt of a row",
                    )
                    .await?;
                }
                None => {
                    self.x1(W_START_RETRY, &[&id_text(*row), &to_system(*at)], "start a retry of a row").await?;
                }
            },
            Write::SetSendFacts { row, last_status, remote_code, targets } => {
                let status = last_status.map(i32::from);
                let targets = targets.map(int).transpose()?;
                self.x1(W_SEND_FACTS, &[&id_text(*row), &status, remote_code, &targets], "set the send facts").await?;
            }
            Write::PutRunRecord(r) => {
                let worst = r.worst.as_ref();
                self.x(
                    W_PUT_RUN,
                    &[
                        &uid,
                        &r.etag.to_hex(),
                        &to_system(r.last_run_at),
                        &int(r.duration_ms)?,
                        &r.class.as_str(),
                        &r.code,
                        &r.fault_ref,
                        &r.reason,
                        &r.effect.as_str(),
                        &r.last_decided_at.map(to_system),
                        &r.failing_since.map(to_system),
                        &r.items.map(int).transpose()?,
                        &int(r.in_breach)?,
                        &int(r.firing)?,
                        &int(r.clearing)?,
                        &worst.map(|w| w.key.as_str()),
                        &worst.map(|w| w.value),
                        &worst.and_then(|w| w.level).map(Severity::as_str),
                        &to_system(r.next_run_at),
                        &id_text(r.instance),
                    ],
                )
                .await?;
            }
            Write::RemoveRunRecord => {
                self.x1(W_REMOVE_RUN, &[&uid], "remove the run record").await?;
            }
            Write::InsertRunLog(l) => {
                self.x(
                    W_INSERT_RUN_LOG,
                    &[
                        &uid,
                        &to_system(l.run_at),
                        &int(l.duration_ms)?,
                        &l.class.as_str(),
                        &l.code,
                        &l.fault_ref,
                        &l.effect.as_str(),
                    ],
                )
                .await?;
            }
        }
        Ok(())
    }

    /// The bound of the due times (26.13 rule 10): each `pending` row whose `due_at` is later than `now` plus the
    /// longest wait of its row gets `now` plus that wait. A clock that was ahead, or a step back of the clock, makes
    /// such a row. It gives the count of the rows that it moved.
    pub async fn bound_due_times(&mut self, now: UtcMillis, waits: &RowWaits) -> R<u64> {
        let ms = |v: u64| i64::try_from(v).unwrap_or(i64::MAX);
        let backoff: Vec<i64> = waits.backoff_ms.iter().map(|w| ms(*w)).collect();
        let (window, after) = (ms(waits.group_window_ms), ms(waits.max_after_ms));
        self.x(D8, &[&to_system(now), &window, &backoff, &after]).await
    }

    /// The rows that are due at `now` (26.13 rules 1 and 2): at most `limit` rows, one for each pair.
    pub async fn due_rows(&mut self, now: UtcMillis, limit: i64) -> R<Vec<DueRow>> {
        self.q(D1, &[&to_system(now), &limit]).await?.iter().map(due_row).collect()
    }

    /// One row of the outbox with the uid of its incident and its text, or `None`.
    pub async fn outbox_row(&mut self, id: RowId) -> R<Option<DueRow>> {
        self.q(D2, &[&id_text(id)]).await?.first().map(due_row).transpose()
    }

    /// What the checks at render of 26.13 read for the row `row` of the alert `uid`, whose folder at the render is
    /// `folder`: the incident, its members, the series rows of the alert, the pairs of the incident with their
    /// `opened`, `pending` and `sent` rows, and the silences of the alert and of the folder that are active at `now`.
    pub async fn render_rows(&mut self, row: &OutboxRow, uid: &str, folder: &str, now: UtcMillis) -> R<RenderRows> {
        let id = id_text(row.incident);
        let incident = match self.q(D3, &[&id]).await?.first() {
            Some(r) => closed_incident_row(r)?,
            None => return Err(StateError::Corrupt("an outbox row has no incident".to_owned())),
        };
        let ids = vec![id.clone()];
        let members = self.q(S4, &[&ids]).await?.iter().map(member_row).collect::<R<Vec<_>>>()?;
        let series = self.q(S2, &[&uid]).await?.iter().map(series_row).collect::<R<Vec<_>>>()?;
        let mut pairs: Vec<PairRows> = self
            .q(S5, &[&ids])
            .await?
            .iter()
            .map(|r| Ok(PairRows { pair: pair_row(r)?, rows: Vec::new() }))
            .collect::<R<_>>()?;
        for r in self.q(D4, &[&id]).await? {
            let o = outbox_row(&r)?;
            match pairs.iter_mut().find(|p| p.pair.channel == o.channel) {
                Some(p) => p.rows.push(o),
                None => return Err(StateError::Corrupt("an outbox row has no pair".to_owned())),
            }
        }
        let silences = self
            .q(D5, &[&uid, &folder, &to_system(now)])
            .await?
            .iter()
            .map(|r| {
                Ok(Silence {
                    uid: get(r, 0)?,
                    folder: get(r, 1)?,
                    series_key: get(r, 2)?,
                    starts_at: time(r, 3)?,
                    ends_at: time(r, 4)?,
                    cancelled: get(r, 5)?,
                })
            })
            .collect::<R<Vec<_>>>()?;
        Ok(RenderRows { incident, members, series, pairs, silences })
    }

    /// The open incidents whose pairs the repeat timer can reach at `now` (25.12, 26.13 rule 8), with their pairs and
    /// the `opened` and `pending` rows of the pairs. At most `limit` pairs lead to an incident. `interval_ms` is
    /// `alerting.repeat_interval`.
    pub async fn repeat_candidates(
        &mut self,
        now: UtcMillis,
        interval_ms: i64,
        limit: i64,
    ) -> R<Vec<(Incident, Vec<PairRows>)>> {
        let edge = UtcMillis::from_millis(now.as_millis().saturating_sub(interval_ms));
        let mut ids: Vec<String> =
            self.q(D6, &[&to_system(edge), &limit]).await?.iter().map(|r| get(r, 0)).collect::<R<_>>()?;
        ids.sort();
        ids.dedup();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let incidents = self.q(D7, &[&ids]).await?.iter().map(closed_incident_row).collect::<R<Vec<_>>>()?;
        let mut out: Vec<(Incident, Vec<PairRows>)> = incidents.into_iter().map(|i| (i, Vec::new())).collect();
        for r in self.q(S5, &[&ids]).await? {
            let p = pair_row(&r)?;
            if let Some((_, pairs)) = out.iter_mut().find(|(i, _)| i.id == p.incident) {
                pairs.push(PairRows { pair: p, rows: Vec::new() });
            }
        }
        for r in self.q(S6, &[&ids]).await? {
            let o = outbox_row(&r)?;
            let pair = out
                .iter_mut()
                .find(|(i, _)| i.id == o.incident)
                .and_then(|(_, pairs)| pairs.iter_mut().find(|p| p.pair.channel == o.channel));
            if let Some(p) = pair {
                p.rows.push(o);
            }
        }
        Ok(out)
    }

    /// The run rows of all alerts (26.11 rule 1).
    pub async fn run_rows(&mut self) -> R<Vec<RunRow>> {
        self.q(S7, &[])
            .await?
            .iter()
            .map(|row| {
                Ok(RunRow {
                    uid: get(row, 0)?,
                    etag: etag(&get::<String>(row, 1)?)?,
                    next_run_at: from_system(get(row, 2)?),
                })
            })
            .collect()
    }

    /// The uids that hold state: a run row, a series row or an open incident (26.11 rule 2, 25.14 rule 12).
    pub async fn uids_with_state(&mut self) -> R<Vec<String>> {
        self.q(S8, &[]).await?.iter().map(|row| get(row, 0)).collect()
    }

    /// The number of the open incidents.
    pub async fn open_incidents(&mut self) -> R<u64> {
        let rows = self.q(S9, &[]).await?;
        let n: i64 = rows.first().map(|r| get(r, 0)).transpose()?.unwrap_or(0);
        Ok(n.unsigned_abs())
    }

    /// Runs one delete batch of a rule of 26.9 and gives the rows that it deleted: the rows of the table of the rule,
    /// or the incidents for [`RetentionRule::Incidents`]. `cutoff` is the time `now` minus the key of the rule;
    /// [`RetentionRule::PairRows`] has no key and ignores it.
    pub async fn retention_batch(&mut self, rule: RetentionRule, cutoff: SystemTime, batch: i64) -> R<u64> {
        match rule {
            RetentionRule::Values => self.x(D_VALUES, &[&cutoff, &batch]).await,
            RetentionRule::RunLog => self.x(D_RUN_LOG, &[&cutoff, &batch]).await,
            RetentionRule::Transitions => self.x(D_TRANSITIONS, &[&cutoff, &batch]).await,
            RetentionRule::Silences => self.x(D_SILENCES, &[&cutoff, &batch]).await,
            RetentionRule::PairRows => self.x(D_PAIR_ROWS, &[&MAX_PAIR_REPEAT_ROWS, &batch]).await,
            RetentionRule::Incidents => {
                let ids: Vec<String> =
                    self.q(D_INCIDENTS_PICK, &[&cutoff, &batch]).await?.iter().map(|r| get(r, 0)).collect::<R<_>>()?;
                if ids.is_empty() {
                    return Ok(0);
                }
                self.x(D_INCIDENT_TRANSITIONS, &[&ids]).await?;
                self.x(D_INCIDENT_ROWS, &[&ids]).await?;
                self.x(D_INCIDENT_PAIRS, &[&ids]).await?;
                self.x(D_INCIDENT_MEMBERS, &[&ids]).await?;
                self.x(D_INCIDENTS, &[&ids]).await
            }
        }
    }

    /// The time of the oldest row of the table of a rule, with the index of 26.8: `run_at`, `happened_at`,
    /// `closed_at` or `ends_at`. `None` for an empty table and for [`RetentionRule::PairRows`].
    pub async fn oldest(&mut self, rule: RetentionRule) -> R<Option<UtcMillis>> {
        let sql = match rule {
            RetentionRule::Values => O_VALUES,
            RetentionRule::RunLog => O_RUN_LOG,
            RetentionRule::Transitions => O_TRANSITIONS,
            RetentionRule::Incidents => O_INCIDENTS,
            RetentionRule::Silences => O_SILENCES,
            RetentionRule::PairRows => return Ok(None),
        };
        let rows = self.q(sql, &[]).await?;
        let t: Option<SystemTime> = rows.first().map(|r| get::<Option<SystemTime>>(r, 0)).transpose()?.flatten();
        Ok(t.map(from_system))
    }
}

// ------------------------------------------------------------------ retention (26.9)

/// The ended `repeat` rows that a pair of an open incident keeps (26.2).
pub const MAX_PAIR_REPEAT_ROWS: i64 = 10;

/// A rule of the table of 26.9.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RetentionRule {
    /// `hune_alert_values`, on `run_at`.
    Values,
    /// `hune_alert_run_log`, on `run_at`.
    RunLog,
    /// `hune_alert_transitions`, on `happened_at`.
    Transitions,
    /// The closed incidents with no `pending` row, on `closed_at`, with their child rows.
    Incidents,
    /// The ended `raised` and `repeat` rows of the pairs of the open incidents: a count, no key.
    PairRows,
    /// `hune_alert_silences`, on the end or the cancel time.
    Silences,
}

impl RetentionRule {
    /// The rules, in the order of the table of 26.9.
    pub const ALL: [RetentionRule; 6] = [
        RetentionRule::Values,
        RetentionRule::RunLog,
        RetentionRule::Transitions,
        RetentionRule::Incidents,
        RetentionRule::PairRows,
        RetentionRule::Silences,
    ];

    /// The value of the label `table` (26.20) and of the field `table` of `alerting.retention` (26.19).
    pub fn table(self) -> &'static str {
        match self {
            RetentionRule::Values => "values",
            RetentionRule::RunLog => "run_log",
            RetentionRule::Transitions => "transitions",
            RetentionRule::Incidents => "incidents",
            RetentionRule::PairRows => "outbox",
            RetentionRule::Silences => "silences",
        }
    }
}

const D_VALUES: &str = "DELETE FROM hune_alert_values WHERE (uid, run_at, series_key) IN (
  SELECT uid, run_at, series_key FROM hune_alert_values WHERE run_at < $1 ORDER BY run_at LIMIT $2)";
const D_RUN_LOG: &str = "DELETE FROM hune_alert_run_log WHERE (uid, run_at) IN (
  SELECT uid, run_at FROM hune_alert_run_log WHERE run_at < $1 ORDER BY run_at LIMIT $2)";
const D_TRANSITIONS: &str = "DELETE FROM hune_alert_transitions WHERE id IN (
  SELECT id FROM hune_alert_transitions WHERE happened_at < $1 ORDER BY happened_at LIMIT $2)";
const D_SILENCES: &str = "DELETE FROM hune_alert_silences WHERE id IN (
  SELECT id FROM hune_alert_silences WHERE LEAST(ends_at, COALESCE(cancelled_at, ends_at)) < $1
   ORDER BY ends_at LIMIT $2)";
/// The ended `raised` and `repeat` rows of the pairs of the open incidents, except the newest ended `raised` row, the
/// newest `sent` row and the newest `$1` ended `repeat` rows of each pair (26.9).
const D_PAIR_ROWS: &str = "WITH open_incidents AS (
  SELECT id FROM hune_alert_incidents WHERE open_key IS NOT NULL
), ranked AS (
  SELECT o.id, o.kind,
         row_number() OVER (PARTITION BY o.incident_id, o.channel, o.kind ORDER BY o.seq DESC) AS n
    FROM hune_alert_outbox o
   WHERE o.incident_id IN (SELECT id FROM open_incidents)
     AND o.kind IN ('raised', 'repeat') AND o.status <> 'pending'
), newest_sent AS (
  SELECT DISTINCT ON (incident_id, channel) id FROM hune_alert_outbox
   WHERE incident_id IN (SELECT id FROM open_incidents) AND status = 'sent'
   ORDER BY incident_id, channel, seq DESC
)
DELETE FROM hune_alert_outbox WHERE id IN (
  SELECT id FROM ranked
   WHERE ((kind = 'raised' AND n > 1) OR (kind = 'repeat' AND n > $1))
     AND id NOT IN (SELECT id FROM newest_sent)
   LIMIT $2)";
/// The closed incidents of one batch: `closed_at` older than the key and no `pending` row (26.9).
const D_INCIDENTS_PICK: &str = "SELECT i.id::text FROM hune_alert_incidents i
 WHERE i.closed_at < $1
   AND NOT EXISTS (SELECT 1 FROM hune_alert_outbox o WHERE o.incident_id = i.id AND o.status = 'pending')
 ORDER BY i.closed_at LIMIT $2";
const D_INCIDENT_TRANSITIONS: &str = "DELETE FROM hune_alert_transitions WHERE incident_id = ANY($1::text[]::uuid[])";
const D_INCIDENT_ROWS: &str = "DELETE FROM hune_alert_outbox WHERE incident_id = ANY($1::text[]::uuid[])";
const D_INCIDENT_PAIRS: &str = "DELETE FROM hune_alert_incident_channels WHERE incident_id = ANY($1::text[]::uuid[])";
const D_INCIDENT_MEMBERS: &str = "DELETE FROM hune_alert_members WHERE incident_id = ANY($1::text[]::uuid[])";
const D_INCIDENTS: &str = "DELETE FROM hune_alert_incidents WHERE id = ANY($1::text[]::uuid[])";

const O_VALUES: &str = "SELECT min(run_at) FROM hune_alert_values";
const O_RUN_LOG: &str = "SELECT min(run_at) FROM hune_alert_run_log";
const O_TRANSITIONS: &str = "SELECT min(happened_at) FROM hune_alert_transitions";
const O_INCIDENTS: &str = "SELECT min(closed_at) FROM hune_alert_incidents";
const O_SILENCES: &str = "SELECT min(ends_at) FROM hune_alert_silences";

// ------------------------------------------------------------------ the decoding of the rows

fn get<'a, T: tokio_postgres::types::FromSql<'a>>(row: &'a Row, i: usize) -> R<T> {
    row.try_get(i).map_err(|e| StateError::Corrupt(format!("column {i}: {e}")))
}

fn text_enum<T: TextEnum>(row: &Row, i: usize) -> R<T> {
    let s: String = get(row, i)?;
    T::parse(&s).ok_or_else(|| StateError::Corrupt(format!("column {i}: the value is not in the list")))
}

fn opt_enum<T: TextEnum>(row: &Row, i: usize) -> R<Option<T>> {
    let s: Option<String> = get(row, i)?;
    s.map(|s| T::parse(&s).ok_or_else(|| StateError::Corrupt(format!("column {i}: the value is not in the list"))))
        .transpose()
}

fn time(row: &Row, i: usize) -> R<UtcMillis> {
    Ok(from_system(get(row, i)?))
}

fn opt_time(row: &Row, i: usize) -> R<Option<UtcMillis>> {
    Ok(get::<Option<SystemTime>>(row, i)?.map(from_system))
}

fn uint(row: &Row, i: usize) -> R<u32> {
    let n: i32 = get(row, i)?;
    u32::try_from(n).map_err(|_| StateError::Corrupt(format!("column {i}: a negative count")))
}

fn small(row: &Row, i: usize) -> R<u8> {
    let n: i32 = get(row, i)?;
    u8::try_from(n).map_err(|_| StateError::Corrupt(format!("column {i}: out of range")))
}

fn int(n: u32) -> R<i32> {
    i32::try_from(n).map_err(|_| StateError::Corrupt(format!("the value {n} is above the range of the column")))
}

fn etag(s: &str) -> R<Etag> {
    Etag::parse_hex(s).map_err(|_| StateError::Corrupt("an etag is not 64 hex characters".to_owned()))
}

/// The canonical text of a row id: a UUID in lower-case hexadecimal.
pub fn id_text(id: RowId) -> String {
    let b = id.0;
    let mut s = String::with_capacity(36);
    for (i, byte) in b.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            s.push('-');
        }
        s.push_str(&format!("{byte:02x}"));
    }
    s
}

/// Reads the text of a UUID of the column `id::text`.
pub fn parse_id(s: &str) -> Option<RowId> {
    let hex: String = s.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 || s.len() != 36 {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, item) in out.iter_mut().enumerate() {
        *item = u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(RowId(out))
}

fn row_id(row: &Row, i: usize) -> R<RowId> {
    let s: String = get(row, i)?;
    parse_id(&s).ok_or_else(|| StateError::Corrupt(format!("column {i}: not a UUID")))
}

fn failure_columns(f: Option<&RunFailure>) -> (Option<&str>, Option<&str>, Option<&str>) {
    match f {
        Some(f) => (Some(f.code.as_str()), f.fault_ref.as_deref(), Some(f.reason.as_str())),
        None => (None, None, None),
    }
}

fn failure_of(row: &Row, code: usize) -> R<Option<RunFailure>> {
    let c: Option<String> = get(row, code)?;
    let r: Option<String> = get(row, code + 1)?;
    let reason: Option<String> = get(row, code + 2)?;
    Ok(match (c, reason) {
        (Some(code), Some(reason)) => Some(RunFailure { code, fault_ref: r, reason }),
        _ => None,
    })
}

fn run_record(row: &Row) -> R<RunRecord> {
    let worst_key: Option<String> = get(row, 14)?;
    let worst_value: Option<f64> = get(row, 15)?;
    let worst = match (worst_key, worst_value) {
        (Some(key), Some(value)) => Some(Worst { key, value, level: opt_enum::<Severity>(row, 16)? }),
        _ => None,
    };
    let items: Option<i32> = get(row, 10)?;
    let instance: String = get(row, 18)?;
    Ok(RunRecord {
        etag: etag(&get::<String>(row, 0)?)?,
        last_run_at: time(row, 1)?,
        duration_ms: uint(row, 2)?,
        class: text_enum::<RunClass>(row, 3)?,
        code: get(row, 4)?,
        fault_ref: get(row, 5)?,
        reason: get(row, 6)?,
        effect: text_enum::<Effect>(row, 7)?,
        last_decided_at: opt_time(row, 8)?,
        failing_since: opt_time(row, 9)?,
        items: items.map(|n| u32::try_from(n).unwrap_or(0)),
        in_breach: uint(row, 11)?,
        firing: uint(row, 12)?,
        clearing: uint(row, 13)?,
        worst,
        next_run_at: time(row, 17)?,
        instance: parse_id(&instance).ok_or_else(|| StateError::Corrupt("the instance is not a UUID".to_owned()))?,
    })
}

fn series_row(row: &Row) -> R<SeriesRow> {
    Ok(SeriesRow {
        kind: text_enum::<IncidentKind>(row, 0)?,
        key: get(row, 1)?,
        state: text_enum::<SeriesState>(row, 2)?,
        level: text_enum::<Severity>(row, 3)?,
        breach_since: time(row, 4)?,
        clear_since: opt_time(row, 5)?,
        last_value: get(row, 6)?,
        failure: failure_of(row, 7)?,
    })
}

fn incident_row(row: &Row) -> R<Incident> {
    Ok(Incident {
        id: row_id(row, 0)?,
        kind: text_enum::<IncidentKind>(row, 1)?,
        level: text_enum::<Severity>(row, 2)?,
        opened_at: time(row, 3)?,
        closed_at: None,
    })
}

fn closed_incident_row(row: &Row) -> R<Incident> {
    Ok(Incident { closed_at: opt_time(row, 4)?, ..incident_row(row)? })
}

fn due_row(row: &Row) -> R<DueRow> {
    Ok(DueRow { row: outbox_row(row)?, uid: get(row, 17)?, body: get(row, 18)? })
}

fn member_row(row: &Row) -> R<Member> {
    let left = match (opt_time(row, 8)?, opt_enum::<LeaveReason>(row, 9)?) {
        (Some(at), Some(reason)) => Some(Leave { at, reason }),
        _ => None,
    };
    Ok(Member {
        incident: row_id(row, 0)?,
        key: get(row, 1)?,
        level: text_enum::<Severity>(row, 2)?,
        last_value: get(row, 3)?,
        failure: failure_of(row, 4)?,
        joined_at: time(row, 7)?,
        left,
    })
}

fn pair_row(row: &Row) -> R<Pair> {
    Ok(Pair {
        incident: row_id(row, 0)?,
        channel: get(row, 1)?,
        step: small(row, 2)?,
        created_at: time(row, 3)?,
        repeat_from: opt_time(row, 4)?,
        next_seq: uint(row, 5)?,
    })
}

fn outbox_row(row: &Row) -> R<OutboxRow> {
    Ok(OutboxRow {
        id: row_id(row, 0)?,
        incident: row_id(row, 1)?,
        channel: get(row, 2)?,
        seq: uint(row, 3)?,
        kind: text_enum::<RowKind>(row, 4)?,
        step: small(row, 5)?,
        level: text_enum::<Severity>(row, 6)?,
        word: opt_enum::<Word>(row, 7)?,
        status: text_enum::<RowStatus>(row, 8)?,
        created_at: time(row, 9)?,
        due_at: time(row, 10)?,
        attempts: small(row, 11)?,
        first_attempt_at: opt_time(row, 12)?,
        last_attempt_at: opt_time(row, 13)?,
        final_failure: get(row, 14)?,
        detail: get(row, 15)?,
        finished_at: opt_time(row, 16)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_id_has_the_canonical_text_and_reads_back() {
        let id =
            RowId([0x01, 0x9a, 0xd7, 0xa0, 0x1c, 0x2e, 0x7b, 0x3a, 0x8d, 0x4f, 0x5e, 0x6a, 0x7b, 0x8c, 0x9d, 0x0e]);
        assert_eq!(id_text(id), "019ad7a0-1c2e-7b3a-8d4f-5e6a7b8c9d0e");
        assert_eq!(parse_id("019ad7a0-1c2e-7b3a-8d4f-5e6a7b8c9d0e"), Some(id));
        assert_eq!(parse_id("019AD7A0-1C2E-7B3A-8D4F-5E6A7B8C9D0E"), Some(id));
        assert_eq!(parse_id("019ad7a01c2e7b3a8d4f5e6a7b8c9d0e"), None);
        assert_eq!(parse_id("019ad7a0-1c2e-7b3a-8d4f-5e6a7b8c9d0g"), None);
    }

    #[test]
    fn the_lock_key_is_the_key_of_the_schema_work_plus_2() {
        assert_eq!(LEADER_LOCK_KEY, 8_532_464_671_393_841_153 + 2);
    }

    #[test]
    fn the_texts_of_the_state_database_name_the_block_alerting_postgres() {
        let b = StateBlock::Alerting;
        assert_eq!(b.key("storage.postgres.owner.user"), "alerting.postgres.owner.user");
        assert_eq!(b.key("storage.postgres.database"), "alerting.postgres.database");
        assert_eq!(b.key("storage.postgres.tls.ca_file"), "alerting.postgres.tls.ca_file");
        assert_eq!(b.key("anything else"), "alerting.postgres");
        assert_eq!(
            b.text("storage.postgres.database = db: the database encoding is LATIN1; Hune needs UTF8"),
            "alerting.postgres.database = db: the database encoding is LATIN1; Hune needs UTF8"
        );
        let s = StateBlock::Storage;
        assert_eq!(s.key("storage.postgres.owner.user"), "storage.postgres.owner.user");
        assert_eq!(s.text("storage.postgres: x"), "storage.postgres: x");
    }

    #[test]
    fn the_retryable_and_the_integrity_errors_follow_26_12() {
        let db = |s: &str, broken| StateError::Db { sqlstate: Some(s.to_owned()), message: String::new(), broken };
        for s in ["40001", "40P01", "57014"] {
            assert!(db(s, false).is_retryable(), "{s}");
            assert!(!db(s, true).is_retryable(), "{s}");
        }
        assert!(!db("23505", false).is_retryable());
        assert!(db("23505", false).is_integrity());
        assert!(db("23514", false).is_integrity());
        assert!(!db("40001", false).is_integrity());
        assert!(StateError::Fence.ends_session());
        assert!(db("08006", true).ends_session());
        assert!(!db("23505", false).ends_session());
    }
}
