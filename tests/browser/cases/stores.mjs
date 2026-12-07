// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases B241 to B245 (9.6, 9.7, 9.8): the read-only instance. One instance has one store. `storage.read_only = true` makes it read-only: the
// seed volume has the folders `transit`, `lab-ops` and `lab-archive`. The instance has no edit, whatever the page does. The page has no badge,
// no lock and no word "Read-only": an action that the instance cannot do is not drawn.
// B241: the list shows the folders at the root with no wrapper folder, no read-only mark, no button on a card and no button New.
// B242: a file of the instance that is not valid after the start: the card, the page and the API show the warning; the warning text are the ones of
//       the specification.
// B243: the header selector shows the folders at the root, with their dashboards, and no row of a store.
// B244: the server refuses each write with the code `read_only_store`, and the page of a dashboard has no edit control.
// B245: a writable instance: when the server refuses a write with `read_only_store`, the dialog shows the text "This instance is read-only. It cannot
//       be changed."
import { addLabFolders, api, seedDocument } from "../lib/env.mjs";
import { READ_ONLY_ERROR, breakFile, readOnlyMarks, sleep } from "../lib/h.mjs";

const OWN = { readOnly: true, prepare: addLabFolders };
const LAB_FILE = "lab-ops/lab-traffic.json";
const STALE_CARD = "The file is not valid. The last valid version is shown.";
const STALE_PAGE = "The file of this dashboard is not valid. The last valid version is shown.";

export const cases = [
  {
    id: "B241",
    name: "a read-only instance: the folders at the root with no wrapper folder, no read-only mark, no three dots on a card, no button New",
    async run(t) {
      const own = await t.ownServer("stores", OWN);
      const session = (await api(own).session()).json;
      t.eq([session.read_only, session.editing, "stores" in session], [true, false, false], "the session has read_only and no member stores");
      const p = await t.open(own.url);
      await p.waitSel(p.tid("row-lab-traffic"));
      // The folders are at the root: three groups, each with its title, in title order. No group is the wrapper of a store.
      t.eq(await p.eval(`[...document.querySelectorAll(".group__title")].map((e) => e.textContent.trim())`), ["Lab archive", "Lab operations", "Transit desk"], "the folders at the root, with their titles");
      t.eq(await p.eval(`[...document.querySelectorAll(".list-stack > *")].map((e) => e.dataset.testid)`), ["folder-lab-archive", "folder-lab-ops", "folder-transit"], "one group for each folder, no wrapper");
      t.eq(await p.count('[data-testid^="store-"], .group__head--nested'), 0, "no wrapper folder and no nested title");
      t.eq(await p.exists(`${p.tid("folder-lab-ops")} ${p.tid("row-lab-traffic")}`), true, "the dashboard is in its own folder at the root");
      // No mark that says "read-only": no badge in the header, no lock on a card, no word. The actions that the instance cannot do are not drawn.
      t.eq(await readOnlyMarks(p), [], "no badge, no lock and no word Read-only");
      t.eq(await p.exists(".ro-badge"), false, "no element ro-badge");
      for (const uid of ["lab-traffic", "lab-inventory", "nodes", "stale-one"]) {
        t.eq(await p.exists(p.tid(`card-lock-${uid}`)), false, `no lock on ${uid}`);
        t.eq(await p.exists(p.tid(`row-menu-${uid}`)), false, `no three dots on ${uid}`);
        t.eq(await p.eval(`document.querySelector('[data-testid="row-${uid}"]').querySelectorAll("button:not(.list-tag)").length`), 0, `no button on ${uid}`);
      }
      t.eq(await p.eval(`(() => { const e = document.querySelector('[data-testid="list-new-menu"]'); return !e || e.hidden; })()`), true, "no button New");
      const heights = await p.eval(`[...new Set([...document.querySelectorAll('article[data-testid^="row-"]')].map((e) => Math.round(e.getBoundingClientRect().height)))]`);
      t.eq(heights.length, 1, "all cards have one height: " + heights);
    },
  },

  {
    id: "B242",
    name: "a file of a read-only instance that is not valid after the start: the warning on the card and on the page, with the last valid state",
    async run(t) {
      const own = await t.ownServer("stale-lab", OWN);
      const restore = await breakFile(t, "lab-traffic", { file: LAB_FILE, server: own });
      const list = (await api(own).list()).json.items.find((i) => i.uid === "lab-traffic");
      t.eq([list.read_only, list.stale], [true, "file_invalid"], "the API gives read_only and stale");
      t.eq("store" in list, false, "the item has no member store");
      t.assert(!JSON.stringify(list).includes("lab-traffic.json"), "no path in the item");
      const p = await t.open(own.url);
      await p.waitSel(p.tid("card-stale-lab-traffic"));
      t.eq(await p.attr(p.tid("card-stale-lab-traffic"), "aria-label"), STALE_CARD, "the name of the mark of the card");
      t.eq(await readOnlyMarks(p), [], "no read-only mark beside the warning");
      const d = await t.open(`${own.url}d/lab-traffic`);
      await d.waitSel('[data-notice="stale"]');
      t.eq(await d.eval(`document.querySelector('[data-notice="stale"]').textContent`), STALE_PAGE, "the text of the warning of the page");
      t.eq(await readOnlyMarks(d), [], "no read-only mark in the header");
      t.eq(await d.exists(d.tid("edit-toggle")), false, "no switch Edit");
      await restore();
      const again = await t.open(own.url);
      await again.waitSel(again.tid("row-lab-traffic"));
      t.eq(await again.exists(again.tid("card-stale-lab-traffic")), false, "the mark goes when the file is valid again");
    },
  },

  {
    id: "B243",
    name: "the header selector shows the folders at the root with their dashboards, and no row of a store",
    async run(t) {
      const own = await t.ownServer("selector-lab", OWN);
      const p = await t.open(`${own.url}d/nodes`);
      await p.waitSel(p.tid("header-switcher"));
      await p.click(p.tid("header-switcher"));
      const menu = '[data-testid="header-switcher-menu"]';
      await p.waitSel(`${menu} .menu__group`);
      t.eq(await p.eval(`[...document.querySelectorAll('${menu} .menu__group')].map((e) => e.textContent.trim())`), ["Lab archive", "Lab operations", "Transit desk"], "the rows are the folders, with no wrapper row");
      const width = await p.eval(`(() => { const m = document.querySelector('${menu}').getBoundingClientRect(); const b = document.querySelector('[data-testid="header-switcher"]').getBoundingClientRect(); return [Math.round(m.width), Math.round(b.width)]; })()`);
      t.assert(Math.abs(width[0] - width[1]) <= 1 || width[0] >= 224, `the menu has the width of the button or the minimum: ${width}`);
      await p.clickText(`${menu} .menu__group`, "Lab operations");
      await p.click(p.tid("switcher-item-lab-traffic"));
      await p.waitFor(`location.pathname.endsWith("/d/lab-traffic/lab-traffic")`, { what: "the dashboard opens" });
      await p.waitSel(p.tid("time-control"));
      t.eq(await readOnlyMarks(p), [], "no read-only mark in the header of the dashboard");
      t.eq(await p.exists(p.tid("edit-toggle")), false, "no switch Edit");
    },
  },

  {
    id: "B244",
    name: "a write on a read-only instance gives read_only_store, and the page of a dashboard has no edit control",
    async run(t) {
      const own = await t.ownServer("refuse-lab", OWN);
      const a = api(own);
      const create = await a.create("lab-ops", seedDocument("new-in-lab", "New in lab"));
      t.eq([create.status, create.json.error.code], [403, "read_only_store"], "create into a folder");
      const item = (await a.dashboard("lab-traffic")).json;
      const save = await a.save("lab-traffic", item.etag, item.document);
      t.eq([save.status, save.json.error.code], [403, "read_only_store"], "save of a dashboard");
      const del = await a.del("lab-traffic", item.etag);
      t.eq([del.status, del.json.error.code], [403, "read_only_store"], "delete of a dashboard");
      const folder = await a.createFolder("other", "Other");
      t.eq([folder.status, folder.json.error.code], [403, "read_only_store"], "create of a folder");
      const made = await a.create("transit", seedDocument("new-in-main", "New in main"));
      t.eq([made.status, made.json.error.code], [403, "read_only_store"], "the other folder refuses too: the instance has one store, read-only");
      const e = await t.open(`${own.url}d/lab-traffic?edit=1`);
      await e.waitSel(e.tid("time-control"));
      await sleep(300);
      t.eq(await e.eval(`["edit-toggle", "edit-bar", "save-button", "add-panel", "json-tab", "edit-grid"].filter((id) => document.querySelector('[data-testid="' + id + '"]'))`), [], "no edit control with edit=1");
      t.eq(await readOnlyMarks(e), [], "no read-only mark");
    },
  },

  {
    id: "B245",
    name: "a writable instance: a refusal read_only_store of the server shows the text of the read-only instance in the dialog",
    async run(t) {
      const p = await t.open(t.url(""));
      t.allow(p, /Failed to load resource: the server responded with a status of 403/);
      await p.waitSel(p.tid("list-new-menu"));
      const answer = { status: 403, headers: { "content-type": "application/json" }, body: JSON.stringify({ error: { code: "read_only_store", message: "The store of this item is read-only.", retryable: false } }) };
      p.fulfillWhen((r) => r.method === "POST" && /\/api\/folders$/.test(r.url), answer);
      await p.click(p.tid("list-new-menu"));
      await p.click(p.tid("new-folder"));
      await p.waitSel(p.tid("new-folder-dialog"));
      await p.fill(p.tid("folder-title"), "Refused folder");
      await p.clickText("dialog button, .dialog button", "Create");
      await p.waitFor(`!!document.querySelector('[data-testid="new-folder-dialog"] .field-error:not([hidden])')`, { what: "the text of the refusal" });
      t.eq(await p.text('[data-testid="new-folder-dialog"] .field-error'), READ_ONLY_ERROR, "the text of the refusal");
    },
  },
];
