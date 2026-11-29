// SPDX-License-Identifier: MIT OR Apache-2.0
//! The real client of a Kafka source: [`WireClient`] implements [`KafkaClient`] with the connections
//! of 8c.4 and the pools of 8c.10.
//!
//! # Pools
//!
//! Each item of `brokers` has one pool. A pool keeps at most `max_concurrent` idle connections and
//! closes an idle connection after 60 s. A request takes an idle connection, or opens a new one. It
//! gives the connection back only after a good answer. A request that fails, or whose future is
//! dropped, closes its connection, so a cancelled request never leaves a connection in the pool (8c.8).
//! A reused connection that is closed before the request goes out is replaced one time (8c.5).
//!
//! # The closed list of brokers
//!
//! The client connects only to the items of `brokers`. It compares the address of each broker of an
//! answer with the list: the host without regard to case, the port exactly (8c.4). A broker that no item
//! holds has no [`BrokerId`], and the client never connects to it.
//!
//! The methods have no deadline of their own, except `connect_timeout` for a new connection. The caller
//! bounds a call with the deadline of the query.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::config::{KafkaBroker, KafkaIsolation, KafkaTlsMode};
use crate::kafka::api::{self, KafkaRequest, MetadataAnswer};
use crate::kafka::batch::{self, BatchError, BatchLimit, DecodeParams};
use crate::kafka::codecs::Codec;
use crate::kafka::conn::{self, Answer, Conn, Settings};
use crate::kafka::errors::code;
use crate::kafka::iface::{
    ApiVersionsAnswer, BrokerId, ConnectOptions, FetchAnswer, FetchCaps, FetchRequest, FetchedPartition, GroupAnswer,
    KafkaClient, KafkaError, KafkaErrorClass, KafkaLimit, ListOffsetsAnswer, ListOffsetsRequest, OffsetFetchAnswer,
};
use crate::kafka::wire::MAX_CONTROL_ANSWER_BYTES;

/// The time after which a pool closes an idle connection (8c.10).
pub const IDLE_CLOSE: Duration = Duration::from_secs(60);

/// The time between two runs of the task that closes idle connections.
const REAP_INTERVAL: Duration = Duration::from_secs(15);

struct Idle {
    conn: Conn,
    since: Instant,
}

/// The idle connections of one broker.
struct Pool {
    broker: KafkaBroker,
    idle: Mutex<VecDeque<Idle>>,
    max_idle: usize,
}

impl Pool {
    fn lock(&self) -> std::sync::MutexGuard<'_, VecDeque<Idle>> {
        self.idle.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Closes the connections that were idle for [`IDLE_CLOSE`] or that passed their session lifetime.
    fn reap(&self) {
        let mut idle = self.lock();
        let now = Instant::now();
        idle.retain(|i| now.duration_since(i.since) < IDLE_CLOSE && i.conn.is_usable());
    }

    /// Takes the newest idle connection that is still usable. The others are closed.
    fn take_idle(&self) -> Option<Conn> {
        let mut idle = self.lock();
        let now = Instant::now();
        while let Some(i) = idle.pop_back() {
            if now.duration_since(i.since) < IDLE_CLOSE && i.conn.is_usable() {
                return Some(i.conn);
            }
        }
        None
    }

    fn put(&self, conn: Conn) {
        if !conn.is_usable() {
            return;
        }
        let mut idle = self.lock();
        idle.push_back(Idle { conn, since: Instant::now() });
        while idle.len() > self.max_idle {
            idle.pop_front();
        }
    }
}

/// What a client shares between its methods and its reaper.
struct Shared {
    settings: Settings,
    isolation: KafkaIsolation,
    pools: Vec<Pool>,
    reaper: Mutex<Option<JoinHandle<()>>>,
}

impl Drop for Shared {
    fn drop(&mut self) {
        if let Some(h) = self.reaper.get_mut().unwrap_or_else(PoisonError::into_inner).take() {
            h.abort();
        }
    }
}

/// A connection taken from a pool. It goes back only through [`Lease::release`]. A drop closes it.
struct Lease {
    conn: Option<Conn>,
    reused: bool,
}

/// Gives the connection and its pool back after a good answer.
fn release(mut lease: Lease, pool: &Pool) {
    if let Some(conn) = lease.conn.take() {
        pool.put(conn);
    }
}

/// The real client.
pub struct WireClient {
    shared: Arc<Shared>,
}

impl std::fmt::Debug for WireClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WireClient").field("brokers", &self.shared.pools.len()).finish()
    }
}

/// Tells if an error of a connection attempt lets the client try the next broker of the list: a link
/// fault or a timeout. A login, a certificate or a version fault does not.
fn tries_next(error: &KafkaError) -> bool {
    matches!(error.class, KafkaErrorClass::Network | KafkaErrorClass::Tls | KafkaErrorClass::Timeout)
}

/// Finds the item of `brokers` that holds an address. The host compares without regard to case and
/// without the brackets of an IPv6 address. The port compares exactly.
pub fn resolve_address(brokers: &[KafkaBroker], host: &str, port: i32) -> Option<BrokerId> {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let port = u16::try_from(port).ok()?;
    brokers
        .iter()
        .position(|b| b.port == port && b.host.trim_start_matches('[').trim_end_matches(']').eq_ignore_ascii_case(host))
        .map(BrokerId)
}

/// Reads the codec name for the fixed text of a build that has no decompressors.
fn codec_disabled(codec: Codec) -> KafkaError {
    let detail = match codec {
        Codec::Gzip => "A batch uses the codec gzip. This build has no decompressors.",
        Codec::Snappy => "A batch uses the codec snappy. This build has no decompressors.",
        Codec::Lz4 => "A batch uses the codec lz4. This build has no decompressors.",
        Codec::Zstd => "A batch uses the codec zstd. This build has no decompressors.",
    };
    KafkaError::new(KafkaErrorClass::Query, detail)
}

/// Gives the error of a batch fault.
fn batch_error(e: BatchError) -> KafkaError {
    match e {
        BatchError::Bad(_) => KafkaError::decode("A record batch of the broker is not valid."),
        BatchError::Limit(BatchLimit::MaxBatchBytes) => KafkaError::limit(KafkaLimit::MaxBatchBytes),
        BatchError::Limit(BatchLimit::MaxFetchBytes) => KafkaError::limit(KafkaLimit::MaxFetchBytes),
        BatchError::CodecDisabled(c) => codec_disabled(c),
    }
}

impl WireClient {
    fn pool(&self, broker: BrokerId) -> Result<&Pool, KafkaError> {
        self.shared
            .pools
            .get(broker.0)
            .ok_or_else(|| KafkaError::new(KafkaErrorClass::Address, "The broker is not in the list."))
    }

    /// Takes a connection of a broker: an idle one, or a new one.
    async fn lease(&self, pool: &Pool) -> Result<Lease, KafkaError> {
        if let Some(conn) = pool.take_idle() {
            return Ok(Lease { conn: Some(conn), reused: true });
        }
        let conn = conn::open(&self.shared.settings, &pool.broker, true, true).await?;
        Ok(Lease { conn: Some(conn), reused: false })
    }

    /// Sends one request to a broker and gives the decoded answer. The connection goes back to the pool
    /// only when the request has a good answer and `decode` accepts it. A request that fails, or whose
    /// answer breaks the rules, closes its connection. A reused connection that fails before the first
    /// byte is replaced one time.
    async fn call_with<T>(
        &self,
        broker: BrokerId,
        request: &KafkaRequest,
        cap: usize,
        decode: impl FnOnce(&Answer) -> Result<T, KafkaError>,
    ) -> Result<T, KafkaError> {
        let pool = self.pool(broker)?;
        let mut lease = self.lease(pool).await?;
        let mut retried = false;
        let answer = loop {
            let Some(conn) = lease.conn.as_mut() else {
                return Err(KafkaError::new(KafkaErrorClass::Network, "The connection is not available."));
            };
            match conn.request(&self.shared.settings.client_id, request, cap).await {
                Ok(answer) => break answer,
                Err(failure) if !failure.sent && lease.reused && !retried => {
                    // The reused connection failed before the first byte. Close it, and start again.
                    retried = true;
                    drop(lease);
                    let conn = conn::open(&self.shared.settings, &pool.broker, true, true).await?;
                    lease = Lease { conn: Some(conn), reused: false };
                }
                Err(failure) => return Err(failure.error),
            }
        };
        let decoded = decode(&answer)?;
        release(lease, pool);
        Ok(decoded)
    }

    /// Sends a request that needs no particular broker (see [`WireClient::call_any_with`]).
    async fn call_any_with<T>(
        &self,
        request: &KafkaRequest,
        cap: usize,
        decode: impl Fn(&Answer) -> Result<T, KafkaError>,
    ) -> Result<T, KafkaError> {
        let mut last = KafkaError::new(KafkaErrorClass::Network, "The list of brokers is empty.");
        for i in 0..self.shared.pools.len() {
            match self.call_with(BrokerId(i), request, cap, &decode).await {
                Ok(a) => return Ok(a),
                Err(e) if tries_next(&e) => last = e,
                Err(e) => return Err(e),
            }
        }
        Err(last)
    }

    fn brokers(&self) -> Vec<KafkaBroker> {
        self.shared.pools.iter().map(|p| p.broker.clone()).collect()
    }

    /// Resolves the coordinator of an answer to its item of `brokers`.
    fn coordinator(&self, host: &str, port: i32) -> Result<BrokerId, KafkaError> {
        resolve_address(&self.brokers(), host, port).ok_or_else(|| {
            KafkaError::new(KafkaErrorClass::Address, "The coordinator address is not in the list of brokers.")
        })
    }
}

impl KafkaClient for WireClient {
    async fn connect(options: ConnectOptions) -> Result<WireClient, KafkaError> {
        if options.brokers.is_empty() {
            return Err(KafkaError::new(KafkaErrorClass::Address, "The list of brokers is empty."));
        }
        let tls = match options.tls_mode {
            KafkaTlsMode::Disable => None,
            KafkaTlsMode::VerifyFull => {
                let pem = options.tls_ca_pem.as_deref().ok_or_else(|| {
                    KafkaError::new(KafkaErrorClass::Certificate, "The block has no CA certificates.")
                })?;
                Some(conn::tls_connector(pem)?)
            }
        };
        let settings = Settings {
            client_id: options.client_id.clone(),
            tls,
            sasl: options.sasl_mechanism,
            user: options.user.clone(),
            password: options.password.clone(),
            connect_timeout: options.connect_timeout,
        };
        let pools = options
            .brokers
            .iter()
            .map(|b| Pool { broker: b.clone(), idle: Mutex::new(VecDeque::new()), max_idle: options.max_idle })
            .collect();
        let shared = Arc::new(Shared { settings, isolation: options.isolation, pools, reaper: Mutex::new(None) });
        // The reaper closes idle connections after 60 s. It holds a weak pointer, so it ends with the client.
        let weak: Weak<Shared> = Arc::downgrade(&shared);
        let handle = tokio::spawn(async move {
            loop {
                tokio::time::sleep(REAP_INTERVAL).await;
                let Some(shared) = weak.upgrade() else { break };
                for pool in &shared.pools {
                    pool.reap();
                }
            }
        });
        *shared.reaper.lock().unwrap_or_else(PoisonError::into_inner) = Some(handle);
        Ok(WireClient { shared })
    }

    async fn metadata(&self, topics: &[String], authorized_operations: bool) -> Result<MetadataAnswer, KafkaError> {
        let request = KafkaRequest::Metadata { topics: topics.to_vec(), authorized_operations };
        let mut md = self
            .call_any_with(&request, MAX_CONTROL_ANSWER_BYTES, |a| {
                api::decode_metadata(a.body()).map_err(|_| KafkaError::decode("The Metadata answer is not valid."))
            })
            .await?;
        let brokers = self.brokers();
        for b in &mut md.brokers {
            b.listed = resolve_address(&brokers, &b.host, b.port);
        }
        Ok(md)
    }

    async fn list_offsets(
        &self,
        broker: BrokerId,
        request: ListOffsetsRequest,
    ) -> Result<ListOffsetsAnswer, KafkaError> {
        let request = KafkaRequest::ListOffsets {
            isolation: self.shared.isolation,
            partitions: request.partitions.into_iter().map(|p| (p.topic, p.partition, p.timestamp)).collect(),
        };
        self.call_with(broker, &request, MAX_CONTROL_ANSWER_BYTES, |a| {
            api::decode_list_offsets(a.body()).map_err(|_| KafkaError::decode("The ListOffsets answer is not valid."))
        })
        .await
    }

    async fn fetch(&self, broker: BrokerId, request: FetchRequest, caps: FetchCaps) -> Result<FetchAnswer, KafkaError> {
        let wire = KafkaRequest::Fetch {
            isolation: self.shared.isolation,
            max_bytes: request.max_bytes,
            partitions: request.partitions.clone(),
        };
        // A fault of the answer or of a batch closes the connection (8c.7).
        let isolation = self.shared.isolation;
        self.call_with(broker, &wire, caps.max_answer_bytes, |a| decode_fetch_answer(a, &request, caps, isolation))
            .await
    }

    async fn find_coordinator(&self, group: &str) -> Result<BrokerId, KafkaError> {
        let request = KafkaRequest::FindCoordinator { group: group.to_owned() };
        let found = self
            .call_any_with(&request, MAX_CONTROL_ANSWER_BYTES, |a| {
                api::decode_find_coordinator(a.body())
                    .map_err(|_| KafkaError::decode("The FindCoordinator answer is not valid."))
            })
            .await?;
        if found.error_code != 0 {
            return Err(KafkaError::broker(found.error_code));
        }
        self.coordinator(&found.host, found.port)
    }

    async fn offset_fetch(
        &self,
        broker: BrokerId,
        group: &str,
        topics: &[(String, Vec<i32>)],
    ) -> Result<OffsetFetchAnswer, KafkaError> {
        let request = KafkaRequest::OffsetFetch { group: group.to_owned(), topics: topics.to_vec() };
        let found = self
            .call_with(broker, &request, MAX_CONTROL_ANSWER_BYTES, |a| {
                api::decode_offset_fetch(a.body())
                    .map_err(|_| KafkaError::decode("The OffsetFetch answer is not valid."))
            })
            .await?;
        if found.error_code != 0 {
            return Err(KafkaError::broker(found.error_code));
        }
        Ok(found)
    }

    async fn describe_groups(&self, groups: &[String]) -> Result<Vec<GroupAnswer>, KafkaError> {
        // Each group goes to its coordinator. A group that the account cannot describe has no
        // coordinator answer: it gets the group code 30, so that the probe gives advice A2.
        let mut by_broker: Vec<(BrokerId, Vec<String>)> = Vec::new();
        let mut denied: Vec<String> = Vec::new();
        for group in groups {
            match self.find_coordinator(group).await {
                Ok(b) => match by_broker.iter_mut().find(|(id, _)| *id == b) {
                    Some((_, list)) => list.push(group.clone()),
                    None => by_broker.push((b, vec![group.clone()])),
                },
                Err(e) if e.class == KafkaErrorClass::Broker && e.code == Some(code::GROUP_AUTHORIZATION_FAILED) => {
                    denied.push(group.clone());
                }
                Err(e) => return Err(e),
            }
        }
        let mut found: Vec<GroupAnswer> = Vec::new();
        for (broker, list) in &by_broker {
            let request = KafkaRequest::DescribeGroups { groups: list.clone() };
            found.extend(
                self.call_with(*broker, &request, MAX_CONTROL_ANSWER_BYTES, |a| {
                    api::decode_describe_groups(a.body())
                        .map_err(|_| KafkaError::decode("The DescribeGroups answer is not valid."))
                })
                .await?,
            );
        }
        let mut out = Vec::with_capacity(groups.len());
        for group in groups {
            if denied.contains(group) {
                out.push(GroupAnswer {
                    error_code: code::GROUP_AUTHORIZATION_FAILED,
                    group_id: group.clone(),
                    authorized_operations: api::OPERATIONS_UNKNOWN,
                });
                continue;
            }
            let g = found
                .iter()
                .find(|g| &g.group_id == group)
                .ok_or_else(|| KafkaError::decode("The DescribeGroups answer has no entry for a group."))?;
            out.push(g.clone());
        }
        Ok(out)
    }

    async fn api_versions(&self) -> Result<ApiVersionsAnswer, KafkaError> {
        // A new connection that stops after ApiVersions: the answer holds the ranges even when they
        // do not hold a version of 8c.5, so that the check K0 reads them.
        let mut last = KafkaError::new(KafkaErrorClass::Network, "The list of brokers is empty.");
        for pool in &self.shared.pools {
            match conn::open(&self.shared.settings, &pool.broker, false, false).await {
                Ok(conn) => return Ok(conn.api_versions.clone()),
                Err(e) if tries_next(&e) => last = e,
                Err(e) => return Err(e),
            }
        }
        Err(last)
    }
}

/// Decodes the Fetch answer: the partitions, and the records of each one.
fn decode_fetch_answer(
    answer: &Answer,
    request: &FetchRequest,
    caps: FetchCaps,
    isolation: KafkaIsolation,
) -> Result<FetchAnswer, KafkaError> {
    let (error_code, wire) =
        api::decode_fetch(answer.body()).map_err(|_| KafkaError::decode("The Fetch answer is not valid."))?;
    if error_code != 0 {
        return Err(KafkaError::broker(error_code));
    }
    let mut budget = caps.decoded_budget;
    let mut out = FetchAnswer {
        partitions: Vec::with_capacity(wire.partitions.len()),
        answer_bytes: answer.wire_bytes(),
        decoded_bytes: 0,
    };
    for p in wire.partitions {
        let asked = request
            .partitions
            .iter()
            .find(|r| r.topic == p.topic && r.partition == p.partition)
            .ok_or_else(|| KafkaError::decode("The Fetch answer has a partition that Hune did not ask for."))?;
        if out.partitions.iter().any(|d| d.topic == p.topic && d.partition == p.partition) {
            return Err(KafkaError::decode("The Fetch answer repeats a partition."));
        }
        let mut part = FetchedPartition {
            topic: p.topic.clone(),
            partition: p.partition,
            error_code: p.error_code,
            high_watermark: p.high_watermark,
            last_stable_offset: p.last_stable_offset,
            log_start_offset: p.log_start_offset,
            records: Vec::new(),
            next_offset: None,
        };
        if p.error_code == 0
            && let Some(bytes) = p.records
        {
            let params = DecodeParams {
                partition: p.partition,
                fetch_offset: asked.fetch_offset,
                isolation,
                aborted: &p.aborted,
                max_batch_bytes: caps.max_batch_bytes,
            };
            let d = batch::decode_partition(bytes, &params, &mut budget).map_err(batch_error)?;
            out.decoded_bytes += d.decoded_bytes;
            part.records = d.records;
            part.next_offset = d.next_offset;
        }
        out.partitions.push(part);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[(&str, u16)]) -> Vec<KafkaBroker> {
        items.iter().map(|(h, p)| KafkaBroker { host: (*h).to_owned(), port: *p }).collect()
    }

    #[test]
    fn kf18_an_address_is_found_with_the_host_without_case_and_the_exact_port() {
        let b = list(&[("Kafka-0.example", 9092), ("kafka-1", 9093), ("::1", 9094)]);
        assert_eq!(resolve_address(&b, "kafka-0.EXAMPLE", 9092), Some(BrokerId(0)));
        assert_eq!(resolve_address(&b, "kafka-1", 9093), Some(BrokerId(1)));
        assert_eq!(resolve_address(&b, "kafka-1", 9092), None);
        assert_eq!(resolve_address(&b, "localhost", 9092), None);
        assert_eq!(resolve_address(&b, "[::1]", 9094), Some(BrokerId(2)));
        assert_eq!(resolve_address(&b, "kafka-1", -1), None);
        assert_eq!(resolve_address(&b, "kafka-1", 70_000), None);
        assert_eq!(resolve_address(&b, "", 9093), None);
        assert_eq!(resolve_address(&[], "kafka-1", 9093), None);
    }

    #[test]
    fn a_batch_fault_maps_to_the_error_of_the_client() {
        assert_eq!(batch_error(BatchError::Bad("x")).class, KafkaErrorClass::Decode);
        assert_eq!(batch_error(BatchError::Limit(BatchLimit::MaxBatchBytes)).limit, Some(KafkaLimit::MaxBatchBytes));
        assert_eq!(batch_error(BatchError::Limit(BatchLimit::MaxFetchBytes)).limit, Some(KafkaLimit::MaxFetchBytes));
        let e = batch_error(BatchError::CodecDisabled(Codec::Snappy));
        assert_eq!(e.class, KafkaErrorClass::Query);
        assert!(e.detail.contains("snappy"));
    }

    #[test]
    fn only_a_link_fault_goes_to_the_next_broker() {
        assert!(tries_next(&KafkaError::new(KafkaErrorClass::Network, "")));
        assert!(tries_next(&KafkaError::new(KafkaErrorClass::Tls, "")));
        assert!(!tries_next(&KafkaError::new(KafkaErrorClass::Certificate, "")));
        assert!(!tries_next(&KafkaError::new(KafkaErrorClass::Auth, "")));
        assert!(!tries_next(&KafkaError::broker(35)));
    }
}
