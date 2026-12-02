// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-209 (30a.13, 32.15): the place of each pointer, each Required word of 30a.21, the order of F8, the problem count, the lines of a card
// and the lines of the tooltip of Save. The functions are pure and live in alert/model.js (32.15 rule 1). The page has no validator: the items
// come from `POST /api/alerts/validate` (23.25).
import test from "node:test";
import assert from "node:assert/strict";
import { readVectors, runVectors } from "./alert_vectors.mjs";

const file = readVectors("FE-209-alert-problem-places.json");

test("FE-209 the places of the problems, the Required words, F8, the lines of a card and Save (30a.13, 30a.15)", () => {
  const ran = runVectors(file);
  for (const fn of ["placeOf", "parentPlace", "cardOf", "groupOf", "pointerParts", "requiredWord", "isRequired", "problemOrder", "problemCountText", "requiredLine", "errorLine", "saveState"]) {
    assert.ok(ran.has(fn), `${fn} has no case`);
  }
});

test("FE-209 each Required word of 30a.21 has a case", () => {
  const table = ["a title", "a uid", "a folder", "On or Off", "a unit", "an interval", "the condition", "None or a duration", "what no data means", "what a failed run means",
    "1 to 4 steps", "a source", "Table or Time series", "the query text", "a range", "min interval (null for 1ms)", "the max points", "a type", "an input", "a function",
    "Strict or Drop non-numeric", "a window", "the Math text", "1 to 3 levels", "a severity", "an operator", "a value", "a delay (0m for step 1)", "1 to 8 channels", "a name",
    "the member expressions"];
  const words = file.cases.filter((c) => c.fn === "requiredWord").map((c) => c.expect);
  for (const w of table) assert.ok(words.includes(w), w);
});

test("FE-209 the tooltip of Save: 3 problems at most, and the rights of the save on the last line (30a.15)", () => {
  for (const c of file.cases.filter((x) => x.fn === "saveState")) {
    const { lines } = c.expect;
    assert.ok(lines.length >= 2 && lines.length <= 5, c.id);
    assert.match(lines[lines.length - 1], /^The save needs: alert\.write on the group /, c.id);
  }
});
