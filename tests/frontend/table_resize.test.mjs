// SPDX-License-Identifier: MIT OR Apache-2.0
// The drag resize of a table column (9.20, 4.17, 4.18): the width model, the override that a drag writes and the events of the handle.
// Grafana writes the override `byName` + `custom.width` when a viewer drags the edge of a header cell (public/app/features/table/utils.ts, onColumnResize);
// the table of Hune writes the override `name` + `width`. The events use EventTarget stubs: no DOM is needed.
import test from "node:test";
import assert from "node:assert/strict";
import { COL_RESIZE_MAX, COL_RESIZE_MIN, MAX_OVERRIDES, clampColumnWidth, widthAfterKey, withColumnWidth } from "../../web/js/table_model.js";
import { computeFieldConfig } from "../../web/js/fields.js";
import { baseDisplayNames } from "../../web/js/names.js";
import { attachResize } from "../../web/js/panels/table_resize.js";
import { updatePanel } from "../../web/js/editor/draft.js";
import { checkProperty, orderSet } from "../../web/js/editor/props.js";
import { toFields } from "./helpers.mjs";

// --- the width model ------------------------------------------------------------------------------------------------------------

test("clampColumnWidth: a drag stops at 50 and at 4000 (a refusal in the format, a bound for a drag), and the width is a whole number", () => {
  assert.equal(COL_RESIZE_MIN, 50);
  assert.equal(COL_RESIZE_MAX, 4000);
  const cases = [[200, 200], [200.9, 200], [49.9, 50], [-30, 50], [0, 50], [4000, 4000], [4000.5, 4000], [99999, 4000], [NaN, 50], [undefined, 50], ["120", 120]];
  for (const [input, want] of cases) assert.equal(clampColumnWidth(input), want, String(input));
});

test("widthAfterKey: Left and Right change the width by 10 px, with Shift by 50 px, inside the bounds; another key gives null", () => {
  assert.equal(widthAfterKey(200, "ArrowRight", false), 210);
  assert.equal(widthAfterKey(200, "ArrowLeft", false), 190);
  assert.equal(widthAfterKey(200, "ArrowRight", true), 250);
  assert.equal(widthAfterKey(200, "ArrowLeft", true), 150);
  assert.equal(widthAfterKey(55, "ArrowLeft", true), 50);
  assert.equal(widthAfterKey(3990, "ArrowRight", true), 4000);
  assert.equal(widthAfterKey(4000, "ArrowRight", false), 4000);
  // A column that the form made narrower than the minimum does not grow on a press of Left.
  assert.equal(widthAfterKey(20, "ArrowLeft", false), 20);
  for (const key of ["ArrowUp", "Enter", "a", "Home", "Escape"]) assert.equal(widthAfterKey(200, key, false), null, key);
});

// --- the override that a drag writes ---------------------------------------------------------------------------------------------

test("withColumnWidth: a column with no override gets a new override at the end of the list, as Grafana pushes one", () => {
  const fields = { defaults: { align: "left" }, overrides: [{ match: { by: "name", value: "other" }, set: { unit: "percent" } }] };
  const next = withColumnWidth(fields, "weight", 180);
  assert.deepEqual(next, {
    defaults: { align: "left" },
    overrides: [{ match: { by: "name", value: "other" }, set: { unit: "percent" } }, { match: { by: "name", value: "weight" }, set: { width: 180 } }],
  });
  // The input does not change.
  assert.equal(fields.overrides.length, 1);
});

test("withColumnWidth: an override `name` of the column keeps its other properties and gets the member `width`; a second drag changes it", () => {
  const fields = { defaults: {}, overrides: [{ match: { by: "name", value: "weight" }, set: { unit: "kg", decimals: 2 } }, { match: { by: "name", value: "x" }, set: { width: 90 } }] };
  const once = withColumnWidth(fields, "weight", 140, orderSet);
  assert.deepEqual(once.overrides[0], { match: { by: "name", value: "weight" }, set: { unit: "kg", decimals: 2, width: 140 } });
  assert.deepEqual(Object.keys(once.overrides[0].set), ["unit", "decimals", "width"], "the canonical order of 4.18");
  const twice = withColumnWidth(once, "weight", 300, orderSet);
  assert.equal(twice.overrides.length, 2, "no second override");
  assert.equal(twice.overrides[0].set.width, 300);
  assert.deepEqual(twice.overrides[1], fields.overrides[1]);
});

test("withColumnWidth: only an override with the matcher `name` and this exact name counts; a regex, a names list or another name does not", () => {
  const fields = {
    defaults: {},
    overrides: [
      { match: { by: "regex", value: "/^w/" }, set: { width: 90 } },
      { match: { by: "names", names: ["weight"], mode: "include" }, set: { width: 91 } },
      { match: { by: "name", value: "Weight" }, set: { width: 92 } },
    ],
  };
  const next = withColumnWidth(fields, "weight", 140);
  assert.equal(next.overrides.length, 4);
  assert.deepEqual(next.overrides[3], { match: { by: "name", value: "weight" }, set: { width: 140 } });
  assert.deepEqual(next.overrides.slice(0, 3), fields.overrides);
});

test("withColumnWidth: a panel with no `fields` or no `overrides` gets both members; 512 overrides refuse a new one but accept a change", () => {
  assert.deepEqual(withColumnWidth(undefined, "a", 100), { defaults: {}, overrides: [{ match: { by: "name", value: "a" }, set: { width: 100 } }] });
  assert.deepEqual(withColumnWidth({ defaults: { align: "right" } }, "a", 100).defaults, { align: "right" });
  const full = { defaults: {}, overrides: Array.from({ length: MAX_OVERRIDES }, (_, i) => ({ match: { by: "name", value: `c${i}` }, set: { unit: "none" } })) };
  assert.equal(withColumnWidth(full, "new", 100), null);
  const changed = withColumnWidth(full, "c7", 100);
  assert.equal(changed.overrides.length, MAX_OVERRIDES);
  assert.equal(changed.overrides[7].set.width, 100);
});

test("the override that a drag writes is valid (4.18) and gives the width to the column after the field configuration (9.14)", () => {
  const cols = [{ name: "node", kind: "text", values: ["a", "b"] }, { name: "weight", kind: "number", values: [1, 2] }, { name: "ratio", kind: "number", values: [3, 4] }];
  const fields = toFields(cols);
  const base = baseDisplayNames(fields);
  const spec = withColumnWidth({ defaults: { width: 200 }, overrides: [] }, base[1], 333, orderSet);
  for (const [id, value] of Object.entries(spec.overrides[0].set)) assert.equal(checkProperty(id, value), "", id);
  const out = computeFieldConfig(fields, spec, "table").fields;
  assert.deepEqual(out.map((f) => f.config.width), [200, 333, 200], "only the dragged column leaves the default");
});

test("the column that carries a display name override is found by its base display name, which is what the table writes", () => {
  const cols = [{ name: "weight", kind: "number", values: [1] }];
  const fields = toFields(cols);
  const renamed = { defaults: {}, overrides: [{ match: { by: "name", value: "weight" }, set: { display_name: "Weight (kg)" } }] };
  const spec = withColumnWidth(renamed, baseDisplayNames(fields)[0], 150, orderSet);
  assert.equal(spec.overrides.length, 1, "the same override gets the width");
  const out = computeFieldConfig(fields, spec, "table").fields[0].config;
  assert.equal(out.width, 150);
  assert.equal(out.display_name, "Weight (kg)");
});

test("the draft change: updatePanel with withColumnWidth changes the one panel and nothing else", () => {
  const doc = {
    sections: [{ title: null, collapsed: false, panels: [{ id: 1, type: "table", fields: { defaults: {}, overrides: [] } }, { id: 2, type: "table", fields: { defaults: {}, overrides: [] } }] }],
  };
  const next = updatePanel(doc, 2, (p) => ({ ...p, fields: withColumnWidth(p.fields, "a", 120, orderSet) }));
  assert.deepEqual(next.sections[0].panels[1].fields.overrides, [{ match: { by: "name", value: "a" }, set: { width: 120 } }]);
  assert.deepEqual(next.sections[0].panels[0], doc.sections[0].panels[0]);
  assert.deepEqual(doc.sections[0].panels[1].fields.overrides, [], "the old document does not change");
});

// --- the events of the handle ---------------------------------------------------------------------------------------------------

function event(type, props = {}) {
  const e = new Event(type, { cancelable: true, bubbles: true });
  e.stopped = false;
  const stop = e.stopPropagation.bind(e);
  e.stopPropagation = () => {
    e.stopped = true;
    stop();
  };
  return Object.assign(e, props);
}

// A handle, a document and the functions of the table, with a log of the calls.
function rig(start = 200) {
  const handle = new EventTarget();
  const doc = new EventTarget();
  const log = [];
  const captured = new Set();
  handle.setPointerCapture = (id) => captured.add(id);
  handle.hasPointerCapture = (id) => captured.has(id);
  handle.releasePointerCapture = (id) => {
    captured.delete(id);
    handle.dispatchEvent(event("lostpointercapture"));
  };
  const state = { width: start, dragging: false };
  const resizer = attachResize(handle, {
    width: () => state.width,
    begin: () => {
      state.orig = state.width;
      log.push(["begin"]);
    },
    preview: (w) => {
      state.width = w;
      log.push(["preview", w]);
    },
    revert: () => {
      state.width = state.orig;
      log.push(["revert"]);
    },
    commit: (w, o) => log.push(["commit", w, o.fromKey]),
    fit: () => 321,
    dragging: (on) => {
      state.dragging = on;
    },
  }, doc);
  return { handle, doc, log, state, resizer, captured };
}

const down = (x = 500, extra = {}) => event("pointerdown", { clientX: x, pointerId: 1, pointerType: "mouse", button: 0, ...extra });
const move = (x) => event("pointermove", { clientX: x, pointerId: 1 });
const up = (x) => event("pointerup", { clientX: x, pointerId: 1 });

test("handle: a drag shows the live width, then one commit at the release", () => {
  const r = rig(200);
  const d = down();
  r.handle.dispatchEvent(d);
  assert.equal(d.defaultPrevented, true, "no text selection, no scroll");
  assert.equal(r.state.dragging, true);
  assert.ok(r.captured.has(1), "the pointer is captured");
  r.handle.dispatchEvent(move(530));
  r.handle.dispatchEvent(move(580));
  assert.deepEqual(r.log, [["begin"], ["preview", 230], ["preview", 280]]);
  r.handle.dispatchEvent(up(580));
  assert.equal(r.state.dragging, false);
  assert.deepEqual(r.log.at(-1), ["commit", 280, false]);
  // The release of the capture after `pointerup` gives no second commit.
  r.handle.dispatchEvent(event("lostpointercapture"));
  assert.equal(r.log.filter((l) => l[0] === "commit").length, 1);
  // Moves after the end do nothing.
  r.handle.dispatchEvent(move(700));
  assert.equal(r.log.filter((l) => l[0] === "preview").length, 2);
});

test("handle: the drag stops at 50 px on the left and at 4000 px on the right", () => {
  const r = rig(200);
  r.handle.dispatchEvent(down());
  r.handle.dispatchEvent(move(-9000));
  assert.deepEqual(r.log.at(-1), ["preview", 50]);
  r.handle.dispatchEvent(move(90000));
  assert.deepEqual(r.log.at(-1), ["preview", 4000]);
  r.handle.dispatchEvent(up(90000));
  assert.deepEqual(r.log.at(-1), ["commit", 4000, false]);
});

test("handle: a click with no move, and a drag that ends on its start width, write nothing", () => {
  const r = rig(200);
  r.handle.dispatchEvent(down());
  r.handle.dispatchEvent(up(500));
  assert.deepEqual(r.log, [["begin"], ["revert"]]);
  const s = rig(200);
  s.handle.dispatchEvent(down());
  s.handle.dispatchEvent(move(560));
  s.handle.dispatchEvent(move(500));
  s.handle.dispatchEvent(up(500));
  assert.equal(s.log.some((l) => l[0] === "commit"), false);
  assert.deepEqual(s.log.at(-1), ["revert"]);
  assert.equal(s.state.width, 200);
});

test("handle: Escape during a drag gives the old width back and writes nothing, even after the release", () => {
  const r = rig(200);
  r.handle.dispatchEvent(down());
  r.handle.dispatchEvent(move(600));
  assert.equal(r.state.width, 300);
  const esc = event("keydown", { key: "Escape" });
  r.doc.dispatchEvent(esc);
  assert.equal(esc.defaultPrevented, true);
  assert.equal(r.state.width, 200);
  assert.equal(r.state.dragging, false);
  assert.equal(r.captured.size, 0, "the capture is released");
  r.handle.dispatchEvent(up(600));
  r.handle.dispatchEvent(move(650));
  assert.equal(r.log.some((l) => l[0] === "commit"), false);
  assert.deepEqual(r.log.filter((l) => l[0] === "revert").length, 1);
  // Escape with no drag does nothing.
  const again = event("keydown", { key: "Escape" });
  r.doc.dispatchEvent(again);
  assert.equal(again.defaultPrevented, false);
});

test("handle: a pointercancel works as Escape; a right button and a second pointer down do nothing", () => {
  const r = rig(200);
  r.handle.dispatchEvent(down(500, { button: 2 }));
  assert.equal(r.log.length, 0);
  r.handle.dispatchEvent(down());
  r.handle.dispatchEvent(down(520));
  assert.equal(r.log.filter((l) => l[0] === "begin").length, 1);
  r.handle.dispatchEvent(move(560));
  r.handle.dispatchEvent(event("pointercancel", { pointerId: 1 }));
  assert.equal(r.state.width, 200);
  assert.equal(r.log.some((l) => l[0] === "commit"), false);
  // A touch pointer has no button test.
  const t = rig(200);
  t.handle.dispatchEvent(down(500, { pointerType: "touch", button: -1 }));
  assert.equal(t.log[0][0], "begin");
});

test("handle: the keys Left and Right commit a step of 10 px, with Shift 50 px; Left at the minimum does nothing", () => {
  const r = rig(200);
  const key = (k, shiftKey = false) => {
    const e = event("keydown", { key: k, shiftKey });
    r.handle.dispatchEvent(e);
    return e;
  };
  assert.equal(key("ArrowRight").defaultPrevented, true);
  assert.deepEqual(r.log.at(-1), ["commit", 210, true]);
  key("ArrowRight", true);
  assert.deepEqual(r.log.at(-1), ["commit", 260, true]);
  key("ArrowLeft");
  assert.deepEqual(r.log.at(-1), ["commit", 250, true]);
  const n = r.log.length;
  assert.equal(key("ArrowUp").defaultPrevented, false, "another key keeps its meaning");
  assert.equal(r.log.length, n);
  const low = rig(50);
  low.handle.dispatchEvent(event("keydown", { key: "ArrowLeft" }));
  assert.equal(low.log.length, 0);
  const high = rig(4000);
  high.handle.dispatchEvent(event("keydown", { key: "ArrowRight", shiftKey: true }));
  assert.equal(high.log.length, 0);
});

test("handle: a double click fits the column to its content; the same width writes nothing", () => {
  const r = rig(200);
  r.handle.dispatchEvent(event("dblclick"));
  assert.deepEqual(r.log, [["preview", 321], ["commit", 321, false]]);
  const same = rig(321);
  same.handle.dispatchEvent(event("dblclick"));
  assert.equal(same.log.length, 0);
});

test("handle: a click on the handle does not reach the header (no sort); destroy removes the listener of Escape", () => {
  const r = rig(200);
  const click = event("click");
  r.handle.dispatchEvent(click);
  assert.equal(click.stopped, true);
  r.handle.dispatchEvent(down());
  r.resizer.destroy();
  r.doc.dispatchEvent(event("keydown", { key: "Escape" }));
  assert.equal(r.state.width, 200);
  assert.equal(r.log.some((l) => l[0] === "revert"), false, "the destroyed handle does not react");
});
