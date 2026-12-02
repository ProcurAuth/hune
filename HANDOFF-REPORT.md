# Handoff report of the branch `alert-frames` (plan row L3)

Branch `alert-frames`, from `alert-spec` (941675c). The lot adds Rust code to `hune-core`, three vector files and two front tests. It adds no crate and changes no file of `web/`.

## What the lot did

### 9.22 and 23.9: the long-to-wide and the rule `time_series`

1. `crates/hune-core/src/alert/frame.rs` holds `LongToWide`, the Rust copy of the rules 2 to 7 of 9.22. It reads a `Frame` of 7.16.
2. `LongToWide::new` keeps the distinct times, the label sets in their order and the last row of each time and label set. Its memory is linear in the rows.
3. `LongToWide::fields` builds one wide field at a time. Thus a caller checks a budget before it builds a field (T5), and the copy needs no cap of 9.22 rule 8.
4. The order of the label sets compares the values by UTF-16 code units, as the operator `<` of JavaScript. A frame with no value field gives `None`: the fields do not change (rule 2).
5. `series_ref(frame, budget)` applies T1 to T7. It checks T2, T3 and T4, counts `L` and `T`, and checks B1 and B4 with `L x T + L` cells. Then each wide field becomes one item, with the cells that are not `null` as its points.

### 23.10: the rule `table`

`numbers_ref(frame, budget)` applies B1 to B6 in this order. It checks B2 and B3, then the budgets of B4 with one cell for each row, then B6 at the build.

### 23.11: the conversion of numbers

1. A `time` cell gives the seconds times 1000, as a double. A `number` cell gives its double, or NaN, +Inf or -Inf for the texts `nan`, `inf` and `-inf`.
2. A `number_text` cell gives the nearest double. The parse of Rust gives the same double as `parseFloat`, also +Inf or -Inf out of range.
3. A cell that does not have the form of its kind gives `bad_frame` (`FrameRule::BadCell`). The frame builders of Hune never make such a cell.

### 28.11 and 9.15: the value text

1. `crates/hune-core/src/units.rs` is the copy of `formatNumber`: `format_number(v, unit, decimals)`, `to_fixed`, `auto_decimals` and `format_time_utc`.
2. `value_text(v, unit)` is the text of a message: no decimals, the three parts joined, and no space at the start or the end (rule 1).
3. The units `locale`, `dateTimeAsIso` and `dateTimeFromNow` follow rule 5. The copy has no exact path (rule 3).
4. `String(v)` is `number_text` of 4.38 rule 9. `document/mod.rs` gets one line that makes it visible in the crate.
5. `Math.round` sends a half to positive infinity, and `10^d` is the nearest double (rule 4).
6. `Math.log` and `Math.log10` are ports of `__ieee754_log` and `__ieee754_log10` of fdlibm. See "Spec issues", item 2.

### The types for the next lots

`alert/frame.rs` gives `Budget` (the two keys and the cells before the ref), `FrameFault` with `code()`, `FrameRule`, `LabelSet`, `Point`, `SeriesItem` and `NumbersItem`. The branch `alert-expr` can use these types for its refs, or move them.

## Bytes (9.30)

The lot changes no file of `web/`. The page measure does not change.

## Tests

All runs used Docker: the image `hune-builder` for cargo, and the Node image of `tests/images.lock` for the front tests.

| Test | Result |
|---|---|
| `cargo test -p hune-core` (99 test binaries, 1,835 tests) | pass |
| `cargo clippy -p hune-core --all-targets -- -D warnings`, `cargo fmt -p hune-core -- --check` | clean |
| `alert_frame_vectors.rs`: FE-14, FE-200 (the member `wide`, then `series` or `code`), FE-201, and the rule of each `bad_frame` case | pass |
| `units_vectors.rs`: FE-06 (`cases` with no `exact`, `toFixed`, `autoDecimals`, `time` in UTC), FE-06-h (the table `units`), FE-202 (`cases` and `message`) | pass |
| Units of `alert::frame`: the budgets B1 and B4 at the key and one above, their order against T4 and B6, the null times, -0 and 0, a cell of a wrong form | pass |
| Units of `units`: `Math.round`, the logarithms against Node 22, `auto_decimals` against Node 22, `10^d`, a value of 5e-324 (330 characters), the dates out of range | pass |
| `fe200_alert_frames.test.mjs`, `fe202_alert_value_text.test.mjs`, and the new loop over each case of `fe14_long_to_wide.test.mjs` | pass |
| `node --test tests/frontend/*.test.mjs` (3,065 tests) | 3,062 pass, 2 skipped, 1 fail: a time test of `adhoc.test.mjs` under the load of the policy job. It passes two times alone. |
| `tests/ci/all.sh --only policy` with the word list, `scripts/check-docs.py` | pass |

The tests fail on a changed copy. A round of a half away from zero fails FE-202 and FE-06-h. A byte order of the labels fails `utf16_order` of FE-200. The `log` of the C library fails the unit test of `auto_decimals`.

A check outside the repository compared the copy with `formatNumber` of the page. It used 848,085 cases: 60 units, 2,837 values and 5 decimals. No case differs for a value of 1e-20 or more in size. Below 1e-20, 1,736 cases differ (item 3 below).

The lot did not run the other crates, the browser tests and the compose groups. Its code does not change them.

## Spec issues

1. FE-14 `no_value_field` has only `cols`. 23.12 says that a test fails on a case with no expected member, and that the alert does not change FE-14. Both tests read a case with no `expect` and no `error` as "the fields do not change" (9.22, rule 2).
   - Decision needed: 23.12 says this rule, or the case gets a member.
2. 28.11 rule 4 says `ln(|v|) / LN10`, but not which `ln`. The `log` of the C library differs from `Math.log` of V8 in the last bit for 1.7 % of random doubles. Then `floor(ln/LN10)` can differ: 9.999999999999967e-12 gives 13 decimals on the page and 14 with the C library.
   - The copy ports `log` and `log10` of fdlibm. On 1,963,846 doubles, both functions gave the bits of Node 22. `THIRD-PARTY-NOTICES.md` keeps the notice of fdlibm.
   - Decision needed: rule 4 names fdlibm, and the notice is acceptable.
3. 33.22 stays open. The copy follows the text: `10^d` is the nearest double, and `units.js` does not change.
   - The check found one more difference below 1e-20. The scale of an SI unit divides by `1000 ** k`, and V8 does not give the nearest double for k = -7 and k = -8.
   - Thus 1e-21 with `decmbytes` gives `1.000 fB` on the page and `1 fB` in the copy. The copy uses the nearest double, as for `10^d`.
4. The page throws an error for `dateTimeAsIso` with a time out of the range of a JavaScript date (8.64e15 ms). The specification does not say what a message shows. The copy shows the text of `none`, so the message keeps the value. Decision needed.
5. A text column with an empty name gives a label with an empty name. The grammar of the series key (24.6) needs one byte or more in a name, but no rule of 23.9 or 23.10 refuses it. The copy keeps the label.
6. The table of FE-200 gives only `series` for `number_text_values` and `time_fraction`. The file also gives `wide` for these two cases, so that both copies check `parseFloat` and the time with a fraction. A merge can remove the two members.

## Open points for the merge

1. `alert/mod.rs` did not exist, so this branch makes a minimal one (`pub mod frame;`). The branch `alert-doc` can make it too: merge the two.
2. `lib.rs` gets `pub mod alert;` and `pub mod units;`. `document/mod.rs` gets `pub(crate) use canonical::number_text;`, in the place that rustfmt gives.
3. B4 says that a run adds the cells of each ref to a sum. The functions take the cells before the ref in `Budget::cells_before`. The rule B5 checks `L x T + L`, but the ref can hold fewer cells. The branches `alert-expr` and `alert-leader` choose which number goes into the sum.
4. The row `Alerting (Part 9)` of `docs/implementation-status.md` and `CHANGELOG.md` do not change. Update them after the merges.
