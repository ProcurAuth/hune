# Handoff report of lot L11 (`alert-builder`)

Branch `alert-builder`, from `alert-int` (a9f1e8c). The lot changes the front end only. It adds no crate and no Rust code.

## What the lot did

### The modules of the tab Builder (30a.9 to 30a.15)

1. `web/js/alert/builder.js`: the layout (30a.9), the draft, the query area, the problems, the live validation and the JSON view (30a.13). It also has Save, the move, the conflict screen, the versions, Compare, Restore and the stored draft (30a.15).
2. `web/js/alert/expressions.js`: the expression cards and the add row (30a.11).
3. `web/js/alert/options.js`: the options pane with the groups Alert, Evaluation, Failures and Notify (30a.12).
4. `web/js/alert/dry_run.js`: the button, the chip, the body and the result card of the Dry run (30a.14).
5. `web/js/alert/builder_model.js`: the pure functions of the builder, with FE-209 (32.15). No DOM access.
6. `web/css/alert-builder.css`: the look of the builder, with the rules for forced colours, reduced motion and print.

### The interface with the workspace (lot L10)

The workspace loads `alert/builder.js` with `import()` and calls `mountBuilder(host)`. The head of `builder.js` gives the contract of each member.

- `host`: `alert` (30.6, or null), `item` (30.4), `newFolder`, `session`, `folders`, `routes`, `chart`, and the callbacks `onDryRun`, `onSaved`, `onControl`, `onDirty` and `onLeave`.
- `routes`: `validate`, `dryRun`, `create`, `save`, `move`, `restore`, `control`, `read`, `versions`, `version`, `sources` and `channels`. L10 writes them in `alert/api.js`.
- The result: `el`, `destroy`, `hasChanges`, `removeDraft`, `applyControl` and `flush`. Delete stays in the title row of the workspace.

### The shared editor modules (plan table 2a)

1. `editor/query_area.js`: the layout `cards` (30a.10). The two layouts share the parts of the row: Source, Format, Instant and Name. The layout `strip` does not change.
2. `editor/draft_store.js`: the prefix `hune.alert-draft.v1.` as an argument. `editor/draft.js`, `save_logic.js` and `diff_view.js`: the noun "alert", the UTC name of a draft file and the text of two equal documents.
3. `editor/forms/tags.js`: a choice list in place of the text field. `editor/json_area.js`: a gutter mark for each problem. `editor/validators.js`: one list of units for the panel editor and the builder.
4. `web/icons.svg`: the symbols `play`, `send`, `message`, `shield-check` and `mail`.

## Bytes (9.30)

| Measure | Change |
|---|---|
| The page measure of 9.30 (`static_rules.test.mjs`) | 0 |
| The static closure of `main.js` and `dashboard.js` | 0 |
| The modules of `alert/` for the builder, loaded with `import()` only | 135,347 bytes, and 15,058 bytes of CSS |
| The closure of `alert/builder.js` with the editor modules | 901,677 bytes, 74 files |
| `editor/query_area.js` and the other shared modules | +10,229 bytes |
| `web/icons.svg`, not in the measure | +761 bytes |

## Tests

1. New front tests in the pinned image `node:22-trixie-slim`: `alert_problem_places.test.mjs` (FE-209, file `vectors/FE-209-problem-places.json`), `alert_builder_model.test.mjs` and `alert_builder_shared.test.mjs`. Four new cases of the layout `cards` are in `query_area.test.mjs`.
2. The full front suite: 3,113 tests, 3,112 pass, 1 skipped, 0 fail. On `alert-int` it had 3,072 tests.
3. The scan FE-132 reads the shared row parts now. The pure-layer check of the model is in its own test, because the member `window` of a Resample is a text of the model.
4. I put four faults in the code by hand, and each one made a test fail. The faults were in the order of the page, the split of the ref space, the place of the uid and an empty text.
5. The harness `tests/alert-builder/` (not shipped) mounts the builder with a fake API. `flow.mjs` runs 35 checks in Chromium: all pass. I examined screenshots in both themes at 1920, 1100, 768 and 390 px. No page scrolls horizontally.
6. `sh tests/ci/all.sh --only policy` with `HUNE_POLICY_WORDS`: ok.
7. Not run: the browser cases B734 to B765 and B789 to B792. Lot L12 writes them and runs them on the real binary. `flow.mjs` is a draft of their steps.

## Spec issues

1. 32.15 rule 1 puts the functions of FE-209 in `alert/model.js`, which lot L10 owns. They are in `alert/builder_model.js`. The lead moves them, or `model.js` exports them again.
2. `#new` with no folder: validate needs `uid` or `folder` (30.10). The page sends no request and shows "Required: a folder" only. B792 expects the Required word of each member.
3. Plan table 2a says that `editor/api_editor.js` does not change, but the row L11 names it. A static rule refuses its import outside `editor/`. The builder gets its routes from the host, and `api_editor.js` does not change.
4. 30a.14 rule 7 gives Series and Value for a `table` query. FE-201 says that the page has no copy of 23.10. The table shows the text columns as the key and the number column as the value. The other refs show their numbers with no unit.
5. Plan table 2a names `editor/history.js` and `editor/conflict.js`. Both are dialogs or pages of the dashboard editor, and 30a.1 refuses a dialog. The builder has its own popover and conflict view. They reuse `save_logic.js`, `diff_view.js` and `showDraftPanel`.
6. The switch "Enabled" of a saved alert is active with `access.control`, also in read mode. 30a.9 does not say if a control route is a control that changes the draft.

## For the lead

1. Not done: the hover card of the JSON area (30a.13 rule 8). The area marks the line of each problem in the gutter, and the first syntax error with a wavy line.
2. `shortTime` and `clockTime` give the UTC texts of 30a.21. At the merge they use the functions of FE-205 in `alert/model.js`.
3. Lot L10 can add the same symbols to `web/icons.svg`: keep one copy of each id.
4. A text that fails a check of the page (Range, Shift, Min interval, Max points, Unit) does not go into the draft, as in 10.3a. The problem count does not count it.
5. The JSON view shows the draft in the canonical member order. It is the canonical text when the writer of 4.38 equals the JSON writer of the browser.
6. After a create, the workspace mounts the builder again with `GET /api/alerts/{uid}`, so the access flags come from the server.
