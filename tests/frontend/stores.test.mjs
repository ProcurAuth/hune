// SPDX-License-Identifier: MIT OR Apache-2.0
// Tests of the one store of the instance in the page (9.6, 9.7, 9.8): the groups of the list with no store, the marks of a card, the items of the
// selector, the texts, and the missing read-only marks.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { groupDashboards } from "../../web/js/list.js";
import { switcherItems } from "../../web/js/switcher.js";
import * as stores from "../../web/js/stores.js";
import { READ_ONLY_ERROR_TEXT, STALE_CARD_TEXT, STALE_PAGE_TEXT, cardMarks, isStale } from "../../web/js/stores.js";
import { classifySaveError } from "../../web/js/editor/save_logic.js";
import { alertFilePath, versionsText } from "../../web/js/alert/builder_model.js";

const read = (p) => readFileSync(new URL(`../../web/${p}`, import.meta.url), "utf8");
const session = { editing: false, read_only: true, backend: "volume" };
const folders = [
  { id: "ops", title: "Operations", read_only: true },
  { id: "lab-ops", title: "Lab operations", read_only: true },
  { id: "lab-old", title: "Lab archive", read_only: true },
];
const item = (uid, folder, extra = {}) => ({ uid, folder, title: uid, read_only: true, ...extra });
const items = [item("a", "ops"), item("b", "lab-ops"), item("c", "lab-old"), item("r", null)];

test("the module has no table of stores and no split by store", () => {
  for (const name of ["storeTable", "groupByStore", "rootGroupCount", "isReadOnly"]) assert.equal(stores[name], undefined, name);
});

test("a read-only instance has its folders at the root, as a writable one, and the root dashboards first", () => {
  const groups = groupDashboards(folders, items);
  assert.deepEqual(groups.map((g) => (g.folder.root ? "root" : g.folder.id)), ["root", "lab-old", "lab-ops", "ops"], "the folders in title order, no wrapper");
  assert.equal(groups[0].folder.store, undefined, "a root group has no store");
  assert.equal(groups.filter((g) => g.folder.root).length, 1, "one root group for the instance");
  assert.deepEqual(groupDashboards(folders, items, { descending: true }).map((g) => (g.folder.root ? "root" : g.folder.id)), ["root", "ops", "lab-ops", "lab-old"]);
});

test("an item that names a folder that the list does not hold gets a group with no store", () => {
  const groups = groupDashboards([], [item("q", "lost")]);
  assert.equal(groups.length, 1);
  assert.deepEqual(groups[0].folder, { id: "lost", title: "lost", access: { write: false } });
});

test("a card shows the mark for a file that is not valid and no mark for a read-only item", () => {
  assert.deepEqual(cardMarks({ read_only: true }), { stale: false });
  assert.deepEqual(cardMarks({ read_only: false, stale: "file_invalid" }), { stale: true });
  assert.deepEqual(cardMarks({ read_only: true, stale: "file_invalid" }), { stale: true });
  assert.deepEqual(cardMarks({}), { stale: false });
  assert.ok(isStale({ stale: "file_invalid" }) && !isStale({ stale: "" }) && !isStale({}) && !isStale(null));
});

test("the texts are the ones of the specification", () => {
  assert.equal(STALE_CARD_TEXT, "The file is not valid. The last valid version is shown.");
  assert.equal(STALE_PAGE_TEXT, "The file of this dashboard is not valid. The last valid version is shown.");
  assert.equal(READ_ONLY_ERROR_TEXT, "This instance is read-only. It cannot be changed.");
});

test("a refused write to a read-only instance gives the plain message and is shown, not retried", () => {
  const answer = classifySaveError({ code: "read_only_store", status: 403, message: "x" });
  assert.deepEqual(answer, { kind: "show", text: READ_ONLY_ERROR_TEXT });
  assert.equal(classifySaveError({ code: "editing_disabled", status: 403, message: "Editing is off." }).text, "Editing is off.");
});

test("the selector lists the folders as rows, and the dashboards alone for one group", () => {
  const rows = switcherItems({ folders, items, session }, "b", () => {});
  assert.deepEqual(rows.map((r) => [r.key, r.label, r.icon, r.group === true]), [
    ["r", "r", undefined, false],
    ["folder:lab-old", "Lab archive", "folder", true],
    ["folder:lab-ops", "Lab operations", "folder", true],
    ["folder:ops", "Operations", "folder", true],
  ]);
  assert.equal(rows[2].open, true, "the folder of the current dashboard is open");
  assert.equal(rows[1].open, false);
  assert.deepEqual(switcherItems({ folders: [folders[1]], items: [item("b", "lab-ops")], session }, "b", () => {}).map((r) => r.key), ["b"], "one folder alone: its dashboards");
  assert.deepEqual(switcherItems({ folders: [], items: [], session }, "x", () => {}), []);
});

test("the list page has no title for a store, no lock on a card, and no badge of a read-only instance", () => {
  const list = read("js/list.js");
  assert.match(list, /markNodes\.push\(el\("span", \{ class: "card__mark card__mark--stale"/);
  assert.ok(!/card__mark--lock|card-lock-/.test(list), "a card of a read-only instance has no lock");
  assert.match(list, /testid: `card-stale-\$\{item\.uid\}`/);
  assert.ok(!/group__head--store|group--nested|group__head--nested|groupByStore|storeTable|\.store\b|session\.stores/.test(list), "no store code");
  assert.match(list, /const showTitles = visible\.length >= 2;/);
  const css = read("css/list.css");
  assert.match(css, /\.card__mark--stale \{ color: var\(--warning\); \}/);
  assert.ok(!/group__head--store|group__head--nested/.test(css), "no rule of a store title");
  assert.ok(!/#[0-9a-fA-F]{3,8}\b/.test(css.slice(css.indexOf(".card__mark"), css.indexOf(".card__mark") + 400)), "no colour literal in the mark rules");
});

test("no page draws a Read-only badge or a lock for the instance", () => {
  for (const file of ["js/main.js", "js/list.js", "js/dashboard.js", "js/alert/page.js", "js/alert/workspace.js", "js/alert/cards.js", "js/alert/builder.js"]) {
    const text = read(file);
    assert.ok(!/ro-badge|hdr-ro|"Read-only"|session\.read_only/.test(text), file);
  }
  assert.ok(!/ro-badge|hdr-ro/.test(read("css/alerting.css") + read("css/base.css") + read("css/list.css")));
});

test("the alert card has no mark and no Disable for a read-only alert, and keeps the lock for a reader with no alert.write", async () => {
  const cards = await import("../../web/js/alert/cards.js");
  assert.equal(cards.editMark({ uid: "x", read_only: true, access: { write: false, control: false } }), null);
  assert.equal(cards.controlButton({}, { uid: "x", read_only: true, enabled: true, access: { control: true } }, () => {}, undefined, { dimmed: true }), null);
  assert.equal(cards.readOnlyMarks, undefined, "the badge function is gone");
});

test("the Versions button of a read-only alert says Versions, and the file path is a line next to it", () => {
  const alert = { uid: "edge", folder: "net", read_only: true, access: {} };
  assert.equal(alertFilePath(alert), "net/edge.alert.json");
  assert.equal(versionsText({ alert }), "Versions");
  assert.equal(versionsText({ alert: { ...alert, access: { history: false } }, file: false }), "No history on this server", "a read-only PostgreSQL store has no file");
  const builder = read("js/alert/builder.js");
  assert.match(builder, /text: `File \$\{path\}: no version in Hune\.`/);
  assert.match(builder, /readOnlyFile \? \[el\("span", \{ class: "muted-note", dataset: \{ testid: "alert-file" \}, text: `File \$\{alertFilePath\(S\.base\)\}` \}\)\] : \[\]/);
  assert.ok(!/volume store|S\.base\.store/.test(builder), "no store id in the builder");
  assert.match(builder, /const readOnlyFile = Boolean\(alert && alert\.read_only\) && !\(session && session\.backend === "postgres"\);/);
});

test("the dashboard page has no lock for a read-only instance, and says once that the file is not valid", () => {
  const dash = read("js/dashboard.js");
  assert.match(dash, /stale: isStale\(answer\)/);
  assert.match(dash, /header\.setActions\(timeControl\.el, editSwitch\);/);
  assert.ok(!/read-only-lock|header-lock/.test(dash), "the page shows no lock");
  assert.match(dash, /key: "stale", text: STALE_PAGE_TEXT/);
  assert.match(dash, /if \(!loaded\.stale \|\| staleNoticed\) return;/);
  assert.match(dash, /function canEdit\(\) \{\s*return session\.editing === true && loaded\.access && loaded\.access\.write === true;/, "the switch follows access.write, false for a read-only instance");
});
