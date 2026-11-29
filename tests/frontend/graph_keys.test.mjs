// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-119 (9.19m sections 4 and 6): the keys, the names and the texts of the service graph. The target of each key on the vectors G4, G5 and G7,
// the cut of an id at 24 code points, the name of the region and of a node, and the size of the picture.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { cutLabel, graphName, graphSize, layoutGraph, neighbourSets, nextNode, nodeCentre, nodeName } from "../../web/js/graph_model.js";

const v = JSON.parse(readFileSync(new URL("./vectors/FE-115-service-graph.json", import.meta.url), "utf8"));
const caseOf = (id) => v.cases.find((c) => c.id === id);
function model(id) {
  const edges = caseOf(id).edges;
  const layout = layoutGraph(edges);
  const list = edges.map(([source, target]) => ({ source, target }));
  return { nodes: layout.nodes, sets: neighbourSets(layout.nodes, list), at: (name) => layout.nodes.findIndex((n) => n.id === name), layout };
}
const goes = (m, from, key) => {
  const j = nextNode(m.nodes, m.sets, m.at(from), key);
  return j < 0 ? null : m.nodes[j].id;
};

test("FE-119: the keys on the vector G4 follow the slots and the ranks", () => {
  const m = model("G4");
  // gateway(0,0) orders(1,0) users(1,1) billing(2,0) db1(2,1)
  assert.equal(goes(m, "orders", "ArrowDown"), "users");
  assert.equal(goes(m, "users", "ArrowUp"), "orders");
  assert.equal(goes(m, "orders", "ArrowUp"), null);
  assert.equal(goes(m, "db1", "ArrowDown"), null);
  assert.equal(goes(m, "gateway", "ArrowRight"), "orders", "the lowest slot among the neighbours of the next rank");
  assert.equal(goes(m, "orders", "ArrowRight"), "billing");
  assert.equal(goes(m, "users", "ArrowRight"), "db1");
  assert.equal(goes(m, "db1", "ArrowLeft"), "orders", "two neighbours of the same rank: the lowest slot");
  assert.equal(goes(m, "orders", "ArrowLeft"), "gateway");
  assert.equal(goes(m, "gateway", "ArrowLeft"), null);
  assert.equal(goes(m, "billing", "ArrowRight"), null);
  assert.equal(goes(m, "orders", "Home"), "gateway");
  assert.equal(goes(m, "orders", "End"), "db1");
  for (const key of ["Tab", "Enter", "a", "PageDown"]) assert.equal(goes(m, "orders", key), null, key);
});

test("FE-119: a back edge counts as a neighbour in the direction of the picture", () => {
  const m = model("G5");
  // a(0) b(1) c(2) in a chain on the picture; the edge c -> a is a back edge
  assert.equal(goes(m, "a", "ArrowRight"), "b");
  assert.equal(goes(m, "c", "ArrowLeft"), "b", "the highest lower rank among the neighbours b and a");
  assert.equal(goes(m, "a", "ArrowLeft"), null);
  assert.equal(goes(m, "c", "ArrowRight"), null);
});

test("FE-119: the keys on the vector G7 and the order of the nodes in a layer", () => {
  const m = model("G7");
  // layer 0: a c b (slots 0 1 2); layer 1: y x
  assert.equal(goes(m, "a", "ArrowDown"), "c");
  assert.equal(goes(m, "c", "ArrowDown"), "b");
  assert.equal(goes(m, "b", "ArrowDown"), null);
  assert.equal(goes(m, "c", "ArrowRight"), "y", "c has the neighbours y and x of the same rank: the lowest slot");
  assert.equal(goes(m, "x", "ArrowLeft"), "c", "x has the neighbours b and c: the lowest slot");
});

test("FE-119: the keys stay inside the component", () => {
  const m = model("G6");
  assert.equal(goes(m, "z", "ArrowDown"), null);
  assert.equal(goes(m, "a", "ArrowUp"), null);
  assert.equal(goes(m, "x", "Home"), "x");
  assert.equal(goes(m, "x", "End"), "b");
});

test("FE-119: an id of more than 24 code points is cut to 23 and the character U+2026", () => {
  assert.equal(cutLabel("abc"), "abc");
  assert.equal(cutLabel("a".repeat(24)), "a".repeat(24));
  assert.equal(cutLabel("a".repeat(25)), `${"a".repeat(23)}…`);
  assert.equal(cutLabel("\u{1F600}".repeat(30)), `${"\u{1F600}".repeat(23)}…`);
  assert.equal(Array.from(cutLabel("x".repeat(1000))).length, 24);
});

test("FE-119: the names of the region and of a node", () => {
  assert.equal(graphName("Calls", 5, 5), "Calls, graph with 5 nodes and 5 edges");
  assert.equal(graphName("Calls", 2, 1), "Calls, graph with 2 nodes and 1 edge");
  assert.equal(graphName("", 2, 1), "Untitled, graph with 2 nodes and 1 edge");
  assert.equal(graphName("T", 1000, 1000), "T, graph with 1,000 nodes and 1,000 edges");
  assert.equal(nodeName("orders", "5 %", 1, 2, true), "orders, 5 %, 1 in, 2 out");
  assert.equal(nodeName("orders", null, 0, 2, true), "orders, no value, 0 in, 2 out");
  assert.equal(nodeName("orders", "", 0, 2, true), "orders, no value, 0 in, 2 out");
  assert.equal(nodeName("orders", "5 %", 1, 2, false), "orders, 1 in, 2 out");
});

test("FE-119: the size of the picture and the centre of a node follow the pads", () => {
  const g4 = layoutGraph(caseOf("G4").edges);
  assert.deepEqual(graphSize(g4), { width: 3 * 176, height: 72 + 32 + 72 });
  const centres = Object.fromEntries(g4.nodes.map((n) => [n.id, nodeCentre(n)]));
  assert.deepEqual(centres.gateway, { x: 88, y: 68 });
  assert.deepEqual(centres.orders, { x: 264, y: 32 });
  assert.deepEqual(centres.users, { x: 264, y: 104 });
  assert.deepEqual(centres.billing, { x: 440, y: 32 });
  assert.deepEqual(centres.db1, { x: 440, y: 104 });
});
