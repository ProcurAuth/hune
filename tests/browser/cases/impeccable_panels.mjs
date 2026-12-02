// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases B522 to B526: the fixes of the panels from the audit of Hune 0.6.1 (lot P). Each message names its finding.
// B522 (A1): the main line of a clock with the automatic size is one line that fits the box, at 1920, 1100 and 390 px, dark and light.
// B523 (A6): the value columns of a table legend stay in view at 390 and 1100 px; a long name ends with an ellipsis and keeps its name.
// B524 (A4, A11): the value inside a horizontal bar has 4.5:1 in both themes; in the forced-colour mode the swatches and the bars keep their colours.
// B525 (A5): the name of each plot has the title after the replacement of the variables, for the copies of a repeat and after a change of a value.
// B526 (A15, A18, D6): the name of a collapsed section, `aria-busy` on a waiting frame, the tooltips of the buttons of a table.
// All the data is synthetic: literal SELECT queries.
import { newOptions } from "../../../web/js/editor/draft.js";
import { doc, panel, section } from "../lib/docs.mjs";
import { openVariable, sleep, tooltipAt } from "../lib/h.mjs";

const T0 = Date.UTC(2026, 10, 13);
const RANGE = { from: String(T0), to: String(T0 + 5 * 3600000), timezone: "utc", refresh: null };
const Q = "toDateTime('2026-11-13 00:00:00', 'UTC')";
const g = (x, y, w, h) => ({ x, y, w, h });
// A panel of any type with the new options of the editor, and `o.options` over them.
const P = (id, type, title, sql, o = {}) => {
  const p = panel(id, "table", title, sql, { ...o, format: o.format || "table" });
  p.type = type;
  p.options = { ...newOptions(type), ...(o.options || {}) };
  return p;
};
const SERIES = [`SELECT ${Q} + intDiv(number, 3) * 300 AS t, concat('node-', toString(number % 3)) AS node,`, "  round(60 + 35 * sin(intDiv(number, 3) / 6 + number % 3), 2) AS load", "FROM numbers(180)", "ORDER BY t"];
const BARS = ["SELECT * FROM (SELECT 'alpha' AS node, 120 AS blocks, 80 AS errors UNION ALL SELECT 'bravo', 260, 30 UNION ALL SELECT 'charlie', 190, 60 UNION ALL SELECT 'delta', 340, 10) ORDER BY node"];
// Twelve series with names of 52 characters.
const LONG_NAME = (k) => `ingest-pipeline-west-europe-shard-${String(k).padStart(2, "0")}-replica-primary`;
const LONG = [`SELECT ${Q} + number * 600 AS t, ${Array.from({ length: 12 }, (_, k) => `round(${20 + 8 * k} + 6 * sin(number / 3), 2) AS \`${LONG_NAME(k)}\``).join(", ")}`, "FROM numbers(30)", "ORDER BY t"];
const LONG_BARS = [`SELECT * FROM (SELECT 'alpha' AS node, ${Array.from({ length: 12 }, (_, k) => `${10 + k} AS \`${LONG_NAME(k)}\``).join(", ")}`, `  UNION ALL SELECT 'bravo', ${Array.from({ length: 12 }, (_, k) => 30 + k).join(", ")}) ORDER BY node`];
const TABLE_LEGEND = { show: true, placement: "bottom", mode: "table", values: ["mean", "max", "last"] };
const STATES = [`SELECT ${Q} + number * 600 AS time, intDiv(number, 5) % 3 AS api, (intDiv(number, 3) + 1) % 3 AS db FROM numbers(30)`];
const STEPS = { mode: "absolute", steps: [{ value: null, color: "green" }, { value: 1, color: "yellow" }, { value: 2, color: "red" }] };

async function ensure(t, d) {
  if ((await t.api.dashboard(d.uid)).status === 200) return;
  const r = await t.api.create("transit", d);
  t.assert(r.status === 201, `create ${d.uid}: ${r.status} ${r.text.slice(0, 400)}`);
}

/** Opens a dashboard with its own time range in a page of this size and theme (the stored choice, as the theme button writes it). */
async function open(t, uid, { width = 1440, height = 1200, theme = "dark", media = [] } = {}) {
  const p = await t.page({ width, height });
  await p.send("Page.addScriptToEvaluateOnNewDocument", { source: `try { localStorage.setItem("hune.theme", ${JSON.stringify(theme)}); } catch (e) {}` });
  if (media.length) await p.send("Emulation.setEmulatedMedia", { features: media });
  await p.goto(t.url(`d/${uid}`));
  await p.idle();
  return p;
}

const waitReady = (p, ids) => p.waitFor(`${JSON.stringify(ids)}.every((id) => { const e = document.querySelector('[data-testid="panel-' + id + '"]'); return e && e.dataset.state === "ready"; })`, { what: `panels ${ids} ready`, timeout: 30000 });

/** The accessible name that Chrome computes for the first node of a selector. */
async function axName(p, sel) {
  await p.send("Accessibility.enable");
  const { result } = await p.send("Runtime.evaluate", { expression: `document.querySelector(${JSON.stringify(sel)})` });
  if (!result.objectId) return null;
  const { nodes } = await p.send("Accessibility.getPartialAXTree", { objectId: result.objectId, fetchRelatives: false });
  return nodes[0] && nodes[0].name ? nodes[0].name.value : null;
}

// The contrast of two colours as the page computes them: "rgb(...)", "rgba(...)" or "color(srgb r g b / a)". `under` is the colour under a
// colour with an alpha.
function rgba(css) {
  let m = /^rgba?\(([\d.]+), ([\d.]+), ([\d.]+)(?:, ([\d.]+))?\)$/.exec(css);
  if (m) return { r: +m[1], g: +m[2], b: +m[3], a: m[4] === undefined ? 1 : +m[4] };
  m = /^color\(srgb ([\d.]+) ([\d.]+) ([\d.]+)(?: \/ ([\d.]+))?\)$/.exec(css);
  if (m) return { r: m[1] * 255, g: m[2] * 255, b: m[3] * 255, a: m[4] === undefined ? 1 : +m[4] };
  throw new Error(`colour not parsed: ${css}`);
}
const over = (top, under) => ({ r: top.r * top.a + under.r * (1 - top.a), g: top.g * top.a + under.g * (1 - top.a), b: top.b * top.a + under.b * (1 - top.a), a: 1 });
const lum = ({ r, g: gr, b }) => {
  const [x, y, z] = [r, gr, b].map((v) => v / 255).map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * x + 0.7152 * y + 0.0722 * z;
};
const contrast = (a, b) => {
  const [x, y] = [lum(a), lum(b)].sort((m, n) => n - m);
  return (x + 0.05) / (y + 0.05);
};

// ------------------------------------------------------------------------------------------------------------------------ B522 (A1)

const clockPanel = (id, x, o = {}) => ({ id, type: "clock", title: `Clock ${id}`, description: "", transparent: false, grid: g(x, 0, 6, 6), options: { ...newOptions("clock"), ...o }, links: [] });

async function b522(t) {
  // The default clock of the editor, the same with a date line, and with the bold weight: each is 6 x 6 cells.
  await ensure(t, doc("imp-clock", "Clock sizes", [section(null, [clockPanel(1, 0), clockPanel(2, 6, { date_format: "YYYY-MM-DD" }), clockPanel(3, 12, { time_bold: true })])], { time: RANGE }));
  for (const width of [1920, 1100, 390]) {
    for (const theme of ["dark", "light"]) {
      const p = await open(t, "imp-clock", { width, height: 1600, theme });
      await p.waitFor(`[1, 2, 3].every((id) => { const r = document.querySelector('[data-testid="clock-' + id + '"]'); return r && r.clientWidth > 0 && JSON.parse(r.dataset.clock).lines.length > 0; })`, { what: "the clocks" });
      await p.eval("document.fonts.ready.then(() => true)");
      await sleep(300);
      for (const id of [1, 2, 3]) {
        const r = await p.eval(`(() => {
          const root = document.querySelector('[data-testid="clock-${id}"]');
          const box = root.getBoundingClientRect();
          const out = { probes: root.querySelectorAll(".clock__probe").length, lines: [] };
          for (const line of root.querySelectorAll(".clock__line")) {
            const range = document.createRange();
            range.selectNodeContents(line);
            const rects = [...range.getClientRects()].filter((x) => x.width > 0);
            const all = range.getBoundingClientRect();
            out.lines.push({ role: line.dataset.role, rows: rects.length, size: parseFloat(line.style.fontSize), w: all.width, cut: [all.left - box.left, box.right - all.right, all.top - box.top, box.bottom - all.bottom].map((v) => Math.round(v * 10) / 10) });
          }
          out.boxW = box.width;
          out.boxH = box.height;
          return out;
        })()`);
        const at = `A1 ${width} ${theme} clock ${id}`;
        const time = r.lines.find((l) => l.role === "time");
        t.assert(time.rows === 1, `${at}: the time wraps into ${time.rows} lines (size ${time.size} px, text ${time.w} px, box ${r.boxW} px)`);
        for (const l of r.lines) t.assert(l.cut.every((v) => v >= -0.5), `${at}: the box cuts the ${l.role} line by ${JSON.stringify(l.cut)} px (left, right, top, bottom)`);
        t.eq(r.probes, 0, `${at}: the span of the measure left the root`);
        // The size uses the room: the time takes 90 % of the width at least, or the height limits the size.
        const others = r.lines.filter((l) => l.role !== "time").reduce((s, l) => s + l.size * 1.2, 0);
        const byHeight = Math.floor((r.boxH - others) / 1.2);
        t.assert(time.w >= 0.9 * r.boxW || time.size >= Math.min(byHeight, 200) - 2, `${at}: the size ${time.size} px leaves room: text ${time.w} px in ${r.boxW} px`);
      }
      await p.close();
    }
  }
}

// ------------------------------------------------------------------------------------------------------------------------ B523 (A6)

async function b523(t) {
  await ensure(t, doc("imp-legend", "Long legends", [section(null, [
    P(1, "timeseries", "Long names", LONG, { grid: g(0, 0, 12, 10), format: "time_series", options: { draw: "bars", fill_opacity: 80, legend: TABLE_LEGEND } }),
    P(2, "barchart", "Long names, horizontal", LONG_BARS, { grid: g(12, 0, 12, 10), options: { orientation: "horizontal", legend: TABLE_LEGEND } }),
  ])], { time: RANGE }));
  for (const width of [390, 1100]) {
    const p = await open(t, "imp-legend", { width, height: 2400 });
    await waitReady(p, [1, 2]);
    await sleep(300);
    // Each legend table: the box that scrolls, its visible right edge, the cells of the head and the first row, and the name cell.
    const tables = await p.eval(`(() => [1, 2].map((id) => {
      const table = document.querySelector('[data-testid="panel-' + id + '"] .chartCore__legendTable');
      let box = table.parentElement;
      while (box && getComputedStyle(box).overflowX === "visible") box = box.parentElement;
      const edge = box.getBoundingClientRect().left + box.clientWidth;
      const row = table.querySelector("tbody tr");
      const cells = [...table.querySelectorAll("thead th"), ...row.children];
      const name = row.querySelector("th :is(.chartCore__legendItem, .hbar__legendItem) > span");
      return {
        id, box: [box.clientWidth, box.scrollWidth], cells: cells.map((c) => [c.textContent.trim().slice(0, 12), Math.round(edge - c.getBoundingClientRect().right)]),
        name: { text: name.textContent, cut: name.scrollWidth > name.clientWidth + 1, overflow: getComputedStyle(name).textOverflow },
      };
    }))()`);
    for (const tb of tables) {
      const at = `A6 ${width} panel ${tb.id}`;
      t.assert(tb.box[1] <= tb.box[0] + 1, `${at}: the legend has a hidden side part: ${tb.box[1]} px of content in ${tb.box[0]} px`);
      for (const [text, room] of tb.cells) t.assert(room >= -1, `${at}: the cell "${text}" ends ${-room} px outside the visible box`);
      t.assert(tb.name.text.length === 52 && /^ingest-pipeline-west-europe-shard-\d\d-replica-primary$/.test(tb.name.text), `${at}: the name ${tb.name.text}`);
      t.assert(tb.name.cut && tb.name.overflow === "ellipsis", `${at}: the long name ends with an ellipsis ${JSON.stringify(tb.name)}`);
    }
    // The button of a series keeps the full name as its accessible name.
    const name = await axName(p, '[data-testid="panel-1"] .chartCore__legendTable tbody th button');
    t.assert(/^ingest-pipeline-west-europe-shard-\d\d-replica-primary$/.test(name || ""), `A6 ${width}: the name of the button is "${name}"`);
    await p.close();
  }
}

// ------------------------------------------------------------------------------------------------------------------------ B524 (A4, A11)

async function b524(t) {
  await ensure(t, doc("imp-colour", "Colours", [section(null, [
    P(1, "barchart", "Bars", BARS, { grid: g(0, 0, 8, 8), options: { orientation: "horizontal" } }),
    P(2, "timeseries", "Series", SERIES, { grid: g(8, 0, 8, 8), format: "time_series", options: { tooltip: { mode: "multi" } } }),
    P(3, "piechart", "Pie", BARS, { grid: g(16, 0, 8, 8), options: { reduce: { calc: "last_not_null", fields: null, values: true } } }),
    P(4, "bargauge", "Basic gauge", BARS, { grid: g(0, 8, 8, 8), fields: { defaults: { min: 0, max: 400 }, overrides: [] }, options: { display_mode: "basic", reduce: { calc: "last_not_null", fields: null, values: true } } }),
    P(5, "bargauge", "LCD gauge", BARS, { grid: g(8, 8, 8, 8), fields: { defaults: { min: 0, max: 400 }, overrides: [] }, options: { display_mode: "lcd", reduce: { calc: "last_not_null", fields: null, values: true } } }),
    P(6, "state_timeline", "States", STATES, { grid: g(16, 8, 8, 8), fields: { defaults: { color: { mode: "thresholds", fixed: null }, thresholds: STEPS }, overrides: [] } }),
  ])], { time: RANGE }));
  const IDS = [1, 2, 3, 4, 5, 6];
  // A4: the value inside the end of a bar has 4.5:1 on the bar over the panel, in both themes and after a change of the theme.
  const inside = (p) => p.eval(`[...document.querySelectorAll('[data-testid="panel-1"] .hbar__value.is-inside')].map((v) => {
    let e = v.parentElement;
    while (e && ["rgba(0, 0, 0, 0)", "transparent"].includes(getComputedStyle(e).backgroundColor)) e = e.parentElement;
    return { text: v.textContent, ink: getComputedStyle(v).color, bar: getComputedStyle(v.previousElementSibling).backgroundColor, panel: e ? getComputedStyle(e).backgroundColor : "rgb(255, 255, 255)" };
  })`);
  const check = (list, at) => {
    t.assert(list.length > 0, `${at}: no value inside a bar`);
    for (const v of list) {
      const ratio = contrast(rgba(v.ink), over(rgba(v.bar), rgba(v.panel)));
      t.assert(ratio >= 4.5, `${at}: the value ${v.text} ${v.ink} on ${v.bar} over ${v.panel} has ${ratio.toFixed(2)}:1`);
    }
  };
  for (const theme of ["dark", "light"]) {
    const p = await open(t, "imp-colour", { width: 1100, theme });
    await waitReady(p, IDS);
    check(await inside(p), `A4 ${theme}`);
    const other = theme === "dark" ? "light" : "dark";
    await p.eval(`localStorage.setItem("hune.theme", "${other}"); document.dispatchEvent(new Event("hune-theme"))`);
    await p.waitFor(`document.documentElement.dataset.theme === "${other}"`, { what: "the new theme" });
    await sleep(300);
    check(await inside(p), `A4 ${theme} then ${other}`);
    await p.close();
  }
  // A11: in the forced-colour mode each swatch and each bar keeps the colour of its series. A copy of the node with `forced-color-adjust:
  // none` in the same parent gives the colour that the sheet sets.
  const p = await open(t, "imp-colour", { width: 1440, media: [{ name: "forced-colors", value: "active" }] });
  await waitReady(p, IDS);
  const kept = async (sel) => {
    const list = await p.eval(`[...document.querySelectorAll(${JSON.stringify(sel)})].slice(0, 4).map((e) => {
      const c = e.cloneNode(false);
      c.style.forcedColorAdjust = "none";
      e.parentElement.append(c);
      const a = getComputedStyle(e);
      const b = getComputedStyle(c);
      const out = { got: a.backgroundColor + " " + a.backgroundImage, want: b.backgroundColor + " " + b.backgroundImage };
      c.remove();
      return out;
    })`);
    t.assert(list.length > 0, `A11: no node for ${sel}`);
    for (const x of list) t.eq(x.got, x.want, `A11: ${sel} in the forced-colour mode:`);
  };
  for (const sel of ['[data-testid="panel-2"] .chartCore__legendItem i', ".hbar__legendItem > i", ".pie__swatch", ".bargauge__track--unfilled", ".bargauge__fill", ".bargauge__cell", ".timeline__legend-item i"]) await kept(sel);
  // The swatches of the cards: the time series, the horizontal bars and the state timeline.
  t.assert(await tooltipAt(p, 2, 0.5), "A11: the card of the time series shows");
  await kept('[data-testid="panel-2"] .chartCore__tipRow i');
  await p.hover('[data-testid="panel-1"] .hbar__row', 0.6, 0.5);
  await p.waitFor(`!document.querySelector('[data-testid="panel-1"] .hbar__tip').hidden`, { what: "the card of the bars" });
  await kept(".hbar__tipRow > i");
  await p.hover('[data-testid="panel-6"] .timeline__canvas', 0.3, 0.3);
  await p.waitFor(`!document.querySelector('[data-testid="timeline-6-tip"]').hidden`, { what: "the card of the states" });
  await kept(".timeline__tip-row i");
}

// ------------------------------------------------------------------------------------------------------------------------ B525 (A5)

const hostVar = { kind: "custom", name: "host", label: "Host", hide: "none", options: [{ text: "Alpha", value: "a" }, { text: "Bravo", value: "b" }, { text: "Charlie", value: "c" }], multi: true, include_all: true, all_value: null, default: ["$__all"] };
const envVar = { kind: "custom", name: "env", label: "Environment", hide: "none", options: [{ text: "Production", value: "prod" }, { text: "Preproduction", value: "preprod" }], multi: false, include_all: false, all_value: null, default: ["prod"] };

async function b525(t) {
  // The queries do not name `env`: a change of `env` changes the titles only, and the page draws no plot again.
  const plots = [
    [1, "timeseries", "Load", SERIES, "time_series", {}, ".chartCore__overlay", "time series chart"],
    [2, "barchart", "Bars", BARS, "table", { orientation: "vertical" }, ".chartCore__overlay", "bar chart"],
    [3, "barchart", "HBars", BARS, "table", { orientation: "horizontal" }, ".hbar", "bar chart"],
    [4, "piechart", "Pie", BARS, "table", {}, ".pie__canvas", "pie chart"],
    [5, "table", "Table", BARS, "table", {}, ".vtable__scroll", "table"],
    [6, "gauge", "Gauge", ["SELECT 47 AS v"], "table", {}, ".gauge", "gauge chart"],
    [7, "state_timeline", "States", STATES, "table", {}, ".timeline__canvas", "state timeline"],
  ];
  const d = doc("imp-names", "Names", [
    section(null, plots.map(([id, type, title, sql, format, options], i) => P(id, type, `${title} \${env}`, sql, { grid: g((i % 4) * 6, Math.floor(i / 4) * 6, 6, 6), format, options }))),
    { title: "Host ${host}", collapsed: false, repeat: { variable: "host" }, panels: [P(30, "timeseries", "Series ${host}", SERIES, { grid: g(0, 0, 24, 6), format: "time_series" })] },
  ], { time: RANGE, variables: [envVar, hostVar] });
  await ensure(t, d);
  const p = await open(t, "imp-names", { width: 1440, height: 2400 });
  await waitReady(p, [...plots.map((x) => x[0]), 30, "30-r2", "30-r3"]);
  // The copies of the repeated section: one name for each value.
  const copies = await p.eval(`[...document.querySelectorAll('[data-testid^="panel-30"] .chartCore__overlay')].map((e) => e.getAttribute("aria-label")).sort()`);
  t.eq(copies, ["Series Alpha, time series chart", "Series Bravo, time series chart", "Series Charlie, time series chart"], "A5: the names of the copies");
  const names = () => p.eval(`${JSON.stringify(plots.map(([id, , , , , , sel]) => [id, sel]))}.map(([id, sel]) => { const e = document.querySelector('[data-testid="panel-' + id + '"] ' + sel); return e ? e.getAttribute("aria-label") : null; })`);
  const want = (env) => plots.map(([, , title, , , , , kind]) => `${title} ${env}, ${kind}`);
  t.eq(await names(), want("Production"), "A5: the names of the plots");
  t.eq(await p.eval(`[...document.querySelectorAll("[aria-label]")].map((e) => e.getAttribute("aria-label")).filter((n) => n.includes("\${"))`), [], "A5: no name keeps a placeholder");
  // A change of `env`: the names follow with no new draw (the same nodes).
  await p.eval(`window.__plots = ${JSON.stringify(plots.map(([id, , , , , , sel]) => [id, sel]))}.map(([id, sel]) => document.querySelector('[data-testid="panel-' + id + '"] ' + sel))`);
  await openVariable(p, "env");
  await p.click('.listbox__item[data-value="preprod"]');
  await p.waitFor(`document.querySelector('[data-testid="panel-1"] .panel__title').textContent === "Load Preproduction"`, { what: "the new title" });
  await sleep(500);
  t.eq(await names(), want("Preproduction"), "A5: the names after the change of env");
  const same = await p.eval(`window.__plots.map((e) => e.isConnected)`);
  t.note(`A5: the nodes of the plots after the change are the same nodes: ${JSON.stringify(same)}`);
}

// ------------------------------------------------------------------------------------------------------------------------ B526 (A15, A18, D6)

async function b526(t) {
  const text = { id: 9, type: "text", title: "Notes", description: "", transparent: false, grid: g(18, 0, 6, 4), options: { mode: "markdown", content: ["Plain text."] }, links: [] };
  await ensure(t, doc("imp-frame", "Frames", [
    section(null, [
      P(1, "stat", "Stat", ["SELECT 7 AS v"], { grid: g(0, 0, 6, 4) }),
      P(2, "timeseries", "Series", SERIES, { grid: g(6, 0, 12, 8), format: "time_series" }),
      text,
      { id: 10, type: "clock", title: "Clock", description: "", transparent: false, grid: g(18, 4, 6, 4), options: newOptions("clock"), links: [] },
      P(3, "table", "Table", BARS, {
        grid: g(0, 8, 24, 8),
        fields: { defaults: { filterable: true }, overrides: [{ match: { by: "names", names: ["node", "blocks"], mode: "include" }, set: { inspect: true } }] },
      }),
    ]),
    section("Collapsed row", [P(40, "stat", "In a collapsed row", ["SELECT 5 AS v"], { grid: g(0, 0, 6, 4) })], true),
  ], { time: RANGE }));
  // A18: the queries wait. Each frame in the state idle, queued or loading has aria-busy="true"; the text and the clock have none.
  const p = await t.page({ width: 1440, height: 1400 });
  const hold = p.holdWhen((r) => r.method === "POST" && /\/panels\/\d+\/query$/.test(r.url));
  await p.goto(t.url("d/imp-frame"));
  await p.waitFor(`[1, 2, 3].every((id) => ["queued", "loading"].includes(document.querySelector('[data-testid="panel-' + id + '"]')?.dataset.state))`, { what: "the frames wait", timeout: 20000 });
  await p.waitFor(`document.querySelector('[data-testid="panel-10"]')?.dataset.state === "ready"`, { what: "the clock" });
  const frames = () => p.eval(`[...document.querySelectorAll("section.panel")].map((e) => [e.dataset.testid, e.dataset.state, e.getAttribute("aria-busy")])`);
  const waiting = await frames();
  for (const [id, state, busy] of waiting) t.eq(busy, ["idle", "queued", "loading"].includes(state) ? "true" : null, `A18: ${id} in the state ${state}: aria-busy`);
  t.assert(waiting.filter(([, , busy]) => busy === "true").length >= 3, `A18: three waiting frames ${JSON.stringify(waiting)}`);
  hold.release();
  await waitReady(p, [1, 2, 3]);
  for (const [id, state, busy] of await frames()) t.eq(busy, ["idle", "queued", "loading"].includes(state) ? "true" : null, `A18: ${id} in the state ${state} after the answers: aria-busy`);
  // A15: the name of the toggle of a collapsed section has a space before the count.
  t.eq(await p.eval(`[...document.querySelectorAll(".section__toggle")].map((b) => b.textContent)`), ["Collapsed row (1 panel)"], "A15: the text of the toggle");
  t.eq(await axName(p, ".section__toggle"), "Collapsed row (1 panel)", "A15: the accessible name of the toggle");
  // D6: the icon-only buttons of the table have a tooltip with the short text. Its side follows the edge of the button.
  const tips = await p.eval(`[...document.querySelectorAll('[data-testid="table-3"] .vtable__filter, [data-testid="table-3"] tbody tr:first-child .cell-inspect')].map((b) => [b.className, b.getAttribute("aria-label"), b.getAttribute("data-tooltip"), b.getAttribute("data-tooltip-align")])`);
  t.eq(tips, [
    ["vtable__filter", "Filter node", "Filter", "start"],
    ["vtable__filter", "Filter blocks", "Filter", "end"],
    ["vtable__filter", "Filter errors", "Filter", "end"],
    ["cell-inspect", "Inspect value", "Inspect value", null],
    ["cell-inspect cell-inspect--left", "Inspect value", "Inspect value", null],
  ], "D6: the tooltips of the table buttons");
  // The tooltip shows on keyboard focus, and the accessible name stays the label of the button.
  await p.eval(`document.querySelector('[data-testid="table-3"] thead th:nth-child(2) .dataTable__sort').focus()`);
  await p.press("Tab");
  t.eq(await p.eval(`document.activeElement && document.activeElement.dataset.testid`), "filter-3-1", "D6: the focus is on the filter button");
  await sleep(700);
  t.eq(await p.eval(`getComputedStyle(document.activeElement, "::after").display`), "block", "D6: the tooltip of the filter shows on focus");
  t.eq(await axName(p, '[data-testid="filter-3-1"]'), "Filter blocks", "D6: the accessible name of the filter button");
  // The cell clips what goes out of it: the tooltip of "Inspect value" stands beside the button, inside the cell (the right edge, then the left edge).
  for (const col of [1, 2]) {
    const cell = `[data-testid="table-3"] tbody tr:first-child > td:nth-child(${col})`;
    await p.hover(cell, 0.5, 0.5);
    await p.eval(`document.querySelector('${cell} > .cell-inspect').focus()`);
    await sleep(700);
    const b = await p.eval(`(() => {
      const btn = document.activeElement;
      const a = getComputedStyle(btn, "::after");
      const r = btn.getBoundingClientRect();
      const c = btn.parentElement.getBoundingClientRect();
      const w = parseFloat(a.width), h = parseFloat(a.height), x = r.left + parseFloat(a.left), y = r.top + parseFloat(a.top) - h / 2;
      return { display: a.display, text: a.content, tip: [x, y, x + w, y + h].map(Math.round), cell: [c.left, c.top, c.right, c.bottom].map(Math.round) };
    })()`);
    t.eq(b.display, "block", `D6: the tooltip of the inspect button of column ${col} shows on focus`);
    t.assert(b.tip[0] >= b.cell[0] - 1 && b.tip[1] >= b.cell[1] - 1 && b.tip[2] <= b.cell[2] + 1 && b.tip[3] <= b.cell[3] + 1, `D6: the cell cuts the tooltip of the inspect button of column ${col}: ${JSON.stringify(b)}`);
  }
}

// ------------------------------------------------------------------------------------------------------------------------ B527 (A13, treemap)

// The treemap is Hune code, not the chart engine: on a touch screen a tap shows the card of the cell, and the card stays after the touch ends.
const TREE_SQL = "SELECT * FROM (SELECT 'eu' AS grp, 'paris' AS name, toFloat64(900) AS size UNION ALL SELECT 'eu', 'london', 700 UNION ALL SELECT 'us', 'nyc', 1200 UNION ALL SELECT 'us', 'sfo', 650)";

async function b527(t) {
  await ensure(t, doc("imp527", "Treemap on touch", [section(null, [P(1, "treemap", "Sizes", TREE_SQL, { grid: g(0, 0, 24, 10), options: { label_field: "name", group_field: "grp", size_field: "size" } })])], { time: RANGE }));
  const p = await t.page({ width: 390, height: 844 });
  await p.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
  await p.goto(t.dash("imp527"));
  await p.idle();
  await waitReady(p, [1]);
  await p.waitFor(`!!document.querySelector('[data-testid="panel-1"] .panel__plot')?.dataset.treemap`, { what: "the treemap is drawn" });
  const tip = '[data-testid="treemap-1-tip"]';
  const centre = (name) => p.eval(`(() => { const n = [...document.querySelectorAll('[data-testid="panel-1"] .tm__node.is-tile')].find((e) => e.textContent.includes(${JSON.stringify(name)})); const r = n.getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; })()`);
  const tap = async ({ x, y }) => {
    await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y }] });
    await sleep(60);
    await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    await sleep(400);
  };
  await tap(await centre("nyc"));
  t.eq(await p.eval(`[document.querySelector('${tip}').hidden, document.querySelector('${tip} .tm__title')?.textContent ?? null]`), [false, "us/nyc"], "A13: a tap on a tile shows its card, and the card stays after the touch ends");
  t.assert((await p.eval(`document.querySelector('[data-testid="treemap-1-live"]')?.textContent || ""`)).includes("us/nyc"), "A13: the live element reads the card of the tap");
  await tap(await centre("paris"));
  t.eq(await p.eval(`document.querySelector('${tip} .tm__title')?.textContent ?? null`), "eu/paris", "A13: a tap on another tile shows its card");
  await p.eval(`document.activeElement.blur()`);
  await sleep(100);
  t.eq(await p.eval(`document.querySelector('${tip}').hidden`), true, "A13: the card closes when the map loses the focus");
}

export const cases = [
  { id: "B522", name: "impeccable panels A1: the clock time is one line that fits its box at 1920, 1100 and 390 px, dark and light (a DOM measure)", run: b522, timeout: 240000 },
  { id: "B523", name: "impeccable panels A6: a table legend keeps its value columns in view at 390 and 1100 px; a long name ends with an ellipsis", run: b523, timeout: 180000 },
  { id: "B524", name: "impeccable panels A4, A11: the value inside a horizontal bar has 4.5:1 in both themes; swatches and bars keep their colours in forced colours", run: b524, timeout: 180000 },
  { id: "B525", name: "impeccable panels A5: the plot names use the title after the replacement of the variables, for copies and after a change of a value", run: b525, timeout: 180000 },
  { id: "B526", name: "impeccable panels A15, A18, D6: the name of a collapsed section, aria-busy on waiting frames, the tooltips of the table buttons", run: b526, timeout: 180000 },
  { id: "B527", name: "impeccable panels A13: on a touch screen a tap on a treemap tile shows its card, and the card stays after the touch ends", run: b527, timeout: 120000 },
];
