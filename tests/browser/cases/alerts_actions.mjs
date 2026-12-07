// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases of the actions of the alerts page (32.17): Disable and Enable of a group and of a card (30a.6, 30a.7 rule 11), the Silence of a
// card and of a group, the form of a silence and an active silence (30a.17), and the title row of the workspace with Delete (30a.8). Each case
// that changes a state makes alerts of its own in a folder of its own, and removes them at the end, so the fixture keeps its states.
import { alertApi, alertPolicy, prepareMetrics, setValues } from "../lib/alerts.mjs";
import { alertDoc, metricSql } from "../lib/alert_fixture.mjs";
import { chartOf, clearNotices, openAlert, openAlerts, openGroup, scratchAlerts, sleep, textOf, textsOf, tipOf, waitBuilder, waitChart, waitNotice } from "../lib/alert_h.mjs";

const AGE = "\\d+ (s|min|h|d)";
const HM = "\\d\\d:\\d\\d";
const re = (s) => new RegExp(s);

/** A scratch alert on the metric `metric` (one host `x`) with one warning level above 10. */
const scratch = (uid, title, metric, extra = {}) =>
  alertDoc({ uid, title, sql: metricSql(metric), steps: [{ severity: "warning", is: "above", values: [10] }], notify: [{ after: "0m", channels: ["portal-oncall"] }], ...extra });

/** The JSON bodies of the requests of the page whose URL ends with `tail`, for a method. */
const bodies = (p, tail, method) => p.requests.filter((r) => r.method === method && r.url.split("?")[0].endsWith(tail)).map((r) => ({ body: r.body ? JSON.parse(r.body) : null, headers: r.headers }));

export const cases = [
  {
    id: "B714",
    name: "Disable and Enable of a group: one control request at a time with a version and the message '', the notices, and a refusal of fake-pdp for one alert",
    server: "alerts",
    servers: ["alertsaz"],
    timeout: 240000,
    async run(t) {
      await prepareMetrics(t.ch);
      await setValues(t.ch, [["grp", "x", 1]]);
      const docs = [scratch("grp-a", "Group A", "grp"), scratch("grp-b", "Group B", "grp"), scratch("grp-c", "Group C", "grp", { enabled: false })];
      const cleanup = await scratchAlerts(t, "grp", "Group of B714", docs);
      try {
        const a = alertApi(t.server);
        const p = await openAlerts(t);
        t.eq(await textOf(p, p.tid("alert-group-grp-control")), "Disable", "the group has an enabled alert: Disable");
        const held = [];
        const hold = p.holdWhen((r) => r.method === "POST" && /api\/alerts\/grp-[abc]\/control$/.test(r.url) && (held.push(r.url), true));
        await clearNotices(p);
        await p.click(p.tid("alert-group-grp-control"));
        await p.waitFor(`true`);
        await sleep(600);
        t.eq(p.requests.filter((r) => /control$/.test(r.url)).length, 1, "one control request at a time");
        hold.release();
        await waitNotice(p, /^Each alert of the group is disabled: one version for each alert\.$/);
        const sent = bodies(p, "/control", "POST");
        t.eq(sent.map((s) => s.body), [{ enabled: false, message: "" }, { enabled: false, message: "" }], "a request for each enabled alert, with the message ''");
        t.assert(sent.every((s) => /^"[0-9a-f]{64}"$/.test(s.headers["If-Match"] || s.headers["if-match"])), "each request has If-Match");
        for (const uid of ["grp-a", "grp-b"]) {
          const h = await a.history(uid);
          t.eq(h.json.items[0].kind, "disable", `the version of ${uid}`);
        }
        await p.waitFor(`document.querySelector('[data-testid="alert-group-grp-control"]')?.textContent.trim() === "Enable"`, { what: "the button Enable" });
        await p.click(p.tid("alert-group-grp-control"));
        await waitNotice(p, /^Each alert of the group is enabled: one version for each alert\.$/);
        t.eq(bodies(p, "/control", "POST").length, 5, "Enable sends one request for each of the three alerts");
      } finally {
        await cleanup();
      }
      // A refusal of fake-pdp for one alert (mode authzen): the list gave alert.control on the folder, then the PDP refuses grp-z2.
      const az = t.servers.alertsaz;
      const cleanupAz = await scratchAlerts(t, "grpaz", "Group AZ", [scratch("grp-z1", "Zone one", "grp"), scratch("grp-z2", "Zone two", "grp")], { server: az, headers: () => t.authz.headers("author") });
      const q = await t.page();
      t.allow(q, /Failed to load resource: the server responded with a status of 403/);
      await q.setHeaders(t.authz.headers("author"));
      await q.goto(az.url + "alerts");
      await q.waitSel(q.tid("alert-group-grpaz-control"));
      await q.idle();
      await sleep(1500);
      // fake-pdp starts again with the new policy: a read of the page in that window gets 503 pdp_unavailable (27.16).
      t.allow(q, /Failed to load resource: the server responded with a status of 503/);
      await t.authz.usePolicy((doc) => {
        const pol = alertPolicy(doc);
        const s = pol.subjects.find((x) => x.id === "author");
        s.grants = s.grants.filter((g) => g.action !== "alert.control").concat([{ action: "alert.control", resource: "service:hune-browser/folder:grpaz/alert:grp-z1" }]);
        return pol;
      });
      try {
        await clearNotices(q);
        await q.click(q.tid("alert-group-grpaz-control"));
        await waitNotice(q, /^1 alert of Group AZ is not changed: Zone two\.$/);
      } finally {
        await t.authz.usePolicy(alertPolicy);
        await cleanupAz();
      }
    },
  },

  {
    id: "B723",
    name: "Disable and Enable of a card: the control route with If-Match and the message '', the card draws again in its group, the draw counters of the other groups stay",
    server: "alerts",
    timeout: 180000,
    async run(t) {
      await prepareMetrics(t.ch);
      await setValues(t.ch, [["card", "x", 1]]);
      const cleanup = await scratchAlerts(t, "card", "Cards of B723", [scratch("card-a", "Card A", "card")]);
      try {
        const p = await openAlerts(t, "?open=card", { width: 1400, height: 5000 });
        for (const g of ["api", "card"]) await waitChart(p, `alert-group-${g}-chart`);
        await sleep(800);
        const before = (await chartOf(p, "alert-group-api-chart")).draws;
        t.eq(await textOf(p, p.tid("alert-card-card-a-control")), "Disable", "the card button");
        await p.click(p.tid("alert-card-card-a-control"));
        await p.waitFor(`document.querySelector('[data-testid="alert-card-card-a"]')?.dataset.state === "disabled"`, { what: "the card draws again as Disabled" });
        const sent = bodies(p, "/card-a/control", "POST");
        t.eq(sent.map((s) => s.body), [{ enabled: false, message: "" }], "the control route with the message ''");
        t.assert(/^"[0-9a-f]{64}"$/.test(sent[0].headers["If-Match"] || ""), "If-Match");
        t.eq(await textOf(p, p.tid("alert-card-card-a-control")), "Enable", "Enable after Disable");
        t.eq(await p.eval(`document.activeElement.dataset.testid`), "alert-card-card-a-control", "AP-03: the button of the card keeps the focus after Disable");
        await sleep(800);
        t.eq((await chartOf(p, "alert-group-api-chart")).draws, before, "the chart of another group does not draw again");
        await p.click(p.tid("alert-card-card-a-control"));
        await p.waitFor(`document.querySelector('[data-testid="alert-card-card-a"]')?.dataset.state === "ok"`, { what: "the card enabled again" });
        t.eq(bodies(p, "/card-a/control", "POST").map((s) => s.body.enabled), [false, true], "Enable");
        t.eq(await p.eval(`document.activeElement.dataset.testid`), "alert-card-card-a-control", "AP-03: the button of the card keeps the focus after Enable");
        // The Disable of the group: the button of the group keeps the focus after the page draws again.
        await p.click(p.tid("alert-group-card-control"));
        await p.waitFor(`document.querySelector('[data-testid="alert-card-card-a"]')?.dataset.state === "disabled"`, { what: "the group disabled" });
        t.eq(await p.eval(`document.activeElement.dataset.testid`), "alert-group-card-control", "AP-03: the button of the group keeps the focus");
      } finally {
        await cleanup();
      }
    },
  },

  {
    id: "B724",
    name: "the Silence of a card: aria-pressed, one uid silence of quick_silence with its note, the notice and the tooltip, Unsilence cancels each uid silence, the muted bell, a folder silence only",
    server: "alerts",
    timeout: 180000,
    async run(t) {
      await prepareMetrics(t.ch);
      await setValues(t.ch, [["sil", "x", 50], ["sil", "y", 60]]);
      const cleanup = await scratchAlerts(t, "silc", "Silence cards", [scratch("sil-a", "Silence A", "sil")]);
      const a = alertApi(t.server);
      try {
        await a.waitItem("sil-a", (i) => i.status && i.status.state === "firing");
        const p = await openAlerts(t, "?open=silc");
        const btn = p.tid("alert-card-sil-a-silence");
        t.eq([await textOf(p, btn), await p.attr(btn, "aria-pressed"), await tipOf(p, btn)], ["Silence", "false", "Silence for 1 hour. Options: open the alert."], "the button at first");
        await clearNotices(p);
        await p.click(btn);
        const text = await waitNotice(p, re(`^Silence A silenced until ${HM} UTC\\.$`));
        const post = bodies(p, "api/silences", "POST")[0].body;
        t.eq([post.uid, post.end_ms - post.start_ms, post.note, Object.keys(post).sort()], ["sil-a", 3600000, "Silenced from the card", ["end_ms", "note", "start_ms", "uid"]], "one uid silence of quick_silence_ms");
        t.assert(text.includes(new Date(post.end_ms).toISOString().slice(11, 16)), "the end in UTC: " + text);
        await p.waitFor(`document.querySelector('[data-testid="alert-card-sil-a-silence"]')?.getAttribute("aria-pressed") === "true"`, { what: "Unsilence" });
        t.eq(await textOf(p, btn), "Unsilence", "the button Unsilence");
        t.eq(await p.exists(`${p.tid("alert-card-sil-a")} .acard__name .amark`), false, "no muted bell on the card: the button is the one mark of a silence");
        // A series silence too: Unsilence cancels both.
        const s2 = await a.silence({ uid: "sil-a", series: "host=x", start_ms: Date.now(), end_ms: Date.now() + 600000, note: "B724 series" });
        t.eq(s2.status, 201, "a series silence");
        // The refresh draws the card again with both silences. Wait for the new button: a click on the old one cancels one silence only.
        await p.eval(`window.__b724 = document.querySelector('[data-testid="alert-card-sil-a-silence"]')`);
        await p.click(p.tid("refresh-now"));
        await p.waitFor(`(() => { const e = document.querySelector('[data-testid="alert-card-sil-a-silence"]'); return e !== null && e !== window.__b724; })()`, { what: "the card drawn again" });
        await p.idle();
        await clearNotices(p);
        await p.click(btn);
        await waitNotice(p, /^2 silences of Silence A cancelled\.$/);
        t.eq(p.requests.filter((r) => r.method === "DELETE" && /api\/silences\//.test(r.url)).length, 2, "two cancels");
        await p.waitFor(`document.querySelector('[data-testid="alert-card-sil-a-silence"]')?.getAttribute("aria-pressed") === "false"`, { what: "Silence again" });
        // A folder silence only: the card button reads Unsilence, pressed and dimmed, with its tooltip.
        const f = await a.silence({ folder: "silc", start_ms: Date.now(), end_ms: Date.now() + 600000, note: "B724 folder" });
        t.eq(f.status, 201, "a folder silence");
        await p.click(p.tid("refresh-now"));
        await p.waitFor(`document.querySelector('[data-testid="alert-card-sil-a-silence"]')?.getAttribute("aria-disabled") === "true"`, { what: "the button not active" });
        t.eq([await textOf(p, btn), await p.attr(btn, "aria-pressed")], ["Unsilence", "true"], "the button reads Unsilence, pressed, for a silence of the group");
        t.eq(await tipOf(p, btn), "Silenced by the group: Unsilence on the group card.", "the tooltip of a folder silence");
        await a.cancelSilence(f.json.id);
      } finally {
        await cleanup();
      }
    },
  },

  {
    id: "B725",
    name: "the Silence of a group: one folder silence of the same length and note, the tooltip, Unsilence while it is active, the two notices",
    server: "alerts",
    timeout: 180000,
    async run(t) {
      await prepareMetrics(t.ch);
      await setValues(t.ch, [["silg", "x", 1]]);
      const cleanup = await scratchAlerts(t, "silg", "Silence group", [scratch("silg-a", "Silg A", "silg")]);
      try {
        const p = await openAlerts(t);
        const btn = p.tid("alert-group-silg-silence");
        t.eq([await textOf(p, btn), await tipOf(p, btn), await p.attr(btn, "aria-pressed")], ["Silence", "Silence the group for 1 hour. Options: open an alert.", "false"], "the group button");
        await clearNotices(p);
        await p.click(btn);
        await waitNotice(p, re(`^Silence group silenced until ${HM} UTC\\.$`));
        const post = bodies(p, "api/silences", "POST")[0].body;
        t.eq([post.folder, post.end_ms - post.start_ms, post.note, post.uid], ["silg", 3600000, "Silenced from the card", undefined], "one folder silence");
        await p.waitFor(`document.querySelector('[data-testid="alert-group-silg-silence"]')?.textContent.trim() === "Unsilence"`, { what: "Unsilence" });
        // The group card is drawn again after the silence: click the new button, not the old one.
        const again = p.tid("alert-group-silg-silence");
        t.eq(await p.attr(again, "aria-pressed"), "true", "aria-pressed");
        await clearNotices(p);
        await p.click(again);
        await waitNotice(p, /^1 silence of Silence group cancelled\.$/);
      } finally {
        await cleanup();
      }
    },
  },

  {
    id: "B726",
    name: "the form of a silence: it opens under the title row and closes at a second click, Series with the keys in byte order, Until, the preview, the note error, Escape and Cancel",
    server: "alerts",
    timeout: 180000,
    async run(t) {
      const p = await openAlert(t, "api-latency", { width: 1400, height: 1000 });
      await p.waitSel(p.tid("alert-silence"));
      await p.click(p.tid("alert-silence"));
      await p.waitSel(p.tid("alert-silence-form"));
      t.eq(await p.eval(`document.querySelector('[data-testid="alert-title-row"]').nextElementSibling.contains(document.querySelector('[data-testid="alert-silence-form"]'))`), true, "under the title row");
      t.eq(await p.attr(p.tid("alert-silence"), "aria-expanded"), "true", "aria-expanded");
      await p.waitFor(`document.querySelectorAll('[data-testid="silence-series"] option').length === 9`, { what: "the keys of the values read" });
      const keys = await p.eval(`[...document.querySelectorAll('[data-testid="silence-series"] option')].map((o) => o.textContent)`);
      t.eq(keys, ["Each series", ...[1, 2, 3, 4, 5, 6, 7, 8].map((i) => `host=h${i}`)], "Each series and the 8 keys in byte order");
      const read = p.requests.find((r) => /api\/alerts\/api-latency\/values\?/.test(r.url) && new URL(r.url).searchParams.get("max_points") === "1");
      t.assert(read && new URL(read.url).searchParams.get("max_series") === "50", "one values read with max_series 50 and max_points 1");
      const lengths = await p.eval(`[...document.querySelectorAll('[data-testid="silence-until"] option')].map((o) => [o.textContent, o.selected])`);
      t.eq(lengths.map((l) => l[0]), ["30 minutes", "1 hour", "2 hours", "4 hours", "8 hours", "1 day", "3 days", "7 days"], "the 8 lengths up to max_silence");
      t.eq(lengths.find((l) => l[1])[0], "1 hour", "1 hour is chosen");
      t.assert(/^Ends \d\d-\d\d \d\d:\d\d UTC$/.test(await textOf(p, `${p.tid("alert-silence-form")} .muted-note`)), "Ends <MM-DD HH:MM> UTC");
      const prev = () => textOf(p, ".sil-strip__prev");
      t.eq(await prev(), "Affected open series: 3 · host=h1, host=h2, host=h3", "the preview of each series");
      await p.select(p.tid("silence-series"), "host=h2");
      t.eq(await prev(), "Affected open series: 1 · host=h2", "a member of the incident");
      const incReads = () => p.requests.filter((r) => /api\/incidents\/[0-9a-f-]{36}$/.test(r.url)).length;
      await p.select(p.tid("silence-series"), "host=h7");
      await p.waitFor(`document.querySelector(".sil-strip__prev").textContent === "Affected open series: 0"`, { what: "a key that is not a member" });
      await p.select(p.tid("silence-series"), "host=h8");
      await sleep(300);
      t.eq(incReads(), 1, "the page reads the incident one time");
      // An empty note: the error and no request.
      const posts = () => p.requests.filter((r) => r.method === "POST" && r.url.endsWith("api/silences")).length;
      await p.click(p.tid("silence-send"));
      t.eq([await textOf(p, `${p.tid("alert-silence-form")} .field-error`), await p.eval(`document.querySelector('[data-testid="alert-silence-form"] .field-error').hidden`), posts()], ["Write a note: 1 to 500 characters.", false, 0], "an empty note");
      // Escape gives the focus back to Silence; a second click closes the form.
      await p.focus(p.tid("silence-note"));
      await p.press("Escape");
      await p.waitGone(p.tid("alert-silence-form"));
      t.eq(await p.eval(`document.activeElement?.dataset.testid`), "alert-silence", "Escape gives the focus back to Silence");
      await p.click(p.tid("alert-silence"));
      await p.waitSel(p.tid("alert-silence-form"));
      await p.click(p.tid("alert-silence"));
      await p.waitGone(p.tid("alert-silence-form"));
      await p.click(p.tid("alert-silence"));
      await p.waitSel(p.tid("alert-silence-form"));
      await p.clickText(`${p.tid("alert-silence-form")} button`, "Cancel");
      await p.waitGone(p.tid("alert-silence-form"));
      t.eq(await p.eval(`document.activeElement?.dataset.testid`), "alert-silence", "Cancel gives the focus back to Silence");
      // The Error incident in the preview.
      await p.goto(t.url("alerts#alert=db-lag"));
      await p.waitSel(p.tid("alert-silence"));
      await p.click(p.tid("alert-silence"));
      await p.waitSel(p.tid("alert-silence-form"));
      t.eq(await prev(), "Affected open series: 1 · the Error incident", "the Error incident");
      // An alert of 60 series: the row of the keys not listed.
      await prepareMetrics(t.ch);
      const cleanup = await scratchAlerts(t, "many", "Many series", [alertDoc({ uid: "many-series", title: "Many series", sql: "SELECT concat('s', leftPad(toString(number), 2, '0')) AS host, toFloat64(number) AS value FROM numbers(60)", steps: [{ severity: "warning", is: "above", values: [1000] }], notify: [{ after: "0m", channels: ["portal-oncall"] }] })]);
      try {
        await alertApi(t.server).waitItem("many-series", (i) => i.status && i.status.series_total === 60);
        await sleep(6000);
        const q = await openAlert(t, "many-series");
        await q.waitSel(q.tid("alert-silence"));
        await q.click(q.tid("alert-silence"));
        await q.waitFor(`[...document.querySelectorAll('[data-testid="silence-series"] option')].some((o) => o.disabled)`, { what: "the row of the keys not listed" });
        const last = await q.eval(`(() => { const o = [...document.querySelectorAll('[data-testid="silence-series"] option')]; return [o.length, o[o.length - 1].textContent, o[o.length - 1].disabled]; })()`);
        t.eq(last, [52, "10 more series: not listed", true], "50 keys, then the row of the 10 keys not listed");
      } finally {
        await cleanup();
      }
    },
  },

  {
    id: "B727",
    name: "an active silence: the event with Active and Cancel, the question, the DELETE and its notice; the alert of the folder reports keeps Silence; too_many gives its text",
    server: "alerts",
    timeout: 180000,
    async run(t) {
      await prepareMetrics(t.ch);
      await setValues(t.ch, [["act", "x", 1]]);
      const cleanup = await scratchAlerts(t, "act", "Active silences", [scratch("act-a", "Active A", "act")]);
      const a = alertApi(t.server);
      try {
        const s = await a.silence({ uid: "act-a", start_ms: Date.now(), end_ms: Date.now() + 3600000, note: "B727 note" });
        t.eq(s.status, 201, "the silence");
        const p = await openAlert(t, "act-a", { tab: "history", width: 1400, height: 1200 });
        await p.waitFor(`[...document.querySelectorAll('[data-testid="alert-history"] .ev')].some((e) => e.textContent.includes("Silence started"))`, { what: "the silence event" });
        const row = `${p.tid("alert-history")} .ev .ev__act`;
        t.eq(await textsOf(p, `${row} .badge, ${row} button`), ["Active", "Cancel"], "Active and Cancel");
        await p.clickText(`${row} button`, "Cancel");
        t.eq(await textsOf(p, `${row} .ev__ask, ${row} button`), ["Cancel this silence?", "Cancel the silence", "Keep"], "the question");
        await p.clickText(`${row} button`, "Keep");
        t.eq(await textsOf(p, `${row} button`), ["Cancel"], "Keep");
        await p.clickText(`${row} button`, "Cancel");
        await clearNotices(p);
        await p.clickText(`${row} button`, "Cancel the silence");
        await waitNotice(p, /^The silence is cancelled\.$/);
        t.assert(p.requests.some((r) => r.method === "DELETE" && r.url.endsWith(`api/silences/${s.json.id}`)), "the DELETE");
        // too_many: a fake answer of the server.
        const q = await openAlerts(t, "?open=act");
        q.fulfillWhen((r) => r.method === "POST" && r.url.endsWith("api/silences"), { status: 422, headers: { "Content-Type": "application/json" }, body: JSON.stringify({ error: { code: "invalid_silence", message: "The scope has too many silences.", retryable: false, reason: "too_many" } }) });
        t.allow(q, /Failed to load resource: the server responded with a status of 422/);
        await clearNotices(q);
        await q.click(q.tid("alert-card-act-a-silence"));
        await waitNotice(q, /^This alert has too many silences: 16 active, or 60 in one hour\.$/);
      } finally {
        await cleanup();
      }
      // An alert of the seed folder `reports` has Silence in its workspace. The read-only instance keeps Silence too (B775).
      const v = await openAlert(t, "nightly-export");
      await v.waitSel(v.tid("alert-title-row"));
      t.eq(await v.exists(v.tid("alert-silence")), true, "the alert of the folder reports has Silence");
    },
  },

  {
    id: "B728",
    name: "the title row: one line at 1366 px with the name (h1) first, the words, Silence, the reason, the line and the escalation line, sticky, and no badge; a Disable with changes keeps them and the next Save sends the new etag; Delete",
    server: "alerts",
    timeout: 200000,
    async run(t) {
      const p = await openAlert(t, "api-latency", { width: 1400, height: 900 });
      await p.waitSel(`${p.tid("alert-title-row")} .state`);
      const top = await p.eval(`(() => { const r = document.querySelector('[data-testid="alert-title-row"]'); return { words: r.querySelector(".gcard__st").textContent, ser: r.querySelector(".ws__ser")?.textContent, esc: r.querySelector(".rec--esc")?.textContent, pos: getComputedStyle(r).position, marks: r.querySelectorAll(".chan").length }; })()`);
      t.eq([top.words, top.ser, top.pos, top.marks], ["Crit", "3 of 8 series in breach", "sticky", 4], "the title row of a firing alert");
      t.assert(re(`^Step 1 of 3 sent ${AGE} ago; next in ${AGE}\\.$`).test(top.esc), "the escalation line: " + top.esc);
      // One line at 1366 px: the name is the h1 and the first item, Silence is in the row and not in the actions, and each item has the same middle.
      const q = await openAlert(t, "api-latency", { width: 1366, height: 768 });
      await q.waitSel(`${q.tid("alert-title-row")} .rec--esc`);
      const one = await q.eval(`(() => {
        const row = document.querySelector('[data-testid="alert-title-row"] .ws__title');
        const mid = (e) => { const b = e.getBoundingClientRect(); return Math.round(b.top + b.height / 2); };
        const items = [...row.children].filter((e) => e.offsetParent !== null && !e.matches(".ws__acts"));
        const acts = row.querySelector(".ws__acts");
        return {
          first: row.firstElementChild.tagName + "." + row.firstElementChild.className, name: row.firstElementChild.textContent, height: Math.round(row.getBoundingClientRect().height),
          mids: [...new Set([...items, ...acts.children].map(mid))], silenceIn: [...row.children].some((e) => e.matches('[data-testid="alert-silence"]')),
          silenceInActs: !!acts.querySelector('[data-testid="alert-silence"]'), esc: row.querySelector(".rec--esc").getAttribute("data-tooltip") || "", h1: document.querySelectorAll('[data-testid="alert-workspace"] h1').length,
          selector: document.querySelector('[data-testid="header-switcher"] .selector__text').textContent,
        };
      })()`);
      t.eq([one.first, one.name, one.silenceIn, one.silenceInActs, one.h1, one.selector], ["H1.ws__name", "API latency p95", true, false, 1, "Alerts"], "the h1 is the first item of the row, Silence is in the row");
      t.assert(one.mids.length === 1 && one.height <= 40, "the title row is one line at 1366 px: " + JSON.stringify({ mids: one.mids, height: one.height }));
      t.assert(/^Step 1, after 0m: /.test(one.esc), "the escalation text has its whole tooltip: " + one.esc);
      await p.goto(t.url("alerts#alert=db-lag"));
      await p.waitSel(`${p.tid("alert-title-row")} .ws__why`);
      t.assert(/^Query A failed: /.test(await textOf(p, `${p.tid("alert-title-row")} .ws__why`)), "the reason");
      await p.goto(t.url("alerts#alert=ingest-recover"));
      await p.waitSel(`${p.tid("alert-title-row")} .ws__rec`);
      t.assert(re(`^Back to normal\\. Clears in ${AGE}\\.`).test(await textOf(p, `${p.tid("alert-title-row")} .ws__rec`)), "the line");
      await p.goto(t.url("alerts#alert=nightly-export"));
      await p.waitSel(`${p.tid("alert-title-row")} .state`);
      t.eq(await p.exists(`${p.tid("alert-title-row")} .ro-badge`), false, "no badge in the title row (the owner has no Read-only badge)");
      // A Disable with changes keeps the changes; the next Save sends the new etag and keeps enabled.
      await prepareMetrics(t.ch);
      await setValues(t.ch, [["ttl", "x", 1]]);
      const cleanup = await scratchAlerts(t, "ttl", "Title row", [scratch("ttl-a", "Title A", "ttl")]);
      const a = alertApi(t.server);
      try {
        // A new document: the list of the page holds the alert of the case.
        await p.goto(t.url("alerts?case=b728#alert=ttl-a"));
        await waitBuilder(p);
        await p.fill(p.tid("alert-title"), "Title A changed");
        await p.waitFor(`document.querySelector('[data-testid="alert-actions"] [role=status]').textContent === "Unsaved changes"`, { what: "Unsaved changes" });
        const etag0 = (await a.get("ttl-a")).etag;
        await p.click(p.tid("alert-control"));
        await p.waitFor(`document.querySelector('[data-testid="alert-control"]')?.textContent.trim() === "Enable"`, { what: "Disabled" });
        t.eq(await p.eval(`document.activeElement.dataset.testid`), "alert-control", "AP-03: Disable keeps the focus on the button, which now says Enable");
        t.eq(await p.eval(`document.querySelector('[data-testid="alert-title"]').value`), "Title A changed", "the changes stay");
        const etag1 = (await a.get("ttl-a")).etag;
        t.assert(etag1 !== etag0, "the control made a version");
        await p.click(p.tid("alert-save"));
        await waitNotice(p, /^Saved as version 3\.$/);
        const put = p.requests.find((r) => r.method === "PUT" && r.url.endsWith("api/alerts/ttl-a"));
        t.eq(put.headers["If-Match"], `"${etag1}"`, "the Save sends the new etag");
        const h = await a.history("ttl-a");
        t.eq(h.json.items.slice(0, 2).map((v) => v.kind), ["save", "disable"], "one save version after the disable");
        t.eq((await a.get("ttl-a")).json.document.enabled, false, "the save keeps enabled = false");
        // Delete: Confirm delete and Cancel, then DELETE with If-Match and the notice on the alerts page.
        await p.click(p.tid("alert-delete"));
        t.eq(await textsOf(p, `${p.tid("alert-title-row")} .ws__acts button`), ["Confirm delete", "Cancel"], "the question of Delete");
        await p.clickText(`${p.tid("alert-title-row")} .ws__acts button`, "Cancel");
        t.eq(await p.eval(`document.activeElement.dataset.testid`), "alert-delete", "AP-03: Cancel gives the focus back to Delete");
        await p.click(p.tid("alert-delete"));
        await clearNotices(p);
        await p.click(p.tid("alert-delete-confirm"));
        await waitNotice(p, /^The alert Title A changed is deleted\.$/);
        const del = p.requests.find((r) => r.method === "DELETE" && r.url.endsWith("api/alerts/ttl-a"));
        t.assert(del && /^"[0-9a-f]{64}"$/.test(del.headers["If-Match"]), "DELETE with If-Match");
        await p.waitFor(`location.hash === "" && !!document.querySelector('[data-testid="alerts-list"]:not([hidden])')`, { what: "the alerts page" });
      } finally {
        await cleanup();
      }
    },
  },
];
