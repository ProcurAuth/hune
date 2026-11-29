// The rules of the treemap panel (9.19l, 4.33j): the fields, the rows, the tree, the caps, the colour of a tile and the pure parts of the
// card, the keys and the hit test. Pure module: no DOM access. `treemap_layout.js` places the tiles. `panels/treemap.js` draws.
import { fieldColorValue, fillOf, readableTextOn, resolveFill } from "./colors.js";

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
// The geometry of a label (9.19l, section 3, rule 4): 10 px on each side, 20 px to the baseline, 30 px of height.
export const LABEL_SIDE = 10;
export const LABEL_BASELINE = 20;
export const LABEL_HEIGHT = 30;
// The largest corner radius of a rectangle, and the offset of the card from the pointer (9.19l, sections 3 and 5).
export const MAX_RADIUS = 6;
export const CARD_OFFSET = 10;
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
  // The value of a group is the sum of the values of its children, added in the order of the rows (rule 13).
  const total = (node) => {
    if (node.row >= 0) return node.value;
    let sum = 0;
    for (const c of node.children) sum += total(c);
    node.value = sum;
    return sum;
  };
  total(root);
  stats.groups = nodes - stats.tiles;
  return { limit: null, root, stats, at };
}

/** The message of the error for a layout that has a rectangle with an edge that is not finite (9.19l, section 2), or null when all the edges are finite. */
export function layoutError(rects) {
  for (const r of rects) if (![r.x, r.y, r.w, r.h].every(Number.isFinite)) return LAYOUT_ERROR;
  return null;
}

/** The note of the rows that are not tiles (9.19l, section 1, rule 12), or the empty text. */
export function skipNote({ none, zero }) {
  if (!none && !zero) return "";
  const verb = (n) => (n === 1 ? "row has" : "rows have");
  return `${num(none)} ${verb(none)} no size and ${num(zero)} ${verb(zero)} the size 0. They are not drawn.`;
}

/**
 * The fill of a tile (9.19l, section 3, rules 6 and 8): the fill of the display of the colour value in a theme. A value with no colour
 * (`null`, `NaN`) takes the base step of the thresholds, the fixed colour with the mode `fixed` and the colour of the series with `palette` (`slot`). `shown` is a result of `makeDisplay`, `config` the config of the colour field.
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

/** The ink of a tile label: the black or the white of the best contrast with the fill (9.19l, section 3, rule 5). */
export const tileInk = (fill) => readableTextOn(fill);

/** The corner radius of a rectangle (9.19l, section 3, rule 3). */
export const cornerRadius = (w, h) => Math.min(MAX_RADIUS, w / 2, h / 2);

/** True when the label of a node shows (9.19l, section 3, rule 4): `textWidth` is the measured width of the text. */
export const labelFits = (textWidth, w, h) => textWidth + 2 * LABEL_SIDE < w && LABEL_HEIGHT < h;

/** The place of the card (9.19l, section 5, rule 2): 10 px right and below the pointer, flipped at an edge of the panel. */
export function cardPlace(px, py, cardW, cardH, w, h) {
  const x = px + CARD_OFFSET + cardW > w ? Math.max(0, px - CARD_OFFSET - cardW) : px + CARD_OFFSET;
  const y = py + CARD_OFFSET + cardH > h ? Math.max(0, py - CARD_OFFSET - cardH) : py + CARD_OFFSET;
  return { x: Math.round(x), y: Math.round(y) };
}

/**
 * The rows of the card of a node (9.19l, section 5, rule 3): `{ title, rows }`. A group has its name and no row. A tile has one row for
 * the size text, and one row for each extra field that has a value. `sizeText` is the text of the size, `extras` the list
 * `{ name, text, empty }` of the extra fields in the order of `label_fields`.
 */
export function cardOf(node, sizeName, sizeText, extras) {
  if (node.row < 0) return { title: node.name, rows: [] };
  return { title: node.name, rows: [{ name: sizeName, text: sizeText }, ...extras.filter((e) => !e.empty).map((e) => ({ name: e.name, text: e.text }))] };
}

/**
 * The deepest node whose rectangle holds the point (9.19l, section 5, rule 1). `rects` is the list of the layout, depth first: a node comes
 * after its parent, and two nodes of one parent never overlap, so the last match is the deepest. A rectangle with no area holds no point.
 */
export function hitNode(rects, x, y) {
  for (let i = rects.length - 1; i >= 0; i--) {
    const r = rects[i];
    if (x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h) return r;
  }
  return null;
}

/**
 * The next cursor after a key (9.19l, section 6, rules 2 and 3). `order(node)` gives the children of a node in the order of the layout.
 * `cursor` is a node or null. The result is a node, or the same node when the key has no move, or null for a key that is not a cursor key.
 */
export function moveCursor(root, order, cursor, key) {
  if (!["ArrowRight", "ArrowLeft", "ArrowDown", "ArrowUp", "Home", "End"].includes(key)) return null;
  const first = order(root);
  if (cursor === null) return first.length ? first[0] : null;
  const siblings = order(cursor.parent);
  const at = siblings.indexOf(cursor);
  if (key === "ArrowRight") return siblings[Math.min(at + 1, siblings.length - 1)];
  if (key === "ArrowLeft") return siblings[Math.max(at - 1, 0)];
  if (key === "Home") return siblings[0];
  if (key === "End") return siblings[siblings.length - 1];
  if (key === "ArrowDown") return cursor.row < 0 ? order(cursor)[0] : cursor;
  return cursor.parent === root ? cursor : cursor.parent;
}

/** The tiles in the order of the layout (depth first), for the hidden description. */
export function tilesOf(rects) {
  return rects.filter((r) => r.node.row >= 0);
}

/** The 20 largest tiles (stable for equal sizes) as the sentences of the hidden description (9.19l, section 6, rule 1). */
export function describeTiles(rects, textOf) {
  const cut = (s) => (s.length > DESCRIBED_PATH_CHARS ? `${s.slice(0, DESCRIBED_PATH_CHARS)}...` : s);
  return tilesOf(rects)
    .map((r, index) => ({ r, index }))
    .sort((a, b) => b.r.node.value - a.r.node.value || a.index - b.index)
    .slice(0, DESCRIBED_TILES)
    .map(({ r }) => `${cut(r.node.path)}: ${textOf(r.node)}`);
}

/**
 * The JSON of the hook `data-treemap` (9.19l, section 12): `fillOfNode` gives the CSS colour of a node.
 */
export function hookOf(stats, size, tiling, rects, labels, fillOfNode) {
  const nodes = rects.slice(0, HOOK_NODES).map((r) => [r.node.path, r.x, r.y, r.w, r.h, r.node.row >= 0 ? "tile" : "group", fillOfNode(r.node)]);
  const out = {
    rows: stats.rows, tiles: stats.tiles, groups: stats.groups, levels: stats.levels, skipped: { none: stats.none, zero: stats.zero },
    w: size.w, h: size.h, tiling, labels, nodes,
  };
  if (rects.length > HOOK_NODES) out.cut = true;
  return out;
}
