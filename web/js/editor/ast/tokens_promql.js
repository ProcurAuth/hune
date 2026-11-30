// The token stream, the tree and the colours of the dialect `prometheus` (PromQL) for the query editor (F42, 10.3, 10.3c).
// Pure module: no DOM access. The tree is never a security check. The server stays the only authority on the validity of
// a query, and a fault of this module never stops a save or a run.
// The editor loads this module on demand, the first time that it shows a text of a `prometheus` source. So it is not in
// the page measure of 9.30. The base is `lexPromql` of `promql_lex.js` (7.52): the colours, the selection (B57) and the tree
// agree on strings, raw strings and comments.
// The tokens cover the text with no gap and no overlap. A position is a UTF-16 offset, as `selectionStart`.
//
// The load of this module also gives the reader of PromQL to `sqlscan.js` (7.19): the name scan of the editor then reads
// the strings, the macros and the placeholders of a PromQL text. A PromQL comment hides its placeholders from this reader.

import { KIND, lexPromql } from "../../promql_lex.js";
import { setPromqlReader } from "../../sqlscan.js";
import { MAX_AST_DEPTH, MAX_AST_INPUT_BYTES, MAX_AST_NODES, TOKEN, node } from "./nodes.js";

/** The types of a node of a PromQL tree (10.3c). */
export const PROMQL_NODE = Object.freeze({
  SCRIPT: "script",
  PAREN: "paren",
  CALL: "call",
  ARRAY: "array",
  SELECTOR: "selector",
  COMMENT: "comment",
  ERROR: "error",
});

// The kind of a token of the common stream for each kind of `lexPromql`.
const KIND_MAP = Object.freeze({
  [KIND.BLANK]: TOKEN.BLANK,
  [KIND.COMMENT]: TOKEN.COMMENT,
  [KIND.STRING]: TOKEN.STRING,
  [KIND.RAW]: TOKEN.STRING,
  [KIND.NUMBER]: TOKEN.NUMBER,
  [KIND.WORD]: TOKEN.WORD,
  [KIND.OPERATOR]: TOKEN.OPERATOR,
  [KIND.PUNCT]: TOKEN.PUNCT,
  [KIND.MACRO]: TOKEN.MACRO,
  [KIND.PLACEHOLDER]: TOKEN.VARIABLE,
  [KIND.UNKNOWN]: TOKEN.OTHER,
});

/**
 * Cuts a text into tokens with no gap. A token has `kind` (a value of `TOKEN`), `start`, `end` and `closed`.
 * A string, a raw string and a comment that the text ends before it closes have `closed: false`.
 * A string and a raw string have the kind `string`. A macro is `$__name` or `${__name}`. A variable is `$name`, `${name}` or
 * `${name:format}`. A byte that no rule of 7.52 reads has the kind `other`.
 * The token objects are the objects of `lexPromql` with a new kind. The call never throws.
 * After a fault of the lexer the result is one `other` token that covers the text.
 */
export function tokensPromql(text) {
  const s = String(text ?? "");
  try {
    const lex = lexPromql(s);
    for (const t of lex) t.kind = KIND_MAP[t.kind] ?? TOKEN.OTHER;
    return lex;
  } catch {
    return s.length > 0 ? [{ kind: TOKEN.OTHER, start: 0, end: s.length, closed: true }] : [];
  }
}

// The type of an open bracket or a closer, by its code: 0 for ( and ), 1 for [ and ], 2 for { and }. -1 for another unit.
function bracketType(c) {
  if (c === 40 || c === 41) return 0;
  if (c === 91 || c === 93) return 1;
  if (c === 123 || c === 125) return 2;
  return -1;
}

const NODE_OF_TYPE = [PROMQL_NODE.PAREN, PROMQL_NODE.ARRAY, PROMQL_NODE.SELECTOR];

// The offsets of the line feeds of the text, in order.
function lineFeeds(s) {
  const out = [];
  for (let at = s.indexOf("\n"); at >= 0; at = s.indexOf("\n", at + 1)) out.push(at);
  return out;
}

// True when a line feed is in [start, end): the node spans two lines or more. `feeds` is sorted: binary search.
function spansLines(feeds, start, end) {
  let lo = 0;
  let hi = feeds.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (feeds[mid] < start) lo = mid + 1;
    else hi = mid;
  }
  return lo < feeds.length && feeds[lo] < end;
}

// The UTF-16 offset where the text passes the cap of the input in UTF-8 bytes, or -1 when it stays within the cap.
function overCap(s) {
  if (s.length * 3 <= MAX_AST_INPUT_BYTES) return -1;
  if (!/[^\x00-\x7f]/.test(s)) return s.length <= MAX_AST_INPUT_BYTES ? -1 : MAX_AST_INPUT_BYTES;
  return overCapSlow(s);
}

function overCapSlow(s) {
  let bytes = 0;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    if (c < 0x80) bytes += 1;
    else if (c < 0x800) bytes += 2;
    else if (c >= 0xd800 && c <= 0xdbff && i + 1 < s.length) {
      bytes += 4;
      i += 1;
    } else bytes += 3;
    if (bytes > MAX_AST_INPUT_BYTES) return i;
  }
  return -1;
}

/**
 * Parses a PromQL text into a tree (10.3c). `tokens` is the token list of the text when the caller has it already.
 * The result is `{ root, tokens, capped }`. `root` is a `script` node that spans the whole text. `capped` is null, or
 * `{ reason, at }` with the reason `too_large`, `too_deep` or `too_many_nodes` (nodes.js).
 * The nodes are `paren` (`(` and `)`), `call` (a word that touches its `(`, with `name`), `array` (`[` and `]`),
 * `selector` (`{` and `}`), `comment` and `error`. A bracket node has `open` and `close` (the offsets of the brackets),
 * and `foldable` when the two brackets are on two lines or more. A bracket node that the text does not close has no
 * `close` and has `error` equal to `unclosed`. A closer with no opener is an `error` node with `error` equal to `unmatched`.
 * A string or a raw string that the text ends before it closes is an `error` node with `error` equal to `unclosed`.
 * A bracket in a string, a raw string or a comment is not code, so it is in no node.
 * The call never throws. The tokens of the result always cover the text. The tree is never a security check.
 */
export function parsePromql(text, tokens = null) {
  const s = String(text ?? "");
  const over = overCap(s);
  if (over >= 0) {
    return { root: node(PROMQL_NODE.SCRIPT, 0, s.length), tokens: tokens || [{ kind: TOKEN.OTHER, start: 0, end: s.length, closed: true }], capped: { reason: "too_large", at: over } };
  }
  const toks = tokens || tokensPromql(s);
  try {
    return build(s, toks);
  } catch {
    // A fault of the builder is a bug. The tree is not a check, so the editor gets an empty tree and goes on.
    return { root: node(PROMQL_NODE.SCRIPT, 0, s.length), tokens: toks, capped: null };
  }
}

// The builder: one pass over the tokens with an explicit stack of the open bracket nodes.
function build(s, tokens) {
  const feeds = lineFeeds(s);
  const root = node(PROMQL_NODE.SCRIPT, 0, s.length);
  // The open bracket nodes, from the outer one to the inner one, and their types. `counts` has the number of open nodes of each type.
  const stack = [];
  const types = [];
  const counts = [0, 0, 0];
  let capped = null;
  let nodes = 1;
  let lastEnd = 0;
  let top = root;
  const add = (child) => {
    if (++nodes > MAX_AST_NODES) {
      capped = { reason: "too_many_nodes", at: child.start };
      return false;
    }
    top.children.push(child);
    return true;
  };
  // Ends the open node on the top of the stack with no closer.
  const popUnclosed = () => {
    const nd = stack.pop();
    types.pop();
    counts[bracketType(s.charCodeAt(nd.open))] -= 1;
    nd.error = "unclosed";
    nd.end = Math.max(nd.open + 1, lastEnd);
    top = stack.length ? stack[stack.length - 1] : root;
  };
  for (let i = 0; i < tokens.length && capped === null; i++) {
    const t = tokens[i];
    if (t.kind === TOKEN.BLANK) continue;
    if (t.kind === TOKEN.COMMENT) {
      if (!add({ type: PROMQL_NODE.COMMENT, start: t.start, end: t.end, children: [], style: "line" })) break;
    } else if (t.kind === TOKEN.STRING && !t.closed) {
      if (!add({ type: PROMQL_NODE.ERROR, start: t.start, end: t.end, children: [], error: "unclosed" })) break;
    } else if (t.kind === TOKEN.PUNCT && t.end - t.start === 1) {
      const c = s.charCodeAt(t.start);
      const type = bracketType(c);
      if (type >= 0 && (c === 40 || c === 91 || c === 123)) {
        if (stack.length >= MAX_AST_DEPTH) {
          capped = { reason: "too_deep", at: t.start };
          break;
        }
        const prev = i > 0 ? tokens[i - 1] : null;
        const call = type === 0 && prev !== null && prev.kind === TOKEN.WORD;
        const nd = { type: call ? PROMQL_NODE.CALL : NODE_OF_TYPE[type], start: call ? prev.start : t.start, end: t.end, children: [], open: t.start };
        if (call) nd.name = s.slice(prev.start, prev.end);
        if (!add(nd)) break;
        stack.push(nd);
        types.push(type);
        counts[type] += 1;
        top = nd;
      } else if (type >= 0) {
        if (counts[type] > 0) {
          // Each opener above the match has no closer.
          while (types[types.length - 1] !== type) popUnclosed();
          const nd = stack.pop();
          types.pop();
          counts[type] -= 1;
          nd.close = t.start;
          nd.end = t.end;
          if (spansLines(feeds, nd.open, t.start)) nd.foldable = true;
          top = stack.length ? stack[stack.length - 1] : root;
        } else if (!add({ type: PROMQL_NODE.ERROR, start: t.start, end: t.end, children: [], error: "unmatched" })) break;
      }
    }
    lastEnd = t.end;
  }
  while (stack.length) popUnclosed();
  // A cap stops the build: the open nodes end at the token that stopped it. The tokens stay complete.
  return { root, tokens, capped };
}

// The words that PromQL reads as keywords: the set operators, the modifiers of a binary operation and of an aggregation, `bool`,
// `offset` and `atan2`.
const KEYWORDS = new Set(["and", "or", "unless", "by", "without", "on", "ignoring", "group_left", "group_right", "bool", "offset", "atan2"]);

// A placeholder inside a string: the forms of 7.6. The colours show it as a variable, in a matcher value or not.
const IN_STRING = /\$(?:\{[A-Za-z0-9_]+(?::[A-Za-z0-9_]+)?\}|[A-Za-z0-9_]+)/g;

/**
 * The coloured spans of a PromQL text (7.52, 10.3): a list of `{ start, end, kind }` in the order of the text. The spans do not
 * overlap. A part of the text that no span covers has no colour. The kinds are `str` (a string and a raw string), `com`
 * (a comment), `num` (a number and a duration), `kw` (a keyword), `fn` (a word that touches its `(`) and `var` (a macro and a
 * placeholder, also inside a string). The call never throws: a fault gives an empty list.
 */
export function promqlSpans(text) {
  const s = String(text ?? "");
  const out = [];
  try {
    const lex = lexPromql(s);
    for (let i = 0; i < lex.length; i++) {
      const t = lex[i];
      switch (t.kind) {
        case KIND.COMMENT:
          out.push({ start: t.start, end: t.end, kind: "com" });
          break;
        case KIND.NUMBER:
          out.push({ start: t.start, end: t.end, kind: "num" });
          break;
        case KIND.MACRO:
        case KIND.PLACEHOLDER:
          out.push({ start: t.start, end: t.end, kind: "var" });
          break;
        case KIND.WORD: {
          const next = lex[i + 1];
          if (next && next.kind === KIND.PUNCT && s.charCodeAt(next.start) === 40) out.push({ start: t.start, end: t.end, kind: "fn" });
          else if (KEYWORDS.has(s.slice(t.start, t.end))) out.push({ start: t.start, end: t.end, kind: "kw" });
          break;
        }
        case KIND.STRING:
        case KIND.RAW: {
          let at = t.start;
          if (s.indexOf("$", t.start) >= 0 && s.indexOf("$", t.start) < t.end) {
            IN_STRING.lastIndex = t.start;
            for (let m = IN_STRING.exec(s); m && m.index < t.end; m = IN_STRING.exec(s)) {
              const stop = Math.min(m.index + m[0].length, t.end);
              if (m.index > at) out.push({ start: at, end: m.index, kind: "str" });
              out.push({ start: m.index, end: stop, kind: "var" });
              at = stop;
            }
          }
          if (t.end > at) out.push({ start: at, end: t.end, kind: "str" });
          break;
        }
        default:
          break;
      }
    }
  } catch {
    return [];
  }
  return out;
}

/**
 * The segments of a PromQL text that can hold a placeholder, for the name scan (7.19): `[{ text, at }]`. They are each string
 * and raw string, and each macro and placeholder token. A comment gives no segment. The call never throws.
 */
export function promqlSegments(text) {
  const s = String(text ?? "");
  const out = [];
  try {
    for (const t of lexPromql(s)) {
      if (t.kind === KIND.STRING || t.kind === KIND.RAW || t.kind === KIND.MACRO || t.kind === KIND.PLACEHOLDER) out.push({ text: s.slice(t.start, t.end), at: t.start });
    }
  } catch {
    return [];
  }
  return out;
}

setPromqlReader(promqlSegments);
