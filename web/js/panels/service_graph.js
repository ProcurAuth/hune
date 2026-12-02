// The service graph panel (9.19m, 4.33k): the edges of one frame as arrows between round nodes. The pure module graph_model.js holds the check of the
// frame, the layered layout, the keys and the caps. This module draws one SVG at its natural size in a scroll region, with a card for the node or the
// edge under the pointer or the keyboard focus, and the links of a node in a pinned card.
//
// Safety rules (D116): each text of the data goes in with `textContent`, a link has its `href` set by a property, an id of the data is never an `id`
// attribute (the DOM uses the numbers of the nodes and of the edges), and the panel makes no timer, no frame callback and no listener on `window`
// or `document`. The colours of both themes are in the picture as two CSS variables, and the sheet picks one, so a change of the theme needs no redraw.
import { buildLink } from "../links.js";
import { makeDisplay } from "../display.js";
import { el } from "../ui.js";
import { maxRows } from "../queries.js";
import {
  GRAPH_NODE_RADIUS, MAX_GRAPH_CARD_ROWS, cutLabel, degrees, graphFields, graphName, graphSize, isNullCell, layoutGraph, limitMessage, neighbourSets,
  nextNode, nodeCentre, nodeName, nodeValues, readGraph,
} from "../graph_model.js";

const SVG_NS = "http://www.w3.org/2000/svg";
const ARROW_LENGTH = 8;
const ARROW_HALF_WIDTH = 3;
const RING_RADIUS = 21;
// The text baselines under the node centre (9.19m section 4).
const ID_BASELINE = 36;
const VALUE_BASELINE = 52;
const CARD_GAP = 12;
const POINTER_GAP = 10;
const KEYS = new Set(["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Home", "End"]);

// What a draw keeps for the next draw of the same panel (9.19m section 10): the active node, the pinned card and the scroll position, by id.
// The table holds at most one entry for each panel of the document (200 panels), and an entry holds ids of the data that the last draw had.
const kept = new Map();
const MAX_KEPT = 200;

const svgNode = (tag, attrs = {}) => {
  const node = document.createElementNS(SVG_NS, tag);
  for (const [name, value] of Object.entries(attrs)) node.setAttribute(name, String(value));
  return node;
};

function toggleClass(node, name, on) {
  const list = String(node.getAttribute("class") || "").split(/\s+/).filter(Boolean);
  const has = list.includes(name);
  if (on && !has) list.push(name);
  else if (!on && has) list.splice(list.indexOf(name), 1);
  else return;
  node.setAttribute("class", list.join(" "));
}

// The two colours of a display result: the dark and the light theme. A colour that does not depend on the theme beyond the shade has one value.
function colourPair(shown) {
  if (!shown || !shown.mark) return null;
  return { dark: shown.mark, light: typeof shown.light === "string" ? shown.light : shown.mark };
}

function paint(node, pair) {
  if (!pair) return;
  node.style.setProperty("--sg-dark", pair.dark);
  node.style.setProperty("--sg-light", pair.light);
}

// The path of an edge: a cubic curve with horizontal tangents from the circle of the source to the base of the arrowhead, and the arrowhead (9.19m section 4).
function edgeGeometry(a, b) {
  const dir = b.x > a.x ? 1 : -1;
  const x1 = a.x + GRAPH_NODE_RADIUS * dir;
  const tip = b.x - GRAPH_NODE_RADIUS * dir;
  const xe = tip - ARROW_LENGTH * dir;
  const xm = (x1 + xe) / 2;
  return {
    line: `M${x1} ${a.y}C${xm} ${a.y} ${xm} ${b.y} ${xe} ${b.y}`,
    arrow: `M${tip} ${b.y}L${xe} ${b.y - ARROW_HALF_WIDTH}L${xe} ${b.y + ARROW_HALF_WIDTH}Z`,
    mid: { x: (x1 + xe) / 2, y: (a.y + b.y) / 2 },
  };
}

// Draws a panel of type `service_graph` in `host` (9.19m). An error of the data goes to the frame as an exception. A cap gives the state `data-limit`
// and a message, with no picture. The return value is the handle of the frame: `state` and `destroy`.
export function render(host, ctx) {
  const { panel, fields, names, zone } = ctx;
  const id = panel.id;
  const which = graphFields(fields, names, panel.options);
  if (which.error) throw new Error(which.error);
  const read = readGraph(fields, names, maxRows(fields), which);
  if (read.error) throw new Error(read.error);
  if (read.limit) {
    const note = el("p", { class: "panel-limit", role: "note", text: limitMessage(read.limit.kind, read.limit.n), dataset: { testid: `graph-${id}-note` } });
    const root = el("div", { class: "sg sg--limit", dataset: { testid: `graph-${id}` } }, note);
    host.append(root);
    host.dataset.graph = JSON.stringify({ nodes: 0, edges: 0, layers: 0, components: 0, ms: 0, limit: read.limit.kind, order: [] });
    return { state: "data-limit", destroy: () => root.remove() };
  }
  const { edges } = read;
  const t0 = performance.now();
  const layout = layoutGraph(edges.map((e) => [e.source, e.target]));
  const ms = Math.round((performance.now() - t0) * 100) / 100;
  const { nodes } = layout;
  const at = new Map(nodes.map((n, i) => [n.id, i]));
  const sets = neighbourSets(nodes, edges);
  const values = nodeValues(edges);
  const { inCount, outCount } = degrees(edges);
  const displays = fields.map((f) => makeDisplay(f, { zone }));
  const colourDisplay = which.color >= 0 ? displays[which.color] : null;
  // A mapping with a text and no colour keeps the colour of the colour mode (9.17): the colour comes from the same field with no mapping.
  const plainDisplay = colourDisplay ? makeDisplay({ ...fields[which.color], config: { ...fields[which.color].config, mappings: [] } }, { zone }) : null;
  const tinted = (shown, plain) => (shown.mapped && !shown.mark ? { ...shown, mark: plain.mark, light: plain.light } : shown);
  const colourShown = (row) => tinted(colourDisplay(row), plainDisplay(row));
  const withValue = which.color >= 0;
  const valueShown = (n) => (values.has(n.id) && colourDisplay ? tinted(colourDisplay.valueDisplay(values.get(n.id), null), plainDisplay.valueDisplay(values.get(n.id), null)) : null);
  const centres = nodes.map(nodeCentre);
  const size = graphSize(layout);

  // --- the elements ------------------------------------------------------------------------------------------------------------
  const root = el("div", { class: "sg", role: "group", "aria-label": graphName(ctx.title ?? panel.title, nodes.length, edges.length), dataset: { testid: `graph-${id}` } });
  const svg = svgNode("svg", { class: "sg__svg", width: size.width, height: size.height, viewBox: `0 0 ${size.width} ${size.height}`, focusable: "false" });
  const edgeLayer = svgNode("g", { class: "sg__edges", "aria-hidden": "true" });
  const nodeLayer = svgNode("g", { class: "sg__nodes" });
  const card = el("div", { class: "sg__card", hidden: true, dataset: { testid: `graph-${id}-card` } });
  svg.append(edgeLayer, nodeLayer);
  root.append(svg, card);
  host.append(root);

  const edgeEls = [];
  edges.forEach((e, k) => {
    const a = centres[at.get(e.source)];
    const b = centres[at.get(e.target)];
    const geo = edgeGeometry(a, b);
    const g = svgNode("g", { class: "sg__edge", "data-edge": k });
    g.dataset.testid = `graph-${id}-edge-${k}`;
    g.dataset.edge = String(k);
    const shown = colourDisplay && e.value !== null ? colourShown(e.row) : null;
    paint(g, colourPair(shown));
    g.append(svgNode("path", { class: "sg__hit", d: geo.line }), svgNode("path", { class: "sg__line", d: geo.line }), svgNode("path", { class: "sg__arrow", d: geo.arrow }));
    if (which.label >= 0 && !isNullCell(fields[which.label], e.row)) {
      const text = displays[which.label](e.row).text;
      if (text !== "") {
        const label = svgNode("text", { class: "sg__edge-label", x: geo.mid.x, y: geo.mid.y, "text-anchor": "middle", "dominant-baseline": "central" });
        label.textContent = cutLabel(text);
        g.append(label);
      }
    }
    edgeLayer.append(g);
    edgeEls.push(g);
  });

  const keptState = kept.get(`${typeof ctx.linkContext === "function" ? ctx.linkContext().dashboardUid : ""}|${ctx.key ?? id}`) || {};
  let active = at.has(keptState.active) ? at.get(keptState.active) : 0;
  const nodeEls = nodes.map((n, i) => {
    const c = centres[i];
    const shown = valueShown(n);
    const g = svgNode("g", {
      class: "sg__node", role: "button", tabindex: i === active ? "0" : "-1", "aria-expanded": "false",
      "aria-label": nodeName(n.id, shown ? shown.text : null, inCount.get(n.id) || 0, outCount.get(n.id) || 0, withValue),
    });
    g.dataset.testid = `graph-${id}-node-${i}`;
    g.dataset.node = String(i);
    const hasValue = shown !== null;
    paint(g, hasValue ? colourPair(shown) : null);
    const circle = svgNode("circle", { class: `sg__circle${hasValue ? "" : " sg__circle--none"}`, cx: c.x, cy: c.y, r: GRAPH_NODE_RADIUS });
    const ring = svgNode("circle", { class: "sg__ring", cx: c.x, cy: c.y, r: RING_RADIUS });
    const label = svgNode("text", { class: "sg__id", x: c.x, y: c.y + ID_BASELINE, "text-anchor": "middle" });
    label.textContent = cutLabel(n.id);
    g.append(ring, circle, label);
    if (hasValue && shown.text !== "") {
      const line = svgNode("text", { class: "sg__value", x: c.x, y: c.y + VALUE_BASELINE, "text-anchor": "middle" });
      line.textContent = shown.text;
      g.append(line);
    }
    nodeLayer.append(g);
    return g;
  });

  // --- the dim of the nodes that are not near ----------------------------------------------------------------------------------
  let nearKey = "";
  function setNear(kind, k) {
    const key = k < 0 ? "" : `${kind}${k}`;
    if (key === nearKey) return;
    nearKey = key;
    toggleClass(root, "sg--dim", k >= 0);
    const nearNodes = new Set();
    const nearEdges = new Set();
    if (kind === "node" && k >= 0) {
      nearNodes.add(k);
      sets[k].forEach((j) => nearNodes.add(j));
      edges.forEach((e, m) => {
        if (at.get(e.source) === k || at.get(e.target) === k) nearEdges.add(m);
      });
    } else if (kind === "edge" && k >= 0) {
      nearEdges.add(k);
      nearNodes.add(at.get(edges[k].source));
      nearNodes.add(at.get(edges[k].target));
    }
    nodeEls.forEach((g, i) => toggleClass(g, "is-near", nearNodes.has(i)));
    edgeEls.forEach((g, m) => toggleClass(g, "is-near", nearEdges.has(m)));
  }

  // --- the card ----------------------------------------------------------------------------------------------------------------
  let shownCard = "";
  let pinned = -1;
  const rowEl = (name, value, strong = false) =>
    el("div", { class: `sg__row${strong ? " sg__row--strong" : ""}` }, el("span", { class: "sg__name", text: name }), el("span", { class: "sg__cell", text: value }));
  // The text of the value of an edge in a row of a node card: empty for an edge with no value. `no_value` never applies (9.19m section 3).
  const colourText = (e) => (colourDisplay && e.value !== null ? colourDisplay(e.row).text : "");

  function nodeRows(i) {
    const n = nodes[i];
    const rows = [[n.id, "", true]];
    const shown = valueShown(n);
    if (shown) rows.push([names[which.color], shown.text, false]);
    rows.push(["In", String(inCount.get(n.id) || 0), false], ["Out", String(outCount.get(n.id) || 0), false]);
    for (const e of edges) if (e.target === n.id) rows.push([`<-${e.source}`, colourText(e), false]);
    for (const e of edges) if (e.source === n.id) rows.push([`->${e.target}`, colourText(e), false]);
    return rows;
  }
  function edgeRows(k) {
    const e = edges[k];
    const rows = [];
    fields.forEach((f, i) => {
      if (f.config && f.config.hide_from && f.config.hide_from.tooltip) return;
      rows.push([names[i], e.row < f.values.length ? (isNullCell(f, e.row) ? "null" : displays[i](e.row).text) : "", false]);
    });
    return rows;
  }
  function links(i) {
    const defs = fields[which.source].config.links || [];
    const lctx = {
      ...(typeof ctx.linkContext === "function" ? ctx.linkContext() : {}),
      rawValue: nodes[i].id,
      displayText: nodes[i].id,
      fieldName: names[which.source],
      valueTime: null,
      valueNumeric: "",
      rowValue: () => "",
    };
    const out = [];
    for (const def of defs) {
      const built = buildLink(def, lctx);
      if (built.href === null) {
        console.warn(`The link "${built.title}" of the field ${names[which.source]} has a URL that is not permitted.`);
        continue;
      }
      const a = el("a", { class: "sg__link", text: built.title });
      a.href = built.href;
      if (built.target_blank) {
        a.target = "_blank";
        a.rel = "noopener noreferrer";
      }
      out.push(a);
    }
    return out;
  }
  function fillCard(kind, k, withLinks) {
    card.replaceChildren();
    const rows = kind === "node" ? nodeRows(k) : edgeRows(k);
    rows.slice(0, MAX_GRAPH_CARD_ROWS).forEach(([name, value, strong]) => card.append(rowEl(name, value, strong)));
    if (rows.length > MAX_GRAPH_CARD_ROWS) card.append(el("div", { class: "sg__more", text: `${(rows.length - MAX_GRAPH_CARD_ROWS).toLocaleString("en-US")} more` }));
    if (kind === "node" && withLinks) for (const a of links(k)) card.append(el("div", { class: "sg__row" }, a));
  }
  // The place of the card inside the visible part of the region: a pointer card 10 px right of and under the pointer, a focus card 12 px right of
  // the node or of the middle of the edge. The card moves to the other side of the point when it would pass the edge of the region.
  function place(x, y, dx, dy) {
    if (card.hidden) return;
    const w = root.clientWidth || 0;
    const h = root.clientHeight || 0;
    const left = root.scrollLeft || 0;
    const top = root.scrollTop || 0;
    const cw = card.offsetWidth || 0;
    const ch = card.offsetHeight || 0;
    const px = x + dx + cw > left + w ? Math.max(left, x - dx - cw) : x + dx;
    const py = y + dy + ch > top + h ? Math.max(top, y - ch - Math.abs(dy)) : y + dy;
    card.style.left = `${Math.round(px)}px`;
    card.style.top = `${Math.round(py)}px`;
  }
  const anchorOf = (kind, k) => {
    if (kind === "node") return { x: centres[k].x + GRAPH_NODE_RADIUS, y: centres[k].y };
    const e = edges[k];
    return edgeGeometry(centres[at.get(e.source)], centres[at.get(e.target)]).mid;
  };
  function hideCard() {
    shownCard = "";
    card.hidden = true;
    card.replaceChildren();
    setNear("none", -1);
  }
  function showCard(kind, k, point) {
    const key = `${kind}${k}${pinned === k && kind === "node" ? "p" : ""}`;
    if (key !== shownCard) {
      shownCard = key;
      fillCard(kind, k, kind === "node" && pinned === k);
      card.hidden = false;
      setNear(kind, k);
    }
    const p = point || anchorOf(kind, k);
    if (point) place(p.x, p.y, POINTER_GAP, POINTER_GAP);
    else place(p.x, p.y, CARD_GAP, -GRAPH_NODE_RADIUS);
  }
  function pin(i) {
    if (pinned >= 0) nodeEls[pinned].setAttribute("aria-expanded", "false");
    pinned = i;
    if (i >= 0) nodeEls[i].setAttribute("aria-expanded", "true");
    shownCard = "";
    keptState.pinned = i >= 0 ? nodes[i].id : null;
    if (i >= 0) showCard("node", i);
    else hideCard();
  }

  // --- the events: one listener of each kind on the root -----------------------------------------------------------------------
  const walk = (target, name) => {
    for (let t = target; t && t !== root; t = t.parentNode || t.parent) if (t.dataset && t.dataset[name] !== undefined) return Number(t.dataset[name]);
    return -1;
  };
  const local = (ev) => {
    const b = root.getBoundingClientRect();
    return { x: ev.clientX - b.left + (root.scrollLeft || 0), y: ev.clientY - b.top + (root.scrollTop || 0) };
  };
  const onMove = (ev) => {
    if (pinned >= 0) return;
    const node = walk(ev.target, "node");
    if (node >= 0) return showCard("node", node, local(ev));
    const edge = walk(ev.target, "edge");
    if (edge >= 0) return showCard("edge", edge, local(ev));
    if (!root.contains || !root.contains(document.activeElement)) hideCard();
  };
  const onLeave = () => {
    if (pinned >= 0) return;
    if (root.contains && root.contains(document.activeElement)) {
      const f = walk(document.activeElement, "node");
      if (f >= 0) return showCard("node", f);
    }
    hideCard();
  };
  const onClick = (ev) => {
    const node = walk(ev.target, "node");
    if (node < 0) return;
    pin(pinned === node ? -1 : node);
  };
  const setActive = (i) => {
    if (i === active) return;
    nodeEls[active].setAttribute("tabindex", "-1");
    nodeEls[i].setAttribute("tabindex", "0");
    active = i;
    keptState.active = nodes[i].id;
  };
  const onFocusIn = (ev) => {
    const node = walk(ev.target, "node");
    if (node < 0) return;
    setActive(node);
    if (pinned >= 0 && pinned !== node) pin(-1);
    if (pinned < 0) showCard("node", node);
  };
  const onFocusOut = (ev) => {
    const to = ev.relatedTarget;
    if (to && root.contains && root.contains(to)) return;
    if (pinned < 0) hideCard();
  };
  const onKey = (ev) => {
    if (ev.ctrlKey || ev.altKey || ev.metaKey) return;
    const i = walk(ev.target, "node");
    if (i < 0) return;
    if (KEYS.has(ev.key)) {
      const j = nextNode(nodes, sets, i, ev.key);
      // A key with no target does nothing, and the browser keeps its default (the region scrolls).
      if (j < 0) return;
      setActive(j);
      nodeEls[j].focus();
    } else if (ev.key === "Enter" || ev.key === " ") pin(pinned === i ? -1 : i);
    else if (ev.key === "Escape") {
      if (pinned >= 0) pin(-1);
      else hideCard();
    } else return;
    ev.preventDefault();
  };
  root.addEventListener("pointermove", onMove);
  root.addEventListener("pointerleave", onLeave);
  root.addEventListener("click", onClick);
  root.addEventListener("keydown", onKey);
  root.addEventListener("focusin", onFocusIn);
  root.addEventListener("focusout", onFocusOut);

  // --- the state that a new draw keeps -----------------------------------------------------------------------------------------
  if (at.has(keptState.pinned)) pin(at.get(keptState.pinned));
  if (typeof keptState.left === "number") root.scrollLeft = keptState.left;
  if (typeof keptState.top === "number") root.scrollTop = keptState.top;
  if (keptState.focused && typeof nodeEls[active].focus === "function") nodeEls[active].focus();
  keptState.active = nodes[active].id;
  const keptKey = `${typeof ctx.linkContext === "function" ? ctx.linkContext().dashboardUid : ""}|${ctx.key ?? id}`;
  kept.delete(keptKey);
  kept.set(keptKey, keptState);
  while (kept.size > MAX_KEPT) kept.delete(kept.keys().next().value);

  host.dataset.graph = JSON.stringify({
    nodes: nodes.length, edges: edges.length, layers: layout.layers, components: layout.components, ms, limit: null,
    order: nodes.map((n, i) => [i, n.rank, n.slot, n.x, n.y]),
  });
  return {
    destroy() {
      keptState.left = root.scrollLeft || 0;
      keptState.top = root.scrollTop || 0;
      keptState.focused = Boolean(root.contains && root.contains(document.activeElement));
      root.remove();
    },
  };
}
