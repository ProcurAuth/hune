// The Message section of the tab Builder (30a.12b, 28.3 rules 20 to 31, D174, D197): the fields Message and Line of each series, the closed list of
// the variables, the check of the text, the worst-case size that the server checks too, and the preview of the text for Discord, Telegram and Email.
// The workspace loads this module with the editor, with import() only (30a.1 rule 4).
//
// The module has two parts. The pure functions have no DOM access: the grammar and the names (rules 21 to 23), the bounds and the size of the
// check of the length (rules 27 and 28), and the renderer of the preview (rules 3 to 15, 24 to 26). They MUST give the sizes of the Rust validator of
// `hune-core`: the vector file `tests/frontend/vectors/FE-210-alert-message.json` serves both (32.4). The view makes the section.
//
// The unit of a size is the UTF-16 code unit, as the limit of each channel is (28.3 rule 12). The unit of a limit of a field is the character.

import { el, uniqueId } from "../ui.js";
import { segmented } from "../editor/form.js";
import { formatNumber, joinParts } from "../units.js";
import { LIMITS, setMember } from "./builder_model.js";

// --- the bounds (28.1, 28.3 rule 27) -----------------------------------------------------------------------------------------------------

/** The limit of the text of each type, in UTF-16 units (28.1). The types `email`, `webhook` and `portal` have no limit for a template. */
export const TYPE_LIMITS = Object.freeze({ discord: 2000, telegram: 4096 });

/** The units of the lines that stay with a Message (28.3 rule 27): until 31, closed 22, reason 408, `and <M> more` 29, 4 line ends, and `[TEST] ` 7. */
export const STAY_UNITS = 501;

/**
 * The bound of each variable in units (the table of 28.3 rule 27): Discord after the escape, Telegram as it is. `label.<name>` has the bound of
 * `key`, and `max_key`, `key` and `label` have the same bound.
 */
export const BOUNDS = Object.freeze({
  discord: Object.freeze({ title: 256, uid: 80, word: 9, level: 8, step: 6, since: 24, at: 24, link: 566, count: 20, max: 400, value: 400, max_key: 1024, key: 1024, label: 1024, raw: 24, unit: 78 }),
  telegram: Object.freeze({ title: 128, uid: 40, word: 9, level: 8, step: 6, since: 24, at: 24, link: 566, count: 20, max: 400, value: 400, max_key: 512, key: 512, label: 512, raw: 24, unit: 39 }),
});

/** The type word of a channel type, for a sentence (28.1). */
export const TYPE_WORDS = Object.freeze({ discord: "Discord", telegram: "Telegram", email: "Email" });

/** The name of a label of the key of a series (28.3 rule 23). */
export const LABEL_NAME = /^[A-Za-z_][A-Za-z0-9_]{0,63}$/;

/** The variables of the two members (28.3 rule 23), in the order of the chips. `level` has two values: the incident for `message`, the series for `series_line`. */
export const ALERT_VARIABLES = Object.freeze(["title", "uid", "level", "word", "step", "since", "at", "link", "count", "max", "max_key"]);
/** The variables of `series_line` only. `{{level}}` is in the first list. */
export const SERIES_VARIABLES = Object.freeze(["key", "value", "raw", "unit"]);

/** The member names of the document, with their words (30a.12b). */
export const MEMBERS = Object.freeze({ message: "Message", series_line: "Line of each series" });

const UNITS = (text) => text.length;
const chars = (text) => [...text].length;
const formatCount = (n) => n.toLocaleString("en-US");

/** The names that a member accepts, as a list of texts. `label.<name>` is listed as `label.<name>`. */
export function variableNames(member) {
  return member === "series_line" ? [...ALERT_VARIABLES, ...SERIES_VARIABLES, "label.<name>"] : [...ALERT_VARIABLES];
}

/** True when `name` is a variable of the member (28.3 rule 23). */
export function isVariable(member, name) {
  if (ALERT_VARIABLES.includes(name)) return true;
  if (member !== "series_line") return false;
  if (SERIES_VARIABLES.includes(name)) return true;
  return name.startsWith("label.") && LABEL_NAME.test(name.slice(6));
}

// --- the grammar (28.3 rules 21 and 22) -------------------------------------------------------------------------------------------------

const NAME_CHAR = /[A-Za-z0-9_.]/;

/**
 * Parses a template (28.3 rule 21): a text with the variables `{{name}}`, no space inside, and no other syntax. A `{{` that does not start a
 * variable, and a `}}` outside a variable, are not permitted. The result is `{ parts, error }`. A part is `{ text }` or `{ name, line, column }`.
 * `error` is null or `{ message, line, column }`: the place of the first fault, from 1, in characters (22.6 rule 5).
 */
export function parseTemplate(text) {
  const parts = [];
  let buffer = "";
  let line = 1;
  let column = 1;
  let i = 0;
  const advance = (str) => {
    for (const ch of str) {
      if (ch === "\n") {
        line += 1;
        column = 1;
      } else column += 1;
    }
  };
  while (i < text.length) {
    if (text.startsWith("{{", i)) {
      let j = i + 2;
      while (j < text.length && NAME_CHAR.test(text[j])) j += 1;
      if (j === i + 2 || !text.startsWith("}}", j)) return { parts, error: { message: "a \"{{\" that does not start a variable", line, column } };
      if (buffer) parts.push({ text: buffer });
      buffer = "";
      parts.push({ name: text.slice(i + 2, j), line, column });
      advance(text.slice(i, j + 2));
      i = j + 2;
    } else if (text.startsWith("}}", i)) {
      return { parts, error: { message: "a \"}}\" outside a variable", line, column } };
    } else {
      const ch = String.fromCodePoint(text.codePointAt(i));
      buffer += ch;
      advance(ch);
      i += ch.length;
    }
  }
  if (buffer) parts.push({ text: buffer });
  return { parts, error: null };
}

const CONTROL = /\p{Cc}/u;

/**
 * The problems of the text of one member (22.2, 28.3 rules 21 and 22): `member` is `message` or `series_line`. Each problem is `{ pointer, code,
 * message, line, column }`, as the server gives it. The checks are the length of the field, the control characters and the grammar with the names.
 * `limits` is `{ messageChars, seriesLineChars }`.
 */
export function templateProblems(member, text, limits = LIMITS) {
  const pointer = `/${member}`;
  if (typeof text !== "string") return [];
  const max = member === "message" ? limits.messageChars : limits.seriesLineChars;
  const out = [];
  const n = chars(text);
  if (n === 0 || n > max) out.push({ pointer, code: "out_of_range", message: `${MEMBERS[member]} has ${n} characters, the range is 1 to ${max}`, line: null, column: null });
  if (member === "message" ? /[^\P{Cc}\n]/u.test(text) : CONTROL.test(text)) {
    out.push({ pointer, code: "bad_format", message: `${MEMBERS[member]} has a control character${member === "message" ? " other than a line end" : ""}`, line: null, column: null });
  }
  const { parts, error } = parseTemplate(text);
  const grammar = [];
  if (error) grammar.push({ pointer, code: "bad_format", message: `${MEMBERS[member]} has ${error.message}`, line: error.line, column: error.column });
  for (const p of parts) {
    if (p.name !== undefined && !isVariable(member, p.name)) {
      grammar.push({ pointer, code: "bad_format", message: `Unknown variable ${p.name}. Variables: ${variableNames(member).join(", ")}.`, line: p.line, column: p.column });
      break;
    }
  }
  // The server gives the first fault in the order of the text (28.3 rule 22): the list of the page starts with the same one.
  grammar.sort((a, b) => a.line - b.line || a.column - b.column);
  return out.concat(grammar);
}

// --- the size of the check of the length (28.3 rules 27 and 28) --------------------------------------------------------------------------

/** The bound of the variable `name` for `type` (28.3 rule 27), or 0 for a name that is not a variable. `label.<name>` has the bound of `key`. */
export function variableBound(type, name) {
  const table = BOUNDS[type];
  if (!table) return 0;
  if (name.startsWith("label.")) return table.label;
  return Object.hasOwn(table, name) ? table[name] : 0;
}

/**
 * The longest text of a template in units (28.3 rule 27): the units of the text of the author as written, and for each variable its bound. A
 * Message adds `STAY_UNITS`. A Line adds nothing. The result is null for a text that does not parse, or has a name that is not a variable of the
 * member, or for a type with no limit: the server then refuses the text first.
 */
export function worstSize(member, text, type) {
  if (!Object.hasOwn(TYPE_LIMITS, type) || typeof text !== "string") return null;
  const { parts, error } = parseTemplate(text);
  if (error) return null;
  let sum = member === "message" ? STAY_UNITS : 0;
  for (const p of parts) {
    if (p.text !== undefined) sum += UNITS(p.text);
    else if (isVariable(member, p.name)) sum += variableBound(type, p.name);
    else return null;
  }
  return sum;
}

/**
 * The refusals of the check of the length (28.3 rules 27 and 28) as `out_of_range` problems. `channels` lists `{ name, type }` in the order of
 * `notify`. For each member that is a text, the first channel whose limit is below the size gives the problem, with the sentence of the server.
 */
export function lengthProblems({ message, series_line: line }, channels) {
  const out = [];
  for (const [member, text] of [["message", message], ["series_line", line]]) {
    if (typeof text !== "string") continue;
    for (const c of channels) {
      const limit = TYPE_LIMITS[c.type];
      const size = limit === undefined ? null : worstSize(member, text, c.type);
      if (size !== null && size > limit) {
        out.push({ pointer: `/${member}`, code: "out_of_range", message: `the longest text is ${formatCount(size)} units, above the limit ${formatCount(limit)} of the channel ${c.name} (${c.type})`, line: null, column: null,
          data: { size, limit, channel: c.name, type: c.type } });
        break;
      }
    }
  }
  return out;
}

/**
 * The strictest channel for a member (30a.12b): the covered channel of `channels` with the largest size against its limit, the first one on a tie.
 * The result is `{ name, type, size, limit }`, or null when no channel has a limit or the text does not parse.
 */
export function strictestChannel(member, text, channels) {
  let best = null;
  for (const c of channels) {
    const limit = TYPE_LIMITS[c.type];
    const size = limit === undefined ? null : worstSize(member, typeof text === "string" ? text : "", c.type);
    if (size === null) continue;
    if (!best || size / limit > best.size / best.limit) best = { name: c.name, type: c.type, size, limit };
  }
  return best;
}

/** The tone of a counter (30a.12b): `ok` below 90 % of the limit, `warn` from 90 % up to the limit, `error` above the limit. */
export function toneOf(size, limit) {
  if (size > limit) return "error";
  return size * 10 >= limit * 9 ? "warn" : "ok";
}

// --- the renderer of the preview (28.3 rules 3 to 15 and 24 to 26) -----------------------------------------------------------------------------

const ESCAPED = new Set(["\\", "*", "_", "~", "`", "|", ">", "<", "#", "-", "[", "]", "(", ")", "@", ":"]);
/** The escape of a data text for Discord (28.7 rule 4): a backslash before each character of the set. */
export const escapeDiscord = (text) => [...text].map((c) => (ESCAPED.has(c) ? `\\${c}` : c)).join("");

/** The most series lines of a message when the page does not know `alerting.max_series_listed`: the default of a distributed instance (29.4). */
export const DEFAULT_MAX_LISTED = 20;

const LEVEL_RANK = { info: 1, warning: 2, critical: 3 };

/**
 * Renders the text of a row for a type (28.3). `row` has: `kind` (`firing` or `error`, the kind of the incident), `row` (`opened`, `raised`, `repeat`,
 * `recovered` or `test`), `word`, `level`, `step` as `{ k, n }`, `since`, `until`, `closed` (`alert disabled`, `alert deleted` or null), `at`, `reason`,
 * `title`, `uid`, `unit`, `link`, `max_listed`, and `series`, the list in the order of rule 8, each `{ key, value_text, raw, level, clearing, labels }`.
 * `message` and `series_line` are the templates, or null. The result is `{ text, listed, total, more, units, subject, over }`: `over` is true when
 * even the text with no series line is above the limit of the type.
 */
export function renderText({ type, message = null, series_line: line = null, row }) {
  const esc = type === "discord" ? escapeDiscord : (s) => s;
  const limit = TYPE_LIMITS[type] ?? Infinity;
  const all = row.series || [];
  const total = row.kind === "firing" ? all.length : 0;
  const first = total ? all[0] : null;
  const rowName = row.row;
  const recovered = rowName === "recovered";
  // The empty key shows as `(no labels)`. This text is form text: it has no escape (28.3 rules 9 and 13).
  const keyOf = (key) => (key === "" ? "(no labels)" : esc(key));
  const levelOf = (s) => (s && s.level && !s.clearing && !recovered ? s.level : "");
  const common = {
    title: esc(row.title ?? ""), uid: esc(row.uid ?? ""), word: row.word, step: `${row.step.k} of ${row.step.n}`, since: row.since, at: row.at, link: row.link,
    count: String(total), max: first ? esc(first.value_text) : "", max_key: first ? keyOf(first.key) : "", level: row.level,
  };
  const seriesValues = (s) => ({
    ...common, level: levelOf(s), key: keyOf(s.key), value: esc(s.value_text), raw: s.raw === null || s.raw === undefined ? "" : esc(String(s.raw)), unit: esc(row.unit ?? ""),
  });
  const fill = (template, values, labels) => parseTemplate(template).parts.map((p) => {
    if (p.text !== undefined) return p.text;
    if (p.name.startsWith("label.")) return esc((labels && Object.hasOwn(labels, p.name.slice(6)) ? labels[p.name.slice(6)] : "") ?? "");
    return Object.hasOwn(values, p.name) ? values[p.name] : "";
  }).join("");
  const firstLine = () => (row.title ? `[${row.level}] ${row.word} ${common.title} (${common.uid})` : `[${row.level}] ${row.word} (${common.uid})`);
  const seriesLine = (s) => {
    if (line !== null) return fill(line, seriesValues(s), s.labels || labelsOfKey(s.key));
    const lv = levelOf(s);
    return `- ${keyOf(s.key)}: ${esc(s.value_text)}${lv ? ` (${lv})` : ""}`;
  };
  const build = (listed) => {
    const lines = [];
    if (message !== null) {
      const head = fill(message, common, null);
      lines.push(row.word === "TEST" ? `[TEST] ${head}` : head);
      if (recovered) {
        lines.push(`until: ${row.until}`);
        if (row.closed) lines.push(`closed: ${row.closed}`);
      }
      if (row.kind === "error") lines.push(`reason: ${esc(row.reason ?? "")}`);
    } else {
      lines.push(firstLine());
      if (rowName === "opened" || rowName === "test") lines.push(`step: ${row.step.k} of ${row.step.n}`);
      if (row.word === "RAISED") lines.push(`level: raised to ${row.level}`);
      lines.push(`since: ${row.since}`);
      if (recovered) {
        lines.push(`until: ${row.until}`);
        if (row.closed) lines.push(`closed: ${row.closed}`);
      }
      lines.push(`at: ${row.at}`);
      if (row.kind === "error") lines.push(`reason: ${esc(row.reason ?? "")}`);
      if (row.kind === "firing") lines.push(`${total} series:`);
    }
    if (row.kind === "firing") {
      for (const s of all.slice(0, listed)) lines.push(seriesLine(s));
      if (total - listed >= 1) lines.push(`and ${total - listed} more`);
    }
    if (message === null) lines.push(`link: ${row.link}`);
    return lines.join("\n");
  };
  const cap = Math.min(total, Number.isInteger(row.max_listed) ? row.max_listed : total);
  let listed = cap;
  let text = build(listed);
  while (UNITS(text) > limit && listed > 0) {
    listed -= 1;
    text = build(listed);
  }
  const subjectOf = () => {
    const head = text.split("\n")[0];
    return head === "" ? `[${row.level}] ${row.word} (${common.uid})` : head;
  };
  return { text, listed, total, more: total - listed, units: UNITS(text), subject: type === "email" ? subjectOf() : null, over: UNITS(text) > limit };
}

const BYTES = new TextEncoder();

/** Compares two texts in the byte order of UTF-8 (24.6). */
function compareBytes(a, b) {
  const x = BYTES.encode(a);
  const y = BYTES.encode(b);
  for (let i = 0; i < Math.min(x.length, y.length); i += 1) if (x[i] !== y[i]) return x[i] - y[i];
  return x.length - y.length;
}

/**
 * The labels of a series key (24.6, 28.5): the text `k=v, k=v` gives `{ k: v }`. The key has no escape, so the function reads it with the rule of the
 * server (`labels_of` of hune-core): the key splits at each `, `, and a part starts a new label when it holds `=` and the text before its first `=` is a
 * name above the name before it in byte order. Another part goes on the value before it.
 */
export function labelsOfKey(key) {
  const out = [];
  if (typeof key !== "string" || key === "") return {};
  let prefix = "";
  for (const part of key.split(", ")) {
    const at = part.indexOf("=");
    const name = at >= 0 ? prefix + part.slice(0, at) : "";
    const last = out[out.length - 1];
    if (at >= 0 && name !== "" && (!last || compareBytes(last[0], name) < 0)) {
      out.push([name, part.slice(at + 1)]);
      prefix = "";
    } else if (last) last[1] += `, ${part}`;
    else prefix += `${part}, `;
  }
  return Object.fromEntries(out);
}

/** The value text of a message (28.11 rule 1): the text of 9.15 with the unit, with the spaces at the two ends removed. A null value has `no value`. */
export function messageValueText(v, unit) {
  if (v === null || v === undefined) return "no value";
  return joinParts(formatNumber(v, unit || "none")).trim();
}

const utcMs = (ms) => new Date(ms).toISOString();

/**
 * The row of the preview (30a.12b). With a result of a Dry run that has series in breach, the row is an `opened` row of the step 1 with the series of
 * the result. Else it is the test row of 28.10 rule 6 with its sample series, and `sample` is true. `result` is the answer of the Dry run (30.12) or null.
 * `draft` gives the title, the uid, the unit and the count of steps. `link` is the link of the alert, `now` the time of the sample.
 */
export function previewRow({ draft, result, link, now, maxListed = DEFAULT_MAX_LISTED }) {
  const unit = typeof draft.unit === "string" ? draft.unit : "none";
  const steps = Math.max(1, Array.isArray(draft.notify) ? draft.notify.length : 1);
  const base = { title: typeof draft.title === "string" ? draft.title : "", uid: typeof draft.uid === "string" ? draft.uid : "", unit: typeof draft.unit === "string" ? draft.unit : "", link, max_listed: maxListed, step: { k: 1, n: steps }, kind: "firing" };
  const rows = result && result.class === "decided" && Array.isArray(result.condition) ? result.condition.filter((r) => r && r.verdict === "breach") : [];
  if (!rows.length) {
    const t = utcMs(now);
    return { sample: true, at: null, row: { ...base, row: "test", word: "TEST", level: "warning", since: t, at: t,
      series: [{ key: "sample=1", value_text: messageValueText(42, unit), raw: 42, level: "warning", clearing: false, labels: { sample: "1" } }] } };
  }
  const series = rows.map((r) => ({ key: String(r.key ?? ""), value_text: messageValueText(typeof r.value === "number" ? r.value : null, unit), raw: typeof r.value === "number" ? r.value : null,
    level: r.level || "info", clearing: false, labels: labelsOfKey(r.key) }));
  const order = (s) => LEVEL_RANK[s.level] || 0;
  const byte = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
  series.sort((a, b) => order(b) - order(a) || byte(new TextEncoder().encode(a.key).join(","), new TextEncoder().encode(b.key).join(",")));
  const ms = Date.parse(result.at);
  const t = Number.isFinite(ms) ? utcMs(ms) : utcMs(now);
  const level = series.reduce((m, s) => (order(s) > (LEVEL_RANK[m] || 0) ? s.level : m), "info");
  return { sample: false, at: Number.isFinite(ms) ? ms : now, row: { ...base, row: "opened", word: "FIRING", level, since: t, at: t, series } };
}

/** The label names of the last result (30a.12b): the names of the labels of the keys of its condition, sorted, each one time, at most 20. */
export function resultLabelNames(result) {
  const names = new Set();
  const rows = result && Array.isArray(result.condition) ? result.condition : [];
  for (const r of rows) for (const name of Object.keys(labelsOfKey(r && r.key))) if (LABEL_NAME.test(name)) names.add(name);
  return [...names].sort().slice(0, 20);
}

// --- the view ------------------------------------------------------------------------------------------------------------------------------

const HELP = Object.freeze({
  message: "Optional. A header of one or more lines. Empty: the fixed header.",
  series_line: "Optional. One line for each listed series. Empty: - {{key}}: {{value}} ({{level}}).",
});

// The mirror of a text area: the same text with the variables marked and an unknown variable underlined with a wavy line. The text of the mirror is
// transparent, so only the marks show, under the real text of the area.
function mirrorNodes(member, text) {
  const nodes = [];
  const { parts, error } = parseTemplate(text);
  let used = 0;
  for (const p of parts) {
    if (p.text !== undefined) {
      nodes.push(p.text);
      used += p.text.length;
    } else {
      const raw = `{{${p.name}}}`;
      nodes.push(el("span", { class: isVariable(member, p.name) ? "tpl__var" : "tpl__bad", text: raw }));
      used += raw.length;
    }
  }
  if (error) nodes.push(el("span", { class: "tpl__bad", text: text.slice(used, used + 2) }), text.slice(used + 2));
  return nodes;
}

/**
 * The Message section (30a.12b). `ctx` gives: `draft()`, `change(fn)`, `scope`, `readOnly`, `limits`, `channels()` (the `{ name, type }` of the channels
 * of the draft in the order of `notify`), `result()` (the last Dry run or null), `link(uid)`, `maxListed`, `register(place, control, msg)`, `derived(fn)`. It returns
 * `{ el }`. The section repaints its counters and its preview at each change of the draft through `ctx.derived`.
 */
export function messageSection(ctx) {
  const d = ctx.draft();
  const ui = { focus: "message", type: "discord" };
  const fields = {};
  const fixedChips = [];
  let labelChips = [];

  const field = (member) => {
    const id = uniqueId("msg");
    const text = typeof d[member] === "string" ? d[member] : "";
    const area = el("textarea", { class: "input tpl", id, rows: member === "message" ? 3 : 2, spellcheck: "false", "aria-describedby": `${id}-help ${id}-err`, dataset: { testid: member === "message" ? "alert-message" : "alert-series-line" } });
    area.value = text;
    area.readOnly = ctx.readOnly;
    const mirror = el("div", { class: "tpl__mirror", "aria-hidden": "true" });
    const count = el("span", { class: "field__count", dataset: { testid: `${area.dataset.testid}-count` } });
    const err = el("p", { class: "ab-msg", id: `${id}-err`, hidden: true });
    const max = () => (member === "message" ? ctx.limits.messageChars : ctx.limits.seriesLineChars);
    const paint = () => {
      const t = area.value;
      mirror.replaceChildren(...mirrorNodes(member, t), "\n");
      const n = chars(t);
      count.textContent = `${n} / ${max()}`;
      count.dataset.tone = n > max() ? "error" : n * 10 >= max() * 9 ? "warn" : "ok";
      area.style.height = "auto";
      area.style.height = `${area.scrollHeight}px`;
    };
    const apply = ctx.scope.debounce((t) => ctx.change((x) => setMember(x, member, t === "" ? undefined : t)));
    area.addEventListener("input", () => {
      paint();
      apply(area.value);
    });
    area.addEventListener("blur", () => apply.now());
    area.addEventListener("focus", () => {
      ui.focus = member;
      paintChips();
      paintMeter();
    });
    const label = el("label", { class: "field__label", for: id, text: MEMBERS[member] });
    const node = el("div", { class: "field" }, el("div", { class: "field__row" }, label, count),
      el("div", { class: "tpl__box" }, mirror, area), el("span", { class: "field__hint", id: `${id}-help`, text: HELP[member] }), err);
    fields[member] = { area, paint, err, node };
    ctx.register(`message/${member}`, area, err);
    paint();
    return node;
  };

  // The variables as chips (28.3 rule 23). A click inserts `{{name}}` at the caret of the last field that had the focus.
  const insert = (name) => {
    const member = ui.focus;
    const area = fields[member].area;
    if (ctx.readOnly) return;
    const start = area.selectionStart ?? area.value.length;
    const end = area.selectionEnd ?? start;
    area.focus();
    area.setRangeText(`{{${name}}}`, start, end, "end");
    area.dispatchEvent(new Event("input", { bubbles: true }));
  };
  const chip = (name, { series = false } = {}) => {
    const b = el("button", { type: "button", class: "btn btn--sm vchip", text: `{{${name}}}`, dataset: { testid: `alert-var-${name}` }, on: { click: () => {
      if (b.getAttribute("aria-disabled") === "true") return;
      insert(name);
    } } });
    b.dataset.series = String(series);
    return b;
  };
  const group = (head, nodes, hint = null) => el("div", { class: "vchips__group" }, el("span", { class: "vchips__h", text: head }), el("div", { class: "vchips__l" }, ...nodes), ...(hint ? [el("p", { class: "field__hint", text: hint })] : []));
  const chipsBox = el("div", { class: "vchips", role: "group", "aria-label": "Variables", dataset: { testid: "alert-variables" } });
  const labelsBox = el("div", { class: "vchips__l" });
  // A chip of the series is active when the last focus was in the field "Line of each series" (30a.12b).
  const paintChips = () => {
    const names = resultLabelNames(ctx.result());
    labelChips = names.map((n) => chip(`label.${n}`, { series: true }));
    labelsBox.replaceChildren(...(labelChips.length ? labelChips : [el("span", { class: "field__hint", text: "No result yet." })]));
    for (const b of [...fixedChips, ...labelChips]) {
      const off = ctx.readOnly || (b.dataset.series === "true" && ui.focus !== "series_line");
      if (off) b.setAttribute("aria-disabled", "true");
      else b.removeAttribute("aria-disabled");
    }
  };

  // The preview, the counter and the line of the strictest channel.
  const bubble = el("div", { class: "bub", dataset: { testid: "alert-message-bubble" } });
  const bubbleText = el("pre", { class: "bub__txt", dataset: { testid: "alert-message-text" } });
  const bubbleHead = el("div", { class: "bub__who" });
  const mailHeader = el("dl", { class: "bub__hdr", hidden: true });
  const avatar = el("div", { class: "bub__av", "aria-hidden": "true", text: "H" });
  bubble.append(avatar, el("div", { class: "bub__body" }, bubbleHead, mailHeader, bubbleText));
  const note = el("span", { class: "prev__from", dataset: { testid: "alert-message-from" } });
  const meter = el("div", { class: "prev__meter", role: "status", dataset: { testid: "alert-message-meter" } });
  const meterText = el("span", { dataset: { testid: "alert-message-counter" } });
  const bar = el("span", { class: "prev__bar", "aria-hidden": "true" }, el("i"));
  meter.append(bar, meterText);
  const strict = el("p", { class: "msg-note", dataset: { testid: "alert-message-strictest" } });
  const fit = el("p", { class: "prev__fit", dataset: { testid: "alert-message-fit" } });
  const problem = el("p", { class: "msg-note", hidden: true, dataset: { testid: "alert-message-nopreview" } });
  const seg = segmented({ label: "Preview as", items: [{ value: "discord", label: "Discord" }, { value: "telegram", label: "Telegram" }, { value: "email", label: "Email" }], value: ui.type,
    onChange: (v) => {
      ui.type = v;
      paintMeter();
      paintPreview();
    } });
  seg.el.dataset.testid = "alert-message-type";

  const problems = () => ["message", "series_line"].flatMap((m) => templateProblems(m, ctx.draft()[m], ctx.limits));

  function paintMeter() {
    const draft = ctx.draft();
    const member = ui.focus;
    const text = typeof draft[member] === "string" ? draft[member] : "";
    const limit = TYPE_LIMITS[ui.type];
    const size = limit === undefined ? null : worstSize(member, text, ui.type);
    if (limit === undefined) {
      meterText.textContent = "Email: no limit of the text";
      meter.dataset.tone = "ok";
      bar.hidden = true;
    } else if (size === null) {
      meterText.textContent = `- / ${formatCount(limit)} (${TYPE_WORDS[ui.type]})`;
      meter.dataset.tone = "ok";
      bar.hidden = false;
      bar.firstChild.style.width = "0%";
    } else {
      meterText.textContent = `${formatCount(size)} / ${formatCount(limit)} (${TYPE_WORDS[ui.type]})`;
      meter.dataset.tone = toneOf(size, limit);
      bar.hidden = false;
      bar.firstChild.style.width = `${Math.min(100, Math.round((size / limit) * 100))}%`;
    }
    const worst = strictestChannel(member, text, ctx.channels());
    strict.textContent = worst ? `The longest text is ${formatCount(worst.size)} units for ${worst.name} (${worst.type}), limit ${formatCount(worst.limit)}.` : "";
    strict.hidden = !worst;
  }

  function paintPreview() {
    const draft = ctx.draft();
    const bad = problems().filter((p) => p.code === "bad_format");
    const result = ctx.result();
    const row = previewRow({ draft, result, link: ctx.link(typeof draft.uid === "string" ? draft.uid : ""), now: Date.now(), maxListed: ctx.maxListed });
    bubble.hidden = bad.length > 0;
    problem.hidden = bad.length === 0;
    problem.textContent = bad.length ? "No preview: fix the message first." : "";
    fit.textContent = "";
    if (row.sample) note.textContent = "No result yet. The preview uses the sample series of the test.";
    else note.textContent = `With the values of the last Dry run, ${new Date(row.at).toISOString().slice(11, 19)} UTC`;
    if (bad.length) return;
    const msg = typeof draft.message === "string" && draft.message !== "" ? draft.message : null;
    const line = typeof draft.series_line === "string" && draft.series_line !== "" ? draft.series_line : null;
    const out = renderText({ type: ui.type, message: msg, series_line: line, row: row.row });
    bubbleText.textContent = out.text;
    bubbleHead.replaceChildren(ui.type === "email" ? el("span", { text: "Email" }) : el("b", { text: "Hune" }), ...(ui.type === "discord" ? [el("span", { class: "badge", text: "BOT" })] : []));
    avatar.hidden = ui.type === "email";
    mailHeader.hidden = ui.type !== "email";
    if (ui.type === "email") mailHeader.replaceChildren(el("dt", { text: "Subject" }), el("dd", { text: out.subject }));
    fit.textContent = out.total ? `${out.listed} of ${out.total} series listed.${out.more ? ` ${out.more} more.` : ""}` : "";
  }

  function paintAll() {
    for (const f of Object.values(fields)) f.paint();
    paintChips();
    paintMeter();
    paintPreview();
  }

  const section = el("section", { class: "ab-section msg", "aria-labelledby": "ab-message-title", dataset: { testid: "alert-message-section" } },
    el("h3", { class: "ab-section__title", id: "ab-message-title" }, el("span", { text: "Message" }), el("span", { class: "ab-count", text: "optional · for Discord, Telegram and Email" })),
    field("message"), field("series_line"),
    chipsBox,
    el("div", { class: "prev", dataset: { testid: "alert-message-preview" } },
      el("div", { class: "prev__head" }, el("h4", { class: "prev__title", text: "Preview" }), seg.el, note),
      problem, bubble, meter, strict, fit));
  fixedChips.push(...ALERT_VARIABLES.map((n) => chip(n)), ...SERIES_VARIABLES.map((n) => chip(n, { series: true })));
  chipsBox.append(group("Alert", fixedChips.slice(0, ALERT_VARIABLES.length)), group("Series, line only", fixedChips.slice(ALERT_VARIABLES.length)), group("Labels, last result", [labelsBox]));
  ctx.derived(paintAll);
  paintAll();
  return { el: section, paint: paintAll, focus: () => fields.message.area.focus() };
}

