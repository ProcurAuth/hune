# Handoff report of the branch `alert-expr` (plan row L2)

Branch `alert-expr`, from `alert-int` (80429a9: `alert-spec` with the lots L1, L3 and L5). Worktree
`scratchpad/wt/alert-expr`. Nothing is pushed. The lot adds Rust code to `hune-core`, one vector file, one fuzz target
and two lines of documentation. It adds no crate and changes no file of `web/`.

## What the lot did, by paragraph

All the code is in `crates/hune-core/src/alert/expr/`. It does no I/O and reads no clock (D5).

| Paragraph | Code |
|---|---|
| 23.5 | `range::query_range(t, time_from, time_shift)`: the steps 1 to 5, with the date math of 9.9 in UTC (calendar months, the last day of a month, the week from Monday). It gives a `TimeRange` of 7.3, or `invalid_time_range`. The table of 23.5 and the example of 24.2 are unit tests. |
| 23.6 | No new code: `sql::compute_interval` (7.4) and the interval of 7.51 take `D` and `L` of 23.6. L6b calls them. |
| 23.8 | `RefValue` (`Series` or `Numbers`, on the `SeriesItem` and `NumbersItem` of L3) with `items()` and `cells()` (B3). |
| 23.14 | `reduce::reduce_values`, `reduce_ref`: R1 to R6. The sum starts from the first sample, in time order. |
| 23.15 to 23.17 | `math_eval::evaluate(&Node, lookup)` on the tree of `alert::math` (no second parser): M1 to M5, J1 to J9, the nine functions. A `$REF` borrows the ref of the run with no copy. The join uses a map of the label values, so it is linear. |
| 23.18 | `resample::resample_ref`, `window_count`: S1 to S6, with an exact `floor(floor(t) / w)` in `i128`. |
| 23.19, 23.20 | `threshold::breaches`, `verdict`, `condition`: the breach of each level, the level of an item, the checks of 23.20 rule 4. |
| 23.21 | `types`: `RefType`, `query_type`, `input_type`, `output_type`, `math_type`. The rule X3 of `validate.rs` now reads this table (its own `RefType` is gone). |
| 23.23 | `run::Evaluation`: B1, then B4, before the run keeps each ref (the `Budget::check` of L3 is now `pub(crate)`). |
| 23.26, 24.12 | `RunCode`: the closed list of both tables, in table order. A test compares it with the two tables of the specification. `RunFault { code, at }`. |
| 24.5 | `run::evaluate(alert, answers, budgets, deadline_passed)`: the rules 2 to 6, 8 and 9. The rule 7 (the state bound) reads the state, so L6b applies it after. |
| 24.6 | `threshold::series_key`, `is_bad_key`, `MAX_SERIES_KEY_BYTES` (26.2): the rules 1 to 7, in the order of rule 6. |

### The API for the next lots

- L6b (run) and L8 (dry run): `evaluate(&Alert, &[Result<&Frame, RunCode>], Budgets, &mut dyn FnMut() -> bool)`
  gives `(Evaluation, Outcome)`. One answer for each query in ref order: the frame, or the run code of the query fault.
  The answers after the first fault can be absent (24.5 rule 1). The function asks the deadline before each frame and
  before each expression. `Outcome` is `Error(RunFault)`, `NoData(ref)` or `Decided(Vec<ConditionItem>)`.
- `Evaluation::refs()` gives each ref of the run in ref order for the dry run (24.11). The Threshold ref holds 1 or 0.
  `ConditionItem` has `key`, `value`, `breach` and `level`.
- The step API (`add_query`, `add_ref`, `add_expression`, `no_data`, `condition`) is public: the vectors use it.
- `range::query_range` for step 3 of 24.1.
- `alert::DurationText::parse` is new and public: a test builds the `window` of a Resample with it.

## Tests

All runs used the image `hune-builder` (toolchain of `rust-toolchain.toml`).

| Test | Result |
|---|---|
| `cargo test -p hune-core --locked` (the full crate: 104 test binaries and doc tests) | 1,926 pass, 0 fail, 1 ignored (as before) |
| `cargo clippy -p hune-core --locked --all-targets -- -D warnings`, `cargo fmt -p hune-core -- --check` | clean |
| `tests/alert_expressions.rs`: `the_vectors_al_g_of_23_28` (AL-G01 to AL-G48 from `tests/golden/alert/AL-G-expressions.json`), `each_vector_of_the_specification_has_a_case` (the ids of 23.28), the class of a run on the worked example of 22.23 (decided, the first fault in ref order, no data, the deadline), the budgets, the run codes | 10 pass |
| `tests/alert_random.rs`: AL-R01 to AL-R04, 64 seeds of 5,000 cases (24 s), and the 15 trees of AL-Q against the model on 320 value sets each | 5 pass |
| Unit tests of `alert::expr` (types, Reduce, Resample, Math, Threshold, series key, range) | 28 pass |
| `cargo check` and `cargo build` of `fuzz/` with `--bin alert_math` (stable toolchain); the seeds and 20,000 runs of the binary, with no coverage | pass |
| `tools/ste_lint.py` on `docs/07` and `fuzz/README.md`, `scripts/check-docs.py` | 0 problems |

The tests fail on a wrong copy: a `round` of `floor(x + 0.5)` fails AL-R03, the AL-Q trees and AL-G26. A wrong level,
a wrong point, a wrong label or a wrong last bit fails AL-G (checked by hand on four changed vectors).

The vector file comes from the table of 23.28 by a script of the lot (`scratchpad/lots/l2-tools/gen_al_g.py`). The
file is data: the test reads it as it is.

## What I did not run

- The test suites of the other crates. `hune` and the other crates do not use the changed items: `validate.rs` keeps
  its behaviour (AL-V passes), and `Budget::check` only changed its visibility.
- `tests/ci/all.sh --only policy` (the lead asked for hune-core, clippy and fmt only).
- A real fuzz run with `cargo +nightly fuzz` (no nightly toolchain in `tests/images.lock`).

## The open point of the lead: the cells after a `time_series` ref

The specification says it, so the run adds the cells that the ref holds:

- B3: "`alerting.max_cells` bounds the cells that one run holds. A ref holds 1 cell for each item, and 1 more cell for
  each point of a series."
- B4: the check adds the cells of this ref "to the cells of the refs that the run made before it".
- B5: "the cells of the check of B4 are `L × T + L`" for the ref itself. "After the build, the ref holds at most this
  count of cells". 29.4 says "the most cells that one run holds at one time, over all its refs".

So the check of a `time_series` query uses `L × T + L` (L3 does it), and the run then adds the cells of the built ref
to its sum. The one place is `Evaluation::keep`. The test `the_cells_of_the_run_are_the_cells_that_its_refs_hold`
shows the difference: a ref that holds 5 cells after a check of 8. AL-G43 and AL-G48 do not tell the two readings
apart (their frame has no `null` cell). To count `L × T + L` in the sum, `add_query` adds the checked count in place of
`value.cells()`, and that test changes.

## Spec issues

1. J3 and J4 (23.15). An operand with items of different label names and an operand with no item: J3 gives no item,
   J4 gives `label_join_ambiguous`. The code follows the order of the list: J3 first (no item, no fault). A test
   (`j3_comes_before_j4`) holds it. Decision needed.
2. The memory of a Math (23.23). A step of a Math is not a ref, so B3 and B4 do not count it. A step is at most as
   large as its larger operand, but a text can keep about 40 steps at one time (for example `($A+1) ** ($A+1) ** ...`).
   The run keeps the value of the Math only after its check. The bound is real but higher than `alerting.max_cells`.
   33.9 (the memory of a run) can take this item.
3. 23.5 and 7.3. A shift of `M` or `y` can put `from_ms` after `to_ms` (t = 2027-03-31T08:00Z, `now-20h`, shift `1M`:
   both ends fall on 2027-02-28). Step 4 handles only equal ends. The code gives `invalid_time_range`, as 7.3 refuses
   such a range. A sentence in step 5 would close the gap.
4. No data (24.5). A `time_series` frame whose rows all have a `null` time has values, so it is data by the text. Its
   ref has no item, so the run goes on, and the condition with no item gives `no_data` at the condition. The code
   follows the text. A test holds it.
5. 24.6 rule 4. The rule names characters only. The code refuses the listed characters (with U+0009, U+000A,
   U+007F to U+009F) and keeps the form of an HTML tag of 7.37 rule 9 (`path=</api>` is a valid key).
6. The form of the AL-G file (32.3). The table of 23.28 does not name most refs, the levels of the Threshold of
   AL-G45, or the keys that a vector does not name. The file names a Reduce and a Resample `C`, a Math `D` and a
   Threshold `E`, uses `warning above [0]` for AL-G45, and the test uses the reference values of 29.4 for an absent
   key. An input is a ref (`series` or `numbers`, with no rule of no data) or a frame (`format` and `cols`). An item
   of a Threshold result has the member `level` (`null` when clear). A sentence in 32.3 can say this form.
7. `min` and `max` of 23.14 on `-0` and `0`: the values are equal, and the code keeps the first one. `pow` and `log`
   use the `libm` of the binary: the leader and the dry run use the same binary, so they give the same bits.

## For the lead

- Merge points: `alert/mod.rs` (one line `pub mod expr;` and one doc line), `alert/frame.rs` (`pub(crate) fn check`),
  `alert/validate.rs` (X3 reads `expr::types`), `alert/document.rs` (`DurationText::parse`). `fuzz/Cargo.toml`,
  `fuzz/README.md`, `fuzz/seed_corpus.py`, `tests/ci/nightly.sh` (the target list), `docs/07` 16.16 and
  `docs/spec-07.html` (rebuilt).
- `fuzz/seed_corpus.py` at `alert-int` changes the seeds of other targets when it runs (drift of `lexer_my`,
  `document_parse`, `promql_lex`). I kept only the seeds of `alert_math`.
- L6a reads `Outcome::Decided` and `ConditionItem` (key, value, breach, level). The distance of 24.9 rule 8 is not in
  this lot.
