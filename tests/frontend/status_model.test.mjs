// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-100: the model of the status card (4.33h, 9.19j). The vectors in vectors/FE-100-status.json are written by the rule of the spec, not by the code.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { thresholdColor } from "../../web/js/colors.js";
import { MAX_STATUS_ITEMS, activeStep, badStep, buildCard, countText, limitText, lineText, rankOf } from "../../web/js/status_model.js";

const vectors = JSON.parse(readFileSync(new URL("./vectors/FE-100-status.json", import.meta.url), "utf8"));
const value = (v) => (v === "NaN" ? NaN : v === "Infinity" ? Infinity : v);

test("FE-100: the rank counts the steps from the good end, and an item with no number has the bad end rank of 1 or more", () => {
  assert.ok(vectors.rank.length === 54);
  for (const v of vectors.rank) assert.equal(rankOf(v.steps, v.index, v.worse), v.rank, JSON.stringify(v));
  assert.equal(badStep(4, "high"), 3);
  assert.equal(badStep(4, "low"), 0);
});

test("FE-100: the active step is the step of 9.16 (last step at or below the value, percent in the mode percentage)", () => {
  assert.ok(vectors.active.length >= 15);
  for (const v of vectors.active) {
    const got = activeStep(v.thresholds, value(v.value), v.min, v.max);
    assert.equal(got, v.index, JSON.stringify(v));
    // The colour of the step is the colour that colors.js gives (one rule for the colour and for the rank).
    if (got >= 0 && typeof v.value === "number") assert.equal(v.thresholds.steps[got].color, thresholdColor(v.thresholds, v.value, v.min, v.max), JSON.stringify(v));
  }
});

test("FE-100: the card has the order, the worst item, the fill and the lines of the rule", () => {
  for (const c of vectors.cards) {
    const card = buildCard(c.entries, c.show);
    assert.deepEqual([card.items, card.trouble], [c.items, c.trouble], c.why);
    assert.deepEqual(card.order.map((e) => e.name), c.order, c.why);
    assert.equal(card.worst.name, c.worst, c.why);
    assert.equal(card.fill, c.fill, c.why);
    assert.deepEqual(card.lines.map((e) => e.name), c.lines, c.why);
  }
  assert.deepEqual(buildCard([], "problems"), { items: 0, trouble: 0, order: [], worst: null, fill: null, lines: [] });
});

test("FE-100: a mapping changes the colour and never the rank", () => {
  const entry = (color) => ({ name: "m", text: "t", steps: 3, index: 1, worse: "high", color, badColor: "#F2495C" });
  const a = buildCard([entry("#FF9830")], "all");
  const b = buildCard([entry("#0000FF")], "all");
  assert.equal(a.order[0].rank, b.order[0].rank);
  assert.notEqual(a.fill, b.fill);
});

test("FE-100: the texts of the count line, of a line and of the cap", () => {
  for (const [k, m, text] of vectors.text.count) assert.equal(countText(k, m), text);
  for (const [name, text, line] of vectors.text.line) assert.equal(lineText(name, text), line);
  for (const [n, text] of vectors.text.limit) assert.equal(limitText(n), text);
  assert.equal(MAX_STATUS_ITEMS, 200);
});

test("FE-100: the sort is stable for 200 items of one rank", () => {
  const entries = Array.from({ length: 200 }, (_, i) => ({ name: `n${i}`, text: "x", steps: 2, index: 1, worse: "high", color: "#F2495C", badColor: null }));
  const card = buildCard(entries, "problems");
  assert.deepEqual(card.order.map((e) => e.name), entries.map((e) => e.name));
  assert.equal(card.trouble, 200);
});
