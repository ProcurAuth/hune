# Handoff report: lot L1 `alert-doc`

Branch `alert-doc`, from `alert-spec` (941675c). Worktree `scratchpad/wt/alert-doc`. Nothing pushed.

## What the lot does, by paragraph

| Paragraph | Code |
|---|---|
| 22.1, 22.2 member tables | `crates/hune-core/src/alert/document.rs` (typed `Alert`, `Expression`, `Level`, `NotifyStep`, `DurationText`, the enums) and the walk in `alert/validate.rs` |
| 22.4 steps 2 to 9 | `alert::validate_alert` (steps 2 to 9), `alert::read_stored_alert` (class S only, after the chain), `alert::check_class_c` (steps 7 and 8, for the leader), `alert::folder_gone` (the leader row of the class C table), `alert::create_uid_fault` (the uid `validate` or `dry-run` after step 9) |
| 22.5 classes S and C | Class S reads the bytes only. Class C reads the trait `alert::AlertConfig` (`source(id) -> Option<SourceChecks>`, `has_channel`, `min_interval_ms`). `SourceChecks` gives the kind and the lists of the source (dialect, MongoDB, Kafka, Redis lists). No config crate in `hune-core`. |
| 22.6 error object | `ValidationError` of 4.37; a Math fault has `column` and no `line`. `Ctx::push_error` added in `document/read.rs`. |
| 22.7 canonical form, etag | `alert_out` in `alert/document.rs` on the writer of 4.38 (`document/canonical.rs`), `CanonicalAlert` with `bytes`, `etag`, `uid`, `title`, `alert`, `format_version` |
| 22.8 format chain | `ALERT_FORMAT_VERSION = 1`; `ALERT_CHAIN` reuses `document::migrate::{Chain, upgrade}` with no step. `Chain` gets `max_bytes` (the byte limit of its kind). `StoredAlert { alert, format }`. |
| 22.22, 23.23 limits | `limits.rs`: `MAX_ALERT_BYTES`, `MAX_ALERT_QUERIES`, `MAX_ALERT_EXPRESSIONS`, `MAX_MATH_BYTES`, `MAX_MATH_TOKENS`, `MAX_MATH_DEPTH`, `MAX_ALERT_LEVELS`, `MAX_NOTIFY_STEPS`, `MAX_STEP_CHANNELS`. `MAX_ALERTS` is L4 (`hune-store/src/types.rs`). |
| 23.2, 23.19 to 23.22 | M1 to M15, X1 to X7, C1 to C4, the notify rules, in `alert/validate.rs` |
| 23.3, 23.4 profile | `document::QueryProfile { Panel, Alert }`. The one query walker `walk::query_data` takes the profile; the alert profile reads the table of 23.3 into the same `QueryData` (no second query format). `SqlUse::Alert` is the profile of the checks of each kind: warning 1 becomes `not_permitted` (A2) in `sql/checks.rs`, `prom/check.rs`, `mongo/grammar.rs`, `kafka/grammar.rs`, `redis/grammar.rs`. The Kafka and Redis `Check` got the field `usage` (as MongoDB has). |
| 23.16 Math text | `alert/math.rs`: rule 1, lexer L1 to L7, parser P1 to P3, rule 5, the tree `Node` and `MathTree { root, refs }`, `dollar_names` for X7. No evaluator. |
| 23.25 codes | `ErrorCode` gets `NotUsed`, `NotThreshold`, `NotOrdered`, `MixedDirection`, `NotStricter` (4.37 table). |

## Tests

All in Docker (`hune-builder`, toolchain 1.99.1).

- `crates/hune-core/tests/alert_document.rs` (32 tests). It reads AL-V01 to AL-V56 from `tests/golden/alert/AL-V-validator.json`, with the configuration `tests/golden/alert/config.hcl`. The ids of the file equal the table of 23.27.
  - The worked example of 22.23: 1,738 bytes, canonical, SHA-256 with the crate `sha2`.
  - The writer: idempotent, any layout, the line of `enabled`, the numbers of 4.38 rule 9.
  - The steps of 22.4: steps 2 to 4, the limit of 1 MiB, step 9 `too_large`, `uid_mismatch` and `too_many_errors`.
  - The class C checks: their order, class C after class S, A3 and the leader checks.
  - The members: title, unit, durations, notify, counts, static types, Math, the levels of 23.19, Resample.
  - The reader chain, the tables of 22.22 and 23.23 against `limits.rs`, and the route words.
- `crates/hune-core/tests/alert_math.rs` (3 tests): AL-Q01 to AL-Q36 from `tests/golden/alert/AL-Q-math.json`, ids against 23.29.
- `crates/hune-core/tests/alert_query_profile.rs` (6 tests): A1, A2, A4 for each kind of source, the forms that stay text, panel against alert profile for each kind.
- `alert::math` unit tests (7).
- Full `cargo test -p hune-core`: 100 test binaries, 1,862 tests passed, 0 failed. `cargo clippy --workspace --tests -- -D warnings` clean. `cargo fmt -p hune-core --check` clean.

## Not run

- The test suites of the crates `hune`, `hune-store`, `hune-grafana`, `hune-source`: they compile with clippy `-D warnings`, and their code did not change. The dashboard behaviour of `hune-core` is unchanged (full suite green).
- No compose, browser or database job: the lot needs none.
- `sh tests/ci/all.sh --only policy` with the policy words: ok, 42 checks.

## Spec issues

1. Pointer of `missing_member`. The dashboard code puts it at the object, and its tests check this. The vectors AL-V04 and AL-V09 put it at the absent member. I followed the vectors for each object of an alert (`Obj::missing_at_member`), also the query object with the profile "alert". 22.6 does not say it: a sentence there would close the gap.
2. `after` of 22.2. Escalation step 1: each value other than `0m` gives `out_of_range` (rule 2, first sentence), also a text that is not a duration. Steps 2 to 4: `0m` is not a duration of 4.4, so it gives `bad_format` (rule 1 and rule 2, last sentence). This is the interpretation of the writer; the spec could say it.
3. When the array `queries` or `expressions` does not read (wrong type or count), the rules X1 to X7 do not run. Else each ref of that array gives a second error (`bad_reference`, `not_used`) for one fault. The spec only says "the parts that passed". The notify rules still run.
4. X6 when `condition` names an expression whose `kind` did not read: no `not_threshold` (23.21 rule 3: one fault, one error). Spec silent.
5. Codes that the spec does not give: a title with a space at an end, or a character of rule 9 of 7.37, gives `bad_format`.
6. 32.3 item 1 names `tests/golden/alert/config.hcl`. The file holds only the blocks of 23.27 (two sources, `alerting`, two channels); it is not a whole configuration. The policy check "No hclconf use outside the module config" refuses `hclconf` in `hune-core`. Thus the `hune-core` test reads the closed layout of this one file line by line: the block headers and `alerting.min_interval`. After L5, the lead can add a check in `crates/hune/src/config/` that the blocks `alerting` and `channel` of this file pass the key tables of L5.

## For the lead

- L2 (expressions) must build its evaluator on `alert::math::Node` and `MathTree`. The parser is in L1 because M13 and AL-V31 to AL-V36 need it. AL-Q is green. Do not write a second parser. The static types of 23.21 are computed in `validate.rs` (X3); L2 may expose them from there.
- L4 (store) wraps `CanonicalAlert` as the `CanonicalDocument` of the kind `alert` (22.14), reads stored bytes with `read_stored_alert`, and adds `MAX_ALERTS` to `types.rs`.
- L6b (leader): `check_class_c` and `folder_gone` for 26.11 rule 10. Today the run of a Kafka or Redis query gives `usage: SqlUse::Panel` to the grammar `Check`. The run can give `SqlUse::Alert` to refuse a placeholder of warning 1 at run time too.
- L8 (API): `validate_alert` gives `ValidatedAlert { alert, warnings }`; `Alert::sources()` and `Alert::channels()` serve the check of 22.4 rule 5; `create_uid_fault` serves 30.3.
- Shared files with the smallest change:
  - `lib.rs`: one line `pub mod alert;`. `error.rs`: five codes. `annotation.rs`: `check_chars` is `pub(crate)`.
  - `document/mod.rs`: `pub(crate)` on five modules, `parse_object_max`. `document/model.rs`: `QueryProfile`, `pub(crate) use text_enum`.
  - `document/walk.rs` (the profile), `document/read.rs`, `document/json.rs`, `document/migrate.rs` and its tests.
  - The check modules of the kinds, `kafka/expand.rs`, `redis/expand.rs`, `tests/kafka_golden.rs`. `Cargo.toml` and `Cargo.lock` do not change.
