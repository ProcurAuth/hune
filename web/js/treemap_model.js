// The rules of the treemap panel (9.19l, 4.33j): the fields, the rows, the tree, the caps, the colour of a tile, the groups of "Others",
// the fit of the labels, the text and the place of the card, and the keys. The groups, the fit and the card are a port of the size map of
// ClickHouse Dash (`app_explorer_treemap.js`). Pure module: no DOM access. `treemap_layout.js` places the cells. `panels/treemap.js` draws.
import { fieldColorValue, fillOf, resolveFill } from "./colors.js";
import { stepText } from "./timeline_model.js";

// The caps of 4.35 (9.19l, section 4). They are constants of the page, not keys of the configuration.
export const MAX_TREEMAP_ROWS = 5000;
export const MAX_TREEMAP_NODES = 10000;
export const MAX_TREEMAP_DEPTH = 8;
// The bounds of a size above 0 (9.19l, section 1, rule 9). The layout squares the sums of sizes. Inside the bounds the squares and the sums of all the rows
// stay finite and above 0, so the same proportions give the same picture. A size outside the bounds is an error of the row.
export const MIN_SIZE = 1e-60;
export const MAX_SIZE = 1e60;
// The message of a layout that has a rectangle with no finite edge (9.19l, section 2): the sizes have a ratio that the arithmetic cannot hold.
export const LAYOUT_ERROR = "The sizes are too far apart to draw.";
// The share of the total under which a node joins the "Others" of its parent (9.19l, section 2, rule 3): 1 % of the total, at each level.
export const OTHER_SHARE = 0.01;
// The offset of the card from its anchor, and its margin to the edge of the window (9.19l, section 5, rule 2).
export const CARD_OFFSET = 12;
export const CARD_MARGIN = 8;
// The tiles that the hidden description names, and the characters of a path in it (9.19l, section 6, rule 1).
export const DESCRIBED_TILES = 20;
export const DESCRIBED_PATH_CHARS = 120;
// The nodes that the hook `data-treemap` lists (9.19l, section 12).
export const HOOK_NODES = 2000;

const num = (n) => n.toLocaleString("en-US");

/** The message of the state `data-limit` for a count of rows above the cap, or null (9.19l, section 4, rule 1). */
export function rowsLimit(rows) {
  return rows > MAX_TREEMAP_ROWS ? `Too many rows: ${num(rows)}. The limit is ${num(MAX_TREEMAP_ROWS)}. Group the rows in the SQL.` : null;
}

const isNumberKind = (f) => f.kind === "number" || f.kind === "number_text";

/**
 * The fields of the treemap (9.19l, section 1, rules 2 to 4). `names` are the display names of `fields`. Returns the indices
 * `label`, `size`, `color`, `group` (-1: none) and `extra` (the indices of `label_fields`). An error of the fields is an `Error`
 * with the message of the table.
 */
export function pickFields(fields, names, o) {
  const find = (name) => names.indexOf(name);
  const label = o.label_field === null ? fields.findIndex((f) => f.kind === "text") : find(o.label_field);
  const size = o.size_field === null ? fields.findIndex(isNumberKind) : find(o.size_field);
  const color = o.color_field === null ? fields.findIndex(isNumberKind) : find(o.color_field);
  const group = o.group_field === null ? -1 : find(o.group_field);
  if (label < 0 && o.label_field === null) throw new Error("The data has no text field: add a text column for the label, or choose the field in the options.");
  if (size < 0 && o.size_field === null) throw new Error("The data has no number field: add a number column for the size, or choose the field in the options.");
  if (color < 0 && o.color_field === null) throw new Error("The data has no number field: add a number column for the color, or choose the field in the options.");
  for (const [name, at] of [[o.label_field, label], [o.size_field, size], [o.color_field, color], [o.group_field, group], ...o.label_fields.map((n) => [n, find(n)])]) {
    if (name !== null && at < 0) throw new Error(`No field has the name ${name}.`);
  }
  if (fields[label].kind !== "text") throw new Error(`The label field ${names[label]} is not a text field.`);
  if (!isNumberKind(fields[size])) throw new Error(`The size field ${names[size]} is not a number field.`);
  if (!isNumberKind(fields[color])) throw new Error(`The color field ${names[color]} is not a number field.`);
  if (group >= 0 && fields[group].kind !== "text" && !isNumberKind(fields[group])) throw new Error(`The group field ${names[group]} is not a text or number field.`);
  return { label, size, color, group, extra: o.label_fields.map(find) };
}

// The text of the group of a row, or null for no group (rule 6). A number reads as its text form (9.12).
function groupOf(field, row) {
  if (field.kind === "text") {
    const v = field.values[row];
    return v === null || v === undefined || v === "" ? null : v;
  }
  if (field.kind === "number_text") {
    const v = field.values[row];
    return v === null || v === undefined || v === "" ? null : String(v);
  }
  const v = field.values[row];
  return v === undefined || Number.isNaN(v) ? null : String(v);
}

// The size of a row: a number, or NaN for no size (rule 9).
function sizeOf(field, row) {
  const v = field.kind === "number" ? field.values[row] : field.num[row];
  return v === undefined || v === null ? NaN : v;
}

// The number of occurrences of `sep` in `text`, with no overlap, and with no part made (rule 8).
function countOf(text, sep) {
  let n = 0;
  let at = text.indexOf(sep);
  while (at !== -1) {
    n += 1;
    at = text.indexOf(sep, at + sep.length);
  }
  return n;
}

/**
 * Builds the tree of the treemap from the rows (9.19l, section 1, rules 5 to 15, and section 4). `fields`, `names` and `o` are those of the
 * panel, and `rows` is the count of rows. The result is `{ limit, root, stats, at }` (`at` is the result of `pickFields`, or null above the cap of the rows): `limit` is the message of the state `data-limit`, or
 * null; `root` is a node `{ name, path, value, children, parent, table, row }` (a tile has `row` and no children, `row` is the 0-based
 * row); `stats` has `rows`, `tiles`, `groups`, `levels` and `none` and `zero` (the rows that are not tiles). An error of the data is an
 * `Error` with the exact message, and the panel draws nothing.
 */
export function buildTree(fields, names, o, rows) {
  const limit = rowsLimit(rows);
  const stats = { rows, tiles: 0, groups: 0, levels: 0, none: 0, zero: 0 };
  const root = { name: "", path: "", value: 0, children: [], parent: null, table: new Map(), row: -1, depth: 0 };
  if (limit !== null) return { limit, root, stats, at: null };
  const at = pickFields(fields, names, o);
  const labelField = fields[at.label];
  const sizeField = fields[at.size];
  const groupField = at.group >= 0 ? fields[at.group] : null;
  const sep = o.path_separator;
  let nodes = 0;
  for (let row = 0; row < rows; row++) {
    const n = row + 1;
    const label = labelField.values[row];
    if (label === null || label === undefined || label === "") throw new Error(`Row ${n} has no label in the field ${names[at.label]}.`);
    const size = sizeOf(sizeField, row);
    if (size === Infinity || size === -Infinity || size < 0) throw new Error(`Row ${n} has the size ${String(size)}. A size must be 0 or more and finite.`);
    if (Number.isNaN(size)) {
      stats.none += 1;
      continue;
    }
    if (size === 0) {
      stats.zero += 1;
      continue;
    }
    if (size < MIN_SIZE || size > MAX_SIZE) throw new Error(`Row ${n} has the size ${String(size)}. A size above 0 must be from 1e-60 to 1e60.`);
    const group = groupField ? groupOf(groupField, row) : null;
    const levels = (group === null ? 0 : 1) + (sep === null ? 1 : countOf(label, sep) + 1);
    if (levels > MAX_TREEMAP_DEPTH) return { limit: `Row ${n} has ${levels} levels. The limit is ${MAX_TREEMAP_DEPTH}.`, root, stats, at };
    const parts = sep === null ? [label] : label.split(sep);
    if (parts.some((p) => p === "")) throw new Error(`Row ${n}: the label ${label} has an empty part.`);
    if (group !== null) parts.unshift(group);
    let node = root;
    for (let i = 0; i < parts.length; i++) {
      const last = i === parts.length - 1;
      const path = parts.slice(0, i + 1).join("/");
      let child = node.table.get(parts[i]);
      if (child === undefined) {
        nodes += 1;
        if (nodes > MAX_TREEMAP_NODES) return { limit: `The tree has more than ${num(MAX_TREEMAP_NODES)} tiles and groups. The limit is ${num(MAX_TREEMAP_NODES)}.`, root, stats, at };
        child = { name: parts[i], path, value: 0, children: [], parent: node, table: new Map(), row: last ? row : -1, depth: node.depth + 1 };
        node.table.set(parts[i], child);
        node.children.push(child);
      } else if (last && child.row >= 0) {
        throw new Error(`Row ${n} repeats the tile ${path}. Each tile needs its own label.`);
      } else if (last || child.row >= 0) {
        throw new Error(`Row ${n}: the tile ${path} has a size and also has sub-tiles.`);
      }
      node = child;
    }
    node.value = size;
    stats.tiles += 1;
    stats.levels = Math.max(stats.levels, parts.length);
  }
  // The value of a group is the sum of the values of its children, added in the order of the rows (rule 13). `tiles` counts the tiles under
  // a group, for its label and its card.
  const total = (node) => {
    if (node.row >= 0) {
      node.tiles = 1;
      return node.value;
    }
    let sum = 0;
    let tiles = 0;
    for (const c of node.children) {
      sum += total(c);
      tiles += c.tiles;
    }
    node.value = sum;
    node.tiles = tiles;
    return sum;
  };
  total(root);
  stats.groups = nodes - stats.tiles;
  return { limit: null, root, stats, at };
}

/** The message of the error for a layout that has a rectangle with an edge that is not finite (9.19l, section 2), or null when all the edges are finite. */
export function layoutError(cells) {
  for (const r of cells) if (![r.x, r.y, r.w, r.h].every(Number.isFinite)) return LAYOUT_ERROR;
  return null;
}

/** The note of the rows that are not tiles (9.19l, section 1, rule 12), or the empty text. */
export function skipNote({ none, zero }) {
  if (!none && !zero) return "";
  const verb = (n) => (n === 1 ? "row has" : "rows have");
  return `${num(none)} ${verb(none)} no size and ${num(zero)} ${verb(zero)} the size 0. They are not drawn.`;
}

/**
 * The colour of a tile (9.19l, section 3, rules 6 and 8): the fill of the display of the colour value in a theme. The page tints the cell
 * with it. A value with no colour (`null`, `NaN`) takes the base step of the thresholds, the fixed colour with the mode `fixed` and the
 * colour of the series with `palette` (`slot`). `shown` is a result of `makeDisplay`, `config` the config of the colour field.
 */
export function tileFill(shown, config, dark, slot = 0) {
  const fill = fillOf(shown, dark);
  if (fill !== null && fill !== undefined) return fill;
  const mode = config && config.color ? config.color.mode : "thresholds";
  // A value with no colour keeps the colour of the mode that does not read the value: the fixed colour, the colour of the series.
  if (mode === "fixed" && config.color.fixed) return resolveFill(config.color.fixed, dark);
  if (mode === "palette") return resolveFill(fieldColorValue(config, NaN, { seriesIndex: slot, dark }), dark);
  const steps = config && config.thresholds && config.thresholds.steps;
  return steps && steps.length ? resolveFill(steps[0].color, dark) : resolveFill("text", dark);
}

/**
 * The items of the scale in the legend (9.19l, section 3, rule 11): `{ text, color }` for each step of the thresholds of the colour field,
 * with the texts of the Grafana legend (`< 70%`, `70%+`). Another colour mode, or fewer than two steps, gives no item.
 */
export function scaleItems(config) {
  const mode = config && config.color ? config.color.mode : "thresholds";
  const steps = config && config.thresholds ? config.thresholds.steps : null;
  if (mode !== "thresholds" || !steps || steps.length < 2) return [];
  return steps.map((st, i) => ({ text: stepText(config, i), color: st.color }));
}

// ---- the groups of "Others" (materializeTreemap of ClickHouse Dash) ------------------------------------------------------------------

/**
 * The tree that the page draws (9.19l, section 2, rule 3). `root` is the result of `buildTree`. A node is
 * `{ name, path, value, kind, row, tiles, members, memberKind, scope, children }`, with the kind `tile`, `group` or `other`.
 * - The threshold is 1 % of the value of the root, at each level. A child below it joins one node "Others" of its parent. "Others" has
 *   the exact sum, the count of its members (`members`) and the kind of the last member (`memberKind`). It never opens.
 * - A level with one child that is a group with children takes the children of that group. A level with one tile, or with one group
 *   that has no children, becomes that node with the value of the level. A level with "Others" alone loses it: the parent already
 *   gives the totals. The root keeps "Others" alone, because no cell of the panel gives the totals of the root.
 * The function makes new nodes. It does not change `root`.
 */
export function groupTree(root) {
  const threshold = root.value * OTHER_SHARE;
  const make = (node, kind) => ({ name: node.name, path: node.path, value: node.value, kind, row: node.row, tiles: node.tiles || 0, members: 0, memberKind: "", scope: "", children: [] });
  const visit = (node, isRoot = false) => {
    if (node.row >= 0) return make(node, "tile");
    const result = make(node, "group");
    const visible = [];
    let other = 0;
    let members = 0;
    let memberKind = "tile";
    for (const child of node.children) {
      if (!(child.value > 0)) continue;
      if (child.value >= threshold) {
        visible.push(visit(child));
        continue;
      }
      other += child.value;
      members += 1;
      memberKind = child.row >= 0 ? "tile" : "group";
    }
    if (other > 0) visible.push({ name: "Others", path: node.path ? `${node.path}/Others` : "Others", value: other, kind: "other", row: -1, tiles: 0, members, memberKind, scope: node.path, children: [] });
    // The largest first; equal values keep the order of the rows, and "Others" comes after them (the sort is stable).
    visible.sort((a, b) => b.value - a.value);
    while (visible.length === 1) {
      const only = visible[0];
      if (only.kind === "group" && only.children.length > 0) {
        visible.splice(0, 1, ...only.children);
        continue;
      }
      if (only.kind !== "other") return { ...only, children: [], value: result.value, tiles: result.tiles };
      if (isRoot) break;
      visible.length = 0;
    }
    result.children = visible;
    return result;
  };
  return visit(root, true);
}

// ---- the labels (fitTreemapLabels of ClickHouse Dash) --------------------------------------------------------------------------------

/**
 * The form of the label of a cell (9.19l, section 3, rule 4). `entry` is an entry of `layoutTreemap`. The result is
 * `{ mode, meta, sliver }`: `mode` is `full`, `compact`, `tiny`, `vertical`, `hidden`, `other-inline` or `other-compact` (the last two
 * are for "Others" only). `meta` is false when the page hides the second item of the line of details (the count of a group or of
 * "Others"). `sliver` is true for a cell with no label: the page marks its left edge.
 */
export function labelMode(entry) {
  const { w } = entry;
  const height = entry.branch && entry.header > 0 ? entry.header : entry.h;
  const kind = entry.node.kind;
  if (kind === "other") {
    // Under 29 px the two lines of the compact form and the inset of 3 px do not fit: the label takes one line, so it is never cut.
    if ((w >= 180 && height < 38) || height < 29) return { mode: "other-inline", meta: true, sliver: false };
    if (w < 150 || height < 58) return { mode: "other-compact", meta: true, sliver: false };
    return { mode: "full", meta: true, sliver: false };
  }
  if (kind === "group") {
    if (w < 40 && height >= 48) return { mode: "vertical", meta: false, sliver: false };
    const mode = w < 82 || height < 38 ? "tiny" : w < 140 || height < 52 ? "compact" : "full";
    return { mode, meta: !(w < 220 || height < 70 || entry.branch), sliver: false };
  }
  if (w < 64 || height < 28) {
    if (w >= 12 && height >= 48) return { mode: "vertical", meta: false, sliver: false };
    return { mode: "hidden", meta: true, sliver: true };
  }
  if (w < 82 || height < 38) return { mode: "tiny", meta: false, sliver: false };
  if (w < 140 || height < 52) return { mode: "compact", meta: false, sliver: false };
  return { mode: "full", meta: !(w < 220 || height < 70), sliver: false };
}

/**
 * True when the colour value of a tile can show after its size (9.19l, section 3, rule 4): in the full and the compact forms. The panel then
 * measures the line, and a value that does not fit whole does not show (`cutValues`). A value is never cut.
 */
export const tileMetaShown = (mode) => mode === "full" || mode === "compact";

/** The values that a line cuts: each element of `metas` (shown) whose text is wider than its box. The caller reads all, then hides. */
export const cutValues = (metas) => metas.filter((m) => !m.hidden && m.scrollWidth > m.clientWidth);

// ---- the texts of the card -----------------------------------------------------------------------------------------------------------

/** A share as a percent with three significant digits (format.percent of ClickHouse Dash): "21.2%", "8.48%", "100%", "<0.1%", "0%". */
export function percentText(ratio) {
  const p = ratio * 100;
  if (!Number.isFinite(p)) return "";
  if (p === 0) return "0%";
  if (Math.abs(p) < 0.1) return p > 0 ? "<0.1%" : ">-0.1%";
  const abs = Math.abs(p);
  const digits = abs >= 100 ? 0 : abs >= 10 ? 1 : 2;
  let text = abs.toFixed(digits);
  if (digits) {
    while (text.endsWith("0")) text = text.slice(0, -1);
    if (text.endsWith(".")) text = text.slice(0, -1);
  }
  return `${p < 0 ? "-" : ""}${text}%`;
}

/** A count with its word: "1 tile", "95 tiles", "1,200 groups". */
export const countText = (n, word) => `${num(n)} ${n === 1 ? word : `${word}s`}`;

/** The second item of the details of a node: the count of the tiles of a group, the count of the members of "Others", or "" for a tile. */
export function metaText(node) {
  if (node.kind === "other") return countText(node.members, node.memberKind || "tile");
  if (node.kind === "group") return countText(node.tiles, "tile");
  return "";
}

/**
 * The card of a node (placeTooltip of ClickHouse Dash, 9.19l, section 5, rule 3): `{ title, line, rows }`. The title is the path, or
 * `Others in <path>`. The line joins the size text, the count of `metaText` and the share of the total with " · ". `rows` has one
 * `{ name, text }` for the colour field when it is not the size field, then one for each extra field with a value (`extras`, in the
 * order of `label_fields`). A group and "Others" have no row.
 */
export function cardOf(node, sizeText, total, extras = []) {
  const title = node.kind === "other" ? (node.scope ? `Others in ${node.scope}` : "Others") : node.path;
  const bits = [sizeText, metaText(node), percentText(total > 0 ? node.value / total : 0)].filter(Boolean);
  const rows = node.kind === "tile" ? extras.filter((e) => !e.empty).map((e) => ({ name: e.name, text: e.text })) : [];
  return { title, line: [...new Set(bits)].join(" · "), rows };
}

/**
 * The place of the card (place of ClickHouse Dash, side bottom, align start): the anchor is a point in the window, `w` and `h` the size of
 * the card, `vw` and `vh` the size of the window. The card goes `CARD_OFFSET` px under the anchor, or above it when it has no room under it
 * and more room above. It stays `CARD_MARGIN` px inside the window.
 */
export function cardPlace(ax, ay, w, h, vw, vh) {
  const fitsBelow = ay + CARD_OFFSET + h <= vh - CARD_MARGIN;
  const fitsAbove = ay - CARD_OFFSET - h >= CARD_MARGIN;
  const above = !fitsBelow && (fitsAbove || ay > vh - ay);
  const top = above ? ay - CARD_OFFSET - h : ay + CARD_OFFSET;
  const x = Math.max(CARD_MARGIN, Math.min(vw - w - CARD_MARGIN, ax));
  const y = Math.max(CARD_MARGIN, Math.min(vh - h - CARD_MARGIN, top));
  return { x: Math.round(x), y: Math.round(y) };
}

// ---- the keys ------------------------------------------------------------------------------------------------------------------------

/**
 * The next cursor after a key (9.19l, section 6, rules 2 and 3). `kids(entry)` gives the drawn children of a branch in the order of the
 * layout, and `kids(null)` the cells of the first level. `cursor` is an entry or null. The result is an entry, the same entry when the key
 * has no move, or null for a key that is not a cursor key.
 */
export function moveCursor(kids, cursor, key) {
  if (!["ArrowRight", "ArrowLeft", "ArrowDown", "ArrowUp", "Home", "End"].includes(key)) return null;
  const first = kids(null);
  if (cursor === null) return first.length ? first[0] : null;
  const siblings = kids(cursor.parent);
  const at = siblings.indexOf(cursor);
  if (key === "ArrowRight") return siblings[Math.min(at + 1, siblings.length - 1)];
  if (key === "ArrowLeft") return siblings[Math.max(at - 1, 0)];
  if (key === "Home") return siblings[0];
  if (key === "End") return siblings[siblings.length - 1];
  if (key === "ArrowDown") return kids(cursor).length ? kids(cursor)[0] : cursor;
  return cursor.parent === null ? cursor : cursor.parent;
}

/** The tiles of a tree from `buildTree`, in the order of the rows. */
export function tilesOf(root) {
  const out = [];
  const visit = (node) => {
    if (node.row >= 0) out.push(node);
    else for (const c of node.children) visit(c);
  };
  visit(root);
  return out.sort((a, b) => a.row - b.row);
}

/** The 20 largest tiles of the tree (stable for equal sizes) as the sentences of the hidden description (9.19l, section 6, rule 1). */
export function describeTiles(root, textOf) {
  const cut = (s) => (s.length > DESCRIBED_PATH_CHARS ? `${s.slice(0, DESCRIBED_PATH_CHARS)}...` : s);
  return tilesOf(root)
    .map((node, index) => ({ node, index }))
    .sort((a, b) => b.node.value - a.node.value || a.index - b.index)
    .slice(0, DESCRIBED_TILES)
    .map(({ node }) => `${cut(node.path)}: ${textOf(node)}`);
}

const two = (v) => Math.round(v * 100) / 100;

/**
 * The JSON of the hook `data-treemap` (9.19l, section 12). `cells` are the entries of the layout. `colourOf` gives the colour of the value
 * of a tile, or "" for a group and "Others". The numbers of a cell have two decimals, as the style of the cell.
 */
export function hookOf(stats, size, tiling, cells, labels, colourOf) {
  const nodes = cells.slice(0, HOOK_NODES).map((r) => [r.node.path, two(r.x), two(r.y), two(r.w), two(r.h), r.node.kind, colourOf(r.node)]);
  const out = {
    rows: stats.rows, tiles: stats.tiles, groups: stats.groups, levels: stats.levels, skipped: { none: stats.none, zero: stats.zero },
    w: size.w, h: size.h, tiling, labels, cells: cells.length, others: cells.filter((r) => r.node.kind === "other").length, nodes,
  };
  if (cells.length > HOOK_NODES) out.cut = true;
  return out;
}
