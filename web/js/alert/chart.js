// The charts of the alert pages (30a.6 to 30a.8): a synthetic time series panel on the panel module of the dashboards (panels/timeseries.js, 9.24),
// the dashed lines of the levels (panels/thresholds.js, 9.16), the regions of the engine, the state strips, the lane of the runs and the common y
// gutter. The page gives the panel what a dashboard gives it (panel_frame.js): a frame (7.16), the field configuration (computeFieldConfig), the
// display names, the range and the zone UTC. No second chart engine (30a.1 rule 1).

import { framesToFields } from "../frame.js";
import { computeFieldConfig } from "../fields.js";
import { baseDisplayNames, displayNames } from "../names.js";
import { QCHART_COUNT, fallbackColor } from "../panels/series.js";
import { render } from "../panels/timeseries.js";
import { clear, el, emptyState } from "../ui.js";
import { durationText, joinedLines, keyText, laneBars, stripSegments, utcText } from "./model.js";

/** The colour of each severity: the dashed line of a level and the dot of the level word (30a.8). */
export const SEV_COLORS = Object.freeze({ info: "blue", warning: "yellow", critical: "red" });
/** The words of the kinds of a strip and of a region (30a.21). */
export const KIND_WORDS = Object.freeze({ ok: "OK", firing: "Firing", error: "Error", silenced: "Silenced", disabled: "Disabled", no_run: "No run yet" });
// The classes of the CSS of a segment: the colours of Disabled and of No run yet are `off` and `none`, as in the key of the workspace.
const SEG_CLASS = Object.freeze({ disabled: "off", no_run: "none" });
const REGION_CLASS = { silenced: "silenced", disabled: "off", no_run: "none" };

/** The colour of the line of series i: the series palette of the panels (9.16). */
export const seriesColor = (i) => fallbackColor(i);

// The chart of a group with a gap for each series (30a.6 rule 4): the lines are drawn from `joinedLines`, not from the null threshold of the panel.
const joined = (spec) => Boolean(spec.lines && spec.series.length && spec.series.every((s) => Number.isFinite(s.gapMs) && s.gapMs > 0));

// The options of a new time series panel (the column "New" of 9.19), with no legend: the key under the chart is the legend of the page.
function panelOptions(spec) {
  const many = spec.series.length > 1;
  return {
    draw: "line", interpolation: spec.mode === "count" ? "step_after" : "linear", line_width: 1, fill_opacity: 0, show_points: spec.lines ? "never" : "auto", point_size: 5,
    span_nulls: false, ...(joined(spec) ? {} : { span_nulls_ms: Math.max(1, Math.round((spec.bucketMs || 0) * 1.5)) }), stacking: "none", y_scale: "linear",
    legend: { show: false, placement: "bottom", mode: "list", values: [] }, tooltip: { mode: many ? "multi" : "single" },
    thresholds_style: spec.mode === "count" ? "off" : "dashed",
  };
}

// The threshold steps of the levels: one dashed line for each value of each level, in the colour of its severity (24.9 rule 7, 30a.8).
function levelThresholds(steps) {
  const lines = [];
  for (const step of steps || []) for (const v of step.values || []) if (Number.isFinite(v)) lines.push({ value: v, color: SEV_COLORS[step.severity] || "red" });
  lines.sort((a, b) => a.value - b.value);
  return { mode: "absolute", steps: [{ value: null, color: "transparent" }, ...lines] };
}

// One frame for all the series: the times of all the points, and a null where a series has no point (7.16).
function frameOf(series) {
  const times = [...new Set(series.flatMap((s) => s.points.map((p) => p[0])))].sort((a, b) => a - b);
  const at = new Map(times.map((t, i) => [t, i]));
  const columns = [{ name: "time", type: "DateTime64(3)", kind: "time" }];
  const values = [times.map((t) => t / 1000)];
  for (const s of series) {
    columns.push({ name: s.name, type: "Float64", kind: "number" });
    const col = new Array(times.length).fill(null);
    for (const [t, v] of s.points) col[at.get(t)] = v;
    values.push(col);
  }
  return { columns, values };
}

/**
 * Draws one chart into `host` (an element of the class `achart`). `spec` has:
 * - `title` (the accessible name), `key` (a unique key for the marks), `range` `{ from, to }`, `bucketMs`, `unit`;
 * - `mode`: "values" (the series of one alert with its levels), "ratio" (relative to limit: the line 1x and the soft maximum 1.2x) or "count";
 * - `series`: `[{ name, points: [[at_ms, value]], width }]`;
 * - `levels`: the steps of the condition for "values", or null;
 * - `regions`: `[{ kind, from, to }]` with the kinds silenced, disabled and no_run;
 * - `marks`: the annotations `{ firing: [{ from, to, text }], error: [...] }` of a group, or null;
 * - `lines`: true for the chart of a group: lines only, no mark for a value (a series with one value has one mark);
 * - `gutter`: the common y gutter in px (`axis_width`), or null; `onZoom(from, to)`.
 * It returns the handle of the panel module (`destroy`).
 */
export function drawPlot(host, spec) {
  clear(host);
  const defaults = { unit: spec.unit || "none" };
  const overrides = [];
  if (spec.mode === "ratio") Object.assign(defaults, { unit: "suffix:×", soft_min: 0, soft_max: 1.2, thresholds: { mode: "absolute", steps: [{ value: null, color: "transparent" }, { value: 1, color: "red" }] } });
  else if (spec.mode === "count") Object.assign(defaults, { unit: "none", soft_min: 0, soft_max: Math.max(1, spec.countMax || 1), decimals: 0 });
  else {
    defaults.thresholds = levelThresholds(spec.levels);
    defaults.soft_min = 0;
    // Each line of a level shows: the soft maximum is 1.2 times the highest value of a level above or outside (30a.8).
    const tops = (spec.levels || []).filter((s) => s.is === "above" || s.is === "outside").flatMap((s) => s.values).filter(Number.isFinite);
    if (tops.length) defaults.soft_max = Math.max(...tops) * 1.2;
  }
  if (Number.isFinite(spec.gutter) && spec.gutter > 0) defaults.axis_width = spec.gutter;
  for (const s of spec.series) if (s.width === 2) overrides.push({ match: { by: "name", value: s.name }, set: { line_width: 2 } });
  // The chart of a group is lines only: no mark for a value, at any zoom. A series with one value has no line, so its value is one mark.
  if (spec.lines && !joined(spec)) for (const s of spec.series) if (s.points.length < 2) overrides.push({ match: { by: "name", value: s.name }, set: { show_points: "always" } });
  let drawn = spec.series;
  if (joined(spec)) {
    // The lines are straight segments. Their ends and the isolated values are the points of series that follow the lines. The palette gives a colour by
    // the place of a series, so hidden series fill the places up to a multiple of its size: a point series then has the colour of its line.
    const parts = joinedLines(spec.series, spec.range);
    const fill = Math.ceil(parts.length / QCHART_COUNT) * QCHART_COUNT - parts.length;
    const hidden = Array.from({ length: fill }, (_, k) => ({ name: `\u200b${k}`, points: [] }));
    drawn = [...parts.map((p, i) => ({ ...spec.series[i], points: p.line })), ...hidden, ...parts.map((p) => ({ name: `${p.name} \u00b7`, points: p.dots }))];
    for (const h of hidden) overrides.push({ match: { by: "name", value: h.name }, set: { hide_from: { legend: true, tooltip: true, viz: true } } });
    for (const p of parts) overrides.push({ match: { by: "name", value: `${p.name} \u00b7` }, set: { draw: "points", show_points: "always", point_size: 5, hide_from: { legend: true, tooltip: true, viz: false } } });
  }
  const fieldsSpec = { defaults, overrides };
  const fields = computeFieldConfig(framesToFields(frameOf(drawn)), fieldsSpec, "timeseries").fields;
  const regions = (spec.regions || []).filter((r) => REGION_CLASS[r.kind]).map((r, i) => ({ id: `r${i}`, x0: r.from, x1: r.to, className: `ar ar--cover ar--${REGION_CLASS[r.kind]}` }));
  const records = [];
  if (spec.marks) {
    const info = getComputedStyle(document.documentElement).getPropertyValue("--info").trim() || "blue";
    const items = (list, title) => list.map((m) => ({ t: m.from, end: m.to, title, text: m.text, tags: [] }));
    records.push({ a: { name: "Firing", color: "red" }, index: 0, items: items(spec.marks.firing || [], "Firing") });
    records.push({ a: { name: "Error", color: info }, index: 1, items: items(spec.marks.error || [], "Error") });
  }
  const panel = { id: 1, type: "timeseries", title: spec.title, options: panelOptions(spec), fields: fieldsSpec };
  return render(host, {
    panel, fields, names: displayNames(fields), baseNames: baseDisplayNames(fields), zone: "utc", syncKey: "hune-alerts", title: spec.title,
    onZoom: (from, to) => spec.onZoom && spec.onZoom(from, to), linkContext: () => spec.range, key: spec.key,
    annotationsOf: () => records, setState() {}, regions,
  });
}

/** The plot box of a drawn chart: `[left, top, width, height]` in px (the attribute `data-plot` of the engine), or null. */
export function plotBox(host) {
  const root = host.querySelector("[data-plot]");
  return root && root.dataset.plot ? root.dataset.plot.split(" ").map(Number) : null;
}

// --- tooltips of a strip and of the lane (30a.20) --------------------------------------------------------------------------------------------

/**
 * Gives an element the tooltips of its parts: `items()` gives `[{ x, w, text }]` with x and w in px from the left edge of the element. The pointer
 * shows the tooltip of the part under it. The element takes the focus: the arrow keys move from one part to the next, and Home and End go to the
 * ends. A tap shows the tooltip and a second tap hides it. Escape hides it. The tooltip is in the accessible name of the element while it shows.
 */
export function partTips(node, items, baseName) {
  const tip = el("div", { class: "atip", role: "status", hidden: true });
  node.append(tip);
  node.tabIndex = 0;
  let at = -1;
  const show = (i, touch = false) => {
    const list = items();
    if (i < 0 || i >= list.length) {
      tip.hidden = true;
      at = -1;
      node.setAttribute("aria-label", baseName());
      return;
    }
    at = i;
    const part = list[i];
    tip.textContent = part.text;
    tip.hidden = false;
    const width = node.clientWidth;
    tip.style.left = `${Math.round(Math.max(0, Math.min(width - tip.offsetWidth, part.x + part.w / 2 - tip.offsetWidth / 2)))}px`;
    node.setAttribute("aria-label", `${baseName()}. ${part.text}`);
    node.dataset.tipAt = String(i);
    if (touch) node.dataset.tipTouch = "1";
  };
  const hit = (x) => {
    const list = items();
    let best = -1;
    let gap = Infinity;
    list.forEach((p, i) => {
      const d = x < p.x ? p.x - x : x > p.x + p.w ? x - p.x - p.w : 0;
      if (d < gap) {
        gap = d;
        best = i;
      }
    });
    return gap <= 4 ? best : -1;
  };
  const xOf = (event) => event.clientX - node.getBoundingClientRect().left;
  node.addEventListener("pointermove", (event) => {
    if (event.pointerType === "mouse") show(hit(xOf(event)));
  });
  node.addEventListener("pointerleave", (event) => {
    if (event.pointerType === "mouse" && document.activeElement !== node) show(-1);
  });
  node.addEventListener("pointerup", (event) => {
    if (event.pointerType === "mouse") return;
    const i = hit(xOf(event));
    show(i === at && node.dataset.tipTouch ? -1 : i, true);
  });
  node.addEventListener("focus", () => show(at >= 0 ? at : items().length - 1));
  node.addEventListener("blur", () => show(-1));
  node.addEventListener("keydown", (event) => {
    const n = items().length;
    if (!n) return;
    const keys = { ArrowRight: at + 1, ArrowLeft: at - 1, Home: 0, End: n - 1 };
    if (event.key === "Escape" && at >= 0) {
      event.stopPropagation();
      show(-1);
    } else if (Object.hasOwn(keys, event.key)) {
      event.preventDefault();
      show(Math.max(0, Math.min(n - 1, keys[event.key])));
    }
  });
  return { hide: () => show(-1) };
}

// --- the state strip (30a.8) -------------------------------------------------------------------------------------------------------------------

/**
 * Draws the strips of one chart into `box` (an element of the class `astrips`): one strip for each row `{ name, spans, color }`, on the time axis
 * of the plot. `range` is `{ from, to }` and `plot` the plot box. The segments go to the attribute `data-spans` of the box (32.16).
 */
export function drawStrips(box, rows, range, plot) {
  if (!plot) {
    clear(box);
    return;
  }
  const width = Math.round(plot[2]);
  const span = range.to - range.from;
  const report = [];
  const drawn = [];
  for (const row of rows) {
    const segs = stripSegments(row.spans, range.from, range.to);
    const parts = segs.map((s) => {
      // Whole pixels: two segments meet on a pixel edge, so no seam shows.
      const x = Math.round(((s.from - range.from) / span) * width);
      const w = Math.round(((s.to - range.from) / span) * width) - x;
      return { ...s, x, w, text: `${KIND_WORDS[s.kind]}, ${utcText(s.from, "mdhm")} to ${utcText(s.to, "mdhm")}` };
    }).filter((p) => p.w > 0);
    drawn.push({ row, parts });
    report.push({ name: row.name, segments: segs.map((s) => ({ kind: s.kind, from: s.from, to: s.to })) });
  }
  box.dataset.spans = JSON.stringify(rows.length === 1 ? report[0].segments : report);
  // A refresh draws the same pixels again most of the time. The strips then stay as they are, so the focus and the tooltip of a bar are not lost (30a.20).
  const sig = JSON.stringify([width, Math.round(plot[0]), drawn.map(({ row, parts }) => [row.name, row.color, parts.map((p) => [p.kind, p.x, p.w, p.text])])]);
  if (box.dataset.sig === sig && box.childElementCount) return;
  box.dataset.sig = sig;
  clear(box);
  box.style.setProperty("--pl", `${Math.round(plot[0])}px`);
  box.style.setProperty("--pw", `${Math.round(plot[2])}px`);
  for (const { row, parts } of drawn) {
    const name = () => `${row.name}: states over the period`;
    const bar = el("div", { class: "astrip__bar", role: "img", "aria-label": name() });
    for (const p of parts) bar.append(el("i", { class: `astrip__seg astrip__seg--${SEG_CLASS[p.kind] || p.kind}`, style: { left: `${p.x}px`, width: `${p.w}px` } }));
    partTips(bar, () => parts, name);
    box.append(el("div", { class: "astrip" }, el("i", { class: "astrip__key", style: { background: row.color || "transparent" } }), bar));
  }
}

// --- the lane of the runs (30a.8) ----------------------------------------------------------------------------------------------------------------

const LANE_H = 26;

/** The text of the tooltip of one bar of the lane (30a.21). */
function barText(bar, slowMs, maxMs) {
  const lines = [];
  if (bar.count === 1) {
    lines.push(`${utcText(bar.from, "hms")} UTC`);
    lines.push(`${durationText(bar.max_ms)} · ${bar.failed ? `failed (${bar.failed_code})` : "decided"}`);
    if (bar.slow) lines.push(`Slow: more than half of ${durationText(maxMs)}.`);
  } else {
    lines.push(`${bar.count} runs, ${utcText(bar.from)} to ${utcText(bar.to)} UTC`);
    lines.push(`longest ${durationText(bar.max_ms)}, median ${durationText(bar.median_ms)}`);
    lines.push(`${bar.failed ? `${bar.failed} failed (${bar.failed_code})` : "decided"} · ${bar.slow} slow`);
  }
  if (bar.last) lines.push("The last run.");
  return lines.join("\n");
}

/**
 * Draws the lane of the runs into `box` (an element of the class `aruns`) from the answer of the runs route, on the axis of the plot. `none` is
 * the text with no run (30a.21). The bars go to the attribute `data-runs` of the box (32.16).
 */
export function drawLane(box, answer, plot, { none = "No run in the period.", maxMs = 0 } = {}) {
  if (!plot) {
    clear(box);
    return;
  }
  const width = Math.round(plot[2]);
  const bars = answer ? laneBars(answer, width) : [];
  box.dataset.runs = JSON.stringify(bars);
  // The same bars again (a refresh with no new run) keep the element, so the focus and the tooltip of the area are not lost (30a.20).
  const sig = JSON.stringify([width, Math.round(plot[0]), maxMs, none, answer && answer.slow_ms, bars]);
  if (box.dataset.sig === sig && box.childElementCount) return;
  box.dataset.sig = sig;
  clear(box);
  box.style.setProperty("--pl", `${Math.round(plot[0])}px`);
  box.style.setProperty("--pw", `${Math.round(plot[2])}px`);
  box.append(el("span", { class: "aruns__k", "aria-hidden": "true", text: "Runs" }));
  if (!bars.length) {
    box.append(el("div", { class: "aruns__none", text: none }));
    return;
  }
  const top = Math.max(...bars.map((b) => b.max_ms), 1);
  const NS = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(NS, "svg");
  svg.setAttribute("class", "aruns__svg");
  svg.setAttribute("width", String(width));
  svg.setAttribute("height", String(LANE_H));
  svg.setAttribute("aria-hidden", "true");
  const rect = (x, y, w, h, cls) => {
    const r = document.createElementNS(NS, "rect");
    for (const [k, v] of Object.entries({ x, y, width: w, height: h })) r.setAttribute(k, String(Math.round(v * 100) / 100));
    if (cls) r.setAttribute("class", cls);
    svg.append(r);
  };
  for (const b of bars) {
    const h = Math.max(2, Math.round((b.max_ms / top) * (LANE_H - 6)));
    const y = LANE_H - h;
    rect(b.x, y, b.w, h, [b.failed ? "inc" : b.slow ? "slow" : "", b.last ? "now" : ""].filter(Boolean).join(" "));
    if (b.slow && !b.failed) rect(b.x, y - 2, b.w, 1, "cap");
    if (b.failed) {
      const dot = document.createElementNS(NS, "circle");
      dot.setAttribute("cx", String(b.x + b.w / 2));
      dot.setAttribute("cy", String(Math.max(2, y - 3)));
      dot.setAttribute("r", "1.5");
      svg.append(dot);
    }
  }
  const total = bars.reduce((n, b) => n + b.count, 0);
  const name = () => `${total} runs in the period: the height is the duration`;
  const area = el("div", { class: "aruns__area", role: "img", "aria-label": name() }, svg);
  partTips(area, () => bars.map((b) => ({ x: b.x, w: b.w, text: barText(b, answer.slow_ms, maxMs) })), name);
  box.append(area);
}

// --- a chart with its strips and its lane, the lazy draw and the common y gutter (30a.20) --------------------------------------------------

/**
 * A set of charts of one page. A chart draws when its box comes within one window height. The charts in view share one y gutter, the widest
 * tick label (`axis_width`, 9.24): a chart whose natural gutter is wider than the common one makes the others draw again.
 */
export function createChartSet() {
  const charts = new Set();
  let common = 0;
  let pending = 0;
  const observer = typeof IntersectionObserver === "function"
    ? new IntersectionObserver((entries) => {
      for (const entry of entries) {
        const chart = [...charts].find((c) => c.el === entry.target);
        if (chart) chart.setVisible(entry.isIntersecting);
      }
    }, { rootMargin: "100% 0px" })
    : null;
  const settle = () => {
    if (pending) return;
    pending = requestAnimationFrame(() => {
      pending = 0;
      common = Math.max(0, ...[...charts].filter((c) => c.drawn()).map((c) => c.natural));
      for (const c of charts) if (c.drawn() && c.gutter !== common) c.draw();
    });
  };
  return {
    gutter: () => common,
    settle,
    add(chart) {
      charts.add(chart);
      if (observer) observer.observe(chart.el);
      else chart.setVisible(true);
    },
    remove(chart) {
      charts.delete(chart);
      if (observer) observer.unobserve(chart.el);
    },
    redrawAll() {
      for (const c of charts) if (c.drawn()) c.draw();
    },
    destroy() {
      if (observer) observer.disconnect();
      if (pending) cancelAnimationFrame(pending);
      for (const c of charts) c.destroy();
      charts.clear();
    },
  };
}

/**
 * One chart of the page: the box `el` with the plot, the strips and the lane. `testid` names the box (32.16). `load(signal)` reads the data and
 * gives the spec of drawPlot with `strips` (`[{ name, spans, color }]`) and `runs` (the answer of the runs route, or null); it runs when the
 * chart comes in view, and again at `reload()`. `empty(spec)` gives an empty-state node in place of the plot, or null.
 * The workspace gives three key nodes (30a.8): `side` at the left of the plot, `under` between the strips and the lane, and `marks` under the lane.
 * The box keeps `--pl` and `--pw` of the plot, so the two rows have the offset of the strips.
 */
export function createChart(set, { testid, cls = "", load, lane = false, onOpen = null, side = null, under = null, marks = null }) {
  const host = el("div", { class: "achart panel__plot" });
  const strips = el("div", { class: "astrips" });
  const runs = lane ? el("div", { class: "aruns", dataset: { testid: "alert-runs" } }) : null;
  const box = el("div", { class: `achart-box ${side ? "achart-box--side " : ""}${cls}`.trim(), dataset: { testid } }, side, host, strips, under, runs, marks);
  if (onOpen) host.addEventListener("click", (event) => {
    if (event.detail > 0 && !host.dataset.dragged) onOpen(event);
  });
  let spec = null;
  let handle = null;
  let visible = false;
  let draws = 0;
  let token = 0;
  let controller = null;
  let watch = null;
  const chart = {
    el: box,
    host,
    natural: 0,
    gutter: 0,
    drawn: () => handle !== null,
    setVisible(on) {
      visible = on;
      if (on && spec === null && !controller) chart.reload();
    },
    async reload() {
      const mine = ++token;
      if (controller) controller.abort();
      controller = new AbortController();
      try {
        const next = await load(controller.signal);
        if (mine !== token) return;
        spec = next;
        // New data can have new tick labels: the chart measures its natural gutter again.
        chart.natural = 0;
        chart.draw();
      } catch (error) {
        if (mine === token && !(error && (error.name === "AbortError" || error.code === "aborted"))) {
          // A read that fails, also after the one retry of a `503 server_busy`: the chart shows the error, as a panel does (30a.21).
          spec = { error, errorNode: el("div", { class: "panel__overlay", dataset: { kind: "error" } },
            emptyState({ icon: "error", title: `The request failed: ${(error && error.code) || "network_error"}.`, inline: true })) };
          chart.draw();
        }
      } finally {
        if (mine === token) controller = null;
      }
    },
    draw() {
      if (!spec || !box.isConnected) return;
      if (handle) handle.destroy();
      handle = null;
      if (watch) watch.disconnect();
      clear(host);
      const empty = spec.empty || (spec.error ? spec.errorNode : null);
      box.classList.toggle("achart-box--empty", Boolean(empty));
      if (empty) {
        host.append(empty);
        clear(strips);
        if (runs) clear(runs);
        box.dataset.chart = JSON.stringify({ draws, empty: true });
        return;
      }
      // The first draw has the natural gutter of the chart; the next ones have the common gutter of the set.
      const measured = chart.natural > 0;
      const common = measured ? set.gutter() : 0;
      chart.gutter = common;
      handle = drawPlot(host, { ...spec, gutter: common > 0 ? common : null });
      draws += 1;
      const place = () => {
        const plot = plotBox(host);
        if (!plot) return;
        if (!measured) chart.natural = Math.round(plot[0]);
        box.style.setProperty("--pl", `${Math.round(plot[0])}px`);
        box.style.setProperty("--pw", `${Math.round(plot[2])}px`);
        // A draw replaces the bar of the strip and the area of the lane, so a refresh must give the focus back to the new element (30a.20).
        const active = document.activeElement;
        const held = strips.contains(active) ? [strips, ".astrip__bar"] : runs && runs.contains(active) ? [runs, ".aruns__area"] : null;
        drawStrips(strips, spec.strips || [], spec.range, plot);
        if (runs) drawLane(runs, spec.runs, plot, spec.laneText || {});
        if (held) {
          const again = held[0].querySelector(held[1]);
          if (again) again.focus();
        }
      };
      place();
      // The engine draws again at a resize: the strips and the lane follow its plot box.
      const root = host.querySelector("[data-plot]");
      if (root && typeof MutationObserver === "function") {
        let last = root.dataset.plot;
        watch = new MutationObserver(() => {
          if (root.dataset.plot !== last) {
            last = root.dataset.plot;
            place();
          }
        });
        watch.observe(root, { attributes: true, attributeFilter: ["data-plot"] });
      }
      box.dataset.chart = JSON.stringify({
        draws, mode: spec.mode,
        series: spec.series.map((s) => ({ key: s.key, name: s.name, width: s.width || 1 })),
        levels: spec.mode === "ratio" ? [{ severity: "critical", value: 1, dashed: true }] : (spec.levels || []).flatMap((st) => st.values.map((v) => ({ severity: st.severity, value: v, dashed: true }))),
        regions: (spec.regions || []).map((r) => ({ kind: r.kind, from: r.from, to: r.to })),
        ...(spec.mode === "ratio" ? { ratios: spec.series.map((s) => ({ key: s.key, points: s.points })) } : {}),
      });
      set.settle();
    },
    destroy() {
      token += 1;
      if (controller) controller.abort();
      if (watch) watch.disconnect();
      if (handle) handle.destroy();
      handle = null;
      set.remove(chart);
    },
  };
  set.add(chart);
  return chart;
}

/** The key of a drawn series under a chart: the colour of its line and its text (30a.8). */
export function seriesKey(key, i, breach = null) {
  return el("span", { class: "chartCore__legendItem" }, el("i", { class: "lg", style: { background: seriesColor(i) } }), el("span", { text: keyText(key) }),
    breach ? el("span", { class: "lg-breach", text: ` in breach, ${breach}` }) : null);
}
