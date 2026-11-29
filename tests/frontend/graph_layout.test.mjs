// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-115 (9.19m, 4.33k): the layered layout of the service graph. The vectors give the ranks, the slots, the components and the coordinates.
// The result is the same for each order of the edges, because the layout is a function of the set of edges.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { GRAPH_COMP_GAP, GRAPH_LAYER_GAP, GRAPH_PASSES, GRAPH_SLOT_GAP, layoutGraph, cmp } from "../../web/js/graph_model.js";

const v = JSON.parse(readFileSync(new URL("./vectors/FE-115-service-graph.json", import.meta.url), "utf8"));

// A small generator with a fixed seed: the same shuffles in each run.
function rng(seed) {
  let s = seed;
  return () => (s = (s * 1664525 + 1013904223) % 4294967296) / 4294967296;
}
function shuffled(list, next) {
  const out = [...list];
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(next() * (i + 1));
    [out[i], out[j]] = [out[j], out[i]];
  }
  return out;
}
const summary = (r) => ({ nodes: r.nodes.map((n) => [n.id, n.rank, n.slot, n.comp, n.x, n.y]), reversed: r.reversed });

test("FE-115: the constants are the constants of 9.19m", () => {
  assert.deepEqual({ GRAPH_PASSES, GRAPH_LAYER_GAP, GRAPH_SLOT_GAP, GRAPH_COMP_GAP }, v.constants);
});

test("FE-115: each vector gives its ranks, slots, components and coordinates", () => {
  assert.equal(v.cases.length, 9);
  for (const c of v.cases) {
    const r = layoutGraph(c.edges);
    assert.deepEqual(summary(r), { nodes: c.nodes, reversed: c.reversed }, c.id);
  }
});

test("FE-115: the result does not depend on the order of the edges", () => {
  const next = rng(20251129);
  for (const c of v.cases) {
    const want = summary(layoutGraph(c.edges));
    assert.deepEqual(summary(layoutGraph([...c.edges].reverse())), want, `${c.id} reversed`);
    for (let k = 0; k < 20; k++) assert.deepEqual(summary(layoutGraph(shuffled(c.edges, next))), want, `${c.id} shuffle ${k}`);
  }
});

test("FE-115: the ids sort by code unit, a larger component comes first, and a back edge keeps its direction", () => {
  assert.equal(cmp("B", "a"), -1);
  assert.equal(cmp("a", "B"), 1);
  assert.equal(cmp("a", "a"), 0);
  const g6 = layoutGraph(v.cases.find((c) => c.id === "G6").edges);
  assert.deepEqual(g6.nodes.map((n) => n.comp), [0, 0, 0, 1, 1]);
  assert.equal(g6.components, 2);
  const g5 = layoutGraph(v.cases.find((c) => c.id === "G5").edges);
  assert.deepEqual(g5.reversed, [["c", "a"]]);
  assert.equal(g5.layers, 3);
});

test("FE-115: every coordinate is a whole number and every node of a layer has its own slot", () => {
  const next = rng(7);
  for (let round = 0; round < 25; round++) {
    const n = 2 + Math.floor(next() * 12);
    const set = new Set();
    for (let k = 0; k < n * 2; k++) {
      const a = Math.floor(next() * n);
      const b = Math.floor(next() * n);
      if (a !== b && !set.has(`${a}>${b}`)) set.add(`${a}>${b}`);
    }
    const edges = [...set].map((s) => s.split(">").map((x) => `n${x}`));
    if (!edges.length) continue;
    const r = layoutGraph(edges);
    const seen = new Set();
    for (const node of r.nodes) {
      assert.ok(Number.isInteger(node.x) && Number.isInteger(node.y), JSON.stringify(node));
      const key = `${node.comp}/${node.rank}/${node.slot}`;
      assert.ok(!seen.has(key), key);
      seen.add(key);
    }
    assert.equal(r.nodes.length, new Set(edges.flat()).size);
  }
});
