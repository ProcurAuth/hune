# Operations

This document is for the operator of Hune. Part 6 of the [specification](SPECIFICATION.md) has the full rules (sections 13 and 14).

## Run it

Hune runs as one process: `hune serve -c <file>`. The release archive has a `Dockerfile` for a local image and the folder `deploy/`. The folder holds Docker Compose files for the two topologies and Kubernetes manifests. The project publishes no container image.

| Topology | Store | Instances | Folder |
| --- | --- | --- | --- |
| Local | A volume (a folder) | One writer process | `deploy/compose/volume/` |
| Distributed | PostgreSQL | Two or more | `deploy/compose/postgres/` and `deploy/kubernetes/` |

The `deploy/compose/postgres/` example is not highly available: its one PostgreSQL is a single point of failure. The Kubernetes example uses CloudNativePG.

A process with a PostgreSQL store makes and upgrades its own schema at start, in the same binary. No command and no Job does it. The platform makes the database and two roles. The owner role owns the database. The application role has only the data rights. The block `storage.postgres.owner` names the owner role.

Section 14.12 of the specification has the details.

Before the first start, run `hune check-config -c <file>`. It finds each error that `serve` finds. Then run `hune print-config -c <file>`. It shows the value and the source of each key, and it hides secrets.

## Network

Hune has two listeners. `server.listen` serves the page and the API. `server.ops_listen` serves `/livez`, `/readyz` and `/metrics` and needs no token. Keep the ops port on a private network. Both listeners speak plain HTTP, so a proxy ends TLS.

In the mode `open`, a reverse proxy must authenticate each request. Put it in front of the whole base path. The link from the proxy to Hune must stay on a private network. `server.base_path` sets the prefix. The proxy must keep the full path.

## Health

| Route | Answer |
| --- | --- |
| `/livez` | `200` while the process runs. The command `hune health -c <file>` calls it. |
| `/readyz` | `503` during the schema work, before the first load of the catalog and after the stop signal, else `200`. The body is JSON. A source that is down never makes it fail. |
| `/metrics` | The Prometheus text format. |

The metrics have the prefix `hune_`. They count requests, query time and rows for each source, the queue wait, the store state and the PDP calls.

## Logs and telemetry

`serve` writes one JSON object for each line on the standard output. Each line has `ts`, `level` and `event`. A line of a request has `request_id`. The key `log.level` sets the lowest level. Hune writes an audit line `dashboard.changed` for each change of a dashboard. In the mode `authzen`, the line has the subject.

With `telemetry.enabled = true`, Hune exports traces with OTLP. Set each telemetry value in the file. Hune reads no `OTEL_*` variable.

## Limits

Each source has keys for the time, the rows, the bytes, the size of a query and the number of queries at the same time. The server has bounds for the connections, the bodies, the validations and the memory of the results in flight. A bound that is reached gives a code and, when a retry can work, `Retry-After`. Section 12.16 of the specification lists the bounds. In the mode `authzen`, the PDP can lower the limits of a source for a person.

## Stop

SIGTERM and SIGINT start a graceful stop. `/readyz` answers `503` first. Hune waits 5 seconds. It stops the accept, lets the requests in flight end for `server.shutdown_grace` and cancels the queries that remain. Give the container more time than the grace plus 5 seconds.

## A Kafka or Redpanda source

A block `kafka "<id>"` reads from Apache Kafka or from Redpanda. The account of the block is the real boundary. [Configuration](CONFIGURATION.md) shows the block. Sections 8c.13 and 8c.14 of the specification have the full rules.

The broker MUST have an authorizer with ACLs. The account MUST be a dedicated user, which is not a super user. It MUST have `Read` on each topic of the key `topics` and `Describe` on each group of the key `groups`. It MUST have no other ACL: no ACL on the cluster and none on a transactional id. SCRAM-SHA-512 or SCRAM-SHA-256 is the advice for the login. PLAIN needs TLS.

Commands for Apache Kafka, as an administrator of the cluster:

```sh
kafka-configs.sh --bootstrap-server kafka-0:9093 --command-config admin.properties \
  --alter --add-config 'SCRAM-SHA-512=[password=<the password of the secret store>]' --entity-type users --entity-name hune_ro
kafka-acls.sh --bootstrap-server kafka-0:9093 --command-config admin.properties \
  --add --allow-principal User:hune_ro --operation Read --topic orders --topic refunds
kafka-acls.sh --bootstrap-server kafka-0:9093 --command-config admin.properties \
  --add --allow-principal User:hune_ro --operation Describe --group billing --group audit
```

Commands for Redpanda, as a super user:

```sh
rpk security user create hune_ro --mechanism SCRAM-SHA-512 --password '<the password of the secret store>'
rpk security acl create --allow-principal User:hune_ro --operation read --topic orders --topic refunds
rpk security acl create --allow-principal User:hune_ro --operation describe --group billing --group audit
```

The broker SHOULD also have these settings. Hune cannot check them all:

- On Apache Kafka, `allow.everyone.if.no.acl.found = false`. With `true`, each topic with no ACL is open to each account.
- No automatic topic creation: `auto.create.topics.enable = false` on Apache Kafka and `auto_create_topics_enabled = false` on Redpanda.
- TLS on the listener of Hune. The users of the other applications use other principals.

The probe runs at start and then every 30 s. It never delays the start, and `/readyz` does not depend on it. It reads the rights of the account from the answers of the broker. The state of the source is one of these:

| State | When |
| --- | --- |
| `unknown` | Before the first result of the probe. |
| `up` | The probe succeeded and each mandatory check passed. |
| `misconfigured` | A mandatory check failed, the login failed or the certificate check failed. |
| `down` | The probe failed for another reason, or a query got `503 source_unavailable` after the last good probe. |

The mandatory checks run in this order. The first failure gives the state and the reason:

| Check | It passes when |
| --- | --- |
| K0 | The broker supports the nine requests of Hune at their versions. |
| K1 | The address of each broker in the answer is in the list `brokers`. |
| K2 | Each listed topic that the account can describe has only `READ`, `DESCRIBE` and `DESCRIBE_CONFIGS`. |
| K3 | The account has only `DESCRIBE` and `DESCRIBE_CONFIGS` on the cluster, or no right on it. |
| K4 | Each listed group that the account can describe has only `DESCRIBE`. |

A broker with no authorizer gives each right to each account, so check K2 refuses it. A query on a `misconfigured` source fails at once with `502 source_misconfigured`. Hune sends nothing to a broker until a probe succeeds.

Two advice checks never change the state. Each one writes the log line `source.advice` one time for each change. Check A1 tells that a listed topic does not exist. Check A2 tells that the account cannot describe a listed topic or group, or has no `READ` on a topic. The queries on it fail with `502 source_access_denied`.

A source holds up to `(max_concurrent + 1) x n` connections to the brokers, with `n` the number of brokers. Set the connection limits of the brokers with this number in mind. The broker can apply a quota to the client id of the key `client_id` or to the user.

## A MySQL or MariaDB source

A block `mysql "<id>"` reads from MySQL or from MariaDB. The account of the block is the real boundary. [Configuration](CONFIGURATION.md) shows the block. Sections 8e.13 and 8e.14 of the specification have the full rules.

Hune supports MySQL 8.4 LTS and newer releases, and MariaDB 11.4 and newer releases. The account MUST be a dedicated user, which is not `root`. It MUST have `SELECT` grants only, on the databases or the tables that the dashboards read.

The account MUST have no role, no grant on `*.*` other than `USAGE`, and no grant on `mysql`, `sys`, `performance_schema` or `information_schema`. A database pattern with `%` or `_` that matches one of these four, such as `` `my_ql` ``, is also refused. A `SELECT` on `*.*` or on `mysql` reads `mysql.user`, and thus the password hashes of all accounts. On MariaDB, the pseudo-role `PUBLIC` MUST have no grant, because its grants apply to each account. The anonymous account MUST have no grant. Another account with the same user name and a host that matches Hune MUST NOT exist.

SQL for MySQL, as an administrator of the server:

```sql
CREATE USER 'hune_ro'@'%'
    IDENTIFIED WITH caching_sha2_password BY '<the password of the secret store>'
    REQUIRE SSL
    WITH MAX_USER_CONNECTIONS 18;
GRANT SELECT ON shop.* TO 'hune_ro'@'%';
```

SQL for MariaDB, as an administrator of the server:

```sql
CREATE USER 'hune_ro'@'%'
    IDENTIFIED VIA mysql_native_password USING PASSWORD('<the password of the secret store>')
    REQUIRE SSL
    WITH MAX_USER_CONNECTIONS 18 MAX_STATEMENT_TIME 60;
GRANT SELECT ON shop.* TO 'hune_ro'@'%';
```

The key `auth_plugin` of the block MUST name the plugin of the account. For the MariaDB example, set `auth_plugin = "mysql_native_password"`. The value 18 is `max_concurrent` plus 2. A source holds this number of connections at most: the pool, the probe and one connection for `KILL QUERY`.

The server SHOULD also have these settings. Hune cannot check them all:

- A global time limit: `max_execution_time` on MySQL or `max_statement_time` on MariaDB. On MariaDB, the `MAX_STATEMENT_TIME` of the account is also a limit that the account cannot lift.
- `local_infile = OFF`. Hune never sends a file, but another client of the server can read a file of its host.
- When the data permits it, a replica with `read_only`, and also `super_read_only` on MySQL. A replica refuses each write of an account without the administration privileges.
- A direct connection to the server. Hune does not support a proxy that shares one server connection between clients, for example ProxySQL with its multiplex option.

The probe runs at start and then every 30 s, on its own connection. It never delays the start, and `/readyz` does not depend on it. The source has the four states of the Kafka source above. For this kind, `misconfigured` also covers a product or a version that Hune does not support. It also covers a server that refuses the plugin, TLS or the session statement.

The mandatory checks run in this order. The first failure gives the state and the reason:

| Check | Statement | It passes when |
| --- | --- | --- |
| M0 | `SELECT @@version, @@sql_mode, @@character_set_client, @@character_set_connection, @@character_set_results, @@time_zone, @@transaction_read_only, @@sql_select_limit, @@transaction_isolation` | The product and the version are supported, and the session has the values that Hune set. This check also runs on each new connection and after each reset. |
| M1 | `SHOW GRANTS FOR CURRENT_USER()`, and on MariaDB `SHOW GRANTS FOR PUBLIC`; the databases of `information_schema.SCHEMATA`; a read of `mysql.user` and of `performance_schema.events_statements_history` | Each line is `GRANT USAGE ON *.*`, or a grant of `SELECT` or `SELECT (<columns>)` on a named database or table. No line has `WITH GRANT OPTION`. No grant names or matches `mysql`, `sys`, `performance_schema` or `information_schema`. On MariaDB, `PUBLIC` has no grant. Each visible database matches a line. The two reads fail. |
| M2 | `SELECT COUNT(*) FROM information_schema.APPLICABLE_ROLES` and `SELECT CURRENT_ROLE()` | The count is 0, and the role is `NONE` (MySQL) or `NULL` (MariaDB). M2 also finds a role in `mandatory_roles` of MySQL. |

Check M0 refuses an older version, and another product of the same protocol, for example TiDB. The reason of a failed M1 names the number of the line. It never holds the text of the line, because a grant line of MariaDB can hold the hash of the password. A query on a `misconfigured` source fails at once with `502 source_misconfigured`.

Two advice checks never change the state. Each one writes the log line `source.advice` one time for each change. Check A1 tells that the global time limit of the server is 0. Check A2 tells that `local_infile` is `ON`.

## Backup and restore

The command `hune export --to <dir>` writes a store as a volume layout. The command `hune import --from <dir>` reads it into an empty store. The command `hune restore --uid <uid>` brings back a deleted dashboard. The history of the page restores an old version with no stop. A volume works well with `git`. Section 14.22 of the specification has the procedures.

## Upgrade

1. Read the [changelog](../CHANGELOG.md). It names each change of a key, of the format and of the schema.
2. Run `hune check-config` of the new binary on your file.
3. Make a backup with `hune export`.
4. Replace the binary. With a volume, stop the old process first, because the lock lets one writer run.
5. With PostgreSQL, update the Deployment with `RollingUpdate` and `maxUnavailable: 0`. The new pod upgrades the schema at its start. Before a release with a schema step, make a backup. A release 0.3.x binary refuses the new schema, so the first update from 0.3.x stops the old pods first (section 14.19).
6. A change of the document format needs no step. The server reads every released format and writes the current format at a save (section 14.20).
7. Find the log line `server.ready` and read each `config.warning`.

## Find a problem

| Symptom | Check |
| --- | --- |
| The process stops at start | The message names the key, the expected type or range, and the value. Run `check-config`. |
| `409 dashboard_changed` | The document changed under the page. Reload the dashboard. |
| `503 source_busy` | The source reached `max_concurrent` or the memory bound. Look at `hune_source_in_flight`. |
| `502 source_misconfigured` on a Kafka source | Read the log line `source.misconfigured`. Its field `reason` names the check (K0 to K4) and the first names. Fix the account, the list `brokers` or the certificate. |
| `422 query_limit` with `max_scan_offsets` | The range of the Kafka query is too wide. Make the range of offsets or of time smaller. |
| `422 query_error` with `kafka_code` 1 | Retention removed records of the range during the query. Run the query again. |
| `502 source_misconfigured` on a MySQL source | Read the log line `source.misconfigured`. Its field `reason` names the check (M0 to M2) and, for M1, the number of the grant line. Fix the grants, the roles, the session values of the server, the version or the certificate. |
| `422 query_error` with `mysql_code` 1792 | The server refused a write in the read-only transaction. A stored function that a view calls can cause it. When the SQL of the panel itself writes, report it as the [security policy](../SECURITY.md) tells. |
| `403 ceiling_exceeded` | A result went above a ceiling of the PDP or a key of the source. The body names the limit. |
| `503 pdp_unavailable` | The PDP does not answer or the answer is not valid. Hune never grants in this case. |
| The volume does not start | Another process holds the lock. The message names the path and the holder. |
| A change on the volume does not show | The catalog polls each volume at the `rescan_interval` of its block. |
