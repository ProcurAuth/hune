// The treemap panel (9.19l, 4.33j): the rows of a table as nested rectangles on one canvas. The rules of the data, the tree, the caps, the colour
// of a tile and the keys are in treemap_model.js, and the layout is in treemap_layout.js (both are pure modules). This module draws the canvas,
// the card, the menu of the links and the text alternative.
//
// Security rules: each text of the data goes in with textContent or fillText. A link goes through buildLink (9.18). The page builds no regular
// expression from data. The panel has no timer. `destroy()` removes the observer and each listener, closes its menu, and cancels the frame callback.
import { makeDisplay } from "../display.js";
import { grafanaValue } from "../frame.js";
import { buildLink, numericOf } from "../links.js";
import { maxRows } from "../queries.js";
import { PAGE_PADDING, childOrder, layoutTreemap } from "../treemap_layout.js";
import {
  LABEL_BASELINE, LABEL_SIDE, buildTree, cardOf, cardPlace, cornerRadius, describeTiles, hookOf, hitNode, labelFits, layoutError, moveCursor, skipNote, tileFill, tileInk,
} from "../treemap_model.js";
import { closeMenu, el, emptyState, openMenu, uniqueId } from "../ui.js";
import { canvasColor, isDarkTheme } from "./common.js";
import { sharedRange } from "./series.js";

// The size of the text of a label, and the alpha of the fill of a group (9.19l, section 3).
const LABEL_SIZE = 14;
const GROUP_ALPHA = 0.05;

// Adds the path of a rectangle with rounded corners to the canvas.
function roundedRect(g, x, y, w, h, r) {
  g.beginPath();
  g.moveTo(x + r, y);
  g.arcTo(x + w, y, x + w, y + h, r);
  g.arcTo(x + w, y + h, x, y + h, r);
  g.arcTo(x, y + h, x, y, r);
  g.arcTo(x, y, x + w, y, r);
  g.closePath();
}

const isNumber = (f) => f.kind === "number" || f.kind === "number_text";

// Draws a panel of type `treemap` (9.19l). An error of the data goes to the frame as an exception. A cap gives the state `data-limit` and a
// message, with no picture. The return value is the handle of the frame: `state`, `note` (the rows that are not drawn) and `destroy`.
export function render(host, ctx) {
  const { panel, fields, names, zone } = ctx;
  const o = panel.options;
  const id = panel.id;
  const built = buildTree(fields, names, o, maxRows(fields));
  const { stats } = built;
  const note = skipNote(stats);
  const root = el("div", { class: "tm", dataset: { testid: `treemap-${id}` } });
  if (built.limit !== null) {
    root.append(el("p", { class: "panel-limit", role: "note", text: built.limit, dataset: { testid: `treemap-${id}-note` } }));
    host.append(root);
    host.dataset.treemap = JSON.stringify({ rows: stats.rows, tiles: 0, groups: 0, levels: 0, skipped: { none: 0, zero: 0 }, w: 0, h: 0, tiling: o.tiling, labels: 0, nodes: [], limit: built.limit });
    return { state: "data-limit", destroy: () => root.remove() };
  }
  if (stats.tiles === 0) {
    root.append(emptyState({ icon: null, title: "No data", inline: true }));
    host.append(root);
    return { state: "empty", note, destroy: () => root.remove() };
  }
  host.append(root);

  // --- the display of the fields -------------------------------------------------------------------------------------------------
  const { at } = built;
  const sizeField = fields[at.size];
  const colorField = fields[at.color];
  const slot = fields.slice(0, at.color).filter(isNumber).length;
  const colorDisplay = makeDisplay(colorField, { zone, seriesIndex: slot, range: sharedRange(fields) });
  const sizeDisplay = makeDisplay(sizeField, { zone });
  const extraDisplays = at.extra.map((i) => makeDisplay(fields[i], { zone }));
  const links = sizeField.config.links || [];
  const timeField = fields.find((f) => f.kind === "time");
  const seriesName = (fields.find((f) => f.ref) || {}).ref || "A";
  const sizeText = (node) => sizeDisplay(node.row).text;
  const tiles = stats.tiles;

  // --- the elements --------------------------------------------------------------------------------------------------------------
  const canvas = el("canvas", { class: "tm__canvas", tabIndex: 0, role: "img", "aria-label": `${(ctx.title ?? panel.title) || "Untitled"}, treemap with ${tiles.toLocaleString("en-US")} ${tiles === 1 ? "tile" : "tiles"}` });
  const descId = uniqueId("treemap-desc");
  canvas.setAttribute("aria-describedby", descId);
  const card = el("div", { class: "tm__card", role: "tooltip", hidden: true, dataset: { testid: `treemap-${id}-tip` } });
  const skip = el("p", { class: "tm__note", role: "note", hidden: !note, text: note, dataset: { testid: `treemap-${id}-skip` } });
  const desc = el("p", { class: "visually-hidden", id: descId, dataset: { testid: `treemap-${id}-desc` } });
  const live = el("p", { class: "visually-hidden", "aria-live": "polite", dataset: { testid: `treemap-${id}-live` } });
  // The menu of the links opens under this zero-size element: it sits at the pointer, or at the corner of the tile of the cursor.
  const anchor = el("span", { class: "tm__anchor", "aria-hidden": "true" });
  root.append(canvas, anchor, el("div", { class: "tm__notes" }, skip), card, desc, live);

  // --- the layout and the colours ------------------------------------------------------------------------------------------------
  let rects = [];
  let byDepth = [];
  let drawnLabels = 0;
  let fills = new Map();
  let family = "";
  const widths = new Map();
  const orders = new Map();
  const orderOf = (node) => {
    let list = orders.get(node);
    if (!list) orders.set(node, (list = childOrder(node.children)));
    return list;
  };
  let size = { w: 0, h: 0 };
  let laidAt = "";
  const layout = () => {
    const w = root.clientWidth;
    const h = root.clientHeight;
    size = { w, h };
    const key = `${w}x${h}`;
    if (!w || !h) return false;
    if (key !== laidAt) {
      const laid = layoutTreemap(built.root, w, h, o.tiling, PAGE_PADDING);
      // A rectangle with an edge that is not finite is an error, never a picture (9.19l, section 2).
      const bad = layoutError(laid);
      if (bad !== null) throw new Error(bad);
      rects = laid;
      byDepth = [];
      for (const r of rects) (byDepth[r.depth - 1] ||= []).push(r);
      laidAt = key;
      desc.textContent = `${tiles.toLocaleString("en-US")} ${tiles === 1 ? "tile" : "tiles"} and ${stats.groups.toLocaleString("en-US")} ${stats.groups === 1 ? "group" : "groups"}. ${describeTiles(rects, sizeText).join("; ")}.`;
    }
    return true;
  };
  const fillsFor = (dark) => {
    fills = new Map();
    for (const r of rects) if (r.node.row >= 0) fills.set(r.node, tileFill(colorDisplay(r.node.row), colorField.config, dark, slot));
  };
  const textColour = () => canvasColor(root, "var(--text)");

  // --- the drawing ---------------------------------------------------------------------------------------------------------------
  let cursor = null;
  let destroyed = false;
  let frame = 0;
  function draw() {
    if (destroyed || !layout()) return;
    const { w, h } = size;
    const dpr = window.devicePixelRatio || 1;
    const bw = Math.round(w * dpr);
    const bh = Math.round(h * dpr);
    if (canvas.width !== bw || canvas.height !== bh) {
      canvas.width = bw;
      canvas.height = bh;
    }
    const dark = isDarkTheme();
    fillsFor(dark);
    const g = canvas.getContext("2d");
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, h);
    const fam = getComputedStyle(root).fontFamily;
    if (fam !== family) {
      family = fam;
      widths.clear();
    }
    g.font = `500 ${LABEL_SIZE}px ${family}`;
    g.textBaseline = "alphabetic";
    const text = textColour();
    drawnLabels = 0;
    for (const level of byDepth) {
      for (const r of level) {
        if (!r.w || !r.h) continue;
        const tile = r.node.row >= 0;
        const fill = tile ? fills.get(r.node) : text;
        g.globalAlpha = tile ? 1 : GROUP_ALPHA;
        g.fillStyle = canvasColor(root, fill);
        roundedRect(g, r.x, r.y, r.w, r.h, cornerRadius(r.w, r.h));
        g.fill();
        g.globalAlpha = 1;
        let width = widths.get(r.node.name);
        if (width === undefined) widths.set(r.node.name, (width = g.measureText(r.node.name).width));
        if (!labelFits(width, r.w, r.h)) continue;
        g.fillStyle = tile ? tileInk(fill) : text;
        g.fillText(r.node.name, r.x + LABEL_SIDE, r.y + LABEL_BASELINE);
        drawnLabels += 1;
      }
    }
    if (cursor) {
      const r = rects.find((x) => x.node === cursor);
      if (r) {
        g.lineWidth = 2;
        // The line has the ink of the tile (9.19l, section 6, rule 5): 4.5:1 with the fill. A group has the colour token `text`.
        g.strokeStyle = r.node.row >= 0 ? tileInk(fills.get(r.node)) : text;
        g.strokeRect(r.x + 1, r.y + 1, Math.max(0, r.w - 2), Math.max(0, r.h - 2));
      }
    }
    host.dataset.treemap = JSON.stringify(hookOf(stats, size, o.tiling, rects, drawnLabels, (node) => (node.row >= 0 ? fills.get(node) : text)));
  }
  // A change asks for one draw in the next frame: a second change before the callback makes no second callback (9.19l, section 3, rule 2).
  const schedule = () => {
    if (destroyed || frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      draw();
    });
  };

  // --- the card, the menu and the pointer ------------------------------------------------------------------------------------------
  let shown = null;
  const cardText = (view) => [view.title, ...view.rows.map((r) => `${r.name}: ${r.text}`)].join(". ");
  function viewOf(node) {
    if (node.row < 0) return cardOf(node, "", "", []);
    const extras = at.extra.map((fi, k) => {
      const shownValue = extraDisplays[k](node.row);
      return { name: names[fi], text: shownValue.text, empty: shownValue.empty };
    });
    return cardOf(node, names[at.size], sizeText(node), extras);
  }
  function showCard(node, px, py) {
    if (node === shown) return place(px, py);
    shown = node;
    card.replaceChildren();
    if (!node) {
      card.hidden = true;
      return;
    }
    const view = viewOf(node);
    card.append(el("div", { class: "tm__title", text: view.title }));
    for (const row of view.rows) card.append(el("div", { class: "tm__row" }, el("span", { class: "tm__name", text: row.name }), el("span", { class: "tm__value", text: row.text })));
    card.hidden = false;
    live.textContent = cardText(view);
    place(px, py);
  }
  function place(px, py) {
    if (card.hidden) return;
    const p = cardPlace(px, py, card.offsetWidth || 0, card.offsetHeight || 0, size.w, size.h);
    card.style.left = `${p.x}px`;
    card.style.top = `${p.y}px`;
  }
  const local = (ev) => {
    const b = canvas.getBoundingClientRect();
    return [ev.clientX - b.left, ev.clientY - b.top];
  };
  // The items of the menu of a tile: the links of the size field with the tokens of the row. A link whose URL fails the check is no item.
  function itemsOf(node) {
    if (node.row < 0 || !links.length) return [];
    const row = node.row;
    const shownSize = sizeDisplay(row);
    const lctx = {
      ...ctx.linkContext(),
      rawValue: shownSize.raw,
      displayText: shownSize.text,
      fieldName: names[at.size],
      valueTime: timeField ? grafanaValue(timeField, row) : null,
      valueNumeric: numericOf(sizeField, grafanaValue(sizeField, row)),
      seriesName,
      rowValue: (name) => {
        const i = names.indexOf(name) >= 0 ? names.indexOf(name) : fields.findIndex((f) => f.name === name);
        return i >= 0 ? String(grafanaValue(fields[i], row)) : undefined;
      },
    };
    const out = [];
    for (const l of links) {
      const b = buildLink(l, lctx);
      if (b.href === null) console.warn(`The link "${b.title}" of the field ${names[at.size]} has a URL that is not permitted.`);
      else out.push({ label: b.title, href: b.href, blank: b.target_blank, external: true });
    }
    return out;
  }
  let popup = null;
  function openFor(node, x, y) {
    const items = itemsOf(node);
    if (!items.length) return;
    anchor.style.left = `${Math.round(x)}px`;
    anchor.style.top = `${Math.round(y)}px`;
    const view = viewOf(node);
    popup = openMenu(anchor, [{ heading: `${view.title}: ${view.rows[0].text}` }, ...items], { testid: `treemap-${id}-menu`, returnFocus: canvas });
  }
  let pending = null;
  let hoverFrame = 0;
  const onMove = (ev) => {
    pending = local(ev);
    if (hoverFrame) return;
    hoverFrame = requestAnimationFrame(() => {
      hoverFrame = 0;
      if (destroyed || !pending) return;
      const [px, py] = pending;
      const r = hitNode(rects, px, py);
      showCard(r ? r.node : null, px, py);
      canvas.classList.toggle("is-link", !!r && itemsOf(r.node).length > 0);
    });
  };
  const onLeave = () => {
    pending = null;
    showCard(null);
    canvas.classList.remove("is-link");
  };
  const onClick = (ev) => {
    const [px, py] = local(ev);
    const r = hitNode(rects, px, py);
    if (r) openFor(r.node, px, py);
  };
  const onKey = (ev) => {
    if (ev.ctrlKey || ev.altKey || ev.metaKey) return;
    if (ev.key === "Escape") {
      showCard(null);
      return;
    }
    if (ev.key === "Enter") {
      const r = cursor && rects.find((x) => x.node === cursor);
      if (r) openFor(cursor, r.x, r.y);
      else return;
      ev.preventDefault();
      return;
    }
    const next = moveCursor(built.root, orderOf, cursor, ev.key);
    if (next === null) return;
    ev.preventDefault();
    cursor = next;
    schedule(); // only the line of the cursor changes: the draw waits for the frame (section 3, rule 2)
    showCursorCard();
  };
  // The card shows at the top left corner of the rectangle of the cursor (9.19l, section 6, rule 5).
  function showCursorCard() {
    const r = cursor && rects.find((x) => x.node === cursor);
    if (!r) return;
    shown = null;
    showCard(cursor, r.x, r.y);
    card.style.left = `${Math.round(r.x)}px`;
    card.style.top = `${Math.round(r.y)}px`;
  }
  // The card goes when the canvas loses the focus, and it comes back for the cursor when the focus returns by a key or from the menu (section 5, rule 7).
  let pressed = false;
  const onPress = () => {
    pressed = true;
  };
  const onFocus = () => {
    const byPointer = pressed;
    pressed = false;
    if (!byPointer) showCursorCard();
  };
  const onBlur = () => {
    pressed = false;
    showCard(null);
  };
  canvas.addEventListener("pointermove", onMove);
  canvas.addEventListener("pointerleave", onLeave);
  canvas.addEventListener("click", onClick);
  canvas.addEventListener("keydown", onKey);
  canvas.addEventListener("pointerdown", onPress);
  canvas.addEventListener("focus", onFocus);
  canvas.addEventListener("blur", onBlur);

  // --- the size, the pixel ratio, the theme and the return to the page ----------------------------------------------------------------
  const observer = new ResizeObserver(schedule);
  observer.observe(root);
  let query = null;
  const onRatio = () => {
    schedule();
    watchRatio();
  };
  function watchRatio() {
    if (query) query.removeEventListener("change", onRatio);
    query = typeof matchMedia === "function" ? matchMedia(`(resolution: ${window.devicePixelRatio || 1}dppx)`) : null;
    if (query) query.addEventListener("change", onRatio, { once: true });
  }
  watchRatio();
  const onTheme = () => schedule();
  const onShown = () => draw(); // 10.2a, rule 17: a panel that returns to the page draws in this task
  document.addEventListener("hune-theme", onTheme);
  document.addEventListener("hune-shown", onShown);
  const handle = {
    note,
    destroy() {
      destroyed = true;
      if (frame) cancelAnimationFrame(frame);
      if (hoverFrame) cancelAnimationFrame(hoverFrame);
      frame = hoverFrame = 0;
      observer.disconnect();
      if (query) query.removeEventListener("change", onRatio);
      document.removeEventListener("hune-theme", onTheme);
      document.removeEventListener("hune-shown", onShown);
      if (popup && popup.isConnected) closeMenu({ restoreFocus: false });
      root.remove();
    },
  };
  // The first draw gives the first layout. An error of the layout goes to the frame as an exception, after the panel has removed what it added.
  try {
    draw();
  } catch (e) {
    handle.destroy();
    throw e;
  }
  return handle;
}
