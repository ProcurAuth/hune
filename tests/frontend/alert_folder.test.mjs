// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-211: the Folder field of the alert editor (22.17 rule 6, 30a.12a). The vector file FE-211-folder-id.json gives the id of a name, the match with the
// folders and the state of the field. The other checks cover the suggestions, the two requests of the save and the field with a fake DOM.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { installFakeDom } from "./fake_dom.mjs";
import * as F from "../../web/js/alert/folder.js";

installFakeDom();

const FILE = JSON.parse(readFileSync(new URL("./vectors/FE-211-folder-id.json", import.meta.url), "utf8"));
const project = (s) => {
  if (s.kind === "empty") return "empty";
  const out = { kind: s.kind };
  if (s.id !== undefined) out.id = s.id;
  if (s.title !== undefined) out.title = s.title;
  if (s.error !== undefined) out.error = s.error;
  if (s.folder) out.folderId = s.folder.id;
  return out;
};

test("FE-211 the vector file is closed: no unknown member, no case without an expected value, no repeated id", () => {
  assert.deepEqual(Object.keys(FILE).sort(), ["cases", "folders", "id", "note", "paragraph"]);
  const ids = new Set();
  for (const c of FILE.cases) {
    for (const key of Object.keys(c)) assert.ok(["id", "fn", "name", "expect", "vector", "note"].includes(key), `${c.id}: unknown member ${key}`);
    assert.ok(Object.hasOwn(c, "expect") && Object.hasOwn(c, "name") && !ids.has(c.id), c.id);
    ids.add(c.id);
  }
});

test("FE-211 the id of a name, the match with a folder and the state of the field", () => {
  for (const c of FILE.cases) {
    if (c.fn === "deriveFolderId") assert.equal(F.deriveFolderId(c.name), c.expect, c.id);
    else if (c.fn === "matchFolder") assert.equal((F.matchFolder(c.name, FILE.folders) || {}).id ?? null, c.expect, c.id);
    else if (c.fn === "folderState") assert.deepEqual(project(F.folderState(c.name, FILE.folders)), c.expect, c.id);
    else assert.fail(`${c.id}: unknown function ${c.fn}`);
  }
});

test("FE-211 each error and each line of the field has the text of 30a.12a and 30a.21", () => {
  assert.equal(F.folderState("!!!", FILE.folders).message, "The name needs a letter or a digit.");
  assert.equal(F.folderState("a".repeat(44), FILE.folders).message, "The id would be longer than 40 characters. Use a shorter name.");
  assert.equal(F.folderState("a".repeat(44), FILE.folders, 30).message, "The id would be longer than 30 characters. Use a shorter name.", "the bound is folder_id_chars of the session");
  assert.equal(F.folderState("Ops - Team", FILE.folders).message, "A folder with this id exists: Ops team.");
  assert.equal(F.FOLDER_TEXTS.isNew, "A new folder is made when you save the alert.");
  assert.equal(F.FOLDER_TEXTS.help, "An alert needs a folder. The folder is the group of the alert: a right on a folder covers its alerts.");
  assert.equal(F.FOLDER_TEXTS.raced("night-shift"), "Another person just created night-shift. Choose it.");
  assert.equal(F.FOLDER_TEXTS.needsDashboardWrite, "Creating a folder needs dashboard.write.");
  assert.equal(F.FOLDER_TEXTS.createdThenFailed("a conflict"), "The folder exists now. The alert was not saved: a conflict.");
  assert.equal(F.FOLDER_ID.test("a".repeat(40)) && !F.FOLDER_ID.test("a".repeat(41)) && !F.FOLDER_ID.test("-a") && !F.FOLDER_ID.test("A"), true);
});

test("FE-211 the suggestions: only the folders with a write right, filter on the title or the id with no case, the part that matches in bold", () => {
  assert.deepEqual(F.suggestions("", FILE.folders).map((x) => x.folder.id), ["general", "transit", "night", "ops-team"], "archive and frozen are not offered");
  assert.deepEqual(F.suggestions("TEAM", FILE.folders).map((x) => x.folder.id), ["ops-team"]);
  const [one] = F.suggestions("sit", FILE.folders);
  assert.deepEqual(one.titleParts, [{ text: "Tran", bold: false }, { text: "sit", bold: true }, { text: " desk", bold: false }]);
  assert.deepEqual(one.idParts, [{ text: "tran", bold: false }, { text: "sit", bold: true }]);
  assert.deepEqual(F.suggestions("zzz", FILE.folders), []);
});

test("FE-211 the save with a new folder sends the folder, then the alert, and a failure of the second request leaves the folder (30a.15)", async () => {
  const calls = [];
  const folder = { id: "night-shift", title: "Night shift" };
  const ok = await F.saveWithFolder({ folder, created: false, makeFolder: async (b) => { calls.push(["folder", b]); }, saveAlert: async () => { calls.push(["alert"]); return "a"; } });
  assert.deepEqual(calls, [["folder", folder], ["alert"]]);
  assert.deepEqual(ok, { folder: "made", alert: "a" });
  calls.length = 0;
  const again = await F.saveWithFolder({ folder, created: true, makeFolder: async () => { calls.push("folder"); }, saveAlert: async () => { calls.push("alert"); return "b"; } });
  assert.deepEqual(calls, ["alert"], "the next save sends the alert only");
  assert.equal(again.folder, "kept");
  const none = await F.saveWithFolder({ folder: null, created: false, makeFolder: async () => assert.fail("no folder"), saveAlert: async () => "c" });
  assert.equal(none.alert, "c");
  calls.length = 0;
  await assert.rejects(F.saveWithFolder({ folder, created: false, makeFolder: async () => { throw Object.assign(new Error("x"), { code: "already_exists" }); }, saveAlert: async () => calls.push("alert") }),
    (e) => e.step === 1 && e.code === "already_exists");
  assert.deepEqual(calls, [], "the alert is not sent after a failed folder");
  await assert.rejects(F.saveWithFolder({ folder, created: false, makeFolder: async () => {}, saveAlert: async () => { throw Object.assign(new Error("y"), { code: "conflict" }); } }), (e) => e.step === 2 && e.code === "conflict");
});
