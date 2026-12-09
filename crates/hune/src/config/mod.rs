// SPDX-License-Identifier: MIT OR Apache-2.0
//! The configuration of Hune (section 13): the key table, the checks and the typed `Config`.
//!
//! This module is the only code that uses the engine `hclconf` (13.2, rule 4; 16.18). It
//! parses the file one time at start into one typed structure. The rest of the code reads
//! only this structure.

mod b64;
mod ca;
mod client_key;
mod geomap;
mod keys;
mod pubkeys;
mod render;
mod rules;
mod source_keys;
mod stage2;
mod typed;
mod url;

use std::path::{Path, PathBuf};
use std::time::Duration;

pub use hclconf::env::CapturedEnvironment;
pub use hclconf::{ConfigError, Profile, Secret};

#[allow(unused_imports)] // the start log of `serve` uses the two JSON functions
pub use render::{
    ReferenceFormat, render_print_config, render_reference, start_log_config_json, start_log_sources_json,
};
pub use url::{HttpUrl, parse_http_url};
// The block `geomap` (13.12c): the server builds the policy of 12.8 and the session member of 6.10 from it.
pub use geomap::{GeomapConfig, IMG_SRC_BASE as GEOMAP_IMG_SRC_BASE};
// The tests of the server build a block from a template.
#[cfg(test)]
pub use geomap::parse_tile_url;
// The access layer reads the SPKI blocks of the public keys (11.9, 11.10) and writes the cursor of the
// options route (11.26) with the base64 functions of this module.
pub(crate) use b64::{decode_url as base64url_decode, encode_url as base64url_encode};
pub use pubkeys::{ParsedKey, parse_public_key_set};

/// The typed configuration.
///
/// A configuration from `load` is complete. A configuration from `load_with` and a partial
/// read mode (`LoadedConfig::mode`) holds the values that the mode read and placeholders for
/// the others: an empty text for a text from `_env` or `_file`, an empty `Secret`, `None` for
/// the bytes of a CA file that stage 2 did not read, and an empty byte list in a `TlsConfig`
/// of such a file. The server MUST NEVER start from a partial configuration.
#[derive(Debug, Clone)]
pub struct Config {
    /// The block `server`.
    pub server: ServerConfig,
    /// The block `log`.
    pub log: LogConfig,
    /// The block `telemetry`.
    pub telemetry: TelemetryConfig,
    /// The block `storage`.
    pub storage: StorageConfig,
    /// The block `access`.
    pub access: AccessConfig,
    /// The blocks `clickhouse`, in file order.
    pub clickhouse: Vec<ClickHouseConfig>,
    /// The blocks `postgres "<id>"` (13.12a), in file order. The labels share one space with the
    /// blocks `clickhouse` (C11). With a partial read mode, a block whose label is not a valid
    /// source id has no entry, because that mode does not check the labels.
    pub postgres_sources: Vec<hune_source::PostgresSourceConfig>,
    /// The blocks `mongodb "<id>"` (13.12b), in file order. The labels share one space with the
    /// blocks `clickhouse`, `postgres`, `kafka`, `prometheus`, `mysql` and `redis` (C11). A build without the driver refuses a `mongodb` block
    /// at stage 2, so the list is empty there. With a partial read mode, a block whose label is not a
    /// valid source id has no entry, because that mode does not check the labels.
    pub mongo_sources: Vec<hune_source::MongoSourceConfig>,
    /// The blocks `kafka "<id>"` (13.12d), in file order. The labels share one space with the other
    /// kinds of source (C11). The kind has no driver feature: each build accepts the block. With a partial
    /// read mode, a block whose label is not a valid source id has no entry, because that mode does not
    /// check the labels.
    pub kafka_sources: Vec<hune_source::KafkaSourceConfig>,
    /// The blocks `prometheus "<id>"` (13.12p), in file order. The labels share one space with the other kinds of
    /// source (C11). The kind has no driver feature: each build accepts the block. With a partial read mode, a block
    /// whose label is not a valid source id, or whose URL stage 2 did not parse, has no entry.
    pub prom_sources: Vec<hune_source::PromSourceConfig>,
    /// The blocks `mysql "<id>"` (13.12e), in file order. The labels share one space with the other kinds of
    /// source (C11). The kind has no driver feature: each build accepts the block. With a partial read mode, a
    /// block whose label is not a valid source id has no entry, because that mode does not check the labels.
    pub mysql_sources: Vec<hune_source::MySqlSourceConfig>,
    /// The blocks `redis "<id>"` (13.12r), in file order. The labels share one space with the other kinds of source
    /// (C11). The kind has no driver feature: each build accepts the block. With a partial read mode, a block whose
    /// label is not a valid source id has no entry, because that mode does not check the labels.
    pub redis_sources: Vec<hune_source::RedisSourceConfig>,
    /// The block `geomap` (13.12c), or `None` when the file has none: then the page contacts no tile host. With a partial
    /// read mode that does not check the block, it is `None` too.
    pub geomap: Option<GeomapConfig>,
    /// The block `alerting` and the `channel` blocks (section 29). The file always has the block.
    pub alerting: AlertingConfig,
}

impl Config {
    /// The state of the alerts (26.1a, 26.1b). `None` when `alerting.enabled = false`.
    pub fn state(&self) -> Option<&StateConfig> {
        match &self.alerting {
            AlertingConfig::Enabled(alerting) => Some(&alerting.state),
            AlertingConfig::Disabled => None,
        }
    }

    /// The connection of the PostgreSQL state database of the alerts (26.1a): the block `storage.postgres` with a
    /// PostgreSQL store, or the block `alerting.postgres`. `None` when `alerting.enabled = false`, and when the state
    /// is a SQLite file.
    pub fn state_database(&self) -> Option<&PostgresConnection> {
        match self.state()? {
            StateConfig::StorePostgres => self.storage.postgres().map(|pg| &pg.connection),
            StateConfig::AlertingPostgres(connection) => Some(connection),
            StateConfig::Sqlite(_) => None,
        }
    }
}

/// Where the state of the alerts is (26.1a, 26.1b): one of the three places that the file names. The server builds
/// the `hune_store::StateCfg` from it.
// The value is built one time at start, so the size difference of the variants has no cost.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum StateConfig {
    /// The database of `storage.postgres`: the file has a PostgreSQL store (C45).
    StorePostgres,
    /// One SQLite file (26.1b).
    Sqlite(SqliteState),
    /// The block `alerting.postgres` (29.4a): a volume store with its state in a PostgreSQL database (C44).
    AlertingPostgres(PostgresConnection),
}

/// The SQLite file of the state of the alerts (26.1b).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqliteState {
    /// The path of the file. The lock file is `<path>.lock`.
    pub path: PathBuf,
    /// Where the path comes from.
    pub source: SqlitePathSource,
}

/// The source of the path of the SQLite file of the state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SqlitePathSource {
    /// The key `alerting.state_path`.
    Key,
    /// No key, a writable volume: `<storage.volume.path>/.hune/state.sqlite3`. The name is fixed.
    VolumeDefault,
}

/// The place of the SQLite file of the state inside a writable volume, after the path of the volume (26.1b).
pub const VOLUME_STATE_FILE: &str = ".hune/state.sqlite3";

/// The block `alerting` (29.4) with the `channel` blocks (29.5).
// The value is built one time at start, so the size difference of the variants has no cost.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum AlertingConfig {
    /// `enabled = false`: the file has no other key of the block and no `channel` block (C37).
    Disabled,
    /// `enabled = true`.
    Enabled(AlertingEnabled),
}

/// The keys of an enabled `alerting` block (29.4). No key has a default (29.1).
#[derive(Debug, Clone)]
pub struct AlertingEnabled {
    /// The lowest `every` of an alert (22.5).
    pub min_interval: Duration,
    /// The longest wall time of one run (24.12).
    pub max_evaluation_time: Duration,
    /// The most runs at one time on the leader (24.3).
    pub max_concurrent_evaluations: u32,
    /// The most series or items of one ref, and of the condition (23.23).
    pub max_series: u32,
    /// The most cells that one run holds at one time (23.23).
    pub max_cells: u64,
    /// The longest silence (25.13).
    pub max_silence: Duration,
    /// The length of the silence of the Silence button of a card (30a.17).
    pub quick_silence: Duration,
    /// How long a stored value and a row of the run log stay (26.9).
    pub value_retention: Duration,
    /// How long a closed incident stays (26.9).
    pub incident_retention: Duration,
    /// How long a transition stays (26.9).
    pub transition_retention: Duration,
    /// The time between two `REPEAT` messages of one pair (25.12).
    pub repeat_interval: Duration,
    /// The grouping window of the message rows (25.11).
    pub group_window: Duration,
    /// The most series lines of one message (28.3).
    pub max_series_listed: u32,
    /// The URL of the page of Hune for the links of the messages (28.3), with no `/` at its end.
    pub public_url: String,
    /// The CA file of the links of the channels with TLS (28.2 rule 2). `Some` exactly when the file has a channel with
    /// TLS (C40): a file whose `portal` and `webhook` channels all have an `http` URL has none.
    pub ca_file: Option<PathBuf>,
    /// The bytes of the CA file, read and checked at stage 2. `None` with a partial read mode.
    pub ca_pem: Option<Vec<u8>>,
    /// The state of the alerts: the database of `storage.postgres`, a SQLite file, or the block `alerting.postgres`
    /// (26.1a, 26.1b).
    pub state: StateConfig,
    /// The `channel` blocks, in file order.
    pub channels: Vec<ChannelConfig>,
}

/// A block `channel "<name>"` (29.5).
#[derive(Debug, Clone)]
pub struct ChannelConfig {
    /// The label of the block: the name of the channel and the id of the node `channel:<name>` (27.3).
    pub name: String,
    /// The label in the page and in the action document (27.5).
    pub label: String,
    /// The longest time of one attempt (28.9).
    pub timeout: Duration,
    /// The keys of the type of the channel.
    pub kind: ChannelKind,
}

/// The type of a channel (28.1) with the keys of that type (29.5). A secret of a partial read mode is empty.
#[derive(Debug, Clone)]
pub enum ChannelKind {
    /// The Inbox of a ProcurAuth portal (28.4).
    Portal {
        /// The URL of the portal.
        base_url: String,
        /// True when `base_url` has the scheme `http`: each request goes with no TLS (28.2 rule 11). The scheme is the
        /// choice, and W20 warns about a host that is not a loopback address.
        plain_http: bool,
        /// The key of a sender of the Inbox.
        api_key: Secret,
        /// The group or the user that gets the messages (C39).
        recipient: PortalRecipient,
    },
    /// A `POST` with a JSON body (28.5).
    Webhook {
        /// The URL. It can hold a token, so `Debug` hides it.
        url: Secret,
        /// True when `url` has the scheme `http`: each request goes with no TLS (28.2 rule 11). The scheme is the
        /// choice, and W20 warns about a host that is not a loopback address.
        plain_http: bool,
        /// The header that carries the credential.
        header_name: String,
        /// The value of the header.
        header_value: Secret,
    },
    /// The Bot API of Telegram (28.6).
    Telegram {
        /// The server of the Bot API.
        base_url: String,
        /// The token of the bot.
        bot_token: Secret,
        /// The lock of the operator (28.1 rule 3): the chat that gets the messages. `None` for a bot: the destination is
        /// `dest` of the row (28.6 rule 10).
        chat_id: Option<String>,
    },
    /// Discord (28.7): a webhook, or a bot.
    Discord {
        /// How Hune sends the message.
        target: DiscordTarget,
    },
    /// An SMTP server (28.8).
    Email {
        /// The DNS name of the server.
        smtp_host: String,
        /// The port of the server.
        smtp_port: u16,
        /// The start of TLS.
        tls: SmtpTls,
        /// The login of the SMTP account.
        user: String,
        /// The password of the SMTP account.
        password: Secret,
        /// The sender.
        from: String,
        /// The recipients.
        to: Vec<String>,
    },
}

/// The two ways to send a message to Discord (28.7). A `channel` block of the type `discord` has exactly one (C43).
#[derive(Debug, Clone)]
pub enum DiscordTarget {
    /// A webhook.
    Webhook {
        /// The URL of the webhook, with its token.
        url: Secret,
    },
    /// A bot.
    Bot {
        /// The server of the API: the URL with the version in its path.
        base_url: String,
        /// The token of the bot.
        bot_token: Secret,
        /// The lock of the operator (28.1 rule 3): the channel that gets the messages. `None` for a bot: the
        /// destination is `dest` of the row (28.7 rule 10).
        channel_id: Option<String>,
    },
}

/// The recipient of a channel of the type `portal` (C39).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortalRecipient {
    /// The id of an Inbox group.
    Group(String),
    /// The login of an account of the portal.
    User(String),
}

/// The value of `channel "<name>".tls_mode` (28.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmtpTls {
    /// TLS at the connection.
    Implicit,
    /// TLS after the greeting, with the command STARTTLS.
    Starttls,
}

/// The block `server` (13.8).
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// The main listener.
    pub listen: std::net::SocketAddr,
    /// The listener of the probes and the metrics.
    pub ops_listen: std::net::SocketAddr,
    /// True gives the history of a dashboard and of an alert (6.17). The key has no default. It is absent, and the
    /// value is false, with `storage.read_only = true` (a read-only store keeps no history).
    pub history: bool,
    /// True gives the file of the current document of a dashboard (6.14). The key has no default.
    pub export: bool,
    /// True adds the expanded SQL to the answer of a panel query (6.20). The default is false. The key is not
    /// permitted with `storage.read_only = true`.
    pub query_inspect: bool,
    /// The most copies of one panel that repeats (4.13a). The default is `MAX_REPEAT_PER_PANEL`.
    pub repeat_max_per_panel: u32,
    /// The most copies of one section that repeats. The default is `MAX_REPEAT_PER_SECTION`.
    pub repeat_max_per_section: u32,
    /// The most copies of panels that repeat in one dashboard. The default is `MAX_REPEAT_PER_DASHBOARD`.
    pub repeat_max_per_dashboard: u32,
    /// True sends the gzip copy of a static file of a text type to a request that accepts gzip (9.3). The
    /// default is true.
    pub compress_static: bool,
    /// The most cells of the frame that one step of a transform makes in the page (4.35, 9.21a). The session gives it to
    /// the page (6.10). The default is `TRANSFORM_MAX_CELLS_DEFAULT`.
    pub transform_max_cells: u32,
    /// The list page shows its sort control and its tag filter above this number of dashboards (9.7). The session
    /// gives it to the page (6.10). The default is `LIST_FILTERS_MIN_DEFAULT`.
    pub list_filters_min_dashboards: u32,
    /// The most distinct keys that a query with a lookup sends to its lookup (4.25b, 7.96). The default is
    /// `LOOKUP_MAX_KEYS_DEFAULT`.
    pub lookup_max_keys: u32,
    /// The most open connections on `listen`.
    pub max_connections: u32,
    /// The idle time after which Hune closes a kept connection.
    pub idle_timeout: Duration,
    /// The longest graceful stop.
    pub shutdown_grace: Duration,
    /// The body limit of a dashboard create, save or import.
    pub max_request_bytes: u64,
    /// The memory budget of the results in flight.
    pub max_result_memory_bytes: u64,
}

/// The log level (13.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    /// Errors only.
    Error,
    /// Warnings and errors.
    Warn,
    /// Information, warnings and errors.
    Info,
    /// All levels.
    Debug,
}

/// The block `log`.
#[derive(Debug, Clone)]
pub struct LogConfig {
    /// The lowest level that Hune writes.
    pub level: LogLevel,
}

/// The block `telemetry`.
#[derive(Debug, Clone)]
pub enum TelemetryConfig {
    /// `enabled = false`.
    Disabled,
    /// `enabled = true`.
    Enabled(TelemetryEnabled),
}

/// The keys of an enabled `telemetry` block.
#[derive(Debug, Clone)]
pub struct TelemetryEnabled {
    /// The OTLP endpoint.
    pub otlp_endpoint: String,
    /// The CA file of an `https` endpoint.
    pub ca_file: Option<PathBuf>,
    /// The bytes of the CA file, read and checked at stage 2.
    pub ca_pem: Option<Vec<u8>>,
    /// The resource attribute `service.name`.
    pub service_name: String,
    /// The period of the export.
    pub export_interval: Duration,
}

/// The block `storage` (13.10): the one store of the instance, and the key `read_only`.
///
/// The file has exactly one of the blocks `storage.volume` and `storage.postgres` (C2). A store with
/// `storage.read_only = true` accepts no write of a dashboard, an alert or a folder, and keeps no history.
#[derive(Debug, Clone)]
pub struct StorageConfig {
    /// `storage.read_only`: true makes the store read-only. The key has no default.
    pub read_only: bool,
    /// The one store of the instance.
    pub store: StoreConfig,
}

/// The one store of an instance: a volume or the PostgreSQL store (13.10).
// The value is built one time at start, so the size difference of the variants has no cost.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum StoreConfig {
    /// The block `storage.volume`.
    Volume(VolumeConfig),
    /// The block `storage.postgres`.
    Postgres(PostgresConfig),
}

impl StorageConfig {
    /// The block `storage.volume`, or `None` for the PostgreSQL store.
    pub fn volume(&self) -> Option<&VolumeConfig> {
        match &self.store {
            StoreConfig::Volume(v) => Some(v),
            StoreConfig::Postgres(_) => None,
        }
    }

    /// The block `storage.postgres`, or `None` for a volume.
    pub fn postgres(&self) -> Option<&PostgresConfig> {
        match &self.store {
            StoreConfig::Volume(_) => None,
            StoreConfig::Postgres(p) => Some(p),
        }
    }

    /// The versions kept for each document: `Some` exactly with a writable store and `server.history = true` (C16).
    pub fn history_keep(&self) -> Option<u32> {
        match &self.store {
            StoreConfig::Volume(v) => v.history_keep,
            StoreConfig::Postgres(p) => p.history_keep,
        }
    }

    /// True when the instance accepts a write: `storage.read_only = false`.
    pub fn writable(&self) -> bool {
        !self.read_only
    }
}

/// The block `storage.volume` (13.10). The block has no label.
#[derive(Debug, Clone)]
pub struct VolumeConfig {
    /// The directory of the dashboards and the alerts.
    pub path: PathBuf,
    /// The period of the scan for changes made outside Hune.
    pub rescan_interval: Duration,
    /// The versions kept for each document. `Some` with a writable store and `server.history = true` (C16).
    pub history_keep: Option<u32>,
}

/// The value of `storage.postgres.tls_mode` and of `alerting.postgres.tls_mode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SslMode {
    /// Check the certificate and the name.
    VerifyFull,
    /// No TLS.
    Disable,
}

/// The block `storage.postgres` (13.10): the keys of the store and the connection keys.
#[derive(Debug, Clone)]
pub struct PostgresConfig {
    /// The period of the poll of the catalog.
    pub poll_interval: Duration,
    /// The versions kept for each document. `Some` with a writable store and `server.history = true` (C16).
    pub history_keep: Option<u32>,
    /// The directory of the seed (`storage.postgres.seed_path`). `None`: no seed. Only a writable store has it.
    pub seed_path: Option<PathBuf>,
    /// The connection keys of the block.
    pub connection: PostgresConnection,
}

/// The connection keys of a Hune database: the block `storage.postgres` without the keys of a store (13.10), or the
/// block `alerting.postgres` (29.4a). The two blocks have the same keys, with the same types, ranges and checks.
#[derive(Debug, Clone)]
pub struct PostgresConnection {
    /// The host.
    pub host: String,
    /// The port.
    pub port: u16,
    /// The database.
    pub database: String,
    /// The role of `serve`.
    pub user: String,
    /// The password of the role.
    pub password: Secret,
    /// The TLS mode (`tls_mode`).
    pub sslmode: SslMode,
    /// The TLS settings, present with `verify-full`: the key `ca_file`, and the name of `server_name` or the host.
    pub tls: Option<TlsConfig>,
    /// The size of the connection pool.
    pub max_connections: u32,
    /// The longest wait for a connection.
    pub connect_timeout: Duration,
    /// The longest statement.
    pub statement_timeout: Duration,
    /// The longest wait for the schema lock and for each lock of the schema work.
    pub schema_lock_timeout: Duration,
    /// The owner role and its direct connection, for the schema work. Without the block `owner`, it is the role of
    /// `serve`, with the host and the port of the block (B6).
    pub owner: PostgresOwnerConfig,
}

/// The block `owner` of `storage.postgres` (13.10) or of `alerting.postgres` (29.4a). The block is optional (B6): the
/// values here are the values of the block, or the values that follow from its absence. The database name and the TLS
/// settings of the owner connection are those of its `PostgresConnection`.
#[derive(Debug, Clone)]
pub struct PostgresOwnerConfig {
    /// The host of the primary server. A direct connection, never a pooler. The default is the host of the database.
    pub host: String,
    /// The port. The default is the port of the database.
    pub port: u16,
    /// The owner role. Without the block, the role of `serve`.
    pub user: String,
    /// The password of the owner role.
    pub password: Secret,
    /// The longest statement of the schema work. Without the block, twice `schema_lock_timeout`.
    pub statement_timeout: Duration,
}

/// The TLS settings of a link (A2): the keys `ca_file` and `server_name` of its block.
#[derive(Debug, Clone)]
pub struct TlsConfig {
    /// The CA file.
    pub ca_file: PathBuf,
    /// The bytes of the CA file, read and checked at stage 2.
    pub ca_pem: Vec<u8>,
    /// The name that the certificate must hold: the key `server_name`, or the host of the link when the key is absent.
    pub server_name: String,
}

/// The block `access`.
// The value is built one time at start, so the size difference of the variants has no cost.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum AccessConfig {
    /// The mode `open`.
    Open,
    /// The mode `authzen`.
    Authzen(AuthzenConfig),
}

/// The blocks of the mode `authzen`.
#[derive(Debug, Clone)]
pub struct AuthzenConfig {
    /// The block `identity`.
    pub identity: IdentityConfig,
    /// The block `pdp`.
    pub pdp: PdpConfig,
}

/// The block `access.identity` (13.11).
#[derive(Debug, Clone)]
pub struct IdentityConfig {
    /// The name of the header that holds the token.
    pub header: String,
    /// The value of the claim `iss`.
    pub issuer: String,
    /// The service id: the claim `aud`.
    pub audience: String,
    /// The text of the public keys: PEM or a JWK Set.
    pub public_keys: String,
    /// The longest life of a token.
    pub max_age: Duration,
    /// The skew that applies to `iat` and `exp`.
    pub clock_skew: Duration,
}

/// The block `access.pdp` (13.11).
#[derive(Debug, Clone)]
pub struct PdpConfig {
    /// The base URL of the PDP.
    pub url: String,
    /// The credential of Hune at the PDP.
    pub token: Secret,
    /// True when `url` has the scheme `http`: the token and the questions go with no TLS. The scheme is the choice, and
    /// W3 warns about it at each start.
    pub plain_http: bool,
    /// The CA file, present with an `https` URL (C5).
    pub ca_file: Option<PathBuf>,
    /// The bytes of the CA file, read and checked at stage 2.
    pub ca_pem: Option<Vec<u8>>,
    /// The longest wait for the PDP.
    pub timeout: Duration,
    /// The longest life of a kept answer.
    pub cache_ttl: Duration,
    /// The most connections to the PDP.
    pub max_connections: u32,
}

/// A block `clickhouse "<id>"` (13.12).
#[derive(Debug, Clone)]
pub struct ClickHouseConfig {
    /// The label of the block: the source id.
    pub id: String,
    /// The label in the page.
    pub label: String,
    /// The HTTP interface.
    pub url: HttpUrl,
    /// The ClickHouse account.
    pub user: String,
    /// The login method of the account and its secret (`auth`).
    pub auth: ClickHouseAuthConfig,
    /// The default database of the queries.
    pub database: String,
    /// The TLS settings, present with an `https` URL: the key `ca_file`, and the name of `server_name` or the host.
    pub tls: Option<TlsConfig>,
    /// The timeouts, the bounds of a result and the pool (13.12).
    pub limits: hune_source::SourceLimits,
    /// The largest expanded SQL.
    pub max_query_size: u64,
    /// The columns that an ad hoc filter of this source can name (4.10c, 13.12). `None`: the key is absent, and no ad hoc
    /// filter applies on this source.
    pub adhoc_columns: Option<Vec<String>>,
}

/// The login method of a block `clickhouse "<id>"`: the key `auth` and the keys of its value (13.12, C23).
#[derive(Debug, Clone)]
pub enum ClickHouseAuthConfig {
    /// `auth = "password"`.
    Password(Secret),
    /// `auth = "user_only"`: the user and no secret.
    UserOnly,
    /// `auth = "client_certificate"`.
    ClientCertificate {
        /// The file of `client_cert_file`.
        cert_file: PathBuf,
        /// The bytes of the file, read and checked at stage 2. A partial read mode gives no bytes.
        cert_pem: Vec<u8>,
        /// The private key of `client_key`: one PEM block `PRIVATE KEY`.
        key: Secret,
    },
}

/// A warning (13.15). It never stops the start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    /// The key of the warning.
    pub key: String,
    /// The message.
    pub message: String,
}

/// One line of the effective configuration (13.20).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveEntry {
    /// The key path, for example `clickhouse "prod".url`.
    pub key: String,
    /// The value in the form of `print-config`: a text in double quotes, `<hidden>` for a
    /// secret.
    pub value: String,
    /// The value as a JSON text, for the start log (13.22). A secret is the JSON string
    /// `"<hidden>"`.
    pub json: String,
    /// The source: `file`, `env:VAR`, `file:/path` or `default`.
    pub source: String,
}

/// Which `_env` and `_file` values a load reads, and which checks of 13.13 it runs (13.18).
///
/// Each mode runs the key table (stage 1) and the contradiction checks of 13.14, except the
/// checks of the values that it does not read. A value that a mode does not read shows as
/// `<not read>` in `LoadedConfig::effective`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadMode {
    /// Read each `_env` and `_file` value, and run each check of 13.13. This is the mode of
    /// `serve`, `check-config` and `print-config`.
    All,
    /// The mode of `copy-store`, `export`, `import` and
    /// `restore`. Read only the `_env` and `_file` values of the block `storage`. Run the
    /// checks of 13.13 for the block `storage` only.
    StoreCommands,
    /// The mode of `import-grafana`. It is the mode `StoreCommands` and also the check of the
    /// labels of the `clickhouse` and `postgres` blocks (13.13). The labels are in the file, so
    /// this mode reads no `_env` or `_file` value of these blocks.
    ImportWrite,
    /// Read no `_env` and no `_file` value. Run each check of 13.13 for the values that are
    /// in the file.
    Nothing,
    /// The mode of `check-files` (13.18, 13.19a). It is the mode `Nothing`, and it also reads no CA file: the command
    /// needs the configuration file and the volumes only, with no secret and no certificate.
    Files,
}

impl ReadMode {
    /// True when the load is complete: it reads each value. Only a complete load can start
    /// the server.
    pub fn is_complete(self) -> bool {
        self == ReadMode::All
    }

    /// The read mode of the engine.
    fn engine(self) -> hclconf::ReadMode<'static> {
        match self {
            ReadMode::All => hclconf::ReadMode::All,
            ReadMode::StoreCommands | ReadMode::ImportWrite => hclconf::ReadMode::Blocks(&["storage"]),
            ReadMode::Nothing | ReadMode::Files => hclconf::ReadMode::None,
        }
    }

    /// True when stage 2 checks the value of this key. It never checks a value that the mode
    /// did not read. Each mode checks the values of the block `alerting`, of its block `postgres` and of the `channel`
    /// blocks that it read (29.12). Only the mode `All` reads the CA file of the channels and the CA file of the block
    /// `alerting.postgres`.
    fn checks_key(self, key: &hclconf::ResolvedKey) -> bool {
        key.is_read()
            && match self {
                ReadMode::All | ReadMode::Nothing | ReadMode::Files => true,
                ReadMode::StoreCommands | ReadMode::ImportWrite => {
                    key.path.starts_with("storage.")
                        || key.path.starts_with("alerting.")
                        || key.path.starts_with("channel.")
                }
            }
    }

    /// True when stage 2 checks the labels of the `clickhouse`, `postgres`, `mongodb`, `kafka`, `prometheus`, `mysql`
    /// and `redis` blocks.
    fn checks_labels(self) -> bool {
        self != ReadMode::StoreCommands
    }

    /// True when stage 2 reads the file system for a path of the file that the process only creates, for example the
    /// parent directory of `alerting.state_path` (C48). Only the mode of `serve`, `check-config` and `print-config`
    /// does: the other modes run where the directory can be absent, for example `check-files` in the build.
    fn checks_paths(self) -> bool {
        self == ReadMode::All
    }

    /// True when stage 2 refuses a `mongodb` block in a build without the driver (8b.2). The modes
    /// that read only the block `storage`, and the labels and kinds of the source blocks, need none.
    fn checks_driver(self) -> bool {
        matches!(self, ReadMode::All | ReadMode::Nothing | ReadMode::Files)
    }

    /// True when stage 2 reads the CA files that the file names in clear (13.13). Only the mode of `check-files` reads
    /// none. The other partial modes skip the CA files of the blocks that they do not use (see `checks_key`), and the
    /// CA files of the channels and of the state database (29.12).
    fn reads_ca_files(self) -> bool {
        self != ReadMode::Files
    }
}

/// True when this build has the MongoDB driver (8b.2). A build without the cargo feature
/// `mongo-driver` has none. A unit test sets the answer for its own thread, and its default is true.
fn has_mongo_driver() -> bool {
    #[cfg(test)]
    {
        test_support::mongo_driver()
    }
    #[cfg(not(test))]
    {
        cfg!(feature = "mongo-driver")
    }
}

/// The result of a successful load.
#[derive(Debug, Clone)]
pub struct LoadedConfig {
    /// The read mode of the load. The server starts only from the mode `ReadMode::All`.
    pub mode: ReadMode,
    /// The typed configuration. With a partial mode, it holds placeholders (see `Config`).
    pub config: Config,
    /// The warnings, in the order of 13.15.
    pub warnings: Vec<Warning>,
    /// The effective configuration, in the order of the key table.
    pub effective: Vec<EffectiveEntry>,
}

/// The text that stands for a secret in `print-config` (13.20).
const HIDDEN_VALUE: &str = "<hidden>";

/// The keys that have a default value (13.7): each can be absent, and the default applies. The effective
/// configuration shows the default with the source `default`. A row is the key, the default and the key that
/// the entry follows in the key table. The defaults of the repeat keys are the constants of `hune-core`. The defaults of
/// `server.transform_max_cells`, `server.list_filters_min_dashboards` and `server.lookup_max_keys` are constants of the
/// key table: no other code owns these values.
fn defaulted_keys() -> [(&'static str, String, &'static str); 8] {
    [
        ("server.query_inspect", "false".to_string(), "server.export"),
        ("server.repeat_max_per_panel", hune_core::limits::MAX_REPEAT_PER_PANEL.to_string(), "server.query_inspect"),
        (
            "server.repeat_max_per_section",
            hune_core::limits::MAX_REPEAT_PER_SECTION.to_string(),
            "server.repeat_max_per_panel",
        ),
        (
            "server.repeat_max_per_dashboard",
            hune_core::limits::MAX_REPEAT_PER_DASHBOARD.to_string(),
            "server.repeat_max_per_section",
        ),
        ("server.compress_static", "true".to_string(), "server.repeat_max_per_dashboard"),
        ("server.transform_max_cells", keys::TRANSFORM_MAX_CELLS_DEFAULT.to_string(), "server.compress_static"),
        (
            "server.list_filters_min_dashboards",
            keys::LIST_FILTERS_MIN_DEFAULT.to_string(),
            "server.transform_max_cells",
        ),
        ("server.lookup_max_keys", keys::LOOKUP_MAX_KEYS_DEFAULT.to_string(), "server.list_filters_min_dashboards"),
    ]
}
const DEFAULT_SOURCE: &str = "default";
/// The blocks of a Hune database. `print-config` gives each one the derived line `<block>.schema_version` with the
/// schema number of the binary (13.20, 29.10). The line is not a key.
const DATABASE_BLOCKS: [&str; 2] = ["storage.postgres", "alerting.postgres"];

fn effective_entries(checked: &hclconf::Checked, stage: &stage2::Stage2) -> Vec<EffectiveEntry> {
    let mut entries = effective_of_keys(checked, stage);
    for (key, value, after) in defaulted_keys() {
        if checked.get(key).is_none() {
            // The entry goes after the key before it in the key table.
            let at = entries.iter().position(|e| e.key == after).map_or(entries.len(), |i| i + 1);
            entries.insert(
                at,
                EffectiveEntry { key: key.to_string(), json: value.clone(), value, source: DEFAULT_SOURCE.to_string() },
            );
        }
    }
    // The default of `alerting.state_path` (26.1b): a writable volume with the module on, no key and no block
    // `alerting.postgres`. The entry goes after the last key of the block `alerting` before the block `postgres`.
    if let Some(path) = default_state_path(checked) {
        let text = hclconf::value::json_string(&path.display().to_string());
        let after = if checked.get("alerting.ca_file").is_some() { "alerting.ca_file" } else { "alerting.public_url" };
        let at = entries.iter().position(|e| e.key == after).map_or(entries.len(), |i| i + 1);
        entries.insert(
            at,
            EffectiveEntry {
                key: "alerting.state_path".to_string(),
                value: text.clone(),
                json: text,
                source: DEFAULT_SOURCE.to_string(),
            },
        );
    }
    derived_link_entries(checked, stage, &mut entries);
    // The derived line of 13.20: the value of `img-src` with the tile source, after the last key of the block `geomap`.
    // It is not a key: the file cannot set it.
    if let Some(tile) = &stage.geomap_tile {
        let text = hclconf::value::json_string(&format!("{} {}", geomap::IMG_SRC_BASE, tile.csp_source()));
        let at = entries.iter().position(|e| e.key == "geomap.max_zoom").map_or(entries.len(), |i| i + 1);
        entries.insert(
            at,
            EffectiveEntry {
                key: "geomap.img_src".to_string(),
                value: text.clone(),
                json: text,
                source: "derived".to_string(),
            },
        );
    }
    // The derived line of 13.20 and 29.10: the schema number of this binary, after the last key of the block
    // `storage.postgres` and after the last key of the block `alerting.postgres`. It is not a key: the file cannot set
    // it. No line is made for a block that the file does not have.
    for block in DATABASE_BLOCKS {
        let prefix = format!("{block}.");
        if let Some(at) = entries.iter().rposition(|e| e.key.starts_with(&prefix)) {
            let number = hune_store::SCHEMA_VERSION.to_string();
            entries.insert(
                at + 1,
                EffectiveEntry {
                    key: format!("{block}.schema_version"),
                    value: number.clone(),
                    json: number,
                    source: "derived".to_string(),
                },
            );
        }
    }
    entries
}

/// The links with a key `ca_file` and an optional key `server_name` (A2): the path of the block, and the attribute that
/// holds the host (`host`, or `url` for a link that the scheme of its URL decides).
const SERVER_NAME_LINKS: [(&str, &str); 5] = [
    ("storage.postgres", "host"),
    ("alerting.postgres", "host"),
    ("postgres", "host"),
    ("clickhouse", "url"),
    ("prometheus", "url"),
];

/// The line of an entry with the source `default`: a key that the file leaves out and whose value follows from another
/// key (13.7).
fn default_entry(key: String, value: String, json: String) -> EffectiveEntry {
    EffectiveEntry { key, value, json, source: DEFAULT_SOURCE.to_string() }
}

/// Insert `entry` after the entry with the key `after`, or at the end.
fn insert_after(entries: &mut Vec<EffectiveEntry>, after: &str, entry: EffectiveEntry) {
    let at = entries.iter().position(|e| e.key == after).map_or(entries.len(), |i| i + 1);
    entries.insert(at, entry);
}

/// The lines of the values that follow from other keys (A2, B6), with the source `default`: the name of the certificate
/// of a link with TLS and no `server_name` (the host of the link), and the keys of the owner connection of a Hune database
/// (the host and the port of the database, and without the block `owner`, the role of `serve` and twice the schema lock
/// timeout).
fn derived_link_entries(checked: &hclconf::Checked, stage: &stage2::Stage2, entries: &mut Vec<EffectiveEntry>) {
    use hclconf::Value;
    let quote = hclconf::value::json_string;
    for key in checked.keys().iter().filter(|k| k.path.ends_with(".ca_file")) {
        let Some(&(prefix, host_attr)) = SERVER_NAME_LINKS.iter().find(|(p, _)| key.path == format!("{p}.ca_file"))
        else {
            continue;
        };
        let sibling = |name: &str| format!("{}{name}", key.display.trim_end_matches("ca_file"));
        let name_display = sibling("server_name");
        if entries.iter().any(|e| e.key == name_display) {
            continue;
        }
        let host = if host_attr == "url" {
            stage.urls.get(&sibling("url")).map(|(u, _)| u.host.clone())
        } else {
            let path = format!("{prefix}.{host_attr}");
            let host = match &key.label {
                Some(label) => checked.get_in(label, &path),
                None => checked.get(&path),
            };
            match host.map(|k| &k.value) {
                Some(Value::Str(host)) => Some(host.clone()),
                _ => None,
            }
        };
        if let Some(host) = host {
            let text = quote(&host);
            insert_after(entries, &key.display, default_entry(name_display, text.clone(), text));
        }
    }
    for block in DATABASE_BLOCKS {
        if !checked.has_block(block) {
            continue;
        }
        let path = |name: &str| format!("{block}.{name}");
        let (Some(Value::Str(host)), Some(Value::Int(port))) =
            (checked.get(&path("host")).map(|k| &k.value), checked.get(&path("port")).map(|k| &k.value))
        else {
            continue;
        };
        let (host, port) = (quote(host), port.to_string());
        if checked.has_block(&path("owner")) {
            // The block gives the role. The host and the port that the file leaves out are those of the database.
            for (name, value) in [("host", &host), ("port", &port)] {
                if checked.get(&path(&format!("owner.{name}"))).is_none() {
                    let at = entries.iter().position(|e| e.key == path("owner.user")).unwrap_or(entries.len());
                    entries.insert(at, default_entry(path(&format!("owner.{name}")), value.clone(), value.clone()));
                }
            }
            continue;
        }
        let (Some(Value::Str(user)), Some(Value::DurationMs(lock))) =
            (checked.get(&path("user")).map(|k| &k.value), checked.get(&path("schema_lock_timeout")).map(|k| &k.value))
        else {
            continue;
        };
        let user = quote(user);
        let timeout = quote(&hclconf::value::format_duration(lock.saturating_mul(2)));
        let hidden = format!("\"{HIDDEN_VALUE}\"");
        let prefix = format!("{block}.");
        let at = entries.iter().rposition(|e| e.key.starts_with(&prefix)).map_or(entries.len(), |i| i + 1);
        let derived = [
            ("owner.host", host.clone(), host),
            ("owner.port", port.clone(), port),
            ("owner.user", user.clone(), user),
            ("owner.password", HIDDEN_VALUE.to_string(), hidden),
            ("owner.statement_timeout", timeout.clone(), timeout),
        ];
        for (offset, (name, value, json)) in derived.into_iter().enumerate() {
            entries.insert(at + offset, default_entry(path(name), value, json));
        }
    }
}

/// The default file of the state of the alerts (26.1b): `<storage.volume.path>/.hune/state.sqlite3`. It applies when the
/// module is on, the store is a writable volume, and the file has neither `alerting.state_path` nor the block
/// `alerting.postgres`. `None` otherwise.
fn default_state_path(checked: &hclconf::Checked) -> Option<PathBuf> {
    let on = matches!(checked.get("alerting.enabled").map(|k| &k.value), Some(hclconf::Value::Bool(true)));
    let writable = matches!(checked.get("storage.read_only").map(|k| &k.value), Some(hclconf::Value::Bool(false)));
    if !on || !writable || checked.get("alerting.state_path").is_some() || checked.has_block("alerting.postgres") {
        return None;
    }
    match &checked.get("storage.volume.path")?.value {
        hclconf::Value::Str(path) => Some(PathBuf::from(path).join(VOLUME_STATE_FILE)),
        _ => None,
    }
}

fn effective_of_keys(checked: &hclconf::Checked, stage: &stage2::Stage2) -> Vec<EffectiveEntry> {
    checked
        .keys()
        .iter()
        .map(|key| {
            let (value, json) = if !key.is_read() {
                let text = key.value.print();
                (text.clone(), hclconf::value::json_string(&text))
            } else if key.secret || (key.path == "channel.url" && key.source != hclconf::Source::File) {
                // `channel.url` can hold a token: a value of `url_env` or `url_file` shows as hidden (13.20).
                (HIDDEN_VALUE.to_string(), format!("\"{HIDDEN_VALUE}\""))
            } else if key.path == "mongodb.uri" {
                // The URI with its secret parts hidden, for each form (13.20). The text of the engine is never shown.
                let text = hclconf::value::json_string(&hune_source::mongo_uri::hide_secrets(match &key.value {
                    hclconf::Value::Str(s) => s,
                    _ => "",
                }));
                (text.clone(), text)
            } else if key.path == "access.identity.public_keys" {
                let items: Vec<String> =
                    stage.public_keys.iter().map(|k| hclconf::value::json_string(&k.display())).collect();
                let list = format!("[{}]", items.join(", "));
                (list.clone(), list)
            } else {
                let printed = key.value.print();
                (printed.clone(), printed)
            };
            EffectiveEntry { key: key.display.clone(), value, json, source: key.source.text() }
        })
        .collect()
}

/// Read the file, check it in three stages (13.19) and build the typed configuration.
///
/// Stage 1 checks the file against the key table, the forms and the reads of `_env` and
/// `_file`. Stage 2 checks the values (13.13). Stage 3 checks the contradictions. A stage
/// runs only when the stage before it has no error. The error list is the list of the first
/// stage that fails.
pub fn load(path: &Path, env: &CapturedEnvironment) -> Result<LoadedConfig, Vec<ConfigError>> {
    load_with(path, env, ReadMode::All)
}

/// Like `load`, with a read mode (13.18). A mode other than `ReadMode::All` reads only some
/// `_env` and `_file` values and runs only some checks of 13.13: see `ReadMode`. The typed
/// `Config` of such a load has placeholders for the values that it did not read. The server
/// MUST NEVER start from it.
pub fn load_with(path: &Path, env: &CapturedEnvironment, mode: ReadMode) -> Result<LoadedConfig, Vec<ConfigError>> {
    let checked = hclconf::check_file_with(path, &keys::SCHEMA, env, mode.engine())?;
    let stage = stage2::run(&checked, mode)?;
    let contradictions = rules::contradictions(&checked, &stage);
    if !contradictions.is_empty() {
        return Err(hclconf::error::limit_errors(contradictions));
    }
    let warnings = rules::warnings(&checked, &stage);
    let config = typed::build(&checked, &stage, !mode.is_complete())?;
    let effective = effective_entries(&checked, &stage);
    Ok(LoadedConfig { mode, config, warnings, effective })
}

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;
