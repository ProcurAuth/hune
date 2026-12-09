// SPDX-License-Identifier: MIT OR Apache-2.0
// More browser cases of the tab Builder (32.17, 30a.10 to 30a.14): the kinds of the expressions, Reduce and Resample, Math, the condition radio,
// Evaluation and Failures, Notify, the removals and the focus, the chart of a new alert and of a Dry run with the eye, and the alert of a read-only instance.
import { readOnlyMarks } from "../lib/h.mjs";
import { alertApi, prepareMetrics, setValues } from "../lib/alerts.mjs";
import { alertDoc, metricSql } from "../lib/alert_fixture.mjs";
import { chartOf, clearNotices, openAlert, openAlerts, sleep, textOf, textsOf, tipOf, waitBuilder, waitChart, waitNotice, cardCells } from "../lib/alert_h.mjs";

const JSON_AREA = '[data-testid="alert-json"]';
const openNew = async (t, folder = "api", opts = {}) => {
  const p = await openAlerts(t, `#new=${folder}`, { width: 1500, height: 1100, ...opts });
  await waitBuilder(p);
  return p;
};
async function jsonDraft(p) {
  if ((await p.attr('[data-testid="alert-json-switch"]', "aria-pressed")) !== "true") await p.click('[data-testid="alert-json-switch"]');
  await p.waitSel(JSON_AREA);
  return JSON.parse(await p.eval(`document.querySelector('${JSON_AREA}').value`));
}
async function setJson(p, value) {
  if ((await p.attr('[data-testid="alert-json-switch"]', "aria-pressed")) !== "true") await p.click('[data-testid="alert-json-switch"]');
  await p.waitSel(JSON_AREA);
  await p.fill(JSON_AREA, typeof value === "string" ? value : JSON.stringify(value, null, 2));
}
async function builderView(p) {
  if ((await p.attr('[data-testid="alert-json-switch"]', "aria-pressed")) === "true") await p.click('[data-testid="alert-json-switch"]');
  await p.waitGone(JSON_AREA);
}
const focusId = (p) => p.eval(`document.activeElement?.dataset?.testid || document.activeElement?.getAttribute("aria-label") || document.activeElement?.tagName`);

/** A draft with a time series query A on the metric table, for the chart of a Dry run. */
const seriesDraft = (uid) => ({
  format_version: 1, uid, title: `Series ${uid}`, enabled: true, unit: "none", every: "5s",
  queries: [{ ref: "A", source: "prod", format: "time_series", sql: ["SELECT toStartOfMinute(now()) - INTERVAL number MINUTE AS t, concat('s', toString(number % 7)) AS k, toFloat64(number) AS v FROM numbers(70) ORDER BY t"], time_from: "now-2h", min_interval: null, max_data_points: 100 }],
  expressions: [{ ref: "B", kind: "reduce", input: "A", function: "last", mode: "strict" }, { ref: "C", kind: "threshold", input: "B", steps: [{ severity: "warning", is: "above", values: [40] }] }],
  condition: "C", fire_after: null, keep_firing_for: null, if_no_data: "error", if_error: "error", notify: [{ after: "0m", channels: ["portal-oncall"] }],
});

export const cases = [
  {
    id: "B742",
    name: "a change of the kind keeps the ref and the input, Reduce and Resample keep the function, a change to Math writes $<input>",
    server: "alerts",
    async run(t) {
      const p = await openNew(t);
      await p.click(p.tid("alert-add-reduce"));
      await p.waitSel(p.tid("alert-expression-B"));
      await p.select(p.tid("alert-expression-B-function"), "max");
      await sleep(300);
      await p.select(p.tid("alert-expression-B-kind"), "resample");
      await sleep(300);
      let d = await jsonDraft(p);
      t.eq([d.expressions[0].ref, d.expressions[0].kind, d.expressions[0].input, d.expressions[0].function], ["B", "resample", "A", "max"], "Resample keeps the ref, the input and the function");
      await builderView(p);
      await p.select(p.tid("alert-expression-B-kind"), "math");
      await sleep(300);
      d = await jsonDraft(p);
      t.eq(d.expressions[0], { ref: "B", kind: "math", expression: "$A" }, "Math writes $<input>");
    },
  },

  {
    id: "B743",
    name: "Reduce and Resample: the functions Last to Count with no Sum and no Median, the modes with no pressed segment at first, Window with 5m",
    server: "alerts",
    async run(t) {
      const p = await openNew(t);
      await p.click(p.tid("alert-add-reduce"));
      await p.waitSel(p.tid("alert-expression-B-function"));
      const fns = await p.eval(`[...document.querySelectorAll('[data-testid="alert-expression-B-function"] option')].filter((o) => o.value).map((o) => [o.value, o.textContent])`);
      t.eq(fns, [["last", "Last"], ["mean", "Mean"], ["min", "Min"], ["max", "Max"], ["total", "Total"], ["count", "Count"]], "the functions");
      t.eq(await p.eval(`[...document.querySelectorAll('[data-testid="alert-expression-B-mode"] button')].map((b) => [b.textContent, b.getAttribute("aria-pressed")])`), [["Strict", "false"], ["Drop non-numeric", "false"]], "the modes with no pressed segment");
      await p.clickText(`${p.tid("alert-expression-B-mode")} button`, "Drop non-numeric");
      await p.select(p.tid("alert-expression-B-function"), "total");
      await sleep(300);
      let d = await jsonDraft(p);
      t.eq([d.expressions[0].mode, d.expressions[0].function], ["drop_non_numeric", "total"], "the mode and Total write their values");
      await builderView(p);
      await p.click(p.tid("alert-add-resample"));
      await p.waitSel(p.tid("alert-expression-C-window"));
      t.eq(await p.attr(p.tid("alert-expression-C-window"), "placeholder"), "5m", "the Window shows 5m");
      await p.fill(p.tid("alert-expression-C-window"), "10m");
      await sleep(400);
      d = await jsonDraft(p);
      t.eq(d.expressions[1].window, "10m", "the Window writes window");
    },
  },

  {
    id: "B744",
    name: "Math: one field of 1,024 bytes, the help with the earlier refs, the operators and the 9 functions by aria-describedby, the error of the server for '$A +'",
    server: "alerts",
    async run(t) {
      const p = await openNew(t);
      await p.click(p.tid("alert-add-math"));
      await p.waitSel(p.tid("alert-expression-B-math"));
      t.eq(await p.attr(p.tid("alert-expression-B-math"), "maxlength"), "1024", "1,024 at most");
      const help = await p.eval(`(() => { const ids = document.querySelector('[data-testid="alert-expression-B-math"]').getAttribute("aria-describedby").split(" "); return ids.map((id) => document.getElementById(id)?.textContent || "").join(" | "); })()`);
      t.assert(help.includes("Earlier refs: $A.") && help.includes("Functions: abs ceil floor round log is_nan is_inf is_null is_number."), "the help by aria-describedby: " + help);
      await p.fill(p.tid("alert-expression-B-math"), "$A +");
      await sleep(2200);
      await p.idle();
      const err = await textOf(p, `${p.tid("alert-expression-B")} .ab-problems`);
      t.assert(/bad_format/.test(err || ""), "the error of the server with bad_format: " + err);
      await setJson(p, { format_version: 1, queries: [{ ref: "A", min_interval: null }], expressions: [{ ref: "B", kind: "math", expression: "$A" }, { ref: "C", kind: "math", expression: "1" }], notify: [{}] });
      await builderView(p);
      t.assert((await textOf(p, `${p.tid("alert-expression-B")} .ab-math-help`)).startsWith("Earlier refs: $A."), "the earlier refs of B");
      t.assert((await textOf(p, `${p.tid("alert-expression-C")} .ab-math-help`)).startsWith("Earlier refs: $A $B."), "the earlier refs of C");
    },
  },

  {
    id: "B746",
    name: "the condition radio: active on the Threshold only, the tooltip and the name of another card, an input lists the earlier refs, a later ref shows '<ref> (not earlier)'",
    server: "alerts",
    async run(t) {
      const p = await openNew(t);
      await setJson(p, { format_version: 1, queries: [{ ref: "A", min_interval: null }], expressions: [{ ref: "B", kind: "reduce", input: "C" }, { ref: "C", kind: "threshold", input: "A", steps: [{}] }], notify: [{}] });
      await builderView(p);
      t.eq(await p.attr(p.tid("alert-expression-B-condition"), "aria-label"), "Alert condition: B, not possible: not a Threshold", "the name on another card");
      t.eq(await p.attr(p.tid("alert-expression-B-condition"), "aria-disabled"), "true", "not active on another card");
      t.eq(await p.eval(`document.querySelector('[data-testid="alert-expression-B-condition"]').closest("label").getAttribute("data-tooltip")`), "Only the Threshold can be the condition: its levels give the severity.", "the tooltip");
      await p.click(p.tid("alert-expression-C-condition"));
      await sleep(300);
      const d = await jsonDraft(p);
      t.eq(d.condition, "C", "the radio of the Threshold writes condition");
      await builderView(p);
      const opts = await p.eval(`[...document.querySelector('[data-testid="alert-expression-B-input"], [data-testid="alert-expression-B"] .ab-input select').querySelectorAll("option")].map((o) => o.textContent)`);
      t.assert(opts.includes("A") && opts.includes("C (not earlier)"), "the inputs: the earlier refs and a later ref: " + JSON.stringify(opts));
    },
  },

  {
    id: "B748",
    name: "Evaluation and Failures: Every with '<min> to 7d', Fire after and Keep firing for with None and a field that is not active, the two selects with 'Choose…' and the four values with their help",
    server: "alerts",
    async run(t) {
      const p = await openNew(t);
      t.eq(await textOf(p, `${p.tid("alert-group-evaluation")} .field__hint`), "5s to 7d", "Every says '<min interval> to 7d'");
      // The segments of None and After are beside the field of the duration, which has the test id.
      const seg = (testid) => p.eval(`[...document.querySelector('[data-testid="${testid}"]').closest(".ab-none").querySelectorAll(".seg button")].map((b) => [b.textContent, b.getAttribute("aria-pressed")])`);
      const segClick = (testid, label) => p.eval(`[...document.querySelector('[data-testid="${testid}"]').closest(".ab-none").querySelectorAll(".seg button")].find((b) => b.textContent === ${JSON.stringify(label)}).click()`);
      t.eq(await seg("alert-fire-after"), [["None", "false"], ["After", "false"]], "Fire after with no pressed segment");
      t.eq(await seg("alert-keep-firing"), [["None", "false"], ["For", "false"]], "Keep firing for with no pressed segment");
      await segClick("alert-fire-after", "None");
      await sleep(300);
      let d = await jsonDraft(p);
      t.eq(d.fire_after, null, "None writes null");
      await builderView(p);
      t.eq(await p.eval(`document.querySelector('[data-testid="alert-fire-after"]').disabled`), true, "the field is not active with None");
      await segClick("alert-fire-after", "After");
      await p.fill(p.tid("alert-fire-after"), "3m");
      await sleep(400);
      d = await jsonDraft(p);
      t.eq(d.fire_after, "3m", "After writes the duration");
      await builderView(p);
      for (const id of ["alert-if-no-data", "alert-if-error"]) {
        const o = await p.eval(`[...document.querySelectorAll('[data-testid="${id}"] option')].map((x) => [x.value, x.textContent])`);
        t.eq(o, [["", "Choose…"], ["error", "Show Error"], ["firing", "Fire"], ["ok", "Count as OK"], ["keep_state", "Keep the last state"]], `the values of ${id}`);
        t.eq(await p.eval(`document.querySelector('[data-testid="${id}"]').value`), "", "no preselection");
      }
      t.eq((await textsOf(p, `${p.tid("alert-options")} .ab-help dt`)), ["Show Error", "Fire", "Count as OK", "Keep the last state"], "the four help lines");
    },
  },

  {
    id: "B749",
    name: "Notify: On and Off for a new alert, the switch of a saved alert sends the control route at once, Step <k> with After, 'Add a destination' with the fixed channels, Add step not active at 4, ops-pager dashed",
    server: "alerts",
    timeout: 180000,
    async run(t) {
      const p = await openNew(t);
      t.eq(await p.eval(`[...document.querySelectorAll('[data-testid="alert-enabled"] button')].map((b) => [b.textContent, b.getAttribute("aria-pressed")])`), [["On", "false"], ["Off", "false"]], "On and Off with no pressed segment");
      t.eq([await p.attr(p.tid("alert-step-1-after"), "placeholder"), await p.attr(p.tid("alert-step-1"), "aria-label")], ["0m", "Step 1"], "Step 1 with After 0m");
      await p.click(p.tid("alert-add-destination-1"));
      await p.waitSel(p.tid("alert-add-area-1"));
      const choices = await p.eval(`[...document.querySelectorAll('[data-testid="alert-add-area-1"] [data-testid="alert-add-channel"]')].map((o) => o.dataset.name)`);
      // The fixture has four fixed channels and four bots (lib/alerts.mjs). The area lists the channels of GET /api/channels with the role fixed: the four channels
      // and the bot `alerts-bot`, which has a lock. The three bots with no lock are in the group Bots.
      const fixed = (await alertApi(t.server).channels()).json.items.filter((c) => c.role === "fixed").map((c) => c.name).sort();
      t.eq(choices.sort(), fixed, "the fixed channels of GET /api/channels in the area Add a destination");
      t.assert(["billing-webhook", "ops-telegram", "portal-oncall", "team-discord"].every((n) => choices.includes(n)), "the four fixed channels are in the list");
      await p.click(p.tid("alert-add-cancel"));
      for (let i = 0; i < 3; i++) await p.click(p.tid("alert-step-add"));
      await p.waitSel(p.tid("alert-step-4"));
      t.eq([await p.attr(p.tid("alert-step-add"), "aria-disabled"), await tipOf(p, p.tid("alert-step-add"))], ["true", "4 steps at most"], "Add step at 4");
      t.eq(await p.attr(p.tid("alert-step-2-after"), "placeholder"), "15m", "a later step shows 15m");
      // ops-pager: the alert of the folder reports shows a dashed chip.
      const q = await openAlert(t, "report-pager", { width: 1500, height: 1100 });
      await waitBuilder(q);
      t.eq(await q.eval(`(() => { const c = [...document.querySelectorAll('[data-testid="alert-step-1-channels"] .ab-chip--unknown')]; return c.map((x) => x.getAttribute("data-tooltip")); })()`), ["ops-pager: not in hune.hcl"], "ops-pager as a dashed chip");
      // A saved alert: the switch sends the control route at once, also with changes, and the next Save keeps enabled.
      await prepareMetrics(t.ch);
      await setValues(t.ch, [["notif", "x", 1]]);
      const a = alertApi(t.server);
      await a.createFolder("notif", "Notify");
      t.eq((await a.create("notif", alertDoc({ uid: "notif-a", title: "Notify A", sql: metricSql("notif"), steps: [{ severity: "warning", is: "above", values: [10] }], notify: [{ after: "0m", channels: ["portal-oncall"] }] }))).status, 201, "notif-a");
      try {
        const r = await openAlert(t, "notif-a", { width: 1500, height: 1100 });
        await waitBuilder(r);
        await r.fill(r.tid("alert-title"), "Notify A changed");
        await sleep(400);
        await r.click(`${r.tid("alert-options")} input[data-testid="alert-enabled"], ${r.tid("alert-options")} [data-testid="alert-enabled"] input`);
        await r.waitFor(`document.querySelectorAll('[data-testid="alert-enabled"]').length > 0 && ${JSON.stringify(true)}`);
        await r.waitFor(`!!performance.getEntriesByType("resource").find((e) => e.name.endsWith("api/alerts/notif-a/control"))`, { what: "the control route" });
        await sleep(800);
        t.eq((await a.get("notif-a")).json.document.enabled, false, "the switch disabled the alert at once");
        await r.click(r.tid("alert-save"));
        await waitNotice(r, /^Saved as version 3\.$/);
        const g = await a.get("notif-a");
        t.eq([g.json.document.enabled, g.json.document.title], [false, "Notify A changed"], "the next Save keeps enabled");
      } finally {
        const g = await a.get("notif-a");
        if (g.status === 200) await a.del("notif-a", g.etag);
        await a.call("DELETE", "api/folders/notif");
      }
    },
  },

  {
    id: "B790",
    name: "removals and the focus: Remove expression with its notice, Remove step with its notice, Remove <name> from step <k>; after an add the focus is on the new item, after a removal on Add",
    server: "alerts",
    async run(t) {
      const p = await openNew(t);
      await p.click(p.tid("alert-add-reduce"));
      await p.waitSel(p.tid("alert-expression-B"));
      t.eq(await focusId(p), "alert-expression-B-kind", "after an add, the focus is on the first control of the new card");
      await clearNotices(p);
      t.eq(await p.attr(p.tid("alert-expression-B-remove"), "aria-label"), "Remove expression B", "Remove expression <ref>");
      await p.click(p.tid("alert-expression-B-remove"));
      await waitNotice(p, /^Expression B removed\.$/);
      t.eq(await focusId(p), "alert-add-reduce", "after a removal, the focus is on Add of the same kind");
      await p.click(p.tid("alert-step-add"));
      await p.waitSel(p.tid("alert-step-2"));
      t.eq(await focusId(p), "alert-step-2-after", "after Add step, the focus is on After of the new step");
      await clearNotices(p);
      t.eq(await p.attr(p.tid("alert-step-2-remove"), "aria-label"), "Remove step 2", "Remove step <k>");
      await p.click(p.tid("alert-step-2-remove"));
      await waitNotice(p, /^Step 2 removed\.$/);
      t.eq(await focusId(p), "alert-step-add", "after a removal of a step, the focus is on Add step");
      await p.click(p.tid("alert-add-destination-1"));
      await p.click(`${p.tid("alert-add-area-1")} [data-testid="alert-add-channel"][data-name="portal-oncall"]`);
      await p.waitFor(`document.querySelector('[data-testid="alert-step-1-channels-0-remove"]')?.textContent === "Remove portal-oncall from step 1"`, { what: "the chip with Remove <name> from step <k>" });
      t.eq(await focusId(p), "alert-add-destination-1", "after an add, the focus is on Add a destination of the step");
      await p.click(p.tid("alert-step-1-channels-0-remove"));
      await sleep(300);
      t.eq(await focusId(p), "alert-add-destination-1", "after the removal of an item, the focus is on Add a destination of the step");
    },
  },

  {
    id: "B733",
    name: "the chart of a new alert: 'No values yet', 'Values' and 'the Dry run shows the series here'; after a Dry run of a time series query, the title and 'Dry run at <HH:MM:SS> UTC, not stored'",
    server: "alerts",
    timeout: 120000,
    async run(t) {
      const p = await openNew(t, "web");
      t.eq([await textOf(p, ".ws-chart__head .panel__title"), await textOf(p, ".ws-chart__head .card__head-note"), await textOf(p, `${p.tid("alert-chart")} .muted-note`)], ["Values", "the Dry run shows the series here", "No values yet"], "the chart of a new alert");
      await setJson(p, seriesDraft("dry-series"));
      await sleep(1500);
      await p.click(p.tid("alert-dry-run"));
      await p.waitFor(`/^Dry run at \\d\\d:\\d\\d:\\d\\d UTC, not stored$/.test(document.querySelector(".ws-chart__head .card__head-note")?.textContent || "")`, { what: "the note of the Dry run", timeout: 30000 });
      t.eq(await textOf(p, ".ws-chart__head .panel__title"), "Query A", "the title of the chart of the Dry run");
      t.assert((await p.count(`${p.tid("alert-chart")} canvas`)) > 0, "the chart draws");
    },
  },

  {
    id: "B738",
    name: "the eye: 'Hide query <ref> in the chart of the Dry run'; the JSON does not change and the page sends no request; the chart of the Dry run drops the query",
    server: "alerts",
    timeout: 120000,
    async run(t) {
      const p = await openNew(t, "web");
      await setJson(p, seriesDraft("eye-one"));
      await sleep(1500);
      await p.click(p.tid("alert-dry-run"));
      await p.waitFor(`/^Dry run at /.test(document.querySelector(".ws-chart__head .card__head-note")?.textContent || "")`, { what: "the chart of the Dry run", timeout: 30000 });
      const before = await p.eval(`document.querySelector('${JSON_AREA}').value`);
      await builderView(p);
      const eye = `[data-testid="alert-builder"] .ab-section [aria-label="Hide query A in the chart of the Dry run"], [data-testid="alert-builder"] .ab-section [data-tooltip="Hide query A in the chart of the Dry run"]`;
      t.assert(await p.exists(eye), "the eye with its name");
      const n = p.requests.length;
      await p.click(eye);
      await p.waitFor(`document.querySelector('[data-testid="alert-chart"] .muted-note')?.textContent === "No values yet"`, { what: "the chart drops the query" });
      t.eq(p.requests.slice(n).filter((r) => /api\//.test(r.url)).length, 0, "no request");
      t.eq(await jsonDraft(p).then((d) => JSON.stringify(d, null, 2)), before, "the JSON does not change");
    },
  },

  {
    id: "B757",
    name: "the chart of the Dry run: 5 series of the query that feeds the condition with '+<n> series'; for a saved alert in the result card; the eye removes the query with no request; 'on an older draft'",
    server: "alerts",
    timeout: 180000,
    async run(t) {
      const a = alertApi(t.server);
      await a.createFolder("dryc", "Dry chart");
      t.eq((await a.create("dryc", seriesDraft("dry-chart"))).status, 201, "a saved alert with a time series query");
      try {
        const p = await openAlert(t, "dry-chart", { width: 1500, height: 1100 });
        await waitBuilder(p);
        await p.click(p.tid("alert-dry-run"));
        await p.waitSel(`${p.tid("alert-dry-run-result")} .ab-dry__chart canvas`, { timeout: 30000 });
        const key = await textsOf(p, `${p.tid("alert-dry-run-result")} .ab-dry__chart .chartCore__legendItem`);
        t.eq(key.length, 6, "5 series and '+<n> series': " + JSON.stringify(key));
        t.eq(key[5], "+2 series", "+2 series");
        t.assert(await p.exists(`${p.tid("alert-chart")} canvas`), "the workspace chart keeps the stored values");
        // The eye removes the query from the chart with no request.
        const before = p.requests.length;
        await p.click(`[data-testid="alert-builder"] .ab-section [aria-label="Hide query A in the chart of the Dry run"], [data-testid="alert-builder"] .ab-section [data-tooltip="Hide query A in the chart of the Dry run"]`);
        await p.waitFor(`document.querySelector('[data-testid="alert-dry-run-result"] .ab-dry__chart').hidden`, { what: "the chart goes" });
        t.eq(p.requests.slice(before).filter((r) => /api\//.test(r.url)).length, 0, "no request");
        // A change of the draft: the chip says "on an older draft".
        await p.fill(p.tid("alert-title"), "Dry chart changed");
        await sleep(500);
        t.assert(/on an older draft/.test(await tipOf(p, p.tid("alert-dry-run-chip"))), "on an older draft: " + (await tipOf(p, p.tid("alert-dry-run-chip"))));
      } finally {
        const g = await a.get("dry-chart");
        if (g.status === 200) await a.del("dry-chart", g.etag);
        await a.call("DELETE", "api/folders/dryc");
      }
    },
  },

  {
    id: "B775",
    name: "an alert of a read-only instance: no badge, no lock and no word Read-only, no Disable, Delete or Save, Silence stays, the facts 'disabled' with no file name; on the card, no lock, no Disable and Silence only, one Disabled segment over the period",
    server: "alertsro",
    async run(t) {
      const p = await openAlert(t, "nightly-export", { width: 1400, height: 1000 });
      await p.waitSel(p.tid("alert-title-row"));
      t.eq(await readOnlyMarks(p), [], "no badge, no lock and no word Read-only");
      t.eq(await p.exists(`${p.tid("alert-title-row")} .ro-badge`), false, "no ro-badge in the title row");
      t.eq(await p.exists(`${p.tid("alert-title-row")} .amark[aria-label^="Read-only file"]`), false, "no lock in the title row");
      t.eq([await p.exists(p.tid("alert-control")), await p.exists(p.tid("alert-delete")), await p.exists(p.tid("alert-save")), await p.exists(p.tid("alert-silence"))], [false, false, false, true], "no Disable, Delete or Save; Silence stays");
      await waitChart(p, "alert-chart");
      await p.waitFor(`!!document.querySelector('[data-testid="alert-strip"]').dataset.spans`, { what: "the strip" });
      t.eq((await p.eval(`JSON.parse(document.querySelector('[data-testid="alert-strip"]').dataset.spans)`)).map((s) => s.kind), ["disabled"], "one Disabled segment over the period");
      const q = await openAlerts(t, "?open=reports");
      await q.waitSel(q.tid("alert-card-nightly-export"));
      const cells = await cardCells(q, "nightly-export");
      t.assert(cells.length === 4 && cells[0].v === "-" && cells.every((c) => !/\.alert\.json/.test(c.tip)), "the line: no value, no file name: " + JSON.stringify(cells));
      const card = q.tid("alert-card-nightly-export");
      t.eq(await q.exists(`${card} .acard__acts .amark`), false, "no lock on the card");
      t.eq(await q.eval(`(() => { const a = document.querySelector('[data-testid="alert-card-nightly-export"] .acard__acts'); return [...a.children].map((e) => e.dataset.testid ? e.dataset.testid.replace("alert-card-nightly-export-", "") : "other"); })()`), ["silence"], "Silence only: Disable is not drawn");
      t.eq([await q.exists(`${card} .ro-badge`), await q.exists(`${card} [data-testid$="-control"]`)], [false, false], "no badge and no Disable, dimmed or not");
      t.eq(await readOnlyMarks(q), [], "no read-only mark on the list");
    },
  },

  {
    id: "B783",
    name: "the draw: the page of the fixture draws soon after the list answer, a chart draws when it comes near the view, the charts in view share one y gutter, at most 4 chart reads at a time and no 503",
    server: "alerts",
    async run(t) {
      const times = [];
      for (let i = 0; i < 5; i++) {
        const p = await t.page({ width: 1400, height: 900 });
        await p.goto(t.url("alerts?open=api"));
        await p.waitSel(p.tid("alert-card-api-latency"));
        const ms = await p.eval(`(() => { const list = performance.getEntriesByType("resource").find((e) => e.name.includes("api/alerts?limit=500")); return performance.now() - list.responseEnd; })()`);
        times.push(Math.round(ms));
        await p.idle();
        if (i === 0) {
          // At most 4 chart reads at a time, and no 503.
          await sleep(1500);
          const reads = p.requests.filter((r) => /api\/(alert-values|alerts\/[a-z0-9-]+\/(values|runs))\?/.test(r.url));
          const at = (r) => reads.filter((o) => o.t <= r.t && (o.end ?? Infinity) > r.t).length;
          t.assert(reads.length >= 2, "the chart reads: " + reads.length);
          t.assert(Math.max(...reads.map(at)) <= 4, "at most 4 chart reads at a time");
          t.eq(reads.filter((r) => r.status === 503).length, 0, "no 503");
          // A far chart draws only when it comes near the view: the group web is far down and closed... the card charts of api below the fold.
          const far = await p.eval(`(() => { const boxes = [...document.querySelectorAll('[data-testid^="alert-card-"][data-testid$="-chart"]')]; return boxes.map((b) => [b.getBoundingClientRect().top > innerHeight * 2, !!b.dataset.chart]); })()`);
          t.assert(far.every(([isFar, drawn]) => !isFar || !drawn), "a chart far below the view does not draw: " + JSON.stringify(far));
          const gutters = await p.eval(`[...document.querySelectorAll(".achart [data-plot]")].filter((e) => { const r = e.getBoundingClientRect(); return r.top < innerHeight && r.bottom > 0; }).map((e) => Number(e.dataset.plot.split(" ")[0]))`);
          t.assert(gutters.length >= 2 && new Set(gutters).size === 1, "the charts in view share one y gutter: " + JSON.stringify(gutters));
        }
        await p.close();
      }
      times.sort((a, b) => a - b);
      t.note(`the draw after the list answer: ${times.join(", ")} ms (minimum ${times[0]} ms)`);
      t.assert(times[0] <= 300, `the page draws in 300 ms or less after the list answer (minimum of 5 loads): ${times.join(", ")}`);
    },
  },
];
