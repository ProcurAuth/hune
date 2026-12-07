// SPDX-License-Identifier: MIT OR Apache-2.0
//! The type `KafkaSource` (8c.2, 8c.10, 8c.11, 8c.13).
//!
//! A `KafkaSource` is a cheap handle (`Clone`) to the shared state of one `kafka "<id>"` block: its
//! connector, its client, its admission, its state and its last probe. The methods have the same names
//! and the same types as the methods of the other sources. Thus `AnySource` dispatches to it in the same way.
//!
//! # Two ways to make a source
//!
//! - [`KafkaSource::new`] makes a source with the real client [`WireClient`]. Each build has it: only the
//!   decompressors are behind a cargo feature (8c.2).
//! - [`KafkaSource::with_connector`] makes a source whose client comes from a [`KafkaConnector`]. The tests
//!   use the fake client of the module `fake`.
//!
//! # A query
//!
//! 1. The state gates the query (8c.13): `misconfigured` fails at once, and `unknown` waits for the first
//!    probe within `queue_wait`. A source that has passed no probe since the start, or since its last
//!    `misconfigured` verdict, sends nothing to a broker and gives `503 source_unavailable`.
//! 2. The admission of 8.8 gives the permits (`max_concurrent`, `queue_wait`, the limit of one subject, the
//!    memory budget of `2 x max_result_bytes`, 8c.7).
//! 3. `exec::run` does the steps of 8c.6 on the client within the deadline of 8c.8.
//!
//! The future of [`KafkaSource::query`] is safe to drop: the connections of the query close, and the
//! permits come back.
//!
//! # The probe and the notices
//!
//! [`KafkaSource::probe`] makes a new client with the connector. It runs `probe::run_probe` on it within
//! `connect_timeout` plus 10 s (8c.13), and it keeps the client when the probe passes. The client of a probe
//! that fails a mandatory check is dropped, so the connections close at the change to `misconfigured`. A
//! fault of the probe never moves a `misconfigured` source out of this state: only a probe that passes
//! does. The source keeps the advice of the last probe that ran to the end, and queues each change as an
//! [`AdviceChange`] for the server. A Kafka broker gives no product version, so there is no version notice
//! (8c.13). The source writes no log line itself.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use hune_core::frame::Frame;
use hune_core::ids::SourceId;
use tokio::sync::{Mutex as AsyncMutex, watch};
use tokio::time::{Instant, timeout_at};

use crate::admission::{Admission, AdmissionStats, Busy};
use crate::budget::{MAX_RESERVATION, ResultMemoryBudget};
use crate::config::{KafkaSaslMechanism, KafkaSourceConfig, KafkaTlsMode};
use crate::error::{Ceiling, SourceError, SourceSetupError};
use crate::kafka::client::WireClient;
use crate::kafka::erased::{ErasedClient, KafkaConnector};
use crate::kafka::exec::{self, Run};
use crate::kafka::iface::{ConnectOptions, KafkaClient};
use crate::kafka::probe::{self, Outcome as ProbeOutcome};
use crate::postgres::AdviceChange;
use crate::types::{EffectiveLimits, PreparedQuery, Probe, QueryCtx, SourceKind, SourceState};

/// The most advice changes that the source queues between two takes.
const MAX_NOTICES: usize = 64;

/// The text that a viewer gets with `source_misconfigured` after a probe verdict. The reason, with the
/// names of the account, goes to the log line `source.misconfigured` only.
const VIEWER_MISCONFIGURED: &str =
    "The source is misconfigured. The log line source.misconfigured of the server holds the reason.";

/// The text of `source_unavailable` for a source that passed no probe yet.
const NOT_VERIFIED: &str = "The source passed no probe yet: the brokers did not answer, or the account is not checked.";

/// The advice state that the probe keeps from one run to the next.
#[derive(Default)]
struct Notes {
    /// The advice of the last probe that read it. A probe that failed does not change it.
    advice: Vec<probe::Advice>,
    /// The advice changes that nobody took yet.
    queue: Vec<AdviceChange>,
}

struct Inner {
    config: KafkaSourceConfig,
    connector: KafkaConnector,
    /// The client of the last probe that passed.
    client: Mutex<Option<Arc<dyn ErasedClient>>>,
    admission: Admission,
    state: AtomicU8,
    state_tx: watch::Sender<SourceState>,
    /// True after a probe that passed, until the next `misconfigured` verdict. A query reaches a broker
    /// only when it is true.
    verified: AtomicBool,
    /// True when the last probe that ran passed. The state `up` needs it: a query that succeeds on a `down`
    /// source gives `up` only when the last probe passed (8c.13).
    last_probe_passed: AtomicBool,
    probe_lock: AsyncMutex<()>,
    probe_seq: AtomicU64,
    last_probe: Mutex<Option<Probe>>,
    notes: Mutex<Notes>,
    /// The time from the start of a query to its deadline. `None` means the value of 8c.8. The tests set a
    /// short one.
    deadline: Option<Duration>,
}

/// One Kafka source (8c). A clone shares the client, the admission and the state.
#[derive(Clone)]
pub struct KafkaSource {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for KafkaSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KafkaSource").field("id", &self.inner.config.id).field("state", &self.state()).finish()
    }
}

fn check(cond: bool, message: &str) -> Result<(), SourceSetupError> {
    if cond { Ok(()) } else { Err(SourceSetupError::new(message)) }
}

impl KafkaSource {
    /// Makes the source with the real client from its settings and the shared memory budget of the results
    /// in flight (`server.max_result_memory_bytes`, 8c.7, 8.8). It opens no connection and sends nothing on
    /// the network. The state is `unknown` until the first probe.
    ///
    /// # Errors
    ///
    /// A value is out of range.
    pub fn new(config: KafkaSourceConfig, budget: ResultMemoryBudget) -> Result<KafkaSource, SourceSetupError> {
        KafkaSource::with_client_type::<WireClient>(config, budget)
    }

    /// Makes the source with the client type `C`.
    ///
    /// # Errors
    ///
    /// A value is out of range.
    pub fn with_client_type<C: KafkaClient + 'static>(
        config: KafkaSourceConfig,
        budget: ResultMemoryBudget,
    ) -> Result<KafkaSource, SourceSetupError> {
        KafkaSource::with_connector(config, budget, KafkaConnector::of_type::<C>())
    }

    /// Makes the source with a connector. The state is `unknown` until the first probe. It opens no
    /// connection and sends nothing on the network.
    ///
    /// # Errors
    ///
    /// A value is out of range.
    pub fn with_connector(
        config: KafkaSourceConfig,
        budget: ResultMemoryBudget,
        connector: KafkaConnector,
    ) -> Result<KafkaSource, SourceSetupError> {
        KafkaSource::build(config, budget, connector, None)
    }

    fn build(
        config: KafkaSourceConfig,
        budget: ResultMemoryBudget,
        connector: KafkaConnector,
        deadline: Option<Duration>,
    ) -> Result<KafkaSource, SourceSetupError> {
        check(!config.brokers.is_empty(), "brokers: the list is empty")?;
        check(!config.topics.is_empty(), "topics: the list is empty")?;
        check(config.groups.as_ref().is_none_or(|g| !g.is_empty()), "groups: the list is empty")?;
        check(!config.client_id.is_empty(), "client_id: the value is empty")?;
        let login = config.sasl_mechanism != KafkaSaslMechanism::None;
        check(
            login == config.user.is_some() && login == config.password.is_some(),
            "user, password: they belong to a login only",
        )?;
        check(config.tls_mode == KafkaTlsMode::Disable || config.tls_ca_pem.is_some(), "ca_file: the block has no CA")?;
        check(config.limits.max_concurrent >= 1, "max_concurrent: the value is below 1")?;
        check(config.limits.max_concurrent_per_subject != Some(0), "max_concurrent_per_subject: the value is 0")?;
        check(config.limits.max_result_rows >= 1, "max_result_rows: the value is below 1")?;
        check(config.limits.max_result_bytes >= 1, "max_result_bytes: the value is below 1")?;
        check(
            config.limits.max_result_bytes.saturating_mul(2) <= MAX_RESERVATION,
            "max_result_bytes: twice the value is above 4294967295",
        )?;
        check(config.max_scan_offsets >= 1, "max_scan_offsets: the value is below 1")?;
        check(config.max_fetch_bytes >= 1, "max_fetch_bytes: the value is below 1")?;
        check(config.max_batch_bytes >= 1, "max_batch_bytes: the value is below 1")?;
        check(config.max_partitions >= 1, "max_partitions: the value is below 1")?;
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
        Ok(KafkaSource {
            inner: Arc::new(Inner {
                config,
                connector,
                client: Mutex::new(None),
                admission,
                state: AtomicU8::new(SourceState::Unknown.to_u8()),
                state_tx,
                verified: AtomicBool::new(false),
                last_probe_passed: AtomicBool::new(false),
                probe_lock: AsyncMutex::new(()),
                probe_seq: AtomicU64::new(0),
                last_probe: Mutex::new(None),
                notes: Mutex::new(Notes::default()),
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
        SourceKind::Kafka
    }

    /// Gives the state of 8c.13.
    pub fn state(&self) -> SourceState {
        SourceState::from_u8(self.inner.state.load(Ordering::Acquire))
    }

    /// Gives a receiver that sees each change of the state. The server uses it for the log lines
    /// `source.up`, `source.down` and `source.misconfigured` and for the metric `hune_source_up`.
    pub fn watch_state(&self) -> watch::Receiver<SourceState> {
        self.inner.state_tx.subscribe()
    }

    /// Gives the counters of the admission (8c.11), for the metrics of section 14.
    pub fn admission_stats(&self) -> AdmissionStats {
        self.inner.admission.stats()
    }

    /// Gives the result of the last probe, or `None` before the first one.
    pub fn last_probe(&self) -> Option<Probe> {
        self.inner.last_probe.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Tells if the source holds a client, that is, if a probe passed and no later verdict dropped it.
    pub fn has_client(&self) -> bool {
        self.client().is_some()
    }

    /// Gives the advice changes that the probes found since the last call, oldest first. The server writes
    /// one `source.advice` line for each change. At most 64 changes wait: a source that nobody drains drops
    /// the oldest ones.
    pub fn take_advice_changes(&self) -> Vec<AdviceChange> {
        std::mem::take(&mut self.inner.notes.lock().unwrap_or_else(PoisonError::into_inner).queue)
    }

    /// A Kafka broker gives no product version, so this source never writes `source.version_unsupported`
    /// (8c.13). The method has the shape of the other sources and gives an empty list.
    pub fn take_version_unsupported(&self) -> Vec<String> {
        Vec::new()
    }

    fn client(&self) -> Option<Arc<dyn ErasedClient>> {
        self.inner.client.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn set_client(&self, client: Option<Arc<dyn ErasedClient>>) {
        *self.inner.client.lock().unwrap_or_else(PoisonError::into_inner) = client;
    }

    fn set_state(&self, new: SourceState) -> SourceState {
        let prev = SourceState::from_u8(self.inner.state.swap(new.to_u8(), Ordering::AcqRel));
        if prev != new {
            self.inner.state_tx.send_replace(new);
        }
        if new == SourceState::Misconfigured {
            self.inner.verified.store(false, Ordering::Release);
            // The pools close their idle connections at the change (8c.13): the client drops, and a query
            // in flight keeps its own pointer until it ends.
            self.set_client(None);
        }
        prev
    }

    /// Changes the state from `from` to `to` only when the state is still `from`. A verdict of a probe that
    /// came in the meantime wins.
    fn set_state_if(&self, from: SourceState, to: SourceState) {
        let swapped =
            self.inner.state.compare_exchange(from.to_u8(), to.to_u8(), Ordering::AcqRel, Ordering::Acquire).is_ok();
        if swapped && from != to {
            self.inner.state_tx.send_replace(to);
        }
    }

    /// Updates the state after a query (8c.13). A query never changes a `misconfigured` state to another
    /// one: only a probe that passes does. A success sets `up` on a `down` source only when the last probe
    /// passed.
    fn note_result(&self, result: &Result<Frame, SourceError>) {
        match result {
            Ok(_) => {
                if self.inner.verified.load(Ordering::Acquire) && self.inner.last_probe_passed.load(Ordering::Acquire) {
                    self.set_state_if(SourceState::Down, SourceState::Up);
                }
            }
            Err(SourceError::SourceUnavailable { .. }) => {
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

    fn client_deadline(&self, limits: &EffectiveLimits) -> Duration {
        self.inner.deadline.unwrap_or_else(|| exec::client_deadline(limits))
    }

    /// Runs one query within the limits and gives one frame (7.16f).
    ///
    /// The future is safe to drop. A drop while the query runs closes the connections of the query and gives
    /// the permits back (8c.8).
    pub async fn query(
        &self,
        query: PreparedQuery,
        limits: EffectiveLimits,
        ctx: QueryCtx,
    ) -> Result<Frame, SourceError> {
        let id = &self.inner.config.id;
        let PreparedQuery::KafkaQuery { plan } = query else {
            // The server sends a query of the kind of the source. A mismatch is a fault of the caller.
            return Err(SourceError::SourceBadResponse {
                source: id.clone(),
                query_id: ctx.query_id,
                message: "The prepared query is not a Kafka query.".to_owned(),
            });
        };
        // A ceiling of 0 gives an error before the send (8c.9, 8.5).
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
        // The wait in the queue starts at the arrival and ends when the query gets its permits or the
        // admission refuses it (8c.11). The wait for the first probe of an unknown source counts.
        let arrival = Instant::now();
        let deadline = self.inner.admission.deadline();
        match self.state() {
            SourceState::Misconfigured => return Err(self.misconfigured_error()),
            SourceState::Unknown => {
                // A query on an unknown source waits for the first probe, within `queue_wait` (8c.13).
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
        // No probe passed since the start or since the last `misconfigured` verdict: nothing goes to a
        // broker (8c.13).
        if !self.inner.verified.load(Ordering::Acquire) {
            ctx.queue_wait.set(arrival.elapsed());
            return Err(self.not_verified_error());
        }
        let permits =
            self.inner.admission.acquire_keeping(ctx.admission_subject(), deadline, ctx.keep_memory.as_ref()).await;
        ctx.queue_wait.set(arrival.elapsed());
        let permits = permits.map_err(|why| self.busy(why))?;
        let Some(client) = self.client() else {
            // A change to `misconfigured` came between the check and the permits.
            return Err(self.not_verified_error());
        };
        let run = Run {
            source: id,
            plan: &plan,
            limits: &limits,
            query_id: ctx.query_id,
            config: &self.inner.config,
            deadline: self.client_deadline(&limits),
            peak_record_bytes: None,
        };
        let result = exec::run(client, permits, &run).await;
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

    /// Runs the probe of 8c.13 and gives its result.
    ///
    /// The probe takes no permit of the admission. One probe runs at a time: a call that waits for another
    /// probe gives the result of that probe. The deadline of the whole probe is `connect_timeout` plus 10 s.
    /// The caller runs it at start and every 30 s.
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
        let (probe, report, client) = self.probe_steps(previous).await;
        // The last probe decides if a query can set `up` again: a probe that faults keeps `down`.
        self.inner.last_probe_passed.store(probe.state == SourceState::Up, Ordering::Release);
        if probe.state == SourceState::Up {
            // The client and the flag come before the state: a query that sees `up` finds both.
            self.set_client(client);
            self.inner.verified.store(true, Ordering::Release);
        }
        self.set_state(probe.state);
        if let Some(advice) = report {
            self.keep_notes(&advice);
        }
        *self.inner.last_probe.lock().unwrap_or_else(PoisonError::into_inner) = Some(probe.clone());
        self.inner.probe_seq.fetch_add(1, Ordering::AcqRel);
        probe
    }

    /// Makes a client and runs the checks within the deadline of the probe. It gives the probe, the advice
    /// when the checks ran to the end with no failure, and the client for a probe that passes.
    async fn probe_steps(
        &self,
        previous: SourceState,
    ) -> (Probe, Option<Vec<probe::Advice>>, Option<Arc<dyn ErasedClient>>) {
        let limit = probe::probe_deadline(self.inner.config.limits.connect_timeout);
        let options = ConnectOptions::from_config(&self.inner.config);
        let steps = async {
            // Each probe makes a new client: it checks TLS, the login and the checks again (8c.13).
            let client = match self.inner.connector.connect(options).await {
                Ok(c) => c,
                Err(e) => return (probe::finish(previous, &ProbeOutcome::from_error(&e)), None, None),
            };
            match probe::run_probe(&*client, &self.inner.config).await {
                Ok(report) => {
                    let passed = report.failure.is_none();
                    let advice = passed.then(|| report.advice.clone());
                    let probe = probe::finish(previous, &ProbeOutcome::Checked(report));
                    (probe, advice, passed.then_some(client))
                }
                Err(e) => (probe::finish(previous, &ProbeOutcome::from_error(&e)), None, None),
            }
        };
        match tokio::time::timeout(limit, steps).await {
            Ok(x) => x,
            Err(_) => {
                let timeout = crate::kafka::iface::KafkaError::new(
                    crate::kafka::iface::KafkaErrorClass::Timeout,
                    "The probe passed its deadline.",
                );
                (probe::finish(previous, &ProbeOutcome::from_error(&timeout)), None, None)
            }
        }
    }

    /// Keeps the advice of a probe that ran to the end, and queues the changes (8c.13).
    fn keep_notes(&self, advice: &[probe::Advice]) {
        let mut notes = self.inner.notes.lock().unwrap_or_else(PoisonError::into_inner);
        let changes: Vec<AdviceChange> = probe::advice_changes(&notes.advice, advice)
            .into_iter()
            .map(|a| AdviceChange { check: a.check(), names: a.names.clone() })
            .collect();
        notes.queue.extend(changes);
        notes.advice = advice.to_vec();
        let excess = notes.queue.len().saturating_sub(MAX_NOTICES);
        notes.queue.drain(..excess);
    }
}

#[cfg(test)]
mod tests {
    use hune_core::kafka::{KafkaExpandRequest, KafkaPlan, KafkaRecord, prepare};
    use hune_core::sql::{RequestValues, check_time_range, resolve_values};

    use super::*;
    use crate::kafka::api::testenc::good_ranges;
    use crate::kafka::api::{
        ApiRange, ApiVersionsAnswer, BrokerId, GroupAnswer, ListOffsetsAnswer, MetaBroker, MetaPartition, MetaTopic,
        MetadataAnswer, OffsetPartition,
    };
    use crate::kafka::fake::{FakeKafka, Reply};
    use crate::kafka::iface::{FetchAnswer, FetchedPartition, KafkaError, KafkaErrorClass};
    use crate::{AnySource, LogComment, QueryKind, QueueWait, SubjectId, Uuid};

    fn config() -> KafkaSourceConfig {
        let mut c = crate::kafka::probe::tests_config();
        c.topics = vec!["orders".to_owned()];
        c.groups = None;
        c.max_scan_offsets = 10_000;
        c.max_fetch_bytes = 1 << 20;
        c.max_batch_bytes = 1 << 18;
        c
    }

    fn read_only() -> i32 {
        (1 << 3) | (1 << 8)
    }

    fn versions() -> ApiVersionsAnswer {
        ApiVersionsAnswer {
            error_code: 0,
            apis: good_ranges().into_iter().map(|(key, min, max)| ApiRange { key, min, max }).collect(),
        }
    }

    fn metadata(ops: i32) -> MetadataAnswer {
        MetadataAnswer {
            brokers: vec![MetaBroker { node_id: 1, host: "kafka-0".to_owned(), port: 9092, listed: Some(BrokerId(0)) }],
            topics: vec![MetaTopic {
                error_code: 0,
                name: "orders".to_owned(),
                partitions: vec![MetaPartition { error_code: 0, index: 0, leader: 1 }],
                authorized_operations: ops,
            }],
            cluster_authorized_operations: 0,
        }
    }

    /// A fake that passes the probe, and answers a query `messages` with 3 records.
    fn healthy() -> FakeKafka {
        let f = FakeKafka::new();
        f.default_api_versions(Reply::ok(versions()));
        f.default_metadata(Reply::ok(metadata(read_only())));
        f.default_list_offsets(Reply::ok(ListOffsetsAnswer {
            topics: vec![(
                "orders".to_owned(),
                vec![OffsetPartition { partition: 0, error_code: 0, timestamp: -1, offset: 3 }],
            )],
        }));
        f
    }

    /// The offsets answer must hold the start 0 first, and then the end 3.
    fn script_query(f: &FakeKafka) {
        let answer = |offset| {
            Reply::ok(ListOffsetsAnswer {
                topics: vec![(
                    "orders".to_owned(),
                    vec![OffsetPartition { partition: 0, error_code: 0, timestamp: -1, offset }],
                )],
            })
        };
        f.push_list_offsets(answer(0));
        f.push_list_offsets(answer(3));
        let records = (0..3)
            .map(|o| KafkaRecord {
                partition: 0,
                offset: o,
                timestamp_ms: Some(1_700_000_000_000),
                key: None,
                value: Some(format!("v{o}").into_bytes()),
                headers: vec![],
            })
            .collect();
        f.push_fetch(Reply::ok(FetchAnswer {
            partitions: vec![FetchedPartition::with_records("orders", 0, records, Some(3))],
            answer_bytes: 100,
        }));
    }

    fn source_with(config: KafkaSourceConfig, fake: &FakeKafka) -> KafkaSource {
        let fake = fake.clone();
        let connector = KafkaConnector::from_fn(move |_options| {
            let f = fake.clone();
            async move { Ok::<FakeKafka, KafkaError>(f) }
        });
        KafkaSource::with_connector(config, ResultMemoryBudget::new(1 << 30), connector).unwrap()
    }

    fn plan() -> KafkaPlan {
        let values = resolve_values(&[], &RequestValues::new()).unwrap();
        let range = check_time_range(1_794_211_200_000, 1_794_232_800_000).unwrap();
        let topics = vec!["orders".to_owned()];
        prepare(
            &[r#"{"messages":{"topic":"orders","from":"earliest","until":"end","limit":10,"value":"text"}}"#],
            &KafkaExpandRequest { values: &values, range, topics: &topics, groups: None },
        )
        .unwrap()
    }

    fn query() -> PreparedQuery {
        PreparedQuery::KafkaQuery { plan: plan() }
    }

    fn limits() -> EffectiveLimits {
        EffectiveLimits {
            max_execution_time: Duration::from_secs(30),
            max_result_rows: 100,
            max_result_bytes: 1 << 20,
            max_query_size: 0,
            rows_from_ceiling: false,
            time_from_ceiling: false,
        }
    }

    fn ctx() -> QueryCtx {
        QueryCtx {
            kind: QueryKind::Panel,
            query_id: Uuid::now_v7(),
            log_comment: LogComment::probe(),
            subject: SubjectId::open(),
            traceparent: None,
            queue_wait: QueueWait::new(),
            keep_memory: None,
        }
    }

    #[test]
    fn a_new_source_is_an_unknown_kafka_source() {
        let (s, _) = (source_with(config(), &healthy()), ());
        assert_eq!(s.kind(), SourceKind::Kafka);
        assert_eq!(s.kind().as_str(), "kafka");
        assert_eq!(s.state(), SourceState::Unknown);
        assert_eq!(s.label(), "Events");
        assert!(!s.has_client());
        let any = AnySource::from(s);
        assert_eq!(any.kind(), SourceKind::Kafka);
        assert_eq!(any.id().as_str(), "events");
        assert!(any.last_probe().is_none());
        assert_eq!(any.admission_stats().in_flight, 0);
        assert!(any.take_advice_changes().is_empty());
        assert!(any.take_version_unsupported().is_empty());
        // The real client makes a source too, with no network at the start.
        let real = KafkaSource::new(config(), ResultMemoryBudget::new(1 << 30)).unwrap();
        assert_eq!(real.state(), SourceState::Unknown);
    }

    #[test]
    fn a_value_out_of_range_is_a_setup_error() {
        type Edit = fn(&mut KafkaSourceConfig);
        let cases: [(Edit, &str); 14] = [
            (|c| c.brokers.clear(), "brokers"),
            (|c| c.topics.clear(), "topics"),
            (|c| c.groups = Some(vec![]), "groups"),
            (|c| c.client_id.clear(), "client_id"),
            (|c| c.user = Some("u".to_owned()), "user"),
            (|c| c.limits.max_concurrent = 0, "max_concurrent"),
            (|c| c.limits.max_concurrent_per_subject = Some(0), "max_concurrent_per_subject"),
            (|c| c.limits.max_result_rows = 0, "max_result_rows"),
            (|c| c.limits.max_result_bytes = u64::MAX, "max_result_bytes"),
            (|c| c.max_scan_offsets = 0, "max_scan_offsets"),
            (|c| c.max_fetch_bytes = 0, "max_fetch_bytes"),
            (|c| c.max_batch_bytes = 0, "max_batch_bytes"),
            (|c| c.max_partitions = 0, "max_partitions"),
            (|c| c.limits.connect_timeout = Duration::ZERO, "connect_timeout"),
        ];
        for (edit, key) in cases {
            let mut c = config();
            edit(&mut c);
            let connector = KafkaConnector::from_fn(|_| async { Ok::<FakeKafka, KafkaError>(FakeKafka::new()) });
            let e = KafkaSource::with_connector(c, ResultMemoryBudget::new(1 << 30), connector).unwrap_err();
            assert!(e.message().starts_with(key), "{key}: {}", e.message());
        }
    }

    #[test]
    fn debug_hides_the_password() {
        let mut c = config();
        c.sasl_mechanism = KafkaSaslMechanism::ScramSha512;
        c.user = Some("u".to_owned());
        c.password = Some("secret-password".to_owned());
        let s = source_with(c.clone(), &healthy());
        let text = format!("{s:?} {c:?}");
        assert!(!text.contains("secret-password"));
    }

    #[tokio::test]
    async fn a_good_probe_gives_up_keeps_the_client_and_a_query_returns_a_frame() {
        let fake = healthy();
        let s = source_with(config(), &fake);
        let p = s.probe().await;
        assert_eq!((p.state, p.detail), (SourceState::Up, None));
        assert!(s.has_client());
        assert_eq!(s.state(), SourceState::Up);
        assert_eq!(s.last_probe().unwrap().state, SourceState::Up);
        script_query(&fake);
        let frame = s.query(query(), limits(), ctx()).await.unwrap();
        assert_eq!(frame.rows, 3);
        assert_eq!(s.state(), SourceState::Up);
        assert_eq!(s.admission_stats().in_flight, 0);
        assert_eq!(s.admission_stats().memory_in_use, 0);
        // The probe has no `query.run` data and no permit: nothing in flight stays.
    }

    #[tokio::test]
    async fn a_query_on_an_unknown_source_waits_for_the_first_probe() {
        let fake = healthy();
        let s = source_with(config(), &fake);
        script_query(&fake);
        // No probe ran: the query starts it.
        let c = ctx();
        let frame = s.query(query(), limits(), c).await.unwrap();
        assert_eq!(frame.rows, 3);
        assert_eq!(s.state(), SourceState::Up);
    }

    #[tokio::test]
    async fn a_failed_check_gives_misconfigured_drops_the_client_and_stops_the_queries_at_once() {
        let fake = healthy();
        fake.default_metadata(Reply::ok(metadata(read_only() | (1 << 4))));
        let s = source_with(config(), &fake);
        let p = s.probe().await;
        assert_eq!(p.state, SourceState::Misconfigured);
        assert!(p.detail.as_deref().unwrap().starts_with("K2: orders:WRITE"), "{:?}", p.detail);
        assert!(!s.has_client());
        let before = fake.seen().len();
        let e = s.query(query(), limits(), ctx()).await.unwrap_err();
        assert_eq!((e.code(), e.http_status()), ("source_misconfigured", 502));
        assert!(!e.message().contains("WRITE"), "the reason stays in the log line");
        assert_eq!(fake.seen().len(), before, "nothing goes to a broker");
        // A fault of the link does not move the state out of `misconfigured`: only a probe that passes does.
        fake.default_api_versions(Reply::err(KafkaError::new(KafkaErrorClass::Network, "x")));
        let p = s.probe().await;
        assert_eq!(p.state, SourceState::Misconfigured);
        fake.default_api_versions(Reply::ok(versions()));
        fake.default_metadata(Reply::ok(metadata(read_only())));
        assert_eq!(s.probe().await.state, SourceState::Up);
    }

    #[tokio::test]
    async fn a_fault_of_the_link_gives_down_and_a_success_gives_up_again() {
        let fake = FakeKafka::new();
        fake.default_api_versions(Reply::err(KafkaError::new(KafkaErrorClass::Network, "x")));
        let s = source_with(config(), &fake);
        let p = s.probe().await;
        assert_eq!(p.state, SourceState::Down);
        // A query on a `down` source before any good probe sends nothing: no probe passed.
        let before = fake.seen().len();
        let e = s.query(query(), limits(), ctx()).await.unwrap_err();
        assert_eq!(e.code(), "source_unavailable");
        assert_eq!(fake.seen().len(), before);
        // A probe that passes gives `up`. A query that gets `source_unavailable` sets `down`.
        fake.default_api_versions(Reply::ok(versions()));
        fake.default_metadata(Reply::ok(metadata(read_only())));
        assert_eq!(s.probe().await.state, SourceState::Up);
        fake.push_metadata(Reply::err(KafkaError::new(KafkaErrorClass::Network, "x")));
        let e = s.query(query(), limits(), ctx()).await.unwrap_err();
        assert_eq!(e.code(), "source_unavailable");
        assert_eq!(s.state(), SourceState::Down);
        // A query on a `down` source still goes to the brokers, and a success sets `up`.
        script_query(&fake);
        assert!(s.query(query(), limits(), ctx()).await.is_ok());
        assert_eq!(s.state(), SourceState::Up);
    }

    #[tokio::test]
    async fn l1_03_a_query_sets_up_only_when_the_last_probe_passed() {
        let fake = healthy();
        let s = source_with(config(), &fake);
        assert_eq!(s.probe().await.state, SourceState::Up);
        // Probe 2 faults on the network, while the metadata would give WRITE: the probe stops at the fault.
        fake.default_metadata(Reply::ok(metadata(read_only() | (1 << 4))));
        fake.default_api_versions(Reply::err(KafkaError::new(KafkaErrorClass::Network, "x")));
        assert_eq!(s.probe().await.state, SourceState::Down);
        // A query on a `down` source still runs (the client of probe 1 is kept), and it succeeds.
        script_query(&fake);
        assert!(s.query(query(), limits(), ctx()).await.is_ok());
        // The last probe did not pass: the success of a query does not give `up`.
        assert_eq!(s.state(), SourceState::Down);
        // A probe that faults again keeps `down`. A probe that passes gives `up`.
        assert_eq!(s.probe().await.state, SourceState::Down);
        fake.default_api_versions(Reply::ok(versions()));
        fake.default_metadata(Reply::ok(metadata(read_only())));
        assert_eq!(s.probe().await.state, SourceState::Up);
        // After a probe that passed, a failed query and a good one give `down` and then `up` again.
        fake.push_metadata(Reply::err(KafkaError::new(KafkaErrorClass::Network, "x")));
        assert_eq!(s.query(query(), limits(), ctx()).await.unwrap_err().code(), "source_unavailable");
        assert_eq!(s.state(), SourceState::Down);
        script_query(&fake);
        assert!(s.query(query(), limits(), ctx()).await.is_ok());
        assert_eq!(s.state(), SourceState::Up);
    }

    #[tokio::test]
    async fn a_query_that_finds_a_misconfigured_source_changes_the_state_and_keeps_the_reason() {
        let fake = healthy();
        let s = source_with(config(), &fake);
        assert_eq!(s.probe().await.state, SourceState::Up);
        // The broker announces an address that the list lacks: K1 at run time.
        let mut md = metadata(read_only());
        md.brokers[0].listed = None;
        fake.push_metadata(Reply::ok(md));
        let e = s.query(query(), limits(), ctx()).await.unwrap_err();
        assert_eq!(e.code(), "source_misconfigured");
        assert_eq!(s.state(), SourceState::Misconfigured);
        assert!(s.last_probe().unwrap().detail.unwrap().contains("not in the key brokers"));
        assert!(!s.has_client());
    }

    #[tokio::test]
    async fn the_advice_comes_one_time_for_each_change() {
        let fake = healthy();
        let mut md = metadata(read_only());
        md.topics[0].error_code = 3;
        md.topics[0].authorized_operations = crate::kafka::api::OPERATIONS_UNKNOWN;
        fake.default_metadata(Reply::ok(md));
        let s = source_with(config(), &fake);
        assert_eq!(s.probe().await.state, SourceState::Up);
        let first = s.take_advice_changes();
        assert_eq!(first.len(), 1);
        assert_eq!((first[0].check, first[0].names.as_slice()), ("A1", &["orders".to_owned()][..]));
        // The same advice at the next probe gives no line.
        s.probe().await;
        assert!(s.take_advice_changes().is_empty());
        // A new topic that exists ends the advice, and the same advice later is a new change.
        fake.default_metadata(Reply::ok(metadata(read_only())));
        s.probe().await;
        assert!(s.take_advice_changes().is_empty());
        let mut md = metadata(read_only());
        md.topics[0].error_code = 3;
        fake.default_metadata(Reply::ok(md));
        s.probe().await;
        assert_eq!(s.take_advice_changes().len(), 1);
    }

    #[tokio::test]
    async fn the_probe_of_a_block_with_groups_runs_describe_groups() {
        let mut c = config();
        c.groups = Some(vec!["billing".to_owned()]);
        let fake = healthy();
        fake.default_describe_groups(Reply::ok(vec![GroupAnswer {
            error_code: 0,
            group_id: "billing".to_owned(),
            authorized_operations: 1 << 8,
        }]));
        let s = source_with(c, &fake);
        assert_eq!(s.probe().await.state, SourceState::Up);
        assert!(fake.seen().iter().any(|x| matches!(x, crate::kafka::fake::Seen::DescribeGroups { .. })));
    }

    #[tokio::test]
    async fn a_prepared_query_of_another_kind_and_a_ceiling_of_zero_fail_before_any_request() {
        let fake = healthy();
        let s = source_with(config(), &fake);
        s.probe().await;
        let before = fake.seen().len();
        let other = PreparedQuery::PostgresSql { sql: "select 1".to_owned() };
        assert_eq!(s.query(other, limits(), ctx()).await.unwrap_err().code(), "source_bad_response");
        let mut l = limits();
        l.max_result_rows = 0;
        let e = s.query(query(), l, ctx()).await.unwrap_err();
        assert_eq!((e.code(), e.ceiling(), e.ceiling_limit()), ("ceiling_exceeded", Some("max_rows"), Some(0)));
        let mut l = limits();
        l.max_execution_time = Duration::ZERO;
        let e = s.query(query(), l, ctx()).await.unwrap_err();
        assert_eq!((e.ceiling(), e.ceiling_limit()), (Some("max_duration"), Some(0)));
        assert_eq!(fake.seen().len(), before);
    }

    #[tokio::test]
    async fn the_admission_limits_the_queries_and_a_dropped_query_gives_the_permits_back() {
        let mut c = config();
        c.limits.max_concurrent = 1;
        c.limits.queue_wait = Duration::from_millis(150);
        let fake = healthy();
        let s = source_with(c, &fake);
        s.probe().await;
        // The first query waits at the broker. The second gets `source_busy` after `queue_wait`.
        fake.push_metadata(Reply::ok(metadata(read_only())).after(Duration::from_secs(5)));
        let first = {
            let s = s.clone();
            tokio::spawn(async move { s.query(query(), limits(), ctx()).await })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(s.admission_stats().in_flight, 1);
        assert!(s.admission_stats().memory_in_use > 0);
        let e = s.query(query(), limits(), ctx()).await.unwrap_err();
        assert_eq!((e.code(), e.http_status()), ("source_busy", 503));
        // The client leaves: the future drops, and the permits and the memory come back.
        first.abort();
        let _ = first.await;
        assert_eq!(s.admission_stats().in_flight, 0);
        assert_eq!(s.admission_stats().memory_in_use, 0);
    }

    #[tokio::test]
    async fn the_deadline_of_the_query_is_the_effective_max_execution_time() {
        let fake = healthy();
        let s = source_with(config(), &fake);
        s.probe().await;
        fake.push_metadata(Reply::ok(metadata(read_only())).after(Duration::from_secs(10)));
        let mut l = limits();
        l.max_execution_time = Duration::from_millis(150);
        let started = std::time::Instant::now();
        let e = s.query(query(), l, ctx()).await.unwrap_err();
        assert_eq!(e.code(), "query_timeout");
        assert!(started.elapsed() < Duration::from_secs(3));
        assert_eq!(s.admission_stats().in_flight, 0);
    }
}
