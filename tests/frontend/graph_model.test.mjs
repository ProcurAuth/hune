// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-116 (9.19m sections 1 and 3): the model of the frame of the service graph. The choice of the fields, each error text, the order of the
// checks of a row, the duplicate edge with ids that hold separator characters, the value of a node and the cut of a data text.
import test from "node:test";
import assert from "node:assert/strict";
import { cutMessage, degrees, graphFields, nodeValues, readGraph } from "../../web/js/graph_model.js";

const text = (name, values) => ({ name, kind: "text", values, labels: null, config: {} });
const num = (name, values) => ({
  name, kind: "number", labels: null, config: {},
  values: Float64Array.from(values.map((x) => (x === null ? NaN : x))), nulls: Uint8Array.from(values.map((x) => (x === null ? 1 : 0))),
});
const numText = (name, values) => ({
  name, kind: "number_text", labels: null, config: {}, values, num: Float64Array.from(values.map((x) => (x === null ? NaN : parseFloat(x)))),
  nulls: Uint8Array.from(values.map((x) => (x === null ? 1 : 0))),
});
const O = { source_field: null, target_field: null, color_field: null, label_field: null };
const names = (fields) => fields.map((f) => f.name);

function read(fields, o = O) {
  const which = graphFields(fields, names(fields), o);
  assert.ok(!which.error, which.error);
  return readGraph(fields, names(fields), fields[0].values.length, which);
}

test("FE-116: the default names are source and target, in lower case, by the name or the display name", () => {
  const f = [text("n", ["x"]), text("Source", ["a"]), text("TARGET", ["b"])];
  assert.deepEqual(graphFields(f, names(f), O), { source: 1, target: 2, color: -1, label: -1, width: -1 });
  const display = [text("a", ["a"]), text("b", ["b"])];
  assert.deepEqual(graphFields(display, ["source", "Target"], O), { source: 0, target: 1, color: -1, label: -1, width: -1 });
  const chosen = [text("caller", ["a"]), text("callee", ["b"]), num("errors", [1]), text("calls", ["1"])];
  const o = { source_field: "caller", target_field: "callee", color_field: "errors", label_field: "calls" };
  assert.deepEqual(graphFields(chosen, names(chosen), o), { source: 0, target: 1, color: 2, label: 3, width: -1 });
});

test("FE-116: each error of the fields has its exact text", () => {
  const f = [text("a", ["x"]), text("target", ["y"])];
  assert.equal(graphFields(f, names(f), O).error, "The data has no source field: name it source, or choose the field in the options.");
  const g = [text("source", ["x"]), text("b", ["y"])];
  assert.equal(graphFields(g, names(g), O).error, "The data has no target field: name it target, or choose the field in the options.");
  const h = [text("source", ["x"]), text("target", ["y"])];
  assert.equal(graphFields(h, names(h), { ...O, source_field: "nope" }).error, "No field has the name nope.");
  assert.equal(graphFields(h, names(h), { ...O, color_field: "nope" }).error, "No field has the name nope.");
  assert.equal(graphFields(h, names(h), { ...O, label_field: "nope" }).error, "No field has the name nope.");
  const k = [num("source", [1]), text("target", ["y"])];
  assert.equal(graphFields(k, names(k), O).error, "The field source must be a text field. Its kind is number.");
  const c = [text("source", ["x"]), text("target", ["y"]), text("e", ["1"])];
  assert.equal(graphFields(c, names(c), { ...O, color_field: "e" }).error, "The field e must be a number field. Its kind is text.");
  assert.equal(
    graphFields(h, names(h), { ...O, source_field: "target" }).error,
    "The source field and the target field are the same field: target.",
  );
});

test("FE-116: a row is checked in the order empty, loop, second edge, value, and the first failure stops", () => {
  const f = (s, t, e) => [text("source", s), text("target", t), num("e", e)];
  const o = { ...O, color_field: "e" };
  const fail = (fields, want) => assert.equal(read(fields, o).error, want);
  fail(f(["a", ""], ["b", "c"], [1, 1]), "Row 2: the field source is empty.");
  fail(f(["a", "b"], ["b", null], [1, 1]), "Row 2: the field target is empty.");
  fail(f(["a", "a"], ["b", "a"], [1, 1]), "Row 2: the edge a -> a goes from a node to itself.");
  fail(f(["a", "b", "a"], ["b", "c", "b"], [1, 1, 1]), "Row 3: the edge a -> b is a second edge. Row 1 has it.");
  fail(f(["a", "b"], ["b", "c"], [1, NaN]), "Row 2: the field e has the value NaN. It is not a number.");
  fail(f(["a"], ["b"], [Infinity]), "Row 1: the field e has the value Infinity. It is not a number.");
  // The row 1 has two faults: the empty id comes first.
  fail(f([""], [""], [NaN]), "Row 1: the field source is empty.");
  // Two faults in two rows: the first row stops.
  fail(f(["a", "x"], ["a", "x"], [1, NaN]), "Row 1: the edge a -> a goes from a node to itself.");
  const nt = [text("source", ["a", "b"]), text("target", ["b", "c"]), numText("e", ["1.5", "1e3"])];
  assert.equal(read(nt, o).error, "Row 2: the field e has the value 1e3. It is not a number.");
  const ok = [text("source", ["a"]), text("target", ["b"]), numText("e", ["-2.5"])];
  assert.equal(read(ok, o).edges[0].value, -2.5);
});

test("FE-116: a second edge is found with nested maps, never with a joined key", () => {
  // These pairs give the same text when the two ids join with a separator: none of them is a second edge.
  const pairs = [["a", "b->c"], ["a->b", "c"], ["a,b", "c"], ["a", "b,c"], ["a\u0000b", "c"], ["a", "b\u0000c"], ["a b", "c"], ["a", "b c"]];
  const f = [text("source", pairs.map((p) => p[0])), text("target", pairs.map((p) => p[1]))];
  const r = read(f);
  assert.equal(r.edges.length, pairs.length, JSON.stringify(r));
  // The same pair two times is a second edge.
  const g = [text("source", ["a->b", "x", "a->b"]), text("target", ["c", "y", "c"])];
  assert.equal(read(g).error, "Row 3: the edge a->b -> c is a second edge. Row 1 has it.");
  // Two ids that differ by case are two nodes.
  const h = [text("source", ["A", "a"]), text("target", ["b", "b"])];
  assert.deepEqual(read(h).ids, ["A", "a", "b"]);
});

test("FE-116: the rows are counted before an id is read, and the ids are counted after the rows", () => {
  const big = (n, f) => [text("source", Array.from({ length: n }, (_, i) => f(i)[0])), text("target", Array.from({ length: n }, (_, i) => f(i)[1]))];
  // 1,001 rows: the message comes first, and the faults of the rows are not read (an empty id on the row 1 shows nothing).
  const rows = big(1001, (i) => (i === 0 ? ["", "x"] : [`s${i}`, `t${i}`]));
  assert.deepEqual(read(rows).limit, { kind: "edges", n: 1001 });
  // 1,000 rows with 201 ids.
  const chain = big(200, (i) => [`n${i}`, `n${i + 1}`]);
  assert.deepEqual(read(chain).limit, { kind: "nodes", n: 201 });
  // 1,000 rows and 200 ids are at the caps: they read.
  const pairs = [];
  for (let a = 0; a < 200; a++) for (let step = 1; step <= 5; step++) pairs.push([`n${a}`, `n${(a + step) % 200}`]);
  const at = read(big(1000, (i) => pairs[i]));
  assert.equal(at.limit, undefined);
  assert.equal(at.edges.length, 1000);
  assert.equal(at.ids.length, 200);
});

test("FE-116: the value of a node is the largest value of its incoming edges, and a null value does not count", () => {
  const f = [text("source", ["a", "b", "c", "a"]), text("target", ["x", "x", "y", "z"]), num("e", [2, 5, null, 0])];
  const r = read(f, { ...O, color_field: "e" });
  const values = nodeValues(r.edges);
  assert.equal(values.get("x"), 5);
  assert.equal(values.has("y"), false, "only a null value: no value");
  assert.equal(values.get("z"), 0, "zero is a value");
  assert.equal(values.has("a"), false, "no incoming edge: no value");
  const d = degrees(r.edges);
  assert.equal(d.inCount.get("x"), 2);
  assert.equal(d.outCount.get("a"), 2);
  const negative = read([text("source", ["a"]), text("target", ["b"]), num("e", [-3])], { ...O, color_field: "e" });
  assert.equal(nodeValues(negative.edges).get("b"), -3);
  // With no colour field no edge has a value.
  assert.equal(nodeValues(read(f).edges).size, 0);
});

test("FE-116: a text of the data in a message is cut at 120 characters", () => {
  assert.equal(cutMessage("a".repeat(120)).length, 120);
  assert.equal(cutMessage("a".repeat(500)).length, 120);
  assert.equal(Array.from(cutMessage("\u{1F600}".repeat(130))).length, 120);
  const f = [text("source", ["x".repeat(300)]), text("target", ["x".repeat(300)])];
  assert.ok(read(f).error.length < 300);
});
