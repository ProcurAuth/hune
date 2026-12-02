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
  // Fill the rest and save.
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
  await ev(`(function(){const s=document.querySelector("[data-testid=alert-step-1-channels-input]"); s.value="ops-telegram"; s.dispatchEvent(new Event("change",{bubbles:true}));})()`);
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

  // 4. Read mode: the volume alert.
  await open("?case=volume");
  ok(!(await ev(`!!document.querySelector("[data-testid=alert-save]")`)) && (await text("[data-testid=alert-read-note]")).includes("Read-only file reports/nightly-export.alert.json"), "read mode: no Save, the note");
  ok((await ev(`${q("[data-testid=alert-dry-run]")}.getAttribute("data-tooltip")`)).startsWith("Dry run is not possible on a read-only file. Copy the JSON"), "the Dry run tooltip of a read-only file");
  ok((await reqs("validate")) === 0, "read mode sends no validate");
  await open("?case=readonly-deploy");
  ok((await ev(`${q("[data-testid=alert-dry-run]")}.getAttribute("data-tooltip")`)).endsWith("Check the alert on a Hune with a PostgreSQL primary store."), "the second tooltip with editing = false");

  // 5. Validation away.
  await open("?case=saved&validate=down");
  await fill("[data-testid=alert-every]", "4m", 1600);
  ok((await text(".ab-away")).startsWith("The server does not check the draft now."), "the line while the validate requests fail");
  console.log(fails ? `${fails} FAIL` : "all ok");
} finally { await b.close(); }
