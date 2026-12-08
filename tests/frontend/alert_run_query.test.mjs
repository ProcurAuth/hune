// SPDX-License-Identifier: MIT OR Apache-2.0
// Run query of the alert builder (30a.14, 30.12a): the model (the strip, the rows note, the chart condition, the refusal text, the states and the
// rights rule), the body of the call, the call of the api, and the DOM of the button and of the result card. The harness of
// tests/alert-builder/ and the browser case run the same page in Chrome.
import test from "node:test";
import assert from "node:assert/strict";
import { byId, installFakeDom } from "./fake_dom.mjs";
import "./session_cells.mjs";
import * as M from "../../web/js/alert/builder_model.js";

installFakeDom();
const { createRunQuery } = await import("../../web/js/alert/run_query.js");

// --- the model -----------------------------------------------------------------------------------------------------------------------

const answer = (over = {}) => ({
  ref: "A", source: "prod", ran_at: "2026-12-07T09:14:07.000Z", duration_ms: 118, result: "ok", code: null, reason: null, source_message: null,
  from_ms: 1, to_ms: 2, limits: { max_rows: 100000, max_duration_ms: 60000 }, row_count: 3, truncated: false,
  frame: {
    query_id: "q", rows: 3,
    columns: [{ name: "time", type: "DateTime", kind: "time" }, { name: "pipeline", type: "String", kind: "text" }, { name: "lag", type: "Float64", kind: "number" }],
    values: [[1796634000, 1796634000, 1796634060], ["ingest", "index", "ingest"], [12, 1234.5, null]],
  },
  ...over,
});

test("the body has the uid of a saved alert or the folder of a new alert, and the query, never both", () => {
  const query = { ref: "A", source: "prod" };
  assert.deepEqual(M.runQueryBody({ uid: "late", folder: "sales", query }), { uid: "late", query });
  assert.deepEqual(M.runQueryBody({ uid: null, folder: "sales", query }), { folder: "sales", query });
  for (const body of [M.runQueryBody({ uid: "late", query }), M.runQueryBody({ folder: "f", query })]) assert.equal(["uid", "folder"].filter((k) => k in body).length, 1);
});

test("the strip says the rows, the time, the source and the query with the time of the run in UTC", () => {
  assert.deepEqual(M.runStrip(answer({ row_count: 42 })), { rows: "42 rows", time: "118 ms", source: "prod", at: "query A, 09:14:07 UTC" });
  assert.equal(M.runStrip(answer({ row_count: 4812, duration_ms: 1400 })).rows, "4,812 rows");
  assert.equal(M.runStrip(answer({ row_count: 4812, duration_ms: 1400 })).time, "1.4 s");
  assert.equal(M.runStrip(answer({ row_count: 1 })).rows, "1 row");
});

test("the note under the table: Showing 50 of N when the result has more rows than the table, else All N rows shown", () => {
  assert.equal(M.runRowsNote(answer({ row_count: 4812 }), 50), "Showing 50 of 4,812 rows");
  assert.equal(M.runRowsNote(answer({ row_count: 42 }), 42), "All 42 rows shown.");
  assert.equal(M.runRowsNote(answer({ row_count: 51 }), 50), "Showing 50 of 51 rows");
  assert.equal(M.runRowsNote(answer({ row_count: 50 }), 50), "All 50 rows shown.");
  assert.equal(M.runRowsNote(answer({ row_count: 1 }), 1), "All 1 row shown.");
  assert.equal(M.runRowsNote(answer({ row_count: 0 }), 0), "The query gave no rows.");
});

test("the table draws 50 rows at most, formats time in UTC and numbers with separators, and aligns the number columns", () => {
  const t = M.runTable(answer().frame);
  assert.deepEqual(t.columns, [{ name: "time", num: false }, { name: "pipeline", num: false }, { name: "lag", num: true }]);
  assert.deepEqual(t.rows[0], ["2026-12-07 09:00:00", "ingest", "12"]);
  assert.deepEqual(t.rows[1], ["2026-12-07 09:00:00", "index", "1,234.5"]);
  assert.equal(t.rows[2][2], "null");
  const many = { columns: [{ name: "n", kind: "number" }], values: [Array.from({ length: 1000 }, (_, i) => i)], rows: 1000 };
  const big = M.runTable(many);
  assert.equal(big.rows.length, 50);
  assert.equal(big.shown, 50);
  assert.equal(big.total, 1000);
  assert.equal(M.cellText("number", "nan"), "NaN");
  assert.equal(M.cellText("number", "-inf"), "-Inf");
  assert.equal(M.cellText("time", 1796634000.25), "2026-12-07 09:00:00.250");
});

test("the tab Chart needs a time column and a number column, and a row", () => {
  assert.equal(M.runCanChart(answer().frame), true);
  const noTime = { columns: [{ name: "a", kind: "text" }, { name: "n", kind: "number" }], values: [["x"], [1]], rows: 1 };
  const noNumber = { columns: [{ name: "t", kind: "time" }, { name: "a", kind: "text" }], values: [[1], ["x"]], rows: 1 };
  const empty = { columns: [{ name: "t", kind: "time" }, { name: "n", kind: "number" }], values: [[], []], rows: 0 };
  assert.equal(M.runCanChart(noTime), false);
  assert.equal(M.runCanChart(noNumber), false);
  assert.equal(M.runCanChart(empty), false);
  assert.equal(M.runCanChart(null), false);
});

test("the line under the chart names the columns that it draws and the columns that make the lines", () => {
  assert.equal(M.runChartNote(answer().frame), "The chart draws the column time and the column lag, one line for each value of pipeline.");
  const two = { columns: [{ name: "t", kind: "time" }, { name: "a", kind: "number" }, { name: "b", kind: "number" }, { name: "x", kind: "text" }, { name: "y", kind: "text" }] };
  assert.equal(M.runChartNote(two), "The chart draws the column t and the columns a and b, one line for each combination of values of x and y.");
  const plain = { columns: [{ name: "t", kind: "time" }, { name: "a", kind: "number" }, { name: "b", kind: "number" }, { name: "c", kind: "number" }] };
  assert.equal(M.runChartNote(plain), "The chart draws the column t and the columns a, b and c, one line for each of these columns.");
  assert.equal(M.runChartNote({ columns: [{ name: "t", kind: "time" }, { name: "a", kind: "number" }] }), "The chart draws the column t and the column a.");
  assert.equal(M.runChartNote({ columns: [{ name: "a", kind: "number" }] }), "");
});

test("the limits note takes the numbers from the limits of the answer", () => {
  assert.equal(M.runLimitsNote({ max_rows: 100000, max_duration_ms: 60000 }), "The query runs with the limits of the source: 100,000 rows, 1 minute. Dry run checks the conditions on this result.");
  assert.equal(M.runLimitsNote({ max_rows: 5000, max_duration_ms: 30000 }), "The query runs with the limits of the source: 5,000 rows, 30 seconds. Dry run checks the conditions on this result.");
  assert.equal(M.runLimitsNote({ max_rows: 10, max_duration_ms: 120000 }).includes("2 minutes"), true);
  assert.equal(M.runLimitsNote(null), "");
});

test("a refusal gives the text of the source when the answer has one, else the fixed reason, with the code", () => {
  const withText = M.runRefusal(answer({ result: "failed", code: "query_error", reason: "Query A failed: query_error", source_message: "Unknown identifier `x`" }));
  assert.deepEqual(withText, { head: "Refused: query A failed.", detail: "Source prod said: Unknown identifier `x`", code: "query_error" });
  const noText = M.runRefusal(answer({ result: "failed", code: "evaluation_timeout", reason: "Query A failed: evaluation_timeout", source_message: null }));
  assert.deepEqual(noText, { head: "Refused: query A failed.", detail: "Query A failed: evaluation_timeout", code: "evaluation_timeout" });
  assert.equal(M.runRefusal(answer({ result: "failed", code: "x", reason: "r", source_message: "" })).detail, "r");
});

test("the states: running, result, refusal, error, and nothing", () => {
  assert.equal(M.runState({ running: null, answer: null, error: null }), "");
  assert.equal(M.runState({ running: { ref: "A" }, answer: null, error: null }), "running");
  assert.equal(M.runState({ running: { ref: "A" }, answer: answer(), error: null }), "result", "the old result stays while a run goes on");
  assert.equal(M.runState({ running: null, answer: answer(), error: null }), "result");
  assert.equal(M.runState({ running: null, answer: answer({ result: "failed" }), error: null }), "refused");
  assert.equal(M.runState({ running: null, answer: answer(), error: { text: "x" } }), "error");
});

test("the rights rule: no button in read mode, not active without source.query, with the tooltip that names the source", () => {
  const q = { ref: "A", source: "prod" };
  assert.deepEqual(M.runQueryButton({ canWrite: false, query: q, sources: [{ id: "prod" }] }), { drawn: false, active: false, tip: "" });
  const ok = M.runQueryButton({ canWrite: true, query: q, sources: [{ id: "prod" }] });
  assert.equal(ok.drawn && ok.active, true);
  assert.equal(ok.tip, "Run query: runs this query on its source and shows the rows. No condition, no run record, no message.");
  assert.deepEqual(M.runQueryButton({ canWrite: true, query: q, sources: [{ id: "logs" }] }), { drawn: true, active: false, tip: "Run query needs source.query on prod" });
  assert.equal(M.runQueryButton({ canWrite: true, query: q, sources: null }).active, true, "the list of sources is not loaded yet: the server decides");
  assert.equal(M.runQueryButton({ canWrite: true, query: { ref: "A" }, sources: [] }).active, true, "a query with no source: the server gives the Required problem");
  const busy = M.runQueryButton({ canWrite: true, query: q, sources: [{ id: "prod" }], running: true });
  assert.equal(busy.active, false);
  assert.equal(busy.busy, true);
});

test("the error texts: 403 with the action, ceiling, busy with the retry time, no answer, and the invalid document", () => {
  const at = { ref: "A", source: "prod" };
  assert.equal(M.runQueryErrorText({ code: "forbidden", extra: { action: "source.query" } }, at), "Refused: you have no source.query on prod (query A). Run query shows values that a panel shows: it needs the same right.");
  assert.equal(M.runQueryErrorText({ code: "forbidden", extra: { action: "alert.write" } }, at), "Refused: you have no alert.write on this alert.");
  assert.equal(M.runQueryErrorText({ code: "ceiling_exceeded", extra: {} }, at), "Refused: the query passed a ceiling of your source.query grant.");
  assert.equal(M.runQueryErrorText({ code: "server_busy", extra: { retry_after: "2" } }, at), "The server runs its most queries now. Try again in 2 s.");
  assert.equal(M.runQueryErrorText({ code: "server_busy", extra: {} }, at), "The server runs its most queries now. Try again in 1 s.");
  assert.equal(M.runQueryErrorText({ code: "invalid_document", extra: { errors: [{}, {}] } }, at), "Refused: the server found 2 problems in query A.");
  assert.equal(M.runQueryErrorText({ code: "invalid_document", extra: { errors: [{}] } }, at), "Refused: the server found 1 problem in query A.");
  assert.equal(M.runQueryErrorText({ code: "read_only_store", extra: {} }, at), "Refused: the alert is a read-only file.");
  assert.equal(M.runQueryErrorText({ code: "network_error", status: 0, extra: {} }, at), "Run query failed: no answer from the server.");
  assert.equal(M.runQueryErrorText({ code: "pdp_unavailable", status: 503, extra: {} }, at), "The access check does not answer. Try again in a moment.");
  assert.equal(M.runQueryErrorText({ code: "bad_request", status: 400, extra: {} }, at), "The request failed: bad_request.");
});

test("the errors of a 422 go to the pointers of the query in the draft", () => {
  const errors = [{ pointer: "/query/sql", code: "missing_member" }, { pointer: "/query/source", code: "bad_reference" }, { pointer: "/query", code: "x" }, { pointer: "/other", code: "y" }];
  assert.deepEqual(M.queryProblems(errors, 2).map((e) => e.pointer), ["/queries/2/sql", "/queries/2/source", "/queries/2", "/other"]);
});

// --- the DOM -------------------------------------------------------------------------------------------------------------------------

function make({ canWrite = true, sources = [{ id: "prod" }], draft, run, chart = true } = {}) {
  const d = draft || { unit: "suffix:s", queries: [{ ref: "A", source: "prod", format: "time_series", sql: ["SELECT 1"] }, { ref: "B", source: "other", format: "table", sql: ["SELECT 2"] }] };
  const calls = { flush: 0, problems: [], run: [], chart: [] };
  const ctx = {
    runState: { answer: null, error: null, running: null, tab: "table", controller: null, repaint: () => {} },
    host: chart ? { chart: { draw: (node, input) => calls.chart.push(input) } } : {},
    api: { runQuery: async (body, signal) => { calls.run.push({ body, signal }); return run ? run(body) : answer(); } },
    canWrite, isNew: false, uid: "late", folder: () => "sales", draft: () => d, sources: () => sources,
    flush: () => { calls.flush += 1; },
    showQueryProblems: (index, errors) => calls.problems.push({ index, errors }),
  };
  return { ctx, calls, rq: createRunQuery(ctx) };
}
const tick = () => new Promise((resolve) => setTimeout(resolve, 0));

test("the button has the label Run query, the testid, and a tooltip; read mode has no button", () => {
  const { rq } = make();
  const [button] = rq.buttons(0);
  assert.equal(button.tag, "button");
  assert.ok(button.className.includes("btn btn--sm"));
  assert.equal(button.textContent, "Run query");
  assert.equal(byId(button, "alert-run-query"), null, "the node itself carries the testid");
  assert.equal(button.dataset.testid, "alert-run-query");
  assert.equal(button.getAttribute("aria-disabled"), null);
  assert.ok(button.getAttribute("data-tooltip").startsWith("Run query: runs this query"));
  assert.deepEqual(make({ canWrite: false }).rq.buttons(0), []);
});

test("the button of a query without source.query is drawn, not active, with the tooltip that says what is missing; a click sends nothing", async () => {
  const { rq, calls } = make();
  const [button] = rq.buttons(1);
  assert.equal(button.getAttribute("aria-disabled"), "true");
  assert.equal(button.getAttribute("data-tooltip"), "Run query needs source.query on other");
  assert.equal(button.getAttribute("aria-label"), "Run query needs source.query on other.");
  button.dispatch("click");
  await tick();
  assert.equal(calls.run.length, 0);
  assert.equal(rq.card.hidden, true);
});

test("a click sends the draft text of that query only, with the uid, and draws the result card", async () => {
  const { rq, calls } = make({ run: () => answer({ row_count: 3 }) });
  const [button] = rq.buttons(0);
  button.dispatch("click");
  assert.equal(button.getAttribute("aria-busy"), "true", "running: the button is busy");
  assert.equal(button.getAttribute("aria-disabled"), "true", "running: the button is off");
  assert.equal(rq.card.textContent.includes("Running query A"), true);
  await tick();
  assert.equal(calls.flush, 1, "the text of the editor reaches the draft first");
  assert.deepEqual(calls.run[0].body, { uid: "late", query: { ref: "A", source: "prod", format: "time_series", sql: ["SELECT 1"] } });
  assert.equal(button.getAttribute("aria-busy"), null);
  assert.equal(button.getAttribute("aria-disabled"), null);
  const card = rq.card;
  assert.equal(card.hidden, false);
  assert.equal(byId(card, "run-strip").textContent, "3 rows118 mssource prodquery A, 09:14:07 UTC");
  const table = byId(card, "run-table");
  assert.equal(table.querySelectorAll("tbody tr").length, 3);
  assert.deepEqual(table.querySelectorAll("thead th").map((n) => n.textContent), ["time", "pipeline", "lag"]);
  assert.ok(table.querySelectorAll("thead th")[2].className.includes("num"));
  assert.equal(byId(card, "run-rows-note").textContent, "All 3 rows shown.");
  assert.equal(byId(card, "run-limits").textContent, "The query runs with the limits of the source: 100,000 rows, 1 minute. Dry run checks the conditions on this result.");
  assert.ok(byId(card, "run-tab-chart"), "a time column and a number column give the tab Chart");
});

test("a new alert sends the folder and no uid", async () => {
  const { ctx, calls } = make();
  ctx.isNew = true;
  ctx.uid = null;
  const rq = createRunQuery(ctx);
  rq.buttons(0)[0].dispatch("click");
  await tick();
  assert.deepEqual(Object.keys(calls.run[0].body).sort(), ["folder", "query"]);
  assert.equal(calls.run[0].body.folder, "sales");
});

test("a result with more rows than the table says Showing 50 of N and draws 50 rows", async () => {
  const frame = { query_id: "q", rows: 1000, columns: [{ name: "n", type: "UInt32", kind: "number" }], values: [Array.from({ length: 1000 }, (_, i) => i)] };
  const { rq } = make({ run: () => answer({ row_count: 4812, truncated: true, frame }) });
  rq.buttons(0)[0].dispatch("click");
  await tick();
  assert.equal(byId(rq.card, "run-table").querySelectorAll("tbody tr").length, 50);
  assert.equal(byId(rq.card, "run-rows-note").textContent, "Showing 50 of 4,812 rows");
  assert.equal(byId(rq.card, "run-tab-chart"), null, "no time column: no tab Chart");
});

test("the tab Chart draws the series of the frame with the existing chart of the page", async () => {
  const { rq, calls } = make();
  rq.buttons(0)[0].dispatch("click");
  await tick();
  byId(rq.card, "run-tab-chart").dispatch("click");
  assert.equal(calls.chart.length, 1);
  const input = calls.chart[0];
  assert.equal(input.ref, "A");
  assert.equal(input.unit, "suffix:s");
  assert.deepEqual(input.steps, []);
  assert.deepEqual(input.series.map((s) => s.key), ["pipeline=index", "pipeline=ingest"]);
  assert.equal(byId(rq.card, "run-table"), null);
  assert.equal(byId(rq.card, "run-chart-note").textContent, "The chart draws the column time and the column lag, one line for each value of pipeline.");
  assert.equal(byId(rq.card, "run-tab-chart").getAttribute("aria-selected"), "true");
  byId(rq.card, "run-tab-table").dispatch("click");
  assert.ok(byId(rq.card, "run-table"));
});

test("a refusal of the source is a red callout with the text of the source and the code", async () => {
  const { rq } = make({ run: () => answer({ result: "failed", code: "query_error", reason: "Query A failed: query_error", source_message: "Unknown identifier `lagg_s`", row_count: null, frame: null }) });
  rq.buttons(0)[0].dispatch("click");
  await tick();
  const callout = byId(rq.card, "run-refusal");
  assert.ok(callout.className.includes("ab-callout--error"));
  assert.equal(callout.getAttribute("role"), "alert");
  assert.equal(callout.textContent, "Refused: query A failed.Source prod said: Unknown identifier `lagg_s` query_error");
  assert.equal(rq.card.textContent.includes("Query A, not run"), true);
  assert.equal(rq.card.textContent.includes("Nothing ran past the source: no condition, no run record, no message."), true);
  assert.equal(byId(rq.card, "run-table"), null);
});

test("an HTTP error is the usual error callout; a 422 puts the problems at the places of the query", async () => {
  const { rq, calls } = make({ run: () => { throw Object.assign(new Error("x"), { status: 422, code: "invalid_document", extra: { errors: [{ pointer: "/query/sql", code: "missing_member" }] } }); } });
  rq.buttons(0)[0].dispatch("click");
  await tick();
  assert.equal(byId(rq.card, "run-error").textContent, "Refused: the server found 1 problem in query A.");
  assert.deepEqual(calls.problems, [{ index: 0, errors: [{ pointer: "/queries/0/sql", code: "missing_member" }] }]);
  const busy = make({ run: () => { throw Object.assign(new Error("x"), { status: 503, code: "server_busy", extra: { retry_after: "3" } }); } });
  busy.rq.buttons(0)[0].dispatch("click");
  await tick();
  assert.equal(byId(busy.rq.card, "run-error").textContent, "The server runs its most queries now. Try again in 3 s.");
});

test("while a run goes on the old result stays and is dimmed, and the result of a redraw is painted by the new instance", async () => {
  let release;
  const gate = new Promise((resolve) => { release = resolve; });
  const { ctx, rq } = make();
  rq.buttons(0)[0].dispatch("click");
  await tick();
  assert.equal(rq.card.className.includes("is-running"), false);
  ctx.api.runQuery = async () => { await gate; return answer({ row_count: 9 }); };
  rq.buttons(0)[0].dispatch("click");
  assert.equal(rq.card.className.includes("is-running"), true, "the old result is dimmed");
  assert.equal(byId(rq.card, "run-table") !== null, true, "the old result stays");
  // The builder draws again: a new instance takes over the same state.
  rq.destroy();
  const next = createRunQuery(ctx);
  assert.equal(next.card.className.includes("is-running"), true);
  release();
  await tick();
  assert.equal(next.card.className.includes("is-running"), false);
  assert.equal(byId(next.card, "run-strip").textContent.startsWith("9 rows"), true);
});
