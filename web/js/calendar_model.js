// The calendar heatmap: the days, the values, the grid, the sizes and the caps (9.19n, 4.33l, FE-120 to FE-124).
// Pure module: no DOM access. `panels/calendar_heatmap.js` is the only page module that imports it.
// The dashboard zone decides the day (9.19n, section 2): the day of a row comes from the zone clock, never from a local `Date`.
import { finite, isNumber, hidden, plain } from "./bucket_model.js";
import { levelOf } from "./heat_model.js";
import { addDays, dayText, keyOf, weekday } from "./time_calendar.js";

/** The cap of the rows of the frame of one calendar (9.19n, section 7). */
export const MAX_CALENDAR_ROWS = 500000;
/** The cap of the days from the first day to the last day of the grid (9.19n, section 7). */
export const MAX_CALENDAR_DAYS = 3660;
/** The least size of a cell in CSS pixels (9.19n, section 3). A grid that needs less scrolls to the side. */
export const CALENDAR_MIN_CELL = 8;
/** The largest size of a cell in CSS pixels (9.19n, section 3). */
export const CALENDAR_MAX_CELL = 64;

const DAY_MS = 86400000;
/** The English names of the months and of the days (9.19n, section 3, rules 8 and 9). The days start on Monday, as `time_calendar.js` does. */
export const MONTHS = Object.freeze(["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]);
export const WEEKDAYS = Object.freeze(["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]);
/** The row of the weekday that starts the week: the place of the day in the week of `time_calendar.js` (0 for Monday). */
const START = Object.freeze({ monday: 0, saturday: 5, sunday: 6 });

/** The message of a frame that has more rows than the cap (9.19n, section 7, rule 1). */
export const tooManyRows = (n) => `Too many rows: ${plain(n)}. The limit is ${plain(MAX_CALENDAR_ROWS)}. Group the rows by day in the SQL.`;
/** The message of a range that has more days than the cap (9.19n, section 7, rule 2). */
export const tooManyDays = (n) => `Too many days: ${plain(n)}. The limit is ${plain(MAX_CALENDAR_DAYS)}. Use a shorter time range.`;
/** The error of a day whose sum passes the largest number (9.19n, section 1, rule 7). */
const SUM_ERROR = "The values of a day are too large to add up.";

/** The number of the day of a day key, counted from 1970-01-01. */
export function dayNumber(key) {
  return Math.round(Date.UTC(Math.floor(key / 10000), (Math.floor(key / 100) % 100) - 1, key % 100) / DAY_MS);
}

/**
 * The time field and the value field of a frame (9.19n, section 1, rules 1 and 2). `fields` are the fields after the transforms.
 * Gives `{ time, value }` (indexes in `fields`) or `{ error }`. The time field is the first of the kind `time`. The value field is the
 * first of the kind `number` or `number_text` that has no `hide_from.viz`.
 */
export function pickFields(fields) {
  const time = fields.findIndex((f) => f.kind === "time");
  if (time < 0) return { error: "The data has no time column." };
  const value = fields.findIndex((f) => isNumber(f) && !hidden(f));
  if (value < 0) return { error: "The data has no number column." };
  return { time, value };
}

/** The number of a cell of the value field: a `number_text` is read with `Number(text)`, and a text that is not a number gives NaN (9.19n, section 1, rule 2). */
function valueAt(field, i) {
  if (field.kind === "number") return field.values[i];
  const text = field.values[i];
  return text === null || text === undefined || String(text).trim() === "" ? NaN : Number(text);
}

/** The time of a row, or NaN for a time that is null (9.19n, section 1, rule 3). */
const timeAt = (field, i) => (field.nulls && field.nulls[i] ? NaN : field.values[i]);

/** The offset of a zone at a time, in milliseconds: the wall clock of the zone less the time (to the second). `clock` is `zoneClock(zone)` of `zone.js`. */
const offsetOf = (clock, ms) => {
  const p = clock.parts(ms);
  return Date.UTC(p.y, p.mo - 1, p.d, p.h, p.mi, p.s) - Math.floor(ms / 1000) * 1000;
};

/**
 * The reader of the day of a time in a zone (9.19n, section 2, rules 1 and 2). It gives `ordinal(t)`: the number of the day of `t` in the zone, counted
 * from 1970-01-01 (`dayNumber` of the day key). The wall clock of a time is the time plus the offset of the zone, so a day is `floor((t + offset) / 86400000)`.
 * The reader finds the offsets of the window `lo` to `hi` once: one call of the clock for each 24 hours, and a bisection to the second for each change
 * of the offset. A zone does not change its offset two times in 24 hours. The work then does not depend on the number or on the order of the rows.
 */
export function offsetTable(clock, lo, hi) {
  const starts = [-Infinity];
  const offsets = [offsetOf(clock, lo)];
  let a = lo;
  let before = offsets[0];
  for (let t = lo + DAY_MS; a < hi; t += DAY_MS) {
    const b = Math.min(t, hi);
    const after = offsetOf(clock, b);
    if (after !== before) {
      // The first second at which the offset is the new one.
      let x = a;
      let y = b;
      while (y - x > 1000) {
        const mid = Math.floor((x + y) / 2000) * 1000;
        if (offsetOf(clock, mid) === before) x = mid;
        else y = mid;
      }
      starts.push(y);
      offsets.push(after);
      before = after;
    }
    a = b;
  }
  let at = 0;
  const find = (ms) => {
    if (ms >= starts[at] && (at + 1 === starts.length || ms < starts[at + 1])) return at;
    let l = 0;
    let h = starts.length - 1;
    while (l < h) {
      const mid = (l + h + 1) >> 1;
      if (starts[mid] <= ms) l = mid;
      else h = mid - 1;
    }
    return (at = l);
  };
  return (ms) => Math.floor((ms + offsets[find(ms)]) / DAY_MS);
}

/** The row of a day in the grid: the place of its weekday after the weekday that starts the week (0 to 6). */
export const rowOf = (key, weekStart) => (weekday(key) - START[weekStart] + 7) % 7;

/**
 * The days and their values (9.19n, sections 1, 2 and 7). `fields` and `names` are the fields after the transforms, `o` is the options object,
 * `range` is `{ from, to }` in milliseconds and `clock` is the zone clock. Gives `{ error }`, `{ limit }`, `{ empty: true }` (no kept row) or the model:
 * `first`, `last` (day keys), `days`, `value` (a Float64Array: NaN for a day with no value), `kept` (the rows read), `valueIndex` and `timeIndex`.
 */
export function buildDays({ fields, options: o, range, clock }) {
  const picked = pickFields(fields);
  if (picked.error) return { error: picked.error };
  const tf = fields[picked.time];
  const vf = fields[picked.value];
  const rows = tf.values.length;
  if (rows > MAX_CALENDAR_ROWS) return { limit: tooManyRows(rows) };
  // The first pass: the span of the rows that have a time and a value (needed for `range` = `data`, and for the window of the other range).
  const times = new Float64Array(rows);
  const vals = new Float64Array(rows);
  let kept = 0;
  let lo = Infinity;
  let hi = -Infinity;
  for (let i = 0; i < rows; i++) {
    const t = timeAt(tf, i);
    const v = valueAt(vf, i);
    times[i] = t;
    vals[i] = v;
    if (!finite(t) || !finite(v)) continue;
    kept++;
    if (t < lo) lo = t;
    if (t > hi) hi = t;
  }
  if (!kept) return { empty: true };
  const fromPanel = o.range === "panel" && finite(range.from) && finite(range.to) && range.to >= range.from;
  // The first and the last day: the day of one time each, with one call of the clock.
  const ordinalAt = (ms) => Math.floor((ms + offsetOf(clock, ms)) / DAY_MS);
  const n0 = ordinalAt(fromPanel ? range.from : lo);
  const nLast = ordinalAt(fromPanel ? range.to : hi);
  const days = nLast - n0 + 1;
  if (days > MAX_CALENDAR_DAYS) return { limit: tooManyDays(days) };
  if (days < 1) return { empty: true };
  const keyOfOrdinal = (n) => {
    const d = new Date(n * DAY_MS);
    return keyOf(d.getUTCFullYear(), d.getUTCMonth() + 1, d.getUTCDate());
  };
  const first = keyOfOrdinal(n0);
  const last = keyOfOrdinal(nLast);
  // The second pass: one linear pass. The window leaves out the rows that no day of the grid can hold, before any call of the clock.
  const wLow = (n0 - 2) * DAY_MS;
  const wHigh = (n0 + days + 2) * DAY_MS;
  const dayOf = offsetTable(clock, wLow, wHigh);
  const sum = new Float64Array(days);
  const count = new Uint32Array(days);
  const min = new Float64Array(days).fill(Infinity);
  const max = new Float64Array(days).fill(-Infinity);
  const firstT = new Float64Array(days).fill(Infinity);
  const lastT = new Float64Array(days).fill(-Infinity);
  const firstV = new Float64Array(days);
  const lastV = new Float64Array(days);
  for (let i = 0; i < rows; i++) {
    const t = times[i];
    const v = vals[i];
    if (!finite(t) || !finite(v) || t < wLow || t >= wHigh) continue;
    const d = dayOf(t) - n0;
    if (d < 0 || d >= days) continue;
    sum[d] += v;
    count[d]++;
    if (v < min[d]) min[d] = v;
    if (v > max[d]) max[d] = v;
    if (t < firstT[d]) {
      firstT[d] = t;
      firstV[d] = v;
    }
    if (t > lastT[d]) {
      lastT[d] = t;
      lastV[d] = v;
    }
  }
  const value = new Float64Array(days).fill(NaN);
  const adds = o.calc === "total" || o.calc === "mean";
  for (let d = 0; d < days; d++) {
    if (!count[d]) continue;
    // A sum that passes the largest number is no value: the page gives an error and never an empty day (9.19n, section 1, rule 7).
    if (adds && sum[d] - sum[d] !== 0) return { error: SUM_ERROR };
    value[d] =
      o.calc === "total" ? sum[d] : o.calc === "count" ? count[d] : o.calc === "mean" ? sum[d] / count[d] : o.calc === "min" ? min[d] : o.calc === "max" ? max[d] : o.calc === "first_not_null" ? firstV[d] : lastV[d];
  }
  // A row of the frame outside the grid leaves a grid with no value day. It is not the state `empty` (9.19n, section 2, rule 4).
  return { first, last, days, value, kept, timeIndex: picked.time, valueIndex: picked.value };
}

/** The key of the day `i` of the grid (a day index from 0). */
export const keyAtDay = (m, i) => addDays(m.first, i);

/** True when a day is a value day: it has a value above `hide_le` (9.19n, section 2, rule 7). */
export const isValueDay = (v, hideLe) => v - v === 0 && (hideLe === null || v > hideLe);

/**
 * The colour range and the level of each day (9.19n, section 4). `o` has `hide_le` and `color`. Gives `min`, `max` (the colour range) and
 * `level` (an Int16Array: -1 for an empty day, else the index in the palette), and `count` (the value days) and `top` (the day of the highest value, or -1).
 */
export function colourDays(m, o) {
  let lo = Infinity;
  let hi = -Infinity;
  let count = 0;
  let top = -1;
  for (let d = 0; d < m.days; d++) {
    const v = m.value[d];
    if (!isValueDay(v, o.hide_le)) continue;
    count++;
    if (v < lo) lo = v;
    if (v > hi) {
      hi = v;
      top = d;
    }
  }
  const min = o.color.min === null ? (count ? lo : 0) : o.color.min;
  const max = o.color.max === null ? (count ? hi : 0) : o.color.max;
  const level = new Int16Array(m.days).fill(-1);
  for (let d = 0; d < m.days; d++) if (isValueDay(m.value[d], o.hide_le)) level[d] = levelOf(m.value[d], min, max, o.color.steps);
  return { min, max, level, count, top };
}

/**
 * The grid (9.19n, section 2, rule 6): the row of the first day and the number of weeks. Day `i` is in the column
 * `floor((row0 + i) / 7)` and the row `(row0 + i) % 7`.
 */
export function gridOf(m, weekStart) {
  const row0 = rowOf(m.first, weekStart);
  return { row0, nw: Math.floor((row0 + m.days - 1) / 7) + 1 };
}

/**
 * The month labels (9.19n, section 3, rule 9): `[column, name]`. A label shows at the column `c` when the first day of `c` is in another month than the
 * first day of `c - 1`. For the column 0 the first day is the first day of the range, and its label is left out when the column 1 has one.
 */
export function monthLabels(m, grid) {
  const monthOf = (day) => Math.floor(addDays(m.first, day) / 100) % 100;
  const firstDay = (c) => (c === 0 ? 0 : c * 7 - grid.row0);
  const out = [];
  let previous = monthOf(0);
  out.push([0, MONTHS[previous - 1]]);
  for (let c = 1; c < grid.nw; c++) {
    const month = monthOf(firstDay(c));
    if (month !== previous) out.push([c, MONTHS[month - 1]]);
    previous = month;
  }
  if (out.length > 1 && out[1][0] === 1) out.shift();
  return out;
}

/** The names of the weekdays in the order of the rows (9.19n, section 3, rule 8). */
export const weekdayNames = (weekStart) => Array.from({ length: 7 }, (_, r) => WEEKDAYS[(START[weekStart] + r) % 7]);

/** The rows that have a weekday label: all of them, or the rows 1, 3 and 5 when the pitch `s + g` is below 13 px (9.19n, section 3, rule 8). */
export const labelRows = (size, gap) => (size + gap < 13 ? [1, 3, 5] : [0, 1, 2, 3, 4, 5, 6]);

/**
 * The sizes (9.19n, section 3). `box` is `{ w, h }` (the content box of the body), `o` has `cell_gap`, `show_month_labels`, `show_weekday_labels` and `show_legend`,
 * `nw` is the number of weeks. Gives `left` (L), `top` (T), `legend` (B), `size` (the cell), `gap`, `plotW`, `plotH` and `scrolls` (the plot is wider than the box).
 */
export function layoutOf(box, o, nw) {
  const left = o.show_weekday_labels ? 28 : 5;
  const top = o.show_month_labels ? 20 : 5;
  const legend = o.show_legend ? 29 : 0;
  const gap = o.cell_gap;
  const wide = Math.floor((box.w - left - (nw - 1) * gap) / nw);
  const high = Math.floor((box.h - top - legend - 6 * gap) / 7);
  let size = Math.min(wide, high, CALENDAR_MAX_CELL);
  if (!(size >= CALENDAR_MIN_CELL)) size = CALENDAR_MIN_CELL;
  const plotW = left + nw * size + (nw - 1) * gap;
  const plotH = top + 7 * size + 6 * gap;
  return { left, top, legend, size, gap, plotW, plotH, scrolls: plotW > box.w };
}

/** The first and the last column that meet the visible part of the plot (9.19n, section 3, rule 5). `scroll` is the scroll offset. */
export function visibleColumns(lay, boxW, scroll, nw) {
  const pitch = lay.size + lay.gap;
  const c0 = Math.max(0, Math.floor(scroll / pitch));
  const c1 = Math.min(nw - 1, Math.floor((scroll + boxW - lay.left) / pitch));
  return [c0, c1];
}

/**
 * The day under a point of the canvas, as a day index, or -1 (9.19n, section 5, rule 1). `x` and `y` are in the canvas, `scroll` is the scroll offset.
 * A gap, the gutter, the band of the labels and a cell that is not drawn give -1.
 */
export function dayAt(m, grid, lay, x, y, scroll) {
  if (x < lay.left || y < lay.top) return -1;
  const pitch = lay.size + lay.gap;
  const px = x - lay.left + scroll;
  const py = y - lay.top;
  const c = Math.floor(px / pitch);
  const r = Math.floor(py / pitch);
  if (c < 0 || c >= grid.nw || r < 0 || r > 6) return -1;
  if (px - c * pitch >= lay.size || py - r * pitch >= lay.size) return -1;
  const d = c * 7 + r - grid.row0;
  return d >= 0 && d < m.days ? d : -1;
}

/** The left edge of a column on the canvas (9.19n, section 3, rule 7). */
export const columnX = (lay, c, scroll) => lay.left + c * (lay.size + lay.gap) - scroll;
/** The top edge of a row on the canvas. */
export const rowY = (lay, r) => lay.top + r * (lay.size + lay.gap);

/** The day that a key moves the active day to, as a day index, or the same index (9.19n, section 6, rule 2). A move never leaves the grid. */
export function moveDay(m, d, key) {
  const clampTo = (v) => Math.max(0, Math.min(m.days - 1, v));
  switch (key) {
    case "ArrowDown":
      return clampTo(d + 1);
    case "ArrowUp":
      return clampTo(d - 1);
    case "ArrowRight":
      return clampTo(d + 7);
    case "ArrowLeft":
      return clampTo(d - 7);
    case "Home":
      return 0;
    case "End":
      return m.days - 1;
    case "PageDown":
    case "PageUp": {
      const k = addDays(m.first, d);
      const total = Math.floor(k / 10000) * 12 + (Math.floor(k / 100) % 100) - 1 + (key === "PageDown" ? 1 : -1);
      const y = Math.floor(total / 12);
      const mo = total - y * 12 + 1;
      const last = new Date(Date.UTC(y, mo, 0)).getUTCDate();
      return clampTo(dayNumber(keyOf(y, mo, Math.min(k % 100, last))) - dayNumber(m.first));
    }
    default:
      return d;
  }
}

/** The index of the swatch `i` of `n` in the palette of `steps` colours (9.19n, section 4, rule 4). */
export const swatchIndex = (i, n, steps) => (n > 1 ? Math.round((i * (steps - 1)) / (n - 1)) : 0);
/** The number of the swatches of the legend: `min(steps, 4)`. */
export const swatchCount = (steps) => Math.min(steps, 4);

/**
 * The text of the hidden description (9.19n, section 6, rule 1). `c` is the result of `colourDays` and `fmt` writes a value with its unit.
 */
export function describe(m, c, fmt) {
  const head = `${plain(m.days)} ${m.days === 1 ? "day" : "days"} from ${dayText(m.first)} to ${dayText(m.last)}. ${plain(c.count)} ${c.count === 1 ? "day has" : "days have"} a value.`;
  return c.top < 0 ? head : `${head} The highest value is ${fmt(m.value[c.top])} on ${dayText(keyAtDay(m, c.top))}.`;
}
