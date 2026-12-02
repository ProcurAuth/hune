# Hand-off report: lot src-ch-mtls (ClickHouse client certificate)

Branch `src-ch-mtls`, from `alert-int` at 246a3d6. Two commits: the specification, then the code and the tests.

## What the lot does

The owner decision of 2026-12-02 applies. A ClickHouse source can authenticate with a client certificate and no
password, as the other services of the operator do (`ssl_certificates` in `users.xml`).

| Part | Paragraphs | Change |
|---|---|---|
| Key `auth` | 8.2, 13.12 | `"password"` or `"client_certificate"`. No default. It is the local mode key of the block, as `channel.type` (C98): a key of the other value is a mode error of the engine (C46). |
| Keys of the certificate | 13.5, 13.6, 13.12, 13.13 | `client_cert_file`: a path key, as `ca_file` (1 to 64 PEM blocks `CERTIFICATE`, the first one is the certificate of Hune). `client_key`: a secret, forms E and F only, one PEM block `PRIVATE KEY` (PKCS #8), ECDSA P-256 or P-384, Ed25519 or RSA 2048 to 4096 bits. |
| Contradictions | 13.14 | C46 (mode errors), C47 (`client_certificate` needs `https`), C48 (the key is the key of the first certificate). |
| Headers | 8.3 | Always `X-ClickHouse-User`. With `client_certificate`: `X-ClickHouse-SSL-Certificate-Auth: on` and never `X-ClickHouse-Key`. |
| TLS | 8.5, 8.6 | The client authentication of rustls. A certificate alert of the server is `502 source_misconfigured`: in the handshake with TLS 1.2, and on the first read with TLS 1.3. The server name is checked in subjectAltName only, so a certificate with the name in the CN only fails. This was already the behaviour. |
| Account | 8.12, OPERATIONS | `IDENTIFIED WITH ssl_certificate CN`, the `users.d` form with `ssl_certificates` and its own profile, `caConfig` and `verificationMode` of the server, `readonly = 2`. |
| Other documents | 12.4 (T137), 12.10 to 12.14, 14.21, 16.5 (K28), 16.9 (C16 to C18), CONFIGURATION, README, CHANGELOG, implementation status, SECURITY, site | |

`print-config` shows `client_cert_file = "<path>"  # file` and `client_key = <hidden>  # file:<path>`.

## Spec issues

1. **The user stays necessary.** The brief says that `user` is not permitted with a certificate, because ClickHouse
   finds the user in the CN. ClickHouse 26.8.34.13 does not do this on its HTTP interface, and C16 proves it. The
   user comes from `X-ClickHouse-User`, and ClickHouse checks the CN against the names of that user. With no user
   header, ClickHouse uses the user `default`. Thus `user` stays necessary with both values, and only `password` is
   forbidden with a certificate. A user from the CN would be a hidden default.
2. **Place of the keys.** The brief proposes `tls.client_cert_file` and `tls.client_key_file`. The keys are in the
   block itself, next to `auth` and `user`. The engine supports a local mode key only in the same block. A key in a
   child block needs a change of the engine. The block `tls` also keeps one purpose: the check of the server. The
   file still has `client_cert_file = ...` and `client_key_file = ...`.
3. **One form of key.** `client_key` accepts PKCS #8 only. A key in the form PKCS #1 or SEC1 gives a message with
   the conversion command. The tool cert-manager writes PKCS #1 or SEC1 by default, so the operator sets
   `privateKey.encoding: PKCS8`. To decide: keep one form, or accept the two other forms too.
4. **Numbers.** C46 to C48, T137, K28 and the ClickHouse cases C16 to C18 are the next free numbers at 246a3d6. The
   lot `src-mongo-uri` runs at the same time and can take C46 or T137. Renumber one of the two lots at the merge.
5. **A change that breaks the files.** `auth` is necessary, so each file needs `auth = "password"` before the
   update (CHANGELOG `BREAKING:`). The fixtures, the examples, the deploy files and their fuzz seeds have the line.
6. **No check of the dates.** Hune does not check the dates of the client certificate at start. ClickHouse checks
   them at each handshake.
7. **A users.d user needs a profile of users.d.** Measured on 26.8.34.13: a user of `users.d` that names a profile
   of SQL stops the start of the server (code 180). 8.12 and OPERATIONS say it, and give the profile in XML.
8. **Seen, not changed: the secrets of Kubernetes.** A Secret volume mounts each file as a symbolic link. 13.6
   refuses a symbolic link as the last part of a path of `_file`. Thus `deploy/kubernetes` can stop at start, for
   each secret, not only for this lot. Not verified on a cluster.

## Test runs

All runs use the builder image `hune-builder`. The ClickHouse runs use one container of
`clickhouse/clickhouse-server:26.8.34.13` with the mounts of `tests/ci/source.sh`, and cargo in the builder with the
host network. The script removed the container after each run.

| Run | Result |
|---|---|
| `cargo test -p hune` (unit and integration) | Pass, with the new K28 tests of `config/tests/clickhouse_auth.rs`, `config/client_key.rs` and `server/sources.rs`. |
| `cargo test -p hclconf` | Pass. |
| `cargo test -p hune-source --no-fail-fast` | Pass, with the new tests of `request.rs`, `conn.rs` and `tests/tls.rs` (C18, TLS 1.2 and 1.3). Three Kafka tests of linear time failed under a load average of 50 of other sessions. They pass alone, and this lot does not touch them. |
| ClickHouse cases C01 to C17 and the ad hoc case (`--ignored`) | 37 of 37 pass. C16 and C17 ran again after a fix of an assertion of C16. |
| `cargo clippy -p hune -p hune-source -p hclconf --all-targets -- -D warnings` | Clean. |
| `cargo fmt --check` of the three crates | Clean. |
| `tests/ci/policy.sh` with the private word list | All checks pass. |
| `tools/ste_lint.py`, `scripts/check-docs.py`, `scripts/build-site.py` | Clean, and the site is up to date. |

Not run: the jobs `api`, `server` (`real_ch.rs`) and `browser`, and the full workspace. Their configuration comes from
`print-reference` or from the fixtures, which have `auth = "password"`.
