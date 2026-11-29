// The loading preview of the panel type `calendar_heatmap` (9.11, 9.19n section 9).
// The loaded panel is drawn by web/js/panels/calendar_heatmap.js, with the pure functions of web/js/calendar_model.js. This preview calls the same
// functions, so the sizes of the two pictures are equal.
//
// The document, the zone and the range of the request prove the days of the grid: a cell exists for each day of the range, with data or without.
// So with `range` = `panel`, a finite range of the request and at most `MAX_CALENDAR_DAYS` days, the preview draws the exact grid of the visible
// weeks: each cell as a square of the neutral tone, each label as a bar of the width of its text, and the box of the legend line. It draws no colour
// and no value: they are data. Else it draws the box of the plot only (the body: the loaded plot is inside it).
//
// Measured parts: `plot`, `cell`, `label` (a weekday name or a month name) and `legend`.

import { dayNumber, labelRows, layoutOf, MAX_CALENDAR_DAYS, monthLabels, visibleColumns, weekdayNames, gridOf } from "../calendar_model.js";
import { keyOf } from "../time_calendar.js";
import { zoneClock } from "../zone.js";
import { EXACT, MOST, PARTS, barNode, exact, most, neutral, rect, regionNode, resultOf, textWidth } from "./common.js";
import { rangeOf } from "./grids.js";

const WEEK_STARTS = ["sunday", "monday", "saturday"];
const LABEL = { size: 10, weight: 600 };

export function build(panel, box, doc, ctx) {
  const o = panel.options || {};
  const valid =
    WEEK_STARTS.includes(o.week_start) &&
    Number.isInteger(o.cell_gap) && o.cell_gap >= 0 && o.cell_gap <= 25 &&
    typeof o.show_month_labels === "boolean" && typeof o.show_weekday_labels === "boolean" && typeof o.show_legend === "boolean";
  if (!valid) return neutral("calendar options not valid");
  // The box of the plot only: the loaded plot is inside the body.
  const plotOnly = () => resultOf([regionNode(rect(0, 0, box.w, box.h), PARTS.PLOT, MOST, "skel__r skel__plotbox")], { plotW: most(box.w), plotH: most(box.h) }, ["plot"]);
  const range = o.range === "panel" ? rangeOf(ctx) : null;
  if (!range) return plotOnly();
  const zone = ctx && ctx.page && ctx.page.zone ? ctx.page.zone : "browser";
  const clock = zoneClock(zone);
  const keyAt = (ms) => {
    const p = clock.parts(ms);
    return keyOf(p.y, p.mo, p.d);
  };
  const first = keyAt(range.from);
  const last = keyAt(range.to);
  const days = dayNumber(last) - dayNumber(first) + 1;
  if (!(days >= 1) || days > MAX_CALENDAR_DAYS) return plotOnly();
  const m = { first, days };
  const grid = gridOf(m, o.week_start);
  const lay = layoutOf(box, o, grid.nw);
  const [c0, c1] = visibleColumns(lay, box.w, 0, grid.nw);
  const pitch = lay.size + lay.gap;
  const out = [];
  out.push(regionNode(rect(0, 0, Math.min(lay.plotW, box.w), lay.plotH), PARTS.PLOT, EXACT, "skel__r skel__plotbox"));
  for (let c = c0; c <= c1; c++) {
    for (let r = 0; r < 7; r++) {
      const d = c * 7 + r - grid.row0;
      if (d < 0 || d >= days) continue;
      out.push(regionNode(rect(lay.left + c * pitch, lay.top + r * pitch, lay.size, lay.size), "cell", EXACT, "skel__r skel__cell"));
    }
  }
  // A label is a bar of the width of its text, 8 px high, centred on the place of the text.
  const bar = (name, cx, cy) => {
    const w = textWidth(name, LABEL);
    return barNode(cx - w / 2, cy - 4, w, PARTS.LABEL, EXACT);
  };
  if (o.show_weekday_labels) {
    const names = weekdayNames(o.week_start);
    for (const r of labelRows(lay.size, lay.gap)) out.push(bar(names[r], 15, lay.top + r * pitch + lay.size / 2));
  }
  if (o.show_month_labels) {
    for (const [c, name] of monthLabels(m, grid)) {
      const cx = lay.left + c * pitch + 6;
      if (c >= c0 && c <= c1 && cx - textWidth(name, LABEL) / 2 >= lay.left) out.push(bar(name, cx, 11));
    }
  }
  if (o.show_legend) out.push(regionNode(rect(0, lay.plotH + 12, box.w, 17), PARTS.LEGEND, EXACT, "skel__r skel__plotbox"));
  return resultOf(out, { plotW: exact(Math.min(lay.plotW, box.w)), plotH: exact(lay.plotH), cell: exact(lay.size) }, ["grid"]);
}
