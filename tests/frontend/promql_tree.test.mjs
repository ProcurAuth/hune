// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-131 (16.10a, 10.3c): the tree of a PromQL text. The node types `paren`, `call`, `array`, `selector`, `comment` and `error`, the
// folds, the bracket pair, an open bracket, an unmatched bracket, the caps, and the time of a text of 262,144 bytes.
// The tree is never a security check: no test here reads it as one.
import { test } from "node:test";
import { timingTest } from "./timing.mjs";
import assert from "node:assert/strict";
import { MAX_AST_DEPTH, MAX_AST_INPUT_BYTES, MAX_AST_NODES, TOKEN, utf8Length, walk } from "../../web/js/editor/ast/nodes.js";
import { PROMQL_NODE, parsePromql, promqlSegments, promqlSpans, tokensPromql } from "../../web/js/editor/ast/tokens_promql.js";
import { blockAt, bracketPartner, folds } from "../../web/js/editor/ast/structure.js";

const KINDS = new Set(Object.values(TOKEN));

// The nodes of a result as `[type, text]`, in document order, root excluded.
function listing(text, result) {
  const out = [];
  walk(result.root, (n) => {
    if (n !== result.root) out.push([n.type, text.slice(n.start, n.end)]);
  });
  return out;
}

const types = (result) => {
  const out = [];
  walk(result.root, (n) => out.push(n.type));
  return out.slice(1);
};

function assertCovers(text, tokens) {
  let at = 0;
  for (const t of tokens) {
    assert.equal(t.start, at, `gap or overlap at ${at}`);
    assert.ok(t.end > t.start, `empty token at ${at}`);
    assert.ok(KINDS.has(t.kind), t.kind);
    assert.equal(typeof t.closed, "boolean");
    at = t.end;
  }
  assert.equal(at, text.length);
}

test("FE-131: the tokens of a PromQL text have the kinds of the common stream and cover the text", () => {
  const text = 'sum(rate(x{a="b", c=`d`}[$__rate_interval])) + ${v:csv} # c\n;';
  const tokens = tokensPromql(text);
  assertCovers(text, tokens);
  const compact = tokens.filter((t) => t.kind !== TOKEN.BLANK).map((t) => `${t.kind}:${text.slice(t.start, t.end)}`);
  assert.deepEqual(compact, [
    "word:sum", "punct:(", "word:rate", "punct:(", "word:x", "punct:{", "word:a", "operator:=", 'string:"b"', "punct:,", "word:c", "operator:=", "string:`d`", "punct:}",
    "punct:[", "macro:$__rate_interval", "punct:]", "punct:)", "punct:)", "operator:+", "variable:${v:csv}", "comment:# c", "other:;",
  ]);
  assert.deepEqual(tokensPromql(""), []);
  assert.equal(tokensPromql('"a')[0].closed, false);
  assert.equal(tokensPromql("`a")[0].closed, false);
});

test("FE-131: the nodes paren, call, array and selector, and the comment", () => {
  const text = 'sum by (job) (rate(http_requests_total{code!="500"}[5m])) # note';
  const r = parsePromql(text);
  assert.equal(r.capped, null);
  assert.equal(r.root.type, PROMQL_NODE.SCRIPT);
  assert.equal(r.root.start, 0);
  assert.equal(r.root.end, text.length);
  assert.deepEqual(listing(text, r), [
    ["paren", "(job)"],
    ["paren", '(rate(http_requests_total{code!="500"}[5m]))'],
    ["call", 'rate(http_requests_total{code!="500"}[5m])'],
    ["selector", '{code!="500"}'],
    ["array", "[5m]"],
    ["comment", "# note"],
  ]);
  const call = r.root.children[1].children[0];
  assert.equal(call.name, "rate");
  assert.equal(call.open, text.indexOf("(rate") + 5);
  assert.equal(call.close, text.indexOf("[5m])") + 4);
  assert.equal(r.root.children[0].name, undefined);
});

test("FE-131: a call is a word that touches its bracket: `by (x)` is a paren and `by(x)` is a call", () => {
  assert.deepEqual(types(parsePromql("f(x)")), ["call"]);
  assert.deepEqual(types(parsePromql("f (x)")), ["paren"]);
  assert.deepEqual(types(parsePromql("f\n(x)")), ["paren"]);
  assert.deepEqual(types(parsePromql("(x)")), ["paren"]);
  assert.deepEqual(types(parsePromql("1(x)")), ["paren"]);
  assert.deepEqual(types(parsePromql("$__interval(x)")), ["paren"]);
  assert.deepEqual(types(parsePromql("x[5m](y)")), ["array", "paren"]);
});

test("FE-131: a bracket in a string, a raw string or a comment is not code", () => {
  const text = 'x{a="(", b=`[`, c=\'{\'} # ( [ {\n)';
  const r = parsePromql(text);
  assert.deepEqual(types(r), ["selector", "comment", "error"]);
  assert.equal(r.root.children[2].error, "unmatched");
  assert.equal(r.root.children[2].start, text.length - 1);
});

test("FE-131: an open bracket, an unmatched bracket and an open string give nodes with an error", () => {
  const open = parsePromql("sum(rate(x[5m]");
  assert.deepEqual(types(open), ["call", "call", "array"]);
  const outer = open.root.children[0];
  assert.equal(outer.error, "unclosed");
  assert.equal(outer.close, undefined);
  assert.equal(outer.children[0].error, "unclosed");
  assert.equal(outer.children[0].children[0].error, undefined);
  assert.equal(outer.end, "sum(rate(x[5m]".length);
  // A closer pops the openers above its opener: they have no closer.
  const skip = parsePromql("(a [ b )");
  assert.deepEqual(types(skip), ["paren", "array"]);
  assert.equal(skip.root.children[0].close, 7);
  assert.equal(skip.root.children[0].children[0].error, "unclosed");
  assert.equal(skip.root.children[0].children[0].end, 6);
  // A closer with no opener of its kind is an error node.
  const lone = parsePromql("a ) ] } b");
  assert.deepEqual(listing("a ) ] } b", lone), [["error", ")"], ["error", "]"], ["error", "}"]]);
  assert.ok(lone.root.children.every((n) => n.error === "unmatched"));
  // A closer of another kind does not close an opener: `(]` keeps the paren open.
  const wrong = parsePromql("(]");
  assert.deepEqual(types(wrong), ["paren", "error"]);
  assert.equal(wrong.root.children[0].error, "unclosed");
  // An open string and an open raw string are error nodes.
  const str = parsePromql('up{a="b');
  assert.deepEqual(types(str), ["selector", "error"]);
  assert.equal(str.root.children[0].children[0].error, "unclosed");
  assert.equal(parsePromql("`a").root.children[0].error, "unclosed");
});

test("FE-131: the folds of ( [ and { on two lines, in the order of the text", () => {
  const text = 'sum by (job) (\n  rate(x{\n    a="b",\n  }[\n5m]) # c\n)\n';
  const r = parsePromql(text);
  const f = folds(r, text);
  assert.equal(f.total, 4);
  assert.equal(f.truncated, false);
  assert.deepEqual(f.items.map((x) => [x.type, x.name, text[x.open], text[x.close]]), [["paren", "", "(", ")"], ["call", "rate", "(", ")"], ["selector", "", "{", "}"], ["array", "", "[", "]"]]);
  assert.deepEqual(f.items.map((x) => [x.line, x.endLine, x.lines]), [[0, 5, 6], [1, 4, 4], [1, 3, 3], [3, 4, 2]]);
  assert.ok(f.items.every((x) => x.node.foldable === true));
  // A node on one line does not fold, and an open bracket does not fold.
  assert.equal(folds(parsePromql("rate(x[5m])"), "rate(x[5m])").total, 0);
  assert.equal(folds(parsePromql("f(\nx"), "f(\nx").total, 0);
  assert.equal(parsePromql("f(x)").root.children[0].foldable, undefined);
});

test("FE-131: the bracket pair at the caret", () => {
  const text = "rate(x{a=\"b\"}[5m])";
  const r = parsePromql(text);
  const at = (c) => text.indexOf(c);
  // After the open bracket of the call, the pair is the close bracket.
  assert.deepEqual(bracketPartner(r, at("(") + 1), { at: at("("), partner: text.length - 1, side: "open", matched: true });
  assert.deepEqual(bracketPartner(r, text.length), { at: text.length - 1, partner: at("("), side: "close", matched: true });
  const brace = bracketPartner(r, at("{") + 1);
  assert.deepEqual([brace.at, brace.partner, brace.side], [at("{"), at("}"), "open"]);
  const square = bracketPartner(r, at("[") + 1);
  assert.deepEqual([square.at, square.partner], [at("["), at("]")]);
  assert.equal(bracketPartner(r, -1), null);
  assert.equal(bracketPartner(r, text.length + 1), null);
  // A bracket with no partner.
  const open = "f(x";
  assert.deepEqual(bracketPartner(parsePromql(open), 2), { at: 1, partner: null, side: "open", matched: false });
  const lone = "x)";
  assert.deepEqual(bracketPartner(parsePromql(lone), 2), { at: 1, partner: null, side: "lone", matched: false });
  // A bracket in a string is no bracket.
  assert.equal(bracketPartner(parsePromql('"("'), 2), null);
  // A PromQL text has no current block.
  assert.equal(blockAt(r, 3, text), null);
});

test("FE-131: each bracket that is code is in exactly one node or in an unmatched error node, in 500 random texts", () => {
  const pieces = ["(", ")", "[", "]", "{", "}", "a", " ", "\n", '"', "'", "`", "#", "x(", "$__i", "1", ","];
  let seed = 424242;
  const next = () => {
    seed = (seed * 1103515245 + 12345) & 0x7fffffff;
    return seed;
  };
  for (let i = 0; i < 500; i++) {
    let text = "";
    const length = next() % 30;
    for (let k = 0; k < length; k++) text += pieces[next() % pieces.length];
    const r = parsePromql(text);
    assertCovers(text, r.tokens);
    const code = new Set(r.tokens.filter((t) => t.kind === TOKEN.PUNCT && "()[]{}".includes(text[t.start])).map((t) => t.start));
    const seen = new Map();
    const mark = (at) => seen.set(at, (seen.get(at) || 0) + 1);
    walk(r.root, (n) => {
      if (n === r.root) return;
      assert.ok(n.start >= r.root.start && n.end <= r.root.end && n.end >= n.start);
      for (const c of n.children) assert.ok(c.start >= n.start && c.end <= n.end, `child outside its node in ${JSON.stringify(text)}`);
      if (typeof n.open === "number") mark(n.open);
      if (typeof n.close === "number") mark(n.close);
      if (n.type === "error" && n.error === "unmatched") mark(n.start);
    });
    assert.deepEqual([...seen.keys()].sort((a, b) => a - b), [...code].sort((a, b) => a - b), JSON.stringify(text));
    assert.ok([...seen.values()].every((v) => v === 1), JSON.stringify(text));
  }
});

test("FE-131: the caps are the caps of nodes.js", () => {
  const nest = (d) => `${"(".repeat(d)}1${")".repeat(d)}`;
  assert.equal(parsePromql(nest(MAX_AST_DEPTH)).capped, null);
  const deep = parsePromql(nest(MAX_AST_DEPTH + 1));
  assert.equal(deep.capped.reason, "too_deep");
  assert.equal(deep.capped.at, MAX_AST_DEPTH);
  assert.equal(deep.root.end, nest(MAX_AST_DEPTH + 1).length);
  assertCovers(nest(MAX_AST_DEPTH + 1), deep.tokens);
  assert.equal(parsePromql("f(".repeat(129)).capped.reason, "too_deep");
  assert.equal(parsePromql("[".repeat(129)).capped.reason, "too_deep");
  assert.equal(parsePromql("{".repeat(129)).capped.reason, "too_deep");
  assert.equal(parsePromql("(".repeat(300000).slice(0, 200000)).capped.reason, "too_deep");
  // The nodes.
  const many = "()".repeat(MAX_AST_NODES);
  assert.ok(many.length <= MAX_AST_INPUT_BYTES);
  const r = parsePromql(many);
  assert.equal(r.capped.reason, "too_many_nodes");
  let count = 0;
  walk(r.root, () => { count += 1; });
  assert.ok(count <= MAX_AST_NODES, `${count} nodes`);
  assert.equal(parsePromql("()".repeat(MAX_AST_NODES - 1)).capped, null);
  // The input.
  const exact = "x".padEnd(MAX_AST_INPUT_BYTES, " ");
  assert.equal(parsePromql(exact).capped, null);
  const over = parsePromql(`${exact} `);
  assert.equal(over.capped.reason, "too_large");
  assert.equal(over.capped.at, MAX_AST_INPUT_BYTES);
  assert.equal(over.root.type, "script");
  assert.deepEqual(over.root.children, []);
  assertCovers(`${exact} `, over.tokens);
  const wide = `up{a="${"\u{1F600}".repeat(65600)}"}`;
  assert.ok(utf8Length(wide) > MAX_AST_INPUT_BYTES);
  assert.equal(parsePromql(wide).capped.reason, "too_large");
  assert.equal(folds(deep, nest(MAX_AST_DEPTH + 1)).total, 0);
});

timingTest("FE-131: the parse of a text of 262,144 bytes takes 100 ms or less (the least of seven runs)", () => {
  // The least of the runs, as the tests of the other dialects do: a loaded runner does not fail it. The target is 50 ms (10.3c).
  const line = 'sum by (instance) (\n  rate(http_requests_total{job=~"$job", code!="500"}[$__rate_interval])\n) # c\n';
  const text = line.repeat(Math.floor(MAX_AST_INPUT_BYTES / line.length));
  assert.ok(utf8Length(text) <= MAX_AST_INPUT_BYTES);
  let best = Infinity;
  let result;
  for (let i = 0; i < 7; i++) {
    const t0 = performance.now();
    result = parsePromql(text);
    const f = folds(result, text);
    best = Math.min(best, performance.now() - t0);
    assert.equal(result.capped, null);
    assert.ok(f.total > 0);
  }
  assert.ok(best <= 100, `least ${best} ms`);
  assertCovers(text, result.tokens);
});

test("FE-131: a tree that the caller gives tokens for uses them, and the call never throws", () => {
  const text = "f(x)";
  const tokens = tokensPromql(text);
  assert.equal(parsePromql(text, tokens).tokens, tokens);
  for (const bad of [null, undefined, 5, {}]) assert.doesNotThrow(() => parsePromql(bad));
  assert.equal(parsePromql(null).root.end, 0);
});

test("FE-131: the colours of a PromQL text: strings, comments, numbers, words, macros and placeholders", () => {
  const text = 'sum by (job) (rate(x{a=~"$job-${env}", b=`c`}[$__rate_interval] offset 5m)) # $v\n';
  const spans = promqlSpans(text);
  const shown = spans.map((s) => `${s.kind}:${text.slice(s.start, s.end)}`);
  assert.deepEqual(shown, [
    "kw:by", "fn:rate", 'str:"', "var:$job", "str:-", "var:${env}", 'str:"', "str:`c`", "var:$__rate_interval", "kw:offset", "num:5m", "com:# $v",
  ]);
  let at = 0;
  for (const s of spans) {
    assert.ok(s.start >= at && s.end > s.start, "spans in order, with no overlap");
    at = s.end;
  }
  assert.deepEqual(promqlSpans(""), []);
  assert.deepEqual(promqlSpans("plain_metric"), []);
  assert.deepEqual(promqlSpans("up and down").map((s) => s.kind), ["kw"]);
  assert.deepEqual(promqlSpans('"a\\"$x"').map((s) => s.kind), ["str", "var", "str"]);
});

test("FE-131: the colours follow the lexer on a string that holds a quote mark of the other kind", () => {
  const spans = promqlSpans(`x{a="it's # not a comment", b='say "hi"'}`);
  assert.deepEqual(spans.map((s) => s.kind), ["str", "str"]);
});

test("FE-131: the segments of the name scan are the strings, the macros and the placeholders, and no comment", () => {
  const text = 'x{a="$v"} + $w + $__interval # $c';
  assert.deepEqual(promqlSegments(text).map((s) => s.text), ['"$v"', "$w", "$__interval"]);
  for (const s of promqlSegments(text)) assert.equal(text.slice(s.at, s.at + s.text.length), s.text);
});
