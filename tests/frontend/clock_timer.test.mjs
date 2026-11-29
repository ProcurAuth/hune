// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-108 (9.19k, section 5): the scheduler of the clock panel. The test runs panels/clock.js with a fake document, a fake `setTimeout` and a fake
// `Date.now`. One timer serves all the clocks, its delay is `1000 - (now mod 1000) + 5`, it stops while the page is hidden and when the set is
// empty, a clock with `tick` = `dashboard` never joins the set, and `destroy()` can run two times.
import test from "node:test";
import assert from "node:assert/strict";
import { FakeNode, installFakeDom } from "./fake_dom.mjs";

installFakeDom();
let now = Date.UTC(2026, 6, 15, 13, 5, 9, 250);
const timers = new Map();
let nextId = 1;
const delays = [];
globalThis.setTimeout = (fn, ms) => {
  const id = nextId++;
  timers.set(id, fn);
  delays.push(ms);
  return id;
};
globalThis.clearTimeout = (id) => timers.delete(id);
Date.now = () => now;
const listeners = new Map();
const doc = globalThis.document;
doc.hidden = false;
doc.documentElement = { dataset: { theme: "dark" } };
doc.addEventListener = (t, fn) => listeners.set(t, [...(listeners.get(t) || []), fn]);
doc.removeEventListener = (t, fn) => listeners.set(t, (listeners.get(t) || []).filter((f) => f !== fn));
const count = (t) => (listeners.get(t) || []).length;
const fire = (t) => (listeners.get(t) || []).slice().forEach((fn) => fn({ type: t }));
const observers = [];
globalThis.ResizeObserver = class {
  constructor(cb) {
    this.cb = cb;
    observers.push(this);
  }
  observe() {}
  disconnect() {}
};
globalThis.getComputedStyle = () => ({ fontFamily: "Inter" });
Object.defineProperty(FakeNode.prototype, "classList", { configurable: true, get() { const n = this; return { toggle: (c, on) => { const rest = n.className.split(" ").filter((x) => x && x !== c); n.className = (on ? [...rest, c] : rest).join(" "); } }; } });
FakeNode.prototype.getContext = () => ({ measureText: (t) => ({ width: t.length * 50 }) });

const { render } = await import("../../web/js/panels/clock.js");

const OPT = {
  mode: "time", timezone: "utc", tick: "second", time_format: "HH:mm:ss", time_size: 20, time_bold: false, date_format: null, date_size: null, date_bold: false,
  zone_format: null, caption: null, target: null, count_unit: "dtdurations", edge_text: "00:00:00", font_mono: false, background: null,
};
const make = (o = {}, id = 1) => {
  const holder = new FakeNode("div");
  const instance = render(holder, { panel: { options: { ...OPT, ...o } }, key: id, zone: "utc", expand: (t) => t, label: "Clock" });
  const root = holder.children[0];
  return { holder, instance, root, data: () => JSON.parse(root.getAttribute("data-clock")), text: () => root.children.map((c) => c.textContent).join("|") };
};
const run = () => {
  const [[id, fn]] = [...timers];
  timers.delete(id);
  fn();
};

// The CPU time of the process in milliseconds: the number does not grow when other processes use the machine.
const cpuMs = () => { const u = process.cpuUsage(); return (u.user + u.system) / 1000; };

test("one timer serves three clocks, and its delay reaches the next second boundary plus 5 ms", () => {
  const a = make({}, 1);
  const b = make({ timezone: "Asia/Tokyo" }, 2);
  const c = make({ tick: "second", time_format: "HH:mm" }, 3);
  assert.equal(timers.size, 1);
  assert.equal(delays.at(-1), 1000 - 250 + 5);
  assert.deepEqual([a.text(), b.text(), c.text()], ["13:05:09", "22:05:09", "13:05"]);
  assert.deepEqual([a.data().running, b.data().running], [true, true]);
  now += 755;
  run();
  assert.deepEqual([a.text(), b.text(), c.text()], ["13:05:10", "22:05:10", "13:05"]);
  assert.equal(a.data().at, now);
  assert.equal(timers.size, 1);
  assert.equal(delays.at(-1), 1000 - 5 + 5, "the next delay follows the time of the wake");
  for (const x of [a, b, c]) x.instance.destroy();
  assert.equal(timers.size, 0);
  assert.equal(count("visibilitychange"), 0);
  assert.equal(count("hune-theme"), 0);
});

test("the timer stops while the page is hidden, and the clocks draw at once when it shows again", () => {
  now = Date.UTC(2026, 6, 15, 13, 5, 9, 250);
  const a = make({}, 1);
  const b = make({}, 2);
  assert.equal(timers.size, 1);
  doc.hidden = true;
  fire("visibilitychange");
  assert.equal(timers.size, 0, "no timer while hidden");
  now += 5000;
  assert.equal(a.text(), "13:05:09", "no draw while hidden");
  doc.hidden = false;
  fire("visibilitychange");
  assert.deepEqual([a.text(), b.text()], ["13:05:14", "13:05:14"]);
  assert.equal(timers.size, 1);
  a.instance.destroy();
  b.instance.destroy();
  assert.equal(timers.size, 0);
});

test("a clock that is hidden at its start draws once and starts no timer", () => {
  doc.hidden = true;
  const a = make({}, 1);
  assert.equal(a.text(), "13:05:14");
  assert.equal(timers.size, 0);
  doc.hidden = false;
  fire("visibilitychange");
  assert.equal(timers.size, 1);
  a.instance.destroy();
  assert.equal(timers.size, 0);
});

test("a clock with the tick `dashboard` never joins the set, and refresh() draws the time of that call", () => {
  const a = make({ tick: "dashboard" }, 1);
  assert.equal(timers.size, 0);
  assert.equal(count("visibilitychange"), 0);
  assert.equal(a.data().running, false);
  const before = a.text();
  now += 60000;
  assert.equal(a.text(), before);
  a.instance.refresh({});
  assert.notEqual(a.text(), before);
  assert.equal(a.data().at, now);
  a.instance.destroy();
});

test("refresh() with new options changes the tick, and a clock moves in and out of the set", () => {
  const a = make({ tick: "dashboard" }, 1);
  a.instance.refresh({ panel: { options: { ...OPT, tick: "second" } } });
  assert.equal(timers.size, 1);
  assert.equal(a.data().running, true);
  a.instance.refresh({ panel: { options: { ...OPT, tick: "dashboard" } } });
  assert.equal(timers.size, 0);
  assert.equal(count("visibilitychange"), 0);
  a.instance.destroy();
});

test("destroy() can run two times, and a destroyed clock does not draw", () => {
  const a = make({}, 1);
  const b = make({}, 2);
  a.instance.destroy();
  a.instance.destroy();
  assert.equal(timers.size, 1, "the other clock keeps the timer");
  now += 1000;
  run();
  assert.equal(b.data().at, now);
  b.instance.destroy();
  b.instance.destroy();
  assert.equal(timers.size, 0);
  assert.equal(count("visibilitychange"), 0);
});

test("a tick of 200 clocks takes 8 ms or less (best of 7)", () => {
  const all = Array.from({ length: 200 }, (_, i) => make({ timezone: ["Europe/Paris", "Asia/Tokyo", "utc", "America/New_York"][i % 4], date_format: "YYYY-MM-DD", zone_format: "offset" }, i + 1));
  assert.equal(timers.size, 1);
  let best = Infinity;
  for (let k = 0; k < 7; k++) {
    const t0 = cpuMs();
    for (let i = 0; i < 60; i++) {
      now += 1000;
      run();
    }
    best = Math.min(best, (cpuMs() - t0) / 60);
  }
  console.log(`# clock tick: ${best.toFixed(2)} ms for 200 clocks with a fake DOM (best of 7, CPU time)`);
  for (const x of all) x.instance.destroy();
  assert.equal(timers.size, 0);
  assert.ok(best < 8, `${best} ms`);
});

test("a clock whose node leaves the page leaves the set at the next wake, and it joins again when the node returns", () => {
  now = Date.UTC(2026, 6, 15, 13, 5, 9, 250);
  const a = make({}, 1);
  const b = make({}, 2);
  assert.equal(timers.size, 1);
  // The edit mode keeps the frame of a panel that the draft changed, out of the page (9.19k, section 5, rule 8).
  a.root.isConnected = false;
  now += 755;
  run();
  assert.equal(a.text(), "13:05:09", "the detached clock draws no more");
  assert.equal(b.text(), "13:05:10");
  assert.equal(timers.size, 1, "the clock in the page keeps the timer");
  b.root.isConnected = false;
  now += 1000;
  run();
  assert.equal(timers.size, 0, "no timer when no clock is in the page");
  assert.equal(count("visibilitychange"), 0, "and no listener");
  // The node returns: the observer reports its size and the clock joins the set again.
  a.root.isConnected = true;
  observers[observers.length - 2].cb([{ contentRect: { width: 100, height: 50 } }]);
  assert.equal(timers.size, 1);
  now += 1000;
  run();
  assert.equal(a.text(), "13:05:12");
  a.instance.destroy();
  b.instance.destroy();
  assert.equal(timers.size, 0);
});
