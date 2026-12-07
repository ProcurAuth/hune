// SPDX-License-Identifier: MIT OR Apache-2.0
//! Hune data sources (section 8). The crate has the `DataSource` trait and the enum `AnySource`.
//! It has the ClickHouse HTTP client, the limits, the admission control and the cancellation.
//!
//! The frame types (7.16) live in `hune_core::frame`. This crate does not depend on the
//! configuration types of the binary: the binary builds a [`ClickHouseSourceConfig`].
//!
//! The PostgreSQL source (section 8a) lives in the module `postgres`. Each submodule names the
//! sections that it implements. The source writes no log line: it queues the advice changes of the
//! probe ([`AdviceChange`]) for the server (`PostgresSource::take_advice_changes`).
//!
//! The MongoDB source (section 8b) lives in the module `mongo`: the narrow client trait `MongoClient`,
//! the logic of the source generic over it, and a fake client for the tests. The build has no MongoDB
//! driver (8b.2): `MongoSource::new` makes a source that stays `misconfigured`.
//!
//! The Kafka source (section 8c) lives in the module `kafka`: Hune's own client on the Kafka wire
//! protocol, the record batch decoder, the login, the probe and the error map. The module has no Kafka
//! crate. The decompressors are behind the cargo feature `kafka-codecs`.
//!
//! The Prometheus source (section 8d) lives in the module `prometheus`: the closed enum of the six requests,
//! the narrow client trait `PromClient`, the real client on the connections of 8.7, a fake client for the
//! tests, the error map, the probe and the logic of the source.
//! The MySQL and MariaDB source (section 8e) lives in the module `mysql`: Hune's own client on the MySQL
//! client protocol, the session pins, the grants check, the frame and the probe. The module has no MySQL crate.
//! The Redis source (section 8f) lives in the module `redis`: Hune's own client on RESP2 (the closed enum of
//! commands, the incremental decoder, the connections with TLS and the login, the pool), the error map, the
//! probe checks R0, R1 and A1, the execution of the plans, the type [`RedisSource`], a fake client and a fake
//! server for the tests. The module has no Redis crate.
//!
//! Cancellation. A caller that drops the future of [`AnySource::query`] closes the connection
//! to ClickHouse at once. ClickHouse then stops the query. For a MySQL source, the crate also sends
//! `KILL QUERY` on a short connection (8e.8). The crate sends `KILL QUERY` to no other kind of server.
#![forbid(unsafe_code)]

mod admission;
mod answer;
mod budget;
mod clickhouse;
mod config;
mod conn;
mod error;
mod grants;
mod kafka;
mod mongo;
mod mysql;
mod postgres;
mod prometheus;
pub mod redis;
mod request;
mod source;
mod types;

pub use admission::AdmissionStats;
pub use budget::{KeptMemory, MemoryReservation, ResultMemoryBudget};
pub use clickhouse::{ClickHouseSource, OLDEST_SUPPORTED_VERSION, PROBE_INTERVAL, parse_version};
pub use config::{
    ClickHouseAuth, ClickHouseSourceConfig, ClientIdentity, KafkaBroker, KafkaIsolation, KafkaSaslMechanism,
    KafkaSourceConfig, KafkaTlsMode, MongoHost, MongoMechanism, MongoSourceConfig, MongoUri, MySqlAuthPlugin,
    MySqlSourceConfig, MySqlTlsMode, PostgresSourceConfig, PostgresSslMode, PromAuth, PromFlagsCheck, PromHeader,
    PromSourceConfig, RedisAccountCheck, RedisSourceConfig, RedisTlsMode, SourceLimits, SourceTls,
};
pub use error::{Ceiling, ErrorCtx, LimitName, MESSAGE_MAX_BYTES, Member, SourceError, SourceSetupError, first_line};
// The modules of the Kafka wire client that the fuzz target and the tests of the binary read.
pub use kafka::{
    API_KEYS as KAFKA_API_KEYS, ApiRange as KafkaApiRange, ApiVersionsAnswer as KafkaApiVersionsAnswer,
    BrokerId as KafkaBrokerId, CommittedPartition as KafkaCommittedPartition, ConnectOptions as KafkaConnectOptions,
    FakeKafka, FetchAnswer as KafkaFetchAnswer, FetchCaps as KafkaFetchCaps, FetchPartition as KafkaFetchPartition,
    FetchRequest as KafkaFetchRequest, FetchedPartition as KafkaFetchedPartition, GroupAnswer as KafkaGroupAnswer,
    KafkaClient, KafkaConnector, KafkaError, KafkaErrorClass, KafkaLimit, KafkaSource,
    ListOffsetsAnswer as KafkaListOffsetsAnswer, ListOffsetsPartition as KafkaListOffsetsPartition,
    ListOffsetsRequest as KafkaListOffsetsRequest, MetaBroker as KafkaMetaBroker, MetaPartition as KafkaMetaPartition,
    MetaTopic as KafkaMetaTopic, MetadataAnswer as KafkaMetadataAnswer, OffsetFetchAnswer as KafkaOffsetFetchAnswer,
    OffsetPartition as KafkaOffsetPartition, PartitionData as KafkaPartitionData, RawRecords as KafkaRawRecords,
    Reply as FakeKafkaReply, Seen as FakeKafkaSeen, WireClient,
};
pub use kafka::{api as kafka_api, batch as kafka_batch, codecs as kafka_codecs, errors as kafka_errors};
pub use kafka::{probe as kafka_probe, sasl as kafka_sasl, wire as kafka_wire};
pub use mongo::uri as mongo_uri;
pub use mongo::{
    APP_NAME as MONGO_APP_NAME, AuthInfo, AuthRole, AuthUser, Batch, CERTIFICATE_CODE_NAME, ConnectOptions,
    CursorHandle, FakeMongo, MongoClient, MongoConnector, MongoError, MongoErrorClass, MongoSource, NO_DRIVER_MESSAGE,
    Privilege, PrivilegeResource, ReadOp, ReadRequest, Reply as FakeMongoReply, ServerInfo,
};
#[cfg(feature = "mongo-driver")]
pub use mongo::{MongoDriver, decode_document as decode_mongo_document, parse_uri as parse_mongo_uri};
pub use mysql::{
    FakeAnswer as FakeMySqlAnswer, FakeColumn as FakeMySqlColumn, FakeMySql, FakeRule as FakeMySqlRule,
    FakeScript as FakeMySqlScript, FakeSeen as FakeMySqlSeen, FakeValue as FakeMySqlValue, MySqlSource,
    apply_time_series_rule as apply_mysql_time_series_rule, wire as mysql_wire,
};
pub use postgres::{AdviceChange, PostgresSource, apply_time_series_rule};
pub use prometheus::{
    FakeProm, FakePromReply, FakePromSeen, HttpClient as PromHttpClient, LabelName as PromLabelName, PROM_REQUESTS,
    PromAnswer, PromClient, PromError, PromErrorClass, PromKind, PromRequest, PromRequestDef, PromSource,
    TimeText as PromTimeText,
};
pub use redis::RedisSource;
pub use source::{AnySource, DataSource};
pub use types::{
    EffectiveLimits, LOG_COMMENT_MAX_BYTES, LOG_COMMENT_SUBJECT_MAX_BYTES, LogComment, LogKind, PreparedQuery, Probe,
    QueryCtx, QueryKind, QueueWait, SourceKind, SourceState, SubjectId, TraceParent, Uuid,
};

/// The version text that the client sends in `User-Agent`.
pub const USER_AGENT: &str = concat!("hune/", env!("CARGO_PKG_VERSION"));
