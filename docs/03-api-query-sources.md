# Part 3: HTTP API, query engine and data sources

Part 3 of the Hune specification (see `01-overview.md`).

This part holds section 6 (HTTP API and error model), section 7 (query engine) and section 8 (data sources). The sections 8a to 8f give the PostgreSQL, MongoDB, Kafka, Prometheus, MySQL and Redis data sources. Section 11 gives the access question of each route. Section 13 gives the configuration keys. Section 4 gives
the document format and its constants. Section 5 gives the store.

## 6. HTTP API and error model

### 6.1 Listeners and path prefix

Hune has two listeners (14). The main listener (`server.listen`) serves the pages, the static files and the API. The
ops listener (`server.ops_listen`) serves `/livez`, `/readyz` and `/metrics` only (6.26). No route is on both listeners.

Hune serves each route of the main listener at the root `/`. The configuration has no key for a path prefix. A proxy
can publish Hune under a path prefix, for example `/hune/`. The proxy then removes the prefix before it sends the
request: `GET /hune/api/session` arrives as `GET /api/session`. Two or more prefixes can lead to the same Hune at the
same time, for example `/hune/` and `/grafana/` (12.6a).

Hune never knows the prefix. These rules make the pages and the API work under each prefix:

1. Each URL of Hune that Hune writes in a page, a header or an API answer is relative. The page writes relative URLs
   only (9.1).
2. The shell has a `<base href>` that the server gets from the path of the request (6.25). The browser resolves it
   against the address bar, so each relative URL of the page stays under the prefix of the address bar.
3. The one `Location` header is relative to the target of the request (6.4).
4. Hune sends no redirect, sets no cookie and reads no cookie (6.2).
5. Hune reads no header that names a prefix, for example `X-Forwarded-Prefix` or `X-Forwarded-Uri`.
6. The one absolute public URL is `alerting.public_url`. It is the link of the messages of the alerts, which leave
   the browser (29.4).

The public path of Hune ends with `/`, for example `/hune/`. The proxy redirects the address `/hune` to `/hune/`.
nginx sends this redirect for a `location` that ends with `/` (12.6a). A request whose path does not
start with `/` gets `404 not_found`.

The API has no version prefix. The user interface ships in the same binary, so the page and the API always match.

### 6.2 General rules

- A request body and a response body are JSON (RFC 8259, UTF-8), with the media type `application/json`.
- A request body has a closed schema. An unknown member, a duplicate member, a wrong type or an absent necessary member
  gives `400 bad_request`. The error lists each fault with its JSON pointer (RFC 6901).
- The JSON depth of a request body is 64 at most. A deeper body gives `400 bad_request`.
- The member `document` of a create, a save or a `validate_only` request is different. Hune checks it with 4.36, from
  its own bytes in the body. Its faults give `422 invalid_document`, with pointers relative to the document. Their
  `line` and `column` count in the text of the document. The rules above apply to the other members of the body.
- A preview body (6.22) is checked as a whole: its pointers are relative to the body, for example `/panel/title`.
- Member names use `snake_case`. A time of an event (`saved_at`, `updated_at`) is RFC 3339 text in UTC with
  milliseconds, for example `2026-11-09T10:15:03.120Z`. A time range is two integers of epoch milliseconds (7.3).
- An API route accepts only the query parameters that its paragraph names. Each parameter occurs one time at most. An
  unknown or repeated parameter gives `400 bad_request`. The page routes ignore unknown parameters (9.5).
- Each `GET` route also answers `HEAD`, with the same status and headers and no body.
- A method that a path does not list gives `405 method_not_allowed` with the header `Allow`. `OPTIONS` always gives 405,
  because Hune grants no CORS request.
- Hune never sets a cookie and never reads one. It sends no redirect: no answer has the status 301, 302, 303, 307 or
  308.

### 6.3 Request headers

| Header | Routes | Rule |
|---|---|---|
| `Content-Type` | each route with a body | `application/json`, with an optional `charset=utf-8`. Another value gives `415 unsupported_media_type`. |
| `If-Match` | `PUT`, `DELETE /api/dashboards/{uid}`, `restore`, `move`; the alert writes of 30.2 | One strong entity tag (6.5). Absent: `428 precondition_required`. |
| `If-None-Match` | `GET /api/dashboards/{uid}` | Optional. One strong entity tag. Equal to the current etag: `304`, no body. |
| `Idempotency-Key` | `POST /api/dashboards`, `PUT`, `DELETE /api/dashboards/{uid}`, `restore`, `move`; the alert writes of 30.2 | The `save_id` (6.6). Absent: `428 precondition_required`. |
| identity header | each route in mode `authzen`, except the action document | The name is `access.identity.header` (11). |
| `X-Request-Id` | each route | Kept when it has 1 to 128 characters of `[A-Za-z0-9._:-]` (14.6). Else Hune makes a new id. |
| `Sec-Fetch-Site`, `Origin` | `POST`, `PUT`, `PATCH`, `DELETE` | The cross-site guard of 12.7 reads them (6.28). No route takes `PATCH`, so it gets `405` at step 3 of 6.28. |
| `Accept-Encoding` | `GET /static/...` only | With `server.compress_static = true`, a static file of a text type comes as its gzip copy when the header accepts gzip (9.3). Each other route ignores the header and sends no compressed answer. |
| `X-Hune-Codec` | `POST /api/dashboards/{uid}/panels/{id}/query` | Optional. The only value is `delta`. It asks for the delta codec of the columns (7.16g). Another value, or a repeated header, gives `400 bad_request` before any work. Each other route ignores the header. |

### 6.4 Response headers

| Header | Routes | Value |
|---|---|---|
| `Content-Type` | each answer with a body | `application/json` for the API. 9.3 gives the types of the static files. |
| `Cache-Control` | each API answer | `no-store`. 6.25 gives the value for pages and static files. |
| `ETag` | the routes that return a document or a new version | `"<etag>"`: the etag of section 4 in double quotes. |
| `X-Request-Id` | each answer | The request id of 6.3. |
| `X-Hune-Build` | each API answer | The build hash of 9.3. The page compares it with its own build hash (9.6). |
| `Retry-After` | `503 server_busy`, `503 source_busy`, `503 storage_unavailable`, `503 alerting_unavailable` | Seconds: `1` for `server_busy` and `source_busy`, `5` for `storage_unavailable` and `alerting_unavailable` (14, 30.19). |
| `Idempotent-Replayed` | a replayed answer (6.6) | `true`. |
| `Location` | `201` of `POST /api/dashboards` and of `POST /api/alerts` (30.5) | A relative reference to the new item, which the client resolves against the target of the request (RFC 9110, 10.2.2): `dashboards/<uid>` and `alerts/<uid>`. Thus `POST /hune/api/dashboards` gives `/hune/api/dashboards/<uid>` under each prefix. `POST /api/folders` sends no `Location`, because no route reads one folder. |
| security headers | each answer | Section 12 gives the list and the values. 9.4 gives the CSP. |

### 6.5 ETag and If-Match

The etag of a dashboard is the SHA-256 of its canonical bytes, as 64 lower-case hexadecimal characters (4.38, 4.39). In
a JSON body, the etag is this text with no quotes. In the headers `ETag`, `If-Match` and `If-None-Match`, the etag is
in double quotes: `"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"`.

Hune accepts one strong entity tag only. The forms `*`, `W/"..."`, a list of tags, or a text that is not 64
lower-case hexadecimal characters give `400 bad_request`. The comparison is a byte comparison of the 64 characters.

A move (6.19) does not change the document bytes, so it does not change the etag. Each other write that changes the
bytes gives a new etag.

### 6.6 Idempotency-Key

The header `Idempotency-Key` carries the `save_id` of a write. The value is a UUID in its canonical text form: 36
characters, lower-case hexadecimal, with the four `-`. Another form gives `400 bad_request`. The browser makes one `save_id` for
each write attempt and sends the same value when it repeats this attempt (10.9).

A `save_id` belongs to one uid. The store keeps it with the version that the write made (5.2). It keeps it as long as
the version stays in the history.

When a write arrives, Hune first finds its `save_id` in the history of the uid, if it is there. It does this under the
per-uid lock or in the transaction of the write (5.5, rules 1 and 3):

1. Not found: Hune does the normal checks (If-Match, then the write).
2. Found, and the request is the same request: Hune does not write. It answers the status and the body of the first
   answer, with the header `Idempotent-Replayed: true`.
3. Found, and the request is a different request: `422 idempotency_key_reused`.

Two requests are the same request when they have the same route and the same effect. For a create, a save and a
restore, the effect is the canonical etag of the document. For a move, it is the target folder. For the control route of an alert, it is the value of `enabled` (30.2). A delete has no other
value (5.5, rule 4). This rule makes a repeated write safe after a lost answer, for example during a PostgreSQL
failover (5.31).

A repeated delete is the exception. After the first delete, the uid is not in the catalog, so the repeated request
answers as for an unknown uid (6.9): `404 not_found`, or `403 forbidden` in mode `authzen`. The page counts a `404` on
the retry of a delete with the same `save_id` as a success (10.13).

### 6.7 Error body

Each error answer has this body:

```json
{
  "error": {
    "code": "conflict",
    "message": "The dashboard changed after you opened it.",
    "retryable": false,
    "current_etag": "9f2c5e0b2d1c4a7f8e6d3b2a1c0f9e8d7c6b5a4f3e2d1c0b9a8f7e6d5c4b3a2f",
    "current_version": 8,
    "current_folder": "transit",
    "saved_at": "2026-11-09T10:15:03.120Z",
    "saved_by": "user:bob"
  }
}
```

- `code` is one code of the closed table of 6.8. The HTTP status is always the status of the code in that table.
- `message` is English text for a person, 1,000 bytes at most. It never holds a secret, a token, a password or a row of
  data. For the codes of a refusal of a source, it holds the first line of the ClickHouse message (8.5) or of the PostgreSQL message (8a.8). For a Kafka source, it holds a fixed text of Hune and never a message of the broker (8c.9). For a Redis source, it holds a fixed text of Hune and never a message of the server (8f.9).
- `retryable` is the value of the table. `true` tells that the same request can succeed later with no change.
- The other members are the extra members of the table, for this code only. No other member is present, except the member `part` of 6.8.

An error that `HEAD` gets has the same status and no body. A `304` has no body.

### 6.8 Error codes

This table is the closed list of the error codes of Hune. The other parts use only these codes. A new code needs a
change of this table. The code `editing_disabled` is removed. A file with `storage.read_only = true` refuses each write with `403 read_only_store` (13.10).

| Code | Status | Retryable | Cause | Extra members |
|---|---|---|---|---|
| `bad_request` | 400 | false | Bad JSON, a schema fault of the body, a bad query parameter or a bad header value. | `errors`: list of errors of 4.37 (optional) |
| `invalid_options_request` | 400 | false | A bad query of `GET /.well-known/procurauth/resources` (11). | none |
| `unauthenticated` | 401 | false | Mode `authzen`: no identity token, or a token that is not valid (11). | none |
| `forbidden` | 403 | false | The PDP answered `false`, the rule of 11.23 for an unknown uid, or a route with no rule (11.21). | `action` |
| `ceiling_exceeded` | 403 | false | A query stopped at a limit that a ProcurAuth ceiling lowered (8.5, 11.24). This includes a query of a dry run and of a run query of an alert (27.12). | `action`, `ceiling`, `limit` |
| `history_disabled` | 403 | false | A history route (6.17, 6.18) when `server.history` is `false` (13.8). No PDP question, and the answer does not depend on the uid. | none |
| `export_disabled` | 403 | false | A read with `download=true` (6.14) when `server.export` is `false` (13.8). No PDP question, and the answer does not depend on the uid. | none |
| `read_only_store` | 403 | false | A write of a dashboard, a folder or an alert, when `storage.read_only` is `true` (5.42, 11.35). Hune asks `dashboard.read` of the target first, and it never asks `dashboard.write`. For an alert, it asks `alert.read` (27.18). A write of the state of an alert is not a write of the store: a silence and a channel target still work. | none |
| `cross_site_request` | 403 | false | The cross-site guard refused a `POST`, `PUT`, `PATCH` or `DELETE` (12.7, 6.28). | none |
| `not_found` | 404 | false | An unknown path, uid, folder, version, panel, variable, source, incident, silence or channel. | none |
| `history_unavailable` | 404 | false | A history route for a dashboard or an alert of a read-only store (5.18, 5.42, 30.8). A read-only store keeps no history, and `server.history` is not permitted with `storage.read_only = true`, so `403 history_disabled` comes first (6.18, rule 1). Hune asks `dashboard.read` first, so the answer tells nothing to a subject that cannot read the dashboard. | none |
| `alerting_disabled` | 404 | false | A path of 30.3 when `alerting.enabled` is `false` (30.19). The answer comes before the token check (30.20). | none |
| `method_not_allowed` | 405 | false | The path does not take this method. The answer has `Allow`. | none |
| `request_timeout` | 408 | false | The client did not send the whole body within 30 s (6.27). Hune then closes the connection. | none |
| `conflict` | 409 | false | `If-Match` differs from the current etag, or the folder of the dashboard or of the alert is not the folder of the access decision (`expected_folder`, 5.5 rule 2, 11.17, 27.4). | `current_etag`, `current_version`, `current_folder`, `saved_at`, `saved_by` |
| `already_exists` | 409 | false | A create names a uid that exists, also the uid of a deleted dashboard or of a deleted alert, or a folder id that exists (5.6, `Exists`). | none |
| `folder_not_empty` | 409 | false | A delete of a folder that holds a dashboard or an alert (22.16). | none |
| `dashboard_changed` | 409 | false | A query names an etag that is not the current etag (7.15). | `current_etag` |
| `payload_too_large` | 413 | false | The body is larger than the limit of the route (6.27). | `limit` |
| `uri_too_long` | 414 | false | The request target is longer than 8 KiB. | none |
| `unsupported_media_type` | 415 | false | A body without the type `application/json`. | none |
| `invalid_document` | 422 | false | The document breaks a rule of section 4 (4.36) or of 7.18. For an alert, the document or the draft breaks a rule of sections 22 and 23 (23.25, 30.19). | `errors`: list of errors of 4.37 |
| `stored_document_invalid` | 422 | false | The stored document or version cannot be read with the rules of section 4 (5.6, `Invalid`), or a stored alert or version that no reader of 22.8 can read. | `errors`: list of errors of 4.37 |
| `not_restorable` | 422 | false | A restore of a deletion version or of a version that cannot be read. | none |
| `idempotency_key_reused` | 422 | false | The `save_id` belongs to a different request (6.6). | none |
| `invalid_silence` | 422 | false | A silence breaks a rule of 30.16. | `reason`: `ended`, `too_long`, `series_with_folder`, `bad_series` or `too_many` |
| `invalid_time_range` | 422 | false | A time range that breaks 7.3. | none |
| `variable_value_refused` | 422 | false | A variable value that the rules of 7.7 or 7.8 refuse. | `variable`, `reason` |
| `sql_invalid` | 422 | false | The SQL fails the lexer or the statement check (7.5, 7.12, 7.61, 7.65), or the query of a `mongodb` source fails the parser or the grammar (7.28 to 7.33, 7.35), or the query of a `kafka` source does (7.39 to 7.44, 7.46), or the query of a `redis` source does (7.81 to 7.87). | `line`, `column` (optional) |
| `sql_too_large` | 422 | false | The expanded SQL is larger than `max_query_size` (7.13), or the command of a `mongodb` source is (7.35, step 7). | `size`, `limit` |
| `query_limit` | 422 | false | The query stopped at a row, byte or read limit of the source (8.5, 8a.8, 8c.7, 8f.7). | `limit`, `value` |
| `annotation_invalid` | 422 | false | The result of an annotation query breaks a rule of 7.37: a column, a value, a character, a size or a form of text. The answer holds no value of the result. | `reason` (a text of the closed list of 7.37), `row` (the row, from 1, or `null`) |
| `lookup_invalid` | 422 | false | The frames of a query and of its lookup break a rule of 7.94 or 7.95: a column, a key or a match value. The answer holds no key and no value of a result. | `reason` (a text of the closed list of 7.97), `row` (the row, from 1, or `null`) |
| `query_memory_limit` | 422 | false | The source stopped the query at its memory limit: ClickHouse code 241, PostgreSQL SQLSTATE 53200 or 53400, or MongoDB code 146 or 292 (8.5, 8a.8, 8b.8). A Kafka source and a Redis source never give this code (8c.9, 8f.9). | none |
| `query_error` | 422 | false | The source refused the query for another reason (8.5, 8a.8, 8b.8, 8c.9, 8d.8, 8e.9, 8f.9). | `source`, `query_id`, and `clickhouse_code` for a ClickHouse source, `sqlstate` for a PostgreSQL source, `mongo_code` for a MongoDB source, `kafka_code` for a Kafka source, `prometheus_error_type` for a Prometheus source, `mysql_code` for a MySQL source or `redis_code` for a Redis source |
| `precondition_required` | 428 | false | A write without `If-Match` or without `Idempotency-Key`. | `header` |
| `headers_too_large` | 431 | false | The request has more than 100 headers, or its headers are larger than 16 KiB. | none |
| `internal_error` | 500 | false | A fault of Hune. The log line `http.request` has the details (14). | none |
| `source_access_denied` | 502 | false | ClickHouse code 497, PostgreSQL SQLSTATE 42501, MongoDB code 13, Kafka code 29, 30 or 31 (8c.9), or the Redis error prefix `NOPERM` (8f.9): the account has no grant for an object of the query. | `source`, `query_id` |
| `source_misconfigured` | 502 | false | The account breaks the contract of 8.12, 8a.13, 8b.13, 8c.14 or 8f.14, the login failed, or the certificate check failed. A Kafka broker can also give an address that the key `brokers` does not hold (8c.4). A Redis server can also name another server with `MOVED` or `ASK` (8f.4). | `source` |
| `source_bad_response` | 502 | false | The answer of the source does not follow 8.4 or 7.16a. For a Kafka source: a size, a correlation id, a CRC or a batch that breaks 8c.4 or 8c.6. For a Redis source: a reply that breaks 8f.4, 8f.6 or 8f.7. | `source`, `query_id` |
| `channel_failed` | 502 | false | The test message of a channel did not reach it (28.10), or the read of the targets of a bot failed (30.17). | `channel`, `reason` (a class of 28.9, `too_large` or `updates_unavailable`), `status`, `remote_code` |
| `pdp_unavailable` | 503 | true | The PDP gave no valid answer (11). | none |
| `server_busy` | 503 | true | The listener has `server.max_connections` open connections, the places for bodies in flight are full, or no validation permit comes in time (6.27, 12.16). The permits and the waits of the alert routes give it too (30.21). The answer has `Retry-After: 1`, and Hune closes the connection. | none |
| `server_stopping` | 503 | true | The process stops (14.13). The answer has `Connection: close`. | none |
| `storage_unavailable` | 503 | true | The store cannot do the operation now (5.6, `Unavailable`). The answer has `Retry-After: 5`. | none |
| `alerting_unavailable` | 503 | true | The state tables of the alert module cannot do the read or the write now (26.15). The answer has `Retry-After: 5`. | none |
| `source_unavailable` | 503 | true | Hune cannot reach the source, or the source is overloaded (8.5, 8a.8, 8c.9, 8f.9). | `source` |
| `source_busy` | 503 | true | The admission of 8.8 refused the query. The answer has `Retry-After: 1`. | `source` |
| `query_timeout` | 504 | false | The query ran longer than its time limit (8.5, 8.9, 8a.7, 8c.8, 8f.8). | `source`, `query_id` |
| `storage_full` | 507 | false | The store has no free space (`ENOSPC`, `EDQUOT`), or a limit of 5.7 is reached (5.6, `Full`). | none |

Each item of the member `errors` has the form of 4.37: `pointer`, `code`, `message`, `line` and `column`. The list
holds at most `MAX_ERRORS` items (4.35). When the validation stops there, the last item has the code
`too_many_errors` (4.36). The base of `pointer` and of `line` and `column` depends on the case (6.2):

| Case | Base |
|---|---|
| `invalid_document` of a create, a save or `validate_only` | The member `document`: the pointer `/uid` names its member `uid`, and `line` and `column` count in its text. |
| `invalid_document` of a preview, and `bad_request` | The request body, for example `/panel/title`. |
| `stored_document_invalid` | The stored document or version. |

The members of `query_error` are `source`, `query_id` and one code member, by the kind of the source: `clickhouse_code`, `sqlstate`, `mongo_code`, `kafka_code`, `prometheus_error_type`, `mysql_code` or `redis_code`. Two of these members never appear together. A code member other than `clickhouse_code` is `null` when the error comes from Hune and not from the server (8a.8, 8b.8, 8c.9, 8d.8, 8e.9, 8f.9). The member `clickhouse_code` is `null` when a proxy in front of ClickHouse refuses the request with the status 414 or 431 (8.5).

The member `reason` of `annotation_invalid` has one of seven values, a closed list: `no_time`, `bad_time`, `bad_end`, `bad_text`, `bad_chars`, `too_long` and `duplicate_column`. 7.37 gives each one. The member `row` is the row of the first fault, counted from 1. It is `null` for a fault of a column. The answer never holds the text of a cell.

The member `reason` of `lookup_invalid` has one of seven values, a closed list: `no_key_column`, `duplicate_column`, `no_match_column`, `no_column`, `bad_key`, `duplicate_match` and `unknown_match`. 7.97 gives each one. The member `row` is the row of the fault, counted from 1, in the frame that holds the key or the match value. It is `null` for a fault of a column. The answer never holds a key or the text of a cell.

Each error of a request for a query with a lookup (4.25b) has the member `part`. The errors of the request that 7.97 lists are the exception. Its value is `query` (the query) or `lookup` (the lookup, its keys and the join). It comes after the extra members of the code. An error of a query with no lookup has no `part`.

The member `action` of `forbidden` is the action of the use of the route (11.21, 11.30): `dashboard.read`,
`dashboard.write` or `source.query`. It does not name the question that the PDP refused. The rule of 11.23 gives the
same value. Thus a `403` does not show whether a uid or a folder exists. For a route with no rule, it is `unknown`.

For an alert route, 27.19 gives the values.

The member `current_folder` of `conflict` is the current folder of the dashboard. When it differs from the folder of
the page, the conflict comes from a move (10.10).

The extra members of `ceiling_exceeded` are those of 11.24:

| Member | Value |
|---|---|
| `action` | The action whose answer gave the ceiling: `dashboard.read` for a panel or an options query, `source.query` for a preview, for a dry run and for a run query of an alert. |
| `ceiling` | `max_rows` or `max_duration`. |
| `limit` | The effective value that stopped the query: the rows, or the seconds. |

Example: `{"error": {"code": "ceiling_exceeded", "message": "The result is larger than a limit: 1000 rows or 33554432
bytes.", "retryable": false, "action": "dashboard.read", "ceiling": "max_rows", "limit": 1000}}`.

### 6.9 Route table

`N(uid)` is the node `service / folder:<folder of uid> / dashboard:<uid>` of section 11. `A(uid)` is the node `service / folder:<folder of uid> / alert:<uid>` (27.3). `channel:{name}` is the node of a channel. "Use" is the permission of
the operation. "Others" are the other permissions (protocol 5.5). Section 11 gives the exact questions. In mode
`open`, no route asks a question.

| Method | Path | Purpose | Access (11) | Success |
|---|---|---|---|---|
| `GET` | `/api/session` | Mode, subject and limits for the page | none (token in `authzen`) | 200 |
| `GET` | `/api/folders` | List the folders | display questions, `dashboard.read` and `dashboard.write` | 200 |
| `POST` | `/api/folders` | Create a folder | use `dashboard.write` on the service | 201 |
| `PUT` | `/api/folders/{id}` | Rename a folder | use `dashboard.write` on `folder:{id}` | 200 |
| `DELETE` | `/api/folders/{id}` | Delete an empty folder | use `dashboard.write` on `folder:{id}` | 204 |
| `GET` | `/api/dashboards` | List the dashboards | display questions, `dashboard.read` and `dashboard.write` | 200 |
| `POST` | `/api/dashboards` | Create a dashboard | use `dashboard.write` on `folder:f`; others `source.query` on each source of the document | 201 |
| `GET` | `/api/dashboards/{uid}` | Read a dashboard | use `dashboard.read` on `N(uid)` | 200, 304 |
| `PUT` | `/api/dashboards/{uid}` | Save a new version | use `dashboard.write` on `N(uid)`; others `source.query` on each source of the document | 200 |
| `DELETE` | `/api/dashboards/{uid}` | Delete (deletion version) | use `dashboard.write` on `N(uid)` | 200 |
| `GET` | `/api/dashboards/{uid}/history` | List the versions | use `dashboard.read` on `N(uid)` | 200 |
| `GET` | `/api/dashboards/{uid}/history/{n}` | Read one version | use `dashboard.read` on `N(uid)` | 200 |
| `POST` | `/api/dashboards/{uid}/restore` | Restore a version as a new version | use `dashboard.write` on `N(uid)`; others `source.query` on each source of the restored document | 200 |
| `POST` | `/api/dashboards/{uid}/move` | Move to another folder | use `dashboard.write` on `folder:f2`; others `dashboard.write` on `N(uid)` | 200 |
| `POST` | `/api/dashboards/{uid}/panels/{id}/query` | Run the stored query of a panel | use `dashboard.read` on `N(uid)`, with its ceilings | 200 |
| `POST` | `/api/dashboards/{uid}/variables/{name}/options` | Run the options query of a variable | use `dashboard.read` on `N(uid)`, with its ceilings | 200 |
| `POST` | `/api/dashboards/{uid}/annotations/{index}/query` | Run the stored query of an annotation | use `dashboard.read` on `N(uid)`, with its ceilings | 200 |
| `GET` | `/api/sources` | List the sources for the editor | display questions, `source.query` | 200 |
| `POST` | `/api/sources/{id}/preview` | Run a draft panel or draft variable | use `source.query` on `source:{id}`, with its ceilings; others `dashboard.write` on `N(uid)`, or on `folder:f` for a new dashboard | 200 |
| `GET` | `/api/alerts` | List the alerts with their state (30.4) | display questions, `alert.read`, `alert.write` and `alert.control` (27.14) | 200 |
| `POST` | `/api/alerts` | Create an alert (30.5) | use `alert.write` on `folder:f`; others `source.query` on each source and `channel.notify` on each channel of the document | 201 |
| `GET` | `/api/alerts/{uid}` | Read an alert and its state (30.6) | use `alert.read` on `A(uid)` | 200 |
| `PUT` | `/api/alerts/{uid}` | Save a new version (30.7) | use `alert.write` on `A(uid)`; others `source.query` on each source and `channel.notify` on each channel of the document | 200 |
| `DELETE` | `/api/alerts/{uid}` | Delete (deletion version) (30.7) | use `alert.write` on `A(uid)` | 200 |
| `GET` | `/api/alerts/{uid}/history` | List the versions (30.8) | use `alert.read` on `A(uid)` | 200 |
| `GET` | `/api/alerts/{uid}/history/{n}` | Read one version (30.8) | use `alert.read` on `A(uid)` | 200 |
| `POST` | `/api/alerts/{uid}/restore` | Restore a version as a new version (30.7) | use `alert.write` on `A(uid)`; others `alert.read` on `A(uid)`, and `source.query` and `channel.notify` on each source and channel of the restored document | 200 |
| `POST` | `/api/alerts/{uid}/move` | Move to another folder (30.7) | use `alert.write` on `folder:f2`; others `alert.write` on `A(uid)` | 200 |
| `POST` | `/api/alerts/{uid}/control` | Enable or disable (30.9) | use `alert.control` on `A(uid)` | 200 |
| `POST` | `/api/alerts/validate` | Check a draft (30.11) | use `alert.write` on `A(uid)`, or on `folder:f` for a new alert | 200 |
| `POST` | `/api/alerts/dry-run` | Run a draft once (30.12) | use `alert.write` on `A(uid)`, or on `folder:f` for a new alert; others `source.query` on each source of the draft, with its ceilings | 200 |
| `POST` | `/api/alerts/run-query` | Run the query of a draft and give the raw result (30.12a) | use `alert.write` on `A(uid)`, or on `folder:f` for a new alert; others `source.query` on the source of the query, with its ceilings | 200 |
| `GET` | `/api/alerts/{uid}/values` | Read the stored values and the state spans (30.14) | use `alert.read` on `A(uid)` | 200 |
| `GET` | `/api/alerts/{uid}/runs` | Read the run log (30.14) | use `alert.read` on `A(uid)` | 200 |
| `GET` | `/api/alert-values` | Read the merged chart of the alerts of one folder (30.14) | display questions, `alert.read` (27.14) | 200 |
| `GET` | `/api/incidents` | List the incidents (30.15) | display questions, `alert.read` (27.14) | 200 |
| `GET` | `/api/incidents/{id}` | Read one incident and its messages (30.15) | use `alert.read` on `A(u)`, u the alert of the incident; display questions, `channel.notify` (27.11) | 200 |
| `GET` | `/api/silences` | List the silences (30.16) | display questions, `alert.read` (27.14) | 200 |
| `POST` | `/api/silences` | Create a silence (30.16) | use `alert.control` on `A(uid)`, or on `folder:f` for a silence of a folder | 201 |
| `DELETE` | `/api/silences/{id}` | Cancel a silence (30.16) | use `alert.control` on the node of its scope: `A(u)` or `folder:f` | 200 |
| `GET` | `/api/channels` | List the channels (30.17) | display questions, `channel.notify`, and `alert.channel.write` for `writable` (27.14) | 200 |
| `GET` | `/api/channels/{name}/sends` | List the last sends of a channel (30.17) | use `channel.notify` on `channel:{name}`; display questions, `alert.read` (27.12) | 200 |
| `POST` | `/api/channels/{name}/test` | Send a test message (30.17) | use `channel.notify` on `channel:{name}` | 200 |
| `GET` | `/api/channels/{name}/targets` | List the places where a bot can send: Discord channels, or Telegram chats (30.17) | use `alert.channel.write` on `channel:{name}` | 200 |
| `GET` | `/api/channels/{name}/targets/find` | Find one Telegram chat by `@name` or id (30.17) | use `alert.channel.write` on `channel:{name}` | 200 |
| `GET` | `/.well-known/procurauth/actions` | Action document | none, no token (protocol 5.1) | 200 |
| `GET` | `/.well-known/procurauth/resources` | Options route | the questions of protocol 5.6 | 200 |
| `GET` | `/` | List page (shell) | none (token in `authzen`) | 200 |
| `GET` | `/d/{uid}` and `/d/{uid}/{slug}` | Dashboard page (shell) | none (token in `authzen`) | 200 |
| `GET` | `/alerts` | Alerts page (shell) | none (token in `authzen`) | 200 |
| `GET` | `/static/{build-hash}/{path}` | Embedded static file | none (token in `authzen`) | 200 |

In mode `open`, the two `/.well-known/procurauth/` routes answer `404 not_found` (11). Another path under `api/`,
`static/` or `.well-known/` answers the JSON error `404 not_found`. Each other path of the main listener answers the
shell with the status 404 (6.25).

The paths `/api/alerts`, `/api/incidents`, `/api/silences` and `/api/channels`, and the paths below them, exist only with `alerting.enabled = true`. Else each such path answers `404 alerting_disabled` (30.19). The page `/alerts` always exists (30a.2).

An unknown uid follows the rule of section 11. In mode `authzen`, Hune asks `dashboard.read` on the service: `false`
gives `403 forbidden` and `true` gives `404 not_found`. This `403` has the status, the headers and the body of the
`403` for a uid that exists (11.23). In mode `open`, an unknown uid gives `404 not_found`.

In mode `authzen`, Hune asks this question at each request, with no kept answer (11.27). On a write route, the other
permissions of the route that name only items that exist come first, as for a uid that exists.

The write routes are: `POST`, `PUT` and `DELETE` of folders and dashboards, `restore`, `move` and `preview`. The `POST`, `PUT` and `DELETE` routes of alerts, silences and channels are write routes too, validate, dry run and run query included (30.3). The query,
options and annotation routes use `POST`, but they are reads. The check for a read-only store (6.28, rule 6) does not apply to them.

### 6.10 Session

`GET /api/session` gives the values that the page needs at start. It asks the PDP nothing. In mode `authzen` it needs a
valid identity token (11). The page calls it one time at load (9.6).

```json
{
  "mode": "authzen",
  "subject": "user:alice",
  "editing": true,
  "read_only": false,
  "backend": "volume",
  "query_inspect": false,
  "repeat_limits": { "panel": 24, "section": 12, "dashboard": 120 },
  "transform_max_cells": 10000000,
  "list_filters_min_dashboards": 6,
  "geomap": null,
  "alerting": { "enabled": false },
  "version": "0.11.0",
  "build": "3f2a9c1e5b7d4a60",
  "refresh_choices": ["10s", "30s", "1m", "5m", "15m", "30m", "1h", "2h", "1d"],
  "limits": {
    "document_bytes": 4194304,
    "sql_bytes": 262144,
    "variable_values": 10000,
    "value_bytes": 1024,
    "max_data_points": 10000,
    "query_body_bytes": 262144
  }
}
```

| Member | Value |
|---|---|
| `mode` | `open` or `authzen`, the value of `access.mode`. |
| `subject` | The `sub` of the identity token in mode `authzen`. The text `-` in mode `open`. |
| `editing` | The opposite of `read_only`. The member stays for the page, and a later version removes it. It does not give the grants of the subject: the `access` objects do (6.11, 6.12, 6.14). |
| `read_only` | Boolean. The value of `storage.read_only` (13.10). With `true`, the store accepts no write of a dashboard, of a folder or of an alert, and the page shows no edit control (9.7). The value is public. |
| `backend` | The kind of the one store: `volume` or `postgres` (13.10). The value is public. |
| `query_inspect` | Boolean. The value of `server.query_inspect`. The page shows the menu item Inspect only when it is `true` (9.11). |
| `repeat_limits` | An object with three integers: `panel`, `section` and `dashboard`. They are the values of `server.repeat_max_per_panel`, `server.repeat_max_per_section` and `server.repeat_max_per_dashboard` (13.8). The page checks the copies of a repeat with them (9.8c). The object has no other member. The server never trusts the page: it applies its own limits of 8.8 to each query. |
| `transform_max_cells` | Integer, 1 to 100000000. The value of `server.transform_max_cells` (13.8). The page checks the cells of a step of a transform with it (`MAX_TRANSFORM_CELLS` of 4.35, 9.21a, rule 13). The page keeps no copy of the number. A session with no such member, or with a value that is not a positive integer, makes each step that makes cells fail with an error (fail closed). |
| `list_filters_min_dashboards` | Integer, 0 to 1000. The value of `server.list_filters_min_dashboards` (13.8). The list page shows the sort control and the tag filter only when the user sees more dashboards than this number (9.7). The page keeps no copy of the number. A session with no such member, or with a value that is not a non-negative integer, makes the page show the filters (it never hides a control because of a bad value). |
| `geomap` | `null` when the configuration has no block `geomap` (13.12c). Else an object with three members: `tile_url` (the text of `geomap.tile_url`), `attribution` and `max_zoom` (an integer from 0 to 22). The object has no other member. The values are public. The page checks `tile_url` again with the grammar of 13.13, and a value that fails gives no tile source (9.19i). The answer is the same in the modes `open` and `authzen`, and it holds no token. |
| `alerting` | An object. `enabled` is the value of `alerting.enabled`. With `true`, the object has the members of 30.18. With `false`, it has the member `enabled` only. |
| `version` | The version of the binary. |
| `build` | The build hash of 9.3. |
| `refresh_choices` | The refresh values that the page offers (9.9). |
| `limits` | Constants: the document and SQL limits of 4.35, the value limits of 7.7, the range of 7.4 and the body limit of 6.27. The example shows example values. The editor checks sizes before it sends a request. |

Errors: `401 unauthenticated`.

### 6.11 Folders

`GET /api/folders` lists the folders, in byte order of the id. It has no pagination: the folder limit `MAX_FOLDERS`
of 5.7 bounds the list.

```json
{ "access": { "create": true },
  "root": { "access": { "write": true }, "read_only": false },
  "items": [ { "id": "general", "title": "General", "access": { "write": true }, "read_only": false },
             { "id": "transit", "title": "Transit desk", "access": { "write": false }, "read_only": false } ] }
```

| Member | Value |
|---|---|
| `access.create` | At the top level. `true` when the subject can create a folder: the display answer for `dashboard.write` on the service (11.25). |
| `items[].access.write` | On each folder. `true` when the subject can write in this folder: the display answer for `dashboard.write` on the folder (11.25). It is `false` with `storage.read_only = true`, with no question to the PDP. |
| `items[].read_only` | The value of `storage.read_only` (5.42). The page shows a lock and no edit control when it is `true`. |
| `root` | The place for the dashboards without a folder. It is not a folder: it is not in `items`, and it has no id and no title. `root.access.write` is `true` when the subject can create a dashboard without a folder in the store: the display answer for `dashboard.write` on the node `_root` (11.25). `root.read_only` is the value of `storage.read_only`. |

In mode `authzen`, the list holds only the folders that the display filter keeps (11.25). In mode `open`, the list
holds every folder. In mode `open`, `access.create` is `true`, `access.write` is `true` for each folder, unless `storage.read_only` is `true`: then it is `false`.

`POST /api/folders` creates a folder in the store. The body is `{"id": "transit", "title": "Transit desk"}`. The id rule is in 4.3
and the title rule in 4.41. The answer is `201` with the body `{"id", "title"}`. An id that exists gives `409 already_exists` (5.42).

`PUT /api/folders/{id}` renames a folder. The body is `{"title": "Transit desk"}`. The answer is `200` with the body
`{"id", "title"}`. A rename has no version check: the last rename wins. It changes no dashboard and no etag.

`DELETE /api/folders/{id}` deletes an empty folder. It has no body. The answer is `204`. A folder that holds a dashboard or an alert (22.16)
gives `409 folder_not_empty`.

Errors of the folder routes: `400 bad_request`, `401 unauthenticated`, `403 forbidden`,
`403 read_only_store`, `403 cross_site_request`, `404 not_found`, `409 already_exists`, `409 folder_not_empty`, `413 payload_too_large`,
`415 unsupported_media_type`, `503 pdp_unavailable`, `503 storage_unavailable`, `507 storage_full`.

### 6.12 List of dashboards

`GET /api/dashboards` lists the dashboards. The member `folder` of an item is the folder id, or `null` for a dashboard without a folder. This holds for each route that gives the folder of a dashboard: 6.13 to 6.15, 6.17 and 6.19, and the member `current_folder` of 6.8. The query parameters are:

| Parameter | Rule |
|---|---|
| `folder` | Optional. A folder id. The list holds only the dashboards of this folder. An unknown folder gives an empty list. The value empty (`?folder=`) selects the dashboards without a folder. |
| `q` | Optional, 1 to 100 bytes. The list holds the dashboards whose title or uid holds this text. The comparison folds ASCII letters to lower case. |
| `tag` | Optional, 1 to 64 bytes. The list holds only the dashboards that have this tag. The comparison is exact, byte for byte. An invalid entry never matches. |
| `limit`, `after` | The pagination of 6.24. |

```json
{
  "items": [
    { "uid": "nodes", "folder": "transit", "title": "Nodes", "tags": ["chain"],
      "etag": "1b4f0e9870cf6b5e3a5b8c2d6e7f8a9b0c1d2e3f4a5b6c7d8e9f0a1b2c3d4e5f", "version": 12,
      "updated_at": "2026-11-09T10:15:03.120Z", "updated_by": "-", "state": "valid", "access": { "write": true, "history": true, "export": true },
      "read_only": false },
    { "uid": "broken", "folder": "transit", "title": "broken", "tags": [],
      "etag": "7d1a9c3e5b2f4d6a8c0e1f3b5d7a9c2e4f6b8d0a1c3e5f7b9d2a4c6e8f0b1d3a", "version": 3,
      "updated_at": "2026-11-08T17:02:44.000Z", "updated_by": "external", "state": "invalid",
      "errors": [ { "pointer": "/sections/0/panels/2/type", "code": "bad_format",
                    "message": "type must be a panel type of 4.13; value heatmap", "line": null, "column": null } ],
      "access": { "write": false, "history": true, "export": true }, "read_only": false }
  ],
  "next": null
}
```

- `read_only` is the value of `storage.read_only` (5.42). With `true`, `access.write` is `false` with no question to the PDP.
- `stale` is present when the dashboard shows its last valid state, because its file in a volume is not valid now (5.44). Its value is `file_invalid`. It never holds a path or a message of the parser. Each subject that can read the dashboard gets it. Only a row of the PostgreSQL store gives the state `invalid`.
- `state` is `valid`, or `invalid` when the stored bytes break section 4 (5.8, item 5). An `invalid` item has the uid
  as its `title` and an empty `tags` list. Its member `errors` has 20 items at most, in the form of 4.37. Hune does
  not serve this document: `GET` gives `422 stored_document_invalid`, and `GET` with `download=true` gives its stored
  bytes (6.14). A save with `If-Match` equal to its `etag` can replace it (4.39).
- `version` is the number of the head version (5.2). It is 0 when the uid has no version in the history, for example a
  file that came with `git pull` on a volume.
- `updated_by` is the subject of the last version, `-` in mode `open`, or `external` for a change from outside (5.2).
- `access` is on each dashboard, with three members: `write`, `history` and `export`.
  `access.write` is the `access.write` of its folder (11.25). In mode `open`, it is `true` for each dashboard,
  unless `storage.read_only` is `true`.
- `access.history` is `true` when `server.history` is `true`. In mode
  `authzen`, the display answer for `dashboard.history` MUST be `true` too (11.25). It is `false` with `storage.read_only = true`,
  with no question to the PDP.
- `access.export` is `true` when `server.export` is `true`. In mode `authzen`, the display answer for
  `dashboard.export` MUST be `true` too. The page shows the History entry only when `access.history` is `true`. It shows
  the Export entry only when `access.export` is `true` (9.8, 9.11).
- `tag` is for the dashboard links of the kind `dashboards` (4.5a, 9.8a). It works with `folder` and `q`: a dashboard MUST pass all the parameters of the request. The route applies `tag` before the pagination of 6.24 and before the display filter of 11.25. The parameter occurs one time. A dashboard link with more than one tag sends the first tag. The page tests the other tags in the member `tags` of each item.

### 6.13 Create a dashboard

`POST /api/dashboards` creates a dashboard. The headers `Content-Type` and `Idempotency-Key` are necessary.

```json
{ "folder": "transit", "message": "First version", "document": { "format_version": 3, "uid": "q7k2m9x4b1c8dz" } }
```

The example cuts the document. The body members are:

| Member | Rule |
|---|---|
| `folder` | Necessary. A folder that exists, or `null` for a dashboard without a folder. A body with no member `folder` gives `400 bad_request`: there is no default. With `storage.read_only = true`, a create gives `403 read_only_store` (11.35). |
| `message` | Optional. 0 to 500 Unicode characters (`MAX_MESSAGE_CHARS`, 5.7), no control character. |
| `document` | Necessary. A document of section 4, checked by 4.36 from its own bytes (6.2). Its member `uid` is the uid of the new dashboard. |

A uid that the store holds, also as the uid of a deleted dashboard, gives `409 already_exists` (5.4). The subcommand
`restore` brings a deleted dashboard back (5.40). The answer is `201`, with `ETag` and
`Location: dashboards/<uid>` (6.4):

```json
{ "uid": "q7k2m9x4b1c8dz", "folder": "transit", "etag": "c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00",
  "version": 1, "saved_at": "2026-11-09T10:15:03.120Z", "saved_by": "-", "noop": false, "warnings": [] }
```

The member `warnings` lists the warnings of 7.18 as `{pointer, message}`. A warning never stops a write. The
list holds at most `MAX_WARNINGS` items (4.35). When the checks find more warnings, the last item is
`{"pointer": "", "message": "the list stops here; it has 200 warnings at most"}`. The answer of 6.15 and of
`validate_only` has the same cap. 7.18 gives the rules of the two lists.

Errors: `400 bad_request`, `401 unauthenticated`, `403 forbidden`, `403 read_only_store`, `403 cross_site_request`,
`404 not_found` (folder), `409 already_exists`, `413 payload_too_large`, `415 unsupported_media_type`,
`422 invalid_document`, `422 idempotency_key_reused`, `428 precondition_required`, `503 pdp_unavailable`,
`503 storage_unavailable`, `507 storage_full`.

### 6.14 Read a dashboard

`GET /api/dashboards/{uid}` gives the current document and its metadata, with the header `ETag`:

```json
{ "uid": "nodes", "folder": "transit", "etag": "1b4f0e9870cf6b5e3a5b8c2d6e7f8a9b0c1d2e3f4a5b6c7d8e9f0a1b2c3d4e5f",
  "version": 12, "updated_at": "2026-11-09T10:15:03.120Z", "updated_by": "user:bob", "access": { "write": true, "history": true, "export": true },
  "read_only": false,
  "document": { "format_version": 3, "uid": "nodes" },
  "names": { "panels": { "3": [["env", "host"], []] }, "variables": { "host": ["env"] }, "annotations": [["env"]] } }
```

- `access.write` is the display answer for `dashboard.write` on `N(uid)` (11.25). In mode `open`, it is `true`,
  unless `storage.read_only` is `true`: then it is `false`, with no question to the PDP.
  `access.history` and `access.export` are the members of 6.12, with the same rules.
- `download=true` needs the export right. With `server.export` equal to `false`, the route gives `403 export_disabled`.
  It does this before it reads anything and before any PDP question. Thus the answer is the same for a uid that exists
  and for one that does not.
- In mode `authzen`, a download asks `dashboard.read` first. Then it asks `dashboard.export` on `N(uid)`. A `false`
  answer gives `403 forbidden` with the member `action` equal to `dashboard.export`.
- The export rule holds for an `invalid` entry too. A request with no `download` is not concerned.
- `read_only` is the member of 6.12. The page opens the editor read-only when `read_only` is `true`.
- `stale` is the member of 6.12. It is present only when the dashboard shows its last valid state (5.44).
- The member `document` is the document as a JSON value. Its member order is the canonical order, but the bytes of
  this answer are not the canonical bytes. The answer has no layout: no indentation and no white space outside a string.
  The page parses the JSON, so it reads the same document. The example above shows the layout for the reader only.
- The member `document` has no SQL text when the subject has neither `dashboard.write` nor `dashboard.view_query`. It has no member `sql` at any depth. This holds for
  `data.query`, `data.extra_queries`, a `lookup`, a variable of the kind `query` and an annotation. Each other member
  stays. The page needs no query text, because the server runs the saved queries by name. The right to see the SQL is the
  right to write, or the right `dashboard.view_query` (11.21).
- This rule does not depend on `server.query_inspect`. That key controls only the expanded `sql` of the answers of
  the queries (6.20). The answer keeps the member `etag` of the document, because the queries of the page name the
  document by it (7.15). The export (`download=true`) and the history are two other rights, and they give the SQL.
  The case B608 checks the rule.
- The member `names` gives the variable names that each saved query names. The page uses it to find the dependencies of
  the variables and the panels (9.10). The page does not scan a query text. The rules of `names` follow.
- The member `names` is an object with three members: `panels`, `variables` and `annotations`. The three members are
  always present, and the object has no other member.
- `names.panels` is an object. Each key is the id of a panel that has `data.query`, as a decimal text. A text panel
  and a panel with `data.reuse` have no key.
- Each value of `names.panels` is an array with one array of names for each query of the panel. The order is the order
  of 4.15a: `data.query` first, then each item of `data.extra_queries`. The array has 1 to 8 items. A query with
  `hide` equal to `true` has its array too.
- The array of a query with a lookup (4.25b) holds the names of its text and of the text of its lookup. The names of
  the query come first, then the other names of the lookup. Thus a change of a variable that only the lookup names marks the
  slot of the query (9.8d, rule 5). The name `__keys` is not a variable, so no array holds it.
- `names.variables` is an object. Each key is the name of a variable of the kind `query`. Each value is the array of
  names of its SQL. A variable of the kind `custom` or `text` has no key.
- `names.annotations` is an array with one array of names for each annotation, in the order of the document. An
  annotation with `enabled` equal to `false` has its array too.
- An array of names has 0 to 64 distinct texts, in the order of their first use. Each text is the name of a variable of
  the document. The array has no macro name and no name that no variable has. The array of a `query` variable does not
  have the name of this variable.
- A query can have `$__adhocFilters` (7.10a) on the source of an `adhoc` variable. Then its array has the name of this
  variable, at the place of the macro. The page then runs the query again after each change of the filters (9.10a). An
  `adhoc` variable has no key in `names.variables`.
- The server makes `names` with the dependency scan of 7.19. It reads the SQL text of the query (4.16) and keeps the
  names of the variables of the document. It applies no format check and no dialect, so a name that the run does not
  need can be in an array. An array never misses a name that a run of the query needs.
- The member `names` is a pure function of the document. The server runs no query, opens no source and keeps no
  cache for it. `names` is not in the document, not in the canonical bytes and not in the etag. The cap of 4.35 on
  the queries of a document (400) and on the variables (64) limits its size.
- The route, the rights and the errors of this section do not change. A page must treat an absent `names` and a `names` that breaks these rules as an
  error of the answer (9.10).
- The member `adhoc` is present only when the document has an `adhoc` variable (4.10c). It is an object with one member
  for each such variable. The value is the array of its permitted keys, in the order of the document. A permitted key is
  an item of `keys` that the list `clickhouse "<id>".adhoc_columns` of its source holds now. A source with no list gives
  an empty array.
- The page offers the permitted keys only (9.10a). The member `adhoc` comes after `names`. It is not in the etag,
  because the configuration can change.
- A request with `If-None-Match` equal to the current etag gets `304` with no body.
- The query parameter `download=true` gives the stored bytes of the document, with the `ETag` of these bytes. The store
  reads them one time. A document of the current format has the canonical bytes (4.38). A document of an older format
  has its stored bytes and its stored etag (4.42, item 6). The answer has no `names`.
- The answer of `download=true` has `Content-Type: application/json`, `Content-Disposition: attachment;
  filename="<uid>.json"` and `ETag`. The export of 10.12 uses it.
- The plain `GET` of a document of an older format gives the document in the current format (4.42). The member `etag`
  and the header `ETag` stay the stored etag. A save with `If-Match` equal to this etag applies, and it writes the
  current format.
- For an `invalid` entry (6.12), `download=true` gives the stored bytes, with the `ETag` of these bytes (4.39). The
  plain `GET` gives `422 stored_document_invalid`. Thus a person can read the bytes and replace them (9.7, 10.12).

Errors: `400 bad_request`, `401 unauthenticated`, `403 forbidden`, `404 not_found`, `422 stored_document_invalid`,
`503 pdp_unavailable`.

### 6.15 Save a new version

`PUT /api/dashboards/{uid}` saves a new version of the document. The headers `Content-Type`, `If-Match` and
`Idempotency-Key` are necessary. The body is `{"message": "Fix the Score query", "document": {...}}`, with the rules of
6.13 for `message` and `document`. The member `uid` of the document MUST equal `{uid}`: else the save gives
`422 invalid_document` with the pointer `/uid`. A save does not change the folder (6.19).

Hune does these steps in this order:

1. It does the checks of 6.28.
2. It asks the access questions (11). In mode `authzen`, a pre-pass reads the sources from the bytes of the document
   first (11.21). In mode `open`, this step asks nothing.
3. It checks the document with 4.36 and 7.18, in `spawn_blocking` (6.27). It lists every error, not only the first,
   up to `MAX_ERRORS` (4.35). In mode `authzen`, each source of the valid document must be in the questions of step
   2 (11.21). Else the answer is `500`, and Hune writes nothing.
4. Under the per-uid lock, or in one transaction (5.5), it finds the `save_id` when the history holds it (6.6).
5. It compares `If-Match` with the current etag, and the folder of the access decision with the current folder (5.5,
   rule 2). A difference gives `409 conflict`. After a folder difference, the server reads the uid from the store and
   updates its catalog entry, as 7.15 does. Thus the next save can pass.
6. When the new canonical bytes equal the current bytes, it writes nothing. It answers `200` with `noop: true` and
   the current etag and version.
7. Else it writes the version and the document (5.14, 5.27), and answers `200`.

The answer has the shape of the answer of 6.13, with `ETag`, and the status `200`.

The query parameter `validate_only=true` on `PUT /api/dashboards/{uid}` and on `POST /api/dashboards` runs steps 1 to 3
only. It asks only the use question of 6.9, not the `source.query` questions. It needs no `If-Match` and no
`Idempotency-Key`, and it writes nothing. A valid document gives `200`:

```json
{ "valid": true, "etag": "c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00",
  "canonical": "{\n  \"format_version\": 3,\n  \"uid\": \"nodes\"\n}\n", "warnings": [] }
```

The member `canonical` is the canonical text of the document (4.38), and `etag` is its SHA-256 (4.39). The cut text of
the example is not a valid document. The JSON tab (10.4) and the conflict screen (10.10) use this answer. A document
that is not valid gives `422 invalid_document`.

Errors: the errors of 6.13, and `404 not_found`, `409 conflict`.

### 6.16 Delete a dashboard

`DELETE /api/dashboards/{uid}` deletes a dashboard. The headers `If-Match` and `Idempotency-Key` are necessary. The
request has no body. Hune writes a deletion version (5.4) and removes the dashboard from the catalog. The answer is
`200`:

```json
{ "uid": "nodes", "version": 13, "deleted": true, "saved_at": "2026-11-09T11:00:00.000Z", "saved_by": "-" }
```

After a delete, the routes of the uid answer as for an unknown uid (6.9), also a repeated delete (6.6). The store keeps
the history. The subcommand `restore` brings the dashboard back (5.40, 10.13).

Errors: `400 bad_request`, `401 unauthenticated`, `403 forbidden`, `403 read_only_store`, `403 cross_site_request`,
`404 not_found`, `409 conflict`, `422 idempotency_key_reused`, `428 precondition_required`, `503 pdp_unavailable`,
`503 storage_unavailable`, `507 storage_full`.

### 6.17 History

`GET /api/dashboards/{uid}/history` lists the versions of a dashboard, the newest first, with the pagination of 6.24.

```json
{ "items": [ { "version": 12, "kind": "save", "etag": "1b4f0e9870cf6b5e3a5b8c2d6e7f8a9b0c1d2e3f4a5b6c7d8e9f0a1b2c3d4e5f",
               "saved_at": "2026-11-09T10:15:03.120Z", "saved_by": "user:bob", "message": "Fix the Score query",
               "folder": "transit", "size": 48213 } ],
  "next": "djEy" }
```

The example shows a page with one item (`limit=1`). Its `next` is `djEy`, the cursor of the version 12 (6.24).

Order of the checks of both history routes and of the restore (6.18):

1. `server.history` equal to `false` gives `403 history_disabled`. Hune asks no PDP question and reads nothing, so the
   answer is the same for a uid that exists and for one that does not.
2. In mode `authzen`, Hune asks `dashboard.read` on `N(uid)` (11.23). A `false` answer, and an unknown uid, give the same
   `403 forbidden`.
3. A dashboard of a read-only store gives `404 history_unavailable`: a read-only store keeps no history (5.18). A read-only store has `server.history` equal to `false`, so rule 1 stops the request first.
4. In mode `authzen`, Hune asks `dashboard.history` on `N(uid)`. A `false` answer gives `403 forbidden` with the member
   `action` equal to `dashboard.history`.
5. `download=true` on a version needs the history right only. The export right is not for a version, because the
   history page reads the stored text of a version with it. The page shows the button
   "Export this version" only when `access.history` and `access.export` are both `true`.

- `kind` is one of the eight kinds of 5.2: `create`, `save`, `restore`, `move`, `delete`, `import`, `external` and
  `migrate`.
- A uid with a current document and no version in the history gives an empty list (5.4).
- `limit` is 1 to 100 (`MAX_HISTORY_PAGE`, 5.7), and 100 when it is absent (6.24).
- `size` is the size of the canonical bytes. `etag` and `size` are `null` for a deletion version.
- An `external` version without bytes (5.2) has its `etag`: the SHA-256 of the raw bytes of the file that was not
  valid. Its `size` is `null`.
- `message` is the text of the write, or the empty text.

`GET /api/dashboards/{uid}/history/{n}` gives one version. `{n}` is a whole number from 1.

```json
{ "version": 7, "kind": "save", "etag": "5e8d2c1b0a9f8e7d6c5b4a3f2e1d0c9b8a7f6e5d4c3b2a1f0e9d8c7b6a5f4e3d",
  "saved_at": "2026-11-02T09:00:00.000Z", "saved_by": "-", "message": "", "folder": "transit",
  "document": { "format_version": 3, "uid": "nodes" } }
```

- A deletion version has `document: null`.
- An `external` version without bytes also has `document: null`, with its `etag` and `size: null`. The answer is `200`.
- `download=true` gives the stored bytes of the version, with `Content-Disposition: attachment;
  filename="<uid>-v<n>.json"`. For a deletion version and for an `external` version without bytes, it gives
  `404 not_found`: the store holds no bytes for them (5.4).
- A version that no reader of section 4 can read gives `422 stored_document_invalid`. A version of a format above the
  current one, and a version with bytes that are not valid, are examples (4.42). A version of an older format is
  read through the reader chain and shows its upgraded form. The member `etag` and the header `ETag` stay the etag of
  the stored bytes. `download=true` gives its stored bytes (4.42, item 14).

Errors of both routes: `400 bad_request`, `401 unauthenticated`, `403 forbidden`, `403 history_disabled`, `404 not_found`, `404 history_unavailable`,
`422 stored_document_invalid`, `503 pdp_unavailable`, `503 storage_unavailable`. These routes read the store, not the
catalog (5.5, rule 10).

### 6.18 Restore a version

`POST /api/dashboards/{uid}/restore` makes a new version with the document of an earlier version. The headers
`If-Match` (the current etag) and `Idempotency-Key` are necessary. The body is
`{"version": 7, "message": "Back to the version of Monday"}`, with the rule of 6.13 for `message`.

- The checks of 1 to 3 of 6.17 come first. The restore needs the history right and the write right: Hune asks the use question
  `dashboard.write` with `dashboard.history` as another permission (11.21). A `false` answer gives `403`, and Hune
  reads nothing. Then Hune reads the version and validates it in `spawn_blocking` (6.27). Then it asks the others
  and the use, because the others name the sources of the version (11.21).
- This is the one validation of the version. The store gets the valid document (5.4, item 8). Under its lock, the
  store reads only the metadata of the version and the current document. Then it compares `If-Match` and the folder
  (5.5, rule 2): a difference gives `409 conflict`.
- A version that does not exist gives `404 not_found` after the use question (11.23, rule 4).
- The new version has the kind `restore` (5.2). The folder does not change. History is never rewritten.
- A deletion version, or a version whose bytes fail 4.36, gives `422 not_restorable`.
- A version that passes 4.36 and fails 7.18 gives `422 invalid_document`.
- When the restored bytes equal the current bytes, Hune writes nothing and answers `noop: true`.

The answer has the shape of the answer of 6.15. Errors: the errors of 6.15, and `422 not_restorable`.

### 6.19 Move a dashboard

`POST /api/dashboards/{uid}/move` moves a dashboard to another folder, or out of its folder. The headers `If-Match` and `Idempotency-Key`
are necessary. The body is `{"folder": "ops", "message": ""}`, and `message` is optional. The member `folder` is necessary. Its value `null` moves the dashboard to the root of the store: it has then no folder.

- The store writes a version of the kind `move` (5.2). The document bytes and the etag do not change.
- A move to the current folder writes nothing and answers `noop: true`. This holds for a move to `null` of a dashboard that has no folder.
- After a move, `N(uid)` names the new folder, so the grants of the new folder apply (11).

The answer is `200` with `{"uid", "folder", "etag", "version", "saved_at", "saved_by", "noop"}`. Errors: the errors of
6.16, and `404 not_found` for an unknown target folder. A target folder that already holds a file with this uid gives
`409 already_exists` (5.15, `move_to`).

### 6.20 Panel query

`POST /api/dashboards/{uid}/panels/{id}/query` runs the stored query of one panel. `{id}` is the panel id. The viewer
sends no SQL: the server reads the SQL from the catalog (7.2).

```json
{
  "etag": "1b4f0e9870cf6b5e3a5b8c2d6e7f8a9b0c1d2e3f4a5b6c7d8e9f0a1b2c3d4e5f",
  "from_ms": 1794211200000,
  "to_ms": 1794232800000,
  "max_data_points": 1200,
  "variables": {
    "node": { "all": false, "values": ["n7"] },
    "env": { "all": true, "values": [] },
    "min_weight": { "all": false, "values": ["1000"] }
  }
}
```

| Member | Rule |
|---|---|
| `etag` | Necessary. The etag of the document that the page shows (7.15). |
| `from_ms`, `to_ms` | Necessary. The absolute time range (7.3). |
| `max_data_points` | Necessary. A whole number from 1 to 10,000 (7.4). |
| `variables` | Necessary, possibly empty. The values of 7.7. The member of an `adhoc` variable holds its filters (7.7a). |
| `ref` | Optional. The ref of one query of the panel (4.15a). Absent: the first query, `data.query`. The grammar is the grammar of a ref (4.3). |

A panel whose data is `reuse` (section 4) has no query: the request gives `400 bad_request`. A panel of the type `text` has no query either (4.33a). The request gives `400 bad_request`. The message is "This panel has no query." The answer is `200` with the frame of 7.16 for a panel with a query.

The route runs one query for each request. A panel with several queries needs one request for each visible query (9.8d). The page sends `ref` for each of these requests. It sends no `ref` for a panel that has no `extra_queries`, so the request is the request of today.

- `ref` names `data.query` when it equals the `ref` of `data.query`, or `A` when that member is absent. It names an item of `extra_queries` when it equals the `ref` of that item.
- A `ref` that names no query gives `404 not_found` with the message "This panel has no such query.".
- A `ref` that names a hidden query gives `400 bad_request` with the message "This query is hidden.". The request with no `ref` for a panel whose first query is hidden gives the same answer. The server never runs a hidden query. This check comes with the other checks of step 4 of 7.2, so after the question `dashboard.read`.
- A `ref` that breaks the grammar of 4.3, and a `ref` that is not a text, give `400 bad_request` with the pointer `/ref`.
- The query that the `ref` names gives its own `source`, its `format` and its SQL to the steps of 7.2. The members `min_interval`, `time_from`, `time_shift` and `hide_time_override` of `data.query` apply to it (4.15a, rule 4). The body holds `max_data_points` as it did.
- The answer has the member `ref` (text) when the request has one. It has the value of the request. A request with no `ref` gets an answer with no `ref`, so the answer of today does not change. The member `ref` comes before the member `sql`.
- The permission is the same for each query: `dashboard.read` on N(uid) (11.21). The ceilings `max_rows` and `max_duration` apply to each query alone.
- The errors of the request and of the query do not change. A query of a panel that fails does not stop the other requests of the panel. The page shows the other frames (9.8d).

A panel of the type `state_timeline` or `status_history` has the ordinary panel query. The request, the answer and the limits do not change. The frame needs a column of the kind `time` and one value column or more (9.19c). The page draws what the frame holds and does not send a second query.

A panel of the type `heatmap` or `histogram` has the ordinary panel query. The request, the answer and the limits do not change. The server never buckets. A page that needs more rows than `max_result_rows` can bucket in the SQL, as 9.19e and 9.19f say. The page draws what the frame holds and does not send a second query.

The answer has one more optional last member, `sql` (text). The rules of this member:

- `sql` is present only when `server.query_inspect` is `true` and the subject can see the SQL.
- The value is the SQL text that Hune sent to the source after the expansion of 7.2. It holds nothing else: no setting, no header and no connection value.
- An error answer has no `sql`. The route of 6.21 and the preview of a variable have no `sql`.
- In the mode `authzen`, the subject needs `source.query` on S(id) and `dashboard.write` on N(uid) (11.21). S(id) is the source of the query that the request runs (4.15a).
- A subject with only `dashboard.read` gets the frame without `sql`, with the status `200`.
- For a source of the kind `mongodb`, the value is the compact Extended JSON text of the expanded tree (7.35, step 7). It holds no member that Hune adds to the command.
- For a source of the kind `kafka`, the value is the compact JSON text of the expanded tree T1 (7.46, step 7).
- For a source of the kind `prometheus`, the value is the final PromQL text of 7.55.
- For a source of the kind `redis`, the value is the compact JSON text of the expanded tree T1 (7.87, step 7).
- Hune never writes `sql` to a log, a span or a metric.

A query with a lookup (4.25b) runs with the steps of 7.93. The request does not change, and the page sends no key. This is the one exception to the rule of one query for each request: the request runs the query and its lookup.

- The answer is one frame (7.95). It has the member `lookup` when the lookup ran. The members come in this order: the members of the frame, `lookup`, `ref`, then `sql`.
- Inspect: the member `sql` stays the text of the query. The member `lookup` holds `sql`, the final text of the lookup, when the subject has `source.query` on its source too (7.97, 11.21).
- Each error of the query has the member `part` (6.8, 7.97). The errors of the query also include `422 lookup_invalid`, and `422 query_limit` with `limit` = `lookup_max_keys`.

Errors of the request: `400 bad_request`, `401 unauthenticated`, `403 forbidden`, `403 cross_site_request`,
`404 not_found`, `409 dashboard_changed`, `413 payload_too_large`, `415 unsupported_media_type`,
`422 invalid_time_range`, `422 variable_value_refused`, `422 stored_document_invalid`, `503 pdp_unavailable`,
`503 storage_unavailable` (the store read of 7.15).

Errors of the query: `403 ceiling_exceeded`, `422 sql_invalid`, `422 sql_too_large`, `422 query_limit`,
`422 query_memory_limit`, `422 query_error`, `502 source_access_denied`, `502 source_misconfigured`,
`502 source_bad_response`, `503 source_unavailable`, `503 source_busy`, `504 query_timeout`.

### 6.21 Variable options

`POST /api/dashboards/{uid}/variables/{name}/options` runs the options query of one variable of the kind `query`.

```json
{ "etag": "1b4f0e9870cf6b5e3a5b8c2d6e7f8a9b0c1d2e3f4a5b6c7d8e9f0a1b2c3d4e5f",
  "from_ms": 1794211200000, "to_ms": 1794232800000,
  "variables": { "env": { "all": false, "values": ["prod"] } } }
```

The members follow 6.20, without `max_data_points`. A variable of another kind gives `400 bad_request`. The answer is
`200`:

```json
{ "etag": "1b4f0e9870cf6b5e3a5b8c2d6e7f8a9b0c1d2e3f4a5b6c7d8e9f0a1b2c3d4e5f", "query_id": "019a6b3c-6f1e-7d2a-9b4c-1e2f3a4b5c6d",
  "options": [ { "value": "a1", "text": "Node A" }, { "value": "b2", "text": "b2" } ] }
```

7.14 gives the rules of the options. Errors: the errors of 6.20.

The member `allow_custom_value` of the variable (4.8) changes nothing in this route. The options, the caps and the errors are the same for an open and for a closed variable. The member of a parent variable can change the check of the values of the request (7.7).

### 6.21a Annotation query

`POST /api/dashboards/{uid}/annotations/{index}/query` runs the stored query of one annotation (4.5b). `{index}` is the position of the annotation in the array `annotations`, counted from 0. The viewer sends no SQL: the server reads it from the catalog (7.37).

```json
{
  "etag": "1b4f0e9870cf6b5e3a5b8c2d6e7f8a9b0c1d2e3f4a5b6c7d8e9f0a1b2c3d4e5f",
  "from_ms": 1794211200000,
  "to_ms": 1794232800000,
  "variables": { "env": { "all": false, "values": ["prod"] } }
}
```

The members follow 6.21: `etag`, `from_ms`, `to_ms` and `variables` are necessary. The body has no `max_data_points`, and a body that has it gives `400 bad_request`. The range is the range of the dashboard (7.3). The answer is `200`:

```json
{
  "etag": "1b4f0e9870cf6b5e3a5b8c2d6e7f8a9b0c1d2e3f4a5b6c7d8e9f0a1b2c3d4e5f",
  "query_id": "019a6b3c-6f1e-7d2a-9b4c-1e2f3a4b5c6d",
  "rows": 2,
  "annotations": [
    [1794211800000, null, "", "Deploy v1.2", ["prod", "deploy"]],
    [1794214800000, 1794216600000, "Maintenance", "Disk change", []]
  ]
}
```

| Member | Rule |
|---|---|
| `rows` | The number of marks. It equals the length of `annotations`. |
| `annotations` | One array for each row of the result, in the order of the time, then of the row. Each array has 5 items: the time and the end time in milliseconds (the end is `null` for a point), the title, the text and an array of tags. |

- An index that is not a whole number from 0 to 7 gives `404 not_found` with the message "No such annotation.". An index that no annotation has gives the same answer.
- An annotation with `enabled` equal to `false` gives `400 bad_request` with the message "This annotation is disabled.". The server runs no query for it.
- The source of an annotation can have the kind `clickhouse`, `postgres`, `mongodb`, `kafka`, `prometheus`, `mysql` or `redis`. The route, the frame shape, the caps and the access question are the same for each kind (7.37, 7.69). Until the specification adds it, a kind that a later version adds to 8.2 gives `400 bad_request`. The message is "An annotation cannot run on a source of this kind.". The server runs no query for it.
- A source that the configuration does not declare gives `404 not_found`.
- The answer has no member `sql`. The route has no inspect view.
- Hune never writes the title, the text or a tag to a log, a span or a metric (14.7).
- Errors of the request and of the query: the errors of 6.21. A result with more rows than `MAX_ANNOTATION_ROWS` gives `422 query_limit` (7.37). A result that breaks a rule of 7.37 gives `422 annotation_invalid`.

### 6.22 Sources and preview

`GET /api/sources` lists the sources for the editor, in byte order of the id:

```json
{ "items": [ { "id": "prod", "label": "Production", "kind": "clickhouse", "state": "up" } ] }
```

`kind` is `clickhouse`, `postgres`, `mongodb`, `kafka`, `prometheus`, `mysql` or `redis`. `state` is `unknown`, `up`, `down` or `misconfigured` (8.11, 8a.12, 8b.12, 8c.13, 8d.11, 8e.13, 8f.13). In mode `authzen`, the list holds only the sources that
the display filter keeps for `source.query` (11.25). In mode `open`, it holds every source.

`POST /api/sources/{id}/preview` runs a draft panel or the options query of a draft variable. The editor uses it for
SQL that is not saved (10.3).

```json
{
  "uid": "nodes",
  "from_ms": 1794211200000,
  "to_ms": 1794232800000,
  "max_data_points": 1200,
  "dashboard_variables": [ { "name": "env", "kind": "custom" } ],
  "variables": { "env": { "all": false, "values": ["prod"] } },
  "panel": { "id": 4, "type": "table" }
}
```

The example cuts the variable and the panel: a real body holds each member of 4.7 to 4.13.

| Member | Rule |
|---|---|
| `uid` | The uid of a saved dashboard under edit. An unknown uid follows the rule of 6.9. |
| `folder` | The folder of a new dashboard that is not saved yet. An unknown folder follows the rule of 11.23. |
| `from_ms`, `to_ms`, `variables` | As in 6.20. |
| `dashboard_variables` | Necessary. The variables of the draft document (4.7 to 4.11) that the draft panel or variable names, with their parents (7.14). The page sends no other variable, so the body stays within its limit (6.27). The preview ignores the member `placement` (4.7a) of these variables. The items can have any kind of 4.7, `interval` and `constant` included. A `constant` is read from this member and not from the request. The objects keep the member `allow_custom_value` of 4.8 and 4.9, and the preview reads it as the save does (7.7). |
| `panel` | One draft panel of 4.13. Its query names the source `{id}`. |
| `variable` | The name of a variable of `dashboard_variables`, of the kind `query`, whose source is `{id}`. |
| `max_data_points` | Necessary with `panel`. Absent with `variable`. |

- The body holds exactly one of `uid` and `folder`, as 11.21 says. Two or none give `400 bad_request`.
- The body holds exactly one of `panel` and `variable`. Two or none give `400 bad_request`. Hune checks the draft
  with section 4 and 7.18, after the access questions, in `spawn_blocking` (6.27, 11.20). A fault gives `422 invalid_document`, with pointers relative to the body (6.2), for example
  `/panel/data/query/sql/3`. The panel editor removes `/panel` to show them (10.3).
- The access questions name `N(uid)` for a saved dashboard, and `folder:<folder>` for a new one (6.9, 11.21).
- The preview reads the catalog only to find the folder of `uid`. It writes nothing. It uses the engine, the limits and
  the admission of 6.20 (7.2, 8.8).
- With `storage.read_only = true`, a draft of a dashboard or of a folder gives `403 read_only_store`.
- A draft panel of the type `text` has no query. The request gives `400 bad_request`. The message is "This panel has no query." The editor never sends this request (10.3).
- A draft panel with the member `data.extra_queries` gives `400 bad_request` with the message "A preview runs one query.". The editor sends the selected query as `data.query` of the draft panel, with the members of the panel (10.3). The route does not change, and the body keeps its limit of 512 KiB (6.27).
- A draft panel whose `data.query` has a `lookup` (4.25b) is valid, because a lookup is not an extra query. The preview runs the query and its lookup with the steps of 7.93. The use stays `source.query` on S(id), the source of the query.
- `source.query` on the source of the lookup is one more other permission (11.21). The ceilings of both parts are the lower value of each ceiling over the two answers (7.99).

With `panel`, the answer is the frame of 7.16 without `etag`. It can have the member `sql`, with the rules of 6.20. For a `postgres` or a `mysql` source, the frame follows 7.16a or 7.67, and the preview applies 7.16b or 7.68 to the draft. For a source of the kind `mongodb`, `kafka` or `redis`, the frame follows 7.16c and 7.16d, 7.16f or 7.88, in this order.

For a source of the kind `prometheus`, the frame follows 7.57. With `variable`, it is the answer of 6.21 without `etag`.
Errors: the errors of 6.20 without `409 dashboard_changed`, and `403 read_only_store`, `422 invalid_document`.

### 6.23 ProcurAuth routes

`GET /.well-known/procurauth/actions` gives the action document, and `GET /.well-known/procurauth/resources` is the
options route. Section 11 gives their content, their questions and their errors. In mode `open`, both answer
`404 not_found`.

### 6.24 Pagination and list rules

- `GET /api/dashboards` and `GET /api/dashboards/{uid}/history` have pages. 30.13 gives the pages of the alert lists. The other lists give all their items in
  one answer.
- `limit` is a whole number: 1 to 500 for the dashboards, and 1 to 100 for the history (`MAX_HISTORY_PAGE`, 5.7).
  When it is absent, the value is 100. A larger value, or a value that is not a whole number, gives `400 bad_request`.
- `after` is the value of `next` of the previous answer: 1 to 512 characters of `[A-Za-z0-9_-]`. A value that Hune did
  not make gives `400 bad_request`.
- The answer has `items` and `next`. `next` is `null` on the last page.
- A page can hold fewer items than `limit`, also zero. This occurs when the display filter removes items, or when the
  request reaches the bound of PDP questions (11). Only `next: null` marks the end.
- The cursor of the dashboards holds the sort key of the last item that the subject can see. It holds also the count
  of the rows that Hune examined and hid after this item. It never holds the title or the uid of a row that the
  subject cannot read. A page with no visible item keeps the key of its request and adds its rows to the count.
- An item that does not change between two pages occurs exactly one time. An item that changes between two pages
  can occur on a later page or not at all. A row that becomes visible between two pages can be skipped.
- The history cursor is the text `v<version>`, with the number of the last version of the page in decimal, in base64url
  with no padding. Example: `v12` gives `djEy`. The next page holds the versions below this number.
- Order of the dashboards: first the folder id, then the title, then the uid. A dashboard without a folder (folder `null`) comes before each dashboard of a folder. Each comparison is in byte order, and
  the title comparison folds ASCII letters to lower case. Order of the history: version, the newest first.

### 6.25 Page routes and static files

- `GET /`, `GET /d/{uid}`, `GET /d/{uid}/{slug}` and `GET /alerts` answer the shell (9.6) with `200`,
  `Content-Type: text/html; charset=utf-8` and `Cache-Control: no-cache`.
- The shell of `/` and the shell of `/d/{uid}[/{slug}]` differ by their links `modulepreload` only (9.6). The shell with the status 404 has the links of `main.js` only. The shell of `/alerts` has the links of the static closure of `alert/page.js` (30a.2). The four shells have the same headers.
- The `<base href>` of each shell is the relative path `R` from the path of the request to the root `/`. A path with
  one `/` gives `R` = `./`. A path with n `/`, n of 2 or more, gives `../` n − 1 times. The shell with the status 404
  uses the same rule, so it loads its files at each depth. The server counts the `/` of the path that it received.

| Path of the request | `R` | Base in the browser under the prefix `/hune/` |
|---|---|---|
| `/` | `./` | `/hune/` |
| `/alerts` | `./` | `/hune/` |
| `/d/nodes` | `../` | `/hune/` |
| `/d/nodes/node-disk` | `../../` | `/hune/` |
| `/d/nodes/node-disk/` (status 404) | `../../../` | `/hune/` |

- The browser resolves `R` against the address bar (HTML, the `base` element), so the base is the public root of
  Hune, with its prefix. The shell is the same under each prefix. The limit of the request target (6.27) bounds `R`:
  at most 3 bytes for each `/` of the path.
- The page route does not read the store: the page asks the API (9.8). Hune ignores `{slug}`: any text of 1 to 256
  bytes without `/` is accepted.
- Some paths are not under `api/`, `static/` or `.well-known/`, and are not a page route. A `GET` of such a path
  answers the shell with the status `404`. A `{uid}` that breaks the uid rule of 4.3 also gets it. The page then shows "This
  address does not exist." (9.5).
- `GET /static/{build-hash}/{path}` answers an embedded file of 9.2. `{build-hash}` MUST equal the build hash of the
  binary, and `{path}` MUST name an embedded file other than `shell.html`. Else the answer is `404 not_found`.
- A static file has the `Content-Type` of 9.3, `Cache-Control: private, max-age=31536000, immutable` and
  `X-Content-Type-Options: nosniff`. With the value `private`, a shared cache cannot give a file to a client without a token.
- A static file of a text type has `Vary: Accept-Encoding` while `server.compress_static` is `true`. A request that accepts gzip gets the gzip copy with `Content-Encoding: gzip` (9.3). A static answer has no `ETag`, and the server ignores `Range`.
- In mode `authzen`, the pages and the static files need a valid identity token and ask the PDP nothing (11).
- The alerts page `/alerts` (30a.2) is the one other page route. The editor and the history are states of the dashboard page (9.5).

### 6.26 Ops listener routes

| Route | Answer |
|---|---|
| `GET /livez` | `200` with `{"status": "live"}` while the process serves. |
| `GET /readyz` | `200` or `503`, with the JSON body and the rule of 14. |
| `GET /metrics` | `200` with the Prometheus text format 0.0.4 and the metrics of 14. |

The ops listener takes `GET` and `HEAD`: another method gives `405`, and another path gives `404`. It has no path
prefix, no identity token, no PDP question and no cross-site guard. No proxy publishes it (12.6). The subcommand
`health` calls `/livez` (14).

### 6.27 Request size, time and concurrency limits

`DOC_MAX` is the document size limit `MAX_DOCUMENT_BYTES` of 4.35. Section 12.16 has the same values.

| Limit | Value | Result past the limit |
|---|---|---|
| Request line and target | 8 KiB | `414 uri_too_long` |
| Request headers | 100 headers, and 16 KiB for all of them | `431 headers_too_large` |
| Time to read the headers | 10 s | Hune closes the connection. |
| Body of a panel query, an options query or an annotation query | 262,144 bytes (256 KiB) | `413 payload_too_large` |
| Body of a preview | 524,288 bytes (512 KiB) | `413 payload_too_large` |
| Body of a create, a save or the import of one document (10.12) | `server.max_request_bytes`, which is at least `DOC_MAX` + 65,536 | `413 payload_too_large` |
| Body of an alert create, save, validate, dry run or run query (30.21) | `server.max_request_bytes` | `413 payload_too_large` |
| Body of a restore, a move or a folder route | 16,384 bytes (16 KiB) | `413 payload_too_large` |
| Body of an alert restore, move or control, a silence create or a channel test (30.21) | 16,384 bytes (16 KiB) | `413 payload_too_large` |
| Body of a `GET` or a `DELETE` | no body | `400 bad_request` |
| Time to read the body | 30 s | `408 request_timeout`, then Hune closes the connection. |
| JSON depth of a body | 64 | `400 bad_request` |
| Open connections | `server.max_connections` | Hune accepts one more connection, answers `503 server_busy` with `Retry-After: 1`, and closes it (12.16). |
| Bodies in flight of a dashboard create, save or import, and of an alert create, save, validate, dry run or run query (30.20) | `MAX_INFLIGHT_DOC_BODIES` = 8 | `503 server_busy` with `Retry-After: 1` |
| Other bodies in flight | `MAX_INFLIGHT_SMALL_BODIES` = 256 | `503 server_busy` with `Retry-After: 1` |
| Validations of a document that run or wait | `MAX_INFLIGHT_VALIDATIONS` = 4; wait `VALIDATION_WAIT` = 5 s | `503 server_busy` with `Retry-After: 1` |
| Document bodies in flight, and validations, of one subject in mode `authzen` | `MAX_INFLIGHT_PER_SUBJECT` = 2 for each | `503 server_busy` with `Retry-After: 1` |
| Idle time of a kept connection | `server.idle_timeout` | Hune closes the connection. |

- Hune compares `Content-Length` with the limit before it reads the body. For a chunked body, it counts the bytes and
  stops at the first byte past the limit.
- Section 13 stops the start when `server.max_request_bytes` is below `DOC_MAX` + 65,536.
- The limit of a panel query bounds the values of the "All" list of 7.7. A list that does not fit gives `413`, and the
  page shows the error of 9.10.
- A body in flight takes a place from the moment Hune reads its first byte until the work on the body ends. The two
  constants bound the memory of the bodies: at most 8 × `server.max_request_bytes` plus 256 × 512 KiB. They are not
  configuration keys. Example: the ninth save that arrives while 8 saves read their bodies gets `503 server_busy` at once.
- Hune validates a document only in `spawn_blocking`, never on an async worker (3.7). A create, a save, a
  `validate_only` request, a preview, a restore and the plain read of a version (6.17) take a validation permit first. An alert create, save, validate, dry run and run query take one too (30.20).
  No permit within `VALIDATION_WAIT` gives `503 server_busy`.
- A validation keeps its permit and the place of its body until it ends, also when the client closes the connection.
  The validation of a create or of a save also keeps its place while it waits for its permit. Example: 8 heavy saves
  whose clients left still hold the 8 places, and a ninth save gets `503 server_busy` (12.16).
- A restore and the plain read of a version take the permit before the store read, so a request that waits holds no
  version.
- In mode `authzen`, a subject holds at most `MAX_INFLIGHT_PER_SUBJECT` document bodies and as many validations. A
  third gets `503 server_busy` at once (12.16).
- Each call that Hune sends has its own time limit: the store (5), the PDP (11) and the sources (8.9).
- The admission of 8.8 bounds the queries for each source and for each subject. The page sends 6 query requests at
  most at the same time (9.8).
- 30.21 gives the other bounds of the alert routes: the dry runs, the reads of values and runs, and the channel tests.

### 6.28 Order of the steps of a request

Hune does these steps for each request of the main listener, in this order. This order is the reference: 11.20
follows it.

1. It accepts the connection. When `server.max_connections` connections are already open, it answers
   `503 server_busy` and closes the connection.
2. At a stop, `/readyz` answers 503 first. During `SHUTDOWN_DRAIN` = 5 s after that, the listener still accepts and
   serves requests, so that the proxy can remove the instance. Then a request gets `503 server_stopping` (14.13).
3. Limits. It reads the request line and the headers within the limits of 6.27 (`414`, `431`). It matches
   the route from the root `/` (6.1, `404`, `405`) and sets the request id (6.3). It compares `Content-Length` with
   the body limit of the route (`413`). With `alerting.enabled = false`, a path of 30.3 gives `404 alerting_disabled` (30.20).
4. For `POST`, `PUT`, `PATCH` and `DELETE`, it applies the cross-site guard of 12.7 (`403 cross_site_request`). Then
   it checks `Content-Type` (`415`).
5. In mode `authzen`, it checks the identity token (11.8). A failure gives `401 unauthenticated`.
6. For a write route (6.9), a write to a read-only store (`storage.read_only = true`) gives `403 read_only_store` at step 8 (11.35).
7. It takes a place for a body in flight (6.27, `503 server_busy`). In mode `authzen`, a document body first takes
   a place of its subject (12.16). It reads the body within the limit of the route (`413`, `408`), and checks its
   JSON syntax and its shape (`400`). The document of a create, a save or a `validate_only` request stays bytes.
8. The handler finds the objects (uid, folder, panel, version) and asks the PDP questions (11.21). For a create and
   a save, the pre-pass of the sources comes before this lookup (11.23). Then it validates the document, the draft or
   the restored version in `spawn_blocking` (6.27, `422`). Then it does the effect.

The PDP decision comes before the first write to the store and before the first byte to a source. It also comes
before the validation of a document or of a draft (11.20).

30.20 gives the additions for the alert routes.

## 7. Query engine

### 7.1 Place and scope

The query engine is in the crate `hune-core`, which does no I/O (3). It makes the final SQL text from the stored SQL,
the variable values, the time range and `max_data_points`. The server is the only place that makes SQL. The browser of a
viewer never sends SQL. The query routes name a dashboard, a panel or a variable, and the server reads the stored SQL.

The engine makes sure that a value never leaves its literal (7.11). The SQL of a ClickHouse source can also use the query parameters of ClickHouse (`{name:Type}`, 7.6a). Their values go in the URL of the request and never in the SQL text. The ClickHouse account of 8.12 is the real security boundary. The source client of section 8 sends the final SQL and makes the frame of 7.16. The same engine checks the SQL
at save (7.18), and the importer uses it (15).

A source of the kind `postgres` has its own dialect (7.19 to 7.26) and its own account (8a.13). It uses no query parameter of PostgreSQL: the SQL that it sends has no parameter (8a.5).

A source of the kind `mongodb` has no SQL. It has its own query language, a JSON tree with a closed grammar (7.27 to 7.36), and its own account (8b.13). The engine puts each value in the tree as a typed value, and it never writes a value in the text of the query (7.34).

A source of the kind `kafka` has no SQL either. It has its own query language, a JSON tree with a closed grammar (7.38 to 7.47), and its own account (8c.14). A value of a variable becomes a typed operand of a filter, and nothing else (7.45).

A source of the kind `prometheus` has PromQL text (7.50 to 7.59) and a read-only contract of its routes (8d.12). A value of a variable becomes the text of a label matcher, and nothing else (7.53). A source of the kind `redis` has no SQL either. It has its own query language, a JSON tree with a closed grammar (7.80 to 7.89), and its own account (8f.14). A value of a variable becomes a key, or a part of a key, and nothing else (7.87).

### 7.2 Pipeline for one panel query

After the steps 1 to 7 of 6.28, the server does these steps for `POST /api/dashboards/{uid}/panels/{id}/query`:

1. It finds the uid in the catalog (5.8). An unknown uid follows the rule of 6.9.
2. It asks `dashboard.read` on `N(uid)` (11), and keeps the ceilings `max_rows` and `max_duration` of the answer.
3. It compares `etag` with the etag of the catalog (7.15). A difference gives `409 dashboard_changed`.
4. It finds the panel `{id}`. An unknown id gives `404 not_found`. A panel with the data `reuse` gives `400 bad_request`. Then it finds the query that `ref` names, or `data.query` when `ref` is absent. A query that no `ref` names gives `404 not_found`, and a hidden query gives `400 bad_request` (6.20).
5. It finds the source of the query of step 4. A source id that the configuration does not declare gives `404 not_found`. The kind of the source gives the dialect of the next steps (7.19).
6. It checks the time range (7.3) and `max_data_points` (7.4), and computes the interval (7.4).
7. It checks the variable values (7.7).
8. It joins the SQL lines of the query with one LF (U+000A) between two lines. The text has no LF at the end.
9. It reads the text with the lexer (7.5; 7.20 for `postgres`; 7.61 for `mysql`). It checks the query parameters of the stored text (7.6a, run time, step 1).
10. It expands the placeholders and the macros (7.6 to 7.11; 7.21 to 7.24 for `postgres`; 7.62 to 7.64 for `mysql`).
11. It reads the result again with the lexer and checks the property P (7.11).
12. It checks the statement (7.12, 7.25 or 7.65) and the size of the final SQL (7.13). Then it checks the query parameters of the final text and their values (7.6a, run time, steps 3 to 5).
13. It computes the effective limits (8.3). `max_result_rows` is the lower of the source key and `max_rows`.
    `max_execution_time` is the lower of the source key and `max_duration`.
14. It passes the admission of 8.8.
15. It sends the query to the source and makes the frame (8.3, 8.4, 7.16, 8a.5 and 7.16a for `postgres`, 8e.6 and 7.67 for `mysql`). The values of the query parameters go in the URL of the request (7.6a, 8.3).
    15a. For a `postgres` source and the format `time_series`, it applies the rule of 7.16b to the frame. For a `mysql` source, it applies the rule of 7.68.
16. It answers the frame, and writes the log line `query.run` and the metrics (14).

A failure at a step gives the error of that step, and the next steps do not occur. Nothing reaches the source before
step 15.

For a source of the kind `mongodb`, the steps 8 to 12 are the steps of 7.35. The step 15 follows 8b.5, and the frame follows 7.16c. The step 15a does not exist for this kind (7.16d). The errors of 7.35 are `422 sql_invalid`, `422 variable_value_refused` and `422 sql_too_large`.

For a source of the kind `kafka`, the steps 8 to 12 are the steps of 7.46. The step 15 follows 8c.6, and the frame follows 7.16f. The step 15a does not exist for this kind (7.16f). The errors of 7.46 are `422 sql_invalid` and `422 variable_value_refused`.

For a source of the kind `mysql`, the steps 8 to 12 use the rules of 7.61 to 7.65. The step 15 follows 8e.6, the frame follows 7.67, and the step 15a follows 7.68.

For a source of the kind `prometheus`, the step 6 computes the interval of 7.51. The steps 8 to 12 are the steps of 7.55. The step 15 follows 8d.5 and 8d.6, and the frame follows 7.57. The step 15a does not exist for this kind. The errors of 7.55 are `422 sql_invalid`, `422 variable_value_refused` and `422 sql_too_large`.

For a source of the kind `redis`, the steps 8 to 12 are the steps of 7.87. The step 15 follows 8f.6, and the frame follows 7.88. The step 15a does not exist for this kind (7.88). The errors of 7.87 are `422 sql_invalid` and `422 variable_value_refused`.

A query with a lookup (4.25b) follows the steps of 7.93. They include these steps for the query, then the steps of the lookup and of the join.

### 7.3 Time model

- The browser changes the relative times of the time picker (9.9) into absolute epoch milliseconds. It does this one
  time for each refresh, for all the panels of the page. The server receives only absolute values.
- `from_ms` and `to_ms` are JSON integers with `0 <= from_ms < to_ms <= 4294967295999`. Another value gives
  `422 invalid_time_range`. The upper bound is the last millisecond of the ClickHouse type `DateTime`.
- The server never reads its clock to compute a time range. Thus two instances give the same SQL for the same request. An alert run, an alert dry run and a run query are the exception. The server takes the start time of the run as `to_ms` (23.5, 24.2).
- The dashboard member `timezone` (`browser` or `utc`, 4.6) changes only the display and the date math of the
  browser. The macros use absolute Unix seconds, so the time zone of the browser never changes a filter.
- The macros `$__dateFilter`, `$__dateTimeFilter` and `$__dt` print calendar dates. They use the UTC date of `from_ms` and of
  `to_ms`, whatever the member `timezone` says. The ClickHouse plugin of Grafana 12.4.2 does the same. It gets epoch
  milliseconds only, and it prints the date in UTC. A check on Grafana 12.4.2 gave `toDate('2026-11-09')` for a range
  that starts at 2026-11-09T23:00:00Z.

Example: the range "Last 6 hours", computed at 2026-11-09T14:00:00.000Z, gives `from_ms = 1794211200000` and
`to_ms = 1794232800000`.

### 7.4 Interval rule

The interval rule restates the rule of Grafana `calculateInterval` and `roundInterval`:

- `D` is `max_data_points` of the request. The browser sends the panel member `max_data_points` when the document
  gives it. Else it sends the inner width of the panel frame in CSS pixels, rounded, as Grafana does (9.8). `D` is a
  whole number from 1 to 10,000. Another value gives `400 bad_request`. For an alert query, `D` is its member `max_data_points` (23.6).
- `L` is the panel member `min_interval` in milliseconds (4.15). For a query that is an item of `extra_queries`, `L` comes from `min_interval` of `data.query` (4.15a, rule 4). When it is `null`, `L` is 1. Grafana also takes the
  "Min interval" of its data source (`jsonData.timeInterval`) as a floor. M0 reads this setting from the export of the Grafana instance (19).
- `R` is `(to_ms - from_ms) / D`, a real number that the engine does not round.
- `I = max(L, round_interval(R))`, in milliseconds.
- `S = max(1, floor(I / 1000))`, in seconds.
- The frame gives `I` as `interval_ms` (7.16). The browser uses it for the width of bars.

`round_interval(R)` is the value of the first row whose bound is above `R`:

| `R` below (ms) | `round_interval(R)` (ms) | | `R` below (ms) | `round_interval(R)` (ms) |
|---|---|---|---|---|
| 10 | 1 | | 210,000 | 120,000 (2 min) |
| 15 | 10 | | 450,000 | 300,000 (5 min) |
| 35 | 20 | | 750,000 | 600,000 (10 min) |
| 75 | 50 | | 1,050,000 | 900,000 (15 min) |
| 150 | 100 | | 1,500,000 | 1,200,000 (20 min) |
| 350 | 200 | | 2,700,000 | 1,800,000 (30 min) |
| 750 | 500 | | 5,400,000 | 3,600,000 (1 h) |
| 1,500 | 1,000 (1 s) | | 9,000,000 | 7,200,000 (2 h) |
| 3,500 | 2,000 | | 16,200,000 | 10,800,000 (3 h) |
| 7,500 | 5,000 | | 32,400,000 | 21,600,000 (6 h) |
| 12,500 | 10,000 | | 86,400,000 | 43,200,000 (12 h) |
| 17,500 | 15,000 | | 604,800,000 | 86,400,000 (1 d) |
| 25,000 | 20,000 | | 1,814,400,000 | 604,800,000 (1 w) |
| 45,000 | 30,000 | | 3,628,800,000 | 2,592,000,000 (30 d) |
| 90,000 | 60,000 (1 min) | | no bound | 31,536,000,000 (365 d) |

The left column comes first, from the top, then the right column.

Worked examples:

| Range | `D` | `L` | `R` (ms) | `I` (ms) | `S` (s) |
|---|---|---|---|---|---|
| 6 h (21,600,000 ms) | 1,200 | 1 | 18,000 | 20,000 | 20 |
| 7 d (604,800,000 ms) | 800 | 1 | 756,000 | 900,000 | 900 |
| 1 h (3,600,000 ms) | 1,200 | 60,000 (`1m`) | 3,000 | 60,000 | 60 |
| 10 min (600,000 ms) | 1,920 | 1 | 312.5 | 200 | 1 |
| 30 d (2,592,000,000 ms) | 1,000 | 1 | 2,592,000 | 1,800,000 | 1,800 |

The unit tests hold this table and these examples (16).

### 7.4a The text of "Auto" of an `interval` variable

The server computes the text of the option "Auto" from the request. The page never sends it. The rule restates the rule of Grafana, with the table of 7.4.

1. `R = (to_ms - from_ms) / auto_count`, a real number that the engine does not round. `to_ms` and `from_ms` come from the request (7.3).
2. `I = max(M, round_interval(R))` in milliseconds. `M` is the value of `auto_min` in milliseconds.
3. The text is the text of the row of `I` in the table below. `I` is always a value of the table, because `round_interval` gives table values and `auto_min` is a table text.

| `I` (ms) | Text | `I` (ms) | Text | `I` (ms) | Text |
|---|---|---|---|---|---|
| 1 | `1ms` | 5,000 | `5s` | 1,800,000 | `30m` |
| 10 | `10ms` | 10,000 | `10s` | 3,600,000 | `1h` |
| 20 | `20ms` | 15,000 | `15s` | 7,200,000 | `2h` |
| 50 | `50ms` | 20,000 | `20s` | 10,800,000 | `3h` |
| 100 | `100ms` | 30,000 | `30s` | 21,600,000 | `6h` |
| 200 | `200ms` | 60,000 | `1m` | 43,200,000 | `12h` |
| 500 | `500ms` | 120,000 | `2m` | 86,400,000 | `1d` |
| 1,000 | `1s` | 300,000 | `5m` | 604,800,000 | `7d` |
| 2,000 | `2s` | 600,000 | `10m` | 2,592,000,000 | `30d` |
| | | 900,000 | `15m` | 31,536,000,000 | `1y` |
| | | 1,200,000 | `20m` | | |

The panel width and `max_data_points` play no part, so all the panels and all the variables of one request get the same text. The macro `$__interval` is not changed (7.4, 7.10). Worked example: a range of 6 hours, `auto_count` 30 and `auto_min` `10s` give `R` = 720,000 ms, `round_interval` 600,000 ms, and the text `10m`. A range of 5 minutes gives `R` = 10,000 ms and the text `10s`.

The unit tests hold the 59 bound cases of the measure, and the examples of this section (16.3).

### 7.5 ClickHouse lexer

The engine reads SQL with one lexer in `hune-core`. Its rules and its test vectors come from
`src/sql_lexer.hpp` of ClickHouse Dash, at the tag `v1.3.1` (commit `e970694e5e0b17b07cf187f3128af93fa1a82b76`).
Hune changes three rules of ClickHouse Dash, so that the lexer agrees with ClickHouse 26.8.34.13: `//` starts a line
comment, a line comment ends at LF only, and a heredoc tag can start with a digit. A position is a byte offset. The
editor converts it to UTF-16 units (10.3).

| Token | Rule |
|---|---|
| Blank | A run of space, TAB, LF, CR, FF, VT, and the Unicode spaces U+0085, U+00A0, U+180E, U+2000 to U+200D, U+2028, U+2029, U+202F, U+205F, U+2060, U+3000 and U+FEFF. |
| Line comment | Starts with `--`, with `//`, or with `#` followed by a space or `!`. Ends before the next LF. A CR, FF, VT or Unicode line separator does not end it. |
| Block comment | From `/*` to `*/`. It nests: `/* a /* b */ c */` is one comment. |
| String | `'...'`. A backslash escapes the next byte. A doubled `'` is one quote mark of the text. |
| Quoted name | `"..."` or `` `...` ``, with the escape rules of a string and its own quote mark. |
| Heredoc | `$tag$ ... $tag$`, or `$$ ... $$` with an empty tag. No escape. The tag has ASCII letters, digits and `_`. It can start with a digit. |
| Number | Starts with a digit, or with `.` and a digit. Continues with letters, digits, `_` and `.`. A `+` or `-` after the exponent mark (`e`, `E`, or `p`, `P` after `0x`) is part of the number. |
| Word | Starts with an ASCII letter, `_`, a byte from 0x80 that does not start a Unicode space, or a `$` where no heredoc starts. Continues with these bytes, digits and `$`. A Unicode space ends it. |
| Punctuation | Any other single byte. |
| Unknown | A `#` that starts no comment. |

An unknown token is a lexer error. A block comment, a string, a quoted name or a heredoc that the text ends before it
closes is also a lexer error. At run time a lexer error gives `422 sql_invalid`. At save it gives
`422 invalid_document` (7.18).

The measure of 2026-11-22 on ClickHouse 26.8.34.13 sent each form to the HTTP interface, as the source client does:

- A line comment starts with `--` and any next byte, with `#` and a space, with `#!`, with `//` and with `///`. ClickHouse
  refuses `#` and a TAB, `#` and a LF, and `/ /`: they start no comment.
- A line comment ends at LF only. A CR, FF, VT, NUL, U+0085, U+2028 or U+2029 stays in the comment. CR LF ends it at the LF.
- A block comment nests. `/*/ ... */` is one comment, and a `/*` inside a line comment starts nothing.
- A heredoc tag can start with a digit, for example `$1$` or `$1a$`. A tag with a blank or another byte is no tag.
- ClickHouse reads an open `$1$x` as a name. Hune reads an open heredoc, which is a lexer error, so Hune refuses more.
- The strings, the quoted names and the blanks agree with the table.

Before this change, the lexer of Hune read `//` as code, ended a comment at CR and refused a tag with a first digit.
A text with two `//` comments that each hold a `'` then put a free value in code, where Hune saw a string. P, PQ and the
second scan of 7.6a trust the lexer, so the value became SQL (a security fix). The ClickHouse
suite now sends the probe table to the server and compares each answer with the lexer of Hune (16.9). A ClickHouse that
reads a form in another way fails the suite, and the rules of this section must be measured again.

Hune differs from ClickHouse Dash on these three rules. The vector file of ClickHouse Dash stays an unchanged copy.
The test of the vectors lists the two vectors that the end of a line comment changes, with the reason.

Test-vector rule:

- The lexer MUST pass each vector of `test_lexer_rules` and `test_literals`. These functions are in
  `tests/native/sql_test.cpp` of ClickHouse Dash at the recorded commit. The Hune tests hold a copy of these vectors,
  with the commit and the file name in a comment.
- When ClickHouse Dash changes its lexer, Hune copies the new vectors and records the new commit in the same change.
- The browser copy `app_sql_lex.js` (9.24) follows the same rules for `//` and for the end of a line comment.
  The page uses it only to find placeholders (9.10)
  and to colour SQL (10.3). It never makes SQL.

The table below gives a part of the vectors. Each token is one letter:

| Letter | Token | | Letter | Token |
|---|---|---|---|---|
| `_` | blank | | `S`, `s` | closed or open string |
| `L` | line comment | | `H`, `h` | closed or open heredoc |
| `B`, `b` | closed or open block comment | | `N` | number |
| `W` | word | | `P` | punctuation |
| `Q`, `q` | closed or open quoted name | | `U` | unknown |

| Text | Tokens | | Text | Tokens |
|---|---|---|---|---|
| `SELECT 1` | `W_N` | | `'a''b'` | `S` |
| `a.b` | `WPW` | | `'abc` | `s` |
| `1--2` | `NL` | | `` `a\`b` `` | `Q` |
| `1 # x` LF `2` | `N_L_N` | | `$$a'b$$` | `H` |
| `1 #! x` | `N_L` | | `$tag$a$$b$tag$` | `H` |
| `1 #x` | `N_UW` | | `a$b` | `W` |
| `1 /* a /* b */ c */ 2` | `N_B_N` | | `$1` | `W` |
| `1 /* a /* b */` | `N_b` | | `1-2` | `NPN` |
| `1 // x` LF `2` | `N_L_N` | | `$1$a'b$1$` | `H` |
| `1 -- x` CR `2` | `N_L` | | `$1a$a'b$1a$` | `H` |
| `1 / / x` | `N_P_P_W` | | `$1$x` | `h` |
| `'a\'b'` | `S` | | `KILL` U+00A0 `QUERY` | `W_W` |

The text `0x1F 1e3 1_000 .5 1.e3 0b101 1e-5 0x1p-3` gives eight number tokens with a blank between two of them. For
each text, the tokens joined in order give the text again, with no gap.

### 7.6 Placeholders

A placeholder names a variable of the dashboard. The grammar restates the Grafana forms that Hune reads:

| Form | Grammar |
|---|---|
| `$name` | `$` and the longest run of `[A-Za-z0-9_]`. |
| `${name}` | `${`, a run of `[A-Za-z0-9_]`, and `}`. |
| `${name:format}` | `${`, the name, `:`, one format of 7.9, and `}`. |

A code token is a blank, a word, a number, a punctuation or an unknown token. The engine finds the placeholders in the
bytes of each run of code tokens. It also finds them in the content of each string and each quoted name. A placeholder
never spans a comment or a string.

| Place | Placeholders |
|---|---|
| Code | Expanded (7.8). A name that starts with `__` is a macro (7.10). |
| String, quoted name | Expanded (7.8). A name that starts with `__` stays text. |
| Line comment, block comment | Not read. The text stays. |
| Heredoc | A placeholder in a heredoc is a document error (7.18). |

- A name that is not a variable of the dashboard stays text, as in Grafana. The save gives a warning (7.18).
- The longest run decides the name: `$env_name` names the variable `env_name`, not `env`. Write `${env}_name` to name
  `env`.
- The form `[[name]]` is not a placeholder: it stays text. The importer rewrites it to `${name}` (15).
- In code, a `${` that does not match the grammar is a document error. In a string, it stays text.
- In a string, a `${name:format}` with a format that 7.9 does not list stays text, as in Grafana. The save gives a
  warning (7.18). Example: `'${env:date}'` stays as it is.

### 7.6a ClickHouse query parameters

A query parameter of ClickHouse is the form `{name:Type}` in code. ClickHouse puts the value of the URL parameter `param_<name>` in place of the form. The value never becomes SQL text. This form adds to the placeholders of 7.6 and does not replace them.

The strict form has these parts, with no byte between two parts:

| Part | Rule |
|---|---|
| `{` | A punctuation token in code. In the stored text, the byte before it is not `$`. |
| Name | `[A-Za-z_][A-Za-z0-9_]*`. It names a variable of the document. |
| `:` | One byte. |
| Type | One text of the table of types below, with the same spelling and the same case. |
| `}` | One byte. |

The candidate rule. A code `{` is a candidate when its next tokens are a word or a quoted name, then `:`. Blanks and comments can be between them. In the stored text, a `{` right after `$` is not a candidate. ClickHouse skips blanks and comments in the braces, so it reads such a candidate as a query parameter. A `param_x` of the request applies to each candidate with the name `x`.

ClickHouse 26.8 refuses a quoted name in the braces with a syntax error. Hune refuses it too, so a later version cannot read it in another way.

- Each candidate MUST be the strict form. Another candidate is a document error (7.18). Examples are `{ x:String}`, `{x : String}`, `{/* c */x:String}`, `` {`x`:String} `` and `{"x":String}`.
- A candidate with the strict syntax and a type outside the table is a document error too, for example `{x:Identifier}`.
- In a string, a quoted name, a comment or a heredoc, the form is text. ClickHouse does not read it there.
- A `${name:format}` is a placeholder of 7.6, not a query parameter. A `{` that a number follows, such as `{1:2}`, is not a candidate.
- The engine never expands the name in the braces as text. The name has no `$`, so the scan of 7.6 never reads it.

Places. A query parameter is permitted only on a ClickHouse source. The SQL of a panel, of an extra query, of a `query` variable and of an annotation can hold it. On a `postgres` or a `mysql` source, a candidate is a document error (7.26, 7.66). The query of a `mongodb` source is JSON, and its grammar has no such form (7.28). The same holds for the query of a `kafka` source (7.39) and of a `redis` source (7.81).

Variables. The name MUST be a variable of the kind `text`, `custom` (closed or open), `query` or `constant`. These names are refused:

- an `interval` variable, which keeps the text form;
- a variable with an `all_value`, because "All" then gives author text for the SQL;
- a name that starts with `__`;
- a variable of another kind, for example a kind that a later version adds.

Types. The list is closed:

| Type | Shape | Grammar of one value |
|---|---|---|
| `String` | scalar | Any value of 7.7. |
| `Int64` | scalar | `^-?(0\|[1-9][0-9]*)$`, from -9223372036854775808 to 9223372036854775807. |
| `UInt64` | scalar | `^(0\|[1-9][0-9]*)$`, from 0 to 18446744073709551615. |
| `Float64` | scalar | The number grammar of 7.7, and a finite value as a 64-bit float. |
| `Date` | scalar | `YYYY-MM-DD`, a real calendar date from 1970-01-01 to 2149-06-06. |
| `Array(String)` | list | Each item as `String`. |
| `Array(Int64)` | list | Each item as `Int64`. |
| `Array(UInt64)` | list | Each item as `UInt64`. |

Hune refuses all other types. Examples are `Identifier`, `DateTime`, `DateTime64`, `Nullable`, `LowCardinality`, `Decimal`, `Enum`, `UUID`, `Bool`, `Map`, `Tuple` and an alias such as `string` or `Int`. `Identifier` would put a name in the SQL.

The grammars come from measures on ClickHouse 26.8.34.13. A zero before the first digit of an integer, such as `007`, gives the code 457, or 130 in an array. An integer out of range wraps with no error: `9223372036854775808` becomes the lowest `Int64`. A `Date` out of range becomes the nearest bound, and `2026-02-30` becomes `2026-03-02`. Thus Hune checks each value before the send, and the ClickHouse suite keeps these measures (C40).

The shape rule. A scalar type is for a variable that gives one value. These are a `text` variable, a `constant`, and a `custom` or `query` variable without `multi` and `include_all`. An Array type is for a `custom` or `query` variable with `multi` or with `include_all`. Another pair is a document error.

Other rules for one SQL text:

- One name with two types is a document error.
- One variable in a query parameter and in a placeholder of 7.6 is a document error. The second argument of `$__conditionalAll` is a placeholder for this rule.
- The text has `MAX_QUERY_PARAMS` (32) names of query parameters at most.

Run time. The steps of 7.2 get these additions:

1. Before the expansion, the engine finds the candidates of the stored text and applies the rules above. A fault gives `422 sql_invalid` with the line and the column.
2. The engine expands the text (7.11). It copies each form `{name:Type}` to the output as it is.
3. The engine finds the candidates of the final text again. Here a `{` right after `$` is a candidate too when its name has a pair in the stored text. Each candidate MUST be a strict form whose name and type are a pair of the stored text. Else the answer is `422 sql_invalid`.
4. For each name of the final text, the engine checks the value of the request with the grammar of its type.
5. The engine makes the text of each value and checks the caps below.

Step 3 is necessary because author text in code can make a new form, for example `{x:Identifier}`. ClickHouse 26.8 reads `a${t:Identifier}` as the name `a$` with the alias `{t:Identifier}`. Thus step 3 also reads a `{` right after `$`.

ClickHouse puts a value only where the request has a pair. A `${name:format}` whose name is not a variable stays text (7.6), and its name has no pair. Thus such a text gets no check. A name that only the stored text has gets no check of its value and goes to no request, because `$__conditionalAll` can remove its form.

Values. The checks of 7.7 come first. Then:

- A scalar type takes exactly one value. No value, or a list, gives `422 variable_value_refused`.
- An Array type takes 0 to `MAX_PARAM_ITEMS` (1,000) values. No value gives `[]`. The one value of a variable without `multi` gives a list of one item.
- Each value MUST match the grammar of its type.

A fault gives `422 variable_value_refused` with the variable and a reason that names the type. The reason never holds the value. Nothing goes to the source.

The text of a value is the text that ClickHouse reads in its escaped format:

| Type | Text |
|---|---|
| `String` | The value with `\` written `\\`. A TAB, a line feed, a carriage return and a zero byte get their escape sequence, but 7.7 refuses these characters first. |
| `Int64`, `UInt64`, `Float64`, `Date` | The value as the request gives it. |
| An Array type | `[`, the items joined by `,`, and `]`. A `String` item is in `'...'`, with the escapes of `String` and with `'` written `\'`. A number item is as it is. |

The request. The client adds one pair `&param_<name>=<text>` for each name of the final text, in the byte order of the names. The text is percent-encoded by the rule of 8.3. The pairs come after the parameters of the table of 8.3. The SQL body holds no value of a query parameter.

| Cap | Value |
|---|---|
| Items of one Array value | `MAX_PARAM_ITEMS`: 1,000 |
| Bytes of all the pairs after the percent encoding, with each `&` | `MAX_PARAM_BYTES`: 4,096 |

A value above a cap gives `422 variable_value_refused` with a reason that ends with "use the text form for long lists.". The cap of 32 names is a rule of the stored text (above), so the final text has 32 names at most too. The request line then stays below 8 KiB, the limit of many proxies in front of ClickHouse. The `http` crate refuses a request target above 65,534 bytes.

The property PQ. A variable of a query parameter has no placeholder in the same text. Thus, for these variables, the final SQL is the same, byte for byte, for all values. The values go only in the URL. A unit test checks PQ with seeded random values (16.9).

Other rules:

- The member `sql` of 6.20 (Inspect) shows the final SQL with the forms and with no value.
- The log line `query.run` holds the SHA-256 of the final SQL, so it is the same for all values of these variables.
- ClickHouse codes 456 `UNKNOWN_QUERY_PARAMETER` and 457 `BAD_QUERY_PARAMETER` give `422 query_error` (8.5). The checks of this section stop both causes before the send. The ClickHouse suite sends each type and each value of a hostile set, and no answer has one of these codes.
- The ClickHouse plugin of Grafana has no query parameters. The importer keeps the text, and the checks of 7.18 apply to it.

### 7.7 Variable values in a request

The member `variables` of a query request is an object. A member name is a variable name, and its value is
`{"all": <boolean>, "values": [<string>, ...]}`.

- Each member names a variable of the document. Another name gives `400 bad_request`.
- Each variable that the SQL to expand names MUST have a member. An absent member gives `400 bad_request`.
- Each value is a JSON string of 0 to 1,024 bytes, with no control character (U+0000 to U+001F, U+007F). `values`
  has 10,000 items at most. A value that breaks this rule gives `422 variable_value_refused`.

| Variable (4.7 to 4.10) | `all: false` | `all: true` |
|---|---|---|
| `custom`, not `multi`, closed | Exactly 1 value. It MUST equal the `value` of an option. | Permitted with `include_all` only. `values` MUST be empty. |
| `custom`, `multi`, closed | 0 to 10,000 values. Each MUST equal the `value` of an option. | As above. |
| `custom`, not `multi`, open | Exactly 1 value of 1 to 1,024 bytes. It need not be an option. | As above. |
| `custom`, `multi`, open | 0 to 10,000 values of 1 to 1,024 bytes each. They need not be options. | As above. |
| `query`, not `multi` | 0 or 1 value. 0 values is the empty selection of an options query with no row. | Permitted with `include_all` only. Without `all_value`, `values` holds the options that the page shows. |
| `query`, `multi` | 0 to 10,000 values. | As above. |
| `text` | Exactly 1 value. With `value_type = "number"`, it MUST match the number grammar. | Refused. |
| `interval` | Exactly 1 value. It MUST equal an item of `intervals`, or be `$__auto` when `auto` is `true`. | Refused. |
| `constant` | The member is optional. A request that has it MUST have `all: false` and exactly 1 value that equals the `value` of the document. | Refused. |

A fault of this table gives `422 variable_value_refused` with the variable name and the reason. With `all: true`, the
expansion uses `all_value` when the variable has one, and `values` MUST then be empty. A `custom` variable without
`all_value` uses all its option values, in document order.

A `query` variable without `multi` and with 0 values expands as the empty list of 7.8: `''` with the formats none,
`singlequote` and `sqlstring`, and the empty text with `raw` and `csv`. In a string, it gives the empty content.
Grafana also gives an empty value in this case.

The engine puts each value in one of two classes:

- Author text: an option value of a closed `custom` variable and an `all_value`. Each value of the "All" list of a `custom` variable is also author text, for a closed and for an open variable. The server builds this list from the options. Also an item of an `interval` variable, the text of "Auto" (7.4a) and the value of a `constant`. Author text comes from the document, so it has the trust of the SQL text.
- Free text: a value of a `text` variable, a value of a `query` variable, and a value of an open `custom` variable. An item of the "All" list of a `query` variable is also free text.

An `interval` variable that the SQL names MUST have a member in the request, as any variable does. A `constant` that the SQL names does not need one: the server takes the `value` of the document. A request member for a `constant` that differs from the document gives `422 variable_value_refused` with the reason "A constant takes its value from the document.". 

The server checks the values of an `interval` with a set, as it does for a `custom` variable. The check comes before any source query. The value `$__auto` with `auto` = `false` gives `422 variable_value_refused`. The text of "Auto" comes from 7.4a, with the time range of the request.

The number grammar is `^-?[0-9]+(\.[0-9]+)?$`.

The server keeps no value between two requests.

A repeated panel or section (4.13a) needs no rule in this section. The page sends one request for each copy. In this request, the repeat variable has `all` equal to `false` and one item in `values`. The item is an option of the variable.

A closed `custom` variable gets the check of the table above. A free value gets the property P (7.11) and the rules of 7.24 and 7.35. The server cannot see that the request is for a copy, and it reads no member `repeat`.

The member `allow_custom_value` (4.8, 4.9) has these effects on the server:

- A `query` variable: none. A request for an open and for a closed `query` variable gives the same expansion, byte for byte, or the same error.
- A closed `custom` variable: the table above. Each value that is not an option gives `422 variable_value_refused` and no source query. This holds for a value with another case, with a blank or with another Unicode form.
- An open `custom` variable: the table above, and the class "free text". The save and the run read the member, not the kind (7.8, 7.18). A request for an open `custom` variable with a value outside its options is not an error.
- The check of a closed `custom` variable uses a set of the options. The time is in proportion to the count of the values and the options, not to their product. A unit test runs 10,000 values against 10,000 options in 250 ms or less (16.3).
- The properties P, PG and PM do not change (7.11, 7.24, 7.35). The member adds no new way to put a value in code.

### 7.7a The filters of an `adhoc` variable

The member of an `adhoc` variable (4.10c) in `variables` has another form. It is the closed object `{"filters": [{"key": <string>, "op": <string>, "value": <string>},...]}`.

```json
"filters": { "filters": [ { "key": "host", "op": "=", "value": "web-1" }, { "key": "env", "op": "!=", "value": "dev" } ] }
```

- The member is optional. An absent member and an empty list give no filter.
- The object has the member `filters` and no other member. Each item has the members `key`, `op` and `value`, each a JSON string, and no other member. Another shape gives `400 bad_request`.
- The list has `MAX_ADHOC_FILTERS` (16) items at most. A longer list gives `422 variable_value_refused` before the server reads the items.
- `op` is `=` or `!=`. Another text gives `422 variable_value_refused`. The operators `<`, `>`, `<=`, `>=`, `IN`, `=~` and `!~` are not operators of Hune. With `<` and `>`, a viewer could find the hidden values of a column by bisection.
- `key` MUST be equal, byte for byte, to a key of the variable and to an item of `clickhouse "<id>".adhoc_columns` of its source. Else the answer is `422 variable_value_refused`. A change of the document or of the configuration thus fails closed.
- `value` has 0 to 1,024 bytes and no control character (U+0000 to U+001F, U+007F). Else the answer is `422 variable_value_refused`.

The reason of a refusal names the position of the filter, for example "Filter 2: the operator must be = or !=.". It never holds a value. A filter is never ignored: one fault refuses the request. The checks run before any source query, on each query route that receives the member (6.20, 6.21, 6.21a, 6.22). The filters apply only where a panel query has the macro.

The server keeps no filter between two requests. The log line `query.adhoc` (14.7) holds the count and the keys of the filters. It never holds a value or an operator.

### 7.8 Lexical contexts and escape rules

The context of a placeholder is the token that holds it (7.6). A selection is a single value, a list (a `multi`
variable, or "All" without `all_value`), or the `all_value`.

| Context | Selection | Format (7.9) | Result |
|---|---|---|---|
| String | single value or `all_value` | none, `raw`, `csv` | The value with the string escapes below. |
| String | list | `csv` | The values joined by `,`, then with the string escapes. |
| String | list | none, `raw` | Document error (7.18). |
| String | any | `singlequote`, `sqlstring` | Document error (7.18). |
| String | single value, `all_value` or list | `json`, `pipe`, `regex`, `glob`, `lucene`, `percentencode`, `queryparam`, `distributed`, `doublequote`, `html`, `text` | The text of 7.9, then the string escapes below on the whole text. |
| Quoted name | single value or `all_value` of a closed `custom` variable | none, `raw`, `csv` | The value with the name escapes below. |
| Quoted name | a `text` variable, a `query` variable, an open `custom` variable, or a list | any | Document error (7.18). |
| Quoted name | single value or `all_value` of a closed `custom` variable | the formats of the last group of 7.9 | Document error (7.18). |
| Comment | any | any | No change. |
| Heredoc | any | any | Document error (7.18). |
| Code | `all_value` | any | The `all_value` as it is. |
| Code | single value of a closed `custom` variable | none, `raw`, `csv` | The value as it is. |
| Code | single free value that matches the number grammar | none, `raw`, `csv` | The value as it is. |
| Code | single free value that does not match it | none, `raw`, `csv` | `422 variable_value_refused`. |
| Code | list | none, `singlequote` | Each value as a string literal (`'` and the string escapes), joined by `,`. |
| Code | single value or list | `singlequote` | Each value as a string literal, joined by `,`. |
| Code | single value or list | `sqlstring` | Each value in `'...'` with `'` written `''` and `\` written `\\`, joined by `,`. |
| Code | any | the formats of the last group of 7.9 | Document error (7.18). |
| Code | list of values of a closed `custom` variable, or the list "All" of a `custom` variable | `raw`, `csv` | The values as they are, joined by `,`. |
| Code | list with a free value | `raw`, `csv` | Each free value MUST match the number grammar, else `422 variable_value_refused`. The values are joined by `,`. |
| Code | empty list | none, `singlequote`, `sqlstring` | `''` (an empty string literal, as Grafana gives). |
| Code | empty list | `raw`, `csv` | The empty text. |

The kinds `interval` and `constant` use the rows of a closed `custom` variable that has one value. In a string, the text gets the string escapes. In a quoted name, it gets the name escapes. In code, it stays as it is.

The formats of 7.9 apply as for one author value. A value of an `interval` has only letters and digits, so no escape changes it. A `constant` can hold any text of 4.10b, so the escapes matter for it.

String escapes (from ClickHouse Dash `quote_string`): `\` becomes `\\` and `'` becomes `\'`. Name escapes: `\` becomes
`\\`, and the quote mark of the name (`` ` `` or `"`) gets a `\` before it. A value has no control character (7.7), so
no other escape applies.

The table gives the Grafana output for each value that has no `'` and no `\`. For a value with one of them, Hune
escapes where Grafana breaks the SQL.

The formats of the last group of 7.9 put free text in the SQL. After such a format, only the string
escape keeps the text inside its literal. So these formats are valid in a string only. The engine builds the text of the
format first. Then it applies the string escapes to the whole text.

Thus a quote mark or a backslash that the format adds is escaped too, and the property P (7.11) holds. In code and in a
quoted name, the escape of 7.8 does not make the text safe, so these formats are refused there.

An open `custom` variable has the rows of a `query` variable. A free value in code gives the value as it is only when it matches the number grammar. Else it gives `422 variable_value_refused`. In MongoDB, a free value never starts with `$` (7.35, PM2).

### 7.9 Formats

| Format | Grafana meaning | Hune |
|---|---|---|
| none | single value as it is, list as `'a','b'` | 7.8, with the escapes of 7.8 and the number rule for free text in code |
| `csv` | values joined by `,` | 7.8 |
| `singlequote` | each value in `'...'` with `'` escaped by `\` | 7.8, and `\` also escaped |
| `sqlstring` | each value in `'...'` with `'` doubled | 7.8, and `\` also escaped |
| `raw` | value as it is | 7.8: as it is only for author text and numbers |

In code, another format is a document error (7.18).

The last group of formats is valid in a string only (7.8). The engine builds the text of the format from
the values, in order. Then it applies the string escape of 7.8 to the whole text.

The table gives the text before this escape. `v` is one value, and `a` and `b` are values of a list. The name of the variable is `name`. A list has 0 or more
values.

| Format | One value | List |
|---|---|---|
| `json` | `v` | A JSON array of the values as JSON strings: `["a","b"]`. |
| `pipe` | `v` | The values joined by `\|`. |
| `regex` | `v` with a `\` before each of `\ ^ $ * + ? . ( ) \| [ ] { } /` | Each value as for one value. One value gives that text. Else `(a\|b)`. |
| `glob` | `v` | Two values or more give `{a,b}`. Fewer values give the values joined by `,`. |
| `lucene` | `v`, escaped (below) | No value gives `__empty__`. Else `("a" OR "b")`, each value escaped. |
| `percentencode` | `v` percent-encoded: only `A-Z a-z 0-9 - _ . ~` stay | The percent encoding of `{a,b}`. |
| `queryparam` | `var-name=v`, with `v` encoded as `toUrlParams` of Grafana (a space is `+`, and `@ : $ , ;` stay) | `var-name=a&var-name=b`. No value gives `var-name=`. |
| `distributed` | `v` | `a,name=b`: the first value as it is, each other value after `name=`, joined by `,`. |
| `doublequote` | `"v"`, with a `\` before each `"` of `v` | `"a","b"` |
| `html` | `v` with `&`, `<`, `>`, `'` and `"` as the entities `&amp;`, `&lt;`, `&gt;`, `&#39;` and `&quot;` | The values joined by `, `, then escaped as for one value. |
| `text` | `v` | The values joined by ` + `. |

- The text of an option is not known to the engine (7.7). So `text` gives the value, and not the text of its option.
- With "All" selected, `text` gives `All`. With "All" and an `all_value`, `queryparam` gives `var-name=$__all`,
  `percentencode` encodes the `all_value`, and the other formats give the `all_value` as it is.
- The format `lucene` leaves a value as it is when the JavaScript call `Number(v)` gives a number. Examples are the empty
  text, `12` and `0x1f`. Else it puts a `\` before each of `! * + - = < > & | ( ) [ ] { } ^ ~ ? : \ / "` and before each
  white space character.
- A format that this specification does not list stays text in a string, and a document error in code. This includes
  `date`, which gives `NaN` in Grafana, `join`, `uriencode` and `customqueryparam`.

Worked example. The stored SQL is `SELECT 1 FROM t WHERE match(host, '^${host:regex}$')`. The `multi` variable `host`
has the values `a.b` and `c'd`. The final SQL is `SELECT 1 FROM t WHERE match(host, '^(a\\.b|c\'d)$')`. The format gives
the text `(a\.b|c'd)`. The string escape then doubles the backslash and escapes the quote mark.

### 7.10 Macros

The macros restate the ClickHouse plugin 4.5.1 of Grafana. The binary of this plugin holds the same format texts.
`$__interval_ms`, `$__from` and `$__to` are built-in variables of Grafana. Grafana replaces them in the browser. Hune
expands them in code, as it expands a macro.

`F = floor(from_ms / 1000)` and `T = floor(to_ms / 1000)` are Unix seconds. `S` is the interval of 7.4 in seconds, and `I` is the same interval in milliseconds. `D1` and `D2` are the UTC dates
`YYYY-MM-DD` of `from_ms` and of `to_ms` (7.3).

| Macro | Arguments | Expansion |
|---|---|---|
| `$__timeFilter(expr)` | 1 | `expr >= toDateTime(F) AND expr <= toDateTime(T)` |
| `$__timeFilter_ms(expr)` | 1 | `expr >= fromUnixTimestamp64Milli(from_ms) AND expr <= fromUnixTimestamp64Milli(to_ms)` |
| `$__fromTime` | 0 | `toDateTime(F)` |
| `$__toTime` | 0 | `toDateTime(T)` |
| `$__fromTime_ms` | 0 | `fromUnixTimestamp64Milli(from_ms)` |
| `$__toTime_ms` | 0 | `fromUnixTimestamp64Milli(to_ms)` |
| `$__timeInterval(expr)` | 1 | `toStartOfInterval(toDateTime(expr), INTERVAL S second)` |
| `$__timeInterval_ms(expr)` | 1 | `toStartOfInterval(toDateTime64(expr, 3), INTERVAL I millisecond)` |
| `$__interval_s` | 0 | `S` as a decimal integer |
| `$__interval_ms` | 0 | `I` as a decimal integer |
| `$__from` | 0 | `from_ms` as a decimal integer |
| `$__to` | 0 | `to_ms` as a decimal integer |
| `$__dateFilter(expr)` | 1 | `expr >= toDate('D1') AND expr <= toDate('D2')` |
| `$__dateTimeFilter(date_expr, time_expr)` | 2 | `(date_expr >= toDate('D1') AND date_expr <= toDate('D2')) AND (time_expr >= toDateTime(F) AND time_expr <= toDateTime(T))` |
| `$__dt(date_expr, time_expr)` | 2 | The expansion of `$__dateTimeFilter(date_expr, time_expr)`, with the same checks and the same property P (7.11). The plugin has the two names. |
| `$__conditionalAll(condition, $variable)` | 2 | `1=1` or `condition` (below) |

- A macro expands only in code. In a string, a quoted name or a comment, its text stays.
- After a macro with an argument, the next byte MUST be `(`. The argument is the text between this `(` and the `)` that
  closes it. The engine counts only `(` and `)` punctuation tokens. Thus a parenthesis in a string or a comment does
  not count.
- A `,` punctuation token at depth 0 inside the parentheses separates two arguments. The macro MUST have the number of
  arguments of the table. Each argument MUST have at least one token that is not a blank.
- The engine removes the blank tokens at the start and at the end of each argument. A comment in an argument stays.
- The engine expands the placeholders of each argument first, with the rules of code (7.8). This is the order of
  Grafana: variables first, then macros. The exception is `$__conditionalAll` (below).
- A macro with no argument followed directly by `(` is a document error.
- A macro or a built-in variable with no argument can also be written `${__name}`. A format after the name, such as
  `${__from:csv}`, is a document error.
- The one macro form with a format is `${__keys:csv}`, in the text of a lookup only (7.91).
- Any other `$__name` in code is a document error with the text "$__name is not a macro of Hune". Examples are
  `$__range`, `$__range_s`, `$__range_ms`, `$__interval` and `$__timezone`. Grafana leaves `$__range`, `$__range_s` and
  `$__range_ms` as text, and it gives `$__interval` as a text such as `20s`. None of them is SQL.
- The built-in variables take no argument. A `(` directly after `$__interval_ms`, `$__from` or `$__to` is a document
  error.
- A macro name in a string, a quoted name or a comment stays text. The names `$__interval`, `$__range`, `$__range_s`
  and `$__range_ms` also stay text there. Grafana replaces some of these names in a string. The save gives a warning
  (7.18).
- A variable query (7.14) that names a macro that needs the interval is a document error. These macros are
  `$__timeInterval`, `$__timeInterval_ms`, `$__interval_s` and `$__interval_ms`. The other macros use the time range of
  the request.
- The macros with the suffix `_ms` serve the columns of type `DateTime64` and the intervals below 1 s.
  `$__dateFilter(expr)` lets ClickHouse prune the partitions of a table with a `Date` key.

`$__conditionalAll(condition, $variable)` makes a filter that "All" switches off:

1. The second argument MUST be exactly one placeholder (`$name` or `${name}`, with no format). It MUST name a variable
   of the kind `query` or `custom` of the document. Else the save refuses the document (7.18). A variable of the kind `interval` or `constant` gives the same error, because it has no "All".
2. The macro gives `1=1` when the viewer selected "All" (the request has `all: true`, with or without `all_value`).
   Grafana also gives `1=1` for a variable with no value or with one empty value. Hune does not: it gives the condition.
   Grafana also accepts a second argument that is not a variable, and then it keeps the condition. Hune refuses it.
3. Else the macro gives the first argument, with its placeholders expanded by the rules of code (7.8). The second
   argument never goes to the output.
4. The engine does not expand the first argument when the macro gives `1=1`. So a value that the rules of code would
   refuse causes no error then.
5. The property P (7.11) holds for each free value in the first argument, as for any text in code.
6. A request that has no member for the variable of the second argument gives `400 bad_request` (7.7).

Example: `WHERE $__conditionalAll(env IN ($env), $env)` with the `custom` `multi` variable `env` gives
`WHERE env IN ('prod','dev')` for the values `prod` and `dev`. It gives `WHERE 1=1` for "All".

Worked example. The stored SQL is:

```sql
SELECT $__timeInterval(event_time) AS t, node, sum(weight) AS weight
FROM analytics.weights
WHERE $__timeFilter(event_time) AND node IN ($node) AND env = '$env'
GROUP BY t, node
ORDER BY t
```

The request has the range of 7.3 and `max_data_points = 1200`. The `multi` query variable `node` has the values
`a1` and `b'2`. The `custom` variable `env` has the value `prod`. Then `I = 20,000`, `S = 20`, `F = 1794211200` and
`T = 1794232800`. The final SQL is:

```sql
SELECT toStartOfInterval(toDateTime(event_time), INTERVAL 20 second) AS t, node, sum(weight) AS weight
FROM analytics.weights
WHERE event_time >= toDateTime(1794211200) AND event_time <= toDateTime(1794232800) AND node IN ('a1','b\'2') AND env = 'prod'
GROUP BY t, node
ORDER BY t
```

### 7.10a The macro `$__adhocFilters`

The macro `$__adhocFilters` puts the filters of the `adhoc` variable of the source in the SQL of a panel. The SQL can also write it `${__adhocFilters}`. It takes no argument and no format.

1. It is permitted in the SQL of a panel and of an extra query (4.15a) of a `clickhouse` source. The document MUST have an `adhoc` variable whose `source` is the source of the query.
2. It is refused in the SQL of a variable and of an annotation, and inside the argument of another macro. It is refused on a `postgres`, a `mongodb`, a `kafka`, a `prometheus`, a `mysql` or a `redis` source.
3. It expands only in code. In a string, a quoted name or a comment, its text stays (7.10).
4. It MUST be one term of the top-level `AND` of the `WHERE` or `PREWHERE` clause of the outer statement. So a filter never adds a row that the rest of the clause refuses. These six conditions apply to the code tokens of the stored text. Blanks and comments can be between the tokens, and the words match in any case.
   1. The `$` is at depth 0: the count of `(` and `[` before it equals the count of `)` and `]`. Thus a subquery, a CTE, a function argument or a parenthesis cannot hold the macro.
   2. The nearest clause word at depth 0 before it is `WHERE` or `PREWHERE`. The search back stops at `SELECT`, `FROM`, `JOIN`, `ON`, `USING`, `WITH`, `ARRAY`, `SAMPLE` and `BY`, and at each end word of condition 5 except `WHERE`.
   3. No set operation `EXCEPT` at depth 0 comes before it. The column transformer `* EXCEPT (...)` is permitted.
   4. The code token before it is the clause word or a logical `AND`. The `AND` of a `BETWEEN` is not a logical `AND`. The macro is not inside `CASE ... END`.
   5. The code token after it is `AND`, the end of the clause, or no token. The end of the clause is a `)` with no match, a `;`, or an end word. The end words are `GROUP`, `ORDER`, `HAVING`, `LIMIT`, `OFFSET`, `SETTINGS`, `FORMAT`, `UNION`, `EXCEPT`, `INTERSECT`, `WINDOW`, `QUALIFY`, `WHERE` and `INTO`.
   6. The clause has no `OR`, no `?` and no `AS` at depth 0 outside `CASE ... END`.

   A token MUST start at the `$`, so `AND$__adhocFilters` is refused. The save and the run use the same rule. They read the tokens of a text one time. Thus the time grows with the length of the text, not with the count of macros. A macro in a CTE, in a subquery of `FROM` or in a subquery of `IN` is refused. Move it to the `WHERE` clause of the outer statement.
5. With no filter, the text is `1=1`.
6. Else the text is `(` and the filters joined by ` AND `, then `)`. A filter is the column in backquotes, a blank, the operator, a blank and the value as a string literal.
7. The text of the column comes from the item of the configured list, with the name escapes of 7.8. It never comes from the bytes of the request: the request key is only compared (7.7a). A configured item is a plain name, so no escape changes it.
8. The value is a string literal with the string escapes of 7.8, also for a number, a date or an `Enum` column. ClickHouse converts the literal to the type of the column for the comparison. The ClickHouse suite measures this conversion (16.9).
9. Hune does not use the setting `additional_table_filters`, and it never adds the filters to a query that has no macro.

The measure of 2026-11-22 on ClickHouse 26.8.34.13 is in the test `crates/hune-source/tests/adhoc_clickhouse.rs` (16.9). The literal compares with a number, a date, a `Decimal`, an `Enum` and a `LowCardinality` column as a value of the type of the column. A `Nullable` column never matches its NULL rows, with `=` and with `!=`. A text that does not convert gives the ClickHouse code 53 and `422 query_error`, for example `abc` or `07` for an `Int32` column. An invalid date such as `2026-13-45` converts with no error, and an unknown name of an `Enum` matches no row.

A fault of rules 1 to 4 is a document error at save (7.18, items 19 and 20). At run time, it gives `422 sql_invalid`.

Rule 4 is about the clause, not about the result. A `LIMIT`, an aggregate or a window function can still show a row that the query with no filter does not show. The filter removes other rows first. For example, `ORDER BY v DESC LIMIT 3` shows the next 3 rows after a filter.

The rule reads the stored text. Two forms of author text go into the SQL with no parentheses: the condition of `$__conditionalAll` (7.10) and an author value in code (7.8).

The rule sees the condition of `$__conditionalAll` inside the parentheses of the macro. So `$__conditionalAll(a = 1 OR b = 2, $v) AND $__adhocFilters` gives `a = 1 OR b = 2 AND (...)`, and the filters do not apply to the rows where `a = 1`. A condition with an open end, such as `x NOT BETWEEN 0`, joins the `AND` of the macro, and then a filter can add rows. Write a whole condition in parentheses: `$__conditionalAll((a = 1 OR b = 2), $v)`.

Example. The stored SQL is:

```sql
SELECT service, count() AS n FROM analytics.events
WHERE $__timeFilter(ts) AND $__adhocFilters
GROUP BY service
```

The request has the filters `host = web-1` and `env != it's`. The final SQL is:

```sql
SELECT service, count() AS n FROM analytics.events
WHERE ts >= toDateTime(1794211200) AND ts <= toDateTime(1794232800) AND (`host` = 'web-1' AND `env` != 'it\'s')
GROUP BY service
```

The expansion records the range of each literal of a value as a free value of the code context (7.11). The property P checks that each range is exactly one string token.

### 7.11 Expansion and the property P

The engine expands a text in one pass:

1. It reads the stored text with the lexer (7.5). A lexer error stops the pass.
2. It copies each token to the output in order. In a run of code tokens, it replaces each placeholder (7.8) and each
   macro (7.10). In a string or a quoted name, it replaces each placeholder of the content (7.8). It keeps the quote
   marks.
3. It never reads an inserted text again. A value that holds `$x` or `$__fromTime` stays text. Thus no expansion can
   loop.
4. It records, for each inserted free value, the byte range of its text in the output, and its context. A macro can
   copy its argument more than one time: `$__timeFilter(expr)` writes `expr` two times. The engine then records one
   range for each copy of each free value of the argument.
5. It reads the output with the lexer. A lexer error gives `422 sql_invalid`.
6. It checks the property P for each recorded range.

The property P: each free value stays inside its literal.

- String context: the range is inside one closed string token. This token starts and ends at the places of the
  original string token in the output.
- Code context, numbers: the range is exactly a sequence of numbers, with one `,` punctuation token between two
  numbers. A number is one number token, or one `-` punctuation token directly followed by one number token.
- Code context, string literals: the range is exactly a sequence of string tokens, with one `,` punctuation token
  between two strings. This case covers a list and the formats `singlequote` and `sqlstring`.
- In the two code cases, a token starts at the start of the range and a token ends at its end. An empty range has no
  check.

A failure of P gives `422 variable_value_refused` with the reason "The value changes the structure of the statement.".
P does not apply to author text, because the author also wrote the SQL.

A query parameter of 7.6a puts no value in the text, so P has no range to check for it. The property PQ of 7.6a holds for its variables.

The macro `$__adhocFilters` (7.10a) records one range for each value literal of its text, in the code context. P checks that each range is exactly one string token. The column names come from the configuration, so they are author text.

Example: the SQL `WHERE amount > 0-$min AND tenant = 'a'` with the free value `-5` gives `0--5 AND tenant = 'a'`. The
lexer reads `--5 AND tenant = 'a'` as a comment, so P fails and nothing runs. The author writes `0 - $min`.

The seeded random tests of 16 make values from the hostile pieces of the ClickHouse Dash generator `random_sql`. These
pieces are quote marks, backslashes, comment marks, `$` and Unicode spaces. For each SQL and each value, the expansion
either gives an error, or P holds.

### 7.12 Statement check

The engine checks the statement at save, on the stored text, and at run time, on the final text. The depth counts
`(`, `[` and `{` punctuation tokens, as the ClickHouse Dash scan does. Words compare with ASCII letters folded to
upper case.

1. The engine skips blanks, comments and `(` tokens at the start. The first word MUST be `SELECT` or `WITH`.
2. The text holds one statement. A `;` at depth 0 is permitted only as the last token that is not a blank or a comment.
3. No word `FORMAT` at depth 0 is followed by a word, because the server sets the format (8.3). The function
   `format(...)` stays permitted.
4. No word `INTO` at depth 0 is followed by the word `OUTFILE`.
5. No word `INSERT` at depth 0 is followed by the word `INTO`.

A failure gives `422 sql_invalid` at run time and `422 invalid_document` at save. This check is not the security
boundary: the account of 8.12 and its `readonly` profile are.

| SQL | Result |
|---|---|
| `SELECT 1` | Accepted. |
| `/* c */ (SELECT 1) UNION ALL (SELECT 2)` | Accepted. |
| `WITH x AS (SELECT 1) SELECT * FROM x;` | Accepted. |
| `SELECT format('{} {}', a, b) FROM t` | Accepted. |
| `SELECT 1; SELECT 2` | Refused: two statements. |
| `SELECT 1 FORMAT JSON` | Refused: `FORMAT`. |
| `SHOW TABLES` | Refused: the first word. |
| `WITH 1 AS x INSERT INTO t SELECT x` | Refused: `INSERT INTO`. |
| `SELECT 1 INTO OUTFILE 'x'` | Refused: `INTO OUTFILE`. |
| `-- only a comment` | Refused: no first word. |

### 7.13 Limits

| Limit | Value | Error |
|---|---|---|
| Stored SQL of one panel or one variable | `MAX_SQL_BYTES` of 4.35 (256 KiB) | `422 invalid_document` |
| Final SQL | `max_query_size` of the source, in bytes | `422 sql_too_large` |
| Values of one variable in a request | 10,000 | `422 variable_value_refused` |
| Bytes of one value | 1,024 | `422 variable_value_refused` |
| `max_data_points` | 1 to 10,000 | `400 bad_request` |
| Time range | 7.3 | `422 invalid_time_range` |
| Options of one variable | 10,000 rows | `422 query_limit` (7.14) |
| Names of query parameters in one stored text | 32 (7.6a) | `422 invalid_document` at save, `422 sql_invalid` at run time |
| Items of one Array value of a query parameter | 1,000 (7.6a) | `422 variable_value_refused` |
| Bytes of the `param_` pairs of one request | 4,096 (7.6a) | `422 variable_value_refused` |
| Filters of one `adhoc` variable in a request | 16 (7.7a) | `422 variable_value_refused` |
| Rows, bytes and time of a query | 8.3, 8a.6 | 8.5, 8a.8 |
| Lines and characters that a logs panel draws (7.16e) | 10,000 lines, 10,000 characters of one body, 2,000,000 characters of all the bodies (9.19h) | None: the page draws the first lines and shows a note |
| Distinct keys of a lookup (7.96) | `server.lookup_max_keys`: 1 to 10,000, default 1,000 | `422 query_limit` with `limit` = `lookup_max_keys` |

Hune sends the same `max_query_size` to ClickHouse (8.3), so ClickHouse never refuses a text that Hune accepted for
its size.

### 7.14 Variable options queries

The route of 6.21, and the preview with `variable` (6.22), run the SQL of a variable of the kind `query`. The pipeline
is the pipeline of 7.2 with these changes:

- There is no panel and no `max_data_points`. The macros that need only the time range use the time range of the
  request. Examples are `$__timeFilter`, `$__fromTime`, `$__toTime`, `$__dateFilter`, `$__from` and `$__to`.
- The variables that the variable SQL names are its parents (4.34 refuses a cycle). The request holds their
  values.
- The effective `max_result_rows` is the lowest of the source key, the ceiling `max_rows` and 10,000. A result with
  more rows gives `422 query_limit`. For ClickHouse, the cause is `result_overflow_mode` = `throw`. For PostgreSQL (8a.6), Kafka (8c.7) and Redis (8f.7), the row check stops the query.

The server makes the options from the frame, in row order, with no other change:

- The first column gives `value`. The second column, when it exists, gives `text`. With one column, `text` equals
  `value`. Hune ignores the other columns. This is the rule of the ClickHouse plugin 4.5.1.
- A value of the kind `number` becomes the JSON number text. A `number_text` or `text` value stays as it is. A `bool`
  becomes `true` or `false`. A `time` value becomes the epoch milliseconds as decimal text, the form of Grafana.
- A row whose first value is `null` is left out.

For a source of the kind `mongodb`, the first column is the first field of the first document. The second column is the second field. The author orders the fields with `$project`. A row whose first value is `null` is left out, as above (7.16c). The effective `max_result_rows` is the lowest of the source key, the ceiling `max_rows` and 10,000. Hune adds the stage `$limit` of one more row (8b.6).

For a source of the kind `kafka`, the first column is the first column of the frame of 7.16f. For a query `messages`, the author names it with the member `columns`, for example `["key"]`. The effective `max_result_rows` is the same lowest value.

For a source of the kind `prometheus`, the query is a form of 7.56, and the frame has one column. The effective `max_result_rows` is the same lowest value. Hune sends it, plus 1, as `limit` (8d.6). For a source of the kind `redis`, the first column is the first column of the frame (7.84 to 7.88). The effective `max_result_rows` is the same lowest value.

The page applies the variable `regex`, removes duplicate values and sorts the options (9.10).

The member `allow_custom_value` changes no rule of this section. The caps of the options query stay: 10,000 rows, the deadline, the read-only account, `dashboard.read` and the rights on the source. They are the same for each kind of source.

### 7.15 Stale etag and 409

- Each panel query and each options query carries `etag`: the etag of the document that the page shows.
- The server compares it with the etag of its catalog. When they differ, the server reads the uid from the store one
  time (5.5, rule 10). When the store gives the etag of the request, the server updates this catalog entry and runs
  the query.
- Else the server answers `409 dashboard_changed` with `current_etag`, and runs nothing.
- When the store read fails, for example during a PostgreSQL failover, the server answers `503 storage_unavailable`
  (retryable) and runs nothing. The page tries the panel again at the next trigger (9.8).
- Thus a page that shows an old version never runs SQL that the store no longer holds. The extra read stops a loop
  between two instances whose catalogs have a different age (5.8).
- On `409 dashboard_changed`, the page reads the document again and runs its panels again (9.8). With a draft in edit
  mode, it shows a notice instead (10.8).

### 7.16 Frame format

The frame is the one answer format of a query, for each kind of source. The server makes it from the rows of the
source.

```json
{
  "etag": "1b4f0e9870cf6b5e3a5b8c2d6e7f8a9b0c1d2e3f4a5b6c7d8e9f0a1b2c3d4e5f",
  "query_id": "019a6b3c-6f1e-7d2a-9b4c-1e2f3a4b5c6d",
  "interval_ms": 20000,
  "columns": [
    { "name": "t", "type": "DateTime", "kind": "time" },
    { "name": "node", "type": "LowCardinality(String)", "kind": "text" },
    { "name": "weight", "type": "Decimal(38, 9)", "kind": "number_text" },
    { "name": "blocks", "type": "UInt32", "kind": "number" },
    { "name": "active", "type": "Bool", "kind": "bool" }
  ],
  "values": [
    [1794211200, 1794211220],
    ["a1", null],
    ["12.500000000", "3.000000000"],
    [42, 7],
    [true, false]
  ],
  "rows": 2,
  "stats": { "elapsed_ms": 81, "read_rows": 120000, "read_bytes": 9000000, "result_bytes": 512 }
}
```

| Member | Value |
|---|---|
| `etag` | The `etag` of the request. Absent in a preview. |
| `query_id` | The query id of 8.10. |
| `interval_ms` | `I` of 7.4. |
| `columns` | One item for each column, in the order of the SQL. `name` is the column name, exactly. Two columns can have the same name. `type` is the type text of the source: the ClickHouse type text of the answer, exactly, or the type name of 7.16a. `kind` is the kind of the table below. |
| `values` | One array for each column, in the order of `columns`. Each array has `rows` items. |
| `rows` | The number of rows. |
| `stats` | `elapsed_ms`: the time from the send of the request to the end of the answer, that Hune measures. `read_rows`, `read_bytes` and `result_bytes`: the values of `X-ClickHouse-Summary` (8.4), or `null` when the header does not give them. For a PostgreSQL source, `read_rows` and `read_bytes` are `null`, and `result_bytes` is the count of 8a.6. For a MongoDB source, they are `null` too, and `result_bytes` is the count of 8b.6. For a Kafka source, `read_rows` and `read_bytes` are `null`, and `result_bytes` is the count of 8c.7. For a Prometheus source, they are `null` too, and `result_bytes` is the count of the frame of 8d.6. For a MySQL source, they are `null` too, and `result_bytes` is the count of 8e.7. For a Redis source, they are `null` too, and `result_bytes` is the count of 8f.7. |
| `lookup` | Only for a query with a lookup, when the lookup ran (7.95): an object with `query_id`, `keys`, `rows` and `stats` of the lookup. Absent for each other query. |

| Kind | JSON value | Value in the browser (9.12) |
|---|---|---|
| `time` | A number: Unix seconds, with a fraction for `DateTime64`. | A double of epoch milliseconds. |
| `number` | A number, or the text `"nan"`, `"inf"` or `"-inf"`. | A double. |
| `number_text` | A text with the exact integer or decimal. | The exact text, and a double. |
| `text` | A text. | A text. |
| `bool` | `true` or `false`. | A boolean. |
| `null` | Only `null`. | `null`. |

Each kind also takes `null` for a NULL of ClickHouse.

The server finds the kind from the type text. It first removes the wrappers `Nullable(...)` and `LowCardinality(...)`,
in any order and at any depth. The JSON values are the values that ClickHouse gives with the settings of 8.3.

| ClickHouse type | Kind | ClickHouse JSON value | Frame value |
|---|---|---|---|
| `UInt8`, `UInt16`, `UInt32`, `Int8`, `Int16`, `Int32` | `number` | number | The same number. |
| `Float32`, `Float64`, `BFloat16` | `number` | number, `"nan"`, `"inf"`, `"-inf"` | The same value. |
| `UInt64`, `Int64`, `UInt128`, `Int128`, `UInt256`, `Int256` | `number_text` | text of digits | The same text. |
| `Decimal(P, S)`, `Decimal32(S)`, `Decimal64(S)`, `Decimal128(S)`, `Decimal256(S)` | `number_text` | text of the decimal | The same text. |
| `Bool` | `bool` | `true`, `false` | The same value. |
| `Date`, `Date32` | `time` | text `YYYY-MM-DD` | The Unix seconds of 00:00:00 UTC of that day, an integer. |
| `DateTime`, `DateTime(tz)` | `time` | text or number of Unix seconds | A JSON number with the same digits. |
| `DateTime64(s)`, `DateTime64(s, tz)` | `time` | text or number of Unix seconds with `s` decimals | A JSON number with the same digits. |
| `String`, `FixedString(N)`, `UUID`, `IPv4`, `IPv6`, `Enum8(...)`, `Enum16(...)` | `text` | text | The same text. |
| `Nothing` | `null` | `null` | `null`. |
| `SimpleAggregateFunction(f, T)` | the kind of `T` | the value of `T` | The value of `T`. |
| Any other type: `Array`, `Tuple`, `Map`, `Nested`, `JSON`, `Object`, `Variant`, `Dynamic`, the geo types, the `Interval` types, `Time`, `Time64`, `AggregateFunction` | `text` | any JSON value | A text: the value itself when it is a JSON string, else its compact JSON text. |

Example: the `Date` value `"2026-11-09"` gives `1794182400`. The `DateTime64(3)` value `"1794211200.125"` gives the JSON
number `1794211200.125`.

The server checks each value. A value that does not fit its kind gives `502 source_bad_response`:

| Kind | Accepted values |
|---|---|
| `number` | A JSON number, `"nan"`, `"inf"`, `"-inf"`, `null`. |
| `number_text` | A text that matches `^-?[0-9]+$` for an integer type, or `^-?[0-9]+(\.[0-9]+)?$` for a decimal type. `null`. |
| `time` | For `DateTime` and `DateTime64`, a text or a number that matches `^-?[0-9]+(\.[0-9]{1,9})?$`. For `Date` and `Date32`, a text `YYYY-MM-DD` that is a real date. `null`. |
| `bool` | `true`, `false`, `null`. |
| `text` | Any JSON value. |
| `null` | `null`. |

The server changes a value only in three cases. A `Date` becomes seconds. A time text becomes a JSON number with the
same digits. A `text` value that is not a JSON string becomes its JSON text.

A table shows a `number_text` value exactly. Charts, stats, thresholds and transformations use its double, so a value
above 2^53 loses precision there (9.12). A time with more than 3 decimals loses the part below the millisecond in the
browser.

### 7.16a Frame types for PostgreSQL

The server finds the kind of a PostgreSQL column from its type. The client asks for the binary form of each value (8a.5) and decodes it by the type. A domain has the kind of its base type. The member `type` of the frame holds the name of the type in `pg_type.typname`. For an array it holds the name of the element type and `[]`.

| PostgreSQL type | Kind | Frame value |
|---|---|---|
| `bool` | `bool` | `true` or `false`. |
| `int2`, `int4`, `oid` | `number` | The JSON integer. |
| `int8` | `number_text` | The text of the digits, with `-` for a negative value. |
| `float4`, `float8` | `number` | The JSON number as `serde_json` writes it, or the text `"nan"`, `"inf"` or `"-inf"`. A `float4` is written as a `float4`: `0.1` stays `0.1`. |
| `numeric` | `number_text` | The exact decimal text, with the number of decimals of the value (its `dscale`): `12.50` stays `12.50`. The values `NaN`, `Infinity` and `-Infinity` give `null`. |
| `text`, `varchar`, `bpchar`, `name` | `text` | The text, as stored. `bpchar` keeps its blank padding. |
| `uuid` | `text` | The lower-case text with hyphens. |
| `json`, `jsonb` | `text` | The JSON text. `json` gives the text as stored. `jsonb` gives the text that PostgreSQL prints. |
| `inet`, `cidr` | `text` | The text that PostgreSQL prints. An `inet` host address leaves out `/32` and `/128`. |
| An enum type | `text` | The label. |
| `date` | `time` | The Unix seconds of 00:00:00 UTC of that day, an integer. The values `infinity` and `-infinity` give `null`. |
| `timestamptz` | `time` | Unix seconds with up to 6 decimals and no trailing zero. The values `infinity` and `-infinity` give `null`. |
| `timestamp` | `time` | As `timestamptz`, with the value read as UTC. Grafana does the same. |
| `time` | `text` | `HH:MM:SS`, and the decimals of the value without trailing zero. |
| An array of one of the types above, except `json` and `jsonb` | `text` | The compact JSON text of the array (rule below). |
| Any other type | none | `422 query_error` before the query runs (rule below). |

The array rule. The JSON text has one nested array for each dimension. The elements follow these rules:

- A `bool` element is a JSON boolean. A NULL element is `null`.
- An element of the kind `number` is a JSON number. The values `NaN`, `Infinity` and `-Infinity` are the JSON strings `"NaN"`, `"Infinity"` and `"-Infinity"`.
- An element of the kind `number_text` or `text` is a JSON string.
- A `numeric` element with the value `NaN`, `Infinity` or `-Infinity` is the JSON string `"NaN"`, `"Infinity"` or `"-Infinity"`.
- A `date` element is the string `YYYY-MM-DD`.
- A `timestamp` or `timestamptz` element is the string `YYYY-MM-DDTHH:MM:SS[.ffffff]Z`.
- A `date`, `timestamp` or `timestamptz` element with an infinite value is `null`.
- The array itself is `null` when the value is NULL.

The rule for another type. The client reads the types of the columns from the Describe answer, before it runs the query (8a.5, step 6). A column of another type gives `422 query_error` with `sqlstate` set to `null`. The message names the column and the type. The author casts the column in the SQL, for example `col::text`. Examples of such types are `bytea`, `interval`, `money`, `xml`, the range types, the geometric types and each composite type.

A value that does not decode, for example a `numeric` with a bad `dscale`, gives `502 source_bad_response`. A `time` value that does not match `^-?[0-9]+(\.[0-9]{1,9})?$` also gives it (7.16). The member `stats` of the frame has `read_rows` and `read_bytes` set to `null`, because PostgreSQL gives no summary. `result_bytes` holds the count of 8a.6.

Examples: the `timestamptz` value `2026-11-09 08:00:00.125+00` gives `1794211200.125`. The `int8` value 9223372036854775807 gives the text `"9223372036854775807"`. The `numeric(38,9)` value `12.5` gives the text `"12.500000000"`.

### 7.16b The time column of a PostgreSQL time series

Grafana changes the first column of a `time_series` result when the column is named `time` and holds Unix seconds. The macros `$__timeEpoch`, `$__timeGroup` and `$__unixEpochGroup` (7.22) give such a column. The server does the same change for a query of a `postgres` source:

1. The rule applies only when the format of the panel query is `time_series` (4.15) and the frame has no column of the kind `time`.
2. The first column is named `time`, in lower case. Its kind is `number` or `number_text`.
3. Each value is `null`, or a finite JSON number, or a text that matches `^-?[0-9]+(\.[0-9]{1,9})?$`.
4. When all values pass, the kind of the column becomes `time`. Each value is a JSON number with the same digits. The member `type` does not change.
5. Else the frame does not change, and the page shows the error of 9.22.

The server applies the rule after it makes the frame and before it sends the answer (step 15a of 7.2). The preview applies it to the format of the draft panel. The options query (7.14) does not apply it.

### 7.16c Frame types for MongoDB

The result of a query is a stream of documents. The server makes the frame when the stream ends, because it needs all the documents to know the types of the columns. The member `type` of a column holds a type name of the table below. The client of 8b gives each value as a Hune value (8b.16): the type of the value is its BSON type.

The columns are the top-level fields of the documents, in the order of their first appearance. A document that lacks a field gives `null` for it. A nested document is not split into columns: the author uses `$project` or `$replaceWith` to flatten it. A result with no document gives a frame with no column: `columns` is `[]`, `values` is `[]` and `rows` is 0. The page shows the state `empty` (9.8).

The type of one value gives the kind and the frame value:

| BSON type | Type name | Kind | Frame value |
|---|---|---|---|
| Int32 | `int` | `number` | The JSON integer. |
| Int64 | `long` | `number_text` | The text of the digits, with `-` for a negative value. |
| Double | `double` | `number` | The JSON number as `serde_json` writes it, or the text `"nan"`, `"inf"` or `"-inf"`. |
| Decimal128 | `decimal` | `number_text` | The exact decimal text that the server prints, with its scale: `12.50` stays `12.50`. The values `NaN`, `Infinity` and `-Infinity` give `null`. |
| String | `string` | `text` | The text, as stored. |
| Boolean | `bool` | `bool` | `true` or `false`. |
| Date | `date` | `time` | Unix seconds with 3 decimals at most and no trailing zero, computed from the integer milliseconds. The Date 1794211200125 gives `1794211200.125`. |
| ObjectId | `objectId` | `text` | 24 lower-case hexadecimal digits. |
| Binary of the subtype 4 | `uuid` | `text` | The lower-case UUID with hyphens. |
| Document | `object` | `text` | The compact Relaxed Extended JSON v2 text of the value, with the keys in document order. |
| Array | `array` | `text` | The same text. |
| Null, or no field | `null` | `null` | `null`. |

The type of a column is the type of its values, with these rules for a column that holds more than one BSON type. A column of `null` values only has the type `null`.

| Types in the column | Type of the column |
|---|---|
| Int32 and Int64 | `long`. Each Int32 value is a digit text. |
| Int32 and Double | `double`. |
| Int64 and Double | `double`, when no Int64 value has an absolute value above 2^53. Else the query fails (below). |
| Decimal128 with Int32 or Int64 | `decimal`. Each integer value is a digit text. |
| Document and Array | `json`, with the kind `text`. |
| Any other mix, for example Int32 and String, or Decimal128 and Double | The query fails (below). |

The rule for another type. A value of one of these BSON types gives `422 query_error` with `mongo_code` set to `null`. The types are Binary (another subtype), Regular expression, Timestamp, JavaScript code, Symbol, MinKey, MaxKey, DBPointer and Undefined. A mix that the table refuses gives the same error, and so does a column count above `MAX_FRAME_COLUMNS` (256). The message names the column and the types. The author casts the value in the pipeline, for example with `$toString`, `$toDouble` or `$toDate`.

A value that does not decode gives `502 source_bad_response`. A document with a repeated field name, a string that is not valid UTF-8, and a Decimal128 that is not valid are examples. The member `stats` of the frame has `read_rows` and `read_bytes` set to `null`, because the commands give no summary. `result_bytes` holds the count of 8b.6.

Examples: the Int64 value 9223372036854775807 gives the text `"9223372036854775807"`. The Decimal128 value `12.5` stored with the scale 9 gives `"12.500000000"`. The nested value `{"a": 1}` in a column gives the text `{"a":1}`. The choice to refuse nested values is an open question (19.33).

### 7.16d The time column of a MongoDB time series

The format `time_series` of a panel (4.15) needs a column of the kind `time`, as for the other kinds (9.22). A column of Date values has this kind. Hune does not change a number to a time: no rule like 7.16b exists for this kind. A time stored as epoch milliseconds or seconds is a number, and the server cannot know its unit. The author makes a Date with `$toDate` (the value in milliseconds) or with `$dateTrunc` or `$dateFromParts`.

A `$group` stage gives the key `_id`, whose value is often an object. The column `_id` is then a `json` text, and the page cannot draw it. The author adds a `$project` or `$replaceWith` stage. It gives the time column and the value columns at the top level (the example of 7.29). The server never flattens an `_id`.

### 7.16e Frame rules of the format `logs`

The format `logs` of a panel query (4.15, 4.33f) does not change the request, the expansion or the frame. The server runs it as the format `table`, for each kind of source. The caps of 7.13 and of 8.3 apply to the rows and to the bytes of the result, as for any panel query. The page reads the frame with the rules below. They are the rules of the logs panel of Grafana 12.4.2 for a frame with no `meta.type`. The frames of the ClickHouse plugin 4.5.1 have no `meta.type`.

1. The time. The time of a line is the first field of the kind `time`. A row with a time that is `null` shows no time, and it comes last in both orders (9.19h).
2. The body. The body of a line is the first field of the kind `text`. A `null` body is an empty line.
3. The level field. The level field is the field with the name `level`. When no field has this name, it is the field with the name `detected_level`. The match is exact and case-sensitive. Another name, such as `severity` or `SeverityText`, is not a level field. Write `SeverityText AS level` in the SQL to use it.
4. The details. The other fields of the frame, the level field included, are the fields of the details row (9.19h, section 3).
5. A frame with no field of the kind `time` or no field of the kind `text` shows no line. The panel shows a message (9.19h).

A field can be two of these. When the level field is the first field of the kind `text`, it is also the body, as in Grafana.

The level of a line is one of `critical`, `error`, `warning`, `info`, `debug`, `trace` and `unknown`. These steps give it:

1. A text that is not empty, or a number other than 0, in the level field gives the level of the value. The value `null`, the empty text, the number 0, a boolean and `NaN` give the level of the body.
2. The level of a value. The value is a level word of the table below, in any case: it gives the level of the word. Else, a number from 0 to 7 gives the syslog level of the table. A text of digits is such a number when it has no 0 before another digit, for example `3` and not `03`. Any other value gives `unknown`.
3. The level of the body. The page finds the first level word in the body, with a word boundary before and after it, in any case. The word gives the level. A body with no level word gives `unknown`. The page reads the part of the body that it shows (9.19h, section 4).

| Level | Words | Syslog numbers |
|---|---|---|
| `critical` | `emerg`, `fatal`, `alert`, `crit`, `critical` | 0, 1, 2 |
| `error` | `err`, `eror`, `error` | 3 |
| `warning` | `warn`, `warning` | 4 |
| `info` | `info`, `information`, `informational`, `notice` | 5, 6 |
| `debug` | `dbug`, `debug` | 7 |
| `trace` | `trace` | none |
| `unknown` | `unknown` | none |

Examples: the value `Error` gives `error`. The number 4 gives `warning`. The body `WARN: disk` with no level field gives `warning`. The body `all good` gives `unknown`.

A word boundary is the boundary of the regular expressions of the browser (ECMAScript `\b`): it is between a character of `[A-Za-z0-9_]` and another character. The page finds all the words in one pass of the body, so the work is linear in the length of the body. The vectors FE-81 hold the levels that the code of Grafana 12.4.2 gives (16.10a).

A text value of the level field that is the name of a member of a JavaScript object, such as `constructor`, gives `unknown`. Grafana reads such a name as a level by mistake.

### 7.16f Frame types for Kafka

A query of a `kafka` source (7.38) gives a frame of 7.16. The columns of each query type are fixed: 7.41 and 7.43 give them. The member `type` of a column holds a type name of the table below. The member `stats` has `read_rows` and `read_bytes` set to `null`, and `result_bytes` holds the count of 8c.7.

| Type name | Kind | Frame value |
|---|---|---|
| `timestamp` | `time` | Unix seconds with 3 decimals at most and no trailing zero, computed from the integer milliseconds. The time 1794211200125 gives `1794211200.125`. |
| `int32` | `number` | The JSON integer. |
| `int64` | `number_text` | The text of the digits, with `-` for a negative value. |
| `double` | `number` | The JSON number as `serde_json` writes it. |
| `bool` | `bool` | `true` or `false`. |
| `text` | `text` | The text. |
| `json` | `text` | The compact JSON text of the value (rule below). |
| `base64` | `text` | The standard base64 text of the bytes (RFC 4648, section 4), with padding. |
| `headers` | `text` | The compact JSON text of the headers (rule below). |

Each kind also takes `null`. A record with no key, or with no value, gives `null` in that column.

The time of a record. The time is the timestamp of the record: the base timestamp of its batch plus the delta of the record. When the batch has the timestamp type `LogAppendTime`, the time of each record is the maximum timestamp of the batch. A timestamp of `-1` gives `null`. A timestamp below `-1` or above 253402300799999 gives `502 source_bad_response`.

The headers rule. The value is a JSON array with one item for each header, in the order of the record. An item is an array of two items: the name and the value.

The value is a JSON string when its bytes are valid UTF-8, and `null` for a header with no value. Other bytes give the object `{"base64": "<text>"}`. A record with no header gives `[]`. A header name that is not valid UTF-8 gives `502 source_bad_response`.

Example: the headers `type=order` and `trace=<bytes FF 00>` give the text `[["type","order"],["trace",{"base64":"/wA="}]]`.

The decode of a key and of a value follows the member `key` or `value` of the query (7.41):

| Mode | Column type | Rule |
|---|---|---|
| `text` | `text` | The bytes MUST be valid UTF-8. Other bytes give `422 query_error` (rule below). |
| `json` | `json` | The bytes MUST be one JSON text of RFC 8259 in UTF-8, with a depth of 64 at most. The frame value is its compact JSON text. Other bytes give `422 query_error`. Only the value has this mode. |
| `base64` | `base64` | Any bytes. |

The compact JSON text. It is the text of the message without the blanks between the tokens. The order of the members, the text of each number and the escapes of each string stay as in the message. A name that two members of one object share is valid. A pointer (7.42) finds the first member with the name.

The rule of a decode fault. The server never repairs a key or a value. A fault gives `422 query_error` with `kafka_code` set to `null`. The message names the topic, the partition, the offset and the mode, and it holds no byte of the record. Example: "The value at orders/2/1234 is not valid UTF-8; use the mode base64.".

The time column of a time series. The column `time` of a `messages` query has the kind `time`. A field of the type `time_ms` or `time_s` (7.41) has it too. Hune does not change a number to a time: no rule like 7.16b exists for this kind. The format `time_series` of a panel (4.15) needs a column of the kind `time`, as for the other kinds (9.22). The page uses the first column of the kind `time`, so the author orders the columns with the member `columns` (7.41).

The value column. Each query type has one value column, which a reader of the frame can use as the value of a frame of one row. An alert does not read this column: 23.9 and 23.10 give the value of the frame of an alert query.

| Query type | Value column |
|---|---|
| `messages` | none: the frame has no scalar. |
| `offsets` | `count` |
| `lag` | `lag` |

### 7.16g The delta codec of a column

A request can ask the server to write a column of a frame as its first value and then the change from the previous value.
Dates and counters change by small steps, so the changes are short texts that repeat. The codec is lossless.

- The request header `X-Hune-Codec: delta` asks for the codec (6.3). Only the panel query (6.20) takes it. Without the
  header, the answer is the plain frame of 7.16.
- A column that the server codes has the member `codec` with the value `delta` in its item of `columns`. The array of
  this column in `values` has one item for each row, in the order of the rows.
- The first item that is not `null` is the first value, as the text of its digits. Each next item that is not `null` is a
  text: the change from the previous value. The decoder adds each change to the previous value. A `null` stays `null` and
  does not change the sum. A change is a decimal text with a minus sign when it is negative, such as `60`, `-1.5` or `0`.
- The page adds the decimals with exact decimal arithmetic. It never adds doubles. The decoder gives the cells that the
  plain answer has: a JSON number for `time` and `number`, and the exact text for `number_text`. A `number_text` text
  has the decimals of the first value.
- The server codes a column only when all these conditions are true:
  1. The kind is `time`, `number` or `number_text`.
  2. The column has 4 or more values that are not `null`.
  3. Each value is a plain decimal that matches `^-?[0-9]+(\.[0-9]+)?$` with at most 36 digits. A value with an exponent
     or the text `nan`, `inf` or `-inf` keeps the column plain.
  4. For `number_text`, all values have the same number of decimals.
  5. The coded cells, with their quote marks, are fewer bytes than the plain cells.
  6. The decoder of this section, run on the coded cells, gives back each value. For `number_text` the text is the same.
     For `time` and `number` the decimal value is the same.
- A column that does not meet a condition stays plain, with no member `codec`. A page MUST accept both forms in one answer.
- A page MUST treat the answer as a `source_bad_response` in two cases. A `codec` has another value than `delta`, or a
  cell is not a decimal text. The page MUST NOT show a value that it did not decode.
- The member `rows`, the member `stats` and the member `lookup` do not change. The frame of a lookup (7.97) and the
  preview (6.22) are always plain.

The tests are `FE-208` (the file `tests/frontend/vectors/FE-208-frame-delta.json`, which the Rust test reads too), the
Rust test `frame_delta` and the case B609.

The ClickHouse codecs are a guide for this choice. Hune applies a codec to the text of the JSON answer, not to the
storage of a column:

| ClickHouse codec | Data | Decision |
|---|---|---|
| `Delta` | Integers, times and counters | Done: the delta of this section, on exact decimals. It covers `time`, `number` and `number_text`. |
| `DoubleDelta` | Times with a constant step | Not done. A constant step already gives one repeated cell, which a general codec removes. A measure on 2026-12-05 showed no gain after compression. |
| `GCD` | Integers with a common divisor | Not done. The same measure showed no gain. |
| `Gorilla`, `FPC` | Floats | Not done. They work on the bits of a float, and JSON has no binary form. A base64 text costs 33% more. The decimal delta already covers a float that has few decimals. |
| `T64` | Integers of a small range | Not done. It trims bits, and a text has no fixed width. |
| `LZ4`, `ZSTD`, `ZSTD(n)` | Any data | Not done in a column. A browser has no decoder for them in a JSON array. A general codec belongs to the HTTP `Content-Encoding` of the whole answer, which the edge of the deployment can do (12.8a). |

### 7.17 Other users of the engine

- The preview (6.22) runs the pipeline of 7.2 on the draft SQL of its body. It has no etag check (no step 3). Section
  11 gives its access questions.
- The options route uses the pipeline of 7.14.
- The annotation route (6.21a) uses the pipeline of 7.37. It is the pipeline of 7.2 with no panel, no interval and no `max_data_points`.
- An alert run and an alert dry run (24.1, 24.11) run the pipeline of 7.2 on each alert query. They have no panel, no variable and no etag. The range comes from 23.5, and the interval from 23.6.
- The importer (15) compares the expansion with the `executedQueryString` of Grafana. Two differences are known and
  explained. Hune does not expand a macro or a placeholder in a comment. Hune escapes a value with `'` or `\`.

### 7.18 Checks at save

Hune runs these checks at save, at restore, at import and at `validate_only` (4.16, item 5). They come after the
validation of 4.36, on the SQL of each panel, each `query` variable and each annotation. Each fault is one item of `invalid_document`, in the form of
4.37. Its pointer names the SQL line, for example `/sections/0/panels/2/data/query/sql/5`. Its `line` and `column`
are `null` (4.37), and its message gives the column in the line.

The checks use the dialect of the source of the panel or the variable. 7.26 gives the changes of the dialect `postgres`.

The checks run on the SQL of each query of a panel: `data.query` and each item of `data.extra_queries`, hidden queries included. The pointer of a fault in an extra query is `/sections/0/panels/2/data/extra_queries/1/sql/5`. Item 9 gives `bad_reference` at the `source` of the query. A query uses the dialect of its own source, so one panel can hold queries of two dialects.

The checks also run on each query of an alert, with the profile "alert" of 23.4. A placeholder of warning 1 is then a fault with the code `not_permitted` (23.7). This holds for the checks of each kind: 7.26, 7.36, 7.47, 7.59, 7.66 and 7.89.

| Error | Code of 4.37 |
|---|---|
| 1. A lexer error (7.5). | `bad_format` |
| 2. A failure of the statement check (7.12) on the stored text. | `bad_format` |
| 3. A `$__name` in code that is not a macro or a built-in variable of 7.10. A macro with a format, such as `${__from:csv}`, is also in this item. | `bad_format` |
| 4. A macro with a wrong number of arguments (0, 1 or 2), or a macro with no argument followed directly by `(`. The second argument of `$__conditionalAll` is also in this item (7.10). | `bad_format` |
| 5. A macro that needs the interval (`$__timeInterval`, `$__timeInterval_ms`, `$__interval_s`, `$__interval_ms`) in the SQL of a variable or of an annotation. | `not_permitted` |
| 6. A placeholder in a heredoc. | `not_permitted` |
| 7. In code, a `${` that does not match the grammar of 7.6, or a format that 7.9 does not list. | `bad_format` |
| 8. A placeholder in a context that the table of 7.8 marks as a document error. This includes a format of the last group of 7.9 in code or in a quoted name. A placeholder of an open `custom` variable in a quoted name is in this item, because 7.8 treats the variable as a `query` variable. The pointer names the SQL line, as for each item of this table. | `not_permitted` |
| 9. A source id that the configuration does not declare (4.3, item 5). | `bad_reference` |
| 10. A candidate of 7.6a that is not the strict form `{name:Type}`. | `bad_format` |
| 11. A query parameter with a type outside the table of 7.6a. | `not_permitted` |
| 12. A query parameter whose name is not a variable of the document. | `bad_reference` |
| 13. A query parameter of a refused variable (7.6a): an `interval` variable, a variable with an `all_value`, a name that starts with `__`, or another kind. | `not_permitted` |
| 14. A query parameter whose type does not agree with the shape of its variable (7.6a). | `not_permitted` |
| 15. In one text: one name with two types, one variable in a query parameter and in a placeholder, or more than 32 names of query parameters. | `not_permitted` |
| 16. A candidate of 7.6a on a `postgres` source (7.26). | `not_permitted` |
| 17. The `source` of an `adhoc` variable is not a `clickhouse` source, or the source has no key `adhoc_columns` (4.10c). An undeclared source is item 9, at the member `source` of the variable. | `not_permitted` |
| 18. A key of an `adhoc` variable that the list `clickhouse "<id>".adhoc_columns` of its source does not hold. The pointer names the key, for example `/variables/3/keys/1`. | `not_permitted` |
| 19. `$__adhocFilters` in the SQL of a variable or of an annotation, on a `postgres` source, or in a query whose source has no `adhoc` variable (7.10a). | `not_permitted` |
| 20. `$__adhocFilters` inside the argument of another macro, or in a place where it is not one term of the top-level `AND` of the `WHERE` or `PREWHERE` clause of the outer statement (7.10a, rule 4). In such a place, a filter could add a row that the rest of the clause refuses. A format or an argument of the macro is item 3 or 4. | `not_permitted` |
| 21. A placeholder of 7.6 that names an `adhoc` variable (4.10c, rule 6). | `not_permitted` |

The items 10 to 16 use the same function as the run time (7.6a), so the save and the run agree. Their pointer names the line of the `{`.

The items 19 and 20 use the rules of the run time (7.10a), so the save and the run agree. A load of a stored document does not run them: a fault gives `422 sql_invalid` when the panel runs.

For an annotation, the pointer names the line of the member `sql` of the annotation, for example `/annotations/0/sql/2`. Item 5 applies to the SQL of an annotation as it applies to the SQL of a variable: `$__timeInterval`, `$__timeInterval_ms`, `$__interval_s` and `$__interval_ms` give `not_permitted`. The text of an annotation gets the checks of the kind of its source: 7.18 for `clickhouse`, 7.26 for `postgres`, 7.36 for `mongodb`, 7.47 for `kafka`, 7.59 for `prometheus`, 7.66 for `mysql` and 7.89 for `redis`. A kind that a later version adds to 8.2 gives `not_permitted` at `/annotations/<i>/source`, and no other check runs on the text of that annotation.

The load of a document (5.8) does not run these checks, because the configuration can change and the format does not
hold them. A fault of a loaded document gives `422 sql_invalid` or `404 not_found` when its panel runs (7.2).

Warnings, in the member `warnings` of 6.13 and 6.15:

1. A `$name` or `${name}` whose name is not a variable of the document.
2. A `[[name]]` whose name is a variable of the document.
3. A word `FINAL` at any depth, or a word `SETTINGS` at depth 0.
4. A macro name, or `$__interval`, `$__range`, `$__range_s` or `$__range_ms`, in a string or a quoted name. The text stays as it is, but Grafana replaces some of these names.
5. A `${name:format}` in a string, with the name of a variable of the document and a format that 7.9 does not list. The text stays as it is (7.6). The format `date` is an example.

6. A placeholder of 7.6 (`$name`, `${name}` or `${name:format}`) whose name is not a variable of the document, in a display text.

The display texts of warning 6 are the title of a section, and the title and the description of a panel. They are also the title of a panel link, and the title of a data link in the defaults or in an override. The message is `<placeholder as written> is not a variable of the document`. The pointer is the member of the text: `/sections/0/panels/2/title`, `/sections/0/panels/2/links/1/title`, `/sections/0/panels/2/fields/defaults/links/0/title` or `/sections/0/panels/2/fields/overrides/3/set/links/0/title`.

A name that starts with `__` gives no warning. A `${` that does not match 7.6 gives no warning. A `[[name]]` gives no warning. The warnings 6 come after the warnings 1 to 5, in document order (9.13).

A warning never stops a save.

The caps of the two lists (4.35). These rules apply to the faults and the warnings of this section and of 7.36:

- The faults of all the texts of a document are one list, in the order of the texts. The list holds at most `MAX_ERRORS` items. When it has `MAX_ERRORS` minus 1 faults and one more fault occurs, the list stops (4.36, step 7). Its last item has the code `too_many_errors`, and the checks make no more faults.
- The warnings of all the texts are one list, with the warnings 6 last. The list holds at most `MAX_WARNINGS` items. When it has `MAX_WARNINGS` minus 1 warnings and one more warning occurs, the checks add one last item and make no more warnings. Its pointer is `""` and its message is `the list stops here; it has 200 warnings at most`.
- In one SQL text, the items that stay are the items of the lowest positions, in the order of their position. In one MongoDB, Kafka or Redis text (7.36, 7.47, 7.89), they are the first items of the walk, in the order of their position.
- A message shows at most 200 characters of a placeholder, a name or a format of the text, as an error does (4.37). A longer value is cut and ends with `...`.

The checks of one text are linear in its length. A full list makes no more items, but the checks continue: a fault after a full list of warnings still stops the save.

### 7.19 SQL dialects

A source has a kind, and the kind gives the dialect of its SQL. The engine is one program with one dialect for each kind. The sections 7.5 to 7.18 describe the dialect `clickhouse`, 7.20 to 7.26 the dialect `postgres`, and 7.60 to 7.68 the dialect `mysql`. The dialects share the steps of 7.2, the placeholders of 7.6 and the variable rules of 7.7. They also share the formats of 7.9 and the property P of 7.11. A dialect changes only the items of this table.

| Item | `clickhouse` | `postgres` | `mysql` |
|---|---|---|---|
| Lexer | 7.5 | 7.20 | 7.61 |
| Line comment | `--` and `#` | `--` only | `#`, and `--` before a control byte or a space |
| Escape in a string | `\` and `'` get a backslash | `'` is doubled. A backslash is ordinary, except in an `E` string. | The quote mark is doubled, and `\` gets a backslash |
| Quoted name | `` ` `` and `"`, with a backslash escape | `"`, doubled | `` ` ``, doubled. `"` is a string. |
| Unicode spaces | Blank | Word bytes | Word bytes |
| Escape rules | 7.8 | 7.21 | 7.62 |
| Macros | 7.10 | 7.22, 7.23 | 7.63, 7.23 |
| Statement check | 7.12 | 7.25 | 7.65 |
| Checks at save | 7.18 | 7.26 | 7.66 |
| Frame types | 7.16 | 7.16a, 7.16b | 7.67, 7.68 |
| Client, limits, cancellation | 8.3 to 8.9 | 8a.4 to 8a.7 | 8e.4 to 8e.8 |
| Error map | 8.5 | 8a.8 | 8e.9 |
| Account | 8.12 | 8a.13 | 8e.14 |

The engine selects the dialect from the kind of the source of the query. At save, the kind comes from the configuration. The importer takes the kind from the type of the Grafana data source (15.9). An unknown source id has no dialect. The save then reports only item 9 of 7.18 and skips the other checks of that SQL.

The name scan. The format check of 4.34 and the answer of 6.14 find the variables that a query text names before they know a dialect. They use the name scan. A variable is named when a lexer (`clickhouse`, `postgres` or `mysql`) or the JSON reader finds its placeholder (7.6) in the text. The server is the only program that runs the name scan for a page of the viewer. The member `names` of 6.14 gives the result.

The name scan reads the text with the four readers and the lexer of PromQL (7.52), and it keeps the union of the answers.

The PromQL reader gives the names in the strings only. A placeholder in PromQL code never runs, and a reader of code would make a name of an SQL comment a false edge of 4.34. The first three readers read tokens. A `$name` in a string, or a `$tag$` inside a word, thus gives the same names as the run of a query. The JSON reader is for the text of a `mongodb` query (7.28), of a `kafka` query (7.39) and of a `redis` query (7.81). It reads each string of the text, keys included, and it decodes the escapes of the string before it looks for a placeholder.

The JSON reader accepts the formats of 7.34. A text that has no valid JSON string gives the same names as the two lexers give. The scan of the server does not check the format of a placeholder: it names `${x:unknown}` as `x`. The page scan of earlier versions did not read such a placeholder. This is an extra name, and an extra name is permitted.

The reader of `clickhouse` also reads the name of each `{name:` in code when the byte before the `{` is not `$`. This is the start of a query parameter of 7.6a. Thus a variable of a query parameter is a parent of a `query` variable (4.34), and the member `names` of 6.14 names it. The scan of the editor (`sqlscan.js`) reads the same form, so a preview sends its value.

The dependency scan. The member `names` of 6.14 uses a wider scan than the checks of 4.34. It keeps the union of the name scan and of the loose scan. The loose scan reads each placeholder form of 7.6 in the text with no lexer. Thus it reads a comment, a heredoc and a dollar quote too.

This makes one rule true by construction: the member `names` has each name that any reader of the text finds, whatever lexer the reader has. An extra name costs one run of a panel at most. The checks of 4.34, for example the check of cycles, use the name scan only. A stored document thus never becomes invalid because of the loose scan.

A golden test keeps the rule "never fewer". It holds the names that the page scan of earlier versions found for each document and each vector of the repository, in `tests/golden/names/`. The dependency scan MUST name each of them that can be a variable name (4.3). A name that only the server finds needs a reason in `tests/golden/names/extra.json`.

The union of the readers can find more names than one dialect needs. It never finds fewer. An extra name adds an edge to the graph of 4.34 and one more run of a panel. It changes no query. The check of 7.34 and 7.36 decides if a placeholder is valid for its place, for example a placeholder in a key.

The kind `mongodb` has no SQL dialect. Its query language is in 7.27 to 7.36, and it needs no column in the table above. The kind `kafka` has none either, and its query language is in 7.38 to 7.47. The kind `prometheus` has PromQL, and 7.50 to 7.59 give its lexer, its escape rules and its macros. The same holds for the kind `redis`, with its query language in 7.80 to 7.89. A JSON escape that a SQL lexer reads in another way cannot hide a name, because the JSON reader decodes the escape.

### 7.20 PostgreSQL lexer

The lexer of the dialect `postgres` follows `scan.l` of PostgreSQL 15 to 18. A position is a byte offset. The session has `client_encoding = UTF8` (8a.4), so a multibyte character never hides a quote mark. The vectors of this lexer are in the repository, in the letter notation of 7.5 with three more letters: `E` and `e` for a closed and an open `E` string, `O` for an operator, and `R` for a parameter.

| Token | Rule |
|---|---|
| Blank | A run of space, TAB, LF, CR, FF and VT. No other byte is a blank. A Unicode space is a word byte. |
| Line comment | Starts with `--`. Ends before the next LF or CR. A `#` starts no comment. |
| Block comment | From `/*` to `*/`. It nests, as in 7.5. |
| String | `'...'`. A doubled `''` is one quote mark of the text. A backslash is an ordinary byte. |
| E string | `E'...'` or `e'...'`, with the letter directly before the quote mark. A backslash escapes the next byte. A doubled `''` is also one quote mark. |
| Prefixed string | `B'...'`, `X'...'`, `N'...'` and `U&'...'`, in any case, with the prefix directly before the quote mark. It follows the rule of a string. The prefix is part of the token. |
| Continued string | A closing quote of a string, an `E` string or a prefixed string, then a gap, then an opening quote, continue the string, as in `scan.l`. The gap holds blanks and line comments, and it has a line end. See the rule below. |
| Quoted name | `"..."`. A doubled `""` is one quote mark. A backslash is an ordinary byte. `U&"..."` has the same rule, and its prefix is part of the token. |
| Dollar quote | `$tag$ ... $tag$`, or `$$ ... $$` with an empty tag. No escape. The tag starts with an ASCII letter, `_` or a byte from 0x80. It goes on with these bytes and digits. It has no `$`. |
| Parameter | `$` and one or more digits. |
| Number | As in 7.5. |
| Word | Starts with an ASCII letter, `_`, a byte from 0x80, or a `$` where no dollar quote and no parameter starts. Continues with these bytes, digits and `$`. |
| Operator | A run of the bytes `+ - * / < > = ~ ! @ # % ^ & \|`, the backtick and `?`. The run stops before `--` and before `/*`. A run of two bytes or more that ends in `+` or `-`, and holds none of `~ ! @ # % ^ & \|`, the backtick and `?`, loses its trailing `+` and `-` bytes, but keeps one byte at least. |
| Punctuation | Any other single byte, for example `, ( ) [ ] . ; :`. |

The rule of a continued string. The gap starts with spaces, TABs, VTs, FFs and line comments, and then it has one line end. After this line end it can hold blanks and line comments that end in a line end. The part after the gap is a token of its own, with the kind and the escape rule of the first part. The blanks and the comments of the gap are tokens. A block comment in the gap, or a gap with no line end, ends the string.

PostgreSQL 16 and later accept a VT before the line end. PostgreSQL 15 does not accept it. The lexer follows the newer rule, so a text with a VT at this place has two readings on PostgreSQL 15. Only an `E` string gives a different token list, because its next part keeps the backslash escape.

A prefix is read only at the start of a token. The text `xE'a'` is the word `xE` and the string `'a'`. A string, a quoted name, a dollar quote or a block comment that the text ends before it closes is a lexer error. At run time it gives `422 sql_invalid`, and at save it gives `422 invalid_document` (7.26).

| Text | Tokens | | Text | Tokens |
|---|---|---|---|---|
| `SELECT 1` | `W_N` | | `'a\'b'` | `Ss` |
| `'a''b'` | `S` | | `E'a\'b'` | `E` |
| `1 # x` | `N_O_W` | | `1 --x` | `N_L` |
| `$1` | `R` | | `$$a'b$$` | `H` |
| `$tag$a$$b$tag$` | `H` | | `a$b` | `W` |
| `U&"a"` | `Q` | | `x@-1` | `WON` |
| `a<-b` | `WOOW` | | `'a' 'b'` | `S_S` |
| `1` U+00A0 `2` | `NW` | | `/* a /* b */ c */` | `B` |

The tokens joined in order give the text again, with no gap. The text `'a\'b'` gives `Ss`: the string `'a\'`, and then the prefixed string `b'` that does not close.

The code tokens of 7.6 are the Blank, Word, Number, Operator, Parameter and Punctuation tokens. The engine finds placeholders in a string, in an `E` string and in a quoted name. A placeholder in a prefixed string, in a `U&` name or in a dollar quote is a document error (7.21).

### 7.21 PostgreSQL escape rules

The table of 7.8 gives the result for each context, selection and format. It holds for the dialect `postgres`, with the escape functions below. The session has `standard_conforming_strings = on` (8a.4), so a backslash in a standard string is an ordinary byte.

| Place of the placeholder | Escape of the value |
|---|---|
| Standard string `'...'` | `'` becomes `''`. A backslash stays. |
| E string `E'...'` | `\` becomes `\\`, and `'` becomes `''`. |
| Quoted name `"..."` | `"` becomes `""`. Only a `custom` variable (7.8). |
| Code, as a string literal | The value in `'...'`, with the escape of a standard string. |
| Prefixed string, `U&"..."`, dollar quote | A placeholder is a document error (7.26). |
| Comment | No change. |

- The formats `singlequote` and `sqlstring` give the same text in code: each value in `'...'` with `'` written `''`. A backslash stays as it is. Grafana writes `\'` for `singlequote`, which breaks a PostgreSQL literal.
- In a string, the formats of the last group of 7.9 build their text first. Then the escape of the kind of the string applies to the whole text.
- A value has no control character (7.7), so no other escape applies, and no value holds a NUL byte.
- The rows of 7.8 that name "the string escapes" use the escape of this table. The rows that name "the name escapes" use the escape of the quoted name.

The format `regex` writes a `\` before each of `\ ^ $ * + ? . ( ) | [ ] { } /`. PostgreSQL reads this text correctly as an advanced regular expression, so the format needs no change.

### 7.22 PostgreSQL macros

The macros of the dialect `postgres` restate the macros of the core data source `grafana-postgresql-datasource` of Grafana 12. `F`, `T`, `S` and `I` are the values of 7.10. `N1` is `from_ms` times 1,000,000, and `N2` is `to_ms` times 1,000,000. `G` is the interval of 7.23 in seconds.

`TS(t)` is the UTC time of the epoch milliseconds `t`, in the form RFC 3339 with the suffix `Z`. Its form is `YYYY-MM-DDTHH:MM:SS`, and then a `.` and the milliseconds when they are not 0. The milliseconds have no zero at their end.

| Macro | Arguments | Expansion |
|---|---|---|
| `$__time(expr)` | 1 | `expr AS "time"` |
| `$__timeEpoch(expr)` | 1 | `extract(epoch from expr) as "time"` |
| `$__timeFilter(expr)` | 1 | `expr BETWEEN 'TS(from_ms)' AND 'TS(to_ms)'` |
| `$__timeFrom` | 0 | `'TS(from_ms)'` |
| `$__timeTo` | 0 | `'TS(to_ms)'` |
| `$__timeGroup(expr, interval)` | 2 | `floor(extract(epoch from expr)/G)*G` |
| `$__timeGroupAlias(expr, interval)` | 2 | `floor(extract(epoch from expr)/G)*G AS "time"` |
| `$__unixEpochFilter(expr)` | 1 | `expr >= F AND expr <= T` |
| `$__unixEpochFrom` | 0 | `F` |
| `$__unixEpochTo` | 0 | `T` |
| `$__unixEpochNanoFilter(expr)` | 1 | `expr >= N1 AND expr <= N2` |
| `$__unixEpochNanoFrom` | 0 | `N1` |
| `$__unixEpochNanoTo` | 0 | `N2` |
| `$__unixEpochGroup(expr, interval)` | 2 | `floor((expr)/G)*G` |
| `$__unixEpochGroupAlias(expr, interval)` | 2 | `floor((expr)/G)*G AS "time"` |
| `$__interval_s`, `$__interval_ms`, `$__from`, `$__to` | 0 | As in 7.10. |
| `$__conditionalAll(condition, $variable)` | 2 | As in 7.10. |

The rules of 7.10 apply to the dialect `postgres`, with these changes:

- A macro expands only in code. A macro name in a string, a quoted name or a comment stays text. The save gives warning 4 (7.18).
- A macro of the table that has 0 arguments can also be written with empty parentheses, with blanks inside: `$__timeFrom()`. Grafana writes it so. The macros `$__interval_s`, `$__interval_ms`, `$__from` and `$__to` take no parentheses.
- The macros `$__timeGroup`, `$__timeGroupAlias`, `$__unixEpochGroup` and `$__unixEpochGroupAlias` take exactly 2 arguments. A third argument, the fill value of Grafana, gives the error "wrong number of arguments" (7.26, item 4). Hune does not fill the gaps of a series.
- A macro name of the dialect `clickhouse` that this table does not list is a document error: "$__name is not a macro of Hune". Examples: `$__timeFilter_ms`, `$__timeInterval`, `$__fromTime`, `$__dateFilter`.
- A variable query (7.14) or an annotation query (7.37) that names `$__interval_s`, `$__interval_ms`, or a group macro with the interval `$__interval`, is a document error. The other macros use the time range of the request.

The texts of the table are the texts of Grafana, so the parity tool of 15.14a compares them as they are. The expansion vectors of 16.13 hold each macro from the pinned Grafana. A difference between a vector and this table changes this table, in the same change as the vector. The known differences from Grafana are these:

- A macro in a string, a quoted name or a comment stays text. Grafana also removes a comment.
- The third argument of a group macro is refused.
- `$__interval` has a place only in 7.23, and it stands for `I` exactly. Grafana rounds it down to one unit.
- The text `G` has no exponent. Grafana writes `2.592e+06`.
- The macros `$__interval_s` and `$__conditionalAll` are not in Grafana.
- A macro with no argument can be written without parentheses.
- An argument can hold parentheses and commas.
- A free value is escaped by 7.21.

Worked example. The stored SQL is:

```sql
SELECT $__timeGroupAlias(created_at, $__interval), host, avg(load) AS load
FROM metrics.node_load
WHERE $__timeFilter(created_at) AND host IN ($host) AND env = '$env'
GROUP BY 1, host
ORDER BY 1
```

The request has the range of 7.3 and `max_data_points = 1200`, so `I = 20,000` and `G = 20`. The `multi` query variable `host` has the values `a1` and `b'2`. The `custom` variable `env` has the value `prod`. The final SQL is:

```sql
SELECT floor(extract(epoch from created_at)/20)*20 AS "time", host, avg(load) AS load
FROM metrics.node_load
WHERE created_at BETWEEN '2026-11-09T08:00:00Z' AND '2026-11-09T14:00:00Z' AND host IN ('a1','b''2') AND env = 'prod'
GROUP BY 1, host
ORDER BY 1
```

### 7.23 The interval argument of a group macro

The second argument of `$__timeGroup`, `$__timeGroupAlias`, `$__unixEpochGroup` and `$__unixEpochGroupAlias` is the interval. The engine expands the placeholders of the argument first (7.10). The result has exactly one token, in one of three forms:

1. A string of the form `'<n><unit>'`. The number `<n>` is a whole number of 1 or more, with no sign and no zero at its start. The unit is `ms`, `s`, `m`, `h`, `d`, `w`, `M` (30 days) or `y` (365 days), as in `gtime.ParseInterval` of Grafana. A text with two units (`1h30m`), a decimal (`1.5s`), or any other form is a document error.
2. The built-in `$__interval`, or `${__interval}`, with no format. It stands for `I` of 7.4.
3. The string `'$__interval'`, with no other text. It also stands for `I`. Grafana replaces the built-in inside the quote marks.

The second argument is one string token, or the text `$__interval` or `${__interval}`. A macro in the second argument is a document error.

The interval MUST be from 1 ms to 365 days. Another value is a document error. The engine does not read `$__interval` as a macro of 7.10. `$__interval` is valid in this place only. In any other place of code, it is a document error.

At save, the engine checks the shape of the stored argument: one string token, or `$__interval`. It checks the grammar of a string only when the string has no placeholder. At run time, it checks the grammar of the expanded text. A fault in a text that a variable gave is `422 variable_value_refused`, with the reason "The value is not an interval of 7.23". Another fault is `422 sql_invalid`.

The engine never copies the argument to the output. It writes `G`, from the numbers that it parsed. Thus a free value cannot change the structure of the statement.

`G` is the interval in seconds, in decimal. A whole number of seconds gives the integer: 300 for `'5m'`. A fraction gives the shortest decimal text with 3 decimals at most, for example `0.5` for `'500ms'` and `0.001` for `'1ms'`. The text never has an exponent.

| Interval | `G` |
|---|---|
| `'5m'` | `300` |
| `'1h'` | `3600` |
| `'1d'` | `86400` |
| `'500ms'` | `0.5` |
| `'1M'` | `2592000` |
| `$__interval`, with `I = 20,000` | `20` |
| `$__interval`, with `I = 200` | `0.2` |
| `'$step'`, with the `custom` variable `step` = `5m` | `300` |
| `'0s'`, `'1.5s'`, `'1h30m'`, `'400d'`, `x` | document error |

### 7.24 Expansion and the property P for PostgreSQL

The expansion of 7.11 runs with the lexer of 7.20 and the escape rules of 7.21. The property P changes in three points:

- String context: the range is inside one closed string token. This token has the kind of the original token: a standard string stays a standard string, and an `E` string stays an `E` string.
- Code context, numbers: the range is exactly a sequence of numbers with one `,` between two numbers. A number is one Number token, or one Operator token whose text is exactly `-`, directly followed by one Number token.
- Code context, string literals: the range is exactly a sequence of standard string tokens with no prefix, with one `,` between two strings.

In the two code cases, a token starts at the start of the range, and a token ends at its end. A range that starts inside a longer token fails. Thus a `-` that joins an operator, for example `@-`, fails. An `E`, `B`, `X`, `N` or `U&` prefix directly before the range also fails, because it joins the first string token.

Take the case of a final text that does not lex. The engine refuses the first free value that ends at or after the start of the token that does not close. The error is `422 variable_value_refused`. If no free value is there, the error is `422 sql_invalid`.

Example: the SQL `WHERE n = E$name` with the free value `\` gives `WHERE n = E'\'`. The lexer reads an `E` string that does not close at that place. P fails and nothing runs. The SQL `WHERE x @$v` with the free value `-5` gives `@-5`. The operator `@-` starts before the range, so P fails.

The seeded random tests of 16.4 include the hostile pieces of this dialect: `E'` strings, dollar quotes, `U&` forms, nested comments, `#`, a backslash before a quote mark, Unicode spaces, and the operator runs of 7.20. The test C03 has its twin PS03 (16.9a).

### 7.25 PostgreSQL statement check

The engine checks the statement at save, on the stored text, and at run time, on the final text. The depth counts `(`, `[` and `{` punctuation tokens. Words compare with ASCII letters folded to upper case. A quoted name is not a word, so `"update"` is a name and not a refused word.

1. The engine skips blanks, comments and `(` tokens at the start. The first word MUST be `SELECT`, `WITH`, `VALUES` or `TABLE`.
2. The text holds one statement. A `;` at depth 0 is permitted only as the last token that is not a blank or a comment. A `;` inside a `(`, `[` or `{` is refused. The server also refuses a second statement, because the client sends the text in a Parse message only (8a.5).
3. These words are refused at any depth: `INTO`, `INSERT`, `UPDATE`, `DELETE` and `MERGE`. They close `SELECT INTO`, a CTE that changes data, and the clause `FOR UPDATE` that locks rows.
4. A word `FOR` followed by `UPDATE`, `SHARE`, `NO` or `KEY` is refused at any depth. This closes `FOR SHARE`, `FOR NO KEY UPDATE` and `FOR KEY SHARE`.
5. A Parameter token (`$1`) is refused. Hune sends no parameter.
6. A prefix `U&` before a quote mark or a double quote is refused. The escape of this form can hide a name.
7. A call of a refused function is refused. A call is a word, or a quoted name, followed by `(` after blanks and comments. A quoted name matches a refused function in all letter cases. The list is below.
8. A token that does not close is refused.

The list of refused functions is closed. It is a defence in depth: the role of 8a.13 is the boundary. A refused name stops the query before it runs, and the message names the function.

| Hazard | Refused names |
|---|---|
| Time | `pg_sleep`, `pg_sleep_for`, `pg_sleep_until` |
| Session state | `set_config` |
| Signals to other sessions | `pg_cancel_backend`, `pg_terminate_backend` |
| Notifications | `pg_notify` |
| Advisory locks | each name that starts with `pg_advisory_` or `pg_try_advisory_` |
| Files of the server | `pg_read_file`, `pg_read_binary_file`, `pg_ls_dir`, `pg_stat_file`, `lo_import`, `lo_export` |
| Other servers | each name that starts with `dblink` |
| SQL text from a string | `query_to_xml`, `query_to_xml_and_xmlschema`, `query_to_xmlschema`, `cursor_to_xml`, `cursor_to_xmlschema`, `ts_stat`, `ts_rewrite`, `connectby`, `xpath_table`, and each name that starts with `crosstab` |
| Server administration | `pg_reload_conf`, `pg_rotate_logfile`, `pg_switch_wal`, `pg_promote`, `pg_create_restore_point`, `pg_logical_emit_message` |

The functions of the row "SQL text from a string" run the text of a string argument as SQL, with the rights of the role. The check cannot read this text. `ts_stat` and `ts_rewrite` are in each PostgreSQL install, and `PUBLIC` can run them by default. They can call `pg_sleep`, `pg_terminate_backend` and `pg_logical_emit_message` without one of these names in the outer text. The functions `crosstab*`, `connectby` and `xpath_table` come from the contrib modules `tablefunc` and `xml2`. The role of 8a.13 MUST have no `EXECUTE` right on all of them (check R7).

A failure gives `422 sql_invalid` at run time and `422 invalid_document` at save. The check has limits that no client can remove. A function can run without its name in the text. Three ways exist: a cast (`'pg_sleep'::regproc`), a function that an administrator wrote, and a name that the list does not hold. Heavy SQL, such as a large join or a recursive query, uses CPU without a refused name. The limits of 8a.6 and 8a.7 and the role of 8a.13 close these cases.

| SQL | Result |
|---|---|
| `SELECT 1` | Accepted. |
| `(SELECT 1) UNION ALL (SELECT 2)` | Accepted. |
| `WITH x AS (SELECT 1) SELECT * FROM x;` | Accepted. |
| `VALUES (1), (2)` | Accepted. |
| `TABLE metrics.node_load` | Accepted. |
| `SELECT 1 AS "update"` | Accepted: a quoted name. |
| `SELECT 1; SELECT 2` | Refused: two statements. |
| `SHOW server_version` | Refused: the first word. |
| `EXPLAIN SELECT 1` | Refused: the first word. |
| `DO $$ BEGIN END $$` | Refused: the first word. |
| `CALL p()` | Refused: the first word. |
| `SET statement_timeout = 0` | Refused: the first word. |
| `LISTEN ch`, `NOTIFY ch`, `LOCK TABLE t`, `PREPARE p AS SELECT 1` | Refused: the first word. |
| `COPY t TO PROGRAM 'id'` | Refused: the first word. |
| `SELECT * INTO t2 FROM t` | Refused: `INTO`. |
| `WITH d AS (DELETE FROM t RETURNING *) SELECT * FROM d` | Refused: `DELETE`. |
| `SELECT * FROM t FOR UPDATE` | Refused: `UPDATE`. |
| `SELECT * FROM t FOR SHARE` | Refused: `FOR SHARE`. |
| `SELECT pg_sleep(10)` | Refused: `pg_sleep`. |
| `SELECT * FROM ts_stat('SELECT pg_sleep(60)::text::tsvector')` | Refused: `ts_stat`. |
| `SELECT pg_catalog."pg_sleep" (10)` | Refused: `pg_sleep`. |
| `SELECT set_config('statement_timeout', '0', false)` | Refused: `set_config`. |
| `SELECT $1` | Refused: a parameter. |
| `SELECT U&"d\0061t\0061"` | Refused: `U&`. |
| `-- only a comment` | Refused: no first word. |

### 7.26 Checks at save for PostgreSQL

The checks of 7.18 run with the dialect of the source of the panel, of the variable or of the annotation. The table gives the items with a change. The other items, and the warnings 1, 2, 4, 5 and 6, are the same.

| Item of 7.18 | Change for `postgres` |
|---|---|
| 1 | A lexer error of 7.20. |
| 2 | A failure of the statement check of 7.25 on the stored text. This includes a refused word, a refused function, a parameter and a `U&` form. |
| 3 | A `$__name` that the table of 7.22 does not list. The text "$__name is not a macro of Hune" is the message. |
| 4 | A macro with a wrong number of arguments. A group macro with a third argument is in this item. An interval argument with a wrong shape or a wrong string (7.23) is in this item. |
| 5 | In the SQL of a variable or of an annotation: `$__interval_s`, `$__interval_ms`, or a group macro with the interval `$__interval`. |
| 6 | A placeholder in a dollar quote. |
| 8 | Also a placeholder in a prefixed string (`B`, `X`, `N`, `U&`) or in a `U&"..."` name. |
| 10 to 15 | Do not apply. Item 16 applies: each candidate of 7.6a gives `not_permitted`, because query parameters are a form of ClickHouse. At run time, a candidate gives `422 sql_invalid`. |
| 19 | `$__adhocFilters` gives `not_permitted`, because the ad hoc filters are a form of ClickHouse (7.10a). At run time, it gives `422 sql_invalid`. |

The items 6 and 8 for these places apply only when the name is a variable of the document. A placeholder with another name gives warning 1 of 7.18.

Warning 3 of 7.18 (`FINAL`, `SETTINGS`) does not apply to the dialect `postgres`. This dialect has no other warning of its own.

### 7.27 The MongoDB query language: scope and status

The kind `mongodb` is the third kind of data source. It follows the steps of 8.14. This section and 7.28 to 7.36 give its query language. Section 8b gives its client, its limits, its probe and its account. Section 13 gives its keys (13.12b).

- The query is data, not code. It is one JSON object with a closed grammar. It has no JavaScript, no shell syntax and no text that the server reads as code.
- The document format does not change (4.15). The member `sql` of a panel query or of a variable holds the lines of the JSON text. There is no new `format_version` and no new optional member.
- The engine selects this language from the kind of the source (7.19). The steps of 7.2 apply, with the changes of 7.35.
- The grammar is an allowlist. A stage, an operator or a form that 7.31 does not list is refused. 7.32 lists the refused names that matter most, so that each message is exact.
- The checks of this language are a defence in depth. The boundary is the user of 8b.13 and the read-only connection of 8b.5.
- This section is the design for the milestone MMG (18.10b). The security choices of this section are open questions (19.33). Each open question has the default that this section states.
- The macros and the formats of 7.34 restate the Grafana plugin `haohanyang-mongodb-datasource` 0.5.0. They are NOT checked against a real plugin yet. The vectors of 16.13 decide.

### 7.28 The query text and its JSON profile

The query text is the SQL lines of the panel, joined with one LF between two lines (7.2, step 8). It is one JSON text with one object. The parser is in `hune-core`. It needs no MongoDB crate. It reads the text with the profile J of the table. A value of the tree is one of: null, boolean, Int32, Int64, Double, Decimal128, string, Date, ObjectId, array, object.

| Rule | Text |
|---|---|
| J1 | The text is UTF-8 with no byte order mark. It follows RFC 8259. The blank bytes are space, TAB, LF and CR. A comment, a trailing comma and a value after the first one are errors. |
| J2 | A duplicate member name in one object is an error. |
| J3 | A string holds no U+0000. A key holds no U+0000. |
| J4 | An integer literal with no fraction and no exponent is an Int32 when it is in the range of Int32, else an Int64 when it is in the range of Int64. A larger literal is an error. `-0` is the Int32 0. |
| J5 | A literal with a fraction or an exponent is a Double. It MUST be finite. |
| J6 | A typed object (the table below) is one value. Another object whose member names start with `$` is a stage or an operator object (7.30). |

The typed objects are a closed subset of Extended JSON v2. They are the only way to write a Date, an ObjectId, an Int64 above 2^31 and a Decimal128 in the text. The four names `$date`, `$oid`, `$numberLong` and `$numberDecimal` are never an operator.

| Form | Type | Rule |
|---|---|---|
| `{"$date": "<text>"}` | Date | `YYYY-MM-DDTHH:MM:SS` with 0 to 3 decimals and the suffix `Z`. A real UTC date from 0001-01-01 to 9999-12-31. |
| `{"$date": {"$numberLong": "<digits>"}}` | Date | Epoch milliseconds. The text matches `^-?[0-9]{1,16}$`. |
| `{"$oid": "<hex>"}` | ObjectId | 24 hexadecimal digits. The value keeps no case: it is stored as 12 bytes. |
| `{"$numberLong": "<digits>"}` | Int64 | The text matches `^-?[0-9]{1,19}$` and fits in an Int64. |
| `{"$numberDecimal": "<text>"}` | Decimal128 | The text matches `^-?[0-9]+(\.[0-9]+)?([eE][+-]?[0-9]+)?$` and has at most 34 digits. No `NaN` and no `Infinity`. |

Another form of Extended JSON is refused: `$binary`, `$uuid`, `$regularExpression`, `$timestamp`, `$code`, `$codeWScope`, `$symbol`, `$minKey`, `$maxKey`, `$undefined`, `$dbPointer`, `$numberInt` and `$numberDouble`. A regular expression is written with the operator `$regex` (7.31).

The limits of the parser are constants in `crates/hune-core/src/mongo/limits.rs`. They are not keys of the configuration, so that a text is valid on every instance. A breach gives `422 sql_invalid` at run time and `422 invalid_document` at save, with the code `too_deep` or `too_large` of 4.37.

| Constant | Value | Applies to |
|---|---|---|
| `MAX_QUERY_DEPTH` | 32 | The depth of objects and arrays. The top object has depth 1. |
| `MAX_QUERY_NODES` | 100,000 | The values of the tree. |
| `MAX_QUERY_STAGES` | 64 | The stages at all depths. A stage of a nested pipeline counts. |
| `MAX_PIPELINE_DEPTH` | 3 | The levels of nested pipelines (`$facet`, `$lookup`, `$unionWith`). |
| `MAX_QUERY_KEY_BYTES` | 256 | One key. |
| `MAX_QUERY_STRING_BYTES` | 16,384 | One string value. |
| `MAX_QUERY_ARRAY_ITEMS` | 10,000 | One array. |
| `MAX_REGEX_BYTES` | 1,024 | The pattern of one `$regex`. |

The stored text has at most `MAX_SQL_BYTES` (4.35). Each error of the parser or of the grammar has a pointer in the form of 4.37. It names the SQL line that holds the fault, for example `/sections/0/panels/2/data/query/sql/5`. Its `line` and `column` are `null`. The message gives the JSON pointer inside the query text, for example `/aggregate/2/$out`, and the column in the line.

### 7.29 The top object and the commands

The text is one object. It has exactly these members. An unknown member is an error (item L3 of 7.36).

| Member | Type | Rule |
|---|---|---|
| `collection` | text | Necessary. A collection of the key `collections` of the source (7.33). |
| `database` | text | Optional. A database of the key `databases` of the source. When it is absent, the query uses the first name of `databases`. |
| `aggregate` | array | A pipeline: 1 to 64 stages (7.30, 7.31). |
| `find` | object | The members `filter`, `projection`, `sort`, `skip` and `limit`, all optional (below). |

The object MUST have exactly one of `aggregate` and `find`.

| Member of `find` | Rule |
|---|---|
| `filter` | A filter object of the context Q (7.30). The default is the empty object. |
| `projection` | An object. Each value is `0`, `1`, `true` or `false`. A mix of inclusion and exclusion is an error, except for `_id`. |
| `sort` | An object with 1 to 32 keys. Each value is `1` or `-1`. |
| `skip` | An integer from 0 to 1,000,000,000. |
| `limit` | An integer from 1 to 1,000,000,000. |

The members `skip` and `limit` of `find` are integer literals. They hold no placeholder and no macro. A query on `find` has the same limits and the same frame as a query on `aggregate`. A count is a `$count` stage of `aggregate`. Hune sends no `count` command, no `distinct` command and no `mapReduce` command.

The command that Hune sends is made from this object and from the values of Hune. An author cannot set any of them. Section 8b.5 gives the whole command.

| Option of the command | Value |
|---|---|
| `allowDiskUse` | `false`. A stage that needs more memory than the server permits fails (8b.8). |
| `maxTimeMS` | The effective `max_execution_time` in milliseconds (8b.7). |
| `cursor.batchSize` | `min(1000, R + 1)`. `R` is the effective `max_result_rows` (8b.6). |
| `readConcern` | `{"level": "local"}`. |
| `comment` | The attribution document of 8b.11. |
| The last stage of `aggregate`, or `limit` of `find` | A `$limit` of `R + 1` rows (8b.6). For `find`, it is `min(limit, R + 1)`. |
| `hint`, `collation`, `let`, `explain`, `writeConcern`, `bypassDocumentValidation` | Never sent. |

Example. A time series of the mean load of each host, for the range of 7.3:

```json
{
  "collection": "node_load",
  "aggregate": [
    { "$match": { "ts": { "$gte": "$__timeFrom", "$lte": "$__timeTo" }, "host": { "$in": "${host:json}" } } },
    { "$group": {
        "_id": { "t": { "$dateTrunc": { "date": "$ts", "unit": "second", "binSize": "$__interval_s" } }, "host": "$host" },
        "load": { "$avg": "$load" } } },
    { "$project": { "_id": 0, "time": "$_id.t", "host": "$_id.host", "load": 1 } },
    { "$sort": { "time": 1 } }
  ]
}
```

### 7.30 Grammar of the tree

The grammar has four contexts. Q is a filter. E is an expression. A is an accumulator. W is a window operator. The rules apply to the tree of the text before the expansion and to the tree after it (7.35).

1. G1. A key that starts with `$` is a stage name or an operator name. It MUST be in the table of 7.31 for its context. Else it is refused (7.32).
2. G2. A key that does not start with `$` is a field name. It has 1 to 256 bytes. It holds no `$`, no U+0000 and no control character. A `.` separates the steps of a path. No step is empty and no step starts with `$`.
3. G3. In the context E, an object with exactly one key that starts with `$` is an operator expression. An object with no key that starts with `$` is a literal object, and each value is an expression. An object with both kinds of key is an error.
4. G4. In the context Q, the keys of an object are field names, `$and`, `$or`, `$nor` and `$expr`. The value of a field name is a literal, or an object whose keys all start with `$` and are operators of Q. A literal object has no key that starts with `$` at any depth.
5. G5. `$and`, `$or` and `$nor` take an array of 1 to 32 objects of Q. `$expr` takes an expression of E.
6. G6. A stage is an object with exactly one key. Each stage has the argument of its row in 7.31. A member that the row does not name is an error.
7. G7. A string value that starts with `$$` is a variable reference. The names `ROOT`, `CURRENT` and `REMOVE` are permitted. A name that starts with a lower-case letter is permitted: it names a variable that `$let`, `$map`, `$filter`, `$reduce` or `$lookup` defines. Another name is refused, for example `$$NOW` and `$$CLUSTER_TIME`.
8. G8. A string value that starts with `$` and not `$$` is a field path of the document. It follows G2 for each step. A string that starts with `$__` is a macro (7.34), or it is an error.
9. G9. A nested pipeline (`$facet`, `$lookup`, `$unionWith`) has the same stages as the top pipeline. The stage `$facet` is not permitted in a nested pipeline. A `$lookup` is not permitted at the third level of nested pipelines.
10. G10. The arity and the types of the arguments of an operator are the checks of the server. Hune checks the names, the contexts, the limits of 7.28 and the shapes of 7.31 only. A fault that only the server sees gives `422 query_error` (8b.8).

An operator that exists in a newer server but not in the oldest supported release (8b.14) is in the table with its first release. A server that does not know it refuses the query with the code 168 or 40324, and Hune maps it as `query_error`.

### 7.31 Allowed stages and operators

The names below are the whole allowlist. Each other name is refused.

Stages of `aggregate`:

| Stage | Argument |
|---|---|
| `$match` | A filter object (Q). |
| `$project` | An object. Each value is `0`, `1`, `true`, `false` or an expression (E). |
| `$addFields`, `$set` | An object. Each value is an expression (E). |
| `$unset` | A field name, or an array of 1 to 64 field names. |
| `$group` | An object with the member `_id` (an expression) and 0 to 64 other members. Each other member is an accumulator (A): an object with one operator. |
| `$sort` | An object with 1 to 32 keys. Each value is `1` or `-1`. |
| `$limit` | An integer from 1 to 1,000,000,000. |
| `$skip` | An integer from 0 to 1,000,000,000. |
| `$count` | A field name with no `.` and no `$`. |
| `$unwind` | A field path, or an object with the members `path`, `includeArrayIndex` and `preserveNullAndEmptyArrays`. |
| `$replaceRoot` | An object with the member `newRoot` (E). |
| `$replaceWith` | An expression (E). |
| `$sortByCount` | An expression (E). |
| `$bucket` | An object with `groupBy` (E), `boundaries` (2 to 1000 literals), `default` (a literal) and `output` (A members). |
| `$bucketAuto` | An object with `groupBy` (E), `buckets` (an integer from 1 to 1000) and `output` (A members). |
| `$facet` | An object with 1 to 16 members. Each value is a pipeline. Not permitted in a nested pipeline. |
| `$setWindowFields` | An object with `partitionBy` (E), `sortBy` and `output`. Each `output` member is an object with one operator of W and an optional `window`. |
| `$densify` | An object with `field`, `partitionByFields` and `range`. |
| `$fill` | An object with `partitionBy`, `partitionByFields`, `sortBy` and `output`. |
| `$lookup` | Form 1: `from`, `localField`, `foreignField`, `as`. Form 2: `from`, `let`, `pipeline`, `as`. The value `from` is a text of the key `collections` (7.33). The member `from` is never an object. |
| `$unionWith` | A text of the key `collections`, or an object with `coll` (that text) and `pipeline`. |

Operators of the context Q (the filter):

| Family | Names |
|---|---|
| Comparison | `$eq`, `$ne`, `$gt`, `$gte`, `$lt`, `$lte`, `$in`, `$nin` |
| Logic | `$and`, `$or`, `$nor`, `$not`, `$expr` |
| Element and array | `$exists`, `$type`, `$size`, `$all`, `$elemMatch`, `$mod` |
| Text | `$regex` with the optional `$options` (the letters `i`, `m`, `s` and `x` only) |

Operators of the context E (the expression):

| Family | Names |
|---|---|
| Comparison and logic | `$eq`, `$ne`, `$gt`, `$gte`, `$lt`, `$lte`, `$cmp`, `$and`, `$or`, `$not`, `$in`, `$cond`, `$ifNull`, `$switch` |
| Arithmetic | `$add`, `$subtract`, `$multiply`, `$divide`, `$mod`, `$abs`, `$ceil`, `$floor`, `$round`, `$trunc`, `$sqrt`, `$pow`, `$exp`, `$ln`, `$log`, `$log10` |
| String | `$concat`, `$substrBytes`, `$substrCP`, `$toLower`, `$toUpper`, `$trim`, `$ltrim`, `$rtrim`, `$split`, `$strLenBytes`, `$strLenCP`, `$strcasecmp`, `$indexOfBytes`, `$indexOfCP`, `$replaceOne`, `$replaceAll`, `$regexMatch`, `$regexFind`, `$regexFindAll` |
| Array | `$arrayElemAt`, `$first`, `$last`, `$size`, `$slice`, `$concatArrays`, `$filter`, `$map`, `$reduce`, `$isArray`, `$reverseArray`, `$range`, `$zip`, `$arrayToObject`, `$objectToArray`, `$sortArray`, `$firstN`, `$lastN`, `$maxN`, `$minN`, `$indexOfArray` |
| Set | `$setUnion`, `$setIntersection`, `$setDifference`, `$setEquals`, `$setIsSubset`, `$anyElementTrue`, `$allElementsTrue` |
| Date | `$dateTrunc`, `$dateAdd`, `$dateSubtract`, `$dateDiff`, `$dateFromParts`, `$dateFromString`, `$dateToString`, `$dateToParts`, `$year`, `$month`, `$dayOfMonth`, `$dayOfWeek`, `$dayOfYear`, `$hour`, `$minute`, `$second`, `$millisecond`, `$week`, `$isoWeek`, `$isoWeekYear`, `$isoDayOfWeek`, `$toDate` |
| Type | `$convert`, `$toInt`, `$toLong`, `$toDouble`, `$toDecimal`, `$toString`, `$toBool`, `$toObjectId`, `$isNumber`, `$type` |
| Object and variable | `$mergeObjects`, `$getField`, `$setField`, `$unsetField`, `$literal`, `$let` |

Operators of the context A (the accumulator): `$sum`, `$avg`, `$min`, `$max`, `$count`, `$first`, `$last`, `$push`, `$addToSet`, `$stdDevPop`, `$stdDevSamp`, `$top`, `$bottom`, `$topN`, `$bottomN`, `$firstN`, `$lastN`, `$maxN`, `$minN`, `$median`, `$percentile`, `$mergeObjects`.

Operators of the context W: the names of A, and `$rank`, `$denseRank`, `$documentNumber`, `$shift`, `$derivative`, `$integral`, `$expMovingAvg`, `$covariancePop`, `$covarianceSamp`, `$locf`, `$linearFill`.

The operators `$median`, `$percentile`, `$sortArray`, `$top`, `$bottom` and the others of the table exist from the release 7.0 (8b.14).

### 7.32 Refused stages, operators and forms

Each name below gives the message `<name> is not permitted in a MongoDB query of Hune`, and the reason. A name that is in no table is refused with the same message.

| Names | Reason |
|---|---|
| `$out`, `$merge` | They write to a collection. |
| `$function`, `$accumulator`, `$where` | They run JavaScript on the server. `$expr` is permitted only with the operators of 7.31, so `$expr` with `$function` fails at the name. |
| `mapReduce`, `$code`, `$codeWScope` | Server-side JavaScript in any other form. |
| `$currentOp`, `$listSessions`, `$listLocalSessions`, `$listSampledQueries`, `$queryStats`, `$planCacheStats` | They show the work of other users, or of the server. |
| `$collStats`, `$indexStats`, `$listCatalog`, `$listSearchIndexes` | They show the size, the use and the structure of the server. |
| `$changeStream`, `$changeStreamSplitLargeEvent` | They open a stream that does not end. |
| `$graphLookup` | It is a recursive join. |
| `$lookup` or `$unionWith` with a collection that the key `collections` does not list, with `from` as an object (another database), or with no `from` | The query leaves the allowlist (7.33). |
| `$search`, `$searchMeta`, `$vectorSearch`, `$documents`, `$geoNear`, `$redact`, `$text`, `$jsonSchema` | Not needed, or they need a server feature that the role cannot check. |
| `$sample`, `$sampleRate`, `$rand` | The result is not the same at each run. |
| `$$NOW`, `$$CLUSTER_TIME`, `$$USER_ROLES`, `$$SEARCH_META` | The time is a macro of 7.34. The others show the server or the role. |
| `$meta`, `$comment`, `$natural`, each name that starts with `$_` | Internal or not needed. |
| Each member of the top object that 7.29 does not list, for example `allowDiskUse`, `hint`, `collation`, `let`, `readConcern` and `maxTimeMS` | An author cannot change the command of Hune. |
| Each Extended JSON form that 7.28 does not list | The value type is not needed. |

### 7.33 Collections and databases

- The key `databases` of the block (13.12b) is the list of the databases that a query can read. The key `collections` is the list of the collections that a query can name. A name of `collections` is valid in each database of `databases`.
- Each of these names MUST be on the list: the member `collection`, the member `from` of `$lookup`, and the name of `$unionWith`. The comparison is exact and it is case-sensitive.
- A `$lookup` and a `$unionWith` read the database of the query. They never read another database.
- The checks run at save, with the configuration of that moment, and again at run time. A name that is not on the list gives `422 invalid_document` with the code `bad_reference` at save, and `422 sql_invalid` at run time.
- The lists are a defence in depth. The role of 8b.13 has the `read` role on the databases, so it can read each collection of them. The list is stricter than the role.
- No wildcard exists in the lists. A new collection needs a change of the configuration.

### 7.34 Variables and macros for MongoDB

The variables of the document (4.7 to 4.11) and the values of a request (7.7) keep their rules. The engine puts a value in the parsed tree as a typed value. It never writes a value in the text of the query. Thus a value can become a leaf of the tree, and nothing else. It can never become a key, a stage name, an operator name, a field path or a collection name.

The macros are built-in names. A string value that is exactly one macro, as `$__timeFrom` or `${__timeFrom}`, becomes the typed value of the table. The time model of 7.3 and the interval of 7.4 give `from_ms`, `to_ms`, `I` and `S`.

| Macro | Typed value |
|---|---|
| `$__timeFrom` | The Date of `from_ms`. |
| `$__timeTo` | The Date of `to_ms`. |
| `$__from` | The Int64 `from_ms`. |
| `$__to` | The Int64 `to_ms`. |
| `$__interval_ms` | The Int64 `I`. |
| `$__interval_s` | The Int64 `S`. |

A macro name inside a longer string stays text. Another name that starts with `$__` is an error. A macro in a key is an error (G2). A variable query (7.14) or an annotation query (7.37) that names `$__interval_ms` or `$__interval_s` is an error, as in 7.10.

The one macro form with a format is the placeholder of the keys in the text of a lookup: `${__keys:json}`, `${__keys:json_number}` or `${__keys:json_oid}` (7.92).

Each macro has a type, and a place accepts it only when the type fits:

- `$__timeFrom` and `$__timeTo` are Date values. A place that needs an integer, a boolean, a sort direction or a projection flag refuses them.
- `$__from` and `$__to` are Int64 values. A place that needs an integer refuses them.
- Of the places that need an integer, only `$limit`, `$skip` and `$size` accept `$__interval_ms` and `$__interval_s`.
- A place that needs a text accepts no macro. A pattern of `$regex` is such a place.

A placeholder is a form of 7.6 in a string value. Its name MUST be a variable of the document, else the text stays. A string such as `"$host"` is thus a placeholder when `host` is a variable of the document, and a field path when it is not. A placeholder in a key is an error, because a key holds no `$` (G2).

A placeholder is also an error in a place that names an object of the server. These name places are `collection`, `database`, `from`, `as`, `localField`, `foreignField` and `coll`. They are also these places: the path and `includeArrayIndex` of `$unwind`, the name of `$count`, the names of `$unset` and `newRoot`. The `field` and `partitionByFields` of `$densify` are name places too. So are the `partitionByFields` of `$fill`, the `as` of `$map` and `$filter`, and the `field` of `$getField`, `$setField` and `$unsetField`. A plain string that is the whole argument of `$getField`, `$setField` or `$unsetField` is also a name place.

A string value has one of three shapes:

1. The string is exactly one placeholder (`$name`, `${name}` or `${name:format}`). It is a whole-leaf placeholder. The format of the table gives the typed value. This string takes only the formats of the first table below. The format `csv` needs a longer string.
2. The string holds a placeholder in a longer text. It is an embedded placeholder. The result is a string. The formats of the second table apply.
3. The string holds no placeholder. It is a literal. A literal that starts with `$` is a field path or a variable reference (G7, G8).

A stored string that starts with `$` and that is not a whole-leaf placeholder MUST NOT hold a placeholder. This closes a field path that a value completes, such as `"$a_${x}"`. To write the field path of a field that has the name of a variable, write `"$$CURRENT.name"`.

Formats of a whole-leaf placeholder:

| Format | Selection | Typed value | Value rule |
|---|---|---|---|
| none or `text` | One value or `all_value` | A string. | Any value of 7.7. |
| `number` | One value or `all_value` | An Int32, an Int64 or a Double. | The number grammar of 7.7. An integer in the range of Int64 gives an integer. Else a Double. |
| `date` | One value or `all_value` | A Date. | `YYYY-MM-DDTHH:MM:SS[.fff]Z`, or 1 to 16 digits that give epoch milliseconds. |
| `oid` | One value or `all_value` | An ObjectId. | 24 hexadecimal digits. |
| `bool` | One value or `all_value` | A boolean. | The text `true` or `false`. |
| `json` | A list, or one value | An array of strings. | Each value of 7.7. |
| `json_number` | A list, or one value | An array of numbers. | Each value follows the format `number`. |
| `json_oid` | A list, or one value | An array of ObjectIds. | Each value follows the format `oid`. |

A list with no format in a whole-leaf placeholder is an error. A value that breaks its rule gives `422 variable_value_refused` with the reason. A list with 0 values gives the empty array. An array that comes from a placeholder is one element of the array that holds it: the format `json` in `"$in": "${host:json}"` gives `"$in": ["a","b"]`.

Formats of an embedded placeholder:

- One value takes no format, `raw` or `csv`. A list takes `csv`.
- Both take `json`, `pipe`, `regex`, `glob`, `lucene`, `percentencode`, `queryparam`, `distributed`, `doublequote`, `html` and `text`, as 7.9 gives them.
- The engine builds the text of the format, and it inserts the text in the string. No other escape applies, because the tree holds the string as a value.
- A list with no format, or with `raw`, is an error. The formats `singlequote` and `sqlstring` are errors.
- The format `regex` gives a text that a regular expression of the server reads as a literal.

The author of a regular expression writes `{"$regex": "^${host:regex}$", "$options": "i"}`. A pattern above `MAX_REGEX_BYTES` after the expansion gives `422 variable_value_refused`.

Free text follows the property PM of 7.35. Author text has the trust of the query text, as in 7.7. It is an option of a `custom` variable, or an `all_value`.

The macro `$__conditionalAll` has no equivalent in this language. The importer marks a query that uses it `unsupported` (15.6).

### 7.35 The expansion and the property PM

For a source of the kind `mongodb`, the steps 8 to 12 of 7.2 are these steps:

1. The server joins the lines of the panel (the text of 7.28).
2. It parses the text with the profile J. A fault gives `422 sql_invalid`.
3. It checks the grammar of 7.29 to 7.33 on the tree T0 (the stored tree). Each placeholder is a value of an unknown type, and the check of its place is the check of a value. A fault gives `422 sql_invalid`.
4. It expands the macros and the placeholders of T0 (7.34) into the tree T1. It never reads an inserted value again. A value that holds `$x` or `$__timeFrom` stays text.
5. It checks the property PM for each inserted free value.
6. It checks the grammar again on T1, with the types of the values now known. A fault gives `422 sql_invalid`, except a fault at an inserted leaf (7.34). This check is a guard: T1 must pass when T0 passed and PM holds.
7. It builds the command (7.29). It checks that the BSON size of the command is at most `max_query_size` of the source. A larger command gives `422 sql_too_large`. The text of the inspect member (6.20) is the compact Extended JSON text of T1.

The property PM: each free value stays inside its leaf.

- PM1. T1 and T0 have the same keys, the same stage names, the same operator names and the same structure of objects. The only change is a leaf that becomes a typed value. The array of a format `json`, `json_number` or `json_oid` replaces one leaf and can have another length.
- PM2. A string leaf that holds a free value MUST NOT start with `$` in T1. This covers a field path (`$secret`) and a variable (`$$ROOT`). A leaf that holds author text only has no such check.
- PM3. A free value is never in a name place of 7.34. The save refuses the place, and the run refuses it again.
- PM4. A free value of a format that gives a number, a date, an ObjectId or a boolean follows the grammar of its format. Else the engine refuses it.

A failure of PM gives `422 variable_value_refused` with the reason "The value changes the structure of the query.". A fault of step 6 of 7.35 at a leaf that holds an inserted value is a fault of the value. It gives the same code with the reason "The value does not fit its place: <message>.". In this reason, `<message>` is the message of the grammar fault.

Example. The leaf `"$host"` with the free value `$secret` for the `text` variable `host` gives the reason above. The leaf `"^${host:regex}"` with the value `a.b` gives `"^a\\.b"` as the string `^a\.b`. The leaf `"${t:number}"` with the value `12abc` gives `422 variable_value_refused`.

The seeded random tests of 16.4 include the generator of 16.4 for this language. The property R10 states PM. The case MS03 (16.9b) runs the expanded queries on a real server.

### 7.36 Checks at save for MongoDB

The checks of 7.18 run for a source of the kind `mongodb` with the items of this table. They come after the validation of 4.36. Each fault is one item of `invalid_document`, with the pointer of the SQL line (7.28). Item 9 of 7.18 stays as it is. The other items of 7.18 do not apply.

| Item | Fault | Code of 4.37 |
|---|---|---|
| L1 | A fault of the profile J (7.28), or a limit of 7.28. | `bad_format`, `too_deep` or `too_large` |
| L2 | A top object that breaks 7.29, except an unknown member (L3). | `bad_format` |
| L3 | A stage, an operator or a form that is in no table of 7.31, or that is in 7.32. An unknown member of the top object, or of the object `find`. | `not_permitted` |
| L4 | A shape that breaks 7.30 (G2 to G9) or the row of 7.31. | `bad_format` |
| L5 | A `$__name` that is not a macro of 7.34. | `bad_format` |
| L6 | A placeholder in a key, in a name place, or in a stored string that starts with `$` (7.34). | `not_permitted` |
| L7 | A format that 7.34 does not list for the place of the placeholder, or a list with no format in a whole-leaf placeholder. | `bad_format` |
| L8 | A collection or a database that the source does not list (7.33). | `bad_reference` |
| L9 | In the query of a variable or of an annotation: `$__interval_ms` or `$__interval_s`. | `not_permitted` |

Warnings, in the member `warnings` of 6.13 and 6.15:

1. A `${name}` or a `${name:format}` whose name is not a variable of the document. A `$name` gives no warning, because it is a field path in most cases.
2. A `[[name]]` whose name is a variable of the document.
3. A macro name in a longer string. The text stays as it is.
4. A placeholder of 7.6 in a display text, as in warning 6 of 7.18.

A warning never stops a save. The checks use the kind of the source of the panel. An unknown source id gives only item 9 of 7.18.

### 7.37 Annotation queries

The route of 6.21a runs the SQL of an annotation (4.5b). The pipeline is the pipeline of 7.2 with these changes.

- There is no panel and no `max_data_points`. The macros that need only the time range use the range of the request (7.14). Placeholders work as in the SQL of a panel (7.6 to 7.11), and the property P applies.
- Step 4 of 7.2 finds the annotation by its index. The source of the annotation can have the kind `clickhouse`, `postgres`, `mongodb`, `kafka`, `prometheus`, `mysql` or `redis`.
- The expansion follows the kind. It uses 7.5 to 7.13 and the property P for `clickhouse`, and 7.21 to 7.24 and the property P for `postgres`. It uses 7.35 and PM for `mongodb`, and 7.46 and PK for `kafka`. It uses 7.55 and PP for `prometheus` (7.58 gives its step and its marks), 7.62 to 7.64 for `mysql`, and 7.87 and PR for `redis`. The statement check of the kind applies (7.12, 7.25, 7.30 to 7.32, 7.40 to 7.44, 7.65, 7.82 to 7.86). The route refuses a kind that a later version adds to 8.2 with `400 bad_request`.
- The effective `max_result_rows` is the lowest of the source key, the ceiling `max_rows` and `MAX_ANNOTATION_ROWS` (1,000). A result with more rows gives `422 query_limit`, or `403 ceiling_exceeded` when the ceiling lowered the limit (8.5). The page never gets a cut result.
- The query takes its permits, its reservation and its place in the queue like a panel query (8.8). The log line has `kind` = `annotation` (14.7).

The server makes the marks from the frame of 7.16 with the function `annotations_from_frame` of `hune-core`. The function is pure. It does no I/O, and it reads no clock. The rules are:

1. The columns have a role by their name. The name is compared with the ASCII letters folded to lower case. The roles are `time`, `timeend`, `title`, `text` and `tags`. Hune ignores the other columns, as the plugin of Grafana does. A column named `time_end` or `end` has no role.
2. Two columns with the same role give `annotation_invalid` with the reason `duplicate_column`.
3. The role `time` is the column named `time`. When the frame has no such column, it is the first column of the kind `time`. A frame with neither gives the reason `no_time`.
4. A `time` value of the kind `time` is Unix seconds with a fraction (7.16). The mark gets the milliseconds, and the digits below the millisecond are cut. A `time` value of the kind `number` or `number_text` is epoch milliseconds: it MUST be a whole number. A value of another kind, a `null`, a value below 0 and a value above 4,294,967,295,999 give the reason `bad_time`.
5. The role `timeend` has the same rules. A `null`, the value 0 and a value equal to `time` mean "no end": the mark is a point. An end below the `time` of its row gives the reason `bad_end`. A column of another kind gives the same reason.
6. The roles `title` and `text` need the kind `text` or a `null`. A `null` is the empty text. Another kind gives the reason `bad_text`. There is no fallback to another text column. The Grafana plugin uses the first text column for `text` (19.20e).
7. The role `tags` needs the kind `text` or a `null`. When the text is a JSON array of texts, its items are the tags. This is the form that ClickHouse gives for an `Array(String)` (7.16). Else the text is split at each `,`. The server removes the blanks at both ends of each tag, drops the empty tags and keeps the first of equal tags. A column of another kind gives the reason `bad_text`.
8. The limits are 256 characters for a title, 2,048 bytes for a text, 8 tags and 64 characters for a tag. The server counts after the split and the trim. A longer value gives the reason `too_long`. The server never cuts a value.
9. A title, a text and a tag MUST NOT hold a control character other than U+0009 and U+000A. They MUST NOT hold U+007F or a character from U+0080 to U+009F. They MUST NOT hold a bidirectional control: U+202A to U+202E and U+2066 to U+2069.
   - They MUST NOT hold a zero-width character or a mark: U+200B to U+200F and U+061C. They MUST NOT hold U+2028, U+2029 or U+FEFF.
   - They MUST NOT hold the form of an HTML tag: a `<` followed by a letter, `/`, `!` or `?`. A fault gives the reason `bad_chars`.
   - The server checks each item of a tag list before the trim, so a control character at the edge of an item is a fault.
10. The marks come in the order of `time`, then of the row. The answer holds each row of the result and no other mark. The server drops nothing and merges nothing.
11. Any other fault of the first 10 rules gives `422 annotation_invalid` and no mark. The answer is one error and never a partial list (fail closed). The member `row` is the first row that breaks a rule. The message is one fixed English sentence for each reason, with no cell value.
12. A column of the kind `null` (for example `NULL AS timeEnd`) holds `null` in each row. It is valid for the roles `timeend`, `title`, `text` and `tags`, and it gives `bad_time` for the role `time`.
13. A frame with no column and no row gives no mark and no fault. A `mongodb` source gives this frame for a result with no document (7.16c). A frame with columns and no row also gives no mark. A `kafka` query `messages` gives such a frame when no record matches.

The server checks the kind of each column before the first row, and it checks the rows in this order: `time`, `timeend`, `title`, `text`, `tags`. For one value, the length check comes before the check of the characters.

| Reason | Cause |
|---|---|
| `no_time` | No column named `time`, and no column of the kind `time`. |
| `bad_time` | The time is `null`, is not a whole number of milliseconds, is out of range, or has a wrong kind. |
| `bad_end` | The end has a wrong kind, is out of range, or is below the time. |
| `bad_text` | The title, the text or the tags have a kind other than `text`. |
| `bad_chars` | A control character, a bidirectional control, or the form of an HTML tag. |
| `too_long` | A title, a text, a tag or the count of tags is above its limit. |
| `duplicate_column` | Two columns have the same role. |

The roles for each kind of source. The rules read the kinds of 7.16 and not the types of the source. Thus the rules are the same for each kind. The table gives the types that each role accepts, from 7.16, 7.16a, 7.16c, 7.16f, 7.57, 7.67 and 7.88. For `prometheus`, the frame of 7.58 has the columns `Time` and `TimeEnd` of the kind `time` and the labels of the kind `text`. 7.69 gives the roles of `mysql` with examples.

| Role | `clickhouse` | `postgres` | `mongodb` | `kafka` | `prometheus` | `mysql` | `redis` |
|---|---|---|---|---|---|---|---|
| `time`, `timeend`: a time (rule 4) | `Date`, `Date32`, `DateTime`, `DateTime64` | `timestamptz`, `timestamp` (read as UTC), `date` | Date | `timestamp`: the column `time`, or a field `time_ms` or `time_s` | `timestamp`: the columns `Time` and `TimeEnd` of 7.58 | `date`, `datetime`, `timestamp` | `time`: the column `time` of `slowlog`, or a field `time_s` or `time_ms` |
| `time`, `timeend`: a whole number of epoch milliseconds (rule 4) | The integer types, `Float32`, `Float64`, `Decimal` | `int2`, `int4`, `int8`, `oid`, `float4`, `float8`, `numeric` | Int32, Int64, Double, Decimal128 | `int32`, `int64`, `double` | None: the frame of 7.58 has no number column. | `tinyint`, `smallint`, `mediumint`, `int`, `bigint`, a `decimal` with no fraction | `number` |
| `title`, `text` (rule 6) | Each type of the kind `text` | `text`, `varchar`, `bpchar`, `name`, `uuid`, `json`, `jsonb`, `inet`, `cidr`, an enum, `time`, an array | String, ObjectId, UUID, Document, Array | `text`, `json`, `base64`, `headers` | `label`: a label named `title` or `text` | `char`, `varchar`, `text`, `enum`, `set`, `json`, `time` | `text`, `base64` |
| `tags` (rule 7) | As `title`. An `Array(String)` gives its items. | As `title`. A `text[]` or a `varchar[]` gives its items. | As `title`. A field of the type `json` that holds an array of strings gives its items. | As `title`. | As `title`: a label named `tags`. | As `title`. A `json` value that is an array of strings gives its items. | As `title`. |
| Refused: `bad_time`, `bad_end` or `bad_text` | `Bool`. A type of the kind `text` for a time. A number for a text. | `bool`. A type of the kind `text` for a time. A number for a text. | Boolean. A String, a Document or an Array for a time. A number for a text. | `bool`. A text for a time. A number for a text. | None: `Time` and `TimeEnd` have the kind `time`, and each label has the kind `text`. | A text for a time. A number for a text. A `decimal` with a fraction for a time. | `bool`. A text for a time. A number for a text. |

- A `mongodb` document that lacks a field gives `null` in that column (7.16c). Rules 4 to 7 apply to the `null`.
- An infinite `date`, `timestamp` or `timestamptz` value is `null` in the frame (7.16a). It gives `bad_time` for `time` and a point for `timeend`.
- An array with an item that is not a text (a number, a `null`) is not an array of texts. Rule 7 splits its JSON text at each `,`. Remove the `null` items (`array_remove`, `$filter`) or convert the items to text in the query.
- The rule of 7.16b does not apply, because the frame has the format `table` (4.5b, rule 2). A number is epoch milliseconds for each kind. `$__timeEpoch` and `extract(epoch from t)` give Unix seconds, and these seconds give marks in January 1970. Give the time value itself, for example with `$__time(t)`, or multiply the seconds by 1000.
- A column with two BSON types that 7.16c refuses stops the query with `422 query_error` before these rules.

The server makes the marks, not the page. The rules are in Rust, in one pure function that has vectors, and the page stays small (9.30). The page reads the answer as data and checks its shape again (9.19d).

A row that holds the text `<b>x</b>` gives `bad_chars`. The page would show it as text, but the refusal is a rule of the product. The text of Grafana is HTML, and the text of Hune never is. The author sees the error and removes the markup. The importer lists the difference (15.6, 19.20e).

### 7.38 The Kafka query language: scope and status

The kind `kafka` is the fourth kind of data source. One kind serves Apache Kafka and Redpanda, because both speak the Kafka wire protocol (8c.1, 8c.15). It follows the steps of 8.14. This section and 7.39 to 7.47 give its query language. Section 8c gives its client, its limits, its probe and its account. Section 13 gives its keys (13.12d).

- The query is data, not code. It is one JSON object with a closed grammar. A Kafka broker runs no query: Hune reads records in a bounded range of offsets, and it filters and shapes them itself.
- The document format does not change (4.15). The member `sql` of a panel query or of a variable holds the lines of the JSON text. There is no new `format_version` and no new optional member.
- The engine selects this language from the kind of the source (7.19). The steps of 7.2 apply, with the changes of 7.46.
- The grammar is an allowlist. A member that 7.40 to 7.43 do not list is refused.
- A query reads. No query type and no member can produce a record, commit an offset, join a group or change a topic. The boundary is the account of 8c.14 and the closed list of requests of 8c.5.
- This section is the design for the milestone MKF (18.10c). Its security choices are open questions (19.41). Each open question has the default that this section states.
- Hune reads no Avro, no Protobuf and no schema registry. A value is text, JSON or bytes (7.16f).

### 7.39 The query text and its JSON profile

The query text is the SQL lines of the panel, joined with one LF between two lines (7.2, step 8). It is one JSON text with one object. The parser is in `hune-core`, and it needs no Kafka code. It reads the text with the profile J of 7.28, with these changes:

- A typed object of 7.28 does not exist in this language. A member name that starts with `$` is an error.
- An integer literal is an Int64 when it is in the range of Int64 (J4). A larger literal is an error. A literal with a fraction or an exponent is a Double (J5).
- A value of the tree is one of: null, boolean, Int64, Double, string, array, object.

The limits of the parser are constants in `crates/hune-core/src/kafka/limits.rs`. They are not keys of the configuration, so a text is valid on every instance. A breach gives `422 sql_invalid` at run time and `422 invalid_document` at save, with the code `too_deep` or `too_large` of 4.37.

| Constant | Value | Applies to |
|---|---|---|
| `MAX_QUERY_DEPTH` | 16 | The depth of objects and arrays. The top object has depth 1. |
| `MAX_QUERY_NODES` | 10,000 | The values of the tree. |
| `MAX_FILTER_NODES` | 64 | The conditions and the logic objects of one filter (7.42). |
| `MAX_FILTER_DEPTH` | 8 | The levels of `and`, `or` and `not` in one filter. |
| `MAX_QUERY_STRING_BYTES` | 4,096 | One string value. |
| `MAX_IN_ITEMS` | 1,000 | The items of one `in`, before and after the expansion. |
| `MAX_POINTER_BYTES` | 256 | One JSON pointer (7.42). |
| `MAX_FIELDS` | 64 | The items of `fields` (7.41). |
| `MAX_QUERY_NAMES` | 64 | The items of `partitions` (with a cap of 1,024 for this member), `groups` and `topics` of one query. |

The stored text has at most `MAX_SQL_BYTES` (4.35). Each error of the parser or of the grammar has a pointer in the form of 4.37. It names the SQL line that holds the fault, as in 7.28. The message gives the JSON pointer inside the query text, for example `/messages/filter/and/2/key`, and the column in the line.

### 7.40 The top object and the query types

The text is one object with exactly one member. The name of the member is the query type, and its value is an object.

| Query type | Reads | Section |
|---|---|---|
| `messages` | The records of one topic in a bounded range of offsets. | 7.41 |
| `offsets` | The start offset, the end offset and the count of each partition of one topic. | 7.43 |
| `lag` | The committed offsets of consumer groups, the end offsets and the lag. | 7.43 |

Another member name gives the code `not_permitted` of 4.37 at save and `422 sql_invalid` at run time. An unknown member of a query object gives the same refusal. A member that this section marks "necessary" and that is absent gives `bad_format`.

A Kafka source gives no other data. Hune has no query of topic metadata, no rate of messages and no time series of past lag. Lag is a value at the time of the query: a past series needs a store of measures, and Hune has none (8c.16).

Example. The newest 200 error records of the time range of the page, with a field of the value as a column:

```json
{
  "messages": {
    "topic": "orders",
    "from": { "time": "$__from" },
    "until": { "time": "$__to" },
    "limit": 200,
    "order": "newest_first",
    "value": "json",
    "filter": { "and": [
      { "field": { "path": "/level", "in": "${level:json}" } },
      { "header": { "name": "source", "eq": "$service" } }
    ] },
    "columns": ["time", "value", "key"],
    "fields": [ { "name": "amount", "path": "/amount", "type": "number" } ]
  }
}
```

### 7.41 The query `messages`

The query reads the records of one topic. For each partition, Hune finds a range of offsets first, from the members `from` and `until` and from the offsets of the broker (8c.6). It then reads each record of the range, drops the records that the filter refuses, sorts the rest, and keeps the first `limit` rows.

| Member | Necessary | Rule |
|---|---|---|
| `topic` | yes | A text: a topic of the key `topics` of the source (7.44). |
| `partitions` | no | An array of 1 to 1,024 integers from 0 to 2,147,483,647, with no duplicate. Absent: each partition of the topic. A partition that the topic does not have gives `422 query_error` at run time. |
| `from` | yes | Where the range starts in each partition: a form of the first table below. |
| `until` | yes | Where the range stops in each partition: a form of the second table below. |
| `limit` | yes | An integer from 1 to 1,000,000,000. The most rows of the result. |
| `order` | no | `"oldest_first"` or `"newest_first"`. The default is `"oldest_first"`. |
| `filter` | no | A filter of 7.42. Absent: each record of the range. |
| `key` | no | The decode of the key: `"text"` or `"base64"` (7.16f). The default is `"text"`. |
| `value` | yes | The decode of the value: `"text"`, `"json"` or `"base64"` (7.16f). |
| `columns` | no | An array of 1 to 6 names of the base columns below, with no duplicate, in the order of the frame. The default is the six names in the order of the table. |
| `fields` | no | An array of 1 to `MAX_FIELDS` field objects (below). Only with `"value": "json"`. |

The forms of `from`. `T` is a time in epoch milliseconds: an integer from 0 to 253402300799999, or the macro `$__from` or `$__to` (7.45).

| Form | The range starts at |
|---|---|
| `"earliest"` | The start offset of the partition. |
| `{"offset": N}` | The offset `N`, an integer from 0 to 9,223,372,036,854,775,807. The range holds the records whose offset is `N` or more. |
| `{"time": T}` | The first offset whose record has a time of `T` or later, by the time index of the broker. Hune also drops each record with a time below `T`, and each record with no time. |
| `{"last": N}` | The end offset minus `N`, with `N` from 1 to 1,000,000,000. The range holds the last `N` offsets of the partition. |

The forms of `until`:

| Form | The range stops before |
|---|---|
| `"end"` | The end offset of the partition at the start of the query (8c.6). |
| `{"offset": N}` | The offset `N`, an integer from 0 to 9,223,372,036,854,775,807. |
| `{"time": T}` | The first offset whose record has a time later than `T`. Hune also drops each record with a time above `T`. It keeps a record with no time. |

For each partition, the range is `[start, stop)`. `start` is the larger of the value of `from` and the start offset of the partition. `stop` is the smaller of the value of `until` and the end offset of the partition at the start of the query. A partition with `start` at or above `stop` gives no record. The range never grows during the query, so a scan always ends.

The scan bound. Before the first fetch, Hune adds `stop - start` over the partitions of the query. A sum above the key `max_scan_offsets` gives `422 query_limit` with `limit` = `max_scan_offsets` and `value` = the sum. Hune then fetches nothing. An offset of a transaction marker or of a removed record counts in the sum. Thus the sum is an upper bound of the records.

The sort. The rows come in the order of the time, then of the partition, then of the offset. The first row is the oldest with `oldest_first`, and the newest with `newest_first`. A record with no time (7.16f) is older than each record with a time. Hune keeps the first `limit` rows of this order. A `limit` of the query is part of the question, not a cap: the caps of 8c.7 still apply to the rows that Hune keeps.

The base columns:

| Column | Type | Value |
|---|---|---|
| `time` | `timestamp` | The time of the record (7.16f). |
| `partition` | `int32` | The partition of the record. |
| `offset` | `int64` | The offset of the record. |
| `value` | the type of the mode of `value` | The value, decoded (7.16f), or `null`. |
| `key` | the type of the mode of `key` | The key, decoded (7.16f), or `null`. |
| `headers` | `headers` | The headers (7.16f). |

The default order puts `value` before `key`, so the body of a line of the format `logs` is the value (7.16e, rule 2).

A field object has exactly the members `name`, `path` and `type`. It adds one column after the base columns, in the order of `fields`.

| Member | Rule |
|---|---|
| `name` | A text that matches `^[A-Za-z_][A-Za-z0-9_]{0,63}$`. It is not the name of a base column of the frame (the names of `columns`, or the six names by default), and not the name of another field. |
| `path` | A JSON pointer of 7.42 into the value. |
| `type` | One of the types of the table below. |

| Field type | Column type | The value of the field gives |
|---|---|---|
| `text` | `text` | A JSON string: its text. |
| `number` | `double` | A JSON number: the nearest double of its text. An integer above 2^53 loses precision, as in the page (9.12). A number outside the range of a double, for example `1e999`, gives `422 query_error`. |
| `bool` | `bool` | A JSON boolean. |
| `time_ms` | `timestamp` | A JSON integer from 0 to 253402300799999: epoch milliseconds. |
| `time_s` | `timestamp` | A JSON integer from 0 to 253402300799: epoch seconds. |
| `json` | `json` | Any JSON value: its compact JSON text. |

A pointer that finds no value gives `null`. A JSON `null` gives `null`. A value of another JSON type gives `422 query_error` with the field name, the topic, the partition and the offset, and no byte of the record. The server never changes the type of a field.

With `"value": "json"`, Hune decodes the value of each record of the range, also the records that the filter then drops. A value that is not JSON gives the fault of 7.16f. A topic that holds text and JSON values needs the mode `text`.

Hune decodes the columns of the frame for each record that the filter keeps, also a record that the sort and the limit then drop. Thus a decode fault does not depend on the order of the answers of the brokers. A header name that is not valid UTF-8 is a fault only when the frame has the column `headers`.

### 7.42 The filter

The filter runs in Hune, on each record of the range. The broker gets no filter. The cost of a query is thus the size of its range, which the scan bound of 7.41 caps.

A filter is an object with exactly one member:

| Member | Value | It holds when |
|---|---|---|
| `and` | An array of 1 to 32 filters. | Each filter holds. |
| `or` | An array of 1 to 32 filters. | One filter or more holds. |
| `not` | A filter. | The filter does not hold. |
| `key` | A match object on bytes. | The key matches. |
| `value` | A match object on bytes. | The value matches. |
| `header` | A match object on bytes, with the member `name`. | A header with this name matches. |
| `field` | A match object on JSON, with the member `path`. Only with `"value": "json"`. | The value at the pointer matches. |

A match object has exactly one operator, and the member `name` or `path` where the table above names it. A match on bytes compares the bytes of the record with the UTF-8 bytes of the operand. It decodes nothing, so it works on keys and values of each mode.

| Operator | Operand | A match on bytes holds when | A match on JSON holds when |
|---|---|---|---|
| `eq` | A text for bytes. A string, a number, a boolean or `null` for JSON. | The bytes equal the operand. | The value has the type of the operand and the same value. Two numbers compare as doubles. |
| `ne` | As `eq`. | `eq` does not hold. | `eq` does not hold. |
| `in` | An array of 1 to `MAX_IN_ITEMS` operands of `eq`. | `eq` holds for one item. | `eq` holds for one item. |
| `prefix` | A text of 1 byte or more. | The bytes start with the operand. | The value is a string that starts with the operand. |
| `contains` | A text of 1 byte or more. | The bytes hold the operand. | The value is a string that holds the operand. |
| `exists` | `true` or `false`. | The record has the key, the value or the header (`true`), or not (`false`). | The pointer finds a value, `null` included (`true`), or not (`false`). |
| `gt`, `gte`, `lt`, `lte` | A number. Only for JSON. | Not permitted. | The value is a number, and the comparison of the doubles holds. |

- A key or a value that the record does not have (`null`) matches no operator other than `exists: false` and `ne`.
- `header` holds when a header of the record has exactly the name of the member `name` and matches. A record with two headers of the same name holds when one of them matches. For `ne` and `exists: false`, it holds when no header of this name matches `eq` or exists.
- The member `name` of `header` is a text of 1 to 256 bytes.
- The member `path` is a JSON pointer of RFC 6901 with 1 to 16 steps, of `MAX_POINTER_BYTES` at most. It starts with `/`. A step is a member name, or an array index of digits with no 0 before another digit. The escapes `~0` and `~1` apply. The empty pointer is refused.
- A comparison of texts compares bytes. It does not fold case and it does not normalise Unicode.
- The work of one record is linear in the size of the record for each condition. Hune finds a text inside bytes with a linear search. The items of an `in` are a set that Hune makes one time for each query. Thus an `in` of 1,000 items costs one lookup for each header or value.

Example. The records whose key starts with `eu-` and whose header `type` is not `test`:

```json
{ "and": [ { "key": { "prefix": "eu-" } }, { "not": { "header": { "name": "type", "eq": "test" } } } ] }
```

### 7.43 The queries `offsets` and `lag`

The query `offsets` reads the offsets of the partitions of one topic. It reads no record.

| Member | Necessary | Rule |
|---|---|---|
| `topic` | yes | A topic of the key `topics` (7.44). |
| `partitions` | no | As in `messages` (7.41). Absent: each partition of the topic. |

The frame has one row for each partition, in the order of the partition:

| Column | Type | Value |
|---|---|---|
| `partition` | `int32` | The partition. |
| `start` | `int64` | The start offset of the partition. |
| `end` | `int64` | The end offset (8c.6). |
| `count` | `int64` | `end` minus `start`. It counts offsets, so it can be above the number of records of a compacted topic. |

The query `lag` reads the committed offsets of consumer groups. Hune reads them from the group coordinator with a read request (8c.5). It never joins a group, never sends a heartbeat and never commits an offset.

| Member | Necessary | Rule |
|---|---|---|
| `groups` | yes | An array of 1 to `MAX_QUERY_NAMES` texts, with no duplicate. Each text is a group of the key `groups` (7.44). |
| `topics` | yes | An array of 1 to `MAX_QUERY_NAMES` texts, with no duplicate. Each text is a topic of the key `topics`. |
| `by` | no | `"partition"`, `"topic"` or `"group"`. The default is `"partition"`. |

Hune asks the committed offsets of the listed topics only, so the answer never shows a topic that the query does not name. The lag of a partition is `end` minus the committed offset. Hune never changes it: the value is negative when the committed offset is above the end offset. A partition with no committed offset of the group has a committed offset and a lag of `null`. A group that does not exist gives such rows.

The frame with `"by": "partition"` has one row for each group, topic and partition, in the order of `groups`, then of `topics`, then of the partition:

| Column | Type | Value |
|---|---|---|
| `group` | `text` | The group. |
| `topic` | `text` | The topic. |
| `partition` | `int32` | The partition. |
| `committed` | `int64` | The committed offset, or `null`. |
| `end` | `int64` | The end offset (8c.6). |
| `lag` | `int64` | The lag, or `null`. |

The frame with `"by": "topic"` has one row for each group and topic, and the frame with `"by": "group"` has one row for each group. Each has these columns after `group` (and `topic` for `"by": "topic"`):

| Column | Type | Value |
|---|---|---|
| `lag` | `int64` | The sum of the lag of the partitions that have a committed offset. `0` when no partition has one. |
| `partitions` | `int32` | The number of partitions of the row. |
| `uncommitted` | `int32` | The number of partitions of the row with no committed offset. |

Example. The total lag of one group on two topics, for a stat panel:

```json
{ "lag": { "groups": ["billing"], "topics": ["orders", "refunds"], "by": "group" } }
```

### 7.44 Topics and groups

- The key `topics` of the block (13.12d) is the list of the topics that a query can name. The key `groups` is the list of the consumer groups that a query `lag` can name. A source with no key `groups` refuses each query `lag`.
- Each of these names MUST be on its list: the member `topic` of `messages` and `offsets`, and each item of `groups` and `topics` of `lag`. The comparison is exact and it is case-sensitive.
- The checks run at save, with the configuration of that moment, and again at run time. A name that is not on the list gives `422 invalid_document` with the code `bad_reference` at save, and `422 sql_invalid` at run time.
- The lists are a defence in depth. The ACLs of the account of 8c.14 are the boundary: the account reads only the topics and the groups of the lists.
- No wildcard and no prefix exist in the lists. A new topic needs a change of the configuration. An internal topic, whose name starts with `__`, cannot be on the list (13.13).

### 7.45 Variables and macros for Kafka

The variables of the document (4.7 to 4.11) and the values of a request (7.7) keep their rules. The engine puts a value in the parsed tree as a typed value. It never writes a value in the text of the query. A value can become an operand of a filter, and nothing else. It can never become a member name, a query type, a topic, a group or a partition. It can never become a header name, a pointer, a column name or a time of the range.

The macros are built-in names. A string value that is exactly one macro, as `$__from` or `${__from}`, becomes the typed value of the table. The time model of 7.3 gives `from_ms` and `to_ms`.

| Macro | Typed value |
|---|---|
| `$__from` | The Int64 `from_ms`. |
| `$__to` | The Int64 `to_ms`. |

A macro is permitted in two places only. The first is a time `T` of `from` and `until` (7.41). The second is the number operand of `eq`, `ne`, `in`, `gt`, `gte`, `lt` and `lte` of a match on JSON. Another place refuses it. A macro name inside a longer string stays text. A text `$__` with a name that is not a macro is an error, also inside a longer string.

A placeholder is a form of 7.6 in a string value. Its name MUST be a variable of the document, else the text stays. The operand places are the only places that accept a placeholder:

| Place | Whole-leaf placeholder: formats | Embedded placeholder |
|---|---|---|
| The operand of `eq`, `ne`, `prefix` and `contains` of a match on bytes | none or `text`: a string | Permitted |
| The operand of `in` of a match on bytes | `json`: an array of strings. An item of this `in` takes no placeholder. | Not permitted |
| An operand of `eq` and `ne` of a match on JSON | none or `text`: a string. `number`: a number. `bool`: a boolean. | Permitted |
| An item of `in` of a match on JSON | As the row above | Permitted |
| The operand of `in` of a match on JSON | `json`: an array of strings. `json_number`: an array of numbers. | Not permitted |
| The operand of `gt`, `gte`, `lt` and `lte` | `number`: a number | Not permitted |
| The operand of `prefix` and `contains` of a match on JSON | none or `text`: a string | Permitted |

The formats `text`, `number`, `bool`, `json` and `json_number` follow the table of 7.34. A list with no format in a whole-leaf placeholder is an error. A value that breaks its rule gives `422 variable_value_refused` with the reason. A list with 0 values gives the empty array, and an `in` with no item holds for no record. The embedded placeholders follow the rules of 7.34 for an embedded placeholder.

A placeholder in another place is an error at save and at run time. These places are the name places: `topic`, `groups`, `topics`, `partitions`, `columns`, the members of `fields`, the `name` of `header` and the `path` of `field`. They are also the values `key`, `value`, `order`, `by` and `limit`, and the forms of `from` and `until`. A placeholder in a member name is an error, because a member name holds no `$` (7.39).

Free text follows the property PK of 7.46. Author text has the trust of the query text, as in 7.7. It is an option of a `custom` variable, or an `all_value`.

The macro `$__conditionalAll` and the macros of time groups have no equivalent in this language. A query of a variable (7.14) or of an annotation (7.37) uses the same rules as a panel query.

### 7.46 The expansion and the property PK

For a source of the kind `kafka`, the steps 8 to 12 of 7.2 are these steps:

1. The server joins the lines of the panel (the text of 7.39).
2. It parses the text with the profile of 7.39. A fault gives `422 sql_invalid`.
3. It checks the grammar of 7.40 to 7.44 on the tree T0 (the stored tree). Each placeholder is a value of an unknown type, and the check of its place is the check of a value. A fault gives `422 sql_invalid`.
4. It expands the macros and the placeholders of T0 (7.45) into the tree T1. It never reads an inserted value again. A value that holds `$x` or `$__from` stays text.
5. It checks the property PK for each inserted free value.
6. It checks the grammar again on T1, with the types of the values now known. A fault at an inserted leaf is a fault of the value. It gives `422 variable_value_refused` with the reason "The value does not fit its place: <message>.". Another fault gives `422 sql_invalid`.
7. It builds the plan of 8c.6 from T1. The text of the inspect member (6.20) is the compact JSON text of T1.

The property PK: each free value stays inside its leaf.

- PK1. T1 and T0 have the same member names and the same structure of objects. The only change is a leaf that becomes a typed value. The array of a format `json` or `json_number` replaces the operand of one `in`, and its length is free within `MAX_IN_ITEMS`.
- PK2. A free value is never in a name place of 7.45. The save refuses the place, and the run refuses it again.
- PK3. A free value of the format `number` or `bool` follows the grammar of its format. Else the engine refuses it.
- PK4. An operand of T1 holds at most `MAX_QUERY_STRING_BYTES`, and an `in` of T1 holds at most `MAX_IN_ITEMS` items.

A failure of PK gives `422 variable_value_refused` with the reason "The value changes the structure of the query.", or the reason of the limit for PK4.

Example. The leaf `"$service"` of the operand of `eq` with the free value `{"a":1}` gives the string `{"a":1}`, and the record must hold these bytes. The leaf `"${n:number}"` with the value `12abc` gives `422 variable_value_refused`.

The seeded random tests of 16.4 include a generator for this language. The property R11 states PK. The case KF03 (16.9c) runs the expanded queries on a real broker.

### 7.47 Checks at save for Kafka

The checks of 7.18 run for a source of the kind `kafka` with the items of this table. They come after the validation of 4.36. Each fault is one item of `invalid_document`, with the pointer of the SQL line (7.39). Item 9 of 7.18 stays as it is. The other items of 7.18 do not apply.

| Item | Fault | Code of 4.37 |
|---|---|---|
| KQ1 | A fault of the profile of 7.39, or a limit of 7.39. | `bad_format`, `too_deep` or `too_large` |
| KQ2 | A top object with not exactly one member, or a necessary member that is absent (7.40 to 7.43). | `bad_format` |
| KQ3 | An unknown query type, an unknown member of a query object, of a form, of a filter, of a match object or of a field object. | `not_permitted` |
| KQ4 | A value that breaks its row of 7.41 to 7.43: a type, a range, a duplicate, a pointer, a form of `from` or `until`, `fields` without `"value": "json"`, a `field` filter without `"value": "json"`, an operator that its match does not permit. | `bad_format` |
| KQ5 | A `$__name` that is not a macro of 7.45, or a macro in a place that refuses it. | `bad_format` |
| KQ6 | A placeholder in a name place (7.45), in a member name that does not start with `$`, or in an item of the `in` of a match on bytes. A member name that starts with `$` is a fault of KQ1. | `not_permitted` |
| KQ7 | A format that 7.45 does not list for the place of the placeholder, or a list with no format in a whole-leaf placeholder. | `bad_format` |
| KQ8 | A topic or a group that the source does not list, or a query `lag` on a source with no key `groups` (7.44). | `bad_reference` |

Warnings, in the member `warnings` of 6.13 and 6.15:

1. A `${name}` or a `${name:format}` whose name is not a variable of the document.
2. A `[[name]]` whose name is a variable of the document.
3. A macro name in a longer string. The text stays as it is.
4. A placeholder of 7.6 in a display text, as in warning 6 of 7.18.

A warning never stops a save. The checks use the kind of the source of the panel. An unknown source id gives only item 9 of 7.18.

### 7.50 The PromQL query language: scope and status

The kind `prometheus` is the fifth kind of data source. One kind serves Prometheus and the servers that copy its HTTP API (8d.1, 8d.13). It follows the steps of 8.14. This section and 7.51 to 7.59 give its query language. Section 8d gives its client, its limits, its probe and its read-only contract. Section 13 gives its keys (13.12p).

- The query is PromQL text. The server of the source parses it and runs it. Hune never parses PromQL. It reads the text with a lexer (7.52). It proves that each value of a viewer stays inside one string of a label matcher (7.55).
- A value of a variable enters a query only as the value of a label matcher, inside its quote marks (7.53). It never becomes a metric name, a label name, a function, a duration, a number or an operator.
- The document format gets one optional member: `instant` of a query (4.15, 7.51). There is no new `format_version`. The member `sql` of a panel query holds the lines of the PromQL text.
- The query of a `query` variable is one of three closed forms, not PromQL (7.56).
- PromQL has no statement that writes. The read-only rule has three parts. They are the closed requests of the client (8d.5), the probe of the start flags (8d.11) and the network of the operator (8d.12).
- This section is the design for the milestone MPQ (18.10p). Its security choices are open questions (19.41p). Each open question has the default that this section states.

### 7.51 The query types and the step

The query text is the lines of `sql`, joined with one LF between two lines (7.2, step 8). A panel query, an extra query (4.15a) and an annotation (7.58) hold PromQL text. The member `instant` of the query (4.15) gives its type:

| `instant` | Type | Request (8d.5) | Times |
|---|---|---|---|
| absent or `false` | Range query | `query_range` | `start`, `end` and `step` of this section |
| `true` | Instant query | `query` | `time` = `to_ms` of the request (7.3), with no alignment |

The member `instant` is valid only on a query whose source has the kind `prometheus`. The value `true` on a query of another kind gives `not_permitted` at save (7.59, item PR7) and `422 sql_invalid` at run time. An annotation is always a range query (7.58). The query of a variable is not PromQL (7.56).

The interval `I` of a query of this kind is `max(I0, G)`, in milliseconds:

- `I0` is the interval of 7.4, with one change: `L` is the panel member `min_interval` when it is not `null`, else the key `scrape_interval` of the source (13.12p). Grafana takes the same floor from the "scrape interval" of its data source.
- `G` is `ceil((to_ms - from_ms) / 11000)`, the smallest interval that keeps a range query at 11,000 points or fewer for each series (8d.6).
- `I` is the step of a range query, the macro `$__interval` (7.54) and the member `interval_ms` of the frame (7.16). An instant query has no step, but its macros use the same `I`.

The times of a range query. `start` is the largest multiple of `I` at or below `from_ms`. `end` is the largest multiple of `I` at or below `to_ms`. The multiples count from the Unix epoch in UTC.

Thus two requests of the same range and the same step ask the same times, and the server can reuse its cache. The server checks the integer quotient of `end - start` by the step, and this quotient is never above 11,000 (8d.6). In the third row, `I0` alone gives 17,495 steps.

The request gives each time and the step in seconds, with 3 decimals at most and no zero at the end. Examples: `1794211200`, `1794211200.125` and a step of `0.2`.

| Range | `max_data_points` | `L` | `I0` (ms) | `G` (ms) | `I` (ms) | `start` | `end` |
|---|---|---|---|---|---|---|---|
| 6 h, from 1794211200000 | 1,200 | 15 s | 20,000 | 1,964 | 20,000 | 1794211200 | 1794232800 |
| 30 d | 10,000 | 15 s | 300,000 | 235,637 | 300,000 | `from_ms` down to 5 min | `to_ms` down to 5 min |
| 34,990,000 ms, from 1794211200000 | 10,000 | 1 s (`min_interval`) | 2,000 | 3,181 | 3,181 | 1794211198.647 | 1794246189.647 |
| 2 h, from 1794211200125 | 1,000 | 1 s (`min_interval`) | 5,000 | 655 | 5,000 | 1794211200 | 1794218400 |

Grafana rounds the safe interval with its table of intervals, so its step can give more than 11,000 points for some ranges. Hune computes `G` with no table, so it never asks more points than the server accepts. Grafana also rounds the times with the offset of the time zone of the dashboard. Hune uses UTC, because the server never reads the time zone of the browser (7.3).

### 7.52 The PromQL lexer

The engine reads the query text with one lexer in `hune-core`. The lexer follows `promql/parser/lex.go` of Prometheus 3.16.0 for the boundaries of strings and comments. It reads the other code more loosely, because the server parses the text and refuses each fault. A position is a byte offset.

| Token | Rule |
|---|---|
| Blank | A run of space, TAB, LF and CR. No other byte is a blank: a Unicode space is unknown. |
| Comment | Starts with `#`. Ends before the next LF or CR, or at the end of the text. |
| String | `"..."` or `'...'`. A backslash and the next character are one escape, also a LF. The quote mark of the string ends it. A LF that is not part of an escape gives an open string. |
| Raw string | `` `...` ``. No escape exists. The next backtick ends it. A LF is part of it. |
| Number | Starts with a digit, or with `.` and a digit. Continues with ASCII letters, digits, `_` and `.`. A `+` or `-` directly after an `e` or `E` is part of it, when the number does not start with `0x` or `0X`. A duration such as `5m` or `1h30m` is a number token. |
| Word | Starts with an ASCII letter or `_`. Continues with ASCII letters, digits, `_` and `:`. |
| Operator | One of `==`, `!=`, `=~`, `!~`, `<=`, `>=`, and the single bytes `=`, `<`, `>`, `+`, `-`, `*`, `/`, `%`, `^` and `@`. The lexer takes the longest operator. |
| Punctuation | One of the single bytes `(`, `)`, `{`, `}`, `[`, `]`, `,` and `:`. |
| Macro | In code: `$__` and the longest run of `[A-Za-z0-9_]`, or `${__name}` with an optional `:format`. 7.59 checks the name and the format. |
| Placeholder | In code: another form of 7.6 (`$name`, `${name}`, `${name:format}`). A name of digits, as in `$1`, is a placeholder too. |
| Unknown | Any other byte in code, for example `;`, `\`, `?`, a `!` with no `=` or `~` after it, a `$` that starts no form of 7.6, and each byte from 0x80. A `${` that does not match 7.6 gives one unknown token up to the place where the grammar of 7.6 fails, and the rest follows the table. A character from 0x80 is one unknown token of its UTF-8 bytes. |

An unknown token is a lexer error. An open string or an open raw string is a lexer error too. At run time a lexer error gives `422 sql_invalid`. At save it gives `422 invalid_document` (7.59, item PR1).

The lexer of Prometheus reads strings and comments in three states. They are the statements, the text inside `{` and `}`, and the text inside `[` and `]`. The first two states read the three string forms and the comments with the rules of the table.

The state inside `[` and `]` refuses a quote mark or a `#` directly after the `[`. After the first token, it reads a `#` comment with the rule of the table, and it refuses a string. For example, Prometheus 3.16.0 accepts `up[5m # c` LF `]`. Hune reads comments and strings there as in the other states.

Thus Hune and the server find the same ends of the comments there, and the server refuses each string there. Hune never runs a text that the two lexers read in two ways.

The places of a string. The engine counts the punctuation tokens `(`, `[` and `{` that are code, and their pairs. A closer `)`, `]` or `}` closes the last open bracket, whatever its kind. A closer with no open bracket changes nothing.

A string is in braces when the last bracket that is open before it is a `{`. A string in braces is a matcher value when the code token before it is the operator `=`, `!=`, `=~` or `!~`. Blanks and comments between them do not count. This operator is the operator of the matcher.

Each other string is not a matcher value. Examples are a quoted name in braces, a quoted metric name and an argument of `label_replace`.

The vectors of this lexer are in `tests/fixtures/promql-lex-vectors.json`, in the letter notation of 7.5. The letters are `_` blank, `L` comment, `S` and `s` closed and open string, and `R` and `r` closed and open raw string. The other letters are `N` number, `W` word, `O` operator, `P` punctuation, `V` placeholder, `M` macro and `U` unknown.

| Text | Tokens | | Text | Tokens |
|---|---|---|---|---|
| `up{job="api"}` | `WPWOSP` | | `rate(x[5m])` | `WPWPNPP` |
| `a # c` LF `b` | `W_L_W` | | `"a\"b"` | `S` |
| `'it\'s'` | `S` | | `` `a\` `` | `R` |
| `"a` LF `"` | `s_s` | | `x{a=~"$v"}` | `WPWOSP` |
| `$v` | `V` | | `[$__interval]` | `PMP` |
| `a:b:c` | `W` | | `[5m:1m]` | `PNPNP` |
| `1e-3` | `N` | | `0x1e-3` | `NON` |
| `a != b` | `W_O_W` | | `a !b` | `W_UW` |
| `a ;` | `W_U` | | `x` U+00A0 | `WU` |

The tokens joined in order give the text again, with no gap. The browser copy `promql_lex.js` (10.3) follows the same rules. The page uses it only to colour the text and to build the tree of 10.3c. It never makes a query.

### 7.53 Placeholders, matcher values and escape rules

A placeholder of 7.6 can name a variable of the document in one place only. This place is the content of a string or of a raw string that is a matcher value (7.52). The table gives each place of a placeholder.

| Place | Placeholder of a variable of the document | Other `$name` |
|---|---|---|
| A matcher value | Expanded with the rules below. | Stays text. Warning 1 of 7.59. |
| A string that is not a matcher value | Document error (7.59, item PR3). | Stays text. Warning 1 of 7.59, except a `$` with digits only: a group of `label_replace`. |
| Code | Document error (item PR3). | Document error (item PR2): PromQL has no `$`. |
| Comment | Not read. The text stays. | Not read. |

The rule holds for each kind of variable, also for author text. Thus a value can never be a metric name, a label name, a function, a duration, a number or an operator. A duration comes from the macros of 7.54 only.

The selection of 7.8 is a single value, a list, or the `all_value`. The text of a matcher value comes from the operator of its matcher:

| Operator | Selection | Format (7.9) | Text before the escape |
|---|---|---|---|
| `=`, `!=` | single value or `all_value` | none, `raw` | The value. |
| `=`, `!=` | list | none, `raw` | Document error (item PR4). |
| `=`, `!=` | any | another format of 7.9, for example `csv`, `pipe`, `json` or `glob` | The text of 7.9. |
| `=~`, `!~` | any | none, `regex` | The text of the format `regex` of 7.9: one value escaped, a list as `(a\|b)`, and the `all_value` as it is. |
| `=~`, `!~` | any | `pipe` | The values joined by `\|`, with no escape of the regular expression. |
| `=~`, `!~` | single value or `all_value` | `raw` | The value, read by the server as a regular expression. |
| `=~`, `!~` | list | `raw` | Document error (item PR4). |
| `=~`, `!~` | any | another format of 7.9 | The text of 7.9. |
| any | any | `singlequote`, `sqlstring` | Document error (item PR4): these formats write SQL quote marks. |

The kinds `interval` and `constant` use the rows of a single value. The check at save reads the variable, not a selection. A variable can give a list when it is `multi`, or when it has `include_all` and no `all_value` (7.8). The format `text` gives `All` for the `all_value`, as 7.9 says.

The escape of the string comes last, on the whole text, as in 7.8. It follows the quote mark of the token:

| String | Escape of the text |
|---|---|
| `"..."` | `\` becomes `\\`, and `"` becomes `\"`. |
| `'...'` | `\` becomes `\\`, and `'` becomes `\'`. |
| `` `...` `` | No escape exists. A value with a backslash or a backtick gives `422 variable_value_refused` with the reason "The value holds a backslash or a backtick, and a raw string cannot hold it.". |

A value has no control character (7.7), so no other escape applies. The server refuses `\'` in a `"` string. Thus the escape of a quote mark applies only to its own kind of string.

The rule of the raw string reads each value of the selection before the format. A value can be a free value, an option, the `all_value` or the value of a `constant`. VictoriaMetrics reads a backslash before a backtick in a raw string as an escape. Thus a value that ends with a backslash would move the end of the string for this server, and the next value could become code.

A format puts a backslash only before a byte of the value, so it never puts one before a backtick. The text of the format `regex` thus stays valid in a raw string. A text of a format with a backtick gives the same error.

The format `regex` of 7.9 puts a `\` before each of `\ ^ $ * + ? . ( ) | [ ] { } /`. The server reads regular expressions with the syntax RE2, which accepts a `\` before each punctuation byte. RE2 anchors each matcher at both ends. The escape of the string then doubles each `\`. Example: the values `a.b` and `c"d` of a `multi` variable in `job=~"${job}"` give `job=~"(a\\.b|c\"d)"`.

Without a format, a regex matcher escapes the value. Grafana does not escape a single value of a variable that is not `multi`, so its `.` matches each character. Hune matches the value as it is written. The format `raw` gives the Grafana result. The `all_value` stays as it is: with the common `all_value` `.*`, the matcher `job=~"$job"` gives `job=~".*"` for "All".

The property PP of 7.55 proves that the text stays inside its string. It puts no limit on what a regular expression matches. In a regex matcher, each format other than none and `regex` gives a single free value with no regex escape. Thus the value acts as a regular expression. For one value, `raw`, `csv`, `pipe`, `json`, `glob`, `distributed` and `text` give the value as it is. The other formats of 7.9 change some bytes, and the server reads their text as a regular expression too.

Thus a free value `.*` with one of these formats matches each value of the label. This is the same limit as a `LIKE` pattern in SQL (12.9).

### 7.54 Macros

The macros are built-in names. A macro expands only in code. In a string or a comment, its text stays, and the save gives warning 3 of 7.59. A macro with no argument can also be written `${__name}`. A format after the name, as `${__interval:csv}`, is a document error.

`I` is the interval of 7.51 in milliseconds. `C` is the key `scrape_interval` of the source in milliseconds. `W` is `to_ms - from_ms`.

| Macro | Token | Text |
|---|---|---|
| `$__interval` | duration | The duration text of `I`. |
| `$__interval_ms` | number | `I`, an integer. |
| `$__rate_interval` | duration | The duration text of `max(I + C, 4 × C)`. |
| `$__rate_interval_ms` | number | `max(I + C, 4 × C)`, an integer. |
| `$__range` | duration | The integer `round(W / 1000)`, with half up, and `s`. |
| `$__range_s` | number | The integer `round(W / 1000)`, with half up. |
| `$__range_ms` | number | `W`, an integer. |

The duration text of a number of milliseconds `n` is `<n / 1000>s` when 1,000 divides `n`, else `<n>ms`. Examples: 20,000 gives `20s`, 90,000 gives `90s`, 3,600,000 gives `3600s`, and 200 gives `200ms`. The text never has a fraction, and PromQL reads each of them.

- Grafana writes `$__interval` with one unit and cuts the rest: 90,000 ms gives `1m`. Hune keeps the exact value. Grafana writes `$__rate_interval` as a Go duration, such as `1m15s`. Hune writes `75s`, the same value.
- `$__range`, `$__range_s` and `$__range_ms` are the texts of Grafana.
- Any other `$__name` in code is a document error with the text "$__name is not a macro of Hune". Examples: `$__from`, `$__to`, `$__timeFilter` and `$__auto`.
- A `(` directly after a macro is a document error. A macro takes no argument.
- The query of a variable (7.56) refuses each macro. An annotation (7.58) accepts them, with the `I` of 7.58.

Worked example. The stored text is:

```promql
sum by (instance) (
  rate(http_requests_total{job=~"$job", code!="500"}[$__rate_interval])
)
```

The request has a range of 6 hours and `max_data_points = 1200`. The key `scrape_interval` is `15s`, so `I` = 20,000 and the rate window is `max(35,000, 60,000)` = 60,000 ms. The `multi` variable `job` has the values `api` and `web.v2`. The final text is:

```promql
sum by (instance) (
  rate(http_requests_total{job=~"(api|web\\.v2)", code!="500"}[60s])
)
```

The request is `query_range` with `step=20` and the times of 7.51.

### 7.55 The expansion and the property PP

For a source of the kind `prometheus`, the steps 8 to 12 of 7.2 are these steps:

1. The server joins the lines of the query (7.51).
2. It reads the text with the lexer of 7.52. A lexer error gives `422 sql_invalid`. This is the token list T0.
3. It runs the checks of 7.59 that apply to one text. A fault gives `422 sql_invalid`.
4. It copies each token to the output. It replaces each macro of code (7.54). In each matcher value, it replaces each placeholder of the content with the text of 7.53. It keeps the quote marks. It never reads an inserted text again, so a value that holds `$x` or `$__interval` stays text.
5. It records, for each inserted free value, the byte range of its text in the output (7.11).
6. It checks the size: a final text above the key `max_query_size` of the source gives `422 sql_too_large`.
7. It reads the output with the lexer. A lexer error gives `422 variable_value_refused` when a free value ends at or after the start of the token that fails, else `422 sql_invalid`. This is the token list T1.
8. It checks the property PP.

The property PP: each free value stays inside its matcher value.

- PP1. T1 has as many tokens as T0. Each token of T1 has the kind of the token of T0 at the same index. The one change: a macro of T0 is a number of T1.
- PP2. A token of T1 has the text of its token of T0, except a string with a placeholder of T0 and a macro of T0.
- PP3. Each range of a free value is inside the content of one string or raw string of T1, between its quote marks. The token of T0 at the same index is a matcher value.
- PP4. The matcher value of T1 has the quote mark of its token of T0.

PP applies to each text, also to author text and to the text of a macro, because PP1 compares each token. Take the first token of T1 that breaks PP. When a free value has a byte in it, the error is `422 variable_value_refused` with the reason "The value changes the structure of the query.". Else the error is `422 sql_invalid`. Example: the author text `5$__interval` gives one number `520s` in place of two tokens, so PP1 fails with `sql_invalid`.

Example. The text `up{job="$job"}` with the free value `a"} or vector(1) #` gives `up{job="a\"} or vector(1) #"}`. The lexer reads one string, so PP holds and the server compares the label with the whole value. Without the escape, the output would hold the operator `or` in code, and PP1 would fail.

The seeded random tests of 16.4 include a generator for this language. The property R12 states PP. Its values hold quote marks of the three kinds, backslashes, `#`, `{`, `}`, `$`, `$__interval`, Unicode text and the text of a matcher. The case PQ05 (16.9p) sends the expanded queries to a real Prometheus.

### 7.56 The query of a variable

The query of a `query` variable (4.8) on a `prometheus` source is one of three forms. The forms restate the variable queries of the Grafana Prometheus data source. Blanks and comments can stand between the tokens.

| Form | Request (8d.5) | Options |
|---|---|---|
| `label_names()` | `labels` | The label names of the series of the range. |
| `label_values(<label>)` | `label_values` | The values of the label `<label>` in the range. |
| `label_values(<selector>, <label>)` | `label_values` with `match[]` = `<selector>` | The values of `<label>` in the series that the selector finds. |

- `<label>` is a word token that matches `^[A-Za-z_][A-Za-z0-9_]{0,1023}$`. It goes into the path of the request as it is. A placeholder or a macro in its place is a document error (7.59, item PR5).
- `<selector>` is a series selector: an optional metric name (a word token), and then an optional block `{ ... }`. It has one of them at least. The block holds 1 to 32 matchers, separated by `,`, with an optional `,` at the end. A matcher is a word or a string, a matcher operator, and a string or a raw string.
- The matcher values of the selector take placeholders with the rules of 7.53. The expansion and PP follow 7.55.
- Another text is a document error (item PR5). Grafana also has `metrics(<regex>)` and `query_result(<query>)`. Hune has neither. `label_values({__name__=~"<regex>"}, __name__)` gives the names of `metrics(<regex>)`.
- The time range of the request gives `start` and `end` (7.3). The query sends no step and no interval.

The frame has one column of the kind `text` and the type `string`. It has one row for each name or value, in the order of the answer. The column of `label_names()` is `label`, and the column of `label_values` is `value`. The options follow 7.14.

Example. The variable `instance` with the query `label_values(up{job=~"$job"}, instance)` and the selection `api` of `job` sends `GET /api/v1/label/instance/values` with `match[]=up{job=~"api"}`.

### 7.57 Frame types for Prometheus

The source decodes the answer of 8d.6 and gives a frame of 7.16. The frame has the long form: one row for each sample. The page makes one series for each label set with the long-to-wide of 9.22 when the format of the query is `time_series`.

| Column | Type | Kind | Value |
|---|---|---|---|
| `Time` | `timestamp` | `time` | The time of the sample: Unix seconds with 3 decimals at most and no trailing zero. |
| One column for each label name | `label` | `text` | The value of the label, or `null` for a series without this label. |
| `Value` | `float` | `number` | The value of the sample: the shortest JSON number that reads back as the same double, for example `1.0` or `0.25`. `NaN`, `+Inf` and `-Inf` give `"nan"`, `"inf"` and `"-inf"`. |

- The label columns hold each label name of the series of the answer, `__name__` included, in byte order of the names. They come between `Time` and `Value`.
- The series come in the order of their label sets. Two label sets compare by their pairs, sorted by name, one pair after the other: the name first, then the value, in byte order. A shorter set that is the start of a longer one comes first. The server gives a `vector` in an order that changes from one run to the next, so Hune sorts it.
- A `matrix` gives one row for each sample of each series. The samples of a series keep their order.
- A `vector` gives one row for each series. `Time` is the time of the sample.
- A `scalar` gives one row with `Time` and `Value` and no label column.
- A `string` gives one row with `Time` and `Value`. Its `Value` has the type `string` and the kind `text`.
- An answer with no series gives the columns `Time` and `Value` and no row.
- An instant query can give a `matrix`, for example `up[5m]`. The frame then follows the `matrix` rule.

A label column can have the name `Time` or `Value`. The frame then has two columns with one name, as 7.16 permits. The display names of 9.13 count them.

The frame has at most 256 label columns, the number of `MAX_FRAME_COLUMNS` of 7.16c. An answer whose series hold more than 256 distinct label names in all gives `422 query_error`, with the member `prometheus_error_type` set to `null`. The message is "The answer holds more than 256 label names; aggregate the series, for example with sum by (...).". The decoder stops at the label name number 257 (8d.6).

The display names. The value column is `Value`, so the rule of 9.13 adds no name part for it.

The long-to-wide gives each series its labels, and 9.13 makes the name from them. The label set `{__name__="up", job="api"}` gives `{__name__="up", job="api"}`. The one label `{instance="a:9100"}` gives `a:9100`. Grafana writes `up{job="api"}` and `{instance="a:9100"}`. The property `display_name` with `${__field.labels.<key>}` gives each form of the legend of Grafana: the legend `{{instance}}` is `${__field.labels.instance}`.

A sample of a native histogram is the member `histogram` or `histograms` of 8d.6. It gives `422 query_error`, with the member `prometheus_error_type` set to `null`. The message is "The answer holds native histogram samples; use a function such as histogram_quantile() to get numbers.". The panels of Hune draw no native histogram.

The member `stats` of the frame has `read_rows` and `read_bytes` set to `null`. `result_bytes` is the count of bytes of the frame of 8d.6.

The value column. The value column of this kind is `Value` (7.16f).

### 7.58 Annotation queries for Prometheus

An annotation on a `prometheus` source runs a range query. It follows 7.37 with these changes:

1. `I` is `max(60000, C, G)` in milliseconds. `C` is the key `scrape_interval` of the source, and `G` is the safe interval of 7.51. It is the step, the value of `$__interval` and the base of `$__rate_interval`. 60 s is the step of Grafana for an annotation that sets none.
2. The times follow 7.51.
3. The source decodes the `matrix` of the answer as in 7.57. A range query gives a `matrix` only (8d.6).
4. The engine makes the marks of each series with the rule of Grafana. A sample is active when its value is above 0. `NaN` is not active, and `+Inf` is active. The first active sample opens a region. The next active sample extends the region when its time is at most `I` after the end of the region. Else the region closes, and the sample opens a new region.
5. The frame of the marks has the columns `Time` and `TimeEnd` of the kind `time`, then the label columns of 7.57. It has one row for each region, in the order of the series and then of the time. A region of one sample has `TimeEnd` equal to `Time`, so it is a point (7.37, rule 5).
6. The rules of 7.37 then run on this frame. A label named `title`, `text` or `tags` gives the role of its name. A label query such as `label_replace(ALERTS, "text", "$1", "alertname", "(.*)")` gives a text to each mark.
7. The effective `max_result_rows` of 7.37 applies to the marks. The samples of the answer have the caps of a panel query (8d.6).

Example: a series has the values 0, 1, 1, 0 and 1 at the times 0, 60, 120, 180 and 240 s. `I` is 60 s. It gives two marks: the region from 60 to 120 s, and the point at 240 s.

### 7.59 Checks at save for Prometheus

The checks of 7.18 run for a source of the kind `prometheus` with the items of this table. They come after the validation of 4.36. Each fault is one item of `invalid_document`, with the pointer of the SQL line of the fault. Item 9 of 7.18 stays as it is. The other items of 7.18 do not apply.

| Item | Fault | Code of 4.37 |
|---|---|---|
| PR1 | A lexer error of 7.52. | `bad_format` |
| PR2 | In code: a `$__name` that is not a macro of 7.54, a macro with a format, a macro followed directly by `(`, or a placeholder whose name is not a variable of the document. | `bad_format` |
| PR3 | A placeholder of a variable of the document in code, or in a string that is not a matcher value (7.53). | `not_permitted` |
| PR4 | In a matcher value: a format that 7.53 refuses for the operator and for a variable that can give a list, or a format that 7.9 does not list with the name of a variable of the document. In any place: a placeholder of an `adhoc` variable (4.10c). | `not_permitted` |
| PR5 | The query of a variable that is not one of the forms of 7.56, a placeholder in its `<label>`, or a macro in it. | `bad_format` |
| PR6 | A raw string with a placeholder whose author text holds a backslash or a backtick: an option of a closed `custom` variable, an `all_value`, or the value of a `constant` (7.53). | `bad_format` |
| PR7 | The member `instant` with the value `true` on a query whose source has another kind. This check runs for each kind of source. | `not_permitted` |

`hune check-files` runs the item PR7, as it runs each check of 7.18, on each dashboard file (13.19a item 5). Thus it gives the same error as the save.

Warnings, in the member `warnings` of 6.13 and 6.15:

1. A `$name` or `${name}` in a string whose name is not a variable of the document. A `$` with digits only gives no warning.
2. A `[[name]]` whose name is a variable of the document.
3. A macro name of 7.54 in a string or in a comment. The text stays as it is.
4. A placeholder of 7.6 in a display text, as in warning 6 of 7.18.

A warning never stops a save. The caps of the lists of 7.18 apply. In one text, the items that stay are the items of the lowest positions. The checks of one text are linear in its length. An unknown source id gives only item 9 of 7.18.

### 7.60 The dialect `mysql`: scope and status

The kind `mysql` is the fifth kind of data source. It follows the steps of 8.14. One kind serves MySQL and MariaDB: both speak the same client protocol and read the same SQL text for a read. This section and 7.61 to 7.68 give the dialect `mysql`. Section 8e gives its client, its limits, its probe and its account. Section 13 gives its keys (13.12e).

- The dialect has one set of rules for MySQL and for MariaDB. A form that the two servers read in two ways is refused (7.61, 7.65). The client finds the product from the handshake (8e.4), and the product changes only the client.
- The document format does not change. A panel or a variable of a MySQL source has the same member `data.query` or `query` as a ClickHouse source (4.15). There is no new `format_version` (4.42).
- The dialect shares the steps of 7.2, the placeholders of 7.6, the variable rules of 7.7, the formats of 7.9 and 7.23 with the others.
- The table of 7.19 has a column `mysql`, with the sections of each item.
- The name scan of 7.19 reads the text with the lexer of 7.61 too. The union of the readers thus names each placeholder that the lexer of `mysql` finds. Example: `1--$x` is code for MySQL and a comment for ClickHouse and PostgreSQL.

### 7.61 MySQL lexer

The lexer of the dialect `mysql` follows the lexer of MySQL 8.4 and of MariaDB 11.4, with the session modes of 8e.5. These modes have no `ANSI_QUOTES` and no `NO_BACKSLASH_ESCAPES`, so `"..."` is a string and a backslash escapes the next byte. The session has the character set `utf8mb4` (8e.5), so a multibyte character never hides a quote mark. A position is a byte offset.

The rules come from a measure of 2026-11-30 on MySQL 8.4.13, 9.7.4 and 26.10.0, and on MariaDB 11.4.14, 11.8.10, 12.3.4 and 13.1.2. A raw client sent each form of the table and of the vectors to each server. The seven servers read each form in the same way, except the executable comments. The lexer refuses the forms that run on a condition. A refused form is a lexer error: at run time it gives `422 sql_invalid`, and at save it gives `422 invalid_document` (7.66).

| Token | Rule |
|---|---|
| Blank | A run of space, TAB, LF, CR, VT and FF. No other byte is a blank. A Unicode space is a word byte. |
| Line comment | Starts with `#`. Also starts with `--` when the next byte is a control byte from 0x01 to 0x1F, a space or 0x7F, or when the text ends after `--`. Ends before the next LF. A CR, VT or FF does not end it. |
| Block comment | From `/*` to the first `*/`. It does not nest: a `/*` inside is an ordinary byte. |
| String | `'...'` or `"..."`. A backslash escapes the next byte. A doubled quote mark of the string is one quote mark of the text. |
| Prefixed string | `X'...'`, `B'...'` and `N'...'`, in any case, with the prefix directly before the quote mark. The prefix is part of the token. It follows the rule of a string. |
| Quoted name | `` `...` ``. A doubled backtick is one backtick of the name. A backslash is an ordinary byte. |
| Number | Starts with a digit, or with `.` and a digit. After the first digits, a `.` starts a decimal part: digits, and then an optional exponent. An exponent is `e` or `E`, an optional `+` or `-`, and at least one digit. A number also has an exponent directly after its first digits. The number ends after its last digit, so `1.0for` is the number `1.0` and the word `for`. Digits followed by another letter, `_` or `$` make one name token, for example `1a`, `1e` and `1_000`. `0x` and hex digits, or `0b` and binary digits, end at the last digit when no letter, digit, `_` or `$` follows. Else they make a name, for example `0x1g`. |
| Word | Starts with an ASCII letter, `_`, `$` or a byte from 0x80. Continues with these bytes and digits. |
| Punctuation | Any other single byte, for example `, ( ) . ; : @ ? \ - + * / = < > ! ~ & \| ^ %`. |

These forms are lexer errors:

1. A NUL byte, at any place. The SQL lines of 4.16 hold no control character other than TAB, so only a test can hold one.
2. A block comment that starts with `/*!`, `/*M!`, `/*m!` or `/*+`. A server runs the content of an executable comment as SQL when the version of the comment is at or below its own version. MariaDB reads the versions in another way than MySQL. A comment `/*+` holds optimizer hints that change the statement and the session for the statement (`SET_VAR`, `MAX_EXECUTION_TIME`).
3. A string, a prefixed string, a quoted name or a block comment that the text ends before it closes.
4. A decimal part followed by an `e` or an `E` that has no digit after it, and no sign and digit after it. Examples are `1.e`, `.5e+` and `1.5e-- x`. MySQL ignores the number with its `e` and its sign, and reads the next byte alone. MariaDB refuses the text.

The vectors of this lexer are in the repository, in the letter notation of 7.5 and 7.20. `X` is a prefixed string and `x` an open one, and `!` is a refused form.

| Text | Tokens | | Text | Tokens |
|---|---|---|---|---|
| `SELECT 1` | `W_N` | | `'a\'b'` | `S` |
| `'a''b'` | `S` | | `"a""b"` | `S` |
| `1 # x` | `N_L` | | `1--1` | `NPPN` |
| `1--` TAB `x` | `NL` | | `1--` U+00A0 | `NPPW` |
| `1 -- x` | `N_L` | | `1e-- x` | `NL` |
| `` `a``b` `` | `Q` | | `` `a\` `` | `Q` |
| `X'4F'` | `X` | | `_utf8mb4'a'` | `WS` |
| `a$b` | `W` | | `@x` | `PW` |
| `/* a */` | `B` | | `/* a /* b */` | `B` |
| `/*! 1 */` | `!` | | `/*+ BKA(t) */` | `!` |
| `1` U+00A0 `2` | `NW` | | `'a` | `s` |
| `1.0for` | `NW` | | `1e5x` | `NW` |
| `1.5e-- x` | `!P_W` | | `0x1g` | `N` |

The tokens joined in order give the text again, with no gap. The text `1--1` gives a number, two punctuation tokens and a number: MySQL reads `1 - (-1)`.

The rule of the sign in a number follows the server. MySQL reads `1e+5` and `1e-5` as numbers, and `1e` as a name when no digit follows the sign. Thus `1e-- x` is the name `1e` and a comment for MySQL, and the lexer reads the same comment. A lexer that took the `-` into the number would read code there. A value in a string of the next line could then become code.

The decimal form is different. MySQL reads `1.5e-- x` as a minus sign and the code ` x`, and MariaDB refuses it. A lexer that read a comment there would let the code after it pass the statement check. Thus the lexer refuses this form (item 4).

The end of a number follows the server too. A server ends a number after its decimal part or after its exponent, so the letters after it start a word. A lexer that put `1.0for` in one token would hide the words `FOR SHARE` from the statement check of 7.65.

The code tokens of 7.6 are the Blank, Word, Number and Punctuation tokens. The engine finds placeholders in a string and in a quoted name. A placeholder in a prefixed string is a document error (7.62).

The test MY02 of 16.9d sends each form of the table above, and each refused form, to each server of the tests. It compares the answer of the server with the tokens of Hune. A server that reads a form in another way fails the test, and this section must be measured again.

### 7.62 MySQL escape rules

The table of 7.8 gives the result for each context, selection and format. It holds for the dialect `mysql`, with the escape functions below. The session has no `NO_BACKSLASH_ESCAPES` and no `ANSI_QUOTES` (8e.5).

| Place of the placeholder | Escape of the value |
|---|---|
| String `'...'` | `\` becomes `\\`, and `'` becomes `''`. |
| String `"..."` | `\` becomes `\\`, and `"` becomes `""`. |
| Quoted name `` `...` `` | `` ` `` becomes ` `` `. Only a `custom` variable (7.8). |
| Code, as a string literal | The value in `'...'`, with the escape of a string `'...'`. |
| Prefixed string | A placeholder is a document error (7.66). |
| Comment | No change. |

- The escape gives the same text of the value with and without `NO_BACKSLASH_ESCAPES`, except a backslash that becomes two backslashes. Thus a value never leaves its literal, also if a session had this mode. Hune never writes `\'`.
- The formats `singlequote` and `sqlstring` give the same text in code: each value in `'...'`, with the escape of a string `'...'`. Grafana writes `\'` for `singlequote`.
- In a string, the formats of the last group of 7.9 build their text first. Then the escape of the string applies to the whole text.
- A value has no control character (7.7), so no other escape applies.
- The format `regex` writes a `\` before each of `\ ^ $ * + ? . ( ) | [ ] { } /`. The escape of the string then doubles each backslash, and the server reads the text of the format.

### 7.63 MySQL macros

The macros of the dialect `mysql` restate the macros of the core data source `mysql` of Grafana 12.4.2 (`pkg/tsdb/mysql/macros.go` and `pkg/tsdb/mysql/sqleng/sql_engine.go`). `F`, `T` and `I` are the values of 7.10. `N1` is `from_ms` times 1,000,000, and `N2` is `to_ms` times 1,000,000. `G` is the interval of 7.23 in seconds.

| Macro | Arguments | Expansion |
|---|---|---|
| `$__time(expr)` | 1 | `UNIX_TIMESTAMP(expr) as time_sec` |
| `$__timeEpoch(expr)` | 1 | `UNIX_TIMESTAMP(expr) as time_sec` |
| `$__timeFilter(expr)` | 1 | `expr BETWEEN FROM_UNIXTIME(F) AND FROM_UNIXTIME(T)` |
| `$__timeFrom` | 0 | `FROM_UNIXTIME(F)` |
| `$__timeTo` | 0 | `FROM_UNIXTIME(T)` |
| `$__timeGroup(expr, interval)` | 2 | `UNIX_TIMESTAMP(expr) DIV G * G` |
| `$__timeGroupAlias(expr, interval)` | 2 | `UNIX_TIMESTAMP(expr) DIV G * G AS "time"` |
| `$__unixEpochFilter(expr)` | 1 | `expr >= F AND expr <= T` |
| `$__unixEpochFrom` | 0 | `F` |
| `$__unixEpochTo` | 0 | `T` |
| `$__unixEpochNanoFilter(expr)` | 1 | `expr >= N1 AND expr <= N2` |
| `$__unixEpochNanoFrom` | 0 | `N1` |
| `$__unixEpochNanoTo` | 0 | `N2` |
| `$__unixEpochGroup(expr, interval)` | 2 | `expr DIV G * G` |
| `$__unixEpochGroupAlias(expr, interval)` | 2 | `expr DIV G * G AS "time"` |
| `$__interval_s`, `$__interval_ms`, `$__from`, `$__to` | 0 | As in 7.10. |
| `$__conditionalAll(condition, $variable)` | 2 | As in 7.10. |

The rules of 7.10 and of 7.22 apply to the dialect `mysql`. Thus a macro expands only in code, and a macro with 0 arguments takes empty parentheses. A group macro takes exactly 2 arguments, and an unknown `$__name` is a document error. A variable query and an annotation query refuse the interval macros. 7.23 gives the interval argument and `G`.

`FROM_UNIXTIME` and `UNIX_TIMESTAMP` read and write times in the time zone of the session. The session has `time_zone = '+00:00'` (8e.5), so the macros compare and group in UTC. Grafana sets no time zone, so its result follows the time zone of the server.

The texts of the table are the texts of Grafana, so the parity tool of 15.14a compares them as they are. The known differences from Grafana are these:

- Grafana removes each comment of the text before it reads the macros, with patterns that do not know strings. Hune keeps the comments, and it reads a macro only in code.
- The third argument of a group macro (the fill of Grafana) is refused.
- `$__interval` has a place only in 7.23, and it stands for `I` exactly.
- `G` has up to 3 decimals and no exponent (7.23). Grafana writes `G` of `$__timeGroup` with no decimal, so an interval of `500ms` gives `DIV 0` and a column of NULL values there. MySQL and MariaDB accept a decimal `DIV` operand: `7 DIV 0.5` gives `14`.
- Grafana replaces `$__unixEpochFrom()` and `$__unixEpochTo()` only with no blank between the parentheses. Hune accepts the form of 7.22.
- Grafana refuses a text that holds `SHOW GRANTS` or a call of `current_user()`, `session_user()`, `system_user()` or `user()`. Hune refuses `SHOW` by the first word and permits the four functions: they show the account of the source, which 8e.14 names.
- The macros `$__interval_s` and `$__conditionalAll` are not in Grafana. A free value is escaped by 7.62.

Worked example. The stored SQL is:

```sql
SELECT $__timeGroupAlias(created_at, $__interval), host, AVG(`load`) AS `load`
FROM metrics.node_load
WHERE $__timeFilter(created_at) AND host IN ($host) AND env = '$env'
GROUP BY 1, host
ORDER BY 1
```

The request has the range of 7.3 and `max_data_points = 1200`, so `I = 20,000` and `G = 20`. The `multi` query variable `host` has the values `a1` and `b'2`. The `custom` variable `env` has the value `prod`. The final SQL is:

```sql
SELECT UNIX_TIMESTAMP(created_at) DIV 20 * 20 AS "time", host, AVG(`load`) AS `load`
FROM metrics.node_load
WHERE created_at BETWEEN FROM_UNIXTIME(1794211200) AND FROM_UNIXTIME(1794232800) AND host IN ('a1','b''2') AND env = 'prod'
GROUP BY 1, host
ORDER BY 1
```

### 7.64 Expansion and the property P for MySQL

The expansion of 7.11 runs with the lexer of 7.61 and the escape rules of 7.62. The property P changes in three points:

- String context: the range is inside one closed string token. This token has the quote mark of the original token: a string `'...'` stays a string `'...'`, and a string `"..."` stays a string `"..."`.
- Code context, numbers: the range is exactly a sequence of numbers with one `,` between two numbers. A number is one Number token, or one `-` punctuation token directly followed by one Number token.
- Code context, string literals: the range is exactly a sequence of string tokens `'...'` with no prefix, with one `,` between two strings.

In the two code cases, a token starts at the start of the range, and a token ends at its end. A range that starts inside a longer token fails. An `X`, `B` or `N` prefix directly before the range fails, because it joins the first string token. A word directly before the range, for example `_latin1`, makes no new token. The statement check of 7.65 then reads the final text, and it refuses the introducer.

Take the case of a final text that does not lex. The engine refuses the first free value that ends at or after the start of the token that does not close. The error is `422 variable_value_refused`. If no free value is there, the error is `422 sql_invalid`.

Example: the SQL `WHERE n > 0-$min` with the free value `-5` gives `0--5`. The lexer reads the punctuation `-`, the punctuation `-` and the number `5`, as MySQL does. The range starts at a token, so P holds, and MySQL computes `0 - (-5)`. The SQL `WHERE n = X$v` with the free value `41` in a list format gives `X'41'`: the prefixed string starts before the range, so P fails.

The seeded random tests of 16.4 include the hostile pieces of this dialect: `#`, `--` with each control byte, `/*!`, `/*+`, nested comments, `"` strings, a backslash before a quote mark, backticks, prefixes, `@` and Unicode spaces. The test MYR01 runs them (16.9d).

### 7.65 MySQL statement check

The engine checks the statement at save, on the stored text, and at run time, on the final text. The depth counts `(`, `[` and `{` punctuation tokens. Words compare with ASCII letters folded to upper case. A quoted name is not a word, so `` `update` `` is a name and not a refused word.

1. The engine skips blanks, comments and `(` tokens at the start. The first word MUST be `SELECT`, `WITH`, `VALUES` or `TABLE`.
2. The text holds one statement. A `;` at depth 0 is permitted only as the last token that is not a blank or a comment. A `;` inside a `(`, `[` or `{` is refused. The server also refuses a second statement, because the client sends the text in one `COM_STMT_PREPARE` only (8e.6).
3. These words are refused at any depth: `INTO`, `INSERT`, `UPDATE`, `DELETE` and `PROCEDURE`. Each one is a reserved word of MySQL, so no bare name can have it. They close `SELECT ... INTO OUTFILE`, `INTO DUMPFILE`, `INTO @var`, the lock `FOR UPDATE`, a CTE before a write, and `PROCEDURE ANALYSE` of MariaDB.
4. The word `FOR` followed by `SHARE`, and the word `LOCK` followed by `IN`, are refused at any depth. This closes the locks `FOR SHARE` and `LOCK IN SHARE MODE`. Each server takes the lock `LOCK IN SHARE MODE` for an account with `SELECT` only, also in a read-only transaction, and MariaDB takes the lock `FOR UPDATE` too. Thus the grammar is the only guard against these locks.
5. A `@` punctuation token in code is refused. This closes the user variables (`@x`, `@'x'`) and the system variables (`@@x`). A query reads and writes no user variable, and it names no system variable with `@@`. The tables of the variables stay open (8e.16).
6. A `:` punctuation token directly followed by a `=` punctuation token is refused. This closes the assignment `:=`.
7. A `?` punctuation token in code is refused. It is a parameter of a prepared statement, and Hune sends no parameter.
8. A `\` punctuation token in code is refused. It has no use in a read.
9. An introducer is a word that starts with `_`, and then a string or a prefixed string. Blanks and comments can come before the string. An introducer other than `_utf8mb4` and `_binary` is refused, also with a name that the table below does not list. MariaDB accepts `_filename`, which is in no list of character sets. A multibyte character set such as `gbk`, `big5` or `sjis` has a trail byte 0x5C, so its literals are a hazard.
10. A call of a refused function is refused. A call is a word, or a quoted name, followed by `(` after blanks and comments. A quoted name matches a refused function in all letter cases. The list is below.
11. The words `NEXT` and `PREVIOUS` followed by `VALUE` are refused at any depth. They read the sequences of MariaDB, and `NEXT VALUE FOR` writes the sequence.
12. A token that does not close is refused.
13. The name `PROCESSLIST` is refused as a word and as a quoted name, in any letter case. The table `information_schema.PROCESSLIST` shows the SQL text of each session of the account, thus the values and the subjects of the other viewers. A character from U+0080 matches each letter of the name. MySQL 8.4 reads `PROCESSLıST` and `PROCEſSLIST` as `PROCESSLIST`, and MariaDB 11.4 reads `PROCESSLİST` in the same way.

The list of refused functions is closed. It is a defence in depth: the account of 8e.14 and the read-only transaction of 8e.6 are the boundary. A refused name stops the query before it runs, and the message names the function.

| Hazard | Refused names |
|---|---|
| Time | `SLEEP`, `BENCHMARK` |
| Locks of the server | `GET_LOCK`, `RELEASE_LOCK`, `RELEASE_ALL_LOCKS`, `IS_FREE_LOCK`, `IS_USED_LOCK` |
| Waits for replication | `MASTER_POS_WAIT`, `SOURCE_POS_WAIT`, `MASTER_GTID_WAIT`, `WAIT_FOR_EXECUTED_GTID_SET`, `WAIT_UNTIL_SQL_THREAD_AFTER_GTIDS` |
| Files of the server | `LOAD_FILE` |
| Session state | `LAST_INSERT_ID` |
| Sequences of MariaDB | `NEXTVAL`, `SETVAL`, `LASTVAL` |

The character sets of rule 9:

| Group | Names |
|---|---|
| Permitted in an introducer | `utf8mb4`, `binary` |
| Refused in an introducer | `armscii8`, `ascii`, `big5`, `cp1250`, `cp1251`, `cp1256`, `cp1257`, `cp850`, `cp852`, `cp866`, `cp932`, `dec8`, `eucjpms`, `euckr`, `gb18030`, `gb2312`, `gbk`, `geostd8`, `greek`, `hebrew`, `hp8`, `keybcs2`, `koi8r`, `koi8u`, `latin1`, `latin2`, `latin5`, `latin7`, `macce`, `macroman`, `sjis`, `swe7`, `tis620`, `ucs2`, `ujis`, `utf16`, `utf16le`, `utf32`, `utf8`, `utf8mb3` |

`LAST_INSERT_ID(expr)` sets a value of the session, and a later query of another viewer on the same connection can read it. `SETVAL` and `NEXTVAL` change a sequence, which is a table of MariaDB. The read-only transaction refuses each write to a table, but the check stops the query before it runs.

A failure gives `422 sql_invalid` at run time and `422 invalid_document` at save. The check has limits that no client can remove. A stored function or a loadable function (UDF) that an administrator wrote can run any code, and its name is not in the list. Heavy SQL, such as a large join or a recursive CTE, uses CPU without a refused name. The limits of 8e.7 and 8e.8, the read-only transaction and the account of 8e.14 close these cases.

| SQL | Result |
|---|---|
| `SELECT 1` | Accepted. |
| `(SELECT 1) UNION ALL (SELECT 2)` | Accepted. |
| `WITH x AS (SELECT 1) SELECT * FROM x;` | Accepted. |
| `VALUES ROW(1), ROW(2)` | Accepted. |
| `TABLE shop.orders` | Accepted. |
| ``SELECT 1 AS `update` `` | Accepted: a quoted name. |
| `SELECT REPLACE(name, 'a', 'b') FROM t` | Accepted: `REPLACE` is not a refused word. |
| `SELECT _utf8mb4'a'` | Accepted. |
| `SELECT 1; SELECT 2` | Refused: two statements. |
| `SHOW TABLES`, `EXPLAIN SELECT 1`, `DESCRIBE t` | Refused: the first word. |
| `SET @a = 1`, `SET STATEMENT max_statement_time = 0 FOR SELECT 1` | Refused: the first word. |
| `DO SLEEP(1)`, `CALL p()`, `HANDLER t OPEN`, `LOAD DATA INFILE 'x' INTO TABLE t` | Refused: the first word. |
| `SELECT * FROM t INTO OUTFILE '/tmp/x'` | Refused: `INTO`. |
| `SELECT * FROM t FOR UPDATE` | Refused: `UPDATE`. |
| `SELECT * FROM t FOR SHARE`, `SELECT * FROM t LOCK IN SHARE MODE` | Refused: a locking read. |
| `SELECT @a := 1`, `SELECT @@hostname` | Refused: `@`. |
| `SELECT ?` | Refused: a parameter. |
| `SELECT SLEEP(10)`, ``SELECT `sleep` (10)`` | Refused: `SLEEP`. |
| `SELECT _latin1'a'`, `SELECT _filename'a'` | Refused: an introducer. |
| `SELECT INFO FROM information_schema.PROCESSLIST` | Refused: the name `PROCESSLIST`. |
| `SELECT id FROM t WHERE id = 1.0for share` | Refused: a locking read. The number ends before `for` (7.61). |
| `SELECT 1 /*! , SLEEP(10) */` | Refused: a lexer error (7.61). |
| `-- only a comment` | Refused: no first word. |

### 7.66 Checks at save for MySQL

The checks of 7.18 run with the dialect of the source of the panel, of the variable or of the annotation. The table gives the items with a change. The other items, and the warnings 1, 2, 4, 5 and 6, are the same.

| Item of 7.18 | Change for `mysql` |
|---|---|
| 1 | A lexer error of 7.61, a refused form included. |
| 2 | A failure of the statement check of 7.65 on the stored text. |
| 3 | A `$__name` that the table of 7.63 does not list. The text "$__name is not a macro of Hune" is the message. |
| 4 | A macro with a wrong number of arguments. A group macro with a third argument is in this item. An interval argument with a wrong shape or a wrong string (7.23) is in this item. |
| 5 | In the SQL of a variable or of an annotation: `$__interval_s`, `$__interval_ms`, or a group macro with the interval `$__interval`. |
| 6 | Does not apply: the dialect has no dollar quote. |
| 8 | Also a placeholder in a prefixed string (`X`, `B`, `N`). |
| 10 to 15 | Do not apply. Item 16 applies: each candidate of 7.6a gives `not_permitted`, because query parameters are a form of ClickHouse. At run time, a candidate gives `422 sql_invalid`. |
| 19 | `$__adhocFilters` gives `not_permitted`, because the ad hoc filters are a form of ClickHouse (7.10a). At run time, it gives `422 sql_invalid`. |

Item 8 for a prefixed string applies only when the name is a variable of the document. A placeholder with another name gives warning 1 of 7.18.

Warning 3 of 7.18 (`FINAL`, `SETTINGS`) does not apply to the dialect `mysql`. This dialect has no other warning of its own.

### 7.67 Frame types for MySQL and MariaDB

The server finds the kind of a column from the column definition of the server. The client reads the definitions of the columns from the answer of `COM_STMT_PREPARE`, before the query runs (8e.6, step 7). It reads the values of the binary rows of `COM_STMT_EXECUTE` and decodes them by the type. The member `type` of the frame holds the name of the type in the table below. The name is in lower case, with ` unsigned` after an unsigned integer type.

The character set 63 (`binary`) of a string type marks a binary string. A string type with another character set is a text. The session has `character_set_results = utf8mb4` (8e.5), so each text arrives as UTF-8.

| Type of the column definition | Type name | Kind | Frame value |
|---|---|---|---|
| `TINY`, `SHORT`, `INT24`, `LONG`, signed or unsigned | `tinyint`, `smallint`, `mediumint`, `int` | `number` | The JSON integer. |
| `YEAR` | `year` | `number` | The JSON integer, for example `2026`. The value 0 stays 0. |
| `LONGLONG`, signed or unsigned | `bigint` | `number_text` | The text of the digits, with `-` for a negative value. |
| `FLOAT`, `DOUBLE` | `float`, `double` | `number` | The JSON number as `serde_json` writes it. A `float` is written as a `float`: `0.1` stays `0.1`. |
| `NEWDECIMAL` | `decimal` | `number_text` | The exact decimal text that the server sends, for example `12.500000000`. |
| `BIT` with a length of 1 to 53 | `bit` | `number` | The unsigned integer of the bits. |
| `BIT` with a length of 54 to 64 | `bit` | `number_text` | The text of the digits of the unsigned integer. |
| `DATE` | `date` | `time` | The Unix seconds of 00:00:00 UTC of that day, an integer. |
| `DATETIME`, `TIMESTAMP` | `datetime`, `timestamp` | `time` | Unix seconds with up to 6 decimals and no trailing zero. A `DATETIME` is read as UTC. The session has `time_zone = '+00:00'`, so the server gives a `TIMESTAMP` in UTC. |
| `TIME` | `time` | `text` | `[-]HH:MM:SS`, with 2 or more digits for the hours, and the decimals of the value without trailing zero. An hour can be above 23, for example `838:59:59`. |
| `VARCHAR`, `VAR_STRING`, `STRING`, `TINY_BLOB`, `BLOB`, `MEDIUM_BLOB`, `LONG_BLOB`, with a character set that is not 63 | `char`, `varchar`, `text` | `text` | The UTF-8 text. `char` keeps no trailing blank, as the server sends it. |
| `ENUM`, `SET`, or a string type with the flag `ENUM` or `SET` | `enum`, `set` | `text` | The label, or the labels separated by `,`. |
| `JSON` (MySQL) | `json` | `text` | The JSON text that the server sends. |
| `NULL` | `null` | `null` | `null`. |
| A string type with the character set 63, `GEOMETRY`, `VECTOR` and any other type | none | none | `422 query_error` before the query runs (rule below). |

A JSON column of MariaDB is a `LONGTEXT` with a check, so it has the type `text`. MySQL gives an integer literal the type `BIGINT`, and MariaDB gives it `INT`: `SELECT 1` gives the text `"1"` on MySQL and the number `1` on MariaDB. A `BOOL` column is a `TINYINT(1)`, so it has the kind `number`. A zero date (`0000-00-00`), or a date with a zero month or a zero day, gives `null`: it is not a real date. Grafana gives the text of such a value.

The rule for another type. A column of a type that the table refuses gives `422 query_error` with `mysql_code` set to `null`. The message names the column and the type. The author converts the column in the SQL, for example `HEX(col)`, `CAST(col AS CHAR)` or `ST_AsText(col)`. Examples of such types are `BINARY`, `VARBINARY`, `BLOB`, the results of `UNHEX` and `AES_ENCRYPT`, and the geometry types.

A value that does not decode, for example a text that is not UTF-8, gives `502 source_bad_response`. The member `stats` of the frame has `read_rows` and `read_bytes` set to `null`, because the server gives no summary. `result_bytes` holds the count of 8e.7.

Examples: the `DATETIME(3)` value `2026-11-09 08:00:00.125` gives `1794211200.125`. The `BIGINT UNSIGNED` value 18446744073709551615 gives the text `"18446744073709551615"`. The `DECIMAL(38,9)` value `12.5` gives the text `"12.500000000"`. The value of `COUNT(*)` is a `bigint`, so it gives a text.

### 7.68 The time column of a MySQL time series

Grafana changes the first column of a `time_series` result when the column is named `time` or `time_sec` and holds Unix seconds. The macros `$__time`, `$__timeEpoch`, `$__timeGroup` and `$__unixEpochGroup` (7.63) give such a column. The server does the same change for a query of a `mysql` source, with the rules of 7.16b and one change. Rule 2 accepts the names `time` and `time_sec`, in lower case.

The server applies the rule after it makes the frame and before it sends the answer (step 15a of 7.2). The preview applies it to the format of the draft panel. The options query (7.14) does not apply it.

### 7.69 Annotation queries of a MySQL source

An annotation can read a `mysql` source (7.37). The rules of 7.37 read the kinds of 7.16, so they apply to the frame of 7.67 with no change. The roles accept these types:

| Role | Types of 7.67 |
|---|---|
| `time`, `timeend` (kind `time`) | `date`, `datetime`, `timestamp` |
| `time`, `timeend` (kind `number` or `number_text`, epoch milliseconds) | `tinyint`, `smallint`, `mediumint`, `int`, `bigint`, `decimal` with no fraction |
| `title`, `text`, `tags` | `char`, `varchar`, `text`, `enum`, `set`, `json`, `time` |
| Refused: `bad_time`, `bad_end` or `bad_text` | A text for a time. A number for a text. A `decimal` with a fraction for a time. |

The macros `$__time` and `$__timeEpoch` give a column `time_sec` of Unix seconds. 7.37 does not read the name `time_sec`, so such a query gives `422 annotation_invalid` with the reason `no_time`. A number for the role `time` is epoch milliseconds, so `UNIX_TIMESTAMP(created_at) AS time` gives marks in January 1970. Give the time value itself, for example `created_at AS time`, or multiply the seconds by 1000.

### 7.80 The Redis query language: scope and status

The kind `redis` is a kind of data source for Redis, KeyDB and Valkey. One kind serves the three products, because they speak the same wire protocol, RESP (8f.1, 8f.15). It follows the steps of 8.14. This section and 7.81 to 7.89 give its query language. Section 8f gives its client, its limits, its probe and its account. Section 13 gives its keys (13.12r).

- The query is data, not code. It is one JSON object with a closed grammar. The name of each command comes from the closed list of 8f.5, never from the text of the query.
- The document format does not change (4.15). The member `sql` of a panel query or of a variable holds the lines of the JSON text. There is no new `format_version` and no new optional member.
- The engine selects this language from the kind of the source (7.19). The steps of 7.2 apply, with the changes of 7.87.
- The grammar is an allowlist. A member that 7.82 to 7.86 do not list is refused.
- A query reads. No query type and no member can write a key, run a script, change the configuration or select another database. The boundary is the account of 8f.14 and the closed list of commands of 8f.5.
- A query reads only the keys that match a pattern of the key `keys` of the source. Hune never reads the value of a key that matches a pattern of the key `redact` (7.83).
- This section is the design for the milestone MRD (18.10r). Its security choices are open questions (19.41r). Each open question has the default that this section states.

### 7.81 The query text and its JSON profile

The query text is the SQL lines of the panel, joined with one LF between two lines (7.2, step 8). It is one JSON text with one object. The parser is in `hune-core`, and it needs no Redis code. It reads the text with the profile of 7.39. This is the profile J of 7.28 with no typed object, no member name with a first `$`, and integers of Int64.

The limits of the parser are constants in `crates/hune-core/src/redis/limits.rs`. They are not keys of the configuration, so a text is valid on every instance. A breach gives `422 sql_invalid` at run time and `422 invalid_document` at save, with the code `too_deep` or `too_large` of 4.37.

| Constant | Value | Applies to |
|---|---|---|
| `MAX_QUERY_DEPTH` | 8 | The depth of objects and arrays. The top object has depth 1. |
| `MAX_QUERY_NODES` | 1,000 | The values of the tree. |
| `MAX_QUERY_STRING_BYTES` | 1,024 | One string value. |
| `MAX_QUERY_KEYS` | 64 | The items of `keys` of a query `get`, before and after the expansion. |
| `MAX_FIELDS` | 64 | The items of `fields` of a query `info` or `hash`. |
| `MAX_KEY_BYTES` | 1,024 | One key of a query, after the expansion. |

The stored text has at most `MAX_SQL_BYTES` (4.35). Each error of the parser or of the grammar has a pointer in the form of 4.37. It names the SQL line that holds the fault, as in 7.28. The message gives the JSON pointer inside the query text, for example `/get/keys/2`, and the column in the line.

### 7.82 The top object and the query types

The text is one object with exactly one member. The name of the member is the query type, and its value is an object.

| Query type | Reads | Commands of 8f.5 | Section |
|---|---|---|---|
| `info` | The fields of one section of the server information. | INFO | 7.84 |
| `dbsize` | The number of keys of the database 0. | DBSIZE | 7.84 |
| `slowlog` | The newest entries of the slow log, with no argument of a command. | SLOWLOG GET | 7.84 |
| `get` | The listed keys: their type, their time to live and the value of a string. | TYPE, PTTL, GETRANGE | 7.85 |
| `scan` | The keys of one pattern, in byte order, with the columns of `get`. | SCAN, then TYPE, PTTL, GETRANGE | 7.85 |
| `count` | The number of keys of one pattern. | SCAN | 7.85 |
| `hash` | Named fields of one hash, or its fields in byte order. | HMGET or HSCAN | 7.86 |
| `list` | The first or the last items of one list. | LRANGE | 7.86 |
| `set` | The members of one set, in byte order. | SSCAN | 7.86 |
| `zset` | The members of one sorted set with the lowest or the highest scores. | ZRANGE | 7.86 |

Another member name gives the code `not_permitted` of 4.37 at save and `422 sql_invalid` at run time. An unknown member of a query object gives the same refusal. A member that this section marks "necessary" and that is absent gives `bad_format`.

A Redis source gives no other data. Hune has no query of streams, of modules, of clients or of the configuration. A value is a value at the time of the query: Hune has no store of past values (8f.16).

Example. The memory of the server for a stat panel, and the keys of the bans of an upstream with their time to live:

```json
{ "info": { "section": "memory", "fields": [ { "field": "used_memory", "type": "number" } ] } }
```

```json
{ "scan": { "pattern": "rpc:ban:*", "limit": 100, "columns": ["key", "ttl_ms"] } }
```

### 7.83 Keys, patterns and redaction

A key pattern is a text of 1 to 512 bytes of printable ASCII, from `!` to `~`. It holds no `*`, `?`, `[`, `]` or `\`, except one `*` as its last byte. A pattern with no `*` names one key. A pattern that ends with `*` names each key that starts with the text before the `*`: its prefix.

- The key `keys` of the block (13.12r) lists the patterns that a query can read. The key `redact` lists the patterns whose values Hune never reads. Section 13.13 gives the checks of the two lists.
- A key matches a pattern when its bytes equal the pattern, or when it starts with the prefix of the pattern. Hune compares bytes, with no fold of case. The server reads a pattern of this grammar in `MATCH` with the same result, because the pattern holds no other special character.
- Each key of a query MUST match a pattern of `keys`. These keys are each item of `keys` of `get`, and the member `key` of `hash`, `list`, `set` and `zset`. The member `pattern` of `scan` and `count` MUST be an item of `keys` that ends with `*`, exactly.
- The checks run at save, with the configuration of that moment, and again at run time. A literal key outside the list gives `422 invalid_document` with the code `bad_reference` at save, and `422 sql_invalid` at run time. A key that a value of a variable makes gives `422 variable_value_refused` (7.87). Hune then sends no command for the query.

Redaction. A key that matches a pattern of `redact` is a redacted key. Hune never sends a command that reads the value or the content of a redacted key: no GETRANGE, HMGET, HSCAN, LRANGE, SSCAN or ZRANGE. Thus the value never enters the memory of Hune.

- A row of `get` or of `scan` for a redacted key has the value `null` and the column `redacted` set to `true`. The type and the time to live of the key show as for each key.
- A query `hash`, `list`, `set` or `zset` on a redacted key is refused, as a key outside the list is refused.
- The key `redact` has no default value: the file states it. The value `[]` states that no value is redacted, and the value `["*"]` redacts each value.
- Hune never redacts a key name. A row of `scan` shows the name of each key of its pattern. A pattern whose key names are secret, for example a session token in the name, does not go in `keys`.

The lists are a defence in depth. The key patterns of the account of 8f.14 are the boundary. The lists hold no placeholder: they are keys of the configuration.

Hune reads the database 0 only. It never sends SELECT, so the number of a database is not a part of a query or of a block.

### 7.84 The queries `info`, `dbsize` and `slowlog`

The query `info` reads one section of the server information. Hune sends `INFO <section>`.

| Member | Necessary | Rule |
|---|---|---|
| `section` | yes | One of `server`, `clients`, `memory`, `persistence`, `stats`, `replication`, `cpu`, `commandstats`, `errorstats` and `keyspace`. |
| `fields` | no | An array of 1 to `MAX_FIELDS` field objects, with no field twice. Absent: the frame has one row for each field of the section. |

A field object has exactly the members `field` and `type`. The member `field` is a name that matches `^[A-Za-z0-9_.|-]{1,128}$`. The member `type` is `number`, `text` or `time_s`.

Hune reads the reply with these rules:

1. The reply is one bulk string of lines that end with CR LF. Hune skips an empty line and a line that starts with `#`.
2. Each other line has the form `name:value`. Hune splits it at the first `:`. A line with no `:`, a name of more than 128 bytes, and a name that two lines share, give `502 source_bad_response`.
3. Some values hold sub-fields. These are the values of the sections `keyspace`, `commandstats` and `errorstats`, and the value of a name of the section `replication` that matches `^slave[0-9]+$`.
4. Such a value is a list of items `k=v` separated by `,`, where `k` matches `^[a-z_]+$` and `v` holds no `,`. Each item gives the field `<name>.<k>` with the value `v`. A value of another form gives `502 source_bad_response`.

Example. The line `db0:keys=12,expires=3,avg_ttl=0` of the section `keyspace` gives the fields `db0.keys`, `db0.expires` and `db0.avg_ttl`.

Hune counts each field while it reads the reply: the length of its name, the length of its value, and 64 bytes. A count above `max_result_bytes` gives `422 query_limit` with `limit` = `max_result_bytes`. Thus a reply of many sub-fields never holds more memory than a result.

The frame with no member `fields` has one row for each field, in the order of the reply:

| Column | Type | Value |
|---|---|---|
| `name` | `text` | The name of the field. |
| `value` | `number` | The value by the number rule of 7.88, or `null` when the value does not follow the rule. |
| `text` | `text` | The value as the server gives it. |

The frame with the member `fields` has one row, with one column for each field object, in the order of `fields`. The name of a column is its field. A field that the reply does not hold gives `null`. A value that does not fit its type gives `422 query_error` with `redis_code` set to `null`. The message names the field and the section, and it holds no value.

| Field type | Column type | The value of the field gives |
|---|---|---|
| `number` | `number` | The number of the number rule of 7.88. |
| `text` | `text` | The value as the server gives it. |
| `time_s` | `time` | An integer from 0 to 253402300799: Unix seconds. |

The query `dbsize` has no member: its value is the empty object. Hune sends `DBSIZE`. The frame has one row and one column `keys` of the type `number`: the number of keys of the database 0. The count covers each key of the database, also the keys outside the list `keys`.

The query `slowlog` reads the newest entries of the slow log of the server. Hune sends `SLOWLOG GET <count>`.

| Member | Necessary | Rule |
|---|---|---|
| `count` | yes | An integer from 1 to 128. The most entries of the result. |

The frame has one row for each entry, in the order of the reply: the newest entry first.

| Column | Type | Value |
|---|---|---|
| `id` | `number` | The id of the entry. |
| `time` | `time` | The Unix time of the entry, in seconds. |
| `duration_us` | `number` | The time of the command, in microseconds. |
| `command` | `text` | The first argument of the entry: the name of the command. |

An entry is an array of 4 items or more, with these types: an integer, an integer, an integer and an array of bulk strings. Another form gives `502 source_bad_response`. So do a name of a command that is not valid UTF-8 and an array of arguments with no item. A reply with more than `count` entries gives it too.

The other arguments of an entry never enter the frame, a log or an error. The address and the name of the client never enter them either. Another client can send a value or a token as an argument, and the slow log keeps it. Hune reads the whole entry from the server, and it drops these items at once.

### 7.85 The queries `get`, `scan` and `count`

The query `get` reads listed keys. It gives one row for each key, in the order of `keys`.

| Member | Necessary | Rule |
|---|---|---|
| `keys` | yes | An array of 1 to `MAX_QUERY_KEYS` keys, with no key twice. A key is a text of 1 to `MAX_KEY_BYTES` bytes. It can hold a placeholder (7.87). |
| `columns` | yes | An array of 1 to 5 names of the columns below, with no name twice, in the order of the frame. |
| `value` | when `columns` holds `value` | The decode of the value: `"text"` or `"base64"` (7.88). Refused when `columns` does not hold `value`. |

The columns of a row:

| Column | Type | Value |
|---|---|---|
| `key` | `text` | The key. |
| `type` | `text` | The reply of TYPE: `string`, `list`, `set`, `zset`, `hash`, `stream`, `none` for a key that does not exist, or the name of a type of a module. |
| `ttl_ms` | `number` | The reply of PTTL: the milliseconds before the expiry. `null` for a key with no expiry and for a key that does not exist. |
| `value` | `text` or `base64` | For a key of the type `string` that is not redacted: its bytes, decoded by the mode. `null` for each other key. |
| `redacted` | `bool` | `true` when the key matches a pattern of `redact` (7.83), else `false`. |

The commands for one key are these. Hune sends TYPE when the frame has the column `type` or `value`. It sends PTTL when the frame has `ttl_ms`. It sends `GETRANGE <key> 0 <max_value_bytes>` for a key of the type `string` that is not redacted, when the frame has `value`.

- A reply of GETRANGE with more than `max_value_bytes` bytes means a longer value. It gives `422 query_limit` with `limit` = `max_value_bytes`. Thus the server never sends more than `max_value_bytes` plus 1 bytes for one value.
- The commands of one key do not run as one atomic step. A key that changes between them gives the state of each command at its time. A key that the server removes after TYPE gives an empty text for `value`. A key that changes its type after TYPE gives `422 query_error` with `redis_code` `WRONGTYPE`.
- A reply of TYPE MUST be 1 to 64 bytes of `[A-Za-z0-9_-]`. A reply of PTTL MUST be `-2`, `-1` or a number of 0 or more. Another reply gives `502 source_bad_response`.

The query `scan` reads the keys of one pattern. Hune walks the key space of the database 0 with SCAN, and it keeps the first keys in byte order.

| Member | Necessary | Rule |
|---|---|---|
| `pattern` | yes | An item of the key `keys` that ends with `*`, exactly (7.83). |
| `type` | no | One of `string`, `list`, `set`, `zset`, `hash` and `stream`. Hune adds the option `TYPE` to each SCAN. Absent: each type. |
| `limit` | yes | An integer from 1 to 1,000,000,000. The most rows of the result. |
| `columns` | yes | As in `get`. |
| `value` | when `columns` holds `value` | As in `get`. |

The walk. Hune sends `SCAN <cursor> MATCH <pattern> COUNT <scan_count>`, with the option `TYPE` when the query has the member `type`. The first cursor is 0, and each later cursor is the cursor of the last reply. The walk ends when a reply gives the cursor 0.

- A walk that needs more than `max_scan_steps` calls stops with `422 query_limit`, with `limit` = `max_scan_steps` and `value` = the key. The result never holds a part of a walk.
- Each key of a reply MUST start with the prefix of the pattern. Another key gives `502 source_bad_response`. A key that is not valid UTF-8, or that has more than `MAX_KEY_BYTES` bytes, gives `422 query_error`. The message names the pattern only.
- A walk can give a key two or more times. The result holds each key one time.
- Hune keeps a set of `min(limit, R + 1)` keys at most, in byte order, with `R` the effective `max_result_rows` (8f.7). A key above the largest key of a full set is dropped at once.
- The set counts the length of each key that it holds, plus 64 bytes. A count above `max_result_bytes` gives `422 query_limit` with `limit` = `max_result_bytes`.
- At the end of the walk, the rows are the keys of the set in byte order. Hune then sends the commands of `get` for each key of a row, with the same columns and the same rules.

The query `count` gives the number of keys of one pattern. It walks as `scan` does, and the walk has the same caps.

| Member | Necessary | Rule |
|---|---|---|
| `pattern` | yes | As in `scan`. |
| `type` | no | As in `scan`. |

The frame has one row and one column `keys` of the type `number`. The value is the number of different keys of the walk. Hune keeps each key in a set to count it one time. The size of the set is the sum of the lengths of its keys, plus 64 bytes for each key. A size above `max_result_bytes` gives `422 query_limit` with `limit` = `max_result_bytes`.

A key that the server adds or removes during a walk can be in the result or not. A key that exists during the whole walk is in the result. This is the guarantee of SCAN.

### 7.86 The queries `hash`, `list`, `set` and `zset`

Each of these queries reads the content of one key. The member `key` is necessary. It is a key of 1 to `MAX_KEY_BYTES` bytes that matches a pattern of `keys` and no pattern of `redact` (7.83). It can hold a placeholder (7.87). A key of another type gives `422 query_error` with `redis_code` `WRONGTYPE`. A key that does not exist gives a frame with no row, or a row of `null` for `hash` with `fields`.

The query `hash` reads the fields of a hash.

| Member | Necessary | Rule |
|---|---|---|
| `key` | yes | The key. |
| `fields` | no | An array of 1 to `MAX_FIELDS` field objects, with no field twice. |
| `limit` | yes, without `fields` | An integer from 1 to 1,000,000,000. The most rows of the result. Refused with `fields`. |
| `value` | yes, without `fields` | The decode of each value: `"text"` or `"base64"`. Refused with `fields`. |

With `fields`, Hune sends `HMGET <key> <field> ...` with each field in the order of `fields`. The frame has one row, with one column for each field object, in the order of `fields`. The name of a column is its field.

A field object has exactly the members `field` and `type`. The member `field` is a text of 1 to 256 bytes with no control character. The member `type` is one of the field types below. A field that the hash does not hold gives `null`. A value that does not fit its type gives `422 query_error` with `redis_code` `null`. The message names the field and the key, and it holds no value.

| Field type | Column type | The value of the field gives |
|---|---|---|
| `text` | `text` | The bytes, valid UTF-8. Other bytes do not fit. |
| `base64` | `base64` | Any bytes. |
| `number` | `number` | A number of the number rule of 7.88. |
| `time_ms` | `time` | An integer from 0 to 253402300799999: epoch milliseconds. |
| `time_s` | `time` | An integer from 0 to 253402300799: Unix seconds. |

Without `fields`, Hune walks the hash with `HSCAN <key> <cursor> COUNT <scan_count>`, with the caps of the walk of 7.85. It keeps the first `min(limit, R + 1)` fields in byte order. A field that a walk gives two times gives one row, with the first value. The frame has the columns `field` (`text`) and `value` (the type of the mode), with one row for each field in byte order. A field name that is not valid UTF-8 gives `422 query_error`.

The query `list` reads the first or the last items of a list.

| Member | Necessary | Rule |
|---|---|---|
| `key` | yes | The key. |
| `first` | one of `first` and `last` | An integer `N` from 1 to 1,000,000,000. The first `N` items. |
| `last` | one of `first` and `last` | An integer `N` from 1 to 1,000,000,000. The last `N` items. |
| `value` | yes | The decode of each item: `"text"` or `"base64"`. |

Hune sends `LRANGE <key> 0 <n - 1>` for `first`, and `LRANGE <key> -<n> -1` for `last`, with `n = min(N, R + 1, B + 1)`. `B` is `max_result_bytes` divided by 64, the least bytes of a row (8f.7). The frame has one row for each item, from the head to the tail of the list. The column `index` (`number`) is the index from the head for `first`, from 0. For `last`, it is the negative index from the tail: the last item has the index -1. The column `value` holds the item.

The query `set` reads the members of a set. It has the members `key`, `limit` and `value`, with the rules of `hash` with no `fields`. Hune walks the set with `SSCAN <key> <cursor> COUNT <scan_count>`, with the caps of the walk of 7.85. The frame has one column `member` (the type of the mode), with one row for each member in byte order.

The query `zset` reads the members of a sorted set with the lowest or the highest scores.

| Member | Necessary | Rule |
|---|---|---|
| `key` | yes | The key. |
| `order` | yes | `"lowest_first"` or `"highest_first"`. |
| `limit` | yes | An integer from 1 to 1,000,000,000. The most rows of the result. |
| `value` | yes | The decode of each member: `"text"` or `"base64"`. |

Hune sends `ZRANGE <key> 0 <n - 1> WITHSCORES` for `lowest_first`, and the same command with the option `REV` for `highest_first`, with `n = min(limit, R + 1, B + 1)` and `B` of `list`. The frame has one row for each member, in the order of the reply:

| Column | Type | Value |
|---|---|---|
| `rank` | `number` | The place of the member in the result, from 1. |
| `member` | the type of the mode | The member. |
| `score` | `number` | The score, by the number rule of 7.88. Another text gives `502 source_bad_response`. |

Members with the same score come in the byte order of the members for `lowest_first`, and in the reverse order for `highest_first`. This is the order of the server.

Example. The 10 members with the highest scores, for a table with a lookup:

```json
{ "zset": { "key": "board:daily", "order": "highest_first", "limit": 10, "value": "text" } }
```

### 7.87 Variables and the property PR

The variables of the document (4.7 to 4.11) and the values of a request (7.7) keep their rules. The engine puts a value in the parsed tree as a typed value. It never writes a value in the text of the query. A value can become a key, or a part of a key, and nothing else. It can never become a member name, a query type, a section, a field or a pattern. It can never become a type, a number, a column name or a mode.

This language has no macro. A text `$__` followed by a name is an error, also inside a longer string. A query of a variable (7.14) or of an annotation (7.37) uses the same rules as a panel query.

A placeholder is a form of 7.6 in a string value. Its name MUST be a variable of the document, else the text stays. The key places are the only places that accept a placeholder:

| Place | Whole-leaf placeholder: formats | Embedded placeholder: formats |
|---|---|---|
| An item of `keys` of `get` | none or `text`: one value, a string | none or `text`: one value |
| The member `keys` of `get` | `json`: an array of strings | Not permitted |
| The member `key` of `hash`, `list`, `set` and `zset` | none or `text`: one value, a string | none or `text`: one value |

A list of values in a place that takes one value is an error. A value that breaks its rule gives `422 variable_value_refused` with the reason. A list with 0 values in the format `json` gives the empty array, and the query `get` then gives no row. The format `json` follows the table of 7.34.

A placeholder in another place is an error at save and at run time. These places are the name places: `section`, `fields` and its members, `pattern`, `type`, `columns`, `value`, `order`, and the numbers `count`, `limit`, `first` and `last`. A placeholder in a member name is an error, because a member name holds no `$` (7.81).

Free text follows the property PR. Author text has the trust of the query text, as in 7.7. It is an option of a `custom` variable, or an `all_value`.

For a source of the kind `redis`, the steps 8 to 12 of 7.2 are these steps:

1. The server joins the lines of the panel (the text of 7.81).
2. It parses the text with the profile of 7.81. A fault gives `422 sql_invalid`.
3. It checks the grammar of 7.82 to 7.86 on the tree T0 (the stored tree). Each placeholder is a value of an unknown type, and the check of its place is the check of a value. A fault gives `422 sql_invalid`.
4. It expands the placeholders of T0 into the tree T1. It never reads an inserted value again. A value that holds `$x` stays text.
5. It checks the property PR for each inserted free value.
6. It checks the grammar again on T1, with each key now known, and the lists `keys` and `redact` of 7.83. A fault at an inserted leaf is a fault of the value. It gives `422 variable_value_refused` with the reason "The value does not fit its place: <message>.". Another fault gives `422 sql_invalid`.
7. It builds the plan of 8f.6 from T1. The text of the inspect member (6.20) is the compact JSON text of T1.

The property PR: each free value stays inside one argument of one command.

- PR1. T1 and T0 have the same member names and the same structure of objects. The only change is a key that holds a value. The array of a format `json` replaces the member `keys` of `get`, and its length is free within `MAX_QUERY_KEYS`.
- PR2. A free value is never in a name place. The save refuses the place, and the run refuses it again.
- PR3. Each key of T1 has 1 to `MAX_KEY_BYTES` bytes and matches a pattern of `keys`. A key of `hash`, `list`, `set` or `zset` matches no pattern of `redact`. Else the engine refuses the value with the reason "The value gives a key that the source does not list.".
- PR4. The client sends each key as one bulk string of RESP, with its exact length in bytes (8f.5). A byte of a value thus never ends the argument and never starts a command. No escape applies, and no escape is necessary.

A failure of PR1 or PR2 gives `422 variable_value_refused` with the reason "The value changes the structure of the query.".

Example. The key `"rpc:ban:${upstream}"` with the value `a b*` gives the key `rpc:ban:a b*`, one argument of 12 bytes. GETRANGE reads the key with this exact name: a `*` in a key is a byte and not a pattern. The same key with the value `x` and a list `keys` that holds only `hb:*` gives `422 variable_value_refused`, and Hune sends no command.

The seeded random tests of 16.4 include a generator for this language. The property R13 states PR. The case RD03 (16.9r) runs the expanded queries on a real server.

### 7.88 Frame types for Redis

A query of a `redis` source gives a frame of 7.16. The columns of each query type are fixed: 7.84 to 7.86 give them. The member `type` of a column holds a type name of the table below. The member `stats` has `read_rows` and `read_bytes` set to `null`, and `result_bytes` holds the count of 8f.7.

| Type name | Kind | Frame value |
|---|---|---|
| `time` | `time` | Unix seconds, with 3 decimals at most and no trailing zero for a time in milliseconds. |
| `number` | `number` | A JSON number, or the text `"nan"`, `"inf"` or `"-inf"`. |
| `bool` | `bool` | `true` or `false`. |
| `text` | `text` | The text. |
| `base64` | `text` | The standard base64 text of the bytes (RFC 4648, section 4), with padding. |

Each kind also takes `null`.

The number rule. A value is a number when its text has 1 to 64 bytes and is one of these forms:

- A number of the grammar of RFC 8259, section 6. An integer of 1 to 15 digits gives the JSON integer with the same digits. Each other number gives the nearest double, as `serde_json` writes it. A number outside the range of a double does not follow the rule.
- The exact text `nan`, `inf` or `-inf`. It gives the text of the same name. The server writes these texts for a score or a ratio with no finite value.

An integer of more than 15 digits loses precision as a double, as in the page (9.12). The column `text` of `info` keeps the exact digits.

The decode of a value follows the member `value` of the query:

| Mode | Column type | Rule |
|---|---|---|
| `text` | `text` | The bytes MUST be valid UTF-8. Other bytes give `422 query_error` (rule below). |
| `base64` | `base64` | Any bytes. |

A key name, a field name of a hash and the name of a command of the slow log are always of the type `text`.

The rule of a decode fault. The server never repairs a value.

A fault gives `422 query_error` with `redis_code` set to `null`. The message names the query type and the key of the query, the pattern or the field of the query. It never names a key or a field that the server gave, and it holds no byte of the value. A character outside printable ASCII shows as `?`. Example: "A value of the key rpc:tokens is not valid UTF-8; use the mode base64.".

The time column of a time series. The column `time` of `slowlog` has the kind `time`, and so does a field of the type `time_s` or `time_ms`. Hune does not change a number to a time. The format `time_series` of a panel (4.15) needs a column of the kind `time`, as for the other kinds (9.22).

The value column. Each query type has one value column, which a reader of the frame can use as the value of a frame of one row. An alert does not read this column: 23.9 and 23.10 give the value of the frame of an alert query.

| Query type | Value column |
|---|---|
| `info` with `fields` | The first field. |
| `info` without `fields` | `value` |
| `dbsize`, `count` | `keys` |
| `hash` with `fields` | The first field. |
| `zset` | `score` |
| `slowlog`, `get`, `scan`, `hash` without `fields`, `list`, `set` | none: the frame has no scalar. |

### 7.89 Checks at save for Redis

The checks of 7.18 run for a source of the kind `redis` with the items of this table. They come after the validation of 4.36. Each fault is one item of `invalid_document`, with the pointer of the SQL line (7.81). Item 9 of 7.18 stays as it is. The other items of 7.18 do not apply.

| Item | Fault | Code of 4.37 |
|---|---|---|
| RQ1 | A fault of the profile of 7.81, or a limit of 7.81. | `bad_format`, `too_deep` or `too_large` |
| RQ2 | A top object with not exactly one member, or a necessary member that is absent (7.82 to 7.86). | `bad_format` |
| RQ3 | An unknown query type, or an unknown member of a query object or of a field object. | `not_permitted` |
| RQ4 | A value that breaks its row of 7.84 to 7.86: a type, a range, a name twice, a section, a field name, `first` and `last` together, `value` without the column `value`, `limit` or `value` with `fields`. | `bad_format` |
| RQ5 | A text `$__` followed by a name (7.87). | `bad_format` |
| RQ6 | A placeholder in a name place (7.87), or in a member name that does not start with `$`. A member name that starts with `$` is a fault of RQ1. | `not_permitted` |
| RQ7 | A format that 7.87 does not list for the place of the placeholder, or a list with no format in a whole-leaf placeholder. | `bad_format` |
| RQ8 | A literal key that matches no pattern of `keys`, a pattern that is not an item of `keys` with a final `*`, or a literal key of `hash`, `list`, `set` or `zset` that matches a pattern of `redact` (7.83). | `bad_reference` |

Warnings, in the member `warnings` of 6.13 and 6.15:

1. A `${name}` or a `${name:format}` whose name is not a variable of the document.
2. A `[[name]]` whose name is a variable of the document.
3. A placeholder of 7.6 in a display text, as in warning 6 of 7.18.

A warning never stops a save. The checks use the kind of the source of the panel. An unknown source id gives only item 9 of 7.18. A key with a placeholder gets the check RQ8 at run time only, when its value is known.
### 7.90 The lookup join: scope and reason

The member `lookup` of a query (4.25b) joins the results of two queries in the server. A is the query that holds the member, and B is its lookup. S(A) and S(B) are their sources, and they can be one source. A key is a value of the column `key` in the frame of A. A match value is a value of the column `match` in the frame of B.

The server runs the chain in one request of 6.20 or 6.22. It runs A, takes the keys from the frame of A, runs B with these keys and joins the two frames. The answer is one frame (7.95). The keys never come from the request, and the page never joins a lookup.

The design refuses three other forms (D160):

- The page sends the keys. Then each holder of `dashboard.read` could send any key. A panel of the e-mail addresses of the top 10 users would give the address of any user. A viewer never gets more rights than the dashboard gives.
- The page runs B as a second query and joins the two frames. A then runs two times, and the two results can differ. The key rule would exist in Rust and in JavaScript. The page keys a `number_text` on its double, so two `UInt64` ids above 2^53 would collide. The address of user X would then show on the row of user Y.
- A hidden query that another query names. This changes what `hide` means, adds a new kind of reference, and needs exceptions for the types that draw one frame.

| Section | Rules |
|---|---|
| 7.91, 7.92 | The placeholder `$__keys` in the text of B |
| 7.93 | The steps of a request |
| 7.94 | The key rule |
| 7.95 | The join and the frame |
| 7.96 | The caps, the memory and the time |
| 7.97 | The errors, the logs and Inspect |
| 7.98 | The checks at save |
| 7.99 | The access, the preview, the kinds of source and the limits of the feature |

### 7.91 The placeholder `$__keys` for ClickHouse and PostgreSQL

The text of B names the keys with the placeholder `$__keys`. No variable can have this name, because a variable name never starts with `__` (4.3). The engine gives the keys to the text of B as the values of one list of free text (7.7). The keys come from the result of A, and each account that can write the data of S(A) can choose them.

- The request has no member for the keys. A request member `__keys` names no variable of the document, so it gives `400 bad_request` (7.7).
- The escapes of 7.8 and 7.21 apply to each key, with the property P (7.11) and the rules of 7.24. No escape rule is new.
- The placeholder is valid only in the text of a lookup (7.98, item 9).
- B never runs with zero keys (7.93), so the expansion never gives an empty list.
- B can also use the other variables and macros, with the values and the range of the request.

In the dialects `clickhouse` and `postgres`, the placeholder is valid in code only:

| Form or place | Text |
|---|---|
| `$__keys`, `${__keys}` in code | Each key as a string literal with the string escapes of the dialect, joined by `,`. This is the row "Code, list, none" of 7.8. |
| `${__keys:csv}` in code | Each key as it is, joined by `,`. Each key MUST match the number grammar of 7.7. Else the answer is `422 variable_value_refused` with `variable` = `__keys`. |
| `${__keys:<format>}` with another format | Document error (7.98, item 5). |
| A string, a quoted name, a heredoc, a dollar quote, a prefixed string, the argument of a macro | Document error (7.98, item 6). |
| A comment | The placeholder stays text. |

- `${__keys:csv}` is the one macro form with a format. 7.10 refuses a format after each other macro (`sql/expand.rs`).
- The keys have no query parameter form. 7.6a refuses a name that starts with `__`, so `{__keys:Array(String)}` is a document error.
- A string literal compares with a number column. The measure on ClickHouse 26.8.34.13: `user_id IN ('1','18446744073709551615')` matches the rows of a `UInt64` column. A key that is not a number gives the code `TYPE_MISMATCH`, thus `422 query_error`. PostgreSQL reads a literal with no type as the type of the column.

Example. The stored text of a ClickHouse B is:

```sql
SELECT user_id, email FROM shop.users WHERE user_id IN ($__keys)
```

The frame of A gives the keys `17`, `42` and `18446744073709551615`. The final text is:

```sql
SELECT user_id, email FROM shop.users WHERE user_id IN ('17','42','18446744073709551615')
```

With `IN (${__keys:csv})`, the final text has `IN (17,42,18446744073709551615)`.

A hostile key. A `text` column of A gives the key `x') OR 1=1 --`. With `$__keys`, a ClickHouse B gets `IN ('x\') OR 1=1 --')`, and a PostgreSQL B gets `IN ('x'') OR 1=1 --')`. Each text is one string literal, so P holds and the statement does not change. With `${__keys:csv}`, the key does not match the number grammar. The answer is then `422 variable_value_refused`, and nothing goes to S(B).

A key that P refuses. The stored text `WHERE score > 0-${__keys:csv}` with the one key `-5` gives `0--5`. The lexer reads `--5` as a comment, so P fails (7.11). The answer is `422 variable_value_refused` with `part` = `lookup`, and nothing goes to S(B).

### 7.92 `$__keys` for MongoDB and the property PM

In the text of a `mongodb` B, the placeholder is a whole-leaf placeholder of 7.34, with one of three formats:

| Form | Typed value | Rule of each key |
|---|---|---|
| `"${__keys:json}"` | An array of strings. | A key that starts with `$` gives `422 variable_value_refused` (PM2 of 7.35). |
| `"${__keys:json_number}"` | An array of integers: an Int32 when the key fits in it, else an Int64 (J4 of 7.28). | The key MUST match `^-?(0\|[1-9][0-9]*)$` and fit in an Int64. Else `422 variable_value_refused`. A key never becomes a Double. |
| `"${__keys:json_oid}"` | An array of ObjectIds. | The key MUST match `^[0-9a-f]{24}$`: 24 hexadecimal digits in lower case. Else `422 variable_value_refused` with the reason "A key is not an ObjectId of 24 lower-case hexadecimal digits.". The format `oid` of a variable also takes upper case, but the frame of B gives each ObjectId in lower case (7.94). |

- The placeholder with no format, `"$__keys"`, `"${__keys}"`, a placeholder in a longer string and another format are document errors. The save gives L7 of 7.36, and the run gives `422 sql_invalid`.
- `${__keys:json}`, `${__keys:json_number}` and `${__keys:json_oid}` are the one macro form with a format in this grammar. L5 of 7.36 refuses a format after each other macro (`mongo/grammar.rs`).
- The placeholder is valid at a value place only. A key or a name place of 7.34 gives L6. The usual place is the operand of `$in` in a filter (Q) or in an expression (E).
- PM1 to PM4 of 7.35 hold. The array replaces one leaf, and its length is the count of the keys.
- The format follows the type of the field of B. Use `json_number` for an Int32, an Int64 or a Double field, `json` for a String and `json_oid` for an ObjectId. The line "matched k of n keys" of 9.22b shows a wrong choice, because a string never equals a number in MongoDB.

Example. The lookup of 4.25b has this text on the source `accounts`:

```json
{"collection":"users","find":{"filter":{"user_id":{"$in":"${__keys:json_number}"}},"projection":{"_id":0,"user_id":1,"email":1}}}
```

The frame of A gives the keys `17`, `42` and `1001`. The tree T1 of 7.35 is:

```json
{"collection":"users","find":{"filter":{"user_id":{"$in":[17,42,1001]}},"projection":{"_id":0,"user_id":1,"email":1}}}
```

The three values are Int32 values. A key such as `9007199254740993` from a `UInt64` column becomes an Int64 with the same digits. The frame of B holds `user_id` and `email` for each key that the collection holds (7.16c).

A hostile key. A `text` key `$where` with the format `json` gives `422 variable_value_refused` (PM2). The same key with `json_number` breaks the grammar of an integer and gives the same code. Nothing goes to S(B).

The operator prepares two things for this example. The block of the source `accounts` lists `users` in `collections` (7.33), else the save gives L8 `bad_reference`. The user of the source has the right `find` on the collection (8b.13).

### 7.93 The steps of a request with a lookup

After the steps 1 to 7 of 6.28, the server does these steps for `POST /api/dashboards/{uid}/panels/{id}/query` when the query has a lookup:

1. The access. The server does the steps 1 to 3 of 7.2. It asks one question `dashboard.read` on N(uid), as for each panel query, and keeps the ceilings `max_rows` and `max_duration`.
2. The checks before a source query. The server does the steps 4 to 13 of 7.2 for A. It also does the checks of B that need no key. S(B) MUST be declared, else `404 not_found`, and its kind MUST be one of 7.99, else `422 sql_invalid`. The lexer or the parser reads the stored text of B, and the rules of 7.98 apply to it. The check of the variable values (7.7) runs one time for the two texts.
3. The query A. A passes the admission of 8.8 on S(A) and runs (7.2, steps 14 to 15a). A releases its permits and its reservation when its frame is complete, as each query does.
4. The hold. The hold is 2 × the counted bytes of the frame of A (`Frame::approx_bytes`). The server reserves it at step 7, with the memory of B, in one reservation of the budget `server.max_result_memory_bytes` (7.96).
5. The keys. The server does the checks 1 and 2 of 7.95 on the columns of A. Then it takes the keys from the frame of A (7.94, 7.96). With zero keys, B does not run, and the server does the steps of zero keys below.
6. The text of B. The engine expands the text of B with the keys (7.91, 7.92) and checks the property P, PG or PM. Then it checks the statement and the size of the final text (7.12, 7.13, 7.25, 7.35).
7. The query B. B passes the admission of 8.8 on S(B) and runs with the limits of 7.96. Step 3 of the admission reserves the hold, `2 × max_result_bytes` of S(B) and the room of the text of 7.96 in one reservation. A sum above the whole budget gives `503 source_busy` at once, with `source` = S(B) and `part` = `lookup`. B releases its permits when its frame is complete, and the request keeps the reservation.
8. The join. The server reads the frame of B into an index and checks the columns and the match values (7.94, 7.95). It checks the size of the output (7.96). Then it builds the frame of 7.95, drops the frame of B and the keys, and builds the text of the answer. The output fits in the reservation of step 7, so this step has no wait. The server releases the reservation before it writes the answer, so a client that reads slowly holds no byte of the budget.

Zero keys (step 5). The server checks the size of the output (7.96). Then it reserves the hold, the size of the output and the room of the text in one reservation, with no wait (7.96). A budget with no room for it gives `503 source_busy` at once, with `source` = S(A) and `part` = `lookup`. Else the server builds the answer of 7.95. It releases the reservation before it writes the answer.

The rules of the steps:

- A failure at a step gives the error of that step, and the next steps do not occur. Nothing reaches S(B) before step 7.
- No permit waits for another permit. The request holds no permit of A while B waits for its admission. Thus A and B on one source with `max_concurrent = 1` and `max_concurrent_per_subject = 1` complete.
- The request never holds budget bytes while it waits for a permit or for more budget bytes. Its waits are the waits of a plain query, in the order of 8.8.
- The only waits are the two admissions, and `queue_wait` bounds each of them. The reservation of zero keys (step 5) never waits.
- `max_rows` applies to A alone and to B alone.
- The request future holds the future of the source query that runs, so 8.9 applies to A and to B. A client that closes the connection during A stops the request, and B is never sent. A close during B cancels B as the kind of S(B) says (8.9, 8a.7, 8b.7): a ClickHouse B leaves `system.processes` within 2 s.
- A request for a hidden query gives `400 bad_request` (6.20), and neither A nor B runs.
- The preview of 6.22 does the same steps, with no etag check (7.17).
- Each part writes its own log line `query.run` (7.97).

### 7.94 The key rule

The rule is in Rust only, in `hune-core`. The page never compares two keys. A key and a match value each get a canonical key text. Two values join when their texts are equal, byte for byte.

| Kind of the cell | Canonical key text |
|---|---|
| `text` | The text as it is: no trim, no case fold and no Unicode normalisation. It has 1 to 1,024 bytes and no control character (U+0000 to U+001F, U+007F). Else `bad_key`. |
| `number_text` | An integer only: the text as it is when it matches `^-?(0\|[1-9][0-9]*)$`. Another text, for example the decimal `12.50`, gives `bad_key`. |
| `number` | The value MUST be an integer with an absolute value below 2^53: 9007199254740991 at most. The integer 2^53 + 1 rounds to the Double 2^53, so a Double of 2^53 can be the value of two ids. The text is its decimal digits, with `-` for a negative value and no sign for 0. It has no `+`, no zero before the first digit, no fraction and no exponent. A fraction, `nan`, `inf`, `-inf` and a larger value give `bad_key`. The rule reads the value, not its text: a stored Double `123.0` gives `123`. |
| A value of a column of the type `Float32` or `BFloat16` (ClickHouse) or `float4` (PostgreSQL), after the wrappers of 7.16 | `bad_key`. Above 2^24, the shortest text of a 32-bit float is not its value, so two values can give one text. A `Float64`, `float8` or Double column keeps the rule of `number`. |
| A `number` value whose text has `.`, `e` or `E` | A key only in a column of the type `Float64` (ClickHouse), `float8` (PostgreSQL) or `double` (MongoDB, Kafka), after the wrappers of 7.16. Such a column keeps the rule of `number`. Each other type gives `bad_key`. The list is closed: a PostgreSQL domain keeps its own name, so a domain over `real` gives `bad_key`. |
| `time`, `bool` | `bad_key`. |
| `null`, and a null cell of each kind | Not a key. In A, the row stays, its cells of `fields` are null, and no key goes to B. In B, it gives `unknown_match`. |

- Thus the `number_text` `"123"`, the `number` `123`, the `number` `123.0` and the `text` `"123"` have one key text. The texts `0123` and `123` differ.
- A canonical text has 1,024 bytes at most, the cap of a free value of 7.7. A longer text gives `bad_key`.
- Two rows of A can have one key. The distinct keys go to B in the order of their first row in A. Thus the same frame of A gives the same final text of B and the same hash. Each row of A gets the values of B for its key.
- Two rows of B with one match value give `duplicate_match`. The server never keeps the first row in silence.
- A row of B whose match value is null, or is not a key of A, gives `unknown_match`. The answer is then an error and not a silent miss.
- An ObjectId key in upper case never goes to B with the format `json_oid`. The expansion refuses it with `422 variable_value_refused` (7.92). The frame of B gives each ObjectId in lower case (7.16c), so such a key could never match its row.
- A key with no row of B gets null cells in the columns of `fields`. This is what a left join does.
- A message of Hune never holds a key or the value of a cell (7.97). The message of a source is different. The message of a `422 query_error` of B is the first line of the message of S(B) (8.5, 8a.8, 8b.8). This line can quote a key. An example is the ClickHouse code `TYPE_MISMATCH` for a key that is not a number (7.91).

| Cell | Kind | Canonical key text |
|---|---|---|
| `"123"` | `text` | `123` |
| `"123"` of a `UInt64`, `int8` or Int64 column | `number_text` | `123` |
| `123` of an `Int32` column | `number` | `123` |
| `123.0` of a Double | `number` | `123` |
| `9007199254740991` of a Double (2^53 - 1) | `number` | `9007199254740991` |
| `9007199254740992` of a Double (2^53) | `number` | `bad_key`: not below 2^53 |
| `9007199254740994` of a Double | `number` | `bad_key`: above 2^53 |
| `123456790.0` of a `Float32`, `BFloat16` or `float4` column | `number` | `bad_key`: a 32-bit float |
| `123456790.0` of a column of the PostgreSQL domain `score` over `real` | `number` | `bad_key`: not a type of a 64-bit float |
| `123` of a column of a PostgreSQL domain over `int4` | `number` | `123` |
| `"18446744073709551615"` of a `UInt64` column | `number_text` | `18446744073709551615` |
| `"0123"` | `text` | `0123`, which does not join `123` |
| `" a1"` | `text` | ` a1`, with its blank |
| `"A1"` and `"a1"` | `text` | Two different keys |
| `"12.50"` of a `Decimal` column | `number_text` | `bad_key` |
| `1.5`, `"nan"`, `"inf"` | `number` | `bad_key` |
| `1794211200` | `time` | `bad_key` |
| `true` | `bool` | `bad_key` |
| `null` | each kind | Not a key |
| `"507f1f77bcf86cd799439011"` of an ObjectId | `text` | The same 24 digits |

### 7.95 The join and the frame

The checks of the columns give `422 lookup_invalid` with the reason of 7.97:

1. `key` MUST name exactly one column of A. No column, or two columns, give `no_key_column`.
2. A name of `fields` MUST NOT be the name of a column of A. Else `duplicate_column`.
3. `match` MUST name exactly one column of B. Else `no_match_column`. A `mongodb` B with no document gives no column, so this check does not apply then.
4. For a `clickhouse` or `postgres` B, each name of `fields` MUST name exactly one column of B. Else `no_column`. For a `mongodb` B, a name that B does not give makes a column of the type `null` and the kind `null`. A sparse field is valid in MongoDB (7.16c).

The checks 1 and 2 come at step 5 of 7.93, before B runs. The checks 3 and 4 come at step 8, before the match values.

The frame of the answer:

- The rows are the rows of A, in the order of A. The columns of A keep their order, their names, their types and their kinds.
- The columns of `fields` come directly after the key column, in the order of `fields`. Each one takes the name, the `type` and the `kind` of the column of B with that name. Its value in a row is the value of B for the key of the row, or `null`.
- The key column stays. To show a field in place of the key, add the transform `organize` with `hide` (4.25a). It hides the column on the screen only (12.18).
- `query_id`, `interval_ms`, `rows` and `stats` are the members of A.
- When B ran, the member `lookup` comes after `stats`. It is an object with the members `query_id`, `keys`, `rows` and `stats`. `query_id` is the query id of B. `keys` is the count of the distinct keys that went to B. `rows` is the count of the rows of B, which is the count of the keys that matched.
- `stats` of the member `lookup` has the shape of 7.16. `elapsed_ms` is the time of B, and `read_rows`, `read_bytes` and `result_bytes` are always `null`. The counts of B include the columns that `fields` does not name, so they could tell the size of a hidden value. The line `query.run` of B keeps them for the operator (14.7).
- The order of A decides the order of the frame. Write a full order in A, for example `ORDER BY orders DESC, user_id`, for a stable top 10.

Zero keys. When A has no row, or no key that is not null, B does not run. The answer is the frame of A with the columns of `fields` after the key column. These columns have the type `null`, the kind `null` and null cells, and the frame has no member `lookup`. A frame of A with no column, from a `mongodb` A with no document, stays as it is (7.16c).

The size of the answer of zero keys has the cap of 7.96. Thus 16 fields of null cells on many rows of A never give a large answer.

The format. B has no format, and its frame stays as the source gives it. For a `postgres` A with the format `time_series`, 7.16b applies to the frame of A before the join (7.2, step 15a). The page then makes the long-to-wide of 9.22, and a `text` field of B becomes a label.

The page join does not change: `join_by_field` has no `left` mode (9.21a).

Example. The lookup of 4.25b, with three rows of A and the keys `17`, `42` and `1001`. The collection `users` has no document for `42`:

```json
{
  "etag": "1b4f0e9870cf6b5e3a5b8c2d6e7f8a9b0c1d2e3f4a5b6c7d8e9f0a1b2c3d4e5f",
  "query_id": "019a6b3c-6f1e-7d2a-9b4c-1e2f3a4b5c6d",
  "interval_ms": 20000,
  "columns": [
    { "name": "user_id", "type": "UInt64", "kind": "number_text" },
    { "name": "email", "type": "string", "kind": "text" },
    { "name": "orders", "type": "UInt64", "kind": "number_text" }
  ],
  "values": [
    ["17", "42", "1001"],
    ["ann@example.org", null, "bob@example.org"],
    ["310", "290", "288"]
  ],
  "rows": 3,
  "stats": { "elapsed_ms": 81, "read_rows": 120000, "read_bytes": 9000000, "result_bytes": 512 },
  "lookup": {
    "query_id": "019a6b3c-7a10-7c3e-8d4f-2a3b4c5d6e7f",
    "keys": 3,
    "rows": 2,
    "stats": { "elapsed_ms": 12, "read_rows": null, "read_bytes": null, "result_bytes": null }
  }
}
```

### 7.96 The caps, the memory and the time

| Cap | Value | Error |
|---|---|---|
| Distinct keys | The key `server.lookup_max_keys` (13.8): 1 to 10,000, default 1,000. The server stops at the first distinct key above the cap. | `422 query_limit` with `limit` = `lookup_max_keys` and `value` = the cap. B never runs. |
| Bytes of one key text | 1,024, the cap of a free value of 7.7 | `422 lookup_invalid` with the reason `bad_key` |
| Rows of B | The effective `max_result_rows` of B: the lowest of the source key, the ceiling `max_rows` and the count of the distinct keys | The code of 8.5, 8a.8 or 8b.8: `422 query_limit`, or `403 ceiling_exceeded` when the ceiling is the effective value |
| Final text of B | `max_query_size` of S(B) (7.13, 7.35, step 7) | `422 sql_too_large` |
| Size of the output | The sum over the cells of the output of the bytes of the JSON text of the value plus 8. The sum MUST be at most the lower `max_result_bytes` of S(A) and S(B). The cap also applies to the answer of zero keys (7.95): a null cell counts 4 + 8. | `422 query_limit` with `limit` = `max_result_bytes` and `value` = that lower value |
| Count of queries | A lookup counts as one query of the 8 of a panel and of the 400 of a document (4.25b, rule 4) | `out_of_range` or `too_large` at save |
| Repeat | Refused (4.25b, rule 6) | `not_permitted` at save |

Each error of this table at run time has `part` = `lookup` (7.97).

- The count of the keys is one more bound of 8.1 for `rows_from_ceiling`. The ceiling `max_rows` is the cause of a stop when it is at or below the source key and the count of the keys.
- The server does the size check before it builds a cell. The check stops a frame of 1,000 rows of A with one row of B of 32 MiB. The JSON text of a `text` cell has its quote marks and its escapes.
- The cost before each cap is linear. The extraction of the keys reads each row of A one time, and the keys are 10,000 at most of 1,024 bytes at most. The expansion is linear in the bytes of the keys. The index of B and the size check read each row of A and each cell of B one time.
- The server builds the frame only after the size check. It never cuts a frame.

The memory:

- The hold of step 4 of 7.93 is 2 × `Frame::approx_bytes` of the frame of A. The admission of B reserves the hold and `2 × max_result_bytes` of S(B) in one reservation of `server.max_result_memory_bytes`, after the permits of B (8.8).
- The request never holds budget bytes while it waits for a permit or for more budget bytes. Thus a query that holds a permit and waits for memory never waits for a lookup that waits for that permit.
- The admission of B waits at most `queue_wait` of S(B). Past it, the answer is `503 source_busy` with `source` = S(B) and `part` = `lookup`. A reservation above the whole budget gives this answer at once.
- A budget of 2 × `max_result_bytes`, the minimum of C7, thus refuses each lookup that has a key. For a lookup, set the budget to at least 3 × `max_result_bytes` of S(B).
- With zero keys, B does not run. The server reserves the hold, the size of the output and the room of the text in one reservation, after the size check. This reservation has no wait. A budget with no room for it gives `503 source_busy` at once, with `source` = S(A) and `part` = `lookup`. Thus a request waits for budget bytes only in the admission of 8.8, and the cap of 256 queries that wait applies to each wait.
- The request keeps the reservation of B after B, until it builds the text of the answer. The output is at most the lower `max_result_bytes`, so the frame of B and the output fit in `2 × max_result_bytes` of S(B). The build waits for nothing.
- The join drops the frame of B and the keys before the server builds the text of the answer. The frame of B can hold columns that `fields` does not name, so it can be near `max_result_bytes` of S(B). Thus the frame of B and the text are never in memory together.
- The server writes the text of the answer in one buffer, so the buffer never grows. Its room is the size of the output plus the room of the text. The room of the text is the sum of these parts:
  - for each column, the JSON text of its name and of its type text, plus 48 bytes;
  - the JSON text of the etag, of the two query ids, of `ref` and of the texts of Inspect;
  - 1,024 bytes for the fixed parts.
- The reservation counts the room of the text. The admission of B counts 64 bytes for the type text of each field, because B did not run yet. When the type texts of B need more, the server reserves the rest with no wait. A full budget then gives `503 source_busy` at once, with `source` = S(B) and `part` = `lookup`.
- Each `503 source_busy` of the budget in this section counts in `hune_source_refused_total` with the reason `memory`, as a refusal of the admission does (8.8, 14.8).
- A gap exists: between the end of A and the admission of B, the budget does not count the frame of A. `queue_wait` of S(B) bounds the gap. Each frame has the same gap while the server writes it, and the gap holds no source call.

The time:

- `T` is the time from the start of the admission of A to the start of the admission of B. With the ceiling `max_duration`, the remainder `R` is `max_duration - T`, rounded down to whole seconds.
- The effective `max_execution_time` of B is the lower of its source key and `R`. `time_from_ceiling` of B is true when `R` is the effective value, so a timeout of B then gives `403 ceiling_exceeded` with `limit` = `R`.
- `R` of 0 or less gives `403 ceiling_exceeded` with `ceiling` = `max_duration` and `part` = `lookup`. Nothing goes to S(B). Each kind of source refuses a time of 0 in this way (8.5).
- Without the ceiling, B keeps the `max_execution_time` of its source key.

### 7.97 Errors, logs and Inspect

The error `lookup_invalid` (6.8) has the status 422 and is not retryable. Its members are `reason` and `row`. The reason is one of seven texts, a closed list. The message is one fixed English sentence for each reason, with no key and no cell value, as for `annotation_invalid` (7.37, rule 11).

| Reason | Cause | `row` | Message |
|---|---|---|---|
| `no_key_column` | `key` names no column of A, or two. | `null` | "The key of the lookup is not exactly one column of the query." |
| `duplicate_column` | A name of `fields` is the name of a column of A. | `null` | "A field of the lookup has the name of a column of the query." |
| `no_match_column` | `match` names no column of B, or two. | `null` | "The match of the lookup is not exactly one column of the lookup result." |
| `no_column` | A name of `fields` names no column of a `clickhouse` or `postgres` B, or two. | `null` | "A field of the lookup is not exactly one column of the lookup result." |
| `bad_key` | A key of A or a match value of B breaks 7.94. | The row of A for a key, or the row of B for a match value | "A key of the query is not a text, an integer text or an integer below 2^53." For a match value, the sentence starts with "A match value of the lookup". |
| `duplicate_match` | Two rows of B have one match value. | The second row of B | "Two rows of the lookup have the same match value." |
| `unknown_match` | A row of B has a null match value, or a match value that is not a key of A. | The row of B | "A row of the lookup has a match value that is not a key of the query." |

The member `row` counts from 1.

The messages of this table and of the caps of 7.96 are texts of Hune, with no key and no cell value. The message of an error of the source of B, for example `query_error`, is the first line of the message of S(B). It can quote a key (7.94).

The member `part`:

- Each error of a request for a query with a lookup has the member `part`, except the errors of the next item. Its value is `query` for A, and `lookup` for B, the keys, the hold and the join.
- These errors have no `part`: `400`, `401`, `403 forbidden`, `403 cross_site_request`, `404`, `409`, `413`, `415`, `422 invalid_time_range`, `422 stored_document_invalid`, `503 pdp_unavailable` and `503 storage_unavailable`. A `422 variable_value_refused` of the check of 7.7 has no `part` either, because the check covers both texts.
- A `422 variable_value_refused` of an expansion has the `part` of its text. This covers P, PG, PM and the number rule of 7.8.
- An error of a query with no lookup never has the member `part`.
- The page puts "Lookup: " before the message of an error with `part` = `lookup` (9.22b).

The logs:

- Each part writes its own line `query.run`, with its own `query_id` (14.7). The line of B has the field `lookup` = `true`, and the line of A has `lookup` = `false`.
- The `log_comment` of B keeps the `kind` of the request: `panel` or `preview`. It adds the member `"lookup": true` after `ref`, or after `panel` when `ref` is absent (8.10).
- The attribution comment of a `postgres` B and the `comment` of a `mongodb` B get the same member at the same place (8a.11, 8b.11). In 8a.11, `query_id` comes after it.
- No key goes to a log line, a span or a metric. The `sql_sha256` of B is a fingerprint of the keys, as T103 says for the values of the ad hoc filters. Keep the log of Hune with the rules of `system.query_log` (12.15).

Inspect (6.20, `server.query_inspect`):

- The member `sql` of the answer stays the text of A. Hune asks `source.query` on S(A), and `dashboard.write` or `dashboard.view_query` on N(uid), for it, as 6.20 says.
- The member `lookup` gets the member `sql`, the final text of B, only when the subject also has `source.query` on S(B). Hune asks the questions in one Access Evaluations request. A `false` answer for S(B) removes only this text.
- In the mode `open`, with `server.query_inspect` = `true`, both texts are in the answer.
- The members of the answer come in this order: the members of the frame, `lookup`, `ref`, then `sql`. In the object `lookup`, `sql` is the last member.

### 7.98 Checks at save

The checks of the kind of S(B) run on the text of each lookup: 7.18 for `clickhouse`, 7.26 for `postgres` and 7.36 for `mongodb`. The pointer of a fault names the line of the text, for example `/sections/0/panels/2/data/query/lookup/sql/3`. A hidden query counts. The items of the table below come in addition, at save, at restore, at import and at `validate_only`.

In the table, `.../` is the pointer of the query: `/sections/<i>/panels/<j>/data/query/` or `/sections/<i>/panels/<j>/data/extra_queries/<k>/`.

| Item | Fault | Code of 4.37 | Pointer |
|---|---|---|---|
| 1 | `lookup.source` names a source that the configuration does not declare. No other check runs on the text of B. | `bad_reference` | `.../lookup/source` |
| 2 | S(B) has a kind other than `clickhouse`, `postgres` and `mongodb`, for example `kafka`. No other check runs on the text of B. | `not_permitted` | `.../lookup/source` |
| 3 | S(A) has a kind that 7.99 does not list for A: a kind that a later version adds to 8.2. | `not_permitted` | `.../lookup` |
| 4 | The text of B has no `$__keys` at a place where it expands: in code for SQL, as a whole leaf for MongoDB. The message is "A lookup query must use $__keys.". | `bad_format` | `.../lookup/sql/0` |
| 5 | SQL: a `$__keys` with a format other than none and `csv`. | `bad_format` | The line |
| 6 | SQL: a `$__keys` in a string, a quoted name, a heredoc, a dollar quote, a prefixed string or the argument of a macro. | `not_permitted` | The line |
| 7 | MongoDB: a `$__keys` with no format, with another format, or in a longer string (L7). | `bad_format` | The line |
| 8 | MongoDB: a `$__keys` in a key or in a name place (L6). | `not_permitted` | The line |
| 9 | A `$__keys` in the text of a query, a variable or an annotation, outside the text of a lookup. A SQL comment keeps it as text. | `not_permitted` | The line |
| 10 | `$__adhocFilters` in the text of a query that has a lookup, or in the text of a lookup. | `not_permitted` | The line |
| 11 | A lookup above the cap of 8 queries of its panel (4.25b, rule 4). | `out_of_range` | `.../lookup` |
| 12 | A document with more than 400 queries and lookups (4.25b, rule 4). | `too_large` | `/sections` |
| 13 | A lookup in a panel with `repeat`, or in a section with `repeat` (4.25b, rule 6). | `not_permitted` | `.../lookup` |

- The items 11 to 13 are rules of the format (4.34). The validation of 4.36 gives them, also at load.
- For the name `__keys`, the items 5 to 9 apply in place of item 3 of 7.18, item 3 of 7.26 and L5 of 7.36.
- The reason of item 10: with `!=` filters a viewer could remove the top ids one by one. The viewer could then see each next id of the order and read its field (7.10a, rule 4).
- A load does not run the items 1 to 10, as 7.18 says. At run time, a fault of item 1 gives `404 not_found`. A fault of the items 2 to 10 gives `422 sql_invalid` with the `part` of its text.
- The checks of one text stay linear in its length.

### 7.99 Access, the preview, the kinds of source and the limits of the feature

The access (D168):

- No action is new. A run asks one question `dashboard.read` for each request, as before. The PDP sees no key and no part.
- A create, a save and a restore ask `source.query` on S(B) too. The sources that a document names include `lookup.source` (11.21), because a save of a text is the power to run it.
- Inspect asks `source.query` on S(A) and on S(B) (7.97).
- The check after the validation (`access.prepass_mismatch`, 11.21) stays the net at run time.

Three guards close the risk of a source that a check does not see:

1. `Document::sql_texts()` gives the text of each lookup, with the variant `SqlOwner::Lookup`. Each match on this enum names each variant, with no `_` arm. `gate::document_sources`, the checks of 7.18 and the scan of the names use this function.
2. The pre-pass (`prepass.rs`, `SourceOf`) reads `lookup.source` in `data.query` and in each item of `extra_queries`.
3. A corpus test walks the JSON of each valid fixture with no typed model. It collects the `source` of each object that has a member `sql`, at any depth, and the `source` of each `adhoc` variable. The set MUST equal the list of the pre-pass and the list of `document_sources` (16.3, LJ21).

The preview (6.22):

- A draft panel whose `data.query` has a `lookup` is valid, because a lookup is not an extra query. The use stays `source.query` on S(id), the source of A.
- `source.query` on S(B) is one more other permission. Hune removes it when it equals the use (11.21).
- The ceilings of both parts are the lower value of each ceiling over the two answers (`Allowed::ceilings_for` of `procurauth-pep`). A permit answer with no ceilings for S(B) gives `500 internal_error`, and no part runs.
- The preview runs A and B with the steps of 7.93.

The kinds of source (D169):

- A can have the kind `clickhouse`, `postgres`, `mongodb` or `kafka`. B can have the kind `clickhouse`, `postgres` or `mongodb`. A Kafka query reads a range of offsets and has no place for `$__keys`, so a Kafka source is never B.
- Hune refuses each other kind on both sides (7.98, items 2 and 3): `prometheus`, `mysql`, `redis` and a kind that a later version adds to 8.2. The refusal stays until the section of that kind gives its rule of `$__keys`.
- The code matches the kind of a source with no `_` arm. Thus a new kind does not compile until its section decides.

What a lookup does not do:

- The page never runs a lookup and never joins one. `join_by_field` has no `left` mode, and the join of the page stays as 9.21a says.
- A variable and an annotation have no lookup. A chain has one step, and a key has one column.
- A key of the kind `time` or `bool`, a decimal and a number of 2^53 or more are refused (7.94). The format `json_uuid` does not exist, and `$__keys` has no place in a string.
- No member places the columns of `fields` elsewhere or removes the key column. The transform `organize` does it on the screen.
- An alert query has no lookup: the member `lookup` gives `not_permitted` (23.4).
- The importer of Grafana never makes a lookup (15.6). Grafana has no query that takes its keys from another query. A panel with the source `-- Mixed --` and `joinByField` stays several queries and the transform `join_by_field`.

## 8. Data sources

### 8.1 The DataSource trait

The crate `hune-source` holds the trait `DataSource`, the enum `AnySource` and the ClickHouse client. The names below
are normative. The code can change a signature when the behaviour stays the same.

```rust
/// One data source of the configuration. Seven kinds: ClickHouse (8), PostgreSQL (8a), MongoDB (8b), Kafka (8c), Prometheus (8d), MySQL (8e) and Redis (8f).
pub trait DataSource: Send + Sync {
    /// The id of the block, for example "prod" for `clickhouse "prod" { ... }`.
    fn id(&self) -> &SourceId;
    /// The kind of the source: SourceKind::ClickHouse, SourceKind::Postgres, SourceKind::MongoDb, SourceKind::Kafka, SourceKind::Prometheus, SourceKind::MySql or SourceKind::Redis.
    fn kind(&self) -> SourceKind;
    /// The state of 8.11.
    fn state(&self) -> SourceState;
    /// Runs one prepared query within the limits, and gives one frame (7.16).
    fn query(&self, query: PreparedQuery, limits: EffectiveLimits, ctx: QueryCtx)
        -> impl Future<Output = Result<Frame, SourceError>> + Send;
    /// Runs the probe of 8.11.
    fn probe(&self) -> impl Future<Output = Probe> + Send;
}

/// Enum dispatch: no `dyn`. A new kind adds a variant (8.14).
pub enum AnySource { ClickHouse(ClickHouseSource), Postgres(PostgresSource), Mongo(MongoSource), Kafka(KafkaSource), Prometheus(PromSource), MySql(MySqlSource), Redis(RedisSource) }

/// The final text from the query engine (7.11). A new kind adds a variant. `params` holds the
/// values of the query parameters of 7.6a: the names in byte order and the escaped texts.
pub enum PreparedQuery { ClickHouseSql { sql: String, params: QueryParams }, PostgresSql { sql: String }, MongoQuery { command: MongoCommand }, KafkaQuery { plan: KafkaPlan }, PromQuery { plan: PromPlan }, MySqlSql { sql: String }, RedisQuery { plan: RedisPlan } }

pub struct EffectiveLimits {
    pub max_execution_time: Duration, // whole seconds
    pub max_result_rows: u64,
    pub max_result_bytes: u64,
    pub max_query_size: u64,
    pub rows_from_ceiling: bool,      // true when the ceiling max_rows is the effective max_result_rows (11.24)
    pub time_from_ceiling: bool,      // true when the ceiling max_duration is the effective max_execution_time
}

pub struct QueryCtx {
    pub kind: QueryKind,                  // Panel, Options, Preview, Alert, AlertDryRun (8.10, 24.4)
    pub query_id: Uuid,                   // UUID version 7 (8.10)
    pub log_comment: LogComment,          // 8.10
    pub subject: SubjectId,               // the admission key of 8.8
    pub traceparent: Option<TraceParent>, // when telemetry is on (14)
}
```

- The types `Frame` and `Kind` are in `hune-core` (7.16). The ClickHouse lexer, the escape rules and the macros are
  in `hune-core` as the dialect of ClickHouse (7). The dialect of PostgreSQL is in `hune-core` too (7.19 to 7.26).
- `SourceError` has one variant for each Hune code of 8.5, 8a.8, 8b.8, 8c.9, 8d.8 and 8f.9.
- A ceiling is the effective value when it is at or below each other bound of its limit. These bounds are the source
  key and the cap of 10,000 rows of an options query (7.14). Example: an options query with the ceiling `max_rows = 50000` and the cap of
  10,000 has `rows_from_ceiling = false`, so a large result gives `422 query_limit`.
- The trait has no method that writes data.

### 8.2 Declaration of the sources

Each ClickHouse source is a labelled block `clickhouse "<id>" { ... }` of the configuration (13). A source of another kind
is a block of its kind: `postgres "<id>"` (8a.2), `mongodb "<id>"` (8b.2), `kafka "<id>"` (8c.2), `prometheus "<id>"` (8d.2), `mysql "<id>"` (8e.2) and `redis "<id>"` (8f.2). The file has 1 to 64 source blocks in all. An id is unique across all kinds of
source, now and later. The id is the value of the member `source` in a
document (4.3, 4.15) and the ProcurAuth node `source:<id>` (11).

This section uses these keys of the block: `url`, `auth`, `user` (or `user_env`, `user_file`), `password_env` or
`password_file`, `client_cert_file`, `client_key_env` or `client_key_file`, `database` and `label`.
It also uses `ca_file`, `server_name`, `connect_timeout`, `max_execution_time`, `max_result_rows`, `max_result_bytes`,
`max_query_size`, `max_concurrent`, `queue_wait` and `max_concurrent_per_subject`.

Section 13 gives their types, ranges and contradictions.

The key `auth` chooses the login method of the account. It has no default:

- `auth = "password"`: Hune sends the user and the password in the headers of each request (8.3).
- `auth = "client_certificate"`: Hune sends the certificate of `client_cert_file` in the TLS handshake (8.6). Each
  request has the user and no password (8.3).
- `auth = "user_only"`: Each request has the user and no other credential (8.3). The account has no password.
  ClickHouse limits the login with the networks of the user (8.12). The URL can have the scheme `http`.

### 8.3 ClickHouse client: the request

Hune has its own small client on the ClickHouse HTTP interface. It uses the client of `hyper` 1.x and `rustls`. It
does not use `reqwest`, because `reqwest` reads proxy variables of the environment. It uses HTTP/1.1 and never uses a
proxy.

One query is one HTTP request: `POST` to the `url` of the block, with the path `/`. The settings are query parameters,
and the SQL is the body. The SQL never goes in the URL, so a query of 71 KB has no URL limit.

The values of the query parameters of 7.6a go in the URL, as `param_<name>` after `log_comment`, in the byte order of the names. Only the names of the final text get a pair. All the pairs take 4,096 bytes at most (7.6a).

Thus the request URI now holds values of variables. ClickHouse can write the URI to its own log at the level `debug`. A proxy in front of it can log the URI too (12.15). The table `system.query_log` holds the final SQL, with the values of the text form of 7.6, as before. ClickHouse 26.8 writes the values of the query parameters there too, in place of the forms (C41). Example:

```text
POST /?database=analytics&default_format=JSONCompactEachRowWithNamesAndTypes&query_id=019a6b3c-6f1e-7d2a-9b4c-1e2f3a4b5c6d&max_execution_time=60&timeout_overflow_mode=throw&max_result_rows=100000&max_result_bytes=33554432&result_overflow_mode=throw&max_query_size=1048576&wait_end_of_query=1&cancel_http_readonly_queries_on_client_close=1&output_format_json_quote_64bit_integers=1&output_format_json_quote_decimals=1&output_format_json_quote_denormals=1&output_format_json_validate_utf8=1&date_time_output_format=unix_timestamp&log_comment=%7B%22app%22%3A%22hune%22%2C%22kind%22%3A%22panel%22%2C%22uid%22%3A%22nodes%22%2C%22panel%22%3A4%2C%22request_id%22%3A%22r-5f2c%22%2C%22subject%22%3A%22-%22%7D HTTP/1.1
Host: clickhouse:8443
X-ClickHouse-User: hune
X-ClickHouse-Key: <the password>
Content-Type: text/plain; charset=utf-8
Content-Length: 412
User-Agent: hune/0.11.0

SELECT toStartOfInterval(toDateTime(event_time), INTERVAL 20 second) AS t, ...
```

Each parameter value is percent-encoded: each byte outside `A-Z`, `a-z`, `0-9`, `-`, `.`, `_` and `~` becomes `%XX`.

| Header | Value |
|---|---|
| `Host` | The host and the port of `url`. |
| `X-ClickHouse-User` | The value of `user`, `user_env` or `user_file` (13). Hune sends it with each value of `auth`. |
| `X-ClickHouse-Key` | Only with `auth = "password"`: the password from `password_env` or `password_file`. It never goes in a URL, a log line or a span. |
| `X-ClickHouse-SSL-Certificate-Auth` | Only with `auth = "client_certificate"`: the value `on`. |
| `Content-Type` | `text/plain; charset=utf-8`. |
| `Content-Length` | The size of the SQL in bytes. |
| `User-Agent` | `hune/<version>`. |
| `traceparent` | Only when `telemetry.enabled = true` and the request has a span (14). |

Hune sends no `Authorization`, no `Accept-Encoding` and no cookie.

With `auth = "client_certificate"`, the header `X-ClickHouse-SSL-Certificate-Auth: on` tells ClickHouse to check the
client certificate of the TLS session. ClickHouse then reads no password. It accepts the request when the certificate
holds a name of the user (8.12). These rules of ClickHouse 26.8 apply, and the test C16 of 16.9 proves them:

- A request with this header and `X-ClickHouse-Key` fails with the code 516. Thus Hune never sends a key in this mode.
- ClickHouse uses the user `default` for a request with no `X-ClickHouse-User`. Thus Hune always sends the user.
- A request with the certificate and no header `X-ClickHouse-SSL-Certificate-Auth` is a login with a password. It
  fails with the code 516 for a user that has only a certificate.

With `auth = "user_only"`, a request has `X-ClickHouse-User` and no `X-ClickHouse-Key`. It has no
`X-ClickHouse-SSL-Certificate-Auth` header. ClickHouse uses the user `default` for a request with no
`X-ClickHouse-User`. Thus Hune always sends the user.

The headers of a request with `auth = "client_certificate"`:

```text
Host: clickhouse:8443
X-ClickHouse-User: hune
X-ClickHouse-SSL-Certificate-Auth: on
Content-Type: text/plain; charset=utf-8
Content-Length: 412
User-Agent: hune/0.11.0
```

| Parameter | Value | Reason |
|---|---|---|
| `database` | The key `database`. | The default database of the SQL. |
| `default_format` | `JSONCompactEachRowWithNamesAndTypes` | The format of 8.4. The statement check refuses `FORMAT` (7.12). |
| `query_id` | 8.10 | Attribution. |
| `max_execution_time` | The effective value (7.2), in whole seconds. | The time limit. |
| `timeout_overflow_mode` | `throw` | A query that ClickHouse stops is never shown as complete. |
| `max_result_rows` | The effective value (7.2, 7.14). | The row limit of the result. |
| `max_result_bytes` | The key `max_result_bytes`. | The byte limit of the result. |
| `result_overflow_mode` | `throw` | A cut result is never shown as complete. |
| `max_query_size` | The key `max_query_size`. | Equal to the SQL limit of 7.13. |
| `wait_end_of_query` | `1` | ClickHouse keeps the answer until the end, so an error gets a real HTTP status. |
| `cancel_http_readonly_queries_on_client_close` | `1` | The cancellation of 8.9. |
| `output_format_json_quote_64bit_integers` | `1` | Exact 64-bit and larger integers. |
| `output_format_json_quote_decimals` | `1` | Exact decimals. |
| `output_format_json_quote_denormals` | `1` | NaN and the infinities as text. |
| `output_format_json_validate_utf8` | `1` | The answer is always valid UTF-8. |
| `date_time_output_format` | `unix_timestamp` | Time as Unix seconds (7.16). |
| `log_comment` | 8.10 | Attribution in `system.query_log`. |
| `param_<name>` | The escaped text of the value of the query parameter `name` (7.6a). One pair for each name of the final text, in the byte order of the names. | The value of a query parameter, which never goes in the SQL text. |

Hune sends no `readonly`, no `session_id`, no `max_rows_to_read` and no `max_memory_usage`. The settings profile of the
account holds them (8.12). The constraints of this profile bound each value. An author can change a setting with a
`SETTINGS` clause only within these constraints.

### 8.4 ClickHouse client: the answer

An answer with the status `200` and no header `X-ClickHouse-Exception-Code` is a success. Its body has the format
`JSONCompactEachRowWithNamesAndTypes`:

```text
["t","node","weight"]
["DateTime","LowCardinality(String)","Decimal(38, 9)"]
["1794211200","a1","12.500000000"]
["1794211220",null,"3.000000000"]
```

- Line 1 is a JSON array of `N` texts: the column names. `N` is 1 or more.
- Line 2 is a JSON array of `N` texts: the column types.
- Each next line is a JSON array of `N` values: one row.
- Each line ends with LF. An empty line ends the rows. Hune ignores the lines after it: they hold totals or extremes.

The parser reads the body as it arrives, one line at a time. It checks each value with the table of 7.16 and adds it
to its column. It also does these checks while it reads:

| Check | Result |
|---|---|
| The body has more bytes than `max_result_bytes`. | Hune closes the connection: `422 query_limit` with `limit` `max_result_bytes`. |
| The rows are more than the effective `max_result_rows`. | Hune closes the connection: 8.5 gives the code. |
| Fewer than two lines, `N = 0`, a row with another number of values, a line that is not a JSON array, a value that does not fit its kind. | `502 source_bad_response`. |
| The header `X-ClickHouse-Query-Id` differs from the `query_id` that Hune sent. | `502 source_bad_response`. |

The header `X-ClickHouse-Summary` is a JSON object of texts. Hune reads `read_rows`, `read_bytes` and `result_bytes`
from it for the member `stats` of 7.16.

An answer with a status other than `200`, or with the header `X-ClickHouse-Exception-Code`, is an error. The code is the
integer of this header. The message is the first line of the body, cut to 1,000 bytes. A status other than `200`
without this header, for example from a proxy in front of ClickHouse, gives `503 source_unavailable`. The exceptions are the statuses 414 and 431 (8.5).

One query keeps at most `max_result_bytes` of answer and its frame in memory. Thus the results in flight of one source
take at most `max_concurrent × 2 × max_result_bytes`. Two bounds apply to the memory of all results: the sum of this
value over the sources, and the key `server.max_result_memory_bytes` (13, 12.16). The admission of 8.8 applies the key.

### 8.5 Error mapping

Hune maps an error by the ClickHouse code, never by the message.

| ClickHouse code or event | Hune code | Members |
|---|---|---|
| 159 `TIMEOUT_EXCEEDED`, 160 `TOO_SLOW`, the client deadline (8.9) | `504 query_timeout` | `source`, `query_id` |
| The same, when `time_from_ceiling` is true | `403 ceiling_exceeded` | `ceiling` = `max_duration`, `limit` = the effective seconds |
| 396 `TOO_MANY_ROWS_OR_BYTES` | `422 query_limit` | `limit` = `max_result` (rows or bytes of the result), `value` = `null` |
| The row check of 8.4 | `422 query_limit` | `limit` = `max_result_rows`, `value` = the effective rows |
| 396 or the row check, when `rows_from_ceiling` is true | `403 ceiling_exceeded` | `ceiling` = `max_rows`, `limit` = the effective rows |
| 158 `TOO_MANY_ROWS` | `422 query_limit` | `limit` = `max_rows_to_read`, `value` = `null` |
| 307 `TOO_MANY_BYTES` | `422 query_limit` | `limit` = `max_bytes_to_read`, `value` = `null` |
| The byte check of 8.4 | `422 query_limit` | `limit` = `max_result_bytes`, `value` = the key |
| 241 `MEMORY_LIMIT_EXCEEDED` | `422 query_memory_limit` | none |
| 497 `ACCESS_DENIED` | `502 source_access_denied` | `source`, `query_id` |
| 192 `UNKNOWN_USER`, 193 `WRONG_PASSWORD`, 194 `REQUIRED_PASSWORD`, 516 `AUTHENTICATION_FAILED` | `502 source_misconfigured` | `source` |
| A failed certificate check (8.6) | `502 source_misconfigured` | `source` |
| The server refuses the client certificate, or needs one: the TLS alert `bad_certificate`, `unsupported_certificate`, `certificate_revoked`, `certificate_expired`, `certificate_unknown`, `unknown_ca`, `access_denied` or `certificate_required`, in the handshake or on the read of the answer (8.6) | `502 source_misconfigured` | `source` |
| 202, 203, 209, 210, 279; a refused, reset or timed-out connection; a TLS fault other than the certificate checks | `503 source_unavailable` | `source` |
| 394 `QUERY_WAS_CANCELLED`, 735 `QUERY_WAS_CANCELLED_BY_CLIENT` | no answer: the client left (8.9) | none |
| An answer that breaks 8.4 | `502 source_bad_response` | `source`, `query_id` |
| 456 `UNKNOWN_QUERY_PARAMETER`, 457 `BAD_QUERY_PARAMETER` (7.6a) | `422 query_error` | `source`, `clickhouse_code`, `query_id` |
| The HTTP status 414 or 431 with no header `X-ClickHouse-Exception-Code`: a proxy in front of ClickHouse refuses a long request line or long headers | `422 query_error` | `source`, `clickhouse_code` = `null`, `query_id` |
| Any other code, for example 62 `SYNTAX_ERROR`, 60 `UNKNOWN_TABLE`, 164 `READONLY`, 452 `SETTING_CONSTRAINT_VIOLATION` | `422 query_error` | `source`, `clickhouse_code`, `query_id` |

- The member `limit` of `query_limit` has one of six values, a closed list: `max_result`, `max_result_rows`,
  `max_result_bytes`, `max_rows_to_read`, `max_bytes_to_read` and `lookup_max_keys`. Only a lookup gives the last
  value (7.96).
- The members of `ceiling_exceeded` are `action`, `ceiling` and `limit` (6.8, 11.24).
- When the ceiling equals the key of the source, the ceiling is the cause (11.24).
- When the ceiling lowered `max_result_rows`, a code 396 counts as the ceiling, also when the cause was the byte limit.
  The message then names both limits: the rows and `max_result_bytes` (11.24).
- A ceiling of 0 gives `403 ceiling_exceeded` before Hune sends the query, because ClickHouse reads 0 as "no limit"
  (11.24).
- `source_misconfigured` and `source_unavailable` change the state of the source (8.11).
- The status 414 or 431 changes no state. An earlier version gave `503 source_unavailable`, so a viewer with long values could mark a source down. The values of 7.6a stay below the caps, so these statuses come only from a proxy with a smaller limit.

### 8.6 TLS

- A `url` with the scheme `https` uses TLS 1.2 or TLS 1.3, by `rustls` with the provider `ring`.
- The trust roots are only the certificates of `ca_file` (PEM). Hune reads no system store and no
  `SSL_CERT_FILE` (13.2, rule 5).
- Hune checks the certificate against `server_name`. The key is optional: when it is absent, the name is the host of `url`. It is necessary when the host is an IP address (C49). Hune sends the
  same name in SNI.
- Hune finds the name only in the extension subjectAltName of the server certificate, as RFC 9525 says. It never
  reads the common name (CN). A certificate that has the name in the CN only fails the check: the source gets
  `502 source_misconfigured`, and the message holds `certificate is not valid for any names`. Make a new server
  certificate with the name in subjectAltName. A DNS name and an IP address are both valid there.
- No key turns the certificate check off or the name check off: the `tlsSkipVerify` of Grafana has no equivalent (12).
- With `auth = "client_certificate"`, Hune sends a client certificate in the handshake. With `auth = "password"` or
  `auth = "user_only"`, Hune sends no client certificate. A source of another kind never sends one.
- A `url` with the scheme `http` uses no TLS. Section 13 gives the contradictions and the warning for a host that is
  not a loopback address. The value `client_certificate` needs an `https` URL (C24).

The client certificate:

- The file of `client_cert_file` holds the certificate of Hune first. The certificates of its chain can follow, in the
  order of the chain. Hune sends them all in the handshake.
- The secret `client_key` holds the private key of the first certificate, in one PEM block `PRIVATE KEY` (PKCS #8).
  The key is an ECDSA key on P-256 or P-384, an Ed25519 key or an RSA key of 2048 to 4096 bits.
- Hune checks both at start (13.13, C25). It does not check the dates of the certificate: ClickHouse checks them at
  each handshake.
- With TLS 1.3, the server checks the client certificate after the end of the handshake of the client. Thus its
  refusal can come on the first read of the answer. Hune maps it there as in the handshake (8.5).
- A refused client certificate gives `502 source_misconfigured`, and the source gets the state `misconfigured` (8.11).
  The message gives the TLS alert or the ClickHouse code. It never holds the key.

A Grafana data source can skip the certificate check. Hune cannot: it uses the HTTP interface with the CA file of the
server certificate (19.6).

### 8.7 Connection pool

- Each source has one pool of HTTP/1.1 connections with keep-alive.
- The pool keeps at most `max_concurrent` idle connections. It closes an idle connection after 5 s. The ClickHouse
  setting `keep_alive_timeout` MUST be above 5 s, so that Hune closes a connection before ClickHouse does.
- A new connection does the TCP connect and the TLS handshake within `connect_timeout`. Past it, the query gives
  `503 source_unavailable`.
- TCP keepalive is on, with an idle time of 30 s.
- Hune sends a request again one time only, when a reused idle connection fails before Hune wrote the request. It
  never sends a query again after it wrote it.
- A connection whose request Hune dropped (8.9) closes. It never goes back to the pool.

### 8.8 Admission control and queues

Each panel query, options query, preview and query of an alert run or dry run passes the admission before Hune sends it:

1. In mode `authzen`, the query takes a permit of the semaphore of its source and its subject. This semaphore has
   `max_concurrent_per_subject` permits. In mode `open` this step does not exist, and section 13 forbids the key.
2. The query takes a permit of the semaphore of its source. This semaphore has `max_concurrent` permits.
3. The query reserves `2 × max_result_bytes` of its source in the memory budget `server.max_result_memory_bytes`
   (13, 12.16).
4. The three waits share one deadline: `queue_wait` after the arrival at the admission. The waits are in arrival order.
   Past the deadline, the query gives `503 source_busy` with `Retry-After: 1`.
5. At most 256 queries wait for one source. One more query gives `503 source_busy` at once.
6. The query keeps its permits and its reservation until the frame is complete, or until it fails or the client
   leaves.

The probe of 8.11 takes no permit. Hune removes the semaphore of a subject when it has no permit in use and no waiter.
Section 14 gives the metrics of the admission. The page also sends 6 query requests at most at the same time (9.8).

A query of an alert run has no subject, so step 1 does not exist for it. The identity of the run is the service (24.3).

A copy of a repeated panel (4.13a, 9.8c) is a panel query. It takes its permits, its reservation and its place in the queue like any other query. A repeat adds no rule here. The page bounds the number of copies, so it bounds the number of queries that one trigger starts (9.8c).

A query of a panel that has several queries is a panel query. It takes its permits, its reservation and its place in the queue like any other query. A request runs one query, so a request holds one place.

The page starts one request for each visible query. It sends 6 requests at most at the same time (9.8d). Thus the number of queries of one page that run at one time does not change, and the memory budget is the same. One trigger starts 519 requests at most with the default limits (9.8d).

Each request has its own wait of `queue_wait`. A query that waits longer gives `503 source_busy`, and only that query shows the error.

An annotation query (6.21a) is a query like a panel query. It takes its permits, its reservation and its place in the queue. The page bounds the number of annotation queries. It sends one for each annotation at each trigger, and `MAX_ANNOTATIONS` (8) at most, whatever the number of panels (9.19d). The page puts them after the panel queries in its queue, so no panel waits for an annotation.

A request for a query with a lookup (4.25b) passes two admissions, one after the other (7.93). The query passes the admission of its source and releases its permits and its reservation when its frame is complete. Then the lookup passes the admission of its source. At step 3, the lookup reserves `2 × max_result_bytes` of its source and the hold of 7.96 in one reservation. The request never holds a permit or budget bytes while it waits for another permit or for more budget bytes. It keeps the reservation of the lookup until it builds the text of the answer.

When the query gives zero keys, the lookup does not run. The answer then takes its reservation with no wait (7.96).

### 8.9 Cancellation and deadlines

- The browser aborts a query when the time range, a variable or the page changes (9.8). The proxy then closes its
  connection to Hune.
- Hune MUST find the close of the client connection while it waits for ClickHouse. It MUST then drop the ClickHouse
  request at once. The ClickHouse connection closes, and ClickHouse stops the query, because of
  `cancel_http_readonly_queries_on_client_close = 1`.
- The query MUST leave `system.processes` within 2 s after the client closes its connection. The test of 16 proves it,
  also on a kept HTTP/1.1 connection.
- After it sends the request, Hune waits for the end of the answer at most the effective `max_execution_time` plus
  5 s. Past this deadline, it closes the connection and answers as 8.5 says.
- The deadline of a query of an alert run or dry run is the lower of this deadline and the run deadline of `alerting.max_evaluation_time` (24.3). This holds for the deadline of each kind: 8a.7, 8b.7, 8c.8, 8d.7, 8e.8 and 8f.8.
- Hune never sends `KILL QUERY`: the account has no such grant (8.12).
- At a stop, the queries in flight continue for the time of 14.13. Then Hune closes their connections, and their
  requests get `503 server_stopping`.
- The log line of a query that the client left has the outcome `cancelled` and the status 499 (14).

### 8.10 Attribution

- `query_id` is a new UUID version 7 for each query, in lower-case canonical text. Hune sends it as the parameter
  `query_id`. The frame (7.16), the error members and the log line `query.run` (14) give it. It joins the log of
  Hune, the answer and `system.query_log`.
- `log_comment` is compact JSON of 1,024 bytes at most, with its members in this order:

```json
{"app":"hune","kind":"panel","uid":"nodes","panel":4,"request_id":"r-5f2c","subject":"user:alice"}
```

| Member | Value |
|---|---|
| `app` | `hune`. |
| `kind` | `panel`, `options`, `annotation`, `preview`, `probe`, `alert` or `alert_dry_run` (24.4). |
| `uid` | The uid of the dashboard, or of the alert for `alert` and `alert_dry_run`. Absent for `probe`, for the preview of a new dashboard and for the dry run or the run query of a new alert. A run query has the kind `alert_dry_run`. |
| `folder` | Only for the preview of a new dashboard and for the dry run or the run query of a new alert: the `folder` of the body (6.22, 30.12, 30.12a). It comes in place of `uid`. |
| `panel` | The panel id, for `panel` and for a preview of a panel. |
| `ref` | The ref of the query, for `panel`, when the request has a `ref` (6.20), and for `alert` and `alert_dry_run`. Else the member is absent. It comes after `panel`, or after `uid` or `folder` for an alert (24.4). |
| `lookup` | `true`, only for the query of a lookup (7.97), with the kind `panel` or `preview`. Else the member is absent. It comes after `ref`, or after `panel` when `ref` is absent. |
| `variable` | The variable name, for `options` and for a preview of a variable. It comes in place of `panel`. |
| `annotation` | The index of the annotation, for `annotation`. It comes in place of `panel`. |
| `request_id` | The request id of 6.3. Absent for `probe` and `alert`. |
| `subject` | The subject (11), or `-` in mode `open`. Hune cuts it to 256 bytes. Absent for `probe` and `alert`. |

The log line `query.run` (14.7) has the field `kind` with the value `panel`, `options`, `annotation`, `preview`, `alert` or `alert_dry_run`, as in
`log_comment`. A probe writes no `query.run` line. The log line has the field `ref`, which is `null` when the request has no `ref` (14.6). It never holds the SQL.

Example of a search in ClickHouse:

```sql
SELECT query_id, JSONExtractString(log_comment, 'uid') AS uid, query_duration_ms, read_rows
FROM system.query_log
WHERE event_date = today() AND JSONExtractString(log_comment, 'app') = 'hune' AND type = 'QueryFinish'
```

The log of Hune never holds the SQL text, only its SHA-256 (14). The SQL text is in `system.query_log`.

### 8.11 Probe and state of a source

At start, and then every 30 s, Hune runs a probe on each source. The start does not wait for it, and the readiness
does not depend on it (14). The probe sends `SELECT version(), getSetting('readonly')` with all the parameters of 8.3.
Each limit has the value of its key, and the deadline is `connect_timeout` plus 5 s. The `kind` of `log_comment` is
`probe`. Then the probe sends `SHOW GRANTS` in a second request; the own user needs no privilege for it.

Each line of the answer of `SHOW GRANTS` MUST be a `GRANT` to the user itself. It MUST hold only the privileges
`SELECT` or `dictGet`, with or without a column list. A line with another privilege, a grant of a role, or `WITH GRANT OPTION`
breaks the contract of 8.12. Example: the line `GRANT SELECT ON analytics.* TO hune` passes, and the line
`GRANT SELECT, URL ON *.* TO hune` fails.

| State | When |
|---|---|
| `unknown` | Before the first result of the probe. |
| `up` | The probe succeeded, `readonly` is `2`, and each line of `SHOW GRANTS` passes. |
| `misconfigured` | `readonly` is not `2`; a line of `SHOW GRANTS` fails; the login failed; the certificate check failed; the server refused the client certificate (8.6); or the probe got code 452, because a key is above a constraint of the profile. |
| `down` | The probe failed on the link or on the server (a transport fault, a timeout, the class 08, 57P01 to 57P03 or 53300), or a query got `source_unavailable` after a good probe. |

- A query on an `unknown` source waits for the first probe, within `queue_wait`. One probe runs at a time.
- A query on a `misconfigured` source fails at once with `502 source_misconfigured`. Hune sends nothing to ClickHouse
  until a probe succeeds.
- A query on a `down` source still goes to ClickHouse. A success sets the state `up`.
- A change of state writes the log line `source.up`, `source.down` or `source.misconfigured` and sets the metric
  `hune_source_up` (14). The state of a source never changes the readiness.
- A version below the oldest supported release (8.13) writes the log line `source.version_unsupported` one time for
  each change. The queries still run.

### 8.12 Account contract

The ClickHouse account of Hune is the real security boundary. This paragraph is the only contract of the account:
section 12.12 refers to it. The account MUST have:

- a dedicated user, not `default`;
- a settings profile with `readonly = 2`;
- in this profile, a `MAX` constraint on `max_execution_time`, `max_result_rows`, `max_result_bytes`,
  `max_rows_to_read`, `max_memory_usage` and `max_query_size`;
- in this profile, a `CONST` constraint with the value `throw` on `result_overflow_mode`, `timeout_overflow_mode` and
  `read_overflow_mode`. Thus a `SETTINGS` clause cannot cut a result and show it as complete;
- `SELECT` grants only, on the databases that the dashboards read;
- no `SOURCES` grant (`URL`, `S3`, `REMOTE`, `FILE`, `MONGO` and the others). Thus a query cannot reach the network or
  the disk of ClickHouse;
- no `KILL QUERY` grant, no access management grant, and no other grant.

`readonly = 2` refuses each write and each change of `readonly`, and lets Hune send its limits. `readonly = 1` would
refuse the settings of 8.3. ClickHouse does not check a setting whose new value equals its current value. Thus Hune
can send `throw` for a `CONST` mode. The SQL below is an example:

```sql
CREATE SETTINGS PROFILE IF NOT EXISTS hune_readonly SETTINGS
    readonly = 2,
    max_execution_time = 60 MAX 60,
    max_result_rows = 100000 MAX 100000,
    max_result_bytes = 33554432 MAX 33554432,
    max_rows_to_read = 20000000000 MAX 20000000000,
    max_memory_usage = 4294967296 MAX 4294967296,
    max_query_size = 1048576 MAX 1048576,
    result_overflow_mode = 'throw' CONST,
    timeout_overflow_mode = 'throw' CONST,
    read_overflow_mode = 'throw' CONST;

CREATE USER IF NOT EXISTS hune
    IDENTIFIED WITH sha256_password BY '<the password of the secret store>'
    DEFAULT DATABASE analytics
    SETTINGS PROFILE 'hune_readonly';

GRANT SELECT ON analytics.* TO hune;
```

The block of the configuration names this account (13). The key `auth` gives the login method (8.2). The user
name comes from exactly one of `user`, `user_env` and `user_file`. With `auth = "password"`, the password comes from
exactly one of `password_env` and `password_file`, never from the file:

```hcl
clickhouse "prod" {
  auth          = "password"
  user          = "hune"                               # or user_env = "CLICKHOUSE_USER"
                                                        # or user_file = "/run/secrets/clickhouse/user"
  password_file = "/run/secrets/clickhouse/password"    # or password_env = "CLICKHOUSE_PASSWORD"
  database      = "analytics"
}
```

The example shows only the keys of the account. Section 13 gives the complete block.

- Each `MAX` value of the profile MUST be at or above the same key of each `clickhouse` block of this account. Else
  the probe gives `misconfigured` (8.11).
- The operator chooses `max_rows_to_read` and `max_memory_usage`. Hune does not send them.
- When the dashboards use dictionaries, add `GRANT dictGet ON analytics.<dictionary> TO hune` for each one. M0 tells
  if this is necessary (18).
- The operator MAY add `HOST IP '<network of Hune>'` to the user.

An account with a client certificate (`auth = "client_certificate"`) has the same profile and the same grants. Only its
login changes. The user has the method `ssl_certificate` with a list of names, and no password. ClickHouse accepts the
login when the CN of the client certificate is one of these names. The SQL below is an example:

```sql
CREATE USER IF NOT EXISTS hune
    IDENTIFIED WITH ssl_certificate CN 'hune'
    DEFAULT DATABASE analytics
    SETTINGS PROFILE 'hune_readonly';

GRANT SELECT ON analytics.* TO hune;
```

The same user in a file of `users.d`, for an operator that keeps the users in XML. A user of these files takes a
settings profile of these files. The name of a profile of SQL stops the start of the server with the code 180
(`THERE_IS_NO_PROFILE`). Thus the file also holds the profile, with the values and the constraints of the SQL above:

```xml
<clickhouse>
    <profiles>
        <hune_readonly>
            <readonly>2</readonly>
            <max_execution_time>60</max_execution_time>
            <max_result_rows>100000</max_result_rows>
            <max_result_bytes>33554432</max_result_bytes>
            <max_rows_to_read>20000000000</max_rows_to_read>
            <max_memory_usage>4294967296</max_memory_usage>
            <max_query_size>1048576</max_query_size>
            <result_overflow_mode>throw</result_overflow_mode>
            <timeout_overflow_mode>throw</timeout_overflow_mode>
            <read_overflow_mode>throw</read_overflow_mode>
            <constraints>
                <max_execution_time><max>60</max></max_execution_time>
                <max_result_rows><max>100000</max></max_result_rows>
                <max_result_bytes><max>33554432</max></max_result_bytes>
                <max_rows_to_read><max>20000000000</max></max_rows_to_read>
                <max_memory_usage><max>4294967296</max></max_memory_usage>
                <max_query_size><max>1048576</max></max_query_size>
                <result_overflow_mode><const/></result_overflow_mode>
                <timeout_overflow_mode><const/></timeout_overflow_mode>
                <read_overflow_mode><const/></read_overflow_mode>
            </constraints>
        </hune_readonly>
    </profiles>
    <users>
        <hune>
            <ssl_certificates>
                <common_name>hune</common_name>
            </ssl_certificates>
            <profile>hune_readonly</profile>
            <grants>
                <query>GRANT SELECT ON analytics.*</query>
            </grants>
        </hune>
    </users>
</clickhouse>
```

The test C16 of 16.9 runs a user and a profile of this form from `tests/fixtures/clickhouse/users.d/hune-cert.xml`.

The block of the configuration for this account:

```hcl
clickhouse "prod" {
  auth             = "client_certificate"
  user             = "hune"                                      # the name of the user, not of the certificate
  client_cert_file = "/run/secrets/clickhouse-client/tls.crt"
  client_key_file  = "/run/secrets/clickhouse-client/tls.key"    # or client_key_env = "CLICKHOUSE_CLIENT_KEY"
  database         = "analytics"
}
```

- The key `user` is necessary in this mode too. ClickHouse reads the user from the header `X-ClickHouse-User`, never
  from the certificate. It then checks the names of the certificate against the names of this user (8.3).
- The keys `password_env` and `password_file` are not permitted in this mode (C23).
- The HTTPS interface of the server MUST ask for the client certificate and check it. In `openSSL.server` of the
  server configuration, `caConfig` names the CA file of the client certificates. `verificationMode` is `relaxed` or
  `strict`. The value `none` makes each login of this mode fail with the code 516.
- The settings profile has `readonly = 2`, as for a password. Hune sends its settings in each request (8.3), and
  `readonly = 1` refuses them.
- The server certificate holds the name of `server_name` (or the host of `url`) in subjectAltName (8.6). Other clients of the same server
  can accept a name in the CN only, but Hune does not.

An account with no password (`auth = "user_only"`) has the same profile and the same grants. Only its login
changes. The user has the method `no_password`. ClickHouse accepts each request that names the user. Thus the
networks of the user are the only guard of the login. The SQL below is an example:

```sql
CREATE USER IF NOT EXISTS hune
    IDENTIFIED WITH no_password
    HOST IP '<network of Hune>'
    DEFAULT DATABASE analytics
    SETTINGS PROFILE 'hune_readonly';

GRANT SELECT ON analytics.* TO hune;
```

The block of the configuration for this account:

```hcl
clickhouse "prod" {
  auth     = "user_only"
  user     = "hune"                # or user_env = "CLICKHOUSE_USER" or user_file = "/run/secrets/clickhouse/user"
  database = "analytics"
}
```

- The key `user` is necessary in this mode. The keys `password_env`, `password_file`, `client_cert_file` and
  `client_key_file` are not permitted in this mode (C23).
- The user MUST have a `HOST` restriction to the network of Hune (`<networks>` in a file of `users.d`). Without it,
  each host that reaches the HTTP interface can use the account of the user. Hune cannot see the networks of the user and does
  not check them.
- The URL can have the scheme `http`. This mode has no TLS rule, because it sends no secret. For a host that is not a
  loopback address, Hune gives the warning W21 at each start (13.15).
- The settings profile has `readonly = 2`, as for a password.

The test of 16 logs in as the user `hune` and runs these statements:

```sql
SELECT getSetting('readonly');            -- 2
CHECK GRANT SELECT ON analytics.*;          -- 1
CHECK GRANT INSERT ON analytics.*;          -- 0
CHECK GRANT ALTER ON analytics.*;           -- 0
CHECK GRANT CREATE ON *.*;                 -- 0
CHECK GRANT DROP ON *.*;                   -- 0
CHECK GRANT SOURCES ON *.*;                -- 0
CHECK GRANT URL ON *.*;                    -- 0
CHECK GRANT S3 ON *.*;                     -- 0
CHECK GRANT REMOTE ON *.*;                 -- 0
CHECK GRANT FILE ON *.*;                   -- 0
CHECK GRANT MONGO ON *.*;                  -- 0
CHECK GRANT KILL QUERY ON *.*;             -- 0
CHECK GRANT ACCESS MANAGEMENT ON *.*;      -- 0
CHECK GRANT SYSTEM ON *.*;                 -- 0
SHOW GRANTS;                               -- exactly the GRANT SELECT lines of the contract
```

When a ClickHouse release gives another name to a source privilege, the test uses the name of that release.

### 8.13 Supported ClickHouse versions

- Hune supports each LTS release that ClickHouse still maintains at the date of a Hune release. It also supports
  each newer stable release. At the date of this document, these are 26.3 LTS, 26.8 LTS and the newer releases.
- The CI tests the latest LTS release (16). The ClickHouse version of the Grafana instance in 1.3 is not measured yet (19).
- Each setting of 8.3 and the statement `CHECK GRANT` exist in each supported release.
- The probe writes a warning for an older release (8.11). An older version needs an upgrade of
  ClickHouse, or a test of Hune on that version (19).

### 8.14 How a future source is added

A new kind of source (for example PostgreSQL or MongoDB) needs these changes, in the same release:

1. A new section of this specification and a new line in the table of 2.
2. A configuration block kind with its keys (13). Its ids share the id space of 8.2.
3. A dialect in `hune-core`, with its lexer, its escape rules for each context, its macros and its statement check.
   Each one has test vectors. Sections 7.5 to 7.12 are the model for a SQL dialect.
4. A variant of `PreparedQuery` and of `AnySource`, and its client in `hune-source`. The client has admission (8.8),
   cancellation (8.9), attribution (8.10), a probe (8.11) and an account contract (8.12).
5. A mapping table from its types to the six kinds of 7.16. The frame does not change.
6. A new data kind in the document when the query is not SQL text. This is a new `format_version` (4.42).
7. The tests of a source: integration, limits, cancellation and frame mapping (16).

The kind `postgres` is the first kind that follows this list. Section 8a, 7.19 to 7.26 and 13.12a give its items. The kind `mongodb` is the second one. Section 8b, 7.16c, 7.27 to 7.36 and 13.12b give its items. Its query is not SQL text, but it fits the member `sql` of 4.15, so item 6 needs no new `format_version`.

The kind `kafka` is the third one. Section 8c, 7.16f, 7.38 to 7.47 and 13.12d give its items. Its query is a JSON text in the member `sql` too.

The kind `prometheus` is the fourth one. Section 8d, 7.50 to 7.59 and 13.12p give its items. Its query is PromQL text in the member `sql`. Item 6 adds one optional member, `instant` (4.15), with no new `format_version`.

The kind `mysql` is the fifth one. Section 8e, 7.60 to 7.68 and 13.12e give its items. Its query is SQL text, as for `postgres`.

The kind `redis` is the sixth one. Section 8f, 7.80 to 7.89 and 13.12r give its items. Its query is a JSON text in the member `sql` too.

The ProcurAuth type `source` already covers each kind (11).

## 8a. PostgreSQL data source

### 8a.1 Scope and status

The kind `postgres` is the second kind of data source. It follows the steps of 8.14. This section gives the client, the limits, the probe and the account of the kind. Section 7 gives its dialect (7.19 to 7.26) and its frame types (7.16a, 7.16b). Section 13 gives its keys (13.12a).

- The document format does not change. A panel or a variable of a PostgreSQL source has the same member `data.query` or `query` as a ClickHouse source (4.15). The member `source` holds the id of a `postgres` block. There is no new `format_version` (4.42).
- A PostgreSQL source reads data. It never writes data, never runs code on the server, and never opens a connection other than the one to its `host` and `port`.
- This kind is not the PostgreSQL store of section 5. The store has its own role, its own keys and its own pool. A source never shares a connection with the store. On the same server, it never uses the role of the store (13.14, C12).
- This section is the design for the milestone MPG (18.10a). The security choices of this section are open questions (19.32). Each open question has the default that this section states.

### 8a.2 Declaration and code

Each source is a labelled block `postgres "<id>" { ... }` of the configuration (13.12a). The file has 1 to 64 source blocks in all, of each kind of 8.2. An id is unique across the kinds (13.14, C11). The id is the value of the member `source` in a document and the ProcurAuth node `source:<id>` (11.15).

The code follows the rules of 8.1 and 8.14:

- The crate `hune-source` gets the variant `AnySource::Postgres(PostgresSource)`, the variant `PreparedQuery::PostgresSql { sql }` and the value `SourceKind::Postgres`. The enum stays an enum, with no `dyn` (R8).
- The client uses `tokio-postgres` and `tokio-postgres-rustls`, which the workspace already holds for the store. The source adds no crate. It does not use `libpq`, `sqlx`, `deadpool-postgres` or an ORM. The pool is the small pool of 8a.9.
- The crate `hune-core` gets the dialect `postgres` (7.19 to 7.26) and the frame types of 7.16a and 7.16b. It does no I/O.
- The trait `DataSource` has no method that writes data. The client has no function that sends a text of a caller by the simple protocol (8a.5).

### 8a.3 The security model

The read-only rule holds on four sides. The role cannot write. The connection cannot write, and each query runs in a read-only transaction. The text of the query can only be a read. The table gives the ten rules. Each rule has a test in 16.9a.

| # | Rule | Where |
|---|---|---|
| 1 | The configuration is closed and strict. A secret comes only from `_env` or `_file`. No environment variable has an effect. | 13.2, 13.5, 13.12a |
| 2 | The role is read-only by construction: `SELECT` grants only, no write attribute, no dangerous membership. The probe checks it and refuses a role that can write. | 8a.12, 8a.13 |
| 3 | Each session starts with `default_transaction_read_only = on`. Hune reads the value back at each new connection. | 8a.4 |
| 4 | Each query runs in `BEGIN READ ONLY` and ends with `ROLLBACK`. | 8a.5 |
| 5 | The SQL goes in one Parse message of the extended protocol, so a second statement is impossible. The simple protocol never carries SQL of a caller. | 8a.5 |
| 6 | The grammar is closed: the first word, the refused words, the refused forms and the refused functions. | 7.25 |
| 7 | The result has a hard cap on rows and on bytes, and the query has a hard deadline with a cancel request. | 8a.6, 8a.7 |
| 8 | No code runs on the server and no other server is reached, as far as a client can make sure. The role requirements close the rest. | 7.25, 8a.13 |
| 9 | The link uses TLS with the configured CA file, a name check and channel binding. No key skips the check. | 8a.4 |
| 10 | No SQL text, value, row or secret goes to a log, a metric or a span. A log line holds the SQLSTATE and the SHA-256 of the SQL only. | 12.15 |

### 8a.4 Connection and session

- Hune reads no `PG*` variable, no password file and no service file. It builds the connection from the keys of the block only (13.23).
- The connection goes to the `host` and the `port` of the block. A DNS name resolves at each new connection. Hune tries each address in order. It never uses a second host, a Unix socket or a proxy.
- With `tls_mode = "verify-full"`, the connection uses TLS 1.2 or TLS 1.3 by `rustls` with the provider `ring`. The trust roots are only the certificates of `ca_file`. Hune checks the certificate against `server_name`, or against `host` when the key is absent, and sends the same name in SNI. An IP address as `host` needs `server_name` (C49). It sets `channel_binding = require`, so the server MUST use SCRAM-SHA-256 with channel binding. No key skips a check, and Hune sends no client certificate.
- With `tls_mode = "disable"`, the connection has no TLS. Hune cannot refuse a weak method then, and `pg_hba.conf` is the only control (12.13). Section 13 gives the warning for a host that is not a loopback address.
- The connection setup, TLS and authentication must end within `connect_timeout`. Past it, the query gives `503 source_unavailable`.
- TCP keepalive is on. With `tls_mode = "verify-full"` the idle time is 30 s. With `tls_mode = "disable"` the idle time is the value of the system.

The startup packet holds these parameters. The `options` parameter carries the `-c` items. Each value is a constant, a key, or a value that the grammar of 13.13 checks. Thus no value can hold a space or a quote mark.

| Parameter | Value | Reason |
|---|---|---|
| `client_encoding` | `UTF8` | A multibyte character never hides a quote mark (7.20). |
| `application_name` | `hune` | Attribution (8a.11). Each query sets a longer name. |
| `default_transaction_read_only` | `on` | The connection side of the read-only rule. |
| `standard_conforming_strings` | `on` | A backslash in a string is an ordinary byte (7.21). |
| `TimeZone` | `UTC` | The same SQL gives the same result on each instance (7.3). |
| `DateStyle` | `ISO,YMD` | The same text for a cast to `text`. |
| `search_path` | The key `search_path`. | The same names on each instance. |
| `statement_timeout` | The key `max_execution_time`, in milliseconds. | A default. Each query sets its own value (8a.5). |
| `lock_timeout` | `5000` | A schema change on the server does not hold a panel. |
| `idle_in_transaction_session_timeout` | `15000` | The server ends a session that Hune leaves open. |
| `client_connection_check_interval` | `1000` | The server stops a query when the client closes the connection (8a.7). |

The connection setup check (R0 of 8a.12) runs on each new connection, before any query. It reads the values of `server_version_num`, `default_transaction_read_only`, `standard_conforming_strings`, `client_encoding`, `TimeZone` and `search_path`. A value that differs from the table closes the connection. The state of the source becomes `misconfigured` (8a.12). A server that refuses a startup parameter of the table gives the same result.

### 8a.5 The query

The SQL of a caller goes in one Parse message of the extended protocol, and nowhere else. The text of the simple protocol is a constant of Hune. These are all the texts that Hune sends by itself:

| Text | Use |
|---|---|
| `BEGIN READ ONLY` | The start of each query and of each probe. |
| `SELECT set_config('statement_timeout', $1, true), set_config('lock_timeout', $2, true), set_config('application_name', $3, true)` | The values of one query. The three values are text parameters. |
| `ROLLBACK` | The end of each query and of each probe. |
| `DISCARD ALL` | The reset of a connection that goes back to the pool. |
| The statements of 8a.12 | The setup check, the probe and the advice. |

One query does these steps:

1. It passes the admission of 8.8 (8a.10).
2. It takes a connection from the pool, or opens one (8a.9).
3. It starts the deadline of 8a.7.
4. It sends `BEGIN READ ONLY`. A transport failure here, on a reused connection, makes Hune open a new connection and start again one time. After this step, Hune never sends a query again.
5. It sends the `set_config` statement. `statement_timeout` is the effective `max_execution_time` in milliseconds. `lock_timeout` is the lower of 5000 and that value. `application_name` is `hune/<kind>/<query_id>` (8a.11).
6. It sends Parse and Describe for the final SQL (7.2, step 12), with the attribution comment of 8a.11 before it. The answer to Describe gives the type of each column. A type that 7.16a does not list stops the query here with `422 query_error`. A syntax error, or an object that does not exist, also stops it here (8a.8).
7. It sends Bind with no parameter, and it makes one portal.
8. It sends Execute for the portal, again and again, until the portal ends. Each Execute asks for at most `min(1000, R + 1)` rows. `R` is the number of rows that the effective `max_result_rows` still permits.
9. Hune reads each row as it arrives. It decodes the row by 7.16a, adds the row to the columns, and updates the counts of 8a.6. A row above a cap stops the query (8a.6).
10. At the end of the portal, it makes the frame (7.16), sends `ROLLBACK` and `DISCARD ALL`, and puts the connection back in the pool. `DISCARD ALL` removes the prepared statements, so the next query prepares its statements again.
11. It releases the permits.

A text that is longer than `max_query_size` gives `422 query_error` with `sqlstate` set to `null`, before any connection. The server checks `sql_too_large` before (7.13), so this second check is a guard.

After an error, Hune reuses the connection only in one case. The error is an ErrorResponse of the server, or a stop of Hune before the portal runs. Examples of such a stop are a column of a type that 7.16a does not list, and a statement with a parameter. In both cases `ROLLBACK` and `DISCARD ALL` MUST both succeed within 2 s. In each other case, Hune closes the connection. This includes a cap, a deadline, a client that left, a transport failure and a protocol fault.

The text that Hune sends in step 6 is the attribution comment (8a.11), a line end, and the final SQL. The SQL is the text that the checks of 7.25 accepted. The comment is not part of the size limit of `max_query_size`.

### 8a.6 The answer and the limits

| Limit | Rule | Result |
|---|---|---|
| Rows | The effective `max_result_rows` (7.2, step 13). Hune asks for one row more than the limit. The extra row is the overflow. | `422 query_limit` with `limit` = `max_result_rows` and `value` = the effective rows. With `rows_from_ceiling`, `403 ceiling_exceeded` (8a.8). |
| Bytes | The key `max_result_bytes`. Hune counts for each value the length in bytes of its compact JSON text (7.16), plus 1. It checks the count after each row. | `422 query_limit` with `limit` = `max_result_bytes` and `value` = the key. |
| Time | 8a.7. | 8a.8. |
| SQL size | The key `max_query_size`, on the final SQL without the comment (7.13). | `422 sql_too_large` |

Hune never cuts a result. A result above a cap is an error, and the browser gets no row of it. When a cap stops the query, Hune closes the connection. It sends a cancel request first, so that the server stops the work (8a.7).

One query keeps at most `max_result_bytes` of frame and one row in memory. The results in flight of one source take at most `max_concurrent × 2 × max_result_bytes`. The admission reserves this memory in the budget `server.max_result_memory_bytes` (8.8). 8a.15 gives the limit of one large row.

### 8a.7 Time limits and cancellation

PostgreSQL starts `statement_timeout` again at each Parse, Bind and Execute message of the extended protocol. It does not apply it to the whole query. A query with many Execute messages can thus run longer than the value. The client deadline is the bound of the whole query.

- The deadline starts at step 3 of 8a.5. It is the effective `max_execution_time` plus 5 s. At the deadline, Hune sends a cancel request, closes the connection, and answers as 8a.8 says.
- The server value `statement_timeout` is the effective `max_execution_time`. For a query of one Execute message, the server stops first, with the SQLSTATE 57014.
- The cancel request goes to the same `host` and `port` of the block. It uses the same TLS rules and the same `connect_timeout`. It needs no privilege and no SQL.
- One cancel request runs at a time for each source. The wait for the turn and the request share the time limit `connect_timeout`. A lost request is not an error, because Hune closes the connection anyway.
- Hune never calls `pg_cancel_backend` or `pg_terminate_backend`. A role can signal each session of the same role without a special right, and `PUBLIC` can run both functions by default. The probe refuses a role that can run them (R7, 8a.12), so the role of 8a.13 has no `EXECUTE` right on them. The membership in `pg_signal_backend` is also refused (R2).
- The browser aborts a query when the time range, a variable or the page changes (9.8). Hune MUST find the close of the client connection while it waits for the server. It MUST then send a cancel request at once and close the connection.
- The query MUST leave `pg_stat_activity` within 2 s after the client closes its connection. The test PS05 proves it on a kept HTTP/1.1 connection.
- The startup parameter `client_connection_check_interval = 1000` makes the server stop a query that runs when the TCP connection closes. This works also when the cancel request is lost.
- A connection that carried a cancelled or dropped query never goes back to the pool.
- At a stop, the queries in flight continue for the time of 14.13. Then Hune sends the cancel requests, closes the connections, and the requests get `503 server_stopping`.
- The log line of a query that the client left has the outcome `cancelled` and the status 499 (14.7).

### 8a.8 Error mapping

Hune maps an error by the SQLSTATE, never by the message. The member `message` of `query_error` is the first line of the primary message of the server error, cut to 1,000 bytes (6.7).

| SQLSTATE or event | Hune code | Members |
|---|---|---|
| 57014 `query_canceled`, when Hune did not send the cancel request for a client that left; the client deadline (8a.7) | `504 query_timeout` | `source`, `query_id` |
| The same, when `time_from_ceiling` is true | `403 ceiling_exceeded` | `ceiling` = `max_duration`, `limit` = the effective seconds |
| 55P03 `lock_not_available` | `504 query_timeout` | `source`, `query_id` |
| The row check of 8a.6 | `422 query_limit` | `limit` = `max_result_rows`, `value` = the effective rows |
| The row check, when `rows_from_ceiling` is true | `403 ceiling_exceeded` | `ceiling` = `max_rows`, `limit` = the effective rows |
| The byte check of 8a.6; a message of the server that is longer than `max_result_bytes` plus 1 MiB (8a.15) | `422 query_limit` | `limit` = `max_result_bytes`, `value` = the key |
| 53200 `out_of_memory`, 53400 `configuration_limit_exceeded` | `422 query_memory_limit` | none |
| 42501 `insufficient_privilege` | `502 source_access_denied` | `source`, `query_id` |
| The class 28 (28000, 28P01) or 3D000 `invalid_catalog_name` in the setup of a connection, a refused startup parameter, a failed certificate check (8a.4) | `502 source_misconfigured` | `source` |
| The class 28 or 3D000, raised by a statement of the query on an open session, for example `SELECT pg_database_size('no_such_db')` | `422 query_error` | `source`, `sqlstate`, `query_id` |
| A failed setup check or probe check of 8a.12 | `502 source_misconfigured` | `source` |
| The class 08, 53000, 53100, 53300, 57P01, 57P02, 57P03, 25P03, 40001, 40P01; a refused, reset or timed-out connection; a TLS fault other than the certificate check | `503 source_unavailable` | `source` |
| A value that does not decode (7.16a) | `502 source_bad_response` | `source`, `query_id` |
| A column of a type that 7.16a does not list | `422 query_error` | `source`, `sqlstate` = `null`, `query_id` |
| 25006 `read_only_sql_transaction` | `422 query_error` | `source`, `sqlstate`, `query_id` |
| Any other SQLSTATE, for example 42601 `syntax_error`, 42P01 `undefined_table`, 22012 `division_by_zero` | `422 query_error` | `source`, `sqlstate`, `query_id` |

- A query that the client left gives no answer (8a.7). Hune knows this case only from its own cancel request for a client that left. A 57014 from the cancel of another session, or from the server `statement_timeout`, gives `504 query_timeout`.
- A fault of the login or of TLS that comes before any ErrorResponse gives `503 source_unavailable`. A failed certificate check and a refused channel binding are exceptions: they give `502 source_misconfigured`.
- The message of `source_unavailable` is a fixed English text, with the SQLSTATE when there is one. The message of `source_misconfigured` is one fixed English text for the viewer: it holds no SQLSTATE and no name of the catalog. The reason, for example `R4` and the names, goes to the log line `source.misconfigured` only. No message of these two codes holds text of the server, because the log lines `source.down` and `source.misconfigured` carry them (12.15). The messages of `query_error`, `source_access_denied` and `query_memory_limit` hold the first line of the server message, cut to 1,000 bytes.
- The member `limit` of `query_limit` has two values for this kind: `max_result_rows` and `max_result_bytes`. PostgreSQL has no limit on the rows or bytes that a query reads.
- The members of `ceiling_exceeded` are `action`, `ceiling` and `limit` (6.8, 11.33). A ceiling of 0 gives `403 ceiling_exceeded` before Hune sends the query, as in 8.5.
- A `query_error` of a source of this kind has the member `sqlstate` and no member `clickhouse_code`.
- The code 25006 shows that a text tried to write. It means that the checks of 7.25 let it pass or did not run. The log line `query.run` has the outcome `sql_error` and the field `sqlstate`.
- `source_misconfigured` and `source_unavailable` change the state of the source (8a.12). A statement of a query that raises the class 28 or 3D000 says something about the text of the query, not about the account. It never changes the state.

### 8a.9 Connection pool

- Each source has one pool of at most `max_concurrent` connections. The probe has its own connection, and a cancel request uses one more short connection. A source thus holds `max_concurrent + 2` sessions at most. The operator sets the `CONNECTION LIMIT` of the role to this number or more (8a.13).
- The pool keeps at most `max_concurrent` idle connections. It closes an idle connection after 60 s. It closes a connection that is older than 1 hour when the connection goes back.
- A new connection does the TCP connect, the TLS handshake, the startup, the authentication and the setup check (8a.4) within `connect_timeout`.
- A connection never goes back to the pool in the cases of 8a.5 and 8a.7 that close it.
- Hune supports a direct connection to PostgreSQL, or a connection pooler in session mode. A pooler in transaction mode is not supported, because the session parameters and `DISCARD ALL` need one session for each connection.

### 8a.10 Admission control

The admission of 8.8 applies to each panel query, options query, annotation query and preview of a PostgreSQL source. It uses the keys `max_concurrent`, `queue_wait` and `max_concurrent_per_subject` of the block. The pool of 8a.9 has the size of the semaphore of the source. A permit thus gives a connection, or the right to open one. The probe takes no permit. The metrics of 14.8 apply with the label `source`.

### 8a.11 Attribution

- `query_id` is a UUID version 7 for each query, as in 8.10. The frame, the error members and the log line `query.run` give it.
- The server value `application_name` of a query is `hune/<kind>/<query_id>`, with `<kind>` one of `panel`, `options`, `annotation`, `preview`, `probe`, `alert` and `alert_dry_run`. It has at most 63 bytes. The probe uses `hune/probe`.
- The attribution comment is the first line of the text of step 6 of 8a.5. It is a block comment with compact JSON:

```text
/*hune {"app":"hune","kind":"panel","uid":"nodes","panel":4,"query_id":"019a6b3c-6f1e-7d2a-9b4c-1e2f3a4b5c6d","request_id":"r-5f2c","subject":"user%3Aalice"}*/
```

The members follow the order of 8.10, with `ref` after `panel`, and with `query_id` after `panel`, `ref`, `variable` or `annotation`. An annotation query has `annotation` (its index) in place of `panel`. The member `ref` is the ref of the query when the request has one (6.20), and of an alert query (24.4). The comment has 1,024 bytes at most. Each text member (`uid`, `folder`, `variable`, `request_id` and `subject`) is percent-encoded: each byte outside `A-Z`, `a-z`, `0-9`, `-`, `.`, `_` and `~` becomes `%XX`. A valid id and a valid request id have no such byte, so their text does not change.

A block comment nests in PostgreSQL, so no `/*` or `*/` can occur in the comment. Thus the comment can never close early and never hide the SQL. A unit test checks this with random input.

If the comment is longer than 1,024 bytes, Hune shortens `subject`. Then it drops `subject`, `request_id`, `variable`, `folder` and `uid`, in this order, until the comment fits.

An operator finds the queries of Hune in the server:

```sql
SELECT pid, application_name, state, now() - query_start AS running
FROM pg_stat_activity
WHERE application_name LIKE 'hune/%';
```

The statement log of PostgreSQL (`log_min_duration_statement`) shows the comment with the SQL. The log of Hune never holds the SQL text, only its SHA-256 (12.15). The hash covers the final SQL without the comment.

### 8a.12 Probe and state of a source

At start, and then every 30 s, Hune runs a probe on each source. The start does not wait for it, and the readiness does not depend on it (14.4). The probe opens its own connection, with the rules of 8a.4. It runs the statements below in one `BEGIN READ ONLY` transaction, in the extended protocol, and ends with `ROLLBACK`. The deadline of the whole probe is `connect_timeout` plus 10 s. A probe writes no `query.run` line.

The mandatory checks give the state `misconfigured` when one of them fails. The `$1` and the `$2` of a check are text arrays that the code holds as constants. R4, R5 and R6 give each name as schema, dot, name, with the function `format` and the pattern `%I`. R6 adds a dot and the name of the column. A `regclass` leaves out the schema that is in the `search_path`.

The checks R3 to R8 look at the login role and at each role that it is a member of. The text `pg_has_role(current_user, m.oid, 'MEMBER')` selects these roles. It is true for the login role and for each direct or indirect membership, with or without `INHERIT`. A role without `INHERIT` can still run `SET ROLE` to the group and use its rights. The check R9 refuses each object that one of these roles owns. An owner can give itself each right again.

| Check | Statement | It passes when |
|---|---|---|
| R0 | `SELECT current_setting('server_version_num')::int, current_setting('default_transaction_read_only'), current_setting('standard_conforming_strings'), current_setting('client_encoding'), current_setting('TimeZone'), current_setting('search_path')` | The values are an integer, `on`, `on`, `UTF8`, `UTC`, and the key `search_path` with the blanks removed. |
| R1 | `SELECT rolsuper, rolcreaterole, rolcreatedb, rolreplication, rolbypassrls FROM pg_roles WHERE rolname = current_user` | One row. The first value is `true` (a superuser), or the five values are `false`. A superuser has every right, so R2 to R9 and the advice A1 to A4 do not run for it. |
| R2 | `SELECT r.rolname FROM pg_roles r WHERE r.rolname <> current_user AND pg_has_role(current_user, r.oid, 'MEMBER') AND (r.rolname LIKE 'pg\_%' OR r.rolsuper OR r.rolcreaterole OR r.rolcreatedb OR r.rolreplication OR r.rolbypassrls) LIMIT 5` | No row. |
| R3 | `SELECT n.nspname FROM pg_namespace n WHERE n.nspname NOT LIKE 'pg\_toast%' AND n.nspname NOT LIKE 'pg\_temp\_%' AND EXISTS (SELECT 1 FROM pg_roles m WHERE pg_has_role(current_user, m.oid, 'MEMBER') AND has_schema_privilege(m.oid, n.oid, 'CREATE')) LIMIT 5`, and `SELECT 'database' WHERE EXISTS (SELECT 1 FROM pg_roles m WHERE pg_has_role(current_user, m.oid, 'MEMBER') AND has_database_privilege(m.oid, current_database(), 'CREATE'))` | No row from both. |
| R4 | `SELECT format('%I.%I', n.nspname, c.relname) FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE c.relkind IN ('r', 'p', 'v', 'm', 'f') AND n.nspname NOT IN ('pg_catalog', 'information_schema') AND n.nspname NOT LIKE 'pg\_toast%' AND EXISTS (SELECT 1 FROM pg_roles m WHERE pg_has_role(current_user, m.oid, 'MEMBER') AND (has_table_privilege(m.oid, c.oid, 'INSERT') OR has_table_privilege(m.oid, c.oid, 'UPDATE') OR has_table_privilege(m.oid, c.oid, 'DELETE') OR has_table_privilege(m.oid, c.oid, 'TRUNCATE') OR has_table_privilege(m.oid, c.oid, 'REFERENCES') OR has_table_privilege(m.oid, c.oid, 'TRIGGER'))) LIMIT 5` | No row. |
| R5 | `SELECT format('%I.%I', n.nspname, c.relname) FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE c.relkind = 'S' AND n.nspname NOT IN ('pg_catalog', 'information_schema') AND EXISTS (SELECT 1 FROM pg_roles m WHERE pg_has_role(current_user, m.oid, 'MEMBER') AND has_sequence_privilege(m.oid, c.oid, 'UPDATE')) LIMIT 5` | No row. |
| R6 | `SELECT format('%I.%I.%I', n.nspname, c.relname, a.attname) FROM pg_attribute a JOIN pg_class c ON c.oid = a.attrelid JOIN pg_namespace n ON n.oid = c.relnamespace WHERE a.attacl IS NOT NULL AND a.attnum > 0 AND NOT a.attisdropped AND n.nspname NOT IN ('pg_catalog', 'information_schema') AND EXISTS (SELECT 1 FROM pg_roles m WHERE pg_has_role(current_user, m.oid, 'MEMBER') AND (has_column_privilege(m.oid, a.attrelid, a.attnum, 'INSERT') OR has_column_privilege(m.oid, a.attrelid, a.attnum, 'UPDATE') OR has_column_privilege(m.oid, a.attrelid, a.attnum, 'REFERENCES'))) LIMIT 5` | No row. |
| R7 | `SELECT p.oid::regprocedure::text FROM pg_proc p WHERE (p.proname LIKE 'dblink%' OR (p.pronamespace = 'pg_catalog'::regnamespace AND p.proname::text = ANY ($1::text[])) OR p.proname::text = ANY ($2::text[])) AND EXISTS (SELECT 1 FROM pg_roles m WHERE pg_has_role(current_user, m.oid, 'MEMBER') AND has_function_privilege(m.oid, p.oid, 'EXECUTE')) LIMIT 5`, with `$1` = `pg_read_file`, `pg_read_binary_file`, `pg_ls_dir`, `pg_stat_file`, `lo_import`, `lo_export`, `pg_reload_conf`, `pg_rotate_logfile`, `pg_switch_wal`, `pg_promote`, `pg_create_restore_point`, `pg_logical_emit_message`, `pg_cancel_backend`, `pg_terminate_backend`, `ts_stat`, `ts_rewrite`, and `$2` = `crosstab`, `crosstab2`, `crosstab3`, `crosstab4`, `connectby`, `xpath_table` | No row. |
| R8 | `SELECT w.fdwname FROM pg_foreign_data_wrapper w WHERE EXISTS (SELECT 1 FROM pg_roles m WHERE pg_has_role(current_user, m.oid, 'MEMBER') AND has_foreign_data_wrapper_privilege(m.oid, w.oid, 'USAGE')) UNION ALL SELECT s.srvname FROM pg_foreign_server s WHERE EXISTS (SELECT 1 FROM pg_roles m WHERE pg_has_role(current_user, m.oid, 'MEMBER') AND has_server_privilege(m.oid, s.oid, 'USAGE'))` | No row. |
| R9 | `SELECT format('table %I.%I', n.nspname, c.relname) FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE c.relkind NOT IN ('i', 'I', 't') AND n.nspname NOT LIKE 'pg\_toast%' AND pg_has_role(current_user, c.relowner, 'MEMBER') UNION ALL SELECT format('schema %I', n.nspname) FROM pg_namespace n WHERE pg_has_role(current_user, n.nspowner, 'MEMBER') UNION ALL SELECT format('function %s', p.oid::regprocedure::text) FROM pg_proc p WHERE pg_has_role(current_user, p.proowner, 'MEMBER') UNION ALL SELECT format('type %I.%I', n.nspname, t.typname) FROM pg_type t JOIN pg_namespace n ON n.oid = t.typnamespace WHERE t.typrelid = 0 AND t.typcategory <> 'A' AND pg_has_role(current_user, t.typowner, 'MEMBER') UNION ALL SELECT format('database %I', d.datname) FROM pg_database d WHERE pg_has_role(current_user, d.datdba, 'MEMBER') UNION ALL SELECT format('large object %s', l.oid) FROM pg_largeobject_metadata l WHERE pg_has_role(current_user, l.lomowner, 'MEMBER') LIMIT 5` | No row. |

The advice checks never change the state. Each one that fails writes the log line `source.advice` one time for each change (14.7). The line holds the check and the first names. The operator closes them with the SQL of 8a.13.

| Check | Statement | The advice |
|---|---|---|
| A1 | `SELECT l.lanname FROM pg_language l WHERE l.laninline <> 0 AND has_language_privilege(current_user, l.oid, 'USAGE')` | The role can run `DO` blocks. Revoke `USAGE` on the language. |
| A2 | `SELECT 'temp' WHERE has_database_privilege(current_user, current_database(), 'TEMPORARY')` | The role can make temporary tables, if a session is read-write. |
| A3 | `SELECT p.oid::regprocedure::text FROM pg_proc p WHERE p.pronamespace = 'pg_catalog'::regnamespace AND (p.proname IN ('pg_sleep', 'pg_sleep_for', 'pg_sleep_until', 'pg_notify') OR p.proname LIKE 'pg\_advisory\_%' OR p.proname LIKE 'pg\_try\_advisory\_%' OR p.proname LIKE 'query\_to\_xml%' OR p.proname LIKE 'cursor\_to\_xml%') AND has_function_privilege(current_user, p.oid, 'EXECUTE') LIMIT 5` | The role can call a function that the grammar refuses. Revoke `EXECUTE` from `PUBLIC`. |
| A4 | `SELECT current_setting('temp_file_limit')` | The value is `-1`: a query can fill the disk with temporary files. Set `temp_file_limit` for the role. |
| A5 | The value `rolsuper` of R1 | The role is a superuser. A flaw in a query of Hune gives each right on the server. Use a role with `SELECT` grants only. A5 is the only advice for a superuser. |

| State | When |
|---|---|
| `unknown` | Before the first result of the probe. |
| `up` | The probe succeeded and each mandatory check passed. |
| `misconfigured` | A mandatory check failed; the server is below version 15 (8a.14); the login failed; the certificate check failed; the server refused a startup parameter; a statement of the probe failed with another error than the class 08, 57P01 to 57P03 and 53300. A probe fault never leaves this state. |
| `down` | The probe failed for another reason, or a query got `source_unavailable` after the last good probe. |

- A query on an `unknown` source waits for the first probe, within `queue_wait`. One probe runs at a time.
- A query on a `misconfigured` source fails at once with `502 source_misconfigured`. Hune sends nothing to the server until a probe passes. A probe that has a fault, for example a timeout, does not pass: the state stays `misconfigured`. The pool closes its idle connections at the change. A connection that is in use at the change is closed when its query ends.
- A query on a source that has passed no probe since the start, or since its last `misconfigured` state, sends nothing to the server. It gets `503 source_unavailable`. This is the case of a source whose first probe met a fault.
- A query on a `down` source that has passed a probe still goes to the server. A success sets the state `up`. A query never changes a `misconfigured` state: only a probe that passes does.
- A change of state writes the log line `source.up`, `source.down` or `source.misconfigured` and sets the metric `hune_source_up` (14.7, 14.8). The line `source.misconfigured` has the check, for example `R4`, and the first names in the field `reason`. The message of the error to the viewer has none of them (8a.8). The state of a source never changes the readiness.
- A version below the oldest supported release (8a.14) fails the check R0: the state is `misconfigured`, and the reason names the version.

### 8a.13 Account contract

The role of the source is the real security boundary of this kind. This paragraph is the only contract of the role, and 12.19 refers to it. The role MUST have:

- a dedicated login role, which is not the role of the store (13.14, C12);
- none of the attributes `CREATEROLE`, `CREATEDB`, `REPLICATION` and `BYPASSRLS` (R1), unless the role is a superuser. A superuser passes R1 and skips R2 to R9. The probe then gives the advice A5. This is a known risk: only the grammar and the read-only session then keep a query from a write;
- no membership, direct or indirect, in a role whose name starts with `pg_`, and none in a role with one of these attributes (R2). This excludes `pg_read_server_files`, `pg_write_server_files`, `pg_execute_server_program`, `pg_signal_backend` and the other predefined roles. A membership in a plain role is possible. The checks R3 to R8 then apply to this role too, with or without `INHERIT`;
- no `CREATE` privilege on the database or on a schema (R3);
- no `INSERT`, `UPDATE`, `DELETE`, `TRUNCATE`, `REFERENCES` or `TRIGGER` privilege on a table, a view or a foreign table (R4);
- no `UPDATE` privilege on a sequence (R5), and no column privilege `INSERT`, `UPDATE` or `REFERENCES` (R6);
- `SELECT` grants only, on the schemas that the dashboards read;
- no `EXECUTE` privilege on a function of the extension `dblink`;
- no `EXECUTE` privilege on a function that R7 names. These are the file functions, the administration functions, `pg_cancel_backend`, `pg_terminate_backend`, `pg_logical_emit_message`, `ts_stat`, `ts_rewrite`, `crosstab*`, `connectby` and `xpath_table`. A grant to `PUBLIC` is a grant to the role. The best way is not to install `dblink` and the contrib modules in this database;
- no `USAGE` privilege on a foreign data wrapper or a foreign server (R8);
- no object that the role owns, and none that a role of its memberships owns: no table, schema, function, type, database or large object (R9).

The role SHOULD also have the settings below. They are the closure of the advice A1 to A4. The `CONNECTION LIMIT` is `max_concurrent` plus 2 or more (8a.9). The SQL below is an example:

```sql
CREATE ROLE hune_ro LOGIN
    PASSWORD '<the password of the secret store>'
    NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS
    CONNECTION LIMIT 18;

ALTER ROLE hune_ro SET default_transaction_read_only = on;
ALTER ROLE hune_ro SET statement_timeout = '60s';
ALTER ROLE hune_ro SET idle_in_transaction_session_timeout = '15s';
ALTER ROLE hune_ro SET temp_file_limit = '1GB';
ALTER ROLE hune_ro SET jit = off;

GRANT CONNECT ON DATABASE analytics TO hune_ro;
GRANT USAGE ON SCHEMA metrics TO hune_ro;
GRANT SELECT ON ALL TABLES IN SCHEMA metrics TO hune_ro;
ALTER DEFAULT PRIVILEGES FOR ROLE metrics_owner IN SCHEMA metrics GRANT SELECT ON TABLES TO hune_ro;

REVOKE CREATE ON SCHEMA public FROM PUBLIC;
REVOKE USAGE ON LANGUAGE plpgsql FROM PUBLIC;
```

Only a superuser can set `temp_file_limit`, so the role cannot lift it. The other `ALTER ROLE` lines give defaults that the role can change. The last line makes `DO` blocks impossible for a role that has no direct `USAGE` grant. It does not change the functions that already use the language.

The role MUST NOT run five functions: `pg_terminate_backend`, `pg_cancel_backend`, `pg_logical_emit_message`, `ts_stat` and `ts_rewrite`. The probe refuses a role that can run one of them (R7). `PUBLIC` can run all five by default.

The statement below writes the commands that close them, with the other refused functions. The operator MUST run its output as the owner in each database that Hune reads. The function `set_config` is not in the list, because `pg_dump` needs it:

```sql
SELECT format('REVOKE EXECUTE ON FUNCTION %s FROM PUBLIC;', p.oid::regprocedure)
FROM pg_proc p
WHERE p.pronamespace = 'pg_catalog'::regnamespace
  AND (p.proname IN ('pg_sleep', 'pg_sleep_for', 'pg_sleep_until', 'pg_cancel_backend',
                     'pg_terminate_backend', 'pg_notify', 'pg_logical_emit_message', 'ts_stat', 'ts_rewrite')
       OR p.proname LIKE 'pg\_advisory\_%' OR p.proname LIKE 'pg\_try\_advisory\_%'
       OR p.proname LIKE 'query\_to\_xml%' OR p.proname LIKE 'cursor\_to\_xml%');
```

A new function with the same name in another schema, for example `crosstab` of `tablefunc`, is not in this list. The probe finds it (R7). The operator revokes it by name.

The operator SHOULD point the source at a read replica when the data permits it. A replica refuses each write, whatever the role holds.

The block of the configuration names this role (13.12a). The user name comes from exactly one of `user`, `user_env` and `user_file`. The password comes from exactly one of `password_env` and `password_file`, never from the file:

```hcl
postgres "metrics" {
  user          = "hune_ro"                           # or user_env, or user_file
  password_file = "/run/secrets/postgres-metrics/password"   # or password_env
  database      = "analytics"
  search_path   = "metrics"
}
```

The example shows only the keys of the account. Section 13 gives the complete block (13.12a).

The table gives each hazard, what the client does, and what closes it on the server. The client column is a defence in depth. The last column is the boundary.

| Hazard | The client | The server |
|---|---|---|
| Write of data (`INSERT`, `UPDATE`, `DELETE`, `MERGE`, `TRUNCATE`, `COPY FROM`) | First word, refused words (7.25); `default_transaction_read_only`; `BEGIN READ ONLY` | `SELECT` grants only (R4 to R6) |
| Change of the schema (`CREATE`, `ALTER`, `DROP`) | First word; read-only transaction | No `CREATE` privilege (R3); the role owns no object (R9) |
| Code on the server (`DO`, `CALL`, `CREATE FUNCTION`, `COPY PROGRAM`) | First word | No attribute and no membership of R1, R2, no `USAGE` on a language with `DO` (A1) |
| Files of the server (`COPY` to a file, `pg_read_file`, `lo_import`, `pg_ls_dir`) | First word; refused functions | No membership of `pg_read_server_files` and `pg_write_server_files` (R2); no `EXECUTE` (R7) |
| Another server (`dblink`, a foreign table, `COPY PROGRAM`) | Refused functions | No `dblink` function (R7); no `USAGE` on a wrapper or a server (R8). A foreign table that the role can read is the choice of the administrator. |
| Time (`pg_sleep`, a heavy query) | Refused functions; deadline; cancel request | `statement_timeout` (A3 for `pg_sleep`). The client cannot make heavy SQL impossible. |
| SQL text in a string (`ts_stat`, `ts_rewrite`, `crosstab`, `connectby`, `xpath_table`) | Refused functions | `EXECUTE` revoked (R7). The functions run the text with the rights of the role, so a refused function can hide inside. |
| Writes to the log of the server, also in a read-only transaction (`pg_logical_emit_message`) | Refused function | `EXECUTE` revoked (R7) |
| Memory and disk of the server | Cap on rows and bytes | `temp_file_limit`, `work_mem` (A4) |
| Session state (`SET`, `set_config`, `RESET`) | First word; refused function; `DISCARD ALL` after each query; setup check | The parameters that only a superuser can set are not changeable by the role. A superuser role can change them, and the advice A5 shows it. |
| Signals to other sessions (`pg_cancel_backend`, `pg_terminate_backend`) | Refused functions | No membership of `pg_signal_backend` (R2). The sessions of the same role need no right, and `PUBLIC` can run both functions: `EXECUTE` revoked (R7). |
| Locks and notifications (`LOCK`, `FOR UPDATE`, `pg_advisory_lock`, `NOTIFY`, `pg_notify`) | First word; refused words and functions; read-only transaction | `EXECUTE` revoked (A3) |
| Capacity of connections | `max_concurrent`, admission | `CONNECTION LIMIT` of the role |

The test of 16.9a logs in as `hune_ro` with a plain client, without the startup parameters of 8a.4, and checks the role alone. In a transaction opened with `BEGIN READ WRITE`, each statement below MUST fail with the SQLSTATE that the comment gives:

```sql
INSERT INTO metrics.node_load DEFAULT VALUES;     -- 42501
UPDATE metrics.node_load SET load = 0;            -- 42501
DELETE FROM metrics.node_load;                    -- 42501
TRUNCATE metrics.node_load;                       -- 42501
CREATE TABLE metrics.x (a int);                   -- 42501
CREATE EXTENSION dblink;                          -- 42501
COPY metrics.node_load TO PROGRAM 'id';           -- 42501
SELECT pg_read_file('/etc/passwd');               -- 42501
SELECT lo_import('/etc/passwd');                  -- 42501
DO $$ BEGIN NULL; END $$;                         -- 42501 after the revoke of A1
SELECT pg_terminate_backend(:other_pid);          -- 42501 after the revoke of R7, also for a session of the same role
SELECT pg_logical_emit_message(false, 'p', 'x');  -- 42501 after the revoke of R7
SELECT * FROM ts_stat('SELECT 1::text::tsvector'); -- 42501 after the revoke of R7
```

The same test runs the probe against this role and expects the state `up`. It then runs the probe against the deviant roles, one for each check, and expects `misconfigured`. Three of the deviant roles are special. One role can run a function of R7 only through `PUBLIC`. One role is a member without `INHERIT` of a plain role that can write. One role owns a table.

### 8a.14 Supported PostgreSQL versions

- Hune supports PostgreSQL 15 to 18, the versions of the store (5.31). The CI tests the oldest and the newest of them (16.9a).
- The probe refuses a server below version 15. The check R0 fails and the source is `misconfigured`. The check runs before the other checks, at the setup of each connection. A server before 14 also refuses the startup parameter `client_connection_check_interval`.
- The client uses no feature of one version only. The `transaction_timeout` setting of PostgreSQL 17 is not used, because the client deadline gives the same bound on each version.
- A server on a platform that does not support `client_connection_check_interval` refuses the startup value. Its source is `misconfigured`.

### 8a.15 Known limits

- Hune reads the messages of the server through a size limit. A message that is longer than `max_result_bytes` plus 1 MiB fails the stream at its header, before Hune reads the body. The query gets `422 query_limit`, and Hune closes the connection. PostgreSQL permits a field of 1 GiB, so without this limit one row costs 1 GiB.
- A row that is smaller than this limit but larger than `max_result_bytes` is read in full before Hune checks the count. The memory budget holds `2 x max_result_bytes` for each query, and this row costs 1 MiB more at most. The author limits the columns, for example with `left(col, 1000)`. The cap on rows and bytes stops the second row.
- `statement_timeout` starts again at each message of the protocol. The client deadline limits the whole query (8a.7).
- A function that the role can execute and that an administrator wrote is trusted. A `SECURITY DEFINER` function of a superuser is outside this model.
- A foreign table that the role can read can make the database server connect to another server. Hune cannot see it.
- Hune sets one role for all viewers. It filters no row by subject (12.18). Row-level security cannot tell the viewers apart.
- A PostgreSQL error message can hold a value of the data, for example a message about a bad input text. The page shows the first line of the message (6.7). The log never holds it (12.15).
- A standby can stop a long query with the SQLSTATE 40001 (a conflict with recovery). The next refresh runs the query again.

## 8b. MongoDB data source

### 8b.1 Scope and status

The kind `mongodb` is the third kind of data source. It follows the steps of 8.14. This section gives the client, the limits, the probe and the account of the kind. Section 7 gives its query language (7.27 to 7.36) and its frame types (7.16c, 7.16d). Section 13 gives its keys (13.12b).

- The document format does not change. A panel or a variable of a MongoDB source has the same member `data.query` or `query` as the other kinds (4.15). The member `source` holds the id of a `mongodb` block. There is no new `format_version` (4.42).
- A MongoDB source reads data. It never writes data and never runs code on the server. It never opens a connection to a host that the URI of the block does not list (8b.4).
- This section is the design for the milestone MMG (18.10b). The security choices of this section are open questions (19.33). Each open question has the default that this section states.
- The code uses the official driver `mongodb` only behind a narrow interface (8b.16). The crates are `mongodb` 3.10.0 and `bson` 3.1.0.

### 8b.2 Declaration and code

Each source is a labelled block `mongodb "<id>" { ... }` of the configuration (13.12b). The file has 1 to 64 source blocks in all, of each kind of 8.2. An id is unique across the kinds (13.14, C11). The id is the value of the member `source` in a document and the ProcurAuth node `source:<id>` (11.15).

The code follows the rules of 8.1 and 8.14:

- The crate `hune-source` gets the variant `AnySource::Mongo(MongoSource)`, the variant `PreparedQuery::MongoQuery { command }` and the value `SourceKind::MongoDb`. The enum stays an enum, with no `dyn` (R8).
- The crate `hune-core` gets the query language (7.27 to 7.36), the value model of 8b.16 and the frame types of 7.16c and 7.16d. It does no I/O and it uses no MongoDB crate.
- The crate `hune-source` holds the interface `MongoClient` (8b.16). It also holds the logic of the source: the steps of 8b.5, the limits, the error map, the probe and the pool. This logic is generic over the interface. It uses no MongoDB crate.
- The driver is in one module, `crates/hune-source/src/mongo/driver.rs`, behind the cargo feature `mongo-driver`. This module is the only file that names the crates `mongodb` and `bson`. A build with `--no-default-features` has no driver. It refuses a `mongodb` block at start with the error `mongodb "<id>": this build has no MongoDB driver`. The unit tests use a fake client.
- The crate `mongodb` is a local copy of the release 3.10.0 in `vendor/mongodb`. The root `Cargo.toml` and `fuzz/Cargo.toml` select it with `[patch.crates-io]`. The copy reads no environment variable. It also does not read the file `/.dockerenv`. The original reads them to fill the metadata of `hello` (8b.15). Each edit holds a comment `// hune:`.
- The file `vendor/mongodb.patch` holds the edits as a readable diff against the original. The file `vendor/mongodb.lock.json` holds the checksum of the original crate and the SHA-256 of each file. The command `tools/check-vendor-lock.sh --mongodb` finds a changed file, a file that is not in the lock and a patch that does not match (16.18).
- The crate `hune` has the cargo feature `mongo-driver`, and it is on by default. It turns on the feature `mongo-driver` of `hune-source`. The release build has the driver.
- The trait `DataSource` has no method that writes data. The interface has no function that sends a command document of a caller (8b.5).

### 8b.3 The security model

The read-only rule holds on three sides. The user cannot write. The connection sends only read commands. The text of the query can only be a read. The table gives the ten rules. Each rule has a test in 16.9b.

| # | Rule | Where |
|---|---|---|
| 1 | The configuration is closed and strict. One connection string gives the connection, and the parser of the driver reads it at start. A URI that holds a secret comes only from `uri_env` or `uri_file`. No environment variable has an effect. | 13.2, 13.5, 13.12b, 8b.4 |
| 2 | The user is read-only by construction: the built-in role `read` on the named databases and no other role. The probe reads the roles and the privileges with `connectionStatus` and refuses a user that can do more. | 8b.12, 8b.13 |
| 3 | The connection sends only the commands of the closed list of 8b.5. The interface has no method that writes, and no method that takes a command from a caller. A wire guard refuses each write key before the encode. | 8b.5, 8b.16 |
| 4 | The read preference of the block applies to each command. The read concern is `local`. No write concern exists. The URI cannot change them: Hune refuses each option of the URI that does (8b.4). | 8b.4, 8b.5 |
| 5 | The query is a validated JSON tree: a closed allowlist of stages and operators, and a refused list that includes each write, each JavaScript form and each other server. | 7.28 to 7.33 |
| 6 | A value of a variable becomes a typed leaf of the tree. It never becomes a key, an operator, a field path or a collection name. | 7.34, 7.35 |
| 7 | The result has a hard cap on rows and on bytes, and the query has a time limit on the server and a deadline of the client with a kill of the cursor. | 8b.6, 8b.7 |
| 8 | No code runs on the server and no other server is reached, as far as a client can make sure. The role and the server settings close the rest. | 7.32, 8b.13, 8b.15 |
| 9 | The link uses TLS as the URI says, by `rustls`. With `tlsCAFile`, its certificates are the only trust roots, and the driver checks the certificate and the host name. `tlsInsecure` turns the check off and gives the warning W14 at each start. The login is the mechanism of the URI, and the driver never chooses PLAIN. No SRV lookup exists in this build. | 8b.4, 13.15 |
| 10 | No query text, value, row or secret goes to a log, a metric or a span. A log line holds the server error code and the SHA-256 of the expanded query only. | 12.15 |

### 8b.4 Connection and session

The key `uri` of the block holds one MongoDB connection string (13.12b). The URI gives the hosts, TLS and the login. Hune adds the options of the table "The options that Hune sets" below.

- Hune reads the URI from the file, from the variable of `uri_env`, or from the file of `uri_file` (13.5). It reads no other environment variable, no `mongorc` file and no other connection string.
- At start, the parser of the driver reads the URI into typed options (the function `ClientOptions::parse` of the crate `mongodb`). An invalid URI, an option that the driver does not know, and two options that contradict each other stop the start. The error gives the message of the driver and the URI with its secret parts hidden (13.13, 13.20).
- Hune never changes a value of the URI, never ignores an option and never builds a connection string. It refuses each option of the table below that changes a rule of Hune.
- The scheme is `mongodb`. The scheme `mongodb+srv` stops the start, because this build has no resolver of DNS SRV records. Hune makes no SRV lookup and no TXT lookup (19.33).
- The URI has no `@` after its first `?`. The driver ends the user information at the first `?`. A password with an unencoded `?` would then show a part of itself in a message of the driver. Write `%3F` for a `?` and `%40` for an `@`. The driver decodes `%40` in an option value, so an `@` in a path of an option needs it too.
- The hosts are the hosts of the URI. With `directConnection=true`, the connection goes to the one host, and the driver makes no discovery. With `replicaSet`, the driver connects only to the members of that set.
- The hosts of a replica set SHOULD be all its members, because the driver connects to each member that the set announces. The probe refuses a set that announces a host that the URI does not list (8b.12, check M4).
- With `loadBalanced=true`, the one host is a load balancer in front of `mongos` servers.
- TLS comes from the options `tls`, `ssl`, `tlsCAFile`, `tlsCertificateKeyFile`, `tlsInsecure` and `tlsAllowInvalidCertificates`. The driver uses TLS 1.2 or TLS 1.3 by `rustls`, and it checks the certificate and the host name of each address.
- With `tlsCAFile`, the certificates of the file are the only trust roots. With TLS and no `tlsCAFile`, the trust roots are the Mozilla list that the build holds (the crate `webpki-roots`). The driver never reads a certificate store of the system.
- `rustls` reads a host name only in the subjectAltName of a certificate. A certificate that has the host name only in its Common Name thus fails the name check. The probe then gives `misconfigured` with the reason of the certificate (8b.12).
- `tlsInsecure=true` or `tlsAllowInvalidCertificates=true` turns off the check of the certificate and of the host name. Hune accepts it, and it writes the warning W14 at each start (13.15). This build has no option `tlsAllowInvalidHostnames`: the driver refuses it.
- A URI with no option of TLS, or with `tls=false`, gives a link with no TLS. Hune cannot refuse a weak method then. Section 13 gives the warning W9 for a host that is not a loopback address.
- `tlsCertificateKeyFile` names one PEM file with the client certificate, its chain and the private key. The driver sends the certificate in the TLS handshake. The key has no password: this build has no option `tlsCertificateKeyFilePassword`.
- The start reads the files of `tlsCAFile` and `tlsCertificateKeyFile` and checks them (13.13). The driver reads them again for each new client. A file that no longer holds the bytes of the start is refused. Thus the trust and the identity of the link never change in silence.
- The login is the mechanism of `authMechanism`: SCRAM-SHA-256, SCRAM-SHA-1, MONGODB-X509 or PLAIN. With a user name and no `authMechanism`, the driver asks the server for its mechanisms and uses SCRAM-SHA-256 or SCRAM-SHA-1.
- The driver never uses PLAIN when the URI does not name it, so a server cannot make it send a password in clear text. PLAIN sends the password in clear text inside the link: use it only with TLS.
- MONGODB-X509 uses the client certificate of `tlsCertificateKeyFile`. The server reads the user from the subject of the certificate, in the database `$external`. The URI then has no user name. The driver of this build sends a name in a member that the server refuses, so the start refuses a name (13.13).
- The URI MUST give a login: a user name, or `authMechanism=MONGODB-X509` (13.13). The account of the login follows 8b.13.
- The database of the login is the value of `authSource`. With no `authSource`, the driver uses its default. For SCRAM, the default is the database of the path of the URI, else `admin`. For MONGODB-X509, it is `$external`. For PLAIN, it is the database of the path, else `$external`.
- The database of the path of the URI has no other effect. Each command of Hune names its own database (8b.5), so the path never chooses the database of a query.
- The connection setup, TLS and the login must end within `connect_timeout`. This value is also the server selection timeout. Past it, the query gives `503 source_unavailable`.
- TCP keepalive is on.

The options of the URI. The driver reads the name of an option with no regard to case, and Hune does the same. Both change the name to lower case with the rules of Unicode.

| Option of the URI | What Hune does |
|---|---|
| The user name and the password before `@` | The login of 8b.13. A password is a secret: the URI then comes only from `uri_env` or `uri_file` (13.13). |
| `authMechanism` | SCRAM-SHA-256, SCRAM-SHA-1, MONGODB-X509 and PLAIN are accepted. MONGODB-OIDC stops the start: the driver reads a token from a file or a host that the configuration does not name. MONGODB-CR stops the start: no supported server has it. The driver of this build refuses GSSAPI and MONGODB-AWS. |
| `authSource` | Accepted. It is the database of the user (check M1). |
| `authMechanismProperties` | Refused. No accepted mechanism uses it. |
| `tls`, `ssl` | Accepted. With no TLS, the warning W9. |
| `tlsCAFile`, `tlsCertificateKeyFile` | Accepted. The path is absolute, and the start checks the file (13.13). |
| `tlsInsecure`, `tlsAllowInvalidCertificates` | Accepted. The value `true` gives the warning W14 at each start. |
| `directConnection`, `replicaSet`, `loadBalanced` | Accepted. They give the topology (8b.9). |
| `connectTimeoutMS`, `serverSelectionTimeoutMS` | Accepted with the value of `connect_timeout` only (C26). Hune sets both to `connect_timeout`. |
| `heartbeatFrequencyMS`, `localThresholdMS`, `maxConnecting`, `serverMonitoringMode` | Accepted. They change only the monitor of the members, the choice of a member and the start of new connections. |
| `appName` | Refused. Hune sets `hune` (8b.11). |
| `readPreference`, `readPreferenceTags`, `maxStalenessSeconds` | Refused. The key `read_preference` sets the read preference of each command (8b.5). |
| `readConcernLevel` | Refused. Each command has the read concern `local` (8b.5). |
| `w`, `wTimeoutMS`, `journal` | Refused. Hune sends no write, so a write concern has no effect. |
| `retryReads`, `retryWrites`, `maxAdaptiveRetries`, `enableOverloadRetargeting` | Refused. A query never gets a retry (8b.5). |
| `maxPoolSize`, `minPoolSize`, `maxIdleTimeMS` | Refused. The pool of 8b.9 follows `max_concurrent`. |
| `waitQueueTimeoutMS`, `uuidRepresentation` | Refused. The driver keeps the value and never uses it. The key `queue_wait` bounds the wait for a place (8b.10). |
| `socketTimeoutMS` | The driver refuses it. |
| `tlsAllowInvalidHostnames`, `tlsCertificateKeyFilePassword`, `compressors`, `zlibCompressionLevel`, `proxyHost`, `proxyPort`, `proxyUsername`, `proxyPassword` | The driver of this build refuses them: their features are off (8b.2). A value of `tlsCertificateKeyFilePassword` or `proxyPassword` in the file stops the start first, as a secret in clear text (13.13). |
| `srvMaxHosts`, `srvServiceName` | The driver refuses them with the scheme `mongodb`. |
| Another name | The driver refuses it. |

The options that Hune sets. The URI cannot set them, except the two timeouts with the same value.

| Option of the driver | Value |
|---|---|
| `appName` | `hune` (8b.11) |
| `retryReads`, `retryWrites` | `false` |
| The adaptive retries of the driver | 0 |
| `maxPoolSize`, `minPoolSize`, `maxIdleTimeMS` | `max_concurrent` + 1, 0 and 60 s (8b.9) |
| `connectTimeoutMS`, `serverSelectionTimeoutMS` | `connect_timeout` |
| The read preference | The key `read_preference`, on each command (8b.5) |
| The read concern | `local`, in each command (8b.5) |

The driver uses no compression and no proxy. The features of the crate for SRV, compression, a proxy, a password of a key file and a system store of CA certificates are off. The code for them is not in the build.

### 8b.5 The commands

The driver sends commands of two kinds. The driver sends the first kind to do its work of connection, and Hune never builds them. The second kind is built by Hune from the query (7.29). No other command exists in the code. Each command has an entry in this closed table. A test with a proxy that logs each command checks it (MS09).

| Command | Sent by | Use |
|---|---|---|
| `hello`, `isMaster` | The driver | The handshake and the monitor of each member. |
| `saslStart`, `saslContinue` | The driver | The login with SCRAM-SHA-256. |
| `buildInfo` | Hune | The version, in the probe. |
| `connectionStatus` with `showPrivileges: true` | Hune | The roles and the privileges of the user, in the probe. |
| `listCollections` with `nameOnly: true` and `authorizedCollections: true` | Hune | The advice of 8b.12. |
| `aggregate` | Hune | A query of the member `aggregate`. |
| `find` | Hune | A query of the member `find`. |
| `getMore` | The driver, for Hune | The next batch of a cursor. It has `collection`, `batchSize` and `comment`, and no `maxTimeMS`: a server refuses this member for a cursor that is not tailable. |
| `killCursors` | Hune | The stop of a cursor (8b.7). |
| `endSessions` | The driver | The end of the session of a query. |

The command `aggregate` has these members, in this order. The `<..>` parts come from the query and from the limits.

```json
{ "aggregate": "<collection>", "pipeline": [ <stages>, { "$limit": <R + 1> } ],
  "cursor": { "batchSize": <min(1000, R + 1)> }, "allowDiskUse": false, "maxTimeMS": <ms>,
  "comment": { <attribution> }, "readConcern": { "level": "local" }, "$db": "<database>",
  "$readPreference": { "mode": "<read_preference>" } }
```

The command `find` has `filter`, `projection`, `sort`, `skip`, `limit` (the lower of the query limit and `R + 1`), `batchSize`, `allowDiskUse: false`, `maxTimeMS`, `comment`, `readConcern`, `$db` and `$readPreference`. The driver adds the session and the cluster time members.

- Hune sends no `insert`, `update`, `delete`, `findAndModify`, `create`, `drop`, `createIndexes`, `createUser`, `eval`, `mapReduce`, `distinct`, `count`, `explain`, `currentOp`, `killOp`, `serverStatus` or `getParameter`. The interface of 8b.16 has no method that can build one.
- The driver function `run_command` takes a command from a document. One module uses it, and it takes a value of the closed enum of 8b.16. A policy check searches the sources for it (16.18).
- The wire guard is a function of the driver module. It runs on each `ReadRequest` before the encode, and it walks the whole value tree.
  - It refuses a request that holds one of the keys `$out`, `$merge`, `$function`, `$accumulator`, `$where` and `$code` at any depth.
  - It also refuses a database or a collection that the lists of the block do not hold. The lists are arguments of the function.
  - It does not depend on the grammar of 7.31, so a fault of the grammar cannot send a write.
  - A refusal is an internal error: the server logs it and answers `500 internal_error`.
- A query never gets a retry after Hune sent it. The driver option `retryReads` is `false`.
- A reused connection can fail before the first byte of the command goes out. Hune then opens a new connection and starts again one time. After that, it never sends a command again. The driver module does this retry. The source logic never sends a command again.
- The text of an author is never a member name of the command. It is a value in the pipeline, after the validation of 7.35.

The steps of one query:

1. It passes the admission of 8.8 (8b.10).
2. It takes a connection from the pool (8b.9).
3. It starts the deadline of 8b.7.
4. It sends `aggregate` or `find`. The first reply holds the first batch and a cursor id.
5. It sends `getMore` until the cursor id is 0, or until a cap stops the query (8b.6).
6. It converts each document to the Hune value model as the batch arrives (8b.16), and it updates the counts of 8b.6.
7. At the end of the cursor, it makes the frame (7.16, 7.16c) and ends the session.
8. It releases the permits.

### 8b.6 The answer and the limits

| Limit | Rule | Result |
|---|---|---|
| Rows | The effective `max_result_rows` (7.2, step 13), named `R`. Hune adds the stage `$limit` of `R + 1`, so the server stops after one extra row. The extra row is the overflow. | `422 query_limit` with `limit` = `max_result_rows` and `value` = the effective rows. With `rows_from_ceiling`, `403 ceiling_exceeded` (8b.8). |
| Bytes | The key `max_result_bytes`. Hune counts for each value the length in bytes of its compact JSON text (7.16), plus 1. It checks the count after each document. | `422 query_limit` with `limit` = `max_result_bytes` and `value` = the key. |
| Time | 8b.7. | 8b.8. |
| Command size | The key `max_query_size`, on the BSON size of the command (7.35, step 7). | `422 sql_too_large` |
| Columns | `MAX_FRAME_COLUMNS` (256) (7.16c). | `422 query_error` |
| One document | A document is at most 16 MiB (the server limit). A reply holds at most 16 MiB of documents. | 8b.15 |

Hune never cuts a result. A result above a cap is an error, and the browser gets no row of it. When a cap stops the query, Hune kills the cursor (8b.7) and closes the connection.

One query keeps at most `max_result_bytes` of frame in memory, plus one reply of the server. The results in flight of one source take at most `max_concurrent × 2 × max_result_bytes`. The admission reserves this memory in the budget `server.max_result_memory_bytes` (8.8). 8b.15 gives the limit of one reply.

### 8b.7 Time limits and cancellation

MongoDB can apply `maxTimeMS` to the whole cursor or to each reply, by the release. Hune does not rely on one of the two. The client deadline is the bound of the whole query.

- The deadline starts at step 3 of 8b.5. It is the effective `max_execution_time` plus 5 s. At the deadline, Hune kills the cursor, drops the connection, and answers as 8b.8 says.
- The server value `maxTimeMS` is the effective `max_execution_time` in milliseconds. For a query that the first reply ends, the server stops first, with the code 50.
- A kill is the command `killCursors` with the cursor id that the first reply gave. Hune sends it on a new short connection. It needs no privilege beyond `find`, because the user owns the cursor. A lost kill is not an error, because Hune closes the connection anyway.
- One kill runs at a time for each source. The wait for the turn and the kill share the time limit `connect_timeout`.
- Hune never sends `killOp`. The user has no right for it (8b.13).
- The browser aborts a query when the time range, a variable or the page changes (9.8). Hune MUST find the close of the client connection while it waits for the server. It MUST then kill the cursor at once and close the connection.
- MongoDB does not stop a command when the client connection closes. Hune cannot kill a command whose first reply did not come. Such a command goes on until `maxTimeMS`. The query MUST leave `currentOp` within `maxTimeMS` plus 2 s after the client closes its connection. When a cursor exists, it MUST leave within 2 s. The test MS05 proves both.
- A connection that carried a cancelled or dropped query never goes back to the pool.
- At a stop, the queries in flight continue for the time of 14.13. Then Hune kills the cursors, closes the connections, and the requests get `503 server_stopping`.
- The log line of a query that the client left has the outcome `cancelled` and the status 499 (14.7).

### 8b.8 Error mapping

Hune maps an error by the code of the server, never by the message. A code is the integer member `code` of the error answer. The member `message` of `query_error` is the first line of `errmsg`, cut to 1,000 bytes (6.7).

| Code or event | Hune code | Members |
|---|---|---|
| 50 `MaxTimeMSExpired`, 262 `ExceededTimeLimit`; the client deadline (8b.7) | `504 query_timeout` | `source`, `query_id` |
| The same, when `time_from_ceiling` is true | `403 ceiling_exceeded` | `ceiling` = `max_duration`, `limit` = the effective seconds |
| The row check of 8b.6 | `422 query_limit` | `limit` = `max_result_rows`, `value` = the effective rows |
| The row check, when `rows_from_ceiling` is true | `403 ceiling_exceeded` | `ceiling` = `max_rows`, `limit` = the effective rows |
| The byte check of 8b.6 | `422 query_limit` | `limit` = `max_result_bytes`, `value` = the key |
| 292 `QueryExceededMemoryLimitNoDiskUseAllowed`, 146 `ExceededMemoryLimit` | `422 query_memory_limit` | none |
| 13 `Unauthorized` | `502 source_access_denied` | `source`, `query_id` |
| 18 `AuthenticationFailed`, 11 `UserNotFound`, 334 `MechanismUnavailable`, 31 `RoleNotFound`; a failed certificate check (8b.4); a failed probe check of 8b.12 | `502 source_misconfigured` | `source` |
| 6 `HostUnreachable`, 7 `HostNotFound`, 89 `NetworkTimeout`, 91 `ShutdownInProgress`, 133 `FailedToSatisfyReadPreference`, 189 `PrimarySteppedDown`, 202, 9001 `SocketException`, 10107 `NotWritablePrimary`, 11600, 11602, 13435, 13436; a refused, reset or timed-out connection; a server selection timeout; a TLS fault other than the certificate check | `503 source_unavailable` | `source` |
| 11601 `Interrupted`, 237 `CursorKilled`, when Hune sent the kill for a client that left | no answer: the client left (8b.7) | none |
| A value that does not decode (7.16c) | `502 source_bad_response` | `source`, `query_id` |
| A column of a type that 7.16c does not allow, a mix of types, too many columns | `422 query_error` | `source`, `mongo_code` = `null`, `query_id` |
| Any other code, for example 2 `BadValue`, 9 `FailedToParse`, 40324 `Location40324`, 168 `InvalidPipelineOperator`, 26 `NamespaceNotFound`, 43 `CursorNotFound` | `422 query_error` | `source`, `mongo_code`, `query_id` |

- A query that the client left gives no answer (8b.7). Hune knows this case only from its own kill for a client that left. A code 11601 from another cause gives `422 query_error`.
- A fault of the login or of TLS that comes before any error answer gives `503 source_unavailable`. A failed certificate check is an exception: it gives `502 source_misconfigured`.
- The messages of `source_misconfigured` and `source_unavailable` are fixed English texts, with the code when there is one. They never hold text of the server, because the log lines `source.down` and `source.misconfigured` carry them (12.15). The messages of `query_error`, `source_access_denied` and `query_memory_limit` hold the first line of `errmsg`, cut to 1,000 bytes.
- The member `limit` of `query_limit` has two values for this kind: `max_result_rows` and `max_result_bytes`.
- The members of `ceiling_exceeded` are `action`, `ceiling` and `limit` (6.8, 11.33). A ceiling of 0 gives `403 ceiling_exceeded` before Hune sends the query, as in 8.5.
- A `query_error` of a source of this kind has the member `mongo_code` and no member `clickhouse_code` and no member `sqlstate`.
- The code 168 or 40324 shows that the server does not know an operator of 7.31. It means that the server is older than the release that the operator needs (8b.14).
- `source_misconfigured` and `source_unavailable` change the state of the source (8b.12).

### 8b.9 Connection pool

- Each source has one driver client with a pool of at most `max_concurrent + 1` connections. The extra connection is for the probe. The driver also keeps one monitor connection for each member that it knows. A source thus holds up to `max_concurrent + 1 + n` connections, with `n` the number of members. The operator sets the connection limit of the server with this number in mind.
- The pool closes an idle connection after 60 s. The minimum pool size is 0.
- A new connection does the TCP connect, the TLS handshake, the handshake of the protocol and the login within `connect_timeout`.
- A connection never goes back to the pool in the cases of 8b.5 and 8b.7 that close it.
- Hune supports the topologies of the URI. These are one host with `directConnection=true`, a replica set with all its members, `mongos` hosts, and a load balancer. A proxy that changes the wire protocol is not supported. The CI tests one host and a replica set (16.9b).

### 8b.10 Admission control

The admission of 8.8 applies to each panel query, options query, annotation query and preview of a MongoDB source. It uses the keys `max_concurrent`, `queue_wait` and `max_concurrent_per_subject` of the block. A permit gives a connection, or the right to open one. The probe takes no permit. The metrics of 14.8 apply with the label `source`.

### 8b.11 Attribution

- `query_id` is a UUID version 7 for each query, as in 8.10. The frame, the error members and the log line `query.run` give it.
- The command has the member `comment`. It is a document. MongoDB shows it in the log, in `currentOp` and in the profiler. Its members have the order of 8.10 and 8a.11: `app` (`hune`), `kind` (`panel`, `options`, `annotation`, `preview`, `probe`, `alert` or `alert_dry_run`), `uid` or `folder`, `panel`, `annotation` or `variable`, `query_id`, `request_id` and `subject`. A value is a text, or an integer for `panel` and `annotation`.
- The member `ref` comes after `panel` when the request has a `ref` (6.20).
- The document has 1,024 bytes at most. When it is longer, Hune shortens `subject`. Then it drops `subject`, `request_id`, `variable`, `folder` and `uid`, in this order, until it fits.
- The driver option `appName` is `hune`.
- An operator finds the queries of Hune with `db.currentOp({"command.comment.app": "hune"})`, with a user that has the right.
- The log of Hune never holds the query text, only its SHA-256 (12.15). The hash covers the compact Relaxed Extended JSON text of the command. It leaves out the members that Hune adds: `cursor`, `allowDiskUse`, `maxTimeMS`, `comment`, `readConcern`, `$db`, `$readPreference` and the final `$limit`.

### 8b.12 Probe and state of a source

At start, and then every 30 s, Hune runs a probe on each source. The start does not wait for it, and the readiness does not depend on it (14.4). The probe uses the extra connection of the pool (8b.9) and the rules of 8b.4. The deadline of the whole probe is `connect_timeout` plus 10 s. A probe writes no `query.run` line.

The mandatory checks give the state `misconfigured` when one of them fails. `D` is the list `databases` of the block. The answer of `connectionStatus` with `showPrivileges: true` has the members `authInfo.authenticatedUsers`, `authInfo.authenticatedUserRoles` and `authInfo.authenticatedUserPrivileges`.

| Check | Source | It passes when |
|---|---|---|
| M0 | `buildInfo` and `hello` | The version is a version number. `hello` has `maxWireVersion` and `maxBsonObjectSize` of at least 16,777,216. |
| M1 | `authenticatedUsers` | One user. Its `db` is the database of the login of the URI (8b.4). When the URI gives a user name, its `user` is this name. With MONGODB-X509, the server takes the user from the subject of the client certificate: M1 then checks the `db` `$external` only. |
| M2 | `authenticatedUserRoles` | Each entry is the role `read` on a database of `D`. Each database of `D` has this role. |
| M3 | `authenticatedUserPrivileges` | Each `resource` has a `db` of `D`, and has no member `cluster` and no member `anyResource`. Each `actions` list holds only these actions: `changeStream`, `collStats`, `dbHash`, `dbStats`, `find`, `killCursors`, `listCollections`, `listIndexes`, `listSearchIndexes`, `planCacheRead`. |
| M4 | `hello` | When the URI has `replicaSet`: `setName` equals it. When `hello` has a `setName` and the URI has no `directConnection=true`: each address of `hosts`, `passives` and `arbiters` is a host of the URI. In each other case: no check. |

Check M2 refuses each other role: `readWrite`, `dbAdmin`, `userAdmin`, `root`, `readAnyDatabase`, `clusterAdmin`, `backup`, `restore` and a role of the administrator. Check M3 refuses each privilege that can write, and each cluster privilege, whatever role gives it. The `read` role of MongoDB 7.0 and 8.0 gives only the actions of the list. When a release adds an action to `read`, the action is added to this list in the same change as the CI image (8b.14).

The probe runs the checks in the order M0, M1, M2, M3, M4. The first failure gives the state and the reason, and the later checks do not run. A user that holds the role `read` and a custom role fails M2, before M3 runs. With MONGODB-X509, M2 and M3 check the roles and the privileges of the user of the certificate, as for each other login.

The advice checks never change the state. Each one that fails writes the log line `source.advice` one time for each change (14.7). The line holds the check and the first names.

| Check | Source | The advice |
|---|---|---|
| A1 | `listCollections` for each database of `D` | A collection of the key `collections` does not exist in a database. A new collection can come later, so this is advice only. |
| A2 | `listCollections` for each database of `D` | The user can read a collection that the key `collections` does not list. The list is stricter than the role. The operator can keep it so. |

The advice that no check can give is in 8b.13: the setting `security.javascriptEnabled`. The user cannot read it.

| State | When |
|---|---|
| `unknown` | Before the first result of the probe. |
| `up` | The probe succeeded and each mandatory check passed. |
| `misconfigured` | A mandatory check failed; the login failed; the certificate check failed. |
| `down` | The probe failed for another reason, or a query got `source_unavailable` after the last good probe. |

- A query on an `unknown` source waits for the first probe, within `queue_wait`. One probe runs at a time.
- A query on a `misconfigured` source fails at once with `502 source_misconfigured`. Hune sends nothing to the server until a probe succeeds. The pool closes its idle connections at the change.
- A query on a `down` source still goes to the server. A success sets the state `up`.
- A change of state writes the log line `source.up`, `source.down` or `source.misconfigured` and sets the metric `hune_source_up` (14.7, 14.8). The line `source.misconfigured` has the check, for example `M3`, and the first names in the field `reason`.
- A version below the oldest supported release (8b.14) writes the log line `source.version_unsupported` one time for each change. The queries still run.

### 8b.13 Account contract

The user of the source is the real security boundary of this kind. This paragraph is the only contract of the user, and 12.20 refers to it. The user MUST have:

- a dedicated login, which is not an administrator and not a user of another application;
- the built-in role `read` on each database of the key `databases`, and no other role (M2);
- one login of 8b.4: SCRAM-SHA-256 (the recommended mechanism), SCRAM-SHA-1, MONGODB-X509 with a client certificate, or PLAIN over TLS;
- no privilege on the resource `cluster`, and none on `anyResource` (M3);
- no write action. This excludes `insert`, `update`, `remove`, `createCollection`, `dropCollection`, `createIndex`, `createUser`, `grantRole`, `applyOps`, `internal` and `anyAction`. It also excludes each action that the list of M3 does not hold.

The server SHOULD also have these settings. Hune cannot check them, because the user has no right to read them:

- `security.authorization: enabled`. Without it, the server asks for no login, and the roles mean nothing.
- `security.javascriptEnabled: false` (the option `--noscripting`). This stops `$where`, `$function`, `$accumulator` and `mapReduce` on the server. Hune refuses them in the grammar (7.32), and this setting is the second line.
- `net.tls.mode: requireTLS`, and the protocols TLS 1.0 and TLS 1.1 disabled.
- A read replica for the reads, with `read_preference = "secondaryPreferred"` or `"secondary"`. A secondary refuses an `insert`, an `update` and a `delete`. Since MongoDB 5.0 it sends the write of `$out` and `$merge` to the primary. The role of the user is then the only defence against them.

Example commands, in `mongosh`, as the owner of the database:

```js
use admin
db.createUser({
  user: "hune_ro",
  pwd: passwordPrompt(),
  mechanisms: ["SCRAM-SHA-256"],
  roles: [ { role: "read", db: "analytics" } ]
})
```

A user of MONGODB-X509 lives in the database `$external`. Its name is the subject of the client certificate in the form of RFC 2253:

```js
db.getSiblingDB("$external").runCommand({
  createUser: "CN=hune-ro,OU=dashboards,O=example",
  roles: [ { role: "read", db: "analytics" } ]
})
```

The block of the configuration names this user in its URI (13.12b). A URI with a password is a secret, so it comes from `uri_env` or `uri_file`, never from the file:

```hcl
mongodb "events" {
  uri_file    = "/run/secrets/mongodb-events/uri"
  databases   = ["analytics"]
  collections = ["node_load", "node_events"]
}
```

The file `/run/secrets/mongodb-events/uri` holds one line:

```text
mongodb://hune_ro:<password>@hune-mongo-ro:27017/?authSource=admin&tls=true&tlsCAFile=/run/secrets/mongodb-events-ca/ca.crt
```

The example shows only the keys of the account. Section 13 gives the complete block (13.12b).

The table gives each hazard, what the client does, and what closes it on the server. The client column is a defence in depth. The last column is the boundary.

| Hazard | The client | The server |
|---|---|---|
| Write of data (`insert`, `update`, `delete`, `$out`, `$merge`) | The closed command list (8b.5); the allowlist of stages (7.31); the refused list (7.32) | The role `read` has no write action (M2, M3) |
| Change of the schema (`create`, `drop`, `createIndexes`) | The closed command list | No such action (M3) |
| Code on the server (`$where`, `$function`, `$accumulator`, `mapReduce`) | The grammar refuses each name (7.32) | `security.javascriptEnabled: false` (advice, not checked) |
| Another database or collection (`$lookup`, `$unionWith`, `$graphLookup`) | The lists `databases` and `collections` (7.33); `$graphLookup` refused | The role reads only the databases of `D` (M2, M3) |
| Another server | The hosts of the URI only, and the check M4 (8b.4, 8b.12); no SRV lookup in this build | The members come from the `hello` answer of a server that the operator controls (8b.15) |
| Time (a heavy pipeline, a regular expression) | `maxTimeMS`; the deadline; the kill of the cursor | The server limit of the user, if any |
| Memory of the server | `allowDiskUse: false`; the cap on rows and bytes | The server memory limit of a stage (code 292) |
| Work of other users (`$currentOp`, `$listSessions`) | Refused stages | No `inprog` action (M3) |
| Statistics of the server (`$collStats`, `$indexStats`) | Refused stages | The role `read` allows `collStats` and `dbStats`: they stay readable by a plain client. The data is the size and not the content. |
| Capacity of connections | `max_concurrent`; the admission | The connection limit of the server |

The test of 16.9b logs in as `hune_ro` with a plain client, without the options of 8b.4, and checks the role alone. Each statement below MUST fail with the code that the comment gives:

```js
db.getSiblingDB("analytics").node_load.insertOne({ x: 1 })          // 13
db.getSiblingDB("analytics").node_load.updateOne({}, { $set: { x: 1 } })   // 13
db.getSiblingDB("analytics").node_load.deleteMany({})                // 13
db.getSiblingDB("analytics").node_load.drop()                        // 13
db.getSiblingDB("analytics").createCollection("x")                   // 13
db.getSiblingDB("analytics").node_load.createIndex({ x: 1 })         // 13
db.getSiblingDB("admin").createUser({ user: "x", pwd: "y", roles: [] })   // 13
db.getSiblingDB("analytics").node_load.aggregate([{ $out: "x" }])    // 13
db.getSiblingDB("analytics").node_load.aggregate([{ $merge: { into: "x" } }])   // 13
db.getSiblingDB("admin").aggregate([{ $currentOp: { allUsers: true } }])   // 13
db.getSiblingDB("admin").runCommand({ serverStatus: 1 })             // 13
db.getSiblingDB("admin").runCommand({ getParameter: 1, javascriptEnabled: 1 })   // 13
db.getSiblingDB("other").stuff.find({})                              // 13
```

The same test runs the probe against this user and expects the state `up`. It then runs the probe against deviant users and expects `misconfigured`, with the name of the check in the reason. A user of another database than the database of the login has no account there. Its login fails before the check M1 runs. The check M1 stays as a second line of defence.

A user with a role other than `read` fails M2. A user that holds `read` and a custom role also fails M2, because M2 runs before M3. The check M3 has its own cases on the plain structures (MS11).

### 8b.14 Supported MongoDB versions

- Hune supports MongoDB 7.0, 8.0 and newer releases, for a standalone server and for a replica set. The CI tests the oldest and the newest of them (16.9b).
- The probe writes `source.version_unsupported` for a version below 7.0. The queries still run, and an operator that the server does not know gives `422 query_error` (8b.8).
- The client uses no feature of one release only. It sends no `serverApi` version.
- The MongoDB version of the target of the migration is not measured yet (19.34).

### 8b.15 Known limits

- The `hello` of the driver holds the metadata of the client. These are the name and version of the driver, the system, the architecture, the compiler and `appName`. It holds no value of the process environment and no name of a platform or a container. The local copy of the crate reads no variable and no file for it (8b.2). The copy never sees a FaaS platform, so the monitoring mode `auto` of the driver always selects the stream protocol. The test of 16.9b makes sure of this.
- A reply of the server can hold 16 MiB of documents. The memory budget does not count this one reply. The author limits the fields, for example with `$project`. The cap on bytes stops the query after the batch.
- MongoDB does not stop a command when the client leaves. A command that has no cursor yet goes on until `maxTimeMS` (8b.7).
- The setting `security.javascriptEnabled` cannot be read by the user. The grammar refuses each JavaScript form. A server that runs with the setting on is still safe from Hune, but a plain client of the same user can run `$where`.
- A regular expression of `$regex` or `$regexMatch` can use much CPU on the server. `maxTimeMS` and the limit of 1,024 bytes bound the cost.
- A `$lookup` and a `$group` can use much memory and time. `allowDiskUse: false` makes the server fail the stage with the code 292. `maxTimeMS` stops the time.
- The role `read` gives the actions `collStats`, `dbStats`, `listIndexes` and `listCollections`. A plain client of the same user can read these values. They give no document.
- With a replica set, the driver can open a monitor connection to a member that the primary announces before the probe sees it. The TLS options of the URI still apply. The operator lists all members in the URI.
- With `replicaSet` in the URI, the driver drops a member of another set. The source then gives a server selection timeout (`503 source_unavailable`, the state `down`), and not the reason M4.
- With `tlsInsecure`, a person in the middle of the link can read and change the queries and the results. With PLAIN, that person also reads the password (W14, T138).
- The scheme `mongodb+srv` needs a resolver of DNS SRV records. This build has none, so the start refuses the scheme (19.33).
- The read concern is `local`. On a secondary, a read can show data that a later rollback removes.
- An error message of the server can hold a value of the data. The page shows the first line of the message (6.7). The log never holds it (12.15).
- Hune sets one user for all viewers. It filters no document by subject (12.18).
- A sharded cluster through one `mongos` host in the mode `direct` works with the same rules. The CI does not test it.
- The schema of a collection can change in time. A column that holds two types that 7.16c does not mix gives `422 query_error` (7.16c).

### 8b.16 The client interface

The interface is the only way from the logic of the source to a MongoDB server. It has a small set of operations, each one a read of 8b.5. It has no function that writes and no function that takes a command document. The code of the logic is generic over the interface. The driver implements it (8b.2). The unit tests implement it with a fake client that returns scripted batches, errors and delays.

```rust
/// A value of the Hune model. The driver module converts a BSON value to this type, one document
/// at a time. The crate `hune-core` has this type and needs no MongoDB crate.
pub enum MongoValue {
    Null, Bool(bool), Int32(i32), Int64(i64), Double(f64), Decimal128(Decimal128Text),
    String(String), DateMs(i64), ObjectId([u8; 12]), Uuid([u8; 16]),
    Array(Vec<MongoValue>), Document(Vec<(String, MongoValue)>),
    Other(OtherBsonType),   // Binary (not subtype 4), Regex, Timestamp, Code, Symbol, MinKey, MaxKey, DbPointer, Undefined
}

/// One read that Hune can send. The enum is closed: no other command exists.
pub enum ReadOp {
    Aggregate { collection: String, pipeline: Vec<MongoValue> },
    Find { collection: String, filter: MongoValue, projection: Option<MongoValue>,
           sort: Option<MongoValue>, skip: u64, limit: u64 },
}

pub struct ReadRequest {
    pub database: String, pub op: ReadOp, pub batch_size: u32, pub max_time_ms: u64,
    pub read_preference: ReadPreference, pub comment: MongoValue,
}

pub struct Batch { pub docs: Vec<Vec<(String, MongoValue)>>, pub cursor: Option<CursorHandle>, pub reply_bytes: u64 }

/// The narrow client of a MongoDB source (8b.5). No method writes data.
pub trait MongoClient: Send + Sync {
    /// Connects, checks TLS and logs in with the login of the URI (8b.4).
    fn connect(options: ConnectOptions) -> impl Future<Output = Result<Self, MongoError>> + Send where Self: Sized;
    /// `hello` and `buildInfo` (8b.12, M0 and M4).
    fn server_info(&self) -> impl Future<Output = Result<ServerInfo, MongoError>> + Send;
    /// `connectionStatus` with `showPrivileges: true` (8b.12, M1 to M3).
    fn connection_status(&self) -> impl Future<Output = Result<AuthInfo, MongoError>> + Send;
    /// `listCollections`, names only (8b.12, A1 and A2).
    fn list_collections(&self, database: &str) -> impl Future<Output = Result<Vec<String>, MongoError>> + Send;
    /// `aggregate` or `find`, with `maxTimeMS`, after the wire guard (8b.5). Gives the first batch.
    fn read(&self, request: ReadRequest) -> impl Future<Output = Result<Batch, MongoError>> + Send;
    /// `getMore` for a cursor that `read` gave.
    fn get_more(&self, cursor: &mut CursorHandle) -> impl Future<Output = Result<Batch, MongoError>> + Send;
    /// `killCursors` for a cursor (8b.7). It never fails the query.
    fn kill_cursor(&self, cursor: CursorHandle) -> impl Future<Output = ()> + Send;
    /// Ends the session of a query (`endSessions`) and closes the link of the query.
    fn finish(&self, cursor: Option<CursorHandle>) -> impl Future<Output = ()> + Send;
}
```

- `MongoError` carries the server code, the code name, the first line of the message and a class: `Server`, `Network`, `Tls`, `Auth`, `Timeout`, `Decode` or `Guard`. The error map of 8b.8 reads the code and the class.
- The interface is the whole surface that the driver module has to give. The code of 8b.5 to 8b.12 has no other call to the network.
- The value model has a constructor from Extended JSON v2 text, for the golden vectors of 16.9b and the unit tests. The fake client reads its batches from such text.
- The probe of 8b.12 reads `ServerInfo` and `AuthInfo`, two plain structures. The role checks M0 to M4 are pure functions of these structures, so a unit test covers them with no server.
- The driver module parses the URI of `ConnectOptions` with the parser of the start. Then it adds the options that Hune sets (8b.4). It sets nothing that 8b.4 does not name.

## 8c. Kafka data source

### 8c.1 Scope and status

The kind `kafka` is the fourth kind of data source. It follows the steps of 8.14. This section gives the client, the limits, the probe and the account of the kind. Section 7 gives its query language (7.38 to 7.47) and its frame types (7.16f). Section 13 gives its keys (13.12d).

- One kind serves Apache Kafka and Redpanda. Both speak the Kafka wire protocol, and each request of 8c.5 has the same version and the same sense on both (8c.15). The page shows the kind as "Kafka".
- The document format does not change. A panel or a variable of a Kafka source has the same member `data.query` or `query` as the other kinds (4.15). The member `source` holds the id of a `kafka` block. There is no new `format_version` (4.42).
- A Kafka source reads data. It never produces a record, never commits an offset and never joins a consumer group. It never creates, changes or deletes a topic, with the one exception of 8c.16 (an internal topic of the broker). It never opens a connection to a host that the block does not list.
- This section is the design for the milestone MKF (18.10c). The security choices of this section are open questions (19.41). Each open question has the default that this section states.
- The client is code of Hune on the Kafka wire protocol. It uses no Kafka crate. It encodes the nine requests of 8c.5 and decodes their answers and the record batches. The decompressors of 8c.6 are crates behind the cargo feature `kafka-codecs` (8c.2).

### 8c.2 Declaration and code

Each source is a labelled block `kafka "<id>" { ... }` of the configuration (13.12d). The file has 1 to 64 source blocks in all, of each kind of 8.2. An id is unique across the kinds (13.14, C11). The id is the value of the member `source` in a document and the ProcurAuth node `source:<id>` (11.15).

The code follows the rules of 8.1 and 8.14:

- The crate `hune-source` gets the variant `AnySource::Kafka(KafkaSource)`, the variant `PreparedQuery::KafkaQuery { plan }` and the value `SourceKind::Kafka`. The enum stays an enum, with no `dyn` (R8).
- The crate `hune-core` gets the query language (7.38 to 7.47), the plan of a query, the filter, the record model and the frame of 7.16f. These parts are pure: they do no I/O and they read no clock.
- The crate `hune-source` holds the module `kafka`. The module has the wire codec, the record batch decoder, the SASL exchanges and the connections. It has the interface `KafkaClient` (8c.17) and a fake client for the unit tests. It also has the logic of the source: the plans of 8c.6, the limits, the error map, the probe and the pool. The codec and the decoder are pure functions of bytes, with a fuzz target (16.16).
- The record batch decoder reads the codecs gzip, snappy, lz4 and zstd only with the cargo feature `kafka-codecs` of `hune-source`. The feature is off by default in `hune-source`, and the crate `hune` turns it on by default. A build without it refuses a compressed batch with `422 query_error` (8c.9). Each other part of the source is in each build.
- The module `crates/hune-source/src/kafka/codecs.rs` is the only file that names the crates of the decompressors (16.18).
- The trait `DataSource` has no method that writes data. The interface has no function that sends a request of a caller: each request is a value of a closed enum (8c.5).

### 8c.3 The security model

The read-only rule holds on three sides. The account cannot write. The connection sends only read requests. The text of the query can only describe a read. The table gives the ten rules. Each rule has a test in 16.9c.

| # | Rule | Where |
|---|---|---|
| 1 | The configuration is closed and strict. A secret comes only from `_env` or `_file`. No environment variable, property file or JAAS file has an effect. | 13.2, 13.5, 13.12d |
| 2 | The account is read-only by its ACLs: `Read` on the listed topics and `Describe` on the listed groups, and no other ACL. The probe reads the authorized operations of the account and refuses an account that can do more (K2 to K4). | 8c.13, 8c.14 |
| 3 | The connection sends only the nine requests of the closed list of 8c.5. The encoder takes a value of a closed enum, and the code holds no other API key. A Metadata request never asks to create a topic. | 8c.5, 8c.17, 16.18 |
| 4 | A fetch is the fetch of a consumer with no group: the replica id `-1`, no fetch session, no group id. Hune never sends a heartbeat, a commit or a join. | 8c.5 |
| 5 | The query is a validated JSON tree with a closed grammar. The broker gets no query text: Hune filters the records itself. | 7.39 to 7.44 |
| 6 | A value of a variable becomes a typed operand of a filter. It never becomes a topic, a group, a partition, a name, a pointer or a time of the range. | 7.45, 7.46 |
| 7 | A query reads a bounded range of offsets. The range is known before the first fetch, and a range above the cap is refused before the first fetch. The bytes, the batches, the partitions, the rows and the time have caps. | 7.41, 8c.7, 8c.8 |
| 8 | Hune connects only to the brokers of the key `brokers`. A broker address of an answer that is not on the list stops the query and gives the state `misconfigured` (K1). | 8c.4, 8c.13 |
| 9 | The link uses TLS with the configured CA file and a name check. The login uses SCRAM-SHA-256, SCRAM-SHA-512, or PLAIN over TLS only (C21). No key skips a check. | 8c.4 |
| 10 | No query text, value, record, key, header or secret goes to a log, a metric or a span. A log line holds the Kafka error code and the SHA-256 of the expanded query only. | 12.15 |

### 8c.4 Connection, TLS and login

- Hune reads no environment variable, no client property file and no JAAS file. It builds the options of the link in code, from the keys of the block only (13.24).
- The key `brokers` is the list of the hosts that Hune can reach. For a request that needs no particular broker, Hune uses a broker of the list. It tries the brokers in the order of the list. For a partition, it connects to the leader that the Metadata answer names. For a group, it connects to the coordinator that the FindCoordinator answer names.
- An address of an answer is the host and the port of a broker. Hune compares it with each item of `brokers`. The hosts compare without regard to case, and the ports compare exactly. An address that no item holds stops the query with `502 source_misconfigured`, and the state becomes `misconfigured` (K1 of 8c.13). Hune never connects to that address.
- A DNS name resolves at each new connection. A list of brokers behind one name of a load balancer is not supported, because the answers name each broker.
- TLS with `tls_mode = "verify-full"` uses TLS 1.2 or TLS 1.3 by `rustls` with the provider `ring`. The trust roots are only the certificates of `ca_file`. Hune checks the certificate against the host of the address that it connects to, and it sends this host in SNI. No key sets another name, and no key skips a check. Hune sends no client certificate.
- With `tls_mode = "disable"`, the link has no TLS. Section 13 gives the warning for a broker that is not a loopback address (W8), and the contradiction for PLAIN (C21).
- The first request on each new connection is ApiVersions (8c.5). An answer whose range does not hold the version of each request of 8c.5 stops the connection with `502 source_misconfigured` (K0).
- The login follows ApiVersions when `sasl_mechanism` is not `none`. Hune sends SaslHandshake with the mechanism of the key, and then the messages of the mechanism in SaslAuthenticate. It never offers another mechanism. A broker that refuses the mechanism gives `502 source_misconfigured`.
- PLAIN follows RFC 4616 with an empty authorization identity. SCRAM-SHA-256 and SCRAM-SHA-512 follow RFC 5802 and RFC 7677, with the GS2 header `n,,` and no channel binding. The client nonce has 24 random bytes. Hune checks the server signature of the last message. A broker that cannot prove that it knows the password fails the login.
- Hune accepts a SCRAM iteration count from 4,096 to 65,536, and each client of a source runs one derivation at a time. The probe makes its own client, so a source runs two derivations at most.
- The answer of SaslAuthenticate gives a session lifetime when the broker has one. Hune never reuses a connection after 90 percent of this lifetime, and it never sends a second login on a connection.
- The connection, TLS, ApiVersions and the login must end within `connect_timeout`. Past it, the query gives `503 source_unavailable`.
- TCP keepalive is on, and the Nagle delay is off.
- Each request has a new correlation id. An answer with another correlation id stops the connection with `502 source_bad_response`. Hune sends one request at a time on a connection.
- Each answer starts with its size. Hune reads the size first. A size below 4, or above the cap of the request (8c.7), stops the connection before Hune reads the body.

### 8c.5 The requests

Hune sends the requests of this closed table, at these versions only. No other request exists in the code. A test with a proxy that logs the API key of each request checks it (KF20).

| API key | Request | Version | Use |
|---|---|---|---|
| 18 | ApiVersions | 2 | The first request of each connection (8c.4). |
| 17 | SaslHandshake | 1 | The login (8c.4). |
| 36 | SaslAuthenticate | 1 | The login (8c.4). |
| 3 | Metadata | 8 | The partitions and the leaders of the topics of a query, and the probe. |
| 2 | ListOffsets | 5 | The start offset, the end offset and the offset for a time (8c.6). |
| 1 | Fetch | 11 | The record batches of a query `messages`. |
| 10 | FindCoordinator | 2 | The coordinator of a group, for a query `lag` and for the probe. |
| 9 | OffsetFetch | 5 | The committed offsets of a group, for a query `lag`. |
| 15 | DescribeGroups | 4 | The authorized operations of each listed group, sent to its coordinator, in the probe only. |

No version of the table uses the flexible encoding. Each request has the request header version 1, with the client id of the key `client_id`. Each answer has the answer header version 0.

The members that Hune sets:

- Metadata: the topics of the query, never the list of all topics. `allow_auto_topic_creation` is `false`, so a Metadata request never creates a topic. `include_cluster_authorized_operations` and `include_topic_authorized_operations` are `true` in the probe and `false` in a query.
- ListOffsets: the replica id `-1` and the isolation level of the key `isolation`. The time is `-2` for the start offset, `-1` for the end offset, or a time in milliseconds. The current leader epoch is `-1`.
- Fetch: the replica id `-1`, `max_wait_ms` = 0, `min_bytes` = 1 and the isolation level of the key `isolation`. Also the session id 0 and the session epoch `-1` (no fetch session), an empty list of forgotten topics, and the empty rack id. `max_bytes` and `partition_max_bytes` follow 8c.7. For each partition: the next offset, the current leader epoch `-1` and the log start offset `-1`.
- FindCoordinator: the group as the key, and the key type 0 (a group).
- OffsetFetch: the group, and the topics and the partitions of the query. Hune never asks for all topics of a group.
- DescribeGroups: the groups of the key `groups`, with `include_authorized_operations` = `true`.

Hune sends no other request. Examples of requests that do not exist in the code: Produce, OffsetCommit, JoinGroup, SyncGroup, Heartbeat, LeaveGroup, CreateTopics, DeleteTopics, DeleteRecords, CreatePartitions, AlterConfigs, IncrementalAlterConfigs, InitProducerId, AddPartitionsToTxn, EndTxn, TxnOffsetCommit, CreateAcls, DeleteAcls, DeleteGroups and OffsetDelete. The list of the API keys of the encoder is one constant, and a policy check reads it (16.18).

- A request never gets a second send after Hune wrote it to a connection.
- A reused connection can fail before the first byte of the request goes out. Hune then opens a new connection and starts again one time. After that, it never sends the request again.
- The text of an author is never a member of a request, except the names of topics and groups of the lists of the block.

### 8c.6 The plan of a query

The engine gives a plan (7.46, step 7). The source runs it with these steps. Each step that talks to a broker uses the deadline of 8c.8.

A query `messages`:

1. It passes the admission of 8.8 (8c.11).
2. It sends Metadata for the topic. A topic error gives the error of 8c.9. It checks each address of the answer (8c.4), each partition of the member `partitions`, and the count of partitions against `max_partitions` (8c.7). A partition with no leader gives `503 source_unavailable`.
3. It sends ListOffsets to the leader of each partition: `-2`, `-1`, and the times of `from` and `until` that the query names. A request holds one time for each partition, so each time is one request to each leader. For `until`, the time is `T + 1`. An answer of `-1` for a time means "no record at or after this time": the offset is then the end offset. The end offset is the high watermark with `read_uncommitted`, and the last stable offset with `read_committed`.
4. It computes the range of each partition (7.41) and checks the scan bound (7.41).
5. It sends Fetch requests to the leaders until each partition reaches its stop. It decodes each batch (below), drops each record outside the range, and gives each record to the filter. It keeps the rows that pass in a bounded heap of the order of 7.41, with `min(limit, R + 1)` rows at most (8c.7).
6. It makes the frame (7.16f) from the rows of the heap, in the order of 7.41.
7. It releases the permits.

A query `offsets` does the steps 1 and 2, and then ListOffsets with `-2` and `-1` for each partition. A query `lag` does these steps:

1. It passes the admission.
2. It sends Metadata for the topics of the query, and it checks the addresses, the partitions and `max_partitions`. The count is the sum of the partitions of the topics.
3. It sends ListOffsets with `-1` for each partition.
4. For each group, it sends FindCoordinator, checks the address of the coordinator (8c.4), and sends OffsetFetch to it with the topics and their partitions.
5. It makes the frame of 7.43.

The decode of a batch. A Fetch answer holds record batches of the magic 2.

- The decoder checks the CRC-32C of each batch. A wrong CRC gives `502 source_bad_response`. So do a magic other than 2, a length that leaves a batch, and a varint of more than 10 bytes.
- A broker can end an answer with a batch that it cut at the size of the request. The decoder ignores a cut last batch, as a Kafka consumer does, and the next fetch reads it again. A cut first batch gives `502 source_bad_response`, or `422 query_limit` with `limit` = `max_batch_bytes` when its length is above the key. A count of records that the bytes do not hold, and a negative length other than `-1`, give it too.
- A batch can start before the next offset, because a broker sends whole batches. The decoder drops the records below the next offset.
- The offset deltas of the records of a batch MUST grow strictly, from 0 to the last offset delta of the batch. A batch with more records than offsets, or with a delta that repeats or goes back, gives `502 source_bad_response`. Thus the scan bound of 7.41 bounds the records too.
- A control batch (a transaction marker) gives no row. Its offset counts in the range.
- With `read_committed`, the decoder drops the records of the aborted transactions of the answer. It uses the list `aborted_transactions` and the abort markers, as a Kafka consumer does.
- The codec of a batch is in its attributes: none, gzip, snappy, lz4 or zstd. Snappy has the frame form of the Java client, or the plain Snappy form. Lz4 has the LZ4 frame format. Another codec gives `502 source_bad_response`.
- The decoder stops a decompression when the output reaches `max_batch_bytes`. Such a batch gives `422 query_limit` with `limit` = `max_batch_bytes` (8c.7).
- Each answer MUST move the next offset of a partition forward, or end its range. The next offset becomes the last offset of the last batch plus 1. An answer that gives no batch for a partition below its stop ends the range of that partition.

### 8c.7 The answer and the limits

| Limit | Rule | Result |
|---|---|---|
| Rows | The effective `max_result_rows` (7.2, step 13), named `R`. The heap of 8c.6 holds `min(limit, R + 1)` rows at most. A row that would be number `R + 1` of the result is the overflow. | `422 query_limit` with `limit` = `max_result_rows` and `value` = the effective rows. With `rows_from_ceiling`, `403 ceiling_exceeded` (8c.9). |
| Bytes of the result | The key `max_result_bytes`. Hune counts for each value of a row that it holds the length in bytes of its text in the frame (a string with its quotes and escapes), plus 1. For a query `messages`, it also counts 64 bytes for each row. It checks the count after each row that the heap takes. It computes the length of the text of a cell, with its escapes, before it makes the text, and it makes no text for a row that the heap does not take. | `422 query_limit` with `limit` = `max_result_bytes` and `value` = the key. |
| Offsets of the scan | The key `max_scan_offsets`, before the first fetch (7.41). | `422 query_limit` with `limit` = `max_scan_offsets` and `value` = the sum. |
| Bytes of the fetch | The key `max_fetch_bytes`. Hune adds the size of each Fetch answer and the size of each decompressed batch. | `422 query_limit` with `limit` = `max_fetch_bytes` and `value` = the key. |
| One batch | The key `max_batch_bytes`. Hune asks `max_bytes` and `partition_max_bytes` of `min(max_batch_bytes, the rest of max_fetch_bytes)`. A broker sends a first batch that is larger than the request (KIP-74), and Redpanda can end an answer with one batch past the request. Hune reads an answer of `2 × max_batch_bytes` plus 65,536 bytes at most. A batch, compressed or decompressed, holds `max_batch_bytes` at most. | `422 query_limit` with `limit` = `max_batch_bytes` and `value` = the key. |
| Partitions | The key `max_partitions`, on the partitions that one query reads, before the first ListOffsets. | `422 query_limit` with `limit` = `max_partitions` and `value` = the count. |
| Other answers | ApiVersions, the login, Metadata, ListOffsets, FindCoordinator, OffsetFetch and DescribeGroups: 4 MiB at most for each answer (`MAX_CONTROL_ANSWER_BYTES`). | `502 source_bad_response` |
| Time | 8c.8. | 8c.9. |

Hune never cuts a result. A result above a cap is an error, and the browser gets no row of it. When a cap stops the query, Hune closes the connection of the request in flight. A connection with no request in flight goes back to the pool.

One query keeps at most `max_result_bytes` of rows in memory, plus one Fetch answer and one decompressed batch: `3 × max_batch_bytes` plus 65,536 bytes at most. The decoder gives the records of a batch one at a time, so it holds one record at a time. A record whose structures need more than `2 × max_batch_bytes`, for example a record of 500,000 empty headers, gives `422 query_limit` with `limit` = `max_batch_bytes` before Hune builds them. The admission reserves `2 × max_result_bytes` in the budget `server.max_result_memory_bytes` (8.8). The answer and the batch are outside the budget, as one reply of a MongoDB server is (8b.15).

### 8c.8 Time limits and cancellation

A broker runs no query, so Hune has no time limit to send to it. The deadline of the client is the bound of the whole query.

- The deadline starts at step 2 of 8c.6. It is the effective `max_execution_time`. At the deadline, Hune closes the connections of the query and answers `504 query_timeout`, or `403 ceiling_exceeded` when `time_from_ceiling` is true (8c.9).
- The browser aborts a query when the time range, a variable or the page changes (9.8). Hune MUST find the close of the client connection while it waits for a broker. It MUST then close the connections of the query at once.
- A fetch with no fetch session holds no state on the broker. A close of the connection thus leaves nothing on the broker: no group, no committed offset, no session. The same holds after a stop of the Hune process by the signal KILL. The test KF05 proves both.
- Hune sends `max_wait_ms` = 0, so a broker never holds a fetch to wait for new records.
- The plan gives the runtime a turn after each batch and after each 4,096 records. Thus the deadline and the close of the client act during the decode of a large answer.
- A connection that carried a cancelled, dropped or failed request never goes back to the pool.
- At a stop, the queries in flight continue for the time of 14.13. Then Hune closes their connections, and the requests get `503 server_stopping`.
- The log line of a query that the client left has the outcome `cancelled` and the status 499 (14.7).

### 8c.9 Error mapping

Hune maps an error by the error code of the answer, never by a message. A code is the int16 member `error_code` of the answer, of a topic, of a partition or of a group. Hune never shows a message of the broker. The message of each Hune error is a fixed English text with the code, the topic and the partition when they apply.

| Code or event | Hune code | Members |
|---|---|---|
| The deadline of 8c.8 | `504 query_timeout` | `source`, `query_id` |
| The same, when `time_from_ceiling` is true | `403 ceiling_exceeded` | `ceiling` = `max_duration`, `limit` = the effective seconds |
| The row check of 8c.7 | `422 query_limit` | `limit` = `max_result_rows`, `value` = the effective rows |
| The row check, when `rows_from_ceiling` is true | `403 ceiling_exceeded` | `ceiling` = `max_rows`, `limit` = the effective rows |
| The other checks of 8c.7 | `422 query_limit` | `limit` = the name of the key, `value` as 8c.7 gives |
| 29 `TOPIC_AUTHORIZATION_FAILED`, 30 `GROUP_AUTHORIZATION_FAILED`, 31 `CLUSTER_AUTHORIZATION_FAILED` | `502 source_access_denied` | `source`, `query_id` |
| 58 `SASL_AUTHENTICATION_FAILED`, 33 `UNSUPPORTED_SASL_MECHANISM`, 34 `ILLEGAL_SASL_STATE`, 35 `UNSUPPORTED_VERSION`; a version range of ApiVersions that does not hold a version of 8c.5; a failed certificate check (8c.4); an address that `brokers` does not hold; a failed probe check of 8c.13 | `502 source_misconfigured` | `source` |
| 5 `LEADER_NOT_AVAILABLE`, 6 `NOT_LEADER_OR_FOLLOWER`, 7 `REQUEST_TIMED_OUT`, 8 `BROKER_NOT_AVAILABLE`, 13 `NETWORK_EXCEPTION`, 14 `COORDINATOR_LOAD_IN_PROGRESS`, 15 `COORDINATOR_NOT_AVAILABLE`, 16 `NOT_COORDINATOR`, 56 `KAFKA_STORAGE_ERROR`, 74 `FENCED_LEADER_EPOCH`, 75 `UNKNOWN_LEADER_EPOCH`, 78 `OFFSET_NOT_AVAILABLE`; a partition with no leader; a refused, reset or timed-out connection; a TLS fault other than the certificate check | `503 source_unavailable` | `source` |
| A close of the client connection (8c.8) | no answer: the client left | none |
| 2 `CORRUPT_MESSAGE`; an answer or a batch that breaks 8c.4 or 8c.6 | `502 source_bad_response` | `source`, `query_id` |
| A key or a value that breaks its mode, a field of another type (7.16f, 7.41), a compressed batch in a build without the feature `kafka-codecs` | `422 query_error` | `source`, `kafka_code` = `null`, `query_id` |
| 3 `UNKNOWN_TOPIC_OR_PARTITION`, 1 `OFFSET_OUT_OF_RANGE`, a partition of `partitions` that the topic does not have, and any other code | `422 query_error` | `source`, `kafka_code`, `query_id` |

- A Kafka source gives no `query_memory_limit`. The member `limit` of `query_limit` has these values for this kind: `max_result_rows`, `max_result_bytes`, `max_scan_offsets`, `max_fetch_bytes`, `max_batch_bytes` and `max_partitions`.
- A query never gets a retry after a send (8c.5). A code of the class `503` on a moved leader gives the error at once. The next refresh of the page runs the query again with a new Metadata answer.
- The code 1 means that retention removed records of the range during the query. The message says "The offsets of the range moved; run the query again.".
- The members of `ceiling_exceeded` are `action`, `ceiling` and `limit` (6.8, 11.36). A ceiling of 0 gives `403 ceiling_exceeded` before Hune sends a request, as in 8.5.
- A `query_error` of a source of this kind has the member `kafka_code` and no member `clickhouse_code`, `sqlstate` or `mongo_code`.
- `source_misconfigured` and `source_unavailable` change the state of the source (8c.13).

### 8c.10 Connections

- Each source has one pool of connections for each item of `brokers`. Each pool keeps at most `max_concurrent` idle connections. It closes an idle connection after 60 s.
- A query holds at most one connection to each broker. One more connection serves the probe. A source thus holds up to `(max_concurrent + 1) × n` connections, with `n` the number of brokers. The operator sets the connection limits of the brokers with this number in mind.
- A new connection does the TCP connect, the TLS handshake, ApiVersions and the login within `connect_timeout` (8c.4).
- A connection never goes back to the pool in the cases of 8c.5, 8c.7 and 8c.8 that close it.

### 8c.11 Admission control

The admission of 8.8 applies to each panel query, options query, annotation query and preview of a Kafka source. It uses the keys `max_concurrent`, `queue_wait` and `max_concurrent_per_subject` of the block. The probe takes no permit. The metrics of 14.8 apply with the label `source`.

### 8c.12 Attribution

- `query_id` is a UUID version 7 for each query, as in 8.10. The frame, the error members and the log line `query.run` give it.
- A Kafka request has no member for a comment. Each request has the client id of the key `client_id`, and the broker knows the user of the login. A broker can log both, and a quota of the broker can use the client id.
- The log of Hune never holds the query text, only its SHA-256 (12.15). The hash covers the compact JSON text of T1 (7.46).

### 8c.13 Probe and state of a source

At start, and then every 30 s, Hune runs a probe on each source. The start does not wait for it, and the readiness does not depend on it (14.4). The probe uses the extra connection of 8c.10 and the rules of 8c.4. The deadline of the whole probe is `connect_timeout` plus 10 s. A probe writes no `query.run` line.

The mandatory checks give the state `misconfigured` when one of them fails. The probe sends Metadata for the topics of the key `topics`, with the authorized operations. When the key `groups` exists, it sends FindCoordinator for each group, and DescribeGroups to the coordinator of the group. An operation set is a bit field of the codes of the Kafka ACL operations (KIP-430): `READ` 3, `WRITE` 4, `CREATE` 5, `DELETE` 6, `ALTER` 7, `DESCRIBE` 8, `CLUSTER_ACTION` 9, `DESCRIBE_CONFIGS` 10, `ALTER_CONFIGS` 11, `IDEMPOTENT_WRITE` 12.

| Check | Source | It passes when |
|---|---|---|
| K0 | ApiVersions | The range of each API of 8c.5 holds the version of 8c.5. |
| K1 | Metadata | The address of each broker of the answer is on the list `brokers` (8c.4). |
| K2 | Metadata | For each topic of the list that exists and that the account can describe: the set is known (not -2147483648) and holds only `READ`, `DESCRIBE` and `DESCRIBE_CONFIGS`. |
| K3 | Metadata | The set of the cluster holds only `DESCRIBE` and `DESCRIBE_CONFIGS`. The value 0 and the value -2147483648 pass: the broker shows no cluster right to an account without `Describe` on the cluster. |
| K4 | DescribeGroups | For each group of the list that the account can describe: the set is known and holds only `DESCRIBE`. |

Check K2 refuses each right that can write: `WRITE`, `CREATE`, `DELETE`, `ALTER` and `ALTER_CONFIGS` on a listed topic. A cluster with no authorizer gives each right to each account, so the probe refuses it at K2.

Check K3 refuses a right on the cluster, for example `CREATE`, `ALTER` or `IDEMPOTENT_WRITE`, when the account also has `Describe` on the cluster. Without `Describe`, a broker shows no right of the cluster, so K3 sees none (8c.16). Check K4 refuses `READ` and `DELETE` on a group: `READ` on a group lets an account join it and commit its offsets.

The probe runs the checks in the order K0, K1, K2, K3, K4. The first failure gives the state and the reason, and the later checks do not run. A failed login gives `misconfigured` before K1.

The advice checks never change the state. Each one that fails writes the log line `source.advice` one time for each change (14.7). The line holds the check and the first names.

| Check | Source | The advice |
|---|---|---|
| A1 | Metadata | A topic of the key `topics` does not exist. A new topic can come later, so this is advice only. A broker checks the ACL before the topic, so the account sees A1 only with `Read` on the name; else it sees A2. |
| A2 | Metadata, FindCoordinator, DescribeGroups | The account cannot describe a topic or a group of the lists (the code 29 or 30), or the set of a topic does not hold `READ`. The queries on it fail with `502 source_access_denied`. |

| State | When |
|---|---|
| `unknown` | Before the first result of the probe. |
| `up` | The probe succeeded and each mandatory check passed. |
| `misconfigured` | A mandatory check failed; the login failed; the certificate check failed. |
| `down` | The probe failed for another reason, or a query got `source_unavailable` after the last good probe. |

- A query on an `unknown` source waits for the first probe, within `queue_wait`. One probe runs at a time.
- A query on a `misconfigured` source fails at once with `502 source_misconfigured`. Hune sends nothing to a broker until a probe succeeds. The pools close their idle connections at the change.
- A query on a `down` source still goes to the brokers. A success sets the state `up` only when the last probe passed. After a probe that failed, only a probe that passes sets `up`.
- A change of state writes the log line `source.up`, `source.down` or `source.misconfigured` and sets the metric `hune_source_up` (14.7, 14.8). The line `source.misconfigured` has the check, for example `K2`, and the first names in the field `reason`.
- A Kafka broker gives no product version, so a Kafka source never writes `source.version_unsupported`. Check K0 is the check of the versions.

### 8c.14 Account contract

The account of the source is the real security boundary of this kind. This paragraph is the only contract of the account, and 12.21 refers to it. The broker MUST have an authorizer with ACLs. The account MUST have:

- a dedicated user, which is not a super user and not a user of another application;
- the ACL `Read` on each topic of the key `topics`, and no other ACL on a topic. `Read` gives `Describe`;
- the ACL `Describe` on each group of the key `groups`, and no other ACL on a group;
- no ACL on the cluster and no ACL on a transactional id;
- the mechanism of the key `sasl_mechanism`: SCRAM-SHA-512 or SCRAM-SHA-256 is the advice. PLAIN needs TLS (C21).

The ACLs give these rights and no other. `Read` on a topic lets the account fetch and list offsets. `Describe` on a group lets it find the coordinator and fetch the committed offsets.

A produce needs `Write` on the topic. A commit and a join need `Read` on the group. A topic change needs `Create`, `Alter` or `Delete`. The account has none of them.

The broker SHOULD also have these settings. Hune cannot check them all:

- `allow.everyone.if.no.acl.found = false` on Apache Kafka. With `true`, each topic with no ACL is open to each account. Check K2 sees it on a listed topic, but not on another topic.
- Automatic topic creation off: `auto.create.topics.enable = false` on Apache Kafka and `auto_create_topics_enabled = false` on Redpanda. Hune never asks for it, and the account has no `Create`.
- TLS on the listener of Hune, and the users of the other applications on other principals.

Example commands for Apache Kafka, as an administrator of the cluster:

```sh
kafka-configs.sh --bootstrap-server kafka-0:9093 --command-config admin.properties \
  --alter --add-config 'SCRAM-SHA-512=[password=<the password of the secret store>]' --entity-type users --entity-name hune_ro
kafka-acls.sh --bootstrap-server kafka-0:9093 --command-config admin.properties \
  --add --allow-principal User:hune_ro --operation Read --topic orders --topic refunds
kafka-acls.sh --bootstrap-server kafka-0:9093 --command-config admin.properties \
  --add --allow-principal User:hune_ro --operation Describe --group billing --group audit
```

Example commands for Redpanda, as a super user:

```sh
rpk security user create hune_ro --mechanism SCRAM-SHA-512 --password '<the password of the secret store>'
rpk security acl create --allow-principal User:hune_ro --operation read --topic orders --topic refunds
rpk security acl create --allow-principal User:hune_ro --operation describe --group billing --group audit
```

The block of the configuration names this user (13.12d). The user name comes from exactly one of `user`, `user_env` and `user_file`. The password comes from exactly one of `password_env` and `password_file`, never from the file:

```hcl
kafka "events" {
  brokers        = ["kafka-0:9093", "kafka-1:9093", "kafka-2:9093"]
  sasl_mechanism = "scram-sha-512"
  user_file      = "/run/secrets/kafka-events/username"
  password_file  = "/run/secrets/kafka-events/password"
  topics         = ["orders", "refunds"]
  groups         = ["billing", "audit"]
}
```

The example shows only the keys of the account. Section 13 gives the complete block (13.12d).

The table gives each hazard, what the client does, and what closes it on the broker. The client column is a defence in depth. The last column is the boundary.

| Hazard | The client | The broker |
|---|---|---|
| A produce, a delete of records | The closed list of requests (8c.5) | No `Write` and no `Delete` on a topic (K2) |
| A commit of an offset, a join of a group | The closed list; no group in a fetch | No `Read` on a group (K4) |
| A topic change (create, alter, delete) | The closed list; `allow_auto_topic_creation = false` | No `Create`, `Alter` or `Delete` (K2, K3) |
| Another topic or group | The lists `topics` and `groups` (7.44); OffsetFetch with the listed topics only | ACLs on the listed names only |
| Another host | The closed list `brokers` (8c.4, K1) | The advertised addresses that the operator sets |
| Cost on the broker | The scan bound, the caps of 8c.7, `max_wait_ms` = 0, the deadline | The quotas of the broker for the client id or the user |
| Capacity of connections | `max_concurrent`; the admission | The connection limits of the broker |
| Content of the records | `source.query` (11.36) and the list `topics` | The ACLs on the listed topics |

The test of 16.9c logs in as `hune_ro` with a plain client of the image of the broker, without Hune, and checks the account alone. Each attempt below MUST fail with the code that the line gives:

```text
produce one record to orders, with no idempotence           -> 29 TOPIC_AUTHORIZATION_FAILED
produce one record to orders, idempotent (InitProducerId)  -> 31 CLUSTER_AUTHORIZATION_FAILED
commit an offset of the group g1 on orders                 -> 30 GROUP_AUTHORIZATION_FAILED
consume orders with the group g1 (a join)                  -> 30 GROUP_AUTHORIZATION_FAILED
create the topic x                                         -> 29 TOPIC_AUTHORIZATION_FAILED
delete the topic orders                                    -> 29 TOPIC_AUTHORIZATION_FAILED
delete the records of orders                               -> 29 TOPIC_AUTHORIZATION_FAILED
change a configuration of orders                           -> 29 TOPIC_AUTHORIZATION_FAILED
create an ACL                                              -> 31 CLUSTER_AUTHORIZATION_FAILED
consume the topic secret (not on the list) with no group   -> 29 TOPIC_AUTHORIZATION_FAILED
```

The same test runs the probe against this user and expects the state `up`. It then runs the probe against deviant users and expects `misconfigured`, with the name of the check in the reason. The users have `Write` or `All` on a listed topic (K2), `Read` on a listed group (K4), or `Describe` and `Create` on the cluster (K3).

### 8c.15 Supported versions: Apache Kafka and Redpanda

- Hune supports each broker whose ApiVersions answer holds the nine versions of 8c.5. Check K0 tells. The versions of 8c.5 exist in Apache Kafka 3.9 and in each 4.x release up to 4.4, and in Redpanda 25.1 and newer.
- The CI tests the newest Apache Kafka 4.x release in the mode KRaft and the newest Redpanda release (16.9c). Each image has a tag and a digest in `tests/images.lock`.
- The same client and the same rules serve both. The differences that a client can see do not change a request of 8c.5:
  - Redpanda stores the metadata in Raft groups, and Apache Kafka 4 in KRaft. The client protocol does not show it.
  - Redpanda 26.3 gives ListOffsets up to version 6, and Redpanda 25.3 up to version 5. Apache Kafka 4 removed Fetch below version 4 and ListOffsets version 0. The versions of 8c.5 are inside each of these ranges. The ApiVersions answers of Apache Kafka 4.4.0 and Redpanda 26.3.1 were measured for this section.
  - Redpanda has the mechanism PLAIN from the release 25.1 on, and it needs a SCRAM mechanism next to it. Apache Kafka has PLAIN as an option of the listener.
  - Redpanda gives the authorized operations of the cluster only to an account with `Describe` on the cluster. Apache Kafka gives 0 to such an account. Check K3 passes both.
  - The commands of the administrator differ (`kafka-acls.sh` and `rpk`). 8c.14 gives both.
- Hune does not use the Schema Registry, the HTTP Proxy or the Admin API of Redpanda.

### 8c.16 Known limits

- Lag is a value at the time of the query. Hune has no store of measures, so it gives no past series of lag. A time series panel of lag needs an external store.
- The filter runs in Hune. A query reads each record of its range, so a narrow range is the way to a fast query. The scan bound refuses a range that is too wide.
- A value is text, JSON or bytes. Hune reads no Avro, no Protobuf and no schema registry.
- The time index of the broker gives the first offset at or after a time. Records with times that are not in order (`CreateTime` of the producers) can be outside the range of a time. Hune drops the records of the range outside the times, but it does not read outside the range.
- A count of `offsets` and the scan bound count offsets. A compacted topic, a transaction marker and an aborted record give offsets with no row.
- The checks K2 to K4 see the rights on the listed topics and groups, and on the cluster for an account with `Describe` on it. A right on another topic, or a right of a prefix ACL on a future topic, is not visible to the account. The ACLs of the operator close it (8c.14).
- One Fetch answer and one decompressed batch are outside the memory budget (8c.7). The key `max_batch_bytes` bounds them.
- A broker can apply a quota to the client id or the user. A throttled answer counts in the deadline.
- The broker never gets a filter, so the records of the range cross the network, also the records that the filter drops.
- A pointer of a field or of a filter reads the value of a record from its start. A query has at most 64 fields and 64 filter nodes. Thus the work of one record is at most about 128 reads of its value. The author of the query sets this cost, and the deadline acts between two records.
- Hune sets one account for all viewers. It filters no record by subject (12.18). The content of a record can be sensitive: the access is `source.query` on the source and the list `topics` (11.36).
- A broker that moves a leader during a query gives `503 source_unavailable`. The next query reads the new leader.
- Hune reads from the leader of each partition. It sends the empty rack id, so a broker never names a follower for the fetch.
- The probe of a source with the key `groups` and a query `lag` send FindCoordinator. This request makes Apache Kafka create its internal topic `__consumer_offsets` when it does not exist yet. The broker does it whatever its setting of automatic topic creation is, and the account needs only `Describe` on the group. The topic holds no data of Hune.
- Check K3 sees the rights of the cluster only for an account with `Describe` on the cluster. A right such as `Create` or `IdempotentWrite` with no `Describe` is not visible to the account. The ACLs of 8c.14 close it.
- Hune decodes the records of one batch one at a time. It checks each answer against the request. A topic, a partition or a group that Hune did not ask, or that comes twice, gives `502 source_bad_response`. So does a Metadata answer with more than 1,024 brokers. No name of an answer goes into a message.

### 8c.17 The client interface

The interface is the only way from the logic of the source to a broker. It has one operation for each request of 8c.5. It has no operation that writes and no operation that takes a request of a caller. The code of the logic is generic over the interface. The real client implements it with the connections of 8c.4. The unit tests implement it with a fake client that returns scripted answers, errors and delays.

```rust
/// One record of a batch, after the decode of 8c.6. The crate `hune-core` has this type.
pub struct KafkaRecord {
    pub partition: i32, pub offset: i64, pub timestamp_ms: Option<i64>,
    pub key: Option<Bytes>, pub value: Option<Bytes>, pub headers: Vec<(Bytes, Option<Bytes>)>,
}

/// One request that Hune can send. The enum is closed: no other request exists (8c.5).
pub enum KafkaRequest {
    ApiVersions, SaslHandshake { mechanism: SaslMechanism }, SaslAuthenticate { bytes: Vec<u8> },
    Metadata { topics: Vec<String>, authorized_operations: bool },
    ListOffsets { isolation: Isolation, partitions: Vec<(String, i32, i64)> },
    Fetch { isolation: Isolation, max_bytes: i32, partitions: Vec<FetchPartition> },
    FindCoordinator { group: String },
    OffsetFetch { group: String, topics: Vec<(String, Vec<i32>)> },
    DescribeGroups { groups: Vec<String> },
}

/// The narrow client of a Kafka source (8c.5). No method writes data.
pub trait KafkaClient: Send + Sync {
    /// Metadata of the named topics, from a broker of the list (8c.4).
    fn metadata(&self, topics: &[String], authorized_operations: bool)
        -> impl Future<Output = Result<MetadataAnswer, KafkaError>> + Send;
    /// ListOffsets on one broker.
    fn list_offsets(&self, broker: BrokerId, request: ListOffsetsRequest)
        -> impl Future<Output = Result<ListOffsetsAnswer, KafkaError>> + Send;
    /// One Fetch on one broker, with the caps of 8c.7. Gives the decoded records of each partition.
    fn fetch(&self, broker: BrokerId, request: FetchRequest, caps: FetchCaps)
        -> impl Future<Output = Result<FetchAnswer, KafkaError>> + Send;
    /// FindCoordinator for one group.
    fn find_coordinator(&self, group: &str) -> impl Future<Output = Result<BrokerId, KafkaError>> + Send;
    /// OffsetFetch for one group, with the listed topics and partitions only.
    fn offset_fetch(&self, broker: BrokerId, group: &str, topics: &[(String, Vec<i32>)])
        -> impl Future<Output = Result<OffsetFetchAnswer, KafkaError>> + Send;
    /// DescribeGroups with the authorized operations (8c.13, K4).
    fn describe_groups(&self, groups: &[String]) -> impl Future<Output = Result<Vec<GroupAnswer>, KafkaError>> + Send;
    /// The ApiVersions ranges of the last new connection (8c.13, K0).
    fn api_versions(&self) -> impl Future<Output = Result<ApiVersionsAnswer, KafkaError>> + Send;
}
```

- `KafkaError` carries the Kafka error code when there is one, the topic and the partition when they apply, and a class: `Broker`, `Network`, `Tls`, `Auth`, `Timeout`, `Decode`, `Limit` or `Address`. The error map of 8c.9 reads the code and the class.
- The interface is the whole surface that the real client has to give. The code of 8c.6 to 8c.13 has no other call to the network.
- The probe of 8c.13 reads `ApiVersionsAnswer`, `MetadataAnswer` and the group answers, plain structures. The checks K0 to K4 are pure functions of these structures, so a unit test covers them with no broker.
- The codec of 8c.5 and the decoder of 8c.6 are pure functions from bytes to these structures. The fuzz target `kafka_wire_decode` (16.16) gives them random bytes.

## 8d. Prometheus data source

### 8d.1 Scope and status

The kind `prometheus` is the fifth kind of data source. It follows the steps of 8.14. This section gives the client, the limits, the probe and the read-only contract of the kind. Section 7 gives its query language (7.50 to 7.59) and its frame types (7.57). Section 13 gives its keys (13.12p).

- One kind serves Prometheus and each server that copies its HTTP API: VictoriaMetrics, Grafana Mimir, Thanos Query and Cortex. 8d.13 says which servers the tests run. The page shows the kind as "Prometheus".
- A Prometheus source reads. Each request of the client is a read of the HTTP API of 8d.5. PromQL has no statement that writes.
- Prometheus has no accounts and no roles: a credential that it accepts can use each route of its port. Thus the read-only contract is a contract of the routes, the start flags and the network, not of an account (8d.12).
- The client is code of Hune on the HTTP client of 8.3: `hyper`, `rustls` and the provider `ring`. It uses no Prometheus crate and no new crate.
- This section is the design for the milestone MPQ (18.10p). The security choices of this section are open questions (19.41p). Each open question has the default that this section states.

### 8d.2 Declaration and code

Each source is a labelled block `prometheus "<id>" { ... }` of the configuration (13.12p). The file has 1 to 64 source blocks in all, of each kind of 8.2. An id is unique across the kinds (13.14, C11). The id is the value of the member `source` in a document and the ProcurAuth node `source:<id>` (11.15).

The code follows the rules of 8.1 and 8.14:

- The crate `hune-source` gets the variant `AnySource::Prometheus(PromSource)`, the variant `PreparedQuery::PromQuery { plan }` and the value `SourceKind::Prometheus`. The enum stays an enum, with no `dyn` (R8).
- The crate `hune-core` gets the module `prom`. It holds the lexer, the expansion, the property PP, the queries of the variables and the checks at save. It also holds the plan of a request, the decoder of the answer, the frames of 7.57 and the marks of 7.58. These parts are pure: they do no I/O and they read no clock.
- The crate `hune-source` gets the module `prometheus`. It holds the requests of 8d.5 and the client on the connections of 8.7. It also holds the error map, the probe, the admission and the deadline. It has the interface `PromClient` (8d.15) and a fake client for the unit tests.
- The decoder of the answer is a pure function from bytes to a frame, with a fuzz target (16.16).
- The trait `DataSource` has no method that writes data. The interface takes no path, no method and no body of a caller. Each request is a value of a closed enum (8d.5).

### 8d.3 The security model

The read-only rule holds on three sides. The client sends only the requests of a closed list. The probe checks that the server has no write route on. The network of the operator lets only the read routes reach the server. The table gives the ten rules. Each rule has a test in 16.9p.

| # | Rule | Where |
|---|---|---|
| 1 | The configuration is closed and strict. A secret comes only from `_env` or `_file`. No environment variable has an effect. | 13.2, 13.5, 13.12p |
| 2 | The client sends only the six requests of 8d.5, with their method and their path. The encoder takes a value of a closed enum, and the code holds no other path. | 8d.5, 8d.15, 16.18 |
| 3 | The probe reads the start flags of the server. A server with the admin API, the lifecycle API, the remote write receiver or the OTLP receiver on is refused (P2 of 8d.11). | 8d.11 |
| 4 | The query is PromQL text that the server parses. PromQL has no statement that writes. | 7.50 |
| 5 | A value of a variable enters a query only as a matcher value, inside its quote marks. The property PP proves it on the final text. | 7.53, 7.55 |
| 6 | Each cost has a cap that Hune checks or sends: the step of 7.51, the `limit` of the series, the bytes of the answer, the rows and the bytes of the frame, the `timeout` of the server and the deadline of the client. | 7.51, 8d.6, 8d.7 |
| 7 | Hune connects only to the host and the port of `url`. It follows no redirect, and it takes no address from an answer. | 8d.4 |
| 8 | The link uses TLS with the configured CA file and a name check. A password, a token or the custom header goes only over TLS (C28). No key skips a check. | 8d.4 |
| 9 | No query text, value, label, sample, header value or secret goes to a log, a metric or a span. A log line holds the error type of the server and the SHA-256 of the final text only. | 12.15 |
| 10 | The operator puts the server where only Hune, or a proxy that allows only the read routes of 8d.5, reaches its port. | 8d.12 |

### 8d.4 Connection, TLS and authentication

- Hune reads no environment variable and no proxy setting. It builds the link from the keys of the block only (13.24).
- The key `url` gives the scheme, the host, the port and an optional path prefix. The path of each request is the prefix and then the path of 8d.5. Example: `https://mimir:8080/prometheus` gives `/prometheus/api/v1/query_range`.
- The connections, the pool, the TCP keepalive and the one send again of a reused idle connection follow 8.7. A connection whose request Hune dropped closes.
- TLS follows 8.6: TLS 1.2 or 1.3 by `rustls` with the provider `ring`, and the trust roots of `ca_file` only. The name `server_name`, or the host of `url` when the key is absent, is the name of the check and of SNI. An IP address as host needs `server_name` (C49). No key turns the check off.
- The key `auth` gives the authentication. `none` sends no credential. `basic` sends `Authorization: Basic` with the keys `user` and `password` (RFC 7617, UTF-8). `bearer` sends `Authorization: Bearer` with the key `token` (RFC 6750). A password or a token needs an `https` URL (C28).
- The optional keys `header_name` and `header_value` add one header to each request, for example the tenant header `X-Scope-OrgID` of Mimir or `THANOS-TENANT` of Thanos. The value is a secret, so it comes from `_env` or `_file` only, and it needs an `https` URL (C28). 13.13 gives the names that the key refuses.
- Hune follows no redirect. A status 3xx gives `502 source_misconfigured` (8d.8).
- The connection and TLS must end within `connect_timeout`. Past it, the query gives `503 source_unavailable`.

### 8d.5 The requests

Hune sends the requests of this closed table only. No other request exists in the code. The CI job reads each request that a test server receives and checks it (PQ12).

| Request | Method | Path | Members | Use |
|---|---|---|---|---|
| `query` | POST | `/api/v1/query` | `query`, `time`, `timeout`, `limit` | An instant query (7.51) and the probe (8d.11). |
| `query_range` | POST | `/api/v1/query_range` | `query`, `start`, `end`, `step`, `timeout`, `limit` | A range query (7.51) and an annotation (7.58). |
| `labels` | POST | `/api/v1/labels` | `start`, `end`, `limit` | `label_names()` (7.56). |
| `label_values` | GET | `/api/v1/label/<label>/values` | `start`, `end`, `limit`, and `match[]` with a selector | `label_values` (7.56). |
| `buildinfo` | GET | `/api/v1/status/buildinfo` | none | The probe (8d.11). |
| `flags` | GET | `/api/v1/status/flags` | none | The probe, with `flags_check = "required"` (8d.11). |

The members:

- A POST sends the members as a body of the type `application/x-www-form-urlencoded`. A GET sends them in the query of the URL, where the name `match[]` is `match%5B%5D`. Each value is percent-encoded: each byte outside `A-Z`, `a-z`, `0-9`, `-`, `.`, `_` and `~` becomes `%XX`. The server of Prometheus takes `label_values` with GET only.
- `query` is the final text of 7.55. `time`, `start`, `end` and `step` follow 7.51. `timeout` is the effective `max_execution_time` in whole seconds, for example `60s`. The server applies it and caps it with its own flag `query.timeout`.
- `limit` is the largest number of series or names that Hune accepts, plus 1 (8d.6). A server of a version below 3.2 ignores `limit` on `query` and `query_range`. Then the byte cap of 8d.6 bounds the answer.
- `<label>` is the label of 7.56. Its grammar keeps it a path segment with no percent sign.
- The value of `match[]` of a `label_values` request has 16,384 bytes at most after the percent escapes (`MAX_PROM_URL_QUERY_BYTES`). A longer value gives `422 sql_too_large` before Hune sends it. The other members of the query of the URL take less than 200 bytes.

The headers are `Host`, `User-Agent` with `hune/<version>` and `Accept` with `application/json`. A POST also has `Content-Type` and `Content-Length`. The key `auth` adds `Authorization`, and `header_name` adds its header. Hune sends no `Accept-Encoding`, so the server sends no compressed body.

Some paths do not exist in the code. Examples are each route under `/api/v1/admin/`, `/-/reload`, `/-/quit`, `/api/v1/write`, `/api/v1/read` and `/api/v1/otlp/v1/metrics`. Others are `/api/v1/series`, `/api/v1/metadata` and each route of the user interface. The list of the paths of the encoder is one constant, and a policy check reads it (16.18).

- A request never gets a second send after Hune wrote it to a connection, except the case of 8.7.
- The text of an author is never a header, a path or a member, except the final text of 7.55 and the label of 7.56.

### 8d.6 The answer and the limits

An answer with the status `200` holds one JSON object: `status`, `data`, and the optional `warnings` and `infos`. The decoder of `hune-core` reads it with these rules:

- `status` MUST be `success`. `data` MUST have the shape of its request. `query` and `query_range` give `resultType` and `result`. `labels` and `label_values` give an array of texts. `buildinfo` gives an object, and `flags` gives an object of texts.
- `query_range` MUST give `resultType` = `matrix`. `query` gives `matrix`, `vector`, `scalar` or `string` (7.57).
- A series has `metric`, an object of texts, and `values` or `value`, `histograms` or `histogram`. A sample is an array of two items: a time and a text. A time is a JSON number from 0 to 4294967295.999 with 3 decimals at most (7.3). A text of a value is a decimal number, `NaN`, `+Inf` or `-Inf`.
- A label name that comes twice in one `metric`, a sample of another shape, and an unknown `resultType` give `502 source_bad_response`. The decoder finds a label name twice when the name comes the second time.
- The answer MUST have a `Content-Type` that starts with `application/json`, and no `Content-Encoding` other than `identity`. A body that is not valid UTF-8 gives `422 query_error` with `prometheus_error_type` = `null`. The decoder ignores the members that this section does not name, for example the member `stats` of VictoriaMetrics.
- The decoder reads the text of each value into a double at once, so a sample takes 16 bytes in memory.
- The decoder keeps each label name of the answer one time, in a table of at most 256 names. A label of a series holds the place of its name in this table and its value.
- A non-empty array `warnings` gives `422 query_error` with `prometheus_error_type` = `warnings` and the first warning as the message (8d.8). A warning of the server can mean a partial result, for example a store of Thanos that did not answer. `infos` holds hints only, and Hune ignores it.

The caps, in the order of the checks:

| Limit | Rule | Result |
|---|---|---|
| Bytes of the answer | The key `max_result_bytes`. Hune counts the bytes of the body as they arrive and stops at the cap. | `422 query_limit` with `limit` = `max_result_bytes` and `value` = the key. |
| Series | The key `max_series`. Hune sends `limit` = `min(max_series, R) + 1`, with `R` the effective `max_result_rows`. An answer with more than `max_series` series is the overflow. The decoder keeps `max_series` series at most, and it checks each later series before it drops it. | `422 query_limit` with `limit` = `max_series` and `value` = the key. |
| Series or names above `R` | An answer with more than `R` series, or more than `R` names of `labels` or `label_values`, is the overflow of the rows. Hune checks it before the warnings, because a cut answer has the warning of `limit`. | The row error below. |
| Rows | The effective `max_result_rows` (7.2, step 13), named `R`: the samples of a `matrix`, the series of a `vector`, the names of `labels` and of `label_values`. A row that would be number `R + 1` is the overflow. The decoder counts the samples of all the series and the names, and it stops at the sample or the name number `R + 1`. | `422 query_limit` with `limit` = `max_result_rows` and `value` = the effective rows. With `rows_from_ceiling`, `403 ceiling_exceeded` (8d.8). |
| Label names | The series of the answer hold at most 256 distinct label names in all (7.57). The decoder stops at the name number 257. | `422 query_error` with `prometheus_error_type` = `null` and the message of 7.57. |
| Bytes of the decoded answer | The key `max_result_bytes`. A meter counts the bytes that the decoder keeps, before each allocation. A count above the key stops the decoder before the allocation. | `422 query_limit` with `limit` = `max_result_bytes` and `value` = the key. |
| Bytes of the frame | The key `max_result_bytes`. Hune counts for each column name and for each value of the frame the length in bytes of its JSON text, plus 1, before it makes the text. | `422 query_limit` with `limit` = `max_result_bytes` and `value` = the key. |
| Points of a series | The step of 7.51 keeps each series at 11,000 points or fewer. The server refuses more with `bad_data`. | 8d.8. |
| Time | 8d.7. | 8d.8. |

Hune checks the series before the warnings. Thus a cut answer with the warning `results truncated due to limit` gives `query_limit` first. After the warnings, Hune checks the native histograms (7.57), and then the rows and the bytes of the frame. Hune never cuts a result. A result above a cap is an error, and the browser gets no row of it.

The decoder stops at once at the row number `R + 1`, at the label name number 257, and when its meter passes `max_result_bytes`. It does not read the rest of the answer. Thus these three errors come before the checks of the series, of the warnings and of the native histograms. They also come before a fault of the shape later in the answer.

One query keeps at most `max_result_bytes` of answer text and `max_result_bytes` of decoded answer in memory. The meter of the decoder counts each kept text with its length, each sample with 16 bytes, and each list with its capacity. A list grows to twice its capacity, and the meter counts the new capacity before the list grows. The JSON parser copies a string with an escape into its own buffer, and two parsers can be alive. Thus the meter also counts four times the longest string with an escape, before the parse.

Hune drops the text of the answer before it makes the frame, and the frame has at most `max_result_bytes` counted bytes. Thus the admission reserves `2 × max_result_bytes` in the budget `server.max_result_memory_bytes`, as for the other kinds (8.8, C7).

### 8d.7 Time limits and cancellation

- The deadline of the client starts when Hune sends the request. It is the effective `max_execution_time` plus 5 s, as in 8.9. At the deadline, Hune closes the connection and answers `504 query_timeout`, or `403 ceiling_exceeded` when `time_from_ceiling` is true (8d.8).
- The member `timeout` asks the server to stop the query at the effective `max_execution_time`. The server then answers `timeout`, before the deadline of the client.
- The browser aborts a query when the time range, a variable or the page changes (9.8). Hune MUST find the close of the client connection while it waits for the server. It MUST then close the connection to the server at once. The server of Prometheus cancels the context of the request at the close, and its engine stops at its next check of the context.
- A connection that carried a cancelled, dropped or failed request never goes back to the pool.
- At a stop, the queries in flight continue for the time of 14.13. Then Hune closes their connections, and the requests get `503 server_stopping`.
- The log line of a query that the client left has the outcome `cancelled` and the status 499 (14.7).

### 8d.8 Error mapping

Hune maps an error by the HTTP status and the member `errorType` of the answer. The message of a `query_error` is the first line of the member `error` of the answer. Hune cuts it at 1,000 bytes at a character boundary, as in 8.4. A log line never holds it.

| Status, `errorType` or event | Hune code | Members |
|---|---|---|
| The deadline of 8d.7; the status 503 with `timeout` | `504 query_timeout` | `source`, `query_id` |
| The same, when `time_from_ceiling` is true | `403 ceiling_exceeded` | `ceiling` = `max_duration`, `limit` = the effective seconds |
| The row check of 8d.6 | `422 query_limit` | `limit` = `max_result_rows`, `value` = the effective rows |
| The row check, when `rows_from_ceiling` is true | `403 ceiling_exceeded` | `ceiling` = `max_rows`, `limit` = the effective rows |
| The other checks of 8d.6 | `422 query_limit` | `limit` = the name of the key, `value` as 8d.6 gives |
| The status 400, 406 or 422 with a JSON body, for example `bad_data`, `execution`, `cost_limit` or `not_acceptable`; a non-empty `warnings` | `422 query_error` | `source`, `prometheus_error_type`, `query_id` |
| The status 413, 414 or 431: a proxy refuses a long request | `422 query_error` | `source`, `prometheus_error_type` = `null`, `query_id` |
| A native histogram sample, more than 256 label names, a text that is not valid UTF-8 (7.57) | `422 query_error` | `source`, `prometheus_error_type` = `null`, `query_id` |
| The status 401; a status 3xx; the status 404 on a path of 8d.5; a failed certificate check; a failed check of the probe | `502 source_misconfigured` | `source` |
| The status 403 | `502 source_access_denied` | `source`, `query_id` |
| The status 499 with `canceled` | no answer: the client left (8d.7) | none |
| The status 500, 502, 503 or 504 with another `errorType` or with no JSON body; `internal`, `unavailable`; a refused, reset or timed-out connection; a TLS fault other than the certificate check | `503 source_unavailable` | `source` |
| The status 429 | `503 source_unavailable` | `source` |
| An answer that breaks 8d.6; another status | `502 source_bad_response` | `source`, `query_id` |

- `prometheus_error_type` is the member `errorType` of the answer when it matches `^[a-z0-9_]{1,32}$`, else `null`. It is `warnings` for a non-empty `warnings`. VictoriaMetrics writes the status as `errorType`, for example `422`.
- VictoriaMetrics answers a query past its `timeout` with the status 422, so Hune gives `422 query_error` for it and not `504 query_timeout`.
- The member `limit` of `query_limit` has these values for this kind: `max_result_rows`, `max_result_bytes` and `max_series`. A Prometheus source gives no `query_memory_limit`.
- A query never gets a retry after a send (8d.5).
- The members of `ceiling_exceeded` are `action`, `ceiling` and `limit` (6.8, 11.36). A ceiling of 0 gives `403 ceiling_exceeded` before Hune sends a request, as in 8.5.
- A `query_error` of a source of this kind has the member `prometheus_error_type` and no other code member of 6.8.
- `source_misconfigured` and `source_unavailable` change the state of the source (8d.11). The statuses 413, 414, 429 and 431 change no state, so a viewer with long values cannot mark a source down.

### 8d.9 Connections and admission

- Each source has one pool of HTTP/1.1 connections with the rules of 8.7. The pool keeps at most `max_concurrent` idle connections and closes an idle connection after 5 s. Prometheus keeps an idle connection for 5 minutes or more, so Hune closes it first.
- The admission of 8.8 applies to each panel query, options query, annotation query and preview of a Prometheus source. It uses the keys `max_concurrent`, `queue_wait` and `max_concurrent_per_subject` of the block. The probe takes no permit.

### 8d.10 Attribution

- `query_id` is a UUID version 7 for each query, as in 8.10. The frame, the error members and the log line `query.run` give it.
- The HTTP API of Prometheus has no member for a comment or a query id. The server can log the address of Hune and the header `User-Agent`. The log of Hune never holds the query text, only its SHA-256 (12.15). The hash covers the final text of 7.55, or the request of 7.56 in the form `label_values(<selector>, <label>)` after the expansion.

### 8d.11 Probe and state of a source

At start, and then every 30 s, Hune runs a probe on each source. The start does not wait for it, and the readiness does not depend on it (14.4). The deadline of the whole probe is `connect_timeout` plus 5 s. A probe writes no `query.run` line. Each answer of the probe has 1 MiB at most, whatever the keys of the block: the answer of `flags` has about 6 KiB.

The probe runs these checks in this order. The first failure gives the state and the reason, and the later checks do not run.

| Check | Request | It passes when |
|---|---|---|
| P0 | `buildinfo` | The status is 200 and `data.version` is a text of 1 to 64 bytes. |
| P1 | `query` with `query=vector(1)` and no `time`, so the server takes its own time | The answer is a `vector` with one series, no label and the value `1`. |
| P2 | `flags`, only with `flags_check = "required"` | The object `data` holds the four flags of the table below, each with the text `false`. The flag `enable-feature` is absent, or it holds none of the names of the table. |

| Flag | It turns on |
|---|---|
| `web.enable-admin-api` | The routes under `/api/v1/admin/`: delete of series, snapshot, clean of tombstones. |
| `web.enable-lifecycle` | `/-/reload` and `/-/quit`. |
| `web.enable-remote-write-receiver` | `/api/v1/write`: a write of samples. |
| `web.enable-otlp-receiver` | `/api/v1/otlp/v1/metrics`: a write of samples. |
| `enable-feature` with `remote-write-receiver` or `otlp-write-receiver` | The same receivers, in the older form of version 2. |

| State | When |
|---|---|
| `unknown` | Before the first result of the probe. |
| `up` | Each check passed. |
| `misconfigured` | A check failed with an answer of the server: P2, a status 3xx, a status 4xx other than 408 and 429, an answer that breaks the shape of a check, or a failed certificate check. |
| `down` | The probe failed for another reason, or a query got `source_unavailable` after the last good probe. |

- A query on an `unknown` source waits for the first probe, within `queue_wait`. One probe runs at a time.
- A query on a `misconfigured` source fails at once with `502 source_misconfigured`. Hune sends nothing to the server until a probe succeeds. The pool closes its idle connections at the change.
- A later probe that fails for another reason, for example a timeout or the status 503, sets `down`. It does not succeed, so the queries still fail with `502 source_misconfigured`.
- A query on a source that has passed no probe since the start sends nothing to the server. It gets `503 source_unavailable`. This is the case of a source whose first probe met a fault.
- A query checks the state again when it gets its permits of 8.8, because the wait can last `queue_wait`.
- A query on a `down` source that has passed a probe still goes to the server. A success sets the state `up` only when the last probe passed. A query never moves a `misconfigured` source to another state: only a probe that passes does.
- A change of state writes the log line `source.up`, `source.down` or `source.misconfigured` and sets the metric `hune_source_up` (14.7, 14.8). The line `source.misconfigured` has the check, for example `P2`, and the name of the first flag that fails in the field `reason`.
- The versions of the compatible servers are not comparable, so a Prometheus source never writes `source.version_unsupported`. The check P1 is the check of the API.

What the check P2 proves, and what it cannot prove. The answer of `flags` is the set of the flags of the process that answered, at the time of the probe. When P2 passes, that process has no write route and no admin route on. A request to such a route gets an error, also with the credential of Hune. P2 cannot prove these points:

- A load balancer can send each request to another process. The probe sees one of them each time.
- A restart can change the flags between two probes, for 30 s at most.
- A proxy in front of the server can serve other routes, for example a remote write path of its own.
- The credential of Hune can be valid on another server or another port.
- VictoriaMetrics has no `flags` route, and Grafana Mimir answers an empty object. Thanos Query has other flags. For these servers, the block sets `flags_check = "none"`, the start gives the warning W12, and the contract of 8d.12 is the only guard.

Hune never calls a write route to test it, because a call of a write route is a write.

### 8d.12 The read-only contract of the server

The server of a Prometheus source has no read-only account, so this paragraph is the contract of its routes. Section 12.21p refers to it. The operator MUST make these points true:

- The process has no write route on. For Prometheus, the four flags of 8d.11 are off, and the block sets `flags_check = "required"`.
- Only Hune, or a proxy that lets through only the requests of 8d.5, reaches the port of the server from the network of Hune.
- The credential of Hune, if any, is its own, and no other application uses it.
- A server with tenants gives Hune a tenant that holds only the data of the dashboards.

The flags of Prometheus are off by default. A start command with none of the four flags meets the first point. Example of a proxy rule for nginx in front of a server with the write routes on:

```nginx
location ~ ^/api/v1/(query|query_range|labels|status/buildinfo|status/flags)$ { proxy_pass http://prometheus:9090; }
location ~ ^/api/v1/label/[A-Za-z_][A-Za-z0-9_]*/values$ { limit_except GET { deny all; } proxy_pass http://prometheus:9090; }
location / { return 403; }
```

The table gives each hazard, what the client does, and what closes it on the server. The client column is a defence in depth. The last column is the boundary.

| Hazard | The client | The server and the network |
|---|---|---|
| A write of samples | The closed list of requests (8d.5) | No remote write and no OTLP receiver (P2); the proxy |
| A delete of series, a snapshot | The closed list | No admin API (P2); the proxy |
| A stop or a reload of the server | The closed list | No lifecycle API (P2); the proxy |
| Another host | The host of `url`; no redirect | The network of the operator |
| Cost on the server | The step of 7.51, `limit`, `timeout`, the deadline, the admission | The flags `query.timeout`, `query.max-samples` and `query.max-concurrency` of the server |
| Content of the series | `source.query` (11.36p) | A server or a tenant that holds only the data of the dashboards |

The test of 16.9p checks the contract on a real Prometheus. A plain client with the credential of Hune tries each write call, and each one fails. The calls are a POST to `/api/v1/admin/tsdb/snapshot`, `/api/v1/admin/tsdb/delete_series`, `/-/reload`, `/-/quit`, `/api/v1/write` and `/api/v1/otlp/v1/metrics`. Then a second server with the four flags on gives the state `misconfigured` with the check P2.

### 8d.13 Supported versions: Prometheus and the compatible servers

- Hune supports each Prometheus 3.x release that the Prometheus project still supports at the date of a Hune release. At the date of this document, these are 3.13 and the newer releases. Prometheus 2.53 is at its end of life. Prometheus 3.2 and newer take the member `limit` of `query` and `query_range`.
- The CI tests the newest Prometheus 3.x release and the newest VictoriaMetrics release (16.9p). Each image has a tag and a digest in `tests/images.lock`.
- VictoriaMetrics takes the requests of 8d.5, except `flags`. It needs `flags_check = "none"`. Its language MetricsQL reads more forms than PromQL. Hune sends the PromQL text, and the server reads it.
- VictoriaMetrics 1.157.0 differs on these points, measured for this section. It ignores `limit` on `query` and `query_range`, so the byte cap bounds the answer.
  - It ends a comment at LF only, where Prometheus ends it at LF or CR. A text of Hune holds no CR (4.16, 7.7), so the two servers read the same comments.
  - It gives a `vector` for a scalar, and an empty `vector` for a string. It drops a `NaN` sample, also at the import. It answers `/api/v1/status/flags` with the status 400. Its points cap is 30,000 for each series. Its `buildinfo` gives the fixed version `2.24.0`. It serves an admin snapshot and `/-/reload` with no flag, so only the network guards them (8d.12).
- Grafana Mimir, Thanos Query and Cortex copy the HTTP API. The CI does not test them. Mimir needs the prefix `/prometheus` in `url` and the tenant header `X-Scope-OrgID`. Thanos Query takes the tenant header `THANOS-TENANT`. Both need `flags_check = "none"`.

### 8d.14 Known limits

- Prometheus has no account and no role. The read-only rule rests on the routes and on the network (8d.12).
- Hune sets one credential for all viewers. It filters no series by subject (12.18). The access is `source.query` on the source (11.36p).
- A value of a variable enters a matcher value only. A variable cannot give a duration, a metric name, a function or a number. A panel that needs one uses a fixed text, or one panel for each case. The macros of 7.54 give the durations of the range.
- The page draws no native histogram (7.57).
- A frame has at most 256 label columns (7.57). An answer whose series hold more label names is an error, and the author aggregates the series first.
- The legend of Grafana is the property `display_name` of the field (7.57). The display names of Hune put the metric name in the label list.
- A warning of the server is an error (8d.6). A query that gets a warning on each run shows an error on each run.
- Hune does not send compressed bodies and does not ask for them.
- A query that ends at the same time as a failed probe can set the state `up` until the next probe, 30 s at most. It never undoes a `misconfigured` verdict, and the gate of 8d.11 still refuses the queries of a source that passed no probe.
- Some texts take a time that grows with the square of their length on the server of Prometheus 3.16.0. An example is a sum of 20,000 terms. During that work it stops neither at `timeout` nor at a close of the connection. The key `max_query_size` is thus 64 KiB at most (13.12p). A text of 16 KiB, the reference value, takes about 1 s at most.
- The time zone of the dashboard does not move the times of a range query (7.51).

### 8d.15 The client interface

The interface is the only way from the logic of the source to the server. It has one operation that sends one request of the closed enum. It has no operation that takes a path or a method of a caller. The logic of the source is generic over the interface. The real client implements it with the connections of 8.7. The unit tests implement it with a fake client that returns scripted answers, errors and delays.

```rust
/// One request that Hune can send (8d.5). The enum is closed: no other request exists.
pub enum PromRequest {
    Query { query: String, time: Option<TimeText>, timeout_s: u32, limit: u32 },
    QueryRange { query: String, start: TimeText, end: TimeText, step: TimeText, timeout_s: u32, limit: u32 },
    Labels { start: TimeText, end: TimeText, limit: u32 },
    LabelValues { label: LabelName, selector: Option<String>, start: TimeText, end: TimeText, limit: u32 },
    BuildInfo,
    Flags,
}

/// The narrow client of a Prometheus source. No method writes data.
pub trait PromClient: Send + Sync {
    /// Sends one request and reads the body, with at most `max_body` bytes and the deadline of 8d.7.
    fn send(&self, request: &PromRequest, max_body: u64, deadline: Instant)
        -> impl Future<Output = Result<PromAnswer, PromError>> + Send;
}

/// The status and the body of one answer, before the decoder of `hune-core`.
pub struct PromAnswer { pub status: u16, pub content_type: Option<String>, pub body: Vec<u8> }
```

- `PromError` has a class: `Network`, `Tls`, `Certificate`, `Timeout`, `TooLarge`, `Redirect` (with the status), `Encoding`, `Request` or `Closed`. The error map of 8d.8 reads the class, the status and the decoded body.
- The method and the path of each variant are one constant table of the module. The policy check of 16.18 reads it.
- The decoder of the answer and the frame builder are pure functions of `hune-core` (8d.2). The fuzz target `prom_answer_decode` (16.16) gives them random bytes.

## 8e. MySQL and MariaDB data source

### 8e.1 Scope and status

The kind `mysql` is the fifth kind of data source. It follows the steps of 8.14. This section gives the client, the limits, the probe and the account of the kind. Section 7 gives its dialect (7.60 to 7.66) and its frame types (7.67, 7.68). Section 13 gives its keys (13.12e).

- One kind serves MySQL and MariaDB. Both speak the MySQL client protocol. The client finds the product in the version text of the handshake (8e.4). The product changes only the client: the time limit, the version check and the form of the grants (8e.13, 8e.15). The page shows the kind as "MySQL".
- The document format does not change. A panel or a variable of a MySQL source has the same member `data.query` or `query` as the other SQL kinds (4.15). The member `source` holds the id of a `mysql` block. There is no new `format_version` (4.42).
- A MySQL source reads data. It never writes data, never calls a stored procedure and never reads a file of the client or of the server. It never opens a connection to another host than its `host` and `port`.
- This section is the design for the milestone MMY (18.10d). The security choices of this section are open questions (19.42). Each open question has the default that this section states.
- The client is code of Hune on the MySQL client protocol. It uses no MySQL crate. 8e.17 gives its parts and the measure that chose it.

### 8e.2 Declaration and code

Each source is a labelled block `mysql "<id>" { ... }` of the configuration (13.12e). The file has 1 to 64 source blocks in all, of each kind of 8.2. An id is unique across the kinds (13.14, C11). The id is the value of the member `source` in a document and the ProcurAuth node `source:<id>` (11.15).

The code follows the rules of 8.1 and 8.14:

- The crate `hune-source` gets the variant `AnySource::MySql(MySqlSource)`, the variant `PreparedQuery::MySqlSql { sql }` and the value `SourceKind::MySql`. The enum stays an enum, with no `dyn` (R8).
- The crate `hune-core` gets the dialect `mysql` (7.60 to 7.66) and the rule of 7.68. It does no I/O.
- The crate `hune-source` holds the module `mysql`. The module has the codec of the protocol, the login, the connections and the pool. It also has the run of a query, the decode of the rows (7.67), the cancel, the error map and the probe. The codec is a set of pure functions of bytes, with a fuzz target (16.16).
- The client adds no crate. It uses `tokio`, `rustls`, `tokio-rustls` and `sha2` of the workspace, and `ring` for the SHA-1 of `mysql_native_password`. `ring` is already the provider of `rustls`, so the graph of the binary does not change (17.9).
- The trait `DataSource` has no method that writes data. No function of the client sends a text of a caller by `COM_QUERY`. Each text of `COM_QUERY` is a constant of Hune, with integers that Hune writes (8e.6).

### 8e.3 The security model

The read-only rule holds on four sides. The account cannot write. The session is read-only, and each query runs in a read-only transaction. The text of the query can only be a read, and the protocol carries one statement. The table gives the ten rules. Each rule has a test in 16.9d.

| # | Rule | Where |
|---|---|---|
| 1 | The configuration is closed and strict. A secret comes only from `_env` or `_file`. No environment variable and no option file (`my.cnf`, `.mylogin.cnf`) has an effect. | 13.2, 13.5, 13.12e, 13.23 |
| 2 | The account is read-only by its grants: `SELECT` only, on named databases or tables, and no role. The probe reads `SHOW GRANTS FOR CURRENT_USER()` and refuses an account that can do more. | 8e.13, 8e.14 |
| 3 | Each connection pins its session: `sql_mode`, the character sets, `time_zone` and `transaction_read_only = ON`. Hune reads the values back on each new connection and after each reset. | 8e.5 |
| 4 | Each query runs in `START TRANSACTION READ ONLY` and ends with `ROLLBACK`. The server refuses each write to a table in such a transaction, also the write of a stored function that a view calls. A schema change commits the transaction first, so the grants and the grammar refuse it. | 8e.6 |
| 5 | The SQL goes in one `COM_STMT_PREPARE`, so a second statement is impossible. The client never sets `CLIENT_MULTI_STATEMENTS` and never sets `CLIENT_LOCAL_FILES`. | 8e.4, 8e.6 |
| 6 | The grammar is closed: the lexer refuses executable comments and hints, and the statement check refuses the first words, the words, the variables and the functions of 7.65. | 7.61, 7.65 |
| 7 | The result has a hard cap on rows and on bytes. The query has a time limit on the server and a deadline in the client, with `KILL QUERY` from a second connection. | 8e.7, 8e.8 |
| 8 | The client sends only the commands of the closed list of 8e.17. It sends no file, and it answers no request of the server for a file. | 8e.17 |
| 9 | The link uses TLS with the configured CA file and a name check. The login uses only the plugin of the key `auth_plugin`. A password goes in clear text only inside TLS. | 8e.4 |
| 10 | No SQL text, value, row, grant line or secret goes to a log, a metric or a span. A log line holds the error number of MySQL and the SHA-256 of the SQL only. | 12.15 |

### 8e.4 Connection, TLS and login

- Hune reads no `MYSQL_*` or `MARIADB_*` variable, no option file and no login path file. It builds the connection from the keys of the block only (13.23).
- The connection goes to the `host` and the `port` of the block. A DNS name resolves at each new connection. Hune tries each address in order. It never uses a second host, a Unix socket, a named pipe or a proxy.
- The server sends the handshake (protocol version 10). Hune reads the version text, the connection id, the scramble of 20 bytes, the capability flags and the name of the plugin. A protocol version other than 10, or a scramble of another length, stops the connection. At the login, it gives `502 source_misconfigured` and the state `misconfigured`, because the server is not a supported product.
- The version text gives the product. A text that holds `-MariaDB` is MariaDB. Else the server is MySQL. 8e.15 gives the versions that the probe accepts.
- With `tls_mode = "verify-full"`, Hune sends `SSLRequest` and makes the TLS session before it sends a byte of the login. It uses TLS 1.2 or TLS 1.3 by `rustls` with the provider `ring`, and only the certificates of `ca_file` as trust roots. Hune checks the certificate against the `host` of the block and sends this name in SNI. No key sets another name, and no key skips a check. Hune sends no client certificate. A server with no TLS stops the connection with `502 source_misconfigured`.
- With `tls_mode = "disable"`, the link has no TLS. Section 13 gives the warning for a host that is not a loopback address (W8), and the contradiction for `caching_sha2_password` (C30).
- Hune sends `HandshakeResponse41` with the capability flags `CLIENT_PROTOCOL_41`, `CLIENT_SECURE_CONNECTION`, `CLIENT_PLUGIN_AUTH`, `CLIENT_PLUGIN_AUTH_LENENC_CLIENT_DATA`, `CLIENT_CONNECT_WITH_DB`, `CLIENT_TRANSACTIONS`, `CLIENT_DEPRECATE_EOF`, and `CLIENT_SSL` with TLS. It never sends `CLIENT_LOCAL_FILES`, `CLIENT_MULTI_STATEMENTS`, `CLIENT_MULTI_RESULTS`, `CLIENT_COMPRESS`, `CLIENT_CONNECT_ATTRS` or `CLIENT_QUERY_ATTRIBUTES`. The character set of the handshake is 45 (`utf8mb4_general_ci`). The database is the key `database`. The flags of `SSLRequest` and of `HandshakeResponse41` are equal, because the server reads the flags of the first packet.
- The login uses the plugin of the key `auth_plugin`, and only this plugin. With `caching_sha2_password`, Hune sends the SHA-256 scramble. When the server asks for the full login (the byte 4), Hune sends the password and a NUL inside TLS. It never asks for the RSA key of the server. With `mysql_native_password`, Hune sends the SHA-1 scramble of the protocol.
- An `AuthSwitchRequest` to the plugin of the key gets the answer of that plugin. A switch to any other plugin stops the login with `502 source_misconfigured`. Examples of refused plugins: `mysql_clear_password`, `sha256_password`, `dialog`, `client_ed25519`, `parsec`, `authentication_ldap_sasl_client`.
- The connection setup, TLS, the login and the session of 8e.5 must end within `connect_timeout`. Past it, the query gives `503 source_unavailable`.
- TCP keepalive is on, and the Nagle delay is off.
- Each packet starts with its length and a sequence id. Hune reads the header first. A sequence id other than the next one stops the connection with `502 source_bad_response`.
- An ERR packet with the sequence id 0 is an exception: MySQL sends the error 4031 by itself when it closes an idle connection. Hune reads it as a lost connection (8e.6, step 4). A length above the cap of the step (8e.7) stops the connection before Hune reads the body.

### 8e.5 The session

After the login, and after each `COM_RESET_CONNECTION` (8e.10), Hune sends one `SET SESSION` statement and then reads the values back. The statement holds the values of the table, as constants of Hune.

| Variable | Value | Reason |
|---|---|---|
| `sql_mode` | `ONLY_FULL_GROUP_BY,STRICT_TRANS_TABLES,NO_ZERO_IN_DATE,NO_ZERO_DATE,ERROR_FOR_DIVISION_BY_ZERO,NO_ENGINE_SUBSTITUTION` | The default of MySQL 8.4. It has no `ANSI_QUOTES`, no `NO_BACKSLASH_ESCAPES` and no `PIPES_AS_CONCAT`, so the lexer of 7.61 reads the text as the server does. |
| `character_set_client`, `character_set_connection`, `character_set_results` | `utf8mb4` | A multibyte character never hides a quote mark (7.61), and each text arrives as UTF-8 (7.67). |
| `time_zone` | `+00:00` | The macros and the `TIMESTAMP` values are in UTC (7.63, 7.67). The same SQL gives the same result on each instance (7.3). |
| `transaction_read_only` | `ON` | The session side of the read-only rule. |
| `sql_select_limit` | `18446744073709551615` | The largest value. A smaller global value cuts each result with no error, and Hune never cuts a result (8e.7). |
| `transaction_isolation` | `REPEATABLE-READ` | With `SERIALIZABLE`, InnoDB reads each row of an explicit transaction with a shared lock. Each query of Hune is such a transaction, so a global `SERIALIZABLE` would block the writers of the tables. |

The setup check (M0 of 8e.13) reads `@@sql_mode`, the three character sets, `@@time_zone`, `@@transaction_read_only`, `@@sql_select_limit` and `@@transaction_isolation` with one `SELECT` of constants. A value that differs from the table closes the connection, and the state of the source becomes `misconfigured`. `sql_mode` compares as a set of names, so the order of the server does not matter. A server that refuses the `SET SESSION` statement gives the same result.

A query cannot change these values. The statement check refuses `SET` as a first word, the hints and the executable comments (7.61, 7.65). `SET_VAR` exists only in a hint.

### 8e.6 The query

The SQL of a caller goes in one `COM_STMT_PREPARE`, and nowhere else. Each text of `COM_QUERY` is a constant of Hune. These are all the texts that Hune sends by `COM_QUERY`:

| Text | Use |
|---|---|
| The `SET SESSION` statement of 8e.5 | The pins of a session. |
| `SET SESSION max_execution_time = <n>` (MySQL) or `SET SESSION max_statement_time = <s>` (MariaDB) | The time limit of one query. `<n>` is an integer of milliseconds. `<s>` is an integer of seconds. |
| `START TRANSACTION READ ONLY` | The start of each query. |
| `ROLLBACK` | The end of each query. |
| `KILL QUERY <id>` | The cancel of 8e.8. `<id>` is the integer connection id of the handshake. |
| The statements of 8e.13 | The setup check and the probe. |

One query does these steps:

1. It passes the admission of 8.8 (8e.11).
2. It takes a connection from the pool, or opens one (8e.10).
3. It starts the deadline of 8e.8.
4. It sends the time limit: `max_execution_time` is the effective `max_execution_time` in milliseconds on MySQL, and `max_statement_time` is the same value in seconds on MariaDB. A transport failure here, on a reused connection, makes Hune open a new connection and start again one time. After this step, Hune never sends the query again.
5. It sends `START TRANSACTION READ ONLY`.
6. It sends `COM_STMT_PREPARE` with the final SQL (7.2, step 12) and the attribution comment of 8e.12 before it.
7. It reads the answer: the parameter count and the column definitions. A parameter count other than 0 stops the query with `422 query_error`, with `mysql_code` set to `null`. A column of a type that 7.67 refuses stops the query here in the same way. A syntax error, or a table that does not exist, also stops it here (8e.9).
8. It sends `COM_STMT_EXECUTE` with no parameter, no cursor and the iteration count 1.
9. Hune reads each row as it arrives. It decodes the row by 7.67, adds the row to the columns, and updates the counts of 8e.7. A row above a cap stops the query (8e.7). The column definitions of the answer MUST have the types of step 7, else the query stops with `502 source_bad_response`.
10. At the end of the rows, it makes the frame (7.16). It sends `COM_STMT_CLOSE` and `ROLLBACK`, and it puts the connection back in the pool (8e.10).
11. It releases the permits.

A text that is longer than `max_query_size` gives `422 query_error` with `mysql_code` set to `null`, before any connection. The server checks `sql_too_large` before (7.13), so this second check is a guard.

After an error, Hune reuses the connection only in one case. The error is an ERR packet of the server before step 8, or a stop of Hune before step 8. Examples of such a stop are a column of a type that 7.67 refuses, and a parameter. In both cases `COM_STMT_CLOSE` and `ROLLBACK` MUST succeed within 2 s. In each other case, Hune closes the connection. This includes a cap, a deadline, a client that left, a transport failure and a protocol fault.

The text that Hune sends in step 6 is the attribution comment (8e.12), a line end, and the final SQL. The SQL is the text that the checks of 7.65 accepted. The comment is not part of the size limit of `max_query_size`.

### 8e.7 The answer and the limits

| Limit | Rule | Result |
|---|---|---|
| Rows | The effective `max_result_rows` (7.2, step 13). Hune reads one row more than the limit. The extra row is the overflow. | `422 query_limit` with `limit` = `max_result_rows` and `value` = the effective rows. With `rows_from_ceiling`, `403 ceiling_exceeded` (8e.9). |
| Bytes | The key `max_result_bytes`. Hune counts for each value the length in bytes of its compact JSON text (7.16), plus 1. It checks the count after each row. | `422 query_limit` with `limit` = `max_result_bytes` and `value` = the key. |
| One packet | A packet of a row holds `max_result_bytes` plus 1 MiB at most, after the join of its parts of 16 MiB. A packet of another step holds 1 MiB at most. | `422 query_limit` with `limit` = `max_result_bytes` and `value` = the key. Another step gives `502 source_bad_response`. |
| Columns | 4,096 columns at most. A `SELECT` can give more, for example with constants. Hune then closes the connection with no kill, because the statement did not run. | `422 query_error` with `mysql_code` set to `null` |
| Time | 8e.8. | 8e.9. |
| SQL size | The key `max_query_size`, on the final SQL without the comment (7.13). | `422 sql_too_large` |

Hune never cuts a result. A result above a cap is an error, and the browser gets no row of it. When a cap stops the query, Hune sends `KILL QUERY` (8e.8) and closes the connection. MySQL has no limit of its own on the rows or the bytes of a result. Thus the cap of the client is the only cap.

One query keeps at most `max_result_bytes` of frame and one packet in memory. The results in flight of one source take at most `max_concurrent × 2 × max_result_bytes`. The admission reserves this memory in the budget `server.max_result_memory_bytes` (8.8). One packet is outside the budget, as one message of PostgreSQL is (8a.15).

### 8e.8 Time limits and cancellation

- The deadline starts at step 3 of 8e.6. It is the effective `max_execution_time` plus 5 s. At the deadline, Hune sends `KILL QUERY`, closes the connection, and answers as 8e.9 says.
- The server limit is the effective `max_execution_time`. MySQL applies `max_execution_time` to a read-only `SELECT`, also in a prepared statement. MariaDB applies `max_statement_time` to each statement. The server stops first with the error 3024 (MySQL) or 1969 (MariaDB).
- `KILL QUERY <id>` goes on the kill connection of the source, with the same account, the same TLS rules and the same `connect_timeout`. The kill connection goes to the IP address of the query connection, not to a new address of `host`. The certificate check and SNI still use `host`.
- Each connection reads the identity of its server after the pins: `SELECT @@server_uuid` on MySQL, and `SELECT @@hostname, @@server_id` on MariaDB. A kill goes only on a kill connection with the identity of the query connection. Behind one address, a balancer can send a new connection to another server: Hune closes such a kill connection and tries again, four times at most. Thus a kill never stops a statement on another server.
- The id of the kill is the connection id of the handshake of the query connection. An account can kill the statements of its own connections with no privilege.
- Each source keeps one kill connection. Hune opens it at the first kill, and closes it after 60 s with no kill. One `KILL QUERY` runs at a time on it. The wait for the turn and the kill share the time limit `connect_timeout`. When the kill connection fails, Hune opens a new one and sends the kill one more time.
- A kill is done when the server answers OK, or the error 1094 because the statement already ended. MySQL and MariaDB do not stop a statement when the client closes its connection. Thus, after a kill that is not done, Hune keeps the permits of the query until the server limit passes, plus 1 s. The server limit counts from `COM_STMT_EXECUTE`, the start of the statement. The server then never runs more statements of the source than `max_concurrent`.
- A close of the TCP connection alone does not stop a statement that sends no row: the server sees the close only when it writes. The measure of 8e.15 gives the times. Thus Hune sends `KILL QUERY` before it closes the connection.
- The browser aborts a query when the time range, a variable or the page changes (9.8). Hune MUST find the close of the client connection while it waits for the server. It MUST then send `KILL QUERY` at once and close the connection.
- The statement MUST leave the process list within 2 s after the client closes its connection. The test MY05 proves it on a kept HTTP/1.1 connection.
- A connection that carried a killed or dropped query never goes back to the pool. Its id is never used again for a kill, so a late kill cannot stop the query of another connection.
- At a stop, the queries in flight continue for the time of 14.13. Then Hune sends the kills, closes the connections, and the requests get `503 server_stopping`. Step 5 of 14.13 waits for the kills on their way, within its 1 s.
- The log line of a query that the client left has the outcome `cancelled` and the status 499 (14.7).

### 8e.9 Error mapping

Hune maps an error by the error number of the ERR packet, never by the message. The member `message` of `query_error` is the first line of the message of the server, cut to 1,000 bytes (6.7).

| Error number or event | Hune code | Members |
|---|---|---|
| 3024 `ER_QUERY_TIMEOUT` (MySQL), 1969 `ER_STATEMENT_TIMEOUT` (MariaDB); 1317 `ER_QUERY_INTERRUPTED` when Hune did not send the kill for a client that left; the client deadline (8e.8) | `504 query_timeout` | `source`, `query_id` |
| The same, when `time_from_ceiling` is true | `403 ceiling_exceeded` | `ceiling` = `max_duration`, `limit` = the effective seconds |
| 1205 `ER_LOCK_WAIT_TIMEOUT` | `504 query_timeout` | `source`, `query_id` |
| The row check of 8e.7 | `422 query_limit` | `limit` = `max_result_rows`, `value` = the effective rows |
| The row check, when `rows_from_ceiling` is true | `403 ceiling_exceeded` | `ceiling` = `max_rows`, `limit` = the effective rows |
| The byte check of 8e.7; a packet of a row above its cap | `422 query_limit` | `limit` = `max_result_bytes`, `value` = the key |
| 1037 `ER_OUTOFMEMORY`, 1038 `ER_OUT_OF_SORTMEMORY`, 1041 `ER_OUT_OF_RESOURCES`, 1114 `ER_RECORD_FILE_FULL`, 3170 `ER_CAPACITY_EXCEEDED` | `422 query_memory_limit` | none |
| 1142 `ER_TABLEACCESS_DENIED_ERROR`, 1143 `ER_COLUMNACCESS_DENIED_ERROR`, 1044 `ER_DBACCESS_DENIED_ERROR` in a query, 1227 `ER_SPECIFIC_ACCESS_DENIED_ERROR`, 1370 `ER_PROCACCESS_DENIED_ERROR` | `502 source_access_denied` | `source`, `query_id` |
| 1045 `ER_ACCESS_DENIED_ERROR` and 1044 or 1049 `ER_BAD_DB_ERROR` at the login; a refused plugin; a server with no TLS for `verify-full`; a failed certificate check (8e.4); a failed setup check or probe check of 8e.13 | `502 source_misconfigured` | `source` |
| 1040 `ER_CON_COUNT_ERROR`, 1203 `ER_TOO_MANY_USER_CONNECTIONS`, 1226 `ER_USER_LIMIT_REACHED`, 1053 `ER_SERVER_SHUTDOWN`, 1927 `ER_CONNECTION_KILLED`, 1290 `ER_OPTION_PREVENTS_STATEMENT` at the login; a refused, reset or timed-out connection; a TLS fault other than the certificate check | `503 source_unavailable` | `source` |
| A value that does not decode (7.67); a packet that breaks 8e.4 or 8e.17 | `502 source_bad_response` | `source`, `query_id` |
| A column of a type that 7.67 refuses | `422 query_error` | `source`, `mysql_code` = `null`, `query_id` |
| 1792 `ER_CANT_EXECUTE_IN_READ_ONLY_TRANSACTION` | `422 query_error` | `source`, `mysql_code`, `query_id` |
| Any other error number, for example 1064 `ER_PARSE_ERROR`, 1146 `ER_NO_SUCH_TABLE`, 1054 `ER_BAD_FIELD_ERROR`, 1153 `ER_NET_PACKET_TOO_LARGE` | `422 query_error` | `source`, `mysql_code`, `query_id` |

- A query that the client left gives no answer (8e.8). Hune knows this case only from its own kill for a client that left.
- The message of `source_unavailable` is a fixed English text, with the error number when there is one. The message of `source_misconfigured` is one fixed English text for the viewer. The reason, for example `M1` and the line number of a grant, goes to the log line `source.misconfigured` only. No message of these two codes holds text of the server, because a grant line of MariaDB can hold the hash of the password (8e.13). The messages of `query_error` and `query_memory_limit` hold the first line of the server message, cut to 1,000 bytes.
- The message of `source_access_denied` is a fixed English text with the error number. The text of the server names the account and the address of Hune.
- The member `limit` of `query_limit` has two values for this kind: `max_result_rows` and `max_result_bytes`.
- The members of `ceiling_exceeded` are `action`, `ceiling` and `limit` (6.8). A ceiling of 0 gives `403 ceiling_exceeded` before Hune sends the query, as in 8.5.
- A `query_error` of a source of this kind has the member `mysql_code` and no other code member of 6.8.
- The code 1792 shows that a text tried to write. It means that the checks of 7.65 let it pass, or that a stored function that a view calls tried to write. The log line `query.run` has the outcome `sql_error` and the field `mysql_code`.
- `source_misconfigured` and `source_unavailable` change the state of the source (8e.13). An error of a statement of a query never changes the state.

### 8e.10 Connection pool

- Each source has one pool of at most `max_concurrent` connections. The probe has its own connection, and the kills use one more connection. A source thus holds `max_concurrent + 2` connections at most. The operator sets `MAX_USER_CONNECTIONS` of the account to this number or more (8e.14).
- The pool keeps at most `max_concurrent` idle connections. It closes an idle connection after 60 s, and a connection that is older than 1 hour when the connection goes back. The idle time is below the `wait_timeout` of a usual server (8 hours).
- A connection that leaves the pool for a query gets `COM_RESET_CONNECTION`. The server then gives the session the global values again, removes the prepared statements and the user variables, and ends the transaction. Hune sends the pins of 8e.5 again and reads them back before the query. A failure of one of these steps closes the connection.
- The whole checkout has the time limit `connect_timeout`: the resets of the idle connections and the open of a new one. A reset that passes this limit closes each idle connection of the pool, because they share the same link. The query then gets `503 source_unavailable`.
- A new connection does the TCP connect, the TLS handshake, the login and the session of 8e.5 within `connect_timeout`.
- A connection never goes back to the pool in the cases of 8e.6 and 8e.8 that close it.
- Hune supports a direct connection to the server. A proxy that shares one server connection between clients is not supported, for example ProxySQL with its multiplex option. The pins of the session and the connection id of a kill need one server session for each connection.

### 8e.11 Admission control

The admission of 8.8 applies to each panel query, options query, annotation query and preview of a MySQL source. It uses the keys `max_concurrent`, `queue_wait` and `max_concurrent_per_subject` of the block. The pool of 8e.10 has the size of the semaphore of the source. A permit thus gives a connection, or the right to open one. The probe takes no permit. The metrics of 14.8 apply with the label `source`.

### 8e.12 Attribution

- `query_id` is a UUID version 7 for each query, as in 8.10. The frame, the error members and the log line `query.run` give it.
- The attribution comment is the first line of the text of step 6 of 8e.6. It is a block comment with compact JSON, with the members and the rules of 8a.11:

```text
/*hune {"app":"hune","kind":"panel","uid":"nodes","panel":4,"query_id":"019a6b3c-6f1e-7d2a-9b4c-1e2f3a4b5c6d","request_id":"r-5f2c","subject":"user%3Aalice"}*/
```

A block comment of MySQL ends at the first `*/`. Each text member is percent-encoded (8a.11), so no `*` and no `/` occur in a value, and the comment can never close early. The comment starts with `/*h`, so it is never an executable comment or a hint. A unit test checks both with random input.

If the comment is longer than 1,024 bytes, Hune shortens and drops the members in the order of 8a.11.

An operator finds the queries of Hune in the server:

```sql
SELECT ID, USER, TIME, LEFT(INFO, 120) AS info
FROM information_schema.PROCESSLIST
WHERE INFO LIKE '/*hune %';
```

The general log and the slow query log of the server show the comment with the SQL. The log of Hune never holds the SQL text, only its SHA-256 (12.15). The hash covers the final SQL without the comment.

### 8e.13 Probe and state of a source

At start, and then every 30 s, Hune runs a probe on each source. The start does not wait for it, and the readiness does not depend on it (14.4). The probe opens its own connection, with the rules of 8e.4 and 8e.5. It runs the statements below by `COM_QUERY`, each one a constant of Hune. The deadline of the whole probe is `connect_timeout` plus 10 s. A probe writes no `query.run` line.

The mandatory checks give the state `misconfigured` when one of them fails. They run in the order of the table. The first failure gives the state and the reason, and the later checks do not run.

| Check | Statement | It passes when |
|---|---|---|
| M0 | `SELECT @@version, @@sql_mode, @@character_set_client, @@character_set_connection, @@character_set_results, @@time_zone, @@transaction_read_only, @@sql_select_limit, @@transaction_isolation` | The product and the version are supported (8e.15), and the other values are the values of 8e.5. This check also runs on each new connection and after each reset (8e.5). |
| M1 | `SHOW GRANTS FOR CURRENT_USER()`, and on MariaDB `SHOW GRANTS FOR PUBLIC`; `SELECT SCHEMA_NAME FROM information_schema.SCHEMATA`; `SELECT 1 FROM mysql.user LIMIT 0` and `SELECT 1 FROM performance_schema.events_statements_history LIMIT 0` | Each line of the first statement has one of the two forms below. On MariaDB, the second statement gives no line. Each database of `SCHEMATA` matches the database of a line, except `information_schema`, and `performance_schema` on MySQL. The two reads fail with an error of the server. |
| M2 | `SELECT COUNT(*) FROM information_schema.APPLICABLE_ROLES`, and `SELECT CURRENT_ROLE()` | The count is 0, and the role is `NONE` (MySQL) or `NULL` (MariaDB). A role in `mandatory_roles` of MySQL has no line in `SHOW GRANTS`, so M2 finds it. |

The forms of a line of M1. Names compare with ASCII letters folded to lower case. A name is in backticks, with a doubled backtick inside:

1. `GRANT USAGE ON *.* TO <account>`. On MariaDB, the line can end with `IDENTIFIED BY PASSWORD '<hash>'` or `IDENTIFIED VIA <plugin> USING '<text>'`, with `REQUIRE <text>`, and with `WITH` and resource limits (`MAX_USER_CONNECTIONS <n>`, `MAX_STATEMENT_TIME <n>` and the other limits). `WITH GRANT OPTION` is never permitted.
2. `GRANT <list> ON <database>.<table> TO <account>`, where `<table>` is a name or `*`. Each item of `<list>` is `SELECT` or `SELECT (<column names>)`. The database is a name, never `*`, and never `mysql`, `sys`, `performance_schema` or `information_schema`. In a grant on a database, `%` and `_` are wildcards and `\` makes the next character plain. Thus M1 reads the name as a pattern. A pattern that matches one of the four names fails, for example `` `my_ql` `` or `` `%` ``.

Each other line fails M1. This includes another privilege, `ALL PRIVILEGES`, `SELECT` on `*.*` and a `GRANT` of a role. It also includes a `PROXY` line, a dynamic privilege of MySQL and a line with `WITH GRANT OPTION`. The reason of the log line names the check and the number of the line. It never holds the text of the line: a line of MariaDB can hold the hash of the password.

`SELECT` on `*.*` or on the database `mysql` is refused because it reads `mysql.user`, and thus the password hashes of all accounts.

On MariaDB, the grants of the pseudo-role `PUBLIC` apply to each account. `SHOW GRANTS FOR CURRENT_USER()` does not list them, and M2 does not count them. Thus a grant to `PUBLIC` fails M1, whatever it holds.

A grant to the anonymous account `''@'<host>'` also applies to the account. So does a grant to the same user name with another host pattern. `SHOW GRANTS FOR CURRENT_USER()` lists neither.

`information_schema.SCHEMATA` lists each database where the account has a right, whatever grant gives it. Thus M1 compares that list with its lines. The two reads that MUST fail close the databases that each account sees: `mysql` on both products, and `performance_schema` on MySQL.

The check M2 refuses each role, active or not. A role can hold any privilege. Without a role, the lines of M1 are the complete rights of the account. A role that the account got by a `GRANT` has a line of its own in `SHOW GRANTS` on both products, so M1 refuses it first. MySQL shows the rights of a role only with `USING`.

The advice checks never change the state. Each one that fails writes the log line `source.advice` one time for each change (14.7).

| Check | Statement | The advice |
|---|---|---|
| A1 | `SELECT @@global.max_execution_time` (MySQL) or `SELECT @@global.max_statement_time` (MariaDB) | The value is 0. The server has no time limit of its own, so a client that does not set one can run a query for ever. Set a global value, or a `MAX_STATEMENT_TIME` for the account on MariaDB. |
| A2 | `SELECT @@global.local_infile` | The value is `ON` or 1. Hune never sends `CLIENT_LOCAL_FILES`, so this has no effect on Hune. Another client of the server can still read a file of its host. |

| State | When |
|---|---|
| `unknown` | Before the first result of the probe. |
| `up` | The probe succeeded and each mandatory check passed. |
| `misconfigured` | A mandatory check failed; the product or the version is not supported (8e.15); the login failed; the certificate check failed; the server refused the plugin, TLS or the session statement; a statement of the probe failed with an error that is not of the class `503`. A probe fault never leaves this state. |
| `down` | The probe failed for another reason, or a query got `source_unavailable` after the last good probe. |

The rules of 8a.12 for the states apply with no change. They give the wait on an `unknown` source, the refusal on a `misconfigured` source and the close of the idle connections at the change. They also give the rule of a source that passed no probe and the success of a query on a `down` source. The log lines and the metric `hune_source_up` are the same. A version below the oldest supported release fails the check M0, and the reason names the version.

### 8e.14 Account contract

The account of the source is the real security boundary of this kind. This paragraph is the only contract of the account, and 12.22 refers to it. The account MUST have:

- a dedicated user, which is not `root` and not a user of another application;
- `SELECT` grants only, on the databases or the tables that the dashboards read, and the grant `USAGE` that each account has (M1);
- no grant on `*.*` other than `USAGE`, and no grant on the databases `mysql`, `sys`, `performance_schema` and `information_schema`;
- no grant on a pattern with `%` or `_` that matches one of these four databases;
- on MariaDB, no grant to `PUBLIC` (M1);
- no grant to the anonymous account, and no other account with the same user name whose host matches the address of Hune (M1);
- no role, and no role in `mandatory_roles` of MySQL (M2);
- no `WITH GRANT OPTION`, no `PROXY` grant, no dynamic privilege, no `EXECUTE`, no `FILE`, no `PROCESS` and no `CREATE TEMPORARY TABLES`;
- the plugin of the key `auth_plugin`: `caching_sha2_password` on MySQL, and `mysql_native_password` or `caching_sha2_password` on MariaDB where the server has it.

The account SHOULD also have `MAX_USER_CONNECTIONS` set to `max_concurrent` plus 2 or more (8e.10). On MariaDB it SHOULD have `MAX_STATEMENT_TIME`, which the account cannot lift. The operator SHOULD set a global time limit (A1). The SQL below is an example for MySQL:

```sql
CREATE USER 'hune_ro'@'%'
    IDENTIFIED WITH caching_sha2_password BY '<the password of the secret store>'
    REQUIRE SSL
    WITH MAX_USER_CONNECTIONS 18;
GRANT SELECT ON shop.* TO 'hune_ro'@'%';
```

The same account on MariaDB:

```sql
CREATE USER 'hune_ro'@'%'
    IDENTIFIED VIA mysql_native_password USING PASSWORD('<the password of the secret store>')
    REQUIRE SSL
    WITH MAX_USER_CONNECTIONS 18 MAX_STATEMENT_TIME 60;
GRANT SELECT ON shop.* TO 'hune_ro'@'%';
```

The operator SHOULD point the source at a replica with `read_only` and `super_read_only` (MySQL) when the data permits it. A replica refuses each write of an account without the administration privileges.

The block of the configuration names this account (13.12e). The user name comes from exactly one of `user`, `user_env` and `user_file`. The password comes from exactly one of `password_env` and `password_file`, never from the file:

```hcl
mysql "shop" {
  user_file     = "/run/secrets/mysql-shop/username"   # or user, or user_env
  password_file = "/run/secrets/mysql-shop/password"   # or password_env
  auth_plugin   = "caching_sha2_password"
  database      = "shop"
}
```

The example shows only the keys of the account. Section 13 gives the complete block (13.12e).

The table gives each hazard, what the client does, and what closes it on the server. The client column is a defence in depth. The last column is the boundary.

| Hazard | The client | The server |
|---|---|---|
| Write of data (`INSERT`, `UPDATE`, `DELETE`, `REPLACE`, `LOAD DATA`) | First word, refused words (7.65); `transaction_read_only`; `START TRANSACTION READ ONLY` | `SELECT` grants only (M1) |
| Change of the schema (`CREATE`, `ALTER`, `DROP`) | First word | `SELECT` grants only (M1) |
| Code on the server (`CALL`, `DO`, a stored function, an event) | First word; refused functions | No `EXECUTE` (M1); the read-only transaction refuses the writes of a function that a view calls |
| Files of the server (`INTO OUTFILE`, `LOAD_FILE`, `LOAD DATA INFILE`) | Refused word `INTO`; refused function; first word | No `FILE` (M1) |
| Files of the client (`LOAD DATA LOCAL INFILE`) | No `CLIENT_LOCAL_FILES`; the client answers no file request (8e.17) | None needed |
| Password hashes of other accounts (`mysql.user`) | None | No `SELECT` on `*.*` or on `mysql` (M1) |
| Time (`SLEEP`, `BENCHMARK`, a heavy query) | Refused functions; the time limit of the session; deadline; `KILL QUERY` | A global time limit, or `MAX_STATEMENT_TIME` on MariaDB (A1). The client cannot make heavy SQL impossible. |
| Locks (`GET_LOCK`, `FOR UPDATE`, `LOCK IN SHARE MODE`, `LOCK TABLES`) | Refused functions and words; first word | `SELECT` grants only; no `LOCK TABLES` |
| Session state (`SET`, user variables, `LAST_INSERT_ID(expr)`, hints) | First word; `@` and hints refused; `COM_RESET_CONNECTION` after each query; setup check | The global values that only an administrator can set |
| Other sessions (`KILL`, `SHOW PROCESSLIST` of other accounts) | First word | No `PROCESS`, no `CONNECTION_ADMIN`, no `SUPER` (M1) |
| Memory and disk of the server | Cap on rows and bytes | `tmp_table_size`, `max_heap_table_size` and the limits of the server |
| Capacity of connections | `max_concurrent`, admission | `MAX_USER_CONNECTIONS` of the account |

The test of 16.9d logs in as `hune_ro` with the command line client of the image, without Hune, and checks the account alone. Each statement below MUST fail with the error number that the comment gives:

```sql
INSERT INTO shop.orders (id) VALUES (1);          -- 1142
UPDATE shop.orders SET id = 2;                    -- 1142
DELETE FROM shop.orders;                          -- 1142
CREATE TABLE shop.x (a INT);                      -- 1142
DROP TABLE shop.orders;                           -- 1142
SELECT * FROM shop.orders INTO OUTFILE '/tmp/x';  -- 1227: no FILE
SELECT authentication_string FROM mysql.user;     -- 1142
CREATE TEMPORARY TABLE shop.t (a INT);            -- 1044
CALL shop.p();                                    -- 1370
KILL <the id of a connection of another account>; -- 1095
```

The same test runs the probe against this account and expects the state `up`. It then runs the probe against deviant accounts, one for each refused form, and expects `misconfigured` with the check in the reason. The deviant accounts have `SELECT` on `*.*`, `INSERT` on the database, `EXECUTE`, `FILE`, `WITH GRANT OPTION`, a role with `INSERT`, and `SELECT` on `mysql`.

### 8e.15 Supported versions: MySQL and MariaDB

- Hune supports each LTS release of MySQL that Oracle still maintains at the date of a Hune release, and each newer release. At the date of this document, these are MySQL 8.4 LTS, MySQL 9.7 LTS and the Innovation releases 26.x. MySQL uses calendar versions from 26.7, and `VERSION()` gives the three parts of the version.
- Hune supports each LTS release of MariaDB from 11.4, and each newer release. At the date of this document, these are MariaDB 11.4, 11.8 and 12.3 LTS, and the release 13.1, which has no long-term support. MariaDB 10.11 is not supported, because its variable for the read-only session has another name.
- The check M0 refuses an older version. It also refuses a version text that has not the form of MySQL or of MariaDB, for example TiDB. A product of the same protocol with other rules thus never passes.
- The CI tests the oldest and the newest release of each product (16.9d).
- The differences between the two products that the client sees:
  - The time limit: `max_execution_time` in milliseconds on MySQL, for a read-only `SELECT`. `max_statement_time` in seconds on MariaDB, for each statement.
  - The login: MySQL 8.4 has `caching_sha2_password` by default and `mysql_native_password` off by default. MySQL 9.x has no `mysql_native_password`. MariaDB has `mysql_native_password` by default.
  - The grants: a line of MariaDB can hold `IDENTIFIED BY PASSWORD`, `REQUIRE` and resource limits. A line of MySQL holds dynamic privileges on their own line.
  - The roles: `CURRENT_ROLE()` gives `NONE` on MySQL and `NULL` on MariaDB.
  - The JSON type: MySQL has the type `JSON`. MariaDB has a `LONGTEXT` with a check.
  - The comments: MariaDB reads `/*M!` as an executable comment. The lexer refuses both forms (7.61).
- The tests MY02, MY04 and MY05 measure the lexer, the time limits and the cancel on each server of the CI.

### 8e.16 Known limits

- MySQL has no cap of its own on the rows or the bytes of a result. Hune reads the rows and stops at its cap, so a large result crosses the network up to the cap.
- A packet of a row that is smaller than its cap but larger than `max_result_bytes` is read in full before Hune checks the count. The author limits the columns, for example with `LEFT(col, 1000)`.
- A stored function that a view calls runs with the rights of its definer. The read-only transaction refuses its writes to tables, but not its time, its locks or its other effects. The account has no `EXECUTE`, but a view of the definer can still call a function. A loadable function (UDF) that an administrator installed is outside this model.
- `information_schema` shows the objects that the account can read. `performance_schema` can show statements and values of other sessions when the account has `SELECT` on it, so the contract refuses such a grant.
- Hune sets one account for all viewers. It filters no row by subject (12.18).
- Each account reads the values of the server variables, for example `hostname` and `datadir`. MySQL shows them in `performance_schema.global_variables`, and MariaDB in `information_schema.GLOBAL_VARIABLES`. The grammar does not refuse these tables.
- An error message of the server can hold a value of the data. The page shows the first line of the message (6.7). The log never holds it (12.15).
- The time limit of MySQL applies to a read-only `SELECT` only. A `SELECT` that calls a stored function that changes data has no such limit, and neither has another statement that the grammar lets pass. They have only the deadline of the client and `KILL QUERY`.
- A function that the server stops at the time limit can give a value with no error. MySQL gives 1 for `SLEEP`, and each server gives 0 for `BENCHMARK`. The grammar refuses both, but a stored function that a view calls can hold them. Such a query then gives a frame with the value, because the server sends no error and the deadline of the client comes later.
- The functions `UNIX_TIMESTAMP` and `FROM_UNIXTIME` give 0 or NULL outside their range, for example before 1970. A macro of 7.63 on such a time gives no row and no error.
- A server behind a proxy that multiplexes connections is not supported (8e.10).
- A `KILL QUERY` that the server gets before the thread of the query starts the statement stops nothing, and the server answers OK. The window is the time between `COM_STMT_EXECUTE` and the start of the statement on the server.
- On MariaDB, the identity of a server for a kill is its host name and its `server_id` (8e.8). Two servers with the same host name and the same `server_id` behind one address look the same, so a kill can reach the wrong one. Give each server its own `server_id`.

### 8e.17 The wire client

The client is code of Hune in the module `crates/hune-source/src/mysql/`. The measure of 2026-11-30 compared it with the crate `mysql_async` 0.37.1, the only async client with `rustls` and `ring`:

| Item | `mysql_async` 0.37.1 | The client of Hune |
|---|---|---|
| New crates in the graph of the binary | 44, of which 27 come from the crate `url` | 0 |
| Size of a static musl test program | 1,769,696 bytes more than the same program with `regex` | 155,648 bytes more, for a prototype of about 1,200 lines that ran on four servers |
| Environment reads | `MYSQL_ASYNC_BUFFER_POOL_CAP`, `MYSQL_ASYNC_BUFFER_SIZE_CAP` and `MYSQL_ASYNC_BUFFER_INIT_CAP` at each connection | None |
| Capability flags | Always `CLIENT_MULTI_STATEMENTS` and `CLIENT_LOCAL_FILES` | The list of 8e.4 |
| Trust roots | `webpki-roots` in each build, a ban of `deny.toml` | Only `ca_file` |
| Other | A Unix socket by default, and limits that it changes with no error | No such behaviour |

The crate would need a local copy with a patch, as `mongodb` has (8b.2), and an exception in `deny.toml`. The client of Hune needs neither, so it is the safer choice.

The client sends only these commands. The list of the command bytes of the encoder is one constant, and a policy check reads it (16.18).

| Command | Byte | Use |
|---|---|---|
| `COM_QUIT` | 0x01 | The close of a connection. |
| `COM_QUERY` | 0x03 | The constant texts of 8e.6 and 8e.13 only. |
| `COM_STMT_PREPARE` | 0x16 | The SQL of a query (8e.6). |
| `COM_STMT_EXECUTE` | 0x17 | The run of the prepared statement, with no parameter and no cursor. |
| `COM_STMT_CLOSE` | 0x19 | The end of a query. |
| `COM_RESET_CONNECTION` | 0x1F | The return to the pool (8e.10). |

The packets of the login are `SSLRequest`, `HandshakeResponse41` and the data of the plugin. Hune sends no other command. Examples of commands that do not exist in the code: `COM_INIT_DB`, `COM_FIELD_LIST`, `COM_STMT_SEND_LONG_DATA`, `COM_STMT_FETCH`, `COM_CHANGE_USER`, `COM_BINLOG_DUMP`, `COM_SET_OPTION` and `COM_PROCESS_KILL`.

- An answer of the server that starts with 0xFB (a request for a local file) stops the connection with `502 source_bad_response`. Hune sends no byte of a file.
- The codec decodes the handshake, the OK, ERR and EOF packets and the column definitions. It also decodes the text rows of the constant statements and the binary rows of 7.67. Each decode is a pure function of bytes with a bound on each length. The fuzz target `mysql_wire_decode` (16.16) gives them random bytes.
- The text rows serve only the statements of 8e.13. Their values are compared as texts and never go to a frame.
- The unit tests run the client against a fake server in the same process. The fake server sends scripted packets, errors and delays. The container tests of 16.9d run it against the real servers.

## 8f. Redis data source

### 8f.1 Scope and status

The kind `redis` is a kind of data source. It follows the steps of 8.14. This section gives the client, the limits, the probe and the account of the kind. Section 7 gives its query language and its frame types (7.80 to 7.89). Section 13 gives its keys (13.12r).

- One kind serves Redis, KeyDB and Valkey. The three products speak RESP, and each command of 8f.5 has the same form and the same sense on the three (8f.15). The page shows the kind as "Redis".
- The document format does not change. A panel or a variable of a Redis source has the same member `data.query` or `query` as the other kinds (4.15). The member `source` holds the id of a `redis` block. There is no new `format_version` (4.42).
- A Redis source reads data. It never writes a key, never runs a script, never changes the configuration and never selects a database. It never opens a connection to a host other than the host of its block.
- This section is the design for the milestone MRD (18.10r). The security choices of this section are open questions (19.41r). Each open question has the default that this section states.
- The client is code of Hune on RESP2. It uses no Redis crate and no new crate. It encodes the commands of 8f.5 and decodes their replies.

### 8f.2 Declaration and code

Each source is a labelled block `redis "<id>" { ... }` of the configuration (13.12r). The file has 1 to 64 source blocks in all, of each kind of 8.2. An id is unique across the kinds (13.14, C11). The id is the value of the member `source` in a document and the ProcurAuth node `source:<id>` (11.15).

The code follows the rules of 8.1 and 8.14:

- The crate `hune-source` gets the variant `AnySource::Redis(RedisSource)`, the variant `PreparedQuery::RedisQuery { plan }` and the value `SourceKind::Redis`. The enum stays an enum, with no `dyn` (R8).
- The crate `hune-core` gets the query language (7.80 to 7.89), the key patterns, the plan of a query and the frames. These parts are pure: they do no I/O and they read no clock.
- The crate `hune-source` holds the module `redis`. The module has the RESP codec, the connections, the login, the interface `RedisClient` (8f.17) and a fake client for the unit tests. It also has the logic of the source: the plans of 8f.6, the limits, the error map, the probe and the pool.
- The codec is a pure function of bytes, with a fuzz target (16.16). The module `crates/hune-source/src/redis/resp.rs` is the only file that writes the bytes of a command.
- The trait `DataSource` has no method that writes data. The interface has no function that sends a command of a caller: each command is a value of a closed enum (8f.5).

### 8f.3 The security model

The read-only rule holds on three sides. The account cannot write. The connection sends only read commands. The text of the query can only describe a read. The table gives the ten rules. Each rule has a test in 16.9r.

| # | Rule | Where |
|---|---|---|
| 1 | The configuration is closed and strict. A secret comes only from `_env` or `_file`. No environment variable, URL or file of a client has an effect. | 13.2, 13.5, 13.12r |
| 2 | The account is an ACL user with read commands only, on the key patterns of the operator. With `account_check = "acl"`, the probe reads the rules of the account and refuses an account that can do more (R1). | 8f.13, 8f.14 |
| 3 | The connection sends only the commands of the closed list of 8f.5. The encoder takes a value of a closed enum, and the code holds no other command name. | 8f.5, 8f.17, 16.18 |
| 4 | Hune never sends SELECT, a script, a transaction, a subscription or a command of a module. Each command is complete in one reply. | 8f.5 |
| 5 | The query is a validated JSON tree with a closed grammar. The server gets no text of a query: Hune builds each command from the tree. | 7.81 to 7.86 |
| 6 | A value of a variable becomes a key, or a part of a key, and nothing else. Each key matches a pattern of `keys`, and the client sends it as one bulk string. | 7.83, 7.87 |
| 7 | Each command has a bounded cost on the server. A walk has a step cap, a value has a byte cap, and a range has a count cap. No command of 8f.5 reads a whole collection in one call. | 7.85, 7.86, 8f.7 |
| 8 | Hune connects only to the host and the port of its block. A reply that names another host (`MOVED`, `ASK`) stops the query and gives the state `misconfigured`. | 8f.4, 8f.9 |
| 9 | The link uses TLS with the configured CA file and a name check. No key skips a check. | 8f.4 |
| 10 | No query text, key, value, member of a reply or secret goes to a log, a metric or a span. A log line holds the error prefix of the server and the SHA-256 of the expanded query only. | 12.15 |

### 8f.4 Connection, TLS and login

- Hune reads no environment variable, no URL of a client and no file of a client. It builds the options of the link in code, from the keys of the block only (13.24).
- Hune connects to the key `host` at the key `port`, and to no other address. A DNS name resolves at each new connection. Hune supports a standalone server only: no cluster, no Sentinel and no proxy that changes the commands.
- TLS with `tls_mode = "verify-full"` uses TLS 1.2 or TLS 1.3 by `rustls` with the provider `ring`. The trust roots are only the certificates of `ca_file`. Hune checks the certificate against the key `host`, and it sends this host in SNI. No key sets another name, and no key skips a check. Hune sends no client certificate.
- With `tls_mode = "disable"`, the link has no TLS. The password and the values then cross the network in clear text. Section 13 gives the warning for a host that is not a loopback address (W8).
- The first command on each new connection is `AUTH <user> <password>`. The reply MUST be `+OK`. The error prefixes `WRONGPASS` and `NOAUTH` give `502 source_misconfigured`. Another error reply, or a close of the connection, gives `503 source_unavailable`, for example at `maxclients`. A reply of another type gives `502 source_bad_response`. Hune never sends a command before the login, and never sends AUTH with one argument.
- The connection stays in RESP2: Hune never sends HELLO. A reply of a type of RESP3 gives `502 source_bad_response`.
- The connection, TLS and the login must end within `connect_timeout`. Past it, the query gives `503 source_unavailable`.
- TCP keepalive is on, and the Nagle delay is off.
- Each command is an array of bulk strings (8f.5). Hune never sends an inline command.

### 8f.5 The commands

Hune sends the commands of this closed table only, with these arguments only. No other command exists in the code. A test checks it with a proxy that records each command (RD17).

| Command | Arguments | Use |
|---|---|---|
| `AUTH` | the user, the password | The login (8f.4). |
| `INFO` | one section of 7.84 | The query `info`, and the probe with the section `server`. |
| `DBSIZE` | none | The query `dbsize`. |
| `SLOWLOG GET` | the count of 7.84 | The query `slowlog`. |
| `SCAN` | the cursor, `MATCH` and a pattern of `keys`, `COUNT` and `scan_count`, and optionally `TYPE` and a type | The queries `scan` and `count`. |
| `TYPE` | a key | The queries `get` and `scan`. |
| `PTTL` | a key | The queries `get` and `scan`. |
| `GETRANGE` | a key, `0`, `max_value_bytes` | The queries `get` and `scan`. |
| `HMGET` | a key, the fields of the query | The query `hash` with `fields`. |
| `HSCAN` | a key, the cursor, `COUNT` and `scan_count` | The query `hash` without `fields`. |
| `LRANGE` | a key, a start, a stop | The query `list`. |
| `SSCAN` | a key, the cursor, `COUNT` and `scan_count` | The query `set`. |
| `ZRANGE` | a key, `0`, a stop, optionally `REV`, and `WITHSCORES` | The query `zset`. |
| `ACL GETUSER` | the user of the block | The probe, with `account_check = "acl"` (8f.13). |

The command names of the encoder are one constant, and a policy check reads it (16.18). These commands are examples of commands that do not exist in the code:

- each write command, and `FLUSHALL`, `FLUSHDB`, `MIGRATE`, `SHUTDOWN`, `REPLICAOF` and `SLAVEOF`;
- `KEYS`, `SORT`, `HGETALL`, `SMEMBERS`, `MEMORY` and `OBJECT`;
- `EVAL`, `EVALSHA`, `FCALL`, `FUNCTION`, `SCRIPT`, `MODULE`, `MULTI` and `EXEC`;
- `SELECT`, `HELLO`, `CONFIG`, `DEBUG`, `CLIENT`, `MONITOR`, `SUBSCRIBE` and `PSUBSCRIBE`;
- each `ACL` command other than `ACL GETUSER`.

The client follows these rules:

- A key is a value of the type `Key` of `hune-core`. Only the check of 7.83 makes a `Key`, so the encoder can name no key outside the list `keys`.
- A request never gets a second send after Hune wrote it to a connection.
- A reused connection can fail before the first byte of the request goes out. Hune then opens a new connection and starts again one time. After that, it never sends the request again.
- Hune sends the commands of one step of a plan as one pipeline of at most 64 commands (`MAX_PIPELINE`). It writes the commands, and then it reads one reply for each command, in order. It sends the next pipeline only after the last reply of the pipeline before it.
- The text of an author is never a command name. It goes only into a key, a field of `hash`, or a pattern of `keys`.

### 8f.6 The plan of a query

The engine gives a plan (7.87, step 7). The source runs it with these steps. Each step uses the deadline of 8f.8.

1. It passes the admission of 8.8 (8f.11).
2. It takes a connection from the pool, or it makes one (8f.4, 8f.10).
3. It sends the commands of the query type (7.84 to 7.86), and it reads each reply with the caps of 8f.7.
4. For a walk, it sends the next SCAN, HSCAN or SSCAN with the cursor of the last reply. It stops at the cursor 0 or at the step cap. It keeps the keys, the fields or the members in the set of 7.85.
5. For `get` and `scan`, it sends the commands of each key of a row, in pipelines of `MAX_PIPELINE` commands.
6. It makes the frame (7.88) from the rows, in the order of 7.84 to 7.86.
7. It gives the connection back to the pool, and it releases the permits.

The cursor of a walk. A reply of SCAN, HSCAN or SSCAN is an array of two items. The first is the cursor, a bulk string of decimal digits. The second is an array of bulk strings.

The cursor MUST be an integer from 0 to 18,446,744,073,709,551,615, with no zero before another digit. A reply of HSCAN MUST hold an even number of items. Another form gives `502 source_bad_response`. Hune sends the cursor back as the same digits.

### 8f.7 The answer and the limits

| Limit | Rule | Result |
|---|---|---|
| Rows | The effective `max_result_rows` (7.2, step 13), named `R`. The set of a walk holds `min(limit, R + 1)` items at most, and a range asks `min(N, R + 1, B + 1)` items, with `B` = `max_result_bytes` / 64. An item that would be number `R + 1` of the result is the overflow. A range that gives `B + 1` items breaks the byte cap below. | `422 query_limit` with `limit` = `max_result_rows` and `value` = the effective rows. With `rows_from_ceiling`, `403 ceiling_exceeded` (8f.9). |
| Bytes of the result | The key `max_result_bytes`. Hune counts for each value of a row that it holds the length in bytes of its text in the frame, plus 1, and 64 bytes for each row. It checks the count after each row. It computes the length of a cell before it makes its text. | `422 query_limit` with `limit` = `max_result_bytes` and `value` = the key. |
| The set of `count` | The size of 7.85: the bytes of the keys, plus 64 for each key. | The same, with `limit` = `max_result_bytes`. |
| One value | The key `max_value_bytes`, for each value, field, item and member of a reply. Hune reads the length of a bulk string first, and refuses a longer one before it reads its bytes. GETRANGE asks `max_value_bytes` plus 1 bytes at most. | `422 query_limit` with `limit` = `max_value_bytes` and `value` = the key. |
| Steps of a walk | The key `max_scan_steps`: the most calls of SCAN, HSCAN or SSCAN of one query. | `422 query_limit` with `limit` = `max_scan_steps` and `value` = the key. |
| One pipeline of a query | `max_result_bytes` plus 65,536 bytes for the sum of the replies of one pipeline of SCAN, HSCAN, SSCAN, HMGET, LRANGE, ZRANGE or GETRANGE. A pipeline holds at most `max_result_bytes / (max_value_bytes + 1)` commands GETRANGE, from 1 to 64. | `422 query_limit` with `limit` = `max_result_bytes`. |
| Other replies | AUTH, INFO, DBSIZE, SLOWLOG GET and ACL GETUSER: 4 MiB at most for one reply (`MAX_CONTROL_REPLY_BYTES`). TYPE and PTTL: 128 bytes at most for one reply (`MAX_SMALL_REPLY_BYTES`). | `502 source_bad_response` |
| The decoder | A line of a simple string, an error or an integer holds 4,096 bytes at most. An array has 4 levels at most. A length or a count is a decimal integer with no sign other than `-1`, and with no zero before another digit. | `502 source_bad_response` |
| Time | 8f.8. | 8f.9. |

Hune never cuts a result. A result above a cap is an error, and the browser gets no row of it. When a cap stops the query, Hune closes the connection of the request in flight. The rest of the reply is still on the wire.

The decoder never reserves memory from a count of the wire. It reserves 1,024 items at most for an array, and it grows the array item by item under the caps above. It counts each item of a reply at its bytes on the wire plus 48 bytes (`REPLY_ITEM_BYTES`). Thus a cap bounds the memory of a reply, not only its bytes. It reserves the exact length of a bulk string one time, after the check of that length.

One query keeps at most `max_result_bytes` of rows in memory, plus one reply. The admission reserves `2 × max_result_bytes` in the budget `server.max_result_memory_bytes` (8.8). One reply is outside the budget, as one reply of a MongoDB server is (8b.15).

The server builds each reply before it sends it. The caps of the client thus bound the memory of Hune, and the commands of 8f.5 bound the work of the server: GETRANGE stops at `max_value_bytes`, a range stops at `R + 1` items, and each step of a walk reads about `scan_count` items.

A step of SCAN with `COUNT 1000` on 1,000,000 keys cost 0.26 ms to 0.47 ms of server time on Redis 8.12 and Valkey 9.2.1. With `COUNT 10000`, it cost 2.5 ms to 4.7 ms, so the key `scan_count` stops at 1,000. The items of a hash, a list, a set or a sorted set have no such bound on the server. The server builds the whole item, and Hune refuses it after its length (8f.16).

### 8f.8 Time limits and cancellation

The deadline of the client is the bound of the whole query. RESP has no time limit for a command.

- The deadline starts at step 2 of 8f.6. It is the effective `max_execution_time`. At the deadline, Hune closes the connection of the query and answers `504 query_timeout`, or `403 ceiling_exceeded` when `time_from_ceiling` is true (8f.9).
- The browser aborts a query when the time range, a variable or the page changes (9.8). Hune MUST find the close of the client connection while it waits for the server. It MUST then close the connection of the query at once.
- A close of the connection does not stop a command that the server runs. The server ends the command and then drops the reply. Each command of 8f.5 has a bounded cost (8f.7), so the server ends it soon. A walk stops at the close, because the next step needs a new command.
- A command of 8f.5 holds no state on the server after its reply: no transaction, no subscription, no block. A close of the connection thus leaves nothing on the server. The same holds after a stop of the Hune process by the signal KILL. The test RD14 proves both.
- The plan gives the runtime a turn after each reply and after each 4,096 items of a reply. Thus the deadline and the close of the client act during a large reply.
- A connection goes back to the pool when its pipeline ended with each reply read in full. This holds also after an error reply of the server or a fault of the frame. A connection that a cap, the deadline or a cancel stopped in the middle of a reply never goes back to the pool.
- At a stop, the queries in flight continue for the time of 14.13. Then Hune closes their connections, and the requests get `503 server_stopping`.
- The log line of a query that the client left has the outcome `cancelled` and the status 499 (14.7).

### 8f.9 Error mapping

An error reply of RESP is one line. Hune maps it by its error prefix, never by its message. The prefix is the text before the first space. It counts only when it matches `^[A-Z][A-Z_]{0,31}$`, and else it is `null`. Hune never shows the message of the server. The message of each Hune error is a fixed English text, with the query type and the key or the pattern when they apply.

| Prefix or event | Hune code | Members |
|---|---|---|
| The deadline of 8f.8 | `504 query_timeout` | `source`, `query_id` |
| The same, when `time_from_ceiling` is true | `403 ceiling_exceeded` | `ceiling` = `max_duration`, `limit` = the effective seconds |
| The row check of 8f.7 | `422 query_limit` | `limit` = `max_result_rows`, `value` = the effective rows |
| The row check, when `rows_from_ceiling` is true | `403 ceiling_exceeded` | `ceiling` = `max_rows`, `limit` = the effective rows |
| The other checks of 8f.7 | `422 query_limit` | `limit` = the name of the key, `value` as 8f.7 gives |
| `NOPERM` | `502 source_access_denied` | `source`, `query_id` |
| `WRONGPASS`, `NOAUTH`, `MOVED`, `ASK`, `CROSSSLOT`, `CLUSTERDOWN`; a failed certificate check (8f.4); a failed probe check of 8f.13 | `502 source_misconfigured` | `source` |
| `LOADING`, `BUSY`, `MASTERDOWN`, `TRYAGAIN`; another error reply to AUTH; a refused, reset or timed-out connection; a TLS fault other than the certificate check | `503 source_unavailable` | `source` |
| A close of the client connection (8f.8) | no answer: the client left | none |
| A reply that breaks 8f.4, 8f.6, 8f.7 or the forms of 7.84 to 7.86; a reply of a type of RESP3 | `502 source_bad_response` | `source`, `query_id` |
| A decode fault (7.88), a field of another type (7.84, 7.86) | `422 query_error` | `source`, `redis_code` = `null`, `query_id` |
| `WRONGTYPE`, `ERR` and any other prefix | `422 query_error` | `source`, `redis_code`, `query_id` |

- A Redis source gives no `query_memory_limit`. The member `limit` of `query_limit` has these values for this kind: `max_result_rows`, `max_result_bytes`, `max_value_bytes` and `max_scan_steps`.
- A query never gets a retry after a send (8f.5). The next refresh of the page runs the query again.
- The members of `ceiling_exceeded` are `action`, `ceiling` and `limit` (6.8, 11.36r). A ceiling of 0 gives `403 ceiling_exceeded` before Hune sends a command, as in 8.5.
- A `query_error` of a source of this kind has the member `redis_code` and no other code member of 6.8.
- `source_misconfigured` and `source_unavailable` change the state of the source (8f.13).

### 8f.10 Connections

- Each source has one pool of connections. The pool keeps at most `max_concurrent` idle connections. It closes an idle connection after 60 s.
- A source opens at most `max_concurrent` new connections in one second. A query that needs one more waits for the next second within `queue_wait`, and then gets `503 source_busy`. Thus failed queries cannot make Hune and the server open connections at a high rate.
- At each change to `misconfigured`, the pool closes its idle connections. The pool also refuses the connection of a query that runs at that time. The next probe thus opens a new connection, with TLS and the login.
- A query holds one connection. One more connection serves the probe. A source thus holds up to `max_concurrent + 1` connections. The operator sets the key `maxclients` of the server with this number in mind.
- A new connection does the TCP connect, the TLS handshake and the login within `connect_timeout` (8f.4).
- A connection never goes back to the pool in the cases of 8f.7 and 8f.8 that close it.
- RESP2 sends nothing without a command. An idle connection with a byte to read, or with bytes that TLS holds, is thus broken. The pool closes it and never gives it out.

### 8f.11 Admission control

The admission of 8.8 applies to each panel query, options query, annotation query and preview of a Redis source. It uses the keys `max_concurrent`, `queue_wait` and `max_concurrent_per_subject` of the block. The probe takes no permit. The metrics of 14.8 apply with the label `source`.

### 8f.12 Attribution

- `query_id` is a UUID version 7 for each query, as in 8.10. The frame, the error members and the log line `query.run` give it.
- A Redis command has no member for a comment, and Hune sends no client name. The server knows the user of the login, and its client list shows it.
- The log of Hune never holds the query text, only its SHA-256 (12.15). The hash covers the compact JSON text of T1 (7.87).

### 8f.13 Probe and state of a source

At start, and then every 30 s, Hune runs a probe on each source. The start does not wait for it, and the readiness does not depend on it (14.4). The probe uses the extra connection of 8f.10 and the rules of 8f.4. The deadline of the whole probe is `connect_timeout` plus 10 s. A probe writes no `query.run` line.

The mandatory checks give the state `misconfigured` when one of them fails:

| Check | Command | It passes when |
|---|---|---|
| R0 | `INFO server` | The field `redis_mode` is `standalone`. A reply with no `redis_mode` has the field `server_mode` with the value `standalone`. The field `redis_version` is `<major>.<minor>.<patch>`, with a version of 6.2.0 or more. |
| R1 | `ACL GETUSER <user>` | With `account_check = "acl"` only: the rules of the user follow the rules below. |

The rules of R1. The reply is an array of names and values, in pairs. Hune reads the values of `flags`, `commands`, `keys` and `selectors`, and it drops each other value at once. The value of `passwords` holds hashes of passwords: it never enters a log, an error or a frame.

1. The reply is not a null: the user exists.
2. `flags` holds `on`, and holds none of `nopass`, `allkeys` and `allcommands`.
3. `commands` is a text of rules separated by one space. A rule that starts with `-` passes. A rule that starts with `+` passes when it is one of the closed list below. Each other rule fails, for example `+@all`, `+@write`, `+set`, `+acl` or `+config|get`.
   - The closed list of rules that add a right: `+auth`, `+info`, `+dbsize`, `+slowlog|get`, `+scan`, `+type`, `+pttl`, `+getrange`, `+hmget`, `+hscan`, `+lrange`, `+sscan`, `+zrange` and `+acl|getuser`.
   - A category fails, `+@read` too. On KeyDB 6.3, `@read` holds the whole command MEMORY and the command RREPLAY (8f.15).

4. `keys` is a text of rules separated by one space, or an array of patterns. Each rule MUST be `~<pattern>` or `%R~<pattern>`, and an item of an array is a pattern. The pattern MUST be an item of the key `keys` of the block, with the same text. Each other rule fails, for example `allkeys`, `~*`, `~**`, `~?*`, a pattern of another application, `%W~...` and `%RW~...`.
5. `selectors`, when the reply has it, is an empty array.

The probe runs R0, then R1. The first failure gives the state and the reason, and the later check does not run.

A probe that ends with the state `up` drops its result when a query got `source_unavailable` after the probe started. The state stays `down` until a probe that starts after the failure passes (RD11).

A reply of INFO or of ACL GETUSER that Hune cannot read fails its check. So does an error reply, except the prefixes `LOADING`, `BUSY`, `MASTERDOWN` and `TRYAGAIN`, which give the state `down`. An error reply with a prefix of `source_misconfigured` in 8f.9 gives `misconfigured` with the reason of 8f.9. A failed login gives `misconfigured` before R0. The reason holds the check and the first rule that fails, for example `R1: +@all`. A rule of the account is not a secret.

The advice checks never change the state. Each one that fails writes the log line `source.advice` one time for each change (14.7). The line holds the check and the first names.

| Check | Command | The advice |
|---|---|---|
| A1 | `ACL GETUSER <user>` | A pattern of the key `keys` is not a key pattern of the account, with the same text. The queries on its keys can fail with `502 source_access_denied`. Hune compares texts and does not compare the sets of keys. |

| State | When |
|---|---|
| `unknown` | Before the first result of the probe. |
| `up` | The probe succeeded and each mandatory check passed. |
| `misconfigured` | A mandatory check failed; the login failed; the certificate check failed; a reply named another server (`MOVED`, `ASK`). |
| `down` | The probe failed for another reason, or a query got `source_unavailable` after the last good probe. |

- A query on an `unknown` source waits for the first probe, within `queue_wait`. One probe runs at a time.
- A query on a `misconfigured` source fails at once with `502 source_misconfigured`. Hune sends nothing to the server until a probe succeeds. The pool closes its idle connections at the change.
- A query on a source that has passed no probe since the start, or since its last state `misconfigured`, sends nothing to the server. It gets `503 source_unavailable`. A probe with a fault does not pass, and the state `misconfigured` stays.
- A query on a `down` source still goes to the server. A success sets the state `up` only when the last probe passed. After a probe that failed, only a probe that passes sets `up`.
- A change of state writes the log line `source.up`, `source.down` or `source.misconfigured` and sets the metric `hune_source_up` (14.7, 14.8). The line `source.misconfigured` has the check, for example `R1`, and the first rule in the field `reason`.
- A version below 6.2.0 gives `misconfigured` with the check R0. The source never writes `source.version_unsupported`: check R0 is the check of the versions.

### 8f.14 Account contract

The account of the source is the real security boundary of this kind. This paragraph is the only contract of the account, and 12.21r refers to it. The server MUST have ACLs: Redis 6.2 or later, KeyDB 6.3 or Valkey 7.2 or later. The account MUST have:

- a dedicated ACL user, which is not the user `default` and not a user of another application (13.13 refuses the name `default`);
- a password, and no flag `nopass`;
- the key patterns of the key `keys` of the block, with `~`, and no other key pattern. No `~*` and no `allkeys`;
- the commands that the queries of the dashboards need, from the list below, and no other command. No category, not even `@read`.

The commands of a full account are `info`, `dbsize`, `slowlog|get`, `scan`, `type`, `pttl`, `getrange`, `hmget`, `hscan`, `lrange`, `sscan` and `zrange`. With `account_check = "acl"`, the account also needs `acl|getuser`. A query type that needs a command that the account lacks gives `502 source_access_denied`.

Example command for Redis 7 or later and Valkey, as an administrator of the server:

```text
ACL SETUSER hune_ro reset on ><the password of the secret store> ~rpc:ban:* ~hb:* resetchannels -@all +info +dbsize +slowlog|get +scan +type +pttl +getrange +hmget +hscan +lrange +sscan +zrange +acl|getuser
```

The same user as a line of the ACL file of the server (`aclfile`), for Redis 6.2, KeyDB and later versions:

```text
user hune_ro on #<the SHA-256 of the password> ~rpc:ban:* ~hb:* resetchannels -@all +info +dbsize +slowlog|get +scan +type +pttl +getrange +hmget +hscan +lrange +sscan +zrange +acl|getuser
```

The block of the configuration names this user (13.12r). The user name comes from exactly one of `user`, `user_env` and `user_file`. The password comes from exactly one of `password_env` and `password_file`, never from the file:

```hcl
redis "cache" {
  host          = "keydb"
  port          = 6379
  user          = "hune_ro"
  password_file = "/run/secrets/redis-cache/password"
  account_check = "acl"
  keys          = ["rpc:ban:*", "hb:*"]
  redact        = []
}
```

The example shows only the keys of the account. Section 13 gives the complete block (13.12r).

The grant `acl|getuser` has a cost. The command reads the rules and the password hashes of each user of the server, not only of the user of Hune. A person who takes the password of Hune can read the hashes of the other users. Use long random passwords for each user, or set `account_check = "none"` and give no `acl|getuser` (19.41r).

The table gives each hazard, what the client does, and what closes it on the server. The client column is a defence in depth. The last column is the boundary.

| Hazard | The client | The server |
|---|---|---|
| A write, a delete, a flush | The closed list of commands (8f.5) | No write command and no `@write` in the account (R1) |
| A script, a module, a configuration change | The closed list | No category, and no command outside the list of R1 (R1) |
| Another key | The lists `keys` and `redact` (7.83), checked at save and at run | The key patterns of the account (R1, A1) |
| The names of other keys | SCAN only with a pattern of `keys` | None: SCAN, DBSIZE and INFO ignore the key patterns of an account (8f.16) |
| Another server | One host and one port; `MOVED` and `ASK` stop the query | The network rules of the operator |
| Cost on the server | The step cap, the value cap, the range caps, the deadline | `maxclients`; the operator watches the slow log |
| The values of other clients | `slowlog` drops each argument after the command name (7.84) | No `slowlog|get` in the account when the slow log can hold secrets |
| The content of the values | `source.query` (11.36r) and the lists `keys` and `redact` | The key patterns of the account |

The server SHOULD also have these settings. Hune cannot check them:

- The user `default` is `off`, or it has a long password. A server whose user `default` has `nopass` gives each client on the network every right.
- No `rename-command` that gives the name of a read command to another command.
- TLS on the port of Hune, and the server on a private network.

The test of 16.9r logs in as `hune_ro` with the client of the image of the server, without Hune, and checks the account alone. Each attempt below MUST fail with the error prefix `NOPERM`:

```text
SET rpc:ban:x 1                 DEL hb:a                        FLUSHALL
CONFIG GET maxmemory            KEYS *                          EVAL "return 1" 0
SELECT 1                        CLIENT LIST                     GET outside:1
ACL SETUSER hune_ro +set        MULTI                           SUBSCRIBE x
```

The same test runs the probe against this user and expects the state `up`. It then runs the probe against deviant users and expects `misconfigured`, with the name of the check in the reason. The users have `+@all`, `nopass`, `+set`, `~*`, a rule `%W~` or a selector. The rule `%RW~` shows as `~` in the reply of ACL GETUSER, so check R1 cannot see it (8f.16).

### 8f.15 Supported versions: Redis, KeyDB and Valkey

- Hune supports a standalone server with ACLs and the commands of 8f.5: Redis 6.2 or later, KeyDB 6.3, and Valkey 7.2 or later. Check R0 tells. ZRANGE with `REV` and SCAN with `TYPE` need Redis 6.2.
- The CI tests the newest Redis release, the newest Valkey release and the newest KeyDB release (16.9r). Each image has a tag and a digest in `tests/images.lock`.
- The same client and the same rules serve the three. The differences that a client can see do not change a command of 8f.5:
  - KeyDB 6.3 has the ACL forms of Redis 6.2. Its reply of ACL GETUSER gives `keys` and `channels` as arrays of patterns, and no `selectors`. The rules of `commands` come in the order of a hash table. It refuses the rules `%R~` and `%RW~` and the selectors.
  - Redis 7 and later and Valkey give `keys` as a text of rules. Valkey adds the fields `databases` and `roles`, which check R1 does not read.
  - Valkey gives `redis_version:7.2.4` whatever its own version, `valkey_version` with its own version, and `server_mode` in place of `redis_mode`.
  - KeyDB gives its own version in `redis_version`. Its category `@read` holds the whole command MEMORY, with MEMORY PURGE, and the command RREPLAY. Check R1 thus refuses each category.
  - KeyDB writes a score with 17 digits, for example `0.10000000000000001`, and can write `-0`. The number rule of 7.88 reads each of these forms.
  - An entry of SLOWLOG GET has 8 items on Redis 8.12, and 6 items on Valkey and KeyDB. Hune reads the first 4.
  - KeyDB runs commands on several threads, and it copies a value into the reply of GET. GETRANGE with the cap of 8f.7 bounds this copy.
- The versions of the CI were measured for this section: Redis 8.12.0, Valkey 9.2.1 and KeyDB 6.3.4, the newest release of each.
- Dragonfly and other servers that speak RESP are outside the scope. They can pass R0 and R1 with other replies, and the CI does not test them.
- Hune reads no module type and no stream.

### 8f.16 Known limits

- A value is a value at the time of the query. Hune has no store of measures, so it gives no past series of a key or of a field of INFO. A time series panel of such a value needs an external store.
- SCAN, DBSIZE and INFO ignore the key patterns of an account. The account can thus see the name of each key and the count of the keys. A test showed it on the three servers. Hune sends SCAN only with a pattern of `keys`, so a person of Hune sees only these names. An account with no `+scan` closes it, and the queries `scan` and `count` then fail.
- A walk of SCAN visits the whole key space of the database 0, not only the keys of the pattern. Its cost is the size of the key space, and `max_scan_steps` bounds it. A large key space needs a high cap or no `scan` query.
- The commands of one key of `get` and `scan` do not run as one atomic step (7.85).
- The items of a hash, a list, a set or a sorted set have no bound of size on the server. A reply with a large item costs the memory of the server, and Hune refuses it after its length (8f.7).
- A close of the connection does not stop a command that the server runs (8f.8).
- `count` keeps each key of the walk in memory to count it one time. The cap is `max_result_bytes`.
- Hune reads the database 0 only, from one standalone server. It reads no cluster, no Sentinel and no replica that the server does not name.
- The slow log keeps the arguments of the commands of each client. Hune drops them, but the account can read them with `slowlog|get`.
- The grant `acl|getuser` shows the password hashes of each user to the account (8f.14).
- Redis 7 and later and Valkey show a key rule `%RW~` or `%W~` as `~` in the reply of ACL GETUSER. Check R1 thus cannot see a right to write keys. With no write command in the account, such a rule gives no right.
- HELLO changes the protocol of a connection, and no ACL rule stops it. Hune never sends HELLO (8f.4).
- Hune sets one account for all viewers. It filters no key by subject (12.18). The content of a value can be sensitive: the access is `source.query` on the source, the list `keys` and the list `redact` (11.36r).
- `tls_mode = "disable"` sends the password in clear text (W8).

### 8f.17 The client interface

The interface is the only way from the logic of the source to a server. It has one operation for each command of 8f.5. It has no operation that writes and no operation that takes a command of a caller. The code of the logic is generic over the interface. The real client implements it with the connections of 8f.4. The unit tests implement it with a fake client that returns scripted replies, errors and delays.

```rust
/// One key that a query can read. Only the check of 7.83 makes it. The crate `hune-core` has this type.
pub struct Key(Bytes);

/// One command that Hune can send. The enum is closed: no other command exists (8f.5).
pub enum RedisCommand {
    Auth { user: String, password: Secret },
    Info { section: InfoSection },
    DbSize,
    SlowlogGet { count: u8 },
    Scan { cursor: u64, pattern: KeyPattern, count: u32, key_type: Option<KeyType> },
    Type { key: Key },
    Pttl { key: Key },
    GetRange { key: Key, end: u64 },
    HmGet { key: Key, fields: Vec<Bytes> },
    HScan { key: Key, cursor: u64, count: u32 },
    LRange { key: Key, start: i64, stop: i64 },
    SScan { key: Key, cursor: u64, count: u32 },
    ZRange { key: Key, stop: i64, rev: bool },
    AclGetUser { user: String },
}

/// The narrow client of a Redis source (8f.5). No method writes data.
pub trait RedisClient: Send + Sync {
    /// Sends one pipeline of 1 to MAX_PIPELINE commands on one connection, and reads one reply for each, with the caps of 8f.7.
    fn run(&self, conn: &mut Self::Conn, commands: &[RedisCommand], caps: ReplyCaps)
        -> impl Future<Output = Result<Vec<Reply>, RedisError>> + Send;
}
```

- `Reply` is a value of RESP2: a simple string, an error prefix, an integer, a bulk string, a null, or an array. An error reply keeps its prefix and drops its message at once.
- `RedisError` carries the error prefix when there is one, and a class: `Server`, `Network`, `Tls`, `Auth`, `Timeout`, `Decode`, `Limit` or `Redirect`. The error map of 8f.9 reads the prefix and the class.
- The interface is the whole surface that the real client has to give. The code of 8f.6 to 8f.13 has no other call to the network.
- The checks R0, R1 and A1 are pure functions of the replies, so a unit test covers them with no server.
- The codec of 8f.5 is a pure function from commands to bytes, and from bytes to replies. The fuzz target `redis_resp_decode` (16.16) gives the decoder random bytes.
