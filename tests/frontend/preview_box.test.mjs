// SPDX-License-Identifier: MIT OR Apache-2.0
// The loading preview of the family `box` (9.11): web/js/preview/box.js. It draws the plot box and no other shape, for the four types that use it.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { DATA, EXACT } from "../../web/js/preview/common.js";
import { loadFamily, previewOf, skeletonKind } from "../../web/js/preview/index.js";

const TYPES = ["status", "treemap", "service_graph", "xyzchart"];
const source = readFileSync(new URL("../../web/js/preview/index.js", import.meta.url), "utf8");
const BAD = { by: "regex", value: "(" };
const panel = (type, overrides = []) => ({ id: 1, type, options: {}, fields: { defaults: {}, overrides: overrides.map((m) => ({ match: m, properties: [] })) } });

test("the four types have the family box, and the registry imports it with a quoted path", () => {
  for (const type of TYPES) assert.equal(skeletonKind(type), "box", type);
  assert.ok(source.includes('import("./box.js")'));
  assert.ok(!/^import .* from "\.\/box\.js"/m.test(source), "no static import");
});

test("a type gives the plot box and no other shape", async () => {
  await loadFamily("box");
  for (const type of TYPES) {
    const out = previewOf(panel(type), { w: 300, h: 180 }, {}, {});
    assert.equal(out.family, "box", type);
    assert.equal(out.elements.length, 1, `${type}: one node`);
    const [plot] = out.elements;
    assert.equal(plot.c, "skel__box", type);
    assert.deepEqual(plot.k, [], `${type}: no child`);
    assert.deepEqual(plot.v, {}, `${type}: no size in the node`);
    assert.equal(plot.a["data-skel-part"], "plot", type);
    assert.equal(plot.a["data-skel-class"], EXACT, type);
    assert.deepEqual(out.bounds, { plotW: { kind: EXACT, value: 300 }, plotH: { kind: EXACT, value: 180 } }, type);
    assert.deepEqual(out.notes, ["box"], type);
  }
});

test("the box has the size of the box that the registry gives", async () => {
  await loadFamily("box");
  const out = previewOf(panel("treemap"), { w: 41, h: 7 }, {}, {});
  assert.deepEqual(out.bounds, { plotW: { kind: EXACT, value: 41 }, plotH: { kind: EXACT, value: 7 } });
});

test("a warning line comes before the plot box, and the height of the box is then data", async () => {
  await loadFamily("box");
  for (const type of TYPES) {
    const out = previewOf(panel(type, [BAD]), { w: 300, h: 180 }, {}, {});
    assert.equal(out.elements.length, 2, type);
    assert.equal(out.elements[0].a["data-skel-part"], "warning", type);
    assert.equal(out.elements[1].a["data-skel-part"], "plot", type);
    assert.deepEqual(out.bounds.plotW, { kind: EXACT, value: 300 }, type);
    assert.equal(out.bounds.plotH.kind, DATA, type);
    assert.deepEqual(out.notes, ["box", "warning"], type);
  }
});

test("the module has no text from data, no timer and no size in px", () => {
  const code = readFileSync(new URL("../../web/js/preview/box.js", import.meta.url), "utf8").replace(/\/\/.*$/gm, "");
  assert.ok(!/setTimeout|setInterval|innerHTML|\bpx\b/.test(code));
});
