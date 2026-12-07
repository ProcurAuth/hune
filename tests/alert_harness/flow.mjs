// SPDX-License-Identifier: MIT OR Apache-2.0
// Functional checks of the alert pages on the harness (server.mjs and its fake API): node tests/alert_harness/flow.mjs. A test tool:
// it checks the page against the fake answers of section 30 before the server of section 30 exists. The browser cases of 32.17 run
// against the real server. Each check prints "ok" or "FAIL"; the exit code is the count of failures.
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Browser, sleep } from "../browser/lib/cdp.mjs";
import { startHarness } from "./server.mjs";

const { server, port, api } = await startHarness(0);
const base = `http://127.0.0.1:${port}/`;
const b = await Browser.launch({ profileDir: mkdtempSync(join(process.env.PROFILE_ROOT || tmpdir(), "alert-flow-")), width: 1920, height: 1200 });
let fails = 0;
const ok = (cond, what) => {
  if (!cond) fails += 1;
  console.log(cond ? "ok  " : "FAIL", what);
};
try {
  const ctx = await b.newContext();
  const p = await ctx.newPage({ width: 1920, height: 1200 });
  const ev = (js) => p.eval(js);
  const S = (x) => JSON.stringify(x);
  const text = (sel) => ev(`(function(){var e=document.querySelector(${S(sel)}); return e ? e.textContent.replace(/\\s+/g," ").trim() : null;})()`);
  const has = (sel) => ev(`!!document.querySelector(${S(sel)})`);
  const count = (sel) => ev(`document.querySelectorAll(${S(sel)}).length`);
  const click = async (sel, ms = 500) => {
    await ev(`(function(){var e=document.querySelector(${S(sel)}); if(!e) throw new Error("no " + ${S(sel)}); e.click();})()`);
    await sleep(ms);
  };
  const load = async (address, scenario = "normal", ms = 1500) => {
    await fetch(`${base}__scenario?name=${scenario}`);
    await p.goto(base + address);
    await sleep(ms);
  };

  // 30a.2, 30a.4: the page, the band and its order.
  await load("alerts");
  ok((await text("[data-testid='alerts-total']")) === "", "no filter: no total");
  ok((await count("[data-testid='alerts-band'] .inc-row")) === 6, "the band: one row for each open incident");
  ok((await ev(`[...document.querySelectorAll(".inc-row .inc-sev")].map(x => x.textContent).join(",")`)) === "critical,critical,critical,critical,critical,warning", "the band: the level first");
  ok((await ev(`[...document.querySelectorAll(".inc-head [role=columnheader]")].map(x => x.textContent).join("|")`)) === "Severity|Alert (group)|State|Series in breach, or reason|Open since|Channels", "the band: the column titles");
  ok(/\(no labels\)/.test(await text("[data-testid='inc-kafka-lag-firing']")), "the key \"\" shows (no labels)");
  ok(await ev(`[...document.querySelectorAll("[data-testid^='alert-group-'][data-folder]")].map(x => x.dataset.folder).join(",") === "api,db,ingest,reports"`), "the groups in title order");
  ok((await count(".acard")) === 0, "the groups are closed at the load");

  // 30a.5: a filter, the URL and the empty state.
  await click("[data-testid='filter-state']", 300);
  await click("[data-testid='filter-state-menu'] [data-value='firing']", 300);
  ok((await ev("location.search")) === "?state=firing" && (await text("[data-testid='alerts-total']")) === "4 of 16 alerts", "State = Firing: 4 of 16 alerts and ?state=firing");
  ok(await has("[data-testid='filter-state-menu']"), "the menu stays open while the reader picks values");
  await ev(`document.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }))`);
  await load("alerts?q=zzz&state=firing");
  ok((await text("[data-testid='alerts-empty'] .empty__title")) === "No alert matches these 2 filters", "the empty state names the count of filters");
  ok(/Without State = Firing, 1 alert matches|Without Text = zzz, 4 alerts match/.test(await text("[data-testid='alerts-empty']")), "the hint names the filter of the fewest matches");

  // 30a.6, 30a.7: open a group, the cards, the chart hooks.
  await load("alerts?open=db", "normal", 2500);
  ok((await count("[data-testid='alert-group-db'] .acard")) === 4, "open=db opens the group of 4 alerts");
  const chart = await ev(`(function(){var e=document.querySelector("[data-testid='alert-card-disk-free-chart']"); return e && e.dataset.chart ? JSON.parse(e.dataset.chart) : null;})()`);
  ok(chart && chart.series.length === 5 && chart.series.filter((s) => s.width === 2).length >= 1, "the card chart draws 5 series, the series in breach with 2 px");
  ok(chart && chart.levels.length === 2 && chart.levels.every((l) => l.dashed), "one dashed line for each value of each level");
  ok((await text("[data-testid='alert-card-disk-free'] .acard__more")) === "+3 series", "+3 series under the chart");
  const group = await ev(`JSON.parse(document.querySelector("[data-testid='alert-group-db-chart']").dataset.chart)`);
  ok(group.mode === "count", "a group with an `outside` alert: the count chart");
  ok(/2 of 8 series in breach/.test(await text("[data-testid='alert-card-disk-free']")), "the series words");
  ok(/Back to normal\. Clears in 12 min\./.test(await text("[data-testid='alert-card-disk-free']")), "the line Back to normal");
  ok(/disabled for 5 h/.test(await text("[data-testid='alert-card-db-backup']")) && /no run: disabled/.test(await text("[data-testid='alert-card-db-backup']")), "a disabled card: facts and runs line");

  // 30a.17: the Silence toggle of a card.
  api.state.log.length = 0;
  await click("[data-testid='alert-card-disk-free-silence']", 1500);
  const post = api.state.log.find((r) => r.method === "POST" && r.path === "/api/silences");
  ok(Boolean(post), "Silence sends POST /api/silences");
  ok((await ev(`document.querySelector("[data-testid='alert-card-disk-free-silence']").getAttribute("aria-pressed")`)) === "true", "the toggle is on after the silence");
  await click("[data-testid='alert-card-disk-free-silence']", 1500);
  ok(api.state.log.some((r) => r.method === "DELETE" && r.path.startsWith("/api/silences/")), "Unsilence sends DELETE /api/silences/{id}");

  // 30a.7 rule 11: Disable and Enable.
  await click("[data-testid='alert-card-db-backup-control']", 1500);
  ok(api.state.enabled["db-backup"] === true && /Disable/.test(await text("[data-testid='alert-card-db-backup-control']")), "Enable sends the control route and the card draws again");
  await click("[data-testid='alert-card-db-backup-control']", 1500);

  // 30a.3, 30a.8: the workspace, the selector, the way back.
  await load("alerts#alert=disk-free", "normal", 2500);
  ok(await has("[data-testid='alert-workspace']") && (await text("[data-testid='alert-title-row'] h1")) === "Disk free under 15%", "#alert=<uid> opens the workspace, the h1 of the title row names it");
  const spans = await ev(`JSON.parse(document.querySelector("[data-testid='alert-strip']").dataset.spans)`);
  ok(spans.some((s) => s.kind === "firing") && spans.some((s) => s.kind === "ok"), "the strip has its segments in data-spans");
  ok((await ev(`JSON.parse(document.querySelector("[data-testid='alert-runs']").dataset.runs).length`)) > 10, "the lane of the runs has its bars in data-runs");
  ok(/Lowest now/i.test(await text(".ws-facts")), "the facts: Lowest now for below");
  await click("[data-testid='header-switcher']", 400);
  ok((await count("[data-testid='header-switcher-menu'] .menu__group")) === 4, "the selector menu: 4 groups");
  await ev(`(function(){var f=document.querySelector("[data-testid='sw-q']"); f.value="lag"; f.dispatchEvent(new Event("input"));})()`);
  await sleep(200);
  ok((await ev(`[...document.querySelectorAll("[data-testid='header-switcher-menu'] .menu__children .menu__item")].filter(x => x.offsetParent).length`)) === 2, "the search finds 2 alerts for lag");
  await ev(`document.activeElement.dispatchEvent(new KeyboardEvent("keydown",{key:"Escape",bubbles:true}))`);
  await sleep(200);
  await click("[data-testid='header-back']", 1200);
  ok(!(await has("[data-testid='alert-workspace']")) && (await count("[data-testid='alert-group-db'] .acard")) === 4, "the way back opens the group of the alert");

  // 30a.9, 30a.15: the tab Builder of a saved alert through the one interface of builder.js and workspace.js, and a save on the fake API.
  await load("alerts#alert=api-errors", "normal", 3000);
  ok((await count("[data-testid='alert-builder']")) === 1 && (await ev(`document.querySelector("[data-testid='alert-title']").value`)) === "API error rate", "the tab Builder mounts the builder with the stored document");
  await ev(`(function(){var e=document.querySelector("[data-testid='alert-title']"); e.focus(); e.value="API error rate, edited"; e.dispatchEvent(new Event("input",{bubbles:true})); e.dispatchEvent(new Event("change",{bubbles:true}));})()`);
  await sleep(1800);
  ok((await text(".ab-state-text")) === "Unsaved changes" && (await ev(`document.querySelector("[data-testid='alert-save']").getAttribute("aria-disabled")`)) === null, "a change of the title: Unsaved changes, and Save is active");
  await click("[data-testid='alert-save']", 1500);
  ok(api.state.saved["api-errors"] && api.state.saved["api-errors"].title === "API error rate, edited", "Save sends PUT /api/alerts/api-errors with If-Match and the new title");
  ok(/Saved as version 7\./.test(await text("#app-notices")) && (await text(".ab-state-text")) === "No changes", "the notice of the save, and No changes");
  await click("[data-testid='alert-dry-run']", 1500);
  ok((await count("[data-testid='alert-dry-run-result'] .ab-dry__chart [data-plot]")) === 1 && /host=ch-2/.test(await text("[data-testid='alert-dry-run-result'] .ab-dry__chart")),
    "the Dry run of a saved alert: the workspace draws the chart of query A in the result card (30a.14 rules 9 and 10)");
  // 30a.15, 10.8: "Discard and leave" removes the stored draft, and the builder stores nothing more when the workspace closes.
  const stored = () => ev(`(function(){try{return localStorage.getItem("hune.alert-draft.v1.api-errors")}catch(e){return "error"}})()`);
  await ev(`(function(){var e=document.querySelector("[data-testid='alert-title']"); e.focus(); e.value="A draft to drop"; e.dispatchEvent(new Event("input",{bubbles:true})); e.dispatchEvent(new Event("change",{bubbles:true}));})()`);
  await sleep(1200);
  ok((await stored()) !== null, "a change of the draft is stored in hune.alert-draft.v1.api-errors");
  await click("[data-testid='header-back']", 600);
  ok(/The changes are not saved\./.test(await text("[data-testid='alert-title-row']")), "the way back asks in the title row");
  await click("[data-testid='alert-title-row'] .btn--danger", 1200);
  ok(!(await has("[data-testid='alert-workspace']")) && (await stored()) === null, "Discard and leave: the alerts page, and no stored draft");

  // 30a.2 rule 3: an unknown uid.
  await load("alerts#alert=no-such-alert");
  ok(/This alert does not exist, or you cannot see it\./.test(await text("#app-notices")) && (await ev("location.hash")) === "", "an unknown uid gives the alerts page and the notice");

  // 30a.16: the tab History.
  await load("alerts#alert=api-errors&tab=history", "normal", 2500);
  ok(await has("[data-testid='alert-history']") && /Firing incident opened/.test(await text("[data-testid='alert-history']")), "the tab History lists the events");

  // 30a.18: the channels.
  await load("alerts#channels");
  ok(await has("[data-testid='channels-page']") && /billing-webhook/.test(await text(".chan-hidden")), "Settings > Channels lists the hidden names");
  ok(!/https?:|token|chat_id/i.test(await text("[data-testid='channels-page']")), "the channels page holds no URL and no secret");
  await load("alerts#channel=billing-webhook");
  ok((await ev("location.hash")) === "#channels" && /This channel does not exist/.test(await text("#app-notices")), "a hidden channel gives the channels page and the notice");

  // 30a.19: the scenarios.
  await load("alerts", "pgaway");
  ok(/the alert state database does not answer since/.test(await text("[data-testid='alerts-banner']")) && (await ev(`document.querySelector("[data-testid='alerts-banner']").getAttribute("role")`)) === "alert", "the state database away: the banner with role alert");
  await load("alerts", "readonly");
  ok(!(await has("[data-testid='alerts-new']")) && !(await has("[data-testid^='alert-group-'][data-testid$='-add']")), "a read-only deployment: no New alert and no Add alert");
  await load("alerts", "viewer");
  ok(/View only\./.test(await text(".viewer-note")) && !(await has("[data-testid='alerts-new']")), "a viewer: the note and no New alert");
  await fetch(`${base}__scenario?name=off`);
  api.state.log.length = 0;
  await load("alerts", "off");
  ok((await text("[data-testid='alerting-off']")) === "Alerting is off on this server.", "alerting off: the full page");
  ok(!api.state.log.some((r) => /^\/api\/(alerts|alert-values|channels|incidents|silences)/.test(r.path)), `alerting off: no request to a route of section 30 (${api.state.log.map((r) => r.path).join(" ")})`);

  // 9.1: hostile texts show as text.
  await load("alerts?open=api", "normal", 2500);
  ok((await count("img[src=x]")) === 0 && /Queue depth <b>x<\/b>/.test(await text("[data-testid='alert-group-api']")), "a hostile title shows as text");

  ok(p.problems.filter((x) => !/favicon|404 \(Not Found\)/.test(x)).length === 0, `no console error (${p.problems.join(" | ")})`);
} finally {
  await b.close();
  server.close();
}
console.log(fails ? `${fails} failed` : "all passed");
process.exit(fails);
