// SPDX-License-Identifier: MIT OR Apache-2.0
// 32.15 rule 1: each exported function of alert/model.js has one vector file of FE-203 to FE-209.
import test from "node:test";
import assert from "node:assert/strict";
import * as model from "../../web/js/alert/model.js";
import { readVectors } from "./alert_vectors.mjs";

const FILES = ["FE-203-alert-state-words.json", "FE-204-alert-escalation.json", "FE-205-alert-time-texts.json", "FE-206-alert-filters.json",
  "FE-207-alert-group-model.json", "FE-208-alert-series-order.json", "FE-209-alert-problem-places.json"];

test("each exported function of alert/model.js has cases in one vector file, and each file names its own functions only", () => {
  const owner = new Map();
  for (const name of FILES) {
    const file = readVectors(name);
    for (const fn of new Set(file.cases.map((c) => c.fn))) {
      assert.ok(!owner.has(fn) || owner.get(fn) === name, `${fn} has cases in ${owner.get(fn)} and ${name}`);
      owner.set(fn, name);
    }
  }
  const functions = Object.entries(model).filter(([, v]) => typeof v === "function").map(([k]) => k);
  assert.ok(functions.length > 30);
  for (const fn of functions) assert.ok(owner.has(fn), `${fn} has no vector file`);
  for (const fn of owner.keys()) assert.ok(functions.includes(fn), `the vectors name ${fn}, which model.js does not export`);
});
