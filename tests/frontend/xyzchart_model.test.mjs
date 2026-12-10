// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-125 to FE-127 (9.19o, 4.33m): the pure model of the 3-D chart. FE-125: the projection, the ticks, the walls, the edges of the labels and
// the depth order (the vectors were written again with another program, so the model and the vectors do not share code). FE-126: the pick of
// the fields, the valid rows and the messages. FE-127: the view, the keys, the buttons, the drag, the wheel and the pick of a point.
import test from "node:test";
import { timingTest } from "./timing.mjs";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { Worker } from "node:worker_threads";
import {
  ACTIONS, BUCKETS, DIST_MAX, DIST_MIN, DRAG_DEGREES, EDGES, EL_LIMIT, FOV, MAX_XYZ_POINTS, MIN_DEPTH, PICK_REACH, ROTATE_STEP, START_VIEW,
  WHEEL_STEP, ZOOM_STEP, camera, corners, depthOrder, dragged, farWalls, fewFields, hasEffect, keyAction, labelEdges, limitMessage, limitView,
  pick, pickFields, project, projectPoints, readPoints, skipNote, ticks, unit, wheeled, wrapAz,
} from "../../web/js/xyz_model.js";
import { toFields } from "./helpers.mjs";

const v = JSON.parse(readFileSync(new URL("./vectors/FE-125-xyzchart.json", import.meta.url), "utf8"));
const near = (a, b, eps = 1e-6) => assert.ok(Math.abs(a - b) <= eps, `${a} vs ${b}`);

test("FE-125: the constants are the numbers of 9.19o and 4.35", () => {
  const got = { MAX_XYZ_POINTS, FOV, EL_LIMIT, DIST_MIN, DIST_MAX, ROTATE_STEP, ZOOM_STEP, WHEEL_STEP, DRAG_DEGREES, BUCKETS, MIN_DEPTH, PICK_REACH };
  for (const [k, want] of Object.entries(got)) assert.equal(want, v.constants[k], k);
  assert.deepEqual({ ...START_VIEW }, { az: 45, el: 14, dist: 4 });
  assert.equal(EDGES.length, 12);
});

test("FE-125: the corners of the cube for six views", () => {
  const [w, h] = v.box;
  for (const c of v.corners) {
    const cam = camera(c.view, w, h);
    near(cam.f, c.f);
    const got = corners(cam);
    c.corners.forEach(([x, y], i) => {
      near(got[i][0], x, 1e-4);
      near(got[i][1], y, 1e-4);
    });
  }
});

test("FE-125: the half size of the cube has a floor and the room of 8 px", () => {
  const f = (w, h) => camera(START_VIEW, w, h).f;
  const tan20 = Math.tan((20 * Math.PI) / 180);
  near(f(400, 300), (300 / 2 - 8) / tan20);
  near(f(300, 400), (300 / 2 - 8) / tan20);
  near(f(20, 20), 10 / tan20);
  near(f(0, 0), 10 / tan20);
});

test("FE-125: the screen place of twelve points", () => {
  const [w, h] = v.box;
  const cam = camera(v.points.view, w, h);
  v.points.scene.forEach((p, i) => {
    const got = project(cam, ...p);
    near(got.sx, v.points.screen[i][0], 1e-4);
    near(got.sy, v.points.screen[i][1], 1e-4);
    near(got.zc, v.points.screen[i][2], 1e-5);
  });
});

test("FE-125: the far walls and the edges of the labels for eight views", () => {
  const [w, h] = v.box;
  for (const e of v.edges) {
    const cam = camera(e.view, w, h);
    assert.deepEqual(farWalls(cam), e.walls, JSON.stringify(e.view));
    assert.deepEqual(labelEdges(cam), e.edges, JSON.stringify(e.view));
  }
});

/** Runs `ticks` in a worker with a time limit: a call that never returns gives `null`. */
function ticksInWorker(lo, hi) {
  const url = new URL("../../web/js/xyz_model.js", import.meta.url).href;
  const code = `import { parentPort, workerData } from "node:worker_threads"; const m = await import(workerData.url); parentPort.postMessage(m.ticks(workerData.lo, workerData.hi, false));`;
  return new Promise((resolve) => {
    const w = new Worker(code, { eval: true, workerData: { url, lo, hi } });
    const timer = setTimeout(() => { w.terminate(); resolve(null); }, 1500);
    w.on("message", (m) => { clearTimeout(timer); w.terminate(); resolve(m); });
    w.on("error", () => { clearTimeout(timer); resolve(null); });
  });
}

timingTest("FE-125: the ticks of a range of a few ulps or above 2^53 end, with at most 6 different values", async () => {
  const ranges = [[0.3, 0.1 + 0.2], [1, 1.0000000000000002], [100, 100.00000000000001], [1e17, 1e17 + 16], [1e17, 1e17 + 32], [1.7958e18, 1.7958e18 + 256], [1.7e18, 1.7e18 + 1024], [2e9 + 1e-7, 2e9 + 5e-7], [-1e308, 1e308]];
  for (const [lo, hi] of ranges) {
    const got = await ticksInWorker(lo, hi);
    assert.notEqual(got, null, `ticks(${lo}, ${hi}) did not return in 1.5 s`);
    assert.ok(got.length >= 1 && got.length <= 6, `${lo} ${hi}: ${got.length} ticks`);
    assert.ok(got.every(Number.isFinite), `${lo} ${hi}: finite ticks`);
    assert.equal(new Set(got).size, got.length, `${lo} ${hi}: the ticks differ`);
  }
});

test("FE-125: a range that overflows when it is subtracted gives finite places and each point one time in the order", () => {
  const fields = toFields([
    { name: "x", kind: "number", values: [-1e308, 0, 1e308] },
    { name: "y", kind: "number", values: [1, 2, 3] },
    { name: "z", kind: "number", values: [3, 3, 3] },
  ].map((c) => ({ name: c.name, kind: c.kind, values: c.values })));
  const pos = readPoints(fields[0], fields[1], fields[2], 3);
  near(unit(1e308, pos.lo[0], pos.hi[0]), 0.5, 1e-12);
  near(unit(-1e308, pos.lo[0], pos.hi[0]), -0.5, 1e-12);
  near(unit(0, pos.lo[0], pos.hi[0]), 0, 1e-12);
  const p = projectPoints(camera(START_VIEW, 400, 300), pos, 5);
  assert.ok(Array.from(p.sx).every(Number.isFinite));
  assert.deepEqual(Array.from(p.order).sort(), [0, 1, 2]);
});

test("FE-125: the ticks of a number axis, of a time axis and of one value", () => {
  for (const t of v.ticks) {
    const got = ticks(t.lo, t.hi, t.time);
    assert.equal(got.length, t.want.length, JSON.stringify(t));
    t.want.forEach((x, i) => near(got[i], x, Math.abs(x) * 1e-12 + 1e-15));
  }
  for (const [lo, hi] of [[0, 1], [3, 97], [-7.3, 1e6], [1e-9, 3e-9], [-1e12, 1e12]]) assert.ok(ticks(lo, hi, false).length <= 6, `${lo} ${hi}`);
});

test("FE-125: the depth order is a stable bucket sort, far first, with no point nearer than MIN_DEPTH", () => {
  for (const c of v.depth) assert.deepEqual(Array.from(depthOrder(Float64Array.from(c.zc), c.zc.length)), c.want, JSON.stringify(c.zc));
  // 20,000 points of equal depth keep the order of the data.
  const n = MAX_XYZ_POINTS;
  const order = depthOrder(new Float64Array(n).fill(3), n);
  assert.equal(order.length, n);
  for (let i = 0; i < n; i++) assert.equal(order[i], i);
});

test("FE-125: the unit of a value in the cube, and the projection of the points", () => {
  assert.equal(unit(5, 0, 10), 0);
  assert.equal(unit(0, 0, 10), -0.5);
  assert.equal(unit(10, 0, 10), 0.5);
  assert.equal(unit(3, 3, 3), 0);
  const pos = { n: 3, x: Float64Array.of(0, 5, 10), y: Float64Array.of(0, 5, 10), z: Float64Array.of(0, 5, 10), lo: [0, 0, 0], hi: [10, 10, 10] };
  const cam = camera({ az: 0, el: 0, dist: 4 }, 400, 300);
  const p = projectPoints(cam, pos, 10);
  // The middle point is on the centre of the box. A point nearer to the camera has a larger disc.
  near(p.sx[1], 200);
  near(p.sy[1], 150);
  assert.ok(p.r[2] > p.r[1] && p.r[1] > p.r[0]);
  near(p.r[1], (0.1 * cam.f) / 4 / 2);
  assert.deepEqual(Array.from(p.order), [0, 1, 2]);
});

// --- FE-126 ---------------------------------------------------------------------------------------------------------------------

const f = (name, kind, values) => ({ name, kind, values });
const frame = () => toFields([f("t", "time", [1, 2, 3]), f("label", "text", ["a", "b", "c"]), f("a", "number", [1, 2, 3]), f("b", "number", [4, 5, 6]), f("c", "number", [7, 8, 9])]);
const names = (fields) => fields.map((x) => x.name);
const o = (x, y, z) => ({ x_field: x, y_field: y, z_field: z });

test("FE-126: a null name takes the first, second and third field of the kind number or time", () => {
  const fields = frame();
  assert.deepEqual(pickFields(fields, names(fields), o(null, null, null)), { x: 0, y: 2, z: 3 });
  // A name takes its field. A null member skips the fields that are taken.
  assert.deepEqual(pickFields(fields, names(fields), o("c", null, null)), { x: 4, y: 0, z: 2 });
  assert.deepEqual(pickFields(fields, names(fields), o(null, "t", null)), { x: 2, y: 0, z: 3 });
  assert.deepEqual(pickFields(fields, names(fields), o("a", "b", "c")), { x: 2, y: 3, z: 4 });
  assert.deepEqual(pickFields(fields, names(fields), o(null, null, "t")), { x: 2, y: 3, z: 0 });
  // The kind number_text counts, and the kind text and bool do not.
  const mixed = toFields([f("s", "text", ["x"]), f("n", "number_text", ["1.5"]), f("d", "number", [2]), f("b", "bool", [true]), f("e", "number", [3])]);
  assert.deepEqual(pickFields(mixed, names(mixed), o(null, null, null)), { x: 1, y: 2, z: 4 });
});

test("FE-126: the errors have the texts of 9.19o", () => {
  const fields = frame();
  const n = names(fields);
  assert.deepEqual(pickFields(fields, n, o("nope", null, null)), { error: "No field has the name nope." });
  assert.deepEqual(pickFields(fields, n, o(null, "label", null)), { error: "The y field label is not a number or time field." });
  assert.deepEqual(pickFields(fields, n, o(null, null, "label")), { error: "The z field label is not a number or time field." });
  assert.deepEqual(pickFields(fields, n, o("label", null, null)), { error: "The x field label is not a number or time field." });
  const two = toFields([f("a", "number", [1]), f("b", "number", [2]), f("s", "text", ["x"])]);
  assert.deepEqual(pickFields(two, names(two), o(null, null, null)), { error: "The data needs three fields of the kind number or time. It has 2." });
  assert.equal(fewFields(0), "The data needs three fields of the kind number or time. It has 0.");
  const none = toFields([f("s", "text", ["x"])]);
  assert.deepEqual(pickFields(none, names(none), o(null, null, null)), { error: "The data needs three fields of the kind number or time. It has 0." });
  assert.equal(limitMessage(20001), "Too many points: 20,001. The limit is 20,000.");
  assert.equal(limitMessage(1234567), "Too many points: 1,234,567. The limit is 20,000.");
  assert.equal(skipNote(1), "1 row has no valid position.");
  assert.equal(skipNote(3), "3 rows have no valid position.");
  assert.equal(skipNote(1200), "1,200 rows have no valid position.");
});

test("FE-126: a row with a value that is not finite is skipped, and the ranges come from the valid rows", () => {
  const fields = toFields([
    f("x", "number", [1, null, 3, 4, 5, 6]),
    f("y", "number", [10, 20, "nan", 40, 50, "inf"]),
    f("z", "number_text", ["1", "2", "3", null, "5", "6"]),
  ]);
  const p = readPoints(fields[0], fields[1], fields[2], 6);
  assert.equal(p.n, 2);
  assert.equal(p.bad, 4);
  assert.deepEqual(Array.from(p.row), [0, 4]);
  assert.deepEqual(Array.from(p.x), [1, 5]);
  assert.deepEqual(Array.from(p.y), [10, 50]);
  assert.deepEqual(Array.from(p.z), [1, 5]);
  assert.deepEqual(p.lo, [1, 10, 1]);
  assert.deepEqual(p.hi, [5, 50, 5]);
  // A negative value is valid. A time field gives its milliseconds.
  const t = toFields([f("t", "time", [1, 2]), f("a", "number", [-1, -2]), f("b", "number", [0, 0])]);
  const q = readPoints(t[0], t[1], t[2], 2);
  assert.deepEqual([q.n, q.bad], [2, 0]);
  assert.deepEqual(Array.from(q.x), [1000, 2000]);
  assert.deepEqual(q.lo, [1000, -2, 0]);
  const empty = readPoints(fields[0], fields[1], fields[2], 0);
  assert.deepEqual([empty.n, empty.bad], [0, 0]);
});

test("FE-126: a number_text value is read with the number grammar of 7.7", () => {
  const fields = toFields([
    f("x", "number", [1, 2, 3, 4, 5, 6]),
    f("y", "number", [1, 2, 3, 4, 5, 6]),
    f("z", "number_text", ["12abc", "0x10", "1e3", " 4", "-5.25", "7"]),
  ]);
  const p = readPoints(fields[0], fields[1], fields[2], 6);
  assert.deepEqual([p.n, p.bad], [2, 4]);
  assert.deepEqual(Array.from(p.row), [4, 5]);
  assert.deepEqual(Array.from(p.z), [-5.25, 7]);
});

// --- FE-127 ---------------------------------------------------------------------------------------------------------------------

test("FE-127: each key and each button changes the view by the steps of 9.19o", () => {
  const s = { ...START_VIEW };
  assert.deepEqual(ACTIONS.left(s), { az: 50, el: 14, dist: 4 });
  assert.deepEqual(ACTIONS.right(s), { az: 40, el: 14, dist: 4 });
  assert.deepEqual(ACTIONS.up(s), { az: 45, el: 9, dist: 4 });
  assert.deepEqual(ACTIONS.down(s), { az: 45, el: 19, dist: 4 });
  assert.deepEqual(ACTIONS.in(s), { az: 45, el: 14, dist: 3.2 });
  assert.deepEqual(ACTIONS.out(s), { az: 45, el: 14, dist: 5 });
  assert.deepEqual(ACTIONS.reset({ az: 1, el: 2, dist: 3 }), START_VIEW);
  const keys = { ArrowLeft: "left", ArrowRight: "right", ArrowUp: "up", ArrowDown: "down", "+": "in", "=": "in", "-": "out", 0: "reset" };
  for (const [key, action] of Object.entries(keys)) assert.equal(keyAction(key), action, key);
  for (const key of ["a", "Escape", "Tab", "1", "_", "Enter", " "]) assert.equal(keyAction(key), null, key);
});

test("FE-127: the elevation and the distance stop at their ends, and the azimuth wraps", () => {
  let view = { az: 0, el: 87, dist: 1.3 };
  view = ACTIONS.down(view);
  assert.equal(view.el, 89);
  view = ACTIONS.in(view);
  assert.equal(view.dist, 1.2);
  assert.equal(hasEffect("down", view), false);
  assert.equal(hasEffect("in", view), false);
  assert.equal(hasEffect("up", view), true);
  assert.equal(hasEffect("out", view), true);
  const low = { az: 10, el: -89, dist: 10 };
  assert.deepEqual([hasEffect("up", low), hasEffect("out", low), hasEffect("down", low), hasEffect("in", low)], [false, false, true, true]);
  assert.equal(ACTIONS.right({ az: 3, el: 0, dist: 4 }).az, 358);
  assert.equal(ACTIONS.left({ az: 358, el: 0, dist: 4 }).az, 3);
  assert.equal(wrapAz(-720.5), 359.5);
  assert.equal(wrapAz(360), 0);
  assert.deepEqual(limitView({ az: 400, el: 120, dist: 99 }), { az: 40, el: 89, dist: 10 });
  assert.deepEqual(limitView({ az: 0, el: -120, dist: 0.1 }), { az: 0, el: -89, dist: 1.2 });
  assert.equal(hasEffect("reset", START_VIEW), false);
});

test("FE-127: a drag of 100 px to the right and 50 px down turns the view by -40 and +20 degrees", () => {
  assert.deepEqual(dragged({ az: 100, el: 0, dist: 4 }, 100, 50), { az: 60, el: 20, dist: 4 });
  assert.deepEqual(dragged({ az: 10, el: 0, dist: 4 }, 100, 0), { az: 330, el: 0, dist: 4 });
  assert.equal(dragged({ az: 0, el: 80, dist: 4 }, 0, 100).el, 89);
  assert.equal(dragged({ az: 0, el: -80, dist: 4 }, 0, -100).el, -89);
  // A drag to the right moves a point at the front of the cube to the right on the screen.
  const before = { az: 45, el: 14, dist: 4 };
  const after = dragged(before, 50, 0);
  const front = [0.5 * Math.sin((45 * Math.PI) / 180), 0, 0.5 * Math.cos((45 * Math.PI) / 180)];
  assert.ok(project(camera(after, 400, 300), ...front).sx > project(camera(before, 400, 300), ...front).sx);
  // A drag down moves it down.
  const down = dragged(before, 0, 50);
  assert.ok(project(camera(down, 400, 300), ...front).sy > project(camera(before, 400, 300), ...front).sy);
});

test("FE-127: the wheel changes the distance by the sign of the turn, not by its size", () => {
  const s = { ...START_VIEW };
  near(wheeled(s, -1).dist, 4 / 1.1, 1e-12);
  near(wheeled(s, -500).dist, 4 / 1.1, 1e-12);
  near(wheeled(s, 1).dist, 4 * 1.1, 1e-12);
  near(wheeled(s, 120).dist, 4 * 1.1, 1e-12);
  assert.deepEqual(wheeled(s, 0), s);
  assert.equal(wheeled({ ...s, dist: 1.25 }, -100).dist, 1.2);
  assert.equal(wheeled({ ...s, dist: 9.5 }, 100).dist, 10);
});

test("FE-127: the pick takes the point that the page draws last, within the radius and 3 px", () => {
  // Two discs that overlap: the later one in the order wins. The order is far to near, so the nearer disc wins.
  const proj = {
    order: Uint32Array.of(1, 0, 2),
    sx: Float64Array.of(100, 100, 200),
    sy: Float64Array.of(100, 100, 100),
    r: Float64Array.of(10, 10, 5),
    zc: Float64Array.of(3, 4, 3),
  };
  assert.equal(pick(proj, 100, 100), 0);
  assert.equal(pick(proj, 100 + 10 + PICK_REACH, 100), 0);
  assert.equal(pick(proj, 100 + 10 + PICK_REACH + 0.01, 100), -1);
  assert.equal(pick(proj, 200, 100 + 8), 2);
  assert.equal(pick(proj, 200, 100 + 8.01), -1);
  assert.equal(pick({ ...proj, order: new Uint32Array(0) }, 100, 100), -1);
  // A point behind the camera is not in the order, so it cannot be picked.
  const cam = camera({ az: 0, el: 0, dist: 1.2 }, 400, 300);
  const pos = { n: 2, x: Float64Array.of(0, 1), y: Float64Array.of(0, 1), z: Float64Array.of(0, 1), lo: [0, 0, 0], hi: [1, 1, 1] };
  const p = projectPoints({ ...cam, dist: 0.55 }, pos, 5);
  assert.deepEqual(Array.from(p.order), [0]);
  assert.equal(p.zc[1] < MIN_DEPTH, true);
});
