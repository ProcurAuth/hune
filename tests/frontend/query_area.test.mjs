// SPDX-License-Identifier: MIT OR Apache-2.0
// The query area (30a.1 rules 2 and 3, 10.3). The test checks the functions of a list of `query_ops.js` (one ref space, 23.2). It also
// checks the host interface of `query_area.js` in the layout "strip" on a fake DOM. The browser cases of the panel editor test the page
// (B16, B17, B57, B151, B153, B209).
import test from "node:test";
import assert from "node:assert/strict";
import { byId, click, installFakeDom } from "./fake_dom.mjs";
import {
  addItem, addQuery, deleteAt, deleteQuery, firstFreeRef, freeRef, refError, refErrorIn, renameAt, renameQuery, setAt, setInstantAt, setQueryAt,
  setQueryInstant, setQuerySource, setSourceAt, withItems,
} from "../../web/js/editor/query_ops.js";
import { queriesOf } from "../../web/js/queries.js";

installFakeDom();
// The parts of the DOM that the area and its SQL area use, and that the shared fake DOM does not have.
Object.defineProperty(Node.prototype, "classList", {
  get() {
    const names = () => this.className.split(/\s+/).filter(Boolean);
    return {
      add: (...c) => { this.className = [...new Set([...names(), ...c])].join(" "); },
      remove: (...c) => { this.className = names().filter((n) => !c.includes(n)).join(" "); },
      contains: (c) => names().includes(c),
    };
  },
});
Node.prototype.replaceWith = function replaceWith(node) {
  const parent = this.parent;
  parent.children[parent.children.indexOf(this)] = node;
  node.parent = parent;
  this.parent = null;
};
document.createDocumentFragment = () => document.createElement("fragment");
globalThis.requestAnimationFrame = () => 0;
globalThis.cancelAnimationFrame = () => {};

const { createQueryArea, kindOf, sourceOptions } = await import("../../web/js/editor/query_area.js");
const { createScope } = await import("../../web/js/editor/forms/controls.js");
const { el } = await import("../../web/js/ui.js");

// --- the functions of a list ---------------------------------------------------------------------------------------------------------

// An alert has one ref space: the queries A and B, then the expressions C and D (23.2).
const queries = () => [
  { ref: "A", source: "ch", format: "time_series", sql: ["SELECT 1"], min_interval: null },
  { ref: "B", source: "prom", format: "time_series", sql: ["up"], instant: true },
];
const space = () => [...queries(), { ref: "C", type: "reduce", input: "A" }, { ref: "D", type: "threshold", input: "C" }];

test("the first free ref and the error of a ref read all the items of the list: a query cannot take the ref of an expression", () => {
  assert.equal(firstFreeRef(space()), "E");
  assert.equal(firstFreeRef(space().filter((x) => x.ref !== "B")), "B");
  assert.equal(firstFreeRef([]), "A");
  // The 52 refs A to AZ, all used: no free ref.
  const all = Array.from({ length: 52 }, (_, i) => ({ ref: i < 26 ? String.fromCharCode(65 + i) : `A${String.fromCharCode(39 + i)}` }));
  assert.equal(firstFreeRef(all), null);
  assert.equal(refErrorIn(space(), 0, "C"), "Another query has this name.");
  assert.equal(refErrorIn(space(), 0, "A"), "", "the item keeps its own ref");
  // Hune compares the bytes: `c` and `C` are two refs (23.2, rule 2).
  assert.equal(refErrorIn(space(), 0, "c"), "");
  assert.match(refErrorIn(space(), 0, "1x"), /starts with a letter/);
  assert.match(refErrorIn(space(), 0, "x".repeat(17)), /16 characters at most/);
  assert.equal(refErrorIn(space(), 0, "x".repeat(16)), "");
});

test("setAt sets the members of the item at the index, `undefined` removes a member, and no input changes", () => {
  const items = space();
  const before = JSON.stringify(items);
  const next = setAt(items, 1, { format: "table", instant: undefined });
  assert.deepEqual(next[1], { ref: "B", source: "prom", format: "table", sql: ["up"] });
  assert.equal(JSON.stringify(items), before, "the input is not changed");
  for (const i of [0, 2, 3]) assert.equal(next[i], items[i], `the item ${i} is the same object`);
  assert.deepEqual(setAt(items, 9, { format: "table" }), items, "an index out of the list changes nothing");
  assert.deepEqual(renameAt(items, 0, "Q")[0], { ...items[0], ref: "Q" });
});

test("setInstantAt and setSourceAt: `instant` is true or absent, and a source of another kind than prometheus removes it", () => {
  assert.equal(setInstantAt(queries(), 1, true)[1].instant, true);
  assert.ok(!Object.hasOwn(setInstantAt(queries(), 1, false)[1], "instant"));
  assert.ok(!Object.hasOwn(setInstantAt(queries(), 1, "yes")[1], "instant"), "only true writes the member");
  assert.deepEqual(setSourceAt(queries(), 1, "prom2", "prometheus")[1], { ...queries()[1], source: "prom2" });
  for (const kind of ["clickhouse", "postgres", "", "future"]) {
    const next = setSourceAt(queries(), 1, "x", kind)[1];
    assert.equal(next.source, "x");
    assert.ok(!Object.hasOwn(next, "instant"), kind);
  }
});

test("addItem adds the first free ref with the source and the format of the item at the index; deleteAt keeps the last item", () => {
  const added = addItem(space(), 1);
  assert.equal(added.length, 5);
  assert.deepEqual(added[4], { ref: "E", source: "prom", format: "time_series", sql: [""] }, "no `instant`, no `hide` and no `lookup` of the copied query");
  assert.deepEqual(addItem(queries(), 7)[2], { ref: "C", source: "ch", format: "time_series", sql: [""] }, "an index out of the list copies the first item");
  assert.deepEqual(deleteAt(space(), 0).map((x) => x.ref), ["B", "C", "D"]);
  const one = [queries()[0]];
  assert.equal(deleteAt(one, 0), one, "the last item stays");
});

test("the functions of a panel are the functions of a list on the queries of the panel (withItems)", () => {
  const panel = {
    id: 1, type: "timeseries", title: "t",
    data: { query: { source: "ch", format: "time_series", sql: ["SELECT 1"], min_interval: "1m", max_data_points: null, time_from: "now-1h" } },
    transforms: [], fields: { defaults: {}, overrides: [{ match: { by: "query", value: "A" }, set: { unit: "ms" } }] }, options: {},
  };
  const two = addQuery(panel, 0);
  assert.deepEqual(two, withItems(panel, (items) => addItem(items, 0)));
  assert.equal(freeRef(two), firstFreeRef(queriesOf(two)));
  assert.equal(refError(two, 1, "A"), refErrorIn(queriesOf(two), 1, "A"));
  assert.deepEqual(setQueryAt(two, 1, { sql: ["SELECT 2"] }), withItems(two, (items) => setAt(items, 1, { sql: ["SELECT 2"] })));
  assert.deepEqual(setQueryInstant(two, 0, true), withItems(two, (items) => setInstantAt(items, 0, true)));
  assert.deepEqual(setQuerySource(setQueryInstant(two, 0, true), 0, "c2", "clickhouse"), withItems(two, (items) => setSourceAt(items, 0, "c2", "clickhouse")));
  assert.deepEqual(deleteQuery(two, 0), withItems(two, (items) => deleteAt(items, 0)));
  // The members of the panel stay in `data.query` when the first query leaves.
  assert.equal(deleteQuery(two, 0).data.query.min_interval, "1m");
  // A rename of a panel also changes the matchers `query` (10.3); the function of a list changes the items only.
  const renamed = renameQuery(two, 0, "Q");
  assert.deepEqual(renamed.data, withItems(two, (items) => renameAt(items, 0, "Q")).data);
  assert.equal(renamed.fields.overrides[0].match.value, "Q");
  assert.equal(withItems(two, (items) => renameAt(items, 0, "Q")).fields.overrides[0].match.value, "A");
});

// --- the host interface (layout "strip") -----------------------------------------------------------------------------------------------

const SOURCES = [{ id: "ch", kind: "clickhouse", label: "Main", state: "up" }, { id: "prom", kind: "prometheus", state: "up" }];

// A host with a list of its own and an eye with no member, as the alert builder has it (30a.10 rule 5). `log` holds the calls of the hooks.
function makeHost(extra = {}) {
  const log = [];
  const draft = { items: queries(), at: 0, hidden: new Set([1]) };
  const host = {
    layout: "strip",
    items: () => draft.items,
    apply: (fn) => {
      draft.items = fn(draft.items);
      log.push("apply");
    },
    sources: () => SOURCES,
    errors: (index) => (index === 0 ? [1] : []),
    eye: {
      hidden: (index) => draft.hidden.has(index),
      set: (index, hide) => {
        if (hide) draft.hidden.add(index);
        else draft.hidden.delete(index);
        log.push(`eye ${index} ${hide}`);
      },
    },
    scope: createScope(),
    at: () => draft.at,
    select: (index) => {
      draft.at = index;
      log.push(`select ${index}`);
    },
    formats: ["table", "time_series"],
    refusal: () => "",
    add: addItem,
    rename: (index, ref, final, done) => {
      log.push(`rename ${index} ${ref} ${final}`);
      draft.items = renameAt(draft.items, index, ref);
      done(true);
    },
    variables: () => [],
    run: () => log.push("run"),
    onSource: (index) => log.push(`source ${index}`),
    row: (q, index) => [el("span", { dataset: { testid: "host-row" }, text: `${q.ref} ${index}` })],
    below: (q, index, sql) => [sql.el, el("p", { dataset: { testid: "host-below" }, text: `${q.ref} ${index}` })],
    ...extra,
  };
  return { host, draft, log };
}

test("the area refuses a layout that it does not have", () => {
  for (const layout of ["grid", undefined, "STRIP", "Cards"]) assert.throws(() => createQueryArea(makeHost({ layout }).host), /query area: unknown layout/);
});

test("the strip: the chips of the items, the query on view, the eye of the host, and the nodes of the host in their places", () => {
  const { host, draft } = makeHost();
  draft.at = 1;
  const area = createQueryArea(host);
  assert.equal(area.el.className, "qarea");
  // The order of 10.3: the chips, the row, then the nodes of `below` with the SQL area.
  assert.deepEqual(area.el.children.map((n) => n.className || n.dataset.testid), ["qchips", "qbar", "sqlbox", "host-below"]);
  assert.equal(area.el.children[2], area.sql.el);
  assert.equal(byId(area.el, "host-below").textContent, "B 1", "`below` gets the query on view and its index");
  assert.equal(byId(area.el, "query-chip-B").getAttribute("aria-pressed"), "true");
  assert.equal(byId(area.el, "query-chip-A").getAttribute("aria-pressed"), "false");
  assert.equal(byId(area.el, "query-chip-B").getAttribute("aria-label"), "Query B, hidden");
  assert.equal(byId(area.el, "query-hide-B").getAttribute("aria-pressed"), "true");
  assert.equal(byId(area.el, "query-hide-A").getAttribute("data-tooltip"), "Hide the query");
  assert.ok(byId(area.el, "query-delete-A") && byId(area.el, "query-delete-B"), "two queries: each chip has Delete");
  // The row: Source, Format, Instant, Name, then the nodes of `row`.
  const row = area.el.children[1];
  assert.equal(row.getAttribute("aria-label"), "Query settings");
  assert.equal(row.children.length, 5);
  assert.equal(row.children[4].textContent, "B 1");
  assert.equal(byId(area.el, "query-ref").value, "B");
  assert.equal(row.children[2].hidden, false, "a prometheus source shows Instant");
  assert.equal(byId(area.el, "query-instant").checked, true);
  assert.deepEqual(row.querySelectorAll(".seg__item").map((n) => [n.textContent, n.getAttribute("aria-pressed")]), [["Table", "false"], ["Time series", "true"]]);
});

test("the source select: the label, the kind and the state of each source, and a source that the list does not hold", () => {
  assert.deepEqual(sourceOptions(SOURCES, "gone"), [["gone", "gone (not available to you)"], ["ch", "Main (ClickHouse, up)"], ["prom", "prom (Prometheus, up)"]]);
  assert.deepEqual(sourceOptions([{ id: "x", kind: "future" }], "x"), [["x", "x (future)"]]);
  assert.equal(kindOf(SOURCES, "prom"), "prometheus");
  assert.equal(kindOf(SOURCES, "gone"), "");
  const { host } = makeHost();
  const area = createQueryArea(host);
  const select = area.el.querySelector(".qbar select");
  assert.deepEqual(select.children.map((o) => o.textContent), ["Main (ClickHouse, up)", "prom (Prometheus, up)"]);
  assert.equal(area.el.children[1].children[2].hidden, true, "a clickhouse source hides Instant");
});

test("each control changes the draft through `apply` with a function of a list, at the query on view", () => {
  const { host, draft, log } = makeHost();
  draft.at = 1;
  const area = createQueryArea(host);
  click(area.el, "query-instant");
  assert.ok(!Object.hasOwn(draft.items[1], "instant"), "a clear box removes the member");
  click(area.el, "query-instant");
  assert.equal(draft.items[1].instant, true);
  area.el.querySelectorAll(".seg__item")[0].dispatch("click");
  assert.equal(draft.items[1].format, "table");
  // A source of another kind removes `instant` in the same change, hides the box and calls `onSource`.
  const select = area.el.querySelector(".qbar select");
  select.value = "ch";
  select.dispatch("change");
  assert.deepEqual(draft.items[1], { ref: "B", source: "ch", format: "table", sql: ["up"] });
  assert.equal(area.el.children[1].children[2].hidden, true);
  assert.equal(byId(area.el, "query-instant").checked, false);
  assert.equal(log.at(-1), "source 1");
  // The SQL area writes its lines to the query on view.
  area.sql.el.querySelector("textarea").value = "SELECT 3\nFROM t";
  area.sql.flush();
  assert.deepEqual(draft.items[1].sql, ["SELECT 3", "FROM t"]);
  assert.deepEqual(draft.items[0], queries()[0], "the other query does not change");
});

test("the chips: a choice, the eye, Delete and Add query call the host, and a refusal keeps Add query off", () => {
  const { host, draft, log } = makeHost();
  draft.items = [...queries(), { ref: "C", source: "ch", format: "table", sql: ["SELECT 2"] }, { ref: "D", source: "prom", format: "table", sql: ["up"] }];
  draft.at = 2;
  let area = createQueryArea(host);
  click(area.el, "query-chip-A");
  assert.deepEqual(log.splice(0), ["select 0"]);
  draft.at = 2;
  click(area.el, "query-hide-A");
  assert.deepEqual(log.splice(0), ["eye 0 true", "select 2"], "the eye of the host, then the same query on view again");
  assert.ok(draft.hidden.has(0));
  // A delete before the query on view moves the selection with it: C stays on view.
  click(area.el, "query-delete-A");
  assert.deepEqual(draft.items.map((x) => x.ref), ["B", "C", "D"]);
  assert.deepEqual(log.splice(0), ["apply", "select 1"]);
  // A delete of the last query on view puts the query before it on view.
  draft.at = 2;
  click(createQueryArea(host).el, "query-delete-D");
  assert.deepEqual(log.splice(0), ["apply", "select 1"]);
  area = createQueryArea(host);
  click(area.el, "query-add");
  assert.deepEqual(draft.items.map((x) => x.ref), ["B", "C", "A"], "the first free ref");
  assert.deepEqual(draft.items[2], { ref: "A", source: "ch", format: "table", sql: [""] }, "`add` gets the query on view");
  assert.deepEqual(log.splice(0), ["apply", "select 2"]);
  const refused = makeHost({ refusal: () => "A panel has 8 queries at most." });
  area = createQueryArea(refused.host);
  const add = byId(area.el, "query-add");
  assert.equal(add.getAttribute("aria-disabled"), "true");
  assert.equal(add.getAttribute("data-tooltip"), "A panel has 8 queries at most.");
  click(area.el, "query-add");
  assert.deepEqual(refused.log, [], "a click on a refused Add query changes nothing");
  assert.equal(byId(createQueryArea(makeHost({ items: () => [queries()[0]] }).host).el, "query-delete-A"), null, "one query: no Delete");
});

test("Name: the area checks the text over all the items, and the host renames; `done` draws the chips again or puts the old name back", () => {
  const { host, draft, log } = makeHost();
  const area = createQueryArea(host);
  const name = byId(area.el, "query-ref");
  const error = () => area.el.querySelectorAll(".field-error").filter((n) => !n.hidden).map((n) => n.textContent);
  name.value = "B";
  name.dispatch("input");
  host.scope.flush();
  assert.deepEqual(error(), ["Another query has this name."]);
  name.value = "9";
  name.dispatch("change");
  assert.match(error()[0], /starts with a letter/);
  assert.deepEqual(log, [], "no rename for a text with an error");
  // A valid text applies at the flush of the host scope (300 ms after the last key), then at the end of the entry.
  name.value = " Q ";
  name.dispatch("input");
  assert.deepEqual(log, [], "the rename waits for the debounce");
  host.scope.flush();
  assert.deepEqual(log.splice(0), ["rename 0 Q false"]);
  assert.deepEqual(error(), []);
  assert.ok(byId(area.el, "query-chip-Q"), "done(true) draws the chips again");
  assert.equal(draft.items[0].ref, "Q");
  name.dispatch("change");
  assert.deepEqual(log, [], "the same name again is no rename");
  // A host that does not apply: done(false) puts the old name back in the field.
  const cancel = makeHost({ rename: (index, ref, final, done) => done(false) });
  const other = createQueryArea(cancel.host);
  const field = byId(other.el, "query-ref");
  field.value = "Z";
  field.dispatch("change");
  assert.equal(field.value, "A");
  assert.equal(cancel.draft.items[0].ref, "A");
});

test("mark() reads `errors` for the query on view and marks its lines in the SQL area", () => {
  const { host, draft } = makeHost();
  const calls = [];
  host.errors = (index) => {
    calls.push(index);
    return index === 0 ? [1] : [];
  };
  const area = createQueryArea(host);
  area.mark();
  assert.deepEqual(calls, [0]);
  assert.deepEqual(area.sql.el.querySelectorAll(".sql__no--error").map((n) => n.textContent), ["1"]);
  draft.at = 1;
  area.mark();
  assert.deepEqual(calls, [0, 1]);
  assert.deepEqual(area.sql.el.querySelectorAll(".sql__no--error"), []);
});

// --- the layout "cards" of the alert builder (30a.10) -------------------------------------------------------------------------------------

// The ref space of an alert: two queries, then two expressions (23.2). The host keeps the list and logs the calls of its hooks.
function makeCardsHost(extra = {}) {
  const log = [];
  const draft = { items: [{ ref: "A", min_interval: null }, ...queries().slice(1), { ref: "C", kind: "reduce", input: "A" }, { ref: "D", kind: "threshold", input: "C" }], hidden: new Set() };
  const count = () => draft.items.filter((x) => !("kind" in x)).length;
  const host = {
    layout: "cards",
    items: () => draft.items,
    count,
    apply: (fn) => {
      draft.items = fn(draft.items);
      log.push("apply");
    },
    sources: () => SOURCES,
    errors: (index) => (index === 1 ? [1] : []),
    eye: { hidden: (index) => draft.hidden.has(index), set: (index, hide) => (hide ? draft.hidden.add(index) : draft.hidden.delete(index)) },
    scope: createScope(),
    formats: ["table", "time_series"],
    refusal: () => "",
    add: (items) => [...items.slice(0, count()), { ref: firstFreeRef(items), min_interval: null }, ...items.slice(count())],
    rename: (index, ref, final, done) => {
      log.push(`rename ${index} ${ref}`);
      draft.items = renameAt(draft.items, index, ref);
      done(true);
    },
    variables: () => [],
    onSource: (index) => log.push(`source ${index}`),
    head: (q, index) => [el("span", { dataset: { testid: "host-head" }, text: `${q.ref} ${index}` })],
    row: (q, index) => [el("span", { dataset: { testid: "host-row" }, text: `${q.ref} ${index}` })],
    below: (q, index) => [el("p", { dataset: { testid: "host-below" }, text: `${q.ref} ${index}` })],
    changed: (what, index, ref) => log.push(`changed ${what} ${index} ${ref}`),
    readOnly: false,
    ...extra,
  };
  return { host, draft, log };
}

test("cards: one card for each query of the ref space, its head, its row and the nodes of the host, then Add query (30a.10)", () => {
  const { host } = makeCardsHost();
  const area = createQueryArea(host);
  assert.equal(area.el.className, "qarea qarea--cards");
  const cards = area.el.children.filter((n) => n.tag === "section");
  assert.deepEqual(cards.map((n) => n.dataset.testid), ["alert-query-A", "alert-query-B"], "no card for an expression");
  assert.equal(cards[0].getAttribute("aria-label"), "Query A");
  assert.equal(area.sqls.length, 2);
  // A query with no source shows "Choose a source", and a query with no format has no pressed segment.
  const select = cards[0].querySelector(".qbar select");
  assert.equal(select.children[0].textContent, "Choose a source");
  assert.equal(select.value, "");
  assert.deepEqual(cards[0].querySelectorAll(".seg__item").map((n) => n.getAttribute("aria-pressed")), ["false", "false"]);
  assert.equal(cards[0].querySelector(".seg").getAttribute("aria-label"), "Format of query A");
  // The head: the chip with the eye, Delete with 2 queries or more, then the nodes of the host.
  assert.equal(byId(cards[0], "query-hide-A").getAttribute("aria-label"), "Hide query A in the chart of the Dry run");
  assert.equal(byId(cards[0], "query-hide-A").getAttribute("data-tooltip"), "Hide it from the chart");
  assert.equal(byId(cards[0], "query-delete-A").getAttribute("aria-label"), "Delete query A");
  assert.equal(byId(cards[1], "host-head").textContent, "B 1");
  assert.equal(cards[1].querySelector(".qbar").getAttribute("aria-label"), "Settings of query B");
  assert.equal(byId(cards[1], "host-row").textContent, "B 1");
  assert.equal(byId(cards[1], "host-below").textContent, "B 1");
  assert.equal(area.sqls[1].el.querySelector("textarea").getAttribute("aria-label"), "Query B: PromQL");
  assert.equal(area.sqls[0].el.querySelector("textarea").getAttribute("aria-label"), "Query A: SQL");
  assert.ok(byId(area.el, "query-add"));
  area.mark();
  assert.deepEqual(area.sqls[1].el.querySelectorAll(".sql__no--error").map((n) => n.textContent), ["1"], "each card marks its own lines");
  const one = makeCardsHost();
  one.draft.items = one.draft.items.filter((x) => x.ref !== "B");
  assert.equal(byId(createQueryArea(one.host).el, "query-delete-A"), null, "one query: no Delete");
});

test("cards: each control writes its own query; an empty text removes `sql`; Add, Delete, the eye and a refusal call `changed`", () => {
  const { host, draft, log } = makeCardsHost();
  const area = createQueryArea(host);
  const cards = area.el.children.filter((n) => n.tag === "section");
  const select = cards[0].querySelector(".qbar select");
  select.value = "prom";
  select.dispatch("change");
  assert.deepEqual(draft.items[0], { ref: "A", min_interval: null, source: "prom" });
  assert.equal(log.at(-1), "source 0");
  cards[0].querySelectorAll(".seg__item")[1].dispatch("click");
  assert.equal(draft.items[0].format, "time_series");
  area.sqls[0].el.querySelector("textarea").value = "up";
  area.sqls[0].flush();
  assert.deepEqual(draft.items[0].sql, ["up"]);
  area.sqls[0].el.querySelector("textarea").value = "";
  area.sqls[0].flush();
  assert.ok(!Object.hasOwn(draft.items[0], "sql"), "an empty text leaves `sql` out (30a.10 rule 6)");
  assert.deepEqual(draft.items[1], queries()[1], "the other query does not change");
  log.splice(0);
  click(area.el, "query-hide-B");
  assert.ok(draft.hidden.has(1));
  assert.deepEqual(log.splice(0), ["changed eye 1 B"]);
  click(area.el, "query-add");
  assert.deepEqual(draft.items.map((x) => x.ref), ["A", "B", "E", "C", "D"], "the new query goes after the last query, with the first free ref");
  assert.deepEqual(log.splice(0), ["apply", "changed add 2 "]);
  click(createQueryArea(host).el, "query-delete-B");
  assert.deepEqual(draft.items.map((x) => x.ref), ["A", "E", "C", "D"]);
  assert.deepEqual(log.splice(0), ["apply", "changed delete 1 B"]);
  const refused = makeCardsHost({ refusal: () => "8 queries at most" });
  const add = byId(createQueryArea(refused.host).el, "query-add");
  assert.equal(add.getAttribute("aria-disabled"), "true");
  assert.equal(add.getAttribute("data-tooltip"), "8 queries at most");
  add.dispatch("click");
  assert.deepEqual(refused.log, ["changed refused -1 "], "no change of the draft");
});

test("cards: a query with the Format Table shows the hint of the types (23.21) and the hint follows the Format", () => {
  const { host, draft } = makeCardsHost();
  const area = createQueryArea(host);
  const card = area.el.children.filter((n) => n.tag === "section")[0];
  const hint = byId(card, "query-table-hint-A");
  assert.equal(hint.hidden, true, "no format: no hint");
  card.querySelectorAll(".seg__item")[0].dispatch("click");
  assert.equal(draft.items[0].format, "table");
  assert.equal(hint.hidden, false);
  assert.equal(hint.textContent, "A table query gives numbers. Threshold reads it directly. Reduce and Resample need a time series.");
  // The hint is under the row of the card and above the text.
  assert.equal(card.children.indexOf(hint), card.children.findIndex((n) => n.className === "qbar") + 1);
  card.querySelectorAll(".seg__item")[1].dispatch("click");
  assert.equal(draft.items[0].format, "time_series");
  assert.equal(hint.hidden, true);
  // A card that starts with the format Table shows the hint at once.
  const table = makeCardsHost();
  table.draft.items[0] = { ...table.draft.items[0], format: "table" };
  assert.equal(byId(createQueryArea(table.host).el, "query-table-hint-A").hidden, false);
});

test("cards: a rename checks the whole ref space, so a query cannot take the ref of an expression (23.2)", () => {
  const { host, draft, log } = makeCardsHost();
  const area = createQueryArea(host);
  const name = area.el.querySelectorAll("[data-testid=query-ref]")[1];
  name.value = "C";
  name.dispatch("change");
  assert.deepEqual(log, []);
  assert.deepEqual(area.el.querySelectorAll(".field-error").filter((n) => !n.hidden).map((n) => n.textContent), ["Another query has this name."]);
  name.value = "Q";
  name.dispatch("change");
  assert.deepEqual(log, ["rename 1 Q"]);
  assert.equal(draft.items[1].ref, "Q");
});

test("cards in read mode: no control that changes the draft is active, and the eye stays (30a.9)", () => {
  const { host } = makeCardsHost({ readOnly: true });
  const area = createQueryArea(host);
  assert.equal(byId(area.el, "query-add").hidden, true);
  assert.equal(byId(area.el, "query-delete-A"), null);
  assert.ok(byId(area.el, "query-hide-A"));
  assert.equal(area.el.querySelector(".qbar select").disabled, true);
  assert.ok(area.el.querySelectorAll(".seg__item").every((n) => n.disabled === true));
  assert.equal(area.el.querySelectorAll("[data-testid=query-ref]")[0].readOnly, true);
  assert.equal(area.sqls[0].el.querySelector("textarea").readOnly, true);
  // The mockup of 0.11: a read-only text has no Format and no drag grip.
  assert.equal(area.sqls[0].el.querySelector("[data-testid=sql-format]").hidden, true);
  assert.equal(area.sqls[0].el.querySelector("[data-testid=sql-grip]").hidden, true);
});
