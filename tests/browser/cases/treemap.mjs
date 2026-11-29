// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases B470 to B479 (9.19l, 4.33j): the treemap panel.
// B470 the defaults. B471 the five tilings and a resize. B472 groups, path, card and hostile text. B473 the colours in both themes. B474 the menu of the links.
// B475 the keyboard, the screen reader and "View data". B476 the errors. B477 the caps. B478 the loading preview and a sheet that does not load.
// B479 the leak case.
// The layout is checked against `treemap_layout.js` (FE-110 holds the vectors of the plugin): the case computes the layout of the same tree for the box that
// the page has, and compares the rectangles of the record `data-treemap`. All the data is synthetic.
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { doc, section } from "../lib/docs.mjs";
import { enterEdit, openPanelEditor } from "../lib/ed.mjs";
import { ROOT } from "../lib/env.mjs";
import { sleep, waitPanelsReady } from "../lib/h.mjs";

const web = (file) => import(pathToFileURL(join(ROOT, "web/js", file)).href);

const EVIL = "<img src=x onerror=window.__alerted=1>";
const g = (x, y, w, h) => ({ x, y, w, h });
const OPTIONS = { tiling: "squarify", label_field: null, size_field: null, color_field: null, group_field: null, label_fields: [], path_separator: null };
const treemap = (id, title, sql, grid, options = {}, defaults = {}, overrides = []) => ({
  id, type: "treemap", title, description: "", transparent: false, grid,
  data: { query: { source: "prod", format: "table", sql: [one(sql)], min_interval: null, max_data_points: null } },
  transforms: [], fields: { defaults, overrides }, options: { ...OPTIONS, ...options }, links: [],
});
// A line of SQL holds no line end (4.16): a text with line ends becomes one line.
const one = (sql) => sql.replace(/\s*\n\s*/g, " ");
const create = async (t, d) => {
  const r = await t.api.create("transit", d);
  t.assert(r.status === 201, `create ${d.uid}: ${r.status} ${r.text.slice(0, 400)}`);
};
const q = (id) => `[data-testid="panel-${id}"] .panel__plot`;
const hookOf = (p, id) => p.eval(`JSON.parse(document.querySelector('${q(id)}')?.dataset.treemap || "null")`);
const drawn = (p, id) => p.waitFor(`!!document.querySelector('${q(id)}')?.dataset.treemap`, { what: `treemap ${id} drawn` });

// The tree of a list of rows [path, size] for the layout function. A path with `/` has levels.
function treeOf(rows) {
  const root = { value: 0, children: [], by: new Map() };
  for (const [path, size] of rows) {
    if (!(size > 0)) continue;
    let at = root;
    for (const part of path.split("/")) {
      let c = at.by.get(part);
      if (!c) at.by.set(part, (c = { value: 0, children: [], by: new Map() })), at.children.push(c);
      at = c;
    }
    at.value = size;
  }
  const total = (n) => (n.children.length ? (n.value = n.children.reduce((a, c) => a + total(c), 0)) : n.value);
  total(root);
  return root;
}

/** The expected `[x, y, w, h, kind]` of each node for a box, with the layout module. */
async function expected(rows, w, h, tiling) {
  const L = await web("treemap_layout.js");
  return L.layoutTreemap(treeOf(rows), w, h, tiling, L.PAGE_PADDING).map((r) => [r.x, r.y, r.w, r.h, r.node.children.length ? "group" : "tile"]);
}
const rectsOf = (hook) => hook.nodes.map((n) => [n[1], n[2], n[3], n[4], n[5]]);

// The colour [r, g, b, a] of a pixel of the canvas of panel `id`, in CSS pixels.
const pixelAt = (p, id, x, y) => p.eval(`(() => { const c = document.querySelector('[data-testid="treemap-${id}"] canvas'); const k = c.width / c.getBoundingClientRect().width; return [...c.getContext("2d").getImageData(Math.round(${x} * k), Math.round(${y} * k), 1, 1).data]; })()`);

/** The page position of the node with the path `path`: the point at `fx`, `fy` of its rectangle. */
async function pointOf(p, id, path, fx = 0.5, fy = 0.5) {
  const hook = await hookOf(p, id);
  const n = hook.nodes.find((x) => x[0] === path);
  if (!n) throw new Error(`no node ${path}: ${JSON.stringify(hook.nodes.map((x) => x[0]))}`);
  const r = await p.eval(`(() => { const b = document.querySelector('[data-testid="treemap-${id}"] canvas').getBoundingClientRect(); return [b.left, b.top]; })()`);
  return [r[0] + n[1] + n[3] * fx, r[1] + n[2] + n[4] * fy];
}
const move = (p, x, y) => p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y });
const clickAt = async (p, x, y) => {
  await move(p, x, y);
  await p.send("Input.dispatchMouseEvent", { type: "mousePressed", x, y, button: "left", clickCount: 1 });
  await p.send("Input.dispatchMouseEvent", { type: "mouseReleased", x, y, button: "left", clickCount: 1 });
};
const cardOf = (p, id) => p.eval(`(() => { const c = document.querySelector('[data-testid="treemap-${id}-tip"]'); return { hidden: c.hidden, title: c.querySelector(".tm__title")?.textContent ?? null, rows: [...c.querySelectorAll(".tm__row")].map((r) => [r.children[0].textContent, r.children[1].textContent]), imgs: c.querySelectorAll("img").length, alerted: !!window.__alerted }; })()`);
const textsOf = (p, id) => p.eval(`(() => { const c = document.querySelector('[data-testid="treemap-${id}"] canvas'); return (window.__tmTexts.get(c) || []).map((x) => ({ ...x })); })()`);

/** An init script that records each text of a canvas with the ink (fillStyle) at the moment of the call, and the live listeners and callbacks. */
const RECORDER = `(() => {
  const texts = new WeakMap();
  const proto = CanvasRenderingContext2D.prototype;
  const fill = proto.fillText;
  const clear = proto.clearRect;
  proto.fillText = function (text, x, y, ...rest) {
    let list = texts.get(this.canvas);
    if (!list) texts.set(this.canvas, (list = []));
    list.push({ text: String(text), ink: String(this.fillStyle), x, y });
    return fill.call(this, text, x, y, ...rest);
  };
  proto.clearRect = function (x, y, w, h) {
    if (x === 0 && y === 0) texts.set(this.canvas, []);
    return clear.call(this, x, y, w, h);
  };
  window.__tmTexts = texts;
  // The live listeners on the document, the window and the media queries; the pending frame callbacks; the live intervals; the observed boxes.
  const live = new Set();
  const key = (target, type, fn, capture) => ({ target, type, fn, capture });
  const same = (a, b) => a.target === b.target && a.type === b.type && a.fn === b.fn && a.capture === b.capture;
  const add = EventTarget.prototype.addEventListener;
  const remove = EventTarget.prototype.removeEventListener;
  EventTarget.prototype.addEventListener = function (type, fn, opts) {
    const capture = typeof opts === "boolean" ? opts : !!(opts && opts.capture);
    const k = key(this, type, fn, capture);
    if (!([...live].some((x) => same(x, k)))) live.add(k);
    if (opts && typeof opts === "object" && opts.once) {
      const wrapped = (...a) => { for (const x of live) if (same(x, k)) live.delete(x); return fn.apply(this, a); };
      return add.call(this, type, wrapped, opts);
    }
    return add.call(this, type, fn, opts);
  };
  EventTarget.prototype.removeEventListener = function (type, fn, opts) {
    const capture = typeof opts === "boolean" ? opts : !!(opts && opts.capture);
    const k = key(this, type, fn, capture);
    for (const x of [...live]) if (same(x, k)) live.delete(x);
    return remove.call(this, type, fn, opts);
  };
  const frames = new Set();
  const raf = window.requestAnimationFrame.bind(window);
  const caf = window.cancelAnimationFrame.bind(window);
  window.requestAnimationFrame = (fn) => { const id = raf((t) => { frames.delete(id); fn(t); }); frames.add(id); return id; };
  window.cancelAnimationFrame = (id) => { frames.delete(id); caf(id); };
  const intervals = new Set();
  const si = window.setInterval.bind(window);
  const ci = window.clearInterval.bind(window);
  window.setInterval = (...a) => { const id = si(...a); intervals.add(id); return id; };
  window.clearInterval = (id) => { intervals.delete(id); ci(id); };
  const observers = new Set();
  const RO = window.ResizeObserver;
  window.ResizeObserver = class extends RO {
    constructor(cb) { super(cb); this.__boxes = new Set(); observers.add(this); }
    observe(el, o) { this.__boxes.add(el); return super.observe(el, o); }
    disconnect() { this.__boxes.clear(); return super.disconnect(); }
  };
  window.__leaks = () => ({
    document: [...live].filter((x) => x.target === document).map((x) => x.type).sort(),
    window: [...live].filter((x) => x.target === window).map((x) => x.type).sort(),
    media: [...live].filter((x) => x.target instanceof MediaQueryList).length,
    frames: frames.size,
    intervals: intervals.size,
    observed: [...observers].reduce((n, o) => n + [...o.__boxes].filter((e) => e.isConnected && e.classList.contains("tm")).length, 0),
    detached: [...observers].reduce((n, o) => n + [...o.__boxes].filter((e) => !e.isConnected && e.classList.contains("tm")).length, 0),
  });
})();`;
const record = (p) => p.send("Page.addScriptToEvaluateOnNewDocument", { source: RECORDER });

// ---- B470 -----------------------------------------------------------------------------------------------------------------------------

const FLAT = [["a", 120], ["b", 60], ["c", 40], ["d", 30], ["e", 20], ["f", 10]];
const FLAT_SQL = `SELECT * FROM (${FLAT.map(([n, s], i) => `SELECT '${n}' AS name, toFloat64(${s}) AS size${i ? "" : ""}`).join(" UNION ALL ")})`;

// ---- B471 -----------------------------------------------------------------------------------------------------------------------------

const GROUPED = [["A/a1", 34], ["A/a2", 21], ["A/a3", 13], ["B/b1", 8], ["B/b2", 8], ["B/b3", 5], ["B/b4", 3], ["C/c1", 2], ["C/c2", 2], ["C/c3", 1], ["C/c4", 1], ["D/d1", 15]];
const GROUPED_SQL = `SELECT * FROM (${GROUPED.map(([p, s]) => `SELECT '${p.split("/")[0]}' AS grp, '${p.split("/")[1]}' AS name, toFloat64(${s}) AS size`).join(" UNION ALL ")})`;

// ---- B472 -----------------------------------------------------------------------------------------------------------------------------

const CARD_SQL = `SELECT * FROM (
  SELECT 'G1' AS grp, '${EVIL}' AS name, toFloat64(2000) AS size, toFloat64(10) AS ratio, 'h1' AS host UNION ALL
  SELECT 'G1', 'beta', 1500, 60, '' UNION ALL
  SELECT 'G2', 'gamma', 900, 90, 'h3' UNION ALL
  SELECT '', 'loose', 400, 30, 'h4')`;
const PATH_SQL = "SELECT * FROM (SELECT 'x/y/1' AS name, toFloat64(8) AS size UNION ALL SELECT 'x/y/2', 4 UNION ALL SELECT 'x/z', 6 UNION ALL SELECT 'w', 9)";

// ---- B473 -----------------------------------------------------------------------------------------------------------------------------

// Five tiles of the sizes 50 to 10, with the colour values 0, 25, 50, 75 and 100 in this order, and a sixth tile with no colour value.
const COLOUR_SQL = `SELECT * FROM (
  SELECT 'p0' AS name, toFloat64(50) AS size, toFloat64(0) AS v UNION ALL SELECT 'p25', 40, 25 UNION ALL SELECT 'p50', 30, 50 UNION ALL
  SELECT 'p75', 20, 75 UNION ALL SELECT 'p100', 10, 100 UNION ALL SELECT 'pnull', 5, CAST(NULL, 'Nullable(Float64)'))`;
const COLOUR_PANELS = [
  ["thresholds", {}, { dark: ["#73BF69", "#73BF69", "#73BF69", "#73BF69", "#F2495C", "#73BF69"], light: ["#56A64B", "#56A64B", "#56A64B", "#56A64B", "#E02F44", "#56A64B"] }],
  ["custom thresholds", { thresholds: { mode: "absolute", steps: [{ value: null, color: "blue" }, { value: 40, color: "orange" }, { value: 70, color: "purple" }] } },
    { dark: ["#5794F2", "#5794F2", "#FF9830", "#B877D9", "#B877D9", "#5794F2"], light: ["#3274D9", "#3274D9", "#FF780A", "#A352CC", "#A352CC", "#3274D9"] }],
  ["fixed", { color: { mode: "fixed", fixed: "purple" } }, { dark: Array(6).fill("#B877D9"), light: Array(6).fill("#A352CC") }],
  ["continuous", { color: { mode: "continuous_gr_yl_rd", fixed: null }, min: 0, max: 100 },
    { dark: ["#73bf69", "#b4cb4c", "#e2c03d", "#f39045", "#f2495c", "#73bf69"], light: ["#56a64b", "#a0b52e", "#d5ac20", "#e5792a", "#e02f44", "#56a64b"] }],
  ["blues", { color: { mode: "continuous_blues", fixed: null }, min: 0, max: 100 },
    { dark: ["#181b1f", "#1a2c48", "#1c3e72", "#1d4f9b", "#1f60c4", "#181b1f"], light: ["#ffffff", "#c4d3eb", "#89a8d8", "#4d7cc4", "#1250b0", "#ffffff"] }],
  ["mapping", { mappings: [{ kind: "value", value: "25", text: null, color: "purple" }] }, { dark: ["#73BF69", "#B877D9", "#73BF69", "#73BF69", "#F2495C", "#73BF69"], light: ["#56A64B", "#A352CC", "#56A64B", "#56A64B", "#E02F44", "#56A64B"] }],
];

// ---- B474 -----------------------------------------------------------------------------------------------------------------------------

const LINK_SQL = `SELECT * FROM (
  SELECT 'G1' AS grp, 'alpha' AS name, toFloat64(40) AS size, 'javascript:alert(1)' AS evil UNION ALL
  SELECT 'G1', 'beta', 30, '/d/x' UNION ALL SELECT 'G2', 'gamma', 20, '/d/y')`;

// ---- B475 -----------------------------------------------------------------------------------------------------------------------------

const KEY_SQL = `SELECT * FROM (
  SELECT 'G1' AS grp, 'alpha' AS name, toFloat64(40) AS size UNION ALL SELECT 'G1', 'beta', 30 UNION ALL SELECT 'G2', 'gamma', 20 UNION ALL
  SELECT 'G2', 'nosize', CAST(NULL, 'Nullable(Float64)') UNION ALL SELECT 'G2', 'zero', 0)`;

// ---- B476 -----------------------------------------------------------------------------------------------------------------------------

// The two rows come in a fixed order: a UNION ALL of ClickHouse gives its parts in any order, and the messages name the row.
const rows2 = (a, b) => `SELECT name, size FROM (SELECT 1 AS k, ${a} UNION ALL SELECT 2, ${b}) ORDER BY k`;
const ERRORS = [
  ["no text field", "SELECT 1 AS size", {}, "The data has no text field: add a text column for the label, or choose the field in the options."],
  ["no number field", "SELECT 'a' AS name", {}, "The data has no number field: add a number column for the size, or choose the field in the options."],
  ["no such name", "SELECT 'a' AS name, 1 AS size", { label_field: "zzz" }, "No field has the name zzz."],
  ["no such extra name", "SELECT 'a' AS name, 1 AS size", { label_fields: ["size", "nope"] }, "No field has the name nope."],
  ["label kind", "SELECT 'a' AS name, 1 AS size", { label_field: "size" }, "The label field size is not a text field."],
  ["size kind", "SELECT 'a' AS name, 1 AS size", { size_field: "name" }, "The size field name is not a number field."],
  ["color kind", "SELECT 'a' AS name, 1 AS size", { color_field: "name" }, "The color field name is not a number field."],
  ["group kind", "SELECT 'a' AS name, 1 AS size, now() AS moment", { group_field: "moment" }, "The group field moment is not a text or number field."],
  ["null label", "SELECT CAST(NULL, 'Nullable(String)') AS name, 1 AS size", {}, "Row 1 has no label in the field name."],
  ["negative", rows2("'a' AS name, toFloat64(1) AS size", "'b', -5"), {}, "Row 2 has the size -5. A size must be 0 or more and finite."],
  ["infinite", "SELECT 'a' AS name, inf AS size", {}, "Row 1 has the size Infinity. A size must be 0 or more and finite."],
  ["repeat", rows2("'a' AS name, toFloat64(1) AS size", "'a', 2"), {}, "Row 2 repeats the tile a. Each tile needs its own label."],
  ["tile and group", rows2("'a' AS name, toFloat64(1) AS size", "'a/b', 2"), { path_separator: "/" }, "Row 2: the tile a has a size and also has sub-tiles."],
  ["empty part", "SELECT 'a//b' AS name, 1 AS size", { path_separator: "/" }, "Row 1: the label a//b has an empty part."],
  ["too large", rows2("'a' AS name, toFloat64(1) AS size", "'b', toFloat64('1e155')"), {}, "Row 2 has the size 1e+155. A size above 0 must be from 1e-60 to 1e60."],
  ["too small", rows2("'a' AS name, toFloat64(1) AS size", "'b', toFloat64('5e-324')"), {}, "Row 2 has the size 5e-324. A size above 0 must be from 1e-60 to 1e60."],
  ["too far apart", rows2("'a' AS name, toFloat64(1) AS size", "'b', toFloat64('1e-16')"), {}, "The sizes are too far apart to draw."],
];

// ---- B477 -----------------------------------------------------------------------------------------------------------------------------

const ROWS_SQL = "SELECT concat('n', toString(number)) AS name, toFloat64(number + 1) AS size FROM numbers(5001)";
const FIVE_SQL = "SELECT concat('n', toString(number)) AS name, toFloat64(number + 1) AS size FROM numbers(5000)";
const DEPTH_SQL = "SELECT 'a/b/c/d/e/f/g/h/i' AS name, toFloat64(1) AS size";
const NODES_SQL = "SELECT concat('g', toString(number), '/h/t') AS name, toFloat64(1) AS size FROM numbers(3333) UNION ALL SELECT 'z', toFloat64(1) UNION ALL SELECT 'y', toFloat64(1)";

export const cases = [
  {
    id: "B470",
    name: "the treemap with the defaults: the tiles in the box of the body with no padding, the layout of the module, the colours of the thresholds in both themes (9.19l)",
    async run(t) {
      const uid = "b470-tree";
      await create(t, doc(uid, "Treemap B470", [section(null, [treemap(1, "Tiles", FLAT_SQL, g(0, 0, 24, 10))])]));
      for (const scheme of ["dark", "light"]) {
        const p = await t.page({ width: 1200, height: 700 });
        await p.emulateColorScheme(scheme);
        await record(p);
        await p.goto(t.dash(uid));
        await p.idle();
        await waitPanelsReady(p, [1]);
        await drawn(p, 1);
        const h = await hookOf(p, 1);
        t.eq([h.rows, h.tiles, h.groups, h.levels, h.tiling, h.skipped], [6, 6, 0, 1, "squarify", { none: 0, zero: 0 }], `${scheme}: the record ${JSON.stringify({ ...h, nodes: h.nodes.length })}`);
        // The body has no padding: the canvas has the box of the content element.
        const box = await p.eval(`(() => { const c = document.querySelector('${q(1)}').closest(".panel__content"); const k = document.querySelector('[data-testid="treemap-1"] canvas'); const a = c.getBoundingClientRect(); const b = k.getBoundingClientRect(); return { pad: getComputedStyle(c).padding, ca: [a.left, a.top, a.width, a.height], cb: [b.left, b.top, b.width, b.height] }; })()`);
        t.eq(box.pad, "0px", `${scheme}: no padding of the body`);
        t.eq(box.cb.map(Math.round), box.ca.map(Math.round), `${scheme}: the canvas has the box of the body`);
        t.eq([h.w, h.h], [Math.round(box.cb[2]), Math.round(box.cb[3])], `${scheme}: the box of the record is the box of the canvas`);
        // The rectangles are the layout of the module for this box.
        t.eq(rectsOf(h), await expected(FLAT, h.w, h.h, "squarify"), `${scheme}: the rectangles`);
        // The colours: the size of the tile `a` is 120 (red from 80), the others are green.
        const dark = scheme === "dark";
        const want = Object.fromEntries(FLAT.map(([n, s]) => [n, s >= 80 ? (dark ? "#F2495C" : "#E02F44") : dark ? "#73BF69" : "#56A64B"]));
        for (const [path, , , , , kind, fill] of h.nodes) t.eq([kind, fill.toUpperCase()], ["tile", want[path]], `${scheme}: the colour of ${path}`);
        t.assert(h.labels >= 3, `${scheme}: labels drawn: ${h.labels}`);
        // The ink of each label has 4.5:1 with its fill.
        const C = await web("colors.js");
        const texts = await textsOf(p, 1);
        t.assert(texts.length === h.labels, `${scheme}: ${texts.length} texts and ${h.labels} labels`);
        for (const x of texts) {
          const fill = h.nodes.find((n) => n[0] === x.text)[6];
          const [a, b] = [C.relativeLuminance(fill), C.relativeLuminance(x.ink)];
          t.assert((Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05) >= 4.5, `${scheme}: the ink ${x.ink} on ${fill}`);
        }
        t.eq(await p.attr(`[data-testid="panel-1"]`, "data-state"), "ready", `${scheme}: state`);
        t.eq(p.unexpectedProblems(), [], `${scheme}: page problems`);
      }
      // The editor of a treemap with no `color` member shows the colour mode that the page draws: the thresholds (9.14).
      const e = await t.page({ width: 1500, height: 1100 });
      await e.goto(t.dash(uid));
      await waitPanelsReady(e, [1]);
      await enterEdit(e);
      await openPanelEditor(e, 1);
      await e.waitSel('[data-testid="color-mode"]', { timeout: 30000 });
      t.eq(await e.eval(`document.querySelector('[data-testid="color-mode"]').value`), "thresholds", "the editor shows the colour mode thresholds");
      // The format of the query is `table` only (4.33j, rule 4).
      t.eq(await e.eval(`document.querySelector('[aria-label="Format"]')?.textContent.trim()`), "Table", "the format control offers the format table only");
    },
  },
  {
    id: "B471",
    name: "the five tilings give the rectangles of the layout module, and a new size of the panel gives the rectangles of the new box (9.19l, section 2)",
    async run(t) {
      const uid = "b471-tree";
      const tilings = ["squarify", "binary", "slice", "dice", "slice_dice"];
      const panels = tilings.map((tiling, i) => treemap(i + 1, tiling, GROUPED_SQL, g((i % 2) * 12, Math.floor(i / 2) * 9, 12, 9), { tiling, label_field: "name", size_field: "size", color_field: "size", group_field: "grp" }));
      await create(t, doc(uid, "Treemap B471", [section(null, panels)]));
      const p = await t.page({ width: 1300, height: 1000 });
      await p.goto(t.dash(uid));
      await p.idle();
      const ids = tilings.map((_, i) => i + 1);
      await waitPanelsReady(p, ids);
      for (const id of ids) await drawn(p, id);
      for (const [i, tiling] of tilings.entries()) {
        const h = await hookOf(p, i + 1);
        t.eq([h.tiles, h.groups, h.levels, h.tiling], [12, 4, 2, tiling], `${tiling}: counts`);
        t.eq(rectsOf(h), await expected(GROUPED, h.w, h.h, tiling), `${tiling}: the rectangles for ${h.w} x ${h.h}`);
      }
      // A new size of the window: each panel draws again at its new box, and the rectangles follow the module.
      const before = await hookOf(p, 1);
      await p.send("Emulation.setDeviceMetricsOverride", { width: 900, height: 1000, deviceScaleFactor: 1, mobile: false });
      await p.waitFor(`JSON.parse(document.querySelector('${q(1)}').dataset.treemap).w !== ${before.w}`, { what: "the new box" });
      await sleep(300);
      for (const [i, tiling] of tilings.entries()) {
        const h = await hookOf(p, i + 1);
        t.assert(h.w !== before.w || i > 0, `${tiling}: the box changed`);
        t.eq(rectsOf(h), await expected(GROUPED, h.w, h.h, tiling), `${tiling}: the rectangles for the new box ${h.w} x ${h.h}`);
      }
      t.eq(p.unexpectedProblems(), [], "page problems");
    },
  },
  {
    id: "B472",
    name: "groups and path: the levels, the card of a tile and of a group, the extra rows, the unit of the size and a hostile label as text (9.19l)",
    async run(t) {
      const uid = "b472-tree";
      const card = treemap(1, "Card", CARD_SQL, g(0, 0, 24, 10), { label_field: "name", size_field: "size", color_field: "ratio", group_field: "grp", label_fields: ["host", "ratio"] }, {}, [{ match: { by: "name", value: "size" }, set: { unit: "bytes", decimals: 1 } }]);
      const path = treemap(2, "Path", PATH_SQL, g(0, 10, 24, 8), { path_separator: "/" });
      await create(t, doc(uid, "Treemap B472", [section(null, [card, path])]));
      const p = await t.open(t.dash(uid), { width: 1200, height: 1000 });
      await p.eval("window.alert = () => { window.__alerted = 1; }");
      await waitPanelsReady(p, [1, 2]);
      await drawn(p, 1);
      await drawn(p, 2);
      const h = await hookOf(p, 1);
      // A group with no value goes to the first level: `loose` is a tile of the first level.
      t.eq(h.nodes.map((n) => [n[0], n[5]]).sort(), [["G1", "group"], ["G1/beta", "tile"], [`G1/${EVIL}`, "tile"], ["G2", "group"], ["G2/gamma", "tile"], ["loose", "tile"]].sort(), "the nodes");
      const hp = await hookOf(p, 2);
      t.eq([hp.levels, hp.tiles, hp.groups], [3, 4, 2], "the levels of the path");
      t.eq(hp.nodes.map((n) => n[0]).sort(), ["w", "x", "x/y", "x/y/1", "x/y/2", "x/z"], "the paths");
      // The card of the tile with the hostile name: the title, the size with its unit, the extra rows.
      const [x, y] = await pointOf(p, 1, `G1/${EVIL}`, 0.5, 0.6);
      await move(p, x, y);
      await p.waitFor(`!document.querySelector('[data-testid="treemap-1-tip"]').hidden`, { what: "the card" });
      let c = await cardOf(p, 1);
      t.eq([c.title, c.rows], [EVIL, [["size", "2.0 KiB"], ["host", "h1"], ["ratio", "10"]]], `the card of a tile ${JSON.stringify(c)}`);
      t.eq([c.imgs, c.alerted], [0, false], "no element and no script from the label");
      // An extra field with no value has no row.
      const [bx, by] = await pointOf(p, 1, "G1/beta", 0.5, 0.6);
      await move(p, bx, by);
      await p.waitFor(`document.querySelector('[data-testid="treemap-1-tip"] .tm__title')?.textContent === "beta"`, { what: "the card of beta" });
      c = await cardOf(p, 1);
      t.eq(c.rows.map((r) => r[0]), ["size", "ratio"], "no row for the empty host");
      // The card of a group: its name, no row. The point is in its header.
      const [gx, gy] = await pointOf(p, 1, "G1", 0.5, 0);
      await move(p, gx, gy + 10);
      await p.waitFor(`document.querySelector('[data-testid="treemap-1-tip"] .tm__title')?.textContent === "G1"`, { what: "the card of the group" });
      c = await cardOf(p, 1);
      t.eq(c.rows, [], "the card of a group has no row");
      // The card leaves with the pointer.
      await move(p, 3, 3);
      await p.waitFor(`document.querySelector('[data-testid="treemap-1-tip"]').hidden`, { what: "the card gone" });
      // The hostile name is text in the description and in "View data".
      const desc = await p.text('[data-testid="treemap-1-desc"]');
      t.assert(desc.includes(EVIL) && desc.startsWith("4 tiles and 2 groups."), `the description: ${desc.slice(0, 120)}`);
      t.eq(await p.eval(`document.querySelector('[data-testid="panel-1"]').querySelectorAll("img").length`), 0, "no img in the panel");
      t.eq(await p.eval("!!window.__alerted"), false, "no script");
      t.eq(p.unexpectedProblems(), [], "page problems");
    },
  },
  {
    id: "B473",
    name: "the colours of a tile: thresholds, fixed, a gradient with its range, the base step of a null value and a mapping, in both themes (9.19l, section 3)",
    async run(t) {
      const uid = "b473-tree";
      const panels = COLOUR_PANELS.map(([title, defaults], i) => treemap(i + 1, title, COLOUR_SQL, g((i % 2) * 12, Math.floor(i / 2) * 8, 12, 8), { label_field: "name", size_field: "size", color_field: "v" }, defaults));
      // The palette gives one colour to all the tiles.
      panels.push(treemap(7, "palette", COLOUR_SQL, g(0, 24, 12, 8), { label_field: "name", size_field: "size", color_field: "v" }, { color: { mode: "palette", fixed: null } }));
      await create(t, doc(uid, "Treemap B473", [section(null, panels)]));
      for (const scheme of ["dark", "light"]) {
        const p = await t.page({ width: 1300, height: 1800 });
        await p.emulateColorScheme(scheme);
        await record(p);
        await p.goto(t.dash(uid));
        await p.idle();
        const ids = panels.map((x) => x.id);
        await waitPanelsReady(p, ids);
        for (const id of ids) await drawn(p, id);
        const C = await web("colors.js");
        for (const [i, [title, , want]] of COLOUR_PANELS.entries()) {
          const h = await hookOf(p, i + 1);
          // The tiles come in the order of the sizes 50, 40, 30, 20, 10, 5.
          const got = h.nodes.map((n) => n[6].toLowerCase());
          t.eq(got, want[scheme].map((c) => c.toLowerCase()), `${scheme} ${title}`);
          // The ink has 4.5:1 with the fill, also on the first colour of the blues.
          for (const x of await textsOf(p, i + 1)) {
            const fill = h.nodes.find((n) => n[0] === x.text)[6];
            const [a, b] = [C.relativeLuminance(fill), C.relativeLuminance(x.ink)];
            t.assert((Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05) >= 4.5, `${scheme} ${title}: the ink ${x.ink} on ${fill}`);
          }
        }
        // The note of the rows that are not drawn has an opaque background token, so its text keeps 4.5:1 over any tile (9.19l, section 1, rule 12).
        const dark = scheme === "dark";
        const fills = ["green", "red", "orange", "yellow", "blue", "purple", "dark-green", "dark-red", "dark-blue", "semi-dark-blue", "light-blue", "super-light-blue", "light-green"].map((n) => C.resolveFill(n, dark));
        const blends = await p.eval(`(() => {
          const cs = getComputedStyle(document.querySelector('[data-testid="treemap-1-skip"]'));
          const g = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
          const hex = (d) => "#" + [...d].slice(0, 3).map((v) => v.toString(16).padStart(2, "0")).join("");
          const px = (base, over) => { g.clearRect(0, 0, 1, 1); g.fillStyle = base; g.fillRect(0, 0, 1, 1); g.fillStyle = over; g.fillRect(0, 0, 1, 1); return hex(g.getImageData(0, 0, 1, 1).data); };
          return ${JSON.stringify(fills)}.map((fill) => [fill, px(fill, cs.backgroundColor), px("#000000", cs.color)]);
        })()`);
        for (const [fill, bg, fg] of blends) {
          const [a, b] = [C.relativeLuminance(bg), C.relativeLuminance(fg)];
          t.assert((Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05) >= 4.5, `${scheme}: the note text ${fg} on the note over ${fill} gives the background ${bg}`);
        }
        const pal = await hookOf(p, 7);
        t.eq(new Set(pal.nodes.map((n) => n[6])).size, 1, `${scheme} palette: one colour`);
        // The pixel of a tile has its fill: the canvas shows the colour of the record.
        const h4 = await hookOf(p, 4);
        const tile = h4.nodes[0];
        const px = await pixelAt(p, 4, tile[1] + tile[3] / 2, tile[2] + tile[4] - 8);
        const rgb = [1, 3, 5].map((k) => parseInt(tile[6].slice(k, k + 2), 16));
        t.assert(px[3] === 255 && rgb.every((v, k) => Math.abs(v - px[k]) <= 2), `${scheme}: the pixel ${px} is ${tile[6]}`);
        t.eq(p.unexpectedProblems(), [], `${scheme}: page problems`);
      }
    },
  },
  {
    id: "B474",
    name: "the menu of the links: the header, the items with the tokens of the row, a link that fails the check is no item, no menu for a group or a tile with no link (9.19l, section 5)",
    async run(t) {
      const uid = "b474-tree";
      const links = [
        { title: "Open", url: "https://example.org/?n=${__data.fields.name}", target_blank: true },
        { title: "Evil", url: "${__data.fields.evil}", target_blank: false },
        { title: "Relative", url: "/d/${__data.fields.name}", target_blank: false },
      ];
      const withLinks = treemap(1, "Links", LINK_SQL, g(0, 0, 12, 10), { label_field: "name", size_field: "size", color_field: "size", group_field: "grp" }, { links });
      const none = treemap(2, "No link", LINK_SQL, g(12, 0, 12, 10), { label_field: "name", size_field: "size", color_field: "size", group_field: "grp" });
      await create(t, doc(uid, "Treemap B474", [section(null, [withLinks, none])]));
      const p = await t.open(t.dash(uid), { width: 1300, height: 700 });
      await waitPanelsReady(p, [1, 2]);
      await drawn(p, 1);
      await drawn(p, 2);
      const menu = () => p.eval(`(() => { const m = document.querySelector('[data-testid="treemap-1-menu"]'); return m ? { heading: m.querySelector(".menu__label")?.textContent, items: [...m.querySelectorAll("a.menu__item")].map((a) => ({ text: a.textContent, href: a.getAttribute("href"), target: a.getAttribute("target"), rel: a.getAttribute("rel") })) } : null; })()`);
      // The link "Evil" has the URL of the value of the row. A token at the start of a URL is encoded, so the URL never passes the check of 9.18
      // (`javascript:alert(1)` and `/d/x` both fail), and the menu has no item for it.
      const [ax, ay] = await pointOf(p, 1, "G1/alpha");
      await clickAt(p, ax, ay);
      await p.waitSel('[data-testid="treemap-1-menu"]');
      let m = await menu();
      t.eq(m, { heading: "alpha: 40", items: [{ text: "Open", href: "https://example.org/?n=alpha", target: "_blank", rel: "noopener noreferrer" }, { text: "Relative", href: "/d/alpha", target: null, rel: null }] }, "the menu of alpha");
      await p.press("Escape");
      await p.waitGone('[data-testid="treemap-1-menu"]');
      // `beta`: the relative URL stays in the same tab.
      const [bx, by] = await pointOf(p, 1, "G1/beta");
      await clickAt(p, bx, by);
      await p.waitSel('[data-testid="treemap-1-menu"]');
      m = await menu();
      t.eq(m.items.map((i) => [i.text, i.href, i.target]), [["Open", "https://example.org/?n=beta", "_blank"], ["Relative", "/d/beta", null]], "the menu of beta");
      await p.press("Escape");
      await p.waitGone('[data-testid="treemap-1-menu"]');
      // A click on a group opens no menu.
      const [gx, gy] = await pointOf(p, 1, "G1", 0.5, 0);
      await clickAt(p, gx, gy + 10);
      await sleep(300);
      t.eq(await p.exists('[data-testid="treemap-1-menu"]'), false, "no menu for a group");
      // A tile of a panel with no link opens no menu.
      const [nx, ny] = await pointOf(p, 2, "G1/alpha");
      await clickAt(p, nx, ny);
      await sleep(300);
      t.eq(await p.exists('[data-testid="treemap-2-menu"]'), false, "no menu with no link");
      t.eq(await p.eval(`document.querySelector('[data-testid="treemap-2"] canvas').classList.contains("is-link")`), false, "the pointer is not a link pointer");
      p.allow.push(/is not permitted/);
      t.eq(p.unexpectedProblems(), [], "page problems");
    },
  },
  {
    id: "B475",
    name: "the keyboard and the screen reader: role, name, description, the keys of the cursor, the live text, the note of the rows that are not drawn, View data (9.19l, section 6)",
    async run(t) {
      const uid = "b475-tree";
      const links = [{ title: "Open", url: "/d/${__data.fields.name}", target_blank: false }];
      await create(t, doc(uid, "Treemap B475", [section(null, [treemap(1, "Tiles", KEY_SQL, g(0, 0, 24, 10), { label_field: "name", size_field: "size", color_field: "size", group_field: "grp" }, { links })])]));
      const p = await t.open(t.dash(uid), { width: 1200, height: 700 });
      await waitPanelsReady(p, [1]);
      await drawn(p, 1);
      const sel = '[data-testid="treemap-1"] canvas';
      const facts = await p.eval(`(() => { const c = document.querySelector('${sel}'); const d = document.getElementById(c.getAttribute("aria-describedby")); const ids = [...document.querySelectorAll("[id]")].map((e) => e.id); return { role: c.getAttribute("role"), tab: c.tabIndex, label: c.getAttribute("aria-label"), desc: d ? d.textContent : null, hidden: d ? d.classList.contains("visually-hidden") : null, live: document.querySelector('[data-testid="treemap-1-live"]').getAttribute("aria-live"), dup: ids.length - new Set(ids).size }; })()`);
      t.eq([facts.role, facts.tab, facts.label, facts.live, facts.dup], ["img", 0, "Tiles, treemap with 3 tiles", "polite", 0], "the name and the roles");
      t.assert(facts.desc.startsWith("3 tiles and 2 groups. alpha") === false && facts.desc.startsWith("3 tiles and 2 groups."), `the description: ${facts.desc}`);
      t.assert(facts.desc.includes("G1/alpha: 40") && facts.desc.includes("G2/gamma: 20"), `the description names the tiles: ${facts.desc}`);
      // The note of the rows that are not drawn.
      t.eq(await p.text('[data-testid="treemap-1-skip"]'), "1 row has no size and 1 row has the size 0. They are not drawn.", "the note");
      // The keys of the cursor.
      await p.focus(sel);
      const live = () => p.text('[data-testid="treemap-1-live"]');
      const step = async (key, want) => {
        await p.press(key);
        await p.waitFor(`document.querySelector('[data-testid="treemap-1-live"]').textContent === ${JSON.stringify(want)}`, { what: `${key}: ${want}`, timeout: 5000 }).catch(async () => { throw new Error(`after ${key}: ${JSON.stringify(await live())}, wanted ${JSON.stringify(want)}`); });
      };
      await step("ArrowRight", "G1");
      await step("ArrowRight", "G2");
      await step("ArrowRight", "G2");
      await step("Home", "G1");
      await step("End", "G2");
      await step("ArrowDown", "gamma. size: 20");
      await step("ArrowUp", "G2");
      await step("ArrowLeft", "G1");
      await step("ArrowDown", "alpha. size: 40");
      await step("ArrowRight", "beta. size: 30");
      await step("ArrowLeft", "alpha. size: 40");
      t.eq((await p.eval(`document.querySelector('[data-testid="treemap-1-tip"]').hidden`)), false, "the card shows for the cursor");
      // The line of the cursor has the ink of the tile: 3:1 with the fill (9.19l, section 6, rule 5).
      const C = await web("colors.js");
      const ratio = (x, y) => { const [a, b] = [C.relativeLuminance(x), C.relativeLuminance(y)]; return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05); };
      const hex = (px) => `#${px.slice(0, 3).map((v) => v.toString(16).padStart(2, "0")).join("")}`;
      await sleep(200);
      const alpha = (await hookOf(p, 1)).nodes.find((n) => n[0] === "G1/alpha");
      const line = await pixelAt(p, 1, alpha[1] + 1, alpha[2] + alpha[4] / 2);
      t.assert(ratio(hex(line), alpha[6]) >= 3, `the line of the cursor ${hex(line)} on the tile ${alpha[6]} has less than 3:1`);
      // Enter opens the menu of the tile of the cursor. Escape closes it and gives the focus back to the canvas (9.26).
      await p.press("Enter");
      await p.waitSel('[data-testid="treemap-1-menu"]');
      t.eq(await p.eval(`[...document.querySelectorAll('[data-testid="treemap-1-menu"] a')].map((a) => a.getAttribute("href"))`), ["/d/alpha"], "the item of the menu");
      await p.press("Escape");
      await p.waitGone('[data-testid="treemap-1-menu"]');
      t.eq(await p.eval(`document.activeElement === document.querySelector('${sel}')`), true, "Escape in the menu puts the focus back on the canvas");
      // A second Escape on the canvas hides the card.
      await p.press("Escape");
      await p.waitFor(`document.querySelector('[data-testid="treemap-1-tip"]').hidden`, { what: "the card hidden by Escape" });
      // The card goes when the canvas loses the focus (9.19l, section 5, rule 7).
      await p.press("ArrowRight");
      await p.waitFor(`!document.querySelector('[data-testid="treemap-1-tip"]').hidden`, { what: "the card shows again" });
      await p.press("Tab");
      await p.waitFor(`document.querySelector('[data-testid="treemap-1-tip"]').hidden`, { what: "the card hidden after the focus left" });
      await p.focus(sel);
      // "View data": the frame and the note of the rows that are not drawn.
      await p.click(p.tid("panel-1-menu"));
      await p.click(p.tid("panel-1-view-data"));
      await p.waitSel(p.tid("view-data-1"));
      t.eq(await p.text(p.tid("view-data-1-skip")), "1 row has no size and 1 row has the size 0. They are not drawn.", "the note in View data");
      t.eq(await p.count(`${p.tid("view-data-1")} tbody tr`), 5, "the five rows of the frame");
      t.eq(p.unexpectedProblems(), [], "page problems");
    },
  },
  {
    id: "B476",
    name: "the errors: each message of 9.19l, section 1, the note of the rows that are not drawn, and No data when no row is a tile",
    async run(t) {
      const uid = "b476-tree";
      const panels = ERRORS.map(([, sql, options], i) => treemap(i + 1, `error ${i + 1}`, sql, g((i % 3) * 8, Math.floor(i / 3) * 5, 8, 5), options));
      const n = panels.length;
      panels.push(treemap(n + 1, "skipped", "SELECT * FROM (SELECT 'a' AS name, toFloat64(3) AS size UNION ALL SELECT 'b', CAST(NULL, 'Nullable(Float64)') UNION ALL SELECT 'c', 0 UNION ALL SELECT 'd', 0)", g(0, 30, 12, 6)));
      panels.push(treemap(n + 2, "no tile", "SELECT * FROM (SELECT 'a' AS name, toFloat64(0) AS size UNION ALL SELECT 'b', 0)", g(12, 30, 12, 6)));
      await create(t, doc(uid, "Treemap B476", [section(null, panels)]));
      const p = await t.open(t.dash(uid), { width: 1300, height: 1800 });
      const ids = ERRORS.map((_, i) => i + 1);
      await waitPanelsReady(p, ids, "error");
      for (const [i, [name, , , message]] of ERRORS.entries()) {
        t.eq(await p.text(`[data-testid="panel-${i + 1}-error"] .panel__error-text`), message, `error ${name}`);
      }
      await waitPanelsReady(p, [n + 1]);
      await waitPanelsReady(p, [n + 2], "empty");
      t.eq(await p.text(`[data-testid="treemap-${n + 1}-skip"]`), "1 row has no size and 2 rows have the size 0. They are not drawn.", "the note");
      t.eq((await hookOf(p, n + 1)).tiles, 1, "one tile");
      t.eq(await p.text(`[data-testid="panel-${n + 2}"] .empty`), "No data", "no tile: No data");
      p.allow.push(/./);
    },
  },
  {
    id: "B477",
    name: "the caps: 5,001 rows, a path of 9 levels and a tree of 10,001 nodes give their message in the state data-limit; 5,000 rows draw all the tiles (9.19l, section 4)",
    timeout: 180000,
    async run(t) {
      const uid = "b477-tree";
      const panels = [
        treemap(1, "rows", ROWS_SQL, g(0, 0, 12, 8)),
        treemap(2, "depth", DEPTH_SQL, g(12, 0, 12, 8), { path_separator: "/" }),
        treemap(3, "nodes", NODES_SQL, g(0, 8, 12, 8), { path_separator: "/" }),
        treemap(4, "five thousand", FIVE_SQL, g(12, 8, 12, 8)),
        treemap(5, "other", FLAT_SQL, g(0, 16, 12, 8)),
      ];
      await create(t, doc(uid, "Treemap B477", [section(null, panels)]));
      const p = await t.page({ width: 1300, height: 1000 });
      await p.send("Page.addScriptToEvaluateOnNewDocument", { source: `window.__long = []; new PerformanceObserver((l) => { for (const e of l.getEntries()) window.__long.push(e.duration); }).observe({ type: "longtask", buffered: true });` });
      await p.goto(t.dash(uid));
      await p.idle();
      await waitPanelsReady(p, [1, 2, 3], "data-limit");
      await waitPanelsReady(p, [4, 5]);
      await drawn(p, 4);
      const want = { 1: "Too many rows: 5,001. The limit is 5,000. Group the rows in the SQL.", 2: "Row 1 has 9 levels. The limit is 8.", 3: "The tree has more than 10,000 tiles and groups. The limit is 10,000." };
      for (const id of [1, 2, 3]) {
        t.eq(await p.text(`[data-testid="treemap-${id}-note"]`), want[id], `the message of panel ${id}`);
        t.eq(await p.attr(`[data-testid="treemap-${id}-note"]`, "role"), "note", `role of the note ${id}`);
        t.eq(await p.exists(`[data-testid="panel-${id}-retry"]`), false, `no Retry for panel ${id}`);
        t.eq(await p.exists(`[data-testid="treemap-${id}"] canvas`), false, `no picture for panel ${id}`);
      }
      const h = await hookOf(p, 4);
      t.eq([h.rows, h.tiles, h.groups], [5000, 5000, 0], "5,000 rows draw 5,000 tiles");
      t.eq(h.nodes.length, 2000, "the record lists 2,000 nodes");
      t.eq(h.cut, true, "the record says that it cut the list");
      t.eq((await hookOf(p, 5)).tiles, 6, "the other panel draws as before");
      const long = await p.eval("window.__long");
      t.note(`longest tasks of the page: ${long.sort((a, b) => b - a).slice(0, 3).map((x) => Math.round(x)).join(", ")} ms`);
      t.assert(long.every((x) => x <= 200), `a task above 200 ms (9.30): ${long}`);
      t.eq(p.unexpectedProblems(), [], "page problems");
    },
  },
  {
    id: "B478",
    name: "the loading preview has the exact plot box of the loaded panel, and a style sheet that does not load gives the state error with Retry (9.11)",
    async run(t) {
      const uid = "b478-tree";
      await create(t, doc(uid, "Treemap B478", [section(null, [treemap(1, "Tiles", FLAT_SQL, g(0, 0, 24, 10))])]));
      // 1. The preview while the query is held.
      const p = await t.page({ width: 1200, height: 700 });
      const hold = p.holdWhen((req) => /\/panels\/[^/]+\/query/.test(req.url));
      await p.goto(t.dash(uid));
      await p.waitFor(`(() => { const b = document.querySelector('[data-testid="panel-1"] .skel__box'); const r = b && b.getBoundingClientRect(); return !!r && r.width > 0 && document.querySelector('[data-testid="panel-1"]').dataset.wait === "first"; })()`, { what: "the preview", timeout: 15000 });
      const preview = await p.eval(`(() => { const b = document.querySelector('[data-testid="panel-1"] .skel__box').getBoundingClientRect(); const s = document.querySelector('[data-testid="panel-1"] .panel__skeleton'); return { box: [b.left, b.top, b.width, b.height].map((x) => Math.round(x * 100) / 100), family: s.dataset.kind, hidden: s.getAttribute("aria-hidden"), shapes: document.querySelectorAll('[data-testid="panel-1"] .skel__box > *').length }; })()`);
      t.eq([preview.family, preview.hidden, preview.shapes], ["box", "true", 0], "the family box, hidden from assistive technology, with no shape");
      hold.release();
      await waitPanelsReady(p, [1]);
      await drawn(p, 1);
      const loaded = await p.eval(`(() => { const b = document.querySelector('[data-testid="treemap-1"] canvas').getBoundingClientRect(); return [b.left, b.top, b.width, b.height].map((x) => Math.round(x * 100) / 100); })()`);
      t.eq(preview.box, loaded, "the box of the preview is the box of the loaded canvas");
      // 2. A style sheet that does not load: the state error with Retry. Retry loads it again and the panel draws.
      const p2 = await t.page({ width: 1200, height: 700 });
      p2.allow.push(/panel-treemap\.css|Failed to load resource|did not load|ERR_FAILED/);
      let blocked = true;
      const off = p2.failWhen((req) => blocked && /panel-treemap\.css/.test(req.url));
      await p2.goto(t.dash(uid));
      await p2.idle();
      await waitPanelsReady(p2, [1], "error");
      t.assert((await p2.text('[data-testid="panel-1-error"] .panel__error-text')).includes("did not load"), "the message names the sheet");
      t.eq(await p2.exists('[data-testid="treemap-1"]'), false, "no picture without the sheet");
      blocked = false;
      off();
      await p2.click('[data-testid="panel-1-retry"]');
      await waitPanelsReady(p2, [1]);
      await drawn(p2, 1);
      t.eq((await hookOf(p2, 1)).tiles, 6, "Retry draws the panel");
    },
  },
  {
    id: "B479",
    name: "the leak case: after a change of dashboard the panel leaves no listener, no frame callback, no interval and no observer; a new size, theme and pixel ratio keep one of each (9.19l, section 9)",
    async run(t) {
      const a = "b479-tree";
      const b = "b479-plain";
      await create(t, doc(a, "Treemap B479", [section(null, [treemap(1, "Tiles", GROUPED_SQL, g(0, 0, 24, 10), { label_field: "name", size_field: "size", color_field: "size", group_field: "grp" })])]));
      await create(t, doc(b, "Plain B479", [section(null, [{ id: 1, type: "text", title: "Text", description: "", transparent: false, grid: g(0, 0, 12, 4), options: { mode: "markdown", content: ["Plain"] }, links: [] }])]));
      const p = await t.page({ width: 1200, height: 800 });
      await record(p);
      await p.goto(t.dash(b));
      await p.idle();
      await waitPanelsReady(p, [1]);
      await sleep(700);
      const base = await p.eval("window.__leaks()");
      // The page changes the dashboard with the click on a link: the same document stays, so the counts are comparable.
      const go = (uid) => p.eval(`(() => { const a = document.createElement("a"); a.href = ${JSON.stringify(t.dash(uid))}; document.body.append(a); a.click(); a.remove(); })()`);
      await go(a);
      await waitPanelsReady(p, [1]);
      await drawn(p, 1);
      await sleep(300);
      const open = await p.eval("window.__leaks()");
      t.eq(open.observed, 1, "one observed box of the treemap");
      t.eq(open.document.filter((x) => x === "hune-theme").length - base.document.filter((x) => x === "hune-theme").length, 1, "one listener of hune-theme");
      t.eq(open.document.filter((x) => x === "hune-shown").length - base.document.filter((x) => x === "hune-shown").length, 1, "one listener of hune-shown");
      // A new size, theme and pixel ratio draw again and keep one of each.
      const w0 = (await hookOf(p, 1)).w;
      await p.send("Emulation.setDeviceMetricsOverride", { width: 900, height: 800, deviceScaleFactor: 2, mobile: false });
      await p.waitFor(`JSON.parse(document.querySelector('${q(1)}').dataset.treemap).w !== ${w0}`, { what: "the new box" });
      await p.waitFor(`(() => { const c = document.querySelector('[data-testid="treemap-1"] canvas'); return c.width === Math.round(c.getBoundingClientRect().width * 2); })()`, { what: "the canvas at the ratio 2" });
      await p.emulateColorScheme("light");
      await p.waitFor(`JSON.parse(document.querySelector('${q(1)}').dataset.treemap).nodes.some((n) => n[5] === "tile" && n[6].toUpperCase() === "#56A64B")`, { what: "the light colours" });
      await sleep(400);
      const again = await p.eval("window.__leaks()");
      const count = (o, type) => o.document.filter((x) => x === type).length;
      t.eq([again.observed, count(again, "hune-theme"), count(again, "hune-shown"), again.media, again.intervals], [1, count(open, "hune-theme"), count(open, "hune-shown"), open.media, open.intervals], `one of each after a new size, theme and ratio: ${JSON.stringify(again)}`);
      t.eq(again.frames, 0, "no frame callback waits");
      // The change of dashboard: the treemap is destroyed.
      await go(b);
      await p.waitFor(`!document.querySelector('[data-testid="treemap-1"]')`, { what: "the treemap left", timeout: 15000 });
      await sleep(700);
      const after = await p.eval("window.__leaks()");
      t.eq(after.observed, 0, "no observed box of a treemap");
      t.eq(after.detached, 0, "each observer of a treemap was disconnected");
      t.eq([after.document.filter((x) => x === "hune-theme").length, after.document.filter((x) => x === "hune-shown").length], [base.document.filter((x) => x === "hune-theme").length, base.document.filter((x) => x === "hune-shown").length], "no listener of the panel is left on the document");
      t.eq(after.media <= base.media, true, "no media query listener is left");
      t.eq(after.intervals, base.intervals, "no interval");
      t.eq(after.frames, base.frames, "no frame callback waits");
      t.eq(p.unexpectedProblems(), [], "page problems");
    },
  },
];
