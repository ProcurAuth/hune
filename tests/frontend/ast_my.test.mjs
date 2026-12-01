// SPDX-License-Identifier: MIT OR Apache-2.0
// The dialect `mysql` of the minimal syntax tree of the query editor (F42, 10.3c, 10.3d): FE-142 the token stream of
// tokens_my.js, FE-143 the tree of sql_tree.js, FE-144 the format of format.js. The lexer is lexMy of sql_lex_my.js (7.61).
// The tree is never a security check: no test here reads it as one.
import { test } from "node:test";
import assert from "node:assert/strict";
import { findMacros, findVariableNames } from "../../web/js/sqlscan.js";
import { KIND, lexMy } from "../../web/js/sql_lex_my.js";
import { MAX_AST_INPUT_BYTES, TOKEN, utf8Length, walk } from "../../web/js/editor/ast/nodes.js";
import { tokensMySql } from "../../web/js/editor/ast/tokens_my.js";
import { tokensClickHouse } from "../../web/js/editor/ast/tokens_ch.js";
import { parseSql } from "../../web/js/editor/ast/sql_tree.js";
import { formatSql } from "../../web/js/editor/ast/format.js";

const KINDS = new Set(Object.values(TOKEN));

// The non-blank tokens as "kind:text". A "!" after the kind marks an unclosed token.
function compact(text, tokens = tokensMySql(text)) {
  return tokens.filter((t) => t.kind !== TOKEN.BLANK).map((t) => `${t.kind}${t.closed ? "" : "!"}:${text.slice(t.start, t.end)}`);
}

// The invariants of every token list: no gap, no overlap, no empty token, a known kind, a boolean `closed`.
function assertCovers(text, tokens, label = "") {
  let at = 0;
  for (const t of tokens) {
    assert.equal(t.start, at, `${label} gap or overlap at ${at}`);
    assert.ok(t.end > t.start, `${label} empty token at ${at}`);
    assert.ok(KINDS.has(t.kind), `${label} unknown kind ${t.kind}`);
    assert.equal(typeof t.closed, "boolean", `${label} closed at ${at}`);
    at = t.end;
  }
  assert.equal(at, text.length, `${label} the tokens stop at ${at} of ${text.length}`);
}

// The summary of a tree: the clause names of each query, the CTE names, the subqueries, the macros, the variables, the folds
// and the errors.
function summary(text, result) {
  const o = { statements: 0, queries: [], withs: [], ctes: [], subqueries: 0, macros: [], variables: [], foldable: [], errors: [] };
  walk(result.root, (n) => {
    if (n.type === "statement") o.statements += 1;
    if (n.type === "query") o.queries.push(n.children.filter((c) => c.type === "clause").map((c) => c.name));
    if (n.type === "with") o.withs.push(n.name);
    if (n.type === "cte") o.ctes.push(n.name);
    if (n.type === "subquery") o.subqueries += 1;
    if (n.type === "macro") o.macros.push(text.slice(n.start, n.end));
    if (n.type === "variable") o.variables.push(text.slice(n.start, n.end));
    if (n.error) o.errors.push(n.error);
    if (n.foldable) o.foldable.push(n.type);
  });
  return o;
}

// The invariants of a tree: the root spans the text, each child lies inside its parent in the order of the text, and each
// code bracket belongs to one node with `open` or `close`, or to an `error` node with the reason "unmatched".
function assertTree(text, result, label = "") {
  const { root, tokens } = result;
  assert.equal(root.type, "script", `${label} root type`);
  assert.equal(root.start, 0, `${label} root start`);
  assert.equal(root.end, text.length, `${label} root end`);
  const owned = new Set();
  walk(root, (n) => {
    assert.ok(n.start >= 0 && n.end >= n.start && n.end <= text.length, `${label} node ${n.type} range`);
    let prevEnd = n.start;
    for (const c of n.children) {
      assert.ok(c.start >= n.start && c.end <= n.end, `${label} ${c.type} [${c.start},${c.end}) is outside ${n.type} [${n.start},${n.end})`);
      assert.ok(c.start >= prevEnd, `${label} ${c.type} at ${c.start} overlaps its previous sibling`);
      prevEnd = c.end;
    }
    if (n.open !== undefined) owned.add(n.open);
    if (n.close !== undefined) owned.add(n.close);
    if (n.type === "error" && n.error === "unmatched") owned.add(n.start);
    return true;
  });
  for (const t of tokens) {
    if (t.kind === TOKEN.PUNCT && t.end - t.start === 1 && "()[]{}".includes(text[t.start])) {
      assert.ok(owned.has(t.start), `${label} the bracket at ${t.start} belongs to no node`);
    }
  }
}

// The offsets of the code brackets of a tree: the `open` and `close` of its nodes.
function brackets(result) {
  const out = [];
  walk(result.root, (n) => {
    if (n.open !== undefined) out.push(n.open);
    if (n.close !== undefined) out.push(n.close);
    return true;
  });
  return out.sort((a, b) => a - b);
}

// The text of the brief: a `#` comment, a `-- ` comment, `--1`, a backtick name, a `"..."` string and `1e-- x`.
const SAMPLE = 'SELECT a--1 AS `n (x`, "s (t" AS b, 1e-- c (\n  , d # e (\nFROM t WHERE x = 1 -- f (\nGROUP BY a';

// ---------------------------------------------------------------- FE-142: the token stream

test("FE-142: each kind of lexMy maps to the kind of the common stream that the module documents", () => {
  const cases = [
    [KIND.BLANK, " \n", TOKEN.BLANK],
    [KIND.LINE, "# a", TOKEN.COMMENT],
    [KIND.LINE, "-- a", TOKEN.COMMENT],
    [KIND.BLOCK, "/* a */", TOKEN.COMMENT],
    [KIND.EXECUTABLE, "/*! a */", TOKEN.OTHER],
    [KIND.EXECUTABLE, "/*+ BKA(t) */", TOKEN.OTHER],
    [KIND.NUL, "\0", TOKEN.OTHER],
    [KIND.EXPONENT, "1.5e-", TOKEN.OTHER],
    [KIND.WORD, "abc", TOKEN.WORD],
    [KIND.NAME, "`a b`", TOKEN.NAME],
    [KIND.STRING, "'a'", TOKEN.STRING],
    [KIND.STRING, '"a"', TOKEN.STRING],
    [KIND.PREFIXED, "X'4F'", TOKEN.STRING],
    [KIND.PREFIXED, "b'01'", TOKEN.STRING],
    [KIND.PREFIXED, "N'a'", TOKEN.STRING],
    [KIND.NUMBER, "1e5", TOKEN.NUMBER],
    [KIND.PUNCT, ",", TOKEN.PUNCT],
    [KIND.PUNCT, "@", TOKEN.PUNCT],
  ];
  for (const [kind, text, want] of cases) {
    const lex = lexMy(text);
    assert.equal(lex.length, 1, text);
    assert.equal(lex[0].kind, kind, `the lexer reads ${JSON.stringify(text)} as ${kind}`);
    const tokens = tokensMySql(text);
    assert.equal(tokens.length, 1, text);
    assert.equal(tokens[0].kind, want, text);
    assert.equal(tokens[0].closed, true, text);
  }
});

test("FE-142: the forms of the brief: a hash comment, `-- `, `--1`, a backtick name, a double-quoted string and `1e-- x`", () => {
  assert.deepEqual(compact("1 # x"), ["number:1", "comment:# x"]);
  assert.deepEqual(compact("1#x"), ["number:1", "comment:#x"]);
  assert.deepEqual(compact("1 -- x"), ["number:1", "comment:-- x"]);
  assert.deepEqual(compact("1--\tx"), ["number:1", "comment:--\tx"]);
  // `--1` is code: MySQL reads `1 - (-1)`.
  assert.deepEqual(compact("1--1"), ["number:1", "operator:-", "operator:-", "number:1"]);
  assert.deepEqual(compact("a--b"), ["word:a", "operator:-", "operator:-", "word:b"]);
  assert.deepEqual(compact("`a``b`"), ["name:`a``b`"]);
  assert.deepEqual(compact('"a""b" "c\\"d"'), ['string:"a""b"', 'string:"c\\"d"']);
  // The sign of a number needs a digit after it: `1e` is a number and `-- x` a comment.
  assert.deepEqual(compact("1e-- x"), ["number:1e", "comment:-- x"]);
  assert.deepEqual(compact("1e-5-- x"), ["number:1e-5", "comment:-- x"]);
});

test("FE-142: the operators of MySQL are one token each, and a comparison is not split", () => {
  for (const op of ["<=>", "->>", "->", "<=", ">=", "<>", "!=", "<<", ">>", "&&", "||", ":="]) {
    assert.deepEqual(compact(`a${op}b`), ["word:a", `operator:${op}`, "word:b"], op);
  }
  assert.deepEqual(compact("a<=>-1"), ["word:a", "operator:<=>", "operator:-", "number:1"]);
  assert.deepEqual(compact("a-->b"), ["word:a", "operator:-", "operator:->", "word:b"]);
  assert.deepEqual(compact("a : = b"), ["word:a", "punct::", "operator:=", "word:b"]);
  assert.deepEqual(compact("@x:=1"), ["punct:@", "word:x", "operator::=", "number:1"]);
  assert.deepEqual(compact("a?b\\c"), ["word:a", "punct:?", "word:b", "punct:\\", "word:c"]);
});

test("FE-142: the tokens agree with lexMy on the offsets of the strings, the names and the comments", () => {
  const text = "SELECT 'a''b', \"c\"\"d\", `e``f`, X'41' /* c /* n */ -- l\n# h\nFROM t";
  const fromLex = lexMy(text)
    .filter((t) => [KIND.STRING, KIND.PREFIXED, KIND.NAME, KIND.LINE, KIND.BLOCK].includes(t.kind))
    .map((t) => [t.start, t.end]);
  const mine = tokensMySql(text)
    .filter((t) => [TOKEN.STRING, TOKEN.NAME, TOKEN.COMMENT].includes(t.kind))
    .map((t) => [t.start, t.end]);
  assert.deepEqual(mine, fromLex);
});

test("FE-142: a line end belongs to the blank token after a line comment, LF or CRLF; a lone CR stays in the comment", () => {
  for (const [eol, mark] of [["\n", "--"], ["\r\n", "--"], ["\n", "#"], ["\r\n", "#"]]) {
    const text = `a ${mark} c${eol}b`;
    const tokens = tokensMySql(text);
    assertCovers(text, tokens, JSON.stringify(text));
    const c = tokens.find((t) => t.kind === TOKEN.COMMENT);
    assert.equal(text.slice(c.start, c.end), `${mark} c`);
    const after = tokens[tokens.indexOf(c) + 1];
    assert.equal(after.kind, TOKEN.BLANK);
    assert.equal(text.slice(after.start, after.end), eol);
  }
  // MySQL ends a line comment at LF only: the CR and the text after it are in the comment.
  assert.deepEqual(compact("a -- c\rb"), ["word:a", "comment:-- c\rb"]);
});

test("FE-142: the unclosed tokens have closed false, as in lexMy, except a line comment", () => {
  for (const text of ["'a", '"a', "`a", "/* a", "X'a", "/*! a"]) {
    const tokens = tokensMySql(text);
    assert.equal(tokens.length, 1, text);
    assert.equal(tokens[0].closed, false, text);
    assert.equal(tokens[0].end, text.length, text);
  }
  assert.equal(tokensMySql("-- a")[0].closed, true);
  assert.equal(tokensMySql("# a")[0].closed, true);
});

test("FE-142: a placeholder inside a string, a name or a comment never splits the token", () => {
  for (const text of ["'$__timeFrom ${v:csv} $x'", '"$x"', "`$x`", "/* $x */", "-- ${y}", "# $x", "X'$x'", "/*! $x */"]) {
    const tokens = tokensMySql(text);
    assert.equal(tokens.length, 1, text);
    assert.ok([TOKEN.STRING, TOKEN.NAME, TOKEN.COMMENT, TOKEN.OTHER].includes(tokens[0].kind), text);
  }
});

test("FE-142: the macros and the variables are one token each, also after `--` that is code", () => {
  const places = [
    "SELECT $x",
    "SELECT a FROM $t WHERE c = $x AND d IN (${y:csv}, ${z})",
    "SELECT 1--$x, a$y, 1$z",
    "SELECT $__timeFilter(ts), $__timeFrom(), $__timeGroupAlias(ts, '1h'), ${__x}",
    "SELECT j->>$k, a<=>$v",
  ];
  for (const text of places) {
    const tokens = tokensMySql(text);
    assertCovers(text, tokens, text);
    const found = tokens.filter((t) => t.kind === TOKEN.MACRO || t.kind === TOKEN.VARIABLE).map((t) => text.slice(t.start, t.end));
    const expected = [...text.matchAll(/\$\{[A-Za-z0-9_]+(?::[A-Za-z0-9_]+)?\}|\$[A-Za-z0-9_]+/g)].map((m) => m[0]);
    assert.deepEqual(found, expected, text);
    for (const t of tokens) {
      if (t.kind === TOKEN.MACRO) assert.match(text.slice(t.start, t.end), /^\$\{?__/);
      if (t.kind === TOKEN.VARIABLE) assert.doesNotMatch(text.slice(t.start, t.end), /^\$\{?__/);
    }
  }
  // MySQL has no parameter `$1`: it is a variable, as sqlscan.js reads it. A `$` with no name is `other`.
  assert.deepEqual(compact("$1 $ $$"), ["variable:$1", "other:$", "word:$$"]);
});

test("FE-142: the macros and the variables of the code tokens are the names that sqlscan.js finds", () => {
  for (const text of ["SELECT $x, ${y}, ${z:csv}, $__timeFilter(ts), a$b FROM t", "SELECT 1--$c, 2--${d}, $__e()"]) {
    const tokens = tokensMySql(text);
    const name = (t) => text.slice(t.start, t.end).replace(/^\$\{?/, "").replace(/[:}].*$/, "");
    assert.deepEqual([...new Set(tokens.filter((t) => t.kind === TOKEN.MACRO).map(name))].sort(), findMacros(text).sort(), text);
    assert.deepEqual([...new Set(tokens.filter((t) => t.kind === TOKEN.VARIABLE).map(name))].sort(), findVariableNames(text).sort(), text);
  }
});

test("FE-142: the placeholder tokens are the tokens of tokens_ch.js on code that both lexers read alike", () => {
  const pick = (text, tokens) => tokens.filter((t) => [TOKEN.MACRO, TOKEN.VARIABLE].includes(t.kind)).map((t) => [t.kind, t.start, t.end]);
  for (const text of ["SELECT $x, ${y}, ${z:csv}, $__timeFilter(ts), $__interval, $_a, $a1b2 FROM t", "WHERE a = $a AND b = $__b OR c = ${c}"]) {
    assert.deepEqual(pick(text, tokensMySql(text)), pick(text, tokensClickHouse(text)), text);
  }
});

test("FE-142: the call never throws and always covers the text; random texts of the MySQL alphabet give a tree", () => {
  for (const v of [undefined, null, "", 0, {}, "\u0000", "\ud800", "a\udc00b", "$".repeat(50), "`".repeat(7), "${".repeat(9), "\r\n# a\r\n"]) {
    assertCovers(String(v ?? ""), tokensMySql(v), String(v));
  }
  const alphabet = ["SELECT", "TABLE", "VALUES", " ", "\n", "\r", "'", '"', "`", "$", "${v}", "$__m", "(", ")", "[", "]", "{", "}", "-", "--", "-- ", "#", "/*", "/*!", "*/", "<", "=", ">", ":", "@", "\\", "1", "e", "X'", "é", "𝄞", ",", ";", ".", "\0", "x"];
  let seed = 20261130;
  const next = () => (seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0);
  for (let n = 0; n < 600; n++) {
    let text = "";
    for (let k = next() % 60; k >= 0; k--) text += alphabet[next() % alphabet.length];
    const tokens = tokensMySql(text);
    assertCovers(text, tokens, JSON.stringify(text));
    assertTree(text, parseSql(text, "mysql", tokens), JSON.stringify(text));
  }
});

// ---------------------------------------------------------------- FE-143: the tree

test("FE-143: parseSql reads the tokens of tokens_my.js for the dialect mysql", () => {
  const text = 'SELECT "a" , ${v}, 1--1';
  const a = parseSql(text, "mysql");
  const b = parseSql(text, "mysql", tokensMySql(text));
  assert.deepEqual(a.tokens, b.tokens);
  assert.deepEqual(a.root, b.root);
  assert.ok(a.tokens.some((t) => t.kind === TOKEN.VARIABLE), "the tokenizer of the dialect is registered");
  assert.ok(a.tokens.some((t) => t.kind === TOKEN.STRING && text.slice(t.start, t.end) === '"a"'), "a double-quoted text is a string");
});

test("FE-143: the tree of the brief text has its clauses, and no bracket in a comment, a string or a name is code", () => {
  const result = parseSql(SAMPLE, "mysql");
  assert.equal(result.capped, null);
  assertTree(SAMPLE, result);
  const s = summary(SAMPLE, result);
  assert.deepEqual(s.queries, [["SELECT", "FROM", "WHERE", "GROUP BY"]]);
  assert.deepEqual(s.errors, []);
  // The text has five "(": each is in a name, a string or a comment. No node has a bracket.
  assert.equal([...SAMPLE].filter((c) => c === "(").length, 5);
  assert.deepEqual(brackets(result), []);
});

test("FE-143: `--1` is code and keeps its brackets, `-- ` and `#` hide them", () => {
  const code = parseSql("SELECT (1--1), f(2--(3))", "mysql");
  assert.deepEqual(summary("SELECT (1--1), f(2--(3))", code).errors, []);
  assert.equal(brackets(code).length, 6);
  for (const text of ["SELECT (1 -- )\n", "SELECT (1 # )\n", "SELECT (1--\t)\n"]) {
    assert.deepEqual(summary(text, parseSql(text, "mysql")).errors, ["unclosed"], JSON.stringify(text));
  }
  // The same text in ClickHouse: `--1), ...` is a comment, so the brackets have no match.
  assert.notDeepEqual(summary("SELECT (1--1)", parseSql("SELECT (1--1)", "clickhouse")).errors, []);
});

test("FE-143: the clauses of MySQL: the clauses of PostgreSQL except RETURNING, with TABLE as a first word", () => {
  const q = (text) => summary(text, parseSql(text, "mysql")).queries;
  assert.deepEqual(q("SELECT a FROM t LEFT JOIN u ON t.id = u.id WHERE b GROUP BY a HAVING c WINDOW w AS () ORDER BY a LIMIT 1 OFFSET 2"), [
    ["SELECT", "FROM", "LEFT JOIN", "WHERE", "GROUP BY", "HAVING", "WINDOW", "ORDER BY", "LIMIT", "OFFSET"],
  ]);
  assert.deepEqual(q("SELECT 1 UNION ALL SELECT 2 UNION DISTINCT TABLE t EXCEPT SELECT 3 INTERSECT VALUES ROW(4)"), [
    ["SELECT", "UNION ALL", "SELECT", "UNION DISTINCT", "TABLE", "EXCEPT", "SELECT", "INTERSECT", "VALUES"],
  ]);
  assert.deepEqual(q("TABLE t ORDER BY a LIMIT 3"), [["TABLE", "ORDER BY", "LIMIT"]]);
  assert.deepEqual(q("SELECT a FROM t NATURAL JOIN u CROSS JOIN v INNER JOIN w USING (id) RIGHT OUTER JOIN x ON 1"), [
    ["SELECT", "FROM", "NATURAL JOIN", "CROSS JOIN", "INNER JOIN", "RIGHT OUTER JOIN"],
  ]);
  assert.deepEqual(q("SELECT a FROM t FOR UPDATE"), [["SELECT", "FROM", "FOR"]]);
  // RETURNING and LIMIT BY are not clauses of MySQL. `t.table` and a quoted `TABLE` are names.
  assert.deepEqual(q("SELECT a FROM t RETURNING a"), [["SELECT", "FROM"]]);
  assert.deepEqual(q("SELECT a FROM t LIMIT 1 BY a"), [["SELECT", "FROM", "LIMIT"]]);
  assert.deepEqual(q("SELECT t.table, `table` FROM t"), [["SELECT", "FROM"]]);
});

test("FE-143: a subquery starts with SELECT, WITH, VALUES or TABLE, and TABLE ends a WITH list", () => {
  const text = "WITH RECURSIVE r AS (SELECT 1 UNION ALL TABLE r) SELECT * FROM (VALUES ROW(1, 2)) v, LATERAL (SELECT 1) l WHERE a IN (TABLE u)";
  const s = summary(text, parseSql(text, "mysql"));
  assert.deepEqual(s.withs, ["WITH RECURSIVE"]);
  assert.deepEqual(s.ctes, ["r"]);
  assert.equal(s.subqueries, 4);
  assert.deepEqual(s.queries, [["SELECT", "UNION ALL", "TABLE"], ["SELECT", "FROM", "WHERE"], ["VALUES"], ["SELECT"], ["TABLE"]]);
  const main = "WITH a AS (SELECT 1) TABLE a";
  assert.deepEqual(summary(main, parseSql(main, "mysql")).queries, [["SELECT"], ["TABLE"]]);
  // A data-modifying statement in a bracket is not a subquery in MySQL: it is a PostgreSQL form.
  assert.equal(summary("SELECT (INSERT INTO t)", parseSql("SELECT (INSERT INTO t)", "mysql")).subqueries, 0);
});

test("FE-143: the other dialects keep their rules", () => {
  const q = (text, dialect) => summary(text, parseSql(text, dialect)).queries;
  assert.deepEqual(q("SELECT a FROM t LIMIT 1 BY a", "clickhouse"), [["SELECT", "FROM", "LIMIT BY"]]);
  assert.deepEqual(q("SELECT a FROM t RETURNING a", "postgres"), [["SELECT", "FROM", "RETURNING"]]);
  assert.deepEqual(q("SELECT 1 UNION TABLE t", "postgres"), [["SELECT", "UNION"]]);
  assert.equal(summary("SELECT * FROM (VALUES (1)) v", parseSql("SELECT * FROM (VALUES (1)) v", "clickhouse")).subqueries, 0);
  assert.equal(summary("SELECT * FROM (TABLE t) v", parseSql("SELECT * FROM (TABLE t) v", "postgres")).subqueries, 0);
});

test("FE-143: a multi-line subquery, CTE and paren fold, and a one-line one does not", () => {
  const folds = (text) => summary(text, parseSql(text, "mysql")).foldable;
  assert.deepEqual(folds("SELECT * FROM (\n  TABLE t\n) s"), ["subquery"]);
  assert.deepEqual(folds("SELECT * FROM (TABLE t) s"), []);
  assert.deepEqual(folds("WITH a AS (\n SELECT 1\n) TABLE a"), ["cte", "subquery"]);
  assert.deepEqual(folds("SELECT (\n1, -- x\n2)"), ["paren"]);
  assert.deepEqual(folds("SELECT (1 # )\n)"), ["paren"]);
});

test("FE-143: every prefix of the brief text gives tokens that cover it and a tree with no exception", () => {
  for (let n = 0; n <= SAMPLE.length; n++) {
    const prefix = SAMPLE.slice(0, n);
    const tokens = tokensMySql(prefix);
    assertCovers(prefix, tokens, `[0,${n})`);
    assertTree(prefix, parseSql(prefix, "mysql", tokens), `[0,${n})`);
  }
});

test("FE-143: a text above 262,144 bytes gives a tree capped with too_large, and the exact cap is read", () => {
  const unit = "SELECT `é`, \"a\" FROM t # c\n";
  const text = unit.repeat(Math.ceil((MAX_AST_INPUT_BYTES + 1) / utf8Length(unit)));
  assert.equal(parseSql(text, "mysql").capped.reason, "too_large");
  const edge = "x".repeat(MAX_AST_INPUT_BYTES);
  assert.equal(parseSql(edge, "mysql").capped, null);
  assert.equal(parseSql(`${edge}x`, "mysql").capped.reason, "too_large");
});

// ---------------------------------------------------------------- FE-144: the format

test("FE-144: the format of the brief text keeps each comment, the name, the string, `--1` and `1e`", () => {
  const r = formatSql(SAMPLE, "mysql");
  assert.equal(r.reason, null);
  assert.equal(
    r.text,
    'SELECT\n  a--1 AS `n (x`,\n  "s (t" AS b,\n  1e -- c (\n  ,\n  d # e (\nFROM t\nWHERE x = 1 -- f (\nGROUP BY a',
  );
  assert.deepEqual(compact(r.text), compact(SAMPLE));
  assert.equal(formatSql(r.text, "mysql").text, r.text, "idempotent");
});

test("FE-144: the operators of MySQL keep their bytes: a comparison gets spaces, `:=`, `->`, `->>` and `<=>` keep the input", () => {
  assert.equal(formatSql("select a<=>b,j->>'$.x',j->'$.y',@v:=1 from t where a>=1", "mysql").text, "select a<=>b, j->>'$.x', j->'$.y', @v:=1\nfrom t\nwhere a >= 1");
  assert.equal(formatSql("select a <=> b from t where c<>d", "mysql").text, "select a <=> b\nfrom t\nwhere c <> d");
  // `1--1` keeps no space: a space after `--` would make a comment.
  assert.equal(formatSql("select 1--1,2 from t", "mysql").text, "select 1--1, 2\nfrom t");
});

test("FE-144: a refused comment is `other` and keeps its bytes; an open string, name or comment stops the format", () => {
  const r = formatSql("select 1 /*! , SLEEP(10) */ from t", "mysql");
  assert.equal(r.text, "select 1 /*! , SLEEP(10) */\nfrom t");
  for (const [text, at] of [['select "a', 7], ["select `a", 7], ["select 1 /* a", 9], ["select 1 /*! a", 9]]) {
    const refused = formatSql(text, "mysql");
    assert.equal(refused.reason, "unclosed", text);
    assert.equal(refused.at, at, text);
    assert.equal(refused.text, text);
  }
  assert.equal(formatSql("select (1 # )\n", "mysql").reason, "error_node");
});

test("FE-144: a statement that starts with TABLE stays as it is, and the dialect reads as written", () => {
  assert.equal(formatSql("TABLE t  ORDER BY a", "mysql").reason, "nothing_to_format");
  // The same text gives another result in ClickHouse, where `--1,2 from t` is a comment.
  assert.equal(formatSql("select 1--1,2 from t", "clickhouse").text, "select 1 --1,2 from t");
  assert.equal(formatSql('select "a(" from t', "mysql").text, 'select "a("\nfrom t');
});
