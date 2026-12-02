// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-132 (16.10a, 10.3, 10.3d): the editor of a PromQL text. The check box "Instant" and the member `instant`, the kind `prometheus` in
// the lists of kinds, and the placeholders that `sqlscan.js` finds in a PromQL text. The refusal of the format and the colours of the
// SQL area are in sql_editor_dom.test.mjs (they need the fake DOM of the text area).
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { findMacros, findVariableNames, setPromqlReader } from "../../web/js/sqlscan.js";
import { promqlSegments } from "../../web/js/editor/ast/tokens_promql.js";
import { addQuery, deleteQuery, hasInstant, hideQuery, renameQuery, setQueryAt, setQueryInstant, setQuerySource } from "../../web/js/editor/query_ops.js";
import { setQueryMember } from "../../web/js/editor/forms/model.js";
import { annotationSources } from "../../web/js/editor/forms/annotations.js";
import { queriesOf } from "../../web/js/queries.js";

const read = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), "utf8");

const panel = () => ({
  id: 1, type: "timeseries", title: "t",
  data: { query: { source: "prom", format: "time_series", sql: ["up"], min_interval: null, max_data_points: null } },
  transforms: [], fields: { defaults: {}, overrides: [] }, options: {},
});

test("FE-132: the check box is for a prometheus source only", () => {
  assert.equal(hasInstant("prometheus"), true);
  for (const kind of ["clickhouse", "postgres", "mongodb", "kafka", "", undefined, "future"]) assert.equal(hasInstant(kind), false, String(kind));
});

test("FE-132: a checked box writes instant true, in the place of the table of 4.15, and a clear box removes the member", () => {
  const on = setQueryInstant(panel(), 0, true);
  assert.deepEqual(Object.keys(on.data.query), ["source", "format", "sql", "min_interval", "max_data_points", "instant"]);
  assert.equal(on.data.query.instant, true);
  const off = setQueryInstant(on, 0, false);
  assert.ok(!Object.hasOwn(off.data.query, "instant"));
  assert.deepEqual(off, panel());
  // A query with ref and hide has the member after them.
  const more = setQueryInstant(hideQuery(renameQuery(panel(), 0, "Q"), 0, true), 0, true);
  assert.deepEqual(Object.keys(more.data.query), ["source", "format", "sql", "min_interval", "max_data_points", "ref", "hide", "instant"]);
  assert.equal(setQueryMember({ source: "a", instant: true, hide: true, ref: "B" }, "sql", ["x"]).instant, true);
  assert.deepEqual(Object.keys(setQueryMember({ instant: true, hide: true, ref: "B", sql: ["x"], source: "a" }, "format", "table")), ["source", "format", "sql", "ref", "hide", "instant"]);
});

test("FE-132: an extra query has the member in the order of 4.15a, and each edit of a query keeps it", () => {
  const two = setQueryInstant(addQuery(panel(), 0), 1, true);
  assert.deepEqual(two.data.extra_queries, [{ ref: "B", source: "prom", format: "time_series", sql: [""], instant: true }]);
  const hidden = hideQuery(two, 1, true);
  assert.deepEqual(Object.keys(hidden.data.extra_queries[0]), ["ref", "source", "format", "sql", "hide", "instant"]);
  // An edit of the text, the format and the name, a new query and a delete keep the member of the other queries.
  const edited = setQueryAt(setQueryInstant(two, 0, true), 1, { sql: ["rate(x[5m])"], format: "table" });
  assert.deepEqual(queriesOf(edited).map((q) => q.instant), [true, true]);
  assert.deepEqual(queriesOf(renameQuery(edited, 1, "Z")).map((q) => q.instant), [true, true]);
  assert.deepEqual(queriesOf(addQuery(edited, 0)).map((q) => q.instant), [true, true, undefined]);
  assert.deepEqual(queriesOf(deleteQuery(edited, 0)).map((q) => q.instant), [true]);
  // The new query does not take the member of the query that it copies: it is a range query.
  assert.equal(queriesOf(addQuery(setQueryInstant(panel(), 0, true), 0))[1].instant, undefined);
});

test("FE-132: a change of the source to another kind removes the member, and to a prometheus source keeps it", () => {
  const on = setQueryInstant(panel(), 0, true);
  assert.equal(setQuerySource(on, 0, "prom2", "prometheus").data.query.instant, true);
  assert.equal(setQuerySource(on, 0, "prom2", "prometheus").data.query.source, "prom2");
  for (const kind of ["clickhouse", "postgres", "mongodb", "kafka", "", "future"]) {
    const next = setQuerySource(on, 0, "other", kind);
    assert.equal(next.data.query.source, "other");
    assert.ok(!Object.hasOwn(next.data.query, "instant"), kind);
  }
  // The member of the extra query goes too, and the member of the first query stays.
  const two = setQueryInstant(setQueryInstant(addQuery(on, 0), 1, true), 0, true);
  const next = setQuerySource(two, 1, "ch", "clickhouse");
  assert.deepEqual(queriesOf(next).map((q) => [q.source, q.instant]), [["prom", true], ["ch", undefined]]);
  assert.ok(!Object.hasOwn(next.data.extra_queries[0], "instant"));
});

test("FE-132: the panel editor shows the box for the kind, names the kind Prometheus, and the annotation form lists the kind", () => {
  // The row of the panel editor is in the query area (30a.1 rule 2). The parts of the row write the query at `at()`; the layout "strip" gives
  // the query on view, `host.at()`, and each change is a function of a list.
  const editor = read("web/js/editor/query_area.js");
  assert.match(editor, /SOURCE_KINDS = \{[^}]*prometheus: "Prometheus"[^}]*\}/);
  assert.match(editor, /testid: "query-instant"/);
  assert.match(editor, /label: "Instant"/);
  assert.match(editor, /hidden: !hasInstant\(kindOfSource\(q\.source\)\)/);
  assert.match(editor, /setSourceAt\(x, at\(\), source\.control\.value, kind\)/);
  assert.match(editor, /setInstantAt\(x, at\(\), checked\)/);
  assert.match(editor, /rowParts\(rowHost, q, \(\) => host\.at\(\), \(\) => sql\)/);
  assert.match(read("web/js/editor/panel_editor.js"), /createQueryArea\(\{\s*layout: "strip",/);
  const annotations = read("web/js/editor/forms/annotations.js");
  assert.match(annotations, /ANNOTATION_KINDS = \["clickhouse", "postgres", "mongodb", "kafka", "prometheus", "mysql", "redis"\]/);
  assert.match(annotations, /hint: "A ClickHouse, PostgreSQL, MongoDB, Kafka, Prometheus, MySQL or Redis source\."/);
  assert.deepEqual(annotationSources([{ id: "p", kind: "prometheus" }, { id: "x", kind: "future" }]).map((s) => s.id), ["p"]);
});

test("FE-132: the editor loads PromQL on demand: the page modules never import it, and the editor imports it with a quoted path", () => {
  const editor = read("web/js/editor/sql_editor.js");
  assert.match(editor, /import\("\.\/ast\/tokens_promql\.js"\)/);
  assert.ok(!/^import .*promql/m.test(editor), "no static import of PromQL in the SQL area");
  assert.ok(!/promql/i.test(read("web/js/sqlscan.js").replace(/\/\/.*$/gm, "").replace(/setPromqlReader|promqlReader/g, "")), "sqlscan.js does not import the lexer of PromQL");
  const lexer = read("web/js/promql_lex.js");
  assert.ok(!/^import /m.test(lexer), "the lexer has no import");
});

// The names that the scan finds in a PromQL text. The module of the editor registers the reader of PromQL when it loads (it did above).
const NAMES = [
  ["a matcher value", 'up{job="$job"}', ["job"], []],
  ["the three forms", 'up{a="$a", b="${b}", c=~"${c:regex}"}', ["a", "b", "c"], []],
  ["a raw string", "up{a=`$raw`}", ["raw"], []],
  ["a single quote string", "up{a='$q'}", ["q"], []],
  ["a string with an escaped quote", 'up{a="\\"$after"}', ["after"], []],
  ["a placeholder in code", "up{a=\"b\"} + $code", ["code"], []],
  ["a braced placeholder in code", "up + ${braced}", ["braced"], []],
  ["the macros are not variables", "rate(x[$__rate_interval]) + $__interval_ms + ${__range_s} + $v", ["v"], ["__rate_interval", "__interval_ms", "__range_s"]],
  ["a string with a macro", 'up{a="$__interval $x"}', ["x"], ["__interval"]],
  ["an unknown format is not read", 'up{a="${a:unknown}"}', [], []],
  ["a name of a label_values form", 'label_values(up{job=~"$job"}, instance)', ["job"], []],
  ["two lines", 'sum(rate(x{a="$a"}[5m]))\n  / sum(rate(y{b="$b"}[5m]))', ["a", "b"], []],
  ["first use order", 'x{a="$b", c="$a", d="${b}"}', ["b", "a"], []],
];

for (const [name, text, names, macros] of NAMES) {
  test(`FE-132: sqlscan finds the placeholders of a PromQL text: ${name}`, () => {
    assert.deepEqual(findVariableNames(text), names);
    assert.deepEqual(findMacros(text), macros);
  });
}

test("FE-132: a string never hides a placeholder, and a comment keeps the names that the other readers find", () => {
  // The reader of PromQL reads each string, so a placeholder in a string is found in the three forms of a quote mark.
  assert.deepEqual(findVariableNames("x{a=\"$p\", b='$q', c=`$r`}"), ["p", "q", "r"]);
  // The reader of PromQL gives no segment for a comment. The reader of PostgreSQL reads `#` as an operator, so the scan still names it:
  // an extra name is permitted (7.19), and a name that no variable has is dropped by the callers.
  assert.deepEqual(promqlSegments("x # $hidden\n+ $shown").map((s) => s.text), ["$shown"]);
  assert.deepEqual(findVariableNames("x # $hidden\n+ $shown"), ["hidden", "shown"]);
});

test("FE-132: the scan of a PromQL text is the same with and without the reader of PromQL: it never finds one name less", () => {
  const texts = NAMES.map((row) => row[1]).concat(['up{a="\\\\$z"}', "up{a=`x`} # $c", 'x{a="${b:regex}"} # c "$d"']);
  const withReader = texts.map((t) => [findVariableNames(t), findMacros(t)]);
  setPromqlReader(null);
  try {
    const without = texts.map((t) => [findVariableNames(t), findMacros(t)]);
    assert.deepEqual(withReader, without);
  } finally {
    setPromqlReader(promqlSegments);
  }
});
