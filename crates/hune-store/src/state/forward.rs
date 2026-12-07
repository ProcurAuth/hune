// SPDX-License-Identifier: MIT OR Apache-2.0
//! The forwarders of the enums of `state`: one method for each method of the backends, one `match` arm for each
//! variant (rule R8). No arm holds logic. Lot L3 owns this file.
//!
//! Each PostgreSQL arm calls the code of `postgres::alert_state` and `postgres::alert_api`. Each SQLite arm calls the
//! method with the same name in `crate::sqlite`.

use std::collections::HashMap;
use std::time::SystemTime;

use hune_core::alert::state::{AlertState, Incident, OutboxRow, PairRows, RowId, Write};
use hune_core::time::UtcMillis;

use super::{AlertApi, PgState, StateBackend, StateBlock, StateDb, StateEnd, StateError, StateSession, StateTxn};
use crate::postgres::SchemaError;
use crate::postgres::alert_state::{LockSession, LockTry};
use crate::sqlite::{SqliteOpenError, SqliteOptions, SqliteState};
use crate::state::types::Point;
use crate::state::types::{
    Buckets, ChannelLast, ChannelTarget, DueRow, Examined, FirstLevel, Gauges, IncidentDetail, IncidentQuery,
    IncidentRow, LeaderFacts, ListedMembers, NewSilence, RenderRows, RetentionRule, RowWaits, RunBucket, RunRow,
    SendRow, SeriesRank, SilenceCreated, SilenceQuery, SilenceRow, SpanRows, StatusRows,
};
use crate::types::StoreError;

type R<T> = Result<T, StateError>;

// ------------------------------------------------------------------ the open state database

impl StateDb {
    /// The state database of a PostgreSQL pool that is open.
    pub fn pg(pool: crate::postgres::PgStore, options: crate::postgres::PgOptions, block: StateBlock) -> StateDb {
        StateDb::Pg(PgState { pool, options, block })
    }

    /// Opens the SQLite file (lock, checks, migrations). See `SqliteState::open`.
    pub async fn open_sqlite(options: &SqliteOptions) -> Result<StateDb, SqliteOpenError> {
        SqliteState::open(options).await.map(StateDb::Sqlite)
    }

    /// The kind of the backend.
    pub fn backend(&self) -> StateBackend {
        match self {
            StateDb::Pg(_) => StateBackend::Postgres,
            StateDb::Sqlite(_) => StateBackend::Sqlite,
        }
    }

    /// The reads and writes of the routes. The handle shares the pool or the connections.
    pub fn api(&self) -> AlertApi {
        match self {
            StateDb::Pg(s) => AlertApi::Pg(s.pool.clone()),
            StateDb::Sqlite(s) => AlertApi::Sqlite(s.clone()),
        }
    }

    /// The block of a PostgreSQL state database. `None` for SQLite.
    pub fn block(&self) -> Option<StateBlock> {
        match self {
            StateDb::Pg(s) => Some(s.block),
            StateDb::Sqlite(_) => None,
        }
    }

    /// Opens the session of the leader. For PostgreSQL it connects the lock session (it does not try the lock). For
    /// SQLite it takes the one writer: a second call gives an error while the first session lives.
    pub async fn session(&self) -> R<StateSession> {
        match self {
            StateDb::Pg(s) => LockSession::connect(&s.options, s.block).await.map(StateSession::Pg),
            StateDb::Sqlite(s) => s.session().map(StateSession::Sqlite),
        }
    }

    /// The size of the SQLite file and of its `-wal` file in bytes. `None` for PostgreSQL.
    pub fn size_bytes(&self) -> Option<R<u64>> {
        match self {
            StateDb::Pg(_) => None,
            StateDb::Sqlite(s) => Some(s.size_bytes()),
        }
    }
}

// ------------------------------------------------------------------ the session of the leader

impl StateSession {
    /// The kind of the backend.
    pub fn backend(&self) -> StateBackend {
        match self {
            StateSession::Pg(_) => StateBackend::Postgres,
            StateSession::Sqlite(_) => StateBackend::Sqlite,
        }
    }

    /// Tells if the session ended (26.10 rule 9). Always `false` for SQLite until `close`.
    pub fn is_closed(&self) -> bool {
        match self {
            StateSession::Pg(s) => s.is_closed(),
            StateSession::Sqlite(s) => s.is_closed(),
        }
    }

    /// The handle of the watchdog (26.10 rule 12).
    pub fn end_handle(&self) -> StateEnd {
        match self {
            StateSession::Pg(s) => StateEnd::Pg(s.end_handle()),
            StateSession::Sqlite(s) => StateEnd::Sqlite(s.end_handle()),
        }
    }

    /// Closes the session (26.10 rule 13).
    pub fn close(&mut self) {
        match self {
            StateSession::Pg(s) => s.close(),
            StateSession::Sqlite(s) => s.close(),
        }
    }

    /// The counts of the gauges of 26.20, outside a transaction.
    pub async fn gauges(&mut self, now: SystemTime) -> R<Gauges> {
        match self {
            StateSession::Pg(s) => s.gauges(now).await,
            StateSession::Sqlite(s) => s.gauges(now).await,
        }
    }

    /// The pid of the backend that holds the lock. `None` for SQLite.
    pub fn pid(&self) -> Option<i32> {
        match self {
            StateSession::Pg(s) => s.pid(),
            StateSession::Sqlite(s) => s.pid(),
        }
    }

    /// The block of a PostgreSQL state database. `None` for SQLite.
    pub fn block(&self) -> Option<StateBlock> {
        match self {
            StateSession::Pg(s) => Some(s.block()),
            StateSession::Sqlite(_) => None,
        }
    }

    /// The check of the window of the schema (26.1a rule 12).
    pub async fn check_window(&mut self) -> Result<(), SchemaError> {
        match self {
            StateSession::Pg(s) => s.check_window().await,
            StateSession::Sqlite(s) => s.check_window().await,
        }
    }

    /// One try of the lock (26.10 rules 3 and 4). SQLite always grants.
    pub async fn try_lock(&mut self) -> R<LockTry> {
        match self {
            StateSession::Pg(s) => s.try_lock().await,
            StateSession::Sqlite(s) => s.try_lock().await,
        }
    }

    /// The fence statement outside a transaction (26.10 rule 9).
    pub async fn check(&mut self) -> R<()> {
        match self {
            StateSession::Pg(s) => s.check().await,
            StateSession::Sqlite(s) => s.check().await,
        }
    }

    /// The release of the lock at a stop (26.18 rule 3).
    pub async fn unlock(&mut self) -> R<()> {
        match self {
            StateSession::Pg(s) => s.unlock().await,
            StateSession::Sqlite(s) => s.unlock().await,
        }
    }

    /// Starts one transaction (with the fence for PostgreSQL, 26.10 rule 11).
    pub async fn begin(&mut self) -> R<StateTxn<'_>> {
        match self {
            StateSession::Pg(s) => s.begin().await.map(StateTxn::Pg),
            StateSession::Sqlite(s) => s.begin().await.map(StateTxn::Sqlite),
        }
    }

    /// The work after a retention tick: nothing for PostgreSQL. For SQLite, the checkpoint of the log and the
    /// incremental vacuum.
    pub async fn after_retention(&mut self) -> R<()> {
        match self {
            StateSession::Pg(_) => Ok(()),
            StateSession::Sqlite(s) => s.after_retention().await,
        }
    }

    /// The size of the SQLite file and of its `-wal` file in bytes. `None` for PostgreSQL.
    pub async fn size_bytes(&mut self) -> R<Option<u64>> {
        match self {
            StateSession::Pg(_) => Ok(None),
            StateSession::Sqlite(s) => s.size_bytes().await.map(Some),
        }
    }
}

impl StateEnd {
    /// Ends the session from any thread, without waiting. For SQLite it stops the process.
    pub fn end(&self) {
        match self {
            StateEnd::Pg(e) => e.end(),
            StateEnd::Sqlite(e) => e.end(),
        }
    }
}

// ------------------------------------------------------------------ one transaction of the leader

impl StateTxn<'_> {
    /// Commits the transaction. An error here has an unknown outcome (26.12 rule 2).
    pub async fn commit(self) -> R<()> {
        match self {
            StateTxn::Pg(t) => t.commit().await,
            StateTxn::Sqlite(t) => t.commit().await,
        }
    }

    /// Reads the stored state of one alert (26.12 step 1).
    pub async fn read_alert(&mut self, uid: &str) -> R<AlertState> {
        match self {
            StateTxn::Pg(t) => t.read_alert(uid).await,
            StateTxn::Sqlite(t) => t.read_alert(uid).await,
        }
    }

    /// Sends the writes of the state machine in the order of the list.
    pub async fn apply(&mut self, uid: &str, writes: &[Write]) -> R<()> {
        match self {
            StateTxn::Pg(t) => t.apply(uid, writes).await,
            StateTxn::Sqlite(t) => t.apply(uid, writes).await,
        }
    }

    /// The bound of the due times (26.13 rule 10).
    pub async fn bound_due_times(&mut self, now: UtcMillis, waits: &RowWaits) -> R<u64> {
        match self {
            StateTxn::Pg(t) => t.bound_due_times(now, waits).await,
            StateTxn::Sqlite(t) => t.bound_due_times(now, waits).await,
        }
    }

    /// The rows that are due at `now` (26.13 rules 1 and 2).
    pub async fn due_rows(&mut self, now: UtcMillis, limit: i64) -> R<Vec<DueRow>> {
        match self {
            StateTxn::Pg(t) => t.due_rows(now, limit).await,
            StateTxn::Sqlite(t) => t.due_rows(now, limit).await,
        }
    }

    /// One row of the outbox with the uid of its incident and its text, or `None`.
    pub async fn outbox_row(&mut self, id: RowId) -> R<Option<DueRow>> {
        match self {
            StateTxn::Pg(t) => t.outbox_row(id).await,
            StateTxn::Sqlite(t) => t.outbox_row(id).await,
        }
    }

    /// What the checks at render of 26.13 read for one row.
    pub async fn render_rows(&mut self, row: &OutboxRow, uid: &str, folder: &str, now: UtcMillis) -> R<RenderRows> {
        match self {
            StateTxn::Pg(t) => t.render_rows(row, uid, folder, now).await,
            StateTxn::Sqlite(t) => t.render_rows(row, uid, folder, now).await,
        }
    }

    /// The pairs that the repeat timer can reach (25.12, 26.13 rule 8).
    pub async fn repeat_candidates(
        &mut self,
        now: UtcMillis,
        interval_ms: i64,
        limit: i64,
    ) -> R<Vec<(Incident, Vec<PairRows>)>> {
        match self {
            StateTxn::Pg(t) => t.repeat_candidates(now, interval_ms, limit).await,
            StateTxn::Sqlite(t) => t.repeat_candidates(now, interval_ms, limit).await,
        }
    }

    /// The run rows of all alerts, at the start of a leader (26.11 rule 1).
    pub async fn run_rows(&mut self) -> R<Vec<RunRow>> {
        match self {
            StateTxn::Pg(t) => t.run_rows().await,
            StateTxn::Sqlite(t) => t.run_rows().await,
        }
    }

    /// The uids that hold state (26.11 rule 2).
    pub async fn uids_with_state(&mut self) -> R<Vec<String>> {
        match self {
            StateTxn::Pg(t) => t.uids_with_state().await,
            StateTxn::Sqlite(t) => t.uids_with_state().await,
        }
    }

    /// The count of the open incidents.
    pub async fn open_incidents(&mut self) -> R<u64> {
        match self {
            StateTxn::Pg(t) => t.open_incidents().await,
            StateTxn::Sqlite(t) => t.open_incidents().await,
        }
    }

    /// One delete batch of a rule of 26.9.
    pub async fn retention_batch(&mut self, rule: RetentionRule, cutoff: SystemTime, batch: i64) -> R<u64> {
        match self {
            StateTxn::Pg(t) => t.retention_batch(rule, cutoff, batch).await,
            StateTxn::Sqlite(t) => t.retention_batch(rule, cutoff, batch).await,
        }
    }

    /// The oldest key of a rule of 26.9, for the lag gauge.
    pub async fn oldest(&mut self, rule: RetentionRule) -> R<Option<UtcMillis>> {
        match self {
            StateTxn::Pg(t) => t.oldest(rule).await,
            StateTxn::Sqlite(t) => t.oldest(rule).await,
        }
    }
}

// ------------------------------------------------------------------ the reads and writes of the routes

impl AlertApi {
    /// The kind of the backend.
    pub fn backend(&self) -> StateBackend {
        match self {
            AlertApi::Pg(_) => StateBackend::Postgres,
            AlertApi::Sqlite(_) => StateBackend::Sqlite,
        }
    }

    /// The lock of the leader and the newest run (30.4).
    pub async fn alert_leader(&self) -> Result<LeaderFacts, StoreError> {
        match self {
            AlertApi::Pg(s) => s.alert_leader().await,
            AlertApi::Sqlite(s) => s.alert_leader().await,
        }
    }

    /// The state rows of a set of alerts in one snapshot (30.4).
    pub async fn alert_status_rows(
        &self,
        uids: &[String],
        folders: &[String],
        now: UtcMillis,
        max_series: i64,
    ) -> Result<StatusRows, StoreError> {
        match self {
            AlertApi::Pg(s) => s.alert_status_rows(uids, folders, now, max_series).await,
            AlertApi::Sqlite(s) => s.alert_status_rows(uids, folders, now, max_series).await,
        }
    }

    /// The count of the open members of an incident that are not in `keys`.
    pub async fn alert_members_outside(&self, incident: &str, keys: &[String]) -> Result<i64, StoreError> {
        match self {
            AlertApi::Pg(s) => s.alert_members_outside(incident, keys).await,
            AlertApi::Sqlite(s) => s.alert_members_outside(incident, keys).await,
        }
    }

    /// A page of incidents (30.15).
    pub async fn alert_incident_rows(&self, query: &IncidentQuery) -> Result<Vec<IncidentRow>, StoreError> {
        match self {
            AlertApi::Pg(s) => s.alert_incident_rows(query).await,
            AlertApi::Sqlite(s) => s.alert_incident_rows(query).await,
        }
    }

    /// One incident.
    pub async fn alert_incident(&self, id: &str) -> Result<Option<IncidentRow>, StoreError> {
        match self {
            AlertApi::Pg(s) => s.alert_incident(id).await,
            AlertApi::Sqlite(s) => s.alert_incident(id).await,
        }
    }

    /// The listed members of incidents.
    pub async fn alert_listed_members(
        &self,
        ids: &[String],
        max: i64,
    ) -> Result<HashMap<String, ListedMembers>, StoreError> {
        match self {
            AlertApi::Pg(s) => s.alert_listed_members(ids, max).await,
            AlertApi::Sqlite(s) => s.alert_listed_members(ids, max).await,
        }
    }

    /// The members, transitions and messages of one incident.
    pub async fn alert_incident_detail(
        &self,
        id: &str,
        max_members: i64,
        max_transitions: i64,
        max_messages: i64,
    ) -> Result<IncidentDetail, StoreError> {
        match self {
            AlertApi::Pg(s) => s.alert_incident_detail(id, max_members, max_transitions, max_messages).await,
            AlertApi::Sqlite(s) => s.alert_incident_detail(id, max_members, max_transitions, max_messages).await,
        }
    }

    /// Creates a silence (30.16).
    pub async fn alert_silence_create(
        &self,
        new: &NewSilence,
        max_active: i64,
        max_per_hour: i64,
    ) -> Result<SilenceCreated, StoreError> {
        match self {
            AlertApi::Pg(s) => s.alert_silence_create(new, max_active, max_per_hour).await,
            AlertApi::Sqlite(s) => s.alert_silence_create(new, max_active, max_per_hour).await,
        }
    }

    /// One silence.
    pub async fn alert_silence(&self, id: &str) -> Result<Option<SilenceRow>, StoreError> {
        match self {
            AlertApi::Pg(s) => s.alert_silence(id).await,
            AlertApi::Sqlite(s) => s.alert_silence(id).await,
        }
    }

    /// Cancels a silence.
    pub async fn alert_silence_cancel(
        &self,
        id: &str,
        by: &str,
        now: UtcMillis,
    ) -> Result<Option<SilenceRow>, StoreError> {
        match self {
            AlertApi::Pg(s) => s.alert_silence_cancel(id, by, now).await,
            AlertApi::Sqlite(s) => s.alert_silence_cancel(id, by, now).await,
        }
    }

    /// A page of silences.
    pub async fn alert_silence_rows(&self, query: &SilenceQuery) -> Result<Vec<SilenceRow>, StoreError> {
        match self {
            AlertApi::Pg(s) => s.alert_silence_rows(query).await,
            AlertApi::Sqlite(s) => s.alert_silence_rows(query).await,
        }
    }

    /// The ranks of the series of one alert in a range (30.14).
    pub async fn alert_value_ranks(&self, uid: &str, b: &Buckets) -> Result<(Vec<SeriesRank>, Examined), StoreError> {
        match self {
            AlertApi::Pg(s) => s.alert_value_ranks(uid, b).await,
            AlertApi::Sqlite(s) => s.alert_value_ranks(uid, b).await,
        }
    }

    /// The points of some series of one alert.
    pub async fn alert_value_points(
        &self,
        uid: &str,
        b: &Buckets,
        keys: &[String],
    ) -> Result<HashMap<String, Vec<Point>>, StoreError> {
        match self {
            AlertApi::Pg(s) => s.alert_value_points(uid, b, keys).await,
            AlertApi::Sqlite(s) => s.alert_value_points(uid, b, keys).await,
        }
    }

    /// The points of the alerts of a folder.
    pub async fn alert_folder_points(
        &self,
        alerts: &[(String, Option<FirstLevel>)],
        b: &Buckets,
    ) -> Result<(HashMap<String, Vec<Point>>, Examined), StoreError> {
        match self {
            AlertApi::Pg(s) => s.alert_folder_points(alerts, b).await,
            AlertApi::Sqlite(s) => s.alert_folder_points(alerts, b).await,
        }
    }

    /// The buckets of the run log of one alert.
    pub async fn alert_run_buckets(
        &self,
        uid: &str,
        b: &Buckets,
        slow_ms: i32,
    ) -> Result<(Vec<RunBucket>, Examined), StoreError> {
        match self {
            AlertApi::Pg(s) => s.alert_run_buckets(uid, b, slow_ms).await,
            AlertApi::Sqlite(s) => s.alert_run_buckets(uid, b, slow_ms).await,
        }
    }

    /// The incidents, silences and toggles of one alert for its spans (30.14). For SQLite the field `toggles` is
    /// empty: see `OpenStore::complete_span_toggles`.
    pub async fn alert_span_rows(
        &self,
        uid: &str,
        folder: &str,
        from: UtcMillis,
        to: UtcMillis,
        now: UtcMillis,
        max: i64,
    ) -> Result<SpanRows, StoreError> {
        match self {
            AlertApi::Pg(s) => s.alert_span_rows(uid, folder, from, to, now, max).await,
            AlertApi::Sqlite(s) => s.alert_span_rows(uid, folder, from, to, now, max).await,
        }
    }

    /// The last send of each channel (30.17).
    pub async fn alert_channel_last(&self, names: &[String], max: i64) -> Result<Vec<ChannelLast>, StoreError> {
        match self {
            AlertApi::Pg(s) => s.alert_channel_last(names, max).await,
            AlertApi::Sqlite(s) => s.alert_channel_last(names, max).await,
        }
    }

    /// The sends of one channel.
    pub async fn alert_channel_sends(
        &self,
        channel: &str,
        failed_only: bool,
        limit: i64,
        max_examined: i64,
    ) -> Result<Vec<SendRow>, StoreError> {
        match self {
            AlertApi::Pg(s) => s.alert_channel_sends(channel, failed_only, limit, max_examined).await,
            AlertApi::Sqlite(s) => s.alert_channel_sends(channel, failed_only, limit, max_examined).await,
        }
    }

    /// The chosen target of one channel (28.7).
    pub async fn alert_channel_target(&self, channel: &str) -> Result<Option<ChannelTarget>, StoreError> {
        match self {
            AlertApi::Pg(s) => s.alert_channel_target(channel).await,
            AlertApi::Sqlite(s) => s.alert_channel_target(channel).await,
        }
    }

    /// The chosen targets of some channels.
    pub async fn alert_channel_targets(&self, names: &[String]) -> Result<Vec<ChannelTarget>, StoreError> {
        match self {
            AlertApi::Pg(s) => s.alert_channel_targets(names).await,
            AlertApi::Sqlite(s) => s.alert_channel_targets(names).await,
        }
    }

    /// Sets the chosen target of one channel.
    pub async fn alert_channel_target_set(&self, new: &ChannelTarget) -> Result<ChannelTarget, StoreError> {
        match self {
            AlertApi::Pg(s) => s.alert_channel_target_set(new).await,
            AlertApi::Sqlite(s) => s.alert_channel_target_set(new).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use super::*;
    use crate::postgres::{PgOptions, PgSslMode};
    use crate::sqlite::SqliteEnd;
    use crate::state::StateCfg;

    const FORWARD: &str = include_str!("forward.rs");
    const PG_API: &str = include_str!("../postgres/alert_api.rs");
    const PG_STATE: &str = include_str!("../postgres/alert_state.rs");
    const SQLITE: &str = include_str!("../sqlite/mod.rs");

    fn pg_options() -> PgOptions {
        PgOptions {
            host: "127.0.0.1".to_owned(),
            port: 1,
            database: "hune".to_owned(),
            user: "hune_app".to_owned(),
            password: None,
            sslmode: PgSslMode::Disable,
            max_connections: 1,
            connect_timeout: Duration::from_secs(1),
            statement_timeout: Duration::from_secs(1),
            poll_interval: Duration::from_secs(1),
            history_keep: 10,
            check_role: false,
            shared_owner: false,
        }
    }

    /// The names of the `pub async fn` and `pub fn` items of a source text that start with `prefix`.
    fn method_names(source: &str, prefix: &str) -> Vec<String> {
        let mut names = Vec::new();
        for line in source.lines() {
            let line = line.trim_start();
            let rest = line.strip_prefix("pub async fn ").or_else(|| line.strip_prefix("pub fn "));
            if let Some(rest) = rest
                && rest.starts_with(prefix)
            {
                let end = rest.find(['(', '<']).unwrap_or(rest.len());
                names.push(rest[..end].to_owned());
            }
        }
        names
    }

    fn defines(source: &str, name: &str) -> bool {
        source.contains(&format!("pub async fn {name}(")) || source.contains(&format!("pub fn {name}("))
    }

    #[test]
    fn backend_names_are_the_values_of_the_label() {
        assert_eq!(StateBackend::Postgres.as_str(), "postgres");
        assert_eq!(StateBackend::Sqlite.as_str(), "sqlite");
        assert_ne!(StateBackend::Postgres, StateBackend::Sqlite);
    }

    #[test]
    fn cfg_names_its_backend() {
        let pg = StateCfg::Pg { options: pg_options(), owner: None, block: StateBlock::Alerting };
        assert_eq!(pg.backend(), StateBackend::Postgres);
        let sqlite = StateCfg::Sqlite(SqliteOptions { path: "state.sqlite3".into() });
        assert_eq!(sqlite.backend(), StateBackend::Sqlite);
        assert_eq!(pg.backend().as_str(), "postgres");
        assert_eq!(sqlite.backend().as_str(), "sqlite");
    }

    #[test]
    fn block_names_are_the_values_of_the_events() {
        assert_eq!(StateBlock::Storage.name(), "storage.postgres");
        assert_eq!(StateBlock::Alerting.name(), "alerting.postgres");
    }

    #[test]
    fn end_of_a_sqlite_session_reaches_its_handle() {
        let flag = Arc::new(AtomicBool::new(false));
        let end = StateEnd::Sqlite(SqliteEnd::flag(flag.clone()));
        let copy = end.clone();
        assert!(!flag.load(Ordering::SeqCst));
        end.end();
        assert!(flag.load(Ordering::SeqCst));
        // A second call changes nothing and does not fail.
        copy.end();
        assert!(flag.load(Ordering::SeqCst));
    }

    /// Each `alert_*` method of the PostgreSQL store and of the SQLite state has a forwarder, and the two lists are
    /// the same. A method that one backend adds and that has no forwarder fails here.
    #[test]
    fn each_alert_method_has_a_forwarder() {
        let mut pg = method_names(PG_API, "alert_");
        let mut sqlite = method_names(SQLITE, "alert_");
        pg.sort();
        sqlite.sort();
        assert_eq!(pg.len(), 21, "the 21 methods of 30.4 to 30.17: {pg:?}");
        assert_eq!(pg, sqlite, "the two backends have the same methods");
        for name in &pg {
            assert!(defines(FORWARD, name), "no forwarder for {name}");
        }
    }

    /// Each method of the transaction and of the session of the leader has a forwarder.
    #[test]
    fn each_transaction_and_session_method_has_a_forwarder() {
        let names = [
            "commit",
            "read_alert",
            "apply",
            "bound_due_times",
            "due_rows",
            "outbox_row",
            "render_rows",
            "repeat_candidates",
            "run_rows",
            "uids_with_state",
            "open_incidents",
            "retention_batch",
            "oldest",
            "is_closed",
            "end_handle",
            "close",
            "gauges",
            "pid",
            "check_window",
            "try_lock",
            "check",
            "unlock",
            "begin",
        ];
        for name in names {
            assert!(defines(PG_STATE, name), "{name} is not in the PostgreSQL code");
            assert!(defines(SQLITE, name), "{name} is not in the SQLite code");
            assert!(defines(FORWARD, name), "no forwarder for {name}");
        }
        // The end of a session is `end` on the handle.
        assert!(defines(PG_STATE, "end") && defines(SQLITE, "end") && defines(FORWARD, "end"));
    }

    /// No arm holds logic: each arm is one line that calls the method of the backend. This checks the shape of the
    /// file, which rule R8 asks for.
    #[test]
    fn each_arm_is_one_call() {
        let body = FORWARD.split("#[cfg(test)]").next().unwrap_or(FORWARD);
        let mut arms = 0;
        for line in body.lines() {
            let t = line.trim_start();
            let is_arm = ["AlertApi::Pg(", "AlertApi::Sqlite(", "StateTxn::Pg(", "StateTxn::Sqlite("]
                .iter()
                .any(|p| t.starts_with(p));
            if is_arm {
                arms += 1;
                assert!(t.contains("=>") && t.trim_end().ends_with(','), "an arm with more than one line: {t}");
            }
        }
        assert!(arms >= 2 * (21 + 13), "{arms} arms");
    }
}
