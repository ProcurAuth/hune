# Handoff report of lot L9 (`query-area`)

Branch `query-area`, from `alert-spec` (941675c). The lot changes the front end only. It adds no crate and no Rust code.

## What the lot did

### 30a.1 rules 2 and 3: the module `web/js/editor/query_area.js`

1. `createQueryArea(host)` makes the query area of the layout `strip`: the chip strip of 10.3, the row "Query settings" and the SQL area.
2. The chip strip has the choice of a query, the eye, "Delete" and "Add query". The row has Source, Format, Instant and Name.
3. The area changes the draft only through `host.apply(fn)`, where `fn` is a function of a list of `query_ops.js`.
4. The host members are `layout`, `items`, `apply`, `sources`, `errors`, `eye`, `scope`, `at`, `select`, `formats`, `refusal`, `add`, `rename`, `variables`, `run`, `onSource`, `row` and `below`. The doc comment of `createQueryArea` gives the contract of each member.
5. A `layout` other than `strip` stops the area with an error. The layout `cards` of 30a.10 is for lot L11.
6. The module also has `sourceOptions` and `kindOf`, and the table `SOURCE_KINDS`. The source select of a query and of a lookup use them, so the text "Label (Kind, state)" has one copy.

### 23.2 and the plan table 2a "Refs": `web/js/editor/query_ops.js` on a list of items

1. The new functions of a list are `firstFreeRef`, `refErrorIn`, `setAt`, `setInstantAt`, `setSourceAt`, `addItem`, `deleteAt` and `renameAt`. They read all the items of the list, so the queries and the expressions of an alert can share one ref space.
2. `withItems(panel, fn)` applies a function of a list to the queries of a panel. The members of the panel stay in `data.query`.
3. The functions of a panel (`addQuery`, `deleteQuery`, `setQueryAt`, `setQuerySource`, `setQueryInstant`, `freeRef`, `refError`, `renameQuery`) keep their names and results. They now call the functions of a list.

### The panel editor

1. `panel_editor.js` gives a host to `createQueryArea` in the layout `strip`. The panel keeps its own parts: Min interval, Max points, "Query options", "Run", the status line, the lookup, the box "Errors" and the dialog of a rename that changes matchers.
2. The marks of the SQL lines come from the function `marks(index, lookup)`. The area reads it through `host.errors`.
3. The DOM, the texts and the `data-testid` hooks do not change. The `.qarea` node holds the same children in the same order.

## Bytes (9.30)

| Measure | Before | After | Change |
|---|---|---|---|
| The page measure of 9.30 (`static_rules.test.mjs`) | 1,525,287 | 1,525,287 | 0 |
| The static closure of `main.js` and `dashboard.js` | 821,894 | 821,894 | 0 |
| The closure of `editor/panel_editor.js` (not in the page measure) | 2,101,729 | 2,108,026 | +6,297 |

The change of the editor closure is `panel_editor.js` -6,525 bytes, `query_area.js` +10,541 bytes and `query_ops.js` +2,281 bytes. The page measure does not count the editor, so the page budget does not change.

## Tests

1. New file `tests/frontend/query_area.test.mjs`, 12 tests, all pass.
   - Five tests check the functions of a list, with one ref space of queries and expressions.
   - One test checks that each function of a panel equals a function of a list through `withItems`.
   - Six tests check the host interface on the fake DOM: the layout, the places of the nodes, the source select and the changes through `apply`. They also check the chips, "Add query", Name with `rename`, and `mark`.
   - I put four faults in the code by hand, and each one made a test fail. The faults were in the selection after a delete, the eye, `setSourceAt` and the redraw after a rename.
2. The front suite in the pinned image `node:22-trixie-slim@sha256:68c7…`: 3,072 tests, 3,071 pass, 1 skipped, 0 fail. Before the lot: 3,060 tests, with 1 timing fail of the parse of 262,144 bytes while a build ran on the host.
3. The lot ran the browser cases that open the panel editor, 62 cases, with a debug binary of this branch. The list follows.
   - `B14 B16 B17 B23 B50 B54 B55 B56 B57 B59 B66 B67 B71-B73 B77-B79 B83 B90 B98 B99 B105 B106 B116 B131 B136 B147 B151-B153 B170-B177 B186 B200-B210 B272 B386 B413 B456 B464 B467 B470 B486 B490 B507 B530`
   - Before the lot: 58 of 62 pass. B59, B73, B90 and B272 fail with `net::ERR_NETWORK_CHANGED`, a network event of the host.
   - After the lot: 60 of 62 pass. B106 and B153 fail with the same `net::ERR_NETWORK_CHANGED`. A second run of B106 and B153 passes. Thus all 62 cases pass with the lot, and no case changes.
4. Not run: B44, B47, B414, B510, B511, B513, B515 and B570 to B572. They open the panel editor, but each one needs a second container (PostgreSQL, MongoDB, Redpanda or Prometheus), and the lot starts one container only.
5. `sh tests/ci/all.sh --only policy` with `HUNE_POLICY_WORDS`: ok.
6. `python3 tools/ste_lint.py` on this report: 0 errors. `python3 scripts/check-docs.py` finds 6 hygiene problems, all in this report ("lot", "the lead"). The report is not a document of the product: remove it at the merge.

## Spec issues

1. 30a.1 rule 3 names six members of the host: the items, `apply`, the sources, the errors, the eye and the layout. The layout `strip` needs twelve more members for the panel (see the list above). The specification does not name them. The lead or the owner decides if 30a.1 rule 3 gets the full list.
2. 30a.21 gives "the errors of 10.3" for the field Name of an alert query. Thus a ref that an expression has gives "Another query has this name.", although the other item is an expression. Lot L11 asks the owner for the text, or keeps this one.
3. The new test file has no vector id. The specification gives FE-200 to FE-239 to the alerts, but no id to the query area. The lot did not choose an id.

## For the lead

1. A defect of the panel editor, older than this lot, is not repaired here, because the lot has no change of behaviour.
   - The SQL area sends its text 300 ms after the last key. A choice of another chip in these 300 ms puts the text of the old query into the new query.
   - The old query loses the edit, and the SQL area of the new query does not show the change. A delete or an add in the 300 ms has the same fault.
   - The old code reads `state.qi` when the timer ends, and the area keeps this behaviour (`host.at()`).
   - A probe on the fake DOM shows it. After a key in query A and a click on chip B, query B has the text "SELECT a2" of query A.
   - A repair needs a test that fails on the old code. It also needs a choice of the lead. One choice is a flush of the SQL area before each change of the selection. The other is a write to the query of the area.
   - The flush of `sql_editor.js` always calls `onChange`, so the first choice needs a flush that runs only when a text waits.
2. Four source scans read the module that holds the source select now: FE-132 (`promql_editor.test.mjs`), FE-145 (`mysql_kind.test.mjs`), and the Kafka and Redis tests (`kafka_frames.test.mjs`, `redis_frames.test.mjs`). The patterns are the same, except the two calls of FE-132: `setSourceAt(x, host.at(), …)` and `setInstantAt(x, host.at(), …)`. FE-132 also checks that `panel_editor.js` calls `createQueryArea` with the layout `strip`. No other front test changes, and no browser case changes.
3. The layout `cards` and the rename of the inputs, the Math texts and the condition (30a.10 rule 7) are for lot L11. The alert host gives them through `rename`, and the functions of a list already read all the items of one ref space.
4. `host.sources` is a function, because the panel reads `E.sources` at each use, as the old code did.
