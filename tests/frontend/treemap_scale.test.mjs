// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-134 (9.19l, sections 3 and 6): the scale of the colours in the legend of the treemap, the colour value of a tile in its label and the
// header strip of a group. The texts of the steps are the texts of the Grafana legend (9.19c, section 9). Each test fails on the base
// commit: there the legend named "Others" only, and a tile showed its size only.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { computeFieldConfig } from "../../web/js/fields.js";
import { displayNames } from "../../web/js/names.js";
import { cutValues, labelMode, scaleItems, tileMetaShown } from "../../web/js/treemap_model.js";
import { FakeNode, installFakeDom } from "./fake_dom.mjs";
import { toFields } from "./helpers.mjs";

const steps = (...list) => ({ mode: "absolute", steps: list.map(([value, color]) => ({ value, color })) });

test("FE-134: the scale has one item for each step, with the texts of the Grafana legend", () => {
  const cfg = { unit: "percent", decimals: 1, color: { mode: "thresholds", fixed: null }, thresholds: steps([null, "green"], [70, "yellow"], [90, "red"]) };
  assert.deepEqual(scaleItems(cfg), [{ text: "< 70.0%", color: "green" }, { text: "70.0%+", color: "yellow" }, { text: "90.0%+", color: "red" }]);
  // No colour member: the mode of the type is thresholds (9.14).
  assert.deepEqual(scaleItems({ thresholds: steps([null, "green"], [80, "red"]) }).map((i) => i.text), ["< 80", "80+"]);
  // The mode percentage gives a share with no unit.
  assert.deepEqual(scaleItems({ unit: "bytes", thresholds: { mode: "percentage", steps: [{ value: null, color: "blue" }, { value: 50, color: "red" }] } }).map((i) => i.text), ["< 50%", "50%+"]);
});

test("FE-134: the colour value of a tile shows in the full and the compact forms, and a value that its line cuts does not show", () => {
  assert.equal(tileMetaShown("full"), true);
  assert.equal(tileMetaShown("compact"), true);
  for (const mode of ["tiny", "vertical", "hidden"]) assert.equal(tileMetaShown(mode), false, mode);
  const a = { hidden: false, scrollWidth: 40, clientWidth: 40 };
  const b = { hidden: false, scrollWidth: 41, clientWidth: 40 };
  const c = { hidden: true, scrollWidth: 90, clientWidth: 0 };
  assert.deepEqual(cutValues([a, b, c]), [b], "only a shown value wider than its box");
});

test("FE-134: an Others cell under 29 px high has its label on one line, so its second line is never cut", () => {
  const other = (w, h) => labelMode({ w, h, branch: false, header: 0, node: { kind: "other" } }).mode;
  assert.equal(other(75, 26.25), "other-inline", "a narrow and low cell: one line");
  assert.equal(other(97, 32.64), "other-compact", "two lines fit from 29 px (the vector deep-3-small of ClickHouse Dash)");
  assert.equal(other(400, 24.96), "other-inline");
  assert.equal(other(138, 41.84), "other-compact");
});

test("FE-134: the other colour modes and one step give no scale", () => {
  const th = steps([null, "green"], [80, "red"]);
  for (const mode of ["fixed", "palette", "continuous_gr_yl_rd"]) assert.deepEqual(scaleItems({ color: { mode, fixed: "red" }, thresholds: th }), [], mode);
  assert.deepEqual(scaleItems({ thresholds: steps([null, "green"]) }), []);
  assert.deepEqual(scaleItems({}), []);
});

test("FE-134: a swatch of the scale has the tint and the edge of a tile and keeps its colour in forced colours; the header of a group is a strip", () => {
  const css = readFileSync(new URL("../../web/css/panel-treemap.css", import.meta.url), "utf8");
  assert.match(css, /\.tm__swatch\.is-step \{\s*background: color-mix\(in srgb, var\(--tm-cell\) 22%, var\(--surface-panel\)\); border-color: color-mix\(in srgb, var\(--tm-cell\) 55%, var\(--surface-panel\)\); forced-color-adjust: none;\s*\}/);
  assert.match(css, /\.tm__node\.has-head::before \{[^}]*height: var\(--tm-header\);[^}]*color-mix\(in srgb, var\(--cell\) 16%, var\(--surface-panel\)\)[^}]*\}/);
  assert.match(css, /\.tm__node\.is-top \{ border-color: color-mix\(in srgb, var\(--cell\) 55%, var\(--surface-panel\)\); \}/);
  assert.match(css, /\.tm__node\.is-top\.has-head::before \{ background: color-mix\(in srgb, var\(--cell\) 26%, var\(--surface-panel\)\); \}/);
});

// --- the panel on a fake DOM ------------------------------------------------------------------------------------------------------

installFakeDom();
let width = 800;
let height = 400;
// The box of a colour value: `room` px. Its text is 7 px a character.
let room = 1000;
Object.defineProperty(FakeNode.prototype, "clientWidth", { configurable: true, get() { return String(this.className).includes("tm__meta") ? room : width; } });
Object.defineProperty(FakeNode.prototype, "scrollWidth", { configurable: true, get() { return String(this.className).includes("tm__meta") ? this.textContent.length * 7 : 0; } });
Object.defineProperty(FakeNode.prototype, "clientHeight", { configurable: true, get() { return height; } });
Object.defineProperty(FakeNode.prototype, "classList", {
  configurable: true,
  get() {
    const node = this;
    const list = () => node.className.split(/\s+/).filter(Boolean);
    return { add: (c) => { if (!list().includes(c)) node.className = [...list(), c].join(" "); }, remove: (c) => { node.className = list().filter((x) => x !== c).join(" "); }, contains: (c) => list().includes(c) };
  },
});
Object.defineProperty(FakeNode.prototype, "style", {
  configurable: true,
  get() { return (this._style ||= { props: new Map(), setProperty(k, v) { this.props.set(k, v); }, getPropertyValue(k) { return this.props.get(k) || ""; } }); },
  set(_) {},
});
globalThis.Element = FakeNode;
globalThis.window = { devicePixelRatio: 1, innerWidth: 1000, innerHeight: 800 };
globalThis.ResizeObserver = class { observe() {} disconnect() {} };
let pending = null;
globalThis.requestAnimationFrame = (cb) => ((pending = cb), 1);
globalThis.cancelAnimationFrame = () => {};
globalThis.document.documentElement = { dataset: { theme: "dark" } };
globalThis.document.body = new FakeNode("body");
globalThis.document.createDocumentFragment = () => new FakeNode("fragment");
const listeners = new Map();
globalThis.document.addEventListener = (type, fn) => listeners.set(type, fn);
globalThis.document.removeEventListener = (type) => listeners.delete(type);
const { render } = await import("../../web/js/panels/treemap.js");

const LIMIT = { unit: "percent", decimals: 1, min: 0, max: 100, color: { mode: "thresholds", fixed: null }, thresholds: steps([null, "green"], [70, "yellow"], [90, "red"]) };
function mount({ nodes, groups, sizes, shares, colorIsSize = false }) {
  const raw = toFields([
    { name: "node", kind: "text", values: groups }, { name: "workload", kind: "text", values: nodes },
    { name: "memory", kind: "number", values: sizes }, { name: "of_limit", kind: "number", values: shares },
  ]);
  const overrides = [{ match: { by: "name", value: "memory" }, set: { unit: "bytes", decimals: 1 } }, { match: { by: "name", value: "of_limit" }, set: LIMIT }];
  const fields = computeFieldConfig(raw, { defaults: {}, overrides }, "treemap").fields;
  const options = { tiling: "squarify", label_field: "workload", size_field: "memory", color_field: colorIsSize ? "memory" : "of_limit", group_field: "node", label_fields: ["of_limit"], path_separator: " / " };
  const host = new FakeNode("div");
  const handle = render(host, { panel: { id: 4, type: "treemap", title: "Memory by pod", options }, fields, names: displayNames(fields), zone: "utc", linkContext: () => ({}) });
  const root = host.children[0];
  const cells = () => root.querySelector(".tm__map").querySelectorAll(".tm__node");
  const cellOf = (name) => cells().find((c) => c.querySelector(".tm__name").textContent === name);
  return { host, handle, root, cells, cellOf, hook: () => JSON.parse(host.dataset.treemap) };
}
const MIB = 2 ** 20;
const DATA = {
  groups: ["node-a", "node-a", "node-a", "node-a", "node-b", "node-b", "node-b", "node-c", "node-c"],
  nodes: ["apps / hune-0", "apps / hune-2", "otel / collector", "otel / agent", "apps / hune-1", "storage / s3", "storage / filer", "db / ch-0", "db / ch-1"],
  sizes: [512 * MIB, 500 * MIB, 300 * MIB, 200 * MIB, 480 * MIB, 1024 * MIB, 700 * MIB, 3072 * MIB, 2900 * MIB],
  shares: [45.5, 44, 72.1, 30, 95.2, null, 50, 12, 11],
};

test("FE-134 render: the legend has the scale, a tile shows its colour value after its size, and a new theme repaints the swatches", () => {
  const r = mount(DATA);
  const items = r.root.querySelectorAll('[data-testid="treemap-4-scale"]');
  assert.deepEqual(items.map((i) => i.querySelector(".tm__item-name").textContent), ["< 70.0%", "70.0%+", "90.0%+"]);
  assert.deepEqual(r.hook().scale, ["< 70.0%", "70.0%+", "90.0%+"]);
  assert.equal(r.root.querySelector(".tm__footer").hidden, false, "the footer shows for the scale alone");
  const swatch = items[2].querySelector(".tm__swatch");
  assert.ok(swatch.className.includes("is-step"));
  const dark = swatch.style.getPropertyValue("--tm-cell");
  assert.ok(dark !== "", "a swatch has the colour of its step");
  // A tile gives its memory and its share of the limit with no pointer. The tile with no share gives no item.
  const tile = r.cellOf("ch-0");
  const meta = tile.querySelector(".tm__meta");
  assert.equal(tile.querySelector(".tm__size").textContent, "3.0 GiB");
  assert.equal(meta.textContent, "12.0%");
  assert.equal(meta.hidden, false);
  assert.equal(r.cellOf("hune-1").querySelector(".tm__meta").textContent, "95.2%");
  assert.equal(r.cellOf("s3").querySelector(".tm__meta"), null, "a null share shows no item");
  // A new theme gives the swatches the shade of the light theme.
  globalThis.document.documentElement.dataset.theme = "light";
  listeners.get("hune-theme")();
  pending(0);
  assert.notEqual(swatch.style.getPropertyValue("--tm-cell"), dark, "a named colour has its light shade");
  r.handle.destroy();
  globalThis.document.documentElement.dataset.theme = "dark";
});

test("FE-134 render: the colour value shows in a full or a compact tile when its line holds it, and not when the colour is the size", () => {
  width = 640;
  height = 260;
  const forms = (r) => r.cells().filter((c) => c.className.includes("is-tile") && c.querySelector(".tm__meta")).map((c) => {
    const label = c.querySelector(".tm__label").className;
    const form = label.includes("is-tiny") ? "tiny" : label.includes("is-compact") ? "compact" : label.includes("is-hidden") || label.includes("is-vertical") ? "other" : "full";
    return [form, c.querySelector(".tm__meta").hidden];
  });
  // A wide box: each full and compact tile shows its value, and the other forms do not.
  const wide = mount(DATA);
  const seen = forms(wide);
  assert.ok(seen.some(([f]) => f === "full") && seen.some(([f]) => f !== "full"), JSON.stringify(seen));
  for (const [form, hidden] of seen) assert.equal(hidden, !tileMetaShown(form), form);
  wide.handle.destroy();
  // A box of 34 px: a value of 5 characters (35 px) does not fit, so no value shows, and no value is cut.
  room = 34;
  const narrow = mount(DATA);
  room = 1000;
  width = 800;
  height = 400;
  assert.ok(forms(narrow).every(([, hidden]) => hidden), JSON.stringify(forms(narrow)));
  narrow.handle.destroy();
  const same = mount({ ...DATA, colorIsSize: true });
  assert.ok(same.cells().filter((c) => c.className.includes("is-tile")).every((c) => c.querySelector(".tm__meta") === null), "the size is not shown two times");
  same.handle.destroy();
});

test("FE-134 render: a group that opens has a header strip, and the first level has the class of the stronger strip", () => {
  const r = mount(DATA);
  const groups = r.cells().filter((c) => c.className.includes("is-group") && c.className.includes("is-branch"));
  assert.ok(groups.length > 0);
  const top = groups.filter((c) => c.className.includes("is-top")).map((c) => c.querySelector(".tm__name").textContent);
  assert.deepEqual(top.sort(), ["node-a", "node-b", "node-c"], "the Kubernetes nodes are the first level");
  for (const g of groups) assert.ok(g.className.includes("has-head"), "an open group with a header has the strip");
  const inner = groups.filter((c) => !c.className.includes("is-top"));
  assert.ok(inner.length >= 1, "a namespace is the next level");
  r.handle.destroy();
});
