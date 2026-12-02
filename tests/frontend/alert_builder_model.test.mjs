// SPDX-License-Identifier: MIT OR Apache-2.0
// The model of the tab Builder (30a.9 to 30a.15): the draft, the refs, the expression cards, the notify steps, the stored draft, the Dry run
// and the versions. Pure functions of alert/builder_model.js. FE-209 (alert_problem_places.test.mjs) tests the problems. The browser cases
// B734 to B765 and B789 to B792 (lot L12) test the page.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import * as M from "../../web/js/alert/builder_model.js";

test("the model is pure: no DOM, no storage and no request (the rule of static_rules.test.mjs, with the texts of the strings left out)", () => {
  // The member `window` of a Resample (23.18) is a text of the model, so the check reads the code without its comments and its strings.
  const raw = readFileSync(new URL("../../web/js/alert/builder_model.js", import.meta.url), "utf8");
  const src = raw
    .replace(/\/\*[\s\S]*?\*\//g, "").replace(/\/\/.*$/gm, "").replace(/"(?:[^"\\\n]|\\.)*"|`(?:[^`\\]|\\.)*`/g, '""');
  assert.ok(!/(?<![.\w])document\.|\b(window|navigator|localStorage|sessionStorage|HTMLElement|fetch|XMLHttpRequest)\b/.test(src));
  for (const m of raw.matchAll(/^import .* from "([^"]*)";$/gm)) assert.ok(["../editor/query_ops.js", "../url_state.js", "../units.js"].includes(m[1]), m[1]);
});

const base = () => ({
  format_version: 1, uid: "api-errors", title: "API errors", enabled: true, unit: "percent", every: "1m",
  queries: [
    { ref: "A", source: "logs", format: "time_series", sql: ["SELECT 1"], time_from: "now-10m", min_interval: null, max_data_points: 60 },
    { ref: "B", source: "metrics", format: "table", sql: ["up"], instant: true, time_from: "now-5m", min_interval: null, max_data_points: 60 },
  ],
  expressions: [
    { ref: "C", kind: "reduce", input: "A", function: "mean", mode: "strict" },
    { ref: "D", kind: "math", expression: "$C * ($B == 1) + $CC" },
    { ref: "E", kind: "threshold", input: "D", steps: [{ severity: "warning", is: "above", values: [5] }] },
  ],
  condition: "E", fire_after: null, keep_firing_for: "5m", if_no_data: "error", if_error: "error",
  notify: [{ after: "0m", channels: ["ops"] }, { after: "30m", channels: ["pager"] }],
});

test("the draft of a new alert has only the members of 30a.9", () => {
  assert.deepEqual(M.newDraft(), { format_version: 1, queries: [{ ref: "A", min_interval: null }], expressions: [], notify: [{}] });
  assert.notEqual(M.newDraft().queries, M.newDraft().queries, "a fresh object each time");
});

test("canonicalOrder writes the members in the order of 22.2 and keeps an unknown member after them", () => {
  const doc = { notify: [{ channels: ["x"], after: "0m" }], title: "t", format_version: 1, zzz: 1, queries: [{ max_data_points: 1, ref: "A" }],
    expressions: [{ steps: [{ values: [1], is: "above", severity: "info" }], input: "A", kind: "threshold", ref: "B" }, { kind: "future", ref: "X", b: 1, a: 2 }] };
  const out = M.canonicalOrder(doc);
  assert.deepEqual(Object.keys(out), ["format_version", "title", "queries", "expressions", "notify", "zzz"]);
  assert.deepEqual(Object.keys(out.queries[0]), ["ref", "max_data_points"]);
  assert.deepEqual(Object.keys(out.expressions[0]), ["ref", "kind", "input", "steps"]);
  assert.deepEqual(Object.keys(out.expressions[0].steps[0]), ["severity", "is", "values"]);
  assert.deepEqual(Object.keys(out.expressions[1]), ["kind", "ref", "b", "a"], "an unknown kind keeps its order");
  assert.deepEqual(Object.keys(out.notify[0]), ["after", "channels"]);
  assert.deepEqual(Object.keys(doc), ["notify", "title", "format_version", "zzz", "queries", "expressions"], "the input does not change");
});

test("one ref space: withRefItems splits the list after an add or a delete of a query (23.2, 30a.10)", () => {
  const d = base();
  assert.deepEqual(M.refItems(d).map((x) => x.ref), ["A", "B", "C", "D", "E"]);
  const added = M.withRefItems(d, (items) => [...items.slice(0, 2), { ref: "F", min_interval: null }, ...items.slice(2)]);
  assert.deepEqual(added.queries.map((q) => q.ref), ["A", "B", "F"]);
  assert.deepEqual(added.expressions.map((q) => q.ref), ["C", "D", "E"]);
  const removed = M.withRefItems(d, (items) => items.filter((_, i) => i !== 0));
  assert.deepEqual(removed.queries.map((q) => q.ref), ["B"]);
  assert.deepEqual(removed.expressions.map((q) => q.ref), ["C", "D", "E"]);
});

test("the $ names of a Math text follow rule L4, and a rename changes the inputs, the Math texts and the condition (30a.10 rule 7)", () => {
  assert.deepEqual(M.mathRefs("$C * ($B == 1) + $CC + $1A + $C"), ["C", "B", "CC"]);
  assert.deepEqual(M.mathRefs(null), []);
  assert.equal(M.renameMath("$C + $CC + $C_1", "C", "Q"), "$Q + $CC + $C_1");
  const r = M.renameRef(base(), 2, "R");
  assert.equal(r.expressions[0].ref, "R");
  assert.equal(r.expressions[1].expression, "$R * ($B == 1) + $CC");
  const q = M.renameRef(base(), 0, "Z");
  assert.equal(q.queries[0].ref, "Z");
  assert.equal(q.expressions[0].input, "Z");
  const e = M.renameRef(base(), 4, "T");
  assert.equal(e.condition, "T");
  assert.equal(M.renameRef(base(), 9, "T").condition, "E", "an index out of the list changes nothing");
});

test("dropCondition removes the condition only when no item has its ref (30a.10 rule 7)", () => {
  const d = base();
  assert.equal(M.dropCondition(d, "E"), d);
  const gone = { ...d, expressions: d.expressions.slice(0, 2) };
  assert.ok(!("condition" in M.dropCondition(gone, "E")));
  assert.equal(M.dropCondition(gone, "X"), gone);
  assert.ok(!("condition" in M.removeExpression(d, 2)));
  assert.equal(M.removeExpression(d, 0).condition, "E");
});

test("the static types of 23.21, with no type for a ref the page cannot tell", () => {
  const t = M.refTypes(base());
  assert.deepEqual([...t], [["A", "series"], ["B", "numbers"], ["C", "numbers"], ["D", null], ["E", "numbers"]], "D names $CC, which is no earlier ref");
  const d = base();
  d.expressions[1].expression = "$A + $B";
  assert.equal(M.refTypes(d).get("D"), "series", "one series ref makes the Math a series");
  d.expressions[1].expression = "$B + 1";
  assert.equal(M.refTypes(d).get("D"), "numbers");
  assert.equal(M.refTypes(d, new Set(["/expressions/1/expression"])).get("D"), null, "a Math text with an error has no known type");
  d.queries[0].format = "logs";
  assert.equal(M.refTypes(d).get("A"), null);
  assert.equal(M.typeWords("series"), "time series");
  assert.equal(M.typeWords(null), "type unknown");
});

test("a new expression takes the first free ref and the last ref as input; Math takes $<last>; a Threshold has one empty level (30a.11)", () => {
  const d = base();
  assert.deepEqual(M.addExpression(d, "reduce").expressions.at(-1), { ref: "F", kind: "reduce", input: "E" });
  assert.deepEqual(M.addExpression(d, "resample").expressions.at(-1), { ref: "F", kind: "resample", input: "E" });
  assert.deepEqual(M.addExpression(d, "math").expressions.at(-1), { ref: "F", kind: "math", expression: "$E" });
  assert.deepEqual(M.addExpression(d, "threshold").expressions.at(-1), { ref: "F", kind: "threshold", input: "E", steps: [{}] });
  assert.deepEqual(M.addExpression(M.newDraft(), "math").expressions, [{ ref: "B", kind: "math", expression: "$A" }]);
  assert.ok(M.hasThreshold(d));
  assert.ok(!M.hasThreshold(M.newDraft()));
});

test("a change of the kind keeps the ref and the input; Reduce and Resample keep the function; Math writes $<input> (30a.11)", () => {
  const r = { ref: "C", kind: "reduce", input: "A", function: "max", mode: "strict" };
  assert.deepEqual(M.changeKind(r, "resample"), { ref: "C", kind: "resample", input: "A", function: "max" });
  assert.deepEqual(M.changeKind(r, "math"), { ref: "C", kind: "math", expression: "$A" });
  assert.deepEqual(M.changeKind(r, "threshold"), { ref: "C", kind: "threshold", input: "A", steps: [{}] });
  assert.deepEqual(M.changeKind({ ref: "D", kind: "math", expression: "$A" }, "reduce"), { ref: "D", kind: "reduce" }, "a Math has no input to keep");
  assert.equal(M.changeKind(r, "reduce"), r);
});

test("the operator of a level keeps the first value, and adds or removes the second (30a.11)", () => {
  assert.deepEqual(M.setOperator({ severity: "info", is: "above", values: [5] }, "within"), { severity: "info", is: "within", values: [5] });
  assert.deepEqual(M.setOperator({ severity: "info", is: "within", values: [1, 9] }, "below"), { severity: "info", is: "below", values: [1] });
  assert.deepEqual(M.setOperator({ severity: "info", is: "within", values: [1, 9] }, "outside"), { severity: "info", is: "outside", values: [1, 9] });
  assert.deepEqual(M.setOperator({ is: "above" }, "below"), { is: "below" });
  assert.deepEqual(M.levelValues("within", [null, 7]), [null, 7]);
  assert.deepEqual(M.levelValues("within", [3, null]), [3]);
  assert.equal(M.levelValues("above", [null]), undefined);
  assert.deepEqual(M.levelValues("above", [4, 9]), [4], "one value for above");
});

test("the channel choices of a step: the channels that the step does not hold, with (in step <m>) (30a.12)", () => {
  const channels = [{ name: "ops" }, { name: "pager" }, { name: "mail" }];
  assert.deepEqual(M.channelChoices(base(), 0, channels), [["pager", "pager (in step 2)"], ["mail", "mail"]]);
  assert.deepEqual(M.channelChoices(base(), 1, channels), [["ops", "ops (in step 1)"], ["mail", "mail"]]);
  assert.deepEqual(M.channelChoices(M.newDraft(), 0, channels).map(([v]) => v), ["ops", "pager", "mail"]);
});

test("the uid follows the slug of the title, cut to 40 characters (30a.12, 22.9)", () => {
  assert.equal(M.slugUid("Disk free under 15%"), "disk-free-under-15");
  assert.equal(M.slugUid("A".repeat(39) + " b"), "a".repeat(39));
  assert.equal(M.slugUid("---"), "");
  assert.match(M.slugUid("Übergröße der Tabelle ändert sich jetzt sehr häufig im Betrieb"), /^[a-z0-9][a-z0-9-]{0,39}$/);
});

test("durations and times in UTC (30a.21)", () => {
  assert.equal(M.durationText(30000), "30s");
  assert.equal(M.durationText(60000), "1m");
  assert.equal(M.durationText(86400000), "1d");
  assert.equal(M.durationText(1500), "1500ms");
  assert.equal(M.shortTime("2026-11-30T08:12:40.000Z"), "11-30 08:12");
  assert.equal(M.clockTime(Date.UTC(2026, 11, 1, 12, 3, 4)), "12:03:04");
});

test("the stored draft: the key, the format, the uid and the subject (10.8, 30a.15)", () => {
  assert.equal(M.draftUid(null), "new");
  assert.equal(M.draftUid("x"), "x");
  const rec = (patch = {}) => JSON.stringify({ base_etag: "e", base_version: 2, subject: "user:a", folder: "api", updated_at_ms: 1, document: { format_version: 1, uid: "x" }, ...patch });
  assert.equal(M.readAlertRecord(rec(), "x", "user:a").draft.folder, "api");
  assert.deepEqual(M.readAlertRecord("{", "x", "user:a"), { discard: "invalid" });
  assert.deepEqual(M.readAlertRecord(rec({ document: { format_version: 3, uid: "x" } }), "x", "user:a"), { discard: "format" });
  assert.deepEqual(M.readAlertRecord(rec(), "y", "user:a"), { discard: "uid" });
  assert.deepEqual(M.readAlertRecord(rec(), "x", "user:b"), { discard: "subject" });
  assert.ok(M.readAlertRecord(rec({ base_etag: null, document: { format_version: 1 } }), null, "user:a").draft, "a new alert has no etag and no uid");
  assert.deepEqual(M.readAlertRecord(rec({ base_etag: 3 }), "x", "user:a"), { discard: "invalid" });
});

test("the body of validate and Dry run has the uid or the folder (30.10)", () => {
  const document = { format_version: 1 };
  assert.deepEqual(M.checkBody({ uid: "x", folder: "api", document }), { uid: "x", document });
  assert.deepEqual(M.checkBody({ uid: null, folder: "api", document }), { folder: "api", document });
});

test("the refusals and the tooltips of the Dry run (30a.14, 30a.21)", () => {
  const d = base();
  const missing = M.missingSources(d, [{ id: "logs" }]);
  assert.deepEqual(missing, [{ id: "metrics", ref: "B" }]);
  assert.equal(M.dryRunRefusal({ json: { line: 4, column: 2 }, problems: [1], missing }), "Refused: the JSON has a syntax error at line 4.");
  assert.equal(M.dryRunRefusal({ problems: [1, 2], missing }), "Refused: fix the 2 problems first.");
  assert.equal(M.dryRunRefusal({ missing }), "Refused: you have no source.query on metrics (query B). The Dry run shows values that a panel shows: it needs the same right.");
  assert.equal(M.dryRunRefusal({}), "");
  assert.deepEqual(M.dryRunButton({ canWrite: false, readOnlyFile: true, editing: true }), { active: false, tip: "Dry run is not possible on a read-only file. Copy the JSON into a folder of the primary store." });
  assert.equal(M.dryRunButton({ canWrite: false, readOnlyFile: true, editing: false }).tip, "Dry run is not possible on a read-only file. Check the alert on a Hune with a PostgreSQL primary store.");
  assert.equal(M.dryRunButton({ canWrite: false, readOnlyFile: false, editing: true }).tip, "Dry run needs alert.write and source.query");
  assert.equal(M.dryRunButton({ canWrite: true, readOnlyFile: false, editing: true }).active, true);
  const e = (code, extra = {}) => ({ status: 403, code, extra });
  assert.equal(M.dryRunErrorText(e("forbidden"), missing), M.sourceRefusal(missing));
  assert.equal(M.dryRunErrorText(e("ceiling_exceeded")), "Refused: a query passed a ceiling of your source.query grant.");
  assert.equal(M.dryRunErrorText({ status: 503, code: "server_busy" }), "The server runs its most Dry runs now. Try again in 1 s.");
  assert.equal(M.dryRunErrorText({ status: 422, code: "invalid_document", extra: { errors: [1, 2, 3] } }), "Refused: the server found 3 problems.");
  assert.equal(M.dryRunErrorText(e("read_only_store")), "Refused: the alert is a read-only file.");
  assert.equal(M.dryRunErrorText({ status: 0, code: "network_error" }), "The Dry run failed: no answer from the server.");
});

test("the chip and the summary of a Dry run (30a.14 rule 5, 30a.21)", () => {
  const decided = { class: "decided", condition: [{ key: "host=a", value: 1, verdict: "clear", level: null }, { key: "host=b", value: 30, verdict: "breach", level: "critical" }, { key: "host=c", value: 9, verdict: "breach", level: "warning" }] };
  assert.equal(M.dryRunChip(decided), "Dry run: 2 in breach");
  assert.equal(M.dryRunChip({ class: "decided", condition: [] }), "Dry run: no breach");
  assert.equal(M.dryRunChip({ class: "no_data" }), "Dry run: no data");
  assert.equal(M.dryRunChip({ class: "error" }), "Dry run: error");
  assert.equal(M.dryRunChip({ refusal: "x" }), "Dry run: refused");
  assert.equal(M.dryRunChip({ error: {}, refused: true }), "Dry run: refused");
  assert.equal(M.dryRunChip({ error: {}, refused: false }), "Dry run: error");
  assert.deepEqual(M.dryRunSummary(decided, { fire_after: "3m" }), { state: "Firing", level: "critical", lines: ["2 of 3 series in breach, the highest at critical. It fires when the breach lasts 3m."] });
  assert.equal(M.dryRunSummary(decided, { fire_after: null }).lines[0], "2 of 3 series in breach, the highest at critical. It fires at once (fire after: None).");
  assert.deepEqual(M.dryRunSummary({ class: "decided", condition: [] }, {}), { state: "OK", level: null, lines: ["No series in breach."] });
  const nd = M.dryRunSummary({ class: "no_data", code: "no_data", reason: "No data from query A", option: { member: "if_no_data", value: "keep_state" } }, {});
  assert.deepEqual(nd, { state: "No change", level: null, lines: ["If there is no data: Keep the last state."], reason: "No data from query A", cls: "no_data: no_data" });
  assert.equal(M.dryRunSummary({ class: "error", code: "timeout", option: { member: "if_error", value: "error" } }, {}).lines[0], "If the run fails: Show Error.");
});

test("the words of a ref, the texts of a ref with no table and the rows of the items (30a.14 rule 7, 30a.21)", () => {
  const d = base();
  d.expressions.push({ ref: "F", kind: "resample", input: "A", window: "5m", function: "max" });
  const kind = (id) => ({ logs: "ClickHouse", metrics: "Prometheus" })[id];
  assert.equal(M.refWords(d, "A", kind), "ClickHouse query");
  assert.equal(M.refWords(d, "C", kind), "Reduce mean of A");
  assert.equal(M.refWords(d, "F", kind), "Resample 5m max of A");
  assert.equal(M.refWords(d, "E", kind), "Threshold D: warning above 5");
  assert.equal(M.refWords(d, "D", kind), "Math $C * ($B == 1) + $CC");
  assert.equal(M.levelWords({ severity: "critical", is: "outside", values: [1, 9] }), "critical outside 1 and 9");
  assert.equal(M.refNoTable({ ref: "A", omitted: "answer_size", result: "ok" }), "The data of A is left out: the answer passed its size limit.");
  assert.equal(M.refNoTable({ ref: "A", result: "failed", code: "timeout" }), "A failed: timeout.");
  assert.equal(M.refNoTable({ ref: "C", result: "not_run" }), "C did not run: an input failed.");
  assert.equal(M.refNoTable({ ref: "C", result: "ok" }), "");
  assert.deepEqual(M.itemRows({ items: [{ labels: { host: "a", Host: "b" }, value: 2 }, { labels: {}, times: [1, 2], values: [3, 4] }] }),
    [{ key: "host=a, Host=b", value: 2, points: null, level: null }, { key: "", value: 4, points: 2, level: null }]);
  assert.equal(M.keyText(""), "(no labels)");
  assert.equal(M.shownRows(250, 1), 100);
  assert.equal(M.shownRows(250, 3), 250);
});

test("the query that feeds the condition: the inputs and the $ names back to a query (30a.14 rule 9)", () => {
  assert.equal(M.feedingQuery(base()).ref, "A", "E reads D, D reads $C first, C reads A");
  const d = base();
  d.expressions[1].expression = "$B + $C";
  assert.equal(M.feedingQuery(d).ref, "B");
  assert.equal(M.feedingQuery({ ...d, condition: "Z" }), null);
  assert.equal(M.feedingQuery({ ...d, condition: undefined }), null);
  const loop = { queries: [], expressions: [{ ref: "X", kind: "math", expression: "$Y" }, { ref: "Y", kind: "math", expression: "$X" }], condition: "X" };
  assert.equal(M.feedingQuery(loop), null, "a loop of names ends");
});

test("the versions button, the restore question and the save needs (30a.15, 30a.21)", () => {
  const alert = { uid: "x", folder: "api", version: 6, updated_by: "user:bob", updated_at: "2026-11-30T08:12:40.000Z", access: { history: true }, read_only: false };
  assert.equal(M.versionsText({ alert: null }), "No version yet");
  assert.equal(M.versionsText({ alert }), "v6 · user:bob · 11-30 08:12");
  assert.equal(M.versionsText({ alert, compare: 3 }), "Compare: v3 and the draft");
  assert.equal(M.versionsText({ alert, unknown: true }), "Versions unknown");
  assert.equal(M.versionsText({ alert: { ...alert, access: { history: false } } }), "No history on this server");
  assert.equal(M.versionsText({ alert: { ...alert, read_only: true } }), "File api/x.alert.json");
  assert.equal(M.restoreQuestion(3, 7, false), "Restore version 3 as version 7?");
  assert.equal(M.restoreQuestion(3, 7, true), "Restore version 3 as version 7? The changes of the draft are lost.");
  assert.equal(M.versionFile("x", 3), "x-v3.alert.json");
  assert.deepEqual(M.saveNeeds(base()), { sources: ["logs", "metrics"], channels: ["ops", "pager"] });
  assert.equal(M.draftStateText({ isNew: true, changed: false }), "Not saved yet");
  assert.equal(M.draftStateText({ isNew: false, changed: true }), "Unsaved changes");
  assert.equal(M.draftStateText({ isNew: false, changed: false }), "No changes");
});
