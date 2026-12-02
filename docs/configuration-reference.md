# Hune configuration reference

This document is the reference of the configuration keys of Hune. The command `hune print-reference --format markdown` generates it from the key table in the code. Do not edit it by hand.

Hune reads one HCL file. The file is the only source of the configuration. Eight keys have a default value and can be absent: `server.query_inspect` (default `false`), `server.repeat_max_per_panel` (default 24), `server.repeat_max_per_section` (default 12), `server.repeat_max_per_dashboard` (default 120), `server.compress_static` (default `true`), `server.transform_max_cells` (default 10000000), `server.list_filters_min_dashboards` (default 6) and `server.lookup_max_keys` (default 1000). The key `clickhouse "<id>".adhoc_columns` is optional and has no default: absent, no ad hoc filter applies on that source. For each other key, a key that applies is necessary and a key that does not apply is forbidden.

The column Forms uses three letters. V is a value in the file. E is `<name>_env`, the name of an environment variable. F is `<name>_file`, the absolute path of a file. Give exactly one form for each key. A secret accepts only E and F.

A duration is a text with one whole number and one unit: `ms`, `s`, `m` or `h`. A size is a whole number of bytes. An integer is a whole number with no sign and no zero at the start. A text is in double quotes. A list is texts in brackets with commas.

The reference value is the value that the reference files use. It is not a default, except for the eight keys that have a default value. Run `hune print-reference --format hcl --profile local` or `--profile distributed` to get a complete file. These two files hold a `clickhouse` block and no block of another source kind, and no `geomap` block. A reference value in a block of another source kind or in a `geomap` block is a value for the example block of section 13.

The distributed file also holds the block `alerting` with three `channel` blocks. A reference value of the types `discord` and `email` is a value for the example block of 29.11.

Section 13 of the specification gives the checks after the key table, the contradictions and the warnings.

## Blocks

| Block | Count | Necessary when | Forbidden when |
|---|---|---|---|
| `server` | 1 | always | never |
| `log` | 1 | always | never |
| `telemetry` | 1 | always | never |
| `storage` | 1 | always | never |
| `storage.volume "<id>"` | 0 to 16 | always | never |
| `storage.postgres` | 0 or 1 | no `storage.volume` block exists | never |
| `storage.postgres.tls` | 0 or 1 | `storage.postgres.sslmode = "verify-full"` | `storage.postgres.sslmode = "disable"` |
| `storage.postgres.owner` | 1 | the block `storage.postgres` exists | never |
| `access` | 1 | always | never |
| `access.identity` | 0 or 1 | `access.mode = "authzen"` | `access.mode = "open"` |
| `access.pdp` | 0 or 1 | `access.mode = "authzen"` | `access.mode = "open"` |
| `clickhouse "<id>"` | 0 to 64 | always | never |
| `clickhouse "<id>".tls` | 0 or 1 | the `url` of the block has the scheme `https` | the `url` of the block has the scheme `http` |
| `postgres "<id>"` | 0 to 64 | always | never |
| `postgres "<id>".tls` | 0 or 1 | `sslmode = "verify-full"` of the block | `sslmode = "disable"` of the block |
| `mongodb "<id>"` | 0 to 64 | always | never |
| `mongodb "<id>".tls` | 0 or 1 | `tls_mode = "verify-full"` of the block | `tls_mode = "disable"` of the block |
| `kafka "<id>"` | 0 to 64 | always | never |
| `kafka "<id>".tls` | 0 or 1 | `tls_mode = "verify-full"` of the block | `tls_mode = "disable"` of the block |
| `prometheus "<id>"` | 0 to 64 | always | never |
| `prometheus "<id>".tls` | 0 or 1 | the `url` of the block has the scheme `https` | the `url` of the block has the scheme `http` |
| `mysql "<id>"` | 0 to 64 | always | never |
| `mysql "<id>".tls` | 0 or 1 | `tls_mode = "verify-full"` of the block | `tls_mode = "disable"` of the block |
| `redis "<id>"` | 0 to 64 | always | never |
| `redis "<id>".tls` | 0 or 1 | `tls_mode = "verify-full"` of the block | `tls_mode = "disable"` of the block |
| `geomap` | 0 or 1 | never (the block is optional) | never |
| `alerting` | 1 | always | never |
| `alerting.postgres` | 0 or 1 | `alerting.enabled = true` and the file has no block `storage.postgres` (C101) | `alerting.enabled = false` (C97), or the file has the block `storage.postgres` (C101) |
| `alerting.postgres.tls` | 0 or 1 | `alerting.postgres.sslmode = "verify-full"` | `alerting.postgres.sslmode = "disable"` |
| `alerting.postgres.owner` | 1 | the block `alerting.postgres` exists | never |
| `channel "<name>"` | 0 to 64 | no condition | `alerting.enabled = false` |

## Block `server`

The two listeners and the limits of the server (section 14).

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `server.listen` | an IP address and a port in canonical form | no | V | always | never | `"0.0.0.0:8080"` | The main listener (14.2). Give the canonical form of an IP address and a port. |
| `server.ops_listen` | an IP address and a port in canonical form | no | V | always | never | `"0.0.0.0:9090"` | The listener of the probes and the metrics (14.2). Its port is not the port of `server.listen`. |
| `server.base_path` | a text of 1 to 128 bytes with no control character | no | V | always | never | `"/"` | The prefix of the routes of `server.listen`. Give `/`, or a path that starts and ends with `/`. A segment has 1 to 64 characters from `A-Z a-z 0-9 . _ ~ -`, and is not `.` or `..`. |
| `server.history` | a boolean | no | V | always | never | `true` | The value `true` gives the history of a dashboard of the primary store: the list of versions, one version, the diff of two versions and the restore (6.17, 6.18). The value `false` refuses these routes with `403 history_disabled`, and the page shows no History entry. The key has no default: the file always says it. In the mode `authzen`, the value `true` is the ceiling, and the PDP can only restrict it with the action `dashboard.history` (11.18). |
| `server.export` | a boolean | no | V | always | never | `true` | The value `true` gives the file of the current document of a dashboard: `download=true` on the read of a dashboard (6.14). The value `false` refuses these requests with `403 export_disabled`, and the page shows no Export or Download entry. The key has no default: the file always says it. In the mode `authzen`, the value `true` is the ceiling, and the PDP can only restrict it with the action `dashboard.export` (11.18). |
| `server.query_inspect` | a boolean | no | V | never (the key is optional) | never | `false` | The value `true` adds the expanded SQL to the answer of a panel query, for the menu item Inspect (6.20). The key is optional. The default is `false`. |
| `server.repeat_max_per_panel` | an integer from 1 to 200 | no | V | never (the key is optional) | never | `24` | The most copies of one panel that repeats by a variable (4.13a). Above it, the page shows a message and no copy. The key is optional. The default is 24. The upper bound is the limit of panels of one document (4.35). |
| `server.repeat_max_per_section` | an integer from 1 to 50 | no | V | never (the key is optional) | never | `12` | The most copies of one section that repeats by a variable (4.13a). The key is optional. The default is 12. The upper bound is the limit of sections of one document (4.35). |
| `server.repeat_max_per_dashboard` | an integer from 1 to 200 | no | V | never (the key is optional) | never | `120` | The most copies of panels that repeat in one dashboard (4.13a). The key is optional. The default is 120. The upper bound is the limit of panels of one document (4.35). Contradictions C28 and C29 compare it with the two keys above. |
| `server.compress_static` | a boolean | no | V | never (the key is optional) | never | `true` | The value `true` sends the gzip copy of a static file of a text type when the request accepts gzip (9.3). Hune makes the copies one time at start. An API answer and the shell are never compressed. The key is optional. The default is `true`. |
| `server.transform_max_cells` | an integer from 1 to 100000000 | no | V | never (the key is optional) | never | `10000000` | The most cells (fields times rows) of the frame that one step of a transform makes in the page (4.35, 9.21a, rule 13). Above it, the panel shows an error and no frame. The session gives the value to the page (6.10). The key is optional. The default is 10000000. The upper bound is fixed. One cell takes 9 bytes or more: a double and a null flag. Thus 100000000 cells take 900 MB or more, near the memory of one browser tab. |
| `server.list_filters_min_dashboards` | an integer from 0 to 1000 | no | V | never (the key is optional) | never | `6` | The list page shows the sort control and the tag filter only when the user sees more dashboards than this number (9.7). With this number or fewer, the page hides them. The value 0 shows them for any list that is not empty. The session gives the value to the page (6.10). The key is optional. The default is 6. The upper bound is fixed at 1000. |
| `server.lookup_max_keys` | an integer from 1 to 10000 | no | V | never (the key is optional) | never | `1000` | The most distinct keys that a query with a lookup sends to its lookup (4.25b, 7.96). Above it, the request gives `422 query_limit` with `limit` = `lookup_max_keys`, and the lookup does not run. The key is optional. The default is 1000. The upper bound is fixed: 10000 keys of 1,024 bytes at most stay below 11 MB in a final text. |
| `server.max_connections` | an integer from 16 to 65536 | no | V | always | never | `1024` | The most open connections on `server.listen`. |
| `server.idle_timeout` | a duration from 1s to 10m | no | V | always | never | `"75s"` | Hune closes a kept connection that is idle for this time. |
| `server.shutdown_grace` | a duration from 5s to 10m | no | V | always | never | `"30s"` | The longest graceful stop (14.13). |
| `server.max_request_bytes` | a size in bytes from 4259840 to 67108864 | no | V | always | never | `8388608` | The body limit of a dashboard create, save or import (12.16). The lowest value is the document limit of section 4 plus 65536. |
| `server.max_result_memory_bytes` | a size in bytes from 16777216 to 68719476736 | no | V | always | never | `536870912` | The memory budget of the results in flight (12.16). |

## Block `log`

The log level (14.6).

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `log.level` | "error", "warn", "info" or "debug" | no | V | always | never | `"info"` | The lowest level that Hune writes (14.6). |

## Block `telemetry`

The export of the spans with OTLP (14.9).

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `telemetry.enabled` | a boolean | no | V | always | never | `false` | The value `true` exports the spans with OTLP (14.9). |
| `telemetry.otlp_endpoint` | a text of 1 to 2048 bytes with no control character | no | V, E, F | `telemetry.enabled = true` | `telemetry.enabled = false` | `"http://otel-collector:4318"` | A URL with the scheme `http` or `https`, a host and an optional port. It has no path, query, fragment or user info. Hune sends to `<endpoint>/v1/traces`. |
| `telemetry.ca_file` | an absolute path of 1 to 4096 bytes | no | V | `telemetry.enabled = true` and an `https` endpoint | `telemetry.enabled = false`, or an `http` endpoint | absent | A PEM file of CA certificates (13.13). |
| `telemetry.service_name` | a text of 1 to 64 bytes of printable ASCII | no | V | `telemetry.enabled = true` | `telemetry.enabled = false` | `"hune"` | The resource attribute `service.name`. |
| `telemetry.export_interval` | a duration from 1s to 5m | no | V | `telemetry.enabled = true` | `telemetry.enabled = false` | `"15s"` | The period of the export. |

## Block `storage`

The store of the dashboards (section 5).

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `storage.read_only` | a boolean | no | V | no store has `primary = true` | a store has `primary = true` | absent | The value `true` says that no store is the primary store: each store is read-only and Hune accepts no write, no history and no editor. The key is necessary when no store has `primary = true`. The value `false` is not valid (section 5). |

## Block `storage.volume "<id>"`

One volume store: one file for each dashboard. The label is the store id. The store with `primary = true` is writable. Each other store is read-only.

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `storage.volume "<id>".path` | an absolute path of 1 to 4096 bytes | no | V | always | never | `"/var/lib/hune/dashboards"` (local), absent (distributed) | The directory of the dashboards. The path is canonical: it has no `.` or `..` segment and no repeated or last `/` (section 5). |
| `storage.volume "<id>".title` | a text of 1 to 128 bytes with no control character | no | V | the store is not the primary | the store is the primary | `"Lab"` | The name of the root folder of the store in the page. A read-only store needs it, and the primary store has none (section 5). |
| `storage.volume "<id>".primary` | a boolean | no | V | never (the key is optional) | another store has `primary = true` | `true` (local), absent (distributed) | The value `true` makes this store the primary store: the only store that accepts writes. At most one store has it. The key is optional (section 5). |
| `storage.volume "<id>".rescan_interval` | a duration from 1s to 1h | no | V | always | never | `"5s"` (local), absent (distributed) | The period of the scan for changes made outside Hune. |
| `storage.volume "<id>".history_keep` | an integer from 1 to 10000 | no | V | the store is the primary and `server.history` is `true` | the store is not the primary, or `server.history` is `false` | `100` (local), absent (distributed) | The versions kept for each dashboard. Only the primary store has history, and only when `server.history` is `true`. |

## Block `storage.postgres`

The PostgreSQL store: one row for each dashboard. The store with `primary = true` is writable. Each other store is read-only.

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `storage.postgres.host` | a DNS name of 1 to 253 bytes, or an IP address | no | V | always | never | absent (local), `"hune-pg-rw"` (distributed) | The host of the PostgreSQL server. |
| `storage.postgres.port` | an integer from 1 to 65535 | no | V | always | never | absent (local), `5432` (distributed) | The port of the PostgreSQL server. |
| `storage.postgres.database` | a text of 1 to 63 bytes with no control character | no | V | always | never | absent (local), `"hune"` (distributed) | The name of the database. |
| `storage.postgres.user` | a text of 1 to 63 bytes with no control character | no | V, E, F | always | never | absent (local), `user_file = "/run/secrets/pg/username"` (distributed) | The name of the role of `serve`. |
| `storage.postgres.password` | a text of 1 to 1024 bytes | yes | E, F | always | never | absent (local), `password_file = "/run/secrets/pg/password"` (distributed) | The password of the role of `serve`. |
| `storage.postgres.sslmode` | "verify-full" or "disable" | no | V | always | never | absent (local), `"verify-full"` (distributed) | The value `verify-full` checks the certificate and the name (12.14). |
| `storage.postgres.max_connections` | an integer from 2 to 64 | no | V | always | never | absent (local), `8` (distributed) | The size of the connection pool. |
| `storage.postgres.connect_timeout` | a duration from 1s to 1m | no | V | always | never | absent (local), `"5s"` (distributed) | The longest wait for a connection. |
| `storage.postgres.statement_timeout` | a duration from 100ms to 1m | no | V | always | never | absent (local), `"10s"` (distributed) | The longest statement. Hune also uses it as `idle_in_transaction_session_timeout` (section 5). |
| `storage.postgres.poll_interval` | a duration from 1s to 5m | no | V | always | never | absent (local), `"5s"` (distributed) | The period of the poll of the catalog (section 5). |
| `storage.postgres.schema_lock_timeout` | a duration from 1s to 10m | no | V | always | never | absent (local), `"60s"` (distributed) | The longest wait for the schema lock, and for each lock of the schema work, at start. The key has no default. The recommended value is `60s`, with a startupProbe budget of 180 seconds. |
| `storage.postgres.title` | a text of 1 to 128 bytes with no control character | no | V | the store is not the primary | the store is the primary | `"Archive"` | The name of the root folder of the store in the page. A read-only store needs it, and the primary store has none (section 5). |
| `storage.postgres.primary` | a boolean | no | V | never (the key is optional) | another store has `primary = true` | absent (local), `true` (distributed) | The value `true` makes this store the primary store: the only store that accepts writes. At most one store has it. The key is optional (section 5). |
| `storage.postgres.history_keep` | an integer from 1 to 10000 | no | V | the store is the primary and `server.history` is `true` | the store is not the primary, or `server.history` is `false` | absent (local), `100` (distributed) | The versions kept for each dashboard. Only the primary store has history, and only when `server.history` is `true`. |

## Block `storage.postgres.tls`

The TLS link to PostgreSQL (12.14).

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `storage.postgres.tls.ca_file` | an absolute path of 1 to 4096 bytes | no | V | always | never | absent (local), `"/run/secrets/pg-ca/ca.crt"` (distributed) | A PEM file of CA certificates (13.13). |
| `storage.postgres.tls.server_name` | a DNS name of 1 to 253 bytes | no | V | always | never | absent (local), `"hune-pg-rw"` (distributed) | The name that the certificate must hold. |

## Block `storage.postgres.owner`

The owner role of the PostgreSQL store. Hune uses it at start to create or upgrade the schema. The owner connection goes direct to the primary server, never through a pooler. The database name and the TLS settings are those of `storage.postgres`.

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `storage.postgres.owner.host` | a DNS name of 1 to 253 bytes, or an IP address | no | V | always | never | absent (local), `"hune-pg-rw"` (distributed) | The host of the owner connection. Give the primary server itself, never a pooler. |
| `storage.postgres.owner.port` | an integer from 1 to 65535 | no | V | always | never | absent (local), `5432` (distributed) | The port of the owner connection. |
| `storage.postgres.owner.user` | a text of 1 to 63 bytes with no control character | no | V, E, F | always | never | absent (local), `user_file = "/run/secrets/pg-owner/username"` (distributed) | The name of the owner role: the role that owns the database. It differs from `storage.postgres.user` (C37). |
| `storage.postgres.owner.password` | a text of 1 to 1024 bytes | yes | E, F | always | never | absent (local), `password_file = "/run/secrets/pg-owner/password"` (distributed) | The password of the owner role. |
| `storage.postgres.owner.statement_timeout` | a duration from 1s to 1h | no | V | always | never | absent (local), `"120s"` (distributed) | The longest statement of the schema work. The owner session uses `storage.postgres.connect_timeout` as its `idle_in_transaction_session_timeout`. The value is more than `storage.postgres.schema_lock_timeout` (C38). |

## Block `access`

The access mode (section 11).

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `access.mode` | "open" or "authzen" | no | V | always | never | `"open"` (local), `"authzen"` (distributed) | The access mode (11.2). |

## Block `access.identity`

The identity token of the edge (11.4).

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `access.identity.header` | a text of 1 to 64 bytes with no control character | no | V | always | never | absent (local), `"X-Identity-Token"` (distributed) | The name of the header that holds the token: 1 to 64 token characters (RFC 9110). It is not `Authorization`, `Proxy-Authorization`, `Cookie`, `Host`, `Content-Type` or `Content-Length`, in any case. |
| `access.identity.issuer` | a text of 1 to 1024 bytes with no control character | no | V | always | never | absent (local), `"https://edge.example"` (distributed) | The value that the claim `iss` must have. |
| `access.identity.audience` | a text of 1 to 256 bytes with no control character | no | V | always | never | absent (local), `"dashboards"` (distributed) | The service id (11.14). It is an id of P 4.1: 1 to 256 bytes of UTF-8. |
| `access.identity.public_keys` | a text of 1 to 65536 bytes | no | V, E, F | always | never | absent (local), `public_keys_file = "/run/secrets/edge/jwks.json"` (distributed) | The public keys of the edge: PEM text or a JWK Set with 1 to 16 keys (11.9). |
| `access.identity.max_age` | a duration from 1s to 24h | no | V | always | never | absent (local), `"5m"` (distributed) | The longest life of a token. A whole number of seconds. |
| `access.identity.clock_skew` | a duration from 0s to 5m | no | V | always | never | absent (local), `"1m"` (distributed) | The skew that applies to `iat` and `exp`. A whole number of seconds. |

## Block `access.pdp`

The link to the policy decision point (11.5).

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `access.pdp.url` | a text of 1 to 2048 bytes with no control character | no | V, E, F | always | never | absent (local), `"https://pdp.example:4182"` (distributed) | A URL with the scheme `http` or `https`, a host, an optional port and an optional path. It has no user info, query or fragment. |
| `access.pdp.token` | a text of 1 to 4096 bytes with no space and no control character | yes | E, F | always | never | absent (local), `token_file = "/run/secrets/pdp/token"` (distributed) | The credential of Hune at the PDP. Hune sends it in `Authorization: Bearer`. |
| `access.pdp.ca_file` | an absolute path of 1 to 4096 bytes | no | V | `access.pdp.plain_http = false` | `access.pdp.plain_http = true`, or `access.mode = "open"` | absent (local), `"/run/secrets/pdp/ca.pem"` (distributed) | A PEM file of CA certificates (13.13). |
| `access.pdp.plain_http` | a boolean | no | V | always | never | absent (local), `false` (distributed) | The value `true` accepts an `http` URL. It must agree with the scheme of `access.pdp.url`. |
| `access.pdp.timeout` | a duration from 10ms to 1m | no | V | always | never | absent (local), `"500ms"` (distributed) | The longest wait for the PDP. |
| `access.pdp.cache_ttl` | a duration from 0s to 1h | no | V | always | never | absent (local), `"30s"` (distributed) | The longest life of a kept answer. |
| `access.pdp.max_connections` | an integer from 1 to 32 | no | V | always | never | absent (local), `4` (distributed) | The most connections to the PDP. |

## Block `clickhouse "<id>"`

One ClickHouse server (section 8). The label is the source id.

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `clickhouse "<id>".label` | a text of 1 to 240 bytes with no control character | no | V | always | never | `"Production"` | The label in the page and in the action document: 1 to 60 characters. |
| `clickhouse "<id>".url` | a text of 1 to 2048 bytes with no control character | no | V | always | never | `"https://clickhouse:8443"` | The HTTP interface of ClickHouse: a URL with the scheme `http` or `https`, a host and an optional port. It has no path, query, fragment or user info. |
| `clickhouse "<id>".auth` | "password" or "client_certificate" | no | V | always | never | `"password"` | The login method of the account (8.2). `password`: the user and the password in the headers of each request. `client_certificate`: the client certificate in the TLS handshake, and the user in the headers (8.3, 8.6). |
| `clickhouse "<id>".user` | a text of 1 to 256 bytes with no control character | no | V, E, F | always | never | `"hune"` | The name of the ClickHouse account, with each value of `auth` (8.12). |
| `clickhouse "<id>".password` | a text of 1 to 1024 bytes | yes | E, F | `auth = "password"` | `auth = "client_certificate"` | `password_file = "/run/secrets/clickhouse/password"` | The password of the ClickHouse account. |
| `clickhouse "<id>".client_cert_file` | an absolute path of 1 to 4096 bytes | no | V | `auth = "client_certificate"` | `auth = "password"` | `"/run/secrets/clickhouse-client/tls.crt"` | A PEM file: the client certificate first, then the certificates of its chain (13.13). |
| `clickhouse "<id>".client_key` | a text of 1 to 65536 bytes | yes | E, F | `auth = "client_certificate"` | `auth = "password"` | `client_key_file = "/run/secrets/clickhouse-client/tls.key"` | The private key of the client certificate: one PEM block `PRIVATE KEY` (PKCS #8) of an ECDSA P-256 or P-384 key, an Ed25519 key or an RSA key of 2048 to 4096 bits (13.13). |
| `clickhouse "<id>".database` | a text of 1 to 64 bytes with no control character | no | V | always | never | `"analytics"` | The default database of the queries: a ClickHouse identifier that matches `^[A-Za-z_][A-Za-z0-9_]{0,63}$`. |
| `clickhouse "<id>".connect_timeout` | a duration from 100ms to 1m | no | V | always | never | `"5s"` | The longest wait for a connection. |
| `clickhouse "<id>".max_execution_time` | a duration from 1s to 1h | no | V | always | never | `"1m"` | The longest run of a query (11.24, section 8). A whole number of seconds. |
| `clickhouse "<id>".max_result_rows` | an integer from 1 to 1000000000 | no | V | always | never | `100000` | The most rows of a result. |
| `clickhouse "<id>".max_result_bytes` | a size in bytes from 1048576 to 1073741824 | no | V | always | never | `33554432` | The most bytes of a result. |
| `clickhouse "<id>".max_query_size` | a size in bytes from 262144 to 16777216 | no | V | always | never | `1048576` | The largest expanded SQL. Hune also sends it as the setting `max_query_size` (section 7). |
| `clickhouse "<id>".max_concurrent` | an integer from 1 to 1024 | no | V | always | never | `16` | The most queries at one time on this source. |
| `clickhouse "<id>".queue_wait` | a duration from 0s to 1m | no | V | always | never | `"5s"` | The longest wait for a place (12.16). |
| `clickhouse "<id>".max_concurrent_per_subject` | an integer from 1 to 1024 | no | V | `access.mode = "authzen"` | `access.mode = "open"` | absent (local), `6` (distributed) | The most queries at one time for one subject on this source. It is at most `max_concurrent`. |
| `clickhouse "<id>".adhoc_columns` | a list of 1 to 256 texts, each of 1 to 64 bytes with no space and no control character | no | V | never (the key is optional) | never | `["service", "host", "env"]` | The columns that an ad hoc filter of this source can name (4.10c, 7.7a). Each item matches `^[A-Za-z_][A-Za-z0-9_]{0,63}$`, and no item is repeated. The key is optional, with no default: absent, no ad hoc filter applies on this source. Each listed column is exposed to each viewer of a dashboard of the source whose SQL has `$__adhocFilters` (12.9). |

## Block `clickhouse "<id>".tls`

The TLS link to one ClickHouse server (12.14).

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `clickhouse "<id>".tls.ca_file` | an absolute path of 1 to 4096 bytes | no | V | always | never | `"/run/secrets/clickhouse/ca.pem"` | A PEM file of CA certificates (13.13). |
| `clickhouse "<id>".tls.server_name` | a DNS name of 1 to 253 bytes | no | V | always | never | `"clickhouse"` | The name that the certificate must hold. |

## Block `postgres "<id>"`

One PostgreSQL server for panel queries (section 8a). It is not the storage backend. The label is the source id and it is unique across the kinds of source.

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `postgres "<id>".label` | a text of 1 to 240 bytes with no control character | no | V | always | never | `"Metrics"` | The label in the page and in the action document: 1 to 60 characters. |
| `postgres "<id>".host` | a DNS name of 1 to 253 bytes, or an IP address | no | V | always | never | `"hune-pg-ro"` | The one host that Hune connects to (8a.4): a DNS name or an IP address. A Unix socket path is not valid. |
| `postgres "<id>".port` | an integer from 1 to 65535 | no | V | always | never | `5432` | The port of the host. |
| `postgres "<id>".database` | a text of 1 to 63 bytes with no control character | no | V | always | never | `"analytics"` | The database of the connection. |
| `postgres "<id>".user` | a text of 1 to 63 bytes with no control character | no | V, E, F | always | never | `user_file = "/run/secrets/postgres-metrics/username"` | The name of the read-only role (8a.13). The role must not be the role of the store on the same server. |
| `postgres "<id>".password` | a text of 1 to 1024 bytes | yes | E, F | always | never | `password_file = "/run/secrets/postgres-metrics/password"` | The password of the read-only role. |
| `postgres "<id>".search_path` | a text of 1 to 256 bytes with no control character | no | V | always | never | `"metrics"` | 1 to 8 names separated by `,` with no blank. A name matches `^[a-z_][a-z0-9_]{0,62}$`, does not start with `pg_temp` and is not repeated. Hune sends it as the session value (8a.4). |
| `postgres "<id>".sslmode` | "verify-full" or "disable" | no | V | always | never | `"verify-full"` | The value `verify-full` checks the certificate and the name (12.14). |
| `postgres "<id>".connect_timeout` | a duration from 100ms to 1m | no | V | always | never | `"5s"` | The longest time for the connection, the TLS handshake, the login and the setup check (8a.4). |
| `postgres "<id>".max_execution_time` | a duration from 1s to 1h | no | V | always | never | `"1m"` | The longest run of a query (11.24, section 8a). A whole number of seconds. |
| `postgres "<id>".max_result_rows` | an integer from 1 to 1000000000 | no | V | always | never | `100000` | The most rows of a result. |
| `postgres "<id>".max_result_bytes` | a size in bytes from 1048576 to 1073741824 | no | V | always | never | `33554432` | The most bytes of a result. |
| `postgres "<id>".max_query_size` | a size in bytes from 262144 to 16777216 | no | V | always | never | `1048576` | The largest expanded SQL (section 7). Hune checks it itself. |
| `postgres "<id>".max_concurrent` | an integer from 1 to 256 | no | V | always | never | `16` | The most queries at one time on this source, and the size of its pool (8a.9). |
| `postgres "<id>".queue_wait` | a duration from 0s to 1m | no | V | always | never | `"5s"` | The longest wait for a place (12.16). |
| `postgres "<id>".max_concurrent_per_subject` | an integer from 1 to 256 | no | V | `access.mode = "authzen"` | `access.mode = "open"` | `6` | The most queries at one time for one subject on this source. It is at most `max_concurrent`. |

## Block `postgres "<id>".tls`

The TLS link to one PostgreSQL source (12.14).

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `postgres "<id>".tls.ca_file` | an absolute path of 1 to 4096 bytes | no | V | `sslmode = "verify-full"` | `sslmode = "disable"` | `"/run/secrets/postgres-metrics-ca/ca.crt"` | A PEM file of CA certificates (13.13). |
| `postgres "<id>".tls.server_name` | a DNS name of 1 to 253 bytes | no | V | `sslmode = "verify-full"` | `sslmode = "disable"` | `"hune-pg-ro"` | The name that the certificate must hold. |

## Block `mongodb "<id>"`

One MongoDB server or one replica set for panel queries (section 8b). The label is the source id and it is unique across the kinds of source.

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `mongodb "<id>".label` | a text of 1 to 240 bytes with no control character | no | V | always | never | `"Events"` | The label in the page and in the action document: 1 to 60 characters. |
| `mongodb "<id>".topology` | "direct" or "replica_set" | no | V | always | never | `"direct"` | The value `direct` is one host, with no discovery. The value `replica_set` is the complete list of the members (8b.4). |
| `mongodb "<id>".host` | a DNS name of 1 to 253 bytes, or an IP address | no | V | `topology = "direct"` | `topology = "replica_set"` | `"hune-mongo-ro"` | The one host that Hune connects to (8b.4): a DNS name or an IP address. A Unix socket path, a connection string and the scheme `mongodb+srv` are not valid. |
| `mongodb "<id>".port` | an integer from 1 to 65535 | no | V | `topology = "direct"` | `topology = "replica_set"` | `27017` | The port of the host. |
| `mongodb "<id>".hosts` | a list of 2 to 7 texts, each of 1 to 262 bytes with no space and no control character | no | V | `topology = "replica_set"` | `topology = "direct"` | `["mongo-0:27017", "mongo-1:27017", "mongo-2:27017"]` | The members of the replica set, all of them (8b.4). Each item is `host:port`, with an IPv6 address in brackets and a port from 1 to 65535. No item is repeated. |
| `mongodb "<id>".replica_set` | a text of 1 to 64 bytes with no control character | no | V | `topology = "replica_set"` | `topology = "direct"` | `"rs0"` | The name of the replica set. It matches `^[A-Za-z0-9][A-Za-z0-9_.-]{0,63}$`. |
| `mongodb "<id>".user` | a text of 1 to 128 bytes with no control character | no | V, E, F | always | never | `user_file = "/run/secrets/mongodb-events/username"` | The name of the read-only user (8b.13). |
| `mongodb "<id>".password` | a text of 1 to 1024 bytes | yes | E, F | always | never | `password_file = "/run/secrets/mongodb-events/password"` | The password of the read-only user. |
| `mongodb "<id>".auth_database` | a text of 1 to 63 bytes with no control character | no | V | always | never | `"admin"` | The database that holds the user. It matches `^[A-Za-z0-9_-]{1,63}$`. It can be `admin`. |
| `mongodb "<id>".databases` | a list of 1 to 8 texts, each of 1 to 63 bytes with no control character | no | V | always | never | `["analytics"]` | The databases that a query can read (7.33). Each item matches `^[A-Za-z0-9_-]{1,63}$` and is not `admin`, `local` or `config`. No item is repeated. |
| `mongodb "<id>".collections` | a list of 1 to 64 texts, each of 1 to 100 bytes with no control character | no | V | always | never | `["node_load", "node_events"]` | The collections that a query can name (7.33). Each item matches `^[A-Za-z0-9_][A-Za-z0-9_.-]{0,99}$` and does not start with `system.`. No item is repeated. |
| `mongodb "<id>".read_preference` | "primary", "primaryPreferred", "secondary", "secondaryPreferred" or "nearest" | no | V | always | never | `"secondaryPreferred"` | The read preference of each command (8b.5). |
| `mongodb "<id>".tls_mode` | "verify-full" or "disable" | no | V | always | never | `"verify-full"` | The value `verify-full` checks the certificate and the host name (12.14). |
| `mongodb "<id>".connect_timeout` | a duration from 100ms to 1m | no | V | always | never | `"5s"` | The longest time for the connection, the TLS handshake, the login and the server selection (8b.4). |
| `mongodb "<id>".max_execution_time` | a duration from 1s to 1h | no | V | always | never | `"1m"` | The longest run of a query (11.24, section 8b). A whole number of seconds. |
| `mongodb "<id>".max_result_rows` | an integer from 1 to 1000000000 | no | V | always | never | `100000` | The most rows of a result. |
| `mongodb "<id>".max_result_bytes` | a size in bytes from 1048576 to 1073741824 | no | V | always | never | `33554432` | The most bytes of a result. |
| `mongodb "<id>".max_query_size` | a size in bytes from 262144 to 8388608 | no | V | always | never | `1048576` | The largest BSON size of the expanded command (7.35). Hune checks it itself. |
| `mongodb "<id>".max_concurrent` | an integer from 1 to 256 | no | V | always | never | `16` | The most queries at one time on this source (8b.9). |
| `mongodb "<id>".queue_wait` | a duration from 0s to 1m | no | V | always | never | `"5s"` | The longest wait for a place (12.16). |
| `mongodb "<id>".max_concurrent_per_subject` | an integer from 1 to 256 | no | V | `access.mode = "authzen"` | `access.mode = "open"` | `6` | The most queries at one time for one subject on this source. It is at most `max_concurrent`. |

## Block `mongodb "<id>".tls`

The TLS link to one MongoDB source (12.14).

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `mongodb "<id>".tls.ca_file` | an absolute path of 1 to 4096 bytes | no | V | `tls_mode = "verify-full"` | `tls_mode = "disable"` | `"/run/secrets/mongodb-events-ca/ca.crt"` | A PEM file of CA certificates (13.13). |

## Block `kafka "<id>"`

One Apache Kafka cluster or one Redpanda cluster for panel queries (section 8c). The label is the source id and it is unique across the kinds of source.

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `kafka "<id>".label` | a text of 1 to 240 bytes with no control character | no | V | always | never | `"Events"` | The label in the page and in the action document: 1 to 60 characters. |
| `kafka "<id>".brokers` | a list of 1 to 64 texts, each of 1 to 262 bytes with no space and no control character | no | V | always | never | `["kafka-0:9093", "kafka-1:9093", "kafka-2:9093"]` | The brokers of the cluster, all of them: Hune connects to no other host (8c.4). Each item is `host:port`, with an IPv6 address in brackets and a port from 1 to 65535. No item is repeated. |
| `kafka "<id>".tls_mode` | "verify-full" or "disable" | no | V | always | never | `"verify-full"` | The value `verify-full` checks the certificate and the host name (12.14). |
| `kafka "<id>".sasl_mechanism` | "none", "plain", "scram-sha-256" or "scram-sha-512" | no | V | always | never | `"scram-sha-512"` | The SASL mechanism of the login (8c.4). The value `none` sends no login. |
| `kafka "<id>".user` | a text of 1 to 255 bytes with no control character | no | V, E, F | `sasl_mechanism` is not `"none"` | `sasl_mechanism = "none"` | `user_file = "/run/secrets/kafka-events/username"` | The name of the read-only user (8c.14). |
| `kafka "<id>".password` | a text of 1 to 1024 bytes | yes | E, F | `sasl_mechanism` is not `"none"` | `sasl_mechanism = "none"` | `password_file = "/run/secrets/kafka-events/password"` | The password of the read-only user. |
| `kafka "<id>".client_id` | a text of 1 to 64 bytes with no control character | no | V | always | never | `"hune"` | The client id of each request (8c.12). It matches `^[A-Za-z0-9._-]{1,64}$`. |
| `kafka "<id>".topics` | a list of 1 to 256 texts, each of 1 to 249 bytes with no control character | no | V | always | never | `["orders", "refunds"]` | The topics that a query can read (7.44). Each item matches `^[A-Za-z0-9._-]{1,249}$`, is not `.` or `..`, and does not start with `__`. No item is repeated. |
| `kafka "<id>".groups` | a list of 1 to 256 texts, each of 1 to 249 bytes with no control character | no | V | never (the key is optional) | never | `["billing", "audit"]` | The consumer groups that a query `lag` can read (7.44). Each item matches `^[A-Za-z0-9._:-]{1,249}$`, and no item is repeated. The key is optional, with no default: absent, no query `lag` runs on this source. |
| `kafka "<id>".isolation` | "read_committed" or "read_uncommitted" | no | V | always | never | `"read_committed"` | The value `read_committed` hides the records of aborted transactions and reads up to the last stable offset (8c.6). |
| `kafka "<id>".connect_timeout` | a duration from 100ms to 1m | no | V | always | never | `"5s"` | The longest time for the connection, TLS, the version check and the login of one broker (8c.4). |
| `kafka "<id>".max_execution_time` | a duration from 1s to 1h | no | V | always | never | `"1m"` | The longest run of a query (11.24, section 8c). A whole number of seconds. |
| `kafka "<id>".max_result_rows` | an integer from 1 to 1000000000 | no | V | always | never | `100000` | The most rows of a result. |
| `kafka "<id>".max_result_bytes` | a size in bytes from 1048576 to 1073741824 | no | V | always | never | `33554432` | The most bytes of a result. |
| `kafka "<id>".max_scan_offsets` | an integer from 1 to 100000000 | no | V | always | never | `1000000` | The most offsets in the ranges of one query `messages` (7.41). |
| `kafka "<id>".max_fetch_bytes` | a size in bytes from 1048576 to 1073741824 | no | V | always | never | `268435456` | The most bytes of fetch answers and of decompressed records for one query (8c.7). |
| `kafka "<id>".max_batch_bytes` | a size in bytes from 1048576 to 67108864 | no | V | always | never | `8388608` | The largest record batch, compressed or decompressed, that Hune reads (8c.7). It is at most `max_fetch_bytes`. |
| `kafka "<id>".max_partitions` | an integer from 1 to 4096 | no | V | always | never | `256` | The most partitions that one query reads (8c.7). |
| `kafka "<id>".max_concurrent` | an integer from 1 to 256 | no | V | always | never | `16` | The most queries at one time on this source (8c.10). |
| `kafka "<id>".queue_wait` | a duration from 0s to 1m | no | V | always | never | `"5s"` | The longest wait for a place (12.16). |
| `kafka "<id>".max_concurrent_per_subject` | an integer from 1 to 256 | no | V | `access.mode = "authzen"` | `access.mode = "open"` | `6` | The most queries at one time for one subject on this source. It is at most `max_concurrent`. |

## Block `kafka "<id>".tls`

The TLS link to one Kafka source (12.14).

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `kafka "<id>".tls.ca_file` | an absolute path of 1 to 4096 bytes | no | V | `tls_mode = "verify-full"` | `tls_mode = "disable"` | `"/run/secrets/kafka-events-ca/ca.crt"` | A PEM file of CA certificates (13.13). |

## Block `prometheus "<id>"`

One server of the Prometheus HTTP API for panel queries (section 8d): Prometheus, VictoriaMetrics, Mimir or Thanos. The label is the source id and it is unique across the kinds of source.

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `prometheus "<id>".label` | a text of 1 to 240 bytes with no control character | no | V | always | never | `"Metrics"` | The label in the page and in the action document: 1 to 60 characters. |
| `prometheus "<id>".url` | a text of 1 to 2048 bytes with no control character | no | V | always | never | `"https://prometheus:9090"` | The HTTP API of the server: a URL with the scheme `http` or `https`, a host, an optional port and an optional path prefix (13.13). It has no query, fragment or user info. |
| `prometheus "<id>".auth` | "none", "basic" or "bearer" | no | V | always | never | `"basic"` | The credential of each request (8d.4). The value `none` sends no credential. |
| `prometheus "<id>".user` | a text of 1 to 255 bytes with no control character | no | V, E, F | `auth = "basic"` | `auth` is not `"basic"` | `user_file = "/run/secrets/prometheus/username"` | The user of `basic`. It holds no `:`. |
| `prometheus "<id>".password` | a text of 1 to 1024 bytes | yes | E, F | `auth = "basic"` | `auth` is not `"basic"` | `password_file = "/run/secrets/prometheus/password"` | The password of `basic`. |
| `prometheus "<id>".token` | a text of 1 to 4096 bytes | yes | E, F | `auth = "bearer"` | `auth` is not `"bearer"` | `token_file = "/run/secrets/prometheus/token"` | The token of `bearer`: 1 to 4096 bytes of the characters of RFC 6750 (13.13). |
| `prometheus "<id>".header_name` | a text of 1 to 64 bytes with no space and no control character | no | V | `header_value` exists | never | `"X-Scope-OrgID"` | One more header of each request, for example a tenant header (13.13). The key is optional, with no default: absent, Hune sends no such header. |
| `prometheus "<id>".header_value` | a text of 1 to 1024 bytes | yes | E, F | `header_name` exists | never | `header_value_file = "/run/secrets/prometheus/tenant"` | The value of the header: visible ASCII characters and spaces, with no space at either end. |
| `prometheus "<id>".scrape_interval` | a duration from 1s to 1h | no | V | always | never | `"15s"` | The scrape interval of the server. It is the floor of the interval and the base of `$__rate_interval` (7.51, 7.54). |
| `prometheus "<id>".flags_check` | "required" or "none" | no | V | always | never | `"required"` | The value `required`: the probe reads the start flags and refuses a write route (8d.11). The value `none`: the server shows no flags, and the start gives the warning W13. |
| `prometheus "<id>".connect_timeout` | a duration from 100ms to 1m | no | V | always | never | `"5s"` | The longest time for the connection and the TLS handshake. |
| `prometheus "<id>".max_execution_time` | a duration from 1s to 1h | no | V | always | never | `"1m"` | The member `timeout` of each query (11.24, section 8d). A whole number of seconds. |
| `prometheus "<id>".max_result_rows` | an integer from 1 to 1000000000 | no | V | always | never | `100000` | The most samples of a range query, series of an instant query, or names of a variable query. |
| `prometheus "<id>".max_result_bytes` | a size in bytes from 1048576 to 1073741824 | no | V | always | never | `33554432` | The most bytes of an answer, of the decoded answer and of a frame (8d.6). |
| `prometheus "<id>".max_series` | an integer from 1 to 100000 | no | V | always | never | `2000` | The most series of an answer (8d.6). |
| `prometheus "<id>".max_query_size` | a size in bytes from 1024 to 65536 | no | V | always | never | `16384` | The largest final PromQL text (7.55). The upper bound is 64 KiB: some servers need a time that grows with the square of the text (8d.14). |
| `prometheus "<id>".max_concurrent` | an integer from 1 to 256 | no | V | always | never | `16` | The most queries at one time on this source (8d.9). |
| `prometheus "<id>".queue_wait` | a duration from 0s to 1m | no | V | always | never | `"5s"` | The longest wait for a place (12.16). |
| `prometheus "<id>".max_concurrent_per_subject` | an integer from 1 to 256 | no | V | `access.mode = "authzen"` | `access.mode = "open"` | `6` | The most queries at one time for one subject on this source. It is at most `max_concurrent`. |

## Block `prometheus "<id>".tls`

The TLS link to one Prometheus source (12.14).

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `prometheus "<id>".tls.ca_file` | an absolute path of 1 to 4096 bytes | no | V | an `https` URL | an `http` URL | `"/run/secrets/prometheus-ca/ca.crt"` | A PEM file of CA certificates (13.13). |
| `prometheus "<id>".tls.server_name` | a DNS name of 1 to 253 bytes | no | V | an `https` URL | an `http` URL | `"prometheus"` | The name that the certificate must hold. |

## Block `mysql "<id>"`

One MySQL or MariaDB server for panel queries (section 8e). The label is the source id and it is unique across the kinds of source.

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `mysql "<id>".label` | a text of 1 to 240 bytes with no control character | no | V | always | never | `"Shop"` | The label in the page and in the action document: 1 to 60 characters. |
| `mysql "<id>".host` | a DNS name of 1 to 253 bytes, or an IP address | no | V | always | never | `"hune-mysql-ro"` | The one host that Hune connects to (8e.4): a DNS name or an IP address. A Unix socket path and a connection string are not valid. The certificate of the server MUST hold this name. |
| `mysql "<id>".port` | an integer from 1 to 65535 | no | V | always | never | `3306` | The port of the host. |
| `mysql "<id>".database` | a text of 1 to 64 bytes with no control character | no | V | always | never | `"shop"` | The default database of the connection (8e.4). It matches `^[A-Za-z0-9_]{1,64}$`. A query can name another database that the account can read. |
| `mysql "<id>".user` | a text of 1 to 80 bytes with no control character | no | V, E, F | always | never | `user_file = "/run/secrets/mysql-shop/username"` | The name of the read-only account (8e.14). |
| `mysql "<id>".password` | a text of 1 to 1024 bytes | yes | E, F | always | never | `password_file = "/run/secrets/mysql-shop/password"` | The password of the read-only account. |
| `mysql "<id>".auth_plugin` | "caching_sha2_password" or "mysql_native_password" | no | V | always | never | `"caching_sha2_password"` | The only plugin of the login (8e.4). The plugin `caching_sha2_password` needs `tls_mode = "verify-full"` (C74). |
| `mysql "<id>".tls_mode` | "verify-full" or "disable" | no | V | always | never | `"verify-full"` | The value `verify-full` checks the certificate and the host name (12.14). |
| `mysql "<id>".connect_timeout` | a duration from 100ms to 1m | no | V | always | never | `"5s"` | The longest time for the connection, the TLS handshake, the login and the session setup (8e.4, 8e.5). |
| `mysql "<id>".max_execution_time` | a duration from 1s to 1h | no | V | always | never | `"1m"` | The longest run of a query (11.24, section 8e). A whole number of seconds. It sets the time limit of the session and the base of the deadline (8e.8). |
| `mysql "<id>".max_result_rows` | an integer from 1 to 1000000000 | no | V | always | never | `100000` | The most rows of a result. |
| `mysql "<id>".max_result_bytes` | a size in bytes from 1048576 to 1073741824 | no | V | always | never | `33554432` | The most bytes of a result. |
| `mysql "<id>".max_query_size` | a size in bytes from 262144 to 16777216 | no | V | always | never | `1048576` | The largest expanded SQL (section 7). Hune checks it itself. |
| `mysql "<id>".max_concurrent` | an integer from 1 to 256 | no | V | always | never | `16` | The most queries at one time on this source, and the size of its pool (8e.10). |
| `mysql "<id>".queue_wait` | a duration from 0s to 1m | no | V | always | never | `"5s"` | The longest wait for a place (12.16). |
| `mysql "<id>".max_concurrent_per_subject` | an integer from 1 to 256 | no | V | `access.mode = "authzen"` | `access.mode = "open"` | `6` | The most queries at one time for one subject on this source. It is at most `max_concurrent`. |

## Block `mysql "<id>".tls`

The TLS link to one MySQL source (12.14).

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `mysql "<id>".tls.ca_file` | an absolute path of 1 to 4096 bytes | no | V | `tls_mode = "verify-full"` | `tls_mode = "disable"` | `"/run/secrets/mysql-shop-ca/ca.crt"` | A PEM file of CA certificates (13.13). |

## Block `redis "<id>"`

One standalone server of Redis, KeyDB or Valkey for panel queries (section 8f). The label is the source id and it is unique across the kinds of source.

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `redis "<id>".label` | a text of 1 to 240 bytes with no control character | no | V | always | never | `"Cache"` | The label in the page and in the action document: 1 to 60 characters. |
| `redis "<id>".host` | a DNS name of 1 to 253 bytes, or an IP address | no | V | always | never | `"keydb"` | The one host that Hune connects to (8f.4): a DNS name or an IP address, with no port. A Unix socket path, a URL, a login and a port are not valid. |
| `redis "<id>".port` | an integer from 1 to 65535 | no | V | always | never | `6379` | The port of the host. |
| `redis "<id>".tls_mode` | "verify-full" or "disable" | no | V | always | never | `"verify-full"` | The value `verify-full` checks the certificate and the host name (12.14). |
| `redis "<id>".user` | a text of 1 to 128 bytes with no space and no control character | no | V, E, F | always | never | `user_file = "/run/secrets/redis-cache/username"` | The ACL user of 8f.14: 1 to 128 bytes from `!` to `~`. The value `default` is not valid. |
| `redis "<id>".password` | a text of 1 to 1024 bytes | yes | E, F | always | never | `password_file = "/run/secrets/redis-cache/password"` | The password of the ACL user. |
| `redis "<id>".account_check` | "acl" or "none" | no | V | always | never | `"acl"` | The value `acl` makes the probe read the rules of the account with ACL GETUSER and refuse an account that can do more than read (8f.13). The value `none` makes the probe skip this check (W18). |
| `redis "<id>".keys` | a list of 1 to 256 texts, each of 1 to 512 bytes of printable ASCII | no | V | always | never | `["rpc:ban:*", "hb:*"]` | The keys that a query can read. Each item is a key pattern of 7.83 with a prefix of 1 byte or more. No item is repeated. |
| `redis "<id>".redact` | a list of 0 to 256 texts, each of 1 to 512 bytes of printable ASCII | no | V | always | never | `["rpc:token:*"]` | The keys whose values Hune never reads. Each item is a key pattern of 7.83, and `*` alone is valid. No item is repeated. The key has no default: `[]` redacts no value. |
| `redis "<id>".connect_timeout` | a duration from 100ms to 1m | no | V | always | never | `"5s"` | The longest time for the connection, TLS and the login (8f.4). |
| `redis "<id>".max_execution_time` | a duration from 1s to 1h | no | V | always | never | `"30s"` | The longest run of a query (11.24, section 8f). A whole number of seconds. |
| `redis "<id>".max_result_rows` | an integer from 1 to 1000000000 | no | V | always | never | `10000` | The most rows of a result. |
| `redis "<id>".max_result_bytes` | a size in bytes from 1048576 to 1073741824 | no | V | always | never | `16777216` | The most bytes of a result. |
| `redis "<id>".max_value_bytes` | a size in bytes from 1024 to 67108864 | no | V | always | never | `1048576` | The largest value, field, item or member that Hune reads (8f.7). It is at most `max_result_bytes`. |
| `redis "<id>".max_scan_steps` | an integer from 1 to 1000000 | no | V | always | never | `10000` | The most calls of SCAN, HSCAN or SSCAN in one query (7.85). |
| `redis "<id>".scan_count` | an integer from 10 to 1000 | no | V | always | never | `100` | The value of `COUNT` of each call of SCAN, HSCAN or SSCAN (8f.5). A higher value blocks the other clients of the server for a longer time (8f.7). |
| `redis "<id>".max_concurrent` | an integer from 1 to 256 | no | V | always | never | `4` | The most queries at one time on this source (8f.10). |
| `redis "<id>".queue_wait` | a duration from 0s to 1m | no | V | always | never | `"5s"` | The longest wait for a place (12.16). |
| `redis "<id>".max_concurrent_per_subject` | an integer from 1 to 256 | no | V | `access.mode = "authzen"` | `access.mode = "open"` | `2` | The most queries at one time for one subject on this source. It is at most `max_concurrent`. |

## Block `redis "<id>".tls`

The TLS link to one Redis source (12.14).

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `redis "<id>".tls.ca_file` | an absolute path of 1 to 4096 bytes | no | V | `tls_mode = "verify-full"` | `tls_mode = "disable"` | `"/run/secrets/redis-cache-ca/ca.crt"` | A PEM file of CA certificates (13.13). |

## Block `geomap`

The tile source of the panel type `geomap` (13.12c). The block is optional. Without it, the page contacts no tile host, and a map draws its markers on a plain background.

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `geomap.tile_url` | a text of 16 to 512 bytes of printable ASCII | no | V | the block `geomap` exists | never | `"https://tiles.example.org/osm/{z}/{x}/{y}.png"` | The template of the URL of a tile (13.12c). It has `https://`, a lower-case DNS name with a dot, an optional port and a path. The path holds `{z}`, `{x}` and `{y}` once each. An optional fixed query can follow. The page loads each tile as an image. The directive `img-src` gets the host and the path up to the last `/` before the first placeholder (12.8). |
| `geomap.attribution` | a text of 1 to 800 bytes with no control character | no | V | the block `geomap` exists | never | `"Map tiles: example.org"` | The attribution of the tiles: 1 to 200 characters, with no bidirectional control, no zero-width character and no line or paragraph separator. The page shows it as text, with no link. |
| `geomap.max_zoom` | an integer from 0 to 22 | no | V | the block `geomap` exists | never | `19` | The highest zoom of a map. The lowest zoom is 0. |

## Block `alerting`

The alert module (section 29). The block is always in the file. With `alerting.enabled = false`, it has no other key and no block.

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `alerting.enabled` | a boolean | no | V | always | never | `false` (local), `true` (distributed) | The value `true` starts the module: the leader, the scheduler and the dispatcher (26.10, 26.11, 26.13), the routes of section 30 and the actions of 27.2. It needs the PostgreSQL store as the primary store, or `storage.read_only = true` (C90). The state database follows 26.1a (C101). |
| `alerting.min_interval` | a duration from 1s to 1h | no | V | `alerting.enabled = true` | `alerting.enabled = false` | absent (local), `"30s"` (distributed) | The lowest `every` of an alert (class C, 22.5). It is at least `alerting.max_evaluation_time` (C91): a run ends before the next run of the fastest alert. A floor above 1h would refuse an hourly alert. |
| `alerting.max_evaluation_time` | a duration from 1s to 10m | no | V | `alerting.enabled = true` | `alerting.enabled = false` | absent (local), `"30s"` (distributed) | The longest wall time of one run, from its start to its last expression. The run then stops with the run code `evaluation_timeout` (24.12). It also bounds the deadline of each query of the run (24.3). Above 10 minutes, one run holds a place of the leader for too long. |
| `alerting.max_concurrent_evaluations` | an integer from 1 to 256 | no | V | `alerting.enabled = true` | `alerting.enabled = false` | absent (local), `8` (distributed) | The most runs at one time on the leader (24.3). Each run holds up to `alerting.max_cells` cells, so the key bounds the memory of the runs: at most `max_concurrent_evaluations` x `max_cells` x 16 bytes (W31). |
| `alerting.max_series` | an integer from 1 to 10000 | no | V | `alerting.enabled = true` | `alerting.enabled = false` | absent (local), `1000` (distributed) | The most series or items of one ref, and of the condition (23.23). Above it, the run error `too_many_series`; Hune never cuts the data. A decided run writes one value row for each condition series, in one transaction (26.12). The upper bound keeps this transaction under 10000 value rows, and 40000 rows of series and of members. It is at most `alerting.max_cells` (C95). |
| `alerting.max_cells` | an integer from 1000 to 100000000 | no | V | `alerting.enabled = true` | `alerting.enabled = false` | absent (local), `1000000` (distributed) | The most cells that one run holds at one time, over all its refs: one for each item of a ref, and one for each point of a series (23.23). Above it, the run error `too_many_cells`; Hune never cuts the data. One cell costs 16 bytes: a time of 8 bytes and a double of 8 bytes. Thus 100000000 cells take 1.6 GB, the most that one run can hold. The lower bound holds 8 small queries of 125 points. |
| `alerting.max_silence` | a duration from 1m to 720h | no | V | `alerting.enabled = true` | `alerting.enabled = false` | absent (local), `"168h"` (distributed) | The longest silence: `end_ms` minus `start_ms` (25.13, 30.16). The bound of 30 days keeps a silence from a permanent mute. |
| `alerting.quick_silence` | a duration from 1m to 720h | no | V | `alerting.enabled = true` | `alerting.enabled = false` | absent (local), `"1h"` (distributed) | The length of the silence that the Silence button of a card or of a group card makes, with the fixed note "Silenced from the card" (25.13, 30a.17). It is at most `alerting.max_silence` (C94). The session gives the value to the page (30.18). |
| `alerting.value_retention` | a duration from 1h to 2160h | no | V | `alerting.enabled = true` | `alerting.enabled = false` | absent (local), `"720h"` (distributed) | How long a stored value and a row of the run log stay (24.9, 24.10, 26.9). The lower bound is the shortest useful chart. The upper bound of 90 days bounds the tables: an alert with 100 series and `every = "1m"` writes 144000 value rows a day. |
| `alerting.incident_retention` | a duration from 1h to 8760h | no | V | `alerting.enabled = true` | `alerting.enabled = false` | absent (local), `"2160h"` (distributed) | How long a closed incident stays, with the rows that 26.9 attaches to it. An open incident is never removed. The upper bound is one year: an incident is rare and small. |
| `alerting.transition_retention` | a duration from 1h to 8760h | no | V | `alerting.enabled = true` | `alerting.enabled = false` | absent (local), `"720h"` (distributed) | How long a transition stays (25.15, 26.9). It is at most `alerting.incident_retention` (C93): a transition has no meaning without its incident. |
| `alerting.repeat_interval` | a duration from 1m to 168h | no | V | `alerting.enabled = true` | `alerting.enabled = false` | absent (local), `"4h"` (distributed) | The time between two `REPEAT` messages of one pair (25.12). It is more than `alerting.group_window` (C92). The upper bound is one week: a longer wait hides an incident that stays open. |
| `alerting.group_window` | a duration from 1s to 1h | no | V | `alerting.enabled = true` | `alerting.enabled = false` | absent (local), `"30s"` (distributed) | The grouping window of 25.11: Hune adds it to the due time of each message row (25.8). The value `0s` is not valid: give `1s` for the shortest wait. Above 1h, the first message of an incident comes too late. |
| `alerting.max_series_listed` | an integer from 1 to 100 | no | V | `alerting.enabled = true` | `alerting.enabled = false` | absent (local), `20` (distributed) | The most series lines of one message, then the line `and <N> more` (28.3). A line holds a series key of 512 bytes at most, a value text of 28.11 and a level: about 1,000 bytes. So 100 lines keep the text of 28.3 under 100 KiB. 28.3 gives the rule for a type with a smaller limit. |
| `alerting.public_url` | a text of 1 to 512 bytes with no control character | no | V | `alerting.enabled = true` | `alerting.enabled = false` | absent (local), `"https://hune.example.org"` (distributed) | An absolute URL with the scheme `https` or `http`, a host, an optional port and an optional path with no `/` at its end. No query, fragment or user info (29.7). The path followed by `/` is `server.base_path` (C96). Each message has the line `link: <public_url>/alerts#alert=<uid>` (28.3). The bound of 512 bytes keeps the longest text with no series line under the limit of `discord` (28.3 rule 15). |
| `alerting.ca_file` | an absolute path of 1 to 4096 bytes | no | V | `alerting.enabled = true` and the file has a channel with TLS | `alerting.enabled = false`, or the file has no channel with TLS (C100) | absent (local), `"/run/secrets/alerting-ca/ca.pem"` (distributed) | A PEM file of CA certificates (13.13): the trust roots of the TLS link of each channel with TLS (28.2 rule 2). Hune uses no system store (12.14), so the file holds the root of each host of such a channel, a public host too. |

## Block `alerting.postgres`

The state database of the alerts in a file with no block `storage.postgres` (26.1a). Its keys are the connection keys of `storage.postgres`, with the same checks. The database is not a store: the catalog never reads it, and only `serve` connects to it.

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `alerting.postgres.host` | a DNS name of 1 to 253 bytes, or an IP address | no | V | the block `alerting.postgres` exists | never | `"hune-alerting-rw"` | The host of the PostgreSQL server of the state database. Give the primary server itself, never a pooler (26.1a rule 13). |
| `alerting.postgres.port` | an integer from 1 to 65535 | no | V | the block `alerting.postgres` exists | never | `5432` | The port of the PostgreSQL server. |
| `alerting.postgres.database` | a text of 1 to 63 bytes with no control character | no | V | the block `alerting.postgres` exists | never | `"hune_alerting"` | The name of the state database. |
| `alerting.postgres.user` | a text of 1 to 63 bytes with no control character | no | V, E, F | the block `alerting.postgres` exists | never | `user_file = "/run/secrets/alerting-pg/username"` | The name of the application role: the role of `serve` (5.25). |
| `alerting.postgres.password` | a text of 1 to 1024 bytes | yes | E, F | the block `alerting.postgres` exists | never | `password_file = "/run/secrets/alerting-pg/password"` | The password of the application role. |
| `alerting.postgres.sslmode` | "verify-full" or "disable" | no | V | the block `alerting.postgres` exists | never | `"verify-full"` | The value `verify-full` checks the certificate and the name (12.14). |
| `alerting.postgres.max_connections` | an integer from 2 to 64 | no | V | the block `alerting.postgres` exists | never | `4` | The size of the pool of the routes of the state. The lock session is not in the pool (26.10 rule 1). |
| `alerting.postgres.connect_timeout` | a duration from 1s to 1m | no | V | the block `alerting.postgres` exists | never | `"5s"` | The longest wait for a connection. |
| `alerting.postgres.statement_timeout` | a duration from 100ms to 1m | no | V | the block `alerting.postgres` exists | never | `"10s"` | The longest statement. Hune also uses it as `idle_in_transaction_session_timeout` (5.23). |
| `alerting.postgres.schema_lock_timeout` | a duration from 1s to 10m | no | V | the block `alerting.postgres` exists | never | `"60s"` | The longest wait for the schema lock, and for each lock of the schema work (26.1a rule 6). The key has no default. |

## Block `alerting.postgres.tls`

The TLS link to the state database (12.14).

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `alerting.postgres.tls.ca_file` | an absolute path of 1 to 4096 bytes | no | V | `alerting.postgres.sslmode = "verify-full"` | `alerting.postgres.sslmode = "disable"` | `"/run/secrets/alerting-pg-ca/ca.crt"` | A PEM file of CA certificates (13.13). |
| `alerting.postgres.tls.server_name` | a DNS name of 1 to 253 bytes | no | V | `alerting.postgres.sslmode = "verify-full"` | `alerting.postgres.sslmode = "disable"` | `"hune-alerting-rw"` | The name that the certificate must hold. |

## Block `alerting.postgres.owner`

The owner role of the state database. The leader loop of `serve` uses it to create or upgrade the schema (26.1a). The owner connection goes direct to the primary server, never through a pooler. The database name and the TLS settings are those of `alerting.postgres`.

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `alerting.postgres.owner.host` | a DNS name of 1 to 253 bytes, or an IP address | no | V | the block `alerting.postgres` exists | never | `"hune-alerting-rw"` | The host of the owner connection. Give the primary server itself, never a pooler. |
| `alerting.postgres.owner.port` | an integer from 1 to 65535 | no | V | the block `alerting.postgres` exists | never | `5432` | The port of the owner connection. |
| `alerting.postgres.owner.user` | a text of 1 to 63 bytes with no control character | no | V, E, F | the block `alerting.postgres` exists | never | `user_file = "/run/secrets/alerting-pg-owner/username"` | The name of the owner role: the role that owns the database. It differs from `alerting.postgres.user` (C102). |
| `alerting.postgres.owner.password` | a text of 1 to 1024 bytes | yes | E, F | the block `alerting.postgres` exists | never | `password_file = "/run/secrets/alerting-pg-owner/password"` | The password of the owner role. |
| `alerting.postgres.owner.statement_timeout` | a duration from 1s to 1h | no | V | the block `alerting.postgres` exists | never | `"120s"` | The longest statement of the schema work. The owner session uses `alerting.postgres.connect_timeout` as its `idle_in_transaction_session_timeout`. The value is more than `alerting.postgres.schema_lock_timeout` (C103). |

## Block `channel "<name>"`

One notification channel (section 28). The label is the name of the channel: it matches `^[a-z0-9][a-z0-9-]{0,39}$` and is unique among the `channel` blocks. The key `type` chooses the keys of the block.

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value | Description |
|---|---|---|---|---|---|---|---|
| `channel "<name>".type` | "portal", "webhook", "telegram", "discord" or "email" | no | V | always | never | absent (local), `"telegram"`, `"portal"`, `"webhook"` (distributed) | The type of the channel (28.1). It chooses the keys of the block. |
| `channel "<name>".label` | a text of 1 to 240 bytes with no control character | no | V | always | never | absent (local), `"Ops Telegram"`, `"Portal on-call"`, `"Billing webhook"` (distributed) | The label in the page and in the action document (27.5): 1 to 60 characters. |
| `channel "<name>".timeout` | a duration from 1s to 1m | no | V | always | never | absent (local), `"10s"` (distributed) | The longest time of one attempt, from the connection to the end of the answer (28.9). A longer attempt fails. |
| `channel "<name>".base_url` (type `telegram`) | a text of 1 to 2048 bytes with no control character | no | V | the type is `"telegram"` | the type is another | absent (local), `"https://api.telegram.org"` (distributed) | The server of the Bot API: a URL with the scheme `https`, a host and an optional port. No path, query, fragment or user info (29.7). |
| `channel "<name>".bot_token` | a text of 1 to 256 bytes with no space and no control character | yes | E, F | the type is `"telegram"` | the type is another | absent (local), `bot_token_file = "/run/secrets/telegram/token"` (distributed) | The token of the bot. |
| `channel "<name>".chat_id` | a text of 1 to 33 bytes with no space and no control character | no | V | the type is `"telegram"` | the type is another | absent (local), `"-1001234567890"` (distributed) | The chat that gets the messages. It matches `^-?[0-9]{1,20}$` or `^@[A-Za-z0-9_]{5,32}$` (29.7). |
| `channel "<name>".webhook_url` | a text of 1 to 2048 bytes with no control character | yes | E, F | the type is `"discord"` | the type is another | `webhook_url_file = "/run/secrets/discord/webhook"` | A URL with the scheme `https`, a host, an optional port and a path. No query, fragment or user info (29.7). The URL holds the token of the webhook, so the key is a secret. |
| `channel "<name>".base_url` (type `portal`) | a text of 1 to 2048 bytes with no control character | no | V | the type is `"portal"` | the type is another | absent (local), `"https://portal.example.org"` (distributed) | The portal of the Inbox (28.4): a URL with the scheme `https`, or `http` with `plain_http = true` (C104), a host and an optional port. No path, query, fragment or user info (29.7). |
| `channel "<name>".plain_http` (type `portal`) | a boolean | no | V | the type is `"portal"` | the type is another | absent (local), `false` (distributed) | The value `true` sends each request with no TLS, on a private network only (28.2 rule 11). It must agree with the scheme of `base_url` (C104). |
| `channel "<name>".api_key` | a text of 5 to 256 bytes with no space and no control character | yes | E, F | the type is `"portal"` | the type is another | absent (local), `api_key_file = "/run/secrets/portal-oncall/api-key"` (distributed) | The key of a sender of the Inbox. It starts with `api_` (29.7). The portal limits what it can do. |
| `channel "<name>".group` | a text of 1 to 64 bytes with no space and no control character | no | V | the type is `"portal"` and `user` is absent | the type is another, or `user` is present | absent (local), `"oncall"` (distributed) | The id of an Inbox group: 1 to 64 characters of `a-z`, `0-9`, `-` and `_`. Exactly one of `group` and `user` (C99). |
| `channel "<name>".user` (type `portal`) | a text of 1 to 128 bytes with no control character | no | V | the type is `"portal"` and `group` is absent | the type is another, or `group` is present | absent | The login of an account of the portal. Exactly one of `group` and `user` (C99). |
| `channel "<name>".url` | a text of 1 to 2048 bytes with no control character | no | V | the type is `"webhook"` | the type is another | absent (local), `"https://hooks.example.org/v1/alerts"` (distributed) | A URL with the scheme `https`, or `http` with `plain_http = true` (C104), a host, an optional port and an optional path. No query, fragment or user info (29.7). Hune sends a `POST` with a JSON body (28.5). |
| `channel "<name>".plain_http` (type `webhook`) | a boolean | no | V | the type is `"webhook"` | the type is another | absent (local), `false` (distributed) | The value `true` sends each request with no TLS, on a private network only (28.2 rule 11). It must agree with the scheme of `url` (C104). |
| `channel "<name>".header_name` | a text of 1 to 64 bytes with no space and no control character | no | V | the type is `"webhook"` | the type is another | absent (local), `"X-Api-Key"` (distributed) | The header that carries the credential of the webhook: a header name of RFC 9110 that Hune does not set (29.7). |
| `channel "<name>".header_value` | a text of 1 to 4096 bytes | yes | E, F | the type is `"webhook"` | the type is another | absent (local), `header_value_file = "/run/secrets/billing-webhook/api-key"` (distributed) | The value of the header: visible ASCII characters and spaces, with no space at either end. |
| `channel "<name>".smtp_host` | a text of 1 to 253 bytes with no space and no control character | no | V | the type is `"email"` | the type is another | `"smtp.example.org"` | A DNS name (29.7). Not an IP address, because the certificate must hold the name. |
| `channel "<name>".smtp_port` | an integer from 1 to 65535 | no | V | the type is `"email"` | the type is another | `465` | The port of the SMTP server. |
| `channel "<name>".tls` | "implicit" or "starttls" | no | V | the type is `"email"` | the type is another | `"implicit"` | `implicit` starts TLS at the connection. `starttls` starts TLS after the greeting, and refuses the send when the server does not offer it. No mode sends in clear text. |
| `channel "<name>".user` (type `email`) | a text of 1 to 256 bytes with no control character | no | V, E, F | the type is `"email"` | the type is another | `"alerts@example.org"` | The login of the SMTP account. |
| `channel "<name>".password` | a text of 1 to 1024 bytes | yes | E, F | the type is `"email"` | the type is another | `password_file = "/run/secrets/smtp/password"` | The password of the SMTP account. |
| `channel "<name>".from` | a text of 3 to 254 bytes with no space and no control character | no | V | the type is `"email"` | the type is another | `"alerts@example.org"` | The sender: an address of 29.7. |
| `channel "<name>".to` | a list of 1 to 16 texts, each of 3 to 254 bytes with no space and no control character | no | V | the type is `"email"` | the type is another | `["oncall@example.org"]` | The recipients: addresses of 29.7, with no repeated item. |

