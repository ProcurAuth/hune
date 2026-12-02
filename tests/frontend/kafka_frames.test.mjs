// SPDX-License-Identifier: MIT OR Apache-2.0
// The frames of a Kafka source (7.16f, 7.41, 7.43) in the panels of the page. The page restricts no panel type by the kind of the
// source, so these tests read frames of the shape that the server gives, with the code of the page and no change for the kind.
import test from "node:test";
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { baseDisplayNames, displayNames } from "../../web/js/names.js";
import { computeFieldConfig } from "../../web/js/fields.js";
import { reduceItems } from "../../web/js/panels/items.js";
import { buildLogs } from "../../web/js/panels/logs.js";
import { toFields } from "./helpers.mjs";

// The frame of `messages` with the six base columns in the default order (7.41): the value comes before the key.
const MESSAGES = [
  { name: "time", type: "timestamp", kind: "time", values: [1794211200.125, 1794211201, null] },
  { name: "partition", type: "int32", kind: "number", values: [0, 1, 1] },
  { name: "offset", type: "int64", kind: "number_text", values: ["9007199254740993", "12", "13"] },
  { name: "value", type: "text", kind: "text", values: ["ERROR disk full", "started", null] },
  { name: "key", type: "text", kind: "text", values: ["eu-1", null, "eu-2"] },
  { name: "headers", type: "headers", kind: "text", values: ['[["type","order"]]', "[]", "[]"] },
];

test("a logs panel reads a messages frame: the time column, the value as the body, the other columns as details (7.16e, 7.41)", () => {
  const model = buildLogs(toFields(MESSAGES), { order: "oldest_first", show_time: false });
  assert.equal(model.error, undefined);
  assert.equal(model.bodyField.name, "value");
  assert.equal(model.timeField.name, "time");
  // The row with no time comes last. A null value is an empty line.
  assert.deepEqual(model.lines.map((l) => [l.row, l.body, l.level]), [[0, "ERROR disk full", "error"], [1, "started", "unknown"], [2, "", "unknown"]]);
});

test("a logs panel with the columns key before value reads the key as the body, as the order of the columns says", () => {
  const swapped = [MESSAGES[0], MESSAGES[4], MESSAGES[3]];
  assert.equal(buildLogs(toFields(swapped), {}).bodyField.name, "key");
});

test("a messages frame with a field of the type double gives a number series for a time series panel", () => {
  const cols = [MESSAGES[0], { name: "amount", type: "double", kind: "number", values: [1.5, 2, null] }];
  const fields = toFields(cols);
  assert.deepEqual(fields.map((f) => f.kind), ["time", "number"]);
  assert.deepEqual(Array.from(fields[0].values.slice(0, 2)), [1794211200125, 1794211201000]);
  assert.equal(fields[1].nulls[2], 1);
});

test("a stat panel reads the number_text column lag of a lag frame with the exact text of the digits (7.43)", () => {
  const frame = [
    { name: "group", type: "text", kind: "text", values: ["billing"] },
    { name: "lag", type: "int64", kind: "number_text", values: ["9007199254740993"] },
    { name: "partitions", type: "int32", kind: "number", values: [3] },
    { name: "uncommitted", type: "int32", kind: "number", values: [0] },
  ];
  const fields = computeFieldConfig(toFields(frame), { defaults: {}, overrides: [] }, "stat").fields;
  const base = { fields, names: displayNames(fields), baseNames: baseDisplayNames(fields), zone: "utc" };
  const items = reduceItems(base, { calc: "last_not_null", fields: "/^lag$/", values: false });
  assert.equal(items.length, 1);
  assert.equal(items[0].name.endsWith("lag"), true);
  assert.equal(items[0].text, "9007199254740993", "the text is exact: a double would give ...992");
});

test("a lag that is null (no committed offset) and a negative lag read as a value or as no value", () => {
  const frame = [{ name: "lag", type: "int64", kind: "number_text", values: [null, "-4"] }];
  const fields = computeFieldConfig(toFields(frame), { defaults: {}, overrides: [] }, "stat").fields;
  const base = { fields, names: displayNames(fields), baseNames: baseDisplayNames(fields), zone: "utc" };
  const items = reduceItems(base, { calc: "last_not_null", fields: null, values: true });
  assert.deepEqual(items.map((i) => i.text), ["", "-4"]);
});

test("the panel editor names the kind kafka in the source picker, and the annotation form says Kafka in its hint", () => {
  // The source picker of the panel editor is in the query area (30a.1 rule 2).
  const panel = readFileSync(new URL("../../web/js/editor/query_area.js", import.meta.url), "utf8");
  assert.match(panel, /SOURCE_KINDS = \{[^}]*kafka: "Kafka"[^}]*\}/);
  const annotations = readFileSync(new URL("../../web/js/editor/forms/annotations.js", import.meta.url), "utf8");
  // The hint lists each kind that an annotation can use (10.3b).
  assert.match(annotations, /hint: "A ClickHouse, PostgreSQL, MongoDB, Kafka, Prometheus, MySQL or Redis source\."/);
});
