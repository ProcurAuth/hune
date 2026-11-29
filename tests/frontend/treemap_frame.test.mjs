// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-112 (9.19l, sections 1, 3, 5 and 6): the panel with a fake DOM. One draw for two arrow keys, the line of the cursor in the ink of the tile, the card
// that goes when the canvas loses the focus, the focus that comes back from the menu, and the opaque background of the note.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { readableTextOn } from "../../web/js/colors.js";
import { computeFieldConfig } from "../../web/js/fields.js";
import { displayNames } from "../../web/js/names.js";
import { FakeNode, installFakeDom } from "./fake_dom.mjs";
import { toFields } from "./helpers.mjs";

const OPTIONS = { tiling: "squarify", label_field: null, size_field: null, color_field: null, group_field: null, label_fields: [], path_separator: null };

function fakePage() {
  installFakeDom();
  const ops = [];
  const frames = new Map();
  let nextFrame = 1;
  Object.defineProperty(FakeNode.prototype, "clientWidth", { configurable: true, get() { return 800; } });
  Object.defineProperty(FakeNode.prototype, "clientHeight", { configurable: true, get() { return 400; } });
  Object.defineProperty(FakeNode.prototype, "classList", { configurable: true, get() { return { toggle() {}, add() {}, remove() {}, contains: () => false }; } });
  FakeNode.prototype.closest = () => null;
  Object.defineProperty(FakeNode.prototype, "isConnected", { configurable: true, get() { return this.parent !== null; } });
  FakeNode.prototype.removeEventListener = function removeEventListener(type, fn) { this.listeners.set(type, (this.listeners.get(type) || []).filter((f) => f !== fn)); };
  FakeNode.prototype.getContext = function getContext() {
    const g = {};
    Object.defineProperty(g, "strokeStyle", { set(v) { g.stroke = v; } });
    for (const m of ["setTransform", "clearRect", "beginPath", "fill", "arcTo", "moveTo", "closePath", "fillText"]) g[m] = (...args) => ops.push([m, ...args]);
    g.measureText = (t) => ({ width: t.length * 7 });
    g.strokeRect = () => ops.push(["strokeRect", g.stroke]);
    return g;
  };
  globalThis.window = { devicePixelRatio: 1, innerWidth: 1000, innerHeight: 800 };
  globalThis.getComputedStyle = () => ({ getPropertyValue: (name) => (name === "--primary" ? "#123456" : "#cccccc"), fontFamily: "sans-serif" });
  const watching = new Set();
  globalThis.ResizeObserver = class { observe() { watching.add(this); } disconnect() { watching.delete(this); } };
  globalThis.matchMedia = () => ({ addEventListener() {}, removeEventListener() {} });
  globalThis.requestAnimationFrame = (cb) => { const id = nextFrame++; frames.set(id, cb); return id; };
  globalThis.cancelAnimationFrame = (id) => frames.delete(id);
  globalThis.document.documentElement = { dataset: { theme: "dark" } };
  globalThis.document.body = new FakeNode("body");
  const docListeners = new Set();
  globalThis.document.addEventListener = (type) => docListeners.add(type);
  globalThis.document.removeEventListener = (type) => docListeners.delete(type);
  return { ops, frames, watching, docListeners, flush: () => { for (const [id, cb] of [...frames]) { frames.delete(id); cb(0); } } };
}

async function renderTreemap(links = [], sizes = [40, 30, 20], page = fakePage()) {
  const { render } = await import("../../web/js/panels/treemap.js");
  const raw = toFields([{ name: "name", kind: "text", values: ["alpha", "beta", "gamma"] }, { name: "size", kind: "number", values: sizes }]);
  const fields = computeFieldConfig(raw, { defaults: { links }, overrides: [] }, "treemap").fields;
  const host = new FakeNode("div");
  const ctx = { panel: { id: 3, type: "treemap", title: "Tiles", options: OPTIONS }, fields, names: displayNames(fields), zone: "utc", linkContext: () => ({}) };
  const handle = render(host, ctx);
  const root = host.children[0];
  const canvas = root.querySelector("canvas");
  const key = (k) => canvas.dispatch("keydown", { key: k, preventDefault() {} });
  return { ...page, host, handle, root, canvas, key, card: root.querySelector("[data-testid=\"treemap-3-tip\"]") };
}
const clears = (r) => r.ops.filter((o) => o[0] === "clearRect").length;

test("FE-112 render: two arrow keys before the frame give one draw in the frame", async () => {
  const r = await renderTreemap();
  r.flush();
  const before = clears(r);
  r.key("ArrowRight");
  r.key("ArrowRight");
  assert.equal(clears(r), before, "no draw before the frame");
  assert.equal(r.frames.size, 1, "one frame request");
  r.flush();
  assert.equal(clears(r), before + 1, "one draw in the frame");
});

test("FE-112 render: a layout that is not finite is an error of the panel, with no listener left (9.19l, section 2)", async () => {
  // Sizes with a ratio of 1e16 are inside the bounds of the sizes, and the layout has no finite edge for them.
  const page = fakePage();
  await assert.rejects(renderTreemap([], [1, 1e-16, 1e-16], page), { message: "The sizes are too far apart to draw." });
  assert.equal(page.watching.size, 0, "no observer");
  assert.equal(page.docListeners.size, 0, "no listener of the document");
  // A good panel observes its size and listens to the document until `destroy`.
  const r = await renderTreemap();
  assert.equal(r.watching.size, 1);
  assert.ok(r.docListeners.size >= 2);
  r.handle.destroy();
  assert.equal(r.watching.size, 0);
  assert.equal(r.docListeners.size, 0);
});

test("FE-112 render: the line of the cursor has the ink of the tile, not the colour --primary", async () => {
  const r = await renderTreemap();
  r.flush();
  r.key("ArrowRight");
  r.flush();
  const stroke = r.ops.filter((o) => o[0] === "strokeRect").at(-1);
  assert.ok(stroke, "the cursor line is drawn");
  const hook = JSON.parse(r.host.dataset.treemap);
  const tile = hook.nodes.find((n) => n[0] === r.root.querySelector("[data-testid=\"treemap-3-live\"]").textContent.split(".")[0]);
  assert.equal(stroke[1], readableTextOn(tile[6]));
});

test("FE-112 render: the card goes when the canvas loses the focus and comes back with the focus", async () => {
  const r = await renderTreemap();
  r.key("ArrowRight");
  assert.equal(r.card.hidden, false);
  r.canvas.dispatch("blur", {});
  assert.equal(r.card.hidden, true);
  r.canvas.dispatch("focus", {});
  assert.equal(r.card.hidden, false, "the card of the cursor shows again");
  r.handle.destroy();
});

test("FE-112 render: Escape in the menu of the links gives the focus back to the canvas, and destroy closes the menu", async () => {
  const r = await renderTreemap([{ title: "Open", url: "https://example.org/x", target_blank: false }]);
  r.key("ArrowRight");
  r.key("Enter");
  const menu = () => document.body.children.find((n) => n.getAttribute("role") === "menu");
  assert.ok(menu(), "the menu is open");
  menu().dispatch("keydown", { key: "Escape", preventDefault() {} });
  assert.equal(menu(), undefined);
  assert.equal(document.activeElement, r.canvas, "the focus is on the canvas");
  r.key("Escape");
  assert.equal(r.card.hidden, true, "the second Escape closes the card");
  r.key("Enter");
  assert.ok(menu());
  r.handle.destroy();
  assert.equal(menu(), undefined, "destroy closes the menu");
});

test("FE-112 sheet: the note of the rows that are not drawn has an opaque background token", () => {
  const css = readFileSync(new URL("../../web/css/panel-treemap.css", import.meta.url), "utf8");
  const rule = /\.tm__note \{([^}]*)\}/.exec(css)[1];
  assert.match(rule, /background: var\(--panel\);/);
  assert.ok(!/transparent|color-mix/.test(rule), "no alpha in the note background");
});
