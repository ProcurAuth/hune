// The pure functions of the alert pages (30a.1 rule 5): the state words and the lines (25.16), the escalation line and the channel marks (30a.7),
// the texts of the times (30a.21), the filters and the address (30a.5, 30a.2), the model of a group card (30a.6), the series of a chart and the lane
// of the runs (30a.7, 30a.8), the places of the problems of a draft (30a.13), and the destination of a Discord channel (30a.18). Pure module: no DOM access. Each exported function has a vector
// file FE-203 to FE-209 (32.15), and the test alert_model_coverage.test.mjs fails when a function has none.

import { formatNumber, joinParts } from "../units.js";

const SEC = 1000;
const MIN = 60 * SEC;
const HOUR = 60 * MIN;
const DAY = 24 * HOUR;

// --- FE-205: the texts of the times (30a.21) -----------------------------------------------------------------------------------------

/** An age (30a.21): "<n> s", "<n> min", "<n> h" or "<n> d", rounded. A value that rounds to the next unit takes that unit. */
export function age(ms) {
  const v = Math.max(0, Number.isFinite(ms) ? ms : 0);
  const s = Math.round(v / SEC);
  if (s < 60) return `${s} s`;
  const m = Math.round(v / MIN);
  if (m < 60) return `${m} min`;
  const h = Math.round(v / HOUR);
  if (h < 24) return `${h} h`;
  return `${Math.round(v / DAY)} d`;
}

/** The time of a line of 25.16 rules 7 and 8: an age of 1 min at least, because the change comes at a run (25.16 rule 9). */
export function leastAge(ms) {
  return age(Math.max(MIN, ms));
}

const pad = (n, w = 2) => String(n).padStart(w, "0");

/**
 * A time in UTC (30a.2 rule 2). `form` is "hm" (`HH:MM`), "hms" (`HH:MM:SS`), "mdhm" (`MM-DD HH:MM`), "ymdhm" (`YYYY-MM-DD HH:MM`), "md" (`MM-DD`)
 * or "file" (`YYYYMMDD-HHmmss`, the file name of a draft, 22.3).
 */
export function utcText(ms, form = "hm") {
  if (!Number.isFinite(ms)) return "";
  const d = new Date(ms);
  const hm = `${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())}`;
  const md = `${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())}`;
  if (form === "hms") return `${hm}:${pad(d.getUTCSeconds())}`;
  if (form === "mdhm") return `${md} ${hm}`;
  if (form === "ymdhm") return `${d.getUTCFullYear()}-${md} ${hm}`;
  if (form === "md") return md;
  if (form === "file") return `${d.getUTCFullYear()}${pad(d.getUTCMonth() + 1)}${pad(d.getUTCDate())}-${pad(d.getUTCHours())}${pad(d.getUTCMinutes())}${pad(d.getUTCSeconds())}`;
  return hm;
}

/** A kept period (30a.21): "<n> days" for a whole number of days, else an age. */
export function keptPeriod(ms) {
  if (Number.isFinite(ms) && ms > 0 && ms % DAY === 0) return `${ms / DAY} days`;
  return age(ms);
}

/** The length of a silence (30a.17, 30a.21): "30 minutes", "1 hour", "3 days". A length that is not a whole number of minutes is an age. */
export function lengthText(ms) {
  const word = (n, one) => `${n} ${one}${n === 1 ? "" : "s"}`;
  if (!Number.isFinite(ms) || ms <= 0) return age(ms);
  if (ms % DAY === 0) return word(ms / DAY, "day");
  if (ms % HOUR === 0) return word(ms / HOUR, "hour");
  if (ms % MIN === 0) return word(ms / MIN, "minute");
  return age(ms);
}

/** The duration of a run (30a.8): "<n> ms" under 1 s, "<n.n> s" under 1 min, else an age. */
export function durationText(ms) {
  if (!Number.isFinite(ms) || ms < 0) return "";
  if (ms < SEC) return `${Math.round(ms)} ms`;
  if (ms < MIN) return `${String(Math.round(ms / 100) / 10)} s`;
  return age(ms);
}

const DURATION_RE = /^([1-9][0-9]{0,8})(ms|s|m|h|d)$/;
const UNIT_MS = { ms: 1, s: SEC, m: MIN, h: HOUR, d: DAY };

/** The milliseconds of a duration of 4.4, or of the text "0m" of a first escalation step (22.2 rule 1). Another text gives null. */
export function durationMs(text) {
  if (text === "0m") return 0;
  const m = typeof text === "string" ? DURATION_RE.exec(text) : null;
  return m ? Number(m[1]) * UNIT_MS[m[2]] : null;
}

// --- FE-203: the state word, the level word and the state line (25.16, 30a.7 rules 1 to 4) ---------------------------------------------

/** The state words of 25.16 rule 1, and `Unknown` while the alert state database does not answer (30a.7 rule 1). */
const STATE_WORDS = Object.freeze({ disabled: "Disabled", error: "Error", firing: "Firing", ok: "OK", unknown: "Unknown" });
const LEVELS = ["info", "warning", "critical"];
/** The UI words of the failure options (24.7). */
const OPTION_WORDS = Object.freeze({ error: "Show Error", firing: "Fire", ok: "Count as OK", keep_state: "Keep the last state" });

/** The state key of a list item (30.4): `disabled`, `error`, `firing`, `ok`, or `unknown` when `status` is null. */
export function stateOf(item) {
  const s = item && item.status;
  if (!s || typeof s !== "object") return "unknown";
  return Object.hasOwn(STATE_WORDS, s.state) && s.state !== "unknown" ? s.state : "unknown";
}

/** The state word of a list item (25.16 rule 1, 30a.7 rule 1). */
export function stateWord(item) {
  return STATE_WORDS[stateOf(item)];
}

/** The level word of a list item: the level of the incident of `Firing` or `Error`, else null (25.16 rule 2). */
export function levelOf(item) {
  const key = stateOf(item);
  if (key !== "firing" && key !== "error") return null;
  return LEVELS.includes(item.status.level) ? item.status.level : null;
}

/** The accessible name of the state and the level (30a.7 rule 2): "Firing, critical", or the state word alone. */
export function stateLabel(item) {
  const level = levelOf(item);
  return level ? `${stateWord(item)}, ${level}` : stateWord(item);
}

/**
 * The badge of a state (30a.7 rule 1): a short word, a tone and the full label. A firing alert and an alert in error that have a level show
 * the level (Crit, Warn, Info). Without a level they show Fire and Err. The other states show OK, Off and Unk.
 */
export function stateBadge(item) {
  const key = stateOf(item);
  const level = levelOf(item);
  const label = stateLabel(item);
  if ((key === "firing" || key === "error") && level) {
    return { key, label, word: { critical: "Crit", warning: "Warn", info: "Info" }[level], tone: { critical: "error", warning: "warn", info: "ok" }[level] };
  }
  const plain = { firing: ["Fire", "error"], error: ["Err", "error"], ok: ["OK", "info"], disabled: ["Off", null], unknown: ["Unk", null] }[key];
  return { key, label, word: plain[0], tone: plain[1] };
}

/**
 * The place of the ref of a run code (24.12): "query", "expression" or "condition". The list item of 30.4 does not name the kind of a ref, so the
 * code decides. The codes of a query, of an expression or of the condition alone have one place. `no_data`, `too_many_series` and `too_many_cells`
 * can have several places: they take "query", the place of the first rule that gives them (24.5 rules 2 to 4).
 */
export function refPlace(code) {
  if (code === "not_finite" || code === "bad_series_key" || code === "series_key_too_long" || code === "duplicate_series") return "condition";
  if (code === "label_join_ambiguous") return "expression";
  return "query";
}

/** The line text of a run code (24.12, the card line `Last run failed`). `place` is the place of the ref (refPlace). */
export function lineText(code, ref, place) {
  if (code === "evaluation_timeout") return "the run passed its time limit";
  if (code === "internal_error") return ref ? `ref ${ref} failed: internal_error` : "the run failed: internal_error";
  if (code === "no_data") return place === "condition" ? `no data from the condition ${ref}` : `no data from query ${ref}`;
  if (code === "not_finite") return `condition ${ref}: a value is not a finite number`;
  if (place === "condition") return `condition ${ref} failed: ${code}`;
  if (place === "expression") return `expression ${ref} failed: ${code}`;
  if (code === "timeout") return `query ${ref} timed out`;
  return `query ${ref} failed: ${code}`;
}

/**
 * The state line of a list item (25.16 rules 4 to 9), or null. `now` is the time of the display, and `readAt` the time of the list answer: the
 * members `fire_in_ms` and `clear_in_ms` count from it. The result is `{ kind, text, tip, share }`: the kind is "error", "fail", "clear" or
 * "pend"; `share` is the part of the time spent (0 to 1) for the bar of "clear" and "pend", else null.
 */
export function stateLine(item, now, readAt = now) {
  const key = stateOf(item);
  if (key === "disabled" || key === "unknown") return null;
  const s = item.status;
  if (key === "error") return typeof s.reason === "string" && s.reason !== "" ? { kind: "error", text: s.reason, tip: null, share: null } : null;
  const run = s.last_run;
  if (run && (run.class === "error" || run.class === "no_data") && typeof run.failing_since === "string") {
    const option = run.class === "no_data" ? item.if_no_data : item.if_error;
    if (option === "keep_state" || option === "error") {
      const at = Date.parse(run.at);
      const since = Date.parse(run.failing_since);
      const what = run.class === "no_data" ? "If there is no data" : "If the run fails";
      const verb = run.class === "no_data" ? "The runs have no data since" : "The runs fail since";
      return {
        kind: "fail",
        text: `Last run failed ${age(now - at)} ago: ${lineText(run.code, run.ref, refPlace(run.code))}.`,
        tip: `${what}: ${OPTION_WORDS[option]}. ${verb} ${utcText(since)} (${age(now - since)}).`,
        share: null,
      };
    }
  }
  const spent = now - readAt;
  if (key === "firing" && Number.isFinite(s.clear_in_ms)) {
    const keep = durationMs(item.keep_firing_for) || 0;
    const left = Math.max(0, s.clear_in_ms - spent);
    return {
      kind: "clear",
      text: `Back to normal. Clears in ${leastAge(left)}.`,
      tip: `Keeps firing for ${age(keep)} after the last breach. The series are back to normal since ${age(keep - left)}.`,
      share: keep > 0 ? Math.min(1, Math.max(0, (keep - left) / keep)) : 1,
    };
  }
  if (key === "ok" && Number.isFinite(s.fire_in_ms)) {
    const after = durationMs(item.fire_after) || 0;
    const left = Math.max(0, s.fire_in_ms - spent);
    return {
      kind: "pend",
      text: `In breach. Fires in ${leastAge(left)}.`,
      tip: `Fires after ${age(after)} of breach. In breach since ${age(after - left)}.`,
      share: after > 0 ? Math.min(1, Math.max(0, (after - left) / after)) : 1,
    };
  }
  return null;
}

/** "<k> of <n> series in breach" for an alert of 2 series or more that is `Firing` or `OK` (30a.7 rule 3), else null. */
export function seriesWords(item) {
  const key = stateOf(item);
  if (key !== "firing" && key !== "ok") return null;
  const s = item.status;
  if (!s.scheduled || !(s.series_total >= 2)) return null;
  return `${s.series_in_breach} of ${s.series_total} series in breach`;
}

// --- FE-204: the escalation line and the channel marks (25.16 rules 10 to 13, 30a.7 rules 5 and 6) --------------------------------------

/** The icon of each channel type (30a.21), the icon of a name that hune.hcl does not have, and the generic icon of a hidden channel. */
const TYPE_ICONS = Object.freeze({ telegram: "send", discord: "message", portal: "shield-check", webhook: "link", email: "mail" });
const TYPE_WORDS = Object.freeze({ telegram: "Telegram", discord: "Discord", portal: "Portal", webhook: "Webhook", email: "Email" });
export const UNKNOWN_ICON = "warning";
export const HIDDEN_ICON = "bell";

/** The word and the icon of a channel type (28.1, 30a.21). An unknown type has its own text and the generic icon. */
export function channelType(type) {
  return Object.hasOwn(TYPE_ICONS, type) ? { word: TYPE_WORDS[type], icon: TYPE_ICONS[type] } : { word: String(type ?? ""), icon: HIDDEN_ICON };
}

/** The open incident of the state word of a list item (25.16 rule 10), or null. */
export function wordIncident(item) {
  const key = stateOf(item);
  if (key !== "firing" && key !== "error") return null;
  return (item.status.incidents || []).find((inc) => inc.kind === key) || null;
}

/**
 * The escalation line of an incident (25.16 rules 10 to 13) and its tooltip, or null: an incident with one step, or before step 1 is due.
 * `notify` is the member `notify` of the alert, for the delays of the tooltip.
 */
export function escalationLine(incident, notify, now) {
  const esc = incident && incident.escalation;
  const steps = esc && Array.isArray(esc.steps) ? esc.steps : [];
  if (steps.length < 2) return null;
  let k = -1;
  steps.forEach((step, i) => {
    if (step.state === "sent" || step.state === "skipped") k = i;
  });
  if (k < 0) return null;
  const n = steps.length;
  const due = (i) => Date.parse(steps[i].due_at);
  let text = `Step ${k + 1} of ${n} ${steps[k].state === "skipped" ? "skipped (silenced)" : "sent"} ${age(now - due(k))} ago`;
  if (k + 1 < n) text += esc.stopped_by_silence === true ? `; a silence stops step ${k + 2}` : `; next in ${age(due(k + 1) - now)}`;
  text += ".";
  const tip = steps.map((step, i) => {
    const after = notify && notify[i] ? notify[i].after : "?";
    const names = (step.channels || []).map((c) => c.name).join(", ");
    const end = step.state === "later" ? "(not sent yet)" : step.state === "skipped" ? "(skipped: silenced)" : `(sent at ${utcText(due(i))})`;
    return `Step ${i + 1}, after ${after}: ${names} ${end}`;
  });
  return { text, tip: tip.join("\n") };
}

/**
 * The channel marks of an alert (30a.7 rule 6), in the order of the steps of `notify`. `known` is the set of the names of `GET /api/channels`
 * (the reader has `channel.notify` on each) with their type: `{ name: type }`. `incident` is the incident whose escalation the marks follow, or
 * null. Each mark is `{ name, step, kind, icon, later, tip }`: the kind is "type", "unknown" (not in hune.hcl) or "hidden" (no channel.notify).
 */
export function channelMarks(item, known, incident = null) {
  const unknown = new Set(item.unknown_channels || []);
  const steps = incident && incident.escalation && Array.isArray(incident.escalation.steps) ? incident.escalation.steps : null;
  const marks = [];
  (item.notify || []).forEach((step, i) => {
    const later = steps !== null && Boolean(steps[i]) && steps[i].state === "later";
    for (const name of step.channels || []) {
      const base = `${name}: step ${i + 1}, after ${step.after}`;
      if (unknown.has(name)) marks.push({ name, step: i + 1, kind: "unknown", icon: UNKNOWN_ICON, later: false, tip: `${base} (not in hune.hcl)` });
      else if (!Object.hasOwn(known, name)) marks.push({ name, step: i + 1, kind: "hidden", icon: HIDDEN_ICON, later, tip: `${name}: you have no channel.notify on it` });
      else marks.push({ name, step: i + 1, kind: "type", icon: channelType(known[name]).icon, later, tip: later ? `${base}, not sent yet` : base });
    }
  });
  return marks;
}

// --- FE-206: the filters and the address (30a.5, 30a.2) ----------------------------------------------------------------------------------

const STATE_VALUES = ["firing", "error", "ok", "disabled", "unknown"];
const FILTER_NAMES = Object.freeze({ q: "Text", state: "State", group: "Group", channel: "Channel" });
const NAME_RE = /^[a-z0-9][a-z0-9-]{0,39}$/;
const DIMS = ["state", "group", "channel"];

/** Folds the ASCII capital letters to lower case, as the search of 30.4 does (6.12). */
export function foldText(text) {
  return String(text ?? "").replace(/[A-Z]/g, (c) => c.toLowerCase());
}

/** An empty set of filters. */
export function noFilters() {
  return { q: "", state: [], group: [], channel: [] };
}

function hasValue(item, dim, value) {
  if (dim === "state") return stateOf(item) === value;
  if (dim === "group") return item.folder === value;
  return (item.notify || []).some((step) => (step.channels || []).includes(value));
}

/**
 * True when the item passes the filters (30a.5 rules 1 and 3): the search holds the text in the title or the uid, with the ASCII fold, the values
 * of one selector add (OR), and the selectors narrow (AND). `skip` names a filter to leave out ("q", "state", "group" or "channel").
 */
export function matches(item, filters, skip = null) {
  if (skip !== "q" && filters.q) {
    const q = foldText(filters.q);
    if (!foldText(item.title).includes(q) && !foldText(item.uid).includes(q)) return false;
  }
  for (const dim of DIMS) {
    if (dim === skip || !filters[dim].length) continue;
    if (!filters[dim].some((value) => hasValue(item, dim, value))) return false;
  }
  return true;
}

/**
 * The values of one selector (30a.5 rules 3 and 4), each `{ value, label, count, off, checked }`. `count` is the count of the alerts that have the
 * value under the other filters, and null for `OK`. `off` is true for a count of 0. State: Firing, Error, OK, Disabled, and Unknown while an item
 * has no status. Group: the folders that hold an item, in the order of `folders`. Channel: the names of the steps of `notify`, in byte order.
 */
export function filterValues(dim, items, folders, filters) {
  const others = items.filter((item) => matches(item, filters, dim));
  const count = (value) => others.filter((item) => hasValue(item, dim, value)).length;
  let values;
  if (dim === "state") {
    values = STATE_VALUES.filter((v) => v !== "unknown" || items.some((item) => stateOf(item) === "unknown")).map((v) => ({ value: v, label: STATE_WORDS[v] }));
  } else if (dim === "group") {
    const used = new Set(items.map((item) => item.folder));
    values = folders.filter((f) => used.has(f.id)).map((f) => ({ value: f.id, label: f.title }));
  } else {
    const names = new Set();
    for (const item of items) for (const step of item.notify || []) for (const name of step.channels || []) names.add(name);
    values = [...names].sort(byteOrder).map((name) => ({ value: name, label: name }));
  }
  for (const chosen of filters[dim]) if (!values.some((v) => v.value === chosen)) values.push({ value: chosen, label: chosen });
  return values.map((v) => {
    const n = dim === "state" && v.value === "ok" ? null : count(v.value);
    return { ...v, count: n, off: n === 0, checked: filters[dim].includes(v.value) };
  });
}

/** The text of a selector (30a.21): its name with no value, the label of one value, or "<Name>: <n>". */
export function selectorText(dim, filters, labels = {}) {
  const chosen = filters[dim];
  if (!chosen.length) return FILTER_NAMES[dim];
  if (chosen.length === 1) return dim === "state" ? STATE_WORDS[chosen[0]] || chosen[0] : labels[chosen[0]] || chosen[0];
  return `${FILTER_NAMES[dim]}: ${chosen.length}`;
}

/** The chips of the filters that apply: `{ dim, value, text }` with the text "Text = <v>", "State = <v>", "Group = <v>" or "Channel = <v>". */
export function filterChips(filters, labels = {}) {
  const chips = [];
  if (filters.q) chips.push({ dim: "q", value: filters.q, text: `Text = ${filters.q}` });
  for (const dim of DIMS) {
    for (const value of filters[dim]) {
      const label = dim === "state" ? STATE_WORDS[value] || value : labels[value] || value;
      chips.push({ dim, value, text: `${FILTER_NAMES[dim]} = ${label}` });
    }
  }
  return chips;
}

/** The filters without one chip. */
export function withoutChip(filters, chip) {
  const next = { q: filters.q, state: [...filters.state], group: [...filters.group], channel: [...filters.channel] };
  if (chip.dim === "q") next.q = "";
  else next[chip.dim] = next[chip.dim].filter((v) => v !== chip.value);
  return next;
}

/**
 * The total of the filter row (30a.21): "<n> alerts", "<k> of <n> alerts", "No alert yet." or "No alert is visible to you." (mode `authzen`).
 */
export function totalText(items, filters, mode) {
  const n = items.length;
  if (n === 0) return mode === "authzen" ? "No alert is visible to you." : "No alert yet.";
  const chips = filterChips(filters);
  if (!chips.length) return `${n} alert${n === 1 ? "" : "s"}`;
  return `${items.filter((item) => matches(item, filters)).length} of ${n} alerts`;
}

/**
 * The empty state of the filters (30a.5 rule 6, 30a.21): `{ title, hint, chip }`. The hint names the filter whose removal gives the fewest matches
 * (one at least); a tie keeps the first chip. With no such filter, `hint` and `chip` are null.
 */
export function emptyHint(items, filters, labels = {}) {
  const chips = filterChips(filters, labels);
  const title = chips.length === 1 ? "No alert matches this filter" : `No alert matches these ${chips.length} filters`;
  let best = null;
  for (const chip of chips) {
    const found = items.filter((item) => matches(item, withoutChip(filters, chip)));
    if (found.length > 0 && (best === null || found.length < best.found.length)) best = { chip, found };
  }
  if (!best) return { title, hint: null, chip: null };
  const hint = best.found.length === 1
    ? `Without ${best.chip.text}, 1 alert matches: ${best.found[0].title}, which is ${stateWord(best.found[0])}.`
    : `Without ${best.chip.text}, ${best.found.length} alerts match.`;
  return { title, hint, chip: best.chip };
}

/** The default period and refresh of the alert pages (30a.2). */
export const DEFAULT_VIEW = Object.freeze({ from: "now-24h", to: "now", refresh: "off" });

/**
 * Reads the query of the address (30a.2): `{ from, to, refresh, q, state, group, channel, open }`. A name that the table of 30a.2 does not list is
 * ignored (rule 5), and so is a value that its rule refuses. A name that repeats a value keeps it one time.
 */
export function parseView(search) {
  const params = new URLSearchParams(search);
  const one = (name) => (params.has(name) ? params.get(name) : null);
  const view = { ...DEFAULT_VIEW, ...noFilters(), open: null };
  if (one("from")) view.from = one("from");
  if (one("to")) view.to = one("to");
  if (one("refresh")) view.refresh = one("refresh");
  const q = one("q");
  if (q !== null && q !== "" && new TextEncoder().encode(q).length <= 100) view.q = q;
  const add = (dim, ok) => {
    for (const value of params.getAll(dim)) if (ok(value) && !view[dim].includes(value)) view[dim].push(value);
  };
  add("state", (v) => STATE_VALUES.includes(v));
  add("group", (v) => NAME_RE.test(v));
  add("channel", (v) => NAME_RE.test(v));
  const open = one("open");
  if (open !== null && (open === "all" || NAME_RE.test(open))) view.open = open;
  return view;
}

/**
 * The query of the address for a view (30a.2 rule 1): the names in the order of the table, one name for each value. The defaults and `open` are
 * not written: the page reads `open` and never writes it.
 */
export function viewSearch(view) {
  const params = new URLSearchParams();
  if (view.from && view.from !== DEFAULT_VIEW.from) params.append("from", view.from);
  if (view.to && view.to !== DEFAULT_VIEW.to) params.append("to", view.to);
  if (view.refresh && view.refresh !== DEFAULT_VIEW.refresh) params.append("refresh", view.refresh);
  if (view.q) params.append("q", view.q);
  for (const dim of DIMS) for (const value of view[dim] || []) params.append(dim, value);
  const text = params.toString();
  return text ? `?${text}` : "";
}

/**
 * Reads the hash of the address (30a.2): `{ view, uid, tab, folder, channel }`. The view is "list", "alert", "new", "channels" or "channel". A
 * hash that the table does not list gives the list.
 */
export function parseHash(hash) {
  const text = String(hash || "").replace(/^#/, "");
  const params = new URLSearchParams(text);
  const keys = [...params.keys()];
  const value = (name) => params.get(name);
  if (keys[0] === "alert" && NAME_RE.test(value("alert"))) return { view: "alert", uid: value("alert"), tab: value("tab") === "history" ? "history" : "builder", folder: null, channel: null };
  if (keys[0] === "new") {
    const folder = value("new");
    return { view: "new", uid: null, tab: "builder", folder: folder && NAME_RE.test(folder) ? folder : null, channel: null };
  }
  if (keys[0] === "channels") return { view: "channels", uid: null, tab: null, folder: null, channel: null };
  if (keys[0] === "channel" && NAME_RE.test(value("channel"))) return { view: "channel", uid: null, tab: null, folder: null, channel: value("channel") };
  return { view: "list", uid: null, tab: null, folder: null, channel: null };
}

// --- FE-207: a group card, its chart and the strips (30a.6, 30a.8) -----------------------------------------------------------------------

/** True when the alert has an active silence now (30.4 `silenced`). */
export function isSilenced(item) {
  return Boolean(item.status && Array.isArray(item.status.silenced) && item.status.silenced.length);
}

// The words of the cell of a group, from the highest to the lowest (30a.6 rule 1): the first word that an alert of the group has wins.
const HEAD_RANK = ["Crit", "Fire", "Err", "Warn", "Info", "Off", "Unk", "OK"];
const HEAD_TIP = { Crit: "critical", Fire: "firing", Err: "in error", Warn: "warning", Info: "info", Off: "disabled", Unk: "unknown", OK: "OK" };

/**
 * The cell of a group (30a.6 rule 1): `{ key, n, word, tone, tip }`, or null for a group with no alert. `word` is the badge word (30a.7 rule 1) of the
 * highest rank that an alert of the group has: Crit, Fire, Err, Warn, Info, Off, Unk, then OK. `n` counts the alerts with this word, with no total.
 * `tip` counts all the words, as "2 critical, 3 warning, 4 OK".
 */
export function groupHead(items) {
  const counts = new Map();
  let first = null;
  for (const item of items) {
    const b = stateBadge(item);
    counts.set(b.word, (counts.get(b.word) || 0) + 1);
    if (!first || HEAD_RANK.indexOf(b.word) < HEAD_RANK.indexOf(first.word)) first = b;
  }
  if (!first) return null;
  const tip = HEAD_RANK.filter((w) => counts.has(w)).map((w) => `${counts.get(w)} ${HEAD_TIP[w]}`).join(", ");
  return { key: first.key, n: counts.get(first.word), word: first.word, tone: first.tone, tip };
}

/** The lowest level (level 1) of an alert with one value `above` or `below`, or null (30a.6). */
function ratioLevel(item) {
  const first = Array.isArray(item.steps) && item.steps.length ? item.steps[0] : null;
  return first && (first.is === "above" || first.is === "below") && Array.isArray(first.values) && first.values.length === 1 ? first : null;
}

/** The kind of the merged chart of a group (30a.6): "ratio" when the lowest level of each alert has one value `above` or `below`, else "count". */
export function groupChartKind(items) {
  return items.length > 0 && items.every((item) => ratioLevel(item) !== null) ? "ratio" : "count";
}

/** The ratio of a point in the chart "relative to limit" (30a.6): value / limit for `above`, limit / max(value, limit / 4) for `below`. */
export function ratio(is, limit, value) {
  if (is === "below") return limit / Math.max(value, limit / 4);
  return value / limit;
}

/**
 * The series of the merged chart of a group (30a.6), from the answer of `GET /api/alert-values` and the list items by uid. The result is
 * `{ kind, series }`: for "ratio", one series for each alert `{ uid, points: [[at_ms, ratio]] }`; for "count", one series "count" whose points are
 * `[bucket start, count]`: the count of the alerts with a span `firing` or `error` in the bucket.
 */
export function groupSeries(answer, itemsByUid, kind) {
  const alerts = Array.isArray(answer.alerts) ? answer.alerts : [];
  if (kind === "ratio") {
    return {
      kind,
      series: alerts.map((a) => {
        const level = ratioLevel(itemsByUid[a.uid] || {});
        const points = level ? (a.points || []).map(([at, v]) => [at, ratio(level.is, level.values[0], v)]) : [];
        return { uid: a.uid, points };
      }),
    };
  }
  const n = Math.max(1, Math.ceil((answer.to_ms - answer.from_ms) / answer.bucket_ms));
  const points = [];
  for (let i = 0; i < n; i++) {
    const a = answer.from_ms + i * answer.bucket_ms;
    const b = Math.min(answer.to_ms, a + answer.bucket_ms);
    const count = alerts.filter((x) => (x.spans || []).some((s) => (s.kind === "firing" || s.kind === "error") && s.from_ms < b && (s.to_ms === null || s.to_ms > a))).length;
    points.push([a, count]);
  }
  return { kind, series: [{ uid: "count", points }] };
}

/**
 * The distance above which two values of one alert are not joined in the chart of a group (30a.6 rule 4): 2.5 intervals of the alert, and at least
 * 2 buckets. The server keeps one value for each bucket, the worst one, so two neighbour values can be almost 2 buckets apart when no run is missing.
 * `every` is the interval in ms (null when it is not known).
 */
export function joinGapMs(every, bucketMs) {
  const bucket = Number.isFinite(bucketMs) && bucketMs > 0 ? bucketMs : 0;
  return Math.max(Number.isFinite(every) && every > 0 ? 2.5 * every : 0, 2 * bucket);
}

/**
 * The lines of the chart of a group (30a.6 rule 4). `series` is `[{ name, gapMs, points: [[at_ms, value]] }]`, `range` is `{ from, to }`. For each
 * series the result has `line` and `dots`. Two neighbours that are `gapMs` apart or less make one straight segment: `line` holds the values of the
 * series and, at the time of each value of another series that falls inside a segment, the value on the straight line (so the engine draws a segment
 * with no change of its shape). Outside the segments `line` has no value. `dots` holds the two ends of each segment of 2 values or more, and the one
 * value of a segment of 1 value. The first end stays free when the series starts within `gapMs` of the start of the range, and the last end when the
 * series ends within `gapMs` of the end of the range: the line runs to the edge there.
 */
export function joinedLines(series, range) {
  const times = [...new Set(series.flatMap((s) => s.points.map((p) => p[0])))].sort((a, b) => a - b);
  return series.map((s) => {
    const points = [...s.points].sort((a, b) => a[0] - b[0]);
    const segments = [];
    for (const p of points) {
      const last = segments.length ? segments[segments.length - 1] : null;
      if (last && p[0] - last[last.length - 1][0] <= s.gapMs) last.push(p);
      else segments.push([p]);
    }
    const line = [];
    const dots = [];
    segments.forEach((seg, i) => {
      const first = seg[0];
      const end = seg[seg.length - 1];
      if (seg.length === 1) {
        line.push(first);
        dots.push(first);
        return;
      }
      let j = 0;
      for (const at of times) {
        if (at < first[0] || at > end[0]) continue;
        while (j < seg.length - 2 && seg[j + 1][0] <= at) j += 1;
        const [a, b] = [seg[j], seg[j + 1]];
        const v = at === a[0] ? a[1] : at === b[0] ? b[1] : a[1] + ((b[1] - a[1]) * (at - a[0])) / (b[0] - a[0]);
        line.push([at, v]);
      }
      if (!(i === 0 && first[0] - range.from <= s.gapMs)) dots.push(first);
      if (!(i === segments.length - 1 && range.to - end[0] <= s.gapMs)) dots.push(end);
    });
    return { name: s.name, line, dots };
  });
}

/** The priority of the kinds of the strip: a kind with a lower rank hides a kind with a higher rank. */
// Disabled hides No run yet: a disabled alert of a read-only instance has both spans over the period, and its strip is one Disabled segment (B775).
const STRIP_RANK = { disabled: 0, no_run: 1, silenced: 2, error: 3, firing: 4, ok: 5 };

/**
 * The segments of a state strip (30a.8) over the range `from` to `to`, from the spans of 30.14. Each segment is `{ kind, from, to }` with the kind
 * `ok`, `firing`, `error`, `silenced`, `disabled` or `no_run`. Where spans overlap, the kind of the first rank wins: no run, disabled,
 * silenced, error, firing. The rest of the range is `ok`. Two neighbours of one kind make one segment.
 */
export function stripSegments(spans, from, to) {
  const edges = new Set([from, to]);
  const list = (spans || []).filter((s) => Object.hasOwn(STRIP_RANK, s.kind)).map((s) => ({ kind: s.kind, a: Math.max(from, s.from_ms), b: Math.min(to, s.to_ms === null ? to : s.to_ms) })).filter((s) => s.b > s.a);
  for (const s of list) {
    edges.add(s.a);
    edges.add(s.b);
  }
  const cuts = [...edges].sort((x, y) => x - y);
  const out = [];
  for (let i = 0; i + 1 < cuts.length; i++) {
    const a = cuts[i];
    const b = cuts[i + 1];
    let kind = "ok";
    for (const s of list) if (s.a <= a && s.b >= b && STRIP_RANK[s.kind] < STRIP_RANK[kind]) kind = s.kind;
    const last = out[out.length - 1];
    if (last && last.kind === kind) last.to = b;
    else out.push({ kind, from: a, to: b });
  }
  return out;
}

// --- FE-208: the series of a chart, the facts and the lane of the runs (30a.7, 30a.8) ----------------------------------------------------

/** The most series that a chart of an alert draws (30a.7 rule 9). */
export const MAX_DRAWN = 5;

/** The distance of a value past level 1 of the condition (24.9 rule 8). */
export function distance(v, step) {
  const x = step.values;
  if (step.is === "above") return v - x[0];
  if (step.is === "below") return x[0] - v;
  if (step.is === "within") return Math.min(v - x[0], x[1] - v);
  return Math.max(x[0] - v, v - x[1]);
}

/** The word of the worst value of a card (30a.7 rule 7, 30a.21): "now" for one series, else "highest", "lowest" or "worst". */
export function worstWord(item) {
  const s = item.status;
  if (s && s.series_total <= 1) return "now";
  const first = Array.isArray(item.steps) && item.steps[0] ? item.steps[0] : null;
  if (first && first.is === "above") return "highest";
  if (first && first.is === "below") return "lowest";
  return "worst";
}

/** The text of a value with the unit of the alert (9.15), or "-" for no value. */
export function valueText(v, unit) {
  if (v === null || v === undefined) return "-";
  return joinParts(formatNumber(v, unit || "none"));
}

/** The words of the levels (30a.21): "<severity> <op> <v>, ..." with "above", "below", "within <a> and <b>" and "outside <a> and <b>". */
export function levelWords(steps, unit) {
  return (steps || []).map((step) => {
    const [a, b] = (step.values || []).map((v) => valueText(v, unit));
    const op = step.is === "within" || step.is === "outside" ? `${step.is} ${a} and ${b}` : `${step.is} ${a}`;
    return `${step.severity} ${op}`;
  }).join(", ");
}

/**
 * The series that a chart of an alert draws (30a.7 rule 9): the series of the answer of the values route, in its order, at most MAX_DRAWN. A
 * series whose newest point has a level is in breach and has a line of 2 px. The result is `{ series: [{ key, width }], more }`, `more` the count
 * of the series that are not drawn.
 */
export function drawnSeries(answer) {
  const list = Array.isArray(answer.series) ? answer.series : [];
  const drawn = list.slice(0, MAX_DRAWN).map((s) => {
    const points = s.points || [];
    const newest = points.length ? points[points.length - 1] : null;
    return { key: s.key, width: newest && newest[2] !== null ? 2 : 1 };
  });
  return { series: drawn, more: (answer.more || 0) + Math.max(0, list.length - MAX_DRAWN) };
}

/** The text of a series key (30a.21): the key `""` shows "(no labels)". */
export function keyText(key) {
  return key === "" ? "(no labels)" : key;
}

/** The mark "+<n> series" and its tooltip (30a.7 rule 9, 30a.21), or null for no series left out. */
export function moreSeries(more) {
  return more > 0 ? { text: `+${more} series`, tip: `Not drawn: ${more} more series of the period` } : null;
}

/** The worst of the series `[{ key, value }]` for the level 1 of the condition (24.9 rule 8), or null. A tie keeps the first key in byte order. */
export function worstSeries(list, step) {
  let best = null;
  for (const s of list || []) {
    if (!Number.isFinite(s.value)) continue;
    const d = distance(s.value, step);
    if (best === null || d > best.d || (d === best.d && byteOrder(s.key, best.s.key) < 0)) best = { s, d };
  }
  return best ? best.s : null;
}

/**
 * The bars of the lane of the runs (30a.8): the buckets of the runs route on a plot of `width` px. A bucket gives a bar; when the bars would be
 * narrower than 3 px, one bar holds the runs of each slice of 3 px and shows the longest. Each bar is `{ x, w, from, to, count, max_ms,
 * median_ms, failed, failed_code, slow, last }`, with x and w in px. `last` marks the bar of the newest run.
 */
export function laneBars(answer, width) {
  const buckets = Array.isArray(answer.buckets) ? answer.buckets : [];
  const span = answer.to_ms - answer.from_ms;
  if (!buckets.length || !(span > 0) || !(width > 0)) return [];
  const pxOf = (ms) => ((ms - answer.from_ms) / span) * width;
  const bucketPx = (answer.bucket_ms / span) * width;
  const slice = bucketPx >= 3 ? bucketPx : 3;
  const groups = new Map();
  for (const b of buckets) {
    const at = Math.floor(pxOf(b.start_ms) / slice);
    if (!groups.has(at)) groups.set(at, []);
    groups.get(at).push(b);
  }
  const newest = Math.max(...buckets.map((b) => b.last_ms));
  // A slice of 3 px holds a bar of 2 px and a gap of 1 px. A wider bucket keeps a gap of 1 px from 4 px.
  const w = bucketPx < 3 ? 2 : bucketPx >= 4 ? bucketPx - 1 : bucketPx;
  return [...groups.entries()].sort((a, b) => a[0] - b[0]).map(([at, list]) => {
    const count = list.reduce((n, b) => n + b.count, 0);
    const longest = list.reduce((m, b) => (b.max_ms > m.max_ms ? b : m), list[0]);
    const failedRows = list.filter((b) => b.failed > 0);
    return {
      x: Math.round(at * slice * 100) / 100,
      w: Math.round(w * 100) / 100,
      from: Math.min(...list.map((b) => b.first_ms)),
      to: Math.max(...list.map((b) => b.last_ms)),
      count,
      max_ms: longest.max_ms,
      median_ms: list.length === 1 ? list[0].median_ms : longest.median_ms,
      failed: list.reduce((n, b) => n + b.failed, 0),
      failed_code: failedRows.length ? failedRows[failedRows.length - 1].failed_code : null,
      slow: list.reduce((n, b) => n + b.slow, 0),
      last: list.some((b) => b.last_ms === newest),
    };
  });
}

// --- FE-209: the places of the problems, the Required words, F8, the lines of a card and the tooltip of Save (30a.13, 30a.15) -----------------

const isObject = (v) => v !== null && typeof v === "object" && !Array.isArray(v);
const arr = (v) => (Array.isArray(v) ? v : []);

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

// --- FE-203: the destination of a Discord channel (30a.18) -------------------------------------------------------------------------------

const NOT_SET = "Nothing is sent until a channel is chosen.";
const CHOOSE_FIRST = "Choose a channel first";

/** The server and the channel of the label of a choice, `<server> › #<channel>` (26.3a), or null. A channel name has no space, so the last " › #" splits it. */
export function splitTarget(label) {
  const at = typeof label === "string" ? label.lastIndexOf(" › #") : -1;
  return at < 0 ? null : { guild: label.slice(0, at), channel: label.slice(at + 4) };
}

/** The channel of an id in the list of the targets (30.17), as `{ id, guild, channel }`, or null. */
export function findTarget(guilds, id) {
  for (const g of guilds || []) for (const c of g.channels || []) if (c.id === id) return { id, guild: g.name, channel: c.name };
  return null;
}

/** The targets whose channel name holds the text (no case; a first "#" does not count). A server with no channel left is absent. */
export function filterTargets(guilds, text) {
  const q = String(text ?? "").trim().replace(/^#/, "").toLowerCase();
  if (!q) return guilds || [];
  return (guilds || []).map((g) => ({ ...g, channels: (g.channels || []).filter((c) => c.name.toLowerCase().includes(q)) })).filter((g) => g.channels.length);
}

/** The sentence for a failed route of the targets or of the choice (30.17, 30.19). `error` has `code` and `extra` (`status`, `reason`, `retry_after`). */
export function destinationError(error) {
  const code = error && error.code;
  const extra = (error && error.extra) || {};
  if (code === "channel_failed") {
    if (extra.status === 401) return "Discord refused the bot token (401)";
    if (extra.status === 403) return "Discord refused the access of the bot (403)";
    if (extra.reason === "too_large") return "The Discord server list is too large to read";
    if (extra.reason === "timeout") return "Discord did not answer in time";
    if (Number.isFinite(extra.status)) return `Discord answered with status ${extra.status}`;
    return `Hune cannot reach Discord${extra.reason ? ` (${extra.reason})` : ""}`;
  }
  if (code === "server_busy") return `Discord asks Hune to wait. Try again in ${extra.retry_after || 1} s`;
  if (code === "alerting_unavailable") return "The state database does not answer. Try again later";
  if (code === "forbidden") return "You cannot change this channel";
  if (code === "target_fixed") return "The configuration file now sets this channel";
  if (code === "bad_target") return "The bot cannot send to this channel. Reload the list, then choose again";
  return `The request failed: ${code || "network_error"}`;
}

/**
 * What the Destination of a Discord channel shows (30a.18): the state line, the selector, the notes, the buttons and the reason that "Send a test" is off.
 * `destination` is the member of `GET /api/channels` (30.17). `targets` is `{ status: "idle" | "loading" | "ok" | "error", guilds?, error? }`. `draft` is
 * the id that the reader picked and did not save, or null. `stateDown` is true while the alert state database does not answer (30a.19).
 */
export function destinationView({ destination: d, targets = { status: "idle" }, draft = null, stateDown = false }) {
  if (d.kind !== "bot") return { mode: "webhook", head: "Discord webhook", badge: { tone: "ok", word: "Ready" }, line: "Messages go to the webhook.", why: null };
  const place = (s) => (s.guild === null ? s.channel : `${s.guild}, #${s.channel}`);
  const saved = d.source === "state" ? { id: d.id, ...(splitTarget(d.label) || { guild: null, channel: String(d.label ?? d.id) }) } : null;
  const when = Date.parse(d.changed_at);
  const view = {
    mode: "edit", head: "Discord bot", why: saved ? null : CHOOSE_FIRST, selector: { choice: null, off: false, lock: false, invalid: false }, selectedId: saved ? saved.id : null,
    badge: saved ? { tone: "ok", word: "Ready" } : { tone: null, word: "Not set" }, line: saved ? `Messages go to ${place(saved)}.` : NOT_SET,
    fixedId: null, readOnly: false, callout: null, retry: null, dirty: false, note: null,
    changed: d.changed_by ? `Changed by ${d.changed_by}${Number.isFinite(when) ? `, ${utcText(when, "ymdhm")} UTC` : ""}` : null,
  };
  const sel = view.selector;
  const choice = saved ? { guild: saved.guild, channel: saved.channel, plain: saved.guild === null } : null;
  if (d.source === "config") {
    return { ...view, mode: "config", why: null, badge: { tone: "ok", word: "Ready" }, line: "Messages go to the channel set by the configuration file.", fixedId: d.id, changed: null,
      selector: { ...sel, off: true, lock: true, choice: { text: "Set by the configuration file" } } };
  }
  if (!d.writable) {
    if (stateDown && !saved) return { ...view, mode: "unknown", why: null, badge: { tone: "unknown", word: "Unknown" }, line: "Unknown: the alert state database does not answer.", selector: { ...sel, off: true, choice: { placeholder: "Unknown" } } };
    return { ...view, mode: "readonly", readOnly: true, selector: { ...sel, off: true, lock: true, choice: choice || { placeholder: "No channel chosen" } } };
  }
  if (targets.status === "idle" || targets.status === "loading") return { ...view, mode: "loading", selector: { ...sel, off: true, choice: choice || { placeholder: "Loading the channels…" } } };
  if (targets.status === "error") {
    const refused = targets.error && targets.error.code === "channel_failed";
    const failed = { ...view, mode: "failed", retry: "Retry", callout: { level: refused ? "error" : "warning", text: destinationError(targets.error) }, selector: { ...sel, off: true, choice: { placeholder: "Cannot load the list" } } };
    return refused ? { ...failed, badge: { tone: "error", word: "Error" }, line: "Hune cannot read the Discord server list.", why: "Fix the destination first" } : failed;
  }
  const guilds = targets.guilds || [];
  const gone = saved !== null && !findTarget(guilds, saved.id);
  if (gone) Object.assign(view, { badge: { tone: "error", word: "Error" }, line: "Sends to this channel fail." });
  if (!guilds.length) {
    return { ...view, mode: "empty", retry: "Reload the list", callout: { level: "warning", text: "The bot is in no server. Invite it, then reload the list." }, selector: { ...sel, off: true, choice: { placeholder: "No server" } } };
  }
  const pick = draft !== null ? findTarget(guilds, draft) : null;
  const dirty = pick !== null && pick.id !== (saved ? saved.id : null);
  view.dirty = dirty;
  if (dirty) {
    view.selectedId = pick.id;
    view.why = "Save or discard the change first";
    view.note = gone ? "Not saved. Sends to the old channel still fail." : saved ? `Not saved. Hune still sends to #${saved.channel}.` : "Not saved. Nothing is sent until you save.";
  }
  if (gone) view.callout = { level: "error", text: "The chosen channel is gone or the bot lost access. Choose another channel." };
  view.selector = { ...sel, invalid: gone && !dirty, choice: dirty ? pick : gone ? { placeholder: "Choose another channel" } : choice || { placeholder: "Choose a channel" } };
  return view;
}

// --- shared -----------------------------------------------------------------------------------------------------------------------------

/** The byte order of two texts (the order of the channels and of the series keys). */
function byteOrder(a, b) {
  const x = new TextEncoder().encode(a);
  const y = new TextEncoder().encode(b);
  for (let i = 0; i < Math.min(x.length, y.length); i++) if (x[i] !== y[i]) return x[i] - y[i];
  return x.length - y.length;
}
