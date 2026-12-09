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
  ok(!/https?:|bot_token|chat_id/i.test(await text("[data-testid='fixed-list']")), "the list of the channels holds no URL and no secret");
  await load("alerts#channel=billing-webhook");
  ok((await ev("location.hash")) === "#channels" && /This channel does not exist/.test(await text("#app-notices")), "a hidden channel gives the channels page and the notice");

  // 30a.18, 30a.18a: the section Bots, the page of a bot and the pickers, with the minimum spacings of 26.2 on (a second read of the list gives 503).
  let strictRuns = 0;
  const strict = async (address, scenario, ms = 1800) => {
    await fetch(`${base}__scenario?name=${scenario}&strict=1`);
    api.state.log.length = 0;
    // A new query text makes the browser load the page again, as a hash change alone does not.
    strictRuns += 1;
    await p.goto(base + address.replace("#", `?run=${strictRuns}#`));
    await sleep(ms);
  };
  const reads = (path) => api.state.log.filter((r) => r.path === path).length;
  await strict("alerts#channels", "bots");
  ok((await count("[data-testid^='bot-row-']")) === 2 && (await count("[data-testid='bots-list'] button")) === 0, "Settings: two bots, no test button in the list");
  ok(!/Add a channel|Access/.test(await text("[data-testid='channels-page']")) && (await reads("/api/channels/ops-bot/targets")) === 0, "Settings: no Add a channel and no read of the targets");
  await strict("alerts#channel=ops-bot", "bots");
  ok(/The bot is in 3 servers\. 15 of 20 channels can take a message\./.test(await text("[data-testid='bot-state']")) && (await reads("/api/channels/ops-bot/targets")) === 1, "the page of a bot: Ready and one read of the list");
  await click("[data-testid='bot-test']");
  ok((await has("[data-testid='bot-test-area']")) && (await reads("/api/channels/ops-bot/targets")) === 1, "Send a test opens the inline area with no second read");
  ok((await count("[data-testid='picker-server']")) === 3 && (await text("[data-testid='picker-count']")) === "12 of 15 usable", "the Discord picker: the rail and the count");
  await click("[data-testid='picker-reload']", 600);
  ok(/Wait \d+ s/.test(await text("[data-testid='picker-reload']")) && (await count("[data-testid='picker-option']")) > 0, "Reload within 5 s: the button says Wait and the list stays");
  await ev(`document.querySelector("[data-testid='picker-filter']").value = "#PAGER"; document.querySelector("[data-testid='picker-filter']").dispatchEvent(new Event("input"))`);
  await sleep(200);
  ok((await count("[data-testid='picker-option']")) === 1 && (await count("[data-testid='picker-category']")) === 1, "the filter cuts the list and the empty category leaves");
  await click("[data-testid='picker-option']");
  ok(/The test goes to: .*#pager/.test(await text("[data-testid='bot-test-will']")), "a pick shows the line of the test");
  await click("[data-testid='bot-test-send']", 900);
  ok(/^Delivered to .*#pager, \d+ s ago$/.test(await text("[data-testid='bot-test-result']")) && !(await has("[data-testid='bot-test-area']")), "the test gives the chip and closes the area");
  ok(api.state.tests.length === 1 && api.state.tests[0].body.to === "221", "the fake got one test with { to }");
  await click("[data-testid='bot-test']");
  await click("[data-testid='picker-option']");
  await click("[data-testid='bot-test-send']", 900);
  ok(/^Wait \d+ s before another test$/.test(await text("[data-testid='bot-test-result']")), "a second test within 10 s: Wait <n> s");
  await strict("alerts#channel=ops-chat", "bots");
  await click("[data-testid='bot-test']");
  ok((await count("[data-testid='picker-option']")) === 5 && (await text("[data-testid='picker-count']")) === "3 of 5 can post", "the Telegram picker: one list and the count");
  await click("[data-testid='picker-find']");
  await ev(`var i = document.querySelector("[data-testid='picker-find-input']"); i.value = "@shop_alerts"; i.dispatchEvent(new Event("input"))`);
  await click("[data-testid='picker-find-go']", 700);
  ok(/Shop alerts/.test(await text("[data-testid='picker-option']")), "the find puts the chat at the top");
  await strict("alerts#channel=ops-bot", "bots-readonly");
  ok((await ev(`document.querySelector("[data-testid='bot-test']").getAttribute("aria-disabled")`)) === "true" && /Choosing a destination needs alert\.channel\.write/.test(await text("[data-testid='bot-test-why']")), "no right: the test is off with its reason");
  ok((await reads("/api/channels/ops-bot/targets")) === 0, "no right: no read of the targets");
  for (const [variant, pattern] of [["token", /Discord refused the bot token \(401\)/], ["noserver", /The bot is in no server/], ["nochannel", /3 servers, no usable channel/], ["failed", /Hune cannot reach Discord/], ["toolarge", /too large/], ["busy", /Wait 7 s/]]) {
    await strict("alerts#channel=ops-bot", `bots-${variant}`);
    await click("[data-testid='bot-test']");
    ok(pattern.test(await text("[data-testid='picker-state']")) && (await has("[data-testid='picker-reload']")), `the picker state ${variant}`);
  }
  await strict("alerts#channel=ops-chat", "bots-unavail");
  await click("[data-testid='bot-test']");
  ok(/webhook/.test(await text("[data-testid='picker-state']")) && (await has("[data-testid='picker-find']")), "Telegram updates unavailable: the reason and the find");
  await strict("alerts#channels", "bots-none");
  ok(/No bot yet\./.test(await text("[data-testid='channels-bots']")) && (await has("[data-testid='bot-block']")), "no bot: the line and the block to copy");
  ok((await count("aside, dialog")) === 0, "no side panel and no dialog");
  await fetch(`${base}__scenario?name=normal`);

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

  await load("alerts", "normal", 1500);
  // 30a.12, 30a.12a to 30a.12c, 30a.15: destinations, the gone state, the reader and the test of a destination in the editor.
  // A new page for each scenario: the list of the channels is read once at the load of the page.
  let reload = 0;
  const editor = async (scenario, ms = 3500) => {
    delete api.state.saved["api-errors"];
    await load(`alerts?r=${++reload}`, scenario, 400);
    await load("alerts#alert=api-errors", scenario, ms);
  };
  const rows = () => ev(`[...document.querySelectorAll("[data-testid^='alert-item-']")].map(x => x.dataset.testid + ":" + (x.dataset.gone || "-")).join(",")`);
  await editor("bots", 3500);
  ok(/^alert-item-1-0:-,alert-item-1-1:false,alert-item-1-2:false/.test(await rows()), "the editor: two destinations with the state not gone: " + (await rows()));
  ok(!(await has("[data-testid='alert-gone-chip']")) || await ev(`document.querySelector("[data-testid='alert-gone-chip']").hidden`), "no destination gone: no chip in the toolbar");
  api.state.tests.length = 0;
  await click("[data-testid='alert-test-1-1']", 900);
  ok(api.state.tests.length === 1 && api.state.tests[0].channel === "ops-bot" && api.state.tests[0].body.to === "211" && api.state.tests[0].body.alert && api.state.tests[0].body.alert.uid === "api-errors", "a test of a destination sends { to, alert }: " + JSON.stringify(api.state.tests.map((t) => Object.keys(t.body))));
  ok(await has("[data-testid='alert-test-result']"), "the test gives a result chip");
  await editor("bots-gone", 3500);
  ok(/alert-item-1-1:true,alert-item-1-2:true/.test(await rows()), "two destinations that no list holds are gone: " + (await rows()));
  ok(/2 destinations gone/.test(await text("[data-testid='alert-gone-chip']")), "the toolbar chip counts them: " + (await text("[data-testid='alert-gone-chip']")));
  ok(/gone or the bot lost access/i.test(await text("[data-testid='alert-item-1-1']")), "a gone row says why: " + (await text("[data-testid='alert-item-1-1']")));
  await click("[data-testid='alert-gone-choose-1-1']", 600);
  ok(await has("[data-testid='alert-add-area-1']") && (await ev(`document.querySelector("[data-testid='alert-add-bot'][aria-checked=true]") !== null`)), "Choose another channel opens the area with the bot chosen");
  await p.screenshot(join(process.env.OUT || tmpdir(), "flow-gone.png"));
  await editor("bots-sendsgone", 3500);
  ok(/alert-item-1-1:true/.test(await rows()) && /alert-item-1-2:true/.test(await rows()), "a last send of the class destination_gone makes the row gone: " + (await rows()));
  api.state.log.length = 0;
  await editor("bots-readonly", 3000);
  ok(!api.state.log.some((r) => /\/targets/.test(r.path)), "a reader without alert.channel.write makes no request to the targets");
  ok(/alert-item-1-1:false/.test(await rows()), "the reader sees the destinations as they are saved: " + (await rows()));
  await click("[data-testid='alert-add-destination-1']", 400);
  ok((await text("[data-testid='alert-add-lock']")) === "Choosing a Discord or Telegram destination needs alert.channel.write.", "the exact reason line: " + (await text("[data-testid='alert-add-lock']")));
  ok((await ev(`[...document.querySelectorAll("[data-testid='alert-add-bot']")].every(x => x.getAttribute("aria-disabled") === "true")`)), "the bots are Locked");
  await editor("bots-locked", 3000);
  await click("[data-testid='alert-add-destination-1']", 400);
  ok(/fixed to/.test(await text("[data-testid='alert-add-area-1']")), "a bot that the file fixes shows as a fixed channel: " + (await text("[data-testid='alert-add-area-1']")).slice(0, 120));
  // 22.17: the Folder field of a new alert.
  await load("alerts#new", "normal", 2500);
  ok(await ev(`document.querySelector("[data-testid='alert-folder']").getAttribute("role") === "combobox"`), "a new alert: the Folder field is a combobox");
  await ev(`(function(){var e=document.querySelector("[data-testid='alert-folder']"); e.focus(); e.value="tra"; e.dispatchEvent(new Event("input",{bubbles:true}));})()`);
  await sleep(300);
  ok(!(await ev(`[...document.querySelectorAll("[data-testid='alert-folder-option']")].some(o => /create folder/i.test(o.textContent))`)), "the list has no Create folder row");

  ok(p.problems.filter((x) => !/favicon|404 \(Not Found\)|status of (502|503) .*\/api\/channels\//.test(x)).length === 0, `no console error (${p.problems.join(" | ")})`);
} finally {
  await b.close();
  server.close();
}
console.log(fails ? `${fails} failed` : "all passed");
process.exit(fails);
