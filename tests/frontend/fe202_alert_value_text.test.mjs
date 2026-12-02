// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-202: the value text of an alert message (9.15, 28.11). The Rust copy of hune-core reads the same file
// (crates/hune-core/tests/units_vectors.rs) and runs the lists `cases` and `message`. The list `message` holds the rules
// of a message that `formatNumber` does not apply (28.11, rules 1 and 5), so this test runs the list `cases` only.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { formatNumber, joinParts } from "../../web/js/units.js";

const v = JSON.parse(readFileSync(new URL("./vectors/FE-202-alert-value-text.json", import.meta.url)));

test("FE-202 the file has the lists cases and message, and each item has unit, v and expect", () => {
  assert.deepEqual(Object.keys(v).sort(), ["cases", "id", "message"]);
  assert.equal(v.id, "FE-202");
  assert.ok(v.cases.length > 0 && v.message.length > 0);
  for (const item of [...v.cases, ...v.message]) {
    assert.deepEqual(Object.keys(item).sort(), ["expect", "unit", "v"], JSON.stringify(item));
    assert.equal(typeof item.v, "number");
  }
});

test("FE-202 the list cases through formatNumber with no decimals", () => {
  for (const c of v.cases) assert.equal(joinParts(formatNumber(c.v, c.unit)), c.expect, `${c.unit} ${c.v}`);
});
