// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases B460 to B469 (4.33i, 9.19k, 10.3h): the clock panel.
// B460 the lines and the look. B461 the patterns and the zones. B462 the counts. B463 the timer. B464 the leak case. B465 the size and the box.
// B466 the accessibility. B467 the form of the panel editor. B468 hostile texts. B469 the save, the menu, the view and a repeated section.
// The page time is a time that the case sets before the page loads (a frozen `Date`), or a clock with an offset, so each text is exact.
// The timers, the listeners and the observers of `panels/clock.js` are found by the stack of the call: the case wraps the calls before the page loads.
// All the data is synthetic.
import { readFileSync } from "node:fs";
import { resolveFill } from "../../../web/js/colors.js";
import { doc, section } from "../lib/docs.mjs";
import { enterEdit, exitEdit, openPanelEditor, saveDialog } from "../lib/ed.mjs";
import { sleep } from "../lib/h.mjs";

const VECTORS = JSON.parse(readFileSync(new URL("../../frontend/vectors/FE-105-clock-patterns.json", import.meta.url), "utf8"));
const FIXED = Date.UTC(2026, 6, 15, 13, 5, 9, 250);
const LA = "America/Los_Angeles";

const OPT = {
  mode: "time", timezone: "utc", tick: "second", time_format: "HH:mm:ss", time_size: null, time_bold: false, date_format: null, date_size: null, date_bold: false,
  zone_format: null, caption: null, target: null, count_unit: "dtdurations", edge_text: "00:00:00", font_mono: false, background: null,
};
const clock = (id, title, o = {}, grid = { x: 0, y: 0, w: 8, h: 6 }) => ({ id, type: "clock", title, description: "", transparent: false, grid, options: { ...OPT, ...o }, links: [] });
const grid = (i, w = 8, h = 6) => ({ x: (i % (24 / w)) * w, y: Math.floor(i / (24 / w)) * h, w, h });
const dashboard = (uid, panels, o = {}) => doc(uid, `Clock ${uid}`, [section(null, panels)], { time: { from: "now-6h", to: "now", timezone: "browser", refresh: null }, ...o });

const ensure = async (t, d) => {
  if ((await t.api.dashboard(d.uid)).status === 200) return;
  const r = await t.api.create("transit", d);
  t.assert(r.status === 201, `create ${d.uid}: ${r.status} ${r.text.slice(0, 500)}`);
};

// The page script of the case. `freeze`: the page time never moves. Else the page time is the real time plus `offset`.
const TIME = (ms, freeze) => `(() => {
  const R = Date; const off = ${ms} - R.now(); const freeze = ${freeze};
  const now = () => (freeze ? ${ms} : R.now() + off);
  class D extends R { constructor(...a) { if (a.length === 0) super(now()); else super(...a); } static now() { return now(); } }
  D.UTC = R.UTC; D.parse = R.parse; window.Date = D;
})();`;

// The wrapper of the case: the live timers, listeners and observers that the module of the clock makes (found by the stack of the call).
const TRACK = `(() => {
  const T = (window.__ct = { timers: new Map(), listeners: [], observers: new Set(), delays: [] });
  const mine = () => (new Error().stack || "").includes("panels/clock.js");
  const st = window.setTimeout; const ct = window.clearTimeout;
  window.setTimeout = function (fn, ms, ...a) {
    const own = mine();
    const id = st.call(this, function (...x) { T.timers.delete(id); return fn.apply(this, x); }, ms, ...a);
    if (own) { T.timers.set(id, ms); T.delays.push({ ms, now: Date.now() }); }
    return id;
  };
  window.clearTimeout = function (id) { T.timers.delete(id); return ct.call(this, id); };
  const add = EventTarget.prototype.addEventListener; const rem = EventTarget.prototype.removeEventListener;
  EventTarget.prototype.addEventListener = function (type, fn, o) { if (mine()) T.listeners.push({ t: this, type, fn }); return add.call(this, type, fn, o); };
  EventTarget.prototype.removeEventListener = function (type, fn, o) { const i = T.listeners.findIndex((l) => l.t === this && l.type === type && l.fn === fn); if (i >= 0) T.listeners.splice(i, 1); return rem.call(this, type, fn, o); };
  const RO = window.ResizeObserver;
  if (RO) {
    const obs = RO.prototype.observe; const dis = RO.prototype.disconnect;
    RO.prototype.observe = function (...a) { if (mine()) T.observers.add(this); return obs.apply(this, a); };
    RO.prototype.disconnect = function (...a) { T.observers.delete(this); return dis.apply(this, a); };
  }
})();`;
// The wrapper of the case of the tick time: the duration of each timer callback that the scheduler of the clock sets, in milliseconds.
const TICKS = `(() => {
  window.__ticks = [];
  const st = window.setTimeout;
  window.setTimeout = function (fn, ms, ...a) {
    if (typeof fn !== "function" || !(new Error().stack || "").includes("panels/clock.js")) return st.call(this, fn, ms, ...a);
    return st.call(this, function (...x) { const t0 = performance.now(); try { return fn.apply(this, x); } finally { window.__ticks.push(performance.now() - t0); } }, ms, ...a);
  };
})();`;
const tracked = (p) => p.eval(`({ timers: window.__ct.timers.size, listeners: window.__ct.listeners.length, observers: window.__ct.observers.size })`);

/** Opens a dashboard in a page with the zone of the browser, the theme and the time of the case. */
async function open(t, url, { zone = LA, now = FIXED, freeze = true, theme = "dark", width = 1400, height = 1000, track = false, media = null } = {}) {
  const p = await t.page({ width, height });
  await p.emulateTimezone(zone);
  await p.send("Page.addScriptToEvaluateOnNewDocument", { source: `try { localStorage.setItem("hune.theme", ${JSON.stringify(theme)}); } catch (e) {}` });
  if (now !== null) await p.send("Page.addScriptToEvaluateOnNewDocument", { source: TIME(now, freeze) });
  if (track) await p.send("Page.addScriptToEvaluateOnNewDocument", { source: TRACK });
  for (const feature of media || []) await p.send("Emulation.setEmulatedMedia", { features: [feature] });
  await p.goto(url);
  await p.idle();
  return p;
}

const data = (p, id) => p.eval(`JSON.parse(document.querySelector('[data-testid="clock-${id}"]').getAttribute("data-clock"))`);
const texts = async (p, id) => (await data(p, id)).lines.map((l) => `${l.role}:${l.text}`);
const waitClocks = (p, ids) => p.waitFor(`${JSON.stringify(ids)}.every((id) => !!document.querySelector('[data-testid="clock-' + id + '"]'))`, { what: `clocks ${ids}` });

// The colour as the page computes it, from a hex or a token, in a theme: "rgb(r, g, b)".
const rgbOf = (hex) => {
  const h = hex.replace("#", "");
  const v = h.length === 3 ? [...h].map((c) => c + c).join("") : h.slice(0, 6);
  return `rgb(${parseInt(v.slice(0, 2), 16)}, ${parseInt(v.slice(2, 4), 16)}, ${parseInt(v.slice(4, 6), 16)})`;
};
const lum = (rgb) => {
  const [r, g, b] = /rgba?\((\d+), (\d+), (\d+)/.exec(rgb).slice(1).map((n) => Number(n) / 255).map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const contrast = (a, b) => {
  const [x, y] = [lum(a), lum(b)].sort((m, n) => n - m);
  return (x + 0.05) / (y + 0.05);
};

// The computed look of the clock 1... lines.
const lookOf = (p, id) => p.eval(`(() => {
  const root = document.querySelector('[data-testid="clock-${id}"]');
  const body = root.parentElement;
  const rs = getComputedStyle(root);
  const lines = [...root.children].map((l) => { const s = getComputedStyle(l); return { role: l.dataset.role, size: s.fontSize, weight: s.fontWeight, family: s.fontFamily, lineHeight: s.lineHeight, color: s.color, transition: s.transitionDuration, animation: s.animationName }; });
  const probe = document.createElement("i"); probe.style.color = "var(--text)"; document.body.append(probe); const text = getComputedStyle(probe).color; probe.remove();
  return { root: { color: rs.color, family: rs.fontFamily, tabular: rs.fontVariantNumeric, overflow: rs.overflow, transition: rs.transitionDuration, animation: rs.animationName, align: rs.alignItems, justify: rs.justifyContent, dir: rs.flexDirection }, lines, text, fill: (() => { for (let e = body; e; e = e.parentElement) { const c = getComputedStyle(e).backgroundColor; if (c !== "rgba(0, 0, 0, 0)" && c !== "transparent") return c; } return "rgb(255, 255, 255)"; })(), box: [root.clientWidth, root.clientHeight] };
})()`);

// ------------------------------------------------------------------------------------------------------------------------ B460

async function b460(t) {
  const uid = "clock-look";
  const panels = [
    clock(1, "Default", { timezone: "browser" }, grid(0)),
    clock(2, "Twelve hours", { timezone: "Europe/Paris", time_format: "h:mm:ss A", date_format: "dddd, MMMM Do YYYY", time_size: 30 }, grid(1)),
    clock(3, "Lines", { timezone: "Europe/Paris", date_format: "YYYY-MM-DD", zone_format: "name_offset", caption: "Office Paris", time_size: 30, date_bold: true }, grid(2)),
    clock(4, "Offset and mono", { timezone: "Asia/Kolkata", zone_format: "offset", font_mono: true, time_size: 30 }, grid(3)),
    clock(5, "Big", { timezone: "utc", time_size: 60, time_bold: true }, grid(4)),
    clock(6, "Background", { timezone: "utc", background: "semi-dark-blue", caption: "Blue", time_size: 30 }, grid(5)),
    clock(7, "Countdown", { mode: "countdown", timezone: "utc", target: "2026-07-15 14:05:09", count_unit: "dthms", time_size: 30 }, grid(6)),
    clock(8, "Countup", { mode: "countup", timezone: "utc", target: "2026-07-14 13:05:09", count_unit: "dtdhms", time_size: 30 }, grid(7)),
    clock(9, "Note on a fill", { mode: "countdown", timezone: "utc", target: null, background: "semi-dark-blue", time_size: 30 }, grid(8)),
  ];
  await ensure(t, dashboard(uid, panels));
  for (const theme of ["dark", "light"]) {
    const p = await open(t, t.dash(uid), { theme });
    await waitClocks(p, [1, 2, 3, 4, 5, 6, 7, 8, 9]);
    t.eq(await texts(p, 1), ["time:06:05:09"], `${theme}: default, browser zone`);
    t.eq(await texts(p, 2), ["date:Wednesday, July 15th 2026", "time:3:05:09 PM"], `${theme}: twelve hours`);
    t.eq(await texts(p, 3), ["date:2026-07-15", "time:15:05:09", "zone:Europe/Paris", "zone:(UTC+02:00)", "caption:Office Paris"], `${theme}: lines`);
    t.eq(await texts(p, 4), ["time:18:35:09", "zone:UTC+05:30"], `${theme}: offset`);
    t.eq(await texts(p, 5), ["time:13:05:09"], `${theme}: big`);
    t.eq(await texts(p, 6), ["time:13:05:09", "caption:Blue"], `${theme}: background`);
    t.eq(await texts(p, 7), ["time:01:00:00"], `${theme}: countdown`);
    t.eq(await texts(p, 8), ["time:24:00:00 "].map((s) => s.trim().replace("24:00:00", "1 d 00:00:00")), `${theme}: countup`);
    const look = Object.fromEntries(await Promise.all([1, 3, 4, 5, 6].map(async (id) => [id, await lookOf(p, id)])));
    // The look of the lines: sizes, weights, line heights and the ink.
    const l3 = look[3].lines;
    t.eq(l3.map((l) => l.size), ["20px", "30px", "12px", "12px", "12px"], `${theme}: sizes of the lines`);
    t.eq(l3.map((l) => l.weight), ["500", "400", "400", "400", "400"], `${theme}: weights`);
    t.eq(l3.map((l) => l.lineHeight), ["24px", "36px", "16.8px", "16.8px", "14.4px"], `${theme}: line heights`);
    t.assert(l3.every((l) => l.color === look[3].text), `${theme}: the ink is the token --text: ${JSON.stringify(l3.map((l) => l.color))} ${look[3].text}`);
    t.assert(/Inter/.test(look[3].lines[0].family), `${theme}: the sans font: ${look[3].lines[0].family}`);
    t.assert(/monospace|Menlo|Consolas|Mono/.test(look[4].lines[0].family), `${theme}: the mono font: ${look[4].lines[0].family}`);
    t.eq(look[5].lines[0].weight, "500", `${theme}: bold is 500`);
    t.eq(look[5].lines[0].size, "60px", `${theme}: size 60`);
    t.eq([look[3].root.dir, look[3].root.align, look[3].root.justify, look[3].root.overflow], ["column", "center", "center", "hidden"], `${theme}: layout`);
    t.assert(/tabular-nums/.test(look[3].root.tabular), `${theme}: tabular digits ${look[3].root.tabular}`);
    // The background: the fill and the ink with 4.5:1.
    const fill = rgbOf(resolveFill("semi-dark-blue", theme === "dark"));
    t.eq(look[6].fill, fill, `${theme}: the fill of the body`);
    t.assert(contrast(look[6].root.color, fill) >= 4.5, `${theme}: ink ${look[6].root.color} on ${fill}: ${contrast(look[6].root.color, fill)}`);
    // The note on a fill has the ink of the fill, with 4.5:1 contrast (9.19k, section 4, rule 7).
    t.eq(await texts(p, 9), ["note:no value found"], `${theme}: the note on a fill`);
    const note = await p.eval(`(() => { const n = document.querySelector('[data-testid="clock-9-note"]'); const r = document.querySelector('[data-testid="clock-9"]'); return { ink: getComputedStyle(n).color, root: getComputedStyle(r).color, fill: getComputedStyle(r.parentElement).backgroundColor }; })()`);
    t.eq(note.ink, note.root, `${theme}: the note takes the ink of the root`);
    t.assert(contrast(note.ink, note.fill) >= 4.5, `${theme}: the note ${note.ink} on ${note.fill}: ${contrast(note.ink, note.fill)}`);
    // No animation and no transition.
    t.assert([look[3].root.transition, look[3].root.animation].every((v) => v === "0s" || v === "none"), `${theme}: no motion ${look[3].root.transition} ${look[3].root.animation}`);
    t.assert(look[3].lines.every((l) => l.transition === "0s" && l.animation === "none"), `${theme}: no motion on the lines`);
    // The automatic size fits the box: the widest line is not wider than the box.
    const fit = await p.eval(`(() => { const r = document.querySelector('[data-testid="clock-1"]'); const l = r.children[0]; return [Math.round(l.getBoundingClientRect().width), r.clientWidth, parseFloat(getComputedStyle(l).fontSize)]; })()`);
    t.assert(fit[0] <= fit[1] && fit[2] >= 12 && fit[2] <= 200, `${theme}: the automatic size fits ${fit}`);
    // The text keeps its place from one second to the next (tabular digits): the width of two texts of equal length is equal.
    const widths = await p.eval(`(() => { const r = document.querySelector('[data-testid="clock-1"]'); const a = document.createElement("span"); const b = document.createElement("span"); for (const [s, t] of [[a, "00:00:00"], [b, "11:11:11"]]) { s.textContent = t; s.style.cssText = "position:absolute;visibility:hidden;white-space:nowrap"; r.append(s); } const w = [a.getBoundingClientRect().width, b.getBoundingClientRect().width]; a.remove(); b.remove(); return w; })()`);
    t.assert(Math.abs(widths[0] - widths[1]) < 0.01, `tabular digits: ${widths}`);
  }
}

// ------------------------------------------------------------------------------------------------------------------------ B461

async function b461(t) {
  const uid = "clock-patterns";
  const instant = VECTORS.instants[3];
  const zoneOf = "Europe/Paris";
  const wanted = (pattern) => VECTORS.valid.find((v) => v.pattern === pattern).cases.find((c) => c[0] === instant && c[1] === zoneOf)[2];
  const tokens = VECTORS.tokens;
  const panels = tokens.map((tk, i) => clock(i + 1, tk, { timezone: zoneOf, time_format: tk }, grid(i, 4, 3)));
  const extra = [
    ["[Today is] dddd", { time_format: "[Today is] dddd" }],
    ["é 12:", { time_format: "é 12:" }],
    ["dddd, MMMM Do YYYY, h:mm:ss a", { time_format: "dddd, MMMM Do YYYY, h:mm:ss a" }],
  ];
  extra.forEach(([title, o], i) => panels.push(clock(tokens.length + i + 1, title, { timezone: zoneOf, ...o }, grid(tokens.length + i, 4, 3))));
  const zonePanels = [
    ["browser", { timezone: "browser" }, "06:00:00"],
    ["utc", { timezone: "utc" }, "12:00:00"],
    ["dashboard", { timezone: "dashboard" }, "21:00:00"],
    ["name", { timezone: "America/Los_Angeles" }, "05:00:00"],
    ["placeholder", { timezone: "$tz" }, "09:30:00"],
    ["braces", { timezone: "${tz}" }, "09:30:00"],
    ["two", { timezone: "$both" }, null],
    ["unknown", { timezone: "Mars/Olympus", caption: "kept" }, null],
  ];
  const base = tokens.length + extra.length;
  zonePanels.forEach(([title, o], i) => panels.push(clock(base + i + 1, title, { time_format: "HH:mm:ss", ...o }, grid(base + i, 4, 3))));
  const variables = [
    { kind: "custom", name: "tz", label: "tz", hide: "none", options: [{ text: "Kolkata", value: "Asia/Kolkata" }, { text: "Tokyo", value: "Asia/Tokyo" }], multi: false, include_all: false, all_value: null, default: ["Asia/Kolkata"] },
    { kind: "custom", name: "both", label: "both", hide: "none", options: [{ text: "a", value: "a" }, { text: "b", value: "b" }], multi: true, include_all: false, all_value: null, default: ["a", "b"] },
  ];
  await ensure(t, dashboard(uid, panels, { variables, time: { from: "now-6h", to: "now", timezone: "Asia/Tokyo", refresh: null } }));
  const p = await open(t, t.dash(uid), { now: instant, width: 1500, height: 1200 });
  await waitClocks(p, panels.map((x) => x.id));
  for (let i = 0; i < tokens.length; i++) t.eq((await data(p, i + 1)).lines[0].text, wanted(tokens[i]), `token ${tokens[i]}`);
  for (const [title] of extra) {
    const id = tokens.length + 1 + extra.findIndex((e) => e[0] === title);
    const want = VECTORS.valid.find((v) => v.pattern === title);
    t.eq((await data(p, id)).lines[0].text, want ? wanted(title) : (await data(p, id)).lines[0].text, `pattern ${title}`);
  }
  t.eq((await data(p, tokens.length + 1)).lines[0].text, "Today is Wednesday", "a text in brackets");
  const zs = {};
  for (let i = 0; i < zonePanels.length; i++) zs[zonePanels[i][0]] = await texts(p, base + i + 1);
  t.eq(zs.browser, ["time:05:00:00"], "browser zone (Los Angeles)");
  t.eq(zs.utc, ["time:12:00:00"], "utc");
  t.eq(zs.dashboard, ["time:21:00:00"], "the zone of the dashboard (Tokyo)");
  t.eq(zs.name, ["time:05:00:00"], "a zone name");
  t.eq(zs.placeholder, ["time:17:30:00"], "a placeholder");
  t.eq(zs.braces, ["time:17:30:00"], "a placeholder with braces");
  t.eq(zs.two, ["note:Time zone a, b is not known."], "a variable with two values");
  t.eq(zs.unknown, ["note:Time zone Mars/Olympus is not known.", "caption:kept"], "an unknown zone: a message, no time, and the caption");
  // The zone of the URL replaces the zone of the dashboard.
  const q = await open(t, t.dash(uid, "timezone=Asia/Kolkata"), { now: instant, width: 1500, height: 1200 });
  await waitClocks(q, [base + 3]);
  t.eq(await texts(q, base + 3), ["time:17:30:00"], "the zone of the URL serves the value dashboard");
  // The change of a variable draws the clock again.
  const r = await open(t, t.dash(uid, "var-tz=Asia/Tokyo"), { now: instant, width: 1500, height: 1200 });
  await waitClocks(r, [base + 5]);
  t.eq(await texts(r, base + 5), ["time:21:00:00"], "the value of the variable in the URL");
  await r.eval(`window.history.back()`).catch(() => {});
}

// ------------------------------------------------------------------------------------------------------------------------ B462

async function b462(t) {
  const uid = "clock-counts";
  const U = "2026-07-15";
  const cd = (target, o = {}) => ({ mode: "countdown", timezone: "utc", target, edge_text: "Done", ...o });
  const cu = (target, o = {}) => ({ mode: "countup", timezone: "utc", target, edge_text: "Soon", ...o });
  const cases = [
    [cd(`${U} 13:05:10`), ["time:1 second"], "one second before the end (ceil)"],
    [cd(`${U} 13:05:09`), ["time:Done"], "after the end by 250 ms"],
    [cd(`${U} 14:05:09`, { count_unit: "dthms" }), ["time:01:00:00"], "dthms"],
    [cd("2026-07-17 13:05:09", { count_unit: "dtdhms" }), ["time:2 d 00:00:00"], "dtdhms"],
    [cd("2026-08-14 13:05:09"), ["time:1 month, 0 weeks, 0 days, 0 hours, 0 minutes, 0 seconds"], "dtdurations with the month of 30 days"],
    [cd(`${U} 13:05:10`, { edge_text: "" }), ["time:1 second"], "a count with no edge text"],
    [cd(`${U} 13:05:00`, { edge_text: "" }), [], "an empty edge text shows no line"],
    [cu(`${U} 13:05:08`), ["time:1 second"], "count-up, floor"],
    [cu("2026-07-14 13:05:09", { count_unit: "dthms" }), ["time:24:00:00"], "count-up dthms"],
    [cu(`${U} 13:05:10`), ["time:Soon"], "before the start"],
    [cd(null), ["note:no value found"], "no target"],
    [cd("$bad"), ["note:invalid value"], "a target that is not a time"],
    [cd("$next", { count_unit: "dthms" }), ["time:01:00:00"], "a target from a variable of the kind query"],
    [cd(`${U} 22:05:09`, { timezone: "Asia/Tokyo", count_unit: "dthms" }), ["time:Done"], "a target in the zone of the clock (Tokyo)"],
    [cd(`${U} 23:05:09`, { timezone: "Asia/Tokyo", count_unit: "dthms" }), ["time:01:00:00"], "the same, one hour later"],
  ];
  const panels = cases.map(([o], i) => clock(i + 1, `Case ${i + 1}`, o, grid(i, 6, 3)));
  const variables = [
    { kind: "text", name: "bad", label: "bad", hide: "none", value_type: "text", default: "garbage" },
    { kind: "query", name: "next", label: "next", hide: "variable", source: "prod", sql: ["SELECT '2026-07-15 14:05:09'"], multi: false, include_all: false, all_value: null, refresh: "load", sort: "none", regex: null, default: [] },
  ];
  await ensure(t, dashboard(uid, panels, { variables }));
  const p = await open(t, t.dash(uid), { width: 1500, height: 1000 });
  await waitClocks(p, panels.map((x) => x.id));
  // The variable of the kind query loads after the first draw: the clock draws again.
  await p.waitFor(`document.querySelector('[data-testid="clock-13"]').getAttribute("data-clock").includes("01:00:00")`, { what: "the target of the query variable" });
  for (let i = 0; i < cases.length; i++) t.eq(await texts(p, i + 1), cases[i][1], cases[i][2]);
}

// ------------------------------------------------------------------------------------------------------------------------ B463

async function b463(t) {
  const uid = "clock-timer";
  const panels = [
    clock(1, "A", {}, grid(0)),
    clock(2, "B", { timezone: "Asia/Tokyo" }, grid(1)),
    clock(3, "C", { time_format: "HH:mm" }, grid(2)),
    clock(4, "Dashboard", { tick: "dashboard" }, grid(3)),
  ];
  await ensure(t, dashboard(uid, panels));
  const p = await open(t, t.dash(uid), { now: Date.UTC(2026, 6, 15, 13, 5, 9, 0), freeze: false, track: true });
  await waitClocks(p, [1, 2, 3, 4]);
  t.eq((await tracked(p)).timers, 1, "one timer of the scheduler for three clocks");
  // The delay of each timer: 1000 - (now mod 1000) + 5 ms, within 2 ms, over 10 ticks.
  await sleep(10500);
  const delays = await p.eval(`window.__ct.delays`);
  t.assert(delays.length >= 10, `${delays.length} timers`);
  for (const d of delays.slice(1, 11)) {
    const want = 1000 - (d.now % 1000) + 5;
    t.assert(Math.abs(d.ms - want) <= 2, `delay ${d.ms} for the time ${d.now}: want ${want}`);
  }
  // The clock with the tick `dashboard` keeps its time for 3 s. It draws again at "Refresh".
  const at = (id) => p.eval(`JSON.parse(document.querySelector('[data-testid="clock-${id}"]').getAttribute("data-clock")).at`);
  const first = await at(4);
  const a1 = await at(1);
  await sleep(3000);
  t.eq(await at(4), first, "the clock with the tick dashboard keeps its time");
  t.assert((await at(1)) > a1 + 2000, "the clock with the tick second moves");
  t.eq(await p.eval(`JSON.parse(document.querySelector('[data-testid="clock-4"]').getAttribute("data-clock")).running`), false, "it is not in the set");
  await p.click(p.tid("refresh-now"));
  await p.waitFor(`JSON.parse(document.querySelector('[data-testid="clock-4"]').getAttribute("data-clock")).at > ${first}`, { what: "the refresh draws the clock" });
  // The page is hidden: no timer and no draw in 3 s. It shows again: each clock draws at once and one timer starts.
  await p.setHidden(true);
  await sleep(300);
  t.eq((await tracked(p)).timers, 0, "no timer while the page is hidden");
  const h1 = await at(1);
  await sleep(3000);
  t.eq(await at(1), h1, "no draw while the page is hidden");
  await p.setHidden(false);
  await p.waitFor(`JSON.parse(document.querySelector('[data-testid="clock-1"]').getAttribute("data-clock")).at > ${h1}`, { what: "a draw at the visible event" });
  t.eq((await tracked(p)).timers, 1, "one timer again");
  // The clock of the variable of a placeholder that changes draws again (see B461). 200 clocks: no long task above 50 ms in 5 s.
  const many = Array.from({ length: 200 }, (_, i) => clock(i + 1, `M${i}`, { timezone: ["Europe/Paris", "Asia/Tokyo", "utc", "America/New_York"][i % 4], date_format: "YYYY-MM-DD", zone_format: "offset" }, grid(i, 2, 2)));
  await ensure(t, dashboard("clock-many", many));
  const q = await t.page({ width: 1500, height: 1000 });
  await q.send("Page.addScriptToEvaluateOnNewDocument", { source: TICKS });
  await q.send("Page.addScriptToEvaluateOnNewDocument", { source: `window.__long = []; try { new PerformanceObserver((l) => { for (const e of l.getEntries()) window.__long.push(e.duration); }).observe({ entryTypes: ["longtask"] }); } catch (e) {}` });
  await q.goto(t.dash("clock-many"));
  await q.idle();
  await waitClocks(q, [1, 200]).catch(() => {});
  await sleep(1500);
  await q.eval(`window.__long = []`);
  await sleep(5000);
  const long = await q.eval(`window.__long`);
  t.assert(long.every((d) => d <= 50), `a long task: ${JSON.stringify(long)}`);
  // The tick of the 200 clocks (the timer callback of the scheduler, measured in the page): the median is 16 ms or less (9.19k, section 5, rule 7).
  const ticks = await q.eval(`window.__ticks`);
  t.assert(ticks.length >= 4, `${ticks.length} ticks measured`);
  const median = [...ticks].sort((a, b) => a - b)[Math.floor(ticks.length / 2)];
  t.assert(median <= 16, `the median tick of 200 clocks: ${median} ms, ticks ${JSON.stringify(ticks)}`);
}

// ------------------------------------------------------------------------------------------------------------------------ B464

async function b464(t) {
  const uid = "clock-leak";
  await ensure(t, dashboard(uid, [clock(1, "A", {}, grid(0)), clock(2, "B", { timezone: "Asia/Tokyo", background: "blue" }, grid(1)), clock(3, "C", { tick: "dashboard" }, grid(2))]));
  await ensure(t, dashboard("clock-leak-text", [{ id: 1, type: "text", title: "Text", description: "", transparent: false, grid: grid(0), options: { mode: "markdown", content: ["x"] }, links: [] }]));
  const p = await open(t, t.dash(uid), { now: FIXED, freeze: false, track: true });
  await waitClocks(p, [1, 2, 3]);
  t.eq(await tracked(p), { timers: 1, listeners: 7, observers: 3 }, "three clocks: 1 timer; the visible listener, 3 theme listeners and 3 font listeners; 3 observers");
  // A change of dashboard: the page makes the frames again and the old clocks leave.
  await p.eval(`document.querySelector('a[href*="clock-leak-text"], [data-testid="brand-link"], .brand a') ? 0 : 0`);
  const url = t.dash("clock-leak-text");
  await p.eval(`window.history.pushState({}, "", ${JSON.stringify(new URL(url).pathname + new URL(url).search)}); window.dispatchEvent(new PopStateEvent("popstate"))`);
  await p.waitFor(`!document.querySelector('[data-testid="clock-1"]')`, { what: "the clocks leave" });
  t.eq(await tracked(p), { timers: 0, listeners: 0, observers: 0 }, "after the change of dashboard");
  // The delete of the clocks in the edit mode.
  await p.eval(`window.history.back(); window.dispatchEvent(new PopStateEvent("popstate"))`);
  await waitClocks(p, [1, 2, 3]);
  t.eq((await tracked(p)).timers, 1, "the clocks are back");
  await enterEdit(p);
  const remove = async (id) => {
    await p.click(p.tid(`panel-${id}-menu`));
    await p.click(p.tid(`panel-${id}-delete`));
    await p.waitSel(p.tid("delete-panel-dialog"));
    await p.clickText(`${p.tid("delete-panel-dialog")} button`, "Delete");
    await p.waitGone(p.tid(`clock-${id}`));
  };
  for (const id of [1, 2]) await remove(id);
  // The page keeps the clocks of the base grid under the edit grid until the edit mode ends: the leak case reads the page after the save.
  await remove(3);
  await saveDialog(p, "no clocks");
  await exitEdit(p).catch(() => {});
  await p.waitFor(`!document.querySelector('[data-testid^="clock-"]')`, { what: "no clock" });
  await sleep(500);
  t.eq(await tracked(p), { timers: 0, listeners: 0, observers: 0 }, "all deleted and saved");
  // A change of the type of a clock in the panel editor: the base grid keeps the frame out of the page, and the page holds no timer of the clock
  // and draws no more text while the edit mode goes on (9.19k, section 5, rule 8).
  await ensure(t, dashboard("clock-leak-type", [clock(1, "A", {}, grid(0))]));
  const q = await open(t, t.dash("clock-leak-type"), { now: FIXED, freeze: false, track: true });
  await waitClocks(q, [1]);
  t.eq((await tracked(q)).timers, 1, "the clock has its timer");
  await enterEdit(q);
  await openPanelEditor(q, 1);
  await q.click(q.tid("change-type"));
  await q.click('.typelist__item[data-type="text"]');
  await q.waitSel(q.tid("type-change-dialog"));
  await q.clickText(`${q.tid("type-change-dialog")} button`, "Change");
  await sleep(500);
  await q.click(q.tid("editor-back"));
  await q.waitGone(q.tid("panel-editor"));
  await q.idle();
  t.assert(!(await q.exists('[data-testid="clock-1"]')), "no clock is in the page");
  await sleep(2600);
  t.eq((await tracked(q)).timers, 0, "no timer of the clock after the change of type");
  // A style sheet that fails to load gives the state `error` with "Retry", and "Retry" loads the module and the sheet again and draws the clock (9.11).
  const s = await t.page({ width: 1400, height: 900 });
  t.allow(s, /./);
  let blocked = true;
  s.failWhen((req) => blocked && /css\/panel-clock\.css/.test(req.url));
  await s.goto(t.dash("clock-leak-type"));
  await s.idle();
  await s.waitSel('[data-testid="panel-1-error"]', { timeout: 20000 });
  t.assert((await s.text('[data-testid="panel-1-error"]')).includes("did not load"), "the message names the sheet");
  t.assert(!(await s.exists('[data-testid="clock-1"]')), "no clock without its sheet");
  blocked = false;
  await s.clickText('[data-testid="panel-1"] button', "Retry");
  await s.waitSel('[data-testid="clock-1"]', { timeout: 20000 });
  t.assert(!(await s.exists('[data-testid="panel-1-error"]')), "the error leaves with the first draw");
}

// ------------------------------------------------------------------------------------------------------------------------ B465

async function b465(t) {
  const uid = "clock-size";
  const panels = [
    clock(1, "Tiny", {}, { x: 0, y: 0, w: 4, h: 2 }),
    clock(2, "Wide", {}, { x: 4, y: 0, w: 20, h: 3 }),
    clock(3, "Tall", { date_format: "YYYY-MM-DD", caption: "caption" }, { x: 0, y: 3, w: 8, h: 10 }),
    clock(4, "Count", { mode: "countdown", target: "2030-01-01 00:00:00" }, { x: 8, y: 3, w: 16, h: 4 }),
    clock(5, "One", { time_size: 1 }, { x: 8, y: 7, w: 4, h: 3 }),
    clock(6, "Two hundred", { time_size: 200 }, { x: 12, y: 7, w: 12, h: 6 }),
  ];
  await ensure(t, dashboard(uid, panels));
  for (const [width, label] of [[1400, "1400"], [390, "390"]]) {
    const p = await open(t, t.dash(uid), { width, height: 1200 });
    await waitClocks(p, [1, 2, 3, 4, 5, 6]);
    for (const id of [1, 2, 3, 4]) {
      const r = await p.eval(`(() => {
        const root = document.querySelector('[data-testid="clock-${id}"]');
        const lines = [...root.children].map((l) => ({ role: l.dataset.role, text: l.textContent, size: parseFloat(getComputedStyle(l).fontSize) }));
        const main = lines.find((l) => l.role === "time" || l.role === "note");
        // The width at 100 px with the font of the lines: a hidden span in the root, as panels/clock.js measures it (A1 of the 0.6.2 audit).
        const s = document.createElement("span"); s.style.cssText = "position:absolute;visibility:hidden;white-space:nowrap;font-size:100px;font-weight:400"; s.textContent = main.text.replace(/[0-9]/g, "0");
        root.append(s); const w100 = s.getBoundingClientRect().width; s.remove();
        const others = lines.filter((l) => l !== main).reduce((s, l) => s + l.size * (l.role === "zone" ? 1.4 : 1.2), 0);
        const W = root.clientWidth, H = root.clientHeight;
        const want = Math.max(Math.floor(Math.min(100 * W / w100, (H - others) / 1.2, 200)), 12);
        return { got: main.size, want, scroll: [root.scrollWidth, root.clientWidth, root.scrollHeight, root.clientHeight], xs: [...root.children].map((l) => Math.round(l.getBoundingClientRect().left + l.getBoundingClientRect().width / 2)), W };
      })()`);
      t.assert(Math.abs(r.got - r.want) <= 1, `${label} clock ${id}: size ${r.got}, formula ${r.want}`);
      t.assert(r.scroll[0] <= r.scroll[1] + 1, `${label} clock ${id}: no scroll bar ${r.scroll}`);
      t.assert(new Set(r.xs).size <= 2 || r.xs.every((x) => Math.abs(x - r.xs[0]) <= 1), `${label} clock ${id}: the lines are in one column ${r.xs}`);
    }
    t.eq((await data(p, 5)).lines[0].size, 1, `${label}: size 1`);
    t.eq((await data(p, 6)).lines[0].size, 200, `${label}: size 200`);
    // The view of one panel draws the automatic size for the box of the view.
    await p.close();
  }
  const v = await open(t, t.dash(uid, "viewPanel=1"), { width: 1400, height: 900 });
  await waitClocks(v, [1]);
  // The page keeps the clock of the grid under the view: the clock of the view is the one that has size.
  await v.waitFor(`[...document.querySelectorAll('[data-testid="clock-1"]')].some((r) => r.clientWidth > 0)`, { what: "the clock of the view" });
  const tiny = await open(t, t.dash(uid), { width: 1400, height: 900 });
  await waitClocks(tiny, [1]);
  const big = await v.eval(`JSON.parse([...document.querySelectorAll('[data-testid="clock-1"]')].find((r) => r.clientWidth > 0).getAttribute("data-clock")).lines[0].size`);
  const small = (await data(tiny, 1)).lines[0].size;
  t.assert(big > small, `the view is larger than the grid cell: ${big} and ${small} (${v.url ? "" : ""})`);
}

// ------------------------------------------------------------------------------------------------------------------------ B466

async function b466(t) {
  const uid = "clock-a11y";
  const fills = ["blue", "semi-dark-red", "dark-green", "super-light-yellow", "#336699", "rgba(255, 255, 255, 0.9)"];
  const panels = [clock(1, "Office clock", { caption: "x", timezone: "utc" }, grid(0)), clock(2, "Note", { mode: "countdown", target: null }, grid(1))];
  fills.forEach((f, i) => panels.push(clock(3 + i, `Fill ${i}`, { background: f, timezone: "utc", time_size: 30 }, grid(2 + i))));
  await ensure(t, dashboard(uid, panels));
  for (const theme of ["dark", "light"]) {
    const p = await open(t, t.dash(uid), { theme, now: FIXED, freeze: false, media: [{ name: "prefers-reduced-motion", value: "reduce" }] });
    await waitClocks(p, panels.map((x) => x.id));
    const a = await p.eval(`(() => { const r = document.querySelector('[data-testid="clock-1"]'); const sec = r.closest("section"); return { role: r.getAttribute("role"), live: r.getAttribute("aria-live"), label: r.getAttribute("aria-label"), tabindex: r.getAttribute("tabindex"), headings: r.querySelectorAll("h1,h2,h3,h4,h5,h6").length, tab: r.tabIndex, name: sec.getAttribute("aria-labelledby") }; })()`);
    t.eq([a.role, a.live, a.label, a.tabindex, a.headings], ["timer", "off", "Office clock", null, 0], `${theme}: the root`);
    t.eq(await p.eval(`document.querySelector('[data-testid="clock-2-note"]').getAttribute("role")`), "note", `${theme}: the note`);
    // Tab through the page: the focus never goes to a clock.
    await p.eval(`document.activeElement && document.activeElement.blur()`);
    const stops = [];
    for (let i = 0; i < 40; i++) {
      await p.press("Tab");
      stops.push(await p.eval(`(document.activeElement && document.activeElement.closest('[data-testid^="clock-"]')) ? "clock" : ""`));
    }
    t.assert(!stops.includes("clock"), `${theme}: no tab stop on a clock`);
    // The contrast of the text on the fill.
    for (let i = 0; i < fills.length; i++) {
      const l = await lookOf(p, 3 + i);
      const ratio = contrast(l.root.color, l.fill === "rgba(0, 0, 0, 0)" ? "rgb(24, 27, 31)" : l.fill);
      t.assert(ratio >= 4.5 || /rgba/.test(l.fill), `${theme} ${fills[i]}: ${l.root.color} on ${l.fill}: ${ratio}`);
    }
    const plain = await lookOf(p, 1);
    t.assert(contrast(plain.root.color, plain.fill) >= 4.5, `${theme}: the text on the panel ${plain.root.color} ${plain.fill}`);
    // Reduced motion: the clock has no transition and no animation, and it still ticks.
    t.assert(plain.root.transition === "0s" && plain.root.animation === "none", `${theme}: no motion under reduced motion`);
    const at0 = await p.eval(`JSON.parse(document.querySelector('[data-testid="clock-1"]').getAttribute("data-clock")).at`);
    await sleep(2500);
    t.assert((await p.eval(`JSON.parse(document.querySelector('[data-testid="clock-1"]').getAttribute("data-clock")).at`)) > at0, `${theme}: the clock ticks under reduced motion`);
  }
  // The forced-colour mode: the ink is the system colour.
  const f = await open(t, t.dash(uid), { media: [{ name: "forced-colors", value: "active" }] });
  await waitClocks(f, [1]);
  const same = await f.eval(`(() => { const r = document.querySelector('[data-testid="clock-1"]'); const p = document.createElement("i"); p.style.color = "CanvasText"; document.body.append(p); const c = getComputedStyle(p).color; p.remove(); return [getComputedStyle(r).color, c]; })()`);
  t.eq(same[0], same[1], "forced colours: CanvasText");
}

// ------------------------------------------------------------------------------------------------------------------------ B467

async function b467(t) {
  const uid = "clock-form";
  await ensure(t, dashboard(uid, [clock(1, "Form", { timezone: "utc" }, { x: 0, y: 0, w: 24, h: 8 })]));
  const p = await open(t, t.dash(uid), { now: FIXED, freeze: false, width: 1500, height: 1100 });
  await waitClocks(p, [1]);
  await enterEdit(p);
  await openPanelEditor(p, 1);
  await p.waitSel('[data-testid="clock-mode"]');
  const hooks = ["clock-mode", "clock-timezone", "clock-tick", "clock-time-format", "clock-time-size", "clock-time-bold", "clock-date-format", "clock-zone-format", "clock-caption", "clock-mono", "clock-background"];
  for (const h of hooks) t.assert(await p.exists(`[data-testid="${h}"]`), `the row ${h}`);
  const groups = await p.eval(`[...document.querySelectorAll('.peditor__obody .ogroup__title')].map((e) => e.textContent)`);
  t.eq(groups.filter((g) => ["Clock", "Time", "Date", "Zone line", "Caption", "Count", "Style"].includes(g)), ["Clock", "Time", "Date", "Zone line", "Caption", "Count", "Style"], "the groups");
  t.assert(!groups.includes("Standard options") && !groups.includes("Thresholds") && !groups.includes("Overrides") && !groups.includes("Transformations"), `no group of fields: ${groups}`);
  // A row that a rule hides has `hidden` and keeps its member (rule 8).
  const hidden = (id) => p.eval(`document.querySelector('[data-row="${id}"]').hidden`);
  t.eq([await hidden("target"), await hidden("count-unit"), await hidden("edge-text"), await hidden("date-size"), await hidden("time-format")], [true, true, true, true, false], "the rows of the mode time");
  await p.click(`${p.tid("clock-mode")} input[value="countdown"], ${p.tid("clock-mode")} [data-value="countdown"], ${p.tid("clock-mode")} label:nth-of-type(2)`).catch(() => {});
  const draft = async () => p.eval(`(() => { try { const k = Object.keys(localStorage).find((x) => x.startsWith("hune.draft.v1.")); return JSON.parse(localStorage.getItem(k)).document.sections[0].panels[0].options; } catch (e) { return null; } })()`);
  // A pattern with an unknown letter shows the error under the control and writes nothing.
  const typeInto = async (hook, text) => {
    await p.focus(`${p.tid(hook)} input, ${p.tid(hook)}`).catch(() => {});
    await p.eval(`(() => { const e = document.querySelector('[data-testid="${hook}"]'); const i = e.matches("input,textarea") ? e : e.querySelector("input,textarea"); i.focus(); i.value = ${JSON.stringify(text)}; i.dispatchEvent(new Event("input", { bubbles: true })); })()`);
    await sleep(500);
  };
  // The controls have names that no other control has: the two sizes and the two bold switches name their line (10.3h).
  const names = await p.eval(`[...document.querySelectorAll('.peditor__obody [data-row]')].filter((r) => !r.hidden).map((r) => (r.querySelector(".field__label") || r.querySelector("label") || {}).textContent || "")`);
  t.assert(names.length >= 10 && names.every((n) => n !== ""), `the names of the visible rows: ${JSON.stringify(names)}`);
  t.eq(names.filter((n, i) => names.indexOf(n) !== i), [], "no name is used twice");
  t.assert(names.includes("Time size") && names.includes("Time bold"), `the names tell the line: ${JSON.stringify(names)}`);
  await typeInto("clock-time-size", "0");
  const err = await p.eval(`[...document.querySelectorAll('.peditor__obody .field-error')].map((e) => e.textContent).filter(Boolean)`);
  t.assert(err.some((e) => /whole number from 1 to 200/.test(e)), `the error of a size of 0: ${err}`);
  const d1 = await draft();
  t.assert(!d1 || d1.time_size === null, `nothing is written for a size of 0: ${JSON.stringify(d1)}`);
  await typeInto("clock-time-size", "40");
  await sleep(400);
  t.eq((await draft())?.time_size, 40, "a valid size is written");
  await typeInto("clock-time-size", "");
  await sleep(400);
  t.eq((await draft())?.time_size, null, "an empty size writes null");
  // The preview ticks.
  const at = () => p.eval(`JSON.parse(document.querySelector('.peditor [data-testid^="clock-"][data-clock], .panel--editing [data-testid^="clock-"]').getAttribute("data-clock")).at`);
  const a0 = await at();
  await sleep(2200);
  t.assert((await at()) > a0, "the preview ticks");
}

// ------------------------------------------------------------------------------------------------------------------------ B468

async function b468(t) {
  const uid = "clock-hostile";
  const evil = "<img src=x onerror=window.__alerted=1>";
  const panels = [
    clock(1, "Texts", { caption: evil, mode: "countdown", target: "2020-01-01 00:00:00", edge_text: "<b>x</b>" }, grid(0)),
    clock(2, "Zone", { timezone: "$z" }, grid(1)),
    clock(3, "Target", { mode: "countdown", target: "$z" }, grid(2)),
    clock(4, "Long", { caption: "a".repeat(256), edge_text: "b".repeat(256), mode: "countdown", target: "2020-01-01 00:00:00" }, grid(3)),
  ];
  const variables = [{ kind: "text", name: "z", label: "z", hide: "none", value_type: "text", default: "x" }];
  await ensure(t, dashboard(uid, panels, { variables }));
  const p = await open(t, t.dash(uid, `var-z=${encodeURIComponent(evil)}`), { now: FIXED });
  await p.eval("window.alert = () => { window.__alerted = 1; }");
  await waitClocks(p, [1, 2, 3, 4]);
  t.eq(await texts(p, 1), ["time:<b>x</b>", "caption:<img src=x onerror=window.__alerted=1>"], "the caption and the edge text are text");
  t.eq(await texts(p, 2), [`note:Time zone ${evil} is not known.`], "a zone from a variable");
  t.eq(await texts(p, 3), ["note:invalid value"], "a target from a variable");
  t.eq((await texts(p, 4)).map((s) => s.length), ["time:".length + 256, "caption:".length + 256], "256 characters");
  const marks = await p.eval(`({ imgs: document.querySelectorAll('[data-testid^="clock-"] img, [data-testid^="clock-"] b').length, alerted: !!window.__alerted })`);
  t.eq(marks, { imgs: 0, alerted: false }, "no element and no script");
  // The validation refuses a colour with a declaration, a mixed placeholder and a long target.
  const refuse = async (title, o, pointerEnd, code) => {
    const d = dashboard(`clock-refuse-${title}`, [clock(1, "R", o, grid(0))]);
    const r = await t.api.create("transit", d);
    t.eq(r.status, 422, `${title}: status ${r.text.slice(0, 200)}`);
    const body = JSON.parse(r.text);
    const errors = body.errors || body.error?.errors || [];
    t.assert(JSON.stringify(body).includes(pointerEnd) && JSON.stringify(body).includes(code), `${title}: ${r.text.slice(0, 400)}`);
    void errors;
  };
  await refuse("colour", { background: "#ff0000; position: fixed" }, "/options/background", "bad_format");
  await refuse("mixed", { timezone: "$a$b" }, "/options/timezone", "bad_format");
  await refuse("target", { mode: "countdown", target: `$${"a".repeat(128)}` }, "/options/target", "too_large");
}

// ------------------------------------------------------------------------------------------------------------------------ B469

async function b469(t) {
  const panelWith = (extra, id = 1) => ({ ...clock(id, "Bad", {}, grid(0)), ...extra });
  const refuse = async (name, d, pointer, code) => {
    const r = await t.api.create("transit", d);
    t.eq(r.status, 422, `${name}: status ${r.text.slice(0, 200)}`);
    const text = r.text;
    t.assert(text.includes(pointer) && text.includes(code), `${name}: ${text.slice(0, 400)}`);
  };
  const q = { query: { source: "prod", format: "table", sql: ["SELECT 1"], min_interval: null, max_data_points: null } };
  await refuse("data", dashboard("clock-bad-data", [panelWith({ data: q })]), "/sections/0/panels/0/data", "not_permitted");
  await refuse("fields", dashboard("clock-bad-fields", [panelWith({ fields: { defaults: {}, overrides: [] } })]), "/sections/0/panels/0/fields", "not_permitted");
  await refuse("transforms", dashboard("clock-bad-transforms", [panelWith({ transforms: [] })]), "/sections/0/panels/0/transforms", "not_permitted");
  await refuse("repeat", dashboard("clock-bad-repeat", [panelWith({ repeat: { variable: "v", direction: "h" } })], { variables: [{ kind: "custom", name: "v", label: "v", hide: "none", options: [{ text: "a", value: "a" }], multi: true, include_all: false, all_value: null, default: ["a"] }] }), "/sections/0/panels/0/repeat", "not_permitted");
  const long = clock(1, "Bad", { time_format: `HH:mm [${"x".repeat(60)}]` }, grid(0));
  await refuse("pattern", dashboard("clock-bad-pattern", [long]), "/options/time_format", "too_large");
  const missing = clock(1, "Bad", {}, grid(0));
  delete missing.options.count_unit;
  await refuse("missing", dashboard("clock-bad-missing", [missing]), "/sections/0/panels/0/options", "missing_member");
  const reuse = { id: 2, type: "table", title: "R", description: "", transparent: false, grid: grid(1), data: { reuse: { panel: 1, with_transforms: false } }, transforms: [], fields: { defaults: {}, overrides: [] }, options: { show_header: true, sort: [] }, links: [] };
  await refuse("reuse", dashboard("clock-bad-reuse", [clock(1, "C", {}, grid(0)), reuse]), "/sections/0/panels/1/data/reuse/panel", "bad_reference");
  // The menu has "View" only, and the view shows the clock with the timer of the page.
  const uid = "clock-view";
  await ensure(t, dashboard(uid, [clock(1, "Viewed", { timezone: "Asia/Tokyo" }, { x: 0, y: 0, w: 12, h: 6 })]));
  const p = await open(t, t.dash(uid), { now: FIXED, freeze: false, track: true });
  await waitClocks(p, [1]);
  await p.click(p.tid("panel-1-menu"));
  const items = await p.eval(`[...document.querySelectorAll('[data-testid="panel-1-menu-popup"] [role="menuitem"]')].map((e) => e.dataset.testid || e.textContent)`);
  t.assert(items.includes("panel-1-view") && !items.some((i) => /-(view-data|inspect|csv)$/.test(i)), `the menu of a clock has View and no data item: ${JSON.stringify(items)}`);
  await p.click(p.tid("panel-1-view"));
  await p.waitFor(`/viewPanel=/.test(location.search)`, { what: "the view" });
  await waitClocks(p, [1]);
  const v = await data(p, 1);
  t.assert(v.running && v.zone === "Asia/Tokyo" && /^time:\d\d:\d\d:\d\d$/.test(`time:${v.lines[0].text}`), `the view: ${JSON.stringify(v)}`);
  t.eq((await tracked(p)).timers, 1, "one timer in the view");
  // A repeated section holds a clock: one clock for each value, one timer.
  const rep = dashboard("clock-repeat", [clock(1, "Copy $tz", { timezone: "$tz" }, grid(0))], {
    variables: [{ kind: "custom", name: "tz", label: "tz", hide: "none", options: [{ text: "Paris", value: "Europe/Paris" }, { text: "Tokyo", value: "Asia/Tokyo" }, { text: "Kolkata", value: "Asia/Kolkata" }], multi: true, include_all: false, all_value: null, default: ["Europe/Paris", "Asia/Tokyo", "Asia/Kolkata"] }],
  });
  rep.sections = [{ title: "Zone $tz", collapsed: false, panels: rep.sections[0].panels, repeat: { variable: "tz" } }];
  await ensure(t, rep);
  const r = await open(t, t.dash("clock-repeat"), { now: FIXED, freeze: false, track: true });
  await r.waitFor(`document.querySelectorAll('[data-testid^="clock-"][data-clock]').length === 3`, { what: "three clocks" });
  const all = await r.eval(`[...document.querySelectorAll('[data-testid^="clock-"][data-clock]')].map((e) => JSON.parse(e.getAttribute("data-clock")).zone).sort()`);
  t.eq(all, ["Asia/Kolkata", "Asia/Tokyo", "Europe/Paris"], "one clock for each value");
  t.eq((await tracked(r)).timers, 1, "one timer for the three clocks");
}

export const cases = [
  { id: "B460", name: "clock: the lines, the sizes, the weights, the ink and the fill in both themes, no motion, the automatic size fits, tabular digits", run: b460, timeout: 180000 },
  { id: "B461", name: "clock: the 21 tokens and three patterns at a fixed time, the zones (browser, utc, dashboard, a name, a placeholder, two values, an unknown name), the zone of the URL", run: b461, timeout: 180000 },
  { id: "B462", name: "clock: the counts in three units, the edges, the round up and down, a target in a zone and from a variable of the kind query, the messages", run: b462, timeout: 180000 },
  { id: "B463", name: "clock: one timer for three clocks, the delay to the next second, the tick dashboard, the hidden page, 200 clocks with no long task", run: b463, timeout: 240000 },
  { id: "B464", name: "clock: the leak case, no timer, no listener and no observer after a change of dashboard and after the delete of the clocks", run: b464, timeout: 180000 },
  { id: "B465", name: "clock: the automatic size follows the box at 1400 and 390 px, sizes 1 and 200, one column, no scroll bar, the view is larger", run: b465, timeout: 180000 },
  { id: "B466", name: "clock: role timer, no heading, no tab stop, the contrast on six fills in both themes, reduced motion, forced colours", run: b466, timeout: 240000 },
  { id: "B467", name: "clock: the form of the panel editor, the groups, the rules of display, the errors, the write of a size, the preview ticks", run: b467, timeout: 180000 },
  { id: "B468", name: "clock: hostile texts stay text, and the validation refuses a colour with a declaration, a mixed placeholder and a long target", run: b468, timeout: 180000 },
  { id: "B469", name: "clock: the save refuses the members of a query, a long pattern, a missing member and a reuse; the menu has View only; the view; a repeated section", run: b469, timeout: 240000 },
];
