// SPDX-License-Identifier: MIT OR Apache-2.0
//! The type `MySqlSource` (8e.2, 8e.10, 8e.11, 8e.13, 8.11).
//!
//! A `MySqlSource` is a cheap handle (`Clone`) to the shared state of one `mysql "<id>"` block: its connector,
//! its pool, its killer, its admission, its state and its last probe. The methods have the same names and the
//! same types as the methods of `PostgresSource`, so `AnySource` dispatches to both in the same way.
//!
//! # A query
//!
//! 1. The state gates the query as for PostgreSQL (8a.12, 8e.13): `misconfigured` fails at once, `unknown`
//!    waits for the first probe within `queue_wait`, and a source that passed no probe sends nothing.
//! 2. The admission of 8.8 gives the permits.
//! 3. A session comes from the pool (with `COM_RESET_CONNECTION` and the pins again), or the connector opens one.
//! 4. `exec::run` does the steps of 8e.6. A transport fault of the first statement on a reused session makes the
//!    source take a new session and start again, one time.
//! 5. A clean session goes back to the pool. Each other session is closed.
//!
//! The future of [`MySqlSource::query`] is safe to drop: a task sends `KILL QUERY` and closes the session.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use hune_core::frame::Frame;
use hune_core::ids::SourceId;
use tokio::sync::{Mutex as AsyncMutex, watch};
use tokio::time::{Instant, timeout, timeout_at};

use crate::admission::{Admission, AdmissionStats, Busy};
use crate::budget::{MAX_RESERVATION, ResultMemoryBudget};
use crate::config::MySqlSourceConfig;
use crate::error::{Ceiling, ErrorCtx, SourceError, SourceSetupError};
use crate::mysql::errors::hune_error;
use crate::mysql::exec::{self, InFlight, Killer, Run};
use crate::mysql::probe::{self, Verdict};
use crate::mysql::session::{Connector, OpenError, Session, pin};
use crate::postgres::AdviceChange;
use crate::postgres::pool::Pool;
use crate::types::{EffectiveLimits, PreparedQuery, Probe, QueryCtx, SourceKind, SourceState};

/// The most advice changes that the source queues between two takes.
const MAX_NOTICES: usize = 64;

/// The text that a viewer gets with `source_misconfigured`. The reason goes to the log line only.
const VIEWER_MISCONFIGURED: &str =
    "The source is misconfigured. The log line source.misconfigured of the server holds the reason.";

/// The text of `source_unavailable` for a source that passed no probe yet.
const NOT_VERIFIED: &str = "The source passed no probe yet: the server did not answer, or the account is not checked.";

#[derive(Default)]
struct Notes {
    /// The advice of the last probe that ran to the end.
    advice: Vec<&'static str>,
    /// The advice changes that nobody took yet.
    queue: Vec<AdviceChange>,
}

struct Inner {
    config: MySqlSourceConfig,
    connector: Connector,
    killer: Arc<Killer>,
    pool: Pool<Session>,
    admission: Admission,
    state: AtomicU8,
    state_tx: watch::Sender<SourceState>,
    verified: AtomicBool,
    generation: AtomicU64,
    probe_lock: AsyncMutex<()>,
    probe_seq: AtomicU64,
    last_probe: Mutex<Option<Probe>>,
    notes: Mutex<Notes>,
}

/// One MySQL or MariaDB source (8e). A clone shares the pool, the admission and the state.
#[derive(Clone)]
pub struct MySqlSource {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for MySqlSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MySqlSource").field("id", &self.inner.config.id).field("state", &self.state()).finish()
    }
}

fn check(cond: bool, message: &str) -> Result<(), SourceSetupError> {
    if cond { Ok(()) } else { Err(SourceSetupError::new(message)) }
}

impl MySqlSource {
    /// Makes the source from its settings and the shared memory budget of the results in flight (8e.7, 8.8). It
    /// opens no connection and sends nothing on the network.
    ///
    /// # Errors
    ///
    /// A value is out of range, or the TLS settings do not match the mode or do not build.
    pub fn new(config: MySqlSourceConfig, budget: ResultMemoryBudget) -> Result<MySqlSource, SourceSetupError> {
        check(!config.host.is_empty(), "host: the value is empty")?;
        check(config.port != 0, "port: the value is 0")?;
        check(!config.user.is_empty(), "user: the value is empty")?;
        check(!config.database.is_empty(), "database: the value is empty")?;
        check(config.limits.max_concurrent >= 1, "max_concurrent: the value is below 1")?;
        check(config.limits.max_concurrent_per_subject != Some(0), "max_concurrent_per_subject: the value is 0")?;
        check(config.limits.max_result_rows >= 1, "max_result_rows: the value is below 1")?;
        check(config.limits.max_result_bytes >= 1, "max_result_bytes: the value is below 1")?;
        check(
            config.limits.max_result_bytes.saturating_mul(2) <= MAX_RESERVATION,
            "max_result_bytes: twice the value is above 4294967295",
        )?;
        check(config.max_query_size >= 1, "max_query_size: the value is below 1")?;
        check(config.limits.max_execution_time >= Duration::from_secs(1), "max_execution_time: the value is below 1s")?;
        check(!config.limits.connect_timeout.is_zero(), "connect_timeout: the value is 0")?;
        let connector = Connector::new(&config)?;
        let admission = Admission::new(
            config.limits.max_concurrent,
            config.limits.max_concurrent_per_subject,
            config.limits.queue_wait,
            budget,
            config.limits.max_result_bytes * 2,
        );
        let (state_tx, _) = watch::channel(SourceState::Unknown);
        Ok(MySqlSource {
            inner: Arc::new(Inner {
                pool: Pool::new(config.limits.max_concurrent as usize),
                killer: Arc::new(Killer::new(connector.clone())),
                connector,
                config,
                admission,
                state: AtomicU8::new(SourceState::Unknown.to_u8()),
                state_tx,
                verified: AtomicBool::new(false),
                generation: AtomicU64::new(0),
                probe_lock: AsyncMutex::new(()),
                probe_seq: AtomicU64::new(0),
                last_probe: Mutex::new(None),
                notes: Mutex::new(Notes::default()),
            }),
        })
    }

    /// Gives the id of the block.
    pub fn id(&self) -> &SourceId {
        &self.inner.config.id
    }

    /// Gives the label of the block.
    pub fn label(&self) -> &str {
        &self.inner.config.label
    }

    /// Gives the kind of the source.
    pub fn kind(&self) -> SourceKind {
        SourceKind::MySql
    }

    /// Gives the state of 8e.13.
    pub fn state(&self) -> SourceState {
        SourceState::from_u8(self.inner.state.load(Ordering::Acquire))
    }

    /// Gives a receiver that sees each change of the state.
    pub fn watch_state(&self) -> watch::Receiver<SourceState> {
        self.inner.state_tx.subscribe()
    }

    /// Gives the counters of the admission (8e.11).
    pub fn admission_stats(&self) -> AdmissionStats {
        self.inner.admission.stats()
    }

    /// Gives the result of the last probe, or `None` before the first one.
    pub fn last_probe(&self) -> Option<Probe> {
        self.inner.last_probe.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Gives the number of idle sessions in the pool.
    pub fn idle_connections(&self) -> usize {
        self.inner.pool.idle_count()
    }

    /// Gives the advice changes that the probes found since the last call, oldest first.
    pub fn take_advice_changes(&self) -> Vec<AdviceChange> {
        std::mem::take(&mut self.inner.notes.lock().unwrap_or_else(PoisonError::into_inner).queue)
    }

    /// Waits until no kill of the source is on its way, for `within` at most (14.13, step 5). Gives true when none is
    /// left.
    pub async fn settle_kills(&self, within: Duration) -> bool {
        self.inner.killer.settle(within).await
    }

    /// Gives the versions below the oldest supported release. The check M0 refuses such a version, so the list
    /// is always empty (8e.15).
    pub fn take_version_unsupported(&self) -> Vec<String> {
        Vec::new()
    }

    fn set_state(&self, new: SourceState) -> SourceState {
        let prev = SourceState::from_u8(self.inner.state.swap(new.to_u8(), Ordering::AcqRel));
        if prev != new {
            self.inner.state_tx.send_replace(new);
        }
        if new == SourceState::Misconfigured {
            self.inner.verified.store(false, Ordering::Release);
            if prev != SourceState::Misconfigured {
                self.inner.generation.fetch_add(1, Ordering::AcqRel);
            }
            self.inner.pool.clear();
        }
        prev
    }

    fn set_state_if(&self, from: SourceState, to: SourceState) {
        let swapped =
            self.inner.state.compare_exchange(from.to_u8(), to.to_u8(), Ordering::AcqRel, Ordering::Acquire).is_ok();
        if swapped && from != to {
            self.inner.state_tx.send_replace(to);
        }
    }

    fn note_result(&self, result: &Result<Frame, SourceError>) {
        match result {
            Ok(_) => {
                if self.inner.verified.load(Ordering::Acquire) {
                    self.set_state_if(SourceState::Down, SourceState::Up);
                }
            }
            Err(SourceError::SourceUnavailable { .. }) => {
                self.set_state_if(SourceState::Up, SourceState::Down);
                self.set_state_if(SourceState::Unknown, SourceState::Down);
            }
            Err(SourceError::SourceMisconfigured { .. }) => {
                self.set_state(SourceState::Misconfigured);
            }
            Err(_) => {}
        }
    }

    fn busy(&self, why: Busy) -> SourceError {
        SourceError::SourceBusy { source: self.inner.config.id.clone(), message: why.message().to_owned() }
    }

    fn misconfigured_error(&self) -> SourceError {
        SourceError::SourceMisconfigured {
            source: self.inner.config.id.clone(),
            message: VIEWER_MISCONFIGURED.to_owned(),
        }
    }

    fn record_setup_refusal(&self, detail: &str) {
        let previous = self.state();
        *self.inner.last_probe.lock().unwrap_or_else(PoisonError::into_inner) = Some(Probe {
            state: SourceState::Misconfigured,
            previous,
            version: None,
            version_supported: None,
            detail: Some(detail.to_owned()),
        });
    }

    /// Runs one query within the limits and gives one frame (7.67).
    ///
    /// The future is safe to drop. A drop while the query runs sends `KILL QUERY` and closes the session (8e.8).
    pub async fn query(
        &self,
        query: PreparedQuery,
        limits: EffectiveLimits,
        ctx: QueryCtx,
    ) -> Result<Frame, SourceError> {
        let id = &self.inner.config.id;
        let PreparedQuery::MySqlSql { sql } = query else {
            return Err(SourceError::SourceBadResponse {
                source: id.clone(),
                query_id: ctx.query_id,
                message: "The prepared query is not a MySQL query.".to_owned(),
            });
        };
        if limits.max_result_rows == 0 {
            return Err(SourceError::CeilingExceeded {
                ceiling: Ceiling::MaxRows,
                limit: 0,
                message: "The ceiling max_rows is 0: no query can run.".to_owned(),
            });
        }
        if limits.max_execution_time.is_zero() {
            return Err(SourceError::CeilingExceeded {
                ceiling: Ceiling::MaxDuration,
                limit: 0,
                message: "The ceiling max_duration is 0: no query can run.".to_owned(),
            });
        }
        if sql.len() as u64 > limits.max_query_size {
            let ectx = ErrorCtx { source: id, query_id: ctx.query_id, limits: &limits };
            return Err(hune_error(
                &ectx,
                format!("The SQL text is larger than the limit of {} bytes.", limits.max_query_size),
            ));
        }
        let arrival = Instant::now();
        let deadline = self.inner.admission.deadline();
        match self.state() {
            SourceState::Misconfigured => return Err(self.misconfigured_error()),
            SourceState::Unknown => {
                if timeout_at(deadline, self.first_probe()).await.is_err() {
                    ctx.queue_wait.set(arrival.elapsed());
                    return Err(self.busy(Busy::Timeout));
                }
                if self.state() == SourceState::Misconfigured {
                    ctx.queue_wait.set(arrival.elapsed());
                    return Err(self.misconfigured_error());
                }
            }
            SourceState::Up | SourceState::Down => {}
        }
        if !self.inner.verified.load(Ordering::Acquire) {
            ctx.queue_wait.set(arrival.elapsed());
            return Err(SourceError::SourceUnavailable { source: id.clone(), message: NOT_VERIFIED.to_owned() });
        }
        let permits =
            self.inner.admission.acquire_keeping(ctx.admission_subject(), deadline, ctx.keep_memory.as_ref()).await;
        ctx.queue_wait.set(arrival.elapsed());
        let permits = permits.map_err(|why| self.busy(why))?;
        let log_comment = ctx.log_comment;
        let run = Run { source: id, sql: &sql, limits: &limits, query_id: ctx.query_id, log_comment: &log_comment };
        let result = self.execute(&run, permits).await;
        self.note_result(&result);
        result
    }

    /// Takes an idle session (reset and pinned again), or opens a new one (8e.10). The whole checkout has the time
    /// limit `connect_timeout`. A reset that passes it clears the pool: the other idle sessions share the same link.
    async fn checkout(&self, fresh_only: bool) -> Result<(Session, bool), OpenError> {
        let late = || OpenError::Unavailable("The connection setup passed connect_timeout.".to_owned());
        let deadline = Instant::now() + self.inner.connector.connect_timeout();
        if !fresh_only {
            while let Some(mut s) = self.inner.pool.take() {
                let reset = timeout_at(deadline, async {
                    s.conn.reset().await.map_err(|e| crate::mysql::session::open_error(&e))?;
                    pin(&mut s.conn).await
                })
                .await;
                match reset {
                    Ok(Ok(())) => return Ok((s, true)),
                    // A pin that a reset cannot set again is a change of the server: the state follows the probe.
                    Ok(Err(OpenError::Misconfigured(m))) => return Err(OpenError::Misconfigured(m)),
                    Ok(Err(OpenError::Unavailable(_))) => continue,
                    Err(_) => {
                        self.inner.pool.clear();
                        return Err(late());
                    }
                }
            }
        }
        match timeout_at(deadline, self.inner.connector.open()).await {
            Ok(r) => r.map(|s| (s, false)),
            Err(_) => Err(late()),
        }
    }

    async fn execute(&self, run: &Run<'_>, permits: crate::admission::Permits) -> Result<Frame, SourceError> {
        let ectx = ErrorCtx { source: run.source, query_id: run.query_id, limits: run.limits };
        let mut permits = Some(permits);
        let mut retried = false;
        let mut fresh_only = false;
        let generation = self.inner.generation.load(Ordering::Acquire);
        loop {
            let (session, reused) = match self.checkout(fresh_only).await {
                Ok(x) => x,
                Err(OpenError::Unavailable(m)) => return Err(ectx.unavailable(m)),
                Err(OpenError::Misconfigured(m)) => {
                    self.record_setup_refusal(&m);
                    return Err(ectx.misconfigured(VIEWER_MISCONFIGURED));
                }
            };
            let held = permits.take().expect("the permits are held at each turn of the loop");
            let mark = exec::EndMark::new(run.limits);
            let mut flight = InFlight::new(session, held, Arc::clone(&self.inner.killer), mark.clone());
            let outcome = exec::run(flight.session_mut(), run, &self.inner.killer, &mark).await;
            let (session, held) = flight.finish();
            if outcome.begin_fault && reused && !retried {
                retried = true;
                fresh_only = true;
                drop(session);
                permits = Some(held);
                continue;
            }
            if outcome.keep && self.inner.generation.load(Ordering::Acquire) == generation {
                self.inner.pool.put(session);
                if self.inner.generation.load(Ordering::Acquire) != generation {
                    self.inner.pool.clear();
                }
            } else {
                drop(session);
            }
            match outcome.hold_until {
                Some(until) => exec::hold_permits(held, until),
                None => drop(held),
            }
            return outcome.result;
        }
    }

    async fn first_probe(&self) {
        let _guard = self.inner.probe_lock.lock().await;
        if self.state() == SourceState::Unknown {
            self.run_probe().await;
        }
    }

    /// Runs the probe of 8e.13 and gives its result. The probe takes no permit. One probe runs at a time: a call
    /// that waits for another probe gives the result of that probe. The deadline of the whole probe is
    /// `connect_timeout` plus 10 s.
    pub async fn probe(&self) -> Probe {
        let seen = self.inner.probe_seq.load(Ordering::Acquire);
        let _guard = self.inner.probe_lock.lock().await;
        if self.inner.probe_seq.load(Ordering::Acquire) != seen
            && let Some(p) = self.last_probe()
        {
            return p;
        }
        self.run_probe().await
    }

    async fn run_probe(&self) -> Probe {
        let previous = self.state();
        let limit = self.inner.connector.connect_timeout() + probe::PROBE_EXTRA;
        let (verdict, version) = match timeout(limit, self.probe_steps()).await {
            Ok(x) => x,
            Err(_) => (Verdict::Down("The probe passed its deadline.".to_owned()), None),
        };
        let state = probe::state_of(previous, &verdict);
        let detail = match &verdict {
            Verdict::Up(_) => None,
            Verdict::Misconfigured(m) | Verdict::Down(m) => Some(m.clone()),
        };
        if let Verdict::Up(advice) = &verdict {
            self.keep_notes(advice);
        }
        self.set_state(state);
        if state == SourceState::Up {
            self.inner.verified.store(true, Ordering::Release);
        }
        let probe = Probe { state, previous, version_supported: version.as_ref().map(|_| true), version, detail };
        *self.inner.last_probe.lock().unwrap_or_else(PoisonError::into_inner) = Some(probe.clone());
        self.inner.probe_seq.fetch_add(1, Ordering::AcqRel);
        probe
    }

    async fn probe_steps(&self) -> (Verdict, Option<String>) {
        let mut session = match self.inner.connector.open().await {
            Ok(s) => s,
            Err(OpenError::Misconfigured(m)) => return (Verdict::Misconfigured(m), None),
            Err(OpenError::Unavailable(m)) => return (Verdict::Down(m), None),
        };
        let version = crate::mysql::version::clean_text(session.conn.server_version());
        let verdict = probe::run_checks(&mut session.conn, session.product).await;
        session.conn.quit().await;
        (verdict, Some(version))
    }

    /// Queues each advice that fails now and did not fail at the last probe that ran to the end (8e.13).
    fn keep_notes(&self, advice: &[&'static str]) {
        let mut notes = self.inner.notes.lock().unwrap_or_else(PoisonError::into_inner);
        let new: Vec<AdviceChange> = advice
            .iter()
            .filter(|a| !notes.advice.contains(a))
            .map(|a| AdviceChange { check: a, names: Vec::new() })
            .collect();
        notes.queue.extend(new);
        notes.advice = advice.to_vec();
        let excess = notes.queue.len().saturating_sub(MAX_NOTICES);
        notes.queue.drain(..excess);
    }
}
