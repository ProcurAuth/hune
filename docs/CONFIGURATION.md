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
| `clickhouse "<id>"`, `postgres "<id>"`, `mongodb "<id>"`, `kafka "<id>"`, `prometheus "<id>"`, `redis "<id>"` | One block for each data source. The file has 1 to 64 source blocks in all, and a label is unique across the kinds. |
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

## The commands

| Command | Function |
| --- | --- |
| `hune check-config -c <file>` | Check the file, print each error and exit. It sends nothing on the network. |
| `hune print-config -c <file>` | Check the file and print the value and the source of each key. |
| `hune print-reference --format markdown` | Print the configuration reference from the table of keys. |
| `hune print-reference --format hcl --profile local` | Print a complete file for the topology local or distributed. |

After a change of the table of keys, run `hune print-reference --format markdown > docs/configuration-reference.md`. A test compares the file with the output of the command.
