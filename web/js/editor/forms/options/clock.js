// The option table of the type `clock` (10.3h; 4.33i, 9.19k). The panel has no query and no field settings, so the form has the groups of the
// options only. A text row names its reader with `parser` (`forms/clock_parse.js`): a table is pure data. The hooks are `clock-*`.

import { row } from "./rows.js";

const MAX_SIZE = 200;
const C = (id, hook, member, kind, label, group, rest = {}) => row(id, member, kind, label, group, { hook, ...rest });

const count = (o) => o.mode === "countdown" || o.mode === "countup";

export default {
  type: "clock",
  groups: [["clock", "Clock"], ["time", "Time"], ["date", "Date"], ["zoneline", "Zone line"], ["caption", "Caption"], ["count", "Count"], ["style", "Style"]],
  rows: [
    C("mode", "clock-mode", "options.mode", "radio", "Mode", "clock", { items: [["time", "Time"], ["countdown", "Countdown"], ["countup", "Countup"]], default: "time" }),
    C("timezone", "clock-timezone", "options.timezone", "text", "Time zone", "clock", { default: "browser", parser: "zone", hint: "browser, utc, dashboard, a zone name, or $name." }),
    C("tick", "clock-tick", "options.tick", "radio", "Update", "clock", { items: [["second", "Every second"], ["dashboard", "With the dashboard"]], default: "second" }),
    C("time-format", "clock-time-format", "options.time_format", "text", "Time format", "time", { default: "HH:mm:ss", parser: "pattern", when: (o) => o.mode === "time", whenText: "`mode` is `time`", hint: "HH:mm:ss is the 24-hour clock. h:mm:ss A is the 12-hour clock. Tokens: YYYY YY MMMM MMM MM M Do DD D dddd ddd HH H hh h mm m ss s A a. A text goes in [brackets]." }),
    C("time-size", "clock-time-size", "options.time_size", "number", "Time size", "time", { min: 1, max: MAX_SIZE, integer: true, nullable: true, default: null, parser: "size", hint: "Empty: auto." }),
    C("time-bold", "clock-time-bold", "options.time_bold", "switch", "Time bold", "time", { default: false }),
    C("date-format", "clock-date-format", "options.date_format", "text", "Date format", "date", { nullable: true, default: null, parser: "pattern-or-null", moves: ["YYYY-MM-DD"], hint: "Empty: no date line." }),
    C("date-size", "clock-date-size", "options.date_size", "number", "Date size", "date", { min: 1, max: MAX_SIZE, integer: true, nullable: true, default: null, parser: "size", when: (o) => o.date_format !== null, whenText: "`date_format` is not `null`", hint: "Empty: 20." }),
    C("date-bold", "clock-date-bold", "options.date_bold", "switch", "Date bold", "date", { default: false, when: (o) => o.date_format !== null, whenText: "`date_format` is not `null`" }),
    C("zone-format", "clock-zone-format", "options.zone_format", "select", "Show", "zoneline", { items: [["name", "Name"], ["name_offset", "Name and offset"], ["offset", "Offset"]], none: "Hidden", nullable: true, default: null }),
    C("caption", "clock-caption", "options.caption", "text", "Text", "caption", { nullable: true, default: null, parser: "caption", hint: "Empty: no caption." }),
    C("target", "clock-target", "options.target", "text", "Target", "count", { nullable: true, default: null, parser: "target", when: count, whenText: "`mode` is `countdown` or `countup`", hint: "A clock time in the zone of the clock. A variable of the kind query can give it: write $name." }),
    C("count-unit", "clock-count-unit", "options.count_unit", "radio", "Format", "count", { items: [["dtdurations", "Words"], ["dthms", "hh:mm:ss"], ["dtdhms", "d hh:mm:ss"]], default: "dtdurations", when: count, whenText: "`mode` is `countdown` or `countup`" }),
    C("edge-text", "clock-edge-text", "options.edge_text", "text", "Text at the edge", "count", { default: "00:00:00", parser: "edge-text", when: count, whenText: "`mode` is `countdown` or `countup`", hint: "The end of a countdown, or the time before a count-up starts." }),
    C("font-mono", "clock-mono", "options.font_mono", "switch", "Monospace font", "style", { default: false }),
    C("background", "clock-background", "options.background", "text", "Background", "style", { nullable: true, default: null, parser: "colour", hint: "Empty: the fill of the theme." }),
  ],
};
