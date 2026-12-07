// SPDX-License-Identifier: MIT OR Apache-2.0
//! The type `RedisSource` (8f.2, 8f.10, 8f.11, 8f.13).
//!
//! A `RedisSource` is a cheap handle (`Clone`) to the shared state of one `redis "<id>"` block: its client with
//! the pool, its admission, its state and its last probe. The methods have the same names and the same types as
//! the methods of the other sources. Thus `AnySource` dispatches to it in the same way.
//!
//! # Two ways to make a source
//!
//! - [`RedisSource::new`] makes a source with the real client [`WireClient`]. The source makes the client at
//!   the first probe or at the first query. The client opens no connection before a request.
//! - [`RedisSource::with_client`] makes a source with a client that the caller gives. The tests give the fake
//!   client of the module `fake`.
//!
//! The source has one client and one pool for its whole life. The probe and the queries share the pool, so the
//! source holds up to `max_concurrent + 1` connections (8f.10).
//!
//! # A query
//!
//! 1. A ceiling of 0 gives `403 ceiling_exceeded` before a command (8f.9).
//! 2. The state gates the query (8f.13). A query on a `misconfigured` source fails at once and sends nothing. A
//!    query on an `unknown` source waits for the first probe within `queue_wait`. A source that has passed no
//!    probe since the start, or since its last `misconfigured` state, sends nothing and gives
//!    `503 source_unavailable`.
//! 3. The admission of 8.8 gives the permits: `max_concurrent`, `queue_wait`, the limit of one subject and the
//!    memory reservation of `2 × max_result_bytes` (8f.7).
//! 4. The module `exec` runs the steps of 8f.6 within the deadline of 8f.8.
//!
//! The future of [`RedisSource::query`] is safe to drop: the connection of the query closes, and the permits come
//! back.
//!
//! # The probe and the notices
//!
//! [`RedisSource::probe`] runs the checks R0, R1 and the advice A1 within `connect_timeout` plus 10 s (8f.13).
//! It takes no permit. A failed check, a failed login, a failed certificate check and a reply that names another
//! server give `misconfigured`. Another fault gives `down`, except on a `misconfigured` source: only a probe that
//! passes moves a source out of `misconfigured`, and only a probe that started after the last change to
//! `misconfigured`. The result of a probe that a change to `misconfigured` overtook is dropped: it read the server
//! with a connection or a verdict from before the change. At the change to `misconfigured`, the pool closes its idle
//! connections. A query that succeeds on a `down` source gives `up` only when the last probe passed.
//!
//! The server reads the notices: [`RedisSource::watch_state`] for the lines `source.up`, `source.down` and
//! `source.misconfigured`, [`RedisSource::last_probe`] for the reason, and
//! [`RedisSource::take_advice_changes`] for the lines `source.advice`. The source writes no log line itself.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use hune_core::frame::Frame;
use hune_core::ids::SourceId;
use hune_core::redis::KeyLists;
use tokio::sync::{Mutex as AsyncMutex, OnceCell, watch};
use tokio::time::{Instant, timeout_at};

use crate::admission::{Admission, AdmissionStats, Busy};
use crate::budget::{MAX_RESERVATION, ResultMemoryBudget};
use crate::config::{RedisSourceConfig, RedisTlsMode};
use crate::error::{Ceiling, ErrorCtx, SourceError, SourceSetupError};
use crate::postgres::AdviceChange;
use crate::redis::client::WireClient;
use crate::redis::erased::SharedClient;
use crate::redis::errors::{Outcome, map_error};
use crate::redis::exec::{self, Run};
use crate::redis::iface::{ConnectOptions, RedisClient, RedisError, ReplyCaps};
use crate::redis::probe::{Advice, probe_deadline, run_probe};
use crate::types::{EffectiveLimits, PreparedQuery, Probe, QueryCtx, SourceKind, SourceState};

/// The most advice changes that the source queues between two takes.
const MAX_NOTICES: usize = 64;

/// The most names of one `source.advice` line.
const MAX_ADVICE_NAMES: usize = 5;

/// The text that a viewer gets with `source_misconfigured` after a probe verdict. The reason, with the rules of
/// the account, goes to the log line `source.misconfigured` only.
const VIEWER_MISCONFIGURED: &str =
    "The source is misconfigured. The log line source.misconfigured of the server holds the reason.";

/// The text of `source_unavailable` for a source that passed no probe yet.
const NOT_VERIFIED: &str = "The source passed no probe yet: the server did not answer, or the account is not checked.";

/// How the source gets its client.
enum Maker {
    /// The real client, made at the first use from the options of the block.
    Wire(ConnectOptions),
    /// The client that the caller gave.
    Given,
}

/// The advice state that the probe keeps from one run to the next.
#[derive(Default)]
struct Notes {
    /// The advice of the last probe that read it. A probe that failed does not change it.
    advice: Vec<Advice>,
    /// The advice changes that nobody took yet.
    queue: Vec<AdviceChange>,
}

struct Inner {
    config: RedisSourceConfig,
    maker: Maker,
    client: OnceCell<SharedClient>,
    admission: Admission,
    state: AtomicU8,
    state_tx: watch::Sender<SourceState>,
    /// True after a probe that passed, until the next `misconfigured` state. A query reaches the server only
    /// when it is true.
    verified: AtomicBool,
    /// True when the last probe that ran passed. A query that succeeds on a `down` source gives `up` only then.
    last_probe_passed: AtomicBool,
    probe_lock: AsyncMutex<()>,
    probe_seq: AtomicU64,
    /// The count of the changes to `misconfigured`. A probe that started before the last change drops its result.
    misconfigured_epoch: AtomicU64,
    /// The count of the queries that got `source_unavailable`. A probe that started before the last one and ends
    /// `up` drops its result: its answer is older than the failure of the query.
    unavailable_epoch: AtomicU64,
    /// Held while a verdict changes the state: the end of a probe, and a query that sets `misconfigured` or `down`.
    verdict: Mutex<()>,
    last_probe: Mutex<Option<Probe>>,
    notes: Mutex<Notes>,
    /// What a watcher of the state reads at each change: the new state and the detail of `last_probe` for it.
    #[cfg(test)]
    seen_at_change: Mutex<Vec<(SourceState, Option<String>)>>,
}

/// One Redis, KeyDB or Valkey source (8f). A clone shares the client, the admission and the state.
#[derive(Clone)]
pub struct RedisSource {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for RedisSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RedisSource").field("id", &self.inner.config.id).field("state", &self.state()).finish()
    }
}

fn check(cond: bool, message: &str) -> Result<(), SourceSetupError> {
    if cond { Ok(()) } else { Err(SourceSetupError::new(message)) }
}

/// Keeps the state `misconfigured` after a probe that only met a fault (8f.13).
fn sticky(previous: SourceState, state: SourceState) -> SourceState {
    if previous == SourceState::Misconfigured && state == SourceState::Down {
        SourceState::Misconfigured
    } else {
        state
    }
}

impl RedisSource {
    /// Makes the source with the real client, from its settings and the shared memory budget of the results in
    /// flight (`server.max_result_memory_bytes`, 8f.7, 8.8). It opens no connection and sends nothing on the
    /// network. The state is `unknown` until the first probe.
    ///
    /// # Errors
    ///
    /// A value is out of range.
    pub fn new(config: RedisSourceConfig, budget: ResultMemoryBudget) -> Result<RedisSource, SourceSetupError> {
        let options = ConnectOptions::from_config(&config);
        RedisSource::build(config, budget, Maker::Wire(options), OnceCell::new())
    }

    /// Makes the source with a client of the interface of 8f.17. The state is `unknown` until the first probe.
    ///
    /// # Errors
    ///
    /// A value is out of range.
    pub fn with_client<C>(
        config: RedisSourceConfig,
        budget: ResultMemoryBudget,
        client: C,
    ) -> Result<RedisSource, SourceSetupError>
    where
        C: RedisClient + 'static,
        C::Conn: 'static,
    {
        RedisSource::build(config, budget, Maker::Given, OnceCell::new_with(Some(SharedClient::new(client))))
    }

    fn build(
        config: RedisSourceConfig,
        budget: ResultMemoryBudget,
        maker: Maker,
        client: OnceCell<SharedClient>,
    ) -> Result<RedisSource, SourceSetupError> {
        check(!config.host.is_empty(), "host: the value is empty")?;
        check(config.port >= 1, "port: the value is 0")?;
        check(config.tls_mode == RedisTlsMode::Disable || config.tls_ca_pem.is_some(), "ca_file: the block has no CA")?;
        check(!config.user.is_empty(), "user: the value is empty")?;
        check(config.user != "default", "user: the value is default")?;
        check(!config.password.is_empty(), "password: the value is empty")?;
        check(!config.key_lists.keys().is_empty(), "keys: the list is empty")?;
        check(!config.limits.connect_timeout.is_zero(), "connect_timeout: the value is 0")?;
        check(config.limits.max_execution_time >= Duration::from_secs(1), "max_execution_time: the value is below 1s")?;
        check(config.limits.max_result_rows >= 1, "max_result_rows: the value is below 1")?;
        check(config.limits.max_result_bytes >= 1, "max_result_bytes: the value is below 1")?;
        check(
            config.limits.max_result_bytes.saturating_mul(2) <= MAX_RESERVATION,
            "max_result_bytes: twice the value is above 4294967295",
        )?;
        check(config.max_value_bytes >= 1, "max_value_bytes: the value is below 1")?;
        check(
            config.max_value_bytes <= config.limits.max_result_bytes,
            "max_value_bytes: the value is above max_result_bytes",
        )?;
        check(config.max_scan_steps >= 1, "max_scan_steps: the value is below 1")?;
        check(config.scan_count >= 1, "scan_count: the value is below 1")?;
        check(config.limits.max_concurrent >= 1, "max_concurrent: the value is below 1")?;
        check(config.limits.max_concurrent_per_subject != Some(0), "max_concurrent_per_subject: the value is 0")?;
        let admission = Admission::new(
            config.limits.max_concurrent,
            config.limits.max_concurrent_per_subject,
            config.limits.queue_wait,
            budget,
            config.limits.max_result_bytes * 2,
        );
        let (state_tx, _) = watch::channel(SourceState::Unknown);
        Ok(RedisSource {
            inner: Arc::new(Inner {
                config,
                maker,
                client,
                admission,
                state: AtomicU8::new(SourceState::Unknown.to_u8()),
                state_tx,
                verified: AtomicBool::new(false),
                last_probe_passed: AtomicBool::new(false),
                probe_lock: AsyncMutex::new(()),
                probe_seq: AtomicU64::new(0),
                misconfigured_epoch: AtomicU64::new(0),
                unavailable_epoch: AtomicU64::new(0),
                verdict: Mutex::new(()),
                last_probe: Mutex::new(None),
                notes: Mutex::new(Notes::default()),
                #[cfg(test)]
                seen_at_change: Mutex::new(Vec::new()),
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
        SourceKind::Redis
    }

    /// Gives the lists `keys` and `redact` of the block (7.83). The expansion of a query checks its keys with them.
    pub fn key_lists(&self) -> &KeyLists {
        &self.inner.config.key_lists
    }

    /// Gives the state of 8f.13.
    pub fn state(&self) -> SourceState {
        SourceState::from_u8(self.inner.state.load(Ordering::Acquire))
    }

    /// Gives a receiver that sees each change of the state. The server uses it for the log lines `source.up`,
    /// `source.down` and `source.misconfigured` and for the metric `hune_source_up`.
    pub fn watch_state(&self) -> watch::Receiver<SourceState> {
        self.inner.state_tx.subscribe()
    }

    /// Gives the counters of the admission (8f.11), for the metrics of section 14.
    pub fn admission_stats(&self) -> AdmissionStats {
        self.inner.admission.stats()
    }

    /// Gives the result of the last probe, or `None` before the first one. The field `detail` of a
    /// `misconfigured` probe holds the reason of the log line `source.misconfigured`, for example `R1: +@all`.
    pub fn last_probe(&self) -> Option<Probe> {
        self.inner.last_probe.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Gives the advice changes that the probes found since the last call, oldest first. The server writes one
    /// `source.advice` line for each change (8f.13). At most 64 changes wait: a source that nobody drains drops
    /// the oldest ones.
    pub fn take_advice_changes(&self) -> Vec<AdviceChange> {
        std::mem::take(&mut self.inner.notes.lock().unwrap_or_else(PoisonError::into_inner).queue)
    }

    /// The check R0 is the check of the versions, so this source never writes `source.version_unsupported`
    /// (8f.13). The method has the shape of the other sources and gives an empty list.
    pub fn take_version_unsupported(&self) -> Vec<String> {
        Vec::new()
    }

    /// Gives the client, and makes the real client at its first use.
    async fn client(&self) -> Result<SharedClient, RedisError> {
        let inner = &self.inner;
        inner
            .client
            .get_or_try_init(|| async {
                match &inner.maker {
                    Maker::Wire(options) => WireClient::connect(options.clone())
                        .await
                        .map(|c| SharedClient::new(c.with_open_wait(inner.config.limits.queue_wait))),
                    Maker::Given => Err(RedisError::network("The source has no client.")),
                }
            })
            .await
            .cloned()
    }

    /// Changes the state. The caller writes `last_probe` first: a watcher reads the reason at the change.
    fn set_state(&self, new: SourceState) -> SourceState {
        let prev = SourceState::from_u8(self.inner.state.swap(new.to_u8(), Ordering::AcqRel));
        if prev != new {
            self.inner.state_tx.send_replace(new);
            #[cfg(test)]
            {
                // The read of the watcher of the server, at the instant of the change.
                let detail = self.last_probe().filter(|p| p.state == new).and_then(|p| p.detail);
                self.inner.seen_at_change.lock().unwrap_or_else(PoisonError::into_inner).push((new, detail));
            }
        }
        if new == SourceState::Misconfigured {
            self.inner.misconfigured_epoch.fetch_add(1, Ordering::AcqRel);
            self.inner.verified.store(false, Ordering::Release);
            // The pool closes its idle connections at the change (8f.13). A connection in use closes at the end
            // of its query, because a query that fails never gives its connection back.
            if let Some(client) = self.inner.client.get() {
                client.close_idle();
            }
        }
        prev
    }

    /// Changes the state from `from` to `to` only when the state is still `from`. A verdict of a probe that came
    /// in the meantime wins.
    fn set_state_if(&self, from: SourceState, to: SourceState) {
        let swapped =
            self.inner.state.compare_exchange(from.to_u8(), to.to_u8(), Ordering::AcqRel, Ordering::Acquire).is_ok();
        if swapped && from != to {
            self.inner.state_tx.send_replace(to);
        }
    }

    /// Updates the state after a query (8f.9, 8f.13). `source_misconfigured` and `source_unavailable` change the
    /// state. A success sets `up` on a `down` source only when the last probe passed.
    fn note_result(&self, result: &Result<Frame, SourceError>) {
        match result {
            Ok(_) => {
                if self.inner.verified.load(Ordering::Acquire) && self.inner.last_probe_passed.load(Ordering::Acquire) {
                    self.set_state_if(SourceState::Down, SourceState::Up);
                }
            }
            Err(SourceError::SourceUnavailable { .. }) => {
                let _verdict = self.inner.verdict.lock().unwrap_or_else(PoisonError::into_inner);
                self.inner.unavailable_epoch.fetch_add(1, Ordering::AcqRel);
                self.set_state_if(SourceState::Up, SourceState::Down);
                self.set_state_if(SourceState::Unknown, SourceState::Down);
            }
            Err(SourceError::SourceMisconfigured { message, .. }) => {
                let _verdict = self.inner.verdict.lock().unwrap_or_else(PoisonError::into_inner);
                // The reason goes in the last probe before the change of the state, so the watcher of the
                // server reads it for the log line `source.misconfigured`. The text of the error is fixed: it
                // names no rule of the account.
                *self.inner.last_probe.lock().unwrap_or_else(PoisonError::into_inner) = Some(Probe {
                    state: SourceState::Misconfigured,
                    previous: self.state(),
                    version: None,
                    version_supported: None,
                    detail: Some(message.clone()),
                });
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

    fn not_verified_error(&self) -> SourceError {
        SourceError::SourceUnavailable { source: self.inner.config.id.clone(), message: NOT_VERIFIED.to_owned() }
    }

    /// Runs one query within the limits and gives one frame (7.88).
    ///
    /// The future is safe to drop. A drop while the query runs closes the connection of the query and gives the
    /// permits back (8f.8).
    pub async fn query(
        &self,
        query: PreparedQuery,
        limits: EffectiveLimits,
        ctx: QueryCtx,
    ) -> Result<Frame, SourceError> {
        let id = &self.inner.config.id;
        let PreparedQuery::RedisQuery { plan, .. } = query else {
            // The server sends a query of the kind of the source. A mismatch is a fault of the caller.
            return Err(SourceError::SourceBadResponse {
                source: id.clone(),
                query_id: ctx.query_id,
                message: "The prepared query is not a Redis query.".to_owned(),
            });
        };
        // A ceiling of 0 gives an error before a command (8f.9, 8.5).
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
        // The wait in the queue starts at the arrival and ends when the query gets its permits or the admission
        // refuses it (8f.11). The wait for the first probe of an unknown source counts.
        let arrival = Instant::now();
        let deadline = self.inner.admission.deadline();
        match self.state() {
            SourceState::Misconfigured => return Err(self.misconfigured_error()),
            SourceState::Unknown => {
                // A query on an unknown source waits for the first probe, within `queue_wait` (8f.13).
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
        // No probe passed since the start or since the last `misconfigured` state: nothing goes to the server.
        if !self.inner.verified.load(Ordering::Acquire) {
            ctx.queue_wait.set(arrival.elapsed());
            return Err(self.not_verified_error());
        }
        let permits =
            self.inner.admission.acquire_keeping(ctx.admission_subject(), deadline, ctx.keep_memory.as_ref()).await;
        ctx.queue_wait.set(arrival.elapsed());
        let permits = permits.map_err(|why| self.busy(why))?;
        if !self.inner.verified.load(Ordering::Acquire) {
            // A change to `misconfigured` came between the check and the permits.
            return Err(self.misconfigured_error());
        }
        let result = match self.client().await {
            Ok(client) => {
                let run = Run {
                    source: id,
                    plan: &plan,
                    limits: &limits,
                    query_id: ctx.query_id,
                    config: &self.inner.config,
                };
                exec::run(&client, &run).await
            }
            Err(e) => {
                let ectx = ErrorCtx { source: id, query_id: ctx.query_id, limits: &limits };
                Err(exec::client_error(&ectx, &e, &ReplyCaps::control(), exec::query_name(&plan), ""))
            }
        };
        drop(permits);
        self.note_result(&result);
        result
    }

    /// Runs the first probe when no result exists. One probe runs at a time.
    async fn first_probe(&self) {
        let _guard = self.inner.probe_lock.lock().await;
        if self.state() == SourceState::Unknown {
            self.run_probe().await;
        }
    }

    /// Runs the probe of 8f.13 and gives its result.
    ///
    /// The probe takes no permit of the admission. One probe runs at a time: a call that waits for another probe
    /// gives the result of that probe. The deadline of the whole probe is `connect_timeout` plus 10 s. The caller
    /// runs it at start and every 30 s.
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
        let epoch = self.inner.misconfigured_epoch.load(Ordering::Acquire);
        let down_epoch = self.inner.unavailable_epoch.load(Ordering::Acquire);
        let previous = self.state();
        let (probe, advice) = self.probe_steps(previous).await;
        let _verdict = self.inner.verdict.lock().unwrap_or_else(PoisonError::into_inner);
        if self.inner.misconfigured_epoch.load(Ordering::Acquire) != epoch {
            // A change to `misconfigured` came while the probe ran: its result is dropped (V-01). The state, the
            // flags and the last probe stay. The next probe starts after the change.
            return self.last_probe().unwrap_or(probe);
        }
        if probe.state == SourceState::Up && self.inner.unavailable_epoch.load(Ordering::Acquire) != down_epoch {
            // A query got `source_unavailable` while the probe ran, so the `up` of the probe is older than that
            // failure. It does not replace `down`. The next probe starts after the failure.
            return self.last_probe().unwrap_or(probe);
        }
        // The last probe decides if a query can set `up` again: a probe that faults keeps `down`.
        self.inner.last_probe_passed.store(probe.state == SourceState::Up, Ordering::Release);
        if probe.state == SourceState::Up {
            // The flag comes before the state: a query that sees `up` finds it.
            self.inner.verified.store(true, Ordering::Release);
        }
        // The last probe comes before the state: the watcher of the server reads its reason at the change.
        *self.inner.last_probe.lock().unwrap_or_else(PoisonError::into_inner) = Some(probe.clone());
        self.set_state(probe.state);
        if let Some(advice) = advice {
            self.keep_notes(&advice);
        }
        self.inner.probe_seq.fetch_add(1, Ordering::AcqRel);
        probe
    }

    /// Runs the checks within the deadline of the probe. It gives the probe, and the advice when the checks ran to
    /// the end with no failure.
    async fn probe_steps(&self, previous: SourceState) -> (Probe, Option<Vec<Advice>>) {
        let config = &self.inner.config;
        let steps = async {
            let client = self.client().await?;
            run_probe(&client, &config.user, config.account_check, config.key_lists.keys()).await
        };
        let (state, detail, advice) = match tokio::time::timeout(probe_deadline(config.limits.connect_timeout), steps)
            .await
        {
            Ok(Ok(report)) => match report.failure {
                None => (SourceState::Up, None, Some(report.advice)),
                Some(f) => (SourceState::Misconfigured, Some(f.reason), None),
            },
            Ok(Err(e)) => match map_error(&e, &ReplyCaps::control()) {
                Outcome::Misconfigured { reason } => (SourceState::Misconfigured, Some(reason.to_owned()), None),
                _ => (
                    SourceState::Down,
                    Some(format!("The probe did not get a good answer from the Redis server: {}", e.detail)),
                    None,
                ),
            },
            Err(_) => {
                (SourceState::Down, Some("The probe did not end within connect_timeout plus 10 s.".to_owned()), None)
            }
        };
        let kept = sticky(previous, state);
        let detail = match (state, kept) {
            (SourceState::Down, SourceState::Misconfigured) => {
                detail.map(|d| format!("{d} The source stays misconfigured until a probe passes."))
            }
            _ => detail,
        };
        (Probe { state: kept, previous, version: None, version_supported: None, detail }, advice)
    }

    /// Keeps the advice of a probe that ran to the end, and queues the changes (8f.13).
    fn keep_notes(&self, advice: &[Advice]) {
        let mut notes = self.inner.notes.lock().unwrap_or_else(PoisonError::into_inner);
        let changes: Vec<AdviceChange> = advice
            .iter()
            .filter(|a| !notes.advice.contains(a))
            .map(|a| AdviceChange { check: a.check, names: a.names.iter().take(MAX_ADVICE_NAMES).cloned().collect() })
            .collect();
        notes.queue.extend(changes);
        notes.advice = advice.to_vec();
        let excess = notes.queue.len().saturating_sub(MAX_NOTICES);
        notes.queue.drain(..excess);
    }
}

#[cfg(test)]
mod tests;
