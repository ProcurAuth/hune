// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-113 (4.35, 9.19l, section 4): the caps of the treemap. The table of the caps against the constants, the count of the rows before any value is read,
// the count of the separators before the parts are made, the stop at the first node above the cap, each message, and no cut of the data.
// Each test fails on the base commit: `treemap_model.js` does not exist there.
import test from "node:test";
import { timingTest } from "./timing.mjs";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { MAX_TREEMAP_DEPTH, MAX_TREEMAP_NODES, MAX_TREEMAP_ROWS, buildTree, rowsLimit } from "../../web/js/treemap_model.js";
import { displayNames } from "../../web/js/names.js";
import { toFields } from "./helpers.mjs";

const format = readFileSync(new URL("../../docs/02-format-and-storage.md", import.meta.url), "utf8");
const OPTIONS = { tiling: "squarify", label_field: null, size_field: null, color_field: null, group_field: null, label_fields: [], path_separator: null };

test("FE-113: the constants are the caps of 4.35", () => {
  const cell = (name) => {
    const line = format.split("\n").find((l) => l.startsWith(`| \`${name}\` |`));
    assert.ok(line, `4.35 has a row for ${name}`);
    return Number(line.split("|")[2].trim().replaceAll(",", ""));
  };
  assert.equal(cell("MAX_TREEMAP_ROWS"), MAX_TREEMAP_ROWS);
  assert.equal(cell("MAX_TREEMAP_NODES"), MAX_TREEMAP_NODES);
  assert.equal(cell("MAX_TREEMAP_DEPTH"), MAX_TREEMAP_DEPTH);
  assert.deepEqual([MAX_TREEMAP_ROWS, MAX_TREEMAP_NODES, MAX_TREEMAP_DEPTH], [5000, 10000, 8]);
});

// Fields of `n` rows whose values are never read: a read of `values` or `num` throws.
function untouched(n) {
  const trap = () => {
    throw new Error("a value was read before the cap of the rows");
  };
  const field = (name, kind) => ({ name, kind, config: {}, get values() { return trap(); }, get num() { return trap(); }, nulls: new Uint8Array(n) });
  const fields = [field("name", "text"), field("size", "number")];
  return { fields, names: ["name", "size"] };
}

test("FE-113: the rows are counted before any value is read, and above 5,000 the message has the count", () => {
  assert.equal(rowsLimit(5000), null);
  assert.equal(rowsLimit(5001), "Too many rows: 5,001. The limit is 5,000. Group the rows in the SQL.");
  const { fields, names } = untouched(5001);
  const r = buildTree(fields, names, OPTIONS, 5001);
  assert.equal(r.limit, "Too many rows: 5,001. The limit is 5,000. Group the rows in the SQL.");
  assert.equal(r.root.children.length, 0);
  assert.equal(buildTree(fields, names, OPTIONS, 1234567).limit, "Too many rows: 1,234,567. The limit is 5,000. Group the rows in the SQL.");
});

const flat = (labels, sizes, o = {}) => {
  const fields = toFields([{ name: "name", kind: "text", values: labels }, { name: "size", kind: "number", values: sizes }]);
  return buildTree(fields, displayNames(fields), { ...OPTIONS, ...o }, labels.length);
};

test("FE-113: 5,000 rows draw all their tiles and the data is never cut", () => {
  const labels = Array.from({ length: MAX_TREEMAP_ROWS }, (_, i) => `n${i}`);
  const r = flat(labels, labels.map((_, i) => i + 1));
  assert.equal(r.limit, null);
  assert.equal(r.stats.tiles, MAX_TREEMAP_ROWS);
  assert.equal(r.root.children.length, MAX_TREEMAP_ROWS);
  assert.equal(r.root.value, (MAX_TREEMAP_ROWS * (MAX_TREEMAP_ROWS + 1)) / 2);
});

test("FE-113: a path of 9 levels gives the message of the row, with the group in the count", () => {
  const nine = Array.from({ length: 9 }, (_, i) => `p${i}`).join("/");
  const eight = Array.from({ length: 8 }, (_, i) => `p${i}`).join("/");
  assert.equal(flat(["a", nine], [1, 1], { path_separator: "/" }).limit, "Row 2 has 9 levels. The limit is 8.");
  assert.equal(flat(["a", eight], [1, 1], { path_separator: "/" }).limit, null);
  // The group is a level: a group and 8 parts are 9 levels.
  const fields = toFields([{ name: "g", kind: "text", values: ["x"] }, { name: "name", kind: "text", values: [eight] }, { name: "size", kind: "number", values: [1] }]);
  const r = buildTree(fields, displayNames(fields), { ...OPTIONS, label_field: "name", group_field: "g", path_separator: "/" }, 1);
  assert.equal(r.limit, "Row 1 has 9 levels. The limit is 8.");
});

timingTest("FE-113: the separators are counted before the parts are made", () => {
  // A label of 3 million separators: the message comes at once, with the count of the levels, and no node is made.
  const label = "/".repeat(3_000_000);
  const started = performance.now();
  const r = flat([label], [1], { path_separator: "/" });
  assert.equal(r.limit, "Row 1 has 3000001 levels. The limit is 8.");
  assert.equal(r.root.children.length, 0);
  assert.ok(performance.now() - started < 500);
  // A separator of several characters is counted without overlap: `a::::b` has two separators and an empty part.
  assert.throws(() => flat(["a::::b"], [1], { path_separator: "::" }), { message: "Row 1: the label a::::b has an empty part." });
  assert.equal(flat(["a::b::c"], [1], { path_separator: "::" }).limit, null);
  assert.equal(flat(["a/b/c/d/e/f/g/h/i"], [1], { path_separator: "/" }).limit, "Row 1 has 9 levels. The limit is 8.");
});

test("FE-113: the work stops at the first node above 10,000, and the message has no count of the data", () => {
  // A row of 3 levels makes 3 nodes: 3,333 rows make 9,999 nodes. One tile more makes 10,000. A second tile makes 10,001.
  const rows = (n) => Array.from({ length: n }, (_, i) => `g${i}/h/t`);
  const exact = flat([...rows(3333), "z"], Array(3334).fill(1), { path_separator: "/" });
  assert.equal(exact.limit, null);
  assert.equal(exact.stats.tiles + exact.stats.groups, MAX_TREEMAP_NODES);
  const over = flat([...rows(3333), "z", "y"], Array(3335).fill(1), { path_separator: "/" });
  assert.equal(over.limit, "The tree has more than 10,000 tiles and groups. The limit is 10,000.");
  // The tree stops at 10,000 nodes: the node 10,001 is not made.
  let count = 0;
  const walk = (n) => {
    for (const c of n.children) {
      count += 1;
      walk(c);
    }
  };
  walk(over.root);
  assert.equal(count, MAX_TREEMAP_NODES);
});

test("FE-113: the check of the nodes and the depth never shows with an error of a row", () => {
  // The first failure in the order of the rows gives its message: a row error before the cap is an error and the cap is not reached.
  const labels = ["a", "", ...Array.from({ length: 3000 }, (_, i) => `n${i}`)];
  assert.throws(() => flat(labels, labels.map(() => 1)), { message: "Row 2 has no label in the field name." });
});
