// The queries of a draft (4.15a, 10.3, 23.2): add, delete, rename, hide, and the lookup of a query (4.25b, 9.22b). Pure module: no DOM access.
// A function of a list takes the items of a list and gives new items. A list is one ref space: the queries of a panel, or the queries and the
// expressions of an alert (23.2). The query area (`query_area.js`, 30a.1) changes a draft with these functions only.
//
// A function of a panel takes a panel and gives a new panel. The first query is `data.query` and carries the members of the panel
// (`min_interval`, `max_data_points`, `time_from`, `time_shift`, `hide_time_override`); the others are the items of `data.extra_queries`.
// A query can have the member `lookup`: it goes with its query when the query hides, moves or leaves (9.22b, rule 12).

import { MAX_QUERIES_PER_PANEL, partOf, queriesOf } from "../queries.js";
import { setQueryMember } from "./forms/model.js";

const PANEL_MEMBERS = ["min_interval", "max_data_points", "time_from", "time_shift", "hide_time_override"];
const REF = /^[A-Za-z][A-Za-z0-9_]{0,15}$/;
const LETTERS = Array.from({ length: 26 }, (_, i) => String.fromCharCode(65 + i));
// The refs that "Add query" offers, in order: A to Z, then AA to AZ (10.3).
const OFFERED = [...LETTERS, ...LETTERS.map((l) => `A${l}`)];

/** The queries of the panel as plain items { ref, source, format, sql, hide, instant, lookup }, in the order of the document. */
const listOf = (panel) => queriesOf(panel).map((q) => ({ ref: q.ref, source: q.source, format: q.format, sql: q.sql, hide: q.hide, instant: q.instant === true, lookup: q.lookup }));

/** The panel with its queries written from the list `items`: the canonical forms of 4.15a and 4.38. The panel members stay in `data.query`. */
function withList(panel, items) {
  const [first, ...rest] = items;
  const old = panel.data.query;
  let query = { source: first.source, format: first.format, sql: first.sql };
  for (const key of PANEL_MEMBERS) if (Object.hasOwn(old, key)) query = setQueryMember(query, key, old[key]);
  query = setQueryMember(query, "ref", first.ref === "A" ? undefined : first.ref);
  query = setQueryMember(query, "hide", first.hide ? true : undefined);
  // The member `instant` (7.51) is written for `true` only: the canonical form leaves out `false` (4.15). The queries keep it, whatever the kind of the source.
  query = setQueryMember(query, "instant", first.instant ? true : undefined);
  // The member `lookup` is the last member of a query (4.25b, rule 9).
  query = setQueryMember(query, "lookup", first.lookup);
  const data = { query };
  if (rest.length) data.extra_queries = rest.map((q) => ({ ref: q.ref, source: q.source, format: q.format, sql: q.sql, ...(q.hide ? { hide: true } : {}), ...(q.instant ? { instant: true } : {}), ...(q.lookup ? { lookup: q.lookup } : {}) }));
  return { ...panel, data };
}

/** The kind of source whose queries have the member `instant` (7.51). A query of another kind never has it. */
export const INSTANT_KIND = "prometheus";

/** True when a query of a source of this kind shows the check box "Instant" (10.3). */
export const hasInstant = (kind) => kind === INSTANT_KIND;

// --- the functions of a list (23.2, 30a.1) --------------------------------------------------------------------------------------------

/** The first ref of the list A to Z, then AA to AZ, that no item has. It is null when there is none. */
export const firstFreeRef = (items) => OFFERED.find((r) => !items.some((q) => q.ref === r)) || null;

/** The text of the error of the new ref `ref` for the item at `index`, or "" (10.3, 23.2). Another item with this ref is an error. */
export function refErrorIn(items, index, ref) {
  if (!REF.test(ref)) return "A name starts with a letter, then letters, digits or _, 16 characters at most.";
  return items.some((q, i) => i !== index && q.ref === ref) ? "Another query has this name." : "";
}

/** The items with the members of `patch` set in the item at `index`. A member of `patch` with the value `undefined` leaves the item. */
export const setAt = (items, index, patch) => items.map((q, i) => (i === index ? Object.fromEntries(Object.entries({ ...q, ...patch }).filter(([, v]) => v !== undefined)) : q));

/** The items with `instant: true` in the item at `index` when `on` is true, else with no member `instant` (7.51). */
export const setInstantAt = (items, index, on) => setAt(items, index, { instant: on === true ? true : undefined });

/**
 * The items with the source `source` in the item at `index`. `kind` is the kind of this source. A source of another kind than
 * `prometheus` removes the member `instant` in the same change (10.3). An unknown kind removes it too.
 */
export const setSourceAt = (items, index, source, kind) => setAt(items, index, hasInstant(kind) ? { source } : { source, instant: undefined });

/** The items with a new query at the end (10.3). It has the first free ref, the source and the format of the item at `index`, and an empty SQL line. */
export function addItem(items, index) {
  const from = items[index] || items[0];
  return [...items, { ref: firstFreeRef(items), source: from.source, format: from.format, sql: [""] }];
}

/** The items without the item at `index`. The last item stays. */
export const deleteAt = (items, index) => (items.length < 2 ? items : items.filter((_, i) => i !== index));

/** The items with the ref `ref` in the item at `index`. The names of the old ref outside the items (matchers, inputs) do not change. */
export const renameAt = (items, index, ref) => setAt(items, index, { ref });

// --- the functions of a panel -----------------------------------------------------------------------------------------------------

/** The panel with its queries changed by `fn`, a function of a list (30a.1). The members of the panel stay in `data.query`. */
export const withItems = (panel, fn) => withList(panel, fn(listOf(panel)));

/** The panel with the member `patch` ({ source, format, sql, hide, instant }) set in the query at `index`. An `instant` that is not `true` removes the member. */
export const setQueryAt = (panel, index, patch) => withItems(panel, (items) => setAt(items, index, patch));

/** The panel with `instant: true` in the query at `index` when `on` is true, else with no member `instant`. */
export const setQueryInstant = (panel, index, on) => withItems(panel, (items) => setInstantAt(items, index, on));

/** The panel with the source `source` of the kind `kind` in the query at `index`, as `setSourceAt` does. */
export const setQuerySource = (panel, index, source, kind) => withItems(panel, (items) => setSourceAt(items, index, source, kind));

/** The first free ref of the list A to Z, then AA to AZ, or null when there is none. */
export const freeRef = (panel) => firstFreeRef(queriesOf(panel));

/** The count of the queries of a panel as 4.25b, rule 4 counts them: `data.query`, the extra items and each lookup. */
export const countedQueries = (panel) => queriesOf(panel).reduce((n, q) => n + (q.lookup ? 2 : 1), 0);

/** The text that says why "Add query" is off for this panel, or "". `repeats` is true for a panel with `repeat` or in a section with `repeat`. */
export function addRefusal(panel, repeats) {
  if (countedQueries(panel) >= MAX_QUERIES_PER_PANEL) return `A panel has ${MAX_QUERIES_PER_PANEL} queries at most.`;
  if (repeats) return "A panel with a repeat has one query.";
  if (panel.type === "barchart" || panel.type === "xychart") return "A bar chart and an XY chart draw one query.";
  if (panel.type === "geomap") return "A map draws one query.";
  if (panel.type === "logs") return "A logs panel draws one query.";
  if (panel.type === "service_graph" && queriesOf(panel).length > 1) return "A service graph has two queries at most: the edges and the nodes.";
  if (panel.type === "treemap") return "A treemap draws one query.";
  if (panel.type === "calendar_heatmap") return "A calendar draws one query.";
  if (panel.type === "xyzchart") return "A 3-D chart draws one query.";
  return "";
}

/** The panel with a new query at the end, as `addItem` gives it. */
export const addQuery = (panel, index) => withItems(panel, (items) => addItem(items, index));

/** The panel without the query at `index`. The last query stays. When the first one leaves, the next one takes the members of the panel. */
export const deleteQuery = (panel, index) => (queriesOf(panel).length < 2 ? panel : withItems(panel, (items) => deleteAt(items, index)));

/** The panel with the query at `index` hidden, or shown when `hide` is false. */
export const hideQuery = (panel, index, hide) => setQueryAt(panel, index, { hide });

/** The text of the error of a new ref for the query at `index`, or "" (10.3). */
export const refError = (panel, index, ref) => refErrorIn(queriesOf(panel), index, ref);

/** The matchers `query` of the panel that name `ref`, as the list of the overrides that change in a rename: [{ index }]. */
export const matchersOf = (panel, ref) => ((panel.fields && panel.fields.overrides) || []).flatMap((o, index) => (o.match && o.match.by === "query" && o.match.value === ref ? [{ index }] : []));

/** The panel with the ref of the query at `index` changed, and the matchers `query` of the panel that name the old ref changed too. */
export function renameQuery(panel, index, ref) {
  const old = queriesOf(panel)[index].ref;
  const next = withItems(panel, (items) => renameAt(items, index, ref));
  if (!next.fields || !next.fields.overrides) return next;
  return { ...next, fields: { ...next.fields, overrides: next.fields.overrides.map((o) => (o.match && o.match.by === "query" && o.match.value === old ? { ...o, match: { ...o.match, value: ref } } : o)) } };
}

/** The panel without its extra queries: the first query stays (a change to `barchart` or `xychart`, 10.3). */
export function dropExtra(panel) {
  if (!panel.data || !panel.data.extra_queries) return panel;
  const { extra_queries: gone, ...data } = panel.data;
  return { ...panel, data };
}

// --- the lookup of a query (4.25b, 9.22b) ---------------------------------------------------------------------------------------------

/** The kinds of source that a lookup can use (4.25b, 7.98). */
export const LOOKUP_KINDS = ["clickhouse", "postgres", "mongodb"];

/** The kinds of the source of a query that can have a lookup (D169, 7.98). The server refuses a lookup on a query of another kind. */
export const LOOKUP_QUERY_KINDS = ["clickhouse", "postgres", "mongodb", "kafka"];

/** The members of a lookup, in the canonical order of 4.25b. */
export const LOOKUP_MEMBERS = ["source", "sql", "key", "match", "fields"];

/** The names of `fields` at most (4.25b). */
export const MAX_LOOKUP_FIELDS = 16;

const NAME_BYTES = 1024;
// The texts of the errors of the row "Lookup" (9.22b, rule 7).
const NAME_ERROR = "A name has 1 to 1,024 bytes and no control character.";
const FIELDS_ERROR = "Give 1 to 16 names, each name one time, and not the name of Match.";

// The text of B for each kind of source (9.22b, rule 6). The names are the default `key`, `match` and `fields`.
const TEMPLATES = {
  clickhouse: ["SELECT id, name FROM my_table WHERE id IN ($__keys)"],
  postgres: ["SELECT id, name FROM my_table WHERE id IN ($__keys)"],
  mongodb: ['{"collection": "my_collection", "find": {"filter": {"id": {"$in": "${__keys:json}"}}, "projection": {"_id": 0, "id": 1, "name": 1}}}'],
};

/**
 * True when `lookup` has the five members of 4.25b with their JSON types: texts for `source`, `key` and `match`, arrays of texts for `sql` and
 * `fields`. Only such a lookup shows in the row "Lookup". The tab "JSON" can write any value, and the server checks the rest at save.
 */
export function lookupShapeOk(lookup) {
  const texts = (a) => Array.isArray(a) && a.every((x) => typeof x === "string");
  return !!lookup && typeof lookup === "object" && typeof lookup.source === "string" && texts(lookup.sql) && typeof lookup.key === "string" && typeof lookup.match === "string" && texts(lookup.fields);
}

/** The lookup of the query at `index`, or null. */
export const lookupAt = (panel, index) => queriesOf(panel)[index]?.lookup || null;

/** The sources that a lookup can use, in the order of the list: the sources whose kind is in LOOKUP_KINDS (9.22b, rule 7). */
export const lookupSources = (sources) => sources.filter((s) => LOOKUP_KINDS.includes(s.kind));

/** The lines of the template text of B for a kind of source (9.22b, rule 6), or null for a kind that has none. */
export const lookupTemplate = (kind) => (Object.hasOwn(TEMPLATES, kind) ? [...TEMPLATES[kind]] : null);

/**
 * True when the query at `index` shows the button "Add lookup" (9.22b, rule 5): the kind of its source is in LOOKUP_QUERY_KINDS. A source that
 * `sources` does not hold has no known kind: the button shows, and the server checks the kind at save.
 */
export function lookupShows(panel, index, sources) {
  const id = queriesOf(panel)[index]?.source;
  const source = sources.find((s) => s.id === id);
  return !source || LOOKUP_QUERY_KINDS.includes(source.kind);
}

/**
 * The text that says why "Add lookup" is off for the query at `index`, or "" (9.22b, rule 5). `repeats` is as for `addRefusal`.
 * `sources` is the list of `GET api/sources`. The order of the checks is the order of the rule: the count, the repeat, the sources.
 */
export function lookupRefusal(panel, index, repeats, sources) {
  if (lookupAt(panel, index)) return "A query has one lookup at most.";
  if (countedQueries(panel) >= MAX_QUERIES_PER_PANEL) return `A panel has ${MAX_QUERIES_PER_PANEL} queries at most. A lookup counts as one query.`;
  if (repeats) return "A panel with a repeat has no lookup.";
  if (!lookupSources(sources).length) return "No source for a lookup is available to you.";
  return "";
}

/** The panel with the query at `index` set to the lookup `lookup`, or with no lookup when `lookup` is undefined. */
const withLookup = (panel, index, lookup) => setQueryAt(panel, index, { lookup });

/**
 * The panel with the default lookup in the query at `index` (9.22b, rule 6): the first source of a kind in LOOKUP_KINDS, `key` and `match`
 * `id`, `fields` `["name"]`, and the template of the kind. A query with no button (`lookupShows`) and a refused change (`lookupRefusal`) give the
 * same panel.
 */
export function addLookup(panel, index, repeats, sources) {
  if (!lookupShows(panel, index, sources) || lookupRefusal(panel, index, repeats, sources)) return panel;
  const source = lookupSources(sources)[0];
  return withLookup(panel, index, { source: source.id, sql: lookupTemplate(source.kind), key: "id", match: "id", fields: ["name"] });
}

/** The panel without the lookup of the query at `index`. */
export const deleteLookup = (panel, index) => (lookupAt(panel, index) ? withLookup(panel, index, undefined) : panel);

/**
 * The panel with the members of `patch` set in the lookup of the query at `index`. The members come in the canonical order of 4.25b.
 * A query with no lookup gives the same panel.
 */
export function setLookup(panel, index, patch) {
  const old = lookupAt(panel, index);
  if (!old) return panel;
  const next = { ...old, ...patch };
  return withLookup(panel, index, Object.fromEntries(LOOKUP_MEMBERS.filter((k) => Object.hasOwn(next, k)).map((k) => [k, next[k]])));
}

// True when a name has 1 to 1,024 bytes and no control character (4.25b, rule 2).
function isName(text) {
  if (text === "" || new TextEncoder().encode(text).length > NAME_BYTES) return false;
  for (const ch of text) {
    const c = ch.codePointAt(0);
    if (c < 0x20 || c === 0x7f) return false;
  }
  return true;
}

/**
 * The names of the text of "Fields" (9.22b, rule 7): the text is cut at each `,` and the blanks at the two ends of each name leave.
 * It gives { fields } or { error }. An empty text, an empty name, a bad name, 17 names or more, a repeated name and a name equal to `match` are errors.
 */
export function parseFields(text, match) {
  const fields = text.split(",").map((name) => name.trim());
  if (fields.length > MAX_LOOKUP_FIELDS || !fields.every(isName) || new Set(fields).size !== fields.length || fields.includes(match)) return { error: FIELDS_ERROR };
  return { fields };
}

/**
 * The check of one text of the row "Lookup" before it goes to the draft (9.22b, rule 7). `member` is `key`, `match` or `fields`, and `lookup` is the
 * lookup now. It gives { value } to write, or { error, on } where `on` names the control that shows the error. A text with an error does not
 * change the draft. A new `match` that a name of `fields` already has is an error of "Fields": the two members stay as they are.
 */
export function checkLookupText(lookup, member, text) {
  if (member === "fields") {
    const r = parseFields(text, lookup.match);
    return r.error ? { error: r.error, on: "fields" } : { value: r.fields };
  }
  if (!isName(text)) return { error: NAME_ERROR, on: member };
  if (member === "match" && lookup.fields.includes(text)) return { error: FIELDS_ERROR, on: "fields" };
  return { value: text };
}

/** The note under a read-only "Fields" (9.22b, rule 7): its text cannot give back the names of the draft. */
export const FIELDS_JSON_NOTE = 'A name that holds a "," or a blank at an end needs the tab "JSON".';

/**
 * True when the text of "Fields" gives back each name of `fields` (9.22b, rule 7): no name holds a `,`, and no name has a blank at an end.
 * Else the control is read-only, it shows FIELDS_JSON_NOTE, and it never writes `fields`: only the tab "JSON" changes these names.
 */
export const fieldsEditable = (fields) => fields.every((name) => !name.includes(",") && name === name.trim());

/**
 * The check of the three texts of the row "Lookup" together (9.22b, rule 7). `texts` is { key, match, fields }, the texts of the controls now.
 * It gives { patch, errors }: `patch` holds the members that change the draft, and `errors` holds the text of the error of each control, or "".
 * A text with an error does not go in `patch`. A valid Match that a name of Fields has stays out of `patch` too, and the error shows on "Fields".
 * `fields` goes in `patch` only when the text of "Fields" is not the text of the names of the draft, and only when `fieldsEditable` is true.
 * Thus an edit of Key or Match never writes the names of the draft again.
 */
export function lookupTexts(lookup, texts) {
  const errors = { key: "", match: "", fields: "" };
  const patch = {};
  const key = checkLookupText(lookup, "key", texts.key);
  if (key.error) errors.key = key.error;
  else patch.key = key.value;
  const match = isName(texts.match) ? texts.match : null;
  if (match === null) errors.match = NAME_ERROR;
  if (fieldsEditable(lookup.fields) && texts.fields !== fieldsText(lookup.fields)) {
    // The names of Fields are checked against the Match that the draft has after the change.
    const fields = parseFields(texts.fields, match === null ? lookup.match : match);
    if (fields.error) errors.fields = fields.error;
    else patch.fields = fields.fields;
  }
  if (match !== null) {
    if ((patch.fields || lookup.fields).includes(match)) errors.fields = FIELDS_ERROR;
    else patch.match = match;
  }
  return { patch, errors };
}

/** True when `patch` changes a member of `lookup`: a patch with the values of the draft makes no change of the draft. */
export const changesLookup = (lookup, patch) => Object.keys(patch).some((k) => JSON.stringify(patch[k]) !== JSON.stringify(lookup[k]));

/** The text of the control "Fields" for the array `fields`: the names with `, ` between them. */
export const fieldsText = (fields) => fields.join(", ");

/**
 * The draft panel of the preview of the query `q` (6.22, 10.3): `q` as `data.query`, with the members of the panel that the first query holds.
 * It has no `ref`, no `hide` and no extra query. It has the `lookup` of `q`, and never the one of the first query: a lookup is not an extra query (9.22b, rule 9).
 */
export function previewPanel(panel, q) {
  const { ref, hide, source, format, sql, lookup, ...members } = panel.data.query;
  let query = { source: q.source, format: q.format, sql: q.sql, ...members };
  if (q.lookup) query = setQueryMember(query, "lookup", q.lookup);
  return { ...panel, data: { query } };
}

/**
 * The line `query-lookup-matched` under the SQL area of the lookup (9.22b, rule 10). `frame` is the answer of a preview, or null before the first one.
 * A frame with the member `lookup` gives "Lookup: matched <rows> of <keys> keys.". A frame with no such member gives "Lookup: the query gave no key.".
 * No frame, or a member that is not { keys, rows } of whole numbers, gives an empty text.
 */
export function lookupLine(frame) {
  if (!frame || typeof frame !== "object") return "";
  if (frame.lookup === undefined) return "Lookup: the query gave no key.";
  const l = frame.lookup;
  if (!l || !Number.isInteger(l.rows) || !Number.isInteger(l.keys)) return "";
  return `Lookup: matched ${l.rows} of ${l.keys} keys.`;
}

/**
 * The pointer of a line of the text of a lookup in a draft panel: `/data/query/lookup/sql/<line>` or `/data/extra_queries/<i>/lookup/sql/<line>`.
 * It gives { index, line }: the place of the query in the list of 4.15a (the first query is 0) and the line from 0. Any other pointer gives null.
 */
export function lookupSqlPointer(pointer) {
  const m = /^\/data\/(?:query|extra_queries\/(\d+))\/lookup\/sql\/(\d+)/.exec(pointer || "");
  return m ? { index: m[1] === undefined ? 0 : Number(m[1]) + 1, line: Number(m[2]) } : null;
}

/**
 * The sources of the lookups of a panel, in the order of the queries (4.25b). A save asks `source.query` on each one (7.99).
 * A lookup with no text in `source` (the tab "JSON" can write it) names no source here: the server refuses it at save.
 */
export const lookupSourcesOf = (panel) => queriesOf(panel).filter((q) => q.lookup && typeof q.lookup.source === "string").map((q) => q.lookup.source);

/** The sources that the preview of a query uses: its source, then the source of its lookup (6.22, 7.99). "Run" needs each one in `GET api/sources`. */
export const sourcesOfQuery = (q) => (q.lookup ? [q.source, q.lookup.source] : [q.source]);

/** The pointer of the text of the lookup of the query at `index`, relative to the panel: the place of an error with no line (9.22b, rule 11). */
export const lookupSqlPath = (index) => (index === 0 ? "/data/query/lookup/sql" : `/data/extra_queries/${index - 1}/lookup/sql`);

/**
 * True when an error of the editor marks the SQL area of the lookup (9.22b, rule 11). `error` is an item of the box "Errors": { pointer, code, part }.
 * The pointer of a line of the text of a lookup marks it. An error with `part` = `lookup` marks it for the codes `sql_invalid` and `variable_value_refused`.
 */
export function inLookupArea(error) {
  if (lookupSqlPointer(error.pointer)) return true;
  return partOf(error) === "lookup" && (error.code === "sql_invalid" || error.code === "variable_value_refused");
}

/** The lines of text of a query that name variables: its text, then the text of its lookup (9.22b, rule 1). */
export const namedLines = (query) => (query.lookup ? [...query.sql, ...query.lookup.sql] : query.sql);
