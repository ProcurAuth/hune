// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-04: display names (9.13).
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { baseDisplayNames, displayNames, interpolateDisplayName } from "../../web/js/names.js";

const v = JSON.parse(readFileSync(new URL("./vectors/FE-04-names.json", import.meta.url)));

test("FE-04 display names of the table of 9.13 and edge cases", () => {
  for (const c of v.cases) {
    const names = c.base ? baseDisplayNames(c.fields) : displayNames(c.fields, c.options);
    assert.deepEqual(names, c.base || c.expect, c.name);
    if (c.base) assert.deepEqual(displayNames(c.fields, c.options), c.expect, c.name);
  }
});

test("FE-04 a label template reads only the own labels of the field", () => {
  // A name of Object.prototype is no label: the field lacks it, so the text is empty.
  const field = { name: "Value", kind: "number", labels: { a: "1" }, config: {} };
  for (const key of ["constructor", "toString", "__proto__", "hasOwnProperty", "valueOf"]) {
    assert.equal(interpolateDisplayName(`[\${__field.labels.${key}}]`, field, "b"), "[]", key);
    assert.equal(interpolateDisplayName(`([[__field.labels.${key}]])`, field, "b"), "()", key);
  }
  assert.equal(interpolateDisplayName("${__field.labels.a}", field, "b"), "1");
  // A label named __proto__ or constructor is an own label: the template and the base name read it.
  const labels = Object.create(null);
  labels.__proto__ = "p";
  const own = { name: "Value", kind: "number", labels, config: {} };
  assert.equal(interpolateDisplayName("${__field.labels.__proto__}", own, "b"), "p");
  assert.deepEqual(baseDisplayNames([own]), ["p"]);
  const spread = { name: "Value", kind: "number", labels: { ...labels, constructor: "c" }, config: {} };
  assert.equal(interpolateDisplayName("${__field.labels.__proto__} ${__field.labels.constructor}", spread, "b"), "p c");
  assert.deepEqual(baseDisplayNames([spread]), ['{__proto__="p", constructor="c"}']);
});
