// SPDX-License-Identifier: MIT OR Apache-2.0
// The runner of the vector files FE-203 to FE-209 of the alert pages (32.15). A file is
// { "id", "paragraph", "items"?, "cases": [ { "id", "fn", "args", "expect", "note"? } ] }.
// In "args", a text "$<name>" is a copy of the member <name> of "items", and a text "@<ISO time>" is its epoch milliseconds.
// The runner fails on a member that it does not know and on a case with no "expect" (32.4 rule 3), so a case cannot pass in silence.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import * as model from "../../web/js/alert/model.js";

const FILE_MEMBERS = new Set(["id", "paragraph", "items", "cases"]);
const CASE_MEMBERS = new Set(["id", "fn", "args", "expect", "note"]);

/** Reads a vector file of tests/frontend/vectors/. */
export function readVectors(name) {
  return JSON.parse(readFileSync(new URL(`./vectors/${name}`, import.meta.url), "utf8"));
}

function resolve(value, items) {
  if (typeof value === "string" && value.startsWith("$") && Object.hasOwn(items, value.slice(1))) return structuredClone(items[value.slice(1)]);
  if (typeof value === "string" && value.startsWith("@")) {
    const ms = Date.parse(value.slice(1));
    assert.ok(Number.isFinite(ms), `bad time ${value}`);
    return ms;
  }
  if (Array.isArray(value)) return value.map((v) => resolve(v, items));
  if (value && typeof value === "object") return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, resolve(v, items)]));
  return value;
}

/** Runs each case of a vector file through the function of model.js that it names. It returns the names of the functions that ran. */
export function runVectors(file) {
  for (const key of Object.keys(file)) assert.ok(FILE_MEMBERS.has(key), `${file.id}: unknown member ${key}`);
  assert.ok(Array.isArray(file.cases) && file.cases.length > 0, `${file.id}: no case`);
  const items = file.items || {};
  const seen = new Set();
  const ids = new Set();
  for (const c of file.cases) {
    for (const key of Object.keys(c)) assert.ok(CASE_MEMBERS.has(key), `${c.id}: unknown member ${key}`);
    assert.ok(typeof c.id === "string" && c.id.startsWith(`${file.id}-`), `bad id ${c.id}`);
    assert.ok(!ids.has(c.id), `${c.id} is given 2 times`);
    ids.add(c.id);
    assert.ok(Object.hasOwn(c, "expect"), `${c.id}: no expect`);
    assert.equal(typeof model[c.fn], "function", `${c.id}: model.js has no function ${c.fn}`);
    const got = model[c.fn](...resolve(c.args || [], items));
    assert.deepEqual(got, resolve(c.expect, items), `${c.id} ${c.fn}${c.note ? ` (${c.note})` : ""}`);
    seen.add(c.fn);
  }
  return seen;
}
