// Lexer of the dialect `mysql` for the page (7.61, 9.10), for `sqlscan.js` and the tree of the editor. It ports the MySQL part
// of the server lexer (`lexer.rs`). The vectors tests/fixtures/sql-lex-vectors-my.json bind the two: change both together.
// It reads UTF-16 code units: a unit of a multibyte character is at least 0x80, as every byte of it, so the tokens agree.
// The tokens cover the text with no gap. A token that the text ends before it closes has `closed: false`.
//
// A NUL byte is a token of its own. It ends each token that holds it, so the lexer reads the text between two NUL bytes
// alone. An executable comment (`/*!`, `/*M!`, `/*m!`, `/*+`) has its own kind. The server refuses both forms (7.61).
// This module gives the tokens only. The server is the only authority on the validity of a query.

export const KIND = Object.freeze({
  BLANK: "blank",
  LINE: "line",
  BLOCK: "block",
  EXECUTABLE: "executable",
  WORD: "word",
  NAME: "name",
  STRING: "string",
  PREFIXED: "prefixed",
  NUMBER: "number",
  PUNCT: "punct",
  NUL: "nul",
});

const LF = 10;
const QUOTE = 39; // '
const DQUOTE = 34; // "
const BACKTICK = 96;
const DOLLAR = 36;
const HASH = 35;
const DASH = 45;
const SLASH = 47;
const STAR = 42;
const BACKSLASH = 92;

function isBlank(c) {
  return c === 32 || c === 9 || c === LF || c === 13 || c === 12 || c === 11;
}

function isDigit(c) {
  return c >= 48 && c <= 57;
}

function isAlpha(c) {
  return (c >= 65 && c <= 90) || (c >= 97 && c <= 122);
}

// A word starts with an ASCII letter, "_", "$" or a unit from 0x80 (7.61).
function isWordStart(c) {
  return isAlpha(c) || c === 95 || c === DOLLAR || c >= 0x80;
}

function isWordChar(c) {
  return isWordStart(c) || isDigit(c);
}

// True when a line comment starts at `at` (7.61). A line comment starts with "#". It also starts with "--" before a control
// unit from 0x01 to 0x1F, a space, 0x7F or the end of the part. `lim` is the end of the part: the next NUL byte or the end.
function startsLineComment(s, at, lim) {
  const c = s.charCodeAt(at);
  if (c === HASH) return true;
  if (c !== DASH || at + 1 >= lim || s.charCodeAt(at + 1) !== DASH) return false;
  if (at + 2 >= lim) return true;
  const next = s.charCodeAt(at + 2);
  return (next >= 1 && next <= 32) || next === 127;
}

// A line comment ends before the next LF. A CR, a VT or a FF does not end it.
function lineCommentEnd(s, at, lim) {
  let i = at;
  while (i < lim && s.charCodeAt(i) !== LF) i += 1;
  return i;
}

// True when the block comment at `at` is an executable comment: "/*!", "/*+", "/*M!" or "/*m!".
function isExecutable(s, at, lim) {
  const c2 = at + 2 < lim ? s.charCodeAt(at + 2) : -1;
  const c3 = at + 3 < lim ? s.charCodeAt(at + 3) : -1;
  return c2 === 33 || c2 === 43 || ((c2 === 77 || c2 === 109) && c3 === 33);
}

// The end of a block comment: the first "*/" after the "/*". A block comment does not nest. The star of the mark "/*" is not
// part of the mark "*/", so "/*/" is open. `cursor.close` holds the last answer of the search, so the scan is linear.
function blockCommentEnd(s, at, lim, cursor) {
  if (cursor.close >= 0 && cursor.close < at + 2) cursor.close = s.indexOf("*/", at + 2);
  const found = cursor.close;
  return found >= 0 && found + 2 <= lim ? [found + 2, true] : [lim, false];
}

// The end of a string `'...'` or `"..."`: [end, closed]. A backslash escapes the next unit, and a doubled quote mark is one.
function stringEnd(s, open, lim) {
  const quote = s.charCodeAt(open);
  let p = open + 1;
  while (p < lim) {
    const c = s.charCodeAt(p);
    if (c === BACKSLASH) {
      p += 2;
    } else if (c === quote) {
      if (p + 1 < lim && s.charCodeAt(p + 1) === quote) p += 2;
      else return [p + 1, true];
    } else {
      p += 1;
    }
  }
  return [lim, false];
}

// The end of a quoted name: a doubled backtick is one backtick, and a backslash is an ordinary unit.
function quotedNameEnd(s, open, lim) {
  let p = open + 1;
  while (p < lim) {
    if (s.charCodeAt(p) === BACKTICK) {
      if (p + 1 < lim && s.charCodeAt(p + 1) === BACKTICK) p += 2;
      else return [p + 1, true];
    } else {
      p += 1;
    }
  }
  return [lim, false];
}

// The end of a number: ASCII letters, digits, "_", "$" and ".". A sign directly after "e" or "E" is part of the number only
// when a digit follows the sign. A number that starts with "0x" or "0X" has no sign. So "1e-- x" is the number "1e" and a comment.
function numberEnd(s, at, lim) {
  const hex = s.charCodeAt(at) === 48 && (s.charCodeAt(at + 1) === 120 || s.charCodeAt(at + 1) === 88);
  let i = at;
  while (i < lim) {
    const c = s.charCodeAt(i);
    if (!(isAlpha(c) || isDigit(c) || c === 95 || c === DOLLAR || c === 46)) break;
    i += 1;
    if (!hex && (c === 101 || c === 69) && i + 1 < lim) {
      const sign = s.charCodeAt(i);
      if ((sign === 43 || sign === DASH) && isDigit(s.charCodeAt(i + 1))) i += 1;
    }
  }
  return i;
}

function wordEnd(s, at, lim) {
  let i = at;
  while (i < lim && isWordChar(s.charCodeAt(i))) i += 1;
  return i;
}

// True for the prefix of a prefixed string: X, B or N in any case, directly before a quote mark.
function isPrefix(c) {
  return c === 88 || c === 120 || c === 66 || c === 98 || c === 78 || c === 110;
}

function nextToken(s, at, lim, cursor) {
  const c = s.charCodeAt(at);
  let closed = true;
  let kind;
  let end;
  if (isBlank(c)) {
    end = at + 1;
    while (end < lim && isBlank(s.charCodeAt(end))) end += 1;
    kind = KIND.BLANK;
  } else if (startsLineComment(s, at, lim)) {
    kind = KIND.LINE;
    end = lineCommentEnd(s, at, lim);
  } else if (c === SLASH && at + 1 < lim && s.charCodeAt(at + 1) === STAR) {
    kind = isExecutable(s, at, lim) ? KIND.EXECUTABLE : KIND.BLOCK;
    [end, closed] = blockCommentEnd(s, at, lim, cursor);
  } else if (c === QUOTE || c === DQUOTE) {
    kind = KIND.STRING;
    [end, closed] = stringEnd(s, at, lim);
  } else if (isPrefix(c) && at + 1 < lim && s.charCodeAt(at + 1) === QUOTE) {
    kind = KIND.PREFIXED;
    [end, closed] = stringEnd(s, at + 1, lim);
  } else if (c === BACKTICK) {
    kind = KIND.NAME;
    [end, closed] = quotedNameEnd(s, at, lim);
  } else if (isDigit(c) || (c === 46 && at + 1 < lim && isDigit(s.charCodeAt(at + 1)))) {
    kind = KIND.NUMBER;
    end = numberEnd(s, at, lim);
  } else if (isWordStart(c)) {
    kind = KIND.WORD;
    end = wordEnd(s, at, lim);
  } else {
    kind = KIND.PUNCT;
    end = at + 1;
  }
  if (end <= at) end = at + 1;
  return { kind, start: at, end: Math.min(end, lim), closed };
}

// All tokens of the text, with no error check. A NUL byte is a token of the kind `nul`. The lexer reads the part before it
// and the part after it alone, so no other token holds a NUL byte.
export function lexMy(text) {
  const s = String(text ?? "");
  const out = [];
  const cursor = { close: s.indexOf("*/") };
  let lim = s.indexOf("\0");
  if (lim < 0) lim = s.length;
  let at = 0;
  while (at < s.length) {
    if (s.charCodeAt(at) === 0) {
      out.push({ kind: KIND.NUL, start: at, end: at + 1, closed: true });
      at += 1;
      continue;
    }
    if (at > lim) {
      lim = s.indexOf("\0", at);
      if (lim < 0) lim = s.length;
    }
    const t = nextToken(s, at, lim, cursor);
    at = t.end;
    out.push(t);
  }
  return out;
}

// The code tokens (7.6): a run of them can hold a placeholder.
export function isCodeKind(kind) {
  return kind === KIND.BLANK || kind === KIND.WORD || kind === KIND.NUMBER || kind === KIND.PUNCT;
}
