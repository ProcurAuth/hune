// The model of the tab Builder (30a.9 to 30a.15). Pure module: no DOM access, no storage access, no request.
// A draft is an alert document (section 22) that the author edits. Each function gives new objects and never changes its input.
// The page has no validator (23.25): the problems come from `POST /api/alerts/validate`. This module places them, words them and
// orders them (FE-209), and it builds the members that the builder writes.

import { firstFreeRef } from "../editor/query_ops.js";
import { slugify } from "../url_state.js";
import { formatTime } from "../units.js";

// --- the document ------------------------------------------------------------------------------------------------------------------

/** The format of the alert document (22.8). */
export const ALERT_FORMAT = 1;

/** The bounds that the builder shows (23.23, 30a.10 to 30a.12). A Threshold has 3 levels at most in the builder (23.19). */
export const LIMITS = Object.freeze({ queries: 8, expressions: 16, levels: 3, steps: 4, channels: 8, mathBytes: 1024, titleChars: 128, maxPoints: 10000 });

/** The draft of a new alert (30a.9). The page adds no other member, so each other mandatory member is Required. */
export const newDraft = () => ({ format_version: ALERT_FORMAT, queries: [{ ref: "A", min_interval: null }], expressions: [], notify: [{}] });

// The canonical order of the members of each object (22.2, 22.7). The builder writes the members in this order, so the JSON view shows the
// order of the canonical text. A member that the table does not list keeps its place after them.
const ORDER = {
  alert: ["format_version", "uid", "title", "enabled", "unit", "every", "queries", "expressions", "condition", "fire_after", "keep_firing_for", "if_no_data", "if_error", "notify"],
  query: ["ref", "source", "format", "sql", "instant", "time_from", "time_shift", "min_interval", "max_data_points"],
  reduce: ["ref", "kind", "input", "function", "mode"],
  math: ["ref", "kind", "expression"],
  resample: ["ref", "kind", "input", "window", "function"],
  threshold: ["ref", "kind", "input", "steps"],
  level: ["severity", "is", "values"],
  step: ["after", "channels"],
};

const isObject = (v) => v !== null && typeof v === "object" && !Array.isArray(v);

function ordered(obj, order) {
  if (!isObject(obj)) return obj;
  const out = {};
  for (const k of order) if (Object.hasOwn(obj, k)) out[k] = obj[k];
  for (const k of Object.keys(obj)) if (!Object.hasOwn(out, k)) out[k] = obj[k];
  return out;
}

/** The draft with the members of each known object in the canonical order (22.7). Values and unknown members stay. */
export function canonicalOrder(doc) {
  if (!isObject(doc)) return doc;
  const out = ordered(doc, ORDER.alert);
  if (Array.isArray(out.queries)) out.queries = out.queries.map((q) => ordered(q, ORDER.query));
  if (Array.isArray(out.expressions)) {
    out.expressions = out.expressions.map((x) => {
      if (!isObject(x) || !ORDER[x.kind] || x.kind === "alert") return x;
      const e = ordered(x, ORDER[x.kind]);
      if (x.kind === "threshold" && Array.isArray(e.steps)) e.steps = e.steps.map((l) => ordered(l, ORDER.level));
      return e;
    });
  }
  if (Array.isArray(out.notify)) out.notify = out.notify.map((s) => ordered(s, ORDER.step));
  return out;
}

/** The object with `key` set to `value`, or without `key` when `value` is undefined. */
export function setMember(obj, key, value) {
  const out = { ...obj };
  if (value === undefined) delete out[key];
  else out[key] = value;
  return out;
}

// --- refs (23.2, 23.21) --------------------------------------------------------------------------------------------------------------

const REF = /^[A-Za-z][A-Za-z0-9_]{0,15}$/;
const arr = (v) => (Array.isArray(v) ? v : []);

/** The items of the ref space: the queries, then the expressions (23.2 rule 3). */
export const refItems = (draft) => [...arr(draft.queries), ...arr(draft.expressions)];

/**
 * The draft after `fn`, a function of the list of the ref space (the functions of a list of `query_ops.js`). The query area changes the
 * queries only: it deletes one query, or the host adds one query after the last query. The count of the queries follows the count of items.
 */
export function withRefItems(draft, fn) {
  const before = refItems(draft);
  const after = fn(before);
  const queries = arr(draft.queries).length + (after.length - before.length);
  return { ...draft, queries: after.slice(0, queries), expressions: after.slice(queries) };
}

/** The `$` names of a Math text, found with the rule L4 of 23.16: `$`, then the longest run of letters, digits and `_`. No parse. */
export function mathRefs(text) {
  if (typeof text !== "string") return [];
  const out = [];
  for (const m of text.matchAll(/\$([A-Za-z0-9_]*)/g)) if (REF.test(m[1]) && !out.includes(m[1])) out.push(m[1]);
  return out;
}

/** The Math text with each `$from` as `$to`. A longer name that starts with `from` stays (rule L4). */
export const renameMath = (text, from, to) => text.replace(/\$([A-Za-z0-9_]*)/g, (m, run) => (run === from ? `$${to}` : m));

/** The refs that the item at `index` of the ref space can read: the items before it (23.2 rule 4), first use of each ref only. */
export function earlierRefs(draft, index) {
  const out = [];
  for (const x of refItems(draft).slice(0, index)) if (isObject(x) && typeof x.ref === "string" && !out.includes(x.ref)) out.push(x.ref);
  return out;
}

/**
 * The static type of each ref (23.21): "series", "numbers" or null when the page cannot tell. A name names its first item (23.2 rule 6).
 * `bad` is a set of pointers with an error: an expression whose `kind` or Math text has an error has no known type.
 */
export function refTypes(draft, bad = new Set()) {
  const types = new Map();
  arr(draft.queries).forEach((q) => {
    if (!isObject(q) || typeof q.ref !== "string" || types.has(q.ref)) return;
    types.set(q.ref, q.format === "time_series" ? "series" : q.format === "table" ? "numbers" : null);
  });
  arr(draft.expressions).forEach((x, i) => {
    if (!isObject(x) || typeof x.ref !== "string" || types.has(x.ref)) return;
    const at = `/expressions/${i}`;
    let type = null;
    if (bad.has(`${at}/kind`)) type = null;
    else if (x.kind === "reduce" || x.kind === "threshold") type = "numbers";
    else if (x.kind === "resample") type = "series";
    else if (x.kind === "math" && !bad.has(`${at}/expression`)) {
      const names = mathRefs(x.expression);
      const known = names.map((n) => (types.has(n) ? types.get(n) : undefined));
      if (known.includes("series")) type = "series";
      else if (names.length && known.every((t) => t === "numbers")) type = "numbers";
    }
    types.set(x.ref, type);
  });
  return types;
}

/** The words of a type in a card head (30a.21): "time series", "numbers" or "type unknown". */
export const typeWords = (type) => (type === "series" ? "time series" : type === "numbers" ? "numbers" : "type unknown");

/**
 * The draft with the item at `index` of the ref space renamed to `to` (30a.10 rule 7). The inputs, the `$` names of the Math texts and the
 * condition that name the old ref follow it. A ref that another item has stays: the query area checks the name first.
 */
export function renameRef(draft, index, to) {
  const items = refItems(draft);
  const from = items[index] && items[index].ref;
  if (typeof from !== "string") return draft;
  const queries = arr(draft.queries).map((q, i) => (i === index ? { ...q, ref: to } : q));
  const nq = arr(draft.queries).length;
  const expressions = arr(draft.expressions).map((x, i) => {
    if (!isObject(x)) return x;
    let e = i + nq === index ? { ...x, ref: to } : x;
    if (e.input === from) e = { ...e, input: to };
    if (e.kind === "math" && typeof e.expression === "string") e = { ...e, expression: renameMath(e.expression, from, to) };
    return e;
  });
  const out = { ...draft, queries, expressions };
  if (draft.condition === from) out.condition = to;
  return out;
}

/** The draft without the member `condition` when it names `ref` and no item has this ref now (30a.10 rule 7). */
export function dropCondition(draft, ref) {
  if (draft.condition !== ref || refItems(draft).some((x) => isObject(x) && x.ref === ref)) return draft;
  return setMember(draft, "condition", undefined);
}

// --- expressions (23.13 to 23.19, 30a.11) ----------------------------------------------------------------------------------------------

export const KINDS = ["reduce", "math", "resample", "threshold"];
export const KIND_WORDS = { reduce: "Reduce", math: "Math", resample: "Resample", threshold: "Threshold" };
/** The functions of Reduce and Resample (23.14): the names of `reduce.calc`, with `total` for the Grafana `sum`. */
export const FUNCTIONS = [["last", "Last"], ["mean", "Mean"], ["min", "Min"], ["max", "Max"], ["total", "Total"], ["count", "Count"]];
export const MODES = [["strict", "Strict"], ["drop_non_numeric", "Drop non-numeric"]];
export const SEVERITIES = ["info", "warning", "critical"];
export const OPERATORS = [["above", "is above"], ["below", "is below"], ["within", "is within range"], ["outside", "is outside range"]];
/** The operators with two values (23.19). */
export const isRange = (is) => is === "within" || is === "outside";

/** True when the alert has a Threshold: the add row then has Threshold not active (30a.11). */
export const hasThreshold = (draft) => arr(draft.expressions).some((x) => isObject(x) && x.kind === "threshold");

/**
 * The draft with a new expression of the kind `kind` at the end (30a.11). It takes the first free ref of the ref space. Reduce, Resample
 * and Threshold take the last ref as input, Math takes the text `$<last ref>`, and a Threshold has one empty level.
 */
export function addExpression(draft, kind) {
  const items = refItems(draft);
  const ref = firstFreeRef(items);
  const lastItem = items.length ? items[items.length - 1] : null;
  const last = lastItem && typeof lastItem.ref === "string" ? lastItem.ref : undefined;
  let e = { ref, kind };
  if (kind === "math") e = setMember(e, "expression", last === undefined ? undefined : `$${last}`);
  else e = setMember(e, "input", last);
  if (kind === "threshold") e.steps = [{}];
  return { ...draft, expressions: [...arr(draft.expressions), e] };
}

/** The draft without the expression at `index` (30a.11). The condition goes when it names the removed ref. */
export function removeExpression(draft, index) {
  const gone = arr(draft.expressions)[index];
  const out = { ...draft, expressions: arr(draft.expressions).filter((_, i) => i !== index) };
  return gone && isObject(gone) ? dropCondition(out, gone.ref) : out;
}

/**
 * The expression with the kind `kind` (30a.11). It keeps the ref and the input. Reduce and Resample keep the function, and a change to
 * Math writes the text `$<input>`. A change to Threshold gives one empty level.
 */
export function changeKind(expr, kind) {
  if (!isObject(expr) || expr.kind === kind) return expr;
  let e = { ref: expr.ref, kind };
  const input = typeof expr.input === "string" ? expr.input : undefined;
  if (kind === "math") e = setMember(e, "expression", input === undefined ? undefined : `$${input}`);
  else e = setMember(e, "input", input);
  if ((kind === "reduce" || kind === "resample") && (expr.kind === "reduce" || expr.kind === "resample")) e = setMember(e, "function", expr.function);
  if (kind === "threshold") e.steps = [{}];
  return ordered(e, ORDER[kind]);
}

/** The values of a level from the texts of its fields: one value for `above` and `below`, two for a range. An empty field is `null`. */
export function levelValues(is, values) {
  const list = (isRange(is) ? [values[0], values[1]] : [values[0]]).map((v) => (typeof v === "number" ? v : null));
  while (list.length && list[list.length - 1] === null) list.pop();
  return list.length ? list : undefined;
}

/** The level with the operator `is` (30a.11): it keeps the first value, and adds or removes the second. */
export function setOperator(level, is) {
  const old = arr(level.values);
  const values = levelValues(is, [old[0], isRange(level.is) && isRange(is) ? old[1] : undefined]);
  return ordered(setMember({ ...level, is }, "values", values), ORDER.level);
}

// --- notify (22.2, 30a.12) ------------------------------------------------------------------------------------------------------------

/** The channel choices of the step `k` (30a.12): the channels of `GET /api/channels` that the step does not hold, "(in step <m>)" for another step. */
export function channelChoices(draft, k, channels) {
  const steps = arr(draft.notify);
  const own = arr(steps[k] && steps[k].channels);
  return channels.filter((c) => !own.includes(c.name)).map((c) => {
    const m = steps.findIndex((s, i) => i !== k && isObject(s) && arr(s.channels).includes(c.name));
    return [c.name, m < 0 ? c.name : `${c.name} (in step ${m + 1})`];
  });
}

/** The uid that follows the title of a new alert (30a.12): the slug of 9.5 cut to 40 characters (22.9). */
export function slugUid(title) {
  return slugify(title).slice(0, 40).replace(/-+$/g, "");
}

// --- durations and times ----------------------------------------------------------------------------------------------------------------

const UNITS_MS = [["d", 86400000], ["h", 3600000], ["m", 60000], ["s", 1000]];

/** A duration text of 4.4 for a count of milliseconds: the largest unit that divides it, as `30s`, `1m` or `1500ms`. */
export function durationText(ms) {
  for (const [unit, size] of UNITS_MS) if (ms >= size && ms % size === 0) return `${ms / size}${unit}`;
  return `${ms}ms`;
}

const isoMs = (iso) => (typeof iso === "number" ? iso : Date.parse(iso));
/** `MM-DD HH:MM` in UTC (30a.21). */
export const shortTime = (iso) => formatTime(isoMs(iso), "utc").slice(5, 16);
/** `HH:MM:SS` in UTC (30a.21). */
export const clockTime = (iso) => formatTime(isoMs(iso), "utc").slice(11, 19);

// --- the draft record (10.8, 30a.15) -----------------------------------------------------------------------------------------------------

/** The key of the stored draft (30a.15): the uid, or `new` for a new alert. */
export const draftUid = (uid) => uid || "new";

/**
 * Reads the text of a stored alert draft. Returns { draft } or { discard: "invalid" | "format" | "uid" | "subject" } (10.8, 30a.15).
 * `uid` is null for a new alert: its draft can hold any uid.
 */
export function readAlertRecord(text, uid, subject) {
  let record;
  try {
    record = JSON.parse(text);
  } catch (error) {
    return { discard: "invalid" };
  }
  const ok = isObject(record) && (typeof record.base_etag === "string" || record.base_etag === null) && isObject(record.document);
  if (!ok) return { discard: "invalid" };
  if (record.document.format_version !== ALERT_FORMAT) return { discard: "format" };
  if (uid && record.document.uid !== uid) return { discard: "uid" };
  if (record.subject !== subject) return { discard: "subject" };
  return { draft: { json_text: null, save_id: null, message: "", base_version: 0, folder: null, ...record } };
}

// --- problems: places, words, order (30a.13, FE-209) -----------------------------------------------------------------------------------

/** The segments of a JSON pointer (RFC 6901). */
export function pointerParts(pointer) {
  if (pointer === "" || typeof pointer !== "string") return [];
  return pointer.slice(1).split("/").map((s) => s.replace(/~1/g, "/").replace(/~0/g, "~"));
}

const QUERY_FIELDS = ["source", "format", "instant", "ref", "time_from", "time_shift", "min_interval", "max_data_points", "sql"];
const KIND_FIELDS = { reduce: ["kind", "input", "function", "mode"], math: ["kind", "expression"], resample: ["kind", "input", "window", "function"], threshold: ["kind", "input", "steps"] };
const LEVEL_FIELDS = ["severity", "is", "values"];
const OPTION_GROUPS = { title: "alert", uid: "alert", folder: "alert", unit: "alert", every: "evaluation", fire_after: "evaluation", keep_firing_for: "evaluation", if_no_data: "failures", if_error: "failures", enabled: "notify", notify: "notify" };
const OPTION_FIELDS = Object.keys(OPTION_GROUPS);
const index = (seg, list) => (/^(0|[1-9][0-9]*)$/.test(seg || "") && Number(seg) < list.length ? Number(seg) : -1);

/**
 * The place of a problem: the key of the node of the page that shows it (30a.13 rule 3), or the nearest parent that has a place.
 * Keys: `document`, `queries`, `query/<i>`, `query/<i>/<member>`, `expressions`, `expression/<i>`, `expression/<i>/<member>`,
 * `expression/<i>/level/<k>`, `expression/<i>/level/<k>/<member>`, `option/<member>`, `step/<k>`, `step/<k>/after`, `step/<k>/channels`.
 * `isNew`: the field Uid exists for a new alert only. `/folder` is the place of the local problem "a folder".
 */
export function placeOf(pointer, draft, { isNew = false } = {}) {
  const [top, i, member, k, levelMember] = pointerParts(pointer);
  if (top === undefined) return "document";
  if (top === "uid") return isNew ? "option/uid" : "document";
  if (top === "condition") return "expressions";
  if (top === "notify") {
    const s = index(i, arr(draft.notify));
    if (i === undefined || s < 0) return "option/notify";
    if (member === "after" || member === "channels") return `step/${s}/${member}`;
    return `step/${s}`;
  }
  if (OPTION_FIELDS.includes(top)) return `option/${top}`;
  if (top === "queries") {
    const q = index(i, arr(draft.queries));
    if (q < 0) return "queries";
    return QUERY_FIELDS.includes(member) ? `query/${q}/${member}` : `query/${q}`;
  }
  if (top === "expressions") {
    const list = arr(draft.expressions);
    const e = index(i, list);
    if (e < 0) return "expressions";
    const fields = (isObject(list[e]) && KIND_FIELDS[list[e].kind]) || ["kind"];
    if (!fields.includes(member)) return `expression/${e}`;
    if (member !== "steps") return `expression/${e}/${member}`;
    const l = index(k, arr(list[e].steps));
    if (k === undefined || l < 0) return `expression/${e}/steps`;
    return LEVEL_FIELDS.includes(levelMember) ? `expression/${e}/level/${l}/${levelMember}` : `expression/${e}/level/${l}`;
  }
  return "document";
}

/** The parent of a place: the place that shows a problem when the page has no node for the place itself (30a.13 rule 3). */
export function parentPlace(place) {
  const p = place.split("/");
  if (place === "document") return null;
  if (p[0] === "query") return p.length > 2 ? `query/${p[1]}` : "queries";
  if (p[0] === "expression") {
    if (p[2] === "level") return p.length > 4 ? `expression/${p[1]}/level/${p[3]}` : `expression/${p[1]}/steps`;
    if (p[2] === "steps") return `expression/${p[1]}`;
    return p.length > 2 ? `expression/${p[1]}` : "expressions";
  }
  if (p[0] === "step") return p.length > 2 ? `step/${p[1]}` : "option/notify";
  return "document";
}

/** The card of a place, `query/<i>` or `expression/<i>`, or null for a place outside the cards. A card shows its problems in one list. */
export function cardOf(place) {
  const p = place.split("/");
  return (p[0] === "query" || p[0] === "expression") && p.length > 1 ? `${p[0]}/${p[1]}` : null;
}

/** The group of the options pane of a place (30a.12): "alert", "evaluation", "failures", "notify", or null. */
export function groupOf(place) {
  const p = place.split("/");
  if (p[0] === "step") return "notify";
  return p[0] === "option" ? OPTION_GROUPS[p[1]] || null : null;
}

const WORDS_TOP = {
  title: "a title", uid: "a uid", folder: "a folder", enabled: "On or Off", unit: "a unit", every: "an interval", condition: "the condition",
  fire_after: "None or a duration", keep_firing_for: "None or a duration", if_no_data: "what no data means", if_error: "what a failed run means",
  notify: "1 to 4 steps",
};
const WORDS_QUERY = { source: "a source", format: "Table or Time series", sql: "the query text", time_from: "a range", min_interval: "min interval (null for 1ms)", max_data_points: "the max points", ref: "a name" };
const WORDS_EXPRESSION = { kind: "a type", input: "an input", function: "a function", mode: "Strict or Drop non-numeric", "window": "a window", expression: "the Math text", steps: "1 to 3 levels", ref: "a name" };
const WORDS_LEVEL = { severity: "a severity", is: "an operator", values: "a value" };
const WORDS_STEP = { after: "a delay (0m for step 1)", channels: "1 to 8 channels" };

/** The Required word of the pointer of a `missing_member` item (30a.21): "a title", "the condition", and so on. */
export function requiredWord(pointer) {
  const p = pointerParts(pointer);
  const last = p[p.length - 1];
  let table = WORDS_TOP;
  if (p[0] === "queries" && p.length === 3) table = WORDS_QUERY;
  else if (p[0] === "expressions" && p.length === 3) table = WORDS_EXPRESSION;
  else if (p[0] === "expressions" && p.length === 5 && p[2] === "steps") table = WORDS_LEVEL;
  else if (p[0] === "notify" && p.length === 3) table = WORDS_STEP;
  else if (p.length !== 1) table = {};
  return Object.hasOwn(table, last) ? table[last] : `the member ${last}`;
}

/** True for a Required problem (30a.13 rule 3): the code `missing_member`. */
export const isRequired = (item) => item.code === "missing_member";

// The rank of a place in the order of the page (30a.9 and 30a.20: the query cards, the expression cards, then the options pane).
const OPTION_RANK = { title: [0, 0], uid: [0, 1], folder: [0, 2], unit: [0, 3], every: [1, 0], fire_after: [1, 1], keep_firing_for: [1, 2], if_no_data: [2, 0], if_error: [2, 1], enabled: [3, 0], notify: [3, 1] };
function rank(place, draft) {
  const p = place.split("/");
  const n = Number(p[1]);
  if (place === "document") return [0];
  if (place === "queries") return [1, 999];
  if (p[0] === "query") return [1, n, p[2] ? QUERY_FIELDS.indexOf(p[2]) : 99];
  if (place === "expressions") return [2, 999];
  if (p[0] === "expression") {
    const e = arr(draft.expressions)[n];
    const fields = (isObject(e) && KIND_FIELDS[e.kind]) || ["kind"];
    if (p[2] === "level") return [2, n, fields.indexOf("steps"), Number(p[3]), p[4] ? LEVEL_FIELDS.indexOf(p[4]) : 9];
    if (p[2] === "steps") return [2, n, fields.indexOf("steps"), -1];
    return [2, n, p[2] ? fields.indexOf(p[2]) : 99];
  }
  if (p[0] === "option") return [3, ...(OPTION_RANK[p[1]] || [9, 0])];
  if (p[0] === "step") return [3, 3, 2 + n, p[2] === "after" ? 0 : p[2] === "channels" ? 1 : -1];
  return [9];
}
function compareRanks(a, b) {
  for (let i = 0; i < Math.max(a.length, b.length); i++) {
    const x = a[i] === undefined ? -2 : a[i];
    const y = b[i] === undefined ? -2 : b[i];
    if (x !== y) return x - y;
  }
  return 0;
}

/**
 * The problems in the order of the page (30a.13 rule 6): the order of F8. Each item gets its `place`. Two items of one place keep the order
 * of the answer. An item with `place` already set (a problem of the page) keeps it.
 */
export function problemOrder(items, draft, opts = {}) {
  return items
    .map((item, i) => ({ item: { ...item, place: item.place || placeOf(item.pointer, draft, opts) }, i }))
    .sort((a, b) => compareRanks(rank(a.item.place, draft), rank(b.item.place, draft)) || a.i - b.i)
    .map((x) => x.item);
}

/** The text of the problem count (30a.21): "<n> error(s)", "<n> required", both with a comma, or "" with no problem. */
export function problemCountText(items) {
  const required = items.filter(isRequired).length;
  const errors = items.length - required;
  const parts = [];
  if (errors) parts.push(`${errors} error${errors === 1 ? "" : "s"}`);
  if (required) parts.push(`${required} required`);
  return parts.join(", ");
}

/** The line of a card for its Required items (30a.13 rule 5): "Required: <words>.", or "" with none. */
export function requiredLine(items) {
  const words = [];
  for (const item of items.filter(isRequired)) {
    const w = item.word || requiredWord(item.pointer);
    if (!words.includes(w)) words.push(w);
  }
  return words.length ? `Required: ${words.join(", ")}.` : "";
}

/** The line of an error item in a card (30a.21): "<message> <code> <pointer>". A field of the options pane shows "<message> <code>". */
export const errorLine = (item, { pointer = true } = {}) => [item.message, item.code, pointer ? item.pointer : null].filter((x) => x !== null && x !== undefined && x !== "").join(" ");

/** The text of the draft state (30a.21): "Not saved yet", "Unsaved changes" or "No changes". */
export const draftStateText = ({ isNew, changed }) => (isNew ? "Not saved yet" : changed ? "Unsaved changes" : "No changes");

/**
 * The state of Save (30a.15): { active, lines }. `lines` is the tooltip. The first lines say what Save does or why it waits, with 3 problems
 * at most; the last line gives the rights of the save (27.8).
 * `json`: null, or the syntax error { line, column, message }. `needs`: { folder, sources, channels }.
 */
export function saveState({ json = null, problems = [], changed = false, isNew = false, needs = { folder: "", sources: [], channels: [] } }) {
  const lines = [];
  let active = false;
  if (json) lines.push(`Fix the JSON first: line ${json.line}:${json.column} ${json.message}`);
  else if (problems.length) {
    lines.push(`Fix the ${problems.length} problem${problems.length === 1 ? "" : "s"} first:`);
    for (const p of problems.slice(0, 3)) lines.push(`${p.pointer} ${isRequired(p) ? "required" : p.message}`);
  } else if (!changed && !isNew) lines.push("No change to save");
  else {
    lines.push("Save: writes a new version");
    active = true;
  }
  const parts = [`alert.write on the group ${needs.folder || "of the alert"}`];
  if (needs.sources.length) parts.push(`source.query on ${needs.sources.join(", ")}`);
  if (needs.channels.length) parts.push(`channel.notify on ${needs.channels.join(", ")}`);
  lines.push(`The save needs: ${parts.join(", ")}.`);
  return { active, lines };
}

/** The sources and the channels that a save of the draft needs (27.8), in the order of the draft, each one time. */
export function saveNeeds(draft) {
  const sources = [];
  for (const q of arr(draft.queries)) if (isObject(q) && typeof q.source === "string" && q.source && !sources.includes(q.source)) sources.push(q.source);
  const channels = [];
  for (const s of arr(draft.notify)) for (const c of arr(isObject(s) ? s.channels : [])) if (typeof c === "string" && !channels.includes(c)) channels.push(c);
  return { sources, channels };
}

// --- the Dry run (30a.14, 30.10, 30.12) ---------------------------------------------------------------------------------------------------

/** The body of `POST /api/alerts/dry-run` and of validate (30.10): the uid of a saved alert, or the folder of a new alert. */
export const checkBody = ({ uid = null, folder = null, document }) => (uid ? { uid, document } : { folder, document });

/**
 * The query that feeds the condition (30a.14 rule 9): from the condition, each `input`, or each `$` name of a Math text in order, back to a
 * query. The first query that the walk finds wins. Null when the walk finds none.
 */
export function feedingQuery(draft) {
  const queries = arr(draft.queries);
  const expressions = arr(draft.expressions);
  const seen = new Set();
  const walk = (ref) => {
    if (typeof ref !== "string" || seen.has(ref)) return null;
    seen.add(ref);
    const q = queries.find((x) => isObject(x) && x.ref === ref);
    if (q) return q;
    const e = expressions.find((x) => isObject(x) && x.ref === ref);
    if (!e) return null;
    for (const next of e.kind === "math" ? mathRefs(e.expression) : [e.input]) {
      const found = walk(next);
      if (found) return found;
    }
    return null;
  };
  return walk(draft.condition);
}

/** The queries whose source has no `source.query` (10.3, 27.12): the source is not in `GET api/sources`. [{ id, ref }] */
export function missingSources(draft, sources) {
  const ids = new Set(sources.map((s) => s.id));
  return arr(draft.queries).filter((q) => isObject(q) && typeof q.source === "string" && q.source && !ids.has(q.source)).map((q) => ({ id: q.source, ref: q.ref }));
}

/** The text of the refusal of `source.query` (30a.21). */
export const sourceRefusal = (missing) => `Refused: you have no source.query on ${missing.map((m) => `${m.id} (query ${m.ref})`).join(", ")}. The Dry run shows values that a panel shows: it needs the same right.`;

/** The refusal of a click on Dry run before any request (30a.14 rule 2), or "". */
export function dryRunRefusal({ json = null, problems = [], missing = [] }) {
  if (json) return `Refused: the JSON has a syntax error at line ${json.line}.`;
  if (problems.length) return `Refused: fix the ${problems.length} problem${problems.length === 1 ? "" : "s"} first.`;
  if (missing.length) return sourceRefusal(missing);
  return "";
}

/** The tooltip of the button Dry run (30a.21), and if the button is active. */
export function dryRunButton({ canWrite, readOnlyFile, editing }) {
  if (readOnlyFile) {
    return { active: false, tip: editing ? "Dry run is not possible on a read-only file. Copy the JSON into a folder of the primary store." : "Dry run is not possible on a read-only file. Check the alert on a Hune with a PostgreSQL primary store." };
  }
  if (!canWrite) return { active: false, tip: "Dry run needs alert.write and source.query" };
  return { active: true, tip: "Dry run: runs the queries and the expressions once on the server. Nothing is stored or sent." };
}

/** The text of an error answer of the Dry run (30a.21, 30.12). `missing`: the queries with no `source.query`, for a `403 forbidden`. */
export function dryRunErrorText(error, missing = []) {
  const code = error && error.code;
  if (code === "forbidden") return missing.length ? sourceRefusal(missing) : "Refused: you have no source.query on a source of the draft. The Dry run shows values that a panel shows: it needs the same right.";
  if (code === "ceiling_exceeded") return "Refused: a query passed a ceiling of your source.query grant.";
  if (code === "server_busy") return "The server runs its most Dry runs now. Try again in 1 s.";
  if (code === "invalid_document") {
    const n = ((error.extra && error.extra.errors) || []).length;
    return `Refused: the server found ${n} problem${n === 1 ? "" : "s"}.`;
  }
  if (code === "read_only_store") return "Refused: the alert is a read-only file.";
  if (!error || error.status === 0 || code === "network_error" || code === "request_timeout") return "The Dry run failed: no answer from the server.";
  return `The request failed: ${code}.`;
}

/** The text of the chip of the last Dry run (30a.21). `result`: { refusal } or { error } or the answer of 30.12. */
export function dryRunChip(result) {
  if (!result) return "";
  if (result.refusal || result.error) return result.error && !result.refused ? "Dry run: error" : "Dry run: refused";
  if (result.class === "error") return "Dry run: error";
  if (result.class === "no_data") return "Dry run: no data";
  const n = arr(result.condition).filter((r) => r.verdict === "breach").length;
  return n ? `Dry run: ${n} in breach` : "Dry run: no breach";
}

const FAILURE_WORDS = { error: "Show Error", firing: "Fire", ok: "Count as OK", keep_state: "Keep the last state" };
/** The values of `if_no_data` and `if_error` with their UI words and help lines (24.7, 30a.21). */
export const FAILURES = [
  ["error", "Show Error", "Opens the Error incident of the alert."],
  ["firing", "Fire", "Counts as a breach of the series."],
  ["ok", "Count as OK", "Counts as clear: a firing series can recover."],
  ["keep_state", "Keep the last state", "Changes nothing. The card says that the last run failed."],
];
const LEVEL_RANK = { info: 0, warning: 1, critical: 2 };

/**
 * The summary of a Dry run (30a.14 rule 5, 30a.21): { state, level, lines }. The state never applies `fire_after`: it is the state of the
 * series at this run. `draft` gives `fire_after`.
 */
export function dryRunSummary(answer, draft) {
  const lines = [];
  if (answer.class === "decided") {
    const rows = arr(answer.condition);
    const breach = rows.filter((r) => r.verdict === "breach");
    if (!breach.length) return { state: "OK", level: null, lines: ["No series in breach."] };
    const level = breach.reduce((top, r) => (LEVEL_RANK[r.level] > LEVEL_RANK[top] ? r.level : top), breach[0].level);
    const fire = typeof draft.fire_after === "string" ? `It fires when the breach lasts ${draft.fire_after}.` : "It fires at once (fire after: None).";
    lines.push(`${breach.length} of ${rows.length} series in breach, the highest at ${level}. ${fire}`);
    return { state: "Firing", level, lines };
  }
  const option = answer.option;
  let state = "Error";
  if (option && option.value === "keep_state") state = "No change";
  else if (option && option.value === "ok") state = "OK";
  else if (option && option.value === "firing") state = "Firing";
  if (option) lines.push(`${option.member === "if_no_data" ? "If there is no data" : "If the run fails"}: ${FAILURE_WORDS[option.value] || option.value}.`);
  return { state, level: null, lines, reason: answer.reason, cls: `${answer.class}: ${answer.code}` };
}

const OP_WORDS = { above: (v) => `above ${v[0]}`, below: (v) => `below ${v[0]}`, within: (v) => `within ${v[0]} and ${v[1]}`, outside: (v) => `outside ${v[0]} and ${v[1]}` };
/** The words of a level (30a.21 facts): "warning above 5". */
export const levelWords = (l) => (isObject(l) && OP_WORDS[l.is] && arr(l.values).length ? `${l.severity} ${OP_WORDS[l.is](l.values)}` : "");

/** The words of a ref in the title of its table (30a.21): "<Kind> query", "Reduce <fn> of <in>", and so on. `kindWord` names a source kind. */
export function refWords(draft, ref, kindWord) {
  const q = arr(draft.queries).find((x) => isObject(x) && x.ref === ref);
  if (q) return `${kindWord(q.source) || "Unknown"} query`;
  const e = arr(draft.expressions).find((x) => isObject(x) && x.ref === ref);
  if (!e) return "";
  if (e.kind === "reduce") return `Reduce ${e.function} of ${e.input}`;
  if (e.kind === "resample") return `Resample ${e.window} ${e.function} of ${e.input}`;
  if (e.kind === "threshold") return `Threshold ${e.input}: ${arr(e.steps).map(levelWords).filter(Boolean).join(", ")}`;
  if (e.kind === "math") return `Math ${e.expression}`;
  return "";
}

/** The text of a ref of the Dry run with no table (30a.21), or "". */
export function refNoTable(item) {
  if (item.omitted) return `The data of ${item.ref} is left out: the answer passed its size limit.`;
  if (item.result === "failed") return `${item.ref} failed: ${item.code}.`;
  if (item.result === "not_run") return `${item.ref} did not run: an input failed.`;
  return "";
}

/** The series key of a label object (24.6): "name=value" pairs joined by ", ", in the order of the answer (byte order of the names). */
export function seriesKey(labels) {
  return Object.entries(labels || {}).map(([k, v]) => `${k}=${v}`).join(", ");
}

/** The text of a key in a table (24.6 rule 2): the empty key shows as "(no labels)". */
export const keyText = (key) => (key === "" ? "(no labels)" : key);

/** The rows of a ref of type `numbers` or `series` of an expression (30a.14 rule 7): [{ key, value, points }]. */
export function itemRows(item) {
  return arr(item.items).map((x) => {
    const values = arr(x.values);
    return { key: seriesKey(x.labels), value: Object.hasOwn(x, "value") ? x.value : values.length ? values[values.length - 1] : null, points: Object.hasOwn(x, "values") ? values.length : null, level: x.level ?? null };
  });
}

/** The rows that a table shows (30a.14 rule 8): 100 rows, then 100 more for each "Show <n> more". */
export const ROWS_STEP = 100;
export const shownRows = (total, pages) => Math.min(total, ROWS_STEP * pages);

// --- versions (30a.15) ------------------------------------------------------------------------------------------------------------------------

/** The file names of an alert (22.3). */
export const versionFile = (uid, n) => `${uid}-v${n}.alert.json`;

/** The text of the versions button (30a.21). `alert` is the answer of 30.6, or null for a new alert. */
export function versionsText({ alert, compare = null, unknown = false }) {
  if (!alert) return "No version yet";
  if (alert.read_only) return `File ${alert.folder}/${alert.uid}.alert.json`;
  if (!alert.access || alert.access.history !== true) return "No history on this server";
  if (unknown) return "Versions unknown";
  if (compare !== null) return `Compare: v${compare} and the draft`;
  return `v${alert.version} · ${alert.updated_by} · ${shortTime(alert.updated_at)}`;
}

/** The question of a restore (30a.21). `changed`: the draft has changes, which the restore loses. */
export const restoreQuestion = (n, m, changed) => `Restore version ${n} as version ${m}?${changed ? " The changes of the draft are lost." : ""}`;
