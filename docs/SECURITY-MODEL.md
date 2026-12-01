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

## What Hune protects

- **SQL stays on the server.** The server is the only place that builds SQL. A viewer sends no SQL. The server escapes each variable by its place in the text. A free text value becomes a literal. An identifier or a raw fragment comes from a closed list (section 7).
- **One read statement.** Hune accepts one statement that starts with `SELECT` or `WITH`. PostgreSQL also accepts `VALUES` and `TABLE`. A MongoDB query, a Kafka query and a Redis query are JSON trees with closed lists of names. A Prometheus query is PromQL text, and PromQL has no statement that writes. These checks are not the boundary. The account of the source is the boundary, and for Prometheus it is the network (8d.12).
- **Cross-site writes.** Each `POST`, `PUT` and `DELETE` passes a guard before Hune reads the body. The guard checks `Sec-Fetch-Site` or `Origin` and the type `application/json`. No answer has a CORS header. Hune sets no cookie (12.7).
- **Browser isolation.** The page has a strict content security policy with no inline script and no external origin. It renders values with `textContent` or on a canvas. A text panel is Markdown with no HTML. A link accepts only `http`, `https` or a relative URL (12.8).
- **Closed Kafka requests.** A Kafka source sends only nine read requests, at fixed versions. The encoder holds no other request, so Hune cannot produce a record, commit an offset, join a group or change a topic. A fetch has no group. Hune connects only to the brokers of the key `brokers`, and it stops on an address that the list does not hold (8c.3, 8c.5).
- **Bounded Kafka scans.** A Kafka query reads a range of offsets that Hune knows before the first fetch. A range above the scan bound is refused before any fetch. Caps on bytes, batches, partitions, rows and time also apply (8c.7). Hune filters the records itself, so a value of a variable is a typed operand and never a topic, a group or a name (7.45).
- **Closed Prometheus requests.** A Prometheus source sends only six read requests, with a fixed method and path. The encoder holds no other path, so Hune cannot write samples, delete series or stop the server. Hune connects only to the host of the key `url`, and it follows no redirect (8d.3, 8d.5).
- **Values in matchers only.** A value of a variable enters a PromQL text only as the value of a label matcher, inside its quote marks. The property PP proves it on the final text. A value never becomes a metric name, a function or a duration (7.53, 7.55).- **Closed Redis commands.** A Redis source sends only the read commands of a closed list (8f.5). The encoder holds no other command name, so Hune cannot write a key, run a script or select a database. Hune connects only to the host of its block, and it stops on a reply `MOVED` or `ASK` (8f.3, 8f.4).
- **Bounded Redis reads.** A Redis query reads only the keys of the patterns of `keys`, and never the value of a key of `redact`. A walk has a step cap, a value has a byte cap, and a range has a count cap (7.83, 8f.7). A value of a variable is a key, or a part of a key, and nothing else (7.87).
- **Secrets.** A secret accepts only `_env` and `_file`. A secret in clear text stops the start. Hune never writes a secret to a log, an error, `print-config`, a metric or a span.
- **Closed configuration.** An unknown block, an unknown key or a duplicate stops the start. Hune reads no environment variable that the file does not name.
- **Bounded work.** Each connection, body, queue, pool and cache has a bound. A bound that is reached gives an explicit code, never a silent cut (12.16).
- **Path safety.** The volume refuses a path that leaves its folder. It opens files with `O_NOFOLLOW` and writes a temporary file before a rename (5.12, 5.13).
- **Supply chain.** Each dependency has an exact version. `cargo deny` checks the licences, the sources and the advisories. The release is a static binary with a checksum (12.17).

## Access control

In the mode `authzen`, Hune asks the PDP before each operation. A refusal gives `403`. A PDP that does not answer gives `503`, never a grant. An unknown uid gives the same answer as a dashboard that the person cannot read, so a person learns nothing about names. The ceilings in an answer (`max_rows`, `max_duration`) lower the limits of the source. [Access and ProcurAuth](ACCESS.md) has the rules.

## What Hune does not protect

- In the mode `open`, each request that reaches the main port is trusted. The proxy is the only access control.
- A grant of `dashboard.read` gives each row that the stored SQL reads. Hune does not filter rows by person.
- A grant of `source.query` gives each read that the account of the source permits. The account limits the data. The grammar does not.
- The content of a Kafka record can be personal or secret data. A grant of `source.query` on a Kafka source gives the content of each listed topic. Hune filters no record by person (11.36, 12.18).
- A grant of `source.query` on a Prometheus source gives each series of the server or of the tenant. Prometheus has no roles. The operator MUST keep the write routes off and the port behind the network rules of section 8d.12 (12.21p).
- The value of a Redis key can be personal or secret data. A grant of `source.query` on a Redis source gives the value of each listed key that `redact` does not name. Hune filters no key by person (11.36r, 12.18).
- A person with write access to the volume or to the database can change any dashboard and its history. The history is not tamper-evident.
- A compromised edge can sign any identity. A compromised PDP can grant anything.
- A person who runs code in a pod of Hune can read the secret of the owner role of PostgreSQL and change the schema.
- The application role of PostgreSQL can make a large object, because PostgreSQL needs no right for it. The next start then refuses the database until the operator removes the object.
- Hune does not encrypt the volume or the database at rest.
- The ad hoc filters expose the listed columns to each viewer of a dashboard that uses them (12.9).
- A valid person can load a data source up to the limits. The limits bound the cost. They do not remove it.

Section 12.18 of the specification has the complete list.

## Test values

The repository holds fixed test keys and certificates in `tests/` and in `crates/*/tests/`. They belong to isolated tests. They are public on purpose and they protect nothing.
