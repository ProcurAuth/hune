// SPDX-License-Identifier: MIT OR Apache-2.0
//! Build the typed `Config` from the checked keys (13.2, rule 4: typed once).

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use hclconf::{Checked, ConfigError, ResolvedKey, Secret, Value};
use hune_core::ids::SourceId;
use hune_core::limits::{MAX_REPEAT_PER_DASHBOARD, MAX_REPEAT_PER_PANEL, MAX_REPEAT_PER_SECTION};
use hune_core::mongo::ReadPreference;
use hune_core::redis::{KeyLists, KeyPattern, PatternUse};
use hune_source::{
    KafkaBroker, KafkaIsolation, KafkaSaslMechanism, KafkaSourceConfig, KafkaTlsMode, MongoHost, MongoSourceConfig,
    MongoTlsMode, MongoTopology, MySqlAuthPlugin, MySqlSourceConfig, MySqlTlsMode, PostgresSourceConfig,
    PostgresSslMode, PromAuth, PromFlagsCheck, PromHeader, PromSourceConfig, RedisAccountCheck, RedisSourceConfig,
    RedisTlsMode, SourceTls,
};

use super::stage2::Stage2;
use super::url::parse_http_url;
use super::*;

/// Reads the keys of one scope: the top, or one `clickhouse`, `postgres`, `mongodb`, `kafka`, `prometheus`, `mysql` or
/// `redis` block.
struct Reader<'a> {
    checked: &'a Checked,
    label: Option<&'a str>,
    /// True for a partial read mode: a value that was not read gets a placeholder.
    partial: bool,
}

fn quote(text: &str) -> String {
    hclconf::value::json_string(text)
}

fn internal(path: &str, what: &str) -> ConfigError {
    ConfigError::new(path, format!("internal error: {what}"), None)
}

impl Reader<'_> {
    fn opt(&self, path: &str) -> Option<&ResolvedKey> {
        match self.label {
            Some(label) => self.checked.get_in(label, path),
            None => self.checked.get(path),
        }
    }

    fn key(&self, path: &str) -> Result<&ResolvedKey, ConfigError> {
        self.opt(path).ok_or_else(|| internal(path, "a checked key is absent"))
    }

    fn text(&self, path: &str) -> Result<String, ConfigError> {
        match &self.key(path)?.value {
            Value::Str(s) => Ok(s.clone()),
            // The placeholder of a value that the read mode did not read (13.18).
            Value::NotRead => Ok(String::new()),
            _ => Err(internal(path, "a text was expected")),
        }
    }

    fn opt_text(&self, path: &str) -> Result<Option<String>, ConfigError> {
        self.opt(path).map(|_| self.text(path)).transpose()
    }

    fn int(&self, path: &str) -> Result<u64, ConfigError> {
        match self.key(path)?.value {
            Value::Int(n) => Ok(n),
            _ => Err(internal(path, "an integer was expected")),
        }
    }

    fn int32(&self, path: &str) -> Result<u32, ConfigError> {
        u32::try_from(self.int(path)?).map_err(|_| internal(path, "an integer of 32 bits was expected"))
    }

    fn int16(&self, path: &str) -> Result<u16, ConfigError> {
        u16::try_from(self.int(path)?).map_err(|_| internal(path, "an integer of 16 bits was expected"))
    }

    fn boolean(&self, path: &str) -> Result<bool, ConfigError> {
        match self.key(path)?.value {
            Value::Bool(b) => Ok(b),
            _ => Err(internal(path, "a boolean was expected")),
        }
    }

    /// A boolean key that can be absent: `None` when the file does not set it.
    fn opt_int32(&self, path: &str) -> Result<Option<u32>, ConfigError> {
        self.opt(path).map(|_| self.int32(path)).transpose()
    }

    fn opt_boolean(&self, path: &str) -> Result<Option<bool>, ConfigError> {
        self.opt(path).map(|_| self.boolean(path)).transpose()
    }

    fn duration(&self, path: &str) -> Result<Duration, ConfigError> {
        match self.key(path)?.value {
            Value::DurationMs(ms) => Ok(Duration::from_millis(ms)),
            _ => Err(internal(path, "a duration was expected")),
        }
    }

    fn secret(&self, path: &str) -> Result<Secret, ConfigError> {
        Ok(Secret::new(self.text(path)?))
    }

    /// The items of a list of texts. A value that the read mode did not read is an empty list.
    fn text_list(&self, path: &str) -> Result<Vec<String>, ConfigError> {
        match &self.key(path)?.value {
            Value::List(items) => items
                .iter()
                .map(|item| match item {
                    Value::Str(s) => Ok(s.clone()),
                    _ => Err(internal(path, "a list of texts was expected")),
                })
                .collect(),
            Value::NotRead => Ok(Vec::new()),
            _ => Err(internal(path, "a list of texts was expected")),
        }
    }

    fn socket(&self, path: &str) -> Result<SocketAddr, ConfigError> {
        self.text(path)?.parse().map_err(|_| internal(path, "a socket address was expected"))
    }

    fn path(&self, path: &str) -> Result<PathBuf, ConfigError> {
        Ok(PathBuf::from(self.text(path)?))
    }

    /// The CA bytes that stage 2 read for a key. A partial read mode may skip the read:
    /// the result is then `None`.
    fn ca_pem(&self, path: &str, stage: &Stage2) -> Result<Option<Vec<u8>>, ConfigError> {
        let key = self.key(path)?;
        match stage.ca.get(&key.display) {
            Some(bytes) => Ok(Some(bytes.clone())),
            None if self.partial => Ok(None),
            None => Err(internal(path, "the CA file was not read")),
        }
    }

    fn tls(&self, block: &str, stage: &Stage2) -> Result<Option<TlsConfig>, ConfigError> {
        let present = match self.label {
            Some(label) => self.checked.block_in(label, block).is_some(),
            None => self.checked.has_block(block),
        };
        if !present {
            return Ok(None);
        }
        Ok(Some(TlsConfig {
            ca_file: self.path(&format!("{block}.ca_file"))?,
            ca_pem: self.ca_pem(&format!("{block}.ca_file"), stage)?.unwrap_or_default(),
            server_name: self.text(&format!("{block}.server_name"))?,
        }))
    }
}

fn http_url(r: &Reader<'_>, path: &str) -> Result<HttpUrl, ConfigError> {
    let text = r.text(path)?;
    parse_http_url(&text, false).map(|(u, _)| u).ok_or_else(|| internal(path, "a checked URL does not parse"))
}

/// A default of a repeat key as the type of the field. The constants are below 2^32.
fn repeat_default(limit: usize) -> u32 {
    u32::try_from(limit).unwrap_or(u32::MAX)
}

/// Build the typed configuration. The input has passed stages 1 to 3. With `partial`, a value
/// that the read mode did not read gets a placeholder (see `Config`).
pub fn build(checked: &Checked, stage: &Stage2, partial: bool) -> Result<Config, Vec<ConfigError>> {
    build_inner(checked, stage, partial).map_err(|e| vec![e])
}

fn build_inner(checked: &Checked, stage: &Stage2, partial: bool) -> Result<Config, ConfigError> {
    let r = Reader { checked, label: None, partial };

    let server = ServerConfig {
        listen: r.socket("server.listen")?,
        ops_listen: r.socket("server.ops_listen")?,
        base_path: r.text("server.base_path")?,
        history: r.boolean("server.history")?,
        export: r.boolean("server.export")?,
        query_inspect: r.opt_boolean("server.query_inspect")?.unwrap_or(false),
        repeat_max_per_panel: r
            .opt_int32("server.repeat_max_per_panel")?
            .unwrap_or(repeat_default(MAX_REPEAT_PER_PANEL)),
        repeat_max_per_section: r
            .opt_int32("server.repeat_max_per_section")?
            .unwrap_or(repeat_default(MAX_REPEAT_PER_SECTION)),
        repeat_max_per_dashboard: r
            .opt_int32("server.repeat_max_per_dashboard")?
            .unwrap_or(repeat_default(MAX_REPEAT_PER_DASHBOARD)),
        compress_static: r.opt_boolean("server.compress_static")?.unwrap_or(true),
        transform_max_cells: r
            .opt_int32("server.transform_max_cells")?
            .unwrap_or(super::keys::TRANSFORM_MAX_CELLS_DEFAULT),
        list_filters_min_dashboards: r
            .opt_int32("server.list_filters_min_dashboards")?
            .unwrap_or(super::keys::LIST_FILTERS_MIN_DEFAULT),
        lookup_max_keys: r.opt_int32("server.lookup_max_keys")?.unwrap_or(super::keys::LOOKUP_MAX_KEYS_DEFAULT),
        max_connections: r.int32("server.max_connections")?,
        idle_timeout: r.duration("server.idle_timeout")?,
        shutdown_grace: r.duration("server.shutdown_grace")?,
        max_request_bytes: r.int("server.max_request_bytes")?,
        max_result_memory_bytes: r.int("server.max_result_memory_bytes")?,
    };

    let level = match r.text("log.level")?.as_str() {
        "error" => LogLevel::Error,
        "warn" => LogLevel::Warn,
        "info" => LogLevel::Info,
        "debug" => LogLevel::Debug,
        _ => return Err(internal("log.level", "a log level was expected")),
    };

    let telemetry = if r.boolean("telemetry.enabled")? {
        TelemetryConfig::Enabled(TelemetryEnabled {
            otlp_endpoint: r.text("telemetry.otlp_endpoint")?,
            ca_file: r.opt("telemetry.ca_file").map(|_| r.path("telemetry.ca_file")).transpose()?,
            ca_pem: r.opt("telemetry.ca_file").map(|_| r.ca_pem("telemetry.ca_file", stage)).transpose()?.flatten(),
            service_name: r.text("telemetry.service_name")?,
            export_interval: r.duration("telemetry.export_interval")?,
        })
    } else {
        TelemetryConfig::Disabled
    };

    let mut volumes = Vec::new();
    for label in checked.labels("storage.volume") {
        let v = Reader { checked, label: Some(label), partial };
        volumes.push(VolumeConfig {
            id: label.to_string(),
            title: v.opt_text("storage.volume.title")?,
            primary: v.opt_boolean("storage.volume.primary")?.unwrap_or(false),
            path: v.path("storage.volume.path")?,
            rescan_interval: v.duration("storage.volume.rescan_interval")?,
            history_keep: v.opt_int32("storage.volume.history_keep")?,
        });
    }
    let postgres = if checked.has_block("storage.postgres") {
        Some(PostgresConfig {
            title: r.opt_text("storage.postgres.title")?,
            primary: r.opt_boolean("storage.postgres.primary")?.unwrap_or(false),
            poll_interval: r.duration("storage.postgres.poll_interval")?,
            history_keep: r.opt_int32("storage.postgres.history_keep")?,
            connection: postgres_connection(&r, "storage.postgres", stage)?,
        })
    } else {
        None
    };
    let storage = StorageConfig { read_only: r.opt_boolean("storage.read_only")?.unwrap_or(false), volumes, postgres };

    let authzen = r.text("access.mode")? == "authzen";
    let access = if authzen {
        let pdp_url = r.text("access.pdp.url")?;
        AccessConfig::Authzen(AuthzenConfig {
            identity: IdentityConfig {
                header: r.text("access.identity.header")?,
                issuer: r.text("access.identity.issuer")?,
                audience: r.text("access.identity.audience")?,
                public_keys: r.text("access.identity.public_keys")?,
                max_age: r.duration("access.identity.max_age")?,
                clock_skew: r.duration("access.identity.clock_skew")?,
            },
            pdp: PdpConfig {
                url: pdp_url,
                token: r.secret("access.pdp.token")?,
                plain_http: r.boolean("access.pdp.plain_http")?,
                ca_file: r.opt("access.pdp.ca_file").map(|_| r.path("access.pdp.ca_file")).transpose()?,
                ca_pem: r
                    .opt("access.pdp.ca_file")
                    .map(|_| r.ca_pem("access.pdp.ca_file", stage))
                    .transpose()?
                    .flatten(),
                timeout: r.duration("access.pdp.timeout")?,
                cache_ttl: r.duration("access.pdp.cache_ttl")?,
                max_connections: r.int32("access.pdp.max_connections")?,
            },
        })
    } else {
        AccessConfig::Open
    };

    let mut clickhouse = Vec::new();
    for label in checked.labels("clickhouse") {
        let c = Reader { checked, label: Some(label), partial };
        clickhouse.push(ClickHouseConfig {
            id: label.to_string(),
            label: c.text("clickhouse.label")?,
            url: http_url(&c, "clickhouse.url")?,
            user: c.text("clickhouse.user")?,
            auth: match c.text("clickhouse.auth")?.as_str() {
                "password" => ClickHouseAuthConfig::Password(c.secret("clickhouse.password")?),
                "client_certificate" => ClickHouseAuthConfig::ClientCertificate {
                    cert_file: c.path("clickhouse.client_cert_file")?,
                    cert_pem: c.ca_pem("clickhouse.client_cert_file", stage)?.unwrap_or_default(),
                    key: c.secret("clickhouse.client_key")?,
                },
                _ => return Err(internal("clickhouse.auth", "a checked value is not a login method")),
            },
            database: c.text("clickhouse.database")?,
            tls: c.tls("clickhouse.tls", stage)?,
            connect_timeout: c.duration("clickhouse.connect_timeout")?,
            max_execution_time: c.duration("clickhouse.max_execution_time")?,
            max_result_rows: c.int("clickhouse.max_result_rows")?,
            max_result_bytes: c.int("clickhouse.max_result_bytes")?,
            max_query_size: c.int("clickhouse.max_query_size")?,
            max_concurrent: c.int32("clickhouse.max_concurrent")?,
            queue_wait: c.duration("clickhouse.queue_wait")?,
            max_concurrent_per_subject: c
                .opt("clickhouse.max_concurrent_per_subject")
                .map(|_| c.int32("clickhouse.max_concurrent_per_subject"))
                .transpose()?,
            adhoc_columns: c
                .opt("clickhouse.adhoc_columns")
                .map(|_| c.text_list("clickhouse.adhoc_columns"))
                .transpose()?,
        });
    }

    let mut postgres_sources = Vec::new();
    for label in checked.labels("postgres") {
        let p = Reader { checked, label: Some(label), partial };
        let id = match SourceId::parse(label) {
            Ok(id) => id,
            // A partial read mode does not check the labels (13.18), and the server never starts from it.
            Err(_) if partial => continue,
            Err(_) => {
                return Err(internal(&format!("postgres {}", quote(label)), "a checked label is not a source id"));
            }
        };
        let sslmode = match p.text("postgres.sslmode")?.as_str() {
            "verify-full" => PostgresSslMode::VerifyFull,
            "disable" => PostgresSslMode::Disable,
            _ => return Err(internal("postgres.sslmode", "an sslmode was expected")),
        };
        let search_path = p.text("postgres.search_path")?.split(',').map(str::to_owned).collect();
        postgres_sources.push(PostgresSourceConfig {
            id,
            label: p.text("postgres.label")?,
            host: p.text("postgres.host")?,
            port: p.int16("postgres.port")?,
            database: p.text("postgres.database")?,
            user: p.text("postgres.user")?,
            password: p.secret("postgres.password")?.expose().to_owned(),
            search_path,
            sslmode,
            tls: p.tls("postgres.tls", stage)?.map(|t| SourceTls { ca_pem: t.ca_pem, server_name: t.server_name }),
            connect_timeout: p.duration("postgres.connect_timeout")?,
            max_execution_time: p.duration("postgres.max_execution_time")?,
            max_result_rows: p.int("postgres.max_result_rows")?,
            max_result_bytes: p.int("postgres.max_result_bytes")?,
            max_query_size: p.int("postgres.max_query_size")?,
            max_concurrent: p.int32("postgres.max_concurrent")?,
            queue_wait: p.duration("postgres.queue_wait")?,
            max_concurrent_per_subject: p
                .opt("postgres.max_concurrent_per_subject")
                .map(|_| p.int32("postgres.max_concurrent_per_subject"))
                .transpose()?,
        });
    }

    let mut mongo_sources = Vec::new();
    for label in checked.labels("mongodb") {
        let m = Reader { checked, label: Some(label), partial };
        let shown = format!("mongodb {}", quote(label));
        let id = match SourceId::parse(label) {
            Ok(id) => id,
            // A partial read mode does not check the labels (13.18), and the server never starts from it.
            Err(_) if partial => continue,
            Err(_) => return Err(internal(&shown, "a checked label is not a source id")),
        };
        let topology = match m.text("mongodb.topology")?.as_str() {
            "direct" => MongoTopology::Direct { host: m.text("mongodb.host")?, port: m.int16("mongodb.port")? },
            "replica_set" => {
                let mut hosts = Vec::new();
                for item in m.text_list("mongodb.hosts")? {
                    match stage2::parse_host_port(&item) {
                        Some((host, port)) => hosts.push(MongoHost { host, port }),
                        // A partial read mode does not check the items of a list (13.18).
                        None if partial => {}
                        None => return Err(internal("mongodb.hosts", "a checked item is not host:port")),
                    }
                }
                MongoTopology::ReplicaSet { hosts, replica_set: m.text("mongodb.replica_set")? }
            }
            _ => return Err(internal("mongodb.topology", "a topology was expected")),
        };
        let read_preference = match m.text("mongodb.read_preference")?.as_str() {
            "primary" => ReadPreference::Primary,
            "primaryPreferred" => ReadPreference::PrimaryPreferred,
            "secondary" => ReadPreference::Secondary,
            "secondaryPreferred" => ReadPreference::SecondaryPreferred,
            "nearest" => ReadPreference::Nearest,
            _ => return Err(internal("mongodb.read_preference", "a read preference was expected")),
        };
        let tls_mode = match m.text("mongodb.tls_mode")?.as_str() {
            "verify-full" => MongoTlsMode::VerifyFull,
            "disable" => MongoTlsMode::Disable,
            _ => return Err(internal("mongodb.tls_mode", "a tls mode was expected")),
        };
        // The key table has no `tls.server_name` for this kind: the certificate must hold the host
        // name of each address (8b.4), so the name of `SourceTls` stays empty.
        let tls = match m.checked.block_in(label, "mongodb.tls") {
            Some(_) => Some(SourceTls {
                ca_pem: m.ca_pem("mongodb.tls.ca_file", stage)?.unwrap_or_default(),
                server_name: String::new(),
            }),
            None => None,
        };
        // The driver reads the trust roots from a file only (8b.4), so it needs the path as well.
        let tls_ca_file = match tls {
            Some(_) => Some(m.path("mongodb.tls.ca_file")?),
            None => None,
        };
        mongo_sources.push(MongoSourceConfig {
            id,
            label: m.text("mongodb.label")?,
            topology,
            user: m.text("mongodb.user")?,
            password: m.secret("mongodb.password")?.expose().to_owned(),
            auth_database: m.text("mongodb.auth_database")?,
            databases: m.text_list("mongodb.databases")?,
            collections: m.text_list("mongodb.collections")?,
            read_preference,
            tls_mode,
            tls,
            tls_ca_file,
            connect_timeout: m.duration("mongodb.connect_timeout")?,
            max_execution_time: m.duration("mongodb.max_execution_time")?,
            max_result_rows: m.int("mongodb.max_result_rows")?,
            max_result_bytes: m.int("mongodb.max_result_bytes")?,
            max_query_size: m.int("mongodb.max_query_size")?,
            max_concurrent: m.int32("mongodb.max_concurrent")?,
            queue_wait: m.duration("mongodb.queue_wait")?,
            max_concurrent_per_subject: m
                .opt("mongodb.max_concurrent_per_subject")
                .map(|_| m.int32("mongodb.max_concurrent_per_subject"))
                .transpose()?,
        });
    }

    let mut kafka_sources = Vec::new();
    for label in checked.labels("kafka") {
        let k = Reader { checked, label: Some(label), partial };
        let shown = format!("kafka {}", quote(label));
        let id = match SourceId::parse(label) {
            Ok(id) => id,
            // A partial read mode does not check the labels (13.18), and the server never starts from it.
            Err(_) if partial => continue,
            Err(_) => return Err(internal(&shown, "a checked label is not a source id")),
        };
        let mut brokers = Vec::new();
        for item in k.text_list("kafka.brokers")? {
            match stage2::parse_host_port(&item) {
                Some((host, port)) => brokers.push(KafkaBroker { host, port }),
                // A partial read mode does not check the items of a list (13.18).
                None if partial => {}
                None => return Err(internal("kafka.brokers", "a checked item is not host:port")),
            }
        }
        let tls_mode = match k.text("kafka.tls_mode")?.as_str() {
            "verify-full" => KafkaTlsMode::VerifyFull,
            "disable" => KafkaTlsMode::Disable,
            _ => return Err(internal("kafka.tls_mode", "a tls mode was expected")),
        };
        // C39 gives the block `tls` exactly when the mode is `verify-full`. A partial read mode that
        // did not read the file gives no bytes.
        let tls_ca_pem = match k.checked.block_in(label, "kafka.tls") {
            Some(_) => Some(k.ca_pem("kafka.tls.ca_file", stage)?.unwrap_or_default()),
            None => None,
        };
        let sasl_mechanism = match k.text("kafka.sasl_mechanism")?.as_str() {
            "none" => KafkaSaslMechanism::None,
            "plain" => KafkaSaslMechanism::Plain,
            "scram-sha-256" => KafkaSaslMechanism::ScramSha256,
            "scram-sha-512" => KafkaSaslMechanism::ScramSha512,
            _ => return Err(internal("kafka.sasl_mechanism", "a SASL mechanism was expected")),
        };
        let isolation = match k.text("kafka.isolation")?.as_str() {
            "read_committed" => KafkaIsolation::ReadCommitted,
            "read_uncommitted" => KafkaIsolation::ReadUncommitted,
            _ => return Err(internal("kafka.isolation", "an isolation level was expected")),
        };
        kafka_sources.push(KafkaSourceConfig {
            id,
            label: k.text("kafka.label")?,
            brokers,
            tls_mode,
            tls_ca_pem,
            sasl_mechanism,
            // C43 gives `user` and `password` exactly when the mechanism is not `none`.
            user: k.opt_text("kafka.user")?,
            password: k
                .opt("kafka.password")
                .map(|_| k.secret("kafka.password"))
                .transpose()?
                .map(|s| s.expose().to_owned()),
            client_id: k.text("kafka.client_id")?,
            topics: k.text_list("kafka.topics")?,
            groups: k.opt("kafka.groups").map(|_| k.text_list("kafka.groups")).transpose()?,
            isolation,
            connect_timeout: k.duration("kafka.connect_timeout")?,
            max_execution_time: k.duration("kafka.max_execution_time")?,
            max_result_rows: k.int("kafka.max_result_rows")?,
            max_result_bytes: k.int("kafka.max_result_bytes")?,
            max_scan_offsets: k.int("kafka.max_scan_offsets")?,
            max_fetch_bytes: k.int("kafka.max_fetch_bytes")?,
            max_batch_bytes: k.int("kafka.max_batch_bytes")?,
            max_partitions: k.int32("kafka.max_partitions")?,
            max_concurrent: k.int32("kafka.max_concurrent")?,
            queue_wait: k.duration("kafka.queue_wait")?,
            max_concurrent_per_subject: k
                .opt("kafka.max_concurrent_per_subject")
                .map(|_| k.int32("kafka.max_concurrent_per_subject"))
                .transpose()?,
        });
    }

    let mut prom_sources = Vec::new();
    for label in checked.labels("prometheus") {
        let p = Reader { checked, label: Some(label), partial };
        let shown = format!("prometheus {}", quote(label));
        let id = match SourceId::parse(label) {
            Ok(id) => id,
            // A partial read mode does not check the labels (13.18), and the server never starts from it.
            Err(_) if partial => continue,
            Err(_) => return Err(internal(&shown, "a checked label is not a source id")),
        };
        // Stage 2 parsed the URL one time. A partial read mode that does not parse a URL gives no entry.
        let url_key = p.key("prometheus.url")?;
        let (url, path_prefix) = match stage.urls.get(&url_key.display) {
            Some((url, prefix)) => (url.clone(), prefix.clone()),
            None if partial => continue,
            None => return Err(internal("prometheus.url", "a checked URL was not parsed")),
        };
        // C60 gives the block `tls` exactly when the URL has the scheme `https`.
        let tls = match p.checked.block_in(label, "prometheus.tls") {
            Some(_) => Some(SourceTls {
                ca_pem: p.ca_pem("prometheus.tls.ca_file", stage)?.unwrap_or_default(),
                server_name: p.text("prometheus.tls.server_name")?,
            }),
            None => None,
        };
        // C61 gives `user` and `password` exactly with `basic`, and `token` exactly with `bearer`.
        let auth = match p.text("prometheus.auth")?.as_str() {
            "none" => PromAuth::None,
            "basic" => PromAuth::Basic {
                user: p.text("prometheus.user")?,
                password: p.secret("prometheus.password")?.expose().to_owned(),
            },
            "bearer" => PromAuth::Bearer { token: p.secret("prometheus.token")?.expose().to_owned() },
            _ => return Err(internal("prometheus.auth", "an auth mode was expected")),
        };
        // C63 gives the two keys of the header together or not at all.
        let header = match p.opt("prometheus.header_name") {
            Some(_) => Some(PromHeader {
                name: p.text("prometheus.header_name")?,
                value: p.secret("prometheus.header_value")?.expose().to_owned(),
            }),
            None => None,
        };
        let flags_check = match p.text("prometheus.flags_check")?.as_str() {
            "required" => PromFlagsCheck::Required,
            "none" => PromFlagsCheck::None,
            _ => return Err(internal("prometheus.flags_check", "a flags check was expected")),
        };
        prom_sources.push(PromSourceConfig {
            id,
            label: p.text("prometheus.label")?,
            https: url.https,
            host: url.host,
            port: url.port,
            path_prefix,
            tls,
            auth,
            header,
            scrape_interval: p.duration("prometheus.scrape_interval")?,
            flags_check,
            connect_timeout: p.duration("prometheus.connect_timeout")?,
            max_execution_time: p.duration("prometheus.max_execution_time")?,
            max_result_rows: p.int("prometheus.max_result_rows")?,
            max_result_bytes: p.int("prometheus.max_result_bytes")?,
            max_series: p.int32("prometheus.max_series")?,
            max_query_size: p.int("prometheus.max_query_size")?,
            max_concurrent: p.int32("prometheus.max_concurrent")?,
            queue_wait: p.duration("prometheus.queue_wait")?,
            max_concurrent_per_subject: p
                .opt("prometheus.max_concurrent_per_subject")
                .map(|_| p.int32("prometheus.max_concurrent_per_subject"))
                .transpose()?,
        });
    }

    let mut mysql_sources = Vec::new();
    for label in checked.labels("mysql") {
        let m = Reader { checked, label: Some(label), partial };
        let shown = format!("mysql {}", quote(label));
        let id = match SourceId::parse(label) {
            Ok(id) => id,
            // A partial read mode does not check the labels (13.18), and the server never starts from it.
            Err(_) if partial => continue,
            Err(_) => return Err(internal(&shown, "a checked label is not a source id")),
        };
        mysql_sources.push(mysql_source_config(&m, id, stage)?);
    }

    let mut redis_sources = Vec::new();
    for label in checked.labels("redis") {
        let r = Reader { checked, label: Some(label), partial };
        let shown = format!("redis {}", quote(label));
        let id = match SourceId::parse(label) {
            Ok(id) => id,
            // A partial read mode does not check the labels (13.18), and the server never starts from it.
            Err(_) if partial => continue,
            Err(_) => return Err(internal(&shown, "a checked label is not a source id")),
        };
        let tls_mode = match r.text("redis.tls_mode")?.as_str() {
            "verify-full" => RedisTlsMode::VerifyFull,
            "disable" => RedisTlsMode::Disable,
            _ => return Err(internal("redis.tls_mode", "a tls mode was expected")),
        };
        // C80 gives the block `tls` exactly when the mode is `verify-full`. A partial read mode that did not read
        // the file gives no bytes.
        let tls_ca_pem = match r.checked.block_in(label, "redis.tls") {
            Some(_) => Some(r.ca_pem("redis.tls.ca_file", stage)?.unwrap_or_default()),
            None => None,
        };
        let account_check = match r.text("redis.account_check")?.as_str() {
            "acl" => RedisAccountCheck::Acl,
            "none" => RedisAccountCheck::None,
            _ => return Err(internal("redis.account_check", "an account check was expected")),
        };
        // A partial read mode does not check the items of a list (13.18).
        let pattern_list = |path: &str, usage: PatternUse| -> Result<Vec<KeyPattern>, ConfigError> {
            let mut patterns = Vec::new();
            for item in r.text_list(path)? {
                match KeyPattern::parse(&item, usage) {
                    Ok(pattern) => patterns.push(pattern),
                    Err(_) if partial => {}
                    Err(_) => return Err(internal(path, "a checked item is not a key pattern")),
                }
            }
            Ok(patterns)
        };
        let key_lists = KeyLists::new(
            pattern_list("redis.keys", PatternUse::Keys)?,
            pattern_list("redis.redact", PatternUse::Redact)?,
        );
        redis_sources.push(RedisSourceConfig {
            id,
            label: r.text("redis.label")?,
            host: r.text("redis.host")?,
            port: r.int16("redis.port")?,
            tls_mode,
            tls_ca_pem,
            user: r.text("redis.user")?,
            password: r.secret("redis.password")?.expose().to_owned(),
            account_check,
            key_lists,
            connect_timeout: r.duration("redis.connect_timeout")?,
            max_execution_time: r.duration("redis.max_execution_time")?,
            max_result_rows: r.int("redis.max_result_rows")?,
            max_result_bytes: r.int("redis.max_result_bytes")?,
            max_value_bytes: r.int("redis.max_value_bytes")?,
            max_scan_steps: r.int32("redis.max_scan_steps")?,
            scan_count: r.int32("redis.scan_count")?,
            max_concurrent: r.int32("redis.max_concurrent")?,
            queue_wait: r.duration("redis.queue_wait")?,
            max_concurrent_per_subject: r
                .opt("redis.max_concurrent_per_subject")
                .map(|_| r.int32("redis.max_concurrent_per_subject"))
                .transpose()?,
        });
    }

    // The block `geomap` (13.12c): the parts that stage 2 parsed one time. A partial read mode that did not check the
    // block gives no block, and the server never starts from it.
    let geomap = match (checked.has_block("geomap"), stage.geomap_tile.clone()) {
        (true, Some(tile_url)) => Some(GeomapConfig {
            tile_url,
            attribution: r.text("geomap.attribution")?,
            max_zoom: u8::try_from(r.int("geomap.max_zoom")?)
                .map_err(|_| internal("geomap.max_zoom", "a zoom of 0 to 22 was expected"))?,
        }),
        (true, None) if !partial => return Err(internal("geomap.tile_url", "a checked template was not parsed")),
        _ => None,
    };

    let alerting = alerting_config(&r, checked, stage, partial)?;

    Ok(Config {
        server,
        log: LogConfig { level },
        telemetry,
        storage,
        access,
        clickhouse,
        postgres_sources,
        mongo_sources,
        kafka_sources,
        prom_sources,
        mysql_sources,
        redis_sources,
        geomap,
        alerting,
    })
}

/// Build the connection keys of the block `block`: `storage.postgres` (13.10) or `alerting.postgres` (29.4a). The two
/// blocks have the same keys. The reader is on the top.
fn postgres_connection(r: &Reader<'_>, block: &str, stage: &Stage2) -> Result<PostgresConnection, ConfigError> {
    let key = |name: &str| format!("{block}.{name}");
    let sslmode = match r.text(&key("sslmode"))?.as_str() {
        "verify-full" => SslMode::VerifyFull,
        "disable" => SslMode::Disable,
        _ => return Err(internal(&key("sslmode"), "an sslmode was expected")),
    };
    Ok(PostgresConnection {
        host: r.text(&key("host"))?,
        port: r.int16(&key("port"))?,
        database: r.text(&key("database"))?,
        user: r.text(&key("user"))?,
        password: r.secret(&key("password"))?,
        sslmode,
        tls: r.tls(&key("tls"), stage)?,
        max_connections: r.int32(&key("max_connections"))?,
        connect_timeout: r.duration(&key("connect_timeout"))?,
        statement_timeout: r.duration(&key("statement_timeout"))?,
        schema_lock_timeout: r.duration(&key("schema_lock_timeout"))?,
        owner: PostgresOwnerConfig {
            host: r.text(&key("owner.host"))?,
            port: r.int16(&key("owner.port"))?,
            user: r.text(&key("owner.user"))?,
            password: r.secret(&key("owner.password"))?,
            statement_timeout: r.duration(&key("owner.statement_timeout"))?,
        },
    })
}

/// Build the block `alerting` and the `channel` blocks (section 29). The reader is on the top.
fn alerting_config(
    r: &Reader<'_>,
    checked: &Checked,
    stage: &Stage2,
    partial: bool,
) -> Result<AlertingConfig, ConfigError> {
    if !r.boolean("alerting.enabled")? {
        return Ok(AlertingConfig::Disabled);
    }
    let mut channels = Vec::new();
    for name in checked.labels("channel") {
        let c = Reader { checked, label: Some(name), partial };
        let kind = match c.text("channel.type")?.as_str() {
            "portal" => ChannelKind::Portal {
                base_url: c.text("channel.base_url")?,
                plain_http: c.boolean("channel.plain_http")?,
                api_key: c.secret("channel.api_key")?,
                recipient: match c.opt_text("channel.group")? {
                    Some(group) => PortalRecipient::Group(group),
                    None => PortalRecipient::User(c.text("channel.user")?),
                },
            },
            "webhook" => ChannelKind::Webhook {
                url: c.text("channel.url")?,
                plain_http: c.boolean("channel.plain_http")?,
                header_name: c.text("channel.header_name")?,
                header_value: c.secret("channel.header_value")?,
            },
            "telegram" => ChannelKind::Telegram {
                base_url: c.text("channel.base_url")?,
                bot_token: c.secret("channel.bot_token")?,
                chat_id: c.text("channel.chat_id")?,
            },
            "discord" => ChannelKind::Discord { webhook_url: c.secret("channel.webhook_url")? },
            "email" => ChannelKind::Email {
                smtp_host: c.text("channel.smtp_host")?,
                smtp_port: c.int16("channel.smtp_port")?,
                tls: match c.text("channel.tls")?.as_str() {
                    "implicit" => SmtpTls::Implicit,
                    "starttls" => SmtpTls::Starttls,
                    _ => return Err(internal("channel.tls", "a TLS mode was expected")),
                },
                user: c.text("channel.user")?,
                password: c.secret("channel.password")?,
                from: c.text("channel.from")?,
                to: c.text_list("channel.to")?,
            },
            _ => return Err(internal("channel.type", "a channel type was expected")),
        };
        channels.push(ChannelConfig {
            name: name.to_string(),
            label: c.text("channel.label")?,
            timeout: c.duration("channel.timeout")?,
            kind,
        });
    }
    Ok(AlertingConfig::Enabled(AlertingEnabled {
        min_interval: r.duration("alerting.min_interval")?,
        max_evaluation_time: r.duration("alerting.max_evaluation_time")?,
        max_concurrent_evaluations: r.int32("alerting.max_concurrent_evaluations")?,
        max_series: r.int32("alerting.max_series")?,
        max_cells: r.int("alerting.max_cells")?,
        max_silence: r.duration("alerting.max_silence")?,
        quick_silence: r.duration("alerting.quick_silence")?,
        value_retention: r.duration("alerting.value_retention")?,
        incident_retention: r.duration("alerting.incident_retention")?,
        transition_retention: r.duration("alerting.transition_retention")?,
        repeat_interval: r.duration("alerting.repeat_interval")?,
        group_window: r.duration("alerting.group_window")?,
        max_series_listed: r.int32("alerting.max_series_listed")?,
        public_url: r.text("alerting.public_url")?,
        ca_file: r.opt("alerting.ca_file").map(|_| r.path("alerting.ca_file")).transpose()?,
        ca_pem: r.opt("alerting.ca_file").map(|_| r.ca_pem("alerting.ca_file", stage)).transpose()?.flatten(),
        postgres: if checked.has_block("alerting.postgres") {
            Some(postgres_connection(r, "alerting.postgres", stage)?)
        } else {
            None
        },
        channels,
    }))
}

/// Build the settings of one `mysql "<id>"` block (13.12e). The reader is on the block, and `id` is its label.
fn mysql_source_config(m: &Reader<'_>, id: SourceId, stage: &Stage2) -> Result<MySqlSourceConfig, ConfigError> {
    let auth_plugin = match m.text("mysql.auth_plugin")?.as_str() {
        "caching_sha2_password" => MySqlAuthPlugin::CachingSha2Password,
        "mysql_native_password" => MySqlAuthPlugin::MysqlNativePassword,
        _ => return Err(internal("mysql.auth_plugin", "an authentication plugin was expected")),
    };
    let tls_mode = match m.text("mysql.tls_mode")?.as_str() {
        "verify-full" => MySqlTlsMode::VerifyFull,
        "disable" => MySqlTlsMode::Disable,
        _ => return Err(internal("mysql.tls_mode", "a tls mode was expected")),
    };
    // C70 gives the block `tls` exactly when the mode is `verify-full`. A partial read mode that did not read
    // the file gives no bytes.
    let label = m.label.unwrap_or_default();
    let tls_ca_pem = match m.checked.block_in(label, "mysql.tls") {
        Some(_) => Some(m.ca_pem("mysql.tls.ca_file", stage)?.unwrap_or_default()),
        None => None,
    };
    Ok(MySqlSourceConfig {
        id,
        label: m.text("mysql.label")?,
        host: m.text("mysql.host")?,
        port: m.int16("mysql.port")?,
        database: m.text("mysql.database")?,
        user: m.text("mysql.user")?,
        password: m.secret("mysql.password")?.expose().to_owned(),
        auth_plugin,
        tls_mode,
        tls_ca_pem,
        connect_timeout: m.duration("mysql.connect_timeout")?,
        max_execution_time: m.duration("mysql.max_execution_time")?,
        max_result_rows: m.int("mysql.max_result_rows")?,
        max_result_bytes: m.int("mysql.max_result_bytes")?,
        max_query_size: m.int("mysql.max_query_size")?,
        max_concurrent: m.int32("mysql.max_concurrent")?,
        queue_wait: m.duration("mysql.queue_wait")?,
        max_concurrent_per_subject: m
            .opt("mysql.max_concurrent_per_subject")
            .map(|_| m.int32("mysql.max_concurrent_per_subject"))
            .transpose()?,
    })
}
