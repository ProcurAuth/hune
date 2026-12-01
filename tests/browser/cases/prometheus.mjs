// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases B510 to B515 (16.10): the Prometheus source in the page, on a real Prometheus.
// B510 the editor: the picker text, the colours of a PromQL text, and the load of `promql_lex.js` only after the first PromQL text.
// B511 a time series of a range query (one series for each label set, the legend of `display_name`), the check box "Instant"
// and its frame, a change of the source that removes the member `instant`, and no button "Add lookup" for a Prometheus query.
// B512 a `query` variable `label_values(...)`: the values of the server, and a change that runs the panels again.
// B513 the structure of a PromQL text: the folds of `(`, `[` and `{`, the bracket pair, and the format that changes nothing.
// B514 an annotation on the Prometheus source: the regions and the points of 7.58.
// B515 the errors: a parse error of the server, the save error of a placeholder in a label name, and a stopped server.
//
// The module starts a disposable Prometheus (`startPrometheus` in lib/env.mjs: the image line `prometheus` of tests/images.lock,
// the backfill of tests/fixtures/prometheus-source/backfill.om at fixed past times, and a scrape of itself every 5 s). B515 stops
// its server, so it has a second container of its own (tag `b515`). The module starts a container only when this run selects a
// case that needs it (the argument `--only`), and it removes the containers at exit. All data is synthetic.
import { doc, panel, section } from "../lib/docs.mjs";
import { PROM_ID, PROM_T0, startPrometheus } from "../lib/env.mjs";
import { backToDashboard, byLabel, draftOf, enterEdit, openPanelEditor, saveDialog, waitDraft } from "../lib/ed.mjs";
import { openVariable, panelIdOf, panelQueries, sleep, waitPanelsReady } from "../lib/h.mjs";
import { bracketPairs, expectedFolds, press } from "./ast.mjs";

const SHARED = ["B510", "B511", "B512", "B513", "B514"];
const OWN = ["B515"];

function selected(ids) {
  const i = process.argv.indexOf("--only");
  if (i < 0) return true;
  return String(process.argv[i + 1] || "")
    .split(",")
    .some((id) => ids.includes(id));
}

// A failure is kept and thrown by the case: an unhandled rejection would stop the runner.
const begin = (tag) =>
  startPrometheus(tag).then(
    (prom) => ({ prom }),
    (error) => ({ error }),
  );
const starts = {};
if (process.argv.includes("--cases-dir") === false) {
  if (selected(SHARED)) starts[""] = begin("");
  if (selected(OWN)) starts.b515 = begin("b515");
}

async function prometheus(tag = "") {
  if (!starts[tag]) throw new Error(`Prometheus ${JSON.stringify(tag)} was not started for this run`);
  const r = await starts[tag];
  if (r.error) throw new Error("Prometheus: " + r.error.message);
  return r.prom;
}

const SQL = '[data-testid="sql-input"]';
const tid = (id) => `[data-testid="${id}"]`;
// The window of the backfill: the first 10 minutes (each family but fx_marks has its samples from T0 to T0 + 585 s).
const FROM = PROM_T0;
const TO = PROM_T0 + 600000;
const timeOf = (from, to) => ({ from: String(from), to: String(to), timezone: "utc", refresh: null });

async function create(server, d) {
  const made = await fetch(server.url + "api/dashboards", {
    method: "POST",
    headers: { "Content-Type": "application/json", "Idempotency-Key": crypto.randomUUID() },
    body: JSON.stringify({ folder: "transit", message: "", document: d }),
  });
  if (made.status !== 201) throw new Error(`create ${d.uid}: ${made.status} ${(await made.text()).slice(0, 400)}`);
}

/** A panel of the Prometheus source. `sql` is the PromQL text as one string: the lines of the panel are its lines. `o.instant` sets the member `instant`. */
function promPanel(id, type, title, sql, o = {}) {
  const x = panel(id, type, title, sql.split("\n"), { source: PROM_ID, ...o });
  if (o.instant) x.data.query.instant = true;
  return x;
}

/** The panel `id` of a draft document. */
const draftPanel = (d, id) => d.document.sections.flatMap((s) => s.panels).find((x) => x.id === id);

/** Wait for a draft whose query of panel `id` passes `pred`. The error gives the query of the last draft. */
async function untilQuery(p, uid, id, pred, what) {
  try {
    return await waitDraft(p, uid, (d) => pred(draftPanel(d, id).data.query));
  } catch (error) {
    const d = await draftOf(p, uid);
    throw new Error(`${error.message}: waiting for ${what}; the query of the draft: ${d ? JSON.stringify(draftPanel(d, id).data.query) : "none"}`);
  }
}

/** The chart of a time series panel: the drawn series and the texts of the legend. */
const chartOf = (p, id) =>
  p.eval(`(() => {
    const c = document.querySelector('[data-testid="panel-${id}"] .chartCore');
    if (!c) return null;
    return { series: c.dataset.seriesDrawn, legend: [...document.querySelectorAll('[data-testid="panel-${id}"] .chartCore__legendItem')].map((e) => e.textContent) };
  })()`);

/** The coloured spans of the SQL area: `[class, text]` for each element of the colour layer with a class `tok-*`. */
const colourSpans = (p) => p.eval(`[...document.querySelectorAll(".sql__hl code [class^='tok-']")].map((e) => [e.className, e.textContent])`);

/** The requests of a page for a file of the page whose path ends with `file`. */
const fileRequests = (p, file) => p.requests.filter((r) => r.method === "GET" && new URL(r.url).pathname.endsWith(file));

/** Put a text in the SQL area with one real insert, then wait for the parse and the debounce of the draft. */
async function setText(p, text) {
  await p.fill(SQL, text);
  await sleep(700);
}

/** The state of the SQL area: the value, the status line, the fold markers and the marks of the bracket pair. */
const areaState = (p) =>
  p.eval(`(() => {
    const q = (s) => document.querySelector('[data-testid="' + s + '"]');
    return {
      value: q("sql-input").value,
      status: q("sql-status").textContent,
      markers: [...document.querySelectorAll('[data-testid="sql-fold"]')].map((b) => b.getAttribute("aria-label")),
      folded: q("sql-folded").style.visibility !== "hidden",
      chips: [...document.querySelectorAll('[data-testid="sql-chip"]')].map((c) => c.textContent),
    };
  })()`);

/** Put the caret at an offset, with the focus. The pair follows it 50 ms later. */
async function caretAt(p, a) {
  await p.eval(`(() => { const i = document.querySelector('${SQL}'); i.focus({ preventScroll: true }); i.setSelectionRange(${a}, ${a}); document.dispatchEvent(new Event("selectionchange")); })()`);
  await sleep(160);
}

/** The offsets and texts of the marks of the bracket pair in the colour layer. */
const pairMarks = (p) =>
  p.eval(`(() => {
    const code = document.querySelector(".sql__hl code");
    const marks = [...code.querySelectorAll('[data-testid="sql-pair"]')];
    const w = document.createTreeWalker(code, NodeFilter.SHOW_TEXT);
    const out = [];
    let pos = 0;
    for (let n = w.nextNode(); n; n = w.nextNode()) {
      const m = marks.find((x) => x.firstChild === n);
      if (m) out.push([pos, n.data, m.classList.contains("sql__pair--lone")]);
      pos += n.data.length;
    }
    return out;
  })()`);

/** The answer of a request of the page, sent again from the test (the frame of a preview or of a panel query). */
async function again(server, r) {
  const res = await fetch(new URL(r.url).href, { method: r.method, headers: { "Content-Type": "application/json" }, body: r.body });
  return { status: res.status, json: await res.json() };
}

// The text of B510 and B513: a comment, a keyword, a function, a matcher with a string, a placeholder in a matcher value, a macro and a number.
const COLOUR_TEXT = ["# the request rate of each zone", "sum by (zone) (", '  rate(fx_requests_total{code!="500", zone=~"$zone"}[$__rate_interval])', ") > 0.5"].join("\n");
const ZONE = { kind: "custom", name: "zone", label: null, hide: "none", options: [{ text: "eu", value: "eu" }, { text: "us", value: "us" }], multi: false, include_all: false, all_value: null, default: ["eu"] };

// ---------------------------------------------------------------------------------------------------------------------
// B510

async function runB510(t) {
  const prom = await prometheus();
  const server = await t.ownServer("pr510", { prometheus: prom });
  const d = doc(
    "pr510",
    "PromQL editor",
    [
      section(null, [
        promPanel(1, "timeseries", "Load", "fx_load", { grid: { x: 0, y: 0, w: 12, h: 8 } }),
        panel(2, "table", "One", ["SELECT 1 AS x"], { grid: { x: 12, y: 0, w: 12, h: 8 } }),
      ]),
    ],
    { time: timeOf(FROM, TO), variables: [ZONE] },
  );
  await create(server, d);

  // The source list holds the kind of the source (6.22).
  const list = await (await fetch(server.url + "api/sources")).json();
  t.eq(Object.fromEntries(list.items.map((s) => [s.id, s.kind]))[PROM_ID], "prometheus", "the kind of the source: " + JSON.stringify(list));

  const p = await t.page({ width: 1400, height: 1000 });
  await p.goto(server.url + `d/pr510?from=${FROM}&to=${TO}&timezone=utc`);
  await p.idle();
  await waitPanelsReady(p, [1, 2]);
  // The view page of a dashboard with a PromQL panel loads no lexer of PromQL (9.30).
  t.eq(fileRequests(p, "/promql_lex.js").length + fileRequests(p, "/tokens_promql.js").length, 0, "the view page requests no PromQL module");

  // The editor of the ClickHouse panel: still no PromQL module.
  await enterEdit(p);
  await openPanelEditor(p, 2);
  await p.waitSel(SQL);
  await sleep(500);
  t.eq(fileRequests(p, "/promql_lex.js").length, 0, "the editor of a ClickHouse panel requests no PromQL module");
  await backToDashboard(p);

  // The editor of the Prometheus panel shows the first PromQL text: the page loads the lexer now, one time.
  await openPanelEditor(p, 1);
  await p.waitSel(SQL);
  await p.waitFor(`performance.getEntriesByType("resource").some((e) => new URL(e.name).pathname.endsWith("/promql_lex.js"))`, { what: "the load of promql_lex.js" });
  t.eq(fileRequests(p, "/promql_lex.js").length, 1, "the editor of the Prometheus panel loads promql_lex.js one time");
  t.eq(fileRequests(p, "/tokens_promql.js").length, 1, "and the module of the PromQL tree");

  // The picker: "Label (Prometheus, <state>)". The panels ran, so the probe passed.
  const options = await p.eval(`[...document.querySelector(${JSON.stringify(await byLabel(p, "Source"))}).options].map((o) => [o.value, o.textContent])`);
  const text = Object.fromEntries(options);
  t.eq(text[PROM_ID], "Metrics (Prometheus, up)", "the picker shows the label, the kind and the state: " + JSON.stringify(options));
  t.assert(/^.+ \(ClickHouse, [a-z]+\)$/.test(text.prod || ""), "the picker shows the kind of the ClickHouse source: " + JSON.stringify(options));

  // The colours of 7.52 (10.3): a comment, a keyword and a function (the words), the strings, a placeholder and a macro (the colour
  // of a variable), and a number. A word that is not a keyword and does not touch its "(" has no colour.
  await setText(p, COLOUR_TEXT);
  await p.waitFor(`document.querySelectorAll(".sql__hl code .tok-com").length > 0`, { what: "the colours of the PromQL text" });
  const spans = await colourSpans(p);
  t.eq(
    spans,
    [
      ["tok-com", "# the request rate of each zone"],
      ["tok-kw", "by"],
      ["tok-fn", "rate"],
      ["tok-str", '"500"'],
      ["tok-str", '"'],
      ["tok-var", "$zone"],
      ["tok-str", '"'],
      ["tok-var", "$__rate_interval"],
      ["tok-num", "0.5"],
    ],
    "the coloured spans of the PromQL text",
  );
  // Each kind has its own colour, and each colour differs from the plain text.
  const colours = await p.eval(`(() => {
    const out = {};
    for (const e of document.querySelectorAll(".sql__hl code [class^='tok-']")) out[e.className] = getComputedStyle(e).color;
    out.plain = getComputedStyle(document.querySelector(".sql__hl code")).color;
    return out;
  })()`);
  for (const k of ["tok-com", "tok-kw", "tok-fn", "tok-str", "tok-var", "tok-num"]) t.assert(colours[k] !== colours.plain, `${k} has a colour: ${JSON.stringify(colours)}`);
  t.eq(new Set(["tok-com", "tok-str", "tok-var", "tok-num"].map((k) => colours[k])).size, 4, "comments, strings, variables and numbers have four colours: " + JSON.stringify(colours));
  // The text runs: the preview of the draft answers 200.
  await p.click(tid("run-button"));
  const runs = await waitPreview(p, (r) => r.status === 200 && JSON.parse(r.body).panel.data.query.sql.join("\n") === COLOUR_TEXT, "the preview of the PromQL text");
  t.assert(runs.length > 0, "the preview of the PromQL text answers 200");
  t.eq(fileRequests(p, "/promql_lex.js").length, 1, "the lexer loads one time only");
}

/** Wait for a preview request of the page that `pred` accepts, and return the list of such requests. */
async function waitPreview(p, pred, what = "a preview") {
  const end = Date.now() + 15000;
  for (;;) {
    const list = p.requests.filter((r) => r.method === "POST" && /\/api\/sources\/[^/]+\/preview$/.test(new URL(r.url).pathname) && r.status !== null && pred(r));
    if (list.length) return list;
    if (Date.now() > end) throw new Error(`timeout waiting for ${what}: ${JSON.stringify(p.requests.filter((r) => /preview$/.test(r.url)).map((r) => [r.status, (r.body || "").slice(0, 200)]))}`);
    await sleep(100);
  }
}

// ---------------------------------------------------------------------------------------------------------------------
// B511

async function runB511(t) {
  const prom = await prometheus();
  const server = await t.ownServer("pr511", { prometheus: prom });
  const d = doc(
    "pr511",
    "PromQL series",
    [
      section(null, [
        // Three series with the labels code, method and zone. The legend is the label `code`.
        promPanel(1, "timeseries", "Requests", "fx_requests_total", { grid: { x: 0, y: 0, w: 12, h: 9 }, fields: { defaults: { display_name: "${__field.labels.code}" }, overrides: [] } }),
        // Two series, with the display names of 7.57.
        promPanel(2, "timeseries", "Load", "fx_load", { grid: { x: 12, y: 0, w: 12, h: 9 } }),
      ]),
    ],
    { time: timeOf(FROM, TO) },
  );
  await create(server, d);

  const p = await t.page({ width: 1400, height: 1000 });
  await p.goto(server.url + `d/pr511?from=${FROM}&to=${TO}&timezone=utc`);
  await p.idle();
  await waitPanelsReady(p, [1, 2]);

  // The range query: the long frame of 7.57 (one row for each sample, the label columns in byte order), one series for each label set.
  const q1 = panelQueries(p).find((r) => panelIdOf(r) === 1);
  const frame = (await again(server, q1)).json;
  t.eq(frame.columns.map((c) => c.name), ["Time", "__name__", "code", "method", "zone", "Value"], "the columns of the range frame");
  t.eq(frame.rows, 3 * 41, "41 samples of each of the 3 series (a step of 15 s from T0 to T0 + 600 s)");
  const c1 = await chartOf(p, 1);
  t.eq(c1.series, "3", "one series for each label set");
  t.eq(c1.legend, ["200", "404", "500"], "display_name with ${__field.labels.code} gives the legend, in the order of the label sets");
  const c2 = await chartOf(p, 2);
  t.eq(c2.series, "2", "two series of fx_load");
  t.eq(c2.legend, ['{__name__="fx_load", host="h1"}', '{__name__="fx_load", host="h2"}'], "with no display_name, the name of a series is its label set (7.57)");

  // The check box "Instant" shows for a query of a Prometheus source, and it writes `instant: true`.
  await enterEdit(p);
  await openPanelEditor(p, 1);
  await p.waitSel(tid("query-instant"));
  const box = () => p.eval(`(() => { const i = document.querySelector('[data-testid="query-instant"]'); return { checked: i.checked, shown: !i.closest(".qbar__item").hidden && i.getBoundingClientRect().height > 0 }; })()`);
  t.eq(await box(), { checked: false, shown: true }, "the check box shows, clear");
  // A query of a Prometheus source has no button "Add lookup" (9.22b, rule 5, D169).
  const addLookup = () => p.eval(`!!document.querySelector('[data-testid="query-lookup-add"]')`);
  t.eq(await addLookup(), false, "no button Add lookup for a Prometheus query");
  p.clearRequests();
  await p.click(tid("query-instant"));
  t.eq((await box()).checked, true, "the click checks the box");
  const draft = await untilQuery(p, "pr511", 1, (q) => q.instant === true, "instant: true");
  t.eq(Object.keys(draftPanel(draft, 1).data.query).at(-1), "instant", "the member instant is the last member of the query (4.15)");
  // The instant query: one row for each series, at the end of the range.
  await p.click(tid("run-button"));
  const [pre] = await waitPreview(p, (r) => r.status === 200 && JSON.parse(r.body).panel.data.query.instant === true, "the instant preview");
  const instant = (await again(server, pre)).json;
  t.eq(instant.columns.map((c) => c.name), ["Time", "__name__", "code", "method", "zone", "Value"], "the columns of the instant frame");
  t.eq(instant.rows, 3, "the instant frame has one row for each series");
  await p.waitFor(`(() => { const c = document.querySelector('[data-testid="panel-editor"] .chartCore'); return c && c.dataset.seriesDrawn === "3"; })()`, { what: "the preview draws the instant frame" });

  // A change of the source to the ClickHouse source removes the member in the same draft change, and the check box goes.
  const source = await byLabel(p, "Source");
  await p.select(source, "prod");
  const changed = await untilQuery(p, "pr511", 1, (q) => q.source === "prod", "the source prod");
  t.assert(!("instant" in draftPanel(changed, 1).data.query), "the change of the source removes instant: " + JSON.stringify(draftPanel(changed, 1).data.query));
  t.eq((await box()).shown, false, "no check box for a ClickHouse source");
  t.eq(await addLookup(), true, "the button Add lookup shows for the ClickHouse source");
  // Back to the Prometheus source: the check box shows again, clear. The draft then equals the saved document, so the page drops it.
  await p.select(source, PROM_ID);
  await p.waitFor(`(() => { const d = JSON.parse(localStorage.getItem("hune.draft.v1.pr511") || "null"); return d === null || d.document.sections[0].panels[0].data.query.source === ${JSON.stringify(PROM_ID)}; })()`, { what: "the source prom in the draft, or no draft" });
  t.eq(await box(), { checked: false, shown: true }, "the check box is clear again");
  t.eq(await addLookup(), false, "the button Add lookup goes with the Prometheus source");
  const back = await draftOf(p, "pr511");
  t.assert(back === null || !("instant" in draftPanel(back, 1).data.query), "the query has no member instant: " + JSON.stringify(back && draftPanel(back, 1).data.query));
}

// ---------------------------------------------------------------------------------------------------------------------
// B512

const queryVar = (name, sql, o = {}) => ({ kind: "query", name, label: null, hide: "none", source: PROM_ID, sql: [sql], multi: false, include_all: false, all_value: null, refresh: "time_change", sort: "none", regex: null, default: o.default ?? [] });

async function listedValues(p, name) {
  await openVariable(p, name);
  await p.waitSel(`${tid(`variable-${name}`)} .listbox__item`);
  const values = await p.eval(`[...document.querySelectorAll('${tid(`variable-${name}`)} .listbox__item')].map((e) => e.dataset.value)`);
  await p.press("Escape");
  return values;
}

async function runB512(t) {
  const prom = await prometheus();
  const server = await t.ownServer("pr512", { prometheus: prom });

  // (a) `label_values(up, job)` on the last 5 minutes: the jobs of the server. The server scrapes itself only.
  const jobs = await prom.api(`/api/v1/label/job/values?match[]=up&start=${Math.floor(Date.now() / 1000) - 300}`);
  t.eq(jobs, ["prometheus"], "the jobs of the server (the API, read by the test)");
  await create(
    server,
    doc("pr512a", "Jobs", [section(null, [promPanel(1, "table", "Up", 'up{job="$job"}', { grid: { x: 0, y: 0, w: 24, h: 6 }, instant: true })])], {
      time: { from: "now-5m", to: "now", timezone: "utc", refresh: null },
      variables: [queryVar("job", "label_values(up, job)")],
    }),
  );
  const a = await t.page({ width: 1400, height: 900 });
  await a.goto(server.url + "d/pr512a");
  await a.idle();
  await waitPanelsReady(a, [1]);
  t.eq(await listedValues(a, "job"), jobs, "the variable lists the jobs of the server");
  const upBody = JSON.parse(panelQueries(a).find((r) => panelIdOf(r) === 1).body);
  t.eq(upBody.variables.job, { all: false, values: ["prometheus"] }, "the panel runs with the job");

  // (b) A change of the variable runs the panels again. The server has one job, so the change uses the label `host` of the backfill.
  const series = promPanel(1, "timeseries", "Load", 'fx_load{host="$host"}', { grid: { x: 0, y: 0, w: 12, h: 8 }, fields: { defaults: { display_name: "${__field.labels.host}" }, overrides: [] } });
  const table = promPanel(2, "table", "Last", 'fx_load{host="$host"}', { grid: { x: 12, y: 0, w: 12, h: 8 }, instant: true });
  await create(server, doc("pr512b", "Hosts", [section(null, [series, table])], { time: timeOf(FROM, TO), variables: [queryVar("host", "label_values(fx_load, host)", { default: ["h1"] })] }));
  const p = await t.page({ width: 1400, height: 900 });
  await p.goto(server.url + `d/pr512b?from=${FROM}&to=${TO}&timezone=utc`);
  await p.idle();
  await waitPanelsReady(p, [1, 2]);
  t.eq(await listedValues(p, "host"), ["h1", "h2"], "the variable lists the values of the label");
  const opt = p.requests.find((r) => r.method === "POST" && /\/variables\/host\/options$/.test(r.url));
  t.eq(JSON.parse(opt.body).from_ms, FROM, "the options request has the range of the page");
  t.eq((await chartOf(p, 1)).legend, ["h1"], "the series of h1");
  t.eq(panelQueries(p).map((r) => JSON.parse(r.body).variables.host.values), [["h1"], ["h1"]], "each panel runs with h1");

  p.clearRequests();
  await openVariable(p, "host");
  await p.waitSel(`${tid("variable-host")} .listbox__item[data-value="h2"]`);
  await p.click(`${tid("variable-host")} .listbox__item[data-value="h2"]`);
  await p.waitFor(`new URLSearchParams(location.search).get("var-host") === "h2"`, { what: "h2 in the URL" });
  await p.waitFor(`(() => { const e = document.querySelector('[data-testid="panel-1"] .chartCore__legendItem'); return !!e && e.textContent === "h2"; })()`, { what: "the series of h2" });
  await waitPanelsReady(p, [1, 2]);
  const runs = panelQueries(p);
  t.eq(runs.map(panelIdOf).sort(), [1, 2], "the change runs each panel one time");
  t.assert(runs.every((r) => r.status === 200 && JSON.stringify(JSON.parse(r.body).variables.host) === JSON.stringify({ all: false, values: ["h2"] })), "each panel runs with h2");
  const last = (await again(server, runs.find((r) => panelIdOf(r) === 2))).json;
  const hostAt = last.columns.findIndex((c) => c.name === "host");
  t.eq([last.rows, last.values[hostAt]], [1, ["h2"]], "the frame of the new matcher value: one series, host h2");
}

// ---------------------------------------------------------------------------------------------------------------------
// B513

const STRUCTURE_TEXT = [
  "sum by (zone) (",
  "  rate(",
  "    fx_requests_total{",
  '      code="200",',
  "      zone=~\"e.*\"",
  "    }[",
  "      5m",
  "    ]",
  "  )",
  ")",
].join("\n");

async function runB513(t) {
  const prom = await prometheus();
  const server = await t.ownServer("pr513", { prometheus: prom });
  await create(server, doc("pr513", "PromQL structure", [section(null, [promPanel(1, "timeseries", "Rate", "fx_load", { grid: { x: 0, y: 0, w: 24, h: 8 } })])], { time: timeOf(FROM, TO) }));
  const p = await t.page({ width: 1400, height: 1000 });
  await p.goto(server.url + `d/pr513?from=${FROM}&to=${TO}&timezone=utc`);
  await p.idle();
  await waitPanelsReady(p, [1]);
  await enterEdit(p);
  await openPanelEditor(p, 1);
  await p.waitSel(SQL);
  await setText(p, STRUCTURE_TEXT);

  // The folds: each pair of `(`, `[` and `{` on two lines or more (10.3e). The pair `(zone)` is on one line.
  const want = expectedFolds(STRUCTURE_TEXT);
  t.eq(want.map((f) => [STRUCTURE_TEXT[f.open], f.line + 1, f.endLine + 1]), [["(", 1, 10], ["(", 2, 9], ["{", 3, 6], ["[", 6, 8]], "the folds of the text, from the own bracket scan");
  await p.waitFor(`Number(document.querySelector(".sql__marks").dataset.count) === ${want.length}`, { what: `${want.length} fold markers` });
  let s = await areaState(p);
  t.eq(s.markers, want.map((f) => `Fold lines ${f.line + 1} to ${f.endLine + 1}`), "one marker for each fold");
  // A click on the marker of `{` folds it, and the text does not change.
  const brace = want.find((f) => STRUCTURE_TEXT[f.open] === "{");
  await p.click(`${tid("sql-fold")}[data-from="${brace.open + 1}"]`);
  s = await areaState(p);
  t.eq([s.folded, s.status, s.chips.length, s.value], [true, "Folded 1 block, 4 lines.", 1, STRUCTURE_TEXT], "the selector folds, and the text stays");
  await p.click(tid("sql-unfold-all"));
  // The key Ctrl+Shift+[ folds the innermost node at the caret: the caret in `5m` folds the range `[ ... ]`.
  await caretAt(p, STRUCTURE_TEXT.indexOf("5m"));
  await press(p, "BracketLeft", { key: "{", mods: ["ctrl", "shift"] });
  s = await areaState(p);
  t.eq([s.folded, s.status], [true, "Folded 1 block, 3 lines."], "the key folds the range");
  await p.click(tid("sql-unfold-all"));
  t.eq((await areaState(p)).folded, false, "Unfold all");

  // The bracket pair: both brackets of `(`, `[` and `{` get a mark, before and after the caret.
  const pairs = bracketPairs(STRUCTURE_TEXT);
  for (const open of ["(", "[", "{"]) {
    const pair = pairs.find((x) => STRUCTURE_TEXT[x.open] === open && x.endLine > x.line);
    const close = STRUCTURE_TEXT[pair.close];
    for (const caret of [pair.close + 1, pair.open + 1]) {
      await caretAt(p, caret);
      t.eq(await pairMarks(p), [[pair.open, open, false], [pair.close, close, false]], `the pair ${open}${close} with the caret at ${caret}`);
    }
  }
  // A bracket in a string is not code: no mark.
  await caretAt(p, STRUCTURE_TEXT.indexOf("e.*") + 1);
  t.eq(await pairMarks(p), [], "a character in a string has no mark");

  // The format has no rules for PromQL: the button and the key change nothing.
  await p.click(tid("sql-format"));
  await sleep(200);
  s = await areaState(p);
  t.eq([s.status, s.value], ["The format has no rules for PromQL.", STRUCTURE_TEXT], "the button Format changes nothing");
  await setText(p, "sum(  fx_load  )");
  await p.focus(SQL);
  await press(p, "KeyF", { key: "F", mods: ["ctrl", "shift"] });
  await sleep(200);
  s = await areaState(p);
  t.eq([s.status, s.value], ["The format has no rules for PromQL.", "sum(  fx_load  )"], "the key Ctrl+Shift+F changes nothing");
}

// ---------------------------------------------------------------------------------------------------------------------
// B514

/** The client position of a point (x, y) of the plot of a panel, and a move of the mouse there. */
async function moveTo(p, id, x, y) {
  const c = await p.eval(`(() => { const r = document.querySelector('[data-testid="panel-${id}"] .chartCore__plot').getBoundingClientRect(); return { x: r.left + ${x}, y: r.top + ${y} }; })()`);
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: c.x - 1, y: c.y });
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: c.x, y: c.y });
  await sleep(40);
}

const cardState = (p, id) =>
  p.eval(`(() => {
    const c = document.querySelector('[data-testid="annot-${id}-card"]');
    return { hidden: c.hidden || getComputedStyle(c).display === "none", head: c.children[0].textContent, body: c.children[1].textContent, tags: [...c.children[2].children].map((e) => e.textContent) };
  })()`);

async function runB514(t) {
  const prom = await prometheus();
  const server = await t.ownServer("pr514", { prometheus: prom });
  // The range ends before T0 + 300 s: the last step of the annotation is T0 + 240 s, so the samples of fx_marks are the five
  // samples of the example of 7.58. The step I is max(60 s, 15 s, G) = 60 s.
  const from = PROM_T0 - 120000;
  const to = PROM_T0 + 290000;
  const d = {
    ...doc("pr514", "PromQL annotations", [section(null, [promPanel(1, "timeseries", "Marks", "fx_marks", { grid: { x: 0, y: 0, w: 24, h: 9 } })])], { time: timeOf(from, to) }),
    annotations: [{ name: "Marks", source: PROM_ID, sql: ["fx_marks"], color: "red" }],
  };
  await create(server, d);
  const p = await t.page({ width: 1280, height: 900 });
  await p.goto(server.url + `d/pr514?from=${from}&to=${to}&timezone=utc`);
  await p.idle();
  await waitPanelsReady(p, [1]);
  const plot = `document.querySelector('[data-testid="panel-1"] .panel__plot')`;
  await p.waitFor(`(() => { const e = ${plot}; return !!e && !!e.dataset.annotations && JSON.parse(e.dataset.annotations).n === 3; })()`, { what: "3 marks on panel 1" });
  await p.idle();

  // One annotation request. The answer of 6.21a has one row for each mark, in the order of the time: a region of one sample is a
  // point, with no end (7.58, rule 5). The labels title, text and tags give the roles of their names (7.58, rule 6).
  const reqs = p.reqs("/annotations/", "POST");
  t.eq(reqs.length, 1, "one annotation request");
  const answer = (await again(server, reqs[0])).json;
  const ms = (s) => PROM_T0 + s * 1000;
  t.eq(
    [answer.rows, answer.annotations],
    [3, [[ms(0), null, "", "second", []], [ms(60), ms(120), "Deploy", "first region and a point", ["rollout"]], [ms(240), null, "Deploy", "first region and a point", ["rollout"]]]],
    "three marks: the series a gives a region and a point, the series b gives a point",
  );

  // The hook of the panel: the region of a from 60 to 120 s, its point at 240 s, and the point of b at 0 s, in the order of the time.
  const h = JSON.parse(await p.eval(`${plot}.dataset.annotations`));
  const [L, , W, H] = h.plot;
  const x = (s) => L + ((PROM_T0 + s * 1000 - from) * W) / (to - from);
  t.eq([h.n, h.drawn, h.cut], [3, 3, false], "3 marks apply and show, no cut");
  const want = [[0, 0, 0], [60, 120, 1], [240, 240, 0]];
  h.marks.forEach((m, i) => {
    const [a, b, kind] = want[i];
    t.assert(Math.abs(m[0] - x(a)) <= 1 && Math.abs(m[1] - x(b)) <= 1, `mark ${i} at ${m[0]}, ${m[1]}; expected ${x(a)}, ${x(b)}`);
    t.eq([m[2], m[4]], [kind, 0], `mark ${i}: the kind (1 a region, 0 a point) and the annotation`);
  });

  // The card: the labels title, text and tags give the roles of their names (7.58, rule 6).
  const bottom = h.plot[1] + H;
  await moveTo(p, 1, x(90), bottom - 5);
  let c = await cardState(p, 1);
  t.eq([c.hidden, c.head, c.body, c.tags], [false, "2026-11-09 08:01:00 - 2026-11-09 08:02:00", "Deploy\nfirst region and a point", ["rollout"]], "the card of the region");
  await moveTo(p, 1, x(0), bottom - 5);
  c = await cardState(p, 1);
  t.eq([c.hidden, c.head, c.body], [false, "2026-11-09 08:00:00", "second"], "the card of the point of b");
}

// ---------------------------------------------------------------------------------------------------------------------
// B515

async function runB515(t) {
  const prom = await prometheus("b515");
  const server = await t.ownServer("pr515", { prometheus: prom });
  const label = { kind: "custom", name: "lbl", label: null, hide: "none", options: [{ text: "host", value: "host" }], multi: false, include_all: false, all_value: null, default: ["host"] };
  await create(
    server,
    doc(
      "pr515",
      "PromQL errors",
      [
        section(null, [
          // A text that the lexer of Hune reads and the server refuses: the open "(" has no ")".
          promPanel(1, "table", "Parse error", "sum(fx_load", { grid: { x: 0, y: 0, w: 12, h: 6 } }),
          promPanel(2, "table", "Load", "fx_load", { grid: { x: 12, y: 0, w: 12, h: 6 }, instant: true }),
        ]),
      ],
      { time: timeOf(FROM, TO), variables: [label] },
    ),
  );

  // (a) A parse error of the server: the panel shows the message of the server (8d.8).
  const p = await t.page({ width: 1400, height: 1000 });
  t.allow(p, /Failed to load resource/);
  await p.goto(server.url + `d/pr515?from=${FROM}&to=${TO}&timezone=utc`);
  await p.idle();
  await waitPanelsReady(p, [1], "error");
  await waitPanelsReady(p, [2], "ready");
  const q1 = panelQueries(p).find((r) => panelIdOf(r) === 1);
  const answer = (await again(server, q1)).json;
  const fault = answer.error || {};
  t.eq([q1.status, fault.code, fault.prometheus_error_type, fault.source], [422, "query_error", "bad_data", PROM_ID], "the server refuses the text: " + JSON.stringify(answer));
  t.assert(/^invalid parameter "query": 1:12: parse error: unclosed left parenthesis$/.test(fault.message), "the message is the first line of the error of the server: " + fault.message);
  const shown = await p.text(p.tid("panel-1-error"));
  t.assert(shown.includes(fault.message), `the panel shows the message of the server: ${shown}`);

  // (b) A placeholder in a label name: the save refuses it (7.59, item PR3), with the pointer of its line.
  await enterEdit(p);
  await openPanelEditor(p, 2);
  await p.waitSel(SQL);
  const text = ["fx_load{", '  $lbl="h1"', "}"].join("\n");
  await p.fill(SQL, text);
  await sleep(900);
  await backToDashboard(p);
  await saveDialog(p);
  await p.waitFor(`!document.querySelector('[data-testid="save-errors"]').hidden`, { what: "the save errors" });
  const msg = await p.text(p.tid("save-errors"));
  t.assert(/not_permitted/.test(msg) && msg.includes("/sections/0/panels/1/data/query/sql/1"), `the save error names the code and the line 1: ${msg}`);

  // (c) A stopped server: each query gives 503 source_unavailable, and the source is down.
  prom.halt();
  const v = await t.page({ width: 1400, height: 1000 });
  t.allow(v, /Failed to load resource/);
  await v.goto(server.url + `d/pr515?from=${FROM}&to=${TO}&timezone=utc`);
  await v.idle();
  await waitPanelsReady(v, [1, 2], "error");
  const down = panelQueries(v).filter((r) => panelIdOf(r) === 2);
  t.eq(down.map((r) => r.status), [503], "the query of panel 2 answers 503");
  t.eq(((await again(server, down[0])).json.error || {}).code, "source_unavailable", "the code is source_unavailable");
  const e2 = await v.text(v.tid("panel-2-error"));
  t.assert(/source_unavailable|unavailable/i.test(e2), "the panel shows source_unavailable: " + e2);
  const sources = await (await fetch(server.url + "api/sources")).json();
  t.eq(sources.items.find((s) => s.id === PROM_ID).state, "down", "the source is down after source_unavailable (8d.11)");
}

export const cases = [
  { id: "B510", name: "prometheus source: the picker text Label (Prometheus, up), the colours of a PromQL text (comment, keyword, function, strings, placeholder, macro, number), promql_lex.js loads only with the first PromQL text", timeout: 180000, run: runB510 },
  { id: "B511", name: "prometheus source: a range query in a time series draws one series for each label set, display_name with ${__field.labels.code} gives the legend, the check box Instant writes instant: true and its frame has one row for each series, a change to a ClickHouse source removes the member, and a Prometheus query has no button Add lookup", timeout: 180000, run: runB511 },
  { id: "B512", name: "prometheus source: a query variable label_values(up, job) lists the jobs of the server, and a change of a variable label_values(fx_load, host) runs the panels again with the new matcher value", timeout: 180000, run: runB512 },
  { id: "B513", name: "prometheus source: the folds of (, [ and { on two lines, the bracket pair, and the format that says The format has no rules for PromQL. and changes nothing", timeout: 180000, run: runB513 },
  { id: "B514", name: "prometheus source: an annotation draws the regions and the points of 7.58 from the series fx_marks, and the labels title, text and tags fill the card", timeout: 180000, run: runB514 },
  { id: "B515", name: "prometheus source: a parse error of the server shows its message in the panel, a placeholder in a label name gives the save error at its line, a stopped server gives source_unavailable", timeout: 180000, run: runB515 },
];
