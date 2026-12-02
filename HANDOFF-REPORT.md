# Handoff report of lot L5b (`alert-config2`)

Branch `alert-config2`, from `alert-int` (42adf31). Worktree `scratchpad/wt/alert-config2`. Nothing is pushed. The lot redoes the configuration part of the owner decision of 2026-12-02 (33.4): a file with `storage.read_only = true` runs alerts. No runtime code.

## What the lot does, by paragraph

| Paragraph | Change |
|---|---|
| 29.3 | Three blocks: `alerting.postgres` (0 or 1, forbidden by the engine with `alerting.enabled = false`, C97), `alerting.postgres.tls` (follows `alerting.postgres.sslmode`) and `alerting.postgres.owner` (1 when the block exists). |
| 29.4 | The description of `alerting.enabled` names `storage.read_only = true` and 26.1a. |
| 29.4a, 29.6 | The 17 keys of `alerting.postgres`: the connection keys of `storage.postgres`, with the same kinds, ranges and forms. `user` and `owner.user` accept V, E and F. `password` and `owner.password` are secrets (E and F only). No key of a store. The values are reference values of the document only (`doc_ref`). |
| 29.7 | The values have the checks of the same keys of `storage.postgres`: the engine checks the host and the server name, and stage 2 reads the CA file. |
| 29.8 | C90 has one message and refuses only a volume as the primary store. C101 (two messages), C102 (the effective users, as C37), C103 (as C38). C37/C38 and C102/C103 share one function. |
| 29.9 | W30 has two messages, chosen by `storage.read_only`. W34 and W35, after W33. |
| 29.10 | `print-config` and the start log: the lines of the block after the keys of `alerting`, and the derived line `alerting.postgres.schema_version = 4  # derived` after the last key of the block. |
| 29.11 | The read-only example is the fixture `tests/fixtures/config/read-only.hcl` (a full file: the example blocks, the server, access and source blocks of the distributed file, `server.history = false`). Its fuzz seed copy is in `fuzz/corpus/hcl_config/`. |
| 29.12 | `health`, the store commands and `import-grafana` read no `_env` and no `_file` value of the block and not its CA file. C102 is skipped when a user is not read. |
| 26.1a rules 1 and 2 | `Config::state_database()`: the connection of `storage.postgres` when the file has the block, else `alerting.postgres`; `None` with the module off. |
| 33.1, 33.4, 33.29, 21.7 | The text tells the rule with no history: no "reverses the earlier decision", no "stays refused", no "added T190 to T199", no "D20 removed". The `Rejected:` lists stay. |
| 29.10, 29.11 | Mechanical fix: the reference document has five block rows and five tables, and `print-config` covers 29.4a. |
| 17.10 | `CHANGELOG.md`: the `Unreleased` entry of the configuration names `alerting.postgres`, C90 to C103, W30 to W35 and the read-only rule (one entry). |

The typed configuration has one struct for the connection keys of a Hune database: `PostgresConnection` (host to owner). `PostgresConfig` holds the store keys (`title`, `primary`, `poll_interval`, `history_keep`) and `connection`. `AlertingEnabled::postgres` is `Option<PostgresConnection>`. `startup::owner_options` now takes a `PostgresConnection`, so the leader loop can use it for the state database. The call sites in `server/startup.rs`, `cli/store_cmds.rs` and the tests changed only their field paths.

The engine needs no new rule: `hclconf` is unchanged.

`docs/configuration-reference.md` (from `hune print-reference --format markdown`), `docs/reference.html`, `docs/spec-09.html` and `docs/changelog.html` (from `scripts/build-site.py`) are generated.

## Tests

New tests:

- `crates/hune/src/config/tests/alerting_postgres.rs`: 12 tests. They cover the example, the key table against `storage.postgres`, the types and ranges, and the checks of 29.7. They also cover C101, the block `tls`, the forms, C102 with two forms and C103. The last ones cover W30, W34, W35, `print-config`, the start log and the read modes of AL-K15.
- `config_cli.rs`: `al_k14_the_read_only_example_passes_check_config_and_print_config_shows_the_block`.
- `config_modes_cli.rs`: `al_k15_no_subcommand_other_than_serve_connects_to_the_state_database`. A fake listener is on the port of the block. A probe connection first proves that the check sees a connection.

Changed tests, with no weaker check:

- `al_k03_c90_...` has a new name and the new message. `storage.read_only = true` is now valid, with the state database of `storage.postgres` or of `alerting.postgres`.
- The key lists of `keys.rs` and of `al_k06`. The K01 base text of a key of `alerting.postgres`. AL-K13 with the new fixture and its seed.
- The field paths of `PostgresConfig` in `pg_serve.rs`, `owner.rs`, `modes.rs` and `tests.rs`.

All runs are in the builder image (`hune-builder`).

| Command | Result |
|---|---|
| `cargo test -p hune -p hclconf --locked` | 1317 pass, 0 fail, 64 ignored (the database and broker tests, as before). `hclconf`: 97 pass. `hune` unit tests: 1134 pass. |
| `cargo clippy -p hune -p hclconf --all-targets --locked -- -D warnings` | clean |
| `cargo fmt -p hune -p hclconf --check` | clean |
| `sh tests/ci/all.sh --only policy` (with the policy words) | 42 checks pass, "Configuration reference" too |
| `python3 -I scripts/check-docs.py` | 0 problems |
| `python3 -I tools/ste_lint.py` on `docs/09-alerting.md`, `CHANGELOG.md`, `docs/configuration-reference.md` and this report | 0 errors |

Not run: the jobs that need containers or a release build (`store`, `api`, `browser`, `image` and the others), and the fuzz target `hcl_config`. The lot starts no database container.

## Spec issues

1. C90 and C101 both stop a file with a volume as the primary store, `alerting.enabled = true` and no `alerting.postgres`. 29.8 gives no order between them. The code gives the two errors.
2. C20 refuses a `postgres "<id>"` source with the role of `storage.postgres` on the same server. No rule refuses a source with the role of `alerting.postgres`, but 26.1a (the reasons) says that a source role must not read the state tables. The code adds no rule: a new contradiction needs a number and a message from the owner.
3. 29.4a writes "the block exists" in the column "Necessary when". The generated reference writes "the block `alerting.postgres` exists", as for `geomap`.
4. 29.10 and 29.11 named two blocks and two tables of the reference document. The text now names the five blocks of 29.3 (mechanical fix).
5. `startup::pg_options` takes a `PostgresConfig` (with `poll_interval` and `history_keep`) and its error names `storage.postgres.tls`. The state database needs its own options builder (L4 delta / L6b).

## Merge notes

- Merge points: `crates/hune/src/config/{keys,mod,rules,stage2,typed}.rs`, `server/startup.rs` (`owner_options` signature), `cli/store_cmds.rs`, `server/tests/pg_serve.rs`.
- L6b and L8 can read `Config::state_database()` and `AlertingEnabled::postgres`.
