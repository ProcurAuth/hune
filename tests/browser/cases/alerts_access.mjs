// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases of the access of the alert pages (32.17, 30a.19): the subjects of fake-pdp on the server `alertsaz` (lib/alerts.mjs, alertPolicy),
// and the read-only instance `alertsro`: `storage.read_only = true` on a volume, with `alerting.postgres` for the state (26.1a). The page of a read-only
// instance has no badge, no lock and no word "Read-only": an action that the instance cannot do is not drawn, and Silence stays.
import { alertApi } from "../lib/alerts.mjs";
import { metricSql } from "../lib/alert_fixture.mjs";
import { readOnlyMarks } from "../lib/h.mjs";
import { openAlerts, sleep, textOf, textsOf, tipOf, waitBuilder } from "../lib/alert_h.mjs";

/** A page of the server `alertsaz` as a subject. */
async function asSubject(t, sub, path, opts = {}) {
  const p = await t.page({ width: 1400, height: 1100, ...opts });
  await p.setHeaders(t.authz.headers(sub));
  await p.goto(t.servers.alertsaz.url + path);
  await p.waitSel(p.tid("alerts-page"));
  await p.idle();
  return p;
}

export const cases = [
  {
    id: "B754",
    name: "the refusals of the Dry run: a source with no source.query gives its refusal in the card and no request; with no access.write the button is absent",
    server: "alerts",
    servers: ["alertsaz"],
    async run(t) {
      const p = await asSubject(t, "limited", "alerts#alert=db-lag");
      await waitBuilder(p);
      const before = p.requests.filter((r) => r.url.endsWith("api/alerts/dry-run")).length;
      await p.click(p.tid("alert-dry-run"));
      await p.waitFor(`!document.querySelector('[data-testid="alert-dry-run-chip"]').hidden`, { what: "the chip" });
      t.eq(await textOf(p, p.tid("alert-dry-run-chip")), "Dry run: refused", "the chip");
      t.assert(/^Refused: you have no source\.query on zdown \(query A\)/.test(await textOf(p, `${p.tid("alert-dry-run-result")} .callout__text`)), "the refusal in the card: " + (await textOf(p, `${p.tid("alert-dry-run-result")} .callout__text`)));
      t.eq(p.requests.filter((r) => r.url.endsWith("api/alerts/dry-run")).length, before, "no request");
      const v = await asSubject(t, "viewer", "alerts#alert=api-errors");
      await waitBuilder(v);
      t.eq(await v.exists(v.tid("alert-dry-run")), false, "no Dry run with no access.write");
    },
  },

  {
    id: "B773",
    name: "a subject with no channel.notify on billing-webhook: no row, #channel=billing-webhook gives the notice, 'Add a destination' does not list it, its mark has the generic icon",
    server: "alerts",
    servers: ["alertsaz"],
    async run(t) {
      const p = await asSubject(t, "limited", "alerts#channels");
      await p.waitSel(p.tid("channels-page"));
      const rows = await p.eval(`[...document.querySelectorAll('[data-testid^="channel-row-"]')].map((r) => r.dataset.testid.slice(12))`);
      t.eq(rows.sort(), ["ops-telegram", "portal-oncall", "team-discord"], "no row of billing-webhook");
      t.assert((await textOf(p, ".chan-hidden")).includes("Not listed: no channel.notify") && (await textOf(p, ".chan-hidden")).includes("billing-webhook"), "Not listed: no channel.notify");
      await p.goto(t.servers.alertsaz.url + "alerts#channel=billing-webhook");
      await p.waitFor(`[...document.querySelectorAll('[data-testid="notice"]')].some((n) => n.textContent.includes("This channel does not exist, or you cannot see it."))`, { what: "the notice" });
      await p.goto(t.servers.alertsaz.url + "alerts#alert=api-latency");
      await waitBuilder(p);
      await p.click(p.tid("alert-add-destination-1"));
      await p.waitSel(p.tid("alert-add-area-1"));
      const list = await p.eval(`[...document.querySelectorAll('[data-testid="alert-add-area-1"] [data-testid="alert-add-channel"]')].map((o) => o.dataset.name)`);
      t.assert(list.includes("ops-telegram") && !list.includes("billing-webhook"), "Add a destination does not list billing-webhook: " + JSON.stringify(list));
      const mark = await p.eval(`(() => { const m = document.querySelector('[data-testid="alert-title-row"] .chan[data-channel="billing-webhook"]'); return m && m.querySelector("use").getAttribute("href").split("#")[1].replace(/^hune-icon-/, ""); })()`);
      t.eq(mark, "bell", "the generic icon");
    },
  },

  {
    id: "B797",
    name: "the cards have one shape: Silence, Disable, the pencil or the lock, the state badge, the four cells of the line (highest, interval, last, next) and the two buttons at one width are at the same place on each card, whatever the state and the right of the reader (30a.7 rules 13 and 14)",
    server: "alerts",
    servers: ["alertsaz"],
    timeout: 200000,
    async run(t) {
      const shape = (p) => p.eval(`(() => {
        const out = [];
        for (const c of document.querySelectorAll('[data-testid^="alert-card-"][data-state]')) {
          const r = c.getBoundingClientRect();
          if (!r.width) continue;
          const at = (sel, k) => { const e = c.querySelector(sel); if (!e) return null; const b = e.getBoundingClientRect(); return Math.round(k === "right" ? r.right - b.right : k === "left" ? b.left - r.left : k === "width" ? b.width : b.top - r.top); };
          const cells = [...c.querySelectorAll(".acard__facts > .acell")];
          const badge = c.querySelector(".acard__name .state");
          const bb = badge ? badge.getBoundingClientRect() : null;
          out.push({ uid: c.dataset.testid.slice(11), state: c.dataset.state, w: Math.round(r.width), sil: at('[data-testid$="-silence"]', "right"), ctl: at('[data-testid$="-control"]', "right"), mark: at('.acard__acts > .amark', "right"), n: cells.length,
            facts: cells[0] ? Math.round(cells[0].getBoundingClientRect().top - r.top) : null, runs: cells.map((e) => Math.round(e.getBoundingClientRect().left - r.left)).join(), ctlTop: at('[data-testid$="-control"]', "top"),
            badge: bb ? [Math.round(bb.left - r.left), Math.round(bb.width), Math.round(bb.top - r.top)].join() : null, silW: at('[data-testid$="-silence"]', "width"), ctlW: at('[data-testid$="-control"]', "width") });
        }
        return out;
      })()`);
      const p = await openAlerts(t, "?open=all", { width: 1500, height: 6000 });
      await p.waitSel(p.tid("alert-card-api-latency"));
      await p.idle();
      const cards = await shape(p);
      t.assert(cards.length >= 10, "the cards: " + cards.length);
      const states = new Set(cards.map((c) => c.state));
      t.assert(states.size >= 3, "several states: " + [...states].join());
      // The cards of one row have one width. The offsets are the same for all of them.
      const keys = ["w", "sil", "ctl", "mark", "n", "facts", "runs", "ctlTop", "badge", "silW", "ctlW"];
      for (const k of keys) {
        const values = [...new Set(cards.map((c) => c[k]))];
        t.eq(values.length, 1, `${k} is the same on each card: ${JSON.stringify(cards.map((c) => [c.uid, c[k]]))}`);
      }
      // The same for a reader with alert.read only: the buttons are dimmed and the lock is where the pencil was.
      const v = await asSubject(t, "viewer", "alerts?open=all", { width: 1500, height: 6000 });
      await v.waitSel(v.tid("alert-card-api-latency"));
      await v.idle();
      const seen = await shape(v);
      for (const k of keys) t.eq([...new Set(seen.map((c) => c[k]))].length, 1, `${k} is the same on each card of the viewer`);
      t.eq([cards[0].sil, cards[0].ctl, cards[0].mark], [seen[0].sil, seen[0].ctl, seen[0].mark], "the same places for the viewer and for the writer");
      t.eq(await v.attr(`${v.tid("alert-card-api-latency-lock")}`, "data-tooltip"), "Read only: needs alert.write", "the lock of a viewer");
      t.eq(await p.attr(`${p.tid("alert-card-api-latency-edit")}`, "data-tooltip"), "Edit the alert", "the pencil of a writer");
    },
  },

  {
    id: "B774",
    name: "a viewer with alert.read only: the note 'View only.', no New alert, Add alert, Rename, Disable, Enable, Delete, Save or Silence, the builder in read mode",
    server: "alerts",
    servers: ["alertsaz"],
    async run(t) {
      const p = await asSubject(t, "viewer", "alerts?open=all");
      t.eq(await textOf(p, ".viewer-note"), "View only. Ask for alert.write or alert.control.", "the note");
      t.eq(await p.eval(`document.querySelector(".viewer-note").hidden`), false, "the note shows");
      const none = await p.eval(`({
        newAlert: !!document.querySelector('[data-testid="alerts-new"]'),
        add: document.querySelectorAll('[data-testid$="-add"]').length,
        rename: document.querySelectorAll('[data-tooltip^="Rename the group"]').length,
        // A card keeps Silence and Disable, dimmed (30a.7 rule 12): none of them acts.
        live: [...document.querySelectorAll('[data-testid^="alert-card-"][data-testid$="-control"], [data-testid^="alert-card-"][data-testid$="-silence"]')].filter((e) => e.getAttribute("aria-disabled") !== "true").length,
        dim: document.querySelectorAll('[data-testid^="alert-card-"][data-testid$="-control"][aria-disabled="true"]').length,
      })`);
      t.assert(none.dim >= 10, "Disable is dimmed on each card: " + none.dim);
      t.eq({ ...none, dim: 0 }, { newAlert: false, add: 0, rename: 0, live: 0, dim: 0 }, "no control that acts");
      t.eq(await p.attr(`${p.tid("alert-card-api-latency-control")}`, "data-tooltip"), "You have no alert.control", "the reason of Disable");
      t.eq(await p.attr(`${p.tid("alert-card-api-latency-silence")}`, "data-tooltip"), "You have no alert.silence", "the reason of Silence");
      t.assert((await p.count('[data-testid^="alert-card-"][data-state]')) >= 10, "the cards show");
      await p.goto(t.servers.alertsaz.url + "alerts#alert=api-latency");
      await waitBuilder(p);
      t.eq(await p.exists(p.tid("alert-read-note")), false, "the builder in read mode has no note");
      t.eq([await p.exists(p.tid("alert-delete")), await p.exists(p.tid("alert-control")), await p.exists(p.tid("alert-silence")), await p.exists(p.tid("alert-save"))], [false, false, false, false], "no Delete, Disable, Silence or Save");
      t.eq(await p.exists(p.tid("alert-dry-run")), false, "no Dry run");
      // The server agrees: a save of the viewer is refused.
      const a = alertApi(t.servers.alertsaz, () => t.authz.headers("viewer"));
      const g = await a.get("api-latency");
      t.eq((await a.save("api-latency", g.etag, g.json.document)).status, 403, "the server refuses the save of a viewer");
    },
  },

  {
    id: "B794",
    name: "a read-only instance: no New alert, Add alert, Rename, Disable or Delete and no mark; each group and each card has Silence; the builder in read mode with no Dry run; the line File and the row File",
    server: "alertsro",
    timeout: 180000,
    async run(t) {
      const s = await t.api.session();
      t.eq([s.json.alerting && s.json.alerting.enabled, s.json.read_only], [true, true], "the module is on and the instance is read-only");
      const p = await openAlerts(t, "?open=all", { width: 1400, height: 1100 });
      t.eq(await p.exists(p.tid("alerts-new")), false, "no New alert");
      t.eq(await readOnlyMarks(p), [], "no badge, no lock and no word Read-only on the alert list");
      const groups = await p.eval(`[...document.querySelectorAll('[data-folder]')].filter((g) => !g.hidden).map((g) => ({ id: g.dataset.folder, silence: !!g.querySelector('[data-testid$="-silence"]'), add: !!g.querySelector('[data-testid$="-add"]'), rename: !!g.querySelector('[data-tooltip^="Rename the group"]'), control: !!g.querySelector('[data-testid="alert-group-' + g.dataset.folder + '-control"]') }))`);
      t.eq(groups, [{ id: "reports", silence: true, add: false, rename: false, control: false }], "each group: Silence only, no Add alert, no Rename and no Disable");
      const cards = await p.eval(`[...document.querySelectorAll('[data-testid^="alert-card-"][data-state]')].map((c) => ({ uid: c.dataset.testid.slice(11), silence: !!c.querySelector('[data-testid$="-silence"]') && c.querySelector('[data-testid$="-silence"]').getAttribute("aria-disabled") !== "true", control: !!c.querySelector('[data-testid$="-control"]'), badge: !!c.querySelector(".ro-badge, .acard__acts .amark") }))`);
      t.eq(cards.map((c) => [c.uid, c.silence, c.control, c.badge]), [["nightly-export", true, false, false], ["report-pager", true, false, false]], "Silence on each card, no Disable (not drawn, not dimmed), no badge and no lock");
      // The Silence of a group makes one folder silence.
      await p.click(p.tid("alert-group-reports-silence"));
      await p.waitFor(`document.querySelector('[data-testid="alert-group-reports-silence"]')?.textContent.trim() === "Unsilence"`, { what: "the group silence" });
      const post = p.requests.find((r) => r.method === "POST" && r.url.endsWith("api/silences"));
      t.eq(Object.keys(JSON.parse(post.body)).sort(), ["end_ms", "folder", "note", "start_ms"], "one folder silence");
      await p.click(p.tid("alert-group-reports-silence"));
      await p.waitFor(`document.querySelector('[data-testid="alert-group-reports-silence"]')?.textContent.trim() === "Silence"`, { what: "Unsilence" });
      // The builder in read mode, no Dry run, the line File in the toolbar, the row File and the head of the menu.
      await p.goto(t.url("alerts#alert=report-pager"));
      await waitBuilder(p);
      t.eq([await p.exists(p.tid("alert-read-note")), await p.exists(p.tid("alert-dry-run")), await p.exists(p.tid("alert-save"))], [false, false, false], "no note, no Dry run and no Save on a read-only instance");
      t.eq([await p.exists(p.tid("alert-delete")), await p.exists(p.tid("alert-control"))], [false, false], "no Delete and no Disable on the page of the alert");
      t.eq(await readOnlyMarks(p), [], "no badge, no lock and no word Read-only on the page of the alert");
      t.assert((await p.eval(`document.querySelector(".ab-toolbar").textContent`)).includes("File reports/report-pager.alert.json"), "the toolbar shows File and the path");
      await p.click(p.tid("alert-versions"));
      await p.waitSel(p.tid("alert-versions-menu"));
      t.eq(await textsOf(p, `${p.tid("alert-versions-menu")} .ab-vrow__n`), ["File"], "the row File");
      t.eq(await textOf(p, `${p.tid("alert-versions-menu")} .ab-pop__head`), "File reports/report-pager.alert.json: no version in Hune.", "the head of the menu");
      // The server agrees: a save, a delete and a disable are refused with read_only_store.
      const a = alertApi(t.server);
      const g = await a.get("report-pager");
      const save = await a.save("report-pager", g.etag, g.json.document);
      t.eq([save.status, save.json.error.code], [403, "read_only_store"], "the save is refused");
      const control = await a.control("report-pager", g.etag, false);
      t.eq([control.status, control.json.error.code], [403, "read_only_store"], "the disable is refused");
      void metricSql;
      void sleep;
    },
  },
];
