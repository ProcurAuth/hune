// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-109 (9.19k, sections 1, 4 and 7): the DOM of the clock panel with a fake document. Each text is a text node (`textContent`), the root has
// its role, its name and its attributes, no element comes from a hostile text, and the automatic size follows the formula of 9.19k for 30 boxes.
import { readFileSync } from "node:fs";
import test from "node:test";
import assert from "node:assert/strict";
import { FakeNode, installFakeDom } from "./fake_dom.mjs";

installFakeDom();
globalThis.setTimeout = () => 1;
globalThis.clearTimeout = () => {};
Date.now = () => Date.UTC(2026, 6, 15, 13, 5, 9, 250);
const doc = globalThis.document;
doc.hidden = false;
doc.documentElement = { dataset: { theme: "dark" } };
doc.addEventListener = () => {};
doc.removeEventListener = () => {};
const observers = [];
globalThis.ResizeObserver = class {
  constructor(cb) { this.cb = cb; observers.push(this); }
  observe() {}
  disconnect() {}
};
globalThis.getComputedStyle = () => ({ fontFamily: "Inter" });
Object.defineProperty(FakeNode.prototype, "classList", {
  configurable: true,
  get() { const n = this; return { toggle: (c, on) => { const rest = n.className.split(" ").filter((x) => x && x !== c); n.className = (on ? [...rest, c] : rest).join(" "); } }; },
});
// The fake layout of the span that measures the automatic size (A1 of the 0.6.2 audit): 55 px for each character at 100 px. Each measure goes in
// `probes`, with the parent, the weight and the text of the span at the time of the measure.
const probes = [];
const plainRect = FakeNode.prototype.getBoundingClientRect;
FakeNode.prototype.getBoundingClientRect = function () {
  if (this.className !== "clock__probe") return plainRect.call(this);
  probes.push({ parent: this.parent, weight: this.style.fontWeight, text: this.textContent });
  return { left: 0, top: 0, width: this.textContent.length * 55, height: 120 };
};

const { render } = await import("../../web/js/panels/clock.js");

const OPT = {
  mode: "time", timezone: "utc", tick: "dashboard", time_format: "HH:mm:ss", time_size: null, time_bold: false, date_format: null, date_size: null, date_bold: false,
  zone_format: null, caption: null, target: null, count_unit: "dtdurations", edge_text: "00:00:00", font_mono: false, background: null,
};
function make(o = {}, ctx = {}) {
  const holder = new FakeNode("div");
  const instance = render(holder, { panel: { options: { ...OPT, ...o } }, key: 7, zone: "utc", expand: (t) => t, label: "Office clock", ...ctx });
  const root = holder.children[0];
  const box = (w, h) => observers.at(-1).cb([{ contentRect: { width: w, height: h } }]);
  return { holder, instance, root, box, lines: () => root.children, data: () => JSON.parse(root.getAttribute("data-clock")) };
}

test("the root has the role, the name and the hooks of 9.19k, and no tab stop", () => {
  const c = make();
  assert.equal(c.root.tag, "div");
  assert.equal(c.root.getAttribute("role"), "timer");
  assert.equal(c.root.getAttribute("aria-live"), "off");
  assert.equal(c.root.getAttribute("aria-label"), "Office clock");
  assert.equal(c.root.getAttribute("data-testid"), "clock-7");
  assert.equal(c.root.getAttribute("tabindex"), null);
  assert.equal(c.root.className, "clock");
  assert.equal(c.data().mode, "time");
  assert.equal(c.data().zone, "utc");
  assert.deepEqual(c.data().lines.map((l) => l.role), ["time"]);
  const d = make({ font_mono: true }, { label: "" });
  assert.equal(d.root.className, "clock clock--mono");
  assert.equal(d.root.getAttribute("aria-label"), "Clock");
  const all = [c.root, ...c.root.all()];
  assert.ok(!all.some((n) => /^h[1-6]$/.test(n.tag)), "no heading");
  c.instance.refresh({ label: "Paris" });
  assert.equal(c.root.getAttribute("aria-label"), "Paris");
});

test("the lines are divs with a role, a size and a weight, and the time goes in as a text node", () => {
  const c = make({ date_format: "YYYY-MM-DD", date_bold: true, zone_format: "name_offset", caption: "Release", time_size: 40, time_bold: true });
  const lines = c.lines();
  assert.deepEqual(lines.map((l) => l.tag), ["div", "div", "div", "div", "div"]);
  assert.deepEqual(lines.map((l) => l.getAttribute("data-role")), ["date", "time", "zone", "zone", "caption"]);
  assert.deepEqual(lines.map((l) => l.textContent), ["2026-07-15", "13:05:09", "UTC", "(UTC+00:00)", "Release"]);
  assert.deepEqual(lines.map((l) => l.style.fontSize), ["20px", "40px", "12px", "12px", "12px"]);
  assert.deepEqual(lines.map((l) => l.hasAttribute("data-bold")), [true, true, false, false, false]);
  assert.equal(c.data().lines.length, 5);
  c.instance.refresh({ panel: { options: { ...OPT, date_format: null, zone_format: null, caption: null, time_size: 40 } } });
  assert.deepEqual(c.lines().map((l) => l.textContent), ["13:05:09"]);
});

test("a hostile text stays text: no element, no markup, no attribute from it", () => {
  const hostile = ["<img src=x onerror=alert(1)>", "<b>x</b>", "</div><script>alert(1)</script>", "javascript:alert(1)", "&lt;b&gt;", "\" onmouseover=\"x", "$(touch x)", "${evil}", "a".repeat(300), "[x](javascript:alert(1))"];
  for (const text of hostile) {
    const c = make({ caption: text.slice(0, 256), mode: "countdown", target: "$t", edge_text: text.slice(0, 256), timezone: "$z" }, { expand: (t) => (t === "$t" ? text : t === "$z" ? text : t) });
    const all = c.root.all();
    assert.ok(all.every((n) => n.tag === "div"), text);
    assert.ok(all.every((n) => [...n.attrs.keys()].every((k) => ["data-role", "role", "data-testid", "data-bold"].includes(k))), text);
    assert.ok(all.length <= 2, text);
    const shown = c.lines().map((l) => l.textContent);
    assert.ok(shown[0].startsWith("Time zone ") || shown[0] === text.slice(0, 256) || shown[0] === "invalid value", `${text}: ${shown[0]}`);
    c.instance.destroy();
  }
});

test("the messages are notes with a hook", () => {
  const c = make({ mode: "countdown", timezone: "utc", target: null });
  const note = c.lines()[0];
  assert.equal(note.textContent, "no value found");
  assert.equal(note.getAttribute("role"), "note");
  assert.equal(note.getAttribute("data-testid"), "clock-7-note");
  c.instance.refresh({ panel: { options: { ...OPT, mode: "countdown", timezone: "Mars/Olympus", caption: "c" } } });
  assert.deepEqual(c.lines().map((l) => l.textContent), ["Time zone Mars/Olympus is not known.", "c"]);
  assert.equal(c.lines()[0].getAttribute("role"), "note");
  assert.equal(c.lines()[1].getAttribute("role"), null);
  assert.equal(c.data().zone, null);
});

test("the automatic size is the formula of 9.19k for 30 boxes", () => {
  const boxes = [];
  for (const w of [40, 100, 160, 300, 449, 900]) for (const h of [20, 50, 140, 400, 1000]) boxes.push([w, h]);
  assert.equal(boxes.length, 30);
  for (const [w, h] of boxes) {
    const c = make({ date_format: "YYYY-MM-DD", caption: "x" });
    c.box(w, h);
    const sizes = c.data().lines.map((l) => l.size);
    // The text of the main line is `00:00:00`: 8 characters of 55 px at 100 px, so `w100` is 440. The other lines have the sizes 20 and 12.
    const others = 20 * 1.2 + 12 * 1.2;
    const want = Math.max(Math.floor(Math.min((100 * w) / 440, (h - others) / 1.2, 200)), 12);
    assert.deepEqual(sizes, [20, want, 12], `${w} x ${h}`);
    c.instance.destroy();
  }
  const fixed = make({ time_size: 77 });
  fixed.box(900, 900);
  assert.equal(fixed.data().lines[0].size, 77);
});

test("A1: a hidden span in the root measures the automatic size with the font of the lines, and the main line stays one line", () => {
  // The text of the bold line has the weight 500. The table of widths keeps the results of the earlier tests: a new text needs a new measure.
  probes.length = 0;
  const c = make({ time_format: "HH:mm", time_bold: true });
  assert.equal(probes.length, 0, "a box with no size reads no layout");
  c.box(300, 400);
  assert.equal(probes.length, 1, "one measure");
  const [p] = probes;
  assert.equal(p.parent, c.root, "the span is in the root of the clock, so it has the family, the optical size and the letter space of the lines");
  assert.deepEqual([p.weight, p.text], [500, "00:00"]);
  assert.deepEqual(c.root.children.map((n) => n.className), ["clock__line clock__line--fit"], "the span leaves the root after the measure");
  // 5 characters of 55 px: w100 is 275, so the size is floor(100 x 300 / 275) = 109.
  assert.equal(c.data().lines[0].size, 109);
  c.box(330, 400);
  assert.equal(probes.length, 1, "the table keeps the width of the text");
  c.instance.refresh({ panel: { options: { ...OPT, time_format: "HH:mm", time_bold: true, time_size: 40 } } });
  assert.equal(c.root.children[0].className, "clock__line", "a fixed size wraps as the other lines (9.19k, section 4, rule 1)");
  c.instance.destroy();
  const note = make({ mode: "countdown", target: null });
  note.box(300, 400);
  assert.equal(note.root.children[0].className, "clock__line", "a message keeps the wrap");
  note.instance.destroy();
  // A count that is wider than the box at the least size wraps: the page loses no text.
  const count = make({ mode: "countdown", target: "2030-01-01 00:00:00" });
  count.box(60, 400);
  assert.equal(count.data().lines[0].size, 12);
  assert.equal(count.root.children[0].className, "clock__line", "the least size keeps the wrap");
  count.box(5000, 400);
  assert.ok(count.data().lines[0].size > 12 && count.root.children[0].className === "clock__line clock__line--fit", "a size that fits the box is one line");
  count.instance.destroy();
});

test("a fill marks the root, so that the note takes the ink of the fill and not the muted colour", () => {
  const has = (background) => {
    const c = make({ background });
    const out = c.root.className.split(" ").includes("clock--fill");
    c.instance.destroy();
    return out;
  };
  assert.equal(has(null), false);
  assert.equal(has("transparent"), false);
  assert.equal(has("semi-dark-blue"), true);
  const c = make({ background: "semi-dark-blue" });
  c.instance.refresh({ panel: { options: { ...OPT, background: null } } });
  assert.equal(c.root.className.split(" ").includes("clock--fill"), false, "the mark leaves with the fill");
  c.instance.destroy();
});

test("the background gives the fill and the ink of the best contrast, in both themes", () => {
  const ink = (background, theme) => {
    doc.documentElement.dataset.theme = theme;
    const c = make({ background });
    const out = [c.holder.style.backgroundColor, c.root.style.color];
    c.instance.destroy();
    return out;
  };
  assert.deepEqual(ink(null, "dark"), ["", ""]);
  assert.deepEqual(ink("transparent", "dark"), ["", ""]);
  assert.deepEqual(ink("blue", "dark"), ["#5794F2", "#000000"]);
  assert.deepEqual(ink("dark-blue", "dark"), ["#1F60C4", "#ffffff"]);
  assert.deepEqual(ink("#ffffff", "light"), ["#ffffff", "#000000"]);
  assert.deepEqual(ink("#000000", "light"), ["#000000", "#ffffff"]);
  // A colour with an alpha below 1 goes over the fill of the panel first.
  assert.deepEqual(ink("#ffffff00", "dark"), ["#ffffff00", "#ffffff"]);
  assert.deepEqual(ink("rgba(255, 255, 255, 0.9)", "dark")[1], "#000000");
  doc.documentElement.dataset.theme = "dark";
  const c = make({ background: "dark-blue" });
  c.instance.destroy();
  assert.equal(c.holder.style.backgroundColor, "", "the fill leaves with the clock");
});

test("the clock files have no literal colour: the colours come from the theme tokens (9.19k, section 7)", () => {
  const read = (path) => readFileSync(new URL(`../../web/${path}`, import.meta.url), "utf8");
  // A literal colour is a hex code, or a colour function with a number as first argument. A template with a computed value is not literal.
  const literal = /#[0-9a-fA-F]{3,8}\b|\b(?:rgba?|hsla?)\(\s*[\d.]/;
  const strip = (src) => src.replace(/\/\*[\s\S]*?\*\//g, "").split("\n").filter((l) => !/^\s*\/\//.test(l)).join("\n");
  for (const file of ["js/clock_model.js", "js/panels/clock.js", "css/panel-clock.css"]) assert.ok(!literal.test(strip(read(file))), file);
  assert.ok(literal.test("color: #fff;") && literal.test("fill: rgb(1, 2, 3)") && !literal.test("`rgb(${r}, ${g}, ${b})`"), "the pattern finds a literal and keeps a computed value");
});
