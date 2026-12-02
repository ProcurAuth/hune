// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-208: the vectors of alert/model.js (32.15).
import test from "node:test";
import { readVectors, runVectors } from "./alert_vectors.mjs";

test("FE-208 the series to draw, the facts and the lane of the runs (30a.7, 30a.8)", () => {
  runVectors(readVectors("FE-208-alert-series-order.json"));
});
