// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-160: the model of the editor for a lookup (4.25b, 9.22b). The functions are pure: they take a panel and give a panel.
import test from "node:test";
import assert from "node:assert/strict";
import { changeType, panelRepeatRefusal, sectionRepeatRefusal } from "../../web/js/editor/draft.js";
import { FIELDS_JSON_NOTE, LOOKUP_KINDS, LOOKUP_QUERY_KINDS, addLookup, addQuery, addRefusal, changesLookup, checkLookupText, countedQueries, deleteLookup, deleteQuery, fieldsEditable, fieldsText, hideQuery, inLookupArea, lookupAt, lookupRefusal, lookupShapeOk, lookupShows, lookupSources, lookupSourcesOf, lookupSqlPath, lookupSqlPointer, lookupTexts, namedLines, parseFields, previewPanel, setLookup, setQueryAt, setQuerySource, sourcesOfQuery } from "../../web/js/editor/query_ops.js";
import { stalePanels } from "../../web/js/editor/forms/model.js";
import { previewBody } from "../../web/js/editor/preview_body.js";
import { queriesOf } from "../../web/js/queries.js";

const one = () => ({
  id: 1, type: "table", title: "t",
  data: { query: { source: "prod", format: "table", sql: ["SELECT user_id FROM t"], min_interval: "1m", max_data_points: null, time_from: "now-1h" } },
  transforms: [], fields: { defaults: {}, overrides: [] }, options: {},
});
const SOURCES = [{ id: "kv", kind: "kafka" }, { id: "ch", kind: "clickhouse" }, { id: "pg", kind: "postgres" }, { id: "mg", kind: "mongodb" }];
const withKind = (kind) => [{ id: "s1", kind }];
const withLookupAt = (panel, i = 0) => addLookup(panel, i, false, SOURCES);

test("FE-160 Add lookup: the default lookup takes the first source of a kind that a lookup can use", () => {
  const p = withLookupAt(one());
  assert.deepEqual(p.data.query.lookup, { source: "ch", sql: ["SELECT id, name FROM my_table WHERE id IN ($__keys)"], key: "id", match: "id", fields: ["name"] });
  assert.deepEqual(lookupSources(SOURCES).map((s) => s.id), ["ch", "pg", "mg"], "a kafka source is not a lookup source");
  assert.equal(one().data.query.lookup, undefined, "the old panel is not changed");
});

test("FE-160 Add lookup: the template of each kind of source", () => {
  assert.deepEqual(addLookup(one(), 0, false, withKind("clickhouse")).data.query.lookup.sql, ["SELECT id, name FROM my_table WHERE id IN ($__keys)"]);
  assert.deepEqual(addLookup(one(), 0, false, withKind("postgres")).data.query.lookup.sql, ["SELECT id, name FROM my_table WHERE id IN ($__keys)"]);
  const mongo = addLookup(one(), 0, false, withKind("mongodb")).data.query.lookup;
  assert.equal(mongo.source, "s1");
  assert.deepEqual(mongo.sql, ['{"collection": "my_collection", "find": {"filter": {"id": {"$in": "${__keys:json}"}}, "projection": {"_id": 0, "id": 1, "name": 1}}}']);
  // The text is one JSON text that the server reads.
  assert.deepEqual(JSON.parse(mongo.sql[0]).find.filter, { id: { $in: "${__keys:json}" } });
  assert.deepEqual(Object.keys(mongo), ["source", "sql", "key", "match", "fields"], "the order of 4.25b");
});

test("FE-160 the member lookup is the last member of a query, after hide and ref", () => {
  const p = hideQuery(withLookupAt(one()), 0, true);
  assert.deepEqual(Object.keys(p.data.query), ["source", "format", "sql", "min_interval", "max_data_points", "time_from", "hide", "lookup"]);
  let q = addQuery(one(), 0);
  q = hideQuery(withLookupAt(q, 1), 1, true);
  assert.deepEqual(Object.keys(q.data.extra_queries[0]), ["ref", "source", "format", "sql", "hide", "lookup"]);
  // A lookup on a query of extra_queries stays in that item.
  assert.equal(q.data.query.lookup, undefined);
  assert.equal(lookupAt(q, 1).source, "ch");
  assert.equal(lookupAt(q, 0), null);
});

test("FE-160 Delete lookup removes the member, and the delete of a query deletes its lookup", () => {
  const p = withLookupAt(one());
  assert.deepEqual(deleteLookup(p, 0), one());
  const plain = one();
  assert.equal(deleteLookup(plain, 0), plain, "a query with no lookup gives the same panel");
  // The second query has the lookup: its delete takes the lookup away.
  let q = withLookupAt(addQuery(one(), 0), 1);
  assert.equal(countedQueries(q), 3);
  q = deleteQuery(q, 1);
  assert.deepEqual(q, one());
  assert.equal(countedQueries(q), 1);
  // The first query has the lookup: the next query becomes `data.query` and the lookup leaves with the first one.
  const first = deleteQuery(withLookupAt(addQuery(one(), 0), 0), 0);
  assert.equal(first.data.query.lookup, undefined);
  assert.equal(first.data.query.ref, "B");
  // The lookup of the second query goes to `data.query` when the first query leaves.
  const second = deleteQuery(withLookupAt(addQuery(one(), 0), 1), 0);
  assert.equal(second.data.query.ref, "B");
  assert.equal(second.data.query.lookup.source, "ch");
});

test("FE-160 set the members of a lookup: the order stays the order of 4.25b", () => {
  let p = withLookupAt(one());
  p = setLookup(p, 0, { fields: ["email", "name"], key: "user_id", match: "uid" });
  assert.deepEqual(p.data.query.lookup, { source: "ch", sql: ["SELECT id, name FROM my_table WHERE id IN ($__keys)"], key: "user_id", match: "uid", fields: ["email", "name"] });
  assert.deepEqual(Object.keys(p.data.query.lookup), ["source", "sql", "key", "match", "fields"]);
  // A later change of the source keeps the text.
  const moved = setLookup(p, 0, { source: "mg" });
  assert.equal(moved.data.query.lookup.source, "mg");
  assert.deepEqual(moved.data.query.lookup.sql, p.data.query.lookup.sql);
  assert.deepEqual(setLookup(p, 0, { sql: ["SELECT 1 WHERE x IN ($__keys)"] }).data.query.lookup.sql, ["SELECT 1 WHERE x IN ($__keys)"]);
  assert.equal(setLookup(one(), 0, { key: "x" }).data.query.lookup, undefined, "no lookup, no change");
  // setQueryAt on the query keeps its lookup.
  assert.equal(setQueryAt(p, 0, { sql: ["SELECT 2"] }).data.query.lookup.key, "user_id");
});

test("FE-160 the count of the queries counts each lookup", () => {
  assert.equal(countedQueries(one()), 1);
  assert.equal(countedQueries(withLookupAt(one())), 2);
  let p = one();
  for (let i = 0; i < 3; i++) p = addQuery(p, 0);
  assert.equal(countedQueries(p), 4);
  p = withLookupAt(withLookupAt(p, 1), 2);
  assert.equal(countedQueries(p), 6);
});

test("FE-160 7 queries and 1 lookup are 8: Add query and Add lookup are refused; 8 queries refuse Add lookup", () => {
  let seven = one();
  for (let i = 0; i < 6; i++) seven = addQuery(seven, 0);
  assert.equal(queriesOf(seven).length, 7);
  assert.equal(addRefusal(seven, false), "");
  assert.equal(lookupRefusal(seven, 0, false, SOURCES), "");
  const eight = withLookupAt(seven, 3);
  assert.equal(countedQueries(eight), 8);
  assert.equal(addRefusal(eight, false), "A panel has 8 queries at most.");
  assert.equal(lookupRefusal(eight, 0, false, SOURCES), "A panel has 8 queries at most. A lookup counts as one query.");
  assert.equal(addLookup(eight, 0, false, SOURCES), eight, "a refused Add lookup gives the same panel");
  const full = addQuery(seven, 0);
  assert.equal(queriesOf(full).length, 8);
  assert.equal(lookupRefusal(full, 0, false, SOURCES), "A panel has 8 queries at most. A lookup counts as one query.");
  assert.equal(addLookup(full, 7, false, SOURCES), full);
});

test("FE-160 Add lookup is refused for a repeat, with no source for a lookup, and for a query that has one", () => {
  assert.equal(lookupRefusal(one(), 0, true, SOURCES), "A panel with a repeat has no lookup.");
  assert.equal(addLookup(one(), 0, true, SOURCES).data.query.lookup, undefined);
  assert.equal(lookupRefusal(one(), 0, false, [{ id: "kv", kind: "kafka" }]), "No source for a lookup is available to you.");
  assert.equal(lookupRefusal(one(), 0, false, []), "No source for a lookup is available to you.");
  assert.equal(lookupRefusal(withLookupAt(one()), 0, false, SOURCES), "A query has one lookup at most.");
  // The count comes first, then the repeat, then the sources.
  let full = one();
  for (let i = 0; i < 7; i++) full = addQuery(full, 0);
  assert.match(lookupRefusal(full, 0, true, []), /^A panel has 8 queries at most/);
  assert.equal(lookupRefusal(one(), 0, true, []), "A panel with a repeat has no lookup.");
});

test("FE-160 a query of the kind prometheus, mysql or redis has no button Add lookup, and Add lookup gives the same panel (D169)", () => {
  assert.deepEqual(LOOKUP_QUERY_KINDS, ["clickhouse", "postgres", "mongodb", "kafka"], "the query side of D169");
  for (const kind of LOOKUP_QUERY_KINDS) {
    const sources = [{ id: "prod", kind }, ...SOURCES];
    assert.equal(lookupShows(one(), 0, sources), true, `a query of a ${kind} source shows the button`);
    assert.equal(addLookup(one(), 0, false, sources).data.query.lookup.source, LOOKUP_KINDS.includes(kind) ? "prod" : "ch", `a ${kind} query takes a lookup`);
  }
  for (const kind of ["prometheus", "mysql", "redis"]) {
    const sources = [{ id: "prod", kind }, ...SOURCES];
    const p = one();
    assert.equal(lookupShows(p, 0, sources), false, `a query of a ${kind} source has no button`);
    assert.equal(addLookup(p, 0, false, sources), p, `Add lookup on a ${kind} query gives the same panel`);
  }
  // A source that the list does not hold has no known kind: the button shows, and the server checks the kind at save.
  assert.equal(lookupShows(one(), 0, SOURCES), true);
  // The source of the query at the index decides: a second query on a Prometheus source has no button, the first one keeps it.
  const sources = [{ id: "pm", kind: "prometheus" }, ...SOURCES];
  const two = setQuerySource(addQuery(one(), 0), 1, "pm", "prometheus");
  assert.deepEqual([lookupShows(two, 0, sources), lookupShows(two, 1, sources)], [true, false]);
  assert.equal(addLookup(two, 1, false, sources), two);
  assert.equal(lookupAt(addLookup(two, 0, false, sources), 0).source, "ch");
});

test("FE-160 the repeat of a panel or of a section is refused when a lookup exists (9.22b, rule 12)", () => {
  const doc = (panel) => ({ variables: [], sections: [{ title: "s", panels: [panel] }, { title: "r", panels: [] }] });
  const lookup = withLookupAt(one());
  assert.equal(panelRepeatRefusal(doc(lookup), 1), "A panel with a lookup has no repeat.");
  assert.equal(panelRepeatRefusal(doc(one()), 1), "");
  assert.match(sectionRepeatRefusal(doc(lookup), 0), /lookup/);
  assert.equal(sectionRepeatRefusal(doc(one()), 0), "");
});

test("FE-160 a change between two types with data.query keeps the lookup", () => {
  const p = changeType(withLookupAt(one()), "barchart");
  assert.equal(p.data.query.lookup.source, "ch");
  assert.equal(changeType(p, "timeseries").data.query.lookup.source, "ch");
});

test("FE-160 the names of Fields: a, ' a , b ', a,a, a name equal to Match, an empty text and 17 names", () => {
  assert.deepEqual(parseFields("a", "id"), { fields: ["a"] });
  assert.deepEqual(parseFields(" a , b ", "id"), { fields: ["a", "b"] });
  const error = "Give 1 to 16 names, each name one time, and not the name of Match.";
  assert.deepEqual(parseFields("a,a", "id"), { error });
  assert.deepEqual(parseFields("a, id", "id"), { error });
  assert.deepEqual(parseFields("", "id"), { error });
  assert.deepEqual(parseFields("a,,b", "id"), { error }, "an empty name");
  assert.deepEqual(parseFields("a, ", "id"), { error });
  const names = (n) => Array.from({ length: n }, (_, i) => `f${i}`);
  assert.deepEqual(parseFields(names(16).join(","), "id").fields.length, 16);
  assert.deepEqual(parseFields(names(17).join(","), "id"), { error });
  assert.deepEqual(parseFields(`a,${"x".repeat(1025)}`, "id"), { error }, "a name of 1,025 bytes");
  assert.equal(parseFields("x".repeat(1024), "id").fields[0].length, 1024);
  assert.deepEqual(parseFields("a\u0001b", "id"), { error }, "a control character");
  assert.deepEqual(parseFields("é".repeat(513), "id"), { error }, "bytes, not characters");
});

test("FE-160 the check of Key and Match: 1 to 1,024 bytes, no control character; the error shows on the control that causes it", () => {
  const lookup = { source: "ch", sql: ["x"], key: "id", match: "id", fields: ["name"] };
  const name = "A name has 1 to 1,024 bytes and no control character.";
  assert.deepEqual(checkLookupText(lookup, "key", "user_id"), { value: "user_id" });
  assert.deepEqual(checkLookupText(lookup, "key", ""), { error: name, on: "key" });
  assert.deepEqual(checkLookupText(lookup, "match", "a\u007fb"), { error: name, on: "match" });
  assert.deepEqual(checkLookupText(lookup, "match", "x".repeat(1025)), { error: name, on: "match" });
  assert.deepEqual(checkLookupText(lookup, "key", "name"), { value: "name" }, "the key can be a name of Fields");
  // A Match that a name of Fields has is an error of Fields: the draft does not change.
  assert.deepEqual(checkLookupText(lookup, "match", "name"), { error: "Give 1 to 16 names, each name one time, and not the name of Match.", on: "fields" });
  assert.deepEqual(checkLookupText(lookup, "fields", "name, email"), { value: ["name", "email"] });
  assert.equal(checkLookupText(lookup, "fields", "id").on, "fields");
});

test("FE-160 the draft panel of a preview keeps the lookup of its query and no other lookup", () => {
  let p = addQuery(withLookupAt(one()), 0);
  const [a, b] = queriesOf(p);
  const pa = previewPanel(p, a);
  assert.deepEqual(Object.keys(pa.data.query), ["source", "format", "sql", "min_interval", "max_data_points", "time_from", "lookup"]);
  assert.deepEqual(pa.data.query.lookup, p.data.query.lookup);
  assert.equal("extra_queries" in pa.data, false, "a lookup is not an extra query");
  const pb = previewPanel(p, b);
  assert.equal("lookup" in pb.data.query, false, "the lookup of the first query does not go with the second query");
  assert.equal(pb.data.query.source, "prod");
  // The second query with its own lookup.
  p = withLookupAt(p, 1);
  assert.equal(previewPanel(p, queriesOf(p)[1]).data.query.lookup.source, "ch");
  assert.equal("ref" in pa.data.query || "hide" in pa.data.query, false);
});

test("FE-160 the body of a preview names the variables of the lookup text", () => {
  const variables = [{ kind: "text", name: "region", default: "eu" }, { kind: "text", name: "other", default: "x" }];
  let p = withLookupAt(one());
  p = setLookup(p, 0, { sql: ["SELECT id, name FROM u WHERE r = ${region} AND id IN ($__keys)"] });
  const body = previewBody({ doc: { variables }, panel: previewPanel(p, queriesOf(p)[0]), target: { uid: "u" }, range: { from_ms: 0, to_ms: 1 }, maxDataPoints: 100, known: null });
  assert.deepEqual(body.dashboard_variables.map((v) => v.name), ["region"]);
  assert.deepEqual(Object.keys(body.variables), ["region"]);
  assert.deepEqual(body.panel.data.query.lookup, p.data.query.lookup, "the lookup goes in the body");
  assert.deepEqual(namedLines(p.data.query), ["SELECT user_id FROM t", "SELECT id, name FROM u WHERE r = ${region} AND id IN ($__keys)"]);
  assert.deepEqual(namedLines(one().data.query), ["SELECT user_id FROM t"]);
});

test("FE-160 the pointer of a lookup line maps to the lookup editor", () => {
  assert.deepEqual(lookupSqlPointer("/data/query/lookup/sql/0"), { index: 0, line: 0 });
  assert.deepEqual(lookupSqlPointer("/data/query/lookup/sql/12"), { index: 0, line: 12 });
  assert.deepEqual(lookupSqlPointer("/data/extra_queries/2/lookup/sql/3"), { index: 3, line: 3 });
  assert.equal(lookupSqlPointer("/data/query/sql/0"), null, "a line of the query is not a line of the lookup");
  assert.equal(lookupSqlPointer("/data/extra_queries/0/sql/1"), null);
  assert.equal(lookupSqlPointer("/data/query/lookup/key"), null);
  assert.equal(lookupSqlPointer(undefined), null);
});

test("FE-160 the three texts of the row Lookup apply together, and a text with an error does not change the draft", () => {
  const lookup = { source: "ch", sql: ["x"], key: "id", match: "id", fields: ["name"] };
  const name = "A name has 1 to 1,024 bytes and no control character.";
  const fieldsError = "Give 1 to 16 names, each name one time, and not the name of Match.";
  const none = { key: "", match: "", fields: "" };
  // All valid: the patch holds the three members, with the names of Fields cut at each comma.
  assert.deepEqual(lookupTexts(lookup, { key: "user_id", match: "uid", fields: " email , name " }), { patch: { key: "user_id", fields: ["email", "name"], match: "uid" }, errors: none });
  // A bad Key: Match and Fields still apply.
  assert.deepEqual(lookupTexts(lookup, { key: "", match: "uid", fields: "email" }), { patch: { fields: ["email"], match: "uid" }, errors: { ...none, key: name } });
  // A bad Match: Fields is checked against the Match of the draft.
  assert.deepEqual(lookupTexts(lookup, { key: "id", match: "a\u0000", fields: "id" }), { patch: { key: "id" }, errors: { ...none, match: name, fields: fieldsError } });
  // A Match that the names of the draft have: the error shows on Fields, and neither member changes.
  assert.deepEqual(lookupTexts(lookup, { key: "id", match: "name", fields: "name" }), { patch: { key: "id" }, errors: { ...none, fields: fieldsError } });
  // A Match that only the new text of Fields has: Match applies, Fields does not.
  assert.deepEqual(lookupTexts(lookup, { key: "id", match: "email", fields: "email, x" }), { patch: { key: "id", match: "email" }, errors: { ...none, fields: fieldsError } });
  // Match and Fields change together: the new Match is free in the new Fields.
  assert.deepEqual(lookupTexts(lookup, { key: "id", match: "name", fields: "email" }), { patch: { key: "id", fields: ["email"], match: "name" }, errors: none });
  // Key and Match are not trimmed: the text is the name (4.25b).
  assert.equal(lookupTexts(lookup, { key: " id", match: "id", fields: "name" }).patch.key, " id");
  // The texts of the draft make no change.
  assert.equal(changesLookup(lookup, lookupTexts(lookup, { key: "id", match: "id", fields: "name" }).patch), false);
  assert.equal(changesLookup(lookup, { fields: ["name", "x"] }), true);
  assert.equal(changesLookup(lookup, { sql: ["x"] }), false);
  assert.equal(changesLookup(lookup, { sql: ["y"] }), true);
  assert.equal(changesLookup(lookup, {}), false);
});

test("FE-160 Run needs the source of each lookup, and a save names the source of each lookup", () => {
  let p = addQuery(withLookupAt(one()), 0);
  p = setLookup(p, 0, { source: "mg" });
  const [a, b] = queriesOf(p);
  assert.deepEqual(sourcesOfQuery(a), ["prod", "mg"]);
  assert.deepEqual(sourcesOfQuery(b), ["prod"]);
  assert.deepEqual(lookupSourcesOf(p), ["mg"]);
  assert.deepEqual(lookupSourcesOf(withLookupAt(p, 1)), ["mg", "ch"]);
  assert.deepEqual(lookupSourcesOf(one()), []);
  assert.deepEqual(lookupSourcesOf({ id: 2, type: "table", data: { reuse: { panel: 1, with_transforms: true } } }), [], "a reuse has no query");
  assert.deepEqual(lookupSourcesOf(setQueryAt(one(), 0, { lookup: 5 })), [], "a lookup that is not an object names no source");
});

test("FE-160 the errors that mark the SQL area of the lookup, and the place of an error with no line", () => {
  assert.equal(inLookupArea({ pointer: "/data/query/lookup/sql/2", code: "bad_format" }), true);
  assert.equal(inLookupArea({ pointer: "/data/extra_queries/0/lookup/sql/0" }), true);
  assert.equal(inLookupArea({ pointer: "", code: "sql_invalid", part: "lookup" }), true);
  assert.equal(inLookupArea({ pointer: "", code: "variable_value_refused", part: "lookup" }), true);
  // The part of an error of the API client is an extra member (6.8).
  assert.equal(inLookupArea({ code: "sql_invalid", extra: { part: "lookup" } }), true);
  for (const code of ["lookup_invalid", "query_limit", "query_error", "source_busy", "ceiling_exceeded"]) assert.equal(inLookupArea({ pointer: "", code, part: "lookup" }), false, code);
  assert.equal(inLookupArea({ pointer: "", code: "sql_invalid", part: "query" }), false);
  assert.equal(inLookupArea({ pointer: "", code: "sql_invalid", part: null }), false);
  assert.equal(inLookupArea({ pointer: "/data/query/sql/0", code: "sql_invalid" }), false);
  assert.equal(inLookupArea({ pointer: "/data/query/lookup/key" }), false, "a member of the row is not a line of the text");
  assert.equal(lookupSqlPath(0), "/data/query/lookup/sql");
  assert.equal(lookupSqlPath(3), "/data/extra_queries/2/lookup/sql");
  // The path and the pointer of a line agree.
  assert.deepEqual(lookupSqlPointer(`${lookupSqlPath(3)}/4`), { index: 3, line: 4 });
});

test("FE-160 a rename of a variable lists the panel whose lookup names it", () => {
  const panel = setLookup(withLookupAt(one()), 0, { sql: ["SELECT id, name FROM u WHERE r = $region AND id IN ($__keys)"] });
  const doc = { variables: [], sections: [{ title: null, panels: [panel] }] };
  assert.deepEqual(stalePanels(doc, "region"), [{ id: 1, title: "t" }]);
  assert.deepEqual(stalePanels(doc, "other"), []);
});

test("FE-160 only a lookup with the members of 4.25b and their types shows in the row Lookup", () => {
  const good = withLookupAt(one()).data.query.lookup;
  assert.equal(lookupShapeOk(good), true);
  for (const bad of [null, 5, "x", [], { ...good, sql: "SELECT 1" }, { ...good, sql: [1] }, { ...good, fields: "name" }, { ...good, fields: [null] }, { ...good, key: 1 }, { ...good, match: null }, { ...good, source: undefined }]) {
    assert.equal(lookupShapeOk(bad), false, JSON.stringify(bad));
  }
});

test("FE-160 an edit of Key writes no fields: Fields writes `fields` only when its text changed (9.22b, rule 7)", () => {
  // The tab "JSON" wrote names that the text of "Fields" cannot give back: a `,` in a name and a blank at an end.
  const odd = { source: "ch", sql: ["x"], key: "id", match: "id", fields: ["a, b", " email"] };
  const shown = fieldsText(odd.fields);
  const keyEdit = lookupTexts(odd, { key: "user_id", match: "id", fields: shown });
  assert.deepEqual(keyEdit, { patch: { key: "user_id", match: "id" }, errors: { key: "", match: "", fields: "" } });
  assert.equal(changesLookup(odd, keyEdit.patch), true);
  assert.deepEqual(setLookup(setQueryAt(one(), 0, { lookup: odd }), 0, keyEdit.patch).data.query.lookup.fields, ["a, b", " email"]);
  // Such names make "Fields" read-only with the note of 9.22b, and its text never writes `fields`.
  assert.equal(fieldsEditable(odd.fields), false);
  assert.equal(FIELDS_JSON_NOTE, 'A name that holds a "," or a blank at an end needs the tab "JSON".');
  assert.equal("fields" in lookupTexts(odd, { key: "id", match: "id", fields: "x" }).patch, false);
  for (const names of [["a,b"], ["x "], ["\tx"], ["ok", "a\u00a0"]]) assert.equal(fieldsEditable(names), false, JSON.stringify(names));
  for (const names of [["name"], ["name", "e mail"], []]) assert.equal(fieldsEditable(names), true, JSON.stringify(names));
  // A normal lookup: an edit of Key writes no fields, and an edit of Fields still writes them.
  const plain = { source: "ch", sql: ["x"], key: "id", match: "id", fields: ["name", "email"] };
  assert.equal("fields" in lookupTexts(plain, { key: "user_id", match: "id", fields: fieldsText(plain.fields) }).patch, false);
  assert.deepEqual(lookupTexts(plain, { key: "id", match: "id", fields: "name, email, phone" }).patch.fields, ["name", "email", "phone"]);
  assert.deepEqual(lookupTexts(plain, { key: "id", match: "id", fields: " phone " }).patch.fields, ["phone"]);
  // A new Match that a stored name has is still an error of Fields when Fields did not change.
  assert.deepEqual(lookupTexts(plain, { key: "id", match: "email", fields: fieldsText(plain.fields) }).errors.fields, "Give 1 to 16 names, each name one time, and not the name of Match.");
});
