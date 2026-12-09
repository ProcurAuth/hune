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
    KafkaBroker, KafkaIsolation, KafkaSaslMechanism, KafkaSourceConfig, KafkaTlsMode, MongoSourceConfig,
    MySqlAuthPlugin, MySqlSourceConfig, MySqlTlsMode, PostgresSourceConfig, PostgresSslMode, PromAuth, PromFlagsCheck,
    PromHeader, PromSourceConfig, RedisAccountCheck, RedisSourceConfig, RedisTlsMode, SourceLimits, SourceTls,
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

    /// The TLS settings of a link (A2): `None` without the key `<prefix>.ca_file`, which exists exactly when the link
    /// has TLS. The key `<prefix>.server_name` is optional: when it is absent, the name is `host`, the host of the link.
    fn tls(&self, prefix: &str, host: &str, stage: &Stage2) -> Result<Option<TlsConfig>, ConfigError> {
        let ca_key = format!("{prefix}.ca_file");
        if self.opt(&ca_key).is_none() {
            return Ok(None);
        }
        Ok(Some(TlsConfig {
            ca_file: self.path(&ca_key)?,
            ca_pem: self.ca_pem(&ca_key, stage)?.unwrap_or_default(),
            server_name: self.opt_text(&format!("{prefix}.server_name"))?.unwrap_or_else(|| host.to_owned()),
        }))
    }
}

/// The keys that every kind of source has (13.12 to 13.12f): the timeouts, the bounds of a result and the pool. The key
/// `max_concurrent_per_subject` exists only in the mode `authzen`.
fn source_limits(r: &Reader<'_>, kind: &str) -> Result<SourceLimits, ConfigError> {
    let key = |name: &str| format!("{kind}.{name}");
    let per_subject = key("max_concurrent_per_subject");
    Ok(SourceLimits {
        connect_timeout: r.duration(&key("connect_timeout"))?,
        max_execution_time: r.duration(&key("max_execution_time"))?,
        max_result_rows: r.int(&key("max_result_rows"))?,
        max_result_bytes: r.int(&key("max_result_bytes"))?,
        max_concurrent: r.int32(&key("max_concurrent"))?,
        queue_wait: r.duration(&key("queue_wait"))?,
        max_concurrent_per_subject: r.opt(&per_subject).map(|_| r.int32(&per_subject)).transpose()?,
    })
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
        // The key is absent with `storage.read_only = true` (A5): a read-only store keeps no history.
        history: r.opt_boolean("server.history")?.unwrap_or(false),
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

    let read_only = r.boolean("storage.read_only")?;
    let store = if checked.has_block("storage.volume") {
        StoreConfig::Volume(VolumeConfig {
            path: r.path("storage.volume.path")?,
            rescan_interval: r.duration("storage.volume.rescan_interval")?,
            history_keep: r.opt_int32("storage.volume.history_keep")?,
        })
    } else if checked.has_block("storage.postgres") {
        StoreConfig::Postgres(PostgresConfig {
            poll_interval: r.duration("storage.postgres.poll_interval")?,
            history_keep: r.opt_int32("storage.postgres.history_keep")?,
            seed_path: r.opt("storage.postgres.seed_path").map(|_| r.path("storage.postgres.seed_path")).transpose()?,
            connection: postgres_connection(&r, "storage.postgres", stage)?,
        })
    } else {
        return Err(internal("storage", "C2 found no store"));
    };
    let storage = StorageConfig { read_only, store };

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
                // B3: the scheme of the URL is the choice of a link with no TLS.
                plain_http: r.text("access.pdp.url")?.starts_with("http://"),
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
        let url = http_url(&c, "clickhouse.url")?;
        let url_host = url.host.clone();
        clickhouse.push(ClickHouseConfig {
            id: label.to_string(),
            label: c.text("clickhouse.label")?,
            url,
            user: c.text("clickhouse.user")?,
            auth: match c.text("clickhouse.auth")?.as_str() {
                "password" => ClickHouseAuthConfig::Password(c.secret("clickhouse.password")?),
                "user_only" => ClickHouseAuthConfig::UserOnly,
                "client_certificate" => ClickHouseAuthConfig::ClientCertificate {
                    cert_file: c.path("clickhouse.client_cert_file")?,
                    cert_pem: c.ca_pem("clickhouse.client_cert_file", stage)?.unwrap_or_default(),
                    key: c.secret("clickhouse.client_key")?,
                },
                _ => return Err(internal("clickhouse.auth", "a checked value is not a login method")),
            },
            database: c.text("clickhouse.database")?,
            tls: c.tls("clickhouse", &url_host, stage)?,
            limits: source_limits(&c, "clickhouse")?,
            max_query_size: c.int("clickhouse.max_query_size")?,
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
        let sslmode = match p.text("postgres.tls_mode")?.as_str() {
            "verify-full" => PostgresSslMode::VerifyFull,
            "disable" => PostgresSslMode::Disable,
            _ => return Err(internal("postgres.tls_mode", "a tls mode was expected")),
        };
        let host = p.text("postgres.host")?;
        let search_path = p.text("postgres.search_path")?.split(',').map(str::to_owned).collect();
        postgres_sources.push(PostgresSourceConfig {
            id,
            label: p.text("postgres.label")?,
            tls: p.tls("postgres", &host, stage)?.map(|t| SourceTls { ca_pem: t.ca_pem, server_name: t.server_name }),
            host,
            port: p.int16("postgres.port")?,
            database: p.text("postgres.database")?,
            user: p.text("postgres.user")?,
            password: p.secret("postgres.password")?.expose().to_owned(),
            search_path,
            sslmode,
            limits: source_limits(&p, "postgres")?,
            max_query_size: p.int("postgres.max_query_size")?,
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
        let read_preference = match m.text("mongodb.read_preference")?.as_str() {
            "primary" => ReadPreference::Primary,
            "primaryPreferred" => ReadPreference::PrimaryPreferred,
            "secondary" => ReadPreference::Secondary,
            "secondaryPreferred" => ReadPreference::SecondaryPreferred,
            "nearest" => ReadPreference::Nearest,
            _ => return Err(internal("mongodb.read_preference", "a read preference was expected")),
        };
        // The URI that stage 2 checked (13.13). A partial read mode that did not read it gets a URI with no facts.
        let uri_key = m.key("mongodb.uri")?;
        let checked = match stage.mongo_uris.get(&uri_key.display) {
            Some(checked) => checked.clone(),
            None if partial => super::stage2::MongoUriChecked {
                uri: hune_source::MongoUri::with_text(String::new()),
                ca_pem: None,
                key_pem: None,
            },
            None => return Err(internal("mongodb.uri", "the URI was not checked")),
        };
        mongo_sources.push(MongoSourceConfig {
            id,
            label: m.text("mongodb.label")?,
            uri: checked.uri,
            tls_ca_pem: checked.ca_pem,
            tls_certificate_key_pem: checked.key_pem,
            databases: m.text_list("mongodb.databases")?,
            collections: m.text_list("mongodb.collections")?,
            read_preference,
            max_query_size: m.int("mongodb.max_query_size")?,
            limits: source_limits(&m, "mongodb")?,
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
        // The engine gives the key `ca_file` exactly when the mode is `verify-full`. A partial read mode that
        // did not read the file gives no bytes.
        let tls_ca_pem = match k.opt("kafka.ca_file") {
            Some(_) => Some(k.ca_pem("kafka.ca_file", stage)?.unwrap_or_default()),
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
            // C20 gives `user` and `password` exactly when the mechanism is not `none`.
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
            max_scan_offsets: k.int("kafka.max_scan_offsets")?,
            max_fetch_bytes: k.int("kafka.max_fetch_bytes")?,
            max_batch_bytes: k.int("kafka.max_batch_bytes")?,
            max_partitions: k.int32("kafka.max_partitions")?,
            limits: source_limits(&k, "kafka")?,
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
        // C5 gives the key `ca_file` exactly when the URL has the scheme `https`. The name is `server_name`, or the host.
        let tls =
            p.tls("prometheus", &url.host, stage)?.map(|t| SourceTls { ca_pem: t.ca_pem, server_name: t.server_name });
        // C27 gives `user` and `password` exactly with `basic`, and `token` exactly with `bearer`.
        let auth = match p.text("prometheus.auth")?.as_str() {
            "none" => PromAuth::None,
            "basic" => PromAuth::Basic {
                user: p.text("prometheus.user")?,
                password: p.secret("prometheus.password")?.expose().to_owned(),
            },
            "bearer" => PromAuth::Bearer { token: p.secret("prometheus.token")?.expose().to_owned() },
            _ => return Err(internal("prometheus.auth", "an auth mode was expected")),
        };
        // C29 gives the two keys of the header together or not at all.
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
            max_series: p.int32("prometheus.max_series")?,
            max_query_size: p.int("prometheus.max_query_size")?,
            limits: source_limits(&p, "prometheus")?,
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
        // The engine gives the key `ca_file` exactly when the mode is `verify-full`. A partial read mode that did not
        // read the file gives no bytes.
        let tls_ca_pem = match r.opt("redis.ca_file") {
            Some(_) => Some(r.ca_pem("redis.ca_file", stage)?.unwrap_or_default()),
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
            max_value_bytes: r.int("redis.max_value_bytes")?,
            max_scan_steps: r.int32("redis.max_scan_steps")?,
            scan_count: r.int32("redis.scan_count")?,
            limits: source_limits(&r, "redis")?,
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

    let alerting = alerting_config(&r, checked, stage, partial, &storage)?;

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
    let sslmode = match r.text(&key("tls_mode"))?.as_str() {
        "verify-full" => SslMode::VerifyFull,
        "disable" => SslMode::Disable,
        _ => return Err(internal(&key("tls_mode"), "a tls mode was expected")),
    };
    let host = r.text(&key("host"))?;
    let port = r.int16(&key("port"))?;
    let user = r.text(&key("user"))?;
    let password = r.secret(&key("password"))?;
    let schema_lock_timeout = r.duration(&key("schema_lock_timeout"))?;
    // B6: a file without the block `owner` makes the role of `serve` the owner. The owner connection then has the host
    // and the port of the block, and its longest statement is twice the schema lock timeout (C19 holds by this value).
    let owner = if r.checked.has_block(&key("owner")) {
        PostgresOwnerConfig {
            host: r.opt_text(&key("owner.host"))?.unwrap_or_else(|| host.clone()),
            port: r.opt(&key("owner.port")).map(|_| r.int16(&key("owner.port"))).transpose()?.unwrap_or(port),
            user: r.text(&key("owner.user"))?,
            password: r.secret(&key("owner.password"))?,
            statement_timeout: r.duration(&key("owner.statement_timeout"))?,
        }
    } else {
        PostgresOwnerConfig {
            host: host.clone(),
            port,
            user: user.clone(),
            password: password.clone(),
            statement_timeout: schema_lock_timeout.saturating_mul(2),
        }
    };
    Ok(PostgresConnection {
        tls: r.tls(block, &host, stage)?,
        host,
        port,
        database: r.text(&key("database"))?,
        user,
        password,
        sslmode,
        max_connections: r.int32(&key("max_connections"))?,
        connect_timeout: r.duration(&key("connect_timeout"))?,
        statement_timeout: r.duration(&key("statement_timeout"))?,
        schema_lock_timeout,
        owner,
    })
}

/// Where the state of the alerts is (26.1a, 26.1b). C41, C44, C45 and C46 made sure that the file names exactly
/// one place: the database of the PostgreSQL store, the key `alerting.state_path`, the block `alerting.postgres`, or
/// the default file of a writable volume.
fn state_config(
    r: &Reader<'_>,
    checked: &Checked,
    stage: &Stage2,
    storage: &StorageConfig,
) -> Result<StateConfig, ConfigError> {
    if storage.postgres().is_some() {
        return Ok(StateConfig::StorePostgres);
    }
    if checked.has_block("alerting.postgres") {
        return Ok(StateConfig::AlertingPostgres(postgres_connection(r, "alerting.postgres", stage)?));
    }
    if r.opt("alerting.state_path").is_some() {
        return Ok(StateConfig::Sqlite(SqliteState {
            path: r.path("alerting.state_path")?,
            source: SqlitePathSource::Key,
        }));
    }
    match storage.volume() {
        Some(volume) if !storage.read_only => Ok(StateConfig::Sqlite(SqliteState {
            path: volume.path.join(VOLUME_STATE_FILE),
            source: SqlitePathSource::VolumeDefault,
        })),
        _ => Err(internal("alerting.state_path", "C46 found no place for the state")),
    }
}

/// Build the block `alerting` and the `channel` blocks (section 29). The reader is on the top.
fn alerting_config(
    r: &Reader<'_>,
    checked: &Checked,
    stage: &Stage2,
    partial: bool,
    storage: &StorageConfig,
) -> Result<AlertingConfig, ConfigError> {
    if !r.boolean("alerting.enabled")? {
        return Ok(AlertingConfig::Disabled);
    }
    let state = state_config(r, checked, stage, storage)?;
    let mut channels = Vec::new();
    for name in checked.labels("channel") {
        let c = Reader { checked, label: Some(name), partial };
        let kind = match c.text("channel.type")?.as_str() {
            "portal" => ChannelKind::Portal {
                plain_http: c.text("channel.base_url")?.starts_with("http://"),
                base_url: c.text("channel.base_url")?,
                api_key: c.secret("channel.api_key")?,
                recipient: match c.opt_text("channel.group")? {
                    Some(group) => PortalRecipient::Group(group),
                    None => PortalRecipient::User(c.text("channel.user")?),
                },
            },
            "webhook" => ChannelKind::Webhook {
                plain_http: c.text("channel.url")?.starts_with("http://"),
                url: c.secret("channel.url")?,
                header_name: c.text("channel.header_name")?,
                header_value: c.secret("channel.header_value")?,
            },
            "telegram" => ChannelKind::Telegram {
                base_url: c.text("channel.base_url")?,
                bot_token: c.secret("channel.bot_token")?,
                chat_id: c.opt_text("channel.chat_id")?,
            },
            "discord" => ChannelKind::Discord {
                target: if c.opt("channel.webhook_url").is_some() {
                    DiscordTarget::Webhook { url: c.secret("channel.webhook_url")? }
                } else {
                    DiscordTarget::Bot {
                        base_url: c.text("channel.base_url")?,
                        bot_token: c.secret("channel.bot_token")?,
                        channel_id: c.opt_text("channel.channel_id")?,
                    }
                },
            },
            "email" => ChannelKind::Email {
                smtp_host: c.text("channel.smtp_host")?,
                smtp_port: c.int16("channel.smtp_port")?,
                tls: match c.text("channel.tls_mode")?.as_str() {
                    "implicit" => SmtpTls::Implicit,
                    "starttls" => SmtpTls::Starttls,
                    _ => return Err(internal("channel.tls_mode", "a TLS mode was expected")),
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
        state,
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
    // The engine gives the key `ca_file` exactly when the mode is `verify-full`. A partial read mode that did not
    // read the file gives no bytes.
    let tls_ca_pem = match m.opt("mysql.ca_file") {
        Some(_) => Some(m.ca_pem("mysql.ca_file", stage)?.unwrap_or_default()),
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
        max_query_size: m.int("mysql.max_query_size")?,
        limits: source_limits(m, "mysql")?,
    })
}
