// SPDX-License-Identifier: MIT OR Apache-2.0
//! The data sources at start (14.12 steps 4 and 9): the construction from the configuration, the
//! probe tasks and the watchers of the state (8.11).

use super::lifecycle::StartError;
use super::source_blocks::{kafka_blocks, mongo_blocks, mysql_blocks, postgres_blocks, prom_blocks, redis_blocks};
use super::state::{AppState, StopStage};
use crate::config::{ClickHouseAuthConfig, ClickHouseConfig, Config};
use hune_core::ids::SourceId;
use hune_source::{
    AnySource, ClickHouseAuth, ClickHouseSource, ClickHouseSourceConfig, ClientIdentity, KafkaSource, MongoSource,
    MySqlSource, PostgresSource, PromSource, RedisSource, ResultMemoryBudget, SourceKind, SourceState, SourceTls,
};
use std::sync::Arc;
use std::time::Instant;

/// Maps the block of the configuration to the settings of the source.
pub fn source_config(c: &ClickHouseConfig) -> Result<ClickHouseSourceConfig, StartError> {
    let id = SourceId::parse(&c.id).map_err(|e| StartError::new("sources", format!("clickhouse \"{}\": {e}", c.id)))?;
    Ok(ClickHouseSourceConfig {
        id,
        label: c.label.clone(),
        https: c.url.https,
        host: c.url.host.clone(),
        port: c.url.port,
        user: c.user.clone(),
        auth: match &c.auth {
            ClickHouseAuthConfig::Password(password) => ClickHouseAuth::Password(password.expose().to_owned()),
            ClickHouseAuthConfig::UserOnly => ClickHouseAuth::UserOnly,
            ClickHouseAuthConfig::ClientCertificate { cert_pem, key, .. } => {
                ClickHouseAuth::ClientCertificate(ClientIdentity {
                    cert_pem: cert_pem.clone(),
                    key_pem: key.expose().as_bytes().to_vec(),
                })
            }
        },
        database: c.database.clone(),
        tls: c.tls.as_ref().map(|t| SourceTls { ca_pem: t.ca_pem.clone(), server_name: t.server_name.clone() }),
        connect_timeout: c.connect_timeout,
        max_execution_time: c.max_execution_time,
        max_result_rows: c.max_result_rows,
        max_result_bytes: c.max_result_bytes,
        max_query_size: c.max_query_size,
        max_concurrent: c.max_concurrent,
        queue_wait: c.queue_wait,
        max_concurrent_per_subject: c.max_concurrent_per_subject,
    })
}

/// Builds one source for each `clickhouse` block, then one for each `postgres` block, then one for
/// each `mongodb` block, then one for each `kafka` block, then one for each `prometheus` block, then one for each
/// `mysql` block, then one for each `redis` block, with one shared memory
/// budget. It sends nothing on the network (14.12 step 4). The order is the order of the file in each kind. The budget
/// `server.max_result_memory_bytes` goes back with the sources: the handler of a lookup holds bytes in the same budget
/// (7.93, 7.96).
///
/// A build with the cargo feature `mongo-driver` (the default) gives each `mongodb` source the
/// client of the driver module (8b.2). A build without it gives a source with no client, which stays
/// `misconfigured` with the fixed text of the source. The configuration refuses such a block at stage 2
/// before this call, so that case is only a guard. A unit-test build can give a fake client for an id
/// with `test_connectors::put`, and has no driver for another id, so that no unit test opens a
/// connection.
///
/// A `kafka` source has the wire client of Hune in every build (8c.2): the cargo feature `kafka-codecs` only
/// adds the decompressors. The same test rule holds: a unit test that gives no fake connector for an id
/// builds a source that never connects, because the first probe runs only when a test asks for it.
///
/// A `mysql` source has the wire client of Hune in every build (8e.17). A unit test points the block at the fake
/// server of `hune-source` (`FakeMySql`) by its `host` and `port`, so no test needs a hook here.
/// A `redis` source has the RESP client of Hune in every build (8f.1). The client makes its first connection at the
/// first probe or at the first query. A unit-test build can give a fake client for an id with
/// `test_connectors::put_redis`.
pub fn build_sources(config: &Config) -> Result<(Vec<AnySource>, ResultMemoryBudget), StartError> {
    let budget = ResultMemoryBudget::new(config.server.max_result_memory_bytes);
    let postgres = postgres_blocks(config);
    let mongo = mongo_blocks(config);
    let kafka = kafka_blocks(config);
    let prometheus = prom_blocks(config);
    let mysql = mysql_blocks(config);
    let redis = redis_blocks(config);
    let mut out = Vec::with_capacity(
        config.clickhouse.len()
            + postgres.len()
            + mongo.len()
            + kafka.len()
            + prometheus.len()
            + mysql.len()
            + redis.len(),
    );
    for block in &config.clickhouse {
        let cfg = source_config(block)?;
        let source = ClickHouseSource::new(cfg, budget.clone())
            .map_err(|e| StartError::new("sources", format!("clickhouse \"{}\": {e}", block.id)))?;
        out.push(AnySource::ClickHouse(source));
    }
    for cfg in postgres {
        let id = cfg.id.as_str().to_owned();
        let source = PostgresSource::new(cfg.clone(), budget.clone())
            .map_err(|e| StartError::new("sources", format!("postgres \"{id}\": {e}")))?;
        out.push(AnySource::Postgres(source));
    }
    for cfg in mongo {
        let id = cfg.id.as_str().to_owned();
        let source =
            mongo_source(cfg, &budget).map_err(|e| StartError::new("sources", format!("mongodb \"{id}\": {e}")))?;
        out.push(AnySource::Mongo(source));
    }
    for cfg in kafka {
        let id = cfg.id.as_str().to_owned();
        let source =
            kafka_source(cfg, &budget).map_err(|e| StartError::new("sources", format!("kafka \"{id}\": {e}")))?;
        out.push(AnySource::Kafka(source));
    }
    for cfg in prometheus {
        let id = cfg.id.as_str().to_owned();
        let source =
            prom_source(cfg, &budget).map_err(|e| StartError::new("sources", format!("prometheus \"{id}\": {e}")))?;
        out.push(AnySource::Prometheus(source));
    }
    for cfg in mysql {
        let id = cfg.id.as_str().to_owned();
        let source = MySqlSource::new(cfg.clone(), budget.clone())
            .map_err(|e| StartError::new("sources", format!("mysql \"{id}\": {e}")))?;
        out.push(AnySource::MySql(source));
    }
    for cfg in redis {
        let id = cfg.id.as_str().to_owned();
        let source =
            redis_source(cfg, &budget).map_err(|e| StartError::new("sources", format!("redis \"{id}\": {e}")))?;
        out.push(AnySource::Redis(source));
    }
    Ok((out, budget))
}

/// Builds the source of one `prometheus` block with the real client. It opens no connection (14.12 step 4). A unit-test
/// build can give a fake client for an id.
fn prom_source(
    cfg: &hune_source::PromSourceConfig,
    budget: &ResultMemoryBudget,
) -> Result<PromSource, hune_source::SourceSetupError> {
    #[cfg(test)]
    if let Some(fake) = test_connectors::take_prom(cfg.id.as_str()) {
        return PromSource::with_fake(cfg.clone(), budget.clone(), fake);
    }
    PromSource::new(cfg.clone(), budget.clone())
}

/// Builds the source of one `redis` block. A unit-test build can give a fake client for an id.
fn redis_source(
    cfg: &hune_source::RedisSourceConfig,
    budget: &ResultMemoryBudget,
) -> Result<RedisSource, hune_source::SourceSetupError> {
    #[cfg(test)]
    if let Some(client) = test_connectors::take_redis(cfg.id.as_str()) {
        return RedisSource::with_client(cfg.clone(), budget.clone(), client);
    }
    RedisSource::new(cfg.clone(), budget.clone())
}

/// Builds the source of one `kafka` block. A unit-test build can give a fake client for an id.
fn kafka_source(
    cfg: &hune_source::KafkaSourceConfig,
    budget: &ResultMemoryBudget,
) -> Result<KafkaSource, hune_source::SourceSetupError> {
    #[cfg(test)]
    if let Some(connector) = test_connectors::take_kafka(cfg.id.as_str()) {
        return KafkaSource::with_connector(cfg.clone(), budget.clone(), connector);
    }
    KafkaSource::new(cfg.clone(), budget.clone())
}

/// Builds the source of one `mongodb` block. A build with no driver gives a source with no client.
#[cfg_attr(all(feature = "mongo-driver", not(test)), allow(clippy::unnecessary_wraps))]
fn mongo_source(
    cfg: &hune_source::MongoSourceConfig,
    budget: &ResultMemoryBudget,
) -> Result<MongoSource, hune_source::SourceSetupError> {
    #[cfg(test)]
    if let Some(connector) = test_connectors::take(cfg.id.as_str()) {
        return MongoSource::with_connector(cfg.clone(), budget.clone(), connector);
    }
    #[cfg(all(feature = "mongo-driver", not(test)))]
    {
        MongoSource::with_driver::<hune_source::MongoDriver>(cfg.clone(), budget.clone())
    }
    #[cfg(not(all(feature = "mongo-driver", not(test))))]
    {
        MongoSource::new(cfg.clone(), budget.clone())
    }
}

/// The fake clients of the tests. A test puts the connector of an id before it starts the server.
#[cfg(test)]
pub(crate) mod test_connectors {
    use hune_source::redis::FakeRedis;
    use hune_source::{FakeProm, KafkaConnector, MongoConnector};
    use std::collections::HashMap;
    use std::sync::Mutex;

    static CONNECTORS: Mutex<Option<HashMap<String, MongoConnector>>> = Mutex::new(None);
    static KAFKA_CONNECTORS: Mutex<Option<HashMap<String, KafkaConnector>>> = Mutex::new(None);
    static PROM_FAKES: Mutex<Option<HashMap<String, FakeProm>>> = Mutex::new(None);
    static REDIS_CLIENTS: Mutex<Option<HashMap<String, FakeRedis>>> = Mutex::new(None);

    /// Keeps the connector for the next source with this id. Use an id that no other test uses.
    pub(crate) fn put(id: &str, connector: MongoConnector) {
        CONNECTORS.lock().unwrap().get_or_insert_with(HashMap::new).insert(id.to_owned(), connector);
    }

    pub(super) fn take(id: &str) -> Option<MongoConnector> {
        CONNECTORS.lock().unwrap().as_mut()?.remove(id)
    }

    /// Keeps the connector of a `kafka` source for the next source with this id. Use an id that no other test uses.
    pub(crate) fn put_kafka(id: &str, connector: KafkaConnector) {
        KAFKA_CONNECTORS.lock().unwrap().get_or_insert_with(HashMap::new).insert(id.to_owned(), connector);
    }

    pub(super) fn take_kafka(id: &str) -> Option<KafkaConnector> {
        KAFKA_CONNECTORS.lock().unwrap().as_mut()?.remove(id)
    }

    /// Keeps the fake client of a `prometheus` source for the next source with this id. Use an id that no other test uses.
    pub(crate) fn put_prom(id: &str, fake: FakeProm) {
        PROM_FAKES.lock().unwrap().get_or_insert_with(HashMap::new).insert(id.to_owned(), fake);
    }

    pub(super) fn take_prom(id: &str) -> Option<FakeProm> {
        PROM_FAKES.lock().unwrap().as_mut()?.remove(id)
    }

    /// Keeps the fake client of a `redis` source for the next source with this id. Use an id that no other test uses.
    pub(crate) fn put_redis(id: &str, client: FakeRedis) {
        REDIS_CLIENTS.lock().unwrap().get_or_insert_with(HashMap::new).insert(id.to_owned(), client);
    }

    pub(super) fn take_redis(id: &str) -> Option<FakeRedis> {
        REDIS_CLIENTS.lock().unwrap().as_mut()?.remove(id)
    }
}

/// Starts, for each source, the task that probes it and the task that watches its state
/// (14.12 step 9). The first probe runs at once and does not delay the readiness.
pub fn spawn_source_tasks(state: &Arc<AppState>) {
    for source in &state.sources {
        spawn_watcher(state.clone(), source.clone());
        if state.timing.probe_sources {
            spawn_prober(state.clone(), source.clone());
        }
    }
}

fn spawn_prober(state: Arc<AppState>, source: AnySource) {
    let mut stop = state.stop_signal();
    tokio::spawn(async move {
        let mut warned_version: Option<String> = None;
        loop {
            let probe = source.probe().await;
            // A PostgreSQL, MongoDB, Kafka, MySQL or Redis source queues its advice changes and its unsupported
            // versions (8a.12, 8a.14, 8b.12, 8c.13, 8e.13, 8f.13). One log line for each. They hold the names of the
            // check and no SQL text. A MySQL source has no unsupported version: the check M0 refuses such a version
            // (8e.15). A Redis source queues no unsupported version: its check R0 refuses an old server (8f.13).
            for change in source.take_advice_changes() {
                state.logger.source_advice(source.id().as_str(), change.check, &change.names);
            }
            for version in source.take_version_unsupported() {
                state.logger.source_version_unsupported(source.id().as_str(), source.kind().as_str(), &version);
            }
            // A PostgreSQL or MongoDB source reports its version by `take_version_unsupported` above: a
            // second line from `Probe` would repeat it.
            let own_version = if source.kind() == SourceKind::ClickHouse { probe.version_supported } else { None };
            match (&probe.version, own_version) {
                (Some(v), Some(false)) if warned_version.as_deref() != Some(v.as_str()) => {
                    state.logger.source_version_unsupported(source.id().as_str(), source.kind().as_str(), v);
                    warned_version = Some(v.clone());
                }
                (_, Some(true)) => warned_version = None,
                _ => {}
            }
            tokio::select! {
                () = tokio::time::sleep(state.timing.probe_interval) => {}
                _ = stop.changed() => {
                    if *stop.borrow() != StopStage::Running { return; }
                }
            }
        }
    });
}

/// Follows the state of a source: the health, the metric and one log line for each change.
fn spawn_watcher(state: Arc<AppState>, source: AnySource) {
    let mut stop = state.stop_signal();
    let mut rx = source.watch_state();
    let id = source.id().as_str().to_owned();
    let kind = source.kind().as_str();
    let mut last = *rx.borrow();
    state.health.set_source(&id, last.as_str());
    state.metrics.source_up(&id, last == SourceState::Up);
    tokio::spawn(async move {
        let mut down_since: Option<Instant> = None;
        loop {
            tokio::select! {
                changed = rx.changed() => {
                    if changed.is_err() { return; }
                }
                _ = stop.changed() => {
                    if *stop.borrow() != StopStage::Running { return; }
                    continue;
                }
            }
            let now = *rx.borrow_and_update();
            if now == last {
                continue;
            }
            let detail = source.last_probe().filter(|p| p.state == now).and_then(|p| p.detail);
            match now {
                SourceState::Up => {
                    let down = down_since.take().map_or(0, |t| t.elapsed().as_secs());
                    state.logger.source_up(&id, kind, down);
                }
                SourceState::Down => {
                    down_since.get_or_insert_with(Instant::now);
                    let why = detail.unwrap_or_else(|| "a query could not reach the source".to_owned());
                    state.logger.source_down(&id, kind, &why);
                }
                SourceState::Misconfigured => {
                    down_since.get_or_insert_with(Instant::now);
                    let why = detail.unwrap_or_else(|| "the account or the certificate breaks the contract".to_owned());
                    state.logger.source_misconfigured(&id, kind, &why, None);
                }
                SourceState::Unknown => {}
            }
            state.health.set_source(&id, now.as_str());
            state.metrics.source_up(&id, now == SourceState::Up);
            last = now;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::tests::harness::test_config;

    #[test]
    fn maps_the_block_and_hides_the_password_in_debug() {
        let dir = tempfile::tempdir().unwrap();
        let config = test_config(dir.path());
        let cfg = source_config(&config.clickhouse[0]).unwrap();
        assert_eq!(cfg.id.as_str(), "prod");
        assert_eq!((cfg.host.as_str(), cfg.port, cfg.https), ("127.0.0.1", 8123, false));
        assert_eq!(cfg.auth, ClickHouseAuth::Password("secret-password".to_owned()));
        assert!(!format!("{cfg:?}").contains("secret-password"));
        let (sources, budget) = build_sources(&config).unwrap();
        assert_eq!(sources.len(), 1);
        assert_eq!((budget.total(), budget.in_use()), (config.server.max_result_memory_bytes, 0));
        assert_eq!(sources[0].state(), SourceState::Unknown);
    }

    #[test]
    fn maps_the_client_certificate_with_no_password_and_hides_the_key_in_debug() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = test_config(dir.path());
        config.clickhouse[0].auth = ClickHouseAuthConfig::ClientCertificate {
            cert_file: "/run/secrets/clickhouse-client/tls.crt".into(),
            cert_pem: b"cert-bytes".to_vec(),
            key: crate::config::Secret::new("key-text-marker".to_owned()),
        };
        let cfg = source_config(&config.clickhouse[0]).unwrap();
        assert_eq!(
            cfg.auth,
            ClickHouseAuth::ClientCertificate(ClientIdentity {
                cert_pem: b"cert-bytes".to_vec(),
                key_pem: b"key-text-marker".to_vec(),
            })
        );
        assert!(!format!("{cfg:?}").contains("key-text-marker"));
        assert!(!format!("{cfg:?}").contains("secret-password"));
    }

    /// A block `mysql "<id>"` as the configuration gives it, with no TLS on the loopback address.
    fn mysql_block(id: &str) -> hune_source::MySqlSourceConfig {
        hune_source::MySqlSourceConfig {
            id: SourceId::parse(id).unwrap(),
            label: "Shop".to_owned(),
            host: "127.0.0.1".to_owned(),
            port: 3306,
            database: "shop".to_owned(),
            user: "hune_ro".to_owned(),
            password: "secret-password".to_owned(),
            auth_plugin: hune_source::MySqlAuthPlugin::MysqlNativePassword,
            tls_mode: hune_source::MySqlTlsMode::Disable,
            tls_ca_pem: None,
            connect_timeout: std::time::Duration::from_secs(5),
            max_execution_time: std::time::Duration::from_secs(60),
            max_result_rows: 100_000,
            max_result_bytes: 33_554_432,
            max_query_size: 1_048_576,
            max_concurrent: 16,
            queue_wait: std::time::Duration::from_secs(5),
            max_concurrent_per_subject: None,
        }
    }

    #[test]
    fn each_mysql_block_gives_a_mysql_source_after_the_other_kinds_in_file_order() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = test_config(dir.path());
        config.mysql_sources.push(mysql_block("shop"));
        config.mysql_sources.push(mysql_block("other"));
        let (sources, _budget) = build_sources(&config).unwrap();
        let got: Vec<(&str, SourceKind, SourceState)> =
            sources.iter().map(|s| (s.id().as_str(), s.kind(), s.state())).collect();
        assert_eq!(
            got,
            [
                ("prod", SourceKind::ClickHouse, SourceState::Unknown),
                ("shop", SourceKind::MySql, SourceState::Unknown),
                ("other", SourceKind::MySql, SourceState::Unknown),
            ]
        );
        assert_eq!(sources[1].label(), "Shop");
        // The build sends nothing on the network: no probe ran.
        assert!(sources[1].last_probe().is_none());
    }

    #[test]
    fn a_mysql_block_that_the_source_refuses_stops_the_start_with_its_id_and_no_secret() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = test_config(dir.path());
        let mut block = mysql_block("shop");
        // `verify-full` with no CA file: the configuration refuses it first (C70), so this is only a guard.
        block.tls_mode = hune_source::MySqlTlsMode::VerifyFull;
        config.mysql_sources.push(block);
        let e = build_sources(&config).map(|_| ()).unwrap_err();
        assert_eq!(e.step, "sources");
        assert!(e.error.starts_with("mysql \"shop\": "), "{}", e.error);
        assert!(!e.error.contains("secret-password"), "{}", e.error);
    }
}
