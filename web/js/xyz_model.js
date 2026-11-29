// The pure model of the 3-D chart panel (9.19o, 4.33m): the pick of the three fields, the valid rows, the cube, the projection, the ticks,
// the far walls, the edges of the labels, the depth order, the pick of a point, the view and the texts of the messages. No DOM access:
// the Node tests load it (FE-125 to FE-127).
import { numberAt } from "./geo_model.js";

/** The most rows of the data of one 3-D chart (4.35). Above it the panel draws nothing and shows a message. */
export const MAX_XYZ_POINTS = 20000;
/** The field of view, in degrees (9.19o, section 2). */
export const FOV = 40;
/** The start view (9.19o, section 2): the azimuth and the elevation in degrees, and the distance in sides of the cube. */
export const START_VIEW = Object.freeze({ az: 45, el: 14, dist: 4 });
/** The ends of the view: the elevation in degrees, and the distance in sides of the cube. */
export const EL_LIMIT = 89;
export const DIST_MIN = 1.2;
export const DIST_MAX = 10;
/** The step of a key and of a rotate button, in degrees. */
export const ROTATE_STEP = 5;
/** The factor of a key and of a zoom button, and the factor of a wheel event. */
export const ZOOM_STEP = 1.25;
export const WHEEL_STEP = 1.1;
/** The degrees of azimuth or elevation for one pixel of a drag. */
export const DRAG_DEGREES = 0.4;
/** The buckets of the depth sort, and the nearest depth that the page draws (in sides of the cube). */
export const BUCKETS = 1024;
export const MIN_DEPTH = 0.1;
/** The room around the cube in the box, in CSS pixels, and the least half size. */
export const MARGIN = 8;
export const MIN_HALF = 10;
/** The most ticks of a number axis, and the ticks of a time axis. */
export const MAX_TICKS = 6;
export const TIME_TICKS = 5;
/** The extra reach of a pick around a disc, in CSS pixels (as the points of the chart engine). */
export const PICK_REACH = 3;

const TAN_HALF = Math.tan((FOV / 2) * (Math.PI / 180));
const RAD = Math.PI / 180;

/** The kinds of field that an axis can read. */
export const isEligible = (f) => f.kind === "number" || f.kind === "number_text" || f.kind === "time";

/** The numbers of a field of an eligible kind. A text of a `number_text` field must match the number grammar of 7.7, or it gives NaN. */
export const numbersOf = (f) => (f.kind === "number_text" ? Float64Array.from(f.values, (_, r) => numberAt(f, r)) : f.values);

// --- the messages ----------------------------------------------------------------------------------------------------------------

const count = (n) => n.toLocaleString("en-US");
/** The message above the cap (9.19o, section 7). */
export const limitMessage = (n) => `Too many points: ${count(n)}. The limit is ${count(MAX_XYZ_POINTS)}.`;
/** The error of a frame with fewer than three fields of an eligible kind. */
export const fewFields = (n) => `The data needs three fields of the kind number or time. It has ${n}.`;
/** The note of the skipped rows. */
export const skipNote = (n) => `${count(n)} ${n === 1 ? "row has" : "rows have"} no valid position.`;

// --- the fields and the rows -----------------------------------------------------------------------------------------------------

/**
 * Picks the x, y and z fields (9.19o, section 1). `options` has `x_field`, `y_field` and `z_field`. `names` are the display names of
 * `fields`. A name that is not null takes its field. A member that is null takes the first eligible field, in the order of the frame,
 * that no name and no earlier member has taken. It gives `{ x, y, z }` (indexes of `fields`) or `{ error }`.
 */
export function pickFields(fields, names, options) {
  const wanted = [options.x_field, options.y_field, options.z_field];
  const labels = ["x", "y", "z"];
  const index = [-1, -1, -1];
  const taken = new Set();
  for (let a = 0; a < 3; a++) {
    if (wanted[a] === null || wanted[a] === undefined) continue;
    const at = names.indexOf(wanted[a]);
    if (at < 0) return { error: `No field has the name ${wanted[a]}.` };
    if (!isEligible(fields[at])) return { error: `The ${labels[a]} field ${wanted[a]} is not a number or time field.` };
    index[a] = at;
    taken.add(at);
  }
  for (let a = 0; a < 3; a++) {
    if (index[a] >= 0) continue;
    let at = -1;
    for (let i = 0; i < fields.length; i++) {
      if (isEligible(fields[i]) && !taken.has(i)) {
        at = i;
        break;
      }
    }
    if (at < 0) return { error: fewFields(fields.filter(isEligible).length) };
    index[a] = at;
    taken.add(at);
  }
  return { x: index[0], y: index[1], z: index[2] };
}

/**
 * Reads the valid rows of three fields (9.19o, section 1). A row is valid when x, y and z are finite. It gives the values of the valid
 * rows (`x`, `y`, `z`), their row numbers (`row`), the number of valid rows (`n`), the skipped rows (`bad`) and the range of each axis
 * (`lo`, `hi`: three numbers each). `rows` is the row count of the frame.
 */
export function readPoints(fx, fy, fz, rows) {
  const a = numbersOf(fx);
  const b = numbersOf(fy);
  const c = numbersOf(fz);
  const x = new Float64Array(rows);
  const y = new Float64Array(rows);
  const z = new Float64Array(rows);
  const row = new Uint32Array(rows);
  const lo = [Infinity, Infinity, Infinity];
  const hi = [-Infinity, -Infinity, -Infinity];
  let n = 0;
  for (let r = 0; r < rows; r++) {
    const u = a[r];
    const v = b[r];
    const w = c[r];
    if (!Number.isFinite(u) || !Number.isFinite(v) || !Number.isFinite(w)) continue;
    x[n] = u;
    y[n] = v;
    z[n] = w;
    row[n] = r;
    if (u < lo[0]) lo[0] = u;
    if (u > hi[0]) hi[0] = u;
    if (v < lo[1]) lo[1] = v;
    if (v > hi[1]) hi[1] = v;
    if (w < lo[2]) lo[2] = w;
    if (w > hi[2]) hi[2] = w;
    n += 1;
  }
  return { x: x.subarray(0, n), y: y.subarray(0, n), z: z.subarray(0, n), row: row.subarray(0, n), n, bad: rows - n, lo, hi };
}

/**
 * The place of a value in the cube, -0.5 to 0.5. A range of one value puts every point on 0. A range that overflows when it is
 * subtracted is read in halves.
 */
export function unit(v, lo, hi) {
  if (!(hi > lo)) return 0;
  const span = hi - lo;
  if (Number.isFinite(span)) return (v - lo) / span - 0.5;
  return (v / 2 - lo / 2) / (hi / 2 - lo / 2) - 0.5;
}

// --- the view and the camera -----------------------------------------------------------------------------------------------------

/** Wraps an azimuth to 0 up to 360. */
export const wrapAz = (az) => ((az % 360) + 360) % 360;

/** A view with the ends applied. A change of the view stops at an end. */
export function limitView(v) {
  return { az: wrapAz(v.az), el: Math.max(-EL_LIMIT, Math.min(EL_LIMIT, v.el)), dist: Math.max(DIST_MIN, Math.min(DIST_MAX, v.dist)) };
}

/** The axes of a view: `b` (from the centre to the camera), `r` (to the right) and `u` (up), each with three numbers. */
export function basis(view) {
  const az = view.az * RAD;
  const el = view.el * RAD;
  const ce = Math.cos(el);
  const se = Math.sin(el);
  const ca = Math.cos(az);
  const sa = Math.sin(az);
  return { b: [ce * sa, se, ce * ca], r: [ca, 0, -sa], u: [-se * sa, ce, -se * ca] };
}

/** The camera of a view in a box of `w` by `h` CSS pixels: the axes, the distance, the focal length `f` and the centre of the box. */
export function camera(view, w, h) {
  const half = Math.max(MIN_HALF, Math.min(w, h) / 2 - MARGIN);
  return { ...basis(view), dist: view.dist, f: half / TAN_HALF, cx: w / 2, cy: h / 2 };
}

/** The screen place of the scene point (`px`, `py`, `pz`): `sx`, `sy` and the depth `zc`. */
export function project(cam, px, py, pz) {
  const { b, r, u } = cam;
  const zc = cam.dist - (px * b[0] + py * b[1] + pz * b[2]);
  const xc = px * r[0] + py * r[1] + pz * r[2];
  const yc = px * u[0] + py * u[1] + pz * u[2];
  return { sx: cam.cx + (cam.f * xc) / zc, sy: cam.cy - (cam.f * yc) / zc, zc };
}

/** The 8 corners of the cube, in the order of the binary count of x, y, z from the low ends (x is the high bit). */
export function corners(cam) {
  const out = [];
  for (let i = 0; i < 8; i++) {
    const p = project(cam, (i >> 2) & 1 ? 0.5 : -0.5, (i >> 1) & 1 ? 0.5 : -0.5, i & 1 ? 0.5 : -0.5);
    out.push([p.sx, p.sy]);
  }
  return out;
}

/** The 12 edges of the cube as pairs of indexes of `corners`. */
export const EDGES = Object.freeze([
  [0, 4], [1, 5], [2, 6], [3, 7], // parallel to x
  [0, 2], [1, 3], [4, 6], [5, 7], // parallel to y
  [0, 1], [2, 3], [4, 5], [6, 7], // parallel to z
]);

/** The far wall of each axis: -0.5 when the camera is on the positive side, else 0.5 (9.19o, section 3). */
export const farWalls = (cam) => cam.b.map((c) => (c > 0 ? -0.5 : 0.5));

/**
 * The edge that carries the labels of each axis (9.19o, section 3). The y axis takes the vertical edge with the greatest screen x. The x
 * and z axes take the edge of the floor (the far wall of y), parallel to the axis, with the greatest screen y. It gives `[a, b]` for each
 * axis: two scene points (three numbers each) from the low end to the high end of the axis.
 */
export function labelEdges(cam) {
  const floor = farWalls(cam)[1];
  const best = (candidates, key) => {
    let at = 0;
    let top = -Infinity;
    candidates.forEach(([a, b], i) => {
      const m = project(cam, (a[0] + b[0]) / 2, (a[1] + b[1]) / 2, (a[2] + b[2]) / 2);
      const v = key === "x" ? m.sx : m.sy;
      if (v > top) {
        top = v;
        at = i;
      }
    });
    return candidates[at];
  };
  const sides = [[-0.5, -0.5], [-0.5, 0.5], [0.5, -0.5], [0.5, 0.5]];
  const y = best(sides.map(([x, z]) => [[x, -0.5, z], [x, 0.5, z]]), "x");
  const x = best([-0.5, 0.5].map((z) => [[-0.5, floor, z], [0.5, floor, z]]), "y");
  const z = best([-0.5, 0.5].map((xx) => [[xx, floor, -0.5], [xx, floor, 0.5]]), "y");
  return [x, y, z];
}

// --- the ticks ---------------------------------------------------------------------------------------------------------------------

/**
 * The ticks of an axis (9.19o, section 3). A number axis has the multiples of the smallest step of 1, 2, 2.5 and 5 times a power of ten
 * that puts 6 ticks or fewer in the range. A step is valid only when the first and the last multiple are safe integers and the ticks are
 * finite and all different. The loop has at most 6 turns. A range with no valid step has one tick, at its lowest value.
 * A time axis has 5 ticks with equal steps from the lowest value to the highest value. A range of one value has one tick. It gives the values.
 */
export function ticks(lo, hi, isTime) {
  if (!(hi > lo)) return [lo];
  if (isTime) return Array.from({ length: TIME_TICKS }, (_, i) => (i === TIME_TICKS - 1 ? hi : lo + ((hi - lo) * i) / (TIME_TICKS - 1)));
  // The half span does not overflow when `hi - lo` does.
  const half = hi / 2 - lo / 2;
  const eps = half * 2e-9;
  for (let power = Math.floor(Math.log10(half) + Math.LOG10E * Math.LN2) - 2; power < 309; power++) {
    for (const m of [1, 2, 2.5, 5]) {
      const step = m * 10 ** power;
      if (!Number.isFinite(step) || step <= 0) continue;
      const first = Math.ceil((lo - eps) / step);
      const last = Math.floor((hi + eps) / step);
      if (!Number.isSafeInteger(first) || !Number.isSafeInteger(last) || last < first || last - first + 1 > MAX_TICKS) continue;
      const out = [];
      for (let k = 0; k <= last - first; k++) out.push(Number(((first + k) * step).toPrecision(12)));
      if (out.every((t, k) => Number.isFinite(t) && (k === 0 || t > out[k - 1]))) return out;
    }
  }
  return [lo];
}

// --- the points ------------------------------------------------------------------------------------------------------------------

/**
 * Projects the valid points. `pos` is `{ x, y, z, n, lo, hi }` of `readPoints`. It gives the screen places (`sx`, `sy`), the depths (`zc`),
 * the radius of each disc (`r`, with `scale` as a percent of the side of the cube) and the draw order (`order`: the indexes of the points
 * that are drawn, from the far to the near).
 */
export function projectPoints(cam, pos, scale) {
  const { n } = pos;
  const sx = new Float64Array(n);
  const sy = new Float64Array(n);
  const zc = new Float64Array(n);
  const r = new Float64Array(n);
  const { b, r: right, u } = cam;
  const k = scale / 200;
  for (let i = 0; i < n; i++) {
    const px = unit(pos.x[i], pos.lo[0], pos.hi[0]);
    const py = unit(pos.y[i], pos.lo[1], pos.hi[1]);
    const pz = unit(pos.z[i], pos.lo[2], pos.hi[2]);
    const d = cam.dist - (px * b[0] + py * b[1] + pz * b[2]);
    zc[i] = d;
    if (d < MIN_DEPTH) continue;
    sx[i] = cam.cx + (cam.f * (px * right[0] + py * right[1] + pz * right[2])) / d;
    sy[i] = cam.cy - (cam.f * (px * u[0] + py * u[1] + pz * u[2])) / d;
    r[i] = (k * cam.f) / d;
  }
  return { sx, sy, zc, r, order: depthOrder(zc, n) };
}

/**
 * The draw order (9.19o, section 3): a stable sort by 1,024 buckets of depth, the far buckets first. A point with a depth below
 * `MIN_DEPTH` is not in the order. The range of the buckets is the lowest and the highest depth of the drawn points.
 */
export function depthOrder(zc, n) {
  let lo = Infinity;
  let hi = -Infinity;
  let drawn = 0;
  for (let i = 0; i < n; i++) {
    if (zc[i] < MIN_DEPTH) continue;
    drawn += 1;
    if (zc[i] < lo) lo = zc[i];
    if (zc[i] > hi) hi = zc[i];
  }
  const span = hi - lo;
  const bucketOf = (d) => (span > 0 ? Math.floor(((d - lo) / span) * (BUCKETS - 1)) : 0);
  // Far first: the bucket 0 holds the nearest points, so the counts go from the high bucket to the low bucket.
  const start = new Uint32Array(BUCKETS + 1);
  for (let i = 0; i < n; i++) if (zc[i] >= MIN_DEPTH) start[BUCKETS - 1 - bucketOf(zc[i]) + 1] += 1;
  for (let b = 0; b < BUCKETS; b++) start[b + 1] += start[b];
  const order = new Uint32Array(drawn);
  for (let i = 0; i < n; i++) if (zc[i] >= MIN_DEPTH) order[start[BUCKETS - 1 - bucketOf(zc[i])]++] = i;
  return order;
}

/**
 * The point under the place (`px`, `py`) or -1 (9.19o, section 5). A point is a candidate when the place is inside its disc or less than
 * `PICK_REACH` px from its edge. The candidate that the page draws last wins.
 */
export function pick(proj, px, py) {
  const { order, sx, sy, r } = proj;
  for (let j = order.length - 1; j >= 0; j--) {
    const i = order[j];
    const reach = r[i] + PICK_REACH;
    const dx = sx[i] - px;
    const dy = sy[i] - py;
    if (dx * dx + dy * dy <= reach * reach) return i;
  }
  return -1;
}

// --- the actions of the pointer, the keys and the buttons ------------------------------------------------------------------------

/** The view after a drag of `dx` and `dy` pixels from the view `from`. A drag to the right turns the cube to the right. */
export const dragged = (from, dx, dy) => limitView({ az: from.az - DRAG_DEGREES * dx, el: from.el + DRAG_DEGREES * dy, dist: from.dist });

/** The view after a turn of the wheel: a negative `deltaY` zooms in, a positive one zooms out, and 0 changes nothing. The size of the turn does not count. */
export const wheeled = (from, deltaY) => {
  if (!(deltaY < 0 || deltaY > 0)) return { ...from };
  return limitView({ ...from, dist: deltaY < 0 ? from.dist / WHEEL_STEP : from.dist * WHEEL_STEP });
};

/** The actions of the buttons and of the keys: the name, the key and the change. */
export const ACTIONS = Object.freeze({
  left: (v) => limitView({ ...v, az: v.az + ROTATE_STEP }),
  right: (v) => limitView({ ...v, az: v.az - ROTATE_STEP }),
  up: (v) => limitView({ ...v, el: v.el - ROTATE_STEP }),
  down: (v) => limitView({ ...v, el: v.el + ROTATE_STEP }),
  in: (v) => limitView({ ...v, dist: v.dist / ZOOM_STEP }),
  out: (v) => limitView({ ...v, dist: v.dist * ZOOM_STEP }),
  reset: () => ({ ...START_VIEW }),
});

/** The action of a key, or null: the arrows, `+`, `=`, `-` and `0` (9.19o, section 6). */
export function keyAction(key) {
  switch (key) {
    case "ArrowLeft": return "left";
    case "ArrowRight": return "right";
    case "ArrowUp": return "up";
    case "ArrowDown": return "down";
    case "+":
    case "=": return "in";
    case "-": return "out";
    case "0": return "reset";
    default: return null;
  }
}

/** Tells if an action changes the view. A button has `aria-disabled` when it does not (9.19o, section 6). */
export function hasEffect(action, view) {
  const next = ACTIONS[action](view);
  return next.az !== view.az || next.el !== view.el || next.dist !== view.dist;
}

// --- the views that the page keeps -----------------------------------------------------------------------------------------------

/** The most views that the page keeps: a document has 200 panels at most (4.35). */
export const MAX_VIEWS = 200;

/** The view of each chart, by the key of the dashboard and the panel (9.19o, section 2). The entry that was used least recently goes first. */
export class ViewTable {
  constructor(max = MAX_VIEWS) {
    this.max = max;
    this.map = new Map();
  }

  get size() {
    return this.map.size;
  }

  get(key) {
    if (!this.map.has(key)) return undefined;
    const value = this.map.get(key);
    this.map.delete(key);
    this.map.set(key, value);
    return value;
  }

  set(key, value) {
    this.map.delete(key);
    this.map.set(key, value);
    while (this.map.size > this.max) this.map.delete(this.map.keys().next().value);
  }
}
