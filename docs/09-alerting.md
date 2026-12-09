# Part 9: Alerting

Part 9 of the Hune specification (see `01-overview.md`). It gives the alert module of Hune 0.10.0 (21.2).

Section 33 lists the open items and the decisions of the owner. The text applies each decision, and the recommended option of each open item. This document uses ASD-STE100 Simplified Technical English. The key words MUST, MUST NOT, SHOULD and MAY are as RFC 2119 and RFC 8174 define them, when they are in capital letters. Part 9 uses the section numbers 21 to 33 and 30a. A bare paragraph number below 21 (for example `7.4` or `4.37`) names a paragraph of Parts 1 to 8.

## Contents

| Section | Title | Paragraphs |
|---|---|---|
| 21 | Scope, changes to Parts 1 to 8, differences from Grafana, decisions and terms | 21.1 What the module is; 21.2 Status; 21.3 The paragraphs of Parts 1 to 8 that this part changes; 21.4 Differences from Grafana; 21.5 Decisions; 21.6 Terms; 21.7 The numbers of this part |
| 22 | The alert document and its storage | 22.1 The alert document; 22.2 Top-level members; 22.3 Media type, catalog kinds and file name; 22.4 The order of the checks at save; 22.5 Classes S and C, and what a stored alert must satisfy; 22.6 The error object of an alert; 22.7 Canonical form and etag; 22.8 The format change; 22.9 Identifiers and name spaces; 22.10 The volume layout; 22.11 The read-only rule; 22.12 Checks at start and a file that is not valid; 22.13 The PostgreSQL tables of the documents; 22.14 The Store trait; 22.15 Version kinds and operations; 22.16 Folders shared by alerts and dashboards; 22.17 An alert needs a folder; 22.18 The member `enabled` and the control route; 22.19 History and retention; 22.20 The tools; 22.21 The state is not a document; 22.22 Limits of the store for alerts; 22.23 A worked example |
| 23 | Queries and expressions | 23.1 The data path of an alert; 23.2 Refs and their order; 23.3 The alert query; 23.4 Members and forms that an alert query refuses; 23.5 The range of an alert query; 23.6 The interval rule and `max_data_points`; 23.7 The checks of a query at save; 23.8 From a frame to a ref: the types `series` and `numbers`; 23.9 The rule for `time_series`; 23.10 The rule for `table`; 23.11 The conversion of numbers; 23.12 The shared vectors of the two copies; 23.13 The expression kinds; 23.14 Reduce; 23.15 Math: values, operators and the join of labels; 23.16 Math: the grammar and its limits; 23.17 Math: the functions; 23.18 Resample; 23.19 Threshold and its levels; 23.20 The condition; 23.21 Static types; 23.22 The checks at save; 23.23 Parse limits and run budgets; 23.24 What the model does not have; 23.25 The validation codes of an alert; 23.26 The run codes of the expressions; 23.27 Conformance vectors: the document validator (AL-V); 23.28 Conformance vectors: the expressions (AL-G); 23.29 Conformance vectors: the Math parser (AL-Q) |
| 24 | The run of an alert | 24.1 The steps of a run; 24.2 The clock and the range of a run; 24.3 Admission, concurrency and deadlines; 24.4 Attribution of an alert query; 24.5 The three classes of a run; 24.6 The series key; 24.7 The failure options; 24.8 Keep the last state on an alert with no state; 24.9 Stored values and levels; 24.10 The run record and the run log; 24.11 The dry run; 24.12 The run codes and the reason texts; 24.13 Examples |
| 25 | Incidents, levels and escalation | 25.1 Purpose and terms; 25.2 The life of a series; 25.3 The incident member `run` of an `error` incident; 25.4 Identity of an incident; 25.5 Open and close; 25.6 Join and leave; 25.7 The level of an incident; 25.8 The escalation steps; 25.9 Pairs and the dedup rules; 25.10 The messages; 25.11 The grouping window; 25.12 The repeat; 25.13 Silences; 25.14 Effect of an edit, a disable, a delete and a move; 25.15 Transitions recorded; 25.16 The state word and the lines of an alert; 25.17 Conformance vectors: the state machine (AL-M); 25.18 Scenarios |
| 26 | The state of alerting | 26.1 What the state is and who writes it; 26.1a The state database; 26.1b The SQLite state file; 26.2 Constants of the module; 26.3 The DDL of schema step 4; 26.3a The DDL of schema step 5; 26.4 Rules of the DDL; 26.5 The lint S4 on step 4; 26.6 The change list and the folder rule; 26.7 Rights of the application role; 26.8 Hot reads and indexes; 26.9 Retention and bounds; 26.10 The leader; 26.11 The scheduler; 26.12 The write of one run; 26.13 The outbox and the dispatcher; 26.14 Failover and consistency; 26.15 The state database away; 26.16 Readiness; 26.17 The rolling update; 26.18 Start and stop; 26.19 Events; 26.20 Metrics |
| 27 | Access | 27.1 Principle; 27.2 When Hune publishes the actions; 27.3 The resource tree; 27.4 The chain of ancestors and the two storage backends; 27.5 The action document; 27.6 The meaning of each action; 27.7 Where Hune checks; 27.8 The questions of each route; 27.9 The pre-pass of a document; 27.10 The control route and the silences; 27.11 What a reader of `alert.read` sees; 27.12 The channel routes, the validate route and the dry run; 27.13 The unknown-uid rule for alerts; 27.14 The display filter; 27.15 The options route; 27.15a The flags of the alert page; 27.16 The PDP down, slow or wrong; 27.17 The mode `open`; 27.18 A write into a read-only store; 27.19 Errors of the access layer; 27.20 Bounds that are not keys |
| 28 | Channels and notifications | 28.1 Channel types; 28.2 Rules for all types; 28.3 The message text; 28.4 Type `portal`; 28.5 Type `webhook`; 28.6 Type `telegram`; 28.7 Type `discord`; 28.8 Type `email`; 28.9 The send, the retry and the states of a row; 28.10 The test send; 28.11 The value text of a message; 28.12 Conformance vectors: the message texts (AL-N) |
| 29 | Configuration keys and contradictions | 29.1 Rules for these keys; 29.2 Reading order; 29.3 Blocks; 29.4 Key table: alerting; 29.4a Key table: alerting.postgres; 29.5 Key table: channel; 29.6 Keys that accept `_env` and `_file`; 29.7 Checks of values after the key table; 29.8 Contradictions; 29.9 Warnings; 29.10 print-config, print-reference and the start log; 29.11 The reference rows and the example files; 29.12 Subcommands |
| 30 | The API of alerting | 30.1 General rules; 30.2 Headers, ETag and idempotency; 30.3 The route table; 30.4 List of alerts; 30.5 Create an alert; 30.6 Read an alert; 30.7 Save, delete, restore and move; 30.8 History; 30.9 Control; 30.10 The body of validate and dry run; 30.11 Validate; 30.12 Dry run; 30.13 Pagination and list rules; 30.14 Stored values and the run log; 30.15 Incidents; 30.16 Silences; 30.17 Channels; 30.18 The session; 30.19 Error codes; 30.20 Order of the steps of an alert request; 30.21 Bounds of the routes that are not keys |
| 30a | The alerting pages | 30a.1 Scope and reuse; 30a.2 Addresses; 30a.3 The header; 30a.4 The band of open incidents; 30a.5 The filters; 30a.6 Group cards; 30a.7 Alert cards; 30a.8 The workspace: title row and chart; 30a.9 The tab Builder: layout; 30a.10 The query area; 30a.11 The expression cards; 30a.12 The options pane; 30a.12a The Folder field; 30a.12b The Message section; 30a.12c The destinations of a step; 30a.13 Problems, Required, live validation and the JSON view; 30a.14 The Dry run; 30a.15 Save, versions, diff, conflicts and drafts; 30a.16 The tab History; 30a.17 Silence; 30a.18 Settings: Bots and Channels; 30a.18a The pickers; 30a.19 Access marks, banners and read-only alerts; 30a.20 Narrow screens and accessibility; 30a.21 The UI table; 30a.22 Differences of the mockup from this section |
| 31 | Security of alerting | 31.1 Scope; 31.2 Assets that alerting adds; 31.3 Trust boundaries; 31.4 Security rules of alerting; 31.5 Threat model; 31.6 The mode open; 31.7 What alerting does not protect; 31.8 Procedures of the operator |
| 32 | Tests and conformance of alerting | 32.1 Rules for every test; 32.2 Test layers and groups; 32.3 The conformance vectors and their files; 32.4 The shared vector files of the front end; 32.5 Seeded random properties (AL-R); 32.6 Scheduler, leader and the state database away (AL-P); 32.7 Channels (AL-C); 32.8 Store, state database and PostgreSQL steps 4 and 5 (AL-T01 to AL-T20); 32.8a The SQLite state file (AL-T21 to AL-T35); 32.8b The seed (AL-T36 to AL-T41); 32.9 API black box (AL-A); 32.10 Access (AL-X); 32.11 Configuration (AL-K); 32.12 Fuzz targets (AL-F); 32.13 Load test (AL-L); 32.14 The PostgreSQL failover with alerting on; 32.15 Front-end units of the alert pages; 32.16 Browser tests of the alert pages; 32.17 Browser cases; 32.18 CI jobs and policy checks |
| 33 | Open items of alerting | 33.1 The provisional numbers; 33.2 The channel types and the SMTP client; 33.3 The token in a URL path, and the mentions of Telegram; 33.4 Alerting with a volume and with a read-only store; 33.5 A folder for an author with only `alert.write`; 33.6 The lock session and a pooler; 33.7 The signal "alerting is down"; 33.8 The history of alerts with `server.history = false`; 33.9 The memory of a run and the cost of a cell; 33.10 The milestone, the CI job and the load criteria; 33.11 The disabled spans of the strip; 33.12 An incident that closes inside the grouping window; 33.13 Kafka `offsets` and `lag` frames; 33.14 The bound of the series rows; 33.15 `RECOVERED` under a silence; 33.16 The time of the first attempt in a message text; 33.17 The dry run of a read-only alert; 33.18 The source message in a dry run; 33.19 The message of a save; 33.20 The channel check of the mockup; 33.21 The way from the dashboards to the alerts page; 33.22 The value text of a message; 33.23 The Silence button of a card; 33.24 The block `alerting` in each configuration file; 33.25 The order of the series in a list; 33.26 Rules that the writers chose; 33.27 The run log of each alert; 33.28 A disable and an enable inside one poll, with no middle version; 33.29 The state database of a volume and of a read-only store; 33.30 A check of the alert files before a deploy; 33.31 Plain HTTP to a channel on a private network; 33.32 A clock that goes back and the time CHECKs of step 4; 33.33 Due times from a clock ahead; 33.34 The watchdog and a stuck runtime |

## 21. Scope, changes to Parts 1 to 8, differences from Grafana, decisions and terms

### 21.1 What the module is

The alert module lets Hune watch data and tell people when the data is wrong. It is Part 9 of this specification. Sections 21 to 33 and section 30a give its rules.

1. An alert is a closed JSON document of its own format, alert format 1 or 2 (section 22). Hune checks it, stores it, keeps its versions and shows their diff, as for a dashboard. Its folder is its group.
2. An alert reads data with 1 to 8 queries. Each query is the panel query object of 4.15 on any source kind of section 8 (23.3).
3. An alert computes with 0 to 16 expressions of four kinds: Reduce, Math, Resample and Threshold (23.13). The condition is the one Threshold of the alert. Its levels, one for each severity at most, give the severity of each series (23.19).
4. The leader runs each enabled alert at its interval `every` (section 24). Each series of the condition is in breach or clear. The members `fire_after` and `keep_firing_for` decide when a series fires and when it leaves (25.2).
5. An alert has at most one open incident of each kind, `firing` and `error` (25.4). An incident sends messages to the channels of `hune.hcl` and to the destinations of its bots, in 1 to 4 escalation steps (25.8, section 28). A message has fixed lines. The alert can set its own text with variables (28.3).
6. An instance has one store: a volume or PostgreSQL. Both hold the alert documents, and a store can be read-only (22.11). The state holds series, values, incidents, messages, silences and runs. It is in the database of the PostgreSQL store, in a SQLite file for a volume, or in the database of `alerting.postgres` (26.1a, 26.1b). One leader runs the alerts (section 26).

The module is not any of these things:

- It is not the alert system of Grafana. It reads no Grafana alert rule, no contact point and no notification policy. 21.4 gives each difference from Grafana 12.4.2 with its reason.
- It is not a language. A Math expression is one line of a closed grammar with 256 tokens at most (23.16).
- It is not a time series database. Hune stores one value for each series of the condition at each run, for a bounded time (24.9).
- It is not a router of notifications. An alert names its channels and its destinations in its escalation steps. No label and no policy tree exist. A message template has `{{name}}` variables only, and no logic (28.3).
- It does not ask the PDP at run time. Hune checks the access at save, at the dry run and at the routes (section 27).

### 21.2 Status

This part is the specification of the alert module of Hune 0.10.0. `implementation-status.md` gives the state of the code.

1. Rule 1.7 says that a feature needs a written requirement. This part is that requirement. The measure of 1.3 shows no use of alert rules (0 rules), so the requirement is a decision of the owner.
2. Item 2 of 1.7 asks for rule lines in section 2 and numbered paragraphs. 21.5 gives the lines D90 to D99, D170 to D179 and D185 to D197. Sections 21 to 33 and section 30a give the paragraphs.
3. Item 3 of 1.7 asks for configuration keys with a closed schema. Section 29 gives them.
4. Item 4 of 1.7 asks for tests and ASD-STE100 documentation in the same change. Section 32 gives the tests.
5. Item 6 of 1.7 asks for a new `format_version` when the document schema changes. The dashboard format does not change. The alert document has its own format chain, alert formats 1 and 2 (22.8).
6. Item 7 of 1.7 applies to each source kind that a later version adds to section 8. An alert can use that kind when its query checks and its frame types exist (23.7, 23.8).
7. 18.14 asks for a minor release. The module is a minor release.

### 21.3 The paragraphs of Parts 1 to 8 that this part changes

The table below lists the paragraphs of the other documents that this part changes, with one row for each group of paragraphs. Most changed paragraphs name the paragraph of Part 9 that gives the rule. The paragraphs keep their numbers (rule of the top of `01-overview.md`).

The configuration files, the tests and the generated reference (13.21) change with the code of the module, because the binary reads them (29.1).

| Paragraphs | Change |
|---|---|
| Head of 01, 1.1, 1.2, 1.4 | Nine files; alerts in scope; a volume and PostgreSQL both hold alerts. |
| 2.1 (D5, D6, D12, D14, D19, D29, D30, D54, D62, D66, D73; D90-D99, D170-D179) | Decisions name the module. |
| 3.1, 3.2, 3.4 R6, 3.5 to 3.9, 3.16 | Tools carry alerts; the command `check-files`; crates hold Math parser and leader; channel TLS; leader loop, run and send tasks, 24 routes, catalog. |
| 4.1, 4.3, 4.5b, 4.15 rule 1, 4.35 to 4.38, 4.42 item 13 | Alert kind, alert uid and channel name, time range; alert limits, validation steps, five codes, canonical form, format. |
| 5.1 to 5.11, 5.17, 5.19, 5.21 to 5.28, 5.30, 5.33, 5.36 to 5.44 | Store trait carries the kind; `check-files` opens the volume with no lock; enable and disable versions; MAX_ALERTS; volume files `.alert.json` and `.history-alert`, written as dashboard files are; one process for each volume; no pooler; schema 5 with thirteen tables; the state database (26.1a, 26.1b); rights, P30, delete_folder, S4; suite per kind; the tools and the store carry alerts. |
| 6.3, 6.4, 6.6, 6.8 to 6.11, 6.24, 6.25, 6.27, 6.28 | Headers, idempotency, Retry-After, Location; seven codes and eleven alert causes; 25 API rows; session member, folder delete, shell of /alerts; body limits, permits; step 3 gives alerting_disabled. |
| 7.3, 7.4, 7.16f, 7.17, 7.18, 7.57, 7.88, 7.99 | Run reads the clock; D from max_data_points; profile "alert"; the sentences on alert rules of a frame go; no lookup. |
| 8.1, 8.8, 8.9, 8.10, 8a.11, 8b.11 | Kinds alert and alert_dry_run, no subject, deadline. |
| 9.1 to 9.3, 9.5, 9.6, 9.15, 9.22, 9.26, 9.29, 9.30 | Vector ids FE-200 to FE-209; modules; path `alerts`; root row "Alerts" of the selector; Rust copies of the value text and of the long-to-wide; accessibility, hooks, budget of the page. |
| 10.3, 10.7, 10.8, 10.9 | Shared query area; folder text; alert draft key; save texts. |
| 11.3, 11.13, 11.15 to 11.21, 11.23 to 11.31, 11.35 | Mode table, PDP requests, tree, chain, mapping, action document, pre-pass, unknown uid, ceilings, filter, options, cache, PDP outage, errors, bounds, read-only. |
| 12.1 to 12.5, 12.10, 12.14 to 12.18 | Scope, assets, boundary row, threats T150 to T205, open mode; channel secrets, TLS and plain HTTP, logs, limits, supply chain. |
| 13.2, 13.5, 13.7, 13.10, 13.13 to 13.18, 13.19a, 13.20, 13.21, 13.23, 13.24 | Forms, indirection rows, the blocks `alerting`, `alerting.postgres` and `channel`, history_keep; checks, C32 to C48, W16 to W20; example files; the command `check-files`; print-config; reference columns; environment test. |
| 14.4, 14.7, 14.8, 14.11 to 14.15, 14.19, 14.22 | Readyz, events, metrics, the field `block` of `store.schema.*`; audit line, start, schema lock, stop, Retry-After, dependencies; update to schema 4; import counts. |
| 15.6 | Grafana alert rules stay out; alerts are not annotations. |
| 16.2, 16.5, 16.10a, 16.17, 16.17a, 16.18 | Pointer to section 32; K01, K06 and K27; shared vectors; job `alerting`, build task, policy checks of 32.18. |
| 17.1, 17.6, 17.8 | Layout of hune-core and fixtures; example files get alerting off. |
| 18.13, 19.1, 19.20e, 19.38 to 19.40 | Out-of-scope line, section 33, annotations; alert needs a folder; history right; read_only and the state of the alerts. |
| 20.1, 20.2 | Terms of 21.6; references RFC 2047, 3339, 3463, 3834, 5234, 8785. |
| README.md, SECURITY.md | Alerts area, tree, nine parts; coverage, out of scope, URL tokens. |
| CONFIGURATION.md | Blocks, example, Alerting section, commands. |
| ACCESS.md | Tree, five actions, questions, unknown uid, filter, options, logs, checklist. |
| SECURITY-MODEL.md, OPERATIONS.md | Boundaries, protections, limits; health, logs, stop, alerting, `check-files`, upgrade, problems. |
| ARCHITECTURE.md, SPECIFICATION.md, implementation-status.md | Routes, stores, alerts section, crates; Part 9 row; status row. |

### 21.4 Differences from Grafana

The model follows the alert rule of Grafana 12.4.2. It has queries, expressions, a condition, a wait before the fire, a time to keep the fire and two failure options. Rule 1.7 does not let a feature enter because Grafana has it. Each row below is a difference on purpose, with its reason.

| Item | Grafana 12.4.2 | Hune | Reason |
|---|---|---|---|
| Expression kinds | Reduce, Math, Resample, Threshold, Classic condition, SQL, and ML nodes in Grafana Cloud | Reduce, Math, Resample and Threshold (23.13) | Classic condition is a legacy kind that repeats three other kinds. SQL expressions are a preview that needs an SQL engine in the server. ML nodes are a cloud product. |
| The condition | Any ref | The one Threshold of the alert (23.20) | One place gives the severity. Two Threshold kinds would need a rule to choose the level. |
| Threshold | One operator, an optional recovery threshold | 1 to 3 levels, each with its own severity, one operator for all levels, no recovery threshold (23.19) | The owner model: one alert gives `info`, `warning` and `critical`. No measured need of a recovery threshold. |
| Severity | A label that a notification policy reads | The level of each series and of each incident (25.7) | No labels exist in Hune alerts. |
| Reduce | `sum`, `median` and other reducers; the modes strict, drop and replace | `last`, `mean`, `min`, `max`, `total`, `count`; the modes `strict` and `drop_non_numeric` (23.14) | One vocabulary in Hune: `total` is the name of 4.26. Each reducer and mode is a feature with no measured need. |
| A null sample | Strict mode counts it as not numeric | An absent sample, never read (23.14) | The long-to-wide makes a null cell for a time with no row (9.22). A missing row is not a bad value. |
| Reduce of numbers | A no-op with a warning | A save error `wrong_type` (23.21) | A silent no-op hides an error of the author. |
| Resample | An upsample member: pad, backfill or NaN | No upsample member: a window with no sample gives no point (23.18) | One rule and no member that changes data. |
| Math | Hex and octal numbers, `${name}`, the test helpers `inf()`, `infn()`, `nan()`, `null()` | Decimal numbers and `$REF` only (23.16) | One number form. A Hune ref has no space. The helpers exist for tests only. |
| A label join that Grafana calls undefined | A result with no rule | The run error `label_join_ambiguous` (23.15) | Hune never guesses. |
| NaN or null at the condition | NaN fires the series; null gives No Data | An error run: `if_error` applies (24.5) | A silent fire hides a broken query. |
| No Data and Error options | Hidden defaults "No Data" and "Error" | Mandatory members `if_no_data` and `if_error` with no preselected value (24.7) | A default here hides a request. |
| `DatasourceNoData` and `DatasourceError` | Separate alerts with other labels, which silences can miss | The `error` incident of the alert, with the same channels and silences (25.3) | One alert, one set of channels. |
| Pending period | A hidden default equal to the group interval | `fire_after`, mandatory, `null` for "fire at the first breach" (25.2) | A default here hides a request. |
| Missing series | A series resolves after 2 runs that miss it | A series that a decided run misses counts as clear; a failed run never resolves a series (24.7, 25.2) | One member less: `keep_firing_for` gives the grace. A dead source must not close an incident. |
| An edit of a rule | Resets the instances | Keeps the incidents and the series (25.14) | An edit of a title must not send a recovery and a new fire. |
| Instances and notifications | One instance for each label set; a policy groups them by alert name and folder | One incident for each alert and kind; its members are the series (25.4) | One message lists the series, as the default groups of Grafana do. |
| Contact points, policies, mute timings, templates | Present | Named channels of `hune.hcl`, fixed messages, silences (section 28, 25.13) | Fewer concepts. A template is an input of the author into a channel. |
| Escalation | No escalation in a rule; a repeat of the policy | 1 to 4 escalation steps in `notify` (25.8) | The owner model: a later step reaches more people while the incident stays open. |
| Evaluation groups | Rules of a group share an interval | Each alert has its own `every` (24.1) | One concept less. |
| Backtest, Default and Advanced modes, recording rules, rules of a data source | Present, some behind feature toggles | Not present (23.24) | No measured need. One builder for each alert. |
| Durations | Units up to `w` and `y` | The durations of 4.4 (`ms`, `s`, `m`, `h`, `d`) | One duration grammar in Hune documents. |

### 21.5 Decisions

The table has the form of section 2. A line of this table does not replace its rule: the paragraphs of the last column give the rule. The lines use the numbers D90 to D99, which the owner reserved for alerts, and D170 to D179 (21.7).

| # | Decision | Section |
|---|---|---|
| D90 | Alerts are Part 9, a minor version. An alert is a closed JSON document of alert format 1 or 2 and a second document kind of the one `Store` trait. Its folder is its group. | 22.1, 22.14 |
| D91 | Superseded by D186: only the PostgreSQL store wrote alerts, and a volume file `<uid>.alert.json` was read-only. Schema step 4 adds twelve tables, and step 5 adds one. Both are expand only, and K stays 3. | 26.3, 26.3a |
| D92 | An alert has 1 to 8 queries. Each query is the panel query object of 4.15 with the alert profile of the same validator, on each source kind of section 8. | 23.3, 23.4 |
| D93 | An alert query has no variable, no `hide` and no `lookup`, and `max_data_points` is mandatory. The leader computes the range from the frozen start of the run, an exception to 7.3. | 23.4, 23.5, 24.2 |
| D94 | An alert has 0 to 16 expressions of four kinds: Reduce, Math, Resample and Threshold. An expression reads only earlier refs, and a ref that feeds nothing is a save error. | 23.13, 23.22 |
| D95 | A Math expression is one line of a closed grammar: 1,024 bytes, 256 tokens, depth 32. The join of labels follows Grafana, and a join that Grafana leaves undefined is a run error. | 23.15, 23.16 |
| D96 | The condition is the one Threshold of the alert. Each of its levels has its own severity `info`, `warning` or `critical`, so a valid Threshold has 1 to 3 levels. It has one operator, strict bounds and no recovery threshold. The alert has no severity member. | 23.19, 23.20 |
| D97 | The server converts frames with a Rust copy of the long-to-wide of 9.22 and a table rule. It writes values with a Rust copy of the value text of 9.15. Shared vector files test both copies. | 23.9 to 23.12, 28.11 |
| D98 | A run is `decided`, `no_data` or `error`. A NaN, an infinity or a null at the condition is an error. The members `if_no_data` and `if_error` are mandatory, with four values and no preselected value. | 24.5, 24.7 |
| D99 | The members `fire_after` and `keep_firing_for` are mandatory, and `null` means none. A series that a decided run misses counts as clear. A failed run never resolves a series. | 24.7, 25.2 |
| D170 | An alert has at most one open incident of each kind, `firing` and `error`. The members of a `firing` incident are its series. Its level is the highest level of its members in the state `firing`. | 25.3, 25.4, 25.7 |
| D171 | `notify` holds 1 to 4 escalation steps. A step goes out at the opening plus its delay plus `alerting.group_window`, when the incident is open and no silence covers it. A skipped step never goes out later. | 25.8 |
| D172 | A rise of the level sends one RAISED message to the channels that the incident reached. A fall sends nothing. RECOVERED goes to the channels that got a message, and no silence stops it. No acknowledgement exists. | 25.7, 25.10 |
| D173 | Channels are the named blocks `channel "<name>"` of `hune.hcl`: `portal`, `webhook`, `telegram`, `discord` and `email`. A secret comes only from `_env` or `_file`. A block with a bot token is a bot (D189). | 28.1, 28.7, 29.5 |
| D174 | A message has fixed lines with the series keys, their values with the unit and their levels. An alert can set a Message and a line of each series, with closed variables `{{name}}`. Hune lists fewer series to fit a channel and never cuts a key, a value or a Message. A template that can be too long is refused at save. | 25.10, 28.3 |
| D175 | A series key has at most 512 bytes and no character that 24.6 rule 4 refuses, else the run is an error. Each decided run stores the value and the level of each series for `alerting.value_retention`. | 24.6, 24.9 |
| D176 | A silence is state, not a document: one alert, one folder, or one series of one alert, for at most `alerting.max_silence`. It suppresses the rows `opened`, `raised` and `repeat` at their render, and it is not retroactive. | 25.13 |
| D177 | The actions are `alert.read`, `alert.write`, `alert.control`, `source.query`, `channel.notify` and `alert.channel.write`. Hune checks them at save, at the dry run and at the routes, and never at run time. | 27.6, 27.7 |
| D178 | The dry run runs a draft once, writes nothing and sends nothing. It shows the value of each ref and the level of each series, and it needs `source.query` on each source. | 24.11, 30.12 |
| D179 | One leader holds a session advisory lock. Messages go through an outbox, state first. The block `alerting` is closed and strict, with no default for a limit. The run budgets are keys, and the parse limits are constants. | 26.10, 26.13, 29.4 |
| D185 | Superseded by D189: a choice of a Discord channel for a whole block, kept in the state database. | 26.3a, 28.7, 30.17 |
| D186 | An instance has one store: a volume or PostgreSQL, both with dashboards and alerts, editable or read-only. A volume alert is a file, written as a dashboard file is. The state of a volume is a SQLite file, or a PostgreSQL database of `alerting.postgres`. One process holds a volume. | 22.10, 22.11, 26.1a, 26.1b |
| D189 | A channel block with a bot token (Discord, or Telegram) is a bot. Only its token has a name. The destination is a Discord server, category and channel, or a Telegram chat, and the author chooses it in each alert. Nothing in the settings names it. The keys `channel_id` and `chat_id` stay as an optional lock of the operator. | 28.1, 28.6, 28.7, 29.5 |
| D190 | A step item is a text, for a fixed channel, or an object with `channel`, `to` and `label`, for a destination of a bot. An alert with one object item has format 2. Any other alert has format 1. A save asks `alert.channel.write` for each destination that is new or changed. | 22.2, 22.8, 27.7 |
| D191 | A pair and a row of the outbox hold the destination, and it is frozen when the incident opens. Schema step 6 adds the column and puts it in two keys. A string item names a fixed channel only: a string item that names a bot is refused with `not_permitted`. | 22.2, 25.8, 26.3b |
| D192 | The page picks a destination with `GET /api/channels/{name}/targets`. For Discord, it gives servers, categories and channels. For Telegram, it gives the chats seen in 24 hours, and a find route gives one more chat. No route chooses a destination for a whole bot. | 28.6, 28.7, 30.17 |
| D193 | A test takes a destination. In the alert builder, it sends the real message of the draft with the word TEST. On the page of a bot, it sends a fixed text. No test has a free text, and no new right exists. | 28.10, 30.17 |
| D194 | The Folder field of an alert is a text with the existing folders as a list of suggestions. A name that matches no folder makes the folder when the alert is saved, with `POST /api/folders` and `dashboard.write`. | 22.17, 30a.12, 30a.15 |
| D195 | Settings has two sections: Bots, for the tokens, and Channels, for the fixed targets. The pages never write the file and never ask for a token. They have no side panel and no mark for a read-only instance. | 30a.18, 30a.1 |
| D196 | Schema step 6 drops the table `hune_alert_channel_targets`, and its rows are lost. No code reads it, and Hune moves no row into an alert. A pod of schema 5 must stop before the step. Lint S4 names this one drop. | 26.3a, 26.3b, 26.5, 26.17 |
| D197 | A Message or a Line that can be too long for a channel is refused at save, at the dry run and in the test form. The check counts each variable at its bound, with 0 listed series. Hune keeps no fallback text. A send never cuts a text: a broken bound fails the row with the class `text_too_long`. | 28.3, 28.9 |

### 21.6 Terms

| Term | Meaning in Part 9 |
|---|---|
| alert | One alert document with its uid, its folder, its etag and its history (section 22). |
| query | One item of `queries`: a panel query object of 4.15 with the alert profile of 23.3. |
| expression | One item of `expressions`: a Reduce, a Math, a Resample or a Threshold (23.13). |
| ref | The name of a query or of an expression, for example `A`. Each ref is unique in the alert (23.2). |
| `series` and `numbers` | The two static types of a ref: labelled time series, or labelled numbers (23.8). |
| item | One labelled time series of a `series` ref, or one labelled number of a `numbers` ref. |
| condition | The ref that the member `condition` names. It is the one Threshold of the alert (23.20). |
| level | One item of the member `steps` of the Threshold: a severity, an operator and its values (23.19). |
| level of a series, of an incident | A severity: the severity of the highest level that the series breaches (23.19), and for an incident the rule of 25.7. |
| severity | `info`, `warning` or `critical`, in this order. |
| series | One item of the condition. Its label set is its series key (24.6). |
| series key | The text of the label set of a series, at most 512 bytes. The empty key shows as `(no labels)` (24.6). |
| series row | One row of `hune_alert_series` (26.3) for a series in the state breach, `firing` or `clearing`. A series in the state `clear` has no row (25.2). |
| value of a series | The input value of the condition for the series at a run. Hune stores it, draws it and sends it (24.9). |
| run | One evaluation of one alert by the leader. Its start time is frozen (24.2). |
| run class | `decided`, `no_data` or `error` (24.5). |
| result | What one run gives one series or the incident member `run`: a breach result with a level, a clear result, or no change (24.7, 25.2). |
| failure option | The value of `if_no_data` or `if_error` (24.7). |
| incident | The record of one open problem of one alert: kind `firing` or `error` (25.4). |
| incident member | One row of `hune_alert_members` of an incident: a series of a `firing` incident, or the incident member `run` of an `error` incident (25.3). An open member has not left (25.6). The text says "the incident member `run`", so that it is not a JSON member (4.2). |
| escalation step | One item of `notify`: a delay `after` and 1 to 8 items. Escalation step `k` is the item `k`, from 1 (25.8). |
| channel | One block `channel "<name>"` of `hune.hcl` (section 28). It is a bot or a fixed channel. |
| bot | A channel block of the type `discord` with the bot form, or of the type `telegram`, with no lock. Only its token has a name. The page says "Bot" (28.1). |
| fixed channel | A channel whose block fixes the target: `portal`, `webhook`, `email`, a Discord webhook, or a bot block with a lock (28.1). |
| destination | The place where a bot sends: a Discord server, category and channel, or a Telegram chat. An alert holds it in an object item of `notify`, with `to` and `label` (22.2). |
| lock | The key `channel_id` or `chat_id` of a bot block. It fixes the destination, so the alert cannot choose another one (28.1). |
| Message, series line | The two optional texts of an alert, `message` and `series_line`, with the variables `{{name}}` (28.3). |
| channel with TLS | A channel of the type `telegram`, `discord` or `email`, or of the type `portal` or `webhook` with an `https` URL (28.2 rule 2). Only these channels read `alerting.ca_file`. |
| pair | One incident and one channel. Hune removes duplicate messages for each pair (25.9). |
| reached pair | A pair whose `opened` row went out: the row ended `sent` or `failed`, or it waits for a retry (25.8 rule 7). |
| row | One message in the outbox (26.13). |
| render | The first transaction of a send. Hune applies the checks at render, makes the text of the row and freezes it (26.13). |
| silence | A state record that stops the messages of an alert, a folder or a series for a time (25.13). |
| dry run | One run of a draft on the instance that gets the request. It writes nothing and sends nothing (24.11). |
| leader | The one instance that holds the advisory lock and runs the alerts (26.10). |
| state database | The place of the state of the module. It is a PostgreSQL database (the database of `storage.postgres`, or the database of `alerting.postgres`), or the SQLite file of a volume (26.1a, 26.1b). |
| class S check | A save check that reads the document alone (22.5). |
| class C check | A save check that needs the configuration: a source, a channel, `alerting.min_interval` (22.5). |

### 21.7 The numbers of this part

| Register | Numbers of Part 9 | Where |
|---|---|---|
| Sections | 21 to 30, 30a, 31 to 33 | This part |
| Decisions | D90 to D99, D170 to D179, D185, D186, D189 to D197 | 21.5 |
| Threats | T150 to T199, T200 to T209 (T200 to T205 used) | 31.5 |
| Contradictions | C32 to C48 | 29.8 |
| Warnings | W16 to W20 | 29.9 |
| Browser cases | B700 to B799, B800 to B839 | 32.17 |
| Vector files of the front end | FE-200 to FE-239 | 23.12, 28.11, 28.12, 22.17, section 32 |
| Test cases | `AL-` and a group letter | Section 32 |
| Schema step | Steps 4 to 6 | 26.3, 26.3a, 26.3b |

The register numbers D90 to D99 are reserved for alerts. Each other block was free in the specification, the tests and the code of Hune 0.6.2 (33.1). A number of the registers D, T and B never changes. Version 0.10.0 renumbered the rules C and W once, with no gap, and 29.8 and 29.9 give the new numbers.

## 22. The alert document and its storage

### 22.1 The alert document

An alert is one JSON document of the alert format 1 or 2 (22.8). This section gives the document, its checks at save, its canonical form and its storage. Section 23 gives the queries, the expressions and the condition. Section 26 gives the state of the runs.

1. The document is one JSON object (RFC 8259) in UTF-8. The terms of 4.2 apply: text, characters, bytes, integer, number, boolean, null and enum.
2. The format is closed. An unknown member, a duplicate member, an absent member or a value of a wrong type makes the alert invalid (4.2 rules 3 and 4).
3. Each member of each table of the alert is mandatory. The exceptions are the members `instant` and `time_shift` of a query (23.3). Other exceptions are `message` and `series_line` of the alert, and `label` of a destination (22.2). No member has a default value, except `instant`: an absent `instant` means `false` (4.15). An absent `message`, `series_line` or `label` means that the alert has no such text. The value `null` is a value: only the tables that say "or null" accept it.
4. The document holds no storage data (4.2 rule 7): no folder, no version, no etag and no author. The store keeps these values. The folder of an alert is its group (22.16). An alert reads no other document, no file and no environment variable.
5. `hune-core` holds the types, the parser, the validator and the writer of the canonical form of an alert. The server, the store, the tools and the tests use this one implementation, as for a dashboard (4.1).

### 22.2 Top-level members

The order of the table is the canonical order (22.7). The alert has no member `description`, `severity` or `labels`: each one gives `unknown_member`. An enum value that is not in its list gives `bad_format`, as 4.42 item 9 says (23.25).

| Member | Type | Range and rule |
|---|---|---|
| `format_version` | integer | `1` or `2` (22.8). It is `2` if and only if an item of `notify` is an object. |
| `uid` | text | The grammar of 4.3: `^[a-z0-9][a-z0-9-]{0,39}$`. It MUST equal the location of the alert (22.9). A difference gives `uid_mismatch` at `/uid`. |
| `title` | text | 1 to 128 characters. No control character (4.2) and no character that rule 9 of 7.37 refuses. The first and the last character are not a space (U+0020). |
| `enabled` | boolean | `true`: the leader runs the alert. `false`: the leader does not run it (22.18). |
| `unit` | text | A unit of 4.20, with the check of `fields.defaults.unit`. The text of a unit `suffix:` or `prefix:` has no control character and no character that rule 9 of 7.37 refuses, else `bad_format`: a message holds it (28.3 rule 17). The chart and the messages use the unit (28.11). |
| `every` | text | A duration of 4.4. Class S: 1s to 7d. Class C: at least `alerting.min_interval` (22.5). The interval of the runs (26.11). |
| `queries` | array of objects | 1 to 8 queries (23.3). |
| `expressions` | array of objects | 0 to 16 expressions (23.13). A valid alert has one expression at least, because its condition is a Threshold (23.20). |
| `condition` | text | The ref of the one Threshold of the alert (23.20). |
| `fire_after` | text or null | `null`, or a duration of 4.4 from 1s to 7d (25.2). |
| `keep_firing_for` | text or null | `null`, or a duration of 4.4 from 1s to 7d (25.2). |
| `if_no_data` | enum | `error`, `firing`, `ok` or `keep_state` (24.7). |
| `if_error` | enum | `error`, `firing`, `ok` or `keep_state` (24.7). |
| `notify` | array of objects | 1 to 4 escalation steps (the table below, 25.8). |
| `message` | text, optional | 1 to 500 characters. The Message of the alert: a header with variables `{{name}}` (28.3). The writer leaves it out when the alert has none. |
| `series_line` | text, optional | 1 to 200 characters. The line of each series, with variables `{{name}}` (28.3). The writer leaves it out when the alert has none. |

The objects inside an alert have the members below, in canonical order. Section 23 owns the rules of each object except the escalation step.

| Object | Members in canonical order | Rules |
|---|---|---|
| Query | `ref`, `source`, `format`, `sql`, `instant` (optional), `time_from`, `time_shift` (optional), `min_interval`, `max_data_points` | 23.3 to 23.7 |
| Expression `reduce` | `ref`, `kind`, `input`, `function`, `mode` | 23.14 |
| Expression `math` | `ref`, `kind`, `expression` | 23.15 to 23.17 |
| Expression `resample` | `ref`, `kind`, `input`, `window`, `function` | 23.18 |
| Expression `threshold` | `ref`, `kind`, `input`, `steps` | 23.19 |
| Threshold level (an item of `steps`) | `severity`, `is`, `values` | 23.19 |
| Escalation step (an item of `notify`) | `after`, `channels` | This paragraph and 25.8 |
| Destination (an object item of `channels`) | `channel`, `to`, `label` (optional) | This paragraph |

The members of an escalation step:

| Member | Type | Range and rule |
|---|---|---|
| `after` | text | Escalation step 1: exactly `"0m"`. Escalation steps 2 to 4: a duration of 4.4 from 1m to 7d. Each `after` is later than the `after` of the escalation step before it. |
| `channels` | array of items | 1 to 8 items. An item is a text or an object. A text is a channel name: it has the grammar `^[a-z0-9][a-z0-9-]{0,39}$`. Class C: the name is a block `channel "<name>"` of the configuration (29.5). An object is a destination of a bot (the table below). |

The members of a destination, an object item of `channels`:

| Member | Type | Range and rule |
|---|---|---|
| `channel` | text | The name of a bot, with the grammar of a channel name. Class C: the name is a bot block with no lock (28.1). |
| `to` | text | `^-?[0-9]{1,20}$`. The id of the Discord channel or of the Telegram chat. Class C: the form of the type of the bot (rule 9). Hune never reads a public name here. |
| `label` | text, optional | 1 to 100 characters, with no control character and no character that rule 9 of 7.37 refuses. The first and the last character are not a space. A text for readers, for example `Ops server › Incidents › #incidents`. Hune never uses it to send. |

1. The text `"0m"` is the one value of `after` that is not a duration of 4.4, because 4.4 refuses a count of 0. It means "when the incident opens" (25.8).
2. An escalation step 1 whose `after` is not `"0m"` gives `out_of_range` at `/notify/0/after`. A later `after` that is not later than the `after` before it gives `out_of_range` at its pointer. A text that is not a duration of 4.4 gives `bad_format`.
3. A text item names a fixed channel only. A text item that names a bot gives `not_permitted` (rule 8). A text item is in one escalation step only, and one time in that step. A second occurrence gives `not_unique` at its pointer.
4. The identity of a destination is the pair `channel` and `to`. The identity occurs one time in the alert. A second occurrence gives `not_unique` at its pointer. A text item and a destination with the same channel name give `not_unique` too. Thus one alert has at most 32 items, and one incident has at most 32 pairs (25.9).
5. The range of a later `after` starts at 1m. A shorter delay gives the people of the escalation step before it no time to act, so the channel belongs in that step. The range ends at 7d, the bound of `fire_after`.
6. A destination object is closed. An unknown member gives `unknown_member`. An absent `channel` or `to` gives `missing_member`. A `label` of `null`, or of 0 characters, gives `wrong_type` or `out_of_range`, and Hune never removes it.
7. A destination belongs to an alert of the format 2 only. 22.8 gives the rule of the format.
8. A text item that names a bot is refused with `not_permitted` at the item. The message says that a text item names a fixed channel only (rule 3). A bot needs a destination. The check is a class C check (22.5). Hune keeps no old shape of the item. A stored alert that breaks this rule follows 22.5 rules 4 and 5.
9. `to` has a form for each type. For a Discord bot, it matches `^[0-9]{1,20}$`. For a Telegram bot, it matches `^-?[0-9]{1,20}$`. The page gets the id from the picker (30.17), so a public name never reaches the document. A public name can pass to another person, and the messages would follow it.
10. A destination in a block with a lock gives `not_permitted` at its `to`: the operator fixed the target, and the alert cannot choose another one. To send to that target, name the block with a text item.

### 22.3 Media type, catalog kinds and file name

1. The media type of an alert document is `application/json`, as for a dashboard (6.2). The routes carry an alert as the member `document` of a JSON body (30.5).
2. The catalog has two kinds of entry: `dashboard` and `alert` (22.14). The kind is not a member of the document. It comes from the file name in a volume, and from the table in PostgreSQL.
3. The file name of an alert is `<uid>.alert.json`. This name holds in a volume (22.10), in an export (22.20) and for the current alert that a person saves from the page. The page saves a version as `<uid>-v<n>.alert.json` and a draft as `<uid>-draft-<YYYYMMDD-HHmmss>.alert.json` (30a.15).
4. A uid has no dot (4.3). Thus the stem `<uid>.alert` never fits the uid rule, and the file never collides with a dashboard file `<uid>.json` of the same folder.
5. For the same reason, the scan of 5.10 treats the file as a foreign entry when the module `alerting` is off. The suffix `.json` keeps the type of the file visible to an editor and to `git`.

### 22.4 The order of the checks at save

A create, a save, a restore and the validate route check an alert in the steps of the table. The steps adapt 4.36 to an alert.

| Step | Check | Class (22.5) | On a fault |
|---|---|---|---|
| 1 | Access: the pre-pass of 27.9, then the questions of 27.7 (`alert.write`, `source.query` on each source, `channel.notify` on each channel) and the use | none | `403`; the validator does not run |
| 2 | Bytes: at most `MAX_ALERT_BYTES` (22.22); valid UTF-8; no byte order mark (EF BB BF) | S | One error (`too_large`, `encoding`); stop |
| 3 | JSON: one object with only white space after it; depth at most `MAX_JSON_DEPTH` (4.35); no member name two times in one object | S | One error (`syntax`, `too_deep`, `duplicate_member`); stop |
| 4 | `format_version`: absent, or not the integer 1 or 2 | S | One error `format_version`; stop |
| 5 | Each member against its table: 22.2, 23.3 and 23.13 to 23.19 | S | Collect the errors |
| 6 | The rules across members: refs, static types, the condition, the Threshold and the Math text (23.22); the notify list, the template texts and the format of the alert (22.2, 22.8, 28.3) | S | Collect the errors |
| 7 | The query checks of 23.7: the checks of 7.18 with the dialect of the kind of each source | C | Collect the errors |
| 8 | The other class C checks of 22.5 | C | Collect the errors |
| 9 | The canonical bytes (22.7): at most `MAX_ALERT_BYTES`. Then the etag (4.39). | S | One error `too_large`; stop |

1. Hune runs the steps in the order of the table. Step 1 comes before the validator, as 11.20 and 6.28 require. A subject without the right never reaches the validator.
2. The steps 2, 3 and 4 stop at the first error, as the steps 1 to 4 of 4.36. The steps 5 to 8 collect the errors into one list. At `MAX_ERRORS` minus 1 errors, one more error stops the list and adds `too_many_errors` (4.36 step 7).
3. Step 6 runs on the parts that passed step 5. The steps 7 and 8 run only when the steps 2 to 6 give no error, because they read the typed alert.
4. The list has the order of the walk of 4.36. For each object, the walk takes the members of its table in table order, then the unknown members in input order. The steps 6, 7 and 8 add their errors after it, in the order of the document.
5. After step 6, a create, a save and a restore check the questions of step 1. Each source and each channel of the valid alert that the configuration declares MUST be in them. An id that the configuration does not declare is a class C fault (22.5), and step 8 gives its `bad_reference`. The dry run checks each source only, because it asks no `channel.notify` (27.9). A gap gives `500 internal_error` with the log line `access.prepass_mismatch`, and Hune writes nothing (11.21).
6. The validate route runs the steps 2 to 9 after its access question (30.11). The control route runs the steps of 22.18. The leader runs the steps 7 and 8 with the rule of 26.11 rule 10. After step 9, a create refuses the uid `validate`, `dry-run` or `run-query` with `not_permitted` at `/uid` (30.3).

### 22.5 Classes S and C, and what a stored alert must satisfy

A stored alert is valid on every instance, as a dashboard is (4.3 item 5). Two classes of checks give this rule.

1. Class S: the steps 2 to 6 and 9 of 22.4. They read the bytes alone. They run in `hune-core`, with no I/O and no configuration. They give the stored validity.
2. Class C: the steps 7 and 8 of 22.4. They read the configuration of the instance. The table below lists them.
3. `load`, `poll`, `get`, `history`, `version`, the scan of a volume and the tools of 22.20 run the class S checks only. Their result is a `CanonicalDocument` of the kind `alert` (22.14), or the list of errors.
4. A save refuses an alert that fails a class C check, with `422 invalid_document` (30.19). A stored alert that fails a class C check stays a valid document.
5. The leader runs the class C checks on each enabled alert of its catalog, with the rule of 26.11 rule 10. It also checks that the folder of the alert exists. The leader does not schedule an alert that fails, and the `error` incident of the alert opens at once (25.3).
6. A stored alert that fails a class S check is an invalid entry of the catalog. The leader does not run it and opens no incident for it (26.11 rule 13).

| Class C check | Code | Pointer |
|---|---|---|
| The checks K1 to K3 of each query (23.22): its source, its text in the dialect of the kind of the source, and `instant` | `bad_reference`, the codes of 7.18, `not_permitted` | `/queries/<i>/source`, `/queries/<i>/sql/<n>`, `/queries/<i>/instant` |
| `every` is at least `alerting.min_interval` | `out_of_range` | `/every` |
| Each channel name of `notify`, a text item or the member `channel` of a destination, is a block `channel` of the configuration | `bad_reference` | `/notify/<i>/channels/<j>`, or `/notify/<i>/channels/<j>/channel` |
| The block of a text item is a fixed channel, not a bot (22.2 rule 8) | `not_permitted` | `/notify/<i>/channels/<j>` |
| The block of a destination is a bot with no lock | `not_permitted` | `/notify/<i>/channels/<j>/channel` for a block that is not a bot, `/notify/<i>/channels/<j>/to` for a block with a lock |
| The member `to` has the form of the type of its bot (22.2 rule 9) | `bad_format` | `/notify/<i>/channels/<j>/to` |
| The folder of a stored alert exists (the leader only; at save, the store gives `FolderNotFound`) | `bad_reference` | `""` |

### 22.6 The error object of an alert

An error of an alert has the five members of 4.37: `pointer`, `code`, `message`, `line` and `column`. The example of 4.37 shows the form.

1. `pointer` is the JSON pointer (RFC 6901) of the member or the item, for example `/expressions/1/expression`. The whole document has the pointer `""`.
2. `message` is one English sentence: the member, the rule and the value, with at most 200 characters of the value (4.37).
3. `line` and `column` are `null`, except for the codes `syntax` and `encoding`. For these two codes, they give the place in the bytes of the document, from 1, as 4.37 says.
4. A fault that the lexer or the parser of a Math text finds is the third exception (23.16). Its `column` is the column in the text of the member `expression`, in characters from 1. Its `line` is `null`, because the Math text has one line.
5. A fault of a variable in `message` or `series_line` is the fourth exception (28.3 rule 22). Its `line` and its `column` give the place of the `{{` in the text of the member, from 1.
6. The list has at most `MAX_ERRORS` items. The API carries it in `422 invalid_document` (6.8, 30.19).
7. 23.25 gives each code of an alert, with its cause and its step of 22.4.

### 22.7 Canonical form and etag

The canonical form gives one byte sequence for each alert. Both backends store these bytes, and the etag is their hash.

1. The rules 1 to 11 of 4.38 apply to an alert: line ends, indentation, escapes, integers, numbers (RFC 8785) and the final line end.
2. The members of each object come in the order of the tables of 22.2.
3. The writer leaves out `instant` when it is `false`, and `time_shift`, `message`, `series_line` and `label` when they are absent. It writes each other member. This includes each `null` value, for example `"fire_after": null` and `"min_interval": null`.
4. Each line of `sql` is one element of its array on its own line (4.38 rule 3). The same rule holds for each item of `values` and of `channels`. A destination is one object, with its members in the order of 22.2, each on its own line.
5. The etag is the SHA-256 of the canonical bytes, in lower-case hex: 64 characters (4.39 items 1 and 2). A stored alert that is not valid has no canonical form, so its etag is the SHA-256 of its raw bytes (4.39 item 3).
6. A volume file can hold valid bytes that are not canonical, for example after a manual edit. The store computes the canonical bytes for the etag and the API. The file stays as it is until the next write of Hune for this alert (22.10).
7. The member `enabled` has its own line: `  "enabled": true,` or `  "enabled": false,`. The control route changes this line only (22.18).
8. The writer is idempotent: the canonical form of canonical bytes is the same bytes. The vectors of 23.27 test it.

### 22.8 The format change

1. The member `format_version` gives the format of the alert. This version reads and writes the alert formats 1 and 2. The constant `ALERT_FORMAT_VERSION` of `hune-core` holds the number 2, the highest format that the binary reads.
2. The alert format has its own number. It does not follow the format of a dashboard (4.42), of a folder file (4.41) or of a history metadata file (5.11).
3. Format 2 differs from format 1 in one point: an item of `channels` can be an object, a destination (22.2). The format is 2 if and only if one item of one step is an object. Hune never repairs a format.
4. A document of format 1 with an object item gives `bad_format` at the item. The message says that a destination needs `format_version` 2. A document of format 2 with no object item gives `bad_format` at `/format_version`. The message says that the document has no destination.
5. The writer, the page and the tools write the format that rule 3 gives. So an alert that names fixed channels stays in format 1, and a pod of the previous release reads it. A pod of the previous release lists an alert of format 2 as not valid, with `not_loadable: format 2`, until that pod leaves (4.42 item 9).
6. A stored alert of a format above 2 gives one error `format_version`, with the message `not loadable: format N`. The list shows the entry, and the leader does not run it (4.42 item 2).
7. The rules 3 to 15 of 4.42 apply to the alert format, with `ALERT_FORMAT_VERSION` in place of `FORMAT_VERSION`, and with these changes. The chain has no step, because format 1 is a subset of format 2. Each document is valid in its own format, and Hune reads it with no change. Rule 5 keeps the rule of the two releases (4.42 items 10 and 11). The write format is the lowest format that holds the document. The etag of a document is the SHA-256 of its stored bytes, as 22.7 says.
8. A new necessary member, or a new rule that makes a valid alert invalid, raises the number (4.42 item 8). An optional member and a new value of an enum join the current formats with no new number. The members `message` and `series_line` are of this kind.
9. A binary that does not know a member refuses the alert with `unknown_member`. A binary that does not know a value of an enum refuses it with `bad_format` (23.25). Both refusals are safe (4.42 item 9).
10. The golden fixtures of each released format are in `tests/fixtures/alerts/` (4.42 item 12). The fixture `api-errors-destination.alert.json` is the example of format 2 (22.23). The column `format_version` of `hune_alerts` keeps the stored format.

### 22.9 Identifiers and name spaces

1. The uid of an alert and the id of its folder follow 4.3: `^[a-z0-9][a-z0-9-]{0,39}$`. A create refuses three uids that match this grammar: `validate`, `dry-run` and `run-query`, the last words of three routes (30.3).
2. The uids of alerts and the uids of dashboards are two name spaces. The files `x.json` and `x.alert.json` can be in one folder. The key of a document in the store is its kind and its uid.
3. The client gives the uid of a new alert, in the member `uid` of the document. The server never makes a uid (4.3 item 2).
4. A uid that has a current alert or a version gives `Exists` at a create (5.4 item 1). Only a restore brings back a deleted uid (22.20).
5. The uid of an alert does not change. Its folder can change with a move (22.15).
6. A ref of a query or of an expression follows the grammar of 4.3: `^[A-Za-z][A-Za-z0-9_]{0,15}$`. A ref is unique in its alert (23.2).
7. The state names an open incident by the key (alert uid, kind). The column `open_key` holds `<uid>|<kind>` (26.4). A uid has no `|`, so each text names one key.

### 22.10 The volume layout

The layout of 5.9 gets the entries below. The other entries do not change.

```text
<root>/
  .hune/                               the lock of the writer (5.16); the default state file (26.1b)
  .history-alert/                      reserved; made by the first write of an alert
    <uid>/                             the versions of one alert; mode 0750
      <n>.alert.json                   the bytes of version n (absent for a delete)
      <n>.meta.json                    the metadata of version n (5.11); written last
  <folder id>/
    _folder.json                       the folder file (4.41)
    <uid>.json                         one dashboard
    <uid>.alert.json                   one alert; mode 0640
```

1. An alert file is `<root>/<folder id>/<uid>.alert.json`. The part of the name before `.alert.json` is the uid.
2. The alert versions have their own directory `.history-alert`, because a dashboard and an alert can have the same uid (22.9). The first write of an alert makes it. The scan never reads it.
3. The rows below join the table of 5.10. They apply only with `alerting.enabled = true`. With `alerting.enabled = false`, the scan of 5.10 does not change: it ignores an alert file and writes `store.entry_ignored`, and it ignores `.history-alert` with no log line.

| Place | Entry | Action |
|---|---|---|
| root | `.history-alert` | Reserved. It MUST be a directory. The scan does not read it. |
| root | `<uid>.alert.json`, a regular file with a uid that fits the uid rule | An invalid entry with the error `not_permitted`: an alert needs a folder (22.17) |
| folder | `<uid>.alert.json`, a regular file with a uid that fits the uid rule | An alert |
| folder | `<name>.alert.json` with a `<name>` that does not fit the uid rule | Another entry: ignored, with `store.entry_ignored` |

4. A file of more than `MAX_ALERT_BYTES` is an invalid entry with the error `too_large`. The scan reads at most `MAX_ALERT_BYTES` plus 1 bytes of it (5.10 item 4).
5. Two files with the same alert uid in two places give two invalid entries with the error `not_unique` (5.10 item 3).
6. The alerts of an invalid folder are invalid entries with the error `not_permitted` that names the folder (5.10 item 2).
7. An invalid alert entry of a volume stops the start, as a dashboard does (5.43). After the start, 5.44 applies (22.12).
8. The poll of 5.17 reads alert files with the same signatures and the same steps. For a changed alert file, it writes `alert.changed` with the action `external` in place of `dashboard.changed` (26.19).
9. The path rules of 5.12 apply. Each name comes from a checked id and the fixed suffix `.alert.json`.
10. A writable volume writes an alert as it writes a dashboard: create, save, move, delete, restore, enable and disable. The write steps of 5.13 to 5.16 apply, with `<uid>.alert.json` and `.history-alert` in place of `<uid>.json` and `.history`.
11. A write follows the rules of a dashboard write. These rules are the etag, the `save_id` check, the replay answer, the roll-forward after a crash and the retention (`storage.volume.history_keep`, 22.19). `MAX_ALERTS` bounds the count of alert files (22.22).
12. The volume has no version kind `external` for an alert. A change from outside is a change of the file, for example after `git pull`. The scan or the poll finds it and writes `alert.changed` with the action `external`. Hune writes no version for it.
13. The head version of an alert that a person or a tool wrote is the version 0 until the first save of Hune. `get` shows it with `saved_by` equal to `external`. The next write has the version 1, and the `If-Match` of a request compares the etag of the current file.
14. An alert file at the root of a volume is not valid (22.17). A create, a restore and a move into the root give `FolderNotFound`. A save or a delete of such a file gives `Invalid`. A move out of the root works.
15. A folder delete counts the alert files of the folder. The error `FolderNotEmpty` names the first entry, an alert file too (22.16).
16. With `alerting.enabled = false`, `serve` ignores each alert file, and a write of an alert gives `Unavailable`. The tools of 22.20 carry the alerts whatever the value of `alerting.enabled`.

### 22.11 The read-only rule

An instance has one store, a volume or PostgreSQL. The key `storage.read_only` makes it editable or read-only (13.10). The rule is the same for both stores and for both document kinds.

1. An editable store creates, saves, moves, deletes, restores, enables and disables an alert as it does for a dashboard (22.14, 22.15).
2. A read-only store runs its alerts and writes no document. Each write of the `Store` trait on an alert, a dashboard or a folder gives `ReadOnly`. The API answers `403 read_only_store`, with the order of the questions of 11.35 and 27.18.
3. A read-only store keeps no history. The key `server.history` is not permitted with `storage.read_only = true` (13.10), so the history routes and the restore answer `403 history_disabled` before `read_only_store` (30.8).
4. A change of an alert of a read-only volume is a change of the file, for example with `git pull` or a new image. The leader applies the changed content after one `rescan_interval` (5.17, 25.14 rule 10). Hune keeps no history of the change.
5. A read-only store with no dashboard and no alert stops the start (5.43).
6. The publication of the actions follows `storage.read_only` only: `alert.write` is published for an editable store (27.2, 27.18).
7. A silence, a choice of a channel target and the state of the runs are state, not documents. A read-only store still writes them, in the state database (26.1). A write of the state never gives `read_only_store` (27.18 rule 8).
8. A person writes an alert file by hand, or exports it from another Hune (22.20). The builder, the validate route and the dry run check the alert on an editable instance. Before a deploy, `hune check-files` runs the class S checks on each file of the volume with the readers of the start (13.19a, 33.30).

### 22.12 Checks at start and a file that is not valid

The rules of 5.43 and 5.44 apply to alerts, with the words below.

1. The start stops for an alert file that cannot be read or that breaks the format, when `alerting.enabled = true` (5.43). The message names the file.
2. The start stops for a read-only store with no dashboard and no alert (5.43).
3. The start stops for an alert uid that is in two places of the volume (22.10 rule 5).
4. After the start, the catalog does not take a uid that a new file adds with an error. Hune writes `store.rescan_rejected` (5.43). This holds for each kind.
5. An alert file that becomes not valid keeps its last valid state in the catalog (5.44). The leader runs this last valid state, and the API gives `stale` with the code `file_invalid` (30.6). This holds for each volume, editable or read-only, and for each kind.
6. The store of an alert is the one store of the instance. The alerts and the dashboards of one folder are thus in one store.
7. A move of an alert needs an editable store (22.11). The state of the alerts is in the tables of section 26, in the state database (26.1a, 26.1b).

### 22.13 The PostgreSQL tables of the documents

Schema step 4 makes two tables for the alert documents. 26.3 gives their DDL, with the tables of the state.

1. Table `hune_alerts` has one row for each current alert. Its columns are the columns of `hune_dashboards` (5.24): `uid`, `folder_id`, `version`, `etag`, `format_version`, `title`, `document`, `updated_at` and `updated_by`.
2. Table `hune_alert_versions` has one row for each version. Its columns are the columns of `hune_versions` (5.24): `uid`, `version`, `kind`, `folder_id`, `document`, `etag`, `saved_at`, `saved_by`, `message` and `save_id`.
3. The differences: `folder_id` is `NOT NULL` in both tables, with no foreign key (22.17, 26.6). A `delete` version keeps the last folder (27.13).
4. More differences: `title` has 1 to 128 characters. `document` has at most `MAX_ALERT_BYTES`. `kind` takes the seven kinds of 22.15.
5. The rules 1 to 6 and 8 of 5.24 apply. `document` is `text`, not `jsonb`, and Hune writes `etag` and `document` together. `hune_alert_versions` has no foreign key, so the history of a deleted alert stays.
6. The store writes an alert with the transactions of 5.27, with the alert tables in place of the dashboard tables. The count of P13 counts the rows of `hune_alerts` against `MAX_ALERTS`. A create and a move keep P12 and P14.
7. The `document` of an `enable` or a `disable` version holds the whole alert. A save never writes an `external` version for an alert (22.15). The tables hold no state (22.21).

### 22.14 The Store trait

An alert is a second document kind of the one `Store` trait of 5.3.

1. The trait stays one trait. The types `Uid` and `CanonicalDocument` carry the kind of the document: `dashboard` or `alert`. The key of a document is its kind and its uid.
2. The methods `get`, `create`, `save`, `move_to`, `delete`, `restore`, `history` and `version` work for both kinds. The semantics of 5.4 and 5.5 hold for both, except rule 7 of 5.5 for an alert (22.15).
3. `load` and `poll` give one `Snapshot` and one `Delta` with the entries of both kinds. `Marks` has one item for each kind and uid.
4. `delete_folder` counts the documents of both kinds (22.16). The other folder methods do not change.
5. `Exporter` and `Importer` carry a `DocumentRecord`: the kind, the uid, all versions and the current document with its folder (21.3 gives the edit of 5.3).
6. `hune-core` makes the `CanonicalDocument` of an alert with the class S checks (22.5). The store calls it and has no parser of its own. The enum `AnyStore` stays the one dispatch (3.4, R8).

One trait gives one conformance suite for both kinds (5.33 to 5.36). The folder is shared, and `delete_folder` MUST be atomic for both kinds (5.5 rule 12): with two traits, one transaction would cross two traits. The rules of the etag, of `save_id`, of the version numbers and of the retention are the same. The Rust form of the kind is a choice of the code.

The variants of 5.6 keep their API codes. These variants have a special sense for an alert:

| Variant | Meaning for an alert | API |
|---|---|---|
| `VersionNotFound` | No version at this number. An alert file that Hune never wrote has no version (22.10 rule 13). | `404 not_found` |
| `Exists` | The alert uid has a current alert or a version | `409 already_exists` |
| `FolderNotEmpty` | The folder holds a dashboard, an alert or another entry | `409 folder_not_empty` |
| `ReadOnly` | The store is read-only (22.11) | `403 read_only_store` |
| `Full` | No space, or a limit of 22.22 | `507 storage_full` |

### 22.15 Version kinds and operations

| Version kind | Written by |
|---|---|
| `create` | `Store::create`: an alert with a uid that the store does not hold |
| `save` | `Store::save` from the API, the builder included |
| `restore` | `Store::restore`, from the API or from `hune restore --alert` (22.20) |
| `move` | `Store::move_to` |
| `delete` | `Store::delete`: a tombstone with no document and no etag |
| `enable` | `Store::save` from the control route, when `enabled` becomes `true` (22.18) |
| `disable` | `Store::save` from the control route, when `enabled` becomes `false` (22.18) |

1. The kinds `import`, `external` and `migrate` of 5.2 do not exist for an alert. The CHECK of `hune_alert_versions` lists the seven kinds only (26.3).
2. The API chooses the kind. The store never checks it (5.2). A version of the kind `enable` or `disable` holds the author in `saved_by` and the bytes of the whole alert.
3. Rule 7 of 5.5 (a version `external`) does not apply to an alert. A change from outside writes no version for an alert, on a volume and in PostgreSQL (22.10 rule 12). In PostgreSQL, one transaction holds a version and its effect, so a crash cannot cause the case. A change of a row outside Hune is outside the access model (12.18).
4. The value `external` of the log line `alert.changed` is for a volume file only (22.10). It is not a version kind.

### 22.16 Folders shared by alerts and dashboards

A folder is the group of its dashboards and of its alerts (4.41, 6.11).

1. A folder can hold dashboards and alerts at the same time. The folder file does not change.
2. `Store::delete_folder` returns `FolderNotEmpty` while a current dashboard or a current alert is in the folder. The history does not count (5.5 rule 12).
3. The API answers `409 folder_not_empty` (6.8). The message names the kind and the uid of the first document that the store found.
4. On a volume, step 3 of `delete_folder` (5.15) returns `FolderNotEmpty` for each entry other than `_folder.json`. An alert file is such an entry, and the message names it.
5. In PostgreSQL, the folder has no foreign key from `hune_alerts`. 26.6 gives the transaction that refuses the delete. The module `alerting` adds no folder route, and the routes of 6.11 keep their actions.

### 22.17 An alert needs a folder

A dashboard can have no folder (19.38). An alert always has one.

1. The API refuses a create or a move of an alert with `folder` equal to `null` (30.5, 30.7).
2. The column `folder_id` of `hune_alerts` and of `hune_alert_versions` is `NOT NULL` (26.3). An alert file at the root of a volume is not valid (22.10).
3. Hune does not use the reserved value `_root` of 19.38 for an alert. The tree of section 27 has no alert below `_root`.
4. The reasons: the folder is the group of an alert, and a grant on a folder covers its alerts. A grant on `_root` would make a second way to the same alerts. The cost: an author MUST have a folder before the first alert.
5. The page can make the folder for the author. The author types a name in the field Folder, and the page makes the folder at the save of the alert (D194, 30a.12). The server has no new route for it, and a create of an alert never makes a folder.

   The page sends two requests: `POST /api/folders` with `{"id", "title"}`, then the create of the alert (30.5). The first request needs `dashboard.write` on the service (11.21), and the second needs `alert.write`. An author with only one of the two rights gets the `403` of the request that fails.
6. The page derives the id from the name. It makes the name lower case. It removes the accent of each Latin letter, so `é` gives `e`. It replaces each run of characters outside `a` to `z` and `0` to `9` with one `-`. It removes the `-` at each end.

   The id MUST match `^[a-z0-9][a-z0-9-]{0,39}$`, else the page refuses the name and shows the rule. A name matches a folder of the store when it equals the id or the title of the folder, in lower case. A derived id that equals the id of such a folder uses that folder, and the page makes no folder. The title of a new folder is the name as typed, with the rules of 6.11.
7. A failure of the second request leaves the folder. The folder is empty and the author can delete it (11.21). The next save finds the folder by its name and sends the create of the alert only. The two requests are not atomic.

### 22.18 The member `enabled` and the control route

The member `enabled` tells whether the leader runs the alert. The control route `POST /api/alerts/{uid}/control` changes this member alone (30.9).

1. The route reads the current alert from the store. It sets `enabled` to the value of the request, and it writes the canonical bytes. Only the line of `enabled` changes (22.7 rule 7).
2. A disable runs the class S checks on the result as a self-check. A fault gives `500 internal_error`. A disable runs no class C check, so a disable of a stored alert that fails a class C check works.
3. An enable runs the steps 2 to 9 of 22.4 on the result. It asks no access question of step 1. A fault gives `422 invalid_document` with the errors of 22.6.
4. The store gets a `save` with the kind `enable` or `disable`, `If-Match`, the expected folder and the subject in `saved_by` (`-` in the mode `open`). The store gets the `If-Match` of the request only when it equals the etag of the version of rule 1. Else it gets an etag that no document has, so the answer is `409 conflict` after the `save_id` check of 6.6.
5. A control that sets the value that the alert has changes no byte. The result is `unchanged`, with no version (5.5 rule 5). An old `If-Match` gives `409 conflict` also in this case (rule 4).
6. The route asks `alert.control` only (27.10). It does not ask `alert.write`, `source.query` or `channel.notify`.
7. An alert of a read-only store cannot change. The route answers `403 read_only_store` with the order of 11.35 and 27.18.
8. A save through the API can change `enabled` too, with the version kind `save`. The page changes `enabled` of a saved alert with the control route only (30a.12). At its next poll of the catalog, the leader applies each new version in version order (25.14).

### 22.19 History and retention

1. The history of the alerts follows the keys `server.history` and `history_keep` of the store (13.10), as the history of the dashboards does. One rule holds for all documents.
2. The store keeps the newest `history_keep` versions of each uid: the rows of `hune_alert_versions` in PostgreSQL, and the files of `.history-alert` on a volume. The retention runs after each written version. In PostgreSQL it uses a statement of the form of P19 (5.26).
3. With `server.history = false`, the store keeps the newest version only. The save protocol needs this version (19.39).
4. A tombstone counts as a version (5.18 item 4). The history routes of an alert follow 30.8, and 27.7 gives their questions.
5. A version of the kind `enable` or `disable` counts as a version. A person or a tool that switches `enabled` often removes the older versions of the edits. A higher `history_keep` limits this effect.
6. The pages of the alerts write each version with the message `""`: a save, a control, a move and a restore (30a.15, 33.19). A client of the API can give a message of 0 to 500 characters (30.5). The history routes give the message of each version, also the empty message (30.8).
7. A read-only store has no `history_keep` and writes no version (22.11).
8. The status and the disabled spans of an alert come from the versions of the kinds `enable` and `disable`. PostgreSQL reads them in SQL. A volume reads them from the history of the store, 100 versions for each page, newest first.
9. The precision of rule 8 is the precision of the history that the store keeps. A lost `disable` with a kept `enable` gives no span. A lost `enable` gives a span that is open to the end of the range. With no history, the chart draws the alert as it is now (33.11).

### 22.20 The tools

The tools `export`, `import`, `copy-store` and `restore` carry alerts. One backup thus holds all documents.

1. `hune export` writes each current alert as `<dir>/<folder>/<uid>.alert.json`, with the bytes rule of 5.38 and 4.42 item 5. It writes each version as `.history-alert/<uid>/<n>.alert.json` and `<n>.meta.json`, or as `<n>.meta.json` only for a `delete` version.
2. The metadata file has the members of 5.11. Its `kind` is one of the seven kinds of 22.15. Its `folder` is text and is never `null`.
3. `hune import` reads these files into an empty store, with the checks of 5.39. It runs the class S checks on each current alert and each version, and it checks the metadata and the SHA-256 of each version.
4. The check "the target is empty" of `hune import` and `hune copy-store` counts the rows of the twelve tables of 26.3 for a PostgreSQL target. The state tables count too. A target with state rows of an earlier use is not empty.
5. `hune copy-store` copies the alerts of the source and their versions into the target. It verifies them as 5.37 item 8 gives.
6. An alert that has no version, for example a file that Hune never wrote, gets version 1 at an import. The importer writes it with the kind `create`, `saved_by` equal to `-` and the message `import`.
7. `hune restore -c <file> --alert <uid> [--version <n>]` restores a deleted alert, with the steps of 5.40. The command line gives exactly one of `--uid` and `--alert`.
8. The tools read the alert tables and the alert files whatever the value of `alerting.enabled`. A backup thus keeps the alerts of an installation that turned the module off.
9. Each tool prints the counts of alerts and of alert versions, with the counts of 5.37 item 9.
10. The directory that `export` writes is a valid volume root. With `alerting.enabled = true`, a volume on this directory shows and runs its alerts.
11. The tools never carry the state (22.21). After an import into an empty store, the state is empty. An incident that was open at the time of the export opens again at the next run that breaches, and Hune sends its messages again.
12. The backups of the PostgreSQL platform (5.41) hold the documents and the state. A copy of a volume holds the documents. The SQLite state file is a separate copy (26.1b rule 18).
13. A command that writes to the store needs `storage.read_only = false` in its file. `import`, `restore` and the target of `copy-store` stop with the error `storage.read_only: expected false for a command that writes to the store, found true`. `export` and the source of `copy-store` work on a read-only store.
14. The tools ask the PDP nothing (5.39), and a person who can write the store is outside the access model (12.18).

### 22.21 The state is not a document

The silences, the runs, the run log, the series, the stored values, the incidents, their members, the pairs, the outbox and the transitions are state.

1. The state is not in the history of an alert. A change of the state writes no version.
2. The state is not a `CanonicalDocument`. It has no etag and no `If-Match`.
3. The tools never carry the state (22.20). Section 26 owns the tables of the state and their retention.
4. 25.14 gives the effect of an edit, a disable and a delete on the state. A silence stays after each of them (25.13).
5. The state is in the state database (26.1a, 26.1b). A volume never holds the state in an alert file, a history file or a folder file.

### 22.22 Limits of the store for alerts

| Constant | Value | Applies to |
|---|---|---|
| `MAX_ALERT_BYTES` | 1,048,576 (1 MiB) | The input bytes and the canonical bytes of one alert |
| `MAX_ALERTS` | 1,000 | The current alerts in one store |
| `ALERT_FORMAT_VERSION` | 2 | The highest alert format that this version reads and writes (22.8). It writes 1 or 2 by the rule of 22.8. |
| `MAX_TEMPLATE_CHARS` | 500 | The characters of the member `message` (22.2, 28.3) |
| `MAX_SERIES_LINE_CHARS` | 200 | The characters of the member `series_line` (22.2, 28.3) |
| `MAX_DEST_LABEL_CHARS` | 100 | The characters of the member `label` of a destination (22.2) |
| `MAX_FOLDER_ID_CHARS` | 40 | The characters of a folder id (22.17) |

1. `MAX_ALERT_BYTES` is a constant of `limits.rs` in `hune-core`, next to `MAX_DOCUMENT_BYTES` (4.35). An alert has 8 queries of 256 KiB at most (`MAX_SQL_BYTES`), so the limit of the document applies first.
2. The bound of 1 MiB keeps the catalog of each instance and the memory of the leader small. A real alert has a few KiB.
3. `MAX_ALERTS` is a constant of `crates/hune-store/src/types.rs`, next to `MAX_DASHBOARDS` (5.7). A `create` above it returns `Full`.
4. The reason for 1,000: the leader holds the schedule and runs every alert. 1,000 alerts at `every` = 1m give about 17 runs each second, and 26.9 computes each bound of the state from this number.
5. `MAX_FOLDERS` counts the folders of both kinds, because a folder is shared. `MAX_MESSAGE_CHARS`, `MAX_SUBJECT_CHARS` and `MAX_HISTORY_PAGE` apply to alerts (5.7).
6. The body of an alert create holds at most `MAX_ALERT_BYTES` plus the other members. The minimum of `server.max_request_bytes` (4.35) is higher, so no key changes. A test compares the table with `limits.rs` and `types.rs` (section 32).

### 22.23 A worked example

The alert `api-errors` is in the folder `api`. In a volume, its file is `<root>/api/api-errors.alert.json`. In PostgreSQL, it is the row of `hune_alerts` with the uid `api-errors` and the folder `api`. The text below is its canonical form, byte for byte, followed by one line end.

```json
{
  "format_version": 1,
  "uid": "api-errors",
  "title": "API error rate while the API answers",
  "enabled": true,
  "unit": "percent",
  "every": "1m",
  "queries": [
    {
      "ref": "A",
      "source": "logs",
      "format": "time_series",
      "sql": [
        "SELECT $__timeInterval(ts) AS t, 100 * countIf(status >= 500) / count() AS error_pct",
        "FROM http_log",
        "WHERE $__timeFilter(ts) AND service = 'api'",
        "GROUP BY t ORDER BY t"
      ],
      "time_from": "now-10m",
      "min_interval": "1m",
      "max_data_points": 60
    },
    {
      "ref": "B",
      "source": "metrics",
      "format": "table",
      "sql": [
        "min(up{job=\"api\"})"
      ],
      "instant": true,
      "time_from": "now-5m",
      "min_interval": null,
      "max_data_points": 60
    }
  ],
  "expressions": [
    {
      "ref": "C",
      "kind": "reduce",
      "input": "A",
      "function": "mean",
      "mode": "drop_non_numeric"
    },
    {
      "ref": "D",
      "kind": "math",
      "expression": "$C * ($B == 1)"
    },
    {
      "ref": "E",
      "kind": "threshold",
      "input": "D",
      "steps": [
        {
          "severity": "warning",
          "is": "above",
          "values": [
            5
          ]
        },
        {
          "severity": "critical",
          "is": "above",
          "values": [
            20
          ]
        }
      ]
    }
  ],
  "condition": "E",
  "fire_after": "3m",
  "keep_firing_for": "5m",
  "if_no_data": "error",
  "if_error": "error",
  "notify": [
    {
      "after": "0m",
      "channels": [
        "ops-telegram"
      ]
    },
    {
      "after": "30m",
      "channels": [
        "portal-oncall"
      ]
    }
  ]
}
```

What the example shows:

1. `logs` is a `clickhouse` source and `metrics` is a `prometheus` source of the configuration. The class C checks of 22.5 need both sources and the channels `ops-telegram` and `portal-oncall`.
2. A has the format `time_series`, so A is a ref of the type `series`. C reduces it to the mean error rate of the last 10 minutes of each series. B has the format `table`, so B is a ref of the type `numbers`. D is C while each API target answers (`min(up) == 1`), else 0. E is the condition: a series is in breach at the level `warning` above 5, and at the level `critical` above 20.
3. The writer keeps `instant` of B, because its value is not `false`. It keeps `"min_interval": null`. It leaves out `time_shift`, because no query has it.
4. The incident opens with a message to `ops-telegram`. When it is open and no silence covers it 30 minutes later, `portal-oncall` gets a message too (25.8).

The canonical bytes have 1,738 bytes with the final line end. A change of `enabled` to `false` adds one byte. This paragraph gives no hash value: the test computes it. The fixture `tests/fixtures/alerts/api-errors.alert.json` holds the bytes of the block above. The test of section 32 does these steps:

1. Read the fixture and check that it has 1,738 bytes. Validate it with the expected uid `api-errors` and a configuration that declares the two sources and the two channels. Check that the result has no error and that its canonical bytes equal the fixture bytes.
2. Compute the SHA-256 of the fixture bytes with a library that is not the code of Hune. Check that the etag of the result equals this value in lower-case hex.
3. Store the alert in each backend. Check that `get` gives the same bytes and the same etag.

The fixture `tests/fixtures/alerts/api-errors-destination.alert.json` is the same alert in format 2. It has `"format_version": 2`, a `message` and a `series_line`, and this first step:

```json
    {
      "after": "0m",
      "channels": [
        {
          "channel": "team-discord",
          "to": "1103456789012345678",
          "label": "Ops › #api-alerts"
        }
      ]
    }
```

The fixture needs the bot `team-discord` in the configuration of the test. The test of section 32 checks that the format is 2 and that the canonical bytes equal the fixture bytes. It checks that the same document with `"format_version": 1` gives `bad_format` at `/format_version` and at the item (22.8 rule 4).

## 23. Queries and expressions

### 23.1 The data path of an alert

An alert turns the frames of its queries into a list of series, each with a value and a level. Each run follows these steps. The dry run (24.11) follows the same steps with the same code, and writes no state.

1. The leader starts the run at the time `t` (24.2). The range of each query comes from `t` (23.5).
2. Each query runs with the steps of 7.2, the interval rule of 23.6 and the admission of 24.3. Its answer is a frame of 7.16.
3. Each frame becomes a ref of the type `series` or `numbers` (23.8 to 23.11).
4. Each expression makes its ref from earlier refs, in array order (23.13 to 23.19).
5. The condition gives one item for each series: the series key, the value, the breach and the level (23.20).
6. The run class (24.5), the state of the series (section 25) and the stored values (24.9) read these items.

A fault at a step gives a run code and the ref of the fault (23.26, 24.12). 24.5 gives the class of the run and the step at which the run stops.

```text
queries, in array order               expressions, in array order                      condition
A: text -> frame (7.16) -> ref A --+
                                   +--> C = Reduce(A) --> D = Math($C, $B) --> E = Threshold(D)
B: text -> frame (7.16) -> ref B --+                                              |
                                                       one item per series: key, value, breach, level
```

### 23.2 Refs and their order

1. Each query and each expression has the member `ref`. Its grammar is the grammar of a query ref (4.3): `^[A-Za-z][A-Za-z0-9_]{0,15}$`.
2. A ref is unique over the queries and the expressions of the alert. Hune compares the bytes, so `a` and `A` are two refs. A second use gives `not_unique` at the `ref` of the second item in ref order.
3. The ref order is the queries in array order, then the expressions in array order. The run computes each ref one time, in this order.
4. An expression reads a ref with its member `input` (Reduce, Resample and Threshold) or with a `$REF` of its Math text. It reads only refs that come before it in the ref order. Another name gives `bad_reference`. Thus a cycle cannot exist, and the array order is the run order.
5. Each ref, except the condition, is read by a later expression. Else the save gives `not_used` at the `ref` of the item (23.22, rule X7). A query that feeds nothing costs the source and needs `source.query`.
6. A name always names the first item with this ref in ref order.

Example: an alert has the queries `A` and `B`. Its expressions are `C` (input `A`), `D` (`$C * ($B == 1)`) and `E` (input `D`). The ref order is `A`, `B`, `C`, `D`, `E`.

### 23.3 The alert query

An alert query is the panel query object of 4.15 and 4.15a. The validator of section 4 and the checks of 7.18 check it with the profile "alert". This paragraph and 23.4 give the differences. There is no second query format.

| Member | Type | Rule in an alert | Rule in a panel (4.15, 4.15a) |
|---|---|---|---|
| `ref` | text | Mandatory. The grammar and the rules of 23.2. | Optional in `data.query`: absent means `A`. |
| `source` | text | A source id (4.3). The configuration declares it (item 9 of 7.18, class C). | The same. |
| `format` | enum | `table` or `time_series`. The value `logs` gives `not_permitted`. | `logs` is permitted in a panel of the type `logs`. |
| `sql` | array of text | The lines of 4.16: SQL, PromQL, or the JSON query of a `mongodb`, `kafka` or `redis` source. | The same. |
| `instant` | boolean, optional | `true` only on a `prometheus` source (7.51, item PR7 of 7.59). The canonical form leaves out `false`. | The same. |
| `time_from` | text | Mandatory. The grammar `time-from` of 4.15. 23.5 gives the range. | Optional: absent means the range of the dashboard. |
| `time_shift` | text, optional | The grammar `time-shift` of 4.15. Absent: no shift. The canonical form leaves out an absent member. | The same. |
| `min_interval` | text or null | A duration from `1ms` to `1d` (4.4). `null` means 1 ms. 23.6. | The same. |
| `max_data_points` | integer | 1 to 10,000. Never `null`. 23.6. | `null` means the width of the plot. |

1. The order of the table is the canonical order (22.7). Each member is mandatory, except `instant` and `time_shift`. No member has a default, except `instant` (22.1 rule 3).
2. The member checks of step 5 of 4.36 apply with this table. A member that the table does not list gives `unknown_member`, except the members of 23.4.
3. At run time, the query follows the steps 5, 6 and 8 to 15a of 7.2 (24.4). It has no catalog read, no etag and no variable value. 23.5 and 23.6 give the inputs of step 6.

### 23.4 Members and forms that an alert query refuses

In the table, `.../` is the pointer of the query: `/queries/<i>/`.

| Member or form | Code | Pointer | Reason |
|---|---|---|---|
| `hide` | `not_permitted` | `.../hide` | A query that does not run feeds nothing. The eye of the builder hides a query from the chart of the dry run only (30a.10). |
| `hide_time_override` | `not_permitted` | `.../hide_time_override` | An alert has no title bar with a note. |
| `lookup` | `not_permitted` | `.../lookup` | No measured need. A Math join covers the case. Hune checks no member of the value. |
| `extra_queries`, `query`, `reuse` | `unknown_member` | the member | An alert query is one flat object. |
| `format` = `logs` | `not_permitted` | `.../format` | A log frame has no value column. |
| `max_data_points` = `null` | `wrong_type` | `.../max_data_points` | An alert has no plot. |
| A placeholder of a variable (rule A2) | `not_permitted` | the SQL line: `.../sql/<n>` | An alert has no variable. |

The profile "alert" changes the checks at save of the kind of the source (7.18, 7.26, 7.36, 7.47, 7.59, 7.66, 7.89) with these rules:

- A1. The alert has no variable. The checks run with an empty set of variables, so each rule of a variable gives its fault. A query parameter of 7.6a gives `bad_reference` (item 12 of 7.18). `$__conditionalAll` gives `bad_format` (item 4), and `$__adhocFilters` gives `not_permitted` (item 19).
- A2. A placeholder that warning 1 of the kind names is a fault with the code `not_permitted` at its SQL line. The table below gives the forms for each kind.
- A3. The other warnings stay warnings. A warning never stops a save (7.18).
- A4. The macros stay. They expand with the range of 23.5 and the interval of 23.6: 7.10, 7.22, 7.34, 7.45, 7.54 and 7.63.
- A5. `$__keys` outside a lookup gives `not_permitted` (item 9 of 7.98), as in a panel.

| Kind of the source | Forms that give `not_permitted` (A2) | Forms that stay text |
|---|---|---|
| `clickhouse`, `postgres`, `mysql` | `$name`, `${name}` and `${name:format}`, with a name that does not start with `__`, in code, in a string or in a quoted name (7.6, warning 1 of 7.18) | A placeholder in a comment |
| `mongodb` | `${name}` and `${name:format}` in a string value (warning 1 of 7.36) | `$name`: a field path |
| `kafka`, `redis` | `${name}` and `${name:format}` in a string value (warning 1 of 7.47 and of 7.89) | `$name` in a string value |
| `prometheus` | `$name` and `${name}` in a string (warning 1 of 7.59). In code, item PR2 gives `bad_format`, as in a panel. | A `$` with digits only, as `$1` of `label_replace` |

A text `'$1'` in a SQL string is a placeholder of 7.6, so rule A2 refuses it. Write `concat('$', '1')` to get this text.

### 23.5 The range of an alert query

An alert has no dashboard range. The server computes the range of each query from the start time `t` of the run (24.2). This is an exception to 7.3: the server reads its clock for an alert run and for a dry run only. The rule of 7.3 for a panel does not change.

The steps restate 9.8b and the date math of 9.9, with the zone UTC:

1. `to_ms` is `t`.
2. `from_ms` is `time_from`, resolved as the `from` of 9.9, with `now` equal to `t`. `-<count><unit>` subtracts: `s`, `m`, `h`, `d` and `w` are fixed lengths in UTC, and `M` and `y` are calendar months and years. A day that the target month does not have becomes the last day of that month. `/<unit>` goes to the start of the unit in UTC, and a week starts on Monday at 00:00.
3. With `time_shift`, both ends move back by `<count><unit>`, with the rule of step 2. The shift comes after `time_from`.
4. When `from_ms` equals `to_ms`, `to_ms` becomes `from_ms` plus 1 (9.8b, step 3).
5. Both ends are from 0 to 4294967295999 (7.3). Else the query fails with the run code `invalid_time_range` (6.8, 24.12), and Hune sends nothing to the source.

| `t` | `time_from` | `time_shift` | `from_ms` | `to_ms` |
|---|---|---|---|---|
| 1796206650000 (2026-12-02T10:17:30.000Z, a Wednesday) | `now-10m` | absent | 1796206050000 (10:07:30.000Z) | 1796206650000 |
| the same | `now-1h` | `1d` | 1796116650000 (2026-12-01T09:17:30.000Z) | 1796120250000 (2026-12-01T10:17:30.000Z) |
| the same | `now/d` | absent | 1796169600000 (2026-12-02T00:00:00.000Z) | 1796206650000 |
| the same | `now-1d/d` | absent | 1796083200000 (2026-12-01T00:00:00.000Z) | 1796206650000 |
| the same | `now/w` | absent | 1795996800000 (2026-11-30T00:00:00.000Z, a Monday) | 1796206650000 |
| 1806480000000 (2027-03-31T08:00:00.000Z) | `now-1M` | absent | 1803801600000 (2027-02-28T08:00:00.000Z) | 1806480000000 |
| 1796169600000 (2026-12-02T00:00:00.000Z) | `now/d` | absent | 1796169600000 | 1796169600001 (step 4) |

### 23.6 The interval rule and `max_data_points`

1. The interval `I` and the interval in seconds `S` follow 7.4 with the range of 23.5. `D` is the member `max_data_points` of the query. `L` is the member `min_interval` in milliseconds, or 1 when it is `null`.
2. For a source of the kind `prometheus`, `I` follows 7.51, with the same `D` and the same range. `L` is `min_interval`, or the key `scrape_interval` of the source when `min_interval` is `null`.
3. `max_data_points` is an input of the interval rule only. It does not cap the rows. The caps of the source bound the frame (8.3).
4. The macros and the member `interval_ms` of the frame use `I`, as for a panel query (7.10, 7.16, 7.54).

| Range | `D` | `min_interval` | `R` (ms) | `I` (ms) | `S` (s) |
|---|---|---|---|---|---|
| 10 min (600,000 ms) | 60 | `null` | 10,000 | 10,000 | 10 |
| 10 min | 60 | `1m` | 10,000 | 60,000 | 60 |
| 1 h (3,600,000 ms) | 60 | `null` | 60,000 | 60,000 | 60 |
| 5 min (300,000 ms) | 1 | `null` | 300,000 | 300,000 | 300 |
| 10 min | 10,000 | `null` | 60 | 50 | 1 |
| 10 min, a `prometheus` source with `scrape_interval` = `15s` | 60 | `null` | 10,000 | `I0` = 15,000, `G` = 55, `I` = 15,000 | 15 |

### 23.7 The checks of a query at save

Hune checks each query in array order. Each fault is one error of the form of 22.6.

1. The member checks of the table of 23.3, and the refusals of 23.4. These checks are class S (22.5).
2. The rules of 4.16 on `sql`: one line or more, no line end in a line, and a joined text of `MAX_SQL_BYTES` at most. A longer text gives one error `too_large` at `sql`, and its lines get no other check.
3. The class C checks K1 to K3 of 23.22 read the configuration (22.5). A source that the configuration does not declare gives `bad_reference` at `source`, and the text gets no other check.
4. K2 runs the checks of the kind of the source with the profile of 23.4. The pointer names the SQL line, for example `/queries/0/sql/2`. The members `line` and `column` are `null`, and the message gives the column in the line (7.18).
5. The save also needs `source.query` on the source of each query (27.7).

The faults of the texts and the other errors of the alert are one list of `MAX_ERRORS` items at most (4.36, step 7). The warnings follow the caps of 7.18.

### 23.8 From a frame to a ref: the types `series` and `numbers`

Each ref has one of two types. The run makes the ref of a query from its frame with the rules of 23.9 to 23.11.

| Type | An item holds | Example |
|---|---|---|
| `series` | A label set and a list of points. A point is a time and a value. The times are epoch milliseconds (9.12) and they increase strictly. An item can have no point. | `{host=a}: 1@0, 2@60` |
| `numbers` | A label set and one value. The value can be `null`. | `{host=a}: 12.5` |

1. A label set is a set of labels. A label is a name and a value, and each name occurs one time in a set. A value is a text that is not empty.
2. A label with the empty text as its value is not in the label set. This is the rule of Prometheus: an empty label value is no label. A `null` label value counts as the empty text (9.22, rule 5).
3. A value is an IEEE 754 binary64 double: a finite number, NaN, +Inf or -Inf. A ref can hold NaN and infinities. Only the condition refuses them (23.20).
4. A series has no `null` value. A `null` cell of a frame is an absent sample: it gives no point.
5. In one ref, two items never have the same label set.
6. The items of a ref have an order. The table gives it.

| Ref | Its items | Their order |
|---|---|---|
| A query with `format` = `time_series` | 23.9 | The order of 9.22, rule 6 |
| A query with `format` = `table` | 23.10 | The row order of the frame |
| Reduce, Resample, Threshold | One item for each item of the input | The order of the input |
| Math | 23.15 | The order of the matches (23.15, rule J5) |

### 23.9 The rule for `time_series`

The rule restates 9.22 for the server. `hune-core` holds a Rust copy of the long-to-wide function of 9.22 (rules 2 to 7). The page keeps its JavaScript copy, the function `longToWide` of `web/js/transform.js`. 23.12 gives the vectors that test both copies.

1. T1. A frame with no row gives a ref with no item. Hune does not check its columns, because a MongoDB frame with no row has no column (7.16c).
2. T2. The time column is the first column of the kind `time`. A frame with no such column gives `bad_frame`.
3. T3. The label columns are the columns of the kind `text`. Two label columns with one name give `bad_frame`.
4. T4. The value columns are the other columns, except the time column (9.22, rule 2). A second `time` column, a `bool` column and a `null` column are value columns. The frame MUST have exactly one value column, and its kind MUST be `number` or `number_text`. Else the run gives `bad_frame`.
5. T5. Hune leaves out each row with a `null` time. It counts the label sets `L` and the distinct times `T` of the other rows. Before it builds a field, it checks the budgets of 23.23.
6. T6. Hune applies the rules 3 to 7 of 9.22. These rules give the stable sort by time and the distinct times. They also give the order of the label sets and "the last row wins". The function applies also to a frame with no label column: then the frame has one label set, the empty set. The page applies 9.22 only to a frame with a text field, but an alert applies it always.
7. T7. Each wide field becomes one item. Its label set is the labels of the field, without each label whose value is the empty text (23.8, rule 2). Its points are the cells that are not `null`, in time order. 23.11 gives the value of each point.

Rules for the Rust copy:

- The order of the label sets compares the label values by UTF-16 code units, as the operator `<` of JavaScript does (9.22, rule 6). The byte order of UTF-8 gives another order for a character above U+FFFF. The case `utf16_order` of FE-200 tests it.
- Two times are one time when they are equal numbers.
- The last row of a time and a label set gives the cell (9.22, rule 7). When this row has a `null` value, the item has no point at this time.
- T7 cannot make two items with one label set. Two label sets of T6 differ in one column at least, and the removal of an empty value keeps this difference.

The case `prom_texts` of 23.12 gives an example: a Prometheus frame of 7.57 with the texts `"nan"` and `"inf"`.

### 23.10 The rule for `table`

1. B1. A frame with no row gives a ref with no item.
2. B2. The label columns are the columns of the kind `text`. Two label columns with one name give `bad_frame`.
3. B3. The value column is the one column of the kind `number` or `number_text`. No such column, or two of them, give `bad_frame`. A column of the kind `time` is not a label and not a value: Hune ignores it. A column of the kind `bool` or `null` gives `bad_frame`.
4. B4. Hune counts the rows. Before it builds an item, it checks the budgets of 23.23.
5. B5. Each row gives one item. Its label set comes from the label columns, with the rule 2 of 23.8. Its value follows 23.11, and a `null` cell gives the value `null`.
6. B6. Two rows with one label set give `bad_frame`. This is the rule of Grafana: each label set is unique. Thus a table with no label column holds one row at most.

Example: the time column `t` is not a label.

| `t` (`time`) | `host` (`text`) | `lag` (`number_text`) |
|---|---|---|
| 1794211200 | `a` | `"12"` |
| 1794211200 | `b` | `null` |

The ref has the items `{host=a}: 12` and `{host=b}: null`.

The frames of the Kafka queries `offsets` and `lag` have two or more columns of the kinds `number` and `number_text` (7.43). An alert query on them gives `bad_frame`. A Redis query `info` with two fields of the type `number` gives `bad_frame` too.

### 23.11 The conversion of numbers

| Kind of the column | Cell of the frame (7.16) | Value in the ref |
|---|---|---|
| `number` | A JSON number | The same double. |
| `number` | The text `"nan"`, `"inf"` or `"-inf"` | NaN, +Inf or -Inf. The frames of 7.16, 7.16a, 7.16c, 7.57 and 7.88 use these three texts. |
| `number_text` | A text of digits, with an optional `-` and an optional fraction | The nearest double: IEEE 754 rounds to the nearest value, and a tie goes to the even value. `parseFloat` of JavaScript gives the same double. |
| `number_text` | A text with a value outside the range of a double | +Inf or -Inf. |
| `number` or `number_text` | `null` | No point in a series. The value `null` in a table. |
| `time` | Unix seconds, with a fraction | Epoch milliseconds: the seconds times 1000, as a double (9.12). |
| `text` | A text or `null` | A label value. `null` counts as the empty text. |

1. A `number_text` value above 2^53 loses precision. The text `"9007199254740993"` gives 9007199254740992. A table of a dashboard shows the exact text (9.15). An alert uses the double.
2. A PostgreSQL `numeric` with the value NaN or an infinity is `null` in the frame (7.16a). It is an absent sample, not NaN. The same holds for a MongoDB `Decimal128` (7.16c).

### 23.12 The shared vectors of the two copies

The JavaScript copy of the page and the Rust copy of `hune-core` read the same vector files. Each file is under `tests/frontend/vectors/`.

| File | Content | JavaScript test | Rust test |
|---|---|---|---|
| `FE-14-long-to-wide.json` | The long-to-wide of 9.22. The alert does not change the file. | The front test of 9.22 (16.10a) reads it. | It runs each case through the Rust long-to-wide and compares each field. It skips the member `names`, because the display names of 9.13 are a rule of the page. |
| `FE-200-alert-frames.json` | The cases of `time_series` for an alert: one value column, `bad_frame`, the number texts, the order of the labels. | It runs the member `wide` of each case through `longToWide`. | It runs each case through the rule of 23.9 and compares `wide` and `series`, or `code`. |
| `FE-201-alert-table.json` | The cases of the rule of 23.10. | None: the page has no copy of this rule. | It runs each case through the rule of 23.10 and compares `numbers` or `code`. |

The file form of FE-200 and FE-201 is the form of FE-14: one object with the member `id` and one member for each case. A case has these members:

| Member | File | Rule |
|---|---|---|
| `cols` | both | The columns of the frame, in the form of FE-14: `name`, `kind` and `values`. A time is in Unix seconds, and a cell of the kind `number` can be `"nan"`, `"inf"` or `"-inf"` (7.16). |
| `wide` | FE-200 | Optional. The fields of the long-to-wide, in the form of `expect` of FE-14: `name`, `labels` and `values`. |
| `series` | FE-200 | The items of the ref: `labels` and `points`. A point is an array of the time in epoch milliseconds and the value. |
| `numbers` | FE-201 | The items of the ref: `labels` and `value`. |
| `code` | both | `"bad_frame"`, for a case that gives this run code. A case has exactly one of `series`, `numbers` and `code`. |

In each expected member, NaN, +Inf and -Inf are the texts `"nan"`, `"inf"` and `"-inf"`. The members of `labels` come in byte order of the names. The JavaScript test changes the three texts into numbers before it compares. One case shows the form:

```json
{
  "id": "FE-200",
  "prom_texts": {
    "cols": [
      { "name": "Time", "kind": "time", "values": [1794211200, 1794211200, 1794211215, 1794211215] },
      { "name": "instance", "kind": "text", "values": ["a:9100", "b:9100", "a:9100", "b:9100"] },
      { "name": "job", "kind": "text", "values": ["api", "api", "api", "api"] },
      { "name": "Value", "kind": "number", "values": [1, "nan", "inf", null] }
    ],
    "wide": [
      { "name": "Time", "labels": null, "values": [1794211200000, 1794211215000] },
      { "name": "Value", "labels": { "instance": "a:9100", "job": "api" }, "values": [1, "inf"] },
      { "name": "Value", "labels": { "instance": "b:9100", "job": "api" }, "values": ["nan", null] }
    ],
    "series": [
      { "labels": { "instance": "a:9100", "job": "api" }, "points": [[1794211200000, 1], [1794211215000, "inf"]] },
      { "labels": { "instance": "b:9100", "job": "api" }, "points": [[1794211200000, "nan"]] }
    ]
  }
}
```

The cases of FE-200. The column `cols` gives `name:kind = values`, with the times in seconds.

| Case | `cols` | Expected |
|---|---|---|
| `prom_texts` | The example above | `wide` and `series` above |
| `no_label_column` | `t:time = [60, 0, 120]`, `v:number = [2, 1, 3]` | `wide`: `t` = `[0, 60000, 120000]`, `v` with the labels `{}` = `[1, 2, 3]`. `series`: `{}: 1@0, 2@60, 3@120`. |
| `empty_label_value` | `t:time = [0, 0, 60]`, `host:text = [null, "x", ""]`, `v:number = [1, 2, 3]` | `wide`: `t` = `[0, 60000]`, `v` with `{host: ""}` = `[1, 3]`, `v` with `{host: "x"}` = `[2, null]`. `series`: `{}: 1@0, 3@60`; `{host=x}: 2@0`. |
| `number_text_values` | `t:time = [0, 60]`, `v:number_text = ["9007199254740993", "0.1"]` | `series`: `{}: 9007199254740992@0, 0.1@60` |
| `last_row_null` | `t:time = [0, 0]`, `k:text = ["x", "x"]`, `v:number = [5, null]` | `wide`: `t` = `[0]`, `v` with `{k: "x"}` = `[null]`. `series`: `{k=x}` with no point. |
| `utf16_order` | `t:time = [0, 0]`, `k:text = ["\uff61", "\ud83d\ude00"]` (the JSON escapes of U+FF61 and U+1F600), `v:number = [1, 2]` | `wide`: `t` = `[0]`, then `v` with U+1F600 = `[2]`, then `v` with U+FF61 = `[1]`. `series`: the same order. The byte order of UTF-8 would give the other order. |
| `time_fraction` | `t:time = [1794211200.125]`, `v:number = [1]` | `series`: `{}` with the point `[1794211200125, 1]` |
| `two_value_columns` | `t:time`, `host:text`, `a:number`, `b:number`, one row | `code`: `bad_frame` (T4) |
| `bool_value` | `t:time`, `host:text`, `ok:bool`, one row | `code`: `bad_frame` (T4) |
| `second_time_column` | `t:time`, `t2:time`, `v:number`, one row | `code`: `bad_frame` (T4) |
| `no_time_column` | `host:text`, `v:number`, one row | `code`: `bad_frame` (T2) |
| `text_only` | `t:time`, `host:text`, one row | `code`: `bad_frame` (T4). 9.22 keeps such a frame, but an alert needs a value. |
| `duplicate_label_name` | `t:time`, `host:text`, `host:text`, `v:number`, one row | `code`: `bad_frame` (T3) |
| `no_row` | no column, no row | `series`: `[]` (T1) |

The cases of FE-201:

| Case | `cols` | Expected |
|---|---|---|
| `labels_and_value` | `host:text = ["a", "b"]`, `v:number = [1.5, "nan"]` | `{host=a}: 1.5`; `{host=b}: NaN` |
| `time_column_ignored` | `t:time = [0, 0]`, `host:text = ["a", "b"]`, `lag:number_text = ["12", null]` | `{host=a}: 12`; `{host=b}: null` |
| `no_label_column` | `v:number = [7]` | `{}: 7` |
| `two_rows_no_label` | `v:number = [7, 8]` | `code`: `bad_frame` (B6) |
| `duplicate_label_set` | `host:text = ["a", "a"]`, `v:number = [1, 2]` | `code`: `bad_frame` (B6) |
| `null_and_empty_label` | `host:text = [null, ""]`, `v:number = [1, 2]` | `code`: `bad_frame` (B6): both rows have the empty label set |
| `empty_label_dropped` | `host:text = ["a", ""]`, `dc:text = ["x", "y"]`, `v:number = [1, 2]` | `{dc=x, host=a}: 1`; `{dc=y}: 2` |
| `two_number_columns` | `host:text`, `a:number`, `b:number_text`, one row | `code`: `bad_frame` (B3) |
| `bool_column` | `host:text`, `ok:bool`, `v:number`, one row | `code`: `bad_frame` (B3) |
| `kafka_lag_by_group` | `group:text`, `lag:number_text`, `partitions:number`, `uncommitted:number`, one row | `code`: `bad_frame` (B3) |
| `no_row` | no column, no row | `numbers`: `[]` (B1) |

How the tests prove that the two copies agree:

1. Both tests read the same file. Neither test holds its own copy of a case.
2. For each case with `wide`, both copies compare their output with the same value. So two copies that pass the case give the same fields.
3. Each test fails on a member of a case that it does not know, and on a case with no expected member. Thus a case cannot pass in silence.
4. A change of the long-to-wide adds its case to FE-14 or FE-200 first. The copy that does not follow the change then fails its test.

The file `FE-10-reduce.json` holds the vectors of `reduce.calc` (9.19). The Reduce of an alert cannot share it, because the two rules differ for the same input. A `null` cell is a row for `reduce.calc` and no sample for an alert (23.14). The mode `strict` makes NaN from a non-numeric sample, and `min` and `max` compare doubles, not texts. The vectors AL-G of 23.28 test the Reduce of an alert. They are Rust vectors only, because the page has no evaluator of expressions: the dry run runs on the server.

### 23.13 The expression kinds

| `kind` | Members, in canonical order | Input type | Output type | Paragraph |
|---|---|---|---|---|
| `reduce` | `ref`, `kind`, `input`, `function`, `mode` | `series` | `numbers` | 23.14 |
| `math` | `ref`, `kind`, `expression` | `series` or `numbers`, for each `$REF` | `series` or `numbers` (23.15, rule J8) | 23.15 to 23.17 |
| `resample` | `ref`, `kind`, `input`, `window`, `function` | `series` | `series` | 23.18 |
| `threshold` | `ref`, `kind`, `input`, `steps` | `numbers` | `numbers`, with a level for each item | 23.19 |

1. The member `kind` selects the other members (4.2, rule 6). Each member of the row is mandatory. Another member gives `unknown_member`.
2. The values `classic_condition` and `sql` give `not_permitted` at `kind` (21.4). Another value gives `bad_format` (22.2). An expression with such a `kind` gets no other member check.
3. An alert has 0 to 16 expressions (`MAX_ALERT_EXPRESSIONS`). A valid alert has one or more, because the condition is a Threshold (23.20).
4. An expression is a pure function of the refs that it reads. It reads no clock, no state and no configuration, except the budgets of 23.23.

### 23.14 Reduce

| Member | Type | Rule |
|---|---|---|
| `input` | text | An earlier ref of the type `series` (23.2, 23.21) |
| `function` | enum | `last`, `mean`, `min`, `max`, `total` or `count`: the names of `reduce.calc` (4.26). Hune says `total` for the Grafana `sum`. |
| `mode` | enum | `strict` or `drop_non_numeric`. No value has a default. |

Hune reduces each input item to one value:

1. R1. The samples of an item are its points, in time order. A `null` cell of the frame is no sample (23.8, rule 4).
2. R2. A sample is non-numeric when its value is NaN, +Inf or -Inf.
3. R3. With `strict`, one non-numeric sample makes the result NaN, for each of the six functions.
4. R4. With `drop_non_numeric`, Hune removes the non-numeric samples first.
5. R5. With no sample, or no sample left after R4, the result is `null`. The function `count` gives 0.
6. R6. The output item has the label set of the input item. The items keep the order of the input.

| `function` | Result |
|---|---|
| `last` | The value of the last sample in time order |
| `mean` | `total` divided by `count`: one IEEE 754 division |
| `min`, `max` | The lowest or the highest value |
| `total` | The sum of the values in time order, from the first sample, with IEEE 754 additions |
| `count` | The number of samples |

The order of the additions is fixed, so the copies of Hune give the same bits. A sum of finite values can exceed the range of a double and give +Inf. The condition then refuses the value (23.20).

The mode `strict` of Grafana counts a `null` sample as non-numeric. Hune does not, because the long-to-wide makes a `null` for each time with no row. Such a cell is a gap of the data, not a bad value. Grafana also has the mode `replaceNN` and the function `median`: 21.4 gives why the model has neither.

### 23.15 Math: values, operators and the join of labels

A Math expression computes one value from the refs that its text names. 23.16 gives the grammar of the text.

| Value | It holds | It comes from |
|---|---|---|
| scalar | One double | A number of the text, or an operation on two scalars |
| `numbers` | Items with one value | A `$REF` of the type `numbers`, or an operation |
| `series` | Items with points | A `$REF` of the type `series`, or an operation |

The operators, from the lowest precedence to the highest:

| Precedence | Operators | Associativity | Result |
|---|---|---|---|
| 1 | `\|\|` | left | 1 when one operand is true, else 0 |
| 2 | `&&` | left | 1 when both operands are true, else 0 |
| 3 | `==` `!=` | left | 1 or 0 |
| 4 | `<` `<=` `>` `>=` | left | 1 or 0 |
| 5 | `+` `-` | left | The IEEE 754 sum or difference |
| 6 | `*` `/` `%` | left | The IEEE 754 product or quotient. `%` is the remainder of the truncated division (the C function `fmod`): its sign is the sign of the left operand. |
| 7 | unary `-`, unary `!` | prefix | The negation. `!x` is 1 when `x` is 0, else 0. |
| 8 | `**` | right | The function `pow` of IEEE 754 (C99, annex F) |

Examples: `-$A ** 2` is `-($A ** 2)`. `$A ** 3 ** 2` is `$A ** (3 ** 2)`. `$A == 1 < 2` is `$A == (1 < 2)`. `2 * $A % 3` is `(2 * $A) % 3`.

The rules of the values:

1. M1. The arithmetic is IEEE 754 binary64. Each result is the nearest double, and a tie goes to the even double. `1 / 0` gives +Inf and `0 / 0` gives NaN. NaN and the infinities go on to the next operation.
2. M2. A comparison follows IEEE 754. A comparison with NaN gives 0, except `!=`, which gives 1. `-0 == 0` gives 1.
3. M3. A value that is not 0 is true, NaN included. Hune always computes both operands of `&&` and `||`.
4. M4. An operation with a `null` operand gives `null`, except the four `is_` functions (23.17). Hune leaves out of a series each point whose result is `null`.
5. M5. `**` gives the values of `pow`: `1 ** NaN` is 1, `0 ** 0` is 1, and a negative number with a fraction as the power gives NaN.

The rules of the join, for an operation with two operands:

1. J1. A scalar with a scalar gives a scalar.
2. J2. A scalar with a `numbers` or a `series` value applies to each value or each point. The labels and the order of the items do not change.
3. J3. Two operands with items: when one operand has no item, the result has no item.
4. J4. Each operand with two items or more MUST have the same set of label names in all its items. Else the run gives `label_join_ambiguous` at the ref of the Math. The check does not apply when the other operand is one item with the empty label set.
5. J5. Hune takes each item `x` of the left operand, in order. For each `x`, it takes each item `y` of the right operand, in order. The table gives the matches.
6. J6. When no match exists and each operand has exactly one item, the two items make one match with the empty label set. This is the rule of Grafana for one item on each side.
7. J7. The values of a match: `numbers` with `numbers` gives one value. `numbers` with `series` applies the value to each point of the series. `series` with `series` gives one point for each time that both items have, in time order.
8. J8. The result has the type `series` when one operand is a `series`, else `numbers`. Its items come in the order of the matches.
9. J9. A unary operator and a function apply to each value or point. The labels and the order do not change.

| Label sets of `x` and `y` | Match | Label set of the result |
|---|---|---|
| Equal | yes | The set |
| One of them is empty | yes | The other set |
| The same names, with another value | no | |
| `x` holds each label of `y` | yes | The set of `x` |
| `y` holds each label of `x` | yes | The set of `y` |
| Another case | no | |

Grafana says that the join is undefined when the items of one ref have different label names. Hune never guesses, so rule J4 makes this case a run error. Rule J4 does not apply to the one item with no labels, because that item joins each item with no question.

The cost: Hune finds the matches with a map of the label sets. Thus the work of one operation is linear in the items and the points of its operands. A result has at most as many items as its larger operand. A text has 255 operations at most (23.16).

### 23.16 Math: the grammar and its limits

1. The member `expression` is a text of 1 to `MAX_MATH_BYTES` (1,024) bytes. An empty text gives `out_of_range`. A longer text gives `too_large`, and it gets no other check. These two errors have `column` = `null`.
2. The lexer reads the text from the left. It stops at its first fault. Then the parser reads the tokens. The first fault gives one error, with `line` = `null` and the column of the fault.
3. A column counts characters from 1 (4.37). A fault at the end of the text has the column of the last character plus 1.
4. After the parse, each `$REF` MUST name an earlier ref (23.2). Else the save gives `bad_reference` at the column of its `$`. A name gives one error, at its first use.
5. The text MUST name one ref or more. A text with no `$REF` gives `bad_format` at the column 1. Such a text is a constant, and a constant cannot tell the state of a source.

The tokens, in the ABNF of RFC 5234. A blank (U+0020) separates two tokens. A blank is not a token.

```abnf
token     = number / ref / name / operator
number    = int [ frac ] [ exp ]
int       = "0" / ( %x31-39 *DIGIT )
frac      = "." 1*DIGIT
exp       = ( "e" / "E" ) [ "+" / "-" ] 1*DIGIT
ref       = "$" ALPHA 0*15( ALPHA / DIGIT / "_" )   ; the ref grammar of 4.3
name      = ( ALPHA / "_" ) *( ALPHA / DIGIT / "_" )
operator  = "**" / "<=" / ">=" / "==" / "!=" / "&&" / "||"
          / "+" / "-" / "*" / "/" / "%" / "<" / ">" / "!" / "(" / ")"
blank     = %x20
```

1. L1. At each place, the lexer reads the longest token. A two-character operator comes before a one-character operator.
2. L2. After a number, the next character MUST NOT be a digit, a letter, `_`, `.` or `$`. Else the lexer gives `bad_format` at that character. Thus `007`, `5.`, `0x1F`, `1_000` and `1e` are faults.
3. L3. A number gives the nearest double. A number whose double is not finite gives `out_of_range` at its first character. `1e-400` gives 0.
4. L4. After `$`, the lexer reads the longest run of `[A-Za-z0-9_]`. The run MUST match the ref grammar of 4.3. Else the lexer gives `bad_format` at the `$`. Thus `${A}`, `$1A` and a name of 17 characters are faults.
5. L5. A name MUST be one of the nine functions of 23.17, in lower case. Else the lexer gives `bad_format` at its first character. Thus `inf`, `nan`, `null` and `Abs` are faults.
6. L6. Another character gives `bad_format` at its column. Examples are a tab, `=`, `&`, `|`, `,`, `{`, a `.` before a digit and a character outside ASCII.
7. L7. The token number 257 gives `too_large` at its column (`MAX_MATH_TOKENS` = 256).

The syntax, in ABNF on the tokens:

```abnf
math      = or-expr
or-expr   = and-expr *( "||" and-expr )
and-expr  = eq-expr *( "&&" eq-expr )
eq-expr   = rel-expr *( ( "==" / "!=" ) rel-expr )
rel-expr  = add-expr *( ( "<" / "<=" / ">" / ">=" ) add-expr )
add-expr  = mul-expr *( ( "+" / "-" ) mul-expr )
mul-expr  = unary *( ( "*" / "/" / "%" ) unary )
unary     = ( "-" / "!" ) unary / power
power     = primary [ "**" unary ]
primary   = number / ref / call / "(" or-expr ")"
call      = function "(" or-expr ")"
function  = "abs" / "ceil" / "floor" / "round" / "log"
          / "is_nan" / "is_inf" / "is_null" / "is_number"
```

1. P1. A token that the grammar does not permit at its place gives `bad_format` at its column. The end of the text, where the grammar needs a token, gives `bad_format` at the column after the text.
2. P2. Each `(` adds 1 to the depth, for a group and for a call. The `(` that makes the depth 33 gives `too_deep` at its column (`MAX_MATH_DEPTH` = 32).
3. P3. The unary operators and `**` nest with no `(`. The limit of 256 tokens bounds them.

### 23.17 Math: the functions

Each function takes one argument. It applies to each value or each point, and keeps the labels and the order (rule J9).

| Function | Value for a finite `x` | `null` | NaN | +Inf | -Inf |
|---|---|---|---|---|---|
| `abs(x)` | The absolute value | `null` | NaN | +Inf | +Inf |
| `ceil(x)` | The lowest integer that is not below `x` | `null` | NaN | +Inf | -Inf |
| `floor(x)` | The highest integer that is not above `x` | `null` | NaN | +Inf | -Inf |
| `round(x)` | The nearest integer. A half goes away from zero: `round(2.5)` is 3, and `round(-2.5)` is -3. | `null` | NaN | +Inf | -Inf |
| `log(x)` | The natural logarithm. `log(0)` is -Inf. A negative `x` gives NaN. | `null` | NaN | +Inf | NaN |
| `is_nan(x)` | 0 | 0 | 1 | 0 | 0 |
| `is_inf(x)` | 0 | 0 | 0 | 1 | 1 |
| `is_null(x)` | 0 | 1 | 0 | 0 | 0 |
| `is_number(x)` | 1 | 0 | 0 | 0 | 0 |

1. A series has no `null` point, so `is_null` gives 0 for each point of a series.
2. `round` computes the exact result: `round(0.49999999999999994)` gives 0. The sum `x + 0.5` followed by `floor` gives 1, so it is not this rule.
3. The JavaScript `Math.round` rounds a half up, so it is not this rule either. The server is the only evaluator: the builder shows the values of the dry run (30a.14).

### 23.18 Resample

| Member | Type | Rule |
|---|---|---|
| `input` | text | An earlier ref of the type `series` |
| `window` | text | A duration of 4.4 from `1s` to `1d`. A text outside the grammar gives `bad_format`, and a duration outside the range gives `out_of_range`. |
| `function` | enum | A function of Reduce (23.14) |

1. S1. Let `w` be the window in milliseconds. The window `k` holds the times from `k × w` to `(k + 1) × w`, the first included and the second excluded. `k` is an integer counted from the Unix epoch in UTC. It can be negative.
2. S2. Hune finds the window of a point from its time in whole milliseconds: `k = floor(floor(time) / w)`. A time with a fraction of a millisecond thus goes to one window only.
3. S3. Each window that holds a sample gives one point. Its time is the start of the window, `k × w`. Its value is the function of 23.14 on the samples of the window, with the mode `strict`.
4. S4. A window with no sample gives no point. Hune never fills a value.
5. S5. The output item has the label set of the input item. Its points come in time order. The items keep the order of the input.
6. S6. The points of an item are in time order, so the work is linear in the points.

The windows start at multiples of `w`, as the buckets of `$__timeInterval` (7.10). Thus two runs with other ranges give the same windows. Grafana can fill an empty window (`pad`, `backfilling`, `fillna`): 21.4 gives why Hune does not.

Example: `window` = `1m` and `function` = `mean`. The item `{host=a}: 1@0, 3@30, 5@60, 7@200` gives `{host=a}: 2@0, 5@60, 7@180`. The window that starts at 120 holds no sample, so it gives no point.

### 23.19 Threshold and its levels

| Member | Type | Rule |
|---|---|---|
| `input` | text | An earlier ref of the type `numbers` |
| `steps` | array of objects | 1 to 4 levels (`MAX_ALERT_LEVELS`), from the lowest severity to the highest |

An item of `steps` is a LEVEL. A level has the members `severity`, `is` and `values`, in this order:

| Member | Type | Rule |
|---|---|---|
| `severity` | enum | `info`, `warning` or `critical`: the severities of Hune, from the lowest to the highest |
| `is` | enum | `above`, `below`, `within` or `outside` |
| `values` | array of numbers | 1 number for `above` and `below`. 2 numbers for `within` and `outside`, the first lower than the second. |

The breach of a level, for an input value `v` that is finite:

| `is` | `values` | The item breaches the level when |
|---|---|---|
| `above` | `[x]` | `v > x` |
| `below` | `[x]` | `v < x` |
| `within` | `[x0, x1]` | `x0 < v < x1` |
| `outside` | `[x0, x1]` | `v < x0` or `v > x1` |

The member checks give these errors. In the pointers, `.../` is the pointer of the Threshold, for example `/expressions/2/`.

1. A `steps` array with no item or with more than 4 items gives `out_of_range` at `.../steps`. Its levels then get no other check.
2. `values` with the wrong number of items gives `out_of_range` at `.../steps/<k>/values`. An item that is not a number gives `wrong_type` at `.../steps/<k>/values/<n>`.
3. For `within` and `outside`, a second value that is not above the first gives `out_of_range` at `.../steps/<k>/values/1`.

The rules across the levels (23.22, rule X5) read only the levels that passed the member checks. The level under a level is the nearest earlier level that passed. For each level `k` after the first:

1. C1. A severity occurs in one level only. A severity of an earlier level gives `not_unique` at `.../steps/<k>/severity`.
2. C2. The severity of level `k` is higher than the severity of the level under it. Else the save gives `not_ordered` at `.../steps/<k>/severity`. C2 does not apply when C1 applies.
3. C3. All the levels have the `is` of the first level. Else the save gives `mixed_direction` at `.../steps/<k>/is`.
4. C4. Each level is stricter than the level under it. The table gives the exact inequalities. Else the save gives `not_stricter` at `.../steps/<k>/values`. C4 applies only when the two levels have the same `is`.

| `is` | Level `k` is stricter than level `j`, the level under it, when |
|---|---|
| `above` | `x(k) > x(j)` |
| `below` | `x(k) < x(j)` |
| `within` | `x0(j) <= x0(k)` and `x1(k) <= x1(j)`, and the two value lists differ |
| `outside` | `x0(k) <= x0(j)` and `x1(j) <= x1(k)`, and the two value lists differ |

With C4, the breach set of a level is inside the breach set of the level under it. Thus an item that breaches a level breaches each lower level. A level that is not stricter would make the level under it useless, and the save says so.

Three severities exist, so a valid Threshold has 3 levels at most. A Threshold with 4 levels always repeats a severity, so its save gives `not_unique` (C1). The cap of 4 (`MAX_ALERT_LEVELS`) is a parse limit. The builder does not let a person add a fourth level (30a.21).

| Level under | Level above it | Result |
|---|---|---|
| `warning` `above` `[20]` | `critical` `above` `[50]` | valid |
| `warning` `above` `[20]` | `critical` `above` `[20]` | `not_stricter` |
| `info` `below` `[10]` | `warning` `below` `[5]` | valid |
| `warning` `within` `[0, 100]` | `critical` `within` `[40, 60]` | valid |
| `warning` `within` `[0, 100]` | `critical` `within` `[0, 60]` | valid: one bound is equal |
| `warning` `within` `[0, 100]` | `critical` `within` `[0, 100]` | `not_stricter`: the value lists are equal |
| `warning` `within` `[0, 100]` | `critical` `within` `[-10, 60]` | `not_stricter` |
| `warning` `outside` `[10, 90]` | `critical` `outside` `[0, 100]` | valid |
| `warning` `outside` `[10, 90]` | `critical` `outside` `[20, 80]` | `not_stricter` |
| `critical` `above` `[5]` | `warning` `above` `[20]` | `not_ordered` |
| `warning` `above` `[5]` | `warning` `above` `[20]` | `not_unique` |
| `warning` `above` `[5]` | `critical` `below` `[1]` | `mixed_direction` |

The output of the Threshold: for each item, the value 1 when the item breaches the first level, else 0. An item in breach has the severity of the highest level that it breaches. The Threshold is always the condition, so 23.20 gives its run rules. The dry run shows the value 1 or 0 (30.12), and the run reads the input value (23.20 rule 3).

### 23.20 The condition

1. The member `condition` is a ref (grammar of 4.3, else `bad_format`). It names a ref of the alert (else `bad_reference`). That ref is a Threshold (else `not_threshold`).
2. An alert has one Threshold. A second Threshold gives `not_permitted` at its `kind`. Thus the condition is the one source of the level.
3. The condition has one item for each item of the input of the Threshold, in the same order. The value of the item is the input value. It is the "value of the series" that the run stores, that the chart draws and that a message gives (24.9). By rule X7 of 23.22, the condition is the last expression, so no expression reads its output 1 or 0.
4. For each item, the run checks the series key (24.6) and the value, in the order of 24.6 rule 6. The value MUST be a finite number: `null`, NaN, +Inf and -Inf give `not_finite`. The first fault stops the run with its code at the ref of the condition.
5. Each item then has its key, its value, its breach (1 or 0) and its level. Section 25 reads them.
6. A condition with no item gives no fault. 24.5 gives the class of such a run.

### 23.21 Static types

| Ref | Type |
|---|---|
| A query with `format` = `time_series` | `series` |
| A query with `format` = `table` | `numbers` |
| Reduce | `numbers` |
| Resample | `series` |
| Math | `series` when one of its `$REF` has the type `series`. Else `numbers`. |
| Threshold | `numbers` |

1. The save computes the type of each ref in ref order.
2. A ref has no known type when the save cannot compute it. Examples are a query with a bad `format`, an expression with a refused `kind`, and a Math whose text fails or names an unknown ref. A Math with one `$REF` of the type `series` has the type `series`, whatever its other refs.
3. A check against a ref with no known type gives no error. Thus one fault gives one error.
4. The input of a Reduce and of a Resample is a `series`. The input of a Threshold is a `numbers`. Another type gives `wrong_type` at `input`.
5. A Math reads refs of each type.
6. Hune never changes a type. A Reduce of a `numbers` value is a save error, not an expression that does nothing. Such an expression would hide a fault of the author.
7. The `format` of a query gives its type. The member `instant` does not change it.
8. The message of `wrong_type` at `input` names the ref, what the ref is, and its type. It also says which item gives the type that the input needs. The code and the pointer do not change.

Example. The query `B` has `format` = `table`, so its type is `numbers`. A Reduce with `"input": "B"` gives `wrong_type` at `/expressions/0/input`. The message is `input must name a ref of the type series; ref "B" is a table query, which gives numbers. A time series query gives series.` To fix it, give `"input": "B"` to the Threshold and remove the Reduce. Or change the `format` of `B` to `time_series`, and keep the Reduce.

### 23.22 The checks at save

22.4 gives the place of these checks in the checks of an alert. They follow the steps 5 and 6 of 4.36. In the pointers, `/queries/<i>/` and `/expressions/<i>/` name the item.

The member checks (step 5 of 4.36) walk the queries, then the expressions, then `condition`. They take each item in array order and each member in table order:

| Rule | Check | Code | Pointer |
|---|---|---|---|
| M1 | `queries` has 1 to 8 items (`MAX_ALERT_QUERIES`) | `out_of_range` | `/queries` |
| M2 | A query is an object with the members of 23.3 | `wrong_type`, `missing_member`, `unknown_member`, `duplicate_member` | The query or the member |
| M3 | The refusals of 23.4 | `not_permitted`, `unknown_member`, `wrong_type` | The member |
| M4 | `ref`, `source`, `time_from`, `time_shift` and `min_interval` match their grammar, and `format` is `table` or `time_series` | `bad_format` | The member |
| M5 | `min_interval` is from `1ms` to `1d`; `max_data_points` is from 1 to 10,000 | `out_of_range` | The member |
| M6 | `instant` is a boolean, and `max_data_points` is an integer | `wrong_type` | The member |
| M7 | The rules of 4.16 on `sql` | The codes of 4.16; `too_large` for the size | `sql` or the line |
| M8 | `expressions` has 0 to 16 items (`MAX_ALERT_EXPRESSIONS`) | `out_of_range` | `/expressions` |
| M9 | An expression is an object with a `kind` of 23.13 | `wrong_type`, `missing_member`, `not_permitted`, `bad_format` | The item or `kind` |
| M10 | The members of the kind (23.13) | `missing_member`, `unknown_member`, `duplicate_member` | The member |
| M11 | `input` is a text | `wrong_type` | `input` |
| M12 | `function` and `mode` are in their lists (23.14), and `window` has the grammar and the range of 23.18 | `bad_format`; `out_of_range` for the range of `window` | The member |
| M13 | The Math text (23.16) | `out_of_range`, `too_large`, `too_deep`, `bad_format`, with `column` | `expression` |
| M14 | The levels in `steps` and their members (23.19). `severity` and `is` are in their lists. | `out_of_range`, `wrong_type`, `missing_member`, `unknown_member`, `bad_format` | `steps`, the level or its member |
| M15 | `condition` matches the ref grammar | `bad_format` | `/condition` |

The rules across members (step 6 of 4.36) come in this order. Each rule walks the items in ref order:

| Rule | Check | Code | Pointer |
|---|---|---|---|
| X1 | The refs are unique (23.2) | `not_unique` | The `ref` of the second item |
| X2 | Each `input` and each `$REF` of a Math text that passed M13 names an earlier ref | `bad_reference` | `input`, or `expression` with the column of the `$` |
| X3 | The static types (23.21) | `wrong_type` | `input` |
| X4 | One Threshold (23.20) | `not_permitted` | The `kind` of each Threshold after the first |
| X5 | The rules C1 to C4 of the levels (23.19) | `not_unique`, `not_ordered`, `mixed_direction`, `not_stricter` | The member of the level |
| X6 | `condition` names a ref, and that ref is the Threshold | `bad_reference`, `not_threshold` | `/condition` |
| X7 | Each ref, except the condition, is read by a later expression (23.2) | `not_used` | The `ref` of the item |

The checks of class C (22.5) read the configuration. They walk the queries in array order:

| Rule | Check | Code | Pointer |
|---|---|---|---|
| K1 | The configuration declares the source | `bad_reference` | `source` |
| K2 | The checks of the kind of the source, with the profile of 23.4 | The codes of 7.18, 7.26, 7.36, 7.47, 7.59, 7.66 and 7.89 | The SQL line |
| K3 | `instant` = `true` only on a `prometheus` source | `not_permitted` | `instant` |

1. The rules X1 to X7 read only the parts that passed the member checks (4.36, step 6).
2. For X7, an expression reads its `input` when it is a text. It also reads each `$` name of its `expression` text, found by a scan with the rule L4. This holds whatever its `kind` and whatever the result of M13. Thus one fault gives one error, and no extra `not_used`.
3. X7 skips an item that X1 refused.
4. The list of errors holds `MAX_ERRORS` items at most. When it is full, its last item is `too_many_errors` (4.36, step 7).

### 23.23 Parse limits and run budgets

The parse limits are constants of `hune-core`, as the limits of 4.35. They decide if an alert is valid, so a valid alert is valid on each instance and in each store.

| Constant | Value | Applies to | Reason |
|---|---|---|---|
| `MAX_ALERT_QUERIES` | 8 | The items of `queries` | It equals `MAX_QUERIES_PER_PANEL` (4.35). |
| `MAX_ALERT_EXPRESSIONS` | 16 | The items of `expressions` | Two expressions for each query |
| `MAX_MATH_BYTES` | 1,024 | One Math text | One line that a person can read |
| `MAX_MATH_TOKENS` | 256 | The tokens of one Math text | It bounds the operations and the unary nest (P3). |
| `MAX_MATH_DEPTH` | 32 | The depth of `(` in one Math text | It equals `MAX_JSON_DEPTH` (4.35). |
| `MAX_ALERT_LEVELS` | 4 | The levels of the Threshold (the items of `steps`) | A valid Threshold has 3 levels at most (23.19). |
| `MAX_NOTIFY_STEPS` | 4 | The escalation steps of `notify` (22.2) | D171 |
| `MAX_STEP_CHANNELS` | 8 | The channels of one escalation step (22.2) | D171, 25.8 |

Three more limits apply to an alert: `MAX_ALERT_BYTES` of 22.22 for the document, and `MAX_SQL_BYTES` and `MAX_ERRORS` of 4.35.

A breach of a count limit gives `out_of_range` at the array. A breach of a size limit gives `too_large`, and a breach of a depth limit gives `too_deep`.

The run budgets are keys of the block `alerting`, because the right value depends on the machine. They do not decide if an alert is valid. 29.4 gives their ranges.

1. B1. `alerting.max_series` bounds the items of one ref. Before Hune builds a ref, it counts the items of the ref. A count above the key gives `too_many_series` at this ref. The condition is a ref, so the key bounds it too.
2. B2. The count of B1 is the label sets of T5 for a `time_series` query, and the rows of B4 for a `table` query. It is the matches of J5 for a Math. A Reduce, a Resample and a Threshold have the count of their input.
3. B3. `alerting.max_cells` bounds the cells that one run holds. A ref holds 1 cell for each item, and 1 more cell for each point of a series. This is the one definition of a cell (29.4). The run keeps each ref until its end.
4. B4. Before Hune builds a ref, it adds the cells of this ref to the cells of the refs that the run made before it. A sum above the key gives `too_many_cells` at this ref.
5. B5. For a `time_series` query, the cells of the check of B4 are `L × T + L` (23.9, T5): the size of the wide form of 9.22. After the build, the ref holds at most this count of cells, because a `null` cell gives no point.
6. B6. A frame is not a ref. The caps of the source bound it (8.3).
7. B7. Hune never cuts the data to fit a budget. The dry run has the same budgets (24.11).
8. B8. A Math also counts each value that it holds while it works. Before it builds a value, it adds the cells of that value to the cells of the refs and of the values that it holds. It gives back the cells of the operands after each operation. A sum above `alerting.max_cells` gives `too_many_cells` at the Math. The fault can thus come before a `label_join_ambiguous` of a later operation of the same text.

The work of each step of 23.1 is linear in the cells that it reads, except the sort of the long-to-wide (9.22, rule 3). `alerting.max_evaluation_time` bounds the time of the whole run (24.3).

### 23.24 What the model does not have

21.4 gives the differences from Grafana with their reasons. The model also does not have these items:

| Item | Reason |
|---|---|
| The Threshold operators `eq`, `ne`, `gte`, `lte` and the ranges with their bounds | The bounds are strict. A Math comparison covers the other cases. |
| A second Threshold | The level needs one source (23.20). |
| Labels and annotations | The messages have fixed lines and one optional text of the author (28.3). |
| A template with logic, a loop or a function | A template has the variables `{{name}}` only. Logic in a channel text needs a harder check at save, a bound of the run time and a larger test surface (28.3). |
| Transformations (4.25) | Math, Reduce and Resample cover the needs of an alert. |
| `hide` in a query | A query that does not run feeds nothing (23.4). |
| `lookup` | No measured need. A Math join covers the case. |
| Dashboard variables | An alert has no viewer to choose a value (23.4). |

### 23.25 The validation codes of an alert

Each error has the form of 22.6. This is the one table of the validation codes of an alert, with the step of 22.4 that gives each code.

| Code | Where | Cause | Step of 22.4 |
|---|---|---|---|
| `encoding` | The bytes | The bytes are not UTF-8, or they start with a byte order mark. | 2 |
| `too_large` | The document, `sql`, `expression` | A size above its limit: `MAX_ALERT_BYTES` for the bytes or the canonical bytes (22.22), `MAX_SQL_BYTES`, `MAX_MATH_BYTES`, `MAX_MATH_TOKENS` | 2, 5, 9 |
| `syntax` | The JSON | A JSON syntax error | 3 |
| `too_deep` | The JSON, `expression` | A depth above `MAX_JSON_DEPTH`, or a Math text deeper than `MAX_MATH_DEPTH` | 3, 5 |
| `duplicate_member` | Each object | A member name occurs two times in one object. | 3 |
| `format_version` | `/format_version` | The format version is absent or is not 1 or 2. A number above 2 gives the message `not loadable: format N` (22.8). | 4 |
| `unknown_member` | Each object | The table of the object does not list the member (22.2, 23.3, 23.13, 23.19), for example `severity` or `hide`. | 5 |
| `missing_member` | Each object | A mandatory member is absent. | 5 |
| `wrong_type` | Each member; `input` | The JSON type is not the type of the table, or the input of an expression has the wrong static type (23.21). | 5, 6 |
| `out_of_range` | Each member | A number, a duration, a length or a count is outside its range. A Math number whose double is not finite. An `after` of 22.2 out of order, and `every` below `alerting.min_interval`. | 5, 6, 8 |
| `bad_format` | Texts with a grammar; enums; `expression`; the SQL lines; `message`; `series_line` | A text does not match its grammar: the uid, a ref, a source id, a channel name, `to`, a duration, a time text, a unit (22.2), a Math text, or a fault of the text of a query (7.18). An enum value that is not in its list (4.42 item 9). A format that does not fit its items (22.8 rule 4). A variable `{{name}}` of a template that the list of 28.3 does not hold, or a `{{` with no `}}`. | 5, 6, 7 |
| `not_unique` | `ref`; a level; a channel; a destination | A ref twice (23.2), a severity twice (23.19, C1), a text item or a destination two times in `notify` (22.2) | 6 |
| `bad_reference` | `input`, `expression`, `condition`, `source`, a channel, a SQL line, the folder | A name that names no earlier ref, no ref, no source or no channel of the configuration, or a folder that is gone (22.5). Also item 12 of 7.18. | 6, 7, 8 |
| `not_permitted` | A query; `kind`; `/uid`; a destination | A value that is valid alone but not in an alert: a refused member or value of 23.4, a refused kind (23.13), a second Threshold (23.20), the item PR7 of 7.59. The uid `validate`, `dry-run` or `run-query` at a create (30.3). A destination in a block that is not a bot or that has a lock (22.5). | 5, 6, 7, 8; after 9 for the uid |
| `uid_mismatch` | `/uid` | The `uid` differs from the location (22.2). | 5 |
| `too_many_errors` | The last item | The list stopped at `MAX_ERRORS`. | 5 to 8 |
| `not_used` | `ref` of a query or an expression | A ref that is not the condition and that no later expression reads (23.2) | 6 |
| `not_threshold` | `/condition` | The condition names a ref that is not a Threshold (23.20). | 6 |
| `not_ordered` | The `severity` of a level | A level with a severity that is not above the severity of the level under it (23.19, C2) | 6 |
| `mixed_direction` | The `is` of a level | A level with an operator other than the operator of the first level (23.19, C3) | 6 |
| `not_stricter` | The `values` of a level | A level that is not stricter than the level under it (23.19, C4) | 6 |

### 23.26 The run codes of the expressions

This table gives the cause and the ref of each run code that the frames, the expressions and the condition give. 24.12 gives the other run codes and the reason text of each code.

| Code | Ref | Cause |
|---|---|---|
| `bad_frame` | A query | The frame of the query breaks a rule of 23.9 or 23.10. |
| `label_join_ambiguous` | A Math | An operand of a join has items with different label names (23.15, J4). |
| `too_many_series` | A query or an expression | The ref has more items than `alerting.max_series` (23.23, B1). For the condition, also a decided run that would pass the bound of 25.2 rule 9 (24.5 rule 7). |
| `too_many_cells` | A query or an expression | The run holds more cells than `alerting.max_cells` (23.23, B4). |
| `not_finite` | The condition | A value of the condition is `null`, NaN, +Inf or -Inf (23.20). |
| `bad_series_key` | The condition | A series key holds a character that 24.6 rule 4 refuses. |
| `series_key_too_long` | The condition | A series key has more than 512 bytes (24.6 rule 3). |
| `duplicate_series` | The condition | Two items of the condition have one series key (24.6 rule 5). |

The range of 23.5 can also give the query code `invalid_time_range` (24.12).

### 23.27 Conformance vectors: the document validator (AL-V)

Each vector changes the base alert and gives the expected errors in the order of the result, or "valid". The base alert is the alert of 22.23, the fixture `tests/fixtures/alerts/api-errors.alert.json`. The configuration declares the sources `logs` (kind `clickhouse`) and `metrics` (kind `prometheus`), and the channels `ops-telegram` and `portal-oncall`.

The configuration also declares four blocks for the vectors of destinations. They are the bot `chat-bot` (type `telegram`) and the bot `team-discord` (type `discord`). The others are the channel `locked-bot` (type `discord` with `channel_id`) and the channel `billing-webhook` (type `webhook`). `alerting.min_interval` is `30s`, and the location is `api-errors`.

In the column "Change", `P = v` sets the member at the pointer `P` to `v`, `add P = v` adds it, and `remove P` removes it. A level is written `severity is values`.

| Id | Change | Expected result |
|---|---|---|
| AL-V01 | None | valid |
| AL-V02 | `/format_version = 3` | `format_version` at `/format_version` |
| AL-V03 | `add /severity = "critical"` | `unknown_member` at `/severity` |
| AL-V04 | `remove /if_error` | `missing_member` at `/if_error` |
| AL-V05 | `/if_no_data = "nodata"` | `bad_format` at `/if_no_data` |
| AL-V06 | `add /queries/0/hide = true` | `not_permitted` at `/queries/0/hide` |
| AL-V07 | `add /queries/0/lookup = {}` | `not_permitted` at `/queries/0/lookup` |
| AL-V08 | `add /queries/0/extra_queries = []` | `unknown_member` at `/queries/0/extra_queries` |
| AL-V09 | `remove /queries/1/ref` | `missing_member` at `/queries/1/ref`; `bad_reference` at `/expressions/1/expression`, column 7 |
| AL-V10 | `/queries/0/format = "logs"` | `not_permitted` at `/queries/0/format` |
| AL-V11 | `/queries/0/format = "table"` | `wrong_type` at `/expressions/0/input` |
| AL-V12 | `/queries/0/max_data_points = null` | `wrong_type` at `/queries/0/max_data_points` |
| AL-V13 | `/queries/0/max_data_points = 10001` | `out_of_range` at `/queries/0/max_data_points` |
| AL-V14 | `/queries/0/min_interval = "2d"` | `out_of_range` at `/queries/0/min_interval` |
| AL-V15 | `/queries/0/time_from = "now"` | `bad_format` at `/queries/0/time_from` |
| AL-V16 | `add /queries/0/time_shift = "1d"` | valid |
| AL-V17 | `add /queries/0/time_shift = "-1d"` | `bad_format` at `/queries/0/time_shift` |
| AL-V18 | `/queries/0/sql/2 = "WHERE $__timeFilter(ts) AND service = '$service'"` | `not_permitted` at `/queries/0/sql/2` (23.4, A2) |
| AL-V19 | `/queries/0/sql/2 = "WHERE $__timeFilter(ts) AND service = {service:String}"` | `bad_reference` at `/queries/0/sql/2` (23.4, A1) |
| AL-V20 | `/queries/0/sql/2 = "WHERE ts > now() - $__range_s"` | `bad_format` at `/queries/0/sql/2` (item 3 of 7.18) |
| AL-V21 | `add /queries/0/instant = true` | `not_permitted` at `/queries/0/instant` (K3) |
| AL-V22 | `/queries/0/source = "nope"` | `bad_reference` at `/queries/0/source` (K1) |
| AL-V23 | `/queries/1/sql/0 = "min(up{job=\"$job\"})"` | `not_permitted` at `/queries/1/sql/0` (23.4, A2) |
| AL-V24 | `/expressions/0/ref = "B"` | `not_unique` at `/expressions/0/ref`; `bad_reference` at `/expressions/1/expression`, column 1 |
| AL-V25 | `/expressions/0/input = "D"` | `bad_reference` at `/expressions/0/input`; `not_used` at `/queries/0/ref` |
| AL-V26 | `/expressions/0/function = "sum"` | `bad_format` at `/expressions/0/function` |
| AL-V27 | `/expressions/0/mode = "replace_non_numeric"` | `bad_format` at `/expressions/0/mode` |
| AL-V28 | `add /expressions/0/replace_with = 0` | `unknown_member` at `/expressions/0/replace_with` |
| AL-V29 | `/expressions/0/kind = "classic_condition"` | `not_permitted` at `/expressions/0/kind` |
| AL-V30 | `/expressions/0/kind = "hysteresis"` | `bad_format` at `/expressions/0/kind` |
| AL-V31 | `/expressions/1/expression = "$C * ($B == 1"` | `bad_format` at `/expressions/1/expression`, column 14 |
| AL-V32 | `/expressions/1/expression = "$C * ($B == 0x1)"` | `bad_format` at `/expressions/1/expression`, column 14 |
| AL-V33 | `/expressions/1/expression = "$C * ($E == 1)"` | `bad_reference` at `/expressions/1/expression`, column 7; `not_used` at `/queries/1/ref` |
| AL-V34 | `/expressions/1/expression` = `$C * ($B == 1)` and 1,011 blanks (1,025 bytes) | `too_large` at `/expressions/1/expression`, column `null` |
| AL-V35 | `/expressions/1/expression` = `$C * ($B == 1)` and 125 times ` + 0` (257 tokens) | `too_large` at `/expressions/1/expression`, column 514 |
| AL-V36 | `/expressions/1/expression` = 32 times `(`, `$C * ($B == 1)`, 32 times `)` | `too_deep` at `/expressions/1/expression`, column 38 |
| AL-V37 | `/expressions/0 = {"ref": "C", "kind": "resample", "input": "A", "window": "500ms", "function": "mean"}` | `out_of_range` at `/expressions/0/window`; `wrong_type` at `/expressions/2/input` |
| AL-V38 | `/expressions/2/steps` = `critical above [5]`, `warning above [20]` | `not_ordered` at `/expressions/2/steps/1/severity` |
| AL-V39 | `/expressions/2/steps` = `warning above [5]`, `warning above [20]` | `not_unique` at `/expressions/2/steps/1/severity` |
| AL-V40 | `/expressions/2/steps` = `warning above [5]`, `critical below [1]` | `mixed_direction` at `/expressions/2/steps/1/is` |
| AL-V41 | `/expressions/2/steps` = `warning above [20]`, `critical above [20]` | `not_stricter` at `/expressions/2/steps/1/values` |
| AL-V42 | `/expressions/2/steps` = `warning outside [10, 90]`, `critical outside [0, 100]` | valid |
| AL-V43 | `/expressions/2/steps` = `warning within [100, 0]` | `out_of_range` at `/expressions/2/steps/0/values/1` |
| AL-V44 | `/expressions/2/steps` = `warning above [5, 6]` | `out_of_range` at `/expressions/2/steps/0/values` |
| AL-V45 | `/expressions/2/steps/0/values/0 = "5"` | `wrong_type` at `/expressions/2/steps/0/values/0` |
| AL-V46 | `/expressions/2/steps` = `info above [1]`, `warning above [2]`, `critical above [3]`, `critical above [4]`, `critical above [5]` | `out_of_range` at `/expressions/2/steps`. The steps get no other check. |
| AL-V47 | `add /expressions/3 = {"ref": "F", "kind": "threshold", "input": "D", "steps": [warning above [5]]}` | `not_permitted` at `/expressions/3/kind`; `not_used` at `/expressions/3/ref` |
| AL-V48 | `/condition = "D"` | `not_threshold` at `/condition`; `not_used` at `/expressions/2/ref` |
| AL-V49 | `/condition = "Z"` | `bad_reference` at `/condition`; `not_used` at `/expressions/2/ref` |
| AL-V50 | `add /queries/2` = the query `B` with `"ref": "G"` | `not_used` at `/queries/2/ref` |
| AL-V51 | `/notify/0/after = "5m"` | `out_of_range` at `/notify/0/after` |
| AL-V52 | `/notify/1/channels = ["ops-telegram"]` | `not_unique` at `/notify/1/channels/0` |
| AL-V53 | `/notify/1/channels = ["ops-pager"]` | `bad_reference` at `/notify/1/channels/0` (class C) |
| AL-V54 | `/every = "20s"` | `out_of_range` at `/every` (class C) |
| AL-V55 | `add /notify/0/url = "https://example.org/hook"` | `unknown_member` at `/notify/0/url` |
| AL-V56 | `/expressions/1/expression` = `$C * ($B == 1)` and 1,010 blanks (1,024 bytes) | valid |
| AL-V57 | `add /notify/0/channels/1 = {"channel": "chat-bot", "to": "311"}`, `format_version` stays 1 | `bad_format` at `/notify/0/channels/1`: a destination needs format 2 (22.8 rule 4) |
| AL-V58 | `/format_version = 2`, each item a text | `bad_format` at `/format_version`: no destination (22.8 rule 4) |
| AL-V59 | `/format_version = 2`, `add /notify/0/channels/1 = {"channel": "chat-bot", "to": "311", "url": "x"}` | `unknown_member` at `/notify/0/channels/1/url` |
| AL-V60 | As AL-V59 with `{"channel": "chat-bot"}` | `missing_member` at `/notify/0/channels/1/to` |
| AL-V61 | As AL-V59 with `"to": "@ops"`, then with `"to": "12a"` | `bad_format` at `/notify/0/channels/1/to`, twice |
| AL-V62 | As AL-V59 with `"channel": "billing-webhook"` and `"to": "311"` | `not_permitted` at `/notify/0/channels/1/channel` (class C): the block is not a bot |
| AL-V63 | As AL-V59 with the channel `locked-bot` that has `channel_id` in the file | `not_permitted` at `/notify/0/channels/1/to` (class C) |
| AL-V64 | As AL-V59, then the same object a second time in the same step or in step 2 | `not_unique` at the second item |
| AL-V65 | As AL-V59 and the text item `"chat-bot"` in the same step | `not_unique` at the second item |
| AL-V66 | As AL-V59 with a `label` of 100 characters, then of 101, then of 0, then `null` | valid; `out_of_range`; `out_of_range`; `wrong_type`, at `/notify/0/channels/1/label` |
| AL-V67 | `add /message = "{{lag}} late"` | `bad_format` at `/message`. The message names `lag`, with `line` 1 and `column` 1 |
| AL-V68 | `add /message = "{{key}}"`, then `add /series_line = "{{title}}x{{"` | `bad_format` at `/message` (the name is for the other member); `bad_format` at `/series_line` (a `{{` that starts no variable). Hune repairs neither. |
| AL-V69 | `add /message` of 500 characters, then of 501; `add /series_line` of 200, then of 201 | valid; `out_of_range` at `/message`; valid; `out_of_range` at `/series_line` |
| AL-V70 | `add /message = ""`, then `null`, then a text with a TAB, then a text with an LF | `out_of_range`; `wrong_type`; `bad_format`; valid. The LF is not permitted in `series_line`. |
| AL-V71 | A text item `"chat-bot"` that names a bot with no lock, then a text item that names a bot with a lock | `not_permitted` at `/notify/0/channels/1` twice. The message names 22.2 rule 3. |
| AL-V72 | The alert of AL-V59 with a valid `to`, saved on a stored alert whose `to` differs | valid. The questions of the decision hold `alert.channel.write` on `chat-bot` (27.7). |
| AL-V73 | `add /message = "{{title}} {{title}} {{title}} {{title}} {{title}} {{title}} {{title}} {{title}}"`, the step 1 names the bot `team-discord` with the destination `{"channel": "team-discord", "to": "311"}` | `out_of_range` at `/message`. The message is `the longest text is 2,556 units, above the limit 2,000 of the channel team-discord (discord)`. 8 times 256, 7 spaces and 501. |
| AL-V74 | The message of AL-V73 with the step 1 that names `ops-telegram` only | valid: 8 times 128, 7 spaces and 501 give 1,532, below 4,096 |
| AL-V75 | A `message` of 5 times `{{title}}`, 4 spaces and a text of 215 characters, then of 216, for `team-discord` | valid with 2,000 units; `out_of_range` at `/message` with 2,001 units |
| AL-V76 | `add /series_line = "{{key}} {{key}} {{key}}"` for `team-discord`, then for `ops-telegram` | `out_of_range` at `/series_line` with `the longest text is 3,074 units, above the limit 2,000 of the channel team-discord (discord)`; valid for `ops-telegram` (3 times 512 and 2 spaces make 1,538) |

### 23.28 Conformance vectors: the expressions (AL-G)

Each vector gives the input refs, the expression and the expected ref or run code. The notation:

- `{host=a}: 4` is an item of a `numbers` ref. `{host=a}: 1@0, 2@60` is an item of a `series` ref, with the value `v` at the time `s` in Unix seconds as `v@s`.
- `;` separates two items. `{}` is the empty label set.
- A frame is written `name:kind = [cells]`, with the times in seconds.
- A number is the shortest decimal text of its double (4.38, rule 9). `NaN`, `+Inf`, `-Inf` and `null` are the other values.
- `run <code> at <ref>` is a run code (23.26). A Threshold result gives the value and the level of each item.

| Id | Inputs | Expression | Expected |
|---|---|---|---|
| AL-G01 | `A`: `{host=a}: 1@0, 2@60, 4@120` | Reduce `last` `strict` | `{host=a}: 4` |
| AL-G02 | `A` as AL-G01 | Reduce `mean` `strict` | `{host=a}: 2.3333333333333335` |
| AL-G03 | `A`: `{host=a}: 1@0, NaN@60, 4@120` | Reduce `total` `strict` | `{host=a}: NaN` |
| AL-G04 | `A` as AL-G03 | Reduce `total` `drop_non_numeric` | `{host=a}: 5` |
| AL-G05 | `A`: `{host=a}: 1@0, +Inf@60` | Reduce `count` `strict` | `{host=a}: NaN` |
| AL-G06 | `A`: `{host=a}: 1@0, NaN@60, +Inf@120` | Reduce `count` `drop_non_numeric` | `{host=a}: 1` |
| AL-G07 | `A`: `{host=a}: NaN@0, -Inf@60` | Reduce `min` `drop_non_numeric` | `{host=a}: null` |
| AL-G08 | `A` as AL-G07 | Reduce `count` `drop_non_numeric` | `{host=a}: 0` |
| AL-G09 | `A` frame: `t:time = [0, 60, 120]`, `host:text = [a, a, a]`, `v:number = [3, 5, null]` | Reduce `last` `strict` | `{host=a}: 5`. The `null` cell is no sample. |
| AL-G10 | `A` frame: `t:time = [0, 0]`, `host:text = [a, b]`, `v:number = [1, null]` | Reduce `mean` `strict` | `{host=a}: 1; {host=b}: null` |
| AL-G11 | `A` frame: `t:time = [0, 60]`, `v:number_text = ["9007199254740993", "1"]` | Reduce `max` `strict` | `{}: 9007199254740992` |
| AL-G12 | `B`: `{host=a}: 1.5; {host=b}: null` | `$B * 2` | `{host=a}: 3; {host=b}: null` |
| AL-G13 | `A`: `{host=a}: 1; {host=b}: 2`. `B`: `{}: 10` | `$A + $B` | `{host=a}: 11; {host=b}: 12` |
| AL-G14 | `A` as AL-G13. `B`: `{host=b}: 20; {host=a}: 10` | `$A + $B` | `{host=a}: 11; {host=b}: 22` |
| AL-G15 | `A` as AL-G13. `B`: `{dc=x, host=a}: 5; {dc=y, host=a}: 7; {dc=x, host=b}: 9` | `$A * $B` | `{dc=x, host=a}: 5; {dc=y, host=a}: 7; {dc=x, host=b}: 18` |
| AL-G16 | `A`: `{host=a}: 2`. `B`: `{dc=x}: 3` | `$A * $B` | `{}: 6` (J6) |
| AL-G17 | `A` as AL-G13. `B`: `{dc=x}: 3` | `$A * $B` | no item |
| AL-G18 | `A`: `{host=a}: 1; {dc=x, host=b}: 2`. `B`: `{host=a}: 3; {host=b}: 4` | `D` = `$A + $B` | `run label_join_ambiguous at D` |
| AL-G19 | `A` as AL-G18. `B`: `{}: 10` | `$A + $B` | `{host=a}: 11; {dc=x, host=b}: 12` (J4, the exception) |
| AL-G20 | `A`: `{host=a}: 1@0, 2@60, 3@120`. `B`: `{host=a}: 10@60, 20@120, 30@180` | `$A + $B` | `{host=a}: 12@60, 23@120` |
| AL-G21 | `A`: `{host=a}: 1@0, 2@60`. `C`: `{host=a}: 10` | `$A * $C` | `{host=a}: 10@0, 20@60` |
| AL-G22 | `A`: `{host=a}: 1@0`. `C`: `{host=a}: null` | `$A + $C` | `{host=a}` with no point (M4) |
| AL-G23 | `B`: `{host=a}: 1; {host=b}: 0; {host=c}: -1` | `$B / 0` | `{host=a}: +Inf; {host=b}: NaN; {host=c}: -Inf` |
| AL-G24 | `B`: `{}: NaN` | `($B == $B) + 2 * ($B != $B) + 4 * !$B` | `{}: 2` |
| AL-G25 | `B`: `{}: null` | `$B && 1` | `{}: null` |
| AL-G26 | `B`: `{host=a}: 2.5; {host=b}: -2.5; {host=c}: 0.49999999999999994` | `round($B)` | `{host=a}: 3; {host=b}: -3; {host=c}: 0` |
| AL-G27 | `B`: `{host=a}: 1; {host=b}: 0; {host=c}: -1` | `log($B)` | `{host=a}: 0; {host=b}: -Inf; {host=c}: NaN` |
| AL-G28 | `B`: `{host=a}: NaN; {host=b}: +Inf; {host=c}: 1; {host=d}: null` | `is_nan($B) + 2 * is_inf($B) + 4 * is_number($B) + 8 * is_null($B)` | `{host=a}: 1; {host=b}: 2; {host=c}: 4; {host=d}: 8` |
| AL-G29 | `B`: `{}: 3` | `-$B ** 2` | `{}: -9` |
| AL-G30 | `B`: `{}: 1` | `$B ** (0 / 0)` | `{}: 1` |
| AL-G31 | `B`: `{host=a}: -7; {host=b}: 7` | `$B % 3` | `{host=a}: -1; {host=b}: 1` |
| AL-G32 | `A`: `{host=a}: 1@0, 3@30, 5@60, 7@200` | Resample `1m` `mean` | `{host=a}: 2@0, 5@60, 7@180` |
| AL-G33 | `A`: `{host=a}: 1@0, NaN@30, 4@60` | Resample `1m` `total` | `{host=a}: NaN@0, 4@60` |
| AL-G34 | `A`: `{host=a}: 1@299.999, 2@300` | Resample `5m` `last` | `{host=a}: 1@0, 2@300` |
| AL-G35 | `D`: `{host=a}: 20; {host=b}: 20.000000000000004; {host=c}: 50; {host=d}: 51` | Threshold `warning above [20]`, `critical above [50]` | `{host=a}: 0; {host=b}: 1 warning; {host=c}: 1 warning; {host=d}: 1 critical` |
| AL-G36 | `D`: `{host=a}: 5; {host=b}: 4` | Threshold `info below [10]`, `warning below [5]` | `{host=a}: 1 info; {host=b}: 1 warning` |
| AL-G37 | `D`: `{host=a}: 0; {host=b}: 40; {host=c}: 50; {host=d}: 60` | Threshold `warning within [0, 100]`, `critical within [40, 60]` | `{host=a}: 0; {host=b}: 1 warning; {host=c}: 1 critical; {host=d}: 1 warning` |
| AL-G38 | `D`: `{host=a}: 10; {host=b}: 9; {host=c}: -1; {host=d}: 100; {host=e}: 100.5` | Threshold `warning outside [10, 90]`, `critical outside [0, 100]` | `{host=a}: 0; {host=b}: 1 warning; {host=c}: 1 critical; {host=d}: 1 warning; {host=e}: 1 critical` |
| AL-G39 | `D`: `{host=a}: 5; {host=b}: NaN` | `E` = Threshold `warning above [20]` | `run not_finite at E` |
| AL-G40 | `D`: `{host=a}: null` | `E` as AL-G39 | `run not_finite at E` |
| AL-G41 | `B` table frame: `a:text = ["x, b=y", "x"]`, `b:text = [null, "y"]`, `v:number = [1, 2]` | `E` = Threshold of `B`, `warning above [0]` | `run duplicate_series at E` |
| AL-G42 | `A` frame (`time_series`): `t:time = [0, 0, 0]`, `host:text = [a, b, c]`, `v:number = [1, 2, 3]`. `alerting.max_series` = 2. | None | `run too_many_series at A` |
| AL-G43 | `A` frame (`time_series`): 200 label sets `host=h001` to `host=h200`, each with the times 0, 60 and 120 and the value 1. `alerting.max_cells` = 1000. | `C` = Reduce of `A` `last` `strict`, then `E` = Threshold of `C` `warning above [0]` | `run too_many_cells at E`: `A` holds 800 cells and `C` 200, so `E` brings the sum to 1,200. |
| AL-G44 | `A` frame (`time_series`): `t:time = [0]`, `host:text = [a]`, `v1:number = [1]`, `v2:number = [2]` | None | `run bad_frame at A` |
| AL-G45 | `A` frame with no column and no row | `C` = Reduce of `A` `mean` `strict`, then `E` = Threshold of `C` | `run no_data at A`: a frame with no row is no data, so `C` and `E` do not run (24.5 rule 4). |
| AL-G46 | `D`: `{k=<511 times x>}: 1`, a key of 513 bytes | `E` = Threshold of `D` `warning above [0]` | `run series_key_too_long at E` |
| AL-G47 | `A` frame (`time_series`): `t:time = [0, 0]`, `host:text = [a, b]`, `v:number = [1, 2]`. `alerting.max_series` = 2. | None | `{host=a}: 1@0; {host=b}: 2@0`: the count equals the key (B1). |
| AL-G48 | `A` frame of AL-G43. `alerting.max_cells` = 1000. | `C` = Reduce of `A` `last` `strict` | 200 items `{host=h001}: 1` to `{host=h200}: 1`: the sum of 1,000 cells equals the key (B4). |

### 23.29 Conformance vectors: the Math parser (AL-Q)

Each vector gives a Math text and its tree, or its error code and column. The tree uses prefix notation: `(+ a b)` for a binary operator, `(neg a)` for the unary `-`, `(! a)` and `(abs a)`. In the tree, a number is its double. The context names the refs `A`, `B` and `C`, in this order, before the Math.

| Id | Text | Expected |
|---|---|---|
| AL-Q01 | `$A` | `$A` |
| AL-Q02 | `$A + 2 * 3` | `(+ $A (* 2 3))` |
| AL-Q03 | `($A + 2) * 3` | `(* (+ $A 2) 3)` |
| AL-Q04 | `-$A ** 2` | `(neg (** $A 2))` |
| AL-Q05 | `$A ** 3 ** 2` | `(** $A (** 3 2))` |
| AL-Q06 | `$A ** -1` | `(** $A (neg 1))` |
| AL-Q07 | `$A - 1 - 2` | `(- (- $A 1) 2)` |
| AL-Q08 | `$A % 2 * 3` | `(* (% $A 2) 3)` |
| AL-Q09 | `$A > 1 && $B < 2 \|\| !$C` | `(\|\| (&& (> $A 1) (< $B 2)) (! $C))` |
| AL-Q10 | `$A == 1 < 2` | `(== $A (< 1 2))` |
| AL-Q11 | `!!$A` | `(! (! $A))` |
| AL-Q12 | `abs($A) + round($B / 2)` | `(+ (abs $A) (round (/ $B 2)))` |
| AL-Q13 | `1.5e3 * $A` | `(* 1500 $A)` |
| AL-Q14 | `.5 * $A` | `bad_format`, column 1 (L6) |
| AL-Q15 | `5. * $A` | `bad_format`, column 2 (L2) |
| AL-Q16 | `007 + $A` | `bad_format`, column 2 (L2) |
| AL-Q17 | `0x1F + $A` | `bad_format`, column 2 (L2) |
| AL-Q18 | `${A} + 1` | `bad_format`, column 1 (L4) |
| AL-Q19 | `$A_very_long_name_x` | `bad_format`, column 1 (L4: a name of 18 characters) |
| AL-Q20 | `$A + inf()` | `bad_format`, column 6 (L5) |
| AL-Q21 | `Abs($A)` | `bad_format`, column 1 (L5) |
| AL-Q22 | `$A = 1` | `bad_format`, column 4 (L6) |
| AL-Q23 | `$A + é` | `bad_format`, column 6 (L6) |
| AL-Q24 | `$A +` | `bad_format`, column 5 (P1: the end of the text) |
| AL-Q25 | `($A + 1` | `bad_format`, column 8 (P1) |
| AL-Q26 | `$A + 1)` | `bad_format`, column 7 (P1) |
| AL-Q27 | `$A $B` | `bad_format`, column 4 (P1) |
| AL-Q28 | `abs $A` | `bad_format`, column 5 (P1: a call needs `(`) |
| AL-Q29 | `abs()` | `bad_format`, column 5 (P1) |
| AL-Q30 | `1 + 1` | `bad_format`, column 1 (rule 5: no `$REF`) |
| AL-Q31 | `$A + 1e400` | `out_of_range`, column 6 (L3) |
| AL-Q32 | 32 times `(`, then `$A`, then 32 times `)` | `$A` (depth 32) |
| AL-Q33 | 33 times `(`, then `$A`, then 33 times `)` | `too_deep`, column 33 (P2) |
| AL-Q34 | `-$A`, then 127 times ` + 1` (256 tokens, 511 characters) | valid: 127 additions on `(neg $A)` |
| AL-Q35 | `--$A`, then 127 times ` + 1` (257 tokens) | `too_large`, column 512 (L7) |
| AL-Q36 | Three blanks | `bad_format`, column 4 (P1: no token) |

## 24. The run of an alert

This section gives one run of one alert. It gives the steps, the clock, the queries, the three classes and the failure options. It also gives the stored values, the run record and the dry run. Section 25 gives the effect of a run on the series and the incidents. Section 26 gives the scheduler (26.11) and the transaction that writes a run (26.12). A bare number such as `8.9` names a paragraph of Parts 1 to 8.

### 24.1 The steps of a run

The leader (26.10) runs an alert when the scheduler (26.11) finds it due. A run has these steps, in this order:

1. Take a slot of `alerting.max_concurrent_evaluations` (24.3). Read `t` from `wall()` and the start of the deadline from `mono()` (24.2).
2. Read the stored version of the alert and its etag from the catalog. The run uses this version from its start to its end.
3. Compute the range and the interval of each query (24.2).
4. Start the queries in ref order (23.2), `MAX_IN_FLIGHT` at a time at most. Apply the admission, the deadlines and the attribution of 24.3 and 24.4.
5. Convert each frame to a ref (23.8 to 23.11). Then look for no data in each frame (24.5).
6. Run the expressions in ref order (23.13), only when no query failed and each query has data.
7. Check the items of the condition and make their series keys (24.6).
8. Give the run its class, its code and its ref (24.5).
9. Give each series and the incident member `run` the result of the run (24.7, 25.2, 25.3). Then apply the rules of the incidents (25.5 to 25.12).
10. Write the result in one transaction (24.10, 26.12). Then free the slot.

Rules:

1. A run never sends a message. It writes rows in the outbox, and the dispatcher sends them (26.13).
2. A run that loses the leadership before its commit writes nothing. The next leader runs the alert again (26.14). So the queries of one run can reach a source two times.
3. A stop of the process (`503 server_stopping`, 8.9) drops the run in the same way. A dropped run has no class and writes no row.
4. Hune never sends a query of a run again by itself. The one exception is the reuse rule of 8.7: a reused idle connection that fails before Hune wrote the request.
5. An edit that the catalog gets during a run applies to the next run. The run writes the etag of the version that it used (24.10). The scheduler then finds the new etag and runs the alert again at once (26.11).

### 24.2 The clock and the range of a run

1. Hune reads the time through the `Clock` of 26.2. `wall()` gives a date in `UtcMillis` (5.2). `mono()` gives a time that never goes back and has no relation to the date.
2. The start time `t` is one read of `wall()` at step 1 of 24.1. It is a whole number of epoch milliseconds. Its value does not change during the run.
3. Each time that a run writes is `t`: `breach_since`, `clear_since`, `joined_at`, `left_at`, `opened_at`, `closed_at`, the time of a stored value and the time of a run log row. The base of each `due_at` that the run computes is `t` too (25.10). The write never reads the clock of PostgreSQL.
4. The run measures its deadline and its duration on `mono()`. A step of the system clock changes the `t` of the next runs. It never changes a deadline or a duration.
5. The range of each query starts from `t`: `to_ms` is `t`, and 23.5 gives `from_ms` from `time_from`, `time_shift` and the round of `/` in UTC. This is an exception to the rule of 7.3 that the server never reads its clock to compute a time range. The exception holds for a run and a dry run only (21.3).
6. The interval of each query follows 7.4, or 7.51 for a source of the kind `prometheus`, with the values of 23.6: `D` is `max_data_points` of the query and `L` is its `min_interval`.
7. Two runs of one version at one `t` give the same ranges, the same intervals and the same query texts. A test with the fake clock of 26.2 depends on this rule.
8. The pods MUST have clocks that agree within a few seconds (26.11). A leader change can move `t` back by the difference of two clocks. Hune does not correct `t`. A time test of 25.2 with a negative difference is below each limit, so no series moves.
9. But a write of a time `t` that is before a stored time fails a time CHECK of 26.3 with `23514` (`23000` on SQLite, 26.1b). These CHECKs are `clear_since >= breach_since`, `left_at >= joined_at`, `closed_at >= opened_at` and `first_attempt_at <= last_attempt_at`. A run then gets the second transaction of 26.12 rule 5, so the `error` incident opens with `internal_error`. A removal, a failed check and a send wait until `wall()` passes the stored time: each tick tries again (26.11 rule 16, 26.13 rule 9). 33.32 holds the open item.

Example. A run starts at `t` = `2026-12-01T12:05:00.000Z` (1796126700000). The query has `time_from` = `"now-5m"`, no `time_shift`, `max_data_points` = 1 and `min_interval` = `null`. Then `to_ms` = 1796126700000, `from_ms` = 1796126400000, `R` = 300,000 ms, `I` = 300,000 ms and `S` = 300 s (7.4).

### 24.3 Admission, concurrency and deadlines

1. SLOTS. The leader runs at most `alerting.max_concurrent_evaluations` runs at one time. 26.11 rule 4 gives how long a run keeps its slot. One alert has at most one run at one time.
2. QUERIES IN FLIGHT. One run has at most `MAX_IN_FLIGHT` queries in flight at one time. The constant is 4 (26.2). So the runs put at most `alerting.max_concurrent_evaluations` times 4 queries on the sources at one time.
3. The reason for 4: eight queries one after the other can need eight deadlines in one run. Eight queries at once can take eight permits of one source and stop the panels of that source.
4. START ORDER. Hune starts the queries in ref order (23.2). A query starts when a place is free and no query of the run has failed (24.5, rule 1).
5. ADMISSION. Each query passes the admission of 8.8, or of 8a.10, 8b.10, 8c.11, 8d.9, 8e.11 or 8f.11 for the other kinds, with one change. Step 1 of 8.8, the permit of the subject, does not exist for a run, because the identity of a run is the service (27.7).
6. Steps 2 and 3 of 8.8 apply as for a panel query: the permit of the source and the reservation of 2 times `max_result_bytes`. The shared wait `queue_wait` and the queue of 256 places apply too. A refusal of the admission is the run code `source_busy` (24.12).
7. The probe of 8.11 takes no permit. A query on a source in the state `unknown` waits for the first probe, within `queue_wait` (8.11, and 8a.12, 8b.12, 8c.13, 8d.11, 8e.13, 8f.13).
8. EFFECTIVE LIMITS. A run asks no question to the PDP (27.7), so no ceiling of 11.24 applies. The effective limits are the keys of the source: `max_result_rows`, `max_result_bytes`, `max_query_size` and `max_execution_time`. So the code `403 ceiling_exceeded` never occurs in a run. A dry run is the exception (24.11).
9. THE RUN DEADLINE. The deadline of the run is its start on `mono()` plus `alerting.max_evaluation_time`. It covers the admission waits, the queries, the frames and the expressions. It does not cover the write of 26.12.
10. THE DEADLINE OF A QUERY. It is the lower of two values: the deadline of 8.9 for the kind of the source, and the run deadline. The deadline of 8.9 is the effective `max_execution_time` plus 5 s after the send (8a.7, 8b.7, 8c.8, 8d.7, 8e.8, 8f.8 for the other kinds).
11. When the deadline of 8.9 comes first, or at a tie, the query fails with `504 query_timeout`, and its run code is `timeout`. When the run deadline comes first, the run code is `evaluation_timeout`.
12. At the run deadline, Hune drops each query in flight as 8.9 says and starts no other step. The run has the class `error`, the code `evaluation_timeout` and no ref. This code wins over each other fault of the run.
13. Hune checks the run deadline before it starts each expression. The budgets `alerting.max_series` and `alerting.max_cells` bound the work of one expression (23.23).
14. A query that Hune drops writes the log line `query.run` with the outcome `cancelled` and the status 499 (14.7). The source stops the query as 8.9 says for each kind.

The constants `MAX_IN_FLIGHT`, `MAX_SERIES_ROWS_FACTOR` and `MAX_SERIES_KEY_BYTES` of sections 24 and 25 have their rows in 26.2.

### 24.4 Attribution of an alert query

Each query of a run carries the identity of the alert in the places of 8.10 and of the same paragraphs of the other kinds. The rules of 8.10 apply, with the changes below.

1. `query_id` is a UUID version 7 for each query, in lower-case canonical text (8.10). The log line `query.run` gives it.
2. The member `kind` of `log_comment` is `alert` for a run and `alert_dry_run` for a dry run (24.11). 8.10 gets these two values (21.3).
3. The member `uid` is the uid of the alert. A dry run whose body has the member `folder` (30.10) has `folder` in place of `uid`, as a preview of a new dashboard (8.10).
4. The member `ref` is the ref of the query. It comes after `uid` or `folder`.
5. A run has no request and no subject: Hune runs it as the service (27.7). So the members `request_id` and `subject` are absent for `alert`. A dry run has both, as a preview.
6. The members `panel`, `lookup`, `variable` and `annotation` are absent.

The order of the members is `app`, `kind`, `uid` or `folder`, `ref`, `query_id` (only in the comments of 8a.11, 8b.11 and 8e.12), `request_id`, `subject`. Example for PostgreSQL:

```text
/*hune {"app":"hune","kind":"alert","uid":"replication-delay","ref":"A","query_id":"019ad7a0-1c2e-7b3a-8d4f-5e6a7b8c9d0e"}*/
```

7. The PostgreSQL value `application_name` is `hune/alert/<query_id>` or `hune/alert_dry_run/<query_id>` (8a.11). The longer one has 55 bytes, below the limit of 63 bytes.
8. A source of the kind `kafka`, `prometheus` or `redis` has no member for a comment (8c.12, 8d.10, 8f.12). The log of Hune then gives the attribution alone.
9. The log line `query.run` (14.7) has the field `kind` with the value `alert` or `alert_dry_run`, and `uid` and `ref` of the alert query. For a run, `request_id` and `subject` are `null`, and `status` is the HTTP status of the Hune code, or 200.
10. An alert uid and a dashboard uid are two name spaces (22.9). The member `kind` tells them apart in the log of a source.
11. The log line never holds the SQL, a row or a value. It holds the SHA-256 of the final text (12.15).

### 24.5 The three classes of a run

A FAULT is a failure that stops the run. It is a query fault (24.12), a frame fault (`bad_frame`, `too_many_series`, `too_many_cells`: 23.23, 23.26) or an expression fault (23.26). It can also be a condition fault (24.6), the state bound (25.2 rule 9) or the run deadline. NO DATA is a query whose frame has no row, a query whose value column holds only `null` cells, or a condition with no item.

| Class | When | Code | Ref | Then |
|---|---|---|---|---|
| `error` | A fault occurs (rules 1 to 7). | The code of the fault (24.12) | The ref of the fault, or `null` for `evaluation_timeout` | `if_error` applies (24.7). |
| `no_data` | No fault occurs, and a query or the condition has no data. | `no_data` | The first query with no data in ref order, else the condition | `if_no_data` applies (24.7). |
| `decided` | The other runs. | `null` | `null` | Each series is in breach or clear, with its level (rule 8). |

Hune finds the class with these rules, in this order:

1. QUERIES. Hune starts the queries in ref order (24.3). At the first query fault, it starts no other query. It drops the queries in flight whose ref comes after the ref of the fault. It waits for the queries in flight whose ref comes before it.
2. A query that ended with no fault gives its frame to the frame rule of 23.9 or 23.10. A fault of the frame rule is a fault of that query, with the ref of the query.
3. When the queries ended with one fault or more, the class is `error`. The code and the ref are those of the first fault in ref order. Rule 1 makes this result independent of the times of the answers: each query before the first fault ran to its end.
4. NO DATA. Else, when a frame has no row, or only `null` cells in its value column (23.9, 23.10), the class is `no_data`. The ref is the first such query in ref order. No expression runs.
5. EXPRESSIONS. Else Hune runs the expressions in ref order (23.13). At the first expression fault, the class is `error` with the code and the ref of that expression. No later expression runs.
6. THE CONDITION. Else, a condition with no item gives the class `no_data` with the ref of the condition. Else Hune checks the items of the condition in the order of 24.6 rule 6. The first fault gives the code, and the ref is the condition.
7. THE STATE BOUND. Else, a run that would make the alert pass the bound of 25.2 rule 9 is an `error` run. Its code is `too_many_series` and its ref is the condition.
8. DECIDED. Else the class is `decided`. Each item of the condition is a series. A series with the Threshold output 1 is in breach, with its level (23.19). A series with the output 0 is clear.
9. THE RUN DEADLINE. At any step, the run deadline gives the class `error` with the code `evaluation_timeout` and no ref (24.3 rule 12).

Consequences:

- Error wins over no data: a query fault in rule 3 wins over a query with no data. This is the order of Grafana (`execResults.Error` first).
- A `null` input value at the condition is a fault (`not_finite`), not no data. A frame of `null` cells is no data (rule 4), because rule 4 comes first.

### 24.6 The series key

The series key is the text of the label set of one item of the condition. Section 23 gives the label set: the text columns of a frame (23.9, 23.10), kept through the expressions (23.15, 23.18). A label set has no duplicate name (23.9).

```abnf
series-key  = "" / label *( ", " label ) ; the labels in byte order of the names
label       = label-name "=" label-value
label-name  = 1*OCTET                     ; the UTF-8 bytes of the name, with no escape
label-value = *OCTET                      ; the UTF-8 bytes of the value, with no escape
```

1. Hune orders the labels by the UTF-8 bytes of the names, and joins them with a comma and one space. It adds no escape and no quote. For example, `host` = `x` and `Host` = `y` give `Host=y, host=x`.
2. An item with no label has the empty key `""`. The page and the messages show it as `(no labels)`.
3. A key has at most `MAX_SERIES_KEY_BYTES` (512) bytes of UTF-8. A longer key is the fault `series_key_too_long`. Hune never cuts a key.
4. A key that holds a character that rule 9 of 7.37 refuses, or U+0009 or U+000A, is the fault `bad_series_key`. Rule 9 of 7.37 refuses the other control characters, the bidirectional controls, U+061C, U+200B to U+200F, U+2028, U+2029 and U+FEFF. It permits U+0009 and U+000A in a text, but a key is a part of one line of a message (28.3). This is the one list of the refused characters of a key.
5. Two items of the condition with one key are the fault `duplicate_series`. With no escape, two label sets can give one key, for example `{a: "1, b=2"}` and `{a: "1", b: "2"}`. This rule refuses them in one run.
6. Hune checks the items of the condition in item order. For each item, it checks rule 4, rule 3 and rule 5, then the value (23.20 rule 4). The first fault stops the run with its code at the ref of the condition. 23.20 and 24.5 use this order.
7. Hune compares two keys byte for byte. It does not trim them, fold the case or normalise them.
8. The key is the identity of a series from one run to the next (25.2). A label set that changes gives another series.
9. The incident member `run` of an `error` incident has the key `run` (25.3). A series key that is not empty holds `=`, so it is never `run`.
10. A message and a page escape a key for their medium (28.2, 30a.7). The key itself has no escape.

### 24.7 The failure options

The members `if_no_data` and `if_error` take the same four values. `if_no_data` applies to a run of the class `no_data`, and `if_error` to a run of the class `error`. The option gives each series and the incident member `run` one result: a breach result, a clear result or no change (25.2, 25.3).

| Value | UI words | Effect on the alert | Effect on the series | Incident member `run` |
|---|---|---|---|---|
| `error` | Show Error | The `error` incident can open, after `fire_after` (25.3). The state word becomes `Error` when it opens. | No change. The states and the times `breach_since` and `clear_since` stay. | A breach result |
| `firing` | Fire | The run counts as a breach. The `firing` incident can open or rise. | A breach result for each series in the state breach, `firing` or `clearing`, with its last level. With no such series, a breach result for the series `""` with the highest severity of the levels (rule 2). | A clear result |
| `ok` | Count as OK | The run counts as clear. An open series can leave after `keep_firing_for`, and the incident can close. | A clear result for each series in the state breach, `firing` or `clearing`. | A clear result |
| `keep_state` | Keep the last state | Nothing changes. The card shows the line `Last run failed` (25.16). | No change. | No change, except on an alert with no state (24.8): then a breach result |

Rules:

1. A series in the state `clear` has no row (25.2). So `firing` and `ok` act only on the series that have a row.
2. The series `""` of the option `firing` gets the highest severity of the levels of the condition as its level. It has no value: its `last_value` is `null`, and a message shows the value text `no value` (28.3 rule 10). When the condition gives the key `""` too, it is the same series.
3. With `error`, a series in breach keeps `breach_since`, and a series in the state `clearing` keeps `clear_since`. The next decided run tests the times with these values (25.2). So a series can fire, or leave, at the first decided run after a long failure.
4. With `firing`, a series in breach keeps `breach_since` and can reach `fire_after`. A series in the state `clearing` gets a breach result, so it is `firing` again (25.2).
5. No option makes a series leave because the run did not give it. Grafana resolves such a series after two runs (21.4). Hune keeps an open series until a decided run or the option `ok` clears it.
6. A failed run stores no value (24.9). It writes the run record and a run log row (24.10).
7. The run record keeps the effect of the run in its field `effect` (24.10): `error`, `firing`, `ok` or `keep_state`. A run with `keep_state` on an alert with no state has the effect `error`.

### 24.8 Keep the last state on an alert with no state

1. An alert has a state when its run record holds a decided run: the field `last_decided_at` is not `null` (24.10).
2. A create gives no run record. A disable and a delete remove the run record (25.14). So after an enable, or after the restore of a deleted alert, the alert has no state until its first decided run. An edit, a move and the restore of a current alert keep the run record. The leader applies the versions in version order (25.14), so a disable and an enable between two polls also remove the state.
3. A failed run whose option is `keep_state`, on an alert with no state, counts as the option `error`. The incident member `run` gets a breach result, and the run record has the effect `error`.
4. After the first decided run, `keep_state` changes nothing.
5. Reason: Hune cannot invent a state. A new alert whose source is down from the start must show it, and not show `OK`.

### 24.9 Stored values and levels

1. The level of a series at a decided run is the severity of the highest level of the condition that its input value breaches (23.19). A clear series has no level.
2. Each decided run stores one value for each series of the condition. The stored row holds the uid, the series key, `t`, the input value of the condition and the level. The table is `hune_alert_values` (26.3), with the retention `alerting.value_retention` (26.9).
3. One run stores at most `alerting.max_series` values, because the condition has at most this number of items (23.23).
4. A failed run stores no value, whatever its option. The chart of the alert then shows a gap at that run.
5. Each decided run also sets `last_value` and `level` of each series row and of each open member (25.2, 25.6). The options `firing` and `ok` change no `last_value`.
6. A visit of the alerts page reads the stored values. It runs no query on a source. The action `alert.read` covers the values (27.11).
7. The chart draws one dashed line for each value of each level, in the colour of the severity of the level (30a.8). The values come from the version of the alert, not from the stored rows.
8. THE DISTANCE of a value `v` tells how far `v` is past level 1 of the condition, the lowest level (23.19). The table gives it. A value in breach has a positive distance, and a clear value has a distance of 0 or less. A greater distance is a worse value. The worst series (24.10), the order of the series of a message (28.3) and the order of the series of a chart (30.14) use it.
9. The arithmetic is IEEE 754 on doubles. The values are finite (24.5 rule 6), so a distance is never NaN. A distance can be an infinity, and the order of IEEE 754 sorts it.

| Operator of level 1 | Distance of the value `v` |
|---|---|
| `above` `x` | `v` minus `x` |
| `below` `x` | `x` minus `v` |
| `within` `x0`, `x1` | the lower of `v` minus `x0` and `x1` minus `v` |
| `outside` `x0`, `x1` | the higher of `x0` minus `v` and `v` minus `x1` |

### 24.10 The run record and the run log

Each run writes one row of the run record and one row of the run log, in the transaction of 26.12. The same transaction writes the stored values (24.9) and the changes of section 25. These are the series, the incidents, the members, the pairs, the rows of the outbox and the transitions.

The run record is one row of `hune_alert_runs` for each alert that has a run record (24.8). A run sets these fields. 26.3 gives the columns.

| Field | Value after a run |
|---|---|
| `etag` | The etag of the version that the run used (24.1 step 2). |
| `last_run_at` | `t`. For `not_run`: the time of the check. |
| `duration_ms` | The time from step 1 to the end of step 8 of 24.1, on `mono()`, in whole milliseconds. The write is not in it. 0 for `not_run`. |
| `class` | `decided`, `no_data` or `error`. The value `not_run` is the record of a check of 25.14 rule 2, and not a run. |
| `code`, `ref` | The code and the ref of 24.5, or `null`. For `not_run`: the code and the ref of the first fault of the check (24.12). |
| `reason` | The reason text of 24.12 for a run that is not decided, else `null`. It has at most `MAX_REASON_CHARS` characters (26.2). |
| `effect` | `decided` for a decided run, else the effect of 24.7 rule 7. `not_run` for a check of 25.14 rule 2. |
| `last_decided_at` | `t` for a decided run. Else the value stays. |
| `failing_since` | `null` after a decided run. After a failed run or a failed check, the time of the first failed run or check after the last decided run. |
| `items`, `in_breach`, `firing`, `clearing` | The items of the condition at the last decided run, and the series in each state after the run: `in_breach` counts the state breach. |
| `worst_key`, `worst_value`, `worst_level` | After a decided run: the series of the condition with the greatest distance (24.9 rule 8), then the first key in byte order, with its input value and its level (`null` when it is clear). `null` when the run has no item. A failed run does not change them. |
| `next_run_at` | The next due time (26.11). For `not_run`: the time of the check. |
| `instance` | The id of the pod that ran the alert or the check (26.10). |

The run log is one row of `hune_alert_run_log` for each run. It holds `t`, `duration_ms`, `class`, `code`, `ref` and `effect`. Its retention is `alerting.value_retention` (26.9). The lane of the runs in the workspace reads it (30a.8).

1. A failed write of 26.12 writes none of these rows. The second transaction of 26.12 rule 5 then records the run with the code `internal_error` and the effect `error`. The incident member `run` gets a breach result (25.3 rule 2), and no series changes.
2. A check of 25.14 rule 2 that fails writes the run record with the class `not_run` and one run log row. A later check with the same etag and the same code writes nothing (26.11).

### 24.11 The dry run

The dry run is `POST /api/alerts/dry-run` (30.12). It runs a draft once, so that the author sees the value of each ref and the level of each series.

1. ACCESS. The dry run needs `alert.write` on the alert or on its folder, and `source.query` on the source of each query (27.12). A refusal comes before any query.
2. THE DRAFT. The draft MUST pass the class S and class C checks of 22.4. Else the answer is `422 invalid_document` and no query runs.
3. PLACE. The dry run runs on the instance that gets the request. It needs no leader and takes no slot of `alerting.max_concurrent_evaluations`.
4. NO EFFECT. It reads no state of 26.3. It writes no row of the state database, makes no row of the outbox and sends no message. It writes the log lines `query.run` and the metrics, as a preview does.
5. SAME RULES. It does the steps 3 to 8 of 24.1 with the same rules: `t` from `wall()` of that instance, the ranges, `MAX_IN_FLIGHT`, the budgets, the deadline `alerting.max_evaluation_time`, the classes and the codes.
6. ADMISSION AND CEILINGS. It passes the admission of 8.8 with the subject of the request, as a preview (step 1 applies in the mode `authzen`). The ceilings of the answers `source.query` apply to its queries (11.24, the row of the preview). A query above an effective limit that a ceiling gave stops the dry run with the answer `403 ceiling_exceeded` (27.12, 30.12). It is an HTTP answer and not a run code: the answer holds no ref.
7. ATTRIBUTION. The member `kind` is `alert_dry_run`, with `request_id` and `subject` (24.4).
8. NO STATE. The dry run has no series state and no incident. It applies no failure option and never applies rule 7 of 24.5. Its answer names the option that a run with its class would apply.

The route `POST /api/alerts/run-query` (30.12a) runs one query of a draft with the rules 1, 3, 4, 6 and 7 of this paragraph. It runs no expression and no condition.

30.12 gives the answer and 30a.14 gives the page. The answer gives the class, the code, the ref and the reason text, and the frame or the run code of each query. It gives the items of each expression that ran. For a decided run, it gives the key, the value, the verdict and the level of each series. The size cap `MAX_DRY_RUN_BYTES` leaves out the whole data of a ref with the mark `omitted`, and never cuts it. The rows of the condition always stay (30.12).

### 24.12 The run codes and the reason texts

The field `code` of the run record, the run log and the dry run holds a run code of this paragraph or of 23.26. For the class `not_run`, it holds the validation code of the first fault of the check (22.5). The list of run codes is closed.

| Run code | Ref | Cause |
|---|---|---|
| `timeout` | A query | `504 query_timeout`: the query passed its deadline of 8.9, or the source stopped it at its time limit. |
| `source_busy` | A query | `503 source_busy`: the admission refused the query (24.3 rule 6). |
| `result_too_large` | A query | `422 query_limit`, `422 query_memory_limit` or `422 sql_too_large`: the result passed a limit of the source. |
| `auth` | A query | `502 source_access_denied`, or `502 source_misconfigured` on a source `up` or `unknown`: the account of the source has no grant, or its login failed. |
| `connect` | A query | `503 source_unavailable` on a source `up` or `unknown`: Hune cannot reach the source. |
| `source_down` | A query | `502 source_misconfigured` or `503 source_unavailable` on a source `misconfigured` or `down`. |
| `bad_response` | A query | `502 source_bad_response`: the answer of the source broke its protocol. |
| `query_error` | A query | `422 query_error`, `422 sql_invalid` or `422 variable_value_refused`: the source or the checks of 7.2 refused the query. |
| `invalid_time_range` | A query | An end of the range of 23.5 is outside 0 to 4294967295999 (7.3). Hune sends nothing to the source. |
| The codes of 23.26 | A query, an expression or the condition | 23.26 gives the cause and the ref of each code. |
| `evaluation_timeout` | none | The run passed `alerting.max_evaluation_time` (24.3 rule 12). |
| `internal_error` | A ref, or none | `500 internal_error` of a source client (8b.5), or another fault of Hune. |
| `no_data` | A query or the condition | 24.5 rules 4 and 6. |

1. The column "Cause" gives the Hune code of the query (8.5, 8a.8, 8b.8, 8c.9, 8d.8, 8e.9, 8f.9). It also gives the state of the source when Hune sends the query (8.11, 8a.12, 8b.12, 8c.13, 8d.11, 8e.13, 8f.13). The map never reads the text of the source. The route of 30.12a gives that text to its client in a member that is not a reason.
2. `403 ceiling_exceeded` has no run code. It occurs in a dry run and in a run query only, which then answer `403 ceiling_exceeded` (24.11 rule 6).
3. A query that the client left gives no code in a run: a run has no client. A query that Hune drops (24.5 rule 1, 24.3 rule 12) is not a fault.

THE REASON TEXTS. A run that is not decided, and a check of 25.14 rule 2 that fails, have one reason text. The table below is a function: find the rows of the code, then the row of the place of the ref. Each code and place has one row, and the last row holds `internal_error`.

`<ref>` is a ref (23.2), and `<code>` is the code. `<name>` is a channel name, a source id or a folder id of the configuration or of the catalog. A reason never holds a text of a source, a value, a label or a series key. A reason text has at most `MAX_REASON_CHARS` characters of printable ASCII (26.2): the longest text of the table has 115.

| Code | Place of the ref | Reason text (record, messages, card in the state `Error`) | Line text (the card line `Last run failed`, 25.16) |
|---|---|---|---|
| `no_data` | A query | `No data from query <ref>` | `no data from query <ref>` |
| `no_data` | The condition | `No data from the condition <ref>` | `no data from the condition <ref>` |
| `timeout` | A query | `Query <ref> failed: timeout` | `query <ref> timed out` |
| `source_busy` to `invalid_time_range` of the table above, `bad_frame`, `too_many_series`, `too_many_cells` | A query | `Query <ref> failed: <code>` | `query <ref> failed: <code>` |
| `label_join_ambiguous`, `too_many_series`, `too_many_cells` | An expression that is not the condition | `Expression <ref> failed: <code>` | `expression <ref> failed: <code>` |
| `not_finite` | The condition | `Condition <ref>: a value is not a finite number` | `condition <ref>: a value is not a finite number` |
| `bad_series_key`, `series_key_too_long`, `duplicate_series`, `too_many_series`, `too_many_cells` | The condition | `Condition <ref> failed: <code>` | `condition <ref> failed: <code>` |
| `evaluation_timeout` | none | `The run passed alerting.max_evaluation_time` | `the run passed its time limit` |
| `bad_reference` | A channel of `notify` (class C) | `Not run: notify names <name>, which is not in hune.hcl` | none |
| `bad_reference` | The source of a query (class C, K1) | `Not run: query <ref> names the source <name>, which is not in hune.hcl` | none |
| `bad_reference` | The folder (class C) | `Not run: the folder <name> does not exist` | none |
| `out_of_range` | `every` (class C) | `Not run: every is below alerting.min_interval` | none |
| A code of K2 or K3 (23.22) | The text or `instant` of a query (class C) | `Not run: the stored alert fails the check <code>` | none |
| The code of a class S fault at a load (26.11 rule 13) | The stored document | `The stored document is not valid` | none |
| `internal_error` | A ref, or none | `Ref <ref> failed: internal_error`, or `The run failed: internal_error` with no ref | `ref <ref> failed: internal_error`, or `the run failed: internal_error` |

The texts of a check of 25.14 have no line text. The alert is then in the state `Error`, and the card shows the reason text. The text of a class S fault is in no record and in no message: 30.4 gives it in `status.reason`, and the page shows it (25.16).

### 24.13 Examples

The example uses `t` = `2026-12-01T12:05:00.000Z`, `alerting.max_evaluation_time` = `60s` and sources with `max_execution_time` = `30s`. The vectors of 25.17 give the other cases.

**Example: an error run, and the first fault in ref order.** The alert `replication-delay` has two queries: `A` on the ClickHouse source `prod` and `B` on the Prometheus source `metrics`, then `C` = Math `$A * ($B == 1)` and `D` = Threshold of `C`, `critical` above 120. `if_error` is `error` and `fire_after` is `3m`.

| Time after `t` | Event |
|---|---|
| 0 ms | `A` and `B` start: two places of `MAX_IN_FLIGHT` are free. |
| 40 ms | `B` ends with a frame. |
| 35,000 ms | The deadline of 8.9 for `A` comes (30 s plus 5 s), before the run deadline (60 s). `A` fails with `504 query_timeout`. |
| 35,002 ms | The run ends: class `error`, code `timeout`, ref `A`. `C` and `D` do not run. |

The reason is `Query A failed: timeout`. The option `error` gives the incident member `run` a breach result, so it is in breach since `t` (25.3). Nothing opens before 3 min of failures. The series keep their states. The run stores no value.

## 25. Incidents, levels and escalation

### 25.1 Purpose and terms

This section gives the effect of the result of a run on the series and on the incidents of an alert. It gives the levels, the escalation steps, the messages and the silences. Section 26 stores these facts, and section 28 sends the messages. 21.6 gives the terms: result, series row, incident member, level, escalation step, pair, reached pair, row and render.

### 25.2 The life of a series

Each run gives each series one result. A decided run gives a breach result with its level to each series with the Threshold output 1. It gives a clear result to each other series that has a row (rule 7). 24.7 gives the result of a failed run.

The state of a series changes only with a result. `breach_since` and `clear_since` are times `t` of runs (24.2).

| From | Result of the run | Test | To | Effect |
|---|---|---|---|---|
| clear | a breach result | `t` minus `breach_since` is at least `fire_after`, with `breach_since` = `t` | `firing` | The series joins the `firing` incident (25.6). The incident opens when none is open (25.5). |
| clear | a breach result | else | breach | Hune makes the series row with `breach_since` = `t`. No message. |
| clear | a clear result | none | clear | None. |
| breach | a breach result | `t` minus `breach_since` is at least `fire_after` | `firing` | The series joins. |
| breach | a breach result | else | breach | The level and the value change. No message. |
| breach | a clear result | none | clear | Hune removes the series row. A breach that waits never sends a message. |
| `firing` | a breach result | none | `firing` | The level and the value change. The level of the incident can change (25.7). |
| `firing` | a clear result | `t` minus `clear_since` is at least `keep_firing_for`, with `clear_since` = `t` | clear | The series leaves with the reason `recovered` (25.6). Hune removes the series row. |
| `firing` | a clear result | else | `clearing` | `clear_since` = `t`. No message. |
| `clearing` | a breach result | none | `firing` | `clear_since` becomes `null`. No message and no join: the series is a member (Grafana rule). |
| `clearing` | a clear result | `t` minus `clear_since` is at least `keep_firing_for` | clear | The series leaves with the reason `recovered`. Hune removes the series row. |
| `clearing` | a clear result | else | `clearing` | The value changes. |
| any | no change | none | the same | None. |

1. `null` counts as 0 in a test. So with `fire_after` = `null`, a breach result of a clear series fires in the same run. With `keep_firing_for` = `null`, a clear result of a series in the state `firing` makes it leave in the same run.
2. A value of `fire_after` or `keep_firing_for` that is not `null` is at least 1 s (22.2). So such a series never fires, or leaves, in the run that starts its time.
3. A transition happens only at a run. The test compares two times `t`. A gap between two runs causes no transition by itself: a late leader, a pause (26.15), or failed runs with no change. The first run after the gap decides with its own result and the stored time.
4. The level of a series row is the level of its last breach result. A clear result does not change it. A series in the state `clearing` thus keeps the level of its last breach, but it has no level in a message (28.3 rule 11).
5. `last_value` of a series row is the input value of the condition at the last decided run that gave the series (24.9). It is `null` for the series `""` that the option `firing` makes.
6. A run applies the results to the series in byte order of their keys. This order fixes the order of the transitions (25.15).
7. A series in the state breach, `firing` or `clearing` that a decided run does not give gets a clear result. Hune has no field for the number of runs that do not give a series. `keep_firing_for` gives the grace (21.4).
8. An edit of `fire_after` or `keep_firing_for` applies at the next run, with the stored times (25.14).
9. THE BOUND. The series rows of one alert, plus the member rows that left of its open `firing` incident, are at most `MAX_SERIES_ROWS_FACTOR` times `alerting.max_series` (26.2). A decided run that would pass this bound is the run fault `too_many_series` (24.5 rule 7). Hune never removes a series to stay below the bound.
10. Only a series key that changes from one run to the next can reach the bound, for example a label that holds a time. A disable removes the series rows (25.14), so a disable and an enable clear the state.

### 25.3 The incident member `run` of an `error` incident

1. The `error` incident of an alert has one member: the incident member `run`, with the key `run` (24.6 rule 9). Its row in `hune_alert_series` has the kind `error`, the key `run` and the level of 25.7 rule 3.
2. It gets the result of the column "Incident member `run`" of 24.7: a breach result from a failed run with the effect `error`. This effect comes from the option `error`, from `keep_state` on an alert with no state (24.8), or from a failed state write (26.12 rule 5).
3. It gets a clear result from a decided run, and from a failed run with the effect `firing` or `ok`.
4. It gets no change from a failed run with the effect `keep_state`.
5. The table and the rules of 25.2 apply to it, with `fire_after` and `keep_firing_for` of the alert. So `fire_after` delays the `error` incident, and `keep_firing_for` delays its close.
6. Each breach sets `last_code`, `last_ref` and `last_reason` of the row to the code, the ref and the reason of the run (24.12). Each run copies them to the member row of the incident member `run` (26.12 step 7), which keeps them after the leave. The messages show `last_reason` of the member row (25.10 rule 3), and the card shows it too (25.16).
7. A check of 25.14 rule 2 that fails puts the incident member `run` in the state `firing` at once, whatever `fire_after` says. The option `if_error` does not apply, because the check is not a run. The reason is the reason of the check.
8. A series silence never covers the incident member `run` (25.13).

### 25.4 Identity of an incident

1. The identity of an incident is the key (alert uid, kind). The kind is `firing` or `error`.
2. At most one incident is open for one key. The unique column `open_key` of 26.3 holds the uid and the kind while the incident is open, and `null` after its close.
3. A closed incident never opens again. A later join opens another incident with another id (26.3).
4. Two alerts never share an incident. The two incidents of one alert have separate members, pairs, rows and levels.
5. A create refuses the uid of a deleted alert, as for a dashboard (6.8, `already_exists`). So the incidents of one uid belong to one alert.

### 25.5 Open and close

1. A run opens an incident of a kind when a member of that kind joins (25.6). This occurs only when no incident of the key (uid, kind) is open.
2. The transaction of the run (26.12) writes the incident, with `opened_at` = `t` and its level (25.7). It also writes the member rows, the pairs and the `opened` rows (25.8), and the transitions (25.15).
3. The pairs and the rows come from `notify` of the version that the run that opens the incident used (24.1 step 2). The check of 25.14 rule 2 uses the stored version that it checked.
4. An incident closes when its last member leaves (25.6). The transaction of the run, or of the change of 25.14, that makes the member leave also closes the incident.
5. The close sets `closed_at` = `t` and `open_key` = `null`. The level stays the level at the close.
6. The close first lists the reached pairs (25.8 rule 7), before it changes a row. Then it cancels each `opened`, `raised` and `repeat` row that is `pending` with 0 attempts. The detail is `incident_closed`. A row with 1 attempt or more stays, with its frozen text (26.13).
7. Then the close makes one `recovered` row for each pair of the list of rule 6, with the due time of 25.10. A pair that is not reached gets no row (25.8 rule 7). 26.12 steps 5 and 6 write the rows in this order.
8. So an incident that opens and closes before its step 1 renders sends no message (25.11 rule 3).
9. The events `incident.opened` and `incident.closed` (26.19) follow the commit.

### 25.6 Join and leave

1. A series joins when it moves to the state `firing` from the state clear or breach (25.2). The move from `clearing` to `firing` is not a join, because the series is a member.
2. A join of a series with no member row in the open incident inserts the row: `joined_at` = `t`, the level and the value. A join of a series whose row left sets the row open again: `left_at` and `leave_reason` become `null`, and `joined_at` stays.
3. A join writes the transition `join`. It writes no row of the outbox (25.9 rule b). The next row of each pair that renders lists the series.
4. A join can raise the level of the incident (25.7).
5. A member leaves for one of the reasons of the table. A leave sets `left_at` = `t` and `leave_reason`. The member row keeps its last value and its level.
6. A leave writes the transition `leave`. It writes no row of the outbox, except the rows of a close (25.5).
7. The incident member `run` joins and leaves with the same rules.
8. In one run, Hune applies the joins of an incident before its leaves. Thus the incident stays open when a series joins and the last member leaves in one run. The byte order of the keys has no effect (25.5 rule 4).

| Leave reason | The member leaves because |
|---|---|
| `recovered` | The state machine of 25.2 makes it clear: a clear after `keep_firing_for`. |
| `disabled` | The alert gets `enabled` = `false`: a version `disable`, or an edit (25.14). |
| `deleted` | The alert gets a version `delete` (25.14). |

### 25.7 The level of an incident

1. After each run, the level of an open `firing` incident is the highest level of its open members in the state `firing`. When no open member is in the state `firing`, because all are `clearing`, the level stays.
2. When a `firing` incident opens, its level is the highest level of the series that join.
3. The level of an `error` incident is the highest severity of the levels of the condition (23.19). Hune takes it from the version that the run or the check of 25.14 used. So an edit of the levels can change it at the next run. A failed run with the effect `keep_state` leaves the `error` incident as it is, with its level (24.7, 25.3 rule 4).
4. The order of the severities is `info`, then `warning`, then `critical`.
5. A RISE is a new level above the stored level. Hune writes the transition `level_rise`, then makes the `raised` rows of 25.8 rule 8.
6. A FALL is a new level below the stored level. Hune writes the transition `level_fall` and makes no row. The next row that renders shows the lower level.
7. The level of a closed incident is its level at the close.
8. Each row holds `level` (26.3). Hune sets it to the level of the incident when it makes the row, and sets it again at the render. So a sent row holds the level that its text shows.

### 25.8 The escalation steps

`notify` holds 1 to 4 escalation steps (22.2, 23.22). The `after` of escalation step 1 is `"0m"`, which is 0 ms. Each later `after` is strictly later. An escalation step has 1 to 8 items, and an item is in one escalation step only (22.2 rule 3 and rule 4). An item is a channel name or a destination. In this paragraph, "step" means an escalation step.

1. When the incident opens, Hune makes one pair for each item of each step. The pair is the triple (incident, channel name, destination). The destination is `to` of the item, or the empty text for a text item (26.3b). Each pair gets one `opened` row with `seq` = 0, `step` = `k` and the due time of 25.10.
2. An incident thus has 32 pairs at most: 4 steps of 8 items.
3. The steps follow the time of the incident, not its level. A rise never starts a step before its time.
4. At the render of an `opened` row, Hune applies the checks at render of 26.13. A row that no check ends renders with the current level and the current open members (25.10).
5. A step whose row a silence suppressed is SKIPPED. Hune never sends it later: its pair is not reached, so it never gets a `raised`, `repeat` or `recovered` row (D171).
6. Only a close and a silence stop the next steps. There is no acknowledgement and no other state.
7. A REACHED pair is a pair whose `opened` row went out. The row ended `sent` or `failed`, or it waits for a retry with 1 attempt or more. An `opened` row that a silence suppressed or that a close cancelled never makes its pair reached. A close reads the reached pairs before it cancels a row (25.5 rule 6).
8. At a rise (25.7), Hune makes one `raised` row for each reached pair that has no `raised` row `pending` with 0 attempts. The row has the due time of 25.10. A pair whose `opened` row waits for its first attempt gets no `raised` row, because that row renders the new level.
9. At the render of a `raised` row, Hune applies the checks at render of 26.13. A row that no check ends renders with the word `RAISED`.
10. The rows of one pair go out in the order of `seq` (25.9 rule h). So a `raised` row waits while the `opened` row of its pair is in retry.
11. An edit of `notify` does not change the pairs of an open incident (25.14).
12. The pair freezes its destination. The pair holds `dest` and `dest_label`, and each row of the pair holds the same `dest` (26.3b). A later edit of the alert, the loss of a right, or a new label never changes them. The pairs of an incident that opened before 0.11.0 have the empty `dest`. A lock in the block applies at the send (28.7 rule 10).

### 25.9 Pairs and the dedup rules

Dedup is per pair. These rules apply:

- Rule a: A pair has exactly one `opened` row, with `seq` = 0. The unique key of 26.3 and 26.3b enforces it.
- Rule b: A join writes no row. The series joins silently, and the next row of each pair that renders lists it.
- Rule c: Hune makes the pairs of an incident only when the incident opens. A later edit of `notify` makes no pair for an open incident.
- Rule d: A pair has at most one `raised` row that is `pending` with 0 attempts. A rise inside the window of such a row makes no other row.
- Rule e: Only the repeat timer makes a `repeat` row (25.12).
- Rule f: The close makes at most one `recovered` row for each pair, and only for a reached pair.
- Rule g: Two incidents never share a pair or a row. The `firing` incident and the `error` incident of one alert that name one channel have two pairs, with two threads of messages. A bot with two destinations in one alert has two pairs in one incident, with two threads.
- Rule h: The rows of one pair go out in the order of `seq`. A row can go out only when no row of the pair with a lower `seq` is `pending` (26.13).

1. A pair holds `step`, `repeat_from`, `next_seq` (26.3), `dest` and `dest_label` (26.3b). `next_seq` gives the `seq` of the next row of the pair.
2. A channel that is not in `hune.hcl` at the send makes the row `failed` with the detail `unknown_channel` (28.9). The check of 25.14 rule 2 also puts the alert in the state `Error`.
3. A pair has at most one row that is `pending` with 0 attempts for each of the kinds `raised` and `repeat` (rules d and e). The `opened` row and the `recovered` row are one each (rules a and f).

### 25.10 The messages

| Kind | Made when | Due at | Word | Series listed |
|---|---|---|---|---|
| `opened` | The incident opens: one for each pair | `opened_at` plus `after` of the escalation step plus `alerting.group_window` | `FIRING` or `ERROR` | The open members at the render (rule 1) |
| `raised` | The level rises: one for each reached pair (25.8 rule 8) | `t` of the run plus `alerting.group_window` | `RAISED` | The open members at the render (rule 1) |
| `repeat` | The repeat timer fires for a reached pair (25.12) | `repeat_from` plus `alerting.repeat_interval` | `REPEAT` when the pair has a `sent` row, else `FIRING` or `ERROR` (25.12 rule 4) | The open members at the render (rule 1) |
| `recovered` | The incident closes: one for each reached pair | `closed_at` plus `alerting.group_window` | `RECOVERED` | All the members of the incident (rule 2) |

The column "Due at" is the one rule of the due time of each kind. The word `FIRING` is the word of a `firing` incident, and `ERROR` the word of an `error` incident. A test send has the word `TEST` (28.10). 28.3 gives the text of a row: its lines, the order and the cap of the series lines, and the value text. The line `closed: alert disabled` or `closed: alert deleted` is on a `recovered` row of an incident that a disable or a delete closed (25.14).

1. An `opened`, `raised` or `repeat` row holds the open members of the incident at the render: the series in the state `firing` or `clearing`. Hune removes the series that an active series silence covers (25.13).
2. A `recovered` row holds each member of the incident. No silence applies to it (D172).
3. The line `reason:` of an `error` incident is `last_reason` of the member row of the incident member `run` (25.3 rule 6).
4. The title and the uid come from the stored version at the render (28.3 rule 16).
5. Hune renders a row in the first transaction of its send, and freezes its text and its word (26.13). A retry sends the same text. A row is never rendered two times.
6. A row has the creation time `t` of its run, or the time of the change of 25.14 or of the repeat timer. `at:` is the time of the first attempt (26.13).

26.13 gives the checks at render in their order, with the status and the detail of each. A `failed` row has a class of 28.9 as its detail, or `unknown_channel`.

### 25.11 The grouping window

1. `alerting.group_window` is the wait between the creation of an `opened`, `raised` or `recovered` row and its due time. For an `opened` row, it comes after `after` of the step. A `repeat` row has no window.
2. For one pair, the series that join inside the window of a row appear in that row. They add no row (25.9 rule b).
3. An incident that closes inside the window of its step 1 sends nothing. The close cancels each row that Hune did not render (25.5 rule 6). So a short flap of one run makes no message.
4. A rise inside the window of an `opened` row makes no `raised` row for that pair: the pair is not reached. The `opened` row renders the new level.
5. Several rises inside the window of a `raised` row make one row (25.9 rule d). The row renders the level at its render.
6. Hune makes no digest of incidents. The `firing` and the `error` incident of one alert make two messages to one channel.
7. `alerting.group_window` MUST be less than `alerting.repeat_interval` (29.8).

### 25.12 The repeat

1. The repeat timer of a pair fires when each of these conditions holds:
   - the incident is open;
   - the pair is reached (25.8 rule 7);
   - the pair has no `pending` row;
   - `repeat_from` plus `alerting.repeat_interval` is at or before `wall()`.
2. `repeat_from` is the `finished_at` of the last row of the pair that ended `sent`, `failed` or `suppressed` (26.13).
3. The timer runs in the tick of the dispatcher (26.13). It makes one `repeat` row, with the due time of 25.10.
4. The word is `REPEAT` when the pair has a `sent` row. Else it is `FIRING` or `ERROR`: the `opened` row of the pair ended `failed`, so the channel never got the incident.
5. At the render, Hune applies the checks at render of 26.13.
6. A `suppressed` repeat row sets `repeat_from`, so the next repeat is one interval later. A silence over three intervals thus makes three `suppressed` rows. 26.9 bounds the ended `repeat` rows that a pair keeps (`MAX_PAIR_REPEAT_ROWS`).

### 25.13 Silences

A silence is a state record, not a document. Its scope is exactly one of an alert (`uid`) and a folder (`folder`). A `uid` silence can name one exact series key (24.6), the key `""` included. A silence has a window from `start_ms` to `end_ms`, a note, an author and an optional cancel. 30.16 gives its members and their checks, and 26.3 gives its table.

1. A silence is ACTIVE at a time `T` when `start_ms` is at or before `T`, `T` is before `end_ms`, and the silence has no cancel.
2. A `uid` silence with no `series` covers each series and the incident member `run` of each incident of the alert.
3. A `folder` silence covers each incident of each alert whose folder is that folder at the time of the render. An alert that moves into the folder is covered from the move. An alert that moves out of the folder is not covered after the move.
4. A `series` silence covers the series with that key in the `firing` incident of the alert. It never covers the incident member `run`.
5. At the render of an `opened`, `raised` or `repeat` row, Hune removes the series that an active silence covers. A row with no series left is `suppressed` with the detail `silenced`. A row of an `error` incident is `suppressed` when an active `uid` or `folder` silence covers the alert. No silence applies to a `recovered` row (D172).
6. A silence is not retroactive. It never changes a row that Hune rendered.
7. The end of a silence, or its cancel, sends no message. The next row that renders lists the series again.
8. A silence changes no fact: the runs, the values, the series, the incidents, the levels and the transitions stay.
9. A silence stays after an edit, a disable, a delete and a move of its alert.
10. `alert.control` on the alert, or on the folder, guards a silence (27.10). The instance that gets the request writes it, and the leader only reads silences (26.1).
11. The bounds are `alerting.max_silence` (29.4) and `MAX_ACTIVE_SILENCES` for each alert and each folder (30.21).

### 25.14 Effect of an edit, a disable, a delete and a move

At each poll of the catalog (5.8), the leader reads the versions that the store wrote after the last version that it applied (22.15, 26.11). It applies each version in version order, with the table below. So a disable and an enable between two polls close the incidents with `disabled` and clear the state, as two polls do. The time of the changes of a poll is `wall()` at the start of the transaction of the poll.

| Version | Series rows | Incidents | Run record | Messages |
|---|---|---|---|---|
| Edit (`save`), or `restore` of a current alert | Stay. The next decided run uses the new condition. A series that the new condition does not give gets a clear result (25.2 rule 7). | Stay, with their pairs. | Stays. Its etag differs, so the alert is due at once (26.11). | None, unless a member leaves at a later run. |
| Disable (`disable`, or another version with `enabled` = `false`) | Removed. | Each member of each open incident leaves with `disabled`, so each open incident closes. | Removed. No run. | The `recovered` rows of the close, with the line `closed: alert disabled`. |
| Enable (`enable`), or `restore` of a deleted alert | None. | None. | Made at the first run. The alert has no state (24.8). | None. |
| Delete (`delete`) | Removed. | Each member leaves with `deleted`, so each open incident closes. | Removed. | The `recovered` rows of the close, with the line `closed: alert deleted`. |
| Move (`move`) | Stay. | Stay. | Stays. | None. The `folder` silences follow the folder at the render (25.13 rule 3). |

1. An edit of `notify` applies to the incidents that open after the edit. An open incident keeps its pairs, its rows and its escalation steps.
2. THE CHECKS. The leader checks each enabled alert with the rule of 26.11 rule 10. It runs the class C checks of 22.5 with the current configuration, and it checks the folder. A stored alert that fails a class S check is not in this case. It is an invalid entry, with no run and no new incident (26.11 rule 13).
3. An alert that fails a check is not scheduled. In one transaction, the incident member `run` moves to the state `firing` at once (25.3 rule 7). The `error` incident opens when none is open, and the run record gets the class `not_run` (24.10).
4. The reason of the first fault is the reason text of 24.12, for example `Not run: notify names ops-pager, which is not in hune.hcl`. A later check with the same etag and the same code writes nothing.
5. After the alert passes the checks again, it is due at once. The incident member `run` leaves at the first decided run, after `keep_firing_for` (25.2).
6. An edit of the levels of the condition changes the levels of the series at the next decided run. It changes the level of the `error` incident at the next run or check (25.7 rule 3).
7. An edit of `fire_after` or `keep_firing_for` applies at the next run with the stored `breach_since` and `clear_since`. An edit of `every` applies to the next due time (26.11).
8. An edit of the title, of `message` or of `series_line` applies to the rows that render after the edit. A row that rendered keeps its frozen text (26.13). An edit of a destination in `notify` never changes an open incident (25.8 rule 12).
9. The stored values and the run log stay after an edit, a disable and a delete, until their retention (26.9).
10. On a volume, a change from outside writes no version (22.10 rule 12). At each rescan (5.8), the leader compares the file with the content that it applied. A change counts as one row of the table: `disable` or `enable` when `enabled` changes, `delete` when the file is gone, `move` when only the folder of the uid changes, else `save`. A write of Hune gives the same row.
11. A file that becomes not valid keeps its last valid content in the catalog (5.44). No row of the table applies to it, and the leader runs the last valid content.
12. A new leader has no applied content in memory. It compares the catalog with the run rows (26.11 rule 2). A run row whose uid the catalog does not hold gets the row `delete`, for example a file that left while no pod led.
13. A file that comes back with the same uid is a new alert with no state (24.8). The incidents that the row `delete` closed stay closed.

### 25.15 Transitions recorded

Each row of `hune_alert_transitions` records one fact. Hune writes it in the transaction of the fact (26.12, 26.13). These kinds are the only names of the transitions in the state, the events and the API (30.15).

| Kind | Written when | Fields |
|---|---|---|
| `incident_open` | An incident opens (25.5). | incident |
| `incident_close` | An incident closes (25.5). | incident |
| `join` | A member joins, or joins again (25.6). | incident, series key |
| `leave` | A member leaves (25.6). | incident, series key, detail = the leave reason |
| `level_rise` | The level of an incident rises (25.7). | incident, detail = the new level |
| `level_fall` | The level of an incident falls (25.7). | incident, detail = the new level |
| `message_created` | Hune makes a row. | incident, channel, row, detail = the kind of the row |
| `message_sent` | A send succeeds (26.13). | incident, channel, row |
| `message_failed` | A send fails for the last time (28.9). | incident, channel, row, detail = the detail of 28.9 |
| `message_cancelled` | Hune cancels a row. | incident, channel, row, detail = `incident_closed` |
| `message_suppressed` | Hune suppresses a row at its render. | incident, channel, row, detail of 26.13 |

1. Hune records no transition for a breach that waits, a move to `clearing` or a move from `clearing` to `firing`. It records none for a failed attempt that it tries again. The event `notification.failed` shows a failed attempt (26.19).
2. One transaction writes its transitions in this order. The kind `firing` comes first, then the kind `error`. For each incident: `incident_open`, `join`, `leave`, `level_rise` or `level_fall`, `incident_close`, `message_cancelled`, `message_created`.
3. Inside one kind of transition, the series keys come in byte order. The rows come in the order of the step, then of the channel name in byte order.
4. Each transition holds the time of its transaction: `t` of the run, the time of the change of 25.14, or `wall()` of the send.

### 25.16 The state word and the lines of an alert

The page, the alert cards, the legend of a group and the workspace show one state word and an optional level word. A card, a legend and a title row show them as one badge with a short word (30a.7 rule 2). A card shows one line of four cells and no state line (30a.7). This paragraph gives the rule of each. Section 30a gives the exact UI words, and 30.4 gives the member `status` of the API.

1. THE STATE WORD is the first of these words that holds: `Disabled`, `Error`, `Firing`, `OK`. `Disabled` holds when `enabled` is `false`. `Error` holds when the `error` incident is open, or when the stored document fails a class S check. `Firing` holds when the `firing` incident is open. A stored document that fails a class S check has no `enabled` that Hune can read, so its word is `Error` (26.11 rule 13).
2. THE LEVEL WORD follows `Error` and `Firing`. It is the level of the incident of that word, as in `Firing, critical` and `Error, critical`. A class S fault with no open `error` incident has no level word.
3. A silence is a mark on the word, not a state (30a.17).
4. THE STATE LINE is the first line of this list that holds. An alert in the state `Disabled` has no line.
5. Line 1, the state `Error`: for a class S fault, the fixed text `The stored document is not valid` (24.12). Else the reason text `last_reason` of the incident member `run` (25.3 rule 6).
6. Line 2, the states `OK` and `Firing`: the last run failed with the effect `keep_state`, or the incident member `run` is in the state breach. The line is `Last run failed <age> ago: <line text>.`. `<age>` is the time since `t` of the last failed run. `<line text>` comes from 24.12.
7. Line 3, the state `Firing`: each open member of the `firing` incident is `clearing`. The line is `Back to normal. Clears in <time>.`. `<time>` is the latest `clear_since` plus `keep_firing_for` of the members, minus the time of the display.
8. Line 4, the state `OK`: a series is in the state breach. The line is `In breach. Fires in <time>.`. `<time>` is the earliest `breach_since` plus `fire_after` of these series, minus the time of the display.
9. A time of lines 3 and 4 is at least 1 min in the text, because the change comes at a run. 30a gives the form of `<age>` and `<time>`.
10. THE ESCALATION LINE is only for an incident with 2 escalation steps or more. It is the line of the incident of the state word. It starts when escalation step 1 is due.
11. Step `k` is the last escalation step whose due time passed (25.10). Its state is `skipped (silenced)` when each of its rows is `suppressed` with `silenced`, else `sent`. The line never tells the result of a send, because `alert.read` does not cover it (27.11). So `sent` tells that the step was due and no silence stopped it, as `steps[].state` of 30.4.
12. The line is `Step <k> of <n> <state> <age> ago`, where `<age>` is the time since the due time of step `k`. When a step `k+1` exists, the line can add `; a silence stops step <k+1>`. It adds it when a silence that covers the incident is active at the due time of step `k+1` (`stopped_by_silence` of 30.4). Else the line adds `; next in <time>`. The line ends with `.`.
13. Examples: `Step 2 of 3 sent 4 min ago; next in 26 min.` and `Step 1 of 2 sent 9 min ago; a silence stops step 2.`
14. The list item of 30.4 gives `ref` but not its place, so the page takes the place from the code. `not_finite`, `bad_series_key`, `series_key_too_long` and `duplicate_series` give the condition. `label_join_ambiguous` gives an expression, and each other code gives a query.

The reason for the order of the state lines: a run that fails with `keep_state` can hide a series that should clear or fire. So line 2 comes before lines 3 and 4.

### 25.17 Conformance vectors: the state machine (AL-M)

Each vector is one alert and a list of events. A test runs the events with the fake clock of 26.2 and compares the state after each event. Section 32 runs them in the group `AL-M`.

The defaults of each vector, unless the vector says otherwise:

| Item | Default |
|---|---|
| The alert | uid `v`, in the folder `apps`, `every` = `1m`, created before 12:00. |
| The condition | `B`: Threshold of `A`, `warning` above 20, `critical` above 50. |
| The timers | `fire_after` = `null`, `keep_firing_for` = `null`. |
| The options | `if_no_data` = `error`, `if_error` = `error`. |
| `notify` | One escalation step: `after` = `"0m"`, channels `chat`. |
| The keys | `alerting.group_window` = `30s`, `alerting.repeat_interval` = `1h`, `alerting.max_series_listed` = 3. |
| The dispatcher | It renders each row at its due time, and the send succeeds. |

The notation of the tables:

| Notation | Meaning |
|---|---|
| `12:00`, `12:00:30` | A time of 2026-12-01 in UTC. A range such as `12:02 to 12:05` gives one run at each `every` of the range, with the same result. |
| `a=31 b=4` | A decided run: the condition gives the series `host=a` with the input value 31 and `host=b` with 4. |
| `E timeout A` | A run of the class `error` with the code `timeout` and the ref `A`. |
| `N A` | A run of the class `no_data` with the ref `A`. |
| `a firing w` | The series `host=a` is in the state `firing` at the level `warning` (`w`), or `critical` (`c`). `run` is the incident member `run`. |
| `F1 open w` | The `firing` incident number 1 is open at the level `warning`. `E1` is an `error` incident. |
| `+opened chat 1 @12:00:30` | Hune makes an `opened` row for the pair (incident, `chat`), step 1, due at 12:00:30. |
| `chat 1: sent` | The render and the send of the row of the pair at its due time, with the lines of 28.3 that the cell gives. |

Group 1: the life of a series.

| Vector | Time | Event | Series after | Incidents after | Rows |
|---|---|---|---|---|---|
| AL-M01 | 12:00 | `a=31` | a `firing` w | F1 open w | +opened chat 1 @12:00:30 |
| | 12:00:30 | render | | | chat 1: sent, `[warning] FIRING`, `1 series:`, `- host=a: 31 (warning)` |
| | 12:01 | `a=10` | a clear, leaves `recovered` | F1 closed w | +recovered chat 1 @12:01:30 |
| AL-M02 | | Values of the vector: `fire_after` = `3m`. | | | |
| | 12:00 | `a=31` | a breach w since 12:00 | none | none |
| | 12:01 | `a=31` | a breach w | none | none |
| | 12:02 | `a=55` | a breach c | none | none |
| | 12:03 | `a=31` | a `firing` w | F1 open w | +opened chat 1 @12:03:30 |
| AL-M03 | | Values of the vector: `fire_after` = `2m`. | | | |
| | 12:00 | `a=31` | a breach w since 12:00 | none | none |
| | 12:01 | `a=10` | a clear, no row | none | none |
| | 12:02 | `a=31` | a breach w since 12:02 | none | none |
| | 12:03 | `a=31` | a breach w | none | none |
| | 12:04 | `a=31` | a `firing` w | F1 open w | +opened chat 1 @12:04:30 |
| AL-M04 | | Values of the vector: `keep_firing_for` = `5m`. | | | |
| | 12:00 | `a=31` | a `firing` w | F1 open w | +opened chat 1 @12:00:30 |
| | 12:01 | `a=10` | a `clearing` since 12:01 | F1 open w | none |
| | 12:02 to 12:05 | `a=10` | a `clearing` | F1 open w | none |
| | 12:06 | `a=10` | a clear, leaves `recovered` | F1 closed w | +recovered chat 1 @12:06:30 |
| AL-M05 | | Values of the vector: `keep_firing_for` = `5m`. | | | |
| | 12:00 | `a=31` | a `firing` w | F1 open w | +opened chat 1 @12:00:30 |
| | 12:01 to 12:02 | `a=10` | a `clearing` since 12:01 | F1 open w | none |
| | 12:03 | `a=35` | a `firing` w, no join | F1 open w | none |
| | 12:04 to 12:08 | `a=10` | a `clearing` since 12:04 | F1 open w | none |
| | 12:09 | `a=10` | a clear, leaves `recovered` | F1 closed w | +recovered chat 1 @12:09:30. F1 has one `join` and one `leave`. |
| AL-M06 | | Values of the vector: `every` = `10s`. | | | |
| | 12:00:00 | `a=31` | a `firing` w | F1 open w | +opened chat 1 @12:00:30 |
| | 12:00:10 | `a=10` | a clear, leaves `recovered` | F1 closed w | chat 1 `opened`: `cancelled` (`incident_closed`). No `recovered` row: the pair is not reached. The transitions are `incident_open`, `join`, `message_created`, then `leave`, `incident_close`, `message_cancelled`. |
| AL-M07 | | Values of the vector: `every` = `20s`. | | | |
| | 12:00:00 | `a=31` | a `firing` w | F1 open w | +opened chat 1 @12:00:30 |
| | 12:00:20 | `a=31 b=25` | a, b `firing` w | F1 open w | none: b joins silently |
| | 12:00:30 | render | | | chat 1: sent, `2 series:`, `- host=a: 31 (warning)`, `- host=b: 25 (warning)` (distance 11, then 5) |

Group 2: the level of an incident.

| Vector | Time | Event | Series after | Incidents after | Rows |
|---|---|---|---|---|---|
| AL-M08 | 12:00 | `a=31` | a `firing` w | F1 open w | +opened chat 1 @12:00:30 |
| | 12:00:30 | render | | | chat 1: sent, `[warning] FIRING` |
| | 12:01 | `a=61` | a `firing` c | F1 open c, `level_rise` | +raised chat 1 @12:01:30 |
| | 12:01:30 | render | | | chat 1: sent, `[critical] RAISED`, `level: raised to critical` |
| AL-M09 | | Values of the vector: `every` = `20s`. | | | |
| | 12:00:00 | `a=31` | a `firing` w | F1 open w | +opened chat 1 @12:00:30 |
| | 12:00:20 | `a=61` | a `firing` c | F1 open c, `level_rise` | none: the pair is not reached |
| | 12:00:30 | render | | | chat 1: sent, `[critical] FIRING`, `- host=a: 61 (critical)` |
| AL-M10 | 12:00 | `a=61` | a `firing` c | F1 open c | +opened chat 1 @12:00:30 |
| | 12:01 | `a=31` | a `firing` w | F1 open w, `level_fall` | none |
| AL-M11 | | Values of the vector: `keep_firing_for` = `5m`. | | | |
| | 12:00 | `a=61 b=31` | a `firing` c, b `firing` w | F1 open c | +opened chat 1 @12:00:30 |
| | 12:01 | `a=10 b=31` | a `clearing`, b `firing` w | F1 open w, `level_fall` | none |
| | 12:02 | `a=10 b=10` | a, b `clearing` | F1 open w: no member is `firing`, so the level stays | none |
| | 12:03 | `a=61 b=10` | a `firing` c, b `clearing` | F1 open c, `level_rise` | +raised chat 1 @12:03:30 |

Group 3: escalation and recovery. These vectors have `notify` = step 1 `"0m"` `chat`, step 2 `"10m"` `pager`, step 3 `"30m"` `mail`. Each run not in a table gives `a=31`. AL-M16 is the exception: it has no run after 12:12.

| Vector | Time | Event | Series after | Incidents after | Rows |
|---|---|---|---|---|---|
| AL-M12 | 12:00 | `a=31` | a `firing` w | F1 open w | +opened chat 1 @12:00:30; +opened pager 2 @12:10:30; +opened mail 3 @12:30:30 |
| | 12:00:30 | render | | | chat 1: sent, `step: 1 of 3` |
| | 12:10:30 | render | | | pager 2: sent, `step: 2 of 3` |
| | 12:30:30 | render | | | mail 3: sent, `step: 3 of 3` |
| AL-M13 | | Values of the vector: a `uid` silence S1 of `v`, 12:05 to 12:20. | | | |
| | 12:00 to 12:00:30 | as AL-M12 | a `firing` w | F1 open w | chat 1: sent |
| | 12:05 | S1 made | no change | F1 open w | none |
| | 12:10:30 | render | | | pager 2: `suppressed` (`silenced`). Step 2 is skipped. |
| | 12:30:30 | render | | | mail 3: sent, `step: 3 of 3` |
| | 13:00:30 | repeat timer | | | +repeat chat 1 @13:00:30: sent, `[warning] REPEAT` |
| | 13:10:30 | repeat timer | | | none: pager 2 is not reached, so it gets no `repeat` row (25.12 rule 1) |
| AL-M14 | 12:00 to 12:10:30 | as AL-M12 | a `firing` w | F1 open w | chat 1 and pager 2: sent |
| | 12:15 | `a=10` | a clear, leaves `recovered` | F1 closed w | mail 3 `opened`: `cancelled` (`incident_closed`); +recovered chat 1 @12:15:30; +recovered pager 2 @12:15:30. `mail` gets no message. |
| AL-M15 | | Values of the vector: S1 of AL-M13. | | | |
| | 12:00 to 12:10:30 | as AL-M13 | a `firing` w | F1 open w | chat 1: sent; pager 2: `suppressed` |
| | 12:25 | `a=10` | a clear, leaves `recovered` | F1 closed w | mail 3 `opened`: `cancelled`; +recovered chat 1 @12:25:30. pager 2 gets no row: it is not reached (25.8 rule 7). |
| | 12:25:30 | render | | | chat 1: sent, `RECOVERED` |
| AL-M16 | 12:00 to 12:10:30 | as AL-M12 | a `firing` w | F1 open w | chat 1 and pager 2: sent |
| | 12:12 | `a=61` | a `firing` c | F1 open c, `level_rise` | +raised chat 1 @12:12:30; +raised pager 2 @12:12:30. No row for `mail`: its pair is not reached. |
| | 12:30:30 | render | | | mail 3: sent, `[critical] FIRING`, `step: 3 of 3` |

Group 4: the `error` incident and the failure options.

| Vector | Time | Event | Series after | Incidents after | Rows |
|---|---|---|---|---|---|
| AL-M17 | | Values of the vector: `fire_after` = `3m`. | | | |
| | 12:00 | `E timeout A` | run breach since 12:00 | none | none |
| | 12:01 to 12:02 | `E timeout A` | run breach | none | none |
| | 12:03 | `E timeout A` | run `firing` | E1 open c: the highest severity of the levels | +opened chat 1 @12:03:30 |
| | 12:03:30 | render | | | chat 1: sent, `[critical] ERROR`, `reason: Query A failed: timeout` |
| | 12:04 | `a=10` | run clear, leaves `recovered` | E1 closed c | +recovered chat 1 @12:04:30 |
| AL-M18 | 12:00 | `a=31` | a `firing` w | F1 open w | +opened chat 1 @12:00:30 (pair of F1) |
| | 12:01 | `E connect A` | a `firing` w, no change; run `firing` | F1 open w; E1 open c. The state word is `Error, critical`. | +opened chat 1 @12:01:30 (pair of E1) |
| | 12:02 | `a=10` | a clear; run clear | F1 closed w; E1 closed c | +recovered chat 1 @12:02:30 (F1); +recovered chat 1 @12:02:30 (E1) |
| AL-M19 | | Values of the vector: `if_error` = `firing`, `keep_firing_for` = `5m`. | | | |
| | 12:00 | `a=31 b=61` | a `firing` w, b `firing` c | F1 open c | +opened chat 1 @12:00:30 |
| | 12:00:30 | render | | | chat 1: sent, `- host=b: 61 (critical)`, then `- host=a: 31 (warning)` |
| | 12:01 | `a=31 b=10` | a `firing` w, b `clearing` since 12:01 | F1 open w, `level_fall` | none |
| | 12:02 | `E timeout A` | a `firing` w; b `firing` c, with its last level | F1 open c, `level_rise` | +raised chat 1 @12:02:30. The incident member `run` gets a clear result and has no row. No value is stored. |
| AL-M20 | | Values of the vector: `if_error` = `firing`. | | | |
| | 12:00 | `E timeout A` | `""` `firing` c, no value | F1 open c | +opened chat 1 @12:00:30 |
| | 12:00:30 | render | | | chat 1: sent, `[critical] FIRING`, `1 series:`, `- (no labels): no value (critical)` |
| | 12:01 | `a=10` | `""` clear, leaves `recovered`; a clear | F1 closed c | +recovered chat 1 @12:01:30 |
| AL-M21 | | Values of the vector: `if_error` = `ok`. | | | |
| | 12:00 | `a=31` | a `firing` w | F1 open w | +opened chat 1 @12:00:30 |
| | 12:01 | `E timeout A` | a clear, leaves `recovered`; run clear | F1 closed w | +recovered chat 1 @12:01:30 |
| AL-M22 | | Values of the vector: `if_error` = `keep_state`. | | | |
| | 12:00 | `a=31` | a `firing` w | F1 open w | +opened chat 1 @12:00:30 |
| | 12:01 | `E timeout A` | no change | F1 open w | none. The run record has `effect` = `keep_state` and `failing_since` = 12:01. |
| | 12:02 | `E timeout A` | no change | F1 open w | none. `failing_since` stays 12:01. The line is `Last run failed <age> ago: query A timed out.` |
| AL-M23 | | Values of the vector: `if_error` = `keep_state`, the alert created at 11:59:30. | | | |
| | 12:00 | `E connect A` | run `firing`: the alert has no state, so the effect is `error` | E1 open c | +opened chat 1 @12:00:30 |
| | 12:01 | `a=10` | run clear, leaves `recovered` | E1 closed c | +recovered chat 1 @12:01:30 |
| | 12:02 | `E connect A` | no change: the effect is `keep_state` | none | none |
| AL-M24 | | Values of the vector: `fire_after` = `2m`. | | | |
| | 12:00 | `N A` | run breach since 12:00 | none | none |
| | 12:01 | `N A` | run breach | none | none |
| | 12:02 | `N A` | run `firing` | E1 open c | +opened chat 1 @12:02:30 |
| | 12:02:30 | render | | | chat 1: sent, `[critical] ERROR`, `reason: No data from query A` |
| AL-M25 | | Values of the vector: `if_no_data` = `firing`, `fire_after` = `3m`. | | | |
| | 12:00 | `a=31` | a breach w since 12:00 | none | none |
| | 12:01 to 12:02 | `N A` | a breach w, `breach_since` stays | none | none |
| | 12:03 | `N A` | a `firing` w | F1 open w | +opened chat 1 @12:03:30 |
| AL-M26 | | Values of the vector: `if_no_data` = `ok`, `keep_firing_for` = `5m`. | | | |
| | 12:00 | `a=31` | a `firing` w | F1 open w | +opened chat 1 @12:00:30 |
| | 12:01 | `N A` | a `clearing` since 12:01 | F1 open w | none |
| | 12:02 to 12:05 | `N A` | a `clearing` | F1 open w | none |
| | 12:06 | `N A` | a clear, leaves `recovered` | F1 closed w | +recovered chat 1 @12:06:30 |
| AL-M27 | | Values of the vector: `if_no_data` = `keep_state`, `fire_after` = `3m`. | | | |
| | 12:00 | `a=31` | a breach w since 12:00 | none | none |
| | 12:01 to 12:05 | `N A` | no change | none | none |
| | 12:06 | `a=31` | a `firing` w: 6 min since `breach_since` | F1 open w | +opened chat 1 @12:06:30 |

Group 5: the classes and the checks.

| Vector | Time | Event | Series after | Incidents after | Rows |
|---|---|---|---|---|---|
| AL-M28 | | Values of the vector: queries `A`, `B`, `C` on three sources in the state `up`. | | | |
| | 12:00 | `A` gives no row at 15 ms. `B` fails with `503 source_unavailable` at 900 ms. Hune drops `C` at 900 ms. | run `firing`. The run has the class `error`, the code `connect`, the ref `B`. | E1 open c | +opened chat 1 @12:00:30, with `reason: Query B failed: connect` |
| | 12:01 | `C` fails with `422 query_error` at 50 ms. `A` gives a frame at 15 ms. `B` fails with `503 source_unavailable` at 900 ms. | run `firing`. The code is `connect` and the ref is `B`: `B` comes before `C`. | E1 open c | none |
| AL-M29 | 12:00 | The condition gives two items in this order: the key `host=b` and U+0007 with the value 5, then `host=a` with NaN. | run `firing`. The code is `bad_series_key` and the ref is `B`: the first item has the first fault. | E1 open c | +opened chat 1 @12:00:30 |
| AL-M30 | | Values of the vector: `fire_after` = `3m`, `keep_firing_for` = `5m`, step 1 channels `chat` and `ops-pager`. | | | |
| | 12:00 | `a=10` | none | none | none |
| | 12:00:05 | The pod restarts with a file that has no block `ops-pager`, and leads again. The check of 25.14 fails. | run `firing` at once. The run record has the class `not_run` and the code `bad_reference`. | E1 open c | +opened chat 1 @12:00:35; +opened ops-pager 1 @12:00:35 |
| | 12:00:35 | render | | | chat 1: sent, `reason: Not run: notify names ops-pager, which is not in hune.hcl`. ops-pager 1: `failed` (`unknown_channel`). |
| | 12:20 | The pod restarts with the block `ops-pager`, and leads again. The check passes, and the alert runs at once: `a=10`. | run `clearing` since 12:20 | E1 open c | none. No run occurred from 12:00:05 to 12:20. |
| | 12:21 to 12:24 | `a=10` | run `clearing` | E1 open c | none |
| | 12:25 | `a=10` | run clear, leaves `recovered` | E1 closed c | +recovered chat 1 @12:25:30; +recovered ops-pager 1 @12:25:30 |
| | 12:25:30 | render | | | chat 1: sent. ops-pager 1: `suppressed` (`never_opened`). |

Group 6: the changes of an alert.

| Vector | Time | Event | Series after | Incidents after | Rows |
|---|---|---|---|---|---|
| AL-M31 | 12:00 | `a=31` | a `firing` w | F1 open w | +opened chat 1 @12:00:30 (F1) |
| | 12:01 | `E timeout A` | a `firing` w; run `firing` | F1 open w; E1 open c | +opened chat 1 @12:01:30 (E1) |
| | 12:01:10 | The leader sees a version `disable`. | No series row. No run record. | F1 closed (a leaves `disabled`); E1 closed (run leaves `disabled`) | +recovered chat 1 @12:01:40 (F1), with `closed: alert disabled`. E1 chat 1 `opened`: `cancelled`, and E1 gets no `recovered` row. |
| AL-M32 | 12:00 | `a=31` | a `firing` w | F1 open w | +opened chat 1 @12:00:30 |
| | 12:05:20 | The leader sees a version `delete`. | No series row. | F1 closed: a leaves `deleted` | +recovered chat 1 @12:05:50, with `closed: alert deleted` |
| AL-M33 | 12:00 | `a=31 b=35` | a, b `firing` w | F1 open w | +opened chat 1 @12:00:30 |
| | 12:00:40 | The leader sees a version `save` whose query gives `host=a` only. The alert is due at once: `a=31`. | a `firing` w; b clear, leaves `recovered` | F1 open w | none |
| AL-M34 | 12:00 | `a=31` | a `firing` w | F1 open w | +opened chat 1 @12:00:30 |
| | 12:05 | The leader sees a version `save` with `notify` = step 1 `"0m"` `mail`. The alert is due at once: `a=31`. | a `firing` w | F1 open w, with its pair of `chat` | none |
| | 12:06 | `a=10` | a clear, leaves `recovered` | F1 closed w | +recovered chat 1 @12:06:30. `mail` gets no message of F1. |
| | 12:07 | `a=31` | a `firing` w | F2 open w, another id | +opened mail 1 @12:07:30 |
| AL-M35 | 12:00 | `a=31` | a `firing` w | F1 open w | +opened chat 1 @12:00:30 |
| | 12:01:30 | The leader sees a version `save` with `warning` above 40 and `critical` above 50. The alert is due at once: `a=31`. | a clear, leaves `recovered`: 31 is not above 40 | F1 closed w | +recovered chat 1 @12:02:00 |

Group 7 has the leader, the repeat, the silences and the sends. It also has two versions between two polls (AL-M45) and the destinations of a bot (AL-M46 to AL-M49). AL-M36 has the three escalation steps of group 3.

| Vector | Time | Event | Series after | Incidents after | Rows |
|---|---|---|---|---|---|
| AL-M36 | 12:00 | The leader L1 runs `a=31`. | a `firing` w | F1 open w | the three rows of AL-M12 |
| | 12:00:30 | L1 renders. | | | chat 1: sent |
| | 12:05 | L1 starts a run and loses the lock before its commit. | no change: the run writes nothing | F1 open w | none |
| | 12:05:10 | L2 leads. The alert is overdue, and L2 runs it once: `a=31`. | a `firing` w | F1 open w | none: no second `opened` row |
| | 12:10:30 | L2 renders. | | | pager 2: sent |
| | 12:30:30 | L2 renders. | | | mail 3: sent |
| AL-M37 | | Values of the vector: `fire_after` = `3m`, one pod. | | | |
| | 12:00 | `a=31` | a breach w since 12:00 | none | none |
| | 12:01 | `a=31` | a breach w | none | none |
| | 12:01:30 | The pod stops. | | | |
| | 12:04:10 | The pod starts and leads. It runs the overdue alert once, with no catch-up: `a=31`. | a `firing` w: 4 min 10 s since `breach_since` | F1 open w | +opened chat 1 @12:04:40 |
| AL-M38 | | Values of the vector: each run gives `a=31`. | | | |
| | 12:00 | `a=31` | a `firing` w | F1 open w | +opened chat 1 @12:00:30 |
| | 12:00:30 | render | | | chat 1: sent. `repeat_from` = 12:00:30. |
| | 13:00:30 | repeat timer | | | +repeat chat 1 @13:00:30: sent, `[warning] REPEAT` |
| | 14:00:30 | repeat timer | | | +repeat chat 1 @14:00:30: sent |
| AL-M39 | 12:00 | `a=31 b=35` | a, b `firing` w | F1 open w | +opened chat 1 @12:00:30 |
| | 12:10 | A silence S1: `uid` `v`, `series` `host=b`, until 14:00. | no change | F1 open w | none |
| | 12:40 | `a=10 b=35` | a clear, leaves `recovered`; b `firing` w | F1 open w | none |
| | 13:00:30 | repeat timer | | | +repeat chat 1 @13:00:30: `suppressed` (`silenced`): S1 covers b, the only series |
| | 14:00:30 | repeat timer | | | +repeat chat 1 @14:00:30: sent, `REPEAT`, `1 series:`, `- host=b: 35 (warning)` |
| AL-M40 | | Values of the vector: a `folder` silence S1 of `ops`, 12:00 to 16:00. | | | |
| | 12:00 | `a=31` | a `firing` w | F1 open w | +opened chat 1 @12:00:30 |
| | 12:00:30 | render | | | chat 1: sent: the alert is in `apps` |
| | 12:30 | The alert moves to `ops`. | no change | F1 open w | none |
| | 13:00:30 | repeat timer | | | +repeat chat 1 @13:00:30: `suppressed` (`silenced`) |
| | 13:30 | The alert moves to `apps`. | no change | F1 open w | none |
| | 14:00:30 | repeat timer | | | +repeat chat 1 @14:00:30: sent, `REPEAT` |
| AL-M41 | | Values of the vector: `every` = `10s`. | | | |
| | 12:00:00 to 12:00:50 | `a=31` | a `firing` w | F1 open w | +opened chat 1 @12:00:30; chat 1: sent |
| | 12:01:00 | `a=61` | a `firing` c | F1 open c, `level_rise` | +raised chat 1 @12:01:30 |
| | 12:01:10 | `a=31` | a `firing` w | F1 open w, `level_fall` | none |
| | 12:01:20 to 12:01:30 | `a=61` | a `firing` c | F1 open c, `level_rise` at 12:01:20 | none: the pair has a `raised` row that is `pending` (25.9 rule d) |
| | 12:01:30 | render | | | chat 1: sent, `[critical] RAISED`, `level: raised to critical` |
| AL-M42 | | Values of the vector: `every` = `10s`. | | | |
| | 12:00:00 to 12:00:50 | `a=31` | a `firing` w | F1 open w | +opened chat 1 @12:00:30; chat 1: sent |
| | 12:01:00 | `a=61` | a `firing` c | F1 open c, `level_rise` | +raised chat 1 @12:01:30 |
| | 12:01:10 to 12:01:30 | `a=31` | a `firing` w | F1 open w, `level_fall` at 12:01:10 | none |
| | 12:01:30 | render | | | chat 1 `raised`: `suppressed` (`level_fell`) |
| AL-M43 | 12:00 | `a=31` | a `firing` w | F1 open w | +opened chat 1 @12:00:30 |
| | 12:00:30 | render | | | chat 1: each attempt of 28.9 fails, and the row ends `failed` before 12:20 |
| | 12:20 | `a=10` | a clear, leaves `recovered` | F1 closed w | +recovered chat 1 @12:20:30: the pair is reached |
| | 12:20:30 | render | | | chat 1 `recovered`: `suppressed` (`never_opened`) |
| AL-M44 | | Values of the vector: a `uid` silence S1 of `v`, 12:01 to 13:00. | | | |
| | 12:00 to 12:00:30 | as AL-M01 | a `firing` w | F1 open w | chat 1: sent |
| | 12:05 | `a=10` | a clear, leaves `recovered` | F1 closed w | +recovered chat 1 @12:05:30 |
| | 12:05:30 | render | | | chat 1: sent, `RECOVERED`: no silence applies to a `recovered` row (25.13 rule 5) |
| AL-M45 | 12:00 to 12:00:30 | as AL-M01 | a `firing` w | F1 open w | chat 1: sent |
| | 12:00:40 | The API writes a version `disable`, then a version `enable` at 12:00:50. The leader polls at 12:00:55. | | | |
| | 12:00:55 | The poll applies `disable`, then `enable` (25.14). | No series row. No run record. | F1 closed: a leaves `disabled` | +recovered chat 1 @12:01:25, with `closed: alert disabled` |
| | 12:00:55 | The alert has no run record, so it is due at once: `a=31`. | a `firing` w | F2 open w, another id | +opened chat 1 @12:01:25 (F2) |
| AL-M46 | | Values of the vector: step 1 has the destinations `chat-bot`/`111` and `chat-bot`/`222`, and the text item `ops-portal`. | | | |
| | 12:00 to 12:00:30 | as AL-M01 | a `firing` w | F1 open w | 3 pairs. +opened rows with `seq` 0 for each of them. Each `opened` row has the `dest` of its pair: `111`, `222` and the empty text (25.8 rule 1). |
| | 12:00:30 | render | | | The 3 rows are sent. The request of the pair `111` goes to the channel 111, and the request of the pair `222` goes to the channel 222. |
| AL-M47 | | Values of the vector: step 1 has `chat-bot`/`111`. | | | |
| | 12:00 to 12:00:30 | as AL-M01 | a `firing` w | F1 open w | +opened @12:00:30; sent to 111 |
| | 12:02 | The API saves the alert with `chat-bot`/`222` in the place of `111`. The poll applies it at 12:02:05. | The series stay. | F1 open w, the pair `111` stays (25.14 rule 1) | none |
| | 12:05 | `a=61` | a `firing` c | F1 open c, `level_rise` | +raised `chat-bot`/`111` @12:05:30: the destination is frozen (25.8 rule 12) |
| | 12:20 | `a=10` | a clear, leaves `recovered` | F1 closed | +recovered `chat-bot`/`111`. A later incident F2 opens with the pair `chat-bot`/`222`. |
| AL-M48 | | Values of the vector: step 1 has the text item `ops-telegram`, a fixed channel with `chat_id`. The operator removes `chat_id` at 12:00:10, so the block is a bot with no lock. | | | |
| | 12:00 to 12:00:30 | as AL-M01 | a `firing` w | F1 open w | +opened @12:00:30 |
| | 12:00:30 | render | | | The row ends `failed` with `unknown_channel`, 0 attempts, `final_failure` = `true` (26.13 check 5). The pair is reached. |
| AL-M49 | | Values of the vector: step 1 has `chat-bot`/`111`. The block gets the lock `channel_id` = `999` after the open. | | | |
| | 12:00 to 12:00:30 | as AL-M01 | a `firing` w | F1 open w | +opened @12:00:30 |
| | 12:00:30 | render | | | The row keeps `dest` = `111`. The request goes to the channel 999: the lock wins (28.7 rule 10). |

### 25.18 Scenarios

**Scenario: escalation in 3 escalation steps with a silence.** The alert `disk-free` has `every` = `5m`, `fire_after` = `null`, `keep_firing_for` = `30m` and the keys of 25.17. The condition has `warning` below 15 and `critical` below 10. `notify` has step 1 `"0m"` `ops-telegram`, step 2 `"10m"` `portal-oncall` and step 3 `"30m"` `mail-data`. The hosts not named are at 15 or above. Each run that the table does not show gives the values of the row above it.

| t | Event | State | Messages |
|---|---|---|---|
| 12:00 | `host=ch-3` = 11.2, `host=ch-5` = 13 | Two series join at `warning`. The incident opens at `warning`. | Rows: `ops-telegram` at 12:00:30, `portal-oncall` at 12:10:30, `mail-data` at 12:30:30 |
| 12:00:30 | | | Step 1 to `ops-telegram`: `[warning] FIRING`, `2 series:`, `host=ch-3` (distance 3.8), then `host=ch-5` (2) |
| 12:05 | `host=ch-3` = 11.2, `host=ch-5` = 9.8, `host=ch-7` = 13.9 | `host=ch-7` joins. `host=ch-5` is `critical`, so the level rises. | One `raised` row, for `ops-telegram` only, at 12:05:30: the two other pairs are not reached. |
| 12:05:30 | | | `[critical] RAISED` to `ops-telegram` |
| 12:10:30 | | | Step 2 to `portal-oncall`: `[critical] FIRING`, `3 series:`, `host=ch-5`, `host=ch-3`, `host=ch-7` |
| 12:15 | A `uid` silence until 13:00 | No change. The line is `Step 2 of 3 sent <age> ago; a silence stops step 3.` | none |
| 12:30:30 | | Step 3 is skipped: the pair of `mail-data` is not reached. | `mail-data`: `suppressed` (`silenced`) |
| 13:00 | The silence ends. | | none |
| 13:05:30 | | | `REPEAT` to `ops-telegram` |
| 13:10:30 | | | `REPEAT` to `portal-oncall`. `mail-data` gets no `repeat` row. |
| 13:40 | Each host at 15 or above | The three series are `clearing` since 13:40. | none |
| 14:05:30 | | | `REPEAT` to `ops-telegram` |
| 14:10 | Each host at 15 or above | The series leave, and the incident closes. | `RECOVERED` to `ops-telegram` and `portal-oncall` at 14:10:30. `mail-data` gets no row. |

## 26. The state of alerting

### 26.1 What the state is and who writes it

The state of the module `alerting` is in the state database (26.1a). The module has three kinds of table.

| Kind | Tables | Written by |
|---|---|---|
| Documents | `hune_alerts`, `hune_alert_versions` | The API on any pod, through the pool, as for a dashboard (5.27). Only in the database of the PostgreSQL store. The database of `alerting.postgres` keeps them empty, and the SQLite file has no such table (26.1a, 26.1b). |
| User state | `hune_alert_silences` | The API on any pod, through the pool. The retention of the leader deletes old rows (26.9). |
| Run state | `hune_alert_runs`, `hune_alert_run_log`, `hune_alert_series`, `hune_alert_values`, `hune_alert_incidents`, `hune_alert_members`, `hune_alert_incident_channels`, `hune_alert_outbox`, `hune_alert_transitions` | The leader only, through its lock session (26.10) |

1. The leader writes all run state through one session, one transaction at a time. A session that lost its lock cannot write (the fence, 26.10).
2. The leader runs the alerts of its catalog (5.8). It keeps no copy of the state in memory between two transactions, except the schedule (26.11).
3. With PostgreSQL, the API reads the state through the pool on any pod, so a read can be a few seconds older than the leader. The pods do not talk to each other (3.16). No transaction holds a network call (26.12, 26.13).
4. With SQLite, one instance holds the file. It is the leader, and its routes write through the same writer connection as the leader (26.1b rule 12).

### 26.1a The state database

The state database is the place of the state of the module. It is a PostgreSQL database that holds the tables of the state, or a SQLite file (26.1b). A file names one place, and the table below gives it.

| Store | Keys | State database |
|---|---|---|
| `storage.postgres` | no `alerting.postgres`, no `alerting.state_path` (C41, C45) | The database of the store |
| `storage.volume`, editable | none | The SQLite file `<storage.volume.path>/.hune/state.sqlite3` |
| `storage.volume`, editable or read-only | `alerting.state_path` | The SQLite file at this path |
| `storage.volume`, editable or read-only | the block `alerting.postgres` | The PostgreSQL database of this block |
| `storage.volume`, read-only | none | Not valid (C46) |

Rules 4 to 16 below describe a PostgreSQL state database.

1. When the file has the block `storage.postgres`, the state database is the database of this store, editable or read-only. The file then has no block `alerting.postgres` (C41) and no key `alerting.state_path` (C45).
2. When the file has the block `storage.volume`, the state is in a SQLite file, or in the database of the block `alerting.postgres`. The key `alerting.state_path` and the block are exclusive (C44). A read-only volume needs one of them (C46).
3. The block `alerting.postgres` has the connection keys of `storage.postgres`, with the same names, types, ranges and checks (29.4a). It has no key of a store: no `history_keep`, `poll_interval` or `seed_path`. Its block `owner` is optional, as the block `storage.postgres.owner` is.
4. The PostgreSQL state database has the Hune schema of 5.24: one schema number and one version row. Thus the database of `alerting.postgres` has the 16 tables of schema 6. Hune writes only the state tables of 26.1 in it, and the tables of the documents stay empty.
5. The database of `alerting.postgres` is not a store. The catalog never reads it, and the page never shows it.
6. The schema work of 5.28 makes and upgrades the schema of this database. It uses the owner role: the role of `alerting.postgres.owner`, or the application role when the block `owner` is absent. No command, no Job and no init container does it (D20). The platform makes the two roles and the database (5.25). A superuser owner role makes the database when it does not exist (5.28, step 1).
7. `serve` runs this schema work in the leader loop, at step 9 of 14.12, before the first lock try. It never delays `/readyz` (26.16): the catalog serves the dashboards and the alerts while the work waits.
8. While the work waits, the module pauses with the reason `schema_waiting` (26.15). A temporary error gives `store.schema.waiting`, and the work tries again after `alerting.postgres.connect_timeout`.
9. A refusal of the work writes `store.schema.refused`, then `server.stopping` and `server.stopped`. The process stops with exit code 1, as a poll that finds a wrong schema does (5.30 rule 2).
10. After the work, the module opens the pool of the application role and runs the checks of 5.29 on it. A permanent failure stops the process as a refusal of rule 9 does.
11. The rights of the application role are the exact list of 5.25 and 26.7. The schema work gives them at each start, as for `storage.postgres`.
12. Each pod reads the version row (P32) on its lock session, at each try of 26.10 rule 3 and at each check of rule 9. A schema outside the window stops the process (5.30 rule 2). For this database, this read is the poll of 5.30.
13. `alerting.postgres.host` and `alerting.postgres.owner.host` reach the primary server directly, with no pooler (26.10 rule 5, 5.23 item 5). The pool, the lock session and the owner session use this server.
14. The versions of 5.32 apply: PostgreSQL 15, 16, 17 and 18. The rules of 5.25 apply to the two roles: no power, `scram-sha-256`, and channel binding for the owner session with `verify-full`.
15. No command other than `serve` opens the database of `alerting.postgres` or the SQLite file (29.12). The tools never carry the state (22.20 rule 11).
16. One state database serves one deployment. Two deployments on one database share one leader lock and mix the state of their alerts (T190).

These are the reasons:

- One schema gives one schema work, one lint, one list of rights and one set of fingerprints. A schema of the state alone would be a second concept.
- The block repeats the keys of `storage.postgres` and names no other block. A source block `postgres "<id>"` cannot hold the state: its role only reads (8a), and each panel with `source.query` can read its tables. A store block holds the documents of the instance, and the state database holds none that the page shows.
- The schema work in the leader loop keeps the rule of 26.16: the state of the alerts never stops the dashboards.

### 26.1b The SQLite state file

A volume keeps the state of the alerts in one SQLite file. The file holds the state tables of 26.3, 26.3a and 26.3b. It holds no alert document, because the alert documents of a volume are files (22.10). Only `serve` opens it.

1. A volume with no key `alerting.state_path` keeps the file at `<storage.volume.path>/.hune/state.sqlite3`. This name is fixed. `print-config` shows the path with the source `default`.
2. With the key `alerting.state_path`, the file is at this absolute path, and `print-config` shows the source `file`. The parent directory MUST exist, and the path MUST NOT be a directory (C48). Hune never makes the parent directory.
3. The key `alerting.state_path` is necessary with a read-only volume, unless the block `alerting.postgres` exists (C46). With a read-only volume, the path MUST be outside the volume (C47), because the volume can be a read-only mount. The key and the block are exclusive (C44). The key is not permitted with `storage.postgres` (C45).
4. The default file is in the volume, so `git clean` or a restore of the volume removes it. The state is then empty: the silences are lost. An open incident opens again at the next breach. To keep the state across such a change, set `alerting.state_path` outside the volume. `print-config` shows the resolved path.
5. The binary holds SQLite 3.54.1 as C source in `vendor/libsqlite3-sys` (the crate `libsqlite3-sys` 0.40.0, with `rusqlite` 0.43.0). The authors put this source in the public domain. The build links it static and reads no environment variable. It uses no system library, no `pkg-config` and no `bindgen`. The binary grows by about 1.2 MB.
6. The compile options are fixed. They give serialized threads (`SQLITE_THREADSAFE=1`), no loadable extension, no shared cache, no deprecated interface and no TCL variable. They also set `SQLITE_DQS=0`, foreign keys on, `SQLITE_TRUSTED_SCHEMA=0`, `SQLITE_DEFAULT_SYNCHRONOUS=2` and `SQLITE_DEFAULT_WAL_SYNCHRONOUS=2`. Last, they set `SQLITE_TEMP_STORE=3`, `SQLITE_ENABLE_API_ARMOR`, `SQLITE_LIKE_DOESNT_MATCH_BLOBS` and `SQLITE_DEFAULT_MEMSTATUS=0`. The option `SQLITE_TEMP_STORE=3` means that SQLite makes no temporary file.
7. The file uses the journal mode WAL and `synchronous = FULL`, so a commit that returned survives a power loss. The outbox needs this (26.13). The file has the mode 0600, and `trusted_schema` is off. The open never uses a URI: a path that starts with `file:` is a file name. The `busy_timeout` is 0, so a busy database gives an error.
8. Rule R4 of 3.4 holds: only the module `hune-store/src/sqlite/` writes the file and its sidecar files `-wal`, `-shm` and `.lock`.
9. The schema has six steps, with the numbers of the PostgreSQL steps (26.3, 26.3a, 26.3b). Step 1 makes `hune_meta`, step 2 has a comment only, and step 3 adds `min_reader`. The file has no table of documents. Step 4 makes the ten state tables of 26.3, which are the twelve tables without `hune_alerts` and `hune_alert_versions`. Step 5 makes `hune_alert_channel_targets`, and step 6 drops it (26.3a, 26.3b).

   Step 6 adds the destination to the pairs and the outbox rows. SQLite cannot change a key, so step 6 makes two new tables, copies the rows, drops the old tables and renames the new ones (26.3b). The files are `crates/hune-store/schema/sqlite/step-0001.sql` to `step-0006.sql`.
10. The schema number is 6 and the lowest reader number is 6, as for PostgreSQL. The file has `application_id` 0x48554E45 and `user_version` equal to the version of `hune_meta`. A new file gets each step in one transaction, and a file with a lower number gets the steps that it lacks in one transaction. A file that is not a state file of Hune, or that has a schema outside the window, stops the start with the code `alert_state.schema.refused`. A new file gets `auto_vacuum = INCREMENTAL`.
11. The names of the tables and columns are those of 26.3, 26.3a and 26.3b, and the forms of the values differ. A time is an INTEGER of microseconds since 1970. An id is lower-case TEXT of 36 characters with a GLOB check. A boolean is 0 or 1 with a CHECK, and a real number refuses the infinities. Each table is STRICT, and a table with a composite key is also WITHOUT ROWID. A regular expression CHECK of 26.3 is a GLOB, length or `instr` CHECK of the same rule.
12. The file has one writer connection behind an async gate, and `READERS` = 2 reader connections. The leader transaction holds the gate from its begin to its commit or drop. A write of a route waits for the gate. A reader reads a snapshot, so a slow chart query never blocks the leader.
13. The bounds are constants, not keys (29.1): `STATEMENT_TIMEOUT` 10 s, `MAINTENANCE_TIMEOUT` 60 s, `VACUUM_PAGES` 4096 and `READERS` 2. A watchdog thread interrupts a statement that runs past its bound, with the interrupt handle of SQLite. The code has no `unsafe` block for this.
14. An error of SQLite maps to an error of PostgreSQL: a constraint error gives SQLSTATE `23000`. A busy or locked database gives `40001`, and an interrupt gives `57014`. Neither breaks the session. These faults break the session (26.15). They are an I/O error, a full disk, a damaged file, a foreign file, a read-only file and a file that cannot open. A text names the table and the column, and never a value.
15. The lock is the file `<path>.lock` with the mode 0600. Hune holds `flock(LOCK_EX | LOCK_NB)` on it for the life of the process, and writes the pid and the time in it. A second process stops at start with the code `alert_state.sqlite.locked`. The message names `alerting.state_path`, or `storage.volume.path` for the default file.
16. At each check of the session (`LEADER_CHECK`), Hune reads the writer. It also checks that the lock file and the database file are the files that it opened. A removed or replaced file breaks the session. A file system with no `flock` gives the event `store.lock_unsupported`, and the start continues. A network file system is not supported, because WAL needs shared memory on a local file system.
17. A SQLite instance is always the leader. It has no election and no lock session. The watchdog of 26.10 rule 12 has no connection to cut. When the scheduler or the dispatcher has no complete tick for `LEADER_STUCK`, it writes the event `alerting.leader.stuck` with the fields `instance`, `backend` and `stuck_ms`. It then ends the process, and a supervisor MUST restart it.
18. After each retention tick (26.9), Hune runs `incremental_vacuum(4096)` and then `wal_checkpoint(TRUNCATE)`. Version 0.10.0 has no command for a backup. To make a backup, stop Hune and copy the file. A copy of the file while Hune runs is not a backup.
19. One Hune process holds a volume, editable or read-only (5.16). A second `serve` on the same volume stops at start. An editable volume holds the lock `.hune/lock`, and a read-only volume holds a lock on its root directory (5.16). A tool never takes the lock. Several replicas need PostgreSQL.
20. The metric `hune_alert_state_backend{backend}` tells the backend of the state: `postgres` or `sqlite` (26.20).

### 26.2 Constants of the module

These values are constants, not keys. The budgets of a run are keys (29.4).

| Constant | Value | Use |
|---|---|---|
| `LEADER_LOCK_KEY` | 8532464671393841155 | The key of the session lock of the leader (26.10). It is the key of the schema work plus 2 (5.26). |
| `LEADER_RETRY` | 5 s | The period at which a follower tries to take the lock (26.10 rule 3) |
| `LEADER_CHECK` | 5 s | The period of the check of the lock session, which has a deadline of 5 s (26.10 rule 9) |
| `LEADER_STUCK` | 30 s | The time with no complete tick after which the leader gives up the lock (26.10 rule 12) |
| `LEADER_REFUSED_WAIT` | 60 s | The wait after a refused check of the lock (26.10 rule 4) |
| `SCHEDULER_TICK` | 1 s | The period at which the scheduler looks for alerts that are due (26.11) |
| `DISPATCH_TICK` | 1 s | The period at which the dispatcher looks for rows that are due (26.13) |
| `DISPATCH_BATCH` | 64 rows | The most rows that one tick of the dispatcher reads, and the most `repeat` rows that one tick makes |
| `SEND_CONCURRENCY` | 8 | The most sends at one time. One pair has one send at one time. |
| `NOTIFY_MAX_ATTEMPTS` | 6 | The most attempts for one row (28.9) |
| `NOTIFY_BACKOFF` | 10 s, 30 s, 60 s, 120 s, 300 s | The waits after the attempts 1 to 5 (28.9) |
| `CHANNEL_RESPONSE_MAX` | 65,536 bytes | The most bytes that Hune reads from the answer of a channel (28.2) |
| `TEST_MIN_SPACING` | 10 s | The least time between two accepted tests of one channel on one pod (28.10) |
| `DISCOVERY_MAX_GUILDS` | 100 guilds | The most guilds of a bot that the discovery of 28.7 accepts |
| `DISCOVERY_MAX_CHANNELS` | 1,000 channels | The most channels that the discovery keeps, all guilds together. A category counts when it holds a kept channel, and the channels of the category count each one (28.7). |
| `DISCOVERY_RESPONSE_MAX` | 2,097,152 bytes | The most bytes that Hune reads from one answer of Discord or of Telegram in the discovery (28.6, 28.7) |
| `DISCOVERY_BUDGET` | 30 s | The longest time of one discovery, all its requests together (28.6, 28.7) |
| `DISCOVERY_RETRY_AFTER_MAX` | 60 s | The largest `Retry-After` that the routes of the targets give for a `429` of Discord or of Telegram (28.6, 28.7) |
| `DISCOVERY_MIN_SPACING` | 5 s | The least time between two accepted reads of the targets of one channel on one pod (28.6, 28.7) |
| `DISCOVERY_MAX_CHATS` | 200 chats | The most chats that the list of a Telegram bot keeps (28.6) |
| `UPDATES_WINDOW` | 24 h | The age of the updates that the list of a Telegram bot reads. It is the time for which the Bot API keeps an update (28.6). |
| `FIND_MIN_SPACING` | 2 s | The least time between two accepted finds of a chat for one channel on one pod (28.6, 30.17) |
| `FIND_QUERY_MAX` | 64 characters | The most characters of the text of a find (30.17) |
| `MAX_USED_BY` | 50 items | The most items of `used_by` for one channel in the list of channels (30.17) |
| `MAX_IN_FLIGHT` | 4 | The most queries of one run, or of one dry run, in flight at one time (24.3) |
| `MAX_SERIES_ROWS_FACTOR` | 4 | The bound of the series rows of one alert, in units of `alerting.max_series` (25.2 rule 9) |
| `MAX_SERIES_KEY_BYTES` | 512 | The most bytes of one series key (24.6) |
| `WRITE_RETRY` | 1 | The repeats of a state transaction that fails on a session that stays usable (26.12) |
| `WRITE_BATCH_ROWS` | 1,000 rows | The most rows of one statement of a state transaction. The rows of one table that follow each other in the writes go in one statement (26.12). |
| `RETENTION_PERIOD` | 60 s | The period of the retention task (26.9) |
| `RETENTION_BATCH_ROWS` | 1,000 rows | The rows of one delete batch of a rule of 26.9, except the incidents |
| `RETENTION_BATCH_INCIDENTS` | 100 incidents | The closed incidents of one delete batch, with their child rows |
| `MAX_PAIR_REPEAT_ROWS` | 10 | The ended `repeat` rows that a pair of an open incident keeps (26.9). The history of an incident shows the newest repeats (30.15). |
| `MAX_REASON_CHARS` | 200 | The most characters of a reason text (24.12, 26.4 rule 8) |

Hune reads the time through one `Clock` with two reads.

1. `wall()` gives a `UtcMillis` (5.2). Hune uses it for the start time of a run and for each time that it stores: `due_at`, `next_run_at`, `run_at`, `opened_at`, `joined_at`, `created_at`, `repeat_from`, `finished_at` and the times of a silence. Hune compares each due time with `wall()`: `next_run_at`, `due_at`, and `repeat_from` plus `alerting.repeat_interval`. Thus the waits of `every`, `after`, `alerting.group_window`, `NOTIFY_BACKOFF` and `alerting.repeat_interval` follow `wall()`.
2. `mono()` never goes back and has no relation to the date. It measures the deadlines, `alerting.max_evaluation_time`, the durations, the `LEADER_*` periods, `TEST_MIN_SPACING`, `DISCOVERY_MIN_SPACING`, `FIND_MIN_SPACING` and the ticks.
3. A change of the system clock changes `wall()` and never changes a duration that `mono()` measures. A step forward makes the due times come early. A step back delays them by the step. 26.11 rule 9 and 26.13 rule 10 bound the delay of `next_run_at` and of `due_at`, but not of `repeat_from`. The test build uses a test hook for both reads, as the hooks of 5.33 item 3.

### 26.3 The DDL of schema step 4

The step is the file `crates/hune-store/schema/step-0004.sql`. The file `base.sql` holds the same statements after those of step 3. Its first line is `-- The Hune schema, version 4, for an empty database.` The SQL is in the form of 5.24, byte for byte. The SQLite file has its own text of this step, with the same names (26.1b rule 9).

```sql
-- Step 4 of the Hune schema: the alerting module. Two tables for the alert documents and ten
-- tables for the state. Hune makes every id of a state table (UUID version 7).
CREATE TABLE public.hune_alerts (
    uid            text        PRIMARY KEY CHECK (uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    folder_id      text        NOT NULL CHECK (folder_id ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    version        bigint      NOT NULL CHECK (version >= 1),
    etag           text        NOT NULL CHECK (etag ~ '^[0-9a-f]{64}$'),
    format_version integer     NOT NULL CHECK (format_version >= 1),
    title          text        NOT NULL CHECK (char_length(title) BETWEEN 1 AND 128),
    document       text        NOT NULL CHECK (octet_length(document) <= 1048576),
    updated_at     timestamptz NOT NULL,
    updated_by     text        NOT NULL CHECK (char_length(updated_by) BETWEEN 1 AND 256)
);

CREATE TABLE public.hune_alert_versions (
    uid        text        NOT NULL CHECK (uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    version    bigint      NOT NULL CHECK (version >= 1),
    kind       text        NOT NULL CHECK (kind IN ('create', 'save', 'restore', 'move',
                                                    'delete', 'enable', 'disable')),
    folder_id  text        NOT NULL CHECK (folder_id ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    document   text        CHECK (octet_length(document) <= 1048576),
    etag       text        CHECK (etag ~ '^[0-9a-f]{64}$'),
    saved_at   timestamptz NOT NULL,
    saved_by   text        NOT NULL CHECK (char_length(saved_by) BETWEEN 1 AND 256),
    message    text        NOT NULL CHECK (char_length(message) <= 500),
    save_id    uuid,
    PRIMARY KEY (uid, version),
    UNIQUE (uid, save_id),
    CHECK ((kind = 'delete') = (document IS NULL)),
    CHECK ((kind = 'delete') = (etag IS NULL))
);

CREATE TABLE public.hune_alert_runs (
    uid             text        PRIMARY KEY CHECK (uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    etag            text        NOT NULL CHECK (etag ~ '^[0-9a-f]{64}$'),
    last_run_at     timestamptz NOT NULL,
    duration_ms     integer     NOT NULL CHECK (duration_ms BETWEEN 0 AND 86400000),
    class           text        NOT NULL CHECK (class IN ('decided', 'no_data', 'error', 'not_run')),
    code            text        CHECK (code ~ '^[a-z][a-z0-9_]{0,63}$'),
    ref             text        CHECK (ref ~ '^[A-Za-z][A-Za-z0-9_]{0,15}$'),
    reason          text        CHECK (octet_length(reason) <= 256 AND reason ~ '^[ -~]+$'),
    effect          text        NOT NULL CHECK (effect IN ('decided', 'error', 'firing', 'ok',
                                                           'keep_state', 'not_run')),
    last_decided_at timestamptz,
    failing_since   timestamptz,
    items           integer     CHECK (items BETWEEN 0 AND 1000000),
    in_breach       integer     NOT NULL CHECK (in_breach BETWEEN 0 AND 1000000),
    firing          integer     NOT NULL CHECK (firing BETWEEN 0 AND 1000000),
    clearing        integer     NOT NULL CHECK (clearing BETWEEN 0 AND 1000000),
    worst_key       text        CHECK (octet_length(worst_key) <= 512),
    worst_value     double precision CHECK (worst_value NOT IN ('NaN', 'Infinity', '-Infinity')),
    worst_level     text        CHECK (worst_level IN ('info', 'warning', 'critical')),
    next_run_at     timestamptz NOT NULL,
    instance        uuid        NOT NULL,
    CHECK ((class = 'decided') = (code IS NULL)),
    CHECK ((class = 'decided') = (reason IS NULL)),
    CHECK ((class = 'decided') = (effect = 'decided')),
    CHECK ((class = 'not_run') = (effect = 'not_run')),
    CHECK (class <> 'no_data' OR code = 'no_data'),
    CHECK (ref IS NULL OR code IS NOT NULL),
    CHECK (class <> 'decided' OR failing_since IS NULL),
    CHECK (class NOT IN ('no_data', 'error') OR failing_since IS NOT NULL),
    CHECK ((last_decided_at IS NULL) = (items IS NULL)),
    CHECK (worst_key IS NULL OR last_decided_at IS NOT NULL),
    CHECK ((worst_key IS NULL) = (worst_value IS NULL)),
    CHECK (worst_level IS NULL OR worst_key IS NOT NULL),
    CHECK (worst_key IS NULL OR worst_key = '' OR strpos(worst_key, '=') > 0)
);

CREATE TABLE public.hune_alert_run_log (
    uid         text        NOT NULL CHECK (uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    run_at      timestamptz NOT NULL,
    duration_ms integer     NOT NULL CHECK (duration_ms BETWEEN 0 AND 86400000),
    class       text        NOT NULL CHECK (class IN ('decided', 'no_data', 'error', 'not_run')),
    code        text        CHECK (code ~ '^[a-z][a-z0-9_]{0,63}$'),
    ref         text        CHECK (ref ~ '^[A-Za-z][A-Za-z0-9_]{0,15}$'),
    effect      text        NOT NULL CHECK (effect IN ('decided', 'error', 'firing', 'ok',
                                                       'keep_state', 'not_run')),
    PRIMARY KEY (uid, run_at),
    CHECK ((class = 'decided') = (code IS NULL)),
    CHECK ((class = 'decided') = (effect = 'decided')),
    CHECK ((class = 'not_run') = (effect = 'not_run')),
    CHECK (class <> 'no_data' OR code = 'no_data'),
    CHECK (ref IS NULL OR code IS NOT NULL)
);
CREATE INDEX hune_alert_run_log_run_at ON public.hune_alert_run_log (run_at);

CREATE TABLE public.hune_alert_series (
    uid          text             NOT NULL CHECK (uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    kind         text             NOT NULL CHECK (kind IN ('firing', 'error')),
    series_key   text             NOT NULL CHECK (octet_length(series_key) <= 512),
    state        text             NOT NULL CHECK (state IN ('breach', 'firing', 'clearing')),
    level        text             NOT NULL CHECK (level IN ('info', 'warning', 'critical')),
    breach_since timestamptz      NOT NULL,
    clear_since  timestamptz,
    last_value   double precision CHECK (last_value NOT IN ('NaN', 'Infinity', '-Infinity')),
    last_code    text             CHECK (last_code ~ '^[a-z][a-z0-9_]{0,63}$'),
    last_ref     text             CHECK (last_ref ~ '^[A-Za-z][A-Za-z0-9_]{0,15}$'),
    last_reason  text             CHECK (octet_length(last_reason) <= 256 AND last_reason ~ '^[ -~]+$'),
    PRIMARY KEY (uid, kind, series_key),
    CHECK (series_key IN ('', 'run') OR strpos(series_key, '=') > 0),
    CHECK ((kind = 'error') = (series_key = 'run')),
    CHECK ((state = 'clearing') = (clear_since IS NOT NULL)),
    CHECK (clear_since IS NULL OR clear_since >= breach_since),
    CHECK (kind = 'firing' OR last_value IS NULL),
    CHECK ((kind = 'error') = (last_code IS NOT NULL)),
    CHECK ((last_code IS NULL) = (last_reason IS NULL)),
    CHECK (last_ref IS NULL OR last_code IS NOT NULL)
);

CREATE TABLE public.hune_alert_values (
    uid         text             NOT NULL CHECK (uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    run_at      timestamptz      NOT NULL,
    series_key  text             NOT NULL CHECK (octet_length(series_key) <= 512),
    input_value double precision NOT NULL CHECK (input_value NOT IN ('NaN', 'Infinity', '-Infinity')),
    level       text             CHECK (level IN ('info', 'warning', 'critical')),
    PRIMARY KEY (uid, run_at, series_key),
    CHECK (series_key = '' OR strpos(series_key, '=') > 0)
);
CREATE INDEX hune_alert_values_run_at ON public.hune_alert_values (run_at);

CREATE TABLE public.hune_alert_incidents (
    id           uuid        PRIMARY KEY,
    uid          text        NOT NULL CHECK (uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    kind         text        NOT NULL CHECK (kind IN ('firing', 'error')),
    level        text        NOT NULL CHECK (level IN ('info', 'warning', 'critical')),
    opened_at    timestamptz NOT NULL,
    closed_at    timestamptz,
    open_key     text        UNIQUE,
    CHECK ((closed_at IS NULL) = (open_key IS NOT NULL)),
    CHECK (closed_at IS NULL OR closed_at >= opened_at),
    CHECK (open_key IS NULL OR open_key = uid || '|' || kind)
);
CREATE INDEX hune_alert_incidents_uid ON public.hune_alert_incidents (uid, opened_at);
CREATE INDEX hune_alert_incidents_opened ON public.hune_alert_incidents (opened_at);
CREATE INDEX hune_alert_incidents_closed ON public.hune_alert_incidents (closed_at);

CREATE TABLE public.hune_alert_members (
    incident_id   uuid             NOT NULL REFERENCES public.hune_alert_incidents (id) ON DELETE RESTRICT,
    series_key    text             NOT NULL CHECK (octet_length(series_key) <= 512),
    level         text             NOT NULL CHECK (level IN ('info', 'warning', 'critical')),
    last_value    double precision CHECK (last_value NOT IN ('NaN', 'Infinity', '-Infinity')),
    last_code     text             CHECK (last_code ~ '^[a-z][a-z0-9_]{0,63}$'),
    last_ref      text             CHECK (last_ref ~ '^[A-Za-z][A-Za-z0-9_]{0,15}$'),
    last_reason   text             CHECK (octet_length(last_reason) <= 256 AND last_reason ~ '^[ -~]+$'),
    joined_at     timestamptz      NOT NULL,
    left_at       timestamptz,
    leave_reason  text             CHECK (leave_reason IN ('recovered', 'disabled', 'deleted')),
    PRIMARY KEY (incident_id, series_key),
    CHECK (series_key IN ('', 'run') OR strpos(series_key, '=') > 0),
    CHECK ((series_key = 'run') = (last_code IS NOT NULL)),
    CHECK (series_key <> 'run' OR last_value IS NULL),
    CHECK ((last_code IS NULL) = (last_reason IS NULL)),
    CHECK (last_ref IS NULL OR last_code IS NOT NULL),
    CHECK ((left_at IS NULL) = (leave_reason IS NULL)),
    CHECK (left_at IS NULL OR left_at >= joined_at)
);

CREATE TABLE public.hune_alert_incident_channels (
    incident_id uuid        NOT NULL REFERENCES public.hune_alert_incidents (id) ON DELETE RESTRICT,
    channel     text        NOT NULL CHECK (channel ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    step        integer     NOT NULL CHECK (step BETWEEN 1 AND 4),
    created_at  timestamptz NOT NULL,
    repeat_from timestamptz,
    next_seq    integer     NOT NULL CHECK (next_seq BETWEEN 1 AND 2147483647),
    PRIMARY KEY (incident_id, channel)
);

CREATE TABLE public.hune_alert_outbox (
    id              uuid        PRIMARY KEY,
    incident_id     uuid        NOT NULL,
    channel         text        NOT NULL CHECK (channel ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    seq             integer     NOT NULL CHECK (seq BETWEEN 0 AND 2147483646),
    kind            text        NOT NULL CHECK (kind IN ('opened', 'raised', 'repeat', 'recovered')),
    step            integer     NOT NULL CHECK (step BETWEEN 1 AND 4),
    level           text        NOT NULL CHECK (level IN ('info', 'warning', 'critical')),
    word            text        CHECK (word IN ('FIRING', 'ERROR', 'RAISED', 'REPEAT', 'RECOVERED')),
    status          text        NOT NULL CHECK (status IN ('pending', 'sent', 'failed',
                                                           'cancelled', 'suppressed')),
    created_at      timestamptz NOT NULL,
    due_at          timestamptz NOT NULL,
    attempts        integer     NOT NULL CHECK (attempts BETWEEN 0 AND 6),
    first_attempt_at timestamptz,
    last_attempt_at timestamptz,
    last_status     integer     CHECK (last_status BETWEEN 100 AND 599),
    remote_code     text        CHECK (remote_code ~ '^([a-z][a-z0-9_]{0,63}|[1-9][0-9]{0,5}|[245][.][0-9]{1,3}[.][0-9]{1,3})$'),
    final_failure   boolean     NOT NULL,
    targets         integer     CHECK (targets BETWEEN 0 AND 1000000),
    detail          text        CHECK (detail ~ '^[a-z][a-z0-9_]{0,63}$'),
    body            text        CHECK (octet_length(body) <= 1048576),
    finished_at     timestamptz,
    UNIQUE (incident_id, channel, seq),
    FOREIGN KEY (incident_id, channel)
        REFERENCES public.hune_alert_incident_channels (incident_id, channel) ON DELETE RESTRICT,
    CHECK ((kind = 'opened') = (seq = 0)),
    CHECK ((status = 'pending') = (finished_at IS NULL)),
    CHECK ((attempts = 0) = (first_attempt_at IS NULL)),
    CHECK ((attempts = 0) = (last_attempt_at IS NULL)),
    CHECK (first_attempt_at IS NULL OR first_attempt_at <= last_attempt_at),
    CHECK ((attempts = 0) = (body IS NULL)),
    CHECK ((body IS NULL) = (word IS NULL)),
    CHECK (word IS NULL OR (kind = 'opened' AND word IN ('FIRING', 'ERROR'))
           OR (kind = 'raised' AND word = 'RAISED') OR (kind = 'recovered' AND word = 'RECOVERED')
           OR (kind = 'repeat' AND word IN ('REPEAT', 'FIRING', 'ERROR'))),
    CHECK (status <> 'sent' OR attempts >= 1),
    CHECK (status NOT IN ('failed', 'cancelled', 'suppressed') OR detail IS NOT NULL),
    CHECK (NOT final_failure OR status = 'failed'),
    CHECK (remote_code IS NULL OR attempts >= 1),
    CHECK (targets IS NULL OR status = 'sent')
);
CREATE INDEX hune_alert_outbox_due ON public.hune_alert_outbox (status, due_at);
CREATE INDEX hune_alert_outbox_channel ON public.hune_alert_outbox (channel, finished_at);

CREATE TABLE public.hune_alert_transitions (
    id          uuid        PRIMARY KEY,
    incident_id uuid        NOT NULL REFERENCES public.hune_alert_incidents (id) ON DELETE RESTRICT,
    happened_at timestamptz NOT NULL,
    kind        text        NOT NULL CHECK (kind IN ('incident_open', 'incident_close', 'join', 'leave',
                                                     'level_rise', 'level_fall', 'message_created',
                                                     'message_sent', 'message_failed', 'message_cancelled',
                                                     'message_suppressed')),
    series_key  text        CHECK (octet_length(series_key) <= 512),
    channel     text        CHECK (channel ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    message_id  uuid,
    detail      text        CHECK (detail ~ '^[a-z][a-z0-9_]{0,63}$'),
    CHECK (series_key IS NULL OR series_key IN ('', 'run') OR strpos(series_key, '=') > 0),
    CHECK ((kind IN ('join', 'leave')) = (series_key IS NOT NULL)),
    CHECK ((kind IN ('message_created', 'message_sent', 'message_failed', 'message_cancelled',
                     'message_suppressed')) = (channel IS NOT NULL)),
    CHECK ((channel IS NULL) = (message_id IS NULL)),
    CHECK ((kind IN ('leave', 'level_rise', 'level_fall', 'message_created', 'message_failed',
                     'message_cancelled', 'message_suppressed')) = (detail IS NOT NULL))
);
CREATE INDEX hune_alert_transitions_incident ON public.hune_alert_transitions (incident_id, happened_at);
CREATE INDEX hune_alert_transitions_happened ON public.hune_alert_transitions (happened_at);

CREATE TABLE public.hune_alert_silences (
    id           uuid        PRIMARY KEY,
    uid          text        CHECK (uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    folder_id    text        CHECK (folder_id ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    series_key   text        CHECK (octet_length(series_key) <= 512),
    starts_at    timestamptz NOT NULL,
    ends_at      timestamptz NOT NULL,
    note         text        NOT NULL CHECK (char_length(note) BETWEEN 1 AND 500),
    created_by   text        NOT NULL CHECK (char_length(created_by) BETWEEN 1 AND 256),
    created_at   timestamptz NOT NULL,
    cancelled_at timestamptz,
    cancelled_by text        CHECK (char_length(cancelled_by) BETWEEN 1 AND 256),
    CHECK ((uid IS NULL) <> (folder_id IS NULL)),
    CHECK (series_key IS NULL OR uid IS NOT NULL),
    CHECK (series_key IS NULL OR series_key = '' OR strpos(series_key, '=') > 0),
    CHECK (ends_at > starts_at),
    CHECK ((cancelled_at IS NULL) = (cancelled_by IS NULL)),
    CHECK (cancelled_at IS NULL OR cancelled_at >= created_at)
);
CREATE INDEX hune_alert_silences_uid ON public.hune_alert_silences (uid);
CREATE INDEX hune_alert_silences_folder ON public.hune_alert_silences (folder_id);
CREATE INDEX hune_alert_silences_ends ON public.hune_alert_silences (ends_at);
```

### 26.3a The DDL of schema step 5

The step is the file `crates/hune-store/schema/step-0005.sql`. The file `base.sql` holds the same statements after those of step 4. Its first line is `-- The Hune schema, version 5, for an empty database.` The SQL is in the form of 5.24, byte for byte. Version 0.11.0 keeps this step as it is, because a released step is never edited (5.24 item 10). Step 6 drops the table (26.3b). The SQLite file has its own text of this step (26.1b rule 9).

```sql
-- Step 5 of the Hune schema: the Discord channel that a person chooses in the page. One row for each
-- channel of the configuration. Hune writes the row; the file of the configuration can fix the channel instead.
CREATE TABLE public.hune_alert_channel_targets (
    channel      text        PRIMARY KEY CHECK (channel ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    target_id    text        NOT NULL CHECK (target_id ~ '^[0-9]{1,20}$'),
    target_label text        NOT NULL CHECK (char_length(target_label) BETWEEN 1 AND 256),
    changed_by   text        NOT NULL CHECK (char_length(changed_by) BETWEEN 1 AND 256),
    changed_at   timestamptz NOT NULL
);
```

1. No code of 0.11.0 reads or writes the table, because the destination is in the alert (D189, 28.7). Step 6 drops it (D196).
2. The rows of the table are a choice that a person made with `PUT /api/channels/{name}/target` in 0.9.10 to 0.10.1. The drop deletes them. Hune keeps no copy and moves no row into an alert. A person who wants a send to such a channel writes it as a destination in an alert (22.2).
3. The rights, the fingerprint and the plan of the table exist for the schemas 5 only. The schema 6 has no such table (26.7, 26.8).
4. The route is removed (30.17). The release notes tell the operator that the step deletes the rows. They also say that each pod of schema 5 must stop before the step, and that K becomes 6 (26.17 rule 13).

### 26.3b The DDL of schema step 6

The step is the file `crates/hune-store/schema/step-0006.sql`. The file `base.sql` holds the result of the steps 5 and 6: the changes of step 6, and no table `hune_alert_channel_targets`. Its first line is `-- The Hune schema, version 6, for an empty database.` The SQL is in the form of 5.24, byte for byte. The SQLite file has its own text of this step (26.1b rule 9).

```sql
-- Step 6 of the Hune schema: the destination of a message. A pair and an outbox row hold the destination
-- that the alert chose, as a Discord channel id or a Telegram chat id. The empty text means "no destination":
-- the pair of a fixed channel. The key of a pair gets the destination. The table of the choice of a Discord
-- channel is dropped: no code reads it, because the destination is in the alert.
ALTER TABLE public.hune_alert_incident_channels ADD COLUMN dest text NOT NULL DEFAULT '';
ALTER TABLE public.hune_alert_incident_channels ADD COLUMN dest_label text;
ALTER TABLE public.hune_alert_outbox ADD COLUMN dest text NOT NULL DEFAULT '';

ALTER TABLE public.hune_alert_outbox DROP CONSTRAINT hune_alert_outbox_incident_id_channel_fkey;
ALTER TABLE public.hune_alert_outbox DROP CONSTRAINT hune_alert_outbox_incident_id_channel_seq_key;
ALTER TABLE public.hune_alert_incident_channels DROP CONSTRAINT hune_alert_incident_channels_pkey;

ALTER TABLE public.hune_alert_incident_channels
    ADD CONSTRAINT hune_alert_incident_channels_pkey PRIMARY KEY (incident_id, channel, dest);
ALTER TABLE public.hune_alert_incident_channels
    ADD CONSTRAINT hune_alert_incident_channels_dest_check CHECK (dest ~ '^(-?[0-9]{1,20})?$');
ALTER TABLE public.hune_alert_incident_channels
    ADD CONSTRAINT hune_alert_incident_channels_dest_label_check
    CHECK (dest_label IS NULL OR (dest <> '' AND char_length(dest_label) BETWEEN 1 AND 100));
ALTER TABLE public.hune_alert_outbox
    ADD CONSTRAINT hune_alert_outbox_dest_check CHECK (dest ~ '^(-?[0-9]{1,20})?$');
ALTER TABLE public.hune_alert_outbox
    ADD CONSTRAINT hune_alert_outbox_incident_id_channel_dest_seq_key UNIQUE (incident_id, channel, dest, seq);
ALTER TABLE public.hune_alert_outbox
    ADD CONSTRAINT hune_alert_outbox_incident_id_channel_dest_fkey FOREIGN KEY (incident_id, channel, dest)
    REFERENCES public.hune_alert_incident_channels (incident_id, channel, dest) ON DELETE RESTRICT;

DROP TABLE public.hune_alert_channel_targets;
```

1. A pair and an outbox row get the column `dest`. Its value is the empty text, or the id of a Discord channel or of a Telegram chat. A Telegram chat id can start with `-`.
2. `dest` is empty for a pair of a fixed channel. `dest` is not empty for a pair of a destination (22.2). So the pair is the triple (incident, channel, `dest`), and a bot can have several pairs in one incident.
3. The column `dest` of an outbox row is the column `dest` of its pair. The foreign key makes sure of this. It freezes the destination when the incident opens: a later change of the alert never changes it (25.8 rule 9, D191).
4. `dest_label` is the label of the destination at the open. It is for readers: the history of the incident shows it (30.15). Hune never sends to it. It is null when `dest` is empty.
5. Each row of schema 5 gets `dest` = the empty text, so the rows of a release before 0.11.0 stay valid. On the tables of the pairs, the DML of schema 5 stays valid. An old `INSERT` with no `dest` writes the empty text. An old `UPDATE` of the pair by `incident_id` and `channel` changes the one pair of that name. But step 6 drops a table that schema 5 reads, so K becomes 6 (5.24 item 12, 26.17 rule 13).
6. The step is not an expand-only step: it drops and makes the keys of two tables, and it drops one table. The key change is non-lossy, because a wider key accepts each row of the narrower key. The drop deletes the rows of the table (26.3a rule 2). This is the one decided loss of data (5.24 item 10, D196). The lint S4 has one exception, for step 6 (26.5). The step names two tables that the application uses, so it takes a lock on each of them (5.24 item 13, 26.17 rule 11).
7. Each statement is an `ALTER TABLE` of a table of step 4, or the `DROP TABLE` of the table of step 5. The constraint names are those that PostgreSQL gave at step 4. The fingerprint of schema 6 holds the new names. The plan of the binary lists the two new columns and no longer lists the dropped table.
8. The SQLite text of the step makes the two tables again, because SQLite cannot drop a key. It also drops the table of step 5. The runner turns the foreign keys off for the step, runs the step in one transaction, then runs `PRAGMA foreign_key_check` and turns the foreign keys on. A row in the result of the check stops the start (26.1b rule 10).

The SQLite text:

```sql
-- Step 6 of the SQLite state schema: the destination of a message. The runner turns foreign keys off for
-- this step and checks them after it (PRAGMA foreign_key_check). A time is an integer: microseconds since 1970.
CREATE TABLE hune_alert_incident_channels_new (
    incident_id TEXT    NOT NULL REFERENCES hune_alert_incidents (id) ON DELETE RESTRICT,
    channel     TEXT    NOT NULL CHECK (length(channel) BETWEEN 1 AND 40 AND substr(channel, 1, 1) GLOB '[a-z0-9]'
                                        AND channel NOT GLOB '*[^a-z0-9-]*'),
    dest        TEXT    NOT NULL DEFAULT '' CHECK (dest = ''
                                                        OR (length(dest) BETWEEN 1 AND 20 AND dest NOT GLOB '*[^0-9]*')
                                                        OR (length(dest) BETWEEN 2 AND 21 AND dest GLOB '-[0-9]*'
                                                            AND substr(dest, 2) NOT GLOB '*[^0-9]*')),
    dest_label  TEXT    CHECK (dest_label IS NULL OR (dest <> '' AND length(dest_label) BETWEEN 1 AND 100)),
    step        INTEGER NOT NULL CHECK (step BETWEEN 1 AND 4),
    created_at  INTEGER NOT NULL,
    repeat_from INTEGER,
    next_seq    INTEGER NOT NULL CHECK (next_seq BETWEEN 1 AND 2147483647),
    PRIMARY KEY (incident_id, channel, dest)
) STRICT, WITHOUT ROWID;
INSERT INTO hune_alert_incident_channels_new (incident_id, channel, dest, dest_label, step, created_at, repeat_from, next_seq)
    SELECT incident_id, channel, '', NULL, step, created_at, repeat_from, next_seq FROM hune_alert_incident_channels;

CREATE TABLE hune_alert_outbox_new (
    id               TEXT    PRIMARY KEY CHECK (id GLOB '????????-????-????-????-????????????'
                                                AND id NOT GLOB '*[^0-9a-f-]*'),
    incident_id      TEXT    NOT NULL,
    channel          TEXT    NOT NULL CHECK (length(channel) BETWEEN 1 AND 40 AND substr(channel, 1, 1) GLOB '[a-z0-9]'
                                             AND channel NOT GLOB '*[^a-z0-9-]*'),
    dest             TEXT    NOT NULL DEFAULT '' CHECK (dest = ''
                                                        OR (length(dest) BETWEEN 1 AND 20 AND dest NOT GLOB '*[^0-9]*')
                                                        OR (length(dest) BETWEEN 2 AND 21 AND dest GLOB '-[0-9]*'
                                                            AND substr(dest, 2) NOT GLOB '*[^0-9]*')),
    seq              INTEGER NOT NULL CHECK (seq BETWEEN 0 AND 2147483646),
    kind             TEXT    NOT NULL CHECK (kind IN ('opened', 'raised', 'repeat', 'recovered')),
    step             INTEGER NOT NULL CHECK (step BETWEEN 1 AND 4),
    level            TEXT    NOT NULL CHECK (level IN ('info', 'warning', 'critical')),
    word             TEXT    CHECK (word IN ('FIRING', 'ERROR', 'RAISED', 'REPEAT', 'RECOVERED')),
    status           TEXT    NOT NULL CHECK (status IN ('pending', 'sent', 'failed', 'cancelled', 'suppressed')),
    created_at       INTEGER NOT NULL,
    due_at           INTEGER NOT NULL,
    attempts         INTEGER NOT NULL CHECK (attempts BETWEEN 0 AND 6),
    first_attempt_at INTEGER,
    last_attempt_at  INTEGER,
    last_status      INTEGER CHECK (last_status BETWEEN 100 AND 599),
    remote_code      TEXT    CHECK ((length(remote_code) BETWEEN 1 AND 64 AND substr(remote_code, 1, 1) GLOB '[a-z]'
                                     AND remote_code NOT GLOB '*[^a-z0-9_]*')
                                    OR (length(remote_code) BETWEEN 1 AND 6 AND substr(remote_code, 1, 1) GLOB '[1-9]'
                                        AND remote_code NOT GLOB '*[^0-9]*')
                                    OR remote_code GLOB '[245].[0-9].[0-9]' OR remote_code GLOB '[245].[0-9].[0-9][0-9]'
                                    OR remote_code GLOB '[245].[0-9].[0-9][0-9][0-9]'
                                    OR remote_code GLOB '[245].[0-9][0-9].[0-9]'
                                    OR remote_code GLOB '[245].[0-9][0-9].[0-9][0-9]'
                                    OR remote_code GLOB '[245].[0-9][0-9].[0-9][0-9][0-9]'
                                    OR remote_code GLOB '[245].[0-9][0-9][0-9].[0-9]'
                                    OR remote_code GLOB '[245].[0-9][0-9][0-9].[0-9][0-9]'
                                    OR remote_code GLOB '[245].[0-9][0-9][0-9].[0-9][0-9][0-9]'),
    final_failure    INTEGER NOT NULL CHECK (final_failure IN (0, 1)),
    targets          INTEGER CHECK (targets BETWEEN 0 AND 1000000),
    detail           TEXT    CHECK (length(detail) BETWEEN 1 AND 64 AND substr(detail, 1, 1) GLOB '[a-z]'
                                    AND detail NOT GLOB '*[^a-z0-9_]*'),
    body             TEXT    CHECK (length(CAST(body AS BLOB)) <= 1048576),
    finished_at      INTEGER,
    UNIQUE (incident_id, channel, dest, seq),
    FOREIGN KEY (incident_id, channel, dest)
        REFERENCES hune_alert_incident_channels_new (incident_id, channel, dest) ON DELETE RESTRICT,
    CHECK ((kind = 'opened') = (seq = 0)),
    CHECK ((status = 'pending') = (finished_at IS NULL)),
    CHECK ((attempts = 0) = (first_attempt_at IS NULL)),
    CHECK ((attempts = 0) = (last_attempt_at IS NULL)),
    CHECK (first_attempt_at IS NULL OR first_attempt_at <= last_attempt_at),
    CHECK ((attempts = 0) = (body IS NULL)),
    CHECK ((body IS NULL) = (word IS NULL)),
    CHECK (word IS NULL OR (kind = 'opened' AND word IN ('FIRING', 'ERROR'))
           OR (kind = 'raised' AND word = 'RAISED') OR (kind = 'recovered' AND word = 'RECOVERED')
           OR (kind = 'repeat' AND word IN ('REPEAT', 'FIRING', 'ERROR'))),
    CHECK (status <> 'sent' OR attempts >= 1),
    CHECK (status NOT IN ('failed', 'cancelled', 'suppressed') OR detail IS NOT NULL),
    CHECK (final_failure = 0 OR status = 'failed'),
    CHECK (remote_code IS NULL OR attempts >= 1),
    CHECK (targets IS NULL OR status = 'sent')
) STRICT;
INSERT INTO hune_alert_outbox_new (id, incident_id, channel, dest, seq, kind, step, level, word, status, created_at, due_at, attempts, first_attempt_at, last_attempt_at, last_status, remote_code, final_failure, targets, detail, body, finished_at)
    SELECT id, incident_id, channel, '', seq, kind, step, level, word, status, created_at, due_at, attempts, first_attempt_at, last_attempt_at, last_status, remote_code, final_failure, targets, detail, body, finished_at FROM hune_alert_outbox;

DROP TABLE hune_alert_outbox;
DROP TABLE hune_alert_incident_channels;
DROP TABLE hune_alert_channel_targets;
ALTER TABLE hune_alert_incident_channels_new RENAME TO hune_alert_incident_channels;
ALTER TABLE hune_alert_outbox_new RENAME TO hune_alert_outbox;
CREATE INDEX hune_alert_outbox_due ON hune_alert_outbox (status, due_at);
CREATE INDEX hune_alert_outbox_channel ON hune_alert_outbox (channel, finished_at);
```

9. The order of the columns of `hune_alert_incident_channels` differs between the two backends. The names and the keys are the same. A conformance test reads the columns by name (AL-T47).
10. The test AL-T47 runs the step on a database that has rows of schema 5, with a pair, an outbox row and a `pending` row. It checks that each row is still there with `dest` = the empty text. It also checks that the key accepts two pairs of one bot with two destinations, and that the table `hune_alert_channel_targets` no longer exists.

### 26.4 Rules of the DDL

1. Step 4 makes 12 tables and 12 indexes. The schema number 4 has 16 tables, which are `hune_schema`, the three tables of 5.24 and these twelve. Step 5 makes one table and no index beside its key. Steps 5 and 6 give the schema number 5 with 17 tables and the schema number 6 with 16 tables. The binary has M = 6. Steps 4 and 5 keep K at 3.

    Step 6 raises K to 6. It drops a table that a binary of schema 5 reads (26.3b rule 5, 5.24 item 12, 26.17 rule 13). A binary of schema 3, 4 or 5 is outside the window of schema 6.
2. Hune makes each id of a state table: the `id` of `hune_alert_incidents`, `hune_alert_outbox`, `hune_alert_transitions` and `hune_alert_silences`. The id is a UUID version 7, as `query_id` (8.10). No column is serial or an identity, and no column has a `DEFAULT`: Hune writes each value.
3. The columns of the documents follow 22.13. `folder_id` has no foreign key, because the lint S4 refuses a `REFERENCES` to `hune_folders` (26.5). 26.6 gives the rule of the folder.
4. The foreign keys stay inside step 4 and step 6. The members, the pairs and the transitions refer to `hune_alert_incidents`. An outbox row refers to its pair, with the triple of 26.3b. Each key has `ON DELETE RESTRICT`, so the retention deletes the child rows first (26.9). No state table refers to `hune_alerts`, because the state of a deleted alert stays (22.21).
5. `open_key` is `<uid>|<kind>` while the incident is open, and null after the close. Its unique constraint keeps one open incident for each alert and each kind (25.4).
6. A series key is `""`, a text with `=` (24.6), or `run`: the key of the incident member `run` of an `error` incident (25.3). A series key with labels always holds `=`, so `run` is never the key of a series. The run refuses the characters of 24.6 rule 4 in a key, so the database does not check them.
7. Each `double precision` column refuses NaN and the infinities. A run with such a value at the condition is an error run (24.5), so it stores no value.
8. A code (`code`, `last_code`, `detail`) has the grammar of the codes of 24.12, 25.10 and 28.9. A reason (`reason`, `last_reason`) is a reason text of 24.12: printable ASCII, `MAX_REASON_CHARS` characters at most. The CHECK of 256 bytes keeps a margin (rule 10).
9. An upper bound of a CHECK comes from its rule: 4 escalation steps and `NOTIFY_MAX_ATTEMPTS`. A duration has 86,400,000 ms at most, far above the maximum of `alerting.max_evaluation_time` (10 min). A count has 1,000,000 at most, far above the range of `alerting.max_series` (29.4).
10. The margin of a bound is on purpose: a released step is never edited (5.24 item 10). A CHECK with a lower bound only takes the upper bound of the type of its column (`version`, `format_version`, `next_seq`).
11. The idempotency key of an outbox row is `hune-` and the id of the row (28.9), so the table has no column for it. `body` holds the frozen text of the message, and it is null until the first attempt (26.13). `word` holds the word of its first line (25.10), with `body`. `first_attempt_at`, `last_status`, `remote_code`, `final_failure`, `targets` and `finished_at` hold the facts of a send of 28.9 rule 6. The number `n` of the line `step: <k> of <n>` comes from the pairs of the incident (28.3), so the row has no column for it.
12. `worst_key`, `worst_value` and `worst_level` of `hune_alert_runs` hold the worst series of the last decided run (24.10). `worst_level` is null when that series is clear.
13. A conformance test inserts a row that breaks each `CHECK`, and expects the SQLSTATE `23514`. A null `folder_id` gives `23502`, and a child row with no parent gives `23503` (section 32). On SQLite, each of these gives `23000` (26.1b rule 14).
14. The frozen text in `body` is the title for `portal` (28.4) and the JSON body for `webhook` (28.5). It is the text of 28.3 for `telegram` and `email`. For `discord`, it is the text with the escape of 28.7. The mail of `email` comes again from `body`, `first_attempt_at`, the row id, `from` and `to` (28.8).

### 26.5 The lint S4 on step 4

This paragraph reads rule S4 of 5.28 and `crates/hune-store/src/postgres/lint.rs`. These facts hold for the statements of 26.3.

| Question | Result |
|---|---|
| `CHECK` and `NOT NULL` in `CREATE TABLE` | Permitted. The text of S4 says "A new column has no `CONSTRAINT`, `CHECK`...". The code applies this rule to `ADD COLUMN` only (`check_add_column`). The test `the_expand_only_lint_allows_the_expand_forms` accepts `CHECK (n > 0)` in a new table. |
| `PRIMARY KEY` and `UNIQUE` in `CREATE TABLE` | Permitted. The code checks no other constraint of a new table. |
| `REFERENCES` | Permitted to a table that the same step makes before the statement, and the same test accepts this form. Step 4 refers to `hune_alert_incidents` and `hune_alert_incident_channels` only. |
| `CREATE UNIQUE INDEX` | Refused. Step 4 uses unique constraints in the tables (`open_key`, `UNIQUE (incident_id, channel, seq)`). |
| `CREATE INDEX` | Permitted on a table of the same step only. Each index of step 4 is on such a table. |
| A statement that names a table that the step does not make | None. |
| The words that the lint looks for in a whole statement | No column has the name `like`, `identity` or a serial type. No table has `AS`, `INHERITS` or `PARTITION`. Each name has the prefix `public.`. |
| Types, and the statements `SELECT`, `SET`, `DO` and `GRANT` | `text`, `integer`, `bigint`, `uuid`, `timestamptz` and `double precision`: types of the closed list of `ADD COLUMN`. No such statement. |

1. The foreign keys make internal triggers. The check of the user objects (5.28) skips them, because its query reads `NOT g.tgisinternal` (`schema.rs`).
2. Step 5 is one `CREATE TABLE` with `PRIMARY KEY`, `NOT NULL` and `CHECK`. It has no `REFERENCES` and no index. The lint accepts it by the rows above.
3. Step 6 is an exception to the rows above (26.3b rule 6). It drops two constraints and makes the keys again with `ALTER TABLE ... DROP CONSTRAINT` and `ALTER TABLE ... ADD CONSTRAINT`. It also drops the table of step 5, with `DROP TABLE public.hune_alert_channel_targets`, a table that no code reads (D196). The lint has a list of the statements that step 6 may hold. It refuses each other statement in this step, a `DROP TABLE` of another table too. A later step is again under the rows above, and the maintainers decide each exception (D191, D196).
4. The text of S4 and the code differ in one point. 21.3 adds a sentence to S4: "The rules on the type and the options of a column apply to `ADD COLUMN`. A new table can have `PRIMARY KEY`, `UNIQUE`, `CHECK` and `REFERENCES` to a table of the same step."

### 26.6 The change list and the folder rule

21.3 lists the paragraphs of Parts 1 to 8 that this part changes. The folder rule needs a transaction, because `hune_alerts.folder_id` has no foreign key.

1. `delete_folder` of the PostgreSQL store runs in one transaction: `BEGIN`; P24, the delete of the folder; a read of one row of `hune_alerts` with this `folder_id`; `COMMIT`. P24 gives `FolderNotEmpty` for a dashboard (SQLSTATE `23503`, 5.27) and `FolderNotFound` for 0 rows. A row of `hune_alerts` sends `ROLLBACK` and gives `FolderNotEmpty`.
2. The delete comes first, and it takes the row lock of the folder. A create, a move and a restore of an alert send P14 (`FOR SHARE` on the folder, 5.26). They wait for the delete, and then find no folder.
3. An alert create that committed before the delete is visible to the read of rule 1, so the delete gives `FolderNotEmpty`. A read before the delete would leave a window for a create. 26.17 gives the risk of a binary of schema number 3.

### 26.7 Rights of the application role

The schema work gives each right in the list of 5.25, step 5. The same list holds for the database of `alerting.postgres` (26.1a). The rights are the least that the code needs. The tables of history, of the run log, of the values and of the transitions only get rows, and the retention deletes them.

| Table | `SELECT` | `INSERT` | `UPDATE` | `DELETE` |
|---|---|---|---|---|
| `hune_alerts` | yes | yes | yes | yes |
| `hune_alert_versions` | yes | yes | no | yes |
| `hune_alert_runs` | yes | yes | yes | yes |
| `hune_alert_run_log` | yes | yes | no | yes |
| `hune_alert_series` | yes | yes | yes | yes |
| `hune_alert_values` | yes | yes | no | yes |
| `hune_alert_incidents` | yes | yes | yes | yes |
| `hune_alert_members` | yes | yes | yes | yes |
| `hune_alert_incident_channels` | yes | yes | yes | yes |
| `hune_alert_outbox` | yes | yes | yes | yes |
| `hune_alert_transitions` | yes | yes | no | yes |
| `hune_alert_silences` | yes | yes | yes | yes |

1. The role gets no right on a sequence, because no step makes a sequence. It gets no `REFERENCES` right: PostgreSQL checks a foreign key with the rights of the owner of the table.
2. `pg_try_advisory_lock`, `pg_advisory_unlock`, `pg_backend_pid` and the view `pg_locks` are open to `PUBLIC`. They are not a power (5.25 item 1), and P12 already uses an advisory lock as this role (5.26). A test reads the ACLs after the start and compares them with this table, as SP-44 does.
3. The SQLite file has no role and no right. The process is its only user, and the file has the mode 0600 (26.1b rule 7).

### 26.8 Hot reads and indexes

| Read | Table and index |
|---|---|
| The run rows of all alerts, at the start of a leader | `hune_alert_runs`, the primary key |
| The series of one alert, at each run | `hune_alert_series`, the primary key |
| The open incident of one alert and one kind; the open incidents of all alerts (30.15) | `hune_alert_incidents`, the unique key `open_key` |
| The incidents of one alert, or of all alerts, the newest first | `hune_alert_incidents`, `hune_alert_incidents_uid` or `hune_alert_incidents_opened` |
| The members, the pairs and the transitions of one incident | The primary keys of `hune_alert_members` and `hune_alert_incident_channels`; `hune_alert_transitions_incident` |
| The rows that are due; the rows of one pair in `seq` order; the sends of one channel (30.17) | `hune_alert_outbox`: `hune_alert_outbox_due`; the unique key `(incident_id, channel, dest, seq)`; `hune_alert_outbox_channel` |
| The values of one alert in a time range; the run log of one alert (30.14) | The primary keys of `hune_alert_values` and `hune_alert_run_log` |
| The active silences of one alert or one folder | `hune_alert_silences_uid`, `hune_alert_silences_folder` |
| The retention | The indexes on `run_at`, `happened_at`, `closed_at` and `ends_at`; for the rows of a pair, the unique key `(incident_id, channel, dest, seq)` |

The plan of the binary (5.24 item 14) lists the 12 tables of step 4 and their indexes. It also lists the columns and keys of step 6. The schema 6 has no table of step 5. Each table has a fingerprint constant in `fingerprint.rs`, and SP-74 compares the constants with a real database of schema 6. The SQLite file has the 12 indexes of step 4 on its ten tables.

### 26.9 Retention and bounds

The leader runs the retention task each `RETENTION_PERIOD`, on its session. Each batch is one transaction of the queue of 26.10 rule 7, so the other transactions go on between two batches. A run of the task that lasts longer than `RETENTION_PERIOD` makes the next run start at its end.

| Table | Rule | Key |
|---|---|---|
| `hune_alert_values` | Delete `RETENTION_BATCH_ROWS` rows with `run_at` older than the key, the oldest first | `alerting.value_retention` |
| `hune_alert_run_log` | The same, on `run_at` | `alerting.value_retention` |
| `hune_alert_transitions` | The same, on `happened_at` | `alerting.transition_retention` |
| `hune_alert_incidents` | Take `RETENTION_BATCH_INCIDENTS` closed incidents with `closed_at` older than the key and no `pending` row. Delete their transitions, outbox rows, pairs and members, then the incidents. | `alerting.incident_retention` |
| `hune_alert_outbox` of an open incident | For each pair, delete the ended `raised` and `repeat` rows, except the newest ended `raised` row, the newest `sent` row and the newest `MAX_PAIR_REPEAT_ROWS` ended `repeat` rows. A batch has `RETENTION_BATCH_ROWS` rows. | none: a count |
| `hune_alert_silences` | Delete `RETENTION_BATCH_ROWS` rows whose end or cancel time is older than the key | `alerting.incident_retention` |
| `hune_alert_versions` | After each written version, as for a dashboard (22.19) | `storage.postgres.history_keep` |
| `hune_alert_runs`, `hune_alert_series` | No time rule. The reconcile deletes the rows of an alert that is disabled or deleted (26.11). | none |

1. An open incident is never deleted, and it keeps its members and its pairs. A `pending` row is never deleted. A `pending` row of a closed incident ends in less than 2 x 880 s plus `alerting.group_window`, when the dispatcher has no backlog. One row takes 880 s at most (28.9). The waits of `NOTIFY_BACKOFF` add up to 520 s, and six attempts of 60 s add 360 s. A `recovered` row can wait for one row of its pair in retry (25.9 rule h).
2. The kept rows hold what the checks at render read (26.13): a `sent` row of the pair and the level of the last one.

Let A be `MAX_ALERTS` (22.22), S be `alerting.max_series` and E be `alerting.min_interval` in seconds. Let P be the period of poll of the store in seconds (5.17, 5.30): `storage.postgres.poll_interval` or `storage.volume.rescan_interval`. R = A / E + A / P is the most runs and checks of one second. A check writes at most one time for each poll (26.11 rule 12). W is the highest number of rows that one second adds to the table of a rule, from the keys.

| Rule | W |
|---|---|
| `hune_alert_values` | A x S / E: one row for each series of a decided run (24.9) |
| `hune_alert_run_log` | R |
| `hune_alert_transitions` | R x ((`MAX_SERIES_ROWS_FACTOR` + 1) x S + 300) for the runs and the changes of 25.14 (26.12), plus 2 x `DISPATCH_BATCH` for each `DISPATCH_TICK` (26.13) |
| `hune_alert_incidents` | 2 x R |
| `hune_alert_outbox` of an open incident | 64 x R `raised` rows, plus `DISPATCH_BATCH` `repeat` rows for each `DISPATCH_TICK` |
| `hune_alert_silences` | (A + `MAX_FOLDERS`) x `MAX_SILENCES_PER_HOUR` / 3,600 (30.21) |

3. At start, the leader computes the cap N of each rule: N = ceil(2 x W x `RETENTION_PERIOD` / B), with B the rows of one batch. One run of the task deletes the batches of a rule until a batch is not full, or until it did N batches.
4. So one run of the task can delete two times the rows that one `RETENTION_PERIOD` adds. The cap N thus never lets a table grow. Example for the values, with the reference values S = 1000 and E = 30 s of 29.4: W = 1,000 x 1,000 / 30 rows each second. Then N = 2 x W x 60 / 1,000 = 4,000 batches. At the bounds of the keys (S = 10000, E = 1 s), W = 10,000,000 and N = 1,200,000.
5. The rate of the lock session is the real limit, because it writes all run state (26.10 rule 7). The measure of 32.13 gives 16,700 value rows each second with no skipped due time. At a load of 33,300 rows each second, the leader writes 23,300 rows each second and skips due times, and the lag goes to `every`. The leadership stays, because the queue holds at most `alerting.max_concurrent_evaluations` plus 3 transactions. A row of `hune_alert_values` takes about 190 bytes with its indexes. AL-L02 measures the rates, and `hune_alert_retention_lag_seconds` shows a task that falls behind (26.20).
6. After each retention task, a SQLite state file runs the vacuum and the checkpoint of 26.1b rule 18.

| Table | Bound of the rows |
|---|---|
| `hune_alerts`, `hune_alert_runs` | A |
| `hune_alert_versions` | A times `history_keep`, plus `history_keep` for each deleted uid (5.18 item 5) |
| `hune_alert_run_log` | R times `alerting.value_retention` |
| `hune_alert_values` | A times S times `alerting.value_retention` / E |
| `hune_alert_series` | For each alert: `MAX_SERIES_ROWS_FACTOR` times S, with the members that left of the open `firing` incident (25.2 rule 9) |
| `hune_alert_incidents` | 2 A open incidents, plus 2 R times `alerting.incident_retention` closed ones |
| `hune_alert_members`, `hune_alert_incident_channels` | For each incident: `MAX_SERIES_ROWS_FACTOR` times S members (25.2 rule 9), and 32 pairs (22.2). A bot with two destinations makes two pairs. |
| `hune_alert_outbox` | For each pair: `MAX_PAIR_REPEAT_ROWS` + 7 rows, plus the `raised` and `repeat` rows of the last `RETENTION_PERIOD`. The 7 rows are the `opened` row, the newest ended `raised` row, the newest `sent` row, the `recovered` row, a `raised` and a `repeat` row with 0 attempts (25.9 rule 3), and one row in retry (26.13 rule 2). |
| `hune_alert_transitions` | The facts of the last `alerting.transition_retention` |
| `hune_alert_silences` | For each alert and each folder: `MAX_ACTIVE_SILENCES` (30.21), plus `MAX_SILENCES_PER_HOUR` for each hour of the last `alerting.incident_retention` |

### 26.10 The leader

One pod runs the alerts at one time. With PostgreSQL, the leader is the pod that holds a session lock of PostgreSQL. With SQLite, the one instance is the leader (26.1b rule 17). Rules 1 to 5, 8 and 11 describe the PostgreSQL lock and do not apply to SQLite. Rule 9 uses the check of 26.1b rule 16, and rule 12 gives the abort of 26.1b rule 17.

1. The lock session is one dedicated connection. It is not in the pool and does not count in the key `max_connections` of the block of the state database. It uses the application role and the connection settings of 5.23 of that block (26.1a), with `application_name` equal to `hune-alerting`.
2. After the connect, the session sends the batch of 5.23 item 1. It also sets `tcp_keepalives_idle = 10`, `tcp_keepalives_interval = 5`, `tcp_keepalives_count = 3`, `tcp_user_timeout = 10000` and `client_connection_check_interval = 1000`. The server then ends the session of a dead client in about 25 s. Hune opens the TCP socket of the session itself, with the connect timeout, the keepalive and `tcp_user_timeout` of 5.23. It refuses a read-only server, as `target_session_attrs` does. It keeps a second descriptor of the socket for rule 12.
3. The session sends `SELECT pg_try_advisory_lock(8532464671393841155)`, with `LEADER_LOCK_KEY`. `true` makes the pod the leader. `false` makes it a follower, which tries again each `LEADER_RETRY` with no log line.
4. After `true`, the leader checks that `pg_locks` grants the lock to the `pg_backend_pid()` of the same statement, and keeps this pid. When the check is false, the pod writes `alerting.leader.refused`, closes the session and waits `LEADER_REFUSED_WAIT`.
5. With `alerting.enabled = true`, the host of the state database (`storage.postgres.host` or `alerting.postgres.host`) MUST reach the primary server directly, with no pooler. Behind a pooler, a second pod can get `true` on the backend that holds the lock of the first pod. The rules 4 and 11 find a pooler at run time.
6. The leader reads the run rows, does the reconcile (26.11), writes `alerting.leader.acquired` and sets `hune_alert_leader` to 1. When these reads fail, the leadership ends with `alerting.leader.lost`, and Hune writes no `alerting.leader.acquired` before it.
7. The leader writes all run state through this one session, one transaction at a time. A queue orders the transactions. It holds at most `alerting.max_concurrent_evaluations` run writes, one reconcile transaction, one dispatcher transaction and one retention transaction.
8. The fence: a session that lost its lock is a session that ended, because the lock belongs to the server session. A write on an ended session fails, so a deposed leader cannot commit and cannot start a send (26.13).
9. The leader checks its session each `LEADER_CHECK` with a statement and a deadline of 5 s. The check fails when the connection task ended, when the statement fails or when the deadline ends. A failed check ends the leadership.
10. An error that ends the session also ends the leadership: the errors of 5.23 that remove a connection. A write that fails again after `WRITE_RETRY` ends it too.
11. Each transaction of the leader starts with one fence statement. It checks that `pg_backend_pid()` is the pid of the lock, and that `pg_locks` grants the lock to this pid. A false result cancels the transaction and ends the leadership.
12. The watchdog closes the lock session when the scheduler or the dispatcher has no complete tick for `LEADER_STUCK`. A plain thread of the process does this check, so a stuck async runtime does not stop it. The thread shuts the TCP socket down through the second descriptor of rule 2, so the close needs no worker of the runtime. The server reads the end of the connection, also through TLS, ends the session and frees the lock.
13. At the end of the leadership, Hune stops the scheduler, cancels each run and each send in flight, and drops the schedule. It closes the session, writes `alerting.leader.lost` and sets `hune_alert_leader` to 0.
14. A cancelled send can have reached its channel, so the next leader sends it again (26.14). After the loss of a node, the time with no leader is about 25 s plus `LEADER_RETRY`, plus the time that the platform needs. No row names the leader: the lock is the one fact.
15. At start, each pod makes its instance id, a UUID version 7 (26.4 rule 2). The column `instance` of `hune_alert_runs` (24.10) and the field `instance` of the events of 26.19 hold it.
16. The lock session uses `statement_timeout` also as `idle_in_transaction_session_timeout` (5.23 item 1). The leader computes between the reads and the writes of a run transaction, and the server counts this time as idle. A run with many series and a `statement_timeout` near its minimum can thus end the session and the leadership.

### 26.11 The scheduler

1. At the start of a leader, Hune reads `hune_alert_runs` and makes the schedule in memory. An enabled alert of the catalog is due at the `next_run_at` of its run row, or at once with no run row. Rule 9 bounds a `next_run_at` that is far in the future.
2. The reconcile follows, in the reconcile slot of 26.10 rule 7, one alert at a time. An alert that is disabled or deleted gets the effect of 25.14: its members leave, and its series rows and its run row go. A run row whose uid the catalog does not hold gets the effect `delete` (25.14 rule 12). At each poll, the reconcile reads the versions of each alert after the last version that it applied, at most `history_keep`. It applies 25.14 for each `disable`, `enable`, `delete`, `restore`, `save` and `move` among them, in version order. So a disable and an enable inside one poll close the incidents with `disabled` and clear the state, as two polls do.
3. Each `SCHEDULER_TICK`, the scheduler takes the alerts that are due, in the order of `next_run_at` and then the uid. An alert that is due at once (rule 7) comes first. It starts a run while one of the `alerting.max_concurrent_evaluations` slots is free. An alert that finds no free slot stays in line. The scheduler starts it when a run ends, if its entry has not changed. Thus the slots and the time of a run (rule 4) bound the rate of starts, and the tick does not.
4. A run keeps its slot until its write transaction commits or fails, or until the leadership ends. Thus no finished run waits in memory with no bound. A run never starts before the previous run of the same alert ends.
5. The start times follow a fixed grid. The offset of an alert is the first 8 bytes of the SHA-256 of its uid, as an unsigned big-endian integer, modulo `every` in milliseconds. The grid holds each time `offset + k x every` in epoch milliseconds.
6. The write of a run stores `next_run_at`: the first time of the grid that is later than the end of the run. A run that lasts longer than `every` skips the times of the grid that it covers. The grid spreads the alerts of one `every`, and a leader change keeps it.
7. An alert is due at once when it has no run row, or when its etag differs from the etag of its run row. It is also due at once when it passes the class C checks after a fault. Then it follows its grid.
8. After a start or a pause, Hune runs each overdue alert one time, in the order of rule 3. It never runs the missed times (no catch-up). The histogram `hune_alert_run_lag_seconds` shows the delay.
9. The start time `t` of a run is `wall()` before the first query, and each time that the run stores is `t` (24.2). The pods MUST have clocks that agree within a few seconds. Else a stored time can repeat after a leader change, and 26.12 rule 4 applies. A `next_run_at` later than `wall()` plus `every` comes from a clock that was ahead, or from a step back of the clock. At each tick, such a time becomes the next time of the grid after `wall()`, and `hune_alert_clock_skew_total` counts it. Thus an alert never waits longer than `every` for its next run.
10. The leader runs the class C checks of 22.5 on the current version, one time for each uid and etag. The configuration does not change while the process runs. The leader checks the folder at each poll of the catalog.
11. An alert that fails a check is not scheduled. In the reconcile slot, one transaction writes the run record with the class `not_run` and one run log row (24.10). It moves the incident member `run` to the state `firing` and opens the `error` incident (25.3 rule 7). It uses the steps 2 to 9 of 26.12.
12. The time of these writes is `wall()` at the start of the transaction. The same etag and the same code write nothing. An alert that passes again is due at once.
13. An alert that fails a class S check is an invalid entry (22.5). The leader does not schedule it, and it writes no run record, no run log row and no transition for it. No incident opens. Its open incidents, their pairs and rows, and its series rows stay as they are. The metric `hune_alert_alerts` counts it with the state `invalid` (26.20). The page shows the state word `Error` with the fixed reason of 24.12 (25.16).
14. A dry run is not a job of the scheduler (24.11).
15. The leader keeps in memory the last version that it applied for each alert. The retention of 22.19 can remove a version before the poll: the reconcile then applies the versions that stay. With `server.history = false`, it applies the newest version alone. A change of a volume file from outside writes no version: the reconcile applies the current file (25.14 rules 10 to 13).
16. A removal of rule 2 or a write of rule 11 can fail with an error of the SQLSTATE class `22` or `23`. Its transaction then writes nothing, and the leadership stays. `hune_alert_state_write_failures_total` counts it. The next tick sends the same transaction again, one time for each alert. While the removal of an alert waits, the alert does not run, so no run writes before the removal. A clock that went back is a cause (24.2 rule 9).

### 26.12 The write of one run

The run ends first (24.1). Then one transaction at the level `READ COMMITTED` on the lock session holds all its writes, in the order of the steps below. On SQLite, the transaction is a `BEGIN IMMEDIATE` on the writer connection (26.1b rule 12). The transaction holds no network call. The rows of one table that follow each other in this order go in one statement, with `WRITE_BATCH_ROWS` rows at most (26.2).

1. `BEGIN`, then the fence statement (26.10 rule 11). Read the run row, the series rows of the alert, its open incidents (by `open_key`), their members and their pairs.
2. Series: apply the machine of 25.2 and 25.3 to each series and to the incident member `run`, in byte order of the keys. Write the rows of `hune_alert_series`.
3. Incidents: open, join, leave and close as 25.5 and 25.6 give. An incident that opens gets its members and one pair for each channel of each step of `notify`.
4. Each pair of an incident that opens gets one `opened` row with `seq` 0 (25.8 rule 1). The table of 25.10 gives the `due_at` of each kind of row.
5. A close follows 25.5 rules 5 and 6: it reads the reached pairs before it changes a row (25.5 rule 6).
6. Then the close inserts the `recovered` rows of 25.5 rule 7.
7. Members: copy `level`, `last_value` and the `last_*` columns from the result of step 2 to the open member row of each series (24.9, 25.3). A series whose row step 2 removed gets them too. The member row keeps them after a leave.
8. Levels: update the level of each incident (25.7). A rise inserts one `raised` row for each reached pair, as 25.8 rule 8 gives. A row takes the level of its incident (25.7 rule 8).
9. Each row of a pair takes the `next_seq` of the pair as its `seq`, and `next_seq` grows by 1. Write the transitions of 25.15 in its order. For a decided run, insert the values of 24.9.
10. Write the run record and the run log row of 24.10, with `next_run_at` (26.11). `COMMIT`, then write the events of 26.19.

One run writes at most `MAX_SERIES_ROWS_FACTOR` times S rows of series and of members, S values, 32 pairs and 3 x 32 outbox rows. It writes at most (`MAX_SERIES_ROWS_FACTOR` + 1) times S, plus 300, transitions: the joins, the leaves, and for each incident 130 others. These rules apply to the transaction:

1. An error that leaves the session usable, for example `40001`, `40P01` or `57014`, cancels the transaction. Hune repeats it `WRITE_RETRY` times with the same result. A second failure, or an error that ends the session, ends the leadership (26.10 rule 10).
2. An error at `COMMIT` has an unknown outcome, and the leadership ends. The next leader reads the run row: when it shows this run, the write happened.
3. The queue of 26.10 rule 7 makes the state transactions serial. This order keeps one open incident for each alert and each kind. The unique key `open_key` is the second guard.
4. An error of the SQLSTATE class `23` cancels the transaction. In this paragraph, a class `23` error also means an error of the class `22`. It also means a state row that the transaction does not find or does not expect. The same input gives the same error, so Hune does not repeat it, and the leadership stays. The counter `hune_alert_state_write_failures_total` counts it.
5. After a class `23` error, a second transaction writes the run record and the run log row. They have the class `error`, the code `internal_error`, no ref and the effect `error`. It does the steps of this paragraph for the incident member `run` only, and no series changes. The member gets a breach (25.3 rule 2), whatever `if_error` says, so the `error` incident opens after `fire_after`. When this transaction fails too, Hune writes nothing more for the run. The alert is then due at the next time of its grid (26.11 rule 6).

### 26.13 The outbox and the dispatcher

Hune writes the state first, then it sends the message. The outbox is the link.

1. The dispatcher runs on the leader. Each `DISPATCH_TICK`, it reads at most `DISPATCH_BATCH` rows that are `pending` and due, in the order of the level (`critical` first), `due_at` and the id.
2. A row can go only when no row of its pair with a lower `seq` is `pending`. At most `SEND_CONCURRENCY` sends run at one time, and one for each pair.
3. First transaction of a send: the fence statement, then the checks at render of the table below, in its order. A check that ends the row sets the status, `detail` and `finished_at`, and writes the transition. A new row has 0 `attempts` and `final_failure` = `false`. The checks `unknown_channel` and `text_too_long` set `final_failure` to `true`.
4. When no check ends the row, the transaction renders the message (25.10, 28.3). A text above the limit of the type ends the row with the class `text_too_long` (28.3 rule 31). Else it writes `body` and `word`, and sets `level` (25.7 rule 8). Each attempt adds 1 to `attempts` and sets `last_attempt_at` in a first transaction. The first attempt also sets `first_attempt_at`. A retry sends the same `body` and runs no check again.
5. The send follows section 28, with the idempotency key `hune-` and the id of the row. The first transaction commits before the send, so a deposed leader cannot send (26.10 rule 8). The destination of the send is the column `dest` of the row, or the lock of the block (28.7 rule 10). The dispatcher reads no other table for it.
6. Second transaction: it sets `last_status` and `remote_code` from the answer (28.9 rule 7). On success, set `sent`, `finished_at` and, for `portal`, `targets`, and write `message_sent`. On a failure that Hune tries again, set `due_at` to `wall()` plus the wait of `NOTIFY_BACKOFF`.
7. The last attempt is the attempt `NOTIFY_MAX_ATTEMPTS`, or a failure of a class that 28.9 does not try again. After it, set `failed` with the class of 28.9 in `detail`, and write `message_failed`. Set `final_failure` to `true` when the failure is final by 28.9 rules 1 and 2.
8. A row that ends `sent`, `failed` or `suppressed` sets `repeat_from` of its pair to `finished_at` (25.12). A crash between the two transactions leaves a `pending` row with an attempt: the next leader sends it again. The repeat timer runs in the tick of the dispatcher (25.12). A reached pair (25.8 rule 7) of an open incident with no `pending` row gets a `repeat` row when `repeat_from` plus `alerting.repeat_interval` is past. A pair that is not reached gets no `repeat`, `raised` or `recovered` row.
9. A transaction of the dispatcher can fail with an error of the SQLSTATE class `22` or `23`. It then writes nothing, the leadership stays, and `hune_alert_state_write_failures_total` counts it, and Hune writes no event for it. After a first transaction, the row stays as it was, and the next tick takes it again. After a second transaction, the row stays `pending` with its attempt and its old `due_at`. The next tick sends it again with the frozen text and no wait of `NOTIFY_BACKOFF`. After the attempt `NOTIFY_MAX_ATTEMPTS`, the row ends `failed` with the class `timeout`.
10. Each tick first bounds the due times. A `pending` row whose `due_at` is later than `wall()` plus the longest wait of its row gets `wall()` plus that wait. `hune_alert_clock_skew_total` counts each such row. A clock that was ahead, or a step back of the clock, makes such a row (26.11 rule 9). The longest wait of a row comes from 25.10 and 28.9:
    - after the attempt `n`, the wait of `NOTIFY_BACKOFF` after the attempt `n`, and after the attempt 6, the wait after the attempt 5;
    - for a `repeat` row with no attempt, 0, because the repeat timer makes it when it is due (25.12);
    - for an `opened` row of a later escalation step with no attempt, 7 days plus `alerting.group_window`. 7 days is the longest `after` (22.2), because the document can change after the open;
    - for each other row with no attempt, `alerting.group_window`.
11. A send that the remote service refuses for a lost destination ends with the class `destination_gone` (28.9). A retry runs no check at render, with two exceptions.

    A row whose channel left the file ends `failed` with `unknown_channel` and `final_failure` = `true`, and it keeps its attempts. A row with `NOTIFY_MAX_ATTEMPTS` attempts and no result (a crash after the last attempt) ends `failed` with the class `timeout` and `final_failure` = `false`. Hune sends nothing for it.

| Order | Check at render | Kinds | Status | `detail` |
|---|---|---|---|---|
| 1 | The incident is closed | `opened`, `raised`, `repeat` | `cancelled` | `incident_closed` |
| 2 | A silence covers each series of the row, or the alert for an `error` incident (25.13) | `opened`, `raised`, `repeat` | `suppressed` | `silenced` |
| 3 | The pair has no `sent` row | `raised`, `recovered` | `suppressed` | `never_opened` |
| 4 | The level of the incident is not above the `level` of the last `sent` row of the pair | `raised` | `suppressed` | `level_fell` |
| 5 | The channel is not a block of the configuration, or its block is a bot with no lock and the pair has no destination | all | `failed` | `unknown_channel` |

No silence applies to a `recovered` row: `RECOVERED` goes to each pair with a `sent` row (25.10 rule 2, D172).

### 26.14 Failover and consistency

1. The state is in the state database, and the leader keeps no copy of it, so a change of leader loses no state. A leader that starts does the reconcile (26.11) and goes on with the `pending` rows.
2. A message goes out at least one time, and it can go out two times after a failover. The table gives each crash point.

| Crash point | State after | Effect |
|---|---|---|
| Before the commit of a run | No change | The alert runs again, so its queries run again |
| After the commit of a run | Complete | The next leader goes on |
| After the first transaction of a send, before the send | `pending`, one attempt more | The next leader sends one time |
| After the send, before the second transaction | `pending`, one attempt more | The next leader sends again. The channel can show the message two times. |
| After the second transaction | Ended | None |

3. The types `portal` and `webhook` carry the header `Idempotency-Key` (28.4, 28.5), so a receiver can merge a repeat. The types `telegram`, `discord` and `email` can show a repeat: the cost of the rule "at least one time".
4. A deposed leader can run for 25 s after the loss of its session, and its queries can reach the sources. Its writes and its sends cannot (26.10 rules 8 and 11). After the promotion of a standby, the lock is free, and the pods try again.
5. With SQLite, one process holds the file, so no failover exists. After a restart, the instance leads at once and goes on with the `pending` rows. No alert runs while the process is away, so a supervisor MUST restart it (26.1b rule 17).

### 26.15 The state database away

1. When the lock session ends and Hune cannot open another one, the pod pauses. It writes `alerting.paused` one time for each change of state, with the reason and the SQLSTATE. `hune_alert_paused` is 1.
2. A paused pod runs no alert, because a run with no place for its result would lose it in silence. The state and the due times stay in the state database, and no message goes out without its row (26.13). A gap in the run log shows the runs of the pause.
3. When a lock try works, whatever its result, Hune writes `alerting.resumed` with `paused_seconds`. The overdue alerts then run one time each (26.11 rule 8). In the pause, the dashboards go on from the catalog (5.31). The saves of a document get `503 storage_unavailable`, and the routes of the state get `503 alerting_unavailable` (30.19).
4. The operator MUST watch `hune_alert_leader` and `hune_alert_last_tick_timestamp_seconds` from outside Hune, with procedure B of 31.8. A sum of `hune_alert_leader` of 0 means that no alert can fire.
5. With the block `alerting.postgres` or with SQLite, the store does not need the state database. A pause of the module changes no dashboard and no alert document. The list of alerts gives `status` = `null` (30.4).
6. The schema work of 26.1a also pauses the module while it waits, with the reason `schema_waiting`.
7. The reason is `connect_failed` when the pod has had no lock session yet, or when the pool of the state database does not open. It is `session_lost` after a lock session ended and the pod cannot open another one.
8. A broken session of the SQLite file (26.1b rule 14) gives the same pause and the same reasons.

### 26.16 Readiness

1. `/readyz` does not change for the module. A pause, a lost lock and a follower never make it answer 503 (14.4 rule 4). A readiness that fails on all pods would remove them all, and the catalog could still serve the dashboards.
2. The tasks of the module start at step 9 of 14.12, after the first load, so they never delay `/readyz`. The schema work of `alerting.postgres` is one of these tasks (26.1a rule 7). The body of `/readyz` gets the member `alerting`, for people: `off`, `leader`, `follower` or `paused`. It never changes the status. 21.3 adds its row to the table of 14.4.

### 26.17 The rolling update

1. A binary of schema number 3 never takes the lock and never reads an alert table. The first binary of schema number 4 makes step 4 and writes `version` 4 and `min_reader` 3. A binary of schema number 3 stays inside the window K' = 3 <= M = 3 <= N = 4 (5.28 row 4, D81).
2. Inside the window, the old binary checks its four tables and their fingerprints. It permits the tables of step 4 and gives no right (5.28 row 4). Step 4 names no table that it does not make, so it takes no lock on a table of the old pods.
3. The pods of schema number 4 compete for `LEADER_LOCK_KEY`, and one wins. An old pod that restarts on a file with a block `alerting` stops, because its configuration schema is closed (13.2 rule 1).
4. Keep a separate configuration object for the pods of schema number 4 until the last old pod leaves. An old `hune export` does not read the alert tables, so take the backup of the platform before the update (5.41 item 4).
5. An old pod can delete a folder that holds an alert (26.6), and the alert then gets the fault of 22.5. Do not delete a folder during the update. A folder with the same id repairs the alert.
6. The compat test of S4 (5.28) runs the DML fixture of each schema on the schemas inside the window of its binary. Step 4 added `crates/hune-store/tests/fixtures/dml/schema-4.sql`, step 5 added `schema-5.sql`, and step 6 adds `schema-6.sql`. The fixtures of the schemas 2 to 5 do not run on schema 6, because K is 6 (rule 13). The fixture `schema-6.sql` runs on schema 6 and on a schema 7 that an expand-only step makes. SP-24, SP-39, SP-45 and SP-90 cover the window.
7. With `alerting.postgres`, the new pods upgrade the state database with the schema work of 26.1a, and the window of 5.28 holds for it. An old pod outside the window stops (26.1a rule 12).
8. The leader runs the alert files of its own catalog. An update that changes the alert files gives two versions of the files while old pods and new pods run. A change of leader in this time can apply a change and then its reverse, and send messages again (T192).
9. A binary of schema number 4 is outside the window on schema 6, because K' = 6 is above M = 4. It does not start (rule 13). The rule is the same for a binary of schema number 3.
10. A SQLite file has one process, so an update stops the old process and starts the new one. The new binary migrates the file in one transaction at its start (26.1b rule 10). A binary that finds a schema outside its window stops the start.
11. Step 6 changes the keys of two tables of step 4. It takes a lock on each of them (26.3b rule 6, 5.24 item 13). No old pod runs while the step runs (rule 13), so no old query waits for the lock. A new pod that waits for the lock stops at `schema_lock_timeout`, and nothing changes.
12. A pod of a release before 0.11.0 cannot run on schema 6, so it never reads an alert of format 2 in the store. A volume has no window. A binary of the previous release on a volume lists an alert of format 2 as not valid (22.8 rule 5). It refuses an alert with a `message` with `unknown_member` (22.8 rule 9). Do not save an alert with a destination or a message on a volume until the last old pod leaves.
13. A binary of schema number 5 (0.9.10 to 0.10.x) reads `hune_alert_channel_targets`. It does so at each send of a Discord bot, in the list of channels and in the test. Step 6 drops that table, so the DML of the schemas 3 to 5 is no longer valid. So step 6 raises K to 6, and the constant `MIN_READER` is 6 (5.24 item 12, D196, 33.38).

    A binary of schema number 3, 4 or 5 is outside the window of schema 6 (K' = 6 is above M). It does not start. It writes `store.schema.refused` and exits with code 1 (5.29, 26.1a rule 12). The message is `storage.postgres: database schema number 6 is outside the window of this binary: its min_reader is 6 and this binary has schema number <M>; use a binary of schema number 6 or newer`. For the state database of `alerting.postgres`, the event has the field `block` (26.19).

    A pod of schema number 5 that already runs stops at its next poll (5.30, AL-T49). So update all the pods in a stop and a start. Stop each pod of schema number 5 or lower, then start the pods of schema number 6. An update of the pods one at a time is not supported on a PostgreSQL store with `alerting.enabled = true`.

### 26.18 Start and stop

1. At step 9 of 14.12, a pod with `alerting.enabled = true` starts the leader loop. With the block `alerting.postgres`, the loop first runs the schema work and the checks of 26.1a. The loop starts the scheduler, the dispatcher and the retention task only after it takes the lock. With SQLite, `serve` opens the file and does the schema work before it serves, so a fault stops the start (26.1b).
2. At the signal of a stop (step 1 of 14.13), the leader starts no run and no send. At step 5 of 14.13, Hune cancels the runs and the sends in flight. A cancelled run writes nothing, and the next leader runs the alert again.
3. At step 6 of 14.13, the leader sends `pg_advisory_unlock` and closes the lock session. It writes `alerting.leader.lost` with the reason `stop`. A follower takes the lock after `LEADER_RETRY` at most. A follower closes its session at step 6. With SQLite, the process closes the file and frees the lock file.

### 26.19 Events

The events follow the form of 14.7. No event holds a series key, a message text, a URL of a channel or a secret. A series key is data of a source (31.4).

| Event | Level | When | Fields |
|---|---|---|---|
| `alert.changed` | info | After each change of an alert document, as `dashboard.changed` | `request_id`, `action` (a kind of 22.15, or `external` for a volume file that the poll finds), `uid`, `folder`, `from_folder`, `version`, `etag_before`, `etag_after`, `subject`, `save_id`, `bytes` |
| `alert.run.failed` | warn | A run of the class `error`, a stored alert that fails a check of 22.5 (`not_run`), or a class `23` error (26.12) | `uid`, `etag`, `class` (`error`, `not_run`), `code`, `ref`, `detail`, `duration_ms` |
| `incident.opened` | info | After the commit that opens an incident | `incident`, `uid`, `kind`, `level` |
| `incident.raised` | info | After the commit that raises the level of an incident | `incident`, `uid`, `kind`, `from_level`, `level` |
| `incident.closed` | info | After the commit that closes an incident | `incident`, `uid`, `kind`, `reason` (the leave reason of the last member), `members`, `duration_seconds` |
| `notification.sent` | info | A send ends in success | `channel`, `channel_type`, `incident`, `message`, `kind`, `step`, `attempt`, `status`, `duration_ms` |
| `notification.failed` | warn; error for the last attempt | A send fails, or a check of 26.13 makes a row `failed` | `channel`, `channel_type`, `incident`, `message`, `kind`, `step`, `attempt`, `final`, `class`, `status`, `remote_code`, `duration_ms` |
| `silence.created` | info | After a silence is created | `request_id`, `silence`, `uid`, `folder`, `series` (a boolean), `ends_at`, `subject` |
| `silence.cancelled` | info | After a silence is cancelled | `request_id`, `silence`, `uid`, `folder`, `subject` |
| `alerting.leader.acquired` | info | The pod took the lock and passed the check (26.10). With SQLite, the instance starts to lead. | `instance`, `backend_pid` (`null` with SQLite), `runs`, `open_incidents` |
| `alerting.leader.lost` | warn | The leadership ended | `instance`, `reason`, `sqlstate` |
| `alerting.leader.refused` | error | The check of 26.10 rule 4 failed | `instance`, `reason` |
| `alerting.leader.stuck` | error | With SQLite, the scheduler or the dispatcher has no complete tick for `LEADER_STUCK`. The process ends after the line (26.1b rule 17). | `instance`, `backend`, `stuck_ms` |
| `alerting.paused` | warn | The pod cannot reach the state database, or the schema work of 26.1a waits. One line for each change of state. | `reason`, `sqlstate` |
| `alerting.resumed` | info | A lock try works after a pause | `paused_seconds` |
| `alerting.retention` | debug | A delete batch deleted rows (26.9) | `table`, `deleted` |
| `alert.channel.discovery_done` | info | A read of the targets of a bot ended (30.17, 28.6, 28.7) | `request_id`, `channel`, `channel_type`, `subject`, `groups`, `targets`, `duration_ms` |
| `alert.channel.discovery_failed` | warn | The read of the targets of a bot failed (28.6, 28.7 rule 14) | `request_id`, `channel`, `class` (a class of 28.9, `too_large` or `rate_limited`), `status`, `remote_code` |

The events `store.schema.*` of 14.7 get the field `block`: `storage.postgres`, `alerting.postgres`, or `alerting.state_path` for the SQLite file (26.1a, 26.1b). The field `series` of `silence.created` tells whether the silence has a series key, and never holds the key. `status` and `remote_code` are null when a failure has no HTTP answer. `final` is `true` for the last attempt of a row.

`detail` of `alert.run.failed` is the reason text of 24.12. After a database error, the second transaction of 26.12 rule 5 gives `sqlstate <code>` in its place. `detail` is `null` when neither exists.

| Field | Values |
|---|---|
| `reason` of `alerting.leader.lost` | `session_lost` (the session ended), `check_failed` (26.10 rule 9), `write_failed` (26.12 rule 1), `fence_failed` (26.10 rule 11), `stuck` (26.10 rule 12), `stop` (a stop of the process) |
| `reason` of `alerting.leader.refused` | `lock_not_granted`: `pg_locks` does not grant the lock to the pid of the session |
| `reason` of `alerting.paused` | `connect_failed`, `session_lost`, `schema_waiting` (26.1a rule 8) |
| `code` of `alert.run.failed` | A run code of 24.12, `internal_error` (26.12 rule 5), or a code of 22.5 for `not_run` |

### 26.20 Metrics

The metrics follow the form of 14.8. No label holds a uid, a series key, a folder id or a message text. A pod that is not the leader reports 0 for the gauges of the leader.

| Metric | Type | Labels | Meaning |
|---|---|---|---|
| `hune_alert_leader` | gauge | none | 1 on the leader, else 0 |
| `hune_alert_last_tick_timestamp_seconds` | gauge | none | The Unix time of the older of the last complete tick of the scheduler and of the dispatcher. 0 on a follower. |
| `hune_alert_paused` | gauge | none | 1 while the pod pauses (26.15) |
| `hune_alert_state_backend` | gauge | `backend` | 1 for the backend of the state database, 0 for the other (26.1a, 26.1b) |
| `hune_alert_alerts` | gauge | `state` | The alerts of the catalog |
| `hune_alert_runs_total` | counter | `class` | The runs that ended |
| `hune_alert_run_duration_seconds` | histogram | `class` | The time of one run |
| `hune_alert_run_lag_seconds` | histogram | none | The start time of a run minus its `next_run_at` |
| `hune_alert_runs_in_flight` | gauge | none | The runs that hold a slot |
| `hune_alert_incidents_open` | gauge | `kind` | The open incidents |
| `hune_alert_members_open` | gauge | none | The members of the open incidents that did not leave |
| `hune_alert_notifications_total` | counter | `channel`, `kind`, `result` | The rows that ended |
| `hune_alert_notification_duration_seconds` | histogram | `channel` | The time of one send attempt |
| `hune_alert_outbox_pending` | gauge | none | The rows in the status `pending` |
| `hune_alert_outbox_oldest_pending_seconds` | gauge | none | The age of the oldest `pending` row that is due |
| `hune_alert_state_write_failures_total` | counter | none | The state transactions that failed (26.12) |
| `hune_alert_clock_skew_total` | counter | `table` | The stored due times later than their bound, which the leader moved earlier (26.11 rule 9, 26.13 rule 10) |
| `hune_alert_retention_deleted_total` | counter | `table` | The rows that the retention deleted |
| `hune_alert_retention_lag_seconds` | gauge | `table` | The age of the oldest row of the table minus its key, or 0. The task reads it after each run with the index of 26.8. |
| `hune_alert_channel_tests_total` | counter | `channel`, `result` | The test sends (28.10) |

| Label | Values |
|---|---|
| `state` of `hune_alert_alerts` | `enabled`, `disabled`, `not_run` (a fault of 22.5), `invalid` (a class S fault) |
| `class` | `decided`, `no_data`, `error` |
| `backend` | `postgres`, `sqlite` |
| `kind` of `hune_alert_incidents_open` | `firing`, `error` |
| `kind` of `hune_alert_notifications_total` | `opened`, `raised`, `repeat`, `recovered` |
| `result` of `hune_alert_notifications_total` | `sent`, `failed`, `cancelled`, `suppressed` |
| `result` of `hune_alert_channel_tests_total` | `ok`, `failed` |
| `channel` | The names of the `channel` blocks (64 at most, 29.3). A row whose channel left the file keeps its old name, so the label can hold a name that is not a block of the file (T186). |
| `table` | `values`, `run_log`, `transitions`, `incidents`, `silences`; also `outbox` for `hune_alert_retention_deleted_total`. For `hune_alert_clock_skew_total`: `runs` (a `next_run_at`) and `outbox` (a `due_at`). |

The leader reads `hune_alert_incidents_open`, `hune_alert_members_open`, `hune_alert_outbox_pending` and `hune_alert_outbox_oldest_pending_seconds` from the state after each check of the lock session (26.10 rule 9). A read that fails keeps the last values. The buckets of the three histograms are the first list of 14.8. A unit test reads `/metrics` and checks the label set of each metric against these tables, as 14.8 says.

## 27. Access

Section 27 gives the access rules of the alert module. It uses the PEP, the resource tree, the questions and the modes of section 11. A bare number such as 11.21 names a paragraph of Parts 1 to 8. Section 30 gives the routes and their bodies. Section 29 gives the configuration keys.

### 27.1 Principle

1. The alert module adds two resource types and five actions to the action document of 11.18. It adds no mechanism: the PEP, the answer cache, the pool and the display filter of section 11 serve the alert routes.
2. Hune asks the PDP only at the routes of section 30. A create, a save and a restore check the sources and the channels that the document names (27.7). Hune never asks the PDP during a run, a send or a retention task.
3. The identity of a run is the service. The account of each source (8.12, 8a.13, 8b.13, 8c.14, 8d.12, 8e.14, 8f.14) bounds what a query reads. The key of each channel bounds what a send can do (section 28).
4. The subject of a save is the member `saved_by` of the version (22.15). Hune uses it for the audit only (14.11), never for a decision. In the mode `open`, it is `-`.
5. In the mode `authzen`, each alert route of section 30 has one line in the table of 27.8. A route with no line answers `403 forbidden` and writes the log line `access.no_rule` (11.21). The CI job `rust` fails when a route has no line.
6. With `alerting.enabled = false`, Hune publishes no alert action and asks no alert question. Each path of 30.3 then answers `404 alerting_disabled` at step 3 of 6.28, before the token check of step 5 and before any question (30.19, 30.20).

### 27.2 When Hune publishes the actions

Hune publishes the alert types, `alert.read`, `alert.control`, `channel.notify` and `alert.channel.write` when `alerting.enabled = true` (29.4). It publishes `alert.write` only when the store is editable (`storage.read_only = false`, 13.10), for a volume and for PostgreSQL. With `storage.read_only = true`, Hune thus publishes no `alert.write`, as it publishes no `dashboard.write` and no `source.query` (22.11).

Hune still publishes `alert.channel.write`. The list of the targets of a bot reads a remote service and writes no document of the store (28.6, 28.7). The item `source.query` of 11.18 keeps its types and its limits. When Hune publishes it with `alerting.enabled = true`, its description names the alerts too (27.5). A deployment with `alerting.enabled = false` serves the document of 11.18, byte for byte.

### 27.3 The resource tree

Hune adds two types to the tree of 11.15:

```text
service        access.identity.audience
├── folder     the id of a folder
│   ├── dashboard   the uid of a dashboard
│   └── alert       the uid of an alert
├── source     the id of a clickhouse, postgres, mongodb, kafka, prometheus, mysql or redis block
└── channel    the name of a channel block
```

The type `alert` has the depth 2, below `folder`. The type `channel` has the depth 1. P 4.1 permits the depth 4, so Hune still uses 2 of 4.

An alert uid follows the uid rule of 4.3: `^[a-z0-9][a-z0-9-]{0,39}$`. A channel name follows the same rule (29.3). These ids have only characters that P 5.2 does not encode. Alert uids and dashboard uids are two name spaces (22.9).

Alerts and dashboards share the folders (22.16). A grant of an alert action on a folder covers each alert of the folder, now and later (P 4.3). A grant of a dashboard action gives no alert action, and a grant of an alert action gives no dashboard action. An alert is always in a folder (22.17), so the node `_root` has no alert.

The PDP never gets the kind of a source, the type of a channel or a member of an alert document. A rule of the PDP names the uid, the folder id, the source id or the channel name.

### 27.4 The chain of ancestors and the two storage backends

The chain of an alert comes from the in-memory catalog, never from a value of the request (11.16, P 4.5). The folder of an alert comes from the catalog entry of its uid, not from the URL and not from the body. This is the form of the alert `api-errors` in the folder `api`, for the service `dashboards`. The channel `ops-telegram` has the type `channel` and the service alone in `ancestors`.

```json
{ "type": "alert", "id": "api-errors",
  "properties": { "ancestors": [ { "type": "service", "id": "dashboards" },
                                 { "type": "folder", "id": "api" } ] } }
```

The text form of the chain is `service:dashboards/folder:api/alert:api-errors`. The options route uses `folder:api/alert:api-errors` (11.16, 27.15).

The mapping of 11.17 gets two rows:

| Node | Volume backend | PostgreSQL backend |
|---|---|---|
| `alert:<u>` | The file `<path of the volume>/<f>/<u>.alert.json` (22.10), whose member `uid` is `<u>` | The row of the table `hune_alerts` with the uid `<u>` and the folder id `<f>` (22.13) |
| `channel:<c>` | The block `channel "<c>"` of the configuration | The block `channel "<c>"` of the configuration |

A volume alert has the chain of any alert: the chain never names the store.

A move changes the chain of an alert, as for a dashboard (11.17). The grants on the old folder stop to apply to it, and the grants on the new folder apply at once. A write operation gives the store the folder of the chain that the PDP saw. The store refuses the write with `409 conflict` when the current folder of the uid is another folder (30.7 step 7).

### 27.5 The action document

With `alerting.enabled = true`, the document of 11.18 changes in the places below. The type `folder` gets the description "One folder of dashboards and alerts, by its id."

Added to `resource_types`, after `source`:

```json
{ "name": "alert", "parent": "folder",
  "description": "One alert, by its uid." },
{ "name": "channel", "parent": "service",
  "description": "One notification channel of the configuration, by the name of its block." }
```

The item `source.query`, when Hune publishes it, gets this description. Its types and its limits do not change:

```json
{ "name": "source.query", "resource_types": ["service", "source"],
  "description": "Run SQL that is not saved on this source. Save dashboards whose SQL uses this source, and alerts whose queries use this source.",
  "limits": ["max_rows", "max_duration"] }
```

Added to `actions`, after `source.query` (or after the last action of 11.18 that Hune publishes), in this order. Hune leaves out `alert.write` when 27.2 says so:

```json
{ "name": "alert.read", "resource_types": ["service", "folder", "alert"],
  "description": "List and open alerts. Read their versions, stored values, run log, incidents and silences. It gives no result of a send." },
{ "name": "alert.write", "resource_types": ["service", "folder", "alert"],
  "description": "Create, change, move, restore and delete alerts. Check a draft. Run a draft once, with source.query on each of its sources." },
{ "name": "alert.control", "resource_types": ["service", "folder", "alert"],
  "description": "Enable and disable an alert. Create and cancel the silences of an alert, or of a folder. It gives no right to change an alert." },
{ "name": "channel.notify", "resource_types": ["service", "channel"],
  "description": "Name this channel in the notify list of an alert. Read the results of its sends, and send its test message." },
{ "name": "alert.channel.write", "resource_types": ["service", "channel"],
  "description": "Name a new destination of this bot in an alert, and list the targets that the bot can reach." }
```

Added to `resources`: one item for each `channel` block, with the `path` `channel:<name>` and the `label` of the key `label` of the block (29.5). The list of `resources` is sorted by `path` in byte order, so the channels come before the sources.

These rules apply:

- The two types, the alert actions of 27.2 and the changed descriptions are in the document only with `alerting.enabled = true`. The order of the actions is the order above.
- The alert actions declare no limit. No question of an alert action has `context.usage` (P 6.4). A `true` answer for an alert action with a ceiling gives `403 forbidden` and the log line `access.ceiling_unenforceable` (11.24).
- The document lists each channel name and label. A channel name is thus never a secret, as a source id is not (11.18).
- `alert.channel.write` is a separate action. A grant of `channel.notify` gives no right to name a new destination, and a grant of `alert.channel.write` gives no right to send (27.6).
- `alert.read` covers the versions of an alert, so no `alert.history` action exists. `server.history` stays the ceiling of the alert history (27.11).
- No route gives an alert as a file, so no `alert.export` action exists. `server.export` does not apply to alerts.

The check of 11.19 gets these rows:

| Protocol rule | The added items |
|---|---|
| P 5.2: a type name has 1 to 32 characters, `a` to `z` first, then `a` to `z`, `0` to `9` or `_`, not `service`. | `alert`, `channel`. |
| P 5.2 and P 4.1: no cycle, depth 4 at most. | Depths 2 and 1. |
| P 5.2: an action name has parts of `a` to `z`, `0` to `9` and `_`, with `.` between them. | `alert.read`, `alert.write`, `alert.control`, `channel.notify`, `alert.channel.write`. |
| P 5.2: `resource_types` of an action holds `service` or declared types, each one time. | Yes. |
| P 5.2: a resource path is `<type>:<id>` segments. | `channel:<name>`. The name rule needs no encoding. |
| P 5.3c: 64 KiB, 64 actions, 16 types, 256 resources, a label of 60 characters, a description of 300 characters. | At most 11 actions, 5 types and 128 resources (64 sources and 64 channels). Each description of 27.5 has less than 160 characters. |
| P 5.4: labels and descriptions in English. | Yes. |

A unit test builds the document with `alerting.enabled = true`, 64 sources and 64 channels, each with a label of 60 characters of 4 bytes. It checks each row of the two tables of 11.19, and that the document stays under 64 KiB.

### 27.6 The meaning of each action

| Action | Gives | Does not give |
|---|---|---|
| `alert.read` | The list and the read of an alert. Its versions, within `server.history`. Its status, its stored values and its run log. Its incidents, their message rows without the results of the sends, and the silences that cover it (27.11). | A change of an alert or of a state. The result of a send (`channel.notify`). |
| `alert.write` | A create, a save, a move, a restore and a delete of an alert. The validate route. The dry run and the run query, with `source.query` on each source (27.12). | A source or a channel in a saved document: a save also needs `source.query` and `channel.notify` (27.7). An enable, a disable or a silence. |
| `alert.control` | The control route (`enabled` only). The create and the cancel of a silence of the alert, or of the folder when the grant is on the folder (27.10). | A change of another member. A read: the read routes need `alert.read`. |
| `channel.notify` | The name of the channel in `notify` at a save. The results of the sends of the channel. Its test message (27.12). | A message outside a saved alert. The alert part of a send row (`alert.read`). A new destination of a bot in an alert (`alert.channel.write`). |
| `alert.channel.write` | The list of the targets that the bot of the channel can reach, and the find of a chat (27.12). A destination of this bot that is new or changed in a saved alert (27.7). The mark `writable` of a bot in the list of channels (30.17). | A send, a test or the results of the sends (`channel.notify`). A change of the keys of the channel: only the operator changes the file. |
| `source.query` (11.18) | The source in a query of an alert at a save. The queries of a dry run and the query of a run query on the source (30.12a). | A ceiling for the runs: a save refuses a ceiling (27.7). |

### 27.7 Where Hune checks

Hune checks the access to an alert at a save and never at a run (27.1). A create, a save and a restore ask these questions:

1. `alert.write` on the node of the alert: `folder:f` at a create, `alert:uid` at a save and at a restore (as 11.21 for dashboards).
2. `source.query` on S(s) for each source that the document names.
3. `channel.notify` on C(c) for each channel that the document names.
4. `alert.channel.write` on C(c) for each channel that has a destination that is new or changed (rule below).

A create is thus a decision on the folder, and a save is a decision on the item. The PDP policy decides whether a grant on the folder covers its alerts. These rules follow:

- A destination is the pair of a channel and a `to` in an object item of `notify` (22.2). It is new when the stored version of the alert has no such pair. A create and a restore of a deleted alert have no stored version, so each destination is new. A restore of a version compares with the current version.

  An edit of `label` only is not a change. The question 4 is one question for each channel that has a new destination. A save that keeps the destinations asks no question 4. So an author with no `alert.channel.write` can still edit the other members of an alert (D190).
- The questions 2 and 3 apply at each save, also when the queries and `notify` did not change. A document with `enabled = false` gets the same questions: a disabled alert keeps its power.
- The answer for `source.query` on S(s) MUST carry no ceiling (`max_rows`, `max_duration`) at a create, a save and a restore. A ceiling gives `403 forbidden` and the log line `access.ceiling_unenforceable` with `action = "source.query"`.
- The reason: a run has no viewer, so no ceiling of a person can bound it. Without this rule, a subject with a ceiling could save a query that reads more than the ceiling permits.
- A move, a delete, a control, a silence and a validate ask neither question 2, question 3 nor question 4 (27.8).
- Hune asks the PDP nothing at a run. A change of a grant has no effect on an alert that is saved. To stop an alert, disable it with `alert.control` or delete it with `alert.write`. Section 31 names this limit.
- A run uses the account of the source of each query and the key of each channel. The PDP never sees the subject of a run.
- A dry run applies the ceilings of the answers for `source.query` to its own queries (27.12). It saves nothing, so the refusal of a ceiling does not apply to it.

### 27.8 The questions of each route

This table is the table of 11.21 for the alert routes, in the mode `authzen`. It uses the notation of 11.21, and adds these items:

- A(u) is the node `alert:u` with the chain service, `folder:<folder of u>`. C(c) is the node `channel:c` with the chain service.
- "Named" means named by the pre-pass of 27.9. "Display" means questions for the display filter only (27.14).

| Route | Others | Use | Ceilings that apply |
|---|---|---|---|
| `GET /api/alerts`, with its parameters | none | none; display questions of 27.14 | none |
| `POST /api/alerts` (create in the folder f) | `source.query` on S(s) for each source named; `channel.notify` on C(c) for each channel named; `alert.channel.write` on C(c) for each channel with a destination | `alert.write` on F(f) | none; a ceiling of `source.query` refuses (27.7) |
| `GET /api/alerts/{uid}` | none | `alert.read` on A(uid) | none |
| `PUT /api/alerts/{uid}` | `source.query` on S(s) for each source named; `channel.notify` on C(c) for each channel named; `alert.channel.write` on C(c) for each channel with a new destination | `alert.write` on A(uid) | none; a ceiling of `source.query` refuses (27.7) |
| `DELETE /api/alerts/{uid}` | none | `alert.write` on A(uid) | none |
| `GET /api/alerts/{uid}/history`, with its parameters | none | `alert.read` on A(uid) | none |
| `GET /api/alerts/{uid}/history/{n}` | none | `alert.read` on A(uid) | none |
| `POST /api/alerts/{uid}/restore` | `alert.read` on A(uid); `source.query` on S(s) and `channel.notify` on C(c) for each source and channel of the restored version; `alert.channel.write` on C(c) for each channel with a new destination | `alert.write` on A(uid) | none; a ceiling of `source.query` refuses (27.7) |
| `POST /api/alerts/{uid}/move` (to the folder f2) | `alert.write` on A(uid) | `alert.write` on F(f2) | none |
| `POST /api/alerts/{uid}/control` | none | `alert.control` on A(uid) | none |
| `POST /api/alerts/validate` | none | `alert.write` on A(uid) for a body with `uid`; on F(f) for a body with `folder` | none |
| `POST /api/alerts/dry-run` | `source.query` on S(s) for each source named | `alert.write` on A(uid) for a body with `uid`; on F(f) for a body with `folder` | `max_rows`, `max_duration` of each answer for `source.query`, on the queries of its source |
| `POST /api/alerts/run-query` | `source.query` on S(s) for each source that the query names | `alert.write` on A(uid) for a body with `uid`; on F(f) for a body with `folder` | `max_rows`, `max_duration` of each answer for `source.query`, on the query |
| `GET /api/alerts/{uid}/values` | none | `alert.read` on A(uid) | none |
| `GET /api/alerts/{uid}/runs` | none | `alert.read` on A(uid) | none |
| `GET /api/alert-values?folder=<f>` | none | the display questions of 27.14 for the alerts of F(f) | none |
| `GET /api/incidents`, with its parameters | none | none; display questions of 27.14 | none |
| `GET /api/incidents/{id}` | none | `alert.read` on A(u), with u the alert of the incident; display questions of 27.11 for the results of the sends | none |
| `GET /api/silences` | none | none; display questions of 27.14 | none |
| `POST /api/silences` | none | `alert.control` on A(uid) for a body with `uid`; on F(f) for a body with `folder` | none |
| `DELETE /api/silences/{id}` | none | `alert.control` on the node of the silence: A(u) or F(f) | none |
| `GET /api/channels` | none | none; display questions of 27.14 | none |
| `GET /api/channels/{name}/sends` | none | `channel.notify` on C(name); display questions of 27.12 for the title and the text of each item | none |
| `POST /api/channels/{name}/test` | none | `channel.notify` on C(name) | none |
| `GET /api/channels/{name}/targets` | none | `alert.channel.write` on C(name) | none |
| `GET /api/channels/{name}/targets/find` | none | `alert.channel.write` on C(name) | none |
| `GET /api/session` | none | none (token only, 11.29) | none |

Rules for the table:

- Hune asks the others first, in one Access Evaluations request (P 10.1a). A `false` answer for one of them gives `403 forbidden`, and Hune does not ask the use. Then Hune asks the use. Hune removes each repeated question and each other permission that equals the use.
- A create, a save, a validate, a dry run and a run query ask their questions before the checks (11.20). Thus a `403` comes before a `422`.
- A restore asks the use alone first, before it reads the version. A `false` answer gives `403`, and Hune reads nothing. Then Hune reads the version, validates it, and asks the others and the use of the table (as 11.21).
- A restore reads a version, and `alert.read` covers the versions. So `alert.read` is another permission of the restore, as `dashboard.history` is for a dashboard (11.21).
- A move reads no document. It asks no `source.query` and no `channel.notify`: the document does not change, and the identity of the runs stays the service.
- A move asks no `alert.read`. A subject with `alert.write` on two folders can thus move an alert to the folder where it has `alert.read`, and then read the alert. Give `alert.write` on a folder only to people who may read its alerts.
- The validate route asks the use only. It runs no query and sends nothing, as `validate_only` (11.21).
- The two routes of the targets ask `alert.channel.write` on C(name) only. They ask no `channel.notify`: a subject can have one right and not the other. A name that the configuration does not hold gives `404 not_found` before the question (27.13 rule 8). Hune asks before it reads the type of the channel, so a subject with no right learns nothing of the type (30.17).
- The dry run asks no `channel.notify`, because it sends nothing. It asks no `alert.read`, because it reads no state of the alert (24.11). The run query route asks the same questions as the dry run (27.12).
- These write routes never use a kept answer (11.27). They are create, save, delete, restore, move, control, validate, dry run, run query, silence create, silence cancel and test. The two routes of the targets never use one, because they read a remote service. The read routes use the kept answers.
- `HEAD` of a `GET` route asks the questions of that `GET` route (6.2). No dashboard route asks an alert action, and no alert route asks a dashboard action.
- The parameters of a list (`folder`, `uid`, `limit`, `after`) choose the items that Hune examines. They never change the questions for one item (11.21).

### 27.9 The pre-pass of a document

A create and a save need the sources and the channels of the document before the decision, and a dry run needs its sources (27.8). The decision comes before the validation (11.20). Hune thus reads the names in a pre-pass. The pre-pass reads the JSON text of the member `document` of the body (30.10) after the syntax check of step 6 of 11.20. It builds no typed document.

The pre-pass collects these values:

1. The value of each member `source` of each object item of the top-level array `queries`, when the value is a JSON string.
2. The value of the member `source` of an object member `lookup` of such an item, when it is a JSON string. The validator refuses `lookup` (23.4), and the pre-pass reads it so that no change of 23.4 can open a gap.
3. The pre-pass takes each JSON string item of the array `channels` of each object item of the top-level array `notify`. It also takes the value of the member `channel` of each object item of that array, when the value is a JSON string.
4. The member `to` of each object item of that array, when it is a JSON string and the member `channel` is a JSON string. With the channel, it makes a destination. The pre-pass keeps the pairs for the channels that the configuration declares.

The pre-pass keeps only the ids that the configuration declares, each one time: a source block of any kind, or a `channel` block. It keeps the sources in the order of their first value, then the channels in the order of their first value. An id that the configuration does not declare never goes to the PDP.

These rules close the pre-pass:

- It applies no parse limit. It reads each item of `queries` and of `notify`, also above 8 queries, 4 escalation steps or 8 channels. It reads a member that occurs two times at both places. Thus it never reads less than the validator can resolve.
- A value that is not a string gives nothing. So does an item that is not an object, or a `queries` or a `notify` that is not an array. The validator gives `wrong_type` there, and it resolves no source and no channel there (23.25).
- A document that names no declared source and no declared channel asks the use alone. The validation then gives its `422`.
- The work is linear in the bytes, and the document has `MAX_ALERT_BYTES` at most (22.22). 27.20 gives the bound of the questions.
- After the validation, Hune compares the valid document with the questions of the decision. For a create, a save and a restore, each source and each channel of the document that the configuration declares MUST be in the questions. Each declared channel with a new destination MUST also have the question 4 (27.7). An undeclared id is a class C fault (22.5).
- For a dry run, each declared source of the valid document MUST be in the questions. The dry run asks no channel question (27.8), so no channel check applies to it.
- A gap gives `500 internal_error` and the log line `access.prepass_mismatch` (14.7), and Hune writes nothing. Only a fault of Hune gives a gap, because the pre-pass never reads less than the validator.
- In the mode `open`, Hune runs no pre-pass and asks nothing.

The order of 11.20 applies: body and syntax, pre-pass, catalog lookup, decision, validation, effect. These are the reasons:

- The validator reads the kind of each named source: the dialect of 7.18, and the member `instant`, which only a `prometheus` source accepts (23.4). `GET /api/sources` gives the kind only to a subject with `source.query` (11.25). A validation before the decision could thus show the kind of a source to a subject that has no right on it.
- The pre-pass comes before the catalog lookup. Thus a uid or a folder that exists and one that does not exist get the same work before the decision (27.13).
- The pre-pass never under-reads, so the path "the pre-pass cannot read the document" of 11.21 does not exist for an alert. A refused subject gets the `403` before each `422` that depends on a source.

The validate route has no pre-pass and asks the use only (27.8). A subject with `alert.write` and no `source.query` on a source can thus learn the kind of that source from a `422` of validate. For a `mongodb`, `kafka` or `redis` source, it also tells if a name is in the lists of the source. The name can be a database, a collection, a topic, a group or a key. `validate_only` has the same limit for a dashboard (11.21). The threat table (31.5) names it in T151.

Section 32 tests the pre-pass with a corpus test. The test compares the values of the pre-pass with the sources and the channels of each valid fixture.

### 27.10 The control route and the silences

The control route changes the member `enabled` only, and writes a version of the kind `enable` or `disable` (22.18, 30.9). These rules apply:

- The use is `alert.control` on A(uid). The route has no other permission.
- It never asks `source.query` or `channel.notify`. A person with `alert.control` cannot add a source or a channel, because the route changes no other byte.
- An enable gives the alert back the power of its document. A subject with the checks of 27.7 saved that document, or a subject in the mode `open` saved it. 22.18 gives the checks of an enable.

A silence is a state row (25.13). These rules apply:

- A silence of an alert (body `uid`, with or without `series`) needs `alert.control` on A(uid). A grant on the folder of the alert covers it (P 4.3).
- A silence of a folder (body `folder`) needs `alert.control` on F(f). Grants on each alert of the folder do not give it, because it also covers the alerts that the folder gets later.
- A cancel needs `alert.control` on the node of the silence: A(u) for a silence of an alert, F(f) for a silence of a folder. Hune reads the silence row by its id before the decision (27.13).
- The Silence button of a card and of a group card makes a silence of `alerting.quick_silence` (29.4). It asks the questions of `POST /api/silences`.
- `alert.read` lets a subject list the silences that cover the alerts that it can read (27.14).

### 27.11 What a reader of `alert.read` sees

`alert.read` on an alert covers these items:

- The document and each version (22.19), within the ceiling `server.history` (27.19).
- The status of the alert: the state, the level, the series, `escalation`, `next_run_at` and `last_run` (30.4).
- The stored values and the run log (24.9, 24.10).
- The incidents of the alert, with their series, their levels and their transitions (25.15).
- The message rows of these incidents: the kind, the step, the channel name, the due time and the fixed text (25.10). The result of each send is not covered.
- The silences that cover the alert: its own silences and the silences of its folder.

These are the reasons. A person who reads the document can read each version of it. The values, the run log and the incidents come from the same alert. A second action for them would give no new protection.

`alert.read` thus gives the series keys and the values of the condition, from the sources of the alert. It gives them whatever the subject can read on these sources, as `dashboard.read` gives the result of a stored query (11.21). The author of a policy gives `alert.read` with this fact in mind.

The member `escalation` of the status gives the steps whose time came (25.8). It never gives the result of a send, so `alert.read` covers it.

The result of a send is each fact that the answer of the channel decides (28.9). These facts are the states `sent` and `failed`, the count and the times of the attempts, and the code of the channel. It shows only to a subject with `channel.notify` on the channel of the row. The other members of a message row show with `alert.read`. 30.15 names the members of each part.

The answer of `GET /api/incidents/{id}` follows these steps:

1. Hune reads the incident row by its id. This read comes before the decision (27.13).
2. The use is `alert.read` on A(u), with u the alert of the incident. For an alert that the catalog does not hold (a deleted alert), the node is the service, with the match `node`.
3. After a `true` answer, Hune finds the distinct channels of the message rows of the incident. They are at most 64, the `channel` blocks (29.3). It asks `channel.notify` on C(c) for each one, in one call of `Pep::display`. A channel that the configuration does not hold counts as `false`.
4. The answer holds the result of each send only for the rows of a channel with `true`.

### 27.12 The channel routes, the validate route, the dry run and the run query

The channel routes:

- `GET /api/channels` lists the channels with `true` for `channel.notify` (27.14). A subject without it on a channel sees no card for that channel.
- An item of this list gives the result of the last send of the channel (30.17). It has no alert part: no uid, no title and no text.
- `GET /api/channels/{name}/sends` needs `channel.notify` on C(name). Each item has the end time, the uid of the alert, the message word, the status of the row and the delivery text of 28.9. These parts need `channel.notify` only.
- The title of the alert and the frozen text of the message also need `alert.read` on A(u). They hold data of the alert: the title of the document, and the series keys and the values (27.11). Hune asks with the procedure of 27.14 for the alerts of the items of one answer. An item of an alert that the catalog does not hold asks `alert.read` on the service, with the match `node`.
- An item with no `alert.read` keeps its other parts, with `null` for the title and the text. The subject thus sees the traffic of a channel that it can use, and no data of an alert that it cannot read.
- The uid shows without `alert.read`. Each message of the channel holds it (28.3), so each reader of the channel sees it, and it holds no data of a source. It tells that the alert exists: T156 names this residual risk.
- `GET /api/channels/{name}/targets` and `GET /api/channels/{name}/targets/find` need `alert.channel.write` on C(name) and no other permission. The list of channels gives the mark `writable` of each bot from the display answer for `alert.channel.write` (27.14). A subject with no such right sees `writable` = `false` (30.17).
- `POST /api/channels/{name}/test` needs `channel.notify` on C(name). It sends the test text of 28.10 through the key of the channel. The subject cannot choose a text: the text is fixed, or it is the real message of the draft. The test writes no state (28.10).

The validate route needs `alert.write` on the node of the body only. It runs no query, sends nothing and writes nothing. It gives the errors of the document (30.11).

The dry run:

- The use is `alert.write` on the node of the body: A(uid) or F(f). The others are `source.query` on S(s) for each source that the pre-pass names.
- A `false` answer for one source gives `403 forbidden` with the body of 6.7. Its member `action` is `alert.write`, the use of the route (11.30, 27.19). The refused question does not change `action`, so the answer names no source. Hune then runs no query. A panel preview gives `source.query`, because that action is the use of the preview (11.21).
- The ceilings of the answer for S(s) apply to each query of the dry run on S(s), as for the preview (11.24, 7.99). The effective limit is the lower of the ceiling and of the key of the source.
- A query above an effective limit that a ceiling gave stops the dry run. The answer is `403 ceiling_exceeded` with `action = "source.query"` (6.8, 11.24).
- A subject thus sees in a dry run only values that the panel preview can give it. The page names the refused sources from `GET /api/sources` (11.25), because the answer of the server names no source (11.30).

The run query route (30.12a):

- It asks the questions of the dry run. The use is `alert.write` on the node of the body: A(uid) or F(f). The others are `source.query` on S(s) for each source that the pre-pass of 27.9 names in the query.
- It asks no `channel.notify` and no `alert.read`. A subject with `alert.read` only gets `403 forbidden` with `action` equal to `alert.write`. A subject with `source.query` only gets the same answer.
- The ceilings of the answer for S(s) apply to the query. A query above an effective limit gives `403 ceiling_exceeded` with `action = "source.query"`, as in the dry run.
- A subject with both rights sees the first rows of the result and, for a refusal of the source, its text (30.12a). The preview of a panel gives the same data and the same text (6.7), so the route gives no new data.

### 27.13 The unknown-uid rule for alerts

An id that does not exist must give no information to a subject without the right to see it. This holds for an alert uid, a folder id, an incident id and a silence id. Hune applies the rules of 11.23 with these changes, in the mode `authzen`:

1. A route names an alert uid that the catalog does not hold. Hune asks `alert.read` on the service, with the match `node`. A `false` answer gives `403 forbidden`, and a `true` answer gives `404 not_found`. A PDP failure gives `503 pdp_unavailable`.
2. Hune asks this question at each request. It never uses a kept answer, and the library keeps no answer to it (11.27).
3. Rule 1 also applies to a folder id that the catalog does not hold. It can be the folder of a create, of a draft or of a silence, or the target of a move.
4. Rule 1 also applies to an incident id and a silence id that the state does not hold.
5. On a write route, the question of rule 1 is the use of one operation. Its others are the other permissions of the route that name only items that exist: `source.query` and `channel.notify` of the pre-pass, and `alert.write` on A(uid) for a move to an unknown folder. Hune keeps only the others whose action the action document publishes (27.2). Hune never asks a question about an item that does not exist.
6. `POST /api/alerts` can name a uid that the store holds in any folder, also a deleted alert (22.15). After a `true` answer for the use, Hune asks `alert.read` on A(uid) of that alert. It takes the folder of the last version, from `Store::history(uid, None, 1)` (section 5). A `false` answer gives `403 forbidden`, and a `true` answer gives `409 already_exists`. Only `not_found` of this read tells that the uid is new. Another failure of the read gives its error, for example `503 storage_unavailable`.
7. A version that the alert does not hold gives `404 not_found`, after a `true` answer for the use (11.23, rule 4).
8. A channel name that the configuration does not hold gives `404 not_found` and no question.

The `403` of rules 1 to 4 is the `403` of each other refusal of the route. It has the same status, headers and body, and the member `action` of 27.19. Before the decision, Hune does the same work for an item that exists and for one that does not exist. A silence cancel and an incident read each do one read by primary key before the decision: the silence row, or the incident row. These two reads are the exceptions to rule 6 of 11.23. Each one is bounded, also for an id that does not exist.

The request count and the time of the PDP calls can still show that an incident id or a silence id exists. This limit has the class of the limit of 11.23 (12.18). In the mode `open`, each unknown item gives `404 not_found` and no question.

### 27.14 The display filter

The display filter of 11.25 applies to the alert lists, with `alert.read` in place of `dashboard.read`. It is for the display only. The server checks each operation again (27.8).

The list of alerts (`GET /api/alerts`) uses this procedure:

1. Hune asks `alert.read` on F(F) for each folder F of the catalog, in one call of `Pep::display`.
2. A folder with `false` is hidden, with each of its alerts.
3. For each visible folder, Hune asks `alert.read`, `alert.write`, `alert.control` and `dashboard.write` on F(F), each with one call of `Pep::check`. It skips `alert.write` and `dashboard.write` for a folder of a read-only store. These calls run at the same time, within the pool of 11.13.
4. A folder with `true` for `alert.read` in step 3 shows with each of its alerts (P 4.3).
5. For the alerts of the other visible folders, Hune asks `alert.read` on A(u) of each alert u, in one call of `Pep::display`. An alert with `true` shows.
6. Each visible folder and each visible alert carry the flags of 27.15a.

One page asks at most 200 questions in step 5. When a page reaches this bound, it holds the items that Hune found and a `next` value (6.24). The steps 1 and 3 ask for each folder of the page: on the first page, each folder of the catalog, at most `MAX_FOLDERS` (5.7). A visible folder with no alert is in the answer, because the page offers New alert in it (27.15a).

The other answers:

| Answer | Question |
|---|---|
| `GET /api/alerts/{uid}`, its flags | `alert.write` and `alert.control` on A(uid), one call of `Pep::check` each, after the `true` answer for the use. No `alert.write` question for an alert of a read-only store. |
| `GET /api/incidents` | Steps 1 to 5 above, for the alerts of the incidents of one page, with `alert.read` only in step 3. An incident shows when its alert shows. An incident of an alert that the catalog does not hold shows when `alert.read` on the service (match `node`) is `true`. |
| `GET /api/silences` | A silence of an alert shows when the alert shows, by the procedure of `GET /api/incidents`. A silence of a folder F shows when the display answer for `alert.read` on F(F) is `true`: the reader of one alert of F sees the silences that cover it. |
| `GET /api/alert-values?folder=<f>` | Steps 1 to 5 above, for the folder f only. The merged chart holds only the alerts that show. A folder that does not show gives the answer of an unknown folder (27.13). |
| `GET /api/channels` | `channel.notify` on C(c) for each channel c, in one call of `Pep::display`. A channel has no node below it. A channel with `true` is in the list. |

One page of incidents or of silences asks at most 200 questions, as a page of alerts. The channel list asks at most 64 questions. A PDP failure during a list gives `503 pdp_unavailable`, and a list never shows a result that a failure made empty (11.25).

The list of folders (`GET /api/folders`) keeps the questions of 11.25, with `dashboard.read`. The alert page does not use it: it reads its folders from the list of alerts.

In the mode `open`, each item shows, and the flags follow 27.15a.

### 27.15 The options route

The options route of 11.26 gets two types:

| `type` | Children | `label` | `has_children` | Actions asked for each child, in order |
|---|---|---|---|---|
| `alert` | The alerts of the folder of `parent` | The `title` of the alert, cut to 60 characters | `false` | `alert.read`, `alert.write`, `alert.control` |
| `channel` | The `channel` blocks | The key `label` of the block | `false` | `channel.notify` |

The parameter `parent` of the type `alert` is the path `folder:<id>`. The type `channel` has no `parent`. The parent `folder:_root` has no alert, so it gives an answer with no item (P 5.7).

The type `folder` asks five actions in this order: `dashboard.read`, `dashboard.write`, `alert.read`, `alert.write` and `alert.control`. It stops at the first `true` answer. Hune asks the alert actions only when it publishes them (27.2). Each other rule of 11.26 stays: the query string, the limit of 50 items, the cursor and the bound of 200 questions.

With `alerting.enabled = false`, `type=alert` and `type=channel` give `400 invalid_options_request`, as any unknown type does.

The options route serves the policy editor of the portal (P 5.6). The alert page never calls it. The page learns its controls from the flags of 27.15a.

### 27.15a The flags of the alert page

| Flag | On | Action | Question |
|---|---|---|---|
| `access.write` | Each alert and each visible folder | `alert.write` | In a list: the answer of step 3 of 27.14 for the folder. In the read of one alert: the answer on A(uid). `false` with no question for a read-only store. |
| `access.control` | Each alert | `alert.control` | As `access.write`. `false` with no question for a read-only store, because a control writes a version (27.18). |
| `access.silence` | Each alert and each visible folder | `alert.control` | The same answer as `access.control`, for a read-only store too: a silence is a state row (27.10). |
| `access.history` | Each alert | none | No question: `true` when `server.history` is `true` and the store is editable. |
| `access.rename` | Each visible folder | `dashboard.write` | The answer of step 3 of 27.14, as for `PUT /api/folders/{id}` (11.21). `false` with no question for a read-only store. |

The page uses the flags in this way:

- `access.write` shows the edit mode of the builder, Save, Delete, Move and Restore. The Dry run is active with it, and else not active, with its tooltip (30a.14). `access.write` of a folder shows New alert in that folder.
- `access.control` shows Disable and Enable. `access.silence` of an alert shows Silence on its card and in its workspace. `access.silence` of a folder shows Silence on its group card.
- `access.history` shows the versions of the workspace. `access.rename` of a folder shows Rename the group (30a.6).
- A viewer with `alert.read` only gets no control. An alert of a read-only store keeps Silence and gets no Disable.

In a list, an alert carries the flags of its folder, as a dashboard does (11.25). An alert that shows by a grant on the alert alone can thus show fewer controls in the list than in its workspace. The read of the alert asks on A(uid) and gives the exact flags.

In the mode `open`, `access.write` and `access.control` are `true` with an editable store and `false` with a read-only store. `access.silence` is `true` for each alert and each folder. `access.history` is the value of `server.history` with an editable store, and `false` with a read-only store. `access.rename` follows `access.write`.

### 27.16 The PDP down, slow or wrong

The table of 11.28 applies to each alert question without change. Hune fails closed (P 10.3). These rules apply:

- A failure of the PDP during a write route gives `503 pdp_unavailable`. Hune then writes nothing, runs no query and sends nothing. The write routes are the routes of 27.8 that never use a kept answer.
- A failure during a list, an incident read or a page of sends gives `503 pdp_unavailable`. Hune never gives an empty list or a part of an answer in its place.
- A kept answer serves a read route during an outage, until its `cache_ttl` ends (11.28).
- A slow PDP makes each operation wait, three times `access.pdp.timeout` at most for each PDP request (11.13). The deadline of a dry run starts after the decision.
- An outage of the PDP has no effect on the runs, the scheduler, the incidents, the sends and the retention. Hune asks the PDP nothing there (27.1). It never changes `/readyz` (11.28).

### 27.17 The mode `open`

In the mode `open`, each check of section 27 is off, as the check of `source.query` is (11.3). This table lists the features that `access.mode` changes for the alert module. A feature that it does not name is the same in both modes.

| Feature | `open` | `authzen` | Rule |
|---|---|---|---|
| Questions of the alert routes | Off. | On. | 27.8 |
| Checks at a save: `source.query`, `channel.notify` and the refusal of a ceiling | Off. | On. | 27.7 |
| Display filter of the lists | Off. Each item shows. | On. | 27.14 |
| Results of the sends in an incident and in the sends of a channel | Each one shows. | `channel.notify` on the channel. | 27.11, 27.12 |
| Flags of the page | They follow the store. | Questions. | 27.15a |
| Unknown alert uid, folder id, incident id or silence id | `404`, no question. | `403` or `404` (27.13). | 27.13 |
| Subject in a version, a silence and the audit | `-` | The claim `sub`. | 14.11 |
| Alert types and actions in the action document | The document answers 404. | Published (27.2). | 11.18 |
| Start warning W16 | Yes, when `alerting.enabled = true`. | No. | 29.9 |
| Identity of a run, run budgets, the constants of 30.21 | Same. | Same. | 27.1, 29.4 |

In the mode `open`, each request that reaches `server.listen` can save an alert on any source and any channel. The queries of the alert run with the account of Hune, and its messages hold the title, a text of the author (28.3). Each request can also run a dry run, test any channel, enable, disable and delete any alert, and create and cancel any silence. With `storage.read_only = true`, no request writes an alert, but each request can read each alert, test each channel and create and cancel each silence.

The mode `open` is thus safe only behind a proxy that authenticates each request (12.5, 12.6). The threat table (31.5) states this. The warning W16 comes after W1 at each start (29.9).

The text of 12.5 gets this paragraph: "With `alerting.enabled = true`, each request that reaches `server.listen` can also save an alert. The alert runs its queries on each source with the account of Hune, and sends messages through each channel."

### 27.18 A write into a read-only store

An alert of a read-only store is read and run, and never written (22.11). The rules of 11.35 apply to alerts, with `alert.read` in place of `dashboard.read`:

1. The rule covers a create, a save, a delete, a restore, a move and the control route.
2. The rule also covers a draft: a validate and a dry run whose body names a uid or a folder.
3. A control writes a version, so it is a write.
4. Hune knows the state of the store from the configuration, with no read of the store. In the mode `open`, it answers `403 read_only_store` at once.
5. In the mode `authzen`, Hune asks one question first: `alert.read` on A(uid), or on F(f) for a folder. It uses no kept answer (11.27).
6. A `false` answer gives the `403 forbidden` of any other refusal of the route, with the `action` of 27.19. A `true` answer gives `403 read_only_store`. Hune never asks `alert.write` or `alert.control` for such a target.
7. The flags `access.write` and `access.control` of an alert of a read-only store are `false`, with no question. Its history routes and its restore answer `403 history_disabled`, because a read-only store keeps no history (22.11, 30.8).
8. A silence create, a silence cancel and a channel test are not writes into a store. They work with a read-only store.
9. With `storage.read_only = false`, no rule of this section applies. The key `storage.read_only` is the one switch, for a volume and for PostgreSQL (13.10).

### 27.19 Errors of the access layer

The codes of 11.30 apply to the alert routes. The member `action` of `forbidden` is the action of the use of the route:

| Route | `action` |
|---|---|
| The read of an alert, its history, its values and its run log; the read of an incident | `alert.read` |
| Create, save, delete, restore, move, validate and dry run | `alert.write` |
| Control, silence create and silence cancel | `alert.control` |
| The sends of a channel and the test of a channel | `channel.notify` |
| The targets of a bot and the find of a chat | `alert.channel.write` |

The question that the PDP refused does not change the value, and the unknown-item rule gives the same value (27.13). A route with no rule gives `unknown`. The codes of the alert routes that come from the access layer:

| Status | Code | Cause in an alert route | `retryable` |
|---|---|---|---|
| 401 | `unauthenticated` | No token, or a token that is not valid (11.8). | `false` |
| 403 | `forbidden` | A `false` answer, a ceiling of `source.query` at a create, a save or a restore (27.7), a ceiling of an alert action (27.5), or a route with no rule. | `false` |
| 403 | `approval_cannot_wait` | A `false` answer with a reason of approval (11.30). | `false` |
| 403 | `ceiling_exceeded` | A query of a dry run above an effective limit that a ceiling of `source.query` gave (27.12). Its `action` is `source.query`. | `false` |
| 403 | `history_disabled` | A history route or the restore of an alert, with `server.history = false`. No question (step 4 of 11.20). | `false` |
| 403 | `read_only_store` | A write or a draft whose target is in a read-only store, after a `true` answer for `alert.read` (27.18). | `false` |
| 404 | `history_unavailable` | Reserved. A read-only store has `server.history` off (13.10), so its history routes answer `403 history_disabled` first (27.18). | `false` |
| 404 | `not_found` | An unknown item after the rule of 27.13, or an unknown channel name. | `false` |
| 400 | `invalid_options_request` | The type `alert` or `channel` of the options route with alerting off, or another bad query string (27.15). | `false` |
| 409 | `already_exists` | A create of a uid that exists and that the subject can read (27.13). | `false` |
| 409 | `conflict` | The folder of the alert changed after the decision (27.4). | `false` |
| 422 | `invalid_document` | The validation that follows a `true` decision (27.9), with the codes of 23.25, such as `wrong_type`. | `false` |
| 500 | `internal_error` | The check after the validation finds a source that the decision did not ask, or a channel for a create, a save or a restore (27.9). | `false` |
| 503 | `pdp_unavailable` | The PDP gave no valid answer in time (27.16). | `true` |

The log lines are those of 11.30 and 14.7. `access.prepass_mismatch` also names the channels that the decision did not ask. `access.ceiling_unenforceable` also covers a ceiling of `source.query` at the save of an alert (27.7).

### 27.20 Bounds that are not keys

| Bound | Value |
|---|---|
| Questions of a create or a save | 1 use, and at most 64 sources and 64 channels (the declared blocks, 13.7, 29.3): 129. For a valid document: 1 + 8 + 32 = 41. |
| Questions of a dry run | 1 use and at most 64 sources: 65. For a valid document: 1 + 8 = 9. |
| PDP requests of a create, a save or a dry run | The others in requests of 50 items at most (P 10.7a), then the use: 4 at most. For a valid document: 2. |
| Questions of a restore | The use, then at most 41 others, then the use: 3 PDP requests for a valid version. |

27.5, 27.9, 27.11 and 27.13 to 27.15 give the other bounds of the access layer. 30.21 gives the constants of the routes.

## 28. Channels and notifications

### 28.1 Channel types

A channel is a block `channel "<name>"` of `hune.hcl` (29.3). The file holds 0 to 64 channel blocks. An alert names a channel in a step of `notify` (22.2), and it never names a URL, an address or a key. The key `type` of the block takes one of five values. Section 29 owns the keys of each type (29.5), and this section gives their use.

A block is a bot or a fixed channel. The page says "Bot" and "Channel", and it never says "Access", which is the name of the block `access` of ProcurAuth. The block keeps the keyword `channel`.

| Type | Target | Request | Message form | Limit of the text | Key of a resend |
|---|---|---|---|---|---|
| `portal` | The Inbox of a portal: one group or one account | `POST <base_url>/api/v1/alerts` | One title of 1 to 128 characters (28.4) | 128 units, by design | `Idempotency-Key` |
| `webhook` | An HTTP API of the operator | `POST <url>` | The fixed JSON body of 28.5 | `alerting.max_series_listed` only | `Idempotency-Key` |
| `telegram` | One chat of the Telegram Bot API: the destination of the alert, or the lock `chat_id` | `POST <base_url>/bot<bot_token>/sendMessage` | Plain text (28.6) | 4,096 units | none |
| `discord` | One Discord channel, through its webhook, or through a bot: the destination of the alert, or the lock `channel_id` | `POST <webhook_url>`, or `POST <base_url>/channels/<channel_id>/messages` | Text with the escape of 28.7 | 2,000 units | none |
| `email` | An SMTP submission server | SMTP with TLS and `AUTH PLAIN` | A subject and a plain text body (28.8) | `alerting.max_series_listed` only | `Message-ID` |

A unit is a UTF-16 code unit. The services count characters, and a count in UTF-16 code units is never lower than a count in characters.

The two roles of a block:

1. A bot is a block of the type `telegram` with no `chat_id`. It can also be a block of the type `discord` with the bot form and no `channel_id`. Only its token has a name: the block names the bot, its label and the source of its token. The block has no destination. The author of an alert chooses the destination in the alert, in a destination of `notify` (22.2, D189).
2. A fixed channel is each other block. Its type is `portal`, `webhook` or `email`, or it is a Discord webhook. A block of the type `telegram` with `chat_id` is fixed. So is a block of the type `discord` with the bot form and `channel_id`. The block fixes the target. An alert names it with a text item.
3. The key `chat_id` or `channel_id` is a lock of the operator. A block with a lock is a fixed channel, and an alert cannot choose another target for it (22.2 rule 10). The operator sets or removes a lock in the file.
4. A fixed channel has no picker and no `to`. A bot has a picker that lists the destinations that the bot can reach (28.6, 28.7, 30.17).
5. The page lists the bots in the section "Bots" of the settings, and the fixed channels in the section "Channels" (30a.18). The role is a function of the block, so the file has no key for it.

### 28.2 Rules for all types

1. A channel is configuration of the operator. The author of an alert names it and has no other control on it. A save asks `channel.notify` on each channel of each step (27.7).
2. A channel with TLS is a channel of the type `telegram`, `discord` or `email`. It is also a channel of the type `portal` or `webhook` whose URL has the scheme `https`. Hune checks the certificate and the name of each channel with TLS. `alerting.ca_file` is the only root store. Hune reads no system store and no environment variable (12.14, 13.23).
3. Each URL of a channel has the scheme `https`, and it has no user information, no query and no fragment (29.5). The one exception is the URL of a channel of the type `portal` or `webhook`: its scheme can be `http` (rule 11). The check of the configuration refuses another URL at start. This rule applies to a URL that Hune reads from `url_env` or `url_file` too.
4. The HTTP types use the client of 8.3: `hyper` and `rustls` with the provider `ring`, HTTP/1.1, TLS 1.2 or TLS 1.3, and no proxy. A channel whose URL has the scheme `http` uses the same client with no TLS layer. Each attempt opens one connection and closes it after the answer.
5. Each channel has the key `timeout`, from 1 s to 60 s (29.5). One deadline covers the name lookup, the connection, TLS, the request and the answer. For `email`, it covers the whole SMTP dialogue. Hune measures it on `mono()` (26.2).
6. A secret of a channel accepts only the forms `<key>_env` and `<key>_file` (29.6). The effective configuration shows the source of the secret and hides its value (13.20). The key `url` of the type `webhook` is not a secret, but it accepts the three forms: `url`, `url_env` and `url_file`. The effective configuration hides a value that Hune reads from `url_env` or `url_file`, and it shows the source.
7. Hune reads at most `CHANNEL_RESPONSE_MAX` bytes of an answer (26.2). A longer answer is a failure of the class `protocol` (28.9).
8. Hune never follows a redirect. A status 3xx is a failure of the class `status`, and Hune does not try it again.
9. Each HTTP request has the header `User-Agent: hune/<version>`. A header value never holds a control character.
10. A log line, an event, a metric and a span never hold a channel URL, a token or a header value (12.15, 26.19, 26.20). They never hold the text of a message, a series key or a value. They can hold the channel name, the type, the class, the status and the counts.
11. The scheme of the URL is the choice of TLS for the types `portal` and `webhook` (29.5). The scheme `http` sends the request with no TLS, as the scheme of `access.pdp.url` does for the PDP (13.11). Use it only on a private network, for example to reach a service of the same Kubernetes cluster. The start gives W20 when the host of the URL is not a loopback address. The credential of the channel and the text of each message then cross the network in clear text (T193).
12. The types `telegram` and `discord` reach public services on the internet, so their URLs have the scheme `https` only. The type `email` has no mode without TLS (28.8 rule 1).

### 28.3 The message text

1. The text of a message has the fixed lines of this paragraph. An alert can set two optional texts that replace some of these lines: `message` and `series_line` (rules 20 to 31). They have the variables `{{name}}` and no logic. Reason: a template with logic is author text with a harder check, a bound of the run time and a larger test surface. Each channel has its own markup and its own limits, so Hune escapes each value for its channel (rule 26).
2. Hune builds the text at the first attempt of a row, in the first transaction of the send (26.13). It then freezes the text in the row. A later attempt sends the same bytes.
3. The text of the types `telegram`, `discord` and `email` has the form of this paragraph. The title of `portal` (28.4) and the body of `webhook` (28.5) come from the same values.
4. The words are `FIRING`, `ERROR`, `RAISED`, `REPEAT`, `RECOVERED` and `TEST` (28.10). `FIRING` and `ERROR` go on an `opened` row, and on a `repeat` row of a pair with no `sent` row. 25.10 gives the word of each row.

An `opened` row of step 1, for an alert with 5 members, 4 in breach and 1 `clearing`, and `alerting.max_series_listed` = 3 (vector AL-N02):

```text
[critical] FIRING API error rate while the API answers (api-errors)
step: 1 of 2
since: 2026-12-01T12:03:00.000Z
at: 2026-12-01T12:03:30.000Z
5 series:
- host=ch-1: 61.2% (critical)
- host=ch-2: 22% (warning)
- host=ch-3: 21.5% (warning)
and 2 more
link: https://hune.example.org/alerts#alert=api-errors
```

The lines come in the order of this table. A line that does not apply is absent.

| Line | Present on | Value |
|---|---|---|
| `[<level>] <WORD> <title> (<uid>)` | Each message | `<level>` is the level of the incident at the render (25.7): `info`, `warning` or `critical`. `<title>` follows rule 16. |
| `step: <k> of <n>` | An `opened` row only | `<k>` is the escalation step of the pair (25.8). `<n>` is the highest step of the pairs of the incident (25.9). The pairs come from the version that opened the incident, so an edit never makes `<k>` higher than `<n>`. |
| `level: raised to <level>` | `RAISED` only | The level of the incident after the rise (25.7). |
| `since: <time>` | Each message of an incident | The time at which the incident opened. |
| `until: <time>` | `RECOVERED` only | The time at which the incident closed. |
| `closed: alert disabled` or `closed: alert deleted` | `RECOVERED` after a close by a disable or by a delete (25.14) | Fixed text. A close by a recovery has no such line. |
| `at: <time>` | Each message | The time of the first attempt of the row. |
| `reason: <text>` | An `error` incident | `last_reason` of the member row of the incident member `run`: the reason text of 24.12 of its last failure (25.10 rule 3). |
| `<N> series:` | A `firing` incident | `<N>` is the number of series that the message can list (rule 7). |
| `- <key>: <value text> (<level>)` | A `firing` incident: one line for each listed series | Rules 7 to 11. |
| `and <M> more` | A `firing` incident, when `<M>` is 1 or more | `<M>` is `<N>` less the number of listed series. |
| `link: <public_url>/alerts#alert=<uid>` | Each message | `<public_url>` is the value of `alerting.public_url` (29.4). The test has another link (28.10). |

5. A time has the text form of `UtcMillis` (5.2): `YYYY-MM-DDTHH:MM:SS.mmmZ`. Each line ends with one LF (U+000A), except the last line. The text has no other control character.
6. The kind of the incident gives the body of the text. A `firing` incident has the series lines. An `error` incident has the line `reason:` in their place.
7. The series of a message are the members of 25.10 rules 1 and 2: the open members, or all the members for `RECOVERED`. A series that a silence covers at the render is not in the list and not in `<N>` (25.13). No silence applies to `RECOVERED` (25.10 rule 2).
8. The list has four sort keys. First, the series in the state `firing` come before the series in the state `clearing`. Second, the series in the state `firing` go by level, from `critical` to `info`. Third, the distance of 24.9 rule 8, the largest first, and a series with no value first in its level. Fourth, the series key in byte order. `RECOVERED` uses the byte order of the key only.
   - Reason: the cap cuts the list, so the worst series come first. The last key makes the order total, so two pods give one text.
9. The key text is the series key of 24.6. The empty key shows as `(no labels)`. A key always holds `=`, so no key has the text `(no labels)`. A key has 512 bytes at most and no character that 24.6 rule 4 refuses, and Hune never cuts it.
10. The value text is the text of 28.11 for the last value of the series (26.3). A series with no value has the value text `no value`. Example: the series `""` that the option `firing` makes with no decided run (24.7).
11. `(<level>)` is the level of the series at the last decided run, when the series is in breach. A series that is `clearing` has no level and no `(<level>)` part. A line of `RECOVERED` has no `(<level>)` part.
12. Hune counts each length in UTF-16 code units.

A data text is a text that does not come from the form of this paragraph. The data texts are the title, the uid, the series key, the value text, the reason text and, for a test, the channel name. A value text holds the text of a unit `suffix:` or `prefix:`, which an author writes (4.20).

13. Hune escapes each data text for the type of the channel, with the rule of this table. The form text is never escaped. The link line is never escaped.

| Type | Escape of a data text |
|---|---|
| `telegram` | None: plain text with no parse mode (28.6) |
| `discord` | A backslash before each character of the set of 28.7, rule 4 |
| `email` | None: plain text in base64 (28.8) |
| `webhook` | The string rule of 4.38, rule 7, in the JSON body (28.5) |
| `portal` | None: the title holds no key and no value (28.4) |

14. The rule of fit. Hune lists `L` series, from 0 to the smaller of `<N>` and `alerting.max_series_listed`. `L` is the largest such number that keeps the whole text at the limit of the type (28.1) or below it. Hune counts the text after the escape. The line `and <M> more` counts the series that the message does not list.
15. Hune lists fewer series to fit, and it never cuts a value, a key or a title. The text with no series line always fits, as the table below shows. So the case `L` = 0 always fits for the fixed text. A template has its own check (rule 27).

| Part of the text, after the escape of `discord` | Most units |
|---|---|
| The first line: `[`, a level of 8, `] `, a word of 9, a space, a title of 128 characters (256 units after the escape), ` (`, a uid of 40 characters (80 units after the escape), `)` | 360 |
| The lines `step:`, `level:`, `since:`, `until:`, `closed:` and `at:` | 12, 25, 31, 31, 22 and 28 |
| The line `reason:`: 8, and a reason text of 200 ASCII characters at most (24.12), escaped | 408 |
| The lines `<N> series:` and `and <M> more`, with numbers of 20 digits at most | 28 and 29 |
| The line `link:`: 6, a `public_url` of 512 bytes at most (29.4), 14, and a uid of 40 | 572 |
| The longest text with no series line: `RECOVERED` of an `error` incident after a close by a disable, with 6 line ends | 1,458 |

This bound is below 2,000, the limit of `discord`, and the other types have higher limits. A unit test builds the longest text of the table and checks its length.

16. The title of an alert has 1 to 128 characters, no control character and no space at an end (22.2). It follows rule 9 of 7.37. Hune reads it from the current document of the alert at the render. A deleted alert takes the title of the newest version that holds a valid document (22.15). A stored alert that fails a class S check does the same (26.11 rule 13). With no such version, the first line is `[<level>] <WORD> (<uid>)`.
17. The text of a unit `suffix:` or `prefix:` of an alert holds no control character and follows rule 9 of 7.37. The check of the member `unit` at save refuses another text (22.2, `bad_format`).
18. A message never holds the message of a source, SQL, a secret, the address of a channel or a value of a dashboard variable.
19. A deleted alert of a volume has no version. Its webhook body then has `"folder": null`, and its value text uses the unit `none`. A deleted alert has no template: its row renders the fixed text.
20. The types. A `message` and a `series_line` apply to the types `telegram`, `discord` and `email`. The title of `portal` (28.4) and the body of `webhook` (28.5) never change. An alert with no `message` and no `series_line` gives the fixed text of this paragraph, byte for byte.
21. The form of a template is a text with variables. A variable is `{{`, a name and `}}`, with no space inside. A `{{` that does not start a variable, and a `}}` outside a variable, are not permitted. A text has no other syntax: no condition, no loop and no function. `message` can hold LF (U+000A) and no other control character. `series_line` holds no control character.
22. The check at save. The save, the validate route and the dry run refuse a template that breaks rule 21. They also refuse a name that is not in the table of rule 23 for its member, such as `{{key}}` in `message`. The error is `bad_format` at `/message` or `/series_line` (23.25). Its message names the variable, and its `line` and `column` give the place of the `{{` (22.6 rule 5). Hune never repairs a template.
23. The variables. The first group is for `message` and for `series_line`. The second group is for `series_line` only. `{{level}}` has two values: the table gives each.

| Variable | Member | Value |
|---|---|---|
| `{{title}}` | both | The title (rule 16). |
| `{{uid}}` | both | The uid. |
| `{{word}}` | both | The word of the row: `FIRING`, `ERROR`, `RAISED`, `REPEAT`, `RECOVERED` or `TEST` (rule 4). |
| `{{step}}` | both | `<k> of <n>`, the escalation step of the pair and the highest step of the incident (the line `step:`). |
| `{{since}}` | both | The time at which the incident opened (rule 5). |
| `{{at}}` | both | The time of the first attempt of the row (rule 5). |
| `{{link}}` | both | The link of the line `link:`. |
| `{{count}}` | both | The number `<N>` of series that the message can list (rule 7). 0 for an `error` incident. |
| `{{max}}` | both | The value text of the first series of the list (rule 8). Empty for an `error` incident. |
| `{{max_key}}` | both | The key of the first series of the list. Empty for an `error` incident. |
| `{{level}}` | `message` | The level of the incident at the render (25.7). |
| `{{level}}` | `series_line` | The level of the series (rule 11). Empty for a series that is `clearing`, and on `RECOVERED`. |
| `{{key}}` | `series_line` | The key of the series (rule 9). The empty key shows as `(no labels)`. |
| `{{value}}` | `series_line` | The value text of the series (rule 10, 28.11). |
| `{{raw}}` | `series_line` | The last value as a JSON number (4.38 rule 9), with no unit. Empty for a series with no value. |
| `{{unit}}` | `series_line` | The member `unit` of the alert, as written. |
| `{{label.<name>}}` | `series_line` | The value of the label `<name>` of the series. Empty when the series has no such label. The name matches `^[A-Za-z_][A-Za-z0-9_]{0,63}$`. Hune reads the labels from the key, as 28.5 says for the member `labels`. |

24. The text of a row with a `message`. The lines come in this order. First, the Message after the substitution. Then, on a `recovered` row, the lines `until:` and `closed:`, and on an `error` incident the line `reason:`. Then the series lines, and the line `and <M> more` when `<M>` is 1 or more.

    Hune leaves out the first line, the lines `step:`, `level:`, `since:` and `at:`, the line `<N> series:` and the line `link:`. A variable gives these facts. The lines `until:`, `closed:` and `reason:` stay, because no variable gives them. With no `message`, the lines of the table above stay as they are.
25. The series lines. With a `series_line`, each listed series is the line after the substitution, with no `- ` and no `(<level>)` added. With no `series_line`, the line is `- <key>: <value text> (<level>)` of the table above. The order and the cap of the list do not change (rules 7, 8 and 14).
26. Hune escapes the value of each variable of the data texts for the type (rule 13). These are `title`, `uid`, `key`, `value`, `raw`, `unit`, `max`, `max_key` and `label.<name>`. It never escapes the text of the author, so the author can write Markdown. It never escapes `word`, `step`, `since`, `at`, `link`, `count` and `level`, because their values have no special character. The escape of `discord` is the set of 28.7 rule 4, and the types `telegram` and `email` have no escape.
27. The check of the length. The save, the validate route, the dry run and the test form `alert` (28.10 rule 6) compute the longest text that a template can give. The check is a class C check (22.5), because it needs the type of each channel. It covers each channel of `notify` whose type has a limit in 28.1. These are `telegram` with 4,096 units and `discord` with 2,000 units. The types `email`, `webhook` and `portal` have no limit for a template.

    The size of a Message is its number of units when each variable has its bound, plus 501 units. The 501 units are the lines that stay with a Message (rule 24) and the prefix of a test. These lines are `until:` 31, `closed:` 22, `reason:` 408 and `and <M> more` 29, with 4 line ends. The prefix `[TEST] ` has 7 (28.10 rule 6). This is the text with `L` = 0 of rule 14.

    The size of a Line is its number of units when each variable has its bound. A listed series is not in the size of a Message, because the rule of fit (rule 14) lists fewer series, down to 0.

    The bounds come from the limits of the module. The title has 128 characters (22.2), and the uid has 40. A series key has 512 bytes (rule 9), and a label value is at most the key. A unit has 39 units: `suffix:` or `prefix:` and 32 characters (4.20).

    A step is `4 of 4` at most. A time has 24 units, and a link has 566 (the table of rule 15). A count has 20 digits. A raw value has 24 units, the longest JSON number (4.38 rule 9).

    A value text has 400 units at most. The longest number text of 28.11 rule 7 has 331 units. The unit text with its escape has 64 units at most.

| Variable | `discord`, after the escape of rule 26 | `telegram` |
|---|---|---|
| `{{title}}` | 256 | 128 |
| `{{uid}}` | 80 | 40 |
| `{{word}}` | 9 | 9 |
| `{{level}}` | 8 | 8 |
| `{{step}}` | 6 | 6 |
| `{{since}}` and `{{at}}` | 24 | 24 |
| `{{link}}` | 566 | 566 |
| `{{count}}` | 20 | 20 |
| `{{max}}` and `{{value}}` | 400 | 400 |
| `{{max_key}}`, `{{key}}` and `{{label.<name>}}` | 1,024 | 512 |
| `{{raw}}` | 24 | 24 |
| `{{unit}}` | 78 | 39 |

    A text outside the variables counts as it is, because the escape does not apply to the text of the author.
28. When the size of a Message, or the size of a Line, is above the limit of a channel, Hune refuses the template. The error is `out_of_range` at `/message` or at `/series_line` (23.25). Its `message` is the sentence `the longest text is <W> units, above the limit <L> of the channel <name> (<type>)`. `<W>` is the size and `<L>` is the limit. `<name>` is the name of the channel, and `<type>` is its type. Hune checks the channels in the order of `notify` and gives the first breach.

    Hune never cuts, clamps or repairs a template. A stored alert that breaks this rule follows 22.5 rules 4 and 5.
29. The subject of `email` is the first line of the text (28.8 rule 6). When this line is empty, the subject is `[<level>] <WORD> (<uid>)`.
30. A variable holds data of a source, so rule 18 and the controls of T174 apply to it. A Message is text of an author with `alert.write`. It can hold a link and a mention. `allowed_mentions` of `discord` stays empty (28.7 rule 2), and `telegram` sends plain text (28.6). The author can thus make a link or a `@name` appear. T200 names the risk.
31. The text at the send. A template that passed rule 28 gives a text at the limit or below it, because each variable is at its bound or below it. A bound can break at the render, for example by a code fault. A block can also change its type after the save. Then the row ends `failed` with the class `text_too_long` (28.9), with 0 attempts and no request. Hune never cuts, clamps or repairs the text, and it never renders the fixed text in its place.

### 28.4 Type `portal`

| Item | Value |
|---|---|
| Request | `POST <base_url>/api/v1/alerts` |
| Headers | `Authorization: Bearer <api_key>`, `Content-Type: application/json`, `Idempotency-Key: hune-<row id>`, `User-Agent` (28.2) |
| Body | `{"group":"<group>","title":"<title>"}` or `{"user":"<user>","title":"<title>"}` |
| Success | `201`, or `200` with `"duplicate": true` |
| Keys | `base_url`, `api_key` (secret), exactly one of `group` and `user`, `label`, `timeout` (29.5) |

1. An alert of the Inbox has one target and one title. It has no body and no severity. So the portal gets the title only.
2. The title is one line that Hune builds by design. Form A is `[<level>] <WORD> <title> (<uid>)`, the first line of 28.3, when it has 128 units or fewer. Else Hune uses form B: `[<level>] <WORD> (<uid>)`.
3. Form B has at most 1 + 8 + 2 + 9 + 2 + 40 + 1 = 63 units. The test title has at most 72 units (28.10). Thus each title has 1 to 128 units and no control character, and the portal never cuts it.
4. With the longest level and word, form A fits when the title and the uid have 104 units or fewer together. Vector AL-N16 holds the longest form A and the first title that takes form B.
5. The title holds no series key and no value. Reason: their length has no small bound, and the phone shows one line. The other types carry the series and the link.
6. The key goes in the header `Authorization` only. The portal refuses a key in a URL, and Hune never puts a key in a URL of this type.
7. `Idempotency-Key` is `hune-` and the id of the row: 41 printable ASCII characters. The portal accepts 1 to 128. A resend of a row sends the same title and the same key, and the portal answers `200` with `"duplicate": true`.
8. The answer `201` has the member `targets`, the number of phones. Hune keeps it on the row (28.9). Hune keeps no other member of the answer.
9. An error answer gives its status and its member `error.code` to the row. For example, a key with no `alert.send` on the group gets `403` and `forbidden_group`.

Example (vector AL-N15): `[critical] FIRING API error rate while the API answers (api-errors)`.

### 28.5 Type `webhook`

| Item | Value |
|---|---|
| Request | `POST <url>` |
| Headers | `Content-Type: application/json`, `User-Agent` (28.2), `Idempotency-Key: hune-<row id>`, and `<header_name>: <header_value>` |
| Body | The JSON object of this paragraph |
| Success | Any status 2xx |
| Keys | `url` (forms V, E and F), `header_name`, `header_value` (secret), `label`, `timeout` (29.5) |

1. `header_name` and `header_value` are necessary (29.5). `header_value` is a secret. It never goes in a log, an event, a message or an answer.
   The URL of a webhook can hold a token in its path. Give `url_env` or `url_file` in this case (29.6).
2. Hune writes the body in the compact form, with no space and no line end. The members come in the order of the table below. Strings follow 4.38, rule 7, and numbers follow 4.38, rule 9. The text is UTF-8.

The body of vector AL-N18, with line ends for the reader:

```json
{
  "schema": "hune.alert.v1", "word": "FIRING", "kind": "firing", "channel": "billing-webhook",
  "incident_id": "0192a1b2-0000-7000-8000-000000000001",
  "alert": {"uid": "api-errors", "title": "API error rate while the API answers", "folder": "api"},
  "level": "critical", "step": 1, "steps": 2, "opened_at": "2026-12-01T12:03:00.000Z",
  "closed_at": null, "close_reason": null, "at": "2026-12-01T12:03:30.000Z",
  "series": [
    {"key": "host=ch-1", "labels": {"host": "ch-1"}, "value": 61.2, "value_text": "61.2%", "level": "critical"},
    {"key": "host=ch-2", "labels": {"host": "ch-2"}, "value": 22, "value_text": "22%", "level": "warning"}
  ],
  "more": 0, "reason": null, "url": "https://hune.example.org/alerts#alert=api-errors"
}
```

| Member | Type | Value |
|---|---|---|
| `schema` | text | `hune.alert.v1`. A change of the form of the body gets another value. |
| `word` | text | `FIRING`, `ERROR`, `RAISED`, `REPEAT`, `RECOVERED` or `TEST` (28.3, rule 4). |
| `kind` | text | The kind of the incident: `firing` or `error`. `test` for a test. |
| `channel` | text | The name of the channel. |
| `incident_id` | text or null | The UUID of the incident. `null` for a test. |
| `alert` | object or null | `uid` (text), `title` (text, or `null` with no document, 28.3 rule 16) and `folder` (text, or `null` when Hune knows no folder, 28.3 rule 19). `null` for a test. |
| `level` | text | The level of the incident: `info`, `warning` or `critical`. `info` for a test. |
| `step` | integer or null | The escalation step of the pair, 1 to 4. `null` for a test. |
| `steps` | integer or null | The `<n>` of the line `step:` of 28.3: the highest escalation step of the pairs of the incident, 1 to 4. `null` for a test. |
| `opened_at` | text or null | The time of the opening. `null` for a test. |
| `closed_at` | text or null | The time of the close on `RECOVERED`. Else `null`. |
| `close_reason` | text or null | On `RECOVERED`: `recovered`, `disabled` or `deleted` (25.14). Else `null`. |
| `at` | text | The time of the first attempt. |
| `series` | array | The listed series of 28.3, rules 7 to 11, in their order. Empty for an `error` incident and for a test. |
| `series[].key` | text | The series key. The empty key is `""`. |
| `series[].labels` | object | The label set of the series: one text member for each label, with the names in byte order. Hune reads it from the series key, which has no escape (24.6). A value that holds `, <name>=`, or a name that holds `=`, gives another label set. |
| `series[].value` | number or null | The last value of the series, a finite number. `null` for a series with no value. |
| `series[].value_text` | text | The value text of 28.11, as in the line of 28.3, with no escape. `no value` for a series with no value. |
| `series[].level` | text or null | The level of a series in breach. `null` for a series that is `clearing`, and on `RECOVERED`. |
| `more` | integer | The number of series that the body does not list. |
| `reason` | text or null | The reason text of an `error` incident. Else `null`. |
| `url` | text | The link of 28.3, or the link of the test (28.10). |

3. The body lists at most `alerting.max_series_listed` series. The type has no other limit of length.
4. The receiver merges a resend with the header `Idempotency-Key`. Hune fixes it when it makes the row, and it does not change between attempts.
5. The body has no signature. `header_value` authenticates Hune to the receiver. Section 33 holds this choice.
6. The text members are data. Hune does not escape HTML or Markdown in them. A receiver that shows them MUST treat them as text.

### 28.6 Type `telegram`

| Item | Value |
|---|---|
| Request | `POST <base_url>/bot<bot_token>/sendMessage` |
| Headers | `Content-Type: application/json`, `User-Agent` (28.2) |
| Body | `{"chat_id":"<destination>","text":"<text>","link_preview_options":{"is_disabled":true}}` |
| Success | The status `200` and a body with `"ok": true` |
| Keys | `base_url`, `bot_token` (secret), `chat_id` (optional), `label`, `timeout` (29.5) |

1. The body has no member `parse_mode` and no member `entities`. Telegram shows the text as plain text, so Hune does not escape a data text.
2. Plain text is the most closed of the three modes of the Bot API. With no parse mode, no data text can make bold text, a hidden link, a spoiler or a custom emoji.
3. The modes `MarkdownV2` and `HTML` need an escape of each special character. One fault of the escape makes Telegram refuse the whole message. A label value could then stop a delivery. Plain text needs no escape, so no escape can fail.
4. Residual risk: Telegram finds URLs, `@name`, `#tag`, `/command`, mail addresses and phone numbers in plain text, and it shows them as links. The text of such a link is its target, so no link hides its target. An `@name` in a key can notify that member of the chat (T174).
5. `link_preview_options` stops the preview of each URL of the text.
6. A status `200` with `"ok": false` is the class `rejected` (28.9). Its member `error_code` is the remote code.
7. The token is in the URL path, as the Bot API needs. 12.10 forbids a credential in a URL for the sources. This type is an exception with the controls of T178, and section 33 holds the choice.
8. The Bot API has no key of idempotency. A resend after a failover can show two times (26.14).
9. The facts on the Bot API come from its public documentation. They are the form of the URL, the limit of 4,096 characters and the parse of entities. They also cover `link_preview_options` and the methods of the rules 11 to 16.
10. The destination of a send is `chat_id` of the file, when the file has it. The file wins over the row. With no `chat_id`, the destination is `dest` of the row (26.3b). The value of `dest` is the id of the chat, as a text of the form `^-?[0-9]{1,20}$`. A public name never goes to a send. A block with no `chat_id` is a bot (28.1).
11. The list of the chats of a bot. `GET /api/channels/{name}/targets` (30.17) reads these methods, with the `timeout` of the channel for each request. It reads `getMe` for the id of the bot. It reads `getUpdates` with `limit` 100, `timeout` 0, no `offset` and `allowed_updates` equal to `["message","edited_message","channel_post","edited_channel_post","my_chat_member"]`. It then reads `getChatMember` for each chat, at most 4 at one time.
12. `getUpdates` with no `offset` never confirms an update, so Hune takes nothing from another reader of the bot. The Bot API keeps an update for 24 hours at most. So the list holds the chats that wrote to the bot, or that added it, in the last `UPDATES_WINDOW`. A chat that was quiet for longer is absent, and the page offers the find of rule 14. The call returns the oldest 100 updates, and an answer of 100 updates has `partial` = `true`. Hune never reads past 100, because a later page needs an `offset`, which confirms.
13. A `getUpdates` that fails with the code 409 means that the bot has a webhook, or that another reader runs `getUpdates`. The answer is `502 channel_failed` with `reason` = `updates_unavailable`. The page then explains the reason and shows the find only.

    The facts of the chat come from the field `chat` of each update. A chat has `id`, `type` (`private`, `group`, `supergroup` or `channel`) and a `title`. For a `private` chat, the title is `first_name`, a space and `last_name`, or `@username`, or the id. The chats are unique by id. The list keeps at most `DISCOVERY_MAX_CHATS` chats, else the discovery stops with the reason `too_large`. Hune never cuts a list.
14. The find, `GET /api/channels/{name}/targets/find?q=<text>` (30.17), finds one chat that the list does not hold. `q` is `@name` of 5 to 32 characters (`^@[A-Za-z][A-Za-z0-9_]{4,31}$`) or an id (`^-?[0-9]{1,20}$`). It reads `getChat`, then `getChatMember`. Telegram finds a public channel or a public supergroup by `@name`, and any chat that the bot knows by id. For another chat, Telegram answers `400`: the route gives `404 chat_not_found`. A text of another form gives `400 bad_request`.
15. The check of a chat. A `private` chat is sendable: a person started it. For another chat, Hune reads `getChatMember` for the bot. The status `creator` and `administrator` are sendable, with one exception: in a `channel`, an `administrator` needs `can_post_messages` = `true`.

    The status `member` is sendable in a `group` and a `supergroup`, but not in a `channel` (reason `no_post_right`). The status `restricted` is sendable only with `can_send_messages` = `true` (reason `restricted`). The statuses `left` and `kicked` are not sendable (reason `not_member`). Hune does not read the default rights of a group. A send that Telegram refuses shows as any failure (28.9).
16. The facts that the answer gives about a chat are `id`, `title`, `username`, `type`, `can_post` and `reason`. `username` is the public name of the chat without the `@`, when it matches `^[A-Za-z][A-Za-z0-9_]{4,31}$`, else `null`. The title is text of other people. Hune removes each control character and cuts it to 100 characters, and an empty title becomes the id.

    The order of the list is the byte order of the title, then the id. The page shows no section by type. The label of a choice is `<label of the bot> › <title>`, where Hune cuts the label of the bot to 30 characters and the title to 60 characters. A cut name ends with the character U+2026.
17. Hune never sends `message_thread_id`. A message to a forum supergroup goes to its General topic, and the list shows no topic.
18. The token is in the URL path (rule 7). The answer of a discovery, a find, a test or a send never holds the token. A log line, an event, a metric and a span never hold it.

    Hune builds the text of each error of these requests from the class, the status and the remote code only. The text of an error of the HTTP client and the member `description` of Telegram never reach an answer or a log. Hune reads `description` for one test, the destination of rule 19. T178 stays.
19. A send is `destination_gone` (28.9) when Telegram answers with the code 403, as the HTTP status or as `error_code`. It is also `destination_gone` with the code 400 and a `description` that starts with `Bad Request: chat not found`. Hune keeps no part of the description.

### 28.7 Type `discord`

A block of the type `discord` has the webhook form or the bot form (C43). The table and the rules 1 to 9 give the webhook form. The rules 10 to 15 give the bot form. The text, its escape and the limit of 2,000 units are the same for the two forms.

| Item | Value |
|---|---|
| Request | `POST <webhook_url>` |
| Headers | `Content-Type: application/json`, `User-Agent` (28.2) |
| Body | `{"content":"<text>","allowed_mentions":{"parse":[]},"flags":4}` |
| Success | Any status 2xx. Discord answers `204`. |
| Keys | `webhook_url` (secret), `label`, `timeout` (29.5) |

1. The URL of a Discord webhook holds its id and its token. The whole URL is a secret (29.5), with the controls of T178.
2. `allowed_mentions` with an empty list `parse` stops each mention. A text such as `@everyone`, `@here` or `<@123>` notifies nobody.
3. `flags` = 4, the Discord flag that suppresses the embeds, stops the preview of each URL.
4. Discord reads Markdown in `content`. Hune writes a backslash before each of these characters of a data text: `\`, `*`, `_`, `~`, the backtick, `|`, `>`, `<`, `#`, `-`, `[`, `]`, `(`, `)`, `@` and `:`.
5. These characters make emphasis, code, spoilers, quotes, headings, lists, masked links, mentions, emoji, time marks and automatic links. Discord shows an escaped character as the character. The escape of `:` also stops an automatic link, because `https\:` does not start a URL.
6. The form text of 28.3 is not escaped. Its lines that start with `- ` show as a list.
7. The escape adds units. The rule of fit (28.3, rule 14) counts the text after the escape.
8. Discord has no key of idempotency. A resend after a failover can show two times (26.14).
9. The facts on Discord come from its public documentation. They are the limit of 2,000 characters, `allowed_mentions`, `flags`, the Markdown rules, the bot API paths, the permission bits and the algorithm (rule 13).

The bot form:

| Item | Value |
|---|---|
| Request | `POST <base_url>/channels/<destination>/messages` |
| Headers | `Content-Type: application/json`, `User-Agent` (28.2), `Authorization: Bot <bot_token>` |
| Body | The body of the webhook form |
| Success | Any status 2xx. Discord answers `200`. |
| Keys | `base_url`, `bot_token` (secret), `channel_id` (optional), `label`, `timeout` (29.5) |

10. The destination of a send is `channel_id` of the file, when the file has it. The file wins over the row. With no `channel_id`, the destination is `dest` of the row (26.3b), the id of the Discord channel. Hune reads no state table for it. A bot with no `channel_id` is a bot (28.1).
11. Discord can refuse a send for a lost destination. The send then ends with the class `destination_gone`. This is the status `404`, or a `403` whose code is 50001 or 50013. Both are final.
12. The page lists the places where the bot can send with `GET /api/channels/{name}/targets` (30.17). Hune reads Discord at each request and keeps no copy. A block with `channel_id` has no list: the route gives `409 target_fixed`. A save does not read Discord: the alert holds the id, and a send that cannot reach it gives `destination_gone`.
13. Hune keeps a Discord channel as a target when it has the type 0 (text) or 5 (announcement). The bot must have `VIEW_CHANNEL` (bit 10, 1024) and `SEND_MESSAGES` (bit 11, 2048) in it. Hune computes the permissions of the bot with the algorithm of Discord, on unsigned 64-bit integers in decimal text. Let G be the guild, B the bot and E the role of G whose id is the id of G (`@everyone`).
    1. If B owns G, B has all bits.
    2. Else the base mask is the union of the permissions of E and of the roles of B. If it has `ADMINISTRATOR` (bit 3, 8), B has all bits and the steps below do not apply.
    3. Else apply the overwrites of the channel in this order. Each step first removes its `deny` bits, then adds its `allow` bits:
        - the overwrite of E;
        - the union of the overwrites of the roles of B (E excluded): all `deny` bits go first, then all `allow` bits;
        - the overwrite of the member B.
    4. B can send when the final mask has the two bits.

    Hune does not look at other causes that can stop a send, for example a timeout of the member. A failed send shows in the row as any failure (28.9).
14. The discovery makes these requests, with the headers of the bot form and the `timeout` of the channel for each request. It reads `GET /users/@me` for the id of B. It reads `GET /users/@me/guilds?limit=200` page by page, with the parameter `after`. For each guild, at most 4 guilds at one time, it reads `GET /guilds/<id>/channels`, `GET /guilds/<id>/roles` and `GET /guilds/<id>/members/<id of B>`.
    - A status that is not 2xx is the class `status`. A status 3xx is final, as in 28.2 rule 8. A `401` and a `403` are thus `status` with the status of Discord.
    - A `429` gives `503 server_busy`. `Retry-After` of the answer is the seconds of the header of Discord, rounded up, from 1 to `DISCOVERY_RETRY_AFTER_MAX`. A header that is absent or not a number gives 1.
    - A body that is not JSON, or that has not the form that this rule reads, is the class `protocol`. An id is 1 to 20 digits.
    - Past one of these bounds, the discovery stops with the reason `too_large`: `DISCOVERY_MAX_GUILDS` guilds, `DISCOVERY_MAX_CHANNELS` kept channels, `DISCOVERY_RESPONSE_MAX` bytes. Hune never cuts a list.
    - A discovery that lasts more than `DISCOVERY_BUDGET` is the class `timeout`. One request that lasts more than `timeout` is the class `timeout`.
    - A guild that appears two times in the list counts one time.
15. The shape of the answer. A guild has the loose channels (with no category) and its categories. A category is a channel of the type 4. It is a group and is never a target. A category that holds no kept channel is absent. A channel of another type (voice, forum, stage) is absent. 

    Each guild has `hidden`. This counts the channels of the type 0 or 5 that the bot cannot use. The bot lacks `VIEW_CHANNEL` or `SEND_MESSAGES` for them.

    The answer has `empty`, which is `no_guilds` when the bot is in no guild. It is `no_channel` when no guild holds a kept channel. Else it is `null`. The page explains each of the two reasons (30a.18).
16. The order. The guilds keep the order of `GET /users/@me/guilds`. The loose channels come first, then the categories. The categories, and the channels inside a group, follow the field `position`, then the id (numeric order). The names are text of other people. Hune removes each control character, cuts the name to 100 characters, and gives an empty name the id in its place.
17. The label of a choice is `<guild> › <category> › #<channel>`, or `<guild> › #<channel>` for a loose channel (the character U+203A). Hune cuts each name to 30 characters, and a cut name ends with the character U+2026. The label is at most 97 characters, so it fits the member `label` of a destination (22.2). The page writes the label in the alert at the choice. Hune never uses it to send.
18. No log line, metric or span holds a token, a name or an id of the discovery (28.2 rule 10). The event `alert.channel.discovery_done` holds counts only (26.19).

Worked example of rule 13. The guild 100 has `@everyone` (id 100) with the permissions 3,072 (`VIEW_CHANNEL` and `SEND_MESSAGES`). The bot 200 has the role 300 with the permissions 0. The bot is not the owner, and it has no `ADMINISTRATOR`.

| Channel | Type | Overwrites | Final mask | Result |
|---|---|---|---|---|
| `alerts` | 0 | none | 3,072 | Listed |
| `private` | 0 | E: deny 1,024. Role 300: allow 1,024. | 3,072 - 1,024 + 1,024 = 3,072 | Listed: the role overwrite comes after the overwrite of E |
| `readonly` | 0 | E: deny 2,048 | 1,024 | Not listed: no `SEND_MESSAGES` |
| `announce` | 5 | E: deny 2,048. Member 200: allow 2,048. | 1,024 + 2,048 = 3,072 | Listed: the member overwrite is the last |
| `voice` | 2 | none | 3,072 | Not listed: the type is not 0 or 5 |

The answer holds the guild `Acme Ops`. Its loose channels are `alerts`, `announce` and `private`, in the order of their `position`: 0, 1 and 2. The value of `hidden` is 1 for the channel `readonly`. The channel `voice` is absent, and it is not in `hidden`. AL-C19 runs this table.

### 28.8 Type `email`

| Item | Value |
|---|---|
| Protocol | SMTP submission with TLS and `AUTH PLAIN` |
| Keys | `smtp_host`, `smtp_port`, `tls_mode` (`implicit` or `starttls`), `user` (V, E or F), `password` (secret), `from`, `to` (1 to 16 addresses), `label`, `timeout` (29.5) |
| Success | The reply `250` after the end of the data |

1. With `tls_mode = "implicit"`, TLS starts at the connection. With `tls_mode = "starttls"`, Hune sends `STARTTLS` after `EHLO`. A server that does not offer it gives the class `tls`, and Hune sends nothing more. No mode without TLS exists.
2. Hune checks the certificate with `alerting.ca_file` and the name `smtp_host`.
3. The dialogue is `EHLO`, `STARTTLS` and `EHLO` again for `starttls`, then `AUTH PLAIN` and `MAIL FROM`. Then come one `RCPT TO` for each address of `to`, `DATA`, the message, the end of the data and `QUIT`. The name of `EHLO` is the domain of `from`. Each reply has at most `CHANNEL_RESPONSE_MAX` bytes.
4. A refusal of one `RCPT TO` stops the attempt before `DATA`. Thus an attempt reaches all the addresses or none of them.
5. The header `To` lists the addresses in the order of `to`, with a comma at the end of each line but the last. Each address after the first goes on its own folded line. The headers, in this order: `From`, `To`, `Subject`, `Date` (the time `at:` with `+0000`), `Message-ID`, `MIME-Version: 1.0`, `Content-Type: text/plain; charset=utf-8`, `Content-Transfer-Encoding: base64` and `Auto-Submitted: auto-generated`.
6. The subject is the first line of 28.3. Hune always writes it as encoded words of RFC 2047 (`=?UTF-8?B?...?=`). A word holds 39 bytes of UTF-8 at most and ends between two characters. Each word after the first goes on its own folded line. Thus the header is ASCII, and each of its lines has 73 characters at most.
7. The body is the text of 28.3 with CRLF line ends, in UTF-8, encoded in base64 in lines of 76 characters. A data text has no escape: base64 removes the risk of a long line and of a line with a dot only.
8. `Message-ID` is `<hune-<row id>@<domain of from>>`. A resend has the same `Message-ID` and the same bytes, if `from` and `to` did not change. A mail system does not always merge a resend, so it can show two times.
9. `Auto-Submitted: auto-generated` (RFC 3834) stops the automatic answers of most mail systems.
10. A reply `4xx` is tried again, and a reply `5xx` is final. The enhanced status code of RFC 3463, for example `5.7.1`, is the remote code. A failure of the connection, of TLS or of the deadline is tried again (28.9).
11. `from` and each address of `to` are ASCII (29.5). Thus Hune needs no `SMTPUTF8`.
12. The build has no SMTP crate. The client is code of Hune with the commands of rule 3 only, and TLS from `rustls` (33.2). The tests of this type need an SMTP server in the test run (32).
13. After a reply that ends the attempt, Hune sends `QUIT` within the time that is left of the deadline. The reply to `QUIT` never changes the result. After the `220` to `STARTTLS`, bytes that arrive with the reply give the class `protocol`, and Hune sends no other command.

The subject of vector AL-N13:

```text
Subject: =?UTF-8?B?W2NyaXRpY2FsXSBGSVJJTkcgQVBJIGVycm9yIHJhdGUgd2hpbGUg?=
 =?UTF-8?B?dGhlIEFQSSBhbnN3ZXJzIChhcGktZXJyb3JzKQ==?=
```

### 28.9 The send, the retry and the states of a row

1. One attempt sends one row of the outbox (26.13). It ends in a success or in a failure of one class.

| Class | Cause | Tried again |
|---|---|---|
| `dns` | The name does not resolve. | yes |
| `connect` | The connection fails. | yes |
| `tls` | The handshake or the check of the certificate fails, or the SMTP server offers no `STARTTLS`. | yes |
| `timeout` | The deadline `timeout` of the channel ends. | yes |
| `protocol` | The answer is not HTTP or SMTP, a body has not the form of the type, or the answer is longer than `CHANNEL_RESPONSE_MAX`. A `200` of `portal` with no `"duplicate": true` is also `protocol`, as is a `201` of `portal` with no member `targets` that is an integer of 0 to 1,000,000. | yes |
| `status` | An HTTP status that is not a success of the type. | by the table of rule 2 |
| `rejected` | `telegram` answers `200` with `"ok": false`. | when `error_code` is `429` or 500 and above |
| `smtp` | An SMTP reply `4xx` or `5xx`. | `4xx` yes, `5xx` no |
| `unknown_channel` | The configuration has no channel of this name at the send (T179). It also covers a pair with no destination whose block became a bot with no lock. Hune makes no attempt. | no |
| `text_too_long` | The rendered text is above the limit of the type (28.3 rule 31). Hune makes no request and makes no attempt. | no |
| `destination_gone` | The remote service refuses the destination: Discord (28.7 rule 11) or Telegram (28.6 rule 19). | no |

2. The statuses of each type:

| Type | Success | Status that Hune tries again | Final status |
|---|---|---|---|
| `portal` | `201`, or `200` with `"duplicate": true` | `408`, `429`, 5xx | 3xx, another 4xx |
| `webhook` | 2xx | `408`, `429`, 5xx | 3xx, another 4xx |
| `telegram` | `200` with `"ok": true` | `429`, 5xx | 3xx, another 4xx. A `403`, and a `400` of the rule 19 of 28.6, are `destination_gone`. |
| `discord` | 2xx | `429`, 5xx | 3xx, another 4xx. A `404`, and a `403` with the code 50001 or 50013, are `destination_gone`. |
| `email` | `250` after the data | the replies `4xx` | the replies `5xx` |

3. The retry has a bound. A row has `NOTIFY_MAX_ATTEMPTS` (6) attempts at most. After attempt k, the wait is item k of `NOTIFY_BACKOFF`: 10 s, 30 s, 60 s, 120 s and 300 s (26.2). The waits add to 520 s. Hune does not read `Retry-After`.
4. A final failure, or a failure of attempt 6, ends the row with the status `failed`. Hune never sends the row again. A `repeat` of the incident is a later chance for the channel (25.12). A `recovered` row that fails is lost, and the event and the metric show it.
5. The states of a row (`hune_alert_outbox.status`, 26.3):

| Status | Meaning | Next | Detail |
|---|---|---|---|
| `pending` | Not sent: due, or in a wait after a failure. | `sent`, `failed`, `cancelled`, `suppressed` | none |
| `sent` | An attempt ended in success. | none | none |
| `failed` | A final failure, or the failure of the last attempt. | none | The class of rule 1 |
| `cancelled` | The incident closed before the first attempt of the row. | none | `incident_closed` (25.10) |
| `suppressed` | A check at the render ended the row (26.13). | none | `silenced`, `never_opened` or `level_fell` (25.10) |

6. A row keeps the facts of a send in the columns of `hune_alert_outbox` (26.3). These are `status`, `attempts`, `first_attempt_at` (the start of attempt 1) and `finished_at` (the end of the last attempt). They are also `detail` (the class of a `failed` row), `last_status` (the HTTP status or the SMTP reply), `remote_code`, `final_failure` and `targets` (`portal` only). A row never keeps the body of an answer.
7. A remote code has a closed form, else Hune keeps `null`:
   - `portal`: the member `error.code` that matches `^[a-z][a-z0-9_]{0,63}$`.
   - `telegram`: the member `error_code` of a `rejected` answer, an integer of 100 to 599.
   - `discord`: the member `code` of the answer, an integer of 1 to 999,999.
   - `email`: the enhanced status code that matches `^[245]\.[0-9]{1,3}\.[0-9]{1,3}$`.
   - `webhook`: always `null`.
8. The delivery text of a row that ended has this form:

```text
<answer>, <attempts>[ in <span>][: final]
```

- `<answer>` is `status <HTTP status>` or `SMTP <reply>`, then a space and the remote code when the row has one. With no answer, it is the class.
- `<attempts>` is `1 attempt`, or `<k> attempts`. A row of the class `unknown_channel` or `text_too_long` has `0 attempts`.
- ` in <span>` is present when k is 2 or more. The span goes from the start of attempt 1 to the end of the last attempt. It is `<n> s` below 60 s, else `<n> min`. Hune rounds it to the nearest whole number, and a half goes up.
- `: final` is present on a `failed` row whose last failure is final by rules 1 and 2.
- A `suppressed` or `cancelled` row has the text `not sent: <detail>`.

Examples are `status 201, 1 attempt`, `SMTP 250, 1 attempt`, `status 403 forbidden_group, 1 attempt: final`, `status 502, 6 attempts in 9 min`, `timeout, 2 attempts in 11 s`, `unknown_channel, 0 attempts: final`, `text_too_long, 0 attempts: final`, `destination_gone, 1 attempt: final` and `not sent: silenced`.

9. The server builds the delivery text, and the route of the sends gives it (30.17). The page shows it as it is (30a.18). The row has no column for the type of its channel, so the server reads the type from the file. A row of a channel that left the file shows `status`.
10. The sends of a channel are its rows that ended (`sent`, `failed`, `suppressed` and `cancelled`), newest first by the end time (30.17). The page shows a `sent` row as sent, a `failed` row as failed, and the other two as not sent. The last send is the newest `sent` or `failed` row. With no such row kept, the state of the channel is not known: the page shows a neutral state, not an error (30a.18). A test writes no row (28.10), so a test is never the last send.
11. Each attempt that fails writes `notification.failed` (26.19). The last attempt writes it at the level `error` with `final = true`. Each success writes `notification.sent`. The metrics of 26.20 count the end of each row.
12. A status that the column Success of rule 2 does not hold is the class `status`, also a 2xx, for example `202` of `portal`. It is final when the column of the tried statuses does not hold it.

### 28.10 The test send

`POST /api/channels/{name}/test` sends one test message (30.17). It has three forms, by the block and by the body:

| Form | The block | The body | The text |
|---|---|---|---|
| Fixed channel | A fixed channel (28.1) | `{}` | The fixed test text of rule 4 |
| Bot page | A bot with no lock | `{"to": "<id>"}` | The text `Test from Hune` (rule 5) |
| Alert editor | A bot with no lock, or a fixed channel | `{"to": "<id>", "alert": {...}}`, or `{"alert": {...}}` | The real message of the draft, marked TEST (rule 6) |

1. The pod that gets the request sends the message. It does not need to be the leader.
2. The test writes no row, no transition and no state. It makes no incident. Its result shows in the answer, and the page shows it where the person started it (30a.18).
3. The route asks `channel.notify` on the channel (27.12) and no other question. In the mode `open`, no check applies (27.17). The route has no free text: no member of the body is a text that Hune sends as it is.
4. The fixed test text. The channel name takes the place of the uid, and the link names the page of the channel (30a.2). Vector AL-N20:

```text
[info] TEST Hune test message (ops-telegram)
at: 2026-12-01T12:03:30.000Z
link: https://hune.example.org/alerts#channel=ops-telegram
```

5. The text of a bot page is the fixed text `Test from Hune`, with no line, no link and no channel name. It is the same for Telegram and Discord. It tells the person in the target chat that the bot works, and it names no alert.
6. The real message. The member `alert` holds the members `uid`, `title`, `unit`, `message`, `series_line` and `steps` of the draft (30.17). Hune checks them with the rules of 22.2 and of 28.3 rules 22 and 27. The channels are those of `steps`. It refuses a bad value with `400 bad_request` and the pointer.

    Hune renders the text of 28.3 with the word `TEST`, the level `warning`, and `step` equal to `1 of <steps>`. The message has one sample series: the key `sample=1`, the value 42 and the level `warning`. `since` and `at` are the time of the request, and `link` is the page of the alert. The title of the first line holds the title of the draft.

    When the draft has a `message`, Hune puts `[TEST] ` at the start of the first line, because a Message can leave out `{{word}}`. Vectors AL-N24 and AL-N25 give the texts. A sample series never comes from a source, so the test reads no data of a source.
7. The title of `portal` is the first line of the text. The body of `webhook` has `word` `TEST`, `kind` `test`, `level` `info`, the channel name and the time `at`. It has `series` empty, `more` 0, the link, and `null` for each other member (28.5). `portal` and `webhook` have no template (28.3 rule 20), so their test has the fixed form.
8. The test uses the `Idempotency-Key` `hune-test-` and a UUID version 7, or the same text in `Message-ID`. The portal never merges two tests.
9. A test makes one attempt only, with the `timeout` of the channel. The answer gives the outcome: a success with the time of the attempt, or the class, the status and the remote code (30.17). It holds no secret, no URL and no part of the answer of the service.
10. A pod refuses a test of a channel within `TEST_MIN_SPACING` (10 s, 26.2) after its last accepted test of that channel. It measures this time on `mono()`. The refusal is `503 server_busy` with `Retry-After` (30.21). `MAX_INFLIGHT_CHANNEL_TESTS` bounds the tests at one time (30.21).
11. A test writes `notification.sent` or `notification.failed` with `kind` = `test` (26.19). The fields `incident`, `message` and `step` are `null`. It adds 1 to `hune_alert_channel_tests_total` (26.20).
12. A channel that is not in the file gives `404 not_found`. The page shows a failure as `status <status>, class <class>`, or `class <class>` with no status (30a.18).
13. The member `to`. A bot with no lock needs `to`, and it matches the form of the type (22.2 rule 9). A block with a lock, or a fixed channel, takes no `to`: the body with `to` gives `400 bad_request`. A test with `to` does not read the picker. So the test of an id that the bot cannot reach fails with the class `destination_gone` (28.9).

    The right of the test is `channel.notify` only, as for the fixed test. A person with this right can thus send the fixed text to each target that the bot reaches. T201 names the risk.
14. The member `alert` is for the alert editor only. A test of a fixed channel with `alert` sends the real message to that channel. A request with `alert` and a block of the type `portal` or `webhook` gives `400 bad_request`, because these types have no template.

### 28.11 The value text of a message

1. The value text of a series is the text of 9.15 for its value, with the member `unit` of the alert. The decimals are absent, so the text has the automatic decimals of 9.15. The text is the prefix, the text and the suffix of 9.15, with nothing between them. Hune then removes each space (U+0020) at the start and at the end, as the alert pages do (30a.7). Example: `sishort` gives `1` for 1, and 9.15 gives `1` and a space.
2. The server has a Rust copy of the function `formatNumber` of `web/js/units.js` in `hune-core`. The copy takes the decimals as an argument for its tests. A message gives no decimals.
3. The copy has no exact path of 9.15. The value of a series is a double (23.11), so no `number_text` reaches it.
4. These parts of the copy follow the rules of JavaScript:
   - The text of a number (`String(v)` in 9.15) is the text of 4.38, rule 9: the shortest text of RFC 8785, which `hune-core` writes already.
   - `Math.round` gives the nearest integer, and a half goes to positive infinity. A round of a half away from zero gives `-1235` for `-1234.5`, but 9.15 gives `-1234`. The copy MUST NOT use that round.
   - `auto_decimals` computes `log10(|v|)` as `ln(|v|) / LN10`, with `LN10` = 2.302585092994046 (9.15). The index of a scale uses `log10` (9.15).
   - `10^d` is exact for `d` from 0 to 22 in each engine and in the copy. For a larger `d` (a value below 1e-20), the copy uses the double nearest to the exact power. A browser can then show another last digit (T164).
5. Three units of 4.20 need a browser. A message uses the rules of this table.

| Unit | Page (9.15) | Message |
|---|---|---|
| `locale` | The language of the browser | The rule of `none`. The server has no language. |
| `dateTimeAsIso` | The zone of the dashboard | UTC |
| `dateTimeFromNow` | The time from the clock of the browser | The text of `dateTimeAsIso` in UTC. People read a message after its render, and a relative time is then false. |

6. A value in a message is finite. The condition gives `not_finite` for another value (23.20), so `NaN`, `∞` and `-∞` never occur.
7. For a value below about 1e-307, `10^d` is infinite, and 9.15 gives the text `NaN` and a run of zeros. For 5e-324, this text has 330 characters. The copy gives the same text, and section 33 holds the correction of both copies. The rule of fit (28.3) lists fewer series when such a text is long.
8. The shared vectors:
   - The Rust tests read `tests/frontend/vectors/FE-06-units.json` as it is. They run each item of `cases` with no member `exact`, each item of `toFixed` and `autoDecimals`, and each item of `time` with `zone` = `utc`.
   - The Rust tests also read `tests/frontend/vectors/FE-06-units-h.json` as it is, and they run its table `units`. Its list `display` needs the field display of the page, so the Rust tests skip it.
   - The file `tests/frontend/vectors/FE-202-alert-value-text.json` holds the cases of a message value. Its form is `{"id": "FE-202", "cases": [...], "message": [...]}`. An item has `unit`, `v` and `expect`, as an item of `cases` of FE-06 with `d` = `null`.
   - The JavaScript tests run `cases` through `formatNumber` with no decimals. The Rust tests run `cases` and `message`. `message` holds the cases of rule 5 and of the removal of spaces of rule 1, which `formatNumber` does not apply.

The items of FE-202:

| List | `unit` | `v` | `expect` |
|---|---|---|---|
| `cases` | `percent` | `61.2`, `4.5`, `-0.5` | `61.2%`, `4.50%`, `-0.500%` |
| `cases` | `none` | `-1234.5`, `1234.5`, `1.005`, `999.5` | `-1234`, `1235`, `1.00`, `1000` |
| `cases` | `none` | `99.99999999999999`, `0.30000000000000004` | `100.0`, `0.300` |
| `cases` | `none` | `123456789012345680000`, `1e21`, `1e-7`, `0.000001234`, `1.234e-10` | `123456789012345680000`, `1e+21`, `1e-7`, `0.00000123`, `1.23e-10` |
| `cases` | `short`, `s`, `s` | `1.5e21`, `86399.6`, `1e300` | `1.50 Sext`, `24.0 hours`, `3.168879072405718e+292 years` |
| `cases` | `bytes` | `1.7976931348623157e308` | `1.4870169084777829e+284 YiB` |
| `cases` | `suffix: req`, `prefix:$`, `currencyEUR`, `dtdhms` | `42`, `42`, `-1500`, `98765432` | `42 req`, `$42`, `-€1.50K`, `1143 d 02:50:32` |
| `message` | `locale`, `dateTimeAsIso`, `dateTimeFromNow`, `sishort` | `1234.5678`, `1794211200000`, `1794211200000`, `1` | `1235`, `2026-11-09 08:00:00`, `2026-11-09 08:00:00`, `1` |

### 28.12 Conformance vectors: the message texts (AL-N)

The vectors are the file `tests/golden/alert/AL-N-messages.json`. The Rust tests of the renderer read it. An item gives the type, the inputs of the row and the expected bytes. Each item uses this fixture, unless the item says more:

- The alert: uid `api-errors`, title `API error rate while the API answers`, folder `api`, unit `percent`, `notify` with 2 escalation steps.
- The incident `0192a1b2-0000-7000-8000-000000000001` opens at `2026-12-01T12:03:00.000Z`. The first attempt is at `2026-12-01T12:03:30.000Z`.
- The keys: `alerting.public_url` = `https://hune.example.org` and `alerting.max_series_listed` = 3.
- The condition: `warning` above `20` and `critical` above `50`.
- The series: `host=ch-1` with `61.2` at `critical`, `host=ch-2` with `22`, `host=ch-3` with `21.5` and `host=ch-4` with `20.5` at `warning`, and `host=ch-5` with `3`, `clearing`.

In the table, `\n` stands for one LF. `H1` stands for `since: 2026-12-01T12:03:00.000Z\nat: 2026-12-01T12:03:30.000Z`, and `L` stands for `link: https://hune.example.org/alerts#alert=api-errors`. The first line of each text is the line of 28.3 with the title and `(api-errors)`, shown here as `<T>`.

| Id | Type | Case | Expected text |
|---|---|---|---|
| AL-N01 | `telegram` | `opened`, step 1, series `host=ch-1` only | `[critical] FIRING <T>\nstep: 1 of 2\nH1\n1 series:\n- host=ch-1: 61.2% (critical)\nL` |
| AL-N02 | `telegram` | `opened`, step 1, the 5 series: the cap gives `and 2 more` | The text of 28.3 |
| AL-N03 | `telegram` | `opened` of an `error` incident, step 1, reason of the code `timeout` on ref `A` | `[critical] ERROR <T>\nstep: 1 of 2\nH1\nreason: Query A failed: timeout\nL` |
| AL-N04 | `telegram` | `raised` to `critical`, series `host=ch-1` and `host=ch-2` | `[critical] RAISED <T>\nlevel: raised to critical\nH1\n2 series:\n- host=ch-1: 61.2% (critical)\n- host=ch-2: 22% (warning)\nL` |
| AL-N05 | `telegram` | `repeat` at the level `warning`, series `host=ch-2` and `host=ch-4` | `[warning] REPEAT <T>\nH1\n2 series:\n- host=ch-2: 22% (warning)\n- host=ch-4: 20.5% (warning)\nL` |
| AL-N06 | `telegram` | `recovered`, closed at 12:40:00, attempt at 12:40:30, last values 4.5 and 3 | `[critical] RECOVERED <T>\nsince: 2026-12-01T12:03:00.000Z\nuntil: 2026-12-01T12:40:00.000Z\nat: 2026-12-01T12:40:30.000Z\n2 series:\n- host=ch-1: 4.50%\n- host=ch-2: 3%\nL` |
| AL-N07 | `telegram` | `recovered` after a disable at 12:20:00, level `warning`, series `host=ch-2` | `[warning] RECOVERED <T>\nsince: 2026-12-01T12:03:00.000Z\nuntil: 2026-12-01T12:20:00.000Z\nclosed: alert disabled\nat: 2026-12-01T12:20:30.000Z\n1 series:\n- host=ch-2: 22%\nL` |
| AL-N08 | `telegram` | `recovered` of an `error` incident after a delete at 13:00:00 | `[critical] RECOVERED <T>\nsince: 2026-12-01T12:03:00.000Z\nuntil: 2026-12-01T13:00:00.000Z\nclosed: alert deleted\nat: 2026-12-01T13:00:30.000Z\nreason: Query A failed: timeout\nL` |
| AL-N09 | `telegram` | `opened`, one series with the key `host=<b>x</b>, owner=@everyone, team=*ops*` | The text of AL-N01 with the line `- host=<b>x</b>, owner=@everyone, team=*ops*: 61.2% (critical)`: no escape |
| AL-N10 | `discord` | The input of AL-N09 | The text of AL-N11 with the line `- host=\<b\>x\</b\>, owner=\@everyone, team=\*ops\*: 61.2% (critical)` |
| AL-N11 | `discord` | The input of AL-N01 | The text of AL-N01 with `(api\-errors)` in the first line and the line `- host=ch\-1: 61.2% (critical)` |
| AL-N12 | `discord` and `telegram` | 10 series in breach, keys `k=00aaa...` to `k=09aaa...` of 500 bytes, each with the value 61.2 at `critical`, cap 10 | `discord`: 3 series listed and `and 7 more`, 1,782 units. `telegram`: 7 series listed and `and 3 more`, 3,865 units. No key is cut. |
| AL-N13 | `email` | The input of AL-N01 | The subject of 28.8. The body is the text of AL-N01 with CRLF, in base64. |
| AL-N14 | `email` | The title `Débit d'écriture élevé`, uid `ingest-rate`, level `warning` | `Subject: =?UTF-8?B?W3dhcm5pbmddIEZJUklORyBEw6liaXQgZCfDqWNyaXR1cmUgw6ls?=` and the folded line ` =?UTF-8?B?ZXbDqSAoaW5nZXN0LXJhdGUp?=` |
| AL-N15 | `portal` | The input of AL-N01 | `[critical] FIRING API error rate while the API answers (api-errors)` |
| AL-N16 | `portal` | `RECOVERED`, level `critical`, a title of 64 characters `T`, a uid of 40 characters `a` | Form A of 128 units. With a title of 65 characters, form B: `[critical] RECOVERED (aaaa...a)` of 63 units. |
| AL-N17 | `webhook` | The input of AL-N04 with the step of the pair 1 | The body of 28.5 with `word` `RAISED` and the 2 series |
| AL-N18 | `webhook` | `opened`, step 1, series `host=ch-1` and `host=ch-2` | The body of 28.5, in the compact form |
| AL-N19 | `webhook` | `recovered` of an `error` incident after a disable, step of the pair 2, incident `...0002` | `"word":"RECOVERED","kind":"error"`, `"closed_at":"2026-12-01T13:00:00.000Z","close_reason":"disabled"`, `"series":[]`, `"reason":"Query A failed: timeout"` |
| AL-N20 | `telegram`, `webhook` | A test of `ops-telegram` and a test of `billing-webhook` | The text of 28.10. The webhook body: `{"schema":"hune.alert.v1","word":"TEST","kind":"test","channel":"billing-webhook","incident_id":null,"alert":null,"level":"info","step":null,"steps":null,"opened_at":null,"closed_at":null,"close_reason":null,"at":"2026-12-01T12:03:30.000Z","series":[],"more":0,"reason":null,"url":"https://hune.example.org/alerts#channel=billing-webhook"}` |
| AL-N21 | `telegram` | `opened`, the series `""` with no value and the level `critical` (24.7) | The text of AL-N01 with the line `- (no labels): no value (critical)` |
| AL-N22 | `telegram` | `opened`, one series, the units `locale` (1234.5678), `dateTimeFromNow` (1794211200000) and `bytes` (1536) | The series lines `- host=ch-1: 1235 (critical)`, `- host=ch-1: 2026-11-09 08:00:00 (critical)` and `- host=ch-1: 1.50 KiB (critical)` |
| AL-N23 | `telegram` | `opened`, step 1, the 5 series, cap 3. `message` = `{{title}}: {{count}} series, worst {{max_key}} at {{max}}`, `series_line` = `{{key}} is {{value}} ({{level}})` | `API error rate while the API answers: 5 series, worst host=ch-1 at 61.2%\nhost=ch-1 is 61.2% (critical)\nhost=ch-2 is 22% (warning)\nhost=ch-3 is 21.5% (warning)\nand 2 more`: no line `step:`, `since:`, `at:`, `5 series:` or `link:` |
| AL-N24 | `telegram` | A test of the alert editor (28.10 rule 6): uid `orders-backlog`, title `Orders backlog`, unit `percent`, `steps` 2, `message` = `{{title}} ({{uid}}): {{count}} series`, `series_line` = `{{key}}: {{value}}` | `[TEST] Orders backlog (orders-backlog): 1 series\nsample=1: 42%` |
| AL-N25 | `telegram` | The test of AL-N24 with no `message` and no `series_line`, at `2026-12-01T12:03:30.000Z` | `[warning] TEST Orders backlog (orders-backlog)\nstep: 1 of 2\nsince: 2026-12-01T12:03:30.000Z\nat: 2026-12-01T12:03:30.000Z\n1 series:\n- sample=1: 42% (warning)\nlink: https://hune.example.org/alerts#alert=orders-backlog` |
| AL-N26 | `discord` | `opened`, step 1, the series `host=ch_1` at 61.2 only. `message` = `**{{title}}** at {{max_key}}` | `**API error rate while the API answers** at host=ch\_1\n- host=ch\_1: 61.2% (critical)`. The text of the author keeps its `**`. The value of `{{max_key}}` has the escape of 28.7 rule 4. The line of the series keeps the fixed form, so it has no `{{...}}`. |
| AL-N27 | `discord` | `opened`, one series with a key of 500 bytes. `message` = the variable `{{max_key}}` five times, with one space between | No text: the row ends `failed` with `text_too_long`, 0 attempts, `final_failure` = `true` (28.3 rule 31). The Message alone has 2,504 units, above 2,000. The save refuses this template (28.3 rule 28). The input is a stored document that was changed by hand, or a block that changed its type. |
| AL-N28 | `telegram` | The input of AL-N01 with `series_line` = `{{label.host}} at {{value}}` and no `message` | The text of AL-N01 with the line `ch-1 at 61.2%` in place of the line `- host=ch-1: 61.2% (critical)`: the header and the line `1 series:` stay |
| AL-N29 | `telegram` | The input of AL-N01 with `series_line` = `{{key}} {{raw}} {{unit}} [{{label.team}}]` | The line `host=ch-1 61.2 percent []`: `{{raw}}` is the JSON number, `{{unit}}` is the member as written, and `{{label.team}}` is empty |
| AL-N30 | `email` | `opened` with `message` = `Late: {{count}}`; then with `message` = `\n{{title}}` | The subject `Late: 5`; then the subject `[critical] FIRING (api-errors)`, because the first line is empty (28.3 rule 29) |
| AL-N31 | `portal`, `webhook` | The input of AL-N23 | The title of AL-N15, and the body of AL-N17 with the word `FIRING`: no template applies to these types (28.3 rule 20) |
| AL-N32 | `telegram`, `discord` | A test of a bot page (28.10 rule 5) | The text `Test from Hune`, with no other byte |
| AL-N33 | `telegram` | The input of AL-N23 with the Message `{{lag}}` | No text: the renderer is not called, because the save refuses the template (AL-V67). A row whose stored template is not valid at the render (a damaged document) takes the template of the newest valid version, as the title does (28.3 rule 16), and has no template when there is none. |

A key with a character that 24.6 rule 4 refuses has no vector here. The run refuses such a key with `bad_series_key`, so no message can hold it. AL-M29 (25.17) holds that case.

## 29. Configuration keys and contradictions

Section 29 gives the keys of the alert module in the form of section 13. It adds the blocks `alerting`, `alerting.postgres`, `alerting.postgres.owner` and `channel "<name>"`. It follows the nine rules of 13.2.

### 29.1 Rules for these keys

1. No limit, timeout or pool key of this section has a default value. The file gives each key that applies, and no key that does not apply. A default would hide a request. Four optional keys take a value from another place when the file omits them: `alerting.state_path` (the fixed file of 26.1b), `alerting.postgres.server_name` (the host), and `alerting.postgres.owner.host` and `alerting.postgres.owner.port` (the values of `alerting.postgres`). The effective configuration shows each of them with the source `default` (29.10).
2. The block `alerting` is always in the file, as the block `telemetry` is (13.7). The key `alerting.enabled` is always necessary.
3. With `alerting.enabled = false`, the file holds `alerting { enabled = false }` and nothing else for the module. Each other key of the block and each `channel` block stop the start with the mode error of the engine (C37).
4. The values come from the file only (rule 5 of 13.2). 29.6 gives the keys that accept `_env` and `_file`. A secret accepts only `_env` and `_file`.
5. A duration uses the syntax of 13.4: one whole number and one unit among `ms`, `s`, `m` and `h`. The unit `d` is not valid in the file. An alert document uses the durations of 4.4 and can hold `7d`.
6. Hune reads the block one time at start into the typed structure (rule 4 of 13.2). A change of a key needs a restart (13.26).

The limits of two kinds are different:

- The parse limits of an alert document are constants of the code (22.22, 23.23): 8 queries, 16 expressions, the Math limits, 4 levels, 4 escalation steps, 8 channels in a step and `MAX_ALERT_BYTES`. They are not keys, so a document that is valid on one instance is valid on each instance. The MongoDB parser has the same rule (7.28).
- The run budgets are keys (29.4): `alerting.max_evaluation_time`, `alerting.max_series`, `alerting.max_cells` and `alerting.max_concurrent_evaluations`. A budget depends on the deployment. A valid document can still pass a budget at a run, and the run is then an error run (24.12).

This settles the owner rule "each limit is a key" against the precedent of 7.28 and of D12. A parse limit is a property of the format, and a run budget is a property of the deployment. The admission constants of the routes (30.21) are constants, as in 6.27.

### 29.2 Reading order

The key table, `print-config` and the start log use one order. The block `alerting` comes after each block of 13.7. The block `alerting.postgres` comes after the keys of `alerting`, with its block `owner` in the order of 29.4a. The `channel` blocks come after the block `alerting`, in the order of the file (13.20). The keys of a block come in the order of the tables of 29.4, 29.4a and 29.5.

### 29.3 Blocks

Rows added to the table of 13.7:

| Block | Count | Necessary when | Forbidden when |
|---|---|---|---|
| `alerting` | 1 | always | never |
| `alerting.postgres` | 0 or 1 | never (the block is optional). A read-only volume needs this block or `alerting.state_path` (C46). | `alerting.enabled = false` (C37), the block `storage.postgres` exists (C41), or the key `alerting.state_path` exists (C44) |
| `alerting.postgres.owner` | 0 or 1 | never (the block is optional) | never |
| `channel "<name>"` | 0 to 64 | no condition | `alerting.enabled = false` |

The label `<name>` of a channel matches `^[a-z0-9][a-z0-9-]{0,39}$` (4.3). It is unique among the `channel` blocks, and it is the id of the node `channel:<name>` (27.3). The name spaces of the sources and of the channels are separate.

A file with `alerting.enabled = true` and no `channel` block is valid. Hune then records the incidents and sends no message, and the start gives W19. Such a file has no key `alerting.ca_file` (C40). A file whose channels all have an `http` URL has no channel with TLS (28.2 rule 2), so it has no key `alerting.ca_file` either.

### 29.4 Key table: alerting

Each key below, except `alerting.enabled`, `alerting.ca_file` and `alerting.state_path`, is necessary when `alerting.enabled = true` and forbidden when `alerting.enabled = false`. The last column is not a default (13.7). The bounds follow one rule. The lower bound is the lowest value that works. The upper bound is the value above which the memory, the rows or the time of the leader have no useful bound.

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value |
|---|---|---|---|---|---|---|
| `alerting.enabled` | Boolean. The value `true` starts the module: the leader, the scheduler and the dispatcher (26.10, 26.11, 26.13), the routes of section 30 and the actions of 27.2. Both stores, a volume and PostgreSQL, hold alerts. The state of the alerts follows 26.1a and 26.1b (C41, C44 to C48). | no | V | always | never | `false` (local), `true` (distributed) |
| `alerting.min_interval` | Duration, 1s to 1h. The lowest `every` of an alert (class C, 22.5). It is at least `alerting.max_evaluation_time` (C32): a run ends before the next run of the fastest alert. A floor above 1h would refuse an hourly alert. | no | V | `alerting.enabled = true` | `alerting.enabled = false` | `"30s"` |
| `alerting.max_evaluation_time` | Duration, 1s to 10m. The longest wall time of one run, from its start to its last expression. The run then stops with the run code `evaluation_timeout` (24.12). It also bounds the deadline of each query of the run (24.3). Above 10 minutes, one run holds a place of the leader for too long. | no | V | `alerting.enabled = true` | `alerting.enabled = false` | `"30s"` |
| `alerting.max_concurrent_evaluations` | Integer, 1 to 256. The most runs at one time on the leader (24.3). Each run holds up to `alerting.max_cells` cells, so the key bounds the memory of the runs (see below the table). | no | V | `alerting.enabled = true` | `alerting.enabled = false` | `8` |
| `alerting.max_series` | Integer, 1 to 10000. The most series or items of one ref, and of the condition (23.23). Above it, the run error `too_many_series`; Hune never cuts the data. A decided run writes one value row for each condition series, in one transaction (26.12). The upper bound keeps this transaction under 10000 value rows, and 40000 rows of series and of members (`MAX_SERIES_ROWS_FACTOR`). It is at most `alerting.max_cells` (C36). | no | V | `alerting.enabled = true` | `alerting.enabled = false` | `1000` |
| `alerting.max_cells` | Integer, 1000 to 100000000. The most cells that one run holds at one time, over all its refs. Rule B3 of 23.23 counts the cells: one for each item of a ref, and one for each point of a series. Above it, the run error `too_many_cells`; Hune never cuts the data. The unit of the budget is 16 bytes for each cell: a time of 8 bytes and a double of 8 bytes. Thus 100000000 cells take 1.6 GB, the most that one run can hold. The lower bound holds 8 small queries of 125 points. | no | V | `alerting.enabled = true` | `alerting.enabled = false` | `1000000` |
| `alerting.max_silence` | Duration, 1m to 720h. The longest silence: `end_ms` minus `start_ms` (25.13, 30.16). The bound of 30 days keeps a silence from a permanent mute. | no | V | `alerting.enabled = true` | `alerting.enabled = false` | `"168h"` |
| `alerting.quick_silence` | Duration, 1m to 720h, at most `alerting.max_silence` (C35). The length of the silence that the Silence button of a card or of a group card makes, with the fixed note "Silenced from the card" (25.13, 30a.17). The session gives the value to the page (30.18). | no | V | `alerting.enabled = true` | `alerting.enabled = false` | `"1h"` |
| `alerting.value_retention` | Duration, 1h to 2160h. How long a stored value and a row of the run log stay (24.9, 24.10, 26.9). The lower bound is the shortest useful chart. The upper bound of 90 days bounds the tables: an alert with 100 series and `every = "1m"` writes 144000 value rows a day. | no | V | `alerting.enabled = true` | `alerting.enabled = false` | `"720h"` |
| `alerting.incident_retention` | Duration, 1h to 8760h. How long a closed incident stays, with the rows that 26.9 attaches to it. An open incident is never removed. The upper bound is one year: an incident is rare and small. | no | V | `alerting.enabled = true` | `alerting.enabled = false` | `"2160h"` |
| `alerting.transition_retention` | Duration, 1h to 8760h, at most `alerting.incident_retention` (C34). How long a transition stays (25.15, 26.9). A transition has no meaning without its incident. | no | V | `alerting.enabled = true` | `alerting.enabled = false` | `"720h"` |
| `alerting.repeat_interval` | Duration, 1m to 168h. The time between two `REPEAT` messages of one pair (25.12). It is more than `alerting.group_window` (C33). The upper bound is one week: a longer wait hides an incident that stays open. | no | V | `alerting.enabled = true` | `alerting.enabled = false` | `"4h"` |
| `alerting.group_window` | Duration, 1s to 1h. The grouping window of 25.11: Hune adds it to the due time of each message row (25.8). The value `0s` is not valid: give `1s` for the shortest wait. Above 1h, the first message of an incident comes too late. | no | V | `alerting.enabled = true` | `alerting.enabled = false` | `"30s"` |
| `alerting.max_series_listed` | Integer, 1 to 100. The most series lines of one message, then the line `and <N> more` (28.3). A line holds a series key of 512 bytes at most, a value text of 28.11 and a level: about 1,000 bytes. So 100 lines keep the text of 28.3 under 100 KiB. 28.3 gives the rule for a type with a smaller limit. | no | V | `alerting.enabled = true` | `alerting.enabled = false` | `20` |
| `alerting.public_url` | Text of 1 to 512 bytes: an absolute URL with the scheme `https` or `http`, a host, an optional port and an optional path with no `/` at its end. No query, fragment or user info (29.7). It is the public address of the root of Hune, with the path prefix of the proxy, for example `https://hune.example.org/hune`. It is the one absolute URL of Hune (6.1). With two or more prefixes (12.6a), give the prefix that people use. Each message has the line `link: <public_url>/alerts#alert=<uid>` (28.3). The bound of 512 bytes keeps the longest text with no series line under the limit of `discord` (28.3 rule 15). | no | V | `alerting.enabled = true` | `alerting.enabled = false` | `"https://hune.example.org"` |
| `alerting.ca_file` | Absolute path of a PEM file (13.6, 13.13). The trust roots of the TLS link of each channel with TLS (28.2 rule 2). Hune uses no system store (12.14), so the file holds the root of each host of such a channel, a public host too. | no | V | `alerting.enabled = true` and the file has a channel with TLS | `alerting.enabled = false`, or the file has no channel with TLS (C40) | `"/run/secrets/alerting-ca/ca.pem"` |
| `alerting.state_path` | Absolute path of 1 to 4096 bytes, in canonical form (29.7). The SQLite file of the state of a volume (26.1b). The key is optional. When it is absent, a writable volume uses `<storage.volume.path>/.hune/state.sqlite3`. The parent directory exists (C48). With `storage.read_only = true`, the path is outside the volume (C47). One Hune process holds a lock on the file. | no | V | `storage.read_only = true`, the store is a volume and the block `alerting.postgres` is absent (C46) | `alerting.enabled = false` (C37), the block `storage.postgres` exists (C45), or the block `alerting.postgres` exists (C44) | `"/var/lib/hune/state.sqlite3"` |

Hune stops the start when a key is out of its range, with the message form of 13.14: `expected <type and range>, found <value>`. Three keys bound a run: 24.12 gives their run codes `evaluation_timeout`, `too_many_series` and `too_many_cells`.

The cells of the runs take at most `alerting.max_concurrent_evaluations` x `alerting.max_cells` x 16 bytes. Each dry run that runs (`MAX_INFLIGHT_DRY_RUNS`, 30.21) adds `alerting.max_cells` x 16 bytes at most. The frames of the queries, with the label sets of the refs, take their memory from `server.max_result_memory_bytes` (8.8). W17 warns when the cells of the runs can take more than this budget. The reference values give 8 x 1000000 x 16 bytes = 128 MB.

### 29.4a Key table: alerting.postgres

The block `alerting.postgres` names the PostgreSQL state database of a file with `storage.volume` (26.1a, C41, C44). It replaces the SQLite file. Its keys are the connection keys of `storage.postgres` (13.10), with the same types, ranges and checks of 13.13. Each key below is necessary when the block exists, except the keys that the table marks optional. The block `owner` is optional. No key has a default for a limit or a timeout.

The reference files of 13.16 and 13.17 have no such block. The last column gives the values of the generated reference only (13.21).

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value |
|---|---|---|---|---|---|---|
| `alerting.postgres.host` | A DNS name of 1 to 253 bytes, or an IP address. The primary server itself, never a pooler (26.1a rule 13). | no | V | the block exists | never | `"hune-alerting-rw"` |
| `alerting.postgres.port` | Integer, 1 to 65535. | no | V | the block exists | never | `5432` |
| `alerting.postgres.database` | Text of 1 to 63 bytes, no control character. | no | V | the block exists | never | `"hune_alerting"` |
| `alerting.postgres.user` | Text of 1 to 63 bytes, no control character. The application role (5.25). | no | V, E, F | the block exists | never | `user_file = "/run/secrets/alerting-pg/username"` |
| `alerting.postgres.password` | Text of 1 to 1024 bytes. | yes | E, F | the block exists | never | `password_file = "/run/secrets/alerting-pg/password"` |
| `alerting.postgres.tls_mode` | `"verify-full"` or `"disable"`. `verify-full` checks the certificate and the name (12.14) and needs `ca_file`. `disable` uses no TLS. | no | V | the block exists | never | `"verify-full"` |
| `alerting.postgres.ca_file` | Absolute path of a PEM file (13.13). | no | V | `alerting.postgres.tls_mode = "verify-full"` | `alerting.postgres.tls_mode = "disable"` | `"/run/secrets/alerting-pg-ca/ca.crt"` |
| `alerting.postgres.server_name` | A DNS name of 1 to 253 bytes. The name that the certificate must hold. The key is optional: when it is absent, the name is `host`. It is necessary when `host` is an IP address (C49). | no | V | never (the key is optional) | `alerting.postgres.tls_mode = "disable"` | `"hune-alerting-rw"` |
| `alerting.postgres.max_connections` | Integer, 2 to 64. The size of the pool of the routes of the state. The lock session is not in it (26.10 rule 1). | no | V | the block exists | never | `4` |
| `alerting.postgres.connect_timeout` | Duration, 1s to 1m. | no | V | the block exists | never | `"5s"` |
| `alerting.postgres.statement_timeout` | Duration, 100ms to 1m. Also `idle_in_transaction_session_timeout` (5.23). | no | V | the block exists | never | `"10s"` |
| `alerting.postgres.schema_lock_timeout` | Duration, 1s to 10m. The longest wait for the schema lock, and for each lock of the schema work (26.1a rule 6). | no | V | the block exists | never | `"60s"` |

The block `alerting.postgres.owner` names the owner role of the state database. It is optional. When it is absent, the application role is the owner, and the owner connection uses the host and the port of `alerting.postgres`. When it is present, `user`, `password` and `statement_timeout` are necessary, and `host` and `port` are optional.

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value |
|---|---|---|---|---|---|---|
| `alerting.postgres.owner.host` | A DNS name of 1 to 253 bytes, or an IP address. The primary server itself, never a pooler. When the key is absent, the host is `alerting.postgres.host`. | no | V | never (the key is optional) | never | `"hune-alerting-primary"` |
| `alerting.postgres.owner.port` | Integer, 1 to 65535. When the key is absent, the port is `alerting.postgres.port`. | no | V | never (the key is optional) | never | `5432` |
| `alerting.postgres.owner.user` | Text of 1 to 63 bytes, no control character. The owner role, the role that owns the database. It can be the same role as `alerting.postgres.user` (5.25, item 2). | no | V, E, F | the block `owner` exists | never | `user_file = "/run/secrets/alerting-pg-owner/username"` |
| `alerting.postgres.owner.password` | Text of 1 to 1024 bytes. The password of the owner role. | yes | E, F | the block `owner` exists | never | `password_file = "/run/secrets/alerting-pg-owner/password"` |
| `alerting.postgres.owner.statement_timeout` | Duration, 1s to 1h. The longest statement of the schema work. It is more than `alerting.postgres.schema_lock_timeout` (C42). Without the block `owner`, the longest statement is twice `alerting.postgres.schema_lock_timeout`. | no | V | the block `owner` exists | never | `"120s"` |

The owner connection uses the database name and the TLS settings of `alerting.postgres`, as the owner connection of `storage.postgres` does (13.10). With `tls_mode = "verify-full"`, the owner session requires channel binding (5.23 item 6). `print-config` adds the derived line `alerting.postgres.schema_version = <n>  # derived` after the last key of the block, as 13.20 does for `storage.postgres`.

### 29.5 Key table: channel

A channel is a block `channel "<name>"`. The key `type` is the mode key. The keys of a type exist only with that type (C38). Section 28 gives the use of each type and each key. In the table, `<name>` stands for the label, and "the type" is the value of the key `type` of the block.

| Key | Type and range | Secret | Forms | Necessary when | Forbidden when | Reference value |
|---|---|---|---|---|---|---|
| `channel "<name>".type` | `"portal"`, `"webhook"`, `"telegram"`, `"discord"` or `"email"` (28.1). | no | V | always | never | `"telegram"`, `"portal"`, `"webhook"` (distributed) |
| `channel "<name>".label` | Text of 1 to 60 characters, no control character. The label in the page and in the action document (27.5). | no | V | always | never | `"Ops Telegram"` |
| `channel "<name>".timeout` | Duration, 1s to 60s. The longest time of one attempt, from the connection to the end of the answer (28.9). A longer attempt fails. | no | V | always | never | `"10s"` |
| `channel "<name>".base_url` (type `telegram`) | URL with the scheme `https`, a host and an optional port. No path, query, fragment or user info. The server of the Bot API. | no | V | the type is `"telegram"` | the type is another | `"https://api.telegram.org"` |
| `channel "<name>".bot_token` (type `telegram`) | Text of 1 to 256 bytes, no space and no control character. The token of the bot. | yes | E, F | the type is `"telegram"` | the type is another | `bot_token_file = "/run/secrets/telegram/token"` |
| `channel "<name>".chat_id` | Text that matches `^-?[0-9]{1,20}$` or `^@[A-Za-z0-9_]{5,32}$`. The lock of the operator: the chat that gets the messages. With this key, the block is a fixed channel, and an alert cannot choose another chat (28.1). With no such key, the block is a bot, and the alert holds the chat (22.2, 28.6). | no | V | never; the key is optional | the type is another | `"-1001234567890"` |
| `channel "<name>".webhook_url` | URL with the scheme `https`, a host, an optional port and a path. No query, fragment or user info. The URL holds the token of the webhook, so the key is a secret. Exactly one of `webhook_url` and the bot form: `base_url`, `bot_token` and `channel_id` (C43). | yes | E, F | the type is `"discord"` and the bot keys are absent | the type is another, or a bot key is present | `webhook_url_file = "/run/secrets/discord/webhook"` |
| `channel "<name>".base_url` (type `discord`) | URL with the scheme `https`, a host, an optional port and a path, with no `/` at its end. No query, fragment or user info. The server of the API of Discord with its version, for example `https://discord.com/api/v10`. Hune sends the message to `<base_url>/channels/<channel_id>/messages`. | no | V | the type is `"discord"` and `webhook_url` is absent | the type is another, or `webhook_url` is present | `"https://discord.com/api/v10"` |
| `channel "<name>".bot_token` (type `discord`) | Text of 1 to 256 bytes, no space and no control character. The token of the bot of Discord. Hune sends it in the header `Authorization: Bot <token>`. | yes | E, F | the type is `"discord"` and `webhook_url` is absent | the type is another, or `webhook_url` is present | `bot_token_file = "/run/secrets/discord/bot-token"` |
| `channel "<name>".channel_id` | Text that matches `^[0-9]{1,20}$`. The lock of the operator: the channel of Discord that gets the messages. With this key, the block is a fixed channel, and an alert cannot choose another channel (28.1). With no such key, the block is a bot, and the alert holds the channel (22.2, 28.7 rule 10). | no | V | never; the key is optional | the type is another, or `webhook_url` is present | `"123456789012345678"` |
| `channel "<name>".base_url` (type `portal`) | URL with the scheme `https` or `http`, a host and an optional port. No path, query, fragment or user info. The portal of the Inbox (28.4). The scheme `http` sends each request with no TLS, on a private network only (28.2 rule 11, W20). | no | V | the type is `"portal"` | the type is another | `"https://portal.example.org"` |
| `channel "<name>".api_key` | Text of 5 to 256 bytes that starts with `api_`, with no space and no control character. The key of a sender of the Inbox. The portal limits what it can do. | yes | E, F | the type is `"portal"` | the type is another | `api_key_file = "/run/secrets/portal-oncall/api-key"` |
| `channel "<name>".group` | Text of 1 to 64 characters of `a-z`, `0-9`, `-` and `_`. The id of an Inbox group. Exactly one of `group` and `user` (C99). | no | V | the type is `"portal"` and `user` is absent | the type is another, or `user` is present | `"oncall"` |
| `channel "<name>".user` (type `portal`) | Text of 1 to 128 bytes, no control character. The login of an account of the portal. Exactly one of `group` and `user` (C99). | no | V | the type is `"portal"` and `group` is absent | the type is another, or `group` is present | absent (the reference value uses `group`) |
| `channel "<name>".url` | URL with the scheme `https` or `http`, a host, an optional port and an optional path. No query, fragment or user info. Hune sends a `POST` with a JSON body (28.5). The URL can hold a token: give it with `url_env` or `url_file`. The scheme `http` sends each request with no TLS, on a private network only (28.2 rule 11, W20). | no | V, E, F | the type is `"webhook"` | the type is another | `"https://hooks.example.org/v1/alerts"` |
| `channel "<name>".header_name` | A header name of 1 to 64 bytes (29.7). The header that carries the credential of the webhook. | no | V | the type is `"webhook"` | the type is another | `"X-Api-Key"` |
| `channel "<name>".header_value` | Text of 1 to 4096 bytes of visible ASCII characters and spaces, with no space at either end. The value of the header. | yes | E, F | the type is `"webhook"` | the type is another | `header_value_file = "/run/secrets/billing-webhook/api-key"` |
| `channel "<name>".smtp_host` | A DNS name of 1 to 253 bytes. Not an IP address, because the certificate must hold the name. | no | V | the type is `"email"` | the type is another | `"smtp.example.org"` |
| `channel "<name>".smtp_port` | Integer, 1 to 65535. | no | V | the type is `"email"` | the type is another | `465` |
| `channel "<name>".tls_mode` | `"implicit"` or `"starttls"`. `implicit` starts TLS at the connection. `starttls` starts TLS after the greeting, and refuses the send when the server does not offer it. No mode sends in clear text. | no | V | the type is `"email"` | the type is another | `"implicit"` |
| `channel "<name>".user` (type `email`) | Text of 1 to 256 bytes, no control character. The login of the SMTP account. | no | V, E, F | the type is `"email"` | the type is another | `"alerts@example.org"` |
| `channel "<name>".password` | Text of 1 to 1024 bytes, no control character. The password of the SMTP account. | yes | E, F | the type is `"email"` | the type is another | `password_file = "/run/secrets/smtp/password"` |
| `channel "<name>".from` | An address of 3 to 254 bytes (29.7). The sender. | no | V | the type is `"email"` | the type is another | `"alerts@example.org"` |
| `channel "<name>".to` | List of 1 to 16 addresses (29.7), with no repeated item. The recipients. | no | V | the type is `"email"` | the type is another | `["oncall@example.org"]` |

The key `user` has two rows: one for the type `portal` and one for the type `email`. The key `bot_token` has two rows, and `base_url` has three rows (types `telegram`, `discord` and `portal`). The mode key `type` chooses the row, and the engine checks the value against that row only. The scheme of a URL of the type `portal` or `webhook` chooses TLS: no other key does it. The type `email` uses the SMTP client of Hune, because the workspace has no SMTP crate (28.8 rule 12, 33.2).

### 29.6 Keys that accept `_env` and `_file`

Rows added to the table of 13.5. Each other key of this section accepts the form V only.

| Key | Forms | Secret |
|---|---|---|
| `channel "<name>".bot_token` (types `telegram` and `discord`) | E, F | yes |
| `channel "<name>".webhook_url` | E, F | yes |
| `channel "<name>".api_key` | E, F | yes |
| `channel "<name>".url` (type `webhook`) | V, E, F | no |
| `channel "<name>".header_value` | E, F | yes |
| `channel "<name>".user` (type `email`) | V, E, F | no |
| `channel "<name>".password` | E, F | yes |
| `alerting.postgres.user` | V, E, F | no |
| `alerting.postgres.password` | E, F | yes |
| `alerting.postgres.owner.user` | V, E, F | no |
| `alerting.postgres.owner.password` | E, F | yes |

The key `url` of the type `webhook` is not a secret, so a value in the file stays valid.

The effective configuration shows a value from the file as it is. It hides a value from `url_env` or `url_file` as `<hidden>`, with its source (13.20). Each check of 29.7 applies to the value, with no regard to its source.

The keys `alerting.ca_file` and `alerting.state_path` are path keys, not an indirection (13.6). The key `alerting.public_url` is not a secret and is the same on each instance, so it accepts the form V only. The rules of 13.5 apply to each row. Give exactly one form, and never a secret in clear text. The variable or the file must exist and must not be empty.

### 29.7 Checks of values after the key table

Rows added to the table of 13.13:

| Value | Check |
|---|---|
| `alerting.ca_file` | The check of a CA file of 13.13: a regular file of 1 MiB at most, with 1 to 64 PEM blocks `CERTIFICATE`. |
| `alerting.state_path` | An absolute path in canonical form: no `.` or `..` segment, no empty segment and no `/` at the end. The error is `expected an absolute canonical path with no ".", ".." or empty segment and no last "/", found "<value>"`. In stage 2 (C48), `serve` and `check-config` also check that the parent directory exists and that the path is not a directory. The error is `expected a file path whose parent directory exists, found "<value>" (<reason>)`. The store commands do not read the disk for this check. |
| `alerting.public_url` | An absolute URL in canonical form: the scheme `https` or `http` in lower case, a host (a DNS name or an IP address), an optional port, and a path of 0 to 8 segments. A segment is `/` and 1 to 64 characters of `A-Z a-z 0-9 . _ ~ -`, not `.` or `..`. No `/` at the end, no query, no fragment and no user info. The error is `expected an absolute URL with the scheme https or http, a host, an optional port and a path with no "/" at its end, found "<value>"`. |
| The label of a `channel` block | `^[a-z0-9][a-z0-9-]{0,39}$`. The error is `expected a label that matches ^[a-z0-9][a-z0-9-]{0,39}$, found "<value>"`. |
| The URLs of a channel: `base_url`, `url` and the effective `webhook_url` | An absolute URL in canonical form, with the scheme of its row and the parts that its row permits. The scheme is `https`, or `https` or `http` for `base_url` of the type `portal` and `url` of the type `webhook`. The scheme `http` is the choice of no TLS (28.2 rule 11). The host is a DNS name or an IP address. The error of a secret URL shows `(value hidden)` (13.14). The error of a `url` that Hune reads from `url_env` or `url_file` shows `(value hidden)` and the source, for example `found (value hidden) from env:HOOK_URL`. |
| `channel "<name>".chat_id` | The two patterns of its row. |
| `channel "<name>".channel_id` | `^[0-9]{1,20}$`. The error is `expected a channel id that matches ^[0-9]{1,20}$, found "<value>"`. |
| `channel "<name>".base_url` of the type `discord` | The rule of the URL of a channel with a necessary path and the scheme `https`. A `/` at the end is an error, with the same text: Hune adds `/channels/<channel_id>/messages` to the value. |
| The effective `channel "<name>".api_key` | Starts with `api_`, the prefix of the keys of the senders of the Inbox. |
| `channel "<name>".header_name` | A token of RFC 9110: 1 to 64 bytes of ``[A-Za-z0-9!#$%&'*+.^_`\|~-]``. It is not a name of the list of `prometheus "<id>".header_name` (13.13), except `Authorization`, and not `Idempotency-Key`, with no regard to case. The error is `expected a header name that Hune does not set, found "Host"`. Section 28 uses this one list. |
| The effective `channel "<name>".header_value` | 1 to 4096 bytes of visible ASCII characters and spaces, with no space at either end. |
| `channel "<name>".smtp_host` | A DNS name: labels of 1 to 63 characters of `a-z`, `A-Z`, `0-9` and `-`, with no `-` at either end, and a last label that is not all digits. An IP address gives `expected a DNS name, not an IP address, found "<value>"`. |
| An address of `from` and of `to` | One `@`, and 3 to 254 bytes of printable ASCII with no space and none of `< > , ; : " \ ( ) [ ]`. The part before `@` is not empty. The part after `@` is a DNS name of the rule of `smtp_host`. No display name. |
| `channel "<name>".to` | A list holds no item twice. The comparison is exact. The error is `expected a list with no repeated item, found "<value>" more than once`. |
| The values of `alerting.postgres` and `alerting.postgres.owner` | The checks of 13.13 of the same keys of `storage.postgres`: the host, the CA file and the server name. |

The values that come from E and F get the same checks after Hune reads them. These checks are stage 2 of 13.19, so `check-config`, `print-config` and `serve` find the same errors.

### 29.8 Contradictions

Rows added to the table of 13.14. The checks C32 to C36 and C39 to C47 use the values of the file only. They are in stage 3 of 13.19, and no read mode skips them (13.18). The mode errors of C37 and C38 come from the engine in stage 1. C48 is a check of stage 2. C49 is the rule of 13.14 for each link with TLS and a key `server_name`: it also covers `alerting.postgres`.

| # | Keys | Rule | Message |
|---|---|---|---|
| C32 | `alerting.min_interval`, `alerting.max_evaluation_time` | The lowest interval is at least the longest run. | ``alerting.min_interval, alerting.max_evaluation_time: `alerting.min_interval` ("10s") is less than `alerting.max_evaluation_time` ("30s"): a run must end before the next run of the fastest alert`` |
| C33 | `alerting.group_window`, `alerting.repeat_interval` | The grouping window is less than the repeat interval. | ``alerting.group_window, alerting.repeat_interval: `alerting.group_window` ("1h") is not less than `alerting.repeat_interval` ("30m"): a repeat message must come after the window of its row`` |
| C34 | `alerting.transition_retention`, `alerting.incident_retention` | The transitions stay at most as long as the incidents. | ``alerting.transition_retention, alerting.incident_retention: `alerting.transition_retention` ("2160h") is more than `alerting.incident_retention` ("720h"): a transition has no meaning without its incident`` |
| C35 | `alerting.quick_silence`, `alerting.max_silence` | The silence of a card is at most the longest silence. | ``alerting.quick_silence, alerting.max_silence: `alerting.quick_silence` ("336h") is more than `alerting.max_silence` ("168h"): the Silence button of a card would make a silence that the route refuses`` |
| C36 | `alerting.max_series`, `alerting.max_cells` | A series or an item holds one cell at least, so the series are at most the cells. | ``alerting.max_series, alerting.max_cells: `alerting.max_series` (5000) is more than `alerting.max_cells` (1000): a series holds one cell at least`` |
| C37 | `alerting.enabled`, the other keys of `alerting`, the `channel` blocks | The other keys of the block and the `channel` blocks exist only with `alerting.enabled = true`. | The mode errors of the engine, with the mode key `alerting.enabled`. |
| C38 | `channel "<name>".type` and the keys of the types | The keys of a type exist only with that type. | The mode errors of the engine, with the mode key `channel "<name>".type`. |
| C39 | `channel "<name>".group`, `channel "<name>".user` | A channel of the type `portal` has exactly one of `group` and `user`. | ``channel "portal-oncall".group, channel "portal-oncall".user: `channel "portal-oncall".group` ("oncall") and `channel "portal-oncall".user` ("oncall-lead"): give exactly one of group and user`` and ``channel "portal-oncall": missing attribute; give exactly one of `group` and `user` `` |
| C40 | `alerting.ca_file`, the `channel` blocks and their URLs | With `alerting.enabled = true`, the key exists when the file has a channel with TLS (28.2 rule 2), and only then. Hune refuses a CA file that no link reads, as C5 does for the other links. The count of the first message is the number of channels with TLS, and the noun is `block` for 1 and `blocks` for more. | ``alerting.ca_file: missing attribute; expected an absolute path of a PEM file, because the file has 3 blocks `channel` with TLS``, ``alerting.ca_file: not permitted: the file has no block `channel`, so no link needs it`` and ``alerting.ca_file: not permitted: each block `channel` has an `http` URL, so no link needs it`` |
| C41 | `alerting.postgres`, `storage.postgres` | With `storage.postgres`, the block `alerting.postgres` is not permitted. A file names one Hune database (26.1a). | ``alerting.postgres: not permitted: the state of the alerts is in the database of `storage.postgres`; a file names one Hune database`` |
| C42 | `alerting.postgres.owner.statement_timeout`, `alerting.postgres.schema_lock_timeout` | The owner statement timeout is more than the schema lock timeout, as C19. | ``alerting.postgres.owner.statement_timeout, alerting.postgres.schema_lock_timeout: `alerting.postgres.owner.statement_timeout` ("30s") is not more than `alerting.postgres.schema_lock_timeout` ("1m"): the wait for the schema lock is one statement, so a shorter statement timeout cuts the wait; give an owner statement timeout that is more than the lock timeout`` |
| C43 | `channel "<name>".webhook_url`, `channel "<name>".base_url`, `channel "<name>".bot_token`, `channel "<name>".channel_id` | A channel of the type `discord` has `webhook_url`, or the bot form: `base_url` and `bot_token`, and `channel_id` when the file fixes the channel. The two forms never come together. | ``channel "chat-discord".webhook_url, channel "chat-discord".channel_id: `channel "chat-discord".webhook_url` and the bot keys `channel "chat-discord".channel_id`: give `webhook_url`, or the bot keys `base_url` and `bot_token`, not both``; ``channel "chat-discord": missing attribute; give `webhook_url`, or `base_url` and `bot_token` ``; and ``channel "chat-discord": missing attribute `bot_token`; the bot form of the type discord needs `base_url` and `bot_token` `` |
| C44 | `alerting.state_path`, `alerting.postgres` | The key and the block are exclusive: the state of the alerts is in one place. | ``alerting.state_path, alerting.postgres: `alerting.state_path` ("/var/lib/hune/state.sqlite3") and the block `alerting.postgres`: the state of the alerts is in one place; remove one of them`` |
| C45 | `alerting.state_path`, `storage.postgres` | With `storage.postgres`, the state is in the database of the store, so the key is not permitted. | ``alerting.state_path, storage.postgres: `alerting.state_path` ("/var/lib/hune/state.sqlite3") is not permitted with the block `storage.postgres`: the state of the alerts is in the database of the store`` |
| C46 | `alerting.state_path`, `alerting.postgres`, `storage.read_only` | A read-only volume needs a place for the state: the key or the block `alerting.postgres`. | ``alerting.state_path, alerting.postgres: expected `alerting.state_path` or the block `alerting.postgres`: the volume is read-only, so Hune cannot keep the state of the alerts in it`` |
| C47 | `alerting.state_path`, `storage.volume.path`, `storage.read_only` | With `storage.read_only = true`, the file is not inside the volume: the volume can be a read-only mount. | ``alerting.state_path, storage.volume.path: `alerting.state_path` ("/data/hune/state.sqlite3") is inside `storage.volume.path` ("/data/hune") and `storage.read_only` is true: the volume can be a read-only mount; give a path outside the volume`` |
| C48 | `alerting.state_path` | The parent directory of the file exists and is a directory, and the path is not a directory. Stage 2 of 13.19 checks it in the mode of `serve` and of `check-config`, and not in the modes of the store commands. | ``alerting.state_path: expected a file path whose parent directory exists, found "/var/lib/hune/state/state.sqlite3" (cannot read the directory "/var/lib/hune/state": NotFound)`` |

No other two keys of this section can contradict. `alerting.max_series_listed` above `alerting.max_series` is valid: the list then never reaches its bound. Each retention is 1h at least and `alerting.min_interval` is 1h at most, so no retention is shorter than the interval.

### 29.9 Warnings

Rows added to the table of 13.15. A warning never stops the start. The warnings W5 and W6 of 13.15 also cover `alerting.postgres` and its block `owner`.

| # | Condition | Key | Message |
|---|---|---|---|
| W16 | `alerting.enabled = true` and `access.mode = "open"` | `alerting.enabled` | With `storage.read_only = false`: `alerting.enabled is true and access.mode is open: each request that reaches server.listen can save an alert. The alert runs its queries on each source with the account of Hune, and sends messages through each channel.` With `storage.read_only = true`: `alerting.enabled is true and access.mode is open: each request that reaches server.listen can read each alert, silence it and send a test through each channel.` |
| W17 | `alerting.max_concurrent_evaluations` x `alerting.max_cells` x 16 is more than `server.max_result_memory_bytes` | `alerting.max_cells` | `alerting.max_cells: the cells of alerting.max_concurrent_evaluations runs can take <n> bytes, more than server.max_result_memory_bytes (<m>). Make sure that the pod has this memory.` |
| W18 | `alerting.public_url` has the scheme `http` and a host that is not a loopback address | `alerting.public_url` | `alerting.public_url has no TLS to a host that is not a loopback address: the link of each message opens the page in clear text.` |
| W19 | `alerting.enabled = true` and the file has no `channel` block | `alerting.enabled` | `alerting.enabled is true and the file has no channel block: Hune records the incidents and sends no message.` |
| W20 | A channel of the type `portal` or `webhook` has an `http` URL, and its host is not a loopback address | `channel "<name>".base_url` (type `portal`), `channel "<name>".url` (type `webhook`) | `channel "<name>".base_url has the scheme http for a host that is not a loopback address: the credential of the channel and each message cross the network in clear text.` The message names `channel "<name>".url` for the type `webhook`. |

W16 comes after W1 in the log (27.17). The order of the other lines is the order of this table. W20 gives one line for each such channel, in the order of the file. A loopback address is an address of the list of 13.15.

### 29.10 print-config, print-reference and the start log

`print-config` (13.20) prints one line for each key of 29.4, 29.4a and 29.5 that has a value, in the order of 29.2. A duration shows in its canonical form, and a list shows in brackets. A secret shows as `<hidden>`, with the source of its value: `env:VAR` or `file:/path`. The key `url` of the type `webhook` shows as `<hidden>` when its value comes from `url_env` or `url_file`.

A key with the forms E or F shows its own name, without `_env` or `_file`. A `channel` block shows the keys of its type only.

Four lines of the output for the file of 13.17 (29.11), one of each form:

```text
alerting.max_series = 1000  # file
alerting.value_retention = "720h"  # file
channel "ops-telegram".bot_token = <hidden>  # file:/run/secrets/telegram/token
channel "ops-telegram".chat_id = "-1001234567890"  # file
```

The other lines have the same form, in the order of 29.2. For the file of 13.16, the output gets one last line: `alerting.enabled = false  # file`.

For a file with the block `alerting.postgres`, the lines of the block come after the keys of `alerting`. A secret has the form `alerting.postgres.password = <hidden>  # file:/run/secrets/alerting-pg/password`. The derived line `alerting.postgres.schema_version = 4  # derived` comes after the last key of the block (29.4a). With no block `owner`, the five lines of `alerting.postgres.owner` show the values of the application role and of `alerting.postgres`, with the source `default`. With no key `server_name`, its line shows the host with the source `default`.

The line `alerting.state_path` comes after `alerting.ca_file`. With an editable volume and no key, it shows the fixed file with the source `default`, for example `alerting.state_path = "/var/lib/hune/dashboards/.hune/state.sqlite3"  # default`. With the key, it shows `# file`. A file with `storage.postgres` or with `alerting.postgres` has no such line.

`print-reference` (13.21) writes the blocks of this section from the key table in the code. `--format hcl` writes the blocks of 29.11 in the two profiles. `--format markdown` writes one table for each block of 29.3, with the columns of 13.21. The CI job `policy` compares the committed reference with the output.

The start log (13.22) follows the same rules. The line `server.config` holds one member for each line of `print-config`. The line `server.config.sources` holds the source of each value that is not `file`, for example `"channel \"ops-telegram\".bot_token": "file:/run/secrets/telegram/token"`. Hune never logs the value of a secret. One line `config.warning` comes for each warning of 29.9.

### 29.11 The reference rows and the example files

The table "Blocks" of `docs/configuration-reference.md` gets the four rows of 29.3, after the row `geomap`. It gets one table for each of the four blocks, with the rows of 29.4, 29.4a and 29.5.

The local file (13.16) gets this block at its end, after the `clickhouse` block. The file still gives one warning: W1.

```hcl
alerting {
  enabled = false
}
```

The distributed file (13.17) gets these blocks at its end, after the `clickhouse` block:

```hcl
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
  api_key_file = "/run/secrets/portal-oncall/api-key"
  group        = "oncall"
}

channel "billing-webhook" {
  type              = "webhook"
  label             = "Billing webhook"
  timeout           = "10s"
  url               = "https://hooks.example.org/v1/alerts"
  header_name       = "X-Api-Key"
  header_value_file = "/run/secrets/billing-webhook/api-key"
}
```

A bot is a block with no lock. This block of the type `discord` is a bot. It has no `channel_id`, and the author of an alert chooses the server, the category and the channel in the alert:

```hcl
channel "team-discord" {
  type           = "discord"
  label          = "Team Discord"
  timeout        = "10s"
  base_url       = "https://discord.com/api/v10"
  bot_token_file = "/run/secrets/discord/bot-token"
}
```

The distributed file still gives one warning: W2. It needs the schema step 6 (26.3b), so a start with a database at an older schema runs the schema work first (14.12). The unit test of 13.21 gives each file that the output names, the four files of these blocks too. The generated reference takes the reference values of the types `telegram`, `portal` and `webhook` from this file.

The reference files hold no block of the types `discord` and `email`, so `print-reference` writes none. They hold no block `alerting.postgres` and no key `alerting.state_path` either (29.4a). Their reference values appear in the generated reference only. A `discord` block has the keys `type`, `label`, `timeout` and `webhook_url_file`. An `email` block has the keys of its type in the order of 29.5, with the reference values of 29.5, and gives no warning.

A file with `storage.read_only = true` runs the alerts of its store and writes none. It is not a reference file, and `print-reference` does not write it. The test AL-K14 checks the file below with its secret files. With `storage.read_only = true`, the file has no `server.history`, no `server.query_inspect` and no `history_keep` (13.10).

A read-only volume needs a place for the state (C46). The first file keeps the state in a PostgreSQL database with the block `alerting.postgres`. The block `alerting` holds the same keys as the distributed file above, and the block `alerting.postgres` has the connection keys of 29.4a.

```hcl
storage {
  read_only = true

  volume {
    path            = "/var/lib/hune/dashboards"
    rescan_interval = "5s"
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

  postgres {
    host                = "hune-alerting-rw"
    port                = 5432
    database            = "hune_alerting"
    user_file           = "/run/secrets/alerting-pg/username"
    password_file       = "/run/secrets/alerting-pg/password"
    tls_mode            = "verify-full"
    max_connections     = 4
    connect_timeout     = "5s"
    statement_timeout   = "10s"
    schema_lock_timeout = "60s"
    ca_file             = "/run/secrets/alerting-pg-ca/ca.crt"

    owner {
      host              = "hune-alerting-rw"
      port              = 5432
      user_file         = "/run/secrets/alerting-pg-owner/username"
      password_file     = "/run/secrets/alerting-pg-owner/password"
      statement_timeout = "120s"
    }
  }
}

channel "portal-oncall" {
  type         = "portal"
  label        = "Portal on-call"
  timeout      = "10s"
  base_url     = "https://portal.example.org"
  api_key_file = "/run/secrets/portal-oncall/api-key"
  group        = "oncall"
}
```

The second file keeps the state of a read-only volume in a SQLite file outside the volume. The file `alerting` has the same keys as above, with the key `state_path` in place of the block `alerting.postgres`. The directory `/var/lib/hune/state` MUST exist (C48).

```hcl
storage {
  read_only = true

  volume {
    path            = "/var/lib/hune/dashboards"
    rescan_interval = "5s"
  }
}

alerting {
  enabled    = true
  state_path = "/var/lib/hune/state/state.sqlite3"
  # the other keys of the block alerting, as above
}
```

An editable volume needs no key for the state. Hune keeps it in `<storage.volume.path>/.hune/state.sqlite3` (26.1b), and `print-config` shows this path with the source `default`.

```hcl
storage {
  read_only = false

  volume {
    path            = "/var/lib/hune/dashboards"
    rescan_interval = "5s"
    history_keep    = 100
  }
}

alerting {
  enabled = true
  # the other keys of the block alerting, as above
}
```

A file with `storage.postgres` has no key for the state: the state is in the database of the store (26.1a). The key `read_only` makes the store editable or read-only, with the same blocks.

A portal in the same Kubernetes cluster can listen in plain HTTP, with no TLS of its own. The channel can then reach the service of the portal directly, with the scheme `http` in `base_url` (28.2 rule 11). When each channel of the file has an `http` URL, the file has no key `alerting.ca_file` (C40). The host is not a loopback address, so the start gives W20.

```hcl
channel "portal-oncall" {
  type         = "portal"
  label        = "Portal on-call"
  timeout      = "10s"
  base_url     = "http://portal.example.svc.cluster.local:4181"
  api_key_file = "/run/secrets/portal-oncall/api-key"
  group        = "oncall"
}
```

### 29.12 Subcommands

The alert module adds no subcommand. `check-files` (13.19a) checks the alert files of the volume with the dashboards. The table of 13.18 gets these rules:

- `serve`, `check-config` and `print-config` do each check of section 29.
- `check-files` reads no `_env` value, no `_file` value and no CA file. It reads the alert files of the volume when `alerting.enabled = true`, and it runs their class S checks (22.5). It runs no class C check, except K3 of the member `instant` (13.19a item 5). It checks the files of `storage.postgres.seed_path` when the file has this key and no volume (13.19a).
- `health` reads no `_env` and no `_file` value. The values of these forms in the `channel` blocks show as `<not read>`.
- The store commands (`copy-store`, `export`, `import`, `restore`) and `import-grafana` read no `_env` and no `_file` value of a `channel` block. These values show as `<not read>`. They do not read the file of `alerting.ca_file`.
- Each of these commands does the key table checks and the contradictions of 29.8, because each one uses the values of the file only. They skip only the checks of 29.7 that need a value of E or F, or the content of a file.
- Only `serve` opens the state database: the SQLite file or the database of `alerting.postgres` (26.1a rule 15). `health`, `check-files`, the store commands and `import-grafana` read no `_env` and no `_file` value of the block: these values show as `<not read>`. They do not read the CA file of the block. They never open or lock the SQLite file.

`check-config`, `print-config` and `check-files` never contact a channel or the state database. A change of a key of the block `alerting` or of a `channel` block needs a restart (13.26).

## 30. The API of alerting

Section 30 gives the routes of the alert module. It follows section 6. A paragraph of section 6 that this section does not change holds for these routes too. 27.8 gives the access questions of each route, and section 30a gives the pages that call the routes.

### 30.1 General rules

1. Each path of this section starts at the root of Hune (6.1). The routes exist only when `alerting.enabled` is `true`. With `false`, each method on each path of 30.3 answers `404 alerting_disabled` at step 3 of 6.28, before the token check (30.19, 30.20). The page route `/alerts` is not a route of 30.3: it serves the shell in both cases (30a.2).
2. A body is JSON with the rules of 6.2. The member `document` of a create, a save, a validate and a dry run is an alert document (section 22). The member `query` of a run query is one query of such a document (30.12a). Hune checks it from its own bytes in the body, in the order of 22.4. Its faults give `422 invalid_document`, with pointers relative to the document (6.8).
3. Member names use `snake_case`. A time of an event is RFC 3339 text in UTC with milliseconds (6.2). A time range and a point of a chart use integers of epoch milliseconds (7.3). A duration in an answer is an integer of milliseconds, and its name ends in `_ms`.
4. A route accepts only the query parameters that its paragraph names, each one time at most (6.2). Each `GET` route also answers `HEAD`.
5. A computed number is a JSON number when it is finite. NaN and the infinities are the texts `"nan"`, `"inf"` and `"-inf"`, as the kind `number` of 7.16. An absent value is `null`.
6. The state of the alert module is in the tables of 26.3, in the state database (26.1a, 26.1b). A route that reads or writes the state gives `503 alerting_unavailable` when the state database cannot answer (26.15). The list of alerts and the read of one alert do not fail for this reason: their member `status` is `null` (30.4).
7. No route of this section sends a query to a source, except the dry run (30.12) and the run query (30.12a). A visit of the alerts page reads stored values only (24.9).
8. Each list, text and wait of this section has a bound. 30.21 gives the bounds that are not keys.

### 30.2 Headers, ETag and idempotency

The etag of an alert is the SHA-256 of its canonical bytes (22.7), as 64 lower-case hexadecimal characters. The rules of 6.5 hold: one strong tag, in double quotes in the headers and with no quotes in a body.

| Route | `If-Match` | `Idempotency-Key` | `ETag` in the answer |
|---|---|---|---|
| `POST /api/alerts` | no | necessary | yes |
| `GET /api/alerts/{uid}` | no | no | yes |
| `PUT /api/alerts/{uid}` | necessary | necessary | yes |
| `DELETE /api/alerts/{uid}` | necessary | necessary | no |
| `POST /api/alerts/{uid}/restore`, `/move` and `/control` | necessary | necessary | yes |
| Each other route of 30.3: validate, dry run, run query, silences, channels, values, runs, incidents, history | no | no | no |

- An absent necessary header gives `428 precondition_required` (6.8).
- No route of this section reads `If-None-Match` and no route answers `304`. The read of an alert holds its state, and the state changes with no change of the etag.
- A move keeps the bytes, so it keeps the etag (6.5). A control changes the member `enabled`, so it gives a new etag.
- The rules of 6.6 hold for the writes of a document. The effect of a create, a save and a restore is the canonical etag. The effect of a move is the target folder, and the effect of a control is the value of `enabled`. A repeated delete follows the exception of 6.6.
- A silence create and a channel test keep no `save_id`. A repeated silence create makes a second silence with the same scope and window, up to the bounds of 30.16. Its effect is the effect of the first. A repeated test sends a second message, with the wait of 30.17.

### 30.3 The route table

The rows have the form of 6.9. `A(uid)`, `F(f)`, `S(s)` and `C(c)` are the nodes of 27.3. The column Access gives the use and the others in short; 27.8 gives the exact questions.

| Method | Path | Purpose | Access (27.8) | Success |
|---|---|---|---|---|
| `GET` | `/api/alerts` | List the alerts with their state | display questions of 27.14 | 200 |
| `POST` | `/api/alerts` | Create an alert | use `alert.write` on `F(f)`; others `source.query` on each source and `channel.notify` on each channel of the document | 201 |
| `GET` | `/api/alerts/{uid}` | Read an alert and its state | use `alert.read` on `A(uid)` | 200 |
| `PUT` | `/api/alerts/{uid}` | Save a new version | use `alert.write` on `A(uid)`; others as a create | 200 |
| `DELETE` | `/api/alerts/{uid}` | Delete (deletion version) | use `alert.write` on `A(uid)` | 200 |
| `GET` | `/api/alerts/{uid}/history` | List the versions | use `alert.read` on `A(uid)` | 200 |
| `GET` | `/api/alerts/{uid}/history/{n}` | Read one version | use `alert.read` on `A(uid)` | 200 |
| `POST` | `/api/alerts/{uid}/restore` | Restore a version as a new version | use `alert.write` on `A(uid)`; others `alert.read` on `A(uid)`, and as a create for the restored document | 200 |
| `POST` | `/api/alerts/{uid}/move` | Move to another folder | use `alert.write` on `F(f2)`; others `alert.write` on `A(uid)` | 200 |
| `POST` | `/api/alerts/{uid}/control` | Enable or disable | use `alert.control` on `A(uid)` | 200 |
| `POST` | `/api/alerts/validate` | Check a draft | use `alert.write` on `A(uid)` or `F(f)` | 200 |
| `POST` | `/api/alerts/dry-run` | Run a draft once | use `alert.write` on `A(uid)` or `F(f)`; others `source.query` on each source of the draft | 200 |
| `POST` | `/api/alerts/run-query` | Run the query of a draft and give the raw result | use `alert.write` on `A(uid)` or `F(f)`; others `source.query` on the source of the query | 200 |
| `GET` | `/api/alerts/{uid}/values` | Read the stored values and the state spans | use `alert.read` on `A(uid)` | 200 |
| `GET` | `/api/alerts/{uid}/runs` | Read the run log | use `alert.read` on `A(uid)` | 200 |
| `GET` | `/api/alert-values` | Read the merged chart of the alerts of one folder | display questions of 27.14 | 200 |
| `GET` | `/api/incidents` | List the incidents | display questions of 27.14 | 200 |
| `GET` | `/api/incidents/{id}` | Read one incident and its messages | use `alert.read` on `A(u)`, u the alert of the incident; display questions of 27.11 | 200 |
| `GET` | `/api/silences` | List the silences | display questions of 27.14 | 200 |
| `POST` | `/api/silences` | Create a silence | use `alert.control` on `A(uid)` or `F(f)` | 201 |
| `DELETE` | `/api/silences/{id}` | Cancel a silence | use `alert.control` on the node of its scope | 200 |
| `GET` | `/api/channels` | List the channels | display questions of 27.14 | 200 |
| `GET` | `/api/channels/{name}/sends` | List the last sends of a channel | use `channel.notify` on `C(name)`; display questions of 27.12 | 200 |
| `POST` | `/api/channels/{name}/test` | Send a test message | use `channel.notify` on `C(name)` | 200 |
| `GET` | `/api/channels/{name}/targets` | List the places where a bot can send: Discord channels, or Telegram chats | use `alert.channel.write` on `C(name)` | 200 |
| `GET` | `/api/channels/{name}/targets/find` | Find one Telegram chat by `@name` or id | use `alert.channel.write` on `C(name)` | 200 |

- The words `validate`, `dry-run` and `run-query` match the uid grammar of 4.3. The router matches `POST /api/alerts/validate`, `POST /api/alerts/dry-run` and `POST /api/alerts/run-query` before the paths with `{uid}`. No route takes `POST /api/alerts/{uid}`, so these three paths hide no route of a uid.
- The create route refuses the uids `validate`, `dry-run` and `run-query` with `422 invalid_document`, the pointer `/uid` and the code `not_permitted`. Thus no alert that Hune creates has a path that a route word takes. A volume file with such a uid stays readable, because no route of a uid takes `POST` on its bare path. This includes a file with the uid `run-query` that an earlier version accepted.
- The write routes are the `POST`, `PUT` and `DELETE` routes of 30.3, the validate, the dry run and the run query included. They use no kept PDP answer (11.27).
- The check of a read-only store (6.28, step 6) applies to each write route. The exceptions are the silences, the test and the two routes of the targets. A silence, a test and a read of the targets write no document (27.18). The page route of the alerts is in 30a.2.

### 30.4 List of alerts

`GET /api/alerts` lists the alerts of the store with their state. The parameters are:

| Parameter | Rule |
|---|---|
| `folder` | Optional. A folder id (4.3). The list holds the alerts of this folder. An unknown folder gives an empty list and no question (11.21). |
| `state` | Optional. 1 to 4 distinct values of `ok`, `firing`, `error` and `disabled`, joined by `,`. The list holds the alerts whose `status.state` is one of them. |
| `channel` | Optional. A channel name (29.3). The list holds the alerts whose `notify` names this channel in a step. An unknown name gives an empty list. |
| `q` | Optional, 1 to 100 bytes (30.21). The list holds the alerts whose title or uid holds this text. The comparison folds ASCII letters to lower case (6.12). |
| `limit`, `after` | The pagination of 30.13. |

The filters apply before the pagination and before the display filter, as `tag` does in 6.12. The filter `state` reads the state tables, so it gives `503 alerting_unavailable` when the state database cannot answer.

```json
{ "alerting": { "running": true, "reason": null, "since": null },
  "folders": [ { "id": "infra", "title": "Infrastructure", "access": { "write": true, "silence": true, "rename": true }, "read_only": false } ],
  "items": [
    { "uid": "disk-free", "folder": "infra", "title": "Disk free under 15%", "enabled": true, "unit": "percent", "every": "5m", "fire_after": null,
      "keep_firing_for": "30m", "if_no_data": "error", "if_error": "error", "unknown_channels": [], "version": 6, "updated_at": "2026-11-30T08:12:40.000Z",
      "steps": [ { "severity": "warning", "is": "below", "values": [15] }, { "severity": "critical", "is": "below", "values": [10] } ],
      "notify": [ { "after": "0m", "channels": ["ops-telegram"] }, { "after": "10m", "channels": ["portal-oncall"] } ],
      "etag": "1b4f0e9870cf6b5e3a5b8c2d6e7f8a9b0c1d2e3f4a5b6c7d8e9f0a1b2c3d4e5f", "updated_by": "user:bob", "state": "valid",
      "access": { "write": true, "control": true, "silence": true, "history": true }, "read_only": false,
      "status": { "state": "firing", "level": "critical", "since": "2026-12-01T11:50:00.000Z", "reason": null, "scheduled": true,
        "series_total": 8, "series_in_breach": 2, "worst": { "key": "host=ch-5", "value": 9.8, "level": "critical" },
        "series": [ { "key": "host=ch-5", "value": 9.8, "level": "critical" }, { "key": "host=ch-3", "value": 11.2, "level": "warning" } ],
        "fire_in_ms": null, "clear_in_ms": null, "next_run_at": "2026-12-01T12:05:00.000Z",
        "last_run": { "at": "2026-12-01T12:00:00.000Z", "class": "decided", "code": null, "ref": null, "duration_ms": 48, "failing_since": null },
        "incidents": [ { "id": "01a23170-b640-7b0a-9a53-7d1a2f9a8e11", "kind": "firing", "level": "critical",
          "opened_at": "2026-12-01T11:50:00.000Z", "reason": null, "members_open": 2,
          "members": [ { "key": "host=ch-5", "value": 9.8, "level": "critical" }, { "key": "host=ch-3", "value": 11.2, "level": "warning" } ],
          "escalation": { "steps": [ { "step": 1, "due_at": "2026-12-01T11:50:30.000Z", "state": "sent", "channels": [ { "name": "ops-telegram", "to": null, "label": null, "notified": true } ] },
                                     { "step": 2, "due_at": "2026-12-01T12:00:30.000Z", "state": "later", "channels": [ { "name": "portal-oncall", "to": null, "label": null, "notified": false } ] } ],
            "next_step": 2, "next_due_at": "2026-12-01T12:00:30.000Z", "stopped_by_silence": false } } ], "silenced": [] } } ], "next": null }
```

- `title`, `enabled`, `unit`, `every`, `fire_after`, `keep_firing_for`, `if_no_data`, `if_error` and `notify` are the members of the document (22.2). `steps` is the member `steps` of the condition (23.19). The page draws the cards and their limit lines from them, with no read of each document.
- `unknown_channels` lists the names of `notify` that no `channel` block of `hune.hcl` holds, in the order of `notify` (a class C fault, 22.5). The action document lists each channel (27.5), so this list tells nothing secret.
- `etag`, `version`, `updated_at`, `updated_by`, `state`, `errors`, `read_only` and `stale` follow 6.12. An `invalid` item has the uid as `title` and `null` in the other members of the document. `read_only` is the value of `storage.read_only`. An alert that no Hune write made has `version` 0 and `updated_by` equal to `external` (22.10 rule 12).
- `state` is the state of the stored document (6.12), and `status.state` is the state of the alert. `access` has the four flags of 27.15a: `write`, `control`, `silence` and `history`.
- `status` is the summary of the state. It is `null` when this instance cannot read the state tables. A list never fails for this reason, except with the filter `state`.
- `folders` lists the visible folders of the catalog (27.14), also a folder with no alert, in byte order of the id, at most `MAX_FOLDERS` (5.7). Each has `id`, `title` (6.11), the flags `write`, `silence` and `rename` of 27.15a, and `read_only`. Only the first page has it; a page with `after` has `folders: null`. With the parameter `folder`, `folders` holds that folder only, when it shows. Thus a hidden folder and an unknown folder give the same answer (11.21).
- `rename` is the answer to `dashboard.write` on F(F), the use of the rename of a folder (10.7, 11.21). It is `false` for each folder when `storage.read_only` is `true`.

Each member of `status` reads a column of 26.3 or a rule of 24.10, as the table says. A member has one name for each fact.

| Member of `status` | Rule |
|---|---|
| `state` | `ok`, `firing`, `error` or `disabled`: the state word of 25.16, with the priority `disabled`, `error`, `firing`, `ok`. A stored document that fails a class S check gives `error` (25.16 rule 1). Source: `enabled` of the document and the open incidents (`open_key` of `hune_alert_incidents`). |
| `level` | The level of the open incident that `state` names (25.7): `info`, `warning` or `critical`. `null` for `ok`, `disabled` and an `error` with no open `error` incident. Source: `level` of `hune_alert_incidents`. |
| `since` | The time when `state` took its current value. `firing`, `error`: `opened_at` of the incident. `disabled`: `saved_at` of the newest version `disable` (22.15); `null` when `storage.read_only` is `true`, because the store writes no version (22.11). `ok`: the newer of the newest `closed_at` of an incident of the alert and the `saved_at` of the newest version `enable`. `null` when no row gives the time, and for a class S fault. |
| `reason` | For `error`: `last_reason` of the member row `run` of the open `error` incident (25.3 rule 6), or the text `The stored document is not valid` of 24.12 for a class S fault. Else `null`. |
| `scheduled` | `false` for a disabled alert, and for an alert that the leader does not run (26.11): a class C fault or a folder that is gone (the class `not_run` of the run record), or a class S fault. Else `true`. |
| `series_total`, `series_in_breach` | `items` of the run record, and the sum of `in_breach` and `firing` (24.10): the series of the last decided run, and the series in the state breach or `firing` after the last run. Both are 0 before the first decided run. |
| `worst` | `worst_key`, `worst_value` and `worst_level` of the run record (24.10), as `key`, `value` and `level`. 24.9 rule 8 gives the distance. `null` before the first decided run, and after a decided run with no item. |
| `series` | The rows of `hune_alert_series` of the kind `firing` in the state breach or `firing`, at most `MAX_STATUS_SERIES`: the highest level first, then the key in byte order. Each item has `key`, `value` (`last_value`) and `level`. |
| `fire_in_ms`, `clear_in_ms` | At the time of the answer, and at least 0. `fire_in_ms`: the least time until a series in the state breach (25.2) reaches `fire_after`, from `breach_since` of its row, or `null` when no series is in that state. `clear_in_ms`: when the `firing` incident is open and each member is in the state `clearing`, the greatest time until a member reaches `keep_firing_for`, from `clear_since` of its row; else `null`. |
| `last_run` | The last run, from the run record (24.10): `at` (`last_run_at`), `class`, `code`, `ref`, `duration_ms` and `failing_since`. `failing_since` is the start of the first failed run after the last decided run, or `null` after a decided run. `last_run` is `null` when the alert has no run record. |
| `next_run_at` | `next_run_at` of the run record: the due time of the next run (26.11). It can be in the past when no instance leads. `null` when `scheduled` is `false`. |
| `incidents` | The open incidents of the alert, 0 to 2, `firing` first: `id`, `kind`, `level` (25.7), `opened_at`, `reason` (`last_reason` of the member row `run` of an `error` incident, else `null`), `members_open`, `members` and `escalation`. The band of open incidents and the form of a silence read them (30a.4, 30a.17). |
| `incidents[].members_open`, `incidents[].members` | `members_open` counts the members of the incident that did not leave (25.6). `members` holds at most `MAX_STATUS_SERIES` of them: the highest level first, then the key in byte order. Each has `key`, `value` (`last_value`, `null` for `run`) and `level`. |
| `incidents[].escalation` | The escalation of the incident (table below). Source: the pairs and the outbox rows of the incident. |
| `silenced` | The silences that cover the alert now (25.13), at most 2 × `MAX_ACTIVE_SILENCES`: `id`, `folder` (`null` for a silence of the uid), `series` and `end_ms`, in the order of `end_ms`, then `id`. |

| Member of `escalation` | Rule |
|---|---|
| `steps` | One item for each step of `notify`, in order: `step` (from 1), `due_at`, `state` and `channels`. `due_at` is the due time of the `opened` rows of the step (25.10). A step with no `opened` row has `opened_at` plus its `after` plus `alerting.group_window`. The `after` is 0 when the stored document is not valid. |
| `steps[].state` | `later`: `due_at` is after the time of the answer. `skipped`: else, when each row of the step is `suppressed` with the reason `silenced` (25.13). `sent`: else. The page says "sent" from `due_at`. |
| `steps[].channels` | One item for each item of the step: `name`, `to`, `label` and `notified`. `to` and `label` are `null` for a text item, and they are the destination of an object item (22.2). `notified` is `true` when the step is not `later` and the row of the pair is not `suppressed`. It does not tell the result of a send, which needs `channel.notify` (27.11). |
| `next_step`, `next_due_at` | The first step in the state `later`, and its `due_at`. Both are `null` when no step is `later`. |
| `stopped_by_silence` | `true` when the silences that exist now with no cancel will cover the incident at `next_due_at` (25.13): a `uid` or `folder` silence, or, for a `firing` incident, series silences that cover each member that did not leave. The next step is then `skipped`, unless a cancel or a change of the members comes first. `false` when `next_due_at` is `null`. |

| Member of `alerting` | Rule |
|---|---|
| `running` | `true` when this instance reads the state tables and a leader runs. With PostgreSQL, a session holds the lock `LEADER_LOCK_KEY` (26.10), and Hune reads the lock in the view `pg_locks`, one time for each request. With SQLite, the process is always the leader (26.1b rule 17). |
| `reason` | `null` when `running` is `true`. Else `state_unavailable` (this instance cannot read the state tables) or `no_leader` (no session holds the lock; never with SQLite). |
| `since` | For `state_unavailable`: the time of the first failed read of this instance in its current row of failed reads. For `no_leader`: the start of the newest row of the run log (24.10). `null` when Hune does not know it, and when `running` is `true`. |

The order of the items is the folder id, then the title, then the uid (6.24). Errors: `400 bad_request`, `401 unauthenticated`, `404 alerting_disabled`, `503 pdp_unavailable`, `503 alerting_unavailable` (filter `state`).

### 30.5 Create an alert

`POST /api/alerts` creates an alert. The headers `Content-Type` and `Idempotency-Key` are necessary. The example cuts the document:

```json
{ "folder": "infra", "message": "First version", "document": { "format_version": 1, "uid": "disk-free" } }
```

| Member of the body | Rule |
|---|---|
| `folder` | Necessary. A folder of the store that exists. `null` gives `400 bad_request` with the pointer `/folder`, because an alert needs a folder (22.17). With `storage.read_only = true`, the answer is `403 read_only_store` (27.18). |
| `message` | Optional. 0 to 500 Unicode characters (`MAX_MESSAGE_CHARS`), with no control character (6.13). |
| `document` | Necessary. An alert document (section 22). Its member `uid` is the uid of the new alert. |

The body has no member `save_id`, because the header `Idempotency-Key` carries it (6.6). A uid that the store holds, also the uid of a deleted alert, gives `409 already_exists` (27.13). Alert uids and dashboard uids are two name spaces (22.9), so a dashboard with the same uid is no conflict. The answer is `201`, with `ETag` and `Location: alerts/<uid>` (6.4):

```json
{ "uid": "disk-free", "folder": "infra", "etag": "c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00",
  "version": 1, "saved_at": "2026-11-30T08:02:11.000Z", "saved_by": "user:bob", "noop": false, "warnings": [] }
```

`warnings` lists the warnings of 7.18 on the queries (23.7), as `{pointer, message}`, with the cap `MAX_WARNINGS` of 6.13. A warning never stops a write. An alert with `enabled` equal to `true` runs from the next tick of the scheduler (26.11).

Errors: `400 bad_request`, `401 unauthenticated`, `403 forbidden`, `403 read_only_store`, `403 cross_site_request`, `404 not_found` (folder), `404 alerting_disabled`, `409 already_exists`, `413 payload_too_large`, `415 unsupported_media_type`, `422 invalid_document`, `422 idempotency_key_reused`, `428 precondition_required`, `503 pdp_unavailable`, `503 server_busy`, `503 storage_unavailable`, `507 storage_full`.

### 30.6 Read an alert

`GET /api/alerts/{uid}` gives the current document, its metadata and its state, with the header `ETag`:

```json
{ "uid": "disk-free", "folder": "infra", "etag": "1b4f0e9870cf6b5e3a5b8c2d6e7f8a9b0c1d2e3f4a5b6c7d8e9f0a1b2c3d4e5f", "version": 6,
  "updated_at": "2026-11-30T08:12:40.000Z", "updated_by": "user:bob", "access": { "write": true, "control": true, "silence": true, "history": true },
  "read_only": false, "document": { "format_version": 1, "uid": "disk-free" }, "status": { "state": "firing" } }
```

- The example cuts the document and the status. `access`, `read_only` and `stale` are the members of 30.4. `status` is the object of 30.4, or `null` when this instance cannot read the state tables.
- `document` is the document as a JSON value, in the canonical member order. The bytes of this answer are not the canonical bytes (6.14). The validate route gives the canonical text (30.11).
- A stored document of an older alert format comes in the current format, with the stored etag (22.8). A stored document that no reader can read gives `422 stored_document_invalid` (6.8).

Errors: `400 bad_request`, `401 unauthenticated`, `403 forbidden`, `404 not_found`, `404 alerting_disabled`, `422 stored_document_invalid`, `503 pdp_unavailable`, `503 storage_unavailable`.

### 30.7 Save, delete, restore and move

`PUT /api/alerts/{uid}` saves a new version. The headers `Content-Type`, `If-Match` and `Idempotency-Key` are necessary. The body is `{"message": "...", "document": {...}}`, with the rules of 30.5. The member `uid` of the document MUST equal `{uid}`, else the code is `uid_mismatch`. A save does not change the folder: the move route does.

Hune does these steps in this order (6.15, 6.28):

1. It does the checks of 6.28, steps 1 to 7.
2. It asks the questions of 27.8 after the pre-pass of 27.9. The others come first.
3. It runs the class S checks of 22.4 in `spawn_blocking`, with a permit of `MAX_INFLIGHT_VALIDATIONS` (6.27). It lists each error, up to `MAX_ERRORS`. A fault gives `422 invalid_document`.
4. It checks the questions (22.4 rule 5, 27.9). Each source and each channel of the valid document that the configuration declares MUST be in them. A gap gives `500 internal_error`, and Hune writes nothing.
5. It runs the class C checks of 22.5 in the same call. A fault gives `422 invalid_document`.
6. Under the lock of the uid, or in one transaction (5.5), it finds the `save_id` (6.6).
7. It compares `If-Match` with the current etag, and the folder of the decision with the current folder. A difference gives `409 conflict`.
8. When the new canonical bytes equal the current bytes, it writes nothing. It answers `200` with `noop: true`.
9. Else it writes a version of the kind `save` and answers `200`, with the form of the answer of 30.5. 25.14 gives the effect of the edit on the series and the incidents.

`DELETE /api/alerts/{uid}` needs `If-Match` and `Idempotency-Key`, and has no body. Hune writes a version of the kind `delete` (22.15), and 25.14 gives the effect on the open incidents. The answer is `200` with `{"uid": "disk-free", "version": 7, "deleted": true, "saved_at": "...", "saved_by": "user:bob"}`. After a delete, the routes of the uid answer as for an unknown uid (27.13). A repeated delete is the exception of 6.6.

`POST /api/alerts/{uid}/restore` has the body `{"version": 3, "message": "..."}`. These rules apply:

- The checks of 30.8 come first. Then the restore asks the use alone, reads the version, and runs steps 3 to 5 of the save on it. Then it asks the others and the use (27.8, 6.18).
- A deletion version, or a version that fails the class S checks, gives `422 not_restorable`. A version that fails only a class C check gives `422 invalid_document`.
- The new version has the kind `restore`, and the folder does not change. When the restored bytes equal the current bytes, Hune writes nothing and answers `noop: true`. The answer has the form of the answer of 30.5.

`POST /api/alerts/{uid}/move` has the body `{"folder": "infra", "message": ""}`. The member `folder` is necessary and names a folder of the store. `null` gives `400 bad_request`, because an alert needs a folder (22.17). The store writes a version of the kind `move`, and the bytes and the etag do not change. A move to the current folder writes nothing and answers `noop: true`. 25.14 gives the effect of a move on the silences of a folder.

- The answer is `200` with `{"uid", "folder", "etag", "version", "saved_at", "saved_by", "noop"}`. An unknown target folder follows 27.13.

Errors of these four routes: `400 bad_request`, `401 unauthenticated`, `403 forbidden`, `403 history_disabled` (restore), `403 read_only_store`, `403 cross_site_request`, `404 not_found`, `404 alerting_disabled`, `409 conflict`, `413 payload_too_large`, `415 unsupported_media_type`, `422 invalid_document`, `422 not_restorable` (restore), `422 idempotency_key_reused`, `428 precondition_required`, `500 internal_error`, `503 pdp_unavailable`, `503 server_busy`, `503 storage_unavailable`, `507 storage_full`.

### 30.8 History

`GET /api/alerts/{uid}/history` lists the versions, the newest first, with the pagination of 30.13.

```json
{ "items": [ { "version": 6, "kind": "disable", "etag": "9d2c1a77f0e5b4c3a2918f6e5d4c3b2a1908f7e6d5c4b3a2918f7e6d5c4b3a29",
  "saved_at": "2026-11-30T08:12:40.000Z", "saved_by": "user:carol", "message": "Disk change", "folder": "infra", "size": 1874 } ], "next": "djY" }
```

- `kind` is one of the seven kinds of 22.15: `create`, `save`, `restore`, `move`, `delete`, `enable` and `disable`. Each enable and each disable is a version with its author.
- `size` is the size of the canonical bytes. `etag` and `size` are `null` for a deletion version. `message` is the text of the write, or the empty text.

`GET /api/alerts/{uid}/history/{n}` gives one version, with the member `document`. `{n}` is a whole number from 1. A deletion version has `document: null`. A version that no reader can read gives `422 stored_document_invalid`.

The order of the checks is the order of 6.17 without its steps 4 and 5. First, `server.history` equal to `false` gives `403 history_disabled` with no question. A read-only store has `server.history` equal to `false` (13.10), so it gives this answer too (27.18). Then Hune asks the use `alert.read` (27.13). An alert has no history action and no `download` parameter (27.5). The routes read the store and not the catalog (5.5).

Errors of both routes: `400 bad_request`, `401 unauthenticated`, `403 forbidden`, `403 history_disabled`, `404 not_found`, `404 alerting_disabled`, `422 stored_document_invalid`, `503 pdp_unavailable`, `503 storage_unavailable`.

### 30.9 Control

`POST /api/alerts/{uid}/control` changes the member `enabled` and nothing else (22.18). The headers `Content-Type`, `If-Match` and `Idempotency-Key` are necessary. The body is closed: `{"enabled": false, "message": "Disk change on ch-5"}`. `enabled` is a necessary boolean, and `message` is optional (30.5). These rules apply:

- The route reads the current version from the store, not from the catalog, and changes the value of `enabled` only (22.18 rule 1). It writes a version of the kind `enable` or `disable`, with the subject of the request. The answer gives the new etag.
- A value equal to the current value writes nothing and answers `200` with `noop: true`. An `If-Match` that is not the etag of the version read gives `409 conflict`, also for an equal value (22.18 rule 4).
- The route asks `alert.control` only (27.10). It asks no `source.query` and no `channel.notify`.
- An enable runs the class S and class C checks of 22.4 on the result, with no access question. A fault gives `422 invalid_document`. The configuration can change between two starts, so an enable checks it again.
- A disable runs the class S checks on the result as a self-check, and a fault gives `500 internal_error`. A disable runs no class C check, so it works after a change of the configuration.
- 25.14 gives the effect of a disable and of an enable on the incidents. With `storage.read_only = true`, the answer is `403 read_only_store` (27.18).
- The answer is `200` with `{"uid", "enabled", "etag", "version", "saved_at", "saved_by", "noop"}`.

Errors: `400 bad_request`, `401 unauthenticated`, `403 forbidden`, `403 read_only_store`, `403 cross_site_request`, `404 not_found`, `404 alerting_disabled`, `409 conflict`, `413 payload_too_large`, `415 unsupported_media_type`, `422 invalid_document` (enable), `422 stored_document_invalid`, `422 idempotency_key_reused`, `428 precondition_required`, `500 internal_error`, `503 pdp_unavailable`, `503 storage_unavailable`, `507 storage_full`.

### 30.10 The body of validate and dry run

Both routes have the same closed body:

| Member | Rule |
|---|---|
| `uid` | The uid of a saved alert under edit. An unknown uid follows 27.13. |
| `folder` | The folder of a new alert that is not saved. An unknown folder follows 27.13. |
| `document` | Necessary. The draft alert document (section 22). |

- The body holds exactly one of `uid` and `folder`. Two or none give `400 bad_request`.
- With `uid`, the member `uid` of the document MUST equal it, else the code is `uid_mismatch` (22.4).
- With `storage.read_only = true`, a draft of an alert or of a folder gives `403 read_only_store`, as for a preview (6.22).
- The body limit is `server.max_request_bytes`, and the body takes a place of `MAX_INFLIGHT_DOC_BODIES` (6.27).
- Hune checks the draft after the access questions, in `spawn_blocking` (6.27, 11.20).
- The run query route has a body of its own, with the member `query` in place of `document` (30.12a).

The body limit holds any valid draft when `MAX_ALERT_BYTES` plus 65,536 is at most the lowest value of `server.max_request_bytes` (13.8). With `MAX_ALERT_BYTES` of 1,048,576 and the lowest key value `DOC_MAX` plus 65,536, the relation holds. A change of `MAX_ALERT_BYTES` MUST keep it.

### 30.11 Validate

`POST /api/alerts/validate` checks a draft. It sends no query, opens no source and writes nothing. It answers `200` when the body is valid, also for a draft with errors, because the builder needs each problem in one answer (30a.13). This differs from `validate_only` (6.15), which gives `422`.

```json
{ "valid": false, "etag": null, "canonical": null, "warnings": [], "errors": [
    { "pointer": "/expressions/1/expression", "code": "bad_format", "message": "an operand is absent after *", "line": null, "column": 6 },
    { "pointer": "/expressions/2/steps/1/values/0", "code": "not_stricter", "message": "steps/1 must be stricter than steps/0: a value under 15; value 20", "line": null, "column": null } ] }
```

- `valid` is `true` when `errors` is empty. Then `etag` and `canonical` give the etag and the canonical text of the draft (22.7), else they are `null`. `warnings` is as in 30.5.
- `errors` holds the errors of 22.6 in the order of 22.4, at most `MAX_ERRORS`, with `too_many_errors` last when the list stops (4.36). The class C errors come only when the draft has no class S error.
- The class C checks read the configuration only: the sources, the channels and `alerting.min_interval` (22.5).
- The route takes a validation permit (6.27). No permit within `VALIDATION_WAIT` gives `503 server_busy`.
- The route asks the use alone (27.12), so the answer can name a source or a channel that the subject cannot use. A save then gives `403 forbidden`.

Errors: `400 bad_request`, `401 unauthenticated`, `403 forbidden`, `403 read_only_store`, `403 cross_site_request`, `404 not_found`, `404 alerting_disabled`, `413 payload_too_large`, `415 unsupported_media_type`, `503 pdp_unavailable`, `503 server_busy`.

### 30.12 Dry run

`POST /api/alerts/dry-run` runs a draft once (24.11). The body is the body of 30.10. These facts apply:

1. It runs the queries and the expressions of the draft with the steps of 24.1. The range of each query starts from the time of the request (24.2).
2. It writes no state and sends no message. It reads no silence and no stored value.
3. It runs on the instance that gets the request, not on the leader. It takes no place of `alerting.max_concurrent_evaluations`. It takes a permit of `MAX_INFLIGHT_DRY_RUNS`, and in the mode `authzen` a permit of its subject (30.21).
4. Its queries pass the admission of 8.8 with the subject of the request, as a preview does (6.22). The ceilings of the answer to `source.query` on `S(s)` apply to the queries on s (11.24). A query above a ceiling stops the dry run with `403 ceiling_exceeded` (27.12).
5. Its deadline is `alerting.max_evaluation_time`, as for a run (24.3). Its budgets are `alerting.max_series` and `alerting.max_cells` (23.23).
6. It needs a draft that passes steps 3 to 5 of the save (30.7). Step 4 checks the sources only, because the dry run asks no `channel.notify` (27.8, 27.9). A fault gives `422 invalid_document`, and no query runs.
7. It asks `source.query` on each source of the draft before the use (27.12). A `false` answer gives `403 forbidden` with the body of 6.7 and `action` equal to `alert.write`, the use of the route (27.19). The answer names no source, and no query runs. The page names the source with `GET /api/sources` (6.22), which lists only the sources with `source.query`.

The answer is `200`. This example runs the alert `disk-free` with one `table` query `A` and the Threshold `B`:

```json
{ "at": "2026-12-01T12:03:00.000Z", "duration_ms": 214, "class": "decided", "code": null, "ref": null, "reason": null, "option": null, "truncated": false,
  "condition": [ { "key": "host=ch-1", "value": 41.2, "verdict": "clear", "level": null }, { "key": "host=ch-5", "value": 9.8, "verdict": "breach", "level": "critical" } ],
  "refs": [
    { "ref": "A", "kind": "query", "type": "numbers", "result": "ok", "code": null, "from_ms": 1796126280000, "to_ms": 1796126580000,
      "frame": { "query_id": "019a6b3c-6f1e-7d2a-9b4c-1e2f3a4b5c6d", "interval_ms": 300000, "rows": 2,
        "columns": [ { "name": "host", "type": "String", "kind": "text" }, { "name": "free_pct", "type": "Float64", "kind": "number" } ],
        "values": [ ["ch-1", "ch-5"], [41.2, 9.8] ], "stats": { "elapsed_ms": 81, "read_rows": 16, "read_bytes": 2048, "result_bytes": 96 } } },
    { "ref": "B", "kind": "threshold", "type": "numbers", "result": "ok", "code": null,
      "items": [ { "labels": { "host": "ch-1" }, "value": 0, "level": null }, { "labels": { "host": "ch-5" }, "value": 1, "level": "critical" } ] } ] }
```

| Member | Rule |
|---|---|
| `at`, `duration_ms` | The start time of the dry run (the time `t` of 24.2), and its wall time. |
| `class`, `code`, `ref` | The class of 24.5, and the code and the ref of the first fault in ref order (24.12). `code` and `ref` are `null` for `decided`. |
| `reason`, `option` | `reason` is the fixed reason text of 24.12 for `error` and `no_data`, else `null`. It never holds a message of a source. `option` names the failure option that a run of this class applies (24.11 rule 8): `{"member": "if_error", "value": "keep_state"}`, or `null` for `decided`. |
| `condition` | One row for each series of the condition, in byte order of the key: `key` (24.6), `value` (the value of the series), `verdict` (`breach` or `clear`) and `level` (`null` for `clear`). `null` when the class is `error` or when the condition did not run, and `[]` for a condition with no item. |
| `refs` | One item for each ref, in ref order (23.2): `ref`, `kind` (`query`, `reduce`, `math`, `resample` or `threshold`), `type` (`series` or `numbers`, 23.21), `result` and `code`. `result` is `ok`; `failed`, with the run code in `code`; or `not_run`, when an input failed or the run stopped before the ref. |
| `refs[]` of a query | `from_ms` and `to_ms` of its range (24.2), and `frame`: the frame of 7.16 without `etag`, as for a preview (6.22). |
| `refs[]` of an expression | `items`. A `numbers` item has `labels` (an object of texts in byte order of the names) and `value`. A `series` item has `labels`, `times` (epoch milliseconds) and `values`, in time order. A Threshold item also has `level`. |
| `refs[].omitted`, `truncated` | `omitted` is `null`, or the reason `answer_size` when Hune left out the data of the ref for the size cap (rules below). Such a ref has no `frame` and no `items`. `truncated` is `true` when one ref at least has `omitted`. |

The size of the answer is at most `MAX_DRY_RUN_BYTES`. These rules keep it within the cap:

1. Hune writes `condition` in full. A row has at most 1,200 bytes: a key of 512 bytes takes 1,026 bytes in JSON when each byte is `"` or `\`. So the rows take at most `alerting.max_series` times 1,200 bytes. The upper bound of `alerting.max_series` in 29.4 MUST keep this size under half of `MAX_DRY_RUN_BYTES`.
2. Hune adds the data of the expressions in ref order, then the frames of the queries in ref order. When the data of a ref would make the answer pass the cap, that ref gets `omitted` = `answer_size`. Each ref after it in this walk gets it too.
3. Hune never cuts a frame or a list of items. A ref has all its data or none, and the condition rows are never left out. The page shows a fixed text for each ref with `omitted` (30a.14).

A fault of a query or of an expression is a ref with `result` equal to `failed`. It is not an HTTP error, so the errors of a query of 6.20 do not apply, except `403 ceiling_exceeded`. Errors: `400 bad_request`, `401 unauthenticated`, `403 forbidden`, `403 ceiling_exceeded`, `403 read_only_store`, `403 cross_site_request`, `404 not_found`, `404 alerting_disabled`, `413 payload_too_large`, `415 unsupported_media_type`, `422 invalid_document`, `503 pdp_unavailable`, `503 server_busy`.

### 30.12a Run query

`POST /api/alerts/run-query` runs the one query of a draft and gives its raw result. The "Run query" button of the editor uses it. The body is closed:

| Member | Rule |
|---|---|
| `uid` | The uid of a saved alert under edit, as in 30.10. |
| `folder` | The folder of a new alert that is not saved, as in 30.10. |
| `query` | Necessary. One query object of 23.3, as in a member of `queries` of the document. |

1. The body holds exactly one of `uid` and `folder`. Two or none give `400 bad_request`. A member that is not in the table gives `400 bad_request`. So a body with `document` or `expressions` is refused.
2. The route runs the query and nothing else. It runs no expression and no condition, applies no failure option, and reads no state, no silence and no stored value.
3. It writes no run record, no run log row, no series state, no incident and no outbox row. It sends no message. It writes the log lines `query.run` and the metrics, as the dry run does (24.11 rule 4). The member `kind` of these lines is `alert_dry_run`.
4. It runs on the instance that gets the request. It needs no leader. It takes no place of `alerting.max_concurrent_evaluations`.
5. The concurrency, the permits and the rate limits are those of the dry run (30.12 rule 3, 30.21). It takes a permit of `MAX_INFLIGHT_DRY_RUNS`, and in the mode `authzen` a permit of its subject. It takes a validation permit for its checks (30.20).
6. The access questions are those of the dry run (27.12). The use is `alert.write` on A(uid) or F(f). The others are `source.query` on the source of the query. A refusal gives `403 forbidden` with `action` equal to `alert.write`, and no query runs. A reader with `alert.read` only gets this `403`.
7. A store with `storage.read_only = true` gives `403 read_only_store` for a draft, as in 30.10 (33.17).
8. The query passes the checks of its own members: the class S checks of 23.3 and the class C checks of 22.5 for one query. The class C checks are K1 to K3 of 23.22: the source, the text in the dialect of the kind of the source, and `instant`. The pointers start with `/query`. The checks do not cover the other queries, the expressions or the condition. A fault gives `422 invalid_document` and no query runs. A source that the configuration does not declare gives `bad_reference` at `/query/source`.
9. The range and the interval of the query come from the time of the request (23.5, 23.6, 24.2). The ceilings of the answer to `source.query` on `S(s)` apply (11.24). A query above an effective limit that a ceiling gave stops the route with `403 ceiling_exceeded` (27.12).
10. The deadline is `alerting.max_evaluation_time` (24.3). A query that passes it gives the run code `evaluation_timeout`.

The answer is `200`, also when the source refuses the query. This example runs the query `A` of a new alert:

```json
{ "ref": "A", "source": "prod", "ran_at": "2026-12-07T09:14:07.000Z", "duration_ms": 118, "result": "ok",
  "code": null, "reason": null, "source_message": null, "from_ms": 1796126047000, "to_ms": 1796126347000,
  "limits": { "max_rows": 100000, "max_duration_ms": 60000 },
  "row_count": 2, "truncated": false,
  "frame": { "query_id": "019a6b3c-6f1e-7d2a-9b4c-1e2f3a4b5c6d", "columns": [ { "name": "host", "type": "String", "kind": "text" }, { "name": "value", "type": "Float64", "kind": "number" } ],
    "values": [ ["ch-1", "ch-5"], [41.2, 9.8] ], "rows": 2, "stats": { "elapsed_ms": 81, "read_rows": 16, "read_bytes": 2048, "result_bytes": 96 } } }
```

| Member | Rule |
|---|---|
| `ref`, `source` | The ref and the source id of the query. |
| `ran_at`, `duration_ms` | The start time of the run (the time `t` of 24.2) and its wall time. |
| `result` | `ok`, or `failed` when the source or Hune refused the query. |
| `code`, `reason` | `null` for `ok`. For `failed`, the run code of 24.12 and its fixed reason text. The reason never holds a text of the source (24.12). |
| `source_message` | `null` for `ok`. For `failed`, the text of the refusal of the source (rule 11), or `null`. |
| `from_ms`, `to_ms` | The range of the query (23.5), or `null` when Hune did not compute it. |
| `limits` | The effective limits of the query: `max_rows` and `max_duration_ms`, after the ceilings. `null` when the query did not reach the source. |
| `row_count` | The count of all the rows of the result, or `null` for `failed`. |
| `truncated` | `true` when `frame` holds fewer rows than `row_count`. |
| `frame` | The frame of 7.16 without `etag`, as in a dry run: the columns with `name` and `type`, and the first rows. `null` for `failed`. |

11. SOURCE TEXT. This route is the one exception to rule 1 of 24.12 (owner decision of 2026-12-07, 33.18). The source can refuse a query with `422 query_error`, `422 query_memory_limit` or `502 source_access_denied`. Then `source_message` holds the first line of the message of the source, as in 6.7, with at most 1,000 bytes. Hune adds no text, and it puts no password, token or connection string of its configuration in it. A message of the source can quote a value of the query (33.18).
12. The reason, the run record and the messages of an alert never hold this text (24.12). The text goes to the client of this route only.
13. THE ROWS. `frame` holds the first `MAX_RUN_QUERY_ROWS` rows (30.21), in the order that the source gave. This bound serves a table of 50 rows and a chart of the page. `row_count` is the true count. Hune also keeps the answer under `MAX_DRY_RUN_BYTES`: a frame that is too large loses its last rows by halves, and `truncated` is then `true`.

A refusal of the source is a `failed` result, not an HTTP error, except `403 ceiling_exceeded`. Errors: `400 bad_request`, `401 unauthenticated`, `403 forbidden`, `403 ceiling_exceeded`, `403 read_only_store`, `403 cross_site_request`, `404 not_found`, `404 alerting_disabled`, `413 payload_too_large`, `415 unsupported_media_type`, `422 invalid_document`, `503 pdp_unavailable`, `503 server_busy`, `503 server_stopping`.

### 30.13 Pagination and list rules

The rules of 6.24 apply to the lists of this section, with these values:

- `GET /api/alerts`, `GET /api/alerts/{uid}/history`, `GET /api/incidents` and `GET /api/silences` have pages. Each other route gives all its items in one answer, within the bounds of 30.21. The sends of a channel have `limit` and no page (30.17).
- `limit` is 1 to 500 for the alerts, 1 to `MAX_HISTORY_PAGE` for the history, and 1 to 100 for the incidents and the silences. When it is absent, the value is 100. Another value gives `400 bad_request`.
- `after` is the value of `next` of the previous answer (6.24). A value that Hune did not make gives `400 bad_request`.
- A page can hold fewer items than `limit`, also zero. The display filter, the bound of 200 questions (27.14) and the bound `MAX_ROWS_EXAMINED` cause this. Only `next: null` marks the end.
- A page of incidents, of silences, or of alerts with the filter `state` examines at most `MAX_ROWS_EXAMINED` rows. At this bound, the page ends with a `next` value, also with no visible item.
- A cursor holds the sort key of the last visible item and the count of the rows that Hune examined and hid after it. A page of incidents or of silences with no visible item gives the sort key of its last examined row and the count 0. Thus the count stays below `MAX_ROWS_EXAMINED`, and a cursor with a count of `MAX_ROWS_EXAMINED` or more gives `400 bad_request`. It never holds a title, a uid, a series key or a note of a row that the subject cannot see.
- The alerts come in the order of 6.24: folder id, title and uid. The history comes by version, the newest first, with the cursor `v<version>` in base64url (6.24). The incidents come by `opened_at`, or by `closed_at` with `order=closed` (30.15), the newest first, then by id. The silences come by `end_ms`, the newest first, then by id.

### 30.14 Stored values and the run log

`GET /api/alerts/{uid}/values` gives the stored values of one alert (24.9) and its state spans, for one chart. The parameters are:

| Parameter | Rule |
|---|---|
| `from_ms`, `to_ms` | Necessary. Integers with `0 <= from_ms < to_ms <= 4294967295999` (7.3). Else `422 invalid_time_range`. |
| `max_points` | Necessary. An integer from 1 to `MAX_CHART_POINTS`. Else `400 bad_request`. |
| `max_series` | Necessary. An integer from 1 to `MAX_VALUE_SERIES`. Else `400 bad_request`. |

Hune makes the answer with these rules:

1. It cuts the range into `max_points` buckets of the width w, with w the quotient of `to_ms` − `from_ms` and `max_points`, rounded up. Bucket i starts at `from_ms` + i × w.
2. For each series and each bucket, it keeps one stored point. This is the point with the highest level (`critical`, `warning`, `info`, then no breach), then the latest of these. The time and the value stay as stored. Thus a long range never hides a breach.
3. It chooses the series of the chart: at most `max_series` series. The first sort key is the highest level of a point in the range. The second is the distance of the newest point (24.9 rule 8), the largest first, and the third is the key. `more` is the count of the other series of the range. The page draws the series of this answer and keeps no list of its own (30a.7).
4. It reads the rows of the range from the newest, at most `MAX_VALUE_ROWS_EXAMINED`. At this bound it stops, sets `truncated` to `true` and gives `read_from_ms`, the time of the oldest row that it read. The buckets before this time have no point.

```json
{ "from_ms": 1796040000000, "to_ms": 1796126400000, "bucket_ms": 86400, "more": 7, "truncated": false, "read_from_ms": null,
  "series": [ { "key": "host=ch-5", "points": [ [1796040060000, 21.9, null], [1796126100000, 9.8, "critical"] ] } ],
  "spans": [ { "kind": "firing", "level": "critical", "from_ms": 1796125800000, "to_ms": null } ], "spans_truncated": false }
```

- A point is `[at_ms, value, level]`. `level` is `null` for a point in no breach. A value is finite, because a run stores finite values only (24.9).
- `spans` gives the state of the alert in the range, for the strip of the chart (30a.8). A span of the kind `firing` or `error` is an incident of the alert, with its `level`. A span `silenced` is a silence that covers the alert in its current folder, until its end or its cancel.
- A span `disabled` goes from the `saved_at` of a version `disable` to the `saved_at` of the next version `enable` (22.15, `hune_alert_versions`). The route reads the versions of these two kinds that the store keeps (22.19), and no other table. A save or a restore that changes `enabled` writes a version `save` or `restore`, which gives no span. With `storage.read_only = true`, an alert with `enabled` = `false` has one span `disabled` that covers the range, because the store has no version (22.11).
- A span `no_run` goes from `from_ms` to `run_at` of the oldest row of the run log of the alert, when this row is after `from_ms`. With no row, it covers the range. The values of a time before the retention (26.9) are absent too.
- A span has `kind` (`firing`, `error`, `silenced`, `disabled` or `no_run`), `from_ms` and `to_ms`, and `to_ms` is `null` while the span lasts. The spans come in the order of `from_ms`, the newest first, at most `MAX_VALUE_SPANS`. `spans_truncated` is `true` when more spans exist.

`GET /api/alerts/{uid}/runs` gives the run log of one alert (24.10) in buckets, for the lane of the runs (30a.8). The parameters are `from_ms`, `to_ms` and `max_points`, with the rules above. Rules 1 and 4 apply.

```json
{ "from_ms": 1796040000000, "to_ms": 1796126400000, "bucket_ms": 86400, "slow_ms": 15000, "truncated": false, "read_from_ms": null,
  "buckets": [ { "start_ms": 1796126313600, "count": 1, "first_ms": 1796126340000, "last_ms": 1796126340000,
                 "max_ms": 48, "median_ms": 48, "failed": 0, "failed_code": null, "slow": 0 } ] }
```

- A bucket with no run is absent. `first_ms` and `last_ms` are the starts of the oldest and the newest run of the bucket. `max_ms` is the longest duration. `median_ms` is the median duration, the lower one of the two middle values for an even count.
- `failed` counts the `error` runs, and `failed_code` is the code of the newest `error` run of the bucket, or `null`. `slow` counts the other runs that lasted more than `slow_ms`, the half of `alerting.max_evaluation_time`.

`GET /api/alert-values` gives the merged chart of one group card (30a.6) in one read. The parameters are `folder` (necessary, a folder id), and `from_ms`, `to_ms` and `max_points` with the rules above. `max_points` is at most `MAX_GROUP_CHART_POINTS`.

```json
{ "folder": "infra", "from_ms": 1796040000000, "to_ms": 1796126400000, "bucket_ms": 86400, "more": 0, "truncated": false, "read_from_ms": null,
  "alerts": [ { "uid": "disk-free", "points": [ [1796126100000, 9.8, "critical"] ], "spans": [ { "kind": "firing", "level": "critical", "from_ms": 1796125800000, "to_ms": null } ], "spans_truncated": false } ] }
```

- `alerts` holds the visible alerts of the folder (27.14) in the order of 30.4, at most `MAX_GROUP_CHART_ALERTS`. `more` counts the others. An unknown folder gives `alerts: []` and no question, as the parameter `folder` of 30.4.
- For each alert and each bucket, `points` holds one stored point of any series of the alert. It is the point with the highest level, then the greatest distance (24.9 rule 8), then the latest. So it is the worst series of the alert in that bucket.
- `spans` follows the rules of the values route, at most `MAX_GROUP_CHART_POINTS` for each alert. Rule 4 applies to the rows of the whole answer.

The three routes take a permit of `MAX_INFLIGHT_CHART_READS`. No free permit gives `503 server_busy`. The values and the runs that the retention removed are absent (26.9). Errors of the three routes: `400 bad_request`, `401 unauthenticated`, `403 forbidden` (not for the folder route), `404 not_found`, `404 alerting_disabled`, `422 invalid_time_range`, `503 pdp_unavailable`, `503 server_busy`, `503 alerting_unavailable`.

### 30.15 Incidents

`GET /api/incidents` lists the incidents. The parameters are:

| Parameter | Rule |
|---|---|
| `uid` | Optional. An alert uid (4.3). The incidents of this alert, also of a deleted alert. |
| `folder` | Optional. The incidents of the alerts that are in this folder now. |
| `kind` | Optional. `firing` or `error`. |
| `open` | Optional. `true` or `false`. |
| `order` | Optional. `opened` (the value when it is absent) or `closed`. `closed` sorts by `closed_at`, the newest first, and needs `open=false`, else `400 bad_request`. |
| `from_ms`, `to_ms` | Optional, both or none. The incidents whose time from `opened_at` to `closed_at`, or to now, overlaps the range (7.3). One of the two alone gives `400 bad_request`. |
| `limit`, `after` | The pagination of 30.13. |

```json
{ "items": [ { "id": "01a23170-b640-7b0a-9a53-7d1a2f9a8e11", "uid": "disk-free", "folder": "infra", "kind": "firing", "level": "critical",
  "open": true, "opened_at": "2026-12-01T11:50:00.000Z", "closed_at": null, "reason": null, "members_total": 2, "members": ["host=ch-3", "host=ch-5"] } ], "next": null }
```

- `level` is the level of 25.7: the current level of an open incident, and the level at the close of a closed incident. `reason` is the fixed reason text of an `error` incident (24.12), and `null` for a `firing` incident.
- `members` holds the keys of at most `MAX_LISTED_MEMBERS` members: the members that did not leave first, then the key in byte order. `members_total` counts each member. The member of an `error` incident has the key `run` (25.3).
- `folder` is the folder of the alert now, or `null` for a deleted alert. The list holds the incidents that the display filter of 27.14 keeps.

`GET /api/incidents/{id}` gives one incident with its members, its transitions, its messages and its next step:

```json
{ "id": "01a23170-b640-7b0a-9a53-7d1a2f9a8e11", "uid": "disk-free", "folder": "infra", "kind": "firing", "level": "critical", "open": true,
  "opened_at": "2026-12-01T11:50:00.000Z", "closed_at": null, "reason": null, "members_total": 2, "transitions_total": 4, "messages_total": 2,
  "members": [ { "key": "host=ch-5", "level": "critical", "value": 9.8, "joined_at": "2026-12-01T11:50:00.000Z", "left_at": null, "leave_reason": null } ],
  "transitions": [ { "at": "2026-12-01T11:55:00.000Z", "kind": "level_rise", "key": null, "level": "critical", "detail": null } ], "messages": [
    { "kind": "opened", "seq": 0, "step": 1, "channel": "ops-telegram", "destination": null, "level": "warning", "state": "done", "reason": null,
    "created_at": "2026-12-01T11:50:00.000Z", "text": "[warning] FIRING Disk free under 15% (disk-free)\n...",
    "delivery": { "result": "sent", "attempts": 1, "first_attempt_at": "2026-12-01T11:50:31.000Z", "last_attempt_at": "2026-12-01T11:50:31.000Z",
      "due_at": null, "class": null, "status": 200, "remote_code": null, "targets": null, "detail": "status 200, 1 attempt" } } ],
  "next_step": { "step": 2, "due_at": "2026-12-01T12:00:30.000Z", "channels": ["portal-oncall"], "stopped_by_silence": false } }
```

| Member | Rule |
|---|---|
| `members` | At most `MAX_INCIDENT_MEMBERS` members. The members that did not leave come first, the highest level first, then the key in byte order. Then come the members that left, the newest `left_at` first. Each has `key` (24.6, or `run`), `level` (25.7), `value` (the last value, `null` for `run`), `joined_at`, `left_at` and `leave_reason` (25.6: `recovered`, `disabled` or `deleted`). |
| `transitions` | The transitions of 25.15 of the kinds `incident_open`, `incident_close`, `join`, `leave`, `level_rise` and `level_fall`: the newest `MAX_INCIDENT_TRANSITIONS`, oldest first. Each has `at`, `kind`, `key`, `level` and `detail`. `level` is the new level for `level_rise` and `level_fall`, and `null` for the other kinds. `detail` is the leave reason for `leave`, and `null` for the other kinds. `transitions_total` counts them. |
| `messages` | The outbox rows of the incident (26.13): the newest `MAX_INCIDENT_MESSAGES` by `created_at`, oldest first, then by channel and `seq`. `messages_total` counts each row. |
| `messages[]` | `kind` (`opened`, `raised`, `repeat` or `recovered`, 25.10), `seq` (25.9), `step` (25.8), `channel`, `destination`, `level` (25.7), `state`, `reason` and `created_at`. `destination` is `null` for a fixed channel, else `{"to", "label"}` of the pair (26.3b). `state` is `pending`, `done`, `suppressed` or `cancelled`: `done` tells that the attempts ended, not their result. `reason` is the `detail` of 26.13 for `suppressed` and `cancelled`, else `null`. |
| `messages[].text` | The frozen text of the row (28.3). `alert.read` covers it (27.11). `null` before the first attempt. |
| `messages[].delivery` | The result of the send (27.11), only for a reader with `channel.notify` on the channel, else `null`. `result` is `sent` or `failed`, or `null` for a row that waits or that Hune did not send. Then `attempts`, `first_attempt_at`, `last_attempt_at`, `due_at` (the next attempt of a waiting row) and the values of 28.9 rules 6 to 8: `class`, `status`, `remote_code`, `targets` and the delivery text `detail`. |
| `next_step` | The first step in the state `later` (30.4), with `step`, `due_at`, `channels` (the channel names, each one time) and `stopped_by_silence`. `null` when no step is `later`, and for a closed incident. |

- The questions of `channel.notify` are display questions, one for each distinct channel of the incident (27.11). A `false` answer hides the delivery of the rows of that channel, and changes no status and no text. A pair is one incident, one channel and one destination (25.9), so the messages of one destination are the messages of its pair. A bot with two destinations has two pairs, and one display question covers both.
- `{id}` is the text form of the incident id of 26.3. A text that does not have this form gives `404 not_found`, with the unknown-id rule of 27.13.

Errors of the two routes: `400 bad_request`, `401 unauthenticated`, `403 forbidden`, `404 not_found`, `404 alerting_disabled`, `503 pdp_unavailable`, `503 alerting_unavailable`.

### 30.16 Silences

A silence stops the messages of an alert, of a folder or of one series for a time (25.13). It is state and not a document. `POST /api/silences` creates a silence. The header `Content-Type` is necessary, and the body is closed:

```json
{ "uid": "disk-free", "series": "host=ch-5", "start_ms": 1796126580000, "end_ms": 1796130180000, "note": "Disk change on ch-5" }
```

| Member | Rule |
|---|---|
| `uid` | The alert of the silence. An unknown uid follows 27.13. A silence writes no document, so it works with `storage.read_only = true` too (27.18). |
| `folder` | The folder of the silence. It covers each alert of the folder at the time of each render (25.13). An unknown folder follows 27.13. |
| `series` | Optional, with `uid` only. One series key (24.6), compared byte for byte. Absent: each series and the member `run`. |
| `start_ms`, `end_ms` | Necessary. Integers with `0 <= start_ms < end_ms <= 4294967295999` (7.3). Else `422 invalid_time_range`. |
| `note` | Necessary. 1 to 500 Unicode characters, with rule 9 of 7.37. Else `400 bad_request`. |

The body holds exactly one of `uid` and `folder`, else `400 bad_request`. A start before the time of the request is valid. The silence acts only on the rows that render after the request, because a silence is not retroactive (25.13). These causes give `422 invalid_silence`, with the member `reason`:

| `reason` | Cause |
|---|---|
| `ended` | `end_ms` is not after the time of the server clock at the request. |
| `too_long` | `end_ms` − `start_ms` is more than `alerting.max_silence`. |
| `series_with_folder` | The body has `series` and `folder`. |
| `bad_series` | `series` breaks the rules of a key of 24.6: more than 512 bytes, or a character that 24.6 rule 4 refuses. |
| `too_many` | The scope already has `MAX_ACTIVE_SILENCES` silences in the state `pending` or `active`, or `MAX_SILENCES_PER_HOUR` silences made in the last hour. |

Hune counts the silences of the scope and inserts the row in one transaction. The transaction starts with `pg_advisory_xact_lock(hashtextextended('alert-silence:' || scope, 0))`, with the scope text `uid:<uid>` or `folder:<folder>`. Thus two creates for one scope run one after the other, and the two bounds of `too_many` are hard bounds. The wait for the lock is one statement, so `storage.postgres.statement_timeout` (13.10) bounds it. The answer is `201`:

```json
{ "id": "01a2317c-9d20-7c6e-8f0a-1b2c3d4e5f60", "uid": "disk-free", "folder": null, "series": "host=ch-5", "start_ms": 1796126580000,
  "end_ms": 1796130180000, "note": "Disk change on ch-5", "state": "active",
  "created_at": "2026-12-01T12:03:00.000Z", "created_by": "user:bob", "cancelled_at": null, "cancelled_by": null }
```

- `state` is `pending` (the start is in the future), `active` or `ended`. `created_by` is `-` in the mode `open`. The id is a UUID version 7 (26.4 rule 2).
- The Silence button of an alert card sends the time of the page as `start_ms`. It sends that time plus `quick_silence_ms` (30.18) as `end_ms`, and the note `Silenced from the card` (30a.17). The button of a group card sends `folder`.

`GET /api/silences` lists the silences, with the parameters `uid`, `folder`, `state`, `limit` and `after` (30.13). `uid` selects the silences that cover the alert: its own silences, and the silences of its folder when the alert shows (27.14). For another uid, `uid` selects its own silences only. `folder` selects the silences of this folder only, and a request with both gives `400 bad_request`. `state` is `pending`, `active` or `ended`. The list holds the silences that the display filter of 27.14 keeps.

`DELETE /api/silences/{id}` cancels a silence. It has no body. The silence ends at the time of the request, and the answer is `200` with `{"id": "...", "state": "ended", "cancelled_at": "...", "cancelled_by": "user:bob"}`. A silence that already ended gives `200` with its state and changes nothing. An unknown id follows 27.13. Hune reads the row by key before the decision, to find its scope (27.13).

The catalog can hold no node for the scope of a silence, for example for a deleted alert. The cancel then gives the answer of an unknown id (27.13).

Errors: `400 bad_request`, `401 unauthenticated`, `403 forbidden`, `403 cross_site_request`, `404 not_found`, `404 alerting_disabled`, `413 payload_too_large`, `415 unsupported_media_type`, `422 invalid_silence`, `422 invalid_time_range`, `503 pdp_unavailable`, `503 alerting_unavailable`.

### 30.17 Channels

`GET /api/channels` lists the channels of `hune.hcl` that the display filter of 27.14 keeps, in byte order of the name. It has no pagination, because `hune.hcl` holds at most 64 channels (29.3).

```json
{ "alerting": { "running": true, "reason": null, "since": null }, "items": [
  { "name": "ops-telegram", "type": "telegram", "label": "Ops on call", "role": "fixed", "locked": true, "writable": false,
    "last_send": { "word": "FIRING", "result": "sent", "ended_at": "2026-12-01T11:50:31.000Z", "detail": "status 200, 1 attempt", "failed_in_a_row": 0 },
    "used_by": [ { "uid": "replication-delay", "title": "Replication delay", "folder": { "id": "infra", "title": "Infrastructure" }, "to": null, "label": null } ],
    "used_by_alerts": 1, "used_by_destinations": 0, "used_by_more": 0 },
  { "name": "chat-discord", "type": "discord", "label": "Discord chat", "role": "bot", "locked": false, "writable": true,
    "last_send": null, "used_by": [], "used_by_alerts": 0, "used_by_destinations": 0, "used_by_more": 0 } ] }
```

An item has `name`, the keys `type` and `label` of the block (28.1), `role`, `locked`, `writable`, `last_send`, `used_by`, `used_by_alerts`, `used_by_destinations` and `used_by_more`.

- `role` is `bot` for a block with no lock and a bot token (28.1 rule 1). It is `fixed` for each other block. `locked` is `true` for a block of the type `telegram` or `discord` that has `chat_id` or `channel_id`, else `false`. The answer never holds the lock itself.
- `writable` is `true` when `role` is `bot` and the display answer for `alert.channel.write` on the channel is `true` (27.14). Else it is `false`. The page shows the picker of a bot only when `writable` is `true`.
- `last_send` is the newest `sent` or `failed` row of the channel (28.9 rule 10), or `null`. It has the `word`, the `result`, the `ended_at` and the delivery text `detail` (28.9) of that row. `failed_in_a_row` counts the newest rows of the channel that ended `failed` with no `sent` row after them, at most `MAX_CHANNEL_SENDS`. `last_send` holds no alert part (27.12).
- `used_by` lists the use of the channel in the stored documents of the alerts. It has one item for each alert and each item of `notify` that names the channel. An item has `uid`, `title`, `folder` with `id` and `title`, `to` and `label`. `to` and `label` are `null` for a text item, and they hold the destination for an object item. It holds only the alerts that the display filter keeps for `alert.read` (27.14), so it never names an alert that the subject cannot read. The order is the folder id, the uid, then `to`, in byte order.

  It holds at most `MAX_USED_BY` items (26.2). A stored alert that is not valid is absent. `used_by_alerts` counts the visible alerts, and `used_by_destinations` counts the visible distinct destinations. `used_by_more` counts the items that the cap left out.
- The answer never holds a secret, a URL, a host, a chat id, a group or an address. It holds no destination: a destination belongs to an alert (22.2), and the page reads it in the alert.

The member `alerting` is the object of 30.4. When this instance cannot read the state tables, the member `reason` of `alerting` is `state_unavailable` and each `last_send` is `null`. The list does not fail for this reason.

`GET /api/channels/{name}/sends` lists the last sends of one channel from the outbox (26.13). The parameter `limit` is necessary: an integer from 1 to `MAX_CHANNEL_SENDS`, else `400 bad_request`. The optional parameter `result` takes the value `failed` only: the answer then holds only the rows in the status `failed`.

```json
{ "channel": "infra-telegram", "items": [ { "ended_at": "2026-12-01T11:32:31.000Z", "status": "failed", "uid": "replication-delay",
  "title": "Replication delay", "word": "ERROR", "destination": { "to": "-1001234567890", "label": "Ops bot › Ops on call" }, "detail": "status 403, 1 attempt: final",
  "text": "[critical] ERROR Replication delay (replication-delay)\nstep: 1 of 2\n..." } ] }
```

- The items are the rows of this channel that ended (`sent`, `failed`, `suppressed` and `cancelled`), at most `limit`. The order is the newest end time first (28.9 rule 10), then the id. A request examines at most `MAX_ROWS_EXAMINED` rows.
- `ended_at` is `finished_at` of the row, and `status` is its status (26.3). `word` is the column `word` of the row (26.3), the word of the first line of its text (25.10). It is `null` for a row that Hune never rendered. `detail` is the delivery text of 28.9 rule 8. `uid` is the uid of the alert of the incident.
- `destination` is `null` for a row of a fixed channel. For a row of a destination, it has `to` and `label`: the values that the pair froze (26.3b). A bot shows the label, and the id stays small in the page.
- `title` and `text` need `alert.read` on the alert, else they are `null` (27.12). `text` is the frozen text of the row (28.3), or `null` for a row that Hune never rendered. Hune asks these display questions for the alerts of the answer.
- The rows that the retention removed are absent (26.9).

`POST /api/channels/{name}/test` sends one test message (28.10). The body has the three forms of 28.10. It has these members and no other. `to` is a text of the form of 22.2 rule 9. `alert` is an object with the members `uid`, `title` and `steps`, and the optional members `unit`, `message` and `series_line`. The body is `{}` for a fixed channel.

```json
{ "to": "311", "alert": { "uid": "orders-backlog", "title": "Orders backlog", "unit": "count", "steps": 2,
  "message": "{{title}}: {{count}} series, worst {{max_key}} at {{max}}", "series_line": "{{key}} is {{value}}" } }
```

The answer is `200` with `{"channel": "ops-telegram", "type": "telegram", "form": "fixed", "sent": true, "at": "...", "elapsed_ms": 412}`. The member `form` is `fixed`, `bot` or `alert` (28.10). The answer never holds `to` or the text.

- The route checks the body first (size, JSON, members, forms). Then it checks the name and the question `channel.notify`. Last, it checks the block against the form of the body (28.10 rule 13). A body that does not fit the block gives `400 bad_request`.
- When the send fails, the answer is `502 channel_failed` (30.19), with the class, the status and the remote code of 28.9. The message never holds the URL, the key or a part of the answer of the remote host. A refused destination is the class `destination_gone`.
- The route takes a permit of `MAX_INFLIGHT_CHANNEL_TESTS` and the one permit of the channel (30.21).
- A test that comes less than `TEST_MIN_SPACING` (26.2) after the last accepted test of this channel on this instance gives `503 server_busy`. Its `Retry-After` is the count of seconds that remain, rounded up.
- A channel name that `hune.hcl` does not hold gives `404 not_found` and no question (27.13).

`GET /api/channels/{name}/targets` lists the places where a bot can send. The query string has no parameter. The channel is a bot (28.1) of the type `discord` or `telegram`. The shape of the answer follows the type. A Discord answer:

```json
{ "kind": "discord", "bot": { "id": "200", "name": "hune-ops" }, "empty": null, "guilds": [ { "id": "100", "name": "Acme Ops", "hidden": 1,
    "channels": [ { "id": "311", "name": "alerts", "type": 0, "label": "Acme Ops › #alerts" } ],
    "categories": [ { "id": "400", "name": "Incidents", "channels": [
      { "id": "313", "name": "announce", "type": 5, "label": "Acme Ops › Incidents › #announce" },
      { "id": "312", "name": "private", "type": 0, "label": "Acme Ops › Incidents › #private" } ] } ] } ] }
```

A Telegram answer:

```json
{ "kind": "telegram", "bot": { "id": "7001", "name": "hune_ops_bot" }, "empty": null, "partial": false, "chats": [
  { "id": "-1001234567890", "title": "Ops on call", "username": null, "type": "supergroup", "can_post": true, "reason": null, "label": "Ops bot › Ops on call" },
  { "id": "-1009876543210", "title": "Status feed", "username": "acme_status", "type": "channel", "can_post": false, "reason": "no_post_right", "label": "Ops bot › Status feed" } ] }
```

- `bot` is the identity of the bot that the discovery read: `id` and `name` (the user name that the service gives, cleaned as a title). The order, the filter, the names, the counts, `empty` and the labels follow 28.7 rules 13 to 17 for Discord. They follow 28.6 rules 11 to 16 for Telegram. A Telegram `empty` is `no_updates` when the list holds no chat. The answer holds no token, no permission mask and no URL.
- Hune reads the remote service at each request and keeps no copy. The route writes no state. A request takes a permit of `MAX_INFLIGHT_CHANNEL_DISCOVERIES` and the one permit of the channel (30.21). A read of one channel less than `DISCOVERY_MIN_SPACING` (26.2) after the last accepted read on this instance gives `503 server_busy`. `Retry-After` holds the seconds that remain.
- The order of the checks is: the name (`404 not_found`, no question), the question `alert.channel.write` (`403`), the type, then the file. A channel that is not a bot of the type `discord` or `telegram` gives `404 not_found`. A block with a lock gives `409 target_fixed`. A subject with no right thus gets `403` for each channel and learns nothing of its type.
- A failure of the read is `502 channel_failed` (30.19). Its `reason` is the class of 28.9, `too_large` (28.6 rule 13, 28.7 rule 14) or `updates_unavailable` (28.6 rule 13). Its `status` and `remote_code` are those of the remote service, or `null`. A `429` of the service is `503 server_busy` with `Retry-After` from 1 to `DISCOVERY_RETRY_AFTER_MAX`.
- The route writes the event `alert.channel.discovery_done` after a success (26.19), and `alert.channel.discovery_failed` after a failure.
- The page uses the answer to fill the destination of an alert (30a.19). The alert holds the id and the label, so the route is the only place that reads the list.

`GET /api/channels/{name}/targets/find` finds one Telegram chat. The parameter `q` is necessary: `@name` or an id (28.6 rule 14), with at most `FIND_QUERY_MAX` characters. The channel is a bot of the type `telegram`.

```json
{ "kind": "telegram", "chat": { "id": "-1001122334455", "title": "Shop alerts", "username": "shop_alerts", "type": "supergroup", "can_post": true, "reason": null,
    "label": "Ops bot › Shop alerts" } }
```

- The checks come in the order of the list. A `q` of another form gives `400 bad_request`. A channel that is a bot of the type `discord`, or a fixed channel, gives `404 not_found`, and a block with a lock gives `409 target_fixed`. A chat that Telegram does not know gives `404 chat_not_found`. A chat that the bot cannot post to is in the answer with `can_post` = `false` and the reason of 28.6 rule 15.
- A find of one channel less than `FIND_MIN_SPACING` (26.2) after the last accepted find on this instance gives `503 server_busy` with `Retry-After`. The route takes the permit of 30.21 and writes the same events as the list.
- The route never gives a chat that it did not read from Telegram in this request. It never accepts a text as a title.

No route chooses a destination for a whole bot (D192). The destination is in the alert, and a save writes it (22.2). A change of the destination of an open incident is not possible (25.8 rule 12).

The errors of each route:

- The sends: `400 bad_request`, `401 unauthenticated`, `403 forbidden`, `404 not_found`, `404 alerting_disabled`, `503 pdp_unavailable`, `503 alerting_unavailable`.
- The test: `400 bad_request`, `401 unauthenticated`, `403 forbidden`, `403 cross_site_request`, `404 not_found`, `404 alerting_disabled`, `413 payload_too_large`, `415 unsupported_media_type`, `502 channel_failed`, `503 pdp_unavailable`, `503 server_busy`.
- The list: `401 unauthenticated`, `404 alerting_disabled`, `503 pdp_unavailable`.
- The targets: `401 unauthenticated`, `403 forbidden`, `404 not_found`, `404 alerting_disabled`, `409 target_fixed`, `502 channel_failed`, `503 pdp_unavailable`, `503 server_busy`.
- The find: the errors of the targets, and `400 bad_request` and `404 chat_not_found`.

### 30.18 The session

`GET /api/session` (6.10) has one more member, `alerting`. The example shows example values:

```json
"alerting": { "enabled": true, "min_interval_ms": 30000, "max_evaluation_time_ms": 30000, "group_window_ms": 30000,
  "repeat_interval_ms": 14400000, "max_silence_ms": 604800000, "quick_silence_ms": 3600000, "max_series": 1000,
  "value_retention_ms": 2592000000, "incident_retention_ms": 7776000000, "transition_retention_ms": 2592000000,
  "parse_limits": { "queries": 8, "expressions": 16, "math_bytes": 1024, "math_tokens": 256, "math_depth": 32, "threshold_steps": 4,
    "notify_steps": 4, "step_channels": 8, "alert_bytes": 1048576, "sql_bytes": 262144, "title_chars": 128, "message_chars": 500,
    "series_line_chars": 200, "label_chars": 100, "folder_id_chars": 40, "series_key_bytes": 512,
    "note_chars": 500, "errors": 200, "warnings": 200 } }
```

| Member | Value |
|---|---|
| `enabled` | The value of `alerting.enabled`. With `false`, the object has no other member. |
| `min_interval_ms`, `max_evaluation_time_ms`, `group_window_ms`, `repeat_interval_ms`, `max_silence_ms`, `quick_silence_ms` | The value of the key `alerting.min_interval`, `alerting.max_evaluation_time`, `alerting.group_window`, `alerting.repeat_interval`, `alerting.max_silence` or `alerting.quick_silence` (29.4), in milliseconds. |
| `max_series` | The value of `alerting.max_series` (29.4). |
| `value_retention_ms`, `incident_retention_ms`, `transition_retention_ms` | The value of `alerting.value_retention`, `alerting.incident_retention` or `alerting.transition_retention` (26.9), in milliseconds. The page names the kept periods with them (30a.16). |
| `parse_limits.queries`, `expressions`, `math_bytes`, `math_tokens`, `math_depth`, `threshold_steps`, `notify_steps`, `step_channels`, `alert_bytes` | The parse limits of 23.23: 8 queries, 16 expressions, a Math text of 1,024 bytes, 256 tokens and depth 32, 4 levels, 4 escalation steps and 8 items in a step. Also `MAX_ALERT_BYTES` of 22.22. |
| `parse_limits.sql_bytes`, `title_chars`, `series_key_bytes`, `note_chars` | The SQL of one query (4.16), the title (22.2), a series key (24.6) and the note of a silence (30.16). |
| `parse_limits.message_chars`, `series_line_chars`, `label_chars`, `folder_id_chars` | `MAX_TEMPLATE_CHARS`, `MAX_SERIES_LINE_CHARS`, `MAX_DEST_LABEL_CHARS` and `MAX_FOLDER_ID_CHARS` (22.22). The page shows the counters of the fields Message, Line of each series and the label, and it checks the name of a new folder, with them. |
| `parse_limits.errors`, `warnings` | `MAX_ERRORS` and `MAX_WARNINGS` (4.35). |

The values are public. The page uses them to check a draft and a silence before it sends a request, and the server never trusts the page. The page shows the run lane mark "slow" above half of `max_evaluation_time_ms` (30a.8). The session gives no channel, no source and no `alerting.public_url`. A test compares `parse_limits` with the tables of 22.22 and 23.23 (section 32).

### 30.19 Error codes

The routes of this section use 28 codes of 6.8 as they are. These are `bad_request`, `unauthenticated`, `forbidden`, `ceiling_exceeded` (dry run and run query), `history_disabled`, `read_only_store`, `cross_site_request` and `not_found`. Also `method_not_allowed`, `request_timeout`, `conflict`, `already_exists`, `payload_too_large`, `uri_too_long`, `unsupported_media_type`, `invalid_document` and `stored_document_invalid`. Also `not_restorable`, `idempotency_key_reused`, `invalid_time_range`, `precondition_required`, `headers_too_large`, `internal_error`, `pdp_unavailable`, `server_busy`, `server_stopping`, `storage_unavailable` and `storage_full`. The code `approval_cannot_wait` of 11.30 also applies (27.19). The table gives the alert causes of the codes that change, and the seven codes that this section adds to 6.8.

| Code | Status | Retryable | Cause | Extra members | Routes |
|---|---|---|---|---|---|
| `alerting_disabled` | 404 | false | `alerting.enabled` is `false` (29.4). The routes of section 30 do not exist in this configuration. | none | each path of 30.3 |
| `alerting_unavailable` | 503 | true | The state tables cannot do the read or the write now (26.15). The state database is SQLite or PostgreSQL (26.1a). The answer has `Retry-After: 5`. | none | values, runs, folder values, incidents, silences, sends, and the list with `state` |
| `invalid_silence` | 422 | false | A silence breaks a rule of 30.16. | `reason`: `ended`, `too_long`, `series_with_folder`, `bad_series` or `too_many` | `POST /api/silences` |
| `channel_failed` | 502 | false | The test message did not reach the channel (28.10), or the read of the targets failed (28.6 rule 13, 28.7 rule 14). | `channel`, `reason` (a class of 28.9, `too_large`, or `updates_unavailable` for a Telegram list), `status` (the HTTP status or the SMTP reply, or `null`), `remote_code` (28.9 rule 7, or `null`) | `POST /api/channels/{name}/test`, `GET /api/channels/{name}/targets`, `GET /api/channels/{name}/targets/find` |
| `target_fixed` | 409 | false | The file fixes the target with `channel_id` or `chat_id`, so the alert cannot choose another one (28.1 rule 3). | none | `GET /api/channels/{name}/targets`, `GET /api/channels/{name}/targets/find` |
| `chat_not_found` | 404 | false | Telegram has no chat for the text of the find, or the bot cannot read it (28.6 rule 14). | none | `GET /api/channels/{name}/targets/find` |
| `invalid_document` | 422 | false | Also an alert document or draft that breaks a rule of sections 22 and 23, and a create with the uid `validate`, `dry-run` or `run-query` (30.3). | `errors`: the errors of 22.6 | create, save, restore, control, dry run, run query |
| `stored_document_invalid` | 422 | false | Also a stored alert or version that no reader of 22.8 can read. | `errors` | read, history, control |
| `server_busy` | 503 | true | Also no permit of `MAX_INFLIGHT_DRY_RUNS`, `MAX_INFLIGHT_CHART_READS`, `MAX_INFLIGHT_CHANNEL_TESTS` or `MAX_INFLIGHT_CHANNEL_DISCOVERIES`, a test before `TEST_MIN_SPACING`, a read of the targets before `DISCOVERY_MIN_SPACING`, a find before `FIND_MIN_SPACING`, and a `429` of Discord or of Telegram (28.6, 28.7 rule 14). | none | dry run, run query, values, runs, folder values, test, targets, find, and each route with a body |
| `forbidden` | 403 | false | The PDP answered `false` (27.8), or the unknown-id rule of 27.13. A dry run or a run query without `source.query` on one source also gives it, with `action` equal to `alert.write` (27.12). | `action` (27.19) | each route |

`alerting_disabled` has the status 404 and not 409. The routes do not exist in this configuration: the router mounts none of them, and the action document does not publish the alert actions (27.2). 409 tells that a change of the request can solve a conflict with the state of the target, and only the operator can change `hune.hcl`. The answer comes before the token check (30.20), and the action document tells the same fact with no token. A client tells this 404 from `not_found` by its code, and the page reads the session first (30.18).

`alerting_unavailable` is not `storage_unavailable`. `storage_unavailable` is the answer of the store of the documents (5.6). `alerting_unavailable` is the answer of the state tables (26.15). An alert can have a readable document and no readable state, so a client needs the two codes.

No route of this section gives `409 dashboard_changed`, `422 variable_value_refused`, `422 sql_invalid`, `403 export_disabled` or `409 folder_not_empty`. A fault of a query in a dry run is a ref with `result` equal to `failed` (30.12), not an HTTP error, except `403 ceiling_exceeded`. A refusal of the source in a run query is a `failed` result too (30.12a). The member `action` of `forbidden` has the values of 27.19.

### 30.20 Order of the steps of an alert request

Each request of a route of this section passes the steps of 6.28. These rules add to them:

1. Step 3. With `alerting.enabled` equal to `false`, each method on each path of 30.3 gives `404 alerting_disabled`, and never `405` (30.1 rule 1). This step comes before the token check of step 5. With `true`, a method that a path of 30.3 does not list gives `405 method_not_allowed` with `Allow`.
2. Step 6 is the check of a read-only store of 30.3. In step 7, the body of a create, a save, a validate, a dry run or a run query takes a place of `MAX_INFLIGHT_DOC_BODIES`. Each other body takes a place of `MAX_INFLIGHT_SMALL_BODIES`.
3. Step 8, for a document body: the pre-pass of 27.9, then the lookup of 27.13, then the questions of 27.8. Then the checks of the draft run in `spawn_blocking` with a permit of `MAX_INFLIGHT_VALIDATIONS`. Then comes the effect: the write, the answer of validate, or the run with a permit of `MAX_INFLIGHT_DRY_RUNS`. A run query has no document. Its pre-pass reads the member `query`, and its checks cover that query (30.12a).
4. A restore follows 6.18 and 27.8, a move has no validation, and a control follows 30.9. A silence cancel, an incident read and a move do the one read by key of 27.13 before the questions.
5. The reads of the state come after the decision, and the chart reads take a permit of `MAX_INFLIGHT_CHART_READS` (30.14).
6. The routes of the targets check the body first (`PUT` only), then the name, then the question `alert.channel.write`, then the type of the channel (30.17). A read of Discord comes after these checks and after the permit of 30.21.

The decision comes before the first write to the store, before the first byte to a source and before the checks of a draft (11.20). Thus a subject without the right never reaches the validator and never makes Hune send a query.

### 30.21 Bounds of the routes that are not keys

These constants are not keys. They bound the memory and the time of the routes, as the constants of 6.27 do. The budgets of a run are keys (29.4). 27.20 gives the bounds of the access questions, 30.13 the pages, and 30.16 the note of a silence.

| Constant or bound | Value | Reason | Result past the bound |
|---|---|---|---|
| `MAX_DRY_RUN_BYTES` | 33,554,432 bytes | The condition rows of 10,000 series take 12,000,000 bytes at most (30.12 rule 1), under half of the cap. The cap keeps the memory of 4 dry runs at 128 MiB. | The data of refs is left out, `truncated: true` (30.12) |
| `MAX_INFLIGHT_DRY_RUNS` | 4 for each instance; 1 for each subject in the mode `authzen` | A dry run and a run query send real queries. The cap bounds the load that authors put on the sources. The two routes share it. | `503 server_busy` with `Retry-After: 1` |
| `MAX_RUN_QUERY_ROWS` | 1,000 rows | A table of the page shows 50 rows. A chart of the page draws 1,000 points at most (`MAX_GROUP_CHART_POINTS`). The bound serves both and keeps the answer small. | The first rows stay, `truncated: true`, and `row_count` gives the count (30.12a) |
| `MAX_INFLIGHT_CHART_READS` | 8 for each instance | A read of values, runs or folder values examines up to `MAX_VALUE_ROWS_EXAMINED` rows. | `503 server_busy` with `Retry-After: 1` |
| `MAX_INFLIGHT_CHANNEL_TESTS` | 4 for each instance; 1 for each channel | A test is a real send with the key of the channel. | `503 server_busy` with `Retry-After: 1` |
| `MAX_INFLIGHT_CHANNEL_DISCOVERIES` | 2 for each instance; 1 for each channel | A read of the targets sends up to 3 requests for each guild to Discord, or 2 requests and one request for each chat to Telegram, with the token of the bot. A find sends 3 requests at most. | `503 server_busy` with `Retry-After: 1` |
| `MAX_STATUS_SERIES` | 5 | The card and the band show at most 5 series. `series_in_breach` and `members_open` give the counts. | The lists `series` and `members` stop (30.4) |
| `MAX_VALUE_SERIES` | 50 | A chart of 50 lines is the most that a person can read. | `400 bad_request` for a larger `max_series` |
| `MAX_CHART_POINTS` | 10,000 | The bound of `max_data_points` of 7.4. | `400 bad_request` |
| `MAX_GROUP_CHART_ALERTS` | 64 | A merged chart of 64 lines is the most that a person can read. | `more` gives the count (30.14) |
| `MAX_GROUP_CHART_POINTS` | 1,000 | A group chart is narrower than 1,000 px. 64 alerts of 1,000 points and 1,000 spans keep one answer under 8 MiB. | `400 bad_request`; the spans stop with `spans_truncated` |
| `MAX_VALUE_ROWS_EXAMINED` | 1,000,000 rows | It bounds the time and the memory of one read of values or runs. | The read stops, `truncated: true` (30.14) |
| `MAX_VALUE_SPANS` | 1,000 | A strip of 1,000 spans is wider than a screen. | `spans_truncated: true` |
| `MAX_LISTED_MEMBERS` | 5 | An item of the incident list names a few members only. | `members_total` gives the count |
| `MAX_INCIDENT_MEMBERS` | 100 | The members of one incident answer. | `members_total` gives the count |
| `MAX_INCIDENT_TRANSITIONS` | 200 | The history of one incident shows its joins, leaves, rises and falls. | The oldest are left out; `transitions_total` |
| `MAX_INCIDENT_MESSAGES` | 200 | An incident has 32 pairs at most. The `opened` row, two rises and the recovery of each pair take 128 rows; the rest shows the newest repeats. | The oldest rows are left out; `messages_total` |
| `MAX_CHANNEL_SENDS` | 100 | The card of a channel shows 20 sends and a few failures. | `400 bad_request` for a larger `limit`; `failed_in_a_row` stops |
| `MAX_ACTIVE_SILENCES` | 16 for each alert and 16 for each folder, `pending` and `active` | An item of 30.4 holds at most 32 silences. | `422 invalid_silence`, `too_many` |
| `MAX_SILENCES_PER_HOUR` | 60 for each alert and 60 for each folder | It bounds the silences that a loop of creates and cancels keeps for `alerting.incident_retention` (26.9). | `422 invalid_silence`, `too_many` |
| `MAX_ROWS_EXAMINED` | 5,000 rows | One `false` answer for a folder, or a rare filter value, cannot make a page read the whole table. | The page ends with a `next` value (30.13); the sends stop with fewer items (30.17) |
| `q` of the list | 1 to 100 bytes | A search text is short. | `400 bad_request` |
| Body of a create, a save, a validate, a dry run and a run query | `server.max_request_bytes` | 30.10 gives the relation with `MAX_ALERT_BYTES`. | `413 payload_too_large` |
| Body of a restore, a move, a control, a silence create and a test | 16,384 bytes | As the small bodies of 6.27. | `413 payload_too_large` |
| Spacing of the tests of one channel on one instance | `TEST_MIN_SPACING` (26.2) | A test reaches people. | `503 server_busy` with `Retry-After` (30.17) |
| Spacing of the reads of the targets of one channel on one instance | `DISCOVERY_MIN_SPACING` (26.2) | A read uses the rate limit of the token of the bot, which the sends share. | `503 server_busy` with `Retry-After` (30.17) |

The constants `DISCOVERY_MAX_GUILDS`, `DISCOVERY_MAX_CHANNELS`, `DISCOVERY_MAX_CHATS`, `DISCOVERY_RESPONSE_MAX`, `DISCOVERY_BUDGET`, `DISCOVERY_RETRY_AFTER_MAX` and `UPDATES_WINDOW` of 26.2 bound the read of Discord and of Telegram (28.6, 28.7 rule 14). `FIND_MIN_SPACING` and `FIND_QUERY_MAX` bound the find. `MAX_USED_BY` bounds the member `used_by` of the list of channels (30.17).

A dry run and a run query can keep a connection for `alerting.max_evaluation_time` with no byte in flight. It takes its permit before it runs, and a client that leaves does not free the permit (6.27). Each `503 server_busy` of this table follows 6.8.

## 30a. The alerting pages

This section gives the browser pages of the alert module: the alerts page, the workspace of one alert and the pages of the channels. Section 30 gives the routes, and 27.14 gives the display rules of the access. The rules of sections 9 and 10 apply where this section names them. The table of 30a.21 holds each visible text with its rule, so the paragraphs name a text only when a rule needs it.

### 30a.1 Scope and reuse

The pages use the shell of 9.6. They have no drawer and no dialog. The detail and the editor of an alert are a workspace in the page, and each confirmation is inline.

1. One component per concept. A concept that a dashboard has uses the module of the dashboard. A second copy of a concept is not permitted.
2. The panel editor and the alert builder use one query area, `editor/query_area.js`. The texts and the hooks of 10.3 stay for a panel.
3. `query_area.js` takes a host object: the items, `apply`, the sources, the errors, the eye and the layout. The layout `strip` is the chip strip of 10.3 with one query on view. The layout `cards` shows one card for each query.
4. The code of the alert pages is in `web/js/alert/` and `web/css/alerting.css`. No module of the dashboard page imports a module of `alert/`. The workspace loads the editor modules with `import()`, as edit mode does (10.2).
5. The pure functions of the pages have the vector files FE-203 to FE-209, and 32.15 gives the paragraph of each file. The Node layer of 9.1 runs them.

### 30a.2 Addresses

The page path is `alerts`, relative to the root of Hune (9.5). The page writes each address of this table as a relative URL, so it stays under the prefix of the address bar (6.1). The server sends the shell for it (9.6). The `{{preload}}` list of the route is the static closure of `alert/page.js`.

| Address | View |
|---|---|
| `alerts` | The alerts page: the band, the filters, the groups. |
| `alerts#alert=<uid>` | The workspace of the alert, tab Builder. |
| `alerts#alert=<uid>&tab=history` | The workspace, tab History. |
| `alerts#new` | A new alert with no folder. |
| `alerts#new=<folder id>` | A new alert in this folder. |
| `alerts#channels` | Settings: the sections Bots and Channels. |
| `alerts#channel=<name>` | The page of one bot or of one channel. |

| Query name | Value | Rule |
|---|---|---|
| `from`, `to`, `refresh` | As 9.5 | The period of the charts. Default `now-24h`, `now` and `off`. |
| `q` | 1 to 100 bytes | The text of the search (30a.5, 30.4). |
| `state` | `firing`, `error`, `ok`, `disabled`, `unknown` | One name for each value of the filter State. |
| `group` | A folder id | One name for each value of the filter Group. |
| `channel` | A channel name | One name for each value of the filter Channel. |
| `open` | `all`, or a folder id | The groups that are open at the load. The page reads it and never writes it. |

1. The page writes the filters with `history.replaceState`, in the order of the table. A new view uses `pushState`, so the browser "Back" gives the page at its scroll position (9.5, 9.6).
2. The zone of the pages is UTC. The page has no `timezone` name. Each absolute time names `UTC`, as the messages do (28.3).
3. An unknown `<uid>`, an alert that the reader cannot see, and an unknown channel give the alerts page or the channels page. A notice tells the reason (30a.21). The page checks its own list and reads nothing more. A new alert thus gives the notice of an unknown uid until the page loads the list again.
4. `#new` and `#new=<folder id>` need `alert.write` on one folder. Without it they give the alerts page.
5. The page ignores a query name that the table does not list.

### 30a.3 The header

The header is the bar of 9.6 with its six parts:

1. The brand.
2. The start slot, empty.
3. The place: the selector and, in a workspace or a page of Settings, the way back.
4. The time control of 9.9 and the primary button "New alert".
5. The theme button.
6. "More actions", with one item "Settings" (`#channels`).

- The selector is the joined menu of 9.6 with the same keys. Its menu is a tree: "Alerts", each group as a folder row with its alerts, then "New alert". In Settings the tree is "Alerts", then "Settings" with the channels. An alert row has the dot of its state word and the tooltip of 30a.21, as the selector has.
- A search field is at the top of the menu, with 100 bytes at most. A typed character on a row goes to the field. A folder row opens while the search has a text, and when it holds the current page.
- The selector of the dashboards (9.6) has the root row "Alerts" when the session has `alerting.enabled` = `true` (30.18). A choice of the row opens `alerts`. It is the way from the dashboards to this page (33.21).
- The home page (9.7) has the button "Alerts" at the left of "New", while the session has `alerting.enabled` = `true`. It is a link to `alerts`. It has the bell, the word and the slot of the open incidents: a dot and a count, at its right end. The button has one width, so "New" does not move.
- The slot reads all the pages of `GET /api/incidents?open=true` (30.15) after the list is drawn. The count is the number of items, and the dot has the colour of the highest level (30a.4). With no open incident, the slot shows a green dot and the count 0. If the read fails, it shows a grey dot and `-`, because unknown is not zero. The read never blocks the list.
- The way back goes to the alerts page from a workspace and from Settings, and to the channels list from a channel. The alerts page then opens the group of the alert and scrolls it into view.
- A choice of the selector, the way back and "New alert" ask first when the draft has changes (30a.15). The button "New alert" shows when one folder has `access.write` (27.14).
- "More actions" has a dot when a channel needs attention: its last send failed, or a `notify` names it and `hune.hcl` does not have it. The tooltip then counts these channels.

### 30a.4 The band of open incidents

The band is the first section of the page, under the filters. It shows only when the period ends at `now`.

- One row for each open incident: one alert and one kind, at most two rows for an alert. The data is the member `status.incidents` of each item of `GET /api/alerts` (30.4). A visit runs no source query. The order is the level (`critical`, `warning`, `info`), then the newest `opened_at` first.
- A `firing` row lists the members of its incident, from `members` and `members_open`: 3 at most, then a count of the others. An `error` row gives its reason text (24.12).
- The channel marks of a row show the state of each step of the `escalation` of its incident (30.4).
- The band shows 10 rows. "Show all <n>" shows the others in place, and "Show the first 10" hides them again.
- A click on a row opens the workspace. The link of the alert covers the row. The channel marks lie above the link, and a click on a mark opens nothing (30a.20).
- With no open incident, the page reads `GET /api/incidents?open=false&order=closed&limit=1` for the last close (30.15). An empty first page gives the first sentence of the text only.
- The toggle of the band is a chip at the right end of the filter row (30a.5). The band has no title line. The chip has the words "Open incidents" and the slot of 30a.3: a dot and a badge with the count of rows. The chip has one width, whatever the count.
- The dot of the chip has the colour of the highest level of the rows. The tooltip of the chip counts the rows of each level. A click on the chip opens or closes the band. The band is open at the load.
- The chip is absent when the band is absent. With no open incident, the chip shows the count 0, and the dot is green. While the state database does not answer, it shows `-` with a dashed badge and a grey dot.

### 30a.5 The filters

The filter row has the search field, the selectors State, Group and Channel, and the chip "Open incidents" (30a.4) at its right end. The total, as "4 of 18 alerts", shows at the left of the chip only while a filter is on. The page has no filter "Error name": the kind of an open incident is the state word.

1. The search keeps the alerts whose title or uid holds the text. The comparison folds ASCII letters to lower case (30.4, `q`).
2. A selector opens a joined menu with check marks (`role="listbox"`, `aria-multiselectable`). The menu stays open while the reader picks values.
3. The values of one selector add (OR). The selectors narrow (AND). A value shows the count of the alerts that have it under the other filters. A value with the count 0 is muted. The value `OK` has no count.
4. The State selector lists `Firing`, `Error`, `OK` and `Disabled`, and `Unknown` while the state database does not answer. The Group selector lists the groups. The Channel selector lists the channels of all the steps of `notify`, in byte order.
5. A change of a filter shows or hides the cards, the legend rows and the groups in place. A group whose set of alerts changes draws its merged chart again. No other chart draws again.
6. With no match, the empty state names the filters. It names the filter whose removal gives the fewest matches, and it offers its removal and "Clear the filters".

### 30a.6 Group cards

A group is a folder (22.16). The page shows each group that holds an alert that the reader can see, in title order. A group card holds the title line, the controls, the legend and the merged chart. A group is closed at the load, except for `open` (30a.2). The open group shows the cards of its alerts in a grid of 3, 2 or 1 columns (30a.20).

The page reads all the pages of `GET /api/alerts` (`limit=500`, then each `next`) and `GET /api/channels`, as 9.7 does. The groups come from the member `folders` of the first page (30.4, 27.14): the page never reads `GET /api/folders`. The button "Refresh" and each tick of the interval (9.9) read the list and the charts in view again.

- The title is a button with a chevron that opens and closes the group. One cell is at the left of the chevron. It has the look of the badge of a state (30a.7 rule 1) and one width, so the cells line up from group to group.
  1. The cell gives the highest word of the group and the count of the alerts that have it, as `2 Crit` or `4 OK`. There is no total and no `/n`.
  2. The order is `Crit`, `Fire`, `Err`, `Warn`, `Info`, `Off`, `Unk` and `OK`. An alert in the state `Firing` or `Error` that has a level counts at its level.
  3. The tooltip gives the whole count, as "2 critical, 3 warning, 4 OK". The cell has no part for a silence: the button Silence of the group shows it.
- A group of a read-only instance has no badge and no mark for it. Its only action is Silence, with `access.silence` (27.15a, 30a.17). The card of its alerts has no lock and no pencil.
- With `access.write` of the folder, the title line has "Add alert" (`#new=<folder id>`). With `access.rename` of the folder (30.4), it has "Rename the group". Rename makes the title an input in place, with "Save" and "Cancel", and sends `PUT api/folders/<id>` (10.7). The card has no "Delete": a folder holds dashboards too, and 10.7 deletes an empty folder only.
- The controls: Silence (30a.17), Disable or Enable, the marks of the channels of the shown alerts, and the words of the chart. Disable sends the control route of 30.9 for each enabled alert, one request at a time, with the message `""`. Enable does the same for each disabled alert. Each request makes one version, and a failure names the alerts that stay (30a.21).
- The legend is a table (`role="table"`) with the columns Alert, State, In breach and Last run. Each row has the colour key of its line. The row tooltip is the line of the alert (30a.7).
- The merged chart reads `GET /api/alert-values?folder=<id>` (30.14), one read for each group card in view. It is "relative to limit" when the lowest level of each alert of the group has one value (`above` or `below`). Else the chart counts the alerts that fire or are in error, from the spans `firing` and `error` (24.9).
- In the chart "relative to limit", a point of an alert is the point of the answer: its worst series in the bucket. For `above` the ratio is value / limit. For `below` it is limit / max(value, limit / 4). The line `1×` is a dashed red line, and the soft maximum is `1.2×`.
- The lines of the chart "relative to limit" are straight segments from value to value, with no curve and no mark for a value. Two neighbour values of one alert are joined when they are 2.5 intervals (`every`) apart or less. The distance has a floor of 2 buckets. The server keeps one value for each bucket, so two neighbour values can be almost 2 buckets apart.
- At a gap, the line stops. The two ends of each segment have a dot, and a value with no neighbour is a dot. The first end has no dot when the alert starts within the distance of the start of the range. The last end has no dot when the alert ends within the distance of the end of the range.
- The chart has one annotation kind for each of `Firing` and `Error`, whose text names the alerts. A state strip for each alert is under the chart, from the spans of the answer.

### 30a.7 Alert cards

An alert card is a panel of the grid, and its head has the state badge and the title at the left. Silence, Disable or Enable, and one icon (a pencil or a lock) are at the right. The line of four cells follows, with the channel marks at its right end, and the chart follows it. A read-only alert has no Disable, no Enable and no icon. Each part is at the same place on each card (rule 14).

1. The badge shows the state that applies (25.16): `Disabled`, `Error`, `Firing` or `OK`. `Unknown` replaces it while the state database does not answer, and it tells that `status` is `null` (30.4). The badge has a dot and a short word, and all badges have one width. The word is centred at the right of the dot. The dot of the state `Firing` pulses (no pulse with reduced motion).
2. The word of the badge is the level for an alert in the state `Firing` or `Error` that has a level: `Crit` in red, `Warn` in orange and `Info` in green. Without a level, the words are `Fire` and `Err`, both in red. The other words are `OK` in blue, `Off` for `Disabled`, and `Unk` for `Unknown`, with a dashed border. The accessible name and the tooltip give the full words, for example `Firing, critical`, `Error, critical` and `Unknown`. The card has no separate level word.
3. The card has no words for the series in breach. The legend of the group card gives the count in its column "In breach" (30a.6), and the workspace gives it in its facts (30a.8).
4. The card has no state line. The tooltip of the badge ends with the state line of 25.16 rules 4 to 9, when the alert has one. The workspace shows the line with its tooltip and its bar (30a.8).
5. The card has no escalation line. The tooltip of the badge ends with the escalation line (25.16 rule 10). The line is for an open incident of an alert with 2 steps or more. It reads the `escalation` of the incident (30.4). The workspace shows the line with one tooltip line for each step (30a.8).
6. The channel marks follow the steps of `notify`, in their order. They are at the right end of the line, in a slot with room for four marks. A card with more marks has one more row of marks. A mark has the icon of the type and a tooltip. The mark of a channel of a step that is not due yet is dashed. A name that `hune.hcl` does not have shows a dashed warning mark.
7. The line has four cells, each with a muted label: `highest`, `interval`, `last` and `next`. A value that does not exist is `-`, for example for a disabled alert. The first cell gives `status.worst` (30.4 and 24.9 rule 8), as `highest: 620 ms`. Its label is `highest` for `above`, `lowest` for `below`, `worst` for `within` and `outside`, and `now` for one series. Its tooltip gives the level words, the time in the state and the reason of an error.
8. The cell `interval` gives `every`, as `interval: 5s`. The cell `last` gives the age of the last run, as `last: 10 s ago`. For a failed run it adds `, error`, and its tooltip gives the code. The cell `next` gives the time to the next run, as `next: 50 s`. Each cell has a tooltip with the full words, and a long text ends with an ellipsis. A card narrower than 520 px shows two rows of two cells, with the channel marks at their right.
9. The chart draws 5 series at most: the series that `GET /api/alerts/{uid}/values` gives with `max_series=5` (30.14 rule 3). A series in breach has a line of 2 px. The card shows no count of the series that it does not draw. A state strip is under the chart.
10. A click on the title or on the chart opens the workspace. A drag on the chart zooms it and opens nothing.
11. Disable and Enable send the control route of 30.9 with the message `""`. The card draws again in its group, and the other groups keep their charts. 30a.15 gives the effect on an open draft.
12. Silence and Disable or Enable are on each card, and the two buttons have one width. A button that the reader cannot use is dimmed and does nothing (`aria-disabled="true"`), and its tooltip gives the reason. The reasons are "You have no alert.silence", "You have no alert.control", "This alert is not valid.", "Silenced by the group: Unsilence on the group card." and "The alert state database does not answer.". A read-only alert has no Disable or Enable button, because the page does not draw an action that the instance cannot do. A silence of the alert, or of its group, shows the button as `Unsilence`, pressed, and the card has no bell for it.
13. The icon at the right end of the head is a pencil, "Edit the alert", for a reader with `alert.write` on a writable alert. The pencil is a link to the workspace. A reader with no `alert.write` sees a lock with the tooltip "Read only: needs alert.write". A read-only alert has no icon, so its card has no lock and no badge "Read-only".
14. The head of a card has this order, from the top: the title row and the line of four cells. On each card of the same width, the badge, the title row, the two buttons, the icon and the cells are at the same place.

The data of a card is the list item of 30.4, with its `status` and the `notify` names that `hune.hcl` does not have. The chart reads `GET /api/alerts/{uid}/values` (30.14): the route chooses the series of the period, and the list item names no series to draw.

### 30a.8 The workspace: title row and chart

The workspace replaces the groups in the page. Its `h1` is the title of the alert. The `h1` is the first item of the title row. The selector of the header shows the word "Alerts" (30a.3).

- The title row sticks under the header. On a screen of 1366 px it has one line. Its items are, in this order: the `h1`, the state word with the level word, the series words, and the reason of an `error` incident.
- Next in the title row are Silence, the channel marks, the line and the escalation line. At its right end are Disable or Enable and Delete. A read-only alert has no Disable, no Enable and no Delete, and its row has no badge "Read-only".
- A long `h1` ends with an ellipsis, and its tooltip gives the whole title. The line and the escalation line take the free room and end with an ellipsis. Their tooltip gives the whole text. When less than 160 px is free, a line goes to a second row.
- The form of a silence opens under the title row (30a.17).
- Disable and Enable stay active while the draft has changes (30a.15). Delete asks in place.
- The chart panel has the full width. Its title names the input of the condition: the condition is the one Threshold (23.20). A note gives `every` and the period. The facts at the right of the title give the worst value now, the time in the state word, and the next run (30a.21).
- The chart draws the stored values of the 5 series of 30a.7 (24.9). It draws one dashed line for each value of each level, in the colour of its severity (`panels/thresholds.js`). The regions of the engine mark the parts with no run: Silenced, Disabled and No run yet, with a hatch and their word.
- The state strip is under the plot, on its time axis. Its segments are `OK`, `Firing`, `Error`, Silenced, Disabled and No run yet. A segment has a tooltip with its word and its two times. The segments and the regions come from `spans` of 30.14: `firing`, `error`, `silenced`, `disabled` (the versions `disable` and `enable`) and `no_run` (the time before the first row of the run log). The rest of the period is `OK`.
- The lane of the runs is under the strip. It reads `GET /api/alerts/{uid}/runs` (30.14). One bar is one run, and its height is the duration. A failed run is red with a dot. A slow run takes more than half of `alerting.max_evaluation_time`: it is yellow with a cap. The last run has an outline.
- When the runs do not fit (a bar under 3 px), one bar holds the runs of its slice and shows the longest. The lane then has at most one bar for each 3 px of the plot.
- The key has three parts. A column at the left of the plot lists the levels, under the title "Levels". It also lists the states, under the title "States": `Firing`, `Error`, `Silenced`, `Disabled` and `No run yet`. The state `Error` stays blue.
- The row of the series is under the state strip, above the lane. It lists the drawn series, each with "in breach, <level>" on its line, and "+<n> series". The row starts at the left edge of the plot.
- The row of the marks of the runs is under the lane: "runs (height: duration)", "failed run" and "slow". The mark "failed run" is red.
- At 1024 px or less, the column of the levels and the states goes above the chart.
- A new alert has no stored value. Its chart shows the empty state "No values yet" until a Dry run gives the chart of 30a.14.

### 30a.9 The tab Builder: layout

The tabs "Builder" and "History" are under the chart. "History" counts the open incidents in a badge. It is not active for a new alert.

- The toolbar is one row over the two columns. At its left are the versions button, the problem count, the chip of the last Dry run and the state of the draft.
- At the right end of the toolbar are "Discard changes", the switch "JSON", Dry run and Save, in this order. The switch is the last control before Dry run (30a.13, 30a.15).
- The left column (about 70 %) has the query area (Queries, then Expressions), the section Message (30a.12b), the JSON area or a diff. The right column (about 30 %) has the options pane: Alert, Evaluation, Failures, Notify.
- The result of Run query and the result of the Dry run are under the two columns. The result of Run query comes first (30a.14).
- In the JSON view (30a.13) the options pane is hidden. The JSON area has the whole width and the height of its text, with no scroll bar of its own. The page scrolls, and the result of the Dry run stays under the area.
- At 1100 px or less the page has one column (30a.20). Its order is the toolbar, the query area or the JSON area, the options pane and the two result cards (30a.14).
- A reader with no `access.write` gets the builder in read mode, and a volume alert too. The fields and the JSON stay readable, with no mark, no banner and no note. The toolbar has the versions button and the switch "JSON" only. Dry run, Save and "Discard changes" are absent. The button "Run query" of each query is absent too (30a.14).
- In read mode, no control that changes the draft is active. The SQL area has no button "Format", no button "Run query" and no drag grip (10.3g). The JSON view, the versions, the eye and the heads of the groups stay active. The switch "Enabled" of a saved alert is active with `access.control`, also in read mode, because it changes no draft (30a.15). A volume alert has no such switch (22.18 rule 7).
- A new alert starts with the draft `{ "format_version": 1, "queries": [ { "ref": "A", "min_interval": null } ], "expressions": [], "notify": [ {} ] }`. The page adds no other member, so each other mandatory member shows Required (30a.13). `#new=<folder id>` also chooses the folder.

### 30a.10 The query area

The section "Queries" has the count "<n> of 8" and one card for each query (layout `cards`). "Add query" ends it.

1. The card head has the chip of the ref with the eye and, with 2 queries or more, "Delete" (10.3). The head also says the kind of the source and the type of the ref (23.21).
2. The row of settings has, in this order: Source, Format, Instant (`prometheus` only), Name, Range, Shift, Min interval and Max points. The hint of rule 9 and the SQL area of 10.3 to 10.3g follow, then the problems of the card. The SQL area grows with its text: 8 lines at least, and 60 % of the window height at most (10.3g).
3. Source is the select of 10.3 with "Label (Kind, state)". A source of another kind removes `instant`. Format has no pressed segment until the author chooses one.
4. Range writes `time_from` and is mandatory. Shift writes `time_shift` and is optional: empty removes the member. Min interval empty writes `null` (1 ms). Max points is mandatory, from 1 to 10,000.
5. The eye hides the query from the chart of the Dry run only (30a.14). It writes no member: an alert query has no `hide` (23.4). It sends no request.
6. "Add query" adds `{ "ref": <first free ref>, "min_interval": null }` at the end. The new query has no source, no format and no text. The button has `aria-disabled` at 8 queries.
7. "Delete" removes the query. The condition goes when it names the removed ref. A rename changes the inputs, the Math texts and the condition that name the ref (`query_ops.js`).
8. The row has no "Options", no "Run", no "Hide time info", no "Reuse a panel" and no lookup. The Dry run runs the whole alert (30a.14). The header of the SQL area has the button "Run query", which runs one query (30a.14 rule 14).
9. A card with the Format "Table" shows a hint under the row (hook `query-table-hint-<ref>`): "A table query gives numbers. Threshold reads it directly. Reduce and Resample need a time series." The hint follows the pressed segment. It states the rule of 23.21: the `format` gives the type of the ref. A card with another Format, or with no Format, has no hint.

### 30a.11 The expression cards

The section "Expressions" has the count "<n> of 16", one card for each expression, then the add row.

- The add row has the word "Add" and one button for each kind: Reduce, Math, Resample, Threshold. All have `aria-disabled` at 16 expressions. Threshold has it when the alert has a Threshold.
- A new expression takes the first free ref. Reduce, Resample and Threshold take the last ref as input. Math takes the text `$<last ref>`. A Threshold starts with one empty level. Each value is on view, so no default is hidden.
- The card head has the chip of the ref, the select of the kind, the type of the ref, the radio "Alert condition" and "Remove". A change of the kind keeps the ref and the input. Reduce and Resample keep the function, and a change to Math writes the text `$<input>`.
- The radio is active on the Threshold only. On another card it is not active, and its tooltip gives the reason.
- Reduce: Input, Function and Mode (23.14). The functions are Last, Mean, Min, Max, Total and Count. Mode is a segmented control with no pressed segment at first.
- Math: one text field of 1,024 bytes at most, and a help line with the earlier refs, the operators and the functions (23.16). The page has no Math parser: the column of an error comes from the server.
- Resample: Input, Window and Function (23.18).
- Threshold: Input, then one row for each level: the number, Severity, the operator, and Value, or From and To for `within` and `outside` (23.19). A change of the operator keeps the first value, and adds or removes the second. A level row has "Remove the level" when the card has 2 levels or more.
- "Add level" has `aria-disabled` at 3 levels. Three severities exist and each has one level at most (23.19), so a fourth level can never save, although the parse limit is 4 (23.23).
- An input select lists the earlier refs only (23.2). An input that is not earlier shows with "(not earlier)".

### 30a.12 The options pane

The pane is the `optionGroup` list of 10.3 with four groups: Alert, Evaluation, Failures and Notify. A group head has a badge with its count of errors, else of required members. A group opens and closes with its head.

- Alert: Title, Uid (a new alert only), Folder and Unit. The uid follows the title until the author edits it. It is the slug of 9.5 cut to 40 characters (22.9).

  Folder is a text field with the folders of the store as suggestions (30a.12a). For a saved alert, a new folder is a move at the save (30a.15). Unit is the field "Unit" of 10.3 with the list of 9.15.
- Evaluation: Every, Fire after and `Keep firing for`. The help of Every gives the range from `min_interval_ms` of the session to `7d`.
- Fire after and `Keep firing for` are a "none or duration" choice: a segmented control "None" with "After" or "For", and a duration field. No segment is pressed at first. "None" writes `null` and makes the field not active.
- Failures: two selects with no preselection, for `if_no_data` and `if_error`. A list under them gives one help line for each of the four values (24.7).
- Notify: Enabled, then the escalation. A new alert has the choice On or Off with no pressed segment. A saved alert has a switch that sends the control route of 30.9 at once, as Disable and Enable do (22.18 rule 8). 30a.15 gives the effect on the draft, and the strip shows the version (30a.8).
- The escalation has one block for each step. A block has "Step <k>", the field After, the items of the step and the button "Add a destination" (30a.12c). With 2 steps or more, it also has "Remove the step". "Add step" has `aria-disabled` at 4 steps.
- An item of the step is a row. A fixed channel is a chip with the mark of the type and the name. A destination of a bot is a row with its label and the bot (30a.12c). The step holds 8 items at most, and "Add a destination" has `aria-disabled` at 8 items.
- A fixed channel whose last send failed has a warning mark with the detail in its tooltip. A name that `hune.hcl` does not have has a dashed chip.

### 30a.12a The Folder field

The field Folder is a text field with the folders of the store as suggestions. There is no select and no row "Create folder" (D194).

- The page reads the folders of `GET /api/alerts` (30a.2) that the reader has `access.write` on. A suggestion has the title, the id in small mono type and the count of alerts. The list opens under the field with its width, and it has 6 rows at most before it scrolls inside.
- The list keeps the folders whose title or id holds the text, with no case. The part that matches is in bold. An empty field shows each folder. Down and Up move, Enter picks the active row, and Escape closes the list.
- A choice by the mouse or by Enter shows a chip in the place of the text field. The chip has the title, a dot and the id. The button with the cross clears the choice and shows the text field again.
- A text that the author does not pick is the name of a folder. When the name equals the id or the title of a folder, with no case, the page uses that folder (22.17 rule 6). Else the folder is new. The chip has the word "New". The line says "A new folder is made when you save the alert." The page makes nothing before the save.
- The page shows the id that a new name gives, with the rule of 22.17 rule 6. The field has a red edge and `aria-invalid` for an error.
- A name that gives no id shows the error "The name needs a letter or a digit."
- A name whose id has more than `folder_id_chars` characters shows "The id would be longer than 40 characters. Use a shorter name."
- A derived id that equals the id of a folder of the store uses that folder. The line then says "A folder with this id exists: <title>." The page never makes a near duplicate.
- The field has the helper text "An alert needs a folder. The folder is the group of the alert: a right on a folder covers its alerts." An alert has no way to the root (22.17).
- A save of a new folder sends two requests (30a.15). A failure of the second request leaves the folder. The chip says "Created", and the callout says "The folder exists now. The alert was not saved: <reason>." A `409 already_exists` of the first request means that a person made the folder first. The page then reads the folders again, shows the folder, and asks the author to choose it.
- A reader with `alert.write` and no `dashboard.write` gets `403` at the save when the folder is new. The page sends nothing before, because it has no flag for this right (30.18). The callout keeps the draft and says `Creating a folder needs dashboard.write.`

### 30a.12b The Message section

The section is at the end of the left column of the builder, after the expressions (30a.9). It has two optional fields and a preview (28.3 rules 20 to 31, D174).

- "Message" is a text area of 1 to 500 characters. It has a counter `<n> / 500`. "Line of each series" is a text area of 1 to 200 characters. It has the counter `<n> / 200`. An empty field is not written (22.2). The help says what the field does and what an empty field gives: the fixed header, or the line `- <key>: <value text> (<level>)`.
- Under the fields is a list of the variables as chips (28.3 rule 23). A click on a chip inserts `{{name}}` at the caret. The chips of the series are active when the focus is in the field "Line of each series". The label chips `{{label.<name>}}` come from the labels of the last result, when the page has one.
- The page checks the text while the author types, with the grammar of 28.3 rule 21 and the names of rule 23. An unknown name shows a wavy line and the text "Unknown variable <name>. Variables: <list>.". The problem blocks Save, and the server checks it again at save (28.3 rule 22).
- The preview has a switch Discord, Telegram and Email. It renders the text with the values of the last Run query or Dry run. It applies the escape and the limit of the type (28.3, 28.7, 28.6, 28.8). It names the time of the result. With no result, it shows the sample series of 28.10 rule 6 and says so.
- A counter shows the size of the longest text of the field that has the focus (28.3 rule 27) against the limit of the type: 2,000 for Discord, 4,096 for Telegram, none for Email. It has three tones. It is green below 90 %, amber from 90 % and red above the limit. A line says how many series the preview lists: "<L> of <N> series listed." and "<M> more".
- The size is the size of the check of the server (28.3 rule 27). Each variable of the author text has its bound, the lines that stay with a Message count, and 0 series are listed. The page uses the types of the channels of the draft, and the counter follows the type of the switch. A line under the counter says "The longest text is <W> units for <name> (<type>), limit <L>." for the strictest channel of the draft.
- A red counter means that the server refuses the template (28.3 rule 28). The problem list shows the error `out_of_range` at the field with the sentence of the server, and Save is not active (30a.13). The server checks again at save, and Hune never sends a cut text (28.3 rule 31).
- The page renders the preview itself. The code of the page and the vectors AL-N23 and AL-N26 to AL-N30 of 28.12 MUST give the same text. The test FE-210 runs these vectors in the page (section 32).
- A reader with no `access.write` sees the two fields and the preview in read mode. Then the fields are not active.

### 30a.12c The destinations of a step

A step holds items (22.2). The page shows an item of the type `portal`, `webhook` or `email`, a Discord webhook and a fixed channel as a chip with the name. It shows a destination of a bot as a row.

- A row of a Discord destination has the label of the destination in bold and the bot in grey, as `<label> · via <label of the bot>`. A row of a Telegram destination has the title and the chat type, as `<title> · via <label of the bot>`. The text is the member `label` of the item. The page never reads Discord or Telegram to draw the row of a saved alert. An item with no label shows the id.
- Each row has a test button and a remove button. A chip has a remove button, and a test button for a fixed channel. The button "Add a destination" is under the items of the step. It opens an inline area in the card of the step. The area is not a side panel and not a dialog.
- The area has two parts. Step 1, "Bot", lists the bots by their label and type, then the fixed channels under the heading "Channels". A fixed channel adds at once, as a chip, with no step 2. A block with a lock shows "fixed to <target>" with a lock, and it adds at once as a text item (28.1).
- Step 2 is the picker of the bot: server, category and channel for Discord, or the chat for Telegram (30a.18a). A row of the picker shows "Added" when the step holds the destination, and it cannot be chosen twice. The line "Will add: <label> · via <bot>" shows the pick. "Use this channel" adds the row, and "Cancel" closes the area. The pick is not saved: it is part of the draft until Save.
- The page writes the item as the object `{channel, to, label}`, with the label that the server gave (30.17). It writes `format_version` 2 when the draft has one object item, else 1 (22.8). The author never sees the format.
- A reader with `alert.write` and no `alert.channel.write` sees the bot rows as text. The area does not offer the bots. Step 1 lists the fixed channels only. One line says `Choosing a Discord or Telegram destination needs alert.channel.write.` The page sends no request to the picker routes for this reader. The reader can remove a row, and can edit the other members of the alert.
- A reader with no `access.write` sees the rows as text, with no button.
- A destination can be gone. The row is gone in two cases. In the first case, the picker list that the page read at the open of the alert has no such id. In the second case, the newest failed send of this destination has the class `destination_gone` (30.17, 28.9). The row has a red edge and a line.

  For Discord, the line is "This Discord channel is gone or the bot lost access. Choose another channel."

  For Telegram, the line is "This chat is gone or the bot lost access. Choose another chat."

  The page reads the list only with `alert.channel.write`. It reads `GET /api/channels/{name}/sends` with `result=failed` for the bots of the alert with `channel.notify`. The toolbar has the chip "<n> destination(s) gone". The alert can still be saved, because Hune does not call Discord or Telegram at save. The link "Choose another channel" opens the area at step 2 for the same bot.
- A text item that names a bot breaks 22.2 rule 8. A stored alert can hold it. The row has a red edge, and the problem list shows the error `not_permitted` at the item (30a.13). The author removes the item and adds a destination.
- The test of a row sends `POST /api/channels/{name}/test` (30.17). A destination row sends `{"to": ..., "alert": {...}}` with the draft. This sends the real message with the word TEST, with no free text. A chip of a fixed channel sends the fixed form `{}` (28.10). The test works before the alert is saved.

  The result shows under the row as a chip. The chip says "Delivered to <label>, <age> ago", or it names the refusal with the status, the class and the remote code. While the test runs, it says `Sending a test…`. For `503 server_busy`, it says "Wait <n> s before another test". The button is not active while a test runs.
- A fixed channel with a lock shows the lock and the line "Fixed by the configuration file. The author cannot change it."

### 30a.13 Problems, Required, live validation and the JSON view

1. A change of a text field applies to the draft 300 ms after the last key (10.3a). 1 s after the last change, the page sends `POST /api/alerts/validate` (30.11). This is the delay of `validate_only` in 10.3 and 10.4.
2. A new request aborts the request in flight. The page keeps the last answer until the next answer comes. While the requests fail, a line under the problem count gives the time of the answer on view (30a.21).
3. An item with the code `missing_member` is a Required problem. Any other item is an error. The page shows the item at the place of its pointer, or at the nearest parent that has a place.
4. A field of the options pane has two places: "Required." under the field, or the message and the code. A Required control has a dashed edge in the warning colour. An error control has `aria-invalid`.
5. A card has one list under its row. The Required items of the card make one line "Required: <words>.", with the words of 30a.21. Each error is one line with its message, its code and its pointer.
6. The problem count of the toolbar is a button. A click, or F8, goes to the next problem in the order of the page, and a closed group opens for it. The place flashes one time, except with `prefers-reduced-motion`.
7. "JSON" shows the whole draft in the JSON area of 10.4, as canonical text (22.7). The builder and the JSON view edit one draft. A valid object applies at once, so the view has no "Apply". The way back needs a valid JSON object.
8. The JSON area marks each problem: a wavy line under the member, a mark in the gutter for the line, and a hover card. The hover opens after 400 ms, or 150 ms when a card is open. Escape closes it. F8 moves the caret to the next problem.
9. The page checks the JSON syntax and the duplicate members itself, with the line and the column (10.4). The other problems come from the server.
10. The page shows the message of each item as the server gives it (23.25).
11. A new alert with no folder has one Required problem, with the word "a folder", at the place of the folder. The page then sends no validate request, because 30.10 needs a `uid` or a `folder`.

### 30a.14 The Dry run

The Dry run runs the queries and the expressions of the draft one time on the server (30.12, 24.11). It writes no state and sends no message. It needs `alert.write` and `source.query` on each source (27.12).

1. The button is an icon button in the toolbar. A read-only alert has no button (30a.9), and the server refuses its Dry run (30.10, 33.17). A query whose source is not in `GET api/sources` has no `source.query` (10.3): the tooltip names the source.
2. A click with a JSON syntax error, with a problem, or with a source that has no `source.query` gives a refusal in the result card. The page sends no request. A `403 forbidden` of the server gives the refusal of `source.query`, and 30a.21 gives the text of each other error answer.
3. The body is `{ "uid" or "folder", "document" }` (30.10). `alert/dry_run.js` builds it.
4. The chip of the toolbar gives the last result, and it takes the focus. Its tooltip gives the time and "on an older draft" when the draft changed after the run.
5. The result card starts with the summary: "Result", the state that the run gives and the reason. A run that is not decided also shows its class and its code. It shows the option that the answer names (24.11 rule 8), with its UI word. The state never applies `fire_after`.
6. The table "Condition <ref> per series" has the columns Series, Value and Verdict. The value is the input of the condition with the unit, an arrow, then 0 or 1. The verdict is "In breach" with the level, or "Not in breach".
7. One table for each ref follows, in ref order. Its title has the ref, the words of the ref and its type. Its columns are Series, the value ("Last value" for time series) and, for time series, Points.
8. A table shows 100 rows, then "Show <n> more" adds 100. A Threshold and a comparison of Math show 0 or 1.
9. The chart of the Dry run draws the query that feeds the condition, when it gives time series. It draws 5 series as 30a.7, with the dashed lines of the levels and the key.
10. For a new alert the chart is the chart of the workspace. For a saved alert it is in the result card, and the workspace chart keeps the stored values.
11. The eye of a query (30a.10) removes the query from this chart. The chart draws again from the last answer.
12. A ref with `omitted` (30.12), or with the `result` `failed` or `not_run`, shows the fixed text of 30a.21 in place of its table. The condition table always shows.
13. A query with the frame `table` gives one row for each row of the frame. The text columns make the key, and the number column makes the value. A table of a ref shows its numbers with no unit. Only the condition table shows the unit.

Run query shows the raw result of one query. It runs no expression and no condition. It writes no run record and sends no message (30.12a).

14. The button "Run query" has the play icon and the label (`btn btn--sm`). It is in the header of the SQL area of each query card, after the button Format. A read-only alert has no such button (30a.9), as it has no Dry run.
15. The button needs `alert.write` and `source.query` on the source of its query. A query whose source is not in `GET api/sources` has the button, but it is not active. Its tooltip is "Run query needs source.query on <id>". A click on it sends no request.
16. A click applies the text of the SQL area to the draft. Then it sends `POST /api/alerts/run-query` (30.12a) with the one query of the draft. The body has `uid` for a saved alert or `folder` for a new alert, and never both. `alert/builder_model.js` builds it.
17. The page makes no check of the draft before the click. The server checks the query (30.12a rule 8). A `422 invalid_document` gives its errors at the places of the query: the pointer `/query/<member>` becomes `/queries/<index>/<member>`.
18. The result card is under the two columns, above the result card of the Dry run. Its head has the title "Result", the strip and the tabs "Table" and "Chart". The strip is "<n> rows · <duration> · source <id> · query <ref>, <HH:MM:SS> UTC". The duration is in ms, or in seconds with one decimal from 1 s.
19. The tab "Table" has a sticky header and 50 rows at most. A time is `YYYY-MM-DD HH:MM:SS` in UTC. A number has thousands separators and a number column is at the right. The line under the table says how many rows exist when `row_count` is above the rows that the table shows. Else it says that all rows show (30a.21).
20. The tab "Chart" shows when the frame has a time column, a number column and one row or more. It uses the chart of the Dry run (rule 9): 5 series at most, with the key and "+<n> series", and no level. The text columns make one line for each value, as the long-to-wide of 9.22 does. The unit is the unit of the alert. A line under the chart names the columns that it draws.
21. The line "The query runs with the limits of the source: <rows> rows, <duration>. Dry run checks the conditions on this result." is under the table and under the chart. It takes its numbers from `limits` of the answer. A `limits` that is `null` has no line.
22. A result with `result` equal to `failed` has no table. It shows a red callout. The callout has "Refused: query <ref> failed.", then the line "Source <id> said: <source_message>", or the fixed `reason` when `source_message` is `null`, then the `code`. The head says "Query <ref>, not run". The line "Nothing ran past the source: no condition, no run record, no message." follows.
23. While the query runs, its button is not active and has a spinner and `aria-busy`. The old result stays and is dimmed. With no old result, the card says that the query runs (30a.21). A new answer replaces the old result. A change of the draft, or a draw of the builder, keeps the result and the run.
24. An error answer gives the red callout of 30a.21, in the card. The card then says "Query <ref>, not run". A `422 invalid_document` also shows its problems (rule 17).

### 30a.15 Save, versions, diff, conflicts and drafts

Save is the primary icon button of the toolbar. It is active when the JSON parses, the draft has no problem and the draft differs from the base (or the alert is new). Ctrl+S and Cmd+S do the same.

- The tooltip of Save has lines. The first lines say what Save does, or why it waits, with 3 problems at most and their pointers. The last line gives the rights that the save needs (27.8).
- Save sends at once, with no question and the message `""` (33.19). A move, a restore and each control do the same. A new alert uses `POST /api/alerts` with its folder. A saved alert uses `PUT /api/alerts/{uid}` with `If-Match` and `Idempotency-Key` (10.9).
- After the `201` of a create, the page replaces the address with `#alert=<uid>` (`replaceState`). It removes the draft `hune.alert-draft.v1.new` and shows the workspace of the alert, tab Builder, with the notice of 10.9.
- The page reads each answer with the table of 10.9, with "alert" in place of "dashboard" (30a.21). A `409 conflict` shows the conflict screen of 10.10 in the left column. Its choices are those of 10.10.
- A new folder is made first. Save sends `POST /api/folders` with `{"id", "title"}` (22.17 rule 5), then the create of the alert, or the move of a saved alert. A new folder of a saved alert is a move: Save sends `POST /api/alerts/{uid}/move` with `If-Match` (30.7), then the `PUT` when the document changed too. A failure after the folder was made leaves the folder (30a.12a).
- A save with a destination that is new or changed needs `alert.channel.write` (27.7). The tooltip of Save names it in its last line. The page knows beforehand: `writable` of the bot (30.17) is `false` without the right, so the page never offers a new destination for that bot (30a.12c). A `403 forbidden` at the save names `alert.write` in its member `action` for each refused question (27.19). So the callout lists the rights that the save needs and keeps the draft.
- A control of the alert (Disable, Enable, the switch "Enabled") stays active while the draft has changes. After its `200`, the page writes the new `enabled` into the draft and into its base. The new `etag` becomes the `If-Match` of the next save (30.9). The other changes of the draft stay. So a later Save never sends the old etag and never writes the old `enabled` back.
- "Discard changes" shows when the draft has changes. It asks in place. A new alert then goes back to the alerts page.
- The versions button names the current version. Its menu is a popover under the button, not a dialog. It reads `GET /api/alerts/{uid}/history` in pages of 50, with "Load more" (10.11). With `access.history` = `false` for an alert, the button is not active (30a.21).
- A version row has the number, the kind (22.15), the author, the time and the message, if not empty. The current version has the mark "saved". The actions are Compare, Restore, "Copy the JSON" and the download.
- Restore needs `access.write` and is absent on the current version. It asks in place, then sends `POST /api/alerts/{uid}/restore` (10.11).
- The action Compare shows the diff of 10.15 from the version to the draft in the left column. A bar above it has "Back to the builder". The versions button then says what it compares. A save closes Compare.
- A volume alert has no version in Hune. The toolbar of its builder has the button "Versions" and, next to it, the muted line "File <folder id>/<uid>.alert.json". The menu has the head "File <path>: no version in Hune." and one row "File" with Copy and Download. A read-only PostgreSQL store has no file, so it has no such line.
- The draft is in `localStorage` with the key `hune.alert-draft.v1.<uid>`, and `hune.alert-draft.v1.new` for a new alert. The rules of 10.8 apply: the write delay, the removal, the subject, the notice "Resume", and the two tabs.
- A change of tab keeps the draft. A choice that leaves a workspace with changes asks in the title row. The browser "Back" keeps the draft (10.8).
- Delete asks in place, then sends `DELETE /api/alerts/{uid}` with `If-Match` (10.13). The page then shows the alerts page with a notice.
- The file names are `<uid>.alert.json`, `<uid>-v<n>.alert.json` and `<uid>-draft-<YYYYMMDD-HHmmss>.alert.json` (22.3).

### 30a.16 The tab History

The tab has two cards side by side (2 to 3), or one under the other at 1100 px or less.

- When it opens, the tab reads the first pages of `GET /api/incidents?uid=<uid>&limit=100`, of the history with `limit=50` (30.8) and of `GET /api/silences?uid=<uid>&limit=100`. It reads `GET /api/incidents/{id}` for the 12 newest incidents.
- It reads the documents of the save events on view, and of the version before each (30.8). It sends at most 2 of these reads at a time. An event with no read detail shows its title and its time, and the counts of the filter count the read events. With `access.history` = `false`, the tab reads no version, and the filter "Saves" holds no event.
- The card "Incidents" lists the incidents, newest first. It shows 12 rows, then "Show <n> more". The note gives the kept period, `incident_retention_ms` of the session.
- The columns: Incident (Open or Closed), Kind (the state word and the level), Series or reason, Opened (UTC) and Duration. A row is a button: Enter, Space and a click select it, and the events of the incident get a band.
- Under the table, the messages of the selected incident, else of the open one. The rows of one kind with one `created_at` make one block, and the `opened` rows make one block for each step. A block has its title, its time, its channels and its fixed text of 28.3 as the server gives it (30.15). With `channel.notify`, a channel whose delivery is `failed` has a warning mark in the block, with the delivery text.
- For an open incident with a step that is not due, a last line gives `next_step` of 30.15: the step, its channels and its time. With `stopped_by_silence`, the line says that a silence stops the step.
- The card "Alert events" has a segmented filter: All, Incidents, Silences, Saves and States, each with its count. The note gives the kept period, `transition_retention_ms` of the session.
- An event row: the time, an icon, the title, the code, the text, the details, the author, and the actions of an active silence. The card shows 40 rows, then "Show <n> more".
- The events come from the versions (30.8), the incidents with their transitions and their messages (30.15), the silences (30.16) and `status.last_run` of 30.4. A join and a leave show no event. The state keeps no other change of state as an event (25.15 rule 1).
- The filter "States" holds the version events `enable` and `disable`, and one event "Runs fail" while the runs fail, at `failing_since`. The other version events are in "Saves".
- A save event has details: the channels added and removed, the count of steps and the levels of the Threshold. It also names each changed member among `every`, `fire_after`, `keep_firing_for`, `if_no_data` and `if_error`.

### 30a.17 Silence

A silence needs `access.silence` of the alert, or of the folder for a group card (27.14). An alert of a read-only instance keeps Silence: a silence is state, not a document (25.13).

1. The Silence button of an alert card is a toggle (`aria-pressed`). Off, a click makes one `uid` silence of the length `alerting.quick_silence` (`quick_silence_ms` of the session), with the note "Silenced from the card".
2. On (an active `uid` silence of the alert), a click cancels the active `uid` silences of the alert, the series silences too.
3. The Silence button of a group card makes one `folder` silence of the same length and note. It is on while a `folder` silence of the folder is active, and a click cancels it.
4. In the workspace, Silence opens the inline form under the title row. A second click closes it. One form is open at a time, and it keeps its values when the page draws again.
5. The form has three fields. When it opens, the page reads `GET /api/alerts/{uid}/values` with `max_series` = `MAX_VALUE_SERIES` and `max_points` = 1. Series lists "Each series", then these keys in byte order, then a row that is not active when `more` is above 0. Until lists 8 lengths up to `max_silence_ms`, with the end time. Note takes 1 to 500 characters.
6. A line under the fields counts the open series that the silence covers, and names them. For "Each series", it reads `members_open` and `members` of each open incident (30.4). The member `run` of an `error` incident shows as "the Error incident". For one key, the page reads `GET /api/incidents/{id}` of the `firing` incident one time. It counts 1 when the read lists the key as a member that did not leave, else 0. When `members_open` is above `MAX_INCIDENT_MEMBERS` and the read does not list the key, the count is not known.
7. "Silence" sends `POST /api/silences` (30.16). An empty note shows its error and sends nothing. Escape and "Cancel" close the form and give the focus back to Silence. 30a.21 gives the text of each error answer.
8. An active silence shows in the events (30a.16) with "Cancel". The cancel asks in place, then sends `DELETE /api/silences/{id}`.
9. A silenced alert has a muted-bell icon after its state word, from `status.silenced` (30.4). With only a `folder` silence, the card button is not active: the group card cancels the silence.

### 30a.18 Settings: Bots and Channels

The pages show the named channels of `hune.hcl` (28.1). They never read or write the file, they never show a secret, and they never ask for a token. A reader sees only the channels with `channel.notify` (27.14). The word on the page is "Bot" for a bot and "Channel" for a fixed channel. The page never says "Access" (28.1). The pages have no side panel, no drawer and no mark for a read-only instance (D195).

- `#channels` has the `h1` "Settings" and the coverage line. Then come the section "Bots", the section "Channels", the names that the reader cannot see, the card "Coverage of the groups" and the card "Warnings".
- A channel can post when its last send in the kept rows was delivered. It cannot post when this send failed. A channel with no kept send is not checked yet: a neutral state, not an error. The page reads `last_send` of `GET /api/channels` (30.17). While the member `alerting` of the answer tells that the state is not readable, each state is unknown.
- The coverage, "Used by", the filter Channel and the warnings read the items of each step of `notify`, a text item and a destination alike. A critical alert has a level with the severity `critical`. A destination counts for its bot.
- The coverage line is green when each enabled critical alert notifies a channel that can post. It is an error callout when a critical alert notifies only channels that cannot post or that `hune.hcl` does not have. Else it is a neutral callout that counts the critical alerts that reach only channels that are not checked yet.
- The section "Bots" has the line "A bot token that Hune can use. The operator sets it in the configuration file. The author chooses the destination in each alert." It lists the items with `role` = `bot`. The table has the columns Bot (name, type word and label), Status, "Used by", "Last send" and "Open". A row has no test button, because a test needs a destination.
- The column Status has one badge and one short text from `last_send`: `Ready` when the last send was delivered, `Error` with the detail when it failed, and a neutral `Not checked yet` when no send is kept. The list makes no request to Discord or Telegram, so it never shows a server count or a bot name. The column "Used by" has "<n> alerts · <m> destinations" from `used_by_alerts` and `used_by_destinations` of 30.17, or "No alert".
- With no bot in the file, the section shows the line "No bot yet. A bot is the name of a bot token that Hune can use. The operator adds it to the configuration file." and a block to copy, with a Copy button. The block is the example of 29.11 for a bot. The page has no button "Add a channel": the page cannot write the file.
- The section "Channels" has the line "A channel has a fixed target. The URL or the address in the configuration file sets it." It lists the items with `role` = `fixed`, as a table: Channel (mark, name, type and label), "Used by" (the groups with their counts), "Last send", and "Open". A narrow list shows each row as a card with the title of each cell (30a.20). A row has a test button.
- The coverage table has one row for each group and one column for each channel, with the count of the alerts that notify it. The last column says how many critical alerts reach no channel. A cell and a column head have the tooltip of 30a.21 with the reason.
- A warning names one of three faults. A `notify` names a channel that `hune.hcl` does not have, so the alert does not run (22.5). The last sends of a channel failed (`failed_in_a_row` of 30.17). No alert notifies a channel.

`#channel=<name>` for a fixed channel has the title row (the type, the label, "Send a test"). It also has the card "Used by" and the card "Delivery". "Send a test" sends the fixed form `{}` of 28.10. Its result shows in the title row only, until the page closes. A fixed channel of the type `telegram` or `discord` with a lock also has the state line. The state line is under the title row, with one badge and one short text, and it has `role="status"`. For a lock, the text is "Messages go to the target that the configuration file sets."

A Discord webhook has the text "Webhook set by the configuration file."

`#channel=<name>` for a bot has the title row (the name, the type word and the label) and the state line. It also has the cards "Used by", "Delivery" and "Test". It has no card "Destination" and no selector, because the bot names no destination (D189).

- The state line has a badge `Ready`, `Not set`, `Error` or `Unknown`. With `writable` = `true`, the page reads `GET /api/channels/{name}/targets` one time when the page opens, and it reads again only at "Reload the list" and "Retry". The refresh of the page never reads it, because two reads need a minimum time between them (30.21).
- `Ready` has the text "The bot is in <n> servers. <u> of <t> channels can take a message." for Discord, from the answer (28.7 rule 15). The count `<t>` is the kept channels plus `hidden`. For Telegram, it has "The bot is @<name>. It can post in <u> of the <t> chats that it saw in 24 hours." The name comes from the member `bot` of the answer. Without `writable`, the text comes from `last_send` only, and the page shows no count.
- `Not set` has the text of the empty state of the picker (30a.18a). `Error` has the sentence for the failure: "Discord refused the bot token (401).", with the class, the status and the remote code. `Unknown` is for a state database that does not answer (30a.19).
- "Used by" lists each destination in use, with its alerts as links. A Discord row shows the label as a path, `<server> › <category> › #<channel>`. A Telegram row shows the title. The row says "<n> alert(s):" and the titles. The card has the heading "<m> destinations · <n> alerts". The data is the member `used_by` of 30.17, which holds only the alerts that the reader can read.

  A line at the end says "A rename of the bot in the file breaks these alerts."
- "Delivery" has the last send, a strip of the last 20 sends (sent, failed, not sent, no row), the counts, and the table "Last failures". The strip reads `GET /api/channels/{name}/sends` with `limit=20`, and the table reads it with `result=failed` and `limit=10` (30.17). The status `suppressed` or `cancelled` of an item shows as "not sent". A cell shows the uid, and the title only when the answer gives it (27.12). A row shows the destination label of the item.
- "Test" has the button "Send a test" and a note. The note says "Send the fixed TEST text to a destination that you choose now. Needs channel.notify. The picker needs alert.channel.write."

  The button opens an inline area in the card. The area has the picker of the bot (30a.18a) and the line "The test goes to: <label>". The button "Send test to <name>" sends `POST /api/channels/{name}/test` with `{"to": "<id>"}` (28.10). The button "Cancel" closes the area. The pick is for this test only, and nothing is saved.
- The result of a test shows next to the button until the page draws again. It is one of three texts. The text is "Delivered to <label>, <age> ago". Or it is "Test failed: status <status>, class <class>" with the remote code. Or it is "Wait <n> s before another test" for `503 server_busy`. The button is not active while a test runs.
- With `writable` = `false`, the button "Send a test" is off with `aria-disabled="true"` and the reason at its left (`aria-describedby`). The reason is `Choosing a destination needs alert.channel.write`. A click sends nothing.

### 30a.18a The pickers

A picker is an inline area. It is in the card "Test" of the page of a bot (30a.18) and in the area "Add a destination" of a step (30a.12c). It never opens as a side panel or a dialog. Its names come from Discord and Telegram, so the page sets them with `textContent` only (9.1). The Discord and Telegram palettes show inside a picker only.

- The head has the title ("Server, category and channel" or "Chat") and the time of the read ("Read from Discord 12 s ago"). It also has the button "Reload the list". The button is always present. The picker reads `GET /api/channels/{name}/targets` when it opens, and again at the button. A `503 server_busy` shows "Wait <n> s" at the button.
- The Discord picker has a rail of the servers, in the order of the answer (28.7 rule 16). A server shows its initials and, in the list head, "<u> of <t> usable". Below the rail are the loose channels first, then the categories. A category opens and closes. A channel row shows `#<name>`, with the tag "Announcement" for the type 5. Under 400 px the rail is a select of the servers above the list.
- The filter box matches the channel name only, with no case. A first `#` does not count. A category with no match leaves the list. The same name in two servers shows in the two servers.
- The Telegram picker is one list of the chats in the order of the answer: the title, then the id (28.6 rule 16). A row shows the initials, the title and the type word. The type word is "Channel", "Group", "Supergroup" or "Private chat". A row also shows `@<username>` when the chat has one, else the id. A chat with `can_post` = `false` shows the reason and cannot be chosen.

  The head has "Chats seen in the last 24 hours" and "<u> of <t> can post". The note says "Telegram lists only the chats where the bot got an event in the last 24 hours. Chat not in the list? Find it by @name or id."
- The button "Find a chat by @name or id" opens a text field and a button "Find". The page sends `GET /api/channels/{name}/targets/find?q=<text>` (30.17). The result shows as a row with the same form, at the top of the list. A `404 chat_not_found` shows "No chat found for <text>."
- A row can be Selected or Added. The chosen option has the selected fill and a check mark. A row that the step already holds shows "Added" and cannot be picked.
- The keys: Down or Up on the filter box opens the first option. Down in the filter box goes to the first option, and Up on the first option goes back to the filter box. Home and End go to the first and to the last option.

  Enter or Space on an option picks it. Enter in the filter box picks the first option that shows. Escape closes the area and gives the focus back to its button. Tab leaves the area.
- The empty states and the errors are one row in the place of the list. Each has the button "Reload the list" or "Retry":
  - the bot is in no server (`empty` = `no_guilds`): "The bot is in no server. Invite the bot with the scope bot, then reload.";
  - the bot is in servers and cannot send (`empty` = `no_channel`): "<n> servers, no usable channel. The bot cannot send. No text or announcement channel where the bot has View Channel and Send Messages. Give these rights in a channel, then reload.";
  - Telegram shows no chat (`empty` = `no_updates`): "No chat seen in the last 24 hours. Send a message in the chat, then reload. Or find the chat by @name or id.";
  - Telegram cannot read the updates (`updates_unavailable`): "Telegram gives no list for this bot: it has a webhook, or another program reads its updates. Find the chat by @name or id.";
  - the service refuses the token (`channel_failed` with the status 401): "Discord refused the bot token (401). Ask the operator to check the token of the block in the configuration file. Hune does not show the token.";
  - another failure of the read: "Cannot load the list", with the class, the status and the code; `server_busy` and `alerting_unavailable` give a warning, and the network gives "Hune cannot reach Discord";
  - the list is too large (`too_large`): "The list is too large to read.";
  - a block with a lock (`409 target_fixed`): the page makes no read, because `locked` is `true`.
- When the picker list is long, the area scrolls inside. A menu that is open holds the draw of the page, and the page draws again when the menu closes.

### 30a.19 Access marks, banners and read-only alerts

The flags of each list item (27.14) decide which controls show. The server checks each request, so an absent control is only a display rule.

| Reader | The page |
|---|---|
| `alert.read` only | A note "View only" on the alerts page. No "New alert", "Add alert", Rename, Delete or Save. Silence and Disable or Enable are dimmed on a card. The builder is in read mode, with no Dry run (30a.9). |
| No `channel.notify` on a channel | No row and no page. A mark of this channel has the generic icon. |
| `alert.write` and no `alert.channel.write` | A bot row shows as text. The area "Add a destination" offers the fixed channels only, with one line that names the missing right (30a.12c). |
| No `source.query` on a source | The Dry run is refused (30a.14). Save asks the right at save (27.8). |
| An item with `read_only` equal to `true` | No lock, no badge and no Disable on the card. No Delete and no Save. Silence stays. The builder toolbar has the line "File <folder id>/<uid>.alert.json" on a volume (30a.15). |
| A file with `storage.read_only = true` | Each alert is a read-only alert, and no folder has `access.write` (27.15a). The page has no "New alert" and no "Add alert". Each group has Silence only. The builder has no Dry run (30a.9). The header has no badge for the read-only instance. |

- The state database does not answer: the page shows the banner of 30a.21 and the word `Unknown`. It shows no chart (the empty state of a panel), no band, and the runs line of 30a.21. The data is the member `alerting` of the list answer (30.4).
- No pod leads: the banner of 30a.21. The cards show the last run and "no run while no pod leads".
- The banner is above the page and above a workspace, for each reader (`role="alert"`).

### 30a.20 Narrow screens and accessibility

| Width | Change |
|---|---|
| 1500 px or more | The open group shows 3 cards in a row. |
| 900 px to 1499 px | 2 cards in a row. |
| Under 900 px | 1 card in a row. |
| 1100 px or less | The group card puts its chart under its text. The builder and the tab History have one column. |
| 699 px or less | The title row of the workspace scrolls with the page. An event row has two columns. |
| Band of 1000 px or less | A row has two lines. The column titles "Series in breach, or reason" and "Channels" hide for the eye only. |
| Band of 560 px or less | A row is a small card: the alert, the state and the series, then the level, the age and the channels. |
| Card of 520 px or less | Silence and Disable show their icon only. Their names stay, and Disable gets its tooltip. |
| Legend of 400 px or less | The column Last run hides for the eye only. |
| List of channels of 1140 px or less | Each row is a card with the titles of its cells. One column at 520 px or less. |

- The page has no horizontal scroll at 390 px. A table in a card scrolls inside the card. Each target is 24 × 24 px or more.
- The pages meet the level AA of WCAG version 2.2 (9.26). The browser tests run axe-core in both themes on the alerts page, the workspace (Builder, JSON, History), a new alert, `#channels` and a channel page. They accept zero violations.
- Colour is never the only sign: the state word, the level word, "in breach" and the words of the regions carry the state. A strip has `role="img"` and the name of 30a.21.
- The band, the legend and the list of the channels are tables (`role="table"`, `columnheader`). A column title that hides for the eye stays for the screen reader.
- The keys are those of the selector and the menus (9.6, 9.7). The tabs take the arrows, Home and End. The builder takes F8. Escape closes, in this order, the hover, a menu, the form of a silence, a rename and a confirmation.
- An element whose tooltip holds data takes the focus, or its accessible name holds the tooltip text. The tooltip shows on focus and on a tap, and Escape or a second tap hides it. The lane and the strip take the arrow keys, from one bar or segment to the next.
- After a draw, the focus goes back to the same control. After an add, it goes to the first control of the new item: Source, the select of the kind, Severity, After, or the select "Add a channel…". After a removal, it goes to the "Add" button of the same kind, or to the select of the step for a channel.
- The notices, the problem lists, the result of Run query and the result of the Dry run use `aria-live="polite"`.
- Budget (9.30): `alert/page.js` and its static closure, with the chart engine, are 626 KB at most (641,024 bytes). This is the measure plus 4 KiB, rounded up to a whole KiB. The editor modules are not in the measure.
- The root row "Alerts" of the selector of the dashboards (9.6) is code of the dashboard page. Its bytes count in the measure of that page, and a reviewed change raises its limit (9.30).
- A chart draws when its card comes within one window height. The charts in view share one y gutter, the widest tick label, as `axis_width` (9.24). The page of 16 alerts in 4 groups draws in 300 ms or less after the list answer.
- The page sends at most 4 reads of values, runs or folder values at a time (30.14). After `503 server_busy`, it waits for `Retry-After` and sends the read one more time.
- A list of the pages shows its first rows only, and a button of 30a.21 shows the next rows. The band shows 10 rows, the Incidents card 12 and the events 40. A table of the Dry run shows 100 rows, a table of Run query 50 rows, and the versions menu 50.

### 30a.21 The UI table

A text in angle brackets is a variable part. An age is "<n> s", "<n> min", "<n> h" or "<n> d", rounded (FE-205). A time is `MM-DD HH:MM` or `HH:MM` in UTC. A kept period is "<n> days", else an age. A row can hold several elements of one part of the page.

| Element | Text | Rule | Source |
|---|---|---|---|
| **Page and header** | | | |
| `h1` of the alerts page | "Alerts" | Hidden for the eye while the selector shows the whole name (9.6). | 30a.3 |
| Selector | "Alerts" / "New alert" / "Settings" / "<channel name>" | Bell icon (the alerts page and a workspace); plus icon; settings icon or the icon of the type. List name "Alerts" or "Settings". | 30a.3 |
| Selector of the dashboards | "Alerts" | A root row with the bell icon, after the rows of the dashboards, while the session has `alerting.enabled` = `true`. A choice opens `alerts`. | 9.6, 30a.3 |
| Selector search | placeholder "Search alerts" / "Search channels" + "No match" | Name "Search the alerts" / "Search the channels". 100 bytes. "No match" is a row that is not active. | 30a.3 |
| Way back | "Back to the alerts" / "Back to the settings" | Name and tooltip of the arrow. | 30a.3 |
| Primary button, menu item | "New alert" / "Settings" | "New alert" opens `#new`. "Settings" is the item of "More actions" and opens `#channels`. | 30a.3 |
| "More actions" | "More actions" / "<n> channel(s) need(s) attention" | Tooltip and hidden name. A dot with the second text. | 30a.3 |
| Time control | The texts of 9.9 | The zone is UTC. The footer is "UTC (UTC+00:00)". | 9.9 |
| Unknown hash, alerting off | "This alert does not exist, or you cannot see it." / "This channel does not exist, or you cannot see it." / "Alerting is off on this server." | Notices of level `info`. The third text is the full page of 9.6 when the session has `alerting.enabled` = `false`. | 30a.2 |
| **Band of open incidents** | | | |
| Chip | "Open incidents" · "<n>" · tooltip "<n> critical, <n> warning, <n> info" | Toggle of the band in the filter row, `aria-expanded`, `aria-controls`. Error badge. Levels with a count of 0 are absent from the tooltip. | 30a.4 |
| Head | Column titles "Severity", "Alert (group)", "State", "Series in breach, or reason", "Open since", "Channels" | Table name "Open incidents". `columnheader`. | 30a.4 |
| Row | "<level>" · "<title>" "<group>" · "Firing"/"Error" · series or reason · "<age>" "since <HH:MM>" · marks | Link title "Open <title>". The group in small capitals. Series "<key> <value with unit> <level>" ... "and <n> more": 3 members; the key `""` shows "(no labels)". | 30a.4 |
| Foot, no open incident | "Show all <n>" / "Show the first 10" / "No open incident." "The last one, <title>, closed at <HH:MM> (<age> ago)." | The foot with more than 10 rows. The second sentence when a closed incident exists. | 30a.4 |
| **Filters** | | | |
| Search | placeholder "Search title or uid" | Name "Search the alerts by title or uid". 100 bytes. | 30a.5 |
| Selectors | "State", "Group", "Channel" / "<value>" / "<Name>: <n>" · values of State "Firing", "Error", "OK", "Disabled", "Unknown" | Placeholder, one value, or the count of values. Name "Filter by state" and so on; listbox name "State", "Group" or "Channel". A value has a dot and a count; `OK` has no count; `Unknown` only while the alert state database does not answer. | 30a.5 |
| Total, no alert | "<n> alerts" / "<k> of <n> alerts" / "No alert yet." / "No alert is visible to you." | The second text with a filter. The last text in mode `authzen` (9.7). | 30a.5 |
| Empty state | "No alert matches this filter" / "No alert matches these <n> filters" + "Without <chip>, 1 alert matches: <title>, which is <state word>." / "Without <chip>, <n> alerts match." + "Remove <chip>", "Clear the filters" | The hint names the filter with the fewest matches. Chips "Text = <v>", "State = <v>", "Group = <v>", "Channel = <v>". | 30a.5 |
| **Group cards** | | | |
| Counts | "<n>/<total> Firing", "<n>/<total> Error", "<n>/<total> Disabled", "<n>/<total> Unknown", "<n>/<total> Silenced" / dot "All alerts OK" | Tooltip "<n> of <total> alerts firing", "... in error", "... disabled", "... unknown". The dot has the name and the tooltip "All alerts OK". | 30a.6 |
| Actions, rename | "Add alert", "Rename the group" · input, "Save", "Cancel" + notice "The group <old> is now <new>." | Rename is an icon button with `access.rename`, name "Rename the group <title>". Input name "New name of the group <title>". Errors "Give a name.", "A group has this name.". | 30a.6 |
| Silence | "Silence" / "Unsilence" + notices "<group> silenced until <HH:MM> UTC." / "1 silence of <group> cancelled." | Tooltip "Silence the group for <length>. Options: open an alert." / "Cancel the silence of the group". | 30a.17 |
| Disable, Enable | "Disable" / "Enable" + notices "Each alert of the group is disabled: one version for each alert." / "... is enabled: ..." | "Disable" while an alert of the group is enabled. | 30a.6 |
| Chart | "Chart: relative to limit" / "Chart: Firing or Error count" + series "Alerts that fire or are in error" + "+<n> alerts" + annotations "Firing", "Error" | Tooltips "Each line: the worst series of an alert divided by the value of its lowest level. 1× is the first level of each alert." / "The number of alerts of the group that fire or are in error." / "Not drawn: <n> more alerts of the group" (`more` of 30.14). Annotation text: the titles of the alerts. | 30a.6 |
| Legend | "Alert", "State", "In breach", "Last run" · "<title>" · state and level · "<k>/<n>" or "-" · "<age> ago" or "-" | Tooltip of In breach "Series in breach at the last run, of all series". Name "Alerts of the group <title>". "-" for a disabled, unknown, error or not scheduled alert, and for no run. | 30a.6 |
| **Alert cards** | | | |
| Title, state words | "<title>" · "OK", "Firing", "Error", "Disabled", "Unknown" | The title is a link with the title "Open <title>". 30a.7 rule 1 gives the state word (25.16). | 30a.7 |
| Silenced mark | muted-bell icon | After the state word. Name "Silenced until <HH:MM> UTC", the latest end of `status.silenced`. | 30a.17 |
| Level and series words | "info", "warning", "critical" · "<k> of <n> series in breach" | Dot of the severity. The series words are in the workspace only (30a.8). | 30a.7 |
| Lines | "Back to normal. Clears in <age>." / "In breach. Fires in <age>." / "Last run failed <age> ago: <line text>." | Tooltips "Keeps firing for <age> after the last breach. The series are back to normal since <age>." / "Fires after <age> of breach. In breach since <age>." / "If the run fails: Keep the last state. The runs fail since <HH:MM> (<age>)." or, for no data, "If there is no data: Keep the last state. The runs have no data since <HH:MM> (<age>)." The line text comes from 24.12, for example "query A timed out". | 25.16 |
| Escalation line | "Step <k> of <n> sent <age> ago; next in <age>." / "...; a silence stops step <m>." / "Step <k> of <n> skipped (silenced) <age> ago..." | 2 steps or more. The second form when `stopped_by_silence` is `true` (30.4). Tooltip, one line for each step: "Step <k>, after <after>: <channels> (sent at <HH:MM>)" / "(not sent yet)" / "(skipped: silenced)". | 25.16 |
| Channel marks | tooltip "<name>: step <k>, after <after>[, not sent yet]" / "<name>: step <k>, after <after> (not in hune.hcl)" / "<name>: you have no channel.notify on it" | Dashed while not sent yet; a dashed warning mark for a name not in `hune.hcl`; the generic icon for a hidden channel. Group name "Channels of <title>". | 30a.7 |
| Type words and icons | "Telegram", "Discord", "Portal", "Webhook", "Email" | Icons `send`, `message`, `shield-check`, `link`, `mail`. A name not in `hune.hcl`: `warning`. A hidden channel: the generic icon. | 28.1 |
| Facts | "<value> highest" / "lowest" / "worst" / "now" · "<severity> <op> <v>, ..." · "for <age>" / "disabled for <age>" / "disabled" | "now" for one series. Op words "above", "below", "within <a> and <b>", "outside <a> and <b>". "disabled" with no age when `since` is `null` (30.4). Error: "<reason>" · "for <age>". Volume alert: "· file <path>", the path of 30a.19. | 30a.7 |
| Runs line | "<age> ago · next in <age>" / "<age> ago, error, <code>" / "no run yet" / "no run" (disabled) / "not scheduled" / "<age> ago · no run while no pod leads" / "runs unknown" + facts "no state since <HH:MM>" | Tooltip "Last run <age> ago. Next run in <age>. Every <every>." The second form after a failed run. "not scheduled": a class C fault (22.5). The form "no run" is for a disabled alert. The last two forms while no pod leads and while the alert state database does not answer (30a.19). | 30a.7 |
| More series | "+<n> series" | In the key of the workspace only (30a.8). Tooltip "Not drawn: <n> more series of the period". `<n>` is `more` of 30.14. | 30a.8 |
| Silence toggle | "Silence" / "Unsilence" + notices "<title> silenced until <HH:MM> UTC." / "<n> silence(s) of <title> cancelled." | Tooltip "Silence for <length>. Options: open the alert." / "Cancel the active silences". With a folder silence only: not active, tooltip "Silenced by the group: Unsilence on the group card.". | 30a.17 |
| Disable, Enable | "Disable" / "Enable" | Icon only on a narrow card, with the tooltip. | 30a.7 |
| Read-only marks | pencil or lock (card), for a reader with no `alert.write` only | Pencil tooltip "Edit the alert". Lock tooltip "Read only: needs alert.write". A read-only alert has no mark, no badge and no Disable button. | 30a.7 |
| Regions | "Silenced", "Disabled", "No run yet" | Hatch and word. The word shows when it fits. | 30a.8 |
| **Workspace title row and chart** | | | |
| `h1`, reason | "<title>" / "New alert" · "<reason>" | The `h1` of a saved alert is the first item of the title row, and its tooltip is the whole title. The reason of an `error` incident, or of a class C fault (22.5). For a class S fault, the text "The stored document is not valid" (24.12). | 30a.8 |
| Delete, leave | "Delete" → "Confirm delete", "Cancel" · "The changes are not saved." / "The new alert is not saved." + "Discard and leave", "Stay" | Inline in the title row. | 30a.15 |
| Chart title and note | "Value of <input>, input of <condition>" + "every <every> · <period in lower case>" | | 30a.8 |
| Facts | "Highest now" / "Lowest now" / "Now" + "<value>" + "<k> of <n> series in breach" or the level words · "<state word> for" + "<age>" + "since <MM-DD HH:MM> UTC" · "Next run" + "in <age>" / "none" / "no pod leads" | Error: "no value" + the reason. Sub of "Next run": "last run decided, <age> ago, <duration>" / "last run failed, ..." / "not scheduled: a check of the configuration fails" / "no run while the alert is disabled". | 30a.8 |
| Strip | segment tooltip "<word>, <MM-DD HH:MM> to <MM-DD HH:MM>" | Words "OK", "Firing", "Error", "Silenced", "Disabled", "No run yet". Strip name "<title>: states over the period". | 30a.8 |
| Lane | "No run in the period." / "No run in the period: the alert is disabled." / "...: the alert is not scheduled." | Name "<n> runs in the period: the height is the duration". Tooltip of one run "<HH:MM:SS> UTC" "<duration> · decided" or "failed (<code>)" ["Slow: more than half of <max>."] ["The last run."]; of a slice "<n> runs, <HH:MM> to <HH:MM> UTC" "longest <d>, median <d>" "<outcome> · <k> slow". | 30a.8 |
| Key | Column at the left: "Levels" + "<severity> <op words>" · "States" + "Firing", "Error", "Silenced", "Disabled", "No run yet". Row under the strip: "<key>" ["in breach, <level>"], "+<n> series". Row under the lane: "runs (height: duration)", "failed run", "slow" | The mark "failed run" is red. Tooltip of "+<n>": "Not drawn: the chart draws 5 series". Of "slow": "More than half of alerting.max_evaluation_time (<max>)". | 30a.8 |
| New alert chart | "Values" "the Dry run shows the series here" / "No values yet" | After a Dry run: the chart title and "Dry run at <HH:MM:SS> UTC, not stored". | 30a.14 |
| **Builder layout and actions** | | | |
| Tabs | "Builder", "History" + "<n> open" | Tablist name "Alert". History of a new alert: tooltip "No history yet: the alert is not saved". | 30a.9 |
| Toolbar | Versions, count, chip, draft state, "Discard changes", "JSON", Dry run, Save · "Fix the JSON first: line <L>:<C>." / "The JSON must be an object." | Name "Builder tools" for the bar. `aria-pressed`. The errors of the switch show under the bar. | 30a.13 |
| Problem count, draft state | "<n> error(s)", "<n> required" · "Not saved yet" / "Unsaved changes" / "No changes" | Tooltip "Next problem (F8)". The state has `role="status"`. | 30a.13 |
| Discard | "Discard changes" → "Discard the changes?" / "Discard the new alert?" + "Discard", "Keep" | Inline. Notice "The changes are discarded." | 30a.15 |
| Save | icon, name "Save" | Primary. Group name "Dry run and Save". Tooltip "Save: writes a new version" / "No change to save" / "Fix the <n> problem(s) first:" + "<pointer> <message or required>" / "Fix the JSON first: line <L>:<C> <message>". Last line "The save needs: alert.write on the group <folder>, source.query on <ids>, channel.notify on <names>." | 30a.15 |
| Dry run | icon, name "Dry run" | Tooltip "Dry run: runs the queries and the expressions once on the server. Nothing is stored or sent." / "Dry run needs alert.write and source.query" / "Refused: no source.query on <ids>". | 30a.14 |
| **Query cards** | | | |
| Section, add | "Queries" "<n> of 8" · "Add query" · notices "Query <ref> removed." / "Expression <ref> removed." | "Add query": `aria-disabled` and tooltip "8 queries at most", notice "An alert has 8 queries at most.". Notices of level `info`. | 30a.10 |
| Card | name "Query <ref>" · head "<Kind> · time series" / "numbers" / "type unknown" | Row name "Settings of query <ref>". | 30a.10 |
| Eye, delete | name "Hide query <ref> in the chart of the Dry run" / "Show ..." · name "Delete query <ref>" | Tooltips "Hide it from the chart" / "Show it in the chart", and "Delete" (10.3). | 30a.10 |
| Source | "Choose a source", "<Label> (<Kind>, <state>)", "<id> (not available to you)" | Label for the screen reader. | 10.3 |
| Format, instant | "Table", "Time series" · "Instant" | Name "Format of query <ref>". Title of Instant "Run an instant query: one value for each series at the end of the range." | 30a.10 |
| Table hint | "A table query gives numbers. Threshold reads it directly. Reduce and Resample need a time series." | Under the row, for the Format "Table" only. | 30a.10 |
| Name, min interval | "Name" · "Min interval" | 16 characters, errors of 10.3. Placeholder `1ms`, title of 10.3. | 10.3 |
| Range, shift | "Range" · "Shift" | Placeholder `now-10m`. Titles "The range of the query: now-10m, now/d" / "Empty: no shift. Or a time shift such as 1d." Errors of "Relative time" and "Time shift" (10.3). | 30a.10 |
| Max points | "Max points" | No placeholder. Title "Mandatory: 1 to 10000". Error "Use a whole number from 1 to 10000." | 30a.10 |
| SQL area | name "Query <ref>: SQL" / "PromQL" / "JSON query" | The header of 10.3g: the word, the status chip, and the button "Format SQL (Ctrl+Shift+F)". The drag grip "Resize the editor". | 10.3 |
| Run query | icon and label "Run query" · tooltip "Run query: runs this query on its source and shows the rows. No condition, no run record, no message." / "Run query needs source.query on <id>" | In the header of the SQL area, after Format. Hook `alert-run-query`. Not active: `aria-disabled`, and the name is the tooltip with a full stop. While it runs: `aria-busy` and a spinner in place of the play icon. A read-only alert has no button. | 30a.14 |
| **Expression cards** | | | |
| Section | "Expressions" "<n> of 16" / "No expression. Add a Threshold: it is the condition." | Second text with no expression. | 30a.11 |
| Add row | "Add" + "Reduce", "Math", "Resample", "Threshold" | Group name "Add an expression". Tooltips "16 expressions at most", "One Threshold: the condition". Notices "An alert has 16 expressions at most." / "An alert has one Threshold: its condition." | 30a.11 |
| Kind select | "Choose a type" / "Reduce", "Math", "Resample", "Threshold" | Label "Type of <ref>" for the screen reader. Card name "Expression <ref>", row name "Settings of expression <ref>". | 30a.11 |
| Condition radio, remove | "Alert condition" · name "Remove expression <ref>" | Not active: tooltip "Only the Threshold can be the condition: its levels give the severity." Name "Alert condition: <ref>[, not possible: not a Threshold]". Tooltip of Remove "Remove". | 30a.11 |
| Input, function, mode, window | "Input" / "Choose" / "<ref> (not earlier)" · "Function" / "Choose" / "Last", "Mean", "Min", "Max", "Total", "Count" · "Strict", "Drop non-numeric" · "Window" | Function of Reduce and Resample (23.14). Name "Mode of <ref>". Window placeholder `5m` (23.18). | 30a.11 |
| Math | "Math" + help "Earlier refs: $A $B." or "Earlier refs: none." "Operators: + - * / % ** < > <= >= == != && \|\| !. Functions: abs ceil floor round log is_nan is_inf is_null is_number." | Placeholder `$A > 120 && $B == 1`. 1,024 bytes. The help is the `aria-describedby` of the field. | 23.16 |
| Level row | "<k>" · "Severity" / "info", "warning", "critical" · "Choose" / "is above", "is below", "is within range", "is outside range" · "Value" or "From", "To" | Names "Level <k>", "Level <k>: severity", "Level <k>: operator". Group "Levels of <ref>". | 23.19 |
| Levels: remove, add | name "Remove level <k>" · "Add level" + "From the lowest severity to the highest: info, warning, critical." | Tooltip "Remove the level", notice "Level <k> removed.". "Add level" has `aria-disabled` at 3 levels: tooltip and notice "Each severity has a level." | 30a.11 |
| **Options pane** | | | |
| Groups | "Alert", "Evaluation", "Failures", "Notify" | Badge "<n> error(s)" or "<n> required". Name "Options". | 30a.12 |
| Alert fields | "Title" · "Uid" + "Fixed after the save" · "Folder" / "Write a name or choose a folder" · "Unit" + "The chart, the Dry run, the messages" | Title of 128 characters (22.2). The field Folder is a text field with suggestions (30a.12a). Uid for a new alert only. Unit is the field of 10.3. | 30a.12 |
| Every | "Every" + "<min interval> to 7d" | Placeholder `1m`. | 30a.12 |
| Fire after, Keep firing for | "Fire after" · "None" / "After" · "None: fires at the first breach." / "Keep firing for" · "None" / "For" · "None: clears at the first clear run." | Placeholder `5m`. | 30a.12 |
| Failures | "If there is no data", "If the run fails" / "Choose…" + help "Show Error": "Opens the Error incident of the alert." "Fire": "Counts as a breach of the series." "Count as OK": "Counts as clear: a firing series can recover." "Keep the last state": "Changes nothing. The card says that the last run failed." | Values "Show Error", "Fire", "Count as OK", "Keep the last state". The help is a list of 4 items. | 24.7 |
| Enabled | "Enabled" · "On" / "Off" | A new alert. A saved alert: a switch "Enabled" that sends the control route (30a.15). | 30a.12 |
| Escalation | "Escalation" · "Step <k>" · "After" · "Add step" | Placeholder `0m` for step 1, `15m` after. Group name "Step <k>"; field name "Step <k>: after". "Add step": tooltip "4 steps at most", notice "The escalation has 4 steps at most.". | 30a.12 |
| Remove a step | name "Remove step <k>" | Tooltip "Remove the step". Notice "Step <k> removed." | 30a.12 |
| Items of a step | row "<label> · via <bot>" · chip "<name>" + name "Remove <label> from step <k>" · "Add a destination" | Test button name "Send a test to <label>". A step with 8 items: tooltip "8 items at most", notice "A step has 8 items at most.". List name "Items of step <k>". Warning mark tooltip "The last send failed: <detail>". | 30a.12c |
| Add a destination | "1 Bot" · "Bots" · "Channels" · "Adds at once" · "Locked" · "2 Server, category and channel" / "2 Chat" · "Will add: <label> · via <bot>" · "Use this channel" / "Use this block", "Cancel" | The area has the name "Add a destination to step <k>". A bot with `writable` = `false` shows "Locked" and the line "Choosing a Discord or Telegram destination needs alert.channel.write.". A block with a lock shows "fixed to <target>". | 30a.12c |
| Destination states | "This Discord channel is gone or the bot lost access. Choose another channel." / "This chat is gone or the bot lost access. Choose another chat." · "Choose another channel" · chip "<n> destination(s) gone" | The row has a red edge. The chip is in the toolbar. | 30a.12c |
| Row test | "Delivered to <label>, <age> ago" / "Discord refused (<status>): <text>" / "Telegram refused (<status>): <text>" / "Sending a test…" / "Wait <n> s before another test" | A chip under the row, with the status chip of the builder. The text of the refusal is the class, the status and the remote code (28.10). | 30a.12c |
| Folder field | "Write a name or choose a folder" · "An alert needs a folder. The folder is the group of the alert: a right on a folder covers its alerts." · chip "<title> · <id>" with "New" / "Created" · "A new folder is made when you save the alert." · "A folder with this id exists: <title>." | Errors "The name needs a letter or a digit.", "The id would be longer than 40 characters. Use a shorter name.", "Another person just created <id>. Choose it.", "The folder exists now. The alert was not saved: <reason>.", "Creating a folder needs dashboard.write.". | 30a.12a |
| Message section | "Message" `<n> / 500` · "Line of each series" `<n> / 200` · "Optional. A header of one or more lines. Empty: the fixed header." · "Optional. One line for each listed series. Empty: - {{key}}: {{value}} ({{level}})." · "Preview" · "Discord", "Telegram", "Email" · "<n> / 2,000 (Discord)" · "<L> of <N> series listed." | Errors "Unknown variable <name>. Variables: <list>.". Warning "The longest message may reach <n> characters. Hune then lists fewer series and never cuts your text.". Tones green, amber from 90 %, red above the limit. | 30a.12b |
| Notify help | "The first step at 0m. Each step goes out while the incident is open and not silenced." | | 30a.12 |
| **Problems and JSON view** | | | |
| Required | "Required." · "Required: <words>." | Under a field, or the line of a card. Words: "a title", "a uid", "a folder", "On or Off", "a unit", "an interval", "the condition", "None or a duration", "what no data means", "what a failed run means", "1 to 4 steps", "a source", "Table or Time series", "the query text", "a range", "min interval (null for 1ms)", "the max points", "a type", "an input", "a function", "Strict or Drop non-numeric", "a window", "the Math text", "1 to 3 levels", "a severity", "an operator", "a value", "a delay (0m for step 1)", "1 to 8 channels", "a name", "the member expressions" (FE-209). | 30a.13 |
| Error line, hover | "<message> <code> <pointer>" · "<message>" + "<code> · line <L>:<C> · <pointer>" | Card list; a field shows "<message> <code>". Hover name "Details of line <L>". | 30a.13 |
| JSON area | "Alert JSON" + "The whole alert. The builder edits the same members." | Name "Alert JSON[, read-only]". | 30a.13 |
| Messages | "member <name> is given 2 times" (`duplicate_member`), syntax message (`syntax`) · the messages of 23.25 | The page checks with the line and the column (10.4). The other messages as the server gives them. | 23.25 |
| Check away | "The server does not check the draft now. The problems are from <HH:MM:SS> UTC." | Under the problem count, level `warning`, while the validate requests fail. | 30a.13 |
| Save by key | notice "Save refused: <n> problem(s)." / "No change to save." | Level `error`, and the focus goes to the first problem / level `info`. | 30a.15 |
| **Run query** | | | |
| Card, strip | "Result" + "<n> rows" · "<duration>" · "source <id>" · "query <ref>, <HH:MM:SS> UTC" · tabs "Table" / "Chart" | Hook `alert-run-result`, `aria-live="polite"`. "1 row" for one row. The duration is "<n> ms", or "<n.n> s" from 1 s. The tabs have the role `tab`, and the arrows move between them. "Chart" shows with a time column and a number column. | 30a.14 |
| Table, notes | `run-table` · "Showing 50 of <n> rows" / "All <n> rows shown." / "The query gave no rows." · "The chart draws the column <time> and the column <number>, one line for each value of <text>." · "The query runs with the limits of the source: <rows> rows, <duration>. Dry run checks the conditions on this result." | Sticky header, 50 rows at most. The numbers come from `limits`: "1 minute", "30 seconds" or "<n> ms" for the duration. The text of the chart names the columns: "columns a and b", "one line for each combination of values of x and y", "one line for each of these columns". | 30a.14 |
| Refusal of the source | "Result" + "Query <ref>, not run" · "Refused: query <ref> failed." + "Source <id> said: <text of the source>" / "<reason>" + `<code>` · "Nothing ran past the source: no condition, no run record, no message." | Error callout, `role="alert"`. The text of the source is the first line of `source_message` (30.12a). | 30a.14 |
| Running | "Running query <ref>…" | With no old result. The old result stays and is dimmed. | 30a.14 |
| Error answers | "Refused: you have no source.query on <id> (query <ref>). Run query shows values that a panel shows: it needs the same right." / "Refused: you have no alert.write on this alert." / "Refused: the query passed a ceiling of your source.query grant." / "The server runs its most queries now. Try again in <n> s." / "The access check does not answer. Try again in a moment." / "Refused: the server found <n> problem(s) in query <ref>." / "Refused: the alert is a read-only file." / "Refused: query <ref> is too large." / "Run query failed: no answer from the server." / "The request failed: <code>." | `403 forbidden` with the action `source.query` or `alert.write`, `403 ceiling_exceeded`, `503 server_busy` (the seconds of `Retry-After`, 1 s without them), `503 pdp_unavailable`, `422 invalid_document` (the problems show at their places), `403 read_only_store`, `413`, no answer, any other code. Error callout, `role="alert"`, hook `run-error`. | 30.12a |
| **Dry run** | | | |
| Chip, card | "Dry run: refused" / "Dry run: error" / "Dry run: no data" / "Dry run: <n> in breach" / "Dry run: no breach" · "Dry run" + "At <HH:MM:SS> UTC · <duration> · nothing stored or sent" / "Not run" | The chip takes the focus, with the tooltip "At <HH:MM:SS> UTC[, on an older draft]. Nothing is stored or sent." or the refusal. The card has `aria-live="polite"`. | 30a.14 |
| Refusals | "Refused: the JSON has a syntax error at line <L>." / "Refused: fix the <n> problem(s) first." / "Refused: you have no source.query on <id> (query <ref>)[, ...]. The Dry run shows values that a panel shows: it needs the same right." | Error callout. The third text also for a `403 forbidden`. | 30a.14 |
| Error answers | "Refused: a query passed a ceiling of your source.query grant." / "The server runs its most Dry runs now. Try again in 1 s." / "Refused: the server found <n> problem(s)." / "Refused: the alert is a read-only file." / "The Dry run failed: no answer from the server." | `403 ceiling_exceeded`, `503 server_busy`, `422 invalid_document` (the problems show at their places), `403 read_only_store`, no answer. Error callout. | 30.12 |
| Summary | "Result" + "Firing" with level / "OK" / "Error" / "No change" · "<k> of <n> series in breach, the highest at <level>. It fires when the breach lasts <d>." / "... It fires at once (fire after: None)." / "No series in breach." / "If there is no data: <value word>." / "If the run fails: <value word>." | "No change" for `keep_state`. The last two texts come from `option` of 30.12. | 30a.14 |
| Reason and class | "<reason of 24.12>" + "<class>: <code>" | Not a decided run. | 24.12 |
| Condition table | "Condition <ref> per series" · "Series", "Value", "Verdict" · "<v> → 1" · "In breach" with level / "Not in breach" | | 30a.14 |
| Ref table | "<ref> · <words> · time series" / "numbers" · "Series", "Last value" or "Value", "Points" · "Show <n> more" | Words "<Kind> query", "Reduce <fn> of <in>", "Resample <window> <fn> of <in>", "Threshold <in>: <levels>", "Math <text>". 100 rows each time. | 30a.14 |
| Ref with no table | "<ref> failed: <code>." / "<ref> did not run: an input failed." / "The data of <ref> is left out: the answer passed its size limit." | `result` `failed` or `not_run`, or `omitted` (30.12). | 30a.14 |
| **Save, versions, conflicts and drafts** | | | |
| Answers | "Saved as version <n>." / "Nothing changed." / "Select Save again." / "Saving is not possible now. Your draft is kept in this browser." + "Retry" / "The alert is too large." / "The store is full. Tell the operator." | Table of 10.9. | 10.9 |
| Versions button | "v<n> · <author> · <MM-DD HH:MM>" / "No version yet" / "Versions" (a file) / "Versions unknown" / "No history on this server" / "Compare: v<n> and the draft" | Not active for a new alert, and with no history. | 30a.15 |
| Versions menu | "<n> versions[ · Restore needs alert.write]" · "Load more" | Group name "Versions". Pages of 50 (10.11). | 30a.15 |
| Version row | "v<n>" · kind · "saved" · author · time · message · "Compare", "Restore", copy, download | Names "Compare version <n> with the draft", "Copy the JSON[ of version <n>]", "Download <uid>-v<n>.alert.json". | 30a.15 |
| Volume menu | "File <path>: no version in Hune." + "File" "the document that Hune runs" | The toolbar line is "File <path>", next to the button. | 30a.15 |
| Compare | "Version <n> of <MM-DD HH:MM> UTC, by <author>, and the draft[ (not saved)]" + "Back to the builder", "Restore this version" · "Changes from version <n> to the draft" + "<n> added", "<n> removed" / "The two documents are the same." | The bar, then the diff of 10.15. | 30a.15 |
| Restore | "Restore version <n> as version <m>?" ["The changes of the draft are lost."] + "Cancel", "Restore" · "Version <n> is restored as version <m>." / "The alert changed. Load the history again." | Inline ask, then the answers (10.11). | 30a.15 |
| Conflict | "The alert changed after you opened it." / "Your draft is not a valid document." + "Load theirs and keep my draft", "Overwrite with mine" ("Their version stays in the history."), "Cancel" / "The alert moved to the folder <title> after you opened it." + "Save in the new folder", "Cancel" / "The alert was deleted after you opened it." + "Download my draft", "Cancel" | A change, a move or a delete. | 10.10 |
| Draft notices | "You have changes that are not saved, from <time>." ["The alert changed since then."] + "Resume", "Discard" / "Hune cannot keep your draft in this browser. Save soon." / "This alert is open for edit in another tab." | 10.8. | 10.8 |
| Delete, copy, download | "The alert <title> is deleted." / "The alert changed. Read it again and try again." / "Copied." / "Copy is not available here. Select the text." / "Downloaded <file>." / "Download is not available here." | Notices. | 30a.15 |
| **History** | | | |
| New alert | "No history yet: the alert is not saved." | | 30a.16 |
| Incidents card | "Incidents" + "Last <retention>" · "Incident", "Kind", "Series or reason", "Opened (UTC)", "Duration" · "Show <n> more" / "No incident in the last <retention>." | Title, note, column titles, foot. | 30a.16 |
| Incident row | "Open" / "Closed" · state and level · "<keys> and <n> more" or reason · "<MM-DD HH:MM>" · "<age>, open" / "<age>" | `<n>` from `members_total` (30.15). | 30a.16 |
| Messages | "The messages of the open incident" / "The messages of the selected incident" · head "Step <k>" / "Raised to <level>" / "Repeat" / "Recovered" · "<HH:MM>" · channels or "no channel" | The text of 28.3 under each head. | 30a.16 |
| Next step | "Step <k> goes to <channels> at <HH:MM>." / "Step <k> to <channels> at <HH:MM>: a silence stops it." | Second text when `stopped_by_silence` is `true` (30.15). | 30a.16 |
| Events card | "Alert events" + "Last <retention>" · "All", "Incidents", "Silences", "Saves", "States" + count · "No event of this kind in the last <retention>." | Filter name "Kinds of event". | 30a.16 |
| Version events | "Created · version <n>", "Saved · version <n>", "Restored · version <n>", "Moved · version <n>", "Enabled · version <n>", "Disabled · version <n>" · details "Channels: + <a>, - <b>" · "Escalation: <n> → <m> steps" · "Threshold <ref>: <old> → <new>" · "<member>: <old> → <new>" | Text: the message. | 22.15 |
| Incident events | "Firing incident opened", "Error incident opened", "Step <k> sent", "Raised to <level>", "Lowered to <level>", "Repeat sent", "Firing incident closed", "Error incident closed" | Texts: the series or the reason; the channels; "after <age>; RECOVERED sent to <channels>". | 25.15 |
| Silence events | "Silence started" ("<scope> · until <MM-DD HH:MM> UTC"), "Silence cancelled", "Silence ended" · "Active" + "Cancel" → "Cancel this silence?" + "Cancel the silence", "Keep" | Scope "each series", "series <key>" or "the group <title>". Notice "The silence is cancelled." | 30a.17 |
| State events | "Runs fail" + code + "query <ref>; if the run fails: Keep the last state" | One event while the runs fail, from `status.last_run` (30.4). | 30a.16 |
| **Silence form** | | | |
| Fields | "New silence" · "Series" ("Each series", "<key>", "<n> more series: not listed") · "Until" ("30 minutes", "1 hour", "2 hours", "4 hours", "8 hours", "1 day", "3 days", "7 days") + "Ends <MM-DD HH:MM> UTC" · "Note" | "1 hour" is chosen at the open. A length above `max_silence_ms` is absent. | 30a.17 |
| Preview, note error | "Affected open series: <n> · <keys>" / "Affected open series: not known" · "Write a note: 1 to 500 characters." | "the Error incident" for the member `run`. The error has `role="alert"`. | 30a.17 |
| Buttons | "Cancel", "Silence" + notice "Silenced until <HH:MM> UTC." | Notice level `info`. | 30a.17 |
| **Errors of actions** | | | |
| Silence | "The end of the silence is in the past." / "A silence lasts <max> at most." / "This series key cannot have a silence." / "This alert has too many silences: 16 active, or 60 in one hour." / "This group has too many silences: ..." | `422 invalid_silence` with `ended`, `too_long`, `bad_series` or `too_many` (30.16). Level `error`. | 30.16 |
| Control | "<title> is not changed: you have no alert.control." / "<title> changed. Load the page again." / "<title> is not enabled: <message of the first error>." / "<k> alerts of <group> are not changed: <titles>." | `403`, `409`, `422 invalid_document` of an enable, and a group action with failures. Level `error`. | 30.9 |
| Test, other | "Wait <n> s before the next test." / "The alert state database does not answer. Try again." / "The request failed: <code>." | `503 server_busy` of a test, `<n>` from `Retry-After`; `503 alerting_unavailable`; each other code of 30.19. | 30.19 |
| **Settings > Channels** | | | |
| `h1`, coverage line | "Settings" · "Each critical alert reaches at least one channel that can post." / "<n> critical alert(s) reach only channels that are not checked yet." / "<n> group(s) have critical alerts that reach no channel that can post." + "<group>: <alerts> notify(ies) only <channels>." | Success, neutral or error callout (30a.18). | 30a.18 |
| Bots list | "Bot", "Status", "Used by", "Last send", hidden "Actions" · "<name>" "<Type> · <label>" · "Ready" / "Error" + detail / "Not checked yet" · "<n> alerts · <m> destinations" / "No alert" · "Open" | Name "Bots". Empty: "No bot yet. A bot is the name of a bot token that Hune can use. The operator adds it to the configuration file." | 30a.18 |
| Channels list | "Channel", "Used by", "Last send", hidden "Actions" · "<name>" "<Type> · <label>" · group chips "<group> <n>" + "<n> alerts" / "No alert" · last send · "Open" | Name "Channels". | 30a.18 |
| Last send | "Delivered, <age> ago" / "Failed, <age> ago" + "<WORD> · <detail>" / "No send in the kept rows" / "Unknown: the alert state database does not answer" | | 30a.18 |
| Hidden names | "Not listed: no channel.notify" + names | Names from the `notify` lists that the reader can see. | 30a.19 |
| Coverage card | "Coverage of the groups" · "Group", "<channel>", "Critical alerts" · "no critical alert" / "<k> of <n> reach no channel" / "1 reaches a channel" / "all <n> reach a channel" | Cell and column head tooltip "<group> notifies <channel>: <alerts (level)>. <reason>". Reasons "The last send was delivered <age> ago." / "The last send failed: <detail>." / "No send in the kept rows: not checked yet." / "You have no channel.notify on <name>: not known." / "<name> is not in hune.hcl: the alert does not run." Empty cell "·". | 30a.18 |
| Coverage legend | "The last send was delivered", "The last send failed", "Not checked yet", "No channel.notify: not known", "Not in hune.hcl" | | 30a.18 |
| Warnings | "Warnings" + "<n> warning(s)" / "No warning." · "<alerts> notify(ies) <name>, which is not in hune.hcl: the alert does not run." / "<name>: the last <n> sends failed (<detail>)." / "<name>: no alert notifies this channel." | Error, warning, info. | 30a.18 |
| Channel page title, test | `h1` "<name>" · "<Type>" · "<label>" · "Send a test" (a fixed channel only) · "Test sent in <duration> at <HH:MM:SS>." / "Test failed at <HH:MM:SS>: <text>." | Tooltip "Sends a real TEST message" (portal: "...: the phones of the group get it"). The result stays in the page only (28.10). | 30a.18 |
| Used by card (channel) | "Used by" · "Group", "Alert", "Severity", "State", "Other channels" · "Only this channel" / "No other channel can post" | "No alert notifies this channel." Under the table: "A rename breaks these alerts." Chip mark tooltip "<name>: not in hune.hcl". | 30a.18 |
| Bot state line | badge "Ready" / "Not set" / "Error" / "Unknown" · "The bot is in <n> servers. <u> of <t> channels can take a message." / "The bot is @<name>. It can post in <u> of the <t> chats that it saw in 24 hours." | One badge and one text, `role="status"`. The text comes from the read of the targets with `writable`, and from `last_send` without it. | 30a.18 |
| Bot used by | "Used by" · "<m> destinations · <n> alerts" · "<path>" "<n> alert(s): <titles>" · "A rename of the bot in the file breaks these alerts." / "No destination: messages fail" | A title is a link to the alert. | 30a.18 |
| Bot test | "Test" · "Send the fixed TEST text to a destination that you choose now. Needs channel.notify. The picker needs alert.channel.write." · "Send a test" · "The test goes to: <label>" · "Send test to <name>", "Cancel" | Off without `writable`, with the reason "Choosing a destination needs alert.channel.write." at its left, `aria-describedby`. Result "Delivered to <label>, <age> ago" / "Test failed: status <status>, class <class>" / "Wait <n> s before another test". | 30a.18 |
| Picker | "Server, category and channel" / "Chat" · "Read from Discord <age> ago" / "Read from Telegram <age> ago" · "Reload the list" · "Filter the channels" · "<u> of <t> usable" · "Announcement" · "Chats seen in the last 24 hours" · "<u> of <t> can post" · "Find a chat by @name or id" · "Find" · "Selected", "Added" | Listbox name "Discord channels" or "Telegram chats". Group for each category. `aria-selected`. Note "Telegram lists only the chats where the bot got an event in the last 24 hours. Chat not in the list? Find it by @name or id." | 30a.18a |
| Picker states | "The bot is in no server. Invite the bot with the scope bot, then reload." · "<n> servers, no usable channel." · "No chat seen in the last 24 hours. Send a message in the chat, then reload. Or find the chat by @name or id." · "Telegram gives no list for this bot: it has a webhook, or another program reads its updates. Find the chat by @name or id." · "Discord refused the bot token (401). Ask the operator to check the token of the block in the configuration file. Hune does not show the token." · "Cannot load the list" · "The list is too large to read." · "No chat found for <text>." · "Wait <n> s" | `role="alert"` callouts. Error for a refused token. Warning for the other cases. The button "Reload the list" or "Retry" is always there. | 30a.18a |
| Delivery card | "Delivery" · "Last send" "<WORD>, delivered" / "<WORD>, failed" + "<time> UTC, <age> ago · <detail>" / "No send in the kept rows." | | 30a.18 |
| Send strip | "Last 20 sends" "<s> sent · <f> failed · <n> not sent" / "none" · "first row <MM-DD>" / "<MM-DD>", "now" | Strip name "The last sends of <name>". Cell tooltip "Send <k> of <n>: sent" / "failed" / "not sent". Legend "Sent", "Failed", "Not sent", "No row". | 30a.18 |
| Failures | "Last failures" · "When (UTC)", "Message", "Delivery" | Message: the word, the uid and the title when the answer gives it. Delivery: the delivery text of 28.9. | 30a.18 |
| **Banners, access and the state database away** | | | |
| Banners | "Alerting does not run: the alert state database does not answer since <HH:MM>." / "Alerting does not run: no Hune pod leads since <HH:MM>." | `role="alert"`. | 30a.19 |
| Viewer note | "View only. Ask for alert.write or alert.control." | Eye icon. | 30a.19 |
| Texts while the alert state database does not answer | "Open incidents unknown: the alert state database does not answer." / "Unknown: the alert state database does not answer." / "Unknown: the <incidents and events, or sends> are in the alert state database, which does not answer." / "Unknown: the versions are in PostgreSQL, which does not answer." | In place of the band, of a chart (plug icon), of the versions menu, of the cards of the tab History and of the card "Delivery". | 30a.19 |

### 30a.22 Differences of the mockup from this section

The mockup is a model of the alert pages outside this repository. It is the visual reference. Where it differs from the rest of the specification, this section wins. The texts of 30a.21 win over the texts of the mockup, so the table below lists the other differences only.

| Mockup | This section | Reason |
|---|---|---|
| A uid of 63 characters, and a slug of 63 characters. | 40 characters. | The grammar of 4.3 and 22.9. |
| The Reduce function `sum`. | `total`. | The names of `reduce.calc` (4.26, 23.14). |
| An enum value outside its list gives `out_of_range`. | `bad_format`. | The code of 4.42 item 9 and of the one validator (23.25). |
| The file names `<uid>.json` and "reports/nightly-export.json". | `<uid>-v<n>.alert.json`, and the file `<folder id>/<uid>.alert.json`. | The file names of 22.3 and 22.10. |
| The group Silence makes one silence of 1 hour for each alert. | One `folder` silence. | D176 (25.13). |
| The card Silence lasts 1 hour. | `alerting.quick_silence`. | A key, not a hidden default (33.23). |
| No way from the dashboards to the alerts page. | The root row "Alerts" in the selector of the dashboards (9.6). | 33.21. |
| Live validation 300 ms after the last key. | 1 s after the last change. A text field applies after 300 ms. | The delay of `validate_only` (10.3, 10.4). |
| No field for `time_shift`. | The field "Shift". | The member exists (23.3). |
| A select of 7 units. | The field "Unit" of 10.3. | One component per concept. |
| Delete of a group with its alerts. | No Delete on a group card. | Folders hold dashboards too; 10.7 deletes an empty folder only. |
| The messages "Edit in the builder", "Enable", "Disable" and "Restore version <n>". | The message `""` for each save, control, move and restore. | 33.19. |
| The Dry run chart shows for a new alert only. | Also in the result card of a saved alert. | The eye then has an effect for each alert. |
| The Dry run of a read-only alert runs. | The builder of a read-only alert has no Dry run button. | `403 read_only_store` (30.10, 33.17). |
| A class C fault opens no incident: no band row and no level word. | The `error` incident opens with its reason, a band row and the level word. | 25.14 rule 3. |
| `#alert=<number>`. | `#alert=<uid>`. | The link of the messages (28.3). |
| `?range=<minutes>`, and `?open=a,b` for several groups. | `from` and `to` of 9.5, and `open` with `all` or one folder id. | The URL contract (30a.2). |
| A zone select (UTC, Browser time) and a cap of 30 days. | The time control of 9.9 with the zone UTC. | One component per concept. |
| The notice "The alerts are up to date." after Refresh. | No notice. | The refresh of 9.9. |
| A click on a channel mark of the band opens the alert. | The mark shows its tooltip and opens nothing. | The tooltip holds the state of the step (30a.20). |
| The tooltip of "+N series" lists the keys. | The count only. | The values route gives the count `more` only (30.14). |
| A hidden channel keeps the icon of its type. | The generic icon. | The type of a hidden channel is not shown (27.14). |
| `to` of a destination of 1 to 33 bytes, which can be `@name`. | A numeric id only. | 22.2 rule 9, 33.39. |
| The Telegram picker has one section for each chat type. | One list in the order of the title. | 28.6 rule 16. |
| A row "Create folder" in the field Folder. | No such row. A new name makes the folder at the save. | D194, 22.17 rule 6. |
| An older mockup has the button "Add a channel", a column Destination and a card Destination. | None of the three. The bot page has "Used by", "Delivery" and "Test". | D189, D195. |
| The versions menu reads all versions. | Pages of 50 with "Load more". | A bound for each list. |
| The kept periods "Last 30 days" and "Last 90 days". | The kept periods of the session. | The retention keys (29.4). |
| The mockup keeps no draft. | The draft of 10.8. | One component per concept. |
| The validation messages of the page. | The messages of the server. | The page has no validator (23.25). |
| The event "Back to normal" in the tab History. | No such event. | The state keeps no change of state as an event (25.15 rule 1). |
| A name of `notify` that is not in `hune.hcl` sends and fails with `unknown_channel`. | The alert does not run. | A class C fault (22.5): the alert is not scheduled. |
| Channel pages: "Check access", "Check all", the column Access and its badges, the column Target, the cards Identity, Access and Configuration, "Find chats", "Reachable groups", the deliveries to phones, "Add a channel" and `#channel=new`, the key `lookup_token`. | Absent. | No route of section 30 serves them, and the page never reads `hune.hcl` (33.20). |
| The coverage reads the access check, and a channel with no send can post. | It reads the last real send. A channel with no send is not checked yet, a neutral state. | No access check (above). |
| The switch "Enabled" of a saved alert changes the draft, and Disable is not active while the draft has changes. | Both send the control route at once and stay active. The page writes the answer into the draft (30a.15). | Each change of `enabled` then writes a version `enable` or `disable`, which the strip shows (30a.8). |
| "Last failures" has the columns Class, Status and Attempts. | One column "Delivery" with the delivery text. | The sends route gives the delivery text of 28.9 (30.17). |
| The demo switches `viewer`, `banner`, `calm`, `incidents`, `noquery`, `nochannel`, `demo`. | Not product names. | 30a.2 rule 5. |

## 31. Security of alerting

### 31.1 Scope

This section continues section 12 for the alert module. It gives the assets, the trust boundaries, the rules, the threats and the controls that the module adds. Section 12 stays in force, and its rules 12.5 to 12.17 apply to alerts unless this section says more. The threats of the module have the ids T150 to T199. 31.7 lists what the module does not protect, as 12.18 does for the rest of Hune. The column "Test" names the test groups of section 32 and the vectors of this part.

### 31.2 Assets that alerting adds

| Asset | Place | Why it matters |
|---|---|---|
| The alert documents and their history | A volume (`<folder>/<uid>.alert.json`, `.history-alert/`) or PostgreSQL (`hune_alerts`, `hune_alert_versions`) | An alert runs queries with the identity of the service at each `every`, and it sends messages to people. A bad change hides an outage or floods people. |
| The identity of the service | The credentials of the sources (12.2) and the keys of the channels | A saved alert uses them, and its author never holds them. A run asks the PDP nothing. |
| The keys of the channels | The blocks `channel` of `hune.hcl` | A bot token (Telegram or Discord), the URL of a Discord webhook, a portal key, a header value and an SMTP password. They send messages to people. |
| The destination of a bot | The items of `notify` in the alert document (22.2) and the frozen `dest` of the pairs (26.3b) | It decides who reads the messages of an alert that uses a Discord bot or a Telegram bot. |
| Copies of source data | `hune_alert_series`, `hune_alert_values`, `hune_alert_members`, the texts of the outbox, the messages | A series key holds label values, and a value is a number of a source. `alert.read` reads them with no `source.query`, and a channel shows them to its readers. |
| The state of alerting | The tables of 26.3 and 26.3a in the state database: a SQLite file or PostgreSQL (26.1a, 26.1b) | A lost incident is a lost message. A lost silence sends messages again. |
| The credentials of the state database | The blocks `storage.postgres` or `alerting.postgres`, with their owner blocks. A SQLite file has no credential. | The owner role changes the schema. The application role writes the state. |
| The SQLite state file | `alerting.state_path`, or `<storage.volume.path>/.hune/state.sqlite3` (26.1b) | It holds the copies of source data of the state tables. A person who reads or changes it reads or changes the state (T197). |
| The leader lock | One PostgreSQL session, or the file `<path>.lock` of a SQLite file | Its holder is the only process that runs alerts and writes state. |
| The capacity of the sources | The sources of the 7 kinds | Each alert runs 1 to 8 queries at each `every`, next to the dashboards. |
| The capacity of the state database | PostgreSQL or the SQLite file (26.1a, 26.1b) | Alerting writes values, run rows and outbox rows at each run. |
| The notification path | The channels and the people who read them | A false message, a flood or a silent channel hides a real incident. |
| `alerting.public_url` | The configuration | People follow the link of each message. |

### 31.3 Trust boundaries

| Boundary | What crosses it | What Hune trusts | Controls |
|---|---|---|---|
| Author to Hune | The alert document (JSON). | Nothing in it. | The closed validation of sections 22 and 23, the parse limits (23.23), the access checks at save (27.7 to 27.9), the write guard (12.7). |
| Source to Hune | A frame. Its text columns become labels, and one number column becomes the value. | Nothing: it is data. | The frame rules (23.9, 23.10), the series key rules (24.6), `alerting.max_series` and `alerting.max_cells` (23.23). |
| Hune to a source | The stored queries of an alert, with the identity of the service. | The limits of the account. | The engine of section 7, the admission of 8.8, the deadline of 8.9, `alerting.max_evaluation_time`, the read-only accounts (12.12, 12.19 to 12.22). |
| Hune to a channel | A fixed message with data texts. | The configuration of the channel. | TLS with `alerting.ca_file`, or plain HTTP on a private network with an `http` URL (T193). Secrets by `_env` and `_file`, the escape of 28.3, no redirect, `CHANNEL_RESPONSE_MAX` (28.2). |
| A channel to its readers | The message. | The service of the channel and its members. | The fixed form of 28.3. The readers see the data of the message (T152). |
| Hune to the PDP | The questions of a save, a dry run, a control and a read. | The decisions. | Fail closed with `503 pdp_unavailable` (27.16, 11.28). A run asks nothing. |
| Hune to the state database | The state and the lock (26.1a, 26.1b). | PostgreSQL or the SQLite file keeps the bytes. | With PostgreSQL: a role with DML only (12.13), the owner role for the schema work only (5.25, 26.1a), the lock session for each state write (26.10), the lint S4 (26.5). With SQLite: the file mode 0600, the lock file, and one writer (26.1b). |
| A writer of a volume to Hune | The alert files of a volume, for example from `git` or an image, or a file of the seed directory (5.45). | Nothing in them: the checks of class S and C apply (22.5). | The scan of 22.10, the start checks of 5.43, the rule of 5.44, and the access of the operator to the volume (T158, T198). |
| Operator to Hune | `hune.hcl`: the block `alerting` and the channels. | The file: it is the root of trust. | The closed schema and the checks at start (section 29). `print-config` hides each secret. |

### 31.4 Security rules of alerting

1. An alert is data and not code. The validator reads a closed JSON document (22.1). The only grammar is the one line of Math, with constant limits (23.16).
2. A frame of a source is untrusted data. A text column becomes a label only through 23.9 and 23.10. A label set becomes a series key only through 24.6: 512 bytes at most, and no character that 24.6 rule 4 refuses.
3. Source data reaches a channel only as a data text of the fixed form of 28.3. It can also reach a channel as the value of a variable of a template (28.3 rules 20 to 31). Both ways use the escape of the type. Hune never makes it a URL, a header, a target, a mention or markup. Telegram can still show a URL or an `@name` of a key as a link: 28.6 rule 4 and T174 accept this residual risk.
4. A run fails closed. A run that cannot decide is an `error` run or a `no_data` run (24.5), and the mandatory options decide (24.7). A budget gives a run error and never a cut (23.23).
5. The access checks run at a save, a dry run, a control and a read (27.7). A run asks the PDP nothing, and the identity of a run is the service.
6. A channel is configuration of the operator. An author names a channel and nothing more.
7. A secret accepts `_env` and `_file` only. It never goes in a log, an event, a metric, a span, a message, an answer or `print-config` (12.10).
8. The module reads no environment variable, uses no proxy and reads no system CA store (12.14, 13.23).
9. A log line, a metric label and a span hold no series key, no label and no value. They hold no message text, no reason text and no SQL. They can hold the uid, the channel name, the kind, the class, the code, the ref and the counts (26.19, 26.20).
10. Each list, counter and wait of the module has a bound. The bound is a key of 29.4, a constant of 26.2 or 30.21, or a parse limit of 23.23.
11. Only the leader writes state. With PostgreSQL, it writes through its lock session, and each state transaction checks the lock first (26.10). With SQLite, the one process that holds the lock file is the leader (26.1b).

### 31.5 Threat model

The form is the form of 12.4. A residual risk is in the column "Control", after the words "Residual risk".

| # | Asset | Threat | Control | Test |
|---|---|---|---|---|
| T150 | Data | A save, a restore or a move names a source on which the author has no `source.query`, so the alert reads data that the author may not read. | A save and a restore ask `source.query` on the source of each query (27.7, 27.8). A move asks neither `source.query` nor `channel.notify`: the document does not change (27.8). The pre-pass reads `queries[*].source` and `notify` of the JSON (27.9). After the validation, each declared source and each declared channel of the valid document MUST be in the questions, else `500 internal_error` and no write. | AL-X: a save and a restore without `source.query` on one source of 8 give 403, and a move asks no such question. AL-A: a pre-pass that misses a source gives 500 and no write. |
| T151 | Data | The dry run reads source data: it runs the queries of a document that is not saved, and it shows the value of each ref and each series. | The dry run asks `alert.write` and `source.query` on each source, as the preview of a panel (27.12). Without one of them, it gives the 403 of the preview and runs no query. It writes no state and sends no message. It has the budgets of a run and the bounds of 30.21. `validate` runs no query. The run query route (30.12a) has the same grants and the same effects. Residual risk: a person with both grants reads what a panel preview shows, and the first line of a refusal of the source, which the route shows in `source_message` (33.18). `validate` and a restore run the class C checks before `source.query` (27.9). A subject with `alert.write` thus learns the kind of a source. For a `mongodb`, `kafka` or `redis` source, it also learns if a database, a collection, a topic, a group or a key is in the lists of the source. | AL-X: a dry run without `source.query` on one source gives 403 and sends no query. AL-A: a dry run writes no row. |
| T152 | Data | An author sends source data to people who may not read it. The query gives private text columns (`SELECT email AS who, 1 AS v ...`), the labels become series keys, and the messages list them on a channel. | A save asks `source.query` on each source and `channel.notify` on each channel (27.7). A message lists at most `alerting.max_series_listed` keys of 512 bytes at most. Residual risk: an author with both grants can send each datum that the source account permits to the readers of the channel, at the rate of the messages. Give `channel.notify` only to people who may show the data of the sources to the readers of the channel. In the mode `open`, anyone can (T187). | AL-X: a save with a channel without `channel.notify` gives 403. AL-N09: a key reaches the channel as a data text. |
| T153 | Data | The grants of an author end after the save. The saved alert runs on with the identity of the service. | Access is checked at save (27.7). A revoke does not stop a saved alert. Procedure E of 31.8 finds and disables the alerts of a person. Residual risk: the alert runs until a person disables or deletes it. | AL-X: an alert keeps its runs after a revoke of `source.query`. |
| T154 | Data | A subject whose `source.query` carries a ceiling (`max_rows`, `max_duration`) saves an alert. A run has no viewer, so no ceiling applies to it. | A create, a save and a restore give `403 forbidden` when the answer for `source.query` carries a ceiling (27.8). Residual risk: an operator who wants alerts from such a subject gives a grant with no ceiling. | AL-X: a save with a ceiling in the answer gives 403. |
| T155 | Data | A reader with `alert.read` reads the series keys, the values and the message texts of an alert. These are copies of source data, and the reader can have no `source.query`. | `alert.read` covers the values, the incidents, the run log and the messages (27.11). The display filter hides an alert that the reader may not read (27.14). Residual risk: give `alert.read` on a folder only to people who may read the data of its alerts. | AL-X: a subject without `alert.read` gets 403 on the values, the incidents and the runs. |
| T156 | Alerts | A subject without a grant learns that an alert uid exists, or reads the validation of another alert. | The unknown-uid rule of 11.23 holds for alerts (27.13). The decision comes before the validation (11.20). Residual risk: the sends of a channel show the uid of each alert that sent to it, to a subject with `channel.notify` on the channel (27.12). | AL-A: an unknown uid and a refused uid give the same answer, byte for byte. |
| T157 | Alerts | A hostile page makes the browser of a person save, run a dry run, enable, disable, silence or test a channel (CSRF). | The write guard of 12.7 applies to each `POST`, `PUT` and `DELETE` of section 30. | AL-A: a cross-site request on each write route gives 403. |
| T158 | Alerts | A person with write access to a volume of alert files, for example a git repository, adds or changes an alert. No save runs, so no access check applies. With `storage.read_only = true`, the volume is the only way to change an alert. | With `storage.read_only = true`, Hune never writes a volume alert. With an editable volume, a save writes the file after the access checks of 27.7 (22.10 rule 10). Hune runs a volume alert only after the checks of class S and class C at each load (22.5, 22.11). A class S fault stops the start (5.43). After the start, the last valid content stays (5.44). Residual risk: write access to the volume equals `alert.write`, `source.query` and `channel.notify` on everything (12.18). Protect the volume as the configuration file, and review each change of a file as a change of `hune.hcl`. Run `hune check-files` on each change before a deploy (13.19a). | AL-P15: a class C fault opens the `error` incident, and 25.14 rule 10 applies it to a volume file. AL-P21 and AL-P23: the changes of a file. AL-T09: a read-only volume receives no write. AL-T07 and AL-T08: the writes on an editable volume. |
| T159 | Alerts | A change of an alert leaves no durable record: the history is off, or the mode is `open`. | Each change writes a version with its author (22.15, 14.11). A disable and an enable write a version (22.18). Residual risk: with `server.history = false`, the store keeps the newest version only. In the mode `open`, the author is `-`. An editable volume keeps its versions in `.history-alert/` (22.10). A read-only volume has no version, and an outside change has none: the record is the history of the volume, for example the log of `git` (22.11, 22.10 rule 12). | AL-T: each version kind keeps its author. |
| T160 | Availability | A hostile Math text makes the parser deep, long or slow: deep parentheses, many tokens, long numbers, a chain of unary operators. A panic of the parser stops the serving process. | A Math text has 1,024 bytes, 256 tokens and a depth of 32 at most. These constants apply before the parse (23.16, 23.23). One number form, with no hex and no octal. The parser is hand-written in `hune-core`, with a bounded depth and `unsafe_code = "forbid"` (12.17). A fuzz target reads hostile texts. | AL-Q32 to AL-Q35: the depth and the tokens at the limit and one above. AL-R01 and AL-F01: texts of 0 to 1,100 bytes, and hostile texts. |
| T161 | Availability | A Math expression or a Resample costs much: a series operation on many points, a join of many series, a small `window` over a long range. | `max_data_points` of each query (10,000 at most), `alerting.max_series` and `alerting.max_cells` bound the data of one run. Above them, the run errors `too_many_series` and `too_many_cells` apply (23.23). `alerting.max_evaluation_time` bounds a run (`evaluation_timeout`). The runs work on blocking threads (3.7), and `alerting.max_concurrent_evaluations` bounds them. Hune never cuts the data. | AL-G42 and AL-G43: each budget one above. AL-L01 and AL-L02: the runs and their writes at the step run of 32.13. |
| T162 | Notification path | A series explosion: a `GROUP BY host` over 5,000 hosts makes 5,000 series, members and values. | `alerting.max_series` gives `too_many_series` with no cut, and the options of 24.7 apply. One incident for each alert and kind lists its series, so 5,000 series make one message with `and N more` (28.3). The value table grows by one row for each series and each decided run, up to `alerting.value_retention`. | AL-G: `alerting.max_series` + 1 series give the run error. AL-N02: the list stops at `alerting.max_series_listed`. |
| T163 | Source capacity | An alert runs 8 heavy queries every 30 s on production sources, or many alerts load one source, and the dashboards slow down. | `alerting.min_interval` bounds `every`. Each alert query takes the admission of its source (8.8), as the service, with no semaphore of a subject, and the deadline of 8.9. `alerting.max_concurrent_evaluations` and `alerting.max_evaluation_time` bound the runs. The read-only account and the limits of each source apply (12.12, 12.19 to 12.22). Residual risk: alerts and dashboards share the capacity of a source and its `max_concurrent` permits. Section 33 holds the question of a separate share. | AL-L: alerts at `alerting.min_interval` and a dashboard on one source. The dashboard gets `source_busy` only after `queue_wait`. |
| T164 | Data | The Rust copies of the long-to-wide (9.22), of the table rule and of the value text (9.15) differ from the page. The alert then sees other series than the panel, or a message shows another value text than the page. | Shared vectors run in the JavaScript tests and in the Rust tests: `FE-14-long-to-wide.json`, `FE-200-alert-frames.json`, `FE-06-units.json`, `FE-06-units-h.json` and `FE-202-alert-value-text.json` (23.12, 28.11). `FE-201-alert-table.json` runs in Rust. Residual risk: a case outside the vectors can differ. A value below 1e-20 can differ in its last digit (28.11). | The vectors in both suites. AL-R: seeded random frames and values through both copies. |
| T165 | Data | A source gives a text such as `NaN` or `+Inf`, a null, or a `number_text` above 2^53. A silent fire or a silent OK then hides the fault. | A value at the condition that is not finite gives the run error `not_finite`, and `if_error` applies (23.20, 24.7). The loss of precision above 2^53 is a written rule (23.11). | AL-G: the number texts of 23.11. |
| T166 | State | Two processes lead at one time (split brain), after a cut of the network or behind a pooler. | One advisory lock `LEADER_LOCK_KEY`, held by one session, makes the leader. Each state transaction first checks that its session holds the lock, else it rolls back and the leadership ends (26.10). The host of a PostgreSQL state database reaches the primary with no pooler (26.1a, 26.10 rule 5). A SQLite file has one process, and the file `<path>.lock` makes it (T196). A send needs its first transaction (26.13). Residual risk: the deposed leader can end a send in flight before it finds the loss (T173). | AL-P: two leaders; a cut of the lock session. |
| T167 | State | Another role takes the lock key, so no process leads. | Only the two roles of Hune and a superuser connect (12.13). No other code of Hune uses the key (26.2). The pods write `alerting.paused` while no process leads. Residual risk: a holder of the password of the application role can hold the lock. | AL-P: a foreign session on the key. |
| T168 | Availability | Alerting does not run, and nobody sees it: the state database is away, no pod leads, or the leader is stuck. Hune cannot send a message about it, because a send needs the state database. | The runs pause, and nothing is lost in silence (26.15). The events `alerting.paused` and `alerting.resumed` and the metrics `hune_alert_leader` and `hune_alert_last_tick_timestamp_seconds` show it (26.19, 26.20). A PostgreSQL leader with no tick for `LEADER_STUCK` gives up its lock (26.10). A SQLite instance ends the process (T199). A plain thread shuts the socket of the lock session down, so a runtime with no free worker cannot keep the lock (26.10 rule 12). A watch outside Hune gives the signal (31.8, procedure B). Residual risk: no message goes out while alerting is down. | AL-P: PostgreSQL away; a tick that stops. AL-P26: a runtime with no free worker. |
| T169 | State | The tables of step 4 give a right to another role, or a trigger, a rule or a policy changes them. | The step passes the lint S4 (26.5). The rights of 26.7 list the tables. The checks of the objects and of the fingerprints cover them (T109, T111). | AL-T: the lint and the checks on step 4. |
| T170 | Availability | The state write of one alert fails with a constraint error (SQLSTATE class 23) at each run. The next leader runs the same alert first, and no alert runs. | A class 23 error rolls back that transaction only. A second transaction writes the run row with the class `error`, and the incident member `run` gets a breach, so the `error` incident opens after `fire_after` (26.12 rule 5). The other alerts run. | AL-P18: an injected class 23 error. |
| T171 | PostgreSQL capacity | The writes of many alerts load PostgreSQL: one value for each series and each run, the run log, transitions and outbox rows. | One value for each condition series and each decided run (24.9). `alerting.max_series` bounds the series. The keys `alerting.value_retention`, `alerting.incident_retention` and `alerting.transition_retention` delete old rows in batches (26.9). | AL-L: the writes at the budgets. |
| T172 | Notification path | The time of the escalation: a silence covers the due time of an escalation step, and the step never goes out. A change of the system clock moves a due time, a `since` time or the end of a silence. A pod with a clock ahead leads, then leaves, and its due times stop the alerts after it left. | A silence at the render suppresses the row of a step for good (25.13). The escalation line of the page says that a silence stops the step (25.16). A silence ends at most `alerting.max_silence` later and is not retroactive. Due times are `wall()` times (26.2). A `next_run_at` or a `due_at` later than its bound moves to the bound, and `hune_alert_clock_skew_total` counts it (26.11 rule 9, 26.13 rule 10). Thus a leader after a leader with a clock ahead runs each alert within `every`. Residual risk: a change of the clock forward makes rows due early. A change back delays a `REPEAT` by its size, and a due time by its bound at most. A short silence over a due time stops that step. | AL-M13: a silence over the due time of a step. AL-P20: a step of the clock. AL-P25: a leader with a clock ahead. |
| T173 | Notification path | A message is lost or sent two times when the leader changes (a replay of the outbox). | Delivery is at least once (26.14). The next leader sends again a row with no record of success, with the same frozen text and the same `Idempotency-Key` (`portal`, `webhook`) or `Message-ID` (`email`) (28.3). Residual risk: `telegram` and `discord` have no such key and can show a message two times. | AL-P: a crash after the send and before the second transaction. |
| T174 | Notification path | A label value or a unit text puts markup, a mention, a link, a long text or a control character in a message: `<b>`, `*ops*`, `@everyone`, `<@123>`, `[x](https://example.net)`, a bidirectional control. | A series key has 512 bytes at most and no character that 24.6 rule 4 refuses, else the run error `bad_series_key` or `series_key_too_long` (24.6). The title and a unit text follow rule 9 of 7.37 (28.3). The form is fixed (28.3). `telegram` sends plain text (28.6). `discord` escapes 16 characters and sends an empty `allowed_mentions` and `flags` 4 (28.7). `email` sends plain text in base64 and encodes the subject (28.8). `webhook` writes JSON strings (28.5). The rule of fit never cuts a key. Residual risk: Telegram shows a URL or an `@name` of a key as a link, and an `@name` can notify that member of the chat. | AL-N09, AL-N10, AL-N12. AL-M29: a key with a refused character. AL-C13: a key with `[U+202E]` from the source to the channel. |
| T175 | Notification path | A flood of messages: a series that flaps, many alerts, a short `every`, or 4 escalation steps of 8 channels. | One incident for each alert and kind, with its series as members (25.4). `fire_after` and `keep_firing_for` hold a series in breach or open (25.2). `alerting.group_window`, `alerting.repeat_interval` and one `opened` row for each pair bound the messages of an incident (25.9 to 25.12). A rise sends one `RAISED`, and a fall sends nothing (25.7). The dispatcher takes the rows by level, then by due time, with `SEND_CONCURRENCY` (26.13). Residual risk: an alert that flaps slower than `keep_firing_for` opens an incident at each flap. A silence or a disable stops it (31.8, procedure A). | AL-M: a series that flaps. AL-L01: 1,000 alerts, and 100 of them fire. |
| T176 | Notification path | A person with `alert.control` hides a real incident with a silence of a folder, or disables an alert. | A silence has a note, an author, a start, an end at most `alerting.max_silence` later, and a scope (25.13). `MAX_ACTIVE_SILENCES` bounds the silences of an alert and of a folder. A silence stops messages only: the runs and the state go on, and the page marks the silence. A disable writes a version with its author (22.18), and the events `silence.*` go to the log (26.19). Residual risk: the history of a silence is not tamper-evident (12.18). | AL-X: a silence without `alert.control` gives 403. AL-M: a silence stops a step, and its end sends nothing. |
| T177 | Notification path | The Silence button of a card makes a silence with no form, so one click hides an alert. | The length is the key `alerting.quick_silence`, with no default and with `alerting.max_silence` as its upper bound (29.4). The button asks `alert.control`, and the note is fixed. Residual risk: the length of a silence of one click is a choice of the operator, and section 33 holds the open item. | AL-X: the button without `alert.control`. |
| T178 | Credentials | A key of a channel leaks. The token of `telegram` and of `discord` is in the URL path, so a log, an error, a proxy or a trace can copy the URL. Another key goes to a log or to `print-config`. | Hune never logs the URL of a channel, a header value or a token, and the events name the channel only (28.2, 26.19). An error names the channel and the class, never the URL. TLS with `alerting.ca_file` for each channel with TLS, and no proxy (28.2). T193 gives a channel with an `http` URL. A secret accepts `_env` and `_file` only, and `print-config` hides it (29.6, 13.20). The type of a secret has no `Debug` or `Display` form that shows it (12.10). Residual risk: the service and each TLS end on the way see the token. Section 33 holds the exception to the rule "no credential in a URL". | AL-C: the logs of a whole run hold no test token. AL-K: `print-config` shows `<hidden>`. |
| T179 | Notification path | A channel is removed or renamed in `hune.hcl`, and the messages of the alerts that name it stop with no sign. | An alert that names a channel absent from the file fails a class C check. It is not scheduled, and its `error` incident opens at once with a reason that names the channel (25.14 rules 2 and 3). A row whose channel is absent at the send ends `failed` with the class `unknown_channel` (28.9). The coverage line of the channel page shows each critical alert that reaches only channels whose last send failed or that the file does not have (30a.18). Residual risk: an alert whose only channels are absent has no channel for its `error` incident. | AL-C: a restart with one channel less. AL-M: the `error` incident of a class C fault. |
| T180 | Notification path | `alerting.public_url` is stale or wrong. The link of each message goes to a wrong host, a dead page, or a host that copies the look of Hune. | The key is mandatory, with no default, and it is an `https` URL (29.4). The test send shows the link (28.10), so the operator can check it. The link is the only URL of the form. Residual risk: Hune cannot know that the URL reaches it. A person who follows the link to an unknown host can give a login to a false page. | AL-K: the checks of the key. AL-N20: the link of a test. |
| T181 | Data, credentials | A person in the middle of the link to a channel reads or changes a message, or takes a key. | Each channel with TLS (28.2 rule 2) uses TLS 1.2 or TLS 1.3, always checked, with `alerting.ca_file` as the only root store. No key skips the check, and no system store applies (28.2, 12.14). `email` has no mode without TLS, and it fails with `tls` when `STARTTLS` is absent (28.8). `telegram` and `discord` accept only an `https` URL. T193 gives a channel with an `http` URL. | AL-C: a wrong CA refuses each type; an SMTP server with no `STARTTLS`. |
| T182 | Network | An author makes Hune call a host that the operator did not choose: an internal address or a metadata address. | The author names a channel and never its URL, its address or its key (28.2). Alerting makes no outbound call other than the channels, the sources and the PDP. Residual risk: a channel that points to an internal address is a choice of the operator. | AL-V03 and AL-V08: a member outside the tables of the document gives `unknown_member`. |
| T183 | Availability | A hostile or broken channel service answers with a large body, a slow body, a redirect or a deep JSON value. | `CHANNEL_RESPONSE_MAX` bounds the read (`protocol`), the `timeout` of the channel bounds the time, and Hune follows no redirect (`status`). Hune reads few members of an answer and keeps a remote code of a closed form only (28.9). The retry has `NOTIFY_MAX_ATTEMPTS` and fixed waits. | AL-C: an answer of `CHANNEL_RESPONSE_MAX` + 1 bytes, a status 302, a slow body. |
| T184 | Notification path | A person sends many test messages to a channel, or uses the test to send text. | The test text is fixed (28.10). The route asks `channel.notify`. `TEST_MIN_SPACING` for each channel on each pod and `MAX_INFLIGHT_CHANNEL_TESTS` bound the rate (30.21). | AL-A: two tests in 10 s give `503 server_busy`. |
| T185 | Logs | A label value, a title or a reason text forges a log line, or the log copies source data. | A log line is one JSON object (14.6). The events of alerting hold no series key, no label, no value, no title and no message text (26.19, 31.4 rule 9). | AL-A: the logs of a run with hostile keys hold none of them. |
| T186 | Availability | A metric label holds a uid, a series key or the address of a channel, so the number of metric series grows or data goes out. | The labels of alerting come from closed sets: the channel name (64 at most, also the old name of a row whose channel left the file), the kind, the class and the result (26.20, 14.8). No uid and no key. | AL-A: the label set of each metric. |
| T187 | All | In the mode `open`, each request that reaches `server.listen` can save an alert on each source and each channel, run a dry run, silence, disable and test a channel. | The checks are off, as for the dashboards (27.17). A warning at each start names alerting. A proxy MUST guard each route (12.6). The budgets, the bounds and the fixed messages stay. Residual risk: each client can send source data to each channel (T152), and the author of a version is `-`. Do not turn alerting on in the mode `open` on a network with untrusted clients. | AL-X: the warning; a save with no grant in the mode `open`. |
| T188 | Data, availability | The PDP is down, slow or wrong at a save, a dry run, a control or a read. | Fail closed: `503 pdp_unavailable`, never a grant (27.16, 11.28). A run asks the PDP nothing, so the alerts run while the PDP is down. | AL-X: a PDP that does not answer at a save. |
| T189 | All | A crate for SMTP or for a parser adds code that nobody reviewed. | The Math parser and the Rust copies of 23.12 and 28.11 are code of `hune-core`, with no crate added. The SMTP client is code of Hune too, with the commands of 28.8 rule 3 only (33.2). Each new crate is a reviewed diff of `deps.lock.txt` that the job `policy` checks (12.17). | Policy job. |
| T190 | State | Two deployments share one state database, for example two Hune installations with the same `alerting.postgres`. Their pods compete for one lock, and one leader runs the alerts of its catalog only. The state rows of one uid then mix two alerts. | One state database serves one deployment (26.1a rule 16). The schema work refuses objects that are not of Hune (5.28), so a database of another product refuses. Residual risk: Hune cannot see a second deployment that has the same schema. Give each deployment its own database and its own roles. | AL-P22: one database for each deployment of the project. |
| T191 | Credentials | The pod of `serve` holds the secret of the owner role of `alerting.postgres` for its life, as for `storage.postgres` (T33, 5.25 item 10). A person who reads the pod can change the schema of the state database. | The owner role owns the state database only, with no power (5.25 item 1). One role can serve for both blocks (5.25 item 2). The secret accepts `_env` and `_file` only, and `print-config` hides it (29.6). Residual risk: the risk of T33, on the state of the alerts. | AL-K14: the forms. AL-T19: the roles of the state database. |
| T192 | Notification path | The pods of one deployment hold two versions of the alert files during an update (26.17 rule 8). A change of leader in this time applies a change and then its reverse, so an incident can close and open again. | The leader applies the files of its own catalog, with the rules of 25.14. The update of the image is short, and the volume files change in one rename each (5.19). Residual risk: messages `RECOVERED` and `FIRING` can repeat during an update that changes the files. Silence the folder for the time of the update when it matters. | AL-P21: a leader change between two versions of a file. |
| T193 | Credentials, notification path | A `portal` or `webhook` channel has a URL with the scheme `http` (28.2 rule 11). The bearer key of the portal, or the header value of the webhook, and the text of each message cross the private network in clear text. A person who can read or change the traffic of that network takes the key, reads the messages or changes them. | The file always tells the choice, because each URL has a scheme that the operator writes (29.5). W20 names the channel at each start when the host is not a loopback address. `telegram` and `discord` accept no `http` URL, and `email` has no mode without TLS (28.2 rule 12). The portal limits each key to `alert.send` on its groups, and Hune never logs the key (28.2 rule 10). Residual risk: a node, a pod with the network of its host, or a fault of the network layer of the cluster sees the key and can send alerts to its groups until a rotation (31.8, procedure C). Keep the path inside one cluster, and limit it with a NetworkPolicy that lets only the pods of Hune reach the port of the portal. | AL-K16: C40 with each channel in plain HTTP, and W20. AL-C17: a send in plain HTTP. |
| T194 | Notification path | A person with `alert.write` and `alert.channel.write` points the messages of an alert to a Discord channel or a Telegram chat that the bot can reach, so that people who may not read them read them, or so that the right readers get nothing. | The right is its own action on the channel (27.5): `channel.notify` does not give it. A save asks it for each new or changed destination (27.7), and the picker routes ask it (27.8). A block with a lock closes the choice: a destination there gives `not_permitted` and the routes give `409 target_fixed`. Each destination is in the alert document, so it has a version, an author and a time (22.15). The pair freezes the destination at the open (25.8 rule 12). A text item cannot name a bot (22.2 rule 8). Residual risk: a person with the right can send each message of the alert to any target that the bot can use, and the label is text that a person writes (T203). Give the right only to the owners of the bot. | AL-A30, AL-X22 and AL-X21: the rights, the lock and the questions of the save. AL-C18, AL-C21 and AL-M47: the send with the frozen destination. |
| T195 | Credentials, availability | The read of the targets of a bot sends the token of the bot to a server, reads lists that a hostile or a broken guild or chat makes very long, and uses the rate limit that the real sends share. | The token goes only to the `base_url` of the file, in the header `Authorization` for Discord and in the request path for Telegram, and never in a log, an event, a metric or an answer (28.2 rule 10, 28.6 rule 18, 28.7 rule 18). `DISCOVERY_MAX_GUILDS`, `DISCOVERY_MAX_CHANNELS`, `DISCOVERY_MAX_CHATS`, `DISCOVERY_RESPONSE_MAX` and `DISCOVERY_BUDGET` bound the read, and a passed bound fails the read with `too_large` and never cuts a list. The names are cleaned and shown as text only. `MAX_INFLIGHT_CHANNEL_DISCOVERIES`, `DISCOVERY_MIN_SPACING` and `FIND_MIN_SPACING` bound the requests, and a `429` gives `503 server_busy`. `getUpdates` is read with no `offset`, so it never confirms an update of another reader of the bot. Residual risk: a person with the right can use the rate limit of the bot at the rate of the two spacings. | AL-C20, AL-C22, AL-C23 and AL-C26: the bounds, the failures, the update calls and the logs. AL-A28: the permits and the spacing. |
| T196 | State | A second process opens the SQLite state file of a volume, for example after a wrong mount or a second replica, and two writers change the state. | The lock file `<path>.lock` with `flock` lets one process hold the file, and a second `serve` stops at start (26.1b rule 15). At each check, Hune makes sure that the lock file and the database file are the files that it opened (26.1b rule 16). One process holds a volume (5.16). Residual risk: a network file system, or a file system with no `flock`, gives no lock. The event `store.lock_unsupported` tells it. Use a local file system, and use PostgreSQL for several replicas. | AL-T27 and AL-P31: the lock and the second process. |
| T197 | Data, credentials | A person reads the SQLite state file, or the files of the volume, and gets the copies of source data in the state tables: series keys, values, texts of the outbox. The person also gets the choice of a Discord channel. | The file has the mode 0600 (26.1b rule 7). The state holds no key or token of a channel (28.2 rule 10). The default file is in the folder `.hune/` of the volume, so a person with read access to the volume reads it. The key `alerting.state_path` puts the file outside the volume. Residual risk: a person who reads the data directory, or a copy of it, reads the state. Protect the file as the volume. | AL-T26: the mode of the file. |
| T198 | Alerts | A person changes the alert files of the seed directory (`storage.postgres.seed_path`, 5.45), for example in the image of Hune. At each start, Hune creates the alerts that the store does not hold, so a new file becomes a running alert. | The seed is create-only: it never changes, moves or deletes a document (5.45). The files pass the checks of class S before any connection to the database, and a fault stops the start. The author of each version is the subject `seed`. A class C fault opens the `error` incident, as for each alert. Residual risk: write access to the image equals `alert.write`, `source.query` and `channel.notify` on everything, as for a volume (T158). Protect the build of the image as `hune.hcl`, and run `hune check-files` before a deploy (13.19a). | AL-T36 to AL-T41: the seed (32.8b). |
| T199 | Availability | The scheduler or the dispatcher of a SQLite instance is stuck, and the process ends (26.1b rule 17). With no supervisor that restarts it, alerting stays off. With a supervisor that restarts it at once, a fault that stays gives a loop. | The event `alerting.leader.stuck` names the instance and the time (26.19). The process ends with the exit code 1, so the supervisor and the probe see the stop. The metrics and procedure B show the stop (31.8). Residual risk: the process stays down with no supervisor. Run Hune under a supervisor that restarts it with a delay, and watch the metrics from outside Hune. | AL-P32: the watchdog on SQLite. |
| T200 | Notification content | The author of an alert writes a Message or a Line that makes a link, a mention or a Markdown trick in a channel, with a value of a source in it. | A variable value is escaped for Discord (28.3 rule 26), and `allowed_mentions` stays empty (28.7 rule 2). Telegram sends plain text (28.6). The text of the author is not escaped: an author with `alert.write` can make a link or `@name` appear. The author already chooses the title of the message. Residual risk: the author of an alert can put a link in a message. Give `alert.write` to people who may write to the channel. | AL-N26, AL-N23 and AL-C29. |
| T201 | Notification path | A person with `channel.notify` and no `alert.channel.write` sends a test message to any target that a bot can reach, with the id in `to`. | The test text is fixed or is the real message of a draft, with `[TEST]`. It has no free text (28.10 rule 3). The test needs `channel.notify`, and the rate limits of 30.21 apply. The route reads no list, so it shows no name. Residual risk: such a person can post a fixed text to a target that the bot reaches, one test each `TEST_MIN_SPACING`. Give `channel.notify` on a bot only to people who may write to its targets. | AL-X23 and AL-C28. |
| T202 | Disclosure | A person learns the names of the servers, the channels and the chats of a bot, or the alerts that use a channel. | The list of the targets and the find need `alert.channel.write` (27.8). `used_by` holds only the alerts that the subject can read (30.17). A subject with no right gets `403` before the type (30.17). The names are text of other people, cleaned and cut. | AL-A28, AL-X21 and AL-X24. |
| T203 | Notification content | A person writes a `label` that differs from the `to` of a destination, so that a reader thinks that the messages go to another place. | The label is for readers and Hune never sends to it (22.2). The page writes the label from the picker, but a document that a person writes by hand can hold any label. The page shows the label, and the bot page shows the label of each destination that the pairs froze. Residual risk: a reader trusts a label. Read the `to` in the JSON view when the destination matters. | AL-V66 and AL-A31. |
| T204 | Availability | A Telegram bot has a webhook or another reader of `getUpdates`, so the list is empty or the call fails, and an author cannot find a chat. | The route gives `502 channel_failed` with `updates_unavailable` and the page says why (28.6 rule 13). The find by `@name` or id still works. No call confirms an update. | AL-C22 and B805. |
| T205 | Integrity | An author with `dashboard.write` makes folders at each save, or makes a folder with an id that another team needs. | The page makes a folder only when the name matches no folder, and the id follows the rule of 22.17 rule 6. The folder has no grant of its own, so it gives no right to write alerts in it. A folder is empty and can be deleted (11.21). Residual risk: a person with `dashboard.write` can make many folders, as `POST /api/folders` already allows. `MAX_FOLDERS` bounds them (5.7). | AL-A32 and B816. |

### 31.6 The mode open

27.17 gives the features that the mode `open` changes, and T187 gives its residual risk. The operator MUST apply 12.6.

### 31.7 What alerting does not protect

Each residual risk is in the column "Control" of 31.5. Examples are T152, T153, T155, T158, T163, T168, T172, T187, T190, T192, T193, T194, T195, T196, T197, T198 and T199. Also, a `recovered` row that fails at its last attempt is lost (28.9). 28.5 rule 6 gives the risk of a webhook receiver.

### 31.8 Procedures of the operator

**Procedure A: a flood of messages.** Do these steps.

1. Find the alert in the band of open incidents, or in `hune_alert_notifications_total` for each channel.
2. Silence the alert (`alert.control`), with an end that covers the work. For many alerts of one folder, silence the folder.
3. To stop the runs too, disable the alert with the control route. With a read-only volume, set `"enabled": false` in its file.
4. Correct `fire_after`, `keep_firing_for`, the levels or the query. Then enable the alert.
5. To stop all alerts, set `alerting.enabled = false`, run `hune check-config`, and restart one pod at a time (13.26).

**Procedure B: a stuck leader or a stop.** The module cannot send a message about its own stop (T168). Do these steps.

1. Watch two metrics from outside Hune, on a path that does not use Hune.
2. The sum of `hune_alert_leader` over the pods MUST be 1. Alert on another sum for 5 minutes.
3. The newest `hune_alert_last_tick_timestamp_seconds` MUST be less than 60 s old. Alert on an older tick.
4. A stuck PostgreSQL leader gives up its lock after `LEADER_STUCK` (26.10). Read the events `alerting.leader.lost` and `alerting.leader.acquired`.
5. When the tick stays old after `LEADER_STUCK`, restart the pod of the leader. Another pod takes the lock after `LEADER_RETRY`.
6. A SQLite instance ends its own process after `LEADER_STUCK` and writes the event `alerting.leader.stuck`. Make sure that the supervisor restarts it.

**Procedure C: a bad or leaked channel key.** The channel page shows the failures of a refused key, for example `status 403 forbidden_group, 1 attempt: final`. Do these steps.

1. For a leak, revoke the key at its source first. The source is the bot, the Discord webhook, the portal, the SMTP login or the API of the webhook.
2. Make a key at the source, and write it in the file or the variable that the block names.
3. Restart each pod (14.21). Hune reads each secret one time, at start (12.10).
4. Send a test to the channel (28.10).
5. The rows that failed in the meantime are `failed`. The next `repeat` of each open incident reaches the channel again (25.12).

**Procedure D: the state database away.** The runs pause, and nothing is lost in silence (26.15). The dashboards serve from the catalog, and so do the alert files of a volume. A silence create gets `503 alerting_unavailable` (30.19). With a PostgreSQL store, a save of an alert gets `503 storage_unavailable`. A SQLite file is away when the disk is full, damaged or read-only. Do these steps.

1. Read the event `alerting.paused` and the metric `hune_alert_paused`.
2. Tell the people on call through a path that does not use Hune: no alert fires in the pause.
3. Bring the state database back: PostgreSQL, or the disk of the SQLite file. Hune writes `alerting.resumed`, each overdue alert runs one time (26.11), and the rows of the outbox go out.

**Procedure E: an author loses a grant.** The PDP checks at save only (T153). Do these steps.

1. Remove the grants of the person in the policy of the PDP.
2. Find the alerts that the person saved: read the author of each version in the history (22.19). For an outside change of a volume alert, read the history of the volume.
3. Disable each alert with the control route, or delete it. With a read-only volume, change or remove its file.
4. In the mode `open`, the author is `-`, and this step finds nobody. Read the history of each alert and ask the team.

## 32. Tests and conformance of alerting

Section 32 gives the tests of the alert module. It continues section 16, and its rules add to the rules of 16.1. The vectors of 23.27 to 23.29, 25.17 and 28.12 run as 32.3 says.

### 32.1 Rules for every test

The rules of 16.1 apply to each test of this section. These rules apply too:

1. No test calls a real channel service: a portal, a Telegram or Discord server, an email provider or a webhook receiver. Each type has a local fake server (32.7).
2. Hune reads the time through the `Clock` of 26.2. The groups AL-V, AL-G, AL-Q, AL-M, AL-N and AL-R run in the process of the test, with a fake `Clock`. They never wait for `every`, `after`, `alerting.group_window` or `alerting.repeat_interval`.
3. The compose groups run the test build of the binary with the real clock. The test build has the Cargo feature `test-hooks`, as a factory of 5.33 item 3 has hooks. A hook sets `wall()`, or sets a constant of 26.2 to a test value. A hook also stops the ticks of the scheduler or of the dispatcher, or injects a fault at a named point of 26.12 to 26.14.
4. The hooks take their orders on a Unix socket that the argument `--test-hooks <path>` names. Only the test build accepts this argument. The release build of 17.2 has no feature `test-hooks`, and the job `image` checks that the release binary refuses the argument.
5. A compose case uses small values of the keys of 29.4, for example `alerting.min_interval` = `"1s"`, `alerting.group_window` = `"1s"` and `alerting.repeat_interval` = `"1m"`. A wait of a case is at most three times the key or the constant that it waits for.
6. A case file and this text never hold a raw control character other than LF. They also never hold a raw character U+200B to U+200F, U+202A to U+202E, U+2028, U+2029 or U+2066 to U+2069. A case file holds the JSON escape, such as `\u202E`, and the test decodes it before it builds the input. This text writes the name of the character, such as [U+202E].
7. A test holds no real key. A token of a fixture is a fake text that starts with `test-token-`, such as `test-token-0001`. The hosts are `example.org`, `example.net` and their subdomains, and the addresses are the documentation ranges of 16.18.
8. A case names the paragraph or the vector that it checks. A case that expects an error checks the HTTP status and the code of 30.19, 27.19 or 6.8.
9. A case id is `AL-`, the letter of its group (32.2) and two digits. A browser case id is in the block B700 to B839 (21.7). A case id never changes. A new case takes the next free number of its group, and the number of a removed case stays unused.
10. The column "Job" of a case table gives the CI job of the case (16.17, 32.18). A table with no such column runs in the job of its group (32.2).

### 32.2 Test layers and groups

| Layer | Group | What it checks | Where it runs | CI job (16.17, 32.18) |
|---|---|---|---|---|
| Document validator | AL-V | The checks of 22.4 and the codes of 23.25 (23.27): AL-V01 to AL-V76 | builder container | `rust` |
| Expressions | AL-G | The frames, Reduce, Math, Resample, Threshold and the condition (23.28): AL-G01 to AL-G48 | builder container | `rust` |
| Math parser | AL-Q | The grammar and the limits of 23.16 (23.29) | builder container | `rust` |
| State machine | AL-M | The series, the incidents, the levels, the escalation and the silences (25.17): AL-M01 to AL-M49 | builder container, with the fake clock and a fake dispatcher | `rust` |
| Message texts | AL-N | The texts, the escapes and the fit of 28.3 to 28.10 (28.12) | builder container | `rust` |
| Shared vectors | FE-06, FE-14, FE-200 to FE-202 | The Rust copies of 9.15, 9.22 and 23.10 against the page (32.4) | builder container; browser test image | `rust`; `frontend` |
| Seeded random | AL-R | The properties of 32.5 | builder container | `rust`, `nightly` |
| Scheduler and leader | AL-P | One pod, two pods, a failover, PostgreSQL away, the checks of a stored alert, a read-only volume (32.6) | `tests/compose/alerting.yaml` | `alerting`; the long cases in `nightly` |
| Scheduler on SQLite | AL-P28 to AL-P32 | A volume with the SQLite state file: the leader, the alert routes, a read-only volume, the locks (32.6) | builder container | `rust` |
| Channels | AL-C | The five types against their fake servers, and the renderer (32.7) | builder container; `tests/compose/alerting.yaml` | `rust`; `alerting` |
| Store and state database | AL-T01 to AL-T20 | Step 4, the rights, the window, the retention, the tools and the state database of PostgreSQL. The common tests of an alert run on PostgreSQL and on the volume (32.8) | `tests/compose/store.yaml`; builder container | `store` |
| Schema step 6 | AL-T42 to AL-T49 | The destination in the pairs and the outbox rows, the keys, the window, the lint and the SQLite rebuild (32.8c) | `tests/compose/store.yaml`; builder container | `store`, `rust` |
| SQLite state file | AL-T21 to AL-T35 | The vendored library, the schema, the open, the lock, the crash, the bounds and the state tables on SQLite (32.8a) | builder container | `rust`, `store` |
| Seed | AL-T36 to AL-T41 | The create-only seed of `storage.postgres.seed_path` (32.8b) | builder container; PostgreSQL of `tests/ci/pgwire.sh` | `rust`; `pgwire` |
| API | AL-A | Each route of 30.3 (32.9) | `tests/compose/api.yaml` | `api` |
| Access | AL-X | Each question of 27.8, the display filter and the mode `open` (32.10) | `tests/compose/api.yaml`, with `fake-pdp` | `api` |
| Configuration | AL-K | The keys, the contradictions and the warnings of section 29 (32.11) | builder container and the binary | `rust`; AL-K10 in `api` |
| Fuzz | AL-F | Five targets of `fuzz/` (32.12) | `fuzz/` | `nightly` with `--local` (16.16) |
| Load | AL-L | 1,000 alerts beside the viewers of 16.16 (32.13) | `tests/load/alerting.sh` | `load`, by hand |
| PostgreSQL failover | FA1 to FA6 | The test of 16.11 with alerting on (32.14) | `tests/failover/compose.yaml` | `failover` |
| Front-end units | FE-203 to FE-212 | The pure functions of `web/js/alert/` (32.15) | browser test image | `frontend` |
| Browser | B700 to B799, B800 to B824 | The pages of section 30a (32.16, 32.17) | `tests/compose/browser.yaml` | `browser` |

### 32.3 The conformance vectors and their files

The vectors of 23.27, 23.28, 23.29, 25.17 and 28.12 are data. Each group has one file under `tests/golden/alert/`, and its Rust test reads the file as it is.

| Group | File | Code under test | Members of a case |
|---|---|---|---|
| AL-V | `AL-V-validator.json` | The validator of 22.4, steps 2 to 9 | `id`; `patch`, the changes of 23.27 on the base alert; `expect`: `"valid"`, or the list of `pointer`, `code`, `line` and `column` in the order of the result |
| AL-G | `AL-G-expressions.json` | The frame rules of 23.9 and 23.10, and the evaluator of 23.13 | `id`; `inputs`, refs or frames; `keys`, the values of `alerting.max_series` and `alerting.max_cells` that the vector names, also below the ranges of 29.4; `expressions`; `expect`: the items of the last ref, or `run` with `class`, `code` and `ref` (also the class `no_data`, 24.5 rule 4) |
| AL-Q | `AL-Q-math.json` | The Math parser of 23.16 | `id`; `text`; `refs`; `expect`: `tree` in the prefix notation of 23.29, or `code` and `column` |
| AL-M | `AL-M-state.json` | The machine of 25.2 to 25.13 and the render checks of 26.13 | `id`; the changes of the defaults of 25.17; `events`, each with `at`, `event` and the expected `series`, `incidents` and `rows` after the event |
| AL-N | `AL-N-messages.json` | The renderer of 28.3 to 28.10 | `id`; `type`; the inputs of the row; `expect`: the bytes of the text, or of the JSON body for `webhook` |

1. The base alert of AL-V is the worked example of 22.23, with its fixture `tests/fixtures/alerts/api-errors.alert.json`. The configuration of 23.27 is `tests/golden/alert/config.hcl`, with its sources, its channels and `alerting.min_interval`.
2. In each file, NaN, +Inf and -Inf are the texts `"nan"`, `"inf"` and `"-inf"`, as in FE-200 (23.12). A number compares by the bits of its double.
3. AL-M uses the fake clock of 26.2 and a fake dispatcher that renders and sends each row at its due time (25.17). The test compares the state after each event, not only at the end.
4. A test fails on a member of a case that it does not know, and on a case with no expected member. Thus a case cannot pass in silence.
5. The check "Vector ids" of 32.18 compares the ids of each file with the ids of the table of its paragraph. A vector and its row change in the same change.
6. A crash that a fuzz target finds (32.12) becomes a vector of its group, with the next free id.
7. AL-V compares no message text. The page shows the message of the server (30a.13), and the code and the pointer are the contract.

### 32.4 The shared vector files of the front end

The Rust copies of 23.12 and 28.11 read the vector files of the page. One file serves both copies, so the two copies cannot differ in silence (T164).

| File | Rust test (job `rust`) | JavaScript test (job `frontend`) | Paragraph |
|---|---|---|---|
| `FE-14-long-to-wide.json` | Each case through the Rust long-to-wide, with no member `names` | The front test of 9.22 | 23.12 |
| `FE-200-alert-frames.json` | Each case through the rule of 23.9: `wide` and `series`, or `code` | The member `wide` of each case through `longToWide` | 23.12 |
| `FE-201-alert-table.json` | Each case through the rule of 23.10: `numbers` or `code` | None: the page has no copy of the rule | 23.12 |
| `FE-06-units.json` | The items of `cases` with no member `exact`, the items of `toFixed` and `autoDecimals`, and the items of `time` with `zone` = `utc` | The front tests of 9.15 | 28.11 |
| `FE-06-units-h.json` | The table `units`. The list `display` needs the page, so the test skips it. | `fe06_units_h.test.mjs` | 28.11 |
| `FE-202-alert-value-text.json` | The lists `cases` and `message` | The list `cases` through `formatNumber`, with no decimals | 28.11 |
| `FE-203` to `FE-209` | None | The functions of `alert/model.js` (32.15) | 30a.1 rule 5 |
| `FE-210-alert-message.json` | The renderer of 28.3 with the cases of AL-N23, AL-N26, AL-N28, AL-N29 and AL-N30 | The preview of the Message section through `alert/message.js` | 28.3, 30a.12b |
| `FE-211-folder-id.json` | None: the server makes no id | The derived id of a folder name, the match with a folder, and each error (22.17 rule 6) | 22.17, 30a.12a |

1. The files stay in `tests/frontend/vectors/`. The Rust tests read them by their path from the root of the repository, in the builder container.
2. Neither test holds its own copy of a case. A change of a rule adds its case to the file first, and the copy that does not follow it then fails.
3. Each test fails on an unknown member and on a case with no expected member (23.12). The job `rust` and the job `frontend` both fail when a case of a shared file fails.

### 32.5 Seeded random properties (AL-R)

The rules of 16.4 apply. The generator is a dev-dependency, and a seed gives the same cases on each platform. The job `rust` runs the seeds 1 to 64 with 5,000 cases each. The job `nightly` runs 1,000 seeds with 20,000 cases each. `HUNE_TEST_SEED` runs one seed again, and a failure prints the seed and the smallest failed case.

| Case | Property |
|---|---|
| AL-R01 | The Math parser is total (23.16). The generator writes texts of 0 to 1,100 bytes from digits, `$`, ref names, operators, parentheses, function names, `.`, `e`, blanks, letters outside ASCII and U+2028. For each text, the parser gives one tree, or one error with a code of 23.25 and a column from 1 to the length plus 1. The column is `null` for the two errors of 23.16 rule 1: an empty text and a text above 1,024 bytes. It never panics. A tree has at most `MAX_MATH_TOKENS` tokens and a depth of `MAX_MATH_DEPTH` at most. |
| AL-R02 | The round trip of a Math tree (23.16). The generator builds a tree within the limits. The test prints it two times: with parentheses around each operation, and with the fewest parentheses that the precedence table needs. Both texts parse to the tree. The printer is a part of the test, because Hune keeps the text of the author. |
| AL-R03 | The Math values agree with a model (23.15, 23.17). For each tree and each set of `numbers` items with no labels, the evaluator gives the bits of a direct evaluation in the test: the operations of IEEE 754, `%` with the sign of the left operand, `round` half away from zero, `null` through each operator except the `is_*` functions, and 1 or 0 for a comparison. |
| AL-R04 | Reduce and Resample agree with a model (23.14, 23.18). For each series of 0 to 300 samples with NaN, infinities and `null` cells, each function in each mode gives the value of a plain loop in the test. A Resample point starts at a multiple of `window` from the epoch, and an empty window gives no point. |
| AL-R05 | The state machine agrees with a model (25.2 to 25.12). The generator makes 1 to 200 events for one alert. One event counts as one case of the seed, and a seed takes the events of new alerts until it has its cases. The events are: decided runs with 0 to 8 series, failed runs and runs with no data, each failure option, each value class of `fire_after` and `keep_firing_for`, silences, a disable and an edit. A model in the test applies the tables of 25.2 row by row, with no store. The series, the incidents, their levels and the outbox rows equal the model after each event. |
| AL-R06 | The invariants of the state hold after each event of AL-R05. At most one incident of each kind is open (25.4), and a closed incident never opens again. A pair has at most one `opened` row (25.9), and the `seq` of its rows grows. A `recovered` row ends `sent` only for a pair with a `sent` row, else it ends `suppressed` with `never_opened` (25.10), and no silence suppresses it (D172). The series rows are at most `MAX_SERIES_ROWS_FACTOR` times `alerting.max_series`, or the run has the code `too_many_series` (25.2 rule 9). |
| AL-R07 | The canonical form is a fixed point (22.7). The generator builds valid alerts within the tables of 22.2 and 23.3 to 23.19, in a random member order, with random white space and escapes. The canonical bytes parse to the same alert and give the same bytes again. The etag is the SHA-256 of these bytes, and two inputs that differ only in member order or white space give one etag. |
| AL-R08 | The pre-pass never reads less than the validator (27.9). The generator changes valid alerts: a member two times, a `lookup` in a query, a value that is not a string, items above the parse limits. For each document that the validator accepts, each source and each channel of the alert is in the output of the pre-pass. |

### 32.6 Scheduler, leader and the state database away (AL-P)

The project `tests/compose/alerting.yaml` holds PostgreSQL 18 with the two roles of 5.25 and a TCP proxy in front of it. It holds PgBouncer in transaction mode for AL-P08. It also holds the instances `hune-a` and `hune-b` of the test build, ClickHouse with the seed data of 16.8, the fake channels and `fake-pdp`. Each image is in `tests/images.lock` (16.1).

- PostgreSQL logs each write statement with the pid of its backend (`log_statement = 'mod'`, `%p` in `log_line_prefix`). The checker reads this log for the cases of the lock.
- The files `tests/compose/alerting/*.hcl` give the configuration of each case. A case that needs other key values starts the pods again with its own file. A case of the job `nightly` takes more than 30 s.
- For AL-P21 to AL-P24, the project also holds the database `hune_alerting` with its two roles. It holds the instances `hune-c` and `hune-d` with `storage.read_only = true`, `alerting.postgres` and one read-only volume of alert files each (26.1a).
- AL-P28 to AL-P32 need no PostgreSQL and no compose project. They run in the module `server::tests::alert_sqlite` of the crate `hune`, with a fake source and a fake channel, in the job `rust`.

| Case | Job | Check |
|---|---|---|
| AL-P01 | `alerting` | One pod with alerting on takes the lock, writes `alerting.leader.acquired` and sets `hune_alert_leader` to 1. The body of `/readyz` has `alerting` = `leader` (26.16). An alert with `every` = `"1s"` runs at each time of its grid, with one row of the run log for each time (26.11 rule 5, 24.10). |
| AL-P02 | `alerting` | Two pods start together on empty alert tables. At each sample of 100 ms after the first lock, the sum of `hune_alert_leader` is 1, and the other pod has `follower` in `/readyz`. No two rows of the run log of one alert have the same `run_at`. |
| AL-P03 | `alerting` | SIGKILL of the leader. The other pod leads within 25 s plus `LEADER_RETRY` plus 10 s (26.10 rule 14). Each open incident and each member stays. Each `pending` row goes out one time or two times, never zero times (26.14). |
| AL-P04 | `alerting` | A leader change in an escalation. An alert with the steps `"0m"` and `"1m"` fires, step 1 is `sent`, and the leader dies before step 2 is due. The new leader sends step 2 at its `due_at`, with no other delay, and does not send step 1 again. With the kill between the send of step 1 and its second transaction (26.14), the fake portal gets step 1 two times with one `Idempotency-Key`. |
| AL-P05 | `alerting` | SIGTERM of the only pod. At step 1 of 14.13 it starts no run and no send, and at step 6 it unlocks and writes `alerting.leader.lost` with `stop` (26.18). After the start, each overdue alert runs one time: the run log has no row for the missed times of the grid (26.11 rule 8). |
| AL-P06 | `alerting` | PostgreSQL away: the proxy cuts the connections. The pod writes `alerting.paused` one time, sets `hune_alert_paused` to 1 and runs no alert (26.15). `/readyz` stays 200, and the dashboards serve from the catalog. The state routes give `503 alerting_unavailable`, and the list gives `status` = `null` (30.1 rule 6). After the return, `alerting.resumed` has `paused_seconds`, each overdue alert runs one time, and no row is lost. |
| AL-P07 | `alerting` | A session of the application role takes `LEADER_LOCK_KEY` and keeps it. No pod leads, and the sum of `hune_alert_leader` is 0. After the release, one pod leads within `LEADER_RETRY` plus 5 s. |
| AL-P08 | `nightly` | Hune behind PgBouncer. A pod that gets `true` on the pooled backend of another pod fails the check of 26.10 rule 4: `alerting.leader.refused` with `lock_not_granted`, then a wait of `LEADER_REFUSED_WAIT`. A state transaction that the pooler sends to another backend fails the fence of 26.10 rule 11. It rolls back, `alerting.leader.lost` has `fence_failed`, and no state row changes. |
| AL-P09 | `nightly` | The proxy cuts the lock session of the leader with no reset. The old leader commits nothing after the cut (26.10 rule 8). The new leader writes after the end of the old session. The log of PostgreSQL shows no writes of two lock sessions in one interval. |
| AL-P10 | `alerting` | The watchdog. A hook stops the ticks of the scheduler for `LEADER_STUCK` plus 5 s while the session lives. The leader closes its lock session and writes `alerting.leader.lost` with `stuck`, and `hune_alert_last_tick_timestamp_seconds` stops. The other pod leads (26.10 rule 12). |
| AL-P11 | `alerting` | The spread of the start times: 100 alerts with `every` = `"1m"`. Each `run_at` is a time of the grid of 26.11 rule 5, which the test computes from the SHA-256 of the uid. After a leader change, each alert stays on its grid. |
| AL-P12 | `alerting` | Slots and overlap. With `alerting.max_concurrent_evaluations` = 3, 10 alerts with a query of 2 s are due at one time. `hune_alert_runs_in_flight` is never above 3. A run longer than `every` never overlaps the next run of its alert, and `next_run_at` is the first time of the grid after its end (26.11 rules 4 and 6). |
| AL-P13 | `alerting` | The deadlines of 24.3. With `alerting.max_evaluation_time` = `"1s"` and a query of 3 s, the run has the class `error`, the code `evaluation_timeout` and no ref. The dropped query writes `query.run` with `cancelled` and 499. With a source whose `max_execution_time` stops the query first, the code is `timeout` with the ref of the query. |
| AL-P14 | `alerting` | `MAX_IN_FLIGHT`. An alert with 8 queries of 1 s has at most 4 queries in flight, in the query log of ClickHouse (24.3 rule 2). When the queries B and D fail, in either time order, the code and the ref are those of B (24.5 rule 3). |
| AL-P15 | `alerting` | A class C fault of a stored alert (22.5): a channel of `notify` leaves the file, a source leaves the file, `alerting.min_interval` rises above `every`, or the test deletes the folder with SQL. The alert is not scheduled. In one transaction, the run record gets `not_run`, the member `run` is `firing`, and the `error` incident opens at once with the reason text of 24.12. The channels that exist get `ERROR`. `alert.run.failed` has the class `not_run`, and `hune_alert_alerts{state="not_run"}` counts the alert. The alert file of the read-only volume gets the same result (T158). |
| AL-P16 | `alerting` | The end of the fault of AL-P15. A second poll with the same etag and the same code writes no row and no event (26.11 rule 12). After a restart with the channel back, the alert is due at once, and the member `run` leaves at the first decided run (25.14 rule 5). |
| AL-P17 | `alerting` | A stored invalid entry (26.11 rule 13). The test writes a document that fails a class S check into `hune_alerts` with SQL, while the alert has an open incident. The alert is not scheduled. Hune writes no run record, no run log row and no transition for it, and no incident opens. The open incident, its pairs, its rows and the series rows stay. `hune_alert_alerts{state="invalid"}` counts it, and the list gives `error` with the reason of 24.12 (30.4). |
| AL-P18 | `alerting` | A class 23 error. A hook injects a unique violation into the write of a run. The transaction rolls back, and Hune does not repeat it. A second transaction writes the run record and the run log row with `internal_error` and the effect `error`. It gives a breach to the incident member `run` only, so the `error` incident opens after `fire_after`, and no series row changes. `hune_alert_state_write_failures_total` grows by 1, the leadership stays, and the next alerts run (26.12 rules 4 and 5). |
| AL-P19 | `alerting` | An edit, a disable, an enable and a delete of an alert with an open incident (25.14). The edit keeps the incident. The disable closes it, and the `recovered` rows have the line `closed: alert disabled`. The reconcile removes the series rows and the run row (26.11 rule 2). After the enable, the alert has no state (24.8). A disable and an enable inside one poll interval give the result of two polls (26.11). |
| AL-P20 | `alerting` | A step of the clock (26.2 rule 3). A hook moves `wall()` back by 1 h, then forward by 2 h, while an alert with two escalation steps fires. The waits that `mono()` measures keep their length. After the step back, the alert runs within `every`, each `pending` row waits its longest wait at most, and `hune_alert_clock_skew_total` grows (26.11 rule 9, 26.13 rule 10). No row goes out two times, no row is lost, and no two rows of the run log of the alert have one `run_at` (T172). |
| AL-P21 | `alerting` | A read-only volume with `alerting.postgres` (26.1a, 25.14 rules 10 to 13). One of `hune-c` and `hune-d` leads, and the sum of `hune_alert_leader` is 1. The file of an alert with an open incident changes on both volumes: an edit of the title, `enabled` = `false`, a move to another folder, then a removal. The edit and the move keep the incident. The disable and the removal close it, with the lines `closed: alert disabled` and `closed: alert deleted`. A file that comes back has no state. A leader change between two versions of a file applies each version in turn (T192). |
| AL-P22 | `alerting` | The schema work of the state database (26.1a rules 6 to 10). On the empty database `hune_alerting`, the first pod makes schema 4 and writes `store.schema.created` with `block` = `alerting.postgres`. The second pod writes `store.schema.current`. While a test session holds the schema lock, `/readyz` is 200, the dashboards and the alert files serve, `/readyz` has `alerting` = `paused`, and `alerting.paused` has `schema_waiting`. After the release, one pod leads. A database with a table that is not of Hune stops the process with `store.schema.refused` and exit code 1 (T190). |
| AL-P23 | `alerting` | The alert files after the start (5.44, 25.14 rules 11 and 12). A file that becomes not valid keeps its last valid content: the leader runs it, the API gives `stale` with `file_invalid`, and `hune_store_invalid_files` counts it. A file with a class C fault after a rescan gets the result of AL-P15. A file that leaves while no pod leads gets the row `delete` at the next leader. A file that is not valid at a start stops the start (5.43). |
| AL-P24 | `alerting` | The window of the state database (26.1a rule 12). A test session writes a version row with a `min_reader` above the schema number of the binary. Each pod stops with `store.schema.refused` and exit code 1, within `LEADER_RETRY` plus 5 s. |
| AL-P25 | `alerting` | A leader after a leader with a clock ahead (26.11 rule 9, 26.13 rule 10). Leader A has a clock 1 h ahead and opens an incident of an alert with `every` = `"2s"`. Then leader B with a correct clock leads. The alert runs within `every` plus `SCHEDULER_TICK`. After one tick of the dispatcher, the `opened` row waits `alerting.group_window` at most. `hune_alert_clock_skew_total` is 1 for `runs` and 1 for `outbox`. A test of the store gives the longest wait of each kind of row (T172). |
| AL-P26 | `alerting` | The watchdog with a stuck runtime (26.10 rule 12). The leader runs in a runtime with one worker, and a hook blocks this worker at the first tick of the scheduler. Within `LEADER_STUCK` plus 10 s, the server ends the lock session, and a second session takes the lock while the worker is still blocked. The test runs with TLS and without TLS (T168). A test of the store reads the settings of the socket of the session (26.10 rule 2). |
| AL-P27 | `alerting` | The start of an alert in line (26.11 rule 3). With `alerting.max_concurrent_evaluations` = 2 and a tick of 2 s, 12 alerts that are due at once all have a run row within 6 s. One start for each tick would need 12 s. |
| AL-P28 | `rust` | The leader of a SQLite state file (26.1b rule 17). An editable volume with no key `alerting.state_path` leads at once: `alerting.leader.acquired` has `backend_pid` equal to `null`, and `hune_alert_state_backend{backend="sqlite"}` is 1. The file `.hune/state.sqlite3` and the lock `.hune/lock` exist. A create over HTTP, then the run of a fake source with a critical value, send one message through the fake channel. The routes of the alert, of the incidents and of the sends of the channel read the state of the file. No log line holds the URL or the key of the channel. The stop writes `alerting.leader.lost` with `stop`, and never `alerting.leader.stuck`. |
| AL-P29 | `rust` | The alert routes on an editable volume (22.10, 30.5 to 30.9). A create, a read, a save, a control and a delete write, read and remove the file `<uid>.alert.json` with the etags and the version numbers of 22.10 rules 10 to 12. The history route lists the versions that the store keeps. |
| AL-P30 | `rust` | A read-only volume with `alerting.state_path` outside the volume (26.1b rule 3). The volume gets no file: no `.hune` and no history directory. The alert file runs and sends a message. The item has `read_only` equal to `true` and `access.write` equal to `false`. A create, a save, a delete, a move and a control each give `403 read_only_store`. A silence and the values of the chart work. |
| AL-P31 | `rust` | The locks. A second `serve` on an editable volume, on a read-only volume and on one state file stops at start with the step `store.open` or the code `alert_state.sqlite.locked`. The message names `storage.volume.path` or `alerting.state_path` and the path. The first server still serves. A tool that opens the read-only volume with no lock reads it while `serve` runs (26.1b rule 19). |
| AL-P32 | `rust` | The watchdog on SQLite (26.1b rule 17). A stuck scheduler gives the line `alerting.leader.stuck` with `instance`, `backend` and `stuck_ms`, and then the call of the end handle. The test uses a handle that sets a flag, and the real handle ends the process with the exit code 1 (T199). |

### 32.7 Channels (AL-C)

The service `fake-channels` of the project serves the five types. It has the network aliases of the hosts of the fixture channels: `telegram.example.org`, `discord.example.org`, `portal.example.org`, `hooks.example.org` and `smtp.example.org`. Its certificates come from the test CA, which is the content of `alerting.ca_file`. For AL-C17, it also serves the routes of `portal` and `webhook` in plain HTTP on port 8080, with the network alias `plain.example.org`.

- The routes are `/bot<token>/sendMessage`, `/bot<token>/getMe`, `/bot<token>/getUpdates`, `/bot<token>/getChat`, `/bot<token>/getChatMember`, `/api/webhooks/<id>/<token>`, `/api/v1/alerts` and `/v1/alerts`. It also has the Discord bot routes of 28.7 and an SMTP server for implicit TLS and for STARTTLS.
- A case sets the answer of a route. The answer can be a status with a body, a delay, a body above `CHANNEL_RESPONSE_MAX`, or an answer that is not HTTP. It can also be a certificate of another CA or of another name, or an SMTP reply. The server records each request with its headers and its body. The cases of the renderer run in the job `rust`, with no server.

| Case | Job | Check |
|---|---|---|
| AL-C01 | `alerting` | `portal` (28.4). The request has `Authorization: Bearer` with the key of `api_key_file`, the body with `group` and `title`, `Idempotency-Key: hune-<row id>` and `User-Agent: hune/<version>`. `201` keeps `targets`. `200` with `"duplicate": true` is a success, and `200` with no such member is the class `protocol` (28.9). |
| AL-C02 | `alerting` | `webhook` (28.5). The body equals the bytes of AL-N18. The header value comes from `header_value_file`, and in a second start from `header_value_env`. Each attempt of a row has the same `Idempotency-Key`. |
| AL-C03 | `alerting` | `telegram` (28.6). The path holds the token. The body has `link_preview_options`, and no `parse_mode` and no `entities`. `200` with `"ok": false` and `error_code` 400 is `rejected` and final. The same answer with 429 or 502 is tried again. |
| AL-C04 | `alerting` | `discord` (28.7). The body has `allowed_mentions` with an empty `parse`, and `flags` = 4. For the input of AL-N09, the text equals AL-N10. `204` is a success. |
| AL-C05 | `alerting` | `email` (28.8), with `tls_mode` = `"implicit"` and then `"starttls"`. The commands come in the order of rule 3, and the headers in the order of rule 5. The subject has encoded words, and the body is base64 with CRLF. A refused `RCPT TO` stops the attempt before `DATA`. A server with no `STARTTLS` gives `tls` and gets no other command. `4xx` is tried again, and `5xx` is final with its enhanced code. |
| AL-C06 | `alerting` | TLS (28.2). A certificate of another CA, and a certificate of another name, each give the class `tls`. With `SSL_CERT_FILE` set to a CA that signs the fake server, the result is the same: Hune reads no system store and no variable (12.14). |
| AL-C07 | `alerting` | Retry and backoff (28.9). With 5xx answers and the constants of 26.2 scaled by a hook, a row gets 6 attempts at the waits of `NOTIFY_BACKOFF`, then the status `failed`. Each attempt sends the same frozen bytes (28.3 rule 2). `Retry-After: 3600` changes nothing. The last `notification.failed` has `final` = `true` at the level `error`. |
| AL-C08 | `alerting` | The table of 28.9 rule 2 for each type: each success, each status that Hune tries again and each final status. A status 3xx is final, and Hune follows no redirect (28.2 rule 8). |
| AL-C09 | `alerting` | The bounds of an answer (T183). A body above `CHANNEL_RESPONSE_MAX`, an answer that is not HTTP, and a JSON body of depth 1,000 give `protocol`. A body that stops for longer than `timeout` gives `timeout`. |
| AL-C10 | `alerting` | The delivery texts of 28.9 rule 8 from real attempts: `status 201, 1 attempt`, `status 403 forbidden_group, 1 attempt: final`, `status 502, 6 attempts in <n> s`, `unknown_channel, 0 attempts: final` and `not sent: silenced`. The row keeps `first_attempt_at`, `remote_code`, `final_failure` and `targets` (28.9 rule 6, 26.3). A remote code outside the forms of rule 7 is `null`. |
| AL-C11 | `rust` | The rule of fit (28.3 rules 14 and 15) on the inputs of AL-N12. A text whose length is the limit of the type goes whole, and one more unit lists one series less. A character outside the BMP counts two units. No key, value or title is cut. |
| AL-C12 | `rust` | The longest text with no series line in the table of 28.3 has 1,458 units or fewer. So the case `L` = 0 always fits the limit of `discord`. |
| AL-C13 | `alerting` | Hostile keys from end to end. A ClickHouse query gives the labels of AL-N09, and the bodies at the fake `telegram` and `discord` equal the vectors. A label that holds U+202E gives the run fault `bad_series_key`, and a key of 513 bytes gives `series_key_too_long` (24.6). No message holds the key. |
| AL-C14 | `alerting` | The test send of each type (28.10): the fixed text of AL-N20, one attempt, and `Idempotency-Key` `hune-test-` with a UUID version 7. The state tables do not change. A follower pod sends it. A failure gives `502 channel_failed` with the class, the status and the remote code, and with no URL and no key. |
| AL-C15 | `alerting` | No secret leaves (28.2 rule 10). After the run of the group, the logs, the events, `/metrics`, the answers of 30.15 and 30.17, and `print-config` hold no fake token, no channel URL, no header value, no password, no message text and no series key. |
| AL-C16 | `alerting` | A channel that leaves the file between the creation of a row and its send. The row ends `failed` with `unknown_channel` and 0 attempts (26.13). |
| AL-C17 | `alerting` | Plain HTTP (28.2 rule 11). A file has one `portal` channel and one `webhook` channel with URLs on `http://plain.example.org:8080`, and no key `alerting.ca_file`. The fake server gets the request of AL-C01 and the body of AL-C02 in plain HTTP, with the same headers. The retry of 28.9 and the test send of 28.10 work as with TLS. The start log has W20 for each channel. A closed port gives the class `connect`, and no attempt gives the class `tls`. |
| AL-C18 | `alerting` | The bot form of `discord` (28.7 rules 10 and 11). The request is `POST /channels/<id>/messages` with `Authorization: Bot <token>`, the body of the webhook form and `User-Agent`. `200` is a success. The id in the path is `dest` of the row. With `channel_id` in the file, the lock wins over `dest`, and the row keeps `dest`. With neither a lock nor `dest`, the row ends `failed` with `unknown_channel`, 0 attempts and no request (28.9, 26.13 check 5). |
| AL-C19 | `rust` | The permission algorithm of 28.7 rule 13. The table of the worked example gives the five results. More cases: the owner of the guild, `ADMINISTRATOR`, the overwrite of a role that denies and the overwrite of another role that allows, an overwrite of a member that denies, a deny and an allow of the same bit in one overwrite, a channel of type 4 and a channel of type 15, a value above 2^53 in decimal text, and a role that the bot does not have. The discovery of 28.7 rules 14 to 17 on `fake-channels` gives the loose channels and the categories in the order of `position` then id, a category with no kept channel absent, `hidden` for each guild, `empty` for no guild and for no usable channel, the labels with the cut names and the character U+2026, a guild that appears two times once, and a name with a control character, a name of 150 characters and an empty name. |
| AL-C20 | `alerting` | The bounds and the failures of the discovery (28.7 rule 14, T195), for Discord and for Telegram. `401`, `403`, `500` and a redirect give `status`. A `429` gives `503 server_busy` with `Retry-After` from the header, and 1 for a header that is absent or bad. A body that is not JSON and a bad id give `protocol`. More than `DISCOVERY_MAX_GUILDS` guilds, more than `DISCOVERY_MAX_CHANNELS` channels, more than `DISCOVERY_MAX_CHATS` chats and a body above `DISCOVERY_RESPONSE_MAX` give `too_large`. A slow server gives `timeout`, at `timeout` for one request and at `DISCOVERY_BUDGET` for the whole read. After the run of the group, the logs, the events, the metrics and the answers hold no token, no name and no id of a guild or of a chat. The event `alert.channel.discovery_done` holds counts only. |
| AL-C21 | `alerting` | The bot form of `telegram` (28.6 rule 10). The body of `sendMessage` has `chat_id` equal to `dest` of the row. With `chat_id` in the file, the lock wins over `dest`. A block with no `chat_id` and a row with no `dest` ends `failed` with `unknown_channel`. The body never has `message_thread_id`. |
| AL-C22 | `alerting` | The list of the chats of a Telegram bot (28.6 rules 11 to 13, 15, 16). The requests are `getMe`, `getUpdates` with `limit` 100, `timeout` 0, no `offset` and the list `allowed_updates`, and `getChatMember` for each chat except a private chat, at most 4 at one time. The chats are unique by id, in the byte order of the title then the id, with the cleaned titles, `username` and `can_post`. The reasons are `no_post_right`, `restricted` and `not_member`. 100 updates give `partial` = `true`. No call confirms an update. A `409` gives `502 channel_failed` with `updates_unavailable`. No chat gives `empty` = `no_updates`. |
| AL-C23 | `alerting` | The find of a chat (28.6 rule 14). `@name` and an id read `getChat`, then `getChatMember`. A text of another form gives `400 bad_request`. A `400` of Telegram gives `404 chat_not_found`. A second find of one channel within `FIND_MIN_SPACING` gives `503 server_busy`. The answer is one chat of the form of the list. |
| AL-C24 | `alerting` | `destination_gone` (28.9). Discord `404`, and `403` with the code 50001 or 50013: the row ends `failed` with `destination_gone`, 1 attempt, `final_failure` = `true`, and the delivery text `destination_gone, 1 attempt: final`. Another `403` and another `4xx` stay `status`. Telegram `403`, and `400` with a description that starts with `Bad Request: chat not found`: the same result. Another `400` stays `rejected`. Hune keeps no part of the description. |
| AL-C26 | `alerting` | The token of a Telegram bot never leaves the request path (28.6 rule 18). With a fake server that echoes the path in its error text and in `description`, the answers of the list, the find and the test, the logs, the events and the metrics hold no token and no part of the description. |
| AL-C27 | `alerting` | An alert with two destinations of one bot in one step. Each pair gets its own rows and its own `seq`. Each request goes to its own destination, in the order of `seq` for each pair. A failure of one destination never delays the other. |
| AL-C28 | `alerting` | The test forms of 28.10. A fixed channel with `{}` gets the text of AL-N20. A bot with `{"to": ...}` gets `Test from Hune` (AL-N32). The form `alert` renders the real message with `[TEST]` (AL-N24, AL-N25). A `to` for a fixed channel, no `to` for a bot with no lock, and `alert` for `portal` or `webhook` give `400 bad_request`. A test of an id that the bot cannot reach gives `502 channel_failed` with `destination_gone`. A test writes no row. |
| AL-C29 | `alerting` | The templates at the send (28.3 rules 20 to 31). A row with a Message and a Line freezes the rendered text in `body`. A later edit of the alert never changes the frozen text of a row. A row whose rendered text is above the limit of the type, with a bound that the test breaks on purpose, ends `failed` with `text_too_long`, 0 attempts, no request and no body (28.3 rule 31). A deleted alert renders the fixed text (28.3 rule 19). |

### 32.8 Store, state database and PostgreSQL steps 4 and 5 (AL-T01 to AL-T20)

The cases join the store suite of 5.33 to 5.36. They run in the job `store` on PostgreSQL 15 and 18, with the application role and the hooks of 5.33 item 3. AL-T07 to AL-T10 also run on the volume with the alert files on, with the same checks. AL-T04, AL-T11, AL-T12, AL-T14, AL-T15 and AL-T18 also run on SQLite (32.8a).

| Case | Check |
|---|---|
| AL-T01 | Steps 4 and 5 pass the transactional lint and the expand-only lint S4 (26.5). Step 6 passes the transactional lint and the statement list of 26.5 rule 3. The version row then holds `version` 6 and `min_reader` 6 (26.17 rule 13). |
| AL-T02 | The catalog of schema 6 has 16 tables: the 12 tables and the 12 indexes of step 4, and the columns and the keys of step 6 (26.4 rule 1, 26.3b). It has no table `hune_alert_channel_targets`. SP-74 compares the fingerprint constants with the database (26.8). |
| AL-T03 | The rights of 26.7. The ACLs of the thirteen tables equal the table, `PUBLIC` has no right, and the steps make no sequence. The application role cannot run DDL on a table of step 4 or 5, as in SP-42. |
| AL-T04 | Each `CHECK` of 26.3 refuses a bad row with `23514`, with one row for each `CHECK`: NaN in a `double precision` column, a version kind outside the seven kinds, an `open_key` on a closed incident, bad values of `final_failure`, `remote_code`, `targets` and `worst_level`, and the others. A null `folder_id` gives `23502`, and a child row with no parent gives `23503` (26.4 rule 13). The four `CHECK` of `hune_alert_channel_targets` are in the list: a bad channel name, a `target_id` that is not 1 to 20 digits, a label of 0 or 257 bytes and a subject of 0 or 257 bytes. |
| AL-T05 | The window of 26.17. The DML fixtures of the schemas 2, 3, 4, 5 and 6 run as the application role on schema 6 (SP-45). A binary of schema number 3 and a binary of schema number 4 start on schema 5, serve and save a dashboard, and never take the lock (SP-24, SP-39). |
| AL-T06 | The check of the objects (5.28) refuses a trigger, a rule, a policy or a changed column on a table of step 4 or 5. The internal triggers of the foreign keys pass (26.5 rule 1). |
| AL-T07 | The common tests of 5.34 for an alert, on PostgreSQL and on the volume: create, save with the etag, delete, restore and move, with the version kinds of 22.15. A create above `MAX_ALERTS` gives `Full` (22.22). On the volume, the versions are in `.history-alert/` (22.10 rule 11), and the kind `external` does not exist for an alert. |
| AL-T08 | The folder rule of 26.6 and 22.16. A delete of a folder with an alert gives `FolderNotEmpty`. A folder delete and an alert create run at one time, 1,000 times on PostgreSQL with two connections and 200 times on the volume, and no alert has a folder that does not exist. |
| AL-T09 | The volume (22.10, 22.11). The store reads `<folder>/<uid>.alert.json`. A change outside Hune gives a new content and no version of the kind `external` (22.10 rule 12). The scan rules of the alert files of 22.10 items 3 to 8 hold: an alert file at the root is not valid, and the store ignores `.history-alert`. With `alerting.enabled = false`, the scan ignores each alert file. A read-only volume gives `ReadOnly` for a save. |
| AL-T10 | The history (22.19), on PostgreSQL and on the volume. With `server.history = false`, an alert keeps its newest version only. With `true`, `history_keep` applies, and a version `enable` or `disable` counts as a version. On the volume, the versions `enable` and `disable` give the toggles of the status and the spans of the chart (22.19 rules 7 to 9). |
| AL-T11 | The retention of 26.9. Each table loses its rows older than its key, and a newer row stays. One run of the task deletes at most the cap N of 26.9 rule 3 in batches of one rule: 4,000 for the values with the reference values. The children go first, and no orphan stays. An open incident, and an incident with a `pending` row, stay. A pair of an open incident keeps its newest ended `raised` row, its newest `sent` row and its newest `MAX_PAIR_REPEAT_ROWS` ended `repeat` rows. |
| AL-T12 | The fence. A state transaction on a session that does not hold the lock fails its first statement and writes nothing. A leader whose session ended cannot commit (26.10 rules 8 and 11). |
| AL-T13 | A crash at each point of the table of 26.14, with a hook. The state after the crash and the effect equal the row of the table. |
| AL-T14 | The write of one run (26.12). A run that opens an incident writes the series, the incident, the members, the pairs, the `opened` rows, the transitions in the order of 25.15 rule 2, the values and the run record in one transaction. `due_at` is `opened_at` plus `after` plus `alerting.group_window`. The errors `40001` and `40P01` repeat the transaction one time (`WRITE_RETRY`). |
| AL-T15 | The dispatcher (26.13). The rows that are due come in the order of the level, `due_at` and the id, at most `DISPATCH_BATCH` in one tick. The sends of a channel use the index `(channel, finished_at)`. A row waits while a row of its pair with a lower `seq` is `pending`. The checks at render apply in the order of the table of 26.13. |
| AL-T16 | The tools (22.20). `hune export` writes `<folder>/<uid>.alert.json` and `.history-alert/`. `hune import` refuses a target with rows in one of the twelve tables. `hune copy-store` and `hune restore --alert` carry the alerts and their versions. Each tool prints the counts, and no tool carries the state. |
| AL-T17 | The restore drill of 16.14 holds alerts: export, import, and byte equality of each alert and each version. After the import, the state tables are empty (22.20 rule 11). |
| AL-T18 | The hot reads of 26.8 on tables of 100,000 rows. The plan of each read uses the index of its row. |
| AL-T19 | The schema of the state database (26.1a). The schema work with the block `alerting.postgres` on an empty database gives the catalog of AL-T02 and the rights of AL-T03. After the runs of AL-P21, the tables `hune_folders`, `hune_dashboards`, `hune_versions`, `hune_alerts` and `hune_alert_versions` hold no row. The checks of 5.25 refuse an owner role or an application role with a power. |
| AL-T20 | The drop of the table of step 5 (26.3a, 26.3b). A database of schema 5 with rows in `hune_alert_channel_targets` gets step 6. The table no longer exists (`to_regclass` gives null), the rows are gone, and no other table changes. A database that is new has no such table. The same holds for the SQLite file. `hune export`, `hune import` and `hune copy-store` never name the table. |

### 32.8a The SQLite state file (AL-T21 to AL-T35)

The cases test the module `hune-store/src/sqlite/` (26.1b). They need no PostgreSQL and no container. They run in the jobs `rust` and `store`, in the crate `hune-store`. Each case uses a new file in a temporary directory.

| Case | Check |
|---|---|
| AL-T21 | The vendored library (26.1b rules 5 and 6). The library is the vendored source. The compile options are the fixed list. No extension can load, a double quote is for an identifier only, and the defaults are the safe ones. The mode WAL with `synchronous = FULL` works on a file. |
| AL-T22 | The schema (26.1b rules 9 to 11). The five steps have the numbers of the PostgreSQL steps. The steps only add, and each table is STRICT. The tables have the columns and the checks of the PostgreSQL tables, and the columns of the database equal the columns of the steps. |
| AL-T23 | The checks of the tables, as AL-T04. Each `CHECK` of 26.3 and 26.3a refuses a bad row, with the SQLSTATE `23000` for a constraint (26.1b rule 14). A real number refuses the infinities. |
| AL-T24 | The open and the migration (26.1b rule 10). A new file gets `application_id`, the version row, the mode WAL and `auto_vacuum`. A file of each older step migrates to the current schema in one open. A migration that fails leaves the old schema. |
| AL-T25 | The files that Hune refuses, with the code `alert_state.schema.refused` and no change to the file. They are a file of another application, a file with another `application_id` and no table, a file that is not a database, and a file of a newer schema outside the window. A file with a version that the header contradicts, and a file with a missing window value, also stop the start. A newer schema inside the window opens. An empty file is a new state file, and a directory gives an unavailable state. |
| AL-T26 | The path. A path that starts with `file:` is a file name and never a URI (26.1b rule 7). The backend writes only the database, the log, the shared memory and the lock file (26.1b rule 8). The file has the mode 0600 (T197). |
| AL-T27 | The lock (26.1b rule 15). A second open of a held file gives `alert_state.sqlite.locked`. The key of the error names `alerting.state_path`, or `storage.volume.path` for the default file. A second process holds the lock while the first runs, and a dead process frees it. |
| AL-T28 | The crash, with a child process. A process killed before the commit leaves no row. A process killed after the commit keeps the whole transaction. A process killed inside the second transaction of a write keeps the first (26.14). |
| AL-T29 | The session, as AL-T12. One session holds the writer, and a closed session writes nothing. A lost or replaced lock file ends the leadership (26.1b rule 16). The window read on the session refuses a schema outside the window. The end handle of a test sets a flag, and the real one ends the process. |
| AL-T30 | The write of one run, as AL-T14. The transaction reads back, a dropped transaction rolls back, and the next one starts clean. Each write of the state machine reads back, and a missing row is an error. A run of 2,500 series writes and reads back. |
| AL-T31 | The retention, as AL-T11. Each table loses its rows older than its key, in batches, and the rows of 26.9 stay. |
| AL-T32 | The dispatcher, as AL-T15. The due rows come in the order of 26.13. The bound of the due times moves each `pending` row to its longest wait (26.2 rule 3). |
| AL-T33 | The hot reads, as AL-T18, on 20,000 rows. The plan of each read uses the index of its row. |
| AL-T34 | The bounds (26.1b rule 13). A read, a write of a route and a statement of the leader that run too long end with the class `57014`, and the connection is free again. A write of a route waits for the transaction of the leader and never runs inside it. A dropped or cancelled call leaves the writer clean. Many reads and writes in parallel all end with the right counts. The constants have the values of 26.1b. The codes map as the table of 26.1b rule 14. |
| AL-T35 | The reads of the API (30.4 to 30.17) on the file. The leader facts and the status rows, the members outside a set of keys, the pages of incidents, the listed members and the detail of one incident, the silences, the ranks, the points and the buckets of the charts, the spans, the last sends of the channels, and the Discord channel of the page give the same answers as on PostgreSQL. |

### 32.8b The seed (AL-T36 to AL-T41)

The cases test the seed of `storage.postgres.seed_path` (5.45) for the folders, the dashboards and the alerts. AL-T36 to AL-T38 use a volume as the target store and run in the job `rust`. AL-T39 to AL-T41 run `serve` on PostgreSQL 15 and 18 in the job `pgwire`.

| Case | Check |
|---|---|
| AL-T36 | The seed makes the folders, the dashboards and the alerts in an empty store. A second run changes nothing and counts the documents as unchanged. |
| AL-T37 | A document that a person changed or deleted is never touched. A folder with another title is kept, and the documents still come. The author of each version is the subject `seed`. |
| AL-T38 | The read stops for a file that is not valid, and names the key and the file. It stops for an export, a store, a missing directory and an empty directory. With `alerting.enabled = false`, the scan ignores the alert files. |
| AL-T39 | `serve` with a seed makes the documents one time, and never touches a change or a delete. The result line counts the folders, the documents and the kept ids (T198). |
| AL-T40 | Two replicas with one seed make one version 1 of each document, and the second replica gets a replay of each create. |
| AL-T41 | A seed that is not valid stops the start with the step `store.seed` before any connection. The message names `storage.postgres.seed_path` and the file, and the database gets no schema. |

### 32.8c Schema step 6 (AL-T42 to AL-T49)

The cases run in the job `store` on PostgreSQL 15, 17 and 18, and on SQLite in the job `rust`. The SQL of 26.3b ran on PostgreSQL 15, 17 and 18 and on SQLite 3.46 when this text was written.

| Case | Check |
|---|---|
| AL-T42 | An empty database gets `base.sql` of schema 6. A database with schema 5 gets step 6. The two catalogs have the same fingerprint (26.8, 26.3b). SP-74 compares the constants. |
| AL-T43 | A database of schema 5 with an incident, a pair, a `pending` row and a `sent` row. After step 6, each row is there with `dest` = the empty text and `dest_label` null. The rows of the other tables are unchanged. |
| AL-T44 | The keys of step 6 (26.3b rules 1 to 3). Two pairs of one bot with two destinations are valid. A second pair with the same triple gives `23505`. An outbox row with a triple that has no pair gives `23503`. The same `seq` in two destinations is valid, and in one destination it gives `23505`. A `dest` that breaks its `CHECK`, and a `dest_label` with an empty `dest` or of 101 characters, give `23514`. A delete of a pair that has an outbox row gives `23503`, or `23001` on PostgreSQL 18. A read of `hune_alert_channel_targets` gives `42P01`. |
| AL-T45 | The DML fixture `schema-5.sql` runs on schema 6 as the application role, with the statements on `hune_alert_channel_targets` marked and left out: an old `INSERT` of a pair and of an outbox row gives `dest` = the empty text, and an old `UPDATE` of a pair by `incident_id` and `channel` changes that pair. The test does not run the fixtures of the schemas 2 to 4 on schema 6, because K is 6 (26.17 rule 6). |
| AL-T46 | The lint S4 (26.5 rule 3). Step 6 holds only the statements of its list, with the one `DROP TABLE` of `hune_alert_channel_targets`. A copy of step 6 with another `DROP TABLE`, with a `CREATE UNIQUE INDEX` or with a statement on a third table is refused. A step 7 with `DROP CONSTRAINT` is refused. |
| AL-T47 | The SQLite step 6 (26.3b rule 8). The file of schema 5 with rows gets step 6 in one transaction. Each row stays with `dest` = the empty text, and `PRAGMA foreign_key_check` gives no row. The indexes `hune_alert_outbox_due` and `hune_alert_outbox_channel` exist. The columns are read by name. A failure of the step rolls the file back to schema 5. The keys give the same results as AL-T44, with the SQLSTATE `23000`. The table `hune_alert_channel_targets` no longer exists. |
| AL-T48 | The retention (26.9) deletes the pairs and the outbox rows of a closed incident with two destinations of one bot, children first. An open incident keeps its pairs. The bound of 32 pairs holds with destinations. |
| AL-T49 | A binary of schema number 5 on schema 6 (26.17 rule 13). It does not start: it writes `store.schema.refused` with the message of rule 13 and exits with code 1. A pod of schema number 5 that already runs stops at its next poll. A read of the dropped table gives `42P01`, so no pod of schema 5 reads it. Neither binary writes a row. |

### 32.9 API black box (AL-A)

The cases join the API suite of 16.8. They run on a PostgreSQL store in the mode `open`, and in the mode `authzen` with `fake-pdp`. The project also mounts a read-only volume with one alert file, and it holds the fake channels of 32.7. Each case checks the success of its route. It also checks each error code that the paragraph of the route lists, in the situation of its cause in 30.19 or 6.8.

AL-A27 and AL-X20 use a second configuration: `storage.read_only = true`, the volume, and `alerting.postgres` on a second database.

| Case | Check |
|---|---|
| AL-A01 | `GET /api/alerts` (30.4): the parameters `folder`, `state`, `channel`, `q`, `limit` and `after`; each member of `status` from its column of 26.3, with `next_run_at`, `last_run.failing_since` and `worst` from `worst_key`, `worst_value` and `worst_level`; `folders` with a visible folder that holds no alert, with `access.rename`; `status.incidents` with `members_open`, `members` and `escalation`, also with two open incidents; `since` = `null` for the disabled volume alert; a repeated parameter gives `400 bad_request`. |
| AL-A02 | `POST /api/alerts` (30.5): `201` with `ETag` and `Location`; the warnings of 23.7; the uids `validate` and `dry-run` give `422 invalid_document` with `not_permitted` at `/uid`; `folder` = `null` gives `400`; a uid that a store holds, deleted or not, gives `409 already_exists`; a dashboard with the same uid is no conflict. |
| AL-A03 | Idempotency (6.6, 30.2) on a create, a save, a restore, a move and a control. The same key with the same body gives one version and the same answer. The same key with another body on the same uid gives `422 idempotency_key_reused`. The store keeps the key for each uid (26.3), so the same key on another uid makes a second alert. An absent necessary header gives `428 precondition_required`. |
| AL-A04 | `GET /api/alerts/{uid}` (30.6): the document in canonical order, `access`, `read_only` and `status`. A stored row that no reader can read gives `422 stored_document_invalid`. `HEAD` gives the headers of `GET` and no body. |
| AL-A05 | `PUT /api/alerts/{uid}` (30.7): one version and a new etag; `noop` for the same bytes; `uid_mismatch`; `409 conflict` for an old `If-Match`, and for a folder that changed after the decision. |
| AL-A06 | `DELETE /api/alerts/{uid}` (30.7): a `delete` version, then each route of the uid answers as for an unknown uid (27.13). A repeated delete follows 6.6. |
| AL-A07 | The history routes (30.8): `403 history_disabled` with no question when `server.history = false`; `403 history_disabled` for a read-only store; pages of `MAX_HISTORY_PAGE`; `document` = `null` for a `delete` version. |
| AL-A08 | `POST /api/alerts/{uid}/restore` (30.7): a `restore` version; `422 not_restorable` for a `delete` version and for a version with a class S fault; `422 invalid_document` for a version with a class C fault only; `noop` for the current bytes. |
| AL-A09 | `POST /api/alerts/{uid}/move` (30.7): the bytes and the etag stay; `noop` to the current folder; `400` for `folder` = `null`; `403 read_only_store` for a target folder of a volume. |
| AL-A10 | `POST /api/alerts/{uid}/control` (30.9): only `enabled` changes, with a version `enable` or `disable` and a new etag; `noop` for the same value; an enable with a class C fault gives `422 invalid_document`; a disable of the same alert gives `200`; a body with another member gives `400`. |
| AL-A11 | `POST /api/alerts/validate` (30.11): `200` with `valid` = `false` and the errors in the order of 22.4; class C errors only with no class S error; `canonical` and `etag` for a valid draft; `too_many_errors` last at `MAX_ERRORS`; a body with `uid` and `folder` gives `400`. |
| AL-A12 | `POST /api/alerts/dry-run` (30.12): the members of the answer; `condition` in byte order of the key; a failed ref and the refs after it; `omitted` = `answer_size` and `truncated` for frames above `MAX_DRY_RUN_BYTES`, with the condition rows kept; `422 invalid_document` with no query in the query log of ClickHouse; `option` for a run that is not decided; `condition` = `null` for `error` and `[]` for a condition with no item. The row counts of the twelve tables stay, and the fake channels get no request. |
| AL-A12a | `POST /api/alerts/run-query` (30.12a): the members of the answer; the rights matrix (no right, `alert.read` only, `source.query` only, `alert.write` only, both) with `403` and `action` = `alert.write` for the first four; a body with `document`, with `expressions`, with `uid` and `folder`, or with none gives `400`; `422 invalid_document` for a source that is not declared, for `instant` on a ClickHouse source and for an empty `sql`, with the pointers `/query/...` and no query at the source; `truncated` and `row_count` above `MAX_RUN_QUERY_ROWS`; `source_message` of a refusal of the source cut to 1,000 bytes and to the first line, while the reason and the dry run hold no text of the source; no row in the tables of the alert state, no outbox row, no incident, no event of the alert module and no request to the fake channels. |
| AL-A13 | The permits of 30.21. A fifth dry run on one instance, and a second dry run of one subject in the mode `authzen`, give `503 server_busy` with `Retry-After: 1`. A run query takes a permit of the same pool. So does a ninth read of values, runs or folder values at one time. |
| AL-A14 | `GET /api/alerts/{uid}/values` and `.../runs` (30.14): the buckets; the point of the highest level in a bucket; the order and `more` of the series; `truncated` and `read_from_ms` at `MAX_VALUE_ROWS_EXAMINED`; the five span kinds, with `disabled` from a version `disable` to the next version `enable`, and over the range for the disabled volume alert, and `no_run` before the oldest row of the run log; `400` above `MAX_VALUE_SERIES` or `MAX_CHART_POINTS`; `422 invalid_time_range`. |
| AL-A15 | The incident routes (30.15): the parameters, the order and the pages; the members, the six transition kinds and the messages of one incident, with their totals and the bounds of 30.21; `next_step`; `order=closed` with `open=false`, and `400` without it; an id of a bad form gives `404`. |
| AL-A16 | The silence routes (30.16): `201`; each `reason` of `422 invalid_silence`; `422 invalid_time_range`; a note of 0 or 501 characters gives `400`. A scope with `MAX_ACTIVE_SILENCES` silences gives `too_many`. Two creates at one time, with one place left in the scope, give one `201` and one `too_many`. `MAX_SILENCES_PER_HOUR` creates in one hour also give `too_many`. A cancel gives `ended`, and a second cancel changes nothing. |
| AL-A17 | The channel routes (30.17): the list in byte order with `role`, `locked`, `writable`, `last_send` (the newest `sent` or `failed` row), `used_by`, `used_by_alerts`, `used_by_destinations` and `used_by_more`, and with no secret, URL, host, chat id, group or address. `used_by` holds only the alerts that the subject can read, in the order of 30.17, at most `MAX_USED_BY` items. The sends with `limit` and `result=failed`, each item with `ended_at`, `status`, `uid`, `title`, `word`, `destination`, `detail` and `text`; `400` above `MAX_CHANNEL_SENDS`; an unknown name gives `404` and no question; `failed_in_a_row`; the member `alerting`, and `last_send` = `null` while the state is not readable; `word` = `null` for a row that Hune never rendered. |
| AL-A18 | The test of a channel (30.17, 28.10, 30.21): the three forms with `200`; `502 channel_failed`; `400 bad_request` for each body that does not fit its block (28.10 rule 13), for a member that is not in the list and for a draft `alert` with a bad value; a second test of the channel within `TEST_MIN_SPACING` gives `503 server_busy`, with the seconds that remain, rounded up, in `Retry-After`; a test 10 s later passes; the bounds of `MAX_INFLIGHT_CHANNEL_TESTS`. The answer has `form` and never has `to` or the text. |
| AL-A19 | `GET /api/session` (30.18): the member `alerting`, with no other member when alerting is off. A unit test compares `parse_limits` with the constants of 23.23, and the table of 22.22 with `limits.rs` and `types.rs`. The member holds no channel, no source and no `alerting.public_url`. |
| AL-A20 | Alerting off. Each method on each path of 30.3 gives `404 alerting_disabled` before the token check, also with no token, and never `405` (30.1 rule 1, 30.20 rule 1). The page route `/alerts` still serves the shell. |
| AL-A21 | The write guard. A cross-site `POST`, `PUT` or `DELETE` gives `403 cross_site_request` on each write route, and a body that is not JSON gives `415`. A body above its limit of 30.21 gives `413`, and a body on a `GET` or a `DELETE` gives `400`. |
| AL-A22 | The pairs of a route and a code. A table of the suite maps each code that a paragraph of section 30 lists for a route to its case. A unit test of the job `rust` fails when a pair has no case, and when a route of 30.3 has no row in 27.8. |
| AL-A23 | The logs of the whole run of the suite hold no fake token, no channel URL, no series key, no message text, no value and no title (31.4, 26.19). The field `series` of `silence.created` is a boolean. |
| AL-A24 | The metrics of 26.20. `/metrics` has each metric with the label sets of the tables, and no label holds a uid, a series key or a folder id. |
| AL-A25 | `/readyz` stays 200 on a follower, on a paused pod and on the leader, and its member `alerting` is `off`, `leader`, `follower` or `paused` (26.16). |
| AL-A26 | `GET /api/alert-values` (30.14): one point for each alert and bucket, from its worst series; the order of the alerts and `more` past `MAX_GROUP_CHART_ALERTS`; the spans; `400` above `MAX_GROUP_CHART_POINTS`; an unknown folder gives `alerts: []` and no question; the permit of `MAX_INFLIGHT_CHART_READS`. |
| AL-A27 | A read-only volume (27.18, 30.3), with `storage.read_only = true` and `alerting.postgres`. A create, a save, a delete, a restore, a move, a control, a validate and a dry run each give `403 read_only_store`. The history routes give `403 history_disabled`, because `server.history` is not permitted with `storage.read_only = true` (13.10). A silence create, a silence cancel and a channel test give their success. The session has `editing` = `false`. In the mode `open`, each item of the list has `access.write` = `false`, `access.control` = `false` and `access.silence` = `true`. |
| AL-A28 | The routes of the targets (30.17). A fake Discord and a fake Telegram give the lists of 28.6 and 28.7. The answer has the shape of 30.17 for each type, with `bot`, `empty`, no token and no mask. A block with a lock gives `409 target_fixed` for the list and for the find. A channel that is not a bot of the type `discord` or `telegram` gives `404 not_found`. The find is for a Telegram bot only: a Discord bot gives `404 not_found`. A failure of the service gives `502 channel_failed` with the reason, and a `429` gives `503 server_busy`. The 3rd request in flight and a second read of one channel before `DISCOVERY_MIN_SPACING` give `503 server_busy`. The order of the checks is the order of 30.17: a subject with no right gets `403` for each channel. Each success writes `alert.channel.discovery_done`, and each failure writes `alert.channel.discovery_failed`. |
| AL-A29 | The route `PUT /api/channels/{name}/target` is removed: the request gives `404 not_found`, and no row of `hune_alert_channel_targets` changes. The list of channels has no member `destination`. The event `alert.channel.target_changed` does not exist. |
| AL-A30 | The save of an alert with destinations (30.5, 30.7, 22.8). A document with one object item is stored with `format_version` 2, and a document with texts only stays at 1. A mismatch gives `bad_format` (AL-V57, AL-V58). A text item that names a bot gives `not_permitted` (AL-V71). A `PUT` that changes only the title keeps the destinations and asks no `alert.channel.write` (27.7). A restore compares with the current version. |
| AL-A31 | The incident routes with destinations (30.15, 30.4). `messages[].destination` is `null` for a fixed channel and `{to, label}` for a bot. `escalation.steps[].channels[]` has `to` and `label`. `next_step.channels` holds the names. A bot with two destinations shows two pairs and one display question. |
| AL-A32 | The folder on the fly (22.17 rules 5 to 7, 30.5). `POST /api/folders` then `POST /api/alerts` works with `dashboard.write` and `alert.write`. A subject with `alert.write` only gets `403` at the first request, and a subject with `dashboard.write` only gets `403` at the second. A second `POST /api/folders` with the same id gives `409 already_exists`. The folder stays after a failed create of the alert. The server never makes a folder at the create of an alert: an unknown folder follows 27.13. |
| AL-A33 | The session (30.18). `parse_limits` has `message_chars` 500, `series_line_chars` 200, `label_chars` 100 and `folder_id_chars` 40, equal to the table of 22.22. |

### 32.10 Access (AL-X)

The cases use `fake-pdp`, with the configuration `tests/api/authzen-alert.hcl` and a policy fixture. `fake-pdp` records each question. The cases do not change the profile or the counts of the series U (11.32, 19.28).

| Case | Check |
|---|---|
| AL-X01 | Each row of 27.8. For each route, the recorded questions equal the row: the others in one request, then the use, with no repeated question. |
| AL-X02 | A `false` answer for an other gives `403 forbidden` with the `action` of 27.19, and Hune does not ask the use. A subject with no `alert.write` sends a draft with errors and gets `403`, not `422` (27.8). |
| AL-X03 | The ceiling (27.7). A `source.query` answer with `max_rows` at a create, a save or a restore gives `403 forbidden`, the log line `access.ceiling_unenforceable`, and no write. The dry run applies the ceiling to its queries: `403 ceiling_exceeded` with the `action` `source.query` (27.12). |
| AL-X04 | The pre-pass (27.9). For each valid fixture of `tests/fixtures/alerts/`, the pre-pass gives the sources and the channels of the alert. An id that the configuration does not declare never reaches `fake-pdp`. A forced gap gives `500 internal_error`, `access.prepass_mismatch` and no write. A dry run of a valid draft with 2 channels gives `200` and asks no `channel.notify` (27.8). |
| AL-X05 | Validate asks the use only. A subject with `alert.write` and no `source.query` on a source gets the `422` of validate, which can show the kind of that source (27.9). |
| AL-X06 | A restore asks the use alone first, and reads nothing after `false`. Then it asks `alert.read` and the others of the restored version (27.8). |
| AL-X07 | A move asks `alert.write` on A(uid) and on F(f2) only. A control asks `alert.control` only: a subject with `alert.control` and no `alert.write` enables and disables (27.10). |
| AL-X08 | The silences ask `alert.control` on A(uid) or on F(f). A cancel reads the row by key and asks on the node of its scope. A silence works with `storage.read_only = true` (27.18 rule 8). |
| AL-X09 | The display filter (27.14). A folder with `false` hides its alerts. An alert that shows by a grant on the alert has the flags of its folder in the list and its own flags in its read (27.15a). A page asks at most 200 questions and ends with `next`. A visible folder with no alert is in the answer. `access.rename` is the answer of `dashboard.write` on the folder. The folder values route asks the questions of the list for its folder. |
| AL-X10 | The lists of incidents, silences and channels follow 27.14. A PDP failure during a list gives `503 pdp_unavailable`, and never a part of a list. |
| AL-X11 | The results of the sends (27.11, 27.12). In the read of an incident, `text` shows with `alert.read`, and `delivery` is `null` for a channel with no `channel.notify`. In the sends of a channel, `uid` always shows, and `title` and `text` are `null` for an alert with no `alert.read`. |
| AL-X12 | The unknown-uid rule (27.13) for an alert uid, a folder id, an incident id and a silence id. A refused unknown item and a refused item that exists give the same status, headers and bytes. A create of a uid of another folder gives `409` only with `alert.read` on it, else `403`. |
| AL-X13 | A read-only store (27.18). A write route on a volume alert asks `alert.read` first: `false` gives `403 forbidden`, and `true` gives `403 read_only_store`. Hune never asks `alert.write` or `alert.control` for it, and its flags are `false`. |
| AL-X14 | The PDP down (27.16). A write route gives `503 pdp_unavailable`, writes nothing, runs no query and sends nothing. A kept answer serves a read. An incident opens and its message goes out while the PDP is down. |
| AL-X15 | The mode `open` (27.17). `fake-pdp` gets no question, each check is off, `saved_by` is `-`, the action document answers 404, an unknown item gives `404`, and W16 follows W1 in the start log. |
| AL-X16 | The action document (27.2, 27.5). It holds the alert actions, the alert types and one resource for each channel only with alerting on. It holds `alert.write` only with `storage.read_only = false` (AL-X20). A golden file holds each case. |
| AL-X17 | The options route (27.15): the types `alert` and `channel`; the type `folder` asks the five actions in order and stops at the first `true`; with alerting off, both types give `400 invalid_options_request`. |
| AL-X18 | No question at a run (27.7). The grants of the author end after the save. The alert runs and sends, and `fake-pdp` gets no question from the leader. |
| AL-X19 | The tools `export`, `import`, `copy-store` and `restore` send no question (22.20 rule 12). The write routes of 27.8 never use a kept answer, so two writes in a row ask two times. |
| AL-X20 | A read-only store in the mode `authzen` (27.2, 27.18). The action document holds `alert.read`, `alert.control`, `channel.notify` and `alert.channel.write`, and no `alert.write` and no `source.query`. A write route asks `alert.read` only, then gives `403 read_only_store`. The options route asks no `alert.write` for a folder. A golden file holds the document. |
| AL-X21 | The action `alert.channel.write` (27.5, 27.7, 27.14). The action document holds it with the types `service` and `channel`, in the order of 27.5. Hune asks it, and never `channel.notify`, for the two routes of the targets, so a grant of `channel.notify` gives `403`. The member `writable` of the list of channels follows its display answer, and is `false` for a channel with a lock and for a channel that is not a bot. With `storage.read_only = true`, the action stays in the document and the two routes still work (27.18). A PDP that is down gives `503 pdp_unavailable`. |
| AL-X22 | The question 4 of the save (27.7, 27.9). A create asks `alert.channel.write` on C(c) for each channel with a destination. A save asks it for a channel with a new destination only, and an edit of `label` only asks nothing. A subject with `alert.write` and no `alert.channel.write` can save an alert whose destinations did not change. The pre-pass reads the `channel` and the `to` of each object item, also above the parse limits and for a member that occurs two times. A gap gives `500 internal_error` and `access.prepass_mismatch`. |
| AL-X23 | The test route asks `channel.notify` only (28.10 rule 13, T201). A subject with `channel.notify` and no `alert.channel.write` tests a `to` that it chooses and gets the result. A subject with `alert.channel.write` and no `channel.notify` gets `403`. |
| AL-X24 | `used_by` (30.17). A subject sees the alerts that it can read in the answer for each channel, and no other. The counts `used_by_alerts` and `used_by_destinations` cover the visible alerts only. A subject with no `alert.read` gets `used_by` = `[]`. |

### 32.11 Configuration (AL-K)

The cases follow K01 to K26 of 16.5. They run in the job `rust`, except AL-K10.

| Case | Check |
|---|---|
| AL-K01 | Each key of 29.4. Its minimum and its maximum pass, and one step out stops the start with the key, the range and the value (13.14). A wrong type stops the start, with no coercion. |
| AL-K02 | The block `alerting` (29.1). A file without it stops the start, and `alerting.enabled` is always necessary. With `false`, any other key and any `channel` block stop the start (C37). With `true`, each key of 29.4 is necessary, and `alerting.ca_file` follows C40. |
| AL-K03 | Each contradiction C32 to C48 stops the start with the message of 29.8, byte for byte, the two messages of C39 and the three messages of C40 included. C49 is the case of the IP address in AL-K14. |
| AL-K04 | Each warning W16 to W20 gives one line `config.warning`, in the order of 29.9, and W16 comes after W1. The two messages of W16 follow `storage.read_only`. No warning stops the start. A loopback host gives no W18, W5, W6 or W20. |
| AL-K05 | The blocks `channel "<name>"` (29.3, 29.5): the keys of each type, the grammar of the label, 64 blocks, and a 65th block that stops the start. A key of another type gives the mode error of C38. Each check of 29.7 gives its message. |
| AL-K06 | The forms of 29.6. Each secret accepts `_env` and `_file` only, and a secret in clear text stops the start. Two forms, an absent variable, an empty value and a file that Hune cannot read each stop the start, with the attribute and the variable or the path. `user` of `email` and `url` of `webhook` accept the three forms. A `url` from `url_env` or `url_file` shows `<hidden>` with its source in `print-config`, in the start log, in `Debug` and in each error. The checks of 29.7, C40 and W20 apply to it as to a value of the file. |
| AL-K07 | `print-config` for the distributed file of 29.11 gives the four lines of 29.10 byte for byte, and one line of the same form for each other key, in a container with `--network none`. A secret shows `<hidden>` with its source. The local file gives the last line `alerting.enabled = false  # file`. |
| AL-K08 | The start log holds the values of `print-config`, the sources in `server.config.sources`, and no value of a secret (29.10, 13.22). |
| AL-K09 | `print-reference --format markdown` equals `docs/configuration-reference.md`, and `--format hcl` gives the blocks of 29.11. Both outputs pass `check-config` when their secret files exist. |
| AL-K10 | Job `api`. K14 with alerting on and a channel of each HTTP type. `HTTP_PROXY`, `HTTPS_PROXY`, `SSL_CERT_FILE` and `SSL_CERT_DIR` change no send and no line of `print-config`. |
| AL-K11 | The subcommands of 29.12. `health` and the store commands show `<not read>` for the values of the forms E and F of a channel, and read no CA file. `check-config` and `print-config` give the contradictions and contact no channel: the fake server gets no request. |
| AL-K12 | The parse limits are constants (29.1). A key such as `max_queries` in the block `alerting` stops the start as an unknown attribute. |
| AL-K13 | Each `hune.hcl` of the repository holds the block `alerting` and passes `check-config`: the files of `deploy/`, `examples/` and `tests/`, and the seeds of `fuzz/corpus/hcl_config/` (29.1 rule 2). |
| AL-K14 | The block `alerting.postgres` (29.3, 29.4a). Each key, its range and its type, as AL-K01. The block present with `storage.postgres` gives the message of C41. The keys `tls_mode`, `ca_file` and `server_name` follow 29.4a, and an IP address as `host` with no `server_name` gives C49. The block `owner` is optional: with no block, the owner connection uses the application role. The forms of 29.6, two forms that give one user (they load), C42, W5 and W6. `print-config` gives the lines of 29.10, with `<hidden>` and the derived line. The read-only example of 29.11 with `alerting.postgres` passes `check-config` with its secret files. |
| AL-K15 | The subcommands of 29.12 with the block `alerting.postgres`. `health`, the store commands and `import-grafana` show `<not read>` for its values of the forms E and F. No subcommand other than `serve` connects to it, `check-files` included: a fake server on its port gets no connection. |
| AL-K16 | The scheme of the URL (28.2 rules 11 and 12, 29.5, 29.7). The scheme `http` is accepted for `base_url` of `portal` and `url` of `webhook` only, and a block of the type `telegram` or `discord` with an `http` URL stops the start. C40: a file whose channels all have an `http` URL refuses `alerting.ca_file` with the third message, and one more channel with TLS makes the key necessary again. W20 comes for a host that is not a loopback address, and not for `localhost`, `127.0.0.1` or `::1`. `print-config` gives the line `channel "portal-oncall".base_url = "http://portal.example.svc.cluster.local:4181"  # file`. |
| AL-K17 | `check-files` with alert files (13.19a, 33.30), on the read-only example of 29.11 with no secret file. With `alerting.enabled = true`, an alert file with class S faults gives one line for each error of 22.6, with the pointer and the code. An alert file at the root of the volume gives `not_permitted`. One uid in two folders gives `not_unique` for both files, and a file above `MAX_ALERT_BYTES` gives `too_large`. Each such case exits with 1. A class C fault, for example a channel that the file does not have, gives no line and exit 0. The exception is K3: `instant` equal to `true` on a query of a declared source that is not a `prometheus` source gives one line and exit 1 (13.19a item 5). With `alerting.enabled = false`, each alert file gives the warning of an ignored entry, and the exit code is 0. A fake server on the port of `alerting.postgres` gets no connection. With `storage.postgres.seed_path` and no volume, it checks the files of the seed (13.19a). |
| AL-K18 | The bot form of `discord` (28.7, 29.5, C43). The keys `base_url`, `bot_token` and `channel_id`, their types and their ranges. `bot_token` accepts `bot_token_env` and `bot_token_file` and refuses a clear text. `channel_id` is optional and matches `^[0-9]{1,20}$`. A block with no `channel_id` is a bot, and a block with it is a locked channel (28.1). The block with `webhook_url` and a bot key, a bot block with no `bot_token`, and a bot block with no `base_url` give the messages of C43. The effective configuration shows the source of the token and hides its value. |
| AL-K19 | The key `alerting.state_path` (29.4, 26.1b). It is absolute and canonical, and its parent directory exists (C48). It is necessary for a read-only volume with no block `alerting.postgres` (C46), and the path is outside the volume (C47). The key with the block `alerting.postgres` gives C44, and the key with `storage.postgres` gives C45. With `alerting.enabled = false`, the key gives C37. `print-config` gives the default path with the source `default` for an editable volume, and `# file` with the key. The second example of 29.11 passes `check-config`. No command other than `serve` creates or locks the file (29.12). |
| AL-K20 | The bot form of `telegram` (29.5). `chat_id` is optional: a block with no `chat_id` is a bot, and a block with it is a locked channel. The two patterns of `chat_id` stay. `bot_token` as AL-K18. The effective configuration shows `chat_id` only when the file has it. The generated reference (13.21) agrees with the table of 29.5, and the example of a bot in 29.11 passes `check-files`. |

### 32.12 Fuzz targets (AL-F)

Each target is a file of `fuzz/fuzz_targets/` with a header that states its property. Each target runs 10 minutes with `tests/ci/fuzz.sh` or `tests/ci/nightly.sh --local`, as 16.16 says. The seed corpus comes from the vectors of 32.3 and from FE-200 and FE-201. The README of `fuzz/` and 16.16 list the targets.

| Case | Target | Input | Property |
|---|---|---|---|
| AL-F01 | `alert_math` | A Math text and a list of refs | No panic and no loop. The result is a tree within the limits of 23.23, or one error with a column in the text or just after it. The evaluation of a tree on random `numbers` ends. |
| AL-F02 | `alert_document` | The bytes of a document | No panic. The result is a list of at most `MAX_ERRORS` errors, with `too_many_errors` last when the list stops, or a valid alert. The canonical bytes of a valid alert give the same alert and the same etag. |
| AL-F03 | `alert_frame` | A frame with columns of each kind, the texts of 7.16 in its cells, and a format | No panic. The result is a ref or `bad_frame`. The budgets of 23.23 apply before the build. The cells of the built ref are at most the count of rule B5 of 23.23, and the check of rule B4 used the count of B5. |
| AL-F04 | `alert_message` | The inputs of a row: the type, the title, the uid, the keys, the values, the unit and the level | No panic. The text fits the limit of its type, and each listed key, value and title is whole. The text holds no control character other than LF. For `discord`, the removal of the escapes gives the data texts. |
| AL-F05 | `alert_prepass` | The bytes of the body of a save | No panic, and the work is linear in the bytes. For a body that the validator accepts, the property of AL-R08 holds. |

### 32.13 Load test (AL-L)

The load test runs by hand in the job `load`, before 1.0.0 and before each minor release. The command is `tests/load/run.sh alerting [SCENARIO...]`. The files are `tests/load/alerting.sh`, `alerting.mjs` and `alerting-config.mjs`, and `tests/load/README.md` describes them. The driver is Node, as the driver of 16.16, because k6 needs a download.

- 1,000 alerts (`MAX_ALERTS`), each with one ClickHouse query of the format `time_series` with 10 series, a Reduce and a Threshold, and `every` = `"1m"`. 100 of them fire and notify the fake channels. The 52 viewers of 16.16 load the same instances in the same run.
- The main run lasts 30 minutes after a warm-up of 3 minutes. A step run uses 250, 500 and 1,000 alerts, then 1,000 alerts that fire at one time (T175), then 1,000 alerts with 100 series each. It finds the bound of the leader and of PostgreSQL.
- The scenarios `series1000` (1,000 series each) and `ref30` (1,000 series each and `every` = `"30s"`) add the reference load of 26.9. Each scenario starts a new database and a new server, with the PostgreSQL container and the ClickHouse container of the run.

| Case | Check |
|---|---|
| AL-L01 | At 1,000 alerts, the p95 of `hune_alert_run_lag_seconds` is 5 s or less. No due time is skipped, and `hune_alert_runs_in_flight` is never above the key. |
| AL-L02 | The report gives the rows written each second for each table, the p95 of the write of a run, and the use of the pool. The p95 of the write of a run is 1 s or less. |
| AL-L03 | The p95 of a panel query is at most 50 ms above its value in a run with no alert (16.16). The resident memory grows by less than 5 % in the last 20 minutes. |
| AL-L04 | The p95 of `GET /api/alerts` with `limit=500` is 500 ms or less for 1,000 alerts. |

The criteria are provisional until a first run gives a baseline (33.10). The step run reports the bound that `MAX_ALERTS` needs (22.22).

#### The first measure

The measure of 2026-12-03 ran on one host. The host has an Intel Core Ultra 9 185H with 22 threads and 96 GB of memory, and it runs Debian 13 and Docker 29.9.3. The binary is the release build of the image `hune-builder`, at the commit `ad3138b9` of the branch `alert-load`. ClickHouse is 26.8.34.13 and PostgreSQL is 18.4, each in one container. The PostgreSQL data is on the NVMe disk, with `fsync` on, and its statement log was on. Hune had the log level `info`.

Near the end of the main run, another job of the host raised the load average to 24. This job is a C++ build, and it is not part of the test. It was still active during `ref30`.

| Scenario | Runs of the window | p95 of the lag | Skipped due times | Write of a run, p50 and p95 | Rows each second |
|---|---|---|---|---|---|
| `step250` | 1,250 of 1,250 | 0.95 s | 0 | 6 ms and 11 ms | 50 |
| `step500` | 2,500 of 2,500 | 0.94 s | 0 | 5 ms and 10 ms | 100 |
| `step1000` | 5,000 of 5,000 | 0.95 s | 0 | 5 ms and 10 ms | 200 |
| `burst` (T175) | 5,000 of 5,000 | 0.96 s | 0 | 6 ms and 11 ms | 295 |
| `series100` | 5,000 of 5,000 | 0.96 s | 0 | 7 ms and 11 ms | 1,700 |
| `series1000` | 5,000 of 5,000 | 0.96 s | 0 | 25 ms and 39 ms | 16,700 |
| `ref30`, load average 24 | 6,988 of 10,000 | 29 s | 968 of 5,988 gaps | 37 ms and 62 ms | 23,300 |

The window is 300 s after a warm-up of 180 s. The lag has a floor: a run starts at the next tick, so its lag is between 0 and 1 s (`SCHEDULER_TICK`). The p95 of the table is the exact value from `hune_alert_run_log`. The bucket of the histogram of 26.20 gives "1 s or less" for each line above `ref30`. No scenario had a failed state write or a lost leadership.

| Case | Result of the main run |
|---|---|
| AL-L01 | 30,000 runs of 30,000 expected in 30 minutes. The p95 of the lag is 0.95 s and the largest lag is 1.0 s. No due time is skipped in 29,000 gaps. The mean of `hune_alert_runs_in_flight` is 1.3 and the largest sample is 8, which is the key. |
| AL-L02 | 200 rows each second in total, of which 167 value rows. 18 commits each second. The write of a run takes 5 ms (p50), 11 ms (p95) and 76 ms (largest). The pool of the routes had no active connection at any sample. |
| AL-L03 | The p95 of a panel query is 6.8 ms with no alert and 15.6 ms with 1,000 alerts, with the 52 viewers and no error. The difference is 8.7 ms. The resident memory goes from 30 MiB at the start to 41 MiB after the first runs. In the last 20 minutes, it changes by -4.1 %, with a slope of -18 kB each minute. |
| AL-L04 | The p95 of `GET /api/alerts?limit=500` is 56 ms for 1,000 alerts (558 KB), over 360 samples. |

All criteria hold in the main run and in each scenario up to `series1000`. Hune has no metric for the write of a run and for the use of the pool of the state. The driver reads the write time from the statement log of PostgreSQL, and the pool from `pg_stat_activity` (`tests/load/README.md`). A step with 1,000 alerts that fire at one time (`burst`) opens the 1,000 incidents within one `every`. The dispatcher then sends about 7 messages each second to channels that answer at once. It starts a send for each free slot at each `DISPATCH_TICK`, so the 2,000 messages of this step need more than 4 minutes.

The first run of this test used the code of 26.11 rule 3 before AL-P27. It started at most 8 runs each second: one run for each slot at each tick. With 500 alerts the p95 of the lag was 48 s. With 1,000 alerts it skipped half of the due times: 2,400 runs of 5,000. Rule 3 now starts the next alert in line when a run ends.

The bound of one lock session: `series1000` shows 16,700 value rows each second with a write of 25 ms for each run of 1,000 series. `ref30` needs 33,300 rows each second. The leader reached 23,300 rows each second, with 8 slots full and a run that held its slot 0.34 s. Above this rate the runs skip due times, and the lag goes to `every`. The leadership stayed and no state write failed (26.9 rule 5).

### 32.14 The PostgreSQL failover with alerting on

The test of 16.11 runs with `alerting.enabled = true`. The project adds ClickHouse with a table of one series that the driver changes every 20 s between a breach and a clear. It adds 10 alerts with `every` = `"1s"` and two escalation steps, and the fake portal of 32.7. The driver stops the changes 60 s before the end. The criteria F1 to F9 stay, and these criteria are added:

| Pass criterion | Check |
|---|---|
| FA1 | One leader at any time. The log of PostgreSQL shows no writes of two lock sessions in one interval. |
| FA2 | No incident or member is lost. Each incident that is open before the failover is open after it, or a later decided run closes it with its `recovered` rows. |
| FA3 | No message is lost. At the end, each row of the outbox is `sent`, `failed`, `suppressed` or `cancelled`, and each `sent` row has a request at the fake portal. |
| FA4 | Each request at the fake portal has the key `hune-<row id>` of one row, and no row has two keys. |
| FA5 | After the failover, the sum of `hune_alert_leader` over the two instances is 1. |
| FA6 | The time with no leader is at most 60 s plus `LEADER_RETRY`. F8 holds: `/readyz` gives 200 during the whole test. |

### 32.15 Front-end units of the alert pages

The job `frontend` runs these tests with `node --test tests/frontend/` (16.10a). They need no browser and no binary.

| Test | Vector file | Cases that the file holds |
|---|---|---|
| `alert_state_words.test.mjs` | FE-203 | Each state word in the order of 25.16, `Unknown`, the level word, each line with its priority, the least time of 1 min, and no line for `Disabled`. Also the state line of a bot (30a.18): the text of each badge from the answer of the targets and from `last_send` of the frames of the mockup |
| `alert_escalation.test.mjs` | FE-204 | Each form of the escalation line of 25.16 and of its tooltip, with 1 step and with 4 steps, and each kind of channel mark of 30a.7 rule 6 |
| `alert_time_texts.test.mjs` | FE-205 | The ages in `s`, `min`, `h` and `d` at each bound of the rounding, the times in UTC (also the date of "Changed by"), and the kept periods (30a.21) |
| `alert_filters.test.mjs` | FE-206 | The match with the ASCII fold, OR in a selector and AND across, the counts, the empty state with the filter of the fewest matches, and the order of the URL (30a.5, 30a.2). Also the filter box of a picker (30a.18a) |
| `alert_group_model.test.mjs` | FE-207 | The counts of a group, the kind of its chart, and the ratio for `above` and for `below` with the floor of a quarter of the limit (30a.6) |
| `alert_series_order.test.mjs` | FE-208 | The 5 series to draw, "+N series", and the worst series for each operator (30a.7) |
| `alert_problem_places.test.mjs` | FE-209 | The place of each pointer, each Required word of 30a.21, the order of F8, and the lines of the tooltip of Save (30a.13) |
| `alert_picker.test.mjs` | None | The routes of `alert/api.js` for the targets, the find and the test, and `alert/picker.js` with a fake DOM and a fake `fetch`: the one read of the list, the filter, the keys, the pick, Reload and Retry, each empty state and error of 30a.18a, no request for a reader with no right, and no markup for a name from Discord or Telegram |
| `alert_message.test.mjs` | FE-210 | The Message section: the grammar and the names of 28.3 rules 21 to 23, the counters, the tones, the worst case, the preview of each type and the sample series |
| `alert_folder.test.mjs` | FE-211 | The id of a folder name, the match with the folders, each error of 30a.12a, and the two requests of the save |
| `alert_format.test.mjs` | FE-212 | The format of a draft (22.8 rule 3), and the object item of a destination with its label and its test body (30a.12c) |

1. Each exported function of `alert/model.js` has one vector file. The test `alert_model_coverage.test.mjs` fails when a function has no file.
2. The test `static_rules.test.mjs` gets two rules. No module of the dashboard page imports a module of `alert/`, and the workspace loads the editor modules with `import()` only (30a.1 rule 4).
3. The budget test of 9.30 adds the measure of `alert/page.js` and its static closure, with the chart engine: 626 KB at most (30a.20). The editor modules are not in the measure.
4. The tests of the panel editor run with `editor/query_area.js` and keep their texts and hooks (10.3, 30a.1 rule 2).

### 32.16 Browser tests of the alert pages

The browser tests of 16.10 cover the pages of section 30a. They run in Chromium. The cases B700, B705, B718, B731, B758, B763, B767 and B778 also run in Firefox, with the limits of 16.10.

The compose project `tests/compose/browser.yaml` gets PostgreSQL 18 as the store, a read-only volume, the fake channels of 32.7 and `fake-pdp`. The fixture `tests/fixtures/alerts/browser/` holds these items:

- 16 alerts in the folders `api`, `db`, `ingest` and `reports`, and the volume alert `reports/nightly-export.alert.json`. Together they show each state word, each line, each level, 1 to 4 steps, each operator and each failure option.
- The rows of the state tables in `browser-state.sql`. The harness loads them before the start. A hook stops the scheduler and sets `wall()` to the time of the fixture. A case that needs a run moves the clock with the hook.
- The channels of B824: the bots `ops-bot` (Discord), `ops-chat` (Telegram) and `dev-bot` (Discord, refused token). Also the bot `alerts-bot` (Discord, with `channel_id`, so a fixed channel). The fixed channels are `portal-oncall`, `billing-webhook`, `team-discord` and `ops-telegram` (with `chat_id`). Also the name `ops-pager` in a `notify` that the configuration does not have. `ops-pager` in a `notify` that the configuration does not have.
- A second configuration with `storage.read_only = true`, the volume of the fixture and `alerting.postgres` on a second database (26.1a). B794 uses it. The subjects of `fake-pdp` are an author with each right and a viewer with `alert.read` only. A third subject has no `channel.notify` on `billing-webhook` and no `source.query` on one source.

The pages carry these hooks of 9.29. A JSON attribute of a hook holds what the page draws, so a case reads it and not the pixels.

| Hook | Element |
|---|---|
| `data-testid="alerts-band"`, `"alerts-band-toggle"`, `"alerts-filters"`, `"alerts-total"`, `"alerts-banner"` | The band and its chip in the filter row (30a.4), the filter row and the total (30a.5), and the banner (30a.19) |
| `data-testid="alert-group-<folder id>"`, `"alert-group-<folder id>-chart"`, `"alert-group-<folder id>-legend"` | A group card, its merged chart and its legend (30a.6) |
| `data-testid="alert-card-<uid>"`, `"alert-card-<uid>-silence"`, `"alert-card-<uid>-control"` | An alert card and its buttons (30a.7) |
| `data-testid="alert-workspace"`, `"alert-title-row"`, `"alert-chart"`, `"alert-strip"`, `"alert-runs"` | The workspace, its title row, its chart, the strip and the lane of the runs (30a.8) |
| `data-testid="alert-tabs"`, `"alert-actions"`, `"alert-problems"`, `"alert-save"`, `"alert-dry-run"`, `"alert-dry-run-result"` | The tabs and the actions row (30a.9, 30a.13 to 30a.15) |
| `data-testid="alert-query-<ref>"`, `"alert-expression-<ref>"`, `"alert-options"`, `"alert-json"`, `"alert-versions"` | The cards, the options pane, the JSON area and the versions menu (30a.10 to 30a.15) |
| `data-testid="alert-history"`, `"alert-silence-form"` | The tab History and the form of a silence (30a.16, 30a.17) |
| `data-testid="channels-page"`, `"channels-bots"`, `"channels-fixed"`, `"channel-page"`, `"channel-coverage"`, `"bot-test"`, `"picker"` | Settings: Bots and Channels, the page of a bot or of a channel, and a picker (30a.18, 30a.18a) |
| `data-testid="alert-destinations-<k>"`, `"alert-add-destination-<k>"`, `"alert-folder"`, `"alert-message"`, `"alert-message-preview"` | The items of the step k, its area "Add a destination", the Folder field and the Message section (30a.12a to 30a.12c) |
| `data-chart` on `"alert-chart"` and on each chart of a card or a group | JSON: the drawn series with their keys and widths, the lines of the levels, the regions, the ratios, and a draw counter |
| `data-spans` on `"alert-strip"`, `data-runs` on `"alert-runs"` | JSON: the segments of the strip, and the bars of the lane with their runs |

The log of the test holds each request of the page with its time, so a case checks the requests and their delays.

### 32.17 Browser cases

Each case names the paragraph of section 30a that it checks. A text in quotes is a text of 30a.21, with the variable parts of the fixture.

| Case | Check |
|---|---|
| B700 | Addresses (30a.2). Each address of the table opens its view, and "Back" returns. An unknown uid, a hidden alert and an unknown channel give the alerts page or the channels page with "This alert does not exist, or you cannot see it." or "This channel does not exist, or you cannot see it.". `#new` without `alert.write` on a folder gives the alerts page. A query name that 30a.2 does not list, such as `viewer` or `demo`, changes nothing. |
| B701 | The query names of 30a.2. The page writes `q`, `state`, `group` and `channel` with `replaceState` in the order of the table. A new view uses `pushState`, and "Back" gives the page at its scroll position. `open=all` and `open=<folder id>` open groups, and the page never writes `open`. The defaults are `now-24h`, `now` and `off`. |
| B702 | The zone UTC (30a.2 rule 2). In a Chromium with the zone `Asia/Tokyo` and in one with `America/New_York`, each time of the band, the cards, the tooltips and the History is the same, and each absolute time names UTC. The time control has the footer "UTC (UTC+00:00)". |
| B703 | Alerting off: the session has `alerting.enabled` = `false`. The path `alerts` gives the full page "Alerting is off on this server.", and the page sends no request to a route of section 30. |
| B704 | The header (30a.3): the six parts; the tree of the selector with "Alerts", the groups with their alerts, and "New alert"; the search of 100 bytes at most, "Search alerts", "Search channels" and "No match"; the tooltip "<title>: <state word>. <line>". "Back to the alerts" opens the group of the alert and scrolls it into view. "More actions" has "Settings" and a dot with "<n> channel(s) need(s) attention". "New alert" shows only with `access.write` on a folder. |
| B705 | The band (30a.4): one row for each open incident, at most two for an alert; the order by level, then the newest `opened_at`; a `firing` row with 3 members "<key> <value with unit> <level>" and "and <n> more" from `members_open`, also when each member clears; with two open incidents, the marks of each row follow its own `escalation`; "(no labels)"; an `error` row with its reason text; the column titles; the chip "Open incidents" in the filter row with the badge and the tooltip "<n> critical, <n> warning, <n> info", with no level of count 0. |
| B706 | The rules of the band (30a.4): 10 rows, then "Show all <n>" and "Show the first 10"; a click on a row opens the workspace, and a click on a channel mark does not; the chip of the filter row is the toggle, and the band is open at the load. With an absolute `to`, the band is absent. With no open incident: the read `GET /api/incidents?open=false&order=closed&limit=1`, "No open incident." and "The last one, <title>, closed at <HH:MM> (<age> ago).". |
| B707 | A visit runs no source query (30a.4, 30.1 rule 7). The query log of ClickHouse holds no query of Hune while the page loads, opens three groups and a workspace, and refreshes. The runs of the leader (`kind` `alert`) and the probes of the sources (`kind` `probe`) come from the server, and the case does not count them. |
| B708 | The search (30a.5 rule 1): the title or the uid, with the ASCII fold; "Search title or uid"; 100 bytes at most; the total "<n> alerts" and "<k> of <n> alerts". |
| B709 | The selectors (30a.5 rules 2 to 4): the menu with check marks stays open; OR in a selector and AND across; the counts under the other filters; a value of count 0 is muted; `OK` has no count; the channels in byte order; the text "<Name>: <n>". |
| B710 | A change of a filter shows and hides the cards, the legend rows and the groups in place. Only a group whose set of alerts changes draws its chart again: the draw counter of `data-chart` of each other group stays (30a.5 rule 5). |
| B711 | The empty states (30a.5 rule 6): "No alert matches this filter" and "No alert matches these <n> filters"; the hint "Without <chip>, 1 alert matches: <title>, which is <state word>." for the filter of the fewest matches; "Remove <chip>" and "Clear the filters". With no alert: "No alert yet.", and in the mode `authzen` with no visible alert, "No alert is visible to you.". |
| B712 | Group cards (30a.6): the groups in title order, closed at the load. One cell for each group, at the left of the title: the highest word with the count of its alerts (`1 Crit`, `n OK`), and the whole count in its tooltip. The group of the volume has no badge "Read-only files", and Silence is its only action. |
| B713 | Group actions (30a.6). "Add alert" opens `#new=<folder id>`. Rename makes an input with "Save" and "Cancel", the errors "Give a name." and "A group has this name.", the request `PUT api/folders/<id>` and the notice "The group <old> is now <new>.". An author with `alert.write` and no `dashboard.write` on the folder has no Rename. The card has no "Delete". |
| B714 | Disable and Enable of a group (30a.6): one control request at a time for each enabled alert, each with a version; "Each alert of the group is disabled: one version for each alert."; each request with the message `""`; a refusal of `fake-pdp` for one alert gives "<k> alerts of <group> are not changed: <titles>.". |
| B715 | The legend (30a.6): `role="table"` with "Alert", "State", "In breach" and "Last run"; the colour key of each row; "-" for a disabled, unknown, error or not scheduled alert; the tooltip of a row is the line of the alert. |
| B716 | The merged chart (30a.6). The group reads `GET /api/alert-values` one time. A group whose alerts each have a lowest level with one value has "Chart: relative to limit". Its `data-chart` gives value / limit for `above` and limit / max(value, limit / 4) for `below`, the dashed red line `1×` and the soft maximum `1.2×`. A group with a `within` alert has "Chart: Firing or Error count" with the series "Alerts that fire or are in error". The annotations name the alerts, and each alert has a strip. |
| B717 | The state badge of a card (30a.7 rules 1 and 2): `Off`, `Crit`, `Warn` and `OK` on the alerts of the fixture; an alert in error with a level shows `Crit`; one width and one place of the dot; the accessible name "Error, critical" and the tooltip with the full words; the dot of a firing alert pulses, except with `prefers-reduced-motion`. |
| B718 | The state line of a card (30a.7 rules 3 and 4): the card has no series words and no state line. The tooltip of the badge ends with "In breach. Fires in <age>.", "Back to normal. Clears in <age>." and "Last run failed <age> ago: <line text>." with the line text of 24.12, such as "query A timed out". An alert with `keep_state` and a series that clears shows "Last run failed" (25.16). An alert with `if_error` = `ok` shows no such text. |
| B719 | The escalation text (30a.7 rule 5, 25.16): the tooltip of the badge has none for one step; "Step 2 of 3 sent <age> ago; next in <age>."; "...; a silence stops step 3." with `stopped_by_silence`; "next in <age>" for a silence that ends before the due time of step 3; "Step 1 of 2 skipped (silenced) <age> ago". |
| B720 | Channel marks (30a.7 rule 6): the order of `notify`; the icon of the type; a dashed mark for a step that is not due yet; `ops-pager` with the dashed warning mark and "(not in hune.hcl)"; a channel with no `channel.notify` with the generic icon and "<name>: you have no channel.notify on it"; the group name "Channels of <title>". |
| B721 | The line of a card (30a.7 rules 7 and 8): the cells "highest: <value>", "lowest", "worst" and "now"; the tooltip of the first cell with the level words "above", "below", "within <a> and <b>" and "outside <a> and <b>", and "for <age>" or "disabled for <age>"; "interval: <every>"; "last: <age> ago" and "last: <age> ago, error" with the code in the tooltip; "next: <age>"; `-` for a disabled alert, an error, no run and a not scheduled alert; no file name. |
| B722 | The chart of a card (30a.7 rule 9). The card reads `GET /api/alerts/{uid}/values` with `max_series=5`, and `data-chart` holds the series of the answer in its order. A series in breach has 2 px. The card has no "+<n> series". A click on the title or the chart opens the workspace, and a drag zooms and opens nothing. |
| B723 | Disable and Enable of a card (30a.7 rule 11): the control route with `If-Match` and the message `""`; the card draws again in its group; the draw counters of the other groups stay. |
| B724 | The Silence of a card (30a.17 rules 1 and 2): `aria-pressed`; one `uid` silence whose length is `quick_silence_ms`, with the note "Silenced from the card"; "<title> silenced until <HH:MM> UTC."; the tooltip "Silence for <length>. Options: open the alert.". Then "Unsilence" cancels each active `uid` silence of the alert, the series silences included, with "<n> silence(s) of <title> cancelled.". The card has no muted bell. With a `folder` silence only, the button reads Unsilence, pressed and dimmed, with "Silenced by the group: Unsilence on the group card.". |
| B725 | The Silence of a group (30a.17 rule 3): one `folder` silence of the same length and note; "Silence the group for <length>. Options: open an alert."; "Unsilence" while it is active; "<group> silenced until <HH:MM> UTC." and "1 silence of <group> cancelled.". |
| B726 | The form of a silence (30a.17 rules 4 to 7). It opens under the title row and closes at a second click, one form at a time, and it keeps its values after a draw. Series has "Each series" and the keys of one values read with `max_series` = 50 and `max_points` = 1, in byte order: 8 keys for an alert of 8 series, and the row of the keys not listed for an alert of 60 series. Until has the 8 lengths with "1 hour" chosen, "Ends <MM-DD HH:MM> UTC", and no length above `max_silence_ms`. The preview gives "Affected open series: <n> · <keys>" from `members_open`, and "the Error incident". For one key, the page reads the incident one time. An empty note gives "Write a note: 1 to 500 characters." and no request. Escape and "Cancel" give the focus back to Silence. |
| B727 | An active silence (30a.17 rule 8): the event row with "Active" and "Cancel", then "Cancel this silence?", "Cancel the silence" and "Keep", the `DELETE` and "The silence is cancelled.". The volume alert keeps Silence. A `422 invalid_silence` with `too_many` gives "This alert has too many silences: 16 active, or 60 in one hour.". |
| B728 | The title row (30a.8): the `h1`, the state word, the level word, the series words, Silence, "Read-only", the reason, the line and the escalation line; it sticks under the header. At 1366 px it has one line, with the `h1` first and Silence in the row. A Disable with changes keeps the changes: the next Save sends the new etag, writes one `save` version and keeps `enabled`. Delete asks "Confirm delete" and "Cancel", sends `DELETE` with `If-Match`, and shows the alerts page with "The alert <title> is deleted.". |
| B729 | The chart of the workspace (30a.8): "Value of <input>, input of <condition>"; "every <every> · <period>"; the facts "Highest now", "<state word> for", "since <MM-DD HH:MM> UTC" and "Next run", with each sub text of 30a.21; "no value" and the reason for an alert in error. |
| B730 | The lines of the levels (30a.8). `data-chart` has one dashed line for each value of each level, two for `within` and `outside`, in the colour of the severity of the level (`panels/thresholds.js`). The row of the series has the drawn series and "+<n> series". The column at the left has the levels and the states, with their titles. The marks of the runs are under the lane. From top to bottom, the strip, the row of the series, the lane and the marks of the runs are in this order. At 1024 px the column goes above the chart. |
| B731 | The strip and the regions (30a.8). The segments of `data-spans` follow the spans of 30.14 and give `OK`, `Firing`, `Error`, Silenced, Disabled and No run yet, with "<word>, <MM-DD HH:MM> to <MM-DD HH:MM>". A disable and an enable through the control route give a Disabled segment between their versions. The regions have their hatch and their word. The strip has `role="img"` and the name "<title>: states over the period". |
| B732 | The lane of the runs (30a.8): one bar for each run, its height for the duration; a failed run in red with a dot, and the state Error in blue; a run above half of `max_evaluation_time_ms` in yellow with a cap; the last run with an outline; the tooltip of one run; "No run in the period." and its two other forms. Over a long period, `data-runs` has at most one bar for each 3 px, with "<n> runs, <HH:MM> to <HH:MM> UTC" and "longest <d>, median <d>". |
| B733 | The chart of a new alert (30a.8, 30a.14): "No values yet", "Values" and "the Dry run shows the series here"; after a Dry run, the chart title and "Dry run at <HH:MM:SS> UTC, not stored". |
| B734 | The layout of the tab Builder (30a.9): the tabs "Builder" and "History" with "<n> open", with the arrows, Home and End; History not active for a new alert, with "No history yet: the alert is not saved"; the draft state "Not saved yet", "Unsaved changes" and "No changes" with `role="status"`. The toolbar is one row: the versions button, the draft state, "Discard changes", "JSON", Dry run and Save, in this order. At 1100 px the page has one column: the toolbar, the query area or the JSON area, the options pane and the Dry run. |
| B735 | Read mode (30a.9, 30a.19). The viewer and the volume alert get no note, no control that changes the draft, no Save, no "Discard changes" and no Dry run, and the JSON area "Alert JSON, read-only". The JSON view, the versions and the eye stay active. |
| B736 | The query cards (30a.10): "Queries" and "<n> of 8"; the head with the chip of the ref, the eye, "Delete" with 2 queries or more, and "<Kind> · time series", "numbers" or "type unknown"; the row Source, Format, Instant for `prometheus` only, Name, Range, Shift, Min interval and Max points; "Label (Kind, state)" and "<id> (not available to you)"; no pressed segment of Format at first; a source of another kind removes `instant`. |
| B737 | The members of a query (30a.10 rule 4). Range writes `time_from`. An empty Shift removes `time_shift`, and an empty Min interval writes `null`. Max points of 0 and of 10001 give "Use a whole number from 1 to 10000.". The JSON view shows each member. |
| B738 | The eye (30a.10 rule 5): "Hide query <ref> in the chart of the Dry run"; the JSON does not change, and the page sends no request; the chart of the Dry run drops the query. |
| B739 | Add and Delete (30a.10 rules 6 and 7). "Add query" adds `{ "ref": <first free ref>, "min_interval": null }`, and has `aria-disabled` at 8 with "8 queries at most" and "An alert has 8 queries at most.". "Delete" removes the query and the condition that names it, with "Query <ref> removed.". A rename changes the inputs, the Math texts and the condition. The row has no "Options", no "Run" and no lookup. |
| B740 | The panel editor keeps its query area (30a.1 rule 2). The cases B16 and B17 pass with `editor/query_area.js` in the layout `strip`. |
| B741 | The add row (30a.11): "Expressions" and "<n> of 16"; "No expression. Add a Threshold: it is the condition."; "Add" with the four kinds; `aria-disabled` at 16 with "16 expressions at most"; Threshold not active when a Threshold exists, with "One Threshold: the condition"; the two notices. |
| B742 | A new expression (30a.11) takes the first free ref. Reduce, Resample and Threshold take the last ref as input, Math takes `$<last ref>`, and a Threshold has one empty level. A change of the kind keeps the ref and the input, Reduce and Resample keep the function, and a change to Math writes `$<input>`. |
| B743 | Reduce and Resample (30a.11, 23.14, 23.18): the functions "Last", "Mean", "Min", "Max", "Total" and "Count", with no "Sum" and no "Median", write `last` to `count`; Mode "Strict" and "Drop non-numeric" with no pressed segment at first; Window with `5m`. |
| B744 | Math (30a.11): one field of 1,024 bytes; the help "Earlier refs: $A $B." or "Earlier refs: none." with each operator and the 9 functions, by `aria-describedby`; the text `$A +` shows the error of the server with `bad_format` and its column. |
| B745 | Threshold (30a.11, 23.19): a level row with Severity, the operator "is above", "is below", "is within range" or "is outside range", and Value, or From and To; "Remove level <k>" with 2 levels or more, and "Level <k> removed."; "Add level" with `aria-disabled` at 3 levels and "Each severity has a level." as its tooltip and its notice; a change of the operator keeps the first value and adds or removes the second; the help "From the lowest severity to the highest: info, warning, critical.". |
| B746 | The condition radio and the inputs (30a.11). "Alert condition" is active on the Threshold only. Another card has "Only the Threshold can be the condition: its levels give the severity." and the name "Alert condition: <ref>, not possible: not a Threshold". An input lists the earlier refs, and a later ref from the JSON shows "<ref> (not earlier)". |
| B747 | The options pane (30a.12): the groups Alert, Evaluation, Failures and Notify, with "<n> error(s)" or "<n> required", each of which opens and closes with its head; Title of 128 characters; Uid for a new alert, which follows the slug of the title, cut to 40 characters, until an edit, with "Fixed after the save"; Folder with "Choose a group" and the folders with `access.write`; the field Unit of 10.3. |
| B748 | Evaluation and Failures (30a.12): Every with "<min interval> to 7d"; "Fire after" and "Keep firing for" with "None" and "After" or "For", no pressed segment, and `null` with a field that is not active for "None"; "If there is no data" and "If the run fails" with "Choose…" and no preselection; the four values and their four help lines. |
| B749 | Notify (30a.12): "On" and "Off" with no pressed segment for a new alert; for a saved alert, a switch that sends the control route at once, also while the draft has changes, and a next Save that keeps `enabled` with the new etag; "Step <k>", After with `0m` and `15m`, and the chips; "Add a channel…" lists the channels of `GET /api/channels` that the step does not hold, with "(in step <k>)", and hides at 8; "Add step" with `aria-disabled` at 4; the chip of a failed channel with "The last send failed: <detail>"; `ops-pager` as a dashed chip. |
| B750 | Live validation (30a.13 rules 1 and 2). A key applies to the draft 300 ms after the last key. `POST /api/alerts/validate` goes 1 s after the last change, within 100 ms. A new request aborts the request in flight, and the page keeps the last answer until the next answer. |
| B751 | Problems (30a.13 rules 3 to 5). `missing_member` gives "Required." under a field with a dashed edge, and "Required: <words>." on a card, with the words of 30a.21. Another code gives `aria-invalid` and the line "<message> <code> <pointer>". An item with no place shows at its nearest parent. |
| B752 | The problem count (30a.13 rule 6): "<n> errors" and "<n> required"; a click and F8 go to the next problem in the order of the page and open a closed group; the place flashes one time, and not with `prefers-reduced-motion`; the tooltip "Next problem (F8)". |
| B753 | The JSON view (30a.13 rules 7 to 10): the options pane is hidden, and the area has the height of its text with no scroll bar of its own, so the page scrolls; the canonical text; a valid object applies at once, with no "Apply"; "Fix the JSON first: line <L>:<C>." and "The JSON must be an object." stop the way back; the wavy line, the gutter mark and the hover after 400 ms, or 150 ms with a card open; Escape and F8; "member <name> is given 2 times" from the page; each other message as the server gives it. |
| B754 | The refusals of the Dry run (30a.14 rules 1 and 2). With no `access.write` the builder has no Dry run button. A source with no `source.query` gives "Refused: you have no source.query on <id> (query <ref>)..." in the card and no request. A syntax error and problems give their refusals, and a `403 forbidden` of the server gives the text of `source.query`. `403 ceiling_exceeded`, `503 server_busy`, `422 invalid_document`, `403 read_only_store` and no answer give the error answers of 30a.21. The chip is "Dry run: refused". |
| B755 | A decided Dry run (30a.14 rules 3 to 8): the body with `uid` or `folder`, and `document`; "Result" and "Firing" with the level; "<k> of <n> series in breach, the highest at <level>. It fires when the breach lasts <d>." or "... It fires at once (fire after: None)."; "Condition <ref> per series" with "<v> → 1" and "In breach"; the ref tables in ref order with their words; 100 rows, then "Show <n> more"; "At <HH:MM:SS> UTC · <duration> · nothing stored or sent". The state tables and the fake channels do not change. |
| B756 | A Dry run that does not decide (30a.14 rules 5 and 12): no data gives "If there is no data: <value word>." from `option`, with the class and the code; a failed ref gives "<ref> failed: <code>.", and a later ref "<ref> did not run: an input failed."; an error gives the reason of 24.12 and "error: <code>"; `keep_state` gives "No change"; the chips "Dry run: no data", "Dry run: error", "Dry run: no breach" and "Dry run: <n> in breach". |
| B757 | The chart of the Dry run (30a.14 rules 9 to 11): the query that feeds the condition, 5 series and the dashed lines of the levels. It is in the workspace chart for a new alert. For a saved alert it is in the result card, and the workspace chart keeps the stored values. The eye removes a query, and the chart draws from the last answer with no request. The chip says "on an older draft" after a change. |
| B758 | Save (30a.15). Save is active when the JSON parses, no problem exists and the draft differs. Its tooltip has "Save: writes a new version", "No change to save", or "Fix the <n> problem(s) first:" with 3 problems at most, and the last line "The save needs: alert.write on the group <folder>, source.query on <ids>, channel.notify on <names>.". Ctrl+S and Cmd+S save. A key save with problems gives "Save refused: <n> problem(s)." and the focus on the first problem. |
| B759 | The requests of a save (30a.15): `POST /api/alerts` with the folder for a new alert; `PUT` with `If-Match` and `Idempotency-Key` for a saved alert; the message `""`, with no field and no strip for a message; "Saved as version <n>.". After a network failure, "Retry" keeps the `Idempotency-Key`, and the draft stays in `localStorage` until the save succeeds. |
| B760 | A new folder of a saved alert (30a.15). Save sends `POST /api/alerts/{uid}/move` with `If-Match`, then the `PUT` when the document changed too. |
| B761 | Conflicts (30a.15, 10.10). A second context saves first. The conflict screen is in the left column, with "The alert changed after you opened it." and the three choices, each with its result. A move gives "The alert moved to the folder <title> after you opened it." and "Save in the new folder". A delete gives "The alert was deleted after you opened it." and "Download my draft". |
| B762 | Discard and leave (30a.15). "Discard changes" shows with changes, asks "Discard the changes?" or "Discard the new alert?", and gives "The changes are discarded."; a new alert then shows the alerts page. The selector, the way back and "New alert" ask "The changes are not saved." with "Discard and leave" and "Stay". The browser "Back" keeps the draft. |
| B763 | The versions menu (30a.15): a popover, not a dialog; "v<n> · <author> · <MM-DD HH:MM>"; pages of 50 with "Load more"; each row with its kind of 22.15, "saved", the author, the time, and the message when it is not empty. "Copy the JSON" and the download give the canonical bytes. With `server.history = false`, the button says "No history on this server" and is not active. The files have the names `<uid>-v<n>.alert.json` and `<uid>-draft-<YYYYMMDD-HHmmss>.alert.json` (22.3). |
| B764 | Compare and Restore (30a.15). Compare shows the diff of 10.15 in the left column, with "Version <n> of <MM-DD HH:MM> UTC, by <author>, and the draft (not saved)" and "Back to the builder", or "The two documents are the same.". Restore is absent on the current version, asks "Restore version <n> as version <m>?", sends `POST /api/alerts/{uid}/restore` with the message `""`, and gives "Version <n> is restored as version <m>.". A save closes Compare. The volume alert has one row "File" with Copy and Download. |
| B765 | Drafts (30a.15, 10.8): the keys `hune.alert-draft.v1.<uid>` and `hune.alert-draft.v1.new`; "You have changes that are not saved, from <time>." with "Resume" and "Discard"; "The alert changed since then."; with no storage, "Hune cannot keep your draft in this browser. Save soon."; in a second tab, "This alert is open for edit in another tab."; the save removes the draft. |
| B766 | The incidents of the tab History (30a.16): `GET /api/incidents?uid=<uid>`, the newest first; 12 rows, then "Show <n> more"; "Last <retention>" from `incident_retention_ms`; the columns; a row with "<keys> and <n> more"; a row is a button for Enter, Space and a click, and the events of the selected incident get a band; "No incident in the last <retention>.". At 1100 px, the two cards are one under the other. |
| B767 | The messages of the tab History (30a.16): one block for the rows of one kind and one `created_at`, one for each step of the `opened` rows, with "Step <k>", "Raised to <level>", "Repeat" or "Recovered", the time and the channels, and the text of 28.3 equal to the text of `GET /api/incidents/{id}`. A REPEAT row of the fixture also gives the event "Repeat sent". "Step <k> goes to <channels> at <HH:MM>.", and "Step <k> to <channels> at <HH:MM>: a silence stops it." with `stopped_by_silence`. A failed delivery has its warning mark with `channel.notify`. The viewer sees the texts with `alert.read`, and no result of a send of a channel with no `channel.notify` (27.11). |
| B768 | The alert events (30a.16): the reads of 30a.16 in the request log, 2 at a time at most; the filter "All", "Incidents", "Silences", "Saves" and "States" with counts, the version events `enable` and `disable` in "States", and the event "Runs fail" from `last_run.failing_since`; "Lowered to <level>", and no event for a join or a leave; 40 rows, then "Show <n> more"; "Saved · version <n>" and the other version events; the save details "Channels: + <a>, - <b>", "Escalation: <n> → <m> steps", "Threshold <ref>: <old> → <new>" and "<member>: <old> → <new>"; the incident, silence and state events; "No event of this kind in the last <retention>.". |
| B769 | Settings > Channels (30a.18): the `h1` "Settings"; "Each critical alert reaches at least one channel that can post." in a success callout. With a failed channel, "<n> group(s) have critical alerts that reach no channel that can post." with one line for each group. A channel with no send gives the neutral "<n> critical alert(s) reach only channels that are not checked yet.", and a test send does not change it. The coverage reads `last_send` of `GET /api/channels` (30.17). |
| B770 | The two lists of Settings (30a.18). The section "Bots" has the columns "Bot", "Status", "Used by" and "Last send", with `Ready`, `Error` with the detail or `Not checked yet`, and "<n> alerts · <m> destinations" or "No alert". It has no test button and no server count. With no bot in the file, it shows "No bot yet. ..." and the block to copy, and the page has no button "Add a channel". The section "Channels" has "Channel", "Used by" and "Last send"; "<Type> · <label>"; the group chips "<group> <n>"; "Delivered, <age> ago", or "Failed, <age> ago" with "<WORD> · <detail>", or "No send in the kept rows", or "Unknown: the alert state database does not answer" from the member `alerting`; "Not listed: no channel.notify" with the names. The DOM holds no token, URL, host, chat id, group or address of the configuration, and no word "Access". |
| B771 | Coverage and warnings (30a.18): the table "Coverage of the groups" with the counts, "·", the tooltips of the cells and of the column heads with each reason of 30a.21, the column of the critical alerts and the legend; the card "Warnings" with "<n> warning(s)" or "No warning."; the warning that names `ops-pager` with "which is not in hune.hcl: the alert does not run.", the warning of failed sends with the count `failed_in_a_row`, and "no alert notifies this channel". |
| B772 | The page of a fixed channel (30a.18): the title row with the type, the label and "Send a test" with "Sends a real TEST message". A test sends `{}` and gives "Test sent in <duration> at <HH:MM:SS>.", and the fake server gets one TEST message of AL-N20. A failed test gives "Test failed at <HH:MM:SS>: <text>.". "Used by" starts with the warnings of the channel. The card "Delivery" reads the sends with `limit=20` for the strip, its name "The last sends of <name>" and its cell tooltips, and with `result=failed` and `limit=10` for "Last failures" with the columns "When (UTC)", "Message" and "Delivery". The Discord channel with a webhook shows "Webhook set by the configuration file" and its DOM holds no URL. A locked bot shows "Messages go to the target that the configuration file sets." and no id. The page has no card "Destination" and no selector. |
| B773 | A subject with no `channel.notify` on `billing-webhook` (30a.18, 30a.19): no row; `#channel=billing-webhook` gives the notice of 30a.2; the area "Add a destination" does not list it; its mark has the generic icon. |
| B774 | A viewer with `alert.read` only (30a.19): "View only. Ask for alert.write or alert.control."; no "New alert", "Add alert", Rename, Disable, Enable, Delete, Save or Silence; the Dry run not active; the builder in read mode. |
| B775 | The volume alert (30a.19): the workspace has no badge "Read-only"; the card has no lock and no Disable; the builder toolbar has the line "File reports/nightly-export.alert.json" next to Versions; no Delete or Save; Silence stays; the fact "disabled" with no age and no file; one Disabled segment over the period. |
| B776 | PostgreSQL away (30a.19): the proxy cuts the connections. The banner "Alerting does not run: the alert state database does not answer since <HH:MM>." with `role="alert"` is above the page and above the workspace. The page shows `Unknown`, "Open incidents unknown: the alert state database does not answer.", "Unknown: the alert state database does not answer." in each chart, "every <every> · the runs are unknown", and the texts "Unknown: ..." of the versions, the incidents and the sends. |
| B777 | No pod leads (30a.19): a test session holds `LEADER_LOCK_KEY`. The banner is "Alerting does not run: no Hune pod leads since <HH:MM>.", the runs line is "<age> ago · no run while no pod leads", and the fact is "no pod leads". |
| B778 | Widths (30a.20): 3, 2 and 1 cards in a row at 1500, 900 and 899 px; at 1100 px, the chart of a group under its text and one column in the builder and the History; at 699 px, the title row scrolls with the page; the band at 1000 px, which hides "Series in breach, or reason" and "Channels" for the eye only, and at 560 px; the card at 560 and 520 px, where Silence and Disable keep their names and their tooltip; the legend at 400 px; the channel list at 1140 and 520 px. |
| B779 | 390 px (30a.20): no horizontal scroll on the alerts page, the workspace with Builder, JSON and History, a new alert, `#channels`, a channel page, the page of a bot with its picker open and with a refused token, and the area "Add a destination" with a picker; a table scrolls inside its card; each target is 24 × 24 px or more. |
| B780 | axe-core with the rules of 9.26 gives no violation in both themes on the alerts page, the workspace with Builder, JSON and History, a new alert, `#channels`, a channel page, the page of a bot with its picker open and with a refused token, the area "Add a destination" with a picker, and the Message section (30a.20, 9.26). |
| B781 | The themes (9.25): the theme button gives System, Dark and Light on each alert page; each chart draws again after a change; the colours of the levels and of the states come from the tokens of the theme. |
| B782 | Keys and focus (30a.20): the keys of the selector and of the menus (9.6, 9.7); Escape closes the hover, a menu, the form of a silence, a rename and a confirmation, in this order; after a draw, the focus goes back to the same control. The band, the legend and the channel list have `columnheader`, and a title hidden for the eye stays for the screen reader. The notices, the problem lists and the result of the Dry run have `aria-live="polite"`. The accessible names of 30a.21 hold: "Alert", "Open incidents", the listboxes "State", "Group" and "Channel", "Expression <ref>", "Level <k>", "Step <k>". The chip of the Dry run takes the focus. |
| B783 | The draw time (30a.20): the page of 16 alerts in 4 groups draws in 300 ms or less after the list answer, the minimum of 5 loads. A chart draws when its card comes within one window height. The charts in view share one y gutter. The page sends one `GET /api/alert-values` for each group in view, at most 4 chart reads at a time, and no read gets `503`. |
| B788 | The errors of actions (30a.21). Fake answers give each text of the block: each `reason` of `422 invalid_silence`, a `403` and a `409` of a control, a `422 invalid_document` of an enable with a class C fault, a group action with failures, `503 server_busy` of a test with its `Retry-After`, `503 alerting_unavailable`, another code, and a validate that does not answer ("The server does not check the draft now..."). |
| B789 | Problems at their places (30a.13). The draft `tests/fixtures/alerts/browser/errors.alert.json` gives one problem of each code: `not_ordered`, `mixed_direction`, `not_stricter`, `not_threshold`, `not_used`, `bad_reference`, `not_unique`, the errors of `after`, and `bad_format` for an enum value outside its list. Each shows at the place of its pointer with its code, and F8 visits them in the order of the page. |
| B790 | Removals and the focus (30a.20). "Remove expression <ref>" with "Expression <ref> removed.", "Remove step <k>" with "Step <k> removed.", and "Remove <name> from step <k>". After each add, the focus is on the first control of the new item; after each removal, on the "Add" button of the same kind, or on the select of the step for a channel. |
| B791 | Tooltips by keyboard and touch (30a.20). The escalation line, the channel marks, the strip segments and the lane bars take the focus or name their tooltip. The tooltip shows on focus and on a tap, and Escape or a second tap hides it. The arrow keys move from one bar or segment to the next. |
| B792 | A new alert and its first save (30a.9, 30a.15). `#new` shows query A, no expression, "Step 1" and the Required word of each other member, and the JSON view holds the draft of 30a.9 only. After the `201`, the address is `#alert=<uid>` by `replaceState`, the key `hune.alert-draft.v1.new` is gone, and the tab Builder shows "Saved as version 1.". |
| B784 | Hostile texts. A series key and a channel label that hold `<img src=x onerror=alert(1)>` and `<b>x</b>` show as text in the band, the cards, the tooltips, the tab History and the forms. A note with quotes and `&` shows as text too. A note with `<` gets `400`, and a title with `<` gets `422` (rule 9 of 7.37). A reason is a fixed text (24.12). No element and no script come from the texts. |
| B785 | No `securitypolicyviolation` event and no console error on each alert page of the suite, as B15. |
| B786 | The alerts page, its views and its links work through a proxy that removes the prefix, under `/hune/` and `/grafana/` at the same time. No request of the page leaves the prefix of its address (30a.2, B26). |
| B787 | The refresh (30a.6). The button "Refresh" and each tick of the interval read the list and the values of the charts in view again, and send no source query. The runs and the probes of the server do not count, as in B707. |
| B793 | The way from the dashboards (9.6, 30a.3, 33.21). With `alerting.enabled = true`, the selector of a dashboard ends with the root row "Alerts" and the bell icon. Enter on the row opens `alerts`, and in edit mode with changes the leave warning of 10.2a comes first. With `alerting.enabled = false`, the menu has no such row. |
| B794 | A read-only instance (30a.19), with the second configuration of 32.16. The page has no "New alert", no "Add alert" and no Rename. Each group has Silence only, and the Silence of a group makes one `folder` silence. Each card has Silence and no lock and no Disable. The builder is in read mode, with no Dry run. The versions menu has the row "File". |
| B795 | The merged chart of a group is straight segments (30a.6): each alert of the fixture is one run of 6 values or more, with one dot at its start when the start is in the range. Values 360 s apart in a bucket of 200 s are joined, with no dot. |
| B796 | The strip of states (30a.8): the segment "No run yet" has a colour that is not the colour of OK. |
| B797 | The shape of the cards (30a.7 rules 13 and 14). On the cards of the fixture, whatever their state, the badge, Silence, Disable (both with one width), the pencil or the lock, and the four cells are at the same place, and the cards of one row have one width. A reader with `alert.read` only has the same places, with the buttons dimmed and the lock "Read only: needs alert.write". A writer has the pencil "Edit the alert". |
| B798 | The button "Alerts" of the home page (30a.3): a link to `alerts` at the left of "New", with the slot of the open incidents. The count is the count of the chip of the alerts page. The width is 160 px with open incidents and with none (the dot is green, the count is `0`). |
| B799 | The home page of a server with alerting off has no button "Alerts" and runs no read of `GET /api/incidents` (30a.3). |
| B800 | The page of a Discord bot (30a.18), with the targets of the fake server. The title row has the name, the word "Discord" and the label. The state line has `Ready` and "The bot is in 3 servers. <u> of <t> channels can take a message.", and `role="status"`. The cards are "Used by", "Delivery" and "Test": no card "Destination" and no selector. "Used by" lists each destination as a path with its alerts as links, "<m> destinations · <n> alerts" and "A rename of the bot in the file breaks these alerts." The list of the targets is read one time at the open and again only at "Reload the list". |
| B801 | The test on the page of a bot (30a.18). "Send a test" opens an inline area with the picker, and the line "The test goes to: <label>". "Send test to #<channel>" sends `{"to": "<id>"}`, the fake server gets `Test from Hune`, and the chip "Delivered to <label>, <age> ago" shows. "Cancel" closes the area and saves nothing. A refusal shows "Test failed: class destination_gone." (28.9, rule 8: this class has no status). A second test within `TEST_MIN_SPACING` shows "Wait <n> s before another test". The DOM has no `aside`, no `dialog` and no drawer. |
| B802 | A bot with no `alert.channel.write` (30a.18). The button "Send a test" is off with `aria-disabled="true"` and the reason "Choosing a destination needs alert.channel.write." at its left. A click sends nothing, and the page sends no request to the routes of the targets. The state line shows from `last_send` only. |
| B803 | The Discord picker (30a.18a). The rail of the servers in the order of the answer, "<u> of <t> usable", the loose channels first, the categories that open and close, "Announcement" on a type 5, the filter that matches the channel name only, with no case and with a first `#` ignored, a category with no match that leaves, the same name in two servers that shows twice, "Selected" and "Added". The keys: Down on the filter box, Home, End, Enter, Space, Escape and Tab. Under 400 px the rail is a select. The names come from Discord and show as text. |
| B804 | The Telegram picker (30a.18a). One list in the order of the title, with the type word and `@<username>` or the id, "Chats seen in the last 24 hours", "<u> of <t> can post", a chat with `can_post` = `false` with its reason and no pick, the note about the 24 hours, and "Find a chat by @name or id". A find shows the chat at the top, and a `404 chat_not_found` shows "No chat found for <text>." |
| B805 | The states of a picker (30a.18a), one fake answer for each: no server, servers with no usable channel, a refused token (401) with the text for the operator and no token in the DOM, a read that fails, a list that is too large, `server_busy` with "Wait <n> s", no Telegram chat, and `updates_unavailable`. Each state has "Reload the list" or "Retry". The page makes no read for a locked bot. |
| B806 | The editor, step Notify (30a.12c). A step shows a chip for a fixed channel and a row "<label> · via <bot>" for a destination, each row with a test button and a remove button. "Add a destination" opens the inline area. Step 1 lists the bots, then "Channels" with "Adds at once". A fixed channel adds as a chip at once. A locked block shows "fixed to <target>" and adds as a text item. |
| B807 | "Add a destination" for a Discord bot and a Telegram bot (30a.12c, 30a.18a). Step 2 is the picker. A destination that the step holds shows "Added". "Will add: <label> · via <bot>" and "Use this channel" add the row, and "Cancel" closes the area. The draft then holds the object `{channel, to, label}`, and `format_version` is 2. A step with 8 items has the button off. |
| B808 | The format written at the save (22.8, 30a.12c). A draft with fixed channels only is saved with `format_version` 1. A draft with one destination is saved with 2. The removal of the last destination makes the next save write 1. The author sees no format. |
| B809 | An author with `alert.write` and no `alert.channel.write` (30a.12c). The bot rows are text. The area lists the fixed channels, the bots show "Locked", and the line "Choosing a Discord or Telegram destination needs alert.channel.write." shows. The page sends no request to the targets. The author edits the title and saves, and the save keeps the destinations. The save needs `channel.notify` on each channel that the document names (27.7). A reader with no `access.write` sees the rows as text with no button. |
| B810 | A destination that is gone (30a.12c). The list read at the open has no such id, or the newest failed send has the class `destination_gone`: the row has a red edge and the line, the toolbar has "<n> destination(s) gone", and "Choose another channel" opens step 2 for the same bot. Save stays active, and the page sends no request to Discord at save. A Telegram row has its own sentence. |
| B811 | The test of a row (30a.12c). A destination row sends `{"to": ..., "alert": {...}}` and the fake server gets the real message of the draft. When the draft has a Message, the text has the prefix `[TEST] ` (28.10 rule 6). With no Message, the text has the word `TEST`. A fixed chip sends `{}`. The chip under the row shows "Sending a test…", "Delivered to <label>, <age> ago", the refusal with the status, the class and the code, or "Wait <n> s before another test". The test works with an unsaved alert. |
| B813 | The Folder field (30a.12a). The field is text with the suggestions: the title, the id and the count, 6 rows at most then a scroll, the filter on the title or the id with no case and the part in bold, Down, Up, Enter and Escape. A pick gives the chip "<title> · <id>" and the cross clears it. There is no select and no row "Create folder". The helper text shows. |
| B814 | A new folder (30a.12a, 22.17 rule 6). The name `Night shift` gives the chip "Night shift · night-shift" with "New" and "A new folder is made when you save the alert." Nothing is sent before the save. The name `Équipe réseau & sécurité` gives `equipe-reseau-securite`. The name `Api` gives the id of an existing folder, shows that folder and makes no folder. |
| B815 | The errors of the Folder field (30a.12a). `!!!` shows "The name needs a letter or a digit.". A name that gives 44 characters shows "The id would be longer than 40 characters. Use a shorter name.". The field has `aria-invalid` and a red edge. Save is not active. |
| B816 | The save with a new folder (30a.15). The page sends `POST /api/folders` with `{"id": "night-shift", "title": "Night shift"}` and then `POST /api/alerts`, in this order. A `201` shows the workspace. A failure of the second request keeps the folder, the chip shows "Created", and the callout says "The folder exists now. The alert was not saved: <reason>." The next save sends the alert only. A `409 already_exists` shows "Another person just created night-shift. Choose it.". A `403` shows "Creating a folder needs dashboard.write." and keeps the draft. |
| B817 | The Message section (30a.12b). It is at the end of the left column. The fields have the counters `<n> / 500` and `<n> / 200` and the helps. A click on a chip inserts `{{name}}` at the caret. The series chips are active in the field "Line of each series" only. The label chips come from the last result. An empty field is not in the saved document. |
| B818 | The preview (30a.12b). The switch Discord, Telegram and Email changes the text, the counter and its limit (2,000, 4,096, none), the escape and the subject of the email. The text equals the vectors of AL-N23, AL-N26 and AL-N30 (FE-210). With no result, the preview uses the sample series and says so. The line "<L> of <N> series listed." and "<M> more" show. |
| B819 | An unknown variable (30a.12b). `{{lag}}` shows a wavy line and "Unknown variable lag. Variables: <list>.". The preview shows "No preview: fix the message first.". Save is not active, and its tooltip is "Fix the 1 problem first:" with the list (30a.21). The server refuses the same text with `bad_format` at `/message` (AL-V67). |
| B820 | The tones of the counter and the warning (30a.12b). The counter is green below 90 %, amber from 90 % and red above the limit. The line "The longest text is <W> units for <name> (<type>), limit <L>." shows. A red counter blocks Save, shows the error `out_of_range` at the field, and the server gives the same error (AL-V73, AL-V75, AL-V76). The sizes equal the vectors AL-V73 to AL-V76 (FE-210). |
| B821 | The escape in the preview (30a.12b). A label value `ch_1` and `ch*2` shows as `ch\_1` and `ch\*2` in the bytes of the Discord preview, and as the plain values in Telegram and Email. The text of the author keeps its Markdown. The link is never escaped. |
| B822 | The coverage with destinations (30a.18). A destination counts for its bot in the coverage, the filter Channel and the warnings. A bot with a destination that is gone shows the warning of the failed sends. The section "Bots" shows "<n> alerts · <m> destinations" from `used_by_alerts` and `used_by_destinations`. |
| B823 | No side panel and no read-only mark (D195, 30a.1). On `#channels`, on the page of a bot, in the area "Add a destination" and in the Message section, the DOM has no `aside`, no `dialog`, no drawer and no element with `position: fixed` at the side. With the second configuration of 32.16, no page draws a badge or a line that says "read only" for the instance. |
| B824 | The test fixture of the bots (32.16). The browser configuration has the bots `ops-bot` (Discord), `ops-chat` (Telegram) and `dev-bot` (Discord, refused token), the bot `alerts-bot` (Discord, with `channel_id`), and the fixed channels `portal-oncall`, `billing-webhook`, `team-discord` (a Discord webhook) and `ops-telegram` (a Telegram bot with `chat_id`). The fake `fake-channels` serves the lists and the tests. |

### 32.18 CI jobs and policy checks

The job `alerting` runs `tests/ci/alerting.sh`, which runs the cases of the job `alerting` in 32.6 and 32.7. The jobs `rust`, `store`, `pgwire`, `api`, `frontend`, `browser`, `failover`, `nightly` and `load` run their groups as 32.2 says. The groups on SQLite (AL-T21 to AL-T35 and AL-P28 to AL-P32) and the seed groups AL-T36 to AL-T38 need no container.

| Job | When | Command | Main steps |
|---|---|---|---|
| `alerting` | push | `tests/ci/alerting.sh` | `docker compose -f tests/compose/alerting.yaml`, then the cases AL-P and AL-C of the job `alerting` |
| `nightly` | each night | `tests/ci/nightly.sh` | Also the cases AL-P of the job `nightly` and 1,000 seeds of AL-R; the targets AL-F with `--local` only (16.16) |
| `load` | manual | `tests/load/run.sh alerting` | 32.13 |

- `tests/ci/all.sh` adds the job `alerting` to the jobs of the merge gate. The job waits for the task `build-binary` (16.17a). The merge gate runs the job `alerting` and the alert cases of the other jobs from the exit of their milestone (33.10). The file `tests/ci/gate-cases.txt` gets their lines.
- The time of the job `alerting` is not known (33.10). When its first full run takes more than 3 minutes, it splits in two jobs: AL-C, and AL-P. The job `image` checks that the release binary refuses the argument `--test-hooks` (32.1 rule 4).

The job `policy` adds these checks (16.18):

| Check | Command |
|---|---|
| Vector ids | `tools/check-alert-vectors.py` compares the ids of each file of 32.3 with the ids of the tables of 23.27, 23.28, 23.29, 25.17 and 28.12 in `docs/09-alerting.md`. |
| Raw characters | `tools/check-alert-vectors.py` fails when `docs/09-alerting.md` or a file of `tests/golden/alert/` holds a raw character of 32.1 rule 6. |
| No key in a fixture | No file of `tests/golden/alert/` or `tests/fixtures/alerts/` holds a text with the form of a token of 29.5 that does not start with `test-token-`. |
| SQLite state file | Only `hune-store/src/sqlite/` and `hune-store/src/volume/` write a file (R4, 26.1b rule 8). No crate outside `hune-store/src/sqlite/` uses `rusqlite` or `libsqlite3_sys`. |
| SQLite source | The lock of `vendor/libsqlite3-sys` matches the source, and its build script reads only `OUT_DIR` and looks up no tool (26.1b rule 5). |
| Panic strategy | No profile of `Cargo.toml` sets `panic = "abort"`. A panic thus ends one run with `internal_error` (24.12), and not the process. |
| Documentation language | The check of 16.18 reads `docs/*.md`, so `ste_lint.py` runs on `docs/09-alerting.md`. |
| Configuration reference | The check of 16.18 compares `print-reference --format markdown` with `docs/configuration-reference.md`, with the blocks of section 29 (AL-K09). |

## 33. Open items of alerting

This section is the one list of the open points and of the decisions of the alert module. Each item gives a question, its state, its paragraphs and a reason. The state "Open" tells that the text has no rule yet. The state "Settled by default" tells that the text applies the rule of the item until the owner confirms or changes it. The state "Decided" gives the choice of the owner: the text applies it as a rule, and the item keeps its number. No other section of this part holds an open point that this section does not name.

### 33.1 The provisional numbers

Settled: the merge of this part checked each block of 21.7 against the specification, the tests and the code of Hune 0.6.2. The blocks are D170 to D179, D185, D186, T150 to T199, C32 to C49 and W16 to W20. The other blocks are B700 to B799, FE-200 to FE-239 and the schema steps 4 and 5. No other work used a number of these blocks. A number of the registers D, T and B never changes (21.7).

### 33.2 The channel types and the SMTP client

Question: are the five types of 28.1 the right set for this version, and how does Hune send email? Decided: the five types, and a small SMTP client of Hune for `email` with the commands of 28.8 rule 3 only. The client uses TLS from `rustls`, and the build adds no crate (29.5, T189). The client needs a review of `STARTTLS`, `AUTH PLAIN` and the line rules. Rejected: a new SMTP crate, which adds a dependency and its reads of the environment, and no type `email`. Reason: the channels in use are an SMTP provider, an HTTP API with a header key, and Discord.

### 33.3 The token in a URL path, and the mentions of Telegram

Question: does Hune accept a channel key in a URL path, and plain text that Telegram reads for links and mentions? Decided for the key: yes, as a secret of `_env` or `_file` that Hune never logs, with the controls of T178 (28.6, 28.7). Settled by default for the text: no parse mode, with the controls of T174. Telegram then shows an `@name` of a series key as a link and can notify that member of the chat. Rejected: no types `telegram` and `discord`, or the Telegram text in HTML with each data text in `<code>`. Reason: one fault of an HTML escape makes Telegram refuse the whole message.

### 33.4 Alerting with a volume and with a read-only store

Question: can each store, a volume and PostgreSQL, run alerts, editable or read-only? Decided (D186): yes. A volume holds the alert files `<uid>.alert.json`, and their folder is their group (22.10, 22.11). An editable volume writes them as it writes a dashboard file (22.10 rules 10 to 16). A read-only store writes no alert and keeps the alert state. The channels are those of `hune.hcl`, for example the type `portal`.

The state of the alerts is in one of three places (26.1a, 26.1b). A PostgreSQL store keeps it in its own database. A volume keeps it in a SQLite file. An editable volume uses the default file in the volume. A read-only volume uses `alerting.state_path` or the database of `alerting.postgres`. C41 and C44 to C48 give the rules.

Two pods need PostgreSQL, because one process holds a volume (5.16). Rejected: a second form of connection block, a key that names a source block, and a schema of the state alone (26.1a, the reasons).

### 33.5 A folder for an author with only `alert.write`

Question: can an author with `alert.write` and no `dashboard.write` make a folder? Decided: no. The routes of the folders keep their actions (22.16 rule 5), and an alert needs a folder (22.17). The operator makes the folders. Rejected: the action `alert.write` on the service also makes a folder. Reason: a folder holds dashboards and alerts, so one action owns it.

### 33.6 The lock session and a pooler

Question: how does Hune keep one leader when a pooler is between Hune and PostgreSQL? Settled by default: Hune reaches the primary server with no pooler, with `storage.postgres.host` or `alerting.postgres.host` (26.10 rule 5, 26.1a). Behind a pooler in transaction mode, a pooled backend can keep the lock, and no pod leads until the pooler closes it (AL-P08). The fence statement and the watchdog of 26.10 limit the damage. Recommended: confirm, with no new key, because an advisory lock belongs to one server session and Hune cannot see a pooler at the start.

### 33.7 The signal "alerting is down"

Question: how do people learn that no alert can fire? Open. No message goes out while PostgreSQL is away or no pod leads, because a send needs its row (T168). The page shows the banners of 30a.19, and the events of 26.19 and the metrics of 26.20 show the state. Recommended: an external watch on the sum of `hune_alert_leader` and on `hune_alert_last_tick_timestamp_seconds` (31.8), with a rule for Prometheus in the guide of the operator. Reason: a module cannot report its own stop through itself.

### 33.8 The history of alerts with `server.history = false`

Question: should an alert keep its versions when `server.history` is `false`? Settled by default: one rule for all documents (22.19), so the store keeps the newest version only. An alert runs with the identity of the service and sends source data to channels, so its versions are its audit record (T159). The other choice keeps a history of alerts in all cases, which needs a rule apart from `server.history`. Recommended: keep one rule, and tell the operators who need an audit to keep `server.history = true`. Reason: one key gives one behaviour, and a second rule surprises the operator.

### 33.9 The memory of a run and the cost of a cell

Question: does `alerting.max_cells` bound the memory of a run well enough? Open, for a measure. 29.4 counts 16 bytes for each cell, and the frames and the label sets take their memory from `server.max_result_memory_bytes`. The real memory of a run can be higher by a factor that nobody measured. Recommended: measure realistic alerts on a test machine before the release, and write the factor in 29.4 and in W17. Keep the key, and keep 16 bytes as the unit of the budget.

### 33.10 The milestone, the CI job and the load criteria

Question: which milestone of section 18 gives the alert module, and when does the merge gate run the job `alerting`? Open. The time of the job `alerting` has no measure (32.18). The figures of AL-L01 to AL-L04 have a first measure (32.13, 2026-12-03). They hold at 1,000 alerts with `every` = `"1m"`, with up to 1,000 series each.

Recommended: a milestone MAL after M7, with the job `alerting` in the gate from its exit. Keep `MAX_ALERTS` at 1,000, and keep the four figures. Split the job when its first full run takes more than 3 minutes.

Question: which bound must the guidance of `alerting.max_series` give? Open. The reference keys of 29.4 give a load of 33,300 value rows each second for 1,000 alerts. On the host of 32.13, the lock session writes 23,300 rows each second at most, so the reference load skips due times.

Recommended: write in 29.4 that A x S / E is 16,000 rows each second or less. This is about 30 % under the measured limit. For 1,000 alerts, S is then at most 16 times E in seconds. Measure again on the host of a deployment.

### 33.11 The disabled spans of the strip

Question: how does the strip know the times when an alert is off? Settled by default: a span `disabled` goes from a version `disable` to the next version `enable` (30.14). The switch of the page sends the control route (22.18 rule 8). A save or a restore that changes `enabled` writes no such version, and `server.history = false` or a small `history_keep` removes old versions. The other choices refuse a change of `enabled` in a save and a restore, or add a column `enabled` to `hune_alert_versions`. Recommended: the column, which is exact for each version kind and adds no table.

### 33.12 An incident that closes inside the grouping window

Question: does a channel get a message for an incident that closes before its step 1 renders? Decided: no message (25.5 rule 8, 25.11 rule 3). With `keep_firing_for` = `null`, this case needs an `every` shorter than `alerting.group_window`. Rejected: a kept `opened` row that sends `FIRING`, then `RECOVERED`, so that each real breach reaches a channel. Reason: the member `fire_after` and the window exist to stop flaps, and the strip and the tab History keep the incident.

### 33.13 Kafka `offsets` and `lag` frames

Question: how can an alert read a Kafka frame of the type `offsets` or `lag`? Decided: it cannot in this version. These frames have 3 or 4 number columns (7.43), and the rule of one value column gives `bad_frame` (23.10). A Redis `info` query with two number fields has the same fault, but its author can list one field. A later version adds a member `columns` to these Kafka queries, for the panels and the alerts at one time (23.3). Rejected: a Kafka rule in the frame conversion, and a query member that names the value column, which is a second query format.

### 33.14 The bound of the series rows

Question: what happens when the series keys of one alert change at each run? Decided: above `MAX_SERIES_ROWS_FACTOR` times `alerting.max_series` rows of series and of members that left, a run is the fault `too_many_series` (25.2 rule 9). A disable and an enable clear the state. Rejected: a drop of the oldest `clearing` series, which is a coercion, and no bound. Reason: no rule of Hune cuts the data, and each table keeps a bound (26.9).

### 33.15 `RECOVERED` under a silence

Settled: `RECOVERED` is never silenced (D172). A `recovered` row goes to each pair with a `sent` row. The check of a silence at the render applies to the kinds `opened`, `raised` and `repeat` only (25.13, 26.13).

### 33.16 The time of the first attempt in a message text

Question: can a reader with `alert.read` and no `channel.notify` see the frozen text of a message? Settled by default: yes (27.11, 30.15). But its line `at:` holds the time of the first attempt, and 27.11 puts the times of the attempts in the result of a send. The other choice shows the text only with `channel.notify`. Recommended: keep the default, and let 27.11 name the times of the attempts after the first. Reason: the dispatcher sets the time of the first attempt, and the answer of the channel does not decide it.

### 33.17 The dry run of a read-only alert

Question: can an author run a dry run of an alert of a read-only store? Decided: no. A draft of a read-only store gives `403 read_only_store`, as the preview of 6.22 does (27.18 rule 2, 30.10). The author can run the same document as a new alert in a folder of an editable store. Rejected: a dry run with `alert.read` and `source.query`, which needs a new use action.

With `storage.read_only = true`, no folder accepts a write. The author then checks the alert on a Hune with `storage.read_only = false`, and runs `hune check-files` before the deploy (33.30).

### 33.18 The source message in a dry run

Question: does a dry run show the message of a source for a failed query? Settled by default: no. The answer gives the fixed reason text of 24.12 only (30.12). The other choice adds the first line of the source message of 6.7, as the preview of a panel shows it. Recommended: the default in this version, and the first line when authors ask for it. Reason: the subject has `source.query` and sees the same text in a panel, so the risk is small.

Decided for the route `POST /api/alerts/run-query` (30.12a), by the owner on 2026-12-07: yes. This route shows the first line of the message of the source in the member `source_message`. The rule of 24.12 stays for the dry run, the reasons, the run records and the messages: they never hold the text. The route needs `alert.write` and `source.query`, so its reader has the rights of a panel preview. Residual risk: a message of ClickHouse can quote a value that the query read, and a panel preview shows the same value (6.7). A message holds no password or token of Hune.

### 33.19 The message of a save

Question: does the builder ask for a message at a save? Decided: no. Save, each control, each move and each restore of the page write at once with the message `""` (30a.15). The page has no field for a message. A client of the API can still send a message (22.19, 30.5). Rejected: a strip under the actions row with the field "Message", "Cancel" and "Save", which adds one click to each save.

### 33.20 The channel check of the mockup

Question: do the channel pages check the access of a channel at its provider? Decided: no, in this version (28.10, 30a.22). The mockup has "Check access", "Find chats", the provider probes, the deliveries of the portal and a helper that writes a block of `hune.hcl`. These need routes that send the secret of a channel to its provider, and more threat rows. Rejected: a route `POST /api/channels/{name}/check` with a closed list of provider calls. Reason: the coverage works with the last real send, and `getUpdates` can stop the long poll of another program of the same bot.

### 33.21 The way from the dashboards to the alerts page

Question: how does a person reach the alerts page from the dashboards? Decided: a root row "Alerts" in the selector of the dashboards (9.6), when the session has `alerting.enabled` = `true` (30.18, 30a.3). The mockup has no such link. Rejected: an item of "More actions", and a link in the header of the list. Reason: each page has the selector in its header, so the way is the same on each page.

### 33.22 The value text of a message

Question: how does a message write a value with its unit? Decided: a Rust copy of the value text of `web/js/units.js` in `hune-core`, which reads FE-06 and FE-202 (28.11). The units `locale`, `dateTimeAsIso` and `dateTimeFromNow` follow 28.11 rule 5. Rejected: the raw number with the unit id, and a refusal of these three units at save. Still open: below 1e-20 a browser can give another last digit, and below 1e-307 the text of 9.15 holds `NaN` (28.11 rule 7). Recommended: correct 9.15 for tiny values in both copies, with more cases in FE-06 (T164).

### 33.23 The Silence button of a card

Question: how long is the silence that one click on a card or on a group card makes? Decided: the mandatory key `alerting.quick_silence`, from 1m to `alerting.max_silence`, with no default (29.4, C35). The silence has the note "Silenced from the card" (30a.17), and the mockup makes a silence of one hour with no key. Rejected: a fixed 1 hour in the code, and no one-click silence. Reason: a fixed length is a hidden default, and a key with no default shows the choice to the operator (T177).

### 33.24 The block `alerting` in each configuration file

Question: is the block `alerting` necessary in each `hune.hcl`? Decided: yes, with the key `alerting.enabled` (29.1 rule 2), as the block `telemetry` is. Each file of a deployment then needs `alerting { enabled = false }` at the update, and the change log names the block. Rejected: an optional block whose presence turns the alerts on, as the block `geomap` (13.12c). Reason: the rules of 13.2 let no default hide a request, and the start error names the block.

### 33.25 The order of the series in a list

Question: do all the lists of series of an alert use one order? Open. `status.series` of 30.4 comes by level, then by key. A message and the chart come by level, then by the distance of 24.9 (28.3, 30.14). Recommended: keep the two orders, because the card lists the keys for a reader and the message lists the worst series first. Align them if the owner wants one order for each list of series.

### 33.26 Rules that the writers chose

Settled by default. Where the requirement left a point open, this part gives a rule in the paragraph of the point, with its reason. The owner confirms or changes these rules as one set.

### 33.27 The run log of each alert

Question: how many runs does the run log keep for each alert? Decided: each run for `alerting.value_retention` (24.10, 26.9), because the lane of the runs covers the period of the chart (30a.8). The cost is one row for each run: 86,400 rows for each alert with `every` = 30s and 30 days. Rejected: 30 rows for each alert, because a lane of 30 runs leaves most of a period of 24 h empty.

### 33.28 A disable and an enable inside one poll, with no middle version

Question: how does the leader see a disable that the store removed before the next poll? Open, for a measure of need. With `server.history = false`, or with more than `history_keep` versions in one poll interval, the middle version is gone at the poll (22.19). The leader then applies the versions that stay (26.11 rule 15), so a disable and an enable close no incident and send no `recovered` row. Recommended: a version of the kind `disable` or `delete` also writes a mark in the state tables, in the same transaction. An example is a counter in `hune_alert_runs`, which the leader compares at each poll.

### 33.29 The state database of a volume and of a read-only store

Settled by default. These rules apply the decision of 33.4. The text applies them until the owner confirms or changes them.

1. One place for the state of each file (26.1a). The state goes into the database of `storage.postgres` when the file has this block. With a volume, it goes into the SQLite file, or into the database of `alerting.postgres` when the file has this block (C41, C44, C45). Rejected: a block `alerting.postgres` next to `storage.postgres`, which gives two databases with the same tables, one of them empty.
2. One schema (26.1a rule 4, 26.1b rule 9). The database of `alerting.postgres` has the tables of schema 6, and the tables of the documents stay empty. The SQLite file has the state tables only. Rejected: a schema of the state alone, with its own number, lock, lint and fingerprints.
3. The schema work of a PostgreSQL state database runs at the start of `serve`, in the leader loop (26.1a rule 7). D20 gives this rule for each PostgreSQL store. It never delays `/readyz`, so the dashboards serve while the state database is away. Rejected: a separate command or a Job, which D20 refuses for each store, and a schema work that delays `/readyz`. The SQLite file gets its schema at the open, before the server serves (26.1b rule 10).
4. A read-only alert has no Disable and no Enable in Hune. A change of `enabled` is a change of its file (22.11). A silence stops the messages for a time, and it is state, not a document (25.13). Rejected: a flag `enabled` in the state, which would be a second switch that can contradict the file, with no version and no author.
5. The dry run and the validate route stay refused for a read-only alert (33.17). Rejected: a dry run with `alert.read` and `source.query` only.
6. `alert.write` is not published with `storage.read_only = true` (27.2), because no route can use it.
7. The default SQLite file is in the volume, so `git clean` can remove it (26.1b rule 4). To keep the state, set `alerting.state_path` outside the volume.

### 33.30 A check of the alert files before a deploy

Question: how does an operator check an alert file before it reaches a read-only volume? Decided: the command `hune check-files --config <path>` (13.19a). It reads the volume of the file, or the seed directory of `storage.postgres.seed_path`, with the readers of the start. It runs the class S checks of each dashboard file and each alert file, and the layout rules of 5.10 and 22.10. It needs no PostgreSQL, no secret and no network, so it runs in CI on the files of a commit. A class S fault stops the start of `serve` (5.43), so the command finds each fault of a file that would stop both pods.

`check-config` does not change: it never opens a volume (13.18). Rejected: an option of `check-config` that opens the volume, because the command `check-config` then has two meanings. Also rejected: a check on an editable Hune, with the builder and the dry run. A CI job of the files cannot run it.

Decided in 0.10.1: `check-files` also runs the checks of the save that read the configuration (13.19a item 5). Thus it gives the same verdict as the save of the page. A dashboard gets the checks of 7.18. An alert gets K3 of 22.5, the check of the member `instant`, from the function that the save calls. The start of `serve` runs none of these checks, because a stored document is valid on each instance (4.3 item 5).

Still open: the other class C checks do not run in the command. These are K1, K2, `every` against `alerting.min_interval`, and the channels of `notify` (22.5). Such a fault opens the `error` incident at the first run. Recommended: run them too, with a note in 29.11 that its example files name sources and channels that the file does not declare. This is a later decision of the owner.

### 33.31 Plain HTTP to a channel on a private network

Question: can a channel reach a service of the same cluster in plain HTTP, as the PDP can (13.11)? Decided: yes, for the types `portal` and `webhook` only, with the scheme `http` in the URL (28.2 rules 11 and 12, 29.5). The URL tells the choice, and no other key does. W20 warns at each start for a host that is not a loopback address, and T193 gives the risk.

A file with no channel with TLS has no key `alerting.ca_file` (C40). Reason: a CA file that no link reads hides a mistake. C5 already refuses such a file for the PDP and for the OTLP collector. Rejected: an optional `alerting.ca_file` when no channel uses TLS, which is a second rule for one key.

Reason for the scheme: a portal in the cluster listens in plain HTTP on its service. A route through the HTTPS entry of the edge adds a hop, a certificate and a CA file for one call inside the cluster. `telegram` and `discord` reach public services on the internet, and `email` keeps its rule of 28.8.

Rejected: an `http` URL for each type. Also rejected: a Boolean key next to the URL, which can contradict its scheme. Also rejected: W20 at each start for each host, as W3 does. A loopback host has no network to protect.

### 33.32 A clock that goes back and the time CHECKs of step 4

Question: what does the leader write when the time `t` is before a stored time? Open, for a decision. 24.2 rule 8 accepts that a leader change moves `t` back by the difference of two clocks. But four time CHECKs of 26.3 refuse such a write with `23514` (24.2 rule 9). A run then opens a false `error` incident, and a removal, a check or a send waits until the clock passes the stored time.

Proposed, with no change of the DDL: the machine writes the later of `t` and the stored time in `clear_since`, `left_at`, `closed_at` and `last_attempt_at`. The CHECKs then stay true, and each transaction commits. This changes 24.2 rule 3 for these four columns. The other choice removes the four CHECKs from step 4, so a row can show a close before its open. A change of the DDL of step 4 needs a decision before the release.

### 33.33 Due times from a clock ahead

Question: what does a leader do with a stored due time that is far in the future? Decided: it does not trust it. A `next_run_at` later than `wall()` plus `every` becomes the next time of the grid (26.11 rule 9). A `due_at` later than `wall()` plus the longest wait of its row becomes `wall()` plus that wait (26.13 rule 10). `hune_alert_clock_skew_total` counts each move (26.20).

Rejected: trust the stored time. A pod whose clock was ahead by a time D then stops each alert for the time D after it left. The metrics of the ticks stay healthy (T172). Still open: `repeat_from` has no bound, so a step back of the clock delays a `REPEAT` by its size. A run after a step back can also write a time before a stored time (33.32).

### 33.34 The watchdog and a stuck runtime

Question: how does the watchdog of 26.10 rule 12 end the lock session when no worker of the async runtime is free? Decided: Hune opens the TCP socket of the lock session itself and keeps a second descriptor of it (26.10 rule 2). The thread of the watchdog shuts the socket down, so the server ends the session and frees the lock. The crate `socket2`, which the graph already holds, is a direct dependency of `hune-store` for this (17.9).

Rejected: a stop of the connection task only, because a worker of the runtime must drop the task to close the socket. Also rejected: the end of the process after a grace period, which is a new behaviour of the process. Reason: the shutdown acts at once from any thread, and the process goes on to serve the dashboards.

### 33.35 The destination of a bot

Question: where does a Discord or Telegram destination live: in the block of the file, or in the alert? Decided: in the alert (D189 to D192). The block names the bot and its token only. The author chooses the Discord server, category and channel, or the Telegram chat, in each alert, with a picker. The alert stores the id and a label (22.2), and the keys `channel_id` and `chat_id` stay as a lock of the operator (28.1). A save asks `alert.channel.write` for each destination that is new or changed (27.7).

Reason: a bot with one stored destination looks like a named channel, and the author cannot send an alert to another channel. The owner wants no name for a combination of a token, a server, a category and a channel. The alert is the place where the author decides who reads the messages.

Rejected: the choice stored for a whole block. This includes D185, the table of step 5 (which step 6 drops, D196), `PUT /api/channels/{name}/target`, the event `alert.channel.target_changed` and the card "Destination"). Also rejected: a destination in the block with an override in the alert, because two places set one fact. Also rejected: a copy of the guilds, channels and chats in the state database, which goes stale and holds names of other people.

Settled with no migration: Hune never moves a choice that a person stored in the releases 0.9.10 to 0.10.1 into the alerts. A text item that names a bot is refused at save and in the dry run (22.2 rule 8). Hune handles no old shape. A stored alert that breaks the rule follows 22.5 rules 4 and 5. Hune moves no data of an alert or of a block.

### 33.36 The message template

Question: can an author change the text of a message? Decided: yes, with option 2 of the mockup. There are two optional fields, Message and Line of each series. They use the variables `{{name}}` and no logic (D174, 28.3 rules 20 to 31). The types `telegram`, `discord` and `email` use the template. The types `portal` and `webhook` do not.

Rejected: no template, because the author cannot show a delay in seconds. A template for each channel type in the file, because it needs a restart and the author cannot set one text. A template with logic as in Grafana. It gives injection of markup, a harder check, a bound of the run time and a larger test surface.

Decided by the owner: Hune refuses a template that can be too long, at save and in the dry run. The check uses the worst case of each variable (28.3 rules 27 and 28). 

Hune keeps no fallback text and no event for it. At the send the text cannot exceed the limit. A broken bound fails the row with the class `text_too_long` (28.3 rule 31, D197). Hune never cuts or clamps. The red counter of the mockup is the sign of the refusal (30a.12b).

Settled by default: the worst case counts a Message with 0 listed series and a Line alone. It does not count `alerting.max_series_listed` lines at their bound. A series key of 512 bytes makes one line longer than 1,000 units, so 20 lines would refuse each template on Discord. The rule of fit (28.3 rule 14) keeps the cap of series, and lists fewer series when the room is short. The value text has the bound 400, which is a derived number (28.3 rule 27).

### 33.37 The folder on the fly

Question: can an author make a folder when the author edits an alert? Decided: yes. The field Folder is a text field with the folders of the store as suggestions. A name that matches no folder makes the folder when the alert is saved (D194, 22.17 rules 5 to 7). The page sends `POST /api/folders`, then the create of the alert, and the author needs `dashboard.write` and `alert.write`.

Settled by default: a derived id that equals the id of a folder of the store uses that folder. The page refuses a name that gives no id, and a name with an id of more than 40 characters. It shows the text that names the rule. A folder stays when the second request fails. The settled decision removes the row "Create folder" of the mockup. So the chip with the word "New" is the only sign before the save.

Open: the match is an equality, with no case, on the id and on the title. A name such as `tra` that is a part of a title makes a new folder. The page shows the chip "New" and the id before the save, so the author sees it.

### 33.38 Schema step 6 and the lint

Question: how does the outbox hold two destinations of one bot in one incident? Decided: the pair is the triple of the incident, the channel and the destination. Step 6 adds the column `dest` and replaces the keys of two tables (26.3b). It is not an expand-only step, because PostgreSQL cannot put a new column in a key without a drop of the key. A binary of schema 5 reads the dropped table, so step 6 raises the lowest reader number to 6.

Rejected: one destination for each bot in one alert, which keeps the key but gives an author one target for each bot. Also rejected: new tables for the pairs with a destination and a union at each read, which doubles the code of the dispatcher for ever.

Decided by the owner: step 6 drops the table of step 5, and its rows are lost. Hune moves no row into an alert (D196). Lint S4 gets one exception for step 6, which names this one drop (26.5 rule 3). 5.24 item 10 says that a step is non-lossy, and step 6 is the one decided exception.

Decided: K is 6. The step drops a table that a binary of schema 5 reads. A binary of schema 3, 4 or 5 refuses to start on a schema-6 store, as 26.17 rule 13 says. This is the safe choice of the coordinator, made while the owner was away. The owner can change it.

The refused start prints the message of rule 5 of 5.29: `storage.postgres: database schema number 6 is outside the window of this binary: its min_reader is 6 and this binary has schema number <M>; use a binary of schema number 6 or newer`. It writes `store.schema.refused` and exits with code 1. The operator stops each pod of schema 5 before the first pod of schema 6. All pods update in a stop and a start. An update of the pods one at a time is not supported on a PostgreSQL store with `alerting.enabled = true`.

Consequence: a rollback to a binary of schema 3 to 5 needs the restore of a backup (5.41), because no step goes down.

### 33.39 Other defaults of the specification writer

Each item is a choice that the owner can change. None of them changes the decisions A to I.

1. The member `to` is a numeric id (22.2 rule 9). The mockup accepts 1 to 33 bytes, which includes a public name such as `@name`. A public name can pass to another person, so Hune keeps the id only. The page gets the id from the picker or from the find.
2. A test of a bot page sends `Test from Hune`. A test of a fixed channel keeps the text of 28.10 rule 4. A test of the alert editor sends the real message with `[TEST]`.
3. The test right is `channel.notify` only (28.10 rule 13, T201). A person with it can test any target that the bot reaches. A test asks no `alert.channel.write`.
4. The Telegram list has one list in the order of the title (28.6 rule 16). The mockup draws sections by type. The list reads at most 100 updates and shows `partial` when it reads 100 (28.6 rule 12).
5. A pair with no destination whose block became a bot with no lock fails at the render with `unknown_channel` and 0 attempts (26.13 check 5). This can happen only after a change of the file.
6. The row of a bot in the list of Settings shows a status from the last send. It makes no request to Discord or Telegram, so it shows no count of servers (30a.18). The page of a bot reads the targets at the open and shows the count.
7. The page shows a destination as gone when the picker list or the newest failed send says so (30a.12c). A reader with no `alert.channel.write` sees the second sign only.
8. The fake `fake-channels` and the browser fixture have new bots (32.7, 32.16). The tests read the lists from them.

