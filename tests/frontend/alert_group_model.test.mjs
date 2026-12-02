// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-207: the vectors of alert/model.js (32.15).
import test from "node:test";
import { readVectors, runVectors } from "./alert_vectors.mjs";

test("FE-207 the counts, the chart and the strips of a group (30a.6, 30a.8)", () => {
  runVectors(readVectors("FE-207-alert-group-model.json"));
});
