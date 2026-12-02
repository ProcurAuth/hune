// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-133 (9.19m sections 1a, 2a and 4): the nodes frame of the service graph, the bands of the groups, the forced columns and their titles,
// the width of an edge and the fit to the width. The model checks each error text and the order of the checks, and the layout checks the
// order of the bands, the places and the boxes. A render on a fake DOM checks the text, the card, the names and the layers of the picture.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { FakeNode, installFakeDom } from "./fake_dom.mjs";
import {
  GRAPH_BAND_GAP, GRAPH_BAND_TOP, GRAPH_HEAD, GRAPH_MIN_SCALE, GRAPH_PAD_TOP, MAX_GRAPH_NODES, bandBoxes, edgeWidth, graphFields, graphSize, layoutGraph,
  nodeFields, readGraph, readNodes,
} from "../../web/js/graph_model.js";

const text = (name, values) => ({ name, kind: "text", values, labels: null, config: {} });
const num = (name, values) => ({
  name, kind: "number", labels: null, config: {},
  values: Float64Array.from(values.map((x) => (x === null ? NaN : x))), nulls: Uint8Array.from(values.map((x) => (x === null ? 1 : 0))),
});
const names = (fields) => fields.map((f) => f.name);
const O = { source_field: null, target_field: null, color_field: null, label_field: null };

function nodesOf(fields, color = null) {
  const at = nodeFields(fields, names(fields), color);
  assert.ok(!at.error, at.error);
  return readNodes(fields, names(fields), fields[0].values.length, at);
}

test("FE-133: the fields of the nodes frame have fixed names, and the list is closed", () => {
  const f = [text("ID", ["a"]), text("Title", ["A"]), text("group", ["g"]), num("rank", [0]), text("rank_title", ["first"]), num("errors", [1])];
  assert.deepEqual(nodeFields(f, names(f), "errors"), { id: 0, title: 1, group: 2, rank: 3, rank_title: 4, color: 5 });
  // A display name in lower case counts too, as for `source`.
  assert.deepEqual(nodeFields([text("n", ["a"])], ["Id"], null), { id: 0, title: -1, group: -1, rank: -1, rank_title: -1, color: -1 });
  const err = (fields, color = null, shown = names(fields)) => nodeFields(fields, shown, color).error;
  assert.equal(err([text("id", ["a"]), text("titel", ["x"])]), "The nodes frame has the field titel. Its fields can be id, title, group, rank and rank_title.");
  assert.equal(err([text("id", ["a"]), num("errors_pct", [1])], "errors"), "The nodes frame has the field errors_pct. Its fields can be id, title, group, rank, rank_title and errors.");
  assert.equal(err([text("id", ["a"]), text("ID", ["b"])]), "The nodes frame has two fields id.");
  assert.equal(err([text("title", ["a"])]), "The nodes frame has no field id.");
  assert.equal(err([num("id", [1])]), "The field id of the nodes frame must be a text field. Its kind is number.");
  assert.equal(err([text("id", ["a"]), text("rank", ["1"])]), "The field rank of the nodes frame must be a number field. Its kind is text.");
  assert.equal(err([text("id", ["a"]), text("e", ["x"])], "e"), "The field e of the nodes frame must be a number field. Its kind is text.");
  assert.equal(err([text("id", ["a"]), text("rank_title", ["x"])]), "The field rank_title of the nodes frame needs the field rank.");
  // The order of the checks: an unknown name comes before a missing id.
  assert.equal(err([text("x", ["a"])]), "The nodes frame has the field x. Its fields can be id, title, group, rank and rank_title.");
});

test("FE-133: each error of a row of the nodes frame has its exact text, in the order of the checks", () => {
  const read = (fields, color = null) => nodesOf(fields, color);
  assert.equal(read([text("id", ["a", ""])]).error, "Row 2 of the nodes: the field id is empty.");
  assert.equal(read([text("id", ["a", null])]).error, "Row 2 of the nodes: the field id is empty.");
  assert.equal(read([text("id", ["a", "b", "a"])]).error, "Row 3 of the nodes: the node a is a second node. Row 1 has it.");
  assert.equal(read([text("id", ["a"]), num("rank", [null])]).error, "Row 1 of the nodes: the field rank is empty.");
  for (const bad of [1.5, -1, 200, 1e9]) {
    assert.equal(read([text("id", ["a"]), num("rank", [bad])]).error, `Row 1 of the nodes: the field rank has the value ${bad}. A rank is a whole number from 0 to 199.`);
  }
  assert.ok(!read([text("id", ["a", "b"]), num("rank", [0, 199])]).error, "0 and 199 are ranks");
  assert.equal(read([text("id", ["a", "b"]), num("rank", [1, 1]), text("rank_title", ["Hune", "Pods"])]).error,
    "Row 2 of the nodes: the rank 1 has the title Pods. Row 1 gives it the title Hune.");
  // The empty text and null are the same title.
  assert.ok(!read([text("id", ["a", "b"]), num("rank", [1, 1]), text("rank_title", ["", null])]).error);
  assert.equal(read([text("id", ["a"]), num("e", [NaN])], "e").error, "Row 1 of the nodes: the field e has the value NaN. It is not a number.");
  // The checks of one row come in order: the id before the rank.
  assert.equal(read([text("id", [""]), num("rank", [null])]).error, "Row 1 of the nodes: the field id is empty.");
});

test("FE-133: the nodes, their titles, groups, ranks and values, and the titles of the columns", () => {
  const r = nodesOf([text("id", ["a", "b", "c"]), text("title", ["Alpha", "", null]), text("group", ["n1", "", "n2"]), num("rank", [0, 2, 2]),
    text("rank_title", ["Edge", "", ""]), num("e", [1, null, 7])], "e");
  assert.deepEqual(r.nodes.map((n) => [n.id, n.title, n.group, n.rank, n.value]), [["a", "Alpha", "n1", 0, 1], ["b", null, null, 2, null], ["c", null, "n2", 2, 7]]);
  assert.deepEqual(r.titles, ["Edge", "", ""], "a rank with no node has no title");
  assert.deepEqual(nodesOf([text("id", ["a"])]).titles, [], "no rank field: no column");
});

test("FE-133: the rows of the nodes frame are counted before a value is read", () => {
  const ids = Array.from({ length: MAX_GRAPH_NODES + 1 }, () => "");
  const f = [text("id", ids)];
  assert.deepEqual(readNodes(f, names(f), ids.length, nodeFields(f, names(f), null)), { limit: { kind: "nodes", n: 201 } });
});

test("FE-133: an edge that names a node with no row is an error, and a node with no edge is a node", () => {
  const edges = [text("source", ["a", "a"]), text("target", ["b", "z"])];
  const which = graphFields(edges, names(edges), O);
  const known = new Map([["a", {}], ["b", {}], ["idle", {}]]);
  assert.equal(readGraph(edges, names(edges), 2, which, known).error, "Row 2: the edge a -> z names the node z, and the nodes frame has no row for it.");
  const ok = readGraph(edges.map((f) => ({ ...f, values: f.values.slice(0, 1) })), names(edges), 1, which, known);
  assert.deepEqual(ok.ids, ["a", "b", "idle"]);
  const layout = layoutGraph(ok.edges.map((e) => [e.source, e.target]), undefined, { ids: ok.ids });
  assert.deepEqual(layout.nodes.map((n) => [n.id, n.comp]), [["a", 0], ["b", 0], ["idle", 1]], "a node with no edge is a component of one node");
});

test("FE-133: the width of an edge follows the rule of ClickHouse Dash, and a negative width is an error", () => {
  assert.equal(edgeWidth(null, 10), 1.25);
  assert.equal(edgeWidth(0, 10), 1.25);
  assert.equal(edgeWidth(5, 0), 1.25);
  assert.equal(edgeWidth(10, 10), 3.5);
  assert.equal(edgeWidth(2.5, 10), 1.25 + 2.25 * 0.5);
  const f = [text("source", ["a", "b"]), text("target", ["b", "c"]), num("rps", [3, -1])];
  const which = graphFields(f, names(f), { ...O, width_field: "rps" });
  assert.equal(which.width, 2);
  assert.equal(readGraph(f, names(f), 2, which).error, "Row 2: the field rps has the value -1. A width needs a value of 0 or more.");
  assert.equal(graphFields(f, names(f), { ...O, width_field: "nope" }).error, "No field has the name nope.");
  assert.equal(graphFields(f, names(f), { ...O, width_field: "source" }).error, "The field source must be a number field. Its kind is text.");
  const g = [text("source", ["a"]), text("target", ["b"]), num("rps", [NaN])];
  g[2].nulls = Uint8Array.from([0]);
  assert.equal(readGraph(g, names(g), 1, graphFields(g, names(g), { ...O, width_field: "rps" })).error, "Row 1: the field rps has the value NaN. It is not a number.");
});

test("FE-133: a forced rank places each node in its column, keeps an empty column and lists a backward edge", () => {
  const rank = new Map([["traefik", 0], ["hune", 2], ["ch", 3], ["back", 1]]);
  const layout = layoutGraph([["traefik", "hune"], ["hune", "ch"], ["ch", "back"]], undefined, { ids: [...rank.keys()], rank });
  assert.deepEqual(layout.nodes.map((n) => [n.id, n.rank, n.x]), [["traefik", 0, 0], ["back", 1, 176], ["hune", 2, 352], ["ch", 3, 528]]);
  assert.equal(layout.layers, 4);
  assert.deepEqual(layout.reversed, [["ch", "back"]]);
  // A rank with no node keeps its column: the width counts the last rank.
  const gap = layoutGraph([["a", "b"]], undefined, { rank: new Map([["a", 0], ["b", 3]]) });
  assert.equal(graphSize(gap).width, 4 * 176);
});

test("FE-133: the bands of the groups: the nodes with no group first, then the groups in the order of their names, and a slot counts across the bands", () => {
  const group = new Map([["traefik", null], ["hune-a", "node-b"], ["hune-b", "node-a"], ["ch-a", "node-b"], ["ch-b", "node-a"], ["s3", null]]);
  const rank = new Map([["traefik", 0], ["hune-a", 1], ["hune-b", 1], ["ch-a", 2], ["ch-b", 2], ["s3", 3]]);
  const edges = [["traefik", "hune-a"], ["traefik", "hune-b"], ["hune-a", "ch-a"], ["hune-b", "ch-b"], ["ch-a", "s3"], ["ch-b", "s3"]];
  const layout = layoutGraph(edges, undefined, { ids: [...group.keys()], rank, group, head: GRAPH_HEAD });
  assert.deepEqual(layout.bands.map((b) => b.name), [null, "node-a", "node-b"]);
  assert.deepEqual(layout.nodes.map((n) => [n.id, n.band, n.rank, n.slot, n.comp, n.x, n.y]), [
    ["traefik", 0, 0, 0, 0, 0, 0], ["s3", 0, 3, 0, 0, 528, 0],
    ["hune-b", 1, 1, 0, 0, 176, GRAPH_BAND_GAP], ["ch-b", 1, 2, 0, 0, 352, GRAPH_BAND_GAP],
    ["hune-a", 2, 1, 1, 0, 176, 2 * GRAPH_BAND_GAP], ["ch-a", 2, 2, 1, 0, 352, 2 * GRAPH_BAND_GAP],
  ]);
  assert.equal(layout.top, GRAPH_HEAD + GRAPH_BAND_TOP);
  const size = graphSize(layout);
  assert.deepEqual(size, { width: 704, height: 2 * GRAPH_BAND_GAP + GRAPH_HEAD + GRAPH_BAND_TOP + 72 });
  // The boxes: 40 px above the first slot, 60 px under the lowest slot, 8 px inside the picture. The band with no group has no box.
  assert.deepEqual(bandBoxes(layout, size.width), [
    { name: "node-a", x: 8, y: GRAPH_HEAD + GRAPH_BAND_TOP + GRAPH_BAND_GAP - 40, w: 688, h: 100 },
    { name: "node-b", x: 8, y: GRAPH_HEAD + GRAPH_BAND_TOP + 2 * GRAPH_BAND_GAP - 40, w: 688, h: 100 },
  ]);
  assert.equal(GRAPH_HEAD + GRAPH_BAND_TOP - 40, GRAPH_HEAD + 8, "the first box starts 8 px under the head");
  // The same frames in another row order give the same layout.
  const again = layoutGraph([...edges].reverse(), undefined, { ids: [...group.keys()].reverse(), rank: new Map([...rank].reverse()), group: new Map([...group].reverse()), head: GRAPH_HEAD });
  assert.deepEqual(again.nodes, layout.nodes);
});

test("FE-133: in a band, the passes order the nodes of a cell by their neighbours, and a node never leaves its band", () => {
  // Two sources in the band with no group; their targets in one band. The target of the lower source goes lower.
  const group = new Map([["a", null], ["b", null], ["ta", "g"], ["tb", "g"]]);
  const layout = layoutGraph([["a", "tb"], ["b", "ta"]], undefined, { group });
  const at = (id) => layout.nodes.find((n) => n.id === id);
  assert.ok(at("ta").y > at("tb").y, "ta follows b, the second source");
  assert.equal(at("ta").band, 1);
  assert.equal(at("tb").band, 1);
  // With no group, no rank and no extra id, the layout is the layout of FE-115.
  const vectors = JSON.parse(readFileSync(new URL("./vectors/FE-115-service-graph.json", import.meta.url), "utf8"));
  for (const c of vectors.cases) {
    const plain = layoutGraph(c.edges);
    const opts = layoutGraph(c.edges, undefined, { ids: null, rank: null, group: null, head: 0 });
    assert.deepEqual(opts.nodes, plain.nodes, c.name);
    assert.equal(opts.top, GRAPH_PAD_TOP);
  }
});

test("FE-133: the smallest scale of fit_width keeps a node 24 px wide", () => {
  assert.equal(GRAPH_MIN_SCALE * 32, 24);
  const css = readFileSync(new URL("../../web/css/panel-service-graph.css", import.meta.url), "utf8");
  assert.match(css, /\.sg--fit \.sg__svg \{ width: 100%; height: auto; max-width: var\(--sg-w\); min-width: calc\(var\(--sg-w\) \* 0\.75\); \}/);
  assert.match(css, /forced-colors: active[\s\S]*\.sg__band-box \{ fill: Canvas; \}/);
});

// --- the panel on a fake DOM -------------------------------------------------------------------------------------------------------

installFakeDom();
globalThis.document.documentElement = new FakeNode("html");
globalThis.document.addEventListener = () => {};
globalThis.window = { addEventListener: () => {}, devicePixelRatio: 1 };
globalThis.console.warn = () => {};
// The fake style of an SVG node keeps its properties, so the test reads the width of a line and the natural width of `fit_width`.
const createNS = globalThis.document.createElementNS;
globalThis.document.createElementNS = (ns, tag) => {
  const node = createNS(ns, tag);
  const props = new Map();
  node.style = { setProperty: (k, v) => props.set(k, v), getPropertyValue: (k) => props.get(k) ?? "" };
  return node;
};
const { render } = await import("../../web/js/panels/service_graph.js");
const { framesToFields } = await import("../../web/js/frame.js");
const { displayNames } = await import("../../web/js/names.js");
const col = (name, kind) => ({ name, type: kind === "text" ? "String" : "Float64", kind });
const tagged = (columns, values, ref) => framesToFields({ columns, values }).map((f) => ({ ...f, ref }));
const classes = (n) => `${n.className} ${n.getAttribute("class") || ""}`.split(/\s+/);
const byClass = (root, c) => root.all().filter((n) => classes(n).includes(c));
const nodeEls = (root) => root.all().filter((n) => n.dataset.node !== undefined);

function mount(edges, nodes, options = {}) {
  const host = new FakeNode("div");
  const fields = [...edges, ...nodes];
  const panel = {
    id: 9, title: "Traffic", options: { ...O, color_field: "errors", ...options },
    data: { query: { ref: "A" }, extra_queries: [{ ref: "B" }] },
  };
  // The frame of the page gives the display names of the whole list: the colour field of both frames then has a counter (9.13, step 5).
  const handle = render(host, { panel, fields, names: displayNames(fields), zone: "utc", key: `n${Math.random()}`, linkContext: () => ({ dashboardUid: "u" }) });
  return { host, handle, root: host.querySelector('[data-testid="graph-9"]') };
}

const EDGES = tagged([col("source", "text"), col("target", "text"), col("errors", "number"), col("requests", "number")],
  [["traefik", "traefik", "hune-0"], ["hune-0", "idle", "ch-0"], [0, 0, 9], [100, 0, 400]], "A");
const NODES = tagged([col("id", "text"), col("title", "text"), col("group", "text"), col("rank", "number"), col("rank_title", "text"), col("errors", "number")],
  [["traefik", "hune-0", "idle", "ch-0", "down"], ["Traefik", "", "", "replica 0", ""], ["", "node-a", "", "node-a", ""], [0, 1, 1, 2, 0],
    ["Proxy", "Hune", "Hune", "ClickHouse", "Proxy"], [0, 0, null, 2, 100]], "B");

test("FE-133 render: the nodes frame gives the text, the bands, the column titles, the idle node and the own value of a node", () => {
  const { root, host } = mount(EDGES, NODES, { width_field: "requests" });
  const hook = JSON.parse(host.dataset.graph);
  assert.equal(hook.nodes, 5, "the node with no edge shows");
  assert.deepEqual(hook.bands, ["node-a"]);
  assert.deepEqual(hook.titles, ["Proxy", "Hune", "ClickHouse"]);
  assert.equal(hook.fit, false);
  const texts = byClass(root, "sg__id").map((n) => n.textContent);
  assert.deepEqual([...texts].sort(), ["Traefik", "down", "hune-0", "idle", "replica 0"]);
  assert.deepEqual(byClass(root, "sg__column").map((n) => n.textContent), ["Proxy", "Hune", "ClickHouse"]);
  assert.deepEqual(byClass(root, "sg__band-title").map((n) => n.textContent), ["node-a"]);
  assert.equal(byClass(root, "sg__bands")[0].getAttribute("aria-hidden"), "true", "the boxes and the titles are hidden from the tree");
  // The value of a node is its own cell: idle has no value (dashed), down has 100 although no edge ends at it.
  const name = (start) => nodeEls(root).map((n) => n.getAttribute("aria-label")).find((t) => t.startsWith(start));
  assert.equal(name("idle"), "idle, no value, 1 in, 0 out");
  assert.equal(name("down"), "down, 100, 0 in, 0 out");
  // The own value of replica 0 is 2, although the edge that ends at it has 9.
  assert.equal(name("replica 0"), "replica 0, group node-a, 2, 1 in, 0 out");
  // The width of an edge follows the requests: 400 is the largest value.
  const widths = byClass(root, "sg__line").map((n) => n.style.getPropertyValue("stroke-width"));
  assert.deepEqual(widths, ["2.38px", "1.25px", "3.5px"]);
});

test("FE-133 render: the display names of each frame are made alone, so the colour field has one name in both frames", () => {
  assert.deepEqual(displayNames([...EDGES, ...NODES]).filter((n) => n.startsWith("errors")), ["errors 1", "errors 2"], "the list of the page has counters");
  const { root } = mount(EDGES, NODES);
  assert.ok(nodeEls(root).some((n) => n.getAttribute("aria-label") === "down, 100, 0 in, 0 out"), "the nodes frame has its colour field");
});

test("FE-133 render: the card of a node of the nodes frame has the rows id, group and column", () => {
  const { root } = mount(EDGES, NODES);
  const replica = nodeEls(root).find((n) => n.getAttribute("aria-label").startsWith("replica 0"));
  root.dispatch("focusin", { target: replica });
  const rows = byClass(root.querySelector('[data-testid="graph-9-card"]'), "sg__row").map((r) => r.textContent);
  assert.deepEqual(rows, ["replica 0", "idch-0", "groupnode-a", "columnClickHouse", "errors2", "In1", "Out0", "<-hune-09"]);
});

test("FE-133 render: fit_width gives the scale to the style sheet, and a nodes query that is not in the data gives the graph of one query", () => {
  const { root, host } = mount(EDGES, NODES, { fit_width: true });
  assert.ok(classes(root).includes("sg--fit"));
  const svg = root.querySelector("svg");
  assert.equal(svg.style.getPropertyValue("--sg-w"), `${svg.getAttribute("width")}px`);
  assert.equal(JSON.parse(host.dataset.graph).fit, true);
  // A hidden nodes query sends no frame: the fields of B are absent, and the edges draw alone.
  const one = mount(EDGES, []);
  assert.equal(JSON.parse(one.host.dataset.graph).nodes, 4);
  assert.deepEqual(JSON.parse(one.host.dataset.graph).bands, []);
});

test("FE-133 render: an error of the nodes frame goes to the frame, and the node cap gives data-limit", () => {
  const bad = tagged([col("id", "text"), col("label", "text")], [["a"], ["x"]], "B");
  assert.throws(() => mount(EDGES, bad), /^Error: The nodes frame has the field label\. Its fields can be id, title, group, rank, rank_title and errors\.$/);
  const lost = tagged([col("id", "text")], [["traefik", "hune-0"]], "B");
  assert.throws(() => mount(EDGES, lost), /Row 2: the edge traefik -> idle names the node idle, and the nodes frame has no row for it\./);
  const many = tagged([col("id", "text")], [Array.from({ length: 201 }, (_, i) => `n${i}`)], "B");
  const { handle, root } = mount(EDGES, many);
  assert.equal(handle.state, "data-limit");
  assert.equal(root.querySelector('[data-testid="graph-9-note"]').textContent, "Too many nodes: 201. The limit is 200.");
});
