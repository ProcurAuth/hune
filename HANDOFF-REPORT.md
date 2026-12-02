# Handoff report of the branch `alert-api` (plan row L8)

Branch `alert-api`, from `alert-leader` (b3df29a), with a merge of `alert-int` (d8e184e). Worktree
`scratchpad/wt/alert-api`. Nothing is pushed. The lot adds no crate. The report of L6b is in the history of this file.

## What the lot does, by paragraph

| Paragraph | Code |
|---|---|
| 30.3, 30.20 rule 1 | `server/route.rs`: the 23 routes of 30.3 and `GET /alerts`. With `alerting.enabled = false`, each method on each path below `api/alerts`, `api/alert-values`, `api/incidents`, `api/silences` and `api/channels` gives `404 alerting_disabled` before the token check and never `405` (`pipeline.rs`). |
| 30.19 | `server/error.rs`: `alerting_disabled`, `alerting_unavailable` (`Retry-After: 5`), `invalid_silence` and `channel_failed`. `ApiError::retry_after` gives the seconds of a test before `TEST_MIN_SPACING`. |
| 30.21, 26.2 | `server/alerts/limits.rs` owns the constants. `alerting/retention.rs` reads `MAX_SILENCES_PER_HOUR` from it. `TEST_MIN_SPACING` is here too. |
| 30a.2, 30.1 rule 1 | `build.rs` makes `PRELOAD_ALERTS` (the static closure of `js/alert/page.js`). `GET /alerts` gives the shell of the alerts page with `200`, also with the module off. |
| 30.18 | `server/alerts/session.rs`: the member `alerting` of the session. |
| 26.1a, 30.1 rule 6 | `AppState::state_pool`: the pool of `storage.postgres`, or the pool that the leader loop opens on `alerting.postgres`. `alerting::start` and `leader.rs` give it. Each read of the state notes its result for `since` of `state_unavailable`. |
| 27.2, 27.5, 11.19 | `access/inputs.rs`: the types `alert` and `channel`, the four actions, the changed texts, one resource for each channel. `alert.write` only with a PostgreSQL primary store. `config/stage2.rs` builds the same inputs. |
| 27.15 | `access/options.rs` and `handlers/stubs.rs`: the types `alert` and `channel`; the type `folder` asks the five actions in order. Each type asks only the actions that the document publishes. |
| 27.7 to 27.18 | `server/alerts/gate.rs`: one function for each question of 27.8, the refusal of a ceiling of `source.query` at a write (27.7), the unknown-item rule (27.13), the read-only refusal (27.18), the flags (27.15a) and the display filter (27.14). `visibility.rs` applies 27.14 to the items of an alert. |
| 27.9 | `server/alerts/prepass.rs`: the three places, no parse limit, a member that occurs two times. `check.rs` compares the valid alert with the questions after step 6 of 22.4 (`access.prepass_mismatch`). |
| 22.4, 22.18 | `hune-core` `alert/validate.rs`: `class_s_write`, `finish_write` and `with_enabled` split `validate_alert` with no change of behaviour. |
| 30.4 to 30.11 | `server/alerts/list.rs`, `status.rs`, `docs.rs`: the list with the status, the escalation and `alerting`; create, read, save, delete, history, version, restore, move, control and validate. The events `alert.changed`. |
| 30.12, 24.11 | `server/alerts/dry_run.rs` on `alerting::run::queries`, which now takes a `Sender`: the kind `alert_dry_run` (new in `hune-source`), the request id and the subject, the ceilings of each source, the deadline after the decision, the permits, the classes and the cap `MAX_DRY_RUN_BYTES`. |
| 30.14 | `server/alerts/charts.rs` and `hune-store` `postgres/alert_api.rs`: the buckets, the point of the highest level, the series of the highest level and the greatest distance, the spans, the run buckets, the merged chart. |
| 30.15, 27.11 | `server/alerts/incidents.rs`: the list with its cursor and the read of one incident with the results of the sends only for `channel.notify`. |
| 30.16 | `server/alerts/silences.rs`: the create in one transaction with the lock of its scope, the list, the cancel. |
| 30.17, 28.9 rule 8, 28.10 | `server/alerts/channels.rs`: the list with `last_send`, the sends, the delivery text, the test through the trait `TestSender`. The build has `NoTestSender`: lot L7 calls `AppState::set_test_sender`. |

## Tests

All runs used the image `hune-builder` and one container of PostgreSQL 18 (`hune-test-pg-l8-alert-api`).

| Test | Result |
|---|---|
| `server::tests::alert_api` (no database, 11 tests): AL-A18, AL-A19, AL-A20, AL-A27 in the mode `open`, AL-X08, AL-X09, AL-X12, AL-X13 and AL-X20, AL-X14, AL-X17 | pass |
| `server::tests::alert_api_pg` (4 tests on PostgreSQL 18): AL-A02 to AL-A11, AL-A16, AL-A01 with AL-A14, AL-A15 and AL-A17 on seeded state, AL-A12 and AL-X01 to AL-X07, AL-X12, AL-X19 | pass |
| Unit tests: the table of 30.21, the member of 30.18, AL-X16 (the action document, its 64 KiB bound), 27.19, each route of 30.3 in 27.8 (AL-A22), the pre-pass with AL-X04, the gap of 27.9, the delivery texts of 28.9, the spacing of the tests, the cursors | pass |
| `alerting_pg::` of L6b on PostgreSQL 18 | 18 pass; AL-P01 fails one run in two (see "For the lead") |
| `cargo clippy -p hune -p hune-store -p hune-core -p hune-source --all-targets -D warnings`, `cargo fmt --check` | clean |

A test found one fault of the code: the bound of the rows of a chart read had the type `int4`. The fix is in commit "Give the bound of the rows of a chart read the type bigint".

## What I did not run

- PostgreSQL 15. The compose project `tests/compose/api.yaml` and `tests/api/authzen-alert.hcl`: the cases run in the process.
- AL-A13 (the permits under load), AL-A21, AL-A23 to AL-A25, AL-X10, AL-X11, AL-X15, AL-X18 and the seeded property AL-R08.
- The browser case of the row "Alerts" of the selector (lot L12).

## Spec issues

1. 27.14 gives one page 200 questions at most. The member `folders` needs steps 1 and 3 for each folder of the catalog, up to `MAX_FOLDERS`. The code bounds the questions of step 5 only.
2. 30.15 gives `level` to each transition. Only `level_rise` and `level_fall` hold a level (their detail, 25.15). The other kinds give `null`, and `detail` holds the reason of a `leave`.
3. `next_step` of a closed incident is `null`. A step with no `opened` row has the due time of 25.10.
4. The cancel of a silence of a deleted alert: the node A(u) has no chain. The code applies 27.13.
5. AL-A03: the store keeps `save_id` for each uid (26.3). The same key with another uid makes a second alert, not `422 idempotency_key_reused`.
6. `/alerts` serves the shell with `200` also with the module off (30.1 rule 1, 6.9, AL-A20). The lead agreed.

## For the lead

- L7: implement `TestSender` and call `set_test_sender` at start. Keep one copy of the delivery text of 28.9 rule 8 and of `TEST_MIN_SPACING`.
- AL-P01 of L6b asserts 500 ms between the first two runs after a restart. The next grid point can come sooner (203 ms, 407 ms). This branch does not change the scheduler.
- The read of an alert has the members of 30.6. The fake APIs of the front give the members of the list too; the page reads only those of 30.6.
- Merge points: `route.rs`, `pipeline.rs`, `state.rs`, `error.rs`, `handlers/{mod,gate,session,stubs,pages}.rs`, `access/{inputs,options,rules,tree}.rs`, `alerting/{mod,run,leader,retention}.rs`, `hune-source` `types.rs` and the two `attrib.rs`, `hune-core` `annotation.rs` and `alert/validate.rs`, `CHANGELOG.md`.
