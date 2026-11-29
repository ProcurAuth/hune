// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-119 (9.19m section 11, 10.3h): the draft of a service graph. A new panel has the four names `null`. A change to the type takes the format `table`,
// removes the extra queries, and a source with several queries is not a source of a reuse. The table of the form has the four rows and the groups.
import test from "node:test";
import assert from "node:assert/strict";
import { PANEL_TYPES, changeType, newOptions, reuseFits } from "../../web/js/editor/draft.js";
import { TABLES } from "../../web/js/editor/forms/options/index.js";
import { OPTIONS_ORDER } from "../../web/js/editor/forms/options/rows.js";

const panel = (format, extra) => ({
  id: 1, type: "timeseries", title: "t", options: {}, fields: { defaults: {}, overrides: [] },
  data: { query: { source: "a", format, sql: ["SELECT 1"], min_interval: null, max_data_points: null }, ...(extra ? { extra_queries: extra } : {}) },
});

test("FE-119: a new service graph has four names that are null", () => {
  assert.deepEqual(newOptions("service_graph"), { source_field: null, target_field: null, color_field: null, label_field: null });
  assert.ok(PANEL_TYPES.includes("service_graph"));
  assert.deepEqual(Object.keys(newOptions("service_graph")), OPTIONS_ORDER.service_graph);
});

test("FE-119: a change to the service graph takes the format table and leaves the extra queries", () => {
  const out = changeType(panel("time_series", [{ ref: "B", source: "a", format: "table", sql: ["SELECT 2"], hide: false }]), "service_graph");
  assert.equal(out.type, "service_graph");
  assert.equal(out.data.query.format, "table");
  assert.equal(out.data.extra_queries, undefined);
  assert.deepEqual(out.options, newOptions("service_graph"));
  // A table keeps its format.
  assert.equal(changeType(panel("time_series"), "table").data.query.format, "time_series");
  assert.equal(reuseFits("service_graph", panel("table", [{ ref: "B" }])), false);
  assert.equal(reuseFits("service_graph", panel("table")), true);
});

test("FE-119: the form has the group Graph and the four rows of 10.3h", () => {
  const t = TABLES.service_graph;
  assert.deepEqual(t.groups, [["graph", "Graph"]]);
  assert.deepEqual(t.rows.map((r) => [r.member, r.label, r.hook, r.kind]), [
    ["options.source_field", "Source field", "graph-source-field", "field"],
    ["options.target_field", "Target field", "graph-target-field", "field"],
    ["options.color_field", "Color field", "graph-color-field", "field"],
    ["options.label_field", "Label field", "graph-label-field", "field"],
    ["fields.defaults.display_name", "Display name", "opt-display-name", "text"],
  ]);
  const [source, target] = t.rows;
  assert.equal(source.check("id", { target_field: "id" }) !== "", true, "equal names are refused");
  assert.equal(source.check("id", { target_field: "other" }), "");
  assert.equal(source.check(null, { target_field: null }), "", "two nulls are valid");
  assert.equal(target.check("a", { source_field: "a" }) !== "", true);
});
