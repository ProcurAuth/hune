// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases B414 and B415 (16.10): the Kafka source in the page, on a real Redpanda with TLS and SASL.
// B414 a table, a logs panel (query `messages`) and a stat (query `lag`), the kind of each source in `GET /api/sources` and in
// the source picker, the query as JSON in the editor and its format, and the save error of a topic that the source does not list.
// B415 a query that finds no record (the state `empty`, with its columns in the frame), a value of the mode `json` as a JSON text
// in its cell, and a field of the type `time_ms` as the time axis of a time series.
//
// The module starts a disposable Redpanda (`startRedpanda` in lib/env.mjs: the image line `redpanda` of tests/images.lock, a
// listener with SASL and TLS for the name `localhost`, ACLs on, no automatic topic creation, the user `hune_ro` with Read on the
// topics of the block and Describe on the group `g1`, the topic `events` with 40 JSON records, and 25 committed offsets of
// `g1`) and removes it at exit. It does this only when this run selects B414 or B415 (the argument `--only`).
// All data is synthetic. The passwords are random and live under target/browser/redpanda/.
import { doc, section } from "../lib/docs.mjs";
import { DOCKER, KF_COMMITTED, KF_ID, KF_RECORDS, sh, startRedpanda } from "../lib/env.mjs";
import { backToDashboard, enterEdit, openPanelEditor, saveDialog } from "../lib/ed.mjs";
import { axisTexts, panelQueries, sleep, waitPanelsReady } from "../lib/h.mjs";

const CASES = ["B414", "B415"];

function selected() {
  const i = process.argv.indexOf("--only");
  if (i < 0) return true;
  return String(process.argv[i + 1] || "")
    .split(",")
    .some((id) => CASES.includes(id));
}

let rpStart = null;
if (selected() && process.argv.includes("--cases-dir") === false) {
  const name = `hune-test-browser-redpanda-${process.pid}`;
  process.on("exit", () => {
    try {
      sh(DOCKER, ["rm", "-f", "-v", name]);
    } catch {
      // ignore
    }
  });
  // A failure is kept and thrown by the case: an unhandled rejection would stop the runner.
  rpStart = startRedpanda().then(
    (rp) => ({ rp }),
    (error) => ({ error }),
  );
}

async function redpanda() {
  if (!rpStart) throw new Error("Redpanda was not started for this run");
  const r = await rpStart;
  if (r.error) throw new Error("Redpanda: " + r.error.message);
  return r.rp;
}

/** The text of a query as lines of the panel (4.15): one JSON text, cut at line feeds. */
const lines = (text) => text.split("\n");

async function create(server, d) {
  const made = await fetch(server.url + "api/dashboards", {
    method: "POST",
    headers: { "Content-Type": "application/json", "Idempotency-Key": crypto.randomUUID() },
    body: JSON.stringify({ folder: "transit", message: "", document: d }),
  });
  if (made.status !== 201) throw new Error(`create ${d.uid}: ${made.status} ${(await made.text()).slice(0, 400)}`);
}

/** A panel of a document (format 1) with its own options; `lines` is the query text. */
function panel(id, type, title, sql, { format = "table", grid, options = {}, fields = { defaults: {}, overrides: [] } }) {
  return {
    id,
    type,
    title,
    description: "",
    transparent: false,
    grid,
    data: { query: { source: KF_ID, format, sql, min_interval: null, max_data_points: null } },
    transforms: [],
    fields,
    options,
    links: [],
  };
}

const TABLE_OPTIONS = { show_header: true, sort: [] };
const STAT_OPTIONS = { reduce: { calc: "last", fields: "/^lag$/", values: false }, color_mode: "none", graph_mode: "none", text_mode: "auto", orientation: "auto" };
const SERIES_OPTIONS = {
  draw: "line", interpolation: "linear", line_width: 1, fill_opacity: 0, show_points: "always", point_size: 5, span_nulls: false, stacking: "none", y_scale: "linear",
  legend: { show: true, placement: "bottom", mode: "list", values: [] }, tooltip: { mode: "single" },
};

/** The texts of the cells of a table panel, as `{ heads, rows }`. */
const tableOf = (p, id) =>
  p.eval(`(() => {
    const t = document.querySelector('[data-testid="table-${id}"] table');
    if (!t) return null;
    const heads = [...t.querySelectorAll("th")].map((x) => x.textContent.trim());
    const rows = [...t.querySelectorAll("tbody tr")].map((r) => [...r.children].map((c) => c.textContent.trim()));
    return { heads, rows };
  })()`);

/** The value of an event as the producer wrote it: the compact JSON text of `rpk topic produce` (see startRedpanda). */
const eventValue = (rp, i) => JSON.stringify({ id: i, level: ["info", "warn", "error"][i % 3], msg: `event ${i}`, ts: rp.t0 + i * 30000, n: i * 1.5 });

const range = (rp) => `from=${rp.from}&to=${rp.to}`;

// The newest 10 records of the page range. The base columns that the table shows: the offset, the key, the value and the headers.
const MESSAGES = `{"messages":{"topic":"events","from":{"time":"$__from"},"until":{"time":"$__to"},"limit":10,"order":"newest_first","value":"text","columns":["offset","key","value","headers"]}}`;
const LOGS = `{"messages":{"topic":"events","from":{"time":"$__from"},"until":{"time":"$__to"},"limit":5,"order":"newest_first","value":"text","columns":["time","value"]}}`;
const LAG = `{"lag":{"groups":["g1"],"topics":["events"],"by":"group"}}`;

export const cases = [
  {
    id: "B414",
    name: "kafka source: a table and a logs panel of a query messages and a stat of a query lag on a Redpanda with TLS and SASL, the kind in the source picker, the query as JSON in the editor, its format, and the save error of a topic that the source does not list",
    timeout: 240000,
    async run(t) {
      const rp = await redpanda();
      const server = await t.ownServer("kf401", { kafka: rp });
      const url = (path) => server.url + path;
      const d = doc("kafka-source", "Kafka source", [
        section(null, [
          panel(1, "table", "Messages", lines(MESSAGES), { grid: { x: 0, y: 0, w: 12, h: 9 }, options: TABLE_OPTIONS }),
          panel(2, "logs", "Logs", lines(LOGS), { format: "logs", grid: { x: 12, y: 0, w: 12, h: 9 }, options: {} }),
          panel(3, "stat", "Lag", lines(LAG), { grid: { x: 0, y: 9, w: 6, h: 4 }, options: STAT_OPTIONS }),
        ]),
      ]);
      await create(server, d);

      // The source list holds the kind of each source (6.22).
      const list = await (await fetch(url("api/sources"))).json();
      const kinds = Object.fromEntries(list.items.map((s) => [s.id, s.kind]));
      t.eq(kinds[KF_ID], "kafka", "kind of the kafka source: " + JSON.stringify(list));
      t.eq(kinds.prod, "clickhouse", "kind of the ClickHouse source");

      const p = await t.page();
      await p.goto(url(`d/kafka-source?${range(rp)}`));
      await p.idle();
      await waitPanelsReady(p, [1, 2, 3]);
      const q = panelQueries(p);
      t.eq(
        q.map((r) => r.status).sort(),
        [200, 200, 200],
        "each query answers 200",
      );

      // The table: the newest 10 records, the offsets 39 to 30 in the order of the time (7.41).
      const cells = await tableOf(p, 1);
      t.eq(cells.heads, ["offset", "key", "value", "headers"], "the columns of the query");
      t.eq(cells.rows.length, 10, "ten rows");
      t.eq(cells.rows.map((r) => r[0]), Array.from({ length: 10 }, (_, i) => String(KF_RECORDS - 1 - i)), "the offsets, newest first");
      t.eq(cells.rows[0].slice(1), [`k${KF_RECORDS}`, eventValue(rp, KF_RECORDS), "[]"], "the key, the value text and the headers of the newest record");

      // The logs panel: the body of each line is the value of the record (7.16e, rule 2).
      const logs = await p.eval(`(() => {
        const list = document.querySelector('[data-testid="logs-2"]');
        return { hook: JSON.parse(list.dataset.logs), bodies: [...list.querySelectorAll(".logs__line .logs__body")].map((e) => e.textContent) };
      })()`);
      t.eq(logs.hook.lines, 5, "five lines: " + JSON.stringify(logs.hook));
      t.eq(logs.bodies, Array.from({ length: 5 }, (_, i) => eventValue(rp, KF_RECORDS - i)), "the body of a line is the value of its record");

      // The stat: the lag of the group g1 on `events` (40 records, 25 committed).
      const stat = await p.eval(`(() => {
        const s = document.querySelector('[data-testid="stat-3"]');
        return [...s.querySelectorAll(".stat__value")].map((e) => e.textContent.trim());
      })()`);
      t.eq(stat, [String(KF_RECORDS - KF_COMMITTED)], "the stat shows the lag of the group");

      // The editor: the source picker shows "Label (Kafka, <state>)".
      await enterEdit(p);
      await openPanelEditor(p, 1);
      const options = await p.eval(`(() => {
        for (const l of document.querySelectorAll('[data-testid="panel-editor"] label')) {
          if (l.textContent.trim() === "Source" && l.htmlFor) {
            return [...document.getElementById(l.htmlFor).options].map((o) => ({ value: o.value, text: o.textContent }));
          }
        }
        return [];
      })()`);
      const text = Object.fromEntries(options.map((o) => [o.value, o.text]));
      t.assert(/^Stream \(Kafka, [a-z]+\)$/.test(text[KF_ID] || ""), "the picker shows the kind of the kafka source: " + JSON.stringify(options));
      t.assert(/ClickHouse/.test(text.prod || ""), "the picker shows the kind of the ClickHouse source: " + JSON.stringify(options));

      // The query is a JSON text in the area of the editor, and the format writes it as JSON.
      const area = () =>
        p.eval(`(() => ({ value: document.querySelector('[data-testid="sql-input"]').value, status: document.querySelector('[data-testid="sql-status"]').textContent }))()`);
      const shown = await area();
      t.eq(JSON.parse(shown.value), JSON.parse(MESSAGES), "the area shows the query of the panel as JSON");
      await p.click(p.tid("sql-format"));
      await sleep(300);
      const formatted = await area();
      t.eq(formatted.status, "Formatted.", "the JSON text formats");
      t.assert(formatted.value.split("\n").length > 5 && formatted.value.includes('"messages": {'), "the format writes one member on each line: " + formatted.value);
      t.eq(JSON.parse(formatted.value), JSON.parse(MESSAGES), "the format keeps the tokens");

      // A topic that the source does not list: the preview refuses it, and the save error holds its line.
      t.allow(p, /Failed to load resource/);
      const unlisted = formatted.value.replace('"topic": "events"', '"topic": "secret"');
      const topicLine = unlisted.split("\n").findIndex((l) => l.includes('"secret"'));
      t.assert(topicLine > 0, "the topic is on its own line: " + unlisted);
      await p.fill(p.tid("sql-input"), unlisted);
      await sleep(900);
      await backToDashboard(p);
      await saveDialog(p);
      await p.waitFor(`!document.querySelector('[data-testid="save-errors"]').hidden`, { what: "the save errors" });
      const msg = await p.text(p.tid("save-errors"));
      t.assert(/bad_reference/.test(msg) && msg.includes(`/sections/0/panels/0/data/query/sql/${topicLine}`), `the save error names the code and the line ${topicLine}: ${msg}`);
    },
  },

  {
    id: "B415",
    name: "kafka source: a query that finds no record gives the state empty with its columns, a value of the mode json is a JSON text in its cell, a field of the type time_ms is the time axis of a time series",
    timeout: 240000,
    async run(t) {
      const rp = await redpanda();
      const server = await t.ownServer("kf402", { kafka: rp });
      const EMPTY_TOPIC = `{"messages":{"topic":"quiet","from":"earliest","until":"end","limit":10,"value":"text"}}`;
      const EMPTY_RANGE = `{"messages":{"topic":"events","from":{"time":1000},"until":{"time":2000},"limit":10,"value":"json","columns":["offset","time"],"fields":[{"name":"id","path":"/id","type":"number"}]}}`;
      const JSON_MODE = `{"messages":{"topic":"events","from":"earliest","until":{"offset":3},"limit":3,"order":"oldest_first","value":"json","columns":["offset","value"]}}`;
      const SERIES = `{"messages":{"topic":"events","from":"earliest","until":"end","limit":100,"value":"json","columns":["offset"],"fields":[{"name":"at","path":"/ts","type":"time_ms"},{"name":"n","path":"/n","type":"number"}]}}`;
      const d = doc("kafka-edge", "Kafka edge cases", [
        section(null, [
          panel(1, "table", "Empty topic", lines(EMPTY_TOPIC), { grid: { x: 0, y: 0, w: 12, h: 6 }, options: TABLE_OPTIONS }),
          panel(2, "table", "Empty range", lines(EMPTY_RANGE), { grid: { x: 12, y: 0, w: 12, h: 6 }, options: TABLE_OPTIONS }),
          panel(3, "table", "Json", lines(JSON_MODE), { grid: { x: 0, y: 6, w: 12, h: 6 }, options: TABLE_OPTIONS }),
          panel(4, "timeseries", "Series", lines(SERIES), { format: "time_series", grid: { x: 12, y: 6, w: 12, h: 8 }, options: SERIES_OPTIONS }),
        ]),
      ]);
      await create(server, d);

      const p = await t.page();
      await p.recordCanvasText();
      // The window of the page holds the first 20 values of the field `ts` (ids 1 to 20) and no record time: the records have
      // the time of the producer, which is after the end of the window.
      const from = rp.t0;
      const to = rp.t0 + 20 * 30000 + 1000;
      await p.goto(server.url + `d/kafka-edge?from=${from}&to=${to}&timezone=utc`);
      await p.idle();
      await waitPanelsReady(p, [1, 2], "empty");
      await waitPanelsReady(p, [3, 4], "ready");

      // A query that finds no record: the state `empty`, and its columns are in the frame (7.16f).
      for (const [id, columns] of [[1, ["time", "partition", "offset", "value", "key", "headers"]], [2, ["offset", "time", "id"]]]) {
        t.eq(await p.count(`[data-testid="table-${id}"] th`), 0, `panel ${id}: the page draws no table for an empty frame`);
        const qr = panelQueries(p).find((r) => new RegExp(`/panels/${id}/query$`).test(r.url));
        const frame = await (
          await fetch(server.url + `api/dashboards/kafka-edge/panels/${id}/query`, { method: "POST", headers: { "Content-Type": "application/json" }, body: qr.body })
        ).json();
        t.eq([frame.columns.map((c) => c.name), frame.rows], [columns, 0], `panel ${id}: the frame has its columns and no row`);
      }

      // A value of the mode `json`: one cell with the compact JSON text of the record.
      const json = await tableOf(p, 3);
      t.eq(json.heads, ["offset", "value"], "two columns");
      t.eq(json.rows, [0, 1, 2].map((i) => [String(i), eventValue(rp, i + 1)]), "the value is its compact JSON text");

      // A field of the type `time_ms` is the first column of the kind `time`: the time axis (7.16f).
      const chart = await p.eval(`(() => {
        const c = document.querySelector('[data-testid="panel-4"] .chartCore');
        return c ? { type: c.dataset.type, series: c.dataset.seriesDrawn, points: Number(c.dataset.pointsDrawn) } : null;
      })()`);
      t.assert(chart !== null, "the time series draws a chart");
      t.eq([chart.type, chart.series], ["line", "2"], "one series for each number column: the offset and the field n");
      // The records have the time of the producer, which is after the window: the window shows points only when the axis is the
      // field `ts`. The ids 1 to 20 have a `ts` in the window.
      t.assert(chart.points >= 20, "the points of the field ts are in the window: " + chart.points);
      const axis = await axisTexts(p, 4);
      const hhmm = (ms) => new Date(ms).toISOString().slice(11, 16);
      t.assert(axis.x.length >= 2 && axis.x.every((x) => x >= hhmm(from) && x <= hhmm(to)), `the labels of the time axis are in the window ${hhmm(from)} to ${hhmm(to)}: ${axis.x}`);
    },
  },
];
