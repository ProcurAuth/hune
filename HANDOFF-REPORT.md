# Handoff report of the branch `alert-leader` (plan row L6b and the delta of the read-only deployment)

Branch `alert-leader`, from `alert-int` at 235437f (the lots L1 to L5b, L6a and L9). Worktree
`scratchpad/wt/alert-leader`. Nothing is pushed. The lot adds no crate.

## What the lot does, by paragraph

| Paragraph | Code |
|---|---|
| 26.1a | `alerting::state_db` names the state database: `storage.postgres`, else `alerting.postgres`. With `alerting.postgres`, the leader loop runs the schema work of 5.28, then opens the pool with the checks of 5.29 (`open_state_pool`). It loads no catalog. `StateBlock` gives the texts and the keys of the block `alerting.postgres` to the errors of these checks. `startup::state_pg_options` builds the options of the block. |
| 26.1a rule 12, 5.30 | `LockSession::check_window` reads P32 on the lock session at each lock try and at each check. A schema outside the window writes `store.schema.refused` and stops the process with 1. |
| 26.2 | `alerting::Timing` (the `LEADER_*`, `SCHEDULER_TICK`, `DISPATCH_TICK` and `RETENTION_PERIOD` periods), `MAX_IN_FLIGHT`, `WRITE_RETRY`, the batches, the `Clock` with `wall()`. `LEADER_LOCK_KEY` is in `alert_state.rs`. |
| 26.10 | `alerting/leader.rs`: the lock session (`application_name` `hune-alerting`, the settings of rule 2), the try each `LEADER_RETRY`, the check of `pg_locks` after `true` (`alerting.leader.refused`), the check each `LEADER_CHECK` with a deadline, the fence statement at the start of each transaction (`LockSession::begin`), the queue (a fair lock on the session), the watchdog thread and the end of the leadership. |
| 26.11 | `alerting/scheduler.rs`: the schedule from the run rows, the grid (the first 8 bytes of the SHA-256 of the uid), `next_run_at` after the end of a run, the slots, no catch-up, the class C checks one time for each uid and etag, the folder at each tick, the record `not_run` one time for each etag and code. |
| 25.14, 26.11 rules 2 and 15 | The reconcile: the versions after the last applied version, in version order, for the primary store; a comparison of the contents for a volume file (`disable`, `enable`, `move`, `save`, `delete`). A new leader applies `delete` to the state of a uid that the catalog does not hold. An invalid file keeps its last valid content. |
| 24.1 to 24.5 | `alerting/run.rs`: `t` from `wall()`, the range of 23.5, the interval of 23.6, the expansion of 7.2 through the engine of the sources, `MAX_IN_FLIGHT`, the first fault in ref order, the run deadline, the map of the Hune codes to the run codes of 24.12, and `expr::evaluate` off the async workers. |
| 24.3 rule 5, 24.4 | `QueryKind::Alert` and `LogKind::Alert` in `hune-source`: the comment and `application_name` have the kind `alert`. A run takes no permit of a subject (`QueryCtx::admission_subject`). `run_query_from` sends a query with no request: `query.run` has `request_id` and `subject` = `null`, and a dropped query writes `cancelled` and 499. |
| 26.12 | `alerting/write.rs`: one transaction for each run (`apply_run` of L6a), the repeat of `WRITE_RETRY`, the end of the leadership, and the second transaction of rule 5 (`apply_failed_write`). The same function writes a failed check (`apply_check_fault`) and a removal (`apply_removal`). |
| 26.3 to 26.8 | `hune-store/src/postgres/alert_state.rs`: the reads of 26.12 step 1 into `AlertState`, one statement for each `Write`, the run rows, the counts of the gauges. An update that finds no row is an error of the transaction. |
| 26.9 | `alerting/retention.rs`: the six rules, the caps N with exact fractions, the batches of one transaction each, `alerting.retention`, the lag gauges. |
| 26.13 | The trait `Dispatch` and its tick each `DISPATCH_TICK` through the queue. `NoDispatch` is the dispatcher of this branch: no row goes out. Lot L7 writes the real one. |
| 26.15, 26.16, 26.18 | The pause and `alerting.resumed`, the member `alerting` of `/readyz`, the stop: no run from the signal, `pg_advisory_unlock` and `alerting.leader.lost` with `stop` at step 6. `Running::stop` waits 2 s at most for the loop. |
| 26.19, 26.20 | The events of the leader, of the runs and of the incidents. The metrics `hune_alert_*` (`AlertMetrics`), shown only with the module on. The events `store.schema.*` have the field `block`. |

## Tests

All runs used the image `hune-builder` and one container of PostgreSQL (`hune-test-pg-l6b-alert-leader`): 18.4, then 15.

| Test | Result |
|---|---|
| `pg_alert_state` (new, job `store`): AL-T11, AL-T12, AL-T14, AL-T18, AL-T19, the round trip of each write, the window on the lock session, the settings of the lock session | 8 pass on 15 and on 18 |
| `alerting_pg::` (new, job `pgwire`): AL-P01 with AL-P05, AL-P02 with AL-P03, AL-P06 with AL-P21, AL-P07, AL-P10, AL-P12, AL-P13 (2 cases), AL-P14, AL-P15 with AL-P16, AL-P17, AL-P18, AL-P19, AL-P22 (2 cases), AL-P23, AL-P24, the dispatcher double | 18 pass on 15 and on 18 |
| The suites of 0.6.x on PostgreSQL 18: `pg_suite`, `pg_transfer`, `pg_sp`, `pg_unit`, `pg_schema`, `pg_priv`, `pg_alerts`, `pg_serve::`, `pg_cli` | pass. `standby_is_refused` needs the standby container: not run. On 15: `pg_schema`, `pg_sp`, `pg_alerts` and `pg_serve::` pass |
| Unit tests: the grid, the caps of 26.9 (4,000 and 1,200,000 batches), the map of the run codes, the texts of the block, the errors of 26.12, the metrics of 26.20, the field `block`, the admission with no subject, the comment of a run | pass |
| `cargo test -p hune --locked` | 1,141 unit tests and each integration file pass, 0 fail |
| `cargo clippy -p hune -p hune-store -p hune-source --all-targets -D warnings`, with `--features conformance`, `cargo fmt --check` | clean |
| `tests/ci/all.sh --only policy` with the policy words, `scripts/check-docs.py`, `tools/ste_lint.py` | ok |

## What I did not run

- The compose project `tests/compose/alerting.yaml` and the feature `test-hooks` of 32.1 rules 3 and 4 do not exist. The AL-P cases run in the process, with the hooks of `cfg(test)`. Not covered: AL-P04 (the dispatcher), AL-P08 and AL-P09 (PgBouncer and a cut without a reset), AL-P11 (100 alerts), AL-P20 (a step of `wall()`).
- AL-T13 (a crash at each point of 26.14) and AL-T15 (the dispatcher) need lot L7. The failover tests cover the crash before and after the commit of a run.
- The jobs `browser`, `api`, `failover` and `load`.
- `pg_serve::` on 15 fails when a database or a role of an earlier run stays. The names hold the process id, which is 17 in each container. A clean of the container repairs it. This is older than the lot.

## Spec issues

1. 26.15 names `connect_failed` and `session_lost` but not when each one applies. The code: `connect_failed` when the connect fails before the first session, `session_lost` after a session ended.
2. 26.12 names the errors `40001`, `40P01`, `57014` and the class `23` only. The code treats the class `22` and a row that the transaction does not find as the class `23`. Another error that leaves the session usable repeats one time, then ends the leadership with `write_failed`.
3. 26.19 does not define the field `detail` of `alert.run.failed`. The code gives the reason text of 24.12, or `sqlstate <code>` for the second transaction of 26.12 rule 5.
4. 26.10 rule 12: the watchdog thread ends the connection task through the runtime. A runtime that is stuck on all its workers does not run this end: the client library gives no socket to close.
5. 14.13 step 5 sets the stage `Cancelling` only with a request in flight. The runs then stop at step 6.
6. 26.20 does not say when the leader reads the counts of `hune_alert_incidents_open`, `hune_alert_members_open` and the outbox gauges. The code reads them after each check of the session.
7. 26.11 rule 3 orders the due alerts by `next_run_at`. An alert that is due at once (no run row, or a new etag) comes first.
8. A failure of the reads at the start of a leadership writes `alerting.leader.lost` with no `alerting.leader.acquired` before it.
9. `MAX_SILENCES_PER_HOUR` of 30.21 has a copy in `retention.rs`. Lot L8 owns the constants of 30.21.
10. The texts of the schema work name `storage.postgres`. For the block `alerting.postgres`, `StateBlock` changes the name of the block in the text and in the key. A change of the schema module could give the block to each text.

The items 1 to 4 and 9 of the report of L6a keep the behaviour of L6a.

## For the lead

- Merge points: `server/handlers/query.rs` (`Origin`, `run_query_from`), `server/{startup,state,lifecycle,ops,limits,mod}.rs`, `handlers/mod.rs` (`pub(crate) mod query`), `log.rs` (the field `block`), `metrics.rs`, `postgres/mod.rs` (two helpers of `check_schema`), the attribution files of `hune-source`, `tests/ci/store-pg.sh`, `tests/ci/pgwire.sh`, `CHANGELOG.md`.
- Lot L7 replaces `NoDispatch` in `alerting::start` and writes `Write::StartAttempt` with the body of the message. `alert_state.rs` refuses this write now.
- Lot L8 reads the state through the pool of `open_state_pool`. The leader loop keeps it in a local value now.
