// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-130 (16.10a): the lexer of PromQL of the page (7.52) gives the tokens of the lexer of the server.
// The shared vectors are tests/fixtures/promql-lex-vectors.json: an array of `{ "text": ..., "tokens": "WPWOSP" }` in the letters of
// 7.52, which the Rust test of the server reads too. While the file does not exist in the repository, the test runs the table of 7.52
// and the vectors below, which hold the same rules.
import { test } from "node:test";
import { timingTest } from "./timing.mjs";
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { KIND, lexPromql, tokenLetters } from "../../web/js/promql_lex.js";

const SHARED = new URL("../fixtures/promql-lex-vectors.json", import.meta.url);

// The table of 7.52.
const TABLE = [
  ['up{job="api"}', "WPWOSP"],
  ["rate(x[5m])", "WPWPNPP"],
  ["a # c\nb", "W_L_W"],
  ['"a\\"b"', "S"],
  ["'it\\'s'", "S"],
  ["`a\\`", "R"],
  ['"a\n"', "s_s"],
  ['x{a=~"$v"}', "WPWOSP"],
  ["$v", "V"],
  ["[$__interval]", "PMP"],
  ["a:b:c", "W"],
  ["[5m:1m]", "PNPNP"],
  ["1e-3", "N"],
  ["0x1e-3", "NON"],
  ["a != b", "W_O_W"],
  ["a !b", "W_UW"],
  ["a ;", "W_U"],
  ["x ", "WU"],
];

// The vectors of the other rules of 7.52. Where the table of 7.52 has no row, these rows are the reading of the rule.
const MORE = [
  ["", ""],
  [" \t\r\n", "_"],
  [" ", "U"],
  ["# up", "L"],
  ["# up\r\nb", "L_W"],
  ["'a'", "S"],
  ["'a", "s"],
  ['"a\\', "s"],
  ['"a\\"', "s"],
  ["`a\nb`", "R"],
  ["`a\nb", "r"],
  ["`", "r"],
  ["5m", "N"],
  ["1h30m", "N"],
  [".5", "N"],
  ["1.5e+3", "N"],
  ["1e5-3", "NON"],
  ["0X1E+3", "NON"],
  ["1_000", "N"],
  [".", "U"],
  ["a.b", "WUW"],
  ["_a1:b", "W"],
  [":a", "PW"],
  ["== != =~ !~ <= >=", "O_O_O_O_O_O"],
  ["= < > + - * / % ^ @", "O_O_O_O_O_O_O_O_O_O"],
  ["a==b", "WOW"],
  ["a=~b", "WOW"],
  ["a=!b", "WOUW"],
  ["!", "U"],
  ["!!", "UU"],
  ["<=>", "OO"],
  ["()[]{},:", "PPPPPPPP"],
  ["$a", "V"],
  ["${a}", "V"],
  ["${a:csv}", "V"],
  ["$1", "V"],
  ["$a1_", "V"],
  ["$__", "M"],
  ["$__a", "M"],
  ["${__a}", "M"],
  ["${__a:csv}", "M"],
  ["$_a", "V"],
  ["$", "U"],
  ["$ a", "U_W"],
  ["$-", "UO"],
  ["${", "U"],
  ["${}", "UP"],
  ["${a", "UW"],
  ["${a:}", "UWP"],
  ["${a:zz}", "UWP"],
  ["${a:CSV}", "UWP"],
  ["${a:date}", "UWP"],
  ["$a.b", "VUW"],
  ["rate(x[$__rate_interval])", "WPWPMPP"],
  ['x{a="1",b!="2"}', "WPWOSPWOSP"],
  ["\\", "U"],
  ["?", "U"],
  [";", "U"],
  ["éa", "UW"],
  ["\u{1F600}", "U"],
  ["a\u{1F600}b", "WUW"],
];

// The places of a string (7.52): the value of the `matcher` member for each string and raw string, in the order of the text.
const PLACES = [
  ['up{job="api"}', [true]],
  ["up{job='api'}", [true]],
  ["up{job=`api`}", [true]],
  ['up{job!="api"}', [true]],
  ['up{job=~"api"}', [true]],
  ['up{job!~"api"}', [true]],
  ['up{job=="api"}', [false]],
  ['up{job<="api"}', [false]],
  ['up{job="a", env="b"}', [true, true]],
  ['up{"job"="a"}', [false, true]],
  ['{"up"}', [false]],
  ['"up"', [false]],
  ['up == "a"', [false]],
  ['x = "a"', [false]],
  ['label_replace(x, "a", "$1", "b", "(.*)")', [false, false, false, false]],
  ['f(up{job="a"}, "b")', [true, false]],
  ['up{job=\n# c\n"a"}', [true]],
  ['up{job= # c\n "a"}', [true]],
  ['up{job=,"a"}', [false]],
  ['up{job="a"}["b"]', [true, false]],
  ['up[{job="a"}]', [true]],
  ['up[5m] == "a"', [false]],
  ['{a="b"}{c="d"}', [true, true]],
  ['{a=("b")}', [false]],
  ['{a="b"} + ("c")', [true, false]],
  ['{a=~"b" {c="d"}', [true, true]],
  ['{ ( a="b" ) }', [false]],
  ['x{a="b" ', [true]],
  ['{a="b', [true]],
  ['{a=`b', [true]],
];

function load() {
  if (existsSync(SHARED)) return JSON.parse(readFileSync(SHARED, "utf8")).map((v) => [v.text, v.tokens]);
  return [...TABLE, ...MORE];
}

const vectors = load();

// The tokens cover the text with no gap, no token is empty, and `closed` and `matcher` are booleans.
function assertCovers(text, tokens) {
  let at = 0;
  for (const t of tokens) {
    assert.equal(t.start, at, `gap or overlap at ${at} in ${JSON.stringify(text)}`);
    assert.ok(t.end > t.start, `empty token at ${at} in ${JSON.stringify(text)}`);
    assert.equal(typeof t.closed, "boolean");
    assert.equal(typeof t.matcher, "boolean");
    assert.ok(Object.values(KIND).includes(t.kind), t.kind);
    at = t.end;
  }
  assert.equal(at, text.length, `the tokens stop at ${at} of ${text.length}`);
  assert.equal(tokens.map((t) => text.slice(t.start, t.end)).join(""), text);
}

test("FE-130: the vector file or the table has the form that the test reads", () => {
  assert.ok(vectors.length >= TABLE.length);
  for (const [text, letters] of vectors) {
    assert.equal(typeof text, "string");
    assert.match(letters, /^[_LSsRrNWOPVMU]*$/);
  }
});

test("FE-130: each row of the table of 7.52 gives its tokens", () => {
  for (const [text, letters] of TABLE) assert.equal(tokenLetters(lexPromql(text)), letters, JSON.stringify(text));
});

test("FE-130: each vector gives its letters and its tokens, joined in order, give the text again", () => {
  for (const [text, letters] of vectors) {
    const tokens = lexPromql(text);
    assert.equal(tokenLetters(tokens), letters, JSON.stringify(text));
    assertCovers(text, tokens);
  }
});

test("FE-130: the places of a string follow the bracket and the operator of the matcher", () => {
  for (const [text, places] of PLACES) {
    const tokens = lexPromql(text);
    assertCovers(text, tokens);
    const found = tokens.filter((t) => t.kind === KIND.STRING || t.kind === KIND.RAW).map((t) => t.matcher);
    assert.deepEqual(found, places, JSON.stringify(text));
    // A token that is no string is never a matcher value.
    assert.ok(tokens.every((t) => t.matcher === false || t.kind === KIND.STRING || t.kind === KIND.RAW));
  }
});

test("FE-130: each vector with places gives the places of the shared file, as the lexer of the server", () => {
  if (!existsSync(SHARED)) return;
  const rows = JSON.parse(readFileSync(SHARED, "utf8")).filter((v) => typeof v.places === "string");
  assert.ok(rows.length > 0);
  for (const { text, places } of rows) {
    const found = lexPromql(text)
      .filter((t) => t.kind === KIND.STRING || t.kind === KIND.RAW)
      .map((t) => (t.matcher ? "M" : "O"))
      .join("");
    assert.equal(found, places, JSON.stringify(text));
  }
});

test("FE-130: a string and a comment keep the characters that look like code", () => {
  const text = 'a{b="c#d}", e=`f"g`} # h{';
  const tokens = lexPromql(text);
  assert.equal(tokenLetters(tokens), "WP" + "W" + "O" + "S" + "P" + "_" + "W" + "O" + "R" + "P" + "_" + "L");
  assertCovers(text, tokens);
  const comment = tokens[tokens.length - 1];
  assert.equal(text.slice(comment.start, comment.end), "# h{");
});

test("FE-130: a macro and a placeholder in a string or in a comment are no token of their own", () => {
  assert.equal(tokenLetters(lexPromql('x{a="$v ${w} $__interval"}')), "WPWOSP");
  assert.equal(tokenLetters(lexPromql("x # $v $__interval")), "W_L");
});

test("FE-130: the open string and the open raw string have closed false, the others true", () => {
  for (const [text, closed] of [['"a"', true], ['"a', false], ["'a'", true], ["'a", false], ["`a`", true], ["`a", false]]) {
    const t = lexPromql(text)[0];
    assert.equal(t.closed, closed, text);
    assert.equal(t.end, text.length);
  }
  assert.equal(lexPromql('"a\nb"')[0].end, 2);
});

test("FE-130: a Unicode space is unknown, and a character outside the BMP is one token", () => {
  assert.equal(tokenLetters(lexPromql("a b c")), "WUWUW");
  const tokens = lexPromql("\u{1F600}");
  assert.equal(tokens.length, 1);
  assert.equal(tokens[0].end, 2);
});

test("FE-130: 1,000 random texts are covered with no gap and never throw", () => {
  const pieces = ['"', "'", "`", "\\", "#", "$", "${", "}", "{", "(", ")", "[", "]", ",", ":", "=", "!", "~", "<", ">", "+", "-", "*", "/", "%", "^", "@",
    " ", "\n", "\r", "\t", "a", "Z", "_", "0", "9", ".", "e", "E", "x", "__", "$__interval", "${v}", "${v:csv}", "$v", " ", "é", "\u{1F600}", "5m", "up", "job"];
  let seed = 20260101;
  const next = () => {
    seed = (seed * 1103515245 + 12345) & 0x7fffffff;
    return seed;
  };
  for (let i = 0; i < 1000; i++) {
    let text = "";
    const length = next() % 40;
    for (let k = 0; k < length; k++) text += pieces[next() % pieces.length];
    assertCovers(text, lexPromql(text));
  }
});

timingTest("FE-130: the lexer reads a text of 262,144 bytes in a short time (the least of seven runs)", () => {
  const line = 'sum by (instance) (rate(http_requests_total{job=~"$job", code!="500"}[$__rate_interval])) # c\n';
  const text = line.repeat(Math.floor(262144 / line.length));
  let best = Infinity;
  for (let i = 0; i < 7; i++) {
    const t0 = performance.now();
    const tokens = lexPromql(text);
    best = Math.min(best, performance.now() - t0);
    assert.equal(tokens[tokens.length - 1].end, text.length);
  }
  assert.ok(best < 100, `least ${best} ms`);
});
