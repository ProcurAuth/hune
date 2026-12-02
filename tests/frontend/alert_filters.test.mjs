// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-206: the vectors of alert/model.js (32.15).
import test from "node:test";
import { readVectors, runVectors } from "./alert_vectors.mjs";

test("FE-206 the filters, the empty state and the address (30a.5, 30a.2)", () => {
  runVectors(readVectors("FE-206-alert-filters.json"));
});
