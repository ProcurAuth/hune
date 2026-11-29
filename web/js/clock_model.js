// The model of the clock panel (9.19k, 4.33i). Pure module: no DOM access.
// It holds the grammar of the patterns, the text of each token, the grammar of the target, the zone of a clock, the counts, the lines of
// one draw and the automatic size. The panel module gives it the time of a tick and a function that builds the zone clock of a zone.

import { isKnownZone, zoneName } from "./time.js";
import { formatNumber, joinParts } from "./units.js";

export const MAX_PATTERN_BYTES = 64;
export const MAX_TEXT_CHARS = 256;
export const MAX_TARGET_BYTES = 128;
// The longest name of a zone, in code units (4.6, rule 6).
export const MAX_ZONE_UNITS = 64;
export const MAX_SIZE = 200;
export const FIRST_YEAR = 1970;
export const LAST_YEAR = 2099;
// The fixed sizes of the lines (9.19k, section 4).
export const DATE_SIZE = 20;
export const FIXED_SIZE = 12;
export const MIN_AUTO = 12;
// The line heights: 1.2 times the size, and 1.4 times for the zone line.
export const LINE_HEIGHT = 1.2;
export const ZONE_LINE_HEIGHT = 1.4;

const MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const WEEKDAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
// The 21 tokens, longest first (4.33i, rule 3).
export const TOKENS = ["YYYY", "MMMM", "dddd", "YY", "MMM", "ddd", "MM", "Do", "DD", "HH", "hh", "mm", "ss", "M", "D", "H", "h", "m", "s", "A", "a"];

const utf8 = new TextEncoder();
const pad = (n, w = 2) => String(n).padStart(w, "0");
const isControl = (c) => c <= "\u001f" || c === "\u007f";
const isAsciiLetter = (c) => (c >= "a" && c <= "z") || (c >= "A" && c <= "Z");

/** The English ordinal of a day of the month: 1st, 2nd, 3rd, 4th, 11th, 12th, 13th, 21st. */
export function ordinal(n) {
  if (n % 100 >= 11 && n % 100 <= 13) return `${n}th`;
  return `${n}${["th", "st", "nd", "rd"][n % 10 < 4 ? n % 10 : 0]}`;
}

/** The weekday (0 = Sunday) of a date of the Gregorian calendar. */
export function weekday(y, mo, d) {
  return new Date(Date.UTC(y, mo - 1, d)).getUTCDay();
}

/** The text of one token for the wall clock `p` = {y, mo, d, h, mi, s}. */
function tokenText(token, p) {
  const h12 = p.h % 12 === 0 ? 12 : p.h % 12;
  switch (token) {
    case "YYYY": return pad(p.y, 4);
    case "YY": return pad(p.y % 100);
    case "MMMM": return MONTHS[p.mo - 1];
    case "MMM": return MONTHS[p.mo - 1].slice(0, 3);
    case "MM": return pad(p.mo);
    case "M": return String(p.mo);
    case "Do": return ordinal(p.d);
    case "DD": return pad(p.d);
    case "D": return String(p.d);
    case "dddd": return WEEKDAYS[weekday(p.y, p.mo, p.d)];
    case "ddd": return WEEKDAYS[weekday(p.y, p.mo, p.d)].slice(0, 3);
    case "HH": return pad(p.h);
    case "H": return String(p.h);
    case "hh": return pad(h12);
    case "h": return String(h12);
    case "mm": return pad(p.mi);
    case "m": return String(p.mi);
    case "ss": return pad(p.s);
    case "s": return String(p.s);
    case "A": return p.h < 12 ? "AM" : "PM";
    default: return p.h < 12 ? "am" : "pm";
  }
}

// Reads a pattern from left to right: a list of {token} and {literal} parts, or the first fault {fault, at, char} (at in characters).
function scan(pattern) {
  const cs = Array.from(pattern);
  const parts = [];
  let i = 0;
  while (i < cs.length) {
    const c = cs[i];
    if (isControl(c)) return { fault: "control", at: i, char: c };
    if (c === "[") {
      let j = i + 1;
      while (j < cs.length && cs[j] !== "]") j++;
      if (j >= cs.length) return { fault: "unclosed", at: i, char: c };
      if (j === i + 1) return { fault: "empty_bracket", at: i, char: c };
      for (let k = i + 1; k < j; k++) if (isControl(cs[k])) return { fault: "control", at: k, char: cs[k] };
      parts.push({ literal: cs.slice(i + 1, j).join("") });
      i = j + 1;
      continue;
    }
    if (c === "]") return { fault: "lone_close", at: i, char: c };
    const token = TOKENS.find((t) => t.length <= cs.length - i && cs.slice(i, i + t.length).join("") === t);
    if (token) {
      parts.push({ token });
      i += token.length;
      continue;
    }
    if (isAsciiLetter(c)) return { fault: "letter", at: i, char: c };
    parts.push({ literal: c });
    i++;
  }
  return { parts };
}

/** The verdict of a pattern (4.33i, rule 3): `{ok: true}` or `{ok: false, fault, at, char}`. The faults of the length are `out_of_range` and `too_large`. */
export function checkPattern(pattern) {
  if (typeof pattern !== "string") return { ok: false, fault: "wrong_type", at: 0, char: "" };
  const bytes = utf8.encode(pattern).length;
  if (bytes === 0) return { ok: false, fault: "out_of_range", at: 0, char: "" };
  if (bytes > MAX_PATTERN_BYTES) return { ok: false, fault: "too_large", at: 0, char: "" };
  const s = scan(pattern);
  return s.fault ? { ok: false, fault: s.fault, at: s.at, char: s.char } : { ok: true };
}

// The parsed patterns, by text. A document holds a few patterns, so the table stays small; it is cleared at 64 entries.
const PARSED = new Map();
function parsed(pattern) {
  let p = PARSED.get(pattern);
  if (!p) {
    p = scan(pattern).parts || [];
    if (PARSED.size >= 64) PARSED.clear();
    PARSED.set(pattern, p);
  }
  return p;
}

/** The text of a valid pattern for the wall clock `p` = {y, mo, d, h, mi, s}. A pattern that is not valid gives the empty text. */
export function formatPattern(pattern, p) {
  let out = "";
  for (const part of parsed(pattern)) out += part.token ? tokenText(part.token, p) : part.literal;
  return out;
}

const leap = (y) => (y % 4 === 0 && y % 100 !== 0) || y % 400 === 0;
const DAYS_IN = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

/** The wall clock {y, mo, d, h, mi, s} of a target (4.33i, rule 5), or null. */
export function parseTarget(text) {
  if (typeof text !== "string" || text.length !== 19 || !/^\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}$/.test(text)) return null;
  const y = Number(text.slice(0, 4));
  const mo = Number(text.slice(5, 7));
  const d = Number(text.slice(8, 10));
  const h = Number(text.slice(11, 13));
  const mi = Number(text.slice(14, 16));
  const s = Number(text.slice(17, 19));
  const days = mo === 2 && leap(y) ? 29 : DAYS_IN[mo - 1];
  if (y < FIRST_YEAR || y > LAST_YEAR || mo < 1 || mo > 12 || d < 1 || d > days || h > 23 || mi > 59 || s > 59) return null;
  return { y, mo, d, h, mi, s };
}

/** True for `$name` and `${name}` with a name of 1 to 64 letters, digits and `_`. */
export function isWholePlaceholder(text) {
  return typeof text === "string" && /^(?:\$[A-Za-z0-9_]{1,64}|\$\{[A-Za-z0-9_]{1,64}\})$/.test(text);
}

/**
 * The zone of a clock (4.33i rule 4, 9.19k section 2). `value` is the member `timezone`, `expand(text)` replaces a placeholder, and `pageZone`
 * is the zone of the page. The result is `{zone}` (`browser`, `utc` or an IANA name) or `{error}` with the text of the message.
 */
export function resolveZone(value, expand, pageZone) {
  let name = value;
  if (isWholePlaceholder(value)) {
    const out = expand(value);
    if (typeof out !== "string") return { error: unknownZone("") };
    name = out;
  }
  // A name above the cap is refused before any work: the check of the zone and the message use no more than the cap.
  if (name.length > MAX_ZONE_UNITS) return { error: unknownZone(name) };
  if (name === "dashboard") return { zone: pageZone || "browser" };
  if (name === "browser" || name === "utc") return { zone: name };
  if (known(name)) return { zone: name };
  return { error: unknownZone(name) };
}

// `isKnownZone` builds an `Intl` formatter, so the verdict of a name is kept: the table has 64 names at most.
const KNOWN = new Map();
function known(name) {
  let ok = KNOWN.get(name);
  if (ok === undefined) {
    ok = isKnownZone(name);
    if (KNOWN.size >= 64) KNOWN.clear();
    KNOWN.set(name, ok);
  }
  return ok;
}

// The message holds the name cut to 64 characters and `…`. It reads at most 128 code units of the name, so its cost does not depend on the name.
function unknownZone(name) {
  const whole = String(name);
  const text = [...whole.slice(0, 2 * MAX_ZONE_UNITS)];
  return `Time zone ${text.length > MAX_ZONE_UNITS || whole.length > 2 * MAX_ZONE_UNITS ? `${text.slice(0, MAX_ZONE_UNITS).join("")}…` : whole} is not known.`;
}

// The parts of a duration in words, in seconds (9.15): year of 365 days, month of 30 days, week, day, hour, minute, second.
const PART_SECONDS = [31536000, 2592000, 604800, 86400, 3600, 60, 1];

/** The text of a count of `seconds` (a whole number from 1) in the unit `unit` (9.19k, section 3, rule 7). */
export function countText(unit, seconds) {
  let decimals = null;
  if (unit === "dtdurations") {
    const first = PART_SECONDS.findIndex((size) => seconds >= size);
    decimals = PART_SECONDS.length - 1 - (first < 0 ? PART_SECONDS.length - 1 : first);
  }
  return joinParts(formatNumber(seconds, unit, decimals));
}

/** The count of a clock at `now` for the epoch time `t` of its target: `{edge: true}` or `{seconds}` (9.19k, section 3, rules 5 and 6). */
export function countOf(mode, now, t) {
  if (mode === "countdown") return t <= now ? { edge: true } : { seconds: Math.ceil((t - now) / 1000) };
  return now <= t ? { edge: true } : { seconds: Math.floor((now - t) / 1000) };
}

// The name of a zone costs one `Intl` formatter for the zone `browser`: the table keeps the names (4 at most).
const NAMES = new Map();
function nameOf(zone) {
  let n = NAMES.get(zone);
  if (n === undefined) {
    n = zoneName(zone);
    if (NAMES.size >= 4) NAMES.clear();
    NAMES.set(zone, n);
  }
  return n;
}

/** The offset of a zone at `ms` as `UTC+02:00`, from the wall clock `p` of the same instant (the label of `zoneOffsetLabel`, 9.9). */
export function offsetLabel(ms, p) {
  const minutes = Math.round((Date.UTC(p.y, p.mo - 1, p.d, p.h, p.mi, p.s) - Math.floor(ms / 1000) * 1000) / 60000);
  const abs = Math.abs(minutes);
  return `UTC${minutes < 0 ? "-" : "+"}${pad(Math.floor(abs / 60))}:${pad(abs % 60)}`;
}

/** The text of the zone line: one or two texts (9.19k, section 1, rule 4). `p` is the wall clock of `ms` in `zone`. */
export function zoneLines(format, ms, zone, p) {
  const name = nameOf(zone);
  const offset = offsetLabel(ms, p);
  if (format === "name") return [name];
  if (format === "offset") return [offset];
  return [name, `(${offset})`];
}

/** The automatic size of the main line (9.19k, section 4, rule 5). `w100` is the width of the text at 100 px. */
export function autoSize(width, height, others, w100) {
  if (!(w100 > 0) || !(width > 0) || !(height > 0)) return MIN_AUTO;
  const size = Math.floor(Math.min((100 * width) / w100, (height - others) / LINE_HEIGHT, MAX_SIZE));
  return Math.max(size, MIN_AUTO);
}

/** The text with each digit replaced by `0`: the text that the automatic size measures. */
export const widthText = (text) => text.replace(/[0-9]/g, "0");

/** The height of the lines other than the main line, in CSS pixels. */
export function othersHeight(lines) {
  let h = 0;
  for (const l of lines) if (l.role !== "time") h += l.size * (l.role === "zone" ? ZONE_LINE_HEIGHT : LINE_HEIGHT);
  return h;
}

/**
 * The lines of one draw (9.19k, sections 1 to 3). `o` is the options of the panel. `env` has `now` (epoch milliseconds), `pageZone`, `expand(text)`
 * `clockOf(zone)` (the zone clock of 9.2, built one time for each zone) and `memo` (an object that keeps the epoch time of the target). The result is `{zone, lines, edge}`: `zone` is the zone value that applies
 * (null when it is not known), and `lines` is a list of `{role, text, size, bold, note}` where `size` is a number or null (automatic).
 */
export function clockView(o, env) {
  const caption = o.caption === null ? [] : [{ role: "caption", text: o.caption, size: FIXED_SIZE, bold: false }];
  const z = resolveZone(o.timezone, env.expand, env.pageZone);
  if (z.error) return { zone: null, lines: [{ role: "note", text: z.error, size: o.time_size, bold: false, note: true }, ...caption] };
  const zc = env.clockOf(z.zone);
  const lines = [];
  const p = zc.parts(env.now);
  if (o.date_format !== null) lines.push({ role: "date", text: formatPattern(o.date_format, p), size: o.date_size === null ? DATE_SIZE : o.date_size, bold: o.date_bold });
  let main;
  if (o.mode === "time") {
    main = { role: "time", text: formatPattern(o.time_format, p), size: o.time_size, bold: o.time_bold };
  } else {
    main = countLine(o, env, z.zone, zc);
  }
  if (main.text !== "") lines.push(main);
  if (o.zone_format !== null) for (const text of zoneLines(o.zone_format, env.now, z.zone, p)) lines.push({ role: "zone", text, size: FIXED_SIZE, bold: false });
  lines.push(...caption);
  return { zone: z.zone, lines };
}

// The main line of a countdown or a count-up: the count, the text at the edge, or a message of the target.
function countLine(o, env, zone, zc) {
  const line = (text, note = false) => ({ role: note ? "note" : "time", text, size: o.time_size, bold: o.time_bold, ...(note ? { note: true } : {}) });
  if (o.target === null) return line("no value found", true);
  let text = o.target;
  if (text.includes("$")) {
    const out = env.expand(text);
    // A text of more than 128 code units has more than 128 bytes: the refusal comes before the encode.
    if (typeof out !== "string" || out.length > MAX_TARGET_BYTES || utf8.encode(out).length > MAX_TARGET_BYTES) return line("invalid value", true);
    text = out;
  }
  const w = parseTarget(text);
  if (!w) return line("invalid value", true);
  // The epoch time of the target costs several calls of `Intl`: the clock keeps the last one in `env.memo`.
  const key = `${zone}\u0000${text}`;
  const memo = env.memo || {};
  const t = memo.key === key ? memo.t : zc.epoch(w.y, w.mo, w.d, w.h, w.mi, w.s);
  if (env.memo) Object.assign(env.memo, { key, t });
  if (!Number.isFinite(t)) return line("invalid value", true);
  const c = countOf(o.mode, env.now, t);
  return line(c.edge ? o.edge_text : countText(o.count_unit, c.seconds));
}
