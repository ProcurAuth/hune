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
| Documented defaults | Seven keys have a default. Each other key is necessary. The reference lists the defaults. |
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

A secret (a password or a token) accepts only `_env` and `_file`. A secret in clear text stops the start. A variable that is not set, an empty value and a file that Hune cannot read stop the start.

## The blocks

| Block | Role |
| --- | --- |
| `server` | The two listeners, the base path and the limits of the server. |
| `log` and `telemetry` | The log level and the OTLP exporter of traces. |
| `storage` | The stores: the blocks `volume "<id>"` and `postgres`. Exactly one store has `primary = true`, or the key `read_only = true` says that no store is the primary store. The primary store is the only store that accepts writes and keeps a history. |
| `storage.postgres.owner` | The owner role of the database. The block is necessary when the block `postgres` of `storage` exists. Hune uses it at start to create or upgrade the schema. The connection goes direct to the primary server, never through a pooler. |
| `access` | The mode `open` or `authzen`, with the blocks `identity` and `pdp` for `authzen`. |
| `clickhouse "<id>"`, `postgres "<id>"`, `mongodb "<id>"`, `kafka "<id>"`, `mysql "<id>"` | One block for each data source. The file has 1 to 64 source blocks in all, and a label is unique across the five kinds. |
| `geomap` | An optional tile source for the map panel. The map is off without it. |

## A small example

This file runs Hune with a volume store, no access control and one ClickHouse source.
The keys `history` and `export` have no default. Each file MUST set both. The value `false` removes the right for each user.

```hcl
server {
  listen                  = "127.0.0.1:8080"
  ops_listen              = "127.0.0.1:9090"
  base_path               = "/"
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
```

Run `hune print-reference --format hcl --profile local` or `--profile distributed` to get a complete file with each key.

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

## The commands

| Command | Function |
| --- | --- |
| `hune check-config -c <file>` | Check the file, print each error and exit. It sends nothing on the network. |
| `hune print-config -c <file>` | Check the file and print the value and the source of each key. |
| `hune print-reference --format markdown` | Print the configuration reference from the table of keys. |
| `hune print-reference --format hcl --profile local` | Print a complete file for the topology local or distributed. |

After a change of the table of keys, run `hune print-reference --format markdown > docs/configuration-reference.md`. A test compares the file with the output of the command.
