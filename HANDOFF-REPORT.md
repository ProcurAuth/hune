# Handoff report: lot L4 `alert-store`

Branch `alert-store`, from `alert-int` at 80429a9 (alert-spec with L1, L3 and L5). Worktree `scratchpad/wt/alert-store`. Nothing is pushed.

## Step 0: the merge of L1, L3 and L5

The merged tree passed every check, so there is no commit "Fix the merge of lots L1, L3, L5".

| Check | Result |
|---|---|
| `cargo fmt --all --check` | clean |
| `cargo clippy --workspace --all-targets --locked -D warnings` | clean |
| `cargo test --workspace --locked` | 191 test binaries, 4,674 passed, 0 failed, 270 ignored |
| `tests/ci/all.sh --only policy` with the policy words | 42 checks, all ok |
| `node --test tests/frontend/*.test.mjs` | 3,064 passed, 1 skipped, 0 failed |

## What the lot does, by paragraph

| Paragraph | Code |
|---|---|
| 22.14, 5.2, 5.3 | The `Store` trait carries the kind. `DocKind`, `DocKey`, the trait `DocName` (a `Uid` names a dashboard, a `DocKey` names either kind) and the trait `StoreDocument` (`CanonicalDocument`, `CanonicalAlert`). `CatalogEntry<D>`, `AlertEntry`, `EntryProbe<D>`, `ValidVersion<D>`. `Snapshot`, `Delta` and `Marks` hold both kinds. `DashboardRecord` is now `DocumentRecord` with a kind. The store has no parser: it calls `read_stored_alert` of L1 (class S only). |
| 22.15, 5.2 | `VersionKind::Enable` and `Disable`. A history metadata file of an alert refuses `import`, `external` and `migrate` and a null folder; a dashboard refuses `enable` and `disable`. |
| 22.22, 5.7 | `MAX_ALERTS = 1000` in `types.rs`. A create above it gives `Full`. |
| 22.10, 22.11, 5.9, 5.10 | The volume reads `<folder>/<uid>.alert.json` when `VolumeOptions::alerts` is on (`serve`: `alerting.enabled`; the tools: on; `import-grafana`: off). Root alert file: `not_permitted`. Two places: `not_unique`. Above 1 MiB: `too_large`. An invalid folder: `not_permitted`. The scan ignores `.history-alert`, and `.history-alert` must be a directory. Each trait write on an alert gives `ReadOnly`. `history` is empty, `version` gives `VersionNotFound`. A changed alert file gives `ExternalChange { kind: Alert }`, which `serve` logs as `alert.changed`. With the module off, an alert file is a foreign entry. |
| 22.13, 5.26, 5.27 | PostgreSQL: the statements A5 to A26 and three helpers on `hune_alerts` and `hune_alert_versions`, through one table `Statements` for each kind. A13 counts against `MAX_ALERTS`. An alert never gets a version `external` (22.15 item 3). The root is never a folder of an alert. |
| 26.6, 22.16 | `delete_folder` is one transaction: P24, then `A_IN_FOLDER`; a row rolls back with `FolderNotEmpty`. |
| 26.3, 26.4, 26.5 | `schema/step-0004.sql` is the text of 26.3, byte for byte. `base.sql` has the version 4 header and the statements of step 4 after step 3. `SCHEMA_VERSION = 4`, `MIN_READER = 3`. |
| 26.7, 5.25 | The plan gives the twelve tables with the rights of 26.7. |
| 26.8, 5.24 item 14 | Twelve new fingerprint constants. SP-74 checks them on PostgreSQL 15 and 18. |
| 5.24, 26.17 rule 6 | `tests/fixtures/dml/schema-4.sql` (50 statements). `schema-3.sql` stays as the old binary sent it. P27 and P30 name the twelve tables. |
| 22.20, 5.37 to 5.40 | export, import and copy-store carry the alerts and their versions (`.history-alert/<uid>/<n>.alert.json` and `<n>.meta.json`). The import runs the class S checks on each current alert and each version. An alert with no version imports as version 1, `create`, `-`, `import` (item 6), and the verification of the copy accepts this. P27 counts the twelve tables, so state rows make a target "not empty". `hune restore --alert <uid>`: exactly one of `--uid` and `--alert`; a volume gives `ReadOnly`. The tools print `alerts: N` and `alert_versions: N`. |
| 5.8, 5.42 to 5.44 | The catalog holds the alerts apart (`alerts()`, `alert(uid)`, `refresh_alert`). `Stores` keeps the owner of each uid for each kind, checks the alert files of the volumes at start, keeps the last valid state of an alert file, and refuses an alert uid in two stores. A read-only store needs a dashboard or an alert. `store.loaded` gets the count `alerts`. |

Changes outside the files of the lot, each the smallest possible:

- `server/startup.rs`: the option `alerts` and the event name `alert.changed`. `log.rs`: the field `alerts` of `store.loaded`.
- `cli/import_grafana.rs` (`alerts: false`) and `cli/mod.rs` (the usage line).
- `tests/ci/store-pg.sh` (the test file `pg_alerts`), `tests/ci/restore-drill.sh` and its tool, `CHANGELOG.md`.
- The expected values of the tests that were there before: schema 4, 16 tables, the message of 5.43 item 3.

## Schema step 4 on a real PostgreSQL

The DDL of 26.3 ran with no change on PostgreSQL 15 (`15-trixie`) and 18.4 (`18.4-trixie`), the images of `tests/images.lock`:

- `base.sql` in an empty database, and step 4 on a database of schema 3: 16 tables, 12 indexes beside the keys, no sequence.
- AL-T04: each of the 149 CHECKs of step 4 refuses a row that breaks it with `23514`, and PostgreSQL names the CHECK. `outbox_word_check` cannot fail alone: a word outside its list also fails `outbox_check7`, which PostgreSQL names first (the test checks this). A null `folder_id` gives `23502`. A child with no parent gives `23503`. A second open incident gives `23505`. A delete of an incident with children is refused (`ON DELETE RESTRICT`).
- The fingerprints of the twelve tables are the same on 15 and 18.
- SP-39 runs the real step 4 with a delay. A binary of schema 3 saves dashboards during the step and after it. It leaves the window when `min_reader` moves to 4.

## Tests

All runs used Docker. Cargo ran in the builder image. One container of PostgreSQL ran at a time (`hune-test-pg-l4-alert-store`, 18 and then 15). It is removed now.

| Test | PostgreSQL 15 | PostgreSQL 18 |
|---|---|---|
| `pg_suite` (SC on PostgreSQL, AL-T07, AL-T08 with 1,000 rounds, AL-T10) | 69 passed | 69 passed |
| `pg_transfer` (SC-44, SC-47, SF-06, AL-T16, AL-T17) | 15 passed | 15 passed |
| `pg_sp` (SP-01 to SP-19 for schema 4) | 24 passed | 24 passed |
| `pg_schema` (SP-20 to SP-58) | 40 passed, 1 not run | 40 passed, 1 not run |
| `pg_priv` (SP-59 to SP-86, SP-74 with the schemas 1 to 4) | 28 passed | 28 passed |
| `pg_alerts` (AL-T03, AL-T04, AL-T06) | 3 passed | 3 passed |
| `pg_unit` | 6 passed | 6 passed |
| `hune` `pg_serve::` and `tests/pg_cli.rs` (the job `pgwire`) | 23 and 15 passed | 23 and 15 passed |
| Restore drill with alerts (`tests/ci/restore-drill.sh`, AL-T17) | passed | passed |

Without PostgreSQL:

- `cargo test -p hune-store --features conformance`: the volume suite, AL-T09, AL-T17 from volume to volume, `al_t03_the_rights_of_the_tables_of_step_4`, the DML fixture of schema 4 and the kinds of the metadata files.
- `cargo test -p hune`: `the_tools_carry_the_alerts`, the parse of `--alert`, and `store.loaded` with `alerts`.
- The final run of fmt, clippy and the tests of the workspace is in the section "Final checks".

Not run:

- `standby_is_refused` (SP-29) needs the standby container of `tests/ci/store-pg.sh`. The brief permits one database container.
- AL-T11 to AL-T15 and AL-T18 belong to the leader (L6b). They test the retention, the fence, the crashes, the write of a run, the dispatcher and the plans of the hot reads.
- The jobs `browser`, `api`, `image`, `load` and the compose groups.

A test that failed before this lot: `sv_07_symbolic_links` of the volume suite. Its file `outside.json` at the root became a dashboard without a folder in 0.6.x. CI does not run the volume conformance suite (`tests/compose/store.yaml` is absent). The test now names the target `.outside.json`, so its check of the link stays.

## Final checks

On the head of the branch, in the builder image:

| Check | Result |
|---|---|
| `cargo fmt --all --check` | clean |
| `cargo clippy --workspace --all-targets --locked -D warnings`, and `-p hune-store --features conformance` | clean |
| `cargo test --workspace --locked` | 192 test binaries, 4,679 passed, 0 failed, 270 ignored |
| `cargo test -p hune-store --features conformance --locked` | 181 passed, 0 failed, 180 ignored (PostgreSQL) |
| `tests/ci/all.sh --only policy` with the policy words | see the reply of the lot |

## Spec issues

1. SP-25 (5.36) says "N of 5 with K' of 4". For a binary of schema 4 this is inside the window. The test uses N = 6 and K' = 5.
2. AL-T04 asks for one row for each CHECK. `hune_alert_outbox_word_check` cannot fail alone (item above). The spec can drop it or keep it as a second guard.
3. 22.20 item 6 and the byte equality of the drill. An alert of a volume with no version comes back from PostgreSQL with a version 1. Thus an export of a volume with such an alert, an import and an export are not byte-equal. The drill seeds its alerts with their versions. The verification of `copy-store` and `import` accepts the version 1 that the import made.
4. 5.40 item 2 gives the text for a dashboard only. For an alert the code says "the alert exists; restore a version in the page".
5. 22.20 item 9 does not give the form of the counts. The code prints `alerts: N` and `alert_versions: N` after the three lines of 5.37.
6. 22.14 leaves the Rust form of the kind to the code. The choice is above: `Uid` names a dashboard, `DocKey` names either kind.

## For the lead

- API for L6b and L8: `store.get(&DocKey::alert(uid))`, `store.create(&folder, &canonical_alert, VersionKind::Create, &meta)`, `store.save(.., VersionKind::Enable | Disable | Save, ..)`, `catalog.alerts()`, `catalog.alert(uid)`, `catalog.refresh_alert(store, uid)`, `ValidVersion::<CanonicalAlert>::check_as(uid, &version)`, `Stores::store_of_uid(&DocKey)`. `StoreError::ReadOnly` for each write on an alert of a volume.
- This lot does not change the row "Alerting (Part 9)" of `docs/implementation-status.md`.
- `alert-int` moved after 80429a9 (L9, L2). This branch does not change their files.
