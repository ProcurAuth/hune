// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-120 to FE-123 (9.19n, 4.33l): the pure model of the calendar heatmap. FE-120: the rows, the day of a row in a zone, the days and the seven
// calculations. FE-121: the grid, the sizes, the month labels and the keys. FE-122: the levels, the empty days and the legend. FE-123: the frame, the errors and the caps.
import test from "node:test";
import assert from "node:assert/strict";
import {
  CALENDAR_MAX_CELL, CALENDAR_MIN_CELL, MAX_CALENDAR_DAYS, MAX_CALENDAR_ROWS, buildDays, colourDays, dayAt, dayNumber, describe, gridOf, keyAtDay, labelRows, layoutOf, monthLabels,
  moveDay, offsetTable, pickFields, rowOf, swatchCount, swatchIndex, tooManyDays, tooManyRows, visibleColumns, weekdayNames,
} from "../../web/js/calendar_model.js";
import { heatPalette, levelOf } from "../../web/js/heat_model.js";
import { zoneClock } from "../../web/js/zone.js";

const DAY = 86400000;
const utc = (y, m, d, h = 0, mi = 0) => Date.UTC(y, m - 1, d, h, mi);
const COLOR = { mode: "scheme", scheme: "greens", fill: "dark-green", scale: "exponential", exponent: 0.5, steps: 4, reverse: false, min: 0, max: null };
const OPTS = { calc: "total", range: "panel", week_start: "sunday", color: COLOR, hide_le: 0, cell_gap: 3, show_month_labels: true, show_weekday_labels: true, show_legend: true, tooltip: { mode: "single" } };
const num = (values) => ({ kind: "number", name: "value", values: Float64Array.from(values), nulls: Uint8Array.from(values, (v) => (Number.isNaN(v) ? 1 : 0)), config: {} });
const time = (values) => ({ kind: "time", name: "time", values: Float64Array.from(values), nulls: Uint8Array.from(values, (v) => (Number.isNaN(v) ? 1 : 0)), config: {} });
const frame = (times, values) => [time(times), num(values)];
const run = (times, values, o = {}, range = { from: NaN, to: NaN }, zone = "utc") => buildDays({ fields: frame(times, values), options: { ...OPTS, range: "data", ...o }, range, clock: zoneClock(zone) });
const dayText = (key) => `${Math.floor(key / 10000)}-${String((Math.floor(key / 100) % 100)).padStart(2, "0")}-${String(key % 100).padStart(2, "0")}`;
// The day of a time in a zone by the plain rule: one call of Intl for each time.
const direct = (ms, zone) => (zone === "utc" ? new Date(ms).toISOString().slice(0, 10) : new Intl.DateTimeFormat("en-CA", { timeZone: zone, year: "numeric", month: "2-digit", day: "2-digit" }).format(ms));
const ordinal = (text) => Math.round(Date.parse(`${text}T00:00:00Z`) / DAY);

// ---- FE-120: the days and the values -------------------------------------------------------------------------------------------

test("FE-120: the table of offsets gives the day that a call of the clock gives, in each zone, also out of order and on the days of a change", () => {
  const zones = ["utc", "Europe/Paris", "America/Los_Angeles", "Asia/Tokyo", "Pacific/Kiritimati", "Australia/Lord_Howe", "Asia/Kolkata", "America/St_Johns"];
  const lo = utc(2025, 12, 20);
  const hi = utc(2027, 1, 10);
  let seed = 7;
  const rnd = () => (seed = (seed * 1103515245 + 12345) & 0x7fffffff) / 0x7fffffff;
  const times = [];
  // Random times, and the times around each change of the offset of the year (the days of the changes of Europe, America and Lord Howe).
  for (let i = 0; i < 4000; i++) times.push(lo + Math.floor(rnd() * (hi - lo)));
  for (const [y, m, d] of [[2026, 3, 29], [2026, 10, 25], [2026, 3, 8], [2026, 11, 1], [2026, 4, 5], [2026, 10, 4]]) for (let h = -26; h <= 50; h += 1) for (const mi of [0, 29, 30, 59]) times.push(utc(y, m, d, 0, 0) + h * 3600000 + mi * 60000);
  for (const zone of zones) {
    const dayOf = offsetTable(zoneClock(zone), lo - 2 * DAY, hi + 2 * DAY);
    for (const t of times) assert.equal(dayOf(t), ordinal(direct(t, zone)), `${zone} ${new Date(t).toISOString()}`);
  }
  // The browser zone follows the local rules of the host.
  const dayOf = offsetTable(zoneClock("browser"), lo - 2 * DAY, hi + 2 * DAY);
  for (const t of times.slice(0, 500)) {
    const d = new Date(t);
    assert.equal(dayOf(t), ordinal(`${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`));
  }
});

test("FE-120: the rows that have no time or no finite value are skipped, and a number_text value is read with Number(text)", () => {
  const t0 = utc(2026, 3, 2, 12);
  const m = run([t0, NaN, t0 + DAY, t0 + 2 * DAY, t0 + 3 * DAY], [1, 5, NaN, Infinity, 4]);
  assert.equal(m.kept, 2);
  assert.deepEqual([m.first, m.last, m.days], [20260302, 20260305, 4]);
  assert.deepEqual([...m.value].map((v) => (Number.isNaN(v) ? null : v)), [1, null, null, 4]);
  const text = { kind: "number_text", name: "n", values: ["7", "", "x", "1e2"], num: Float64Array.from([7, NaN, NaN, 100]), nulls: Uint8Array.from([0, 0, 0, 0]), config: {} };
  const r = buildDays({ fields: [time([t0, t0 + DAY, t0 + 2 * DAY, t0 + 3 * DAY]), text], options: { ...OPTS, range: "data" }, range: { from: NaN, to: NaN }, clock: zoneClock("utc") });
  assert.deepEqual([...r.value].map((v) => (Number.isNaN(v) ? null : v)), [7, null, null, 100]);
});

test("FE-120: the seven calculations on the day of the table of B491, with rows out of order and two rows with one time", () => {
  const T = (d, h) => utc(2026, 3, d, h);
  const rows = [[T(2, 1), 1], [T(2, 5), 2], [T(2, 9), 3], [T(2, 20), 10], [T(3, 20), 7], [T(3, 2), 4], [T(3, 11), 9], [T(13, 10), 5], [T(13, 10), 9], [T(9, 1), NaN], [T(9, 2), 6]];
  const want = {
    total: { 2: 16, 3: 20, 13: 14, 9: 6 }, count: { 2: 4, 3: 3, 13: 2, 9: 1 }, mean: { 2: 4, 3: 20 / 3, 13: 7, 9: 6 }, max: { 2: 10, 3: 9, 13: 9, 9: 6 },
    min: { 2: 1, 3: 4, 13: 5, 9: 6 }, last_not_null: { 2: 10, 3: 7, 13: 5, 9: 6 }, first_not_null: { 2: 1, 3: 4, 13: 5, 9: 6 },
  };
  for (const [calc, days] of Object.entries(want)) {
    const m = run(rows.map((r) => r[0]), rows.map((r) => r[1]), { calc });
    for (const [d, v] of Object.entries(days)) assert.ok(Math.abs(m.value[Number(d) - 2] - v) < 1e-12, `${calc} day ${d}: ${m.value[Number(d) - 2]} against ${v}`);
    // A value is never rounded.
    assert.ok(Number.isNaN(m.value[2]), `${calc}: a day with no row has no value`);
  }
  assert.equal(run([T(10, 1), T(10, 2)], [1.234, 1.234], { calc: "total" }).value[0], 2.468);
});

test("FE-120: the first day and the last day, for both values of range", () => {
  const rows = [utc(2026, 3, 5, 10), utc(2026, 3, 20, 10)];
  const p = run(rows, [1, 2], { range: "panel" }, { from: utc(2026, 3, 1), to: utc(2026, 3, 31, 23, 59) });
  assert.deepEqual([p.first, p.last, p.days], [20260301, 20260331, 31]);
  assert.equal(p.value[4], 1);
  assert.equal(p.value[19], 2);
  const d = run(rows, [1, 2], { range: "data" }, { from: utc(2026, 3, 1), to: utc(2026, 3, 31) });
  assert.deepEqual([d.first, d.last, d.days], [20260305, 20260320, 16]);
  // A `to` at the start of a day gives that day. Rows of days outside the range are ignored.
  const edge = run([utc(2026, 3, 1, 10), utc(2026, 3, 10, 10), utc(2026, 3, 20, 10)], [1, 2, 3], { range: "panel" }, { from: utc(2026, 3, 10), to: utc(2026, 3, 11) });
  assert.deepEqual([edge.first, edge.last, edge.days], [20260310, 20260311, 2]);
  assert.deepEqual([...edge.value].map((v) => (Number.isNaN(v) ? null : v)), [2, null]);
  // The zone decides: 23:30 UTC on 10 March is 11 March in Paris and 10 March in Los Angeles.
  const t = utc(2026, 3, 10, 23, 30);
  assert.equal(run([t], [1], {}, undefined, "Europe/Paris").first, 20260311);
  assert.equal(run([t], [1], {}, undefined, "America/Los_Angeles").first, 20260310);
  // The end of the daylight saving time in Paris (25 October 2026): 17 days from 18 October to 3 November, each one with its cell.
  const rowsDst = Array.from({ length: 17 }, (_, i) => utc(2026, 10, 18 + i, 10));
  const dst = run(rowsDst, rowsDst.map(() => 1), { range: "panel" }, { from: utc(2026, 10, 17, 22), to: utc(2026, 11, 3, 22, 59) }, "Europe/Paris");
  assert.deepEqual([dst.days, dst.first, dst.last], [17, 20261018, 20261103]);
  assert.ok([...dst.value].every((v) => v === 1));
  assert.deepEqual(Array.from({ length: dst.days }, (_, i) => dayText(keyAtDay(dst, i))).filter((x, i, a) => a.indexOf(x) === i).length, 17);
});

// ---- FE-121: the grid and the sizes ------------------------------------------------------------------------------------------------

test("FE-121: the row of a day and the number of weeks for the three week starts", () => {
  // 2026-03-01 is a Sunday.
  assert.deepEqual(["sunday", "monday", "saturday"].map((w) => rowOf(20260301, w)), [0, 6, 1]);
  assert.deepEqual(["sunday", "monday", "saturday"].map((w) => rowOf(20260309, w)), [1, 0, 2]);
  const m = { first: 20260101, days: 365 };
  assert.deepEqual(gridOf(m, "sunday"), { row0: 4, nw: 53 });
  assert.deepEqual(gridOf(m, "monday"), { row0: 3, nw: 53 });
  assert.deepEqual(gridOf({ first: 20260301, days: 31 }, "sunday"), { row0: 0, nw: 5 });
  assert.deepEqual(gridOf({ first: 20260310, days: 1 }, "monday"), { row0: 1, nw: 1 });
  assert.deepEqual(weekdayNames("monday"), ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]);
  assert.deepEqual(weekdayNames("saturday"), ["Sat", "Sun", "Mon", "Tue", "Wed", "Thu", "Fri"]);
  assert.deepEqual(labelRows(10, 3), [0, 1, 2, 3, 4, 5, 6]);
  assert.deepEqual(labelRows(10, 2), [1, 3, 5]);
  assert.deepEqual(labelRows(11, 2), [0, 1, 2, 3, 4, 5, 6]);
});

test("FE-121: the cell size for 12 boxes: the gutters, the legend band, the gap, the least size 8 and the largest size 64", () => {
  const lay = (w, h, nw, o = {}) => layoutOf({ w, h }, { ...OPTS, ...o }, nw);
  // A year at 1,300 x 700: width fit floor((1300 - 28 - 52 * 3) / 53) = 21, height fit floor((700 - 20 - 29 - 18) / 7) = 90.
  let l = lay(1300, 700, 53);
  assert.deepEqual([l.left, l.top, l.legend, l.size, l.plotW, l.plotH, l.scrolls], [28, 20, 29, 21, 28 + 53 * 21 + 52 * 3, 20 + 7 * 21 + 18, false]);
  // The gutters and the band depend on the labels and on the legend.
  l = lay(1300, 700, 53, { show_weekday_labels: false, show_month_labels: false, show_legend: false });
  assert.deepEqual([l.left, l.top, l.legend, l.size], [5, 5, 0, Math.floor((1300 - 5 - 52 * 3) / 53)]);
  // The size is the smallest of the two fits and the largest size.
  assert.equal(lay(1300, 700, 5).size, 64);
  l = lay(1300, 150, 5);
  assert.equal(l.size, Math.floor((150 - 20 - 29 - 18) / 7));
  // A grid that needs less than the least size takes the least size and scrolls to the side.
  l = lay(400, 700, 145);
  assert.deepEqual([l.size, l.scrolls, l.plotW], [CALENDAR_MIN_CELL, true, 28 + 145 * 8 + 144 * 3]);
  l = lay(300, 100, 3);
  assert.equal(l.size, CALENDAR_MIN_CELL);
  assert.equal(CALENDAR_MAX_CELL, 64);
  // A gap of 25 and of 0.
  assert.equal(lay(1300, 700, 53, { cell_gap: 25 }).size, 8);
  assert.equal(lay(1300, 700, 53, { cell_gap: 0 }).size, Math.floor((1300 - 28) / 53));
  // The size of a range of 10 years at 1,280 px: 8, and the plot is wider than the body.
  l = lay(1264, 700, 523);
  assert.deepEqual([l.size, l.scrolls], [8, true]);
});

test("FE-121: the visible columns, the day under a point and the move of the active day", () => {
  const lay = layoutOf({ w: 400, h: 400 }, OPTS, 100);
  const pitch = lay.size + lay.gap;
  assert.equal(lay.size, 8);
  assert.deepEqual(visibleColumns(lay, 400, 0, 100), [0, Math.floor((400 - 28) / pitch)]);
  for (const scroll of [0, 100, 555, 1000, 1000000]) {
    const [c0, c1] = visibleColumns(lay, 400, scroll, 100);
    assert.ok(c0 <= c1 || scroll > 1000, `${scroll}`);
    assert.ok(c0 >= 0 && c1 <= 99);
  }
  const m = { first: 20260301, days: 31, value: new Float64Array(31).fill(1) };
  const grid = gridOf(m, "sunday");
  const small = layoutOf({ w: 400, h: 400 }, OPTS, grid.nw);
  const at = (d) => ({ x: small.left + Math.floor((d + grid.row0) / 7) * (small.size + small.gap) + 1, y: small.top + ((d + grid.row0) % 7) * (small.size + small.gap) + 1 });
  for (const d of [0, 1, 7, 30]) assert.equal(dayAt(m, grid, small, at(d).x, at(d).y, 0), d);
  // The gap, the gutter, the band of the labels and a cell after the last day give -1.
  assert.equal(dayAt(m, grid, small, small.left + small.size + 1, small.top + 1, 0), -1);
  assert.equal(dayAt(m, grid, small, 5, small.top + 1, 0), -1);
  assert.equal(dayAt(m, grid, small, small.left + 1, 5, 0), -1);
  assert.equal(dayAt(m, grid, small, at(30).x + (small.size + small.gap), at(30).y, 0), -1);
  // The keys: one day, one week, one month, and no move out of the grid.
  const v = { first: 20260301, days: 92 };
  const k = (d, key) => moveDay(v, d, key);
  assert.deepEqual(["ArrowDown", "ArrowUp", "ArrowRight", "ArrowLeft"].map((key) => k(10, key)), [11, 9, 17, 3]);
  assert.deepEqual([k(0, "ArrowUp"), k(0, "ArrowLeft"), k(91, "ArrowDown"), k(91, "ArrowRight"), k(5, "Home"), k(5, "End")], [0, 0, 91, 91, 0, 91]);
  assert.equal(dayText(keyAtDay(v, k(91, "PageUp"))), "2026-04-30");
  assert.equal(dayText(keyAtDay(v, k(60, "PageUp"))), "2026-03-30");
  assert.equal(dayText(keyAtDay(v, k(0, "PageDown"))), "2026-04-01");
  assert.equal(dayText(keyAtDay(v, k(30, "PageDown"))), "2026-04-30");
  assert.equal(k(3, "PageUp"), 0);
  assert.equal(k(80, "PageDown"), 91);
  assert.equal(k(4, "a"), 4);
});

test("FE-121: the month labels of six ranges, with the rule of the column 0", () => {
  const labels = (first, days, ws = "sunday") => {
    const m = { first, days };
    return monthLabels(m, gridOf(m, ws));
  };
  // A year from 1 January (a Thursday): the column 0 and the column 1 are in January, so the label of January is at the column 0.
  assert.deepEqual(labels(20260101, 365).slice(0, 3), [[0, "Jan"], [5, "Feb"], [9, "Mar"]]);
  // One month that starts on the week start: its label shows.
  assert.deepEqual(labels(20260301, 31), [[0, "Mar"]]);
  // The range of B492: 22 February (a Sunday) to 12 April. The column 1 starts on 1 March, so the label of the column 0 is left out.
  assert.deepEqual(labels(20260222, 50), [[1, "Mar"], [6, "Apr"]]);
  // With the week start Monday, the column 1 starts on 23 February: the column 0 keeps its label.
  assert.deepEqual(labels(20260222, 50, "monday"), [[0, "Feb"], [2, "Mar"], [7, "Apr"]]);
  // One day, and a range of a few days across a month.
  assert.deepEqual(labels(20260310, 1), [[0, "Mar"]]);
  assert.deepEqual(labels(20260329, 10), [[1, "Apr"]]);
});

// ---- FE-122: the levels, the empty days and the legend --------------------------------------------------------------------------

test("FE-122: the level of 21 values with steps 4, min 0 and max 20, and the empty days", () => {
  const v = Array.from({ length: 21 }, (_, i) => i);
  const m = { days: 21, value: Float64Array.from(v) };
  const c = colourDays(m, OPTS);
  assert.deepEqual([c.min, c.max, c.count, c.top], [0, 20, 20, 20]);
  const want = v.map((x) => (x === 0 ? -1 : Math.min(3, Math.floor((4 * x) / 20))));
  assert.deepEqual([...c.level], want);
  // The level is the level of the heatmap.
  for (let i = 1; i <= 20; i++) assert.equal(c.level[i], levelOf(i, 0, 20, 4));
  // hide_le: null keeps the day of 0. A hide_le of 10 makes the days up to 10 empty days.
  assert.equal(colourDays(m, { ...OPTS, hide_le: null }).level[0], 0);
  const h = colourDays(m, { ...OPTS, hide_le: 10, color: { ...COLOR, min: null } });
  assert.deepEqual([h.min, h.max, h.count], [11, 20, 10]);
  assert.ok([...h.level].slice(0, 11).every((x) => x === -1));
  // A negative value and a value between 0 and 1: the negative value is an empty day, and 0.5 has a step of its own (the scale has no rule of 1).
  const n = colourDays({ days: 3, value: Float64Array.from([-3, 0.5, 1]) }, OPTS);
  assert.deepEqual([...n.level], [-1, 2, 3]);
  assert.deepEqual([n.min, n.max], [0, 1]);
  // No value day: the range is 0 and 0, and `max` of the options wins.
  const none = colourDays({ days: 2, value: Float64Array.from([NaN, 0]) }, OPTS);
  assert.deepEqual([none.min, none.max, none.count, none.top], [0, 0, 0, -1]);
  assert.equal(colourDays(m, { ...OPTS, color: { ...COLOR, max: 40 } }).max, 40);
  // The days with a value that are not finite are empty days.
  assert.deepEqual([...colourDays({ days: 2, value: Float64Array.from([NaN, 2]) }, OPTS).level], [-1, 3]);
});

test("FE-122: the palette of each scheme in both themes, the mode opacity, and the swatches of the legend", () => {
  for (const dark of [true, false]) {
    for (const scheme of ["oranges", "blues", "greens", "greys", "purples", "reds", "yl_or_rd", "rd_yl_gn", "spectral", "viridis"]) {
      const p = heatPalette({ ...COLOR, scheme }, dark);
      assert.equal(p.length, 4, `${scheme} ${dark}`);
      assert.ok(p.every((x) => /^#[0-9a-f]{6}$/.test(x)));
    }
    const o = heatPalette({ ...COLOR, mode: "opacity", fill: "#ff0000", scale: "linear", steps: 5 }, dark);
    assert.deepEqual(o.map((x) => x.slice(7)), ["00", "40", "80", "bf", "ff"]);
  }
  // The dark theme goes from the dark colour to the light colour (the low count is dark).
  assert.notEqual(heatPalette(COLOR, true)[0], heatPalette(COLOR, false)[0]);
  assert.deepEqual([2, 4, 128].map(swatchCount), [2, 4, 4]);
  assert.deepEqual([0, 1, 2, 3].map((i) => swatchIndex(i, 4, 4)), [0, 1, 2, 3]);
  assert.deepEqual([0, 1, 2, 3].map((i) => swatchIndex(i, 4, 128)), [0, 42, 85, 127]);
  assert.deepEqual([0, 1].map((i) => swatchIndex(i, 2, 2)), [0, 1]);
});

// ---- FE-123: the frame, the errors and the caps --------------------------------------------------------------------------------

test("FE-123: the fields: the error texts, the first number field, a hidden field and the state empty", () => {
  assert.deepEqual(pickFields([num([1])]), { error: "The data has no time column." });
  assert.deepEqual(pickFields([time([1])]), { error: "The data has no number column." });
  assert.deepEqual(pickFields([{ kind: "text", name: "t", values: ["a"], config: {} }, num([1])]), { error: "The data has no time column." });
  const hidden = { ...num([5]), name: "hidden", config: { hide_from: { viz: true } } };
  assert.deepEqual(pickFields([num([1]), time([1]), hidden, num([2])]), { time: 1, value: 0 });
  assert.deepEqual(pickFields([time([1]), hidden, { ...num([2]), name: "b" }]), { time: 0, value: 2 });
  assert.deepEqual(pickFields([time([1]), hidden]), { error: "The data has no number column." });
  // A frame with no row or no kept row is `empty`.
  assert.deepEqual(run([], []), { empty: true });
  assert.deepEqual(run([NaN, 5], [1, NaN]), { empty: true });
});

test("FE-123: a row outside the range of the panel leaves the empty grid of the range, not the state empty (9.19n, section 2, rule 4)", () => {
  const m = run([utc(2026, 3, 1, 10)], [1], { range: "panel" }, { from: utc(2026, 4, 1), to: utc(2026, 4, 10) });
  assert.equal(m.empty, undefined);
  assert.deepEqual([m.first, m.last, m.days, m.kept], [20260401, 20260410, 10, 1]);
  assert.ok(Array.from(m.value).every(Number.isNaN), "no value day");
  const c = colourDays(m, OPTS);
  assert.deepEqual([c.count, c.min, c.max, c.top], [0, 0, 0, -1]);
  assert.equal(describe(m, c, String), "10 days from 2026-04-01 to 2026-04-10. 0 days have a value.");
  // A frame with no kept row stays empty, also with the range of the panel.
  assert.deepEqual(run([NaN], [1], { range: "panel" }, { from: utc(2026, 4, 1), to: utc(2026, 4, 10) }), { empty: true });
});

test("FE-123: a day whose sum passes the largest number is an error for the calculations total and mean, and not for the others (9.19n, section 1, rule 7)", () => {
  const same = [utc(2026, 3, 1, 10), utc(2026, 3, 1, 11)];
  const text = "The values of a day are too large to add up.";
  for (const calc of ["total", "mean"]) assert.deepEqual(run(same, [1e308, 1e308], { calc }), { error: text }, calc);
  assert.deepEqual(run(same, [-1e308, -1e308], { calc: "total" }), { error: text });
  for (const calc of ["count", "min", "max", "first_not_null", "last_not_null"]) {
    const m = run(same, [1e308, 1e308], { calc });
    assert.equal(m.error, undefined, calc);
    assert.ok(Number.isFinite(m.value[0]), calc);
  }
  assert.equal(run(same, [1e308, 1e307], { calc: "total" }).value[0], 1.1e308);
});

test("FE-123: the caps: the messages, the count before any work, and the text of a count of 1e15", () => {
  assert.equal(MAX_CALENDAR_ROWS, 500000);
  assert.equal(MAX_CALENDAR_DAYS, 3660);
  assert.equal(tooManyRows(500001), "Too many rows: 500,001. The limit is 500,000. Group the rows by day in the SQL.");
  assert.equal(tooManyDays(3661), "Too many days: 3,661. The limit is 3,660. Use a shorter time range.");
  assert.equal(tooManyDays(1e15), "Too many days: more than 1,000,000,000,000,000. The limit is 3,660. Use a shorter time range.");
  assert.equal(tooManyRows(Infinity), "Too many rows: more than 1,000,000,000,000,000. The limit is 500,000. Group the rows by day in the SQL.");
  // The rows cap comes before a read of a time: a time field that throws on a read is never read.
  const trap = { kind: "time", name: "t", values: { length: 500001, get 0() { throw new Error("read"); } }, nulls: null, config: {} };
  assert.deepEqual(buildDays({ fields: [trap, num([1])], options: OPTS, range: { from: 0, to: 1 }, clock: zoneClock("utc") }), { limit: tooManyRows(500001) });
  // 3,660 days draw, 3,661 days give the limit. The days are counted before the grid.
  const from = utc(2026, 1, 1);
  const days = (n) => run([from + 10 * 3600000], [1], { range: "panel" }, { from, to: from + n * DAY - 60000 });
  assert.equal(days(3660).days, 3660);
  assert.deepEqual(days(3661), { limit: tooManyDays(3661) });
  // The range of the data counts the same way.
  assert.deepEqual(run([from, from + 4000 * DAY], [1, 1]), { limit: tooManyDays(4001) });
  assert.equal(run([from, from + 3659 * DAY], [1, 1]).days, 3660);
});

test("FE-123: the description, and the model of 500,000 rows is linear (a hostile order of the rows costs no more calls of the clock than the days)", () => {
  const m = run([utc(2026, 3, 1, 10), utc(2026, 3, 3, 10)], [2, 9]);
  const c = colourDays(m, OPTS);
  assert.equal(describe(m, c, (v) => String(v)), "3 days from 2026-03-01 to 2026-03-03. 2 days have a value. The highest value is 9 on 2026-03-03.");
  assert.equal(describe({ ...m, days: 1 }, { count: 0, top: -1 }, String), "1 day from 2026-03-01 to 2026-03-03. 0 days have a value.");
  // 100,000 rows in a random order over 1,000 days in a zone with changes: the calls of the clock stay near one for each day.
  let calls = 0;
  const base = zoneClock("Europe/Paris");
  const clock = { ...base, parts: (ms) => (calls++, base.parts(ms)) };
  let seed = 3;
  const rnd = () => (seed = (seed * 1103515245 + 12345) & 0x7fffffff) / 0x7fffffff;
  const n = 100000;
  const times = Float64Array.from({ length: n }, () => utc(2026, 1, 1) + Math.floor(rnd() * 1000 * DAY));
  const r = buildDays({ fields: [time(times), num(Array.from({ length: n }, () => 1))], options: { ...OPTS, range: "data" }, range: { from: NaN, to: NaN }, clock });
  assert.ok(calls < 1200 + 40, `${calls} calls of the clock for ${r.days} days`);
  assert.equal([...r.value].reduce((a, b) => a + (Number.isNaN(b) ? 0 : b), 0), n);
  assert.equal(dayNumber(20260101), Math.round(utc(2026, 1, 1) / DAY));
});
