# Handoff report of the lot `panels-graph`

Branch `panels-graph`, from `main` (c7bbf65, Hune 0.6.2). The lot does not depend on the lots of the alerts.

| Commit | Content |
|---|---|
| 3cbb99f | The specification: D180 to D184, 4.15, 4.15a, 4.33k, 4.42, the error table, 9.19l, 9.19m, 9.22a, 10.3h, 16.10 |
| 1cf96a3 | The code: Rust validation, the model, the panels, the editor rows, the unit tests |
| b0ecb31 | The browser cases B603 to B607, two fixes from the screenshots, the changelog entry |
| d304131 | The page budget: 1,494 KB to 1,512 KB (9.30) |

## The design

1. One mechanism: the nodes frame of the Node Graph of Grafana. A `service_graph` can have one extra query. Its frame is the nodes frame. Its fields have fixed names: `id` and `title` of Grafana, and `group`, `rank` and `rank_title` of Hune.
   - The colour field has the name of `color_field` in both frames, so one override colours the edges and the nodes.
   - The list of names is closed: another name is an error of the panel, so a wrong name never has no effect.
2. Without a nodes frame, the page draws as before. A node with no edge shows, and a node has its own value. An edge that names a node with no row is an error, as in Grafana.
3. A group is a band: a box across the picture, with the nodes with no group first. A rank is a whole number from 0 to 199 that each node gives, as `fixedX` of Grafana. A number and not the row order gives the column, because a query with no `ORDER BY` can give its rows in any order.
4. The options get two optional members, and they join format 3 with no new version.
   - `width_field` gives the width of an edge with the rule of the service map of ClickHouse Dash: 1.25 to 3.5 px.
   - `fit_width` is a boolean, as `hide`. It gives a scale from 0.75 to 1, so that a node stays a target of 24 px.
5. The treemap needs no new member. The legend has the steps of the thresholds with the texts of the Grafana legend. A tile shows its colour value after its size, only when the line holds the whole value. The header of an open group is a filled strip, and the first level is stronger.

## Tests

- `hune-core`: 1,815 tests pass, with `document_service_graph.rs` at 11 tests. `hune-grafana`: 533 pass. Clippy with `-D warnings` and `cargo fmt --check` are clean for the two crates.
- Front end in the pinned Node image: 3,084 tests, 3,083 pass, 1 skipped, 0 fail. The new files are FE-133 `graph_nodes.test.mjs` (15 tests) and FE-134 `treemap_scale.test.mjs` (8 tests).
- Browser, debug binary of this branch: B130 to B134, B136, B137, B208, B320, B321, B470 to B489, B522 to B527 and B600 to B607 pass (44 cases). B482 failed one time with `net::ERR_NETWORK_CHANGED`, and it passed again.
- `check-docs` and `ste_lint` give 0 problems. The policy job passes.
- The screenshots are in `scratchpad/panels-graph/shots/`. They show the Traffic map in both themes at 1400 px and in dark at 390 px. They show Memory by pod in both themes at 1400 and 390 px.

## Changes of existing tests (each one follows the new specification)

- FE-116, FE-119, FE-79 and `query_ops.test.mjs`: the result of `graphFields` has `width`, the form has 7 rows, and a service graph takes one more query.
- `document_service_graph.rs`: the test of the refused extra query becomes the test of one nodes query at most. The reuse check stays.
- `treemap_frame.test.mjs`, B470, B473 and B600: the footer has the scale of the default thresholds.
- B470 compares the box of the record with `clientWidth` and `clientHeight` of the map, as the page reads them. The footer gives the map a part of a pixel, and the page lays out the rounded box. This is older than the lot, and the difference is less than 1 px.

## Not run

The other browser cases, B135 (PostgreSQL), the other crates, the fuzz targets and the full gate.

## Spec issues and choices for the owner

1. An edge to a node with no row stops the panel. In a homelab, a new pod can show in the traffic before it shows in the metrics of Kubernetes. The other choice is a plain node with no group.
2. The legend shows the default thresholds too (`< 80 B`, `80 B+`) when the author chose no colour. A continuous mode has no scale.
3. Change from ClickHouse Dash: an "Others" cell under 29 px high has its label on one line. Dash keeps two lines there and cuts the second one.
4. The decision rows are D180 to D184, because the alert specification has D170 to D179.
5. `CHANGELOG.md` gets a section `## Unreleased`. A lot of the alerts can add the same heading.
