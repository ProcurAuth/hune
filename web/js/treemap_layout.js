// The layout of the treemap: the child order, the five tilings and the round to whole pixels (9.19l, section 2, FE-110).
// Pure module: no DOM access. `treemap_model.js` is the module that calls it.
//
// A node is an object with a number `value` and an array `children`. A tile has an empty `children` array.
// The function does not change a node and does not keep a reference to it between two calls.

/** The five tilings of the option `tiling` (9.19l, section 2). */
export const TILINGS = Object.freeze(["squarify", "binary", "dice", "slice", "slice_dice"]);

/** The paddings of the page (9.19l, section 2, rule 1). A test can give other values, for example `rootHeader: 27`. */
export const PAGE_PADDING = Object.freeze({ gap: 4, outer: 4, header: 27, rootHeader: 4 });

const PHI = (1 + Math.sqrt(5)) / 2;

/**
 * The children of a node in the order of the layout (9.19l, section 2, rule 2).
 * The largest value comes first. Two equal values keep the order of the rows.
 * The function returns a new array. It does not change the argument.
 */
export function childOrder(children) {
  return children.map((node, index) => ({ node, index })).sort((a, b) => b.node.value - a.node.value || a.index - b.index).map((item) => item.node);
}

// Stop at the first value that the layout cannot divide. The message names the key, the rule and the value.
function check(name, value, low) {
  if (typeof value !== "number" || !Number.isFinite(value) || value < low) {
    throw new RangeError(`treemap layout: ${name} must be a finite number of ${low} or more, got ${String(value)}`);
  }
}

// An edge pair that is inverted takes the middle value for both edges (rule 6). The size is then 0.
function collapse(low, high) {
  if (high < low) {
    const middle = (low + high) / 2;
    return [middle, middle];
  }
  return [low, high];
}

// The tiles of the values `vals[from..to-1]` side by side from the left of the area. `sum` is their value (rule 8).
// Each cell is four numbers in `out`: left, top, right and bottom.
function across(vals, from, to, sum, x0, y0, x1, y1, out) {
  const k = (x1 - x0) / sum;
  let start = x0;
  for (let i = from; i < to; i++) {
    const end = start + vals[i] * k;
    out[4 * i] = start;
    out[4 * i + 1] = y0;
    out[4 * i + 2] = end;
    out[4 * i + 3] = y1;
    start = end;
  }
}

// The tiles of the values `vals[from..to-1]` one below the other from the top of the area (rule 9).
function down(vals, from, to, sum, x0, y0, x1, y1, out) {
  const k = (y1 - y0) / sum;
  let start = y0;
  for (let i = from; i < to; i++) {
    const end = start + vals[i] * k;
    out[4 * i] = x0;
    out[4 * i + 1] = start;
    out[4 * i + 2] = x1;
    out[4 * i + 3] = end;
    start = end;
  }
}

// The tiling `binary` (rule 11). `prefix[j]` is the sum of the first `j` values. Each work item is one part of the list.
function binary(vals, total, x0, y0, x1, y1, out) {
  const n = vals.length;
  const prefix = new Float64Array(n + 1);
  for (let i = 0; i < n; i++) prefix[i + 1] = prefix[i] + vals[i];
  const work = [[0, n, total, x0, y0, x1, y1]];
  while (work.length > 0) {
    const [i, j, v, ax0, ay0, ax1, ay1] = work.pop();
    if (j - i === 1) {
      out[4 * i] = ax0;
      out[4 * i + 1] = ay0;
      out[4 * i + 2] = ax1;
      out[4 * i + 3] = ay1;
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
    if (ax1 - ax0 > ay1 - ay0) {
      const xk = (ax0 * vr + ax1 * vl) / v;
      work.push([i, k, vl, ax0, ay0, xk, ay1], [k, j, vr, xk, ay0, ax1, ay1]);
    } else {
      const yk = (ay0 * vr + ay1 * vl) / v;
      work.push([i, k, vl, ax0, ay0, ax1, yk], [k, j, vr, ax0, yk, ax1, ay1]);
    }
  }
}

// The badness of a row: the larger of M / b and b / m (rule 12).
function badness(s, small, large, a) {
  const b = s * s * a;
  return Math.max(large / b, b / small);
}

// The tiling `squarify` (rule 12). The free area `F` is `fx0, fy0, fx1, fy1`. `rest` is the value that has no place yet.
function squarify(vals, total, x0, y0, x1, y1, out) {
  const n = vals.length;
  let fx0 = x0;
  let fy0 = y0;
  let rest = total;
  let pos = 0;
  while (pos < n) {
    const w = x1 - fx0;
    const h = y1 - fy0;
    const a = Math.max(h / w, w / h) / (rest * PHI);
    let end = pos + 1;
    let s = vals[pos];
    if (!Number.isFinite(a) || !(a > 0)) {
      // A free area with a width or a height of 0 has no badness: the row takes all the children that have no place.
      for (; end < n; end++) s += vals[end];
    } else {
      let small = s;
      let large = s;
      let bad = badness(s, small, large, a);
      while (end < n) {
        const v = vals[end];
        const s2 = s + v;
        const small2 = Math.min(small, v);
        const large2 = Math.max(large, v);
        const bad2 = badness(s2, small2, large2, a);
        if (bad2 > bad) break;
        s = s2;
        small = small2;
        large = large2;
        bad = bad2;
        end++;
      }
    }
    if (w < h) {
      const strip = (h * s) / rest;
      across(vals, pos, end, s, fx0, fy0, x1, fy0 + strip, out);
      fy0 += strip;
    } else {
      const strip = (w * s) / rest;
      down(vals, pos, end, s, fx0, fy0, fx0 + strip, y1, out);
      fx0 += strip;
    }
    rest -= s;
    pos = end;
  }
}

// The cells of the ordered children of a node of the given depth, in the area `x0, y0, x1, y1`. `total` is the value of the node.
function cells(tiling, vals, total, depth, x0, y0, x1, y1) {
  const out = new Float64Array(4 * vals.length);
  let rule = tiling;
  if (rule === "slice_dice") rule = depth % 2 === 0 ? "dice" : "slice";
  if (rule === "dice") across(vals, 0, vals.length, total, x0, y0, x1, y1, out);
  else if (rule === "slice") down(vals, 0, vals.length, total, x0, y0, x1, y1, out);
  else if (rule === "binary") binary(vals, total, x0, y0, x1, y1, out);
  else squarify(vals, total, x0, y0, x1, y1, out);
  return out;
}

// The round of rule 7. A half goes up. The sum with 0 turns a negative zero into 0.
const whole = (v) => Math.round(v) + 0;

/**
 * Place the nodes of a tree in a box (9.19l, section 2).
 *
 * `root` is the tree. `width` and `height` are the box in CSS pixels. `tiling` is one of `TILINGS`.
 * `pad` has the four paddings `gap`, `outer`, `header` (a group) and `rootHeader`. `PAGE_PADDING` has the values of the page.
 * Each node needs a `value` above 0 that is finite, and a `children` array.
 *
 * The function returns a new list with one entry for each node under the root. The root has no entry.
 * The order is depth first. A node comes before its children, and the children come in the order of `childOrder`.
 * Each entry is `{ node, depth, x, y, w, h }`. `node` is the node of the tree. `depth` is 1 for a child of the root.
 * The numbers are whole pixels after the round (rule 7). A `w` or `h` of 0 means that the node is not painted.
 * The function throws a `RangeError` or a `TypeError` for an input that it cannot use. It never changes a value to make it fit.
 */
export function layoutTreemap(root, width, height, tiling, pad) {
  if (!TILINGS.includes(tiling)) throw new TypeError(`treemap layout: tiling must be one of ${TILINGS.join(", ")}, got ${String(tiling)}`);
  check("width", width, 0);
  check("height", height, 0);
  if (pad === null || typeof pad !== "object") throw new TypeError("treemap layout: pad must be an object with gap, outer, header and rootHeader");
  for (const key of ["gap", "outer", "header", "rootHeader"]) check(`pad.${key}`, pad[key], 0);
  const half = pad.gap / 2;
  const edge = pad.outer - half;
  const raw = [];
  const stack = [{ node: root, depth: 0, x0: 0, y0: 0, x1: width, y1: height }];
  while (stack.length > 0) {
    const item = stack.pop();
    const { node, depth } = item;
    if (depth > 0) raw.push(item);
    if (node.children.length === 0) continue;
    const kids = childOrder(node.children);
    const vals = kids.map((kid) => {
      check("node value", kid.value, Number.MIN_VALUE);
      return kid.value;
    });
    check("node value", node.value, Number.MIN_VALUE);
    // The area of the children (rule 4), and its collapse (rule 6).
    const top = (depth === 0 ? pad.rootHeader : pad.header) - half;
    const [ax0, ax1] = collapse(item.x0 + edge, item.x1 - edge);
    const [ay0, ay1] = collapse(item.y0 + top, item.y1 - edge);
    const out = cells(tiling, vals, node.value, depth, ax0, ay0, ax1, ay1);
    for (let i = kids.length - 1; i >= 0; i--) {
      // The rectangle of a child is its cell less half of the gap on each side (rule 5), and its collapse.
      const [x0, x1] = collapse(out[4 * i] + half, out[4 * i + 2] - half);
      const [y0, y1] = collapse(out[4 * i + 1] + half, out[4 * i + 3] - half);
      stack.push({ node: kids[i], depth: depth + 1, x0, y0, x1, y1 });
    }
  }
  return raw.map((item) => {
    const x = whole(item.x0);
    const y = whole(item.y0);
    return { node: item.node, depth: item.depth, x, y, w: whole(item.x1) - x, h: whole(item.y1) - y };
  });
}
