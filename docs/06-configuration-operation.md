# Part 6: Configuration and operation

Part 6 of the Hune specification (see `01-overview.md`).

This part has two sections: 13 (configuration) and 14 (observability and operation). Section 13 owns the table of the
configuration keys. The other parts name keys of this table only.

## 13. Configuration

### 13.1 One file, one source

Hune reads its configuration from one HCL file. Each subcommand that needs a configuration takes the option
`--config <path>` (short form `-c <path>`). There is no default path: a subcommand without the option stops with the
exit code 2. These subcommands are the exceptions:

- `version` and `print-reference` read no configuration (13.21).
- `copy-store` takes `--from <path>` and `--to <path>` in place of `--config` (section 5).
- `import-grafana` without `--write` takes `--config` as an option (section 15).

The file is the only source of the configuration. Hune reads an environment variable only when an attribute of the
file names it with `_env` (13.5). Hune reads a file other than the configuration file only when a key names it.

Hune reads the file one time, at start, into one typed structure. The rest of the code reads only this structure. A
change of the file has an effect only after a restart (13.26).

The engine is `hclconf`, a crate of this workspace with a `PROVENANCE` file. It is written for Hune from this section. It has these three rules:

1. A duration has exactly one integer and one unit (13.4). The texts `1m 30s`, `us` and `ns` are not valid.
2. A block can depend on a mode key, as an attribute can.
3. A boolean key can be a mode key.

The annotations of a dashboard (4.5b) add no key. Their limits are constants of the code: 8 annotations, 1,000 rows for each query, 2,000 marks for each panel and the limits of a text (4.35). The keys `max_result_rows`, `max_result_bytes`, `max_execution_time` and `max_concurrent` of a source apply to an annotation query as they apply to a panel query. A closed configuration has nothing new to check. The configuration reference does not change.

### 13.2 The nine configuration rules

| Rule | What Hune does | Test |
|---|---|---|
| 1. Closed schema | An unknown block, an unknown attribute, a duplicate attribute, a duplicate block and a duplicate label stop the start. | Unit: one case for each kind. |
| 2. Fail-fast | Each configuration error stops the program before it binds a port. The message names the key, the expected type or range, and the value (13.14). | Unit: the text of each error. |
| 3. No coercion | Hune never changes a value. The text `"5"` is not the integer `5`. `1.0`, `1e3`, `-1` and `007` are not integers. A value out of range stops the start. | Unit: each refused form. |
| 4. Typed once | `hclconf` checks the file against the key table, and Hune builds one typed structure from it. | Code review; the unit tests of the extraction. |
| 5. Single source | The environment is captured and cleared at start. No crate reads `RUST_LOG`, `OTEL_*`, a proxy variable or a CA store variable (13.23). The dependencies obey too: the crate `mongodb` is a local copy with no read, the crates of the Kafka decompressors have no read, the Redis client is code of Hune with no read, and the other reads are inert (13.23). | The environment test (13.24). The job `policy` and the test `mongosource_hello` (16.9b, 16.18). |
| 6. `_env` and `_file` | Exactly one form of each key. A secret accepts only `_env` and `_file`. The tables of 13.8 to 13.12r, 29.4 and 29.5 give the forms of each key (13.5). | Unit: two forms, no form, secret in clear text, absent variable, empty file. |
| 7. Documented defaults | Eight keys have a default value: `server.query_inspect` (default `false`), `server.repeat_max_per_panel` (default 24), `server.repeat_max_per_section` (default 12), `server.repeat_max_per_dashboard` (default 120), `server.compress_static` (default `true`), `server.transform_max_cells` (default 10000000), `server.list_filters_min_dashboards` (default 6) and `server.lookup_max_keys` (default 1000). The file can omit these keys. No other key has a default value. The key `clickhouse "<id>".adhoc_columns` is optional with no default: absent, no ad hoc filter applies (4.10c). The file gives each other key that applies. A key that does not apply must not be in the file. `hune print-reference` writes complete files and the reference document from the key table (13.21). | The job `policy` compares `docs/configuration-reference.md` with the output. |
| 8. Effective configuration | `hune print-config` prints the value and the source of each key, with the secrets hidden. `serve` writes the same values in its start log (13.20, 13.22). | Unit: the output for the two example files. |
| 9. Contradictions | Two keys that contradict each other stop the start (13.14). | Unit: one case for each check. |

### 13.3 Syntax of the file

The file is a subset of HCL:

- Blocks, labelled blocks (`clickhouse "prod" { }`) and attributes (`name = value`).
- Values are literals only: a text in double quotes, a whole number, `true`, `false`, or a list in brackets.
- A text has the escapes `\"`, `\\`, `\n`, `\r`, `\t` and `\uXXXX`. A text ends on its line.
- Comments start with `#` or `//`, or sit between `/*` and `*/`.
- The engine refuses expressions, operators, functions, variables, templates (`${...}` and `%{...}`), heredocs, objects
  and `null`. The error names the key and says "write a literal value".
- A text with a character that a literal never needs outside quotes (`? : + - * / % ! < > & |`) is a syntax error.

A syntax error and a duplicate attribute stop the check at once: the list then has one error. Each other error is in
the list, in the order of the file (13.25).

### 13.4 Durations, sizes, integers, booleans, texts and lists

| Kind | Syntax | Examples | Refused |
|---|---|---|---|
| Duration | A text with one whole number and one unit: `ms`, `s`, `m` or `h`. No sign, no fraction, no space, no leading zero (except `0`). | `"500ms"`, `"30s"`, `"5m"`, `"1h"`, `"0s"` | `"1m30s"`, `"1m 30s"`, `"1.5s"`, `"-1s"`, `"05s"`, `"30"`, `30`, `"30 s"`, `"1d"` |
| Size | A whole number of bytes. No unit. | `33554432` | `"32MiB"`, `32e6`, `"33554432"` |
| Integer | A whole number in decimal, with no sign, no leading zero, no fraction and no exponent. | `16`, `0` | `16.0`, `"16"`, `+16`, `016` |
| Boolean | `true` or `false`. | `true` | `"true"`, `1`, `yes` |
| Text | A text in double quotes. | `"Production"` | `Production` |
| List | Values in brackets with commas. | `["a", "b"]` | |

Some durations must be a whole number of seconds: `access.identity.max_age`, `access.identity.clock_skew` and the
`max_execution_time` of each `clickhouse`, `postgres`, `mongodb`, `kafka`, `prometheus`, `mysql` and `redis` block. For these keys, `"1500ms"` stops the start and `"2000ms"` is valid.

### 13.5 `_env` and `_file`

An attribute `<name>` that accepts the indirection has three forms:

- `<name> = "..."`: the value is in the file (form V).
- `<name>_env = "VAR"`: the value is in the environment variable `VAR` (form E).
- `<name>_file = "/path"`: the value is the content of the file at `/path`, without one last line end (form F). The last
  line end is `\n` or `\r\n`.

These rules apply:

- Give exactly one form. Two forms stop the start, and Hune then reads neither the variable nor the file.
- No form of a necessary key stops the start.
- A secret accepts only E and F. A secret in clear text stops the start, also together with another form. The error
  never shows the value.
- A key that does not accept the indirection refuses `<name>_env` and `<name>_file`.
- A variable that is not set, or whose value is empty, stops the start. A value that starts or ends with a space or a
  line end stops the start. A value that is not UTF-8 stops the start.
- A file that Hune cannot read stops the start. A file content that is empty or not UTF-8 also stops the start. So
  does a content of more than 65536 bytes, or with a byte order mark.
- The name of the variable has `A-Z`, `a-z`, `0-9` and `_`, and does not start with a digit. The names `SSL_CERT_FILE`
  and `SSL_CERT_DIR` stop the start (13.23).
- The error gives the attribute and the variable or the path, never the value.
- `print-config` shows the source of each value: `file`, `env:VAR` or `file:/path` (13.20).

These keys accept the indirection:

| Key | Forms | Secret |
|---|---|---|
| `storage.postgres.user` | V, E, F | no |
| `storage.postgres.password` | E, F | yes |
| `storage.postgres.owner.user` | V, E, F | no |
| `storage.postgres.owner.password` | E, F | yes |
| `access.identity.public_keys` | V, E, F | no |
| `access.pdp.url` | V, E, F | no |
| `access.pdp.token` | E, F | yes |
| `telemetry.otlp_endpoint` | V, E, F | no |
| `clickhouse "<id>".user` | V, E, F | no |
| `clickhouse "<id>".password` | E, F | yes |
| `clickhouse "<id>".client_key` | E, F | yes |
| `postgres "<id>".user` | V, E, F | no |
| `postgres "<id>".password` | E, F | yes |
| `mongodb "<id>".uri` | V, E, F | no; a value in the file holds no secret (13.13) |
| `kafka "<id>".user` | V, E, F | no |
| `kafka "<id>".password` | E, F | yes |
| `prometheus "<id>".user` | V, E, F | no |
| `prometheus "<id>".password` | E, F | yes |
| `prometheus "<id>".token` | E, F | yes |
| `prometheus "<id>".header_value` | E, F | yes |
| `mysql "<id>".user` | V, E, F | no |
| `mysql "<id>".password` | E, F | yes |
| `redis "<id>".user` | V, E, F | no |
| `redis "<id>".password` | E, F | yes |
| `channel "<name>".bot_token` | E, F | yes |
| `channel "<name>".webhook_url` | E, F | yes |
| `channel "<name>".api_key` | E, F | yes |
| `channel "<name>".url` (type `webhook`) | V, E, F | no; a value from `_env` or `_file` is hidden (29.6) |
| `channel "<name>".header_value` | E, F | yes |
| `channel "<name>".user` (type `email`) | V, E, F | no |
| `channel "<name>".password` | E, F | yes |

Each other key accepts only the form V.

The key `mongodb "<id>".uri` is not a secret, but its value can hold one: a password, or an option of a credential. 13.13 refuses such a value in the file, and `print-config`, the start log and each error hide the secret parts (13.20).

### 13.6 Paths

- Each path is absolute: the value of a `_file` attribute, each key whose name ends in `ca_file`,
  `clickhouse "<id>".client_cert_file`, and `path` of a block `storage.volume`. A relative path stops the start.
- A key whose name ends in `ca_file` is a path key, not an indirection. So is the key `client_cert_file`. Hune reads
  each such file as a PEM file (13.13).
- A path has 1 to 4096 bytes and no NUL byte.
- `_file` values, CA files and the files of `client_cert_file` are regular files. Hune opens their last part with
  `O_NOFOLLOW`.
- Section 5 gives the rules of `path` of a volume (absolute, canonical, no symbolic link).

### 13.7 Blocks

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
| `clickhouse "<id>"` | 0 to 64 (1 to 64 source blocks in all, C14) | no condition | never |
| `postgres "<id>"` | 0 to 64 (1 to 64 source blocks in all, C14) | no condition | never |
| `mongodb "<id>"` | 0 to 64 (1 to 64 source blocks in all, C14) | no condition | never |
| `kafka "<id>"` | 0 to 64 (1 to 64 source blocks in all, C14) | no condition | never |
| `prometheus "<id>"` | 0 to 64 (1 to 64 source blocks in all, C14) | no condition | never |
| `mysql "<id>"` | 0 to 64 (1 to 64 source blocks in all, C14) | no condition | never |
| `redis "<id>"` | 0 to 64 (1 to 64 source blocks in all, C14) | no condition | never |
| `clickhouse "<id>".tls` | 0 or 1 | the `url` of the block has the scheme `https` | the `url` of the block has the scheme `http` |
| `postgres "<id>".tls` | 0 or 1 | `sslmode = "verify-full"` of the block | `sslmode = "disable"` of the block |
| `kafka "<id>".tls` | 0 or 1 | `tls_mode = "verify-full"` of the block | `tls_mode = "disable"` of the block |
| `prometheus "<id>".tls` | 0 or 1 | the `url` of the block has the scheme `https` | the `url` of the block has the scheme `http` |
| `mysql "<id>".tls` | 0 or 1 | `tls_mode = "verify-full"` of the block | `tls_mode = "disable"` of the block |
| `redis "<id>".tls` | 0 or 1 | `tls_mode = "verify-full"` of the block | `tls_mode = "disable"` of the block |
| `geomap` | 0 or 1 | never (the block is optional) | never |
| `alerting` | 1 | always | never |
| `alerting.postgres` | 0 or 1 | `alerting.enabled = true` and the file has no block `storage.postgres` (C101) | `alerting.enabled = false` (C97), or the file has the block `storage.postgres` (C101) |
| `alerting.postgres.tls` | 0 or 1 | `alerting.postgres.sslmode = "verify-full"` | `alerting.postgres.sslmode = "disable"` |
| `alerting.postgres.owner` | 1 | the block `alerting.postgres` exists | never |
| `channel "<name>"` | 0 to 64 | no condition | `alerting.enabled = false` |

The tables of 13.8 to 13.12e, 13.12p, 13.12r, 29.4, 29.4a and 29.5 are the complete key table. These rules apply to each row:

- Eight keys have a default value: `server.query_inspect`, the three keys `server.repeat_max_per_*`, `server.compress_static`, `server.transform_max_cells`, `server.list_filters_min_dashboards` and `server.lookup_max_keys`. The key `clickhouse "<id>".adhoc_columns` is optional with no default (13.12). Each other key that applies is necessary. A key that does not apply is forbidden.
- "Forms" uses V, E and F of 13.5.
- "Necessary when" and "Forbidden when" give the mode. A row with "always" has no mode. The keys of a block with a mode
  follow the mode of the block.
- "Reference value" is the value that `hune print-reference` writes (13.21). It is not a default.

### 13.8 Key table: server

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value |
|---|---|---|---|---|---|---|
| `server.listen` | IP address and port, canonical form, such as `"0.0.0.0:8080"`. The main listener (14.2). | no | V | always | never | `"0.0.0.0:8080"` |
| `server.ops_listen` | IP address and port, canonical form. The listener of the probes and the metrics (14.2). | no | V | always | never | `"0.0.0.0:9090"` |
| `server.history` | Boolean. The value `true` gives the history of a dashboard of the primary store: the list of versions, one version, the diff of two versions and the restore (6.17, 6.18). The value `false` refuses these routes with `403 history_disabled`, and the page shows no History entry. The key has no default: the file always says it. In the mode `authzen`, the value `true` is the ceiling: the PDP can only restrict it with the action `dashboard.history` (11.18). A dashboard of a store that is not the primary store has no history, whatever the value (5.18). | no | V | always | never | `true` |
| `server.export` | Boolean. The value `true` gives the file of the current document of a dashboard: `download=true` on the read of a dashboard (6.14). The value `false` refuses these requests with `403 export_disabled`, and the page shows no Export or Download entry. The key has no default: the file always says it. In the mode `authzen`, the value `true` is the ceiling: the PDP can only restrict it with the action `dashboard.export` (11.18). The download of one version of the history is part of the history (6.17), and the commands of the command line are not concerned. | no | V | always | never | `true` |
| `server.query_inspect` | Boolean. The value `true` adds the expanded SQL to the answer of a panel query. The page shows the menu item Inspect. In the mode `authzen`, only a subject with `source.query`, and with `dashboard.write` or `dashboard.view_query`, gets the SQL (11.21). Make sure that you accept this exposure: the SQL holds the values of the variables. | no | V | optional, default `false` | never | `false` |
| `server.repeat_max_per_panel` | Integer, 1 to 200. The most copies of one panel that repeats by a variable (4.13a, 9.8c). Above it, the page shows a message and no copy. The upper bound is `MAX_PANELS` (4.35). | no | V | optional, default `24` | never | `24` |
| `server.repeat_max_per_section` | Integer, 1 to 50. The most copies of one section that repeats by a variable. The upper bound is `MAX_SECTIONS` (4.35). | no | V | optional, default `12` | never | `12` |
| `server.repeat_max_per_dashboard` | Integer, 1 to 200. The most copies of panels that repeat in one dashboard. The upper bound is `MAX_PANELS` (4.35). Contradictions C28 and C29 compare it with the two keys above. | no | V | optional, default `120` | never | `120` |
| `server.compress_static` | Boolean. The value `true` sends the gzip copy of a static file of a text type to a request that accepts gzip (9.3). Hune makes the copies one time at start (14.12). An API answer, the shell and an error are never compressed (12.8a). | no | V | optional, default `true` | never | `true` |
| `server.transform_max_cells` | Integer, 1 to 100000000. The most cells (fields times rows) of the frame that one step of a transform makes in the page (4.35, 9.21a, rule 13). Above it, the panel shows an error and no frame. The session gives the value to the page (6.10), and the page keeps no copy of it. The upper bound is fixed. One cell takes 9 bytes or more: a double and a null flag. Thus 100000000 cells take 900 MB or more, near the memory of one browser tab. | no | V | optional, default `10000000` | never | `10000000` |
| `server.list_filters_min_dashboards` | Integer, 0 to 1000. The list page shows the sort control and the tag filter only when the user sees more dashboards than this number (9.7). With this number or fewer, the page hides them. The value 0 shows them for any list that is not empty. The session gives the value to the page (6.10), and the page keeps no copy of it. The upper bound is fixed at 1000. | no | V | optional, default `6` | never | `6` |
| `server.lookup_max_keys` | Integer, 1 to 10000. The most distinct keys that a query with a lookup sends to its lookup (4.25b, 7.96). Above it, the request gives `422 query_limit` with `limit` = `lookup_max_keys`, and the lookup does not run. The upper bound is fixed: 10000 keys of 1,024 bytes at most stay below 11 MB in a final text. | no | V | optional, default `1000` | never | `1000` |
| `server.max_connections` | Integer, 16 to 65536. The most open connections on `server.listen`. | no | V | always | never | `1024` |
| `server.idle_timeout` | Duration, 1s to 10m. Hune closes a kept connection that is idle for this time. | no | V | always | never | `"75s"` |
| `server.shutdown_grace` | Duration, 5s to 10m. The longest graceful stop (14.13). | no | V | always | never | `"30s"` |
| `server.max_request_bytes` | Size, from the document limit of section 4 plus 65536 to 67108864. The body limit of a dashboard create, save or import (12.16). | no | V | always | never | `8388608` |
| `server.max_result_memory_bytes` | Size, 16777216 to 68719476736. The memory budget of the results in flight (12.16). | no | V | always | never | `536870912` |

With the document limit of 4 MiB of section 4, the lowest `server.max_request_bytes` is 4259840.

### 13.9 Key table: log and telemetry

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value |
|---|---|---|---|---|---|---|
| `log.level` | `"error"`, `"warn"`, `"info"` or `"debug"`. The lowest level that Hune writes (14.6). | no | V | always | never | `"info"` |
| `telemetry.enabled` | Boolean. `true` exports the spans with OTLP (14.9). | no | V | always | never | `false` |
| `telemetry.otlp_endpoint` | URL with the scheme `http` or `https`, a host and an optional port. No path, query, fragment or user info. Hune sends to `<endpoint>/v1/traces`. | no | V, E, F | `telemetry.enabled = true` | `telemetry.enabled = false` | `"http://otel-collector:4318"` |
| `telemetry.ca_file` | Absolute path of a PEM file (13.13). | no | V | `telemetry.enabled = true` and an `https` endpoint | `telemetry.enabled = false`, or an `http` endpoint | absent (the reference endpoint is `http`) |
| `telemetry.service_name` | Text of 1 to 64 bytes of printable ASCII. The resource attribute `service.name`. | no | V | `telemetry.enabled = true` | `telemetry.enabled = false` | `"hune"` |
| `telemetry.export_interval` | Duration, 1s to 5m. | no | V | `telemetry.enabled = true` | `telemetry.enabled = false` | `"15s"` |

The OTLP exporter is part of Hune (14.9, M7). With `telemetry.enabled = true`, the three other keys of the block are
necessary. `telemetry.enabled = false` is valid in each build.

Both reference files (13.16, 13.17) have `enabled = false`. The reference values of the three other keys are the
values of the example of 14.9.

### 13.10 Key table: storage

The block `storage` holds the stores. A volume store is a block `storage.volume "<id>"`: the label is the id of the store. The PostgreSQL store is the block `storage.postgres`, and its id is `postgres`. The file has one store at least (C2).

The primary store is the store with `primary = true`. Exactly one store has it, or the block `storage` has `read_only = true` and no store has it (C10). A file with neither, and a file with two primary stores, stop the start. The primary store is the only store that accepts a write (section 5), and the only store that has history (5.18). It can hold no dashboard.

With `storage.read_only = true`, each store is read-only. Hune accepts no write and has no history, so the file needs `server.history = false` (C35). Hune does not publish `dashboard.write` and `source.query`, but it publishes `dashboard.view_query`. The key `server.query_inspect` cannot be `true` (C36). A write route answers `403 read_only_store`. The session member `editing` is `false`, and it is `true` when a primary store exists.

Each other store is read-only, and its `title` is the name of its root folder in the page. The primary store has no `title` (C30) and it is the only store with `history_keep` (C31). The key `history_keep` is necessary only when `server.history` is `true`. With `server.history = false`, the primary store keeps no earlier version and the key is not permitted.

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value |
|---|---|---|---|---|---|---|
| `storage.read_only` | Boolean. The value `true` says that no store is the primary store (C10). The value `false` is not valid. | no | V | no store has `primary = true` | a store has `primary = true` | absent (the reference files have a primary store) |
| `storage.volume "<id>".path` | Absolute and canonical path of a directory, 1 to 4096 bytes (section 5). The paths of two volumes are different, and no path holds another one (C32). | no | V | always | never | `"/var/lib/hune/dashboards"` (local), absent (distributed) |
| `storage.volume "<id>".title` | Text of 1 to 128 bytes, no control character. The name of the root folder of the store in the page (C30, C34). | no | V | the store is not the primary store | the store is the primary store | `"Lab"` (shown in the reference document only) |
| `storage.volume "<id>".primary` | Boolean. `true` makes this store the primary store. Exactly one store has it (C10). | no | V | never (the key is optional) | another store has `primary = true` | `true` (local), absent (distributed) |
| `storage.volume "<id>".rescan_interval` | Duration, 1s to 1h. The period of the scan for changes made outside Hune. | no | V | always | never | `"5s"` (local), absent (distributed) |
| `storage.volume "<id>".history_keep` | Integer, 1 to 10000. The versions kept for each dashboard and each alert (C31, 22.19). | no | V | the store is the primary store and `server.history` is `true` | the store is not the primary store, or `server.history` is `false` | `100` (local), absent (distributed) |
| `storage.postgres.host` | A DNS name of 1 to 253 bytes, or an IP address. | no | V | always | never | `"hune-pg-rw"` |
| `storage.postgres.port` | Integer, 1 to 65535. | no | V | always | never | `5432` |
| `storage.postgres.database` | Text of 1 to 63 bytes, no control character. | no | V | always | never | `"hune"` |
| `storage.postgres.user` | Text of 1 to 63 bytes, no control character. | no | V, E, F | always | never | `user_file = "/run/secrets/pg/username"` |
| `storage.postgres.password` | Text of 1 to 1024 bytes. | yes | E, F | always | never | `password_file = "/run/secrets/pg/password"` |
| `storage.postgres.sslmode` | `"verify-full"` or `"disable"`. `verify-full` checks the certificate and the name (12.14). | no | V | always | never | `"verify-full"` |
| `storage.postgres.tls.ca_file` | Absolute path of a PEM file (13.13). | no | V | `sslmode = "verify-full"` | `sslmode = "disable"` | `"/run/secrets/pg-ca/ca.crt"` |
| `storage.postgres.tls.server_name` | A DNS name of 1 to 253 bytes. The name that the certificate must hold. | no | V | `sslmode = "verify-full"` | `sslmode = "disable"` | `"hune-pg-rw"` |
| `storage.postgres.max_connections` | Integer, 2 to 64. The size of the connection pool. | no | V | always | never | `8` |
| `storage.postgres.connect_timeout` | Duration, 1s to 60s. | no | V | always | never | `"5s"` |
| `storage.postgres.statement_timeout` | Duration, 100ms to 60s. Also `idle_in_transaction_session_timeout` (section 5). | no | V | always | never | `"10s"` |
| `storage.postgres.poll_interval` | Duration, 1s to 5m. The period of the poll of the catalog (section 5). | no | V | always | never | `"5s"` |
| `storage.postgres.schema_lock_timeout` | Duration, 1s to 10m. The longest wait for the schema lock, and for each lock of the schema work, at start. No default. | no | V | always | never | `"60s"` |
| `storage.postgres.title` | Text of 1 to 128 bytes, no control character. The name of the root folder of the store in the page (C30, C34). | no | V | the store is not the primary store | the store is the primary store | `"Archive"` (shown in the reference document only) |
| `storage.postgres.primary` | Boolean. `true` makes this store the primary store. Exactly one store has it (C10). | no | V | never (the key is optional) | another store has `primary = true` | `true` (distributed), absent (local) |
| `storage.postgres.history_keep` | Integer, 1 to 10000. The versions kept for each dashboard and each alert (C31, 22.19). | no | V | the store is the primary store and `server.history` is `true` | the store is not the primary store, or `server.history` is `false` | `100` (distributed), absent (local) |
| `storage.postgres.owner.host` | A DNS name of 1 to 253 bytes, or an IP address. The primary server itself, never a pooler. | no | V | always | never | `"hune-pg-rw"` |
| `storage.postgres.owner.port` | Integer, 1 to 65535. | no | V | always | never | `5432` |
| `storage.postgres.owner.user` | Text of 1 to 63 bytes, no control character. The owner role, the role that owns the database. It can be the same role as `storage.postgres.user` (5.25, item 2). | no | V, E, F | always | never | `user_file = "/run/secrets/pg-owner/username"` |
| `storage.postgres.owner.password` | Text of 1 to 1024 bytes. The password of the owner role. | yes | E, F | always | never | `password_file = "/run/secrets/pg-owner/password"` |
| `storage.postgres.owner.statement_timeout` | Duration, 1s to 1h. The longest statement of the schema work. It is more than `storage.postgres.schema_lock_timeout` (C38). | no | V | always | never | `"120s"` |

The block `storage.postgres.owner` is necessary when the block `storage.postgres` exists. Without it, the start stops with the error `storage.postgres.owner: missing block`. Hune uses the owner role at start to create or upgrade the schema (section 5). The owner connection goes direct to the primary server, never through a pooler. The database name and the TLS settings of this connection are those of `storage.postgres`. With `sslmode = "verify-full"`, this connection requires channel binding, and the pool prefers it (5.23, item 6).

The key `storage.postgres.schema_lock_timeout` has no default. It is the longest wait for the schema lock and for each lock of the schema work. Give `60s`, and give the pod a startupProbe budget of 180 seconds. The owner role is not the role of `serve` (C37). The owner statement timeout is more than the lock timeout (C38): the wait for the schema lock is one statement.

The label of a volume matches `^[a-z0-9][a-z0-9-]{0,39}$`, and it is not `postgres` (C33). A file has 16 volumes at most. Each value of a store that is not a key of 13.2, rule 7 has no default.

### 13.11 Key table: access

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value |
|---|---|---|---|---|---|---|
| `access.mode` | `"open"` or `"authzen"` (11.2). | no | V | always | never | `"open"` (local), `"authzen"` (distributed) |
| `access.identity.header` | HTTP header name of 1 to 64 token characters (RFC 9110). Not `Authorization`, `Proxy-Authorization`, `Cookie`, `Host`, `Content-Type` or `Content-Length`, in any case. | no | V | `access.mode = "authzen"` | `access.mode = "open"` | `"X-Identity-Token"` |
| `access.identity.issuer` | Text of 1 to 1024 bytes, no control character. | no | V | `access.mode = "authzen"` | `access.mode = "open"` | `"https://edge.example"` |
| `access.identity.audience` | An id of P 4.1: 1 to 256 bytes of UTF-8, no control character. The service id (11.14). | no | V | `access.mode = "authzen"` | `access.mode = "open"` | `"dashboards"` |
| `access.identity.public_keys` | PEM or JWK Set with 1 to 16 keys (11.9). | no | V, E, F | `access.mode = "authzen"` | `access.mode = "open"` | `public_keys_file = "/run/secrets/edge/jwks.json"` |
| `access.identity.max_age` | Duration, 1s to 24h, whole seconds. | no | V | `access.mode = "authzen"` | `access.mode = "open"` | `"5m"` |
| `access.identity.clock_skew` | Duration, 0s to 5m, whole seconds. | no | V | `access.mode = "authzen"` | `access.mode = "open"` | `"1m"` |
| `access.pdp.url` | URL with the scheme `http` or `https`, a host, an optional port and an optional path. No user info, query or fragment. | no | V, E, F | `access.mode = "authzen"` | `access.mode = "open"` | `"https://pdp.example:4182"` |
| `access.pdp.token` | Text of 1 to 4096 bytes, no space and no control character. | yes | E, F | `access.mode = "authzen"` | `access.mode = "open"` | `token_file = "/run/secrets/pdp/token"` |
| `access.pdp.plain_http` | Boolean. Must agree with the scheme of `access.pdp.url`. | no | V | `access.mode = "authzen"` | `access.mode = "open"` | `false` |
| `access.pdp.ca_file` | Absolute path of a PEM file (13.13). | no | V | `access.pdp.plain_http = false` | `access.pdp.plain_http = true`, or `access.mode = "open"` | `"/run/secrets/pdp/ca.pem"` |
| `access.pdp.timeout` | Duration, 10ms to 60s. | no | V | `access.mode = "authzen"` | `access.mode = "open"` | `"500ms"` |
| `access.pdp.cache_ttl` | Duration, 0s to 1h. | no | V | `access.mode = "authzen"` | `access.mode = "open"` | `"30s"` |
| `access.pdp.max_connections` | Integer, 1 to 32. | no | V | `access.mode = "authzen"` | `access.mode = "open"` | `4` |

### 13.12 Key table: clickhouse

The block `clickhouse "<id>"` declares one ClickHouse server (section 8). The file has 0 to 64 such blocks, and 1 to 64 source blocks in all (13.12a, 13.14). The label
`<id>` matches `^[a-z0-9][a-z0-9-]{0,39}$`. It is unique, it is the source id of the documents, and it is the ProcurAuth
node `source:<id>` (11.15). In this table, `<id>` stands for the label.

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value |
|---|---|---|---|---|---|---|
| `clickhouse "<id>".label` | Text of 1 to 60 characters, no control character. The label in the page and in the action document. | no | V | always | never | `"Production"` |
| `clickhouse "<id>".url` | URL with the scheme `http` or `https`, a host and an optional port. No path, query, fragment or user info. The HTTP interface of ClickHouse. | no | V | always | never | `"https://clickhouse:8443"` |
| `clickhouse "<id>".auth` | `"password"`, `"client_certificate"` or `"user_only"`. The login method of the account (8.2). `password`: the user and the password in the headers of each request. `client_certificate`: the client certificate in the TLS handshake, and the user in the headers (8.3, 8.6). `user_only`: the user in the headers and no secret; the account has no password, and ClickHouse limits its login by the networks of the user (8.3, 8.12). | no | V | always | never | `"password"` |
| `clickhouse "<id>".user` | Text of 1 to 256 bytes, no control character. The ClickHouse user, with each value of `auth` (8.12). | no | V, E, F | always | never | `"hune"` |
| `clickhouse "<id>".password` | Text of 1 to 1024 bytes. | yes | E, F | `auth = "password"` | `auth` is not `"password"` | `password_file = "/run/secrets/clickhouse/password"` |
| `clickhouse "<id>".client_cert_file` | Absolute path of a PEM file: the client certificate first, then the certificates of its chain (13.13). | no | V | `auth = "client_certificate"` | `auth` is not `"client_certificate"` | `"/run/secrets/clickhouse-client/tls.crt"` |
| `clickhouse "<id>".client_key` | The private key of the client certificate: one PEM block `PRIVATE KEY` (PKCS #8), 65536 bytes at most (13.13). | yes | E, F | `auth = "client_certificate"` | `auth` is not `"client_certificate"` | `client_key_file = "/run/secrets/clickhouse-client/tls.key"` |
| `clickhouse "<id>".database` | A ClickHouse identifier: `^[A-Za-z_][A-Za-z0-9_]{0,63}$`. The default database of the queries. | no | V | always | never | `"analytics"` |
| `clickhouse "<id>".tls.ca_file` | Absolute path of a PEM file (13.13). | no | V | an `https` URL | an `http` URL | `"/run/secrets/clickhouse/ca.pem"` |
| `clickhouse "<id>".tls.server_name` | A DNS name of 1 to 253 bytes. The name that the certificate must hold. | no | V | an `https` URL | an `http` URL | `"clickhouse"` |
| `clickhouse "<id>".connect_timeout` | Duration, 100ms to 60s. | no | V | always | never | `"5s"` |
| `clickhouse "<id>".max_execution_time` | Duration, 1s to 1h, whole seconds (11.24, section 8). | no | V | always | never | `"1m"` |
| `clickhouse "<id>".max_result_rows` | Integer, 1 to 1000000000. | no | V | always | never | `100000` |
| `clickhouse "<id>".max_result_bytes` | Size, 1048576 to 1073741824. | no | V | always | never | `33554432` |
| `clickhouse "<id>".max_query_size` | Size, 262144 to 16777216. The largest expanded SQL, also sent as the setting `max_query_size` (section 7). | no | V | always | never | `1048576` |
| `clickhouse "<id>".max_concurrent` | Integer, 1 to 1024. The most queries at one time on this source. | no | V | always | never | `16` |
| `clickhouse "<id>".queue_wait` | Duration, 0s to 60s. The longest wait for a place (12.16). | no | V | always | never | `"5s"` |
| `clickhouse "<id>".max_concurrent_per_subject` | Integer, 1 to 1024, at most `max_concurrent`. The most queries at one time for one subject on this source. | no | V | `access.mode = "authzen"` | `access.mode = "open"` | `6` |
| `clickhouse "<id>".adhoc_columns` | List of 1 to 256 texts. Each item matches `^[A-Za-z_][A-Za-z0-9_]{0,63}$`, and no item is repeated. The columns that an ad hoc filter of this source can name (4.10c, 7.7a, 7.10a). The key is optional and has no default: absent, no ad hoc filter applies on this source. Read the exposure note of 12.9 before you list a column. | no | V | never (the key is optional) | never | `["service", "host", "env"]` |

The key `auth` has no default. A wrong default would hide the credential that the account needs. The key `auth` is
the local mode key of the block, as `type` of a `channel` block (C98). Thus a key of the other value stops the start
with the mode error of the engine (C46). The value `client_certificate` needs an `https` URL (C47), and the key of
`client_key` must match the first certificate of `client_cert_file` (C48).

The value `user_only` sends no secret, so it has no rule for the URL. A host that is not a loopback address gives the warning W37.

A block with a client certificate, in the order of the table:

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

The lines of `print-config` for the keys of the account of this block (13.20):

```text
clickhouse "prod".auth = "client_certificate"  # file
clickhouse "prod".user = "hune"  # file
clickhouse "prod".client_cert_file = "/run/secrets/clickhouse-client/tls.crt"  # file
clickhouse "prod".client_key = <hidden>  # file:/run/secrets/clickhouse-client/tls.key
```

8.12 gives the account in ClickHouse. The server certificate MUST hold the name of `tls.server_name` in
subjectAltName (8.6).

### 13.12a Key table: postgres

The block `postgres "<id>"` declares one PostgreSQL server for panel queries (section 8a). It is not the storage backend of 13.10. The file has 0 to 64 such blocks. The label `<id>` follows the rule of 13.12, and it is unique across the kinds of source (C15). In this table, `<id>` stands for the label.

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value |
|---|---|---|---|---|---|---|
| `postgres "<id>".label` | Text of 1 to 60 characters, no control character. The label in the page and in the action document. | no | V | always | never | `"Metrics"` |
| `postgres "<id>".host` | A DNS name of 1 to 253 bytes, or an IP address. No Unix socket path. The one host that Hune connects to (8a.4). | no | V | always | never | `"hune-pg-ro"` |
| `postgres "<id>".port` | Integer, 1 to 65535. | no | V | always | never | `5432` |
| `postgres "<id>".database` | Text of 1 to 63 bytes, no control character. The database of the connection. | no | V | always | never | `"analytics"` |
| `postgres "<id>".user` | Text of 1 to 63 bytes, no control character. The read-only role of 8a.13. | no | V, E, F | always | never | `user_file = "/run/secrets/postgres-metrics/username"` |
| `postgres "<id>".password` | Text of 1 to 1024 bytes. | yes | E, F | always | never | `password_file = "/run/secrets/postgres-metrics/password"` |
| `postgres "<id>".search_path` | Text of 1 to 256 bytes: 1 to 8 names separated by `,`, with no blank. A name matches `^[a-z_][a-z0-9_]{0,62}$` and does not start with `pg_temp`. Hune sends it as the session value (8a.4). | no | V | always | never | `"metrics"` |
| `postgres "<id>".sslmode` | `"verify-full"` or `"disable"`. `verify-full` checks the certificate and the name (12.14). | no | V | always | never | `"verify-full"` |
| `postgres "<id>".tls.ca_file` | Absolute path of a PEM file (13.13). | no | V | `sslmode = "verify-full"` | `sslmode = "disable"` | `"/run/secrets/postgres-metrics-ca/ca.crt"` |
| `postgres "<id>".tls.server_name` | A DNS name of 1 to 253 bytes. The name that the certificate must hold. | no | V | `sslmode = "verify-full"` | `sslmode = "disable"` | `"hune-pg-ro"` |
| `postgres "<id>".connect_timeout` | Duration, 100ms to 60s. The connection, TLS, login and setup check (8a.4). | no | V | always | never | `"5s"` |
| `postgres "<id>".max_execution_time` | Duration, 1s to 1h, whole seconds (11.24, section 8a). | no | V | always | never | `"1m"` |
| `postgres "<id>".max_result_rows` | Integer, 1 to 1000000000. | no | V | always | never | `100000` |
| `postgres "<id>".max_result_bytes` | Size, 1048576 to 1073741824. | no | V | always | never | `33554432` |
| `postgres "<id>".max_query_size` | Size, 262144 to 16777216. The largest expanded SQL (section 7). Hune checks it itself. | no | V | always | never | `1048576` |
| `postgres "<id>".max_concurrent` | Integer, 1 to 256. The most queries at one time on this source, and the size of its pool (8a.9). | no | V | always | never | `16` |
| `postgres "<id>".queue_wait` | Duration, 0s to 60s. The longest wait for a place (12.16). | no | V | always | never | `"5s"` |
| `postgres "<id>".max_concurrent_per_subject` | Integer, 1 to 256, at most `max_concurrent`. The most queries at one time for one subject on this source. | no | V | `access.mode = "authzen"` | `access.mode = "open"` | `6` |

Only the eight keys of 13.2, rule 7, have a default value. The reference values appear in `docs/configuration-reference.md` only. The reference files of 13.16 and 13.17 hold no `postgres` block, so `print-reference` writes none. The keys `user` and `password` name a read-only role (8a.13). Contradiction C20 stops a source that uses the role of the store on the same server.

An example block, with the keys in the order of the table:

```hcl
postgres "metrics" {
  label                      = "Metrics"
  host                       = "hune-pg-ro"
  port                       = 5432
  database                   = "analytics"
  user_file                  = "/run/secrets/postgres-metrics/username"
  password_file              = "/run/secrets/postgres-metrics/password"
  search_path                = "metrics"
  sslmode                    = "verify-full"
  connect_timeout            = "5s"
  max_execution_time         = "1m"
  max_result_rows            = 100000
  max_result_bytes           = 33554432
  max_query_size             = 1048576
  max_concurrent             = 16
  queue_wait                 = "5s"
  max_concurrent_per_subject = 6

  tls {
    ca_file     = "/run/secrets/postgres-metrics-ca/ca.crt"
    server_name = "hune-pg-ro"
  }
}
```

This block gives no warning. It needs `access.mode = "authzen"` for the key `max_concurrent_per_subject`.

### 13.12b Key table: mongodb

The block `mongodb "<id>"` declares one MongoDB deployment for panel queries (section 8b): a server, a replica set, `mongos` hosts or a load balancer. The file has 0 to 64 such blocks. The label `<id>` follows the rule of 13.12, and it is unique across the kinds of source (C15). In this table, `<id>` stands for the label. The key `uri` is the only key of the connection: it gives the hosts, TLS and the login (8b.4). No other key sets a host, a mechanism, a read concern or a write concern.

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value |
|---|---|---|---|---|---|---|
| `mongodb "<id>".label` | Text of 1 to 60 characters, no control character. The label in the page and in the action document. | no | V | always | never | `"Events"` |
| `mongodb "<id>".uri` | A MongoDB connection string of 1 to 4096 bytes, with no blank and no control character. The parser of the driver reads it at start, and the rules of 13.13 apply (8b.4). A value in the file holds no password and no option of a credential. | no | V, E, F | always | never | `uri_file = "/run/secrets/mongodb-events/uri"` |
| `mongodb "<id>".databases` | List of 1 to 8 texts. Each text matches `^[A-Za-z0-9_-]{1,63}$`, and is not `admin`, `local` or `config`. The databases that a query can read (7.33). | no | V | always | never | `["analytics"]` |
| `mongodb "<id>".collections` | List of 1 to 64 texts. Each text matches `^[A-Za-z0-9_][A-Za-z0-9_.-]{0,99}$` and does not start with `system.`. The collections that a query can name (7.33). | no | V | always | never | `["node_load", "node_events"]` |
| `mongodb "<id>".read_preference` | `"primary"`, `"primaryPreferred"`, `"secondary"`, `"secondaryPreferred"` or `"nearest"`. The read preference of each command (8b.5). The URI cannot set it (8b.4). | no | V | always | never | `"secondaryPreferred"` |
| `mongodb "<id>".connect_timeout` | Duration, 100ms to 60s. The connection, TLS, login and server selection (8b.4). The options `connectTimeoutMS` and `serverSelectionTimeoutMS` of the URI have this value or are absent (C49). | no | V | always | never | `"5s"` |
| `mongodb "<id>".max_execution_time` | Duration, 1s to 1h, whole seconds (11.24, section 8b). | no | V | always | never | `"1m"` |
| `mongodb "<id>".max_result_rows` | Integer, 1 to 1000000000. | no | V | always | never | `100000` |
| `mongodb "<id>".max_result_bytes` | Size, 1048576 to 1073741824. | no | V | always | never | `33554432` |
| `mongodb "<id>".max_query_size` | Size, 262144 to 8388608. The largest BSON size of the expanded command (7.35). Hune checks it itself. | no | V | always | never | `1048576` |
| `mongodb "<id>".max_concurrent` | Integer, 1 to 256. The most queries at one time on this source (8b.9). | no | V | always | never | `16` |
| `mongodb "<id>".queue_wait` | Duration, 0s to 60s. The longest wait for a place (12.16). | no | V | always | never | `"5s"` |
| `mongodb "<id>".max_concurrent_per_subject` | Integer, 1 to 256, at most `max_concurrent`. The most queries at one time for one subject on this source. | no | V | `access.mode = "authzen"` | `access.mode = "open"` | `6` |

Only the eight keys of 13.2, rule 7, have a default value. The keys `uri`, `read_preference` and `collections` have no default. The reference values appear in `docs/configuration-reference.md` only. The reference files of 13.16 and 13.17 hold no `mongodb` block, so `print-reference` writes none. The generated reference gets its rows for this block from the key table in the code, as for the other blocks.

An example block, with the keys in the order of the table:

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

The file `/run/secrets/mongodb-events/uri` holds one line with the password of the user:

```text
mongodb://hune_ro:<password>@hune-mongo-ro:27017/?authSource=admin&tls=true&tlsCAFile=/run/secrets/mongodb-events-ca/ca.crt
```

This block gives no warning. It needs `access.mode = "authzen"` for the key `max_concurrent_per_subject`. The certificate of the server MUST hold the name `hune-mongo-ro` in its subjectAltName (8b.4).

A second example has a client certificate and the login MONGODB-X509. The URI holds no password, so the file can hold it as a value. With `connect_timeout = "5s"`, the option `serverSelectionTimeoutMS=5000` passes the check C49:

```hcl
  uri = "mongodb://mongo-1.example.org:27017/analytics?authMechanism=MONGODB-X509&authSource=%24external&tls=true&tlsCAFile=/run/secrets/mongodb-events-ca/ca.crt&tlsCertificateKeyFile=/run/secrets/mongodb-events/client.pem&directConnection=true&serverSelectionTimeoutMS=5000"
```

When the certificate of the server has its name only in the Common Name, the name check fails (8b.4). The option `tlsInsecure=true` then lets the link start, with no check of the certificate. The block then gives the warning W16 at each start.

### 13.12c Key table: geomap

The block `geomap` gives the tile source of the panel type `geomap` (4.33g, 9.19i). The file has 0 or 1 such block, with no label. Without the block, the feature is off. The page contacts no tile host, and the map draws its markers on a plain background. The policy of 12.8 is then the value of its table, byte for byte. With the block, each key is necessary, and each key accepts the form V only.

The values are public: the session gives them to each page (6.10).

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value |
|---|---|---|---|---|---|---|
| `geomap.tile_url` | Text of 16 to 512 bytes of printable ASCII, with the grammar below. The template of the URL of a tile. | no | V | the block exists | never | `"https://tiles.example.org/osm/{z}/{x}/{y}.png"` |
| `geomap.attribution` | Text of 1 to 200 characters, with no control character, no bidirectional control, no zero-width character and no line or paragraph separator (the list of 7.37). The page shows it with textContent, with no link. | no | V | the block exists | never | `"Map tiles: example.org"` |
| `geomap.max_zoom` | Integer, 0 to 22. The highest zoom of the map. The lowest zoom is 0. | no | V | the block exists | never | `19` |

The grammar of `tile_url` (13.13):

1. The text starts with `https://`. Another scheme is refused.
2. The host is a DNS name in lower case with one dot or more, of 253 bytes at most. A label has 1 to 63 bytes of `a-z 0-9 -`, with no `-` at the start or at the end. A host whose last label has digits only is refused, so an IPv4 address is refused. An IPv6 address in brackets, user info (`@`) and a placeholder in the host are refused.
3. An optional port follows the host: `:` and a whole number from 1 to 65535, with no zero at the start.
4. The path starts with `/`. It holds `{z}`, `{x}` and `{y}` exactly once each. Its other characters are `A-Z a-z 0-9 . _ ~ -` and `/`. A `%`, another brace, an empty segment and a segment `.` or `..` are refused. Thus `{s}`, `{r}`, `{-y}` and a list of hosts are refused.
5. An optional query follows the path: `?` and 1 or more characters of `A-Z a-z 0-9 . _ ~ = & -`, with no placeholder. A fragment (`#`) is refused.

A key of a provider in the query is public: each viewer can read it in the session and in the requests of the tiles. Use a key that the provider limits to the origin of Hune, or your own tile server.

An example block:

```hcl
geomap {
  tile_url    = "https://tiles.example.org/osm/{z}/{x}/{y}.png"
  attribution = "Map tiles: example.org"
  max_zoom    = 19
}
```

This block gives the warning W9 (13.15). The policy of 12.8 gets the source `https://tiles.example.org/osm/` in `img-src` only. `print-config` and the start log show it on the line `geomap.img_src` (13.20, 13.22).

Privacy note. With the block, the browser of each viewer contacts the tile host. The host gets the address of the viewer, the `User-Agent`, the `Accept-Language`, the time and the rate of the requests. It also gets the origin of Hune and the coordinates of the tiles, which tell the area of the map. Hune sends no cookie, no `Referer`, no token and no value of the data.

An IP address is personal data: read the terms of the provider. Your own tile server removes the third party. To turn the feature off, remove the block and restart. 12.8b gives the complete note.

The reference files of 13.16 and 13.17 hold no block `geomap`, so `print-reference` writes none. The reference values appear in `docs/configuration-reference.md` only.

### 13.12d Key table: kafka

The block `kafka "<id>"` declares one Kafka cluster for panel queries (section 8c). The cluster is an Apache Kafka cluster or a Redpanda cluster: one kind serves both (8c.1). The file has 0 to 64 such blocks. The label `<id>` follows the rule of 13.12, and it is unique across the kinds of source (C15). In this table, `<id>` stands for the label. No key sets a client property, a JAAS text, a group id or a property file.

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value |
|---|---|---|---|---|---|---|
| `kafka "<id>".label` | Text of 1 to 60 characters, no control character. The label in the page and in the action document. | no | V | always | never | `"Events"` |
| `kafka "<id>".brokers` | List of 1 to 64 texts. Each text has 1 to 262 bytes, with no blank and no control character, and has the form `host:port`. The brokers of the cluster, all of them: Hune connects to no other host (8c.4). | no | V | always | never | `["kafka-0:9093", "kafka-1:9093", "kafka-2:9093"]` |
| `kafka "<id>".tls_mode` | `"verify-full"` or `"disable"`. `verify-full` checks the certificate and the host name (12.14). | no | V | always | never | `"verify-full"` |
| `kafka "<id>".tls.ca_file` | Absolute path of a PEM file (13.13). | no | V | `tls_mode = "verify-full"` | `tls_mode = "disable"` | `"/run/secrets/kafka-events-ca/ca.crt"` |
| `kafka "<id>".sasl_mechanism` | `"none"`, `"plain"`, `"scram-sha-256"` or `"scram-sha-512"`. The SASL mechanism of the login (8c.4). `none` sends no login. | no | V | always | never | `"scram-sha-512"` |
| `kafka "<id>".user` | Text of 1 to 255 bytes, no control character. The read-only user of 8c.14. | no | V, E, F | `sasl_mechanism` is not `"none"` | `sasl_mechanism = "none"` | `user_file = "/run/secrets/kafka-events/username"` |
| `kafka "<id>".password` | Text of 1 to 1024 bytes. | yes | E, F | `sasl_mechanism` is not `"none"` | `sasl_mechanism = "none"` | `password_file = "/run/secrets/kafka-events/password"` |
| `kafka "<id>".client_id` | Text that matches `^[A-Za-z0-9._-]{1,64}$`. The client id of each request (8c.12). | no | V | always | never | `"hune"` |
| `kafka "<id>".topics` | List of 1 to 256 texts. Each text matches `^[A-Za-z0-9._-]{1,249}$`, is not `.` or `..`, and does not start with `__`. The topics that a query can read (7.44). | no | V | always | never | `["orders", "refunds"]` |
| `kafka "<id>".groups` | List of 1 to 256 texts. Each text matches `^[A-Za-z0-9._:-]{1,249}$`. The consumer groups that a query `lag` can read (7.44). The key is optional and has no default: absent, no query `lag` runs on this source. | no | V | never (the key is optional) | never | `["billing", "audit"]` |
| `kafka "<id>".isolation` | `"read_committed"` or `"read_uncommitted"`. `read_committed` hides the records of aborted transactions and reads up to the last stable offset (8c.6). | no | V | always | never | `"read_committed"` |
| `kafka "<id>".connect_timeout` | Duration, 100ms to 60s. The connection, TLS, version check and login of one broker (8c.4). | no | V | always | never | `"5s"` |
| `kafka "<id>".max_execution_time` | Duration, 1s to 1h, whole seconds (11.24, section 8c). The deadline of one query. | no | V | always | never | `"1m"` |
| `kafka "<id>".max_result_rows` | Integer, 1 to 1000000000. | no | V | always | never | `100000` |
| `kafka "<id>".max_result_bytes` | Size, 1048576 to 1073741824. | no | V | always | never | `33554432` |
| `kafka "<id>".max_scan_offsets` | Integer, 1 to 100000000. The most offsets in the ranges of one query `messages` (7.41). | no | V | always | never | `1000000` |
| `kafka "<id>".max_fetch_bytes` | Size, 1048576 to 1073741824. The most bytes of fetch answers and of decompressed records for one query (8c.7). | no | V | always | never | `268435456` |
| `kafka "<id>".max_batch_bytes` | Size, 1048576 to 67108864, at most `max_fetch_bytes`. The largest record batch, compressed or decompressed, that Hune reads (8c.7). | no | V | always | never | `8388608` |
| `kafka "<id>".max_partitions` | Integer, 1 to 4096. The most partitions that one query reads (8c.7). | no | V | always | never | `256` |
| `kafka "<id>".max_concurrent` | Integer, 1 to 256. The most queries at one time on this source (8c.10). | no | V | always | never | `16` |
| `kafka "<id>".queue_wait` | Duration, 0s to 60s. The longest wait for a place (12.16). | no | V | always | never | `"5s"` |
| `kafka "<id>".max_concurrent_per_subject` | Integer, 1 to 256, at most `max_concurrent`. The most queries at one time for one subject on this source. | no | V | `access.mode = "authzen"` | `access.mode = "open"` | `6` |

Only the eight keys of 13.2, rule 7, have a default value. The keys `sasl_mechanism`, `isolation`, `client_id`, `topics` and `tls_mode` have no default. The reference values appear in `docs/configuration-reference.md` only. The reference files of 13.16 and 13.17 hold no `kafka` block, so `print-reference` writes none. The generated reference gets its rows for this block from the key table in the code, as for the other blocks.

An example block, with the keys in the order of the table:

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

This block gives no warning. It needs `access.mode = "authzen"` for the key `max_concurrent_per_subject`. The certificate of each broker MUST hold the host name of its item of `brokers` (8c.4).

### 13.12e Key table: mysql

The block `mysql "<id>"` declares one MySQL or MariaDB server for panel queries (section 8e). One kind serves both products (8e.1). The file has 0 to 64 such blocks. The label `<id>` follows the rule of 13.12, and it is unique across the kinds of source (C15). In this table, `<id>` stands for the label.

No key sets a connection string, an option file, a Unix socket, a character set, a time zone or a SQL mode. The session values are constants of Hune (8e.5).

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value |
|---|---|---|---|---|---|---|
| `mysql "<id>".label` | Text of 1 to 60 characters, no control character. The label in the page and in the action document. | no | V | always | never | `"Shop"` |
| `mysql "<id>".host` | A DNS name of 1 to 253 bytes, or an IP address. No Unix socket path. The one host that Hune connects to (8e.4). The certificate of the server MUST hold this name. | no | V | always | never | `"hune-mysql-ro"` |
| `mysql "<id>".port` | Integer, 1 to 65535. | no | V | always | never | `3306` |
| `mysql "<id>".database` | Text that matches `^[A-Za-z0-9_]{1,64}$`. The default database of the connection (8e.4). A query can name another database that the account can read. | no | V | always | never | `"shop"` |
| `mysql "<id>".user` | Text of 1 to 80 bytes, no control character. The read-only account of 8e.14. | no | V, E, F | always | never | `user_file = "/run/secrets/mysql-shop/username"` |
| `mysql "<id>".password` | Text of 1 to 1024 bytes. | yes | E, F | always | never | `password_file = "/run/secrets/mysql-shop/password"` |
| `mysql "<id>".auth_plugin` | `"caching_sha2_password"` or `"mysql_native_password"`. The only plugin of the login (8e.4). | no | V | always | never | `"caching_sha2_password"` |
| `mysql "<id>".tls_mode` | `"verify-full"` or `"disable"`. `verify-full` checks the certificate and the host name (12.14). | no | V | always | never | `"verify-full"` |
| `mysql "<id>".tls.ca_file` | Absolute path of a PEM file (13.13). | no | V | `tls_mode = "verify-full"` | `tls_mode = "disable"` | `"/run/secrets/mysql-shop-ca/ca.crt"` |
| `mysql "<id>".connect_timeout` | Duration, 100ms to 60s. The connection, TLS, login and session of 8e.4 and 8e.5. | no | V | always | never | `"5s"` |
| `mysql "<id>".max_execution_time` | Duration, 1s to 1h, whole seconds (11.24, section 8e). The time limit of the session and the base of the deadline (8e.8). | no | V | always | never | `"1m"` |
| `mysql "<id>".max_result_rows` | Integer, 1 to 1000000000. | no | V | always | never | `100000` |
| `mysql "<id>".max_result_bytes` | Size, 1048576 to 1073741824. | no | V | always | never | `33554432` |
| `mysql "<id>".max_query_size` | Size, 262144 to 16777216. The largest expanded SQL (section 7). Hune checks it itself. | no | V | always | never | `1048576` |
| `mysql "<id>".max_concurrent` | Integer, 1 to 256. The most queries at one time on this source, and the size of its pool (8e.10). | no | V | always | never | `16` |
| `mysql "<id>".queue_wait` | Duration, 0s to 60s. The longest wait for a place (12.16). | no | V | always | never | `"5s"` |
| `mysql "<id>".max_concurrent_per_subject` | Integer, 1 to 256, at most `max_concurrent`. The most queries at one time for one subject on this source. | no | V | `access.mode = "authzen"` | `access.mode = "open"` | `6` |

Only the eight keys of 13.2, rule 7, have a default value. The keys `auth_plugin`, `tls_mode` and `database` have no default. The reference values appear in `docs/configuration-reference.md` only. The reference files of 13.16 and 13.17 hold no `mysql` block, so `print-reference` writes none. The generated reference gets its rows for this block from the key table in the code, as for the other blocks.

An example block, with the keys in the order of the table:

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

This block gives no warning. It needs `access.mode = "authzen"` for the key `max_concurrent_per_subject`. The certificate of the server MUST hold the name `hune-mysql-ro` (8e.4).

### 13.12p Key table: prometheus

The block `prometheus "<id>"` declares one server of the Prometheus HTTP API for panel queries (section 8d). The server is Prometheus or a server that copies its API: one kind serves them (8d.1). The file has 0 to 64 such blocks. The label `<id>` follows the rule of 13.12, and it is unique across the kinds of source (C15). In this table, `<id>` stands for the label.

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value |
|---|---|---|---|---|---|---|
| `prometheus "<id>".label` | Text of 1 to 60 characters, no control character. The label in the page and in the action document. | no | V | always | never | `"Metrics"` |
| `prometheus "<id>".url` | URL with the scheme `http` or `https`, a host, an optional port and an optional path prefix (13.13). No query, fragment or user info. | no | V | always | never | `"https://prometheus:9090"` |
| `prometheus "<id>".tls.ca_file` | Absolute path of a PEM file (13.13). | no | V | an `https` URL | an `http` URL | `"/run/secrets/prometheus-ca/ca.crt"` |
| `prometheus "<id>".tls.server_name` | A DNS name of 1 to 253 bytes. The name that the certificate must hold. | no | V | an `https` URL | an `http` URL | `"prometheus"` |
| `prometheus "<id>".auth` | `"none"`, `"basic"` or `"bearer"`. The credential of each request (8d.4). `none` sends no credential. | no | V | always | never | `"basic"` |
| `prometheus "<id>".user` | Text of 1 to 255 bytes, no control character and no `:`. The user of `basic`. | no | V, E, F | `auth = "basic"` | `auth` is not `"basic"` | `user_file = "/run/secrets/prometheus/username"` |
| `prometheus "<id>".password` | Text of 1 to 1024 bytes. The password of `basic`. | yes | E, F | `auth = "basic"` | `auth` is not `"basic"` | `password_file = "/run/secrets/prometheus/password"` |
| `prometheus "<id>".token` | Text of 1 to 4096 bytes of the characters of RFC 6750 (13.13). The token of `bearer`. | yes | E, F | `auth = "bearer"` | `auth` is not `"bearer"` | `token_file = "/run/secrets/prometheus/token"` |
| `prometheus "<id>".header_name` | A header name of 1 to 64 bytes (13.13). One more header of each request, for example a tenant header. The key is optional and has no default: absent, Hune sends no such header. | no | V | `header_value` exists | never | `"X-Scope-OrgID"` |
| `prometheus "<id>".header_value` | Text of 1 to 1024 bytes of visible ASCII characters and spaces, with no space at either end. The value of the header. | yes | E, F | `header_name` exists | never | `header_value_file = "/run/secrets/prometheus/tenant"` |
| `prometheus "<id>".scrape_interval` | Duration, 1s to 1h. The scrape interval of the server. It is the floor of the interval and the base of `$__rate_interval` (7.51, 7.54). | no | V | always | never | `"15s"` |
| `prometheus "<id>".flags_check` | `"required"` or `"none"`. `required`: the probe reads the start flags and refuses a write route (8d.11, P2). `none`: the server shows no flags, and the start gives W13. | no | V | always | never | `"required"` |
| `prometheus "<id>".connect_timeout` | Duration, 100ms to 60s. The connection and TLS. | no | V | always | never | `"5s"` |
| `prometheus "<id>".max_execution_time` | Duration, 1s to 1h, whole seconds (11.24, section 8d). The member `timeout` of each query. | no | V | always | never | `"1m"` |
| `prometheus "<id>".max_result_rows` | Integer, 1 to 1000000000. The most samples of a range query, series of an instant query, or names of a variable query. | no | V | always | never | `100000` |
| `prometheus "<id>".max_result_bytes` | Size, 1048576 to 1073741824. The most bytes of an answer, of the decoded answer and of a frame (8d.6). | no | V | always | never | `33554432` |
| `prometheus "<id>".max_series` | Integer, 1 to 100000. The most series of an answer (8d.6). | no | V | always | never | `2000` |
| `prometheus "<id>".max_query_size` | Size, 1024 to 65536. The largest final PromQL text (7.55). | no | V | always | never | `16384` |
| `prometheus "<id>".max_concurrent` | Integer, 1 to 256. The most queries at one time on this source (8d.9). | no | V | always | never | `16` |
| `prometheus "<id>".queue_wait` | Duration, 0s to 60s. The longest wait for a place (12.16). | no | V | always | never | `"5s"` |
| `prometheus "<id>".max_concurrent_per_subject` | Integer, 1 to 256, at most `max_concurrent`. The most queries at one time for one subject on this source. | no | V | `access.mode = "authzen"` | `access.mode = "open"` | `6` |

Only the eight keys of 13.2, rule 7, have a default value. The keys `auth`, `scrape_interval` and `flags_check` have no default. A wrong default would hide a credential, change the rate of each panel, or skip a check of the server. The reference values appear in `docs/configuration-reference.md` only. The reference files of 13.16 and 13.17 hold no `prometheus` block, so `print-reference` writes none.

The key `max_query_size` has the upper bound 64 KiB. The server of Prometheus 3.16.0 needs a time that grows with the square of the length of some texts. During that work, it stops neither at `timeout` nor at a close of the connection (8d.14). A text of 80 KB took 23 s of CPU, and a text of 600 KB took more than 4 minutes.

An example block, with the keys in the order of the table:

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

This block gives no warning. It needs `access.mode = "authzen"` for the key `max_concurrent_per_subject`. A Grafana Mimir block adds the prefix and the tenant header:

```hcl
  url               = "https://mimir:8080/prometheus"
  header_name       = "X-Scope-OrgID"
  header_value_file = "/run/secrets/mimir/tenant"
  flags_check       = "none"
```

### 13.12r Key table: redis

The block `redis "<id>"` declares one standalone server of Redis, KeyDB or Valkey for panel queries (section 8f). One kind serves the three products (8f.1). The file has 0 to 64 such blocks. The label `<id>` follows the rule of 13.12, and it is unique across the kinds of source (C15). In this table, `<id>` stands for the label. No key sets a URL, a database number, a client name or a cluster.

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value |
|---|---|---|---|---|---|---|
| `redis "<id>".label` | Text of 1 to 60 characters, no control character. The label in the page and in the action document. | no | V | always | never | `"Cache"` |
| `redis "<id>".host` | A DNS name of 1 to 253 bytes, or an IP address. No Unix socket path. The one host that Hune connects to (8f.4). | no | V | always | never | `"keydb"` |
| `redis "<id>".port` | Integer, 1 to 65535. | no | V | always | never | `6379` |
| `redis "<id>".tls_mode` | `"verify-full"` or `"disable"`. `verify-full` checks the certificate and the host name (12.14). | no | V | always | never | `"verify-full"` |
| `redis "<id>".tls.ca_file` | Absolute path of a PEM file (13.13). | no | V | `tls_mode = "verify-full"` | `tls_mode = "disable"` | `"/run/secrets/redis-cache-ca/ca.crt"` |
| `redis "<id>".user` | Text of 1 to 128 bytes of printable ASCII with no blank, and not `default`. The ACL user of 8f.14. | no | V, E, F | always | never | `user_file = "/run/secrets/redis-cache/username"` |
| `redis "<id>".password` | Text of 1 to 1024 bytes. | yes | E, F | always | never | `password_file = "/run/secrets/redis-cache/password"` |
| `redis "<id>".account_check` | `"acl"` or `"none"`. `acl`: the probe reads the rules of the account with ACL GETUSER and refuses an account that can do more than read (8f.13). `none`: the probe does not read the rules (W18). | no | V | always | never | `"acl"` |
| `redis "<id>".keys` | List of 1 to 256 key patterns of 7.83. A pattern has a prefix of 1 byte or more. The keys that a query can read. | no | V | always | never | `["rpc:ban:*", "hb:*"]` |
| `redis "<id>".redact` | List of 0 to 256 key patterns of 7.83. The keys whose values Hune never reads. The key has no default: `[]` redacts no value. | no | V | always | never | `["rpc:token:*"]` |
| `redis "<id>".connect_timeout` | Duration, 100ms to 60s. The connection, TLS and the login (8f.4). | no | V | always | never | `"5s"` |
| `redis "<id>".max_execution_time` | Duration, 1s to 1h, whole seconds (11.24, section 8f). The deadline of one query. | no | V | always | never | `"30s"` |
| `redis "<id>".max_result_rows` | Integer, 1 to 1000000000. | no | V | always | never | `10000` |
| `redis "<id>".max_result_bytes` | Size, 1048576 to 1073741824. | no | V | always | never | `16777216` |
| `redis "<id>".max_value_bytes` | Size, 1024 to 67108864, at most `max_result_bytes`. The largest value, field, item or member that Hune reads (8f.7). | no | V | always | never | `1048576` |
| `redis "<id>".max_scan_steps` | Integer, 1 to 1000000. The most calls of SCAN, HSCAN or SSCAN in one query (7.85). | no | V | always | never | `10000` |
| `redis "<id>".scan_count` | Integer, 10 to 1000. The value of `COUNT` of each call of SCAN, HSCAN or SSCAN (8f.5). A higher value blocks the other clients of the server for a longer time (8f.7). | no | V | always | never | `100` |
| `redis "<id>".max_concurrent` | Integer, 1 to 256. The most queries at one time on this source (8f.10). | no | V | always | never | `4` |
| `redis "<id>".queue_wait` | Duration, 0s to 60s. The longest wait for a place (12.16). | no | V | always | never | `"5s"` |
| `redis "<id>".max_concurrent_per_subject` | Integer, 1 to 256, at most `max_concurrent`. The most queries at one time for one subject on this source. | no | V | `access.mode = "authzen"` | `access.mode = "open"` | `2` |

Only the eight keys of 13.2, rule 7, have a default value. The keys `account_check`, `keys`, `redact` and `tls_mode` have no default. The reference values appear in `docs/configuration-reference.md` only. The reference files of 13.16 and 13.17 hold no `redis` block, so `print-reference` writes none. The generated reference gets its rows for this block from the key table in the code, as for the other blocks.

An example block, with the keys in the order of the table:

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

This block gives no warning. It needs `access.mode = "authzen"` for the key `max_concurrent_per_subject`. The certificate of the server MUST hold the name `keydb` (8f.4). A pattern of `redact` can be outside `keys` or inside a pattern of `keys`.

### 13.13 Checks of values after the key table

`hclconf` checks the type, the range and the form of each key. Hune then checks these values:

| Value | Check |
|---|---|
| A CA file (`access.pdp.ca_file`, `storage.postgres.tls.ca_file`, `clickhouse "<id>".tls.ca_file`, `postgres "<id>".tls.ca_file`, the file of the option `tlsCAFile` of `mongodb "<id>".uri`, `kafka "<id>".tls.ca_file`, `prometheus "<id>".tls.ca_file`, `mysql "<id>".tls.ca_file`, `redis "<id>".tls.ca_file`, `telemetry.ca_file`) | A regular file of 1 MiB at most, with 1 to 64 PEM blocks `CERTIFICATE`. Each block parses as an X.509 certificate. Other text outside the blocks stops the start. |
| `access.identity.public_keys` | The rules of 11.9. |
| `clickhouse "<id>".client_cert_file` | The check of a CA file of this table: a regular file of 1 MiB at most, with 1 to 64 PEM blocks `CERTIFICATE` and no other text. The first block is the certificate of Hune. The error is `the certificate file <path> is not valid: <detail>`. |
| The effective `clickhouse "<id>".client_key` | Exactly one PEM block `PRIVATE KEY` (PKCS #8), and no other text outside it. The key is an ECDSA key on P-256 or P-384, an Ed25519 key or an RSA key of 2048 to 4096 bits. Another block gives `expected one PEM block "PRIVATE KEY" (PKCS #8), found the block "<label>" (value hidden)`, for example the label `RSA PRIVATE KEY`, `EC PRIVATE KEY` or `ENCRYPTED PRIVATE KEY`. Convert a key in the form PKCS #1 or SEC1 with `openssl pkcs8 -topk8 -nocrypt`. Hune reads no passphrase, so the key is not encrypted. Another type gives `expected an ECDSA P-256 or P-384 key, an Ed25519 key or an RSA key of 2048 to 4096 bits, found another key (value hidden)`. No message shows a byte of the key. |
| `access.identity.audience` | 1 to 256 bytes of UTF-8, no control character. |
| The label of a `clickhouse`, `postgres`, `mongodb`, `kafka`, `prometheus`, `mysql` or `redis` block | `^[a-z0-9][a-z0-9-]{0,39}$`. |
| `postgres "<id>".search_path` | 1 to 8 names, each one matches `^[a-z_][a-z0-9_]{0,62}$`, none starts with `pg_temp`, and no name is repeated. The names are separated by `,` with no blank. |
| `postgres "<id>".host` | A DNS name or an IP address. A text that starts with `/` is refused, so no key can name a Unix socket. |
| `mysql "<id>".database` | `^[A-Za-z0-9_]{1,64}$`. A bad text gives `expected a text that matches ^[A-Za-z0-9_]{1,64}$, found "x"`. |
| `mysql "<id>".host` | A DNS name or an IP address. A text that starts with `/`, or that holds `://`, `@`, `?` or a blank, is refused, so no key can name a Unix socket or a connection string. |
| `mongodb "<id>".uri` | These checks run in this order, and the first failure stops them. (1) A value in the file holds no secret: no password after a `:` in the user information, and no option `tlsCertificateKeyFilePassword`, `proxyPassword` or `authMechanismProperties`. The error is ``expected a URI with no secret in clear text; give it with `uri_file` or `uri_env`, found a password in the user information (value hidden)``, with the name of the option for an option. Each read mode of 13.18 runs this check, as for a secret in clear text. (2) The scheme is not `mongodb+srv` (8b.4). (3) The text has no `@` after its first `?`. The error is ``expected a URI with no `@` after the first `?`, found "<URI>": the driver ends the user information at the first `?`; write %3F for a `?` and %40 for an `@` (8b.4)``. (4) The parser of the driver accepts the URI. The error is ``expected a MongoDB connection string that the driver accepts, found "<URI>": <message of the driver>``. (5) No option of the refused list of 8b.4. The error is ``expected a URI with no option `appName`, found "<URI>": Hune sets the name of the application (8b.11)``. (6) The mechanism is not MONGODB-OIDC or MONGODB-CR. (7) A login: a user name, or `authMechanism=MONGODB-X509`. (8) The paths of `tlsCAFile` and `tlsCertificateKeyFile`, and the path of a Unix socket, are absolute. (9) MONGODB-X509 has `tlsCertificateKeyFile` and no user name. Each `<URI>` of a message has its secret parts hidden (13.20). |
| The file of the option `tlsCertificateKeyFile` of `mongodb "<id>".uri` | A regular file of 1 MiB at most. It holds 1 to 64 PEM blocks `CERTIFICATE` and exactly one PEM block of a private key with no password: `PRIVATE KEY`, `RSA PRIVATE KEY` or `EC PRIVATE KEY`. Other text outside the blocks stops the start. Each certificate parses as an X.509 certificate, and `rustls` accepts the certificates and the key as a client identity. A block `ENCRYPTED PRIVATE KEY` gives ``the key file <path> is not valid: a PEM block that is not a certificate or a private key with no password at line <n>``. |
| `mongodb "<id>".databases`, `collections` | A list holds no duplicate item. A comparison of names is exact and case-sensitive. |
| Each item of `kafka "<id>".brokers` | `host:port`. The host is a DNS name or an IP address, with an IPv6 address in brackets, and the port is from 1 to 65535 with no leading zero. A text that starts with `/`, or that holds `://`, `@`, `?` or a blank, is refused. |
| `kafka "<id>".brokers`, `topics`, `groups` | A list holds no duplicate item. Two items of `brokers` are equal when their hosts are equal without regard to case and their ports are equal. A topic and a group compare exactly and case-sensitively. |
| Each item of `kafka "<id>".topics` | `^[A-Za-z0-9._-]{1,249}$`, not `.` and not `..`. An item that starts with `__` is refused: it names an internal topic, for example `__consumer_offsets`. The error is `expected a topic that does not start with "__", found "__consumer_offsets"`. The item `.` or `..` gives `expected a topic that is not "." or "..", found "."`. |
| `prometheus "<id>".url` | The rules of a URL of 13.13, with an optional path prefix. The prefix is 1 to 8 segments, each `/` and 1 to 64 bytes of `[A-Za-z0-9._~-]`, and not `.` or `..`. The URL has no `/` at its end. Example: `https://mimir:8080/prometheus`. The error is `expected a path prefix of 1 to 8 segments of [A-Za-z0-9._~-], found "/a//b"`. |
| `prometheus "<id>".header_name` | A token of RFC 9110: 1 to 64 bytes of ``[A-Za-z0-9!#$%&'*+.^_`\|~-]``. The name is not a name that Hune sets or that the transport owns, with no regard to case: `Host`, `Authorization`, `Proxy-Authorization`, `Content-Type`, `Content-Length`, `Transfer-Encoding`, `TE`, `Trailer`, `Connection`, `Keep-Alive`, `Upgrade`, `Expect`, `Accept`, `Accept-Encoding`, `User-Agent`, `Cookie` and `Forwarded`, and each name that starts with `Proxy-` or `X-Forwarded-`. The error is `expected a header name that Hune does not set, found "Authorization"`. |
| `prometheus "<id>".token` | 1 to 4096 bytes of the characters of the token of RFC 6750: `[A-Za-z0-9._~+/-]`, then 0 or more `=`. |
| `redis "<id>".host` | A DNS name or an IP address, with no brackets for an IPv6 address. A text that starts with `/`, or that holds `://`, `@`, `?` or a blank, is refused. A text with `:` is refused, except an IPv6 address. Thus no key can name a Unix socket, a URL or a port. |
| Each item of `redis "<id>".keys` and `redis "<id>".redact` | A key pattern of 7.83. A bad item gives `expected a key pattern of 1 to 512 printable ASCII bytes with at most one final "*", found "x"`. An item of `keys` with no byte before its `*` gives `expected a key pattern with a prefix of 1 byte or more, found "*"`. An item that is empty, longer than 512 bytes, or not printable ASCII gets the message of stage 1 for the type of the key. |
| `redis "<id>".keys`, `redact` | A list holds no item twice. The comparison is exact and case-sensitive. A repeated item gives `expected a list with no repeated item, found "x" more than once`. |
| `redis "<id>".user` | The effective value, also from `user_env` or `user_file`, has 1 to 128 bytes from `!` to `~` and is not `default`. The value `default` gives `expected an ACL user other than "default", found "default"`. Each client that sends no login is this user (8f.14). Another byte gives `expected an ACL user of 1 to 128 bytes from "!" to "~", found "x"`. |
| `clickhouse "<id>".adhoc_columns` | Each item matches `^[A-Za-z_][A-Za-z0-9_]{0,63}$`: a plain column name, with no dot and no map access. No item is repeated, and the comparison is exact and case-sensitive. A bad item gives `expected an item that matches ^[A-Za-z_][A-Za-z0-9_]{0,63}$, found "x"`. A repeated item gives `expected a list with no repeated item, found "x" more than once`. |
| A build without the cargo feature `mongo-driver` | Stage 2 refuses each `mongodb` block with the error `mongodb "<id>": this build has no MongoDB driver`. The error has the line of the block. The modes of the store commands and of `import-grafana` do not make this check (13.18). |
| A URL | `url`, `access.pdp.url` and `telemetry.otlp_endpoint` parse as absolute URLs in canonical form, with the parts that their row permits. |
| A whole number of seconds | `access.identity.max_age`, `access.identity.clock_skew` and `max_execution_time` of each source block (13.4). |
| The PEP configuration and the action document | In the mode `authzen`, Hune builds the `PepConfig` of 11.10 and calls `PepConfig::check`. It builds the action document of 11.18 with `ActionDocumentBuilder::build`. Neither call uses the network. |
| `geomap.tile_url` | The grammar of 13.12c. The error has the form `expected <rule> (<reason>), found <value>`. The reason names the first fault, for example `the host is an IP address`. Stage 2 parses the text one time, and the policy of 12.8 and the session use the parts. |
| `geomap.attribution` | 1 to 200 characters, and none of the characters of the list of 7.37, item 9. |
| `alerting.ca_file` | The check of a CA file of 13.13: a regular file of 1 MiB at most, with 1 to 64 PEM blocks `CERTIFICATE`. |
| `alerting.public_url` | An absolute URL in canonical form: the scheme `https` or `http` in lower case, a host (a DNS name or an IP address), an optional port, and a path of 0 to 8 segments. A segment is `/` and 1 to 64 characters of `A-Z a-z 0-9 . _ ~ -`, not `.` or `..`. No `/` at the end, no query, no fragment and no user info. The error is `expected an absolute URL with the scheme https or http, a host, an optional port and a path with no "/" at its end, found "<value>"`. |
| The label of a `channel` block | `^[a-z0-9][a-z0-9-]{0,39}$`. The error is `expected a label that matches ^[a-z0-9][a-z0-9-]{0,39}$, found "<value>"`. |
| The URLs of a channel: `base_url`, `url` and the effective `webhook_url` | An absolute URL in canonical form, with the scheme of its row and the parts that its row permits. The scheme is `https`, or `https` or `http` for `base_url` of the type `portal` and `url` of the type `webhook` (C104 checks it against `plain_http`). The host is a DNS name or an IP address. The error of a secret URL shows `(value hidden)` (13.14). The error of a `url` that Hune reads from `url_env` or `url_file` shows `(value hidden)` and the source, for example `found (value hidden) from env:HOOK_URL`. |
| `channel "<name>".chat_id` | The two patterns of its row. |
| The effective `channel "<name>".api_key` | Starts with `api_`, the prefix of the keys of the senders of the Inbox. |
| `channel "<name>".header_name` | A token of RFC 9110: 1 to 64 bytes of ``[A-Za-z0-9!#$%&'*+.^_`\|~-]``. It is not a name of the list of `prometheus "<id>".header_name` (13.13), except `Authorization`, and not `Idempotency-Key`, with no regard to case. The error is `expected a header name that Hune does not set, found "Host"`. Section 28 uses this one list. |
| The effective `channel "<name>".header_value` | 1 to 4096 bytes of visible ASCII characters and spaces, with no space at either end. |
| `channel "<name>".smtp_host` | A DNS name: labels of 1 to 63 characters of `a-z`, `A-Z`, `0-9` and `-`, with no `-` at either end, and a last label that is not all digits. An IP address gives `expected a DNS name, not an IP address, found "<value>"`. |
| An address of `from` and of `to` | One `@`, and 3 to 254 bytes of printable ASCII with no space and none of `< > , ; : " \ ( ) [ ]`. The part before `@` is not empty. The part after `@` is a DNS name of the rule of `smtp_host`. No display name. |
| `channel "<name>".to` | A list holds no item twice. The comparison is exact. The error is `expected a list with no repeated item, found "<value>" more than once`. |

Stage 2 gives these messages for a list of a `mongodb`, a `kafka` or a `redis` block. A bad item gives `expected an item that matches <rule>, found "x"`. A repeated item gives `expected a list with no repeated item, found "x" more than once`.

The values that come from E and F get the same checks after Hune reads them. These checks are stage 2 of 13.19, so
`check-config`, `print-config` and `serve` find the same errors.

### 13.14 Errors and contradiction checks

Each error is one line in this form:

```text
<key path>: <message> (line <n>)
```

The key path has the form of `print-config`, for example `clickhouse "prod".max_result_rows`. The part `(line <n>)` is
absent when the error has no line, for example an error of the whole file. A contradiction gives the paths of its keys,
with a comma between them. The message never holds the value of a secret: it shows `(value hidden)`.

The errors of the engine:

| Error | Message |
|---|---|
| The file is not valid HCL | `the configuration file is not valid HCL at line <l>, column <c>: <detail>` |
| The file is too large | `the configuration file has <n> bytes; the maximum is 1048576 bytes` |
| Unknown attribute or block | `unknown attribute`, `unknown block` |
| Duplicate attribute, block or label | `duplicate attribute; the first one is at line <n>`, `duplicate block; the first one is at line <n>`, `duplicate label; the first block with this label is at line <n>` |
| Necessary attribute absent | `missing attribute; expected <type and range>` |
| Necessary key with forms absent | ``missing attribute; give `<name>`, `<name>_env` or `<name>_file` (<type and range>)`` |
| Necessary secret absent | ``missing secret; give `<name>_env` or `<name>_file` `` |
| Necessary block absent | `missing block` |
| Count of labelled blocks | ``expected 0 to 64 blocks `<kind> "<label>"`, found <n>`` |
| Wrong type or out of range | `expected <type and range>, found <value>` |
| Not a literal | `expected <type>, found <what>: <text>; write a literal value` |
| Two forms | ``the file gives `<form 1>` at line <n> and `<form 2>`; give exactly one form`` |
| Secret in clear text | ``a secret accepts only `<name>_env` or `<name>_file`, but the file gives it in clear text (value hidden)`` |
| Indirection on a key that refuses it | ``<name>` accepts only a value in the file, not `_env` or `_file` `` |
| Variable absent or bad | `the environment variable <VAR> is not set`, `the value of the environment variable <VAR> is empty` |
| File of `_file` | `cannot read the file <path>: <reason>`, `the file <path> is empty` |
| Key or block forbidden by the mode | ``not permitted when `<mode key>` is <value>; the key is only for `<mode key>` = <values>`` |
| Block absent for the mode | ``missing block; expected when `<mode key>` is <value>`` |

The contradiction checks of Hune. In the message, `` `key` (value) `` stands for each key with the value of the file.

| # | Keys | Rule | Message |
|---|---|---|---|
| C1 | `access.mode`, `access.identity`, `access.pdp` | The two blocks exist only in the mode `authzen`. | The mode errors of the engine (two last rows of the table above). |
| C2 | `storage.volume`, `storage.postgres` | The file has at least one store. This check is in stage 3 of 13.19. | ``storage.volume, storage.postgres: the file has no store; give at least one block `storage.volume "<id>"` or the block `storage.postgres` `` |
| C3 | `telemetry.enabled` and its three other keys | The keys exist only with `enabled = true`. | The mode errors of the engine. |
| C4 | `storage.postgres.sslmode`, `storage.postgres.tls` | The block exists only with `verify-full`. | The mode errors of the engine. |
| C5 | `access.pdp.plain_http`, `access.pdp.url` | `false` needs an `https` URL, and `true` needs an `http` URL. | ``access.pdp.plain_http, access.pdp.url: `access.pdp.plain_http` (false) needs the scheme https, but `access.pdp.url` has the scheme "http"``; and ``access.pdp.plain_http, access.pdp.url: `access.pdp.plain_http` (true) needs the scheme http, but `access.pdp.url` has the scheme "https"`` |
| C6 | `access.pdp.plain_http`, `access.pdp.ca_file` | `ca_file` exists only with `plain_http = false`. | The mode errors of the engine, with the mode key `access.pdp.plain_http`. |
| C7 | `clickhouse "<id>".url`, `clickhouse "<id>".tls` | An `https` URL needs the block `tls`, and an `http` URL forbids it. | ``clickhouse "prod".url, clickhouse "prod".tls: `clickhouse "prod".url` ("https://clickhouse:8443") needs the block tls`` |
| C8 | `telemetry.otlp_endpoint`, `telemetry.ca_file` | An `https` endpoint needs `ca_file`, and an `http` endpoint forbids it. | ``telemetry.otlp_endpoint, telemetry.ca_file: `telemetry.otlp_endpoint` ("http://otel-collector:4318") has the scheme http and forbids `telemetry.ca_file` ("/run/ca.pem")`` |
| C9 | `server.listen`, `server.ops_listen` | The two addresses have different ports, or two different hosts that are not wildcards. | ``server.listen, server.ops_listen: `server.listen` ("0.0.0.0:8080") and `server.ops_listen` ("127.0.0.1:8080") use the same port on overlapping hosts`` |
| C10 | `storage.read_only`, `storage.volume "<id>".primary`, `storage.postgres.primary` | Exactly one store has `primary = true`, or `storage.read_only` is `true` and no store has it. The value `false` of `storage.read_only` is not valid, and the key with a primary store is a contradiction. With neither, the error names `storage` and lists the store blocks: one block gives `give `primary = true` to <block>`, and two or more give `exactly one of <block>, <block> and <block>`. With two or more, the error names the first store and each later store. | ``storage: the file has no primary store; give `primary = true` to exactly one of `storage.volume "lab"` and `storage.volume "main"`, or give `storage.read_only = true` `` and ``storage.volume "lab".primary, storage.volume "main".primary: `storage.volume "lab".primary` (true) and `storage.volume "main".primary` (true): exactly one store has `primary = true` `` |
| C11 | `server.max_result_memory_bytes`, `clickhouse "<id>".max_result_bytes` | The budget is at least 2 times the `max_result_bytes` of each source. | ``server.max_result_memory_bytes, clickhouse "prod".max_result_bytes: `server.max_result_memory_bytes` (33554432) is less than 2 x `clickhouse "prod".max_result_bytes` (33554432)`` |
| C12 | `clickhouse "<id>".max_concurrent_per_subject`, `clickhouse "<id>".max_concurrent` | The value for each subject is at most `max_concurrent`. | ``clickhouse "prod".max_concurrent_per_subject, clickhouse "prod".max_concurrent: `clickhouse "prod".max_concurrent_per_subject` (20) is more than `clickhouse "prod".max_concurrent` (16)`` |
| C13 | `access.mode`, `clickhouse "<id>".max_concurrent_per_subject` | The key exists only in the mode `authzen`. | The mode errors of the engine. |
| C14 | `clickhouse`, `postgres`, `mongodb`, `kafka`, `prometheus`, `mysql`, `redis` | The file has 1 to 64 source blocks in all, of the kinds of 8.2. This check is in stage 3 of 13.19. | ``clickhouse, postgres, mongodb, kafka, prometheus, mysql, redis: expected 1 to 64 blocks `clickhouse "<label>"`, `postgres "<label>"`, `mongodb "<label>"`, `kafka "<label>"`, `prometheus "<label>"`, `mysql "<label>"` or `redis "<label>"` in all, found <n>`` |
| C15 | `postgres "<id>"`, `clickhouse "<id>"`, `mongodb "<id>"`, `kafka "<id>"`, `prometheus "<id>"`, `mysql "<id>"`, `redis "<id>"` | A label is unique across the kinds of source. The first block in the file owns the label, and the error names the later block. This check is in stage 3 of 13.19. | ``postgres "prod": duplicate label; the first block with this label is `clickhouse "prod"` at line <n> (line <m>)`` |
| C16 | `postgres "<id>".sslmode`, `postgres "<id>".tls` | The block `tls` exists only with `verify-full`. | ``postgres "x".tls: missing block; expected when `postgres "x".sslmode` is "verify-full"`` and ``postgres "x".tls: not permitted when `postgres "x".sslmode` is "disable"; the key is only for `postgres "x".sslmode` = "verify-full"``. |
| C17 | `server.max_result_memory_bytes`, `postgres "<id>".max_result_bytes` | The budget is at least 2 times the `max_result_bytes` of each source. | ``server.max_result_memory_bytes, postgres "metrics".max_result_bytes: `server.max_result_memory_bytes` (33554432) is less than 2 x `postgres "metrics".max_result_bytes` (33554432)`` |
| C18 | `postgres "<id>".max_concurrent_per_subject`, `postgres "<id>".max_concurrent` | The value for each subject is at most `max_concurrent`. | ``postgres "metrics".max_concurrent_per_subject, postgres "metrics".max_concurrent: `postgres "metrics".max_concurrent_per_subject` (20) is more than `postgres "metrics".max_concurrent` (16)`` |
| C19 | `access.mode`, `postgres "<id>".max_concurrent_per_subject` | The key exists only in the mode `authzen`. | The mode errors of the engine. |
| C20 | `postgres "<id>".user`, `storage.postgres.user` | When the block `storage.postgres` exists and the host and the port of the source equal those of `storage.postgres`, the two users differ. | ``postgres "metrics".user, storage.postgres.user: `postgres "metrics".user` ("app") equals `storage.postgres.user` on the same host and port; a source needs its own read-only role`` |
| C21 | none | The check is removed. The number C21 is not used again. C36 holds the rule for a file with no primary store. | none |
| C23 | `server.max_result_memory_bytes`, `mongodb "<id>".max_result_bytes` | The budget is at least 2 times the `max_result_bytes` of each source. | ``server.max_result_memory_bytes, mongodb "events".max_result_bytes: `server.max_result_memory_bytes` (33554432) is less than 2 x `mongodb "events".max_result_bytes` (33554432)`` |
| C24 | `mongodb "<id>".max_concurrent_per_subject`, `mongodb "<id>".max_concurrent` | The value for each subject is at most `max_concurrent`. | ``mongodb "events".max_concurrent_per_subject, mongodb "events".max_concurrent: `mongodb "events".max_concurrent_per_subject` (20) is more than `mongodb "events".max_concurrent` (16)`` |
| C25 | `access.mode`, `mongodb "<id>".max_concurrent_per_subject` | The key exists only in the mode `authzen`. | The mode errors of the engine. |
| C27 | `mongodb "<id>".databases` | The list `databases` holds none of `admin`, `local` and `config`. | ``mongodb "events".databases: expected a name that is not "admin", "local" or "config", found "admin" (line <n>)`` |
| C28 | `server.repeat_max_per_panel`, `server.repeat_max_per_dashboard` | The limit of a panel is at most the limit of the dashboard. An absent key counts with its default. | ``server.repeat_max_per_panel, server.repeat_max_per_dashboard: `server.repeat_max_per_panel` (30) is more than `server.repeat_max_per_dashboard` (20): a repeat of one panel or one section cannot have more copies than the dashboard`` |
| C29 | `server.repeat_max_per_section`, `server.repeat_max_per_dashboard` | The limit of a section is at most the limit of the dashboard. An absent key counts with its default. | The message of C28 with `server.repeat_max_per_section`. |
| C30 | `storage.volume "<id>".title`, `storage.postgres.title`, `primary` | A store that is not the primary store has a `title`. The primary store has none. | ``storage.volume "main".title, storage.volume "main".primary: `storage.volume "main".title` is necessary: the store is read-only and the title is the name of its root folder`` and ``... `storage.volume "main".title` ("Main") is not permitted on the primary store; the primary store shows at the root of the page`` |
| C31 | `history_keep`, `primary`, `server.history` | The primary store has `history_keep` when `server.history` is `true`, and has none when it is `false`. A store that is not the primary store has none. | ``storage.volume "lab".history_keep, storage.volume "lab".primary: `storage.volume "lab".history_keep` (7) is not permitted: only the primary store has history`` and ``... `storage.volume "main".history_keep` is necessary: the store is the primary store and `server.history` is true`` |
| C32 | `storage.volume "<id>".path` | The paths of two volumes are different, and no path holds another one. A path that only starts with the text of another path is a different path. | ``storage.volume "lab".path, storage.volume "main".path: `storage.volume "lab".path` ("/var/lib/hune/dashboards") and `storage.volume "main".path` ("/var/lib/hune/dashboards"): the second is the same path``; the other texts end with `the second holds the first path` and `the second is inside the first path` |
| C33 | `storage.volume "<id>"` | The label is not `postgres`: this id is the id of the PostgreSQL store. | ``storage.volume "postgres": the label "postgres" is the id of the PostgreSQL store; give another label`` |
| C34 | `storage.volume "<id>".title`, `storage.postgres.title` | The titles of two stores that are not the primary store are different. | ``storage.volume "a".title, storage.volume "b".title: `storage.volume "a".title` ("Lab") and `storage.volume "b".title` ("Lab") name the same root folder`` |
| C35 | `storage.read_only`, `server.history` | With `storage.read_only = true`, `server.history` is `false`: only the primary store has history. | ``storage.read_only, server.history: `server.history` (true) and `storage.read_only` (true): only the primary store has history; give `server.history = false` `` |
| C36 | `storage.read_only`, `server.query_inspect` | With `storage.read_only = true`, `server.query_inspect` is not `true`: the SQL needs `source.query`, and Hune does not publish it. | ``storage.read_only, server.query_inspect: `server.query_inspect` (true) and `storage.read_only` (true): the SQL needs `source.query`, and Hune does not publish it when no store is the primary store; remove the key or give `false` `` |
| C37 | none | Unused. The owner role can be the role of `serve` (5.25, item 2). | none |
| C38 | `storage.postgres.owner.statement_timeout`, `storage.postgres.schema_lock_timeout` | The owner statement timeout is more than the schema lock timeout: the wait for the schema lock is one statement. | ``storage.postgres.owner.statement_timeout, storage.postgres.schema_lock_timeout: `storage.postgres.owner.statement_timeout` ("30s") is not more than `storage.postgres.schema_lock_timeout` ("1m"): the wait for the schema lock is one statement, so a shorter statement timeout cuts the wait; give an owner statement timeout that is more than the lock timeout`` |
| C39 | `kafka "<id>".tls_mode`, `kafka "<id>".tls` | The block `tls` exists only with `verify-full`. | ``kafka "x".tls: missing block; expected when `kafka "x".tls_mode` is "verify-full"`` and ``kafka "x".tls: not permitted when `kafka "x".tls_mode` is "disable"; the key is only for `kafka "x".tls_mode` = "verify-full"``. |
| C40 | `server.max_result_memory_bytes`, `kafka "<id>".max_result_bytes` | The budget is at least 2 times the `max_result_bytes` of each source. | ``server.max_result_memory_bytes, kafka "events".max_result_bytes: `server.max_result_memory_bytes` (33554432) is less than 2 x `kafka "events".max_result_bytes` (33554432)`` |
| C41 | `kafka "<id>".max_concurrent_per_subject`, `kafka "<id>".max_concurrent` | The value for each subject is at most `max_concurrent`. | ``kafka "events".max_concurrent_per_subject, kafka "events".max_concurrent: `kafka "events".max_concurrent_per_subject` (20) is more than `kafka "events".max_concurrent` (16)`` |
| C42 | `access.mode`, `kafka "<id>".max_concurrent_per_subject` | The key exists only in the mode `authzen`. | The mode errors of the engine. |
| C43 | `kafka "<id>".sasl_mechanism`, `user`, `password` | The keys `user` and `password` exist only when `sasl_mechanism` is not `none`, and then both are necessary. | ``kafka "x".user: not permitted when `kafka "x".sasl_mechanism` is "none"; the key is only for `kafka "x".sasl_mechanism` = "plain", "scram-sha-256" or "scram-sha-512"``, and the texts of the engine for a necessary key: ``missing attribute; give `user`, `user_env` or `user_file` (<type and range>)`` and ``missing secret; give `password_env` or `password_file` ``. |
| C44 | `kafka "<id>".sasl_mechanism`, `kafka "<id>".tls_mode` | The mechanism `plain` needs `tls_mode = "verify-full"`: PLAIN sends the password as it is. | ``kafka "events".sasl_mechanism, kafka "events".tls_mode: `kafka "events".sasl_mechanism` ("plain") sends the password in clear text, and `kafka "events".tls_mode` is "disable"; give tls_mode = "verify-full" or a SCRAM mechanism`` |
| C45 | `kafka "<id>".max_batch_bytes`, `kafka "<id>".max_fetch_bytes` | One batch fits in the bytes of one query: `max_batch_bytes` is at most `max_fetch_bytes`. | ``kafka "events".max_batch_bytes, kafka "events".max_fetch_bytes: `kafka "events".max_batch_bytes` (67108864) is more than `kafka "events".max_fetch_bytes` (33554432)`` |
| C46 | `clickhouse "<id>".auth`, `password`, `client_cert_file`, `client_key` | The key `password` exists only with `auth = "password"`. The keys `client_cert_file` and `client_key` exist only with `auth = "client_certificate"`. Each key of the value of `auth` is necessary. The value `user_only` has no key of a secret. | The mode errors of the engine, with the mode key `clickhouse "<id>".auth`: ``clickhouse "prod".password: not permitted when `clickhouse "prod".auth` is "client_certificate"; the key is only for `clickhouse "prod".auth` = "password"`` and ``clickhouse "prod".client_key: missing secret; give `client_key_env` or `client_key_file` ``. |
| C47 | `clickhouse "<id>".auth`, `clickhouse "<id>".url` | The value `client_certificate` needs an `https` URL: the certificate goes in the TLS handshake. | ``clickhouse "prod".auth, clickhouse "prod".url: `clickhouse "prod".auth` ("client_certificate") sends the certificate in the TLS handshake, and `clickhouse "prod".url` has the scheme "http"; give an https URL`` |
| C48 | `clickhouse "<id>".client_key`, `clickhouse "<id>".client_cert_file` | The key of `client_key` is the private key of the first certificate of `client_cert_file`. Hune compares the public key of the two. | ``clickhouse "prod".client_key, clickhouse "prod".client_cert_file: the key of `clickhouse "prod".client_key` (value hidden) is not the key of the first certificate of `clickhouse "prod".client_cert_file` ("/run/secrets/clickhouse-client/tls.crt")`` |
| C49 | `mongodb "<id>".uri`, `mongodb "<id>".connect_timeout` | The options `connectTimeoutMS` and `serverSelectionTimeoutMS` of the URI are absent or have the value of `connect_timeout` in milliseconds. Hune sets both options to `connect_timeout` (8b.4), so another value contradicts the key. | ``mongodb "events".uri, mongodb "events".connect_timeout: the option `serverSelectionTimeoutMS` of `mongodb "events".uri` (30000) differs from `mongodb "events".connect_timeout` ("5s"); give the same time or remove the option`` |
| C60 | `prometheus "<id>".url`, `prometheus "<id>".tls` | An `https` URL needs the block `tls`, and an `http` URL forbids it. | ``prometheus "metrics".url, prometheus "metrics".tls: `prometheus "metrics".url` ("https://prometheus:9090") needs the block tls``, and for an `http` URL: ``... `prometheus "metrics".url` ("http://prometheus:9090") has the scheme http and forbids the block tls`` |
| C61 | `prometheus "<id>".auth`, `user`, `password`, `token` | The keys `user` and `password` exist only with `auth = "basic"`, and then both are necessary. The key `token` exists only with `auth = "bearer"`, and then it is necessary. | ``prometheus "x".token: not permitted when `prometheus "x".auth` is "basic"; the key is only for `prometheus "x".auth` = "bearer"``, and the texts of the engine for a necessary key. |
| C62 | `prometheus "<id>".auth`, `prometheus "<id>".header_name`, `prometheus "<id>".header_value`, `prometheus "<id>".url` | The values `basic` and `bearer` need an `https` URL: they send a secret in each request. The custom header needs an `https` URL too, because its value is a secret. | ``prometheus "metrics".auth, prometheus "metrics".url: `prometheus "metrics".auth` ("basic") sends a secret in each request, and `prometheus "metrics".url` has the scheme "http"; give an https URL or auth = "none"``, and for the header: ``prometheus "metrics".header_value, prometheus "metrics".url: `prometheus "metrics".header_value` is a secret of each request, and `prometheus "metrics".url` has the scheme "http"; give an https URL or remove the header`` |
| C63 | `prometheus "<id>".header_name`, `prometheus "<id>".header_value` | The two keys exist together or not at all. | ``prometheus "x".header_value: missing secret; give `header_value_env` or `header_value_file` `` and ``prometheus "x".header_name: missing attribute; expected a header name of 1 to 64 bytes`` |
| C64 | `server.max_result_memory_bytes`, `prometheus "<id>".max_result_bytes` | The budget is at least 2 times the `max_result_bytes` of each source. | ``server.max_result_memory_bytes, prometheus "metrics".max_result_bytes: `server.max_result_memory_bytes` (33554432) is less than 2 x `prometheus "metrics".max_result_bytes` (33554432)`` |
| C65 | `prometheus "<id>".max_concurrent_per_subject`, `prometheus "<id>".max_concurrent` | The value for each subject is at most `max_concurrent`. | ``prometheus "metrics".max_concurrent_per_subject, prometheus "metrics".max_concurrent: `prometheus "metrics".max_concurrent_per_subject` (20) is more than `prometheus "metrics".max_concurrent` (16)`` |
| C66 | `access.mode`, `prometheus "<id>".max_concurrent_per_subject` | The key exists only in the mode `authzen`. | The mode errors of the engine. |
| C70 | `mysql "<id>".tls_mode`, `mysql "<id>".tls` | The block `tls` exists only with `verify-full`. | ``mysql "x".tls: missing block; expected when `mysql "x".tls_mode` is "verify-full"`` and ``mysql "x".tls: not permitted when `mysql "x".tls_mode` is "disable"; the key is only for `mysql "x".tls_mode` = "verify-full"``. |
| C71 | `server.max_result_memory_bytes`, `mysql "<id>".max_result_bytes` | The budget is at least 2 times the `max_result_bytes` of each source. | ``server.max_result_memory_bytes, mysql "shop".max_result_bytes: `server.max_result_memory_bytes` (33554432) is less than 2 x `mysql "shop".max_result_bytes` (33554432)`` |
| C72 | `mysql "<id>".max_concurrent_per_subject`, `mysql "<id>".max_concurrent` | The value for each subject is at most `max_concurrent`. | ``mysql "shop".max_concurrent_per_subject, mysql "shop".max_concurrent: `mysql "shop".max_concurrent_per_subject` (20) is more than `mysql "shop".max_concurrent` (16)`` |
| C73 | `access.mode`, `mysql "<id>".max_concurrent_per_subject` | The key exists only in the mode `authzen`. | The mode errors of the engine. |
| C74 | `mysql "<id>".auth_plugin`, `mysql "<id>".tls_mode` | The plugin `caching_sha2_password` needs `tls_mode = "verify-full"`: its full login sends the password as it is, and Hune has no RSA path (8e.4). | ``mysql "shop".auth_plugin, mysql "shop".tls_mode: `mysql "shop".auth_plugin` ("caching_sha2_password") sends the password in clear text on its full login, and `mysql "shop".tls_mode` is "disable"; give tls_mode = "verify-full" or the plugin "mysql_native_password"`` |
| C80 | `redis "<id>".tls_mode`, `redis "<id>".tls` | The block `tls` exists only with `verify-full`. | ``redis "x".tls: missing block; expected when `redis "x".tls_mode` is "verify-full"`` and ``redis "x".tls: not permitted when `redis "x".tls_mode` is "disable"; the key is only for `redis "x".tls_mode` = "verify-full"``. |
| C81 | `server.max_result_memory_bytes`, `redis "<id>".max_result_bytes` | The budget is at least 2 times the `max_result_bytes` of each source. | ``server.max_result_memory_bytes, redis "cache".max_result_bytes: `server.max_result_memory_bytes` (33554432) is less than 2 x `redis "cache".max_result_bytes` (33554432)`` |
| C82 | `redis "<id>".max_concurrent_per_subject`, `redis "<id>".max_concurrent` | The value for each subject is at most `max_concurrent`. | ``redis "cache".max_concurrent_per_subject, redis "cache".max_concurrent: `redis "cache".max_concurrent_per_subject` (20) is more than `redis "cache".max_concurrent` (16)`` |
| C83 | `access.mode`, `redis "<id>".max_concurrent_per_subject` | The key exists only in the mode `authzen`. | The mode errors of the engine. |
| C84 | `redis "<id>".max_value_bytes`, `redis "<id>".max_result_bytes` | One value fits in the bytes of one result: `max_value_bytes` is at most `max_result_bytes`. | ``redis "cache".max_value_bytes, redis "cache".max_result_bytes: `redis "cache".max_value_bytes` (67108864) is more than `redis "cache".max_result_bytes` (33554432)`` |
| C90 | `alerting.enabled`, `storage.volume "<id>".primary` | `alerting.enabled = true` refuses a volume as the primary store, because a volume never writes an alert (22.11). The PostgreSQL primary store and `storage.read_only = true` are valid. | ``alerting.enabled, storage.volume "main".primary: `alerting.enabled` (true) needs the PostgreSQL store as the primary store, or `storage.read_only = true`, but the primary store is `storage.volume "main"`; a volume never writes an alert`` |
| C91 | `alerting.min_interval`, `alerting.max_evaluation_time` | The lowest interval is at least the longest run. | ``alerting.min_interval, alerting.max_evaluation_time: `alerting.min_interval` ("10s") is less than `alerting.max_evaluation_time` ("30s"): a run must end before the next run of the fastest alert`` |
| C92 | `alerting.group_window`, `alerting.repeat_interval` | The grouping window is less than the repeat interval. | ``alerting.group_window, alerting.repeat_interval: `alerting.group_window` ("1h") is not less than `alerting.repeat_interval` ("30m"): a repeat message must come after the window of its row`` |
| C93 | `alerting.transition_retention`, `alerting.incident_retention` | The transitions stay at most as long as the incidents. | ``alerting.transition_retention, alerting.incident_retention: `alerting.transition_retention` ("2160h") is more than `alerting.incident_retention` ("720h"): a transition has no meaning without its incident`` |
| C94 | `alerting.quick_silence`, `alerting.max_silence` | The silence of a card is at most the longest silence. | ``alerting.quick_silence, alerting.max_silence: `alerting.quick_silence` ("336h") is more than `alerting.max_silence` ("168h"): the Silence button of a card would make a silence that the route refuses`` |
| C95 | `alerting.max_series`, `alerting.max_cells` | A series or an item holds one cell at least, so the series are at most the cells. | ``alerting.max_series, alerting.max_cells: `alerting.max_series` (5000) is more than `alerting.max_cells` (1000): a series holds one cell at least`` |
| C97 | `alerting.enabled`, the other keys of `alerting`, the `channel` blocks | The other keys of the block and the `channel` blocks exist only with `alerting.enabled = true`. | The mode errors of the engine, with the mode key `alerting.enabled`. |
| C98 | `channel "<name>".type` and the keys of the types | The keys of a type exist only with that type. | The mode errors of the engine, with the mode key `channel "<name>".type`. |
| C99 | `channel "<name>".group`, `channel "<name>".user` | A channel of the type `portal` has exactly one of `group` and `user`. | ``channel "portal-oncall".group, channel "portal-oncall".user: `channel "portal-oncall".group` ("oncall") and `channel "portal-oncall".user` ("oncall-lead"): give exactly one of group and user`` and ``channel "portal-oncall": missing attribute; give exactly one of `group` and `user` `` |
| C100 | `alerting.ca_file`, the `channel` blocks and their key `plain_http` | With `alerting.enabled = true`, the key exists when the file has a channel with TLS (28.2 rule 2), and only then. Hune refuses a CA file that no link reads, as C6 and C8 do. The count of the first message is the number of channels with TLS. | ``alerting.ca_file: missing attribute; expected an absolute path of a PEM file, because the file has 3 blocks `channel` with TLS``, ``alerting.ca_file: not permitted: the file has no block `channel`, so no link needs it`` and ``alerting.ca_file: not permitted: each block `channel` has `plain_http = true`, so no link needs it`` |
| C101 | `alerting.postgres`, `storage.postgres` | With `alerting.enabled = true`, the block `alerting.postgres` exists when the file has no block `storage.postgres`, and only then. A file names one Hune database (26.1a). | ``alerting.postgres: missing block; expected the state database of the alerts, because the file has no block `storage.postgres` `` and ``alerting.postgres: not permitted: the state of the alerts is in the database of `storage.postgres`; a file names one Hune database`` |
| C102 | none | Unused. The owner role can be the role of `serve`, as for C37. | none |
| C103 | `alerting.postgres.owner.statement_timeout`, `alerting.postgres.schema_lock_timeout` | The owner statement timeout is more than the schema lock timeout, as C38. | ``alerting.postgres.owner.statement_timeout, alerting.postgres.schema_lock_timeout: `alerting.postgres.owner.statement_timeout` ("30s") is not more than `alerting.postgres.schema_lock_timeout` ("1m"): the wait for the schema lock is one statement, so a shorter statement timeout cuts the wait; give an owner statement timeout that is more than the lock timeout`` |
| C104 | `channel "<name>".plain_http`, and `channel "<name>".base_url` (type `portal`) or `channel "<name>".url` (type `webhook`) | `false` needs an `https` URL, and `true` needs an `http` URL, as C5. | ``channel "portal-oncall".plain_http, channel "portal-oncall".base_url: `channel "portal-oncall".plain_http` (false) needs the scheme https, but `channel "portal-oncall".base_url` has the scheme "http"``; and ``channel "billing-webhook".plain_http, channel "billing-webhook".url: `channel "billing-webhook".plain_http` (true) needs the scheme http, but `channel "billing-webhook".url` has the scheme "https"`` |

The checks C27 and C47 to C49 are in stage 3 of 13.19, and C46 is a mode error of stage 1. The checks C90 to C95 and C99 to C104 are in stage 3 too, and C97 and C98 are mode errors of stage 1 (29.8). The checks C2, C10 and C30 to C38 are in stage 3 too. Each of them uses the values of the file only, and no read mode skips it. C49 is an exception: it uses the effective value of `uri`, and a read mode that does not read it skips the check.

C27 gives one error for each refused name, with the line of the key `databases`.

The checks C17, C20 and C23 need the values of `user`, `password` and the memory budget. C20 skips a read mode that does not read the values of `user` (13.18). C48 needs the value of `client_key` and the file of `client_cert_file`, so it skips a read mode that does not read them. The check C38 uses the values of the file only, and no read mode skips it.

In C15, `<n>` is the line of the first block, and `<m>` is the line of the later block that has the error. In C20, two hosts are the same when they are equal without regard to case, or when both are IP addresses with the same value. The check never resolves a name.

An error of `PepConfig::check` (13.13) has the form `<key path>: expected <expected>, found <value>`. Its key path is
the key of 13.11 that gives the field of 11.10, for example `access.identity.header` for `token_header`. An error of
the action document has the key path `access.identity.audience` or `clickhouse "<id>".label`.

A wildcard host is `0.0.0.0` or `::`. Two hosts overlap when they are equal, or when one of them is a wildcard of the
same address family. The other value errors of 13.13 use the message form `expected <rule>, found <value>`. Example:
`clickhouse "Prod": expected a label that matches ^[a-z0-9][a-z0-9-]{0,39}$, found "Prod" (line 40)`.

### 13.15 Warnings

A warning never stops the start. `serve` writes each warning as a log line `config.warning` with the fields `key` and
`message` (14.7). `check-config` and `print-config` write each warning on the standard error as
`warning: <key>: <message>`.

| # | Condition | Key | Message |
|---|---|---|---|
| W1 | `access.mode = "open"` | `access.mode` | `access.mode is open: Hune checks no identity and asks no PDP. A proxy that authenticates the users must guard each route of server.listen.` |
| W2 | `access.mode = "authzen"` and the host of `server.listen` is a wildcard | `server.listen` | `server.listen has a wildcard host: make sure that only the edge reaches this port (ProcurAuth 9.4).` |
| W3 | `access.pdp.plain_http = true` | `access.pdp.plain_http` | `access.pdp.plain_http is true: the PDP token and the questions go without TLS.` |
| W4 | A `clickhouse` URL with the scheme `http` and a host that is not a loopback address | `clickhouse "<id>".url` | `clickhouse "<id>".url has no TLS to a host that is not a loopback address.` |
| W5 | `storage.postgres.sslmode = "disable"` and a host that is not a loopback address | `storage.postgres.sslmode` | `storage.postgres.sslmode is disable for a host that is not a loopback address.` |
| W5a | `storage.postgres.sslmode = "disable"` and an owner host that is not a loopback address | `storage.postgres.owner.host` | `storage.postgres.sslmode is disable for storage.postgres.owner.host, which is not a loopback address.` |
| W6 | `telemetry.otlp_endpoint` with the scheme `http` and a host that is not a loopback address | `telemetry.otlp_endpoint` | `telemetry.otlp_endpoint has no TLS to a host that is not a loopback address.` |
| W7 | `postgres "<id>".sslmode = "disable"` and a host that is not a loopback address | `postgres "<id>".sslmode` | `postgres "<id>".sslmode is disable for a host that is not a loopback address.` |
| W8 | The URI of a `mongodb` block has no TLS, and a host of the URI is not a loopback address or a Unix socket. A URI has no TLS when it has no option of TLS, or when it has `tls=false` or `ssl=false`. | `mongodb "<id>".uri` | `mongodb "<id>".uri has no TLS for a host that is not a loopback address.` |
| W9 | The block `geomap` exists | `geomap.tile_url` | `geomap.tile_url is set: the browser of each viewer contacts <origin>. That host sees the address of the viewer and the area of the map.` The origin is `https://`, the host and the port. |
| W10 | `kafka "<id>".tls_mode = "disable"` and an item of `brokers` whose host is not a loopback address | `kafka "<id>".tls_mode` | `kafka "<id>".tls_mode is disable for a host that is not a loopback address.` |
| W11 | `kafka "<id>".sasl_mechanism = "none"` and an item of `brokers` whose host is not a loopback address | `kafka "<id>".sasl_mechanism` | `kafka "<id>".sasl_mechanism is none for a host that is not a loopback address: the broker sees no user.` |
| W12 | A `prometheus` URL with the scheme `http` and a host that is not a loopback address | `prometheus "<id>".url` | `prometheus "<id>".url has no TLS to a host that is not a loopback address.` |
| W13 | `prometheus "<id>".flags_check = "none"` | `prometheus "<id>".flags_check` | `prometheus "<id>".flags_check is none: the probe does not check the write routes of the server; the network must guard them (8d.12).` |
| W14 | `prometheus "<id>".auth = "none"` and a host that is not a loopback address | `prometheus "<id>".auth` | `prometheus "<id>".auth is none for a host that is not a loopback address: the server sees no credential.` |
| W15 | `mysql "<id>".tls_mode = "disable"` and a `host` that is not a loopback address | `mysql "<id>".tls_mode` | `mysql "<id>".tls_mode is disable for a host that is not a loopback address.` |
| W16 | The URI of a `mongodb` block has `tlsInsecure=true` or `tlsAllowInvalidCertificates=true`. | `mongodb "<id>".uri` | `mongodb "<id>".uri has tlsInsecure=true: Hune does not check the certificate and the host name of the server, so a person in the middle can read and change the link.` The message names the option of the URI. |
| W18 | `redis "<id>".account_check = "none"` | `redis "<id>".account_check` | `redis "<id>".account_check is none: the probe does not check that the account only reads.` |
| W19 | `redis "<id>".tls_mode = "disable"` and a host that is not a loopback address | `redis "<id>".tls_mode` | `redis "<id>".tls_mode is disable for a host that is not a loopback address: the password and the values cross the network in clear text.` |
| W30 | `alerting.enabled = true` and `access.mode = "open"` | `alerting.enabled` | With a primary store: `alerting.enabled is true and access.mode is open: each request that reaches server.listen can save an alert. The alert runs its queries on each source with the account of Hune, and sends messages through each channel.` With `storage.read_only = true`: `alerting.enabled is true and access.mode is open: each request that reaches server.listen can read each alert, silence it and send a test through each channel.` |
| W31 | `alerting.max_concurrent_evaluations` x `alerting.max_cells` x 16 is more than `server.max_result_memory_bytes` | `alerting.max_cells` | `alerting.max_cells: the cells of alerting.max_concurrent_evaluations runs can take <n> bytes, more than server.max_result_memory_bytes (<m>). Make sure that the pod has this memory.` |
| W32 | `alerting.public_url` has the scheme `http` and a host that is not a loopback address | `alerting.public_url` | `alerting.public_url has no TLS to a host that is not a loopback address: the link of each message opens the page in clear text.` |
| W33 | `alerting.enabled = true` and the file has no `channel` block | `alerting.enabled` | `alerting.enabled is true and the file has no channel block: Hune records the incidents and sends no message.` |
| W34 | `alerting.postgres.sslmode = "disable"` and a host that is not a loopback address | `alerting.postgres.sslmode` | `alerting.postgres.sslmode is disable for a host that is not a loopback address.` |
| W35 | `alerting.postgres.sslmode = "disable"` and an owner host that is not a loopback address | `alerting.postgres.owner.host` | `alerting.postgres.sslmode is disable for alerting.postgres.owner.host, which is not a loopback address.` |
| W36 | `channel "<name>".plain_http = true` and the host of the URL of the channel is not a loopback address | `channel "<name>".plain_http` | `channel "<name>".plain_http is true for a host that is not a loopback address: the credential of the channel and each message cross the network in clear text.` |
| W37 | `clickhouse "<id>".auth = "user_only"` and the host of the URL is not a loopback address | `clickhouse "<id>".auth` | `clickhouse "<id>".auth is user_only for a host that is not a loopback address: the server sees a user and no secret.` |

A loopback address is `localhost`, an address of `127.0.0.0/8`, or `::1`. The checks read the name `localhost` as text: a start check makes no DNS lookup, so it cannot see what the name gives. Make sure that the file `/etc/hosts` of the pod gives a loopback address for `localhost`. W30 comes after W1 in the log (29.9). W37 comes after W4.

### 13.16 Example file LOCAL

This is the output of `hune print-reference --format hcl --profile local`: the volume backend, the mode `open` and no
telemetry. The file of 17.6 starts from this file.

```hcl
# Hune configuration, profile local: volume storage, access mode open, no telemetry.
# Each key that applies is in the file, except the eight keys that have a default: `server.query_inspect`, `server.repeat_max_per_panel`, `server.repeat_max_per_section`, `server.repeat_max_per_dashboard`, `server.compress_static`, `server.transform_max_cells`, `server.list_filters_min_dashboards` and `server.lookup_max_keys`.

server {
  listen                  = "0.0.0.0:8080"
  ops_listen              = "0.0.0.0:9090"
  history                 = true
  export                  = true
  max_connections         = 1024
  idle_timeout            = "75s"
  shutdown_grace          = "30s"
  max_request_bytes       = 8388608
  max_result_memory_bytes = 536870912
}

log {
  level = "info"
}

telemetry {
  enabled = false
}

storage {
  volume "main" {
    path            = "/var/lib/hune/dashboards"
    primary         = true
    rescan_interval = "5s"
    history_keep    = 100
  }
}

access {
  mode = "open"
}

clickhouse "prod" {
  label              = "Production"
  url                = "https://clickhouse:8443"
  auth               = "password"
  user               = "hune"
  password_file      = "/run/secrets/clickhouse/password"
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

alerting {
  enabled = false
}
```

This file gives one warning: W1.

### 13.17 Example file DISTRIBUTED

This is the output of `hune print-reference --format hcl --profile distributed`: the PostgreSQL backend, the mode
`authzen` and no telemetry. The block `telemetry` of 14.9 can replace the block of this file. The PostgreSQL names are those of a CloudNativePG cluster `hune-pg` (section 5). The block `owner` names the owner role of the database, with its own secret files. Both connections go to the primary server `hune-pg-rw`.

```hcl
# Hune configuration, profile distributed: PostgreSQL storage, access mode authzen, no telemetry.
# Each key that applies is in the file, except the eight keys that have a default: `server.query_inspect`, `server.repeat_max_per_panel`, `server.repeat_max_per_section`, `server.repeat_max_per_dashboard`, `server.compress_static`, `server.transform_max_cells`, `server.list_filters_min_dashboards` and `server.lookup_max_keys`.

server {
  listen                  = "0.0.0.0:8080"
  ops_listen              = "0.0.0.0:9090"
  history                 = true
  export                  = true
  max_connections         = 1024
  idle_timeout            = "75s"
  shutdown_grace          = "30s"
  max_request_bytes       = 8388608
  max_result_memory_bytes = 536870912
}

log {
  level = "info"
}

telemetry {
  enabled = false
}

storage {
  postgres {
    host                = "hune-pg-rw"
    port                = 5432
    database            = "hune"
    user_file           = "/run/secrets/pg/username"
    password_file       = "/run/secrets/pg/password"
    sslmode             = "verify-full"
    max_connections     = 8
    connect_timeout     = "5s"
    statement_timeout   = "10s"
    poll_interval       = "5s"
    schema_lock_timeout = "60s"
    primary             = true
    history_keep        = 100

    tls {
      ca_file     = "/run/secrets/pg-ca/ca.crt"
      server_name = "hune-pg-rw"
    }

    owner {
      host              = "hune-pg-rw"
      port              = 5432
      user_file         = "/run/secrets/pg-owner/username"
      password_file     = "/run/secrets/pg-owner/password"
      statement_timeout = "120s"
    }
  }
}

access {
  mode = "authzen"

  identity {
    header           = "X-Identity-Token"
    issuer           = "https://edge.example"
    audience         = "dashboards"
    public_keys_file = "/run/secrets/edge/jwks.json"
    max_age          = "5m"
    clock_skew       = "1m"
  }

  pdp {
    url             = "https://pdp.example:4182"
    token_file      = "/run/secrets/pdp/token"
    ca_file         = "/run/secrets/pdp/ca.pem"
    plain_http      = false
    timeout         = "500ms"
    cache_ttl       = "30s"
    max_connections = 4
  }
}

clickhouse "prod" {
  label                      = "Production"
  url                        = "https://clickhouse:8443"
  auth                       = "password"
  user                       = "hune"
  password_file              = "/run/secrets/clickhouse/password"
  database                   = "analytics"
  connect_timeout            = "5s"
  max_execution_time         = "1m"
  max_result_rows            = 100000
  max_result_bytes           = 33554432
  max_query_size             = 1048576
  max_concurrent             = 16
  queue_wait                 = "5s"
  max_concurrent_per_subject = 6

  tls {
    ca_file     = "/run/secrets/clickhouse/ca.pem"
    server_name = "clickhouse"
  }
}

alerting {
  enabled                    = true
  min_interval               = "30s"
  max_evaluation_time        = "30s"
  max_concurrent_evaluations = 8
  max_series                 = 1000
  max_cells                  = 1000000
  max_silence                = "168h"
  quick_silence              = "1h"
  value_retention            = "720h"
  incident_retention         = "2160h"
  transition_retention       = "720h"
  repeat_interval            = "4h"
  group_window               = "30s"
  max_series_listed          = 20
  public_url                 = "https://hune.example.org"
  ca_file                    = "/run/secrets/alerting-ca/ca.pem"
}

channel "ops-telegram" {
  type           = "telegram"
  label          = "Ops Telegram"
  timeout        = "10s"
  base_url       = "https://api.telegram.org"
  bot_token_file = "/run/secrets/telegram/token"
  chat_id        = "-1001234567890"
}

channel "portal-oncall" {
  type         = "portal"
  label        = "Portal on-call"
  timeout      = "10s"
  base_url     = "https://portal.example.org"
  plain_http   = false
  api_key_file = "/run/secrets/portal-oncall/api-key"
  group        = "oncall"
}

channel "billing-webhook" {
  type              = "webhook"
  label             = "Billing webhook"
  timeout           = "10s"
  url               = "https://hooks.example.org/v1/alerts"
  plain_http        = false
  header_name       = "X-Api-Key"
  header_value_file = "/run/secrets/billing-webhook/api-key"
}
```

This file gives one warning: W2, because `server.listen` has a wildcard host. In a Kubernetes pod, the wildcard host is
necessary. The operator applies the network rule with a NetworkPolicy of the cluster (section 17 gives none). The file needs the schema step 4 (26.3).

### 13.18 The subcommands that read a configuration

| Subcommand | Reads `_env` and `_file` | Checks of section 13 | Other work |
|---|---|---|---|
| `serve` | yes | all | Start checks of the store and of the listeners, and the role check of 12.13 (14.12). |
| `check-config` | yes | all | None (13.19). |
| `check-files` | no; each such value is `<not read>` | all, except the checks of the values that it does not read, the check of each CA file and the check of the files of a `mongodb` URI | Reads each volume read-only and runs the start checks of its files (13.19a). |
| `print-config` | yes | all | Prints the effective configuration (13.20). |
| `health` | no; each such value is `<not read>` | all, except the checks of the values that it does not read | `GET /livez` on `server.ops_listen` (14.5). |
| `copy-store`, `export`, `import`, `restore` | only the values of the block `storage`, the owner block included; each other such value is `<not read>` | the key table and 13.14, except the checks of the values that it does not read; the checks of 13.13 for the block `storage` only | Section 4 and section 5. `copy-store` reads two files. |
| `import-grafana` with `--write` | only the values of the block `storage`, the owner block included; each other such value is `<not read>` | the key table and 13.14, except the checks of the values that it does not read; the checks of 13.13 for the block `storage` and for the labels of the `clickhouse`, `postgres`, `mongodb`, `kafka`, `prometheus`, `mysql` and `redis` blocks only | Section 15. It uses the labels and the kinds of the source blocks. A label and a kind are in the file, so it reads no `_env` or `_file` value of these blocks. |
| `print-reference`, `version` | no file | none | 13.21; `version` prints the version and the commit. |

These subcommands skip each check of 13.13 for the blocks that they do not use, for example the CA file of a
`clickhouse` block. Thus a store command needs only the files of the block `storage`, the owner files included. No subcommand of this table
contacts a network before its checks of section 13 pass. `check-config` and `print-config`
never contact a network, never bind a port and never open the volume. 29.12 applies these rules to the blocks `alerting`, `alerting.postgres` and `channel`.

The files of the options `tlsCAFile` and `tlsCertificateKeyFile` of a `mongodb` URI follow the rule of a CA file. Each subcommand that reads the URI and checks its block reads them, except `check-files`.

`check-files` never contacts a network and never binds a port. It opens each volume read-only and writes nothing in it (13.19a).

### 13.19 check-config

```text
hune check-config --config <path>
```

- It does each check of section 13. These are the syntax, the key table, the forms, the reads of E and F, the checks
  of 13.13 and the contradictions.
- It writes nothing on the standard output.
- It writes each error on the standard error, one for each line, in the form of 13.14. It writes all the errors of a
  stage, not only the first.
- It writes each warning on the standard error, in the form of 13.15.

The checks run in three stages: the file against the key table, the checks of 13.13, then the contradictions. A stage
runs only when the stage before it has no error.

| Exit code | Meaning |
|---|---|
| 0 | The file is valid. Warnings can be on the standard error. |
| 1 | The file has one or more errors. |
| 2 | The command line is not valid, for example no `--config`. |

### 13.19a check-files

```text
hune check-files --config <path>
```

The command checks the files of each volume of the configuration before a deploy. It uses the readers and the checks that `serve` uses at start (5.43, 22.12). Thus each fault that it finds also stops the start of `serve`. `check-config` does not change, and it never opens a volume (13.18).

1. It reads and checks the configuration with the mode of 13.18 for `check-files`. It reads no `_env` value, no `_file` value and no CA file. A configuration error stops the command with the errors of 13.14, before it opens a volume.
2. A file with no block `storage.volume` stops the command. The error is ``storage: the file has no block `storage.volume`, so check-files has no file to check``.
3. It opens each block `storage.volume` as a read-only volume (5.19), the primary volume too. It takes no lock, makes no directory, writes no file and removes no file. Thus it can run next to a `serve` that uses the same volume.
4. It reads each volume with the scan of 5.10 and 5.17. With `alerting.enabled = true`, the scan also reads the alert files and `.history-alert` (22.10). With `alerting.enabled = false`, the scan ignores them, as `serve` does.
5. It runs the checks of the start for the volumes: the items 1 to 4 of 5.21, and the items 2 to 6 of 5.43. A dashboard file gets the checks of 4.36, a folder file the checks of 4.41, and an alert file the class S checks of 22.5. It runs no class C check (22.5), because a class C fault does not stop the start.
6. It opens no connection to PostgreSQL, to a source, to a channel or to the PDP, and it binds no port. A check of 5.43 that needs the content of the PostgreSQL store does not run.
7. It writes nothing on the standard output. It writes each fault on the standard error, one line for each fault. It does not stop at the first fault, as `serve` does: it writes all the faults of all the volumes.
8. It writes each warning of 13.15 on the standard error, in the form of 13.15. Each entry that the scan ignores with `store.entry_ignored` (5.10, 22.10) gives one more warning: ``warning: storage.volume "<id>": the entry <root>/<path> is ignored: <reason>``. For example, an alert file gives this warning when `alerting.enabled` is `false`.

The warnings of 13.15 come first. Then the volumes come in the order of the file.

In one volume, the warnings of the ignored entries come first, in the byte order of their paths. The faults of 5.21 follow. A volume with no such fault gives the faults of its files, then item 3 of 5.43. The files come in the byte order of their paths relative to the root. The faults across volumes come last (5.43 items 4 to 6).

Each line has the form of the message of the start for the same fault. It gives the store, then the file or the ids, then the reason. A file with several errors gives one line for each error of its list (4.37, 22.6). An example:

```text
storage.volume "lab": the file /var/lib/hune/dashboards/otel/node-disk-free.alert.json is not valid: /fire_after bad_format: <message>
```

The part ` (line <l>, column <c>)` follows the message when the error has a line and a column (4.37). An error with an empty JSON pointer keeps the form `<pointer> <code>: <message>`, so its line has two spaces, for example `is not valid:  not_unique: <message>`.

| Exit code | Meaning |
|---|---|
| 0 | The configuration is valid, and each volume and each file passes the checks. Warnings can be on the standard error. |
| 1 | The configuration has one or more errors, the file has no block `storage.volume`, or a volume or a file has one or more faults. |
| 2 | The command line is not valid, for example no `--config`. |

The command needs the configuration file and the volume only: no secret, no certificate and no network. Thus it runs in CI on the files of a commit. It reads each volume at the `path` of its block, so mount the copy of the files at this path, for example with `docker run -v`.

### 13.20 print-config

```text
hune print-config --config <path>
```

`print-config` does the checks of `check-config`. With an error, it does what `check-config` does and exits with 1. Else
it writes the effective configuration on the standard output and exits with 0.

The output has one line for each key that has a value, in the order of the key table. The labelled blocks come in the
order of the key table. The kinds come in this order: `clickhouse`, `postgres`, `mongodb`, `kafka`, `prometheus`, `mysql` and `redis`. Each kind keeps the order of the file. The block `alerting` and then the `channel` blocks come last, in the order of the file (29.2).

Each line has this form:

```text
<key path> = <value>  # <source>
```

- A text is in double quotes, with the escapes of JSON.
- An integer is in decimal. A boolean is `true` or `false`. A list is in brackets.
- A duration is in its canonical form: one integer and the largest unit that gives a whole number. Thus `"60s"` shows as
  `"1m"`, and `"1500ms"` shows as `"1500ms"`.
- A secret shows as `<hidden>`.
- `access.identity.public_keys` shows as a list with the type and the `kid` of each key (11.9).
- A key with the forms E or F shows its own name, without `_env` or `_file`.
- The source is `file` (the value is in the configuration file), `env:<VAR>`, `file:<path>` or `default`. A key that the file omits and that has a default shows with the source `default`.
- The key `clickhouse "<id>".adhoc_columns` is optional and has no default. When the file omits it, no value applies, and the output and the start log have no line for it. No ad hoc filter then applies on that source (4.10c).
- The block `geomap` adds one line after `geomap.max_zoom`: `geomap.img_src = "<value>"  # derived`. The value is the value of the directive `img-src` of 12.8 with the tile source. The line is not a key: a file that sets `img_src` stops the start with `unknown attribute`.
- The block `storage.postgres` adds one line after its last key: `storage.postgres.schema_version = <n>  # derived`. The value `<n>` is the schema number that this binary makes or needs in the database (section 5). The line is not a key: a file that sets `schema_version` stops the start with `unknown attribute`. `print-config` never connects to PostgreSQL, so the line shows the binary and never the database. A file with no PostgreSQL store has no such line.
- The block `alerting.postgres` adds the line `alerting.postgres.schema_version = <n>  # derived` in the same way (29.4a).

Example:

```text
geomap.tile_url = "https://tiles.example.org/osm/{z}/{x}/{y}.png"  # file
geomap.attribution = "Map tiles: example.org"  # file
geomap.max_zoom = 19  # file
geomap.img_src = "'self' data: https://tiles.example.org/osm/"  # derived
```

The complete output for the file of 13.16:

```text
server.listen = "0.0.0.0:8080"  # file
server.ops_listen = "0.0.0.0:9090"  # file
server.history = true  # file
server.export = true  # file
server.query_inspect = false  # default
server.repeat_max_per_panel = 24  # default
server.repeat_max_per_section = 12  # default
server.repeat_max_per_dashboard = 120  # default
server.compress_static = true  # default
server.transform_max_cells = 10000000  # default
server.list_filters_min_dashboards = 6  # default
server.lookup_max_keys = 1000  # default
server.max_connections = 1024  # file
server.idle_timeout = "75s"  # file
server.shutdown_grace = "30s"  # file
server.max_request_bytes = 8388608  # file
server.max_result_memory_bytes = 536870912  # file
log.level = "info"  # file
telemetry.enabled = false  # file
storage.volume "main".path = "/var/lib/hune/dashboards"  # file
storage.volume "main".primary = true  # file
storage.volume "main".rescan_interval = "5s"  # file
storage.volume "main".history_keep = 100  # file
access.mode = "open"  # file
clickhouse "prod".label = "Production"  # file
clickhouse "prod".url = "https://clickhouse:8443"  # file
clickhouse "prod".auth = "password"  # file
clickhouse "prod".user = "hune"  # file
clickhouse "prod".password = <hidden>  # file:/run/secrets/clickhouse/password
clickhouse "prod".database = "analytics"  # file
clickhouse "prod".tls.ca_file = "/run/secrets/clickhouse/ca.pem"  # file
clickhouse "prod".tls.server_name = "clickhouse"  # file
clickhouse "prod".connect_timeout = "5s"  # file
clickhouse "prod".max_execution_time = "1m"  # file
clickhouse "prod".max_result_rows = 100000  # file
clickhouse "prod".max_result_bytes = 33554432  # file
clickhouse "prod".max_query_size = 1048576  # file
clickhouse "prod".max_concurrent = 16  # file
clickhouse "prod".queue_wait = "5s"  # file
alerting.enabled = false  # file
```

Lines of the output for a `postgres` block, for the example of 13.12a:

```text
postgres "metrics".label = "Metrics"  # file
postgres "metrics".host = "hune-pg-ro"  # file
postgres "metrics".port = 5432  # file
postgres "metrics".database = "analytics"  # file
postgres "metrics".user = "hune_ro"  # file:/run/secrets/postgres-metrics/username
postgres "metrics".password = <hidden>  # file:/run/secrets/postgres-metrics/password
postgres "metrics".search_path = "metrics"  # file
postgres "metrics".sslmode = "verify-full"  # file
postgres "metrics".tls.ca_file = "/run/secrets/postgres-metrics-ca/ca.crt"  # file
postgres "metrics".tls.server_name = "hune-pg-ro"  # file
postgres "metrics".connect_timeout = "5s"  # file
postgres "metrics".max_execution_time = "1m"  # file
postgres "metrics".max_result_rows = 100000  # file
postgres "metrics".max_result_bytes = 33554432  # file
postgres "metrics".max_query_size = 1048576  # file
postgres "metrics".max_concurrent = 16  # file
postgres "metrics".queue_wait = "5s"  # file
postgres "metrics".max_concurrent_per_subject = 6  # file
```

Lines of the output for a `mongodb` block, for the example of 13.12b. A list shows in brackets, as in 13.20.

The value of `mongodb "<id>".uri` shows with its secret parts hidden, for each form. The password after the `:` of the user information becomes `<hidden>`. So does the value of each option `tlsCertificateKeyFilePassword`, `proxyPassword` and `authMechanismProperties`. A text with no `://` becomes `<hidden>` in full. The start log and each error of the URI show the same text. No answer of the API holds the URI.

A text with an `@` after its first `?` shows `<hidden>` from `://` to its last `@`. The driver reads a password with an unencoded `?` in another way (8b.4). Hune thus hides all the text before the last `@`.

An error of the key table for this key shows `(value hidden)` in place of the value, as for a secret.

```text
mongodb "events".label = "Events"  # file
mongodb "events".uri = "mongodb://hune_ro:<hidden>@hune-mongo-ro:27017/?authSource=admin&tls=true&tlsCAFile=/run/secrets/mongodb-events-ca/ca.crt"  # file:/run/secrets/mongodb-events/uri
mongodb "events".databases = ["analytics"]  # file
mongodb "events".collections = ["node_load", "node_events"]  # file
mongodb "events".read_preference = "secondaryPreferred"  # file
mongodb "events".connect_timeout = "5s"  # file
mongodb "events".max_execution_time = "1m"  # file
mongodb "events".max_result_rows = 100000  # file
mongodb "events".max_result_bytes = 33554432  # file
mongodb "events".max_query_size = 1048576  # file
mongodb "events".max_concurrent = 16  # file
mongodb "events".queue_wait = "5s"  # file
mongodb "events".max_concurrent_per_subject = 6  # file
```

Lines of the output for a `kafka` block, for the example of 13.12d:

```text
kafka "events".label = "Events"  # file
kafka "events".brokers = ["kafka-0:9093", "kafka-1:9093", "kafka-2:9093"]  # file
kafka "events".tls_mode = "verify-full"  # file
kafka "events".tls.ca_file = "/run/secrets/kafka-events-ca/ca.crt"  # file
kafka "events".sasl_mechanism = "scram-sha-512"  # file
kafka "events".user = "hune_ro"  # file:/run/secrets/kafka-events/username
kafka "events".password = <hidden>  # file:/run/secrets/kafka-events/password
kafka "events".client_id = "hune"  # file
kafka "events".topics = ["orders", "refunds"]  # file
kafka "events".groups = ["billing", "audit"]  # file
kafka "events".isolation = "read_committed"  # file
kafka "events".connect_timeout = "5s"  # file
kafka "events".max_execution_time = "1m"  # file
kafka "events".max_result_rows = 100000  # file
kafka "events".max_result_bytes = 33554432  # file
kafka "events".max_scan_offsets = 1000000  # file
kafka "events".max_fetch_bytes = 268435456  # file
kafka "events".max_batch_bytes = 8388608  # file
kafka "events".max_partitions = 256  # file
kafka "events".max_concurrent = 16  # file
kafka "events".queue_wait = "5s"  # file
kafka "events".max_concurrent_per_subject = 6  # file
```

Lines of the output for a `mysql` block, for the example of 13.12e:

```text
mysql "shop".label = "Shop"  # file
mysql "shop".host = "hune-mysql-ro"  # file
mysql "shop".port = 3306  # file
mysql "shop".database = "shop"  # file
mysql "shop".user = "hune_ro"  # file:/run/secrets/mysql-shop/username
mysql "shop".password = <hidden>  # file:/run/secrets/mysql-shop/password
mysql "shop".auth_plugin = "caching_sha2_password"  # file
mysql "shop".tls_mode = "verify-full"  # file
mysql "shop".tls.ca_file = "/run/secrets/mysql-shop-ca/ca.crt"  # file
mysql "shop".connect_timeout = "5s"  # file
mysql "shop".max_execution_time = "1m"  # file
mysql "shop".max_result_rows = 100000  # file
mysql "shop".max_result_bytes = 33554432  # file
mysql "shop".max_query_size = 1048576  # file
mysql "shop".max_concurrent = 16  # file
mysql "shop".queue_wait = "5s"  # file
mysql "shop".max_concurrent_per_subject = 6  # file
```

Lines of the output for a `redis` block, for the example of 13.12r:

```text
redis "cache".label = "Cache"  # file
redis "cache".host = "keydb"  # file
redis "cache".port = 6379  # file
redis "cache".tls_mode = "verify-full"  # file
redis "cache".tls.ca_file = "/run/secrets/redis-cache-ca/ca.crt"  # file
redis "cache".user = "hune_ro"  # file:/run/secrets/redis-cache/username
redis "cache".password = <hidden>  # file:/run/secrets/redis-cache/password
redis "cache".account_check = "acl"  # file
redis "cache".keys = ["rpc:ban:*", "hb:*"]  # file
redis "cache".redact = ["rpc:token:*"]  # file
redis "cache".connect_timeout = "5s"  # file
redis "cache".max_execution_time = "30s"  # file
redis "cache".max_result_rows = 10000  # file
redis "cache".max_result_bytes = 16777216  # file
redis "cache".max_value_bytes = 1048576  # file
redis "cache".max_scan_steps = 10000  # file
redis "cache".scan_count = 100  # file
redis "cache".max_concurrent = 4  # file
redis "cache".queue_wait = "5s"  # file
redis "cache".max_concurrent_per_subject = 2  # file
```

Lines of the output for the file of 13.17 that show the other sources:

```text
storage.postgres.user = "app"  # file:/run/secrets/pg/username
storage.postgres.password = <hidden>  # file:/run/secrets/pg/password
storage.postgres.schema_lock_timeout = "1m"  # file
storage.postgres.owner.host = "hune-pg-rw"  # file
storage.postgres.owner.port = 5432  # file
storage.postgres.owner.user = "hune_owner"  # file:/run/secrets/pg-owner/username
storage.postgres.owner.password = <hidden>  # file:/run/secrets/pg-owner/password
storage.postgres.owner.statement_timeout = "2m"  # file
storage.postgres.schema_version = 4  # derived
access.identity.public_keys = ["Ed25519 kid=edge-2026-11", "ES256 kid=edge-2026-05"]  # file:/run/secrets/edge/jwks.json
access.pdp.token = <hidden>  # file:/run/secrets/pdp/token
29.10 gives the lines of the blocks `alerting` and `channel` for the file of 13.17.
```

### 13.21 print-reference

```text
hune print-reference --format hcl --profile local
hune print-reference --format hcl --profile distributed
hune print-reference --format markdown
```

- `--format hcl --profile local` writes the file of 13.16, byte for byte.
- `--format hcl --profile distributed` writes the file of 13.17, byte for byte.
- `--format markdown` writes the reference document `docs/configuration-reference.md`. It has one table for each block,
  with the columns of 13.8 to 13.12r, 29.4 and 29.5 and the description of each key.
- Both options are necessary where they apply. An absent or unknown value stops the command with the exit code 2.
- The command reads no configuration file and no environment variable.

All three outputs come from the key table in the code. The CI job `policy` fails when the committed
`docs/configuration-reference.md` differs from the output. Both HCL outputs have `telemetry.enabled = false`, so they pass the checks in each build
(13.9). A unit test checks each HCL output with the checks of
`check-config`. Its test environment gives each file that the output names. The compose files of section 17 start
from these two files.

### 13.22 The start log

After the checks pass, `serve` writes these lines, in this order, before any other line (14.6):

1. `server.config`: the field `config` is a JSON object with one member for each line of `print-config`. The member
   name is the key path. A text, a duration and `<hidden>` are JSON strings. An integer is a JSON number. A boolean is a
   JSON boolean, and a list is a JSON array.
2. `server.config.sources`: the field `sources` is a JSON object with one member for each key whose source is not
   `file`. The value is the source, for example `"file:/run/secrets/clickhouse/password"`. A key that the file omits and that has a default shows with the source `default`. The derived lines `geomap.img_src` and `storage.postgres.schema_version` of 13.20 have the source `derived`.
3. One `config.warning` line for each warning of 13.15.

An example of the second line, for the file of 13.16:

```json
{"ts":"2026-11-09T10:15:30.123Z","level":"info","event":"server.config.sources","sources":{"server.query_inspect":"default","server.repeat_max_per_panel":"default","server.repeat_max_per_section":"default","server.repeat_max_per_dashboard":"default","server.compress_static":"default","server.transform_max_cells":"default","server.list_filters_min_dashboards":"default","server.lookup_max_keys":"default","clickhouse \"prod\".password":"file:/run/secrets/clickhouse/password"}}
```

Before the checks pass, the log configuration is not known. `serve` then writes each error on the standard error in the
form of 13.14, not in JSON, and exits with 1.

### 13.23 The environment rule

Hune reads no environment variable that the file does not name. These are the rules of the code:

- The first statement of `main` calls `CapturedEnvironment::capture_and_clear()` of `hclconf`, before any other thread
  starts. It copies the environment, then removes each variable from the process.
- The engine reads the variables that `_env` attributes name from this copy, at start, one time.
- The process keeps only `SSL_CERT_FILE` and `SSL_CERT_DIR`, because `hclconf` keeps them for a TLS
  library. No crate of Hune reads them: Hune uses no system CA store (12.14). An `_env` attribute cannot name them.
- No crate reads a proxy variable. Hune has no `reqwest`, and its HTTP clients use no proxy.
- No crate reads `RUST_LOG`: the log filter comes from `log.level` only. No crate reads an `OTEL_*` variable: Hune has
  its own OTLP exporter (14.9).
- The job `policy` searches the sources for the pattern `env::(var|var_os|vars|vars_os|set_var|remove_var)\b`. It
  permits a match only in `crates/hclconf/src/env.rs`, in the tests and in each `build.rs`. The tests and `build.rs`
  are not code of the binary.
- The crate `mongodb` is a local copy with no environment read (8b.2). The original reads the variables of
  the platforms (for example `AWS_REGION`, `K_SERVICE` and `VERCEL`), `KUBERNETES_SERVICE_HOST` and the file
  `/.dockerenv` to fill the metadata of `hello`. The job `policy` searches the copy and `crates/` for each read. The list
  of the reads that this check accepts is empty (16.18).
- The Kafka client is code of Hune. It reads no environment variable, no client property file and no JAAS file (8c.4). The crates of
  its decompressors (the feature `kafka-codecs`) read no environment variable. A search of their sources found none: `miniz_oxide`,
  `adler2`, `snap`, `lz4_flex`, `twox-hash` and `ruzstd`. The only read is the build script of `snap`, which reads `OUT_DIR` at build time.
- The MySQL client is code of Hune. It reads no environment variable, no option file (`my.cnf`, `.my.cnf`) and no login path file (`.mylogin.cnf`) (8e.4). It adds no crate.
- The Redis client is code of Hune, with no crate. It reads no environment variable, no URL of a client and no file of a client (8f.4). It reads no `REDIS_URL`, no `REDISCLI_AUTH` and no `REDISCLI_HISTFILE`.
- The clients of the alert channels (section 28) read no environment variable and use no proxy. A channel with TLS trusts only the CA file `alerting.ca_file` (12.14, 28.2).

The audit of the dependency tree of the binary found reads in other crates. Hune does not change these crates. Each
read sees an empty environment, because `main` clears the environment first. The result is short:

- `tokio` reads `TOKIO_WORKER_THREADS` only when the builder has no worker count. Hune sets the count. `tokio` also
  reads `TOKIO_UNSTABLE_SHARDED_BLOCKING_QUEUE` in each runtime builder. The variable selects the queue type of the pool of `spawn_blocking` calls.
- `rustls` reads `SSLKEYLOGFILE` in the type `KeyLogFile` only. No crate of the tree builds this type.
- `deadpool-postgres` (function `get_pg_config`), `hyper-util` (feature `client-proxy`, off) and `whoami` (locale and
  desktop functions) read variables in code that Hune does not call.
- A build script or a procedural macro reads the variables of `cargo` and `rustc` at build time. It does not run in the binary.
- The standard library reads `RUST_BACKTRACE` and `RUST_MIN_STACK`. The system resolver reads the files `/etc/hosts` and
  `/etc/resolv.conf` when a `host` is a name. These files are not variables.

These variables thus have no effect: `RUST_LOG`, `RUST_BACKTRACE`, each `OTEL_*` variable, `HTTP_PROXY`, `HTTPS_PROXY`,
`ALL_PROXY`, `NO_PROXY` (in each case), `SSL_CERT_FILE`, `SSL_CERT_DIR`, each `PG*` variable of libpq, `TZ`, and each
`HUNE_*` variable. Each `MYSQL_*` variable has no effect too. A file can still name any of them with `_env`, except `SSL_CERT_FILE` and `SSL_CERT_DIR`. Example:
`otlp_endpoint_env = "OTEL_EXPORTER_OTLP_ENDPOINT"`.

### 13.24 The test of the environment rule

The CI job `api` runs the test `environment_has_no_effect` with a compose file of the test (section 16). The test has
four parts. Each part runs from the milestone that gives the features that it needs (section 18):

| Part | From | Configuration of `serve` | Rows of the table below |
|---|---|---|---|
| 1 | M2 | Mode `open`, `telemetry.enabled = false`, `log.level = "info"` | `RUST_LOG`, the proxy variables, `SSL_CERT_*` (link to ClickHouse), `PG*`, `TZ`, `HUNE_LOG_LEVEL` |
| 2 | M6 | Mode `authzen` with the `fake-pdp` of ProcurAuth, `telemetry.enabled = false` | The proxy variables and `SSL_CERT_*` (link to the PDP) |
| 3 | M7 | Mode `open`, `telemetry.enabled = true` with collector A | The `OTEL_*` variables |
| 4 | The alert module (Part 9) | Mode `open`, the PostgreSQL store as the primary store, `alerting.enabled = true` with one `webhook` channel to a fake receiver | The proxy variables and `SSL_CERT_*` (the test send of 28.10) |

Each part has these steps:

1. Start a fake proxy at `127.0.0.3:3128` and a ClickHouse container. Part 2 also starts the `fake-pdp`. Part 3 also
   starts a fake OTLP collector A at the address of the test file, and a fake collector B at `127.0.0.2:4318`.
2. Run `hune print-config` with an empty environment. Keep the output.
3. Run `hune print-config` again with the bad variables of the table below. The output MUST be byte-equal to the output
   of step 2.
4. Run `hune serve` with the bad variables and the configuration of the part.
5. Send one panel query, then stop Hune.
6. Check the rows of the part in the table below.

| Bad variable | Value | Check | Part |
|---|---|---|---|
| `RUST_LOG` | `trace` | No log line has the level `debug`. | 1 |
| `OTEL_EXPORTER_OTLP_ENDPOINT`, `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT` | `http://127.0.0.2:4318` | Collector B gets no connection. Collector A gets the spans. | 3 |
| `OTEL_SERVICE_NAME`, `OTEL_RESOURCE_ATTRIBUTES` | `wrong`, `service.name=wrong` | Each span has `service.name = "hune"`. | 3 |
| `OTEL_SDK_DISABLED`, `OTEL_TRACES_SAMPLER` | `true`, `always_off` | Collector A gets the spans. | 3 |
| `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`, `NO_PROXY` and their lower case forms | `http://127.0.0.3:3128`, `*` | The proxy gets no connection. | 1, 2, 4 |
| `SSL_CERT_FILE`, `SSL_CERT_DIR` | `/nonexistent` | The TLS links to ClickHouse (part 1), to the PDP (part 2) and to the channel (part 4) succeed. They use the CA files of the configuration. | 1, 2, 4 |
| `PGHOST`, `PGPASSWORD`, `PGSSLMODE`, `PGOPTIONS`, `PGSERVICE`, `PGPASSFILE`, `PGSSLROOTCERT` | `127.0.0.4`, `wrong`, `disable`, `-c default_transaction_read_only=off`, `x`, `/nonexistent`, `/nonexistent` | No effect on a PostgreSQL run of the same test. No effect on a `postgres` source from the milestone PG: it connects to its own `host`, and its session keeps `default_transaction_read_only = on` (8a.4). | 1 |
| `MONGODB_URI`, `MONGODB_HOST`, `MONGODB_USER`, `MONGODB_PASSWORD`, `MONGODB_TLS`, `MONGODB_AUTH_MECHANISM`, `MONGODB_READ_PREFERENCE`, `MONGOSH_HOME` | `mongodb://127.0.0.4:27017/?tls=false&authMechanism=PLAIN`, `127.0.0.4`, `wrong`, `wrong`, `false`, `PLAIN`, `primary`, `/nonexistent` | No effect on a `mongodb` source: it connects with the `uri` of its block only (8b.4). | 1 |
| `KAFKA_OPTS`, `KAFKA_BOOTSTRAP_SERVERS`, `KAFKA_SASL_JAAS_CONFIG`, `KAFKA_HEAP_OPTS`, `RPK_BROKERS`, `RPK_USER`, `RPK_PASS`, `RPK_TLS_ENABLED`, `REDPANDA_BROKERS` | `-Djava.security.auth.login.config=/nonexistent`, `127.0.0.4:9092`, `wrong`, `-Xmx1m`, `127.0.0.4:9092`, `wrong`, `wrong`, `false`, `127.0.0.4:9092` | No effect on a `kafka` source: it connects to its own `brokers`, with its own TLS and its own SASL mechanism (8c.4). | 1 |
| `MYSQL_PWD`, `MYSQL_HOST`, `MYSQL_TCP_PORT`, `MYSQL_UNIX_PORT`, `MYSQL_TEST_LOGIN_FILE`, `MARIADB_HOST` | `wrong`, `127.0.0.4`, `1`, `/nonexistent`, `/nonexistent`, `127.0.0.4` | No effect on a `mysql` source: it connects to its own `host` and `port`, with its own TLS and its own plugin (8e.4). | 1 |
| `REDIS_URL`, `REDIS_HOST`, `REDIS_PORT`, `REDIS_PASSWORD`, `REDISCLI_AUTH`, `VALKEYCLI_AUTH` | `redis://127.0.0.4:6379`, `127.0.0.4`, `6380`, `wrong`, `wrong`, `wrong` | No effect on a `redis` source: it connects to its own `host` and `port`, with its own TLS and its own login (8f.4). | 1 |
| `TZ` | `Pacific/Kiritimati` | Each `ts` ends with `Z` and is UTC. | 1 |
| `HUNE_LOG_LEVEL` | `debug` | No log line has the level `debug`. | 1 |

### 13.25 Limits of the files and of the error list

| Item | Limit |
|---|---|
| The configuration file | 1048576 bytes; a regular file; UTF-8; no byte order mark |
| Nested brackets, braces and parentheses | 32 |
| An integer in the file | at most 18446744073709551615 (then its range applies) |
| The content of a `_file` value | 65536 bytes; UTF-8; no byte order mark; one last line end removed |
| The value of an `_env` variable | UTF-8; no space or line end at its start or end |
| A CA file | 1048576 bytes; 1 to 64 certificates |
| `access.identity.public_keys` | 16 keys; 4096 bytes of base64 text for each PEM block |
| Errors for one key | 10, then one line `and <n> more errors` |
| Errors in one list | 100, then one line `and <n> more errors` |

### 13.26 A change of the configuration

Hune has no reload: no signal and no route reads the file again. To change a value, do these steps:

1. Edit the file.
2. Run `hune check-config --config <path>` with the binary of the instance. Correct each error.
3. Restart the instance. In the distributed case, restart one instance at a time and wait for `/readyz`.

A new version of Hune can add, remove or rename keys. The closed schema then stops the start of an old file. The
`CHANGELOG.md` of each release lists each change of a key. Before an upgrade, run `check-config` of the new binary on the
current file (14.18).

## 14. Observability and operation

### 14.1 Principles

- Two listeners: `server.listen` serves the pages and the API. `server.ops_listen` serves the probes and the metrics.
- Logs are JSON lines on the standard output, each with the field `event`.
- Metrics use the Prometheus text format and the prefix `hune_`. They are only on `server.ops_listen`.
- Traces go to an OTLP collector when the block `telemetry` enables them (14.9). Hune has its own small
  exporter.
- The durable audit is the history of the store. Hune writes it before the effect (14.11).
- Each queue and each pool is bounded. Each refusal is an explicit answer (14.14).

### 14.2 The two listeners

| Property | `server.listen` | `server.ops_listen` |
|---|---|---|
| Routes | The pages, the static files, the API and the ProcurAuth routes of section 6, from the root `/`. A proxy can publish them under one or more path prefixes (12.6a). | `GET` and `HEAD` of `/livez`, `/readyz` and `/metrics`. No path prefix. |
| Token in the mode `authzen` | On each route except the action document (11.29). | None. |
| Clients | The proxy or the edge. | The container platform and the monitoring. |
| Limits | 12.16. | 64 connections, 10 s to read the headers, no body. |
| Log line `http.request`, metrics `hune_http_*`, spans | Yes. | No. |
| Headers | 12.8. | `Cache-Control: no-store` and `X-Content-Type-Options: nosniff`. |
| During a stop | Closes at step 3 of 14.13. | Stays open until the exit. |

On `server.ops_listen`, another method gets 405 and another path gets 404. A request with a body gets 400. Both
listeners use plain HTTP: the proxy terminates TLS (12.6).

The two addresses must not overlap (13.14, C9). A bind error stops the start with the exit code 1 and the log line
`server.start_failed`, which names the address.

### 14.3 The probe /livez

- `GET /livez` answers 200 with the body `{"status":"live"}` and `Content-Type: application/json` (6.26).
- It answers from the bind of `server.ops_listen` to the exit of the process.
- It checks no dependency. A failure means a process that does not serve. A restart can help.

### 14.4 The probe /readyz

`GET /readyz` follows these rules:

1. It answers 503 during the schema work and the open of the store (steps 6 and 7 of 14.12). It also answers 503
   before the first complete load of the catalog.
2. It answers 200 after the first complete load, while the process does not stop.
3. It answers 503 from the signal of a stop (14.13).
4. After the first load, a down PostgreSQL, volume, source of any kind or PDP never makes it answer 503.

Rule 4 prevents a full outage. A readiness that fails on each instance at the same time removes all of them. But the
catalog in memory can still serve the dashboards.

The schema is the one exception to rule 4. The process stops with the exit code 1 in two cases (14.12). The schema of
the database leaves the window of the binary, or the table `hune_schema` is gone. The platform then starts the pod again.

The body is JSON with `Content-Type: application/json`. Example:

```json
{"ready": true, "stopping": false, "catalog_loaded": true,
 "store": {"backend": "postgres", "state": "up", "catalog_age_seconds": 3},
 "sources": {"prod": "up", "preprod": "down"},
 "pdp": "up", "alerting": "leader"}
```

| Member | Values |
|---|---|
| `ready` | `true` when the status is 200. |
| `stopping` | `true` from the signal of a stop. |
| `catalog_loaded` | `true` after the first complete load. |
| `store.backend` | `volume` or `postgres`. |
| `store.state` | `up` when the last poll or scan succeeded, else `down`. |
| `store.catalog_age_seconds` | The whole seconds since the last poll or scan that succeeded. |
| `sources.<id>` | `up` or `down` from the last ping of section 8, 8a, 8b or 8c, or `unknown` before the first ping. |
| `pdp` | `none` in the mode `open`. `unknown` before the first request to the PDP. `up` or `down` from the last request. |
| `alerting` | `off` with `alerting.enabled = false`. Else `leader`, `follower` or `paused` (26.16). It never changes the status. |

The members after `catalog_loaded` are for people. They never change the status after the first load.

An example for Kubernetes, with `server.shutdown_grace = "30s"`, the drain of 14.13 and
`storage.postgres.schema_lock_timeout = "60s"`:

```yaml
livenessProbe:  { httpGet: { path: /livez,  port: 9090 }, periodSeconds: 10, timeoutSeconds: 3, failureThreshold: 3 }
readinessProbe: { httpGet: { path: /readyz, port: 9090 }, periodSeconds: 5,  timeoutSeconds: 3, failureThreshold: 1 }
startupProbe:   { httpGet: { path: /readyz, port: 9090 }, periodSeconds: 5,  timeoutSeconds: 3, failureThreshold: 36 }
terminationGracePeriodSeconds: 40
```

The startup probe uses `/readyz`, not `/livez`. `/livez` answers 200 from the bind of the ops listener, so it cannot see
the schema work. The liveness probe starts only after the startup probe succeeds. Thus it never stops a pod during the
schema work.

Make the startup budget longer than `schema_lock_timeout` plus the time of the longest schema step. The budget of the
example is 36 x 5 s = 180 s. It covers a lock wait of 60 s and a step of less than 2 minutes. When the budget ends before
`/readyz` answers 200, the platform stops the container and starts it again.

A blocker can hold a lock longer than the budget, for example a long transaction of another session. The platform then
restarts the pod, and each restart is one more attempt. The owner session ends at once when the process ends: the
server notices the closed connection at its next check, within seconds.

### 14.5 The subcommand health

```text
hune health --config <path>
```

- It checks the file with the rules of section 13, but it reads no `_env` and no `_file` value (13.18).
- It sends `GET /livez` to `server.ops_listen`. A wildcard host becomes the loopback address of the same family
  (`127.0.0.1` or `::1`).
- One deadline of 2 s covers the connection and the answer.
- It exits with 0 when the status is 200. It exits with 1 for another status, no answer or a configuration error. It
  exits with 2 for a bad command line.
- It writes nothing when it succeeds, and one line on the standard error when it fails.

The image has no `curl`. Its health check is `["/hune", "health", "--config", "/etc/hune/config.hcl"]` with an interval
of 10 s, a timeout of 3 s and 3 retries (section 17).

### 14.6 The log format

- `serve` writes one JSON object for each line, in UTF-8, on the standard output. The other subcommands follow 13.19 to
  13.21 and section 4, 5 and 15.
- Each line has `ts`, `level` and `event` first. `ts` is the time in UTC, in RFC 3339 form with milliseconds and `Z`,
  for example `2026-11-09T10:15:30.123Z`. `level` is `error`, `warn`, `info` or `debug`.
- A line that belongs to a request also has `request_id`. When telemetry is on, it also has `trace_id` and `span_id`.
- The other fields of each event are in 14.7. A field without a value is `null`.
- `log.level` sets the lowest level that Hune writes. The order is `debug`, `info`, `warn`, `error`.
- A line has 16 KiB at most. Hune cuts a longer text field, adds `...` to it, and adds the field `truncated` with the
  value `true`.
- The writes to the standard output block the writer. The container runtime reads the output.

The request id:

- When the request has `X-Request-Id` with 1 to 128 characters of `A-Z a-z 0-9 . _ : -`, Hune keeps it.
- Else Hune makes one: 32 lower-case hexadecimal characters from the random source of the system.
- Hune sends it in the answer header `X-Request-Id`, to ClickHouse in `log_comment` (section 8), and to the PDP in
  `X-Request-ID` (11.12).

### 14.7 The log events

This is the complete list of the log events of Hune, with the events of the alert module in 26.19. `serve` writes each event. Each event has the fields of 14.6 and
the fields of this table.

| Event | Level | When | Fields |
|---|---|---|---|
| `server.config` | info | At start, after the checks (13.22). | `config` |
| `server.config.sources` | info | At start (13.22). | `sources` |
| `config.warning` | warn | At start, one line for each warning (13.15). | `key`, `message` |
| `server.listening` | info | `server.listen` is bound (step 10 of 14.12). | `listen`, `ops_listen`, `version`, `commit`, `access_mode`, `storage_backend` |
| `server.start_failed` | error | A start check fails after the log configuration is known (14.12). | `step`, `error` |
| `store.loaded` | info | The first complete load of the catalog, and each later complete load. | `backend`, `folders`, `dashboards`, `alerts`, `invalid`, `ignored`, `elapsed_ms` |
| `server.ready` | info | `/readyz` answers 200 for the first time. | `elapsed_ms` (from the start of the process) |
| `server.stopping` | info | A signal of stop, or a poll that finds a schema that the binary must not use. | `signal` (the name of the signal, or `store.schema.refused`), `in_flight` |
| `server.stopped` | info | Just before the exit with 0. | `elapsed_ms` (from the signal) |
| `server.shutdown_timeout` | error | The grace ends with requests in flight (14.13). | `in_flight` |
| `server.signal_again` | error | A second signal during a stop. | `signal` |
| `http.request` | info | Each answer of `server.listen`. | `request_id`, `method`, `route`, `status`, `code`, `duration_ms`, `request_bytes`, `response_bytes`, `subject`, `client` |
| `query.run` | info | The end of each query to a source. | `request_id`, `kind` (`panel`, `options`, `annotation`, `preview`, `alert`, `alert_dry_run`), `subject`, `uid`, `panel`, `ref`, `lookup`, `variable`, `annotation`, `source`, `source_kind`, `query_id`, `sql_sha256`, `queue_ms`, `duration_ms`, `rows`, `bytes`, `status`, `outcome`, `code`, `clickhouse_code`, `sqlstate`, `mongo_code`, `kafka_code`, `prometheus_error_type`, `mysql_code`, `redis_code`, `max_result_rows`, `max_execution_time_s`, `ceiling` |
| `query.adhoc` | info | A panel query with the filters of an `adhoc` variable (7.7a), before the query runs. | `request_id`, `uid`, `panel`, `ref`, `source`, `variable`, `count`, `keys` |
| `source.down` | warn | The ping of a source changes to a failure (section 8, 8a, 8b, 8c, 8d, 8e, 8f). | `source`, `source_kind`, `error` |
| `source.up` | info | The ping of a source changes to a success. | `source`, `source_kind`, `down_seconds` |
| `source.misconfigured` | error | The state of a source changes to `misconfigured` (8.11): `readonly` is not 2, the login failed, the certificate check failed, or a key is above a constraint of the profile. For a PostgreSQL source (8a.12): a mandatory check fails, the login failed, the certificate check failed, or the server refused a startup parameter. For a MongoDB source (8b.12): a mandatory check fails, the login failed or the certificate check failed. For a Kafka source (8c.13): a mandatory check fails, the login failed, the certificate check failed, or an answer named a broker that `brokers` does not hold. For a Prometheus source (8d.11): a check P0 to P2 fails, the credential is refused, or the certificate check failed. For a MySQL source (8e.13): a mandatory check fails, the login failed, the certificate check failed, or the server refused the plugin, TLS or the session statement. For a Redis source (8f.13): a mandatory check fails, the login failed, the certificate check failed, or a reply named another server (`MOVED`, `ASK`). | `source`, `source_kind`, `reason`, `clickhouse_code`, `sqlstate`, `mongo_code`, `kafka_code`, `prometheus_error_type`, `mysql_code`, `redis_code` |
| `source.advice` | warn | An advice check of 8a.12 fails on a PostgreSQL source, an advice check of 8b.12 fails on a MongoDB source, an advice check of 8c.13 fails on a Kafka source, or an advice check of 8e.13 fails on a MySQL source, or the advice check A1 of 8f.13 fails on a Redis source. One line for each change. | `source`, `check`, `names` (at most 5) |
| `source.version_unsupported` | warn | The version of a source is below the oldest supported release (8.13, 8a.14, 8b.14). One line for each change. | `source`, `source_kind`, `version` |
| `store.document_invalid` | warn | A document fails the closed parse (section 4). | `kind` (`dashboard` or `alert`), `uid`, `folder`, `errors` (at most 20 objects with `pointer` and `message`) |
| `store.entry_ignored` | warn | The scan of the volume ignores an entry (section 5). | `path` (relative to the root), `reason` |
| `store.sync_failed` | warn | The poll or the scan changes to a failure. | `backend`, `error` |
| `store.sync_recovered` | info | The poll or the scan changes back to a success. | `backend`, `down_seconds` |
| `store.lock_unsupported` | warn | The file system of the volume has no `flock`, and the writer continues (section 5). | `path`, `errno` |
| `store.query_failed` | warn | PostgreSQL gives a SQLSTATE that section 5 does not map. | `request_id`, `op`, `sqlstate` |
| `store.schema.plan` | info | In the transaction of the schema work, after the checks and before the first change (14.12). A run that a check refuses, and a wait for the lock, write no plan. | `from` (the schema number that the work read under the lock, 0 when none), `to` (the number of the binary), `min_reader`, `steps` (the schema numbers of the steps to apply, separated by commas, and empty when none), `wal_lsn` (the result of `pg_current_wal_lsn()` at this moment) |
| `store.schema.database_created` | info | The schema work made the database, which did not exist (5.28, step 1). One line, before the plan. | `block`, `database` |
| `store.schema.created` | info | The schema work made the full schema in an empty database. One line, after the commit. | `from` (0), `to`, `min_reader`, `duration_ms` |
| `store.schema.migrated` | info | The schema work applied one step. One line for each step, after the commit. | `from` (the number before the step; the first line has the locked number), `to`, `step`, `duration_ms` |
| `store.schema.current` | info | The schema work changed nothing: the schema has the number of the binary, or a higher number inside the window. | `from` (the number in the database), `to` (the same number), `min_reader`, `binary` (the number of the binary), `duration_ms` |
| `store.schema.waiting` | warn | The schema work cannot go on and tries again (14.12). One line for each change of cause: the same SQLSTATE and the same message are one cause. | `reason` (the full message, with the key and the text of the SQLSTATE), `sqlstate` (or `null`) |
| `store.schema.refused` | error | The schema work or a poll finds a schema that the binary must not use. At start, `server.start_failed` follows and the exit code is 1. At run time, `server.stopping` and `server.stopped` follow and the exit code is 1. | `key`, `reason` |
| `dashboard.changed` | info | After each change of a dashboard (14.11). | `request_id`, `action`, `uid`, `folder`, `from_folder`, `version`, `etag_before`, `etag_after`, `subject`, `save_id`, `bytes` |
| `folder.changed` | info | After each change of a folder. | `request_id`, `action` (`create`, `rename`, `delete`), `folder`, `subject` |
| `access.unauthenticated` | info | Hune refuses a token (11.8). | `request_id`, `method`, `route`, `reason` |
| `access.no_rule` | error | A route has no line in 11.21. | `request_id`, `method`, `route` |
| `access.prepass_mismatch` | error | A source of a valid document, or a channel of a valid alert, is not in the questions of its create or save, or the pre-pass could not read a document that passed the validation (11.21). Hune answers 500 and writes nothing. | `request_id`, `route`, `uid`, `readable`, `missing` (the source ids that the decision did not ask) |
| `access.decision` | info | Each question that the PDP answers. | `request_id`, `subject`, `owner`, `action`, `resource`, `match`, `decision`, `reason`, `ceilings`, `duration_ms` |
| `access.pdp_failed` | warn | A request to the PDP gets no answer in time, a connection error, a status that 11.12 does not accept, or no permit of the pool (11.28). | `request_id`, `questions`, `error` |
| `access.pdp_credential_refused` | error | The PDP answers 401 or 403. | `request_id`, `status` |
| `access.pdp_invalid_answer` | error | An answer with the status 200 is not a valid answer or not valid metadata (11.24, 11.28). | `request_id`, `detail` |
| `access.ceiling_unenforceable` | warn | A `true` answer has a ceiling that the action does not list. The line also comes for a ceiling of `source.query` at a create, a save or a restore of an alert (27.7). | `request_id`, `action`, `ceiling` |
| `access.ceiling_refused` | info | A query is above a ceiling (11.24). | `request_id`, `subject`, `action`, `ceiling`, `limit`, `uid`, `source` |
| `access.options` | info | A request to the options route. | `request_id`, `subject`, `type`, `parent`, `items`, `questions` |
| `telemetry.export_failed` | warn | The OTLP export changes to a failure. | `error`, `dropped` |
| `telemetry.export_recovered` | info | The OTLP export changes back to a success. | `dropped` |

The field `annotation` of `query.run` is the index of the annotation. It is `null` for another kind of query. The log line never holds the title, the text or a tag of a mark.

The field `keys` of `query.adhoc` is the list of the configured columns of the filters, in the order of the request. The field `count` is their number. The line never holds a value or an operator of a filter (7.7a).

The field `sql_sha256` of `query.run` is the SHA-256 of the expanded SQL. This SQL holds the values of the text form of 7.6 and the values of the ad hoc filters. Thus the hash is a fingerprint of these values. A person with the log and the stored SQL can test a guessed value offline. Keep the log of Hune with the access control and the retention of `system.query_log` (12.15).

- `ref` in `query.run` is the ref of the query, when the request of a panel has a `ref` (6.20). It is `null` for another request, as 14.6 says. The line never holds a value of a variable or the SQL.
- `lookup` in `query.run` is `true` for the query of a lookup (4.25b, 7.97), and `false` for each other query. A request for a query with a lookup writes two lines, one for each part, each with its own `query_id`. The line never holds a key.
- For the kind `alert`, the fields `request_id` and `subject` of `query.run` are `null`, and `ref` is the ref of the alert query. A query that Hune drops in an alert run has the outcome `cancelled` and the status 499 (24.3, 24.4).

Rules for the fields:

- `route` is the route template with the method, for example `PUT /api/dashboards/{uid}`. A request that matches no
  route has `unmatched`.
- `code` is the error code of section 6, or `null` for a status below 400.
- `subject` is the claim `sub` in the mode `authzen`, and `-` in the mode `open` or before the token check.
- `client` is the address of the TCP peer. Hune does not read `X-Forwarded-For`.
- `resource` is the text form of a chain (11.16), for example `service:dashboards/folder:transit/dashboard:score`.
- `ceiling` in `query.run` is `true` when a ceiling lowered a limit of the query.
- `source_kind` is `clickhouse`, `postgres`, `mongodb`, `kafka`, `prometheus`, `mysql` or `redis`. Of the fields `clickhouse_code`, `sqlstate`, `mongo_code`, `kafka_code`, `prometheus_error_type`, `mysql_code` and `redis_code`, only the one of the kind of the source can be other than `null`.
- For a Prometheus source, `reason` of `source.misconfigured` is the check of 8d.11 and its first name, for example `P2: web.enable-admin-api`. For a MySQL source, `reason` of `source.misconfigured` is the check of 8e.13 and its detail, for example `M1: line 2`. It never holds the text of a grant. For a Redis source, `reason` of `source.misconfigured` is the check of 8f.13 and its first rule, for example `R1: +@all`. For a Kafka source, `reason` of `source.misconfigured` is the check of 8c.13 and its first names, for example `K2: orders`. For a PostgreSQL source, `reason` of `source.misconfigured` is the check of 8a.12 and its first names, for example `R4: metrics.node_load`.
- `status` in `query.run` is the HTTP status of the answer, or 499 when the client closed the connection before the
  answer (8.9). `outcome` is `ok`, `timeout`, `limit`, `ceiling`, `sql_error`, `unavailable` or `cancelled`: the
  values of the label `status` of `hune_query_duration_seconds` (14.8).
- A query that never reaches ClickHouse writes no `query.run` line: a refusal of the admission or a `misconfigured`
  source (section 8). The line `http.request` and the metrics count it.
- The `action` of `dashboard.changed` is a version kind of 5.2: `create`, `save`, `restore`, `move`, `delete`,
  `import`, `external` or `migrate`. An external change (section 5) has `subject = "-"` and `request_id = null`. The line `alert.changed` follows the same rules, with a kind of 22.15 or `external` (26.19).
- Only the process that writes a change writes its `dashboard.changed` line. A poll of PostgreSQL that finds the change
  of another instance writes no line. On the volume, a scan that finds a change made outside Hune writes the line with
  `action = "external"`.
- An event "changes to" is written one time for each change of state, not at each try.
- Each event `store.schema.*` has the field `block`: `storage.postgres`, or `alerting.postgres` for the state database of 26.1a.
- The events `store.schema.*` never hold the DETAIL of a PostgreSQL error. `reason` holds the message and the SQLSTATE
  only. `key` is the configuration key that the message names, for example `storage.postgres.owner.user`.

### 14.8 The metrics

`GET /metrics` on `server.ops_listen` gives the metrics in the Prometheus text format 0.0.4, with
`Content-Type: text/plain; version=0.0.4; charset=utf-8`.

| Metric | Type | Labels | Meaning |
|---|---|---|---|
| `hune_build_info` | gauge, always 1 | `version`, `commit` | The build. |
| `hune_start_time_seconds` | gauge | none | The Unix time of the start. |
| `hune_ready` | gauge | none | 1 when `/readyz` answers 200. |
| `hune_stopping` | gauge | none | 1 from the signal of a stop. |
| `hune_http_requests_total` | counter | `route`, `status` | The answers of `server.listen`. |
| `hune_http_request_duration_seconds` | histogram | `route` | The time from the first byte of the request to the last byte of the answer. |
| `hune_http_in_flight` | gauge | none | The requests that Hune works on now. |
| `hune_http_refused_total` | counter | `reason` | The refusals before the route (12.16). |
| `hune_query_duration_seconds` | histogram | `source`, `status` | The time of a query, from its admission to the end of its frame. |
| `hune_query_rows_total` | counter | `source` | The rows of the results. |
| `hune_query_response_bytes_total` | counter | `source` | The bytes that the source sent. For a PostgreSQL source, the count of 8a.6. |
| `hune_source_in_flight` | gauge | `source` | The queries that run now on the source. |
| `hune_source_queue_wait_seconds` | histogram | `source` | The wait for a place (12.16). |
| `hune_source_refused_total` | counter | `source`, `reason` | The queries that got `source_busy`. |
| `hune_source_up` | gauge | `source` | 1 when the last ping succeeded. |
| `hune_result_memory_reserved_bytes` | gauge | none | The bytes that the queries in flight reserve. |
| `hune_store_operation_duration_seconds` | histogram | `backend`, `op` | The time of an operation of the store. |
| `hune_store_operations_total` | counter | `backend`, `op`, `status` | The operations of the store. |
| `hune_store_conflicts_total` | counter | none | The saves that got `409 conflict`. |
| `hune_store_poll_changes_total` | counter | none | The documents that a poll or a scan found changed. |
| `hune_store_up` | gauge | none | 1 when the last poll or scan succeeded. |
| `hune_store_catalog_age_seconds` | gauge | none | The seconds since the last poll or scan that succeeded. |
| `hune_documents` | gauge | `state` | The dashboards of the catalog. `hune_alert_alerts` counts the alerts (26.20). |
| `hune_pdp_requests_total` | counter | `result` | The requests to the PDP. Always 0 in the mode `open`. |
| `hune_pdp_duration_seconds` | histogram | none | The time of one request to the PDP. |
| `hune_pdp_questions_total` | counter | `decision` | The questions that the PDP answered. |
| `hune_pdp_cache_hits_total` | counter | none | The questions that a kept answer served (11.27). |
| `hune_pdp_pool_in_use` | gauge | none | The permits of the pool in use (11.13). |
| `hune_telemetry_dropped_spans_total` | counter | none | The spans that the exporter dropped (14.9). |
| `hune_alert_*` | as 26.20 | as 26.20 | The metrics of the alert module. 26.20 gives each metric, its labels and their values. |

The values of the labels:

| Label | Values |
|---|---|
| `route` | The route templates of section 6 and of section 30 with the method, `GET /static/*`, `GET /d/*`, `GET /`, `GET /alerts`, and `unmatched`. |
| `status` of `hune_http_requests_total` | The HTTP status code, three digits. |
| `reason` of `hune_http_refused_total` | `max_connections`, `header_timeout`, `body_timeout`, `uri_too_long`, `headers_too_large`, `payload_too_large`, `cross_site_request`, `unsupported_media_type` |
| `source` | The labels of the `clickhouse`, `postgres`, `mongodb`, `kafka`, `prometheus`, `mysql` and `redis` blocks (64 at most in all). |
| `status` of `hune_query_duration_seconds` | `ok`, `timeout`, `limit`, `ceiling`, `sql_error`, `unavailable`, `cancelled` |
| `reason` of `hune_source_refused_total` | `queue_wait`, `per_subject`, `memory` |
| `backend` | `volume`, `postgres` |
| `op` | The operations of the `Store` trait (5.3): `load`, `poll`, `get`, `create`, `save`, `move_to`, `delete`, `restore`, `history`, `version`, `create_folder`, `rename_folder`, `delete_folder`, `export`, `import` |
| `status` of `hune_store_operations_total` | `ok`, `conflict`, `unavailable`, `full`, `invalid` |
| `state` | `valid`, `invalid`, `ignored` |
| `result` | `ok`, `timeout`, `transport`, `status`, `invalid`, `pool_busy` |
| `decision` | `true`, `false` |

The buckets of the histograms, in seconds:

| Histograms | Buckets |
|---|---|
| `hune_http_request_duration_seconds`, `hune_query_duration_seconds`, `hune_store_operation_duration_seconds`, and the three histograms of 26.20 | 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1, 2.5, 5, 10, 30, 60, 120 |
| `hune_source_queue_wait_seconds`, `hune_pdp_duration_seconds` | 0.001, 0.0025, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1, 2.5, 5, 10, 60 |

No label holds a uid, a folder id, a subject, SQL text, an error message or a value of a request. A unit test reads the
output of `/metrics` and checks the label set of each metric against these tables.

### 14.9 The telemetry block and the OTLP exporter

The block `telemetry` has the keys of 13.9. With `enabled = false`, Hune makes no span and runs
no exporter. With `enabled = true`, the exporter follows these rules:

- Protocol: OTLP/HTTP with the JSON encoding. Each export is a `POST` to `<otlp_endpoint>/v1/traces` with
  `Content-Type: application/json` and `User-Agent: hune/<version>`.
- Client: the own `hyper` client with `rustls` (12.14). It uses no proxy and reads no environment variable. No
  OpenTelemetry SDK is in the build.
- Resource attributes: `service.name` = `telemetry.service_name`, `service.version` = the version of Hune, and
  `service.instance.id` = a random UUID made at start. The scope name is `hune`.
- Queue: 2048 spans. When the queue is full, Hune drops the new span and adds 1 to
  `hune_telemetry_dropped_spans_total`.
- Export: each `export_interval`, or at once when 512 spans wait. One export at a time. One export has 512 spans at most.
- Deadline of one export: the lower of 10 s and `export_interval`.
- Failure: no connection, the deadline, or a status other than 2xx. Hune drops the spans of that export and adds their
  number to the counter. It never sends them again. The line `telemetry.export_failed` comes one time for each change of
  state.
- At a stop, Hune exports the queue one last time, for 2 s at most (14.13).
- An export never delays a request. The telemetry is best effort and is never the audit.

An example of the block:

```hcl
telemetry {
  enabled         = true
  otlp_endpoint   = "http://otel-collector:4318"
  service_name    = "hune"
  export_interval = "15s"
}
```

### 14.10 The spans

| Span | Kind | Name | Attributes |
|---|---|---|---|
| A request of `server.listen` | SERVER | `<METHOD> <route template>` | `http.request.method`, `http.route`, `http.response.status_code`, `client.address`, `hune.request_id`, `hune.dashboard.uid` and `hune.panel.id` when the route has them, `error.type` (the error code) for a status of 400 or more |
| A query to ClickHouse | CLIENT | `clickhouse.query` | `db.system.name = "clickhouse"`, `server.address`, `server.port`, `hune.source`, `hune.query_id`, `hune.rows`, `error.type` (the ClickHouse error code) |
| A query to PostgreSQL | CLIENT | `postgres.query` | `db.system.name = "postgresql"`, `server.address`, `server.port`, `hune.source`, `hune.query_id`, `hune.rows`, `error.type` (the SQLSTATE) |
| A query to MongoDB | CLIENT | `mongodb.query` | `db.system.name = "mongodb"`, `server.address`, `server.port`, `hune.source`, `hune.query_id`, `hune.rows`, `error.type` (the server code) |
| A query to Kafka | CLIENT | `kafka.query` | `messaging.system = "kafka"`, `hune.source`, `hune.query_id`, `hune.rows`, `error.type` (the Kafka error code) |
| A query to Prometheus | CLIENT | `prometheus.query` | `db.system = "prometheus"`, `server.address`, `server.port`, `hune.source`, `hune.query_id`, `hune.rows`, `error.type` (the `errorType` of the answer) |
| A query to MySQL or MariaDB | CLIENT | `mysql.query` | `db.system.name = "mysql"` or `"mariadb"`, `server.address`, `server.port`, `hune.source`, `hune.query_id`, `hune.rows`, `error.type` (the error number) |
| A query to Redis | CLIENT | `redis.query` | `db.system.name = "redis"`, `server.address`, `server.port`, `hune.source`, `hune.query_id`, `hune.rows`, `error.type` (the error prefix of the server) |
| An operation of the store | CLIENT | `store.<op>` | `hune.store.backend`, and `db.system.name = "postgresql"` for PostgreSQL |
| A request to the PDP | CLIENT | `pdp.evaluate` | `server.address`, `hune.questions` |

Rules:

- A request with a valid W3C `traceparent` header is a child of that trace. Else the SERVER span starts a new trace.
- Hune sends `traceparent` to ClickHouse and to the PDP. It sends nothing to PostgreSQL, neither for the store nor for a source. It sends nothing to MongoDB, to Kafka, to Prometheus, to MySQL or to Redis either.
- The span status is error for a status of 500 or more, and for a CLIENT span that failed.
- No attribute holds SQL text, a variable value, row data, a subject or a secret (12.15).
- The requests of `server.ops_listen` make no span.

### 14.11 The audit trail

- The durable audit is the history of each dashboard and of each alert in the store (section 5, 22.19). Hune writes the history record before
  the effect is visible. On the volume, it writes it before the rename. On PostgreSQL, it writes it in the same
  transaction.
- A change whose history record cannot be written does not happen. The client gets the error of section 5.
- The record holds the version, the kind of change, the time and the subject (`sub`, or `-` in the mode `open`). It
  also holds the message, the `save_id`, the folder, the etag and the document (section 5).
- After the effect, Hune writes the log line `dashboard.changed` (14.7). The log line is not the audit: a lost log line
  loses no record.
- A change of a folder writes the log line `folder.changed`.
- A change of an alert writes the log line `alert.changed` (26.19). A change of the state of the alert module writes no version: the transitions of 25.15 record it.
- OTLP is never the audit.

### 14.12 The start sequence

`hune serve --config <path>` does these steps in this order:

1. Capture and clear the environment (13.23).
2. Read and check the configuration (section 13), with the PEP configuration and the action document (13.13). An
   error: the errors on the standard error, exit 1.
3. Write `server.config`, `server.config.sources` and each `config.warning` (13.22).
4. Build the TLS configurations, the clients of the sources and the PEP. With `server.compress_static = true`, make the
   gzip copies of the static files (9.3). This step sends nothing on the network.
5. Bind `server.ops_listen`. A bind error: `server.start_failed`, exit 1. The ops listener serves at once: `/livez`
   answers 200, and `/readyz` answers 503.
6. Open the store (section 5). For the volume, do its checks and take its lock. For PostgreSQL, do the schema work
   below, with the owner role, before the pool opens. Then open the pool of the application role. Do the checks
   of 5.29: the connection, the encoding, the window of the schema and the role (12.13). Each refusal writes
   `server.start_failed` and exits with 1.
7. A failed connection of the pool to PostgreSQL gets a retry only for four causes. They are a network failure, a
   timeout, the SQLSTATE `57P03`, and a server that is a standby. Hune then retries each
   `storage.postgres.connect_timeout`, with no limit. Each such failure writes `store.sync_failed` one time for each
   change of state. `/readyz` stays 503.
8. Load the catalog: `store.loaded`.
9. Start the tasks: the poll or the scan of the store, the pings of the sources and the OTLP exporter. With `alerting.enabled = true`, also start the leader loop of the alert module (26.18). With the block `alerting.postgres`, the loop first runs the schema work of the state database, and this work never delays `/readyz` (26.1a).
10. Bind `server.listen` and accept on it. A bind error: `server.start_failed`, exit 1. `/readyz` answers 200. Write
    `server.listening` and `server.ready`.

Three connection failures stop the start at step 7 with `server.start_failed` and the exit code 1. They are an
SQLSTATE of the class `28` (the authentication failed) and the SQLSTATE `3D000` (the database does not exist). The third
is a failed check of the certificate or of its name. They are errors of the configuration or of the account, and a retry cannot repair them.

#### The schema work

The schema work makes and upgrades the schema of the PostgreSQL store (5.28). It is part of the binary: no command, no
Job and no init container does it. The platform makes the two roles and the database. The owner role owns the database.

Hune never makes a role. It makes the database only when the database does not exist and the owner role is a superuser.

The work runs one attempt at a time:

1. Open one direct connection to the primary. Use `storage.postgres.owner.host` and `storage.postgres.owner.port`.
   The database name and the TLS keys are those of `storage.postgres`. Send the session values of 5.28, step 1. With
   `verify-full`, the connection requires channel binding (5.23, item 6). Refuse a standby, a read only session and an
   encoding other than `UTF8`.
   - The database can be absent (`3D000`). A superuser owner role then makes it from the database `postgres`.
   - Hune writes `store.schema.database_created`. Any other owner role is refused.
2. Begin a transaction at the level `READ COMMITTED`. Set `lock_timeout` to `storage.postgres.schema_lock_timeout`. Take
   the advisory lock `pg_advisory_xact_lock` as the first query. Hune waits for the lock. It never tries and leaves.
3. Check that the owner role has none of the powers of 5.25, item 1, and that it owns the database. The check of the
   ownership reads the catalog, so it needs no `USAGE` on the schema `public`.
4. When the owner role has `USAGE` on the schema `public`, lock each Hune table. The table must exist, be a table and
   have the owner role as its owner. Lock `hune_schema` first in the mode `SHARE ROW EXCLUSIVE`. Lock each other Hune table that the work finds (5.28)
   in the mode `SHARE UPDATE EXCLUSIVE`. The application role continues to read and to write. No other role can
   join a trigger, a rule or a policy to these tables until the commit.
5. Check the other roles and rights. The application role exists, has no power and has no member. Neither role is a
   member of the other. The owner role has `CREATE` on the database and on the schema `public`. The owner of the schema
   `public` is the owner role or `pg_database_owner`.
6. Read the version again under the lock. Refuse a table `hune_schema` that another role owns before any read of its
   rows. Read the user objects of the database. Check the objects, the owners and the fingerprints of the tables.
7. Write `store.schema.plan`. It holds the locked schema number (0 for an empty database), the steps to apply and the
   log position at this moment.
8. Then do one of these:
   - The database is empty: make the full schema of the binary.
   - The schema is older: apply each step that the database does not have, in order, and write the new version row.
   - The schema has the number of the binary: change nothing.
   - The schema is newer and the binary is inside its window: change nothing and do not run the grants. The newer
     binary owns them.
   - Anything else is a refusal. Hune makes no repair.
9. Set the grants as the exact list of 5.25, and read the ACLs again. This step runs at each start, also when no step
   ran. It does not run for a newer schema that the binary only uses.
10. Commit. Close the owner connection. Write `store.schema.created`, one `store.schema.migrated` for each step, or
    `store.schema.current`. Then open the pool of the application role.

The database is empty when the owner role owns it and it holds no user object. An object that a trusted extension owns
does not count. The table `hune_schema` alone is not proof of a Hune schema. A helper object of the platform in the
schema `public`, for example a lookup function of a pooler, is a user object. Put such an object in another database.

The version table holds two numbers. The number N is the schema number of the database. The number `min_reader` K is the
lowest schema number that a binary can have and still use this schema. A binary with the schema number M works when
K <= M <= N. When M is higher than N, the binary upgrades the schema. When M is lower than K, the binary refuses it.

Two instances that start together wait for each other on the lock. The first one makes the schema. The second one reads
the new version and changes nothing. All the steps, the version row and the grants are one transaction. A process that
dies during the work leaves the version unchanged, and the next start does the work again.

A Temporary error does not stop the process. Examples are a lock wait that reaches `schema_lock_timeout`, a broken
connection and a lost lock conflict. A connection that fails for a cause that a retry can repair is one too.

Hune writes `store.schema.waiting` one time for each change of cause. It waits `storage.postgres.connect_timeout` and
tries again, with no limit. `/readyz` stays 503. A signal during the wait stops the process with exit code 0.

A refusal stops the process. Hune writes `store.schema.refused` and `server.start_failed`, and exits with 1. A wait for
PostgreSQL never stops the process. A wrong schema or a wrong role does.

The commands `import`, `copy-store` and `import-grafana --write` call the same schema work one time, with no retry. They
write its events on the standard output as JSON lines, before their report. A refusal or a Temporary error goes to the
standard error. `import` and `copy-store` exit with 1. `import-grafana --write` exits with 3, its code for a write that
fails (15.13).

The commands `export`, `restore`, `import-grafana` without `--write` and
`copy-store` for its source never change the schema. On a database with no schema or an older schema, they stop and say
that a start of `serve` makes the schema.

After the start, the poll of the catalog reads the version again. When the table `hune_schema` or the schema `public`
is absent, or the schema leaves the window of the binary, Hune writes `store.schema.refused`. It then writes
`server.stopping` with the `signal` `store.schema.refused` and `server.stopped`, and exits with 1. Hune never repairs a
schema at run time.

The refusals of the schema work, with the key that the message names. Each message gives the key, the value and the
reason.

| Case | Key |
|---|---|
| The block `storage.postgres.owner` is absent (the check of the file) | `storage.postgres.owner` |
| The server of the owner connection is a standby or is read only | `storage.postgres.owner.host` |
| The server does not use channel binding for the owner connection | `storage.postgres.owner.host` |
| The owner role has a power of 5.25, item 1: an attribute, a predefined role, a parameter right or a function right | `storage.postgres.owner.user` |
| The owner role lacks `CONNECT`, `CREATE` on the database, `CREATE` on the schema `public`, or ownership of the database or of a table | `storage.postgres.owner.user` |
| The owner of the schema `public` is not the owner role or `pg_database_owner`, or the owner role holds it without `INHERIT` | `storage.postgres.owner.user` |
| The login of the owner role fails | `storage.postgres.owner.user` |
| The owner role is the application role, or a member of it | `storage.postgres.owner.user` |
| The grants cannot make the exact list | `storage.postgres.owner.user` |
| The application role does not exist, has a power of 5.25, item 1, or has a member | `storage.postgres.user` |
| The application role is a member of the owner role, or of the owner of the schema `public` | `storage.postgres.user` |
| The encoding, the schema `public`, a partial schema, a table that does not match its fingerprint, a foreign object (a large object too), a missing step, a database that does not exist | `storage.postgres.database` |
| The schema is outside the window of the binary (M is lower than K) | `storage.postgres.database` |
| The check of the certificate fails | `storage.postgres.tls.ca_file` |
| A step or the grants run longer than the statement timeout of the schema work | `storage.postgres.owner.statement_timeout` |
| The wait for the lock reaches `schema_lock_timeout` (a wait, not a refusal) | `storage.postgres.schema_lock_timeout` |

The message of a lock wait names the holder when Hune finds it. It gives the pid and the role of the session that
holds the schema lock.

The message of a refusal for a large object has the form `large object <oid> (owner <role>)`. The owner shows when the
application role made the object. PostgreSQL needs no right to make a large object, so this can happen. The next start
refuses the database until the operator removes the object (14.25). For the action after any refusal, use 14.25.

The role check of the pool is also in force at the open. A pool role that is a superuser, that owns a table of Hune or
that has another power stops the start. The powers include a parameter right and a function right (5.25, item 1). The message says that `serve` needs a role with only `SELECT`, `INSERT`, `UPDATE` and
`DELETE` (5.25, 12.13).

Before step 10, a connection to `server.listen` is refused, so the proxy answers 502 at once and does not wait.

The exit codes of `serve`:

| Code | Meaning |
|---|---|
| 0 | A graceful stop that ended in time. |
| 1 | A configuration error, a start check that failed, a refusal of the schema (at start or at run time), the end of the grace with requests in flight, or a second signal. |
| 2 | A command line that is not valid. |

### 14.13 The graceful stop

SIGTERM and SIGINT start the stop. The binary is the process 1 of the container, and it handles both signals itself. G
is `server.shutdown_grace`. `SHUTDOWN_DRAIN` is a constant of 5 s.

1. Write `server.stopping`. `/readyz` answers 503. `hune_stopping` is 1. The leader of the alert module starts no run and no send (26.18).
2. Wait for `SHUTDOWN_DRAIN`. During this time, Hune serves each request as usual. The container platform and the proxy
   remove the instance from their lists, which they do some time after the signal.
3. Stop the accept on `server.listen`. Close the idle connections. A request that comes on an open connection gets
   `503 server_stopping` with `Connection: close`.
4. Let the requests in flight continue, for G minus 3 s at most.
5. Close the connections of the queries still in flight, and cancel the alert runs and sends in flight (26.18). ClickHouse cancels the queries (section 8), and a PostgreSQL source gets a cancel request first (8a.7). A MySQL source gets `KILL QUERY` first (8e.8), and a Kafka or Redis source gets a close of its connections (8c.8, 8f.8). Their requests
   get `503 server_stopping`. A write to the store continues: a PostgreSQL transaction commits or rolls back, and a
   write to the volume ends. This step waits 1 s at most, also for the kills of a MySQL source on their way.
6. Stop the tasks of step 9 of 14.12. The leader of the alert module sends `pg_advisory_unlock` and closes its lock session (26.18). Close the pools. Export the OTLP queue, for 2 s at most.
7. Close `server.ops_listen`. Write `server.stopped` and exit with 0.

Step 5 cancels the work only when an HTTP request is in flight. The alert runs and sends are no request: with no request in flight, they stop at step 6.

When requests are still in flight at the end of step 5, Hune writes `server.shutdown_timeout`, does step 6 and exits
with 1. A second signal during the stop writes `server.signal_again` and exits with 1 at once.

A call of the PEP that blocks cannot stop early (11.13). The exit does not wait for it.

The budget of a stop is G plus `SHUTDOWN_DRAIN`. Give the container more time than this budget. Set
`stop_grace_period` in compose and `terminationGracePeriodSeconds` in Kubernetes to G plus `SHUTDOWN_DRAIN` plus 5 s at
least. For G = 30 s, use 40 s (section 17).

### 14.14 Limits and back-pressure

These rules apply to each resource:

- Each queue, pool and cache has a bound. 12.16 gives the bounds and the answers.
- When a bound is reached, Hune answers at once with an explicit code. It never keeps a request in an unbounded queue.
- A refusal that can succeed later has `retryable: true`. The header `Retry-After` gives the wait in seconds: 1 for
  `server_busy` and `source_busy`, 5 for `storage_unavailable` and `alerting_unavailable` (30.19).
- A wait for a place is bounded by a key: `queue_wait` for a source, `access.pdp.timeout` for the PDP pool and
  `storage.postgres.statement_timeout` for the PostgreSQL pool.
- Hune never repeats a write by itself. The browser repeats a save with the same `Idempotency-Key` (section 10).
- The browser runs at most 6 panel queries at one time for each tab (section 9).

The bounded items that are not in 12.16:

| Item | Bound |
|---|---|
| The OTLP queue | 2048 spans (14.9) |
| The kept answers of the PDP | 16384 entries (11.27) |
| Connections on `server.ops_listen` | 64 |
| The kernel backlog of each listener | 1024 |

### 14.15 A dependency that is down

| Dependency | Effect | What the operator sees | Recovery |
|---|---|---|---|
| One source (ClickHouse, PostgreSQL, MongoDB, Kafka, Prometheus, MySQL or Redis) | The panels of that source show the error of section 8, 8a, 8b, 8c, 8d, 8e or 8f, with `retryable: true`. The other panels work. | `hune_source_up{source}` is 0; `source.down`; `query.run` with the status `unavailable`. | Automatic: the next refresh tries again. No circuit breaker. |
| PostgreSQL | The catalog serves the lists, the dashboards and the panel SQL. The saves get `503 storage_unavailable` with `Retry-After: 5`. | `hune_store_up` is 0; `hune_store_catalog_age_seconds` grows; `store.sync_failed`. | Automatic: the next poll; `store.sync_recovered` (14.23). |
| PostgreSQL at start, or a lock that another session holds | The process does not serve. `/readyz` answers 503. The schema work waits and tries again, with no limit (14.12). A blocker that outlasts the start budget makes the platform restart the pod: each restart is one more attempt (14.4). | `store.schema.waiting` with the `reason` and the `sqlstate`. The `reason` names the holder of the schema lock when Hune finds it. | Automatic: the next try. Find and end the session that holds the lock. |
| The schema of the database leaves the window of the binary | The process writes `store.schema.refused` and exits with 1. | `store.schema.refused` with the key and the reason. | Update the binary to a release that has this schema, or restore a backup into a new database (14.22). |
| The volume (read error) | The catalog keeps the last good state. The saves fail with the error of section 5. | `hune_store_up` is 0; `store.sync_failed`. | Repair the mount. The next scan recovers. |
| PostgreSQL, for the alert module (the state database, 26.1a) | The pods pause the alert module: no run and no message (26.15). The dashboards go on from the catalog. A save of an alert gets `503 storage_unavailable`, and a read of the state gets `503 alerting_unavailable` (30.19). | `hune_alert_paused` is 1; `alerting.paused`; `sum(hune_alert_leader)` is 0. | Automatic: a lock try that works writes `alerting.resumed`. Each overdue alert then runs one time (26.11). |
| A channel of the alert module | The sends to it fail and wait for the retries of 28.9. The other channels work. | `notification.failed`; `hune_alert_notifications_total{result="failed"}`. | Repair the channel or its key (31.8). The next `repeat` reaches it again (25.12). |
| The PDP | Each operation that needs a question gets `503 pdp_unavailable`, after the kept answers end (11.28). | `hune_pdp_requests_total{result!="ok"}`; `access.pdp_failed`; `/readyz` member `pdp` is `down`. | Automatic: the next question. |
| The OTLP collector | Hune drops the spans. Requests do not change. | `hune_telemetry_dropped_spans_total` grows; `telemetry.export_failed`. | Automatic: the next export. |

In each case, except the last one, `/readyz` stays 200 after the first load (14.4).

### 14.16 Runbook: start of the LOCAL case

1. Copy the directory `deploy/compose/volume/` of the release to the host. It holds `compose.yaml` and `config.hcl`
   (17.6).
2. Edit `config.hcl`: the source, the user and the database. Keep its secret paths.
3. Create the ClickHouse account of 8.12.
4. Make the directories `dashboards` and `secrets` and the two secret files with the commands of 17.6.
5. Make sure that only the user 65532 of the host can read each secret file (12.10).
6. Run `docker compose run --rm hune check-config -c /etc/hune/config.hcl`. Correct each error.
7. Start the container: `docker compose up -d`.
8. Find the log line `server.ready`. The container health check must show "healthy".
9. Add the nginx location of 12.6, then reload nginx. The location removes the prefix, for example `/hune/` (12.6a).
10. Open the address of the prefix in a browser, for example `https://<host>/hune/`.

To bring the Grafana dashboards, follow section 15.

### 14.17 Runbook: start of the DISTRIBUTED case

1. Copy the directory `deploy/kubernetes/` of the release (17.8).
2. Edit the ConfigMap of `10-config.yaml`. The file `config.hcl` names the application role in `storage.postgres` and
   the owner role in the block `storage.postgres.owner` (5.25).
3. Make sure that the platform made the database and the two roles of 5.25 and 12.13, as 17.8 gives. The owner role owns
   the database. The two roles are not members of each other. Hune makes no role and no database.
4. Make the Kubernetes Secrets with the commands of 17.8. There is one Secret for each role. They mount under
   `/etc/hune/secrets/`.
5. Make sure that only the user 65532 of the node can read each secret file (12.10).
6. Give the operator of the edge and of the PDP the facts of 11.7.
7. Run `hune check-config` on `config.hcl` in a container with the mounts of the Deployment.
8. Apply `30-deployment.yaml` and the other files of 17.8, with 2 replicas or more. The pods make the schema at their
   start: one pod makes it, and the others wait for the lock. There is no Job and no grant step.
9. Find `store.schema.created` in one pod and `store.schema.current` in the others. Then find the log line
   `server.ready` in each pod. Make sure that `hune_store_up` is 1.
10. Fill the store with `hune import` of an export, or with `hune import-grafana --write` (section 15).

### 14.18 Runbook: upgrade with no schema step

The `CHANGELOG.md` of each release marks each change of the PostgreSQL schema as "schema step k". A release with no such
mark has no schema step. For a release with a schema step, use 14.19. A change of the document format needs no special
runbook (14.20).

1. Read the `CHANGELOG.md` of the new release. Note each change of a key.
2. Run `hune check-config --config <path>` with the new binary on the current file. Correct the file.
3. Make a backup with `hune export` (14.22).
4. LOCAL: stop the old container, then start the new one. The lock of the volume goes to the new process.
5. DISTRIBUTED: update the Deployment with the strategy `RollingUpdate` and `maxUnavailable: 0`. A new pod gets
   traffic after `/readyz` answers 200. The old pods continue to work until the update replaces them.
6. Find `server.ready` and read each `config.warning`. In the DISTRIBUTED case, the log of each new pod has
   `store.schema.current`.

In the LOCAL case, the proxy answers 502 for some seconds during step 4. For a rollback, start the old binary with the old
file.

In the DISTRIBUTED case, the ConfigMap carries the version in its name (17.8), and each Deployment names its own
ConfigMap. For a rollback, apply the old Deployment. It names the old ConfigMap, so the old binary reads the old file.
The schema is the same, so the old binary works with it.

### 14.19 Runbook: upgrade with a schema step

The new binary upgrades the schema at its start, with the owner role (14.12). No command and no Job does it. A schema step
is one way: no step goes down. Thus make a backup before each release that has a schema step.

1. Read the `CHANGELOG.md` of the new release. Note each "schema step k" and the `min_reader` of the new schema.
2. Run `hune check-config` of the new binary on `config.hcl`.
3. Make a backup with `hune export` of the old binary. Also make a CloudNativePG backup.
4. Make sure that the owner role owns the database, and that the schema `public` has the owner role or
   `pg_database_owner` as its owner. A database that a restore or `pg_upgrade` made can have another owner. For it, run
   `ALTER SCHEMA public OWNER TO pg_database_owner` (5.25, item 4).
5. Make sure that the database holds only Hune objects. A helper function of a pooler in the schema `public` is not
   one (5.28).
6. Make sure that the startup probe has a budget longer than `schema_lock_timeout` plus the longest step (14.4).
7. Update the Deployment with the strategy `RollingUpdate` and `maxUnavailable: 0`. The first new pod takes the lock and
   applies all the steps, the version row and the grants in one transaction. The other new pods wait for the lock, then
   read the new version.
8. Watch the log. The first new pod writes `store.schema.plan` and one `store.schema.migrated` for each step. Each other
   new pod writes `store.schema.current`.
9. Find `server.ready` in each new pod. Make sure that `hune_store_up` is 1.

The upgrade to schema 4 (the alert module) adds these rules (26.17):

- Make the backup of the platform before the update. An old `hune export` does not read the alert tables.
- Keep a separate configuration object for the new pods until the last old pod leaves. An old pod that restarts on a file with the block `alerting` stops, because its schema of the configuration is closed.
- Do not delete a folder during the update. An old pod does not see the alerts of the folder.

During the update, the new pod answers `/readyz` with 503 while it does the schema work. The old pods continue to serve.

The upgrade to schema 5 adds one table, for the Discord channel that a person chooses (26.3a). An old pod of schema 4 stays inside the window and continues to work. It does not read the table. An old pod does not know the bot form of a `discord` channel, so keep the old configuration object for it.

The window decides if an old pod continues to work after the schema step. An old pod with the schema number M works when
K <= M <= N, where K is the `min_reader` of the new schema. The `CHANGELOG.md` says whether the new schema keeps the old
binary inside the window. An old pod outside the window writes `store.schema.refused` and exits with 1. The update
then replaces it.

For a rollback, restore the backup of step 3 into a new database (14.22). Then start the old binary on it. The saves made
after the schema step are lost in this case.

The first update from a release 0.3.x is an exception. A 0.3.x binary refuses the schema 3, because it has no window.
A 0.3.x pod that already runs reads the version at its start only, so it continues, but it cannot restart on the schema 3. Thus
this update stops the old pods first:

1. Do steps 1 to 6 above.
2. Make sure that the owner role owns the database and each Hune table. The platform operator can change the owner of the
   database with `ALTER DATABASE <database> OWNER TO <owner role>`. For each table, the command is
   `ALTER TABLE public.<table> OWNER TO <owner role>`.
3. Add the Secret of the owner role and the block `storage.postgres.owner` to the configuration (17.8).
4. Scale the Deployment to 0. Wait until no pod runs.
5. Apply the new ConfigMap and the new Deployment.
6. Find `store.schema.migrated` with `from` 2 and `to` 3, then `server.ready` in each pod.

From step 4 to step 6, the dashboards are not available.

### 14.20 Runbook: upgrade with a change of the document format

No command changes the documents. A change of the document format follows expand and contract over two releases:

- Release k reads the old format and the new format. It still writes the old format.
- Release k+1 writes the new format.

The server reads every released format (section 4, 4.42). It upgrades a document in memory when it reads it. The stored
bytes and the etag stay those of the stored bytes until a save. A save writes the current format. A volume store that is
read only is never rewritten.

1. Read the `CHANGELOG.md` of the new release. Note the formats that it reads and the format that it writes.
2. Run `hune check-config` of the new binary on the current file.
3. Make a backup with `hune export` of the old binary.
4. Update as 14.18 gives, or as 14.19 when the release also has a schema step.
5. Check that the log has no `store.document_invalid` line.

For a rollback from release k+1 to release k, apply the old Deployment. Release k reads the new format, so no restore is
needed. For a rollback to a release below k, restore the backup of step 3 (14.22).

### 14.21 Runbook: rotation of a key or a secret

Hune reads each secret, each key and each CA file one time, at start (12.10). Each rotation thus needs a restart.

The public key of the edge (mode `authzen`):

0. Make sure that each token of the edge has a `kid` equal to the configured `kid` of its key. The log of the last
   `max_age` must hold no line `access.unauthenticated` with `reason = "kid"`. Without this step, the second key of
   step 1 makes Hune refuse each token without `kid` (11.8).
1. Add the new key to the text of `access.identity.public_keys`: a new PEM block, or a new JWK with its `kid`.
2. Keep the old key. Restart each instance.
3. Make the edge sign with the new key.
4. Wait for `max_age` plus `clock_skew`. Then each token of the old key has expired.
5. Remove the old key from the text. Restart each instance.

The PDP token:

1. Make the PDP accept the old token and the new token.
2. Write the new token to the file of `access.pdp.token_file`. Restart each instance.
3. Make the PDP refuse the old token.

A ClickHouse password:

1. Write the new password to the file of `password_file` of the block.
2. Change the password of the user in ClickHouse.
3. Restart each instance at once.

Between step 2 and step 3, the queries of an instance fail with the authentication error of section 8.

A ClickHouse client certificate (`auth = "client_certificate"`):

1. When the CN of the new certificate is a new name, add this name to the user in ClickHouse. Keep the old name.
2. Write the new certificate and its key in one step. Restart each instance.
3. Remove the old name from the user, if step 1 added a name.

An instance that starts between the write of the certificate and the write of its key stops with C48. A new CA of the
client certificates follows the steps of a CA certificate below, on the side of ClickHouse. Add it to `caConfig` of the
server first.

A Kafka password:

1. Write the new password to the file of `password_file` of the block.
2. Change the password of the user in the broker (8c.14).
3. Restart each instance at once.

Between step 2 and step 3, a new connection fails the login. The source gets the state `misconfigured` at the next probe (8c.13).

A MySQL password:

1. Write the new password to the file of `password_file` of the block.
2. Change the password of the account in the server (8e.14).
3. Restart each instance at once.

Between step 2 and step 3, a new connection fails the login. The source gets the state `misconfigured` at the next probe (8e.13). MySQL can keep two passwords for an account (`RETAIN CURRENT PASSWORD`), which removes this window: run step 3 before you discard the old password.

A Redis password:

1. Write the new password to the file of `password_file` of the block.
2. Change the password of the ACL user on the server (8f.14).
3. Restart each instance at once.

Between step 2 and step 3, a new connection fails the login with the error prefix `WRONGPASS`. The source gets the state `misconfigured` at the next probe (8f.13).

The PostgreSQL password:

1. Write the new password to the file of `storage.postgres.password_file`.
2. Change the password of the role in PostgreSQL. With CloudNativePG, change the Secret of the role.
3. Restart each instance, one at a time.

Between step 2 and step 3, the saves fail and the reads continue from the catalog.

The password of the owner role (`storage.postgres.owner.password_file`) follows the same steps. The instance uses the
owner connection only at start. Thus an instance that runs does not see the change, and the restart of step 3 applies it.

A rotation changes the password of the same roles. It never changes the name of a role. A new name in
`storage.postgres.user` removes the rights of the old name at the first new start, because the rights are an exact list
(5.25). The old pods then lose their access during a progressive update. In that case, stop the old pods first.

A CA certificate of ClickHouse, PostgreSQL, MongoDB, Kafka, Prometheus, MySQL, Redis, the PDP or the collector:

1. Add the new CA certificate to the CA file, next to the old one. Restart each instance.
2. Change the certificate of the server.
3. Remove the old CA certificate from the file. Restart each instance.

### 14.22 Runbook: restore

Section 5 gives the subcommands `export`, `import` and `restore` and their options. The restore drill of section 16
tests the procedure A.

Procedure A, a whole store from an export:

1. Stop each instance.
2. Make an empty store: an empty directory for the volume, or a new empty database that the owner role owns.
3. Run `hune import --config <path>` with the directory of the export. For PostgreSQL, the command makes the schema
   first, with `storage.postgres.owner` (14.12).
4. Start the instances.
5. Compare the counts of folders, dashboards and alerts of `store.loaded` with the export. An import gives empty state tables of the alert module. An incident that was open opens again at the next run that breaches (22.20, item 11).

Procedure B, one deleted dashboard, with `hune restore` and its uid (section 5). The command restores data only. It
never changes the schema.

- Volume: stop `serve`, because `hune restore` takes the lock of the volume. Run `hune restore`, then start `serve`.
- PostgreSQL: run `hune restore` while `serve` runs. The next poll shows the dashboard.

Procedure C, an old version of a dashboard: use the history of the page, or `POST /api/dashboards/{uid}/restore`. This
makes a new version and needs no stop.

Procedure D, PostgreSQL to a point in time:

1. Recover the CloudNativePG cluster into a new cluster.
2. Change `storage.postgres.host`, `storage.postgres.tls.server_name` and `storage.postgres.tls.ca_file` to the
   service and the CA of the new cluster.
3. Run `hune check-config` on the changed file.
4. Restart each instance.

A recovery gives the schema of that point in time. The binary upgrades it at its start (14.12).

Procedure E, the volume from git: run `git checkout` of the commit in the volume. The scan finds the changes and records each one as
an external change (section 5).

Procedure F, an older binary after a schema step. No step goes down, so use a new database:

1. Stop each instance.
2. Make a new empty database that the owner role owns.
3. Put the data of the backup that you made before the update into it. Use the CloudNativePG recovery of procedure D,
   or the import of the export as the documents of the old release say.
4. Point the configuration of the old binary at the new database. Start the old binary.

The saves made after the schema step are lost in this case.

### 14.23 Runbook: PostgreSQL failover

With CloudNativePG, a lost primary gives 1 to 2 minutes with no primary. Hune does this during the failover:

- The catalog serves the lists, the dashboards and the panel SQL. The panel queries run.
- A save gets `503 storage_unavailable` with `Retry-After: 5`. The page keeps the draft (section 10).
- `hune_store_up` is 0, `hune_store_catalog_age_seconds` grows, and the log has `store.sync_failed`.
- `/readyz` stays 200.
- Each connection has `target_session_attrs=read-write`. A former primary that returns as a replica gets no write.
- After the promotion, the next poll succeeds. The log has `store.sync_recovered`.
- A save that the browser repeats with the same `Idempotency-Key` makes one version only.

The operator does these steps:

1. Do nothing in Hune during the failover. Watch `hune_store_up`.
2. When `hune_store_up` stays 0 for more than 5 minutes, check the state of the PostgreSQL cluster.
3. When the cluster has a primary and `hune_store_up` stays 0, check the network policy and the Secret of the role.
4. Restart one instance and read its log. A wrong password, an absent database or a failed certificate check stops it
   with `server.start_failed` (14.12). A network failure gives `store.sync_failed` while it retries.

An instance that starts during the failover does its schema work first (14.12). While the primary is absent, the owner
connection fails and the log has `store.schema.waiting`. The instance does not exit, and `/readyz` stays 503. When the
owner connection reaches a server that is a standby, the schema work refuses it with `store.schema.refused`. The platform
then starts the pod again.

### 14.24 Runbook: a stuck volume lock

The symptom: `serve` stops at start, and its error says that another process holds the lock `<root>/.hune/lock`
(section 5).

The kernel releases a `flock` when the process that holds it ends. A held lock thus means one of two things. A process
holds it now, or an NFS server keeps the lock of a client that crashed.

1. On the host of the volume, find the process that holds the lock: `fuser -v <root>/.hune/lock`.
2. When it is another Hune or a `hune import`, stop it. Two writers on one volume are not supported.
3. When no process holds it and the volume is NFS, wait for the lease time of the NFS server. The default lease of
   NFSv4 is 90 s. Then start Hune again.
4. Do not delete the lock file to start a second writer. A delete does not release the lock of a process that runs, and
   two writers then race.
5. When a volume must have more readers, give each reader the volume as a read-only store. A read-only store takes no lock. Several instances that write one primary volume need a shared volume and the lock above.

### 14.25 Runbook: a refused schema work

The symptom: `serve` stops at start with the lines `store.schema.refused` and `server.start_failed`, and the exit code is 1.
The field `key` names the configuration key. The field `reason` gives the value and the cause. Hune never repairs a
database. The operator corrects the cause, then starts Hune again.

1. Read the line `store.schema.refused`. Find its `key` in the table of 14.12.
2. For the key `storage.postgres.owner.host` with a channel binding message, check three facts. The owner connection
   reaches PostgreSQL directly and not a pooler. `pg_hba.conf` gives the owner role `scram-sha-256`, and not `password`,
   `md5` or `trust`. The server certificate has a signature algorithm with a channel binding digest (5.23, item 6).
3. For the key of a role, correct the role in PostgreSQL. Remove the power, the membership or the right that the reason
   names (5.25).
4. For the key `storage.postgres.database` with a foreign object, read the names in the reason. Move each object to
   another database, or remove it.
5. For a large object, read its owner in the reason: `large object <oid> (owner <role>)`. Connect to the Hune database
   as a superuser or as that owner. Run `SELECT lo_unlink(<oid>)` for each large object that the reason names. When the
   owner is the application role, find why this role made the object.
6. For a table that does not match its fingerprint, read the lines `missing` and `not in schema` of the reason. Undo the
   change as the owner of the table, for example `ALTER TABLE public.<table> SET LOGGED`. Or restore a backup into a new
   database (14.22).
7. Start Hune again. The schema work reads the database from the start.
