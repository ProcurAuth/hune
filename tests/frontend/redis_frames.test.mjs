// SPDX-License-Identifier: MIT OR Apache-2.0
// The frames of a Redis source (7.88) in the panels of the page. The page restricts no panel type by the kind of the source, so these
// tests read frames of the shape that the server gives, with the code of the page and no change for the kind. The last test reads the
// kind lists of the editor.
import test from "node:test";
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { baseDisplayNames, displayNames } from "../../web/js/names.js";
import { computeFieldConfig } from "../../web/js/fields.js";
import { reduceItems } from "../../web/js/panels/items.js";
import { framesToFields } from "../../web/js/frame.js";
import { toFields } from "./helpers.mjs";

// The frame of `scan` with the columns of 7.85: the type names are `text`, `number` and `base64`, and the kinds are `text` and `number`.
const SCAN = [
  { name: "key", type: "text", kind: "text", values: ["rpc:ban:a", "rpc:ban:b", "rpc:ban:c"] },
  { name: "ttl_ms", type: "number", kind: "number", values: [59000, -1, null] },
  { name: "value", type: "base64", kind: "text", values: ["AAEC", "", null] },
  { name: "ok", type: "bool", kind: "bool", values: [true, false, null] },
];

test("a frame of a Redis source gives the kinds of its type names: time, number, bool, text and base64 (7.88)", () => {
  const cols = [{ name: "time", type: "time", kind: "time", values: [1794211200.125, 1794211201, null] }, ...SCAN];
  const fields = toFields(cols);
  assert.deepEqual(fields.map((f) => f.kind), ["time", "text", "number", "text", "bool"]);
  assert.deepEqual(Array.from(fields[0].values.slice(0, 2)), [1794211200125, 1794211201000]);
  assert.equal(fields[2].nulls[2], 1);
  assert.equal(fields[3].values[0], "AAEC", "a base64 text is a text: the page never decodes it");
});

test("a number column with the texts nan, inf and -inf reads as NaN and the infinities, and a stat reads a score (7.88)", () => {
  const frame = {
    columns: [{ name: "score", type: "number", kind: "number" }],
    values: [[1.5, "nan", "inf", "-inf", null]],
  };
  const [score] = framesToFields(frame);
  assert.equal(score.values[0], 1.5);
  assert.ok(Number.isNaN(score.values[1]));
  assert.deepEqual([score.values[2], score.values[3]], [Infinity, -Infinity]);
  assert.equal(score.nulls[4], 1);
  const fields = computeFieldConfig([score], { defaults: {}, overrides: [] }, "stat").fields;
  const base = { fields, names: displayNames(fields), baseNames: baseDisplayNames(fields), zone: "utc" };
  const items = reduceItems(base, { calc: "first", fields: "/^score$/", values: false });
  assert.equal(items.length, 1);
  assert.equal(items[0].text, "1.50");
});

test("the panel editor names the kind redis in the source picker, and the annotation form says Redis in its hint", () => {
  // The source picker of the panel editor is in the query area (30a.1 rule 2).
  const panel = readFileSync(new URL("../../web/js/editor/query_area.js", import.meta.url), "utf8");
  assert.match(panel, /SOURCE_KINDS = \{[^}]*redis: "Redis"[^}]*\}/);
  const annotations = readFileSync(new URL("../../web/js/editor/forms/annotations.js", import.meta.url), "utf8");
  assert.match(annotations, /ANNOTATION_KINDS = \[[^\]]*"redis"[^\]]*\]/);
  assert.match(annotations, /hint: "A ClickHouse, PostgreSQL, MongoDB, Kafka, Prometheus, MySQL or Redis source\."/);
  const sql = readFileSync(new URL("../../web/js/editor/sql_editor.js", import.meta.url), "utf8");
  assert.match(sql, /d === "redis"\) return "json"/);
});
