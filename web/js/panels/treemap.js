// The treemap panel (9.19l, 4.33j): the rows of a table as nested cells. The look and the behaviour are a port of the size map of
// ClickHouse Dash (`app_explorer_treemap.js`): tinted cells with the text colour on them, a group as a frame with a header, "Others" for
// the small nodes, labels that shrink with the cell, a card that follows the pointer, and a legend. The rules of the data, the groups, the
// fit of the labels and the card are in treemap_model.js, and the layout is in treemap_layout.js (both are pure modules). This module
// builds the cells, the card, the menu of the links, the legend and the text alternative.
//
// Security rules: each text of the data goes in with textContent. A link goes through buildLink (9.18). The page builds no regular
// expression from data. The panel has no timer. `destroy()` removes the observer and each listener, closes its menu, and cancels the frame
// callback.
import { makeDisplay } from "../display.js";
import { grafanaValue } from "../frame.js";
import { buildLink, numericOf } from "../links.js";
import { maxRows } from "../queries.js";
import { layoutTreemap } from "../treemap_layout.js";
import {
  buildTree, cardOf, cardPlace, countText, describeTiles, groupTree, hookOf, labelMode, layoutError, metaText, moveCursor, scaleItems, skipNote, tileFill,
  cutValues, tileMetaShown,
} from "../treemap_model.js";
import { resolveFill } from "../colors.js";
import { closeMenu, el, emptyState, openMenu, uniqueId } from "../ui.js";
import { isDarkTheme } from "./common.js";
import { sharedRange } from "./series.js";

const isNumber = (f) => f.kind === "number" || f.kind === "number_text";
const px = (v) => `${v.toFixed(2)}px`;
const SEP = " · ";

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
    host.dataset.treemap = JSON.stringify({ rows: stats.rows, tiles: 0, groups: 0, levels: 0, skipped: { none: 0, zero: 0 }, w: 0, h: 0, tiling: o.tiling, labels: 0, cells: 0, others: 0, nodes: [], limit: built.limit });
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
  // The rows of the card of a tile: the colour field when it is not the size field and not an extra field (colour is never the only
  // sign, 9.26), then the extra fields.
  const rowFields = [...(at.color !== at.size && !at.extra.includes(at.color) ? [at.color] : []), ...at.extra];
  const rowDisplays = rowFields.map((i) => (i === at.color ? colorDisplay : makeDisplay(fields[i], { zone })));
  const links = sizeField.config.links || [];
  const timeField = fields.find((f) => f.kind === "time");
  const seriesName = (fields.find((f) => f.ref) || {}).ref || "A";
  const valueText = (node) => (node.row >= 0 ? sizeDisplay(node.row).text : sizeDisplay.valueDisplay(node.value).text);
  // The colour value of a tile in its label, when the colour field is not the size field (9.19l, section 3, rule 4).
  const colourText = (node) => {
    if (at.color === at.size) return "";
    const v = colorDisplay(node.row);
    return v.empty ? "" : v.text;
  };

  const tiles = stats.tiles;
  const view = groupTree(built.root);
  const total = built.root.value;

  // --- the elements --------------------------------------------------------------------------------------------------------------
  // The title after the replacement of the variables (9.26).
  const title = (ctx.title ?? panel.title) || "Untitled";
  const map = el("div", { class: "tm__map", tabIndex: 0, role: "img", "aria-label": `${title}, treemap with ${tiles.toLocaleString("en-US")} ${tiles === 1 ? "tile" : "tiles"}` });
  const descId = uniqueId("treemap-desc");
  map.setAttribute("aria-describedby", descId);
  const card = el("div", { class: "tm__card", role: "tooltip", hidden: true, dataset: { testid: `treemap-${id}-tip` } });
  const legend = el("div", { class: "tm__legend" });
  const skip = el("p", { class: "tm__note", role: "note", hidden: !note, text: note, dataset: { testid: `treemap-${id}-skip` } });
  const footer = el("div", { class: "tm__footer" }, legend, skip);
  const desc = el("p", { class: "visually-hidden", id: descId, dataset: { testid: `treemap-${id}-desc` } });
  const live = el("p", { class: "visually-hidden", "aria-live": "polite", dataset: { testid: `treemap-${id}-live` } });
  // The menu of the links opens under this zero-size element: it sits at the pointer, or at the corner of the cell of the cursor.
  const anchor = el("span", { class: "tm__anchor", "aria-hidden": "true" });
  root.append(map, footer, anchor, card, desc, live);
  desc.textContent = `${tiles.toLocaleString("en-US")} ${tiles === 1 ? "tile" : "tiles"} and ${stats.groups.toLocaleString("en-US")} ${stats.groups === 1 ? "group" : "groups"}. ${describeTiles(built.root, valueText).join("; ")}.`;

  // The scale of the colours: one item for each step of the thresholds of the colour field (9.19l, section 3, rule 11).
  const scale = scaleItems(colorField.config);
  const swatches = scale.map(() => el("span", { class: "tm__swatch is-step", "aria-hidden": "true" }));
  const paintScale = () => scale.forEach((it, k) => swatches[k].style.setProperty("--tm-cell", resolveFill(it.color, isDarkTheme())));
  scale.forEach((it, k) => legend.append(el("span", { class: "tm__item", dataset: { testid: `treemap-${id}-scale` } }, swatches[k], el("span", { class: "tm__item-name", text: it.text }))));
  paintScale();
  // The legend names "Others" of the first level, with its count and its size (band() of ClickHouse Dash).
  const topOther = view.children.find((n) => n.kind === "other");
  if (topOther) {
    legend.append(el("span", { class: "tm__item" }, el("span", { class: "tm__swatch is-other", "aria-hidden": "true" }), el("span", { class: "tm__item-name", text: "Others" }),
      el("span", { class: "tm__item-value", text: `${countText(topOther.members, topOther.memberKind)}${SEP}${valueText(topOther)}` })));
  }
  footer.hidden = !topOther && !note && !scale.length;

  // --- the layout and the cells ----------------------------------------------------------------------------------------------------
  let cells = [];
  let labels = 0;
  let laidAt = "";
  let size = { w: 0, h: 0 };
  let kidsOf = new Map();
  let cellOf = new Map(); // node -> entry
  const elOf = new Map(); // entry -> element
  const entryOf = new WeakMap(); // element -> entry
  const colourOf = (node) => (node.kind === "tile" ? tileFill(colorDisplay(node.row), colorField.config, isDarkTheme(), slot) : "");

  function cellElement(r) {
    const mode = labelMode(r);
    const node = r.node;
    const kind = node.kind;
    const tile = kind === "tile";
    const meta = tile ? colourText(node) : metaText(node);
    // The colour value of a tile shows in the full and the compact forms, when its line fits (`build` measures it, 9.19l, section 3, rule 4).
    const shownMeta = tile ? tileMetaShown(mode.mode) : mode.meta;
    const label = el("span", { class: `tm__label${mode.mode === "full" ? "" : ` is-${mode.mode}`}` },
      el("span", { class: "tm__name", text: node.name || "Unnamed" }),
      el("span", { class: "tm__details" }, el("span", { class: "tm__size", text: valueText(node) }), ...(meta ? [el("span", { class: "tm__meta", hidden: !shownMeta, text: meta })] : [])));
    // A group that opens at the first level has the stronger header (9.19l, section 3, rule 3).
    const div = el("div", { class: `tm__node is-${kind}${r.branch ? " is-branch" : " is-terminal"}${r.branch && r.header > 0 ? " has-head" : ""}${r.branch && r.depth === 1 ? " is-top" : ""}${mode.sliver ? " is-sliver" : ""}` }, label);
    const s = div.style;
    s.left = px(r.x);
    s.top = px(r.y);
    s.width = px(r.w);
    s.height = px(r.h);
    s.zIndex = String(r.depth);
    s.setProperty("--tm-header", r.header > 0 ? px(r.header) : "100%");
    if (kind === "tile") s.setProperty("--tm-cell", colourOf(node));
    if (mode.mode !== "hidden") labels += 1;
    return div;
  }

  function build() {
    const w = Math.floor(map.clientWidth);
    const h = Math.floor(map.clientHeight);
    if (!w || !h) return false;
    const key = `${w}x${h}`;
    if (key === laidAt) return true;
    const laid = layoutTreemap(view, w, h, o.tiling);
    // A cell with an edge that is not finite is an error, never a picture (9.19l, section 2).
    const bad = layoutError(laid);
    if (bad !== null) throw new Error(bad);
    cells = laid;
    size = { w, h };
    laidAt = key;
    kidsOf = new Map([[null, []]]);
    cellOf = new Map();
    for (const r of cells) {
      kidsOf.set(r, []);
      kidsOf.get(r.parent).push(r);
      cellOf.set(r.node, r);
    }
    labels = 0;
    elOf.clear();
    const frag = document.createDocumentFragment();
    for (const r of cells) {
      const div = cellElement(r);
      elOf.set(r, div);
      entryOf.set(div, r);
      frag.append(div);
    }
    map.replaceChildren(frag);
    // A colour value that its line cuts does not show: the page reads all the lines, then hides. A value is never cut (9.19l, section 3, rule 4).
    for (const m of cutValues([...map.querySelectorAll(".tm__node.is-tile .tm__meta")])) m.hidden = true;
    // The card closes when the panel draws again (section 5, rule 7). The cursor keeps its node when the node still has a cell.
    hideCard();
    hovered = null;
    if (cursor) cursor = cellOf.get(cursor.node) || null;
    markCursor();
    writeHook();
    return true;
  }
  const writeHook = () => {
    host.dataset.treemap = JSON.stringify({ ...hookOf(stats, size, o.tiling, cells, labels, colourOf), scale: scale.map((it) => it.text) });
  };
  // A new theme gives new colours to the tiles and to the swatches of the scale: a named colour has a shade for each theme (9.16). The layout stays.
  function recolour() {
    for (const [r, div] of elOf) if (r.node.kind === "tile") div.style.setProperty("--tm-cell", colourOf(r.node));
    paintScale();
    writeHook();
  }

  let destroyed = false;
  let frame = 0;
  let themed = false;
  // A change asks for one build in the next frame: a second change before the callback makes no second callback (9.19l, section 3, rule 2).
  const schedule = () => {
    if (destroyed || frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      if (destroyed) return;
      build();
      if (themed) {
        themed = false;
        recolour();
      }
    });
  };

  // --- the card, the menu and the pointer ------------------------------------------------------------------------------------------
  let hovered = null;
  let cursor = null;
  let shown = null;
  function viewOf(node) {
    const extras = node.kind === "tile" ? rowFields.map((fi, k) => {
      const v = rowDisplays[k](node.row);
      return { name: names[fi], text: v.text, empty: v.empty };
    }) : [];
    return cardOf(node, valueText(node), total, extras);
  }
  const cardText = (v) => [v.title, v.line, ...v.rows.map((r) => `${r.name}: ${r.text}`)].join(". ");
  function hideCard() {
    shown = null;
    card.hidden = true;
    card.replaceChildren();
  }
  // The card at a point of the window (ax, ay): the anchor of ClickHouse Dash is 12 px right of the pointer.
  function showCard(node, ax, ay, speak) {
    if (node !== shown) {
      shown = node;
      const v = viewOf(node);
      card.replaceChildren(el("strong", { class: "tm__title", text: v.title }), el("span", { class: "tm__line", text: v.line }), ...v.rows.map((r) => el("span", { class: "tm__row", text: `${r.name}: ${r.text}` })));
      if (speak) live.textContent = cardText(v);
    }
    card.hidden = false;
    const p = cardPlace(ax, ay, card.offsetWidth || 0, card.offsetHeight || 0, window.innerWidth, window.innerHeight);
    card.style.left = `${p.x}px`;
    card.style.top = `${p.y}px`;
  }
  function setHover(r) {
    if (r === hovered) return;
    if (hovered && elOf.get(hovered)) elOf.get(hovered).classList.remove("is-hovered");
    hovered = r;
    if (r && elOf.get(r)) elOf.get(r).classList.add("is-hovered");
  }
  function markCursor() {
    for (const div of map.querySelectorAll(".is-cursor")) div.classList.remove("is-cursor");
    if (cursor && elOf.get(cursor)) elOf.get(cursor).classList.add("is-cursor");
  }
  // The items of the menu of a tile: the links of the size field with the tokens of the row. A link whose URL fails the check is no item.
  function itemsOf(node) {
    if (node.kind !== "tile" || !links.length) return [];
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
  // Opens the menu of a tile at a point of the root (x, y).
  function openFor(node, x, y) {
    const items = itemsOf(node);
    if (!items.length) return;
    anchor.style.left = `${Math.round(x)}px`;
    anchor.style.top = `${Math.round(y)}px`;
    popup = openMenu(anchor, [{ heading: `${node.name}: ${sizeDisplay(node.row).text}` }, ...items], { testid: `treemap-${id}-menu`, returnFocus: map });
  }
  const cellAt = (target) => {
    const div = target instanceof Element ? target.closest(".tm__node") : null;
    return div ? entryOf.get(div) || null : null;
  };
  const onMove = (ev) => {
    const r = cellAt(ev.target);
    setHover(r);
    if (!r) {
      hideCard();
      map.classList.remove("is-link");
      return;
    }
    showCard(r.node, ev.clientX + 12, ev.clientY, false);
    map.classList.toggle("is-link", itemsOf(r.node).length > 0);
  };
  // A touch ends with a leave: the card of a tap stays until the next tap or the loss of the focus.
  const onLeave = (ev) => {
    setHover(null);
    if (ev.pointerType === "touch") return;
    hideCard();
    map.classList.remove("is-link");
  };
  const onClick = (ev) => {
    const r = cellAt(ev.target);
    if (!r) return;
    if (touched) showCard(r.node, ev.clientX + 12, ev.clientY, true);
    const b = root.getBoundingClientRect();
    openFor(r.node, ev.clientX - b.left, ev.clientY - b.top);
  };
  // The card of the cursor shows at the corner of its cell (placeTooltip of ClickHouse Dash for a focused cell).
  function showCursorCard() {
    const div = cursor && elOf.get(cursor);
    if (!div) return;
    const b = div.getBoundingClientRect();
    showCard(cursor.node, b.left + Math.min(b.width, 24) + 12, b.top + Math.min(b.height, 24), true);
  }
  const onKey = (ev) => {
    if (ev.ctrlKey || ev.altKey || ev.metaKey) return;
    if (ev.key === "Escape") {
      hideCard();
      return;
    }
    if (ev.key === "Enter" || ev.key === " ") {
      if (!cursor) return;
      ev.preventDefault();
      const b = root.getBoundingClientRect();
      const c = elOf.get(cursor).getBoundingClientRect();
      openFor(cursor.node, c.left - b.left, c.top - b.top);
      return;
    }
    const next = moveCursor((r) => kidsOf.get(r) || [], cursor, ev.key);
    if (next === null) return;
    ev.preventDefault();
    cursor = next;
    markCursor();
    showCursorCard();
  };
  // The card goes when the map loses the focus, and it comes back for the cursor when the focus returns by a key or from the menu (section 5, rule 7).
  let pressed = false;
  let touched = false; // the last press was a touch (a tap has no move to show the card)
  const onPress = (ev) => {
    pressed = true;
    touched = ev.pointerType === "touch";
  };
  const onFocus = () => {
    const byPointer = pressed;
    pressed = false;
    if (!byPointer) showCursorCard();
  };
  const onBlur = () => {
    pressed = false;
    hideCard();
  };
  map.addEventListener("pointermove", onMove);
  map.addEventListener("pointerleave", onLeave);
  map.addEventListener("click", onClick);
  map.addEventListener("keydown", onKey);
  map.addEventListener("pointerdown", onPress);
  map.addEventListener("focus", onFocus);
  map.addEventListener("blur", onBlur);

  // --- the size, the theme and the return to the page --------------------------------------------------------------------------------
  const observer = new ResizeObserver(schedule);
  observer.observe(map);
  const onTheme = () => {
    themed = true;
    schedule();
  };
  const onShown = () => build(); // 10.2a, rule 17: a panel that returns to the page draws in this task
  document.addEventListener("hune-theme", onTheme);
  document.addEventListener("hune-shown", onShown);
  const handle = {
    note,
    destroy() {
      destroyed = true;
      if (frame) cancelAnimationFrame(frame);
      frame = 0;
      observer.disconnect();
      document.removeEventListener("hune-theme", onTheme);
      document.removeEventListener("hune-shown", onShown);
      if (popup && popup.isConnected) closeMenu({ restoreFocus: false });
      root.remove();
    },
  };
  // The first build gives the first layout. An error of the layout goes to the frame as an exception, after the panel has removed what it added.
  try {
    build();
  } catch (e) {
    handle.destroy();
    throw e;
  }
  return handle;
}
