# Security model

This document tells what Hune protects and how. Section 12 of the [specification](SPECIFICATION.md) has the full threat model. To report a vulnerability, read the [security policy](../SECURITY.md).

## Trust boundaries

Hune sits between a browser, a data source and, in the mode `authzen`, an edge and a PDP.

| Party | Hune trusts it for | Hune does not trust it for |
| --- | --- | --- |
| Browser | Nothing. Each request is checked. | The SQL, the document and the values. |
| Proxy or edge | The identity of the person (the token or the login). | The link has no TLS. Keep it on a private network. |
| PDP | The decision and the ceilings. | A grant outside the action document. |
| Data source account | The boundary of the data. | A free choice of statement. |
| Author of an alert | Nothing. Hune checks each document at save. | The queries, the channels and the texts. |
| Alert channel service | The delivery of a message. | Its answers: Hune keeps the status only. |

## What Hune protects

- **SQL stays on the server.** The server is the only place that builds SQL. A viewer sends no SQL. The server escapes each variable by its place in the text. A free text value becomes a literal. An identifier or a raw fragment comes from a closed list (section 7).
- **One read statement.** Hune accepts one statement that starts with `SELECT` or `WITH`. PostgreSQL and MySQL also accept `VALUES` and `TABLE`, and a MySQL query has no variable, no hint, no executable comment and no lock. A MongoDB query, a Kafka query and a Redis query are JSON trees with closed lists of names. A Prometheus query is PromQL text, and PromQL has no statement that writes. These checks are not the boundary. The account of the source is the boundary, and for Prometheus it is the network (8d.12).
- **Read-only access.** A ClickHouse account has a dedicated user, the profile `readonly = 2`, `MAX` constraints and `SELECT` grants only (8.12). A PostgreSQL source runs in a read-only transaction with a role that cannot write, and a MongoDB source has the role `read` only. A Kafka source has `Read` on its listed topics and `Describe` on its listed groups, by ACLs, and no other ACL. A MySQL source has an account with `SELECT` grants only and no role, a read-only session, and a read-only transaction for each query. A Prometheus server has no accounts, so the routes, the start flags and the network keep it read-only (8d.12). A probe refuses a PostgreSQL role, a MongoDB user, a Kafka account, a MySQL account, a Redis user or a Prometheus server with extra rights.
- **Read-only Redis user.** A Redis source has an ACL user with read commands only, on the key patterns of its block (8f.14).
- **Cross-site writes.** Each `POST`, `PUT` and `DELETE` passes a guard before Hune reads the body. The guard checks `Sec-Fetch-Site` or `Origin` and the type `application/json`. No answer has a CORS header. Hune sets no cookie (12.7).
- **Browser isolation.** The page has a strict content security policy with no inline script and no external origin. It renders values with `textContent` or on a canvas. A text panel is Markdown with no HTML. A link accepts only `http`, `https` or a relative URL (12.8).
- **Closed Kafka requests.** A Kafka source sends only nine read requests, at fixed versions. The encoder holds no other request, so Hune cannot produce a record, commit an offset, join a group or change a topic. A fetch has no group. Hune connects only to the brokers of the key `brokers`, and it stops on an address that the list does not hold (8c.3, 8c.5).
- **Closed MySQL client.** A MySQL source sends the SQL in one `COM_STMT_PREPARE`, so a second statement cannot run. The client sends six commands only. It never sets `CLIENT_LOCAL_FILES` or `CLIENT_MULTI_STATEMENTS`, and it answers no request of the server for a file (8e.17). It pins the session and reads the values back on each connection (8e.5).
- **Bounded Kafka scans.** A Kafka query reads a range of offsets that Hune knows before the first fetch. A range above the scan bound is refused before any fetch. Caps on bytes, batches, partitions, rows and time also apply (8c.7). Hune filters the records itself, so a value of a variable is a typed operand and never a topic, a group or a name (7.45).
- **Closed Prometheus requests.** A Prometheus source sends only six read requests, with a fixed method and path. The encoder holds no other path, so Hune cannot write samples, delete series or stop the server. Hune connects only to the host of the key `url`, and it follows no redirect (8d.3, 8d.5).
- **Values in matchers only.** A value of a variable enters a PromQL text only as the value of a label matcher, inside its quote marks. The property PP proves it on the final text. A value never becomes a metric name, a function or a duration (7.53, 7.55).
- **Closed Redis commands.** A Redis source sends only the read commands of a closed list (8f.5). The encoder holds no other command name, so Hune cannot write a key, run a script or select a database. Hune connects only to the host of its block, and it stops on a reply `MOVED` or `ASK` (8f.3, 8f.4).
- **Bounded Redis reads.** A Redis query reads only the keys of the patterns of `keys`, and never the value of a key of `redact`. A walk has a step cap, a value has a byte cap, and a range has a count cap (7.83, 8f.7). A value of a variable is a key, or a part of a key, and nothing else (7.87).
- **Secrets.** A secret accepts only `_env` and `_file`. A secret in clear text stops the start. Hune never writes a secret to a log, an error, `print-config`, a metric or a span. The URI of a MongoDB source can hold a password. Such a URI comes only from `uri_env` or `uri_file`, and each output hides the password (13.13, 13.20).
- **Closed configuration.** An unknown block, an unknown key or a duplicate stops the start. Hune reads no environment variable that the file does not name.
- **Bounded work.** Each connection, body, queue, pool and cache has a bound. A bound that is reached gives an explicit code, never a silent cut (12.16).
- **Path safety.** The volume refuses a path that leaves its folder. It opens files with `O_NOFOLLOW` and writes a temporary file before a rename (5.12, 5.13).
- **One instance for each volume.** A lock on the volume and a lock on the SQLite state file let one Hune process use them. A second process stops at start (12.18).
- **Supply chain.** Each dependency has an exact version. `cargo deny` checks the licences, the sources and the advisories. The SQLite library is a vendored copy with a lock file, built from source with no network and no tool lookup. The release is a static binary with a checksum (12.17).
- **Alerts.** An alert is a closed JSON document. Its author names sources and channels, never a URL or a key. The PDP checks `source.query` and `channel.notify` at each save. Each message has a fixed text, or the template of its author. A label value from a source stays text in each channel (28.3, 31.4). The destination of a bot is a choice of a person with `alert.channel.write`, which `channel.notify` does not give (T194, T195, T201).

## Access control

In the mode `authzen`, Hune asks the PDP before each operation. A refusal gives `403`. A PDP that does not answer gives `503`, never a grant. An unknown uid gives the same answer as a dashboard that the person cannot read, so a person learns nothing about names. The ceilings in an answer (`max_rows`, `max_duration`) lower the limits of the source. [Access and ProcurAuth](ACCESS.md) has the rules.

## What Hune does not protect

- In the mode `open`, each request that reaches the main port is trusted. The proxy is the only access control.
- A grant of `dashboard.read` gives each row that the stored SQL reads. Hune does not filter rows by person.
- A grant of `source.query` gives each read that the account of the source permits. The account limits the data. The grammar does not.
- The content of a Kafka record can be personal or secret data. A grant of `source.query` on a Kafka source gives the content of each listed topic. Hune filters no record by person (11.36, 12.18).
- A grant of `source.query` on a Prometheus source gives each series of the server or of the tenant. Prometheus has no roles. The operator MUST keep the write routes off and the port behind the network rules of section 8d.12 (12.21p).
- A MySQL query can read each database and each table that the grants of the account cover. The key `database` is only the default (11.37).
- A view of a MySQL source can call a stored function, which runs with the rights of its definer. The read-only transaction refuses its writes, but not its time or its locks (8e.16).
- The value of a Redis key can be personal or secret data. A grant of `source.query` on a Redis source gives the value of each listed key that `redact` does not name. Hune filters no key by person (11.36r, 12.18).
- A person with write access to the volume or to the database can change any dashboard and its history. The history is not tamper-evident.
- A compromised edge can sign any identity. A compromised PDP can grant anything.
- A person who runs code in a pod of Hune can read the secret of the owner role of PostgreSQL and change the schema.
- The application role of PostgreSQL can make a large object, because PostgreSQL needs no right for it. The next start then refuses the database until the operator removes the object.
- Hune does not encrypt the volume or the database at rest.
- The ad hoc filters expose the listed columns to each viewer of a dashboard that uses them (12.9).
- The option `tlsInsecure` of a MongoDB URI turns off the check of the certificate of the server. A person in the middle can then read and change the link. Hune writes a warning at each start (13.15, T138).
- A valid person can load a data source up to the limits. The limits bound the cost. They do not remove it.
- A person can have the grants to write an alert, to query a source and to notify a channel. That person can send the data of the source to the readers of the channel.
- No alert message goes out while the state backend is away or no instance leads.
- A writable volume lets each person with `alert.write` on a folder save an alert there. The alert runs its queries with the account of its sources (12.4).
- The seed of a PostgreSQL store trusts the files of the image. Hune checks their format and never their intent (12.4).
- The SQLite file of the alert state has the mode 0600 and is not encrypted. A person who can write to the file can change the state of the alerts.
- A stuck alert scheduler on a SQLite state stops the process. Only a supervisor starts it again.
- The token of a Telegram channel and the URL of a Discord webhook hold their secret in the URL path.
- A portal or webhook channel with an `http` URL sends its key and its messages in clear text. Use it only on a private network that you trust (31.5, T193).

Section 12.18 of the specification has the complete list, and section 31.7 gives the list of the alerts.

## Test values

The repository holds fixed test keys and certificates in `tests/` and in `crates/*/tests/`. They belong to isolated tests. They are public on purpose and they protect nothing.
