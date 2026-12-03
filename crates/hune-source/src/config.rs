// SPDX-License-Identifier: MIT OR Apache-2.0
//! The configuration of one ClickHouse source. The binary builds it from its own types.
//!
//! The crate does not depend on the configuration types of the binary (3.3, rule 3).

use std::fmt;
use std::time::Duration;

use hune_core::ids::SourceId;
use hune_core::mongo::ReadPreference;

/// The TLS settings of an `https` source (8.6).
#[derive(Clone, PartialEq, Eq)]
pub struct SourceTls {
    /// The PEM bytes of the CA certificates. They are the only trust roots.
    pub ca_pem: Vec<u8>,
    /// The name that the certificate MUST hold. Hune also sends it in SNI.
    pub server_name: String,
}

impl fmt::Debug for SourceTls {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SourceTls")
            .field("ca_pem_bytes", &self.ca_pem.len())
            .field("server_name", &self.server_name)
            .finish()
    }
}

/// The client certificate of a ClickHouse source with `auth = "client_certificate"` (8.6).
#[derive(Clone, PartialEq, Eq)]
pub struct ClientIdentity {
    /// The PEM bytes of `client_cert_file`: the client certificate first, then its chain.
    pub cert_pem: Vec<u8>,
    /// The PEM bytes of the private key: one block `PRIVATE KEY` (PKCS #8). The crate never logs it and never shows
    /// it in an error.
    pub key_pem: Vec<u8>,
}

impl fmt::Debug for ClientIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientIdentity")
            .field("cert_pem_bytes", &self.cert_pem.len())
            .field("key_pem", &"(hidden)")
            .finish()
    }
}

/// The login method of a ClickHouse source: the key `auth` (8.2, 8.3).
#[derive(Clone, PartialEq, Eq)]
pub enum ClickHouseAuth {
    /// `auth = "password"`: the headers `X-ClickHouse-User` and `X-ClickHouse-Key`. The crate never logs the password
    /// and never shows it in an error.
    Password(String),
    /// `auth = "client_certificate"`: the certificate in the TLS handshake, and the headers `X-ClickHouse-User` and
    /// `X-ClickHouse-SSL-Certificate-Auth: on`.
    ClientCertificate(ClientIdentity),
    /// `auth = "user_only"`: the header `X-ClickHouse-User` and nothing else. The account has no password, and
    /// ClickHouse limits its login by the networks of the user.
    UserOnly,
}

impl fmt::Debug for ClickHouseAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ClickHouseAuth::Password(_) => f.write_str("Password((hidden))"),
            ClickHouseAuth::ClientCertificate(id) => f.debug_tuple("ClientCertificate").field(id).finish(),
            ClickHouseAuth::UserOnly => f.write_str("UserOnly"),
        }
    }
}

/// The settings of one `clickhouse "<id>"` block (8.2, 13.12).
#[derive(Clone)]
pub struct ClickHouseSourceConfig {
    /// The id of the block.
    pub id: SourceId,
    /// The label for the page.
    pub label: String,
    /// True for the scheme `https`.
    pub https: bool,
    /// The host of the URL.
    pub host: String,
    /// The port of the URL.
    pub port: u16,
    /// The user name. Hune sends it with each login method (8.3).
    pub user: String,
    /// The login method and its secret.
    pub auth: ClickHouseAuth,
    /// The default database of the queries.
    pub database: String,
    /// The TLS settings. They are necessary for `https` and forbidden for `http`.
    pub tls: Option<SourceTls>,
    /// The time to connect and to do the TLS handshake.
    pub connect_timeout: Duration,
    /// The time limit of a query. The probe does not use it.
    pub max_execution_time: Duration,
    /// The row limit of a result. The probe uses it.
    pub max_result_rows: u64,
    /// The byte limit of a result.
    pub max_result_bytes: u64,
    /// The size limit of the SQL.
    pub max_query_size: u64,
    /// The most queries at one time on the source.
    pub max_concurrent: u32,
    /// The longest wait for a place (8.8).
    pub queue_wait: Duration,
    /// The most queries at one time for one subject. `None` in mode `open`.
    pub max_concurrent_per_subject: Option<u32>,
}

impl fmt::Debug for ClickHouseSourceConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClickHouseSourceConfig")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("https", &self.https)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("user", &self.user)
            .field("auth", &self.auth)
            .field("database", &self.database)
            .field("tls", &self.tls)
            .field("connect_timeout", &self.connect_timeout)
            .field("max_execution_time", &self.max_execution_time)
            .field("max_result_rows", &self.max_result_rows)
            .field("max_result_bytes", &self.max_result_bytes)
            .field("max_query_size", &self.max_query_size)
            .field("max_concurrent", &self.max_concurrent)
            .field("queue_wait", &self.queue_wait)
            .field("max_concurrent_per_subject", &self.max_concurrent_per_subject)
            .finish()
    }
}

/// The `sslmode` of a `postgres "<id>"` block (13.12a, 8a.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PostgresSslMode {
    /// TLS 1.2 or 1.3, with the check of the certificate and of the name.
    VerifyFull,
    /// No TLS.
    Disable,
}

impl PostgresSslMode {
    /// Gives the mode as the text of the configuration.
    pub fn as_str(self) -> &'static str {
        match self {
            PostgresSslMode::VerifyFull => "verify-full",
            PostgresSslMode::Disable => "disable",
        }
    }
}

/// The settings of one `postgres "<id>"` block (8a.2, 13.12a).
///
/// The binary builds this value from its own configuration types. The crate does not read the file.
/// The binary has checked each range of 13.12a before it builds the value, so the crate does not
/// check them again.
#[derive(Clone)]
pub struct PostgresSourceConfig {
    /// The id of the block.
    pub id: SourceId,
    /// The label for the page.
    pub label: String,
    /// The one host that Hune connects to (8a.4). A DNS name or an IP address.
    pub host: String,
    /// The port of the host.
    pub port: u16,
    /// The database of the connection.
    pub database: String,
    /// The name of the read-only role (8a.13).
    pub user: String,
    /// The password. The crate never logs it and never shows it in an error.
    pub password: String,
    /// The names of the session `search_path`: 1 to 8 names (8a.4).
    pub search_path: Vec<String>,
    /// The mode of TLS.
    pub sslmode: PostgresSslMode,
    /// The TLS settings. They are necessary for `verify-full` and forbidden for `disable`.
    pub tls: Option<SourceTls>,
    /// The time for the connection, TLS, login and setup check (8a.4).
    pub connect_timeout: Duration,
    /// The time limit of a query, in whole seconds.
    pub max_execution_time: Duration,
    /// The row limit of a result.
    pub max_result_rows: u64,
    /// The byte limit of a result.
    pub max_result_bytes: u64,
    /// The size limit of the SQL.
    pub max_query_size: u64,
    /// The most queries at one time on the source, and the size of its pool (8a.9).
    pub max_concurrent: u32,
    /// The longest wait for a place (8a.10).
    pub queue_wait: Duration,
    /// The most queries at one time for one subject. `None` in mode `open`.
    pub max_concurrent_per_subject: Option<u32>,
}

impl fmt::Debug for PostgresSourceConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PostgresSourceConfig")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("database", &self.database)
            .field("user", &self.user)
            .field("password", &"(hidden)")
            .field("search_path", &self.search_path)
            .field("sslmode", &self.sslmode)
            .field("tls", &self.tls)
            .field("connect_timeout", &self.connect_timeout)
            .field("max_execution_time", &self.max_execution_time)
            .field("max_result_rows", &self.max_result_rows)
            .field("max_result_bytes", &self.max_result_bytes)
            .field("max_query_size", &self.max_query_size)
            .field("max_concurrent", &self.max_concurrent)
            .field("queue_wait", &self.queue_wait)
            .field("max_concurrent_per_subject", &self.max_concurrent_per_subject)
            .finish()
    }
}

/// One host of a MongoDB URI (8b.4): a DNS name or an IP address with its port, or the path of a Unix socket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MongoHost {
    /// The host: a DNS name or an IP address, with no brackets. For a Unix socket, the absolute path of the socket.
    pub host: String,
    /// The port: the port of the URI, or 27017 when the URI gives none. 0 for a Unix socket.
    pub port: u16,
}

impl MongoHost {
    /// True for the path of a Unix socket.
    pub fn is_socket(&self) -> bool {
        self.host.starts_with('/')
    }
}

/// The login of a MongoDB URI (8b.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MongoMechanism {
    /// A user name and no `authMechanism`: the driver asks the server and uses SCRAM-SHA-256 or SCRAM-SHA-1.
    Negotiated,
    /// `authMechanism=SCRAM-SHA-1`.
    ScramSha1,
    /// `authMechanism=SCRAM-SHA-256`.
    ScramSha256,
    /// `authMechanism=MONGODB-X509`: the client certificate of `tlsCertificateKeyFile`.
    X509,
    /// `authMechanism=PLAIN`: the password in clear text inside the link.
    Plain,
}

/// The MongoDB connection string of the key `uri` of a block (8b.4, 13.12b), with the facts that Hune reads from it.
///
/// The parser of the driver makes this value at start (`parse_mongo_uri` of the driver module). The text can hold a
/// password, so the type never shows it: `Debug` gives the hidden form of 13.20, and only [`MongoUri::expose`] gives
/// the text, for the driver.
#[derive(Clone, PartialEq, Eq)]
pub struct MongoUri {
    /// The text of the URI, as the configuration gives it.
    text: String,
    /// The text with its secret parts hidden (13.20).
    hidden: String,
    /// The hosts of the URI, in its order.
    pub hosts: Vec<MongoHost>,
    /// `directConnection=true`.
    pub direct_connection: bool,
    /// The value of `replicaSet`.
    pub replica_set: Option<String>,
    /// `loadBalanced=true`.
    pub load_balanced: bool,
    /// True when the link uses TLS.
    pub tls: bool,
    /// The option that turns off the check of the certificate: `tlsInsecure` or `tlsAllowInvalidCertificates`, with
    /// the value `true` (W16). `None` when the driver checks the certificate.
    pub tls_insecure: Option<&'static str>,
    /// The path of `tlsCAFile`: an absolute path.
    pub tls_ca_file: Option<std::path::PathBuf>,
    /// The path of `tlsCertificateKeyFile`: an absolute path.
    pub tls_certificate_key_file: Option<std::path::PathBuf>,
    /// The login.
    pub mechanism: MongoMechanism,
    /// The user name. `None` for MONGODB-X509 with no user name: the server takes the user from the certificate.
    pub user: Option<String>,
    /// The database of the login: `authSource`, or the default of the driver (8b.4).
    pub auth_source: String,
    /// The value of `connectTimeoutMS` (C49).
    pub connect_timeout: Option<Duration>,
    /// The value of `serverSelectionTimeoutMS` (C49).
    pub server_selection_timeout: Option<Duration>,
}

impl MongoUri {
    /// Wraps a URI text with no facts: no host, no TLS, a negotiated login with no user and the database `admin`. The
    /// parser of the driver module fills the facts. A unit test that uses a fake client fills them itself.
    pub fn with_text(text: String) -> MongoUri {
        let hidden = crate::mongo::uri::hide_secrets(&text);
        MongoUri {
            text,
            hidden,
            hosts: Vec::new(),
            direct_connection: false,
            replica_set: None,
            load_balanced: false,
            tls: false,
            tls_insecure: None,
            tls_ca_file: None,
            tls_certificate_key_file: None,
            mechanism: MongoMechanism::Negotiated,
            user: None,
            auth_source: "admin".to_owned(),
            connect_timeout: None,
            server_selection_timeout: None,
        }
    }

    /// The text of the URI. It can hold a password: only the driver reads it, and nothing logs it.
    pub fn expose(&self) -> &str {
        &self.text
    }

    /// The text with its secret parts hidden (13.20). `print-config`, the logs and the errors show this text.
    pub fn hidden(&self) -> &str {
        &self.hidden
    }
}

impl fmt::Debug for MongoUri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MongoUri")
            .field("uri", &self.hidden)
            .field("hosts", &self.hosts)
            .field("direct_connection", &self.direct_connection)
            .field("replica_set", &self.replica_set)
            .field("load_balanced", &self.load_balanced)
            .field("tls", &self.tls)
            .field("tls_insecure", &self.tls_insecure)
            .field("tls_ca_file", &self.tls_ca_file)
            .field("tls_certificate_key_file", &self.tls_certificate_key_file)
            .field("mechanism", &self.mechanism)
            .field("user", &self.user)
            .field("auth_source", &self.auth_source)
            .field("connect_timeout", &self.connect_timeout)
            .field("server_selection_timeout", &self.server_selection_timeout)
            .finish()
    }
}

/// The settings of one `mongodb "<id>"` block (8b.2, 13.12b).
///
/// The binary builds this value from its own configuration types. The crate does not read the file. The binary has
/// checked each range of 13.12b and each rule of the URI (13.13) before it builds the value.
#[derive(Clone)]
pub struct MongoSourceConfig {
    /// The id of the block.
    pub id: SourceId,
    /// The label for the page.
    pub label: String,
    /// The connection string (8b.4).
    pub uri: MongoUri,
    /// The bytes of the file of `tlsCAFile`, read and checked at start. The driver reads the file again, and it refuses
    /// a file that no longer holds these bytes (8b.4). `None` when the URI has no `tlsCAFile`.
    pub tls_ca_pem: Option<Vec<u8>>,
    /// The bytes of the file of `tlsCertificateKeyFile`, with the same rule. They hold a private key: nothing logs them.
    pub tls_certificate_key_pem: Option<Vec<u8>>,
    /// The databases that a query can read: 1 to 8 names (7.33). The first one is the default.
    pub databases: Vec<String>,
    /// The collections that a query can name: 1 to 64 names (7.33).
    pub collections: Vec<String>,
    /// The read preference of each command (8b.5).
    pub read_preference: ReadPreference,
    /// The time for the connection, TLS, login and server selection (8b.4).
    pub connect_timeout: Duration,
    /// The time limit of a query, in whole seconds.
    pub max_execution_time: Duration,
    /// The row limit of a result.
    pub max_result_rows: u64,
    /// The byte limit of a result.
    pub max_result_bytes: u64,
    /// The size limit of the expanded command, in BSON bytes.
    pub max_query_size: u64,
    /// The most queries at one time on the source.
    pub max_concurrent: u32,
    /// The longest wait for a place (8b.9).
    pub queue_wait: Duration,
    /// The most queries at one time for one subject. `None` in mode `open`.
    pub max_concurrent_per_subject: Option<u32>,
}

impl fmt::Debug for MongoSourceConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MongoSourceConfig")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("uri", &self.uri)
            .field("tls_ca_pem_bytes", &self.tls_ca_pem.as_ref().map(Vec::len))
            .field("tls_certificate_key_pem", &self.tls_certificate_key_pem.as_ref().map(|_| "(hidden)"))
            .field("databases", &self.databases)
            .field("collections", &self.collections)
            .field("read_preference", &self.read_preference)
            .field("connect_timeout", &self.connect_timeout)
            .field("max_execution_time", &self.max_execution_time)
            .field("max_result_rows", &self.max_result_rows)
            .field("max_result_bytes", &self.max_result_bytes)
            .field("max_query_size", &self.max_query_size)
            .field("max_concurrent", &self.max_concurrent)
            .field("queue_wait", &self.queue_wait)
            .field("max_concurrent_per_subject", &self.max_concurrent_per_subject)
            .finish()
    }
}

/// One item of the key `brokers` of a `kafka "<id>"` block (13.12d): the text `host:port`, split.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KafkaBroker {
    /// The host: a DNS name or an IP address. An IPv6 address has no brackets here.
    pub host: String,
    /// The port.
    pub port: u16,
}

/// The `tls_mode` of a `kafka "<id>"` block (13.12d, 8c.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KafkaTlsMode {
    /// TLS 1.2 or 1.3, with the check of the certificate and of the host name of each broker.
    VerifyFull,
    /// No TLS.
    Disable,
}

impl KafkaTlsMode {
    /// Gives the mode as the text of the configuration.
    pub fn as_str(self) -> &'static str {
        match self {
            KafkaTlsMode::VerifyFull => "verify-full",
            KafkaTlsMode::Disable => "disable",
        }
    }
}

/// The key `sasl_mechanism` of a `kafka "<id>"` block (13.12d, 8c.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KafkaSaslMechanism {
    /// No login.
    None,
    /// PLAIN (RFC 4616), over TLS only (C44).
    Plain,
    /// SCRAM-SHA-256 (RFC 7677).
    ScramSha256,
    /// SCRAM-SHA-512.
    ScramSha512,
}

impl KafkaSaslMechanism {
    /// Gives the mechanism as the text of the configuration.
    pub fn as_str(self) -> &'static str {
        match self {
            KafkaSaslMechanism::None => "none",
            KafkaSaslMechanism::Plain => "plain",
            KafkaSaslMechanism::ScramSha256 => "scram-sha-256",
            KafkaSaslMechanism::ScramSha512 => "scram-sha-512",
        }
    }

    /// Gives the name of the mechanism in the SaslHandshake request (8c.4), or `None` for no login.
    pub fn wire_name(self) -> Option<&'static str> {
        match self {
            KafkaSaslMechanism::None => None,
            KafkaSaslMechanism::Plain => Some("PLAIN"),
            KafkaSaslMechanism::ScramSha256 => Some("SCRAM-SHA-256"),
            KafkaSaslMechanism::ScramSha512 => Some("SCRAM-SHA-512"),
        }
    }
}

/// The key `isolation` of a `kafka "<id>"` block (13.12d, 8c.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KafkaIsolation {
    /// `read_committed`: the isolation level 1. The end offset is the last stable offset.
    ReadCommitted,
    /// `read_uncommitted`: the isolation level 0. The end offset is the high watermark.
    ReadUncommitted,
}

impl KafkaIsolation {
    /// Gives the value as the text of the configuration.
    pub fn as_str(self) -> &'static str {
        match self {
            KafkaIsolation::ReadCommitted => "read_committed",
            KafkaIsolation::ReadUncommitted => "read_uncommitted",
        }
    }

    /// Gives the isolation level of the requests ListOffsets and Fetch (8c.5).
    pub fn level(self) -> i8 {
        match self {
            KafkaIsolation::ReadCommitted => 1,
            KafkaIsolation::ReadUncommitted => 0,
        }
    }
}

/// The settings of one `kafka "<id>"` block (8c.2, 13.12d).
///
/// The binary builds this value from its own configuration types. The crate does not read the file.
/// The binary has checked each range of 13.12d and the contradictions C39 to C45 before it builds the value.
#[derive(Clone)]
pub struct KafkaSourceConfig {
    /// The id of the block.
    pub id: SourceId,
    /// The label for the page.
    pub label: String,
    /// The brokers, all of them: 1 to 64 (8c.4). Hune connects to no other host.
    pub brokers: Vec<KafkaBroker>,
    /// The mode of TLS.
    pub tls_mode: KafkaTlsMode,
    /// The PEM bytes of the CA certificates: necessary for `verify-full`, `None` for `disable`.
    pub tls_ca_pem: Option<Vec<u8>>,
    /// The SASL mechanism.
    pub sasl_mechanism: KafkaSaslMechanism,
    /// The user name: `Some` exactly when the mechanism is not `None` (C43).
    pub user: Option<String>,
    /// The password: `Some` exactly when the mechanism is not `None`. The crate never logs it and never
    /// shows it in an error.
    pub password: Option<String>,
    /// The client id of each request (8c.12).
    pub client_id: String,
    /// The topics that a query can read: 1 to 256 names (7.44).
    pub topics: Vec<String>,
    /// The groups that a query `lag` can read (7.44). `None` when the key is absent.
    pub groups: Option<Vec<String>>,
    /// The isolation level of ListOffsets and Fetch.
    pub isolation: KafkaIsolation,
    /// The time for the connection, TLS, ApiVersions and the login of one broker (8c.4).
    pub connect_timeout: Duration,
    /// The deadline of a query, in whole seconds (8c.8).
    pub max_execution_time: Duration,
    /// The row limit of a result.
    pub max_result_rows: u64,
    /// The byte limit of a result.
    pub max_result_bytes: u64,
    /// The most offsets in the ranges of one query `messages` (7.41).
    pub max_scan_offsets: u64,
    /// The most bytes of fetch answers and decompressed batches of one query (8c.7).
    pub max_fetch_bytes: u64,
    /// The largest batch, compressed or decompressed (8c.7).
    pub max_batch_bytes: u64,
    /// The most partitions that one query reads (8c.7).
    pub max_partitions: u32,
    /// The most queries at one time on the source.
    pub max_concurrent: u32,
    /// The longest wait for a place (8c.11).
    pub queue_wait: Duration,
    /// The most queries at one time for one subject. `None` in mode `open`.
    pub max_concurrent_per_subject: Option<u32>,
}

impl fmt::Debug for KafkaSourceConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KafkaSourceConfig")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("brokers", &self.brokers)
            .field("tls_mode", &self.tls_mode)
            .field("tls_ca_pem_bytes", &self.tls_ca_pem.as_ref().map(Vec::len))
            .field("sasl_mechanism", &self.sasl_mechanism)
            .field("user", &self.user)
            .field("password", &self.password.as_ref().map(|_| "(hidden)"))
            .field("client_id", &self.client_id)
            .field("topics", &self.topics)
            .field("groups", &self.groups)
            .field("isolation", &self.isolation)
            .field("connect_timeout", &self.connect_timeout)
            .field("max_execution_time", &self.max_execution_time)
            .field("max_result_rows", &self.max_result_rows)
            .field("max_result_bytes", &self.max_result_bytes)
            .field("max_scan_offsets", &self.max_scan_offsets)
            .field("max_fetch_bytes", &self.max_fetch_bytes)
            .field("max_batch_bytes", &self.max_batch_bytes)
            .field("max_partitions", &self.max_partitions)
            .field("max_concurrent", &self.max_concurrent)
            .field("queue_wait", &self.queue_wait)
            .field("max_concurrent_per_subject", &self.max_concurrent_per_subject)
            .finish()
    }
}

/// The credential of a `prometheus` source (8d.4, 13.12p). The secrets never show in `Debug` or in an error.
#[derive(Clone, PartialEq, Eq)]
pub enum PromAuth {
    /// `auth = "none"`: no header `Authorization`.
    None,
    /// `auth = "basic"`: RFC 7617, UTF-8.
    Basic {
        /// The user. It holds no `:` (13.12p).
        user: String,
        /// The password.
        password: String,
    },
    /// `auth = "bearer"`: RFC 6750.
    Bearer {
        /// The token, of the characters of RFC 6750 (13.13).
        token: String,
    },
}

impl fmt::Debug for PromAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PromAuth::None => f.write_str("None"),
            PromAuth::Basic { user, .. } => {
                f.debug_struct("Basic").field("user", user).field("password", &"(hidden)").finish()
            }
            PromAuth::Bearer { .. } => f.debug_struct("Bearer").field("token", &"(hidden)").finish(),
        }
    }
}

/// The key `flags_check` of a `prometheus` block (8d.11, 13.12p).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromFlagsCheck {
    /// `required`: the probe reads the request `flags` of 8d.5 and refuses a write route (check P2).
    Required,
    /// `none`: the probe does not read the flags (warning W13).
    None,
}

/// The one optional custom header of a `prometheus` block (8d.4, 13.12p). The value is a secret.
#[derive(Clone, PartialEq, Eq)]
pub struct PromHeader {
    /// The header name, a token of RFC 9110 that 13.13 accepts.
    pub name: String,
    /// The header value: visible ASCII and spaces, no space at either end.
    pub value: String,
}

impl fmt::Debug for PromHeader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PromHeader").field("name", &self.name).field("value", &"(hidden)").finish()
    }
}

/// The settings of one `prometheus "<id>"` block (8d.2, 13.12p).
#[derive(Clone)]
pub struct PromSourceConfig {
    /// The id of the block.
    pub id: SourceId,
    /// The label for the page.
    pub label: String,
    /// True for the scheme `https`.
    pub https: bool,
    /// The host of the URL.
    pub host: String,
    /// The port of the URL: the port of the text, or 80 or 443.
    pub port: u16,
    /// The path prefix of the URL: empty, or `/seg1/seg2` with no `/` at the end (13.13).
    pub path_prefix: String,
    /// The TLS settings. They are necessary for `https` and forbidden for `http` (C60).
    pub tls: Option<SourceTls>,
    /// The credential of each request.
    pub auth: PromAuth,
    /// The one optional custom header.
    pub header: Option<PromHeader>,
    /// The key `scrape_interval` (7.51, 7.54).
    pub scrape_interval: Duration,
    /// The key `flags_check` (8d.11).
    pub flags_check: PromFlagsCheck,
    /// The time to connect and to do the TLS handshake.
    pub connect_timeout: Duration,
    /// The time limit of a query, in whole seconds (8d.7).
    pub max_execution_time: Duration,
    /// The row limit of a result (8d.6).
    pub max_result_rows: u64,
    /// The byte limit of an answer and of a frame (8d.6).
    pub max_result_bytes: u64,
    /// The series limit of an answer (8d.6).
    pub max_series: u32,
    /// The size limit of the final PromQL text (7.55).
    pub max_query_size: u64,
    /// The most queries at one time on the source.
    pub max_concurrent: u32,
    /// The longest wait for a place (8.8).
    pub queue_wait: Duration,
    /// The most queries at one time for one subject. `None` in mode `open`.
    pub max_concurrent_per_subject: Option<u32>,
}

impl fmt::Debug for PromSourceConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PromSourceConfig")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("https", &self.https)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("path_prefix", &self.path_prefix)
            .field("tls", &self.tls)
            .field("auth", &self.auth)
            .field("header", &self.header)
            .field("scrape_interval", &self.scrape_interval)
            .field("flags_check", &self.flags_check)
            .field("connect_timeout", &self.connect_timeout)
            .field("max_execution_time", &self.max_execution_time)
            .field("max_result_rows", &self.max_result_rows)
            .field("max_result_bytes", &self.max_result_bytes)
            .field("max_series", &self.max_series)
            .field("max_query_size", &self.max_query_size)
            .field("max_concurrent", &self.max_concurrent)
            .field("queue_wait", &self.queue_wait)
            .field("max_concurrent_per_subject", &self.max_concurrent_per_subject)
            .finish()
    }
}

/// The `tls_mode` of a `redis "<id>"` block (13.12r, 8f.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RedisTlsMode {
    /// TLS 1.2 or 1.3, with the check of the certificate and of the host name.
    VerifyFull,
    /// No TLS: the password and the values cross the network in clear text (W19).
    Disable,
}

impl RedisTlsMode {
    /// Gives the mode as the text of the configuration.
    pub fn as_str(self) -> &'static str {
        match self {
            RedisTlsMode::VerifyFull => "verify-full",
            RedisTlsMode::Disable => "disable",
        }
    }
}

/// The `account_check` of a `redis "<id>"` block (13.12r, 8f.13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RedisAccountCheck {
    /// The probe reads the rules of the user with ACL GETUSER (checks R1 and A1).
    Acl,
    /// The probe does not read the rules (W18).
    None,
}

impl RedisAccountCheck {
    /// Gives the value as the text of the configuration.
    pub fn as_str(self) -> &'static str {
        match self {
            RedisAccountCheck::Acl => "acl",
            RedisAccountCheck::None => "none",
        }
    }
}

/// The typed configuration of one `redis "<id>"` block (13.12r): one standalone server of Redis, KeyDB or
/// Valkey (8f.1). The configuration of the binary builds it once at start. The password never shows in
/// `Debug`.
#[derive(Clone)]
pub struct RedisSourceConfig {
    /// The id of the block.
    pub id: SourceId,
    /// The label for the page.
    pub label: String,
    /// The one host that Hune connects to (8f.4): a DNS name or an IP address, with no port.
    pub host: String,
    /// The port of the host.
    pub port: u16,
    /// The mode of TLS.
    pub tls_mode: RedisTlsMode,
    /// The PEM bytes of the CA certificates: `Some` for `verify-full`, `None` for `disable`.
    pub tls_ca_pem: Option<Vec<u8>>,
    /// The ACL user of 8f.14: not `default` (13.13).
    pub user: String,
    /// The password. The crate never logs it and never shows it in an error.
    pub password: String,
    /// The check of the account by the probe.
    pub account_check: RedisAccountCheck,
    /// The lists `keys` (1 to 256 patterns) and `redact` (0 to 256 patterns) of 7.83.
    pub key_lists: hune_core::redis::KeyLists,
    /// The time for the connection, TLS and the login (8f.4).
    pub connect_timeout: Duration,
    /// The deadline of a query, in whole seconds (8f.8).
    pub max_execution_time: Duration,
    /// The row limit of a result.
    pub max_result_rows: u64,
    /// The byte limit of a result.
    pub max_result_bytes: u64,
    /// The largest value, field, item or member that Hune reads (8f.7). At most `max_result_bytes` (C84).
    pub max_value_bytes: u64,
    /// The most calls of SCAN, HSCAN or SSCAN in one query (7.85).
    pub max_scan_steps: u32,
    /// The value of COUNT of each call of SCAN, HSCAN or SSCAN (8f.5).
    pub scan_count: u32,
    /// The most queries at one time on the source.
    pub max_concurrent: u32,
    /// The longest wait for a place (8f.11).
    pub queue_wait: Duration,
    /// The most queries at one time for one subject. `None` in mode `open`.
    pub max_concurrent_per_subject: Option<u32>,
}

impl fmt::Debug for RedisSourceConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RedisSourceConfig")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("tls_mode", &self.tls_mode)
            .field("tls_ca_pem_bytes", &self.tls_ca_pem.as_ref().map(Vec::len))
            .field("user", &self.user)
            .field("password", &"(hidden)")
            .field("account_check", &self.account_check)
            .field("key_lists", &self.key_lists)
            .field("connect_timeout", &self.connect_timeout)
            .field("max_execution_time", &self.max_execution_time)
            .field("max_result_rows", &self.max_result_rows)
            .field("max_result_bytes", &self.max_result_bytes)
            .field("max_value_bytes", &self.max_value_bytes)
            .field("max_scan_steps", &self.max_scan_steps)
            .field("scan_count", &self.scan_count)
            .field("max_concurrent", &self.max_concurrent)
            .field("queue_wait", &self.queue_wait)
            .field("max_concurrent_per_subject", &self.max_concurrent_per_subject)
            .finish()
    }
}

/// The key `auth_plugin` of a `mysql "<id>"` block (13.12e, 8e.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MySqlAuthPlugin {
    /// `caching_sha2_password`. Its full login sends the password as it is, so it needs TLS (C74).
    CachingSha2Password,
    /// `mysql_native_password`.
    MysqlNativePassword,
}

impl MySqlAuthPlugin {
    /// Gives the plugin as the text of the configuration. The text is also the name of the plugin on the wire.
    pub fn as_str(self) -> &'static str {
        match self {
            MySqlAuthPlugin::CachingSha2Password => "caching_sha2_password",
            MySqlAuthPlugin::MysqlNativePassword => "mysql_native_password",
        }
    }
}

/// The `tls_mode` of a `mysql "<id>"` block (13.12e, 8e.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MySqlTlsMode {
    /// TLS 1.2 or 1.3, with the check of the certificate and of the host name.
    VerifyFull,
    /// No TLS.
    Disable,
}

impl MySqlTlsMode {
    /// Gives the mode as the text of the configuration.
    pub fn as_str(self) -> &'static str {
        match self {
            MySqlTlsMode::VerifyFull => "verify-full",
            MySqlTlsMode::Disable => "disable",
        }
    }
}

/// The settings of one `mysql "<id>"` block (8e.2, 13.12e).
///
/// The binary builds this value from its own configuration types. The crate does not read the file.
/// The binary has checked each range of 13.12e and the contradictions C70 to C74 before it builds the value.
#[derive(Clone)]
pub struct MySqlSourceConfig {
    /// The id of the block.
    pub id: SourceId,
    /// The label for the page.
    pub label: String,
    /// The one host that Hune connects to (8e.4). A DNS name or an IP address. The certificate MUST hold this name.
    pub host: String,
    /// The port of the host.
    pub port: u16,
    /// The default database of the connection (8e.4).
    pub database: String,
    /// The name of the read-only account (8e.14).
    pub user: String,
    /// The password. The crate never logs it and never shows it in an error.
    pub password: String,
    /// The only plugin of the login (8e.4).
    pub auth_plugin: MySqlAuthPlugin,
    /// The mode of TLS.
    pub tls_mode: MySqlTlsMode,
    /// The PEM bytes of the CA certificates: `Some` exactly when the mode is `verify-full` (C70).
    pub tls_ca_pem: Option<Vec<u8>>,
    /// The time for the connection, TLS, login and session setup (8e.4, 8e.5).
    pub connect_timeout: Duration,
    /// The time limit of a query, in whole seconds (8e.8).
    pub max_execution_time: Duration,
    /// The row limit of a result.
    pub max_result_rows: u64,
    /// The byte limit of a result.
    pub max_result_bytes: u64,
    /// The size limit of the expanded SQL.
    pub max_query_size: u64,
    /// The most queries at one time on the source, and the size of its pool (8e.10).
    pub max_concurrent: u32,
    /// The longest wait for a place (12.16).
    pub queue_wait: Duration,
    /// The most queries at one time for one subject. `None` in mode `open`.
    pub max_concurrent_per_subject: Option<u32>,
}

impl fmt::Debug for MySqlSourceConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MySqlSourceConfig")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("database", &self.database)
            .field("user", &self.user)
            .field("password", &"(hidden)")
            .field("auth_plugin", &self.auth_plugin)
            .field("tls_mode", &self.tls_mode)
            .field("tls_ca_pem_bytes", &self.tls_ca_pem.as_ref().map(Vec::len))
            .field("connect_timeout", &self.connect_timeout)
            .field("max_execution_time", &self.max_execution_time)
            .field("max_result_rows", &self.max_result_rows)
            .field("max_result_bytes", &self.max_result_bytes)
            .field("max_query_size", &self.max_query_size)
            .field("max_concurrent", &self.max_concurrent)
            .field("queue_wait", &self.queue_wait)
            .field("max_concurrent_per_subject", &self.max_concurrent_per_subject)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mysql_enums_give_the_text_of_the_configuration() {
        assert_eq!(MySqlAuthPlugin::CachingSha2Password.as_str(), "caching_sha2_password");
        assert_eq!(MySqlAuthPlugin::MysqlNativePassword.as_str(), "mysql_native_password");
        assert_eq!(MySqlTlsMode::VerifyFull.as_str(), "verify-full");
        assert_eq!(MySqlTlsMode::Disable.as_str(), "disable");
    }

    #[test]
    fn the_debug_text_of_a_mysql_config_hides_the_password_and_the_ca_bytes() {
        let config = MySqlSourceConfig {
            id: SourceId::parse("shop").unwrap(),
            label: "Shop".to_owned(),
            host: "hune-mysql-ro".to_owned(),
            port: 3306,
            database: "shop".to_owned(),
            user: "hune_ro".to_owned(),
            password: "s3cret-value".to_owned(),
            auth_plugin: MySqlAuthPlugin::CachingSha2Password,
            tls_mode: MySqlTlsMode::VerifyFull,
            tls_ca_pem: Some(b"-----BEGIN CERTIFICATE-----".to_vec()),
            connect_timeout: Duration::from_secs(5),
            max_execution_time: Duration::from_secs(60),
            max_result_rows: 100_000,
            max_result_bytes: 33_554_432,
            max_query_size: 1_048_576,
            max_concurrent: 16,
            queue_wait: Duration::from_secs(5),
            max_concurrent_per_subject: None,
        };
        let shown = format!("{config:?}");
        assert!(!shown.contains("s3cret-value") && !shown.contains("BEGIN CERTIFICATE"), "{shown}");
        assert!(shown.contains("(hidden)") && shown.contains("tls_ca_pem_bytes: Some(27)"), "{shown}");
    }

    /// T139: the `Debug` text of a MongoDB block shows the URI with its secret parts hidden, and no key bytes.
    #[test]
    fn the_debug_text_of_a_mongo_config_hides_the_password_and_the_key() {
        let mut uri = MongoUri::with_text(
            "mongodb://hune_ro:s3cret-value@db:27017/?tls=true&tlsCertificateKeyFilePassword=k3y-pass".to_owned(),
        );
        uri.user = Some("hune_ro".to_owned());
        let config = MongoSourceConfig {
            id: SourceId::parse("events").unwrap(),
            label: "Events".to_owned(),
            uri,
            tls_ca_pem: Some(b"-----BEGIN CERTIFICATE-----".to_vec()),
            tls_certificate_key_pem: Some(b"-----BEGIN PRIVATE KEY-----".to_vec()),
            databases: vec!["analytics".to_owned()],
            collections: vec!["c".to_owned()],
            read_preference: ReadPreference::Primary,
            connect_timeout: Duration::from_secs(5),
            max_execution_time: Duration::from_secs(60),
            max_result_rows: 100,
            max_result_bytes: 1 << 20,
            max_query_size: 1 << 20,
            max_concurrent: 4,
            queue_wait: Duration::from_secs(1),
            max_concurrent_per_subject: None,
        };
        let shown = format!("{config:?}");
        for secret in ["s3cret-value", "k3y-pass", "BEGIN PRIVATE KEY", "BEGIN CERTIFICATE"] {
            assert!(!shown.contains(secret), "{secret} in {shown}");
        }
        assert!(shown.contains("mongodb://hune_ro:<hidden>@db:27017/"), "{shown}");
        assert_eq!(
            config.uri.expose(),
            "mongodb://hune_ro:s3cret-value@db:27017/?tls=true&tlsCertificateKeyFilePassword=k3y-pass"
        );
        assert_eq!(
            config.uri.hidden(),
            "mongodb://hune_ro:<hidden>@db:27017/?tls=true&tlsCertificateKeyFilePassword=<hidden>"
        );
    }
}
