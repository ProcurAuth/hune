// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-104: the cap of the status panel (4.35, 9.19j): the table of the specification and the constant of the page agree, and the page counts the fields
// before it reduces any of them.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { MAX_STATUS_ITEMS, limitText } from "../../web/js/status_model.js";

const spec = readFileSync(new URL("../../docs/02-format-and-storage.md", import.meta.url), "utf8");

test("FE-104: the table of 4.35 and the constant of the page give the same cap", () => {
  const row = spec.split("\n").find((l) => l.startsWith("| `MAX_STATUS_ITEMS` |"));
  assert.ok(row, "the row of 4.35");
  assert.equal(Number(row.split("|")[2].replace(/[,\s]/g, "")), MAX_STATUS_ITEMS);
  assert.equal(limitText(MAX_STATUS_ITEMS + 1), "Too many items: 201. The limit is 200.");
});

test("FE-104: the panel counts the fields before any reduction", () => {
  const src = readFileSync(new URL("../../web/js/panels/status.js", import.meta.url), "utf8");
  const at = src.indexOf("kept.length > MAX_STATUS_ITEMS");
  assert.ok(at > 0);
  assert.ok(src.indexOf("reduceItems(") > at, "the cap comes before the call that reduces");
});
