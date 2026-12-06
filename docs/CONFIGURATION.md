# Configuration

Hune reads one HCL file. The file is the only source of the configuration. A mistake stops the program before it opens a port, and the message names the key, the expected type or range, and the value. The [configuration reference](configuration-reference.md) lists each key. The program generates it from its table of keys. Section 13 of the [specification](SPECIFICATION.md) has the full rules.

## The nine rules

| Rule | What Hune does |
| --- | --- |
| Closed schema | An unknown block, an unknown key, a duplicate key or a duplicate block stops the start. |
| Fail-fast | Each error stops the program before it serves. |
| No coercion | Hune never changes a value. The text `"5"` is not the integer `5`. A value out of range stops the start. |
| Typed once | The program parses the file one time into a typed structure. The rest of the code reads only this structure. |
| Single source | The file is the only source. Hune captures and clears the environment at start. It reads no `RUST_LOG`, no `OTEL_*` variable and no proxy variable. |
| `_env` and `_file` | A key can take its value from a variable or a file, but only when the file says so (see below). |
| Documented defaults | Eight keys have a default. Each other key is necessary. The reference lists the defaults. |
| Effective configuration | `hune print-config` prints the value and the source of each key. `serve` logs the same values at start. Secrets are hidden. |
| Contradictions | Two keys that contradict each other stop the start. |

## Values

A duration is a text with one whole number and one unit: `"500ms"`, `"30s"`, `"5m"` or `"1h"`. A size is a whole number of bytes. An integer has no sign, no fraction and no zero at the start. A boolean is `true` or `false`. A list is texts in brackets.

## Secrets and indirection

A key `<name>` that accepts the indirection has three forms. Give exactly one.

| Form | Meaning |
| --- | --- |
| `<name> = "..."` | The value is in the file. |
| `<name>_env = "VAR"` | The value is in the environment variable `VAR`. |
| `<name>_file = "/path"` | The value is the content of the file, without the last line end. |

A secret (a password, a token or a private key) accepts only `_env` and `_file`. A secret in clear text stops the start. A variable that is not set, an empty value and a file that Hune cannot read stop the start.

## The blocks

| Block | Role |
| --- | --- |
| `server` | The two listeners and the limits of the server. The file has no path prefix: the proxy removes it ([Operations](OPERATIONS.md#path-prefixes)). |
| `log` and `telemetry` | The log level and the OTLP exporter of traces. |
| `storage` | The stores: the blocks `volume "<id>"` and `postgres`. Exactly one store has `primary = true`, or the key `read_only = true` says that no store is the primary store. The primary store is the only store that accepts writes and keeps a history. |
| `storage.postgres.owner` | The owner role of the database. The block is necessary when the block `postgres` of `storage` exists. Hune uses it at start to create or upgrade the schema. The connection goes direct to the primary server, never through a pooler. |
| `access` | The mode `open` or `authzen`, with the blocks `identity` and `pdp` for `authzen`. |
| `clickhouse "<id>"`, `postgres "<id>"`, `mongodb "<id>"`, `kafka "<id>"`, `prometheus "<id>"`, `mysql "<id>"`, `redis "<id>"` | One block for each data source. The file has 1 to 64 source blocks in all, and a label is unique across the kinds. |
| `geomap` | An optional tile source for the map panel. The map is off without it. |
| `alerting` | The alert module: on or off, the budgets of a run, the retention, the silences and the link of the messages. Always in the file. |
| `channel "<name>"` | One destination of messages: `portal`, `webhook`, `telegram`, `discord` or `email`. 0 to 64 blocks, only with the alert module on. Secrets only by `_env` or `_file`. |

## A small example

This file runs Hune with a volume store, no access control and one ClickHouse source.
The keys `history` and `export` have no default. Each file MUST set both. The value `false` removes the right for each user.

```hcl
server {
  listen                  = "127.0.0.1:8080"
  ops_listen              = "127.0.0.1:9090"
  max_connections         = 1024
  idle_timeout            = "75s"
  shutdown_grace          = "30s"
  max_request_bytes       = 8388608
  max_result_memory_bytes = 536870912
  history                 = true
  export                  = true
}

log { level = "info" }

telemetry { enabled = false }

storage {
  volume "main" {
    path            = "/var/lib/hune/dashboards"
    primary         = true
    rescan_interval = "5s"
    history_keep    = 100
  }
}

access { mode = "open" }

clickhouse "main" {
  label              = "Main"
  url                = "http://127.0.0.1:8123"
  auth               = "password"
  user               = "default"
  password_env       = "CLICKHOUSE_PASSWORD"
  database           = "default"
  connect_timeout    = "5s"
  max_execution_time = "30s"
  max_result_rows    = 100000
  max_result_bytes   = 33554432
  max_query_size     = 1048576
  max_concurrent     = 8
  queue_wait         = "5s"
}

alerting { enabled = false }
```

The block `alerting` is always in the file. Run `hune print-reference --format hcl --profile local` or `--profile distributed` to get a complete file with each key.

## A ClickHouse source with a client certificate

The key `auth` of a `clickhouse` block has no default. The value `password` sends the user and the password in each request. The value `client_certificate` sends a client certificate in the TLS handshake and no password. It needs an `https` URL. 

The value `user_only` sends the user and no secret. The account has no password, and the networks of the ClickHouse user are the only guard. The key `user` is necessary with each value: it names the ClickHouse user.

```hcl
clickhouse "prod" {
  label              = "Production"
  url                = "https://clickhouse:8443"
  auth               = "client_certificate"
  user               = "hune"
  client_cert_file   = "/run/secrets/clickhouse-client/tls.crt"
  client_key_file    = "/run/secrets/clickhouse-client/tls.key"
  database           = "analytics"
  connect_timeout    = "5s"
  max_execution_time = "1m"
  max_result_rows    = 100000
  max_result_bytes   = 33554432
  max_query_size     = 1048576
  max_concurrent     = 16
  queue_wait         = "5s"

  tls {
    ca_file     = "/run/secrets/clickhouse/ca.pem"
    server_name = "clickhouse"
  }
}
```

The file of `client_cert_file` holds the certificate first, then its chain. The key `client_key` is a secret: give `client_key_file` or `client_key_env`. Its value is one PEM block `PRIVATE KEY` (PKCS #8). The keys `password_env` and `password_file` stop the start in this mode. `print-config` shows the path of the certificate and hides the key. [Operations](OPERATIONS.md) tells what the ClickHouse account and the server need.

## A MongoDB source

A block `mongodb "<id>"` reads from one MongoDB server, a replica set, `mongos` servers or a load balancer. The key `uri` holds one MongoDB connection string. It gives the hosts, TLS and the login. Hune only reads. It never writes data and never runs code on the server.

```hcl
mongodb "events" {
  label                      = "Events"
  uri_file                   = "/run/secrets/mongodb-events/uri"
  databases                  = ["analytics"]
  collections                = ["node_load", "node_events"]
  read_preference            = "secondaryPreferred"
  connect_timeout            = "5s"
  max_execution_time         = "1m"
  max_result_rows            = 100000
  max_result_bytes           = 33554432
  max_query_size             = 1048576
  max_concurrent             = 16
  queue_wait                 = "5s"
  max_concurrent_per_subject = 6
}
```

The file `/run/secrets/mongodb-events/uri` holds one line, for example `mongodb://hune_ro:<password>@hune-mongo-ro:27017/?authSource=admin&tls=true&tlsCAFile=/run/secrets/mongodb-events-ca/ca.crt`.

These rules apply to the block:

- `uri` has the forms `uri`, `uri_env` and `uri_file`. Give exactly one of them.
- A URI with a password, or with an option of a credential, is a secret. Give it with `uri_env` or `uri_file`. A value in the file with a secret stops the start.
- `print-config`, the start log and each error show the URI with the password hidden: `mongodb://hune_ro:<hidden>@...`.
- The driver of Hune reads the URI at start. A URI that it refuses stops the start, with the message of the driver.
- Hune refuses the options that it sets itself: `appName`, the read preference, the read concern, the write concern, the retries and the size of the pool. The key `read_preference` sets the read preference of each command.
- `connectTimeoutMS` and `serverSelectionTimeoutMS` are optional. When the URI has them, they have the value of `connect_timeout` in milliseconds.
- The URI gives a login: a user name, or `authMechanism=MONGODB-X509` with a client certificate in `tlsCertificateKeyFile`.
- The paths of `tlsCAFile` and `tlsCertificateKeyFile` are absolute. Hune checks the two files at start.
- `tlsInsecure=true` turns off the check of the certificate of the server. Hune accepts it and gives a warning at each start.
- The scheme `mongodb+srv` is not supported. Give the hosts in the URI.
- `databases` and `collections` list what a query can read. `max_concurrent_per_subject` needs `access.mode = "authzen"`, and it is at most `max_concurrent`.
- No key of the block has a default.

An example for a server with a client certificate and the login MONGODB-X509. The URI holds no password, so the file can hold it as a value:

```hcl
  uri = "mongodb://mongo-1.example.org:27017/analytics?authMechanism=MONGODB-X509&authSource=%24external&tls=true&tlsCAFile=/run/secrets/mongodb-events-ca/ca.crt&tlsCertificateKeyFile=/run/secrets/mongodb-events/client.pem&directConnection=true&serverSelectionTimeoutMS=5000"
```

The file `client.pem` holds the client certificate and its private key, with no password. The user of the certificate lives in the database `$external`, with the role `read` on the databases of the block. The account of the block is the real boundary. Section 8b.13 of the [specification](SPECIFICATION.md) gives its contract.

## A Kafka source

A block `kafka "<id>"` declares one Apache Kafka cluster or one Redpanda cluster. Both use the same kind. Hune only reads from the listed topics and groups. It never produces a record, commits an offset or changes a topic.

```hcl
kafka "events" {
  label                      = "Events"
  brokers                    = ["kafka-0:9093", "kafka-1:9093", "kafka-2:9093"]
  tls_mode                   = "verify-full"
  sasl_mechanism             = "scram-sha-512"
  user_file                  = "/run/secrets/kafka-events/username"
  password_file              = "/run/secrets/kafka-events/password"
  client_id                  = "hune"
  topics                     = ["orders", "refunds"]
  groups                     = ["billing", "audit"]
  isolation                  = "read_committed"
  connect_timeout            = "5s"
  max_execution_time         = "1m"
  max_result_rows            = 100000
  max_result_bytes           = 33554432
  max_scan_offsets           = 1000000
  max_fetch_bytes            = 268435456
  max_batch_bytes            = 8388608
  max_partitions             = 256
  max_concurrent             = 16
  queue_wait                 = "5s"
  max_concurrent_per_subject = 6

  tls {
    ca_file = "/run/secrets/kafka-events-ca/ca.crt"
  }
}
```

These rules apply to the block:

- `brokers` lists each broker of the cluster. Hune connects to no other host. An address in an answer of a broker that the list does not hold gives the state `misconfigured`.
- `tls_mode = "verify-full"` checks the certificate and the host name. It needs the block `tls` with `ca_file`. The value `"disable"` gives a warning for a broker that is not a loopback address.
- `sasl_mechanism` is `"none"`, `"plain"`, `"scram-sha-256"` or `"scram-sha-512"`. The mechanism `"plain"` needs `tls_mode = "verify-full"`. With `"none"`, the keys `user` and `password` are not permitted.
- `user` has the forms `user`, `user_env` and `user_file`. `password` has the forms `password_env` and `password_file` only.
- `topics` and `groups` are the only names that a query can read. A topic that starts with `__` is refused. The key `groups` is optional. Without it, no query `lag` runs.
- `max_result_rows`, `max_result_bytes`, `max_scan_offsets`, `max_fetch_bytes`, `max_batch_bytes` and `max_partitions` limit one query. `max_batch_bytes` is at most `max_fetch_bytes`.
- `max_concurrent_per_subject` needs `access.mode = "authzen"`, and it is at most `max_concurrent`.
- No key of the block has a default. Each key is necessary, except `groups` and the keys that depend on a mode.

The account of the block MUST have `Read` on each listed topic and `Describe` on each listed group. It MUST have no other ACL. The probe refuses an account that can do more. Section 8c.14 of the [specification](SPECIFICATION.md) gives the commands for Apache Kafka and for Redpanda. The [operations guide](OPERATIONS.md) shows them.

## A Prometheus source

A block `prometheus "<id>"` declares one server of the Prometheus HTTP API. The kind serves Prometheus and the servers that copy its API: VictoriaMetrics, Grafana Mimir and Thanos Query. Hune only reads. It sends six read requests and no other request.

```hcl
prometheus "metrics" {
  label                      = "Metrics"
  url                        = "https://prometheus:9090"
  auth                       = "basic"
  user_file                  = "/run/secrets/prometheus/username"
  password_file              = "/run/secrets/prometheus/password"
  scrape_interval            = "15s"
  flags_check                = "required"
  connect_timeout            = "5s"
  max_execution_time         = "1m"
  max_result_rows            = 100000
  max_result_bytes           = 33554432
  max_series                 = 2000
  max_query_size             = 16384
  max_concurrent             = 16
  queue_wait                 = "5s"
  max_concurrent_per_subject = 6

  tls {
    ca_file     = "/run/secrets/prometheus-ca/ca.crt"
    server_name = "prometheus"
  }
}
```

These rules apply to the block:

- `url` has the scheme `http` or `https`, a host, an optional port and an optional path prefix. It has no query, no fragment and no user info. Hune connects only to this host and port, and it follows no redirect.
- An `https` URL needs the block `tls` with `ca_file` and `server_name`. An `http` URL forbids the block. A URL with `http` and a host that is not a loopback address gives a warning.
- `auth` is `"none"`, `"basic"` or `"bearer"`. The values `"basic"` and `"bearer"` need an `https` URL. With `"basic"`, the keys `user` and `password` are necessary. With `"bearer"`, the key `token` is necessary.
- `password`, `token` and `header_value` are secrets. They have the forms `_env` and `_file` only. `user` has the forms `user`, `user_env` and `user_file`.
- `auth = "none"` on a host that is not a loopback address gives a warning.
- `scrape_interval` is the scrape interval of the server. It is the lowest step of a range query, and it is the base of the macro `$__rate_interval`. A wrong value changes the rate of each panel, so the key has no default.
- `flags_check = "required"` makes the probe read the start flags of the server. The probe refuses a server that has a write route on. `"none"` skips this check and gives a warning. Use `"none"` for VictoriaMetrics, Mimir and Thanos, which show no usable flags.
- `max_result_rows`, `max_result_bytes`, `max_series` and `max_query_size` limit one query. `max_concurrent_per_subject` needs `access.mode = "authzen"`, and it is at most `max_concurrent`.
- `max_query_size` is 64 KiB at most. Some long texts take a time that grows with the square of their length on the server of Prometheus. The server does not stop them at the time limit. The reference value is 16 KiB.
- No key of the block has a default. Each key is necessary, except `header_name`, `header_value` and the keys that depend on a mode.

A Grafana Mimir or Thanos server needs a path prefix or a tenant header. The header name is `X-Scope-OrgID` for Mimir and `THANOS-TENANT` for Thanos. The value of the header is a secret:

```hcl
prometheus "mimir" {
  url               = "https://mimir:8080/prometheus"
  header_name       = "X-Scope-OrgID"
  header_value_file = "/run/secrets/mimir/tenant"
  flags_check       = "none"
  # the other keys are as in the first example
}
```

Prometheus has no roles, so the read-only rule rests on the routes, the start flags and the network. The operator MUST follow the contract of section 8d.12 of the [specification](SPECIFICATION.md). The [operations guide](OPERATIONS.md) shows it.

## A MySQL or MariaDB source

A block `mysql "<id>"` declares one MySQL server or one MariaDB server. Both use the same kind. Hune finds the product in the handshake of the server, and no key names it. Hune only reads. It never writes data, never calls a stored procedure and never reads a file of the client or of the server.

```hcl
mysql "shop" {
  label                      = "Shop"
  host                       = "hune-mysql-ro"
  port                       = 3306
  database                   = "shop"
  user_file                  = "/run/secrets/mysql-shop/username"
  password_file              = "/run/secrets/mysql-shop/password"
  auth_plugin                = "caching_sha2_password"
  tls_mode                   = "verify-full"
  connect_timeout            = "5s"
  max_execution_time         = "1m"
  max_result_rows            = 100000
  max_result_bytes           = 33554432
  max_query_size             = 1048576
  max_concurrent             = 16
  queue_wait                 = "5s"
  max_concurrent_per_subject = 6

  tls {
    ca_file = "/run/secrets/mysql-shop-ca/ca.crt"
  }
}
```

These rules apply to the block:

- `host` and `port` name the one server of the block. Hune connects to no other host. No key sets a Unix socket, a connection string or an option file.
- No key sets a character set, a time zone or a SQL mode. The session values are constants of Hune, and Hune reads them back on each connection.
- `database` is the default database of the connection. A query can name each database that the account can read.
- `tls_mode = "verify-full"` checks the certificate and the host name. It needs the block `tls` with `ca_file`. The certificate of the server MUST hold the name of `host`.
- The value `"disable"` of `tls_mode` gives a warning for a host that is not a loopback address.
- `auth_plugin` is `"caching_sha2_password"` or `"mysql_native_password"`. The login uses this plugin only.
- The plugin `"caching_sha2_password"` needs `tls_mode = "verify-full"`, because its full login sends the password in clear text.
- `user` has the forms `user`, `user_env` and `user_file`. `password` has the forms `password_env` and `password_file` only.
- `max_execution_time` is a whole number of seconds. It is the time limit of the session on the server and the base of the deadline of the client.
- `max_concurrent` is also the size of the pool of connections. `max_concurrent_per_subject` needs `access.mode = "authzen"`, and it is at most `max_concurrent`.
- No key of the block has a default. Each key is necessary, except the keys that depend on a mode.

The account of the block is the real boundary. Section 8e.14 of the [specification](SPECIFICATION.md) gives its contract. The account MUST have:

- a dedicated user, which is not `root` and not a user of another application;
- `SELECT` grants only, on the databases or the tables that the dashboards read, and the grant `USAGE`;
- no grant on `*.*` other than `USAGE`, and no grant on the databases `mysql`, `sys`, `performance_schema` and `information_schema`;
- no role, and no role in `mandatory_roles` of MySQL;
- no `WITH GRANT OPTION`, no `PROXY` grant, no dynamic privilege, no `EXECUTE`, no `FILE`, no `PROCESS` and no `CREATE TEMPORARY TABLES`;
- the plugin of the key `auth_plugin`: `caching_sha2_password` on MySQL, and `mysql_native_password` or `caching_sha2_password` on MariaDB.

The probe reads the grants and the roles of the account, and it refuses an account that can do more. The account SHOULD have `MAX_USER_CONNECTIONS` set to `max_concurrent` plus 2 or more. On MariaDB, it SHOULD also have a `MAX_STATEMENT_TIME`. The [operations guide](OPERATIONS.md) gives the SQL for MySQL and for MariaDB.

## A Redis, KeyDB or Valkey source

A block `redis "<id>"` declares one standalone server of Redis, KeyDB or Valkey. The three products use the same kind. Hune only reads the keys of the listed patterns. It never writes a key, runs a script or selects a database.

```hcl
redis "cache" {
  label                      = "Cache"
  host                       = "keydb"
  port                       = 6379
  tls_mode                   = "verify-full"
  user_file                  = "/run/secrets/redis-cache/username"
  password_file              = "/run/secrets/redis-cache/password"
  account_check              = "acl"
  keys                       = ["rpc:ban:*", "hb:*"]
  redact                     = ["rpc:token:*"]
  connect_timeout            = "5s"
  max_execution_time         = "30s"
  max_result_rows            = 10000
  max_result_bytes           = 16777216
  max_value_bytes            = 1048576
  max_scan_steps             = 10000
  scan_count                 = 100
  max_concurrent             = 4
  queue_wait                 = "5s"
  max_concurrent_per_subject = 2

  tls {
    ca_file = "/run/secrets/redis-cache-ca/ca.crt"
  }
}
```

These rules apply to the block:

- `host` and `port` name the one server. Hune connects to no other address. A reply `MOVED` or `ASK` gives the state `misconfigured`.
- `tls_mode = "verify-full"` checks the certificate and the host name. It needs the block `tls` with `ca_file`. The value `"disable"` gives a warning for a host that is not a loopback address.
- `user` has the forms `user`, `user_env` and `user_file`, and it is not `default`. `password` has the forms `password_env` and `password_file` only.
- `keys` lists the patterns of the keys that a query can read. `redact` lists the patterns whose values Hune never reads. A pattern is one key, or a prefix with a final `*`.
- `account_check = "acl"` makes the probe read the rules of the account. The value `"none"` gives a warning.
- `max_result_rows`, `max_result_bytes`, `max_value_bytes`, `max_scan_steps` and `scan_count` limit one query. `max_value_bytes` is at most `max_result_bytes`.
- `max_concurrent_per_subject` needs `access.mode = "authzen"`, and it is at most `max_concurrent`.
- No key of the block has a default. Each key is necessary, except the keys that depend on a mode.

The account of the block MUST be an ACL user with read commands only, on the key patterns of `keys`. The probe refuses an account that can do more. Section 8f.14 of the [specification](SPECIFICATION.md) gives the commands. The [operations guide](OPERATIONS.md) shows them.
## A lookup on a MongoDB source

The member `lookup` of a query adds the fields of a second source to its rows (4.25b of the [specification](SPECIFICATION.md)).

1. Add the collection of the lookup, for example `users`, to `collections` in the block `mongodb "<id>"`.
2. Write a full order in the query, for example `ORDER BY orders DESC, user_id`, for a stable top 10.
3. Use the format `json_number` of `$__keys` for a number field, `json` for a string and `json_oid` for an ObjectId.
4. Hide the key column with the transform `organize`, because the answer keeps it.
5. After "Run", read the line "Lookup: matched k of n keys." to find a wrong format of `$__keys`.

## Alerting

The block `alerting` turns the alert module on or off. It is always in the file. With `enabled = false`, the block is `alerting { enabled = false }`, with no other key.

With `enabled = true`, the module needs the PostgreSQL store as the primary store, or `storage.read_only = true`. Each other key of the block is then necessary, and no key has a default. The keys give the shortest interval of an alert, the budgets of a run and the retention. Other keys give the silences, the repeat of the messages and the link in each message. Section 29 of the specification gives each key and its range.

With `storage.read_only = true`, the alerts are read-only files `<uid>.alert.json` in the folders of a volume. The state of the alerts then needs a PostgreSQL database that is not a store. The block `alerting.postgres` names it, with the keys of `storage.postgres` that make a connection. A file with the block `storage.postgres` keeps the state in that database and has no block `alerting.postgres`. Section 26.1a of the specification gives the rules.

```hcl
alerting {
  enabled = true
  # ... the other keys of the block ...

  postgres {
    host                = "hune-alerting-rw"
    port                = 5432
    database            = "hune_alerting"
    user_file           = "/run/secrets/alerting-pg/username"
    password_file       = "/run/secrets/alerting-pg/password"
    sslmode             = "verify-full"
    max_connections     = 4
    connect_timeout     = "5s"
    statement_timeout   = "10s"
    schema_lock_timeout = "60s"

    tls {
      ca_file     = "/run/secrets/alerting-pg-ca/ca.crt"
      server_name = "hune-alerting-rw"
    }

    owner {
      host              = "hune-alerting-rw"
      port              = 5432
      user_file         = "/run/secrets/alerting-pg-owner/username"
      password_file     = "/run/secrets/alerting-pg-owner/password"
      statement_timeout = "120s"
    }
  }
}
```

A block `channel "<name>"` declares one destination of messages. Its type is `portal`, `webhook`, `telegram`, `discord` or `email`. An alert names the channel in its escalation steps. The file has 0 to 64 such blocks, and only with `enabled = true`.

```hcl
channel "ops-telegram" {
  type           = "telegram"
  label          = "Ops Telegram"
  timeout        = "10s"
  base_url       = "https://api.telegram.org"
  bot_token_file = "/run/secrets/telegram/token"
  chat_id        = "-1001234567890"
}
```

- A secret of a channel accepts only `_env` and `_file`. The secrets are `bot_token`, `webhook_url`, `api_key`, `header_value` and `password`.
- A `discord` channel has the webhook form (`webhook_url`) or the bot form (`base_url`, `bot_token` and, if the file fixes the channel, `channel_id`). The two forms never come together. With the bot form and no `channel_id`, a person with the right `alert.channel.write` chooses the Discord channel in the page. Hune keeps the choice in the state database. With `channel_id`, the file wins and the page cannot choose.
- The key `url` of a `webhook` channel is not a secret. It accepts `url`, `url_env` and `url_file`. Use `url_env` or `url_file` when the URL holds a token. Hune then hides the value in `print-config` and in the start log.
- `alerting.ca_file` holds the CA certificates of the hosts of the channels. Hune uses no system CA store. The key is necessary when the file has a channel with TLS, and forbidden when it has none.
- Each channel uses TLS, except a `portal` or `webhook` channel with `plain_http = true`. The key `plain_http` is necessary for these two types. The value `true` needs an `http` URL and sends the key and the messages in clear text, so use it only on a private network. The start writes a warning when the host is not a loopback address.
- `alerting.public_url` is the address of Hune in the link of each message, with the path prefix of the proxy, for example `https://hune.example.org/hune`. It is the one place in the file that knows the prefix. With two prefixes, give the prefix that people use.
- `storage.postgres.host` goes direct to the primary server, with no pooler. The leader of the alerts holds a session lock there.
- With `access.mode = "open"`, the start gives a warning: each request can save an alert and send messages through each channel.

## The commands

| Command | Function |
| --- | --- |
| `hune check-config -c <file>` | Check the file, print each error and exit. It sends nothing on the network. |
| `hune check-files -c <file>` | Read the files of each volume of the file with the checks of the start, print each fault and exit. It reads no secret and sends nothing on the network. |
| `hune print-config -c <file>` | Check the file and print the value and the source of each key. |
| `hune print-reference --format markdown` | Print the configuration reference from the table of keys. |
| `hune print-reference --format hcl --profile local` | Print a complete file for the topology local or distributed. |

After a change of the table of keys, run `hune print-reference --format markdown > docs/configuration-reference.md`. A test compares the file with the output of the command.
