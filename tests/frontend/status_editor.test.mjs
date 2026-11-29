// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-102: the rows of the editor for a status panel (10.3h, 4.33h, 4.18): the table, the write rule of Show, Calculation, Fields and Worse when,
// the list of the properties of an override, and the change of the type (the property `worse_when` is for a status panel only).
import assert from "node:assert/strict";
import test from "node:test";
import { changeType, newOptions, PANEL_TYPES } from "../../web/js/editor/draft.js";
import { NO_CONTROL, TABLES } from "../../web/js/editor/forms/options/index.js";
import { writeOption } from "../../web/js/editor/forms/options/rows.js";
import status from "../../web/js/editor/forms/options/status.js";
import { addableProperties, allowedIn, checkProperty, initialValue } from "../../web/js/editor/props.js";

const rowOf = (id) => status.rows.find((r) => r.id === id);
const fresh = () => ({ options: newOptions("status"), fields: { defaults: {}, overrides: [] } });

test("FE-102: the table of a status panel has the rows, the labels, the members and the hooks of 10.3h", () => {
  assert.ok(PANEL_TYPES.includes("status") && TABLES.status === status);
  assert.deepEqual(status.rows.map((r) => [r.label, r.member, r.hook, r.group]), [
    ["Calculation", "options.reduce.calc", "opt-reduce-calc", "value"],
    ["Fields", "options.reduce.fields", "opt-reduce-fields", "value"],
    ["Show", "options.show", "opt-status-show", "status"],
    ["Worse when", "fields.defaults.worse_when", "opt-worse-when", "thresholds"],
    ["Display name", "fields.defaults.display_name", "opt-display-name", "standard"],
  ]);
  assert.deepEqual(status.groups, [["value", "Value options"], ["status", "Status"]]);
  assert.deepEqual(rowOf("status-show").items, [["problems", "Problems only"], ["all", "All items"]]);
  assert.deepEqual(rowOf("worse-when").items, [["high", "High values"], ["low", "Low values"]]);
  assert.ok(Object.hasOwn(NO_CONTROL.status, "options.reduce.values"));
  assert.deepEqual(newOptions("status"), { reduce: { calc: "last_not_null", fields: null, values: false }, show: "problems" });
});

test("FE-102: Show and Calculation always write their member, and Worse when removes the member for the absent value high", () => {
  let panel = fresh();
  panel = writeOption(panel, rowOf("status-show"), "all");
  assert.equal(panel.options.show, "all");
  panel = writeOption(panel, rowOf("status-show"), "problems");
  assert.equal(panel.options.show, "problems");
  panel = writeOption(panel, rowOf("reduce-calc"), "max");
  assert.equal(panel.options.reduce.calc, "max");
  panel = writeOption(panel, rowOf("worse-when"), "low");
  assert.equal(panel.fields.defaults.worse_when, "low");
  panel = writeOption(panel, rowOf("worse-when"), "high");
  assert.equal("worse_when" in panel.fields.defaults, false);
  assert.deepEqual(Object.keys(panel.options), ["reduce", "show"]);
});

test("FE-102: the list of the properties of an override has Worse when for a status panel only", () => {
  assert.ok(addableProperties("status", {}).some((p) => p.id === "worse_when"));
  for (const type of ["stat", "gauge", "table", "timeseries", "bargauge"]) assert.ok(!addableProperties(type, {}).some((p) => p.id === "worse_when"), type);
  assert.ok(allowedIn("worse_when", "status", "defaults") && allowedIn("worse_when", "status", "set"));
  assert.ok(!allowedIn("worse_when", "stat", "set"));
  assert.ok(!addableProperties("status", { worse_when: "low" }).some((p) => p.id === "worse_when"));
  assert.equal(initialValue("worse_when"), "low");
  assert.equal(checkProperty("worse_when", "high"), "");
  assert.equal(checkProperty("worse_when", "low"), "");
  assert.notEqual(checkProperty("worse_when", "up"), "");
});

test("FE-102: a change of the type to another type removes worse_when, and an override that held only worse_when leaves", () => {
  const panel = {
    type: "status", options: newOptions("status"),
    data: { query: { source: "prod", format: "table", sql: ["SELECT 1"], min_interval: null, max_data_points: null } },
    transforms: [],
    fields: { defaults: { worse_when: "low", unit: "percent" }, overrides: [{ match: { by: "query", value: "A" }, set: { worse_when: "low" } }, { match: { by: "name", value: "x" }, set: { worse_when: "high", decimals: 1 } }] },
  };
  for (const type of ["stat", "table", "gauge"]) {
    const out = changeType(panel, type);
    assert.deepEqual(out.fields.defaults, { unit: "percent" }, type);
    assert.deepEqual(out.fields.overrides, [{ match: { by: "name", value: "x" }, set: { decimals: 1 } }], type);
    assert.deepEqual(out.options, newOptions(type), type);
  }
  const same = changeType(changeType(panel, "stat"), "status");
  assert.deepEqual(same.options, newOptions("status"));
  assert.deepEqual(panel.fields.defaults, { worse_when: "low", unit: "percent" }, "the input is not changed");
});
