// SPDX-License-Identifier: MIT OR Apache-2.0
// A draft of the browser checks of the tab Builder on the harness (fake API): B734, B739, B741, B742, B749 to B753, B758, B759, B761,
// B763 to B765 and B792 in short. The cases of 32.17 (lot L12) run on the real binary; this script runs the same steps on the harness.
// Use: node tests/alert-builder/serve.mjs 47311 &, then OUT=<a directory> TMP=<a directory> node tests/alert-builder/flow.mjs 47311.
import { Browser } from "../browser/lib/cdp.mjs";
import { mkdtempSync } from "node:fs";
const port = process.argv[2];
const OUT = `${process.env.OUT}/`;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const b = await Browser.launch({ profileDir: mkdtempSync(`${process.env.TMP}/prof-`), width: 1920, height: 1200 });
let fails = 0;
const ok = (c, what) => { if (!c) fails++; console.log(c ? "ok  " : "FAIL", what); };
try {
  let p;
  const open = async (q, w = 1920) => {
    p = await (await b.newContext()).newPage({ width: w, height: 1200 });
    await p.goto(`http://127.0.0.1:${port}/${q}`);
    await p.waitFor("window.harnessReady === true");
    await sleep(900);
  };
  const ev = (js) => p.eval(js);
  const S = JSON.stringify;
  const q = (sel) => `document.querySelector(${S(sel)})`;
  const click = async (sel, ms = 300) => { await ev(`${q(sel)}.click()`); await sleep(ms); };
  const fill = async (sel, v, ms = 500) => { await ev(`(function(){const e=${q(sel)}; e.focus(); e.value=${S(v)}; e.dispatchEvent(new Event("input",{bubbles:true})); e.dispatchEvent(new Event("change",{bubbles:true}));})()`); await sleep(ms); };
  const text = (sel) => ev(`(${q(sel)}||{}).textContent`);
  const reqs = (name) => ev(`window.requests.filter(r => r.name === ${S(name)}).length`);

  // The steps that make a new alert valid (A with a source, B and C, a unit, the groups, a step with a fixed channel).
  const fillRest = async () => {
  await ev(`(function(){const s=document.querySelector("[data-testid=alert-query-A] .qbar select"); s.value="logs"; s.dispatchEvent(new Event("change",{bubbles:true}));})()`);
  await sleep(200);
  await click("[data-testid=alert-query-A] .seg__item:nth-child(2)");
  await ev(`(function(){const t=document.querySelector("[data-testid=alert-query-A] textarea"); t.value="SELECT 1"; t.dispatchEvent(new Event("input",{bubbles:true}));})()`);
  await fill("[data-testid=alert-query-0-range]", "now-10m", 50);
  await fill("[data-testid=alert-query-0-max]", "60", 50);
  await ev(`(function(){const s=document.querySelector("[data-testid=alert-expression-B-function]"); s.value="last"; s.dispatchEvent(new Event("change",{bubbles:true}));})()`);
  await click("[data-testid=alert-expression-B-mode] .seg__item");
  await ev(`(function(){const s=document.querySelector("[data-testid=alert-level-C-1-severity]"); s.value="warning"; s.dispatchEvent(new Event("change",{bubbles:true}));})()`);
  await ev(`(function(){const s=document.querySelector("[data-testid=alert-level-C-1-op]"); s.value="above"; s.dispatchEvent(new Event("change",{bubbles:true}));})()`);
  await sleep(300);
  await fill("[data-testid=alert-level-C-1-v0]", "20", 50);
  await fill("[data-testid=alert-unit]", "percent", 50);
  await fill("[data-testid=alert-every]", "1m", 50);
  await click("[data-testid=alert-group-evaluation] .seg__item");
  await click("[data-testid=alert-group-evaluation] .ab-none:nth-child(2) .seg__item");
  await ev(`(function(){for (const id of ["alert-if-no-data","alert-if-error"]) {const s=document.querySelector("[data-testid="+id+"]"); s.value="error"; s.dispatchEvent(new Event("change",{bubbles:true}));}})()`);
  await click("[data-testid=alert-enabled] .seg__item");
  await fill("[data-testid=alert-step-1-after]", "0m", 50);
  await click("[data-testid=alert-add-destination-1]");
  await click("[data-testid=alert-add-channel][data-name=ops-telegram]");
  };

  // 1. A new alert in a folder: Required words, live validation 1 s after a change, add expressions, F8, save.
  await open("?case=new-folder");
  ok((await text("[data-testid=alert-problems]")).includes("required"), "a new alert shows the Required count: " + (await text("[data-testid=alert-problems]")));
  ok((await text("[data-testid=alert-query-A]")).includes("Required: a source, Table or Time series"), "the card of A has its Required line");
  const before = await reqs("validate");
  await fill("[data-testid=alert-title]", "Disk free under 15%", 100);
  await sleep(500);
  ok((await reqs("validate")) === before, "no validate before 1 s");
  await sleep(1200);
  ok((await reqs("validate")) === before + 1, "one validate 1 s after the last change");
  ok((await ev(`${q("[data-testid=alert-uid]")}.value`)) === "disk-free-under-15", "the uid follows the title");
  await click("[data-testid=alert-add-reduce]");
  ok(await ev(`document.activeElement.dataset.testid === "alert-expression-B-kind"`), "the focus goes to the kind select of the new expression");
  ok((await ev(`${q("[data-testid=alert-expression-B-input]")}.value`)) === "A", "Reduce takes the last ref as input");
  await click("[data-testid=alert-add-threshold]");
  ok((await ev(`${q("[data-testid=alert-add-threshold]")}.getAttribute("aria-disabled")`)) === "true", "Threshold is not active when a Threshold exists");
  ok((await ev(`${q("[data-testid=alert-expression-C-input]")}.value`)) === "B", "the Threshold takes B");
  await click("[data-testid=alert-expression-C-condition]");
  await sleep(1300);
  const json = await ev(`window.builder && 1`);
  // F8 goes to the first problem in the order of the page.
  await ev(`document.dispatchEvent(new KeyboardEvent("keydown", { key: "F8", bubbles: true }))`);
  await sleep(200);
  ok(await ev(`document.activeElement.closest("[data-testid=alert-query-A]") !== null`), "F8 goes first to the card of query A");
  await fillRest();
  await sleep(1600);
  const count = await text("[data-testid=alert-problems]");
  ok(await ev(`${q("[data-testid=alert-problems]")}.hidden`), "no problem left: " + count);
  ok((await ev(`${q("[data-testid=alert-save]")}.getAttribute("aria-disabled")`)) === null, "Save is active");
  await p.screenshot(OUT + "flow-new-filled.png");
  await ev(`document.dispatchEvent(new KeyboardEvent("keydown", { key: "s", ctrlKey: true, bubbles: true }))`);
  await sleep(800);
  const created = await ev(`window.requests.find(r => r.name === "create")`);
  ok(created && created.body.folder === "api" && created.body.message === "", "Ctrl+S sends the create with the folder and the message \"\"");
  ok((await ev(`location.hash`)) === "#alert=disk-free-under-15", "the address becomes #alert=<uid>");
  ok((await ev(`[...document.querySelectorAll("#app-notices .notice__text")].map(n => n.textContent).join("|")`)).includes("Saved as version 1."), "the notice Saved as version 1.");
  ok((await ev(`(function(){try{return localStorage.getItem("hune.alert-draft.v1.new")}catch(e){return "x"}})()`)) === null, "the new draft is removed");

  // 2. A saved alert: the draft key, versions, compare, the JSON view, a conflict.
  await open("?case=saved&conflict=1");
  await fill("[data-testid=alert-every]", "2m", 900);
  ok((await text(".ab-state-text")) === "Unsaved changes", "the state says Unsaved changes");
  ok((await ev(`localStorage.getItem("hune.alert-draft.v1.api-errors") !== null`)), "the draft is in hune.alert-draft.v1.api-errors");
  await click("[data-testid=alert-versions]", 500);
  ok(await ev(`!!document.querySelector("[data-testid=alert-versions-menu]") && !document.querySelector("dialog")`), "the versions menu is a popover");
  await p.screenshot(OUT + "flow-versions.png");
  await ev(`document.querySelector("[data-testid=alert-versions-menu] [data-version='5'] button").click()`);
  await sleep(600);
  ok((await text("[data-testid=alert-compare]")).includes("Changes from version 5 to the draft"), "Compare shows the diff from version 5 to the draft");
  ok((await text("[data-testid=alert-versions]")).includes("Compare: v5 and the draft"), "the versions button says what it compares");
  await p.screenshot(OUT + "flow-compare.png");
  await ev(`[...document.querySelectorAll("[data-testid=alert-compare] button")].find(b => b.textContent.includes("Back to the builder")).click()`);
  await sleep(300);
  await click("[data-testid=alert-json-switch]", 300);
  await ev(`(function(){const t=document.querySelector("[data-testid=alert-json]"); t.value=t.value.replace('"every": "2m"', '"every": "3m"'); t.dispatchEvent(new Event("input",{bubbles:true}));})()`);
  await sleep(500);
  ok((await ev(`${q("[data-testid=alert-every]")}.value`)) === "3m", "a valid JSON object applies at once to the options pane");
  await ev(`(function(){const t=document.querySelector("[data-testid=alert-json]"); t.value=t.value.replace('"every"', '"every" "'); t.dispatchEvent(new Event("input",{bubbles:true}));})()`);
  await sleep(200);
  await click("[data-testid=alert-json-switch]", 300);
  ok((await text(".ab-switch-error")).startsWith("Fix the JSON first: line "), "the way back needs a valid JSON object: " + (await text(".ab-switch-error")));
  await ev(`(function(){const t=document.querySelector("[data-testid=alert-json]"); t.value=t.value.replace('"every" "', '"every"'); t.dispatchEvent(new Event("input",{bubbles:true}));})()`);
  await sleep(200);
  await click("[data-testid=alert-json-switch]", 400);
  ok(await ev(`!!document.querySelector("[data-testid=alert-query-A]")`), "the builder again");
  await sleep(1300);
  await click("[data-testid=alert-save]", 900);
  ok((await text("[data-testid=alert-conflict]")).includes("The alert changed after you opened it."), "a 409 shows the conflict screen in the left column");
  await p.screenshot(OUT + "flow-conflict.png");
  await ev(`document.querySelector("[data-testid=conflict-overwrite]").click()`);
  await sleep(300);
  await ev(`[...document.querySelectorAll(".ab-ask button")].find(b => b.textContent === "Overwrite with mine").click()`);
  await sleep(800);
  const saves = await ev(`window.requests.filter(r => r.name === "save").map(r => r.body.etag)`);
  ok(saves.length === 2 && saves[1] === "d".repeat(64), "Overwrite with mine sends the PUT with the current etag");
  ok((await text(".ab-state-text")) === "No changes", "after the save: No changes");

  // 3. The switch Enabled of a saved alert keeps the changes of the draft and takes the new etag (30a.15).
  await open("?case=saved");
  await fill("[data-testid=alert-every]", "5m", 600);
  await ev(`document.querySelector("[data-testid=alert-enabled]").click()`);
  await sleep(500);
  ok((await ev(`${q("[data-testid=alert-every]")}.value`)) === "5m", "the control keeps the other changes");
  await sleep(1200);
  await click("[data-testid=alert-save]", 600);
  const last = await ev(`window.requests.filter(r => r.name === "save").at(-1)`);
  ok(last && last.body.etag === "k".repeat(64) && last.body.body.document.enabled === false && last.body.body.document.every === "5m", "the next save sends the new etag and keeps enabled");

  // 3b. Run query (30a.14, 30.12a): the button in the header of each SQL area, the result card, and no other route.
  await open("?case=saved&realchart=1");
  const runBtn = (ref) => `[data-testid=alert-query-${ref}] [data-testid=alert-run-query]`;
  ok((await ev(`document.querySelectorAll("[data-testid=alert-run-query]").length`)) === 2, "one Run query button for each query card");
  ok((await text(runBtn("A"))) === "Run query", "the button has the label Run query");
  ok(await ev(`${q(runBtn("A"))}.previousElementSibling === ${q("[data-testid=alert-query-A] [data-testid=sql-format]")}`), "the button comes after Format in the header of the SQL area");
  await click(runBtn("A"), 700);
  ok((await text("[data-testid=run-strip]")).includes("42 rows") && (await text("[data-testid=run-strip]")).includes("source logs"), "the strip says 42 rows and the source: " + (await text("[data-testid=run-strip]")));
  ok((await ev(`document.querySelectorAll("[data-testid=run-table] tbody tr").length`)) === 42, "the table has 42 rows");
  ok((await text("[data-testid=run-rows-note]")) === "All 42 rows shown.", "all rows shown");
  ok((await text("[data-testid=run-limits]")).includes("100,000 rows, 1 minute"), "the limits note");
  const rq = await ev(`window.requests.filter(r => r.name === "run-query")`);
  ok(rq.length === 1 && rq[0].body.uid === "api-errors" && !("folder" in rq[0].body) && rq[0].body.query.ref === "A" && !("document" in rq[0].body), "one run-query request with the uid and the query A only");
  ok((await reqs("dry-run")) === 0 && (await reqs("create")) === 0 && (await reqs("save")) === 0, "Run query calls no dry-run, no create and no save");
  await p.screenshot(OUT + "run-table.png");
  await click("[data-testid=run-tab-chart]", 600);
  ok(await ev(`!!document.querySelector("[data-testid=run-chart] .achart svg, [data-testid=run-chart] .achart canvas")`), "the tab Chart draws a chart");
  await p.screenshot(OUT + "run-chart.png");
  await ev(`(function(){const t=document.querySelector("[data-testid=alert-query-A] [data-testid=sql-input]"); t.focus(); t.value="SELECT max(lagg_s) FROM t"; t.dispatchEvent(new Event("input",{bubbles:true}));})()`);
  await click(runBtn("A"), 700);
  ok((await text("[data-testid=run-refusal]")).includes("Unknown expression identifier `lagg_s`"), "a refusal shows the text of the source");
  ok(!(await ev(`!!document.querySelector("[data-testid=run-table]")`)), "a refusal has no table");
  const lastRun = await ev(`window.requests.filter(r => r.name === "run-query").at(-1)`);
  ok(lastRun.body.query.sql.join("\n").includes("lagg_s"), "the request holds the draft text, not the saved text");
  await p.screenshot(OUT + "run-refusal.png");
  await ev(`(function(){const t=document.querySelector("[data-testid=alert-query-A] [data-testid=sql-input]"); t.focus(); t.value="SELECT many_rows"; t.dispatchEvent(new Event("input",{bubbles:true}));})()`);
  await click(runBtn("A"), 700);
  ok((await text("[data-testid=run-rows-note]")) === "Showing 50 of 4,812 rows", "Showing 50 of 4,812 rows");
  ok((await ev(`document.querySelectorAll("[data-testid=run-table] tbody tr").length`)) === 50, "50 rows drawn");
  ok((await text("[data-testid=run-strip]")).includes("4,812 rows"), "the strip has the thousands separator");
  await open("?case=saved&runq=403");
  await click(runBtn("A"), 600);
  ok((await text("[data-testid=run-error]")).startsWith("Refused: you have no source.query on logs (query A)."), "a 403 shows the usual error callout");
  await open("?case=saved&runq=422");
  await click(runBtn("A"), 600);
  ok((await text("[data-testid=run-error]")).startsWith("Refused: the server found 1 problem in query A."), "a 422 shows the count");
  ok((await text("[data-testid=alert-query-A]")).includes("the query text is not valid") && (await text("[data-testid=alert-query-A]")).includes("/queries/0/sql/0"), "a 422 shows its problem in the card of the query");
  await open("?case=saved&rundelay=1500&realchart=1");
  await click(runBtn("A"), 200);
  ok((await ev(`${q(runBtn("A"))}.getAttribute("aria-busy")`)) === "true" && (await ev(`${q(runBtn("A"))}.getAttribute("aria-disabled")`)) === "true", "while the query runs the button is busy and off");
  await p.screenshot(OUT + "run-running.png");
  await sleep(1600);
  await click(runBtn("A"), 100);
  await sleep(300);
  await open("?case=nosource");
  ok((await ev(`${q(runBtn("A"))}.getAttribute("aria-disabled")`)) === "true" && (await ev(`${q(runBtn("A"))}.getAttribute("data-tooltip")`)) === "Run query needs source.query on logs", "a query without source.query: the button is not active, the tooltip says what is missing");
  await click(runBtn("A"), 300);
  ok((await reqs("run-query")) === 0, "a click on a button that is not active sends nothing");
  await p.screenshot(OUT + "run-nosource.png");
  await open("?case=viewer");
  ok((await ev(`document.querySelectorAll("[data-testid=alert-run-query]").length`)) === 0, "a reader has no Run query button");
  await p.screenshot(OUT + "run-viewer.png");
  await open("?case=new-folder");
  await click(runBtn("A"), 600);
  const fq = await ev(`window.requests.filter(r => r.name === "run-query")`);
  ok(fq.length === 1 && fq[0].body.folder === "api" && !("uid" in fq[0].body), "a new alert sends the folder and no uid");

  // 4. Read mode: the volume alert.
  await open("?case=volume");
  ok(!(await ev(`!!document.querySelector("[data-testid=alert-save], [data-testid=alert-dry-run], [data-testid=alert-read-note]")`)), "read mode: no Save, no Dry run, no note");
  ok((await reqs("validate")) === 0, "read mode sends no validate");
  await open("?case=readonly-deploy");
  ok(!(await ev(`!!document.querySelector("[data-testid=alert-dry-run]")`)), "a store that cannot be edited draws no Dry run button");

  // 5. Validation away.
  await open("?case=saved&validate=down");
  await fill("[data-testid=alert-every]", "4m", 1600);
  ok((await text(".ab-away")).startsWith("The server does not check the draft now."), "the line while the validate requests fail");

  // 6. Lot 7 (0.11.0): destinations, the Message section and the Folder field (30a.12, 30a.12a to 30a.12c, 30a.13, 30a.15).
  await open("?case=saved");
  const dests = async (n) => ev(`[...document.querySelectorAll("[data-testid^=alert-item-${n}-]")].map(x => x.dataset.testid)`);
  ok((await dests(1)).length === 1, "step 1 has one fixed chip");
  await click("[data-testid=alert-add-destination-1]", 400);
  ok(await ev(`!!document.querySelector("[data-testid=alert-add-area-1]") && !document.querySelector("dialog, [role=dialog]")`), "Add a destination opens an inline area, not a dialog");
  await click("[data-testid=alert-add-bot]", 700);
  ok(await ev(`!!document.querySelector("[data-testid=alert-add-area-1] [data-testid=picker]")`), "a bot shows the picker of lot 6");
  await click("[data-testid=alert-add-area-1] [data-testid=picker-option]", 300);
  ok((await text("[data-testid=alert-add-will]")).startsWith("Will add: "), "a pick gives the line Will add: " + (await text("[data-testid=alert-add-will]")));
  await click("[data-testid=alert-add-use]", 1800);
  ok((await dests(1)).length === 2, "Use this channel adds one row");
  const row = await ev(`document.querySelector("[data-testid=alert-item-1-1]").textContent`);
  ok(row.includes("incidents") && row.includes("Ops bot"), "the row shows the place and the bot: " + row);
  const vlast = await ev(`window.requests.filter(r => r.name === "validate").pop().body.document`);
  ok(vlast.format_version === 2 && vlast.notify[0].channels[1].channel === "ops-bot" && vlast.notify[0].channels[1].to === "211" && typeof vlast.notify[0].channels[1].label === "string", "the validate carries format_version 2 and the item {channel,to,label}");
  await click("[data-testid=alert-test-1-1]", 700);
  const t1 = await ev(`window.requests.filter(r => r.name === "test").pop()`);
  ok(t1 && t1.body.name === "ops-bot" && t1.body.body.to === "211" && t1.body.body.alert && t1.body.body.alert.uid === "api-errors", "a destination test sends { to, alert } to the bot");
  ok((await text("[data-testid=alert-test-result]")).length > 0, "the test gives a result chip: " + (await text("[data-testid=alert-test-result]")));
  await click("[data-testid=alert-test-1-0]", 700);
  const t0 = await ev(`window.requests.filter(r => r.name === "test").pop()`);
  ok(t0 && t0.body.name === "ops-telegram" && JSON.stringify(t0.body.body) === "{}", "a fixed chip test sends {}");
  await p.screenshot(OUT + "flow-destinations.png");
  await click("[data-testid=alert-step-1-channels-1-remove]", 1600);
  const vback = await ev(`window.requests.filter(r => r.name === "validate").pop().body.document`);
  ok(vback.format_version === 1, "the last destination removed: format_version is 1 again");

  // The Message section: counters, the closed list, the preview, the same refusal as the server.
  await open("?case=saved");
  ok(await ev(`!!document.querySelector("[data-testid=alert-message-section]")`), "the Message section is on the page");
  ok((await text("[data-testid=alert-message-count]")).replace(/\s/g, "") === "0/500", "the counter of Message: 0 / 500");
  await fill("[data-testid=alert-message]", "Check {{title}} now ({{level}})", 300);
  ok((await text("[data-testid=alert-message-text]")).includes("Check API error rate while the API answers now ("), "the preview shows the message with the title: " + (await text("[data-testid=alert-message-text]")).slice(0, 80));
  await fill("[data-testid=alert-message]", "x".repeat(501), 1500);
  ok((await ev(`${q("[data-testid=alert-save]")}.getAttribute("aria-disabled")`)) === "true", "501 characters: Save is not active");
  ok((await text("[data-testid=alert-problems]")).length > 0 && !(await ev(`${q("[data-testid=alert-problems]")}.hidden`)), "501 characters: the problem line shows");
  await fill("[data-testid=alert-message]", "Hello {{nope}}", 1500);
  ok(/unknown|nope/i.test(await ev(`document.querySelector("[data-testid=alert-message]").closest(".field, .msg").textContent`)), "an unknown variable shows at the field");
  await fill("[data-testid=alert-message]", "", 1500);
  await fill("[data-testid=alert-series-line]", "{{key}}: {{value}} {{unit}}", 400);
  ok((await text("[data-testid=alert-message-text]")).includes(": "), "the preview uses the sample series: " + (await text("[data-testid=alert-message-text]")).slice(-60));
  await p.screenshot(OUT + "flow-message.png");
  // The preview and the label chips follow the last Dry run (30a.12b).
  await click("[data-testid=alert-dry-run]", 900);
  ok((await text("[data-testid=alert-message-from]")).startsWith("With the values of the last Dry run"), "after a Dry run the preview says so: " + (await text("[data-testid=alert-message-from]")));
  ok((await ev(`!!document.querySelector("[data-testid='alert-var-label.host']")`)), "after a Dry run the label chips come from the result");

  // The Folder field: free text, a new folder made at the save with POST /api/folders, then the alert.
  await open("?case=new");
  ok(await ev(`!!document.querySelector("[data-testid=alert-folder]") && document.querySelector("[data-testid=alert-folder]").getAttribute("role") === "combobox"`), "the Folder field is a combobox");
  await click("[data-testid=alert-folder]", 200);
  await fill("[data-testid=alert-folder]", "Api", 200);
  await ev(`document.querySelector("[data-testid=alert-folder]").dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }))`);
  await sleep(400);
  ok((await text("[data-testid=alert-folder-chip]")).includes("api") && !(await text("[data-testid=alert-folder-chip]")).includes("New"), "Enter on a name that matches a folder picks it and keeps the chip: " + (await text("[data-testid=alert-folder-chip]")));
  await click("[data-testid=alert-folder-clear]", 200);
  ok(!(await ev(`[...document.querySelectorAll("[data-testid=alert-folder-option]")].some(o => /create folder/i.test(o.textContent))`)), "no Create folder row");
  await fill("[data-testid=alert-folder]", "Payments team", 200);
  await ev(`document.querySelector("[data-testid=alert-folder]").dispatchEvent(new Event("blur"))`);
  await sleep(300);
  ok((await text("[data-testid=alert-folder-chip]")).includes("payments-team") && (await text("[data-testid=alert-folder-chip]")).includes("New"), "a new name gives a chip with the id and the badge New: " + (await text("[data-testid=alert-folder-chip]")));
  await fill("[data-testid=alert-title]", "Disk free under 15%", 100);
  await click("[data-testid=alert-add-reduce]");
  await click("[data-testid=alert-add-threshold]");
  await click("[data-testid=alert-expression-C-condition]");
  await fillRest();
  await sleep(1600);
  await p.screenshot(OUT + "flow-folder-new.png");
  await ev(`document.dispatchEvent(new KeyboardEvent("keydown", { key: "s", ctrlKey: true, bubbles: true }))`);
  await sleep(1200);
  const mk = await ev(`window.requests.filter(r => r.name === "make-folder" || r.name === "create").map(r => r.name + ":" + JSON.stringify(r.name === "create" ? r.body.folder : r.body))`);
  ok(mk.length === 2 && mk[0] === 'make-folder:{"id":"payments-team","title":"Payments team"}' && mk[1] === 'create:"payments-team"', "the save makes the folder first, then the alert: " + mk.join(" | "));
  await open("?case=new&folder=403");
  await fill("[data-testid=alert-folder]", "Locked place", 200);
  await ev(`document.querySelector("[data-testid=alert-folder]").dispatchEvent(new Event("blur"))`);
  await sleep(300);
  await fill("[data-testid=alert-title]", "Another one", 100);
  await click("[data-testid=alert-add-reduce]");
  await click("[data-testid=alert-add-threshold]");
  await click("[data-testid=alert-expression-C-condition]");
  await fillRest();
  await sleep(1600);
  await ev(`document.dispatchEvent(new KeyboardEvent("keydown", { key: "s", ctrlKey: true, bubbles: true }))`);
  await sleep(1000);
  ok((await reqs("create")) === 0, "a folder refused with 403: no alert create");
  ok((await ev(`document.body.textContent`)).includes("Creating a folder needs dashboard.write."), "the 403 text: Creating a folder needs dashboard.write.");

  console.log(fails ? `${fails} FAIL` : "all ok");
} finally { await b.close(); }
