// SPDX-License-Identifier: MIT OR Apache-2.0
//! The key table of Hune (13.7 to 13.12). The reference files, `print-config` and the
//! checks all come from this table.

use hclconf::{BlockDesc, Forms, KeyDesc, Kind, Profile, Ref, RefBlock, Schema, Term, TextRule};
use hune_core::limits::{
    MAX_REPEAT_PER_DASHBOARD, MAX_REPEAT_PER_PANEL, MAX_REPEAT_PER_SECTION, REPEAT_BOUND_PER_DASHBOARD,
    REPEAT_BOUND_PER_PANEL, REPEAT_BOUND_PER_SECTION,
};

const AUTHZEN: &[Term] = &[Term { key: "access.mode", equals: "authzen" }];
const SSL_VERIFY_FULL: &[Term] = &[Term { key: "storage.postgres.sslmode", equals: "verify-full" }];
const TELEMETRY_ON: &[Term] = &[Term { key: "telemetry.enabled", equals: "true" }];
const PLAIN_HTTP_OFF: &[Term] = &[Term { key: "access.pdp.plain_http", equals: "false" }];
const ALERTING_ON: &[Term] = &[Term { key: "alerting.enabled", equals: "true" }];
const ALERTING_SSL_VERIFY_FULL: &[Term] = &[Term { key: "alerting.postgres.sslmode", equals: "verify-full" }];
// The local mode key of a `channel` block (29.5): the keys of a type exist only with that type (C98).
const CHANNEL_TELEGRAM: &[Term] = &[Term { key: "channel.type", equals: "telegram" }];
const CHANNEL_DISCORD: &[Term] = &[Term { key: "channel.type", equals: "discord" }];
const CHANNEL_PORTAL: &[Term] = &[Term { key: "channel.type", equals: "portal" }];
const CHANNEL_WEBHOOK: &[Term] = &[Term { key: "channel.type", equals: "webhook" }];
const CHANNEL_EMAIL: &[Term] = &[Term { key: "channel.type", equals: "email" }];
// The local mode key of a `clickhouse` block (13.12): the keys of a login method exist only with that method (C46).
const CLICKHOUSE_PASSWORD: &[Term] = &[Term { key: "clickhouse.auth", equals: "password" }];
const CLICKHOUSE_CERTIFICATE: &[Term] = &[Term { key: "clickhouse.auth", equals: "client_certificate" }];

const fn text(min: usize, max: usize, rule: TextRule) -> Kind {
    Kind::Text { min, max, rule }
}

const fn seconds(min: u64, max: u64) -> Kind {
    Kind::Duration { min_ms: min * 1000, max_ms: max * 1000 }
}

const MS: u64 = 1;

/// The default of `server.transform_max_cells` (4.35, 9.21a, rule 13).
pub const TRANSFORM_MAX_CELLS_DEFAULT: u32 = 10_000_000;
/// The fixed upper bound of `server.transform_max_cells`. One cell of a frame of the page takes 9 bytes or more: a
/// double and a null flag. Thus one frame at the bound takes 900 MB or more, near the memory of one browser tab.
pub const TRANSFORM_MAX_CELLS_BOUND: u32 = 100_000_000;

/// The default of `server.list_filters_min_dashboards` (9.7, rule 6 of the list page).
pub const LIST_FILTERS_MIN_DEFAULT: u32 = 6;
/// The fixed upper bound of `server.list_filters_min_dashboards`. A list of more dashboards than this never has the
/// filters hidden, so the bound only stops a typing error.
pub const LIST_FILTERS_MIN_BOUND: u32 = 1000;

/// The default of `server.lookup_max_keys` (4.25b, 7.96).
pub const LOOKUP_MAX_KEYS_DEFAULT: u32 = 1000;
/// The fixed upper bound of `server.lookup_max_keys`. 10000 keys of 1,024 bytes at most stay below 11 MB in the final text
/// of a lookup (7.96).
pub const LOOKUP_MAX_KEYS_BOUND: u32 = 10_000;

/// The most `storage.volume` blocks of a file (13.10).
pub const MAX_VOLUMES: usize = 16;

/// The most `channel` blocks of a file (29.3).
pub const MAX_CHANNELS: usize = 64;

/// The `channel` blocks of the distributed reference file (29.11): one block of each HTTP type that a reference file
/// shows. The reference file holds no block of the types `discord` and `email`.
static CHANNEL_REFERENCES: [RefBlock; 3] = [
    RefBlock {
        profile: Profile::Distributed,
        label: "ops-telegram",
        values: &[
            ("type", Ref::Str("telegram")),
            ("label", Ref::Str("Ops Telegram")),
            ("timeout", Ref::Str("10s")),
            ("base_url", Ref::Str("https://api.telegram.org")),
            ("bot_token", Ref::File("/run/secrets/telegram/token")),
            ("chat_id", Ref::Str("-1001234567890")),
        ],
    },
    RefBlock {
        profile: Profile::Distributed,
        label: "portal-oncall",
        values: &[
            ("type", Ref::Str("portal")),
            ("label", Ref::Str("Portal on-call")),
            ("timeout", Ref::Str("10s")),
            ("base_url", Ref::Str("https://portal.example.org")),
            ("plain_http", Ref::Bool(false)),
            ("api_key", Ref::File("/run/secrets/portal-oncall/api-key")),
            ("group", Ref::Str("oncall")),
        ],
    },
    RefBlock {
        profile: Profile::Distributed,
        label: "billing-webhook",
        values: &[
            ("type", Ref::Str("webhook")),
            ("label", Ref::Str("Billing webhook")),
            ("timeout", Ref::Str("10s")),
            ("url", Ref::Str("https://hooks.example.org/v1/alerts")),
            ("plain_http", Ref::Bool(false)),
            ("header_name", Ref::Str("X-Api-Key")),
            ("header_value", Ref::File("/run/secrets/billing-webhook/api-key")),
        ],
    },
];

/// The blocks, in table order. A parent comes before its children.
static BLOCKS: [BlockDesc; 31] = [
    BlockDesc::new("server", "server", "The two listeners and the limits of the server (section 14)."),
    BlockDesc::new("log", "log", "The log level (14.6)."),
    BlockDesc::new("telemetry", "telemetry", "The export of the spans with OTLP (14.9)."),
    BlockDesc::new("storage", "storage", "The store of the dashboards (section 5)."),
    BlockDesc::new(
        "storage.volume",
        "storage.volume",
        "One volume store: one file for each dashboard. The label is the store id. The store with `primary = true` is writable. Each other store is read-only.",
    )
    .labelled(0, MAX_VOLUMES, "main"),
    BlockDesc::new(
        "storage.postgres",
        "storage.postgres",
        "The PostgreSQL store: one row for each dashboard. The store with `primary = true` is writable. Each other store is read-only.",
    )
    .manual("no `storage.volume` block exists", "never"),
    BlockDesc::new("storage.postgres.tls", "storage.postgres.tls", "The TLS link to PostgreSQL (12.14).")
        .when(SSL_VERIFY_FULL),
    BlockDesc {
        necessary_text: "the block `storage.postgres` exists",
        ..BlockDesc::new(
            "storage.postgres.owner",
            "storage.postgres.owner",
            "The owner role of the PostgreSQL store. Hune uses it at start to create or upgrade the schema. The owner connection goes direct to the primary server, never through a pooler. The database name and the TLS settings are those of `storage.postgres`.",
        )
    },
    BlockDesc::new("access", "access", "The access mode (section 11)."),
    BlockDesc::new("access.identity", "access.identity", "The identity token of the edge (11.4).").when(AUTHZEN),
    BlockDesc::new("access.pdp", "access.pdp", "The link to the policy decision point (11.5).").when(AUTHZEN),
    BlockDesc::new("clickhouse", "clickhouse", "One ClickHouse server (section 8). The label is the source id.")
        .labelled(0, 64, "prod"),
    BlockDesc::new("clickhouse.tls", "clickhouse.tls", "The TLS link to one ClickHouse server (12.14).")
        .manual("the `url` of the block has the scheme `https`", "the `url` of the block has the scheme `http`"),
    BlockDesc::new(
        "postgres",
        "postgres",
        "One PostgreSQL server for panel queries (section 8a). It is not the storage backend. The label is the source id and it is unique across the kinds of source.",
    )
    .labelled(0, 64, "metrics"),
    BlockDesc::new("postgres.tls", "postgres.tls", "The TLS link to one PostgreSQL source (12.14).")
        .manual("`sslmode = \"verify-full\"` of the block", "`sslmode = \"disable\"` of the block"),
    BlockDesc::new(
        "mongodb",
        "mongodb",
        "One MongoDB server or one replica set for panel queries (section 8b). The label is the source id and it is unique across the kinds of source.",
    )
    .labelled(0, 64, "events"),
    BlockDesc::new("mongodb.tls", "mongodb.tls", "The TLS link to one MongoDB source (12.14).")
        .manual("`tls_mode = \"verify-full\"` of the block", "`tls_mode = \"disable\"` of the block"),
    BlockDesc::new(
        "kafka",
        "kafka",
        "One Apache Kafka cluster or one Redpanda cluster for panel queries (section 8c). The label is the source id and it is unique across the kinds of source.",
    )
    .labelled(0, 64, "events"),
    BlockDesc::new("kafka.tls", "kafka.tls", "The TLS link to one Kafka source (12.14).")
        .manual("`tls_mode = \"verify-full\"` of the block", "`tls_mode = \"disable\"` of the block"),
    BlockDesc::new(
        "prometheus",
        "prometheus",
        "One server of the Prometheus HTTP API for panel queries (section 8d): Prometheus, VictoriaMetrics, Mimir or Thanos. The label is the source id and it is unique across the kinds of source.",
    )
    .labelled(0, 64, "metrics"),
    BlockDesc::new("prometheus.tls", "prometheus.tls", "The TLS link to one Prometheus source (12.14).")
        .manual("the `url` of the block has the scheme `https`", "the `url` of the block has the scheme `http`"),
    BlockDesc::new(
        "mysql",
        "mysql",
        "One MySQL or MariaDB server for panel queries (section 8e). The label is the source id and it is unique across the kinds of source.",
    )
    .labelled(0, 64, "shop"),
    BlockDesc::new("mysql.tls", "mysql.tls", "The TLS link to one MySQL source (12.14).")
        .manual("`tls_mode = \"verify-full\"` of the block", "`tls_mode = \"disable\"` of the block"),
    BlockDesc::new(
        "redis",
        "redis",
        "One standalone server of Redis, KeyDB or Valkey for panel queries (section 8f). The label is the source id and it is unique across the kinds of source.",
    )
    .labelled(0, 64, "cache"),
    BlockDesc::new("redis.tls", "redis.tls", "The TLS link to one Redis source (12.14).")
        .manual("`tls_mode = \"verify-full\"` of the block", "`tls_mode = \"disable\"` of the block"),
    BlockDesc::new(
        "geomap",
        "geomap",
        "The tile source of the panel type `geomap` (13.12c). The block is optional. Without it, the page contacts no tile host, and a map draws its markers on a plain background.",
    )
    .manual("never (the block is optional)", "never"),
    // 29.3: the block `alerting` comes after each block of 13.7, and the `channel` blocks come after it (29.2).
    BlockDesc::new(
        "alerting",
        "alerting",
        "The alert module (section 29). The block is always in the file. With `alerting.enabled = false`, it has no other key and no block.",
    ),
    // 29.3 and 29.4a: the state database of a file with no block `storage.postgres` (26.1a). The engine forbids the block
    // with `alerting.enabled = false` (C97). C101 decides if the block is necessary.
    BlockDesc {
        forbidden_text: "`alerting.enabled = false` (C97), or the file has the block `storage.postgres` (C101)",
        ..BlockDesc::new(
            "alerting.postgres",
            "alerting.postgres",
            "The state database of the alerts in a file with no block `storage.postgres` (26.1a). Its keys are the connection keys of `storage.postgres`, with the same checks. The database is not a store: the catalog never reads it, and only `serve` connects to it.",
        )
        .when_optional(ALERTING_ON, "`alerting.enabled = true` and the file has no block `storage.postgres` (C101)")
    },
    BlockDesc::new("alerting.postgres.tls", "alerting.postgres.tls", "The TLS link to the state database (12.14).")
        .when(ALERTING_SSL_VERIFY_FULL),
    BlockDesc {
        necessary_text: "the block `alerting.postgres` exists",
        ..BlockDesc::new(
            "alerting.postgres.owner",
            "alerting.postgres.owner",
            "The owner role of the state database. The leader loop of `serve` uses it to create or upgrade the schema (26.1a). The owner connection goes direct to the primary server, never through a pooler. The database name and the TLS settings are those of `alerting.postgres`.",
        )
    },
    BlockDesc::new(
        "channel",
        "channel",
        "One notification channel (section 28). The label is the name of the channel: it matches `^[a-z0-9][a-z0-9-]{0,39}$` and is unique among the `channel` blocks. The key `type` chooses the keys of the block.",
    )
    .labelled(0, MAX_CHANNELS, "")
    .label_name("name")
    .when_optional(ALERTING_ON, "no condition")
    .reference_blocks(&CHANNEL_REFERENCES),
];

/// The text of the column "Necessary when" of a key of `postgres "<id>".tls`.
const TLS_NECESSARY: &str = "`sslmode = \"verify-full\"`";
/// The text of the column "Forbidden when" of a key of `postgres "<id>".tls`.
const TLS_FORBIDDEN: &str = "`sslmode = \"disable\"`";

/// The text of the column "Necessary when" of a key of `mongodb "<id>".tls`.
const MONGO_TLS_NECESSARY: &str = "`tls_mode = \"verify-full\"`";
/// The text of the column "Forbidden when" of a key of `mongodb "<id>".tls`.
const MONGO_TLS_FORBIDDEN: &str = "`tls_mode = \"disable\"`";
/// The texts of the columns of the keys of the topology `direct` of a `mongodb` block.
const MONGO_DIRECT: &str = "`topology = \"direct\"`";
/// The texts of the columns of the keys of the topology `replica_set` of a `mongodb` block.
const MONGO_REPLICA_SET: &str = "`topology = \"replica_set\"`";

/// The text of the column "Necessary when" of a key of `kafka "<id>".tls`.
const KAFKA_TLS_NECESSARY: &str = "`tls_mode = \"verify-full\"`";
/// The text of the column "Forbidden when" of a key of `kafka "<id>".tls`.
const KAFKA_TLS_FORBIDDEN: &str = "`tls_mode = \"disable\"`";
/// The texts of the columns of the keys `user` and `password` of a `kafka` block (C43).
const KAFKA_SASL_NECESSARY: &str = "`sasl_mechanism` is not `\"none\"`";
const KAFKA_SASL_FORBIDDEN: &str = "`sasl_mechanism = \"none\"`";

/// The texts of the columns of the keys of the login methods of a `clickhouse` block (C46).
const CLICKHOUSE_PASSWORD_NECESSARY: &str = "`auth = \"password\"`";
const CLICKHOUSE_CERTIFICATE_NECESSARY: &str = "`auth = \"client_certificate\"`";

/// The text of the column "Necessary when" of a key of `prometheus "<id>".tls` (C60).
const PROM_TLS_NECESSARY: &str = "an `https` URL";
/// The text of the column "Forbidden when" of a key of `prometheus "<id>".tls` (C60).
const PROM_TLS_FORBIDDEN: &str = "an `http` URL";
/// The texts of the columns of the key `user` and `password` of a `prometheus` block (C61).
const PROM_BASIC_NECESSARY: &str = "`auth = \"basic\"`";
const PROM_BASIC_FORBIDDEN: &str = "`auth` is not `\"basic\"`";
/// The texts of the columns of the key `token` of a `prometheus` block (C61).
const PROM_BEARER_NECESSARY: &str = "`auth = \"bearer\"`";
const PROM_BEARER_FORBIDDEN: &str = "`auth` is not `\"bearer\"`";
/// The texts of the columns of the pair `header_name` and `header_value` (C63).
const PROM_HEADER_NAME_NECESSARY: &str = "`header_value` exists";
const PROM_HEADER_VALUE_NECESSARY: &str = "`header_name` exists";
/// The text of the column "Necessary when" of a key of `mysql "<id>".tls`.
const MYSQL_TLS_NECESSARY: &str = "`tls_mode = \"verify-full\"`";
/// The text of the column "Forbidden when" of a key of `mysql "<id>".tls`.
const MYSQL_TLS_FORBIDDEN: &str = "`tls_mode = \"disable\"`";
/// The text of the column "Necessary when" of a key of `redis "<id>".tls`.
const REDIS_TLS_NECESSARY: &str = "`tls_mode = \"verify-full\"`";
/// The text of the column "Forbidden when" of a key of `redis "<id>".tls`.
const REDIS_TLS_FORBIDDEN: &str = "`tls_mode = \"disable\"`";

/// The texts of the columns of the keys of one type of a `channel` block (29.5).
const CHANNEL_TELEGRAM_NECESSARY: &str = "the type is `\"telegram\"`";
const CHANNEL_DISCORD_NECESSARY: &str = "the type is `\"discord\"`";
const CHANNEL_PORTAL_NECESSARY: &str = "the type is `\"portal\"`";
const CHANNEL_WEBHOOK_NECESSARY: &str = "the type is `\"webhook\"`";
const CHANNEL_EMAIL_NECESSARY: &str = "the type is `\"email\"`";
const CHANNEL_OTHER_TYPE: &str = "the type is another";

/// The keys, in table order.
static KEYS: [KeyDesc; 263] = [
    // 13.8: server
    KeyDesc::new(
        "server.listen",
        Kind::SocketAddr,
        "The main listener (14.2). Give the canonical form of an IP address and a port.",
    )
    .both(Ref::Str("0.0.0.0:8080")),
    KeyDesc::new(
        "server.ops_listen",
        Kind::SocketAddr,
        "The listener of the probes and the metrics (14.2). Its port is not the port of `server.listen`.",
    )
    .both(Ref::Str("0.0.0.0:9090")),
    KeyDesc::new(
        "server.base_path",
        text(1, 128, TextRule::NoControl),
        "The prefix of the routes of `server.listen`. Give `/`, or a path that starts and ends with `/`. A segment has 1 to 64 characters from `A-Z a-z 0-9 . _ ~ -`, and is not `.` or `..`.",
    )
    .both(Ref::Str("/")),
    KeyDesc::new(
        "server.history",
        Kind::Bool,
        "The value `true` gives the history of a dashboard of the primary store: the list of versions, one version, the diff of two versions and the restore (6.17, 6.18). The value `false` refuses these routes with `403 history_disabled`, and the page shows no History entry. The key has no default: the file always says it. In the mode `authzen`, the value `true` is the ceiling, and the PDP can only restrict it with the action `dashboard.history` (11.18).",
    )
    .both(Ref::Bool(true)),
    KeyDesc::new(
        "server.export",
        Kind::Bool,
        "The value `true` gives the file of the current document of a dashboard: `download=true` on the read of a dashboard (6.14). The value `false` refuses these requests with `403 export_disabled`, and the page shows no Export or Download entry. The key has no default: the file always says it. In the mode `authzen`, the value `true` is the ceiling, and the PDP can only restrict it with the action `dashboard.export` (11.18).",
    )
    .both(Ref::Bool(true)),
    KeyDesc::new(
        "server.query_inspect",
        Kind::Bool,
        "The value `true` adds the expanded SQL to the answer of a panel query, for the menu item Inspect (6.20). The key is optional. The default is `false`.",
    )
    .manual("never (the key is optional)", "never")
    .doc_ref(Ref::Bool(false)),
    KeyDesc::new(
        "server.repeat_max_per_panel",
        Kind::Integer { min: 1, max: REPEAT_BOUND_PER_PANEL as u64 },
        "The most copies of one panel that repeats by a variable (4.13a). Above it, the page shows a message and no copy. The key is optional. The default is 24. The upper bound is the limit of panels of one document (4.35).",
    )
    .manual("never (the key is optional)", "never")
    .doc_ref(Ref::Int(MAX_REPEAT_PER_PANEL as u64)),
    KeyDesc::new(
        "server.repeat_max_per_section",
        Kind::Integer { min: 1, max: REPEAT_BOUND_PER_SECTION as u64 },
        "The most copies of one section that repeats by a variable (4.13a). The key is optional. The default is 12. The upper bound is the limit of sections of one document (4.35).",
    )
    .manual("never (the key is optional)", "never")
    .doc_ref(Ref::Int(MAX_REPEAT_PER_SECTION as u64)),
    KeyDesc::new(
        "server.repeat_max_per_dashboard",
        Kind::Integer { min: 1, max: REPEAT_BOUND_PER_DASHBOARD as u64 },
        "The most copies of panels that repeat in one dashboard (4.13a). The key is optional. The default is 120. The upper bound is the limit of panels of one document (4.35). Contradictions C28 and C29 compare it with the two keys above.",
    )
    .manual("never (the key is optional)", "never")
    .doc_ref(Ref::Int(MAX_REPEAT_PER_DASHBOARD as u64)),
    KeyDesc::new(
        "server.compress_static",
        Kind::Bool,
        "The value `true` sends the gzip copy of a static file of a text type when the request accepts gzip (9.3). Hune makes the copies one time at start. An API answer and the shell are never compressed. The key is optional. The default is `true`.",
    )
    .manual("never (the key is optional)", "never")
    .doc_ref(Ref::Bool(true)),
    KeyDesc::new(
        "server.transform_max_cells",
        Kind::Integer { min: 1, max: TRANSFORM_MAX_CELLS_BOUND as u64 },
        "The most cells (fields times rows) of the frame that one step of a transform makes in the page (4.35, 9.21a, rule 13). Above it, the panel shows an error and no frame. The session gives the value to the page (6.10). The key is optional. The default is 10000000. The upper bound is fixed. One cell takes 9 bytes or more: a double and a null flag. Thus 100000000 cells take 900 MB or more, near the memory of one browser tab.",
    )
    .manual("never (the key is optional)", "never")
    .doc_ref(Ref::Int(TRANSFORM_MAX_CELLS_DEFAULT as u64)),
    KeyDesc::new(
        "server.list_filters_min_dashboards",
        Kind::Integer { min: 0, max: LIST_FILTERS_MIN_BOUND as u64 },
        "The list page shows the sort control and the tag filter only when the user sees more dashboards than this number (9.7). With this number or fewer, the page hides them. The value 0 shows them for any list that is not empty. The session gives the value to the page (6.10). The key is optional. The default is 6. The upper bound is fixed at 1000.",
    )
    .manual("never (the key is optional)", "never")
    .doc_ref(Ref::Int(LIST_FILTERS_MIN_DEFAULT as u64)),
    KeyDesc::new(
        "server.lookup_max_keys",
        Kind::Integer { min: 1, max: LOOKUP_MAX_KEYS_BOUND as u64 },
        "The most distinct keys that a query with a lookup sends to its lookup (4.25b, 7.96). Above it, the request gives `422 query_limit` with `limit` = `lookup_max_keys`, and the lookup does not run. The key is optional. The default is 1000. The upper bound is fixed: 10000 keys of 1,024 bytes at most stay below 11 MB in a final text.",
    )
    .manual("never (the key is optional)", "never")
    .doc_ref(Ref::Int(LOOKUP_MAX_KEYS_DEFAULT as u64)),
    KeyDesc::new(
        "server.max_connections",
        Kind::Integer { min: 16, max: 65536 },
        "The most open connections on `server.listen`.",
    )
    .both(Ref::Int(1024)),
    KeyDesc::new(
        "server.idle_timeout",
        seconds(1, 600),
        "Hune closes a kept connection that is idle for this time.",
    )
    .both(Ref::Str("75s")),
    KeyDesc::new("server.shutdown_grace", seconds(5, 600), "The longest graceful stop (14.13).")
        .both(Ref::Str("30s")),
    KeyDesc::new(
        "server.max_request_bytes",
        Kind::Size { min: 4_259_840, max: 67_108_864 },
        "The body limit of a dashboard create, save or import (12.16). The lowest value is the document limit of section 4 plus 65536.",
    )
    .both(Ref::Int(8_388_608)),
    KeyDesc::new(
        "server.max_result_memory_bytes",
        Kind::Size { min: 16_777_216, max: 68_719_476_736 },
        "The memory budget of the results in flight (12.16).",
    )
    .both(Ref::Int(536_870_912)),
    // 13.9: log and telemetry
    KeyDesc::new(
        "log.level",
        Kind::Enum(&["error", "warn", "info", "debug"]),
        "The lowest level that Hune writes (14.6).",
    )
    .both(Ref::Str("info")),
    KeyDesc::new(
        "telemetry.enabled",
        Kind::Bool,
        "The value `true` exports the spans with OTLP (14.9).",
    )
    .both(Ref::Bool(false)),
    KeyDesc::new(
        "telemetry.otlp_endpoint",
        text(1, 2048, TextRule::NoControl),
        "A URL with the scheme `http` or `https`, a host and an optional port. It has no path, query, fragment or user info. Hune sends to `<endpoint>/v1/traces`.",
    )
    .forms(Forms::Vef)
    .when(TELEMETRY_ON)
    .doc_ref(Ref::Str("http://otel-collector:4318")),
    KeyDesc::new("telemetry.ca_file", Kind::Path, "A PEM file of CA certificates (13.13).")
        .when_optional(TELEMETRY_ON, "`telemetry.enabled = true` and an `https` endpoint")
        .forbidden("`telemetry.enabled = false`, or an `http` endpoint"),
    KeyDesc::new(
        "telemetry.service_name",
        text(1, 64, TextRule::PrintableAscii),
        "The resource attribute `service.name`.",
    )
    .when(TELEMETRY_ON)
    .doc_ref(Ref::Str("hune")),
    KeyDesc::new("telemetry.export_interval", seconds(1, 300), "The period of the export.")
        .when(TELEMETRY_ON)
        .doc_ref(Ref::Str("15s")),
    // 13.10: storage
    KeyDesc::new(
        "storage.read_only",
        Kind::Bool,
        "The value `true` says that no store is the primary store: each store is read-only and Hune accepts no write, no history and no editor. The key is necessary when no store has `primary = true`. The value `false` is not valid (section 5).",
    )
    .manual("no store has `primary = true`", "a store has `primary = true`")
    .refs(Ref::Absent, Ref::Absent),
    KeyDesc::new(
        "storage.volume.path",
        Kind::Path,
        "The directory of the dashboards. The path is canonical: it has no `.` or `..` segment and no repeated or last `/` (section 5).",
    )
    .refs(Ref::Str("/var/lib/hune/dashboards"), Ref::Absent),
    KeyDesc::new(
        "storage.volume.title",
        text(1, 128, TextRule::NoControl),
        "The name of the root folder of the store in the page. A read-only store needs it, and the primary store has none (section 5).",
    )
    .manual("the store is not the primary", "the store is the primary")
    .doc_ref(Ref::Str("Lab")),
    KeyDesc::new(
        "storage.volume.primary",
        Kind::Bool,
        "The value `true` makes this store the primary store: the only store that accepts writes. At most one store has it. The key is optional (section 5).",
    )
    .manual("never (the key is optional)", "another store has `primary = true`")
    .refs(Ref::Bool(true), Ref::Absent),
    KeyDesc::new(
        "storage.volume.rescan_interval",
        seconds(1, 3600),
        "The period of the scan for changes made outside Hune.",
    )
    .refs(Ref::Str("5s"), Ref::Absent),
    KeyDesc::new(
        "storage.volume.history_keep",
        Kind::Integer { min: 1, max: 10_000 },
        "The versions kept for each dashboard. Only the primary store has history, and only when `server.history` is `true`.",
    )
    .manual("the store is the primary and `server.history` is `true`", "the store is not the primary, or `server.history` is `false`")
    .refs(Ref::Int(100), Ref::Absent),
    KeyDesc::new("storage.postgres.host", text(1, 253, TextRule::HostOrIp), "The host of the PostgreSQL server.")
        .refs(Ref::Absent, Ref::Str("hune-pg-rw")),
    KeyDesc::new("storage.postgres.port", Kind::Integer { min: 1, max: 65535 }, "The port of the PostgreSQL server.")
        .refs(Ref::Absent, Ref::Int(5432)),
    KeyDesc::new("storage.postgres.database", text(1, 63, TextRule::NoControl), "The name of the database.")
        .refs(Ref::Absent, Ref::Str("hune")),
    KeyDesc::new("storage.postgres.user", text(1, 63, TextRule::NoControl), "The name of the role of `serve`.")
        .forms(Forms::Vef)
        .refs(Ref::Absent, Ref::File("/run/secrets/pg/username")),
    KeyDesc::new("storage.postgres.password", text(1, 1024, TextRule::Any), "The password of the role of `serve`.")
        .secret()
        .refs(Ref::Absent, Ref::File("/run/secrets/pg/password")),
    KeyDesc::new(
        "storage.postgres.sslmode",
        Kind::Enum(&["verify-full", "disable"]),
        "The value `verify-full` checks the certificate and the name (12.14).",
    )
    .refs(Ref::Absent, Ref::Str("verify-full")),
    KeyDesc::new("storage.postgres.tls.ca_file", Kind::Path, "A PEM file of CA certificates (13.13).")
        .refs(Ref::Absent, Ref::Str("/run/secrets/pg-ca/ca.crt")),
    KeyDesc::new(
        "storage.postgres.tls.server_name",
        text(1, 253, TextRule::DnsName),
        "The name that the certificate must hold.",
    )
    .refs(Ref::Absent, Ref::Str("hune-pg-rw")),
    KeyDesc::new(
        "storage.postgres.max_connections",
        Kind::Integer { min: 2, max: 64 },
        "The size of the connection pool.",
    )
    .refs(Ref::Absent, Ref::Int(8)),
    KeyDesc::new("storage.postgres.connect_timeout", seconds(1, 60), "The longest wait for a connection.")
        .refs(Ref::Absent, Ref::Str("5s")),
    KeyDesc::new(
        "storage.postgres.statement_timeout",
        Kind::Duration { min_ms: 100 * MS, max_ms: 60_000 },
        "The longest statement. Hune also uses it as `idle_in_transaction_session_timeout` (section 5).",
    )
    .refs(Ref::Absent, Ref::Str("10s")),
    KeyDesc::new(
        "storage.postgres.poll_interval",
        seconds(1, 300),
        "The period of the poll of the catalog (section 5).",
    )
    .refs(Ref::Absent, Ref::Str("5s")),
    KeyDesc::new(
        "storage.postgres.schema_lock_timeout",
        seconds(1, 600),
        "The longest wait for the schema lock, and for each lock of the schema work, at start. The key has no default. The recommended value is `60s`, with a startupProbe budget of 180 seconds.",
    )
    .refs(Ref::Absent, Ref::Str("60s")),
    KeyDesc::new(
        "storage.postgres.title",
        text(1, 128, TextRule::NoControl),
        "The name of the root folder of the store in the page. A read-only store needs it, and the primary store has none (section 5).",
    )
    .manual("the store is not the primary", "the store is the primary")
    .doc_ref(Ref::Str("Archive")),
    KeyDesc::new(
        "storage.postgres.primary",
        Kind::Bool,
        "The value `true` makes this store the primary store: the only store that accepts writes. At most one store has it. The key is optional (section 5).",
    )
    .manual("never (the key is optional)", "another store has `primary = true`")
    .refs(Ref::Absent, Ref::Bool(true)),
    KeyDesc::new(
        "storage.postgres.history_keep",
        Kind::Integer { min: 1, max: 10_000 },
        "The versions kept for each dashboard. Only the primary store has history, and only when `server.history` is `true`.",
    )
    .manual("the store is the primary and `server.history` is `true`", "the store is not the primary, or `server.history` is `false`")
    .refs(Ref::Absent, Ref::Int(100)),
    KeyDesc::new(
        "storage.postgres.owner.host",
        text(1, 253, TextRule::HostOrIp),
        "The host of the owner connection. Give the primary server itself, never a pooler.",
    )
    .refs(Ref::Absent, Ref::Str("hune-pg-rw")),
    KeyDesc::new(
        "storage.postgres.owner.port",
        Kind::Integer { min: 1, max: 65535 },
        "The port of the owner connection.",
    )
    .refs(Ref::Absent, Ref::Int(5432)),
    KeyDesc::new(
        "storage.postgres.owner.user",
        text(1, 63, TextRule::NoControl),
        "The name of the owner role: the role that owns the database. It differs from `storage.postgres.user` (C37).",
    )
    .forms(Forms::Vef)
    .refs(Ref::Absent, Ref::File("/run/secrets/pg-owner/username")),
    KeyDesc::new("storage.postgres.owner.password", text(1, 1024, TextRule::Any), "The password of the owner role.")
        .secret()
        .refs(Ref::Absent, Ref::File("/run/secrets/pg-owner/password")),
    KeyDesc::new(
        "storage.postgres.owner.statement_timeout",
        seconds(1, 3600),
        "The longest statement of the schema work. The owner session uses `storage.postgres.connect_timeout` as its `idle_in_transaction_session_timeout`. The value is more than `storage.postgres.schema_lock_timeout` (C38).",
    )
    .refs(Ref::Absent, Ref::Str("120s")),
    // 13.11: access
    KeyDesc::new("access.mode", Kind::Enum(&["open", "authzen"]), "The access mode (11.2).")
        .refs(Ref::Str("open"), Ref::Str("authzen")),
    KeyDesc::new(
        "access.identity.header",
        text(1, 64, TextRule::NoControl),
        "The name of the header that holds the token: 1 to 64 token characters (RFC 9110). It is not `Authorization`, `Proxy-Authorization`, `Cookie`, `Host`, `Content-Type` or `Content-Length`, in any case.",
    )
    .refs(Ref::Absent, Ref::Str("X-Identity-Token")),
    KeyDesc::new(
        "access.identity.issuer",
        text(1, 1024, TextRule::NoControl),
        "The value that the claim `iss` must have.",
    )
    .refs(Ref::Absent, Ref::Str("https://edge.example")),
    KeyDesc::new(
        "access.identity.audience",
        text(1, 256, TextRule::NoControl),
        "The service id (11.14). It is an id of P 4.1: 1 to 256 bytes of UTF-8.",
    )
    .refs(Ref::Absent, Ref::Str("dashboards")),
    KeyDesc::new(
        "access.identity.public_keys",
        text(1, 65_536, TextRule::Any),
        "The public keys of the edge: PEM text or a JWK Set with 1 to 16 keys (11.9).",
    )
    .forms(Forms::Vef)
    .refs(Ref::Absent, Ref::File("/run/secrets/edge/jwks.json")),
    KeyDesc::new(
        "access.identity.max_age",
        seconds(1, 86_400),
        "The longest life of a token. A whole number of seconds.",
    )
    .refs(Ref::Absent, Ref::Str("5m")),
    KeyDesc::new(
        "access.identity.clock_skew",
        seconds(0, 300),
        "The skew that applies to `iat` and `exp`. A whole number of seconds.",
    )
    .refs(Ref::Absent, Ref::Str("1m")),
    KeyDesc::new(
        "access.pdp.url",
        text(1, 2048, TextRule::NoControl),
        "A URL with the scheme `http` or `https`, a host, an optional port and an optional path. It has no user info, query or fragment.",
    )
    .forms(Forms::Vef)
    .refs(Ref::Absent, Ref::Str("https://pdp.example:4182")),
    KeyDesc::new(
        "access.pdp.token",
        text(1, 4096, TextRule::NoControlNoSpace),
        "The credential of Hune at the PDP. Hune sends it in `Authorization: Bearer`.",
    )
    .secret()
    .refs(Ref::Absent, Ref::File("/run/secrets/pdp/token")),
    KeyDesc::new("access.pdp.ca_file", Kind::Path, "A PEM file of CA certificates (13.13).")
        .when(PLAIN_HTTP_OFF)
        .necessary("`access.pdp.plain_http = false`")
        .forbidden("`access.pdp.plain_http = true`, or `access.mode = \"open\"`")
        .refs(Ref::Absent, Ref::Str("/run/secrets/pdp/ca.pem")),
    KeyDesc::new(
        "access.pdp.plain_http",
        Kind::Bool,
        "The value `true` accepts an `http` URL. It must agree with the scheme of `access.pdp.url`.",
    )
    .refs(Ref::Absent, Ref::Bool(false)),
    KeyDesc::new("access.pdp.timeout", Kind::Duration { min_ms: 10 * MS, max_ms: 60_000 }, "The longest wait for the PDP.")
        .refs(Ref::Absent, Ref::Str("500ms")),
    KeyDesc::new("access.pdp.cache_ttl", seconds(0, 3600), "The longest life of a kept answer.")
        .refs(Ref::Absent, Ref::Str("30s")),
    KeyDesc::new("access.pdp.max_connections", Kind::Integer { min: 1, max: 32 }, "The most connections to the PDP.")
        .refs(Ref::Absent, Ref::Int(4)),
    // 13.12: clickhouse
    KeyDesc::new(
        "clickhouse.label",
        text(1, 240, TextRule::NoControl),
        "The label in the page and in the action document: 1 to 60 characters.",
    )
    .both(Ref::Str("Production")),
    KeyDesc::new(
        "clickhouse.url",
        text(1, 2048, TextRule::NoControl),
        "The HTTP interface of ClickHouse: a URL with the scheme `http` or `https`, a host and an optional port. It has no path, query, fragment or user info.",
    )
    .both(Ref::Str("https://clickhouse:8443")),
    // The login method has no default: a wrong default would hide the credential that the account needs (13.12). It is
    // the local mode key of the keys of each method (C46).
    KeyDesc::new(
        "clickhouse.auth",
        Kind::Enum(&["password", "client_certificate"]),
        "The login method of the account (8.2). `password`: the user and the password in the headers of each request. `client_certificate`: the client certificate in the TLS handshake, and the user in the headers (8.3, 8.6).",
    )
    .both(Ref::Str("password")),
    KeyDesc::new(
        "clickhouse.user",
        text(1, 256, TextRule::NoControl),
        "The name of the ClickHouse account, with each value of `auth` (8.12).",
    )
    .forms(Forms::Vef)
    .both(Ref::Str("hune")),
    KeyDesc::new("clickhouse.password", text(1, 1024, TextRule::Any), "The password of the ClickHouse account.")
        .secret()
        .when(CLICKHOUSE_PASSWORD)
        .necessary(CLICKHOUSE_PASSWORD_NECESSARY)
        .forbidden(CLICKHOUSE_CERTIFICATE_NECESSARY)
        .both(Ref::File("/run/secrets/clickhouse/password")),
    KeyDesc::new(
        "clickhouse.client_cert_file",
        Kind::Path,
        "A PEM file: the client certificate first, then the certificates of its chain (13.13).",
    )
    .when(CLICKHOUSE_CERTIFICATE)
    .necessary(CLICKHOUSE_CERTIFICATE_NECESSARY)
    .forbidden(CLICKHOUSE_PASSWORD_NECESSARY)
    .doc_ref(Ref::Str("/run/secrets/clickhouse-client/tls.crt")),
    KeyDesc::new(
        "clickhouse.client_key",
        text(1, 65_536, TextRule::Any),
        "The private key of the client certificate: one PEM block `PRIVATE KEY` (PKCS #8) of an ECDSA P-256 or P-384 key, an Ed25519 key or an RSA key of 2048 to 4096 bits (13.13).",
    )
    .secret()
    .when(CLICKHOUSE_CERTIFICATE)
    .necessary(CLICKHOUSE_CERTIFICATE_NECESSARY)
    .forbidden(CLICKHOUSE_PASSWORD_NECESSARY)
    .doc_ref(Ref::File("/run/secrets/clickhouse-client/tls.key")),
    KeyDesc::new(
        "clickhouse.database",
        text(1, 64, TextRule::NoControl),
        "The default database of the queries: a ClickHouse identifier that matches `^[A-Za-z_][A-Za-z0-9_]{0,63}$`.",
    )
    .both(Ref::Str("analytics")),
    KeyDesc::new("clickhouse.tls.ca_file", Kind::Path, "A PEM file of CA certificates (13.13).")
        .both(Ref::Str("/run/secrets/clickhouse/ca.pem")),
    KeyDesc::new(
        "clickhouse.tls.server_name",
        text(1, 253, TextRule::DnsName),
        "The name that the certificate must hold.",
    )
    .both(Ref::Str("clickhouse")),
    KeyDesc::new(
        "clickhouse.connect_timeout",
        Kind::Duration { min_ms: 100 * MS, max_ms: 60_000 },
        "The longest wait for a connection.",
    )
    .both(Ref::Str("5s")),
    KeyDesc::new(
        "clickhouse.max_execution_time",
        seconds(1, 3600),
        "The longest run of a query (11.24, section 8). A whole number of seconds.",
    )
    .both(Ref::Str("1m")),
    KeyDesc::new(
        "clickhouse.max_result_rows",
        Kind::Integer { min: 1, max: 1_000_000_000 },
        "The most rows of a result.",
    )
    .both(Ref::Int(100_000)),
    KeyDesc::new(
        "clickhouse.max_result_bytes",
        Kind::Size { min: 1_048_576, max: 1_073_741_824 },
        "The most bytes of a result.",
    )
    .both(Ref::Int(33_554_432)),
    KeyDesc::new(
        "clickhouse.max_query_size",
        Kind::Size { min: 262_144, max: 16_777_216 },
        "The largest expanded SQL. Hune also sends it as the setting `max_query_size` (section 7).",
    )
    .both(Ref::Int(1_048_576)),
    KeyDesc::new(
        "clickhouse.max_concurrent",
        Kind::Integer { min: 1, max: 1024 },
        "The most queries at one time on this source.",
    )
    .both(Ref::Int(16)),
    KeyDesc::new("clickhouse.queue_wait", seconds(0, 60), "The longest wait for a place (12.16).")
        .both(Ref::Str("5s")),
    KeyDesc::new(
        "clickhouse.max_concurrent_per_subject",
        Kind::Integer { min: 1, max: 1024 },
        "The most queries at one time for one subject on this source. It is at most `max_concurrent`.",
    )
    .when(AUTHZEN)
    .refs(Ref::Absent, Ref::Int(6)),
    // The ad hoc filters. The key is optional and has no default: absent, no ad hoc filter applies on
    // the source. The reference files hold no such key (`doc_ref` only), so no filter is on by default.
    KeyDesc::new(
        "clickhouse.adhoc_columns",
        Kind::TextList { min_items: 1, max_items: 256, item_min: 1, item_max: 64, rule: TextRule::NoControlNoSpace },
        "The columns that an ad hoc filter of this source can name (4.10c, 7.7a). Each item matches `^[A-Za-z_][A-Za-z0-9_]{0,63}$`, and no item is repeated. The key is optional, with no default: absent, no ad hoc filter applies on this source. Each listed column is exposed to each viewer of a dashboard of the source whose SQL has `$__adhocFilters` (12.9).",
    )
    .manual("never (the key is optional)", "never")
    .doc_ref(Ref::StrList(&["service", "host", "env"])),
    // 13.12a: postgres. The reference files hold no `postgres` block, so each reference value
    // is a value of the reference document only (`doc_ref`).
    KeyDesc::new(
        "postgres.label",
        text(1, 240, TextRule::NoControl),
        "The label in the page and in the action document: 1 to 60 characters.",
    )
    .doc_ref(Ref::Str("Metrics")),
    KeyDesc::new(
        "postgres.host",
        text(1, 253, TextRule::HostOrIp),
        "The one host that Hune connects to (8a.4): a DNS name or an IP address. A Unix socket path is not valid.",
    )
    .doc_ref(Ref::Str("hune-pg-ro")),
    KeyDesc::new("postgres.port", Kind::Integer { min: 1, max: 65535 }, "The port of the host.")
        .doc_ref(Ref::Int(5432)),
    KeyDesc::new(
        "postgres.database",
        text(1, 63, TextRule::NoControl),
        "The database of the connection.",
    )
    .doc_ref(Ref::Str("analytics")),
    KeyDesc::new(
        "postgres.user",
        text(1, 63, TextRule::NoControl),
        "The name of the read-only role (8a.13). The role must not be the role of the store on the same server.",
    )
    .forms(Forms::Vef)
    .doc_ref(Ref::File("/run/secrets/postgres-metrics/username")),
    KeyDesc::new("postgres.password", text(1, 1024, TextRule::Any), "The password of the read-only role.")
        .secret()
        .doc_ref(Ref::File("/run/secrets/postgres-metrics/password")),
    KeyDesc::new(
        "postgres.search_path",
        text(1, 256, TextRule::NoControl),
        "1 to 8 names separated by `,` with no blank. A name matches `^[a-z_][a-z0-9_]{0,62}$`, does not start with `pg_temp` and is not repeated. Hune sends it as the session value (8a.4).",
    )
    .doc_ref(Ref::Str("metrics")),
    KeyDesc::new(
        "postgres.sslmode",
        Kind::Enum(&["verify-full", "disable"]),
        "The value `verify-full` checks the certificate and the name (12.14).",
    )
    .doc_ref(Ref::Str("verify-full")),
    KeyDesc::new("postgres.tls.ca_file", Kind::Path, "A PEM file of CA certificates (13.13).")
        .necessary(TLS_NECESSARY)
        .forbidden(TLS_FORBIDDEN)
        .doc_ref(Ref::Str("/run/secrets/postgres-metrics-ca/ca.crt")),
    KeyDesc::new(
        "postgres.tls.server_name",
        text(1, 253, TextRule::DnsName),
        "The name that the certificate must hold.",
    )
    .necessary(TLS_NECESSARY)
    .forbidden(TLS_FORBIDDEN)
    .doc_ref(Ref::Str("hune-pg-ro")),
    KeyDesc::new(
        "postgres.connect_timeout",
        Kind::Duration { min_ms: 100 * MS, max_ms: 60_000 },
        "The longest time for the connection, the TLS handshake, the login and the setup check (8a.4).",
    )
    .doc_ref(Ref::Str("5s")),
    KeyDesc::new(
        "postgres.max_execution_time",
        seconds(1, 3600),
        "The longest run of a query (11.24, section 8a). A whole number of seconds.",
    )
    .doc_ref(Ref::Str("1m")),
    KeyDesc::new(
        "postgres.max_result_rows",
        Kind::Integer { min: 1, max: 1_000_000_000 },
        "The most rows of a result.",
    )
    .doc_ref(Ref::Int(100_000)),
    KeyDesc::new(
        "postgres.max_result_bytes",
        Kind::Size { min: 1_048_576, max: 1_073_741_824 },
        "The most bytes of a result.",
    )
    .doc_ref(Ref::Int(33_554_432)),
    KeyDesc::new(
        "postgres.max_query_size",
        Kind::Size { min: 262_144, max: 16_777_216 },
        "The largest expanded SQL (section 7). Hune checks it itself.",
    )
    .doc_ref(Ref::Int(1_048_576)),
    KeyDesc::new(
        "postgres.max_concurrent",
        Kind::Integer { min: 1, max: 256 },
        "The most queries at one time on this source, and the size of its pool (8a.9).",
    )
    .doc_ref(Ref::Int(16)),
    KeyDesc::new("postgres.queue_wait", seconds(0, 60), "The longest wait for a place (12.16).")
        .doc_ref(Ref::Str("5s")),
    KeyDesc::new(
        "postgres.max_concurrent_per_subject",
        Kind::Integer { min: 1, max: 256 },
        "The most queries at one time for one subject on this source. It is at most `max_concurrent`.",
    )
    .when(AUTHZEN)
    .doc_ref(Ref::Int(6)),
    // 13.12b: mongodb. The reference files hold no `mongodb` block, so each reference value is a
    // value of the reference document only (`doc_ref`). The keys of one topology are `manual`:
    // the engine does not decide on a key of a labelled block, so the contradiction C26 does.
    KeyDesc::new(
        "mongodb.label",
        text(1, 240, TextRule::NoControl),
        "The label in the page and in the action document: 1 to 60 characters.",
    )
    .doc_ref(Ref::Str("Events")),
    KeyDesc::new(
        "mongodb.topology",
        Kind::Enum(&["direct", "replica_set"]),
        "The value `direct` is one host, with no discovery. The value `replica_set` is the complete list of the members (8b.4).",
    )
    .doc_ref(Ref::Str("direct")),
    KeyDesc::new(
        "mongodb.host",
        text(1, 253, TextRule::HostOrIp),
        "The one host that Hune connects to (8b.4): a DNS name or an IP address. A Unix socket path, a connection string and the scheme `mongodb+srv` are not valid.",
    )
    .manual(MONGO_DIRECT, MONGO_REPLICA_SET)
    .doc_ref(Ref::Str("hune-mongo-ro")),
    KeyDesc::new("mongodb.port", Kind::Integer { min: 1, max: 65535 }, "The port of the host.")
        .manual(MONGO_DIRECT, MONGO_REPLICA_SET)
        .doc_ref(Ref::Int(27017)),
    KeyDesc::new(
        "mongodb.hosts",
        Kind::TextList { min_items: 2, max_items: 7, item_min: 1, item_max: 262, rule: TextRule::NoControlNoSpace },
        "The members of the replica set, all of them (8b.4). Each item is `host:port`, with an IPv6 address in brackets and a port from 1 to 65535. No item is repeated.",
    )
    .manual(MONGO_REPLICA_SET, MONGO_DIRECT)
    .doc_ref(Ref::StrList(&["mongo-0:27017", "mongo-1:27017", "mongo-2:27017"])),
    KeyDesc::new(
        "mongodb.replica_set",
        text(1, 64, TextRule::NoControl),
        "The name of the replica set. It matches `^[A-Za-z0-9][A-Za-z0-9_.-]{0,63}$`.",
    )
    .manual(MONGO_REPLICA_SET, MONGO_DIRECT)
    .doc_ref(Ref::Str("rs0")),
    KeyDesc::new(
        "mongodb.user",
        text(1, 128, TextRule::NoControl),
        "The name of the read-only user (8b.13).",
    )
    .forms(Forms::Vef)
    .doc_ref(Ref::File("/run/secrets/mongodb-events/username")),
    KeyDesc::new("mongodb.password", text(1, 1024, TextRule::Any), "The password of the read-only user.")
        .secret()
        .doc_ref(Ref::File("/run/secrets/mongodb-events/password")),
    KeyDesc::new(
        "mongodb.auth_database",
        text(1, 63, TextRule::NoControl),
        "The database that holds the user. It matches `^[A-Za-z0-9_-]{1,63}$`. It can be `admin`.",
    )
    .doc_ref(Ref::Str("admin")),
    KeyDesc::new(
        "mongodb.databases",
        Kind::TextList { min_items: 1, max_items: 8, item_min: 1, item_max: 63, rule: TextRule::NoControl },
        "The databases that a query can read (7.33). Each item matches `^[A-Za-z0-9_-]{1,63}$` and is not `admin`, `local` or `config`. No item is repeated.",
    )
    .doc_ref(Ref::StrList(&["analytics"])),
    KeyDesc::new(
        "mongodb.collections",
        Kind::TextList { min_items: 1, max_items: 64, item_min: 1, item_max: 100, rule: TextRule::NoControl },
        "The collections that a query can name (7.33). Each item matches `^[A-Za-z0-9_][A-Za-z0-9_.-]{0,99}$` and does not start with `system.`. No item is repeated.",
    )
    .doc_ref(Ref::StrList(&["node_load", "node_events"])),
    KeyDesc::new(
        "mongodb.read_preference",
        Kind::Enum(&["primary", "primaryPreferred", "secondary", "secondaryPreferred", "nearest"]),
        "The read preference of each command (8b.5).",
    )
    .doc_ref(Ref::Str("secondaryPreferred")),
    KeyDesc::new(
        "mongodb.tls_mode",
        Kind::Enum(&["verify-full", "disable"]),
        "The value `verify-full` checks the certificate and the host name (12.14).",
    )
    .doc_ref(Ref::Str("verify-full")),
    KeyDesc::new("mongodb.tls.ca_file", Kind::Path, "A PEM file of CA certificates (13.13).")
        .necessary(MONGO_TLS_NECESSARY)
        .forbidden(MONGO_TLS_FORBIDDEN)
        .doc_ref(Ref::Str("/run/secrets/mongodb-events-ca/ca.crt")),
    KeyDesc::new(
        "mongodb.connect_timeout",
        Kind::Duration { min_ms: 100 * MS, max_ms: 60_000 },
        "The longest time for the connection, the TLS handshake, the login and the server selection (8b.4).",
    )
    .doc_ref(Ref::Str("5s")),
    KeyDesc::new(
        "mongodb.max_execution_time",
        seconds(1, 3600),
        "The longest run of a query (11.24, section 8b). A whole number of seconds.",
    )
    .doc_ref(Ref::Str("1m")),
    KeyDesc::new(
        "mongodb.max_result_rows",
        Kind::Integer { min: 1, max: 1_000_000_000 },
        "The most rows of a result.",
    )
    .doc_ref(Ref::Int(100_000)),
    KeyDesc::new(
        "mongodb.max_result_bytes",
        Kind::Size { min: 1_048_576, max: 1_073_741_824 },
        "The most bytes of a result.",
    )
    .doc_ref(Ref::Int(33_554_432)),
    KeyDesc::new(
        "mongodb.max_query_size",
        Kind::Size { min: 262_144, max: 8_388_608 },
        "The largest BSON size of the expanded command (7.35). Hune checks it itself.",
    )
    .doc_ref(Ref::Int(1_048_576)),
    KeyDesc::new(
        "mongodb.max_concurrent",
        Kind::Integer { min: 1, max: 256 },
        "The most queries at one time on this source (8b.9).",
    )
    .doc_ref(Ref::Int(16)),
    KeyDesc::new("mongodb.queue_wait", seconds(0, 60), "The longest wait for a place (12.16).")
        .doc_ref(Ref::Str("5s")),
    KeyDesc::new(
        "mongodb.max_concurrent_per_subject",
        Kind::Integer { min: 1, max: 256 },
        "The most queries at one time for one subject on this source. It is at most `max_concurrent`.",
    )
    .when(AUTHZEN)
    .doc_ref(Ref::Int(6)),
    // 13.12d: kafka. The reference files hold no `kafka` block, so each reference value is a value of the
    // reference document only (`doc_ref`). The keys `user` and `password` depend on `sasl_mechanism`, a key
    // of the same block: they are `manual`, and the contradiction C43 decides.
    KeyDesc::new(
        "kafka.label",
        text(1, 240, TextRule::NoControl),
        "The label in the page and in the action document: 1 to 60 characters.",
    )
    .doc_ref(Ref::Str("Events")),
    KeyDesc::new(
        "kafka.brokers",
        Kind::TextList { min_items: 1, max_items: 64, item_min: 1, item_max: 262, rule: TextRule::NoControlNoSpace },
        "The brokers of the cluster, all of them: Hune connects to no other host (8c.4). Each item is `host:port`, with an IPv6 address in brackets and a port from 1 to 65535. No item is repeated.",
    )
    .doc_ref(Ref::StrList(&["kafka-0:9093", "kafka-1:9093", "kafka-2:9093"])),
    KeyDesc::new(
        "kafka.tls_mode",
        Kind::Enum(&["verify-full", "disable"]),
        "The value `verify-full` checks the certificate and the host name (12.14).",
    )
    .doc_ref(Ref::Str("verify-full")),
    KeyDesc::new("kafka.tls.ca_file", Kind::Path, "A PEM file of CA certificates (13.13).")
        .necessary(KAFKA_TLS_NECESSARY)
        .forbidden(KAFKA_TLS_FORBIDDEN)
        .doc_ref(Ref::Str("/run/secrets/kafka-events-ca/ca.crt")),
    KeyDesc::new(
        "kafka.sasl_mechanism",
        Kind::Enum(&["none", "plain", "scram-sha-256", "scram-sha-512"]),
        "The SASL mechanism of the login (8c.4). The value `none` sends no login.",
    )
    .doc_ref(Ref::Str("scram-sha-512")),
    KeyDesc::new("kafka.user", text(1, 255, TextRule::NoControl), "The name of the read-only user (8c.14).")
        .forms(Forms::Vef)
        .manual(KAFKA_SASL_NECESSARY, KAFKA_SASL_FORBIDDEN)
        .doc_ref(Ref::File("/run/secrets/kafka-events/username")),
    KeyDesc::new("kafka.password", text(1, 1024, TextRule::Any), "The password of the read-only user.")
        .secret()
        .manual(KAFKA_SASL_NECESSARY, KAFKA_SASL_FORBIDDEN)
        .doc_ref(Ref::File("/run/secrets/kafka-events/password")),
    KeyDesc::new(
        "kafka.client_id",
        text(1, 64, TextRule::NoControl),
        "The client id of each request (8c.12). It matches `^[A-Za-z0-9._-]{1,64}$`.",
    )
    .doc_ref(Ref::Str("hune")),
    KeyDesc::new(
        "kafka.topics",
        Kind::TextList { min_items: 1, max_items: 256, item_min: 1, item_max: 249, rule: TextRule::NoControl },
        "The topics that a query can read (7.44). Each item matches `^[A-Za-z0-9._-]{1,249}$`, is not `.` or `..`, and does not start with `__`. No item is repeated.",
    )
    .doc_ref(Ref::StrList(&["orders", "refunds"])),
    KeyDesc::new(
        "kafka.groups",
        Kind::TextList { min_items: 1, max_items: 256, item_min: 1, item_max: 249, rule: TextRule::NoControl },
        "The consumer groups that a query `lag` can read (7.44). Each item matches `^[A-Za-z0-9._:-]{1,249}$`, and no item is repeated. The key is optional, with no default: absent, no query `lag` runs on this source.",
    )
    .manual("never (the key is optional)", "never")
    .doc_ref(Ref::StrList(&["billing", "audit"])),
    KeyDesc::new(
        "kafka.isolation",
        Kind::Enum(&["read_committed", "read_uncommitted"]),
        "The value `read_committed` hides the records of aborted transactions and reads up to the last stable offset (8c.6).",
    )
    .doc_ref(Ref::Str("read_committed")),
    KeyDesc::new(
        "kafka.connect_timeout",
        Kind::Duration { min_ms: 100 * MS, max_ms: 60_000 },
        "The longest time for the connection, TLS, the version check and the login of one broker (8c.4).",
    )
    .doc_ref(Ref::Str("5s")),
    KeyDesc::new(
        "kafka.max_execution_time",
        seconds(1, 3600),
        "The longest run of a query (11.24, section 8c). A whole number of seconds.",
    )
    .doc_ref(Ref::Str("1m")),
    KeyDesc::new(
        "kafka.max_result_rows",
        Kind::Integer { min: 1, max: 1_000_000_000 },
        "The most rows of a result.",
    )
    .doc_ref(Ref::Int(100_000)),
    KeyDesc::new(
        "kafka.max_result_bytes",
        Kind::Size { min: 1_048_576, max: 1_073_741_824 },
        "The most bytes of a result.",
    )
    .doc_ref(Ref::Int(33_554_432)),
    KeyDesc::new(
        "kafka.max_scan_offsets",
        Kind::Integer { min: 1, max: 100_000_000 },
        "The most offsets in the ranges of one query `messages` (7.41).",
    )
    .doc_ref(Ref::Int(1_000_000)),
    KeyDesc::new(
        "kafka.max_fetch_bytes",
        Kind::Size { min: 1_048_576, max: 1_073_741_824 },
        "The most bytes of fetch answers and of decompressed records for one query (8c.7).",
    )
    .doc_ref(Ref::Int(268_435_456)),
    KeyDesc::new(
        "kafka.max_batch_bytes",
        Kind::Size { min: 1_048_576, max: 67_108_864 },
        "The largest record batch, compressed or decompressed, that Hune reads (8c.7). It is at most `max_fetch_bytes`.",
    )
    .doc_ref(Ref::Int(8_388_608)),
    KeyDesc::new(
        "kafka.max_partitions",
        Kind::Integer { min: 1, max: 4096 },
        "The most partitions that one query reads (8c.7).",
    )
    .doc_ref(Ref::Int(256)),
    KeyDesc::new(
        "kafka.max_concurrent",
        Kind::Integer { min: 1, max: 256 },
        "The most queries at one time on this source (8c.10).",
    )
    .doc_ref(Ref::Int(16)),
    KeyDesc::new("kafka.queue_wait", seconds(0, 60), "The longest wait for a place (12.16).")
        .doc_ref(Ref::Str("5s")),
    KeyDesc::new(
        "kafka.max_concurrent_per_subject",
        Kind::Integer { min: 1, max: 256 },
        "The most queries at one time for one subject on this source. It is at most `max_concurrent`.",
    )
    .when(AUTHZEN)
    .doc_ref(Ref::Int(6)),
    // 13.12p: prometheus. The reference files hold no `prometheus` block, so each reference value is a value of the
    // reference document only (`doc_ref`). The keys `user`, `password` and `token` depend on `auth`, and the pair
    // `header_name` and `header_value` depends on itself: they are `manual`, and C61 and C63 decide.
    KeyDesc::new(
        "prometheus.label",
        text(1, 240, TextRule::NoControl),
        "The label in the page and in the action document: 1 to 60 characters.",
    )
    .doc_ref(Ref::Str("Metrics")),
    KeyDesc::new(
        "prometheus.url",
        text(1, 2048, TextRule::NoControl),
        "The HTTP API of the server: a URL with the scheme `http` or `https`, a host, an optional port and an optional path prefix (13.13). It has no query, fragment or user info.",
    )
    .doc_ref(Ref::Str("https://prometheus:9090")),
    KeyDesc::new("prometheus.tls.ca_file", Kind::Path, "A PEM file of CA certificates (13.13).")
        .necessary(PROM_TLS_NECESSARY)
        .forbidden(PROM_TLS_FORBIDDEN)
        .doc_ref(Ref::Str("/run/secrets/prometheus-ca/ca.crt")),
    KeyDesc::new(
        "prometheus.tls.server_name",
        text(1, 253, TextRule::DnsName),
        "The name that the certificate must hold.",
    )
    .necessary(PROM_TLS_NECESSARY)
    .forbidden(PROM_TLS_FORBIDDEN)
    .doc_ref(Ref::Str("prometheus")),
    KeyDesc::new(
        "prometheus.auth",
        Kind::Enum(&["none", "basic", "bearer"]),
        "The credential of each request (8d.4). The value `none` sends no credential.",
    )
    .doc_ref(Ref::Str("basic")),
    KeyDesc::new(
        "prometheus.user",
        text(1, 255, TextRule::NoControl),
        "The user of `basic`. It holds no `:`.",
    )
    .forms(Forms::Vef)
    .manual(PROM_BASIC_NECESSARY, PROM_BASIC_FORBIDDEN)
    .doc_ref(Ref::File("/run/secrets/prometheus/username")),
    KeyDesc::new("prometheus.password", text(1, 1024, TextRule::Any), "The password of `basic`.")
        .secret()
        .manual(PROM_BASIC_NECESSARY, PROM_BASIC_FORBIDDEN)
        .doc_ref(Ref::File("/run/secrets/prometheus/password")),
    KeyDesc::new(
        "prometheus.token",
        text(1, 4096, TextRule::Any),
        "The token of `bearer`: 1 to 4096 bytes of the characters of RFC 6750 (13.13).",
    )
    .secret()
    .manual(PROM_BEARER_NECESSARY, PROM_BEARER_FORBIDDEN)
    .doc_ref(Ref::File("/run/secrets/prometheus/token")),
    KeyDesc::new(
        "prometheus.header_name",
        text(1, 64, TextRule::NoControlNoSpace),
        "One more header of each request, for example a tenant header (13.13). The key is optional, with no default: absent, Hune sends no such header.",
    )
    .manual(PROM_HEADER_NAME_NECESSARY, "never")
    .doc_ref(Ref::Str("X-Scope-OrgID")),
    KeyDesc::new(
        "prometheus.header_value",
        text(1, 1024, TextRule::Any),
        "The value of the header: visible ASCII characters and spaces, with no space at either end.",
    )
    .secret()
    .manual(PROM_HEADER_VALUE_NECESSARY, "never")
    .doc_ref(Ref::File("/run/secrets/prometheus/tenant")),
    KeyDesc::new(
        "prometheus.scrape_interval",
        seconds(1, 3600),
        "The scrape interval of the server. It is the floor of the interval and the base of `$__rate_interval` (7.51, 7.54).",
    )
    .doc_ref(Ref::Str("15s")),
    KeyDesc::new(
        "prometheus.flags_check",
        Kind::Enum(&["required", "none"]),
        "The value `required`: the probe reads the start flags and refuses a write route (8d.11). The value `none`: the server shows no flags, and the start gives the warning W13.",
    )
    .doc_ref(Ref::Str("required")),
    KeyDesc::new(
        "prometheus.connect_timeout",
        Kind::Duration { min_ms: 100 * MS, max_ms: 60_000 },
        "The longest time for the connection and the TLS handshake.",
    )
    .doc_ref(Ref::Str("5s")),
    KeyDesc::new(
        "prometheus.max_execution_time",
        seconds(1, 3600),
        "The member `timeout` of each query (11.24, section 8d). A whole number of seconds.",
    )
    .doc_ref(Ref::Str("1m")),
    KeyDesc::new(
        "prometheus.max_result_rows",
        Kind::Integer { min: 1, max: 1_000_000_000 },
        "The most samples of a range query, series of an instant query, or names of a variable query.",
    )
    .doc_ref(Ref::Int(100_000)),
    KeyDesc::new(
        "prometheus.max_result_bytes",
        Kind::Size { min: 1_048_576, max: 1_073_741_824 },
        "The most bytes of an answer, of the decoded answer and of a frame (8d.6).",
    )
    .doc_ref(Ref::Int(33_554_432)),
    KeyDesc::new(
        "prometheus.max_series",
        Kind::Integer { min: 1, max: 100_000 },
        "The most series of an answer (8d.6).",
    )
    .doc_ref(Ref::Int(2000)),
    KeyDesc::new(
        "prometheus.max_query_size",
        Kind::Size { min: 1024, max: 65_536 },
        "The largest final PromQL text (7.55). The upper bound is 64 KiB: some servers need a time that grows with the square of the text (8d.14).",
    )
    .doc_ref(Ref::Int(16_384)),
    KeyDesc::new(
        "prometheus.max_concurrent",
        Kind::Integer { min: 1, max: 256 },
        "The most queries at one time on this source (8d.9).",
    )
    .doc_ref(Ref::Int(16)),
    KeyDesc::new("prometheus.queue_wait", seconds(0, 60), "The longest wait for a place (12.16).")
        .doc_ref(Ref::Str("5s")),
    KeyDesc::new(
        "prometheus.max_concurrent_per_subject",
        Kind::Integer { min: 1, max: 256 },
        "The most queries at one time for one subject on this source. It is at most `max_concurrent`.",
    )
    .when(AUTHZEN)
    .doc_ref(Ref::Int(6)),
    // 13.12e: mysql. The reference files hold no `mysql` block, so each reference value is a value of the
    // reference document only (`doc_ref`). The rule C74 compares `auth_plugin` with `tls_mode`: two keys of the
    // same block, so the table needs no mode for them.
    KeyDesc::new(
        "mysql.label",
        text(1, 240, TextRule::NoControl),
        "The label in the page and in the action document: 1 to 60 characters.",
    )
    .doc_ref(Ref::Str("Shop")),
    KeyDesc::new(
        "mysql.host",
        text(1, 253, TextRule::HostOrIp),
        "The one host that Hune connects to (8e.4): a DNS name or an IP address. A Unix socket path and a connection string are not valid. The certificate of the server MUST hold this name.",
    )
    .doc_ref(Ref::Str("hune-mysql-ro")),
    KeyDesc::new("mysql.port", Kind::Integer { min: 1, max: 65535 }, "The port of the host.")
        .doc_ref(Ref::Int(3306)),
    KeyDesc::new(
        "mysql.database",
        text(1, 64, TextRule::NoControl),
        "The default database of the connection (8e.4). It matches `^[A-Za-z0-9_]{1,64}$`. A query can name another database that the account can read.",
    )
    .doc_ref(Ref::Str("shop")),
    KeyDesc::new("mysql.user", text(1, 80, TextRule::NoControl), "The name of the read-only account (8e.14).")
        .forms(Forms::Vef)
        .doc_ref(Ref::File("/run/secrets/mysql-shop/username")),
    KeyDesc::new("mysql.password", text(1, 1024, TextRule::Any), "The password of the read-only account.")
        .secret()
        .doc_ref(Ref::File("/run/secrets/mysql-shop/password")),
    KeyDesc::new(
        "mysql.auth_plugin",
        Kind::Enum(&["caching_sha2_password", "mysql_native_password"]),
        "The only plugin of the login (8e.4). The plugin `caching_sha2_password` needs `tls_mode = \"verify-full\"` (C74).",
    )
    .doc_ref(Ref::Str("caching_sha2_password")),
    KeyDesc::new(
        "mysql.tls_mode",
        Kind::Enum(&["verify-full", "disable"]),
        "The value `verify-full` checks the certificate and the host name (12.14).",
    )
    .doc_ref(Ref::Str("verify-full")),
    KeyDesc::new("mysql.tls.ca_file", Kind::Path, "A PEM file of CA certificates (13.13).")
        .necessary(MYSQL_TLS_NECESSARY)
        .forbidden(MYSQL_TLS_FORBIDDEN)
        .doc_ref(Ref::Str("/run/secrets/mysql-shop-ca/ca.crt")),
    KeyDesc::new(
        "mysql.connect_timeout",
        Kind::Duration { min_ms: 100 * MS, max_ms: 60_000 },
        "The longest time for the connection, the TLS handshake, the login and the session setup (8e.4, 8e.5).",
    )
    .doc_ref(Ref::Str("5s")),
    KeyDesc::new(
        "mysql.max_execution_time",
        seconds(1, 3600),
        "The longest run of a query (11.24, section 8e). A whole number of seconds. It sets the time limit of the session and the base of the deadline (8e.8).",
    )
    .doc_ref(Ref::Str("1m")),
    KeyDesc::new(
        "mysql.max_result_rows",
        Kind::Integer { min: 1, max: 1_000_000_000 },
        "The most rows of a result.",
    )
    .doc_ref(Ref::Int(100_000)),
    KeyDesc::new(
        "mysql.max_result_bytes",
        Kind::Size { min: 1_048_576, max: 1_073_741_824 },
        "The most bytes of a result.",
    )
    .doc_ref(Ref::Int(33_554_432)),
    KeyDesc::new(
        "mysql.max_query_size",
        Kind::Size { min: 262_144, max: 16_777_216 },
        "The largest expanded SQL (section 7). Hune checks it itself.",
    )
    .doc_ref(Ref::Int(1_048_576)),
    KeyDesc::new(
        "mysql.max_concurrent",
        Kind::Integer { min: 1, max: 256 },
        "The most queries at one time on this source, and the size of its pool (8e.10).",
    )
    .doc_ref(Ref::Int(16)),
    KeyDesc::new("mysql.queue_wait", seconds(0, 60), "The longest wait for a place (12.16).")
        .doc_ref(Ref::Str("5s")),
    KeyDesc::new(
        "mysql.max_concurrent_per_subject",
        Kind::Integer { min: 1, max: 256 },
        "The most queries at one time for one subject on this source. It is at most `max_concurrent`.",
    )
    .when(AUTHZEN)
    .doc_ref(Ref::Int(6)),
    // 13.12r: redis. The reference files hold no `redis` block, so each reference value is a value of the
    // reference document only (`doc_ref`). Each key has no default, except the eight keys of 13.2, rule 7.
    KeyDesc::new(
        "redis.label",
        text(1, 240, TextRule::NoControl),
        "The label in the page and in the action document: 1 to 60 characters.",
    )
    .doc_ref(Ref::Str("Cache")),
    KeyDesc::new(
        "redis.host",
        text(1, 253, TextRule::HostOrIp),
        "The one host that Hune connects to (8f.4): a DNS name or an IP address, with no port. A Unix socket path, a URL, a login and a port are not valid.",
    )
    .doc_ref(Ref::Str("keydb")),
    KeyDesc::new("redis.port", Kind::Integer { min: 1, max: 65535 }, "The port of the host.")
        .doc_ref(Ref::Int(6379)),
    KeyDesc::new(
        "redis.tls_mode",
        Kind::Enum(&["verify-full", "disable"]),
        "The value `verify-full` checks the certificate and the host name (12.14).",
    )
    .doc_ref(Ref::Str("verify-full")),
    KeyDesc::new("redis.tls.ca_file", Kind::Path, "A PEM file of CA certificates (13.13).")
        .necessary(REDIS_TLS_NECESSARY)
        .forbidden(REDIS_TLS_FORBIDDEN)
        .doc_ref(Ref::Str("/run/secrets/redis-cache-ca/ca.crt")),
    KeyDesc::new(
        "redis.user",
        text(1, 128, TextRule::NoControlNoSpace),
        "The ACL user of 8f.14: 1 to 128 bytes from `!` to `~`. The value `default` is not valid.",
    )
    .forms(Forms::Vef)
    .doc_ref(Ref::File("/run/secrets/redis-cache/username")),
    KeyDesc::new("redis.password", text(1, 1024, TextRule::Any), "The password of the ACL user.")
        .secret()
        .doc_ref(Ref::File("/run/secrets/redis-cache/password")),
    KeyDesc::new(
        "redis.account_check",
        Kind::Enum(&["acl", "none"]),
        "The value `acl` makes the probe read the rules of the account with ACL GETUSER and refuse an account that can do more than read (8f.13). The value `none` makes the probe skip this check (W18).",
    )
    .doc_ref(Ref::Str("acl")),
    KeyDesc::new(
        "redis.keys",
        Kind::TextList { min_items: 1, max_items: 256, item_min: 1, item_max: 512, rule: TextRule::PrintableAscii },
        "The keys that a query can read. Each item is a key pattern of 7.83 with a prefix of 1 byte or more. No item is repeated.",
    )
    .doc_ref(Ref::StrList(&["rpc:ban:*", "hb:*"])),
    KeyDesc::new(
        "redis.redact",
        Kind::TextList { min_items: 0, max_items: 256, item_min: 1, item_max: 512, rule: TextRule::PrintableAscii },
        "The keys whose values Hune never reads. Each item is a key pattern of 7.83, and `*` alone is valid. No item is repeated. The key has no default: `[]` redacts no value.",
    )
    .doc_ref(Ref::StrList(&["rpc:token:*"])),
    KeyDesc::new(
        "redis.connect_timeout",
        Kind::Duration { min_ms: 100 * MS, max_ms: 60_000 },
        "The longest time for the connection, TLS and the login (8f.4).",
    )
    .doc_ref(Ref::Str("5s")),
    KeyDesc::new(
        "redis.max_execution_time",
        seconds(1, 3600),
        "The longest run of a query (11.24, section 8f). A whole number of seconds.",
    )
    .doc_ref(Ref::Str("30s")),
    KeyDesc::new(
        "redis.max_result_rows",
        Kind::Integer { min: 1, max: 1_000_000_000 },
        "The most rows of a result.",
    )
    .doc_ref(Ref::Int(10_000)),
    KeyDesc::new(
        "redis.max_result_bytes",
        Kind::Size { min: 1_048_576, max: 1_073_741_824 },
        "The most bytes of a result.",
    )
    .doc_ref(Ref::Int(16_777_216)),
    KeyDesc::new(
        "redis.max_value_bytes",
        Kind::Size { min: 1024, max: 67_108_864 },
        "The largest value, field, item or member that Hune reads (8f.7). It is at most `max_result_bytes`.",
    )
    .doc_ref(Ref::Int(1_048_576)),
    KeyDesc::new(
        "redis.max_scan_steps",
        Kind::Integer { min: 1, max: 1_000_000 },
        "The most calls of SCAN, HSCAN or SSCAN in one query (7.85).",
    )
    .doc_ref(Ref::Int(10_000)),
    KeyDesc::new(
        "redis.scan_count",
        Kind::Integer { min: 10, max: 1000 },
        "The value of `COUNT` of each call of SCAN, HSCAN or SSCAN (8f.5). A higher value blocks the other clients of the server for a longer time (8f.7).",
    )
    .doc_ref(Ref::Int(100)),
    KeyDesc::new(
        "redis.max_concurrent",
        Kind::Integer { min: 1, max: 256 },
        "The most queries at one time on this source (8f.10).",
    )
    .doc_ref(Ref::Int(4)),
    KeyDesc::new("redis.queue_wait", seconds(0, 60), "The longest wait for a place (12.16).")
        .doc_ref(Ref::Str("5s")),
    KeyDesc::new(
        "redis.max_concurrent_per_subject",
        Kind::Integer { min: 1, max: 256 },
        "The most queries at one time for one subject on this source. It is at most `max_concurrent`.",
    )
    .when(AUTHZEN)
    .doc_ref(Ref::Int(2)),
    // 13.12c: geomap. The block is optional. In the block each key is necessary, and each key accepts
    // the value form only: the values are public. The reference files hold no block `geomap` (`doc_ref` only).
    KeyDesc::new(
        "geomap.tile_url",
        text(16, 512, TextRule::PrintableAscii),
        "The template of the URL of a tile (13.12c). It has `https://`, a lower-case DNS name with a dot, an optional port and a path. The path holds `{z}`, `{x}` and `{y}` once each. An optional fixed query can follow. The page loads each tile as an image. The directive `img-src` gets the host and the path up to the last `/` before the first placeholder (12.8).",
    )
    .necessary(GEOMAP_NECESSARY)
    .doc_ref(Ref::Str("https://tiles.example.org/osm/{z}/{x}/{y}.png")),
    KeyDesc::new(
        "geomap.attribution",
        text(1, 800, TextRule::NoControl),
        "The attribution of the tiles: 1 to 200 characters, with no bidirectional control, no zero-width character and no line or paragraph separator. The page shows it as text, with no link.",
    )
    .necessary(GEOMAP_NECESSARY)
    .doc_ref(Ref::Str("Map tiles: example.org")),
    KeyDesc::new(
        "geomap.max_zoom",
        Kind::Integer { min: 0, max: super::geomap::MAX_ZOOM_BOUND },
        "The highest zoom of a map. The lowest zoom is 0.",
    )
    .necessary(GEOMAP_NECESSARY)
    .doc_ref(Ref::Int(19)),
    // 29.4: alerting. No key of the block has a default (29.1). Each key except `enabled` and `ca_file` is necessary
    // with `enabled = true` and forbidden with `enabled = false` (C97).
    KeyDesc::new(
        "alerting.enabled",
        Kind::Bool,
        "The value `true` starts the module: the leader, the scheduler and the dispatcher (26.10, 26.11, 26.13), the routes of section 30 and the actions of 27.2. It needs the PostgreSQL store as the primary store, or `storage.read_only = true` (C90). The state database follows 26.1a (C101).",
    )
    .refs(Ref::Bool(false), Ref::Bool(true)),
    KeyDesc::new(
        "alerting.min_interval",
        seconds(1, 3600),
        "The lowest `every` of an alert (class C, 22.5). It is at least `alerting.max_evaluation_time` (C91): a run ends before the next run of the fastest alert. A floor above 1h would refuse an hourly alert.",
    )
    .when(ALERTING_ON)
    .refs(Ref::Absent, Ref::Str("30s")),
    KeyDesc::new(
        "alerting.max_evaluation_time",
        seconds(1, 600),
        "The longest wall time of one run, from its start to its last expression. The run then stops with the run code `evaluation_timeout` (24.12). It also bounds the deadline of each query of the run (24.3). Above 10 minutes, one run holds a place of the leader for too long.",
    )
    .when(ALERTING_ON)
    .refs(Ref::Absent, Ref::Str("30s")),
    KeyDesc::new(
        "alerting.max_concurrent_evaluations",
        Kind::Integer { min: 1, max: 256 },
        "The most runs at one time on the leader (24.3). Each run holds up to `alerting.max_cells` cells, so the key bounds the memory of the runs: at most `max_concurrent_evaluations` x `max_cells` x 16 bytes (W31).",
    )
    .when(ALERTING_ON)
    .refs(Ref::Absent, Ref::Int(8)),
    KeyDesc::new(
        "alerting.max_series",
        Kind::Integer { min: 1, max: 10_000 },
        "The most series or items of one ref, and of the condition (23.23). Above it, the run error `too_many_series`; Hune never cuts the data. A decided run writes one value row for each condition series, in one transaction (26.12). The upper bound keeps this transaction under 10000 value rows, and 40000 rows of series and of members. It is at most `alerting.max_cells` (C95).",
    )
    .when(ALERTING_ON)
    .refs(Ref::Absent, Ref::Int(1000)),
    KeyDesc::new(
        "alerting.max_cells",
        Kind::Integer { min: 1000, max: 100_000_000 },
        "The most cells that one run holds at one time, over all its refs: one for each item of a ref, and one for each point of a series (23.23). Above it, the run error `too_many_cells`; Hune never cuts the data. One cell costs 16 bytes: a time of 8 bytes and a double of 8 bytes. Thus 100000000 cells take 1.6 GB, the most that one run can hold. The lower bound holds 8 small queries of 125 points.",
    )
    .when(ALERTING_ON)
    .refs(Ref::Absent, Ref::Int(1_000_000)),
    KeyDesc::new(
        "alerting.max_silence",
        Kind::Duration { min_ms: 60_000, max_ms: 720 * 3_600_000 },
        "The longest silence: `end_ms` minus `start_ms` (25.13, 30.16). The bound of 30 days keeps a silence from a permanent mute.",
    )
    .when(ALERTING_ON)
    .refs(Ref::Absent, Ref::Str("168h")),
    KeyDesc::new(
        "alerting.quick_silence",
        Kind::Duration { min_ms: 60_000, max_ms: 720 * 3_600_000 },
        "The length of the silence that the Silence button of a card or of a group card makes, with the fixed note \"Silenced from the card\" (25.13, 30a.17). It is at most `alerting.max_silence` (C94). The session gives the value to the page (30.18).",
    )
    .when(ALERTING_ON)
    .refs(Ref::Absent, Ref::Str("1h")),
    KeyDesc::new(
        "alerting.value_retention",
        Kind::Duration { min_ms: 3_600_000, max_ms: 2160 * 3_600_000 },
        "How long a stored value and a row of the run log stay (24.9, 24.10, 26.9). The lower bound is the shortest useful chart. The upper bound of 90 days bounds the tables: an alert with 100 series and `every = \"1m\"` writes 144000 value rows a day.",
    )
    .when(ALERTING_ON)
    .refs(Ref::Absent, Ref::Str("720h")),
    KeyDesc::new(
        "alerting.incident_retention",
        Kind::Duration { min_ms: 3_600_000, max_ms: 8760 * 3_600_000 },
        "How long a closed incident stays, with the rows that 26.9 attaches to it. An open incident is never removed. The upper bound is one year: an incident is rare and small.",
    )
    .when(ALERTING_ON)
    .refs(Ref::Absent, Ref::Str("2160h")),
    KeyDesc::new(
        "alerting.transition_retention",
        Kind::Duration { min_ms: 3_600_000, max_ms: 8760 * 3_600_000 },
        "How long a transition stays (25.15, 26.9). It is at most `alerting.incident_retention` (C93): a transition has no meaning without its incident.",
    )
    .when(ALERTING_ON)
    .refs(Ref::Absent, Ref::Str("720h")),
    KeyDesc::new(
        "alerting.repeat_interval",
        Kind::Duration { min_ms: 60_000, max_ms: 168 * 3_600_000 },
        "The time between two `REPEAT` messages of one pair (25.12). It is more than `alerting.group_window` (C92). The upper bound is one week: a longer wait hides an incident that stays open.",
    )
    .when(ALERTING_ON)
    .refs(Ref::Absent, Ref::Str("4h")),
    KeyDesc::new(
        "alerting.group_window",
        seconds(1, 3600),
        "The grouping window of 25.11: Hune adds it to the due time of each message row (25.8). The value `0s` is not valid: give `1s` for the shortest wait. Above 1h, the first message of an incident comes too late.",
    )
    .when(ALERTING_ON)
    .refs(Ref::Absent, Ref::Str("30s")),
    KeyDesc::new(
        "alerting.max_series_listed",
        Kind::Integer { min: 1, max: 100 },
        "The most series lines of one message, then the line `and <N> more` (28.3). A line holds a series key of 512 bytes at most, a value text of 28.11 and a level: about 1,000 bytes. So 100 lines keep the text of 28.3 under 100 KiB. 28.3 gives the rule for a type with a smaller limit.",
    )
    .when(ALERTING_ON)
    .refs(Ref::Absent, Ref::Int(20)),
    KeyDesc::new(
        "alerting.public_url",
        text(1, 512, TextRule::NoControl),
        "An absolute URL with the scheme `https` or `http`, a host, an optional port and an optional path with no `/` at its end. No query, fragment or user info (29.7). The path followed by `/` is `server.base_path` (C96). Each message has the line `link: <public_url>/alerts#alert=<uid>` (28.3). The bound of 512 bytes keeps the longest text with no series line under the limit of `discord` (28.3 rule 15).",
    )
    .when(ALERTING_ON)
    .refs(Ref::Absent, Ref::Str("https://hune.example.org")),
    KeyDesc::new(
        "alerting.ca_file",
        Kind::Path,
        "A PEM file of CA certificates (13.13): the trust roots of the TLS link of each channel with TLS (28.2 rule 2). Hune uses no system store (12.14), so the file holds the root of each host of such a channel, a public host too.",
    )
    .when_optional(ALERTING_ON, "`alerting.enabled = true` and the file has a channel with TLS")
    .forbidden("`alerting.enabled = false`, or the file has no channel with TLS (C100)")
    .refs(Ref::Absent, Ref::Str("/run/secrets/alerting-ca/ca.pem")),
    // 29.4a: alerting.postgres. The connection keys of `storage.postgres` (13.10), with the same kinds, forms and checks,
    // and no key of a store. No reference file holds the block, so each value is a value of the reference document only.
    KeyDesc::new(
        "alerting.postgres.host",
        text(1, 253, TextRule::HostOrIp),
        "The host of the PostgreSQL server of the state database. Give the primary server itself, never a pooler (26.1a rule 13).",
    )
    .necessary(STATE_NECESSARY)
    .doc_ref(Ref::Str("hune-alerting-rw")),
    KeyDesc::new("alerting.postgres.port", Kind::Integer { min: 1, max: 65535 }, "The port of the PostgreSQL server.")
        .necessary(STATE_NECESSARY)
        .doc_ref(Ref::Int(5432)),
    KeyDesc::new("alerting.postgres.database", text(1, 63, TextRule::NoControl), "The name of the state database.")
        .necessary(STATE_NECESSARY)
        .doc_ref(Ref::Str("hune_alerting")),
    KeyDesc::new(
        "alerting.postgres.user",
        text(1, 63, TextRule::NoControl),
        "The name of the application role: the role of `serve` (5.25).",
    )
    .forms(Forms::Vef)
    .necessary(STATE_NECESSARY)
    .doc_ref(Ref::File("/run/secrets/alerting-pg/username")),
    KeyDesc::new("alerting.postgres.password", text(1, 1024, TextRule::Any), "The password of the application role.")
        .secret()
        .necessary(STATE_NECESSARY)
        .doc_ref(Ref::File("/run/secrets/alerting-pg/password")),
    KeyDesc::new(
        "alerting.postgres.sslmode",
        Kind::Enum(&["verify-full", "disable"]),
        "The value `verify-full` checks the certificate and the name (12.14).",
    )
    .necessary(STATE_NECESSARY)
    .doc_ref(Ref::Str("verify-full")),
    KeyDesc::new("alerting.postgres.tls.ca_file", Kind::Path, "A PEM file of CA certificates (13.13).")
        .necessary(STATE_TLS_NECESSARY)
        .forbidden(STATE_TLS_FORBIDDEN)
        .doc_ref(Ref::Str("/run/secrets/alerting-pg-ca/ca.crt")),
    KeyDesc::new(
        "alerting.postgres.tls.server_name",
        text(1, 253, TextRule::DnsName),
        "The name that the certificate must hold.",
    )
    .necessary(STATE_TLS_NECESSARY)
    .forbidden(STATE_TLS_FORBIDDEN)
    .doc_ref(Ref::Str("hune-alerting-rw")),
    KeyDesc::new(
        "alerting.postgres.max_connections",
        Kind::Integer { min: 2, max: 64 },
        "The size of the pool of the routes of the state. The lock session is not in the pool (26.10 rule 1).",
    )
    .necessary(STATE_NECESSARY)
    .doc_ref(Ref::Int(4)),
    KeyDesc::new("alerting.postgres.connect_timeout", seconds(1, 60), "The longest wait for a connection.")
        .necessary(STATE_NECESSARY)
        .doc_ref(Ref::Str("5s")),
    KeyDesc::new(
        "alerting.postgres.statement_timeout",
        Kind::Duration { min_ms: 100 * MS, max_ms: 60_000 },
        "The longest statement. Hune also uses it as `idle_in_transaction_session_timeout` (5.23).",
    )
    .necessary(STATE_NECESSARY)
    .doc_ref(Ref::Str("10s")),
    KeyDesc::new(
        "alerting.postgres.schema_lock_timeout",
        seconds(1, 600),
        "The longest wait for the schema lock, and for each lock of the schema work (26.1a rule 6). The key has no default.",
    )
    .necessary(STATE_NECESSARY)
    .doc_ref(Ref::Str("60s")),
    KeyDesc::new(
        "alerting.postgres.owner.host",
        text(1, 253, TextRule::HostOrIp),
        "The host of the owner connection. Give the primary server itself, never a pooler.",
    )
    .necessary(STATE_NECESSARY)
    .doc_ref(Ref::Str("hune-alerting-rw")),
    KeyDesc::new(
        "alerting.postgres.owner.port",
        Kind::Integer { min: 1, max: 65535 },
        "The port of the owner connection.",
    )
    .necessary(STATE_NECESSARY)
    .doc_ref(Ref::Int(5432)),
    KeyDesc::new(
        "alerting.postgres.owner.user",
        text(1, 63, TextRule::NoControl),
        "The name of the owner role: the role that owns the database. It differs from `alerting.postgres.user` (C102).",
    )
    .forms(Forms::Vef)
    .necessary(STATE_NECESSARY)
    .doc_ref(Ref::File("/run/secrets/alerting-pg-owner/username")),
    KeyDesc::new("alerting.postgres.owner.password", text(1, 1024, TextRule::Any), "The password of the owner role.")
        .secret()
        .necessary(STATE_NECESSARY)
        .doc_ref(Ref::File("/run/secrets/alerting-pg-owner/password")),
    KeyDesc::new(
        "alerting.postgres.owner.statement_timeout",
        seconds(1, 3600),
        "The longest statement of the schema work. The owner session uses `alerting.postgres.connect_timeout` as its `idle_in_transaction_session_timeout`. The value is more than `alerting.postgres.schema_lock_timeout` (C103).",
    )
    .necessary(STATE_NECESSARY)
    .doc_ref(Ref::Str("120s")),
    // 29.5: channel. The key `type` is the local mode key: the keys of a type exist only with that type (C98). The keys
    // `base_url`, `plain_http` and `user` have one variant for each type that uses them. The reference values of the types
    // `telegram`, `portal` and `webhook` come from the reference blocks (`CHANNEL_REFERENCES`). Each other value is a
    // value of the reference document only (`doc_ref`).
    KeyDesc::new(
        "channel.type",
        Kind::Enum(&["portal", "webhook", "telegram", "discord", "email"]),
        "The type of the channel (28.1). It chooses the keys of the block.",
    ),
    KeyDesc::new(
        "channel.label",
        text(1, 240, TextRule::NoControl),
        "The label in the page and in the action document (27.5): 1 to 60 characters.",
    ),
    KeyDesc::new(
        "channel.timeout",
        seconds(1, 60),
        "The longest time of one attempt, from the connection to the end of the answer (28.9). A longer attempt fails.",
    ),
    KeyDesc::new(
        "channel.base_url",
        text(1, 2048, TextRule::NoControl),
        "The server of the Bot API: a URL with the scheme `https`, a host and an optional port. No path, query, fragment or user info (29.7).",
    )
    .when(CHANNEL_TELEGRAM)
    .necessary(CHANNEL_TELEGRAM_NECESSARY)
    .forbidden(CHANNEL_OTHER_TYPE),
    KeyDesc::new(
        "channel.bot_token",
        text(1, 256, TextRule::NoControlNoSpace),
        "The token of the bot.",
    )
    .secret()
    .when(CHANNEL_TELEGRAM)
    .necessary(CHANNEL_TELEGRAM_NECESSARY)
    .forbidden(CHANNEL_OTHER_TYPE),
    KeyDesc::new(
        "channel.chat_id",
        text(1, 33, TextRule::NoControlNoSpace),
        "The chat that gets the messages. It matches `^-?[0-9]{1,20}$` or `^@[A-Za-z0-9_]{5,32}$` (29.7).",
    )
    .when(CHANNEL_TELEGRAM)
    .necessary(CHANNEL_TELEGRAM_NECESSARY)
    .forbidden(CHANNEL_OTHER_TYPE),
    KeyDesc::new(
        "channel.webhook_url",
        text(1, 2048, TextRule::NoControl),
        "A URL with the scheme `https`, a host, an optional port and a path. No query, fragment or user info (29.7). The URL holds the token of the webhook, so the key is a secret.",
    )
    .secret()
    .when(CHANNEL_DISCORD)
    .necessary(CHANNEL_DISCORD_NECESSARY)
    .forbidden(CHANNEL_OTHER_TYPE)
    .doc_ref(Ref::File("/run/secrets/discord/webhook")),
    KeyDesc::new(
        "channel.base_url",
        text(1, 2048, TextRule::NoControl),
        "The portal of the Inbox (28.4): a URL with the scheme `https`, or `http` with `plain_http = true` (C104), a host and an optional port. No path, query, fragment or user info (29.7).",
    )
    .when(CHANNEL_PORTAL)
    .necessary(CHANNEL_PORTAL_NECESSARY)
    .forbidden(CHANNEL_OTHER_TYPE),
    KeyDesc::new(
        "channel.plain_http",
        Kind::Bool,
        "The value `true` sends each request with no TLS, on a private network only (28.2 rule 11). It must agree with the scheme of `base_url` (C104).",
    )
    .when(CHANNEL_PORTAL)
    .necessary(CHANNEL_PORTAL_NECESSARY)
    .forbidden(CHANNEL_OTHER_TYPE),
    KeyDesc::new(
        "channel.api_key",
        text(5, 256, TextRule::NoControlNoSpace),
        "The key of a sender of the Inbox. It starts with `api_` (29.7). The portal limits what it can do.",
    )
    .secret()
    .when(CHANNEL_PORTAL)
    .necessary(CHANNEL_PORTAL_NECESSARY)
    .forbidden(CHANNEL_OTHER_TYPE),
    KeyDesc::new(
        "channel.group",
        text(1, 64, TextRule::NoControlNoSpace),
        "The id of an Inbox group: 1 to 64 characters of `a-z`, `0-9`, `-` and `_`. Exactly one of `group` and `user` (C99).",
    )
    .when_optional(CHANNEL_PORTAL, "the type is `\"portal\"` and `user` is absent")
    .forbidden("the type is another, or `user` is present"),
    KeyDesc::new(
        "channel.user",
        text(1, 128, TextRule::NoControl),
        "The login of an account of the portal. Exactly one of `group` and `user` (C99).",
    )
    .when_optional(CHANNEL_PORTAL, "the type is `\"portal\"` and `group` is absent")
    .forbidden("the type is another, or `group` is present"),
    KeyDesc::new(
        "channel.url",
        text(1, 2048, TextRule::NoControl),
        "A URL with the scheme `https`, or `http` with `plain_http = true` (C104), a host, an optional port and an optional path. No query, fragment or user info (29.7). Hune sends a `POST` with a JSON body (28.5).",
    )
    .when(CHANNEL_WEBHOOK)
    .necessary(CHANNEL_WEBHOOK_NECESSARY)
    .forbidden(CHANNEL_OTHER_TYPE),
    KeyDesc::new(
        "channel.plain_http",
        Kind::Bool,
        "The value `true` sends each request with no TLS, on a private network only (28.2 rule 11). It must agree with the scheme of `url` (C104).",
    )
    .when(CHANNEL_WEBHOOK)
    .necessary(CHANNEL_WEBHOOK_NECESSARY)
    .forbidden(CHANNEL_OTHER_TYPE),
    KeyDesc::new(
        "channel.header_name",
        text(1, 64, TextRule::NoControlNoSpace),
        "The header that carries the credential of the webhook: a header name of RFC 9110 that Hune does not set (29.7).",
    )
    .when(CHANNEL_WEBHOOK)
    .necessary(CHANNEL_WEBHOOK_NECESSARY)
    .forbidden(CHANNEL_OTHER_TYPE),
    KeyDesc::new(
        "channel.header_value",
        text(1, 4096, TextRule::Any),
        "The value of the header: visible ASCII characters and spaces, with no space at either end.",
    )
    .secret()
    .when(CHANNEL_WEBHOOK)
    .necessary(CHANNEL_WEBHOOK_NECESSARY)
    .forbidden(CHANNEL_OTHER_TYPE),
    KeyDesc::new(
        "channel.smtp_host",
        text(1, 253, TextRule::NoControlNoSpace),
        "A DNS name (29.7). Not an IP address, because the certificate must hold the name.",
    )
    .when(CHANNEL_EMAIL)
    .necessary(CHANNEL_EMAIL_NECESSARY)
    .forbidden(CHANNEL_OTHER_TYPE)
    .doc_ref(Ref::Str("smtp.example.org")),
    KeyDesc::new("channel.smtp_port", Kind::Integer { min: 1, max: 65535 }, "The port of the SMTP server.")
        .when(CHANNEL_EMAIL)
        .necessary(CHANNEL_EMAIL_NECESSARY)
        .forbidden(CHANNEL_OTHER_TYPE)
        .doc_ref(Ref::Int(465)),
    KeyDesc::new(
        "channel.tls",
        Kind::Enum(&["implicit", "starttls"]),
        "`implicit` starts TLS at the connection. `starttls` starts TLS after the greeting, and refuses the send when the server does not offer it. No mode sends in clear text.",
    )
    .when(CHANNEL_EMAIL)
    .necessary(CHANNEL_EMAIL_NECESSARY)
    .forbidden(CHANNEL_OTHER_TYPE)
    .doc_ref(Ref::Str("implicit")),
    KeyDesc::new("channel.user", text(1, 256, TextRule::NoControl), "The login of the SMTP account.")
        .forms(Forms::Vef)
        .when(CHANNEL_EMAIL)
        .necessary(CHANNEL_EMAIL_NECESSARY)
        .forbidden(CHANNEL_OTHER_TYPE)
        .doc_ref(Ref::Str("alerts@example.org")),
    KeyDesc::new("channel.password", text(1, 1024, TextRule::Any), "The password of the SMTP account.")
        .secret()
        .when(CHANNEL_EMAIL)
        .necessary(CHANNEL_EMAIL_NECESSARY)
        .forbidden(CHANNEL_OTHER_TYPE)
        .doc_ref(Ref::File("/run/secrets/smtp/password")),
    KeyDesc::new("channel.from", text(3, 254, TextRule::NoControlNoSpace), "The sender: an address of 29.7.")
        .when(CHANNEL_EMAIL)
        .necessary(CHANNEL_EMAIL_NECESSARY)
        .forbidden(CHANNEL_OTHER_TYPE)
        .doc_ref(Ref::Str("alerts@example.org")),
    KeyDesc::new(
        "channel.to",
        Kind::TextList { min_items: 1, max_items: 16, item_min: 3, item_max: 254, rule: TextRule::NoControlNoSpace },
        "The recipients: addresses of 29.7, with no repeated item.",
    )
    .when(CHANNEL_EMAIL)
    .necessary(CHANNEL_EMAIL_NECESSARY)
    .forbidden(CHANNEL_OTHER_TYPE)
    .doc_ref(Ref::StrList(&["oncall@example.org"])),
];

/// The texts of the columns of the keys of the block `alerting.postgres` (29.4a).
const STATE_NECESSARY: &str = "the block `alerting.postgres` exists";
const STATE_TLS_NECESSARY: &str = "`alerting.postgres.sslmode = \"verify-full\"`";
const STATE_TLS_FORBIDDEN: &str = "`alerting.postgres.sslmode = \"disable\"`";

/// The text of the column "Necessary when" of a key of the block `geomap`.
const GEOMAP_NECESSARY: &str = "the block `geomap` exists";

/// The key table of Hune.
pub static SCHEMA: Schema = Schema { blocks: &BLOCKS, keys: &KEYS };

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_consistent() {
        SCHEMA.validate().unwrap();
    }

    #[test]
    fn secrets_accept_only_e_and_f() {
        for key in SCHEMA.keys {
            if key.secret {
                assert_eq!(key.forms, Forms::Ef, "{}", key.path);
            }
        }
        let secrets: Vec<&str> = SCHEMA.keys.iter().filter(|k| k.secret).map(|k| k.path).collect();
        assert_eq!(
            secrets,
            [
                "storage.postgres.password",
                "storage.postgres.owner.password",
                "access.pdp.token",
                "clickhouse.password",
                "clickhouse.client_key",
                "postgres.password",
                "mongodb.password",
                "kafka.password",
                "prometheus.password",
                "prometheus.token",
                "prometheus.header_value",
                "mysql.password",
                "redis.password",
                "alerting.postgres.password",
                "alerting.postgres.owner.password",
                "channel.bot_token",
                "channel.webhook_url",
                "channel.api_key",
                "channel.header_value",
                "channel.password"
            ]
        );
    }

    #[test]
    fn keys_with_indirection_are_those_of_13_5() {
        let forms: Vec<&str> = SCHEMA.keys.iter().filter(|k| k.forms != Forms::V).map(|k| k.path).collect();
        assert_eq!(
            forms,
            [
                "telemetry.otlp_endpoint",
                "storage.postgres.user",
                "storage.postgres.password",
                "storage.postgres.owner.user",
                "storage.postgres.owner.password",
                "access.identity.public_keys",
                "access.pdp.url",
                "access.pdp.token",
                "clickhouse.user",
                "clickhouse.password",
                "clickhouse.client_key",
                "postgres.user",
                "postgres.password",
                "mongodb.user",
                "mongodb.password",
                "kafka.user",
                "kafka.password",
                "prometheus.user",
                "prometheus.password",
                "prometheus.token",
                "prometheus.header_value",
                "mysql.user",
                "mysql.password",
                "redis.user",
                "redis.password",
                "alerting.postgres.user",
                "alerting.postgres.password",
                "alerting.postgres.owner.user",
                "alerting.postgres.owner.password",
                "channel.bot_token",
                "channel.webhook_url",
                "channel.api_key",
                "channel.header_value",
                "channel.user",
                "channel.password",
            ]
        );
    }
}
