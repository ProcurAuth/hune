// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-118 (9.19m section 7, 4.35): the cost of the layout. A graph of 200 nodes and 1,000 edges from a fixed seed takes 50 ms or less, and the
// layout reads at most GRAPH_PASSES x 2 x 1,000 neighbours: no step is quadratic in the edges.
import test from "node:test";
import { timingTest } from "./timing.mjs";
import assert from "node:assert/strict";
import { GRAPH_PASSES, MAX_GRAPH_EDGES, MAX_GRAPH_NODES, layoutGraph } from "../../web/js/graph_model.js";

function capGraph(nodes, edges) {
  let seed = 7;
  const next = () => (seed = (seed * 1664525 + 1013904223) % 4294967296) / 4294967296;
  const set = new Set();
  while (set.size < edges) {
    const a = Math.floor(next() * nodes);
    const b = Math.floor(next() * nodes);
    if (a !== b) set.add(`n${String(a).padStart(3, "0")}\u0000n${String(b).padStart(3, "0")}`);
  }
  return [...set].map((e) => e.split("\u0000"));
}

timingTest("FE-118: the layout of the cap takes 50 ms or less and reads a bounded number of neighbours", () => {
  const edges = capGraph(MAX_GRAPH_NODES, MAX_GRAPH_EDGES);
  assert.equal(edges.length, 1000);
  let best = Infinity;
  let stats;
  for (let i = 0; i < 7; i++) {
    stats = { reads: 0 };
    const t0 = performance.now();
    const r = layoutGraph(edges, stats);
    best = Math.min(best, performance.now() - t0);
    assert.equal(r.nodes.length, 200);
  }
  console.log(`FE-118: best of 7 = ${best.toFixed(1)} ms, neighbour reads = ${stats.reads}`);
  assert.ok(best <= 50, `the layout of the cap took ${best} ms`);
  assert.ok(stats.reads <= GRAPH_PASSES * 2 * MAX_GRAPH_EDGES, `reads ${stats.reads}`);
});

test("FE-118: the neighbour reads grow in proportion to the edges", () => {
  const a = { reads: 0 };
  const b = { reads: 0 };
  layoutGraph(capGraph(100, 250), a);
  layoutGraph(capGraph(200, 500), b);
  assert.ok(b.reads <= 2.4 * a.reads, `${a.reads} then ${b.reads}`);
  assert.ok(a.reads > 0);
});
