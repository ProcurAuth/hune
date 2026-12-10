# Changelog

This file follows the layout of [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and uses ASD-STE100 Simplified Technical English. The versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Before 1.0, a minor version can change a key, a route or the format of a document.

Each version has a section `## <version> - <YYYY-MM-DD>`. The newest version is first. The release scripts read the section of the version as the notes of the release. The section `## Unreleased` holds the changes of the next version.

## 0.11.1 - 2026-12-10

This release changes the C library of the release binary and fixes one slow case of the JSON editor. It adds no feature.

### Changed

- The release binary is a static glibc binary. It uses the targets `x86_64-unknown-linux-gnu` and `aarch64-unknown-linux-gnu` with a static link (static-pie, no dynamic loader). Before, it used musl. The binary still runs in an image `FROM scratch`. The names of the archives do not change. The command `hune version` prints the gnu target.
- The licence file of the archive has a notice for the GNU C Library (LGPL-2.1-or-later). The notice says where to get the source and how to link the binary again with a changed library.
- The release build links with the GNU linker. Two builds of the same source give the same file, byte for byte.
- The test gate runs the checks of a measured time in the job `timing`, and the Rust tests in eight groups at the same time. The jobs of the gate take their Docker networks from the address pool `10.213.0.0/16`, which the variable `HUNE_CI_NET_POOL` can change.

### Fixed

- The JSON parser of the editor read the rest of the text for each string with no dollar sign. A text with many short strings took a time that grew with the square of its size. The time is now linear.
- The test of the image `FROM scratch` gives the dashboards folder to the user of the container with the mode 0750. Hune refuses a root that other users can write.

## 0.11.0 - 2026-12-09

This release changes how an alert chooses the place where it sends a message. A configuration block names only the bot token. The alert chooses the server, the category and the channel of Discord, or the chat of Telegram. It changes the schema of the PostgreSQL store to number 6. Read "Upgrade" before an update.

### Added

- A step of an alert can name a destination: `{"channel": "<bot>", "to": "<id>", "label": "<text>"}`. The alert document has the format 2 only when a step holds such an item. Other alerts keep the format 1.
- The Settings page has the section "Bots" and the section "Channels". A bot has a page. The page shows the state of the bot and the alerts that use it. It has a test. The test sends the text `Test from Hune` to a destination that the user picks.
- The picker of a destination shows the servers, the categories and the channels of a Discord bot. It keeps the order of the Discord API. For a Telegram bot, it shows the chats in the order of their title. A user can find a Telegram chat by `@name` or by id. The route `GET /api/channels/{name}/targets/find` does this.
- The alert editor has the section "Message" with the fields Message (500 characters at most) and Line of each series (200 at most). A Message replaces the fixed header of the text.
- A template has these variables: `{{title}}`, `{{uid}}`, `{{level}}`, `{{word}}`, `{{step}}`, `{{since}}`, `{{at}}`, `{{link}}`, `{{count}}`, `{{max}}` and `{{max_key}}`. The Line of each series has `{{key}}`, `{{value}}`, `{{raw}}`, `{{unit}}`, `{{level}}` and `{{label.<name>}}`. Hune refuses an unknown variable. Hune also refuses a template whose longest text is above the limit of a channel of the alert: 2,000 units for Discord and 4,096 for Telegram.
- The editor tests a destination with the real text of the alert. The text starts with `[TEST] ` when the alert has a Message. The route `POST /api/channels/{name}/test` takes `{}`, `{"to": ...}` or `{"to": ..., "alert": ...}`. It needs `channel.notify` only.
- The Folder field of the alert editor is a text with the folders as suggestions. A name that matches no folder makes the folder when the alert is saved. This needs `dashboard.write`.
- The channel list gives `role`, `writable` and `used_by` for each channel. The sends and the incidents show the destination of each message.
- The events `alert.channel.discovery_done` and `alert.channel.discovery_failed`, the classes `destination_gone` and `text_too_long`, and the error `chat_not_found`.
- The keys `channel_id` of Discord and `chat_id` of Telegram are optional. A key that is set locks the channel to its target.

### Changed

- The destination of a message is in the alert and in the row of the outbox. The row keeps its destination until it ends.
- A text item of a step can name a fixed channel only. Hune refuses a text item that names a bot with `not_permitted`. Hune does not move an old choice into an alert.
- The right `alert.channel.write` is needed to save an alert with a new or a changed destination.
- A folder id has no accent: `é` gives `e`.
- The page budget of the front is 1,528 KB.

### Removed

- The route `PUT /api/channels/{name}/target`, the Destination card of the page of a channel, the event `alert.channel.target_changed` and the table `hune_alert_channel_targets`.

### Upgrade

- The PostgreSQL store goes to schema 6. The step 6 drops the table `hune_alert_channel_targets`. The choices of Discord channels that a person made with 0.9.10 to 0.10.1 are lost. After the update, set the destination of each alert again.
- A binary of schema 3, 4 or 5 refuses to start on a store of schema 6. Stop every pod of 0.10.x, then start the pods of 0.11.0. An update of one pod at a time is not supported with `alerting.enabled = true`. A rollback needs a restore.
- A volume has no schema. A volume with an alert of the format 2 does not open with 0.10.x.

## 0.10.1 - 2026-12-08

This release makes the alert builder easier to use and gives the tables of a dashboard a resizable column. It adds the route `POST /api/alerts/run-query`. It makes `hune check-files` give the same verdict as the save of a page.

### Added

- The button "Run query" is in the SQL area of each query of the alert builder. It runs the query on its source and shows the rows, a chart and the limits of the source. It runs no condition, writes no run record and sends no message.
- The route `POST /api/alerts/run-query` runs the one query of a draft. It gives the columns, the first 1,000 rows, `row_count`, `truncated` and the time of the run. It needs `alert.write` and `source.query`. It writes no state.
- When the source refuses the query, the answer of this route gives the first line of the message of the source in `source_message`. The dry run and the alerts do not give it.
- A user can drag the right edge of a table header to set the width of a column. The handle has the cursor `col-resize`, and it takes the focus. The keys Left and Right change the width by 10 px, and with Shift by 50 px. A double click fits the column to its content, and Escape cancels a drag. A width is between 50 px and 4,000 px.
- In edit mode, the new width goes to the draft as the override of the column. In a view, the width stays in the memory of the page. The format and the API do not change.

### Changed

- The SQL area of the alert builder grows with its text. It has 8 lines at least and 60 % of the window height at most. A drag grip at its bottom-right corner sets the height by hand.
- The SQL area has a header above the text. The header has a Format button with an icon and a status chip. The chip shows the result of Format and fades after 3 s. The line of keys under the area is gone, and its text stays as the description of the area.
- A query of the alert builder with the format `table` shows a hint. The hint says that a table query gives numbers and that Threshold reads it directly.
- The message of the error `wrong_type` names the ref, what the ref is and the type that it gives. The code and the pointer do not change.
- The create route of an alert refuses the uid `run-query`. A file of a volume with this uid stays readable.
- The page budget of the front is 1,528 KB.

### Fixed

- `hune check-files` accepts `instant` on a query of a source that is not a Prometheus source, but the save of a page refuses it. Now `hune check-files` gives the same verdict.

## 0.10.0 - 2026-12-07

This release changes the storage model and the format of the configuration file. An instance has one store: a volume or PostgreSQL. Both stores keep dashboards and alerts, and both can be editable. A configuration file of 0.9.x does not start. Read "Rewrite a 0.9 file" in `docs/CONFIGURATION.md`.

### Added

- Alerts are editable on a volume. An alert is a file `<uid>.alert.json`. The versions are in `.history-alert`, as the versions of a dashboard are in `.history`.
- The state of the alerts on a volume is a SQLite file. The default path is `<volume>/.hune/state.sqlite3`. The key `alerting.state_path` gives another path. A read-only volume needs this key, or `alerting.postgres`.
- SQLite 3.54.1 is in the binary. The source of the binding is in `vendor/`. It has fixed compile options and no loadable extension.
- The key `storage.postgres.seed_path` names a directory of files. At start, Hune creates in PostgreSQL the folders, dashboards and alerts that do not exist. A document that exists is never changed. The subject is `seed`, and the event is `store.seed.done`.
- A second `serve` on the same volume or on the same state file stops at start. A read-only volume has a lock on its root directory.
- The optional block `owner` of `storage.postgres` and `alerting.postgres`: without it, the application role is the owner. The keys `host` and `port` of the block take the values of the store.
- The key `server_name` is optional for each source and store. Its value is the host.
- The metric `hune_alert_state_backend` and the event `alerting.leader.stuck`.

### Changed

- The block `storage` has one block, `storage.volume` or `storage.postgres`. The block `volume` has no label. The key `primary`, the key `title` and the second volume are removed.
- The key `storage.read_only` is mandatory. With `true`, the keys `server.history`, `history_keep`, `server.query_inspect` and `seed_path` are not permitted.
- A read-only store refuses the write of a dashboard and of an alert with `403 read_only_store`. The silences and the state of the alerts still work.
- `alert.write` is published when `storage.read_only` is `false`, for a volume and for PostgreSQL.
- The blocks `tls` are flat keys of their parent block: `ca_file` and `server_name`. The key `sslmode` and the key `tls` of the email channel are now `tls_mode`.
- The three keys `plain_http` are removed. The scheme `http` of the URL is the choice.
- The session and the answers of the API have no member `store` and no member `stores`. The session has `read_only` and `backend`.
- `copy-store` takes one configuration file for each store. A command that writes to a store refuses `read_only = true`.
- The rules C and W are renumbered, from C1 to C49 and from W1 to W21. The rules of several stores are removed. The new rule C49 needs `server_name` for a host with an IP address.
- The text of the action `dashboard.history` has no mention of a primary store.
- The list shows the folders of the store at the root. There is no wrapper folder and no store title. The page shows no mark for a read-only instance: an action that the instance cannot do is not drawn.
- The page of an alert shows the file path of a read-only alert next to the Versions menu. The texts about the alert state name the alert state database, not PostgreSQL.
- The text of a refused write is "This instance is read-only. It cannot be changed."

### Fixed

- `import-grafana` wrote nothing when a dashboard went from A to B, back to A and to B again. The transition now holds the version number.

### Security

- `serde_json` is at 1.0.157, which fixes RUSTSEC-2026-0649.
- The SQLite file has the mode 0600 and a lock file. Hune opens it as a plain path, never as a URI.
- A stuck scheduler on SQLite stops the process. A supervisor restarts it.
- The threats T196 to T199 cover four risks. Two risks are a second process on the state file and the content of the state file. Two risks are the trust in a seed and the stop of a stuck scheduler.

## 0.9.10 - 2026-12-06

This release lets a channel of the type `discord` send with a bot. The configuration file holds the token. The alert page lets a person choose the Discord channel.

### Added

- A block `channel` of the type `discord` has a second form: `base_url`, `bot_token_env` or `bot_token_file`, and the optional `channel_id`. The form with `webhook_url` stays. A block has one of the two forms. The new rule C105 refuses both forms and a partial bot form.
- The bot form sends a message with `POST <base_url>/channels/<channel_id>/messages` and the header `Authorization: Bot <token>`. The body is the same as the body of the webhook form.
- If the block has no `channel_id`, the page of the channel shows a selector. The selector lists the servers and the channels where the bot can view the channel and send a message. Hune reads the permissions of the bot, of its roles and of the channel overwrites.
- The alert state database keeps the channel that a person chose. The new table is `hune_alert_channel_targets`. The schema of the state database is now 5. A binary of schema 4 stays in the window.
- A new action `alert.channel.write` controls the choice of the channel. It is a separate right from `alert.write`.
- New routes: `GET /api/channels/{name}/targets` and `PUT /api/channels/{name}/target`. The member `destination` of `GET /api/channels` shows the source of the channel: `config`, `state` or `none`.
- New error codes: `no_destination`, `target_fixed` and `bad_target`.
- The alert log has two new events: `alert.channel.target_changed` and `alert.channel.discovery_failed`.

### Changed

- The key `channel_id` in the configuration file fixes the channel. The selector is then locked and the page shows the id.
- A send with no channel chosen fails at once with the class `no_destination`. Hune sends no request. The test of the channel answers 409 `no_destination`.
- The page of a Discord channel has a state line and a Destination panel. The button "Send a test" is off while a choice is not saved.
- The budget of the alert page is 627 KB.

### Security

- The token is a secret. It accepts only `_env` and `_file`. No answer, log or effective configuration shows it.
- Discord names are untrusted text. The page and the API sanitize them.
- The discovery has bounds: 100 servers, 1,000 channels, 2 MiB for an answer, and 30 seconds in all. A rate limit of Discord gives 503 with `Retry-After`.
- Threats T194 and T195 describe the notification path and the credentials.

## 0.9.9 - 2026-12-06

This release makes the PostgreSQL database when it does not exist. It also changes the layout of the alert page and of the alert builder. No key is added.

### Added

- A superuser owner role makes the database of `storage.postgres` or of `alerting.postgres` when it does not exist. The role opens the database `postgres` and sends `CREATE DATABASE` with the encoding `UTF8`. Hune writes the event `store.schema.database_created`.
- No key controls this action. An owner role that is not a superuser gets a refusal that names `storage.postgres.owner.user` before any change.

### Changed

- The title row of an alert is one line on a laptop screen. It shows the name, the state, the silence button, the read-only mark and the channels.
- The builder of a read-only alert shows the fields and the JSON. It has no read-only mark, no Dry run and no Save.
- The JSON switch is at the right end of the toolbar, before Dry run. The version stays at the left.
- The JSON mode hides the options pane. The JSON area has the full width and the full height of its text, and the whole page scrolls.
- The key of the chart shows the levels and the states in a column at the left of the plot. The series are in a row under the state bar, above the run lane. The marks of the runs are under the lane.
- A failed run is red in the run lane and in its mark.

### Security

- Hune makes a database only for a superuser owner role. It never makes a role.

## 0.9.8 - 2026-12-06

This release lets one PostgreSQL role be the owner role and the application role. No key is added.

### Changed

- The owner role of `storage.postgres` and of `alerting.postgres` can be the same role as the application role. The checks C37 and C102 are gone: a file with the same user for both loads. The role can be a superuser.
- With one role, the schema work makes no check of membership between the two roles. It keeps the rights of the role as the owner of each table. The exact list of rights for the application role does not apply. It still revokes each right of each other grantee. A role that is a member of the shared role is refused (5.25, 5.28).
- `serve` accepts a role that owns the Hune tables only when the owner role of the block is that role. With two roles, the refusal stays (5.29, step 6).

### Security

- One role for both is a known risk. A flaw in a query of Hune, or the password of the role, then lets a person change the schema, as the owner role can. Use two roles where it is possible.

## 0.9.7 - 2026-12-06

This release accepts a superuser role for the PostgreSQL store, for the state database of the alerts and for a PostgreSQL source. No key changes.

### Changed

- The owner role and the application role of the PostgreSQL store can be a superuser. A superuser has every right, so no check of a power applies to it. The two roles stay two roles. A role that is not a superuser keeps each check, also when it is a member of a superuser role. The refusal of `serve` for a role that owns a Hune table stays (5.25, 5.29).
- A PostgreSQL source can use a superuser role. The probe passes R1 and skips R2 to R9. It gives the new advice A5 one time for each change, and the state stays `up` (8a.12, 8a.13).

### Security

- A superuser role is a known risk. A flaw in a query of Hune, or the password of the role, then gives each right on the PostgreSQL server. Use a role with the four rights of 5.25, or with `SELECT` grants only, where it is possible.

## 0.9.6 - 2026-12-05

This release adds the action `dashboard.view_query`. It gives the right to see the SQL text of a dashboard. Older policies need an update to give this right to readers.

### Added

- The action `dashboard.view_query` on a service, a folder or a dashboard. The action document of Hune now holds it, always, after `dashboard.export`. A subject with this right gets the SQL text in `GET /api/dashboards/{uid}`, with no right to write. It also gives the expanded SQL of Inspect, with `source.query`. The mode `open` gives it to each subject.

### Changed

- The SQL text of `GET /api/dashboards/{uid}` needs `dashboard.write` or `dashboard.view_query`. Before, it needed `dashboard.write`. A dashboard of a read-only store has no question for `dashboard.write`, so only `dashboard.view_query` decides. A subject with `dashboard.write` needs no grant of the new action.
- Inspect needs `source.query`, and `dashboard.write` or `dashboard.view_query`. The same rule holds for the second text of a query with a lookup.

## 0.9.5 - 2026-12-05

This release makes the read of a dashboard smaller. No key, route or document changes.

### Changed

- The member `document` of `GET /api/dashboards/{uid}` has no layout now: no indentation and no white space outside a string. The page parses the JSON, so it reads the same document. The answer is about 56% smaller on the worked example (6.14).

## 0.9.4 - 2026-12-05

This release closes a leak of SQL text to readers. It also makes the answers of the panel queries smaller. No key changes.

### Security

- The read of a dashboard (`GET /api/dashboards/{uid}`) gave the SQL text of each saved query to a subject that has `dashboard.read` only, also with `server.query_inspect = false`. The spec says that the right to see the SQL is the right to write. The answer now holds the document with no member `sql` when `access.write` is `false`. The member `etag` and the panels stay the same, so the page shows the dashboard as before. The export and the history have their own rights, and they still give the SQL (6.14, 11.21, case B608).

### Added

- The delta codec of the columns (7.16g). A request of a panel query can send the header `X-Hune-Codec: delta`. The server then writes a column of the kind `time`, `number` or `number_text` as its first value and the changes from it. It does this only when the result is smaller. The arithmetic is exact on decimal digits, and the server checks that the decoder gives each value back. The page sends the header and decodes the columns at once.

## 0.9.3 - 2026-12-04

This release fixes the merged chart of a group. No key, route or document changes.

### Fixed

- The merged chart of a group showed many dots on a range of 24 hours, and the lines had breaks. The server keeps the worst value of each bucket. So two neighbour values can be almost 2 buckets apart when all runs are present. The join distance had a floor of 1.5 buckets. It has a floor of 2 buckets now (30a.6).

## 0.9.2 - 2026-12-04

This release adds the button "Alerts" to the home page. It also changes the filter row and the group cards of the alerts page. No key, route or document changes.

### Added

- The home page has the button "Alerts" at the left of "New", while the alert module is on. It is a link to `alerts`. It has a slot with a dot and the count of the open incidents. The button has one width for each count (30a.3).

### Changed

- The chip "Open incidents" is at the right end of the filter row, in place of the total. It has one width for each count. The count of the alerts shows at its left only while a filter is on (30a.4 and 30a.5).
- The slot of the chip and of the button shows a green dot and `0` with no open incident. While PostgreSQL does not answer, it shows `-` with a dashed badge and a grey dot.
- A group has one cell at the left of its title. It gives the highest word of its alerts and their count, as `2 Crit` or `4 OK`. The order is `Crit`, `Fire`, `Err`, `Warn`, `Info`, `Off`, `Unk` and `OK`. The tooltip gives the whole count (30a.6).
- The group card has no badge "Read-only files" and no count for a silence. The lock on each alert card stays.
- The merged chart of a group draws straight segments from value to value. Two values of one alert are joined up to 2.5 intervals apart. At a gap, the ends of a segment and the isolated values are dots (30a.6).

### Fixed

- The merged chart of a group showed dots, or nothing, when the alerts ran less often than the width of a bucket. Version 0.9.1 hid the dots, so the chart looked empty.

## 0.9.1 - 2026-12-03

This release changes the look of the alert cards and of the state badge. No key, route or document changes.

### Changed

- The state badge has a short word: `Crit`, `Warn`, `Info`, `OK`, `Err`, `Off` and `Unk`. All the badges have one width, and the dot is at the left. The full words are in the tooltip and in the accessible name. The badge is the same on each screen that shows a state (30a.7 rule 2).
- An alert in the state `Firing` or `Error` shows its level in the badge: `Crit` in red, `Warn` in orange and `Info` in green. `OK` is blue and `Err` is red. The separate level word is gone.
- The card has one line of four cells: `highest`, `interval`, `last` and `next`. Each cell starts at the same place on each card. The conditions of the alert are in the tooltip of the first cell (30a.7 rules 7 and 8).
- The card has no state line and no escalation line. The tooltip of the badge ends with them. The workspace still shows both (30a.7 rules 4 and 5).
- The badge is at the left of the title. Silence and Disable have one width. The button reads Unsilence, pressed, for a silence of the alert or of its group. The card has no bell for a silence (30a.7 rule 12).
- The channel marks are at the right end of the line, in a slot of one width (30a.7 rule 6).
- The merged chart of a group is lines only. It marks no value (30a.6).

## 0.9.0 - 2026-12-03

This release makes the card of an alert shorter. Silence and Disable are always on the card, dimmed when the reader cannot use them.

### Changed

- The card of an alert is shorter. It has no words "<k> of <n> series in breach" and no "+<n> series" under the chart. The facts line names no file. The runs line reads `10 s ago · next in 50 s`, and its tooltip gives `every` (30a.7).
- Silence and Disable or Enable are always on the card of an alert. A button that the reader cannot use is dimmed and does nothing, and its tooltip gives the reason. The last icon of the head is always there: a pencil that opens the workspace, or a lock with the reason (30a.7 rule 13).
- All the cards have the same shape. The title row, the two buttons, the icon, the facts line and the runs line are at the same place on each card. Each of the two lines is one line, and the tooltip gives the full text (30a.7 rule 14).

## 0.8.0 - 2026-12-03

This release adds the login of a ClickHouse source with the user only. It also puts the toggle of the open incidents in the filter row and fixes the marks and the strip of the alert charts.

### Added

- A ClickHouse source can use the login with the user only: `auth = "user_only"`. The request has `X-ClickHouse-User` and no secret. The account has no password and the networks of the ClickHouse user are the only guard. The key `user` is necessary, and the keys of a password and of a certificate are not permitted (C46). Hune gives the warning W37 for a host that is not a loopback address (8.2, 8.3, 8.12, 13.12).

### Changed

- The toggle of the band of open incidents is now a chip in the filter row of the alerts page (30a.4). The chip shows the count of open incidents. Its dot has the colour of the highest level. The band has no title line.

### Fixed

- A chart of the alerts pages no longer draws the marks of a young series as one thick line. The value `auto` of `show_points` marks the values of a line only when the next value is 12 px or more from each value (4.28). This holds for the chart of one alert and for the merged chart of a group.
- The strip of states under an alert chart shows the colours of "No run yet" and "Disabled" (30a.8). The strip was green before the first run, and the segment "Disabled" had no hatch.

## 0.7.0 - 2026-12-03

This release adds the alert module: alerts as JSON documents, a leader that runs them, incidents, silences and five kinds of channel. It also removes the key `server.base_path`, changes the connection of a MongoDB source and adds the client certificate of a ClickHouse source. This update needs a change of each configuration file and of the proxy: read the entries marked `BREAKING:`.

### Removed (breaking)

- `BREAKING:` The key `server.base_path` and the check C96. Hune serves each route from the root `/`, and the proxy removes the path prefix (6.1, 12.6a). One Hune can thus have two or more prefixes at the same time, for example `/hune/` and `/grafana/`. A file with the key stops the start with `server.base_path: unknown attribute`.
- To update, remove the key from the file. Add `/` at the end of the URL of `proxy_pass` in each nginx `location` of Hune, so that nginx removes the prefix. Change the proxy and the binary in the same step. The old binary needs the prefix in the path, and the new binary needs the path without it. Stop the old instances before the new instances start. In the mode `authzen`, the edge reads the action document at `/.well-known/procurauth/actions` of Hune, with no prefix.

### Changed (breaking)

- `BREAKING:` The option `--link-prefix` of `import-grafana` takes the old prefix only, for example `/grafana/` (15.2). The importer rewrites each link `/grafana/d/<uid>` to `./d/<uid>`. The nginx maps of `--nginx-map` hold no prefix, and they have a line only for a uid that the importer changed (15.17). The report has `report_version` 2: `link_prefix` is a text, and `redirects` holds relative paths (15.11).

### Changed

- The `<base href>` of the shell comes from the path of the request: `./` at the root and `../` for each more level (6.25). The page thus stays under the prefix of its address. The answer of a create has the header `Location: dashboards/<uid>` or `alerts/<uid>`, relative to the request (6.4).
- `BREAKING:` A block `mongodb "<id>"` connects with one MongoDB connection string in the key `uri`, with the forms `uri`, `uri_env` and `uri_file` (8b.4, 13.12b). The keys `topology`, `host`, `port`, `hosts`, `replica_set`, `user`, `password`, `auth_database` and `tls_mode`, and the block `tls`, are removed. Each of them now stops the start as an unknown key. Before the update, write the hosts, the login and the TLS options in one URI. Then give the URI with `uri_file`.
- A URI with a password or an option of a credential comes only from `uri_env` or `uri_file`. `print-config`, the start log and each error show the URI with these parts hidden (13.13, 13.20).
- The driver reads the URI at start. Hune refuses the options that it sets itself, for example `appName`, `readPreference` and `retryReads`, and the scheme `mongodb+srv` (8b.4).
- A MongoDB source accepts the login MONGODB-X509 with a client certificate in `tlsCertificateKeyFile`, and SCRAM-SHA-1 and PLAIN. The start checks the files of `tlsCAFile` and `tlsCertificateKeyFile` (13.13).
- The option `tlsInsecure=true` of a URI gives the new warning W16 at each start (13.15). The check C49 refuses a URI timeout that differs from `connect_timeout` (13.14).
- A treemap tile shows its colour value after its size, for example `1.2 GiB · 85.0%`, when the colour field is not the size field.
- The header of an open treemap group is a filled strip. The strip and the edge of the first level are stronger, so three levels read at once.
- "Add query" of a service graph adds the nodes query. A service graph has two queries at most.

### Added

- `BREAKING:` Each block `clickhouse "<id>"` needs the key `auth` (13.12). It has no default. Before the update, add `auth = "password"` to each block. A block without it stops the start with the error `clickhouse "<id>".auth: missing attribute`.
- A ClickHouse source can authenticate with a client certificate and no password: `auth = "client_certificate"`, with the keys `client_cert_file` and `client_key` (8.6, 8.12). Hune sends the certificate in the TLS handshake. Each request has `X-ClickHouse-User` and `X-ClickHouse-SSL-Certificate-Auth: on`, and no password. The private key is a secret: `client_key_file` or `client_key_env` only.
- `check-config` checks the file of `client_cert_file`, the form and the type of the key, and that the key matches the certificate (13.13, C46 to C48). A client certificate that ClickHouse refuses gives `502 source_misconfigured`, also when the refusal comes after the TLS 1.3 handshake (8.5). Operations tells what the ClickHouse user and the server need.
- The specification now says that Hune finds the name of a server only in the extension subjectAltName of its certificate, never in the CN (8.6). This was already the behaviour. A server certificate with the name in the CN only fails the check.

- `BREAKING:` Each configuration file needs the block `alerting` (29.1). A file without it stops the start with `alerting: missing block`. Before the update, add `alerting { enabled = false }` to the file, and give the new pods their own configuration object (14.18, 26.17).
- The configuration has the keys of the block `alerting`, of its block `alerting.postgres` and of the blocks `channel "<name>"` (29.4, 29.4a, 29.5). `check-config` and `print-config` check and print them, with the contradictions C90 to C95 and C97 to C104 and the warnings W30 to W36 (29.8, 29.9). A channel of the type `portal` or `webhook` can use plain HTTP on a private network with the key `plain_http` (28.2 rule 11). A file with `storage.read_only = true` can run alerts, and a volume as the primary store cannot. A file names one Hune database: the block `alerting.postgres` names the state database of a file with no block `storage.postgres` (26.1a). The reference `docs/configuration-reference.md` has their tables.
- The key `url` of a `webhook` channel has the forms `url`, `url_env` and `url_file` (28.2 rule 6, 29.6). `print-config` and the start log hide a value from `url_env` or `url_file`.
- Schema step 4 adds the twelve tables of the alert module to the PostgreSQL store (26.3). The step only adds: the schema number is 4, and `min_reader` stays 3. Thus a pod of 0.6.x continues to work during the progressive update (26.17). Make a backup before the update (5.41 item 4).
- The store keeps the alerts as a second kind of document: `hune_alerts` and `hune_alert_versions` in PostgreSQL, and the read-only files `<folder>/<uid>.alert.json` of a volume (22.10 to 22.14). `export`, `import` and `copy-store` carry the alerts and their versions, and print the counts `alerts` and `alert_versions` (22.20). `hune restore --alert <uid>` restores a deleted alert.
- The log line `store.loaded` has the count `alerts`, and a changed alert file of a volume gives the line `alert.changed` (5.43, 22.10).
- The page `alerts` shows the alerts (30a.2 to 30a.8, 30a.16 to 30a.19). It has the open incidents, the filters and a card for each group and each alert. The chart of an alert has its levels, the state strip and the lane of the runs. The page also has the tab History, the silences and Settings > Channels. The selector of the dashboards has the row "Alerts" when the configuration has `alerting.enabled = true` (9.6). The dashboard page loads no module of the alert pages.
- With `alerting.enabled = true`, `serve` runs the alerts. One pod holds a session lock of PostgreSQL and leads (26.10). The leader runs each alert on its grid, writes each run in one transaction, and deletes old state rows (26.9, 26.11, 26.12). The pods of a deployment take turns: a pod that loses PostgreSQL pauses, and another pod leads after the loss of the leader (26.14, 26.15).
- The leader does not trust a stored due time far in the future. A `next_run_at` later than now plus `every` becomes the next time of the grid (26.11 rule 9). A `due_at` later than the longest wait of its row moves to that wait (26.13 rule 10). Thus a pod with a clock ahead cannot stop the alerts after it leaves. The counter `hune_alert_clock_skew_total` counts each move (26.20).
- The watchdog of the leader ends a stuck lock session with a shutdown of its TCP socket from a plain thread. Thus a runtime with no free worker cannot keep the lock (26.10 rule 12). Hune opens the socket of the lock session itself, with the settings of 5.23. The crate `hune-store` names `socket2` 0.6.5 as a direct dependency. The graph already holds this version, so `deps.lock.txt` does not change (17.9).
- The leader sends the messages of the incidents through the channels of the file (26.13). The types are `portal`, `webhook`, `telegram`, `discord` and `email` (28.4 to 28.8). Each message has the fixed text of 28.3, and each attempt sends the same text. A failed send gets 6 attempts at most, with fixed waits (28.9). The type `email` uses an SMTP client of Hune with TLS from `rustls`, and the build has no SMTP crate (28.8).
- With the block `alerting.postgres`, the leader loop makes the schema of the state database. The wait of this work never delays `/readyz` (26.1a, 26.16). The events `store.schema.*` have the field `block`.
- The body of `/readyz` has the member `alerting`: `off`, `leader`, `follower` or `paused`. It never changes the status (26.16). When the module is on, `/metrics` has the metrics `hune_alert_*` (26.20).
- The command `hune check-files --config <path>` checks the files of each volume with the checks of the start, before a deploy (13.19a). It writes each fault of each file on one line, and the exit code is 1 when it finds a fault. It reads no secret and no CA file, writes nothing and uses no network.
- With `alerting.enabled = true`, the API has the routes of the alerts (30.3). They list, create, read, save, delete, move and control the alerts, and read and restore their versions. Other routes check a draft (`validate`) and run a draft one time (`dry-run`). They also read the stored values, the run log, the incidents, the silences and the channels, and send the test message of a channel. With `alerting.enabled = false`, each of these paths answers `404 alerting_disabled` before the token check (30.20). The page `/alerts` has its own preload list (30a.2).
- In the mode `authzen`, the action document has the types `alert` and `channel` and the actions `alert.read`, `alert.write`, `alert.control` and `channel.notify` (27.5). `alert.write` is in it only with a PostgreSQL primary store (27.2). A save needs `source.query` on each source and `channel.notify` on each channel of the alert, and refuses an answer for `source.query` with a ceiling (27.7). The options route has the types `alert` and `channel` (27.15). `GET /api/session` has the member `alerting` (30.18).
- A link of a document can start with `./`. Such a link is relative to the root of Hune, so it works under each path prefix (4.23, rule 5). A text panel accepts the same links (9.19b).
- A service graph can have a second query: the nodes query (4.33k, 9.19m). Its frame has one row for each node, with the fields `id`, `title`, `group`, `rank`, `rank_title` and the colour field. `id` and `title` are the names of the nodes frame of the Node Graph of Grafana.
  - A node shows its title under its circle, in place of its id.
  - A node with no edge shows, and a node has its own value. Thus an idle backend is grey, and a down source can be red.
  - The nodes of one group are in one box across the picture, for example the pods of one Kubernetes node.
  - The field `rank` puts each node in a column, and the field `rank_title` gives the title of the column.
  - An edge that names a node with no row is an error of the panel. A field with another name is an error too.
- The optional member `width_field` of a service graph gives the width of an edge from a value: 1.25 to 3.5 px, as in the service map of ClickHouse Dash.
- The optional member `fit_width` of a service graph scales the picture to the width of the panel, down to 75 % of its natural size.
- The legend of a treemap shows the steps of the thresholds of its colour field, for example `< 70%`, `70%+` and `90%+`.
- The leader starts an alert that waits for a slot when a run ends, and not at the next tick only (26.11 rule 3). The load test of 32.13 has 1,000 alerts, and 100 of them fire. It shows a lag of 0.95 s at the 95th percentile and no skipped due time. The load test is `tests/load/alerting.sh`, and it runs by hand.

### Fixed

- A write of a folder (create, rename or delete) removed the folders of each read-only store from the catalog until their next poll. The list of folders, the list of dashboards and the alerts page then did not show them for up to one poll interval. The catalog now keeps them.
- The page of a channel moved sideways on a narrow screen, because a hidden text of the table Used by was outside its box. The text now stays in the box (30a.20).
- A Redis source could show `up` after a stopped server. A probe that started before the failed query passed late and replaced `down`. A probe that started before a failed query and ends `up` now drops its result (8f.13).
- On the alerts pages, the keyboard focus went to the top of the page after Delete, Cancel, Disable or Enable. The focus now stays on the control. The question of Delete is a named group (30a.20).

## 0.6.2 - 2026-12-02

This release fixes the findings of an audit of the interface of 0.6.1: accessibility, small screens, print, forced colours and the style sheets. The treemap also takes the look of the size map of ClickHouse Dash. The update needs no change of the configuration file and no change of a document.

### Changed

- The treemap panel has the look and the behaviour of the size map of ClickHouse Dash (9.19l). Each cell is a tint of its colour with the text colour on it and an edge of the same hue. A group that opens is a pale frame with a header that gives its name and its size.
- In the treemap, the nodes under 1 % of the total go to one hatched cell "Others" in each group. This cell gives the exact sum and the count of its members. A legend under the map names the "Others" of the first level. A panel of 5,000 tiles thus shows a few labelled cells, not thousands of thin tiles.
- The label of a treemap cell gives the name on two lines at most, the size and the count of the tiles of a group. The label takes a smaller form in a small cell, and the name turns in a tall narrow cell. A cell with no label has a mark on its left edge.
- The layout of the treemap is the layout of ClickHouse Dash. The value `squarify` makes cells near a square, the gap is 2 px and the header of a group is 26 px. A group that is too small to open is one cell. The options of the panel and the document format do not change.
- The card of a treemap cell follows the pointer in the window. It gives the path, the size, the share of the total and the count of a group. The cell under the pointer and the cell of the cursor get a stronger tint and a ring of 2 px. The key `Space` also opens the menu of the links of a tile.
- The note of the rows that have no size is under the map, at the right of the legend.
- These details of the page look different after the fixes of the audit:
  - The time of a clock with the automatic size is about 7 % smaller. It stays on one line in its box.
  - A value inside the end of a horizontal bar is black or white: the colour with the better contrast on the bar.
  - In a table legend under the plot, a long name ends with an ellipsis, so the value columns stay in view. A long tag of a card and a cut label of a variable also end with an ellipsis.
  - From 481 to 768 px, a placed variable keeps the height of its rows. It does not stretch to the height of the panel beside it.
  - The tooltip of the range button starts with the range. The sort control and the tag filter of the list page have a tooltip when they show their icon only. The buttons of a table cell have a tooltip.
  - In the dark theme, the text of a destructive button is white too: 4.8:1 in place of 3.9:1. The icon of the error badge of a panel is white.
- These details of the editor look different:
  - More fields show the red edge of an invalid field when they have a fault. They are a threshold step, the fields of "Position", the rename of a section and the title of a dialog. They are also a range of a value mapping or of a filter, a rename of "Organize fields" and a kind of operand.
  - The buttons of a query chip are 24 px high, so the chip is 2 px higher. At 600 px or less, the hint and the error of a section rename are under the field.
  - The status line of the query has no key hint. The JSON view says "Back to dashboard", and "Copy" of the conflict screen has the glyph `copy`. "Query options" has no native tooltip.

### Fixed

- The colour of a treemap tile was the only sign of the value of the colour field when this field was not the size field. The card now gives this value (9.26).
- The text of a treemap label had the black or the white of the best contrast on a full fill. The text now has the text colour on a tint, with 4.5:1 or more on each colour at rest in both themes.
- With forced colours, the treemap kept its canvas colours and showed no edge between the tiles. The cells now keep their edges.
- A tooltip was part of the accessible name of its button, so a screen reader read the name twice. The tooltip is now out of the name.
- `Escape` did not hide a tooltip, and a tap on a touch screen left a tooltip on the page. `Escape` now hides it, and only a pointer that can hover shows it on hover.
- `Tab` in an open menu moved the focus to the top of the page. It now moves the focus to the control after the button of the menu.
- The menu button of a panel did not show on a touch screen, because its rule lost the cascade. It now shows at all times there.
- In a forced colour mode, a control that is checked, on, pressed, chosen or selected looked like the state off. It now has a mark in the colour `Highlight`. The swatches of the legends and the bars of a bar gauge keep their colours.
- The time of a clock wrapped into two lines at each width, because the page measured it with a canvas. A hidden span of the clock now measures it with the font of the line.
- The name of a plot kept the text `${variable}` of its title. It now has the title after the replacement of the variables, and a change of a variable renames it.
- On a phone, the value columns of a table legend were out of view with no scroll.
- The list page: the names of the sort control and of the tag filter now hold their visible text. A right-to-left title now shows its start. The headings have no gap in their levels, and a long tag no longer scrolls the page sideways.
- The empty place of the header was an empty landmark. The pages of a refused dashboard, a lost session and a server that does not answer had no heading and no page title.
- A panel that waits for data and the refresh button while it runs now have `aria-busy`. The count of a collapsed section has a space before it in its name.
- The tab row of the settings view collapsed on the tab "JSON". It now keeps its height, with no vertical scroll.
- The focus fell to the top of the page after a move, a copy or a delete of a panel. It also fell after the delete of a section and the removal of a threshold step. It now goes to the next control.
- About 14 error lines of the editor were not linked to their control. Each one now has `aria-describedby` and `aria-invalid`.
- The tabs of the panel editor, the settings and the save drawer now control tab panels. The eye of a query keeps its name, and `aria-pressed` gives its state. "Query options" names its note. The groups of the options have headings.
- The conflict screen names the hint of each choice. The title of "New dashboard" and of "New folder" has `aria-required`. The import dialog opens with the focus on the file.
- A long title with no space ran out of a dialog and of the save drawer. It now wraps.
- In print, the skip link, the card menus and the folder menus showed, and the tags of the list had pale text. They now print as the light theme.
- On a touch screen, a tap on a treemap tile showed no card. The card now shows and stays until the next tap.
- The style sheets name the scale tokens where a literal had the same value, and the dead classes and tokens are removed. The page looks the same.

## 0.6.1 - 2026-12-01

### Changed

- The list of a variable that takes several values has no row "Selected (n)" any more. The option "All" of a variable with `include_all` stays the first row of the list. It is the only way to select every value at once. A `multi` variable without `include_all` has no row that selects every value.

## 0.6.0 - 2026-12-01

This release adds three data sources and a lookup across two sources. The new sources are Prometheus, MySQL and MariaDB, and Redis, KeyDB and Valkey. The update from 0.5.x needs no change of the configuration file. A server of version 0.5.x refuses a document that has a member `lookup` or a member `instant`, with `unknown_member`. Use these members only after the last pod of 0.5.x stops.

### Added

- A data source of the kind `prometheus` (section 8d). It runs PromQL on Prometheus 3 and on the servers that copy its HTTP API, such as VictoriaMetrics, Grafana Mimir and Thanos. The CI tests Prometheus 3.16.0 and VictoriaMetrics 1.157.0.
- The block `prometheus "<id>"` (13.12p) with the keys `label`, `url`, `tls.ca_file`, `tls.server_name`, `auth`, `user`, `password`, `token`, `header_name`, `header_value`, `scrape_interval` and `flags_check`. The limits are `connect_timeout`, `max_execution_time`, `max_result_rows`, `max_result_bytes`, `max_series`, `max_query_size`, `max_concurrent`, `queue_wait` and `max_concurrent_per_subject`. The contradictions C60 to C66 and the warnings W12 to W14 apply to the block.
- The optional member `instant` of a query (4.15). With `true`, a Prometheus query is an instant query. The member needs no new format version.
- A value of a variable enters PromQL only as the value of a label matcher, inside its quote marks. The property PP checks each final text (7.53, 7.55).
- The macros `$__interval`, `$__interval_ms`, `$__rate_interval`, `$__rate_interval_ms`, `$__range`, `$__range_s` and `$__range_ms` for PromQL (7.54).
- The variable queries `label_names()`, `label_values(<label>)` and `label_values(<selector>, <label>)` (7.56).
- Annotations from a Prometheus range query, with the regions of Grafana (7.58).
- The probe of a Prometheus source reads the start flags of the server. It refuses a server with a write route or an admin route on (8d.11).
- The PromQL colours and the PromQL tree in the editor, and the check box "Instant" (10.3).
- The member `prometheus_error_type` of `query_error` and of the log line `query.run`, and the span `prometheus.query`.
- The CI job `promsource` with the cases PQ01 to PQ16, the fuzz targets `promql_lex` and `prom_answer_decode`, and the browser cases B510 to B515.
- A data source of the kind `mysql` for MySQL and MariaDB (section 8e). One kind serves both products. Hune supports MySQL 8.4 LTS and newer releases, and MariaDB 11.4 and newer releases. The tests run on MySQL 8.4 and 26.10 and on MariaDB 11.4 and 12.3.
- The block `mysql "<id>"` (13.12e) with the keys `label`, `host`, `port`, `database`, `user`, `password_env` or `password_file`, `auth_plugin`, `tls_mode` and `tls.ca_file`. The limits are `connect_timeout`, `max_execution_time`, `max_result_rows`, `max_result_bytes`, `max_query_size`, `max_concurrent`, `queue_wait` and `max_concurrent_per_subject`. The contradictions C70 to C74 and the warning W15 apply to the block.
- The SQL dialect `mysql` (7.60 to 7.66). It has the lexer of the two products, the escapes of a free value and the macros of Grafana 12.4.2. It also has the property P, the statement check and the checks at save. The lexer refuses the executable comments, the hints and each form that the two products read in different ways.
- The MySQL client is code of Hune on the MySQL client protocol, with no MySQL crate. The login has `caching_sha2_password` and `mysql_native_password`, and the full login of `caching_sha2_password` needs TLS. The SQL of a query goes in one prepared statement, in a read-only transaction, in a session with the fixed values of 8e.5.
- The MySQL client sends six commands only. It never sends `CLIENT_LOCAL_FILES` or `CLIENT_MULTI_STATEMENTS`, and it closes the connection when a server asks for a file.
- The probe of a MySQL source checks the product, the version and the session values (M0). It also checks the grants of the account (M1) and its roles (M2). An account that can write, read `mysql.user` or use a role gives the state `misconfigured`. The advice A1 and A2 tell about the time limit of the server and `local_infile`.
- At a cap, at the deadline and when the client leaves, Hune sends `KILL QUERY` to the MySQL server of the query. Each source has one kill connection. After a kill that the server does not confirm, the query keeps its permits until the server limit ends.
- The member `mysql_code` of `query_error` and of the log lines `query.run` and `source.misconfigured`, and the span `mysql.query` with `db.system.name` `mysql` or `mariadb`.
- The editor reads a MySQL query with the dialect `mysql`: the tokens, the tree, the folds and the format. An annotation can come from a MySQL source.
- The CI job `mysqlsource` with the cases MY01 to MY25, on `docker run` with no compose project and no Docker network. The fuzz targets `lexer_my` and `mysql_wire_decode`, and the dialect `mysql` in the fuzz target `expand`.
- A data source of the kind `redis` for Redis, KeyDB and Valkey (section 8f). One kind serves the three products. The tests run on Redis 8.12.0, Valkey 9.2.1 and KeyDB 6.3.4.
- The block `redis "<id>"` (13.12r) with the keys `label`, `host`, `port`, `tls_mode`, `tls.ca_file`, `user`, `password_env` or `password_file`, `account_check`, `keys` and `redact`. The limits are `connect_timeout`, `max_execution_time`, `max_result_rows`, `max_result_bytes`, `max_value_bytes`, `max_scan_steps`, `scan_count`, `max_concurrent`, `queue_wait` and `max_concurrent_per_subject`. The contradictions C80 to C84 and the warnings W18 and W19 apply to the block.
- A JSON query language for Redis with ten query types (7.80 to 7.89): `info`, `dbsize`, `slowlog`, `get`, `scan`, `count`, `hash`, `list`, `set` and `zset`. A query reads only the keys of the patterns of `keys`. Hune never reads the value of a key that a pattern of `redact` names.
- The Redis client is code of Hune on RESP2, with no Redis crate and no new crate. It sends 14 read commands only, and the code holds no other command name.
- The probe of a Redis source checks the server (R0) and the rules of the ACL user (R1, A1). An account that can do more than read gives the state `misconfigured`.
- The member `redis_code` of `query_error` and of the log line `query.run`, and the span `redis.query`. An annotation can come from the query `slowlog` of a Redis source.
- The CI job `redissource` with the cases RD01 to RD18, the fuzz targets `redis_query_parse` and `redis_resp_decode`, and the browser cases B550 and B551.
- A lookup in a panel query: the optional member `lookup` (`source`, `sql`, `key`, `match`, `fields`) of `data.query` or of an item of `extra_queries` (4.25b). The member joins format 3 with no new version.
- The server runs the query and takes the distinct keys of its column `key`. Then it runs the lookup on its own source with the keys in the placeholder `$__keys`. It joins the rows in the order of the query and answers one frame (7.90 to 7.99). The request holds no key, so a viewer cannot choose the keys.
- `$__keys` gives string literals or numbers (`${__keys:csv}`) on ClickHouse and PostgreSQL, and a typed array (`json`, `json_number`, `json_oid`) on MongoDB. The keys are free text, so the properties P, PG and PM apply.
- The query of a lookup can have the kind `clickhouse`, `postgres`, `mongodb` or `kafka`. The lookup can have the kind `clickhouse`, `postgres` or `mongodb`. The kinds `prometheus`, `mysql` and `redis` are refused on both sides until their sections give a rule of `$__keys` (D169).
- The key rule compares exact texts in Rust. A key is a text, an integer text or an integer below 2^53. A duplicate match, a match that is not a key and a bad key give `422 lookup_invalid`.
- The frame of a query with a lookup has the member `lookup` (`query_id`, `keys`, `rows`, `stats`). An error of such a query has the member `part` (`query` or `lookup`). The log line `query.run` has the field `lookup`.
- The key `server.lookup_max_keys` (1 to 10,000, default 1,000). More distinct keys give `422 query_limit`, and the lookup does not run.
- The panel editor has "Add lookup" and the row "Lookup". It has a second SQL area with the dialect of the lookup source. "Run" shows "Lookup: matched k of n keys.". The button "Add lookup" shows only for a query of the kind `clickhouse`, `postgres`, `mongodb` or `kafka`.
- The tests LJ01 to LJ49, FE-160 and FE-161, and the fuzz target `lookup_join`. The browser cases B570 to B572 run on a real ClickHouse and a real MongoDB.

### Changed

- The configuration accepts 1 to 64 source blocks of the seven kinds `clickhouse`, `postgres`, `mongodb`, `kafka`, `prometheus`, `mysql` and `redis` (C14). A label is unique across the kinds (C15).
- The crate `ring` becomes a direct dependency of `hune-source`, for the SHA-1 of the MySQL login. It was already in the build as the provider of `rustls`, so the build gets no new crate.
- A lookup takes one memory reservation for the frame of the query and for its own result, in the order of 8.8. The server refuses an answer above the lower `max_result_bytes` of the two sources before it builds it.
- The save, the restore and the preview ask `source.query` on the source of a lookup too. No PDP action is new. Inspect shows the text of a lookup only with `source.query` on both sources.
- The importer maps no Grafana target to a `prometheus`, `mysql` or `redis` block, and it never makes a lookup. A source id of `--source-map` that names such a block gives the exit code 2.
- Step 5 of the stop (14.13) also waits for the kills of a MySQL source, within its 1 s.
- The page budget of 9.30 is 1,481 KB (1,516,544 bytes), for a measure of 1,511,902 bytes. The static closure of the dashboard page is 820,985 bytes, and a test keeps it under 806 KiB.
- Docs: the script `scripts/make-og-png.mjs` makes the social preview picture `docs/assets/og.png` from `docs/assets/og.svg` with Chrome and Pillow. `scripts/check-docs.py` checks that the picture comes from the `og.svg` of the tree.

## 0.5.0 - 2026-11-29

This release adds a data source for Apache Kafka and Redpanda and six panel types. The update from 0.4.x needs no change of the configuration file. A server of version 0.4.x refuses a document that uses one of the new panel types. Use the new types only after the last pod of 0.4.x stops.

### Added

- A data source of the kind `kafka` for Apache Kafka and Redpanda (section 8c). One kind serves both, because both speak the Kafka wire protocol. The tests run on Apache Kafka 4.4.0 in the mode KRaft and on Redpanda 26.3.1.
- The block `kafka "<id>"` with the keys of 13.12d: `label`, `brokers`, `tls_mode`, `tls.ca_file`, `sasl_mechanism`, `user`, `password_env` or `password_file`, `client_id`, `topics`, `groups` and `isolation`. The limits are `connect_timeout`, `max_execution_time`, `max_result_rows`, `max_result_bytes`, `max_scan_offsets`, `max_fetch_bytes`, `max_batch_bytes`, `max_partitions`, `max_concurrent`, `queue_wait` and `max_concurrent_per_subject`.
- The contradictions C39 to C45 and the warnings W10 and W11 of the block `kafka`.
- A JSON query language for the kind (7.38 to 7.47). The query `messages` reads the records of one topic in a range of offsets. Its filter reads the key, a header, the value or a JSON field. The query `offsets` gives the start, the end and the count of each partition. The query `lag` gives the committed offset, the end offset and the lag of consumer groups.
- The source only reads. It sends nine read requests at fixed versions, and the code holds no other request. It never produces a record, commits an offset or joins a group, and a Metadata request never creates a topic.
- The probe checks the versions of the broker and the closed list of brokers. It also checks the authorized operations of the account on the listed topics, the listed groups and the cluster (K0 to K4). An account that can write gives the state `misconfigured`. A cluster with no authorizer gives the same state.
- The limits of a Kafka query: the rows and the bytes of the result, and the offsets of the scan before the first fetch. Also the bytes of the fetch, the size of one batch, the partitions and the deadline. A query above a limit gives `422 query_limit`.
- The decompressors of gzip, snappy, lz4 and zstd, behind the cargo feature `kafka-codecs`. The release build has the feature. A build without it refuses a compressed batch with `422 query_error`.
- The editor shows a Kafka query as JSON, with the JSON tree and the JSON format, and the picker shows the kind Kafka. An annotation can come from a Kafka source.
- The member `kafka_code` of `query_error`, the field `kafka_code` of the log lines `query.run` and `source.misconfigured`, and the span `kafka.query`.
- The CI job `kafkasource` with the cases KF01 to KF20 on both brokers. The fuzz targets `kafka_query_parse` and `kafka_wire_decode`, and the browser cases B414 and B415.
- The panel type `status` (4.33h, 9.19j). One card shows a set of series. The card takes the colour of the worst item and lists the items in trouble.
- The property `worse_when` (4.18). It sets the bad end of the threshold steps of a field. It is valid in a `status` panel only.
- The panel type `clock` (4.33i, 9.19k). It shows the time, a countdown or a count-up in a time zone, with a closed set of 21 pattern tokens. A clock has no query.
- The panel type `treemap` (4.33j, 9.19l). It shows the rows of a table as nested tiles, with five tilings, a group field and a path separator.
- The panel type `service_graph` (4.33k, 9.19m). It shows one frame of edges as a directed graph, with a layered layout, arrowheads and one tab stop.
- The panel type `calendar_heatmap` (4.33l, 9.19n). It shows one cell for each day in the zone of the dashboard, with the colour scale of the heatmap.
- The panel type `xyzchart` (4.33m, 9.19o). It shows a 3-D scatter on a canvas, with a perspective view. Buttons and keys turn and zoom the view.
- The importer maps the Grafana panels `vonage-status-panel`, `grafana-clock-panel`, `marcusolsson-treemap-panel`, `novatec-sdg-panel`, `tim012432-calendarheatmap-panel` and `grafana-xyzchart-panel` to these types (15.6).
  - A member that a plugin ignores is `dropped` and is never mapped.
  - A panel with another shape in Hune is `changed` and needs an acceptance.
- The frame state `data-limit` shows the message of a cap of the new types. The caps are:
  - `status`: 200 items;
  - `treemap`: 5,000 rows, 10,000 nodes and 8 levels;
  - `service_graph`: 200 nodes and 1,000 edges;
  - `calendar_heatmap`: 500,000 rows and 3,660 days;
  - `xyzchart`: 20,000 points.
- The preview family `box` (status, treemap, service graph, 3-D chart) and the family of the calendar heatmap (9.11).
- "View data" shows a second table when the panel gives one, for example the table "Days" of the calendar heatmap (9.11).

### Changed

- The configuration accepts 1 to 64 source blocks of the four kinds `clickhouse`, `postgres`, `mongodb` and `kafka` (C14). A label is unique across the four kinds (C15).
- The feature `kafka-codecs` adds six crates to the release build: `miniz_oxide` 0.9.1, `adler2` 2.0.1, `snap` 1.1.2, `lz4_flex` 0.14.2, `twox-hash` 2.1.5 and `ruzstd` 0.9.1. Each one is pure Rust with a permissive licence.
- The six types are new values of `type` in format 3, with no new format version (4.42). A server of version 0.4.x refuses a document with such a panel and does not serve it. Use the new types only after the last pod of 0.4.x stops.
- The code and the style sheet of each new type load on first use. A dashboard without these types loads none of their files.
- The page budget of 9.30 is 1,478 KB. The static part of the dashboard page is 817,819 bytes, and a test keeps it under 803 KiB.
- The importer refuses a control character in a field name or in a link with one `unsupported` item and the fallback of its row. The rule also covers the field names of `geomap` and `barchart`.

### Fixed

- "Retry" draws a panel again after its module or its style sheet failed to load.

## 0.4.0 - 2026-11-27

Schema step 2 -> 3. This release changes the PostgreSQL schema one way. Make a backup before the update (14.22). Version 0.3.x refuses schema 3 at its start, so the first update from 0.3.x stops the old pods first (14.19). To return to 0.3.x, restore the backup into a new database.

### Changed (breaking)

- A process with a PostgreSQL store makes or upgrades its schema at start, in the same binary. `serve` does this work before it opens the pool, while `/readyz` answers 503. `import`, `copy-store` (target) and `import-grafana --write` do it one time before they write. No command, Job or initContainer does it.
- The schema work uses one direct session of the owner role, one transaction and the advisory lock `8532464671393841153`. It creates the full schema in an empty database, applies the absent steps to an older schema, or changes nothing. It never repairs a schema.
- The block `storage.postgres.owner` is necessary in each file that has `storage.postgres`. It holds `host`, `port`, `user` (or `user_env`, `user_file`), `password_env` or `password_file`, and `statement_timeout`. The owner connection goes direct to the primary, never through a pooler. The database name and the TLS settings are those of `storage.postgres`.
- The key `storage.postgres.schema_lock_timeout` is necessary. It is the longest wait for the schema lock and for each lock of the schema work. Give `60s`, with a startupProbe budget of 180 seconds.
- The contradictions C37 and C38. The owner role differs from the role of the pool. `owner.statement_timeout` is more than `schema_lock_timeout`.
- The warning for `sslmode = "disable"` also covers an `owner.host` that is not a loopback address.
- The platform makes the database and the two roles. The owner role owns the database, and the schema `public` belongs to the owner role or to `pg_database_owner`. Hune never makes a role or a database.
- The start refuses an owner role or an application role with one of these powers, directly or through a membership:
  - SUPERUSER, BYPASSRLS, REPLICATION, CREATEROLE or CREATEDB;
  - a membership in a predefined role other than `pg_database_owner`;
  - a right on a server parameter;
  - EXECUTE on a `pg_catalog` function that is not open to PUBLIC.
- The start also refuses two roles that are members of each other, and a role that is a member of the application role.
- At each start, Hune sets the exact rights. The application role has CONNECT on the database and USAGE on the schema `public`. It has SELECT on `hune_schema`, and SELECT, INSERT, UPDATE and DELETE on the three other tables. Each other role, PUBLIC included, loses its rights on the database, on the schema `public` and on the Hune objects. A monitoring role that is not a superuser cannot connect to this database after the start.
- The start refuses a database with one of these faults. The message gives the key, the value and the reason.
  - objects that are not of Hune, a large object included;
  - a partial schema, or a Hune table that differs from its schema;
  - a trigger, a rule or a policy on a Hune table;
  - a standby, or a read-only session.
- The table `hune_schema` records the schema number N and the column `min_reader` K. A binary of schema number M works with the database when K <= M <= N.
- An instance that serves reads N and K at each poll of the catalog. It stops with exit code 1 when the schema leaves its window, or when the table `hune_schema` is not there. A lock wait or a timeout never stops it.
- With `sslmode = "verify-full"`, the owner session requires channel binding, and the pool uses it when the server offers it. The owner role needs `scram-sha-256` in `pg_hba.conf`. The server certificate needs RSA (PKCS#1 v1.5) or ECDSA with SHA-256 or SHA-384. An Ed25519 or RSA-PSS certificate stops the start.
- The server reads the document formats 1, 2 and 3. It upgrades a document of format 1 or 2 in memory when it reads it. The stored bytes and the etag stay until a save, and a save writes format 3. A history version of format 1 or 2 is readable and restorable. `download=true` gives the stored bytes.

### Added

- The log events `store.schema.plan`, `store.schema.created`, `store.schema.migrated`, `store.schema.current`, `store.schema.waiting` and `store.schema.refused`.
- `print-config` shows the owner block with the source of each value and the password hidden. It also shows the derived line `storage.postgres.schema_version`.

### Removed

- The commands `hune migrate-store` and `hune migrate-documents`, and the file `migrate.hcl`.
- `deploy/kubernetes/20-migrate-job.yaml`, the compose services `migrate` and `grant`, and the `psql` step of the grants and of `ALTER DEFAULT PRIVILEGES`.
- The log event `store.migrated`.

### Fixed

- `hune import` and `hune copy-store` into PostgreSQL stopped on a dashboard with no folder (SQLSTATE 23514). They now copy it.

### Security

- The pod of `serve` holds the secret of the owner role for its life. The pool role still cannot change the schema. T33 states this accepted risk.

## 0.3.4 - 2026-11-27

### Added

- The time picker has a list of time zones next to "Apply time range". It offers the browser time, UTC, the fixed offsets `UTC-12:00` to `UTC+14:00` and each zone name of the browser. The fields show the same instants in the chosen zone. "Apply time range" sets the zone of the page and of the address (`timezone=<zone>`).
- A click on a table cell whose text is cut shows the whole text over the cell, as Grafana does on hover. A second click, the key `Escape` or a scroll closes it.

### Changed

- A chart panel has no padding above its plot. The plot is 8 px nearer to the title, and the chart is 8 px taller. The types are `timeseries`, `barchart`, `xychart`, `timeline`, `heatmap` and `histogram`.
- A read-only store shows no lock. The list, the header of a dashboard and the title of a store have none. A card has no three dots and a dashboard has no switch "Edit", and this is the sign. The title of a store and its row in the selector have a folder icon.
- The shell gives its style sheets as one file, `css/page.css`, that the build makes from the sheets of `web/css/`. A page sends 24 fewer requests.
- The shell preloads the modules of `main.js` and the icon sprite. The shell of `/` also preloads the modules of the list page, and the shell of `/d/{uid}` preloads the modules of the dashboard page. The headers do not change.
- The font Inter comes in two files. The first file has every character that the page usually shows, and the shell preloads it. The browser loads the second file only for a rare character, such as a character of the private use area.
- A dashboard page loads the module of a preview family only for the types of its panels. It also no longer loads the module of the list page.
- A panel loads its module when it comes near the view. It no longer waits for the answer of its query.
- The panel editor loads its style sheet, its module and the list of sources at the same time.
- The stat, bar gauge and horizontal bar chart panels read the sizes of all their items in one layout. A chart draws one time at its creation when its first height is correct. The text layer of a chart reads its sizes before it writes.
- The previews of the panels that wait read all their sizes in one animation frame, and then they draw.
- On a test dashboard of 60 panels in Chrome, the page has 87 % fewer layouts and is ready 38 % to 51 % sooner. A cold page of the list sends 23 requests in place of 46.

### Fixed

- Each exit from the panel editor kept the preview panel, its chart, its observers and its listeners in memory. The panel editor now removes them.
- The open popover "Query options" kept its listeners on the window and the document after the panel editor ended. The panel editor now closes it.

## 0.3.3 - 2026-11-27

### Fixed

- The dashboard page showed the button "More actions" when its menu had no item. This happened in a file with `storage.read_only = true`, `server.history = false` and `server.export = false`, above 900 px. The button now shows only when the menu has an item. It follows the width of the window: at 900 px or less the time actions are in the menu, so the button shows.

## 0.3.2 - 2026-11-26

### Fixed

- A file with `storage.read_only = true` in the mode `authzen` answered `500 internal_error` on `GET /api/folders`. The list asked the action `dashboard.write` for the root, which the action document does not hold in this case. When no store is the primary store, the root is read-only. So is a folder or a uid that is not in the catalog. Hune asks no question for them. `GET /api/sources` gives an empty list in this case and asks no question.

### Changed

- The title bar of a panel is 32 px high, not 40 px. The panel gives these 8 px to its body, so a chart and a table are 8 px taller. The title keeps its size.

## 0.3.1 - 2026-11-26

### Added

- The key `storage.read_only`. With `read_only = true`, no store is the primary store: each store is read-only, and the file needs no `primary = true`. Use it for an installation whose stores are read-only volumes. The value `false` stops the start.
- With `storage.read_only = true`, Hune does not publish the PDP actions `dashboard.write` and `source.query`. The session has `editing = false` and the flag `access.create` is `false`. Each write route answers `403 read_only_store` with no question to the PDP.
- The contradictions C35 and C36: with `storage.read_only = true`, `server.history` is `false` and `server.query_inspect` is not `true`.

### Changed (breaking)

- `storage.*.history_keep` is necessary only for the primary store when `server.history` is `true`. With `server.history = false`, the key is not permitted, and the store keeps the newest version only. Remove the key from a file that has `server.history = false`.
- The error text of C10 adds the choice `storage.read_only = true`.

## 0.3.0 - 2026-11-26

### Changed (breaking)

- A file needs exactly one store with `primary = true`. A file with no primary store, and a file with two, stop the start. The mode with no primary store is removed. Add `primary = true` to one store of each file. This breaks the file of an installation that ran with a read-only volume only: it needs a second, empty primary volume.
- The two keys `server.history` and `server.export` are mandatory. They are Booleans with no default. A file without them stops the start. The value `false` removes the right for each user, also in the mode `open`.
- The PDP gets two new actions, `dashboard.history` and `dashboard.export`. Hune publishes each one only when its key is `true`. A policy that grants neither action removes the history and the export for each subject. Add the two actions to the policy before the update.
- The error `editing_disabled` and the contradiction C21 are removed. The session keeps the member `editing`, always `true`. Its removal is planned.
- The PostgreSQL schema goes to version 2. Run `hune migrate-store` before `serve`. The step is one way: a binary of schema version 1 refuses a database of schema version 2.
- A file `<name>.json` at the root of a volume, with a name that fits the uid rule, was ignored. It is now a dashboard. A file that is not a valid dashboard, for example `package.json`, stops the start.
- The importer of Grafana puts the dashboards of the root of Grafana in no folder. The id `general` is no more reserved for the root. The report shows `null` for their folder.

### Added

- Each dashboard has `access: { write, history, export }`. The page hides "History", "Export" and "Download" when the flag is `false`. A dashboard of a read-only store has no history: the history routes give `404 history_unavailable`.
- The errors `403 history_disabled`, `403 export_disabled` and `404 history_unavailable`.
- The hook `data-timeline` of a `state_timeline` and of a `status_history` lists the ticks and the boxes of the labels of the time axis.
- A dashboard can have no folder. The API writes `null` for its folder. The create body and the move body take `"folder": null`. `GET /api/dashboards?folder=` with an empty value selects these dashboards, and `GET /api/folders` has the new member `root`.
- A volume reads a file `<uid>.json` at the root of its path as a dashboard without a folder. In PostgreSQL, the column `folder_id` can be null after migration 2.
- The access tree names the place of these dashboards the node `folder:_root`. A grant on a real folder does not cover them. The options route lists `_root`, "Root (no folder)", as the first folder.
- The list page shows the dashboards with no folder in a root group first, with no title. The root dashboards of a read-only store are the first group under its title. The header selector lists them first, each on its own.
- The dialogs New dashboard, Import and Move have the entry "Root (no folder)" first, when the user can write at the root. The page sends `null` for the folder. A conflict after a move to the root says so.
- The control of a `query` variable shows its state. While the options load, it shows a spinner and `Loading…`, and it is disabled. It keeps its width, so the bar and the grid do not move when the options come.
- A variable below a variable waits for its parent. The control says `waiting for <label>`, and the page sends no request of options for it until the parent is ready.
- A failed options request has a short sentence by type of error, for example "The query used too much memory." for the ClickHouse error 241. The popup of the control has a button "Retry" and the full text of the error, folded. The error lies over the page, so the bar does not move.
- A variable keeps its selection when its options fail. The panels run with it. A person can type a value in a failed open variable.
- The page keeps the answers of the options requests for 60 s (relative range) or 5 minutes (absolute range). A refresh sends no request of options when the answer is valid. A "Retry" ignores the cache.
- The control of a `multi` variable shows chips. A click on a chip opens the selector, and the cross removes the value. "All" is one chip. The chip "+<n>" shows the chips that do not fit. `Backspace` in the field of an open variable removes the last value.
- The browser cases B290 to B296.
- The browser cases B380 to B384 and the unit tests `charts_spec.test.mjs`. They test the chart panels against 4.26 and 9.19.
- The modules `var_errors.js`, `options_cache.js` and `var_chips.js`, and the style `var-select.css`.


### Changed

- A refresh or a change of the range asks again only for the variables whose key changed. A `query` variable below a `time_change` variable asks again when the values of its parents changed, and not at each change of the range.
- The page cancels the options requests that are in flight when the person leaves the dashboard. It also cancels them when a newer request of the same variable starts.
- The page budget of the front is 1274 KB (9.30). The previews of all families use the room.

- The preview of a panel that loads for the first time uses the JSON document of the dashboard only. It never reads the text of a query, and it has no heuristic. Where the document gives no fact, the preview draws the least form that the document proves, drawn empty. A text that the document fixes shows as a bar of its measured width. The preview uses neutral tones and never a colour of the document.
- One light crosses the preview in 2 s. It moves with a transform only. With reduced motion, the preview is still.
- The preview is now in the folder `web/js/preview/`: a registry (`index.js`), shared helpers (`common.js`) and one module for each of the 12 families. Each family module gives the neutral form for now: an empty body with the light and the dots. The module `panel_preview.js`, the function `previewOf` of `panel_wait.js` and the heuristic sizes are gone. The browser cases B280 to B282 are replaced by B320 and B321.
- The previews of the heatmap, the histogram, the state timeline and the status history use the JSON document only (9.11). They share the file `web/js/preview/grids.js`.
  - The heatmap draws the exact plot of a hidden or fixed axis. It draws the y labels and lines of a fixed axis, the colour bar and the legend ends.
  - The histogram draws the plot, the label 0 and the least legend. The timelines draw the legend of thresholds and the clip box of the plot.
  - A heatmap and a state timeline with an exact plot also draw the x labels and the vertical lines, from the range of the request.
  - A panel that can never draw has an empty preview.
  - The browser cases B360 to B369 and the file `preview_grids.test.mjs` test them.
- The frame gives the key of the panel to the preview, so that a preview can read the range of the request of its panel.
- The measurement harness `tests/browser/lib/preview_measure.mjs` and the command `tests/browser/preview_measure.mjs` measure each preview and each loaded panel. They give the differences by tolerance class (9.11).
- The preview of a pie chart and of a map now draws its own rules. The pie keeps the loaded plot, the ring and the hole of a donut, with the least legend. The map keeps the map box and the two zoom squares of `show_zoom`. Both keep the room of the warning line of an invalid regex override, and its text shows as a bar on each wrapped line. The browser cases B370 to B378 and the unit tests in `preview_rings.test.mjs` check them.
- The previews of a stat, a gauge and a bar gauge draw the facts of the document. They draw the box of the loaded panel and the warning line of a draft. A stat or a gauge with one new number field also has its tile or its cell. A gauge also has its title, canvas and empty arc. The number of tiles, gauges and items is data, so no other shape shows. The browser cases B340 to B349 test them.
- The grid of a stat with a warning line starts under the paragraph, so its preview does too.
- The preview of a table draws the view, the header, the slot of the first row, the select bar of several queries and the footer. It also draws the label, the sort mark and the filter of column 0. It draws a gauge track or LCD cells where the document fixes them. It reads the JSON document, the pointer type and the scroll bar width only. The browser cases B350 to B355 and B357 to B358 measure it against the loaded table.
- The preview of a logs panel draws one line slot of 28 px. It has a time bar of 23 characters with `show_time` equal to `true`, then one region from the level cell. A chain of transforms that proves no list (a `limit` of 0, a `reduce`, or a `calculate_field` that replaces the fields) gives no shape. The browser cases B355 to B358 measure it.
- The preview of a time series, an xy chart and a bar chart now draws the frame of the chart. It uses the markup and the classes of the loaded chart. The legend, the gutters and the band under the plot then have the loaded sizes. The legend is the least one that the document proves. The plot is exact when the document fixes it, and it holds the loaded plot in the other cases.
- A time series with a fixed range, and a legend that is off or hidden, draws its y labels as bars at the exact places. The x labels of a time series come from the range of the request (`rt.rangeOf`), with the ticks and the layout of the chart engine. A series that draws bars keeps the span of the data, so it has no x label.
- The plot of these charts has a decorative form in neutral tones. It is one line with the style of the document (interpolation, width, dash, fill, dots), or bars with heights that vary. The preview draws no colour of the document, no count and no value.
- The horizontal bar chart in the preview follows the shared legend object. It has a list or a table, hidden entries, the cap of 35 % and the move under the plot. A percent stack draws the label "100%" at its place.
- The preview builds again when a font loads. The harness part `label` of a chart is now `label-y` and `label-x`. The browser cases B330 to B339 and the files `preview_timeseries.test.mjs` and `preview_barchart.test.mjs` test the two families.

### Fixed

- The preview of a panel reads its size when it shows, when the state of the wait changes and when the window changes size. It has no `ResizeObserver`. The observer forced a layout of the page at each key, in the page of a big text that a person types (browser case B176).
- A poll of the catalog does not apply its changes when an own write came in while it read the store. The old picture could bring back a deleted dashboard until the next poll. The next poll reads the store again.

- A logs panel with `wrap` made the time two rows high, and the gaps between the time, the level and the body were 0 px. The time now has one row of 23 characters, and each gap is 12 px, as without `wrap` (9.19h).
- A line of the logs panel with no text in its cells was 6 px high. It is now 28 px high, as the other lines (9.19h).
- The spec of the table (9.20) said that the header is 34 px high on any pointer. On a coarse pointer, a header with a filter button is 47 px high, because the button has a target of 40 px. The spec now says so. The code did not change.
- A request of options that ended after a newer request of the same variable removed the cancel of the newer request. A cancel at the exit of the page then missed it.
- The comment of the SQL editor has 4.5:1 over the band of the current block in the light theme. Before, it had 4.36:1.
- A table legend with `values` empty showed five columns. It now has the column "Name" only, as 4.26 says. This holds for the time series, the xy chart, the histogram and the bar chart.
- A legend at the right that every entry leaves (`hide_from.legend`) kept the gap of 8 px, so the plot was 8 px too narrow. The plot now has the whole width.
- A legend at the right can move under the plot in a narrow panel. It had no cap for a list and a cap of 112 px for a table. It now scrolls beyond 35 % of the height, as the legend at the bottom does.
- The x axis of a time series with `draw` = `bars` covered the requested range. It now keeps the span of the data, as 9.19 says. A line, an area and points keep the requested range.
- A time series with every y axis hidden put all its series on the right scale, and the table legend marked each one "(right y-axis)". All series now go on the left scale, and no mark shows.
- The legend of a horizontal bar chart ignored `legend.mode`, `legend.values`, `legend.sort_by`, `hide_from.legend` and the cap. It showed an empty legend with no series. It now follows the shared object `legend` as the vertical form does. It draws a list or a table with its sort, and a hidden series has no entry. It keeps a cap of 35 % of the height. It moves under the plot when the plot would be less than 220 px wide.
- The value label of a horizontal bar was 8 px at least. It is now 10 px at least, as in 9.19 and in the vertical bars.
- The value axis of a horizontal bar chart put two ticks 18 px apart for small values, so the labels ran together. Two ticks are now 60 px apart or more, as 9.19 says.
- A stat, a bar gauge and a gauge in the colour mode `palette` took the slot of the place among the kept fields. They now take the slot of the place among the number fields (9.16). A pattern in `reduce.fields` no longer changes the colour of a field that stays.
- A bar gauge in the mode `lcd` ignored `show_unfilled`. With `true`, it now draws the track of the other modes behind the cells, as the options form says. The browser case B385 tests it.
- The grid of a stat covered the last 8 px of the warning line of a bad override pattern. It now starts under the line. The browser case B386 tests it.
- The texts of the canvas of a `state_timeline` and of a `status_history` were 6 CSS px high at the pixel ratio 2. They are now 12 CSS px high at each pixel ratio, as 9.19c says.
- The pie chart sizes its circle from the real box of its canvas, with the fraction of a pixel (9.19a). Before, it used the rounded client size, so the circle could be 0.5 px off its box and the bitmap was stretched.
- The pie chart no longer draws a legend at the right for a panel with no `legend` member. The member is necessary (4.26), so the page has no default for it.
- The canvas of a pie chart has the test hook `data-geometry` with the centre and the radii of the circle (9.29). The browser case B400 reads it.

## 0.2.0 - 2026-11-25

### Removed (breaking)

- The key `storage.backend`. The blocks tell the stores now. An old file stops the start with the error `unknown attribute`.
- The key `storage.volume.read_only`. A volume is read-only when it is not the primary store.
- The key `server.editing`. Edits are possible if and only if a store is the primary store. A file with no primary store behaves as `editing = false` did: the nine write routes answer `403 editing_disabled`, and Hune publishes no `dashboard.write` and no `source.query`.
- The contradiction C10 (`read_only` and `editing`) and the old text of C2 and C21.

### Changed (breaking)

- The block `storage.volume` becomes `storage.volume "<id>"`. It has `path`, `rescan_interval`, `title`, `primary` and `history_keep`. A file can have up to 16 volumes.
- `history_keep` is only for the primary store, and it is necessary there. The block `storage.postgres` has `primary`, `title` and `history_keep` too.
- A file of a volume that cannot be read or that is not valid stops the start, for each volume. The message names the label of the store, the file and the reason. A volume cannot show an invalid card any more. A row of PostgreSQL that is not valid still can.
- The commands of the command line work on the primary store only. `migrate-store` needs `storage.postgres` as the primary store.
- The folder ids and the dashboard uids are unique across the stores. The start stops when two stores share one.

### Added

- The JSON view of the edit mode looks like the editor of VS Code. It has the palettes Light+ and Dark+ (the tokens `--json-*`) with 4.5:1 or more in both themes. The JSON area of the panel has them too. The SQL area does not change.
- Brackets have three colours by depth. A band marks the line of the caret, and its number has the strong colour. A caret on a bracket puts a box on it and on its pair. The white space at the start of a line has guides, and the guide of the pair that holds the caret is darker.
- The selection has the colours of VS Code. The first syntax error has a wavy line. The scroll bars are 10 px wide. The row is 20 px. The area does not fold lines and has no minimap.
- The gutter of the dashboard JSON view marks each line that differs from the saved dashboard. A green bar is an added line, a blue bar is a modified line, and a red arrow shows where lines are gone. A red band shows the line of a syntax fault.
- The case B240 (`tests/browser/cases/json_view.mjs`) and the tests of `tests/frontend/json_area.test.mjs`.
- The list page shows a read-only store as one root group with a lock and its title, and its folders under it. A card of a read-only store has a lock and no three dots. A card whose file is not valid now has a warning mark, and it shows the last valid state.
- The header selector shows a read-only store as a row with a lock. The dashboard page of a read-only store has a lock in the header, in place of the switch "Edit". A dashboard with a file that is not valid shows one warning notice.
- The message of the code `read_only_store`: "This dashboard is in a read-only store. It cannot be changed."
- The list page has one `h1` for assistive technology, with no visible title.
- The module `web/js/stores.js`, and the cases B241 to B244 (`tests/browser/cases/stores.mjs`).
- The file `web/js/switcher.js`: the selector of the dashboards in the header. The button shows the title of the dashboard. Its menu lists the dashboards that the user can see. When the user sees two folders or more, each folder is a row that opens and closes its dashboards.
- The function `bindMenu` in `web/js/ui.js`. A button opens its menu with a click or with the keys Down and Up. A letter goes to the next line that starts with it.
- A preview for a panel that loads for the first time. It has simple shapes for the type of the panel: dots, bars, a ring, cells or lines. The shapes change their opacity only. They stop under `prefers-reduced-motion`.
- The file `web/js/panel_wait.js` and the style sheet `web/css/panel-loading.css`.
- The Save dialog has two boxes, "Save the current time range as the default" and "Save the current refresh as the default". A box shows when its value differs from the default of the draft. Both are off at first.
- The key `primary = true` on one store block. The primary store is the only store that accepts writes. Each other store is read-only and needs a `title`, the name of its root folder.
- The error code `read_only_store` (403). A write into a read-only store gets it. Hune asks `dashboard.read` first and never asks `dashboard.write` for such a target.
- The members `read_only` and `store` on the items of the list, on a dashboard and on the folders. The member `stores` in the session. The contradictions C30 to C34.
- The member `stale` with the code `file_invalid`. After the start, a file of a volume that becomes not valid keeps its last valid state, and the dashboard has this member. The log line `store.rescan_rejected` and the gauge `hune_store_invalid_files` tell it.
- Each store has its own period of poll.
- A person can select and copy the text of a panel. A drag over a legend item, a sortable header or the link of a cell selects its text and does nothing else. A double click selects a word and a triple click selects the text. The key Ctrl+C on a focused legend item copies its text. The module is `web/js/panels/copy_text.js`.
- A layer of transparent text over each chart canvas holds the axes, the titles and the labels that the chart draws. A person selects them and copies them, with one text on each line. A layer holds 400 texts at most. The module is `web/js/panels/text_layer.js`, and the chart engine of ClickHouse Dash is not changed.
- The browser cases B260 to B263 for the select and copy rules, with real mouse drags.
- A copy of a selection over log lines gives one text line for each log line, with the cells joined by one space. The rows of the horizontal bar chart and of the bar gauge give the name and the value on one line. The module is `web/js/panels/row_copy.js`.
- A triple click on a log line selects the whole line and leaves its details as they were. The key Ctrl+A with the focus on a log line selects the lines of the panel. The cursor over the text of data is the text cursor.
- The browser cases B264 to B266 for the logs, the cursor and the right button.

### Changed

- The page scrolls in one container under the header. The document does not scroll, so the scrollbar of the page starts under the header and the header keeps the full width of the window. The header is at the top at every width. A Back or a Forward puts the content at its old position. The browser case B272 measures this.
- The JSON view of the edit mode fills the page, down to one page padding above the bottom edge of the window. Before, it stopped about 84 px above the edge at 1440 by 900 px. The tab "JSON" of the settings view has the same rule.
- The page writes a name of the address (`from`, `to`, `timezone`, `var-<name>`, `refresh`) only when its value differs from the default of the dashboard. The address of the edit mode is `?edit=1` with the defaults. A copied address does not fix a value at the default.
- The theme control is one icon button. Each click gives the next choice in the order System, Dark, Light and System again. It has no menu and no popup. This differs from ClickHouse Dash on purpose: Hune has one button and no menu.
- The function `nextChoice` in `web/js/theme.js` gives the next theme choice. The exports `menuTarget` and `THEME_MOTION_MS` are gone.
- One primary button "New" replaces the buttons "New folder", "Import" and "New dashboard" in the header of the list page and in its empty state. It has a plus icon and a chevron. Its menu has "New dashboard", "New folder" and "Import", as the user may use them. It is the same button at every width.
- The tag chips are more vivid: the fill is 32 % of the colour of the tag and the edge is 65 %. The ink of the light theme is black at 30 %.
- The menu of the selector of the dashboards has the width of its button exactly. The button has a fixed width of 22 rem, or less in a narrow place. On a phone the menu is 224 px wide at least. A long title ends with an ellipsis.
- The button of the sort on the list page shows the order that applies, "A–Z" or "Z–A", and never the text "Sort".
- The dialog "New folder" has the field "Title" only. The page makes the id from the title, and adds a short suffix when the id exists.
- The dialog "Import" has the entry "New folder..." in the select of the folders, when the user can create a folder.
- The interval button of the time control shows a dash, "-", when the refresh is off.
- The selector of the dashboards replaces the crumbs of the header. In the view of one panel and in the panel editor, an arrow after the selector is the way back. These views have no name in the header: the texts "View panel" and "Edit panel" are gone. The button "Back to dashboard" of the view of one panel is gone: the arrow stays at every width.
- The sort control, the tag filter and the selector of the dashboards use one menu. The menu touches its button, as in ClickHouse Dash and in Stowr. The chosen line has a check mark. A count is at the right of its line.
- The badge `Last change <age>` is at the top right of a card, and the three dots are after it. The menu of the three dots has "Edit", "Export", "Move" and "Delete". The pencil and the bin are gone, and a card that the user cannot edit has no button. The badge shows only for a change that Hune recorded, when `server.editing` is `true`. A dashboard of a read-only volume has no badge.
- The three dots of a panel that waits are at the top right of the title bar, left of the menu. Before, they were in the middle of the body.
- The button "Save" is also active when the current range or refresh differs from the default. "Revert" follows the draft only.
- A panel that reloads keeps its content as it is. The page does not dim it any more, and the text "No data" stays.
- A reload that gives the same data and the same range draws nothing again. A new picture replaces the old one in one step, with no empty frame between them.

### Fixed

- A revert shows the saved text in the JSON view again. Before, the text of the discarded draft stayed in the area.
- The range, the refresh and the variables that a person sets in a view stay when the view ends. Before, the Back that ends it gave the old values.
- The resize handles of the panels no longer stay after the edit mode ends. The drag mark and the key shortcuts of a panel are also removed.
- The view of one panel has no page scrollbar any more: the panel fills the window with the page padding above and under it.
- A drag over a sortable header of a table, a legend item or a link of a cell did not select its text. A drag over a header sorted the column, and a drag over a link followed the link. The value at the end of a bar of the horizontal bar chart could not be selected.

## 0.1.3 - 2026-11-25

### Added

- The key `server.list_filters_min_dashboards`. It is a whole number from 0 to 1000, and the default is 6. The list page shows the sort control and the tag filter only when the user sees more dashboards than this number. The session gives the number to the page.
- The file `web/css/look.css` with the tokens of a calmer look, in the light and the dark theme.
- A new logo: a square with round corners and one line that goes up. The favicon, the sprite of the icons and the images of the site use it.
- The browser case B228 for the cards of the list page.

### Changed

- The list page shows one card for each dashboard. A card has the title on one line, a short note with the last change (`now`, `2h`, `1d`, `1w`, `1mo`) and the tags. The grid has columns of 400 px and is centred in the window.
- A card that the user can edit has a pencil that opens the edit mode, a menu with "Export" and "Move", and a bin. The bin shows under the same condition as the pencil. A card that the user cannot edit has no button.
- A folder title shows only when the user sees two folders or more. The menu of a folder with "Rename" and "Delete" is on the folder title.
- The sort control and the tag filter are in the header, after the brand.
- The tag filter keeps the cards with one tag. The URL parameter `q` holds this tag name. Before, `q` was a text that matched a part of a title, a uid or a tag.
- The buttons, the fields, the menus, the dialogs and the tag chips use the new tokens. The tag chip is a tint of its colour. The primary button has dark text in the dark theme.
- The entry redirect of the list page does not read `access.create`. This is as before. The text of the specification now says it.
- `tests/ci/all.sh` runs the jobs of the gate at the same time. It writes one log for each job in `target/ci-logs/` and prints the duration of each job. It runs each job to its end, also after a failure. The record `target/ci-all.ok` still needs all jobs to pass.
- The options of `tests/ci/all.sh` are `--list`, `--only JOB[,JOB]`, `--from JOB` and `--max-jobs N`.
- No job of the gate uses a fixed port of the host. The function `ci_free_port` takes a free port and reserves it.
- The vendor step does nothing when `Cargo.lock` has not changed, so the release binary is not built again for it.
- The jobs `pgsource` and `mongosource` run their two versions at the same time.
- The seeded random tests of `hune-core` run their seeds on all cores. The seeds 1 to 64, the cases and the checks did not change.
- Four timing tests of the front end take more runs under load, and the job `frontend` of the gate runs when the other jobs end. The limits did not change.
- The test of the PostgreSQL source PS14 repeats its warm-up when the source is busy. The tool `fetch-plugin.mjs` tries the download of the plugin up to 5 times. The check of the digest did not change.

### Removed

- The search field of the list page, the view control (folder view and list view) and the collapse of a folder. The keys `hune.list.layout` and `hune.list.collapsed` of `localStorage` are not read any more.
- The page title "Dashboards", the count of dashboards and the words "Can edit" and "Read only" on the list page.

## 0.1.2 - 2026-11-24

### Added

- The public documentation: a website at `https://procurauth.github.io/hune/` that `scripts/build-site.py` makes from the Markdown files, and the checks of `scripts/check-docs.py` for links, site, ASD-STE100 and hygiene.
- The guides `docs/GETTING-STARTED.md`, `docs/CONFIGURATION.md`, `docs/ARCHITECTURE.md`, `docs/SECURITY-MODEL.md`, `docs/OPERATIONS.md` and `docs/DEVELOPMENT.md`, and the index `docs/SPECIFICATION.md`.
- The demo in `examples/demo/`: synthetic ClickHouse data, a configuration and demo dashboards.
- `SECURITY.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, the issue forms, the pull request template and `THIRD-PARTY-NOTICES.md`.
- `hune help`, `hune --help` and `hune -h` write the usage text on the standard output and exit with 0. A known command with only `--help` or `-h` after it does the same.
- `hune --version` and `hune -V` are aliases of `hune version`.
- `hune healthcheck` is an alias of `hune health`. It takes the same options and gives the same exit codes.
- `hune config-reference` is an alias of `hune print-reference --format markdown`. It takes no option.
- The usage text gives the exit codes of the commands and the exit codes of `import-grafana`.
- The ops listener answers `GET /healthz` and `HEAD /healthz`. This path is an alias of `/livez`, with the same status, body and headers.
- Each answer of `server.listen` has the header `Permissions-Policy: camera=(), microphone=(), geolocation=(), payment=(), usb=()`. The ops listener does not send it.
- The image recipe `build/Dockerfile` sets the label `org.opencontainers.image.licenses` and `STOPSIGNAL SIGTERM`. SIGTERM was already the stop signal of Docker.
- The page has a skip link "Skip to content". It is the first stop of the Tab key, and it moves the focus to the main region.
- The page has the meta `color-scheme` with the value `dark light`, and the meta `robots` with the value `noindex,nofollow`.
- The page "not found" and the page of a dashboard that does not exist have a title, "Page not found" or "Dashboard not found". The browser tab shows "Page not found - Hune" or "Dashboard not found - Hune".
- The CI job `no-image` stops the CI when a file in `.github` publishes a container image or logs in to a registry. It needs no Docker and no secret. The release workflow does the same check before the build.
- The files `.editorconfig` and `.gitattributes` of the ProcurAuth family. Git stores each text file with LF line ends. Git never changes the bytes of pictures, archives, fonts and fuzz inputs.

### Changed

- The project licence is `MIT OR Apache-2.0`. The files `LICENSE-MIT` and `LICENSE-APACHE` replace `LICENSE`, and the release archive holds both. Before, the licence was Apache-2.0 only.
- The repository is `ProcurAuth/hune`. The git dependencies on `procurauth-core` and `procurauth-pep` use `https://github.com/ProcurAuth/procurauth`, at the same commit.
- The specification and the other documents are rewritten as public documents. The decision ids and the internal notes are removed. The section numbers stay the same.
- The class of the page selector of the editor lists has a new name, `flist__pages`.
- The workflow `ci` runs on a push to `main` and on each pull request. Before, it ran on a push to any branch or tag.
- The workflows pin each action to a full commit SHA, with its version in a comment. No checkout keeps the credentials in the work tree.
- Each job of the workflows `ci`, `conformance` and `release` has a time limit from 5 to 90 minutes. A job that hangs fails at this limit. Before, the GitHub limit of 360 minutes applied.
- The job `procurauth` of the workflow `conformance` runs `tests/conformance/run.sh` directly. When the script is absent, the job fails. Only the job `failover` keeps a stub.
- The git dependencies `procurauth-core` and `procurauth-pep` use the commit of the tag v1.1.1 of ProcurAuth. Before, they used a commit before v1.1. The series U of the conformance run has 127 cases: 65 passed, 0 failed and 62 skipped.
- An answer of the PDP with a reason `approval_required`, `approval_pending`, `approval_denied` or `approval_expired` gives `403` and the body `{"error": "approval_cannot_wait"}`. Hune has no approval flow. Before, the body was the usual `forbidden` error (case U113).
- The release workflow stops before the build when the section of the version in `CHANGELOG.md` is absent or empty.
- The release workflow stops when it cannot read the tags of `origin`. Before, it continued as if the tag did not exist.
- `.gitignore` also ignores `.env`, `.env.*`, `*.pem`, `*.key`, `*.swp` and `.DS_Store`. The test certificates and keys in `crates/hune-source/tests/fixtures/tls/`, `tests/api/tls/` and `tests/fixtures/config/` stay in the repository.
- `SECURITY.md` has a section about two known limits (RUSTSEC-2026-0387 and one large PostgreSQL row) and a table of the public test values. Its response times are in business days.
- `CONTRIBUTING.md` and the pull request template name the job scripts of `tests/ci/` and the tools that they use on the host. They also give the command of the STE checker.
- `docs/ACCESS.md` tells that Hune sets `plain_retries = 1` in the PEP, and when the PEP sends a question to the PDP again.
- Docs: the website uses the shared ProcurAuth style sheet and script. The main menu has the same eight entries as the other sites of the family. Reference and Changelog are new in it.
- Docs: Access, Specification, Status, Conformance, Development and Chart engine left the main menu. Each of these pages marks the menu entry of its section, and the footer links to it.
- Docs: the footer has a ProcurAuth column with links to the family home page, the specification, portal and Stowr. The page 404 uses the common layout of the family.
- Docs: each local image has its width and height. The hero image loads first. The other images load when they come near the visible part of the page.
- Docs: the social preview image `docs/assets/og.png` has no colour bands now.
- Docs: the README has the section "The ProcurAuth family", with the same picture and table of parts as the other ProcurAuth repositories.
- Docs: the steps to apply the edit E25 again in `docs/engine-patches.md` are a numbered list, with one instruction in each step. The status of the applied edits is "applied, not yet reviewed".
- Tools: `tools/ste_lint.py` gives the warning S20 only for a procedural sentence. It checks the text of a block quote. A bold run-in label of 8 words or fewer does not count as a sentence.
- Tools: `scripts/check-docs.py` reports a local image that has no width and height.

### Fixed

- A token with an `nbf` in the future, a signed `nbf` or a fractional `nbf` gets `401`. The newer PEP library checks it (case U120). Before, Hune accepted such a token.
- The timing tests MS05 and A41 no longer fail on a slow host. They are tests only: the product did not change.
- In the forced colors mode of the system, the mask glyphs show in the system text colour. These glyphs are the sort mark of a table, the check mark of a list and the resize mark of a panel. The type glyphs of the editor keep their own colours.
- `check-config` names `access.identity.clock_skew` for a PEP error on the clock skew. Hune sets some PEP values from constants. A PEP error on such a value is now an internal error, not an error on a key of the file. With the pinned PEP, no output changes.
- The job `import` no longer hangs on a runner. The service `plugin-fetch` ends with the code 0 at the start. `docker compose up --abort-on-container-exit` then stopped ClickHouse, 5 of the 323 expansion vectors differed, and the project did not end. The job now uses `docker compose run`, shows the output at once, and has a time limit of 25 minutes.

### Removed

- The script `tools/rename-hune.py`.

## 0.1.1 - 2026-11-23

This release changes the loader of a panel. The checks ran on a local machine with `tests/ci/all.sh`. It has the `amd64` archive only.

### Added

- The script `tests/ci/all.sh` runs the jobs of the merge gate in order and stops at the first failure. The option `--from` continues a run after a fix.
- The script `tests/ci/release.sh` makes the release from a local machine. It checks the input, makes `SHA256SUMS`, makes and checks the draft release with `gh`, and publishes it. The option `--amd64-only` releases the `amd64` archive only.
- With these two scripts, a maintainer can run every job and the release with no GitHub Actions and no GitHub billing.

### Changed

- The loader of a panel is now three small dots that pulse in the middle of the body. They show 300 ms after the request starts. The old loader was a dashed bar under the title bar.
- A panel that refreshes still dims its earlier content to 60 %. The spinner in the title bar and the grey block of a panel that waits are removed.
- With `prefers-reduced-motion: reduce`, the dots do not pulse. A print has no dots.
- The workflows in `.github/workflows` stay as an option. They run the CI and the release on GitHub. Hune does not depend on them.
- The script `tests/conformance/run.sh` takes the commit of ProcurAuth from `Cargo.toml` only. No second pin exists.
- The job `policy` scans `tests/compose`, `tests/conformance` and the deployment files for image pushes, in addition to the workflows.

## 0.1.0 - 2026-11-22

This is the first release of Hune. It holds the work of the milestones that exists on this date. Version 1.0.0 comes after the exit criteria of the milestone M7.

### Added

- The server `hune` and the commands `serve`, `health`, `version`, `check-config`, `print-config` and `print-reference`. The configuration file is closed HCL, with a generated reference.
- The document format 3 in JSON: a closed schema, canonical bytes and an etag. The command `migrate-documents` changes the formats 1 and 2 to format 3.
- Two storage backends: a volume (a folder) and a PostgreSQL database. The commands `migrate-store`, `copy-store`, `export`, `import` and `restore` work on both.
- Three kinds of data source: ClickHouse, PostgreSQL and MongoDB. Each kind has a closed check of the query text, limits, cancellation and a probe.
- The importer `hune import-grafana` for the dashboards of Grafana 12.4.2, with a report, an acceptance file and an nginx map.
- The page: the list, the dashboard view, the time picker, the variables, 15 panel types, the transformations and two colour themes.
- The editor: the panel forms, the query editor with a syntax tree, the history of versions, the conflict screen and the restore.
- The access modes `open` and `authzen`. In mode `authzen`, Hune is a PEP of ProcurAuth.
- The logs, the metrics, the audit lines and an OTLP exporter of traces.
- The panel types `gauge`, `logs` and `geomap`. The map is off by default. Only the closed configuration block `geomap` gives it a tile source.
- The stat: the percent change and the text sizes.
- The time series and the bar chart: the gradient modes and the series options (dashes, axis width, border and colour, log base 2).
- The bar chart: the fill opacity, the line width, the grid lines and the orientation `auto`.
- Ad hoc filters on a ClickHouse source, for the columns of the configuration key `adhoc_columns` only, with the operators `=` and `!=`.
- The ClickHouse query parameters in the strict form `{name:Type}`, with a closed list of types.
- Annotations from PostgreSQL and MongoDB sources, with the rules of the ClickHouse annotations.
- 30 more units and 6 more data link tokens of Grafana.
- The time forms of Grafana in the URL, and the cell value inspect of a table.

### Changed

- Development builds before this release used another product name. This release is the first one with the name Hune. No compatibility layer exists for those builds.

### Security

- Security reviews of the code on 2026-11-14 and on 2026-11-16 found problems. Each high and medium problem has a fix and a test.
- The review of 2026-11-22 examined the new features of this release. Each high and medium problem has a fix and a test.
- Fixed: the ClickHouse lexer of Hune did not know three rules of ClickHouse 26.8. A comment can start with `//`, a line comment ends at LF only, and a heredoc tag can start with a digit. With such SQL, a variable value could run as code. A test sends 87 forms to ClickHouse and compares them with the lexer of Hune.
- Fixed: `$__adhocFilters` must be one AND term at the top level of the WHERE or PREWHERE clause, so a filter never adds rows. A map does not ask again for a failed tile, and it keeps decoded tiles only.

### Known limits

- The milestone M0 and the checks on real data (the parity spike and the verification V1 to V5) are not done. All tests use synthetic data.
- This release can have no `arm64` archive. The release workflow builds `arm64` only when its input `arm64` is `true`.
- The nightly job runs no fuzz target, because no pinned image has a nightly toolchain.
- The fuzz campaigns, the 30-minute load run and the CloudNativePG drill of M7 are not done.
- Some open questions remain. The file `docs/implementation-status.md` and section 19 of the specification list them.
