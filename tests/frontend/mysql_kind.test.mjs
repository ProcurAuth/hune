// SPDX-License-Identifier: MIT OR Apache-2.0
// The kind `mysql` in the page. FE-145: the label of the kind in the source select (10.3) and the annotation form (10.3b).
// FE-146: the lexer of the dialect `mysql` loads with the editor only, so a dashboard with no editor does not download it (9.30).
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join, normalize, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { annotationSources } from "../../web/js/editor/forms/annotations.js";

const JS = join(dirname(fileURLToPath(import.meta.url)), "../../web/js");
const source = (file) => readFileSync(join(JS, file), "utf8");

test("FE-145: the annotation form offers the sources of the kind mysql, with the seven kinds of the hint", () => {
  const list = [{ id: "a", kind: "clickhouse" }, { id: "m", kind: "mysql" }, { id: "k", kind: "kafka" }, { id: "e", kind: "prometheus" }, { id: "M", kind: "MySQL" }];
  assert.deepEqual(annotationSources(list).map((s) => s.id), ["a", "m", "k", "e"]);
  assert.match(source("editor/forms/annotations.js"), /hint: "A ClickHouse, PostgreSQL, MongoDB, Kafka, Prometheus, MySQL or Redis source\."/);
});

test("FE-145: the source select names the kind mysql `MySQL`, as `Label (MySQL, <state>)`", () => {
  // The source select of the panel editor is in the query area (30a.1 rule 2).
  const panel = source("editor/query_area.js");
  const table = panel.match(/const SOURCE_KINDS = (\{[^}]*\});/);
  assert.ok(table, "query_area.js has the table SOURCE_KINDS");
  const kinds = JSON.parse(table[1].replace(/(\w+):/g, '"$1":'));
  assert.deepEqual(kinds, { clickhouse: "ClickHouse", postgres: "PostgreSQL", mongodb: "MongoDB", kafka: "Kafka", prometheus: "Prometheus", mysql: "MySQL", redis: "Redis" });
  // The label of an item joins the name of the kind and the state, as the select writes it.
  assert.match(panel, /\$\{\[SOURCE_KINDS\[s\.kind\] \|\| s\.kind, s\.state\]\.filter\(Boolean\)\.join\(", "\)\}/);
});

test("FE-145: the editor reads the dialect mysql for the kind mysql, and an unknown kind as clickhouse", () => {
  const editor = source("editor/sql_editor.js");
  assert.match(editor, /return d === "postgres" \|\| d === "mysql" \? d : "clickhouse";/);
  assert.match(editor, /^import "\.\/ast\/tokens_my\.js";$/m);
});

// The files that `entry` loads by a static import or by `import()` with a quoted path. The editor loader imports the editor with a
// template string, so the walk does not enter js/editor/ from the page.
function closure(entries) {
  const seen = new Set();
  // The alert pages are a route of their own: main.js loads alert/page.js with import() on the route `alerts` only (30a.1 rule 4, 9.30).
  const visit = (file) => {
    if (seen.has(file) || file.startsWith(join(JS, "alert/"))) return;
    seen.add(file);
    for (const m of readFileSync(file, "utf8").matchAll(/(?:from|import\(?)\s*["'](\.[^"']+)["']/g)) visit(normalize(join(dirname(file), m[1])));
  };
  for (const entry of entries) visit(join(JS, entry));
  return [...seen].map((f) => relative(JS, f));
}

test("FE-146: a dashboard with no editor does not load sql_lex_my.js or tokens_my.js; the editor loads them", () => {
  const page = closure(["main.js", "dashboard.js", "list.js"]);
  assert.ok(page.includes("dashboard.js") && page.length > 40, `${page.length} files`);
  for (const file of ["sql_lex_my.js", "sqlscan.js", "editor/ast/tokens_my.js"]) assert.ok(!page.includes(file), `${file} is in the page closure`);
  assert.ok(!page.some((f) => f.startsWith("editor/")), "the page reaches a module of the editor");
  const editor = closure(["editor/panel_editor.js"]);
  for (const file of ["sql_lex_my.js", "sqlscan.js", "editor/ast/tokens_my.js", "editor/sql_editor.js"]) assert.ok(editor.includes(file), `the editor does not load ${file}`);
  // Only the scan and the token stream import the lexer.
  const importers = closure(["editor/panel_editor.js", "editor/edit_mode.js"]).filter((f) => /from "[./]*sql_lex_my\.js"/.test(source(f)));
  assert.deepEqual(importers.sort(), ["editor/ast/tokens_my.js", "sqlscan.js"]);
});
