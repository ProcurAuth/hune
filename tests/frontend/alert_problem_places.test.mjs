// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-209: the vectors of alert/model.js (32.15).
import test from "node:test";
import { readVectors, runVectors } from "./alert_vectors.mjs";

test("FE-209 the places of the problems, the Required words, F8 and Save (30a.13)", () => {
  runVectors(readVectors("FE-209-alert-problem-places.json"));
});
