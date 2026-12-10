# Hune specification

Version 0.1 (draft specification), 2026-11-09. The open questions are in sections 19 and 33.

This document uses ASD-STE100 Simplified Technical English.

The key words MUST, MUST NOT, SHOULD and MAY are as RFC 2119 and RFC 8174 define them. This applies when they are in capital letters.

The specification has nine files in `docs/`:

| File | Part | Sections |
|---|---|---|
| `01-overview.md` | Part 1: Overview | 1 Purpose and scope; 2 Decisions; 3 Architecture |
| `02-format-and-storage.md` | Part 2: Document format and storage | 4 Document format; 5 Storage |
| `03-api-query-sources.md` | Part 3: API, query engine and data sources | 6 HTTP API and error model; 7 Query engine; 8 Data sources |
| `04-frontend-editor.md` | Part 4: Front end and editor | 9 Front end; 10 Editor, history and conflicts |
| `05-access-security.md` | Part 5: Access and security | 11 Access and ProcurAuth; 12 Security |
| `06-configuration-operation.md` | Part 6: Configuration and operation | 13 Configuration; 14 Observability and operation |
| `07-migration-tests-delivery.md` | Part 7: Migration, tests and delivery | 15 Import and migration from Grafana; 16 Tests; 17 Delivery |
| `08-roadmap-open-items.md` | Part 8: Roadmap and open items | 18 Roadmap, milestones and effort; 19 Open items; 20 Glossary and references |
| `09-alerting.md` | Part 9: Alerting | 21 Scope and changes; 22 Alert document and storage; 23 Queries and expressions; 24 Run of an alert; 25 Incidents and escalation; 26 State of the alert module; 27 Access; 28 Channels and notifications; 29 Configuration; 30 API; 30a Alerting pages; 31 Security; 32 Tests; 33 Open items |

Rules of this document:

- A numbered paragraph `N.M` keeps its number in all later versions. A paragraph that leaves the document keeps its number with the word "Unused".
- A cross-reference gives a section number (for example "section 11") or a paragraph number (for example "5.14").
- Each item is a rule, except the open questions. The open questions are in sections 19 and 33 only.
- A code span holds an exact name: a key, a member, a route, a type or a command.

## 1. Purpose and scope

### 1.1 What Hune is

Hune is a dashboard product in Rust. It shows dashboards of SQL panels, document panels, record panels and metric panels over ClickHouse, PostgreSQL, MongoDB, Kafka, Prometheus, MySQL and Redis sources. It imports Grafana dashboards. Hune also runs alerts, with a volume store or a PostgreSQL store. It queries its sources at an interval and sends fixed messages to named channels (Part 9).

Hune is one static binary, `hune`. The binary serves a web page and an HTTP API. The web page shows dashboards and lets authors edit them. The binary also holds the command line tools: configuration checks, the Grafana importer, the copy of a store, export, import and restore.

Hune has seven kinds of data source:

- ClickHouse, the first data source.
- PostgreSQL (section 8a, milestone MPG).
- MongoDB (section 8b, milestone MMG).
- Kafka, for Apache Kafka and Redpanda (section 8c, milestone MKF).
- Prometheus, for Prometheus and the servers that copy its HTTP API (section 8d, milestone MPQ).
- MySQL, for MySQL and MariaDB (section 8e, milestone MMY).
- Redis, for Redis, KeyDB and Valkey (section 8f, milestone MRD).

ProcurAuth is optional: with `access.mode = "authzen"`, Hune is a ProcurAuth PEP.

### 1.2 The two use cases

Hune MUST support the two use cases below. One binary does both. The configuration block `storage` selects the use case.

| Use case | Storage | Instances | Typical place |
|---|---|---|---|
| LOCAL | `storage { volume { ... } }`: one JSON file for each dashboard and each alert in a mounted folder | One instance | A laptop, one server, a git checkout, a Docker Compose host |
| DISTRIBUTED | `storage { postgres { ... } }`: one row for each dashboard and each alert in PostgreSQL in high availability | One or more instances | A Kubernetes cluster (for example K3s) with CloudNativePG |

Both backends store the same canonical bytes (4.38). The same `Store` trait and the same conformance suite apply to both (section 5). `hune copy-store` copies a store to the other kind in both directions (5.37).

One instance has one store: the block `storage.volume` or the block `storage.postgres`. The mandatory key `storage.read_only` makes the store writable or read-only. A volume belongs to one instance. Several instances need PostgreSQL.

The alert module (Part 9) works with both stores. An alert is a file `<uid>.alert.json` on a volume, and a row in PostgreSQL. The state of the alerts is a SQLite file for a volume store, and a PostgreSQL database for a PostgreSQL store (26.1a, 26.1b). With a volume store, the block `alerting.postgres` can name a PostgreSQL database for the state instead.

### 1.3 Measured use of a Grafana instance

The scope of v1 comes from a measure of one Grafana instance that queries ClickHouse. The measure is from 2026-11-09. It reads the database of that instance. The table gives the numbers.

| Item | Measure |
|---|---|
| Dashboards | 10 dashboards in 2 folders, plus 3 at the root; 161 panels; 7 rows. The two largest dashboards have 40 and 45 panels. |
| Panel types | table 73, timeseries 44 (41 lines, 3 bars), stat 30, barchart 9, piechart 2, xychart 2, bargauge 1 |
| Queries | About 142 raw ClickHouse SQL texts: median 1,171 characters, longest 71,119 characters. 96 table queries, 46 time series. |
| Panel reuse | 17 panels reuse the result of another panel ("-- Dashboard --") |
| Other sources | 2 MongoDB queries (1 percent) |
| Macros | `$__timeFilter` 95, `$__timeInterval` 42, `$__toTime` 29, `$__fromTime` 23, `$__interval_s` 19 |
| Variables | 21: 9 query variables (7 multi-value with "All" and a refresh on a time change), 10 text boxes, 2 custom lists. 306 uses in the SQL. |
| Overrides | 332 per-column overrides in 75 table panels: matcher byName 310, byRegexp 21 |
| Override properties | `custom.width` 239, cell type 161 (auto 64, color-background 9), align 132, decimals 113, unit 92, thresholds 70, min 56, color 39, mappings 36, max 26, data links 20 |
| Thresholds and units | Thresholds in 143 panels. Units: mostly custom suffixes, percent and ms. |
| Transformations | 56: filterByValue 36, groupingToMatrix 18, prepareTimeSeries 1, labelsToFields 1 |
| Editing | 138 saved versions for 10 dashboards |
| Identity | One shared identity behind a proxy that authenticates the users. 52 distinct browsers in about 2 months. |
| Not used | Alert rules (0), library panels, playlists, snapshots, teams, API keys, correlations, plugin settings, custom annotations (9 default definitions only) |
| Sharing | 1 public dashboard and 7 short links, all behind the login of the proxy |

The content of the 142 queries is not measured yet. Milestone M0 measures it (section 18). Section 19 keeps it as an open question.

### 1.4 Scope

The rule is: "minimise the work to the measured use of 1.3". A feature that the measure does not show is out of scope, unless the table gives another reason. The table gives the reason for each line.

| Feature | Scope | Reason (measured use) | Section |
|---|---|---|---|
| Dashboards of ClickHouse SQL panels | In | 10 dashboards, 142 SQL texts | 4, 7, 8 |
| The 7 panel types, each with the options of the real panels | In | 161 panels of these 7 types | 4.27 to 4.33, 9 |
| An optional `placement` of a variable: its control in the grid of a section, with the top bar as the default | In | Layout option of the format | 4.7a, 9.10 |
| Variables: query, custom, text box | In | 21 variables, 306 uses | 4.7 to 4.11, 7 |
| An optional choice, for a `query` or a `custom` variable, between a closed value (an option) and a free value (a value that the person types), with a switch, SQL examples and a preview of the options in the editor | In | Common Grafana feature | 4.8, 4.9, 7.7, 9.10, 10.3b |
| Two more variable kinds: interval (a closed list, with "Auto") and constant (a text of the document, not shown). The data source variable and the ad hoc variable stay out. | In | Common Grafana feature | 4.10a, 4.10b, 7.7, 7.4a |
| The 5 ClickHouse macros | In | 208 uses | 7 |
| Per-column overrides byName and byRegexp | In | 332 overrides | 4.17, 4.18, 9 |
| Thresholds, units, mappings, data links | In | 143 panels with thresholds; 36 mappings; 20 data links | 4.18 to 4.23 |
| Transformations filterByValue and groupingToMatrix | In | 54 uses | 4.25, 9 |
| Transformations prepareTimeSeries and labelsToFields | Mapped by the importer to built-in behaviour | 1 use each | 4.25, 15 |
| Eleven more transforms: organize, calculate field, sort by, limit, merge, reduce, partition by values, join by field, filter fields by name, rename by regex, convert field type | In | Common Grafana feature | 4.25, 9.21a, 15.6 |
| Reuse of the result of another panel | In | 17 panels | 4.15, 9 |
| Folders with one level | In | 2 folders and the root | 4.3, 5 |
| Editor, history, conflicts, restore | In | 138 saves | 10, 5 |
| Volume storage and PostgreSQL storage in HA | In | Volume: one server. PostgreSQL: needed for high availability | 5 |
| ProcurAuth, optional | In | Access control through an AuthZEN PDP, for a deployment that needs it | 11 |
| Importer of Grafana dashboards | In | The 10 measured dashboards move to Hune | 15 |
| Alerts: 1 to 8 queries, the expressions Reduce, Math, Resample and Threshold, 1 to 4 levels, incidents, escalation steps, silences and named channels. The alert rules, contact points and notification policies of Grafana stay out. | In | Written requirement of the owner (21.2); 0 alert rules in the measure | 21 to 33, 30a |
| MongoDB as a data source | In (milestone MMG; in the release 0.1.0) | 2 queries (1 percent); the importer maps them from MMG (15.6) | 8b, 15 |
| Kafka as a data source (Apache Kafka and Redpanda) | In (milestone MKF) | Read-only panels of records, offsets and consumer lag; no store of past lag | 8c |
| Prometheus as a data source (and the servers that copy its HTTP API) | In (milestone MPQ) | Read-only PromQL panels, variables and annotations; the most used Grafana source | 8d |
| MySQL as a data source (MySQL and MariaDB) | In (milestone MMY) | Read-only SQL panels; the SQL source that Hune lacked after PostgreSQL | 8e |
| Redis as a data source (Redis, KeyDB and Valkey) | In (milestone MRD) | Read-only panels of server information, keys and values; no store of past values | 8f |
| PostgreSQL as a data source | In (milestone MPG; in the release 0.1.0) | Second SQL source of the query engine | 8a |
| Annotations from a query on a time series (saved query on a ClickHouse, PostgreSQL, MongoDB, Kafka, Prometheus, MySQL or Redis source, read only, with caps). The built-in annotations and the alerts of Grafana stay out. | In | Common Grafana feature | 4.5b, 9.19d, 15 |
| Library panels, playlists, snapshots | Out | 0 uses | none |
| Organisations, teams, users and roles in the product | Out | One identity; ProcurAuth gives the subjects | 11 |
| API keys, service accounts, correlations | Out | 0 uses | none |
| Plugins | Out | Only the ClickHouse data source plugin is used | none |
| Public dashboards and short links | Out | 1 and 7 in the measure, all behind the login of the proxy; the URL holds the full state | 15 |
| Explore and an ad hoc query page | Out | ClickHouse Dash covers this need | none |
| Logs panel: time, level, body, order, wrap and a details row (the ClickHouse logs format) | In | Common Grafana panel type | 4.33f, 9.19h |
| Traces panel | Out | No trace data model in the format | none |
| Text panel in Markdown, with no HTML, no image and no query | In | Common Grafana panel type | 4.33a, 9.19b |
| State timeline and status history panels, with value mappings, a legend, a tooltip and a cap on the segments | In | Common Grafana panel types | 4.33b, 9.19c |
| Option forms in the panel editor for each type of panel with data, with a live preview and an audit of the effect of each control | In | Authors set the options without a JSON edit | 10.3h |
| Heatmap and histogram panels, with bucket maths in the page, a colour scale, a legend, a tooltip and caps on the buckets | In | Common Grafana panel types | 4.33c, 4.33d, 9.19e, 9.19f |
| Panel and row repeat, by a variable, with limits of 24, 12 and 120 copies (default values of `server.repeat_max_per_*`) | In | Common Grafana feature | 4.13a, 9.8c |
| A lookup join: a query takes some columns from a second query on a ClickHouse, PostgreSQL or MongoDB source, joined by one key in the server | In | Written requirement (D160): the e-mail address from MongoDB next to each of the top users of a ClickHouse table | 4.25b, 7.90 to 7.99, 9.22b |
| Nested folders | Out | 2 folders, 3 dashboards at the root | none |
| A result cache shared between users | Out | Small load (3.17) | none |
| Internationalisation | Out | English only | 9 |
| WebAssembly kernels | Out until a measure shows a gain | ClickHouse Dash measures: the gain is in compute, not in canvas drawing | 9 |

### 1.5 Users

| Role | Who | What the role does |
|---|---|---|
| Viewer | A person who reads dashboards, behind the login of a proxy or with a ProcurAuth subject (52 browsers in 2 months in the measure) | Opens dashboards, selects the time range and the variable values, shares the URL |
| Author | A person who changes dashboards (138 saves in the measure) | Edits SQL, panels, layout and variables; reads the history; restores a version |
| Operator | The person who runs Hune | Writes the configuration, runs the server, the backups and the restores |
| Migration operator | The person who runs the migration from Grafana | Runs `hune import-grafana`, checks the report and the side-by-side comparison, does the cutover |

In mode `open`, every request has the same subject `-`. The keys `server.history` and `server.export` set the ceiling of the history and of the export. In mode `authzen`, the ProcurAuth subject decides each operation (section 11).

### 1.6 Goal: use Hune in place of Grafana

After milestone M4, Hune can take the place of Grafana for the use that 1.3 measures. This case uses volume storage and mode `open`, behind a proxy. The cutover keeps Grafana read-only during a parallel run, runs one final import, and switches the proxy. Rollback is a switch back to Grafana. Grafana and its volume stay untouched during a rollback window. Section 15 gives the procedure, and section 18 gives the milestones.

Version 1.0.0 comes after M7. It adds the PostgreSQL backend (M5), ProcurAuth (M6) and the final security and operation work (M7).

### 1.7 Rule to add a feature

A feature that this specification does not include needs these items:

1. A measured use of a Grafana instance, or a written requirement in this specification.
2. A new rule line in section 2 and new numbered paragraphs in the section that holds the rule.
3. Its configuration keys in the key table of section 13, with a closed schema.
4. Its tests and its ASD-STE100 documentation in the same change.
5. For a Grafana feature: a change of its importer class from "unsupported" to "mapped", with a fixture.
6. For a change of the document schema: a new `format_version` (4.42).
7. For a new data source: a new variant of the source enum and a new query kind in the format. It also needs a lexer dialect and a frame mapping table (section 8).

## 2. Decisions

### 2.1 How to read the table

Each line gives one design rule. The column "Section" names the section or the paragraph that holds the full rule. A line of this table does not replace its rule.

| # | Decision | Section |
|---|---|---|
| D1 | Name Hune: binary `hune`, metric prefix `hune_`, repository `ProcurAuth/hune`. | 1.1, 19 |
| D2 | Licence Apache-2.0. First version 0.1.0. Version 1.0.0 after M7. | 17, 18 |
| D3 | One static glibc binary with subcommands (D198). | 3.1, 17 |
| D4 | Cargo workspace of six crates: `hune-core`, `hclconf`, `hune-store`, `hune-source`, `hune-grafana`, `hune`. | 3.2, 3.3 |
| D5 | `hune-core` holds the format, limits, ids, canonical JSON, etag, ClickHouse lexer, macros, variables, escaping, interval rule and frame types. It also holds the alert document, the Math parser and the Rust copies of 9.15 and 9.22 (22.1, 23.12, 28.11). It does no I/O. | 3.2, 3.4 |
| D6 | HTTP server: `hyper` 1.x with an own small router (about 30 routes, the page route `/alerts`, and 23 more with `alerting.enabled = true`, 30.3). No axum. | 3.8, 6 |
| D7 | Own versioned and closed JSON format, member `format_version` (the value is 3, 4.42), with the concepts of Grafana v2. | 4.1 |
| D8 | One dashboard is one document: one file or one row. The member `uid` equals the location. | 4.5, 5.9, 5.24 |
| D9 | Folders have one level. Id and uid rule `^[a-z0-9][a-z0-9-]{0,39}$`. Each dashboard is in one folder. Grafana root dashboards go to the folder `general`. | 4.3, 4.41, 15 |
| D10 | SQL is an array of lines. | 4.16 |
| D11 | Canonical bytes: fixed member order, two-space indent, final line end. The etag is the SHA-256 (hex) of the canonical bytes. | 4.38, 4.39 |
| D12 | The limits are constants of the format. The parse limits of an alert are constants too. The run budgets of the alert module are keys. | 4.35, 23.23, 29.1 |
| D13 | The server reads every released `format_version`. A pure reader chain upgrades an older document in memory when the server reads it. A save writes the current format. A format change follows expand and contract over two releases. A stored document that is invalid, or of a format above the current one, is never served: 422 `stored_document_invalid`. | 4.42, 5.6, 5.8 |
| D14 | Volume layout: `<root>/<folder>/<uid>.json`, `_folder.json`, `.history/<uid>/<n>.json` and `<n>.meta.json`. An alert adds `<root>/<folder>/<uid>.alert.json` and `.history-alert/<uid>/<n>.alert.json`. | 5.9, 5.11, 22.10 |
| D15 | Volume write order: history first, temporary file with `O_EXCL`, write, fsync, etag check under the lock of the uid, rename, directory fsync. | 5.13, 5.14 |
| D16 | Volume: polling every `storage.volume.rescan_interval`. No inotify. | 5.17 |
| D17 | Volume: one Hune instance for one volume, also when it is read-only. A writable volume holds `flock` on `<root>/.hune/lock`. A read-only volume holds `flock` on the root directory. A second instance stops at start. Several instances need PostgreSQL. | 5.16 |
| D18 | Volume: no symbolic link is followed or created. The root is absolute and canonical. | 5.12, 5.19, 5.21 |
| D19 | PostgreSQL: the document is `text`, not JSONB. Four tables, the twelve tables of the alert module from schema step 4 (26.3), one table from schema step 5 (26.3a), and from schema step 6 the destination columns and the drop of that table (26.3b). Client `tokio-postgres`, `deadpool-postgres`, `tokio-postgres-rustls`. | 5.23, 5.24 |
| D20 | The PostgreSQL store makes and upgrades its own schema at start, in the same binary, with the owner role under an advisory lock. No command, no Job and no init container does it. The pool uses a role with DML rights only. A binary of schema number M works when K <= M <= N, where N and K are in the schema row. | 5.24, 5.25, 5.28, 5.29 |
| D21 | Optimistic lock by etag and expected folder in one transaction that also inserts the version row (409 `conflict`). Idempotent saves by `save_id`; a reused `save_id` gives `idempotency_key_reused`. | 5.5, 5.27 |
| D22 | No LISTEN/NOTIFY. Each instance polls the catalog every `storage.postgres.poll_interval`. Each panel query carries the etag of its dashboard. | 5.30, 3.13, 7 |
| D23 | Reads come from the in-memory catalog while the PostgreSQL primary node is away. Writes need that node. PostgreSQL 15 to 18. | 5.31, 5.32 |
| D24 | Reference HA: CloudNativePG. Failover test: a three-node Patroni cluster in Docker. | 5.32, 16 |
| D25 | One `Store` trait, one conformance suite, `copy-store` in both directions. | 5.3, 5.33, 5.37 |
| D26 | The block `access { mode = "open" \| "authzen" }` MUST be in the file. Run-time choice only, no Cargo feature. | 11 |
| D27 | Mode `open`: no authentication, no token, no PDP, subject `-`, ProcurAuth routes answer 404, `config.warning` at start, the two keys `server.history` and `server.export` give the ceiling of the history and of the export. | 11 |
| D28 | Mode `authzen`: PEP on `procurauth-pep` and `procurauth-core` (git, full commit, `default-features = false`, vendored) with an own rustls `PdpTransport` on a bounded blocking pool. | 3.7, 11 |
| D29 | Tree `service/folder/dashboard` and `service/source` (depth 2). With the alert module, also `service/folder/alert` and `service/channel`. Service id = `access.identity.audience`. | 11, 27.3 |
| D30 | Actions `dashboard.read`, `dashboard.view_query`, `dashboard.write`, `source.query`. Ceilings `max_rows` and `max_duration`. No budget in v1. With the alert module, also `alert.read`, `alert.write`, `alert.control`, `channel.notify` and `alert.channel.write`, with no ceiling. | 11, 27.5 |
| D31 | PDP down: 503 `pdp_unavailable`, fail closed; kept answers serve until `cache_ttl`. An unknown uid gives no existence leak. | 11 |
| D32 | `DataSource` trait. ClickHouse over HTTP(S) with an own thin client (`hyper`, `rustls`), format `JSONCompactEachRowWithNamesAndTypes`. | 8 |
| D33 | Labelled blocks `clickhouse "<id>"` (1 to 64). Credentials from `password_env` or `password_file`. Real certificate checks. | 8, 13 |
| D34 | Per-source limits, semaphores per source and per subject, bounded wait queue, `query_id` and `log_comment`. Cancellation by connection close; no `KILL QUERY`. | 8 |
| D35 | Only the server builds SQL. A viewer sends no SQL. Context-aware escaping driven by the ClickHouse lexer. A ClickHouse SQL text can also use the query parameters of ClickHouse (`{name:Type}`), with a closed list of types: the value goes in the URL as `param_<name>`, never in the SQL text (7.6a). | 7, 8 |
| D36 | One statement whose first keyword is `SELECT` or `WITH`. The ClickHouse account is the real boundary. | 7, 8 |
| D37 | The 5 macros and the interval rule. | 7 |
| D38 | Front end: native ES modules in `web/`, no bundler, no npm, no build step; `build.rs` embeds each file with its SHA-256; hashed asset URLs. | 9 |
| D39 | CSP without `'wasm-unsafe-eval'` and without inline script in v1. | 12 |
| D40 | The ClickHouse Dash chart engine is copied at a recorded commit, with a lock file and the MIT notice. Hune owns the copy. | 9 |
| D41 | All 7 panel types in v1, each limited to the options of the real panels. Light and dark themes. English only. axe-core in the browser tests. | 4.27 to 4.33, 9 |
| D42 | One documented columnar JSON frame. 64-bit integers, large integers and decimals travel as exact text. Time as Unix seconds. | 7 |
| D43 | One HTTP request for each panel query. The binary compresses only its static files, with gzip, one time at start. Decimation in SQL and in the chart engine. | 7, 9 |
| D44 | `filterByValue`, `groupingToMatrix`, long-to-wide and panel reuse run in the browser as pure functions. | 4.25, 9 |
| D45 | Viewer first, editor second; both in 1.0. Editor v1: source text first. Visual editors for overrides, mappings, links and transformations in v1.1. | 10 |
| D46 | Save with `If-Match` and `Idempotency-Key` (`save_id`). The draft stays in `localStorage` until the save succeeds. Conflict screen with three choices. | 10, 6 |
| D47 | History list, read-only view, diff and restore (a new version). A delete writes a tombstone version; only `hune restore` restores the dashboard, and a create of its uid gives `already_exists`. | 5.4, 5.15, 5.40, 10 |
| D48 | Public dashboards and short links are removed. Hune has no "Share" button: the URL of the browser holds the view. | 1.4, 15 |
| D49 | `hune import-grafana` reads exported files only. Dry run by default. Four classes. Exit code 1 for a loss that is not accepted. | 15 |
| D50 | Verification on the 10 real dashboards: expanded SQL equal to Grafana `executedQueryString`, then a side-by-side visual check. | 15, 16 |
| D51 | HCL read by `hclconf`: closed schema, no default value, `_env` and `_file`, literals only, generated reference. | 13 |
| D52 | `hune check-config`, `print-config` and `print-reference`. No environment variable is read unless an `_env` key names it. | 3.4, 13 |
| D53 | JSON logs on stdout with an `event` field; metrics with the prefix `hune_`; the `telemetry` block with an own OTLP/HTTP exporter. The exporter is part of 1.0 and is not optional. | 13, 14, 18 |
| D54 | Durable audit in the store: the history version comes before the effect. Log line `dashboard.changed`, and `alert.changed` for an alert. | 5.14, 14, 26.19 |
| D55 | Two listeners: `server.listen` for the page and the API, `server.ops_listen` for `/livez`, `/readyz` and `/metrics`. | 3.8, 14 |
| D56 | `/readyz` fails only until the catalog loads one time. `hune health` is the container health check. | 14 |
| D57 | Graceful shutdown with a bounded grace. Request size and concurrency limits. Security headers and the CSRF guard. | 12, 14 |
| D58 | All tests run in Docker, in the layers of Q15. | 16 |
| D59 | GitHub release with amd64 and arm64 tarballs and `SHA256SUMS`. Image `FROM scratch`, built locally, never pushed. Compose examples; K3s example. | 17 |
| D60 | Milestones M0 to M7. The use of Hune in place of Grafana starts after M4, in volume storage and mode `open`. | 1.6, 15, 18 |
| D61 | Unused. | 18, 19 |
| D62 | Out of scope: the alert rules, contact points and policies of Grafana, MongoDB (until the milestone MMG, 18.10b), annotations other than the query annotations of 4.5b, library panels, organisations, teams, plugins, public dashboards, short links. | 1.4, 1.7 |
| D63 | URL contract: `/d/<uid>/<slug>`; query names `from`, `to`, `var-<name>`, `refresh`, `viewPanel`. No path prefix in the configuration: Hune serves the root, the proxy removes each prefix, and one Hune can have two or more prefixes. Relative URLs only, with a `<base href>` from the depth of the path of the request; a relative `Location`; `alerting.public_url` is the one absolute URL. An nginx `map` with no prefix for the old Grafana URLs. | 6, 9, 12.6a, 15 |
| D64 | Time model: the browser resolves relative times to epoch milliseconds; the server gets absolute values and checks `from < to`; `timezone` is `browser` or `utc`. | 4.4, 4.6, 7, 9 |
| D65 | API: the specification lists every route; errors are `{"error": {"code", "message", "retryable"}}` with a closed code table; the API has no version. | 6 |
| D66 | Backup and restore: `hune export` and `hune import`; volume also by file copy or git; PostgreSQL also by CloudNativePG backups; CI restore drill. The tools carry the alert documents, never the state of alerting. | 5.38, 5.39, 5.41, 16, 22.20 |
| D67 | ClickHouse account contract (read-only profile, constraints, `SELECT` only, no `SOURCES` grants, no `KILL QUERY`) and supported versions. | 8 |
| D68 | Display names rule for `byName` and `byRegexp`. `byRegexp` uses the Grafana form `stringToJsRegex`: `/body/flags` adds no anchor, and a plain text is an exact match. The parity harness checks the headers. | 4.17, 4.24, 9 |
| D69 | Value encoding: Unix seconds; exact text for 64-bit integers and decimals; charts lose precision above 2^53. | 7, 9 |
| D70 | Confidentiality: real exports, captured Grafana answers and screenshots never enter the repository. | 15, 16 |
| D71 | Open questions: the users of the public dashboard, the content of the 142 queries, the ClickHouse version that the target uses. | 19 |
| D72 | Field default `no_value` (Grafana `noValue`, 12 real panels), in `fields.defaults` only. | 4.18 |
| D73 | Eight history version kinds: `create`, `save`, `restore`, `move`, `delete`, `import`, `external`, `migrate`. `saved_by` is a subject, `-`, `external`, `import-grafana` or `seed`; these four texts are reserved. An alert has seven kinds: `create`, `save`, `restore`, `move`, `delete`, `enable` and `disable`. | 5.2, 5.11, 22.15 |
| D74 | A validation error has the members `pointer`, `code`, `message`, `line` and `column`. | 4.37 |
| D75 | The client always gives the uid in the document that it creates. The server never makes a uid; a uid that exists gives `already_exists`. | 4.3, 5.4 |
| D76 | The block `storage.postgres.owner` is optional. Without it, the application role is the owner role. The start stops when the owner role has a power of 5.25 (item 1) or is a member of the application role, or when the application role has such a power. A superuser has every power and passes the check of a power. The owner role can be the application role: then no check of membership applies. The platform makes the database and both roles. Hune never makes a role or a database. | 5.25, 5.28, 5.29 |
| D77 | The document member `refresh` is `null` or one value of the constant `REFRESH_CHOICES`: `10s`, `30s`, `1m`, `5m`, `15m`, `30m`, `1h`, `2h`, `1d` (the `refresh_choices` of section 6). The importer maps another Grafana value to the next larger choice, class `changed`. | 4.6, 4.35, 6, 15 |
| D78 | A regular expression of a document uses one common subset that `hune-core` checks and the browser uses. | 4.24 |
| D79 | PostgreSQL is a data source from the milestone MPG: the block `postgres "<id>"`, the dialect of 7.19 to 7.26 and the client of section 8a. It reads only: the role, the session, the transaction and the grammar all refuse a write. The security choices are open questions, with the defaults of section 8a (19.32). | 7.19 to 7.26, 8a, 13.12a, 19.32 |
| D80 | A schema step is released once and never edited. Each later change is a new numbered step that loses no data and only adds. A step that can lose data is never automatic. | 5.24, 5.28 |
| D81 | The update of a PostgreSQL deployment is progressive. The old and the new binary run together inside the window, with no stop of the Deployment. A return to an old schema is a restore of a backup. | 5.28, 5.41 |
| D82 | Kafka is a data source from the milestone MKF: the block `kafka "<id>"`, the query language of 7.38 to 7.47 and the client of section 8c. One kind serves Apache Kafka and Redpanda. The security choices are open questions, with the defaults of section 8c (19.41). | 7.38 to 7.47, 8c, 13.12d, 19.41 |
| D83 | A Kafka source only reads. It never produces, commits an offset, joins a group or changes a topic. The client sends only the nine requests of 8c.5, at fixed versions, and the encoder holds no other API key. | 8c.3, 8c.5, 16.18 |
| D84 | The Kafka client is code of Hune on the wire protocol, with no Kafka crate. The decompressors of gzip, snappy, lz4 and zstd are crates behind the feature `kafka-codecs`, off in `hune-source` and on in `hune`. | 8c.1, 8c.2, 17.9 |
| D85 | A query `messages` reads a range of offsets that Hune knows before the first fetch. A range above `max_scan_offsets` is refused before the first fetch. The filter runs in Hune. | 7.41, 7.42, 8c.6, 8c.7 |
| D86 | A key or a value is text, JSON or base64 by the mode of the query. A decode fault is an error, never a repair. Avro, Protobuf and a schema registry are out. | 7.16f, 7.41 |
| D87 | The Kafka account is read-only by its ACLs: `Read` on the listed topics and `Describe` on the listed groups. The probe refuses more rights with the authorized operations of KIP-430, and refuses a broker address outside `brokers`. | 8c.4, 8c.13, 8c.14 |
| D88 | A value of a variable is a typed operand of a Kafka filter and nothing else. A topic, a group, a partition, a name, a pointer and a time of the range never take a value. | 7.45, 7.46 |
| D89 | The query `lag` reads the committed offsets with OffsetFetch and never joins the group. Lag is a value at the time of the query: Hune keeps no past series. | 7.43, 8c.16 |
| D90 | Alerts are Part 9, a minor version. An alert is a closed JSON document of alert format 1 and a second document kind of the one `Store` trait. Its folder is its group. | 22.1, 22.14 |
| D91 | A volume and a PostgreSQL store both write alerts, unless `storage.read_only` is `true`. A volume file `<uid>.alert.json` is written as a dashboard file. The state of the alerts of a volume is a SQLite file, or a PostgreSQL database named by `alerting.postgres`. Schema step 4 adds twelve tables, expand only, and K stays 3. | 22.10, 22.11, 26.1a, 26.1b, 26.3 |
| D92 | An alert has 1 to 8 queries. Each query is the panel query object of 4.15 with the alert profile of the same validator, on each source kind of section 8. | 23.3, 23.4 |
| D93 | An alert query has no variable, no `hide` and no `lookup`, and `max_data_points` is mandatory. The leader computes the range from the frozen start of the run, an exception to 7.3. | 23.4, 23.5, 24.2 |
| D94 | An alert has 0 to 16 expressions of four kinds: Reduce, Math, Resample and Threshold. An expression reads only earlier refs, and a ref that feeds nothing is a save error. | 23.13, 23.22 |
| D95 | A Math expression is one line of a closed grammar: 1,024 bytes, 256 tokens, depth 32. The join of labels follows Grafana, and a join that Grafana leaves undefined is a run error. | 23.15, 23.16 |
| D96 | The condition is the one Threshold of the alert. Each of its levels has its own severity `info`, `warning` or `critical`, so a valid Threshold has 1 to 3 levels. It has one operator, strict bounds and no recovery threshold. The alert has no severity member. | 23.19, 23.20 |
| D97 | The server converts frames with a Rust copy of the long-to-wide of 9.22 and a table rule. It writes values with a Rust copy of the value text of 9.15. Shared vector files test both copies. | 23.9 to 23.12, 28.11 |
| D98 | A run is `decided`, `no_data` or `error`. A NaN, an infinity or a null at the condition is an error. The members `if_no_data` and `if_error` are mandatory, with four values and no preselected value. | 24.5, 24.7 |
| D99 | The members `fire_after` and `keep_firing_for` are mandatory, and `null` means none. A series that a decided run misses counts as clear. A failed run never resolves a series. | 24.7, 25.2 |
| D100 | A document opts in to each of the six panel types `status`, `clock`, `treemap`, `service_graph`, `calendar_heatmap` and `xyzchart`, and no configuration key exists. A type enters complete (format, page, editor, preview, importer, tests, documents) or it does not enter. | 1.7, 18.13, 18.14, 4.33h to 4.33m |
| D101 | The six types are values of the enum `type` in format 3, with no reader step, and `FORMAT_VERSION` stays 3. The optional member `worse_when` joins format 3, and an older binary refuses a document with such a panel. | 4.13, 4.18, 4.42 |
| D102 | The type names are `status`, `clock`, `treemap`, `service_graph`, `calendar_heatmap` and `xyzchart`. A name of two words with no Grafana id is snake_case, and `xyzchart` follows the id of its plugin and its sibling `xychart`. | 4.13 |
| D103 | Each `options` object of the six types is closed, and each member is necessary. A missing member gives `missing_member`, `null` means that the page chooses, and no default fills a member. | 4.26, 4.33h to 4.33m, 4.38 |
| D104 | A `status` panel draws one card: its fill is the colour of the worst item, and its lines list the items in trouble. The rank of an item is its active threshold step, and the optional member `worse_when` says which end of the steps is the bad end. | 4.18, 4.33h, 9.19j |
| D105 | A `clock` panel has no query, so it has no `data`, `transforms`, `fields` and `repeat`, and no `reuse` names it. A closed set of 21 pattern tokens gives its text, and one page timer drives all clocks, with no `setInterval`. | 4.13, 4.15, 4.33i, 9.19k |
| D106 | The object that is coloured decides: a field value uses the field colour (4.19), and an aggregate of a grid cell uses the `color` object of 4.33c. The default mode is `thresholds` for `status`, `treemap` and `service_graph`, and `palette` for `xyzchart`. | 9.14, 9.16, 4.33c, 4.33l |
| D107 | A `service_graph` panel draws one edges frame and an optional nodes frame (D180). The closed options are `source_field`, `target_field`, `color_field` and `label_field`, and the optional `width_field` and `fit_width`. The layout is layered and deterministic, and the caps are 200 nodes and 1,000 edges. | 4.33k, 9.19m |
| D108 | An `xyzchart` panel draws a 3-D scatter on a canvas with its own perspective projection, with no WebGL and no library. The cap is 20,000 points, and a native button or a key does each action of the pointer. | 4.33m, 9.19o |
| D109 | A `treemap` panel draws one table as nested tiles, with five tilings, a field colour and a path separator. The caps are 5,000 rows, 10,000 nodes and 8 levels. | 4.33j, 9.19l |
| D110 | A `calendar_heatmap` panel draws one cell for each day in the zone of the dashboard, with the colour scale of the heatmap. It never cuts the data, and the caps are 500,000 rows and 3,660 days. | 4.33l, 9.19n |
| D111 | The frame state `data-limit` shows the message of a cap of `status`, `treemap`, `service_graph`, `calendar_heatmap` and `xyzchart`. The other limit states keep their names, and the clock has no such state. | 9.11 |
| D112 | A `clock` has no preview. The types `status`, `treemap`, `service_graph` and `xyzchart` share the family `box`, which draws the plot box only, and `calendar_heatmap` has its own family. | 9.11, 9.19n |
| D113 | Each of the six types loads its style sheet on first use, with its module, through one helper. The first draw waits for both, and a sheet that fails gives the state `error` with "Retry". | 9.2, 9.11 |
| D114 | The measure of the page budget counts every module that `import()` can load. A dashboard that has none of the six types downloads none of their bytes. A test limits the static closure of `main.js` and `dashboard.js` to 809 KB. | 9.30 |
| D115 | A member that a plugin ignores is `dropped` and never mapped. A panel whose shape changes is `changed`, and Hune keeps its own closed rule and never copies a fault of a plugin. | 15.5, 15.6 |
| D116 | The modules of the six types have no `innerHTML`, `eval`, `new Function`, `setInterval` and no regular expression built from data. Each cap counts before the work, a composite key is a nested map, and a leak case for each type checks that nothing stays after a dashboard change. | 9.19j to 9.19o, 16.10a |
| D117 | The scope list of 18.13, the ranges of sections in 4.26 and 15.6, the one-frame lists of 4.15 and 4.34 and the default range of 9.14 name every panel type that exists. | 4.15, 4.26, 4.34, 9.14, 15.6, 18.13 |
| D118 | A `clock` has 16 `options` members, and the zone line and the caption have the fixed size 12 px and the weight 400. The pattern set has 21 tokens. | 4.33i, 9.19k |
| D119 | The cap of an `xyzchart` stays at 20,000 points. The draw of 20,000 points takes 88 ms to 204 ms in the software canvas of the test host, and the budget of B505 is 250 ms. | 4.35, 9.19o |
| D130 | Prometheus is a data source from the milestone MPQ: the block `prometheus "<id>"`, the query language of 7.50 to 7.59 and the client of section 8d. One kind serves Prometheus and the servers that copy its HTTP API. The security choices are open questions, with the defaults of section 8d (19.41p). | 7.50 to 7.59, 8d, 13.12p, 19.41p |
| D131 | The query of a Prometheus panel is PromQL text in the member `sql`. Hune reads it with a lexer and never parses it. The optional member `instant` gives the type of the query, with no new `format_version`. | 4.15, 7.51, 7.52 |
| D132 | A value of a variable enters PromQL only as the text of a label matcher, inside its quote marks. It never becomes a name, a function, a duration, a number or an operator. The property PP proves it on the final text. | 7.53, 7.55 |
| D133 | A Prometheus source only reads. The client sends only the six requests of 8d.5, and no other path exists in the code. With `flags_check = "required"`, the probe refuses a server with a write route or an admin route on. | 8d.3, 8d.5, 8d.11, 8d.12 |
| D134 | The Prometheus client is code of Hune on the HTTP client of the ClickHouse source, with no new crate. | 8d.1, 8d.4, 17.9 |
| D135 | The frame of a Prometheus query has the long form: `Time`, one text column for each label and `Value`. The page makes the series with the long-to-wide, and the legend of Grafana is the property `display_name`. A native histogram is an error. | 7.57, 9.13, 9.22 |
| D136 | The step of a range query is the interval of 7.4 with the scrape interval as its floor, and at least the range divided by 11,000. The times start and end on a multiple of the step, in UTC. | 7.51, 7.54 |
| D137 | The query of a Prometheus variable is `label_names()`, `label_values(<label>)` or `label_values(<selector>, <label>)`. Hune has no `metrics()` and no `query_result()`. | 7.56 |
| D138 | A warning of the server is an error, because it can mean a partial result. A count of series or rows above a cap is an error, never a cut. | 8d.6, 8d.8 |
| D139 | A Prometheus annotation runs a range query with a step of 60 s at least, and it merges the active samples of each series into regions with the rule of Grafana. | 7.58 |
| D140 | MySQL and MariaDB are a data source from the milestone MMY: the block `mysql "<id>"`, the dialect `mysql` of 7.60 to 7.68 and the client of section 8e. One kind serves both products, and the client finds the product in the handshake. The security choices are open questions, with the defaults of section 8e (19.42). | 7.60, 8e, 13.12e, 19.42 |
| D141 | The MySQL client is code of Hune on the client protocol, with no MySQL crate. The SHA-1 of `mysql_native_password` comes from `ring`, which the graph already holds. A measure chose it over `mysql_async` (8e.17). | 8e.1, 8e.17, 17.9 |
| D142 | A MySQL source is read-only on four sides: an account with `SELECT` grants only and no role, a pinned session with `transaction_read_only`, a `START TRANSACTION READ ONLY` for each query, and a closed grammar. The SQL goes in one `COM_STMT_PREPARE`. | 8e.3, 8e.5, 8e.6, 8e.13 |
| D143 | Hune pins the session of each MySQL connection: `sql_mode` (the default of MySQL 8.4), `utf8mb4`, `time_zone = '+00:00'` and `transaction_read_only = ON`. It reads them back on each new connection and after each `COM_RESET_CONNECTION`. | 8e.5, 8e.10 |
| D144 | The MySQL lexer refuses each form that a server can read in another way: executable comments, hints, nested comments, a `--` before a control byte, and an open token. A free value enters a `'...'` or a `"..."` string with `''` or `""` and `\\`, or a code literal of 7.8. | 7.61, 7.62, 7.64 |
| D145 | The MySQL grammar refuses the user and system variables, `:=`, `?`, the words of a write and of a locking read, an introducer other than `utf8mb4` and `binary`, and a closed list of functions. | 7.65 |
| D146 | A MySQL column of a binary string, a geometry or a vector type gives `422 query_error` before the query runs. A zero date gives `null`. `BIGINT` and `DECIMAL` give `number_text`. | 7.67 |
| D147 | A MySQL query stops by `KILL QUERY` on a short connection of the same account, then a close of the connection. A killed connection never goes back to the pool. | 8e.8, 8e.10 |
| D148 | The MySQL login uses one plugin, the key `auth_plugin`: `caching_sha2_password` with TLS only (C30), or `mysql_native_password`. No RSA path, no clear text plugin, no `client_ed25519` and no `parsec`. | 8e.4, 13.12e, C30 |
| D149 | Hune supports MySQL 8.4 LTS and newer, and MariaDB 11.4 and newer. The probe refuses another product of the same protocol. | 8e.15 |
| D150 | Redis is a data source from the milestone MRD: the block `redis "<id>"`, the query language of 7.80 to 7.89 and the client of section 8f. One kind serves Redis, KeyDB and Valkey. The security choices are open questions, with the defaults of 19.41r. | 7.80, 8f, 13.12r, 19.41r |
| D151 | A Redis source only reads. It never writes a key, runs a script, selects a database or changes the configuration. The client sends only the commands of 8f.5, and the encoder holds no other command name. | 8f.3, 8f.5, 16.18 |
| D152 | The Redis client is code of Hune on RESP2, with no crate. The connection never asks for RESP3. TLS uses `rustls` as each other link. | 8f.1, 8f.4 |
| D153 | A query reads only the keys of the patterns of `keys`, a list with no default. Hune never reads the value of a key of a pattern of `redact`, a list with no default. A pattern is one key or one prefix. | 7.83, 13.12r |
| D154 | The Redis account is an ACL user with read commands only. With `account_check = "acl"`, the probe reads the rules of its own user with ACL GETUSER. The key has no default, and `none` gives the warning W15. | 8f.13, 8f.14 |
| D155 | A value of a variable becomes a key, or a part of a key, and nothing else. The key matches a pattern of `keys`, and the client sends it as one bulk string. | 7.87 |
| D156 | Each Redis command has a bounded cost: a walk has a step cap, GETRANGE has a byte cap, a range has a count cap. KEYS, HGETALL, SMEMBERS and SORT do not exist in the code. | 7.85, 7.86, 8f.7 |
| D157 | A query `slowlog` gives the id, the time, the duration and the command name of an entry, and never an argument or the client. | 7.84 |
| D158 | A Redis source reads the database 0 of one standalone server: no cluster, no Sentinel, no SELECT. | 7.83, 8f.4 |
| D160 | A query can have a lookup. The server runs the query, then the lookup with the keys of its frame, and answers one joined frame in one request. The keys never come from the request, and the page never joins a lookup. | 4.25b, 7.90, 7.93 |
| D161 | The optional closed member `lookup` (`source`, `sql`, `key`, `match`, `fields`) of a query joins format 3 with no new version. A lookup counts as one query, a repeated panel has none, and a variable or an annotation has none. | 4.25b, 4.38, 4.42 |
| D162 | The reserved placeholder `$__keys` is valid only in the text of a lookup: in code for ClickHouse and PostgreSQL, and as a whole leaf with a `json` format for MongoDB. The keys are free text under P, PG and PM, and `$__adhocFilters` is refused with a lookup. | 7.91, 7.92, 7.98 |
| D163 | Two values join when their canonical key texts are equal byte for byte: a text, an integer text, or an integer below 2^53. Another value gives `bad_key`, a repeated match value gives `duplicate_match`, and the rule exists in Rust only. | 7.94 |
| D164 | The frame has the rows and the columns of the query in their order, with the columns of `fields` after the key column. A key with no match gets null cells, and the frame member `lookup` gives the keys, the rows and the time of the lookup. | 7.16, 7.95 |
| D165 | The distinct keys stop at `server.lookup_max_keys` (1 to 10,000, default 1,000), and the rows of the lookup stop at the count of the keys. The size of the output is checked against the lower `max_result_bytes` before the server builds a cell. | 7.96, 13.8 |
| D166 | The query and its lookup pass their admissions one after the other and never hold a permit or budget bytes while they wait. The admission of the lookup takes one reservation for 2 × the bytes of the first frame and for its own result, and the server releases it before it writes the answer. The lookup gets the rest of `max_duration`. | 7.93, 7.96, 8.8 |
| D167 | The error `lookup_invalid` has a closed list of seven reasons, and each error of a query with a lookup has the member `part`. Each part writes its own `query.run` line, and Inspect shows the text of the lookup only with `source.query` on the two sources. | 6.8, 7.97, 14.7 |
| D168 | No PDP action is new: a run asks `dashboard.read` once, and a save asks `source.query` on the source of each lookup. A preview asks it as one more other permission and takes the lower value of each ceiling. | 7.99, 11.21, 12.18 |
| D169 | The query side has the kinds `clickhouse`, `postgres`, `mongodb` and `kafka`, and the lookup side has `clickhouse`, `postgres` and `mongodb`. The kinds `prometheus`, `mysql` and `redis`, and each later kind, are refused on both sides until their sections give a rule of `$__keys`. The importer never makes a lookup. | 7.99, 15.6 |
| D170 | An alert has at most one open incident of each kind, `firing` and `error`. The members of a `firing` incident are its series. Its level is the highest level of its members in the state `firing`. | 25.3, 25.4, 25.7 |
| D171 | `notify` holds 1 to 4 escalation steps. A step goes out at the opening plus its delay plus `alerting.group_window`, when the incident is open and no silence covers it. A skipped step never goes out later. | 25.8 |
| D172 | A rise of the level sends one RAISED message to the channels that the incident reached. A fall sends nothing. RECOVERED goes to the channels that got a message, and no silence stops it. No acknowledgement exists. | 25.7, 25.10 |
| D173 | Channels are the named blocks `channel "<name>"` of `hune.hcl`: `portal`, `webhook`, `telegram`, `discord` and `email`. A secret comes only from `_env` or `_file`. A block with a bot token is a bot (D189). | 28.1, 28.7, 29.5 |
| D174 | A message has fixed lines with the series keys, their values with the unit and their levels. An alert can set a Message and a line of each series, with closed variables `{{name}}`. Hune lists fewer series to fit a channel and never cuts a key, a value or a Message. A template that can be too long is refused at save. | 25.10, 28.3 |
| D175 | A series key has at most 512 bytes and no character that 24.6 rule 4 refuses, else the run is an error. Each decided run stores the value and the level of each series for `alerting.value_retention`. | 24.6, 24.9 |
| D176 | A silence is state, not a document: one alert, one folder, or one series of one alert, for at most `alerting.max_silence`. It suppresses the rows `opened`, `raised` and `repeat` at their render, and it is not retroactive. | 25.13 |
| D177 | The actions are `alert.read`, `alert.write`, `alert.control`, `source.query`, `channel.notify` and `alert.channel.write`. Hune checks them at save, at the dry run and at the routes, and never at run time. | 27.6, 27.7 |
| D178 | The dry run runs a draft once, writes nothing and sends nothing. It shows the value of each ref and the level of each series, and it needs `source.query` on each source. | 24.11, 30.12 |
| D178a | The run query route runs the one query of a draft and gives its raw result. It writes nothing, sends nothing and needs the rights of the dry run. It is the one route that shows the text of a refusal of the source. | 30.12a, 33.18 |
| D179 | One leader holds a session advisory lock. Messages go through an outbox, state first. The block `alerting` is closed and strict, with no default. The run budgets are keys, and the parse limits are constants. | 26.10, 26.13, 29.4 |
| D180 | A `service_graph` can have one extra query, and its frame is the nodes frame. The nodes frame copies the nodes frame of the Node Graph of Grafana: fixed field names, one mechanism for the title, the group, the column and the value of a node. The list of names is closed, and another name is an error of the panel. | 4.33k, 9.19m |
| D181 | With a nodes frame, the nodes are its rows: a node with no edge shows, and a node has its own value. An edge that names a node with no row is an error, as in Grafana. The colour field has one name in both frames, so one override colours both. | 9.19m, 9.22a |
| D182 | The field `group` gives one band for each group: a box across the picture around the nodes of the group. The field `rank` gives the column of each node, a whole number from 0 to 199 that each node gives, as `fixedX` of Grafana. The field `rank_title` gives the title of the column. | 9.19m |
| D183 | The optional members `width_field` and `fit_width` join format 3 with no new version. The width of an edge is the rule of the service map of ClickHouse Dash, 1.25 to 3.5 px. `fit_width` scales the picture to the width of the panel, from 0.75 to 1, so a node stays a target of 24 px. | 4.33k, 9.19m, 4.42 |
| D184 | The legend of a treemap gives the steps of the thresholds of its colour field, with the texts of the Grafana legend. A tile gives the display text of its colour value after its size. The header of an open group is a filled strip, and the strip and the edge of the first level are stronger. | 9.19l |
| D185 | Superseded by D189: a choice of a Discord channel for a whole block, kept in the state database. | 26.3a, 28.7, 30.17 |
| D186 | One instance has one store: the block `storage.volume` or the block `storage.postgres`. The key `storage.read_only` is mandatory and has no default. Dashboards and alerts are editable on both stores, or read-only on both. | 5.1, 5.42, 13.10 |
| D187 | The state of the alerts of a volume store is a SQLite file: `<root>/.hune/state.sqlite3`, or the file of `alerting.state_path`. The SQLite library is vendored in `vendor/libsqlite3-sys`, static, and only `hune-store/src/sqlite/` uses it. Alert definitions on a volume stay files. | 5.9, 5.16, 26.1b |
| D188 | The key `storage.postgres.seed_path` gives the first content of a PostgreSQL store. At start, `serve` creates the folders, dashboards and alerts that the store never held, with the subject `seed`. It never changes, moves or deletes a document. | 5.45 |
| D189 | A channel block with a bot token (Discord, or Telegram) is a bot. Only its token has a name. The destination is a Discord server, category and channel, or a Telegram chat, and the author chooses it in each alert. Nothing in the settings names it. The keys `channel_id` and `chat_id` stay as an optional lock of the operator. | 28.1, 28.6, 28.7, 29.5 |
| D190 | A step item is a text, for a fixed channel, or an object with `channel`, `to` and `label`, for a destination of a bot. An alert with one object item has format 2. Any other alert has format 1. A save asks `alert.channel.write` for each destination that is new or changed. | 22.2, 22.8, 27.7 |
| D191 | A pair and a row of the outbox hold the destination, and it is frozen when the incident opens. Schema step 6 adds the column and puts it in two keys. A string item names a fixed channel only: a string item that names a bot is refused with `not_permitted`. | 22.2, 25.8, 26.3b |
| D192 | The page picks a destination with `GET /api/channels/{name}/targets`. For Discord, it gives servers, categories and channels. For Telegram, it gives the chats seen in 24 hours, and a find route gives one more chat. No route chooses a destination for a whole bot. | 28.6, 28.7, 30.17 |
| D193 | A test takes a destination. In the alert builder, it sends the real message of the draft with the word TEST. On the page of a bot, it sends a fixed text. No test has a free text, and no new right exists. | 28.10, 30.17 |
| D194 | The Folder field of an alert is a text with the existing folders as a list of suggestions. A name that matches no folder makes the folder when the alert is saved, with `POST /api/folders` and `dashboard.write`. | 22.17, 30a.12, 30a.15 |
| D195 | Settings has two sections: Bots, for the tokens, and Channels, for the fixed targets. The pages never write the file and never ask for a token. They have no side panel and no mark for a read-only instance. | 30a.18, 30a.1 |
| D196 | Schema step 6 drops the table `hune_alert_channel_targets`, and its rows are lost. No code reads it, and Hune moves no row into an alert. A pod of schema 5 must stop before the step. Lint S4 names this one drop. | 26.3a, 26.3b, 26.5, 26.17 |
| D197 | A Message or a Line that can be too long for a channel is refused at save, at the dry run and in the test form. The check counts each variable at its bound, with 0 listed series. Hune keeps no fallback text. A send never cuts a text: a broken bound fails the row with the class `text_too_long`. | 28.3, 28.9 |
| D198 | The release binary is a static glibc executable. The target is `gnu`, the flag is `-C target-feature=+crt-static`, and the link makes a static-pie file with no dynamic loader. This replaces the musl binary of D3. The maintainer chose it. The reason is the rule of the maintainer for release binaries. No other reason is known. | 3.1, 17.2, 17.3 |

## 3. Architecture

### 3.1 One binary

The product is one static binary, `hune`, linked with glibc for `x86_64` and `aarch64`. It is a static-pie file with no program interpreter. The binary has the subcommands of the table. A subcommand reads the configuration file that `--config <path>` (short form `-c <path>`) names (section 13), with these exceptions:

- `version` and `print-reference` read no configuration file.
- `copy-store` reads two files, with `--from <path>` and `--to <path>` (5.37).
- `import-grafana` needs `--config` only with `--write` (section 15).

| Subcommand | Function | Section |
|---|---|---|
| `serve` | Run the server: page, API and ops listener | 3.5, 6, 14 |
| `check-config` | Check the configuration file, print every error, exit | 13 |
| `check-files` | Check the files of the volume, or of the seed directory, of the file with the checks of the start and of the save, print every fault, exit | 13 |
| `print-config` | Check the file, print the value and the source of each key, exit | 13 |
| `print-reference` | Print a complete configuration file from the key table | 13 |
| `health` | Call `/livez` on the ops listener (container health check) | 14 |
| `import-grafana` | Read exported Grafana files, report, write through the `Store` trait | 15 |
| `copy-store` | Copy a store into an empty store of either kind | 5.37 |
| `export` | Write a store as a volume layout in a directory | 5.38 |
| `import` | Read a volume layout into an empty store | 5.39 |
| `restore` | Restore a deleted dashboard or a deleted alert | 5.40, 22.20 |
| `version` | Print the version and the commit | 17 |
The subcommands `copy-store`, `export`, `import` and `restore` also carry the alert documents (22.20). The alert module adds no subcommand (29.12). `check-files` also checks the alert files of the volume (13.19a).

### 3.2 Workspace

The repository is one Cargo workspace with six crates. The ProcurAuth crates are git dependencies, vendored for offline builds (section 11, section 17).

| Crate | Kind | Role | Main direct dependencies |
|---|---|---|---|
| `hune-core` | library | Document format 3: types, closed parse, validation, canonical JSON, etag, limits, id rules. ClickHouse lexer, macros, variables, escaping, interval rule, frame types. The alert document, the Math parser and the Rust copies of 9.15 and 9.22 (Part 9). No I/O. | `serde`, `serde_json`, `sha2`, `ryu`, `regex` |
| `hclconf` | library | Strict HCL engine with a key table, written in Hune from section 13, with a `PROVENANCE` file. It is an own engine and not a copy of another HCL engine. The crate is pinned to `edition = "2021"`, and `PROVENANCE` records it: in edition 2024, `std::env::remove_var` is an `unsafe` function, and R5 forbids `unsafe`. | none |
| `hune-store` | library | The `Store` trait, the volume backend, the PostgreSQL backend, the SQLite state backend, the catalog, `copy_store`, the conformance suite (feature `conformance`) | `hune-core`, `tokio`, `tokio-postgres`, `deadpool-postgres`, `tokio-postgres-rustls`, `rustls`, `rustix`, `getrandom`, `socket2`, `rusqlite` (with the vendored SQLite) |
| `hune-source` | library | The `DataSource` trait, the ClickHouse HTTP client, the PostgreSQL client, the MongoDB client, the Kafka client, the Prometheus client, the MySQL client, the Redis client, the frame builder, limits, admission, cancellation | `hune-core`, `tokio`, `hyper`, `hyper-util`, `rustls`, `tokio-rustls`, `tokio-postgres`, `tokio-postgres-rustls` |
| `hune-grafana` | library | Grafana v1 and v2 JSON to format 3 and the loss report, as pure functions | `hune-core`, `serde`, `serde_json` |
| `hune` | binary | Configuration types on `hclconf`, the HTTP server and its router, the access glue (PEP and `PdpTransport`), the embedded `web/` files, telemetry, the command line, the leader, the scheduler and the dispatcher of the alert module (section 26) | the five crates above, `tokio`, `hyper`, `hyper-util`, `rustls`, `procurauth-pep`, `procurauth-core` |

Section 17 holds the complete list of permitted crates (`deps.lock.txt`) and the `cargo deny` rules. A new direct dependency needs a line in that list with its reason.

### 3.3 Dependency rules

The workspace dependency graph is fixed:

```text
                 hune (binary)
   +---------+------+------+------------+-------------+
   |         |             |            |             |
hclconf  hune-store  hune-source  hune-grafana  procurauth-pep -> procurauth-core
             |             |            |
             +-------------+------------+
                           |
                       hune-core
```

1. `hune-core` and `hclconf` depend on no crate of the workspace.
2. `hune-store`, `hune-source` and `hune-grafana` depend on `hune-core` only. They do not depend on each other.
3. Only `hune` depends on `hclconf`, `procurauth-pep` and `procurauth-core`.
4. The graph has no cycle. A test in the `policy` job of section 17 compares the graph with this list.

### 3.4 Code rules

These rules apply to all code of the workspace. The `policy` job of section 17 checks each rule on the source and on the dependency graph.

| Rule | Statement |
|---|---|
| R1 No I/O in the core | `hune-core` MUST NOT use `std::fs`, `std::net`, `std::env`, `std::process`, `tokio`, a clock or a random source. Time values and random bytes are arguments of its functions. |
| R2 One reader of the environment | Only `crates/hclconf/src/env.rs` reads the environment. `main` calls `CapturedEnvironment::capture_and_clear()` first, before any other thread starts. After this call, no library can read a variable such as `RUST_LOG`, `TOKIO_WORKER_THREADS` or `OTEL_*`. The check finds the pattern `std::env::(var|var_os|vars|vars_os|set_var|remove_var)\b` in each `.rs` file and exempts `crates/hclconf/src/env.rs` only. Tests (`tests/` directories) and `build.rs` files are not product code and are exempt. No file `crates/hune/src/config/env.rs` exists. |
| R3 No process spawn | No code uses `std::process::Command` or an `exec` function. |
| R4 One writer of files | Only `hune-store/src/volume/` creates, writes, renames or removes files and directories. Only `hune-store/src/sqlite/` writes the state file and its `-wal`, `-shm` and `.lock` files. The one other exception is the report file of `import-grafana --report`, written by one function in `hune/src/cli/`. |
| R5 No unsafe code | Each crate of the workspace sets `unsafe_code = "forbid"`. |
| R6 One TLS stack | All TLS links (ClickHouse, PostgreSQL, MongoDB, Kafka, Prometheus, MySQL, Redis, PDP, OTLP, the alert channels of section 28) use `rustls` with the `ring` provider. No OpenSSL, no `native-tls`, no `aws-lc`. No TLS link loads the system root store: each link takes its CA certificates from a file of the configuration. |
| R7 No crate that reads variables | No `reqwest` (it reads proxy variables) and no OpenTelemetry SDK (it reads `OTEL_*`). |
| R8 Enum dispatch | The store is the enum `AnyStore { Volume, Postgres }`, and the alert state is the enum `StateCfg { Pg, Sqlite }`. The data source is an enum with the variants `ClickHouse`, `Postgres`, `Mongo`, `Kafka`, `Prometheus`, `MySql` and `Redis` (8a.2, 8b.2, 8c.2, 8d.2, 8e.2, 8f.2). No `dyn` trait object for these five. |

### 3.5 Start of `serve`

Section 14 owns the exact start sequence and the exit codes. In summary, the process does these steps in this order:

1. Call `CapturedEnvironment::capture_and_clear()`.
2. Read the command line. A command line that is not valid stops the process with exit code 2.
3. Read the configuration file and check it with `hclconf` (section 13). Any error stops the process with exit code 1 before it serves. The message names the key, the expected type or range, and the value.
4. Write the effective configuration to the log, with the secrets hidden (section 13).
5. Build the `tokio` runtime with the values of 3.6. Build the TLS configurations, the source clients and the PEP. This step sends nothing on the network.
6. Bind `server.ops_listen`. A bind error stops the process with exit code 1. The ops listener serves at once, and `/readyz` answers 503.
7. Open the store. The volume backend does its start checks (5.21) and takes its lock (5.16). The PostgreSQL backend makes or upgrades its schema with the owner role (5.28). Then it connects with the application role and checks the schema window (5.29). With `storage.postgres.seed_path`, it then creates the documents that the store never held (5.45).
8. Load the catalog one time (5.8). Then start the poller of the catalog and the other tasks of 3.6. With `alerting.enabled = true`, the tasks include the leader loop of the alert module (26.18).
9. Bind `server.listen` and accept connections on it. A bind error stops the process with exit code 1. From this point, `/readyz` answers 200. Before this step, a connection to `server.listen` is refused.

### 3.6 Runtime and tasks

The server runs on the multi-thread `tokio` runtime. The runtime builder sets `worker_threads` to the value of `std::thread::available_parallelism()`. It sets `max_blocking_threads` to 16 plus P, where P is `access.pdp.max_connections` in mode `authzen` and 0 in mode `open`.

| Task | Count | Function |
|---|---|---|
| Accept loop of `server.listen` | 1 | Accepts connections up to `server.max_connections`; one task for each connection |
| Accept loop of `server.ops_listen` | 1 | Serves `/livez`, `/readyz` and `/metrics` |
| Connection task | one for each connection | Reads HTTP/1.1 requests with `hyper` and runs the router |
| Catalog poller | 1 | Calls `Store::poll` every `storage.volume.rescan_interval` or `storage.postgres.poll_interval` (5.8, 5.42) |
| Telemetry exporter | 0 or 1 | Sends OTLP data when `telemetry.enabled = true` (section 14) |
| Signal task | 1 | Starts the graceful shutdown on SIGTERM or SIGINT (section 14) |
| Source tasks | as section 8 | The tasks of the ClickHouse clients |
| Leader loop of the alert module | 0 or 1 | With `alerting.enabled = true`: holds the lock session of 26.10, or tries to take it each `LEADER_RETRY` |
| Scheduler, dispatcher and retention task of the alert module | 0 or 1 each | On the leader only (26.11, 26.13, 26.9) |
| Run tasks of the alert module | at most `alerting.max_concurrent_evaluations` | One for each run of an alert (26.11) |
| Send tasks of the alert module | at most `SEND_CONCURRENCY` | One for each send of a message (26.13) |

A request runs on its connection task. It never holds a store lock or a semaphore permit across an `await` that waits for the browser.

The watchdog of the leader of the alert module is a plain thread, not a task (26.10, rule 12). It ends a stuck lock session with a shutdown of its TCP socket, which needs no task.

### 3.7 Blocking work

Four kinds of work block a thread. Each kind runs in `tokio::task::spawn_blocking` and takes a permit of its own semaphore first. Thus one kind cannot use all the threads that `max_blocking_threads` permits.

| Work | Semaphore permits | Reason |
|---|---|---|
| Calls to the ProcurAuth PEP (`Pep::decide` and the other entry points) | P = `access.pdp.max_connections` | `procurauth-pep` is synchronous. Its `PdpTransport` uses `std::net::TcpStream`. Hune gives a blocking rustls transport. |
| File operations of the volume backend, or the checks of stored documents of the PostgreSQL backend | 8 | System calls on files block. A check reads a whole document. |
| Validations of a document (4.36, 7.18) or of an alert (22.4, 30.20) | `MAX_INFLIGHT_VALIDATIONS` = 4 | A validation reads a whole document |
| DNS lookups of the HTTP clients | the other blocking threads | `getaddrinfo` blocks |

A task that waits for a permit counts this wait against the deadline of its request. The PEP transport bounds each exchange with `access.pdp.timeout` (section 11).

### 3.8 Listeners

| Listener | Key | Routes | Token in mode `authzen` |
|---|---|---|---|
| Main | `server.listen` | The page, the static files, the API, `/.well-known/procurauth/actions`, `/.well-known/procurauth/resources` | Required on every route except the action document (section 11) |
| Ops | `server.ops_listen` | `/livez`, `/readyz`, `/metrics` only | No token. The ops port MUST NOT be reachable through the edge. |

Both listeners speak HTTP/1.1 through `hyper` 1.x. An own router maps about 30 routes (section 6) and the page route `/alerts` (30a.2). It maps 23 more routes with `alerting.enabled = true` (30.3). Each path of the main listener starts at the root `/`. A proxy can publish the listener under one or more path prefixes and removes the prefix (6.1, 12.6a).

### 3.9 Caches

The table gives every cache of the server. No cache holds query results.

| Cache | Key | Value | Bound | Change |
|---|---|---|---|---|
| Catalog | kind and uid; folder id | The current document: canonical bytes, parsed document, lexed SQL of each panel and variable, etag, version, folder. The title of each folder. The errors of each invalid document. | 10,000 dashboards, 1,000 alerts and 1,000 folders (5.7, 22.22) | Own writes update it at once. The poller applies outside changes (5.8). |
| PDP answers (inside `procurauth-pep`) | subject, action, resource with its chain, match mode, usage side | The decision | `cache_max_entries` of the PEP configuration (section 11) | An answer expires after `access.pdp.cache_ttl` |
| Static files | path under `/static/{build-hash}/` | The bytes, the media type, the SHA-256 | Fixed at build | Never: a new build gives a new hash |
| Connection pools | one pool for each source (ClickHouse, PostgreSQL, MongoDB, Kafka, Prometheus, MySQL or Redis; a Kafka source has one pool for each broker); one pool for the PostgreSQL store | Idle connections | Section 8; `storage.postgres.max_connections` | Idle timeout; a broken connection leaves the pool |

### 3.10 Flow: open a dashboard

1. The browser asks for `/d/{uid}/{slug}`. The server sends the shell page with `Cache-Control: no-cache`.
2. The browser loads the static files from `/static/{build-hash}/`. These files have `immutable` caching.
3. The browser calls `GET /api/session`. The answer gives the access mode, whether edits are possible, the backend of the store and the subject.
4. The browser calls `GET /api/dashboards/{uid}`.
5. In mode `authzen`, the server asks `dashboard.read` on `service/folder:<f>/dashboard:<uid>` (section 11).
6. The server reads the entry from the catalog. It sends the canonical document, the etag, the folder and the version (section 6).
7. The browser reads `from`, `to`, `var-<name>` and `refresh` from the URL. It resolves the time range to epoch milliseconds (section 9).
8. The browser asks for the options of each query variable in dependency order with `POST /api/dashboards/{uid}/variables/{name}/options`.
9. The browser runs the panel queries of the visible panels, at most 6 at the same time (3.11).

### 3.11 Flow: run a panel query

1. The browser sends `POST /api/dashboards/{uid}/panels/{id}/query`. The body holds the etag of the shown document and the variable values. It also holds `from` and `to` in epoch milliseconds and `max_data_points` (section 6). It holds no SQL.
2. The server does the steps of 6.28: limits, the write guard of section 12, the identity token, and the body checks.
3. The server finds the catalog entry. In mode `authzen`, it asks `dashboard.read` on the dashboard. The ceilings of the answer lower the limits of the source.
4. The server compares the etag of the request with the etag of the catalog. When they differ, it reads the uid from the store one time (7.15). When the etags still differ, it answers 409 `dashboard_changed`, and the browser loads the dashboard again (3.13).
5. The server finds the panel. A panel with `data.reuse` never reaches the server: the browser computes it from the frame of its source panel.
6. The server checks the time range, `max_data_points` and the variable values (section 7).
7. `hune-core` expands the stored SQL with the macros and the variable values. It escapes each value as section 7 specifies. The server checks the statement and the size of the final SQL.
8. The server takes a permit of the source and of the subject, or waits at most `queue_wait` (section 8).
9. `hune-source` sends the query to the source:
   - To ClickHouse, the SQL in the body of an HTTP POST, with the settings, `query_id` and `log_comment` of section 8.
   - To PostgreSQL, the SQL in one Parse message, in a read-only transaction (section 8a).
   - To MongoDB, a typed read command (section 8b).
   - To Kafka, Fetch requests of a consumer with no group. Hune filters the records itself (section 8c).
   - To Prometheus, the PromQL text in the form body of an HTTP POST (section 8d).
   - To MySQL, the SQL in one `COM_STMT_PREPARE`, in a read-only transaction (section 8e).
   - To Redis, the read commands of 8f.5 on one connection of RESP2 (section 8f).
10. The server reads the rows as a stream, builds the columnar frame of section 7 and sends it.
11. The browser draws the panel. It then computes each panel that reuses this frame, with its transforms (section 9).

Section 7 (7.2) gives the exact order of these steps. Nothing reaches ClickHouse before step 9.

When the browser aborts the request, the server drops it. The ClickHouse connection closes and ClickHouse cancels the query (section 8).

### 3.12 Flow: save a dashboard

1. The editor sends `PUT /api/dashboards/{uid}`. The request has `If-Match` with the etag of the draft base and `Idempotency-Key` with a new `save_id`. The body holds the document and an optional message (section 6).
2. The server does the steps of 6.28: limits, the write guard of section 12, the identity token, and the body checks.
3. `hune-core` validates the document and lists every error with its JSON pointer (4.36, 4.37). The server checks the SQL statements (section 7).
4. In mode `authzen`, the server asks `dashboard.write` on the dashboard. It also asks `source.query` on each source that the document names (section 11).
5. The server calls `Store::save` (5.4). The store writes the history version first, then the document (5.14, 5.27).
6. The server updates the catalog and writes the log line `dashboard.changed`.
7. The server answers 200 with the new etag and version. The browser removes the draft from `localStorage`.

When the store is not available, the server answers 503 and the browser keeps the draft. The browser sends the save again with the same `save_id`. The store then gives the result of the first save if it was written (5.5).

### 3.13 Flow: a stale etag

Two authors, A and B, open the same dashboard with the etag E1.

1. A saves. The store writes the version with the etag E2.
2. B saves with `If-Match: E1`. The store finds the current etag E2 and returns `Conflict` with E2.
3. The server answers 409 with the code `conflict` and the current etag E2 (section 6).
4. The editor of B gets the current document and shows the conflict screen with a line diff (section 10).
5. B selects one of the three choices: load theirs and keep the draft, overwrite with `If-Match: E2`, or cancel.

A viewer of the dashboard also sees the change. The next panel query of that page carries E1, and the server answers 409 `dashboard_changed`. The page then loads the document with E2. Other instances see E2 after one poll of the catalog (5.30), and they apply the same rule.

### 3.14 Flow: import

Grafana import (section 15):

1. The operator exports the Grafana dashboards and folders to files.
2. `hune import-grafana` reads the files and maps each dashboard to format 3. The default is a dry run: it prints the report and writes nothing.
3. With `--write`, the importer calls `Store::create` with the version kind `import`. It refuses a uid that exists, except with `--replace`, which calls `Store::save`.
4. A `serve` process on a PostgreSQL store sees the new dashboards after one poll. On a volume, `--write` needs the lock (5.16). Thus a writable `serve` on the same directory MUST be stopped first. The command refuses a file with `storage.read_only = true`.

Import of one document in the editor (section 10): the browser reads a file of format 3. It sends the file with `POST /api/dashboards`. The server validates it and calls `Store::create`.

### 3.15 Topology LOCAL

```text
 browser
    |  HTTPS
    v
 nginx (auth_request, prefix /hune/)              compose host
    |  HTTP, prefix removed: /hune/d/x -> /d/x
    v
 +------------------------------------------+
 | hune serve (one process, uid 65532)     |
 |   server.listen      0.0.0.0:8080        | <-- page and API
 |   server.ops_listen  0.0.0.0:9090        | <-- hune health, Prometheus
 |   access.mode = "open"                   |
 +--------------+----------------+----------+
                |                |
                | files          | HTTPS 8443, dedicated read-only user
                v                v
   volume /var/lib/hune    ClickHouse
   (bind mount; git optional)
```

One process holds the lock of the volume. The alert state is a SQLite file in the volume, in `.hune`. The ops port is on the compose network only. The proxy nginx holds the login for the whole prefix. It removes the prefix, and Hune serves the path from its root (6.1, 12.6a).

### 3.16 Topology DISTRIBUTED

```text
 browser
    |  HTTPS
    v
 edge (ingress + ProcurAuth edge: session, identity token)
    |  HTTP + identity token header
    v
 Service hune :8080
    |                         |
    v                         v
 +----------------+    +----------------+    Deployment, 2 or more replicas
 | hune pod A    |    | hune pod B    |    access.mode = "authzen"
 | ops :9090      |    | ops :9090      |    <-- kubelet probes, Prometheus
 +--+----+----+---+    +--+----+----+---+
    |    |    |           |    |    |
    |    |    +-----------+----|----|------> PDP (HTTPS)
    |    +---------------------+----|------> ClickHouse (HTTPS)
    +-------------------------------+------> Service postgresql-rw (CloudNativePG)
                                               primary + 2 standbys, synchronous ANY 1

 Each pod makes or upgrades the schema at start (5.28): no Job, no init container
```

The instances do not talk to each other. With the alert module, one instance runs the alerts: it holds a session lock of PostgreSQL (26.10). Each instance polls the catalog every `storage.postgres.poll_interval`. The update is progressive. An old pod and a new pod run together while the schema stays in the window of both (5.28). A failover of PostgreSQL stops the saves for 1 to 2 minutes, and the reads continue from the catalog (5.31).

### 3.17 Sizing assumptions

The design uses these numbers. Section 16 gives the load test that checks them.

| Item | Assumption | Source |
|---|---|---|
| Browsers | About 50 at the same time | 52 distinct browsers in 2 months |
| Panels at each refresh | 45 (the largest dashboard) | Measure of 1.3 |
| Panel queries in flight from one tab | 6 at most | Section 9 |
| Panel queries at the peak | 50 browsers x 45 panels = 2,250 queries for each refresh period; about 75 queries each second with a 30 s refresh | Computed |
| Result size | Tables of hundreds to a few thousand rows; time series grouped by `$__timeInterval` | M1 measures it |
| Dashboards and documents | 10 dashboards, 161 panels; the largest SQL text is 71,119 characters | Measure of 1.3 |
| Catalog memory | A few MB for the 10 dashboards | Computed |
| Saves | 138 saves for 10 dashboards in the life of the Grafana data: a few saves each day at most | Measure of 1.3 |
| PDP questions (mode `authzen`) | One question for each subject, dashboard and `access.pdp.cache_ttl` | Section 11 |

At this load, the own time of a panel query MUST stay below 50 ms at the 95th percentile. The own time is the full time minus the ClickHouse time. Section 16 gives the test.
