// The pure model of the service graph panel (9.19m, 4.33k): the choice of the fields, the check of the rows, the values of the nodes, the
// layered layout, the keyboard map, the texts and the caps. No DOM access: the Node tests load it (FE-115 to FE-119).

import { numberAt } from "./geo_model.js";

/** The most rows (edges) of the data of one graph (4.35). Above it the panel draws nothing and shows a message. */
export const MAX_GRAPH_EDGES = 1000;
/** The most distinct ids (nodes) of one graph (4.35). Above it the panel draws nothing and shows a message. */
export const MAX_GRAPH_NODES = 200;
/** The passes of the order of the nodes in a layer (4.35, 9.19m section 2). */
export const GRAPH_PASSES = 24;
/** The most rows of one card (4.35). */
export const MAX_GRAPH_CARD_ROWS = 32;
/** The gap between two layers, in px (9.19m section 2). */
export const GRAPH_LAYER_GAP = 176;
/** The gap between two slots of a layer, in px. */
export const GRAPH_SLOT_GAP = 72;
/** The gap between two components, in px. */
export const GRAPH_COMP_GAP = 72;
/** The pad on each side of the nodes, in px (9.19m section 4). */
export const GRAPH_PAD_X = 88;
/** The pad above the first node centre, in px. */
export const GRAPH_PAD_TOP = 32;
/** The pad under the last node centre, in px. */
export const GRAPH_PAD_BOTTOM = 72;
/** The radius of a node, in px. */
export const GRAPH_NODE_RADIUS = 16;
/** The most code points of a label, an id or an edge label on the picture (9.19m section 4). */
export const GRAPH_TEXT_CODE_POINTS = 24;
/** The most characters of a text of the data in a message (9.19m section 1). */
export const GRAPH_MESSAGE_CHARS = 120;

const SOURCE_NAMES = new Set(["source"]);
const TARGET_NAMES = new Set(["target"]);

// --- the texts -----------------------------------------------------------------------------------------------------------------

/** A text of the data cut at `GRAPH_MESSAGE_CHARS` code points, for a message (9.19m section 1). */
export function cutMessage(text) {
  const points = Array.from(String(text));
  return points.length > GRAPH_MESSAGE_CHARS ? points.slice(0, GRAPH_MESSAGE_CHARS).join("") : points.join("");
}

/** The text of an id or a label on the picture: more than 24 code points give the first 23 and the character U+2026 (9.19m section 4). */
export function cutLabel(text) {
  const points = Array.from(String(text));
  return points.length > GRAPH_TEXT_CODE_POINTS ? `${points.slice(0, GRAPH_TEXT_CODE_POINTS - 1).join("")}…` : points.join("");
}

const plural = (n, word) => `${n.toLocaleString("en-US")} ${word}${n === 1 ? "" : "s"}`;

/** The name of the region: `<title>, graph with <n> nodes and <m> edges` (9.19m section 6). */
export function graphName(title, nodes, edges) {
  return `${title || "Untitled"}, graph with ${plural(nodes, "node")} and ${plural(edges, "edge")}`;
}

/** The name of a node: `<id>, <value text>, <i> in, <o> out`. A node with no value says `no value`. With no colour field the name has no value part. */
export function nodeName(id, valueText, inCount, outCount, withValue) {
  const value = withValue ? `, ${valueText === null || valueText === undefined || valueText === "" ? "no value" : valueText}` : "";
  return `${id}${value}, ${inCount} in, ${outCount} out`;
}

/** The message of a cap (9.19m section 7): `kind` is `edges` or `nodes`. */
export function limitMessage(kind, n) {
  const max = kind === "edges" ? MAX_GRAPH_EDGES : MAX_GRAPH_NODES;
  return `Too many ${kind}: ${n.toLocaleString("en-US")}. The limit is ${max.toLocaleString("en-US")}.`;
}

// --- the fields ----------------------------------------------------------------------------------------------------------------

const isNumberKind = (f) => f.kind === "number" || f.kind === "number_text";

function findField(fields, names, chosen, defaults) {
  if (chosen !== null && chosen !== undefined) {
    const i = names.indexOf(chosen);
    return i < 0 ? -1 : i;
  }
  return fields.findIndex((f, i) => defaults.has(String(f.name).toLowerCase()) || defaults.has(String(names[i]).toLowerCase()));
}

/**
 * The fields of the graph (4.33k, 9.19m section 1). The result is `{ source, target, color, label }` (indexes, -1 for a name that is
 * `null` and has no default), or `{ error }` with the exact text of the panel error.
 */
export function graphFields(fields, names, o) {
  const pick = (chosen, defaults, word) => {
    const i = findField(fields, names, chosen, defaults);
    if (i >= 0) return { i };
    if (chosen !== null && chosen !== undefined) return { error: `No field has the name ${chosen}.` };
    return { error: `The data has no ${word} field: name it ${word}, or choose the field in the options.` };
  };
  const source = pick(o.source_field, SOURCE_NAMES, "source");
  if (source.error) return { error: source.error };
  const target = pick(o.target_field, TARGET_NAMES, "target");
  if (target.error) return { error: target.error };
  for (const i of [source.i, target.i]) {
    if (fields[i].kind !== "text") return { error: `The field ${names[i]} must be a text field. Its kind is ${fields[i].kind}.` };
  }
  let color = -1;
  if (o.color_field !== null && o.color_field !== undefined) {
    color = names.indexOf(o.color_field);
    if (color < 0) return { error: `No field has the name ${o.color_field}.` };
    if (!isNumberKind(fields[color])) return { error: `The field ${names[color]} must be a number field. Its kind is ${fields[color].kind}.` };
  }
  let label = -1;
  if (o.label_field !== null && o.label_field !== undefined) {
    label = names.indexOf(o.label_field);
    if (label < 0) return { error: `No field has the name ${o.label_field}.` };
  }
  if (source.i === target.i) return { error: `The source field and the target field are the same field: ${names[source.i]}.` };
  return { source: source.i, target: target.i, color, label };
}

/** True when the cell of row `r` is `null` (a null cell, an absent cell, or a null of a number field). */
export const isNullCell = (field, r) => field.values[r] === null || field.values[r] === undefined || Boolean(field.nulls && field.nulls[r]);

/**
 * The edges of the graph (9.19m section 1). `names` are the display names of the fields, and `rows` is the number of rows. The result is one of these:
 * `{ limit: { kind: "edges", n } }` above `MAX_GRAPH_EDGES` rows (counted before an id is read), `{ limit: { kind: "nodes", n } }` above
 * `MAX_GRAPH_NODES` ids, `{ error }` with the text of the first row that fails, or `{ edges, ids }`. An edge is `{ source, target, row, value }`
 * (`value` is a number or null). `ids` are the distinct ids in the order of the code units.
 */
export function readGraph(fields, names, rows, which) {
  if (rows > MAX_GRAPH_EDGES) return { limit: { kind: "edges", n: rows } };
  const { source, target, color } = which;
  const seen = new Map();
  const ids = new Set();
  const edges = [];
  for (let r = 0; r < rows; r++) {
    for (const i of [source, target]) {
      const v = fields[i].values[r];
      if (v === null || v === undefined || v === "") return { error: `Row ${r + 1}: the field ${names[i]} is empty.` };
    }
    const s = fields[source].values[r];
    const t = fields[target].values[r];
    if (s === t) return { error: `Row ${r + 1}: the edge ${cutMessage(s)} -> ${cutMessage(t)} goes from a node to itself.` };
    let targets = seen.get(s);
    if (!targets) seen.set(s, (targets = new Map()));
    if (targets.has(t)) return { error: `Row ${r + 1}: the edge ${cutMessage(s)} -> ${cutMessage(t)} is a second edge. Row ${targets.get(t) + 1} has it.` };
    targets.set(t, r);
    let value = null;
    if (color >= 0 && !isNullCell(fields[color], r)) {
      value = numberAt(fields[color], r);
      if (!Number.isFinite(value)) {
        return { error: `Row ${r + 1}: the field ${names[color]} has the value ${cutMessage(fields[color].values[r])}. It is not a number.` };
      }
    }
    ids.add(s);
    ids.add(t);
    edges.push({ source: s, target: t, row: r, value });
  }
  if (ids.size > MAX_GRAPH_NODES) return { limit: { kind: "nodes", n: ids.size } };
  return { edges, ids: [...ids].sort(cmp) };
}

// --- the values ------------------------------------------------------------------------------------------------------------------

/** The value of each node: the largest value of the edges that end at it. A null value does not count. A node with no value is absent from the map. */
export function nodeValues(edges) {
  const out = new Map();
  for (const e of edges) {
    if (e.value === null) continue;
    const old = out.get(e.target);
    if (old === undefined || e.value > old) out.set(e.target, e.value);
  }
  return out;
}

/** The number of edges that end (`inCount`) and start (`outCount`) at each id. */
export function degrees(edges) {
  const inCount = new Map();
  const outCount = new Map();
  for (const e of edges) {
    inCount.set(e.target, (inCount.get(e.target) || 0) + 1);
    outCount.set(e.source, (outCount.get(e.source) || 0) + 1);
  }
  return { inCount, outCount };
}

// --- the layout --------------------------------------------------------------------------------------------------------------------

/** The order of the code units (the comparison `a < b` of JavaScript). */
export const cmp = (a, b) => (a < b ? -1 : a > b ? 1 : 0);

/**
 * The layered layout of a set of edges (9.19m section 2). `edges` is a list of `[source, target]`. The result does not depend on the order of
 * the list. It is `{ nodes, reversed, layers, components }`: a node is `{ id, rank, slot, comp, x, y }`, in the picture order (the order of the
 * components, then the rank, then the slot), and `reversed` lists the back edges. `stats.reads` counts the neighbour reads (FE-118).
 */
export function layoutGraph(edges, stats = { reads: 0 }) {
  const ids = [...new Set(edges.flat())].sort(cmp);
  const out = new Map(ids.map((i) => [i, []]));
  const und = new Map(ids.map((i) => [i, []]));
  for (const [s, t] of edges) {
    out.get(s).push(t);
    und.get(s).push(t);
    und.get(t).push(s);
  }
  for (const list of out.values()) list.sort(cmp);
  // The components: the connected parts when the direction does not count.
  const comp = new Map();
  const comps = [];
  for (const id of ids) {
    if (comp.has(id)) continue;
    const members = [];
    const stack = [id];
    comp.set(id, comps.length);
    while (stack.length) {
      const v = stack.pop();
      members.push(v);
      for (const w of und.get(v)) {
        if (!comp.has(w)) {
          comp.set(w, comps.length);
          stack.push(w);
        }
      }
    }
    comps.push(members.sort(cmp));
  }
  comps.sort((a, b) => b.length - a.length || cmp(a[0], b[0]));
  const nodes = [];
  const reversed = [];
  let top = 0;
  let layerCount = 0;
  comps.forEach((members, ci) => {
    const set = new Set(members);
    // The back edges: a depth-first search in the order of the ids. An edge to a node on the stack is a back edge.
    const state = new Map();
    const dag = new Map(members.map((m) => [m, []]));
    const visit = (v) => {
      state.set(v, 1);
      for (const w of out.get(v)) {
        if (state.get(w) === 1) {
          reversed.push([v, w]);
          dag.get(w).push(v);
        } else {
          dag.get(v).push(w);
          if (!state.has(w)) visit(w);
        }
      }
      state.set(v, 2);
    };
    for (const m of members) if (!state.has(m)) visit(m);
    // The rank: the longest path that ends at the node.
    const indegree = new Map(members.map((m) => [m, 0]));
    for (const list of dag.values()) for (const w of list) indegree.set(w, indegree.get(w) + 1);
    const rank = new Map(members.map((m) => [m, 0]));
    const queue = members.filter((m) => indegree.get(m) === 0);
    for (let q = 0; q < queue.length; q++) {
      const v = queue[q];
      for (const w of dag.get(v)) {
        rank.set(w, Math.max(rank.get(w), rank.get(v) + 1));
        indegree.set(w, indegree.get(w) - 1);
        if (indegree.get(w) === 0) queue.push(w);
      }
    }
    let count = 0;
    for (const m of members) count = Math.max(count, rank.get(m) + 1);
    const layers = Array.from({ length: count }, () => []);
    for (const m of members) layers[rank.get(m)].push(m);
    // The neighbours of a node, one entry for each edge end, in the order of the ids.
    const nb = new Map(members.map((m) => [m, []]));
    for (const m of members) {
      for (const w of out.get(m)) {
        if (set.has(w)) {
          nb.get(m).push(w);
          nb.get(w).push(m);
        }
      }
    }
    for (const list of nb.values()) list.sort(cmp);
    // The passes: the place of a node in its layer is (index + 0.5) / size.
    const place = new Map();
    const setPlace = (layer) => layer.forEach((m, i) => place.set(m, (i + 0.5) / layer.length));
    layers.forEach(setPlace);
    for (let pass = 0; pass < GRAPH_PASSES; pass++) {
      const down = pass % 2 === 0;
      const order = [];
      if (down) for (let r = 1; r < count; r++) order.push(r);
      else for (let r = count - 2; r >= 0; r--) order.push(r);
      for (const r of order) {
        const key = new Map();
        const index = new Map();
        layers[r].forEach((m, i) => {
          index.set(m, i);
          const list = nb.get(m);
          stats.reads += list.length;
          let sum = 0;
          let n = 0;
          for (const w of list) {
            if (down ? rank.get(w) < r : rank.get(w) > r) {
              sum += place.get(w);
              n += 1;
            }
          }
          key.set(m, n ? sum / n : place.get(m));
        });
        layers[r].sort((a, b) => key.get(a) - key.get(b) || index.get(a) - index.get(b));
        setPlace(layers[r]);
      }
    }
    let height = 0;
    for (const layer of layers) height = Math.max(height, layer.length);
    layers.forEach((layer, r) =>
      layer.forEach((m, i) =>
        nodes.push({ id: m, rank: r, slot: i, comp: ci, x: r * GRAPH_LAYER_GAP, y: top + (i + (height - layer.length) / 2) * GRAPH_SLOT_GAP }),
      ),
    );
    top += (height - 1) * GRAPH_SLOT_GAP + GRAPH_COMP_GAP;
    layerCount = Math.max(layerCount, count);
  });
  return { nodes, reversed, layers: layerCount, components: comps.length };
}

/** The size of the SVG for a layout: `{ width, height }` in px (9.19m section 4). */
export function graphSize(layout) {
  let maxY = 0;
  for (const n of layout.nodes) maxY = Math.max(maxY, n.y);
  return { width: layout.layers * GRAPH_LAYER_GAP, height: maxY + GRAPH_PAD_TOP + GRAPH_PAD_BOTTOM };
}

/** The centre of a node on the picture: the layout place plus the pads. */
export const nodeCentre = (n) => ({ x: GRAPH_PAD_X + n.x, y: GRAPH_PAD_TOP + n.y });

// --- the keys --------------------------------------------------------------------------------------------------------------------

/** The neighbours of each node (the nodes at the other end of any edge, in any direction), as sets of indexes into `nodes`. */
export function neighbourSets(nodes, edges) {
  const at = new Map(nodes.map((n, i) => [n.id, i]));
  const sets = nodes.map(() => new Set());
  for (const e of edges) {
    const a = at.get(e.source);
    const b = at.get(e.target);
    sets[a].add(b);
    sets[b].add(a);
  }
  return sets;
}

/**
 * The target of a key from the node `i` (9.19m section 6): an index into `nodes` (the picture order), or -1 for a key with no target.
 * `sets` comes from `neighbourSets`.
 */
export function nextNode(nodes, sets, i, key) {
  const n = nodes[i];
  switch (key) {
    case "Home":
      return 0;
    case "End":
      return nodes.length - 1;
    case "ArrowUp":
    case "ArrowDown": {
      const slot = n.slot + (key === "ArrowDown" ? 1 : -1);
      return nodes.findIndex((m) => m.comp === n.comp && m.rank === n.rank && m.slot === slot);
    }
    case "ArrowLeft":
    case "ArrowRight": {
      const right = key === "ArrowRight";
      let best = -1;
      for (const j of sets[i]) {
        const m = nodes[j];
        if (right ? m.rank <= n.rank : m.rank >= n.rank) continue;
        if (best < 0) best = j;
        else {
          const b = nodes[best];
          const better = right ? m.rank < b.rank || (m.rank === b.rank && m.slot < b.slot) : m.rank > b.rank || (m.rank === b.rank && m.slot < b.slot);
          if (better) best = j;
        }
      }
      return best;
    }
    default:
      return -1;
  }
}
