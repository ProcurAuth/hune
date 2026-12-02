# Handoff report of the branch `alert-state` (plan row L6a)

Branch `alert-state`, from `alert-int` at 9c8425b (`alert-spec` with the lots L1, L3, L5, L9 and L2). Worktree
`scratchpad/wt/alert-state`. Nothing is pushed.

The lot adds Rust code to `hune-core`, one vector file and three test
files. It adds no crate, and it changes no file of `web/` or `docs/`. Against 9c8425b it changes 9 files. The one
shared file is `crates/hune-core/src/alert/mod.rs`: one line `pub mod state;` and one line of the module text.

## What the lot did, by paragraph

All the code is in `crates/hune-core/src/alert/state/`. It does no I/O. It reads no clock, no random source and no
database (D5). The caller gives the stored rows, the time `t` and a source of row ids (UUID version 7, 26.4 rule 2).
Each function gives the writes of one transaction as an ordered list of `Write`: one SQL statement for each item.

| Paragraph | Code |
|---|---|
| 26.3 | `mod.rs`: one plain struct for each state row (`SeriesRow`, `Incident`, `Member` with `Leave`, `Pair`, `OutboxRow`, `Transition`, `StoredValue`, `RunRecord`, `RunLogRow`), the closed enums of the text columns, and `Write`. |
| 26.12 step 1 | `AlertState` (the run record, the series rows, the open incidents with their members and their pairs) and `PairRows` (a pair and its rows; the machine reads the `opened` row and the `pending` rows). |
| 24.5 rule 7, 25.2 rule 9 | `apply_run`: a decided run that passes `MAX_SERIES_ROWS_FACTOR` x `alerting.max_series` becomes `error`, `too_many_series`, at the condition. |
| 24.7, 24.8 | `apply_run`: the four options for the series and for the member `run`; `keep_state` with no state counts as `error`. |
| 24.9, 24.10 | The stored values of a decided run, `distance`, `worst_series`, the run record (`failing_since`, `items`, the counts, the worst series) and the run log row. |
| 24.12 | `reason.rs`: `reason_text` and `line_text` (the table as a function of the code and of `RefPlace`), and `CheckFault` (the faults of a check, from the pointer of a class C error, with the reason texts). |
| 25.2, 25.3 | The table of 25.2 for each series in byte order, then for `run`. |
| 25.4 to 25.8 | Open with the pairs and the `opened` rows, join, join again, leave, the copy of the member columns (26.12 step 7), close (the reached pairs first, then the cancels, then the `recovered` rows), the levels, rise and fall, the `raised` rows (rule d). |
| 25.9, 25.10, 25.11 | `seq` and `next_seq`, the due times, the window. |
| 25.12 | `render.rs`: `repeat_rows`, the repeat timer. |
| 25.13, 26.13 | `render.rs`: `Silence` (`active_at`, `covers`), `render` (the five checks at render in their order, the word, the level, the listed members, the reason, the close cause), `finish_attempt` and `retry_attempt` (the attempts, `NOTIFY_BACKOFF`, `repeat_from`, the transitions). |
| 25.14 | `apply_removal` (disable or delete) and `apply_check_fault` (25.3 rule 7, 26.11 rules 11 and 12). An edit, an enable and a move write nothing. |
| 26.12 rule 5 | `apply_failed_write`. |
| 25.15 | The transitions in the order of rule 2: `firing` first, then `error`; open, join, leave, level, close, cancel, create. |
| 25.16 rules 1, 2 | `state_word`. |
| 28.3 rule 8 | `message_order` (the order of the series of a message; the text of 28.3 stays with L7). |

### The API for the next lots

- L6b: read the rows of 26.12 step 1 into `AlertState`, call `apply_run(state, &Run, &outcome, &Keys, ids)` with the
  `Outcome` of `expr::evaluate`, and send the writes in their order. `Run` holds the version, its etag, `t`,
  `duration_ms`, `next_run_at` and the instance. `apply_check_fault` takes a `Check` and gives no write for the same
  etag and code. `apply_failed_write` is the second transaction of 26.12 rule 5. `apply_removal` serves 25.14.
- L7: for a `pending` row with 0 attempts, call `render(row, &RenderInput, now, ids)`. `Render::Ended` holds the
  status and the detail, with its writes. `Render::Send(Message)` holds the facts of the text of 28.3. Then call
  `finish_attempt` with the `SendResult`, and `retry_attempt` for a retry. `repeat_rows` is the repeat timer. The
  row struct has no column `body`, `last_status`, `remote_code` or `targets`: they are the work of L7.
- L8: `state_word`, `reason_text`, `line_text`, `distance` and `CLASS_S_REASON`.

## Tests

All runs used the image `hune-builder` (toolchain of `rust-toolchain.toml`).

| Test | Result |
|---|---|
| `tests/alert_state.rs`: `the_vectors_al_m_of_25_17` (AL-M01 to AL-M45 from `tests/golden/alert/AL-M-state.json`), `each_vector_of_the_specification_has_a_case` (the ids of 25.17), `the_scenario_of_25_18`, and 16 tests of the rules that the vectors do not show | 19 pass |
| `tests/alert_state_random.rs`: `random_alert_r05_r06_the_state_machine_agrees_with_a_model`, 64 seeds of 5,000 events (324,244 events, 3,248 alerts, 6 s) | pass |
| Unit tests of `alert::state::reason` (the rows of 24.12, the longest reason text) | 2 pass |
| `cargo test -p hune-core --locked` (the full crate: 106 test binaries and the doc tests) | 1,948 pass, 0 fail, 1 ignored (as before) |
| `cargo clippy -p hune-core --locked --all-targets -- -D warnings`, `cargo fmt -p hune-core -- --check` | clean |
| `cargo doc -p hune-core --no-deps` with `-D warnings` | no warning in `alert::state` (older warnings in `mongo` and `prom` stay; CI does not run it) |

The fake store of the tests (`tests/alert_state_common/mod.rs`) applies each write with the keys, the foreign keys,
the `CHECK` rules and the unique `open_key` of 26.3. It checks the invariants of AL-R06 after each event. The fake
dispatcher renders each row at its due time, and it keeps rule h of 25.9.

The tests fail on a wrong machine. I checked 17 changed copies of the code by hand: each one fails a test. The
changes were these:

- a failed `opened` row, or a row in retry, that does not make its pair reached;
- no rule d, a `recovered` row with no window, a close that cancels a row in retry;
- no `repeat_from` after `suppressed`, a strict `level_fell`, the word `REPEAT` for a pair with no `sent` row;
- a series silence on `run`, no silence on an `error` incident;
- a move from `clearing` to `firing` that joins, no 24.8, a `null` `keep_firing_for` that waits;
- the bound off by one, the left members of an incident that closes, `fire_after` off by one, a close at the first
  leave.

The generator script of the vector file is `scratchpad/lots/l6a-tools/gen_al_m.py`. The file is data: the test reads
it as it is.

## What I did not run

- The test suites of the other crates. No other crate uses the new module yet.
- `tests/ci/all.sh --only policy` and the docs checks: the lot changes no doc.
- The check "Vector ids" of 32.18: `tools/check-alert-vectors.py` does not exist yet. The Rust test compares the ids
  of the file with the table of 25.17.

## Spec issues

1. AL-M16 and the sentence of group 3 "Each run not in a table gives `a=31`". With these runs, the level falls at
   12:13, and `mail 3` at 12:30:30 renders `[warning] FIRING`, not `[critical] FIRING`. The file holds only the runs
   of the table. Then AL-M16 gives `[critical]`. Decision needed: the sentence, or the cell.
2. AL-R06 says "A `recovered` row exists only for a pair with a `sent` row". 25.5 rule 7, 25.8 rule 7, AL-M30 and
   AL-M43 make a `recovered` row for each reached pair, also a pair whose `opened` row failed. That row then ends
   `suppressed` with `never_opened`. The test checks this rule: a `recovered` row ends `sent` only for a pair with
   a `sent` row, and no silence suppresses it.
3. `keep_state` and 25.7 rule 3. 24.7 says "Nothing changes". 25.7 rule 3 says the level of the `error` incident
   comes from the version of each run. After an edit of the levels, a `keep_state` run could raise the level and
   make `raised` rows. The code follows 24.7: a `keep_state` run leaves the `error` incident as it is.
4. A join and a leave in one run (25.2 rule 6, 25.5 rule 4). With the byte order of the keys alone, `host=a` that
   leaves before `host=b` that joins closes the incident and opens another one. The code applies the joins before
   the leaves, as the order of the transitions of 25.15 rule 2, so the incident stays open. A test holds it.
5. 25.2 rule 9 and 24.10 count "the series rows". The code counts the rows of the kind `firing` (the series of the
   condition, 21.6), not the row of `run`. The counts `in_breach`, `firing` and `clearing` of the run record also
   leave out `run`.
6. 24.12: "Each code and place has one row, and the last row holds `internal_error`". A code at a place that the
   table does not hold (a run never gives one) gives the text of the last row: `Ref <ref> failed: internal_error`.
7. The close cause of a `RECOVERED` message (`closed: alert disabled`, 25.14). No column of 26.3 holds it. The code
   reads it from the leave reason of the members (`disabled` or `deleted`).
8. 32.3: the members of an AL-M case. The file adds `record`, the run record (`null` for none). It adds `word`, the
   state word, and `values`, the stored values of the event. They hold the cells of AL-M18, AL-M19, AL-M22, AL-M23
   and AL-M28 to AL-M32.
   - An event has `at`, `event` and the expected members. The file adds 5 render events that check a cell of
     the table: AL-M28 12:00:30, AL-M31 12:01:40, AL-M32 12:05:50, AL-M43 12:00:30 and 12:09:10. It has no event
     for "The pod stops" of AL-M37 and no member for "created at 11:59:30" of AL-M23: they change no state.
9. 32.5: a case of AL-R05. The generator makes 1 to 200 events for one alert. 64 seeds of 5,000 such alerts take
   about 10 min in a debug build, and the nightly loop (1,000 seeds of 20,000) would not end. The test counts one
   event as one case: the alerts of a seed take events until the seed has its cases. The name starts with `random_`,
   so `tests/ci/nightly.sh` runs it.
10. The dispatcher of 26.13 is L7. This lot holds its pure parts (the checks at render, the attempts, the repeat
    timer), because AL-M covers them (32.3). L7 adds the text, the send and the columns of the send facts.

## For the lead

- Merge point: `crates/hune-core/src/alert/mod.rs` (two lines). `alert-int` moved after 9c8425b (`alert-store`,
  `spec-volume`); the lot touches no file of these branches.
- 25.16 lines 1 to 4 and the escalation line (rules 4 to 13) are not in this lot: they need the formats of 30a.
- `CHANGELOG.md` gets no line from this lot.
