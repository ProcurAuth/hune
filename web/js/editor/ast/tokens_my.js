// The token stream of the dialect `mysql` for the minimal syntax tree of the query editor (F42).
// Pure module: no DOM access. The tree is never a security check. The server stays the only authority on the validity
// of a query, and a fault of this module never stops a save or a run.
// The editor loads this module on demand, so it is not in the page measure of 9.30.
//
// The base is `lexMy` of `sql_lex_my.js` (7.61), the lexer of the page for this dialect. The comments, the strings and the
// quoted names come from it without change. In this way the selection (B57) and the tree agree with the server.
//
// This module maps the kinds of `lexMy` to the kinds of `TOKEN`. It joins the operators of MySQL. It finds the macros and the
// variables in each run of code tokens. The tokens cover the text with no gap and no overlap. A position is a UTF-16 offset,
// as `selectionStart`.
//
// The kinds. A string `'...'`, a string `"..."` and a prefixed string (`X'..'`, `B'..'`, `N'..'`) are `string`. A quoted
// name in backticks is `name`. A line comment (`#`, and `--` before a blank or a control unit) and a block comment are
// `comment`. An executable comment (`/*!`, `/*M!`, `/*+`), a NUL byte and a decimal with an "e" that no digit follows
// (`1.5e`) are `other`: the server refuses them (7.61).
// The text `1--1` is code: a number, two operators and a number, as MySQL reads `1 - (-1)`.
//
// The operators. `lexMy` gives one punctuation token for each unit. This module joins the operators of MySQL into one token:
// `<=>`, `->>`, `<=`, `>=`, `<>`, `!=`, `<<`, `>>`, `&&`, `||`, `->` and `:=`. The format puts spaces around a comparison
// operator (10.3d, rule 9). Thus a split `<=>` or `:=` would change the query, and a joined token keeps it as it is.
//
// The rule of the placeholders is the rule of `tokens_pg.js` (7.6): `${name}` and `${name:format}` with a name of
// `[A-Za-z0-9_]`, and `$name` with the longest run of these units. A name that starts with `__` is a macro. A `$` with no name
// is `other`. MySQL has no parameter `$1`, so `$1` is a variable, as `sqlscan.js` reads it.

import { KIND, lexMy } from "../../sql_lex_my.js";
import { TOKEN } from "./nodes.js";
import { setTokenizer } from "./sql_tree.js";

// The kind of a token of the common stream for each kind of `lexMy`, by an object look-up.
const KIND_MAP = Object.freeze(Object.fromEntries([
  [KIND.BLANK, TOKEN.BLANK],
  [KIND.LINE, TOKEN.COMMENT],
  [KIND.BLOCK, TOKEN.COMMENT],
  [KIND.EXECUTABLE, TOKEN.OTHER],
  [KIND.WORD, TOKEN.WORD],
  [KIND.NAME, TOKEN.NAME],
  [KIND.STRING, TOKEN.STRING],
  [KIND.PREFIXED, TOKEN.STRING],
  [KIND.NUMBER, TOKEN.NUMBER],
  [KIND.PUNCT, TOKEN.PUNCT],
  [KIND.NUL, TOKEN.OTHER],
  [KIND.EXPONENT, TOKEN.OTHER],
]));

// The kinds of `lexMy` that can hold a placeholder: the code tokens of 7.6, by an object look-up. A run of them is read as one text.
const IS_CODE = Object.freeze({ [KIND.BLANK]: true, [KIND.WORD]: true, [KIND.NUMBER]: true, [KIND.PUNCT]: true });

// The units of an operator of MySQL: + - * / % = < > ! & | ^ ~ (by code).
const OPERATOR_UNIT = new Uint8Array(128);
for (const ch of "+-*/%=<>!&|^~") OPERATOR_UNIT[ch.charCodeAt(0)] = 1;

// The operators of more than one unit. Each prefix of an operator of three units is an operator of two units. Thus the join
// of one unit after the other gives the longest operator.
const JOINED = new Set(["<=>", "->>", "<=", ">=", "<>", "!=", "<<", ">>", "&&", "||", "->", ":="]);

// The braced form of a placeholder, `${name}` or `${name:format}` (7.6). The same pattern as in `tokens_ch.js`.
const BRACED = /\$\{[A-Za-z0-9_]+(?::[A-Za-z0-9_]+)?\}/y;

// The plain form of a placeholder, `$name`: the longest run of `[A-Za-z0-9_]`.
const NAMED = /\$[A-Za-z0-9_]+/y;

// The list of a run with no placeholder. It is shared and never changed.
const NONE = Object.freeze([]);

const DOLLAR = 36;
const COLON = 58;
const LOW_LINE = 95;
const LF = 10;
const CR = 13;

// The first "$" at `from` or after it, or -1. `cursor.at` holds the last answer, so the total scan is linear.
function dollarFrom(s, cursor, from) {
  if (cursor.at >= 0 && cursor.at < from) cursor.at = s.indexOf("$", from);
  return cursor.at;
}

// The placeholders in the run s[from, to): a list of `{ start, end, kind }` in text order. A `$` with no match gives none.
function placeholders(s, cursor, from, to) {
  const found = [];
  let p = dollarFrom(s, cursor, from);
  while (p >= 0 && p < to) {
    const braced = s.charCodeAt(p + 1) === 123;
    const re = braced ? BRACED : NAMED;
    re.lastIndex = p;
    const m = re.exec(s);
    const end = m ? p + m[0].length : -1;
    const name = braced ? p + 2 : p + 1;
    if (m && end <= to) {
      const macro = s.charCodeAt(name) === LOW_LINE && s.charCodeAt(name + 1) === LOW_LINE;
      found.push({ start: p, end, kind: macro ? TOKEN.MACRO : TOKEN.VARIABLE });
      p = dollarFrom(s, cursor, end);
    } else {
      p = dollarFrom(s, cursor, p + 1);
    }
  }
  return found;
}

// Pushes a punctuation token `t` of one unit. It joins the unit to the last token when the two make an operator of `JOINED`.
// Else an operator unit gives an `operator` token, and any other unit a `punct` token.
function pushPunct(s, out, t) {
  const c = s.charCodeAt(t.start);
  const prev = out[out.length - 1];
  if (prev && prev.end === t.start && (prev.kind === TOKEN.OPERATOR || (prev.kind === TOKEN.PUNCT && s.charCodeAt(prev.start) === COLON))) {
    if (prev.end - prev.start < 3 && JOINED.has(s.slice(prev.start, t.end))) {
      prev.kind = TOKEN.OPERATOR;
      prev.end = t.end;
      return;
    }
  }
  t.kind = c < 128 && OPERATOR_UNIT[c] === 1 ? TOKEN.OPERATOR : TOKEN.PUNCT;
  out.push(t);
}

// Pushes the token `t` of lexMy, mapped in place: only its kind changes, so no object is made. A `$` alone, with no name, has
// no place in the grammar: it is `other`, as in `tokens_ch.js`.
function pushInPlace(s, out, t) {
  if (t.kind === KIND.PUNCT) {
    pushPunct(s, out, t);
    return;
  }
  const lone = t.kind === KIND.WORD && t.end - t.start === 1 && s.charCodeAt(t.start) === DOLLAR;
  t.kind = lone ? TOKEN.OTHER : (KIND_MAP[t.kind] ?? TOKEN.OTHER);
  out.push(t);
}

// Pushes a new token for a piece of a lexMy token or for a placeholder.
function pushNew(out, kind, start, end) {
  out.push({ kind, start, end, closed: true });
}

// Pushes the tokens of the run lex[a, b) of code tokens. The placeholders cut the tokens: a word `a$b` gives the word `a` and
// the variable `$b`, as the engine reads the run (7.6). A placeholder can start in one token and end in a later one.
function scanRun(s, cursor, lex, a, b, out) {
  const from = lex[a].start;
  const to = lex[b - 1].end;
  const found = from < to ? placeholders(s, cursor, from, to) : NONE;
  let r = 0;
  for (let k = a; k < b; k++) {
    const t = lex[k];
    while (r < found.length && found[r].end <= t.start) r += 1;
    const hit0 = r < found.length ? found[r] : null;
    if (hit0 === null || hit0.start >= t.end) {
      // No placeholder touches this token: it keeps its object and its bounds.
      pushInPlace(s, out, t);
      continue;
    }
    const base = KIND_MAP[t.kind] ?? TOKEN.OTHER;
    let pos = t.start;
    while (pos < t.end) {
      while (r < found.length && found[r].end <= pos) r += 1;
      const hit = r < found.length ? found[r] : null;
      if (hit && hit.start <= pos) {
        // Inside a placeholder. The token of the placeholder is pushed once, where it starts.
        if (hit.start === pos) pushNew(out, hit.kind, hit.start, hit.end);
        pos = Math.min(t.end, hit.end);
      } else {
        const stop = hit && hit.start < t.end ? hit.start : t.end;
        const lone = t.kind === KIND.WORD && stop - pos === 1 && s.charCodeAt(pos) === DOLLAR;
        pushNew(out, lone ? TOKEN.OTHER : base, pos, stop);
        pos = stop;
      }
    }
  }
}

/**
 * Cuts a text into tokens with no gap. A token has `kind` (a value of `TOKEN`), `start`, `end` and `closed`.
 * A comment, a string or a quoted name that the text ends before it closes has `closed: false`. An executable comment with no
 * end has it too. A line comment ends before its line end: a CR before the LF goes to the next blank token.
 *
 * A string `'...'` or `"..."` and a prefixed string are `string`. A quoted name in backticks is `name`. An executable comment
 * and a NUL byte are `other`. The operators of MySQL are one token each (`<=>`, `->>`, `:=`, and the others of `JOINED`).
 * A macro is `$__name`. A variable is `$name`, `${name}` or `${name:format}`.
 *
 * The call is pure and gives the same tokens for the same text. It never throws. After a fault of the lexer the result is one
 * `other` token that covers the text.
 */
export function tokensMySql(text) {
  const s = String(text ?? "");
  const out = [];
  const cursor = { at: s.indexOf("$") };
  try {
    const lex = lexMy(s);
    let i = 0;
    while (i < lex.length) {
      const t = lex[i];
      if (IS_CODE[t.kind] === true) {
        let j = i + 1;
        while (j < lex.length && IS_CODE[lex[j].kind] === true) j += 1;
        scanRun(s, cursor, lex, i, j, out);
        i = j;
        continue;
      }
      if (t.kind === KIND.LINE && t.end - t.start > 1 && s.charCodeAt(t.end - 1) === CR && s.charCodeAt(t.end) === LF) {
        // The line end is CR LF: the CR goes to the blank token that holds the LF, as in the other dialects.
        t.end -= 1;
        lex[i + 1].start -= 1;
      }
      t.kind = KIND_MAP[t.kind] ?? TOKEN.OTHER;
      out.push(t);
      i += 1;
    }
    return out;
  } catch {
    return s.length > 0 ? [{ kind: TOKEN.OTHER, start: 0, end: s.length, closed: true }] : [];
  }
}

// The parser of SQL reads this tokenizer for the dialect `mysql` after the load of this module.
setTokenizer("mysql", tokensMySql);
