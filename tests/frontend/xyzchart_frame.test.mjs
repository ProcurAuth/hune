// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-128 (9.19o, 4.33m): the 3-D chart panel with a fake DOM. The elements and their names, the draw on a frame after a change only, the drag with
// `pointercancel`, the wheel with and without `mouse_wheel_zoom`, the keys and the buttons, the card with hostile names, the cap, the errors, the
// view that a new draw keeps, and the leak case: after `destroy()` no listener, no observer, no frame and no captured pointer stay.
import test from "node:test";
import assert from "node:assert/strict";
import { FakeNode, installFakeDom } from "./fake_dom.mjs";
import { MAX_XYZ_POINTS, START_VIEW, camera, projectPoints, readPoints } from "../../web/js/xyz_model.js";

installFakeDom();
globalThis.document.documentElement = new FakeNode("html");
let box = { w: 600, h: 400 };
const ops = [];
let frames = new Map();
let frameId = 0;
let cancelled = 0;
const observers = [];
const docListeners = new Map();
const captured = new Set();
Object.defineProperty(FakeNode.prototype, "classList", { configurable: true, get() { return { add() {}, remove() {}, contains() { return false; }, toggle() {} }; } });
FakeNode.prototype.getBoundingClientRect = function getBoundingClientRect() { return { left: 0, top: 0, width: box.w, height: box.h }; };
FakeNode.prototype.getContext = function getContext() {
  const g = { fillStyle: "#000000", strokeStyle: "#000000" };
  for (const m of ["setTransform", "clearRect", "beginPath", "moveTo", "lineTo", "stroke", "fill", "arc", "fillText"]) g[m] = (...args) => ops.push([m, ...args]);
  g.measureText = (s) => ({ width: String(s).length * 6 });
  return g;
};
FakeNode.prototype.setPointerCapture = function setPointerCapture(id) { captured.add(id); };
FakeNode.prototype.releasePointerCapture = function releasePointerCapture(id) { captured.delete(id); };
FakeNode.prototype.hasPointerCapture = function hasPointerCapture(id) { return captured.has(id); };
FakeNode.prototype.removeEventListener = function removeEventListener(type, fn) {
  this.listeners.set(type, (this.listeners.get(type) || []).filter((f) => f !== fn));
};
const listenerCount = (root) => [root, ...root.all()].reduce((n, node) => n + [...node.listeners.values()].reduce((m, l) => m + l.length, 0), 0);
globalThis.document.addEventListener = (type, fn) => docListeners.set(type, [...(docListeners.get(type) || []), fn]);
globalThis.document.removeEventListener = (type, fn) => docListeners.set(type, (docListeners.get(type) || []).filter((f) => f !== fn));
const docCount = () => [...docListeners.values()].reduce((n, l) => n + l.length, 0);
globalThis.window = { devicePixelRatio: 1 };
globalThis.getComputedStyle = () => ({ getPropertyValue: () => "#123456", fontFamily: "Inter" });
globalThis.requestAnimationFrame = (fn) => {
  frameId += 1;
  frames.set(frameId, fn);
  return frameId;
};
globalThis.cancelAnimationFrame = (id) => {
  if (frames.delete(id)) cancelled += 1;
};
const flush = () => {
  const list = [...frames.values()];
  frames = new Map();
  for (const fn of list) fn();
};
globalThis.ResizeObserver = class {
  constructor(cb) { this.cb = cb; this.live = true; observers.push(this); }
  observe() {}
  disconnect() { this.live = false; }
};

const num = (name, values, config = {}) => ({ name, kind: "number", values: Float64Array.from(values, (v) => v ?? NaN), nulls: Uint8Array.from(values, (v) => (v === null ? 1 : 0)), config });
const txt = (name, values) => ({ name, kind: "text", values, config: {} });
const OPTIONS = { x_field: null, y_field: null, z_field: null, point_scale: 5, mouse_wheel_zoom: true };

let counter = 0;
async function draw(fields, options = OPTIONS, extra = {}) {
  ops.length = 0;
  frames = new Map();
  captured.clear();
  const { render } = await import("../../web/js/panels/xyzchart.js");
  const host = new FakeNode("div");
  const panel = { id: 7, type: "xyzchart", title: "<b>Cube</b>", options };
  const handle = render(host, { panel, fields, names: fields.map((f) => f.name), zone: "utc", key: `k${(counter += 1)}`, ...extra });
  return { host, handle, root: host.children[0] };
}
const hook = (host) => JSON.parse(host.dataset.xyzchart);
const sample = (n = 50) => [
  num("a", Array.from({ length: n }, (_, i) => (i * 7) % 11)),
  num("b", Array.from({ length: n }, (_, i) => (i * 5) % 13)),
  num("c", Array.from({ length: n }, (_, i) => (i * 3) % 17)),
];

test("FE-128: the elements, their names, the hook and the draw", async () => {
  const { host, handle, root } = await draw(sample());
  const canvas = root.querySelector(".xyz__canvas");
  assert.equal(canvas.getAttribute("role"), "img");
  assert.equal(canvas.getAttribute("aria-label"), "<b>Cube</b>, 3-D chart with 50 points");
  assert.equal(canvas.tabIndex, 0);
  const desc = root.querySelector("[data-testid=xyzchart-7-desc]");
  assert.equal(canvas.getAttribute("aria-describedby"), desc.getAttribute("id"));
  assert.match(desc.textContent, /^x: a, 0 to 10\. y: b, 0 to 12\. z: c, 0 to 16\. View: azimuth 45 degrees, elevation 14 degrees\.$/);
  const bar = root.querySelector("[data-testid=xyzchart-7-controls]");
  assert.equal(bar.getAttribute("role"), "toolbar");
  assert.equal(bar.getAttribute("aria-label"), "View controls");
  const labels = bar.children.map((b) => b.getAttribute("aria-label"));
  assert.deepEqual(labels, ["Rotate left", "Rotate right", "Rotate up", "Rotate down", "Zoom in", "Zoom out", "Reset view"]);
  assert.ok(bar.children.every((b) => b.tag === "button" && b.getAttribute("type") === "button"));
  const h = hook(host);
  assert.equal(h.points, 50);
  assert.equal(h.skipped, 0);
  assert.equal(h.drawn, 50);
  assert.deepEqual(h.view, { az: 45, el: 14, dist: 4 });
  assert.equal(h.corners.length, 8);
  assert.equal(h.draws, 1);
  assert.equal(h.ticks.length, 3);
  assert.equal(ops.filter((o) => o[0] === "arc").length, 50);
  assert.equal(ops.filter((o) => o[0] === "fill").length, 50);
  // At the start view the reset button is on and each other button is on: no end is reached.
  assert.ok(bar.children.every((b) => !b.disabled && b.getAttribute("aria-disabled") === null));
  assert.equal(frames.size, 0, "a chart at rest asks for no frame");
  handle.destroy();
});

test("FE-128: a change asks for one frame at most, and the keys and the buttons change the view", async () => {
  const { host, handle, root } = await draw(sample());
  const canvas = root.querySelector(".xyz__canvas");
  const key = (k, extra = {}) => {
    let prevented = false;
    canvas.dispatch("keydown", { key: k, preventDefault: () => { prevented = true; }, ...extra });
    return prevented;
  };
  assert.equal(key("ArrowLeft"), true);
  assert.equal(key("ArrowLeft"), true);
  assert.equal(frames.size, 1, "two changes, one frame");
  flush();
  assert.deepEqual(hook(host).view, { az: 55, el: 14, dist: 4 });
  assert.equal(hook(host).draws, 2);
  key("ArrowDown");
  key("+");
  flush();
  assert.deepEqual(hook(host).view, { az: 55, el: 19, dist: 3.2 });
  assert.equal(key("a"), false);
  assert.equal(key("ArrowLeft", { ctrlKey: true }), false);
  assert.equal(frames.size, 0);
  key("0");
  flush();
  assert.deepEqual(hook(host).view, START_VIEW);
  // A button does what its key does.
  for (const [id, want] of [["left", { az: 50, el: 14, dist: 4 }], ["reset", START_VIEW], ["up", { az: 45, el: 9, dist: 4 }], ["reset", START_VIEW], ["out", { az: 45, el: 14, dist: 5 }]]) {
    root.querySelector(`[data-testid=xyzchart-7-${id}]`).dispatch("click");
    flush();
    assert.deepEqual(hook(host).view, want, id);
  }
  // Escape removes the card and asks for no change of the view.
  key("Escape");
  handle.destroy();
});

test("FE-128: a button is off at an end of the view", async () => {
  const { host, handle, root } = await draw(sample());
  const btn = (id) => root.querySelector(`[data-testid=xyzchart-7-${id}]`);
  for (let i = 0; i < 20; i++) btn("down").dispatch("click");
  flush();
  assert.equal(hook(host).view.el, 89);
  assert.equal(btn("down").getAttribute("aria-disabled"), "true");
  assert.equal(btn("up").getAttribute("aria-disabled"), null);
  assert.equal(btn("down").disabled, false, "a button that is off keeps the focus");
  for (let i = 0; i < 12; i++) {
    btn("in").dispatch("click");
    flush();
  }
  assert.equal(hook(host).view.dist, 1.2);
  assert.equal(btn("in").getAttribute("aria-disabled"), "true");
  assert.equal(btn("reset").getAttribute("aria-disabled"), null);
  btn("down").dispatch("click");
  flush();
  assert.equal(hook(host).view.dist, 1.2);
  assert.equal(hook(host).view.el, 89);
  handle.destroy();
});

test("FE-128: a drag turns the view, and `pointercancel` ends it and releases the pointer", async () => {
  const { host, handle, root } = await draw(sample());
  const canvas = root.querySelector(".xyz__canvas");
  canvas.dispatch("pointerdown", { button: 0, pointerId: 3, clientX: 100, clientY: 100 });
  assert.ok(captured.has(3));
  canvas.dispatch("pointermove", { pointerId: 3, clientX: 200, clientY: 150 });
  flush();
  const v = hook(host).view;
  assert.equal(v.az, 5);
  assert.equal(v.el, 34);
  canvas.dispatch("pointercancel", { pointerId: 3 });
  assert.equal(captured.size, 0, "the pointer is released");
  canvas.dispatch("pointermove", { pointerId: 3, clientX: 400, clientY: 400, clientTop: 0 });
  flush();
  assert.deepEqual(hook(host).view, v, "a move after the end changes nothing");
  // A second pointer does not take the drag of the first.
  canvas.dispatch("pointerdown", { button: 0, pointerId: 7, clientX: 0, clientY: 0 });
  canvas.dispatch("pointerdown", { button: 0, pointerId: 8, clientX: 50, clientY: 50 });
  assert.deepEqual([...captured], [7]);
  canvas.dispatch("pointerup", { pointerId: 7 });
  assert.equal(captured.size, 0);
  // Another button does not start a drag.
  canvas.dispatch("pointerdown", { button: 2, pointerId: 4, clientX: 0, clientY: 0 });
  assert.equal(captured.size, 0);
  // A drag that ends with `pointerup` releases the pointer. With `lostpointercapture` the browser has released it: the drag ends too.
  canvas.dispatch("pointerdown", { button: 0, pointerId: 5, clientX: 0, clientY: 0 });
  canvas.dispatch("pointerup", { pointerId: 5 });
  assert.equal(captured.size, 0);
  canvas.dispatch("pointerdown", { button: 0, pointerId: 6, clientX: 0, clientY: 0 });
  captured.clear();
  canvas.dispatch("lostpointercapture", { pointerId: 6 });
  canvas.dispatch("pointermove", { pointerId: 6, clientX: 300, clientY: 300 });
  flush();
  assert.deepEqual(hook(host).view, v);
  handle.destroy();
});

test("FE-128: the wheel zooms with `mouse_wheel_zoom` and leaves the page alone without it", async () => {
  const on = await draw(sample());
  const canvas = on.root.querySelector(".xyz__canvas");
  let prevented = 0;
  canvas.dispatch("wheel", { deltaY: -100, preventDefault: () => { prevented += 1; } });
  flush();
  assert.equal(prevented, 1);
  assert.ok(Math.abs(hook(on.host).view.dist - 4 / 1.1) < 0.01);
  on.handle.destroy();
  const off = await draw(sample(), { ...OPTIONS, mouse_wheel_zoom: false });
  assert.equal((off.root.querySelector(".xyz__canvas").listeners.get("wheel") || []).length, 0, "no listener for the wheel");
  off.handle.destroy();
});

test("FE-128: the card lists x, y and z with textContent, and hostile names stay text", async () => {
  const HOSTILE = ["<img src=x onerror=alert(1)>", "</div><script>alert(1)</script>", "${__all}"];
  const fields = [
    num(HOSTILE[0], [1, 2, 3, 4], { unit: "bytes", decimals: 1 }),
    num(HOSTILE[1], [4, 3, 2, 1]),
    num(HOSTILE[2], [1, 3, 2, 4]),
  ];
  const { host, handle, root } = await draw(fields);
  const canvas = root.querySelector(".xyz__canvas");
  const proj = projectPoints(camera(START_VIEW, box.w, box.h), readPoints(fields[0], fields[1], fields[2], 4), 5);
  const target = [...proj.order].at(-1);
  canvas.dispatch("pointermove", { clientX: proj.sx[target], clientY: proj.sy[target] });
  const card = root.querySelector(".xyz__card");
  assert.equal(card.hidden, false);
  const rows = card.querySelectorAll(".xyz__row").map((r) => [r.children[0].textContent, r.children[1].textContent]);
  assert.deepEqual(rows.map((r) => r[0]), HOSTILE);
  assert.equal(rows[0][1], `${[1, 2, 3, 4][target]}.0 B`);
  assert.ok(!card.all().some((n) => n.tag === "img" || n.tag === "script"), "no element from a text");
  // The ring of the picked point comes with the next frame, and the card goes away on leave and on Escape.
  flush();
  assert.ok(ops.some((o) => o[0] === "arc" && o[3] > 0), "the ring");
  canvas.dispatch("pointerleave", {});
  assert.equal(card.hidden, true);
  canvas.dispatch("pointermove", { clientX: proj.sx[target], clientY: proj.sy[target] });
  assert.equal(card.hidden, false);
  canvas.dispatch("keydown", { key: "Escape", preventDefault() {} });
  assert.equal(card.hidden, true);
  // A drag hides the card.
  canvas.dispatch("pointermove", { clientX: proj.sx[target], clientY: proj.sy[target] });
  canvas.dispatch("pointerdown", { button: 0, pointerId: 1, clientX: 0, clientY: 0 });
  assert.equal(card.hidden, true);
  canvas.dispatch("pointerup", { pointerId: 1 });
  assert.equal(hook(host).points, 4);
  handle.destroy();
});

test("FE-128: the cap is counted before any value is read, and the errors and the notes have the texts of 9.19o", async () => {
  const many = { name: "a", kind: "number", get values() { return { length: MAX_XYZ_POINTS + 1 }; }, config: {} };
  const over = await draw([many, num("b", [1]), num("c", [1])]);
  assert.equal(over.handle.state, "data-limit");
  assert.equal(over.root.textContent, "Too many points: 20,001. The limit is 20,000.");
  assert.equal(ops.length, 0);
  assert.deepEqual(hook(over.host), { points: 0, skipped: 0, limit: 20001 });
  const at = await draw(Array.from({ length: 3 }, (_, i) => num("abc"[i], Array.from({ length: MAX_XYZ_POINTS }, (_, r) => (r * (i + 3)) % 101))));
  assert.equal(at.handle.state, undefined);
  assert.equal(hook(at.host).points, MAX_XYZ_POINTS);
  assert.equal(hook(at.host).drawn, MAX_XYZ_POINTS);
  at.handle.destroy();
  await assert.rejects(draw([num("a", [1]), num("b", [2]), txt("s", ["x"])]), /The data needs three fields of the kind number or time\. It has 2\./);
  await assert.rejects(draw(sample(), { ...OPTIONS, y_field: "nope" }), /No field has the name nope\./);
  await assert.rejects(draw([...sample(), txt("s", Array(50).fill("x"))], { ...OPTIONS, z_field: "s" }), /The z field s is not a number or time field\./);
  const skipped = await draw([num("a", [1, null, 3]), num("b", [1, 2, 3]), num("c", [1, 2, NaN])]);
  assert.equal(skipped.handle.note, "2 rows have no valid position.");
  assert.equal(hook(skipped.host).skipped, 2);
  assert.equal(skipped.root.querySelector("[data-testid=xyzchart-7-skip]").textContent, "2 rows have no valid position.");
  skipped.handle.destroy();
  const none = await draw([num("a", [null]), num("b", [1]), num("c", [1])]);
  assert.equal(none.handle.state, "empty");
  assert.match(none.root.textContent, /No data/);
});

test("FE-128: a new draw of the same panel keeps the view, and a new panel starts at the start view", async () => {
  const first = await draw(sample(), OPTIONS, { key: "k1", linkContext: () => ({ dashboardUid: "d1" }) });
  first.root.querySelector("[data-testid=xyzchart-7-left]").dispatch("click");
  first.root.querySelector("[data-testid=xyzchart-7-in]").dispatch("click");
  flush();
  const kept = hook(first.host).view;
  first.handle.destroy();
  const again = await draw(sample(), OPTIONS, { key: "k1", linkContext: () => ({ dashboardUid: "d1" }) });
  assert.deepEqual(hook(again.host).view, kept);
  again.handle.destroy();
  const other = await draw(sample(), OPTIONS, { key: "k2", linkContext: () => ({ dashboardUid: "d1" }) });
  assert.deepEqual(hook(other.host).view, START_VIEW);
  other.handle.destroy();
});

test("FE-128: the leak case: after destroy no listener, observer, frame or captured pointer stays", async () => {
  const docBefore = docCount();
  const { handle, root } = await draw(sample());
  assert.ok(listenerCount(root) > 10);
  assert.ok(docCount() > docBefore, "the page listens to the theme and to the return to the page");
  const live = () => observers.filter((o) => o.live).length;
  assert.ok(live() >= 1);
  const canvas = root.querySelector(".xyz__canvas");
  canvas.dispatch("keydown", { key: "ArrowLeft", preventDefault() {} });
  canvas.dispatch("pointerdown", { button: 0, pointerId: 9, clientX: 0, clientY: 0 });
  assert.equal(frames.size, 1);
  assert.equal(captured.size, 1);
  const before = cancelled;
  handle.destroy();
  assert.equal(listenerCount(root), 0, "no listener on the elements");
  assert.equal(docCount(), docBefore, "no listener on the document");
  assert.equal(live(), 0, "no observer");
  assert.equal(frames.size, 0, "no frame that waits");
  assert.equal(cancelled, before + 1);
  assert.equal(captured.size, 0, "no captured pointer");
  assert.equal(root.parent, null);
  // A frame that was already queued does nothing after the end.
  const opsBefore = ops.length;
  flush();
  assert.equal(ops.length, opsBefore);
});

test("FE-129: each listener that the panel adds has its removal in destroy, and the modules have no timer that repeats", async () => {
  const { readFileSync } = await import("node:fs");
  const read = (p) => readFileSync(new URL(p, import.meta.url), "utf8").replace(/\/\/.*$/gm, "");
  for (const file of ["../../web/js/panels/xyzchart.js", "../../web/js/xyz_model.js"]) {
    const src = read(file);
    assert.ok(!/\binnerHTML\b|\bouterHTML\b|insertAdjacentHTML|\beval\s*\(|new\s+Function\b|setInterval|setTimeout/.test(src), file);
  }
  const src = read("../../web/js/panels/xyzchart.js");
  const added = [...src.matchAll(/(\w+)\.addEventListener\("([\w-]+)"/g)].map((m) => `${m[1]}:${m[2]}`);
  const removed = new Set([...src.matchAll(/(\w+)\.removeEventListener\("([\w-]+)"/g)].map((m) => `${m[1]}:${m[2]}`));
  assert.ok(added.length >= 9);
  for (const a of added) assert.ok(removed.has(a), `${a} has a removeEventListener`);
  assert.ok(/for \(const \[b, fn\] of clicks\) b\.removeEventListener\("click", fn\)/.test(src), "the buttons");
  // The panel makes text with textContent and fillText only: no node from the data is made with markup.
  assert.ok(!/\.html\s*=|createContextualFragment|DOMParser/.test(src));
});
