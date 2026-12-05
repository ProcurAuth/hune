// FE-208: the delta codec of a column (7.16a). The vectors are the vectors that the Rust test of hune-core reads.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { decodeCells, decodeFrame } from "../../web/js/frame_codec.js";

const doc = JSON.parse(readFileSync(new URL("./vectors/FE-208-frame-delta.json", import.meta.url), "utf8"));

/** The cells that the plain answer has: a number for `time` and `number`, the exact text for `number_text`. */
const plainCell = (kind, text) => (text === null ? null : kind === "number_text" ? text : Number(text));

test("FE-208 the vectors: the coded cells give the plain cells back", () => {
  let coded = 0;
  for (const v of doc.vectors) {
    if (v.coded === null) continue;
    coded += 1;
    assert.deepEqual(decodeCells(v.kind, v.coded), v.plain.map((t) => plainCell(v.kind, t)), v.name);
  }
  assert.ok(coded >= 6);
});

test("FE-208 an answer with coded columns gives plain columns and no member codec", () => {
  const answer = {
    columns: [{ name: "t", type: "DateTime", kind: "time", codec: "delta" }, { name: "v", type: "UInt64", kind: "number_text", codec: "delta" }, { name: "n", type: "String", kind: "text" }],
    values: [["1796308308", "60", "60", "60"], ["18446744073709551000", "10", "10", "10"], ["a", "b", "c", "d"]],
    rows: 4,
  };
  const out = decodeFrame(answer);
  assert.strictEqual(out, answer);
  assert.deepEqual(out.values, [[1796308308, 1796308368, 1796308428, 1796308488], ["18446744073709551000", "18446744073709551010", "18446744073709551020", "18446744073709551030"], ["a", "b", "c", "d"]]);
  assert.deepEqual(out.columns.map((c) => "codec" in c), [false, false, false]);
});

test("FE-208 an answer with no coded column is not changed", () => {
  const answer = { columns: [{ name: "a", type: "UInt8", kind: "number" }], values: [[1, 2, 3]], rows: 3 };
  const copy = JSON.parse(JSON.stringify(answer));
  assert.deepEqual(decodeFrame(answer), copy);
});

test("FE-208 a wrong codec or a wrong cell gives an error, never a wrong value", () => {
  assert.throws(() => decodeFrame({ columns: [{ name: "t", type: "x", kind: "time", codec: "zzz" }], values: [["1"]] }));
  assert.throws(() => decodeCells("number", ["1", "x"]));
  assert.throws(() => decodeCells("number", ["1", "1e5"]));
});

test("FE-208 the sum of two decimals is exact where a double is not", () => {
  // 0.1 + 0.2 is 0.30000000000000004 as doubles. The exact decimal sum is 0.3.
  assert.deepEqual(decodeCells("number", ["0.1", "0.2"]), [0.1, 0.3]);
  assert.deepEqual(decodeCells("number_text", ["0.10", "0.20", "-0.30"]), ["0.10", "0.30", "0.00"]);
});
