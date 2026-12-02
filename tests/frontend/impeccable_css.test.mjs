// SPDX-License-Identifier: MIT OR Apache-2.0
// The style sheets of Hune after the audit of 0.6.1 (D8, D11, D12): a rule names the scale token where one has the value, the dead
// classes and the dead tokens stay out, and the global rules are not copied. The token layer (tokens.css, look.css, fonts.css) and the
// byte copies of ClickHouse Dash (css/vendor/) are outside this test.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";

const DIR = new URL("../../web/css/", import.meta.url);
const LAYER = new Set(["tokens.css", "look.css", "fonts.css"]);
const SHEETS = readdirSync(DIR).filter((f) => f.endsWith(".css") && !LAYER.has(f)).sort();
const text = (f) => readFileSync(new URL(f, DIR), "utf8");
const noComments = (css) => css.replace(/\/\*[\s\S]*?\*\//g, "");

// The scales of the copied tokens (vendor/chdash/00-tokens.css) and of tokens.css. Each value is the same in every theme and media.
const SPACE = Object.fromEntries([2, 4, 6, 8, 10, 12, 16, 20, 24, 32, 40, 48, 64, 80].map((n) => [`${n}px`, `--space-${n}`]));
const RADIUS = { "3px": "--r-xs", "4px": "--r-sm", "6px": "--r-md", "8px": "--r-lg", "999px": "--r-pill" };
const Z = { "-1": "--z-below", 1: "--z-raised", 2: "--z-sticky", 3: "--z-sticky-top", 4: "--z-overlay", 5: "--z-control", 8: "--z-panel", 12: "--z-nav", 20: "--z-float",
  30: "--z-drawer", 50: "--z-header", 70: "--z-dropdown", 90: "--z-popover", 120: "--z-modal", 500: "--z-menu", 1000: "--z-tooltip", 1300: "--z-toast" };
const FONT = { "12px": "--fs-sm", "14px": "--fs-md", "16px": "--fs-xl", "20px": "--fs-2xl", "32px": "--fs-display" };

function scaleOf(prop) {
  if (/^(?:(?:padding|margin)(?:-(?:top|right|bottom|left|block|inline)(?:-(?:start|end))?)?|gap|row-gap|column-gap|inset(?:-(?:block|inline)(?:-(?:start|end))?)?)$/.test(prop)) return SPACE;
  if (/^border(?:-(?:top|bottom)-(?:left|right)|-(?:start|end)-(?:start|end))?-radius$/.test(prop)) return RADIUS;
  if (prop === "z-index") return Z;
  if (prop === "font-size") return FONT;
  return null;
}

/** The parts of a value at the top level (not inside a function). */
function parts(value) {
  const out = [];
  let depth = 0;
  let cur = "";
  for (const ch of value) {
    if (ch === "(") depth += 1;
    if (ch === ")") depth -= 1;
    if (ch === " " && depth === 0) {
      out.push(cur);
      cur = "";
    } else cur += ch;
  }
  out.push(cur);
  return out;
}

test("D8: a rule names the scale token for a spacing, a radius, a z-index or a font size that has one", () => {
  const found = [];
  for (const f of SHEETS) {
    for (const m of noComments(text(f)).matchAll(/(?<![\w-])([a-z-]+)\s*:\s*([^;{}]+?)\s*(?:!important\s*)?(?=;|\})/g)) {
      const scale = scaleOf(m[1]);
      if (!scale) continue;
      for (const part of parts(m[2].trim())) if (Object.hasOwn(scale, part)) found.push(`${f}: ${m[1]}: ${m[2].trim()} (${part} is var(${scale[part]}))`);
    }
  }
  assert.deepEqual(found, []);
});

test("D8, C17: the spinner turns in the time of its token", () => {
  assert.match(text("components.css"), /\.icon--spin \{ animation: icon-spin var\(--dur-spin\) linear infinite; \}/);
});

test("D11: the classes that no code makes have no rule", () => {
  const dead = ["faint", "mono", "truncate", "icon--muted", "icon--ok", "icon--warn", "icon--error", "icon--info", "form-label", "form-row__hint", "form-grid",
    "dot--ok", "dot--warn", "dot--error", "dot--info", "callout--success", "callout--error", "card__head", "card__body", "toolbar__sep", "toolbar__spacer",
    "select__error", "view-panel__bar", "chartCore__legendMode", "ogroup__note", "jsontext--tall", "is-off"];
  const found = [];
  for (const f of SHEETS) {
    const css = noComments(text(f));
    for (const c of dead) if (new RegExp(`\\.${c.replace(/-/g, "\\-")}(?![\\w-])`).test(css)) found.push(`${f}: .${c}`);
  }
  assert.deepEqual(found, []);
});

test("D11: the global rules are not copied, and no rule sets a duration on every element", () => {
  const copies = SHEETS.filter((f) => f !== "base.css" && /(^|\})[^{}]*\s\[hidden\]\s*\{\s*display:\s*none\s*!important;\s*\}/.test(noComments(text(f))));
  assert.deepEqual(copies, [], "only base.css hides [hidden]");
  assert.match(noComments(text("base.css")), /\[hidden\] \{ display: none !important; \}/);
  assert.doesNotMatch(noComments(text("base.css")), /\*\s*\{\s*animation-duration/);
});

test("D12: the Hune tokens that no rule and no script reads are not defined", () => {
  const all = [...SHEETS, ...LAYER].map((f) => noComments(text(f))).join("\n");
  for (const t of ["--page-max", "--field-w", "--menu-min-w", "--surface-hover", "--editor-border", "--viz-text", "--viz-transparent"]) {
    assert.doesNotMatch(all, new RegExp(`${t}\\s*:`), `${t} is defined`);
  }
});
