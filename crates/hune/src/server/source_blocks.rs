// SPDX-License-Identifier: MIT OR Apache-2.0
//! The source blocks of the configuration, seen without their kind (8a.2, 11.33).
//!
//! A `clickhouse` block, a `postgres` block, a `mongodb` block, a `kafka` block, a `prometheus` block, a `mysql` block
//! and a `redis` block share the label space (C11). The
//! server needs the same facts about each of them: the id, the label, the kind and the limits. This module gives them in one
//! list, so no handler reads `config.clickhouse` alone. It gives no host, no user and no secret to
//! a caller that does not need them.

use crate::config::Config;
use hune_core::redis::KeyLists;
use hune_core::sql::Dialect;
use hune_source::{
    KafkaSourceConfig, MongoSourceConfig, MongoUri, MySqlSourceConfig, PostgresSourceConfig, PromSourceConfig,
    RedisSourceConfig, SourceKind,
};
use std::time::Duration;

/// The facts about one source block.
#[derive(Debug, Clone)]
pub struct SourceBlock<'a> {
    /// The id of the block.
    pub id: &'a str,
    /// The label for the page.
    pub label: &'a str,
    /// The kind of the block.
    pub kind: SourceKind,
    /// The host of the server, for the span of a query.
    pub host: &'a str,
    /// The port of the server, for the span of a query.
    pub port: u16,
    /// The time limit of a query.
    pub max_execution_time: Duration,
    /// The row limit of a result.
    pub max_result_rows: u64,
    /// The byte limit of a result.
    pub max_result_bytes: u64,
    /// The size limit of the expanded SQL, or of the expanded MongoDB command in BSON bytes. It is 0 for a `kafka` block
    /// and a `redis` block, which have no such key.
    pub max_query_size: u64,
    /// The longest wait in the admission queue (8.8). The handler of a lookup waits at most this time of S(A) for
    /// the memory of 7.96.
    pub queue_wait: Duration,
    /// The lists `databases` and `collections` of a `mongodb` block (7.33). `None` for the other kinds.
    pub mongo: Option<MongoLists<'a>>,
    /// The lists `topics` and `groups` of a `kafka` block (7.44). `None` for the other kinds.
    pub kafka: Option<KafkaLists<'a>>,
    /// The lists `keys` and `redact` of a `redis` block (7.83). `None` for the other kinds.
    pub redis: Option<&'a KeyLists>,
    /// The key `adhoc_columns` of a `clickhouse` block (4.10c, 13.12). `None` for the other kinds and when the key is
    /// absent: then no ad hoc filter applies on the source.
    pub adhoc_columns: Option<&'a [String]>,
    /// The key `scrape_interval` of a `prometheus` block in milliseconds (7.51, 13.12p). It is 0 for the other kinds.
    pub scrape_interval_ms: u64,
}

/// The lists of a `mongodb` block that the expansion of a query needs (7.33, 7.35).
#[derive(Debug, Clone, Copy)]
pub struct MongoLists<'a> {
    /// The key `databases`: the first name is the default database.
    pub databases: &'a [String],
    /// The key `collections`.
    pub collections: &'a [String],
}

/// The lists of a `kafka` block that the expansion of a query needs (7.44, 7.46).
#[derive(Debug, Clone, Copy)]
pub struct KafkaLists<'a> {
    /// The key `topics`.
    pub topics: &'a [String],
    /// The key `groups`. `None` when the block has no key `groups`.
    pub groups: Option<&'a [String]>,
}

impl<'a> SourceBlock<'a> {
    /// Makes a block of a test with the default limits of 13.12. It has no list of a `mongodb`, `kafka` or `redis` block.
    #[cfg(test)]
    pub(crate) fn stub(id: &'a str, kind: SourceKind) -> SourceBlock<'a> {
        SourceBlock {
            id,
            label: id,
            kind,
            host: "127.0.0.1",
            port: 1,
            max_execution_time: Duration::from_secs(60),
            max_result_rows: 100_000,
            max_result_bytes: 33_554_432,
            max_query_size: 1_048_576,
            queue_wait: Duration::from_secs(5),
            mongo: None,
            kafka: None,
            redis: None,
            adhoc_columns: None,
            scrape_interval_ms: 0,
        }
    }
}

impl SourceBlock<'_> {
    /// Gives the dialect of the SQL of this source (7.19). A `mongodb` source has no SQL dialect (7.27):
    /// it gives `None`, and its query follows 7.28 to 7.35. A `kafka` source gives `None` too (7.38). A `mysql`
    /// source has the dialect `mysql` (7.60).
    pub fn dialect(&self) -> Option<Dialect> {
        dialect_of(self.kind)
    }
}

/// Gives the dialect of the SQL of a source kind (7.19). The kinds `mongodb`, `kafka`, `prometheus` and `redis` have
/// none (7.27, 7.38, 7.50, 7.80).
pub fn dialect_of(kind: SourceKind) -> Option<Dialect> {
    match kind {
        SourceKind::ClickHouse => Some(Dialect::ClickHouse),
        SourceKind::Postgres => Some(Dialect::Postgres),
        SourceKind::MySql => Some(Dialect::MySql),
        SourceKind::MongoDb | SourceKind::Kafka | SourceKind::Prometheus | SourceKind::Redis => None,
    }
}

/// The blocks `mongodb`, in file order.
pub(super) fn mongo_blocks(config: &Config) -> &[MongoSourceConfig] {
    &config.mongo_sources
}

/// The blocks `kafka`, in file order.
pub(super) fn kafka_blocks(config: &Config) -> &[KafkaSourceConfig] {
    &config.kafka_sources
}

/// The blocks `prometheus`, in file order.
pub(super) fn prom_blocks(config: &Config) -> &[PromSourceConfig] {
    &config.prom_sources
}

/// The blocks `redis`, in file order.
pub(super) fn redis_blocks(config: &Config) -> &[RedisSourceConfig] {
    &config.redis_sources
}

/// The host and the port of a `kafka` block for the span of a query: the first broker of the block.
fn kafka_address(config: &KafkaSourceConfig) -> (&str, u16) {
    config.brokers.first().map_or(("", 0), |b| (b.host.as_str(), b.port))
}

/// The host and the port of a `mongodb` block for the span of a query: the first host of its URI.
fn mongo_address(uri: &MongoUri) -> (&str, u16) {
    uri.hosts.first().map_or(("", 0), |h| (h.host.as_str(), h.port))
}

/// The blocks `mysql`, in file order.
pub(super) fn mysql_blocks(config: &Config) -> &[MySqlSourceConfig] {
    &config.mysql_sources
}

/// The blocks `postgres`, in file order.
pub(super) fn postgres_blocks(config: &Config) -> &[PostgresSourceConfig] {
    &config.postgres_sources
}

/// Lists the blocks of each kind: the `clickhouse` blocks, then the `postgres` blocks, then the `mongodb` blocks, then
/// the `kafka` blocks, then the `prometheus` blocks, then the `mysql` blocks, then the `redis` blocks, each in the order
/// of the file.
pub fn blocks(config: &Config) -> Vec<SourceBlock<'_>> {
    let clickhouse = config.clickhouse.iter().map(|c| SourceBlock {
        id: &c.id,
        label: &c.label,
        kind: SourceKind::ClickHouse,
        host: &c.url.host,
        port: c.url.port,
        max_execution_time: c.limits.max_execution_time,
        max_result_rows: c.limits.max_result_rows,
        max_result_bytes: c.limits.max_result_bytes,
        max_query_size: c.max_query_size,
        queue_wait: c.limits.queue_wait,
        mongo: None,
        kafka: None,
        redis: None,
        adhoc_columns: c.adhoc_columns.as_deref(),
        scrape_interval_ms: 0,
    });
    let postgres = postgres_blocks(config).iter().map(|p| SourceBlock {
        id: p.id.as_str(),
        label: &p.label,
        kind: SourceKind::Postgres,
        host: &p.host,
        port: p.port,
        max_execution_time: p.limits.max_execution_time,
        max_result_rows: p.limits.max_result_rows,
        max_result_bytes: p.limits.max_result_bytes,
        max_query_size: p.max_query_size,
        queue_wait: p.limits.queue_wait,
        mongo: None,
        kafka: None,
        redis: None,
        adhoc_columns: None,
        scrape_interval_ms: 0,
    });
    let mongodb = mongo_blocks(config).iter().map(|m| {
        let (host, port) = mongo_address(&m.uri);
        SourceBlock {
            id: m.id.as_str(),
            label: &m.label,
            kind: SourceKind::MongoDb,
            host,
            port,
            max_execution_time: m.limits.max_execution_time,
            max_result_rows: m.limits.max_result_rows,
            max_result_bytes: m.limits.max_result_bytes,
            max_query_size: m.max_query_size,
            queue_wait: m.limits.queue_wait,
            mongo: Some(MongoLists { databases: &m.databases, collections: &m.collections }),
            kafka: None,
            redis: None,
            adhoc_columns: None,
            scrape_interval_ms: 0,
        }
    });
    let kafka = kafka_blocks(config).iter().map(|k| {
        let (host, port) = kafka_address(k);
        SourceBlock {
            id: k.id.as_str(),
            label: &k.label,
            kind: SourceKind::Kafka,
            host,
            port,
            max_execution_time: k.limits.max_execution_time,
            max_result_rows: k.limits.max_result_rows,
            max_result_bytes: k.limits.max_result_bytes,
            // A `kafka` block has no key `max_query_size`: the limits of 7.39 bound the query text.
            max_query_size: 0,
            queue_wait: k.limits.queue_wait,
            mongo: None,
            kafka: Some(KafkaLists { topics: &k.topics, groups: k.groups.as_deref() }),
            redis: None,
            adhoc_columns: None,
            scrape_interval_ms: 0,
        }
    });
    let prometheus = prom_blocks(config).iter().map(|p| SourceBlock {
        id: p.id.as_str(),
        label: &p.label,
        kind: SourceKind::Prometheus,
        host: &p.host,
        port: p.port,
        max_execution_time: p.limits.max_execution_time,
        max_result_rows: p.limits.max_result_rows,
        max_result_bytes: p.limits.max_result_bytes,
        max_query_size: p.max_query_size,
        mongo: None,
        kafka: None,
        redis: None,
        adhoc_columns: None,
        scrape_interval_ms: u64::try_from(p.scrape_interval.as_millis()).unwrap_or(u64::MAX),
        queue_wait: p.limits.queue_wait,
    });
    let mysql = mysql_blocks(config).iter().map(|m| SourceBlock {
        id: m.id.as_str(),
        label: &m.label,
        kind: SourceKind::MySql,
        host: &m.host,
        port: m.port,
        max_execution_time: m.limits.max_execution_time,
        max_result_rows: m.limits.max_result_rows,
        max_result_bytes: m.limits.max_result_bytes,
        max_query_size: m.max_query_size,
        mongo: None,
        kafka: None,
        redis: None,
        adhoc_columns: None,
        scrape_interval_ms: 0,
        queue_wait: m.limits.queue_wait,
    });
    let redis = redis_blocks(config).iter().map(|r| SourceBlock {
        id: r.id.as_str(),
        label: &r.label,
        kind: SourceKind::Redis,
        host: &r.host,
        port: r.port,
        max_execution_time: r.limits.max_execution_time,
        max_result_rows: r.limits.max_result_rows,
        max_result_bytes: r.limits.max_result_bytes,
        // A `redis` block has no key `max_query_size`: the limits of 7.81 bound the query text.
        max_query_size: 0,
        mongo: None,
        kafka: None,
        redis: Some(&r.key_lists),
        adhoc_columns: None,
        scrape_interval_ms: 0,
        queue_wait: r.limits.queue_wait,
    });
    clickhouse.chain(postgres).chain(mongodb).chain(kafka).chain(prometheus).chain(mysql).chain(redis).collect()
}

/// Finds one block by its id.
pub fn find<'a>(config: &'a Config, id: &str) -> Option<SourceBlock<'a>> {
    blocks(config).into_iter().find(|b| b.id == id)
}
