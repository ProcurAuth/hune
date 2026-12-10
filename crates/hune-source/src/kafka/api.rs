// SPDX-License-Identifier: MIT OR Apache-2.0
//! The nine requests of 8c.5, at their exact versions, with their encoders and decoders.
//!
//! The enum [`KafkaRequest`] is closed: no other request exists in the code. Each request has a fixed
//! version, and no version is flexible. The field layouts follow the Kafka message definitions at the
//! tag 4.4.0 (`clients/src/main/resources/common/message/*Request.json` and `*Response.json`).
//!
//! | Request | Version | Body of the request | Body of the answer |
//! |---|---|---|---|
//! | ApiVersions | 2 | empty | error code, `[key, min, max]`, throttle time |
//! | SaslHandshake | 1 | mechanism | error code, `[mechanism]` |
//! | SaslAuthenticate | 1 | auth bytes | error code, error message, auth bytes, session lifetime |
//! | Metadata | 8 | `[topic]`, three flags | brokers, topics, partitions, authorized operations |
//! | ListOffsets | 5 | replica id, isolation, `[topic, [partition, epoch, time]]` | `[topic, [partition, error, time, offset, epoch]]` |
//! | Fetch | 11 | see [`encode_fetch`] | see [`decode_fetch`] |
//! | FindCoordinator | 2 | key, key type | error code, node, host, port |
//! | OffsetFetch | 5 | group, `[topic, [partition]]` | `[topic, [partition, offset, epoch, metadata, error]]`, error |
//! | DescribeGroups | 4 | `[group]`, flag | `[group, ..., authorized operations]` |
//!
//! Each decoder is total: it never panics. A count above the bytes left is an error before any
//! allocation. A decoder reads the whole body: a byte left after the last field is an error.

use std::collections::{HashMap, HashSet};

use crate::config::{KafkaIsolation, KafkaSaslMechanism};
use crate::kafka::wire::{ApiKey, DecodeError, EncodeError, Reader, Writer};

/// The number that a topic or cluster set of operations has when the broker gives no set (KIP-430).
pub const OPERATIONS_UNKNOWN: i32 = i32::MIN;

/// One partition of a Fetch request (8c.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchPartition {
    /// The topic.
    pub topic: String,
    /// The partition.
    pub partition: i32,
    /// The offset of the first record that Hune wants.
    pub fetch_offset: i64,
    /// The `partition_max_bytes` of the request.
    pub max_bytes: i32,
}

/// One request that Hune can send. The enum is closed: no other request exists (8c.5).
///
/// The `Debug` text of [`KafkaRequest::SaslAuthenticate`] holds the length of the bytes only: the bytes
/// of a PLAIN message hold the password.
#[derive(Clone, PartialEq, Eq)]
pub enum KafkaRequest {
    /// ApiVersions v2.
    ApiVersions,
    /// SaslHandshake v1 with a mechanism. The mechanism `none` has no request.
    SaslHandshake {
        /// The mechanism of the key `sasl_mechanism`.
        mechanism: KafkaSaslMechanism,
    },
    /// SaslAuthenticate v1.
    SaslAuthenticate {
        /// The bytes of the mechanism.
        bytes: Vec<u8>,
    },
    /// Metadata v8 for the named topics. It never asks for all topics and never creates a topic.
    Metadata {
        /// The topics of the query.
        topics: Vec<String>,
        /// True in the probe: the request then asks for the authorized operations.
        authorized_operations: bool,
    },
    /// ListOffsets v5.
    ListOffsets {
        /// The isolation level.
        isolation: KafkaIsolation,
        /// The topic, the partition and the time (-2 start, -1 end, or milliseconds).
        partitions: Vec<(String, i32, i64)>,
    },
    /// Fetch v11, as a consumer with no group.
    Fetch {
        /// The isolation level.
        isolation: KafkaIsolation,
        /// The `max_bytes` of the request.
        max_bytes: i32,
        /// The partitions.
        partitions: Vec<FetchPartition>,
    },
    /// FindCoordinator v2 for a group.
    FindCoordinator {
        /// The group.
        group: String,
    },
    /// OffsetFetch v5 for the named topics and partitions.
    OffsetFetch {
        /// The group.
        group: String,
        /// The topics, each with its partitions.
        topics: Vec<(String, Vec<i32>)>,
    },
    /// DescribeGroups v4 with the authorized operations.
    DescribeGroups {
        /// The groups.
        groups: Vec<String>,
    },
}

impl std::fmt::Debug for KafkaRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            KafkaRequest::ApiVersions => f.write_str("ApiVersions"),
            KafkaRequest::SaslHandshake { mechanism } => {
                f.debug_struct("SaslHandshake").field("mechanism", mechanism).finish()
            }
            // The bytes can hold a password: only their count appears.
            KafkaRequest::SaslAuthenticate { bytes } => {
                f.debug_struct("SaslAuthenticate").field("bytes", &bytes.len()).finish()
            }
            KafkaRequest::Metadata { topics, authorized_operations } => f
                .debug_struct("Metadata")
                .field("topics", topics)
                .field("authorized_operations", authorized_operations)
                .finish(),
            KafkaRequest::ListOffsets { isolation, partitions } => {
                f.debug_struct("ListOffsets").field("isolation", isolation).field("partitions", partitions).finish()
            }
            KafkaRequest::Fetch { isolation, max_bytes, partitions } => f
                .debug_struct("Fetch")
                .field("isolation", isolation)
                .field("max_bytes", max_bytes)
                .field("partitions", partitions)
                .finish(),
            KafkaRequest::FindCoordinator { group } => f.debug_struct("FindCoordinator").field("group", group).finish(),
            KafkaRequest::OffsetFetch { group, topics } => {
                f.debug_struct("OffsetFetch").field("group", group).field("topics", topics).finish()
            }
            KafkaRequest::DescribeGroups { groups } => {
                f.debug_struct("DescribeGroups").field("groups", groups).finish()
            }
        }
    }
}

/// Groups the items by topic, in the order of the first appearance of each topic.
fn group_by_topic<T: Clone>(items: &[(&str, T)]) -> Vec<(String, Vec<T>)> {
    let mut out: Vec<(String, Vec<T>)> = Vec::new();
    let mut index: HashMap<&str, usize> = HashMap::new();
    for (topic, item) in items {
        match index.get(topic) {
            Some(i) => out[*i].1.push(item.clone()),
            None => {
                index.insert(topic, out.len());
                out.push(((*topic).to_owned(), vec![item.clone()]));
            }
        }
    }
    out
}

impl KafkaRequest {
    /// Gives the key of the request.
    pub fn api(&self) -> ApiKey {
        match self {
            KafkaRequest::ApiVersions => ApiKey::ApiVersions,
            KafkaRequest::SaslHandshake { .. } => ApiKey::SaslHandshake,
            KafkaRequest::SaslAuthenticate { .. } => ApiKey::SaslAuthenticate,
            KafkaRequest::Metadata { .. } => ApiKey::Metadata,
            KafkaRequest::ListOffsets { .. } => ApiKey::ListOffsets,
            KafkaRequest::Fetch { .. } => ApiKey::Fetch,
            KafkaRequest::FindCoordinator { .. } => ApiKey::FindCoordinator,
            KafkaRequest::OffsetFetch { .. } => ApiKey::OffsetFetch,
            KafkaRequest::DescribeGroups { .. } => ApiKey::DescribeGroups,
        }
    }

    /// Encodes the body of the request (no header and no size prefix).
    ///
    /// # Errors
    ///
    /// [`EncodeError`] for a field that is too long, or for a SaslHandshake with no mechanism.
    pub fn encode_body(&self) -> Result<Vec<u8>, EncodeError> {
        let mut w = Writer::new();
        match self {
            KafkaRequest::ApiVersions => {}
            KafkaRequest::SaslHandshake { mechanism } => match mechanism.wire_name() {
                Some(name) => w.string(name),
                None => w.refuse("SaslHandshake needs a mechanism"),
            },
            KafkaRequest::SaslAuthenticate { bytes } => w.bytes(bytes),
            KafkaRequest::Metadata { topics, authorized_operations } => {
                w.array_len(topics.len());
                for t in topics {
                    w.string(t);
                }
                // `allow_auto_topic_creation` is false: a Metadata request never creates a topic (8c.5).
                w.bool(false);
                w.bool(*authorized_operations);
                w.bool(*authorized_operations);
            }
            KafkaRequest::ListOffsets { isolation, partitions } => {
                // A broker answers one entry for each partition. A partition that appears twice would get
                // one answer only, so the encoder refuses it: the caller sends one request for each time.
                let mut seen: HashSet<(&str, i32)> = HashSet::with_capacity(partitions.len());
                for (topic, partition, _) in partitions {
                    if !seen.insert((topic.as_str(), *partition)) {
                        w.refuse("a partition appears twice in a ListOffsets request");
                    }
                }
                w.i32(-1);
                w.i8(isolation.level());
                let items: Vec<(&str, (i32, i64))> =
                    partitions.iter().map(|(t, p, ts)| (t.as_str(), (*p, *ts))).collect();
                let grouped = group_by_topic(&items);
                w.array_len(grouped.len());
                for (topic, list) in &grouped {
                    w.string(topic);
                    w.array_len(list.len());
                    for (partition, timestamp) in list {
                        w.i32(*partition);
                        // The current leader epoch is -1.
                        w.i32(-1);
                        w.i64(*timestamp);
                    }
                }
            }
            KafkaRequest::Fetch { isolation, max_bytes, partitions } => {
                encode_fetch(&mut w, *isolation, *max_bytes, partitions)
            }
            KafkaRequest::FindCoordinator { group } => {
                w.string(group);
                // The key type 0 is a group.
                w.i8(0);
            }
            KafkaRequest::OffsetFetch { group, topics } => {
                w.string(group);
                w.array_len(topics.len());
                for (topic, partitions) in topics {
                    w.string(topic);
                    w.array_len(partitions.len());
                    for p in partitions {
                        w.i32(*p);
                    }
                }
            }
            KafkaRequest::DescribeGroups { groups } => {
                w.array_len(groups.len());
                for g in groups {
                    w.string(g);
                }
                w.bool(true);
            }
        }
        w.finish()
    }
}

/// Writes the body of a Fetch v11 request (8c.5).
///
/// The request has the replica id -1, `max_wait_ms` 0 and `min_bytes` 1. It has no fetch session: the
/// session id is 0 and the session epoch is -1. Each partition has the current leader epoch -1, the
/// fetch offset, the log start offset -1 and its own `max_bytes`. The list of forgotten topics is empty,
/// and so is the rack id.
fn encode_fetch(w: &mut Writer, isolation: KafkaIsolation, max_bytes: i32, partitions: &[FetchPartition]) {
    w.i32(-1);
    w.i32(0);
    w.i32(1);
    w.i32(max_bytes);
    w.i8(isolation.level());
    w.i32(0);
    w.i32(-1);
    let items: Vec<(&str, (i32, i64, i32))> =
        partitions.iter().map(|p| (p.topic.as_str(), (p.partition, p.fetch_offset, p.max_bytes))).collect();
    let grouped = group_by_topic(&items);
    w.array_len(grouped.len());
    for (topic, list) in &grouped {
        w.string(topic);
        w.array_len(list.len());
        for (partition, fetch_offset, partition_max_bytes) in list {
            w.i32(*partition);
            w.i32(-1);
            w.i64(*fetch_offset);
            w.i64(-1);
            w.i32(*partition_max_bytes);
        }
    }
    w.array_len(0);
    w.string("");
}

// ---- Answers ----

/// One API range of an ApiVersions answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApiRange {
    /// The API key.
    pub key: i16,
    /// The lowest version of the broker.
    pub min: i16,
    /// The highest version of the broker.
    pub max: i16,
}

/// The answer of ApiVersions v2 (8c.13, K0).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ApiVersionsAnswer {
    /// The error code. 35 means that the broker does not know the version 2.
    pub error_code: i16,
    /// The ranges of the broker.
    pub apis: Vec<ApiRange>,
}

/// The answer of SaslHandshake v1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaslHandshakeAnswer {
    /// The error code.
    pub error_code: i16,
    /// The mechanisms of the broker. Hune never offers another mechanism than the one of the key.
    pub mechanisms: Vec<String>,
}

/// The answer of SaslAuthenticate v1.
#[derive(PartialEq, Eq)]
pub struct SaslAuthenticateAnswer {
    /// The error code.
    pub error_code: i16,
    /// The bytes of the mechanism (the server message of SCRAM).
    pub auth_bytes: Vec<u8>,
    /// The session lifetime in milliseconds, or 0 for no limit.
    pub session_lifetime_ms: i64,
}

impl std::fmt::Debug for SaslAuthenticateAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The bytes can hold a salt and a nonce: they stay out of the debug text. The broker message
        // is dropped at decode.
        f.debug_struct("SaslAuthenticateAnswer")
            .field("error_code", &self.error_code)
            .field("auth_bytes", &self.auth_bytes.len())
            .field("session_lifetime_ms", &self.session_lifetime_ms)
            .finish()
    }
}

/// The most brokers that a Metadata answer can hold. The key `brokers` holds 64 at most.
pub const MAX_METADATA_BROKERS: usize = 1_024;

/// The index of an item of the list `brokers` of the block. A pool of connections exists for each one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BrokerId(pub usize);

/// One broker of a Metadata answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetaBroker {
    /// The node id of the broker.
    pub node_id: i32,
    /// The host that the broker announces.
    pub host: String,
    /// The port that the broker announces.
    pub port: i32,
    /// The item of `brokers` that holds this address, or `None` (8c.4). The decoder gives `None`; the
    /// client sets the value before it gives the answer to the logic.
    pub listed: Option<BrokerId>,
}

/// One partition of a Metadata answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetaPartition {
    /// The error code of the partition.
    pub error_code: i16,
    /// The partition index.
    pub index: i32,
    /// The node id of the leader, or -1 for no leader.
    pub leader: i32,
}

/// One topic of a Metadata answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetaTopic {
    /// The error code of the topic.
    pub error_code: i16,
    /// The name.
    pub name: String,
    /// The partitions.
    pub partitions: Vec<MetaPartition>,
    /// The set of the authorized operations (KIP-430), or [`OPERATIONS_UNKNOWN`].
    pub authorized_operations: i32,
}

/// The answer of Metadata v8.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MetadataAnswer {
    /// The brokers.
    pub brokers: Vec<MetaBroker>,
    /// The topics.
    pub topics: Vec<MetaTopic>,
    /// The set of the authorized operations of the cluster, or [`OPERATIONS_UNKNOWN`].
    pub cluster_authorized_operations: i32,
}

impl MetadataAnswer {
    /// Gives the item of `brokers` of a node id, when the address of the node is on the list.
    pub fn broker_of(&self, node_id: i32) -> Option<BrokerId> {
        self.brokers.iter().find(|b| b.node_id == node_id).and_then(|b| b.listed)
    }

    /// Tells if one address of the answer is not on the list `brokers`. It stops at the first one and makes
    /// no copy.
    pub fn has_unlisted(&self) -> bool {
        self.brokers.iter().any(|b| b.listed.is_none())
    }

    /// Gives the addresses of the answer that `brokers` does not hold, as `host:port` (8c.4, K1).
    pub fn unlisted(&self) -> Vec<String> {
        self.brokers.iter().filter(|b| b.listed.is_none()).map(|b| format!("{}:{}", b.host, b.port)).collect()
    }
}

/// One partition of a ListOffsets answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OffsetPartition {
    /// The partition.
    pub partition: i32,
    /// The error code.
    pub error_code: i16,
    /// The time of the record at the offset, or -1.
    pub timestamp: i64,
    /// The offset, or -1 for no record at or after the time.
    pub offset: i64,
}

/// The answer of ListOffsets v5: for each topic, its partitions.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ListOffsetsAnswer {
    /// The topics.
    pub topics: Vec<(String, Vec<OffsetPartition>)>,
}

/// One aborted transaction of a Fetch answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbortedTransaction {
    /// The producer id.
    pub producer_id: i64,
    /// The first offset of the transaction.
    pub first_offset: i64,
}

/// One partition of a Fetch answer, with the record bytes not yet decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchPartitionWire<'a> {
    /// The topic. A slice of the answer body: the name of the topic that Hune asked for.
    pub topic: &'a str,
    /// The partition.
    pub partition: i32,
    /// The error code.
    pub error_code: i16,
    /// The high watermark.
    pub high_watermark: i64,
    /// The last stable offset, or -1.
    pub last_stable_offset: i64,
    /// The log start offset, or -1.
    pub log_start_offset: i64,
    /// The aborted transactions.
    pub aborted: Vec<AbortedTransaction>,
    /// The record batches, as bytes. `None` for a `null`.
    pub records: Option<&'a [u8]>,
}

/// The answer of Fetch v11 with the record bytes of each partition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchWire<'a> {
    /// The partitions of all topics, in the order of the answer.
    pub partitions: Vec<FetchPartitionWire<'a>>,
}

/// The answer of FindCoordinator v2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindCoordinatorAnswer {
    /// The error code.
    pub error_code: i16,
    /// The node id of the coordinator.
    pub node_id: i32,
    /// The host of the coordinator.
    pub host: String,
    /// The port of the coordinator.
    pub port: i32,
}

/// One partition of an OffsetFetch answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommittedPartition {
    /// The partition.
    pub partition: i32,
    /// The committed offset, or -1 for no commit.
    pub committed_offset: i64,
    /// The error code.
    pub error_code: i16,
}

/// The answer of OffsetFetch v5.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OffsetFetchAnswer {
    /// The topics with their partitions.
    pub topics: Vec<(String, Vec<CommittedPartition>)>,
    /// The error code of the whole answer.
    pub error_code: i16,
}

/// One group of a DescribeGroups answer. The members are read and dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupAnswer {
    /// The error code of the group.
    pub error_code: i16,
    /// The group id.
    pub group_id: String,
    /// The set of the authorized operations (KIP-430), or [`OPERATIONS_UNKNOWN`].
    pub authorized_operations: i32,
}

/// The (topic, partition) pairs that a request asked for. A decoder takes each pair of an answer out of
/// this set, so that an answer cannot hold a pair that Hune did not ask for, or a pair twice. The decoder
/// then clones no name that comes from a broker: the answer holds the names of the request only.
struct AskedSet<'a> {
    /// For each asked topic, the asked partitions that the answer did not give yet.
    topics: HashMap<&'a str, HashSet<i32>>,
    /// The topics that the answer gave a block for. One block holds each topic.
    seen: HashSet<&'a str>,
}

impl<'a> AskedSet<'a> {
    fn new<I: IntoIterator<Item = (&'a str, i32)>>(pairs: I) -> AskedSet<'a> {
        let mut topics: HashMap<&'a str, HashSet<i32>> = HashMap::new();
        for (topic, partition) in pairs {
            topics.entry(topic).or_default().insert(partition);
        }
        AskedSet { topics, seen: HashSet::new() }
    }

    /// Adds a topic that has no partition yet: Hune asked for it, so the answer can name it.
    fn add_topic(&mut self, topic: &'a str) {
        self.topics.entry(topic).or_default();
    }

    /// Gives the name of the request for a topic of an answer. It refuses a topic that Hune did not ask
    /// for, and a topic that has a second block in the same answer: a repeat costs a block of 7 bytes
    /// and a copy of the name for each one.
    fn topic(&mut self, name: &str, not_asked: &'static str, twice: &'static str) -> Result<&'a str, DecodeError> {
        let key = self.topics.get_key_value(name).map(|(k, _)| *k).ok_or(DecodeError::Invalid(not_asked))?;
        if self.seen.insert(key) { Ok(key) } else { Err(DecodeError::Invalid(twice)) }
    }

    /// Takes a pair out of the set: a pair that is not in the set was not asked, or came twice.
    fn take(&mut self, topic: &str, partition: i32, what: &'static str) -> Result<(), DecodeError> {
        if self.topics.get_mut(topic).is_some_and(|partitions| partitions.remove(&partition)) {
            Ok(())
        } else {
            Err(DecodeError::Invalid(what))
        }
    }
}

/// Reads the throttle time, which Hune ignores.
fn throttle(r: &mut Reader<'_>) -> Result<(), DecodeError> {
    r.i32().map(|_| ())
}

/// Decodes an ApiVersions v2 answer. A broker that does not know the version answers with the error
/// code 35 and a version 0 body: the decoder then gives the error code and the ranges that it can read.
///
/// # Errors
///
/// [`DecodeError`] for a body that breaks the layout when the error code is 0.
pub fn decode_api_versions(body: &[u8]) -> Result<ApiVersionsAnswer, DecodeError> {
    let full = || -> Result<ApiVersionsAnswer, DecodeError> {
        let mut r = Reader::new(body);
        let error_code = r.i16()?;
        let n = r.array_len(6)?;
        let mut apis = Vec::with_capacity(n);
        for _ in 0..n {
            apis.push(ApiRange { key: r.i16()?, min: r.i16()?, max: r.i16()? });
        }
        throttle(&mut r)?;
        r.finish()?;
        Ok(ApiVersionsAnswer { error_code, apis })
    };
    match full() {
        Ok(a) => Ok(a),
        Err(e) => {
            // A body of the version 0 has no throttle time: the code of the error is still known.
            let code = Reader::new(body).i16().map_err(|_| e)?;
            if code == 0 { Err(e) } else { Ok(ApiVersionsAnswer { error_code: code, apis: Vec::new() }) }
        }
    }
}

/// Decodes a SaslHandshake v1 answer.
///
/// # Errors
///
/// [`DecodeError`].
pub fn decode_sasl_handshake(body: &[u8]) -> Result<SaslHandshakeAnswer, DecodeError> {
    let mut r = Reader::new(body);
    let error_code = r.i16()?;
    let n = r.array_len(2)?;
    let mut mechanisms = Vec::with_capacity(n);
    for _ in 0..n {
        mechanisms.push(r.string()?);
    }
    r.finish()?;
    Ok(SaslHandshakeAnswer { error_code, mechanisms })
}

/// Decodes a SaslAuthenticate v1 answer. The error message of the broker is read and dropped.
///
/// # Errors
///
/// [`DecodeError`].
pub fn decode_sasl_authenticate(body: &[u8]) -> Result<SaslAuthenticateAnswer, DecodeError> {
    let mut r = Reader::new(body);
    let error_code = r.i16()?;
    r.nullable_string()?;
    let auth_bytes = r.bytes()?.to_vec();
    let session_lifetime_ms = r.i64()?;
    r.finish()?;
    Ok(SaslAuthenticateAnswer { error_code, auth_bytes, session_lifetime_ms })
}

/// Decodes a Metadata v8 answer. The field `listed` of each broker is `None`.
///
/// # Errors
///
/// [`DecodeError`].
pub fn decode_metadata(body: &[u8]) -> Result<MetadataAnswer, DecodeError> {
    let mut r = Reader::new(body);
    throttle(&mut r)?;
    let nb = r.array_len(10)?;
    // The key `brokers` holds 64 addresses at most, and the check K1 needs each address of the answer on
    // that list: a larger answer cannot pass. The decoder refuses it before it reads one broker.
    if nb > MAX_METADATA_BROKERS {
        return Err(DecodeError::Invalid("a Metadata answer has too many brokers"));
    }
    let mut brokers = Vec::with_capacity(nb);
    for _ in 0..nb {
        let node_id = r.i32()?;
        let host = r.string()?;
        let port = r.i32()?;
        r.nullable_string()?;
        brokers.push(MetaBroker { node_id, host, port, listed: None });
    }
    r.nullable_string()?;
    r.i32()?;
    let nt = r.array_len(11)?;
    let mut topics = Vec::with_capacity(nt);
    for _ in 0..nt {
        let error_code = r.i16()?;
        let name = r.string()?;
        r.bool()?;
        let np = r.array_len(24)?;
        let mut partitions = Vec::with_capacity(np);
        for _ in 0..np {
            let error_code = r.i16()?;
            let index = r.i32()?;
            let leader = r.i32()?;
            r.i32()?;
            for _ in 0..3 {
                let n = r.array_len(4)?;
                r.take(n * 4)?;
            }
            partitions.push(MetaPartition { error_code, index, leader });
        }
        let authorized_operations = r.i32()?;
        topics.push(MetaTopic { error_code, name, partitions, authorized_operations });
    }
    let cluster_authorized_operations = r.i32()?;
    r.finish()?;
    Ok(MetadataAnswer { brokers, topics, cluster_authorized_operations })
}

/// Decodes a ListOffsets v5 answer for the partitions that Hune asked for. A topic or a partition that
/// Hune did not ask for, and a partition that comes twice, are errors. The answer holds the asked names.
///
/// # Errors
///
/// [`DecodeError`].
pub fn decode_list_offsets(body: &[u8], asked: &[(String, i32, i64)]) -> Result<ListOffsetsAnswer, DecodeError> {
    let mut set = AskedSet::new(asked.iter().map(|(t, p, _)| (t.as_str(), *p)));
    let mut r = Reader::new(body);
    throttle(&mut r)?;
    let nt = r.array_len(6)?;
    let mut topics = Vec::with_capacity(nt.min(asked.len()));
    for _ in 0..nt {
        let name = set.topic(r.str_ref()?, "list offsets topic not asked", "list offsets topic twice")?;
        let np = r.array_len(26)?;
        let mut parts = Vec::with_capacity(np);
        for _ in 0..np {
            let partition = r.i32()?;
            set.take(name, partition, "list offsets partition not asked")?;
            let error_code = r.i16()?;
            let timestamp = r.i64()?;
            let offset = r.i64()?;
            r.i32()?;
            parts.push(OffsetPartition { partition, error_code, timestamp, offset });
        }
        topics.push((name.to_owned(), parts));
    }
    r.finish()?;
    Ok(ListOffsetsAnswer { topics })
}

/// Decodes a Fetch v11 answer for the partitions that Hune asked for. The record bytes of each partition
/// stay as a slice of `body`: the batch decoder reads them. The answer has no fetch session: a session id
/// other than 0 is an error. A topic or a partition that Hune did not ask for, and a partition that comes
/// twice, are errors: the decoder stops at the first one, before it reads the partitions that follow.
///
/// # Errors
///
/// [`DecodeError`].
pub fn decode_fetch<'a>(body: &'a [u8], asked: &[FetchPartition]) -> Result<(i16, FetchWire<'a>), DecodeError> {
    let mut set = AskedSet::new(asked.iter().map(|p| (p.topic.as_str(), p.partition)));
    let mut r = Reader::new(body);
    throttle(&mut r)?;
    let error_code = r.i16()?;
    if r.i32()? != 0 {
        return Err(DecodeError::Invalid("fetch session id"));
    }
    let nt = r.array_len(6)?;
    let mut partitions = Vec::new();
    for _ in 0..nt {
        let topic = r.str_ref()?;
        set.topic(topic, "fetch topic not asked", "fetch topic twice")?;
        let np = r.array_len(42)?;
        for _ in 0..np {
            let partition = r.i32()?;
            set.take(topic, partition, "fetch partition not asked")?;
            let part_error = r.i16()?;
            let high_watermark = r.i64()?;
            let last_stable_offset = r.i64()?;
            let log_start_offset = r.i64()?;
            let na = r.nullable_array_len(16)?;
            let mut aborted = Vec::with_capacity(na.unwrap_or(0));
            for _ in 0..na.unwrap_or(0) {
                aborted.push(AbortedTransaction { producer_id: r.i64()?, first_offset: r.i64()? });
            }
            r.i32()?;
            let records = r.nullable_bytes()?;
            partitions.push(FetchPartitionWire {
                topic,
                partition,
                error_code: part_error,
                high_watermark,
                last_stable_offset,
                log_start_offset,
                aborted,
                records,
            });
        }
    }
    r.finish()?;
    Ok((error_code, FetchWire { partitions }))
}

/// Decodes a FindCoordinator v2 answer. The error message is read and dropped.
///
/// # Errors
///
/// [`DecodeError`].
pub fn decode_find_coordinator(body: &[u8]) -> Result<FindCoordinatorAnswer, DecodeError> {
    let mut r = Reader::new(body);
    throttle(&mut r)?;
    let error_code = r.i16()?;
    r.nullable_string()?;
    let node_id = r.i32()?;
    let host = r.string()?;
    let port = r.i32()?;
    r.finish()?;
    Ok(FindCoordinatorAnswer { error_code, node_id, host, port })
}

/// Decodes an OffsetFetch v5 answer for the topics and partitions that Hune asked for. A topic or a
/// partition that Hune did not ask for, and a partition that comes twice, are errors. The answer holds the
/// asked names: no name of a broker reaches the result.
///
/// # Errors
///
/// [`DecodeError`].
pub fn decode_offset_fetch(body: &[u8], asked: &[(String, Vec<i32>)]) -> Result<OffsetFetchAnswer, DecodeError> {
    let mut set = AskedSet::new(asked.iter().flat_map(|(t, ps)| ps.iter().map(move |p| (t.as_str(), *p))));
    // A topic that Hune asked for with no partition is still an asked topic.
    for (t, _) in asked {
        set.add_topic(t);
    }
    let mut r = Reader::new(body);
    throttle(&mut r)?;
    let nt = r.array_len(6)?;
    let mut topics = Vec::with_capacity(nt.min(asked.len()));
    for _ in 0..nt {
        let name = set.topic(r.str_ref()?, "offset fetch topic not asked", "offset fetch topic twice")?;
        let np = r.array_len(18)?;
        let mut parts = Vec::with_capacity(np);
        for _ in 0..np {
            let partition = r.i32()?;
            set.take(name, partition, "offset fetch partition not asked")?;
            let committed_offset = r.i64()?;
            r.i32()?;
            r.nullable_string()?;
            let error_code = r.i16()?;
            parts.push(CommittedPartition { partition, committed_offset, error_code });
        }
        topics.push((name.to_owned(), parts));
    }
    let error_code = r.i16()?;
    r.finish()?;
    Ok(OffsetFetchAnswer { topics, error_code })
}

/// Decodes a DescribeGroups v4 answer. The members are read and dropped.
///
/// # Errors
///
/// [`DecodeError`].
pub fn decode_describe_groups(body: &[u8]) -> Result<Vec<GroupAnswer>, DecodeError> {
    let mut r = Reader::new(body);
    throttle(&mut r)?;
    let ng = r.array_len(16)?;
    let mut groups = Vec::with_capacity(ng);
    for _ in 0..ng {
        let error_code = r.i16()?;
        let group_id = r.string()?;
        r.string()?;
        r.string()?;
        r.string()?;
        let nm = r.array_len(16)?;
        for _ in 0..nm {
            r.string()?;
            r.nullable_string()?;
            r.string()?;
            r.string()?;
            r.bytes()?;
            r.bytes()?;
        }
        let authorized_operations = r.i32()?;
        groups.push(GroupAnswer { error_code, group_id, authorized_operations });
    }
    r.finish()?;
    Ok(groups)
}

#[cfg(test)]
pub(crate) mod testenc {
    //! Builders of answer bodies, written from the layouts of the message definitions. The tests use
    //! them for the decoders and for the fake broker.

    use super::*;

    pub fn api_versions(error: i16, ranges: &[(i16, i16, i16)]) -> Vec<u8> {
        let mut w = Writer::new();
        w.i16(error);
        w.array_len(ranges.len());
        for (k, lo, hi) in ranges {
            w.i16(*k);
            w.i16(*lo);
            w.i16(*hi);
        }
        w.i32(0);
        w.finish().unwrap()
    }

    /// The ranges of a broker that holds each version of 8c.5.
    pub fn good_ranges() -> Vec<(i16, i16, i16)> {
        ApiKey::ALL.iter().map(|k| (k.code(), 0, k.version() + 2)).collect()
    }

    pub fn sasl_handshake(error: i16, mechanisms: &[&str]) -> Vec<u8> {
        let mut w = Writer::new();
        w.i16(error);
        w.array_len(mechanisms.len());
        for m in mechanisms {
            w.string(m);
        }
        w.finish().unwrap()
    }

    pub fn sasl_authenticate(error: i16, message: Option<&str>, bytes: &[u8], lifetime_ms: i64) -> Vec<u8> {
        let mut w = Writer::new();
        w.i16(error);
        w.nullable_string(message);
        w.bytes(bytes);
        w.i64(lifetime_ms);
        w.finish().unwrap()
    }

    pub struct B(pub i32, pub &'static str, pub i32);
    pub struct P(pub i16, pub i32, pub i32);
    pub struct T(pub i16, pub &'static str, pub Vec<P>, pub i32);

    pub fn metadata(brokers: &[B], topics: &[T], cluster_ops: i32) -> Vec<u8> {
        let mut w = Writer::new();
        w.i32(0);
        w.array_len(brokers.len());
        for B(id, host, port) in brokers {
            w.i32(*id);
            w.string(host);
            w.i32(*port);
            w.nullable_string(None);
        }
        w.nullable_string(Some("cluster"));
        w.i32(0);
        w.array_len(topics.len());
        for T(err, name, parts, ops) in topics {
            w.i16(*err);
            w.string(name);
            w.bool(false);
            w.array_len(parts.len());
            for P(perr, index, leader) in parts {
                w.i16(*perr);
                w.i32(*index);
                w.i32(*leader);
                w.i32(5);
                for n in [1, 1, 0] {
                    w.array_len(n);
                    for _ in 0..n {
                        w.i32(0);
                    }
                }
            }
            w.i32(*ops);
        }
        w.i32(cluster_ops);
        w.finish().unwrap()
    }

    pub type OffsetRow = (i32, i16, i64, i64);
    pub type CommitRow = (i32, i64, i16);

    pub fn list_offsets(topics: &[(&str, Vec<OffsetRow>)]) -> Vec<u8> {
        let mut w = Writer::new();
        w.i32(0);
        w.array_len(topics.len());
        for (name, parts) in topics {
            w.string(name);
            w.array_len(parts.len());
            for (p, err, ts, off) in parts {
                w.i32(*p);
                w.i16(*err);
                w.i64(*ts);
                w.i64(*off);
                w.i32(0);
            }
        }
        w.finish().unwrap()
    }

    pub struct FP {
        pub topic: &'static str,
        pub partition: i32,
        pub error: i16,
        pub high: i64,
        pub aborted: Option<Vec<(i64, i64)>>,
        pub records: Option<Vec<u8>>,
    }

    pub fn fetch(error: i16, session: i32, parts: &[FP]) -> Vec<u8> {
        let mut w = Writer::new();
        w.i32(0);
        w.i16(error);
        w.i32(session);
        // One topic block for each run of the same topic.
        let mut topics: Vec<(&str, Vec<&FP>)> = Vec::new();
        for p in parts {
            match topics.iter_mut().find(|(t, _)| *t == p.topic) {
                Some((_, l)) => l.push(p),
                None => topics.push((p.topic, vec![p])),
            }
        }
        w.array_len(topics.len());
        for (topic, list) in topics {
            w.string(topic);
            w.array_len(list.len());
            for p in list {
                w.i32(p.partition);
                w.i16(p.error);
                w.i64(p.high);
                w.i64(p.high);
                w.i64(0);
                match &p.aborted {
                    None => w.i32(-1),
                    Some(a) => {
                        w.array_len(a.len());
                        for (pid, first) in a {
                            w.i64(*pid);
                            w.i64(*first);
                        }
                    }
                }
                w.i32(-1);
                match &p.records {
                    None => w.i32(-1),
                    Some(r) => w.bytes(r),
                }
            }
        }
        w.finish().unwrap()
    }

    pub fn find_coordinator(error: i16, node: i32, host: &str, port: i32) -> Vec<u8> {
        let mut w = Writer::new();
        w.i32(0);
        w.i16(error);
        w.nullable_string(None);
        w.i32(node);
        w.string(host);
        w.i32(port);
        w.finish().unwrap()
    }

    pub fn offset_fetch(topics: &[(&str, Vec<CommitRow>)], error: i16) -> Vec<u8> {
        let mut w = Writer::new();
        w.i32(0);
        w.array_len(topics.len());
        for (name, parts) in topics {
            w.string(name);
            w.array_len(parts.len());
            for (p, off, err) in parts {
                w.i32(*p);
                w.i64(*off);
                w.i32(-1);
                w.nullable_string(Some(""));
                w.i16(*err);
            }
        }
        w.i16(error);
        w.finish().unwrap()
    }

    pub fn describe_groups(groups: &[(i16, &str, i32)]) -> Vec<u8> {
        let mut w = Writer::new();
        w.i32(0);
        w.array_len(groups.len());
        for (err, id, ops) in groups {
            w.i16(*err);
            w.string(id);
            w.string("Stable");
            w.string("consumer");
            w.string("range");
            w.array_len(1);
            w.string("member-1");
            w.nullable_string(None);
            w.string("client");
            w.string("/127.0.0.1");
            w.bytes(&[1, 2, 3]);
            w.bytes(&[4, 5]);
            w.i32(*ops);
        }
        w.finish().unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::testenc::*;
    use super::*;

    fn s(v: &str) -> String {
        v.to_owned()
    }

    fn fp(topic: &str, partition: i32) -> FetchPartition {
        FetchPartition { topic: s(topic), partition, fetch_offset: 0, max_bytes: 100 }
    }

    /// The exact bytes of each request body, written by hand from the message definitions.
    #[test]
    fn the_request_bodies_have_the_exact_layout() {
        assert_eq!(KafkaRequest::ApiVersions.encode_body().unwrap(), Vec::<u8>::new());
        assert_eq!(
            KafkaRequest::SaslHandshake { mechanism: KafkaSaslMechanism::ScramSha256 }.encode_body().unwrap(),
            [&[0u8, 13][..], b"SCRAM-SHA-256"].concat()
        );
        assert!(KafkaRequest::SaslHandshake { mechanism: KafkaSaslMechanism::None }.encode_body().is_err());
        assert_eq!(KafkaRequest::SaslAuthenticate { bytes: vec![1, 2] }.encode_body().unwrap(), [0, 0, 0, 2, 1, 2]);
        // Metadata v8: [topic], allow_auto_topic_creation = false, two authorized operation flags.
        assert_eq!(
            KafkaRequest::Metadata { topics: vec![s("ab")], authorized_operations: true }.encode_body().unwrap(),
            [0, 0, 0, 1, 0, 2, b'a', b'b', 0, 1, 1]
        );
        assert_eq!(
            KafkaRequest::Metadata { topics: vec![], authorized_operations: false }.encode_body().unwrap(),
            [0, 0, 0, 0, 0, 0, 0]
        );
        // ListOffsets v5: replica -1, isolation, [topic, [partition, epoch -1, time]]. Two partitions of
        // one topic share one topic block.
        let b = KafkaRequest::ListOffsets {
            isolation: KafkaIsolation::ReadCommitted,
            partitions: vec![(s("t"), 0, -2), (s("u"), 3, -1), (s("t"), 1, 5)],
        }
        .encode_body()
        .unwrap();
        // A partition twice in one request is refused.
        let twice = KafkaRequest::ListOffsets {
            isolation: KafkaIsolation::ReadCommitted,
            partitions: vec![(s("t"), 0, -2), (s("t"), 0, -1)],
        };
        assert!(matches!(twice.encode_body(), Err(EncodeError::Invalid(_))));
        let mut want = vec![0xff, 0xff, 0xff, 0xff, 1, 0, 0, 0, 2];
        want.extend([0, 1, b't', 0, 0, 0, 2]);
        want.extend([0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff]);
        want.extend((-2i64).to_be_bytes());
        want.extend([0, 0, 0, 1, 0xff, 0xff, 0xff, 0xff]);
        want.extend(5i64.to_be_bytes());
        want.extend([0, 1, b'u', 0, 0, 0, 1, 0, 0, 0, 3, 0xff, 0xff, 0xff, 0xff]);
        want.extend((-1i64).to_be_bytes());
        assert_eq!(b, want);
        // FindCoordinator v2: key, key type 0.
        assert_eq!(KafkaRequest::FindCoordinator { group: s("g") }.encode_body().unwrap(), [0, 1, b'g', 0]);
        // OffsetFetch v5.
        assert_eq!(
            KafkaRequest::OffsetFetch { group: s("g"), topics: vec![(s("t"), vec![0, 2])] }.encode_body().unwrap(),
            [0, 1, b'g', 0, 0, 0, 1, 0, 1, b't', 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 2]
        );
        // DescribeGroups v4: [group], include_authorized_operations = true.
        assert_eq!(
            KafkaRequest::DescribeGroups { groups: vec![s("g")] }.encode_body().unwrap(),
            [0, 0, 0, 1, 0, 1, b'g', 1]
        );
    }

    #[test]
    fn l1_04_the_debug_text_of_a_sasl_message_holds_the_length_only() {
        // The bytes of a PLAIN message hold the password: `\0user\0hunter2`.
        let plain = KafkaRequest::SaslAuthenticate { bytes: b"\0alice\0hunter2".to_vec() };
        let text = format!("{plain:?}");
        assert!(!text.contains("hunter2"), "{text}");
        // The derived text lists each byte as a number: the byte of `h` is 104 and the byte of `7` is 55.
        assert!(!text.contains("104") && !text.contains("55"), "{text}");
        assert!(text.contains("14"), "{text}");
        let wrapped = format!("{:?}", Some(&plain));
        assert!(!wrapped.contains("104"), "{wrapped}");
        // The other requests keep a readable text.
        let text = format!("{:?}", KafkaRequest::FindCoordinator { group: s("billing") });
        assert!(text.contains("billing"), "{text}");
    }

    #[test]
    fn the_fetch_body_has_no_session_no_wait_and_no_group() {
        let b = KafkaRequest::Fetch {
            isolation: KafkaIsolation::ReadUncommitted,
            max_bytes: 1000,
            partitions: vec![FetchPartition { topic: s("t"), partition: 2, fetch_offset: 77, max_bytes: 900 }],
        }
        .encode_body()
        .unwrap();
        let mut want = vec![];
        want.extend((-1i32).to_be_bytes()); // replica id
        want.extend(0i32.to_be_bytes()); // max_wait_ms
        want.extend(1i32.to_be_bytes()); // min_bytes
        want.extend(1000i32.to_be_bytes()); // max_bytes
        want.push(0); // isolation level
        want.extend(0i32.to_be_bytes()); // session id
        want.extend((-1i32).to_be_bytes()); // session epoch
        want.extend([0, 0, 0, 1, 0, 1, b't', 0, 0, 0, 1]);
        want.extend(2i32.to_be_bytes());
        want.extend((-1i32).to_be_bytes()); // current leader epoch
        want.extend(77i64.to_be_bytes());
        want.extend((-1i64).to_be_bytes()); // log start offset
        want.extend(900i32.to_be_bytes());
        want.extend([0, 0, 0, 0]); // forgotten topics
        want.extend([0, 0]); // rack id
        assert_eq!(b, want);
        let committed =
            KafkaRequest::Fetch { isolation: KafkaIsolation::ReadCommitted, max_bytes: 1, partitions: vec![] }
                .encode_body()
                .unwrap();
        assert_eq!(committed[16], 1);
    }

    #[test]
    fn the_request_of_a_key_has_the_key_of_the_table() {
        let all = [
            (KafkaRequest::ApiVersions, 18, 2),
            (KafkaRequest::SaslHandshake { mechanism: KafkaSaslMechanism::Plain }, 17, 1),
            (KafkaRequest::SaslAuthenticate { bytes: vec![] }, 36, 1),
            (KafkaRequest::Metadata { topics: vec![], authorized_operations: false }, 3, 8),
            (KafkaRequest::ListOffsets { isolation: KafkaIsolation::ReadCommitted, partitions: vec![] }, 2, 5),
            (KafkaRequest::Fetch { isolation: KafkaIsolation::ReadCommitted, max_bytes: 0, partitions: vec![] }, 1, 11),
            (KafkaRequest::FindCoordinator { group: s("g") }, 10, 2),
            (KafkaRequest::OffsetFetch { group: s("g"), topics: vec![] }, 9, 5),
            (KafkaRequest::DescribeGroups { groups: vec![] }, 15, 4),
        ];
        for (r, key, version) in all {
            assert_eq!((r.api().code(), r.api().version()), (key, version));
        }
    }

    #[test]
    fn api_versions_decodes_and_reads_a_version_0_error_body() {
        let a = decode_api_versions(&api_versions(0, &[(18, 0, 3), (1, 4, 17)])).unwrap();
        assert_eq!(a.error_code, 0);
        assert_eq!(a.apis, [ApiRange { key: 18, min: 0, max: 3 }, ApiRange { key: 1, min: 4, max: 17 }]);
        // The answer of a broker that does not know the version 2: error 35, version 0 body.
        let mut v0 = vec![0, 35, 0, 0, 0, 1, 0, 18, 0, 0, 0, 1];
        let a = decode_api_versions(&v0).unwrap();
        assert_eq!((a.error_code, a.apis.len()), (35, 0));
        // With error 0, a body that breaks the layout is an error.
        v0[1] = 0;
        assert!(decode_api_versions(&v0).is_err());
        assert!(decode_api_versions(&[]).is_err());
        let mut trailing = api_versions(0, &[(18, 0, 3)]);
        trailing.push(0);
        assert_eq!(decode_api_versions(&trailing), Err(DecodeError::TrailingBytes));
    }

    #[test]
    fn the_sasl_answers_decode() {
        let a = decode_sasl_handshake(&sasl_handshake(0, &["PLAIN", "SCRAM-SHA-256"])).unwrap();
        assert_eq!((a.error_code, a.mechanisms), (0, vec![s("PLAIN"), s("SCRAM-SHA-256")]));
        let a =
            decode_sasl_authenticate(&sasl_authenticate(58, Some("Authentication failed: secret"), b"x", 3_600_000))
                .unwrap();
        assert_eq!((a.error_code, a.auth_bytes.as_slice(), a.session_lifetime_ms), (58, &b"x"[..], 3_600_000));
        // The debug text holds no message and no byte.
        let text = format!("{a:?}");
        assert!(!text.contains("secret") && !text.contains("120"), "{text}");
        let a = decode_sasl_authenticate(&sasl_authenticate(0, None, b"", 0)).unwrap();
        assert!(a.auth_bytes.is_empty());
    }

    #[test]
    fn metadata_decodes_brokers_topics_partitions_and_operations() {
        let body = metadata(
            &[B(1, "kafka-0", 9092), B(2, "kafka-1", 9093)],
            &[T(0, "orders", vec![P(0, 0, 1), P(0, 1, -1)], 0b1_0000_1000), T(3, "nope", vec![], OPERATIONS_UNKNOWN)],
            0,
        );
        let m = decode_metadata(&body).unwrap();
        assert_eq!(m.brokers.len(), 2);
        assert_eq!((m.brokers[1].node_id, m.brokers[1].host.as_str(), m.brokers[1].port), (2, "kafka-1", 9093));
        assert!(m.brokers.iter().all(|b| b.listed.is_none()));
        assert_eq!(m.topics[0].name, "orders");
        assert_eq!(m.topics[0].partitions.len(), 2);
        assert_eq!((m.topics[0].partitions[1].index, m.topics[0].partitions[1].leader), (1, -1));
        assert_eq!(m.topics[0].authorized_operations, 0b1_0000_1000);
        assert_eq!((m.topics[1].error_code, m.topics[1].authorized_operations), (3, OPERATIONS_UNKNOWN));
        assert_eq!(m.cluster_authorized_operations, 0);
        assert_eq!(m.unlisted(), ["kafka-0:9092", "kafka-1:9093"]);
        assert_eq!(m.broker_of(1), None);
    }

    #[test]
    fn list_offsets_find_coordinator_offset_fetch_and_describe_groups_decode() {
        let asked_lo = [(s("t"), 0, -1), (s("t"), 1, -1)];
        let a = decode_list_offsets(&list_offsets(&[("t", vec![(0, 0, 5, 10), (1, 3, -1, -1)])]), &asked_lo).unwrap();
        assert_eq!(a.topics[0].0, "t");
        assert_eq!(a.topics[0].1[0], OffsetPartition { partition: 0, error_code: 0, timestamp: 5, offset: 10 });
        assert_eq!(a.topics[0].1[1].error_code, 3);
        let c = decode_find_coordinator(&find_coordinator(0, 4, "kafka-1", 9093)).unwrap();
        assert_eq!((c.error_code, c.node_id, c.host.as_str(), c.port), (0, 4, "kafka-1", 9093));
        let asked_of = [(s("t"), vec![0, 1])];
        let o = decode_offset_fetch(&offset_fetch(&[("t", vec![(0, 7, 0), (1, -1, 0)])], 0), &asked_of).unwrap();
        assert_eq!(o.topics[0].1[0], CommittedPartition { partition: 0, committed_offset: 7, error_code: 0 });
        assert_eq!(o.topics[0].1[1].committed_offset, -1);
        let g = decode_describe_groups(&describe_groups(&[
            (0, "billing", 0b1_0000_0000),
            (30, "audit", OPERATIONS_UNKNOWN),
        ]))
        .unwrap();
        assert_eq!((g[0].group_id.as_str(), g[0].authorized_operations), ("billing", 0b1_0000_0000));
        assert_eq!((g[1].error_code, g[1].authorized_operations), (30, OPERATIONS_UNKNOWN));
    }

    #[test]
    fn fetch_decodes_the_partitions_and_leaves_the_record_bytes() {
        let body = fetch(
            0,
            0,
            &[
                FP { topic: "t", partition: 0, error: 0, high: 5, aborted: None, records: Some(vec![1, 2, 3]) },
                FP { topic: "t", partition: 1, error: 1, high: 0, aborted: Some(vec![(9, 4)]), records: None },
            ],
        );
        let asked = [fp("t", 0), fp("t", 1)];
        let (code, f) = decode_fetch(&body, &asked).unwrap();
        assert_eq!(code, 0);
        assert_eq!(f.partitions.len(), 2);
        assert_eq!(f.partitions[0].records, Some(&[1u8, 2, 3][..]));
        assert_eq!((f.partitions[1].error_code, f.partitions[1].records), (1, None));
        assert_eq!(f.partitions[1].aborted, [AbortedTransaction { producer_id: 9, first_offset: 4 }]);
        assert_eq!(f.partitions[0].topic, "t");
        // A fetch session id other than 0 is refused: Hune sends no session.
        let body = fetch(0, 5, &[]);
        assert_eq!(decode_fetch(&body, &asked), Err(DecodeError::Invalid("fetch session id")));
    }

    #[test]
    fn every_decoder_rejects_cut_bodies_and_never_panics() {
        let bodies: Vec<(&str, Vec<u8>)> = vec![
            ("api_versions", api_versions(0, &good_ranges())),
            ("sasl_handshake", sasl_handshake(0, &["PLAIN"])),
            ("sasl_authenticate", sasl_authenticate(0, Some("m"), b"abc", 5)),
            ("metadata", metadata(&[B(1, "h", 1)], &[T(0, "t", vec![P(0, 0, 1)], 0)], 0)),
            ("list_offsets", list_offsets(&[("t", vec![(0, 0, 1, 2)])])),
            (
                "fetch",
                fetch(
                    0,
                    0,
                    &[FP {
                        topic: "t",
                        partition: 0,
                        error: 0,
                        high: 1,
                        aborted: Some(vec![(1, 2)]),
                        records: Some(vec![1; 9]),
                    }],
                ),
            ),
            ("find_coordinator", find_coordinator(0, 1, "h", 1)),
            ("offset_fetch", offset_fetch(&[("t", vec![(0, 1, 0)])], 0)),
            ("describe_groups", describe_groups(&[(0, "g", 0)])),
        ];
        let asked_lo = [(s("t"), 0, -1)];
        let asked_of = [(s("t"), vec![0])];
        let asked_f = [fp("t", 0)];
        let decode = |name: &str, b: &[u8]| -> bool {
            match name {
                "api_versions" => {
                    decode_api_versions(b).map(|a| a.error_code == 0 && !a.apis.is_empty()).unwrap_or(false)
                }
                "sasl_handshake" => decode_sasl_handshake(b).is_ok(),
                "sasl_authenticate" => decode_sasl_authenticate(b).is_ok(),
                "metadata" => decode_metadata(b).is_ok(),
                "list_offsets" => decode_list_offsets(b, &asked_lo).is_ok(),
                "fetch" => decode_fetch(b, &asked_f).is_ok(),
                "find_coordinator" => decode_find_coordinator(b).is_ok(),
                "offset_fetch" => decode_offset_fetch(b, &asked_of).is_ok(),
                _ => decode_describe_groups(b).is_ok(),
            }
        };
        for (name, body) in &bodies {
            assert!(decode(name, body), "{name} whole");
            for cut in 0..body.len() {
                assert!(!decode(name, &body[..cut]), "{name} cut at {cut}");
            }
            let mut more = body.clone();
            more.push(0);
            assert!(!decode(name, &more), "{name} with a trailing byte");
            // Every byte flipped to 0xff: no panic, whatever the result.
            for i in 0..body.len() {
                let mut x = body.clone();
                x[i] = 0xff;
                let _ = decode(name, &x);
            }
        }
    }

    #[test]
    fn a_huge_count_is_refused_before_any_allocation() {
        // Each decoder gets a count of 2^31 - 1 where an array starts.
        let big = [0x7f, 0xff, 0xff, 0xff];
        let mut m = vec![0, 0, 0, 0];
        m.extend(big);
        assert_eq!(decode_metadata(&m), Err(DecodeError::CountTooLarge));
        assert_eq!(decode_list_offsets(&m, &[]), Err(DecodeError::CountTooLarge));
        assert_eq!(decode_offset_fetch(&m, &[]), Err(DecodeError::CountTooLarge));
        assert_eq!(decode_describe_groups(&m), Err(DecodeError::CountTooLarge));
        let mut h = vec![0, 0];
        h.extend(big);
        assert_eq!(decode_sasl_handshake(&h), Err(DecodeError::CountTooLarge));
        let mut f = vec![0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        f.extend(big);
        assert_eq!(decode_fetch(&f, &[]), Err(DecodeError::CountTooLarge));
    }

    /// A topic name of the largest size that a Kafka string can hold.
    fn huge_topic() -> &'static str {
        Box::leak("t".repeat(32_767).into_boxed_str())
    }

    #[test]
    fn l2_01_fetch_refuses_an_unknown_topic_before_it_reads_the_partitions() {
        // One topic of 32,767 bytes with 3,000 partitions: the old decoder cloned the name for each one.
        let parts: Vec<FP> = (0..3_000)
            .map(|i| FP { topic: huge_topic(), partition: i, error: 0, high: 1, aborted: None, records: None })
            .collect();
        let body = fetch(0, 0, &parts);
        let asked = [fp("orders", 0)];
        assert!(matches!(decode_fetch(&body, &asked), Err(DecodeError::Invalid("fetch topic not asked"))));
        // The same holds when the answer has a topic that Hune asked for and another one that it did not.
        let mixed = fetch(
            0,
            0,
            &[
                FP { topic: "orders", partition: 0, error: 0, high: 1, aborted: None, records: None },
                FP { topic: "x https://evil.example", partition: 0, error: 0, high: 1, aborted: None, records: None },
            ],
        );
        assert!(decode_fetch(&mixed, &asked).is_err());
    }

    #[test]
    fn l2_01_fetch_refuses_a_partition_that_is_not_asked_or_is_repeated() {
        let one = |p: i32| FP { topic: "t", partition: p, error: 0, high: 1, aborted: None, records: None };
        let asked = [fp("t", 0), fp("t", 1)];
        assert!(decode_fetch(&fetch(0, 0, &[one(0), one(2)]), &asked).is_err());
        assert!(decode_fetch(&fetch(0, 0, &[one(0), one(0)]), &asked).is_err());
        assert!(decode_fetch(&fetch(0, 0, &[one(1)]), &asked).is_ok());
    }

    #[test]
    fn l2_01_fetch_shares_the_topic_with_the_body_and_never_copies_it() {
        let body = fetch(
            0,
            0,
            &[
                FP { topic: "t", partition: 0, error: 0, high: 1, aborted: None, records: None },
                FP { topic: "t", partition: 1, error: 0, high: 1, aborted: None, records: None },
            ],
        );
        let (_, f) = decode_fetch(&body, &[fp("t", 0), fp("t", 1)]).unwrap();
        let range = body.as_ptr_range();
        for p in &f.partitions {
            assert!(range.contains(&p.topic.as_ptr()), "the topic is a slice of the body");
        }
    }

    #[test]
    fn l2_02_offset_fetch_refuses_a_topic_and_a_partition_that_are_not_asked() {
        let asked = [(s("t"), vec![0, 1])];
        let rows: Vec<CommitRow> = (0..3_000).map(|i| (i, 1, 0)).collect();
        let body = offset_fetch(&[(huge_topic(), rows)], 0);
        assert!(matches!(
            decode_offset_fetch(&body, &asked),
            Err(DecodeError::Invalid("offset fetch topic not asked"))
        ));
        let evil = offset_fetch(&[("x https://evil.example", vec![(0, 1, 29)])], 0);
        assert!(decode_offset_fetch(&evil, &asked).is_err());
        let extra = offset_fetch(&[("t", vec![(0, 1, 0), (7, 1, 0)])], 0);
        assert!(decode_offset_fetch(&extra, &asked).is_err());
        let twice = offset_fetch(&[("t", vec![(0, 1, 0), (0, 1, 0)])], 0);
        assert!(decode_offset_fetch(&twice, &asked).is_err());
        // An answer for the asked pairs gives the asked names.
        let good = offset_fetch(&[("t", vec![(1, 5, 0), (0, 4, 0)])], 0);
        assert_eq!(decode_offset_fetch(&good, &asked).unwrap().topics[0].0, "t");
    }

    /// The body of an answer with `n` blocks of one topic and no partition: 7 bytes each.
    fn repeated_blocks(head: &[u8], n: usize, tail: &[u8]) -> Vec<u8> {
        let mut w = Writer::new();
        w.array_len(n);
        let mut body = head.to_vec();
        body.extend(w.finish().unwrap());
        for _ in 0..n {
            let mut b = Writer::new();
            b.string("t");
            b.array_len(0);
            body.extend(b.finish().unwrap());
        }
        body.extend(tail);
        body
    }

    #[test]
    fn l2_02_a_topic_block_that_comes_twice_is_refused_at_the_second_block() {
        // A 4 MiB answer of empty blocks of one asked topic: 599,186 blocks.
        let n = (4 << 20) / 7;
        let list = repeated_blocks(&[0, 0, 0, 0], n, &[]);
        assert!(list.len() > 4_000_000);
        assert!(matches!(
            decode_list_offsets(&list, &[(s("t"), 0, -1)]),
            Err(DecodeError::Invalid("list offsets topic twice"))
        ));
        let committed = repeated_blocks(&[0, 0, 0, 0], n, &[0, 0]);
        assert!(matches!(
            decode_offset_fetch(&committed, &[(s("t"), vec![0])]),
            Err(DecodeError::Invalid("offset fetch topic twice"))
        ));
        let fetched = repeated_blocks(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0], n, &[]);
        assert!(matches!(decode_fetch(&fetched, &[fp("t", 0)]), Err(DecodeError::Invalid("fetch topic twice"))));
        // Two blocks of one topic with a partition each are refused too: one block holds each topic.
        let two = list_offsets(&[("t", vec![(0, 0, 1, 1)]), ("t", vec![(1, 0, 1, 1)])]);
        assert!(decode_list_offsets(&two, &[(s("t"), 0, -1), (s("t"), 1, -1)]).is_err());
        // One block for each topic is still valid.
        let ok = list_offsets(&[("t", vec![(0, 0, 1, 1)]), ("u", vec![(0, 0, 1, 1)])]);
        assert!(decode_list_offsets(&ok, &[(s("t"), 0, -1), (s("u"), 0, -1)]).is_ok());
    }

    #[test]
    fn v_03_a_metadata_answer_with_more_than_1024_brokers_is_refused_before_the_brokers_are_read() {
        // 349,518 brokers with an empty host fill 4 MiB.
        let mut head = Writer::new();
        head.i32(0);
        head.array_len(349_518);
        let mut body = head.finish().unwrap();
        for i in 0..349_518 {
            let mut w = Writer::new();
            w.i32(i);
            w.string("");
            w.i32(9092);
            w.nullable_string(None);
            body.extend(w.finish().unwrap());
        }
        assert!(body.len() > 4_000_000);
        assert!(matches!(decode_metadata(&body), Err(DecodeError::Invalid("a Metadata answer has too many brokers"))));
        // A cluster of 1,024 brokers is still read.
        let brokers: Vec<B> = (0..1_024).map(|i| B(i, "h", 9092)).collect();
        assert_eq!(decode_metadata(&metadata(&brokers, &[], 0)).unwrap().brokers.len(), 1_024);
        let brokers: Vec<B> = (0..1_025).map(|i| B(i, "h", 9092)).collect();
        assert!(decode_metadata(&metadata(&brokers, &[], 0)).is_err());
    }

    #[test]
    fn v_04_timing_a_list_offsets_request_of_many_partitions_encodes_in_linear_time() {
        // One topic of 200 bytes and 32,768 partitions: the old search made 537 million comparisons.
        let topic = "t".repeat(200);
        let partitions: Vec<(String, i32, i64)> = (0..32_768).map(|i| (topic.clone(), i, -1)).collect();
        let request = KafkaRequest::ListOffsets { isolation: KafkaIsolation::ReadCommitted, partitions };
        let started = std::time::Instant::now();
        let body = request.encode_body().unwrap();
        let spent = started.elapsed();
        assert!(spent < std::time::Duration::from_millis(500), "the encoder took {spent:?}");
        assert!(body.len() > 32_768 * 16);
        // A partition twice is still refused, also far from its first place.
        let mut partitions: Vec<(String, i32, i64)> = (0..100).map(|i| (s("t"), i, -1)).collect();
        partitions.push((s("t"), 3, -2));
        let request = KafkaRequest::ListOffsets { isolation: KafkaIsolation::ReadCommitted, partitions };
        assert!(request.encode_body().is_err());
    }

    #[test]
    fn l2_07_list_offsets_refuses_a_row_that_is_not_asked() {
        let asked = [(s("t"), 0, -1), (s("t"), 1, -1)];
        let rows: Vec<OffsetRow> = (0..3_000).map(|i| (i, 0, 1, 1)).collect();
        assert!(matches!(
            decode_list_offsets(&list_offsets(&[("t", rows.clone())]), &asked),
            Err(DecodeError::Invalid("list offsets partition not asked"))
        ));
        assert!(matches!(
            decode_list_offsets(&list_offsets(&[(huge_topic(), rows)]), &asked),
            Err(DecodeError::Invalid("list offsets topic not asked"))
        ));
        let twice = list_offsets(&[("t", vec![(0, 0, 1, 1), (0, 0, 1, 1)])]);
        assert!(decode_list_offsets(&twice, &asked).is_err());
        assert!(decode_list_offsets(&list_offsets(&[("t", vec![(1, 0, 1, 1), (0, 0, 1, 1)])]), &asked).is_ok());
    }
}
