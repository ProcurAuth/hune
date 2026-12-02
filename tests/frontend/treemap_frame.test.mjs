// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-112 (9.19l, sections 1, 3, 5 and 6): the panel with a fake DOM. The cells of ClickHouse Dash (a tint, a label with the name and the size),
// the card under the pointer, the cursor of the keys, the card that goes when the map loses the focus, the focus that comes back from the
// menu, the colours of a new theme and the legend of "Others". Each test fails on the base commit: there the panel drew on a canvas.
import test from "node:test";
import assert from "node:assert/strict";
import { computeFieldConfig } from "../../web/js/fields.js";
import { displayNames } from "../../web/js/names.js";
import { FakeNode, installFakeDom } from "./fake_dom.mjs";
import { toFields } from "./helpers.mjs";

const OPTIONS = { tiling: "squarify", label_field: null, size_field: null, color_field: null, group_field: null, label_fields: [], path_separator: null };

function fakePage() {
  installFakeDom();
  const frames = new Map();
  let nextFrame = 1;
  Object.defineProperty(FakeNode.prototype, "clientWidth", { configurable: true, get() { return 800; } });
  Object.defineProperty(FakeNode.prototype, "clientHeight", { configurable: true, get() { return 400; } });
  Object.defineProperty(FakeNode.prototype, "classList", {
    configurable: true,
    get() {
      const node = this;
      const list = () => node.className.split(/\s+/).filter(Boolean);
      return {
        add: (c) => { if (!list().includes(c)) node.className = [...list(), c].join(" "); },
        remove: (c) => { node.className = list().filter((x) => x !== c).join(" "); },
        toggle: (c, on) => { if (on ?? !list().includes(c)) { if (!list().includes(c)) node.className = [...list(), c].join(" "); } else node.className = list().filter((x) => x !== c).join(" "); },
        contains: (c) => list().includes(c),
      };
    },
  });
  FakeNode.prototype.closest = function closest(sel) {
    for (let n = this; n instanceof FakeNode; n = n.parent) if (n.matches(sel, null)) return n;
    return null;
  };
  Object.defineProperty(FakeNode.prototype, "isConnected", { configurable: true, get() { return this.parent !== null; } });
  FakeNode.prototype.removeEventListener = function removeEventListener(type, fn) { this.listeners.set(type, (this.listeners.get(type) || []).filter((f) => f !== fn)); };
  globalThis.Element = FakeNode;
  globalThis.window = { devicePixelRatio: 1, innerWidth: 1000, innerHeight: 800 };
  const watching = new Set();
  globalThis.ResizeObserver = class { observe() { watching.add(this); } disconnect() { watching.delete(this); } };
  globalThis.requestAnimationFrame = (cb) => { const id = nextFrame++; frames.set(id, cb); return id; };
  globalThis.cancelAnimationFrame = (id) => frames.delete(id);
  globalThis.document.documentElement = { dataset: { theme: "dark" } };
  globalThis.document.body = new FakeNode("body");
  globalThis.document.createDocumentFragment = () => new FakeNode("fragment");
  const docListeners = new Map();
  globalThis.document.addEventListener = (type, fn) => docListeners.set(type, fn);
  globalThis.document.removeEventListener = (type) => docListeners.delete(type);
  // The style of a node keeps the custom properties, so that a test can read the colour of a cell.
  const style = Object.getOwnPropertyDescriptor(FakeNode.prototype, "style");
  if (!style) {
    Object.defineProperty(FakeNode.prototype, "style", {
      configurable: true,
      get() { return (this._style ||= { props: new Map(), setProperty(k, v) { this.props.set(k, v); }, getPropertyValue(k) { return this.props.get(k) || ""; } }); },
      set(_) {},
    });
  }
  return { frames, watching, docListeners, flush: () => { for (const [id, cb] of [...frames]) { frames.delete(id); cb(0); } } };
}

async function renderTreemap({ links = [], names = ["alpha", "beta", "gamma"], sizes = [40, 30, 20], page = fakePage() } = {}) {
  const { render } = await import("../../web/js/panels/treemap.js");
  const raw = toFields([{ name: "name", kind: "text", values: names }, { name: "size", kind: "number", values: sizes }]);
  const fields = computeFieldConfig(raw, { defaults: { links }, overrides: [] }, "treemap").fields;
  const host = new FakeNode("div");
  const ctx = { panel: { id: 3, type: "treemap", title: "Tiles", options: OPTIONS }, fields, names: displayNames(fields), zone: "utc", linkContext: () => ({}) };
  const handle = render(host, ctx);
  const root = host.children[0];
  const map = root.querySelector(".tm__map");
  const key = (k) => map.dispatch("keydown", { key: k, preventDefault() {} });
  const cells = () => map.querySelectorAll(".tm__node");
  const cellOf = (name) => cells().find((c) => c.querySelector(".tm__name").textContent === name);
  return { ...page, host, handle, root, map, key, cells, cellOf, card: root.querySelector("[data-testid=\"treemap-3-tip\"]"), hook: () => JSON.parse(host.dataset.treemap) };
}

test("FE-112 render: one cell for each node, with the tint of the colour of its value, the name and the size", async () => {
  const r = await renderTreemap();
  assert.equal(r.map.getAttribute("role"), "img");
  assert.equal(r.map.tabIndex, 0);
  assert.equal(r.map.getAttribute("aria-label"), "Tiles, treemap with 3 tiles");
  const hook = r.hook();
  assert.equal(hook.cells, 3);
  assert.equal(r.cells().length, 3);
  const alpha = r.cellOf("alpha");
  assert.equal(alpha.className, "tm__node is-tile is-terminal");
  assert.equal(alpha.querySelector(".tm__size").textContent, "40");
  // The default thresholds: red from 80 is not reached, so the colour is the green of the base step.
  assert.equal(alpha.style.getPropertyValue("--tm-cell").toUpperCase(), "#73BF69");
  assert.deepEqual(hook.nodes.map((n) => [n[0], n[5], n[6].toUpperCase()]), [["alpha", "tile", "#73BF69"], ["beta", "tile", "#73BF69"], ["gamma", "tile", "#73BF69"]]);
  assert.match(alpha.style.left, /^\d+\.\d\dpx$/);
  r.handle.destroy();
});

test("FE-112 render: the pointer marks the cell and shows the card with the path, the size and the share", async () => {
  const r = await renderTreemap();
  const beta = r.cellOf("beta");
  r.map.dispatch("pointermove", { target: beta.querySelector(".tm__name"), clientX: 100, clientY: 100 });
  assert.equal(beta.classList.contains("is-hovered"), true);
  assert.equal(r.card.hidden, false);
  assert.deepEqual(r.card.children.map((c) => c.textContent), ["beta", "30 · 33.3%"]);
  r.map.dispatch("pointerleave", {});
  assert.equal(r.card.hidden, true);
  assert.equal(beta.classList.contains("is-hovered"), false);
  r.handle.destroy();
});

test("FE-112 render: the keys move the cursor, mark its cell and tell the live region; Escape hides the card", async () => {
  const r = await renderTreemap();
  r.key("ArrowRight");
  assert.equal(r.cellOf("alpha").classList.contains("is-cursor"), true);
  r.key("ArrowRight");
  assert.equal(r.cellOf("alpha").classList.contains("is-cursor"), false);
  assert.equal(r.cellOf("beta").classList.contains("is-cursor"), true);
  assert.equal(r.root.querySelector("[data-testid=\"treemap-3-live\"]").textContent, "beta. 30 · 33.3%");
  assert.equal(r.card.hidden, false);
  r.key("Escape");
  assert.equal(r.card.hidden, true);
  r.handle.destroy();
});

test("FE-112 render: the card goes when the map loses the focus and comes back with the focus", async () => {
  const r = await renderTreemap();
  r.key("ArrowRight");
  assert.equal(r.card.hidden, false);
  r.map.dispatch("blur", {});
  assert.equal(r.card.hidden, true);
  r.map.dispatch("focus", {});
  assert.equal(r.card.hidden, false, "the card of the cursor shows again");
  r.handle.destroy();
});

test("FE-112 render: Escape in the menu of the links gives the focus back to the map, and destroy closes the menu", async () => {
  const r = await renderTreemap({ links: [{ title: "Open", url: "https://example.org/x", target_blank: false }] });
  r.key("ArrowRight");
  r.key("Enter");
  const menu = () => document.body.children.find((n) => n.getAttribute("role") === "menu");
  assert.ok(menu(), "the menu is open");
  menu().dispatch("keydown", { key: "Escape", preventDefault() {} });
  assert.equal(menu(), undefined);
  assert.equal(document.activeElement, r.map, "the focus is on the map");
  r.key(" ");
  assert.ok(menu(), "Space opens the menu too");
  r.handle.destroy();
  assert.equal(menu(), undefined, "destroy closes the menu");
});

test("FE-112 render: a new theme gives the light shade to each tile in the next frame, and destroy removes the observer and the listeners", async () => {
  const r = await renderTreemap();
  assert.equal(r.watching.size, 1);
  assert.ok(r.docListeners.has("hune-theme") && r.docListeners.has("hune-shown"));
  r.flush();
  const before = r.cellOf("alpha");
  document.documentElement.dataset.theme = "light";
  r.docListeners.get("hune-theme")();
  assert.equal(before.style.getPropertyValue("--tm-cell").toUpperCase(), "#73BF69", "no change before the frame");
  r.flush();
  assert.equal(r.cellOf("alpha"), before, "the theme keeps the cells");
  assert.equal(before.style.getPropertyValue("--tm-cell").toUpperCase(), "#56A64B", "the light shade of green");
  assert.equal(r.hook().nodes[0][6].toUpperCase(), "#56A64B");
  r.handle.destroy();
  assert.equal(r.watching.size, 0);
  assert.equal(r.docListeners.size, 0);
  assert.equal(r.frames.size, 0, "no frame callback waits");
});

test("FE-112 render: Others of the first level is a hatched cell and has a legend with its count and its size; the note is in the footer", async () => {
  const names = ["big", ...Array.from({ length: 5 }, (_, i) => `small${i}`), "none"];
  const r = await renderTreemap({ names, sizes: [1000, 1, 1, 1, 1, 1, null] });
  const other = r.cells().find((c) => c.classList.contains("is-other"));
  assert.ok(other, "an Others cell");
  assert.equal(other.querySelector(".tm__name").textContent, "Others");
  assert.equal(other.querySelector(".tm__meta").textContent, "5 tiles");
  const legend = r.root.querySelector(".tm__legend");
  // The scale of the default thresholds comes first (9.19l, section 3, rule 11), then Others.
  assert.deepEqual(legend.querySelectorAll(".tm__item span").map((s) => s.textContent), ["", "< 80", "", "80+", "", "Others", "5 tiles · 5"]);
  const footer = r.root.querySelector(".tm__footer");
  assert.equal(footer.hidden, false);
  assert.equal(footer.querySelector("[data-testid=\"treemap-3-skip\"]").textContent, "1 row has no size and 0 rows have the size 0. They are not drawn.");
  assert.equal(r.hook().others, 1);
  r.handle.destroy();
});
