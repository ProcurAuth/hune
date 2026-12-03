// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases of the access of the alert pages (32.17, 30a.19): the subjects of fake-pdp on the server `alertsaz` (lib/alerts.mjs, alertPolicy),
// and the read-only deployment `alertsro` with `storage.read_only = true` and `alerting.postgres` (26.1a).
import { alertApi } from "../lib/alerts.mjs";
import { metricSql } from "../lib/alert_fixture.mjs";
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
    name: "the refusals of the Dry run: a source with no source.query gives its refusal in the card and no request; with no access.write the button is not active",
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
      t.eq([await v.attr(v.tid("alert-dry-run"), "aria-disabled"), await tipOf(v, v.tid("alert-dry-run"))], ["true", "Dry run needs alert.write and source.query"], "no access.write");
    },
  },

  {
    id: "B773",
    name: "a subject with no channel.notify on billing-webhook: no row, #channel=billing-webhook gives the notice, 'Add a channel…' does not list it, its mark has the generic icon",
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
      const list = await p.eval(`[...document.querySelectorAll('[data-testid="alert-options"] select option')].map((o) => o.value)`);
      t.assert(list.includes("ops-telegram") && !list.includes("billing-webhook") || !list.some((x) => x === "billing-webhook"), "Add a channel… does not list billing-webhook: " + JSON.stringify(list));
      const mark = await p.eval(`(() => { const m = document.querySelector('[data-testid="alert-title-row"] .chan[data-channel="billing-webhook"]'); return m && m.querySelector("use").getAttribute("href").split("#")[1].replace(/^hune-icon-/, ""); })()`);
      t.eq(mark, "bell", "the generic icon");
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
      t.eq(await textOf(p, p.tid("alert-read-note")), "Read only: needs alert.write", "the builder in read mode");
      t.eq([await p.exists(p.tid("alert-delete")), await p.exists(p.tid("alert-control")), await p.exists(p.tid("alert-silence")), await p.exists(p.tid("alert-save"))], [false, false, false, false], "no Delete, Disable, Silence or Save");
      t.eq(await p.attr(p.tid("alert-dry-run"), "aria-disabled"), "true", "the Dry run is not active");
      // The server agrees: a save of the viewer is refused.
      const a = alertApi(t.servers.alertsaz, () => t.authz.headers("viewer"));
      const g = await a.get("api-latency");
      t.eq((await a.save("api-latency", g.etag, g.json.document)).status, 403, "the server refuses the save of a viewer");
    },
  },

  {
    id: "B794",
    name: "a read-only deployment: no New alert, Add alert or Rename; each group with Read-only files and Silence; the lock and Silence on each card; the builder in read mode; the Dry run refused; the row File",
    server: "alertsro",
    timeout: 180000,
    async run(t) {
      const s = await t.api.session();
      t.eq(s.json.alerting && s.json.alerting.enabled, true, "the module is on");
      const p = await openAlerts(t, "?open=all", { width: 1400, height: 1100 });
      t.eq(await p.exists(p.tid("alerts-new")), false, "no New alert");
      const groups = await p.eval(`[...document.querySelectorAll('[data-folder]')].filter((g) => !g.hidden).map((g) => ({ id: g.dataset.folder, ro: g.querySelector(".ro-badge")?.textContent.trim(), silence: !!g.querySelector('[data-testid$="-silence"]'), add: !!g.querySelector('[data-testid$="-add"]'), rename: !!g.querySelector('[data-tooltip^="Rename the group"]'), control: !!g.querySelector('[data-testid="alert-group-' + g.dataset.folder + '-control"]') }))`);
      t.eq(groups, [{ id: "reports", ro: "Read-only files", silence: true, add: false, rename: false, control: false }], "each group: Read-only files and Silence");
      const cards = await p.eval(`[...document.querySelectorAll('[data-testid^="alert-card-"][data-state]')].map((c) => ({ uid: c.dataset.testid.slice(11), lock: !!c.querySelector('.acard__acts .amark[aria-label$="change enabled in the file"]'), silence: c.querySelector('[data-testid$="-silence"]')?.getAttribute("aria-disabled") !== "true", control: c.querySelector('[data-testid$="-control"]')?.getAttribute("aria-disabled") === "true", badge: !!c.querySelector(".ro-badge") }))`);
      t.eq(cards.map((c) => [c.uid, c.lock, c.silence, c.control, c.badge]), [["nightly-export", true, true, true, false], ["report-pager", true, true, true, false]], "the lock and Silence, Disable dimmed, no badge");
      // The Silence of a group makes one folder silence.
      await p.click(p.tid("alert-group-reports-silence"));
      await p.waitFor(`document.querySelector('[data-testid="alert-group-reports-silence"]')?.textContent.trim() === "Unsilence"`, { what: "the group silence" });
      const post = p.requests.find((r) => r.method === "POST" && r.url.endsWith("api/silences"));
      t.eq(Object.keys(JSON.parse(post.body)).sort(), ["end_ms", "folder", "note", "start_ms"], "one folder silence");
      await p.click(p.tid("alert-group-reports-silence"));
      await p.waitFor(`document.querySelector('[data-testid="alert-group-reports-silence"]')?.textContent.trim() === "Silence"`, { what: "Unsilence" });
      // The builder in read mode, the Dry run refused, the row File.
      await p.goto(t.url("alerts#alert=report-pager"));
      await waitBuilder(p);
      t.eq(await textOf(p, p.tid("alert-read-note")), "Read-only file reports/report-pager.alert.json", "the read note");
      t.eq([await p.attr(p.tid("alert-dry-run"), "aria-disabled"), await tipOf(p, p.tid("alert-dry-run"))], ["true", "Dry run is not possible on a read-only file. Check the alert on a Hune with a PostgreSQL primary store."], "the Dry run of a read-only deployment");
      await p.click(p.tid("alert-versions"));
      await p.waitSel(p.tid("alert-versions-menu"));
      t.eq(await textsOf(p, `${p.tid("alert-versions-menu")} .ab-vrow__n`), ["File"], "the row File");
      void metricSql;
      void sleep;
    },
  },
];
