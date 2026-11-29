// The option table of the type `treemap` (10.3h; 4.33j, 9.19l). Every member is necessary (4.33j, rule 1): a row writes its member with a
// value, and `null` is the automatic choice. The hooks are `treemap-*`.

import { displayNameRow, row } from "./rows.js";

const T = (id, hook, member, kind, label, group, rest = {}) => row(id, member, kind, label, group, { hook, ...rest });

/** The value of "Separator" (4.33j): 1 to 16 characters, or the empty text for `null`. The text is not trimmed: a blank is a separator. */
export function parseSeparator(text) {
  if (text === "") return { value: null };
  const n = [...text].length;
  return n >= 1 && n <= 16 ? { value: text } : { error: "Use 1 to 16 characters, or leave it empty." };
}

export default {
  type: "treemap",
  groups: [["treemap", "Treemap"], ["dimensions", "Dimensions"]],
  rows: [
    T("tiling", "treemap-tiling", "options.tiling", "select", "Tiling algorithm", "treemap", {
      items: [["squarify", "Squarify"], ["binary", "Binary"], ["slice", "Slice"], ["dice", "Dice"], ["slice_dice", "Slice Dice"]], default: "squarify",
    }),
    T("separator", "treemap-separator", "options.path_separator", "text", "Separator", "treemap", { nullable: true, default: null, parse: parseSeparator, hint: "Splits the label into levels. Empty: no split." }),
    T("label-field", "treemap-label-field", "options.label_field", "field", "Label by", "dimensions", { nullText: "First text field", default: null, nullable: true }),
    T("size-field", "treemap-size-field", "options.size_field", "field", "Size by", "dimensions", { nullText: "First number field", default: null, nullable: true }),
    T("color-field", "treemap-color-field", "options.color_field", "field", "Color by", "dimensions", { nullText: "First number field", default: null, nullable: true }),
    T("group-field", "treemap-group-field", "options.group_field", "field", "Group by", "dimensions", { nullText: "No group", default: null, nullable: true }),
    T("label-fields", "treemap-label-fields", "options.label_fields", "fields", "Additional labels", "dimensions", { max: 16, default: [] }),
    displayNameRow(),
  ],
};
