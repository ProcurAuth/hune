// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-140: the lexer of the dialect `mysql` of the page (7.61) gives the same tokens as the lexer of the server.
// The vectors are tests/fixtures/sql-lex-vectors-my.json, which the Rust test crates/hune-core/tests/sql_lexer_my.rs reads too.
import { test } from "node:test";
import { timingTest } from "./timing.mjs";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { KIND, isCodeKind, lexMy } from "../../web/js/sql_lex_my.js";

// The letters of 7.5 and 7.61. A lower case letter marks a token that does not close. "!" is a refused form.
const LETTERS = {
  [KIND.BLANK]: "_",
  [KIND.LINE]: "L",
  [KIND.BLOCK]: "B",
  [KIND.WORD]: "W",
  [KIND.NAME]: "Q",
  [KIND.STRING]: "S",
  [KIND.PREFIXED]: "X",
  [KIND.NUMBER]: "N",
  [KIND.PUNCT]: "P",
};
const REFUSED = new Set([KIND.EXECUTABLE, KIND.NUL, KIND.EXPONENT]);

function letters(text) {
  return lexMy(text)
    .map((t) => (REFUSED.has(t.kind) ? "!" : t.closed ? LETTERS[t.kind] : LETTERS[t.kind].toLowerCase()))
    .join("");
}

// The fault of a token, with the names of `LexErrorKind` of the server, or null.
function fault(t) {
  if (t.kind === KIND.NUL) return "NulByte";
  if (t.kind === KIND.EXECUTABLE) return "ExecutableComment";
  if (t.kind === KIND.EXPONENT) return "IncompleteExponent";
  if (t.closed) return null;
  if (t.kind === KIND.BLOCK) return "UnclosedBlockComment";
  if (t.kind === KIND.NAME) return "UnclosedQuotedName";
  return "UnclosedString";
}

// The first lexer fault, as the server names it (7.66), and its offset, or null.
function firstFault(text) {
  const t = lexMy(text).find((x) => fault(x) !== null);
  return t ? { error: fault(t), at: t.start } : null;
}

function assertCovers(text, tokens, label) {
  let at = 0;
  for (const t of tokens) {
    assert.equal(t.start, at, `${label}: gap at ${at}`);
    assert.ok(t.end > t.start, `${label}: empty token at ${at}`);
    assert.equal(typeof t.closed, "boolean", `${label}: closed at ${at}`);
    assert.ok(!text.slice(t.start, t.end).includes("\0") || t.kind === KIND.NUL, `${label}: a NUL byte inside a token at ${at}`);
    at = t.end;
  }
  assert.equal(at, text.length, `${label}: the tokens stop at ${at} of ${text.length}`);
}

const vectors = JSON.parse(readFileSync(new URL("../fixtures/sql-lex-vectors-my.json", import.meta.url), "utf8"));

test("FE-140: the vector file has the members that the test reads", () => {
  assert.ok(vectors.length >= 250, `${vectors.length} vectors`);
  for (const v of vectors) {
    assert.equal(typeof v.sql, "string");
    assert.equal(typeof v.tokens, "string");
    assert.ok(v.error === null || typeof v.error === "string");
    assert.equal(typeof v.note, "string");
  }
});

for (const [i, v] of vectors.entries()) {
  test(`FE-140: vector ${i + 1}: ${JSON.stringify(v.sql)}`, () => {
    const tokens = lexMy(v.sql);
    assertCovers(v.sql, tokens, v.note);
    assert.equal(tokens.map((t) => v.sql.slice(t.start, t.end)).join(""), v.sql);
    assert.equal(letters(v.sql), v.tokens, v.note);
    const first = firstFault(v.sql);
    assert.equal(first ? first.error : null, v.error, `error: ${v.note}`);
  });
}

test("FE-140: the table of 7.61", () => {
  const table = [
    ["SELECT 1", "W_N"],
    ["'a\\'b'", "S"],
    ["'a''b'", "S"],
    ['"a""b"', "S"],
    ["1 # x", "N_L"],
    ["1--1", "NPPN"],
    ["1--\tx", "NL"],
    ["1-- ", "NPPW"],
    ["1 -- x", "N_L"],
    ["1e-- x", "NL"],
    ["`a``b`", "Q"],
    ["`a\\`", "Q"],
    ["X'4F'", "X"],
    ["_utf8mb4'a'", "WS"],
    ["a$b", "W"],
    ["@x", "PW"],
    ["/* a */", "B"],
    ["/* a /* b */", "B"],
    ["/*! 1 */", "!"],
    ["/*+ BKA(t) */", "!"],
    ["1 2", "NW"],
    ["'a", "s"],
    ["1.0for", "NW"],
    ["1e5x", "NW"],
    ["1.5e-- x", "!P_W"],
    ["0x1g", "N"],
  ];
  for (const [sql, want] of table) assert.equal(letters(sql), want, sql);
});

test("FE-140: the kinds of the letters, and the code kinds of 7.6", () => {
  const kinds = (text) => lexMy(text).map((t) => t.kind);
  assert.deepEqual(kinds('"a"'), [KIND.STRING]);
  assert.deepEqual(kinds("n'a'"), [KIND.PREFIXED]);
  assert.deepEqual(kinds("/*M! x */"), [KIND.EXECUTABLE]);
  assert.deepEqual(kinds("\0"), [KIND.NUL]);
  assert.deepEqual(kinds("1.5e"), [KIND.EXPONENT]);
  assert.deepEqual(kinds("# a"), [KIND.LINE]);
  const code = Object.values(KIND).filter(isCodeKind).sort();
  assert.deepEqual(code, [KIND.BLANK, KIND.NUMBER, KIND.PUNCT, KIND.WORD].sort());
});

test("FE-140: the first fault is the first faulty token, at its start", () => {
  assert.deepEqual(firstFault("SELECT 1 /*! , SLEEP(10) */"), { error: "ExecutableComment", at: 9 });
  assert.deepEqual(firstFault("'a\0b'"), { error: "UnclosedString", at: 0 });
  assert.deepEqual(firstFault("1 \0 'a"), { error: "NulByte", at: 2 });
  assert.deepEqual(firstFault("SELECT 1.5e-- 1, SLEEP(1)"), { error: "IncompleteExponent", at: 7 });
  assert.equal(firstFault("SELECT `a`, \"b\", X'41' # c"), null);
});

test("FE-140: a number ends after its decimal part or its exponent, as the servers read it", () => {
  const texts = (sql) => lexMy(sql).map((t) => sql.slice(t.start, t.end));
  assert.deepEqual(texts("1.0for share"), ["1.0", "for", " ", "share"]);
  assert.deepEqual(texts(".5for"), [".5", "for"]);
  assert.deepEqual(texts("2e0lock"), ["2e0", "lock"]);
  assert.deepEqual(texts("1e5e"), ["1e5", "e"]);
  assert.deepEqual(texts("1.5.6"), ["1.5", ".6"]);
  assert.deepEqual(texts("0x1.5for"), ["0x1", ".5", "for"]);
  for (const name of ["1a", "1e", "1ee5", "0x1g", "0x", "0B10", "0X10", "1_000", "1$x"]) assert.deepEqual(texts(name), [name], name);
  assert.deepEqual(texts("1.5e+x"), ["1.5e+", "x"]);
  assert.equal(lexMy("1.5e+x")[0].kind, KIND.EXPONENT);
});

test("FE-140: a text with multibyte characters keeps the positions of UTF-16", () => {
  const sql = "SELECT 'é€😀' , \"ñ\", `𝄞` # ü\nFROM t";
  assert.equal(lexMy(sql).map((t) => sql.slice(t.start, t.end)).join(""), sql);
  assert.equal(letters(sql), "W_S_P_SP_Q_L_W_W");
});

test("FE-140: the call never throws and always covers the text, for any input", () => {
  for (const v of [undefined, null, "", 0, 12, {}, [], "\u0000", "\ud800", "a\udc00b", "`".repeat(7), "/*".repeat(9), "\0/*\0*/"]) {
    const text = String(v ?? "");
    assertCovers(text, lexMy(text), JSON.stringify(text));
  }
});

test("FE-140: random texts of the MySQL alphabet: the tokens cover the text", () => {
  const pieces = ["'", '"', "`", "$", "$$", "--", "-- ", "--\t", "#", "/*", "/*!", "/*+", "/*M!", "*/", "\\", "\n", "\r", " ", "-", "+", "1", "e", "0x", ".", "a", "X'", "n'", "é", "😀", "\0", ";", "@", "(", ")", "1.", "1.5e"];
  let seed = 20261130;
  const next = () => (seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0);
  for (let n = 0; n < 5000; n += 1) {
    let sql = "";
    const len = 1 + (next() % 16);
    for (let i = 0; i < len; i += 1) sql += pieces[next() % pieces.length];
    assertCovers(sql, lexMy(sql), JSON.stringify(sql));
  }
});

timingTest("FE-140: the time is linear for many open block comments cut by NUL bytes", () => {
  // Each "/*" before a NUL byte is open. A search of "*/" from each of them to the end of the text would be quadratic.
  const text = "/*\0".repeat(80000);
  const t0 = performance.now();
  const tokens = lexMy(text);
  const ms = performance.now() - t0;
  assert.equal(tokens.length, 160000);
  assert.ok(ms < 1000, `${ms.toFixed(1)} ms`);
});
