// SPDX-License-Identifier: MIT OR Apache-2.0
//! The narrow client interface of a Kafka source (8c.17).
//!
//! The trait [`KafkaClient`] is the only way from the logic of the source to a broker. It has one
//! method for each request of 8c.5, and no method that writes data or takes a request of a caller.
//! The logic of the source is generic over the trait. The real client (module `client`) implements
//! it with the connections of 8c.4. The unit tests implement it with the fake client of the module
//! `fake`.
//!
//! The probe of 8c.13 reads the plain answer structures of [`crate::kafka::api`]. The checks are pure
//! functions of them.

use std::fmt;
use std::future::Future;
use std::time::Duration;

use bytes::Bytes;
use hune_core::kafka::KafkaRecord;

use crate::config::{KafkaBroker, KafkaIsolation, KafkaSaslMechanism, KafkaSourceConfig, KafkaTlsMode};
use crate::kafka::api::AbortedTransaction;
pub use crate::kafka::api::{
    ApiVersionsAnswer, BrokerId, FetchPartition, GroupAnswer, ListOffsetsAnswer, MetadataAnswer, OffsetFetchAnswer,
};
use crate::kafka::batch::{BatchError, DecodeParams, decode_partition};

/// The options of a client. The real client builds its connections from them and sets nothing that
/// 8c.4 does not name.
#[derive(Clone)]
pub struct ConnectOptions {
    /// The brokers, all of them (8c.4). The client connects to no other host.
    pub brokers: Vec<KafkaBroker>,
    /// The mode of TLS.
    pub tls_mode: KafkaTlsMode,
    /// The PEM bytes of the CA certificates: the only trust roots.
    pub tls_ca_pem: Option<Vec<u8>>,
    /// The SASL mechanism.
    pub sasl_mechanism: KafkaSaslMechanism,
    /// The user name.
    pub user: Option<String>,
    /// The password. It never goes to a log.
    pub password: Option<String>,
    /// The client id of each request (8c.12).
    pub client_id: String,
    /// The isolation level of ListOffsets and Fetch.
    pub isolation: KafkaIsolation,
    /// The most idle connections of each pool: `max_concurrent` (8c.10).
    pub max_idle: usize,
    /// The time for the connection, TLS, ApiVersions and the login (8c.4).
    pub connect_timeout: Duration,
}

impl ConnectOptions {
    /// Takes the options from the settings of a block.
    pub fn from_config(config: &KafkaSourceConfig) -> ConnectOptions {
        ConnectOptions {
            brokers: config.brokers.clone(),
            tls_mode: config.tls_mode,
            tls_ca_pem: config.tls_ca_pem.clone(),
            sasl_mechanism: config.sasl_mechanism,
            user: config.user.clone(),
            password: config.password.clone(),
            client_id: config.client_id.clone(),
            isolation: config.isolation,
            max_idle: usize::try_from(config.limits.max_concurrent).unwrap_or(usize::MAX),
            connect_timeout: config.limits.connect_timeout,
        }
    }
}

impl fmt::Debug for ConnectOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConnectOptions")
            .field("brokers", &self.brokers)
            .field("tls_mode", &self.tls_mode)
            .field("tls_ca_pem_bytes", &self.tls_ca_pem.as_ref().map(Vec::len))
            .field("sasl_mechanism", &self.sasl_mechanism)
            .field("user", &self.user)
            .field("password", &self.password.as_ref().map(|_| "(hidden)"))
            .field("client_id", &self.client_id)
            .field("isolation", &self.isolation)
            .field("max_idle", &self.max_idle)
            .field("connect_timeout", &self.connect_timeout)
            .finish()
    }
}

/// The class of a [`KafkaError`]. The error map of 8c.9 reads it with the code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KafkaErrorClass {
    /// The broker answered with an error code.
    Broker,
    /// The link failed: connect, read or write.
    Network,
    /// The TLS handshake failed, and the cause is not the check of the certificate.
    Tls,
    /// The check of the certificate or of the host name failed.
    Certificate,
    /// The login failed.
    Auth,
    /// A deadline passed.
    Timeout,
    /// An answer or a batch breaks the format of 8c.4 or 8c.6.
    Decode,
    /// A cap of 8c.7 stopped the request. [`KafkaError::limit`] names it.
    Limit,
    /// An address of an answer is not in the key `brokers` (8c.4).
    Address,
    /// A record or a batch breaks a rule of the query: a compressed batch in a build without the
    /// feature `kafka-codecs`. The map gives `422 query_error` with `kafka_code` null.
    Query,
}

/// The cap of 8c.7 that stopped a request in the client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KafkaLimit {
    /// `max_fetch_bytes`.
    MaxFetchBytes,
    /// `max_batch_bytes`.
    MaxBatchBytes,
}

impl KafkaLimit {
    /// Gives the name of the key.
    pub fn as_str(self) -> &'static str {
        match self {
            KafkaLimit::MaxFetchBytes => "max_fetch_bytes",
            KafkaLimit::MaxBatchBytes => "max_batch_bytes",
        }
    }
}

/// The error of the client interface (8c.17).
///
/// It carries the Kafka error code when there is one, the topic and the partition when they apply,
/// and a class. The topic and the partition come from the request of Hune, never from the broker. The
/// text `detail` is fixed: it never holds a message of the broker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KafkaError {
    /// The class.
    pub class: KafkaErrorClass,
    /// The Kafka error code, when the broker gave one.
    pub code: Option<i16>,
    /// The topic, when the error is about a topic.
    pub topic: Option<String>,
    /// The partition, when the error is about a partition.
    pub partition: Option<i32>,
    /// The cap, for the class `Limit`.
    pub limit: Option<KafkaLimit>,
    /// A fixed English text. It holds no secret and no text of the broker.
    pub detail: &'static str,
}

impl KafkaError {
    /// Makes an error of a class with a fixed text.
    pub fn new(class: KafkaErrorClass, detail: &'static str) -> KafkaError {
        KafkaError { class, code: None, topic: None, partition: None, limit: None, detail }
    }

    /// Makes an error of the class `Broker` with the error code of an answer.
    pub fn broker(code: i16) -> KafkaError {
        KafkaError { code: Some(code), ..KafkaError::new(KafkaErrorClass::Broker, "The broker gave an error code.") }
    }

    /// Makes an error of the class `Broker` for a topic and, when it applies, a partition.
    pub fn broker_at(code: i16, topic: &str, partition: Option<i32>) -> KafkaError {
        KafkaError { topic: Some(topic.to_owned()), partition, ..KafkaError::broker(code) }
    }

    /// Makes an error of the class `Limit`.
    pub fn limit(limit: KafkaLimit) -> KafkaError {
        KafkaError {
            limit: Some(limit),
            ..KafkaError::new(KafkaErrorClass::Limit, "A limit of the query stopped the read.")
        }
    }

    /// Makes an error of the class `Decode`.
    pub fn decode(detail: &'static str) -> KafkaError {
        KafkaError::new(KafkaErrorClass::Decode, detail)
    }
}

impl fmt::Display for KafkaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.class, self.detail)?;
        if let Some(c) = self.code {
            write!(f, " (code {c})")?;
        }
        Ok(())
    }
}

impl std::error::Error for KafkaError {}

/// One partition of a ListOffsets request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListOffsetsPartition {
    /// The topic.
    pub topic: String,
    /// The partition.
    pub partition: i32,
    /// The time: -2 for the start offset, -1 for the end offset, or milliseconds (8c.5).
    pub timestamp: i64,
}

/// A ListOffsets request to one broker. The isolation level is the one of the client. Each partition
/// appears once: a request for the start, the end and a time of one partition is three requests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListOffsetsRequest {
    /// The partitions.
    pub partitions: Vec<ListOffsetsPartition>,
}

/// A Fetch request to one broker. The isolation level is the one of the client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchRequest {
    /// The `max_bytes` of the request: `min(max_batch_bytes, the rest of max_fetch_bytes)`.
    pub max_bytes: i32,
    /// The partitions, with the offset to read from and the `partition_max_bytes`.
    pub partitions: Vec<FetchPartition>,
}

/// The cap of one Fetch (8c.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FetchCaps {
    /// The cap of the size of the answer: `2 x max_batch_bytes` plus 65,536.
    pub max_answer_bytes: usize,
}

/// The record bytes of one partition of a Fetch answer. The client does not decode them: the plan reads
/// them batch after batch with a `PartitionDecoder`, so that the decoded records of at most one batch exist
/// at a time (8c.7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawRecords {
    /// The record batches, as the broker sent them. A slice of the answer: it holds no copy.
    pub bytes: Bytes,
    /// The aborted transactions of the partition.
    pub aborted: Vec<AbortedTransaction>,
    /// The isolation level of the request.
    pub isolation: KafkaIsolation,
    /// The offset that the request asked for: the decoder drops each record below it.
    pub fetch_offset: i64,
}

/// The records of one partition of a Fetch answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PartitionData {
    /// The record bytes of a broker. The plan decodes them (the real client gives this form).
    Raw(RawRecords),
    /// Records that are decoded already, with the next offset. The fake client gives this form: the
    /// records are at or after the fetch offset, with no control and no aborted record (8c.6).
    Records {
        /// The records.
        records: Vec<KafkaRecord>,
        /// The last offset of the last batch, plus 1. `None` when the answer holds no batch.
        next_offset: Option<i64>,
    },
}

/// One partition of a Fetch answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedPartition {
    /// The topic.
    pub topic: String,
    /// The partition.
    pub partition: i32,
    /// The error code of the partition. 0 is no error.
    pub error_code: i16,
    /// The high watermark.
    pub high_watermark: i64,
    /// The last stable offset, or -1.
    pub last_stable_offset: i64,
    /// The log start offset, or -1.
    pub log_start_offset: i64,
    /// The records.
    pub data: PartitionData,
}

impl FetchedPartition {
    /// Makes a partition with decoded records and no error. The tests and the fake client use it.
    pub fn with_records(
        topic: &str,
        partition: i32,
        records: Vec<KafkaRecord>,
        next_offset: Option<i64>,
    ) -> FetchedPartition {
        FetchedPartition {
            topic: topic.to_owned(),
            partition,
            error_code: 0,
            high_watermark: -1,
            last_stable_offset: -1,
            log_start_offset: -1,
            data: PartitionData::Records { records, next_offset },
        }
    }

    /// Decodes all the records of the partition at once. The tests and the smoke test use it: the plan of a
    /// query reads one batch at a time instead (8c.7).
    ///
    /// # Errors
    ///
    /// A [`BatchError`] of the decoder.
    pub fn decode_all(&self, max_batch_bytes: usize) -> Result<(Vec<KafkaRecord>, Option<i64>), BatchError> {
        match &self.data {
            PartitionData::Records { records, next_offset } => Ok((records.clone(), *next_offset)),
            PartitionData::Raw(raw) => {
                let params = DecodeParams {
                    partition: self.partition,
                    fetch_offset: raw.fetch_offset,
                    isolation: raw.isolation,
                    aborted: &raw.aborted,
                    max_batch_bytes,
                };
                let mut budget = u64::MAX;
                let d = decode_partition(&raw.bytes, &params, &mut budget)?;
                Ok((d.records, d.next_offset))
            }
        }
    }

    /// Makes a partition with an error code and no record.
    pub fn with_error(topic: &str, partition: i32, error_code: i16) -> FetchedPartition {
        FetchedPartition { error_code, ..FetchedPartition::with_records(topic, partition, Vec::new(), None) }
    }
}

/// The answer of a Fetch.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FetchAnswer {
    /// The partitions, in the order of the broker answer.
    pub partitions: Vec<FetchedPartition>,
    /// The size of the answer on the wire.
    pub answer_bytes: u64,
}

/// The narrow client of a Kafka source (8c.5). No method writes data.
///
/// A method has no deadline of its own, except the `connect_timeout` of a new connection. The caller
/// bounds the call with the deadline of the query (8c.8): a dropped call closes its connection.
pub trait KafkaClient: Send + Sync {
    /// Makes a client from the options. It opens no connection yet.
    fn connect(options: ConnectOptions) -> impl Future<Output = Result<Self, KafkaError>> + Send
    where
        Self: Sized;

    /// Metadata of the named topics, from a broker of the list (8c.4). Each broker of the answer has
    /// its item of `brokers` in the field `listed`, or `None` when the list does not hold the address.
    fn metadata(
        &self,
        topics: &[String],
        authorized_operations: bool,
    ) -> impl Future<Output = Result<MetadataAnswer, KafkaError>> + Send;

    /// ListOffsets on one broker.
    fn list_offsets(
        &self,
        broker: BrokerId,
        request: ListOffsetsRequest,
    ) -> impl Future<Output = Result<ListOffsetsAnswer, KafkaError>> + Send;

    /// One Fetch on one broker, with the cap of 8c.7. Gives the record bytes of each partition: the plan
    /// decodes them batch after batch.
    fn fetch(
        &self,
        broker: BrokerId,
        request: FetchRequest,
        caps: FetchCaps,
    ) -> impl Future<Output = Result<FetchAnswer, KafkaError>> + Send;

    /// FindCoordinator for one group. The coordinator is an item of `brokers`.
    fn find_coordinator(&self, group: &str) -> impl Future<Output = Result<BrokerId, KafkaError>> + Send;

    /// OffsetFetch for one group, with the listed topics and partitions only.
    fn offset_fetch(
        &self,
        broker: BrokerId,
        group: &str,
        topics: &[(String, Vec<i32>)],
    ) -> impl Future<Output = Result<OffsetFetchAnswer, KafkaError>> + Send;

    /// DescribeGroups with the authorized operations (8c.13, K4). The client sends each request to
    /// the coordinator of its groups, and gives the groups in the order of `groups`.
    fn describe_groups(&self, groups: &[String]) -> impl Future<Output = Result<Vec<GroupAnswer>, KafkaError>> + Send;

    /// The ApiVersions ranges of a new connection (8c.13, K0). It gives the ranges even when they do
    /// not hold a version of 8c.5: the check K0 reads them.
    fn api_versions(&self) -> impl Future<Output = Result<ApiVersionsAnswer, KafkaError>> + Send;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_debug_text_of_the_options_hides_the_password() {
        let o = ConnectOptions {
            brokers: vec![KafkaBroker { host: "h".to_owned(), port: 9092 }],
            tls_mode: KafkaTlsMode::Disable,
            tls_ca_pem: None,
            sasl_mechanism: KafkaSaslMechanism::ScramSha512,
            user: Some("hune_ro".to_owned()),
            password: Some("secret-password".to_owned()),
            client_id: "hune".to_owned(),
            isolation: KafkaIsolation::ReadCommitted,
            max_idle: 4,
            connect_timeout: Duration::from_secs(5),
        };
        let t = format!("{o:?}");
        assert!(t.contains("(hidden)") && !t.contains("secret-password"));
    }

    #[test]
    fn an_error_carries_a_class_a_code_and_a_fixed_text() {
        let e = KafkaError::broker_at(3, "orders", Some(2));
        assert_eq!(
            (e.class, e.code, e.topic.as_deref(), e.partition),
            (KafkaErrorClass::Broker, Some(3), Some("orders"), Some(2))
        );
        assert_eq!(KafkaError::limit(KafkaLimit::MaxBatchBytes).limit.map(KafkaLimit::as_str), Some("max_batch_bytes"));
        assert_eq!(KafkaError::decode("x").class, KafkaErrorClass::Decode);
        assert_eq!(format!("{}", KafkaError::broker(35)), "Broker: The broker gave an error code. (code 35)");
    }
}
