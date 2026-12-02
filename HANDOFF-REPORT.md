# Handoff report of lot L12 (`alert-browser`)

Branch `alert-browser`, from `alert-int` (7f6f062). Worktree `scratchpad/wt/alert-browser`. Nothing is pushed. Remove this report at the merge:
it is not a document of the product.

## What the lot did

| Part | Files | What |
|---|---|---|
| Harness | `tests/browser/lib/store_pg.mjs`, `alerts.mjs`, `alert_fixture.mjs`, `fake_channels.mjs`, `alert_h.mjs`, `a11y_scan.mjs`, `tcp_proxy.mjs`, `run.mjs`, `prefix.mjs`, `authzen.mjs`, `cdp.mjs` | One PostgreSQL 18 container for each run, one database for each server (`prefix` moved to it). The servers `alerts` (PostgreSQL primary store, the seed volume read-only with the folder `reports`), `alertsro` (`storage.read_only = true`, `alerting.postgres`, 26.1a) and `alertsaz` (mode `authzen`, fake-pdp with the subjects author, viewer, limited, apionly, nobody). Fake receivers in node: HTTP for portal and webhook (`plain_http`), HTTPS for telegram and discord (the test CA of hune-source in `alerting.ca_file`). The values come from `analytics.alert_metric` of the runner ClickHouse, so a case changes a state with one insert. `cdp.mjs` records the end of each request (requests in flight). |
| Fixture | `tests/fixtures/alerts/browser/reports/` (2 volume alerts), `errors.alert.json` (B789), `lib/alert_fixture.mjs` (16 alerts in api, db, ingest, web) | Real runs every 5 s: Firing (8 series, 3 steps), OK, in breach (`fire_after`), Error (source `zdown`), Disabled, no data, keep_state with a failed run, if_error ok, markup in a series key, silenced, back to normal, within, a flapper (many incidents), ops-pager (not scheduled), a disabled volume alert. |
| Cases | `cases/alerts_page.mjs`, `alerts_actions.mjs`, `alerts_workspace.mjs`, `alerts_builder.mjs`, `alerts_builder2.mjs`, `alerts_channels.mjs`, `alerts_access.mjs`, `alerts_a11y.mjs` | 92 cases: B700 to B739, B741 to B776, B778 to B785, B787 to B794. |
| README | `tests/browser/README.md` | "The alert cases", the files, the counts. |

The spec fixture of 32.16 (`browser-state.sql`, a hook that stops the scheduler and sets `wall()`, `tests/compose/browser.yaml`) does not exist.
The cases use the real scheduler on the real clock instead, and they check a text with a time by its form.

## Defects found and fixed (each with a case that fails on the old code)

1. Store, pre-existing in 0.6.2: after a create, a rename or a delete of a folder, `Catalog::refresh_folders` kept only the folders of the
   primary store, so the folders of each read-only store (with their dashboards and alerts) left the catalog until the next poll. The alerts
   page then said "This alert does not exist" for a volume alert. Fix in `Stores::folder_probe`; test
   `a_folder_write_keeps_the_folders_of_the_read_only_stores_in_the_catalog` (fails on the old code); CHANGELOG line.
2. Page: the merged chart of a group kept a line and a strip (named by the uid) for each alert that a filter hides (B710).
3. Page: a chart read that fails (for example `503 pdp_unavailable`) threw a TypeError (`spec.errorNode` was never set) (B714).
4. Page: "New alert" had the quiet toolbar fill, not the primary fill of the mockup (`btn--primary` lost to `btn--tb`) (B704).
5. Page: the colour key of a legend row had no size (an inline `<i>`) (B715).
6. Page: the dot of an empty coverage cell had 1.5:1 contrast; the JSON view of the builder had no focus ring (B780).
7. Page: a disabled volume alert showed "No run yet" over the period, not one Disabled segment: Disabled now hides No run yet (B775, new
   vector FE-207-19).
8. Builder: a member that occurs two times said "occurs two times", not "member <name> is given 2 times" (30a.21) (B753).
9. Builder: a save of an alert that another person deleted gave a notice "not_found: ..." in place of the delete conflict screen (B761).

Bytes (9.30): +1,479 bytes, all in modules of `alert/` that load with import() and in their style sheets. The page measure and the static
closure of `main.js` do not change.

## Tests

All runs on this host (load 5 to 15), the debug binary of the branch, Chrome unless said.

| Run | Result |
|---|---|
| `node tests/browser/run.mjs --keep-going --only <92 alert cases>,B26,B573,B786,B16,B17` and the 23 path cases of L15 (B01 to B03, B14, B15, B23 to B25, B27, B58, B59, B65, B76 to B78, B88, B102 to B104, B211, B272, B412, B413), with `PROCURAUTH_DIR` | 118 of 120 ok in the full run. B755 (a check of the fake channels that counted the flapper) and B780 (the closed list of B779 missing) were fixed and pass in a second run, with B705 and B718 after a change of B705. |
| Firefox 153 ESR (`HUNE_BROWSER=firefox`): B700, B705, B718, B731, B758, B763, B767, B778 | 8 of 8 ok (B718 after the change of B705) |
| B783: the draw after the list answer, 5 loads | 71, 71, 75, 82, 84 ms (minimum 71 ms, limit 300 ms) |
| Front suite in the pinned Node image (`tests/ci/frontend.sh`) | 3125 tests, 3124 pass, 1 skipped (FE-207-19 is new) |
| `cargo test -p hune-store --features conformance` | 187 passed, 0 failed, 190 ignored (PostgreSQL); the new test fails on alert-int |
| `cargo test -p hune --bin hune` with the filters folder, read_only, store, catalog, volume | 137 passed, 0 failed |
| `cargo clippy -p hune-store -p hune --all-targets -- -D warnings`, `cargo fmt --all --check` | clean |
| `tests/ci/all.sh --only policy` with `HUNE_POLICY_WORDS` | ok |
| `scripts/check-docs.py` (after `build-site.py` for the changelog page) | 0 problems |

Containers: one ClickHouse and one PostgreSQL of the runner at a time, removed by the runner (`hune-test-browser-*-<pid>`).

Screenshots seen: the real pages at 1100 and 390 px in both themes (list, workspace, History, new alert, `#channels`, a channel page)
and at 1440 px; the mockup `alerting-builder.html` at 1100 and 390 px in both themes. Visual defects fixed: 4 and 5 above. Other differences
with the mockup: items 6, 10 and 11 below.

## Spec issues and points for the lead

1. B784 asks for markup in a title and a note: rule 9 of 7.37 refuses `<` in both (`422`/`400`). The case uses a series key, a channel label
   and a note with quotes and `&`, and checks that the server refuses a note with markup.
2. B777 (no pod leads) is not written: "a test session holds `LEADER_LOCK_KEY`" makes `alerting.running` true (30.4: a session holds the lock),
   so the page cannot show `no_leader` that way.
3. B740 has no case of its own: B16 and B17 run in the same run (the panel editor keeps its query area).
4. 30a.20 (24 px targets): the 20 cells of the send strip (14 px wide) and the warning mark of a channel chip whose last send failed (14 px)
   are smaller. B779 keeps them in a closed list with their cause; a new small target fails it. L10 reported the strip.
5. 30.7 rule 7 and B761 "a move gives The alert moved...": the PUT has no folder and a move keeps the etag, so the server gives `409` only
   while its catalog has the old folder. When the catalog already has the new folder, the save passes into the new folder. B761 accepts both
   and notes which one happened.
6. A new alert shows "1 error, 17 required": the validator gives `not_used` at `/queries/0/ref` while `condition` is missing (22.4 rule 3 says
   step 6 runs on the parts that passed step 5). The mockup shows "18 required" and no red edge on Name.
7. 30a.16: the message blocks follow the order of the rows (channel, then seq), so a block "Step 3" of rows that wait can come before
   "Step 1". The spec gives no order of the blocks.
8. 30a.2 rule 3: a hash `#alert=<uid>` in the same document for an alert made after the list read gives "This alert does not exist": the page
   checks its own list and reads nothing. The cases open a new document for a new alert.
9. B707 and B787: the probes of the sources (`kind = "probe"` in `log_comment`) run during a visit; the cases count them with the runs, as
   queries that the page does not cause.
10. The mockup draws Firing as a region of the chart; 30a.8 gives regions for Silenced, Disabled and No run yet only. The page follows the
    spec.
11. The mockup puts the escalation line on the title line; the page puts it on a second line with the channel marks.

## What I did not run

- The whole browser suite (only the 120 cases above), WebKit, and the PostgreSQL jobs of the Rust suites (`pg_*`, `alert_api_pg`,
  `alerting_pg`), and the full `cargo test -p hune` (only the filters above).
- B777 (no case, item 2), B740 as its own case (item 3), axe-core (absent from the repository: B780 runs `lib/a11y_scan.mjs`).
- `tests/compose/browser.yaml` and the fixture of 32.16 with the clock hook: they do not exist; the cases use real runs.
