// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases B450 to B459 (4.33h, 9.19j): the status panel. One card for all the items: the fill is the colour of the worst item, the count line and the
// lines, the rank with `worse_when`, the option `show`, several queries, the errors, the cap, the keyboard, the editor form, the leak, the preview
// and a style sheet that fails to load. All the data is synthetic (literal SELECTs).
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { doc, section } from "../lib/docs.mjs";
import { ROOT } from "../lib/env.mjs";
import { draftOf, enterEdit, openPanelEditor } from "../lib/ed.mjs";
import { sleep, viewData, waitPanelsReady } from "../lib/h.mjs";

const HOSTILE = "<img src=x onerror=window.__alerted=1>";
const REDUCE = { calc: "last_not_null", fields: null, values: false };
const g = (x, y, w, h) => ({ x, y, w, h });
const STEPS3 = { mode: "absolute", steps: [{ value: null, color: "green" }, { value: 50, color: "orange" }, { value: 90, color: "red" }] };

/** A status panel with one query (and the extra queries `extra`). `o` sets `options`, `defaults` and `overrides`. */
function status(id, title, sql, grid, o = {}) {
  const query = { source: "prod", format: "table", sql: Array.isArray(sql) ? sql : [sql], min_interval: null, max_data_points: null };
  const data = { query, ...(o.extra ? { extra_queries: o.extra } : {}) };
  return {
    id, type: "status", title, description: "", transparent: false, grid,
    data: o.reuse ? { reuse: o.reuse } : data, transforms: [],
    fields: { defaults: o.defaults || {}, overrides: o.overrides || [] },
    options: { reduce: { ...REDUCE, ...(o.reduce || {}) }, show: o.show || "problems" }, links: [],
  };
}
const ensure = async (t, d) => {
  if ((await t.api.dashboard(d.uid)).status === 200) return;
  const r = await t.api.create("transit", d);
  t.assert(r.status === 201, `create ${d.uid}: ${r.status} ${r.text.slice(0, 400)}`);
};
const hex = (h) => `rgb(${[1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16)).join(", ")})`;
const lum = (rgb) => {
  const [r, gg, b] = rgb.match(/\d+/g).map((v) => {
    const s = Number(v) / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * gg + 0.0722 * b;
};
const contrast = (a, b) => {
  const [x, y] = [lum(a), lum(b)];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
};

/** The facts of the card of panel `id`, or null. */
const facts = (p, id) => p.eval(`(() => {
  const root = document.querySelector('[data-testid="status-${id}"]');
  if (!root) return null;
  const css = (e) => (e ? getComputedStyle(e) : null);
  const body = root.querySelector(".status__body");
  const count = root.querySelector(".status__count");
  const item = root.querySelector(".status__item");
  const rest = root.querySelector('[data-testid="status-${id}-rest"]');
  const r = root.getBoundingClientRect();
  return {
    bg: css(root).backgroundColor, ink: css(root).color, count: count.textContent,
    lines: [...root.querySelectorAll(".status__item")].map((e) => e.textContent),
    titles: [...root.querySelectorAll(".status__item")].map((e) => e.getAttribute("title")),
    pad: css(body).paddingTop, countFont: [css(count).fontSize, css(count).fontWeight, css(count).lineHeight],
    lineFont: item ? [css(item).fontSize, css(item).fontWeight, css(item).lineHeight] : null,
    scroll: [root.scrollHeight, root.clientHeight], box: [r.width, r.height],
    role: root.getAttribute("role"), label: root.getAttribute("aria-label"), live: root.getAttribute("aria-live"), tabindex: root.getAttribute("tabindex"),
    status: JSON.parse(root.dataset.status), imgs: root.querySelectorAll("img").length,
    lists: [...root.querySelectorAll("ul")].map((u) => [u.getAttribute("aria-label"), u.querySelectorAll("li").length]),
    restBorder: rest ? css(rest).borderTopWidth : null,
    text: getComputedStyle(document.body).color,
  };
})()`);
const stateOf = (p, id) => p.eval(`document.querySelector('[data-testid="panel-${id}"]').dataset.state`);

// ---------------------------------------------------------------- B450

const CARD_UID = "b450-status-card";
const CARD_DOC = doc(CARD_UID, "Status card B450", [
  section(null, [
    status(1, "calm", "SELECT 10 AS a, 20 AS b", g(0, 0, 8, 8)),
    status(2, "one bad", "SELECT 10 AS a, 95 AS b, 5 AS c", g(8, 0, 8, 8)),
    status(3, "two bad", "SELECT 60 AS a, 95 AS b, 20 AS c", g(16, 0, 8, 8), { defaults: { thresholds: STEPS3 } }),
    status(4, "mapping", "SELECT 95 AS a, 5 AS b", g(0, 8, 8, 8), { defaults: { mappings: [{ kind: "value", value: "95", text: null, color: "blue" }] } }),
    status(5, "fixed", "SELECT 95 AS a", g(8, 8, 8, 8), { defaults: { color: { mode: "fixed", fixed: "purple" } } }),
    status(6, "transparent", "SELECT 95 AS a", g(16, 8, 8, 8), { defaults: { color: { mode: "fixed", fixed: "transparent" } } }),
    status(7, "small", "SELECT 95 AS a", g(0, 16, 8, 2)),
    status(8, "hostile", `SELECT 95 AS \`${HOSTILE}\``, g(8, 16, 16, 8)),
  ]),
]);

async function cardChecks(t, scheme) {
  const C = await import(pathToFileURL(join(ROOT, "web/js/colors.js")).href);
  const dark = scheme === "dark";
  const fill = (token) => hex(C.resolveFill(token, dark));
  const p = await t.page({ width: 1400, height: 1200 });
  await p.emulateColorScheme(scheme);
  await p.goto(t.dash(CARD_UID));
  await p.idle();
  await waitPanelsReady(p, [1, 2, 3, 4, 5, 6, 7, 8]);
  await p.eval(`window.__alerted = undefined; document.fonts.ready.then(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))))`);
  const f = {};
  for (let id = 1; id <= 8; id++) f[id] = await facts(p, id);
  // The fill is the colour of the worst item, and the ink has 4.5:1 with it (black or white by the luminance).
  const want = { 1: fill("green"), 2: fill("red"), 3: fill("red"), 4: fill("blue"), 5: fill("purple"), 7: fill("red"), 8: fill("red") };
  for (const [id, bg] of Object.entries(want)) {
    t.eq(f[id].bg, bg, `${scheme} panel ${id}: the fill`);
    t.assert(contrast(f[id].bg, f[id].ink) >= 4.5, `${scheme} panel ${id}: the ink ${f[id].ink} on ${f[id].bg} has ${contrast(f[id].bg, f[id].ink)}:1`);
    t.assert(f[id].ink === "rgb(0, 0, 0)" || f[id].ink === "rgb(255, 255, 255)", `${scheme} panel ${id}: black or white ink: ${f[id].ink}`);
  }
  t.eq(f[6].bg, "rgba(0, 0, 0, 0)", `${scheme}: the colour transparent gives no fill`);
  t.eq(f[6].ink, f[6].text, `${scheme}: the ink of a card with no fill is the text colour of the theme`);
  // The count line and the lines, in the order of the rank.
  t.eq(f[1].count, "0 of 2 items in trouble", "calm count");
  t.eq(f[1].lines, [], "calm lines");
  t.eq([f[2].count, f[2].lines], ["1 of 3 items in trouble", ["b - 95"]], "one bad");
  t.eq([f[3].count, f[3].lines], ["2 of 3 items in trouble", ["b - 95", "a - 60"]], "two bad: the worst first");
  t.eq([f[4].count, f[4].lines], ["1 of 2 items in trouble", ["a - 95"]], "the mapping changes the colour, not the rank");
  t.eq(f[3].status.lines.map((l) => l[2]), [2, 1], "the ranks of the lines");
  // The sizes.
  t.eq(f[2].countFont, ["14px", "500", "20px"], "the count line");
  t.eq(f[2].lineFont, ["14px", "400", "20px"], "a line");
  t.eq([f[2].pad, f[7].pad], ["12px", "8px"], "the padding of a card, and of a card in a box of 100 px or less");
  t.eq(f[2].titles, ["b - 95"], "the title of a line holds its text");
  // The hostile name stays text.
  t.eq(f[8].lines, [`${HOSTILE} - 95`], "the hostile name is a text");
  t.eq([f[8].imgs, f[8].label], [0, "hostile, status card"], "no element from the name");
  t.eq(await p.eval("window.__alerted"), undefined, "no script ran");
  t.eq([f[2].role, f[2].label, f[2].live], ["region", "one bad, status card", "off"], "role, name and live");
  // No scroll bar for a size error, at three widths.
  for (const width of [1400, 900, 390]) {
    const q = await t.page({ width, height: 1400 });
    await q.emulateColorScheme(scheme);
    await q.goto(t.dash(CARD_UID));
    await q.idle();
    await waitPanelsReady(q, [1, 2, 3, 4, 5, 6, 7, 8]);
    for (const id of [1, 2, 3, 4, 5, 6, 8]) {
      const s = (await facts(q, id)).scroll;
      t.assert(s[0] <= s[1] + 1, `${scheme} ${width} px panel ${id}: the card scrolls (${s})`);
    }
  }
}

// ---------------------------------------------------------------- B451

const RANK_UID = "b451-status-rank";
const LOW3 = { thresholds: { mode: "absolute", steps: [{ value: null, color: "red" }, { value: 10, color: "orange" }, { value: 20, color: "green" }] }, worse_when: "low" };
const RANK_DOC = doc(RANK_UID, "Status rank B451", [
  section(null, [
    status(1, "two queries", "SELECT 50 AS cpu, 5 AS mem", g(0, 0, 12, 8), {
      extra: [{ ref: "B", source: "prod", format: "table", sql: ["SELECT 4 AS free, 25 AS spare"] }],
      overrides: [{ match: { by: "query", value: "B" }, set: LOW3 }],
    }),
    status(2, "no number", "SELECT CAST(NULL AS Nullable(Float64)) AS gone, nan AS n, 5 AS ok", g(12, 0, 12, 8), { defaults: { no_value: "n/a" } }),
    status(3, "empty", "SELECT 1 AS v WHERE 0", g(0, 8, 8, 6)),
    status(4, "one step", "SELECT 5 AS a, CAST(NULL AS Nullable(Float64)) AS b", g(8, 8, 8, 8), { defaults: { thresholds: { mode: "absolute", steps: [{ value: null, color: "green" }] } } }),
    status(5, "mapped", "SELECT 5 AS a", g(16, 8, 8, 8), { defaults: { mappings: [{ kind: "value", value: "5", text: "FIVE", color: "red" }] } }),
  ]),
]);

async function rankChecks(t) {
  const p = await t.open(t.dash(RANK_UID), { width: 1400, height: 1200 });
  await waitPanelsReady(p, [1, 2, 4, 5]);
  await waitPanelsReady(p, [3], "empty");
  const a = await facts(p, 1);
  t.eq(a.count, "1 of 4 items in trouble", "two queries: the count");
  t.eq(a.status.lines, [["B free", "4", 2]], "worse_when low: the rank is n - 1 - i");
  t.eq(a.status.worst, "B free", "the worst item");
  const b = await facts(p, 2);
  t.eq(b.count, "2 of 3 items in trouble", "null and NaN are in trouble");
  t.eq(b.lines, ["gone - n/a", "n - n/a"], "an item with no number shows no_value, in the order of the fields");
  t.eq(await p.eval(`document.querySelector('[data-testid="panel-3"]').dataset.state`), "empty", "zero rows give the state empty");
  t.assert(!(await p.exists('[data-testid="status-3"]')), "no card for a panel with no row");
  const c = await facts(p, 4);
  t.eq([c.count, c.lines], ["1 of 2 items in trouble", ["b - No data"]], "one step: an item with no number is in trouble");
  const d = await facts(p, 5);
  t.eq([d.count, d.status.lines[0] ?? null], ["0 of 1 items in trouble", null], "a mapping with a colour does not change the rank");
  t.assert(d.bg !== "rgba(0, 0, 0, 0)", "the mapping colour is the fill");
}

// ---------------------------------------------------------------- B452

const SHOW_UID = "b452-status-show";
const SHOW_DOC = doc(SHOW_UID, "Status show B452", [
  section(null, [
    status(1, "all", "SELECT 10 AS a, 95 AS b, 20 AS c", g(0, 0, 12, 8), { show: "all" }),
    status(2, "problems", "SELECT 10 AS a, 95 AS b, 20 AS c", g(12, 0, 12, 8)),
    status(3, "hidden query", "SELECT 10 AS a", g(0, 8, 12, 8), {
      show: "all", extra: [{ ref: "B", source: "prod", format: "table", sql: ["SELECT 99 AS z"], hide: true }, { ref: "C", source: "prod", format: "table", sql: ["SELECT 98 AS y"] }],
    }),
    status(4, "reuse", "SELECT 1", g(12, 8, 12, 8), { show: "all", reuse: { panel: 1, with_transforms: false } }),
  ]),
]);

async function showChecks(t) {
  const p = await t.open(t.dash(SHOW_UID), { width: 1400, height: 1200 });
  await waitPanelsReady(p, [1, 2, 3, 4]);
  const a = await facts(p, 1);
  t.eq(a.lists, [["In trouble", 1], ["Not in trouble", 2]], "show all: two lists with their labels");
  t.eq(a.lines, ["b - 95", "a - 10", "c - 20"], "show all: the items in trouble first");
  t.eq(a.restBorder, "1px", "a rule of 1 px between the two lists");
  const b = await facts(p, 2);
  t.eq([b.lists, b.lines], [[["In trouble", 1]], ["b - 95"]], "show problems: one list");
  const c = await facts(p, 3);
  t.eq(c.status.items, 2, "a hidden query gives no item");
  t.eq(c.lines, ["C y - 98", "A a - 10"], "two visible queries give the ref prefix, and the lines in order");
  const d = await facts(p, 4);
  t.eq([d.lines, d.count], [a.lines, a.count], "a reuse panel draws the card of its source");
}

// ---------------------------------------------------------------- B453

const ERR_UID = "b453-status-errors";
const ERR_DOC = doc(ERR_UID, "Status errors B453", [
  section(null, [
    status(1, "text field", "SELECT 'x' AS host, 5 AS v", g(0, 0, 12, 6), { reduce: { fields: "/./" } }),
    status(2, "no number", "SELECT 'x' AS host", g(12, 0, 12, 6)),
  ]),
]);

async function errorChecks(t) {
  const p = await t.page({ width: 1400, height: 900 });
  t.allow(p, /.*/);
  await p.goto(t.dash(ERR_UID));
  await p.idle();
  await waitPanelsReady(p, [1, 2], "error");
  t.assert((await p.text('[data-testid="panel-1-error"]')).includes("The field host is not a number field."), `text field: ${await p.text('[data-testid="panel-1-error"]')}`);
  t.assert((await p.text('[data-testid="panel-2-error"]')).includes("The data has no number field."), "no number field");
  // The checks of the format: the server refuses the document with the pointer and the code of 4.33h.
  const refuse = async (uid, mutate, pointer, code) => {
    const d = JSON.parse(JSON.stringify(doc(uid, "Refused", [section(null, [status(1, "s", "SELECT 1 AS v", g(0, 0, 8, 6))])])));
    mutate(d.sections[0].panels[0]);
    const r = await t.api.create("transit", d);
    t.assert(r.status === 422, `${uid}: ${r.status} ${r.text.slice(0, 200)}`);
    t.assert(r.text.includes(pointer) && r.text.includes(code), `${uid}: ${pointer} ${code} in ${r.text.slice(0, 400)}`);
  };
  await refuse("b453-values", (x) => { x.options.reduce.values = true; }, "/sections/0/panels/0/options/reduce/values", "not_permitted");
  await refuse("b453-missing", (x) => { delete x.options.show; }, "/sections/0/panels/0/options", "missing_member");
  await refuse("b453-stat", (x) => { x.type = "stat"; x.options = { reduce: REDUCE, color_mode: "value", graph_mode: "area", text_mode: "auto", orientation: "auto" }; x.fields.defaults = { worse_when: "low" }; }, "/sections/0/panels/0/fields/defaults/worse_when", "not_permitted");
}

// ---------------------------------------------------------------- B454

const many = (n) => `SELECT ${Array.from({ length: n }, (_, i) => `${i % 100} AS f${i}`).join(", ")}`;
const CAP_UID = "b454-status-cap";
const CAP_DOC = doc(CAP_UID, "Status cap B454", [
  section(null, [status(1, "200", many(200), g(0, 0, 12, 8)), status(2, "201", many(201), g(12, 0, 12, 8))]),
]);

async function capChecks(t) {
  const p = await t.open(t.dash(CAP_UID), { width: 1400, height: 1000 });
  await waitPanelsReady(p, [1]);
  await waitPanelsReady(p, [2], "data-limit");
  t.eq((await facts(p, 1)).status.items, 200, "200 items draw the card");
  t.eq(await p.text('[data-testid="status-2-note"]'), "Too many items: 201. The limit is 200.", "the message of the cap");
  t.eq(await p.attr('[data-testid="status-2-note"]', "role"), "note", "role note");
  t.assert(!(await p.exists('[data-testid="status-2"]')), "no card above the cap");
  t.assert(!(await p.exists('[data-testid="panel-2"] .panel__error button')), "no Retry");
}

// ---------------------------------------------------------------- B455

const KEY_UID = "b455-status-keys";
const KEY_DOC = doc(KEY_UID, "Status keys B455", [
  section(null, [
    status(1, "fits", "SELECT 10 AS a, 95 AS b", g(0, 0, 12, 8)),
    status(2, "scrolls", many(60).replace(/\d+ AS/g, "95 AS"), g(12, 0, 12, 4)),
  ]),
]);

async function keyChecks(t) {
  const p = await t.open(t.dash(KEY_UID), { width: 1400, height: 1000 });
  await waitPanelsReady(p, [1, 2]);
  const a = await facts(p, 1);
  const b = await facts(p, 2);
  t.eq([a.role, a.label, a.tabindex, a.status.tabstop], ["region", "fits, status card", null, false], "a card that fits has no tab stop");
  t.eq([b.tabindex, b.status.tabstop], ["0", true], "a card that scrolls has a tab stop");
  await p.focus('[data-testid="status-2"]');
  await p.press("ArrowDown");
  await sleep(100);
  t.assert((await p.eval(`document.querySelector('[data-testid="status-2"]').scrollTop`)) > 0, "the arrow key scrolls the card");
  t.assert((await p.eval(`document.activeElement === document.querySelector('[data-testid="status-2"]')`)), "the card has the focus");
  t.assert(Number.parseFloat(await p.eval(`getComputedStyle(document.querySelector('[data-testid="status-2"]')).outlineWidth`)) >= 3, "the focus ring is 3 px or more");
  // The ring has the ink of the fill: 3:1 or more with the fill of a card in trouble (red from the default steps), in both themes.
  for (const scheme of ["dark", "light"]) {
    await p.emulateColorScheme(scheme);
    await p.goto(t.dash(KEY_UID));
    await waitPanelsReady(p, [1, 2]);
    await p.focus('[data-testid="status-2"]');
    await p.press("ArrowDown");
    await sleep(100);
    const ring = await p.eval(`(() => { const e = document.querySelector('[data-testid="status-2"]'); const c = getComputedStyle(e); return { ring: c.outlineColor, fill: c.backgroundColor, ink: c.color }; })()`);
    t.assert(contrast(ring.ring, ring.fill) >= 3, `${scheme}: the ring ${ring.ring} on the fill ${ring.fill} has ${contrast(ring.ring, ring.fill)}:1`);
    t.eq(ring.ring, ring.ink, `${scheme}: the ring has the ink of the fill`);
  }
  // "View data" has the frame of the panel.
  const vd = await viewData(p, 1);
  t.eq(vd.headers, ["a", "b"], "View data: the fields");
  // Forced colours: no fill, a border of 2 px.
  await p.send("Emulation.setEmulatedMedia", { features: [{ name: "forced-colors", value: "active" }] });
  await sleep(200);
  t.eq(await p.eval(`getComputedStyle(document.querySelector('[data-testid="status-1"]')).borderTopWidth`), "2px", "forced colours: a border of 2 px");
  await p.send("Emulation.setEmulatedMedia", { features: [{ name: "forced-colors", value: "none" }] });
}

// ---------------------------------------------------------------- B456

const FORM_UID = "b456-status-form";
const FORM_DOC = doc(FORM_UID, "Status form B456", [section(null, [status(1, "Cluster", "SELECT 10 AS a, 95 AS b", g(0, 0, 24, 8))])]);
const OPT = (id) => `[data-testid="opt-${id}"]`;
const TOP = ".peditor__top";
const SAVED = FORM_DOC.sections[0].panels[0];
const panelExpr = `(() => { try { const r = JSON.parse(localStorage.getItem("hune.draft.v1.${FORM_UID}")); if (r) { for (const s of r.document.sections) for (const x of s.panels) if (x.id === 1) return x; } } catch (e) {} return ${JSON.stringify(SAVED)}; })()`;
const waitPanel = (p, pred, what) => p.waitFor(`(${pred.toString()})(${panelExpr})`, { what });
const waitView = (p, expr, what) => p.waitFor(`(() => { try { return !!(${expr}); } catch (e) { return false; } })()`, { what, timeout: 8000 });
const previewLines = (p) => p.eval(`[...document.querySelectorAll('${TOP} .status__item')].map((e) => e.textContent)`);

async function formChecks(t) {
  const p = await t.page({ width: 1500, height: 1000 });
  await p.goto(t.dash(FORM_UID, "edit=1&editPanel=1"));
  await p.waitSel(p.tid("panel-editor"), { timeout: 20000 });
  await waitView(p, `document.querySelector('${TOP} .status')`, "the card of the preview");
  for (const id of ["reduce-calc", "reduce-fields", "status-show", "worse-when", "display-name"]) t.assert(await p.exists(OPT(id)), `the row ${id}`);
  for (const id of ["reduce-values", "percent-change", "color-mode-x"]) t.assert(!(await p.exists(OPT(id))), `no row ${id}`);
  const groups = await p.eval(`[...document.querySelectorAll("[data-group]")].map((e) => e.dataset.group)`);
  for (const g of ["value", "status", "thresholds", "standard"]) t.assert(groups.includes(g), `the group ${g}: ${groups}`);
  t.eq(await previewLines(p), ["b - 95"], "the preview of a new panel");
  // The choice Show: `all` draws the second list. The member is always written.
  await p.clickText(`${OPT("status-show")} .seg__item`, "All items");
  await waitPanel(p, (x) => x.options.show === "all", "show all");
  await waitView(p, `document.querySelector('${TOP} [data-testid="status-1-rest"]')`, "the second list");
  await p.clickText(`${OPT("status-show")} .seg__item`, "Problems only");
  await waitPanel(p, (x) => x.options.show === "problems", "show problems");
  // The group "Thresholds" is closed at the first draw.
  await p.eval(`(() => { const h = document.querySelector('[data-group="thresholds"]'); if (h.getAttribute("aria-expanded") !== "true") h.click(); })()`);
  // Worse when: `low` is written, and the ranks flip. `high` is the absent value, so it removes the member.
  await p.clickText(`${OPT("worse-when")} .seg__item`, "Low values");
  await waitPanel(p, (x) => x.fields.defaults.worse_when === "low", "worse_when low");
  await waitView(p, `[...document.querySelectorAll('${TOP} .status__item')].map((e) => e.textContent).join() === "a - 10"`, "the lines flip");
  await p.clickText(`${OPT("worse-when")} .seg__item`, "High values");
  await waitPanel(p, (x) => !("worse_when" in x.fields.defaults), "high removes worse_when");
  await waitView(p, `[...document.querySelectorAll('${TOP} .status__item')].map((e) => e.textContent).join() === "b - 95"`, "the lines come back");
  // Fields: a pattern keeps one item.
  await p.eval(`(() => { const r = document.querySelector('${OPT("reduce-fields")}'); const e = r.matches("input") ? r : r.querySelector("input"); e.setAttribute("data-b456-field", "1"); })()`);
  await p.fill("[data-b456-field]", "/^a$/");
  await sleep(450);
  await waitView(p, `document.querySelector('${TOP} [data-testid="status-1-count"]').textContent === "0 of 1 items in trouble"`, "one item");
  t.eq(Object.keys((await p.eval(panelExpr)).options), ["reduce", "show"], "the order of the members");
}

// ---------------------------------------------------------------- B457

const LEAK_A = doc("b457-status-leak-a", "Status leak A B457", [section(null, [status(1, "one", "SELECT 95 AS a", g(0, 0, 12, 6)), status(2, "two", "SELECT 10 AS a, 95 AS b", g(12, 0, 12, 6))])]);
const LEAK_B = doc("b457-status-leak-b", "Status leak B B457", [section(null, [{ ...status(1, "stat", "SELECT 7 AS v", g(0, 0, 12, 6)), type: "stat", options: { reduce: REDUCE, color_mode: "value", graph_mode: "none", text_mode: "auto", orientation: "auto" } }])]);
const LEAK_SCRIPT = `(() => {
  const L = (window.__leak = { timers: 0, observers: new Set(), themeAdd: 0, themeRemove: 0 });
  const mine = () => /panels\\/status\\.js|status_model\\.js/.test(new Error().stack || "");
  for (const name of ["setTimeout", "setInterval", "requestAnimationFrame"]) {
    const orig = window[name].bind(window);
    window[name] = (...a) => { if (mine()) L.timers++; return orig(...a); };
  }
  const RO = window.ResizeObserver;
  window.ResizeObserver = class extends RO {
    constructor(cb) { super(cb); this.__mine = mine(); if (this.__mine) L.observers.add(this); }
    disconnect() { L.observers.delete(this); super.disconnect(); }
  };
  const add = EventTarget.prototype.addEventListener;
  const remove = EventTarget.prototype.removeEventListener;
  EventTarget.prototype.addEventListener = function (type, ...r) { if (type === "hune-theme" && mine()) L.themeAdd++; return add.call(this, type, ...r); };
  EventTarget.prototype.removeEventListener = function (type, ...r) { if (type === "hune-theme" && mine()) L.themeRemove++; return remove.call(this, type, ...r); };
})()`;

async function leakChecks(t) {
  const p = await t.page({ width: 1400, height: 900 });
  await p.send("Page.addScriptToEvaluateOnNewDocument", { source: LEAK_SCRIPT });
  await p.goto(t.dash(LEAK_A.uid));
  await p.idle();
  await waitPanelsReady(p, [1, 2]);
  const snap = () => p.eval(`({ timers: __leak.timers, observers: __leak.observers.size, listeners: __leak.themeAdd - __leak.themeRemove, cards: document.querySelectorAll(".status").length })`);
  t.eq(await snap(), { timers: 0, observers: 2, listeners: 2, cards: 2 }, "two cards hold two observers and two listeners");
  const go = async (uid, ids) => {
    const path = new URL(t.dash(uid)).pathname + new URL(t.dash(uid)).search;
    await p.eval(`history.pushState(null, "", ${JSON.stringify(path)}); window.dispatchEvent(new PopStateEvent("popstate"))`);
    await p.waitFor(`document.querySelector('[data-testid="panel-1"]') && [${ids}].every((id) => document.querySelector('[data-testid="panel-' + id + '"]')?.dataset.state === "ready")`, { what: `dashboard ${uid}` });
    await p.idle();
  };
  for (let i = 0; i < 10; i++) {
    await go(LEAK_B.uid, "1");
    await go(LEAK_A.uid, "1, 2");
  }
  await go(LEAK_B.uid, "1");
  t.eq(await snap(), { timers: 0, observers: 0, listeners: 0, cards: 0 }, "after 20 changes of the dashboard: no timer, no observer, no listener, no card");
}

// ---------------------------------------------------------------- B458

const PREVIEW_UID = "b458-status-preview";
const PREVIEW_DOC = doc(PREVIEW_UID, "Status preview B458", [section(null, [status(1, "preview", "SELECT 10 AS a, 95 AS b", g(0, 0, 24, 8))])]);
const HOLD = (req) => /\/panels\/[^/]+\/query/.test(req.url);

async function previewChecks(t, scheme, width) {
  const p = await t.page({ width, height: 900 });
  await p.emulateColorScheme(scheme);
  const hold = p.holdWhen(HOLD);
  await p.goto(t.dash(PREVIEW_UID));
  await p.waitFor(`(() => { const s = document.querySelector('[data-testid="panel-1"] .panel__skeleton'); return !!s && !!s.querySelector(".skel__box"); })()`, { what: "the preview", timeout: 20000 });
  const shown = await p.eval(`(() => { const s = document.querySelector('[data-testid="panel-1"] .panel__skeleton'); const b = s.querySelector(".skel__box").getBoundingClientRect(); return { shapes: s.querySelectorAll("*").length, aria: s.getAttribute("aria-hidden"), box: [b.x, b.y, b.width, b.height], plot: s.querySelector(".skel__box").children.length }; })()`);
  hold.release();
  await waitPanelsReady(p, [1]);
  const loaded = await p.eval(`(() => { const r = document.querySelector('[data-testid="panel-1"] .panel__plot').getBoundingClientRect(); return [r.x, r.y, r.width, r.height]; })()`);
  t.eq([shown.aria, shown.plot], ["true", 0], `${scheme} ${width}: the preview is hidden from assistive technology and draws no shape in the box`);
  for (let i = 0; i < 4; i++) t.assert(Math.abs(shown.box[i] - loaded[i]) <= 0.5, `${scheme} ${width}: the box of the preview ${shown.box} and of the loaded panel ${loaded}`);
}

// ---------------------------------------------------------------- B459

const SHEET_UID = "b459-status-sheet";
const SHEET_DOC = doc(SHEET_UID, "Status sheet B459", [section(null, [status(1, "sheet", "SELECT 10 AS a, 95 AS b", g(0, 0, 12, 8))])]);

async function sheetChecks(t) {
  const p = await t.page({ width: 1400, height: 900 });
  t.allow(p, /./);
  // Each request of the style sheet fails until the case lets it through. The frame asks for the sheet when it waits and when it draws, so one failed request is not
  // enough: the draw asks again. With the sheet blocked, the frame shows the state `error` with "Retry", and "Retry" draws the card once the sheet loads.
  let blocked = true;
  let failed = 0;
  p.failWhen((req) => {
    const hit = blocked && /css\/panel-status\.css/.test(req.url);
    if (hit) failed++;
    return hit;
  });
  await p.goto(t.dash(SHEET_UID));
  await p.idle();
  await waitPanelsReady(p, [1], "error");
  t.assert(failed >= 1, "the sheet request failed");
  t.assert((await p.text('[data-testid="panel-1-error"]')).includes("did not load"), `the message names the sheet: ${await p.text('[data-testid="panel-1-error"]')}`);
  t.assert(!(await p.exists('[data-testid="status-1"]')), "no card without its sheet");
  blocked = false;
  await p.clickText('[data-testid="panel-1"] button', "Retry");
  await p.waitSel('[data-testid="status-1"]', { timeout: 20000 });
  await waitPanelsReady(p, [1]);
  t.eq((await facts(p, 1)).count, "1 of 2 items in trouble", "Retry draws the panel");
}

export const cases = [
  {
    id: "B450",
    name: "the status card: the fill is the colour of the worst item, the ink, the count line, the lines in the order of the rank, the sizes, a hostile name as text, both themes",
    timeout: 200000,
    async run(t) {
      await ensure(t, CARD_DOC);
      await cardChecks(t, "dark");
      await cardChecks(t, "light");
    },
  },
  { id: "B451", name: "the rank: worse_when low, several queries, items with no number, a mapping colour, zero rows", async run(t) { await ensure(t, RANK_DOC); await rankChecks(t); } },
  { id: "B452", name: "the option show, two lists, several queries, a hidden query and a reuse panel", async run(t) { await ensure(t, SHOW_DOC); await showChecks(t); } },
  { id: "B453", name: "the errors of a status panel and the refusals of the format", async run(t) { await ensure(t, ERR_DOC); await errorChecks(t); } },
  { id: "B454", name: "the cap of 200 items: the card, the message and the state data-limit", async run(t) { await ensure(t, CAP_DOC); await capChecks(t); } },
  { id: "B455", name: "the keyboard, the names, View data and forced colours of the status card", async run(t) { await ensure(t, KEY_DOC); await keyChecks(t); } },
  { id: "B456", name: "the option form of a status panel: the rows, Show, Worse when and Fields write their members and the preview follows (10.3h)", async run(t) { await ensure(t, FORM_DOC); await formChecks(t); } },
  { id: "B457", name: "the leak: after 20 changes of the dashboard the status panels leave no timer, no observer and no listener", async run(t) { await ensure(t, LEAK_A); await ensure(t, LEAK_B); await leakChecks(t); } },
  {
    id: "B458",
    name: "the preview of a status panel is the plot box, with no shape, and it has the box of the loaded card in both themes at three widths (9.11)",
    timeout: 200000,
    async run(t) {
      await ensure(t, PREVIEW_DOC);
      for (const scheme of ["dark", "light"]) for (const width of [1400, 900, 390]) await previewChecks(t, scheme, width);
    },
  },
  { id: "B459", name: "a style sheet that fails to load gives the state error with Retry, and Retry draws the status card", async run(t) { await ensure(t, SHEET_DOC); await sheetChecks(t); } },
];
