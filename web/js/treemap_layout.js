// The layout of the treemap (9.19l, section 2, FE-110): a port of the size map of ClickHouse Dash (`app_explorer_treemap.js`).
// Pure module: no DOM access. `treemap_model.js` gives it the tree after the groups of "Others" (`groupTree`).
//
// A node is an object with a number `value`, a `kind` ("tile", "group" or "other") and an array `children`. The function does not
// change a node and does not keep a reference to it between two calls.

/** The five tilings of the option `tiling` (9.19l, section 2). `squarify` is the tiling of ClickHouse Dash. */
export const TILINGS = Object.freeze(["squarify", "binary", "dice", "slice", "slice_dice"]);

/**
 * The geometry of ClickHouse Dash (9.19l, section 2, rule 1). `gap` is the space between two cells, at most 4 % of a side. A group opens
 * (a branch) when it is `branchWidth` wide, or `narrowWidth` wide and `narrowHeight` high, and `branchHeight` high, at a depth below
 * `maxDepth`. A branch has a header of `header` px (less when it is less than `headerRoom` above the header) and `inset` px inside.
 * "Others" is a strip at the bottom, at least `otherInlineHeight` high (`otherStackedHeight` below `otherInlineWidth`), and it leaves
 * `minRegular` px to the other cells.
 */
export const GEOMETRY = Object.freeze({
  gap: 2, gapShare: 0.04, header: 26, headerRoom: 30, inset: 2, maxDepth: 5,
  branchWidth: 80, narrowWidth: 36, narrowHeight: 160, branchHeight: 84,
  otherInlineHeight: 26, otherStackedHeight: 34, otherInlineWidth: 180, minRegular: 30,
});

const EPSILON = Number.EPSILON;

// Stop at the first value that the layout cannot divide. The message names the key, the rule and the value.
function check(name, value, low) {
  if (typeof value !== "number" || !Number.isFinite(value) || value < low) {
    throw new RangeError(`treemap layout: ${name} must be a finite number of ${low} or more, got ${String(value)}`);
  }
}

/**
 * The children of a node in the order of the layout (9.19l, section 2, rule 2). The largest value comes first. Two equal values keep
 * the order of the list. The function returns a new array. It does not change the argument.
 */
export function childOrder(children) {
  return children.map((node, index) => ({ node, index })).sort((a, b) => b.node.value - a.node.value || a.index - b.index).map((item) => item.node);
}

// ---- squarify: the tiling of ClickHouse Dash (squarifyTreemapNodes, treemapWorstAspectRatio, layoutTreemapRow) ----------------------

// The worst aspect ratio of a row of cell areas along a side (Bruls, Huizing and van Wijk).
function worst(sum, large, small, side) {
  if (!(side > 0) || !(sum > 0)) return Number.POSITIVE_INFINITY;
  const sideSquared = side * side;
  const sumSquared = sum * sum;
  return Math.max((sideSquared * large) / Math.max(EPSILON, sumSquared), sumSquared / Math.max(EPSILON, sideSquared * small));
}

// One row of cells in `b`: a column at the left when `b` is at least as wide as high, else a line at the top. The last cell takes
// the rest of the side. The result is the free area after the row.
function placeRow(items, from, to, sum, b, out) {
  if (!(sum > 0) || !(b.width > 0) || !(b.height > 0)) return b;
  if (b.width >= b.height) {
    const rowWidth = Math.min(b.width, sum / b.height);
    let cursor = b.y;
    for (let i = from; i < to; i++) {
      const h = i === to - 1 ? Math.max(0, b.y + b.height - cursor) : Math.max(0, items[i].area / Math.max(EPSILON, rowWidth));
      out.push({ node: items[i].node, x: b.x, y: cursor, width: rowWidth, height: h });
      cursor += h;
    }
    return { x: b.x + rowWidth, y: b.y, width: Math.max(0, b.width - rowWidth), height: b.height };
  }
  const rowHeight = Math.min(b.height, sum / b.width);
  let cursor = b.x;
  for (let i = from; i < to; i++) {
    const w = i === to - 1 ? Math.max(0, b.x + b.width - cursor) : Math.max(0, items[i].area / Math.max(EPSILON, rowHeight));
    out.push({ node: items[i].node, x: cursor, y: b.y, width: w, height: rowHeight });
    cursor += w;
  }
  return { x: b.x, y: b.y + rowHeight, width: b.width, height: Math.max(0, b.height - rowHeight) };
}

function squarify(nodes, x, y, width, height, out) {
  let total = 0;
  for (const n of nodes) total += n.value;
  const area = Math.max(0, width) * Math.max(0, height);
  if (!nodes.length || !(total > 0) || !(area > 0)) return;
  const items = nodes.map((node) => ({ node, area: (node.value / total) * area }));
  let b = { x, y, width, height };
  let start = 0;
  let sum = 0;
  let large = 0;
  let small = 0;
  let i = 0;
  while (i < items.length && b.width > 0 && b.height > 0) {
    const a = items[i].area;
    const side = Math.min(b.width, b.height);
    if (i === start || worst(sum + a, Math.max(large, a), Math.min(small, a), side) <= worst(sum, large, small, side)) {
      sum = i === start ? a : sum + a;
      large = i === start ? a : Math.max(large, a);
      small = i === start ? a : Math.min(small, a);
      i += 1;
      continue;
    }
    b = placeRow(items, start, i, sum, b, out);
    start = i;
  }
  if (i > start && b.width > 0 && b.height > 0) placeRow(items, start, i, sum, b, out);
}

// ---- the other four tilings (the rules of 9.19l, section 2, rules 8 to 11) -------------------------------------------------------------

// The cells side by side from the left (`dice`) or one below the other from the top (`slice`).
function strip(nodes, x, y, width, height, across, out) {
  let total = 0;
  for (const n of nodes) total += n.value;
  if (!(total > 0)) return;
  const k = (across ? width : height) / total;
  let start = across ? x : y;
  for (const node of nodes) {
    const end = start + node.value * k;
    out.push(across ? { node, x: start, y, width: end - start, height } : { node, x, y: start, width, height: end - start });
    start = end;
  }
}

// The tiling `binary`: each list splits where its value is nearest to half, on the long side of its area.
function binary(nodes, x, y, width, height, out) {
  const n = nodes.length;
  const prefix = new Float64Array(n + 1);
  for (let i = 0; i < n; i++) prefix[i + 1] = prefix[i] + nodes[i].value;
  const work = [[0, n, prefix[n], x, y, x + width, y + height]];
  while (work.length > 0) {
    const [i, j, v, x0, y0, x1, y1] = work.pop();
    if (j - i === 1) {
      out.push({ node: nodes[i], x: x0, y: y0, width: x1 - x0, height: y1 - y0 });
      continue;
    }
    const target = prefix[i] + v / 2;
    let k = j - 1;
    for (let m = i + 1; m <= j - 1; m++) {
      if (prefix[m] >= target) {
        k = m;
        break;
      }
    }
    if (target - prefix[k - 1] < prefix[k] - target && k > i + 1) k -= 1;
    const vl = prefix[k] - prefix[i];
    const vr = v - vl;
    // The second part goes first on the stack, so that the cells come out in the order of the list.
    if (x1 - x0 > y1 - y0) {
      const xk = (x0 * vr + x1 * vl) / v;
      work.push([k, j, vr, xk, y0, x1, y1], [i, k, vl, x0, y0, xk, y1]);
    } else {
      const yk = (y0 * vr + y1 * vl) / v;
      work.push([k, j, vr, x0, yk, x1, y1], [i, k, vl, x0, y0, x1, yk]);
    }
  }
}

// The cells of the nodes `nodes` (in the order of the layout) in an area, with one tiling. `depth` is the depth of their parent.
function tile(tiling, nodes, x, y, width, height, depth, out) {
  let rule = tiling;
  if (rule === "slice_dice") rule = depth % 2 === 0 ? "dice" : "slice";
  if (rule === "dice") strip(nodes, x, y, width, height, true, out);
  else if (rule === "slice") strip(nodes, x, y, width, height, false, out);
  else if (rule === "binary") binary(nodes, x, y, width, height, out);
  else squarify(nodes, x, y, width, height, out);
}

const readableOtherHeight = (width, g) => (width >= g.otherInlineWidth ? g.otherInlineHeight : g.otherStackedHeight);

/**
 * The cells of the children of one node (layoutTreemapNodesJs of ClickHouse Dash). With "Others" and other children, "Others" is a strip
 * at the bottom. Its height follows its share of the value, but it is never below the height that its label needs, and it leaves
 * `minRegular` px to the other children. The result is a list of `{ node, x, y, width, height }` in real numbers.
 */
export function layoutNodes(nodes, x, y, width, height, tiling = "squarify", depth = 0, g = GEOMETRY) {
  const out = [];
  const visible = nodes.filter((n) => n.value > 0);
  if (!visible.length || !(width > 0) || !(height > 0)) return out;
  const others = visible.filter((n) => n.kind === "other");
  const regular = visible.filter((n) => n.kind !== "other");
  if (!others.length || !regular.length) {
    tile(tiling, visible, x, y, width, height, depth, out);
    return out;
  }
  let total = 0;
  let other = 0;
  for (const n of visible) total += n.value;
  for (const n of others) other += n.value;
  const share = other / Math.max(EPSILON, total);
  const maximum = Math.max(0, height - Math.min(g.minRegular, height));
  if (!(maximum > 0)) {
    tile(tiling, visible, x, y, width, height, depth, out);
    return out;
  }
  const stripHeight = Math.min(maximum, Math.max(height * share, Math.min(readableOtherHeight(width, g), maximum)));
  const regularHeight = Math.max(0, height - stripHeight);
  tile(tiling, regular, x, y, width, regularHeight, depth, out);
  tile(tiling, others, x, y + regularHeight, width, stripHeight, depth, out);
  return out;
}

/**
 * Place the nodes of a tree in a box (collectTreemapRectangles of ClickHouse Dash, 9.19l, section 2).
 *
 * `root` is the tree after `groupTree`. `width` and `height` are the box in CSS pixels. `tiling` is one of `TILINGS`.
 * The result is one entry for each cell that the page draws, depth first: a node comes before its children, and the children come in the
 * order of their cells. An entry is `{ node, depth, x, y, w, h, branch, header, parent }` in real numbers. `branch` is true for a group
 * whose children show inside it, under a header of `header` px. `parent` is the entry of the branch that holds it, or null.
 * A cell less than 1 px wide or high after the gap is not in the list. The function throws a `RangeError` or a `TypeError` for an input
 * that it cannot use. It never changes a value to make it fit.
 */
export function layoutTreemap(root, width, height, tiling, g = GEOMETRY) {
  if (!TILINGS.includes(tiling)) throw new TypeError(`treemap layout: tiling must be one of ${TILINGS.join(", ")}, got ${String(tiling)}`);
  check("width", width, 0);
  check("height", height, 0);
  const visit = (node) => {
    check("node value", node.value, 0);
    for (const c of node.children) visit(c);
  };
  visit(root);
  const out = [];
  const top = root.children.length ? root.children : root.value > 0 ? [root] : [];
  const stack = [];
  const group = (nodes, x, y, w, h, depth, parent) => {
    if (w < 1 || h < 1) return;
    const cells = layoutNodes(nodes, x, y, w, h, tiling, depth - 1, g);
    for (let i = cells.length - 1; i >= 0; i--) stack.push([cells[i], depth, parent]);
  };
  group(top, 0, 0, Math.floor(width), Math.floor(height), 1, null);
  while (stack.length > 0) {
    const [cell, depth, parent] = stack.pop();
    const { node, x, y, width: cw, height: ch } = cell;
    if (cw < 1 || ch < 1 || !(node.value > 0)) continue;
    const gap = Math.min(g.gap, cw * g.gapShare, ch * g.gapShare);
    const w = Math.max(0, cw - gap);
    const h = Math.max(0, ch - gap);
    if (w < 1 || h < 1) continue;
    const kids = node.children.filter((c) => c.value > 0);
    const branch = node.kind === "group" && kids.length > 0 && depth < g.maxDepth && (w >= g.branchWidth || (w >= g.narrowWidth && h >= g.narrowHeight)) && h >= g.branchHeight;
    const header = branch ? Math.min(g.header, Math.max(0, h - g.headerRoom)) : 0;
    const entry = { node, depth, x: x + gap / 2, y: y + gap / 2, w, h, branch, header, parent };
    out.push(entry);
    if (!branch) continue;
    const inset = Math.min(g.inset, w / 4, h / 4);
    group(kids, entry.x + inset, entry.y + header + inset, Math.max(0, w - inset * 2), Math.max(0, h - header - inset * 2), depth + 1, entry);
  }
  return out;
}
