// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases B550 and B551 (16.10): the Redis source in the page, on a real Redis with TLS and an ACL user.
// B550 a stat of a query `info` with `fields`, a table of a query `scan` with the column `ttl_ms` and a bar chart of a query
// `zset`, the kind in `GET /api/sources` and in the source picker, and the query as JSON in the editor: its format, and a save
// that keeps the formatted text.
// B551 a row of `get` for a redacted key (an empty value cell and `true` in `redacted`), a query on a key outside `keys` (the
// error of `422 sql_invalid` in the panel), and a query `scan` that finds no key (the state `empty`, with its columns).
//
// The module starts a disposable Redis (`startRedis` in lib/env.mjs: the image line `redis-8` of tests/images.lock, TLS for the
// name `localhost`, the user `default` with a random password, the account `hune_ro` of 8f.14 with the key patterns of the block,
// and a few keys). It does this only when this run selects B550 or B551 (the argument `--only`). The container is removed at the
// end of the last selected case, also after a failure, and again at exit. When Docker does not answer, or the image is not in the
// local cache, both cases are `skip` with the reason. All data is synthetic.
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { doc, panel, section } from "../lib/docs.mjs";
import { DOCKER, RD_BANS, RD_BOARD, RD_ID, RD_MOTD, RD_SECRET, api, redisSkipReason, sh, startRedis } from "../lib/env.mjs";
import { backToDashboard, enterEdit, openPanelEditor, saveDialog } from "../lib/ed.mjs";
import { axisTexts, panelQueries, sleep, waitPanelsReady } from "../lib/h.mjs";

const CASES = ["B550", "B551"];

/** The cases of this module that the run selects (the argument `--only`). */
function selected() {
  const i = process.argv.indexOf("--only");
  if (i < 0) return CASES;
  const only = String(process.argv[i + 1] || "").split(",");
  return CASES.filter((id) => only.includes(id));
}

let skipReason;
let rdStart = null;
const left = new Set(selected());
if (left.size > 0 && process.argv.includes("--cases-dir") === false) {
  skipReason = redisSkipReason() || undefined;
  if (!skipReason) {
    const name = `hune-redis-b-${process.pid}`;
    process.on("exit", () => {
      try {
        sh(DOCKER, ["rm", "-f", "-v", name]);
      } catch {
        // ignore
      }
    });
    // A failure is kept and thrown by the case: an unhandled rejection would stop the runner.
    rdStart = startRedis().then(
      (rd) => ({ rd }),
      (error) => ({ error }),
    );
  }
}

async function redis() {
  if (!rdStart) throw new Error("Redis was not started for this run");
  const r = await rdStart;
  if (r.error) throw new Error("Redis: " + r.error.message);
  return r.rd;
}

/** The end of a case: the end of the last selected case removes the container. */
async function release(id) {
  left.delete(id);
  if (left.size > 0 || !rdStart) return;
  const r = await rdStart;
  if (r.rd) r.rd.stop();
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

/** The texts of the cells of a table panel, as `{ heads, rows }`. */
const tableOf = (p, id) =>
  p.eval(`(() => {
    const t = document.querySelector('[data-testid="table-${id}"] table');
    if (!t) return null;
    const heads = [...t.querySelectorAll("th")].map((x) => x.textContent.trim());
    const rows = [...t.querySelectorAll("tbody tr")].map((r) => [...r.children].map((c) => c.textContent.trim()));
    return { heads, rows };
  })()`);

/** The frame of a panel query, run again with the body that the page sent (the answer of 7.16, or the error of 6.7). */
async function frameOf(server, p, uid, id) {
  const qr = panelQueries(p).find((r) => new RegExp(`/panels/${id}/query$`).test(r.url));
  if (!qr) throw new Error(`no query of panel ${id}`);
  const res = await fetch(server.url + `api/dashboards/${uid}/panels/${id}/query`, { method: "POST", headers: { "Content-Type": "application/json" }, body: qr.body });
  return { status: res.status, body: await res.json() };
}

/** The values of a frame as one object for each row, by column name. */
const rowsOf = (frame) => Array.from({ length: frame.rows }, (_, i) => Object.fromEntries(frame.columns.map((c, j) => [c.name, frame.values[j][i]])));

/** The options of the source picker of the panel editor, as `{ value: text }`. */
const pickerTexts = async (p) => {
  const options = await p.eval(`(() => {
    for (const l of document.querySelectorAll('[data-testid="panel-editor"] label')) {
      if (l.textContent.trim() === "Source" && l.htmlFor) {
        return [...document.getElementById(l.htmlFor).options].map((o) => ({ value: o.value, text: o.textContent }));
      }
    }
    return [];
  })()`);
  return Object.fromEntries(options.map((o) => [o.value, o.text]));
};

/** Wait until the probe of the Redis source gives a state other than `unknown` (8f.13), and give the item of `GET /api/sources`. */
async function sourceItem(server) {
  for (let i = 0; i < 60; i++) {
    const list = await (await fetch(server.url + "api/sources")).json();
    const item = list.items.find((s) => s.id === RD_ID);
    if (item && item.state !== "unknown") return { item, list };
    await sleep(250);
  }
  throw new Error("the probe of the Redis source gave no state");
}

const at = (x, y, w, h) => ({ x, y, w, h });
const STAT_OPTIONS = { reduce: { calc: "last", fields: null, values: false }, color_mode: "none", graph_mode: "none", text_mode: "auto", orientation: "auto" };

// B550. The memory of the server, the bans with their time to live, and the board of the highest scores (7.82, 7.84 to 7.86).
const INFO = `{"info":{"section":"memory","fields":[{"field":"used_memory","type":"number"}]}}`;
const SCAN = `{"scan":{"pattern":"ban:*","limit":100,"columns":["key","type","ttl_ms"]}}`;
const ZSET = `{"zset":{"key":"board:daily","order":"highest_first","limit":10,"value":"text"}}`;

// B551. A redacted key next to a plain string, a key that no pattern of `keys` holds, and a pattern with no key.
const GET = `{"get":{"keys":["cfg:motd","tok:alpha"],"columns":["key","type","ttl_ms","value","redacted"],"value":"text"}}`;
const OUTSIDE = `{"get":{"keys":["outside:1"],"columns":["key","value"],"value":"text"}}`;
const VOID = `{"scan":{"pattern":"void:*","limit":10,"columns":["key","type","ttl_ms"]}}`;

/** The dashboard of B551. The panel 2 reads a key outside `keys`, so a save refuses the document (RQ8 of 7.89). */
const edgeDoc = () =>
  doc("redis-edge", "Redis edge cases", [
    section(null, [
      panel(1, "table", "Redacted", lines(GET), { source: RD_ID, grid: at(0, 0, 12, 6) }),
      panel(2, "table", "Outside", lines(OUTSIDE), { source: RD_ID, grid: at(12, 0, 12, 6) }),
      panel(3, "table", "Void", lines(VOID), { source: RD_ID, grid: at(0, 6, 12, 6) }),
    ]),
  ]);

export const cases = [
  {
    id: "B550",
    name: "redis source: a stat of a query info with fields, a table of a query scan with the column ttl_ms and a bar chart of a query zset on a Redis with TLS and an ACL user, the kind in GET /api/sources and in the source picker, the query as JSON in the editor, its format and a save that keeps the text",
    skip: skipReason,
    timeout: 240000,
    async run(t) {
      const rd = await redis();
      // The container starts with the run, so a long run eats the time to live of the keys: set it again here.
      const expire = RD_BANS.filter(([, ttl]) => ttl !== null).map(([key, ttl]) => `EXPIRE ${key} ${ttl}`);
      t.eq(rd.admin(expire.join("\n") + "\n").trim().split("\n"), expire.map(() => "1"), "the time to live of the keys of ban:* is set again");
      const server = await t.ownServer("rd550", { redis: rd });
      const url = (path) => server.url + path;
      const d = doc("redis-source", "Redis source", [
        section(null, [
          panel(1, "stat", "Memory", lines(INFO), { source: RD_ID, grid: at(0, 0, 6, 5), options: STAT_OPTIONS }),
          panel(2, "table", "Bans", lines(SCAN), { source: RD_ID, grid: at(6, 0, 18, 5) }),
          panel(3, "barchart", "Board", lines(ZSET), {
            source: RD_ID,
            grid: at(0, 5, 24, 8),
            options: { x_field: "member", show_values: "never" },
            // The rank is a number column too: it is hidden, so the bars show the score only.
            fields: { defaults: {}, overrides: [{ match: { by: "name", value: "rank" }, set: { hide_from: { legend: true, tooltip: true, viz: true } } }] },
          }),
        ]),
      ]);
      await create(server, d);

      // The source list holds the kind of each source (6.22), and the probe of 8f.13 passes on the account of 8f.14.
      const { item, list } = await sourceItem(server);
      const kinds = Object.fromEntries(list.items.map((s) => [s.id, s.kind]));
      t.eq(kinds[RD_ID], "redis", "kind of the redis source: " + JSON.stringify(list));
      t.eq(kinds.prod, "clickhouse", "kind of the ClickHouse source");
      t.eq([item.label, item.state], ["Cache", "up"], "the label and the state of the redis source");

      const p = await t.page();
      await p.recordCanvasText();
      await p.goto(url("d/redis-source"));
      await p.idle();
      await waitPanelsReady(p, [1, 2, 3]);
      t.eq(
        panelQueries(p).map((r) => r.status),
        [200, 200, 200],
        "each query answers 200",
      );

      // The stat: one row with one column for the field `used_memory` (7.84).
      const info = await frameOf(server, p, "redis-source", 1);
      t.eq(info.status, 200, "the info query answers 200");
      t.eq(info.body.columns.map((c) => [c.name, c.type, c.kind]), [["used_memory", "number", "number"]], "one column for the field");
      t.assert(info.body.rows === 1 && Number.isInteger(info.body.values[0][0]) && info.body.values[0][0] > 100000, "used_memory is a number of bytes: " + JSON.stringify(info.body.values));
      t.eq([info.body.stats.read_rows, info.body.stats.read_bytes], [null, null], "a Redis frame has no read counts (7.88)");
      const stat = await p.eval(`[...document.querySelectorAll('[data-testid="stat-1"] .stat__value')].map((e) => e.textContent.trim())`);
      t.assert(stat.length === 1 && /\d/.test(stat[0]), "the stat shows the memory: " + JSON.stringify(stat));

      // The table: the keys of `ban:*` in byte order, with the time to live in milliseconds; no expiry gives an empty cell (7.85).
      const cells = await tableOf(p, 2);
      t.eq(cells.heads, ["key", "type", "ttl_ms"], "the columns of the query");
      t.eq(cells.rows.map((r) => r.slice(0, 2)), RD_BANS.map(([key]) => [key, "string"]), "the keys in byte order, with their type");
      t.eq(cells.rows[2][2], "", "a key with no expiry has an empty ttl_ms cell");
      for (const i of [0, 1]) t.assert(/^[0-9][0-9.,\s]*[0-9a-zA-Z]*$/.test(cells.rows[i][2]), `the ttl_ms cell of ${RD_BANS[i][0]} shows a number: ${cells.rows[i][2]}`);
      const scan = await frameOf(server, p, "redis-source", 2);
      t.eq(scan.body.columns.map((c) => [c.name, c.type]), [["key", "text"], ["type", "text"], ["ttl_ms", "number"]], "the column types of scan");
      const ttl = rowsOf(scan.body).map((r) => r.ttl_ms);
      t.assert(ttl[0] > 3500000 && ttl[0] <= 3600000, "ban:10.0.0.1 expires in one hour: " + ttl[0]);
      t.assert(ttl[1] > 86300000 && ttl[1] <= 86400000, "ban:10.0.0.2 expires in one day: " + ttl[1]);
      t.eq(ttl[2], null, "ban:10.0.0.3 has no expiry");

      // The bar chart: one bar for each member, the highest score first (7.86).
      const zset = await frameOf(server, p, "redis-source", 3);
      const ranked = [...RD_BOARD].sort((a, b) => b[1] - a[1]);
      t.eq(
        rowsOf(zset.body),
        ranked.map(([member, score], i) => ({ rank: i + 1, member, score })),
        "the frame of zset: rank, member and score",
      );
      const chart = await p.eval(`(() => {
        const c = document.querySelector('[data-testid="panel-3"] .chartCore');
        return c ? { type: c.dataset.type, series: c.dataset.seriesDrawn } : null;
      })()`);
      t.assert(chart !== null, "the bar chart draws a chart");
      t.eq(chart, { type: "bar", series: "1" }, "one series of bars: the score");
      const axis = await axisTexts(p, 3);
      t.eq(axis.x, ranked.map(([m]) => m), "the members on the x axis, the highest score first");

      // The editor: the source picker shows "Label (Redis, <state>)".
      await enterEdit(p);
      await openPanelEditor(p, 2);
      const text = await pickerTexts(p);
      t.assert(/^Cache \(Redis, [a-z]+\)$/.test(text[RD_ID] || ""), "the picker shows the kind of the redis source: " + JSON.stringify(text));
      t.assert(/ClickHouse/.test(text.prod || ""), "the picker shows the kind of the ClickHouse source: " + JSON.stringify(text));

      // The query is a JSON text in the area of the editor, and the format writes it as JSON with the same tokens.
      const area = () =>
        p.eval(`(() => ({ value: document.querySelector('[data-testid="sql-input"]').value, status: document.querySelector('[data-testid="sql-status"]').textContent }))()`);
      const shown = await area();
      t.eq(shown.value, SCAN, "the area shows the query of the panel");
      await p.click(p.tid("sql-format"));
      await sleep(300);
      const formatted = await area();
      t.eq(formatted.status, "Formatted.", "the JSON text formats");
      t.assert(formatted.value.split("\n").length > 3 && formatted.value.includes('"scan": {'), "the format writes the members on their own lines: " + formatted.value);
      t.eq(JSON.parse(formatted.value), JSON.parse(SCAN), "the format keeps the tokens");

      // A save keeps the formatted text: the lines of the stored query are the lines of the area (4.15), and the panel runs it.
      await sleep(900);
      await backToDashboard(p);
      await saveDialog(p);
      await p.waitFor(`document.querySelector('[data-testid="edit-bar"]') === null`, { what: "the end of the edit mode after the save" });
      const stored = (await api(server).dashboard("redis-source")).json;
      t.eq(stored.document.sections[0].panels[1].data.query.sql, formatted.value.split("\n"), "the stored lines are the formatted text");
      await waitPanelsReady(p, [2]);
      t.eq((await tableOf(p, 2)).rows.map((r) => r[0]), RD_BANS.map(([key]) => key), "the saved panel runs the formatted text");
    },
  },

  {
    id: "B551",
    name: "redis source: a row of get for a redacted key shows an empty value and true in redacted, a query on a key outside keys shows the error of 422 sql_invalid in the panel, a query scan that finds no key gives the state empty with its columns",
    skip: skipReason,
    timeout: 240000,
    async run(t) {
      const rd = await redis();
      // A save refuses the key outside `keys` (RQ8). The file goes in the volume before the start: it stands for a document of a
      // configuration with a wider list `keys`. The run checks the lists again (7.83).
      const server = await t.ownServer("rd551", {
        redis: rd,
        prepare: (volume) => writeFileSync(join(volume, "transit", "redis-edge.json"), JSON.stringify(edgeDoc(), null, 2) + "\n"),
      });
      await sourceItem(server);

      // The save checks (7.89): the key outside `keys` is `bad_reference` at the line of its panel.
      const own = api(server);
      const refused = await own.save("redis-edge", (await own.dashboard("redis-edge")).etag, edgeDoc());
      t.eq(refused.status, 422, "the save of a key outside keys is refused: " + refused.text.slice(0, 300));
      t.assert(/bad_reference/.test(refused.text) && refused.text.includes("/sections/0/panels/1/data/query/sql/0"), "the save error names bad_reference and the line: " + refused.text.slice(0, 400));

      const p = await t.page();
      // The browser logs a failed fetch status as a console error: panel 2 gives 422.
      t.allow(p, /Failed to load resource/);
      await p.goto(server.url + "d/redis-edge");
      await p.idle();
      await waitPanelsReady(p, [1], "ready");
      await waitPanelsReady(p, [2], "error");
      await waitPanelsReady(p, [3], "empty");

      // A redacted key: the value is null, so its cell is empty, and `redacted` is true. The type and the time to live show (7.83).
      const cells = await tableOf(p, 1);
      t.eq(cells.heads, ["key", "type", "ttl_ms", "value", "redacted"], "the columns of the query");
      t.eq(cells.rows, [["cfg:motd", "string", "", RD_MOTD, "false"], ["tok:alpha", "string", "", "", "true"]], "the redacted key has an empty value and true in redacted");
      const got = await frameOf(server, p, "redis-edge", 1);
      t.eq(rowsOf(got.body)[1], { key: "tok:alpha", type: "string", ttl_ms: null, value: null, redacted: true }, "the frame row of the redacted key");
      t.eq(got.body.columns.map((c) => [c.name, c.kind]), [["key", "text"], ["type", "text"], ["ttl_ms", "number"], ["value", "text"], ["redacted", "bool"]], "the column kinds of get");
      t.assert(!JSON.stringify(got.body).includes(RD_SECRET), "the frame holds no byte of the redacted value");
      t.assert(!(await p.eval("document.documentElement.outerHTML")).includes(RD_SECRET), "the page holds no byte of the redacted value");

      // A key outside `keys`: `422 sql_invalid`, and the panel shows the error. Hune sends no command for the query.
      const outside = await frameOf(server, p, "redis-edge", 2);
      const error = outside.body.error || {};
      t.eq([outside.status, error.code, error.line], [422, "sql_invalid", 1], "a key outside keys gives 422 sql_invalid at its line: " + JSON.stringify(outside.body));
      t.assert(/^\/get\/keys\/0: /.test(error.message) && error.message.includes("outside:1"), "the message gives the pointer and the key: " + error.message);
      t.eq(panelQueries(p).filter((r) => /\/panels\/2\/query$/.test(r.url)).map((r) => r.status), [422], "the panel query of the page answers 422");
      const box = await p.text(p.tid("panel-2-error"));
      t.assert(box.includes("sql_invalid") && box.includes(error.message), `the panel shows the code and the message of the error: ${box}`);
      // The server refused no command of `hune_ro`: Hune sent no command for the key outside `keys`, which the account cannot read.
      const errors = rd.admin("INFO errorstats\n");
      t.assert(!/errorstat_NOPERM/.test(errors), "the server refused no command of the account: " + errors);

      // A query scan that finds no key: the state `empty`, and the frame has its columns and no row (7.85).
      t.eq(await p.count('[data-testid="table-3"] th'), 0, "the page draws no table for an empty frame");
      const empty = await frameOf(server, p, "redis-edge", 3);
      t.eq([empty.body.columns.map((c) => c.name), empty.body.rows], [["key", "type", "ttl_ms"], 0], "the frame has its columns and no row");
    },
  },
];

// Each case releases the container at its end, also after a failure.
for (const c of cases) {
  const body = c.run;
  c.run = async (t) => {
    try {
      await body.call(c, t);
    } finally {
      await release(c.id);
    }
  };
}
