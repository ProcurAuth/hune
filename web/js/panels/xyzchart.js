// The 3-D chart panel (9.19o, 4.33m): the rows of one frame as points in a cube. Hune code projects the points with a perspective camera and draws
// them on one canvas of Hune, with no library and no WebGL. A drag turns the cube, the wheel and the buttons zoom, and the keys do the same work.
//
// Rules of the module: each text of the data goes in with textContent or fillText only. The panel draws on requestAnimationFrame, one draw at most
// for each frame, and only after a change. `destroy()` removes each listener, the observer and the frame that waits, and it releases the pointer.
import { makeDisplay } from "../display.js";
import { el, emptyState, uniqueId } from "../ui.js";
import { maxRows } from "../queries.js";
import {
  ACTIONS, MAX_XYZ_POINTS, START_VIEW, ViewTable, camera, corners, dragged, farWalls, hasEffect, keyAction, labelEdges, limitMessage, pick,
  pickFields, project, projectPoints, readPoints, skipNote, ticks, unit, wheeled, EDGES, MIN_DEPTH,
} from "../xyz_model.js";
import { canvasColor, chartColor, isDarkTheme } from "./common.js";
import { lastFinite } from "./series.js";

// The view of each chart, by the dashboard and the key of the panel: a new draw of the panel (a refresh, a new result) keeps it (9.19o, section 2).
const views = new ViewTable();
// The buttons of the toolbar, in the order of the tab: the name, the label and the glyph.
const BUTTONS = [
  ["left", "Rotate left", "←"],
  ["right", "Rotate right", "→"],
  ["up", "Rotate up", "↑"],
  ["down", "Rotate down", "↓"],
  ["in", "Zoom in", "+"],
  ["out", "Zoom out", "−"],
  ["reset", "Reset view", "↺"],
];
const FILL_ALPHA = 0.5;
const OUTLINE_ALPHA = 0.85;
const TICK_GAP = 6;
const TITLE_GAP = 22;
const CARD_OFFSET = 10;

// The canvas gives a colour as `#rrggbb` or `rgba(r, g, b, a)`: this makes the colour with the alpha `a`.
function withAlpha(g, css, a) {
  g.fillStyle = "#000000";
  g.fillStyle = css;
  const text = g.fillStyle;
  if (text.startsWith("#") && text.length === 7) {
    return `rgba(${parseInt(text.slice(1, 3), 16)}, ${parseInt(text.slice(3, 5), 16)}, ${parseInt(text.slice(5, 7), 16)}, ${a})`;
  }
  const m = /^rgba?\(([^)]*)\)$/.exec(text);
  const parts = m ? m[1].split(",").map((s) => Number.parseFloat(s)) : [136, 136, 136];
  return `rgba(${parts[0]}, ${parts[1]}, ${parts[2]}, ${a})`;
}

// Draws a panel of type `xyzchart` in `host` (9.19o). An error of the data goes to the frame as an exception. The cap of the points gives the
// state `data-limit` and a message, with no picture. The return value is the handle of the frame: `destroy` and `note` (the skipped rows).
export function render(host, ctx) {
  const { panel, fields, names, zone } = ctx;
  const o = panel.options;
  const id = panel.id;
  const root = el("div", { class: "xyz", dataset: { testid: `xyzchart-${id}` } });
  host.append(root);
  const rows = maxRows(fields);
  if (rows > MAX_XYZ_POINTS) {
    root.append(el("p", { class: "panel-limit", role: "note", text: limitMessage(rows), dataset: { testid: `xyzchart-${id}-note` } }));
    host.dataset.xyzchart = JSON.stringify({ points: 0, skipped: 0, limit: rows });
    return { state: "data-limit", destroy: () => root.remove() };
  }
  const picked = pickFields(fields, names, o);
  if (picked.error) throw new Error(picked.error);
  const axes = [picked.x, picked.y, picked.z];
  const pos = readPoints(fields[axes[0]], fields[axes[1]], fields[axes[2]], rows);
  if (!pos.n) {
    root.append(emptyState({ icon: null, title: "No data", inline: true }));
    return { state: "empty", destroy: () => root.remove() };
  }
  const note = pos.bad ? skipNote(pos.bad) : "";
  const title = (ctx.title ?? panel.title) || "Untitled";

  // --- the elements -------------------------------------------------------------------------------------------------------------
  const canvas = el("canvas", {
    class: "xyz__canvas", tabIndex: 0, role: "img",
    "aria-label": `${title}, 3-D chart with ${pos.n.toLocaleString("en-US")} ${pos.n === 1 ? "point" : "points"}`,
  });
  const descId = uniqueId("xyzchart-desc");
  canvas.setAttribute("aria-describedby", descId);
  const desc = el("p", { class: "visually-hidden", id: descId, dataset: { testid: `xyzchart-${id}-desc` } });
  const card = el("div", { class: "xyz__card", role: "tooltip", hidden: true, dataset: { testid: `xyzchart-${id}-tip` } });
  const skipEl = el("p", { class: "xyz__note", role: "note", hidden: !note, text: note, dataset: { testid: `xyzchart-${id}-skip` } });
  const buttons = new Map();
  const bar = el("div", { class: "xyz__bar", role: "toolbar", "aria-label": "View controls", dataset: { testid: `xyzchart-${id}-controls` } });
  for (const [action, label, glyph] of BUTTONS) {
    const b = el("button", { class: "xyz__btn", type: "button", "aria-label": label, title: label, text: glyph, dataset: { testid: `xyzchart-${id}-${action}` } });
    buttons.set(action, b);
    bar.append(b);
  }
  root.append(canvas, bar, el("div", { class: "xyz__notes" }, skipEl), card, desc);

  // --- the data -----------------------------------------------------------------------------------------------------------------
  const displays = axes.map((a, i) => makeDisplay(fields[a], { zone, seriesIndex: i }));
  const text = (axis, value) => displays[axis].valueDisplay(value).text;
  const axisTicks = [0, 1, 2].map((a) => ticks(pos.lo[a], pos.hi[a], fields[axes[a]].kind === "time"));
  // The colour of the points is the colour of the y field (9.16): the index among the fields of the kinds number and number_text.
  const yField = fields[axes[1]];
  const colourIndex = fields.slice(0, axes[1]).filter((f) => f.kind === "number" || f.kind === "number_text").length;
  const shared = { min: pos.lo[1], max: pos.hi[1] };
  const yLast = lastFinite(pos.y);
  const colourOf = chartColor(yField, yLast, { index: colourIndex, shared });
  let pointColour = colourOf.color;

  // --- the view and the draw ----------------------------------------------------------------------------------------------------
  const vkey = `${typeof ctx.linkContext === "function" ? ctx.linkContext().dashboardUid : ""}|${ctx.key ?? id}`;
  let view = views.get(vkey) || { ...START_VIEW };
  let destroyed = false;
  let frame = 0;
  let draws = 0;
  let lastMs = 0;
  let proj = null;
  let projKey = "";
  let shown = -1;
  let drawn = 0;
  let boxW = 0;
  let boxH = 0;
  const colourCache = new Map();
  const cssColour = (css) => {
    if (!colourCache.has(css)) colourCache.set(css, canvasColor(root, css));
    return colourCache.get(css);
  };
  const size = () => {
    const b = root.getBoundingClientRect();
    return { w: b.width, h: b.height };
  };
  function schedule() {
    if (destroyed || frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      draw();
    });
  }
  function setView(next) {
    view = next;
    views.set(vkey, view);
    shown = -1;
    card.hidden = true;
    schedule();
  }
  // A point of the cube at the place `t` (-0.5 to 0.5) of an edge (`a` to `b`, scene points).
  const along = (a, b, t) => [0, 1, 2].map((k) => a[k] + (b[k] - a[k]) * (t + 0.5));

  function lineSet(g, cam, segments) {
    g.beginPath();
    for (const [p, q] of segments) {
      const a = project(cam, ...p);
      const b = project(cam, ...q);
      if (a.zc < MIN_DEPTH || b.zc < MIN_DEPTH) continue;
      g.moveTo(a.sx, a.sy);
      g.lineTo(b.sx, b.sy);
    }
    g.stroke();
  }

  // The grid lines of the three far walls: on the wall of an axis, a line at each tick of each of the two other axes.
  function walls(g, cam) {
    const far = farWalls(cam);
    const segments = [];
    for (let a = 0; a < 3; a++) {
      const [b, c] = [0, 1, 2].filter((k) => k !== a);
      const at = (fixed, tick, free, end) => {
        const p = [0, 0, 0];
        p[a] = far[a];
        p[fixed] = tick;
        p[free] = end;
        return p;
      };
      for (const v of axisTicks[b]) segments.push([at(b, unit(v, pos.lo[b], pos.hi[b]), c, -0.5), at(b, unit(v, pos.lo[b], pos.hi[b]), c, 0.5)]);
      for (const v of axisTicks[c]) segments.push([at(c, unit(v, pos.lo[c], pos.hi[c]), b, -0.5), at(c, unit(v, pos.lo[c], pos.hi[c]), b, 0.5)]);
    }
    g.lineWidth = 1;
    g.strokeStyle = cssColour("var(--grid-line)");
    lineSet(g, cam, segments);
  }

  function edges(g, cam) {
    const c = corners(cam);
    g.lineWidth = 1;
    g.strokeStyle = cssColour("var(--border-strong)");
    g.beginPath();
    for (const [i, j] of EDGES) {
      g.moveTo(c[i][0], c[i][1]);
      g.lineTo(c[j][0], c[j][1]);
    }
    g.stroke();
  }

  // The tick labels and the titles of the axes (9.19o, section 3). A label that overlaps an earlier label of its axis does not show.
  function labels(g, cam, tickHook) {
    const family = getComputedStyle(root).fontFamily || "sans-serif";
    g.fillStyle = cssColour("var(--muted)");
    const edgesOf = labelEdges(cam);
    const mark = (x, y, dx, dy) => {
      const len = Math.hypot(dx, dy) || 1;
      return { x: x + (dx / len) * TICK_GAP, y: y + (dy / len) * TICK_GAP, ux: dx / len, uy: dy / len };
    };
    const place = (g2, str, px, py, ux, uy, gap) => {
      const x = px + ux * gap;
      const y = py + uy * gap;
      g2.textAlign = ux > 0.3 ? "left" : ux < -0.3 ? "right" : "center";
      g2.textBaseline = uy > 0.3 ? "top" : uy < -0.3 ? "bottom" : "middle";
      const w = g2.measureText(str).width;
      const h = 12;
      const left = g2.textAlign === "left" ? x : g2.textAlign === "right" ? x - w : x - w / 2;
      const top = g2.textBaseline === "top" ? y : g2.textBaseline === "bottom" ? y - h : y - h / 2;
      return { x, y, left, top, w, h };
    };
    for (let a = 0; a < 3; a++) {
      const [pa, pb] = edgesOf[a];
      const rects = [];
      g.font = `400 11px ${family}`;
      tickHook[a] = [];
      for (const v of axisTicks[a]) {
        const p = project(cam, ...along(pa, pb, unit(v, pos.lo[a], pos.hi[a])));
        tickHook[a].push([v, Math.round(p.sx * 100) / 100, Math.round(p.sy * 100) / 100]);
        const m = mark(p.sx, p.sy, p.sx - cam.cx, p.sy - cam.cy);
        const str = text(a, v);
        const r = place(g, str, p.sx, p.sy, m.ux, m.uy, TICK_GAP);
        if (rects.some((q) => r.left < q.left + q.w && q.left < r.left + r.w && r.top < q.top + q.h && q.top < r.top + r.h)) continue;
        rects.push(r);
        g.fillText(str, r.x, r.y);
      }
      const mid = project(cam, ...along(pa, pb, 0));
      const m = mark(mid.sx, mid.sy, mid.sx - cam.cx, mid.sy - cam.cy);
      g.font = `500 12px ${family}`;
      const t = place(g, names[axes[a]], mid.sx, mid.sy, m.ux, m.uy, TITLE_GAP);
      g.fillText(names[axes[a]], t.x, t.y);
    }
  }

  function draw() {
    if (destroyed) return;
    const t0 = performance.now();
    const { w, h } = size();
    if (!w || !h) return;
    boxW = w;
    boxH = h;
    const dpr = window.devicePixelRatio || 1;
    const bw = Math.round(w * dpr);
    const bh = Math.round(h * dpr);
    if (canvas.width !== bw || canvas.height !== bh) {
      canvas.width = bw;
      canvas.height = bh;
    }
    const g = canvas.getContext("2d");
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, h);
    const cam = camera(view, w, h);
    const key = `${view.az}|${view.el}|${view.dist}|${w}|${h}`;
    if (key !== projKey) {
      proj = projectPoints(cam, pos, o.point_scale);
      projKey = key;
    }
    walls(g, cam);
    edges(g, cam);
    // The points, from the far to the near: a disc with a fill and an outline of the colour of the y field.
    const fill = withAlpha(g, cssColour(pointColour), FILL_ALPHA);
    const line = withAlpha(g, cssColour(pointColour), OUTLINE_ALPHA);
    g.fillStyle = fill;
    g.strokeStyle = line;
    g.lineWidth = 1;
    const { order, sx, sy, r } = proj;
    for (let j = 0; j < order.length; j++) {
      const i = order[j];
      g.beginPath();
      g.arc(sx[i], sy[i], r[i], 0, Math.PI * 2);
      g.fill();
      g.stroke();
    }
    drawn = order.length;
    if (shown >= 0 && proj.zc[shown] >= MIN_DEPTH) {
      g.strokeStyle = cssColour("var(--text)");
      g.lineWidth = 2;
      g.beginPath();
      g.arc(sx[shown], sy[shown], r[shown] + 2, 0, Math.PI * 2);
      g.stroke();
    }
    const tickHook = [];
    labels(g, cam, tickHook);
    for (const [action, b] of buttons) {
      if (action !== "reset" && !hasEffect(action, view)) b.setAttribute("aria-disabled", "true");
      else b.removeAttribute("aria-disabled");
    }
    draws += 1;
    lastMs = performance.now() - t0;
    describe();
    hook(cam, tickHook);
  }

  function describe() {
    const part = (a, label) => `${label}: ${names[axes[a]]}, ${text(a, pos.lo[a])} to ${text(a, pos.hi[a])}.`;
    desc.textContent = `${part(0, "x")} ${part(1, "y")} ${part(2, "z")} View: azimuth ${Math.round(view.az)} degrees, elevation ${Math.round(view.el)} degrees.`;
  }

  // The hook of 9.29: written after each draw.
  function hook(cam, tickHook) {
    const round = (v) => Math.round(v * 100) / 100;
    host.dataset.xyzchart = JSON.stringify({
      points: pos.n, skipped: pos.bad, drawn,
      view: { az: round(view.az), el: round(view.el), dist: round(view.dist) },
      box: [0, 0, round(boxW), round(boxH)],
      corners: corners(cam).map(([x, y]) => [round(x), round(y)]),
      ticks: tickHook,
      order: Array.from(proj.order.subarray(0, 20), (i) => pos.row[i]),
      draws,
      ms: Math.round(lastMs * 100) / 100,
    });
  }

  // --- the card -----------------------------------------------------------------------------------------------------------------
  function showCard(i, px, py) {
    if (i !== shown) {
      shown = i;
      card.replaceChildren();
      if (i < 0) card.hidden = true;
      else {
        const row = pos.row[i];
        [0, 1, 2].forEach((a) => {
          card.append(el("div", { class: "xyz__row" }, el("span", { class: "xyz__name", text: names[axes[a]] }), el("span", { class: "xyz__value", text: displays[a](row).text })));
        });
        card.hidden = false;
      }
      schedule();
    }
    if (i < 0) return;
    const cw = card.offsetWidth || 0;
    const ch = card.offsetHeight || 0;
    const x = px + CARD_OFFSET + cw > boxW ? Math.max(0, px - CARD_OFFSET - cw) : px + CARD_OFFSET;
    const y = py + CARD_OFFSET + ch > boxH ? Math.max(0, py - CARD_OFFSET - ch) : py + CARD_OFFSET;
    card.style.left = `${Math.round(x)}px`;
    card.style.top = `${Math.round(y)}px`;
  }
  const local = (ev) => {
    const b = canvas.getBoundingClientRect();
    return [ev.clientX - b.left, ev.clientY - b.top];
  };

  // --- the pointer, the keys and the buttons -------------------------------------------------------------------------------------
  let drag = null;
  const endDrag = (ev) => {
    if (!drag) return;
    const id2 = drag.id;
    drag = null;
    if (ev && ev.type !== "lostpointercapture" && canvas.hasPointerCapture && canvas.hasPointerCapture(id2)) canvas.releasePointerCapture(id2);
  };
  const onDown = (ev) => {
    if (ev.button !== 0 || drag) return;
    drag = { x: ev.clientX, y: ev.clientY, view, id: ev.pointerId };
    canvas.setPointerCapture(ev.pointerId);
    showCard(-1);
  };
  const onMove = (ev) => {
    if (drag) {
      setView(dragged(drag.view, ev.clientX - drag.x, ev.clientY - drag.y));
      return;
    }
    if (!proj) return;
    const [px, py] = local(ev);
    showCard(pick(proj, px, py), px, py);
  };
  const onLeave = () => {
    if (!drag) showCard(-1);
  };
  const onWheel = (ev) => {
    ev.preventDefault();
    setView(wheeled(view, ev.deltaY));
  };
  const onKey = (ev) => {
    if (ev.ctrlKey || ev.altKey || ev.metaKey) return;
    if (ev.key === "Escape") {
      showCard(-1);
      ev.preventDefault();
      return;
    }
    const action = keyAction(ev.key);
    if (!action) return;
    setView(ACTIONS[action](view));
    ev.preventDefault();
  };
  // A button that is off keeps the focus: it has `aria-disabled`, and its click does nothing.
  const clicks = [...buttons].map(([action, b]) => [b, () => { if (b.getAttribute("aria-disabled") !== "true") setView(ACTIONS[action](view)); }]);
  canvas.addEventListener("pointerdown", onDown);
  canvas.addEventListener("pointermove", onMove);
  canvas.addEventListener("pointerup", endDrag);
  canvas.addEventListener("pointercancel", endDrag);
  canvas.addEventListener("lostpointercapture", endDrag);
  canvas.addEventListener("pointerleave", onLeave);
  canvas.addEventListener("keydown", onKey);
  if (o.mouse_wheel_zoom) canvas.addEventListener("wheel", onWheel, { passive: false });
  for (const [b, fn] of clicks) b.addEventListener("click", fn);

  // --- the size, the theme and the return to the page ----------------------------------------------------------------------------
  const observer = new ResizeObserver(schedule);
  observer.observe(root);
  const onTheme = () => {
    colourCache.clear();
    if (typeof colourOf.colorFor === "function") pointColour = colourOf.colorFor(isDarkTheme());
    schedule();
  };
  document.addEventListener("hune-theme", onTheme);
  const onShown = () => schedule(); // 10.2a, rule 17: a chart that returns to the page draws in this task
  document.addEventListener("hune-shown", onShown);
  draw();
  return {
    note,
    destroy() {
      destroyed = true;
      if (frame) cancelAnimationFrame(frame);
      frame = 0;
      if (drag && canvas.hasPointerCapture && canvas.hasPointerCapture(drag.id)) canvas.releasePointerCapture(drag.id);
      drag = null;
      observer.disconnect();
      document.removeEventListener("hune-theme", onTheme);
      document.removeEventListener("hune-shown", onShown);
      canvas.removeEventListener("pointerdown", onDown);
      canvas.removeEventListener("pointermove", onMove);
      canvas.removeEventListener("pointerup", endDrag);
      canvas.removeEventListener("pointercancel", endDrag);
      canvas.removeEventListener("lostpointercapture", endDrag);
      canvas.removeEventListener("pointerleave", onLeave);
      canvas.removeEventListener("keydown", onKey);
      if (o.mouse_wheel_zoom) canvas.removeEventListener("wheel", onWheel);
      for (const [b, fn] of clicks) b.removeEventListener("click", fn);
      root.remove();
    },
  };
}
