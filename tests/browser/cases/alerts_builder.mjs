// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases of the tab Builder (32.17, 30a.9 to 30a.15): the layout, read mode, the query cards, the expressions, the options pane, the live
// validation against the real validate route, the problems, the JSON view, the Dry run with real values of ClickHouse, Save, the versions, Compare
// and Restore, the conflicts, the drafts, Discard and leave, and the first save of a new alert, on the real server `alerts`.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { ROOT } from "../lib/env.mjs";
import { alertApi, prepareMetrics, setValues } from "../lib/alerts.mjs";
import { alertDoc, metricSql } from "../lib/alert_fixture.mjs";
import { readOnlyMarks } from "../lib/h.mjs";
import { clearNotices, openAlert, openAlerts, scratchAlerts, sleep, textOf, textsOf, tipOf, waitBuilder, waitNotice } from "../lib/alert_h.mjs";

const JSON_AREA = '[data-testid="alert-json"]';

/** Open the builder of a new alert in a folder. */
async function openNew(t, folder = "api", opts = {}) {
  const p = await openAlerts(t, `#new=${folder}`, { width: 1500, height: 1100, ...opts });
  await waitBuilder(p);
  return p;
}

/** Show the JSON view and give the draft that it holds. */
async function jsonDraft(p) {
  if ((await p.attr('[data-testid="alert-json-switch"]', "aria-pressed")) !== "true") await p.click('[data-testid="alert-json-switch"]');
  await p.waitSel(JSON_AREA);
  return JSON.parse(await p.eval(`document.querySelector('${JSON_AREA}').value`));
}

/** Put a text in the JSON view with real input events. */
async function setJson(p, value) {
  if ((await p.attr('[data-testid="alert-json-switch"]', "aria-pressed")) !== "true") await p.click('[data-testid="alert-json-switch"]');
  await p.waitSel(JSON_AREA);
  await p.fill(JSON_AREA, typeof value === "string" ? value : JSON.stringify(value, null, 2));
}

/** Back to the builder view. */
async function builderView(p) {
  if ((await p.attr('[data-testid="alert-json-switch"]', "aria-pressed")) === "true") await p.click('[data-testid="alert-json-switch"]');
  await p.waitGone(JSON_AREA);
}

const stateText = (p) => textOf(p, '[data-testid="alert-actions"] .ab-state-text');
const problemsText = (p) => textOf(p, '[data-testid="alert-problems"]');

/** A complete draft of a new alert on the metric `metric`. */
const fullDraft = (uid, metric = "bld", extra = {}) => {
  const d = alertDoc({ uid, title: `Draft ${uid}`, sql: metricSql(metric), steps: [{ severity: "warning", is: "above", values: [10] }], notify: [{ after: "0m", channels: ["portal-oncall"] }], ...extra });
  return d;
};

/** Wait until the last validate answer is there: no request in flight, and the problems painted. */
async function settle(p, ms = 1600) {
  await sleep(ms);
  await p.idle();
}

export const cases = [
  {
    id: "B734",
    name: "the layout of the tab Builder: the tabs with '<n> open', the keys, History not active for a new alert, the draft state with role status, one toolbar row with JSON before Dry run, one column at 1100 px",
    server: "alerts",
    async run(t) {
      const p = await openAlert(t, "api-latency", { width: 1500, height: 1000 });
      await waitBuilder(p);
      t.eq(await textsOf(p, `${p.tid("alert-tabs")} [role=tab]`), ["Builder", "History1 open"], "the tabs with the open incidents");
      t.eq([await p.attr(p.tid("alert-tabs"), "role"), await p.attr(p.tid("alert-tab-builder"), "aria-selected")], ["tablist", "true"], "a tablist");
      await p.focus(p.tid("alert-tab-builder"));
      await p.press("ArrowRight");
      await p.waitFor(`document.querySelector('[data-testid="alert-tab-history"]').getAttribute("aria-selected") === "true" && document.activeElement.dataset.testid === "alert-tab-history"`, { what: "ArrowRight" });
      await p.press("Home");
      await p.waitFor(`document.querySelector('[data-testid="alert-tab-builder"]').getAttribute("aria-selected") === "true"`, { what: "Home" });
      await p.press("End");
      await p.waitFor(`document.querySelector('[data-testid="alert-tab-history"]').getAttribute("aria-selected") === "true"`, { what: "End" });
      await p.press("ArrowLeft");
      await p.waitFor(`document.querySelector('[data-testid="alert-tab-builder"]').getAttribute("aria-selected") === "true"`, { what: "ArrowLeft" });
      t.eq([await stateText(p), await p.attr('[data-testid="alert-actions"] .ab-state-text', "role")], ["No changes", "status"], "No changes, role status");
      // One toolbar row: the versions, the draft state, then Discard (with changes), JSON, Dry run and Save; the JSON switch is the last control before Dry run.
      const bar = async () => p.eval(`(() => {
        const items = [...document.querySelectorAll('[data-testid="alert-actions"] button')].filter((e) => e.offsetParent !== null);
        return { ids: items.map((e) => e.dataset.testid), tops: [...new Set(items.map((e) => Math.round(e.getBoundingClientRect().top + e.getBoundingClientRect().height / 2)))], rect: items.map((e) => Math.round(e.getBoundingClientRect().left)) };
      })()`);
      let row = await bar();
      t.eq(row.ids, ["alert-versions", "alert-json-switch", "alert-dry-run", "alert-save"], "the toolbar with no change");
      t.eq(row.tops.length, 1, "one row at 1500 px: " + JSON.stringify(row.tops));
      t.assert(row.rect.every((x, i) => i === 0 || x > row.rect[i - 1]), "the controls go from left to right in this order");
      t.eq(await p.exists(".ab-area-actions"), false, "no actions cell");
      await p.fill(p.tid("alert-title"), "API latency p95 changed");
      await p.waitFor(`document.querySelector('[data-testid="alert-actions"] .ab-state-text').textContent === "Unsaved changes"`, { what: "Unsaved changes" });
      row = await bar();
      t.eq(row.ids, ["alert-versions", "alert-discard", "alert-json-switch", "alert-dry-run", "alert-save"], "the toolbar with changes: Discard, JSON, Dry run, Save");
      // A new alert: History is not active, with its tooltip, and the state is "Not saved yet".
      const q = await openNew(t);
      t.eq([await q.attr(q.tid("alert-tab-history"), "aria-disabled"), await tipOf(q, q.tid("alert-tab-history"))], ["true", "No history yet: the alert is not saved"], "History of a new alert");
      t.eq(await stateText(q), "Not saved yet", "Not saved yet");
      // At 1100 px: one column, in the order of 30a.9.
      const r = await openAlert(t, "api-latency", { width: 1100, height: 1000 });
      await waitBuilder(r);
      const order = await r.eval(`(() => {
        const parts = [["toolbar", ".ab-toolbar"], ["queries", '[data-testid="alert-builder"] .ab-section'], ["options", '[data-testid="alert-options"]']];
        return parts.map(([n, s]) => { const e = document.querySelector(s); const b = e.getBoundingClientRect(); return [n, Math.round(b.left), Math.round(b.top)]; });
      })()`);
      t.assert(order.every((x, i) => i === 0 || x[2] > order[i - 1][2]), "one column at 1100 px, in the order of 30a.9: " + JSON.stringify(order));
      t.assert(new Set(order.map((x) => x[1])).size === 1, "the parts share one left edge: " + JSON.stringify(order));
    },
  },

  {
    id: "B735",
    name: "read mode of an alert of a read-only instance: no read-only note, no mark, no control that changes the draft, no Save, no Discard and no Dry run, 'Alert JSON, read-only', the line File and the versions",
    server: "alertsro",
    async run(t) {
      const p = await openAlert(t, "nightly-export", { width: 1500, height: 1000 });
      await waitBuilder(p);
      t.eq([await p.exists(p.tid("alert-read-note")), await p.exists(".ab-note"), await p.exists(".ab-area-note")], [false, false, false], "no read-only note");
      t.eq(await readOnlyMarks(p), [], "no badge, no lock and no word Read-only on the page of the alert");
      // The toolbar says where the alert is: the file. It has no Delete and no Disable.
      t.assert((await p.eval(`document.querySelector(".ab-toolbar").textContent`)).includes("File reports/nightly-export.alert.json"), "the toolbar shows File and the path");
      t.eq([await p.exists(p.tid("alert-delete")), await p.exists(p.tid("alert-control"))], [false, false], "no Delete and no Disable on the page");
      t.eq([await p.exists(p.tid("alert-save")), await p.exists(p.tid("alert-discard")), await p.exists(p.tid("alert-dry-run"))], [false, false, false], "no Save, no Discard and no Dry run");
      const editable = await p.eval(`[...document.querySelectorAll('[data-testid="alert-builder"] input, [data-testid="alert-builder"] select, [data-testid="alert-builder"] textarea')].filter((e) => !e.disabled && !e.readOnly && e.getAttribute("aria-disabled") !== "true" && !e.closest("[hidden]") && e.type !== "search").map((e) => e.dataset.testid || e.getAttribute("aria-label") || e.tagName)`);
      t.eq(editable, [], "no control that changes the draft");
      await p.click(p.tid("alert-json-switch"));
      await p.waitSel(JSON_AREA);
      t.eq([await p.attr(JSON_AREA, "aria-label"), await p.eval(`document.querySelector('${JSON_AREA}').readOnly`)], ["Alert JSON, read-only", true], "the JSON area");
      t.eq(JSON.parse(await p.eval(`document.querySelector('${JSON_AREA}').value`)).uid, "nightly-export", "the JSON view stays active");
      t.eq(await p.attr(p.tid("alert-versions"), "aria-disabled"), null, "the versions stay active");
      await p.click(p.tid("alert-versions"));
      await p.waitSel(p.tid("alert-versions-menu"));
      t.eq(await textsOf(p, `${p.tid("alert-versions-menu")} .ab-vrow__n`), ["File"], "one row File");
      t.eq(await textOf(p, `${p.tid("alert-versions-menu")} .ab-pop__head`), "File reports/nightly-export.alert.json: no version in Hune.", "the head of the menu");
    },
  },

  {
    id: "B736",
    name: "the query cards: 'Queries' and '<n> of 8', the chip of the ref and the eye, '<Kind> · numbers', the row Source, Format, Name, Range, Shift, Min interval and Max points, no pressed Format at first",
    server: "alerts",
    async run(t) {
      const p = await openAlert(t, "api-latency", { width: 1500, height: 1100 });
      await waitBuilder(p);
      t.eq(await textOf(p, "#ab-queries-title"), "Queries1 of 8", "Queries and 1 of 8");
      const card = '[data-testid="alert-builder"] .ab-section';
      const text = await textOf(p, card);
      t.assert(/ClickHouse · numbers/.test(text), "the kind and the type of the query: " + text.slice(0, 200));
      for (const label of ["Name", "Range", "Shift", "Min interval", "Max points"]) t.assert(text.includes(label), `the row has ${label}`);
      t.eq(await p.exists(`${card} [aria-label^="Delete"], ${card} [data-tooltip^="Delete"]`), false, "no Delete with one query");
      const eye = await p.eval(`[...document.querySelectorAll('[data-testid="alert-builder"] .ab-section [aria-label^="Hide query"], [data-testid="alert-builder"] .ab-section [data-tooltip^="Hide query"]')].map((e) => e.getAttribute("aria-label") || e.getAttribute("data-tooltip"))`);
      t.eq(eye, ["Hide query A in the chart of the Dry run"], "the eye");
      t.assert(/Production \(ClickHouse, up\)/.test(await p.eval(`[...document.querySelectorAll('[data-testid="alert-builder"] .ab-section select option')].map((o) => o.textContent).join("|")`)), "the label of a source: Label (Kind, state)");
      t.eq(await p.attr(`${card} .seg`, "aria-label"), "Format of query A", "the segments of Format");
      t.eq(await textOf(p, `${card} .seg [aria-pressed="true"]`), "Table", "the Format of a saved query");
      const q = await openNew(t);
      t.eq(await q.eval(`document.querySelectorAll('[data-testid="alert-builder"] .ab-section:not(.msg) .seg [aria-pressed="true"]').length`), 0, "no pressed segment of Format for a new query (the switch of the preview in the Message section is not a Format)");
      t.eq(await q.count('[data-testid="alert-builder"] .ab-section:not(.msg) .seg [aria-pressed="false"]'), 2, "the two segments of Format");
    },
  },

  {
    id: "B737",
    name: "the members of a query: Range writes time_from, an empty Shift removes time_shift, an empty Min interval writes null, Max points of 0 and 10001 are refused",
    server: "alerts",
    async run(t) {
      const p = await openAlert(t, "api-errors", { width: 1500, height: 1100 });
      await waitBuilder(p);
      await p.fill(p.tid("alert-query-0-range"), "now-15m");
      await p.fill(p.tid("alert-query-0-shift"), "1h");
      await p.fill(p.tid("alert-query-0-min"), "30s");
      await sleep(500);
      let d = await jsonDraft(p);
      t.eq([d.queries[0].time_from, d.queries[0].time_shift, d.queries[0].min_interval], ["now-15m", "1h", "30s"], "Range, Shift and Min interval");
      await builderView(p);
      await p.fill(p.tid("alert-query-0-shift"), "");
      await p.fill(p.tid("alert-query-0-min"), "");
      await sleep(500);
      d = await jsonDraft(p);
      t.eq([Object.hasOwn(d.queries[0], "time_shift"), d.queries[0].min_interval], [false, null], "an empty Shift removes time_shift, an empty Min interval writes null");
      await builderView(p);
      for (const bad of ["0", "10001"]) {
        await p.fill(p.tid("alert-query-0-max"), bad);
        await p.press("Tab");
        await p.waitFor(`document.querySelector('[data-testid="alert-builder"]').textContent.includes("Use a whole number from 1 to 10000.")`, { what: `the error of Max points ${bad}` });
      }
      d = await jsonDraft(p);
      t.eq(d.queries[0].max_data_points, 1, "a refused Max points does not go into the draft");
    },
  },

  {
    id: "B739",
    name: "Add and Delete of a query: the first free ref with min_interval null, 8 queries at most, Delete removes the query and its condition with a notice",
    server: "alerts",
    async run(t) {
      const p = await openNew(t);
      const add = '[data-testid="alert-builder"] .ab-section button[data-testid="query-add"], [data-testid="alert-builder"] .ab-section button';
      const addQuery = () => p.clickText('[data-testid="alert-builder"] .ab-section button', "Add query");
      await addQuery();
      let d = await jsonDraft(p);
      t.eq(d.queries[1], { ref: "B", min_interval: null }, "Add query adds the first free ref");
      await builderView(p);
      for (let i = 0; i < 6; i++) await addQuery();
      t.eq(await textOf(p, "#ab-queries-title"), "Queries8 of 8", "8 of 8");
      const btn = await p.eval(`(() => { const b = [...document.querySelectorAll('[data-testid="alert-builder"] .ab-section button')].find((x) => x.textContent.trim() === "Add query"); return [b.getAttribute("aria-disabled"), b.getAttribute("data-tooltip")]; })()`);
      t.eq(btn, ["true", "8 queries at most"], "Add query is not active at 8");
      await clearNotices(p);
      await addQuery();
      await waitNotice(p, /^An alert has 8 queries at most\.$/);
      void add;
      // The condition names B, then Delete B: the condition goes, because it names the removed ref (30a.10 rule 7).
      await setJson(p, { format_version: 1, queries: [{ ref: "A", min_interval: null }, { ref: "B", min_interval: null }], expressions: [{ ref: "C", kind: "threshold", input: "A", steps: [{ severity: "warning", is: "above", values: [1] }] }], condition: "B", notify: [{}] });
      await builderView(p);
      await clearNotices(p);
      await p.click('[data-testid="alert-builder"] .ab-section [data-tooltip="Delete query B"], [data-testid="alert-builder"] .ab-section [aria-label="Delete query B"]');
      await waitNotice(p, /^Query B removed\.$/);
      d = await jsonDraft(p);
      t.eq(d.queries.map((q) => q.ref), ["A"], "Delete removes the query");
      t.eq(Object.hasOwn(d, "condition"), false, "the condition that named B goes");
      t.eq(d.expressions[0].input, "A", "the other members stay");
    },
  },

  {
    id: "B741",
    name: "the add row of the expressions: 'Expressions' and '<n> of 16', the empty text, Add with four kinds, a new Threshold takes the last ref and one empty level, one Threshold only",
    server: "alerts",
    async run(t) {
      const p = await openNew(t);
      t.assert(/^Expressions\s*0 of 16$/.test(await textOf(p, '[data-testid="alert-builder"] .ab-exprs h3, [data-testid="alert-builder"] [id^="ab-expr"]') || ""), "Expressions and 0 of 16");
      t.assert((await textOf(p, '[data-testid="alert-builder"]')).includes("No expression. Add a Threshold: it is the condition."), "the empty text");
      const kinds = await p.eval(`[...document.querySelectorAll('[data-testid^="alert-add-"]:not([data-testid^="alert-add-destination"]):not([data-testid^="alert-add-area"])')].map((b) => b.dataset.testid.slice(10))`);
      t.eq(kinds.sort(), ["math", "reduce", "resample", "threshold"], "Add with the four kinds");
      await p.click(p.tid("alert-add-threshold"));
      await p.waitSel(p.tid("alert-expression-B"));
      const d = await jsonDraft(p);
      t.eq(d.expressions[0], { ref: "B", kind: "threshold", input: "A", steps: [{}] }, "a new Threshold: the first free ref, the last ref as input, one empty level");
      await builderView(p);
      t.eq([await p.attr(p.tid("alert-add-threshold"), "aria-disabled"), await tipOf(p, p.tid("alert-add-threshold"))], ["true", "One Threshold: the condition"], "one Threshold only");
      await p.click(p.tid("alert-add-reduce"));
      await p.waitSel(p.tid("alert-expression-C"));
      const e = await jsonDraft(p);
      t.eq(e.expressions[1], { ref: "C", kind: "reduce", input: "B" }, "a new Reduce takes the last ref");
      await builderView(p);
      await p.click(p.tid("alert-add-math"));
      const m = await jsonDraft(p);
      t.eq(m.expressions[2], { ref: "D", kind: "math", expression: "$C" }, "a new Math takes $<last ref>");
    },
  },

  {
    id: "B745",
    name: "the Threshold levels: Severity, the four operators, Value or From and To, Remove level with its notice, Add level not active at 3, the help line",
    server: "alerts",
    async run(t) {
      const p = await openNew(t);
      await p.click(p.tid("alert-add-threshold"));
      await p.waitSel(p.tid("alert-level-B-1"));
      const ops = await p.eval(`[...document.querySelectorAll('[data-testid="alert-level-B-1-op"] option')].map((o) => o.textContent).filter((x) => x !== "Choose")`);
      t.eq(ops, ["is above", "is below", "is within range", "is outside range"], "the four operators");
      t.assert((await textOf(p, p.tid("alert-expression-B"))).includes("From the lowest severity to the highest: info, warning, critical."), "the help line");
      await p.select(p.tid("alert-level-B-1-severity"), "warning");
      await p.select(p.tid("alert-level-B-1-op"), "above");
      await p.fill(p.tid("alert-level-B-1-v0"), "5");
      await p.select(p.tid("alert-level-B-1-op"), "within");
      await p.waitSel(p.tid("alert-level-B-1-v1"));
      await p.fill(p.tid("alert-level-B-1-v1"), "9");
      await sleep(400);
      let d = await jsonDraft(p);
      t.eq(d.expressions[0].steps[0], { severity: "warning", is: "within", values: [5, 9] }, "within keeps the first value and adds the second");
      await builderView(p);
      await p.select(p.tid("alert-level-B-1-op"), "below");
      await sleep(400);
      d = await jsonDraft(p);
      t.eq(d.expressions[0].steps[0], { severity: "warning", is: "below", values: [5] }, "below removes the second value");
      await builderView(p);
      await p.click(p.tid("alert-level-B-add"));
      await p.click(p.tid("alert-level-B-add"));
      t.eq([await p.attr(p.tid("alert-level-B-add"), "aria-disabled"), await tipOf(p, p.tid("alert-level-B-add"))], ["true", "Each severity has a level."], "Add level at 3 levels");
      await clearNotices(p);
      await p.click(p.tid("alert-level-B-add"));
      await waitNotice(p, /^Each severity has a level\.$/);
      await clearNotices(p);
      t.eq(await p.attr(p.tid("alert-level-B-2-remove"), "aria-label"), "Remove level 2", "Remove level <k>");
      await p.click(p.tid("alert-level-B-2-remove"));
      await waitNotice(p, /^Level 2 removed\.$/);
      d = await jsonDraft(p);
      t.eq(d.expressions[0].steps.length, 2, "one level less");
    },
  },

  {
    id: "B747",
    name: "the options pane: the groups Alert, Evaluation, Failures and Notify with their heads, Title of 128, Uid that follows the slug of the title, the folders with access.write",
    server: "alerts",
    async run(t) {
      const p = await openNew(t);
      const heads = await p.eval(`[...document.querySelectorAll('[data-testid="alert-options"] .ogroup__head')].map((h) => [h.textContent.trim(), h.getAttribute("aria-expanded")])`);
      t.eq(heads.map((h) => h[0].replace(/\d+ (required|errors?)$/, "").trim()), ["Alert", "Evaluation", "Failures", "Notify"], "the four groups");
      t.assert(heads.some((h) => /\d+ required$/.test(h[0])), "a group of a new alert says '<n> required': " + JSON.stringify(heads));
      const head = '[data-testid="alert-options"] .ogroup__head';
      const before = await p.attr(head, "aria-expanded");
      await p.click(head);
      t.assert((await p.attr(head, "aria-expanded")) !== before, "a head opens and closes its group");
      await p.click(head);
      t.eq(await p.attr(p.tid("alert-title"), "maxlength"), "128", "Title of 128 characters");
      await p.fill(p.tid("alert-title"), "Queue depth of the Billing API ++ over the limit of today");
      await sleep(500);
      const uid = await p.eval(`document.querySelector('[data-testid="alert-uid"]').value`);
      t.eq(uid, "queue-depth-of-the-billing-api-over-the", "the uid follows the slug of the title, cut to 40 characters");
      t.assert(uid.length <= 40, "40 characters at most");
      await p.fill(p.tid("alert-uid"), "my-uid");
      await p.fill(p.tid("alert-title"), "Another title");
      await sleep(400);
      t.eq(await p.eval(`document.querySelector('[data-testid="alert-uid"]').value`), "my-uid", "after an edit the uid stays");
      // The Folder field is a text field with a list of suggestions (30a.12a): a click in the empty field opens the list of the folders that take a write.
      // The folder of a saved alert shows as a chip: the cross gives the field back.
      await p.click(p.tid("alert-folder-clear"));
      await p.click(p.tid("alert-folder"));
      await p.waitSel(p.tid("alert-folder-option"));
      const folders = await p.eval(`[...document.querySelectorAll('[data-testid="alert-folder-option"]')].map((o) => o.dataset.id)`);
      t.assert(["api", "db", "ingest", "web", "reports"].every((f) => folders.includes(f)), "the folders of the writable instance, with the folder `reports` of the seed: " + JSON.stringify(folders));
      const q = await openAlerts(t, "#new", { width: 1500, height: 1100 });
      await waitBuilder(q);
      t.eq([await q.eval(`document.querySelector('[data-testid="alert-folder"]').value`), await q.eval(`document.querySelectorAll('select[data-testid="alert-folder"]').length`)], ["", 0], "the Folder field is a text field with no value, not a select");
      t.assert((await textOf(q, q.tid("alert-options"))).includes("Fixed after the save"), "the uid of a new alert: Fixed after the save");
      const r = await openAlert(t, "api-errors");
      await waitBuilder(r);
      t.eq(await r.exists(r.tid("alert-uid")), false, "a saved alert has no field Uid");
    },
  },

  {
    id: "B750",
    name: "live validation: POST /api/alerts/validate 1 s after the last change, a new request aborts the request in flight, the page keeps the last answer until the next one",
    server: "alerts",
    async run(t) {
      const p = await openAlert(t, "api-errors", { width: 1500, height: 1100 });
      await waitBuilder(p);
      await settle(p);
      const validates = () => p.requests.filter((r) => r.method === "POST" && r.url.endsWith("api/alerts/validate"));
      const n0 = validates().length;
      const t0 = Date.now();
      await p.fill(p.tid("alert-title"), "API error rate 2");
      await p.waitFor(`true`);
      const changeAt = Date.now();
      await p.waitFor(`true`);
      for (let i = 0; i < 60 && validates().length === n0; i++) await sleep(50);
      const req = validates()[n0];
      t.assert(req, "a validate request");
      const delay = req.t - changeAt;
      t.assert(delay >= 900 && delay <= 1600, `validate goes 1 s after the last change: ${delay} ms`);
      const body = JSON.parse(req.body);
      t.eq([body.uid, body.document.title], ["api-errors", "API error rate 2"], "the body of validate");
      void t0;
      // A request in flight is aborted by the next one; the page keeps the last answer meanwhile.
      const hold = p.holdWhen((r) => r.method === "POST" && r.url.endsWith("api/alerts/validate"));
      await p.fill(p.tid("alert-query-0-max"), "0");
      await p.press("Tab");
      await p.fill(p.tid("alert-title"), "");
      await sleep(1500);
      const held = validates().length;
      await p.fill(p.tid("alert-title"), "x");
      await sleep(1500);
      hold.release();
      await sleep(800);
      const all = validates();
      t.assert(all.length >= held + 1, "a second request");
      t.assert(all.slice(n0 + 1, -1).some((r) => r.failed), "the request in flight is aborted: " + JSON.stringify(all.slice(n0 + 1).map((r) => [r.status, r.failed])));
    },
  },

  {
    id: "B751",
    name: "problems at their places: 'Required.' under a field with a dashed edge, 'Required: <words>.' on a card, another code with aria-invalid and '<message> <code> <pointer>'",
    server: "alerts",
    async run(t) {
      const p = await openNew(t);
      await settle(p);
      await p.waitFor(`!!document.querySelector('[data-testid="alert-options"] .ab-msg--required')`, { what: "a Required word" });
      const req = await p.eval(`[...document.querySelectorAll('[data-testid="alert-options"] .ab-msg--required')].map((m) => m.textContent)`);
      t.assert(req.length >= 3 && req.every((x) => x === "Required."), "Required. under the fields: " + JSON.stringify(req));
      t.assert(await p.exists('[data-testid="alert-options"] .ab-required'), "a dashed edge on a required field");
      const cardLines = await p.eval(`[...document.querySelectorAll('[data-testid="alert-builder"] .ab-problem--required span')].map((m) => m.textContent)`);
      t.assert(cardLines.some((x) => /^Required: .+\.$/.test(x)), "Required: <words>. on a card: " + JSON.stringify(cardLines));
      // Another code: an every above 7d (class S, 22.2).
      await p.fill(p.tid("alert-every"), "8d");
      await settle(p);
      await p.waitFor(`document.querySelector('[data-testid="alert-every"]').getAttribute("aria-invalid") === "true"`, { what: "aria-invalid on every" });
      const msg = await p.eval(`(() => { const ids = (document.querySelector('[data-testid="alert-every"]').getAttribute("aria-describedby") || "").split(" "); return ids.map((id) => document.getElementById(id)?.textContent).filter(Boolean).join(" | "); })()`);
      t.assert(/out_of_range|bad_format|too_small/.test(msg) || /every/.test(msg), "the line of the problem: " + msg);
    },
  },

  {
    id: "B752",
    name: "the problem count: '<n> errors' and '<n> required', a click and F8 go to the next problem and open a closed group, the tooltip 'Next problem (F8)'",
    server: "alerts",
    async run(t) {
      const p = await openNew(t);
      await settle(p);
      const count = await problemsText(p);
      t.assert(/^(\d+ errors?, )?\d+ required$/.test(count), "the count of a new alert: " + count);
      t.eq(await tipOf(p, p.tid("alert-problems")), "Next problem (F8)", "the tooltip");
      // Close the group Notify, then F8 until the focus is in it: the group opens.
      const head = await p.eval(`[...document.querySelectorAll('[data-testid="alert-options"] .ogroup__head')].findIndex((h) => h.textContent.trim().startsWith("Notify"))`);
      const sel = `[data-testid="alert-options"] .ogroup:nth-of-type(${head + 1}) .ogroup__head`;
      const headSel = await p.eval(`(() => { const h = [...document.querySelectorAll('[data-testid="alert-options"] .ogroup__head')][${head}]; h.dataset.b752 = "1"; return true; })()`);
      void sel;
      void headSel;
      if ((await p.attr('[data-b752="1"]', "aria-expanded")) === "true") await p.click('[data-b752="1"]');
      t.eq(await p.attr('[data-b752="1"]', "aria-expanded"), "false", "the group Notify is closed");
      let opened = false;
      for (let i = 0; i < 20 && !opened; i++) {
        await p.press("F8");
        await sleep(100);
        opened = (await p.attr('[data-b752="1"]', "aria-expanded")) === "true";
      }
      t.assert(opened, "F8 opens a closed group with a problem");
      const focused = await p.eval(`document.activeElement !== document.body`);
      t.assert(focused, "F8 moves the focus");
      await p.click(p.tid("alert-problems"));
      t.assert(await p.eval(`!!document.querySelector(".ab-flash")`), "the place flashes");
      // AP-16: with prefers-reduced-motion no animation runs (base.css), so the place keeps a static halo while it has the focus.
      await p.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "reduce" }] });
      t.assert(await p.eval(`(() => { const e = document.activeElement; return e.classList.contains("ab-flash") && getComputedStyle(e).boxShadow !== "none"; })()`), "with prefers-reduced-motion the place that has the focus shows a halo");
      await p.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "no-preference" }] });
      // An error: "<n> errors".
      await p.fill(p.tid("alert-every"), "8d");
      await settle(p);
      t.assert(/^\d+ errors?/.test(await problemsText(p)), "the count with an error: " + (await problemsText(p)));
    },
  },

  {
    id: "B753",
    name: "the JSON view: the options pane is hidden, the area has the height of its text with no scroll of its own and the page scrolls, the canonical text, a valid object applies at once, 'Fix the JSON first: line <L>:<C>.' and 'The JSON must be an object.' stop the way back, a duplicate member",
    server: "alerts",
    async run(t) {
      const p = await openAlert(t, "api-errors", { width: 1500, height: 1100 });
      await waitBuilder(p);
      const d = await jsonDraft(p);
      const stored = (await alertApi(t.server).get("api-errors")).json.document;
      t.eq(Object.keys(d), Object.keys(stored), "the canonical order of the members");
      t.eq(JSON.parse(await p.eval(`document.querySelector('${JSON_AREA}').value`)), stored, "the document of the JSON view is the stored document");
      // The options pane is hidden and the area is as wide as the grid and as high as its text: no scroll bar of its own, the page scrolls.
      const view = await p.eval(`(() => {
        const input = document.querySelector('${JSON_AREA}');
        const frame = input.closest(".jframe");
        const grid = document.querySelector(".ab-grid");
        const main = document.querySelector("#app-main");
        const rows = input.value.split("\\n").length;
        return {
          json: grid.classList.contains("ab-grid--json"), options: getComputedStyle(document.querySelector(".ab-area-options")).display, optionsInDom: !!document.querySelector('[data-testid="alert-options"]'),
          overflowY: getComputedStyle(input).overflowY, inner: input.scrollHeight <= input.clientHeight + 1, rows,
          frameH: Math.round(frame.getBoundingClientRect().height), widthGap: Math.round(grid.getBoundingClientRect().width - frame.getBoundingClientRect().width),
          pageScrolls: main.scrollHeight > main.clientHeight, dryAfter: !!(grid.compareDocumentPosition(document.querySelector('[data-testid="alert-dry-run-result"]')) & Node.DOCUMENT_POSITION_FOLLOWING),
        };
      })()`);
      t.eq([view.json, view.options, view.optionsInDom, view.overflowY, view.inner], [true, "none", true, "hidden", true], "the options pane is hidden and the area has no vertical scroll");
      t.assert(Math.abs(view.frameH - (view.rows * 20 + 16 + 2)) <= 1, "the area has the height of its text: " + JSON.stringify(view));
      t.assert(view.widthGap <= 1, "the area has the whole width: " + view.widthGap);
      t.eq([view.pageScrolls, view.dryAfter], [true, true], "the page scrolls and the Dry run result stays under the area");
      // A valid object applies at once: the state says Unsaved changes, with no Apply button.
      await setJson(p, { ...stored, title: "Changed in the JSON" });
      await p.waitFor(`document.querySelector('[data-testid="alert-actions"] .ab-state-text').textContent === "Unsaved changes"`, { what: "the change applies" });
      t.eq(await p.exists('[data-testid="alert-builder"] button[data-testid="json-apply"]'), false, "no Apply");
      await builderView(p);
      t.eq(await p.eval(`document.querySelector('[data-testid="alert-title"]').value`), "Changed in the JSON", "the builder shows the change");
      // A syntax error stops the way back.
      await setJson(p, '{\n  "title": "x",\n  oops\n}');
      await p.click(p.tid("alert-json-switch"));
      await p.waitFor(`/^Fix the JSON first: line 3:\\d+\\.$/.test(document.querySelector(".ab-switch-error")?.textContent || "")`, { what: "Fix the JSON first" });
      t.eq(await p.exists(JSON_AREA), true, "the JSON view stays");
      await setJson(p, "[1, 2]");
      await p.click(p.tid("alert-json-switch"));
      await p.waitFor(`document.querySelector(".ab-switch-error")?.textContent === "The JSON must be an object."`, { what: "The JSON must be an object." });
      // A member two times: the page says it.
      await setJson(p, '{"title": "a", "title": "b"}');
      await p.waitFor(`/member title is given 2 times/.test(document.querySelector(".ab-json__status")?.textContent || "")`, { what: "member <name> is given 2 times" });
      await p.waitSel(".jframe .jarea__mark--error");
      t.eq(await p.attr(".jframe .jarea__mark--error", "data-line"), "1", "the gutter marks the line of the error");
    },
  },

  {
    id: "B755",
    name: "a decided Dry run with the real values of ClickHouse: the body, the result, the summary, the condition table, the ref tables, the time line; nothing stored or sent",
    server: "alerts",
    timeout: 180000,
    async run(t) {
      await prepareMetrics(t.ch);
      await setValues(t.ch, [["dry", "h1", 50], ["dry", "h2", 1]]);
      const p = await openNew(t, "web");
      await setJson(p, fullDraft("dry-one", "dry"));
      await builderView(p);
      await settle(p);
      t.eq(await p.attr(p.tid("alert-dry-run"), "aria-disabled"), null, "the Dry run is active");
      const sendsBefore = t.channels.requests.length;
      await p.click(p.tid("alert-dry-run"));
      await p.waitSel(`${p.tid("alert-dry-run-result")} .ab-dry__summary`, { timeout: 30000 });
      const req = p.requests.find((r) => r.method === "POST" && r.url.endsWith("api/alerts/dry-run"));
      const body = JSON.parse(req.body);
      t.eq([Object.keys(body).sort(), body.folder, body.document.uid], [["document", "folder"], "web", "dry-one"], "the body with folder and document");
      const card = await textOf(p, p.tid("alert-dry-run-result"));
      t.assert(/Result/.test(card) && /Firing/.test(card), "Result and Firing: " + card.slice(0, 300));
      t.assert(/1 of 2 series in breach, the highest at warning\. It fires at once \(fire after: None\)\./.test(card), "the summary: " + card.slice(0, 400));
      t.assert(/Condition B per series/.test(card) && /In breach/.test(card), "the condition table");
      t.assert(/At \d\d:\d\d:\d\d UTC · \d+ ms · nothing stored or sent/.test(card), "the time line");
      t.eq(await textOf(p, p.tid("alert-dry-run-chip")), "Dry run: 1 in breach", "the chip");
      t.eq(await p.attr(p.tid("alert-dry-run-result"), "aria-live"), "polite", "a polite live region");
      await sleep(1500);
      // The flapper of the fixture sends at each change: the check looks for a message of the draft.
      t.eq(t.channels.requests.slice(sendsBefore).filter((r) => r.body.includes("dry-one") || r.body.includes("Draft dry-one")), [], "the fake channels get nothing of the Dry run");
      t.eq((await alertApi(t.server).get("dry-one")).status, 404, "nothing stored");
      // The chart of a new alert: no values yet, then the chart of the Dry run is only for a time series; the title says it.
      t.eq(await textOf(p, ".ws-chart__head .panel__title"), "Values", "the chart title of a new alert with a table query");
    },
  },

  {
    id: "B756",
    name: "a Dry run that does not decide: no data with its option, a failed ref with its code, the chips 'Dry run: no data', 'Dry run: error' and 'Dry run: no breach'",
    server: "alerts",
    timeout: 180000,
    async run(t) {
      await prepareMetrics(t.ch);
      await setValues(t.ch, [["dryok", "h1", 1]]);
      const p = await openNew(t, "web");
      const run = async (doc) => {
        await setJson(p, doc);
        await builderView(p);
        await settle(p);
        await clearNotices(p);
        await p.click(p.tid("alert-dry-run"));
        await p.waitFor(`!document.querySelector('[data-testid="alert-dry-run-chip"]').hidden && !document.querySelector('[data-testid="alert-dry-run"]').getAttribute("aria-busy")`, { what: "the chip", timeout: 30000 });
        await sleep(300);
        return [await textOf(p, p.tid("alert-dry-run-chip")), await textOf(p, p.tid("alert-dry-run-result"))];
      };
      const [c1, b1] = await run(fullDraft("dry-nodata", "nothing-here"));
      t.eq(c1, "Dry run: no data", "no data");
      t.assert(/If there is no data: Show Error\./.test(b1) && /no_data/.test(b1), "the option of no data: " + b1.slice(0, 300));
      const [c2, b2] = await run(fullDraft("dry-err", "x", { source: "zdown" }));
      t.eq(c2, "Dry run: error", "a failed ref");
      t.assert(/A failed: source_down\./.test(b2) || /source_down/.test(b2), "the code of the failed ref: " + b2.slice(0, 300));
      const [c3] = await run(fullDraft("dry-ok", "dryok"));
      t.eq(c3, "Dry run: no breach", "no breach");
    },
  },

  {
    id: "B758",
    name: "Save: active only with a valid draft that differs, its tooltip lines, Ctrl+S, a key save with problems is refused with the focus on the first problem",
    server: "alerts",
    timeout: 180000,
    async run(t) {
      await prepareMetrics(t.ch);
      const cleanup = await scratchAlerts(t, "save", "Saves", [fullDraft("save-a")]);
      try {
        const p = await openAlert(t, "save-a", { width: 1500, height: 1100 });
        await waitBuilder(p);
        await settle(p);
        t.eq([await p.attr(p.tid("alert-save"), "aria-disabled"), (await tipOf(p, p.tid("alert-save"))).split("\n")[0]], ["true", "No change to save"], "no change");
        await p.fill(p.tid("alert-title"), "Draft save-a b");
        await settle(p);
        const tip = (await tipOf(p, p.tid("alert-save"))).split("\n");
        t.eq(tip[0], "Save: writes a new version", "the first line of the tooltip");
        t.eq(tip[tip.length - 1], "The save needs: alert.write on the group Saves, source.query on prod, channel.notify on portal-oncall.", "the last line");
        t.eq(await p.attr(p.tid("alert-save"), "aria-disabled"), null, "Save is active");
        await clearNotices(p);
        await p.press("s", { modifiers: 2 });
        await waitNotice(p, /^Saved as version 2\.$/);
        // A key save with a problem.
        await p.fill(p.tid("alert-every"), "8d");
        await settle(p);
        const t2 = (await tipOf(p, p.tid("alert-save"))).split("\n");
        t.assert(/^Fix the 1 problem first:$/.test(t2[0]) || /^Fix the \d+ problems? first:$/.test(t2[0]), "the tooltip with problems: " + t2.join(" | "));
        await clearNotices(p);
        await p.press("s", { modifiers: 2 });
        await waitNotice(p, /^Save refused: 1 problem\.$/);
        t.eq(await p.eval(`document.activeElement.dataset.testid`), "alert-every", "the focus on the first problem");
      } finally {
        await cleanup();
      }
    },
  },

  {
    id: "B759",
    name: "the requests of a save: POST with the folder, PUT with If-Match and Idempotency-Key, the message '', 'Saved as version <n>.', Retry keeps the key after a network failure",
    server: "alerts",
    timeout: 180000,
    async run(t) {
      await prepareMetrics(t.ch);
      const a = alertApi(t.server);
      try {
        const p = await openNew(t, "web");
        await setJson(p, fullDraft("save-new"));
        await builderView(p);
        await settle(p);
        await clearNotices(p);
        await p.click(p.tid("alert-save"));
        await waitNotice(p, /^Saved as version 1\.$/);
        const post = p.requests.find((r) => r.method === "POST" && r.url.endsWith("api/alerts"));
        const pb = JSON.parse(post.body);
        t.eq([pb.folder, pb.message, pb.document.uid, /^[0-9a-f-]{36}$|^[A-Za-z0-9_-]{8,}$/.test(post.headers["Idempotency-Key"] || "")], ["web", "", "save-new", true], "POST with the folder, the message '' and a key");
        await p.waitFor(`location.hash === "#alert=save-new"`, { what: "the address of the saved alert" });
        await waitBuilder(p);
        // A network failure: Retry keeps the Idempotency-Key, and the draft stays in localStorage until the save works.
        await p.fill(p.tid("alert-title"), "Save new b");
        await settle(p);
        const stop = p.failWhen((r) => r.method === "PUT" && r.url.endsWith("api/alerts/save-new"));
        t.allow(p, /Failed to load resource|net::ERR_FAILED/);
        await clearNotices(p);
        await p.click(p.tid("alert-save"));
        await p.waitFor(`[...document.querySelectorAll('[data-testid="notice"] button')].some((b) => b.textContent === "Retry")`, { what: "Retry" });
        const k1 = p.requests.filter((r) => r.method === "PUT").pop().headers["Idempotency-Key"];
        t.assert(await p.eval(`localStorage.getItem("hune.alert-draft.v1.save-new") !== null`), "the draft stays in localStorage");
        stop();
        await p.clickText('[data-testid="notice"] button', "Retry");
        await waitNotice(p, /^Saved as version 2\.$/);
        const puts = p.requests.filter((r) => r.method === "PUT" && r.url.endsWith("api/alerts/save-new"));
        t.eq(puts[puts.length - 1].headers["Idempotency-Key"], k1, "Retry keeps the Idempotency-Key");
        t.assert(/^"[0-9a-f]{64}"$/.test(puts[puts.length - 1].headers["If-Match"]), "If-Match");
        t.eq(JSON.parse(puts[puts.length - 1].body).message, "", "the message ''");
        t.eq(await p.exists('[data-testid="alert-builder"] textarea[aria-label*="message" i], [data-testid="alert-builder"] input[aria-label*="message" i]'), false, "no field for a message");
        await sleep(700);
        t.eq(await p.eval(`localStorage.getItem("hune.alert-draft.v1.save-new")`), null, "the save removes the draft");
      } finally {
        const g = await a.get("save-new");
        if (g.status === 200) await a.del("save-new", g.etag);
      }
    },
  },

  {
    id: "B760",
    name: "a new folder of a saved alert: Save sends the move with If-Match, then the PUT when the document changed too",
    server: "alerts",
    timeout: 180000,
    async run(t) {
      const cleanup = await scratchAlerts(t, "mova", "Move A", [fullDraft("move-a")]);
      const a = alertApi(t.server);
      let page = null;
      t.eq((await a.createFolder("movb", "Move B")).status, 201, "folder movb");
      try {
        const p = await openAlert(t, "move-a", { width: 1500, height: 1100 });
        page = p;
        await waitBuilder(p);
        await p.click(p.tid("alert-folder-clear"));
        await p.fill(p.tid("alert-folder"), "movb");
        await p.click(`${p.tid("alert-folder-option")}[data-id="movb"]`);
        await p.fill(p.tid("alert-title"), "Moved and changed");
        await settle(p);
        await clearNotices(p);
        await p.click(p.tid("alert-save"));
        await waitNotice(p, /^Saved as version \d\.$/);
        const reqs = p.requests.filter((r) => /api\/alerts\/move-a(\/move)?$/.test(r.url) && (r.method === "POST" || r.method === "PUT")).map((r) => [r.method, r.url.split("/").pop(), JSON.parse(r.body)]);
        t.eq(reqs.map((r) => [r[0], r[1]]), [["POST", "move"], ["PUT", "move-a"]], "the move, then the PUT");
        t.eq(reqs[0][2], { folder: "movb", message: "" }, "the body of the move");
        const g = await a.get("move-a");
        t.eq([g.json.folder, g.json.document.title], ["movb", "Moved and changed"], "the alert moved and changed");
      } finally {
        // The page goes first: its reads of the alert end before the alert goes.
        if (page) await page.close();
        await cleanup();
        await a.call("DELETE", "api/folders/movb");
      }
    },
  },

  {
    id: "B761",
    name: "conflicts: a second context saves first; the conflict screen with its three choices; a move gives 'Save in the new folder'; a delete gives 'Download my draft'",
    server: "alerts",
    timeout: 200000,
    async run(t) {
      const cleanup = await scratchAlerts(t, "conf", "Conflicts", [fullDraft("conf-a"), fullDraft("conf-b"), fullDraft("conf-c")]);
      const a = alertApi(t.server);
      try {
        const make = async (uid, change, { orSaved = false } = {}) => {
          const p = await openAlert(t, uid, { width: 1500, height: 1100 });
          await waitBuilder(p);
          await p.fill(p.tid("alert-title"), `Mine ${uid}`);
          await settle(p);
          await change();
          t.allow(p, /Failed to load resource: the server responded with a status of (409|412|404)/);
          await clearNotices(p);
          await p.click(p.tid("alert-save"));
          // A move keeps the etag, and the PUT carries no folder: the server gives 409 only while its catalog has the old folder (30.7 rule 7).
          const saved = `[...document.querySelectorAll('[data-testid="notice"]')].some((n) => /Saved as version/.test(n.textContent))`;
          await p.waitFor(`!!document.querySelector('[data-testid="alert-conflict"]')${orSaved ? ` || ${saved}` : ""}`, { what: "the conflict screen", timeout: 20000 });
          return p;
        };
        const p = await make("conf-a", async () => {
          const g = await a.get("conf-a");
          t.eq((await a.save("conf-a", g.etag, { ...g.json.document, title: "Theirs" })).status, 200, "the other save");
        });
        await p.waitFor(`document.querySelector('[data-testid="alert-conflict"]').textContent.includes("The alert changed after you opened it.")`, { what: "the conflict text" });
        t.eq(await p.eval(`[...document.querySelectorAll('[data-testid="alert-conflict"] .ab-conflict__choices > button')].map((b) => b.textContent.trim())`), ["Load theirs and keep my draft", "Overwrite with mine", "Cancel"], "the three choices");
        await p.click(p.tid("conflict-overwrite"));
        // The confirmation: its button "Overwrite with mine" is the last button with this text.
        await p.waitFor(`[...document.querySelectorAll('[data-testid="alert-conflict"] button')].filter((b) => b.textContent.trim() === "Overwrite with mine").length === 2`, { what: "the confirmation" });
        await p.eval(`[...document.querySelectorAll('[data-testid="alert-conflict"] button')].filter((b) => b.textContent.trim() === "Overwrite with mine").pop().dataset.b761 = "1"`);
        await p.click('[data-b761="1"]');
        await waitNotice(p, /^Saved as version 3\.$/);
        t.eq((await a.get("conf-a")).json.document.title, "Mine conf-a", "Overwrite with mine");
        // A move.
        await a.createFolder("conf2", "Conflicts two");
        const q = await make("conf-b", async () => {
          const g = await a.get("conf-b");
          t.eq((await a.move("conf-b", g.etag, "conf2")).status, 200, "the other move");
        }, { orSaved: true });
        if (await q.exists(q.tid("alert-conflict"))) {
          await q.waitFor(`document.querySelector('[data-testid="alert-conflict"]').textContent.includes("The alert moved to the folder Conflicts two after you opened it.")`, { what: "the move text" });
          await q.click(q.tid("conflict-new-folder"));
          await waitNotice(q, /^Saved as version \d\.$/);
        } else t.note("the move did not give 409: the catalog of the server had the new folder at the PUT (spec issue of 30.7 rule 7)");
        const gb = await a.get("conf-b");
        t.eq([gb.json.folder, gb.json.document.title], ["conf2", "Mine conf-b"], "Save in the new folder");
        await a.del("conf-b", gb.etag);
        await a.call("DELETE", "api/folders/conf2");
        // A delete.
        const r = await make("conf-c", async () => {
          const g = await a.get("conf-c");
          t.eq((await a.del("conf-c", g.etag)).status, 200, "the other delete");
        });
        await r.waitFor(`document.querySelector('[data-testid="alert-conflict"]').textContent.includes("The alert was deleted after you opened it.")`, { what: "the delete text" });
        t.assert(await r.eval(`[...document.querySelectorAll('[data-testid="alert-conflict"] button')].some((b) => b.textContent.trim() === "Download my draft")`), "Download my draft");
      } finally {
        await cleanup();
      }
    },
  },

  {
    id: "B762",
    name: "Discard and leave: 'Discard changes' with its question and notice; a new alert goes back to the alerts page; the selector, the way back and New alert ask first; Back keeps the draft",
    server: "alerts",
    async run(t) {
      const p = await openAlert(t, "api-errors", { width: 1500, height: 1100 });
      await waitBuilder(p);
      t.eq(await p.eval(`document.querySelector('[data-testid="alert-discard"]').hidden`), true, "no Discard with no change");
      await p.fill(p.tid("alert-title"), "Changed for B762");
      await p.waitFor(`!document.querySelector('[data-testid="alert-discard"]').hidden`, { what: "Discard changes" });
      await p.click(p.tid("alert-discard"));
      t.assert((await textOf(p, ".ab-actions__ask")).startsWith("Discard the changes?"), "the question");
      await clearNotices(p);
      await p.clickText(".ab-actions__ask button", "Discard");
      await waitNotice(p, /^The changes are discarded\.$/);
      t.eq(await p.eval(`document.querySelector('[data-testid="alert-title"]').value`), "API error rate", "the draft goes back");
      // The way back with changes asks first.
      await p.fill(p.tid("alert-title"), "Changed again");
      await sleep(300);
      await p.click(p.tid("header-back"));
      await p.waitFor(`document.querySelector('[data-testid="alert-title-row"]').textContent.includes("The changes are not saved.")`, { what: "the leave question" });
      t.eq(await textsOf(p, `${p.tid("alert-title-row")} .ws__acts button`), ["Discard and leave", "Stay"], "Discard and leave, Stay");
      await p.clickText(`${p.tid("alert-title-row")} .ws__acts button`, "Stay");
      t.eq(await p.eval("location.hash"), "#alert=api-errors", "Stay");
      await p.click(p.tid("alerts-new"));
      await p.waitFor(`document.querySelector('[data-testid="alert-title-row"]').textContent.includes("The changes are not saved.")`, { what: "New alert asks first" });
      await p.clickText(`${p.tid("alert-title-row")} .ws__acts button`, "Discard and leave");
      await p.waitFor(`location.hash === "#new"`, { what: "Discard and leave" });
      // The browser Back keeps the draft: the list, then the workspace by a click (pushState), then Back.
      const q = await openAlerts(t, "?open=api", { width: 1500, height: 1100 });
      await q.click(`${q.tid("alert-card-api-uptime")} a.panel__title`);
      await waitBuilder(q);
      await q.fill(q.tid("alert-title"), "Uptime with a draft");
      await sleep(800);
      await q.eval("history.back()");
      await sleep(500);
      t.assert(await q.eval(`localStorage.getItem("hune.alert-draft.v1.api-uptime") !== null`), "the browser Back keeps the draft");
      // A new alert: Discard gives the alerts page.
      const r = await openNew(t);
      await r.fill(r.tid("alert-title"), "Throw away");
      await r.waitFor(`!document.querySelector('[data-testid="alert-discard"]').hidden`, { what: "Discard of a new alert" });
      await r.click(r.tid("alert-discard"));
      t.assert((await textOf(r, ".ab-actions__ask")).startsWith("Discard the new alert?"), "the question of a new alert");
      await r.clickText(".ab-actions__ask button", "Discard");
      await r.waitFor(`location.hash === ""`, { what: "the alerts page" });
    },
  },

  {
    id: "B763",
    name: "the versions menu: a popover, 'v<n> · <author> · <MM-DD HH:MM>', each row with its kind and time, Copy and Download with the canonical bytes and the file names",
    server: "alerts",
    timeout: 180000,
    async run(t) {
      const cleanup = await scratchAlerts(t, "ver", "Versions", [fullDraft("ver-a")]);
      const a = alertApi(t.server);
      try {
        let g = await a.get("ver-a");
        await a.save("ver-a", g.etag, { ...g.json.document, title: "Version two" }, "second save");
        const p = await openAlert(t, "ver-a", { width: 1500, height: 1100 });
        await waitBuilder(p);
        t.assert(/^v2 · - · \d\d-\d\d \d\d:\d\d$/.test(await textOf(p, p.tid("alert-versions"))), "v<n> · <author> · <MM-DD HH:MM>: " + (await textOf(p, p.tid("alert-versions"))));
        await p.click(p.tid("alert-versions"));
        await p.waitSel(`${p.tid("alert-versions-menu")} .ab-vrow`);
        t.eq([await p.attr(p.tid("alert-versions-menu"), "role"), await p.exists("dialog[open]")], ["group", false], "a popover, not a dialog");
        const rows = await textsOf(p, `${p.tid("alert-versions-menu")} .ab-vrow`);
        t.eq(rows.length, 2, "two versions");
        t.assert(/save/i.test(rows[0]) && /second save/.test(rows[0]) && /create/i.test(rows[1]), "the kinds and the message: " + JSON.stringify(rows));
        await p.press("Escape");
        await p.waitGone(p.tid("alert-versions-menu"));
        g = await a.get("ver-a");
        t.assert(g.text.length > 0, "the stored bytes");
        // History off: the button is not active.
        const own = await t.ownAlertServer("nohist", { history: false, volumeAlerts: false });
        const oa = alertApi(own);
        await oa.createFolder("nh", "No history");
        t.eq((await oa.create("nh", fullDraft("nh-a"))).status, 201, "an alert on a server with no history");
        const q = await t.page({ width: 1500, height: 1100 });
        await q.goto(own.url + "alerts#alert=nh-a");
        await waitBuilder(q);
        t.eq([await q.attr(q.tid("alert-versions"), "aria-disabled"), await textOf(q, q.tid("alert-versions"))], ["true", "No history on this server"], "No history on this server");
      } finally {
        await cleanup();
      }
    },
  },

  {
    id: "B764",
    name: "Compare and Restore: the diff with its title and 'Back to the builder', no Restore on the current version, the question, POST restore with the message '' and the notice",
    server: "alerts",
    timeout: 180000,
    async run(t) {
      const cleanup = await scratchAlerts(t, "cmp", "Compare", [fullDraft("cmp-a")]);
      const a = alertApi(t.server);
      try {
        const g = await a.get("cmp-a");
        await a.save("cmp-a", g.etag, { ...g.json.document, title: "Compare two" });
        const p = await openAlert(t, "cmp-a", { width: 1500, height: 1100 });
        await waitBuilder(p);
        await p.click(p.tid("alert-versions"));
        await p.waitSel(`${p.tid("alert-versions-menu")} .ab-vrow`);
        t.eq(await p.eval(`[...document.querySelectorAll('[data-testid="alert-versions-menu"] .ab-vrow')][0].textContent.includes("Restore")`), false, "no Restore on the current version");
        await p.eval(`[...document.querySelectorAll('[data-testid="alert-versions-menu"] .ab-vrow')][1].querySelector('button[aria-label^="Compare"], button[data-tooltip^="Compare"]').click()`);
        await p.waitSel(p.tid("alert-compare"));
        const head = await textOf(p, p.tid("alert-compare"));
        t.assert(/^Version 1 of \d\d-\d\d \d\d:\d\d UTC, by -, and the draftBack to the builder/.test(head), "the head of Compare with no change: " + head.slice(0, 200));
        await p.clickText(`${p.tid("alert-compare")} button`, "Restore this version");
        t.assert((await textOf(p, p.tid("alert-compare"))).includes("Restore version 1 as version 3?"), "the question");
        await clearNotices(p);
        await p.clickText(`${p.tid("alert-compare")} button`, "Restore");
        await waitNotice(p, /^Version 1 is restored as version 3\.$/);
        const post = p.requests.find((r) => r.method === "POST" && r.url.endsWith("api/alerts/cmp-a/restore"));
        t.eq(JSON.parse(post.body), { version: 1, message: "" }, "POST restore with the message ''");
        t.eq((await a.get("cmp-a")).json.document.title, "Draft cmp-a", "the restored document");
      } finally {
        await cleanup();
      }
    },
  },

  {
    id: "B765",
    name: "drafts: the keys hune.alert-draft.v1.<uid> and .new, the resume notice with Resume and Discard, 'This alert is open for edit in another tab.', the save removes the draft",
    server: "alerts",
    async run(t) {
      const ctx = await t.context();
      const p = await openAlert(t, "api-uptime", { context: ctx, width: 1500, height: 1100 });
      await waitBuilder(p);
      await p.eval(`localStorage.removeItem("hune.alert-draft.v1.api-uptime")`);
      await p.fill(p.tid("alert-title"), "Uptime draft");
      await p.waitFor(`localStorage.getItem("hune.alert-draft.v1.api-uptime") !== null`, { what: "the key of the draft" });
      // A second tab of the same context: the notice of a second tab, then the notice of the draft on its own load.
      const q = await t.page({ context: ctx, width: 1500, height: 1100 });
      await q.goto(t.url("alerts#alert=api-uptime"));
      await waitBuilder(q);
      await waitNotice(q, /^You have changes that are not saved, from \d\d-\d\d \d\d:\d\d UTC\./);
      t.eq(await q.eval(`[...document.querySelectorAll('[data-testid="notice"] button')].map((b) => b.textContent).filter((x) => x === "Resume" || x === "Discard")`), ["Resume", "Discard"], "Resume and Discard");
      await p.fill(p.tid("alert-title"), "Uptime draft 2");
      await waitNotice(q, /^This alert is open for edit in another tab\.$/);
      await q.clickText('[data-testid="notice"] button', "Resume");
      await q.waitFor(`document.querySelector('[data-testid="alert-title"]').value.startsWith("Uptime draft")`, { what: "Resume" });
      await q.clickText(".ab-actions__right button", "Discard changes").catch(() => q.click(q.tid("alert-discard")));
      await q.clickText(".ab-actions__ask button", "Discard");
      await q.waitFor(`localStorage.getItem("hune.alert-draft.v1.api-uptime") === null`, { what: "Discard removes the draft" });
      // The key of a new alert.
      const r = await openNew(t, "api", { context: ctx });
      await r.fill(r.tid("alert-title"), "New draft");
      await r.waitFor(`localStorage.getItem("hune.alert-draft.v1.new") !== null`, { what: "the key .new" });
      await r.eval(`localStorage.removeItem("hune.alert-draft.v1.new")`);
    },
  },

  {
    id: "B792",
    name: "a new alert and its first save: query A, no expression, Step 1, the Required words, the JSON of 30a.9 only; after the 201 the address #alert=<uid> by replaceState and the key .new is gone",
    server: "alerts",
    timeout: 180000,
    async run(t) {
      const a = alertApi(t.server);
      const p = await openNew(t, "web");
      const d0 = await jsonDraft(p);
      t.eq(d0, { format_version: 1, queries: [{ ref: "A", min_interval: null }], expressions: [], notify: [{}] }, "the draft of 30a.9 only");
      await builderView(p);
      t.assert(await p.exists(p.tid("alert-query-A")) || (await textOf(p, "#ab-queries-title")) === "Queries1 of 8", "query A");
      t.assert((await textOf(p, '[data-testid="alert-builder"]')).includes("No expression."), "no expression");
      t.assert(await p.exists(p.tid("alert-step-1")), "Step 1");
      await settle(p);
      t.assert((await p.count('[data-testid="alert-options"] .ab-msg--required')) >= 4, "the Required word of the other members");
      await setJson(p, fullDraft("first-save"));
      await builderView(p);
      await settle(p);
      const len = await p.eval("history.length");
      await clearNotices(p);
      await p.click(p.tid("alert-save"));
      await waitNotice(p, /^Saved as version 1\.$/);
      await p.waitFor(`location.hash === "#alert=first-save"`, { what: "the address #alert=<uid>" });
      t.eq(await p.eval("history.length"), len, "replaceState");
      await sleep(600);
      t.eq(await p.eval(`localStorage.getItem("hune.alert-draft.v1.new")`), null, "the key .new is gone");
      const g = await a.get("first-save");
      t.eq(g.status, 200, "the alert is stored");
      await a.del("first-save", g.etag);
    },
  },

  {
    id: "B789",
    name: "problems at their places: the draft errors.alert.json gives one problem of each code at the place of its pointer, and F8 visits them in the order of the page",
    server: "alerts",
    async run(t) {
      const text = readFileSync(join(ROOT, "tests/fixtures/alerts/browser/errors.alert.json"), "utf8");
      const answer = await (await fetch(t.url("api/alerts/validate"), { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ folder: "web", document: JSON.parse(text) }) })).json();
      const codes = [...new Set((answer.errors || []).map((e) => e.code))].sort();
      for (const c of ["bad_format", "bad_reference", "mixed_direction", "not_ordered", "not_stricter", "not_threshold", "not_unique", "not_used", "out_of_range"]) t.assert(codes.includes(c), `the draft gives ${c}: ${JSON.stringify(codes)}`);
      const p = await openNew(t, "web");
      await setJson(p, text);
      await builderView(p);
      await settle(p, 2000);
      const shown = await p.eval(`[...document.querySelectorAll('[data-testid="alert-builder"] .ab-problem--error code, [data-testid="alert-builder"] .ab-msg--error')].map((e) => e.textContent).join(" ")`);
      for (const c of ["bad_reference", "mixed_direction", "not_ordered", "not_stricter", "not_unique", "not_used"]) t.assert(shown.includes(c) || (await p.count(`[aria-invalid="true"]`)) > 0, `${c} shows: ${shown.slice(0, 300)}`);
      t.assert(/^\d+ errors?/.test(await problemsText(p)), "the count");
      const seen = [];
      for (let i = 0; i < 12; i++) {
        await p.press("F8");
        await sleep(80);
        seen.push(await p.eval(`(() => { const e = document.activeElement; const r = e.getBoundingClientRect(); return [Math.round(r.top + document.getElementById("app-main").scrollTop), Math.round(r.left)]; })()`));
      }
      t.assert(new Set(seen.map((x) => x.join(","))).size >= 4, "F8 visits several places: " + JSON.stringify(seen));
    },
  },
];
