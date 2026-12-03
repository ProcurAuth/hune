// SPDX-License-Identifier: MIT OR Apache-2.0
// The style sheets of the alert pages after the audit IMP-ALERT (AP-09, AP-12, AP-16): no rule for a class that no script makes, the sizes of
// the builder name the scale tokens, and the flash of a field has a mark for prefers-reduced-motion.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";

const WEB = new URL("../../web/", import.meta.url).pathname;
const text = (p) => readFileSync(join(WEB, p), "utf8");
const noComments = (css) => css.replace(/\/\*[\s\S]*?\*\//g, "");

/** The files of web/ that make a class: the scripts and the pages. */
function sources(dir = WEB, out = []) {
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) sources(path, out);
    else if (/\.(js|html)$/.test(name)) out.push(path);
  }
  return out;
}

test("AP-09: each rule of alerting.css and alert-builder.css has a selector whose classes a script or a page makes", () => {
  const code = sources().map((p) => readFileSync(p, "utf8")).join("\n");
  const words = new Set(code.match(/[\w-]+/g));
  // A class that a script builds from a prefix ending with -- or __ (`chan-s--${kind}`, "lvl--" + level) is made by the prefix.
  const prefixes = new Set([...code.matchAll(/([A-Za-z][\w-]*(?:--|__))(?:\$\{|["'`]\s*\+)/g)].map((m) => m[1]));
  const made = (c) => words.has(c) || [...prefixes].some((p) => c.startsWith(p));
  const dead = [];
  for (const sheet of ["css/alerting.css", "css/alert-builder.css"]) {
    for (const m of noComments(text(sheet)).matchAll(/([^{}]+)\{/g)) {
      const prelude = m[1].trim();
      if (prelude.startsWith("@")) continue;
      const parts = prelude.split(",").map((s) => s.trim());
      const classes = (s) => [...s.replace(/\[[^\]]*\]|\([^)]*\)/g, "").matchAll(/\.([a-zA-Z_][\w-]*)/g)].map((x) => x[1]);
      if (parts.every((s) => classes(s).some((c) => !made(c)))) dead.push(`${sheet}: ${prelude}`);
    }
  }
  assert.deepEqual(dead, []);
});

test("AP-09: the layouts that the builder and the workspace dropped have no rule", () => {
  const css = noComments(text("css/alerting.css"));
  for (const c of ["bopts", "bsec", "bq__head", "bx__kind", "bdry__grid", "bnotify", "bsteps", "ws-script", "ws-acts", "chan-chip", "vmenu", "vm__row", "ed-probs", "ed-gm", "edh__sec"]) {
    assert.doesNotMatch(css, new RegExp(`\\.${c}(?![\\w-])`), `.${c} has a rule`);
  }
  assert.equal((css.match(/^\.sw-lead\b/gm) || []).length, 1, ".sw-lead has two rules");
  assert.equal((css.match(/^\.amark\b/gm) || []).length, 1, ".amark has two rules");
});

test("AP-12: alert-builder.css names the tokens --space-16, --space-20 and --space-24 for those sizes", () => {
  const css = noComments(text("css/alert-builder.css"));
  assert.deepEqual(css.match(/(?<![\w.-])(?:16|20|24)px/g) || [], []);
});

test("AP-16: with prefers-reduced-motion the field that a jump reached keeps a static halo while it has the focus", () => {
  // base.css sets animation: none !important under prefers-reduced-motion, so the mark is not an animation.
  const css = noComments(text("css/alert-builder.css"));
  assert.match(css, /@media \(prefers-reduced-motion: reduce\) \{ \.ab-flash:focus \{ box-shadow: [^}]*accent-tint[^}]*\} \}/);
  assert.match(noComments(text("css/base.css")), /prefers-reduced-motion: reduce\) \{\s*\*, \*::before, \*::after \{ animation: none !important;/);
});
