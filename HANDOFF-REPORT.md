# Handoff report: lot src-mongo-uri

Branch `src-mongo-uri`, from `alert-int` at 246a3d6. The owner decision of 2026-12-02 gives one MongoDB connection string to a `mongodb "<id>"` block, with no list of permitted options. A correction of the same day says that the URI can be a secret or not.

## What changed

- The spec came first (commit 1a0aaa3, then d28bb9c and bc786d4). It changes 8b.1, 8b.3, 8b.4, 8b.9, 8b.12, 8b.13, 8b.15 and 8b.16. 8b.4 has a table of the options of the URI and a table of the options that Hune sets.
- Section 13 changes 13.5, the block table, 13.12b, 13.13, 13.14, 13.15, 13.18, 13.20 and 13.24. C22 and C26 are removed, C27 changes, and C28 is new. W8 changes, and W16 is new.
- Other pages: 12.13, 12.14, 12.20, T31, T48, the new threats T137 and T138, K18, 16.9b (MS10, MS12 and the new MS21) and 19.33. Also CONFIGURATION, OPERATIONS, SECURITY-MODEL, README, CHANGELOG (`BREAKING:`), the site and the generated reference.
- `uri` has the forms V, E and F. A value in the file with a password or an option of a credential stops the start in each read mode. These options are `tlsCertificateKeyFilePassword`, `proxyPassword` and `authMechanismProperties`. Each output hides the password and these options. An error of the key table hides the whole value (the new flag `hide_value` of the engine).
- The parser of the driver reads the URI at start. Hune refuses `mongodb+srv`, 18 options by name, MONGODB-OIDC, MONGODB-CR, a URI with no login and a relative path. It also refuses MONGODB-X509 with no key file, and MONGODB-X509 with a user name.
- The start reads and checks the files of `tlsCAFile` and `tlsCertificateKeyFile`. The driver refuses a file that changed after the start.
- The old keys of the connection are unknown keys now: topology, host, port, hosts, replica_set, user, password, auth_database, tls_mode and the block tls.
- M1 reads the user and the database of the login of the URI. With MONGODB-X509, M1 checks the database `$external` only. M4 reads the hosts and `replicaSet` of the URI. The checks of the read-only account do not change.
- The tests have a sixth server for each version: a replica set of one member. Its certificate has no subjectAltName. It accepts MONGODB-X509, and the user of the client certificate is in `$external`.

## Spec issues

1. The owner asked for `mongodb+srv`. A resolver needs the feature `dns-resolver` of the driver and the crates `hickory-*`, which `Cargo.lock` does not hold. A new crate needs the approval of the owner. Thus Hune refuses the scheme at start with a clear message (8b.4, 19.33).
2. The driver 3.10.0 sends the user name of MONGODB-X509 in the member `username` of `authenticate`, and MongoDB 8.0 refuses this member. MS21 shows the fault. Thus Hune refuses a user name with MONGODB-X509 at start. A patch of the local copy of the driver is the other choice.
3. The URI of the operator has `serverSelectionTimeoutMS`. The key `connect_timeout` stays and sets both timeouts, and the URI can hold them with the same value only (C28). The owner did not decide this point.
4. `replicaSet` now goes to the driver. Thus a member of another set gives `down`, a timeout of the server selection, and not the reason M4 (8b.15, MS12).
5. The driver parses the same text again for each new client. The typed `MongoUri` holds the facts of Hune only, because only `driver.rs` can name the crate.
6. C28, W16, T137, T138, MS21 and FX50 are new numbers. W16 and W17 were free. The sibling lot `src-ch-mtls` can take W16 too, so check the numbers at the merge.

## Tests

- Unit and integration tests with no server: `cargo test -p hune -p hune-source -p hclconf` gave 2185 passed and 4 failed. The four failures are timing tests of the Kafka client, with a limit of 300 ms or 500 ms in a debug build. The load average of the host was about 50, and this lot did not change the Kafka code. Three of them fail alone too on this host.
- After the last changes, these runs passed again: `hclconf` (100 tests, with the new file `hide_value.rs`) and the configuration tests of `hune` (487). So did `config_cli` (30), `import_grafana_mongo_cli` (15), the MongoDB tests of the library `hune-source` (144) and `mongo_tls` (6).
- Container tests on MongoDB 8.0 ran with one container at a time. MS21 (5 tests) passed on the new server. On the main server, 22 tests of `mongosource` and 4 of `mongosource_hello` passed. MS02, MS03, MS07, MS09 and MS12 passed on the replica set. The two new tests of MS10 passed on the SCRAM-SHA-1 server and on the PLAIN server. Also MS13 of the binary on the server with JavaScript on, and MS16, MS17 and MS20 on the replica set.
- Not run: MongoDB 7.0, MS18 and the browser tests. MS18 needs two servers at one time. The script `tests/ci/mongosource.sh` did not run as one job, because it starts six servers for each version. `demo.sh` did not run.
- `cargo clippy -D warnings` and `cargo fmt --check` pass on the three crates, with and without the driver. `cargo check -p hune --no-default-features` passes. The policy job, the STE lint and `check-docs` pass.
