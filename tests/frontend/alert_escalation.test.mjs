// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-204: the vectors of alert/model.js (32.15).
import test from "node:test";
import { readVectors, runVectors } from "./alert_vectors.mjs";

test("FE-204 the escalation line, its tooltip and the channel marks (25.16, 30a.7)", () => {
  runVectors(readVectors("FE-204-alert-escalation.json"));
});
