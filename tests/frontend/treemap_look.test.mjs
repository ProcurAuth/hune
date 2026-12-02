// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-112 (9.19l, sections 2, 3, 5 and 6): the picture of the treemap. The colour of a tile in both themes for each mode, the range rule of 9.16,
// the base colour of a null value, the text on the tints of ClickHouse Dash with 4.5:1, the groups of "Others", the forms of the labels, the
// texts and the place of the card, the keys of the cursor, the description and the hook. The tests of the tints, the groups, the labels and
// the card fail on the base commit: there a tile had a full fill with a black or white ink, no "Others" and no share in its card.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { gradientColor, parseCss, relativeLuminance, resolveFill } from "../../web/js/colors.js";
import { makeDisplay } from "../../web/js/display.js";
import { computeFieldConfig } from "../../web/js/fields.js";
import { sharedRange } from "../../web/js/panels/series.js";
import { layoutTreemap } from "../../web/js/treemap_layout.js";
import {
  CARD_MARGIN, CARD_OFFSET, buildTree, cardOf, cardPlace, countText, describeTiles, groupTree, hookOf, labelMode, metaText, moveCursor, percentText, tileFill,
} from "../../web/js/treemap_model.js";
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

// The tint of ClickHouse Dash: color-mix(in srgb, <cell> p, <panel>) of two opaque colours.
const mix = (cell, p, panel) => {
  const a = parseCss(cell);
  const b = parseCss(panel);
  return `#${["r", "g", "b"].map((k) => Math.round(a[k] * p + b[k] * (1 - p)).toString(16).padStart(2, "0")).join("")}`;
};
// The surface of a panel and the text colour of the look (web/css/look.css), in both themes.
const look = readFileSync(new URL("../../web/css/look.css", import.meta.url), "utf8");
const token = (block, name) => new RegExp(`${name}: (#[0-9a-f]{6});`).exec(block)[1];
const darkBlock = look.slice(look.indexOf(":root {"), look.indexOf("@media (prefers-color-scheme: light)"));
const lightBlock = look.slice(look.indexOf("@media (prefers-color-scheme: light)"));
const THEMES = { dark: { panel: token(darkBlock, "--panel"), text: token(darkBlock, "--text") }, light: { panel: token(lightBlock, "--panel"), text: token(lightBlock, "--text") } };
const NAMED = ["red", "orange", "yellow", "green", "blue", "purple", "super-light-yellow", "super-light-green", "super-light-blue", "super-light-red", "super-light-orange", "super-light-purple", "light-yellow", "light-blue", "dark-blue", "dark-red", "dark-green", "semi-dark-green"];
const GRADIENTS = ["continuous_gr_yl_rd", "continuous_blues", "continuous_reds", "continuous_bl_yl_rd", "continuous_yl_rd"];

test("FE-112: the text colour has 4.5:1 on the tint of a cell at rest (22 %), under the pointer and the cursor (36 %) and on a group (7 %, 14 %)", () => {
  assert.deepEqual(THEMES, { dark: { panel: "#161b22", text: "#e6e9ee" }, light: { panel: "#ffffff", text: "#14181f" } });
  for (const [name, t] of Object.entries(THEMES)) {
    const dark = name === "dark";
    const colours = [...NAMED.map((n) => resolveFill(n, dark)), ...GRADIENTS.flatMap((m) => [0, 0.25, 0.5, 0.75, 1].map((f) => gradientColor(m, f, dark)))];
    for (const c of colours) for (const p of [0.07, 0.14, 0.22, 0.36]) assert.ok(contrast(t.text, mix(c, p, t.panel)) >= 4.5, `${name} ${c} at ${p}: ${contrast(t.text, mix(c, p, t.panel))}`);
  }
  // Any colour at rest, in both themes, and any colour under the pointer in the light theme.
  for (let r = 0; r < 256; r += 51) for (let g = 0; g < 256; g += 51) for (let b = 0; b < 256; b += 51) {
    const c = `#${[r, g, b].map((v) => v.toString(16).padStart(2, "0")).join("")}`;
    assert.ok(contrast(THEMES.dark.text, mix(c, 0.22, THEMES.dark.panel)) >= 4.5, `dark ${c}`);
    assert.ok(contrast(THEMES.light.text, mix(c, 0.22, THEMES.light.panel)) >= 4.5, `light ${c}`);
    assert.ok(contrast(THEMES.light.text, mix(c, 0.36, THEMES.light.panel)) >= 4.5, `light hover ${c}`);
  }
});

test("FE-112 sheet: a cell is the tint of its colour with the text colour on it, as in ClickHouse Dash, and no colour is a literal", () => {
  const css = readFileSync(new URL("../../web/css/panel-treemap.css", import.meta.url), "utf8");
  const rule = (sel) => new RegExp(`${sel.replace(/[.*]/g, (m) => `\\${m}`)} \\{([^}]*)\\}`).exec(css)[1];
  assert.match(rule(".tm__node"), /--cell: var\(--tm-cell, var\(--accent-fill\)\);/);
  assert.match(rule(".tm__node"), /background: color-mix\(in srgb, var\(--cell\) 22%, var\(--surface-panel\)\);/);
  assert.match(rule(".tm__node"), /border: 1px solid color-mix\(in srgb, var\(--cell\) 55%, var\(--surface-panel\)\);/);
  assert.match(rule(".tm__node.is-group.is-branch"), /7%.*40%/);
  assert.match(rule(".tm__node.is-hovered, .tm__node.is-cursor"), /36%/);
  assert.match(rule(".tm__label"), /color: var\(--text\);/);
  assert.match(rule(".tm__node.is-other"), /repeating-linear-gradient\(135deg, var\(--hatch\)/);
  assert.equal(/#[0-9a-fA-F]{3,8}\b|rgba?\(/.test(css.replace(/\/\*[\s\S]*?\*\//g, "")), false, "no literal colour");
});

// A tree of buildTree for rows [path, size].
function tree(rows, separator = "/") {
  const fields = toFields([{ name: "name", kind: "text", values: rows.map((r) => r[0]) }, { name: "size", kind: "number", values: rows.map((r) => r[1]) }]);
  const o = { tiling: "squarify", label_field: null, size_field: null, color_field: null, group_field: null, label_fields: [], path_separator: separator };
  return buildTree(fields, ["name", "size"], o, rows.length).root;
}
const shape = (n) => [n.path, n.kind, n.value, ...(n.kind === "other" ? [n.members, n.memberKind] : []), n.children.map(shape)];

test("FE-112 groups: a node under 1 % of the total joins the Others of its parent, with the sum, the count and the kind of its members", () => {
  const root = tree([["a/x", 600], ["a/y", 0.5], ["a/z", 0.4], ["b", 355], ["c", 44], ["d", 0.1]]);
  assert.deepEqual(shape(groupTree(root)), ["", "group", 1000, [
    ["a", "group", 600.9, [["a/x", "tile", 600, []], ["a/Others", "other", 0.9, 2, "tile", []]]],
    ["b", "tile", 355, []],
    ["c", "tile", 44, []],
    ["Others", "other", 0.1, 1, "tile", []],
  ]]);
  // A node at exactly 1 % stays.
  assert.deepEqual(groupTree(tree([["a", 99], ["b", 1]])).children.map((n) => n.path), ["a", "b"]);
});

test("FE-112 groups: a level with one group takes its children, one tile becomes the level, and a lone Others goes, except at the root", () => {
  // One group at the root: its tiles go up.
  assert.deepEqual(groupTree(tree([["g/a", 3], ["g/b", 2]])).children.map((n) => n.path), ["g/a", "g/b"]);
  // A group with one tile becomes that tile, with the value of the group.
  const one = groupTree(tree([["g/a", 30], ["h/b", 20], ["h/c", 15]]));
  assert.deepEqual(one.children.map((n) => [n.path, n.kind, n.value]), [["h", "group", 35], ["g/a", "tile", 30]]);
  // A group whose tiles are all in Others has no children: it is one cell.
  const small = groupTree(tree([["big", 10000], ...Array.from({ length: 20 }, (_, i) => [`g/t${i}`, 10])]));
  assert.deepEqual(small.children.map((n) => [n.path, n.kind, n.children.length]), [["big", "tile", 0], ["g", "group", 0]]);
  // At the root, a lone Others stays: no cell gives the totals of the root.
  const flat = groupTree(tree(Array.from({ length: 150 }, (_, i) => [`t${i}`, 1]), null));
  assert.deepEqual(flat.children.map((n) => [n.path, n.kind, n.members]), [["Others", "other", 150]]);
  // The function does not change the tree.
  const root = tree([["g/a", 3], ["g/b", 2]]);
  const before = JSON.stringify(root, (k, v) => (k === "parent" ? undefined : v instanceof Map ? [...v.keys()] : v));
  groupTree(root);
  assert.equal(JSON.stringify(root, (k, v) => (k === "parent" ? undefined : v instanceof Map ? [...v.keys()] : v)), before);
});

const entry = (kind, w, h, extra = {}) => ({ node: { kind }, w, h, branch: false, header: 0, ...extra });
const mode = (e) => { const m = labelMode(e); return [m.mode, m.meta, m.sliver]; };

test("FE-112 labels: the forms of ClickHouse Dash by the size of the cell", () => {
  assert.deepEqual(mode(entry("tile", 220, 70)), ["full", true, false]);
  assert.deepEqual(mode(entry("tile", 219, 70)), ["full", false, false]);
  assert.deepEqual(mode(entry("tile", 139, 100)), ["compact", false, false]);
  assert.deepEqual(mode(entry("tile", 140, 51)), ["compact", false, false]);
  assert.deepEqual(mode(entry("tile", 81, 100)), ["tiny", false, false]);
  assert.deepEqual(mode(entry("tile", 100, 37)), ["tiny", false, false]);
  assert.deepEqual(mode(entry("tile", 63, 48)), ["vertical", false, false]);
  assert.deepEqual(mode(entry("tile", 11, 48)), ["hidden", true, true]);
  assert.deepEqual(mode(entry("tile", 200, 27)), ["hidden", true, true]);
  // A group: never hidden; vertical when narrow; its count only on a large terminal cell.
  assert.deepEqual(mode(entry("group", 39, 48)), ["vertical", false, false]);
  assert.deepEqual(mode(entry("group", 10, 10)), ["tiny", false, false]);
  assert.deepEqual(mode(entry("group", 220, 70)), ["full", true, false]);
  assert.deepEqual(mode(entry("group", 400, 300, { branch: true, header: 26 })), ["tiny", false, false]);
  // Others: one line when wide and short, small type when narrow or short.
  assert.deepEqual(mode(entry("other", 180, 37)), ["other-inline", true, false]);
  assert.deepEqual(mode(entry("other", 149, 100)), ["other-compact", true, false]);
  assert.deepEqual(mode(entry("other", 179, 57)), ["other-compact", true, false]);
  assert.deepEqual(mode(entry("other", 200, 80)), ["full", true, false]);
});

test("FE-112 card: the share of the total, the counts and the line of ClickHouse Dash", () => {
  assert.deepEqual([0.212, 0.0848, 0.0426, 1, 0.5, 0.0001, 0, 0.001, 0.10049].map(percentText), ["21.2%", "8.48%", "4.26%", "100%", "50%", "<0.1%", "0%", "0.1%", "10%"]);
  assert.deepEqual([countText(1, "tile"), countText(1200, "group")], ["1 tile", "1,200 groups"]);
  assert.deepEqual([metaText({ kind: "tile" }), metaText({ kind: "group", tiles: 5 }), metaText({ kind: "other", members: 95, memberKind: "tile" })], ["", "5 tiles", "95 tiles"]);
  const tile = { kind: "tile", path: "db0/events_0", value: 21.2, row: 0 };
  const extras = [{ name: "ratio", text: "10", empty: false }, { name: "host", text: "", empty: true }];
  assert.deepEqual(cardOf(tile, "9.31 GiB", 100, extras), { title: "db0/events_0", line: "9.31 GiB · 21.2%", rows: [{ name: "ratio", text: "10" }] });
  assert.deepEqual(cardOf({ kind: "group", path: "db0", value: 50, tiles: 50 }, "30.8 GiB", 100, extras), { title: "db0", line: "30.8 GiB · 50 tiles · 50%", rows: [] });
  assert.deepEqual(cardOf({ kind: "other", scope: "db0", value: 11.8, members: 45, memberKind: "tile" }, "11.8 GiB", 100), { title: "Others in db0", line: "11.8 GiB · 45 tiles · 11.8%", rows: [] });
  assert.equal(cardOf({ kind: "other", scope: "", value: 1, members: 2, memberKind: "group" }, "1", 10).title, "Others");
});

test("FE-112 card: 12 px under the anchor, above it when it has no room under it, and 8 px inside the window", () => {
  assert.deepEqual([CARD_OFFSET, CARD_MARGIN], [12, 8]);
  assert.deepEqual(cardPlace(100, 100, 200, 50, 1000, 800), { x: 100, y: 112 });
  assert.deepEqual(cardPlace(100, 780, 200, 50, 1000, 800), { x: 100, y: 718 });
  assert.deepEqual(cardPlace(900, 100, 200, 50, 1000, 800), { x: 792, y: 112 });
  assert.deepEqual(cardPlace(2, 2, 200, 50, 1000, 800), { x: 8, y: 14 });
  // No room under and above: the side with more room, and the card stays in the window.
  assert.deepEqual(cardPlace(100, 30, 200, 60, 1000, 100), { x: 100, y: 32 });
});

test("FE-112: the keys move the cursor over the cells in the order of the layout", () => {
  const root = tree([["x/a", 40], ["x/b", 30], ["y/c", 20], ["y/d", 10]]);
  const cells = layoutTreemap(groupTree(root), 800, 400, "squarify");
  const kidsOf = new Map([[null, []]]);
  for (const r of cells) {
    kidsOf.set(r, []);
    kidsOf.get(r.parent).push(r);
  }
  const kids = (r) => kidsOf.get(r) || [];
  const at = (path) => cells.find((r) => r.node.path === path);
  const [gx, gy] = kids(null);
  assert.deepEqual([gx.node.path, gy.node.path], ["x", "y"]);
  assert.equal(moveCursor(kids, null, "ArrowRight"), gx);
  assert.equal(moveCursor(kids, gx, "ArrowRight"), gy);
  assert.equal(moveCursor(kids, gy, "ArrowRight"), gy);
  assert.equal(moveCursor(kids, gy, "ArrowLeft"), gx);
  assert.equal(moveCursor(kids, gx, "End"), gy);
  assert.equal(moveCursor(kids, gy, "Home"), gx);
  assert.equal(moveCursor(kids, gx, "ArrowDown"), at("x/a"));
  assert.equal(moveCursor(kids, at("x/a"), "ArrowDown"), at("x/a"));
  assert.equal(moveCursor(kids, at("x/a"), "ArrowRight"), at("x/b"));
  assert.equal(moveCursor(kids, at("x/b"), "ArrowUp"), gx);
  assert.equal(moveCursor(kids, gx, "ArrowUp"), gx);
  assert.equal(moveCursor(kids, gx, "Tab"), null);
  assert.equal(moveCursor(kids, null, "a"), null);
});

test("FE-112: the description names the 20 largest tiles of the tree, also the tiles in Others, and cuts a long path", () => {
  const names = Array.from({ length: 30 }, (_, i) => `t${String(i).padStart(2, "0")}`);
  const root = tree([...names.map((n, i) => [n, i + 1]), ["x".repeat(200), 100]], null);
  const list = describeTiles(root, (n) => `${n.value} B`);
  assert.equal(list.length, 20);
  assert.equal(list[0], `${"x".repeat(120)}...: 100 B`);
  assert.equal(list[1], "t29: 30 B");
  assert.equal(list[19], "t11: 12 B");
});

test("FE-112: the hook lists the cells with their kind, two decimals and the colour of a tile, and sets cut above 2,000 cells", () => {
  const root = tree([["x/a", 40], ["x/b", 30], ["y", 29], ["z", 0.5], ["w", 0.5]]);
  const cells = layoutTreemap(groupTree(root), 400, 300, "squarify");
  const stats = { rows: 5, tiles: 5, groups: 1, levels: 2, none: 0, zero: 0 };
  const hook = hookOf(stats, { w: 400, h: 300 }, "squarify", cells, 4, (n) => (n.kind === "tile" ? "#fff" : ""));
  assert.deepEqual([hook.rows, hook.tiles, hook.groups, hook.levels, hook.w, hook.h, hook.tiling, hook.labels, hook.cells, hook.others], [5, 5, 1, 2, 400, 300, "squarify", 4, 5, 1]);
  assert.deepEqual(hook.nodes.map((n) => [n[0], n[5], n[6]]), [["x", "group", ""], ["x/a", "tile", "#fff"], ["x/b", "tile", "#fff"], ["y", "tile", "#fff"], ["Others", "other", ""]]);
  assert.ok(hook.nodes.every((n) => n.slice(1, 5).every((v) => Number(v.toFixed(2)) === v)));
  assert.equal(hook.cut, undefined);
  const many = Array.from({ length: 2001 }, (_, i) => ({ node: { path: `p${i}`, kind: "tile" }, x: 0, y: 0, w: 1, h: 1 }));
  assert.equal(hookOf(stats, { w: 1, h: 1 }, "dice", many, 0, () => "#fff").cut, true);
  assert.equal(hookOf(stats, { w: 1, h: 1 }, "dice", many, 0, () => "#fff").nodes.length, 2000);
});
