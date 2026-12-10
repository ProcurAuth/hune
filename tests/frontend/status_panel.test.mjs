// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-101: the status card in a fake DOM (9.19j): the text, the two lists, the ink of the named colours, the JSON of data-status, the title of a line,
// the errors and the cap, hostile names, the theme, the removal of the observer and of the listener, and the time budget.
import assert from "node:assert/strict";
import test from "node:test";
import { timingTest } from "./timing.mjs";
import { NAMED, NAMED_LIGHT, relativeLuminance, resolveFill } from "../../web/js/colors.js";
import { computeFieldConfig } from "../../web/js/fields.js";
import { baseDisplayNames, displayNames } from "../../web/js/names.js";
import { render, inkOf } from "../../web/js/panels/status.js";
import { combine } from "../../web/js/queries.js";
import { buildCard } from "../../web/js/status_model.js";
import { FakeNode, installFakeDom } from "./fake_dom.mjs";

installFakeDom();
const recorder = () => {
  const props = {};
  return { props, setProperty: (k, v) => { props[k] = v; } };
};
document.createElement = (tag) => {
  const node = new FakeNode(tag);
  node.style = recorder();
  return node;
};
document.documentElement = { dataset: { theme: "dark" } };
document.addEventListener = (type, fn) => {
  document.handlers ??= new Map();
  document.handlers.set(type, [...(document.handlers.get(type) || []), fn]);
};
document.removeEventListener = (type, fn) => document.handlers?.set(type, (document.handlers.get(type) || []).filter((f) => f !== fn));
let observers = [];
globalThis.ResizeObserver = class {
  constructor(fn) { this.fn = fn; this.live = true; observers.push(this); }
  observe(target) { this.targets = [...(this.targets || []), target]; }
  disconnect() { this.live = false; }
};

const numberField = (name, values) => ({
  name, type: "Float64", kind: "number", values: Float64Array.from(values, (v) => (v === null ? NaN : v)), nulls: Uint8Array.from(values, (v) => (v === null ? 1 : 0)), config: {},
});
const textField = (name, values) => ({ name, type: "String", kind: "text", values, config: {} });

function ctxOf(raw, { show = "problems", spec = { defaults: {}, overrides: [] }, fieldsPattern = null, title = "Cluster" } = {}) {
  const { fields } = computeFieldConfig(raw, spec, "status");
  return {
    panel: { id: 1, type: "status", title, options: { reduce: { calc: "last", fields: fieldsPattern, values: false }, show } },
    fields, names: displayNames(fields), baseNames: baseDisplayNames(fields), zone: "utc", key: "1",
  };
}
const draw = (ctx) => {
  const host = new FakeNode("div");
  const handle = render(host, ctx);
  return { host, handle, root: host.querySelector('[data-testid="status-1"]') };
};
const texts = (root, id) => root.querySelectorAll(`[data-testid="${id}"]`).map((n) => n.textContent);

test("FE-101: the card has the count line, the lines of the items in trouble, worst first, and the data-status JSON", () => {
  const { root } = draw(ctxOf([numberField("cpu", [10, 95]), numberField("mem", [10, 20]), numberField("disk", [1, 99.5])]));
  assert.equal(texts(root, "status-1-count")[0], "2 of 3 items in trouble");
  assert.deepEqual(texts(root, "status-item-1"), ["cpu - 95", "disk - 99.5"]);
  assert.equal(root.getAttribute("role"), "region");
  assert.equal(root.getAttribute("aria-label"), "Cluster, status card");
  assert.equal(root.getAttribute("aria-live"), "off");
  assert.equal(root.querySelector('[data-testid="status-1-rest"]'), null);
  const d = JSON.parse(root.dataset.status);
  assert.deepEqual([d.items, d.trouble, d.show, d.worst, d.tabstop], [3, 2, "problems", "cpu", false]);
  assert.deepEqual(d.lines, [["cpu", "95", 1], ["disk", "99.5", 1]]);
  assert.equal(d.fill, "#F2495C");
  assert.equal(d.ink, "#000000");
  assert.equal(root.style.props["--status-fill"], "#F2495C");
  // The title of a line holds its full text.
  assert.equal(root.querySelectorAll(".status__item")[0].getAttribute("title"), "cpu - 95");
  // A card with no item in trouble has the count line only.
  const calm = draw(ctxOf([numberField("a", [1]), numberField("b", [2])])).root;
  assert.equal(texts(calm, "status-1-count")[0], "0 of 2 items in trouble");
  assert.equal(calm.querySelectorAll(".status__item").length, 0);
  assert.equal(calm.querySelector('[data-testid="status-1-list"]'), null);
});

test("FE-101: with show all, two lists with their labels hold the items in trouble and the others", () => {
  const { root } = draw(ctxOf([numberField("a", [1]), numberField("b", [95]), numberField("c", [2])], { show: "all" }));
  const first = root.querySelector('[data-testid="status-1-list"]');
  const rest = root.querySelector('[data-testid="status-1-rest"]');
  assert.equal(first.getAttribute("aria-label"), "In trouble");
  assert.equal(rest.getAttribute("aria-label"), "Not in trouble");
  assert.deepEqual(first.querySelectorAll(".status__item").map((n) => n.textContent), ["b - 95"]);
  assert.deepEqual(rest.querySelectorAll(".status__item").map((n) => n.textContent), ["a - 1", "c - 2"]);
});

test("FE-101: worse_when low sets the rank per field, and an item with no number is listed with No data or no_value", () => {
  const spec = {
    defaults: { no_value: "n/a" },
    overrides: [{ match: { by: "name", value: "free" }, set: { worse_when: "low", thresholds: { mode: "absolute", steps: [{ value: null, color: "red" }, { value: 10, color: "orange" }, { value: 20, color: "green" }] } } }],
  };
  const { root } = draw(ctxOf([numberField("cpu", [50]), numberField("free", [4]), numberField("gone", [null])], { spec }));
  const d = JSON.parse(root.dataset.status);
  assert.deepEqual(d.lines.map((l) => l[0]), ["free", "gone"]);
  assert.deepEqual(d.lines.map((l) => l[1]), ["4", "n/a"]);
  assert.equal(d.worst, "free");
  const plain = draw(ctxOf([numberField("gone", [null])])).root;
  assert.equal(texts(plain, "status-item-1")[0], "gone - No data");
});

test("FE-101: the ink of each named colour has 4.5:1 with the fill, in both themes", () => {
  const contrast = (a, b) => {
    const [x, y] = [relativeLuminance(a), relativeLuminance(b)];
    return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
  };
  let n = 0;
  for (const token of Object.keys(NAMED)) {
    for (const dark of [true, false]) {
      const fill = resolveFill(token, dark);
      assert.ok(contrast(fill, inkOf(fill)) >= 4.5, `${token} ${dark}`);
      n++;
    }
  }
  assert.equal(n, 60);
  assert.equal(Object.keys(NAMED_LIGHT).length, 30);
  assert.equal(inkOf("transparent"), "var(--text)");
  assert.equal(inkOf("rgba(10, 20, 30, 0.5)"), "var(--text)");
  assert.equal(inkOf(null), "var(--text)");
});

test("FE-101: the theme changes the fill of a named colour", () => {
  const spec = { defaults: { thresholds: { mode: "absolute", steps: [{ value: null, color: "green" }, { value: 5, color: "dark-green" }] } }, overrides: [] };
  document.documentElement.dataset.theme = "dark";
  const { root } = draw(ctxOf([numberField("a", [1])], { spec }));
  assert.equal(root.style.props["--status-fill"], NAMED.green);
  document.documentElement.dataset.theme = "light";
  for (const fn of document.handlers.get("hune-theme") || []) fn();
  assert.equal(root.style.props["--status-fill"], NAMED_LIGHT.green);
  document.documentElement.dataset.theme = "dark";
});

test("FE-101: the errors and the cap use the exact texts", () => {
  assert.throws(() => draw(ctxOf([numberField("a", [1]), textField("host", ["x"])], { fieldsPattern: "/./" })), { message: "The field host is not a number field." });
  assert.throws(() => draw(ctxOf([textField("host", ["x"])])), { message: "The data has no number field." });
  const many = (n) => Array.from({ length: n }, (_, i) => numberField(`f${i}`, [i % 100]));
  const ok = draw(ctxOf(many(200)));
  assert.ok(ok.root);
  assert.equal(JSON.parse(ok.root.dataset.status).items, 200);
  const over = draw(ctxOf(many(201)));
  assert.equal(over.root, null);
  assert.equal(over.handle.state, "data-limit");
  const note = over.host.querySelector('[data-testid="status-1-note"]');
  assert.equal(note.textContent, "Too many items: 201. The limit is 200.");
  assert.equal(note.getAttribute("role"), "note");
});

test("FE-101: a hostile name stays text", () => {
  const evil = "<img src=x onerror=alert(1)>";
  const spec = { defaults: {}, overrides: [{ match: { by: "name", value: evil }, set: { display_name: evil } }] };
  const { root } = draw(ctxOf([numberField(evil, [95])], { spec, title: evil }));
  assert.equal(root.querySelectorAll("img").length, 0);
  assert.equal(texts(root, "status-item-1")[0], `${evil} - 95`);
  assert.equal(root.getAttribute("aria-label"), `${evil}, status card`);
});

test("FE-101: destroy removes the card, the observer and the listener of the theme", () => {
  observers = [];
  document.handlers = new Map();
  const { host, handle } = draw(ctxOf([numberField("a", [1])]));
  assert.equal(observers.length, 1);
  assert.equal(document.handlers.get("hune-theme").length, 1);
  handle.destroy();
  assert.equal(observers[0].live, false);
  assert.equal(document.handlers.get("hune-theme").length, 0);
  assert.equal(host.querySelector(".status"), null);
});

test("FE-101: the callback of the observer reads the layout before it writes, in both directions of the size", () => {
  for (const [client, scroll, tab] of [[80, 500, "0"], [300, 300, null]]) {
    observers = [];
    const { root } = draw(ctxOf([numberField("a", [95])]));
    const log = [];
    for (const name of ["clientHeight", "scrollHeight"]) Object.defineProperty(root, name, { configurable: true, get() { log.push(`read:${name}`); return name === "clientHeight" ? client : scroll; } });
    const set = root.style.setProperty;
    root.style.setProperty = (k, v) => { log.push(`write:${k}`); set(k, v); };
    for (const name of ["setAttribute", "removeAttribute"]) {
      const fn = root[name].bind(root);
      root[name] = (...args) => { log.push(`write:${name}`); fn(...args); };
    }
    observers[0].fn();
    const firstWrite = log.findIndex((e) => e.startsWith("write:"));
    const lastRead = log.map((e) => e.startsWith("read:")).lastIndexOf(true);
    assert.ok(lastRead >= 0, `the callback reads the size: ${log}`);
    assert.ok(firstWrite === -1 || lastRead < firstWrite, `a layout read follows a write: ${log}`);
    assert.equal(root.getAttribute("tabindex"), tab);
  }
});

test("FE-101: the one observer watches the host and the content block, so a font that loads and changes the height checks the tab stop", () => {
  observers = [];
  const { host, root } = draw(ctxOf([numberField("a", [95])]));
  assert.equal(observers.length, 1);
  assert.deepEqual(observers[0].targets, [host, root.querySelector(".status__body")]);
});

timingTest("FE-101: the model takes 20 ms or less and the draw 60 ms or less for 200 items", () => {
  const fields = Array.from({ length: 200 }, (_, i) => numberField(`field ${i}`, [i % 100, (i * 7) % 100]));
  const ctx = ctxOf(fields, { show: "all" });
  const best = (fn) => {
    for (let i = 0; i < 2; i++) fn();
    let min = Infinity;
    for (let i = 0; i < 7; i++) {
      const t = performance.now();
      fn();
      min = Math.min(min, performance.now() - t);
    }
    return min;
  };
  const entries = Array.from({ length: 200 }, (_, i) => ({ name: `n${i}`, text: String(i), steps: 3, index: i % 3, worse: i % 2 ? "low" : "high", color: "#73BF69", badColor: "#F2495C" }));
  const model = best(() => buildCard(entries, "all"));
  const drawn = best(() => draw(ctx));
  console.log(`status: model ${model.toFixed(2)} ms, draw ${drawn.toFixed(2)} ms for 200 items`);
  assert.ok(model <= 20, `model ${model} ms`);
  assert.ok(drawn <= 60, `draw ${drawn} ms`);
});

test("FE-101: the fields of several queries come one after the other for a status panel, as for a stat (9.22a)", () => {
  const lists = [{ ref: "A", fields: [numberField("a", [1])] }, { ref: "B", fields: [numberField("b", [2]), numberField("c", [3])] }];
  assert.deepEqual(combine("status", lists).map((f) => f.name), ["a", "b", "c"]);
  assert.deepEqual(combine("status", lists), combine("stat", lists));
});
