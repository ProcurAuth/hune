// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Kafka data source (section 8c). One kind serves Apache Kafka and Redpanda. It reads data for
//! panel queries and never writes.
//!
//! The client is code of Hune on the Kafka wire protocol. It uses no Kafka crate. The query language
//! (7.38 to 7.47) and the record model live in `hune_core::kafka`. The network client stays behind the
//! trait [`KafkaClient`].
//!
//! # Modules and the sections that each one implements
//!
//! | Module | Sections | Job |
//! |---|---|---|
//! | `wire` | 8c.4, 8c.5, 8c.7 | The primitive codec, the headers, the size prefix and the constant [`API_KEYS`]. |
//! | `api` | 8c.5 | The nine requests at their versions, and the decoders of their answers. |
//! | `batch` | 8c.6 | The decoder of the record batch version 2, with the transaction filter. |
//! | `codecs` | 8c.2, 8c.6 | The decompressors, behind the cargo feature `kafka-codecs`. |
//! | `sasl` | 8c.4 | PLAIN, SCRAM-SHA-256 and SCRAM-SHA-512. |
//! | `conn` | 8c.4 | One connection: TCP, TLS, ApiVersions, login, one request at a time. |
//! | `client` | 8c.4, 8c.10 | The real client [`WireClient`]: pools, the closed list of brokers. |
//! | `iface` | 8c.17 | The trait [`KafkaClient`], its plain types and [`KafkaError`]. |
//! | `erased` | 8c.17 | The object-safe form of the trait and the [`KafkaConnector`]. |
//! | `errors` | 8c.9 | The error map by class and code. |
//! | `probe` | 8c.13, 8c.14 | The checks K0 to K4, the advice A1 and A2, the verdict. |
//! | `fake` | 8c.17 | A fake client that scripts the answers of a broker, for the tests. |
//!
//! # Status
//!
//! The wire client, the batch decoder, the login, the probe and the error map are complete and tested
//! against a fake broker. The plans of 8c.6 (`exec`) and the type `KafkaSource` come with the query
//! language of `hune-core`.

pub mod api;
pub mod batch;
pub mod client;
pub mod codecs;
mod conn;
// The module `erased` and the functions `run_probe` and `probe_once` serve the source type of the next
// step (`source.rs`). Until it exists, nothing outside their tests calls them.
#[allow(dead_code)]
mod erased;
pub mod errors;
mod fake;
#[cfg(test)]
mod fake_broker;
pub mod iface;
pub mod probe;
pub mod sasl;
pub mod wire;
#[cfg(test)]
mod wire_cases;

pub use api::{ApiRange, CommittedPartition, MetaBroker, MetaPartition, MetaTopic, OffsetPartition};
pub use client::WireClient;
pub use erased::KafkaConnector;
pub use fake::{FakeKafka, Reply, Seen};
pub use iface::{
    ApiVersionsAnswer, BrokerId, ConnectOptions, FetchAnswer, FetchCaps, FetchPartition, FetchRequest,
    FetchedPartition, GroupAnswer, KafkaClient, KafkaError, KafkaErrorClass, KafkaLimit, ListOffsetsAnswer,
    ListOffsetsPartition, ListOffsetsRequest, MetadataAnswer, OffsetFetchAnswer,
};
pub use wire::API_KEYS;
