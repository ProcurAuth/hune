// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases B490 to B499 (4.33l, 9.19n, 10.3h, 15.6): the calendar heatmap.
// B490: the default calendar. B491: the seven calculations. B492: the week start and the month labels. B493: the zone of the dashboard.
// B494: the size, the scroll and no cut. B495: the caps. B496: the card and the links. B497: the keyboard and the text alternative.
// B498: the colour scale. B499: the time budget and the leak after a change of the dashboard.
// All the data is synthetic (SELECT with literals or `numbers(...)`).
import { doc, panel, section } from "../lib/docs.mjs";
import { enterEdit, openPanelEditor } from "../lib/ed.mjs";
import { sleep } from "../lib/h.mjs";
import { formatTable, measureDashboard } from "../lib/preview_measure.mjs";
import { heatPalette } from "../../../web/js/heat_model.js";
import { layoutOf } from "../../../web/js/calendar_model.js";

const DAY = 86400000;
const OPTS = {
  calc: "total", range: "panel", week_start: "sunday",
  color: { mode: "scheme", scheme: "greens", fill: "dark-green", scale: "exponential", exponent: 0.5, steps: 4, reverse: false, min: 0, max: null },
  hide_le: 0, cell_gap: 3, show_month_labels: true, show_weekday_labels: true, show_legend: true, tooltip: { mode: "single" },
};
const utc = (y, m, d, h = 0, mi = 0) => Date.UTC(y, m - 1, d, h, mi);
const iso = (ms) => new Date(ms).toISOString().slice(0, 10);
const START = (y, m, d) => `toDateTime('${y}-${String(m).padStart(2, "0")}-${String(d).padStart(2, "0")} 00:00:00','UTC')`;
/** One row for each day from the given day: the value is `expr` of `number`. */
const days = (n, expr = "number % 21", from = [2026, 1, 1]) => `SELECT ${START(...from)} + number * 86400 AS time, ${expr} AS value FROM numbers(${n})`;
// The rows come in the order of the list: the column `n` keeps it, because a UNION ALL has no order of its own.
const sqlOfRows = (rows) => `SELECT time, value FROM (${rows.map(([t, v], i) => `SELECT ${i} AS n, toDateTime('${t}','UTC') AS time, ${v === null ? "CAST(NULL AS Nullable(Float64))" : `toFloat64(${v})`} AS value`).join(" UNION ALL ")}) ORDER BY n`;
const cal = (id, title, sql, options = {}, o = {}) => ({
  ...panel(id, "table", title, sql, { grid: o.grid || { x: 0, y: 0, w: 24, h: 10 }, fields: o.fields, links: o.links, format: "table" }),
  type: "calendar_heatmap",
  options: { ...OPTS, ...options },
});
const dashboard = (uid, panels, range, zone = "utc") =>
  doc(uid, `Calendar ${uid}`, [section(null, Array.isArray(panels) ? panels : [panels])], { time: { from: String(range[0]), to: String(range[1]), timezone: zone, refresh: null } });
const ensure = async (t, d) => {
  if ((await t.api.dashboard(d.uid)).status === 200) return;
  const r = await t.api.create("transit", d);
  t.assert(r.status === 201, `create ${d.uid}: ${r.status} ${r.text.slice(0, 400)}`);
};
const open = async (t, uid, range, { scheme = "dark", width = 1280, height = 900, zone = "utc", text = false, browserZone = null } = {}) => {
  const p = await t.page({ width, height });
  await p.emulateColorScheme(scheme);
  if (text) await p.recordCanvasText();
  if (browserZone) await p.emulateTimezone(browserZone);
  await p.goto(t.url(`d/${uid}?from=${range[0]}&to=${range[1]}&timezone=${encodeURIComponent(zone)}`));
  await p.idle();
  return p;
};
const plot = (id) => `document.querySelector('[data-testid="panel-${id}"] .panel__plot')`;
const state = (p, id) => p.eval(`document.querySelector('[data-testid="panel-${id}"]').dataset.state`);
/** Wait until each panel has drawn (the hook `data-calendar`) or shows a state of its own. */
const drawn = async (p, ids) => {
  await p.waitFor(`${JSON.stringify(ids)}.every((id) => { const e = document.querySelector('[data-testid="panel-' + id + '"]'); const x = e && e.querySelector('.panel__plot'); return e && (["error", "data-limit", "empty"].includes(e.dataset.state) || (x && x.dataset.calendar)); })`, { what: `panels ${ids} drawn` });
  await p.idle();
  await sleep(150);
};
const hook = (p, id) => p.eval(`JSON.parse(${plot(id)}.dataset.calendar)`);
const body = (p, id) => p.eval(`(() => { const r = document.querySelector('[data-testid="calendar-${id}"]'); return { w: r.clientWidth, h: r.clientHeight }; })()`);
const rgb = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
/** The pixel of the canvas at a CSS position, as [r, g, b, a]. */
const pixel = (p, id, x, y) => p.eval(`(() => { const c = document.querySelector('[data-testid="calendar-${id}"] canvas'); const k = c.width / c.clientWidth; return [...c.getContext("2d").getImageData(Math.round(${x} * k), Math.round(${y} * k), 1, 1).data]; })()`);
/** The place of a day index in the grid, and its centre on the canvas (scroll 0). */
const centre = (lay, row0, d) => {
  const col = Math.floor((d + row0) / 7);
  const row = (d + row0) % 7;
  const pitch = lay.size + lay.gap;
  return { x: lay.left + col * pitch + lay.size / 2, y: lay.top + row * pitch + lay.size / 2, col, row };
};
const canvasBox = (p, id) => p.eval(`(() => { const r = document.querySelector('[data-testid="calendar-${id}"] canvas').getBoundingClientRect(); return { x: r.left, y: r.top }; })()`);
const moveTo = async (p, id, x, y) => {
  const b = await canvasBox(p, id);
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: b.x + x, y: b.y + y });
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: b.x + x + 0.5, y: b.y + y });
};
const card = (p, id) => p.eval(`(() => { const c = document.querySelector('[data-testid="calendar-${id}-tip"]'); return c.hidden ? null : { head: c.querySelector(".cal__head").textContent, row: [...c.querySelectorAll(".cal__row > span")].map((s) => s.textContent), dot: !!c.querySelector(".cal__dot") }; })()`);
const texts = (p, id) => p.eval(`window.__canvasTexts(document.querySelector('[data-testid="calendar-${id}"] canvas')).map((t) => t.text)`);
const rowOf0 = (firstMs, ws) => ({ sunday: 0, monday: 1, saturday: 6 }[ws] !== undefined ? (new Date(firstMs).getUTCDay() - { sunday: 0, monday: 1, saturday: 6 }[ws] + 7) % 7 : 0);
const Y2026 = [utc(2026, 1, 1), utc(2026, 12, 31, 23, 59)];

export const cases = [
  {
    id: "B490",
    name: "the default calendar in both themes: the grid of the year, the size of the cells, the four steps of greens, the empty days, the labels and the legend",
    async run(t) {
      await ensure(t, dashboard("cal490", cal(1, "Year", days(365)), Y2026));
      for (const scheme of ["dark", "light"]) {
        const p = await open(t, "cal490", Y2026, { scheme, text: true });
        await drawn(p, [1]);
        t.eq(await state(p, 1), "ready", `${scheme}: the state`);
        const h = await hook(p, 1);
        // 2026-01-01 is a Thursday: with the week start Sunday the first row is 4, and the 365 days need 53 weeks.
        t.eq([h.first, h.last, h.days, h.weeks, h.calc, h.steps], ["2026-01-01", "2026-12-31", 365, 53, "total", 4], `${scheme}: the hook`);
        const box = await body(p, 1);
        const lay = layoutOf(box, OPTS, 53);
        t.eq([h.size, h.gap, h.scroll], [lay.size, 3, lay.scrolls], `${scheme}: the size follows the rule of 9.19n, section 3`);
        t.assert(h.size >= 8 && h.size <= 64, `${scheme}: the size ${h.size}`);
        const dims = await p.eval(`(() => { const c = document.querySelector('[data-testid="calendar-1"] canvas'); return [c.clientWidth, c.clientHeight]; })()`);
        t.eq(dims, [box.w, lay.plotH], `${scheme}: the canvas has the size of the body`);
        // The colour of a day: the day 5 (value 5) is in the first step of the scale, the day 20 (value 20) in the last. The day 0 is an empty day (value 0).
        const palette = heatPalette(OPTS.color, scheme === "dark");
        const empty = await p.eval(`getComputedStyle(document.querySelector('[data-testid="calendar-1"]')).getPropertyValue("--surface-page").trim()`);
        const emptyRgb = await p.eval(`(() => { const e = document.createElement("i"); e.style.color = ${JSON.stringify(empty)}; document.body.append(e); const c = getComputedStyle(e).color; e.remove(); return c.match(/\\d+/g).slice(0, 3).map(Number); })()`);
        const at = (d) => centre(lay, 4, d);
        for (const [d, want] of [[0, emptyRgb], [4, rgb(palette[0])], [11, rgb(palette[2])], [20, rgb(palette[3])]]) {
          const q = at(d);
          const px = await pixel(p, 1, q.x, q.y);
          t.eq(px.slice(0, 3), want, `${scheme}: the pixel of day ${d}`);
        }
        // The labels: the 12 months, the 7 weekdays; the legend text, four swatches of the palette.
        const names = await texts(p, 1);
        for (const n of ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec", "Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]) t.assert(names.includes(n), `${scheme}: the label ${n} in ${names}`);
        const leg = await p.eval(`(() => { const l = document.querySelector('[data-testid="calendar-1-legend"]'); return { text: [...l.querySelectorAll("span")].map((s) => s.textContent), swatches: [...l.querySelectorAll("i")].map((i) => getComputedStyle(i).backgroundColor.match(/\\d+/g).slice(0, 3).map(Number)), h: l.getBoundingClientRect().height }; })()`);
        t.eq(leg.text, ["Less", "More", "Max: 20"], `${scheme}: the legend text`);
        t.eq(leg.swatches, [0, 1, 2, 3].map((i) => rgb(palette[i])), `${scheme}: the swatches`);
        t.eq(leg.h, 17, `${scheme}: the legend line is 17 px high`);
        const px = await p.eval(`(() => { const e = ${plot(1)}.querySelector(".cal__swatch"); const r = e.getBoundingClientRect(); return [r.width, r.height]; })()`);
        t.eq(px, [12, 12], `${scheme}: a swatch is 12 px`);
      }
      // The preview of the first load (9.11, 9.19n, section 9) and the loaded panel: the harness measures the plot, the cells of the visible weeks, the labels and
      // the legend line. The range is relative, so the grid has the 200 days of the range: 29 weeks.
      await ensure(t, dashboard("cal490p", cal(1, "Preview", "SELECT now() - number * 86400 AS time, number % 9 + 1 AS value FROM numbers(150)"), ["now-200d", "now"]));
      const q = await t.page({ width: 1440, height: 900 });
      const result = await measureDashboard(q, t.url("d/cal490p?from=now-200d&to=now&timezone=utc"), { width: 1440, height: 900 });
      const rows = result.rows.filter((r) => String(r.id) === "1");
      const parts = (name) => rows.filter((r) => r.part === name);
      t.assert(parts("cell").length > 150, `the preview draws the cells of the grid: ${parts("cell").length}`);
      t.assert(parts("label").length >= 8 && parts("plot").length === 1 && parts("legend").length === 1, "the labels, the plot and the legend");
      t.eq(rows.filter((r) => ["fail"].includes(r.verdict)).map((r) => `${r.part}#${r.index}`), [], `no part of the preview differs from the loaded panel:\n${formatTable(rows)}`);
      t.eq(rows.filter((r) => r.part !== "box" && r.verdict !== "ok").length, 0, "each claimed part agrees");
      // The editor of the calendar shows the groups of 10.3h and not the groups Thresholds and Colour of the fields (4.33l, rule 6).
      const e = await open(t, "cal490", Y2026, { width: 1500, height: 1100 });
      await drawn(e, [1]);
      await enterEdit(e);
      await openPanelEditor(e, 1);
      await e.waitSel(".peditor__obody .ogroup__title", { timeout: 30000 });
      const titles = await e.eval(`[...document.querySelectorAll('.peditor__obody .ogroup__title')].map((x) => x.textContent)`);
      t.eq(titles.filter((x) => x === "Thresholds" || x === "Colour"), [], `no group Thresholds or Colour: ${titles}`);
      t.assert(titles.includes("Standard options") && titles.includes("Calendar") && titles.includes("Colors"), `the groups of the type show: ${titles}`);
    },
  },
  {
    id: "B491",
    name: "the seven calculations on 13 days: the rows in order and out of order, 0, negative values, null rows, decimals, 1e9 and two rows with one time",
    async run(t) {
      const rows = [
        ["2026-03-02 01:00:00", 1], ["2026-03-02 05:00:00", 2], ["2026-03-02 09:00:00", 3], ["2026-03-02 20:00:00", 10],
        ["2026-03-03 20:00:00", 7], ["2026-03-03 02:00:00", 4], ["2026-03-03 11:00:00", 9],
        ["2026-03-04 01:00:00", 1], ["2026-03-04 02:00:00", 0], ["2026-03-04 03:00:00", 0],
        ["2026-03-05 01:00:00", 0], ["2026-03-06 01:00:00", -5], ["2026-03-07 01:00:00", -5], ["2026-03-07 02:00:00", 10],
        ["2026-03-08 01:00:00", null], ["2026-03-08 02:00:00", null], ["2026-03-09 01:00:00", null], ["2026-03-09 02:00:00", 6],
        ["2026-03-10 01:00:00", 1.234], ["2026-03-10 02:00:00", 1.234], ["2026-03-11 01:00:00", 0.4], ["2026-03-12 01:00:00", 1e9],
        ["2026-03-13 10:00:00", 5], ["2026-03-13 10:00:00", 9],
      ];
      const calcs = ["total", "count", "mean", "max", "min", "last_not_null", "first_not_null"];
      const range = [utc(2026, 3, 1), utc(2026, 3, 31, 23, 59)];
      await ensure(t, dashboard("cal491", calcs.map((c, i) => cal(i + 1, c, sqlOfRows(rows), { calc: c, hide_le: null }, { grid: { x: (i % 2) * 12, y: Math.floor(i / 2) * 8, w: 12, h: 8 } })), range));
      // The expected values come from a plain loop over the rows. A null row and a row with no value are skipped. The first and the last row of a day
      // are the rows with the lowest and the highest time, and two rows with one time keep the earlier row.
      const byDay = new Map();
      rows.forEach(([ts, v], i) => {
        if (v === null) return;
        const day = ts.slice(0, 10);
        const list = byDay.get(day) || [];
        list.push({ t: Date.parse(`${ts.replace(" ", "T")}Z`), v, i });
        byDay.set(day, list);
      });
      const reduce = (c, list) => {
        const vs = list.map((x) => x.v);
        if (c === "total") return vs.reduce((a, b) => a + b, 0);
        if (c === "count") return vs.length;
        if (c === "mean") return vs.reduce((a, b) => a + b, 0) / vs.length;
        if (c === "max") return Math.max(...vs);
        if (c === "min") return Math.min(...vs);
        const sorted = [...list].sort((a, b) => a.t - b.t || a.i - b.i);
        return c === "first_not_null" ? sorted[0].v : sorted.filter((x) => x.t === sorted.at(-1).t)[0].v;
      };
      const p = await open(t, "cal491", range);
      await drawn(p, calcs.map((_, i) => i + 1));
      for (const [i, c] of calcs.entries()) {
        const h = await hook(p, i + 1);
        const got = new Map(h.cells.map(([d, v]) => [d, v]));
        t.eq(got.size, byDay.size, `${c}: the days with a value`);
        for (const [day, list] of byDay) {
          const want = reduce(c, list);
          const v = got.get(day);
          t.assert(typeof v === "number" && Math.abs(v - want) <= 1e-9 * Math.max(1, Math.abs(want)), `${c} ${day}: ${v} against ${want}`);
        }
        t.assert(!got.has("2026-03-08"), `${c}: a day with null rows only has no value`);
      }
    },
  },
  {
    id: "B492",
    name: "the week start and the month labels: the weekday of each row, the card of seven days, the label of the first column, and the label that the next column hides",
    async run(t) {
      const rows = [["2026-03-09 12:00:00", 1], ["2026-03-10 12:00:00", 4], ["2026-03-14 12:00:00", 2], ["2026-03-15 12:00:00", 3]];
      const range = [utc(2026, 2, 22), utc(2026, 4, 12, 23, 59)];
      const sys = ["sunday", "monday", "saturday"];
      await ensure(t, dashboard("cal492", sys.map((w, i) => cal(i + 1, w, sqlOfRows(rows), { week_start: w, hide_le: null }, { grid: { x: 0, y: i * 9, w: 24, h: 9 } })), range));
      const p = await open(t, "cal492", range, { text: true, height: 1300 });
      await drawn(p, [1, 2, 3]);
      const first = { sunday: ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"], monday: ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"], saturday: ["Sat", "Sun", "Mon", "Tue", "Wed", "Thu", "Fri"] };
      for (const [i, w] of sys.entries()) {
        const id = i + 1;
        const h = await hook(p, id);
        const box = await body(p, id);
        const nw = h.weeks;
        const lay = layoutOf(box, { ...OPTS, week_start: w }, nw);
        const row0 = rowOf0(range[0], w);
        // The labels of the rows are the names in the order of the week start.
        const names = await texts(p, id);
        t.eq(names.filter((n) => first.sunday.includes(n)), first[w], `${w}: the weekday labels`);
        // The days of the marks are in the rows of their weekday.
        for (const [day, value] of [["2026-03-09", 1], ["2026-03-10", 4], ["2026-03-14", 2], ["2026-03-15", 3]]) {
          const d = Math.round((Date.parse(`${day}T00:00:00Z`) - range[0]) / DAY);
          const q = centre(lay, row0, d);
          t.eq(q.row, (new Date(`${day}T00:00:00Z`).getUTCDay() - { sunday: 0, monday: 1, saturday: 6 }[w] + 7) % 7, `${w} ${day}: the row`);
          await moveTo(p, id, q.x, q.y);
          await sleep(60);
          const c = await card(p, id);
          t.eq([c && c.head, c && c.row[1]], [day, String(value)], `${w} ${day}: the card`);
        }
        await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 2, y: 2 });
        // The range starts on a Sunday 22 February: with `sunday` the column 1 starts in March, so the column 0 has no label.
        const months = names.filter((n) => ["Feb", "Mar", "Apr"].includes(n));
        if (w === "sunday") t.eq(months, ["Mar", "Apr"], "sunday: the label of the column 0 is left out");
        else t.assert(months.includes("Mar") && months.includes("Apr"), `${w}: the month labels ${months}`);
      }
      // A range of one month that starts on a Sunday has the label of its month (the first column).
      const month = [utc(2026, 3, 1), utc(2026, 3, 31, 23, 59)];
      await ensure(t, dashboard("cal492m", cal(1, "March", sqlOfRows(rows), {}), month));
      const q = await open(t, "cal492m", month, { text: true });
      await drawn(q, [1]);
      t.eq((await texts(q, 1)).filter((n) => /^[A-Z][a-z]{2}$/.test(n) && !first.sunday.includes(n)), ["Mar"], "one month: its label shows");
    },
  },
  {
    id: "B493",
    name: "the zone of the dashboard decides the day, the first and the last cell: utc, Europe/Paris, America/Los_Angeles and a browser in another zone, the DST end and a Date column",
    async run(t) {
      const pts = [[utc(2026, 3, 10, 23, 30), 1], [utc(2026, 3, 11, 0, 30), 2], [utc(2026, 3, 11, 8), 4], [utc(2026, 3, 11, 22, 30), 8], [utc(2026, 3, 12, 5), 16]];
      const sql = pts.map(([ms, v]) => `SELECT toDateTime(${ms / 1000},'UTC') AS time, toFloat64(${v}) AS value`).join(" UNION ALL ");
      const range = [utc(2026, 3, 1), utc(2026, 3, 31, 23, 30)];
      await ensure(t, dashboard("cal493", cal(1, "Zone", sql, { hide_le: null }), range));
      const dayIn = (ms, zone) => new Intl.DateTimeFormat("en-CA", { timeZone: zone, year: "numeric", month: "2-digit", day: "2-digit" }).format(ms);
      for (const [zone, browserZone, shown] of [["utc", "UTC", "UTC"], ["Europe/Paris", "UTC", "Europe/Paris"], ["America/Los_Angeles", "UTC", "America/Los_Angeles"], ["browser", "Asia/Tokyo", "Asia/Tokyo"], ["utc", "Asia/Tokyo", "UTC"]]) {
        const p = await open(t, "cal493", range, { zone, browserZone });
        await drawn(p, [1]);
        const h = await hook(p, 1);
        const want = new Map();
        for (const [ms, v] of pts) want.set(dayIn(ms, shown), (want.get(dayIn(ms, shown)) || 0) + v);
        t.eq(Object.fromEntries(h.cells.map(([d, v]) => [d, v])), Object.fromEntries(want), `${zone} in ${browserZone}: the value of each day`);
        t.eq([h.first, h.last], [dayIn(range[0], shown), dayIn(range[1], shown)], `${zone} in ${browserZone}: the first and the last day`);
      }
      // The end of the daylight saving time of 25 October 2026 in Europe/Paris: 17 different days, one cell for each.
      const dst = [utc(2026, 10, 17, 22), utc(2026, 11, 3, 22, 59)];
      await ensure(t, dashboard("cal493d", cal(1, "DST", days(40, "1", [2026, 10, 10]).replace("86400 AS time", "86400 + 43200 AS time"), { hide_le: null }), dst, "Europe/Paris"));
      const p = await open(t, "cal493d", dst, { zone: "Europe/Paris", browserZone: "Europe/Paris" });
      await drawn(p, [1]);
      const h = await hook(p, 1);
      const list = h.cells.map(([d]) => d);
      t.eq([h.days, h.first, h.last, new Set(list).size, list.length], [17, "2026-10-18", "2026-11-03", 17, 17], "the DST end: 17 different days");
      // A Date column is the time 00:00:00 UTC of its day: in America/Los_Angeles that is the day before (9.19n, section 1, rule 6).
      await ensure(t, dashboard("cal493e", cal(1, "Date", "SELECT toDate('2026-03-10') AS time, toFloat64(5) AS value", { hide_le: null }), range, "America/Los_Angeles"));
      const q = await open(t, "cal493e", range, { zone: "America/Los_Angeles" });
      await drawn(q, [1]);
      t.eq((await hook(q, 1)).cells.map(([d]) => d), ["2026-03-09"], "a Date column in a zone behind UTC");
    },
  },
  {
    id: "B494",
    name: "the size and the scroll: ranges of 1 day, 1 month, 1 year, 2.5 years and 10 years, no cut, the key End, and the range of the data",
    timeout: 240000,
    async run(t) {
      const ranges = {
        day: [utc(2026, 3, 10), utc(2026, 3, 10, 23, 59)],
        month: [utc(2026, 3, 1), utc(2026, 3, 31, 23, 59)],
        year: Y2026,
        y25: [utc(2024, 7, 1), utc(2026, 12, 31, 23, 59)],
        y10: [utc(2017, 1, 1), utc(2026, 12, 31, 23, 59)],
      };
      await ensure(t, dashboard("cal494", [cal(1, "Wide", days(3653, "number % 9 + 1", [2017, 1, 1]), { hide_le: null })], ranges.y10));
      for (const [name, range] of Object.entries(ranges)) {
        const p = await open(t, "cal494", range, { width: 1280, height: 700 });
        await drawn(p, [1]);
        const h = await hook(p, 1);
        const box = await body(p, 1);
        const days = Math.round((utc(...[new Date(range[1]).getUTCFullYear(), new Date(range[1]).getUTCMonth() + 1, new Date(range[1]).getUTCDate()]) - utc(...[new Date(range[0]).getUTCFullYear(), new Date(range[0]).getUTCMonth() + 1, new Date(range[0]).getUTCDate()])) / DAY) + 1;
        t.eq(h.days, days, `${name}: no day is cut`);
        const lay = layoutOf(box, OPTS, h.weeks);
        t.eq([h.size, h.scroll], [lay.size, lay.scrolls], `${name}: the size and the scroll follow 9.19n, section 3`);
        t.assert(h.size >= 8 && h.size <= 64, `${name}: the size ${h.size}`);
        const dims = await p.eval(`(() => { const s = document.querySelector('[data-testid="calendar-1"] .cal__scroll'); const c = s.querySelector("canvas"); return { scrollW: s.scrollWidth, clientW: s.clientWidth, canvasW: c.clientWidth }; })()`);
        t.eq(dims.canvasW, box.w, `${name}: the canvas keeps the size of the body`);
        t.eq(dims.scrollW, Math.max(lay.plotW, dims.clientW), `${name}: the scroll width is the width of the plot`);
        if (name === "y10") {
          t.eq([h.scroll, h.size], [true, 8], "ten years scroll to the side at the least size");
          await p.focus('[data-testid="calendar-1"] .cal__scroll');
          await p.press("End");
          await sleep(200);
          const end = await p.eval(`(() => { const s = document.querySelector('[data-testid="calendar-1"] .cal__scroll'); return { left: s.scrollLeft, max: s.scrollWidth - s.clientWidth, head: document.querySelector('[data-testid="calendar-1-tip"] .cal__head')?.textContent }; })()`);
          t.assert(Math.abs(end.left - end.max) <= 2, `the key End scrolls to the last week: ${JSON.stringify(end)}`);
          t.eq(end.head, "2026-12-31", "the card of the last day");
        }
      }
      // A time override of the panel (`time_from`) gives the range of the grid: the last 30 days up to today, whatever the range of the dashboard.
      const override = cal(1, "Last 30 days", `SELECT now() - number * 86400 AS time, toFloat64(1) AS value FROM numbers(40)`, { hide_le: null });
      override.data.query.time_from = "now-30d";
      // `time_from` does nothing when both ends of the dashboard range are absolute times (9.8b), so this dashboard has a relative range.
      await ensure(t, dashboard("cal494o", [override], ["now-90d", "now"]));
      const o = await t.page({ width: 1280, height: 900 });
      await o.goto(t.url("d/cal494o?from=now-90d&to=now&timezone=utc"));
      await o.idle();
      await drawn(o, [1]);
      const oh = await hook(o, 1);
      const today = iso(Date.now());
      t.eq([oh.last, oh.days], [today, 31], "a time override gives the range of the grid");
      // `range` = `data`: the days of the first row to the last row, not the range of the panel.
      await ensure(t, dashboard("cal494d", [cal(1, "Data", days(90), { range: "data", hide_le: null })], ranges.y10));
      const p = await open(t, "cal494d", ranges.y10);
      await drawn(p, [1]);
      const h = await hook(p, 1);
      t.eq([h.first, h.last, h.days], ["2026-01-01", "2026-03-31", 90], "the range of the data");
    },
  },
  {
    id: "B495",
    name: "the caps: 3,660 and 3,661 days, 500,000 and 500,001 rows; the second of each pair shows its message in the state data-limit with no picture and no Retry",
    timeout: 240000,
    async run(t) {
      const from = utc(2026, 1, 1);
      const rangeOf = (n) => [from, from + n * DAY - 60000];
      for (const [n, ok] of [[3660, true], [3661, false]]) {
        const uid = `cal495-d${n}`;
        await ensure(t, dashboard(uid, [cal(1, `Days ${n}`, days(5), { hide_le: null })], rangeOf(n)));
        const p = await open(t, uid, rangeOf(n));
        await drawn(p, [1]);
        if (ok) t.eq([await state(p, 1), (await hook(p, 1)).days], ["ready", 3660], "3,660 days draw");
        else {
          t.eq(await state(p, 1), "data-limit", "3,661 days fail");
          t.eq(await p.text('[data-testid="calendar-1-note"]'), "Too many days: 3,661. The limit is 3,660. Use a shorter time range.", "the message of the days");
          t.eq(await p.attr('[data-testid="calendar-1-note"]', "role"), "note", "the note has role note");
          t.eq(await p.count('[data-testid="calendar-1"] canvas'), 0, "no picture");
          t.eq(await p.count('[data-testid="panel-1"] [data-testid="panel-1-retry"], [data-testid="panel-1"] button.retry'), 0, "no Retry");
        }
      }
      // A source gives 100,000 rows at most with its default `max_result_rows`, and the settings profile of the test database forbids more. So the answers of
      // 500,000 and 500,001 rows are made by the test: the request of the panel gets a frame (7.16) of that size, as a server with a raised limit gives it.
      const frameOf = (n) => JSON.stringify({
        etag: "e", query_id: "q", interval_ms: 0, rows: n,
        columns: [{ name: "time", type: "DateTime", kind: "time" }, { name: "value", type: "Float64", kind: "number" }],
        values: [Array.from({ length: n }, (_, i) => from / 1000 + Math.floor(i / 5000) * 60), Array.from({ length: n }, () => 1)],
        stats: { elapsed_ms: 1, read_rows: n, read_bytes: n, result_bytes: n },
      });
      for (const [n, ok] of [[500000, true], [500001, false]]) {
        const uid = `cal495-r${n}`;
        await ensure(t, dashboard(uid, [cal(1, `Rows ${n}`, "SELECT 1 AS time, 1 AS value", { hide_le: null })], rangeOf(30)));
        const p = await t.page({ width: 1280, height: 900 });
        p.fulfillWhen((r) => r.method === "POST" && new RegExp(`/api/dashboards/${uid}/panels/1/query`).test(r.url), { status: 200, headers: { "Content-Type": "application/json" }, body: frameOf(n) });
        await p.goto(t.url(`d/${uid}?from=${rangeOf(30)[0]}&to=${rangeOf(30)[1]}&timezone=utc`));
        await p.idle();
        await drawn(p, [1]);
        if (ok) t.eq(await state(p, 1), "ready", "500,000 rows draw");
        else {
          t.eq(await state(p, 1), "data-limit", "500,001 rows fail");
          t.eq(await p.text('[data-testid="calendar-1-note"]'), "Too many rows: 500,001. The limit is 500,000. Group the rows by day in the SQL.", "the message of the rows");
        }
      }
      // A row outside the range gives the empty grid of the range (9.19n, section 2, rule 4). A day sum that passes the largest number gives an error (section 1, rule 7).
      const range = [utc(2026, 3, 1), utc(2026, 3, 31, 23, 59)];
      const sums = sqlOfRows([["2026-03-05 10:00:00", 1e308], ["2026-03-05 11:00:00", 1e308]]);
      await ensure(t, dashboard("cal495-x", [cal(1, "Outside", sqlOfRows([["2026-01-05 10:00:00", 3]]), { hide_le: null }), cal(2, "Overflow", sums, { hide_le: null }, { grid: { x: 0, y: 10, w: 24, h: 10 } })], range));
      const x = await open(t, "cal495-x", range);
      t.allow(x, /console\.error: Error: The values of a day are too large to add up\./);
      await drawn(x, [1, 2]);
      t.eq(await state(x, 1), "ready", "a row outside the range: the panel is ready");
      const outside = await hook(x, 1);
      t.eq([outside.first, outside.last, outside.days, outside.value_days, outside.legend], ["2026-03-01", "2026-03-31", 31, 0, null], "the empty grid of the range");
      t.eq(await state(x, 2), "error", "a day sum that passes the largest number is an error");
      t.eq(await x.text('[data-testid="panel-2-error"] .panel__error-text'), "The values of a day are too large to add up.", "the message of the sum");
    },
  },
  {
    id: "B496",
    name: "the card and the links: a day with a value, with no value and at or below hide_le, one link and two links, the start of the day in the zone, a hostile name as text",
    async run(t) {
      const EVIL = "<img src=x onerror=window.__alerted=1>";
      const rows = [["2026-03-09 10:00:00", 5], ["2026-03-10 10:00:00", 0]];
      const sql = rows.map(([ts, v]) => `SELECT toDateTime('${ts}','UTC') AS time, toFloat64(${v}) AS \`${EVIL}\``).join(" UNION ALL ");
      const range = [utc(2026, 3, 1), utc(2026, 3, 31, 23, 59)];
      const one = [{ title: "Day", url: "#t=${__value.time}&v=${__value.numeric}", target_blank: false }];
      const two = [...one, { title: `<b>Other</b>`, url: "#o=${__value.time}", target_blank: false }];
      const fcOf = (links, extra = {}) => ({ defaults: { unit: "percent", decimals: 1, no_value: "none here", links, ...extra }, overrides: [] });
      await ensure(t, dashboard("cal496", [
        cal(1, "One link", sql, { hide_le: 0 }, { fields: fcOf(one), grid: { x: 0, y: 0, w: 12, h: 10 } }),
        cal(2, "Two links", sql, { hide_le: 0 }, { fields: fcOf(two), grid: { x: 12, y: 0, w: 12, h: 10 } }),
      ], range, "Europe/Paris"));
      const p = await open(t, "cal496", range, { zone: "Europe/Paris" });
      await p.eval("window.__alerted = 0; window.alert = () => { window.__alerted = 1; }");
      await drawn(p, [1, 2]);
      const lay = layoutOf(await body(p, 1), OPTS, (await hook(p, 1)).weeks);
      // Europe/Paris: the range starts on 1 March 00:00 Paris, a Sunday, so the first row is 0.
      const at = (day) => centre(lay, 0, day - 1);
      const probe = async (id, day) => {
        const q = at(day);
        await moveTo(p, id, q.x, q.y);
        await sleep(80);
        return card(p, id);
      };
      let c = await probe(1, 9);
      t.eq([c.head, c.row[1], c.dot], ["2026-03-09", "5.0%", true], "a day with a value");
      t.eq(c.row[0], EVIL, "the name of the field is the text of the hostile name");
      t.eq(await p.eval("window.__alerted"), 0, "no script runs");
      t.eq(await p.count(`[data-testid="calendar-1-tip"] img`), 0, "no element from the text");
      c = await probe(1, 10);
      t.eq([c.head, c.row[1], c.dot], ["2026-03-10", "0.0%", true], "a day at hide_le keeps its value in the card");
      c = await probe(1, 20);
      t.eq([c.head, c.row[1], c.dot], ["2026-03-20", "none here", false], "a day with no value shows no_value");
      // One link: a click follows it. The token `__value.time` is the start of the day in Paris (2026-03-09 00:00 CET = 23:00 UTC the day before).
      // The click of the anchor that the panel makes is recorded, and it goes nowhere.
      await p.eval(`window.__clicked = []; HTMLAnchorElement.prototype.click = function () { window.__clicked.push({ href: this.getAttribute("href"), target: this.target, rel: this.rel }); };`);
      const q = at(9);
      const start = Date.UTC(2026, 2, 8, 23);
      const b = await canvasBox(p, 1);
      await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: b.x + q.x, y: b.y + q.y });
      await p.send("Input.dispatchMouseEvent", { type: "mousePressed", x: b.x + q.x, y: b.y + q.y, button: "left", clickCount: 1 });
      await p.send("Input.dispatchMouseEvent", { type: "mouseReleased", x: b.x + q.x, y: b.y + q.y, button: "left", clickCount: 1 });
      await sleep(300);
      t.eq(await p.eval("window.__clicked"), [{ href: `#t=${start}&v=5`, target: "", rel: "" }], "one link: the start of the day and the value");
      // A day with no value has no link.
      const none = at(20);
      await p.send("Input.dispatchMouseEvent", { type: "mousePressed", x: b.x + none.x, y: b.y + none.y, button: "left", clickCount: 1 });
      await p.send("Input.dispatchMouseEvent", { type: "mouseReleased", x: b.x + none.x, y: b.y + none.y, button: "left", clickCount: 1 });
      await sleep(200);
      t.eq((await p.eval("window.__clicked")).length, 1, "a day with no value is not a link");
      // Two links: the menu of their titles; a title is text.
      const q2 = at(9);
      const b2 = await canvasBox(p, 2);
      await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: b2.x + q2.x, y: b2.y + q2.y });
      await p.send("Input.dispatchMouseEvent", { type: "mousePressed", x: b2.x + q2.x, y: b2.y + q2.y, button: "left", clickCount: 1 });
      await p.send("Input.dispatchMouseEvent", { type: "mouseReleased", x: b2.x + q2.x, y: b2.y + q2.y, button: "left", clickCount: 1 });
      await sleep(300);
      const menu = await p.eval(`[...document.querySelectorAll('[role="menu"] a')].map((a) => [a.textContent, a.getAttribute("href")])`);
      t.eq(menu, [["Day", `#t=${start}&v=5`], ["<b>Other</b>", `#o=${start}`]], "two links: the menu");
      t.eq(await p.count('[role="menu"] b'), 0, "a title has no element");
      // The keyboard: Enter on a day with two links opens the menu. Escape closes it and puts the focus back on the region (9.26).
      // A second Escape hides the card of the active day (9.19n, section 6, rule 3).
      await p.press("Escape");
      await p.waitGone('[role="menu"]');
      const region2 = '[data-testid="calendar-2"] .cal__scroll';
      await p.focus(region2);
      await sleep(150);
      await p.press("Home");
      for (let i = 0; i < 8; i++) await p.press("ArrowDown");
      await sleep(100);
      t.eq(await p.eval(`document.querySelector('[data-testid="calendar-2-tip"] .cal__head')?.textContent ?? null`), "2026-03-09", "the active day has the two links");
      await p.press("Enter");
      await p.waitSel('[role="menu"]');
      await p.press("Escape");
      await p.waitGone('[role="menu"]');
      t.eq(await p.eval(`document.activeElement === document.querySelector('${region2}')`), true, "Escape in the menu puts the focus back on the region");
      t.eq(await p.eval(`document.querySelector('[data-testid="calendar-2-tip"] .cal__head')?.textContent ?? null`), "2026-03-09", "the active day stays");
      await p.press("Escape");
      await sleep(80);
      t.eq(await p.eval(`document.querySelector('[data-testid="calendar-2-tip"]').hidden`), true, "the second Escape hides the card");
    },
  },
  {
    id: "B497",
    name: "the keyboard and the text alternative: role, name and description, one day, one week and one month, Home, End and Escape, the ring and the card, and the table Days",
    async run(t) {
      const range = [utc(2026, 3, 1), utc(2026, 5, 31, 23, 59)];
      await ensure(t, dashboard("cal497", cal(1, "Keys", days(92, "number % 7 + 1", [2026, 3, 1]), { hide_le: null }), range));
      const p = await open(t, "cal497", range, { scheme: "light" });
      await drawn(p, [1]);
      const region = '[data-testid="calendar-1"] .cal__scroll';
      const a = await p.eval(`(() => { const r = document.querySelector('${region}'); return { role: r.getAttribute("role"), label: r.getAttribute("aria-label"), tab: r.tabIndex, desc: document.getElementById(r.getAttribute("aria-describedby")).textContent, cellTabs: document.querySelectorAll('[data-testid="calendar-1"] [tabindex="0"]').length }; })()`);
      t.eq([a.role, a.label, a.tab, a.cellTabs], ["img", "Keys, calendar heatmap", 0, 1], "the region");
      t.eq(a.desc, "92 days from 2026-03-01 to 2026-05-31. 92 days have a value. The highest value is 7 on 2026-03-07.", "the description");
      await p.focus(region);
      await sleep(150);
      const head = () => p.eval(`document.querySelector('[data-testid="calendar-1-tip"] .cal__head')?.textContent ?? null`);
      t.eq(await head(), "2026-05-31", "the active day at the first focus is the last day");
      // The ring of the active day has the focus ring colour of 9.26 (`--focus-ring-color`), and so has the outline of the region.
      const hookNow = await hook(p, 1);
      const ringLay = layoutOf(await body(p, 1), OPTS, hookNow.weeks);
      const last = centre(ringLay, rowOf0(utc(2026, 3, 1), "sunday"), 91);
      const wantRing = await p.eval(`(() => { const r = document.querySelector('[data-testid="calendar-1"]'); const e = document.querySelector('${region}'); return { token: getComputedStyle(r).getPropertyValue("--focus-ring-color").trim(), outline: getComputedStyle(e).outlineColor }; })()`);
      const ringPx = await pixel(p, 1, last.x - ringLay.size / 2 - 1, last.y);
      t.assert(rgb(wantRing.token).every((v, k) => Math.abs(v - ringPx[k]) <= 2), `the ring pixel ${ringPx} is not the focus ring colour ${wantRing.token}`);
      const [r0, g0, b0] = rgb(wantRing.token);
      t.eq(wantRing.outline, `rgb(${r0}, ${g0}, ${b0})`, "the outline of the region is the focus ring colour");
      const steps = [["ArrowUp", "2026-05-30"], ["ArrowLeft", "2026-05-23"], ["ArrowDown", "2026-05-24"], ["ArrowRight", "2026-05-31"], ["PageUp", "2026-04-30"], ["PageUp", "2026-03-30"], ["Home", "2026-03-01"], ["ArrowUp", "2026-03-01"], ["ArrowLeft", "2026-03-01"], ["PageDown", "2026-04-01"], ["End", "2026-05-31"], ["ArrowDown", "2026-05-31"]];
      for (const [key, day] of steps) {
        await p.press(key);
        await sleep(60);
        t.eq(await head(), day, `${key}`);
        // A polite live region gives the day and its value after a key (9.19n, section 6, rule 7).
        const c = await card(p, 1);
        t.eq(await p.text('[data-testid="calendar-1-live"]'), `${day}. ${c.row[0]}: ${c.row[1]}`, `${key}: the live text`);
      }
      // The card is the card of the day, also for the active day: the name and the value.
      t.eq((await card(p, 1)).row[1], "1", "the value of 2026-05-31 (day 91: 91 % 7 + 1 = 1)");
      await p.press("Escape");
      await sleep(60);
      t.eq(await head(), null, "Escape hides the card");
      // A modifier key does nothing.
      await p.press("ArrowLeft", { modifiers: 2 });
      t.eq(await head(), null, "no card for a key with a modifier");
      // Escape keeps the active day: the next key moves from 2026-05-31 and not from the last day (9.19n, section 6, rule 3).
      await p.press("ArrowUp");
      await sleep(60);
      t.eq(await head(), "2026-05-30", "ArrowUp after Escape moves from the active day");
      // "View data": the second table has one row for each value day.
      await p.click(p.tid("panel-1-menu"));
      await p.click(p.tid("panel-1-view-data"));
      await p.waitSel(p.tid("view-data-1-days"));
      const rows = await p.eval(`[...document.querySelectorAll('[data-testid="view-data-1-days"] tbody tr')].map((r) => [...r.children].map((c) => c.textContent))`);
      t.eq([rows.length, rows[0], rows.at(-1)], [92, ["2026-03-01", "1"], ["2026-05-31", "1"]], "the table Days");
    },
  },
  {
    id: "B498",
    name: "the colour scale: the modes scheme and opacity, steps, reverse, min, max and hide_le; the theme gives a new palette and keeps the grid; the tooltip can be hidden",
    async run(t) {
      const range = [utc(2026, 3, 1), utc(2026, 3, 28, 23, 59)];
      const color = (o) => ({ ...OPTS.color, ...o });
      const variants = [
        { color: color({ scheme: "blues", steps: 10 }) },
        { color: color({ mode: "opacity", fill: "#ff0000", scale: "linear", steps: 5 }) },
        { color: color({ scheme: "reds", steps: 6, reverse: true, min: 5, max: 15 }) },
        { color: color({ steps: 4, min: null }), hide_le: 10 },
        { tooltip: { mode: "hidden" } },
      ];
      await ensure(t, dashboard("cal498", variants.map((o, i) => cal(i + 1, `V${i + 1}`, days(28, "number", [2026, 3, 1]), o, { grid: { x: (i % 2) * 12, y: Math.floor(i / 2) * 8, w: 12, h: 8 } })), range));
      for (const scheme of ["dark", "light"]) {
        const p = await open(t, "cal498", range, { scheme, height: 1100 });
        await drawn(p, [1, 2, 3, 4, 5]);
        for (const [i, o] of variants.entries()) {
          const id = i + 1;
          const h = await hook(p, id);
          const opts = { ...OPTS, ...o };
          const palette = heatPalette(opts.color, scheme === "dark");
          t.eq(h.palette, [palette[0], palette.at(-1)], `V${id} ${scheme}: the palette`);
          // The level of each day by the rule of 9.19e: min and max from the option or from the value days.
          const values = h.cells.map(([, v]) => v);
          const lo = opts.color.min === null ? Math.min(...values) : opts.color.min;
          const hi = opts.color.max === null ? Math.max(...values) : opts.color.max;
          const level = (v) => (v < lo ? 0 : v > hi ? opts.color.steps - 1 : Math.min(opts.color.steps - 1, Math.floor((opts.color.steps * (v - lo)) / (hi - lo || 1))));
          for (const [, v, lv] of h.cells) t.eq(lv, level(v), `V${id} ${scheme}: the level of ${v}`);
          t.eq([h.min, h.max], [lo, hi], `V${id}: the colour range`);
          if (opts.hide_le !== 0) t.assert(h.cells.every(([, v]) => v > opts.hide_le), `V${id}: the days at or below hide_le are empty`);
        }
        // A tooltip that is hidden shows no card.
        const lay = layoutOf(await body(p, 5), OPTS, (await hook(p, 5)).weeks);
        const q = centre(lay, 0, 3);
        await moveTo(p, 5, q.x, q.y);
        await sleep(100);
        t.eq(await card(p, 5), null, "tooltip hidden: no card");
      }
      // The theme: the palette changes, the grid does not (the hook keeps the days and the size).
      const p = await open(t, "cal498", range, { scheme: "dark", height: 1100 });
      await drawn(p, [1]);
      const before = await hook(p, 1);
      await p.emulateColorScheme("light");
      await p.eval(`document.documentElement.dataset.theme = "light"; document.dispatchEvent(new Event("hune-theme"))`);
      await sleep(300);
      const after = await hook(p, 1);
      t.eq([after.days, after.size, after.weeks], [before.days, before.size, before.weeks], "the theme keeps the grid");
      t.assert(JSON.stringify(after.palette) !== JSON.stringify(before.palette), "the theme gives a new palette");
    },
  },
  {
    id: "B499",
    name: "the time budget and the leak: 500,000 rows in time order give their days in 100 ms or less, a draw of the visible weeks takes 30 ms or less, and a change of the dashboard leaves no listener and no frame request",
    timeout: 240000,
    async run(t) {
      const range = [utc(2017, 1, 1), utc(2026, 12, 31, 23, 59)];
      await ensure(t, dashboard("cal499", cal(1, "Leak", days(3653, "number % 9 + 1", [2017, 1, 1]), { hide_le: null }), range));
      await ensure(t, doc("cal499-other", "Other", [section(null, [{ id: 1, type: "text", title: "T", description: "", transparent: false, grid: { x: 0, y: 0, w: 12, h: 4 }, options: { mode: "markdown", content: ["x"] }, links: [] }])], {}));
      const p = await t.page({ width: 1280, height: 700 });
      // The listeners of the calendar on the page (the theme and the return to the page) and the frame requests, by the text of the function.
      await p.send("Page.addScriptToEvaluateOnNewDocument", {
        source: `(() => {
          const live = new Set(); const timed = [];
          const add = EventTarget.prototype.addEventListener, del = EventTarget.prototype.removeEventListener;
          EventTarget.prototype.addEventListener = function (type, fn, ...r) { if (typeof fn === "function" && /heatPalette|lastSig/.test(fn.toString())) live.add(this.constructor.name + ":" + type + ":" + fn.toString().length); return add.call(this, type, fn, ...r); };
          EventTarget.prototype.removeEventListener = function (type, fn, ...r) { if (typeof fn === "function") live.delete(this.constructor.name + ":" + type + ":" + fn.toString().length); return del.call(this, type, fn, ...r); };
          const raf = window.requestAnimationFrame.bind(window), caf = window.cancelAnimationFrame.bind(window);
          const pending = new Map();
          window.requestAnimationFrame = (cb) => { const id = raf((ts) => { pending.delete(id); const t0 = performance.now(); cb(ts); if (/hook\\(/.test(cb.toString())) timed.push(performance.now() - t0); }); pending.set(id, 1); return id; };
          window.cancelAnimationFrame = (id) => { pending.delete(id); return caf(id); };
          window.__cal = { live: () => [...live], pending: () => pending.size, timed: () => timed.slice(), clear: () => { timed.length = 0; } };
        })();`,
      });
      await p.goto(t.url(`d/cal499?from=${range[0]}&to=${range[1]}&timezone=utc`));
      await p.idle();
      await drawn(p, [1]);
      const during = await p.eval("window.__cal.live()");
      t.assert(during.length >= 2, `the calendar holds listeners while it shows: ${during}`);
      // The time of a draw: scroll the region in 7 steps, and take the best time of the draws.
      await p.eval("window.__cal.clear()");
      for (let i = 1; i <= 7; i++) {
        await p.eval(`document.querySelector('[data-testid="calendar-1"] .cal__scroll').scrollLeft = ${i * 137}`);
        await sleep(120);
      }
      const times = await p.eval("window.__cal.timed()");
      t.assert(times.length >= 3, `the draws were timed: ${times.length}`);
      const best = Math.min(...times);
      t.note(`B499: best draw ${best.toFixed(2)} ms of ${times.length}`);
      t.assert(best <= 30, `a draw of the visible weeks takes ${best.toFixed(2)} ms (the limit is 30 ms)`);
      // The days of 500,000 rows in time order, with the module of the page (the same file that the panel runs), best of 7.
      const url = await p.eval(`performance.getEntriesByType("resource").map((r) => r.name).find((n) => /calendar_model\\.js/.test(n))`);
      const model = await p.eval(`(async () => {
        const m = await import(${JSON.stringify(url)});
        const z = await import(${JSON.stringify(url.replace("calendar_model.js", "zone.js"))});
        const n = 500000;
        const times = new Float64Array(n), values = new Float64Array(n);
        for (let i = 0; i < n; i++) { times[i] = Date.UTC(2017, 0, 1) + Math.floor(i * 3653 / n) * 86400000 + (i % 1000) * 60; values[i] = i % 9 + 1; }
        const fields = [{ kind: "time", values: times, nulls: new Uint8Array(n) }, { kind: "number", values, nulls: new Uint8Array(n), config: {} }];
        const out = {};
        for (const zone of ["utc", "Europe/Paris"]) {
          const clock = z.zoneClock(zone);
          let best = Infinity, days = 0;
          for (let k = 0; k < 7; k++) {
            const t0 = performance.now();
            const r = m.buildDays({ fields, options: { calc: "total", range: "data" }, range: { from: NaN, to: NaN }, clock });
            best = Math.min(best, performance.now() - t0);
            days = r.days;
          }
          out[zone] = { best, days };
        }
        return out;
      })()`);
      t.note(`B499: best build of 500,000 rows ${JSON.stringify(model)} on a host with load ${process.env.LOAD || "unknown"}`);
      for (const [zone, r] of Object.entries(model)) {
        t.eq(r.days, 3653, `${zone}: the days of the data`);
        t.assert(r.best <= 100, `${zone}: the build of 500,000 rows takes ${r.best.toFixed(1)} ms (the limit is 100 ms)`);
      }
      // A change of the dashboard (in the page, with no reload): no listener and no frame request of the calendar stay.
      await p.eval(`history.pushState({}, "", "/d/cal499-other"); window.dispatchEvent(new PopStateEvent("popstate"));`);
      await p.waitFor(`!document.querySelector('[data-testid="calendar-1"]')`, { what: "the calendar left the page" });
      await sleep(400);
      t.eq(await p.eval("window.__cal.live()"), [], "no listener of the calendar after the change");
      t.eq(await p.eval("window.__cal.pending()"), 0, "no frame request after the change");
    },
  },
];
