// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-117 (4.35, 9.19m section 7): the caps of the service graph. The table of 4.35 and the constants of the page agree, and the messages of the caps
// have their exact text.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { GRAPH_PASSES, MAX_GRAPH_CARD_ROWS, MAX_GRAPH_EDGES, MAX_GRAPH_NODES, limitMessage } from "../../web/js/graph_model.js";

const spec = readFileSync(new URL("../../docs/02-format-and-storage.md", import.meta.url), "utf8");

function rowOf(name) {
  const line = spec.split("\n").find((l) => l.startsWith(`| \`${name}\` |`));
  assert.ok(line, `4.35 has a row for ${name}`);
  return Number(line.split("|")[2].trim().replace(/,/g, ""));
}

test("FE-117: the table of 4.35 and the constants of the page agree", () => {
  const code = { MAX_GRAPH_EDGES, MAX_GRAPH_NODES, GRAPH_PASSES, MAX_GRAPH_CARD_ROWS };
  assert.deepEqual(code, { MAX_GRAPH_EDGES: 1000, MAX_GRAPH_NODES: 200, GRAPH_PASSES: 24, MAX_GRAPH_CARD_ROWS: 32 });
  for (const [name, value] of Object.entries(code)) assert.equal(rowOf(name), value, name);
});

test("FE-117: the messages of the caps have the text of 9.19m", () => {
  assert.equal(limitMessage("edges", 1001), "Too many edges: 1,001. The limit is 1,000.");
  assert.equal(limitMessage("nodes", 201), "Too many nodes: 201. The limit is 200.");
  assert.equal(limitMessage("edges", 12345), "Too many edges: 12,345. The limit is 1,000.");
});
