// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-111 (9.19l, section 1): the rules of the data of the treemap. The choice of the fields, each message of the errors, the group and the path of a
// row, the sizes, the tree with nested maps, the sums and the note. Each test fails on the base commit: `treemap_model.js` does not exist there.
import test from "node:test";
import assert from "node:assert/strict";
import { MAX_SIZE, MIN_SIZE, buildTree, layoutError, pickFields, skipNote } from "../../web/js/treemap_model.js";
import { PAGE_PADDING, TILINGS, layoutTreemap } from "../../web/js/treemap_layout.js";
import { displayNames } from "../../web/js/names.js";
import { toFields } from "./helpers.mjs";

const OPTIONS = { tiling: "squarify", label_field: null, size_field: null, color_field: null, group_field: null, label_fields: [], path_separator: null };
const opts = (over = {}) => ({ ...OPTIONS, ...over });

// Fields from compact columns. A text column is `["a", ...]`, a number column `[1, ...]`.
function table(cols) {
  const fields = toFields(cols);
  return { fields, names: displayNames(fields), rows: cols[0].values.length };
}
const text = (name, values) => ({ name, kind: "text", values });
const number = (name, values) => ({ name, kind: "number", values });
const build = (t, o = {}) => buildTree(t.fields, t.names, opts(o), t.rows);
const fails = (t, o, message) => assert.throws(() => build(t, o), { message });
const flat = (cols, o) => {
  const t = table(cols);
  return build(t, o);
};
const basic = () => table([text("name", ["a", "b", "c"]), number("size", [3, 2, 1]), number("ratio", [10, 20, 30])]);

test("FE-111: the fields are the first text field and the first number field, or the fields with the names of the options", () => {
  const t = table([number("n0", [1]), text("t0", ["x"]), text("t1", ["y"]), number("n1", [2])]);
  assert.deepEqual(pickFields(t.fields, t.names, opts()), { label: 1, size: 0, color: 0, group: -1, extra: [] });
  const named = pickFields(t.fields, t.names, opts({ label_field: "t1", size_field: "n1", color_field: "n1", group_field: "t0", label_fields: ["n0", "t1"] }));
  assert.deepEqual(named, { label: 2, size: 3, color: 3, group: 1, extra: [0, 2] });
  // The colour field is the first number field, also when the size field is another one.
  assert.equal(pickFields(t.fields, t.names, opts({ size_field: "n1" })).color, 0);
  // The first field that has the name is the field.
  const same = table([text("k", ["x"]), text("k", ["y"]), number("v", [1])]);
  assert.equal(pickFields(same.fields, same.names, opts({ label_field: same.names[0] })).label, 0);
  // A name is a display name: a field with a display name in the config of the frame is found by it.
  const renamed = table([text("a", ["x"]), number("b", [1])]);
  renamed.names = ["Label", "Size"];
  assert.deepEqual(pickFields(renamed.fields, renamed.names, opts({ label_field: "Label", size_field: "Size" })), { label: 0, size: 1, color: 1, group: -1, extra: [] });
  assert.throws(() => pickFields(renamed.fields, renamed.names, opts({ label_field: "a" })), { message: "No field has the name a." });
});

test("FE-111: each message of the table of the errors of the fields", () => {
  const noText = table([number("size", [1])]);
  fails(noText, {}, "The data has no text field: add a text column for the label, or choose the field in the options.");
  const noNumber = table([text("name", ["a"])]);
  fails(noNumber, {}, "The data has no number field: add a number column for the size, or choose the field in the options.");
  const onlyText = table([text("a", ["x"]), text("b", ["y"])]);
  fails(onlyText, { label_field: "a" }, "The data has no number field: add a number column for the size, or choose the field in the options.");
  for (const [o, name] of [[{ label_field: "x" }, "x"], [{ size_field: "x" }, "x"], [{ color_field: "x" }, "x"], [{ group_field: "x" }, "x"], [{ label_fields: ["size", "nope"] }, "nope"]]) {
    fails(basic(), o, `No field has the name ${name}.`);
  }
  fails(basic(), { label_field: "size" }, "The label field size is not a text field.");
  fails(basic(), { size_field: "name" }, "The size field name is not a number field.");
  fails(basic(), { color_field: "name" }, "The color field name is not a number field.");
  const time = table([text("name", ["a"]), number("size", [1]), { name: "when", kind: "time", values: [1] }]);
  fails(time, { group_field: "when" }, "The group field when is not a text or number field.");
  // The order of the checks: the label before the size before the colour, then the names, then the kinds.
  fails(table([number("size", [1])]), { size_field: "zzz" }, "The data has no text field: add a text column for the label, or choose the field in the options.");
});

test("FE-111: a tile has a label, a size and a place in the tree, and a group is the sum of its children", () => {
  const { limit, root, stats } = flat([text("name", ["a", "b", "c"]), number("size", [3, 2, 1])]);
  assert.equal(limit, null);
  assert.deepEqual(root.children.map((c) => [c.name, c.path, c.value, c.row]), [["a", "a", 3, 0], ["b", "b", 2, 1], ["c", "c", 1, 2]]);
  assert.equal(root.value, 6);
  assert.deepEqual(stats, { rows: 3, tiles: 3, groups: 0, levels: 1, none: 0, zero: 0 });
  const g = flat([text("g", ["x", "x", "y"]), text("name", ["a", "b", "c"]), number("size", [3, 2, 1])], { group_field: "g", label_field: "name" });
  assert.deepEqual(g.root.children.map((c) => [c.name, c.value, c.children.map((t) => t.name)]), [["x", 5, ["a", "b"]], ["y", 1, ["c"]]]);
  assert.deepEqual([g.stats.tiles, g.stats.groups, g.stats.levels], [3, 2, 2]);
  const p = flat([text("name", ["A/x/1", "A/x/2", "A/y", "B"]), number("size", [1, 2, 3, 4])], { path_separator: "/" });
  assert.deepEqual([p.stats.tiles, p.stats.groups, p.stats.levels], [4, 2, 3]);
  assert.equal(p.root.children[0].children[0].children[1].path, "A/x/2");
  // A sum is added in the order of the rows.
  assert.equal(p.root.children[0].value, 6);
});

test("FE-111: the group of a row: null and the empty text are no group, and a number is its text", () => {
  const t = table([{ name: "g", kind: "text", values: ["x", null, "", "x"] }, text("name", ["a", "b", "c", "d"]), number("size", [1, 1, 1, 1])]);
  const r = build(t, { group_field: "g", label_field: "name" });
  assert.deepEqual(r.root.children.map((c) => c.name), ["x", "b", "c"]);
  assert.deepEqual(r.root.children[0].children.map((c) => c.name), ["a", "d"]);
  const n = table([number("g", [1, 2.5, NaN]), text("name", ["a", "b", "c"]), number("size", [1, 1, 1])]);
  assert.deepEqual(build(n, { group_field: "g", label_field: "name", size_field: "size" }).root.children.map((c) => c.name), ["1", "2.5", "c"]);
  const nt = toFields([{ name: "g", kind: "number_text", values: ["007", null] }, { name: "name", kind: "text", values: ["a", "b"] }, { name: "size", kind: "number", values: [1, 1] }]);
  const r2 = buildTree(nt, displayNames(nt), opts({ group_field: "g", label_field: "name", size_field: "size" }), 2);
  assert.deepEqual(r2.root.children.map((c) => c.name), ["007", "b"]);
});

test("FE-111: the label, the path and the empty part", () => {
  fails(table([{ name: "name", kind: "text", values: ["a", null] }, number("size", [1, 1])]), {}, "Row 2 has no label in the field name.");
  fails(table([text("name", ["a", ""]), number("size", [1, 1])]), {}, "Row 2 has no label in the field name.");
  const sep = (labels, o = {}) => table([text("name", labels), number("size", labels.map(() => 1))]) && build(table([text("name", labels), number("size", labels.map(() => 1))]), { path_separator: "/", ...o });
  fails(table([text("name", ["a", "a//b"]), number("size", [1, 1])]), { path_separator: "/" }, "Row 2: the label a//b has an empty part.");
  fails(table([text("name", ["/a"]), number("size", [1])]), { path_separator: "/" }, "Row 1: the label /a has an empty part.");
  fails(table([text("name", ["a/"]), number("size", [1])]), { path_separator: "/" }, "Row 1: the label a/ has an empty part.");
  // With no separator, a slash is a letter. A separator of two characters splits at each plain occurrence.
  assert.equal(flat([text("name", ["a/b"]), number("size", [1])]).root.children[0].name, "a/b");
  assert.deepEqual(sep(["x::y::z"], { path_separator: "::" }).root.children[0].children[0].children.map((c) => c.name), ["z"]);
  // The separator is a text and not a pattern.
  assert.deepEqual(sep(["a.b", "axb"], { path_separator: "." }).root.children.map((c) => c.name), ["a", "axb"]);
  assert.deepEqual(sep(["a|b"], { path_separator: "|" }).root.children[0].children.map((c) => c.name), ["b"]);
});

test("FE-111: the sizes: null and NaN and 0 are not tiles, and a negative or an infinite size is an error", () => {
  const t = table([text("name", ["a", "b", "c", "d", "e"]), number("size", [1, NaN, 0, 2, NaN])]);
  const r = build(t);
  assert.deepEqual([r.stats.tiles, r.stats.none, r.stats.zero], [2, 2, 1]);
  assert.deepEqual(r.root.children.map((c) => c.name), ["a", "d"]);
  fails(table([text("name", ["a", "b"]), number("size", [1, -5])]), {}, "Row 2 has the size -5. A size must be 0 or more and finite.");
  fails(table([text("name", ["a"]), number("size", [Infinity])]), {}, "Row 1 has the size Infinity. A size must be 0 or more and finite.");
  fails(table([text("name", ["a"]), number("size", [-Infinity])]), {}, "Row 1 has the size -Infinity. A size must be 0 or more and finite.");
  // The size 0 and the size -0 are both a size 0.
  assert.equal(build(table([text("name", ["a"]), number("size", [-0])])).stats.zero, 1);
  // A number_text size is read as its number.
  const nt = toFields([{ name: "name", kind: "text", values: ["a", "b", "c"] }, { name: "size", kind: "number_text", values: ["12345678901234567.5", null, "0"] }]);
  const rn = buildTree(nt, displayNames(nt), opts(), 3);
  assert.deepEqual([rn.stats.tiles, rn.stats.none, rn.stats.zero], [1, 1, 1]);
  // The check of a row goes label, then size, then path.
  fails(table([text("name", ["", ]), number("size", [-1])]), {}, "Row 1 has no label in the field name.");
  fails(table([text("name", ["a//b"]), number("size", [-1])]), { path_separator: "/" }, "Row 1 has the size -1. A size must be 0 or more and finite.");
  // A row that is not a tile has no path and no tree check.
  const skipped = build(table([text("name", ["a//b", "a"]), number("size", [0, 1])]), { path_separator: "/" });
  assert.deepEqual([skipped.stats.tiles, skipped.stats.zero], [1, 1]);
  // All the rows are not tiles: no node.
  const none = build(table([text("name", ["a"]), number("size", [0])]));
  assert.equal(none.root.children.length, 0);
});

test("FE-111: a size above 0 is from 1e-60 to 1e60, and the sum of such sizes is finite (rules 9 and 13)", () => {
  assert.deepEqual([MIN_SIZE, MAX_SIZE], [1e-60, 1e60]);
  const message = (n, v) => `Row ${n} has the size ${v}. A size above 0 must be from 1e-60 to 1e60.`;
  for (const [v, shown] of [[1e61, "1e+61"], [1e154, "1e+154"], [1e155, "1e+155"], [1.7e308, "1.7e+308"], [5e-324, "5e-324"], [1e-61, "1e-61"]]) {
    fails(table([text("name", ["a", "b"]), number("size", [1, v])]), {}, message(2, shown));
  }
  // The bounds are in the range, also for the sum of many rows.
  const ok = build(table([text("name", ["a", "b"]), number("size", [1e60, 1e-60])]));
  assert.equal(ok.root.value, 1e60);
  const many = Array.from({ length: 5000 }, () => 1e60);
  const names = many.map((_, i) => `n${i}`);
  assert.ok(Number.isFinite(build(table([text("name", names), number("size", many)])).root.value));
  // The check of the size is after the checks of 0, of no size and of the sign.
  fails(table([text("name", ["a"]), number("size", [-1e61])]), {}, "Row 1 has the size -1e+61. A size must be 0 or more and finite.");
  assert.equal(build(table([text("name", ["a", "b"]), number("size", [0, NaN])])).stats.tiles, 0);
});

test("FE-111: the same proportions give the same rectangles at the bounds of the sizes, and a layout that is not finite is an error (section 2)", () => {
  const rectsOf = (size, tiling) => {
    const t = build(table([text("name", ["a", "b", "c"]), number("size", [size, size, size])]));
    return layoutTreemap(t.root, 800, 400, tiling, PAGE_PADDING).map((e) => [e.x, e.y, e.w, e.h]);
  };
  for (const tiling of TILINGS) {
    assert.deepEqual(rectsOf(1e60, tiling), rectsOf(1, tiling), tiling);
    assert.deepEqual(rectsOf(1e-60, tiling), rectsOf(1, tiling), `${tiling} at the small bound`);
  }
  // Sizes in the range with a ratio of 1e16 give a rectangle that is not finite: the model gives the error and no picture.
  const t = build(table([text("name", ["a", "b", "c"]), number("size", [1, 1e-16, 1e-16])]));
  const rects = layoutTreemap(t.root, 800, 400, "squarify", PAGE_PADDING);
  assert.equal(layoutError(rects), "The sizes are too far apart to draw.");
  assert.equal(layoutError(layoutTreemap(t.root, 800, 400, "binary", PAGE_PADDING)), "The sizes are too far apart to draw.");
  const good = build(table([text("name", ["a", "b"]), number("size", [1, 1])]));
  assert.equal(layoutError(layoutTreemap(good.root, 800, 400, "squarify", PAGE_PADDING)), null);
  for (const bad of [NaN, Infinity, -Infinity]) assert.equal(layoutError([{ x: 0, y: 0, w: bad, h: 1 }]), "The sizes are too far apart to draw.");
});

test("FE-111: a repeated tile and a tile that is also a group, in both orders, and the row of the error is the later row", () => {
  fails(table([text("name", ["a", "b", "a"]), number("size", [1, 1, 1])]), {}, "Row 3 repeats the tile a. Each tile needs its own label.");
  fails(table([text("name", ["a/b", "a"]), number("size", [1, 1])]), { path_separator: "/" }, "Row 2: the tile a has a size and also has sub-tiles.");
  fails(table([text("name", ["a", "a/b"]), number("size", [1, 1])]), { path_separator: "/" }, "Row 2: the tile a has a size and also has sub-tiles.");
  fails(table([text("name", ["a/b/c", "a/b"]), number("size", [1, 1])]), { path_separator: "/" }, "Row 2: the tile a/b has a size and also has sub-tiles.");
  // A group `a` with the label `b` and the label `a/b` with the separator `/` give one path: the second row is a repeated tile.
  const t = table([text("g", ["a", ""]), text("name", ["b", "a/b"]), number("size", [1, 1])]);
  fails(t, { group_field: "g", label_field: "name", path_separator: "/" }, "Row 2 repeats the tile a/b. Each tile needs its own label.");
  // The same label in two groups is two tiles.
  const two = table([text("g", ["x", "y"]), text("name", ["a", "a"]), number("size", [1, 1])]);
  assert.equal(build(two, { group_field: "g", label_field: "name" }).stats.tiles, 2);
});

test("FE-111: the tree finds a node with nested maps, so a part with a special name is a part", () => {
  const names = ["__proto__", "constructor", "toString", "hasOwnProperty", "a b", "a"];
  const t = table([text("name", names.map((n) => `${n}/${n}`)), number("size", names.map(() => 1))]);
  const r = build(t, { path_separator: "/" });
  assert.deepEqual(r.root.children.map((c) => c.name), names);
  assert.equal(r.stats.tiles, names.length);
  // A joined key would merge `a` + `b/c` and `a/b` + `c`: with nested maps they are two tiles.
  const x = table([text("g", ["a", "a/b"]), text("name", ["b/c", "c"]), number("size", [1, 1])]);
  const nested = build(x, { group_field: "g", label_field: "name", path_separator: "/" });
  assert.equal(nested.stats.tiles, 2);
});

test("FE-111: the note of the rows that are not tiles", () => {
  assert.equal(skipNote({ none: 0, zero: 0 }), "");
  assert.equal(skipNote({ none: 2, zero: 3 }), "2 rows have no size and 3 rows have the size 0. They are not drawn.");
  assert.equal(skipNote({ none: 1, zero: 1 }), "1 row has no size and 1 row has the size 0. They are not drawn.");
  assert.equal(skipNote({ none: 0, zero: 1 }), "0 rows have no size and 1 row has the size 0. They are not drawn.");
  assert.equal(skipNote({ none: 1200, zero: 0 }), "1,200 rows have no size and 0 rows have the size 0. They are not drawn.");
});

test("FE-111: a frame with zero rows has no tile", () => {
  const r = build(table([text("name", []), number("size", [])]));
  assert.equal(r.stats.tiles, 0);
  assert.equal(r.root.children.length, 0);
});
