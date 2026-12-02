// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-209 (30a.13, 32.15): the place of each pointer, each Required word of 30a.21, the order of F8, the problem count, the line of a card
// and the lines of the tooltip of Save. The functions are pure (alert/builder_model.js). The page has no validator: the items come from
// `POST /api/alerts/validate` (23.25).
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { placeOf, problemCountText, problemOrder, requiredLine, requiredWord, saveState } from "../../web/js/alert/builder_model.js";

const v = JSON.parse(readFileSync(new URL("./vectors/FE-209-problem-places.json", import.meta.url)));
const keys = (o) => Object.keys(o).sort();
const item = (pointer) => ({ pointer, code: "missing_member", message: "" });

test("FE-209 the file has its lists, and each case has its members and an expected member", () => {
  assert.deepEqual(keys(v), ["counts", "draft", "id", "lines", "order", "places", "save", "words"]);
  assert.equal(v.id, "FE-209");
  for (const c of v.places) assert.deepEqual(keys(c), ["expect", "isNew", "pointer"], JSON.stringify(c));
  for (const c of v.words) assert.deepEqual(keys(c), ["expect", "pointer"], JSON.stringify(c));
  for (const c of v.order) assert.deepEqual(keys(c), ["expect", "isNew", "items"], JSON.stringify(c));
  for (const c of [...v.counts, ...v.lines]) assert.deepEqual(keys(c), ["expect", "items"], JSON.stringify(c));
  for (const c of v.save) assert.deepEqual(keys(c), ["expect", "input"], JSON.stringify(c));
  for (const list of ["places", "words", "order", "counts", "lines", "save"]) assert.ok(v[list].length > 0, list);
});

test("FE-209 the place of each pointer, or the nearest parent that has a place (30a.13 rule 3)", () => {
  for (const c of v.places) assert.equal(placeOf(c.pointer, v.draft, { isNew: c.isNew }), c.expect, `${c.pointer} (new: ${c.isNew})`);
});

test("FE-209 each Required word of 30a.21", () => {
  for (const c of v.words) assert.equal(requiredWord(c.pointer), c.expect, c.pointer);
  // Each word of the row "Required" of 30a.21 has a case.
  const table = ["a title", "a uid", "a folder", "On or Off", "a unit", "an interval", "the condition", "None or a duration", "what no data means", "what a failed run means",
    "1 to 4 steps", "a source", "Table or Time series", "the query text", "a range", "min interval (null for 1ms)", "the max points", "a type", "an input", "a function",
    "Strict or Drop non-numeric", "a window", "the Math text", "1 to 3 levels", "a severity", "an operator", "a value", "a delay (0m for step 1)", "1 to 8 channels", "a name",
    "the member expressions"];
  for (const w of table) assert.ok(v.words.some((c) => c.expect === w), w);
});

test("FE-209 the order of F8: the order of the page, and the order of the answer inside one place (30a.13 rule 6)", () => {
  for (const c of v.order) {
    const got = problemOrder(c.items.map(item), v.draft, { isNew: c.isNew }).map((x) => x.pointer);
    assert.deepEqual(got, c.expect, JSON.stringify(c.items));
  }
  // A problem of the page keeps its own place.
  const local = { pointer: "/folder", code: "missing_member", message: "", place: "option/folder" };
  assert.equal(problemOrder([local], v.draft)[0].place, "option/folder");
});

test("FE-209 the problem count and the Required line of a card (30a.13 rule 5, 30a.21)", () => {
  for (const c of v.counts) assert.equal(problemCountText(c.items), c.expect, JSON.stringify(c.items));
  for (const c of v.lines) assert.equal(requiredLine(c.items), c.expect, JSON.stringify(c.items));
});

test("FE-209 the lines of the tooltip of Save: 3 problems at most, and the rights of the save last (30a.15)", () => {
  for (const c of v.save) assert.deepEqual(saveState(c.input), c.expect, JSON.stringify(c.input));
});
