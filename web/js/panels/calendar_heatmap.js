// The calendar heatmap panel (9.19n, 4.33l): one cell for each day of a range. One canvas of the size of the body draws the visible weeks of a
// scroll region. The page adds the legend, the card, the keys and the text alternative. The maths are in calendar_model.js, and the colour scale is
// the one of the heatmap (heat_model.js). A text of the data goes in with textContent or fillText only.
import {
  buildDays, colourDays, columnX, dayAt, describe, gridOf, keyAtDay, labelRows, layoutOf, monthLabels, moveDay, rowY, swatchCount, swatchIndex, visibleColumns, weekdayNames,
} from "../calendar_model.js";
import { heatPalette } from "../heat_model.js";
import { parseCss } from "../colors.js";
import { makeDisplay } from "../display.js";
import { buildLink } from "../links.js";
import { closeMenu, el, emptyState, openMenu, uniqueId } from "../ui.js";
import { dayText } from "../time_calendar.js";
import { zoneClock } from "../zone.js";
import { isDarkTheme } from "./common.js";

// The test hook (9.29) keeps 2,000 value days at most, then it sets `cut`.
const REPORT_DAYS = 2000;
// The scroll offset of each calendar, by the dashboard and the key of the panel: a new draw with the same first day and size keeps it (9.19n, section 8).
// A document has 200 panels at most, so the table has 200 entries at most.
const KEPT = new Map();
const KEPT_MAX = 200;

// The time range of the grid: the range of the page (the same rule as the heatmap), else nothing (the grid then covers the data).
function rangeOf(ctx) {
  const r = typeof ctx.linkContext === "function" ? ctx.linkContext() : null;
  return r && Number.isFinite(r.from) && Number.isFinite(r.to) && r.to > r.from ? { from: r.from, to: r.to } : { from: NaN, to: NaN };
}

// Draws a panel of type `calendar_heatmap` in `host` (9.19n). `ctx` gives the panel, the fields, the names, the zone and the range.
// An error of the model goes to the frame as an exception. A cap gives the state `data-limit` and a message, with no picture.
// The return value is the handle of the frame: `destroy`.
export function render(host, ctx) {
  const { panel, fields, names, zone } = ctx;
  const o = panel.options;
  const id = panel.id;
  const clock = zoneClock(zone);
  const m = buildDays({ fields, options: o, range: rangeOf(ctx), clock });
  if (m.error) throw new Error(m.error);
  const root = el("div", { class: "cal", dataset: { testid: `calendar-${id}` } });
  host.append(root);
  if (m.limit) {
    root.append(el("p", { class: "panel-limit", role: "note", text: m.limit, dataset: { testid: `calendar-${id}-note` } }));
    return { state: "data-limit", destroy: () => root.remove() };
  }
  if (m.empty) {
    root.append(emptyState({ icon: null, title: "No data", inline: true }));
    return { state: "empty", destroy: () => root.remove() };
  }
  const c = colourDays(m, o);
  const grid = gridOf(m, o.week_start);
  const vf = fields[m.valueIndex];
  const display = makeDisplay(vf, { zone });
  const fmt = (v) => display.valueDisplay(v).text;
  const valueName = names[m.valueIndex];
  const noValue = vf.config && vf.config.no_value !== null && vf.config.no_value !== undefined ? vf.config.no_value : "No data";
  const monthNames = o.show_month_labels ? monthLabels(m, grid) : [];
  const weekNames = weekdayNames(o.week_start);
  const links = (vf.config && vf.config.links) || [];

  // --- the elements ------------------------------------------------------------------------------------------------------------
  const descId = uniqueId("calendar-desc");
  const canvas = el("canvas", { class: "cal__canvas" });
  const plot = el("div", { class: "cal__plot" }, canvas);
  const scroller = el("div", {
    class: "cal__scroll", tabIndex: 0, role: "img", "aria-label": `${(ctx.title ?? panel.title) || "Untitled"}, calendar heatmap`, "aria-describedby": descId,
  }, plot);
  const legend = el("div", { class: "cal__legend", hidden: !(o.show_legend && c.count > 0), dataset: { testid: `calendar-${id}-legend` } });
  const card = el("div", { class: "cal__card", role: "tooltip", hidden: true, dataset: { testid: `calendar-${id}-tip` } });
  const anchor = el("div", { class: "cal__anchor", "aria-hidden": "true" });
  const desc = el("p", { class: "visually-hidden", id: descId, text: describe(m, c, fmt), dataset: { testid: `calendar-${id}-desc` } });
  // A polite live region gives the active day and its value after a key (9.19n, section 6, rule 7).
  const live = el("p", { class: "visually-hidden", "aria-live": "polite", dataset: { testid: `calendar-${id}-live` } });
  root.append(scroller, legend, card, anchor, desc, live);

  // --- the colours -------------------------------------------------------------------------------------------------------------
  let palette = heatPalette(o.color, isDarkTheme());
  let styles = null; // the colours and the font that the theme gives
  const readStyles = () => {
    const cs = getComputedStyle(root);
    const text = parseCss(cs.getPropertyValue("--text").trim()) || { r: 204, g: 204, b: 220 };
    styles = {
      empty: cs.getPropertyValue("--surface-page").trim() || "#888",
      label: `rgba(${text.r}, ${text.g}, ${text.b}, 0.61)`,
      ring: `rgb(${text.r}, ${text.g}, ${text.b})`,
      focus: cs.getPropertyValue("--focus-ring-color").trim() || "#3b82f6",
      family: cs.fontFamily || "sans-serif",
    };
  };
  const fillOf = (d) => (c.level[d] < 0 ? styles.empty : palette[c.level[d]]);

  // The legend (9.19n, section 4, rule 4): "Less", the swatches, "More" and the text of the highest value.
  const paintLegend = () => {
    legend.replaceChildren();
    if (legend.hidden) return;
    const n = swatchCount(o.color.steps);
    legend.append(el("span", { text: "Less" }));
    for (let i = 0; i < n; i++) {
      const s = el("i", { class: "cal__swatch" });
      s.style.background = palette[swatchIndex(i, n, o.color.steps)];
      legend.append(s);
    }
    legend.append(el("span", { text: "More" }));
    if (c.max > 0) legend.append(el("span", { class: "cal__max", text: `Max: ${fmt(c.max)}` }));
  };

  // --- the size and the drawing ------------------------------------------------------------------------------------------------
  const vkey = `${typeof ctx.linkContext === "function" ? ctx.linkContext().dashboardUid : ""}|${ctx.key ?? id}`;
  let lay = null;
  let hover = -1;
  let active = -1;
  let destroyed = false;
  let frame = 0;
  let lastSig = "";
  let fitFrame = 0;
  const draw = () => {
    frame = 0;
    if (destroyed || !lay || !styles) return;
    const w = root.clientWidth;
    const dpr = window.devicePixelRatio || 1;
    const scroll = scroller.scrollLeft;
    const wpx = Math.round(w * dpr);
    const hpx = Math.round(lay.plotH * dpr);
    if (canvas.width !== wpx) canvas.width = wpx;
    if (canvas.height !== hpx) canvas.height = hpx;
    const g = canvas.getContext("2d");
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, lay.plotH);
    const [c0, c1] = visibleColumns(lay, w, scroll, grid.nw);
    // The cells and the month labels move with the scroll: they are clipped at the gutter.
    g.save();
    g.beginPath();
    g.rect(lay.left, 0, Math.max(0, w - lay.left), lay.plotH);
    g.clip();
    const s = lay.size;
    for (let col = c0; col <= c1; col++) {
      const x = columnX(lay, col, scroll);
      for (let r = 0; r < 7; r++) {
        const d = col * 7 + r - grid.row0;
        if (d < 0 || d >= m.days) continue;
        const y = rowY(lay, r);
        g.fillStyle = styles.empty;
        g.beginPath();
        g.roundRect(x, y, s, s, 2);
        g.fill();
        if (c.level[d] >= 0) {
          g.fillStyle = palette[c.level[d]];
          g.beginPath();
          g.roundRect(x, y, s, s, 2);
          g.fill();
        }
      }
    }
    // The ring of the day under the pointer (1 px) and of the active day (2 px).
    const ring = (d, width, color) => {
      if (d < 0) return;
      const col = Math.floor((d + grid.row0) / 7);
      const r = (d + grid.row0) % 7;
      g.strokeStyle = color;
      g.lineWidth = width;
      g.beginPath();
      g.roundRect(columnX(lay, col, scroll) - width / 2, rowY(lay, r) - width / 2, s + width, s + width, 2 + width / 2);
      g.stroke();
    };
    ring(hover, 1, styles.ring);
    ring(active, 2, styles.focus);
    g.restore();
    // The month labels are in the band above the cells: the gutter does not clip them. The weekday labels come after them.
    g.font = `600 10px ${styles.family}`;
    g.textAlign = "center";
    g.textBaseline = "middle";
    g.fillStyle = styles.label;
    for (const [col, name] of monthNames) if (col >= c0 && col <= c1) g.fillText(name, columnX(lay, col, scroll) + 6, 11);
    if (o.show_weekday_labels) {
      for (const r of labelRows(s, lay.gap)) g.fillText(weekNames[r], 15, rowY(lay, r) + s / 2);
    }
    hook();
  };
  const redraw = () => {
    if (!frame && !destroyed) frame = requestAnimationFrame(draw);
  };

  // The hook of 9.29: written after each draw.
  const report = [];
  for (let d = 0; d < m.days && report.length < REPORT_DAYS; d++) if (c.level[d] >= 0) report.push([dayText(keyAtDay(m, d)), m.value[d], c.level[d]]);
  const hook = () => {
    host.dataset.calendar = JSON.stringify({
      first: dayText(m.first), last: dayText(m.last), days: m.days, weeks: grid.nw, size: lay.size, gap: lay.gap, scroll: lay.scrolls, calc: o.calc,
      min: c.min, max: c.max, steps: o.color.steps, palette: [palette[0], palette[palette.length - 1]], legend: legend.hidden || !(c.max > 0) ? null : `Max: ${fmt(c.max)}`,
      value_days: c.count, cells: report, cut: c.count > REPORT_DAYS,
    });
  };

  // `fit` makes the sizes again when the body changes size. A new first day or a new size gives the scroll offset 0 (9.19n, section 8, rule 3).
  const fit = () => {
    fitFrame = 0;
    const w = root.clientWidth;
    const h = root.clientHeight;
    if (!w || !h) return;
    if (!styles) readStyles();
    lay = layoutOf({ w, h }, o, grid.nw);
    plot.style.width = `${lay.plotW}px`;
    plot.style.height = `${lay.plotH}px`;
    canvas.style.width = `${w}px`;
    canvas.style.height = `${lay.plotH}px`;
    const sig = `${m.first}|${lay.size}|${lay.gap}`;
    let kept = KEPT.get(vkey);
    if (!kept || kept.sig !== sig) {
      if (!kept && KEPT.size >= KEPT_MAX) KEPT.delete(KEPT.keys().next().value);
      kept = { sig, scroll: 0 };
      KEPT.set(vkey, kept);
    }
    if (sig !== lastSig) scroller.scrollLeft = kept.scroll;
    lastSig = sig;
    paintLegend();
    draw();
  };

  // --- the card and the link -----------------------------------------------------------------------------------------------------
  let shown = -1;
  let popup = null;
  let menuOpen = false;
  let menuSeq = 0;
  const placeCard = (px, py) => {
    if (card.hidden) return;
    const w = root.clientWidth;
    const h = root.clientHeight;
    const cw = card.offsetWidth || 0;
    const ch = card.offsetHeight || 0;
    const x = px + 10 + cw > w ? Math.max(0, px - 10 - cw) : px + 10;
    const y = py + 10 + ch > h ? Math.max(0, py - 10 - ch) : py + 10;
    card.style.left = `${Math.round(x)}px`;
    card.style.top = `${Math.round(y)}px`;
  };
  const showCard = (d, px, py) => {
    if (d === shown) return placeCard(px, py);
    shown = d;
    card.replaceChildren();
    if (d < 0 || o.tooltip.mode === "hidden") {
      card.hidden = true;
      return;
    }
    const v = m.value[d];
    const row = el("div", { class: "cal__row" }, el("span", { class: "cal__name", text: valueName }));
    if (v - v === 0) {
      const dot = el("i", { class: "cal__dot" });
      dot.style.background = fillOf(d);
      row.append(dot, el("span", { class: "cal__value", text: fmt(v) }));
    } else row.append(el("span", { class: "cal__value cal__value--none", text: noValue }));
    card.append(el("div", { class: "cal__head", text: dayText(keyAtDay(m, d)) }), row);
    card.hidden = false;
    placeCard(px, py);
  };
  // The start of a day in the zone of the dashboard, in epoch milliseconds (9.19n, section 5, rule 5).
  const dayStart = (d) => {
    const k = keyAtDay(m, d);
    return clock.epoch(Math.floor(k / 10000), Math.floor(k / 100) % 100, k % 100, 0, 0, 0);
  };
  const builtLinks = (d) => {
    const v = m.value[d];
    if (!links.length || !(v - v === 0)) return [];
    const base = typeof ctx.linkContext === "function" ? ctx.linkContext() : {};
    const lctx = { ...base, rawValue: v, displayText: fmt(v), fieldName: valueName, valueTime: dayStart(d), valueNumeric: v };
    const built = links.map((l) => buildLink(l, lctx));
    for (const b of built) if (b.href === null) console.warn(`The link "${b.title}" of the field ${valueName} has a URL that is not permitted.`);
    return built.filter((b) => b.href !== null);
  };
  // One link opens at once. Several links open the menu of their titles, at the cell. A link is an element that the page makes and clicks, so the
  // browser applies its own rules to it (the target, `noopener`).
  const follow = (d) => {
    const good = builtLinks(d);
    if (!good.length) return;
    if (good.length === 1) {
      const a = el("a", { dataset: { external: "true" }, hidden: true });
      a.href = good[0].href;
      if (good[0].target_blank) {
        a.target = "_blank";
        a.rel = "noopener noreferrer";
      }
      root.append(a);
      a.click();
      a.remove();
      return;
    }
    const col = Math.floor((d + grid.row0) / 7);
    const r = (d + grid.row0) % 7;
    anchor.style.left = `${columnX(lay, col, scroller.scrollLeft)}px`;
    anchor.style.top = `${rowY(lay, r)}px`;
    anchor.style.width = `${lay.size}px`;
    anchor.style.height = `${lay.size}px`;
    // The focus comes back to the region when the menu closes (9.26). The region keeps its active day while the menu has the focus.
    const mine = ++menuSeq;
    menuOpen = true;
    popup = openMenu(anchor, good.map((g) => ({ label: g.title, href: g.href, blank: g.target_blank, external: true })), {
      returnFocus: scroller,
      onClose: ({ restoredFocus }) => {
        if (menuSeq !== mine) return;
        menuOpen = false;
        popup = null;
        if (!restoredFocus && document.activeElement !== scroller) {
          active = -1;
          showActive();
        }
      },
    });
  };

  // --- the pointer and the keys --------------------------------------------------------------------------------------------------
  const local = (ev) => {
    const b = canvas.getBoundingClientRect();
    return [ev.clientX - b.left, ev.clientY - b.top];
  };
  const dayOfEvent = (ev) => {
    const [x, y] = local(ev);
    return [dayAt(m, grid, lay, x, y, scroller.scrollLeft), x, y];
  };
  const onMove = (ev) => {
    if (!lay) return;
    const [d, x, y] = dayOfEvent(ev);
    canvas.classList.toggle("cal__canvas--link", d >= 0 && links.length > 0 && m.value[d] - m.value[d] === 0);
    if (d !== hover) {
      hover = d;
      redraw();
    }
    showCard(d, x, y);
  };
  const onLeave = () => {
    hover = -1;
    redraw();
    showCard(active, active >= 0 ? columnX(lay, Math.floor((active + grid.row0) / 7), scroller.scrollLeft) : 0, active >= 0 ? rowY(lay, (active + grid.row0) % 7) : 0);
  };
  const onClick = (ev) => {
    if (!lay) return;
    const [d] = dayOfEvent(ev);
    if (d >= 0) follow(d);
  };
  const onScroll = () => {
    const kept = KEPT.get(vkey);
    if (kept) kept.scroll = scroller.scrollLeft;
    redraw();
  };
  // The card of the active day sits at its cell (9.19n, section 6, rule 4).
  const showActive = () => {
    if (active < 0) {
      live.textContent = "";
      showCard(-1, 0, 0);
      return redraw();
    }
    const col = Math.floor((active + grid.row0) / 7);
    const r = (active + grid.row0) % 7;
    // The region scrolls so that the active day is visible (section 6, rule 3).
    const pitch = lay.size + lay.gap;
    const x0 = col * pitch;
    const w = root.clientWidth;
    let sl = scroller.scrollLeft;
    if (x0 < sl) sl = x0;
    else if (x0 + lay.size > sl + w - lay.left) sl = x0 + lay.size - (w - lay.left);
    if (sl !== scroller.scrollLeft) scroller.scrollLeft = sl;
    showCard(-1, 0, 0);
    showCard(active, columnX(lay, col, scroller.scrollLeft) + lay.size, rowY(lay, r) + lay.size / 2);
    const v = m.value[active];
    live.textContent = `${dayText(keyAtDay(m, active))}. ${valueName}: ${v - v === 0 ? fmt(v) : noValue}`;
    redraw();
  };
  const onKey = (ev) => {
    if (ev.ctrlKey || ev.altKey || ev.metaKey || !lay) return;
    if (ev.key === "Escape") {
      // Escape hides the card and keeps the active day (9.19n, section 6, rule 3): the next key moves from it.
      hover = -1;
      showCard(-1, 0, 0);
      ev.preventDefault();
      return redraw();
    } else if (ev.key === "Enter") {
      if (active >= 0) follow(active);
    } else if (["ArrowDown", "ArrowUp", "ArrowRight", "ArrowLeft", "Home", "End", "PageDown", "PageUp"].includes(ev.key)) {
      active = active < 0 ? m.days - 1 : moveDay(m, active, ev.key);
    } else return;
    ev.preventDefault();
    showActive();
  };
  // At the first focus the active day is the last day (section 6, rule 4). A click of the pointer that gives the focus does not set it.
  let pressed = false;
  const onPress = () => {
    pressed = true;
  };
  const onFocus = () => {
    const byPointer = pressed;
    pressed = false;
    if (byPointer) return;
    if (active < 0) active = m.days - 1;
    showActive();
  };
  const onBlur = () => {
    pressed = false;
    if (menuOpen) {
      // The menu has the focus: the active day stays, and the card goes until the focus returns.
      showCard(-1, 0, 0);
      return redraw();
    }
    active = -1;
    showActive();
  };
  canvas.addEventListener("pointermove", onMove);
  canvas.addEventListener("pointerleave", onLeave);
  canvas.addEventListener("click", onClick);
  scroller.addEventListener("scroll", onScroll, { passive: true });
  scroller.addEventListener("keydown", onKey);
  scroller.addEventListener("pointerdown", onPress);
  scroller.addEventListener("focus", onFocus);
  scroller.addEventListener("blur", onBlur);

  // --- the size, the theme and the return to the page ----------------------------------------------------------------------------
  // The callback of the observer reads no layout: it asks one frame, and the frame makes the sizes and the draw (section 8, rule 1).
  const scheduleFit = () => {
    if (!fitFrame && !destroyed) fitFrame = requestAnimationFrame(fit);
  };
  const observer = new ResizeObserver(scheduleFit);
  observer.observe(root);
  // A change of the pixel ratio makes a new draw. The query holds the ratio at its creation, so each change makes a new query.
  let ratio = null;
  const onRatio = () => {
    redraw();
    watchRatio();
  };
  function watchRatio() {
    if (ratio) ratio.removeEventListener("change", onRatio);
    ratio = typeof matchMedia === "function" ? matchMedia(`(resolution: ${window.devicePixelRatio || 1}dppx)`) : null;
    if (ratio) ratio.addEventListener("change", onRatio, { once: true });
  }
  watchRatio();
  const onTheme = () => {
    palette = heatPalette(o.color, isDarkTheme());
    readStyles();
    paintLegend();
    redraw();
  };
  document.addEventListener("hune-theme", onTheme);
  document.addEventListener("hune-shown", fit); // 10.2a, rule 17: a calendar that returns to the page draws in this task
  const fonts = document.fonts;
  if (fonts && typeof fonts.addEventListener === "function") fonts.addEventListener("loadingdone", fit);
  fit();
  // The table "Days" of "View data" (9.19n, section 10): one row for each value day, in day order.
  const table = () => {
    const rows = [];
    for (let d = 0; d < m.days; d++) if (c.level[d] >= 0) rows.push([dayText(keyAtDay(m, d)), fmt(m.value[d])]);
    return { id: "days", title: "Days", headers: ["Day", valueName], rows };
  };
  return {
    table,
    destroy() {
      destroyed = true;
      if (frame) cancelAnimationFrame(frame);
      if (fitFrame) cancelAnimationFrame(fitFrame);
      frame = fitFrame = 0;
      observer.disconnect();
      if (ratio) ratio.removeEventListener("change", onRatio);
      if (popup && popup.isConnected) closeMenu({ restoreFocus: false });
      document.removeEventListener("hune-theme", onTheme);
      document.removeEventListener("hune-shown", fit);
      if (fonts && typeof fonts.removeEventListener === "function") fonts.removeEventListener("loadingdone", fit);
      canvas.removeEventListener("pointermove", onMove);
      canvas.removeEventListener("pointerleave", onLeave);
      canvas.removeEventListener("click", onClick);
      scroller.removeEventListener("scroll", onScroll);
      scroller.removeEventListener("keydown", onKey);
      scroller.removeEventListener("pointerdown", onPress);
      scroller.removeEventListener("focus", onFocus);
      scroller.removeEventListener("blur", onBlur);
      root.remove();
    },
  };
}
