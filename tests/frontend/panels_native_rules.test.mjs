// SPDX-License-Identifier: MIT OR Apache-2.0
// The static rules of the modules of the panel types status, clock, treemap, service_graph, calendar_heatmap and xyzchart (9.2, 9.30).
// A module of the list may not use a way to write markup or code from a text, a repeating timer, a text timer or a regular expression that data build.
// A file of the list that does not exist is a failure: a renamed or split module must not leave the scan.
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import test from "node:test";

const WEB = new URL("../../web/js/", import.meta.url);
const TYPES = ["status", "clock", "treemap", "service_graph", "calendar_heatmap", "xyzchart"];
// The model module of each type (9.2). The treemap has a second pure module for its layout.
const MODELS = ["status_model", "clock_model", "treemap_model", "treemap_layout", "graph_model", "calendar_model", "xyz_model"];
// The option form of each type and the clock pattern parser handle text of the document in the editor.
const EDITOR = [...TYPES.map((t) => `editor/forms/options/${t}.js`), "editor/forms/clock_parse.js"];
export const FILES = [
  ...TYPES.map((t) => `panels/${t}.js`),
  ...MODELS.map((m) => `${m}.js`),
  ...EDITOR,
  "preview/box.js",
  "preview/calendar_heatmap.js",
  "panel_sheet.js",
  "panel_kind.js",
];

// The source without its comments. The string literals, the template literals and the regular expression literals stay, because code can hide in them
// and a text in them is not a comment. A slash starts a regular expression when the sign before it cannot end a value.
export function stripComments(src) {
  let out = "";
  let i = 0;
  let last = "";
  const n = src.length;
  while (i < n) {
    const c = src[i];
    const d = src[i + 1];
    if (c === "/" && d === "/") {
      while (i < n && src[i] !== "\n") i++;
    } else if (c === "/" && d === "*") {
      const end = src.indexOf("*/", i + 2);
      i = end < 0 ? n : end + 2;
      out += " ";
    } else if (c === '"' || c === "'" || c === "`") {
      let j = i + 1;
      while (j < n && src[j] !== c) j += src[j] === "\\" ? 2 : 1;
      out += src.slice(i, j + 1);
      i = j + 1;
      last = c;
    } else if (c === "/" && (last === "" || "(,=:[!&|?{};+-*%<>~^".includes(last) || /(?:return|typeof|case|in|of)$/.test(out.trimEnd()))) {
      let j = i + 1;
      let inClass = false;
      while (j < n && (inClass || src[j] !== "/")) {
        if (src[j] === "\\") j++;
        else if (src[j] === "[") inClass = true;
        else if (src[j] === "]") inClass = false;
        j++;
      }
      out += src.slice(i, j + 1);
      i = j + 1;
      last = "/";
    } else {
      out += c;
      if (!/\s/.test(c)) last = c;
      i++;
    }
  }
  return out;
}

// The first argument of each call of `RegExp` must be one string literal. A name, a sum or a template builds a pattern from a value.
const REGEXP_CALL = /\bRegExp\s*\(/g;
const LITERAL_ARGUMENT = /^\s*(?:"(?:[^"\\\n]|\\.)*"|'(?:[^'\\\n]|\\.)*')\s*[,)]/;

// The list of the rules that a source breaks, as short names. The comments are not part of the code.
export function violations(source) {
  const code = stripComments(source);
  const found = [];
  const rules = [
    ["innerHTML", /\binnerHTML\b/],
    ["outerHTML", /\bouterHTML\b/],
    ["insertAdjacentHTML", /\binsertAdjacentHTML\b/],
    ["document.write", /\bdocument\s*\.\s*write(?:ln)?\b/],
    ["eval", /(?<![.\w])eval\s*\(/],
    ["new Function", /\bnew\s+Function\b/],
    ["setInterval", /\bsetInterval\b/],
    ["setTimeout with a text", /\bsetTimeout\s*\(\s*["'`]/],
  ];
  for (const [name, re] of rules) if (re.test(code)) found.push(name);
  for (const m of code.matchAll(REGEXP_CALL)) {
    if (!LITERAL_ARGUMENT.test(code.slice(m.index + m[0].length))) {
      found.push("RegExp built from a value");
      break;
    }
  }
  return found;
}

const exists = (file) => existsSync(new URL(file, WEB));

test("the scanner finds each forbidden way, and it ignores a comment and a plain literal", () => {
  const bad = {
    innerHTML: "el.innerHTML = x;",
    outerHTML: "el.outerHTML = x;",
    insertAdjacentHTML: "el.insertAdjacentHTML('beforeend', x);",
    "document.write": "document.write(x);",
    eval: "eval(x);",
    "new Function": "const f = new Function('a', x);",
    setInterval: "setInterval(tick, 10);",
    "setTimeout with a text": "setTimeout('run()', 10);",
    "RegExp built from a value": "const re = new RegExp(`^${x}`);",
  };
  for (const [name, code] of Object.entries(bad)) assert.deepEqual(violations(code), [name], name);
  assert.deepEqual(violations("const re = RegExp(name);"), ["RegExp built from a value"]);
  assert.deepEqual(violations('const re = new RegExp("a" + x);'), ["RegExp built from a value"]);
  // A comment, a literal pattern and a function timer are permitted. A text with two slashes in a string does not start a comment.
  const fine = [
    "// Never use innerHTML here.\nconst a = 1;",
    "/* eval(x) and setInterval(f) */ const b = 2;",
    'const re = new RegExp("^a+$", "u"); const t = setTimeout(() => run(), 5);',
    "const c = /a+\\/\\/b/.test(s); const url = 'http://x'; const q = a / b / c;",
    "const x = a / b; el.innerText = 1; // el.innerHTML",
  ];
  for (const code of fine) assert.deepEqual(violations(code), [], code);
  // A string stays in the scan, so the two slashes of an address do not hide the rest of the line.
  assert.deepEqual(violations("const u = 'http://x'; el.innerHTML = u;"), ["innerHTML"]);
  assert.deepEqual(violations("const c = /a+\\/\\/b/.test(s); el.innerHTML = c;"), ["innerHTML"]);
});

test("the sheet helper and the box family exist and follow the rules", () => {
  for (const file of ["panel_sheet.js", "preview/box.js"]) {
    assert.ok(exists(file), `${file} exists`);
    assert.deepEqual(violations(readFileSync(new URL(file, WEB), "utf8")), [], file);
  }
});

for (const file of FILES) {
  test(`${file} exists and follows the rules`, () => {
    assert.ok(exists(file), `${file} exists`);
    assert.deepEqual(violations(readFileSync(new URL(file, WEB), "utf8")), [], file);
  });
}

test("every module of the list exists", () => {
  assert.deepEqual(FILES.filter((f) => !exists(f)), []);
});
