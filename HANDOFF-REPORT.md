# Handoff report of lot L10 (`alert-page`)

Branch `alert-page`, from `alert-int` (a9f1e8c). Front end only: no Rust code and no crate. The report is not a document of the product: remove it at the merge.

## What the lot did

| Paragraph | Files | What |
|---|---|---|
| 30a.2, 30a.3 | `alert/page.js`, `main.js` | The route `alerts` (import() only), the hash and the query names, the selector tree with its search, the way back, the time control in UTC, "New alert", "More actions" with Settings and its dot, `pushState` and `replaceState`. |
| 30a.4 to 30a.7 | `alert/cards.js` | The band, the filter row with the listboxes and the empty state, the group cards (counts, Read-only files, Add alert, Rename, Silence, Disable or Enable, legend, merged chart), the alert cards (state and level words, lines, escalation line, marks, facts, runs line, chart, Silence toggle, control). |
| 30a.8 | `alert/chart.js`, `alert/workspace.js` | The synthetic `timeseries` panel on `panels/timeseries.js`, the dashed lines of the levels, the regions, the strip, the lane of the runs, the common y gutter, the lazy draw, the key; the title row, the facts, Delete, the tabs. |
| 30a.16 | `alert/history.js` | The incidents, the messages, the next step, the events with their filter and the save details. |
| 30a.17 | `cards.js`, `workspace.js` | The card and group toggles, the form of a silence with its preview. |
| 30a.18 | `alert/channels.js` | `#channels` (coverage line, list, hidden names, coverage card, warnings) and `#channel=<name>` (test, Used by, Delivery). |
| 30a.19 | all | The banners, `Unknown`, the access marks, the viewer note, the read-only deployment. |
| 9.6 | `switcher.js` | The root row "Alerts" of the selector of the dashboards. |
| 30 | `alert/api.js` | Each route of section 30, a queue of 4 chart reads with one retry after `503 server_busy`. |
| 32.15 | `alert/model.js`, `tests/frontend/vectors/FE-203` to `FE-209` | The pure functions and their 255 vector cases. |

## The host points of the tab Builder (for lot L11)

`workspace.js` calls `import("./builder.js")` when the tab Builder opens, then `mountBuilder(panel, host)`. The doc comment at the top of `workspace.js` gives each member. In short:

- `host`: `uid` (null for a new alert), `folder`, `item` (list item of 30.4), `alert` (answer of `GET /api/alerts/{uid}`), `session`, `folders` (with `access.write`), `channels`, `api` (alert/api.js), `model` (alert/model.js), `range()`, `drawPlot`, `seriesKey`, `showDryRun(answer, spec)`, `clearDryRun()`, `notify`, `onSaved(answer)`, `onDeleted(title)`, `onDirty()`.
- The builder returns `{ destroy(), dirty(), applyControl(answer), discard(), setAlert(answer) }`. The workspace asks `dirty()` before a leave and shows the question in the title row.
- `model.js` has the functions of FE-209 for the builder: `requiredWord`, `problemPlace`, `problemOrder`, `problemCounts`, `saveTooltip`.
- `alerting.css` holds the classes of the mockup for the builder (`.bq__*`, `.bx__*`, `.bopts`, `.bdry__*`, `.ed-*`, `.vm__*`). `.bcond.is-off` is now `.bcond--off`, because `is-off` is a dead class of D11.

## Bytes (9.30, 30a.20)

| Measure | Before | After | Limit |
|---|---|---|---|
| The page measure (`static_rules.test.mjs`) | 1,525,287 | 1,526,477 (+1,190) | 1,494 KB → 1,495 KB |
| The static closure of `main.js` and `dashboard.js` | 821,894 | 822,939 (+1,045) | 807 KB → 808 KB |
| `alert/page.js` and its static closure, with the chart engine | - | 592,402 (38 files) | 1,000 KB |

The page grows by `switcher.js` +491, `main.js` +347, `api.js` +207 (`Retry-After` in the error) and `panels/timeseries.js` +145 (the option `regions` of the engine). The modules of `alert/` have 201,833 bytes. `alerting.css` (63 KB) loads with the page module. The sprite `icons.svg` has 8 new icons.

## Tests

1. Front units: `alert_state_words`, `alert_escalation`, `alert_time_texts`, `alert_filters`, `alert_group_model`, `alert_series_order`, `alert_problem_places` (FE-203 to FE-209), `alert_model_coverage` (each export has a vector file; the model is pure), `alert_switcher_row`. New rules in `static_rules.test.mjs`: no page module imports `alert/` except the `import()` of `main.js`; the alert closure holds no editor module and stays under 1,000 KB.
2. The front suite in the pinned image `node:22-trixie-slim@sha256:68c7…`: 3,091 tests, 3,090 pass, 1 skipped, 0 fail.
3. The harness `tests/alert_harness/` (server, fake API with the shapes of section 30, six scenarios): `flow.mjs` gives 42 of 42 checks in Chromium. The screenshots at 1920, 1100, 768 and 390 px in both themes are in `scratchpad/l10-shots/`.
4. `tools/ste_lint.py` and `scripts/check-docs.py`: 0 problems. `sh tests/ci/all.sh --only policy` with `HUNE_POLICY_WORDS`: ok.

Not run: the browser cases B700 to B794 (lot L12, real server), axe-core (no copy in the repository), the draw time of B783.

## Spec issues

1. The list item of 30.4 does not tell the place of `last_run.ref`. The line text of 24.12 needs it for `no_data`, `too_many_series` and `too_many_cells`. The page takes "query" for these codes (`refPlace`).
2. The page route `GET /alerts` and its `{{preload}}` (30a.2) need Rust: a route row, `PRELOAD_ALERTS` in `build.rs` and a shell. The plan does not give them to a lot. Today the server gives the base shell with the status 404, and the page works.
3. 30a.20 asks 24 px targets. The badges and the legend title that carry a tooltip are 18 px high, and the cells of the send strip are 14 px wide.
4. 30a.21 writes "<n> days" for a kept period, so one day is "1 days". The model keeps the text of the spec. The other "(s)" texts take the singular or the plural.

## For the lead

1. FE-146 (`mysql_kind.test.mjs`) now stops its closure of the dashboard page at `alert/`, as the page measure does.
2. Not done: the focus back to the same control after a draw, and the Escape order of 30a.20 for the hover and the rename.
