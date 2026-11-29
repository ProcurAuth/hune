// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-110 (9.19l, section 2): the layout of the treemap. The vectors come from the measure of the Treemap panel plugin 2.1.1 on Grafana 12.4.2.
// Each test fails on the base commit, because the module `treemap_layout.js` does not exist there.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { PAGE_PADDING, TILINGS, childOrder, layoutTreemap } from "../../web/js/treemap_layout.js";

const vectors = JSON.parse(readFileSync(new URL("./vectors/FE-110-treemap.json", import.meta.url)));

// The vectors write `slicedice`. The page writes `slice_dice`.
const tilingOf = (name) => (name === "slicedice" ? "slice_dice" : name);

// The tree of a case. A node is `{ label, value, children, names }`. The map `paths` gives the path text of each node, for the comparison.
// A group has the sum of its children in the order of the rows. A row with the size 0 is not a tile (9.19l, section 1, rule 10).
function buildTree(rows, separator) {
  const root = { label: null, value: 0, children: [], names: new Map() };
  const paths = new Map();
  const notDrawn = [];
  for (const [path, size] of rows) {
    if (size === 0) {
      notDrawn.push(path);
      continue;
    }
    const parts = path.split(separator);
    let node = root;
    node.value += size;
    for (let i = 0; i < parts.length; i++) {
      let child = node.names.get(parts[i]);
      if (child === undefined) {
        child = { label: parts[i], value: 0, children: [], names: new Map() };
        node.names.set(parts[i], child);
        node.children.push(child);
        paths.set(child, parts.slice(0, i + 1).join(separator));
      }
      child.value += size;
      node = child;
    }
  }
  return { root, paths, notDrawn };
}

// The list in the shape of the vectors: `[path, x, y, w, h, kind]`.
function listOf(entries, paths) {
  return entries.map((e) => [paths.get(e.node), e.x, e.y, e.w, e.h, e.node.children.length > 0 ? "group" : "tile"]);
}

for (const [setName, set] of Object.entries(vectors.sets)) {
  for (const c of set.cases) {
    test(`FE-110 ${setName} ${c.id}: ${c.title}`, () => {
      const { root, paths, notDrawn } = buildTree(c.rows, c.separator);
      const pad = { ...PAGE_PADDING, header: vectors.constants.group_header, rootHeader: set.root_header };
      const entries = layoutTreemap(root, c.width, c.height, tilingOf(c.tiling), pad);
      assert.deepEqual(listOf(entries, paths), c.expected);
      assert.deepEqual(notDrawn, c.not_drawn);
    });
  }
}

test("FE-110 the page paddings and the five tilings", () => {
  assert.deepEqual({ ...PAGE_PADDING }, { gap: 4, outer: 4, header: 27, rootHeader: 4 });
  assert.deepEqual([...TILINGS], ["squarify", "binary", "dice", "slice", "slice_dice"]);
  assert.equal(vectors.constants.inner_gap, PAGE_PADDING.gap);
  assert.equal(vectors.constants.outer_padding, PAGE_PADDING.outer);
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

test("FE-110 the layout refuses an input that it cannot use", () => {
  const tile = (value) => ({ value, children: [] });
  const tree = (value) => ({ value, children: [tile(value)] });
  const pad = PAGE_PADDING;
  assert.throws(() => layoutTreemap(tree(1), 100, 100, "circle", pad), /tiling/);
  assert.throws(() => layoutTreemap(tree(1), Number.NaN, 100, "squarify", pad), /width/);
  assert.throws(() => layoutTreemap(tree(1), 100, -1, "squarify", pad), /height/);
  assert.throws(() => layoutTreemap(tree(1), 100, 100, "squarify", { ...pad, gap: "4" }), /pad\.gap/);
  assert.throws(() => layoutTreemap(tree(0), 100, 100, "squarify", pad), /node value/);
  assert.throws(() => layoutTreemap(tree(Infinity), 100, 100, "squarify", pad), /node value/);
  assert.deepEqual(layoutTreemap({ value: 0, children: [] }, 100, 100, "squarify", pad), []);
});

test("FE-110 the layout does not change the tree", () => {
  const { root } = buildTree([["a/x", 3], ["a/y", 2], ["b", 4]], "/");
  const text = () => JSON.stringify(root, (k, v) => (v instanceof Map ? [...v.keys()] : v));
  const before = text();
  layoutTreemap(root, 300, 200, "binary", PAGE_PADDING);
  assert.equal(text(), before);
});

// 5,000 tiles in 3 levels: 10 groups of 10 groups of 50 tiles.
function bigTree() {
  const rows = [];
  let seed = 12345;
  for (let g = 0; g < 10; g++) {
    for (let h = 0; h < 10; h++) {
      for (let t = 0; t < 50; t++) {
        seed = (seed * 1103515245 + 12345) % 2147483648;
        rows.push([`g${g}/h${h}/t${t}`, 1 + (seed % 1000)]);
      }
    }
  }
  return buildTree(rows, "/").root;
}

for (const tiling of TILINGS) {
  test(`FE-110 time: 5,000 tiles in 3 levels, ${tiling}, 50 ms or less (best of 7 after 2 warm-ups)`, () => {
    const root = bigTree();
    let count = 0;
    for (let i = 0; i < 2; i++) count = layoutTreemap(root, 1200, 800, tiling, PAGE_PADDING).length;
    assert.equal(count, 5000 + 100 + 10);
    let best = Infinity;
    for (let i = 0; i < 7; i++) {
      const t0 = performance.now();
      layoutTreemap(root, 1200, 800, tiling, PAGE_PADDING);
      best = Math.min(best, performance.now() - t0);
    }
    console.log(`# ${tiling}: best of 7 = ${best.toFixed(2)} ms`);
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
  // The module has none of the DOM names to use in this context.
  assert.equal(typeof globalThis.document, "undefined");
  assert.equal(typeof globalThis.window, "undefined");
});
