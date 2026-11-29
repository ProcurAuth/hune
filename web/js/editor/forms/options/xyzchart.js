// The option table of the type `xyzchart` (10.3h; 4.33m, 9.19o). The hooks are `xyz-*`. The colour of the points is the colour of the y field,
// and the form of the fields sets it (10.3).

import { displayNameRow, row } from "./rows.js";

const X = (id, hook, member, kind, label, group, rest = {}) => row(id, member, kind, label, group, { hook, ...rest });

// The three fields differ (4.33m, rule 2): a select refuses a name that another select has, and it writes nothing.
const differs = (own) => (value, options) =>
  value !== null && ["x_field", "y_field", "z_field"].some((m) => m !== own && options[m] === value)
    ? `The field ${value} is already on another axis. Choose another field.`
    : "";

export default {
  type: "xyzchart",
  groups: [["xyz", "3-D chart"], ["controls", "Controls"]],
  rows: [
    X("x-field", "xyz-x-field", "options.x_field", "field", "X field", "xyz", { nullText: "First number or time field", default: null, nullable: true, check: differs("x_field") }),
    X("y-field", "xyz-y-field", "options.y_field", "field", "Y field", "xyz", { nullText: "First other number or time field", default: null, nullable: true, check: differs("y_field") }),
    X("z-field", "xyz-z-field", "options.z_field", "field", "Z field", "xyz", { nullText: "Next number or time field", default: null, nullable: true, check: differs("z_field") }),
    X("point-scale", "xyz-point-scale", "options.point_scale", "slider", "Point scale", "xyz", { min: 1, max: 20, default: 5, hint: "The size of a point as a percent of the side of the cube." }),
    X("wheel-zoom", "xyz-wheel-zoom", "options.mouse_wheel_zoom", "switch", "Mouse wheel zoom", "controls", { default: true }),
    displayNameRow(),
  ],
};
