// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-200: the long-to-wide of the frames of an alert (9.22, 23.12). The Rust copy of hune-core reads the same file
// (crates/hune-core/tests/alert_frame_vectors.rs), so the two copies cannot differ in silence (T164).
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { longToWide } from "../../web/js/transform.js";
import { grafanaValue } from "../../web/js/frame.js";
import { toFields } from "./helpers.mjs";
// The session gives the cap of the cells of a transform (6.10): the default of `server.transform_max_cells`.
import "./session_cells.mjs";

const v = JSON.parse(readFileSync(new URL("./vectors/FE-200-alert-frames.json", import.meta.url)));
const cases = Object.entries(v).filter(([id]) => id !== "id");
// NaN, +Inf and -Inf are the texts "nan", "inf" and "-inf" in the expected members (23.12).
const SPECIAL = new Map([["nan", NaN], ["inf", Infinity], ["-inf", -Infinity]]);
const number = (x) => (SPECIAL.has(x) ? SPECIAL.get(x) : x);
const column = (f) => Array.from({ length: f.values.length }, (_, i) => grafanaValue(f, i));
// The labels of a series are an object with no prototype (9.22): the test compares their own members.
const shape = (fields) => fields.map((f) => ({ name: f.name, labels: f.labels && { ...f.labels }, values: column(f) }));

test("FE-200 each case has known members and exactly one of series and code", () => {
  assert.equal(v.id, "FE-200");
  assert.ok(cases.length > 0);
  for (const [id, c] of cases) {
    for (const member of Object.keys(c)) assert.ok(["cols", "wide", "series", "code"].includes(member), `${id}: unknown member ${member}`);
    assert.ok(Array.isArray(c.cols), `${id}: cols`);
    assert.equal(["series", "code"].filter((m) => m in c).length, 1, `${id}: exactly one of series and code`);
  }
});

test("FE-200 the member wide of each case through longToWide", () => {
  const withWide = cases.filter(([, c]) => "wide" in c);
  assert.ok(withWide.length > 0);
  for (const [id, c] of withWide) {
    const want = c.wide.map((f) => ({ name: f.name, labels: f.labels, values: f.values.map(number) }));
    assert.deepEqual(shape(longToWide(toFields(c.cols))), want, id);
  }
});
