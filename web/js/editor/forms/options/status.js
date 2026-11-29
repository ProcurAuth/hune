// The option table of the type `status` (10.3h, 4.33h, 9.19j).
// It has the groups "Value options", "Status" and "Thresholds", and the row "Display name" of "Standard options". It has no DOM access.
// The member `options.reduce.values` is always `false` (NO_CONTROL), so the form has no row "Show". Each member of `options` is necessary.

import { CALCS, displayNameRow, row, worseWhenRow } from "./rows.js";
import { parseFields } from "./reduce_rows.js";

export default {
  type: "status",
  groups: [["value", "Value options"], ["status", "Status"]],
  rows: [
    row("reduce-calc", "options.reduce.calc", "select", "Calculation", "value", { items: CALCS, default: "last_not_null" }),
    row("reduce-fields", "options.reduce.fields", "text", "Fields", "value", {
      nullable: true, pattern: true, parse: parseFields, default: null, hint: "Empty: each field of type number. Or a pattern such as /^Total$/.",
    }),
    row("status-show", "options.show", "radio", "Show", "status", { items: [["problems", "Problems only"], ["all", "All items"]], default: "problems" }),
    worseWhenRow(),
    displayNameRow(),
  ],
};
