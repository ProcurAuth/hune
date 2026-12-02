// SPDX-License-Identifier: MIT OR Apache-2.0
// The changes of the shared editor modules for the alert builder (plan table 2a, 30a.1 rule 1: one component per concept).
// The draft key prefix of 30a.15, the noun "alert" of the save answers and of the resume notice (10.8, 10.9), the file name of an alert draft
// (22.3), the text of two equal documents in a diff (30a.21), the choice list of the chips (30a.12) and the one list of units (10.3).
// The dashboard texts stay the same: editor_draft.test.mjs checks them.
import test from "node:test";
import assert from "node:assert/strict";
import { byId, installFakeDom } from "./fake_dom.mjs";
import { classifySaveError, draftFileName } from "../../web/js/editor/save_logic.js";
import { DRAFT_PREFIX, resumeNotice } from "../../web/js/editor/draft.js";
import { UNIT_CHOICES, isUnitValid } from "../../web/js/editor/validators.js";

installFakeDom();
const store = new Map();
globalThis.window = { localStorage: { getItem: (k) => (store.has(k) ? store.get(k) : null), setItem: (k, v) => store.set(k, String(v)), removeItem: (k) => store.delete(k) } };
const S = await import("../../web/js/editor/draft_store.js");
const { tagsEditor } = await import("../../web/js/editor/forms/tags.js");
const { renderDiff } = await import("../../web/js/editor/diff_view.js");

test("the stored draft of an alert has the prefix hune.alert-draft.v1., and a dashboard draft keeps hune.draft.v1. (10.8, 30a.15)", () => {
  assert.equal(S.ALERT_DRAFT_PREFIX, "hune.alert-draft.v1.");
  assert.equal(DRAFT_PREFIX, "hune.draft.v1.");
  assert.ok(S.writeStored("new", { a: 1 }, S.ALERT_DRAFT_PREFIX));
  assert.ok(S.writeStored("x", { b: 2 }));
  assert.deepEqual([...store.keys()].sort(), ["hune.alert-draft.v1.new", "hune.draft.v1.x"]);
  assert.equal(S.readStored("new", S.ALERT_DRAFT_PREFIX), '{"a":1}');
  assert.equal(S.readStored("new"), null, "the two prefixes never meet");
  assert.equal(S.storedKey("x", S.ALERT_DRAFT_PREFIX), "hune.alert-draft.v1.x");
  assert.equal(S.storedKey("x"), "hune.draft.v1.x");
  S.removeStored("new", S.ALERT_DRAFT_PREFIX);
  assert.deepEqual([...store.keys()], ["hune.draft.v1.x"]);
});

test("the noun of the answers and of the resume notice: dashboard by default, alert for the builder (10.8, 10.9)", () => {
  const big = { code: "payload_too_large", status: 413, message: "m" };
  assert.equal(classifySaveError(big).text, "The dashboard is too large.");
  assert.equal(classifySaveError(big, "alert").text, "The alert is too large.");
  const rec = { updated_at_ms: 1, base_etag: "a" };
  assert.equal(resumeNotice(rec, "b", () => "10:00"), "You have changes that are not saved, from 10:00. The dashboard changed since then.");
  assert.equal(resumeNotice(rec, "b", () => "10:00", "alert"), "You have changes that are not saved, from 10:00. The alert changed since then.");
  assert.equal(resumeNotice(rec, "a", () => "10:00", "alert"), "You have changes that are not saved, from 10:00.");
});

test("the file of an alert draft ends with .alert.json and has the time in UTC (22.3, 30a.2 rule 2)", () => {
  const d = new Date(Date.UTC(2026, 10, 9, 23, 5, 3));
  assert.equal(draftFileName("disk-free", d, { suffix: ".alert.json", utc: true }), "disk-free-draft-20261109-230503.alert.json");
  assert.equal(draftFileName("v1", new Date(2026, 10, 9, 8, 5, 3)), "v1-draft-20261109-080503.json", "a dashboard keeps the zone of the browser");
});

test("a diff of two equal texts gives the text of its caller (30a.21) or the text of 10.15", () => {
  const same = (opts) => renderDiff({ text: "a\n", name: "a" }, { text: "a\n", name: "b" }, opts).el.querySelector(".diff__empty").textContent;
  assert.equal(same(), "There is no change.");
  assert.equal(same({ same: "The two documents are the same." }), "The two documents are the same.");
});

test("the chips with a choice list: a choice adds at once, the list leaves out the chips, and the select hides at the limit (30a.12)", () => {
  let tags = ["ops"];
  const node = tagsEditor({ label: "Channels of step 1", get: () => tags, set: (next) => { tags = next; }, limit: 2, testid: "ch",
    choices: () => ["ops", "pager", "mail"].filter((c) => !tags.includes(c)).map((c) => [c, c]), placeholder: "Add a channel…", selectLabel: "Add a channel to step 1",
    chip: (chip, name) => chip.setAttribute("data-name", name), removeLabel: (name) => `Remove ${name} from step 1` });
  const select = byId(node, "ch-input");
  assert.equal(select.tag, "select");
  assert.equal(select.getAttribute("aria-label"), "Add a channel to step 1");
  assert.deepEqual(select.children.map((o) => o.textContent), ["Add a channel…", "pager", "mail"]);
  assert.equal(byId(node, "ch-add"), null, "no button Add with a choice list");
  assert.equal(byId(node, "ch-0").getAttribute("data-name"), "ops");
  assert.equal(byId(node, "ch-0-remove").textContent, "Remove ops from step 1", "the name of the icon button");
  select.value = "mail";
  select.dispatch("change");
  assert.deepEqual(tags, ["ops", "mail"]);
  assert.equal(select.parent.hidden, true, "the select hides at the limit");
  byId(node, "ch-0-remove").dispatch("click");
  assert.deepEqual(tags, ["mail"]);
  assert.equal(select.parent.hidden, false);
  const read = tagsEditor({ label: "L", get: () => ["ops"], set: () => {}, limit: 8, testid: "ro", choices: () => [], readOnly: true });
  assert.equal(byId(read, "ro-0-remove"), null);
  assert.equal(byId(read, "ro-input").parent.hidden, true);
});

test("one list of units for the field Unit of the panel editor and of the builder (10.3, 30a.12)", () => {
  assert.deepEqual(UNIT_CHOICES, ["none", "short", "percent", "percentunit", "ms", "s", "bytes", "decbytes", "suffix:", "prefix:"]);
  for (const u of UNIT_CHOICES.filter((x) => !x.endsWith(":"))) assert.ok(isUnitValid(u), u);
});
