// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases of the alerts page (32.17): the addresses and the query names (30a.2), the header (30a.3), the band of open incidents (30a.4),
// the filters (30a.5), the group cards (30a.6), the alert cards (30a.7), the refresh and the way from the dashboards, on the real server `alerts`
// with the fixture of lib/alert_fixture.mjs (lib/alerts.mjs). The states come from real runs of the alert queries on ClickHouse, so a text with a
// time is checked by its form.
import { seedDocument } from "../lib/env.mjs";
import { moreItem } from "../lib/ed.mjs";
import { alertApi, setValues, prepareMetrics } from "../lib/alerts.mjs";
import { alertDoc, metricSql } from "../lib/alert_fixture.mjs";
import { alertRequests, chartOf, clearNotices, openAlerts, openGroup, sleep, textOf, textsOf, tipOf, waitChart, waitNotice, cardCells, stateTip } from "../lib/alert_h.mjs";

const AGE = "\\d+ (s|min|h|d)";
const re = (s) => new RegExp(s);

const VIEW = `(() => {
  const vis = (id) => { const e = document.querySelector('[data-testid="' + id + '"]'); return !!e && !e.closest("[hidden]"); };
  return vis("alert-workspace") ? "workspace" : vis("channel-page") ? "channel" : vis("channels-page") ? "channels" : vis("alerts-list") ? "list" : "none";
})()`;
const viewOf = (p) => p.eval(VIEW);
const waitView = (p, view, what = view) => p.waitFor(`${VIEW} === ${JSON.stringify(view)}`, { what: `the view ${what}` });

async function back(p) {
  const before = await p.eval("location.href");
  await p.eval("history.back()");
  await p.waitFor(`location.href !== ${JSON.stringify(before)}`, { what: "Back" });
  await p.idle();
}

/** The `href` of the icon of each element of `sel`: the symbol name. */
const iconsOf = (p, sel) => p.eval(`[...document.querySelectorAll(${JSON.stringify(sel)})].map((e) => (e.querySelector("use")?.getAttribute("href") || "").split("#")[1].replace(/^hune-icon-/, ""))`);

/** Read the count of the queries of Hune in the query log since `since` (ms), by the member `kind` of `log_comment` (8.10). */
async function queryKinds(t, since) {
  await t.ch.query("SYSTEM FLUSH LOGS");
  const text = (await t.ch.query(`SELECT JSONExtractString(log_comment, 'kind') AS k, count() FROM system.query_log WHERE event_time_microseconds >= fromUnixTimestamp64Milli(${since}) AND user = 'hune' AND type = 'QueryStart' GROUP BY k ORDER BY k FORMAT TSV`)).trim();
  return text ? text.split("\n").map((l) => l.split("\t")) : [];
}
const chNow = async (t) => (await t.ch.query("SELECT toUnixTimestamp64Milli(now64(3))")).trim();

export const cases = [
  {
    id: "B700",
    name: "the addresses of 30a.2 open their views and Back returns; an unknown uid, a hidden alert and an unknown channel give their notices; #new needs alert.write",
    server: "alerts",
    servers: ["alertsaz"],
    timeout: 240000,
    async run(t) {
      const p = await openAlerts(t);
      t.eq(await viewOf(p), "list", "alerts");
      const table = [
        ["#alert=api-latency", "workspace", async () => { await p.waitSel(p.tid("alert-tab-builder")); t.eq(await p.attr(p.tid("alert-tab-builder"), "aria-selected"), "true", "the tab Builder"); }],
        ["#alert=api-latency&tab=history", "workspace", async () => { await p.waitSel(p.tid("alert-history")); t.eq(await p.attr(p.tid("alert-tab-history"), "aria-selected"), "true", "the tab History"); }],
        ["#new", "workspace", async () => t.eq(await textOf(p, `${p.tid("alert-workspace")} h1.page-name`), "New alert", "#new")],
        ["#new=api", "workspace", async () => { await p.waitSel(p.tid("alert-folder-chip")); t.eq(await p.eval(`document.querySelector('[data-testid="alert-folder-chip"] .fchip__id, [data-testid="alert-folder-chip"]').textContent.includes("api")`), true, "#new=api chooses the folder"); }],
        ["#channels", "channels", async () => t.eq(await textOf(p, `${p.tid("channels-page")} h1`), "Settings", "#channels")],
        ["#channel=ops-telegram", "channel", async () => { await p.waitSel(`${p.tid("channel-page")} h1`); t.eq(await textOf(p, `${p.tid("channel-page")} h1`), "ops-telegram", "#channel"); }],
      ];
      for (const [hash, view, check] of table) {
        await p.goto(t.url("alerts"));
        await p.waitSel(p.tid("alerts-page"));
        await p.idle();
        await p.eval(`location.hash = ${JSON.stringify(hash)}`);
        await waitView(p, view, hash);
        await p.idle();
        await check();
        await back(p);
        await waitView(p, "list", `after Back from ${hash}`);
      }
      // An unknown uid and an unknown channel: the notice, and the address of the list or of the channels.
      await clearNotices(p);
      await p.goto(t.url("alerts#alert=no-such-alert"));
      await waitNotice(p, /^This alert does not exist, or you cannot see it\.$/);
      await waitView(p, "list", "an unknown uid gives the alerts page");
      t.eq(await p.eval("location.hash"), "", "an unknown uid: the address of the list");
      await p.goto(t.url("alerts#channel=no-such-channel"));
      await waitNotice(p, /^This channel does not exist, or you cannot see it\.$/);
      await waitView(p, "channels", "an unknown channel gives the channels page");
      t.eq(await p.eval("location.hash"), "#channels", "an unknown channel: the address of the channels page");
      // A query name that 30a.2 does not list changes nothing.
      const plain = await openAlerts(t, "?viewer=1&demo=true");
      t.eq([await viewOf(plain), await plain.eval("location.search")], ["list", "?viewer=1&demo=true"], "viewer and demo change nothing");
      t.assert(await plain.exists(plain.tid("alerts-new")), "New alert stays with ?viewer=1");
      // Mode authzen: a hidden alert gives the notice of an unknown uid, and #new without alert.write gives the alerts page.
      const az = t.servers.alertsaz;
      const q = await t.page();
      await q.setHeaders(t.authz.headers("apionly"));
      await q.goto(az.url + "alerts#alert=db-lag");
      await q.waitSel(q.tid("alerts-page"));
      await waitNotice(q, /^This alert does not exist, or you cannot see it\.$/);
      await waitView(q, "list", "a hidden alert gives the alerts page");
      t.eq(await q.eval("location.hash"), "", "the address of the list");
      await q.goto(az.url + "alerts#new");
      await q.waitSel(q.tid("alerts-page"));
      await q.idle();
      t.eq([await viewOf(q), await q.eval("location.hash"), await q.exists(q.tid("alerts-new"))], ["list", "", false], "#new without alert.write gives the alerts page");
    },
  },

  {
    id: "B701",
    name: "the query names: q, state, group and channel by replaceState in the order of 30a.2, a view by pushState, Back keeps the scroll, open=all and open=<id>, the defaults",
    server: "alerts",
    async run(t) {
      const p = await openAlerts(t, "", { width: 1400, height: 700 });
      const len0 = await p.eval("history.length");
      t.eq(await p.eval("location.search"), "", "no name at first");
      t.eq(await textOf(p, `${p.tid("time-picker-button")}`), "Last 24 hours", "the period of the defaults");
      t.assert(["", "off"].includes(await p.eval(`document.querySelector('[data-testid="refresh-select"]').value`)), "the refresh is off");
      await p.fill(p.tid("alerts-search"), "a");
      await p.waitFor(`location.search === "?q=a"`, { what: "q" });
      await p.click(p.tid("filter-channel"));
      await p.click(`${p.tid("filter-channel-menu")} [data-value="portal-oncall"]`);
      await p.click(p.tid("filter-group"));
      await p.click(`${p.tid("filter-group-menu")} [data-value="ingest"]`);
      await p.click(p.tid("filter-state"));
      await p.click(`${p.tid("filter-state-menu")} [data-value="firing"]`);
      await p.press("Escape");
      t.eq(await p.eval("location.search"), "?q=a&state=firing&group=ingest&channel=portal-oncall", "the order of the table of 30a.2");
      t.eq(await p.eval("history.length"), len0, "the filters write with replaceState");
      await p.reload();
      await p.waitSel(p.tid("alerts-filters"));
      await p.idle();
      t.eq(await textOf(p, `${p.tid("filter-state")} .selector__text`), "Firing", "the state selector after a reload");
      t.eq(await p.eval(`document.querySelector('[data-testid="alerts-search"]').value`), "a", "the search after a reload");
      // A new view uses pushState, and Back gives the list at its scroll position.
      await p.goto(t.url("alerts?open=all"));
      await p.waitSel(p.tid("alerts-page"));
      await p.idle();
      const groups = await p.eval(`[...document.querySelectorAll('[data-folder]')].filter((g) => !g.hidden).map((g) => [g.dataset.folder, g.querySelector('.gcard__toggle').getAttribute("aria-expanded")])`);
      t.assert(groups.length >= 4 && groups.every(([, e]) => e === "true"), "open=all opens each group: " + JSON.stringify(groups));
      await p.eval(`document.getElementById("app-main").scrollTop = 900`);
      await sleep(300);
      const scroll = await p.eval(`document.getElementById("app-main").scrollTop`);
      t.assert(scroll > 500, "the list scrolls: " + scroll);
      const len1 = await p.eval("history.length");
      await p.eval(`document.querySelector('[data-testid="alert-card-ingest-batch"] a.panel__title').click()`);
      await p.waitSel(p.tid("alert-workspace"));
      t.eq(await p.eval("history.length"), len1 + 1, "a new view uses pushState");
      await back(p);
      await p.waitFor(`Math.abs(document.getElementById("app-main").scrollTop - ${scroll}) < 4`, { what: `the scroll position ${scroll} after Back` });
      t.eq(await p.eval("location.search"), "?open=all", "the page never writes open");
      // open=<folder id> opens that group only, and a toggle writes no name.
      await p.goto(t.url("alerts?open=db"));
      await p.waitSel(p.tid("alerts-page"));
      await p.idle();
      t.eq(await p.attr(p.tid("alert-group-db-toggle"), "aria-expanded"), "true", "open=db opens db");
      t.eq(await p.attr(p.tid("alert-group-api-toggle"), "aria-expanded"), "false", "open=db leaves api closed");
      await p.click(p.tid("alert-group-api-toggle"));
      t.eq(await p.eval("location.search"), "?open=db", "a toggle writes no name");
    },
  },

  {
    id: "B702",
    name: "the zone UTC: the times of the band, the cards, the tooltips and the History are the same in Asia/Tokyo and America/New_York; the time control says UTC",
    server: "alerts",
    async run(t) {
      const read = async (zone) => {
        const p = await t.page({ width: 1400, height: 900 });
        await p.emulateTimezone(zone);
        await p.goto(t.url("alerts?open=api"));
        await p.waitSel(`${p.tid("alerts-band")} .inc-row`);
        await p.idle();
        // ingest-flap opens and closes one incident every 5 s: its row is in the band at one read and not at the other.
        const band = await p.eval(`[...document.querySelectorAll('[data-testid="alerts-band"] .inc-row')].filter((r) => !r.dataset.testid.startsWith("inc-ingest-flap")).map((r) => r.querySelector(".inc-since span").textContent.trim())`);
        const tips = await p.eval(`[...document.querySelectorAll('[data-testid="alert-group-api"] [data-tooltip]')].map((e) => e.getAttribute("data-tooltip")).filter((x) => /\\d\\d:\\d\\d/.test(x))`);
        const zoneSeen = await p.eval(`Intl.DateTimeFormat().resolvedOptions().timeZone`);
        await p.click(p.tid("time-picker-button"));
        await p.waitFor(`document.body.textContent.includes("UTC (UTC+00:00)")`, { what: "the footer UTC of the time control" });
        await p.press("Escape");
        await p.goto(t.url("alerts#alert=api-latency&tab=history"));
        await p.waitSel(`${p.tid("alert-history")} .ws-table`);
        await p.idle();
        const hist = await textsOf(p, `${p.tid("alert-history")} .ws-table tbody td:nth-child(4)`);
        const facts = await textsOf(p, ".ws-fact__s");
        return { zoneSeen, band, tips, hist, facts };
      };
      const tokyo = await read("Asia/Tokyo");
      const york = await read("America/New_York");
      t.eq([tokyo.zoneSeen, york.zoneSeen], ["Asia/Tokyo", "America/New_York"], "the zones of the two pages");
      t.assert(tokyo.band.length >= 5 && tokyo.band.every((x) => /^since \d\d:\d\d$/.test(x)), "the band gives HH:MM: " + JSON.stringify(tokyo.band));
      t.eq(york.band, tokyo.band, "the band times");
      t.eq(york.tips, tokyo.tips, "the tooltips of the group api");
      t.eq(york.hist, tokyo.hist, "the History times");
      t.assert(tokyo.facts.some((x) => /^since \d\d-\d\d \d\d:\d\d UTC$/.test(x)), "an absolute time of the workspace names UTC: " + JSON.stringify(tokyo.facts));
      t.eq(york.facts.filter((x) => /UTC/.test(x)), tokyo.facts.filter((x) => /UTC/.test(x)), "the facts of the workspace");
      // The hours are UTC hours: the server opened the incidents of the fixture less than one hour ago.
      const hours = new Set([0, 1].map((h) => new Date(Date.now() - h * 3600000).toISOString().slice(11, 13)));
      t.assert(tokyo.band.every((x) => hours.has(x.slice(6, 8))), `the band uses UTC hours ${[...hours]}: ${tokyo.band[0]}`);
    },
  },

  {
    id: "B703",
    name: "alerting off: the full page 'Alerting is off on this server.' and no request to a route of section 30",
    async run(t) {
      const s = await t.api.session();
      t.eq(s.json.alerting && s.json.alerting.enabled, false, "the session of the server main");
      const p = await t.page();
      await p.goto(t.url("alerts"));
      await p.waitSel(p.tid("alerting-off"));
      await p.idle();
      t.eq(await textOf(p, p.tid("alerting-off")), "Alerting is off on this server.", "the text of the page");
      const routes = p.requests.filter((r) => /\/api\/(alerts|alert-values|incidents|silences|channels)/.test(r.url));
      t.eq(routes.map((r) => r.url), [], "no request to a route of section 30");
      t.eq(await p.exists(p.tid("alerts-page")), false, "no alerts page");
    },
  },

  {
    id: "B704",
    name: "the header: the selector tree with its search, the tooltip of a row, the way back that opens the group, More actions with Settings and its dot",
    server: "alerts",
    async run(t) {
      const p = await openAlerts(t, "", { width: 1400, height: 800 });
      for (const id of ["header-switcher", "time-picker-button", "refresh-now", "alerts-new", "alerts-more"]) t.assert(await p.exists(p.tid(id)), `the header has ${id}`);
      t.assert(await p.exists("#app-header .brand"), "the header has the brand");
      // "New alert" is the primary button of the toolbar, as "New" of the list page (9.6): its fill is the token --primary.
      const fill = await p.eval(`(() => { const probe = document.createElement("i"); probe.style.color = "var(--primary)"; document.body.append(probe); const want = getComputedStyle(probe).color; probe.remove(); return [getComputedStyle(document.querySelector('[data-testid="alerts-new"]')).backgroundColor, want]; })()`);
      t.eq(fill[0], fill[1], "the fill of New alert");
      await p.click(p.tid("header-switcher"));
      await p.waitSel(p.tid("header-switcher-menu"));
      const tree = await p.eval(`[...document.querySelectorAll('[data-testid="header-switcher-menu"] .menu__item')].map((e) => e.textContent.trim())`);
      t.assert(tree[0] === "Alerts" && tree.includes("API latency p95") && tree[tree.length - 1] === "New alert", "the tree: " + JSON.stringify(tree));
      t.eq(await p.attr(p.tid("sw-q"), "placeholder"), "Search alerts", "the search of the tree");
      await p.type(p.tid("sw-q"), "é".repeat(60));
      t.eq(await p.eval(`new TextEncoder().encode(document.querySelector('[data-testid="sw-q"]').value).length`), 100, "the search keeps 100 bytes");
      await p.fill(p.tid("sw-q"), "zzzz");
      await p.waitFor(`document.querySelector('[data-testid="header-switcher-menu"]').textContent.includes("No match")`, { what: "No match" });
      const tipOfRow = async (title) => {
        await p.fill(p.tid("sw-q"), title.split(" ").slice(-1)[0]);
        await p.waitFor(`[...document.querySelectorAll('[data-testid="header-switcher-menu"] [title]')].some((e) => e.title.startsWith(${JSON.stringify(title)}))`, { what: `the row of ${title}` });
        return p.eval(`[...document.querySelectorAll('[data-testid="header-switcher-menu"] [title]')].map((e) => e.title).find((x) => x.startsWith(${JSON.stringify(title)}))`);
      };
      t.eq(await tipOfRow("API latency p95"), "API latency p95: Firing", "the tooltip of a row with no line");
      t.assert(re(`^API 5xx burst: OK\\. In breach\\. Fires in ${AGE}\\.$`).test(await tipOfRow("API 5xx burst")), "the tooltip '<title>: <state word>. <line>'");
      await p.press("Escape");
      // The way back opens the group of the alert and scrolls it into view.
      await p.goto(t.url("alerts#alert=web-home"));
      await p.waitSel(p.tid("alert-workspace"));
      await p.idle();
      t.eq(await p.attr(p.tid("header-back"), "aria-label"), "Back to the alerts", "the way back");
      await p.click(p.tid("header-back"));
      await p.waitSel(p.tid("alerts-list"));
      await p.waitFor(`document.querySelector('[data-testid="alert-group-web-toggle"]').getAttribute("aria-expanded") === "true"`, { what: "the group web opens" });
      const box = await p.eval(`(() => { const r = document.querySelector('[data-testid="alert-group-web"]').getBoundingClientRect(); return [r.top, innerHeight]; })()`);
      t.assert(box[0] >= 0 && box[0] < box[1], "the group is in view: " + JSON.stringify(box));
      // More actions: Settings, and the dot with "<n> channel(s) need(s) attention" (report-pager names ops-pager).
      const label = await textOf(p, p.tid("alerts-more"));
      t.eq(await tipOf(p, p.tid("alerts-more")), label, "the tooltip of More actions");
      t.assert(/^\d+ channels? needs? attention$/.test(label) && (await p.exists(`${p.tid("alerts-more")} .hmore__dot`)), "the dot of More actions: " + label);
      await p.click(p.tid("alerts-more"));
      await p.waitSel(p.tid("alerts-settings"));
      t.eq(await textOf(p, p.tid("alerts-settings")), "Settings", "the item Settings");
      await p.click(p.tid("alerts-settings"));
      await p.waitSel(p.tid("channels-page"));
      await p.click(p.tid("header-switcher"));
      await p.waitSel(p.tid("sw-q"));
      t.eq(await p.attr(p.tid("sw-q"), "placeholder"), "Search channels", "the search of the tree in Settings");
      await p.press("Escape");
    },
  },

  {
    id: "B705",
    name: "the band: one row for each open incident, the order by level, the members and 'and <n> more', the reason of an error row, the column titles, the badge and the note",
    server: "alerts",
    timeout: 180000,
    async run(t) {
      const p = await openAlerts(t, "", { width: 1500, height: 900 });
      await p.waitSel(`${p.tid("alerts-band")} .inc-row`);
      t.eq(await textsOf(p, `${p.tid("alerts-band")} [role=columnheader]`), ["Severity", "Alert (group)", "State", "Series in breach, or reason", "Open since", "Channels"], "the column titles");
      const rows = await p.eval(`[...document.querySelectorAll('[data-testid="alerts-band"] .inc-row')].map((r) => ({ id: r.dataset.testid, sev: r.querySelector(".inc-sev").textContent, what: [...r.querySelector(".inc-mem").children].map((c) => c.textContent.replace(/\\s+/g, " ").trim()).join(" "), word: r.querySelector(".inc-word").textContent.trim() }))`);
      const rank = { critical: 0, warning: 1, info: 2 };
      t.assert(rows.every((r, i) => i === 0 || rank[rows[i - 1].sev] <= rank[r.sev]), "the order by level: " + JSON.stringify(rows.map((r) => r.sev)));
      const by = Object.fromEntries(rows.map((r) => [r.id, r]));
      t.eq(by["inc-api-latency-firing"].what, "host=h1 620 ms critical host=h2 540 ms critical host=h3 380 ms warning", "the members of a firing row");
      t.eq(by["inc-db-lag-error"].word, "Crit", "the word of an error row with a level is the level");
      t.assert(/^Query A failed: /.test(by["inc-db-lag-error"].what), "the reason of an error row: " + by["inc-db-lag-error"].what);
      t.assert(!Object.keys(by).some((k) => k.startsWith("inc-db-connections")), "a disabled alert has no row");
      // The same level: the newest opened_at first (the incidents of the fixture open in the order of the runs).
      const items = (await (await fetch(t.url("api/alerts?limit=500"))).json()).items;
      const opened = Object.fromEntries(items.flatMap((i) => (i.status ? i.status.incidents : []).map((x) => [`inc-${i.uid}-${x.kind}`, Date.parse(x.opened_at)])));
      // ingest-flap opens a new incident every 10 s: the list of the check can be newer than the page.
      const steady = rows.filter((r) => !r.id.startsWith("inc-ingest-flap"));
      for (let i = 1; i < steady.length; i++) if (steady[i].sev === steady[i - 1].sev) t.assert(opened[steady[i - 1].id] >= opened[steady[i].id], `the newest first in ${steady[i].sev}: ${steady[i - 1].id} ${steady[i].id}`);
      // The badge and the note: no level of count 0.
      const levels = { critical: 0, warning: 0, info: 0 };
      for (const r of rows) levels[r.sev] += 1;
      const chip = p.tid("alerts-band-toggle");
      t.eq(await textOf(p, `${chip} .badge`), String(rows.length), "the badge of the chip");
      t.eq(await p.attr(chip, "data-tooltip"), ["critical", "warning", "info"].filter((l) => levels[l]).map((l) => `${levels[l]} ${l}`).join(", "), "the tooltip of the chip");
      // The chip is on the line of the search field and of the selectors, at the right end of the row (30a.5). With no filter the total is hidden.
      const line = await p.eval(`(() => { const top = (s) => Math.round(document.querySelector(s).getBoundingClientRect().top); const chip = document.querySelector('[data-testid="alerts-band-toggle"]'); const bar = document.querySelector('.afilters__bar'); const total = document.querySelector('[data-testid="alerts-total"]'); return [top('[data-testid="alerts-band-toggle"]'), top('[data-testid="filter-state"]'), top('.afilters__q'), Math.round(bar.getBoundingClientRect().right - chip.getBoundingClientRect().right), total.hidden, Math.round(chip.getBoundingClientRect().width)]; })()`);
      t.assert(Math.abs(line[0] - line[1]) <= 8 && Math.abs(line[0] - line[2]) <= 8, "the chip is on the line of the filters: " + JSON.stringify(line));
      t.assert(line[3] >= 0 && line[3] <= 2, "the chip is at the right end of the row: " + JSON.stringify(line));
      t.eq(line[4], true, "no filter: no total");
      t.eq(line[5], 176, "the chip has its fixed width, 11 rem");
      // "and <n> more" from members_open: six of eight series of api-latency in breach. Then each member clears and the row stays with
      // keep_firing_for of the fixture none... the incident closes: the row goes away.
      await setValues(t.ch, [["latency", "h4", 700], ["latency", "h5", 700], ["latency", "h6", 700]]);
      try {
        await p.waitFor(`(() => { document.querySelector('[data-testid="refresh-now"]').click(); return /and 3 more/.test(document.querySelector('[data-testid="inc-api-latency-firing"] .inc-mem')?.textContent || ""); })()`, { what: "and 3 more", timeout: 40000 });
        t.eq(await textOf(p, `${p.tid("inc-api-latency-firing")} .inc-more`), "and 3 more", "and <n> more from members_open");
      } finally {
        // The fixture gets its state back before the next case: 3 of 8 series in breach.
        await setValues(t.ch, [["latency", "h4", 120], ["latency", "h5", 110], ["latency", "h6", 100]]);
        await alertApi(t.server).waitItem("api-latency", (i) => i.status && i.status.series_in_breach === 3, { what: "api-latency back to 3 series in breach" });
      }
      // "(no labels)": a series with no label (a scratch alert whose query gives one number with no text column).
      const a = alertApi(t.server);
      t.eq((await a.createFolder("nolabel", "No label")).status, 201, "folder nolabel");
      t.eq((await a.create("nolabel", alertDoc({ uid: "no-label", title: "No label", sql: "SELECT 9 AS value", steps: [{ severity: "info", is: "above", values: [1] }], notify: [{ after: "0m", channels: ["portal-oncall"] }] }))).status, 201, "create no-label");
      try {
        await a.waitItem("no-label", (i) => i.status && i.status.state === "firing");
        await p.click(p.tid("refresh-now"));
        await p.waitSel(p.tid("inc-no-label-firing"));
        t.eq(await textOf(p, `${p.tid("inc-no-label-firing")} .inc-mem`), "(no labels) 9 info", "the empty key");
      } finally {
        const g = await a.get("no-label");
        await a.del("no-label", g.etag);
        await a.call("DELETE", "api/folders/nolabel");
      }
    },
  },

  {
    id: "B706",
    name: "the rules of the band: a click on a row opens the workspace, a channel mark does not; the chip of the filter row toggles; no band with an absolute 'to'; 10 rows then Show all; the last closed incident",
    server: "alerts",
    storePg: true,
    timeout: 300000,
    async run(t) {
      const p = await openAlerts(t, "", { width: 1500, height: 900 });
      await p.waitSel(`${p.tid("alerts-band")} .inc-row`);
      await p.click(`${p.tid("inc-api-latency-firing")} .chan`);
      await sleep(300);
      t.eq(await p.eval("location.hash"), "", "a click on a channel mark opens nothing");
      await p.click(`${p.tid("inc-api-latency-firing")} .inc-since`);
      await p.waitFor(`location.hash === "#alert=api-latency"`, { what: "the row opens the workspace" });
      await back(p);
      const toggle = p.tid("alerts-band-toggle");
      t.eq(await p.attr(toggle, "aria-expanded"), "true", "the band is open");
      await p.click(toggle);
      t.eq([await p.attr(toggle, "aria-expanded"), await p.eval(`document.querySelector('[data-testid="alerts-band"] .section__body').hidden`)], ["false", true], "the chip closes the band");
      await p.click(toggle);
      await p.goto(t.url(`alerts?from=${Date.now() - 3600000}&to=${Date.now() - 60000}`));
      await p.waitSel(p.tid("alerts-page"));
      await p.idle();
      t.eq(await p.eval(`[document.querySelector('[data-testid="alerts-band"]').hidden, document.querySelector('[data-testid="alerts-band-toggle"]').hidden]`), [true, true], "no band and no chip with an absolute to");
      // A server of the case: no incident at all, then 11 firing alerts, then each closes.
      const own = await t.ownAlertServer("band", { volumeAlerts: false });
      await prepareMetrics(t.ch);
      const a = alertApi(own);
      t.eq((await a.createFolder("band", "Band")).status, 201, "folder band");
      const q = await t.page({ width: 1400, height: 900 });
      await q.goto(own.url + "alerts");
      await q.waitSel(q.tid("alerts-page"));
      await q.idle();
      t.eq(await textOf(q, `${q.tid("alerts-band")} .inc-none`), "No open incident.", "no incident at all");
      t.eq(await textOf(q, `${q.tid("alerts-band-toggle")} .badge`), "0", "the chip counts 0");
      t.assert(q.requests.some((r) => r.url.endsWith("api/incidents?open=false&order=closed&limit=1")), "the read of the last closed incident");
      const host = (i) => `b${String(i).padStart(2, "0")}`;
      await setValues(t.ch, Array.from({ length: 11 }, (_, i) => ["band", host(i), 50]));
      for (let i = 0; i < 11; i++) {
        const r = await a.create("band", alertDoc({ uid: `band-${i}`, title: `Band ${host(i)}`, sql: `SELECT host, argMax(value, at) AS value FROM analytics.alert_metric WHERE name = 'band' AND host = '${host(i)}' GROUP BY host`, steps: [{ severity: "warning", is: "above", values: [10] }], notify: [{ after: "0m", channels: ["portal-oncall"] }] }));
        t.eq(r.status, 201, `band-${i}`);
      }
      for (let i = 0; i < 11; i++) await a.waitItem(`band-${i}`, (x) => x.status && x.status.state === "firing", { timeout: 90000 });
      await q.reload();
      await q.waitSel(q.tid("inc-all"));
      await q.idle();
      t.eq([await q.count(`${q.tid("alerts-band")} .inc-row`), await textOf(q, q.tid("inc-all"))], [10, "Show all 11"], "10 rows, then Show all");
      await q.click(q.tid("inc-all"));
      t.eq([await q.count(`${q.tid("alerts-band")} .inc-row`), await textOf(q, q.tid("inc-all"))], [11, "Show the first 10"], "Show all, then Show the first 10");
      await setValues(t.ch, Array.from({ length: 11 }, (_, i) => ["band", host(i), 1]));
      for (let i = 0; i < 11; i++) await a.waitItem(`band-${i}`, (x) => x.status && x.status.state === "ok", { timeout: 90000 });
      await q.reload();
      await q.waitFor(`/^No open incident\\. The last one, Band b\\d\\d, closed at \\d\\d:\\d\\d \\(\\d+ (s|min) ago\\)\\.$/.test(document.querySelector('[data-testid="alerts-band"] .inc-none')?.textContent.trim() || "")`, { what: "the last closed incident" });
    },
  },

  {
    id: "B707",
    name: "a visit runs no source query: the query log of ClickHouse holds only the runs while the page loads, opens three groups and a workspace, and refreshes",
    server: "alerts",
    async run(t) {
      const since = await chNow(t);
      const p = await openAlerts(t, "", { width: 1400, height: 900 });
      for (const g of ["api", "db", "ingest"]) await openGroup(p, g);
      await waitChart(p, "alert-group-api-chart");
      await p.click(p.tid("refresh-now"));
      await p.idle();
      await p.goto(t.url("alerts#alert=api-latency"));
      await p.waitSel(p.tid("alert-workspace"));
      await waitChart(p, "alert-chart");
      await p.idle();
      await sleep(500);
      const rows = await queryKinds(t, since);
      t.assert(rows.some(([k]) => k === "alert"), "the runs of the scheduler are in the log, so the check sees a query of Hune: " + JSON.stringify(rows));
      // The runs (kind alert) and the probes of the sources (kind probe) come from the server itself, not from the page.
      t.eq(rows.filter(([k]) => k !== "alert" && k !== "probe"), [], "no query of Hune but the runs and the probes");
    },
  },

  {
    id: "B708",
    name: "the search: the title or the uid with the ASCII fold, the placeholder, 100 bytes at most, the total '<k> of <n> alerts' while a filter is on, and none without a filter",
    server: "alerts",
    async run(t) {
      const p = await openAlerts(t, "?open=all");
      const total = await textOf(p, p.tid("alerts-total"));
      t.eq(total, "", "no filter: no total");
      const n = await p.eval(`document.querySelectorAll('[data-testid^="alert-card-"][data-state]').length`);
      t.eq(await p.attr(p.tid("alerts-search"), "placeholder"), "Search title or uid", "the placeholder");
      const shown = () => p.eval(`[...document.querySelectorAll('[data-testid^="alert-card-"][data-state]')].filter((c) => !c.hidden && !c.closest("[hidden]")).map((c) => c.dataset.testid.slice(11)).sort()`);
      await p.fill(p.tid("alerts-search"), "LATENCY");
      await p.waitFor(`document.querySelector('[data-testid="alerts-total"]').textContent === "2 of ${n} alerts"`, { what: "the title search" });
      t.eq(await shown(), ["api-latency", "web-home"], "the fold of the title");
      await p.fill(p.tid("alerts-search"), "DB-LA");
      await p.waitFor(`document.querySelector('[data-testid="alerts-total"]').textContent === "1 of ${n} alerts"`, { what: "the uid search" });
      t.eq(await shown(), ["db-lag"], "the uid search");
      await p.fill(p.tid("alerts-search"), "x".repeat(80) + "é".repeat(20));
      t.eq(await p.eval(`new TextEncoder().encode(document.querySelector('[data-testid="alerts-search"]').value).length`), 100, "100 bytes at most");
      await p.fill(p.tid("alerts-search"), "");
      await p.waitFor(`document.querySelector('[data-testid="alerts-total"]').textContent === ${JSON.stringify(total)}`, { what: "the total again" });
    },
  },

  {
    id: "B709",
    name: "the selectors: the menu stays open, OR in a selector and AND across, the counts under the other filters, a muted 0, OK with no count, the channels in byte order",
    server: "alerts",
    async run(t) {
      const p = await openAlerts(t, "?open=all");
      const opts = (dim) => p.eval(`[...document.querySelectorAll('[data-testid="filter-${dim}-menu"] [role=option]')].map((o) => ({ v: o.dataset.value, n: o.querySelector(".menu__meta")?.textContent ?? null, off: o.classList.contains("fmenu__off"), sel: o.getAttribute("aria-selected") }))`);
      await p.click(p.tid("filter-channel"));
      await p.waitSel(p.tid("filter-channel-menu"));
      t.eq([await p.attr(p.tid("filter-channel-menu"), "role"), await p.attr(p.tid("filter-channel-menu"), "aria-multiselectable"), await p.attr(p.tid("filter-channel-menu"), "aria-label")], ["listbox", "true", "Channel"], "a listbox with several choices");
      const chans = (await opts("channel")).map((o) => o.v);
      t.eq(chans, [...chans].sort((x, y) => Buffer.compare(Buffer.from(x), Buffer.from(y))), "the channels in byte order");
      t.assert(chans.includes("ops-pager"), "a name of notify that hune.hcl does not have is a value: " + JSON.stringify(chans));
      await p.click(`${p.tid("filter-channel-menu")} [data-value="team-discord"]`);
      t.assert(await p.exists(p.tid("filter-channel-menu")), "the menu stays open after a choice");
      t.eq(await p.attr(`${p.tid("filter-channel-menu")} [data-value="team-discord"]`, "aria-selected"), "true", "the check mark");
      await p.click(`${p.tid("filter-channel-menu")} [data-value="ops-telegram"]`);
      t.eq(await textOf(p, `${p.tid("filter-channel")} .selector__text`), "Channel: 2", "the text '<Name>: <n>'");
      await p.press("Escape");
      const items = (await (await fetch(t.url("api/alerts?limit=500"))).json()).items;
      const has = (i, c) => (i.notify || []).some((s) => s.channels.includes(c));
      const want = items.filter((i) => has(i, "team-discord") || has(i, "ops-telegram"));
      t.eq(await textOf(p, p.tid("alerts-total")), `${want.length} of ${items.length} alerts`, "OR in a selector");
      await p.click(p.tid("filter-state"));
      await p.waitSel(p.tid("filter-state-menu"));
      const st = await opts("state");
      t.eq(st.map((o) => o.v), ["firing", "error", "ok", "disabled"], "the state values");
      const stateOf = (i) => (i.status ? i.status.state : "unknown");
      for (const o of st) {
        if (o.v === "ok") t.eq(o.n, null, "OK has no count");
        else {
          const n = want.filter((i) => stateOf(i) === o.v).length;
          t.eq([o.v, Number(o.n), o.off], [o.v, n, n === 0], `the count of ${o.v} under the other filters`);
        }
      }
      t.assert(st.some((o) => o.off), "a value of count 0 is muted (disabled under these channels)");
      await p.click(`${p.tid("filter-state-menu")} [data-value="firing"]`);
      await p.press("Escape");
      const both = want.filter((i) => stateOf(i) === "firing");
      t.eq(await textOf(p, p.tid("alerts-total")), `${both.length} of ${items.length} alerts`, "AND across the selectors");
    },
  },

  {
    id: "B710",
    name: "a change of a filter shows and hides the cards, the legend rows and the groups in place; only a group whose set changes draws its chart again",
    server: "alerts",
    async run(t) {
      const p = await openAlerts(t, "?open=all", { width: 1400, height: 6000 });
      const G = ["api", "db", "ingest", "web"];
      for (const g of G) await waitChart(p, `alert-group-${g}-chart`);
      const draws = async () => Object.fromEntries(await Promise.all(G.map(async (g) => [g, (await chartOf(p, `alert-group-${g}-chart`))?.draws ?? null])));
      await sleep(800);
      await p.eval(`window.__groupNodes = ${JSON.stringify(G)}.map((g) => document.querySelector('[data-testid="alert-group-' + g + '"]')); window.__boxes = ${JSON.stringify(G)}.map((g) => document.querySelector('[data-testid="alert-group-' + g + '-chart"]')); true`);
      const mid = await draws();
      const sameBox = (g) => p.eval(`document.querySelector('[data-testid="alert-group-${g}-chart"]') === window.__boxes[${G.indexOf(g)}]`);
      // The channel portal-oncall: the set of web stays (web-home notifies portal-oncall); the set of api changes.
      await p.click(p.tid("filter-channel"));
      await p.click(`${p.tid("filter-channel-menu")} [data-value="portal-oncall"]`);
      await p.press("Escape");
      await sleep(1000);
      const after = await draws();
      t.eq([after.web, await sameBox("web")], [mid.web, true], "the chart of web does not draw again: its set of alerts stays");
      // The chart of api draws again: a new chart box (its counter starts again), or more draws of the same box.
      await waitChart(p, "alert-group-api-chart");
      t.assert(!(await sameBox("api")) || after.api > mid.api, `the chart of api draws again: ${JSON.stringify([mid, after])}`);
      const ratios = (await chartOf(p, "alert-group-api-chart")).series.map((s) => s.key).sort();
      t.eq(ratios, ["api-errors", "api-latency"], "the merged chart of api has the alerts of the filter");
      t.eq(await p.eval(`${JSON.stringify(G)}.every((g, i) => document.querySelector('[data-testid="alert-group-' + g + '"]') === window.__groupNodes[i])`), true, "the groups change in place");
      t.eq(await p.eval(`[document.querySelector('[data-testid="alert-card-api-latency"]').hidden, document.querySelector('[data-testid="alert-card-api-uptime"]').hidden]`), [false, true], "the cards show and hide in place");
      const legend = await p.eval(`[...document.querySelectorAll('[data-testid="alert-group-api-legend"] [role=row][data-uid]')].map((r) => r.dataset.uid)`);
      t.eq(legend.sort(), ["api-errors", "api-latency"], "the legend rows follow the filter");
      // A search that matches no alert of web: the group hides.
      await p.fill(p.tid("alerts-search"), "latency p95");
      await p.waitFor(`document.querySelector('[data-testid="alert-group-web"]').hidden`, { what: "the group web hides" });
    },
  },

  {
    id: "B711",
    name: "the empty states: one filter and n filters, the hint of the filter of the fewest matches, Remove and Clear; 'No alert yet.' and 'No alert is visible to you.'",
    server: "alerts",
    servers: ["alertsaz"],
    storePg: true,
    timeout: 200000,
    async run(t) {
      const p = await openAlerts(t, "?q=nothing-matches");
      t.eq(await textOf(p, `${p.tid("alerts-empty")} .empty__title`), "No alert matches this filter", "one filter");
      const total = (await (await fetch(t.url("api/alerts?limit=500"))).json()).items.length;
      t.eq(await textOf(p, `${p.tid("alerts-empty")} .empty__text`), `Without Text = nothing-matches, ${total} alerts match.`, "the hint of one filter");
      await p.goto(t.url("alerts?q=disk&state=ok"));
      await p.waitSel(p.tid("alerts-empty"));
      await p.idle();
      t.eq(await textOf(p, `${p.tid("alerts-empty")} .empty__title`), "No alert matches these 2 filters", "two filters");
      t.eq(await textOf(p, `${p.tid("alerts-empty")} .empty__text`), "Without State = OK, 1 alert matches: Disk free, which is Firing.", "the hint of the fewest matches");
      t.eq(await textsOf(p, `${p.tid("alerts-empty")} button`), ["Remove State = OK", "Clear the filters"], "the two actions");
      await p.clickText(`${p.tid("alerts-empty")} button`, "Remove State = OK");
      await p.waitFor(`location.search === "?q=disk"`, { what: "Remove State = OK" });
      t.eq(await p.exists(p.tid("alerts-empty")), false, "the empty state goes");
      await p.goto(t.url("alerts?q=disk&state=ok"));
      await p.waitSel(p.tid("alerts-empty"));
      await p.clickText(`${p.tid("alerts-empty")} button`, "Clear the filters");
      await p.waitFor(`location.search === ""`, { what: "Clear the filters" });
      // A server with no alert, and the mode authzen with no visible alert.
      const own = await t.ownAlertServer("empty", { volumeAlerts: false });
      const q = await t.page();
      await q.goto(own.url + "alerts");
      await q.waitSel(q.tid("alerts-empty"));
      t.eq([await textOf(q, `${q.tid("alerts-empty")} .empty__title`), await textOf(q, q.tid("alerts-total"))], ["No alert yet.", ""], "no alert");
      const z = await t.page();
      await z.setHeaders(t.authz.headers("nobody"));
      await z.goto(t.servers.alertsaz.url + "alerts");
      await z.waitSel(z.tid("alerts-empty"));
      t.eq(await textOf(z, `${z.tid("alerts-empty")} .empty__title`), "No alert is visible to you.", "no visible alert");
    },
  },

  {
    id: "B712",
    name: "the group cards: title order, closed at the load, the one cell of each group with its tooltip, the folder `reports` of the seed like the other groups, with no badge and no row of counts",
    server: "alerts",
    async run(t) {
      const p = await openAlerts(t);
      const groups = await p.eval(`[...document.querySelectorAll('[data-folder]')].filter((g) => !g.hidden).map((g) => [g.dataset.folder, g.querySelector(".gcard__name").textContent, g.querySelector(".gcard__toggle").getAttribute("aria-expanded")])`);
      t.eq(groups.map((g) => g[1]), ["API", "Databases", "Ingestion", "Reports", "Web"], "the groups in title order");
      t.assert(groups.every((g) => g[2] === "false"), "the groups are closed at the load");
      // One cell for each group (30a.6 rule 1): the highest word with the count of the alerts that have it, and the whole count in its tooltip.
      const cell = (g) => p.eval(`(() => { const c = document.querySelectorAll('[data-testid="alert-group-${g}"] .gcard__n'); const b = c[0]; return { n: c.length, text: b && b.textContent.trim(), tip: b && b.getAttribute("data-tooltip"), label: b && b.getAttribute("aria-label"), first: !!b && b.nextElementSibling === document.querySelector('[data-testid="alert-group-${g}-toggle"]') }; })()`);
      const api = await cell("api");
      t.eq([api.n, api.text, api.tip, api.first], [1, "1 Crit", "1 critical, 3 OK", true], "the cell of api, at the left of the title");
      const db = await cell("db");
      t.eq([db.text, db.tip], ["1 Crit", "1 critical, 1 warning, 1 info, 1 disabled, 3 OK"], "the cell of db: the highest word, then the whole count");
      const ingest = await cell("ingest");
      t.assert(/^\d Crit$/.test(ingest.text) && /critical/.test(ingest.tip), "the cell of ingest: " + JSON.stringify(ingest));
      const web = await cell("web");
      t.assert(/^\d OK$/.test(web.text) && /^\d OK$/.test(web.tip), "a group of OK alerts: n OK, with no /n: " + JSON.stringify(web));
      t.eq(await cell("reports"), { n: 1, text: "1 Crit", tip: "1 critical, 1 disabled", label: "1 Crit: 1 critical, 1 disabled", first: true }, "the group reports: one cell, an alert in error with a level counts at its level");
      t.eq(await p.eval(`document.querySelectorAll('.gcard .ro-badge, .gcard__counts').length`), 0, "no badge and no row of counts in a group");
      const acts = await p.eval(`(() => { const g = document.querySelector('[data-testid="alert-group-reports"]'); return { add: !!g.querySelector('[data-testid="alert-group-reports-add"]'), rename: !!g.querySelector('[data-tooltip^="Rename the group"]'), control: !!g.querySelector('[data-testid="alert-group-reports-control"]'), silence: g.querySelector('[data-testid="alert-group-reports-silence"]')?.textContent.trim() }; })()`);
      t.eq([acts.add, acts.rename, acts.silence], [true, true, "Silence"], "the group reports has Add alert, Rename and Silence, as the group api: the instance is writable");
      t.eq(await p.exists(`${p.tid("alert-group-api")} [data-tooltip^="Rename the group"]`), true, "the group api has Rename");
    },
  },

  {
    id: "B713",
    name: "the group actions: Add alert opens #new=<id>; Rename with Save and Cancel, its errors, PUT api/folders/<id> and its notice; no Rename without dashboard.write; no Delete",
    server: "alerts",
    servers: ["alertsaz"],
    async run(t) {
      const p = await openAlerts(t);
      t.eq(await p.attr(p.tid("alert-group-api-add"), "href"), "alerts#new=api", "Add alert is a link to #new=api");
      await p.click(p.tid("alert-group-api-add"));
      await p.waitSel(p.tid("alert-folder-chip"));
      t.eq([await p.eval("location.hash"), await p.eval(`document.querySelector('[data-testid="alert-folder-chip"]').textContent.includes("api")`)], ["#new=api", true], "Add alert");
      await back(p);
      const rename = `${p.tid("alert-group-web")} [data-tooltip="Rename the group Web"]`;
      await p.click(rename);
      await p.waitSel(".gcard__rename");
      t.eq(await textsOf(p, `${p.tid("alert-group-web")} .gcard__top button`), ["Save", "Cancel"], "Save and Cancel");
      await p.fill(".gcard__rename", "");
      await p.clickText(`${p.tid("alert-group-web")} .gcard__top button`, "Save");
      t.eq(await textOf(p, `${p.tid("alert-group-web")} .field-error`), "Give a name.", "an empty name");
      await p.fill(".gcard__rename", "Databases");
      await p.clickText(`${p.tid("alert-group-web")} .gcard__top button`, "Save");
      t.eq(await textOf(p, `${p.tid("alert-group-web")} .field-error`), "A group has this name.", "a name of another group");
      await p.clickText(`${p.tid("alert-group-web")} .gcard__top button`, "Cancel");
      await p.waitGone(".gcard__rename");
      await p.click(rename);
      await p.fill(".gcard__rename", "Web front");
      await clearNotices(p);
      await p.press("Enter");
      try {
        await waitNotice(p, /^The group Web is now Web front\.$/);
        const put = p.requests.find((r) => r.method === "PUT" && r.url.endsWith("api/folders/web"));
        t.assert(put && JSON.parse(put.body).title === "Web front", "the request PUT api/folders/web");
        await p.waitFor(`document.querySelector('[data-testid="alert-group-web"] .gcard__name').textContent === "Web front"`, { what: "the new name" });
      } finally {
        await t.api.call("PUT", "api/folders/web", { body: { title: "Web" } });
      }
      t.eq(await p.exists(`[data-testid^="alert-group-"] [data-tooltip^="Delete"], [data-testid^="alert-group-"] [data-testid$="-delete"]`), false, "a group card has no Delete");
      // An author with alert.write and no dashboard.write on db has no Rename on db; api keeps it.
      const q = await t.page();
      await q.setHeaders(t.authz.headers("limited"));
      await q.goto(t.servers.alertsaz.url + "alerts");
      await q.waitSel(q.tid("alert-group-db"));
      await q.idle();
      t.eq([await q.exists(`${q.tid("alert-group-db")} [data-tooltip^="Rename the group"]`), await q.exists(`${q.tid("alert-group-api")} [data-tooltip^="Rename the group"]`), await q.exists(q.tid("alert-group-db-add"))], [false, true, true], "Rename follows dashboard.write; Add alert follows alert.write");
    },
  },

  {
    id: "B715",
    name: "the legend: role table with Alert, State, In breach and Last run; the colour key; '-' for a disabled, error or not scheduled alert; the tooltip of a row is its line",
    server: "alerts",
    async run(t) {
      const p = await openAlerts(t);
      const legend = (g) => p.tid(`alert-group-${g}-legend`);
      t.eq(await p.attr(legend("api"), "role"), "table", "role table");
      t.eq(await textsOf(p, `${legend("api")} [role=columnheader]`), ["Key", "Alert", "State", "In breach", "Last run"], "the column heads, the key for the screen reader only");
      t.eq(await tipOf(p, `${legend("api")} [role=columnheader][data-tooltip]`), "Series in breach at the last run, of all series", "the tooltip of In breach");
      const rows = (g) => p.eval(`[...document.querySelectorAll('[data-testid="alert-group-${g}-legend"] [role=row][data-uid]')].map((r) => ({ uid: r.dataset.uid, cells: [...r.querySelectorAll("[role=cell]")].slice(1).map((c) => c.textContent.replace(/\\s+/g, " ").trim()), title: r.getAttribute("title"), key: r.querySelector("[role=cell] i").style.background, size: (() => { const b = r.querySelector("[role=cell] i").getBoundingClientRect(); return [Math.round(b.width), Math.round(b.height)]; })() }))`);
      const api = await rows("api");
      const lat = api.find((r) => r.uid === "api-latency");
      t.eq(lat.cells.slice(0, 3), ["API latency p95", "Crit", "3/8"], "a firing row");
      t.assert(/^\d+ s ago$/.test(lat.cells[3]), "Last run: " + lat.cells[3]);
      t.assert(api.every((r) => r.key && r.key !== "transparent" && r.size[0] > 0 && r.size[1] > 0), "each row shows the colour of its line (ratio chart): " + JSON.stringify(api.map((r) => [r.key, r.size])));
      t.assert(re(`^In breach\\. Fires in ${AGE}\\.$`).test(api.find((r) => r.uid === "api-burst").title), "the tooltip of a row is its line");
      const db = await rows("db");
      for (const uid of ["db-connections", "db-lag"]) t.eq(db.find((r) => r.uid === uid).cells.slice(2), ["-", "-"], `'-' for ${uid}`);
      const reports = await rows("reports");
      t.eq(reports.find((r) => r.uid === "report-pager").cells.slice(2), ["-", "-"], "'-' for a not scheduled alert");
    },
  },

  {
    id: "B716",
    name: "the merged chart: one GET /api/alert-values for a group, 'relative to limit' with value/limit and the line 1x, 'Firing or Error count' with a within alert, the strips",
    server: "alerts",
    async run(t) {
      const p = await openAlerts(t, "", { width: 1400, height: 2400 });
      const api = await waitChart(p, "alert-group-api-chart");
      await sleep(500);
      t.eq(p.requests.filter((r) => r.url.includes("api/alert-values?folder=api&")).length, 1, "one read of the merged chart of api");
      t.eq(await textOf(p, `${p.tid("alert-group-api")} .gcard__mode`), "Chart: relative to limit", "the mode of api");
      t.eq(api.mode, "ratio", "data-chart mode");
      t.eq(api.levels, [{ severity: "critical", value: 1, dashed: true }], "the dashed red line 1x");
      const last = (key) => { const s = api.ratios.find((r) => r.key === key); const pts = s.points.filter((x) => x[1] !== null); return pts[pts.length - 1][1]; };
      // The value of the answer of the same read: the worst value of the newest bucket.
      const req = p.requests.find((r) => r.url.includes("api/alert-values?folder=api&"));
      const answer = await (await fetch(req.url)).json();
      const newest = (uid) => { const pts = answer.alerts.find((a) => a.uid === uid).points.filter((x) => x[1] !== null); return pts[pts.length - 1][1]; };
      t.assert(Math.abs(last("api-latency") - newest("api-latency") / 300) < 0.01 && newest("api-latency") >= 620, `above: value / limit: ${last("api-latency")} for ${newest("api-latency")}`);
      t.assert(Math.abs(last("api-uptime") - 99 / Math.max(newest("api-uptime"), 99 / 4)) < 0.01, "below: limit / max(value, limit / 4): " + last("api-uptime"));
      t.eq(api.series.map((s) => s.name).sort(), ["API 5xx burst", "API error rate", "API latency p95", "API uptime"], "one line for each alert");
      const ingest = await waitChart(p, "alert-group-ingest-chart");
      t.eq([await textOf(p, `${p.tid("alert-group-ingest")} .gcard__mode`), ingest.mode, ingest.series.map((s) => s.name)], ["Chart: Firing or Error count", "count", ["Alerts that fire or are in error"]], "the count chart of a group with a within alert");
      // Each alert has a strip, named by its title.
      const strips = await p.eval(`JSON.parse(document.querySelector('[data-testid="alert-group-api-chart"] .astrips').dataset.spans).map((r) => r.name).sort()`);
      t.eq(strips, ["API 5xx burst", "API error rate", "API latency p95", "API uptime"], "one strip for each alert");
      t.eq(await p.eval(`[...document.querySelectorAll('[data-testid="alert-group-api-chart"] .astrip__bar')].map((b) => b.getAttribute("role"))`), ["img", "img", "img", "img"], "the strips are images");
    },
  },

  {
    id: "B717",
    name: "the state badge of a card: Off, Crit, Warn, Info, OK, Err and Unk, one width, the dot at the left; an alert in error with a level shows the level; the full words in the name and the tooltip; the dot of a firing alert pulses except with prefers-reduced-motion",
    server: "alerts",
    async run(t) {
      const p = await openAlerts(t, "?open=all");
      const word = (uid) => textOf(p, `${p.tid(`alert-card-${uid}`)} .acard__name .state`);
      t.eq([await word("db-connections"), await word("api-latency"), await word("api-errors"), await word("db-disk")], ["Off", "Crit", "OK", "Warn"], "the state words");
      t.eq(await word("db-lag"), "Crit", "an alert in error with the level critical shows the level");
      t.eq(await p.attr(`${p.tid("alert-card-db-lag")} .acard__name .state`, "aria-label").then((x) => x.split(".")[0]), "Error, critical", "the name of an alert in error with a level");
      t.eq((await stateTip(p, "api-latency")).split(".")[0], "Firing, critical", "the tooltip has the full words");
      t.eq(await p.attr(`${p.tid("alert-card-api-latency")} .acard__name .state`, "role"), "img", "the badge has a role and a name");
      t.eq(await p.exists(`${p.tid("alert-card-api-latency")} .lvl`), false, "no separate level word on the card");
      const box = await p.eval(`[...document.querySelectorAll('.acard__name .state')].map((s) => { const r = s.getBoundingClientRect(); const d = parseFloat(getComputedStyle(s, "::before").left); return [Math.round(r.width), d]; })`);
      t.assert(box.length > 3 && box.every((b) => b[0] === box[0][0] && b[1] === box[0][1]), "one width and one place of the dot: " + JSON.stringify(box));
      const anim = () => p.eval(`(() => { const s = document.querySelector('[data-testid="alert-card-api-latency"] .state'); return [getComputedStyle(s, "::before").animationName, getComputedStyle(s).animationName].filter((x) => x && x !== "none").join(","); })()`);
      t.assert((await anim()) !== "", "the dot of a firing alert pulses");
      const q = await t.page();
      await q.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "reduce" }] });
      await q.goto(t.url("alerts?open=api"));
      await q.waitSel(q.tid("alert-card-api-latency"));
      const still = await q.eval(`(() => { const s = document.querySelector('[data-testid="alert-card-api-latency"] .state'); return [getComputedStyle(s, "::before").animationName, getComputedStyle(s).animationName].filter((x) => x && x !== "none").join(","); })()`);
      t.eq(still, "", "no pulse with prefers-reduced-motion");
    },
  },

  {
    id: "B718",
    name: "lines of a card: no series words, In breach and Back to normal with their tooltips and bars, Last run failed with the line text, keep_state and if_error ok",
    server: "alerts",
    async run(t) {
      const p = await openAlerts(t, "?open=all");
      const card = (uid) => p.tid(`alert-card-${uid}`);
      t.eq(await p.exists(`${card("api-latency")} .acard__ser`), false, "the card has no series words (30a.7 rule 3)");
      // The state line is not on the card: the tooltip of the state badge ends with it (30a.7 rule 5).
      const line = async (uid) => { const tip = await stateTip(p, uid); const text = tip ? tip.split(". ").slice(1).join(". ") : ""; return text ? { text, tip } : null; };
      const burst = await line("api-burst");
      t.assert(re(`^In breach\\. Fires in ${AGE}\\.$`).test(burst.text), "In breach: " + JSON.stringify(burst));
      const rec = await line("ingest-recover");
      t.assert(re(`^Back to normal\\. Clears in ${AGE}\\.$`).test(rec.text), "Back to normal: " + JSON.stringify(rec));
      const keep = await line("db-keep");
      t.assert(re(`^Last run failed ${AGE} ago: query A .+\\.$`).test(keep.text), "Last run failed with keep_state: " + JSON.stringify(keep));
      t.eq(await word(p, "db-keep"), "OK", "keep_state keeps OK");
      t.eq(await line("db-ignore"), null, "if_error = ok: no line");
      t.eq(await word(p, "db-ignore"), "OK", "if_error = ok gives OK");
    },
  },

  {
    id: "B719",
    name: "the escalation line: none with one step, 'Step 1 of 3 sent <age> ago; next in <age>.', a silence stops step 2, a short silence keeps 'next in', step 1 skipped (silenced), the tooltip lines",
    server: "alerts",
    timeout: 200000,
    async run(t) {
      const a = alertApi(t.server);
      const p = await openAlerts(t, "?open=all");
      // The escalation line is not on the card: the tooltip of the state badge ends with it (30a.7 rule 5).
      const esc = async (uid) => { const tip = await stateTip(p, uid); const m = tip && tip.match(/Step \d+ of \d+ .*$/); return m ? m[0] : null; };
      t.eq(await esc("api-errors"), null, "no escalation text with one step");
      const line = await esc("api-latency");
      t.assert(re(`^Step 1 of 3 sent ${AGE} ago; next in ${AGE}\\.$`).test(line), "the escalation text: " + line);
      // A silence that covers the due time of step 2 stops it; a silence that ends before keeps "next in".
      const now = Date.now();
      const long = await a.silence({ uid: "api-latency", start_ms: now, end_ms: now + 3600000, note: "B719 long" });
      t.eq(long.status, 201, "a silence of one hour");
      try {
        await p.click(p.tid("refresh-now"));
        await p.waitFor(`/; a silence stops step 2\\.$/.test(document.querySelector('[data-testid="alert-card-api-latency"] .state')?.getAttribute("data-tooltip") || "")`, { what: "a silence stops step 2" });
      } finally {
        await a.cancelSilence(long.json.id);
      }
      const short = await a.silence({ uid: "api-latency", start_ms: Date.now(), end_ms: Date.now() + 120000, note: "B719 short" });
      try {
        await p.click(p.tid("refresh-now"));
        await p.waitFor(`/Step 1 of 3 sent \\d+ (s|min) ago; next in \\d+ (s|min)\\.$/.test(document.querySelector('[data-testid="alert-card-api-latency"] .state')?.getAttribute("data-tooltip") || "") && document.querySelector('[data-testid="alert-card-api-latency-silence"]')?.getAttribute("aria-pressed") === "true"`, { what: "next in with a short silence" });
      } finally {
        await a.cancelSilence(short.json.id);
      }
      // Step 1 of 2 skipped (silenced): the alert fires while a silence covers it.
      await a.createFolder("esc", "Escalation");
      await setValues(t.ch, [["escskip", "e1", 1]]);
      t.eq((await a.create("esc", alertDoc({ uid: "esc-skip", title: "Escalation skip", sql: "SELECT host, argMax(value, at) AS value FROM analytics.alert_metric WHERE name = 'escskip' GROUP BY host", steps: [{ severity: "warning", is: "above", values: [10] }], notify: [{ after: "0m", channels: ["portal-oncall"] }, { after: "15m", channels: ["ops-telegram"] }] }))).status, 201, "create esc-skip");
      try {
        await a.waitItem("esc-skip", (i) => i.status && i.status.last_run);
        const s = await a.silence({ uid: "esc-skip", start_ms: Date.now(), end_ms: Date.now() + 3600000, note: "B719 skip" });
        t.eq(s.status, 201, "the silence of esc-skip");
        await setValues(t.ch, [["escskip", "e1", 50]]);
        await a.waitItem("esc-skip", (i) => i.status && i.status.incidents[0] && i.status.incidents[0].escalation.steps[0].state === "skipped", { what: "step 1 skipped" });
        await p.click(p.tid("refresh-now"));
        await openGroup(p, "esc");
        await p.waitFor(`/Step 1 of 2 skipped \\(silenced\\) \\d+ (s|min) ago; a silence stops step 2\\.$/.test(document.querySelector('[data-testid="alert-card-esc-skip"] .state')?.getAttribute("data-tooltip") || "")`, { what: "Step 1 of 2 skipped (silenced)" });
      } finally {
        const g = await a.get("esc-skip");
        if (g.status === 200) await a.del("esc-skip", g.etag);
        await a.call("DELETE", "api/folders/esc");
      }
    },
  },

  {
    id: "B720",
    name: "the channel marks: the order of notify, the icon of the type, a dashed mark for a later step, ops-pager with the warning mark, the group name 'Channels of <title>'",
    server: "alerts",
    servers: ["alertsaz"],
    async run(t) {
      const p = await openAlerts(t, "?open=all");
      const marks = (uid) => p.eval(`[...document.querySelectorAll('[data-testid="alert-card-${uid}"] .arow__chans .chan')].map((m) => ({ name: m.dataset.channel, icon: m.querySelector("use").getAttribute("href").split("#")[1].replace(/^hune-icon-/, ""), later: m.classList.contains("chan--later"), gone: m.classList.contains("chan--gone"), tip: m.getAttribute("data-tooltip"), role: m.getAttribute("role"), tab: m.tabIndex }))`);
      const lat = await marks("api-latency");
      t.eq(lat.map((m) => [m.name, m.icon, m.later]), [["ops-telegram", "send", false], ["portal-oncall", "shield-check", false], ["team-discord", "message", true], ["billing-webhook", "link", true]], "the order of notify, the icons and the later steps");
      t.eq(lat[2].tip, "team-discord: step 2, after 15m, not sent yet", "the tooltip of a later mark");
      t.eq(lat[0].tip, "ops-telegram: step 1, after 0m", "the tooltip of a mark");
      t.assert(lat.every((m) => m.role === "img" && m.tab === 0), "each mark is an image that takes the focus");
      t.eq(await p.attr(`${p.tid("alert-card-api-latency")} .arow__chans`, "aria-label"), "Channels of API latency p95", "the group name");
      const pager = (await marks("report-pager")).find((m) => m.name === "ops-pager");
      t.eq([pager.icon, pager.gone, pager.tip], ["warning", true, "ops-pager: step 1, after 0m (not in hune.hcl)"], "a name that hune.hcl does not have");
      // A subject with no channel.notify on billing-webhook: the generic icon and its tooltip.
      const q = await t.page();
      await q.setHeaders(t.authz.headers("limited"));
      await q.goto(t.servers.alertsaz.url + "alerts?open=api");
      await q.waitSel(q.tid("alert-card-api-latency"));
      await q.idle();
      const hidden = await q.eval(`(() => { const m = document.querySelector('[data-testid="alert-card-api-latency"] .chan[data-channel="billing-webhook"]'); return [m.querySelector("use").getAttribute("href").split("#")[1].replace(/^hune-icon-/, ""), m.getAttribute("data-tooltip")]; })()`);
      t.eq(hidden, ["bell", "billing-webhook: you have no channel.notify on it"], "a channel with no channel.notify");
    },
  },

  {
    id: "B721",
    name: "the line of a card: four cells, highest, lowest or worst, interval, last and next; the tooltip of the first cell has the levels and 'for <age>'; '-' for a disabled alert, an error, no run and a not scheduled alert",
    server: "alerts",
    async run(t) {
      const p = await openAlerts(t, "?open=all");
      const vals = async (uid) => (await cardCells(p, uid)).map((c) => `${c.k}: ${c.v}`);
      const tips = async (uid) => (await cardCells(p, uid)).map((c) => c.tip);
      const [latH, latI, latL, latN] = await vals("api-latency");
      t.eq([latH, latI], ["highest: 620 ms", "interval: 5s"], "highest and interval");
      t.assert(re(`^last: ${AGE} ago$`).test(latL) && re(`^next: ${AGE}$`).test(latN), "last and next: " + latL + ", " + latN);
      const latT = await tips("api-latency");
      t.assert(re(`^Warning above 300 ms, critical above 500 ms · Firing for ${AGE}$`).test(latT[0]), "the tooltip of highest: " + latT[0]);
      t.eq(latT[1], "Interval 5s.", "the tooltip of interval");
      t.assert(re(`^Last run ${AGE} ago\\.$`).test(latT[2]) && re(`^Next run in ${AGE}\\.$`).test(latT[3]), "the tooltips of last and next: " + JSON.stringify(latT));
      t.eq((await vals("api-uptime"))[0], "now: 99.9%", "now for one series");
      t.assert(/^Critical below 99%/.test((await tips("api-uptime"))[0]), "the levels of api-uptime");
      t.eq((await vals("db-disk"))[0], "lowest: 12%", "lowest");
      t.assert(re(`^Warning below 20%, critical below 5% · Firing for ${AGE}$`).test((await tips("db-disk"))[0]) || re(`^Warning below 20%, critical below 5% · OK for ${AGE}$`).test((await tips("db-disk"))[0]), "the levels of db-disk: " + (await tips("db-disk"))[0]);
      t.eq((await vals("ingest-batch"))[0], "worst: 15", "worst");
      t.assert(/^Warning within 10 and 20/.test((await tips("ingest-batch"))[0]), "within: " + (await tips("ingest-batch"))[0]);
      // db-connections was made disabled: no version disable, so `since` is null and the tooltip says "disabled".
      t.eq((await vals("db-connections")).slice(0, 1).concat((await vals("db-connections")).slice(2)), ["now: -", "last: -", "next: -"], "disabled: '-' for the value, last and next");
      t.eq((await tips("db-connections"))[2], "No run: disabled.", "the tooltip of last for a disabled alert");
      const lag = await vals("db-lag");
      t.eq(lag[0].endsWith(": -"), true, "an error has no value: " + lag[0]);
      t.assert(re(`^last: ${AGE} ago, error$`).test(lag[2]) && re(`^next: ${AGE}$`).test(lag[3]), "last and next of an error: " + JSON.stringify(lag));
      t.assert(re(`^Query A failed: source_down · .*Error for ${AGE}$`).test((await tips("db-lag"))[0]), "the reason in the tooltip of an error: " + (await tips("db-lag"))[0]);
      t.assert(re(`^Last run ${AGE} ago, error, source_down\\.$`).test((await tips("db-lag"))[2]), "the tooltip of last for an error: " + (await tips("db-lag"))[2]);
      t.eq((await vals("nightly-export")).slice(2), ["last: -", "next: -"], "a disabled alert of the folder reports has no run");
      t.eq((await vals("report-pager")).slice(2), ["last: -", "next: -"], "not scheduled");
      t.eq((await tips("report-pager"))[2], "No run: not scheduled.", "the tooltip of a not scheduled alert");
      // "disabled for <age>": an alert disabled by the control route has a version disable.
      await prepareMetrics(t.ch);
      const a = alertApi(t.server);
      t.eq((await a.createFolder("facts", "Facts")).status, 201, "folder facts");
      try {
        t.eq((await a.create("facts", alertDoc({ uid: "facts-a", title: "Facts A", sql: metricSql("facts"), steps: [{ severity: "warning", is: "above", values: [1] }], notify: [{ after: "0m", channels: ["portal-oncall"] }] }))).status, 201, "facts-a");
        const g = await a.get("facts-a");
        t.eq((await a.control("facts-a", g.etag, false)).status, 200, "disable");
        const q = await openAlerts(t, "?open=facts");
        await q.waitSel(q.tid("alert-card-facts-a"));
        const f = (await cardCells(q, "facts-a"))[0].tip;
        t.assert(re(`disabled for ${AGE}$`).test(f), "disabled for <age>: " + f);
      } finally {
        const g = await a.get("facts-a");
        if (g.status === 200) await a.del("facts-a", g.etag);
        await a.call("DELETE", "api/folders/facts");
      }
    },
  },

  {
    id: "B722",
    name: "the chart of a card: GET values with max_series=5, the series of the answer in order, 2 px in breach, '+<n> series' with its tooltip, a click opens and a drag zooms",
    server: "alerts",
    async run(t) {
      // A range of 30 minutes: a young server has one value each 5 s in it, and on 24 hours all of them are in one bucket.
      const p = await openAlerts(t, "?open=api&from=now-30m&to=now", { width: 1400, height: 1400 });
      const c = await waitChart(p, "alert-card-api-latency-chart", "c.series && c.series.length === 5");
      const req = p.requests.find((r) => /api\/alerts\/api-latency\/values\?/.test(r.url));
      t.assert(req && new URL(req.url).searchParams.get("max_series") === "5", "the read has max_series=5: " + (req && req.url));
      const answer = await (await fetch(req.url)).json();
      t.eq(c.series.map((s) => s.key), answer.series.slice(0, 5).map((s) => s.key), "the series of the answer, in its order");
      for (const s of c.series) {
        const ser = answer.series.find((x) => x.key === s.key);
        const newest = ser.points[ser.points.length - 1];
        t.eq(s.width, newest[2] !== null ? 2 : 1, `the width of ${s.key}`);
      }
      t.assert(c.series.some((s) => s.width === 2), "a series in breach has 2 px: " + JSON.stringify(c.series));
      t.eq(await p.exists(`${p.tid("alert-card-api-latency")} .acard__more`), false, "the card has no +<n> series (30a.7 rule 9)");
      t.eq(answer.more, 3, "the answer has 3 more series");
      // A drag on the chart zooms and opens nothing. A series of one value cannot zoom: wait for 2 values in each series (a young server has 1).
      await p.waitFor(`(() => { document.querySelector('[data-testid="refresh-now"]').click(); const e = document.querySelector('[data-testid="alert-card-api-latency-chart"] [data-points-drawn]'); return !!e && Number(e.dataset.pointsDrawn) >= 10; })()`, { what: "2 values in each series", timeout: 60000 });
      await waitChart(p, "alert-card-api-latency-chart");
      await p.idle();
      await p.waitSel('[data-testid="alert-card-api-latency-chart"] [data-plot]');
      const box = await p.eval(`(() => { const root = document.querySelector('[data-testid="alert-card-api-latency-chart"] [data-plot]'); root.scrollIntoView({ block: "center" }); const r = root.getBoundingClientRect(); const [l, tp, w, h] = root.dataset.plot.split(" ").map(Number); return { x: r.left + l, y: r.top + tp, w, h }; })()`);
      const y = box.y + box.h / 2;
      await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: box.x + box.w * 0.5, y });
      await p.send("Input.dispatchMouseEvent", { type: "mousePressed", x: box.x + box.w * 0.5, y, button: "left", clickCount: 1 });
      for (let i = 1; i <= 8; i++) await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: box.x + box.w * (0.5 + i * 0.05), y, button: "left", buttons: 1 });
      await p.send("Input.dispatchMouseEvent", { type: "mouseReleased", x: box.x + box.w * 0.9, y, button: "left", clickCount: 1 });
      await p.waitFor(`/from=\\d+&to=\\d+/.test(location.search)`, { what: "the drag zooms" });
      t.eq(await p.eval("location.hash"), "", "a drag opens nothing");
      // A click on the title opens the workspace.
      await p.click(`${p.tid("alert-card-api-latency")} a.panel__title`);
      await p.waitFor(`location.hash === "#alert=api-latency"`, { what: "the title opens the workspace" });
    },
  },

  {
    id: "B787",
    name: "the refresh: the button and each tick of the interval read the list and the charts in view again, and send no source query",
    server: "alerts",
    async run(t) {
      const p = await openAlerts(t, "?open=api", { width: 1400, height: 1000 });
      await waitChart(p, "alert-group-api-chart");
      await p.idle();
      const since = await chNow(t);
      const count = (part) => p.requests.filter((r) => r.url.includes(part)).length;
      const lists = count("api/alerts?limit=500");
      const groupReads = count("api/alert-values?folder=api");
      await p.click(p.tid("refresh-now"));
      await p.waitFor(`true`);
      await p.idle();
      await sleep(800);
      t.eq(count("api/alerts?limit=500"), lists + 1, "Refresh reads the list again");
      t.assert(count("api/alert-values?folder=api") > groupReads, "Refresh reads the chart in view again");
      // The interval 10s (the shortest choice of 9.9): two ticks read the list two more times.
      await p.goto(t.url("alerts?refresh=10s"));
      await p.waitSel(p.tid("alerts-page"));
      const at = count("api/alerts?limit=500");
      await sleep(21500);
      t.assert(count("api/alerts?limit=500") >= at + 2, "each tick of the interval reads the list: " + (count("api/alerts?limit=500") - at));
      const rows = await queryKinds(t, since);
      t.eq(rows.filter(([k]) => k !== "alert" && k !== "probe"), [], "no query of Hune but the runs and the probes");
    },
  },

  {
    id: "B793",
    name: "the way from the dashboards: the selector ends with the row Alerts and the bell; Enter opens alerts; with changes in edit mode the leave warning comes first; no row with alerting off",
    server: "alerts",
    async run(t) {
      const a = alertApi(t.server);
      const created = await t.api.create("web", seedDocument("b793-board", "Board of B793"));
      t.assert(created.status === 201 || created.status === 409, "the dashboard of the case: " + created.status);
      const p = await t.page({ width: 1400, height: 900 });
      await p.goto(t.dash("b793-board"));
      await p.idle();
      await p.click(p.tid("header-switcher"));
      await p.waitSel(p.tid("switcher-alerts"));
      const rows = await p.eval(`[...document.querySelectorAll('[role=menu] .menu__item, [role=menu] [role=menuitem]')].map((e) => e.dataset.testid || e.textContent.trim())`);
      t.eq(rows[rows.length - 1], "switcher-alerts", "the row Alerts is the last row: " + JSON.stringify(rows.slice(-3)));
      t.eq((await iconsOf(p, p.tid("switcher-alerts")))[0], "bell", "the bell icon");
      await p.focus(p.tid("switcher-alerts"));
      await p.press("Enter");
      await p.waitSel(p.tid("alerts-page"));
      t.eq(await p.eval("location.pathname"), "/alerts", "Enter opens alerts");
      // Edit mode with changes: the leave warning of 10.2a comes first.
      await p.goto(t.dash("b793-board"));
      await p.idle();
      await p.click(p.tid("edit-toggle"));
      await p.waitSel(p.tid("edit-bar"));
      await moreItem(p, "add-section");
      await p.click(p.tid("header-switcher"));
      await p.waitSel(p.tid("switcher-alerts"));
      await p.click(p.tid("switcher-alerts"));
      await p.waitSel(p.tid("exit-dialog"));
      t.assert(/You have changes that are not saved\./.test(await textOf(p, p.tid("exit-dialog"))), "the leave warning");
      await p.clickText(`${p.tid("exit-dialog")} button`, "Discard");
      await p.waitSel(p.tid("alerts-page"));
      // With alerting off (the server main), the menu has no such row.
      const q = await t.page();
      await q.goto(t.servers.main.url + "d/nodes");
      await q.idle();
      await q.click(q.tid("header-switcher"));
      await q.waitSel(".menu");
      await sleep(200);
      t.eq(await q.exists(q.tid("switcher-alerts")), false, "no row Alerts with alerting off");
      void a;
    },
  },

  {
    id: "B798",
    name: "the button Alerts of the home page: a link to alerts, at the left of New, with the slot of the open incidents; one width with open incidents and with none (30a.3, 9.7)",
    server: "alerts",
    async run(t) {
      const wait = async (p) => {
        await p.waitSel(p.tid("list-alerts"));
        await p.waitFor(`document.querySelector('[data-testid="list-alerts"] .inc-slot__n')?.textContent.trim() !== "-"`, { what: "the count" });
      };
      const state = (p) => p.eval(`(() => { const a = document.querySelector('[data-testid="list-alerts"]'); const n = a.querySelector(".inc-slot__n"); return { href: a.getAttribute("href"), text: a.querySelector(".btn__label").textContent, count: n.textContent.trim(), tip: a.getAttribute("data-tooltip"), width: Math.round(a.getBoundingClientRect().width), next: a.nextElementSibling && a.nextElementSibling.dataset.testid, dot: getComputedStyle(a.querySelector(".inc-slot__dot")).backgroundColor }; })()`);
      const p = await t.page({ width: 1250, height: 700 });
      const page = await t.page({ width: 1250, height: 700 });
      // The two pages read the open incidents one after the other, and the alerts of the server run on: an incident of an earlier case can close, or one can open, between
      // the two reads. The count must be the same at one time, so the case reads both pages again (a pause of one run) until the two counts are equal.
      let s;
      let band;
      for (let i = 0; i < 5; i++) {
        await p.goto(t.url(""));
        await wait(p);
        s = await state(p);
        await openAlerts(t, "", { page });
        band = await textOf(page, `${page.tid("alerts-band-toggle")} .badge`);
        if (s.count === band) break;
        await sleep(6000);
      }
      t.eq([s.href, s.text, s.next, s.width], ["alerts", "Alerts", "list-new-menu", 160], "a link to alerts, before New, 10 rem wide");
      t.eq(s.count, band, "the count of the alerts page");
      t.eq(s.tip, `${s.count} open incidents`, "the tooltip");
      // No incident at all: the count is 0, the dot is green and the width does not change.
      const own = await t.ownAlertServer("homeband", { volumeAlerts: false });
      const q = await t.page({ width: 1250, height: 700 });
      await q.goto(own.url);
      await wait(q);
      const z = await state(q);
      t.eq([z.count, z.tip, z.width], ["0", "No open incident", 160], "no incident: 0, the same width");
      t.assert(z.dot !== s.dot, "the dot is not red with no incident");
    },
  },

  {
    id: "B799",
    name: "the home page of a server with alerting off has no button Alerts and reads no incident (30a.3)",
    async run(t) {
      const s = await t.api.session();
      t.eq(s.json.alerting && s.json.alerting.enabled, false, "the session of the server main");
      const p = await t.page({ width: 1250, height: 700 });
      await p.goto(t.url(""));
      await p.waitSel(p.tid("list-new-menu"));
      await p.idle();
      t.eq(await p.exists(p.tid("list-alerts")), false, "no button");
      t.eq(p.requests.filter((r) => /\/api\/incidents/.test(r.url)).length, 0, "no read of incidents");
    },
  },
];

/** The state word of a card. */
function word(p, uid) {
  return textOf(p, `[data-testid="alert-card-${uid}"] .acard__name .state`);
}
