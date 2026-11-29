// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases B500 to B509 (4.33m, 9.19o): the 3-D chart panel.
// B500 the picture in both themes. B501 the pointer. B502 the keyboard and the buttons. B503 the card. B504 the data. B505 the cap and the time.
// B506 the leak case. B507 the option form. B508 the view mode and the text alternative. B509 the preview of a panel that waits.
// The facts of the page come from the hook `data-xyzchart` (9.29). The expected corners and positions come from the pure model (xyz_model.js),
// which FE-125 checks against vectors that another program wrote. All the data is synthetic (`numbers(n)` and literal rows).
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { ROOT } from "../lib/env.mjs";
import { draftOf, enterEdit, openPanelEditor } from "../lib/ed.mjs";
import { sleep, viewData, waitPanelsReady } from "../lib/h.mjs";

const EVIL = "<img src=x onerror=window.__alerted=1>";
const OPTIONS = (extra = {}) => ({ x_field: null, y_field: null, z_field: null, point_scale: 5, mouse_wheel_zoom: true, ...extra });
const RED = { defaults: { color: { mode: "fixed", fixed: "red" } }, overrides: [] };

function xyzPanel(id, title, sql, options, grid, fields = RED) {
  return {
    id, type: "xyzchart", title, description: "", transparent: false, grid,
    data: { query: { source: "prod", format: "table", sql: Array.isArray(sql) ? sql : [sql], min_interval: null, max_data_points: null } },
    transforms: [], fields, options, links: [],
  };
}

function xyzDoc(uid, panels) {
  return {
    format_version: 3, uid, title: "3-D chart", description: "", tags: [],
    time: { from: "now-6h", to: "now", timezone: "utc", refresh: null }, cursor_sync: "off", links: [], variables: [],
    sections: [{ title: null, collapsed: false, panels }],
  };
}

const create = async (t, d) => {
  if ((await t.api.dashboard(d.uid)).status === 200) return;
  const r = await t.api.create("transit", d);
  t.assert(r.status === 201, `create ${d.uid}: ${r.status} ${r.text.slice(0, 400)}`);
};

const SQL = "SELECT number AS x, (number * 7) % 11 AS y, (number * 13) % 17 AS z FROM numbers(200)";
const G = (x, y, w, h) => ({ x, y, w, h });
const model = () => import(pathToFileURL(join(ROOT, "web/js/xyz_model.js")).href);
const hookOf = (p, id) => p.eval(`JSON.parse(document.querySelector('[data-testid="panel-${id}"] .panel__plot').dataset.xyzchart || "null")`);
const canvasOf = (id) => `[data-testid="xyzchart-${id}"] canvas`;
const near = (a, b, tol) => Math.abs(a - b) <= tol;

/** The page position of the centre of the canvas of a panel. */
const centreOf = (p, id) => p.eval(`(() => { const r = document.querySelector('${canvasOf(id)}').getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2, r.left, r.top]; })()`);

async function ready(t, uid, ids, size = { width: 1400, height: 900 }, scheme = null) {
  const p = await t.page(size);
  if (scheme) await p.emulateColorScheme(scheme);
  await p.goto(t.dash(uid));
  await p.idle();
  await waitPanelsReady(p, ids);
  await p.waitFor(`${JSON.stringify(ids)}.every((id) => document.querySelector('[data-testid="panel-' + id + '"] .panel__plot')?.dataset.xyzchart)`, { what: "the charts drew" });
  return p;
}

// --- B500 ----------------------------------------------------------------------------------------------------------------------------------

async function pictureCase(t, scheme) {
  const M = await model();
  const p = await ready(t, "b500-picture", [1, 2], { width: 1400, height: 900 }, scheme);
  const dark = scheme === "dark";
  // The 8 corners equal the projection of 9.19o for the start view and for four other views, to 0.01 px.
  const check = async (action, view, tag) => {
    const h = await hookOf(p, 1);
    t.assert(near(h.view.az, view.az, 0.01) && near(h.view.el, view.el, 0.01) && near(h.view.dist, view.dist, 0.01), `${scheme} ${tag}: view ${JSON.stringify(h.view)} vs ${JSON.stringify(view)}`);
    const cam = M.camera(view, h.box[2], h.box[3]);
    M.corners(cam).forEach(([x, y], i) => t.assert(near(h.corners[i][0], x, 0.01) && near(h.corners[i][1], y, 0.01), `${scheme} ${tag}: corner ${i} is ${h.corners[i]}, the model gives ${[x, y]}`));
  };
  let view = { ...M.START_VIEW };
  await check(null, view, "start");
  await p.focus(canvasOf(1));
  for (const [key, action] of [["ArrowLeft", "left"], ["ArrowDown", "down"], ["+", "in"], ["ArrowRight", "right"]]) {
    await p.press(key);
    view = M.ACTIONS[action](view);
    await p.waitFor(`JSON.parse(document.querySelector('[data-testid="panel-1"] .panel__plot').dataset.xyzchart).view.az === ${Math.round(view.az * 100) / 100} && JSON.parse(document.querySelector('[data-testid="panel-1"] .panel__plot').dataset.xyzchart).view.el === ${Math.round(view.el * 100) / 100} && JSON.parse(document.querySelector('[data-testid="panel-1"] .panel__plot').dataset.xyzchart).view.dist === ${Math.round(view.dist * 100) / 100}`, { what: `view after ${key}` });
    await check(action, view, key);
  }
  const h = await hookOf(p, 1);
  t.eq([h.points, h.skipped, h.drawn], [200, 0, 200], `${scheme}: all the points draw`);
  // The pixel of a point: the middle point of panel 2 is on the centre of the box. Its fill is the colour of `red` at the alpha 0.5.
  const [cx, cy, left, top] = await centreOf(p, 2);
  const red = await p.eval(`(() => { const e = document.querySelector('${canvasOf(2)}'); const c = getComputedStyle(e).getPropertyValue("--viz-red").trim(); const k = document.createElement("canvas").getContext("2d"); k.fillStyle = c; return k.fillStyle; })()`);
  const want = [1, 3, 5].map((i) => parseInt(red.slice(i, i + 2), 16));
  const samples = await p.eval(`(() => { const e = document.querySelector('${canvasOf(2)}'); const g = e.getContext("2d"); const out = []; for (const dx of [-7, -4, 4, 7]) for (const dy of [-7, -4, 4, 7]) out.push([...g.getImageData(Math.round(e.width / 2 + dx), Math.round(e.height / 2 + dy), 1, 1).data]); return out; })()`);
  void cx; void cy; void left; void top;
  const good = samples.filter((px) => px[3] >= 124 && px[3] <= 132 && want.every((v, i) => Math.abs(v - px[i]) <= 6));
  t.assert(good.length >= 1, `${scheme}: a pixel of the point has the fill of red ${want} at the alpha 0.5: ${JSON.stringify(samples.slice(0, 4))} (${red})`);
  t.assert(dark || want[0] > 150, `${scheme}: red of the light marks`);
  // The text on the canvas is drawn with fillText, and the panel has no literal colour: the sheet has no hex colour outside its comments.
  const css = readFileSync(join(ROOT, "web/css/panel-xyzchart.css"), "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
  t.assert(!/#[0-9a-fA-F]{3,8}\b|rgba?\(/.test(css), "no literal colour in the sheet of the panel");
  t.eq(await p.eval(`document.querySelectorAll('[data-testid="xyzchart-1"] img, [data-testid="xyzchart-1"] svg').length`), 0, `${scheme}: no image and no svg in the panel`);
}

// --- B501 ----------------------------------------------------------------------------------------------------------------------------------

const viewOf = async (p, id) => (await hookOf(p, id)).view;
const settle = (p, id, n) => p.waitFor(`JSON.parse(document.querySelector('[data-testid="panel-${id}"] .panel__plot').dataset.xyzchart).draws >= ${n}`, { what: `draw ${n}` });

async function pointerCase(t) {
  const p = await ready(t, "b501-pointer", [1]);
  const [cx, cy] = await centreOf(p, 1);
  const drawsOf = async () => (await hookOf(p, 1)).draws;
  // A drag of 100 px to the right and 50 px down: the azimuth -40 degrees and the elevation +20 degrees.
  let n = await drawsOf();
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: cx, y: cy });
  await p.send("Input.dispatchMouseEvent", { type: "mousePressed", x: cx, y: cy, button: "left", clickCount: 1 });
  for (let i = 1; i <= 10; i++) await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: cx + i * 10, y: cy + i * 5, button: "left", buttons: 1 });
  await p.send("Input.dispatchMouseEvent", { type: "mouseReleased", x: cx + 100, y: cy + 50, button: "left", clickCount: 1 });
  await settle(p, 1, n + 1);
  t.eq(await viewOf(p, 1), { az: 5, el: 34, dist: 4 }, "the drag turned the view");
  // The elevation stops at 89 and at -89, and the azimuth wraps.
  n = await drawsOf();
  await p.send("Input.dispatchMouseEvent", { type: "mousePressed", x: cx, y: cy, button: "left", clickCount: 1 });
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: cx - 50, y: cy + 400, button: "left", buttons: 1 });
  await p.send("Input.dispatchMouseEvent", { type: "mouseReleased", x: cx - 50, y: cy + 400, button: "left", clickCount: 1 });
  await settle(p, 1, n + 1);
  t.eq(await viewOf(p, 1), { az: 25, el: 89, dist: 4 }, "the elevation stops at 89, the azimuth is 5 + 20");
  n = await drawsOf();
  await p.send("Input.dispatchMouseEvent", { type: "mousePressed", x: cx, y: cy, button: "left", clickCount: 1 });
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: cx + 100, y: cy - 1000, button: "left", buttons: 1 });
  await p.send("Input.dispatchMouseEvent", { type: "mouseReleased", x: cx + 100, y: cy - 1000, button: "left", clickCount: 1 });
  await settle(p, 1, n + 1);
  t.eq(await viewOf(p, 1), { az: 345, el: -89, dist: 4 }, "the elevation stops at -89, and the azimuth wrapped from 25 to 345");
  // A `pointercancel` ends the drag: a later move changes nothing, and no pointer stays captured.
  n = await drawsOf();
  await p.send("Input.dispatchMouseEvent", { type: "mousePressed", x: cx, y: cy, button: "left", clickCount: 1 });
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: cx + 20, y: cy, button: "left", buttons: 1 });
  await settle(p, 1, n + 1);
  const turned = await viewOf(p, 1);
  t.eq(await p.eval(`document.querySelector('${canvasOf(1)}').hasPointerCapture(1)`), true, "the pointer is captured during the drag");
  await p.eval(`(() => { const c = document.querySelector('${canvasOf(1)}'); c.dispatchEvent(new PointerEvent("pointercancel", { pointerId: 1, bubbles: true })); })()`);
  t.eq(await p.eval(`document.querySelector('${canvasOf(1)}').hasPointerCapture(1)`), false, "pointercancel released the pointer");
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: cx + 200, y: cy + 40, button: "left", buttons: 1 });
  await sleep(300);
  t.eq(await viewOf(p, 1), turned, "a move after pointercancel changes nothing");
  await p.send("Input.dispatchMouseEvent", { type: "mouseReleased", x: cx + 200, y: cy + 40, button: "left", clickCount: 1 });
  // The wheel: a turn up divides the distance by 1.1, and the ends are 1.2 and 10.
  await p.focus(canvasOf(1));
  await p.press("0");
  await settle(p, 1, (await drawsOf()) + 1).catch(() => {});
  n = await drawsOf();
  await p.send("Input.dispatchMouseEvent", { type: "mouseWheel", x: cx, y: cy, deltaX: 0, deltaY: -100 });
  await settle(p, 1, n + 1);
  t.eq((await viewOf(p, 1)).dist, 3.64, "a wheel turn up: 4 / 1.1");
  for (let i = 0; i < 25; i++) await p.send("Input.dispatchMouseEvent", { type: "mouseWheel", x: cx, y: cy, deltaX: 0, deltaY: -300 });
  await p.waitFor(`JSON.parse(document.querySelector('[data-testid="panel-1"] .panel__plot').dataset.xyzchart).view.dist === 1.2`, { what: "the near end" });
  for (let i = 0; i < 40; i++) await p.send("Input.dispatchMouseEvent", { type: "mouseWheel", x: cx, y: cy, deltaX: 0, deltaY: 20 });
  await p.waitFor(`JSON.parse(document.querySelector('[data-testid="panel-1"] .panel__plot').dataset.xyzchart).view.dist === 10`, { what: "the far end" });
  // With `mouse_wheel_zoom` = false the wheel scrolls the page, and the view stays.
  const wheel = (page, id) => page.eval(`(() => { const ev = new WheelEvent("wheel", { deltaY: 300, bubbles: true, cancelable: true }); document.querySelector('${canvasOf(id)}').dispatchEvent(ev); return ev.defaultPrevented; })()`);
  t.eq(await wheel(p, 1), true, "with the switch on the page stops the scroll of the wheel");
  const q = await ready(t, "b501-nowheel", [1], { width: 1400, height: 700 });
  const before = await viewOf(q, 1);
  t.eq(await wheel(q, 1), false, "with the switch off the wheel is left to the page");
  const [qx, qy] = await centreOf(q, 1);
  await q.send("Input.dispatchMouseEvent", { type: "mouseWheel", x: qx, y: Math.min(qy, 400), deltaX: 0, deltaY: 300 });
  await sleep(400);
  t.eq(await viewOf(q, 1), before, "the view stayed");
}


// --- B502 ----------------------------------------------------------------------------------------------------------------------------------

async function keyboardCase(t) {
  const M = await model();
  const p = await ready(t, "b502-keys", [1]);
  const sel = canvasOf(1);
  const facts = await p.eval(`(() => {
    const c = document.querySelector('${sel}');
    const d = document.getElementById(c.getAttribute("aria-describedby"));
    const bar = document.querySelector('[data-testid="xyzchart-1-controls"]');
    return { role: c.getAttribute("role"), label: c.getAttribute("aria-label"), tab: c.tabIndex, desc: d.textContent, barRole: bar.getAttribute("role"), barLabel: bar.getAttribute("aria-label"),
      buttons: [...bar.querySelectorAll("button")].map((b) => { const r = b.getBoundingClientRect(); return [b.getAttribute("aria-label"), b.tagName, Math.round(r.width * 100) / 100, Math.round(r.height * 100) / 100, b.dataset.testid]; }) };
  })()`);
  t.eq([facts.role, facts.label, facts.tab], ["img", "Keys, 3-D chart with 200 points", 0], "the canvas role, name and tab stop");
  t.eq(facts.desc, "x: x, 0 to 199. y: y, 0 to 10. z: z, 0 to 16. View: azimuth 45 degrees, elevation 14 degrees.", "the hidden description");
  t.eq([facts.barRole, facts.barLabel], ["toolbar", "View controls"], "the toolbar");
  t.eq(facts.buttons.map((b) => b[0]), ["Rotate left", "Rotate right", "Rotate up", "Rotate down", "Zoom in", "Zoom out", "Reset view"], "the seven buttons");
  t.assert(facts.buttons.every((b) => b[1] === "BUTTON" && b[2] >= 24 && b[3] >= 24), `each target is 24 x 24 px or more: ${JSON.stringify(facts.buttons)}`);
  const hookView = async () => (await hookOf(p, 1)).view;
  const waitView = (view) => p.waitFor(`(() => { const v = JSON.parse(document.querySelector('[data-testid="panel-1"] .panel__plot').dataset.xyzchart).view; return v.az === ${Math.round(view.az * 100) / 100} && v.el === ${Math.round(view.el * 100) / 100} && v.dist === ${Math.round(view.dist * 100) / 100}; })()`, { what: `the view ${JSON.stringify(view)}` });
  // Each key does what 9.19o says.
  await p.focus(sel);
  let view = { ...M.START_VIEW };
  for (const [key, action] of [["ArrowLeft", "left"], ["ArrowRight", "right"], ["ArrowUp", "up"], ["ArrowDown", "down"], ["+", "in"], ["=", "in"], ["-", "out"], ["0", "reset"]]) {
    await p.press(key);
    view = M.ACTIONS[action](view);
    await waitView(view);
  }
  t.eq(await hookView(), M.START_VIEW, "the key 0 gave the start view");
  // A key with Ctrl does nothing.
  await p.press("ArrowLeft", { modifiers: 2 });
  await sleep(300);
  t.eq(await hookView(), M.START_VIEW, "Ctrl and a key change nothing");
  // A button does what its key does.
  view = { ...M.START_VIEW };
  for (const action of ["left", "right", "up", "down", "in", "out"]) {
    await p.click(`[data-testid="xyzchart-1-${action}"]`);
    view = M.ACTIONS[action](view);
    await waitView(view);
  }
  await p.click('[data-testid="xyzchart-1-reset"]');
  await waitView(M.START_VIEW);
  // The space bar on a button presses it. A button that reaches an end of the view keeps the focus.
  const off = (action) => p.eval(`(() => { const b = document.querySelector('[data-testid="xyzchart-1-${action}"]'); return [b.getAttribute("aria-disabled"), b.disabled]; })()`);
  for (const [action, end, last] of [["in", { dist: 1.2 }, 9], ["out", { dist: 10 }, 12], ["up", { el: -89 }, 22], ["down", { el: 89 }, 22]]) {
    const btn = `[data-testid="xyzchart-1-${action}"]`;
    await p.focus(btn);
    for (let i = 0; i < last; i++) await p.press(" ");
    await waitView({ ...M.START_VIEW, ...end });
    t.eq(await p.eval(`document.activeElement === document.querySelector('${btn}')`), true, `the focus stays on the button ${action} at the end of the view`);
    t.eq((await off(action))[0], "true", `the button ${action} is off at the end`);
    await p.click('[data-testid="xyzchart-1-reset"]');
    await waitView(M.START_VIEW);
  }
  // A button that is off at an end of the view has `aria-disabled`. It is not `disabled`.
  for (let i = 0; i < 16; i++) await p.click('[data-testid="xyzchart-1-down"]');
  await waitView({ ...M.START_VIEW, el: 89 });
  t.eq([await off("down"), await off("up")], [["true", false], [null, false]], "Rotate down is off at 89 degrees and is not disabled");
  for (let i = 0; i < 9; i++) await p.click('[data-testid="xyzchart-1-in"]');
  await waitView({ ...M.START_VIEW, el: 89, dist: 1.2 });
  t.eq(await off("in"), ["true", false], "Zoom in is off at the near end and is not disabled");
  t.eq(await off("reset"), [null, false], "Reset view stays on");
  await p.click('[data-testid="xyzchart-1-down"]');
  await sleep(200);
  t.eq(await hookView(), { ...M.START_VIEW, el: 89, dist: 1.2 }, "a click on a button that is off changes nothing");
  await p.click('[data-testid="xyzchart-1-reset"]');
  await waitView(M.START_VIEW);
  // The focus ring: 2 px, a solid line, with 3:1 contrast with the panel. The tab order is the canvas, then the seven buttons.
  await p.focus(sel);
  await p.press("0");
  const ring = await p.eval(`(() => {
    const c = document.querySelector('${sel}');
    const cs = getComputedStyle(c);
    const lum = (rgb) => { const v = rgb.match(/[\\d.]+/g).slice(0, 3).map((x) => { x = Number(x) / 255; return x <= 0.03928 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4; }); return 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2]; };
    let bg = c; let fill = "rgba(0, 0, 0, 0)";
    while (bg && /rgba\\(.*, 0\\)|transparent/.test(fill)) { fill = getComputedStyle(bg).backgroundColor; bg = bg.parentElement; }
    const a = lum(cs.outlineColor); const b = lum(fill);
    return { style: cs.outlineStyle, width: cs.outlineWidth, ratio: (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05), color: cs.outlineColor, fill };
  })()`);
  t.eq([ring.style, ring.width], ["solid", "2px"], "the focus ring of the canvas");
  t.assert(ring.ratio >= 3, `the focus ring has 3:1 contrast with the panel: ${JSON.stringify(ring)}`);
  const order = [];
  for (let i = 0; i < 7; i++) {
    await p.press("Tab");
    order.push(await p.eval(`document.activeElement.getAttribute("aria-label")`));
  }
  t.eq(order, ["Rotate left", "Rotate right", "Rotate up", "Rotate down", "Zoom in", "Zoom out", "Reset view"], "the tab order after the canvas");
}

// --- B503 ----------------------------------------------------------------------------------------------------------------------------------

async function cardCase(t) {
  const M = await model();
  const p = await ready(t, "b503-card", [1], { width: 1400, height: 900 });
  await p.focus(canvasOf(1));
  await p.press("0");
  for (let i = 0; i < 9; i++) await p.press("ArrowRight");
  for (let i = 0; i < 3; i++) await p.press("ArrowUp");
  await p.waitFor(`(() => { const v = JSON.parse(document.querySelector('[data-testid="panel-1"] .panel__plot').dataset.xyzchart).view; return v.az === 0 && v.el === -1; })()`, { what: "the view az 0, el -1" });
  const h = await hookOf(p, 1);
  const cam = M.camera({ az: 0, el: -1, dist: 4 }, h.box[2], h.box[3]);
  // Two rows on the line of sight: the nearer one is drawn last, so the card shows its values.
  const b = cam.b;
  const far = [-0.2, -0.2, -0.2].map((_, i) => -0.2 * b[i]);
  const near = [0, 1, 2].map((i) => 0.2 * b[i]);
  const data = (pt) => pt.map((v) => Math.round((v + 0.5) * 100) / 10);
  const [fx, nx] = [data(far), data(near)];
  const nearer = nx;
  const at = M.project(cam, ...near.map((v, i) => (nx[i] / 10 - 0.5)));
  const [, , left, top] = await centreOf(p, 1);
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: left + at.sx, y: top + at.sy });
  await p.waitFor(`!document.querySelector('[data-testid="xyzchart-1-tip"]').hidden`, { what: "the card" });
  const card = await p.eval(`(() => { const c = document.querySelector('[data-testid="xyzchart-1-tip"]'); return { rows: [...c.querySelectorAll(".xyz__row")].map((r) => [r.children[0].textContent, r.children[1].textContent]), imgs: c.querySelectorAll("img, script").length, role: c.getAttribute("role"), alerted: !!window.__alerted }; })()`);
  t.eq(card.rows.map((r) => r[0]), [EVIL, "</div><script>alert(1)</script>", "&amp;"], "the card has the three names, as text");
  t.eq(card.rows.map((r) => Number(r[1])), nearer, `the card shows the nearer point ${JSON.stringify(nearer)} (the farther is ${JSON.stringify(fx)})`);
  t.eq([card.imgs, card.role, card.alerted], [0, "tooltip", false], "no element and no script from a text");
  // The card goes away on Escape, on leave and at the start of a drag.
  await p.press("Escape");
  t.eq(await p.eval(`document.querySelector('[data-testid="xyzchart-1-tip"]').hidden`), true, "Escape hides the card");
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: left + at.sx + 1, y: top + at.sy });
  await p.waitFor(`!document.querySelector('[data-testid="xyzchart-1-tip"]').hidden`, { what: "the card again" });
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 3, y: 3 });
  await p.waitFor(`document.querySelector('[data-testid="xyzchart-1-tip"]').hidden`, { what: "the card on leave" });
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: left + at.sx, y: top + at.sy });
  await p.waitFor(`!document.querySelector('[data-testid="xyzchart-1-tip"]').hidden`, { what: "the card before the drag" });
  await p.send("Input.dispatchMouseEvent", { type: "mousePressed", x: left + at.sx, y: top + at.sy, button: "left", clickCount: 1 });
  t.eq(await p.eval(`document.querySelector('[data-testid="xyzchart-1-tip"]').hidden`), true, "a drag hides the card");
  await p.send("Input.dispatchMouseEvent", { type: "mouseReleased", x: left + at.sx, y: top + at.sy, button: "left", clickCount: 1 });
  t.eq(await p.eval(`!!window.__alerted`), false, "no script ran");
}

// --- B504 ----------------------------------------------------------------------------------------------------------------------------------

const errorOf = (p, id) => p.text(`[data-testid="panel-${id}-error"] .panel__error-text`);

async function dataCase(t) {
  const p = await t.page({ width: 1400, height: 1800 });
  t.allow(p, /The data needs three fields|No field has the name|is not a number or time field/);
  await p.recordCanvasText();
  await p.goto(t.dash("b504-data"));
  await p.idle();
  await waitPanelsReady(p, [1, 2, 3], "error");
  t.eq(await errorOf(p, 1), "The data needs three fields of the kind number or time. It has 2.", "fewer than three fields");
  t.eq(await errorOf(p, 2), "No field has the name nope.", "a name that no field has");
  t.eq(await errorOf(p, 3), "The z field s is not a number or time field.", "a named text field");
  await waitPanelsReady(p, [4, 6, 7]);
  await waitPanelsReady(p, [5], "empty");
  // Rows with null, NaN and an infinity are skipped, and the note counts them.
  const h4 = await hookOf(p, 4);
  t.eq([h4.points, h4.skipped, h4.drawn], [2, 3, 2], "the valid rows and the skipped rows");
  t.eq(await p.text('[data-testid="xyzchart-4-skip"]'), "3 rows have no valid position.", "the note of the skipped rows");
  t.assert((await p.text('[data-testid="panel-5"]')).includes("No data"), "a frame of skipped rows shows No data");
  // A time field gives its texts in the zone of the dashboard.
  const texts = await p.eval(`window.__canvasTexts(document.querySelector('${canvasOf(6)}')).map((x) => x.text)`);
  t.assert(texts.includes("2026-01-01 00:00:00"), `the first label of the time axis: ${JSON.stringify(texts)}`);
  t.assert(texts.every((x) => /^(\d{4}-\d\d-\d\d \d\d:\d\d:\d\d|-?[\d.]+|[tvw])$/.test(x)), `the texts of panel 6: ${JSON.stringify(texts)}`);
  // A field with one value puts the points on the middle of its axis: one tick, and every point draws.
  const h7 = await hookOf(p, 7);
  t.eq([h7.drawn, h7.ticks[1].length, h7.ticks[1][0][0]], [5, 1, 7], "a flat column has one tick");
  // Equal names are refused at save (4.33m, rule 2).
  const bad = xyzDoc("b504-equal", [xyzPanel(1, "Equal", SQL, OPTIONS({ x_field: "a", y_field: "a" }), G(0, 0, 12, 8))]);
  const r = await t.api.create("transit", bad);
  t.assert(r.status >= 400 && r.status < 500 && r.text.includes("not_unique") && r.text.includes("options/y_field"), `equal names: ${r.status} ${r.text.slice(0, 300)}`);
}

// --- B505 ----------------------------------------------------------------------------------------------------------------------------------

async function capCase(t) {
  const p = await t.page({ width: 1400, height: 1000 });
  await p.goto(t.dash("b505-cap"));
  await p.idle();
  await waitPanelsReady(p, [1], "data-limit");
  await waitPanelsReady(p, [2, 3, 4, 5]);
  t.eq(await p.text('[data-testid="xyzchart-1-note"]'), "Too many points: 20,001. The limit is 20,000.", "the message above the cap");
  t.eq(await p.count('[data-testid="panel-1"] canvas'), 0, "no canvas above the cap");
  t.eq(await p.eval(`JSON.parse(document.querySelector('[data-testid="panel-1"] .panel__plot').dataset.xyzchart)`), { points: 0, skipped: 0, limit: 20001 }, "the hook above the cap");
  await p.waitFor(`document.querySelector('[data-testid="panel-2"] .panel__plot')?.dataset.xyzchart`, { what: "the chart at the cap drew" });
  const h = await hookOf(p, 2);
  t.eq([h.points, h.drawn], [20000, 20000], "20,000 points draw");
  // The median of 11 draws takes 250 ms or less (the software canvas of the headless Chrome).
  const times = [];
  await p.focus(canvasOf(2));
  for (let i = 0; i < 11; i++) {
    const n = (await hookOf(p, 2)).draws;
    await p.press("ArrowLeft");
    await p.waitFor(`JSON.parse(document.querySelector('[data-testid="panel-2"] .panel__plot').dataset.xyzchart).draws > ${n}`, { what: "a draw" });
    times.push((await hookOf(p, 2)).ms);
  }
  times.sort((a, b) => a - b);
  t.note(`B505 draw of 20,000 points: ${times.join(" ")} ms`);
  t.assert(times[5] <= 250, `the median draw takes ${times[5]} ms (250 ms at most): ${times.join(" ")}`);
  // A range of a few ulps, a range above 2^53 and a range that overflows when it is subtracted draw, with each point one time.
  for (const [id, points] of [[3, 4], [4, 3], [5, 3]]) {
    await p.waitFor(`document.querySelector('[data-testid="panel-${id}"] .panel__plot')?.dataset.xyzchart`, { what: `the chart ${id} drew` });
    const r = await hookOf(p, id);
    t.eq([r.points, r.drawn], [points, points], `the chart ${id} draws its ${points} points`);
    t.eq([...r.order].sort(), [...Array(points).keys()], `the chart ${id} draws each point one time`);
    t.assert(r.ticks.every((k) => JSON.stringify(k).indexOf("null") < 0), `the ticks of the chart ${id} have finite places: ${JSON.stringify(r.ticks)}`);
  }
  // A chart at rest asks for no frame: the count of draws stays for 500 ms.
  const n = (await hookOf(p, 2)).draws;
  await sleep(500);
  t.eq((await hookOf(p, 2)).draws, n, "no draw at rest");
}

// --- B506 ----------------------------------------------------------------------------------------------------------------------------------

const LEAK_SCRIPT = `(() => {
  const L = { listeners: {}, frames: new Set(), observers: new Set(), timers: 0 };
  window.__leak = L;
  const net = (type, d) => { L.listeners[type] = (L.listeners[type] || 0) + d; };
  const add = EventTarget.prototype.addEventListener;
  const remove = EventTarget.prototype.removeEventListener;
  const once = (o) => o === true ? false : !!(o && typeof o === "object" && o.once);
  EventTarget.prototype.addEventListener = function (type, fn, o) { if (this === window || this === document) { if (!once(o)) net(type, 1); } return add.call(this, type, fn, o); };
  EventTarget.prototype.removeEventListener = function (type, fn, o) { if (this === window || this === document) net(type, -1); return remove.call(this, type, fn, o); };
  const raf = window.requestAnimationFrame.bind(window);
  window.requestAnimationFrame = (fn) => { const id = raf((ts) => { L.frames.delete(id); fn(ts); }); L.frames.add(id); return id; };
  const cancel = window.cancelAnimationFrame.bind(window);
  window.cancelAnimationFrame = (id) => { L.frames.delete(id); return cancel(id); };
  const RO = window.ResizeObserver;
  window.ResizeObserver = class extends RO {
    constructor(cb) { super(cb); this.__live = false; L.observers.add(this); }
    observe(...a) { this.__live = true; return super.observe(...a); }
    disconnect() { this.__live = false; L.observers.delete(this); return super.disconnect(); }
  };
  const si = window.setInterval.bind(window);
  window.setInterval = (...a) => { L.timers += 1; return si(...a); };
})()`;

/** The counts of the page: the net listeners of the window and the document, the frames that wait, the live observers. */
const leakCounts = (p) => p.eval(`(() => { const L = window.__leak; return { listeners: Object.fromEntries(Object.entries(L.listeners).filter(([, n]) => n !== 0).sort()), frames: L.frames.size, observers: [...L.observers].filter((o) => o.__live).length, intervals: L.timers }; })()`);

async function leakCase(t) {
  const uidOf = (n) => `b506-${n}`;
  const leave = async (p) => {
    await p.eval(`(() => { history.pushState(null, "", ${JSON.stringify(new URL(t.url()).pathname)}); window.dispatchEvent(new PopStateEvent("popstate")); })()`);
    await p.waitFor(`!document.querySelector('[data-testid="panel-1"]')`, { what: "the dashboard page left" });
    await sleep(500);
  };
  const run = async (uid, ids) => {
    const p = await t.page({ width: 1400, height: 900 });
    await p.send("Page.addScriptToEvaluateOnNewDocument", { source: LEAK_SCRIPT });
    await p.goto(t.dash(uid));
    await p.idle();
    await waitPanelsReady(p, ids);
    const on = await leakCounts(p);
    await leave(p);
    return { on, off: await leakCounts(p) };
  };
  const base = await run(uidOf("plain"), [1]);
  const xyz = await run(uidOf("xyz"), [1, 2]);
  t.assert(xyz.on.observers > base.on.observers, `a chart on the page has an observer: ${JSON.stringify([base.on, xyz.on])}`);
  t.assert(JSON.stringify(xyz.on.listeners) !== JSON.stringify(base.on.listeners) || xyz.on.observers > base.on.observers, "the page with a chart has its own listeners or observers");
  // After the dashboard changes, the counts are the counts of the page that never had a chart.
  t.eq(xyz.off, base.off, "no listener, no frame, no observer and no interval stays after the dashboard changes");
  t.eq(xyz.off.frames, 0, "no frame waits");
}

// --- B507 ----------------------------------------------------------------------------------------------------------------------------------

async function formCase(t) {
  const uid = "b507-form";
  const p = await t.page({ width: 1500, height: 1100 });
  await p.goto(t.dash(uid));
  await p.idle();
  await waitPanelsReady(p, [1]);
  await enterEdit(p);
  await openPanelEditor(p, 1);
  const titles = await p.eval(`[...document.querySelectorAll('.peditor__obody .ogroup__title')].map((e) => e.textContent)`);
  const at = (name) => titles.indexOf(name);
  t.assert(at("3-D chart") === at("Visualisation") + 1 && at("Controls") === at("3-D chart") + 1 && at("Standard options") > at("Controls"), `the groups: ${JSON.stringify(titles)}`);
  const labels = await p.eval(`['xyz-x-field', 'xyz-y-field', 'xyz-z-field', 'xyz-point-scale', 'xyz-wheel-zoom', 'opt-display-name'].map((id) => { const e = document.querySelector('[data-testid="' + id + '"]'); return e ? e.tagName : null; })`);
  t.assert(labels.every((x) => x), `the six controls exist: ${JSON.stringify(labels)}`);
  const opts = async () => {
    const d = await draftOf(p, uid);
    return d ? d.document.sections[0].panels[0].options : OPTIONS();
  };
  const wait = async (pred, what) => {
    const end = Date.now() + 6000;
    for (;;) {
      const o = await opts();
      if (pred(o)) return o;
      if (Date.now() > end) throw new Error(`the draft never held ${what}: ${JSON.stringify(o)}`);
      await sleep(100);
    }
  };
  const errors = () => p.eval(`[...document.querySelectorAll('.peditor__obody .field-error')].filter((e) => !e.hidden && e.textContent !== "").map((e) => e.textContent)`);
  // The selects list the fields, and each one writes its member.
  await p.select('[data-testid="xyz-y-field"]', "y");
  await wait((o) => o.y_field === "y", "y_field = y");
  await p.select('[data-testid="xyz-x-field"]', "x");
  await wait((o) => o.x_field === "x", "x_field = x");
  // A name that another select has: the error shows, and nothing is written.
  await p.select('[data-testid="xyz-z-field"]', "y");
  await sleep(500);
  t.assert((await errors()).some((e) => e.includes("already on another axis")), `the error of a name in use: ${JSON.stringify(await errors())}`);
  t.eq((await opts()).z_field, null, "and nothing is written");
  await p.select('[data-testid="xyz-z-field"]', "z");
  await wait((o) => o.z_field === "z", "z_field = z");
  await p.select('[data-testid="xyz-z-field"]', "");
  await wait((o) => o.z_field === null, "z_field = null");
  // The scale: 8 is written, 0 and 21 show an error and write nothing.
  await p.fill('[data-testid="xyz-point-scale"]', "8");
  await wait((o) => o.point_scale === 8, "point_scale = 8");
  for (const bad of ["0", "21"]) {
    await p.fill('[data-testid="xyz-point-scale"]', bad);
    await sleep(500);
    t.assert((await errors()).some((e) => e.includes("whole number from 1 to 20")), `the error of ${bad}: ${JSON.stringify(await errors())}`);
    t.eq((await opts()).point_scale, 8, `${bad} writes nothing`);
  }
  await p.fill('[data-testid="xyz-point-scale"]', "9");
  await wait((o) => o.point_scale === 9, "point_scale = 9");
  // The switch writes `false`, and the preview has no wheel listener effect: the member is in the draft.
  await p.click('[data-testid="xyz-wheel-zoom"]');
  await wait((o) => o.mouse_wheel_zoom === false, "mouse_wheel_zoom = false");
  const d = await draftOf(p, uid);
  t.eq(Object.keys(d.document.sections[0].panels[0].options), ["x_field", "y_field", "z_field", "point_scale", "mouse_wheel_zoom"], "the members keep the order of 4.33m");
}

// --- B508 ----------------------------------------------------------------------------------------------------------------------------------

async function viewCase(t) {
  const uid = "b508-view";
  const p = await t.page({ width: 1400, height: 900 });
  await p.pinPanelHead(40);
  await p.goto(t.url(`d/${uid}?${t.range}&viewPanel=1`));
  await p.waitSel(".panel--view");
  await p.waitFor(`document.querySelector('[data-testid="panel-1"] .panel__plot')?.dataset.xyzchart`, { what: "the chart in the view mode" });
  await p.focus(canvasOf(1));
  await p.press("ArrowLeft");
  await p.waitFor(`JSON.parse(document.querySelector('[data-testid="panel-1"] .panel__plot').dataset.xyzchart).view.az === 50`, { what: "a turn in the view mode" });
  const box = await p.eval(`(() => { const r = document.querySelector('${canvasOf(1)}').getBoundingClientRect(); return [r.width, r.height]; })()`);
  t.assert(box[0] > 1000 && box[1] > 400, `the chart has the size of the page body: ${box}`);
  // The view stays through a refresh of the page body: the same view after the data comes again.
  await p.click(p.tid("refresh-now"));
  await sleep(600);
  t.eq((await hookOf(p, 1)).view.az, 50, "a new result keeps the view");
  // On the page of the dashboard: "View data" has every row and every field, and the menu has its items.
  const q = await ready(t, uid, [1]);
  const data = await viewData(q, 1);
  t.eq(data.headers, ["a", "b", "c", "label"], "View data: the fields of the frame");
  t.eq(data.rows.length, 4, "View data: every row, also the skipped row");
  await q.click(q.tid("panel-1-menu"));
  const menu = await q.eval(`[...document.querySelectorAll('.menu [role="menuitem"]')].map((e) => e.textContent.trim())`);
  t.assert(menu.includes("View") && menu.includes("View data"), `the menu: ${JSON.stringify(menu)}`);
  await q.press("Escape");
}

// --- B509 ----------------------------------------------------------------------------------------------------------------------------------

async function previewCase(t) {
  const uid = "b509-preview";
  const p = await t.page({ width: 1400, height: 900 });
  const hold = p.holdWhen((req) => /\/panels\/[^/]+\/query/.test(req.url));
  await p.goto(t.dash(uid));
  await p.waitFor(`(() => { const e = document.querySelector('[data-testid="panel-1"] .panel__skeleton'); return e && getComputedStyle(e).display !== "none"; })()`, { what: "the preview", timeout: 6000 });
  await sleep(400);
  const shown = await p.eval(`(() => { const s = document.querySelector('[data-testid="panel-1"] .panel__skeleton'); const b = s.querySelector(".skel__box"); const r = b ? b.getBoundingClientRect() : null; return { hidden: s.getAttribute("aria-hidden"), box: r && [r.width, r.height], shapes: s.querySelectorAll("canvas, img, svg circle, svg path").length }; })()`);
  t.eq(shown.hidden, "true", "the preview is hidden from assistive technology");
  t.assert(shown.box && shown.box[0] > 100 && shown.box[1] > 50, `the preview has the plot box: ${JSON.stringify(shown)}`);
  t.eq(shown.shapes, 0, "the preview draws no shape: a shape would claim a fact");
  hold.release();
  await waitPanelsReady(p, [1]);
  const loaded = await p.eval(`(() => { const r = document.querySelector('[data-testid="panel-1"] .panel__plot').getBoundingClientRect(); return [r.width, r.height]; })()`);
  t.assert(near(loaded[0], shown.box[0], 1.5), `the plot of the loaded panel is as wide as the plot of the preview: ${loaded} vs ${shown.box}`);
}

export const cases = [
  {
    id: "B500",
    name: "the 3-D chart in both themes: the corners of the cube are the projection of 9.19o for five views, the pixel of a point, no literal colour (4.33m, 9.19o)",
    timeout: 200000,
    async run(t) {
      await create(t, xyzDoc("b500-picture", [
        xyzPanel(1, "Cloud", SQL, OPTIONS(), G(0, 0, 12, 12)),
        xyzPanel(2, "Middle", "SELECT * FROM (SELECT 0 AS a, 0 AS b, 0 AS c UNION ALL SELECT 10, 10, 10 UNION ALL SELECT 5, 5, 5) ORDER BY a", OPTIONS({ point_scale: 20 }), G(12, 0, 12, 12)),
      ]));
      await pictureCase(t, "dark");
      await pictureCase(t, "light");
    },
  },
  {
    id: "B501",
    name: "the pointer: a drag turns the view by 0.4 degrees for each pixel, the ends of the elevation, pointercancel, the wheel and its ends, the page scrolls with the switch off (9.19o)",
    timeout: 200000,
    async run(t) {
      await create(t, xyzDoc("b501-pointer", [xyzPanel(1, "Drag", SQL, OPTIONS(), G(0, 0, 14, 14))]));
      await create(t, xyzDoc("b501-nowheel", [xyzPanel(1, "Scroll", SQL, OPTIONS({ mouse_wheel_zoom: false }), G(0, 0, 24, 40))]));
      await pointerCase(t);
    },
  },

  {
    id: "B502",
    name: "the keyboard and the buttons: the name, the description, each key, Ctrl does nothing, seven buttons of 24 px or more, the ends, the focus ring and the tab order (9.19o)",
    timeout: 200000,
    async run(t) {
      await create(t, xyzDoc("b502-keys", [xyzPanel(1, "Keys", SQL, OPTIONS(), G(0, 0, 14, 14))]));
      await keyboardCase(t);
    },
  },
  {
    id: "B503",
    name: "the card: three rows with the names as text, the nearer of two points on the line of sight, Escape, leave and a drag hide it (9.19o)",
    timeout: 200000,
    async run(t) {
      const M = await model();
      const cam = M.camera({ az: 0, el: -1, dist: 4 }, 600, 400);
      const data = (k) => cam.b.map((c) => Math.round((k * c + 0.5) * 100) / 10);
      const names = [EVIL, "</div><script>alert(1)</script>", "&amp;"];
      const first = `SELECT ${[0, 0, 0].map((v, i) => `${v} AS \`${names[i]}\``).join(", ")}`;
      const others = [[10, 10, 10], data(-0.2), data(0.2)].map((r) => `SELECT ${r.join(", ")}`);
      const union = [first, ...others].join(" UNION ALL ");
      await create(t, xyzDoc("b503-card", [xyzPanel(1, "Card", [`SELECT * FROM (${union})`], OPTIONS({ point_scale: 8 }), G(0, 0, 14, 14))]));
      await cardCase(t);
    },
  },
  {
    id: "B504",
    name: "the data: the exact errors, null, NaN and the infinities are skipped with a note, No data, a time axis in the zone of the dashboard, a flat column, equal names refused (9.19o)",
    timeout: 200000,
    async run(t) {
      const lit = "SELECT * FROM (SELECT 1 AS a, 1 AS b, 1 AS c UNION ALL SELECT NULL, 2, 2 UNION ALL SELECT 3, nan, 3 UNION ALL SELECT 4, 4, inf UNION ALL SELECT 5, 5, 5)";
      await create(t, xyzDoc("b504-data", [
        xyzPanel(1, "Two", "SELECT number AS a, number AS b FROM numbers(5)", OPTIONS(), G(0, 0, 12, 7)),
        xyzPanel(2, "Name", SQL, OPTIONS({ y_field: "nope" }), G(12, 0, 12, 7)),
        xyzPanel(3, "Kind", "SELECT number AS a, number AS b, number AS c, toString(number) AS s FROM numbers(5)", OPTIONS({ z_field: "s" }), G(0, 7, 12, 7)),
        xyzPanel(4, "Skipped", lit, OPTIONS(), G(12, 7, 12, 7)),
        xyzPanel(5, "Empty", "SELECT CAST(NULL AS Nullable(Float64)) AS a, 1 AS b, 1 AS c", OPTIONS(), G(0, 14, 12, 7)),
        xyzPanel(6, "Time", "SELECT toDateTime('2026-01-01 00:00:00', 'UTC') + number * 3600 AS t, number AS v, number * 2 AS w FROM numbers(5)", OPTIONS(), G(12, 14, 12, 7)),
        xyzPanel(7, "Flat", "SELECT number AS a, 7 AS b, number AS c FROM numbers(5)", OPTIONS(), G(0, 21, 12, 7)),
      ]));
      await dataCase(t);
    },
  },
  {
    id: "B505",
    name: "the cap and the time: 20,001 rows give the message and the state data-limit, 20,000 rows draw in 250 ms at the median, a chart at rest draws nothing (9.19o, 4.35)",
    timeout: 300000,
    async run(t) {
      const rows = (n) => `SELECT number AS x, (number * 7) % 101 AS y, (number * 13) % 103 AS z FROM numbers(${n})`;
      await create(t, xyzDoc("b505-cap", [
        xyzPanel(1, "Over", rows(20001), OPTIONS(), G(0, 0, 12, 12)),
        xyzPanel(2, "At", rows(20000), OPTIONS(), G(12, 0, 12, 12)),
        xyzPanel(3, "Ulps", "SELECT toFloat64(number) AS x, if(number % 2 = 0, toFloat64(0.3), toFloat64(0.1) + toFloat64(0.2)) AS y, toFloat64(number) AS z FROM numbers(4)", OPTIONS(), G(0, 12, 8, 8)),
        xyzPanel(4, "Large", "SELECT toFloat64(100000000000000000) + number * 16 AS x, toFloat64(number) AS y, toFloat64(number) AS z FROM numbers(3)", OPTIONS(), G(8, 12, 8, 8)),
        xyzPanel(5, "Overflow", "SELECT [toFloat64(-1e308), 0, toFloat64(1e308)][number + 1] AS x, toFloat64(number) AS y, 3.0 AS z FROM numbers(3)", OPTIONS(), G(16, 12, 8, 8)),
      ]));
      await capCase(t);
    },
  },
  {
    id: "B506",
    name: "the leak case: after the dashboard changes no listener, no frame, no observer and no interval of the chart stays (9.19o, D116)",
    timeout: 200000,
    async run(t) {
      await create(t, xyzDoc("b506-plain", [{ ...xyzPanel(1, "Stat", "SELECT 1 AS v", { reduce: { calc: "last_not_null", fields: null, values: false }, color_mode: "value", graph_mode: "none", text_mode: "auto", orientation: "auto" }, G(0, 0, 8, 4), { defaults: {}, overrides: [] }), type: "stat" }]));
      await create(t, xyzDoc("b506-xyz", [
        { ...xyzPanel(1, "Stat", "SELECT 1 AS v", { reduce: { calc: "last_not_null", fields: null, values: false }, color_mode: "value", graph_mode: "none", text_mode: "auto", orientation: "auto" }, G(0, 0, 8, 4), { defaults: {}, overrides: [] }), type: "stat" },
        xyzPanel(2, "Chart", SQL, OPTIONS(), G(8, 0, 16, 12)),
      ]));
      await leakCase(t);
    },
  },
  {
    id: "B507",
    name: "the form of the type: the groups, the six controls, the fields differ, the scale 1 to 20, the switch, the order of the members (10.3h)",
    timeout: 200000,
    async run(t) {
      await create(t, xyzDoc("b507-form", [xyzPanel(1, "Form", SQL.replace("AS x", "AS x").replace("numbers(200)", "numbers(40)"), OPTIONS(), G(0, 0, 24, 10))]));
      await formCase(t);
    },
  },
  {
    id: "B508",
    name: "the view mode and the text alternative: viewPanel keeps the view, View data has every row and field, the menu (9.19o)",
    timeout: 200000,
    async run(t) {
      await create(t, xyzDoc("b508-view", [xyzPanel(1, "View", "SELECT * FROM (SELECT 1 AS a, 1 AS b, 1 AS c, 'p' AS label UNION ALL SELECT NULL, 2, 2, 'q' UNION ALL SELECT 3, 3, 3, 'r' UNION ALL SELECT 4, 5, 8, 's')", OPTIONS(), G(0, 0, 24, 12))]));
      await viewCase(t);
    },
  },
  {
    id: "B509",
    name: "the preview of a panel that waits: the plot box of the shared family, hidden from assistive technology, in the box of the loaded panel (9.11)",
    timeout: 200000,
    async run(t) {
      await create(t, xyzDoc("b509-preview", [xyzPanel(1, "Wait", SQL, OPTIONS(), G(0, 0, 12, 12))]));
      await previewCase(t);
    },
  },
];
