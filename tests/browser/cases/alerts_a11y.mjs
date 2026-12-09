// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases of the widths, the themes, the keys, the accessibility and the faults of the alert pages (32.17, 30a.19 to 30a.21), on the real
// server `alerts`. The repository has no copy of axe-core, so B780 runs the in-browser scan of lib/a11y_scan.mjs (names, ids, references, header
// cells, contrast, targets, focus) in its place.
import { alertApi, prepareMetrics, setValues, startAlertServer } from "../lib/alerts.mjs";
import { alertDoc, metricSql } from "../lib/alert_fixture.mjs";
import { HSCROLL, TARGETS, scan, selfTest } from "../lib/a11y_scan.mjs";
import { startTcpProxy } from "../lib/tcp_proxy.mjs";
import { chartOf, botsFixture, clearNotices, openAlert, openAlerts, openGroup, scratchAlerts, sleep, textOf, textsOf, tipOf, waitBuilder, waitChart, waitNotice, cardCells } from "../lib/alert_h.mjs";

let botStop = null;

/** The bots of the settings (30a.18) on the real routes, with the scenario of the fake services (`botsFixture`): it runs before the page loads, and `open` opens the area of the test. */
const bot = (variant) => async (p, t) => {
  if (botStop) botStop();
  t.allow(p, /Failed to load resource: the server responded with a status of (502|503)/);
  botStop = (await botsFixture(t, variant)).stop;
};
const openTest = async (p) => {
  await p.waitFor(`!/Unknown/.test(document.querySelector('[data-testid="bot-state"]')?.textContent || "Unknown")`, { what: "the state line" });
  await p.click(p.tid("bot-test"));
  await p.waitSel(p.tid("bot-test-area"));
  await p.waitFor(`!/Reading/.test(document.querySelector('[data-testid="bot-test-area"]').textContent)`, { what: "the list is loaded" });
};

/** The views of B779 and B780: a name, the address, and the selector that says the view is ready. */
const VIEWS = [
  ["alerts page", "alerts?open=api", '[data-testid="alert-card-api-latency"]'],
  ["workspace, Builder", "alerts#alert=api-latency", '[data-testid="alert-builder"] [data-testid="alert-actions"]'],
  ["workspace, JSON", "alerts#alert=api-latency", '[data-testid="alert-builder"] [data-testid="alert-actions"]', async (p) => { await p.click(p.tid("alert-json-switch")); await p.waitSel(p.tid("alert-json")); }],
  ["workspace, History", "alerts#alert=api-latency&tab=history", '[data-testid="alert-history"] .ws-card'],
  ["new alert", "alerts#new=api", '[data-testid="alert-builder"] [data-testid="alert-actions"]'],
  ["channels", "alerts#channels", '[data-testid="channel-coverage"]'],
  ["channel page", "alerts#channel=ops-telegram", '[data-testid="channel-page"] .chan-sends'],
  ["channel page, Discord bot", "alerts#channel=ops-bot", '[data-testid="bot-test-card"]', openTest, bot("set")],
  ["channel page, Discord token refused", "alerts#channel=dev-bot", '[data-testid="bot-test-card"]', openTest, bot("set")],
  ["channel page, Telegram bot", "alerts#channel=ops-chat", '[data-testid="bot-test-card"]', openTest, bot("set")],
];

async function openView(t, p, [, path, ready, then, before]) {
  if (before) await before(p, t);
  await p.goto(t.url(path));
  await p.waitSel(ready, { timeout: 20000 });
  await p.idle();
  if (then) await then(p, t);
  await sleep(400);
}

/**
 * The targets under 24 px that the spec keeps for now, each with its cause (HANDOFF-REPORT.md, "Spec issues"). The list is closed: a new small
 * target fails B779.
 */
const SMALL_TARGETS_KEPT = [
  // The 20 cells of the strip of the last sends (30a.18) are 14 px wide and touch: the spec draws 20 cells in the card.
  /^i\.chan-s--(sent|failed|none) 14x24 /,
  // The warning mark of a channel chip whose last send failed (30a.12): 14 px, next to the remove button of the chip.
  /^span\.ab-chip__warn 14x14 /,
];

/** A group with a long title (up to 128 characters, 7.37) and one alert in breach that notifies ops-telegram: the failure mode of a long name. */
const LONG_GROUP = "Group with a long name that the rows of the alert pages have to cut with an ellipsis and never draw over the next column";

/** Make the long group and its alert (the id of the alert is `longg-<tag>`), wait until it fires, run `fn(uid)` and remove them. */
async function withLongGroup(t, tag, fn) {
  t.assert(LONG_GROUP.length > 100 && LONG_GROUP.length <= 128, "the long title is 101 to 128 characters: " + LONG_GROUP.length);
  const uid = `longg-${tag}`;
  await prepareMetrics(t.ch);
  await setValues(t.ch, [[uid, "x", 100]]);
  const doc = alertDoc({ uid, title: "Alert of the long group", sql: metricSql(uid), steps: [{ severity: "critical", is: "above", values: [10] }], notify: [{ after: "0m", channels: ["ops-telegram"] }] });
  const cleanup = await scratchAlerts(t, `lg${tag}`, LONG_GROUP, [doc]);
  try {
    await alertApi(t.server).waitItem(uid, (i) => i.status && i.status.state === "firing", { what: "the alert of the long group in breach" });
    return await fn(uid);
  } finally {
    await cleanup();
  }
}

/**
 * The faults of a long group name at one width (AP-01, AP-02, AP-04, AP-05): the open incident row, the row of the channel in #channels and the
 * table Used by of the channel page. A name ends with an ellipsis, a box never leaves its cell, and the alert names do not break after one word.
 */
async function longNameFaults(t, uid, width) {
  const bad = [];
  const p = await t.page({ width, height: 900 });
  const open = async (path, ready) => { await p.goto(t.url(path)); await p.waitSel(ready, { timeout: 20000 }); await p.idle(); await sleep(400); };
  await open("alerts", p.tid("alerts-page"));
  // The band shows 10 rows: "Show all" when the incident of the case is not one of them.
  await p.waitFor(`!!document.querySelector('[data-testid="alerts-band"] .inc-row')`, { what: "the open incidents" });
  if (!(await p.exists(`[data-testid^="inc-${uid}-"]`))) await p.click(p.tid("inc-all"));
  await p.waitSel(`[data-testid^="inc-${uid}-"]`);
  const inc = await p.eval(`(() => {
    const row = document.querySelector('[data-testid^="inc-${uid}-"]');
    const link = row.querySelector(".inc-link").getBoundingClientRect();
    const g = row.querySelector(".inc-g");
    const cell = g.parentElement.getBoundingClientRect();
    const b = g.getBoundingClientRect();
    return { link: Math.round(link.width), overflow: getComputedStyle(g).textOverflow, out: Math.round(b.right - cell.right), rowOut: Math.round(b.right - row.getBoundingClientRect().right) };
  })()`);
  if (inc.link < 60) bad.push(`the name of the incident row is ${inc.link} px wide`);
  if (inc.overflow !== "ellipsis") bad.push(`the group of the incident row has text-overflow ${inc.overflow}`);
  if (inc.out > 1 || inc.rowOut > 0) bad.push(`the group of the incident row leaves its cell by ${inc.out} px (row ${inc.rowOut})`);
  await open("alerts#channels", p.tid("channel-row-ops-telegram"));
  const chip = await p.eval(`(() => {
    const row = document.querySelector('[data-testid="channel-row-ops-telegram"]');
    const chip = [...row.querySelectorAll(".gchip")].find((c) => c.textContent.startsWith("Group with a long name"));
    const cell = chip.closest(".chl__cell").getBoundingClientRect();
    const b = chip.getBoundingClientRect();
    return { out: Math.round(b.right - cell.right), overflow: getComputedStyle(chip.firstElementChild).textOverflow, tip: chip.getAttribute("data-tooltip") };
  })()`);
  if (chip.out > 1) bad.push(`the group chip leaves its cell by ${chip.out} px`);
  if (chip.overflow !== "ellipsis") bad.push(`the name of the group chip has text-overflow ${chip.overflow}`);
  if (chip.tip !== LONG_GROUP) bad.push("the group chip has no tooltip with the full name: " + chip.tip);
  await open("alerts#channel=ops-telegram", `${p.tid("channel-page")} .chan-sends`);
  await p.waitFor(`!!document.querySelector('.chu a[href="alerts#alert=${uid}"]')`, { what: "the row of the long group in Used by" });
  const used = await p.eval(`(() => { const a = document.querySelector('.chu a[href="alerts#alert=${uid}"]'); return { name: Math.round(a.getBoundingClientRect().height), high: Math.round(a.closest("tr").getBoundingClientRect().height), hs: ${HSCROLL} }; })()`);
  if (width >= 700 && used.name > 40) bad.push(`the alert name of Used by is ${used.name} px high (more than two lines)`);
  if (width >= 700 && used.high > 200) bad.push(`the row of Used by is ${used.high} px high`);
  if (used.hs.doc > 0 || used.hs.main > 0) bad.push(`the channel page scrolls sideways: ${JSON.stringify(used.hs)}`);
  return bad;
}

export const cases = [
  {
    id: "B778",
    name: "the widths: 3, 2 and 1 cards in a row at 1500, 900 and 899 px; the chart of a group under its text at 1100 px; the title row scrolls at 699 px; the band heads for the screen reader only at 1000 px",
    server: "alerts",
    async run(t) {
      const cols = async (w) => {
        const p = await openAlerts(t, "?open=api", { width: w, height: 1200 });
        await p.waitSel(p.tid("alert-card-api-latency"));
        return p.eval(`new Set([...document.querySelectorAll('[data-testid="alert-group-api"] .agrid > .acard')].map((c) => Math.round(c.getBoundingClientRect().left))).size`);
      };
      t.eq([await cols(1500), await cols(900), await cols(899)], [3, 2, 1], "3, 2 and 1 cards in a row");
      const p = await openAlerts(t, "", { width: 1100, height: 1000 });
      const g = await p.eval(`(() => { const c = document.querySelector('[data-testid="alert-group-api"]'); const a = c.querySelector(".gcard__text").getBoundingClientRect(); const b = c.querySelector(".gcard__plot").getBoundingClientRect(); return [Math.round(a.bottom), Math.round(b.top)]; })()`);
      t.assert(g[1] >= g[0] - 1, "the chart of a group under its text at 1100 px: " + JSON.stringify(g));
      const q = await openAlert(t, "api-latency", { width: 699, height: 900 });
      await q.waitSel(q.tid("alert-title-row"));
      t.eq(await q.eval(`getComputedStyle(document.querySelector('[data-testid="alert-title-row"]')).position`), "static", "the title row scrolls with the page at 699 px");
      const r = await openAlerts(t, "", { width: 1000, height: 900 });
      await r.waitSel(`${r.tid("alerts-band")} .inc-row`);
      const heads = await r.eval(`[...document.querySelectorAll('[data-testid="alerts-band"] [role=columnheader]')].map((h) => { const b = h.getBoundingClientRect(); return [h.textContent, b.width > 2 && b.height > 2]; })`);
      const hidden = heads.filter((h) => !h[1]).map((h) => h[0]);
      t.eq(hidden, ["Series in breach, or reason", "Channels"], "two heads hide for the eye at 1000 px and stay in the DOM");
      // At 520 px, Silence and Disable of a card keep their names and their tooltips.
      const s = await openAlerts(t, "?open=api", { width: 520, height: 900 });
      await s.waitSel(s.tid("alert-card-api-errors-silence"));
      t.eq([await textOf(s, s.tid("alert-card-api-errors-silence")), await textOf(s, s.tid("alert-card-api-errors-control")), await tipOf(s, s.tid("alert-card-api-errors-control"))], ["Silence", "Disable", "Disable"], "the buttons of a card at 520 px");
      // A group title of 128 characters: the group of an incident row and the chip of a channel end with an ellipsis, and no box leaves its cell.
      await withLongGroup(t, "w", async (uid) => {
        for (const w of [1440, 1100]) t.eq(await longNameFaults(t, uid, w), [], `a long group name at ${w} px`);
      });
    },
  },

  {
    id: "B779",
    name: "390 px: no horizontal scroll on the alerts page, the workspace with Builder, JSON and History, a new alert, #channels and a channel page; each target is 24 x 24 px or has its room",
    server: "alerts",
    timeout: 200000,
    async run(t) {
      const p = await t.page({ width: 390, height: 844 });
      await openView(t, p, VIEWS[0]);
      await selfTest(t, p);
      const bad = [];
      for (const v of VIEWS) {
        await openView(t, p, v);
        const h = await p.eval(HSCROLL);
        if (h.doc > 0 || h.main > 0) bad.push(`${v[0]}: horizontal scroll ${JSON.stringify(h)}`);
        const small = (await p.eval(`${TARGETS}("#app-main")`)).filter((x) => !SMALL_TARGETS_KEPT.some((r) => r.test(x)));
        if (small.length) bad.push(`${v[0]}: small targets ${small.slice(0, 6).join("; ")}`);
      }
      // A table scrolls inside its card.
      await openView(t, p, VIEWS[5]);
      t.eq(await p.eval(`getComputedStyle(document.querySelector('[data-testid="channel-coverage"] .cov-wrap')).overflowX`), "auto", "the coverage table scrolls inside its card");
      // A long group name at 390 px: the channel page (the group column and the state words of Used by) does not scroll the page sideways.
      await withLongGroup(t, "n", async (uid) => {
        bad.push(...(await longNameFaults(t, uid, 390)));
      });
      t.eq(bad, [], "390 px");
    },
  },

  {
    id: "B780",
    name: "the accessibility scan in place of axe-core (absent from the repository): no fault in both themes on the alerts page, the workspace with Builder, JSON and History, a new alert, #channels and a channel page",
    server: "alerts",
    timeout: 300000,
    async run(t) {
      const faults = [];
      for (const theme of ["dark", "light"]) {
        const p = await t.page({ width: 1400, height: 1000 });
        await p.send("Page.addScriptToEvaluateOnNewDocument", { source: `try { localStorage.setItem("hune.theme", ${JSON.stringify(theme)}); } catch (e) {}` });
        await openView(t, p, VIEWS[0]);
        t.eq(await p.attr("html", "data-theme"), theme, "the theme");
        if (theme === "dark") await selfTest(t, p);
        for (const v of VIEWS) {
          await openView(t, p, v);
          const r = await scan(p);
          for (const [k, list] of Object.entries(r)) for (const x of list) if (!(k === "targets" && SMALL_TARGETS_KEPT.some((re) => re.test(x)))) faults.push(`${theme} ${v[0]} ${k}: ${x}`);
          // AP-06: each focusable cell of the strip of the last sends has a name (the text of its tooltip) and the role img.
          if (v[0] === "channel page") {
            await p.waitFor(`document.querySelectorAll(".chan-strip [tabindex]").length > 0`, { what: "the cells of the strip" });
            const unnamed = await p.eval(`[...document.querySelectorAll(".chan-strip [tabindex]")].filter((c) => c.getAttribute("role") !== "img" || !c.getAttribute("aria-label") || c.getAttribute("aria-label") !== c.getAttribute("data-tooltip")).length`);
            if (unnamed) faults.push(`${theme} ${v[0]}: ${unnamed} cells of the strip with no name`);
          }
          // AP-07: the page has no badge Read-only (a read-only instance has none, and a writable instance has none).
          if (v[0] === "alerts page") {
            const badges = await p.eval(`document.querySelectorAll(".ro-badge").length`);
            if (badges) faults.push(`${theme} ${v[0]}: ${badges} Read-only badges`);
          }
        }
      }
      t.note("axe-core is not in the repository: the in-browser scan of lib/a11y_scan.mjs ran in its place (names, ids, references, header cells, page level, contrast, targets, focus rings).");
      t.eq(faults, [], "the faults of the scan");
    },
  },

  {
    id: "B781",
    name: "the themes: the theme button gives System, Dark and Light on the alert pages; each chart draws again after a change; the colours of the levels and the states come from the tokens",
    server: "alerts",
    async run(t) {
      const p = await openAlerts(t, "?open=api", { width: 1400, height: 1400 });
      await waitChart(p, "alert-card-api-latency-chart");
      await waitChart(p, "alert-group-api-chart");
      await sleep(500);
      // The image of each canvas of a chart: the engine draws again on the event "hune-theme" (panels/common.js).
      const images = () => p.eval(`[...document.querySelectorAll('[data-testid="alert-card-api-latency-chart"] canvas, [data-testid="alert-group-api-chart"] canvas')].map((c) => c.toDataURL().length + ":" + c.toDataURL().slice(-64))`);
      const labels = [];
      let changes = 0;
      for (let i = 0; i < 3; i++) {
        labels.push(await p.attr(p.tid("theme-toggle"), "aria-label"));
        const before = await images();
        const theme = await p.attr("html", "data-theme");
        await p.click(p.tid("theme-toggle"));
        await sleep(800);
        if ((await p.attr("html", "data-theme")) !== theme) {
          changes += 1;
          const after = await images();
          t.assert(before.length > 0 && after.every((x, j) => x !== before[j]), "each chart draws again after a change of the theme");
        }
      }
      t.assert(changes >= 1, "the button changes the theme");
      t.eq(labels.map((l) => l.replace(/^Theme: /, "").split(/[ .]/)[0]).sort(), ["Dark", "Light", "System"], "System, Dark and Light: " + JSON.stringify(labels));
      const colours = async () => p.eval(`(() => { const v = (n) => getComputedStyle(document.documentElement).getPropertyValue(n).trim(); const lvl = getComputedStyle(document.querySelector('[data-testid="alert-card-api-latency"] .acard__name .state')).color; return { lvl, red: v("--viz-red") }; })()`);
      const c = await colours();
      t.assert(c.red !== "", "the token --viz-red");
      await p.eval(`localStorage.setItem("hune.theme", "dark")`);
      await p.reload();
      await p.waitSel(p.tid("alert-card-api-latency"));
      const d = await colours();
      await p.eval(`localStorage.setItem("hune.theme", "light")`);
      await p.reload();
      await p.waitSel(p.tid("alert-card-api-latency"));
      const l = await colours();
      t.assert(d.red !== l.red, "the token of the red differs in the two themes: " + JSON.stringify([d, l]));
    },
  },

  {
    id: "B782",
    name: "keys and focus: Escape closes a menu, the form of a silence, a rename and a confirmation; the column heads; the polite live regions; the accessible names of 30a.21; the chip of the Dry run takes the focus",
    server: "alerts",
    async run(t) {
      const p = await openAlerts(t, "?open=api", { width: 1400, height: 1100 });
      // The listboxes of the filters and Escape.
      for (const [dim, name] of [["state", "State"], ["group", "Group"], ["channel", "Channel"]]) {
        await p.click(p.tid(`filter-${dim}`));
        await p.waitSel(p.tid(`filter-${dim}-menu`));
        t.eq(await p.attr(p.tid(`filter-${dim}-menu`), "aria-label"), name, `the listbox ${name}`);
        await p.press("ArrowDown");
        await p.press("Escape");
        await p.waitGone(p.tid(`filter-${dim}-menu`));
        t.eq(await p.eval(`document.activeElement.dataset.testid`), `filter-${dim}`, "Escape gives the focus back to the selector");
      }
      // A rename and Escape.
      await p.click(`${p.tid("alert-group-api")} [data-tooltip^="Rename the group"]`);
      await p.waitSel(".gcard__rename");
      await p.press("Escape");
      await p.waitGone(".gcard__rename");
      t.eq(await p.eval(`document.activeElement.getAttribute("data-tooltip")`), "Rename the group API", "Escape ends a rename, the focus on Rename");
      // The column heads and the names.
      t.eq(await p.attr(`${p.tid("alerts-band")} [role=table]`, "aria-label"), "Open incidents", "the band table");
      t.assert((await p.count(`${p.tid("alerts-band")} [role=columnheader]`)) === 6 && (await p.count(`${p.tid("alert-group-api-legend")} [role=columnheader]`)) === 5, "the column heads");
      t.eq(await p.eval(`document.getElementById("app-notices")?.getAttribute("aria-live") || document.getElementById("app-notices")?.getAttribute("role")`), "polite", "the notices are polite");
      // A confirmation and Escape; the form of a silence and Escape.
      await p.goto(t.url("alerts#alert=api-errors"));
      await waitBuilder(p);
      await p.click(p.tid("alert-delete"));
      await p.waitSel(p.tid("alert-delete-confirm"));
      // AP-03: the question takes the focus (on Confirm delete), it is a named group, and Escape gives the focus back to Delete.
      t.eq(await p.eval(`document.activeElement.dataset.testid`), "alert-delete-confirm", "the question of Delete takes the focus");
      t.eq(await p.eval(`document.querySelector('[data-testid="alert-delete-confirm"]').closest('[role=group]')?.getAttribute("aria-label")`), "Delete this alert?", "the question is a named group");
      await p.press("Escape");
      await p.waitGone(p.tid("alert-delete-confirm"));
      t.eq(await p.eval(`document.activeElement.dataset.testid`), "alert-delete", "Escape on the question gives the focus back to Delete");
      await p.click(p.tid("alert-silence"));
      await p.waitSel(p.tid("alert-silence-form"));
      await p.press("Escape");
      await p.waitGone(p.tid("alert-silence-form"));
      // The names of the builder: Expression <ref>, Level <k>, Step <k>; the problem list and the Dry run card are polite.
      t.eq(await p.attr(p.tid("alert-expression-B"), "aria-label"), "Expression B", "Expression <ref>");
      t.assert((await p.eval(`[...document.querySelectorAll('[data-testid^="alert-level-B-"][role=group], [data-testid^="alert-level-B-"][aria-label]')].map((e) => e.getAttribute("aria-label"))`)).includes("Level 1"), "Level <k>");
      t.eq(await p.attr(p.tid("alert-step-1"), "aria-label"), "Step 1", "Step <k>");
      t.assert(await p.eval(`[...document.querySelectorAll('[data-testid="alert-builder"] .ab-problems')].every((e) => e.getAttribute("aria-live") === "polite")`), "the problem lists are polite");
      t.eq(await p.attr(p.tid("alert-dry-run-result"), "aria-live"), "polite", "the result of the Dry run is polite");
      await p.click(p.tid("alert-dry-run"));
      await p.waitFor(`!document.querySelector('[data-testid="alert-dry-run-chip"]').hidden`, { what: "the chip", timeout: 30000 });
      await p.focus(p.tid("alert-dry-run-chip"));
      t.eq(await p.eval(`document.activeElement.dataset.testid`), "alert-dry-run-chip", "the chip takes the focus");
    },
  },

  {
    id: "B784",
    name: "hostile texts: a series key, a note and a channel label with <img src=x onerror=alert(1)> and <b>x</b> show as text in the band, the cards, the tooltips, the History and the forms",
    server: "alerts",
    timeout: 120000,
    async run(t) {
      const a = alertApi(t.server);
      // A note cannot hold "<" (rule 9 of 7.37): the server refuses it, so the note of the case holds "&" and quotes only.
      const refused = await a.silence({ uid: "db-hostile", start_ms: Date.now(), end_ms: Date.now() + 600000, note: "<b>x</b>" });
      t.eq(refused.status, 400, "a note with markup is refused");
      const note = `x" onmouseover="alert(1)" & 'y' note`;
      const s = await a.silence({ uid: "db-hostile", start_ms: Date.now(), end_ms: Date.now() + 600000, note });
      t.eq(s.status, 201, "a silence with quotes and an ampersand in the note");
      try {
        const p = await openAlerts(t, "?open=db", { width: 1400, height: 1100 });
        await p.waitSel(p.tid("inc-db-hostile-firing"));
        const key = "host=<img src=x onerror=alert(1)> <b>x</b>";
        t.eq(await textOf(p, `${p.tid("inc-db-hostile-firing")} .inc-s code`), key, "the band shows the key as text");
        await p.goto(t.url("alerts#alert=db-hostile&tab=history"));
        await p.waitFor(`document.querySelector('[data-testid="alert-history"]')?.textContent.includes("note")`, { what: "the note in the History" });
        t.assert((await textOf(p, p.tid("alert-history"))).includes(note), "the note as text");
        await p.goto(t.url("alerts#alert=db-hostile"));
        await waitChart(p, "alert-chart");
        await p.click(p.tid("alert-silence"));
        await p.waitFor(`[...document.querySelectorAll('[data-testid="silence-series"] option')].some((o) => o.textContent === ${JSON.stringify(key)})`, { what: "the key in the form" });
        await p.goto(t.url("alerts#channels"));
        await p.waitSel(p.tid("channel-row-team-discord"));
        const facts = await p.eval(`({ img: document.querySelectorAll('img[src="x"], img[src$="/x"]').length, b: [...document.querySelectorAll("#app-main b")].filter((e) => e.textContent === "x" || e.textContent === "Discord").length, xss: typeof window.__x })`);
        t.eq(facts, { img: 0, b: 0, xss: "undefined" }, "no element and no script from the texts");
        t.eq(p.dialogs.length, 0, "no dialog");
      } finally {
        await a.cancelSilence(s.json.id);
      }
    },
  },

  {
    id: "B785",
    name: "no securitypolicyviolation event and no console error on each alert page of the suite",
    server: "alerts",
    timeout: 200000,
    async run(t) {
      const p = await t.page({ width: 1400, height: 1000 });
      for (const v of VIEWS) await openView(t, p, v);
      await p.goto(t.url("alerts#alert=db-lag&tab=history"));
      await p.waitSel(`${p.tid("alert-history")} .ws-card`);
      await p.idle();
      t.eq(p.unexpectedProblems(), [], "no CSP violation and no console error");
      // The detector works: an inline script is a violation that the page logs.
      await p.eval(`(() => { const s = document.createElement("script"); s.textContent = "window.__x = 1"; document.head.append(s); })()`);
      await sleep(300);
      t.assert(p.problems.some((x) => /CSP violation|Content Security Policy/.test(x)), "the detector sees a CSP violation");
      p.problems.length = 0;
    },
  },

  {
    id: "B788",
    name: "the errors of actions: each reason of 422 invalid_silence, a 403 and a 409 of a control, a 422 invalid_document of an enable, 503 server_busy of a test, 503 alerting_unavailable, another code, a validate that does not answer",
    server: "alerts",
    timeout: 200000,
    async run(t) {
      const json = (status, code, extra = {}) => ({ status, headers: { "Content-Type": "application/json", ...(extra.retryAfter ? { "Retry-After": String(extra.retryAfter) } : {}) }, body: JSON.stringify({ error: { code, message: extra.message || "x", retryable: false, ...(extra.body || {}) } }) });
      const p = await openAlerts(t, "?open=api", { width: 1400, height: 1100 });
      t.allow(p, /Failed to load resource|net::ERR_FAILED/);
      const silence = p.tid("alert-card-api-errors-silence");
      for (const [reason, text, extra] of [
        ["ended", "The end of the silence is in the past.", {}],
        ["too_long", "A silence lasts 7 days at most.", { max_ms: 604800000 }],
        ["bad_series", "This series key cannot have a silence.", {}],
        ["too_many", "This alert has too many silences: 16 active, or 60 in one hour.", {}],
      ]) {
        const stop = p.fulfillWhen((r) => r.method === "POST" && r.url.endsWith("api/silences"), json(422, "invalid_silence", { body: { reason, ...extra } }));
        await clearNotices(p);
        await p.click(silence);
        await waitNotice(p, new RegExp("^" + text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") + "$"));
        stop();
      }
      const control = p.tid("alert-card-api-errors-control");
      for (const [answer, text] of [
        [json(403, "forbidden"), "API error rate is not changed: you have no alert.control."],
        [json(409, "conflict"), "API error rate changed. Load the page again."],
        [json(503, "alerting_unavailable"), "The alert state database does not answer. Try again."],
        [json(500, "internal_error"), "The request failed: internal_error."],
      ]) {
        const stop = p.fulfillWhen((r) => r.method === "POST" && r.url.endsWith("api/alerts/api-errors/control"), answer);
        await clearNotices(p);
        await p.click(control);
        await waitNotice(p, new RegExp("^" + text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") + "$"));
        stop();
      }
      // An enable with a class C fault.
      await p.goto(t.url("alerts?open=db"));
      await p.waitSel(p.tid("alert-card-db-connections-control"));
      const stop = p.fulfillWhen((r) => r.method === "POST" && r.url.endsWith("api/alerts/db-connections/control"), json(422, "invalid_document", { body: { errors: [{ code: "bad_reference", message: "source prod is down", pointer: "/queries/0/source", line: null, column: null }] } }));
      await clearNotices(p);
      await p.click(p.tid("alert-card-db-connections-control"));
      await waitNotice(p, /^DB connections is not enabled: source prod is down\.$/);
      stop();
      // A test with 503 server_busy and its Retry-After.
      await p.goto(t.url("alerts#channel=ops-telegram"));
      await p.waitSel(p.tid("channel-test"));
      const stopTest = p.fulfillWhen((r) => r.method === "POST" && r.url.endsWith("api/channels/ops-telegram/test"), json(503, "server_busy", { retryAfter: 7, body: { retry_after: 7 } }));
      await p.click(p.tid("channel-test"));
      await p.waitFor(`/^Wait \\d+ s before the next test\\.$/.test(document.querySelector(".chan-test")?.textContent || "")`, { what: "Wait <n> s" });
      stopTest();
      // A validate that does not answer.
      await p.goto(t.url("alerts#alert=api-errors"));
      await waitBuilder(p);
      const stopV = p.failWhen((r) => r.method === "POST" && r.url.endsWith("api/alerts/validate"));
      await p.fill(p.tid("alert-title"), "API error rate offline");
      await p.waitFor(`/^The server does not check the draft now\\./.test(document.querySelector(".ab-away:not([hidden])")?.textContent || "")`, { what: "The server does not check the draft now", timeout: 10000 });
      stopV();
    },
  },

  {
    id: "B791",
    name: "tooltips by keyboard and touch: the escalation line, the channel marks, the strip, the lane and '+<n> series' take the focus; a tap shows a tooltip and a second tap hides it; the arrows move",
    server: "alerts",
    async run(t) {
      const p = await openAlert(t, "api-latency", { width: 1400, height: 1000 });
      await waitChart(p, "alert-chart");
      await p.waitFor(`!!document.querySelector('[data-testid="alert-strip"]').dataset.spans`, { what: "the strip" });
      // The strip draws a segment of at least one pixel only: on a window of 24 h a firing state that is younger than about 40 s has no drawn segment, so the arrow has
      // nowhere to go. The alert api-latency can have fired again a short time ago (after an earlier case, or when the case runs alone), so the case reloads the page
      // until the strip has its second segment.
      for (let i = 0; i < 6 && (await p.count('[data-testid="alert-strip"] .astrip__seg')) < 2; i++) {
        await sleep(20000);
        await p.reload();
        await p.idle();
        await waitChart(p, "alert-chart");
        await p.waitFor(`!!document.querySelector('[data-testid="alert-strip"]').dataset.spans`, { what: "the strip" });
      }
      const focusable = await p.eval(`[
        document.querySelector('[data-testid="alert-title-row"] .rec--esc'),
        document.querySelector('[data-testid="alert-title-row"] .chan'),
        document.querySelector('[data-testid="alert-strip"] .astrip__bar'),
        document.querySelector('[data-testid="alert-runs"] .aruns__area'),
        [...document.querySelectorAll('[data-testid="alert-key"] .chartCore__legendItem')].find((e) => /^\\+\\d+ series$/.test(e.textContent)),
      ].map((e) => e && e.tabIndex === 0 && !!(e.getAttribute("data-tooltip") || e.getAttribute("aria-label")))`);
      t.eq(focusable, [true, true, true, true, true], "each takes the focus and names its tooltip");
      const bar = `${p.tid("alert-strip")} .astrip__bar`;
      await p.focus(bar);
      const tip = () => p.eval(`(() => { const t = document.querySelector('[data-testid="alert-strip"] .atip'); return t.hidden ? null : t.textContent; })()`);
      t.assert(await tip(), "the tooltip shows on focus");
      await p.press("Home");
      const first = await tip();
      await p.press("ArrowRight");
      t.assert((await tip()) !== first, "the arrow moves to the next segment");
      await p.press("Escape");
      t.eq(await tip(), null, "Escape hides it");
      await p.eval("document.activeElement.blur()");
      // A tap shows the tooltip and a second tap hides it.
      const box = await p.eval(`(() => { const r = document.querySelector('${bar}').getBoundingClientRect(); return { x: r.left + r.width - 3, y: r.top + r.height / 2 }; })()`);
      const tap = async () => {
        await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: box.x, y: box.y }] });
        await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
        await sleep(200);
      };
      await tap();
      t.assert(await tip(), "a tap shows the tooltip");
      await tap();
      t.eq(await tip(), null, "a second tap hides it");
    },
  },

  {
    id: "B776",
    name: "the alert state database away: the banner with role alert above the page and the workspace, Unknown, 'Open incidents unknown', 'Unknown: the alert state database does not answer.' in each chart, the runs unknown",
    server: "alerts",
    storePg: true,
    timeout: 240000,
    async run(t) {
      const proxy = await startTcpProxy(t.pg.port);
      const pg = { ...t.pg, port: proxy.port };
      const own = await startAlertServer(t.ch, pg, t.channels, { name: `own-b776-${Date.now() % 100000}`, volumeAlerts: false });
      try {
        await prepareMetrics(t.ch);
        await setValues(t.ch, [["away", "x", 50]]);
        const a = alertApi(own);
        await a.createFolder("away", "Away");
        t.eq((await a.create("away", alertDoc({ uid: "away-a", title: "Away A", sql: metricSql("away"), steps: [{ severity: "critical", is: "above", values: [10] }], notify: [{ after: "0m", channels: ["portal-oncall"] }] }))).status, 201, "an alert");
        await a.waitItem("away-a", (i) => i.status && i.status.state === "firing");
        proxy.cut();
        const end = Date.now() + 60000;
        for (;;) {
          const r = await a.list();
          if (r.status === 200 && r.json.alerting && r.json.alerting.reason === "state_unavailable") break;
          if (Date.now() > end) throw new Error("the list does not say state_unavailable: " + r.text.slice(0, 300));
          await sleep(1000);
        }
        const p = await t.page({ width: 1400, height: 1100 });
        t.allow(p, /Failed to load resource/);
        await p.goto(own.url + "alerts?open=away");
        await p.waitSel(p.tid("alerts-banner"));
        await p.idle();
        t.eq(await p.attr(p.tid("alerts-banner"), "role"), "alert", "role alert");
        t.assert(/^Alerting does not run: the alert state database does not answer since \d\d:\d\d\.$/.test(await textOf(p, p.tid("alerts-banner"))), "the banner: " + (await textOf(p, p.tid("alerts-banner"))));
        t.eq(await textOf(p, `${p.tid("alerts-band")} .inc-none`), "Open incidents unknown: the alert state database does not answer.", "the band");
        t.eq(await textOf(p, `${p.tid("alert-card-away-a")} .acard__name .state`), "Unk", "the state word");
        t.eq(await p.attr(`${p.tid("alert-card-away-a")} .acard__name .state`, "aria-label"), "Unknown", "the name of the state");
        t.assert((await textOf(p, p.tid("alert-card-away-a"))).includes("Unknown: the alert state database does not answer."), "the chart of the card");
        t.eq((await cardCells(p, "away-a")).slice(2).map((c) => [c.v, c.tip]), [["-", "The runs are unknown."], ["-", "The runs are unknown."]], "last and next: the runs are unknown");
        await p.goto(own.url + "alerts#alert=away-a");
        await p.waitSel(p.tid("alert-workspace"));
        t.assert(await p.eval(`(() => { const b = document.querySelector('[data-testid="alerts-banner"]'); const w = document.querySelector('[data-testid="alert-workspace"]'); return !!b && !!w && (b.compareDocumentPosition(w) & Node.DOCUMENT_POSITION_FOLLOWING) > 0; })()`), "the banner is above the workspace");
      } finally {
        proxy.restore();
        await own.stop();
        await proxy.close();
      }
    },
  },
];
