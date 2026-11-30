// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases B570 to B572 (16.10): the lookup of a query (4.25b, 7.90 to 7.99, 9.22b).
// B570 the case of the owner: the top 10 `user_id` of a real ClickHouse, the e-mail of each user from a real MongoDB 8,
// and a table that shows the address in place of the id, in the order of the top 10. B571 the editor: "Add lookup", the
// template, "Run" and the line of the keys, a lexer error of the lookup, the save and the load, and the two tooltips of
// the inactive button. B572 a bar chart and a table with a lookup on two keys above 2^53.
//
// Query A runs on the ClickHouse of the run with the table function `numbers`, so no table is new. Query B reads the
// collection `analytics.lj_users` of a disposable MongoDB 8 (`startMongo` of lib/env.mjs with the tag `lj`). The module
// writes the collection as `root` (`mg.root`), and the block of the source lists it (`mongoBlockText`, `collections`).
// The role `hune_ro` reads each collection of `analytics` (tests/fixtures/mongo-source/init.js).
//
// This build of Hune may have no MongoDB driver: a server with a `mongodb` block then does not start (8b.2). The module
// asks the binary at load (`probeMongoDriver`). When the binary refuses the block for this reason, the three cases are
// `skip` with the reason "no MongoDB driver in this build", as B47. The module starts the container only when this run
// selects one of the three cases (the argument `--only`), and it removes the container at exit. All data is synthetic.
import { doc, panel, section } from "../lib/docs.mjs";
import { DOCKER, MG_COLLECTIONS, MG_ID, api, mongoBlockText, probeMongoDriver, sh, startMongo } from "../lib/env.mjs";
import { backToDashboard, enterEdit, openPanelEditor, saveDialog } from "../lib/ed.mjs";
import { panelQueries, sleep, waitPanelsReady } from "../lib/h.mjs";

const CASES = ["B570", "B571", "B572"];
const NO_DRIVER = "no MongoDB driver in this build";
const TAG = "lj";
const COLLECTION = "lj_users";

function selected() {
  const i = process.argv.indexOf("--only");
  if (i < 0) return true;
  return String(process.argv[i + 1] || "")
    .split(",")
    .some((id) => CASES.includes(id));
}

// --- the data -----------------------------------------------------------------------------------------------------------------

// Query A of B570 and B571: 200 synthetic orders of the 13 users 1000 to 1012. The order n belongs to the user
// 1000 + (n * 7) mod 13. The order of the top 10 is not the order of the ids, so a join that sorts by key fails.
const TOP_SQL = [
  "SELECT toUInt64(1000 + (number * 7) % 13) AS user_id, count() AS orders",
  "FROM numbers(200)",
  "GROUP BY user_id ORDER BY orders DESC, user_id LIMIT 10",
];
/** The top 10 of TOP_SQL, computed from the same rule: [[user_id, orders], ...] in the order of A. */
const TOP = (() => {
  const counts = new Map();
  for (let n = 0; n < 200; n++) {
    const u = 1000 + ((n * 7) % 13);
    counts.set(u, (counts.get(u) || 0) + 1);
  }
  return [...counts].sort((a, b) => b[1] - a[1] || a[0] - b[0]).slice(0, 10);
})();
// A check of the rule above: users 1007 and 1008 come before 1003.
if (JSON.stringify(TOP.map(([u]) => u)) !== JSON.stringify([1000, 1001, 1002, 1007, 1008, 1003, 1004, 1005, 1006, 1009])) {
  throw new Error("lookup.mjs: the top 10 of the rule changed: " + JSON.stringify(TOP));
}
// The user of the top 10 that has no document: its e-mail cell is empty, and the line of the keys says "matched 9 of 10 keys".
const NO_DOCUMENT = 1007;
const emailOf = (u) => (u === NO_DOCUMENT ? null : `u${u}@example.org`);

// Query A of B572: three UInt64 keys above 2^53. 9007199254740992 and 9007199254740993 are one double, so a join on a
// double gives them one value. The key 9007199254740995 has no document.
const BIG = ["9007199254740992", "9007199254740993", "9007199254740995"];
const BIG_SQL = [
  "SELECT toUInt64('9007199254740992') + number AS user_id, concat('k', toString(number)) AS name",
  "FROM numbers(4) WHERE number != 2 ORDER BY user_id",
];
const BIG_NAMES = ["k0", "k1", "k3"];
const BIG_SCORES = [41, 73, null];

// The collection `analytics.lj_users`: `user_id` is an Int64 (NumberLong) and `email` a string. The users 1000 to 1012
// except NO_DOCUMENT, then the two keys above 2^53 with a `score` each. A number of mongosh is a Double.
const USERS_SCRIPT = [
  `const c = db.getSiblingDB("analytics").${COLLECTION};`,
  "c.drop();",
  "const docs = [];",
  `for (let u = 1000; u <= 1012; u++) { if (u !== ${NO_DOCUMENT}) docs.push({ user_id: NumberLong(String(u)), email: "u" + u + "@example.org" }); }`,
  `docs.push({ user_id: NumberLong("${BIG[0]}"), email: "k0@example.org", score: ${BIG_SCORES[0]} });`,
  `docs.push({ user_id: NumberLong("${BIG[1]}"), email: "k1@example.org", score: ${BIG_SCORES[1]} });`,
  "c.insertMany(docs);",
  "print(c.countDocuments({}));",
].join("\n");
const USERS_COUNT = 12 + 2;

/** The text of a MongoDB lookup (7.29): a `find` with `$in` on the keys as Int64 numbers (7.92), and the projection. */
const findText = (fields) =>
  JSON.stringify({
    collection: COLLECTION,
    find: { filter: { user_id: { $in: "${__keys:json_number}" } }, projection: { _id: 0, user_id: 1, ...Object.fromEntries(fields.map((f) => [f, 1])) } },
  });
/** The member `lookup` of 4.25b on the MongoDB source, with the key `user_id` on both sides. */
const lookupOf = (fields) => ({ source: MG_ID, sql: [findText(fields)], key: "user_id", match: "user_id", fields });
/** A panel whose `data.query` has a lookup: the member `lookup` is the last member (4.25b, rule 9). */
function withLookup(p, lookup) {
  p.data.query.lookup = lookup;
  return p;
}
const organizeHide = (names) => ({ kind: "organize", hide: names, order: [], rename: [] });

// --- the container --------------------------------------------------------------------------------------------------------------

let probe = null;
let start = null;
if (selected() && process.argv.includes("--cases-dir") === false) {
  probe = probeMongoDriver();
  if (probe.driver) {
    const name = `hune-test-browser-mongo-${process.pid}-${TAG}`;
    process.on("exit", () => {
      try {
        sh(DOCKER, ["rm", "-f", "-v", name]);
      } catch {
        // ignore
      }
    });
    // A failure is kept and thrown by the case: an unhandled rejection would stop the runner.
    start = startMongo(TAG)
      .then((mg) => {
        const count = mg.root(USERS_SCRIPT);
        if (count.split("\n").pop() !== String(USERS_COUNT)) throw new Error(`the collection ${COLLECTION} has the wrong count: ${count.slice(0, 300)}`);
        return { mg };
      })
      .then(
        (r) => r,
        (error) => ({ error }),
      );
  }
}

async function mongo() {
  if (probe && probe.error) throw new Error("MongoDB probe: " + probe.error);
  if (!start) throw new Error("MongoDB was not started for this run");
  const r = await start;
  if (r.error) throw new Error("MongoDB: " + r.error.message);
  return r.mg;
}

/** A server of the case with the MongoDB source, whose block also lists the collection of the lookup. */
async function serverOf(t, name) {
  const mg = await mongo();
  const block = mongoBlockText({ port: mg.port, passwordFile: mg.passwordFile, caFile: mg.caFile, collections: [...MG_COLLECTIONS, COLLECTION] });
  return t.ownServer(name, { mongodb: { block } });
}

async function create(t, server, d) {
  const r = await api(server).create("transit", d);
  t.assert(r.status === 201, `create ${d.uid}: ${r.status} ${r.text.slice(0, 600)}`);
}

/** The texts of the cells of a table panel, as `{ heads, rows }`. `root` limits the search (the panel editor). */
const tableOf = (p, id, root = "") =>
  p.eval(`(() => {
    const t = document.querySelector(${JSON.stringify(root)} + ' [data-testid="table-${id}"] table');
    if (!t) return null;
    const heads = [...t.querySelectorAll("th")].map((x) => x.textContent.trim());
    const rows = [...t.querySelectorAll("tbody tr")].map((r) => [...r.children].map((c) => c.textContent.trim()));
    return { heads, rows };
  })()`);

/** Send again the query request that the page sent for a panel, and give the frame of the answer (7.16, 7.95). */
async function replay(t, p, id) {
  const sent = panelQueries(p).filter((r) => new RegExp(`/panels/${id}/query$`).test(r.url));
  t.eq(sent.map((r) => r.status), [200], `the query of panel ${id} answers 200`);
  const body = JSON.parse(sent[0].body);
  // The page sends the request of 9.8d: no member for the lookup and no key (9.22b).
  t.assert(!("lookup" in body) && !("keys" in body) && !Object.keys(body.variables || {}).some((k) => k.startsWith("__")), "the request has no lookup and no key: " + sent[0].body.slice(0, 300));
  const res = await fetch(sent[0].url, { method: "POST", headers: { "Content-Type": "application/json" }, body: sent[0].body });
  const text = await res.text();
  t.eq(res.status, 200, `the replay of the query of panel ${id}: ${text.slice(0, 300)}`);
  return JSON.parse(text);
}

/** The member `lookup` comes directly after `stats` in the frame (7.95), and holds `query_id`, `keys`, `rows` and `stats`. */
function checkLookupMember(t, frame, keys, rows) {
  const members = Object.keys(frame);
  t.eq(members[members.indexOf("stats") + 1], "lookup", "the member lookup comes after stats: " + JSON.stringify(members));
  t.eq(Object.keys(frame.lookup), ["query_id", "keys", "rows", "stats"], "the members of lookup");
  t.eq([frame.lookup.keys, frame.lookup.rows], [keys, rows], "the keys sent and the rows of the lookup");
  t.assert(typeof frame.lookup.query_id === "string" && frame.lookup.query_id !== frame.query_id, "the lookup has its own query_id");
}

// --- the editor (9.22b) -----------------------------------------------------------------------------------------------------------

const ED = '[data-testid="panel-editor"]';
const LOOKUP_INPUT = '[data-testid="query-lookup-sql"] [data-testid="sql-input"]';
/** The numbers of the lines with an error mark in the SQL area of the lookup, and in the SQL area of the query. */
const marks = (p) =>
  p.eval(`(() => {
    const of = (box) => (box ? [...box.querySelectorAll(".sql__no--error")].map((e) => e.textContent) : null);
    const boxes = [...document.querySelectorAll('${ED} .sqlbox')];
    return { lookup: of(boxes.find((b) => b.dataset.testid === "query-lookup-sql")), query: of(boxes.find((b) => b.dataset.testid !== "query-lookup-sql")) };
  })()`);
/** The messages of the box "Errors": the text of each item without its place (the link). */
const errorMessages = (p) =>
  p.eval(`[...document.querySelectorAll('[data-testid="panel-errors"] li')].map((li) => {
    const link = li.querySelector(".error-link");
    return li.textContent.slice(link ? link.textContent.length : 0).trim();
  })`);
/** The state of the button "Add lookup": null when it is absent. */
const addButton = (p) =>
  p.eval(`(() => {
    const b = document.querySelector('[data-testid="query-lookup-add"]');
    return b && { disabled: b.getAttribute("aria-disabled"), off: b.classList.contains("is-disabled"), tip: b.getAttribute("data-tooltip"), title: b.getAttribute("title"), text: b.textContent.trim() };
  })()`);
/** The values of the controls of the row "Lookup", in the order of the row. */
const lookupRow = (p) =>
  p.eval(`(() => {
    const row = document.querySelector('[data-testid="query-lookup-row"]');
    if (!row) return null;
    const ids = [...row.querySelectorAll("[data-testid]")].map((e) => e.dataset.testid);
    const v = (id) => (row.querySelector('[data-testid="' + id + '"]') || {}).value;
    return { role: row.getAttribute("role"), name: row.getAttribute("aria-label"), ids, source: v("query-lookup-source"), key: v("query-lookup-key"), match: v("query-lookup-match"), fields: v("query-lookup-fields"), sql: document.querySelector(${JSON.stringify(LOOKUP_INPUT)}).value };
  })()`);
/** Click "Run", and wait until the preview ends: the line of the keys has a text or the box "Errors" shows. */
async function runPreview(p) {
  p.clearRequests();
  await p.click(p.tid("run-button"));
  await p.waitFor(
    `(() => {
      const run = document.querySelector('[data-testid="run-button"]');
      const line = document.querySelector('[data-testid="query-lookup-matched"]');
      const errors = document.querySelector('[data-testid="panel-errors"]');
      return run && !/Running/.test(run.textContent) && ((line && line.textContent !== "") || (errors && !errors.hidden));
    })()`,
    { what: "the end of the preview", timeout: 30000 },
  );
  await p.idle();
}

const REPEAT_VAR = {
  kind: "custom",
  name: "host",
  label: null,
  hide: "none",
  options: [
    { text: "Alpha", value: "a" },
    { text: "Bravo", value: "b" },
  ],
  multi: true,
  include_all: true,
  all_value: null,
  default: ["$__all"],
};

export const cases = [
  {
    id: "B570",
    name: "the lookup in a dashboard: the top 10 user_id of ClickHouse, the e-mail of each one from MongoDB with ${__keys:json_number}, a table with the address in place of the id in the order of the top 10 (4.25b, 9.22b)",
    skip: probe && probe.driver === false ? NO_DRIVER : undefined,
    async run(t) {
      const server = await serverOf(t, "lj570");
      const top = withLookup(panel(1, "table", "Top 10 users", TOP_SQL, { grid: { x: 0, y: 0, w: 24, h: 12 }, transforms: [organizeHide(["user_id"])] }), lookupOf(["email"]));
      await create(t, server, doc("lj570", "Top users", [section(null, [top])]));

      const p = await t.page();
      await p.goto(server.url + "d/lj570");
      await p.idle();
      await waitPanelsReady(p, [1]);

      // The table: 10 rows in the order of A, the address in place of the id (organize hides `user_id`), and an empty
      // cell for the user with no document.
      const cells = await tableOf(p, 1);
      t.assert(cells !== null, "panel 1 draws a table");
      t.eq(cells.heads, ["email", "orders"], "the first column is email, and no column user_id shows");
      t.eq(cells.rows.length, 10, "10 rows");
      t.eq(cells.rows, TOP.map(([u, n]) => [emailOf(u) ?? "", String(n)]), "the e-mails in the order of the top 10, an empty cell for the user with no document");

      // The answer of the panel query: the key column stays, the field comes directly after it, and the member `lookup`
      // counts 10 keys and 9 rows (7.95).
      const frame = await replay(t, p, 1);
      t.eq(frame.columns.map((c) => c.name), ["user_id", "email", "orders"], "the columns of the frame");
      t.eq(frame.values[0], TOP.map(([u]) => String(u)), "the key column in the order of A");
      t.eq(frame.values[1], TOP.map(([u]) => emailOf(u)), "the e-mail of each key, null for the key with no document");
      t.eq(frame.rows, 10, "the rows of A");
      checkLookupMember(t, frame, 10, 9);

      // The console has no error (the runner also fails the case on one).
      t.eq(p.unexpectedProblems(), [], "the console has no error");
    },
  },

  {
    id: "B571",
    timeout: 200000,
    name: "the editor of a lookup: Add lookup and its template, a lexer error that marks the lookup area with the prefix Lookup:, Run and the line of the keys, the save writes lookup last, the load shows it, the tooltips at 8 counted queries and on a repeated panel (9.22b)",
    skip: probe && probe.driver === false ? NO_DRIVER : undefined,
    async run(t) {
      const server = await serverOf(t, "lj571");
      const rep = panel(2, "stat", "Host ${host}", ["SELECT '${host:csv}' AS host, 1 AS n"], { grid: { x: 0, y: 12, w: 12, h: 4 } });
      rep.repeat = { variable: "host", direction: "h" };
      const d = doc("lj571", "Lookup editor", [section(null, [panel(1, "table", "Top 10 users", TOP_SQL, { grid: { x: 0, y: 0, w: 24, h: 12 } }), rep])], { variables: [REPEAT_VAR] });
      await create(t, server, d);
      const sources = (await (await fetch(server.url + "api/sources")).json()).items;
      const first = sources.find((s) => ["clickhouse", "postgres", "mongodb"].includes(s.kind));
      const template = {
        clickhouse: "SELECT id, name FROM my_table WHERE id IN ($__keys)",
        postgres: "SELECT id, name FROM my_table WHERE id IN ($__keys)",
        mongodb: '{"collection": "my_collection", "find": {"filter": {"id": {"$in": "${__keys:json}"}}, "projection": {"_id": 0, "id": 1, "name": 1}}}',
      }[first.kind];

      const p = await t.page({ width: 1600, height: 1000 });
      // A refused preview logs its failed fetch as a console error.
      t.allow(p, /Failed to load resource/);
      await p.goto(server.url + "d/lj571");
      await p.idle();
      await waitPanelsReady(p, [1]);
      await enterEdit(p);
      await openPanelEditor(p, 1);

      // "Add lookup" (rule 5): a small button with the text "Add lookup", active, under the SQL area of the query.
      let add = await addButton(p);
      t.eq([add && add.text, add && add.disabled, add && add.off], ["Add lookup", "false", false], "the button Add lookup is active");
      await p.click(p.tid("query-lookup-add"));
      await p.waitSel(p.tid("query-lookup-row"));
      // The row "Lookup" and the second SQL area with the template of the kind of the first source of a lookup kind (rules 6 to 8).
      let row = await lookupRow(p);
      t.eq([row.role, row.name], ["group", "Lookup"], "the row is a group with the name Lookup");
      t.eq(row.ids.filter((x) => x.startsWith("query-lookup-")), ["query-lookup-source", "query-lookup-key", "query-lookup-match", "query-lookup-fields", "query-lookup-delete"], "the controls of the row in their order");
      t.eq([row.source, row.key, row.match, row.fields, row.sql], [first.id, "id", "id", "name", template], "the lookup that Add lookup makes");
      t.eq(await addButton(p), null, "a query with a lookup has no button Add lookup");
      t.eq(await p.text(p.tid("query-lookup-matched")), "", "the line of the keys is empty before the first preview");

      // A lexer error in the text of the lookup (7.5): an open string on line 2 of a ClickHouse lookup. The error marks the
      // SQL area of the lookup, not the one of the query, and its message starts with "Lookup: " (rules 3 and 11).
      await p.select(p.tid("query-lookup-source"), "prod");
      await sleep(100);
      t.eq((await lookupRow(p)).sql, template, "a change of the source keeps the text (rule 6)");
      await p.fill(LOOKUP_INPUT, "SELECT id, name FROM my_table WHERE id IN ($__keys)\nAND name = 'open");
      await sleep(450);
      await runPreview(p);
      const lexer = await marks(p);
      t.eq(lexer, { lookup: ["2"], query: [] }, "the lexer error marks line 2 of the SQL area of the lookup only");
      const messages = await errorMessages(p);
      t.assert(messages.length >= 1 && messages.every((m) => m.replace(/^\[[a-z_]+\] /, "").startsWith("Lookup: ")), "the error starts with Lookup: " + JSON.stringify(messages));
      t.eq(await p.text(p.tid("query-lookup-matched")), "", "the line of the keys is empty after an error");

      // The lookup of the owner: the MongoDB source, the find with ${__keys:json_number}, the key and the match user_id,
      // and the field email.
      await p.select(p.tid("query-lookup-source"), MG_ID);
      await sleep(100);
      await p.fill(LOOKUP_INPUT, findText(["email"]));
      await p.fill(p.tid("query-lookup-key"), "user_id");
      await p.fill(p.tid("query-lookup-match"), "user_id");
      await p.fill(p.tid("query-lookup-fields"), "email");
      await sleep(450);
      row = await lookupRow(p);
      t.eq([row.source, row.key, row.match, row.fields, row.sql], [MG_ID, "user_id", "user_id", "email", findText(["email"])], "the row holds the lookup of the owner");

      // "Run" sends one preview of the query with its lookup in `data.query` (rule 9), shows the frame and the line of the keys (rule 10).
      await runPreview(p);
      const previews = p.requests.filter((r) => r.method === "POST" && /\/api\/sources\/[^/]+\/preview$/.test(r.url));
      t.eq(previews.map((r) => [r.url.endsWith("/api/sources/prod/preview"), r.status]), [[true, 200]], "one preview on the source of the query, 200");
      const sent = JSON.parse(previews[0].body);
      t.eq(sent.panel.data.query.lookup, lookupOf(["email"]), "the body holds the lookup in data.query");
      t.eq(await errorMessages(p), [], "no error after the run");
      t.eq(await marks(p), { lookup: [], query: [] }, "no error mark after the run");
      t.eq(await p.text(p.tid("query-lookup-matched")), "Lookup: matched 9 of 10 keys.", "the line of the keys");
      await p.waitFor(`!!document.querySelector('${ED} [data-testid="table-1"] tbody tr')`, { what: "the table of the preview" });
      const shown = await tableOf(p, 1, ED);
      t.eq(shown.heads, ["user_id", "email", "orders"], "the frame of the preview has the field after the key");
      t.eq(shown.rows, TOP.map(([u, n]) => [String(u), emailOf(u) ?? "", String(n)]), "the rows of the preview in the order of the top 10");

      // The save writes `lookup` as the last member of `data.query`, with its members in the order of 4.25b (rule 9 of 4.25b).
      await backToDashboard(p);
      await saveDialog(p, "lookup");
      await p.waitFor(`!document.querySelector('[data-testid="save-dialog"]')`, { what: "the save" });
      await sleep(500);
      const saved = (await api(server).dashboard("lj571")).json.document;
      const query = saved.sections[0].panels[0].data.query;
      t.eq(Object.keys(query).pop(), "lookup", "lookup is the last member of data.query: " + JSON.stringify(Object.keys(query)));
      t.eq(query.lookup, lookupOf(["email"]), "the saved lookup, with its members in the order of 4.25b");

      // A new load shows the lookup again.
      const q = await t.page({ width: 1600, height: 1000 });
      await q.goto(server.url + "d/lj571");
      await q.idle();
      await waitPanelsReady(q, [1]);
      await enterEdit(q);
      await openPanelEditor(q, 1);
      await q.waitSel(q.tid("query-lookup-row"));
      row = await lookupRow(q);
      t.eq([row.source, row.key, row.match, row.fields, row.sql], [MG_ID, "user_id", "user_id", "email", findText(["email"])], "the load shows the saved lookup");

      // 8 counted queries: the query, its lookup and 6 more queries. "Add lookup" on a query with no lookup is not active (rule 5).
      for (let i = 0; i < 6; i++) await q.click(q.tid("query-add"));
      t.eq(await q.count('[data-testid^="query-chip-"]'), 7, "7 queries and one lookup");
      await q.click(q.tid("query-chip-B"));
      await q.waitSel(q.tid("query-lookup-add"));
      const limit = "A panel has 8 queries at most. A lookup counts as one query.";
      add = await addButton(q);
      t.eq([add.disabled, add.off, add.tip, add.title], ["true", true, limit, limit], "the button at 8 counted queries and its tooltip");
      await q.click(q.tid("query-lookup-add"));
      await sleep(200);
      t.eq(await q.exists(q.tid("query-lookup-row")), false, "a click on the inactive button adds no lookup");

      // A repeated panel: "Add lookup" is not active (rule 5).
      await backToDashboard(q);
      await openPanelEditor(q, 2);
      await q.waitSel(q.tid("query-lookup-add"));
      const repeated = "A panel with a repeat has no lookup.";
      add = await addButton(q);
      t.eq([add.disabled, add.off, add.tip, add.title], ["true", true, repeated, repeated], "the button on a repeated panel and its tooltip");
    },
  },

  {
    id: "B572",
    name: "a bar chart with a lookup: the UInt64 keys 9007199254740992 and 9007199254740993 join a MongoDB Int64 field and each one gets its own value; a table with the same query shows an empty cell for a key with no match (4.25b, rule 5)",
    skip: probe && probe.driver === false ? NO_DRIVER : undefined,
    async run(t) {
      const server = await serverOf(t, "lj572");
      const bars = withLookup(
        panel(1, "barchart", "Scores", BIG_SQL, { grid: { x: 0, y: 0, w: 24, h: 10 }, transforms: [organizeHide(["user_id"])], options: { x_field: "name", show_values: "always" } }),
        lookupOf(["score"]),
      );
      const table = withLookup(panel(2, "table", "Scores", BIG_SQL, { grid: { x: 0, y: 10, w: 24, h: 8 } }), lookupOf(["score"]));
      await create(t, server, doc("lj572", "Big keys", [section(null, [bars, table])]));

      const p = await t.page({ width: 1600, height: 1000 });
      await p.recordCanvasText();
      await p.goto(server.url + "d/lj572");
      await p.idle();
      await waitPanelsReady(p, [1, 2]);

      // The frame: each key keeps its exact text and gets the score of its own document (7.94).
      const frame = await replay(t, p, 1);
      t.eq(frame.columns.map((c) => [c.name, c.kind]), [["user_id", "number_text"], ["score", "number"], ["name", "text"]], "the columns of the frame");
      t.eq(frame.values[0], BIG, "the keys above 2^53 keep their exact text");
      t.eq(frame.values[1], BIG_SCORES, "each key gets its own score, null for the key with no document");
      checkLookupMember(t, frame, 3, 2);

      // The bar chart: the value text over each bar is the score of its own key. The case pairs each value text with the
      // nearest label of the x axis.
      const drawn = await p.eval(`(() => {
        const c = document.querySelector('[data-testid="panel-1"] canvas.chartCore__canvas');
        const all = c ? window.__canvasTexts(c) : [];
        const xs = all.filter((t) => t.align === "center" && t.baseline === "top").map((t) => ({ text: t.text, x: t.x }));
        const values = all.filter((t) => t.align === "center" && t.baseline === "alphabetic").map((t) => ({ text: t.text, x: t.x }));
        return { xs, values };
      })()`);
      t.eq(drawn.xs.map((x) => x.text), BIG_NAMES, "the x axis has one label for each key");
      const pairs = drawn.values.map((v) => [drawn.xs.reduce((a, b) => (Math.abs(b.x - v.x) < Math.abs(a.x - v.x) ? b : a)).text, v.text]);
      t.eq(pairs, [["k0", "41"], ["k1", "73"]], "each bar has the score of its own key, and the key with no match has no bar");

      // The table with the same query: the exact keys, and an empty cell for the key with no match.
      const cells = await tableOf(p, 2);
      t.eq(cells.heads, ["user_id", "score", "name"], "the columns of the table");
      t.eq(cells.rows, BIG.map((k, i) => [k, BIG_SCORES[i] === null ? "" : String(BIG_SCORES[i]), BIG_NAMES[i]]), "the rows of the table");
      t.eq(p.unexpectedProblems(), [], "the console has no error");
    },
  },
];
