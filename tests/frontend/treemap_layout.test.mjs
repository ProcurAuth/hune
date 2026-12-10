// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-110 (9.19l, section 2): the layout of the treemap. The vectors come from the measure of the size map of ClickHouse Dash 1.6.0 in Chrome
// (the cells, their header, the branch rule, "Others" and the form of each label). Each vector test fails on the base commit: there the
// layout had the gaps of 4 px, the header of 27 px and the tiling with the ratio phi, and no "Others".
import test from "node:test";
import { timingTest } from "./timing.mjs";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { GEOMETRY, TILINGS, childOrder, layoutNodes, layoutTreemap } from "../../web/js/treemap_layout.js";
import { groupTree, labelMode } from "../../web/js/treemap_model.js";

const vectors = JSON.parse(readFileSync(new URL("./vectors/FE-110-treemap.json", import.meta.url)));

// The tree of `buildTree` for rows [path, size] with "/" between the levels: `row` is the row of a tile, -1 for a group, and a group has
// the sum and the count of its tiles.
export function treeOf(rows) {
  const root = { name: "", path: "", value: 0, children: [], table: new Map(), row: -1 };
  rows.forEach(([path, size], row) => {
    if (!(size > 0)) return;
    const parts = path.split("/");
    let at = root;
    for (let i = 0; i < parts.length; i++) {
      let c = at.table.get(parts[i]);
      if (!c) {
        c = { name: parts[i], path: parts.slice(0, i + 1).join("/"), value: 0, children: [], table: new Map(), row: i === parts.length - 1 ? row : -1 };
        at.table.set(parts[i], c);
        at.children.push(c);
      }
      at = c;
    }
    at.value = size;
  });
  const total = (n) => {
    if (n.row >= 0) return ((n.tiles = 1), n.value);
    let s = 0;
    let t = 0;
    for (const c of n.children) {
      s += total(c);
      t += c.tiles;
    }
    n.tiles = t;
    return (n.value = s);
  };
  total(root);
  return root;
}

const two = (v) => Number(v.toFixed(2));
const listOf = (cells) => cells.map((e) => {
  const m = labelMode(e);
  return [e.node.path, two(e.x), two(e.y), two(e.w), two(e.h), e.node.kind, e.depth, e.header, e.branch, m.mode, m.meta, m.sliver];
});

test("FE-110 the vectors cover the cases of the measure", () => {
  assert.equal(vectors.cases.length, 24);
  const kinds = new Set(vectors.cases.flatMap((c) => c.expected.map((r) => r[5])));
  assert.deepEqual([...kinds].sort(), ["group", "other", "tile"]);
  const labels = new Set(vectors.cases.flatMap((c) => c.expected.map((r) => r[9])));
  for (const m of ["full", "compact", "tiny", "vertical", "hidden", "other-compact", "other-inline"]) assert.ok(labels.has(m), m);
});

for (const c of vectors.cases) {
  test(`FE-110 ClickHouse Dash ${c.id}: ${c.title}`, () => {
    const cells = layoutTreemap(groupTree(treeOf(c.rows)), c.width, c.height, "squarify");
    assert.deepEqual(listOf(cells), c.expected);
  });
}

test("FE-110 the geometry of ClickHouse Dash and the five tilings", () => {
  assert.deepEqual({ ...GEOMETRY }, {
    gap: 2, gapShare: 0.04, header: 26, headerRoom: 30, inset: 2, maxDepth: 5, branchWidth: 80, narrowWidth: 36, narrowHeight: 160, branchHeight: 84,
    otherInlineHeight: 26, otherStackedHeight: 34, otherInlineWidth: 180, minRegular: 30,
  });
  assert.deepEqual([...TILINGS], ["squarify", "binary", "dice", "slice", "slice_dice"]);
});

test("FE-110 the child order: largest first, equal values keep the row order", () => {
  const a = { value: 5, children: [] };
  const b = { value: 9, children: [] };
  const c = { value: 5, children: [] };
  const d = { value: 7, children: [] };
  const input = [a, b, c, d];
  assert.deepEqual(childOrder(input), [b, d, a, c]);
  assert.deepEqual(input, [a, b, c, d]);
});

const leaf = (value) => ({ value, kind: "tile", children: [] });
const area = (cells) => cells.reduce((s, r) => s + r.width * r.height, 0);

test("FE-110 dice, slice, slice_dice and binary fill the area in proportion to the values, in the order of the list", () => {
  const nodes = [leaf(50), leaf(30), leaf(15), leaf(5)];
  const dice = layoutNodes(nodes, 10, 20, 200, 100, "dice");
  assert.deepEqual(dice.map((r) => [r.x, r.y, r.width, r.height]), [[10, 20, 100, 100], [110, 20, 60, 100], [170, 20, 30, 100], [200, 20, 10, 100]]);
  const slice = layoutNodes(nodes, 0, 0, 100, 200, "slice");
  assert.deepEqual(slice.map((r) => [r.x, r.y, r.width, r.height]), [[0, 0, 100, 100], [0, 100, 100, 60], [0, 160, 100, 30], [0, 190, 100, 10]]);
  // slice_dice: the children of a node of even depth go side by side, of an odd depth one below the other.
  assert.deepEqual(layoutNodes(nodes, 0, 0, 200, 100, "slice_dice", 0).map((r) => r.height), [100, 100, 100, 100]);
  assert.deepEqual(layoutNodes(nodes, 0, 0, 200, 100, "slice_dice", 1).map((r) => r.width), [200, 200, 200, 200]);
  // binary: 50 | 50 on the long side, then 30 | 20 (15 + 5) on the long side of the right half, then 15 | 5.
  const bin = layoutNodes(nodes, 0, 0, 200, 100, "binary");
  assert.deepEqual(bin.map((r) => r.node.value), [50, 30, 15, 5]);
  assert.deepEqual(bin.map((r) => [r.x, r.y, r.width, r.height]), [[0, 0, 100, 100], [100, 0, 100, 60], [100, 60, 75, 40], [175, 60, 25, 40]]);
  for (const t of TILINGS) {
    const cells = layoutNodes(nodes, 0, 0, 300, 120, t, 0);
    assert.ok(Math.abs(area(cells) - 300 * 120) < 1e-6, t);
    for (const r of cells) assert.ok(Math.abs(r.width * r.height - (r.node.value / 100) * 300 * 120) < 1e-6, `${t} ${r.node.value}`);
  }
});

test("FE-110 Others is a strip at the bottom with every tiling, at least as high as its label and never higher than the area less 30 px", () => {
  const nodes = [leaf(60), leaf(39), { value: 1, kind: "other", children: [] }];
  for (const t of TILINGS) {
    const cells = layoutNodes(nodes, 0, 0, 400, 300, t, 0);
    const other = cells.find((r) => r.node.kind === "other");
    assert.deepEqual([other.x, other.width, other.y + other.height], [0, 400, 300], t);
    assert.equal(other.height, GEOMETRY.otherInlineHeight, `${t}: the readable height of a wide strip`);
    assert.ok(cells.filter((r) => r.node.kind !== "other").every((r) => r.y + r.height <= other.y + 1e-9), t);
  }
  assert.equal(layoutNodes(nodes, 0, 0, 150, 300, "squarify").find((r) => r.node.kind === "other").height, GEOMETRY.otherStackedHeight, "a narrow strip has two lines");
  assert.equal(layoutNodes(nodes, 0, 0, 400, 40, "squarify").find((r) => r.node.kind === "other").height, 10, "the strip leaves 30 px to the other cells");
});

test("FE-110 the layout refuses an input that it cannot use", () => {
  const tree = (value) => ({ value, kind: "group", children: [leaf(value)] });
  assert.throws(() => layoutTreemap(tree(1), 100, 100, "circle"), /tiling/);
  assert.throws(() => layoutTreemap(tree(1), Number.NaN, 100, "squarify"), /width/);
  assert.throws(() => layoutTreemap(tree(1), 100, -1, "squarify"), /height/);
  assert.throws(() => layoutTreemap(tree(Infinity), 100, 100, "squarify"), /node value/);
  assert.throws(() => layoutTreemap(tree(-1), 100, 100, "squarify"), /node value/);
  assert.deepEqual(layoutTreemap({ value: 0, kind: "group", children: [] }, 100, 100, "squarify"), []);
});

test("FE-110 the layout and the groups do not change the tree", () => {
  const root = treeOf([["a/x", 3], ["a/y", 2], ["b", 4], ["c", 0.01]]);
  const text = () => JSON.stringify(root, (k, v) => (v instanceof Map ? [...v.keys()] : v));
  const before = text();
  layoutTreemap(groupTree(root), 300, 200, "binary");
  assert.equal(text(), before);
});

// 5,000 tiles in 3 levels: 10 groups of 10 groups of 50 tiles.
function bigRows() {
  const rows = [];
  let seed = 12345;
  for (let g = 0; g < 10; g++) for (let h = 0; h < 10; h++) for (let t = 0; t < 50; t++) {
    seed = (seed * 1103515245 + 12345) % 2147483648;
    rows.push([`g${g}/h${h}/t${t}`, 1 + (seed % 1000)]);
  }
  return rows;
}

test("FE-110 the cells stay few: each cell holds 1 % of the total, so a tree of 5,000 tiles gives at most 100 cells for each level", () => {
  const view = groupTree(treeOf(bigRows()));
  for (const tiling of TILINGS) {
    const cells = layoutTreemap(view, 1200, 800, tiling);
    const perDepth = new Map();
    for (const r of cells) if (r.node.kind !== "other") perDepth.set(r.depth, (perDepth.get(r.depth) || 0) + 1);
    assert.ok([...perDepth.values()].every((n) => n <= 100), `${tiling}: ${[...perDepth]}`);
    assert.ok(cells.length <= 1000, `${tiling}: ${cells.length}`);
  }
});

for (const tiling of TILINGS) {
  timingTest(`FE-110 time: the groups and the layout of 5,000 tiles in 3 levels, ${tiling}, 50 ms or less (best of 7 after 2 warm-ups)`, () => {
    const root = treeOf(bigRows());
    const run = () => layoutTreemap(groupTree(root), 1200, 800, tiling).length;
    for (let i = 0; i < 2; i++) run();
    let best = Infinity;
    for (let i = 0; i < 7; i++) {
      const t0 = performance.now();
      run();
      best = Math.min(best, performance.now() - t0);
    }
    assert.ok(best <= 50, `best of 7 was ${best} ms`);
  });
}

test("FE-110 the module has no DOM access", () => {
  const src = readFileSync(new URL("../../web/js/treemap_layout.js", import.meta.url), "utf8");
  const code = src.replace(/^\s*\/\/.*$/gm, "");
  for (const word of ["document", "window", "globalThis", "self", "navigator", "localStorage", "requestAnimationFrame", "canvas", "RegExp", "eval", "innerHTML"]) {
    assert.equal(new RegExp(`\\b${word}\\b`).test(code), false, word);
  }
  assert.equal(/^import\s/m.test(code), false, "the module has no import");
  assert.equal(/new Function|setInterval|setTimeout/.test(code), false);
  assert.equal(typeof globalThis.document, "undefined");
  assert.equal(typeof globalThis.window, "undefined");
});
