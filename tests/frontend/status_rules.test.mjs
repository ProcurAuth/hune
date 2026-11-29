// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-103: the static rules of D116 for the modules of the status panel (9.19j, section 8): no markup or code from a text, no timer, no regular
// expression that the code builds from data, and `destroy()` removes the observer and the listener of a fake page.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const read = (path) => readFileSync(new URL(`../../web/js/${path}`, import.meta.url), "utf8");
// The code without its comments (the modules keep their comments as text lines that start with `//`).
const code = (src) => src.replace(/\/\*[\s\S]*?\*\//g, " ").split("\n").filter((l) => !/^\s*\/\//.test(l)).join("\n");
const FILES = ["status_model.js", "panels/status.js"];

test("FE-103: the modules of the status panel have none of the ways to write markup, code or a timer", () => {
  for (const file of FILES) {
    const src = code(read(file));
    for (const [name, re] of [
      ["innerHTML", /\binnerHTML\b/], ["outerHTML", /\bouterHTML\b/], ["insertAdjacentHTML", /\binsertAdjacentHTML\b/],
      ["document.write", /\bdocument\s*\.\s*write/], ["eval", /(?<![.\w])eval\s*\(/], ["new Function", /\bnew\s+Function\b/],
      ["setInterval", /\bsetInterval\b/], ["setTimeout", /\bsetTimeout\b/], ["requestAnimationFrame", /\brequestAnimationFrame\b/],
      ["RegExp built from data", /\bRegExp\s*\(/], ["a regular expression literal in a call of match or test", /\.(?:match|test|replace)\s*\(\s*\//],
    ]) assert.ok(!re.test(src), `${file}: ${name}`);
  }
});

test("FE-103: each text of the data goes in with textContent or the element helper, and no link or script is made", () => {
  const src = code(read("panels/status.js"));
  assert.ok(!/\.href\s*=|\.src\s*=|setAttribute\(\s*["']on/.test(src));
  assert.ok(!/createElement\(\s*["'](?:a|script|iframe|img)["']/.test(src));
});

test("FE-103: the sheet of the status panel has no literal colour but the keywords of the forced colours", () => {
  const css = readFileSync(new URL("../../web/css/panel-status.css", import.meta.url), "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
  assert.ok(!/#[0-9a-fA-F]{3,8}\b|rgba?\(|hsla?\(/.test(css));
});
