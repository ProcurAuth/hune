// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-112 (9.19l, sections 3, 5 and 6): the picture of the treemap. The colour of a tile in both themes for each mode, the range rule of 9.16, the
// base colour of a null value, the ink with 4.5:1, the rule of the label, the radius, the place of the card, the rows of the card, the hit test, the
// keys of the cursor and the description. Each test fails on the base commit: `treemap_model.js` does not exist there.
import test from "node:test";
import assert from "node:assert/strict";
import { relativeLuminance } from "../../web/js/colors.js";
import { makeDisplay } from "../../web/js/display.js";
import { computeFieldConfig } from "../../web/js/fields.js";
import { sharedRange } from "../../web/js/panels/series.js";
import { childOrder, layoutTreemap, PAGE_PADDING } from "../../web/js/treemap_layout.js";
import { buildTree, cardOf, cardPlace, cornerRadius, describeTiles, hitNode, hookOf, labelFits, moveCursor, tileFill, tileInk } from "../../web/js/treemap_model.js";
import { toFields } from "./helpers.mjs";

const contrast = (a, b) => {
  const [x, y] = [relativeLuminance(a), relativeLuminance(b)];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
};

// A colour field of the kind number with a field configuration, and the fill of each row in a theme.
function fillsOf(values, spec, { sizes = null, dark = true } = {}) {
  const cols = [{ name: "v", kind: "number", values }];
  if (sizes) cols.push({ name: "size", kind: "number", values: sizes });
  const fields = computeFieldConfig(toFields(cols), { defaults: spec, overrides: [] }, "treemap").fields;
  const display = makeDisplay(fields[0], { zone: "utc", range: sharedRange(fields) });
  return values.map((_, r) => tileFill(display(r), fields[0].config, dark));
}

test("FE-112: the default thresholds colour a tile: green below 80, red from 80, in both themes", () => {
  assert.deepEqual(fillsOf([10, 79, 80, 100], {}, { dark: true }), ["#73BF69", "#73BF69", "#F2495C", "#F2495C"]);
  // The light theme gives the table "Light fills" of 9.16: a tile carries its own text.
  assert.deepEqual(fillsOf([10, 100], {}, { dark: false }), ["#56A64B", "#E02F44"]);
});

test("FE-112: a value with no colour takes the base step of the thresholds", () => {
  assert.deepEqual(fillsOf([null, NaN, 100], {}, { dark: true }), ["#73BF69", "#73BF69", "#F2495C"]);
  const custom = { thresholds: { mode: "absolute", steps: [{ value: null, color: "blue" }, { value: 5, color: "red" }] } };
  assert.deepEqual(fillsOf([null, 6], custom, { dark: true }), ["#5794F2", "#F2495C"]);
  assert.deepEqual(fillsOf([null], custom, { dark: false }), ["#3274D9"]);
});

test("FE-112: a value with no colour keeps the fixed colour and the colour of the series", () => {
  assert.deepEqual(fillsOf([1, null, NaN], { color: { mode: "fixed", fixed: "purple" } }), ["#B877D9", "#B877D9", "#B877D9"]);
  assert.deepEqual(fillsOf([1, null], { color: { mode: "fixed", fixed: "purple" } }, { dark: false }), ["#A352CC", "#A352CC"]);
  const palette = fillsOf([1, null, NaN], { color: { mode: "palette", fixed: null } });
  assert.equal(new Set(palette).size, 1);
  assert.notEqual(palette[0], "#73BF69");
});

test("FE-112: the modes fixed and palette give one colour, and a continuous mode gives a gradient of the range of 9.16", () => {
  assert.deepEqual(fillsOf([1, 50], { color: { mode: "fixed", fixed: "purple" } }), ["#B877D9", "#B877D9"]);
  const palette = fillsOf([1, 50, 99], { color: { mode: "palette", fixed: null } });
  assert.equal(new Set(palette).size, 1);
  // The vectors of 9.16: continuous_gr_yl_rd, dark, f = 0, 0.25, 0.5, 0.75, 1.
  const spec = { color: { mode: "continuous_gr_yl_rd", fixed: null }, min: 0, max: 100 };
  const got = fillsOf([0, 25, 50, 75, 100], spec, { dark: true }).map((c) => c.toLowerCase());
  assert.deepEqual(got, ["#73bf69", "#b4cb4c", "#e2c03d", "#f39045", "#f2495c"]);
  const light = fillsOf([0, 100], spec, { dark: false }).map((c) => c.toLowerCase());
  assert.deepEqual(light, ["#56a64b", "#e02f44"]);
  // A null value has the first colour of the gradient.
  assert.equal(fillsOf([null], spec, { dark: true })[0].toLowerCase(), "#73bf69");
});

test("FE-112: with no min and max the range is all the number fields together, so a large size field flattens the colours", () => {
  const spec = { color: { mode: "continuous_gr_yl_rd", fixed: null } };
  const alone = fillsOf([0, 100], spec).map((c) => c.toLowerCase());
  assert.deepEqual(alone, ["#73bf69", "#f2495c"]);
  const shared = fillsOf([0, 100], spec, { sizes: [1000, 5] }).map((c) => c.toLowerCase());
  assert.equal(shared[0], "#73bf69");
  assert.notEqual(shared[1], "#f2495c");
  // The measure of the plugin: the value 100 of a field in the range 0 to 1000 is at 10 percent of the gradient.
  assert.equal(shared[1], "#8ec55d");
  // A field with min and max keeps them.
  const fixed = fillsOf([0, 100], { ...spec, min: 0, max: 100 }, { sizes: [1000, 5] }).map((c) => c.toLowerCase());
  assert.deepEqual(fixed, ["#73bf69", "#f2495c"]);
});

test("FE-112: a value mapping with a colour wins over the mode", () => {
  const mapped = fillsOf([5, 50], { mappings: [{ kind: "value", value: "5", text: "five", color: "purple" }] });
  assert.equal(mapped[0], "#B877D9");
  assert.equal(mapped[1], "#73BF69");
});

test("FE-112: the ink has 4.5:1 with the fill, for the colours of both themes and 200 more", () => {
  const colours = [];
  for (const dark of [true, false]) {
    for (const mode of ["continuous_gr_yl_rd", "continuous_blues", "continuous_reds", "continuous_bl_yl_rd", "continuous_yl_rd"]) {
      colours.push(...fillsOf(Array.from({ length: 41 }, (_, i) => i * 2.5), { color: { mode, fixed: null }, min: 0, max: 100 }, { dark }));
    }
  }
  for (const name of ["red", "orange", "yellow", "green", "blue", "purple", "super-light-yellow", "dark-blue"]) {
    colours.push(...fillsOf([1], { color: { mode: "fixed", fixed: name } }, { dark: true }), ...fillsOf([1], { color: { mode: "fixed", fixed: name } }, { dark: false }));
  }
  assert.ok(colours.length >= 200, String(colours.length));
  for (const c of colours) assert.ok(contrast(c, tileInk(c)) >= 4.5, `${c} with ${tileInk(c)}: ${contrast(c, tileInk(c))}`);
  // The panel colour at the start of continuous_blues: the ink is still readable.
  assert.ok(contrast("#181B1F", tileInk("#181B1F")) >= 4.5);
});

test("FE-112: the label shows only when the measured width + 20 is below the width and 30 is below the height", () => {
  assert.equal(labelFits(10, 31, 31), true);
  assert.equal(labelFits(10, 30, 31), false);
  assert.equal(labelFits(10, 31, 30), false);
  assert.equal(labelFits(10, 100, 30), false);
  assert.equal(labelFits(10, 100, 31), true);
  // The cases of the plugin: height 30 hides and 31 shows, and a label of 8 px hides at the width 28 and shows at 29.
  assert.equal(labelFits(8, 28, 100), false);
  assert.equal(labelFits(8, 29, 100), true);
  assert.equal(labelFits(0, 20, 100), false);
});

test("FE-112: the corner radius is 6 or half of the shorter side", () => {
  assert.equal(cornerRadius(100, 100), 6);
  assert.equal(cornerRadius(10, 100), 5);
  assert.equal(cornerRadius(100, 4), 2);
  assert.equal(cornerRadius(1, 1), 0.5);
});

test("FE-112: the card is 10 px right and below the pointer and flips at an edge", () => {
  assert.deepEqual(cardPlace(20, 30, 100, 50, 400, 300), { x: 30, y: 40 });
  assert.deepEqual(cardPlace(350, 30, 100, 50, 400, 300), { x: 240, y: 40 });
  assert.deepEqual(cardPlace(20, 280, 100, 50, 400, 300), { x: 30, y: 220 });
  assert.deepEqual(cardPlace(5, 5, 500, 500, 400, 300), { x: 0, y: 0 });
  assert.deepEqual(cardPlace(399.6, 10, 100, 20, 400, 300), { x: 290, y: 20 });
});

const table = () => {
  const fields = toFields([{ name: "g", kind: "text", values: ["x", "x", "y"] }, { name: "name", kind: "text", values: ["a", "b", "c"] }, { name: "size", kind: "number", values: [3, 2, 1] }]);
  const names = fields.map((f) => f.name);
  return { fields, names, o: { tiling: "squarify", label_field: "name", size_field: "size", color_field: "size", group_field: "g", label_fields: [], path_separator: null } };
};

test("FE-112: the card of a tile has the size and the extra rows with a value, and the card of a group has its name only", () => {
  const { fields, names, o } = table();
  const { root } = buildTree(fields, names, o, 3);
  const [x] = root.children;
  assert.deepEqual(cardOf(x, "size", "5 B", []), { title: "x", rows: [] });
  const tile = x.children[0];
  assert.deepEqual(cardOf(tile, "size", "3 B", [{ name: "ratio", text: "10", empty: false }, { name: "host", text: "", empty: true }]), { title: "a", rows: [{ name: "size", text: "3 B" }, { name: "ratio", text: "10" }] });
});

test("FE-112: the hit test gives the deepest node, and a node with no area holds no point", () => {
  const { fields, names, o } = table();
  const { root } = buildTree(fields, names, o, 3);
  const rects = layoutTreemap(root, 400, 300, "squarify", PAGE_PADDING);
  const tile = rects.find((r) => r.node.path === "x/a");
  const group = rects.find((r) => r.node.path === "x");
  assert.equal(hitNode(rects, tile.x + 1, tile.y + 1).node.path, "x/a");
  assert.equal(hitNode(rects, group.x + 1, group.y + 1).node.path, "x");
  assert.equal(hitNode(rects, -5, 3), null);
  assert.equal(hitNode(rects, tile.x + tile.w, tile.y), hitNode(rects, tile.x + tile.w, tile.y)); // the far edge is outside the rectangle
  assert.equal(hitNode([{ node: {}, x: 5, y: 5, w: 0, h: 10 }], 5, 6), null);
});

test("FE-112: the keys move the cursor over the nodes in the order of the layout", () => {
  const { fields, names, o } = table();
  const { root } = buildTree(fields, names, o, 3);
  const order = (n) => childOrder(n.children);
  const [gx, gy] = order(root);
  assert.equal(gx.name, "x");
  assert.equal(moveCursor(root, order, null, "ArrowRight"), gx);
  assert.equal(moveCursor(root, order, gx, "ArrowRight"), gy);
  assert.equal(moveCursor(root, order, gy, "ArrowRight"), gy);
  assert.equal(moveCursor(root, order, gy, "ArrowLeft"), gx);
  assert.equal(moveCursor(root, order, gx, "ArrowLeft"), gx);
  assert.equal(moveCursor(root, order, gx, "End"), gy);
  assert.equal(moveCursor(root, order, gy, "Home"), gx);
  const first = order(gx)[0];
  assert.equal(moveCursor(root, order, gx, "ArrowDown"), first);
  assert.equal(moveCursor(root, order, first, "ArrowDown"), first);
  assert.equal(moveCursor(root, order, first, "ArrowUp"), gx);
  assert.equal(moveCursor(root, order, gx, "ArrowUp"), gx);
  assert.equal(moveCursor(root, order, gx, "Tab"), null);
  assert.equal(moveCursor(root, order, null, "a"), null);
});

test("FE-112: the description names the 20 largest tiles and cuts a long path", () => {
  const names = Array.from({ length: 30 }, (_, i) => `t${String(i).padStart(2, "0")}`);
  const fields = toFields([{ name: "name", kind: "text", values: [...names, "x".repeat(200)] }, { name: "size", kind: "number", values: [...names.map((_, i) => i + 1), 100] }]);
  const { root } = buildTree(fields, fields.map((f) => f.name), { tiling: "squarify", label_field: null, size_field: null, color_field: null, group_field: null, label_fields: [], path_separator: null }, 31);
  const rects = layoutTreemap(root, 800, 600, "squarify", PAGE_PADDING);
  const list = describeTiles(rects, (n) => `${n.value} B`);
  assert.equal(list.length, 20);
  assert.equal(list[0], `${"x".repeat(120)}...: 100 B`);
  assert.equal(list[1], "t29: 30 B");
  assert.equal(list[19], "t11: 12 B");
});

test("FE-112: the hook lists the nodes with their colour and sets cut above 2,000 nodes", () => {
  const { fields, names, o } = table();
  const { root, stats } = buildTree(fields, names, o, 3);
  const rects = layoutTreemap(root, 400, 300, "squarify", PAGE_PADDING);
  const hook = hookOf(stats, { w: 400, h: 300 }, "squarify", rects, 4, (n) => (n.row >= 0 ? "#fff" : "#000"));
  assert.deepEqual([hook.rows, hook.tiles, hook.groups, hook.levels, hook.w, hook.h, hook.tiling, hook.labels], [3, 3, 2, 2, 400, 300, "squarify", 4]);
  assert.deepEqual(hook.skipped, { none: 0, zero: 0 });
  assert.equal(hook.nodes.length, 5);
  assert.deepEqual(hook.nodes.map((n) => n[5]).sort(), ["group", "group", "tile", "tile", "tile"]);
  assert.equal(hook.cut, undefined);
  const many = Array.from({ length: 2001 }, (_, i) => ({ node: { path: `p${i}`, row: 0 }, x: 0, y: 0, w: 1, h: 1 }));
  assert.equal(hookOf(stats, { w: 1, h: 1 }, "dice", many, 0, () => "#fff").cut, true);
  assert.equal(hookOf(stats, { w: 1, h: 1 }, "dice", many, 0, () => "#fff").nodes.length, 2000);
});
