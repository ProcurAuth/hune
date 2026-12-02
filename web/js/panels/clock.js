// The clock panel (9.19k, 4.33i): the time of day, a countdown or a count-up as lines of text. The model (clock_model.js) gives the lines of a draw.
// This module builds the DOM, sets the colours and the sizes, and holds the one scheduler of the page: a set of the clocks that tick each second,
// and one timer. The timer is a `setTimeout` to the next second boundary, and the code never uses a repeating timer. The timer stops while the page
// is hidden, and it stops when the set is empty. Each text goes in with textContent.
import { PANEL_BACKGROUND, parseCss, readableTextOn, resolveFill } from "../colors.js";
import { MIN_AUTO, autoSize, clockView, othersHeight, widthText } from "../clock_model.js";
import { zoneClock } from "../zone.js";
import { isDarkTheme } from "./common.js";

// The timer wakes this long after the second boundary, so that the clock of the draw is in the new second.
const SLACK_MS = 5;

// --- the scheduler of the page ---------------------------------------------------------------------------------------------------------
const clocks = new Set();
let timer = 0;
let listening = false;

function arm() {
  if (timer || clocks.size === 0 || document.hidden) return;
  timer = setTimeout(wake, 1000 - (Date.now() % 1000) + SLACK_MS);
}

function wake() {
  timer = 0;
  if (document.hidden) return;
  drawAll();
  arm();
}

// A clock whose node is out of the page (the base grid of the edit mode keeps the frame of a panel that the draft changed) leaves the set at the
// next wake, so that the page holds no timer for a node that nobody sees. The observer of the clock joins the set again when the node returns.
function drawAll() {
  const now = Date.now();
  for (const c of [...clocks]) {
    if (c.attached()) c.draw(now);
    else leave(c);
  }
}

// The page hides: the timer stops. The page shows again: each clock draws at once and the timer starts again (as the refresh of 9.9 does).
function onVisibility() {
  clearTimeout(timer);
  timer = 0;
  if (document.hidden) return;
  drawAll();
  arm();
}

function join(clock) {
  clocks.add(clock);
  if (!listening) {
    document.addEventListener("visibilitychange", onVisibility);
    listening = true;
  }
  arm();
}

function leave(clock) {
  clocks.delete(clock);
  if (clocks.size > 0) return;
  clearTimeout(timer);
  timer = 0;
  if (listening) document.removeEventListener("visibilitychange", onVisibility);
  listening = false;
}

// --- the measure of the text of the automatic size ----------------------------------------------------------------------------------------
const widths = new Map();

// The width of a text at 100 px, in CSS pixels, from a hidden span in the root: it has the font of the lines (the family, the optical size and
// the letter space), which a canvas does not have. The table keeps the last 32 results: a text with its digits set to 0 changes rarely.
function width100(root, text, weight, family) {
  const key = `${weight}\u0000${family}\u0000${text}`;
  const known = widths.get(key);
  if (known !== undefined) return known;
  const span = document.createElement("span");
  span.className = "clock__probe";
  span.style.fontWeight = weight;
  span.textContent = text;
  root.append(span);
  const w = span.getBoundingClientRect().width;
  span.remove();
  if (!w) return 0;
  if (widths.size >= 32) widths.clear();
  widths.set(key, w);
  return w;
}

/**
 * Draws a clock in `holder`. `ctx` has `panel`, `key`, `zone` (the zone of the page), `expand(text)` (the replacement of the placeholders of a
 * variable), `label` (the name of the panel) and, for a test, `measure(text, weight, family)`. The result has `state`, `refresh(next)` (a new draw
 * with the new values of `ctx`) and `destroy()`.
 */
export function render(holder, ctx) {
  let o = ctx.panel.options;
  const root = document.createElement("div");
  root.className = "clock";
  root.setAttribute("role", "timer");
  root.setAttribute("aria-live", "off");
  root.setAttribute("data-testid", `clock-${ctx.key}`);
  holder.append(root);
  const clockOf = ((cache) => (zone) => {
    let c = cache.get(zone);
    if (!c) {
      if (cache.size >= 4) cache.clear();
      c = zoneClock(zone);
      cache.set(zone, c);
    }
    return c;
  })(new Map());
  const memo = {};
  const nodes = [];
  const shown = [];
  let box = { w: 0, h: 0 };
  let destroyed = false;
  let family = "";
  let lastNow = Date.now();

  // A node of a fake document has no `isConnected`: only a node that says `false` is out of the page.
  const clock = { draw, attached: () => root.isConnected !== false };

  function colours() {
    holder.style.backgroundColor = "";
    root.style.color = "";
    root.classList.toggle("clock--fill", false);
    if (o.background === null || o.background === "transparent") return;
    const fill = resolveFill(o.background, isDarkTheme());
    holder.style.backgroundColor = fill;
    root.classList.toggle("clock--fill", true);
    const p = parseCss(fill);
    if (!p) {
      root.style.color = "var(--panel)";
      return;
    }
    let { r, g, b } = p;
    if (p.a < 1) {
      const base = parseCss(isDarkTheme() ? PANEL_BACKGROUND.dark : PANEL_BACKGROUND.light);
      r = Math.round(r * p.a + base.r * (1 - p.a));
      g = Math.round(g * p.a + base.g * (1 - p.a));
      b = Math.round(b * p.a + base.b * (1 - p.a));
    }
    root.style.color = readableTextOn(`rgb(${r}, ${g}, ${b})`);
  }

  function sizeOf(lines) {
    const measure = ctx.measure || ((...a) => width100(root, ...a));
    const others = othersHeight(lines);
    return (line) => {
      if (line.size !== null) return line.size;
      family = family || getComputedStyle(root).fontFamily;
      // A box with no size reads no layout.
      const w100 = box.w && measure(widthText(line.text), line.bold ? 500 : 400, family);
      return autoSize(box.w, box.h, others, w100);
    };
  }

  function draw(now) {
    if (destroyed) return;
    lastNow = now;
    const view = clockView(o, { now, pageZone: ctx.zone, expand: ctx.expand, clockOf, memo });
    const resolve = sizeOf(view.lines);
    const sizes = view.lines.map(resolve);
    view.lines.forEach((line, i) => {
      let node = nodes[i];
      if (!node) {
        node = document.createElement("div");
        node.className = "clock__line";
        root.append(node);
        nodes[i] = node;
        shown[i] = {};
      }
      const was = shown[i];
      if (was.role !== line.role) {
        node.setAttribute("data-role", line.role);
        if (line.note) node.setAttribute("role", "note");
        else node.removeAttribute("role");
        if (line.note) node.setAttribute("data-testid", `clock-${ctx.key}-note`);
        else node.removeAttribute("data-testid");
        was.role = line.role;
      }
      if (was.text !== line.text) {
        node.textContent = line.text;
        was.text = line.text;
      }
      if (was.size !== sizes[i]) {
        node.style.fontSize = `${sizes[i]}px`;
        was.size = sizes[i];
      }
      // The main line of the automatic size stays one line when it fits the box. At the least size it can be wider, and then it wraps.
      node.classList.toggle("clock__line--fit", line.role === "time" && line.size === null && sizes[i] > MIN_AUTO);
      if (was.bold !== line.bold) {
        if (line.bold) node.setAttribute("data-bold", "");
        else node.removeAttribute("data-bold");
        was.bold = line.bold;
      }
    });
    while (nodes.length > view.lines.length) {
      nodes.pop().remove();
      shown.pop();
    }
    root.setAttribute(
      "data-clock",
      JSON.stringify({ mode: o.mode, zone: view.zone, lines: view.lines.map((l, i) => ({ role: l.role, text: l.text, size: sizes[i] })), running: clocks.has(clock), at: now }),
    );
  }

  function setup() {
    root.classList.toggle("clock--mono", o.font_mono);
    root.setAttribute("aria-label", ctx.label || "Clock");
    colours();
    if (o.tick === "second") join(clock);
    else leave(clock);
  }

  const observer = new ResizeObserver((entries) => {
    if (!destroyed && o.tick === "second" && clock.attached()) join(clock);
    const r = entries[entries.length - 1].contentRect;
    if (Math.round(r.width) === box.w && Math.round(r.height) === box.h) return;
    box = { w: Math.round(r.width), h: Math.round(r.height) };
    draw(Date.now());
  });
  const again = () => {
    family = "";
    widths.clear();
    colours();
    draw(Date.now());
  };
  const onTheme = () => {
    colours();
  };
  observer.observe(root);
  if (document.fonts && document.fonts.addEventListener) document.fonts.addEventListener("loadingdone", again);
  document.addEventListener("hune-theme", onTheme);

  setup();
  draw(Date.now());

  return {
    state: "ready",
    refresh(next = {}) {
      if (destroyed) return;
      if (next.panel) o = next.panel.options;
      for (const k of ["zone", "expand", "label"]) if (k in next) ctx[k] = next[k];
      setup();
      draw(Date.now());
    },
    destroy() {
      destroyed = true;
      leave(clock);
      observer.disconnect();
      if (document.fonts && document.fonts.removeEventListener) document.fonts.removeEventListener("loadingdone", again);
      document.removeEventListener("hune-theme", onTheme);
      holder.style.backgroundColor = "";
      root.remove();
    },
    // The time of the last draw, for a test.
    get at() {
      return lastNow;
    },
  };
}

