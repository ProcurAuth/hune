# Operations

This document is for the operator of Hune. Part 6 of the [specification](SPECIFICATION.md) has the full rules (sections 13 and 14).

## Run it

Hune runs as one process: `hune serve -c <file>`. The release archive has a `Dockerfile` for a local image and the folder `deploy/`. The folder holds Docker Compose files for the two topologies and Kubernetes manifests. The project publishes no container image.

| Topology | Store | Instances | Folder |
| --- | --- | --- | --- |
| Local | A volume (a folder) | One process for each volume | `deploy/compose/volume/` |
| Distributed | PostgreSQL | Two or more | `deploy/compose/postgres/` and `deploy/kubernetes/` |

The `deploy/compose/postgres/` example is not highly available: its one PostgreSQL is a single point of failure. The Kubernetes example uses CloudNativePG.

A process with a PostgreSQL store makes and upgrades its own schema at start, in the same binary. No command and no Job does it. The platform makes the database and two roles. The owner role owns the database. The application role has only the data rights.

The block `storage.postgres.owner` names a separate owner role. The block is optional: without it, the application role is the owner.

Section 14.12 of the specification has the details.

Before the first start, run `hune check-config -c <file>`. It finds each error that `serve` finds. Then run `hune print-config -c <file>`. It shows the value and the source of each key, and it hides secrets.

With a volume, also run `hune check-files -c <file>`. It reads the files of the volume with the checks of the start and of the save, and it writes each fault with its file. It reads no secret, writes nothing and uses no network, so a CI job can run it. Mount the files at `storage.volume.path`. The exit code is 0 when each file is valid, and 1 for a fault. A PostgreSQL store gets the same checks on its seed directory.

## One instance for each volume

A volume has one Hune instance. A second `hune serve` on the same directory stops at start, and its error names `storage.volume.path` or `alerting.state_path`. This rule holds for a read-only volume too. A read-only instance and a writable instance on one directory hold different locks. They are not a pair of replicas. Several replicas need a PostgreSQL store.

A file system with no `flock` gives the log event `store.lock_unsupported`, and the start continues. The lock then protects nothing, so run no second process.

## Run under a supervisor

Run Hune under a supervisor that restarts it: the restart policy of the container platform (`restart: unless-stopped` in the Compose files), or `Restart=always` of systemd. The process aborts in one case on purpose. When the scheduler of the alerts on a SQLite state has no complete tick for too long, Hune writes the event `alerting.leader.stuck` and stops. The restart finds the state file in a consistent state. Read the log before the line to find the cause.

## Network

Hune has two listeners. `server.listen` serves the page and the API. `server.ops_listen` serves `/livez`, `/readyz` and `/metrics` and needs no token. Keep the ops port on a private network. Both listeners speak plain HTTP, so a proxy ends TLS.

In the mode `open`, a reverse proxy must authenticate each request. Put it in front of each path prefix of Hune. The link from the proxy to Hune must stay on a private network.

## Path prefixes

Hune serves each route from the root `/`, and the configuration has no prefix. The proxy publishes Hune under a path prefix and removes the prefix of each request. Two or more prefixes can lead to the same Hune at the same time. Section 12.6a of the specification has the rules.

- End each prefix with `/`, and end the URL of `proxy_pass` with `/`. Then nginx removes the prefix. It also sends the address with no final `/` to the address with it.
- Give each prefix the same access lines.
- Keep the header `Host`, or set `X-Forwarded-Host`. The write guard compares the host of `Origin` with it.
- Do not send `X-Forwarded-Prefix`. Hune does not read it.
- Hune sets no cookie and sends no redirect. The login and its cookie belong to the proxy or to the edge.
- `alerting.public_url` is the one address with a prefix. It is the link of the messages of the alerts.

The same Hune under `/hune/` and under `/grafana/`:

```nginx
upstream hune {
    server hune:8080;
    keepalive 16;
}

location /hune/ {
    auth_request       /auth/verify;
    proxy_pass         http://hune/;
    proxy_http_version 1.1;
    proxy_set_header   Connection "";
    proxy_set_header   Host $host;
    proxy_set_header   X-Request-Id $request_id;
}

location /grafana/ {
    auth_request       /auth/verify;
    proxy_pass         http://hune/;
    proxy_http_version 1.1;
    proxy_set_header   Connection "";
    proxy_set_header   Host $host;
    proxy_set_header   X-Request-Id $request_id;
}
```

The address `/hune/d/nodes` and the address `/grafana/d/nodes` show the same dashboard. Each page stays under the prefix of its address. A location that keeps the prefix is an error: the page shows "This address does not exist." and does not load its files.

The two prefixes share the storage of the browser, so a draft shows under both. Two different instances of Hune on one host name share it too. To keep their drafts apart, give each instance its own host name.

In the mode `authzen`, the edge maps `/.well-known/procurauth/` of the origin to the same path of Hune, with no prefix.

After the import from Grafana, `/grafana/` can lead to Hune for 6 months. The nginx maps of `hune import-grafana --nginx-map` then send a changed uid and a short link of Grafana to their new address (section 15.17).

## Health

| Route | Answer |
| --- | --- |
| `/livez` | `200` while the process runs. The command `hune health -c <file>` calls it. |
| `/readyz` | `503` during the schema work, before the first load of the catalog and after the stop signal, else `200`. The body is JSON. A source that is down never makes it fail. With the alert module, the member `alerting` gives `off`, `leader`, `follower` or `paused`, and it never changes the status. |
| `/metrics` | The Prometheus text format. |

The metrics have the prefix `hune_`. They count requests, query time and rows for each source, the queue wait, the store state and the PDP calls. The metrics `hune_alert_*` give the leader, the runs, the incidents and the messages of the alerts (26.20).

## Logs and telemetry

`serve` writes one JSON object for each line on the standard output. Each line has `ts`, `level` and `event`. A line of a request has `request_id`. The key `log.level` sets the lowest level. Hune writes an audit line `dashboard.changed` for each change of a dashboard, and `alert.changed` for each change of an alert. In the mode `authzen`, the line has the subject.

With `telemetry.enabled = true`, Hune exports traces with OTLP. Set each telemetry value in the file. Hune reads no `OTEL_*` variable.

## Limits

Each source has keys for the time, the rows, the bytes, the size of a query and the number of queries at the same time. The server has bounds for the connections, the bodies, the validations and the memory of the results in flight. A bound that is reached gives a code and, when a retry can work, `Retry-After`. Section 12.16 of the specification lists the bounds. In the mode `authzen`, the PDP can lower the limits of a source for a person.

## Stop

SIGTERM and SIGINT start a graceful stop. `/readyz` answers `503` first. Hune waits 5 seconds. It stops the accept, lets the requests in flight end for `server.shutdown_grace` and cancels the queries that remain. Give the container more time than the grace plus 5 seconds. The leader of the alerts starts no run and no message after the signal, and it releases its lock or closes the SQLite file.

## A ClickHouse source with a client certificate

A block `clickhouse "<id>"` with `auth = "client_certificate"` uses a client certificate and no password for its login. The account and the server need four items. Sections 8.6 and 8.12 of the specification have the full rules.

A block `clickhouse "<id>"` with `auth = "user_only"` sends the user and no secret. The ClickHouse user has no password and MUST have a `HOST` restriction to the network of Hune. Hune does not check this restriction. At each start, Hune warns about a host that is not a loopback address (W21).

1. The HTTPS interface of ClickHouse asks for the client certificate and checks it. In `openSSL.server`, `caConfig` names the CA file of the client certificates. `verificationMode` is `relaxed` or `strict`.
2. The ClickHouse user has the CN of the client certificate in `ssl_certificates`, and no password.
3. The settings profile of the user has `readonly = 2` and the constraints of 8.12. The user has `SELECT` grants only. Hune sends its limits as settings in each request, and `readonly = 1` refuses them.
4. The server certificate holds the name of `server_name`, or the host of the URL without `server_name`, in subjectAltName. A certificate that has the name in the CN only fails the check of Hune, also when other clients accept it.

A file of `config.d` of the server, for item 1:

```xml
<clickhouse>
    <openSSL>
        <server>
            <caConfig>/etc/clickhouse-server/tls/client-ca.pem</caConfig>
            <verificationMode>relaxed</verificationMode>
        </server>
    </openSSL>
</clickhouse>
```

A file of `users.d`, for item 2. A user of these files takes a profile of these files: the name of a profile of SQL stops the start of the server. Thus put the profile `hune_readonly` of item 3 in a file of `users.d` too. Section 8.12 gives this profile in XML.

```xml
<clickhouse>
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

The key `user` of the block names the ClickHouse user (`hune` here). Hune sends it in `X-ClickHouse-User` with `X-ClickHouse-SSL-Certificate-Auth: on`, and it sends no password. ClickHouse then checks the CN of the certificate against the names of this user.

The file of `client_cert_file` holds the certificate in PEM, then the certificates of its chain. The secret `client_key` holds the private key in one PEM block `PRIVATE KEY` (PKCS #8). Convert a key in another form with this command:

```sh
openssl pkcs8 -topk8 -nocrypt -in client.key -out client.pk8.key
```

A new server certificate for item 4 needs the extension subjectAltName. For example, add `-addext "subjectAltName=DNS:clickhouse"` to the command `openssl req` that makes it.

`hune check-config` checks the two files at start: the PEM blocks, the type of the key, and that the key matches the certificate (C25). The probe then gives the state of the source. The usual faults:

| Message of the probe | Cause |
| --- | --- |
| `certificate is not valid for any names` | The server certificate has no subjectAltName (item 4). |
| `certificate not valid for name` | The subjectAltName of the server certificate does not hold the name that Hune checks (`server_name`, or the host of the URL). |
| The TLS alert `unknown_ca` or `bad_certificate` | ClickHouse does not trust the CA of the client certificate (item 1). |
| The code 516 | The CN of the certificate is not a name of the user, or the server asks for no client certificate (items 1 and 2). |
| `readonly` is not 2 | The profile of the user (item 3). |

To change the certificate, follow the runbook of 14.21 of the specification.

## A MongoDB source

A block `mongodb "<id>"` reads from MongoDB. Its URI gives the hosts, TLS and the login. The user of the URI is the real boundary. [Configuration](CONFIGURATION.md) shows the block. Sections 8b.4, 8b.12 and 8b.13 of the specification have the full rules.

Hune supports MongoDB 7.0 and newer releases. The user MUST be a dedicated user with the built-in role `read` on each database of `databases`, and no other role. The login is SCRAM-SHA-256, SCRAM-SHA-1, MONGODB-X509 or PLAIN over TLS.

Commands in `mongosh`, as the owner of the database, for a user with a password:

```js
db.getSiblingDB("admin").createUser({
  user: "hune_ro",
  pwd: passwordPrompt(),
  mechanisms: ["SCRAM-SHA-256"],
  roles: [ { role: "read", db: "analytics" } ]
})
```

For MONGODB-X509, the user lives in `$external`. Its name is the subject of the client certificate, in the form of RFC 2253:

```js
db.getSiblingDB("$external").runCommand({
  createUser: "CN=hune-ro,OU=dashboards,O=example",
  roles: [ { role: "read", db: "analytics" } ]
})
```

The probe runs at start and then every 30 s. It reads the user, the roles and the privileges with `connectionStatus`, and it refuses a user that can do more than read. With MONGODB-X509, the probe checks the user that the server took from the certificate. With a replica set, the probe also refuses a set that announces a host that the URI does not list.

A certificate of the server that has its name only in the Common Name fails the name check. The state is then `misconfigured`, and the log line `source.misconfigured` tells the reason. Get a certificate with the name in its subjectAltName. As a last choice, `tlsInsecure=true` in the URI turns the check off. Hune then writes a warning at each start, because a person in the middle can read the link.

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

## A Prometheus source

A block `prometheus "<id>"` reads from Prometheus, or from a server that copies its HTTP API: VictoriaMetrics, Grafana Mimir or Thanos Query. Prometheus has no accounts and no roles, so a credential that the server accepts can use each route of its port. The routes, the start flags and the network are the real boundary. [Configuration](CONFIGURATION.md) shows the block. Sections 8d.11 and 8d.12 of the specification have the full rules.

The operator MUST make these four points true:

- The process has no write route on. For Prometheus, the flags `web.enable-admin-api`, `web.enable-lifecycle`, `web.enable-remote-write-receiver` and `web.enable-otlp-receiver` are off. The block sets `flags_check = "required"`.
- Only Hune, or a proxy that lets through the six read requests of section 8d.5, reaches the port of the server.
- The credential of Hune is its own. No other application uses it.
- A server with tenants gives Hune a tenant that holds only the data of the dashboards.

The flags of Prometheus are off by default. A start command with none of the four flags meets the first point. The rules of this nginx proxy let only the read routes reach a server that has the write routes on:

```nginx
location ~ ^/api/v1/(query|query_range|labels|status/buildinfo|status/flags)$ { proxy_pass http://prometheus:9090; }
location ~ ^/api/v1/label/[A-Za-z_][A-Za-z0-9_]*/values$ { limit_except GET { deny all; } proxy_pass http://prometheus:9090; }
location / { return 403; }
```

VictoriaMetrics serves an admin snapshot and `/-/reload` with no flag, and it has no `flags` route. Its block sets `flags_check = "none"`, and only the network guards the server. Use the proxy above. Grafana Mimir and Thanos Query also need `flags_check = "none"`. A Mimir block needs the path prefix `/prometheus` in `url` and the header `X-Scope-OrgID`, and a Thanos block needs the header `THANOS-TENANT`. Give the header value with `header_value_env` or `header_value_file`.

Set the flags `query.timeout`, `query.max-samples` and `query.max-concurrency` of the server. They limit the cost of a query on the server. The keys of the block limit only what Hune accepts.

The probe runs at start and then every 30 s. It never delays the start, and `/readyz` does not depend on it. The state of the source is one of these:

| State | When |
| --- | --- |
| `unknown` | Before the first result of the probe. |
| `up` | Each check passed. |
| `misconfigured` | A check failed with an answer of the server. Examples: P2, a status 3xx, 401 or 404, an answer of a wrong shape, or a failed certificate check. |
| `down` | The probe failed for another reason, or a query got `503 source_unavailable` after the last good probe. |

The checks run in this order. The first failure gives the state and the reason:

| Check | It passes when |
| --- | --- |
| P0 | `GET /api/v1/status/buildinfo` gives the status 200 and a version text. |
| P1 | The query `vector(1)` gives one series, with no label and the value 1. |
| P2 | Only with `flags_check = "required"`. The four flags are `false`, and `enable-feature` names no write receiver. |

A query on a `misconfigured` source fails at once with `502 source_misconfigured`. Hune sends nothing to the server until a probe succeeds. The check P2 cannot prove all points. A load balancer can send each request to another process, and a restart can change the flags between two probes. A proxy can serve other routes. Hune never calls a write route to test it.

Each Prometheus source has one pool, with `max_concurrent` idle connections at most. Prometheus keeps an idle connection for 5 minutes or more, and Hune closes it after 5 s.

The [development guide](DEVELOPMENT.md) describes the container tests of the Prometheus source, the cases PQ01 to PQ16 and the job `promsource`.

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

## A Redis, KeyDB or Valkey source

A block `redis "<id>"` reads from Redis, from KeyDB or from Valkey. The ACL user of the block is the real boundary. [Configuration](CONFIGURATION.md) shows the block. Sections 8f.13 and 8f.14 of the specification have the full rules.

The server MUST have ACLs: Redis 6.2 or later, KeyDB 6.3, or Valkey 7.2 or later. The account MUST have these items:

- A dedicated ACL user, which is not the user `default`, with a password.
- The key patterns of the key `keys`, and no `~*`.
- The read commands that the queries need, and no category, not even `@read`.

A query type with no command in the account gives `502 source_access_denied`.

Command for Redis 7 or later and for Valkey, as an administrator of the server:

```text
ACL SETUSER hune_ro reset on ><the password of the secret store> ~rpc:ban:* ~hb:* resetchannels -@all +info +dbsize +slowlog|get +scan +type +pttl +getrange +hmget +hscan +lrange +sscan +zrange +acl|getuser
```

For Redis 6.2 and KeyDB, write the user in the ACL file of the server (`aclfile`) with the hash of the password:

```text
user hune_ro on #<the SHA-256 of the password> ~rpc:ban:* ~hb:* resetchannels -@all +info +dbsize +slowlog|get +scan +type +pttl +getrange +hmget +hscan +lrange +sscan +zrange +acl|getuser
```

The grant `acl|getuser` is for `account_check = "acl"`. It lets the user read the password hashes of each user of the server. Use long random passwords for each user. Or set `account_check = "none"` and remove this grant. Then the probe does not check the rules of the user, and Hune writes the warning W15.

The server SHOULD also have these settings. Hune cannot check them:

- The user `default` is `off`, or it has a long password. A user `default` with `nopass` gives each right to each client on the network.
- No `rename-command` that gives the name of a read command to another command.
- TLS on the port of Hune. The server is on a private network.
- A `maxclients` that is higher than the sum of `max_concurrent + 1` of each Hune source and the connections of the other clients.

The probe runs at start and then every 30 s. It never delays the start, and `/readyz` does not depend on it. The states are the states of the Kafka source above. The mandatory checks run in this order, and the first failure gives the reason:

| Check | It passes when |
| --- | --- |
| R0 | The server is a standalone server of version 6.2.0 or later. |
| R1 | With `account_check = "acl"`: the user is on, has no `nopass`, has only the read commands of the list, no key pattern `*`, and no selector. |

The advice check A1 never changes the state. It writes the log line `source.advice` one time for each change. It tells that a pattern of the key `keys` is not a key pattern of the account.

A source holds up to `max_concurrent + 1` connections. A command that the server runs blocks the other clients of the server. Hune bounds the cost of each command. The key `scan_count` and the caps of the block set the load.

A walk of SCAN reads the whole key space of the database 0. Set `max_scan_steps` with the size of the key space in mind.

The slow log of the server keeps the arguments of the commands of each client. The query `slowlog` of Hune drops them, but the account can read them with `slowlog|get`. Remove this grant when the slow log can hold secrets.

## Alerting

The alert module works with a volume store and with a PostgreSQL store. The state of the alerts is in one of three places. It is a SQLite file for a volume. It is the store database for a PostgreSQL store. It can also be the database of the block `alerting.postgres`.

- With a PostgreSQL state, one instance at a time runs the alerts: the leader holds a session lock of PostgreSQL. The other instances wait and take the lock when the leader stops.
- With a SQLite state, the one process of the volume is always the leader. There is no election. Section 26.1b of the specification has the rules.
- The host of a PostgreSQL state database MUST reach the primary server directly: `storage.postgres.host`, or `alerting.postgres.host`. A pooler between Hune and the server is not valid, because the lock needs one session.
- With `alerting.postgres`, each start of `serve` makes or upgrades the schema of that database with its owner role. The work never delays `/readyz`: the dashboards serve while it waits. No Job does this work.
- With `storage.read_only = false`, people create and change alerts in the page, on a volume and on PostgreSQL. With `storage.read_only = true`, the alerts are read-only. To change an alert, change its file and deploy it. The leader applies the change after one `rescan_interval`. Keep the files in `git`.
- A read-only volume needs a place for the state: the key `alerting.state_path`, with a path outside the volume, or the block `alerting.postgres`.
- Before a deploy of alert files, run `hune check-files -c <file>` on them. A file that is not valid stops the start of each pod, and the command finds it first. The command also finds a file that the save of the page refuses, for example `instant` on a ClickHouse query.
- The default SQLite file is `<storage.volume.path>/.hune/state.sqlite3`. A `git clean` or a restore of the volume can remove it. `print-config` shows the path that applies. Give `alerting.state_path` a path outside the volume when git manages the volume.
- Anyone with `alert.write` on a folder can save an alert there, also on a writable volume. The alert runs its queries with the account of the source. Give the right with care.
- A `portal` or `webhook` channel can reach a service of the same cluster in plain HTTP. Give an `http` URL: the scheme is the choice. Hune then sends the key and the messages with no TLS. The start writes a warning for a host that is not a loopback address. A file whose channels all use plain HTTP has no `alerting.ca_file`. Let only the pods of Hune reach the port of the service, for example with a NetworkPolicy.
- Watch two metrics from a system outside Hune. The sum of `hune_alert_leader` over the instances is 1. The newest `hune_alert_last_tick_timestamp_seconds` is less than 60 s old.
- When the state backend is away, the module pauses: no run and no message. The event `alerting.paused` gives the reason, and `alerting.resumed` follows. Each alert that is overdue then runs one time.
- Section 31.8 gives the procedures for a flood of messages, a stuck leader, a leaked channel key and an author who loses a grant.

## Backup and restore

The command `hune export --to <dir>` writes a store as a volume layout, with the alerts but not their state.

The command `hune import --from <dir>` reads it into an empty store. The command `hune restore --uid <uid>` brings back a deleted dashboard, and `hune restore --alert <uid>` a deleted alert. The history of the page restores an old version with no stop. A volume works well with `git`. The commands that write to a store (`import`, `restore` and the target of `copy-store`) need `storage.read_only = false` in their file. Section 14.22 of the specification has the procedures.

## Back up the SQLite state

The state of the alerts of a volume is a SQLite file. `hune export` does not copy it. Back it up by a stop and a copy:

1. Stop Hune with SIGTERM and wait for the exit.
2. Copy the file `state.sqlite3`, and its files `-wal` and `-shm` when they exist.
3. Start Hune.

Hune has no command that backs up an instance in operation. To restore, stop Hune, put the file in place and start Hune. Hune refuses a file that has a schema newer than its window.

## Seed a PostgreSQL store from the image

The key `storage.postgres.seed_path` fills a PostgreSQL store from files that the image holds. Use it for the dashboards that a team keeps in git.

1. Put the files in the image, for example in `/var/lib/hune/seed`, in the layout of a volume. The directory has no `.history`, `.history-alert` or `.hune` entry.
2. Run `hune check-files -c <file>` on the built image. It checks the seed files with the checks of the start.
3. Give `storage.postgres.seed_path` in the file, with `storage.read_only = false`.
4. Start Hune. The log line `store.seed.done` gives the counts: `created`, `unchanged`, `kept` and `deleted`.

The seed only creates. A document that the store holds, or held before, is never changed. A deleted document stays deleted. A later change of a file in git does not reach the store. Two replicas that start together are safe. Section 14.27 of the specification has the details.

## Upgrade

1. Read the [changelog](../CHANGELOG.md). It names each change of a key, of the format and of the schema.
2. Run `hune check-config` of the new binary on your file. A file from 0.9 needs a rewrite: see "Rewrite a 0.9 file" in [Configuration](CONFIGURATION.md#rewrite-a-09-file).
3. Make a backup with `hune export`.
4. Replace the binary. With a volume, stop the old process first, because the lock lets one instance run.
5. With PostgreSQL, update the Deployment with `RollingUpdate` and `maxUnavailable: 0`. The new pod upgrades the schema at its start. Before a release with a schema step, make a backup. A release 0.3.x binary refuses the new schema, so the first update from 0.3.x stops the old pods first (section 14.19).
6. The first release with the alert module adds the schema step 4 and the block `alerting`. Add `alerting { enabled = false }` to each file before the update (section 14.19).
7. A change of the document format needs no step. The server reads every released format and writes the current format at a save (section 14.20).
8. Find the log line `server.ready` and read each `config.warning`.

## Find a problem

| Symptom | Check |
| --- | --- |
| The process stops at start | The message names the key, the expected type or range, and the value. Run `check-config`. |
| The process stops at start: a file of a volume `is not valid` | Run `check-files`. It writes each fault of each file, with the pointer and the code. |
| `409 dashboard_changed` | The document changed under the page. Reload the dashboard. |
| `503 source_busy` | The source reached `max_concurrent` or the memory bound. Look at `hune_source_in_flight`. |
| `502 source_misconfigured` on a Kafka source | Read the log line `source.misconfigured`. Its field `reason` names the check (K0 to K4) and the first names. Fix the account, the list `brokers` or the certificate. |
| `422 query_limit` with `max_scan_offsets` | The range of the Kafka query is too wide. Make the range of offsets or of time smaller. |
| `422 query_error` with `kafka_code` 1 | Retention removed records of the range during the query. Run the query again. |
| `502 source_misconfigured` on a Prometheus source | Read the log line `source.misconfigured`. Its field `reason` names the check (P0 to P2) and the first flag that is on. Fix the flags, the path prefix, the credential or the certificate. |
| `422 query_limit` with `max_series` or `max_result_bytes` | The answer of the Prometheus query is too large. Add a label filter, or make the range or the step larger. |
| `422 query_error` with `prometheus_error_type` | The server refused the query. The message holds the first line of the error of the server. A warning of the server is also an error. |
| `502 source_misconfigured` on a MySQL source | Read the log line `source.misconfigured`. Its field `reason` names the check (M0 to M2) and, for M1, the number of the grant line. Fix the grants, the roles, the session values of the server, the version or the certificate. |
| `422 query_error` with `mysql_code` 1792 | The server refused a write in the read-only transaction. A stored function that a view calls can cause it. When the SQL of the panel itself writes, report it as the [security policy](../SECURITY.md) tells. |
| `502 source_misconfigured` on a Redis source | Read the log line `source.misconfigured`. Its field `reason` names the check (R0 or R1) and the first rule. Fix the user, the login or the certificate. |
| `502 source_access_denied` on a Redis source | The account lacks the command of the query type, or a key pattern. Read the advice A1 and grant the command. |
| `422 query_limit` with `max_scan_steps` | The walk of the query needs more steps than the key permits. Use a more exact pattern, or set a higher cap. |
| `403 ceiling_exceeded` | A result went above a ceiling of the PDP or a key of the source. The body names the limit. |
| `503 pdp_unavailable` | The PDP does not answer or the answer is not valid. Hune never grants in this case. |
| `503 alerting_unavailable` | The state backend does not answer for the state of the alerts. The runs pause. Read the event `alerting.paused`. |
| `403 read_only_store` | The store is read-only (`storage.read_only = true`). Change the files and deploy them, or use a writable store. |
| The process stops and restarts with the event `alerting.leader.stuck` | The scheduler of the alerts on a SQLite state made no tick. The supervisor restarts the process. Read the log before the line. |
| `404 alerting_disabled` | The file has `alerting { enabled = false }`, so the routes of the alerts do not exist. |
| The volume does not start | Another process holds the lock. The message names the path and the holder. One volume has one instance. |
| The state of the alerts is empty after a restore of the volume | The restore removed the default file `.hune/state.sqlite3`. Give `alerting.state_path` a path outside the volume. |
| A change on the volume does not show | The catalog scans the volume at `storage.volume.rescan_interval`. |
