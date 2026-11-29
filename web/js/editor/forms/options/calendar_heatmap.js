// The option table of the type `calendar_heatmap` (10.3h; 4.33l, 9.19n). The rows of the colour scale are the rows of the heatmap, with the
// defaults of the calendar (4 steps from 0). Every member is necessary: a row never removes its member. The hooks are `cal-*`.

import { SCHEMES, colorMinMax, parseExponent, parseNumberOrNull } from "./heatmap.js";
import { displayNameRow, row } from "./rows.js";

const C = (id, hook, member, kind, label, group, rest = {}) => row(id, member, kind, label, group, { hook, ...rest });

const CALCS = [["total", "Total"], ["count", "Count"], ["mean", "Mean"], ["min", "Min"], ["max", "Max"], ["first_not_null", "First *"], ["last_not_null", "Last *"]];

export default {
  type: "calendar_heatmap",
  groups: [["calendar", "Calendar"], ["colors", "Colors"], ["cells", "Cell display"], ["labels", "Labels"], ["legend", "Legend"], ["tooltip", "Tooltip"]],
  rows: [
    C("calc", "cal-calc", "options.calc", "select", "Calculation", "calendar", { items: CALCS, default: "total" }),
    C("range", "cal-range", "options.range", "radio", "Time range", "calendar", { items: [["panel", "Panel"], ["data", "Data"]], default: "panel" }),
    C("week-start", "cal-week-start", "options.week_start", "radio", "Week starts on", "calendar", { items: [["sunday", "Sunday"], ["monday", "Monday"], ["saturday", "Saturday"]], default: "sunday" }),
    C("color-mode", "cal-color-mode", "options.color.mode", "radio", "Mode", "colors", { items: [["scheme", "Scheme"], ["opacity", "Opacity"]], default: "scheme" }),
    C("color-scheme", "cal-scheme", "options.color.scheme", "select", "Scheme", "colors", { items: SCHEMES, default: "greens", when: (o) => o.color.mode === "scheme", whenText: "`color.mode` is `scheme`" }),
    C("color-fill", "cal-fill", "options.color.fill", "custom", "Color", "colors", { default: "dark-green", colour: true, when: (o) => o.color.mode === "opacity", whenText: "`color.mode` is `opacity`" }),
    C("color-scale", "cal-scale", "options.color.scale", "radio", "Scale", "colors", { items: [["exponential", "Exponential"], ["linear", "Linear"]], default: "exponential", when: (o) => o.color.mode === "opacity", whenText: "`color.mode` is `opacity`" }),
    C("color-exponent", "cal-exponent", "options.color.exponent", "number", "Exponent", "colors", {
      min: 0.1, max: 2, step: 0.1, default: 0.5, when: (o) => o.color.mode === "opacity" && o.color.scale === "exponential", whenText: "`color.mode` is `opacity` and `color.scale` is `exponential`", parse: parseExponent,
    }),
    C("color-steps", "cal-steps", "options.color.steps", "slider", "Steps", "colors", { min: 2, max: 128, default: 4 }),
    C("color-reverse", "cal-reverse", "options.color.reverse", "switch", "Reverse", "colors", { default: false }),
    C("color-min", "cal-min", "options.color.min", "number", "Start color scale from value", "colors", { nullable: true, default: 0, parse: parseNumberOrNull(colorMinMax("min")) }),
    C("color-max", "cal-max", "options.color.max", "number", "End color scale at value", "colors", { nullable: true, default: null, parse: parseNumberOrNull(colorMinMax("max")) }),
    C("cell-gap", "cal-gap", "options.cell_gap", "slider", "Cell gap", "cells", { min: 0, max: 25, default: 3 }),
    C("hide-le", "cal-hide-le", "options.hide_le", "number", "Hide cells with values <=", "cells", { nullable: true, default: 0, parse: parseNumberOrNull(() => "") }),
    C("month-labels", "cal-month-labels", "options.show_month_labels", "switch", "Show month labels", "labels", { default: true }),
    C("weekday-labels", "cal-weekday-labels", "options.show_weekday_labels", "switch", "Show weekday labels", "labels", { default: true }),
    C("show-legend", "cal-legend", "options.show_legend", "switch", "Show legend", "legend", { default: true }),
    C("tooltip-mode", "cal-tooltip-mode", "options.tooltip.mode", "radio", "Tooltip mode", "tooltip", { items: [["single", "Single"], ["hidden", "Hidden"]], default: "single" }),
    displayNameRow(),
  ],
};
