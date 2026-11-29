// The readers of the text rows of the clock form (10.3h; 4.33i, 9.19k). A table of `forms/options` is pure data and imports no model, so the table
// names a reader (`parser`) and the renderer (`option_form.js`) takes it from here. Each reader gives { value } or { error } and never changes a value.

import { MAX_PATTERN_BYTES, MAX_SIZE, MAX_TARGET_BYTES, MAX_TEXT_CHARS, MAX_ZONE_UNITS, checkPattern, isWholePlaceholder, parseTarget } from "../../clock_model.js";
import { isKnownZone } from "../../time.js";
import { isColorValid } from "../validators.js";

const FAULTS = {
  letter: (c, at) => `The letter ${c} at position ${at} is not a token. Write [${c}] for a text.`,
  unclosed: (c, at) => `A [ at position ${at} has no ].`,
  empty_bracket: (c, at) => `An empty [] at position ${at}.`,
  lone_close: (c, at) => `A ] at position ${at} has no [.`,
  control: (c, at) => `A control character at position ${at}.`,
  too_large: () => `The pattern has ${MAX_PATTERN_BYTES} bytes at most.`,
  out_of_range: () => "The pattern needs 1 byte or more.",
};

// A pattern of 4.33i, rule 3. An empty text is `null` in a nullable row, else an error.
function patternParse(nullable) {
  return (text) => {
    if (text === "" && nullable) return { value: null };
    const r = checkPattern(text);
    return r.ok ? { value: text } : { error: (FAULTS[r.fault] || (() => "The pattern is not valid."))(r.char, r.at) };
  };
}

// A size: a whole number from 1 to 200, or empty for the automatic size.
function sizeParse(text) {
  if (text === "") return { value: null };
  const n = /^[1-9][0-9]{0,2}$/.test(text) ? Number(text) : NaN;
  return n >= 1 && n <= MAX_SIZE ? { value: n } : { error: `Use a whole number from 1 to ${MAX_SIZE}, or leave it empty.` };
}

// The zone: a fixed value, a zone name that the browser knows, or one placeholder (4.33i, rule 4).
function zoneParse(text) {
  if (["browser", "utc", "dashboard"].includes(text) || isWholePlaceholder(text)) return { value: text };
  if (text.length >= 3 && text.length <= MAX_ZONE_UNITS && text.includes("/") && isKnownZone(text)) return { value: text };
  return { error: "Use browser, utc, dashboard, a zone name such as Europe/Paris, or one placeholder such as $zone." };
}

// The target: a clock time, or a text with a placeholder (4.33i, rule 5). Empty is `null`.
function targetParse(text) {
  if (text === "") return { value: null };
  if (text.includes("$")) {
    if (/[\u0000-\u001f\u007f]/.test(text)) return { error: "The text has a control character." };
    return text.length <= MAX_TARGET_BYTES && new TextEncoder().encode(text).length <= MAX_TARGET_BYTES ? { value: text } : { error: `A text with a placeholder has ${MAX_TARGET_BYTES} bytes at most.` };
  }
  return parseTarget(text) ? { value: text } : { error: "Use a clock time such as 2026-12-01 09:00:00, or a text with a placeholder such as $release." };
}

// A text of 4.33i, rule 7: `min` to 256 characters, with no line end. Empty is `null` in a nullable row.
function textParse(min, nullable) {
  return (text) => {
    if (text === "" && nullable) return { value: null };
    const n = [...text].length;
    if (n < min || n > MAX_TEXT_CHARS) return { error: `The text needs ${min} to ${MAX_TEXT_CHARS} characters.` };
    return /[\u0000-\u0008\u000a-\u001f\u007f]/.test(text) ? { error: "The text has a control character." } : { value: text };
  };
}

// The colour of `background`: a colour of 4.19. Empty is `null`.
function colourParse(text) {
  if (text === "") return { value: null };
  return isColorValid(text) ? { value: text } : { error: "Use a colour of 4.19: a name such as semi-dark-blue, #rrggbb, or rgb(1, 2, 3)." };
}


/** The readers by name: the value of `parser` in a row of the table of the clock. */
export const CLOCK_PARSERS = Object.freeze({
  pattern: patternParse(false),
  "pattern-or-null": patternParse(true),
  size: sizeParse,
  zone: zoneParse,
  target: targetParse,
  caption: textParse(1, true),
  "edge-text": textParse(0, false),
  colour: colourParse,
});
