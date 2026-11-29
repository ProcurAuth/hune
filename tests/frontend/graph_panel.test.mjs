// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-119 (9.19m): the panel of the service graph on a fake DOM. A hostile id stays text and is never an id attribute, the card has 32 rows at most,
// a field with hide_from.tooltip has no row in the card of an edge, the keys move the one tab stop, Enter pins the card, a cap gives the state
// `data-limit`, and the panel makes no timer, no frame callback and no listener on the window or the document.
import test from "node:test";
import assert from "node:assert/strict";
import { FakeNode, installFakeDom } from "./fake_dom.mjs";

installFakeDom();
const listeners = [];
const timers = [];
globalThis.document.documentElement = new FakeNode("html");
globalThis.document.addEventListener = (...a) => listeners.push(["document", ...a]);
globalThis.window = { addEventListener: (...a) => listeners.push(["window", ...a]), devicePixelRatio: 1 };
const realSetTimeout = globalThis.setTimeout;
globalThis.setTimeout = (...a) => (timers.push(a), realSetTimeout(...a));
globalThis.requestAnimationFrame = (...a) => (timers.push(["frame"]), 0);
globalThis.console.warn = () => {};

const { render } = await import("../../web/js/panels/service_graph.js");
const { framesToFields } = await import("../../web/js/frame.js");

const text = (name, values) => ({ name, type: "String", kind: "text" });
function fieldsOf(columns, values) {
  return framesToFields({ columns, values });
}
const col = (name, kind) => ({ name, type: kind === "text" ? "String" : "Float64", kind });
const OPTIONS = { source_field: null, target_field: null, color_field: null, label_field: null };

function mount(fields, options = OPTIONS, extra = {}) {
  const host = new FakeNode("div");
  const names = fields.map((f) => f.name);
  const ctx = { panel: { id: 7, title: "Calls", options }, fields, names, zone: "utc", key: `k${Math.random()}`, linkContext: () => ({ dashboardUid: "u" }), ...extra };
  const handle = render(host, ctx);
  const root = host.querySelector('[data-testid="graph-7"]');
  return { host, handle, root, names };
}
// The fake selector engine has no `^=`, and the SVG nodes keep their class in the attribute: these helpers read both.
const classes = (n) => `${n.className} ${n.getAttribute("class") || ""}`.split(/\s+/);
const byClass = (root, c) => root.all().filter((n) => classes(n).includes(c));
const nodes = (root) => root.all().filter((n) => n.dataset.node !== undefined);
const edgeOf = (root, k) => root.all().find((n) => n.dataset.edge === String(k));
const click = (n, key) => ({ target: n, key, preventDefault() {} });

test("FE-119: a hostile id stays text, and no element has an id attribute", () => {
  const evil = "<img src=x onerror=alert(1)>";
  const f = fieldsOf([col("source", "text"), col("target", "text")], [[evil, "a"], ["b", evil]]);
  const { root, host } = mount(f);
  const all = root.all();
  assert.equal(all.filter((n) => n.tag === "img").length, 0);
  assert.equal(all.filter((n) => n.hasAttribute("id")).length, 0, "no id attribute");
  const labels = byClass(root, "sg__id").map((n) => n.textContent);
  assert.ok(labels.includes(`<img src=x onerror=aler…`) || labels.some((l) => l.startsWith("<img src=x")), JSON.stringify(labels));
  const names = nodes(root).map((n) => n.getAttribute("aria-label"));
  assert.ok(names.some((n) => n.startsWith(`${evil}, `)), JSON.stringify(names));
  assert.equal(JSON.parse(host.dataset.graph).nodes, 3);
});

test("FE-119: the card of a node has 32 rows at most and the line of the rest", () => {
  const rows = Array.from({ length: 40 }, (_, i) => `t${i}`);
  const f = fieldsOf([col("source", "text"), col("target", "text")], [rows.map(() => "hub"), rows]);
  const { root } = mount(f);
  const hub = nodes(root).find((n) => n.getAttribute("aria-label").startsWith("hub, "));
  root.dispatch("focusin", { target: hub });
  const card = root.querySelector('[data-testid="graph-7-card"]');
  assert.equal(card.hidden, false);
  assert.equal(byClass(card, "sg__row").length, 32);
  assert.equal(byClass(card, "sg__more")[0].textContent, "11 more");
});

test("FE-119: the card of an edge has a row for each field, but not for a field with hide_from.tooltip", () => {
  const f = fieldsOf([col("source", "text"), col("target", "text"), col("calls", "number")], [["a"], ["b"], [5]]);
  f[2].config = { hide_from: { legend: false, tooltip: true, viz: false } };
  const { root } = mount(f);
  const edge = edgeOf(root, 0);
  root.dispatch("pointermove", { target: byClass(edge, "sg__hit")[0], clientX: 3, clientY: 3 });
  const rows = byClass(root.querySelector('[data-testid="graph-7-card"]'), "sg__row").map((r) => r.textContent);
  assert.deepEqual(rows, ["sourcea", "targetb"]);
});

test("FE-119: the keys move the one tab stop, and Enter and Escape pin and close the card", () => {
  const f = fieldsOf([col("source", "text"), col("target", "text")], [["gateway", "gateway", "orders", "orders", "users"], ["orders", "users", "db1", "billing", "db1"]]);
  const { root } = mount(f);
  const list = nodes(root);
  const stops = () => list.filter((n) => n.getAttribute("tabindex") === "0").length;
  assert.equal(stops(), 1);
  const at = (id) => list.findIndex((n) => n.getAttribute("aria-label").startsWith(`${id}, `));
  assert.equal(list[0].getAttribute("tabindex"), "0", "the first node of the picture order is active");
  root.dispatch("keydown", click(list[at("gateway")], "ArrowRight"));
  assert.equal(globalThis.document.activeElement, list[at("orders")]);
  assert.equal(list[at("orders")].getAttribute("tabindex"), "0");
  assert.equal(stops(), 1);
  root.dispatch("keydown", click(list[at("orders")], "ArrowDown"));
  assert.equal(globalThis.document.activeElement, list[at("users")]);
  root.dispatch("keydown", click(list[at("users")], "End"));
  assert.equal(globalThis.document.activeElement, list[list.length - 1]);
  root.dispatch("keydown", click(list[at("orders")], "Enter"));
  assert.equal(list[at("orders")].getAttribute("aria-expanded"), "true");
  assert.equal(root.querySelector('[data-testid="graph-7-card"]').hidden, false);
  root.dispatch("keydown", click(list[at("orders")], "Escape"));
  assert.equal(list[at("orders")].getAttribute("aria-expanded"), "false");
  assert.equal(root.querySelector('[data-testid="graph-7-card"]').hidden, true);
  // A key with no target does nothing, and the default of the browser stays (the region scrolls). Left from the gateway has no target.
  const before = globalThis.document.activeElement;
  let prevented = false;
  root.dispatch("keydown", { target: list[at("gateway")], key: "ArrowLeft", preventDefault() { prevented = true; } });
  assert.equal(globalThis.document.activeElement, before);
  assert.equal(prevented, false);
});

test("FE-119: a cap gives the state data-limit with the message and no picture", () => {
  const rows = Array.from({ length: 1001 }, (_, i) => `a${i}`);
  const f = fieldsOf([col("source", "text"), col("target", "text")], [rows, rows.map((r) => `b${r}`)]);
  const { host, handle, root } = mount(f);
  assert.equal(handle.state, "data-limit");
  assert.equal(root.querySelector('[data-testid="graph-7-note"]').textContent, "Too many edges: 1,001. The limit is 1,000.");
  assert.equal(root.querySelector("svg"), null);
  assert.equal(JSON.parse(host.dataset.graph).limit, "edges");
});

test("FE-119: the panel makes no timer, no frame callback and no listener on the window or the document", () => {
  assert.deepEqual(listeners, []);
  assert.deepEqual(timers, []);
});

test("FE-119: an error of the data is an exception of the panel", () => {
  const f = fieldsOf([col("x", "text"), col("target", "text")], [["a"], ["b"]]);
  assert.throws(() => mount(f), /The data has no source field: name it source, or choose the field in the options\./);
});
