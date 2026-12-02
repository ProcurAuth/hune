// The option table of the type `service_graph` (10.3h; 4.33k, 9.19m). The first four members are necessary: a control writes `null` for its first
// item and never removes a member. `width_field` and `fit_width` are optional: their first item removes the member. The source and the target field
// have two names (4.33k, rule 2). The hooks are `graph-*`.

import { displayNameRow, row } from "./rows.js";

const G = (id, hook, member, kind, label, group, rest = {}) => row(id, member, kind, label, group, { hook, ...rest });

// The rule 2 of 4.33k: two names that are set are not equal. `other` is the member of the other name.
const differ = (other) => (value, o) => (value !== null && value === o[other] ? `Choose another field: the ${other === "target_field" ? "target" : "source"} field has this name.` : "");

export default {
  type: "service_graph",
  groups: [["graph", "Graph"]],
  rows: [
    G("source-field", "graph-source-field", "options.source_field", "field", "Source field", "graph", { nullText: "Field named source", default: null, nullable: true, check: differ("target_field") }),
    G("target-field", "graph-target-field", "options.target_field", "field", "Target field", "graph", { nullText: "Field named target", default: null, nullable: true, check: differ("source_field") }),
    G("color-field", "graph-color-field", "options.color_field", "field", "Color field", "graph", { nullText: "No color field", default: null, nullable: true, hint: "A node has its value in the nodes query, else the largest value of its edges." }),
    G("label-field", "graph-label-field", "options.label_field", "field", "Label field", "graph", { nullText: "No edge label", default: null, nullable: true }),
    G("width-field", "graph-width-field", "options.width_field", "field", "Width field", "graph", { nullText: "No width field", default: undefined, nullable: true, optional: true }),
    G("fit-width", "graph-fit-width", "options.fit_width", "switch", "Fit to width", "graph", { optional: true, absent: false, default: undefined, hint: "The picture takes the width of the panel, down to 75 %." }),
    displayNameRow(),
  ],
};
