// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-114 (9.19l, section 2, rule 14): the time of the tree, the groups of "Others" and the layout of 5,000 rows is 50 ms or less on the main thread
// (the best of 7 runs after 2 warm-ups). Each test fails on the base commit: `treemap_model.js` does not exist there. The static rules of the module (no `innerHTML`, `eval`,
// `new Function`, `setInterval`, no regular expression built from data) are in `panels_native_rules.test.mjs`, which lists `treemap_model.js` and
// `panels/treemap.js`.
import test from "node:test";
import { timingTest } from "./timing.mjs";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { layoutTreemap } from "../../web/js/treemap_layout.js";
import { MAX_TREEMAP_ROWS, buildTree, groupTree } from "../../web/js/treemap_model.js";
import { displayNames } from "../../web/js/names.js";
import { toFields } from "./helpers.mjs";

// A fixed sequence, so that a run is the same on each host.
function sizes(n, seed) {
  let s = seed;
  return Array.from({ length: n }, () => {
    s = (s * 1103515245 + 12345) & 0x7fffffff;
    return 1 + ((s >> 8) % 1000);
  });
}

function frame(n, groups) {
  const label = Array.from({ length: n }, (_, i) => (groups ? `g${i % groups}/n${i}` : `n${i}`));
  const fields = toFields([{ name: "name", kind: "text", values: label }, { name: "size", kind: "number", values: sizes(n, 12345) }]);
  return { fields, names: displayNames(fields) };
}

function best(run) {
  for (let i = 0; i < 2; i++) run();
  let low = Infinity;
  for (let i = 0; i < 7; i++) {
    const t = performance.now();
    run();
    low = Math.min(low, performance.now() - t);
  }
  return low;
}

for (const [name, groups, sep] of [["flat", 0, null], ["in 50 groups", 50, "/"]]) {
  for (const tiling of ["squarify", "binary", "slice_dice"]) {
    timingTest(`FE-114 time: ${MAX_TREEMAP_ROWS} rows ${name}, ${tiling}, 50 ms or less (best of 7 after 2 warm-ups)`, () => {
      const { fields, names } = frame(MAX_TREEMAP_ROWS, groups);
      const o = { tiling, label_field: null, size_field: null, color_field: null, group_field: null, label_fields: [], path_separator: sep };
      const ms = best(() => {
        const built = buildTree(fields, names, o, MAX_TREEMAP_ROWS);
        assert.equal(built.stats.tiles, MAX_TREEMAP_ROWS);
        // Each cell holds 1 % of the total or is an "Others": the page draws a few cells, not 5,000.
        const cells = layoutTreemap(groupTree(built.root), 1400, 900, tiling);
        assert.ok(cells.length > 0 && cells.length <= 1000, String(cells.length));
      });
      assert.ok(ms <= 50, `${ms.toFixed(1)} ms`);
    });
  }
}

test("FE-114: the modules of the treemap have no call of the forbidden functions", () => {
  for (const file of ["treemap_model.js", "treemap_layout.js", "panels/treemap.js"]) {
    const text = readFileSync(new URL(`../../web/js/${file}`, import.meta.url), "utf8").replace(/\/\/.*$/gm, "").replace(/\/\*[\s\S]*?\*\//g, "");
    for (const bad of ["innerHTML", "outerHTML", "insertAdjacentHTML", "eval(", "new Function", "setInterval", "new RegExp"]) assert.equal(text.includes(bad), false, `${file}: ${bad}`);
  }
});
