// SPDX-License-Identifier: MIT OR Apache-2.0
// 32.15 rule 1: each exported function of alert/model.js has one vector file of FE-203 to FE-209.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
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

test("alert/model.js is pure: it imports units.js only and touches no DOM (30a.1 rule 5)", () => {
  const src = readFileSync(new URL("../../web/js/alert/model.js", import.meta.url), "utf8");
  assert.deepEqual([...src.matchAll(/^import .* from "([^"]+)";$/gm)].map((m) => m[1]), ["../units.js"]);
  // The texts and the patterns of the Required words name members such as `window`: they are not code.
  const code = src.replace(/\/\*[\s\S]*?\*\//g, "").replace(/\/\/.*$/gm, "").replace(/"(?:[^"\\]|\\.)*"/g, '""').replace(/`(?:[^`\\]|\\.)*`/g, "``").replace(/\/\^[^\n]*?\$\//g, "/x/");
  assert.ok(!/(?<![.\w])document\.|\b(window|navigator|localStorage|sessionStorage|HTMLElement|fetch)\b/.test(code));
});
