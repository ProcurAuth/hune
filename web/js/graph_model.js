// The pure model of the service graph panel (9.19m, 4.33k): the choice of the fields, the check of the rows, the nodes frame, the values
// of the nodes, the layered layout with its bands and columns, the width of an edge, the keyboard map, the texts and the caps. No DOM
// access: the Node tests load it (FE-115 to FE-119, FE-133).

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
/** The pad above the first node centre with bands, in px (9.19m section 4). */
export const GRAPH_BAND_TOP = 48;
/** The gap from the lowest slot of a band to the first slot of the next band, in px (9.19m section 2a). */
export const GRAPH_BAND_GAP = 112;
/** The head of the column titles, in px (9.19m section 2a). */
export const GRAPH_HEAD = 28;
/** The smallest scale of `fit_width`: a node stays 24 px wide (9.19m section 4, 9.26). */
export const GRAPH_MIN_SCALE = 0.75;
/** The names of the fields of the nodes frame, besides the colour field (9.19m section 1a). */
export const NODE_FIELDS = Object.freeze(["id", "title", "group", "rank", "rank_title"]);

const SOURCE_NAMES = new Set(["source"]);
const TARGET_NAMES = new Set(["target"]);

// --- the texts -----------------------------------------------------------------------------------------------------------------

/** A text of the data cut at `GRAPH_MESSAGE_CHARS` code points, for a message (9.19m section 1). */
export function cutMessage(text) {
  const points = Array.from(String(text));
  return points.length > GRAPH_MESSAGE_CHARS ? points.slice(0, GRAPH_MESSAGE_CHARS).join("") : points.join("");
}

/** The text of an id or a label on the picture: more than `max` code points (24) give the first `max - 1` and U+2026 (9.19m section 4). */
export function cutLabel(text, max = GRAPH_TEXT_CODE_POINTS) {
  const points = Array.from(String(text));
  return points.length > max ? `${points.slice(0, max - 1).join("")}…` : points.join("");
}

const plural = (n, word) => `${n.toLocaleString("en-US")} ${word}${n === 1 ? "" : "s"}`;

/** The name of the region: `<title>, graph with <n> nodes and <m> edges` (9.19m section 6). */
export function graphName(title, nodes, edges) {
  return `${title || "Untitled"}, graph with ${plural(nodes, "node")} and ${plural(edges, "edge")}`;
}

/**
 * The name of a node: `<text>, <value text>, <i> in, <o> out`, with `, group <group>` after the text of a node of a group. A node with no
 * value says `no value`. With no colour field the name has no value part.
 */
export function nodeName(id, valueText, inCount, outCount, withValue, group = null) {
  const value = withValue ? `, ${valueText === null || valueText === undefined || valueText === "" ? "no value" : valueText}` : "";
  return `${id}${group === null ? "" : `, group ${group}`}${value}, ${inCount} in, ${outCount} out`;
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
 * The fields of the graph (4.33k, 9.19m section 1). The result is `{ source, target, color, label, width }` (indexes, -1 for a name that
 * is `null` or absent and has no default), or `{ error }` with the exact text of the panel error.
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
  let width = -1;
  if (o.width_field !== undefined) {
    width = names.indexOf(o.width_field);
    if (width < 0) return { error: `No field has the name ${o.width_field}.` };
    if (!isNumberKind(fields[width])) return { error: `The field ${names[width]} must be a number field. Its kind is ${fields[width].kind}.` };
  }
  return { source: source.i, target: target.i, color, label, width };
}

/**
 * The fields of the nodes frame (9.19m section 1a): `{ id, title, group, rank, rank_title, color }` (indexes, -1 when absent), or `{ error }`.
 * A fixed name matches the name or the display name of a field in lower case. The colour field matches its display name. The list is closed.
 */
export function nodeFields(fields, names, colorName) {
  const at = { id: -1, title: -1, group: -1, rank: -1, rank_title: -1, color: -1 };
  const hasColor = colorName !== null && colorName !== undefined;
  for (let i = 0; i < fields.length; i++) {
    const own = String(fields[i].name).toLowerCase();
    const shown = String(names[i]).toLowerCase();
    const key = NODE_FIELDS.includes(own) ? own : NODE_FIELDS.includes(shown) ? shown : hasColor && names[i] === colorName ? "color" : null;
    if (key === null) {
      const list = hasColor ? `${NODE_FIELDS.join(", ")} and ${colorName}` : `${NODE_FIELDS.slice(0, -1).join(", ")} and rank_title`;
      return { error: `The nodes frame has the field ${cutMessage(names[i])}. Its fields can be ${list}.` };
    }
    if (at[key] >= 0) return { error: `The nodes frame has two fields ${cutMessage(key === "color" ? colorName : key)}.` };
    at[key] = i;
  }
  if (at.id < 0) return { error: "The nodes frame has no field id." };
  for (const key of ["id", "title", "group", "rank_title", "rank", "color"]) {
    const i = at[key];
    if (i < 0) continue;
    const number = key === "rank" || key === "color";
    if (number ? !isNumberKind(fields[i]) : fields[i].kind !== "text") {
      return { error: `The field ${cutMessage(names[i])} of the nodes frame must be a ${number ? "number" : "text"} field. Its kind is ${fields[i].kind}.` };
    }
  }
  if (at.rank_title >= 0 && at.rank < 0) return { error: "The field rank_title of the nodes frame needs the field rank." };
  return at;
}

const textAt = (field, r) => (isNullCell(field, r) ? "" : String(field.values[r]));

/**
 * The nodes of the nodes frame (9.19m section 1a). The rows are counted before a value is read: above `MAX_GRAPH_NODES` the result is
 * `{ limit: { kind: "nodes", n } }`. Else `{ error }` with the text of the first row that fails, or `{ nodes, titles }`. A node is
 * `{ id, title, group, rank, rankTitle, value, row }`: `title` and `group` are null when empty, `rank` is null with no rank field. `titles`
 * has the title of each rank ("" for none).
 */
export function readNodes(fields, names, rows, at) {
  if (rows > MAX_GRAPH_NODES) return { limit: { kind: "nodes", n: rows } };
  const seen = new Map();
  const titleOf = new Map();
  const nodes = [];
  const head = (r) => `Row ${r + 1} of the nodes: `;
  for (let r = 0; r < rows; r++) {
    const id = fields[at.id].values[r];
    if (id === null || id === undefined || id === "") return { error: `${head(r)}the field id is empty.` };
    if (seen.has(id)) return { error: `${head(r)}the node ${cutMessage(id)} is a second node. Row ${seen.get(id) + 1} has it.` };
    seen.set(id, r);
    let rank = null;
    let rankTitle = "";
    if (at.rank >= 0) {
      const f = fields[at.rank];
      if (isNullCell(f, r)) return { error: `${head(r)}the field rank is empty.` };
      rank = numberAt(f, r);
      if (!(Number.isInteger(rank) && rank >= 0 && rank < MAX_GRAPH_NODES)) {
        return { error: `${head(r)}the field rank has the value ${cutMessage(f.values[r])}. A rank is a whole number from 0 to ${MAX_GRAPH_NODES - 1}.` };
      }
      rankTitle = at.rank_title >= 0 ? textAt(fields[at.rank_title], r) : "";
      const before = titleOf.get(rank);
      if (before && before.text !== rankTitle) {
        return { error: `${head(r)}the rank ${rank} has the title ${cutMessage(rankTitle)}. Row ${before.row + 1} gives it the title ${cutMessage(before.text)}.` };
      }
      if (!before) titleOf.set(rank, { text: rankTitle, row: r });
    }
    let value = null;
    if (at.color >= 0 && !isNullCell(fields[at.color], r)) {
      value = numberAt(fields[at.color], r);
      if (!Number.isFinite(value)) return { error: `${head(r)}the field ${names[at.color]} has the value ${cutMessage(fields[at.color].values[r])}. It is not a number.` };
    }
    const title = at.title >= 0 ? textAt(fields[at.title], r) : "";
    const group = at.group >= 0 ? textAt(fields[at.group], r) : "";
    nodes.push({ id, title: title === "" ? null : title, group: group === "" ? null : group, rank, rankTitle, value, row: r });
  }
  const top = nodes.reduce((m, n) => Math.max(m, n.rank === null ? -1 : n.rank), -1);
  const titles = Array.from({ length: top + 1 }, (_, k) => (titleOf.has(k) ? titleOf.get(k).text : ""));
  return { nodes, titles };
}

/** The width of an edge in px (9.19m section 4, rule 5): 1.25 + 2.25 × sqrt(v / max), the rule of the service map of ClickHouse Dash. */
export const edgeWidth = (v, max) => (v === null || !(max > 0) ? 1.25 : 1.25 + 2.25 * Math.sqrt(v / max));

/** True when the cell of row `r` is `null` (a null cell, an absent cell, or a null of a number field). */
export const isNullCell = (field, r) => field.values[r] === null || field.values[r] === undefined || Boolean(field.nulls && field.nulls[r]);

/**
 * The edges of the graph (9.19m section 1). `names` are the display names of the fields, and `rows` is the number of rows. The result is one of these:
 * `{ limit: { kind: "edges", n } }` above `MAX_GRAPH_EDGES` rows (counted before an id is read), `{ limit: { kind: "nodes", n } }` above
 * `MAX_GRAPH_NODES` ids, `{ error }` with the text of the first row that fails, or `{ edges, ids }`. An edge is `{ source, target, row, value,
 * width }` (`value` and `width` are a number or null). `ids` are the distinct ids in the order of the code units. With `known` (the ids of the
 * nodes frame), an edge that names another id is an error (9.19m section 1a, rule 6).
 */
export function readGraph(fields, names, rows, which, known = null) {
  if (rows > MAX_GRAPH_EDGES) return { limit: { kind: "edges", n: rows } };
  const { source, target, color } = which;
  const wide = which.width === undefined ? -1 : which.width;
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
    let width = null;
    if (wide >= 0 && !isNullCell(fields[wide], r)) {
      width = numberAt(fields[wide], r);
      const text = cutMessage(fields[wide].values[r]);
      if (!Number.isFinite(width)) return { error: `Row ${r + 1}: the field ${names[wide]} has the value ${text}. It is not a number.` };
      if (width < 0) return { error: `Row ${r + 1}: the field ${names[wide]} has the value ${text}. A width needs a value of 0 or more.` };
    }
    if (known) {
      const lost = !known.has(s) ? s : !known.has(t) ? t : null;
      if (lost !== null) {
        return { error: `Row ${r + 1}: the edge ${cutMessage(s)} -> ${cutMessage(t)} names the node ${cutMessage(lost)}, and the nodes frame has no row for it.` };
      }
    }
    ids.add(s);
    ids.add(t);
    edges.push({ source: s, target: t, row: r, value, width });
  }
  if (!known && ids.size > MAX_GRAPH_NODES) return { limit: { kind: "nodes", n: ids.size } };
  return { edges, ids: known ? [...known.keys()].sort(cmp) : [...ids].sort(cmp) };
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
 * The layered layout of a set of edges (9.19m sections 2 and 2a). `edges` is a list of `[source, target]`. The result does not depend on the
 * order of the list. It is `{ nodes, reversed, layers, components, bands, top }`: a node is `{ id, rank, slot, comp, band, x, y }`, in the
 * picture order (the components or the bands, then the rank, then the slot), and `reversed` lists the back edges. `stats.reads` counts the
 * neighbour reads (FE-118). The options come from the nodes frame (section 1a): `ids` (all the nodes, also the nodes with no edge), `rank`
 * (a Map of the forced ranks), `group` (a Map of the groups, `null` for no group) and `head` (the px of the column titles). With `group`, a
 * band holds the nodes of one group, `comp` is 0 and `slot` counts in the column across the bands. `bands` lists `{ name, first, last }`:
 * the `y` of the first and the lowest slot of each band (`name` is null for the band of the nodes with no group). `top` is the pad above
 * the first node centre, with the head.
 */
export function layoutGraph(edges, stats = { reads: 0 }, opts = {}) {
  const fixed = opts.rank || null;
  const groupOf = opts.group || null;
  const ids = [...new Set([...(opts.ids || []), ...edges.flat()])].sort(cmp);
  const out = new Map(ids.map((i) => [i, []]));
  const und = new Map(ids.map((i) => [i, []]));
  for (const [s, t] of edges) {
    out.get(s).push(t);
    und.get(s).push(t);
    und.get(t).push(s);
  }
  for (const list of out.values()) list.sort(cmp);
  // The components: the connected parts when the direction does not count. A node with no edge is a component of one node.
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
  const rank = new Map();
  const reversed = [];
  if (fixed) {
    // A forced rank (section 2, rule 4): no search. An edge toward a lower rank is a back edge.
    for (const id of ids) rank.set(id, fixed.get(id));
    for (const [s, t] of edges) if (rank.get(t) < rank.get(s)) reversed.push([s, t]);
  }
  for (const members of fixed ? [] : comps) {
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
    for (const m of members) rank.set(m, 0);
    const queue = members.filter((m) => indegree.get(m) === 0);
    for (let q = 0; q < queue.length; q++) {
      const v = queue[q];
      for (const w of dag.get(v)) {
        rank.set(w, Math.max(rank.get(w), rank.get(v) + 1));
        indegree.set(w, indegree.get(w) - 1);
        if (indegree.get(w) === 0) queue.push(w);
      }
    }
  }
  // The blocks: the bands of the groups (section 2a), else the components. The band of the nodes with no group comes first.
  let blocks = comps;
  let names = comps.map(() => null);
  if (groupOf) {
    const byName = new Map();
    for (const id of ids) {
      const g = groupOf.get(id) ?? null;
      if (!byName.has(g)) byName.set(g, []);
      byName.get(g).push(id);
    }
    names = [...byName.keys()].sort((a, b) => (a === null ? -1 : b === null ? 1 : cmp(a, b)));
    blocks = names.map((g) => byName.get(g));
  }
  const blockOf = new Map();
  blocks.forEach((members, b) => members.forEach((m) => blockOf.set(m, b)));
  const counts = blocks.map((members) => members.reduce((n, m) => Math.max(n, rank.get(m) + 1), 0));
  const all = Math.max(0, ...counts);
  const layers = blocks.map((members, b) => {
    const list = Array.from({ length: counts[b] }, () => []);
    for (const m of members) list[rank.get(m)].push(m);
    return list;
  });
  // The neighbours of a node, one entry for each edge end, in the order of the ids.
  const nb = new Map(ids.map((m) => [m, []]));
  for (const m of ids) {
    for (const w of out.get(m)) {
      nb.get(m).push(w);
      nb.get(w).push(m);
    }
  }
  for (const list of nb.values()) list.sort(cmp);
  // The passes: the place of a node is b + (index + 0.5) / size, with b the number of its band (0 for the components, which never meet).
  const place = new Map();
  const base = (b) => (groupOf ? b : 0);
  const setPlace = (layer, b) => layer.forEach((m, i) => place.set(m, base(b) + (i + 0.5) / layer.length));
  layers.forEach((list, b) => list.forEach((layer) => setPlace(layer, b)));
  for (let pass = 0; pass < GRAPH_PASSES; pass++) {
    const down = pass % 2 === 0;
    const order = [];
    if (down) for (let r = 1; r < all; r++) order.push(r);
    else for (let r = all - 2; r >= 0; r--) order.push(r);
    for (const r of order) {
      layers.forEach((list, b) => {
        // A component keeps the bounds of its own layers, so its passes are the passes of a graph of that component alone.
        const count = groupOf ? all : counts[b];
        if (down ? r >= count : r > count - 2) return;
        const layer = list[r];
        if (!layer) return;
        const key = new Map();
        const index = new Map();
        layer.forEach((m, i) => {
          index.set(m, i);
          const near = nb.get(m);
          stats.reads += near.length;
          let sum = 0;
          let n = 0;
          for (const w of near) {
            if (down ? rank.get(w) < r : rank.get(w) > r) {
              sum += place.get(w);
              n += 1;
            }
          }
          key.set(m, n ? sum / n : place.get(m));
        });
        layer.sort((a, c) => key.get(a) - key.get(c) || index.get(a) - index.get(c));
        setPlace(layer, b);
      });
    }
  }
  const nodes = [];
  const bands = [];
  let top = 0;
  layers.forEach((list, b) => {
    let height = 0;
    for (const layer of list) height = Math.max(height, layer.length);
    list.forEach((layer, r) =>
      layer.forEach((m, i) =>
        nodes.push({ id: m, rank: r, slot: i, comp: groupOf ? 0 : b, band: b, x: r * GRAPH_LAYER_GAP, y: top + (i + (height - layer.length) / 2) * GRAPH_SLOT_GAP }),
      ),
    );
    bands.push({ name: names[b], first: top, last: top + (height - 1) * GRAPH_SLOT_GAP });
    top += (height - 1) * GRAPH_SLOT_GAP + (groupOf ? GRAPH_BAND_GAP : GRAPH_COMP_GAP);
  });
  if (groupOf) {
    // With bands, a slot counts in the column across the bands, in the order of y (section 6, rule 4).
    const next = new Map();
    for (const n of nodes) {
      n.slot = next.get(n.rank) || 0;
      next.set(n.rank, n.slot + 1);
    }
  }
  return { nodes, reversed, layers: all, components: comps.length, bands: groupOf ? bands : [], top: (opts.head || 0) + (groupOf ? GRAPH_BAND_TOP : GRAPH_PAD_TOP) };
}

/** The size of the SVG for a layout: `{ width, height }` in px (9.19m section 4). */
export function graphSize(layout) {
  let maxY = 0;
  for (const n of layout.nodes) maxY = Math.max(maxY, n.y);
  return { width: layout.layers * GRAPH_LAYER_GAP, height: maxY + (layout.top ?? GRAPH_PAD_TOP) + GRAPH_PAD_BOTTOM };
}

/** The centre of a node on the picture: the layout place plus the pads. `top` is the `top` of the layout. */
export const nodeCentre = (n, top = GRAPH_PAD_TOP) => ({ x: GRAPH_PAD_X + n.x, y: top + n.y });

/** The boxes of the bands on the picture (9.19m section 2a, rule 5): `{ name, x, y, w, h }`, for the bands that have a group. */
export function bandBoxes(layout, width) {
  return layout.bands.filter((b) => b.name !== null).map((b) => ({ name: b.name, x: 8, y: layout.top + b.first - 40, w: width - 16, h: b.last - b.first + 100 }));
}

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
