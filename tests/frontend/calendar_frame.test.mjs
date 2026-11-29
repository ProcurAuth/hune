// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-124 (9.19n, 4.35): the constants against the table of 4.35, and the panel with a fake DOM: the states `data-limit` and `empty`, the hook, the card
// with a hostile name as text, the listeners and the frame request after `destroy`, the table "Days", and the keys.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { CALENDAR_MAX_CELL, CALENDAR_MIN_CELL, MAX_CALENDAR_DAYS, MAX_CALENDAR_ROWS } from "../../web/js/calendar_model.js";
import { FakeNode, installFakeDom } from "./fake_dom.mjs";

const spec = readFileSync(new URL("../../docs/02-format-and-storage.md", import.meta.url), "utf8");
const DAY = 86400000;
const OPTS = {
  calc: "total", range: "panel", week_start: "sunday",
  color: { mode: "scheme", scheme: "greens", fill: "dark-green", scale: "exponential", exponent: 0.5, steps: 4, reverse: false, min: 0, max: null },
  hide_le: 0, cell_gap: 3, show_month_labels: true, show_weekday_labels: true, show_legend: true, tooltip: { mode: "single" },
};
const time = (values) => ({ kind: "time", name: "time", values: Float64Array.from(values), nulls: new Uint8Array(values.length), config: {} });
const num = (name, values, config = {}) => ({ kind: "number", name, values: Float64Array.from(values), nulls: new Uint8Array(values.length), config });

test("FE-124: the constants are the rows of the table of 4.35", () => {
  for (const [name, value] of [["MAX_CALENDAR_ROWS", MAX_CALENDAR_ROWS], ["MAX_CALENDAR_DAYS", MAX_CALENDAR_DAYS], ["CALENDAR_MIN_CELL", CALENDAR_MIN_CELL], ["CALENDAR_MAX_CELL", CALENDAR_MAX_CELL]]) {
    assert.match(spec, new RegExp(`\\| \`${name}\` \\| ${value.toLocaleString("en-US").replace(/,/g, ",")} \\|`), name);
  }
  assert.deepEqual([MAX_CALENDAR_ROWS, MAX_CALENDAR_DAYS, CALENDAR_MIN_CELL, CALENDAR_MAX_CELL], [500000, 3660, 8, 64]);
});

function fakePage({ w = 800, h = 400 } = {}) {
  installFakeDom();
  const ops = [];
  const added = [];
  const removed = [];
  const frames = new Map();
  const media = new Set();
  const observers = [];
  const reads = { n: 0 };
  let nextFrame = 1;
  Object.defineProperty(FakeNode.prototype, "clientWidth", { configurable: true, get() { reads.n += 1; return w; } });
  Object.defineProperty(FakeNode.prototype, "clientHeight", { configurable: true, get() { reads.n += 1; return h; } });
  FakeNode.prototype.getContext = function getContext() {
    const g = { ops };
    Object.defineProperty(g, "strokeStyle", { set(v) { ops.push(["strokeStyle", v]); } });
    for (const m of ["setTransform", "clearRect", "beginPath", "fill", "stroke", "save", "restore", "clip", "rect", "roundRect", "fillText"]) g[m] = (...args) => ops.push([m, ...args]);
    return g;
  };
  Object.defineProperty(FakeNode.prototype, "classList", { configurable: true, get() { return { toggle() {}, add() {}, remove() {}, contains: () => false }; } });
  FakeNode.prototype.removeEventListener = function removeEventListener(type, fn) { removed.push([this.tag, type]); this.listeners.set(type, (this.listeners.get(type) || []).filter((f) => f !== fn)); };
  const add = FakeNode.prototype.addEventListener;
  FakeNode.prototype.addEventListener = function addEventListener(type, fn) { added.push([this.tag, type]); return add.call(this, type, fn); };
  globalThis.window = { devicePixelRatio: 1 };
  globalThis.getComputedStyle = () => ({ getPropertyValue: (name) => (name === "--focus-ring-color" ? "#00ff00" : "#123456"), fontFamily: "sans-serif" });
  globalThis.matchMedia = () => {
    const fns = new Set();
    return { addEventListener: (_t, fn) => { fns.add(fn); media.add(fn); }, removeEventListener: (_t, fn) => { fns.delete(fn); media.delete(fn); } };
  };
  globalThis.ResizeObserver = class { constructor(cb) { observers.push(cb); } observe() {} disconnect() {} };
  globalThis.window = { devicePixelRatio: 1, innerWidth: 1000, innerHeight: 800 };
  globalThis.document.body = new FakeNode("body");
  FakeNode.prototype.closest = () => null;
  Object.defineProperty(FakeNode.prototype, "isConnected", { configurable: true, get() { return this.parent !== null; } });
  globalThis.requestAnimationFrame = (cb) => { const id = nextFrame++; frames.set(id, cb); return id; };
  globalThis.cancelAnimationFrame = (id) => frames.delete(id);
  const docListeners = new Set();
  globalThis.document.documentElement = { dataset: { theme: "dark" } };
  globalThis.document.addEventListener = (type) => docListeners.add(type);
  globalThis.document.removeEventListener = (type) => docListeners.delete(type);
  return { ops, added, removed, frames, docListeners, media, observers, reads, flush: () => { for (const [id, cb] of [...frames]) { frames.delete(id); cb(0); } } };
}

async function renderCalendar(fields, names, options = OPTS, size = {}, extra = {}) {
  const page = fakePage(size);
  const { render } = await import("../../web/js/panels/calendar_heatmap.js");
  const host = new FakeNode("div");
  const panel = { id: 9, type: "calendar_heatmap", title: "<b>Days</b>", options };
  const from = Date.UTC(2026, 2, 1);
  const handle = render(host, { panel, fields, names, zone: "utc", linkContext: () => ({ from, to: from + 31 * DAY - 1, dashboardUid: "d" }), ...extra });
  return { ...page, host, handle };
}

test("FE-124 render: the states data-limit and empty, with the text of the message and no canvas", async () => {
  const times = [Date.UTC(2026, 2, 1, 10)];
  // 3,661 days: the message, the state, role note, no canvas.
  const many = await renderCalendar([time(times), num("value", [1])], ["time", "value"], OPTS, {}, { linkContext: () => ({ from: Date.UTC(2026, 0, 1), to: Date.UTC(2026, 0, 1) + 3661 * DAY - 60000, dashboardUid: "d" }) });
  assert.equal(many.handle.state, "data-limit");
  const note = many.host.querySelector("[data-testid=\"calendar-9-note\"]");
  assert.equal(note.textContent, "Too many days: 3,661. The limit is 3,660. Use a shorter time range.");
  assert.equal(note.getAttribute("role"), "note");
  assert.equal(many.host.querySelector("canvas"), null);
  // A frame with no kept row.
  const empty = await renderCalendar([time([NaN]), num("value", [1])], ["time", "value"], { ...OPTS, range: "panel" });
  assert.equal(empty.handle.state, "empty");
  // A kept row outside the range of the panel: the grid of the range with no value day (9.19n, section 2, rule 4). The panel is ready and has no legend.
  const outside = await renderCalendar([time([Date.UTC(2026, 6, 1)]), num("value", [1])], ["time", "value"], { ...OPTS, range: "panel" });
  assert.equal(outside.handle.state, undefined);
  outside.flush();
  const hook = JSON.parse(outside.host.dataset.calendar);
  assert.deepEqual([hook.first, hook.last, hook.days, hook.value_days, hook.legend], ["2026-03-01", "2026-03-31", 31, 0, null]);
  assert.equal(outside.host.querySelector(".cal__legend").hidden, true);
  assert.equal(outside.host.querySelector("[data-testid=\"calendar-9-desc\"]").textContent, "31 days from 2026-03-01 to 2026-03-31. 0 days have a value.");
  // A day whose sum passes the largest number is an error of the frame (9.19n, section 1, rule 7).
  await assert.rejects(async () => { const { render } = await import("../../web/js/panels/calendar_heatmap.js"); installFakeDom(); const t = Date.UTC(2026, 2, 1, 10); render(new FakeNode("div"), { panel: { id: 1, options: OPTS }, fields: [time([t, t + 1000]), num("value", [1e308, 1e308])], names: ["time", "value"], zone: "utc", linkContext: () => ({ from: Date.UTC(2026, 2, 1), to: Date.UTC(2026, 2, 31), dashboardUid: "d" }) }); }, /The values of a day are too large to add up\./);
  // A missing column is an error of the frame.
  await assert.rejects(async () => { const { render } = await import("../../web/js/panels/calendar_heatmap.js"); installFakeDom(); render(new FakeNode("div"), { panel: { id: 1, options: OPTS }, fields: [num("value", [1])], names: ["value"], zone: "utc" }); }, /The data has no time column\./);
});

test("FE-124 render: the hook, the card with a hostile name as text, the table Days, the keys and the end of the panel", async () => {
  const EVIL = "<img src=x onerror=alert(1)>";
  const t0 = Date.UTC(2026, 2, 1, 10);
  const days = 31;
  const fields = [time(Array.from({ length: days }, (_, i) => t0 + i * DAY)), num(EVIL, Array.from({ length: days }, (_, i) => (i % 5 === 0 ? 0 : i)), { unit: "none" })];
  const r = await renderCalendar(fields, ["time", EVIL]);
  r.flush();
  const hook = JSON.parse(r.host.dataset.calendar);
  assert.deepEqual([hook.first, hook.last, hook.days, hook.weeks, hook.calc, hook.steps, hook.gap], ["2026-03-01", "2026-03-31", 31, 5, "total", 4, 3]);
  assert.equal(hook.scroll, false);
  assert.equal(hook.value_days, 24, "the days of 0 are empty days");
  assert.equal(hook.cells[0][0], "2026-03-02");
  // The size of the box 800 x 400, five weeks: 8 px and more, 64 px at most.
  assert.ok(hook.size >= 8 && hook.size <= 64);
  const root = r.host.children[0];
  const scroller = root.querySelector(".cal__scroll");
  assert.equal(scroller.getAttribute("role"), "img");
  assert.equal(scroller.getAttribute("aria-label"), "<b>Days</b>, calendar heatmap");
  assert.equal(root.querySelector("[data-testid=\"calendar-9-desc\"]").textContent, "31 days from 2026-03-01 to 2026-03-31. 24 days have a value. The highest value is 29 on 2026-03-30.");
  // The legend: Less, 4 swatches, More, the maximum.
  assert.deepEqual(root.querySelector(".cal__legend").children.map((c) => c.textContent).filter(Boolean), ["Less", "More", "Max: 29"]);
  assert.equal(root.querySelectorAll(".cal__swatch").length, 4);
  // The keys: the first focus puts the active day on the last day, and the card shows it with the text of the name.
  scroller.dispatch("focus", {});
  const card = root.querySelector(".cal__card");
  assert.equal(card.hidden, false);
  // A focus after a press of the pointer does not set the active day.
  scroller.dispatch("blur", {});
  scroller.dispatch("pointerdown", {});
  scroller.dispatch("focus", {});
  assert.equal(card.hidden, true);
  scroller.dispatch("blur", {});
  scroller.dispatch("focus", {});
  assert.equal(card.querySelector(".cal__head").textContent, "2026-03-31");
  assert.equal(card.querySelector(".cal__name").textContent, EVIL);
  assert.ok(!card.all().some((n) => n.tag === "img" || n.tag === "script"), "no element from a text");
  const key = (k) => { let prevented = false; scroller.dispatch("keydown", { key: k, preventDefault: () => (prevented = true) }); return prevented; };
  assert.equal(key("ArrowUp"), true);
  assert.equal(card.querySelector(".cal__head").textContent, "2026-03-30");
  key("Home");
  assert.equal(card.querySelector(".cal__head").textContent, "2026-03-01");
  assert.equal(card.querySelector(".cal__value").textContent, "0", "a day at hide_le keeps its value in the card");
  key("Escape");
  assert.equal(card.hidden, true);
  assert.equal(key("x"), false, "another key is not handled");
  // Escape hides the card and keeps the active day: the next key moves from it (9.19n, section 6, rule 3).
  key("ArrowRight");
  assert.equal(card.hidden, false);
  assert.equal(card.querySelector(".cal__head").textContent, "2026-03-08");
  // The table "Days": one row for each value day.
  const table = r.handle.table();
  assert.deepEqual([table.id, table.title, table.headers, table.rows.length, table.rows[0], table.rows.at(-1)], ["days", "Days", ["Day", EVIL], 24, ["2026-03-02", "1"], ["2026-03-30", "29"]]);
  // The end of the panel: each listener that the panel added is removed, and no frame request stays.
  r.flush();
  const before = r.docListeners.size;
  assert.ok(before >= 2);
  r.handle.destroy();
  assert.equal(r.docListeners.size, 0, "the listeners of the document");
  assert.equal(r.frames.size, 0, "no frame request");
  for (const type of ["pointermove", "pointerleave", "click", "scroll", "keydown", "pointerdown", "focus", "blur"]) assert.ok(r.removed.some(([, t]) => t === type), `${type} is removed`);
  assert.equal(r.added.length, r.removed.length, "the same number of adds and removes");
});

test("FE-124 render: hover shows the card of a day, hidden shows none, and a modifier key does nothing", async () => {
  const t0 = Date.UTC(2026, 2, 1, 10);
  const fields = [time(Array.from({ length: 31 }, (_, i) => t0 + i * DAY)), num("n", Array.from({ length: 31 }, (_, i) => i + 1))];
  const r = await renderCalendar(fields, ["time", "n"]);
  r.flush();
  const hook = JSON.parse(r.host.dataset.calendar);
  const canvas = r.host.querySelector("canvas");
  // The day 0 (1 March, the row 0 of the Sunday start): the cell at (28, 20) and its size.
  canvas.dispatch("pointermove", { clientX: 28 + 1, clientY: 20 + 1 });
  const card = r.host.querySelector(".cal__card");
  assert.equal(card.hidden, false);
  assert.equal(card.querySelector(".cal__head").textContent, "2026-03-01");
  assert.equal(card.querySelector(".cal__value").textContent, "1");
  canvas.dispatch("pointermove", { clientX: 28 + hook.size + hook.gap + 1, clientY: 20 + 1 });
  assert.equal(card.querySelector(".cal__head").textContent, "2026-03-08", "the next column is the next week");
  canvas.dispatch("pointerleave", {});
  assert.equal(card.hidden, true);
  const scroller = r.host.querySelector(".cal__scroll");
  let prevented = false;
  scroller.dispatch("keydown", { key: "ArrowUp", ctrlKey: true, preventDefault: () => (prevented = true) });
  assert.equal(prevented, false);
  const hidden = await renderCalendar(fields, ["time", "n"], { ...OPTS, tooltip: { mode: "hidden" } });
  hidden.host.querySelector("canvas").dispatch("pointermove", { clientX: 30, clientY: 22 });
  assert.equal(hidden.host.querySelector(".cal__card").hidden, true);
  r.handle.destroy();
  hidden.handle.destroy();
});

// The finding lot of the review: the focus ring token, the live region, the menu, the pixel ratio and the resize callback.
const manyDays = () => {
  const t0 = Date.UTC(2026, 2, 1, 10);
  return [time(Array.from({ length: 31 }, (_, i) => t0 + i * DAY)), num("value", Array.from({ length: 31 }, (_, i) => i + 1), { links: [{ title: "A", url: "https://example.org/a", target_blank: false }, { title: "B", url: "https://example.org/b", target_blank: false }] })];
};
const keyOf = (node) => (k) => node.dispatch("keydown", { key: k, preventDefault() {} });

test("FE-124 render: the ring of the active day has the focus ring colour of 9.26, not the colour --primary", async () => {
  const r = await renderCalendar(manyDays(), ["time", "value"]);
  const scroller = r.host.children[0].querySelector(".cal__scroll");
  scroller.dispatch("focus", {});
  r.flush();
  const strokes = r.ops.filter((o) => o[0] === "strokeStyle").map((o) => o[1]);
  assert.ok(strokes.includes("#00ff00"), `the strokes: ${strokes}`);
  assert.ok(readFileSync(new URL("../../web/css/panel-calendar.css", import.meta.url), "utf8").includes("outline: 2px solid var(--focus-ring-color)"), "the outline of the region");
  assert.ok(!readFileSync(new URL("../../web/css/panel-calendar.css", import.meta.url), "utf8").includes("--primary"), "no --primary in the sheet");
});

test("FE-124 render: a polite live region gives the day and its value after a key", async () => {
  const r = await renderCalendar(manyDays(), ["time", "value"]);
  const root = r.host.children[0];
  const live = root.querySelector("[data-testid=\"calendar-9-live\"]");
  assert.ok(live, "the live region exists");
  assert.equal(live.getAttribute("aria-live"), "polite");
  const scroller = root.querySelector(".cal__scroll");
  scroller.dispatch("focus", {});
  assert.equal(live.textContent, "2026-03-31. value: 31");
  keyOf(scroller)("ArrowUp");
  assert.equal(live.textContent, "2026-03-30. value: 30");
});

test("FE-124 render: Escape in the menu of several links gives the focus back to the region, and destroy closes the menu", async () => {
  const r = await renderCalendar(manyDays(), ["time", "value"]);
  const scroller = r.host.children[0].querySelector(".cal__scroll");
  scroller.dispatch("focus", {});
  keyOf(scroller)("Enter");
  const menu = () => document.body.children.find((n) => n.getAttribute("role") === "menu");
  assert.ok(menu(), "the menu is open");
  menu().dispatch("keydown", { key: "Escape", preventDefault() {} });
  assert.equal(menu(), undefined, "Escape closes the menu");
  assert.equal(document.activeElement, scroller, "the focus is on the region");
  keyOf(scroller)("Enter");
  assert.ok(menu(), "the menu is open again");
  r.handle.destroy();
  assert.equal(menu(), undefined, "destroy closes the menu");
  assert.equal(r.docListeners.size, 0, "no listener of the menu stays on the document");
});

test("FE-124 render: the pixel ratio listener makes a new draw, and destroy removes it", async () => {
  const r = await renderCalendar(manyDays(), ["time", "value"]);
  assert.equal(r.media.size, 1, "one listener after render");
  r.flush();
  const before = r.ops.filter((o) => o[0] === "clearRect").length;
  [...r.media][0]();
  r.flush();
  assert.equal(r.ops.filter((o) => o[0] === "clearRect").length, before + 1, "one new draw");
  r.handle.destroy();
  assert.equal(r.media.size, 0, "no listener after destroy");
});

test("FE-124 render: the resize callback reads no layout and asks one frame", async () => {
  const r = await renderCalendar(manyDays(), ["time", "value"]);
  r.flush();
  const draws = r.ops.filter((o) => o[0] === "clearRect").length;
  r.reads.n = 0;
  r.observers[0]();
  r.observers[0]();
  assert.equal(r.reads.n, 0, "no layout read in the callback");
  assert.equal(r.frames.size, 1, "one frame request for two callbacks");
  assert.equal(r.ops.filter((o) => o[0] === "clearRect").length, draws, "no draw before the frame");
  r.flush();
  assert.equal(r.ops.filter((o) => o[0] === "clearRect").length, draws + 1, "one draw in the frame");
});
