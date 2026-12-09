// The model of the tab Builder (30a.9 to 30a.15). Pure module: no DOM access, no storage access, no request.
// A draft is an alert document (section 22) that the author edits. Each function gives new objects and never changes its input.
// The page has no validator (23.25): the problems come from `POST /api/alerts/validate`, and the functions of FE-209 in model.js place
// them, word them and order them (32.15 rule 1). This module builds the members that the builder writes.

import { firstFreeRef } from "../editor/query_ops.js";
import { slugify } from "../url_state.js";
import { utcText } from "./model.js";

// --- the document ------------------------------------------------------------------------------------------------------------------

/** The lowest format of the alert document (22.8). A draft of fixed channels only has this format. */
export const ALERT_FORMAT = 1;
/** The format of a draft that holds a destination, an object item of `channels` (22.8 rule 3). */
export const DESTINATION_FORMAT = 2;

/**
 * The bounds that the builder shows (22.22, 23.23, 30a.10 to 30a.12). A Threshold has 3 levels at most in the builder (23.19). The session gives
 * the bounds of the texts (30.18, `parse_limits`): `limitsOf(session)` reads them, and these values are the answer of a session that has none.
 */
export const LIMITS = Object.freeze({ queries: 8, expressions: 16, levels: 3, steps: 4, channels: 8, mathBytes: 1024, titleChars: 128, maxPoints: 10000, messageChars: 500, seriesLineChars: 200, labelChars: 100, folderIdChars: 40 });

/** The bounds of the texts of the alert from `session.alerting.parse_limits` (30.18). A member that the session lacks keeps the value of `LIMITS`. */
export function limitsOf(session) {
  const p = session && session.alerting && session.alerting.parse_limits;
  const pick = (v, fallback) => (Number.isInteger(v) && v > 0 ? v : fallback);
  return {
    messageChars: pick(p && p.message_chars, LIMITS.messageChars),
    seriesLineChars: pick(p && p.series_line_chars, LIMITS.seriesLineChars),
    labelChars: pick(p && p.label_chars, LIMITS.labelChars),
    folderIdChars: pick(p && p.folder_id_chars, LIMITS.folderIdChars),
  };
}

/** The draft of a new alert (30a.9). The page adds no other member, so each other mandatory member is Required. */
export const newDraft = () => ({ format_version: ALERT_FORMAT, queries: [{ ref: "A", min_interval: null }], expressions: [], notify: [{}] });

// The canonical order of the members of each object (22.2, 22.7). The builder writes the members in this order, so the JSON view shows the
// order of the canonical text. A member that the table does not list keeps its place after them.
const ORDER = {
  alert: ["format_version", "uid", "title", "enabled", "unit", "every", "queries", "expressions", "condition", "fire_after", "keep_firing_for", "if_no_data", "if_error", "notify", "message", "series_line"],
  query: ["ref", "source", "format", "sql", "instant", "time_from", "time_shift", "min_interval", "max_data_points"],
  reduce: ["ref", "kind", "input", "function", "mode"],
  math: ["ref", "kind", "expression"],
  resample: ["ref", "kind", "input", "window", "function"],
  threshold: ["ref", "kind", "input", "steps"],
  level: ["severity", "is", "values"],
  step: ["after", "channels"],
  destination: ["channel", "to", "label"],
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
  if (Array.isArray(out.notify)) {
    out.notify = out.notify.map((s) => {
      const step = ordered(s, ORDER.step);
      if (isObject(step) && Array.isArray(step.channels)) step.channels = step.channels.map((c) => ordered(c, ORDER.destination));
      return step;
    });
  }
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

// --- the items of a step (22.2, 22.8, 30a.12c) -------------------------------------------------------------------------------------------

/** True for a destination, an object item of `channels` (22.2). A text item is a fixed channel. */
export const isDestination = (item) => isObject(item);

/** The channel name of an item: the text of a fixed channel, or the member `channel` of a destination. "" for any other value. */
export const itemName = (item) => (typeof item === "string" ? item : isObject(item) && typeof item.channel === "string" ? item.channel : "");

/** The items of the step `k` of the draft, as the draft holds them. */
export const stepItems = (draft, k) => {
  const step = arr(draft.notify)[k];
  return isObject(step) ? arr(step.channels) : [];
};

/** The identity of an item (22.2 rule 4): the pair `channel` and `to` of a destination, or the name of a fixed channel. */
export const itemKey = (item) => (isObject(item) ? `${itemName(item)}\u0000${typeof item.to === "string" ? item.to : ""}` : String(item));

/** True when the draft holds a destination: the format of the draft is 2 then (22.8 rule 3). */
export const hasDestination = (draft) => arr(draft.notify).some((s) => isObject(s) && arr(s.channels).some(isDestination));

/** The format that the page writes (22.8 rule 3): 2 if and only if one item of one step is an object, else 1. */
export const formatOf = (draft) => (hasDestination(draft) ? DESTINATION_FORMAT : ALERT_FORMAT);

/**
 * The draft with `format_version` set by `formatOf`. A draft that has no member `format_version`, or the number 1 or 2, gets the format of its items.
 * A draft with another value keeps it, so the server says why (22.8 rule 6). The author never sees the format.
 */
export function withFormat(draft) {
  if (!isObject(draft)) return draft;
  const v = draft.format_version;
  if (v !== undefined && v !== ALERT_FORMAT && v !== DESTINATION_FORMAT) return draft;
  const format = formatOf(draft);
  return v === format ? draft : { ...draft, format_version: format };
}

/** The destination item `{ channel, to, label }` of a picked target (30.17): `bot` is the name of the bot, `target` has `id` and `label`. */
export function destinationItem(bot, target) {
  const item = { channel: bot, to: String(target.id) };
  if (typeof target.label === "string" && target.label !== "") item.label = target.label;
  return item;
}

/** The draft with `item` at the end of the items of the step `k`. */
export const addItem = (draft, k, item) => ({ ...draft, notify: arr(draft.notify).map((s, i) => (i === k ? { ...s, channels: [...arr(isObject(s) ? s.channels : []), item] } : s)) });

/** The draft without the item `j` of the step `k`. A step with no item has no member `channels` (30a.13: Required). */
export function removeItem(draft, k, j) {
  return { ...draft, notify: arr(draft.notify).map((s, i) => {
    if (i !== k || !isObject(s)) return s;
    const rest = arr(s.channels).filter((_, n) => n !== j);
    const { channels, ...others } = s;
    return rest.length ? { ...others, channels: rest } : others;
  }) };
}

/** The step (0 based) of the draft that holds `item`, or -1. A fixed channel is one time in the alert, and a destination too (22.2 rules 3 and 4). */
export function stepOfItem(draft, item) {
  const key = itemKey(item);
  return arr(draft.notify).findIndex((s) => isObject(s) && arr(s.channels).some((c) => itemKey(c) === key));
}

/** True when the draft holds the destination `to` of the bot `channel` in one step at least (the picker shows "Added"). */
export const holdsDestination = (draft, channel, to) => stepOfItem(draft, { channel, to }) >= 0;

/**
 * The answer of the test of an item (28.10, 30a.12c): the body of `POST /api/channels/{name}/test`. A fixed channel sends `{}`. A destination
 * sends `{ to, alert }` with the draft. The result is null when the draft lacks the title or the uid, which the route needs.
 */
export function testBody(draft, item) {
  if (typeof item === "string") return {};
  if (!isObject(item) || typeof draft.title !== "string" || draft.title === "" || typeof draft.uid !== "string" || draft.uid === "") return null;
  const alert = { uid: draft.uid, title: draft.title, steps: Math.max(1, arr(draft.notify).length) };
  for (const key of ["unit", "message", "series_line"]) if (typeof draft[key] === "string" && draft[key] !== "") alert[key] = draft[key];
  return { to: item.to, alert };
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
/** `MM-DD HH:MM` in UTC (30a.21), with the function of FE-205. */
export const shortTime = (iso) => utcText(isoMs(iso), "mdhm");
/** `HH:MM:SS` in UTC (30a.21), with the function of FE-205. */
export const clockTime = (iso) => utcText(isoMs(iso), "hms");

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
  if (record.document.format_version !== ALERT_FORMAT && record.document.format_version !== DESTINATION_FORMAT) return { discard: "format" };
  if (uid && record.document.uid !== uid) return { discard: "uid" };
  if (record.subject !== subject) return { discard: "subject" };
  return { draft: { json_text: null, save_id: null, message: "", base_version: 0, folder: null, ...record } };
}

// --- problems and Save (30a.13, 30a.15) -------------------------------------------------------------------------------------------------
// The places, the words, the order of F8 and the lines of Save are the functions of FE-209 in model.js (32.15 rule 1).

/** The text of the draft state (30a.21): "Not saved yet", "Unsaved changes" or "No changes". */
export const draftStateText = ({ isNew, changed }) => (isNew ? "Not saved yet" : changed ? "Unsaved changes" : "No changes");

/**
 * The sources, the channels and the bots that a save of the draft needs (27.8), in the order of the draft, each one time. `channels` holds the name of
 * each item, a fixed channel or a bot. `destinations` holds the bots that have a destination which is new or changed against `base`, the stored
 * document: the save asks `alert.channel.write` on them (27.7, 30a.15).
 */
export function saveNeeds(draft, base = null) {
  const sources = [];
  for (const q of arr(draft.queries)) if (isObject(q) && typeof q.source === "string" && q.source && !sources.includes(q.source)) sources.push(q.source);
  const channels = [];
  const destinations = [];
  const stored = new Set(base ? arr(base.notify).flatMap((s) => (isObject(s) ? arr(s.channels) : [])).filter(isDestination).map(itemKey) : []);
  for (const s of arr(draft.notify)) {
    for (const c of arr(isObject(s) ? s.channels : [])) {
      const name = itemName(c);
      if (name && !channels.includes(name)) channels.push(name);
      if (isDestination(c) && name && !stored.has(itemKey(c)) && !destinations.includes(name)) destinations.push(name);
    }
  }
  return { sources, channels, destinations };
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

/** The tooltip of the button Dry run (30a.21), and if the button is active. A read-only alert has no button (30a.9). */
export function dryRunButton({ canWrite }) {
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

/** The text of a key in a table (24.6 rule 2): the function of FE-208. */
export { keyText } from "./model.js";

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

/** The path of the file of a read-only alert, as the instance reads it (30a.21). The API gives the folder and the uid, not the path. */
export const alertFilePath = (alert) => `${alert.folder}/${alert.uid}.alert.json`;

/** The text of the versions button (30a.21). `alert` is the answer of 30.6, or null for a new alert. `file` is false for a read-only PostgreSQL store, which has no file. */
export function versionsText({ alert, compare = null, unknown = false, file = true }) {
  if (!alert) return "No version yet";
  if (alert.read_only && file) return "Versions";
  if (!alert.access || alert.access.history !== true) return "No history on this server";
  if (unknown) return "Versions unknown";
  if (compare !== null) return `Compare: v${compare} and the draft`;
  return `v${alert.version} · ${alert.updated_by} · ${shortTime(alert.updated_at)}`;
}

/** The question of a restore (30a.21). `changed`: the draft has changes, which the restore loses. */
export const restoreQuestion = (n, m, changed) => `Restore version ${n} as version ${m}?${changed ? " The changes of the draft are lost." : ""}`;

// --- Run query (30a.14, 30.12a) ------------------------------------------------------------------------------------------------------------

/** The rows of the table of a result: 50 at most (30a.14). The route gives 1,000 rows at most (30.12a). */
export const RUN_ROWS_SHOWN = 50;

/** The body of `POST /api/alerts/run-query` (30.12a): the uid of a saved alert or the folder of a new alert, never both, and the one query. */
export const runQueryBody = ({ uid = null, folder = null, query }) => (uid ? { uid, query } : { folder, query });

/** A whole number with thousands separators: "4,812". The locale is fixed, so the text does not depend on the browser. */
export const groupDigits = (n) => Number(n).toLocaleString("en-US", { maximumFractionDigits: 6 });

/** "1 row" or "42 rows". */
export const rowsWord = (n) => `${groupDigits(n)} ${n === 1 ? "row" : "rows"}`;

/** A wall time: "118 ms" under 1 s, then seconds with one decimal ("1.4 s"). */
export const runDuration = (ms) => (ms < 1000 ? `${Math.round(ms)} ms` : `${(ms / 1000).toFixed(1)} s`);

/** A limit of time in words: "1 minute", "30 seconds", else milliseconds. */
export function limitDuration(ms) {
  if (ms >= 60000 && ms % 60000 === 0) return `${ms / 60000} ${ms === 60000 ? "minute" : "minutes"}`;
  if (ms >= 1000 && ms % 1000 === 0) return `${ms / 1000} ${ms === 1000 ? "second" : "seconds"}`;
  return `${ms} ms`;
}

/** The right of the button Run query (30a.14 rule 14): { drawn, active, tip }. The button is absent in read mode, as Dry run is (30a.9). */
export function runQueryButton({ canWrite, query, sources = null, running = false }) {
  if (!canWrite) return { drawn: false, active: false, tip: "" };
  if (running) return { drawn: true, active: false, tip: "Running the query", busy: true };
  const source = isObject(query) && typeof query.source === "string" ? query.source : "";
  if (source && sources && !sources.some((s) => s.id === source)) return { drawn: true, active: false, tip: `Run query needs source.query on ${source}` };
  return { drawn: true, active: true, tip: "Run query: runs this query on its source and shows the rows. No condition, no run record, no message." };
}

/** The strip of a result (30a.21): the words in order, "42 rows" first, then the time, the source and the query. */
export function runStrip(answer) {
  return { rows: rowsWord(answer.row_count ?? 0), time: runDuration(answer.duration_ms), source: answer.source, at: `query ${answer.ref}, ${clockTime(answer.ran_at)} UTC` };
}

/** The text of a cell by the kind of its column (7.16): a time is in UTC, a number has thousands separators, "null" is a null. */
export function cellText(kind, cell) {
  if (cell === null || cell === undefined) return "null";
  if (kind === "time") {
    const ms = Number(cell) * 1000;
    if (!Number.isFinite(ms)) return String(cell);
    return new Date(ms).toISOString().replace("T", " ").slice(0, ms % 1000 === 0 ? 19 : 23);
  }
  if (kind === "number") {
    if (typeof cell === "string") return cell === "nan" ? "NaN" : cell === "inf" ? "+Inf" : cell === "-inf" ? "-Inf" : cell;
    return groupDigits(cell);
  }
  return String(cell);
}

/** The table of a frame: { columns: [{ name, num }], rows: [[text]], shown, total }. `shown` is the count of rows drawn, 50 at most. */
export function runTable(frame, limit = RUN_ROWS_SHOWN) {
  const columns = arr(frame && frame.columns);
  const values = arr(frame && frame.values);
  const total = Number.isInteger(frame && frame.rows) ? frame.rows : arr(values[0]).length;
  const shown = Math.min(total, limit);
  const rows = [];
  for (let r = 0; r < shown; r++) rows.push(columns.map((c, k) => cellText(c.kind, arr(values[k])[r])));
  return { columns: columns.map((c) => ({ name: c.name, num: c.kind === "number" || c.kind === "number_text" })), rows, shown, total };
}

/** The line under the table (30a.21): "Showing 50 of 4,812 rows" when the result has more rows than the table, else "All 42 rows shown.". */
export function runRowsNote(answer, shown) {
  const count = answer.row_count ?? shown;
  if (count > shown) return `Showing ${groupDigits(shown)} of ${groupDigits(count)} rows`;
  if (count === 0) return "The query gave no rows.";
  return `All ${rowsWord(count)} shown.`;
}

/** The tab Chart shows when the frame has a time column and a number column, and it has a row (30a.14 rule 12). */
export function runCanChart(frame) {
  const columns = arr(frame && frame.columns);
  return columns.some((c) => c.kind === "time") && columns.some((c) => c.kind === "number") && arr(arr(frame && frame.values)[0]).length > 0;
}

const andList = (names) => (names.length < 2 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`);

/** The line under the chart (30a.21): the columns that it draws and the columns that split it into lines. */
export function runChartNote(frame) {
  const columns = arr(frame && frame.columns);
  const time = columns.find((c) => c.kind === "time");
  const numbers = columns.filter((c) => c.kind === "number").map((c) => c.name);
  const texts = columns.filter((c) => c.kind === "text").map((c) => c.name);
  if (!time || !numbers.length) return "";
  const drawn = `The chart draws the column ${time.name} and the ${numbers.length === 1 ? "column" : "columns"} ${andList(numbers)}`;
  if (texts.length) return `${drawn}, one line for each ${texts.length === 1 ? "value" : "combination of values"} of ${andList(texts)}.`;
  return numbers.length > 1 ? `${drawn}, one line for each of these columns.` : `${drawn}.`;
}

/** The limits note (30a.21). The numbers come from `limits` of the answer. "" when the query did not reach the source (`limits` is null). */
export function runLimitsNote(limits) {
  if (!isObject(limits)) return "";
  return `The query runs with the limits of the source: ${groupDigits(limits.max_rows)} rows, ${limitDuration(limits.max_duration_ms)}. Dry run checks the conditions on this result.`;
}

/** The text of a refusal of the source (30a.21): { head, detail, code }. The text of the source comes from the source, never from Hune. */
export function runRefusal(answer) {
  const detail = typeof answer.source_message === "string" && answer.source_message !== ""
    ? `Source ${answer.source} said: ${answer.source_message}`
    : answer.reason || `Query ${answer.ref} failed.`;
  return { head: `Refused: query ${answer.ref} failed.`, detail, code: answer.code || "" };
}

/** The state of a result card (30a.14 rule 13): "running", "result", "refused", "error", or "" when there is nothing to show. */
export function runState(state) {
  if (state.running && !state.answer && !state.error) return "running";
  if (state.error) return "error";
  if (!state.answer) return "";
  return state.answer.result === "failed" ? "refused" : "result";
}

/** The text of an error answer of Run query (30a.21). `ref` and `source` are those of the query that ran. */
export function runQueryErrorText(error, { ref = "", source = "" } = {}) {
  const code = error && error.code;
  const extra = (error && error.extra) || {};
  if (code === "forbidden") {
    if (extra.action === "alert.write") return "Refused: you have no alert.write on this alert.";
    return `Refused: you have no source.query on ${source || "the source"} (query ${ref}). Run query shows values that a panel shows: it needs the same right.`;
  }
  if (code === "ceiling_exceeded") return "Refused: the query passed a ceiling of your source.query grant.";
  if (code === "server_busy") {
    const s = Number(extra.retry_after);
    return `The server runs its most queries now. Try again in ${Number.isFinite(s) && s > 0 ? s : 1} s.`;
  }
  if (code === "pdp_unavailable") return "The access check does not answer. Try again in a moment.";
  if (code === "invalid_document") {
    const n = arr(extra.errors).length;
    return `Refused: the server found ${n} problem${n === 1 ? "" : "s"} in query ${ref}.`;
  }
  if (code === "read_only_store") return "Refused: the alert is a read-only file.";
  if (code === "payload_too_large") return `Refused: query ${ref} is too large.`;
  if (!error || error.status === 0 || code === "network_error" || code === "request_timeout") return "Run query failed: no answer from the server.";
  return `The request failed: ${code}.`;
}

/** The errors of a `422 invalid_document` of Run query at the pointers of the draft: `/query/sql/0` is `/queries/<index>/sql/0` (30.12a rule 8). */
export function queryProblems(errors, index) {
  return arr(errors).map((e) => ({ ...e, pointer: typeof e.pointer === "string" && (e.pointer === "/query" || e.pointer.startsWith("/query/")) ? `/queries/${index}${e.pointer.slice("/query".length)}` : e.pointer }));
}
