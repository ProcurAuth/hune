// Lexer of PromQL for the page (7.52, 10.3). It is the browser copy of the lexer in `hune-core`. The vectors
// tests/fixtures/promql-lex-vectors.json bind the two: change both together.
// The page uses it only to colour the text and to build the tree of 10.3c. It never makes a query.
// It reads UTF-16 code units: a unit of a multibyte character is at least 0x80, as every byte of it, so the tokens agree.
// The tokens cover the text with no gap. A string, a raw string and a comment that the text ends before it closes have
// `closed: false`. A string or a raw string has `matcher: true` when it is a matcher value (7.52, "The places of a string").
// The editor loads this module on demand, the first time that it shows a text of a `prometheus` source (9.2, 9.30).

export const KIND = Object.freeze({
  BLANK: "blank",
  COMMENT: "comment",
  STRING: "string",
  RAW: "raw",
  NUMBER: "number",
  WORD: "word",
  OPERATOR: "operator",
  PUNCT: "punct",
  MACRO: "macro",
  PLACEHOLDER: "placeholder",
  UNKNOWN: "unknown",
});

const LF = 10;
const CR = 13;
const HASH = 35;
const DOLLAR = 36;
const QUOTE = 39; // '
const DQUOTE = 34; // "
const BACKTICK = 96;
const BACKSLASH = 92;
const LOW_LINE = 95;
const EQUAL = 61;
const TILDE = 126;
const BANG = 33;
const OPEN_BRACE = 123;
const CLOSE_BRACE = 125;

const isBlank = (c) => c === 32 || c === 9 || c === LF || c === CR;
const isDigit = (c) => c >= 48 && c <= 57;
const isAlpha = (c) => (c >= 65 && c <= 90) || (c >= 97 && c <= 122);
const isNameChar = (c) => isAlpha(c) || isDigit(c) || c === LOW_LINE;
const isWordStart = (c) => isAlpha(c) || c === LOW_LINE;
const isWordChar = (c) => isNameChar(c) || c === 58;

// The single-byte operators, and the byte that can come after `=` or `!` to make a two-byte operator.
const SINGLE_OPERATORS = new Set([61, 60, 62, 43, 45, 42, 47, 37, 94, 64]); // = < > + - * / % ^ @
// The punctuation bytes: ( ) { } [ ] , :
const PUNCT_CODES = new Set([40, 41, 123, 125, 91, 93, 44, 58]);

// The end of a string that starts at `open` (7.52): [end, closed]. A backslash and the next unit are one escape.
// A LF ends the string before it (an open string).
function stringEnd(s, open, quote) {
  let p = open + 1;
  while (p < s.length) {
    const c = s.charCodeAt(p);
    if (c === BACKSLASH) {
      p += 2;
    } else if (c === quote) {
      return [p + 1, true];
    } else if (c === LF) {
      return [p, false];
    } else {
      p += 1;
    }
  }
  return [s.length, false];
}

// The end of a raw string that starts at `open`: [end, closed]. No escape exists, and a LF is part of it.
function rawEnd(s, open) {
  const found = s.indexOf("`", open + 1);
  return found < 0 ? [s.length, false] : [found + 1, true];
}

// The end of a number that starts at `at` (7.52): letters, digits, "_" and "."; a sign directly after "e" or "E" is part of
// it, unless the number starts with 0x or 0X.
function numberEnd(s, at) {
  const hex = s.charCodeAt(at) === 48 && (s.charCodeAt(at + 1) === 120 || s.charCodeAt(at + 1) === 88);
  let i = at;
  while (i < s.length) {
    const c = s.charCodeAt(i);
    if (c < 0x80 && (isAlpha(c) || isDigit(c) || c === LOW_LINE || c === 46)) {
      i += 1;
      if (!hex && (c === 101 || c === 69) && (s.charCodeAt(i) === 43 || s.charCodeAt(i) === 45)) i += 1;
    } else {
      break;
    }
  }
  return i;
}

// The names of the formats of 7.9 that a placeholder can have. A `${name:format}` with another format is no form of 7.6.
const FORMATS = new Set(["raw", "csv", "singlequote", "sqlstring", "json", "pipe", "regex", "glob", "lucene", "percentencode", "queryparam", "distributed", "doublequote", "html", "text"]);

// The end of the name of a placeholder that starts with the "$" at `at`, or -1 when no form of 7.6 starts there.
// The forms are `$name`, `${name}` and `${name:format}`, with a name of [A-Za-z0-9_]+ and a format of 7.9.
function placeholderEnd(s, at) {
  let i = at + 1;
  if (s.charCodeAt(i) === OPEN_BRACE) {
    i += 1;
    const nameStart = i;
    while (i < s.length && isNameChar(s.charCodeAt(i))) i += 1;
    if (i === nameStart) return -1;
    if (s.charCodeAt(i) === 58) {
      i += 1;
      const formatStart = i;
      while (i < s.length && isNameChar(s.charCodeAt(i))) i += 1;
      if (i === formatStart || !FORMATS.has(s.slice(formatStart, i))) return -1;
    }
    return s.charCodeAt(i) === CLOSE_BRACE ? i + 1 : -1;
  }
  const nameStart = i;
  while (i < s.length && isNameChar(s.charCodeAt(i))) i += 1;
  return i === nameStart ? -1 : i;
}

// The operator at `at`: its end, or `at` when no operator starts there. The lexer takes the longest operator.
function operatorEnd(s, at) {
  const c = s.charCodeAt(at);
  const next = s.charCodeAt(at + 1);
  if (c === BANG) return next === EQUAL || next === TILDE ? at + 2 : at;
  if (c === EQUAL) return next === EQUAL || next === TILDE ? at + 2 : at + 1;
  if ((c === 60 || c === 62) && next === EQUAL) return at + 2;
  return SINGLE_OPERATORS.has(c) ? at + 1 : at;
}

// True when the operator token s[start, end) is the operator of a matcher: =, !=, =~ or !~.
function isMatcherOperator(s, start, end) {
  const c0 = s.charCodeAt(start);
  const c1 = s.charCodeAt(start + 1);
  if (end - start === 1) return c0 === EQUAL;
  return (c0 === BANG && (c1 === EQUAL || c1 === TILDE)) || (c0 === EQUAL && c1 === TILDE);
}

/**
 * Cuts a PromQL text into tokens with no gap (7.52). A token is `{ kind, start, end, closed, matcher }`; `kind` is a value
 * of `KIND`. `matcher` is true for a string or a raw string that is a matcher value, and false for each other token.
 * The call is pure and gives the same tokens for the same text. It never throws.
 * A character from 0x80 is one `unknown` token (a surrogate pair is one token). `${` that is no form of 7.6 is one `unknown` token.
 */
export function lexPromql(text) {
  const s = String(text ?? "");
  const n = s.length;
  const out = [];
  // The open brackets that are code: the codes of ( [ {. A closer pops up to its opener, when one is open.
  const brackets = [];
  // The counts of the open brackets by kind, so a closer with no opener costs no scan.
  let open = [0, 0, 0];
  // True when the last token that is not a blank and not a comment is the operator of a matcher.
  let afterMatcher = false;
  let at = 0;
  while (at < n) {
    const c = s.charCodeAt(at);
    let kind;
    let end;
    let closed = true;
    let matcher = false;
    if (isBlank(c)) {
      end = at + 1;
      while (end < n && isBlank(s.charCodeAt(end))) end += 1;
      kind = KIND.BLANK;
      out.push({ kind, start: at, end, closed, matcher });
      at = end;
      continue;
    }
    if (c === HASH) {
      end = at + 1;
      while (end < n && s.charCodeAt(end) !== LF && s.charCodeAt(end) !== CR) end += 1;
      out.push({ kind: KIND.COMMENT, start: at, end, closed, matcher });
      at = end;
      continue;
    }
    if (c === DQUOTE || c === QUOTE) {
      kind = KIND.STRING;
      [end, closed] = stringEnd(s, at, c);
      matcher = afterMatcher && brackets.length > 0 && brackets[brackets.length - 1] === OPEN_BRACE;
    } else if (c === BACKTICK) {
      kind = KIND.RAW;
      [end, closed] = rawEnd(s, at);
      matcher = afterMatcher && brackets.length > 0 && brackets[brackets.length - 1] === OPEN_BRACE;
    } else if (isDigit(c) || (c === 46 && isDigit(s.charCodeAt(at + 1)))) {
      kind = KIND.NUMBER;
      end = numberEnd(s, at);
    } else if (isWordStart(c)) {
      kind = KIND.WORD;
      end = at + 1;
      while (end < n && isWordChar(s.charCodeAt(end))) end += 1;
    } else if (c === DOLLAR) {
      const stop = placeholderEnd(s, at);
      if (stop < 0) {
        kind = KIND.UNKNOWN;
        end = s.charCodeAt(at + 1) === OPEN_BRACE ? at + 2 : at + 1;
      } else {
        const name = s.charCodeAt(at + 1) === OPEN_BRACE ? at + 2 : at + 1;
        kind = s.charCodeAt(name) === LOW_LINE && s.charCodeAt(name + 1) === LOW_LINE ? KIND.MACRO : KIND.PLACEHOLDER;
        end = stop;
      }
    } else if (PUNCT_CODES.has(c)) {
      kind = KIND.PUNCT;
      end = at + 1;
      if (c === 40 || c === 91 || c === OPEN_BRACE) {
        brackets.push(c);
        open[c === 40 ? 0 : c === 91 ? 1 : 2] += 1;
      } else if (c === 41 || c === 93 || c === CLOSE_BRACE) {
        const type = c === 41 ? 0 : c === 93 ? 1 : 2;
        const opener = type === 0 ? 40 : type === 1 ? 91 : OPEN_BRACE;
        if (open[type] > 0) {
          while (brackets.length > 0) {
            const top = brackets.pop();
            open[top === 40 ? 0 : top === 91 ? 1 : 2] -= 1;
            if (top === opener) break;
          }
        }
      }
    } else {
      const stop = operatorEnd(s, at);
      if (stop > at) {
        kind = KIND.OPERATOR;
        end = stop;
      } else {
        kind = KIND.UNKNOWN;
        end = c >= 0xd800 && c <= 0xdbff && s.charCodeAt(at + 1) >= 0xdc00 && s.charCodeAt(at + 1) <= 0xdfff ? at + 2 : at + 1;
      }
    }
    if (end > n) end = n;
    afterMatcher = kind === KIND.OPERATOR && isMatcherOperator(s, at, end);
    out.push({ kind, start: at, end, closed, matcher });
    at = end;
  }
  return out;
}

// The letter of each kind in the notation of 7.5 and 7.52. A closed string is `S`, an open one `s`, a raw string `R` and `r`.
const LETTER = Object.freeze({
  [KIND.BLANK]: "_",
  [KIND.COMMENT]: "L",
  [KIND.NUMBER]: "N",
  [KIND.WORD]: "W",
  [KIND.OPERATOR]: "O",
  [KIND.PUNCT]: "P",
  [KIND.PLACEHOLDER]: "V",
  [KIND.MACRO]: "M",
  [KIND.UNKNOWN]: "U",
});

/** The letters of 7.52 for a list of tokens: `_` blank, `L` comment, `S` and `s` string, `R` and `r` raw string, `N W O P V M U`. */
export function tokenLetters(tokens) {
  let out = "";
  for (const t of tokens) {
    if (t.kind === KIND.STRING) out += t.closed ? "S" : "s";
    else if (t.kind === KIND.RAW) out += t.closed ? "R" : "r";
    else out += LETTER[t.kind] ?? "U";
  }
  return out;
}
