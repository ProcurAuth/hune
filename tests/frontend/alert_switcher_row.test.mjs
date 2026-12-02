// SPDX-License-Identifier: MIT OR Apache-2.0
// The root row "Alerts" of the selector of the dashboards (9.6, 30a.3, 33.21): after the rows of the dashboards, with the bell icon, while the
// session has `alerting.enabled` = `true`. The browser case B793 checks the key and the leave warning.
import test from "node:test";
import assert from "node:assert/strict";
import { switcherItems } from "../../web/js/switcher.js";

const stores = [{ id: "main", kind: "volume", title: null, primary: true, read_only: false }];
const item = (uid, folder) => ({ uid, title: uid.toUpperCase(), folder, store: "main", state: "valid" });
const data = (alerting) => ({ folders: [{ id: "ops", title: "Ops", store: "main" }], items: [item("a", "ops"), item("b", "ops")], session: { stores, alerting } });

test("the root row Alerts follows the rows of the dashboards while alerting is enabled", () => {
  const went = [];
  const rows = switcherItems(data({ enabled: true, quick_silence_ms: 3600000 }), "a", (href) => went.push(href));
  const last = rows[rows.length - 1];
  assert.equal(last.label, "Alerts");
  assert.equal(last.icon, "bell");
  assert.equal(last.href, "alerts");
  assert.ok(!last.group);
  last.onSelect();
  assert.deepEqual(went, ["alerts"]);
  assert.equal(rows.filter((r) => r.label === "Alerts").length, 1);
});

test("no row Alerts when the session has alerting.enabled = false, or no member alerting", () => {
  for (const alerting of [{ enabled: false }, undefined]) {
    const rows = switcherItems(data(alerting), "a", () => {});
    assert.ok(!rows.some((r) => r.key === "alerts"), JSON.stringify(alerting));
  }
});

test("with no dashboard, the menu has the row Alerts only", () => {
  const rows = switcherItems({ folders: [], items: [], session: { stores, alerting: { enabled: true } } }, "a", () => {});
  assert.deepEqual(rows.map((r) => r.key), ["alerts"]);
});
