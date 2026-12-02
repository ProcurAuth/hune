// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-205: the vectors of alert/model.js (32.15).
import test from "node:test";
import { readVectors, runVectors } from "./alert_vectors.mjs";

test("FE-205 the ages, the times in UTC and the kept periods (30a.21)", () => {
  runVectors(readVectors("FE-205-alert-time-texts.json"));
});
