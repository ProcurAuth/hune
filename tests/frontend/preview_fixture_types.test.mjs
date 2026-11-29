// SPDX-License-Identifier: MIT OR Apache-2.0
// The fixture of the preview case B320 (9.11) has one panel of each queried panel type. A new type with no panel in the fixture makes B320 blind to it.
import assert from "node:assert/strict";
import test from "node:test";
import { PANEL_TYPES } from "../../web/js/editor/draft.js";
import { FIXTURE_TYPES, allTypesPreviewDoc } from "../browser/lib/preview_fixtures.mjs";

test("the fixture of B320 holds each queried type once", () => {
  const queried = PANEL_TYPES.filter((type) => type !== "text" && type !== "clock").sort();
  assert.deepEqual([...new Set(FIXTURE_TYPES)].sort(), queried);
  assert.equal(FIXTURE_TYPES.length, 19);
});

test("the panels of the fixture follow the list of types, with unique ids and no overlap of the grid", () => {
  const panels = allTypesPreviewDoc().sections.flatMap((s) => s.panels);
  assert.equal(panels.length, FIXTURE_TYPES.length);
  panels.forEach((p, i) => {
    assert.equal(p.id, i + 1);
    assert.equal(p.type, FIXTURE_TYPES[i], `panel ${p.id}`);
  });
  for (const a of panels) {
    for (const b of panels) {
      if (a.id >= b.id) continue;
      const apart = a.grid.x + a.grid.w <= b.grid.x || b.grid.x + b.grid.w <= a.grid.x || a.grid.y + a.grid.h <= b.grid.y || b.grid.y + b.grid.h <= a.grid.y;
      assert.ok(apart, `panels ${a.id} and ${b.id} overlap`);
    }
  }
});
