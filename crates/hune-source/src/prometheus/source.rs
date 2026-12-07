// SPDX-License-Identifier: MIT OR Apache-2.0
//! The type `PromSource` (8d.2, 8d.7, 8d.9, 8d.11).
//!
//! A `PromSource` is a cheap handle (`Clone`) to the shared state of one `prometheus "<id>"` block: its client, its
//! admission, its state and its last probe. The methods have the names and the types of the methods of the other
//! sources, so `AnySource` dispatches to it in the same way.
//!
//! # A query
//!
//! 1. A ceiling of 0 gives `403 ceiling_exceeded` before Hune sends a request (8d.8).
//! 2. The state gates the query (8d.11): `misconfigured` fails at once, and `unknown` waits for the first probe
//!    within `queue_wait`. A source that passed no probe since the start, or since its last `misconfigured`
//!    verdict, sends nothing to the server. A `down` source that passed a probe still goes to the server.
//! 3. The admission of 8.8 gives the permits (`max_concurrent`, `queue_wait`, the limit of one subject, and the
//!    memory budget of `2 x max_result_bytes`). The wait can be long, so the gate of step 2 runs again after it.
//! 4. The plan becomes one request of the closed enum (8d.5). The client sends it with `limit` and `timeout`, and
//!    the decoder of `hune-core` makes the frame in `spawn_blocking`, within the same deadline.
//!
//! The future of [`PromSource::query`] is safe to drop: the connection closes, so the server cancels the query
//! (8d.7), and the permits come back. A decode that runs at the drop ends on its own and then gives the permits back.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use hune_core::frame::{Frame, FrameStats};
use hune_core::ids::SourceId;
use hune_core::prom::{FrameCaps, PromPlan, decode_frame_owned};
use tokio::sync::{Mutex as AsyncMutex, watch};
use tokio::time::{Instant, timeout_at};

use crate::admission::{Admission, AdmissionStats, Busy, Permits};
use crate::budget::{MAX_RESERVATION, ResultMemoryBudget};
use crate::config::PromSourceConfig;
use crate::error::{Ceiling, ErrorCtx, SourceError, SourceSetupError, exec_seconds};
use crate::postgres::AdviceChange;
use crate::prometheus::client::{Backend, HttpClient, PromClient, deadline_after};
use crate::prometheus::errors::{KeyLimits, map_client, map_fault};
use crate::prometheus::fake::FakeProm;
use crate::prometheus::probe::{self, ProbeConfig};
use crate::prometheus::request::{LabelName, PromRequest, TimeText};
use crate::types::{EffectiveLimits, PreparedQuery, Probe, QueryCtx, SourceKind, SourceState, Uuid};

/// The text that a viewer gets with `source_misconfigured` after a probe verdict. The reason, with the check and
/// the name of the flag, goes to the log line `source.misconfigured` only.
const VIEWER_MISCONFIGURED: &str =
    "The source is misconfigured. The log line source.misconfigured of the server holds the reason.";

/// The text of `source_unavailable` for a source that passed no probe yet.
const NOT_VERIFIED: &str =
    "The source passed no probe yet: the server did not answer, or a check did not run to the end.";

/// What the last verdict lets through (8d.11). A verdict is a probe that passes or a `misconfigured` state. A
/// fault of a probe, for example a timeout or a status 503, is not a verdict: it changes no gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Gate {
    /// No probe passed since the start, and no check failed.
    Unverified = 0,
    /// A probe passed, and no `misconfigured` verdict came after it.
    Verified = 1,
    /// The last verdict was `misconfigured`, and no probe passed after it.
    Refused = 2,
}

impl Gate {
    fn from_u8(v: u8) -> Gate {
        match v {
            1 => Gate::Verified,
            2 => Gate::Refused,
            _ => Gate::Unverified,
        }
    }
}

struct Inner {
    config: PromSourceConfig,
    client: Backend,
    admission: Admission,
    state: AtomicU8,
    state_tx: watch::Sender<SourceState>,
    /// The [`Gate`] of the last verdict. A query reaches the server only when it is `Verified`.
    gate: AtomicU8,
    /// True when the last probe that ran passed. The state `up` needs it: a query that succeeds on a `down`
    /// source gives `up` only when the last probe passed (8d.11).
    last_probe_passed: AtomicBool,
    probe_lock: AsyncMutex<()>,
    probe_seq: AtomicU64,
    last_probe: Mutex<Option<Probe>>,
    /// The time from the start of a request to its deadline. `None` means the value of 8d.7. The tests set a
    /// short one.
    deadline: Option<Duration>,
}

/// One Prometheus source (8d). A clone shares the client, the admission and the state.
#[derive(Clone)]
pub struct PromSource {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for PromSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PromSource").field("id", &self.inner.config.id).field("state", &self.state()).finish()
    }
}

fn check(cond: bool, message: &str) -> Result<(), SourceSetupError> {
    if cond { Ok(()) } else { Err(SourceSetupError::new(message)) }
}

impl PromSource {
    /// Makes the source with the real client from its settings and the shared memory budget of the results in
    /// flight (`server.max_result_memory_bytes`, 8d.6, 8.8). It opens no connection and sends nothing on the
    /// network. The state is `unknown` until the first probe.
    ///
    /// # Errors
    /// A value is out of range, `tls` does not match `https`, or a name or a secret cannot go in an HTTP header.
    pub fn new(config: PromSourceConfig, budget: ResultMemoryBudget) -> Result<PromSource, SourceSetupError> {
        let client = Backend::Http(HttpClient::new(&config)?);
        PromSource::build(config, budget, client, None)
    }

    /// Makes the source with a fake client, for the tests. The state is `unknown` until the first probe.
    ///
    /// # Errors
    /// A value is out of range.
    pub fn with_fake(
        config: PromSourceConfig,
        budget: ResultMemoryBudget,
        fake: FakeProm,
    ) -> Result<PromSource, SourceSetupError> {
        PromSource::build(config, budget, Backend::Fake(fake), None)
    }

    /// Makes the source with a fake client and a short deadline for each request, for the tests.
    ///
    /// # Errors
    /// A value is out of range.
    pub fn with_fake_deadline(
        config: PromSourceConfig,
        budget: ResultMemoryBudget,
        fake: FakeProm,
        deadline: Duration,
    ) -> Result<PromSource, SourceSetupError> {
        PromSource::build(config, budget, Backend::Fake(fake), Some(deadline))
    }

    /// Makes the source with the real client and a short deadline for each request, for the tests.
    ///
    /// # Errors
    /// A value is out of range, or the TLS settings or a header are not valid.
    pub fn with_deadline(
        config: PromSourceConfig,
        budget: ResultMemoryBudget,
        deadline: Duration,
    ) -> Result<PromSource, SourceSetupError> {
        let client = Backend::Http(HttpClient::new(&config)?);
        PromSource::build(config, budget, client, Some(deadline))
    }

    fn build(
        config: PromSourceConfig,
        budget: ResultMemoryBudget,
        client: Backend,
        deadline: Option<Duration>,
    ) -> Result<PromSource, SourceSetupError> {
        check(!config.host.is_empty(), "url: the host is empty")?;
        check(config.port != 0, "url: the port is 0")?;
        check(config.limits.max_concurrent >= 1, "max_concurrent: the value is below 1")?;
        check(config.limits.max_concurrent_per_subject != Some(0), "max_concurrent_per_subject: the value is 0")?;
        check(config.limits.max_result_rows >= 1, "max_result_rows: the value is below 1")?;
        check(config.limits.max_result_bytes >= 1, "max_result_bytes: the value is below 1")?;
        check(
            config.limits.max_result_bytes.saturating_mul(2) <= MAX_RESERVATION,
            "max_result_bytes: twice the value is above 4294967295",
        )?;
        check(config.max_series >= 1, "max_series: the value is below 1")?;
        check(config.max_query_size >= 1, "max_query_size: the value is below 1")?;
        check(config.limits.max_execution_time >= Duration::from_secs(1), "max_execution_time: the value is below 1s")?;
        check(!config.limits.connect_timeout.is_zero(), "connect_timeout: the value is 0")?;
        let admission = Admission::new(
            config.limits.max_concurrent,
            config.limits.max_concurrent_per_subject,
            config.limits.queue_wait,
            budget,
            config.limits.max_result_bytes * 2,
        );
        let (state_tx, _) = watch::channel(SourceState::Unknown);
        Ok(PromSource {
            inner: Arc::new(Inner {
                config,
                client,
                admission,
                state: AtomicU8::new(SourceState::Unknown.to_u8()),
                state_tx,
                gate: AtomicU8::new(Gate::Unverified as u8),
                last_probe_passed: AtomicBool::new(false),
                probe_lock: AsyncMutex::new(()),
                probe_seq: AtomicU64::new(0),
                last_probe: Mutex::new(None),
                deadline,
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
        SourceKind::Prometheus
    }

    /// Gives the state of 8d.11.
    pub fn state(&self) -> SourceState {
        SourceState::from_u8(self.inner.state.load(Ordering::Acquire))
    }

    /// Gives a receiver that sees each change of the state. The server uses it for the log lines
    /// `source.up`, `source.down` and `source.misconfigured` and for the metric `hune_source_up`.
    pub fn watch_state(&self) -> watch::Receiver<SourceState> {
        self.inner.state_tx.subscribe()
    }

    /// Gives the counters of the admission (8d.9), for the metrics of section 14.
    pub fn admission_stats(&self) -> AdmissionStats {
        self.inner.admission.stats()
    }

    /// Gives the result of the last probe, or `None` before the first one.
    pub fn last_probe(&self) -> Option<Probe> {
        self.inner.last_probe.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// A Prometheus source has no advice (8d.11). The method has the shape of the other sources and gives an
    /// empty list.
    pub fn take_advice_changes(&self) -> Vec<AdviceChange> {
        Vec::new()
    }

    /// The versions of the compatible servers are not comparable, so this source never writes
    /// `source.version_unsupported` (8d.11). The method gives an empty list.
    pub fn take_version_unsupported(&self) -> Vec<String> {
        Vec::new()
    }

    fn set_state(&self, new: SourceState) -> SourceState {
        let prev = SourceState::from_u8(self.inner.state.swap(new.to_u8(), Ordering::AcqRel));
        if prev != new {
            self.inner.state_tx.send_replace(new);
        }
        if new == SourceState::Misconfigured {
            self.inner.gate.store(Gate::Refused as u8, Ordering::Release);
            // The pool closes its idle connections at the change (8d.11).
            self.inner.client.close_idle();
        }
        prev
    }

    fn gate(&self) -> Gate {
        Gate::from_u8(self.inner.gate.load(Ordering::Acquire))
    }

    /// Lets a query go to the server only after a probe that passed, with no `misconfigured` verdict after it
    /// (8d.11, 8d.3 rule 3). A source whose last verdict was `misconfigured` gives `502 source_misconfigured`, also
    /// when a later fault of a probe set `down`. A source that passed no probe yet gives `503 source_unavailable`.
    fn check_gate(&self) -> Result<(), SourceError> {
        match self.gate() {
            Gate::Verified if self.state() != SourceState::Misconfigured => Ok(()),
            Gate::Unverified => Err(self.not_verified_error()),
            Gate::Verified | Gate::Refused => Err(self.misconfigured_error()),
        }
    }

    /// Changes the state from `from` to `to` only when the state is still `from`. A verdict of a probe that came in
    /// the meantime wins.
    fn set_state_if(&self, from: SourceState, to: SourceState) {
        let swapped =
            self.inner.state.compare_exchange(from.to_u8(), to.to_u8(), Ordering::AcqRel, Ordering::Acquire).is_ok();
        if swapped && from != to {
            self.inner.state_tx.send_replace(to);
        }
    }

    /// Updates the state after a query (8d.11). A query never moves a `misconfigured` state to another one: only a
    /// probe that passes does. A success sets `up` on a `down` source only when the last probe passed. A
    /// `source_unavailable` marks the source `down`, except for the statuses that change no state.
    fn note_result(&self, result: &Result<Frame, SourceError>, changes_state: bool) {
        match result {
            Ok(_) => {
                if self.gate() == Gate::Verified && self.inner.last_probe_passed.load(Ordering::Acquire) {
                    self.set_state_if(SourceState::Down, SourceState::Up);
                }
            }
            Err(SourceError::SourceUnavailable { .. }) if changes_state => {
                self.set_state_if(SourceState::Up, SourceState::Down);
                self.set_state_if(SourceState::Unknown, SourceState::Down);
            }
            Err(SourceError::SourceMisconfigured { message, .. }) => {
                let previous = self.set_state(SourceState::Misconfigured);
                // The reason goes in the last probe, so the server writes it in the log line
                // `source.misconfigured`. The viewer gets the text of the error, which is fixed.
                *self.inner.last_probe.lock().unwrap_or_else(PoisonError::into_inner) = Some(Probe {
                    state: SourceState::Misconfigured,
                    previous,
                    version: None,
                    version_supported: None,
                    detail: Some(message.clone()),
                });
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

    /// The time from the start of a request to its deadline (8d.7).
    fn request_deadline(&self, limits: &EffectiveLimits) -> Duration {
        self.inner.deadline.unwrap_or_else(|| deadline_after(limits.max_execution_time))
    }

    /// Runs one prepared query within the limits and gives one frame (7.57, 7.58).
    ///
    /// The future is safe to drop. A drop while the request runs closes its connection, and the server cancels the
    /// query (8d.7).
    pub async fn query(
        &self,
        query: PreparedQuery,
        limits: EffectiveLimits,
        ctx: QueryCtx,
    ) -> Result<Frame, SourceError> {
        let id = &self.inner.config.id;
        let PreparedQuery::PromQuery { plan } = query else {
            // The server sends a query of the kind of the source. A mismatch is a fault of the caller.
            return Err(SourceError::SourceBadResponse {
                source: id.clone(),
                query_id: ctx.query_id,
                message: "The prepared query is not a Prometheus query.".to_owned(),
            });
        };
        // A ceiling of 0 gives an error before the send (8d.8, 8.5).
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
        // refuses it (8.8). The wait for the first probe of an unknown source counts.
        let arrival = Instant::now();
        let deadline = self.inner.admission.deadline();
        match self.state() {
            SourceState::Misconfigured => return Err(self.misconfigured_error()),
            SourceState::Unknown => {
                // A query on an unknown source waits for the first probe, within `queue_wait` (8d.11).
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
        // No probe passed since the start or since the last `misconfigured` verdict: nothing goes to the server.
        if let Err(e) = self.check_gate() {
            ctx.queue_wait.set(arrival.elapsed());
            return Err(e);
        }
        let permits =
            self.inner.admission.acquire_keeping(ctx.admission_subject(), deadline, ctx.keep_memory.as_ref()).await;
        ctx.queue_wait.set(arrival.elapsed());
        let permits = permits.map_err(|why| self.busy(why))?;
        // The wait for the permits can last `queue_wait`: a verdict of a probe in that time applies.
        self.check_gate()?;
        let (result, changes_state) = self.execute(&plan, &limits, ctx.query_id, permits).await;
        self.note_result(&result, changes_state);
        result
    }

    /// Makes the request of a plan with `limit` and `timeout` (8d.5, 8d.6).
    fn request_of(&self, plan: &PromPlan, limits: &EffectiveLimits) -> Result<PromRequest, SourceError> {
        let rows = limits.max_result_rows;
        let cap = |n: u64| u32::try_from(n.saturating_add(1)).unwrap_or(u32::MAX);
        // `limit` for the series: `min(max_series, R) + 1`. For the names: `R + 1`.
        let series_limit = cap(u64::from(self.inner.config.max_series).min(rows));
        let names_limit = cap(rows);
        let timeout_s = u32::try_from(exec_seconds(limits)).unwrap_or(u32::MAX);
        let ms = |v: i64| TimeText::from_ms(v);
        Ok(match plan {
            PromPlan::Range(p) => PromRequest::QueryRange {
                query: p.query.clone(),
                start: ms(p.start_ms),
                end: ms(p.end_ms),
                step: ms(i64::try_from(p.step_ms).unwrap_or(i64::MAX)),
                timeout_s,
                limit: series_limit,
            },
            PromPlan::Instant(p) => {
                PromRequest::Query { query: p.query.clone(), time: Some(ms(p.time_ms)), timeout_s, limit: series_limit }
            }
            PromPlan::LabelNames(p) => {
                PromRequest::Labels { start: ms(p.start_ms), end: ms(p.end_ms), limit: names_limit }
            }
            PromPlan::LabelValues(p) => {
                let label = LabelName::new(&p.label).ok_or_else(|| SourceError::Internal {
                    message: "The plan holds a label name that 7.56 refuses.".to_owned(),
                })?;
                PromRequest::LabelValues {
                    label,
                    selector: p.selector.clone(),
                    start: ms(p.start_ms),
                    end: ms(p.end_ms),
                    limit: names_limit,
                }
            }
        })
    }

    /// Sends the request of the plan and decodes the answer. It gives the result and the flag of the state.
    ///
    /// The decode is CPU work, so it runs in `spawn_blocking`, never on an async worker, within the deadline of the
    /// request. The permits move into the task of the decode. A deadline or a drop of the future leaves the decode to
    /// end on its own: the caps of 8d.6 bound it, and the permits come back at its end.
    async fn execute(
        &self,
        plan: &PromPlan,
        limits: &EffectiveLimits,
        query_id: Uuid,
        permits: Permits,
    ) -> (Result<Frame, SourceError>, bool) {
        let cfg = &self.inner.config;
        let ectx = ErrorCtx { source: &cfg.id, query_id, limits };
        let keys = KeyLimits { max_series: u64::from(cfg.max_series), max_result_bytes: cfg.limits.max_result_bytes };
        let request = match self.request_of(plan, limits) {
            Ok(r) => r,
            Err(e) => return (Err(e), false),
        };
        let started = Instant::now();
        let deadline = started + self.request_deadline(limits);
        let answer = match self.inner.client.send(&request, cfg.limits.max_result_bytes, deadline).await {
            Ok(a) => a,
            Err(e) => {
                let m = map_client(&ectx, keys, e);
                return (Err(m.error), m.changes_state);
            }
        };
        let caps = FrameCaps {
            max_rows: limits.max_result_rows,
            max_series: u64::from(cfg.max_series),
            max_result_bytes: cfg.limits.max_result_bytes,
        };
        let stats = FrameStats {
            elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            ..FrameStats::default()
        };
        // The decoder drops the body before it makes the frame (8d.6).
        let plan = plan.clone();
        let decode = tokio::task::spawn_blocking(move || {
            let frame = decode_frame_owned(
                &plan,
                answer.status,
                answer.content_type.as_deref(),
                answer.body,
                &caps,
                query_id.to_string(),
                stats,
            );
            (frame, permits)
        });
        match timeout_at(deadline, decode).await {
            Err(_) => (Err(ectx.timeout()), false),
            Ok(Err(_)) => (
                Err(SourceError::Internal { message: "The decoder of the answer stopped with no result.".to_owned() }),
                false,
            ),
            Ok(Ok((Ok(frame), _permits))) => (Ok(frame), true),
            Ok(Ok((Err(fault), _permits))) => {
                let m = map_fault(&ectx, keys, fault);
                (Err(m.error), m.changes_state)
            }
        }
    }

    /// Runs the first probe when no result exists. One probe runs at a time.
    async fn first_probe(&self) {
        let _guard = self.inner.probe_lock.lock().await;
        if self.state() == SourceState::Unknown {
            self.run_probe().await;
        }
    }

    /// Runs the probe of 8d.11 and gives its result.
    ///
    /// The probe takes no permit of the admission and writes no `query.run` line. One probe runs at a time: a call
    /// that waits for another probe gives the result of that probe. The deadline of the whole probe is
    /// `connect_timeout` plus 5 s. The caller runs it at start and every 30 s.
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
        let cfg = &self.inner.config;
        let outcome = probe::run(
            &self.inner.client,
            ProbeConfig { connect_timeout: cfg.limits.connect_timeout, flags_check: cfg.flags_check },
        )
        .await;
        self.inner.last_probe_passed.store(outcome.state == SourceState::Up, Ordering::Release);
        if outcome.state == SourceState::Up {
            // The gate opens before the state changes: a query that sees `up` finds it open.
            self.inner.gate.store(Gate::Verified as u8, Ordering::Release);
        }
        self.set_state(outcome.state);
        let probe = Probe {
            state: outcome.state,
            previous,
            version: outcome.version,
            version_supported: None,
            detail: outcome.detail,
        };
        *self.inner.last_probe.lock().unwrap_or_else(PoisonError::into_inner) = Some(probe.clone());
        self.inner.probe_seq.fetch_add(1, Ordering::AcqRel);
        probe
    }
}
