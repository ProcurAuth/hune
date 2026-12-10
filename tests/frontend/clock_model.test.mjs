// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-105 to FE-107 (4.33i, 9.19k): the patterns, the zone and the target, and the counts of the clock. The vectors are files of
// tests/frontend/vectors. The vectors of the patterns are also read by crates/hune-core/tests/document_clock.rs.
// The texts of FE-105 come from an independent implementation (Python, zoneinfo), so the model is not checked against itself.
import test from "node:test";
import { timingTest } from "./timing.mjs";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { TOKENS, autoSize, offsetLabel, checkPattern, clockView, countOf, countText, formatPattern, isWholePlaceholder, ordinal, parseTarget, resolveZone, weekday, widthText } from "../../web/js/clock_model.js";
import { zoneClock } from "../../web/js/zone.js";
import { zoneOffsetLabel } from "../../web/js/time.js";

const load = (name) => JSON.parse(readFileSync(new URL(`./vectors/${name}`, import.meta.url), "utf8"));
const P = load("FE-105-clock-patterns.json");
const Z = load("FE-106-clock-zone-target.json");
const C = load("FE-107-clock-counts.json");

// ---------------------------------------------------------------------------------------------------------------- FE-105

// The CPU time of the process in milliseconds: the number does not grow when other processes use the machine.
const cpuMs = () => { const u = process.cpuUsage(); return (u.user + u.system) / 1000; };

test("FE-105: the 21 tokens, and each token has its text at every instant of the vectors", () => {
  assert.equal(TOKENS.length, 21);
  assert.deepEqual([...TOKENS].sort(), [...P.tokens].sort());
  for (const v of P.valid) {
    assert.deepEqual(checkPattern(v.pattern), { ok: true }, v.pattern);
    for (const [ms, zone, text] of v.cases) {
      assert.equal(formatPattern(v.pattern, zoneClock(zone).parts(ms)), text, `${v.pattern} at ${ms} in ${zone}`);
    }
  }
  assert.equal(P.valid.length, 40);
});

test("FE-105: the ordinals 1st to 31st", () => {
  for (const [n, text] of P.ordinals) assert.equal(ordinal(n), text, String(n));
});

test("FE-105: the faults of the invalid patterns, with the place and the character", () => {
  assert.ok(P.invalid.length >= 29);
  for (const v of P.invalid) {
    const r = checkPattern(v.pattern);
    assert.equal(r.ok, false, JSON.stringify(v.pattern));
    assert.deepEqual([r.fault, r.at, r.char], [v.fault, v.at, v.char], JSON.stringify(v.pattern));
  }
});

test("FE-105: 64 bytes pass and 65 bytes fail, and the empty pattern is out of range", () => {
  for (const v of P.length) {
    assert.equal(new TextEncoder().encode(v.pattern).length, v.bytes);
    const r = checkPattern(v.pattern);
    if (v.fault === null) assert.equal(r.ok, true);
    else assert.deepEqual([r.ok, r.fault], [false, v.fault]);
  }
  assert.equal(checkPattern("").fault, "out_of_range");
  assert.equal(checkPattern(5).fault, "wrong_type");
});

test("FE-105: the weekday comes from the date, and a leap day exists", () => {
  assert.equal(weekday(2028, 2, 29), 2);
  assert.equal(weekday(2026, 11, 29), 0);
  assert.equal(formatPattern("dddd Do MMMM", { y: 2024, mo: 2, d: 29, h: 0, mi: 0, s: 0 }), "Thursday 29th February");
  assert.equal(formatPattern("hh:mm a", { y: 2026, mo: 1, d: 1, h: 0, mi: 5, s: 0 }), "12:05 am");
  assert.equal(formatPattern("h A", { y: 2026, mo: 1, d: 1, h: 12, mi: 5, s: 0 }), "12 PM");
  assert.equal(formatPattern("[Do] Do", { y: 2026, mo: 1, d: 22, h: 12, mi: 5, s: 0 }), "Do 22nd");
});

// ---------------------------------------------------------------------------------------------------------------- FE-106

test("FE-106: the zone of a clock, with a placeholder and the zone of the page", () => {
  for (const z of Z.zones) {
    const vars = z.vars || {};
    const expand = (t) => t.replace(/^\$\{?([A-Za-z0-9_]+)\}?$/, (whole, name) => (name in vars ? vars[name] : whole));
    assert.deepEqual(resolveZone(z.value, expand, z.page), z.expect, JSON.stringify(z));
  }
  assert.deepEqual(resolveZone("$tz", () => null, "utc"), { error: "Time zone  is not known." });
  for (const ok of ["$a", "${a}", `$${"a".repeat(63)}`, `$${"a".repeat(64)}`, "${" + "a".repeat(64) + "}"]) assert.equal(isWholePlaceholder(ok), true, ok);
  for (const bad of ["", "$", "${}", "$a$b", "x$a", "$a ", "${a:text}", `$${"a".repeat(65)}`, "${" + "a".repeat(65) + "}"]) assert.equal(isWholePlaceholder(bad), false, bad);
});

timingTest("FE-106: a long zone expansion costs no work beyond the cap of 64 code units", () => {
  const big = "x".repeat(5_000_000);
  const t0 = performance.now();
  const z = resolveZone("$tz", () => big, "utc");
  assert.ok(performance.now() - t0 < 20, `the refusal took ${performance.now() - t0} ms`);
  assert.equal(z.error, `Time zone ${"x".repeat(64)}\u2026 is not known.`);
  // A name of 64 units is judged by the browser, and a name of 65 units is refused at once with the message cut at 64.
  assert.equal(resolveZone("$tz", () => "y".repeat(65), "utc").error, `Time zone ${"y".repeat(64)}\u2026 is not known.`);
  assert.equal(resolveZone("$tz", () => "y".repeat(64), "utc").error, `Time zone ${"y".repeat(64)} is not known.`);
  // Code points above U+FFFF count as one character in the message, as before.
  assert.equal(resolveZone("$tz", () => "\u{1F600}".repeat(40), "utc").error, `Time zone ${"\u{1F600}".repeat(40)} is not known.`);
  assert.equal(resolveZone("$tz", () => "\u{1F600}".repeat(70), "utc").error, `Time zone ${"\u{1F600}".repeat(64)}\u2026 is not known.`);
});

test("FE-106: the grammar of the target, and its epoch time in a zone", () => {
  for (const t of Z.targets.valid) assert.ok(parseTarget(t), t);
  for (const t of Z.targets.invalid) assert.equal(parseTarget(t), null, JSON.stringify(t));
  assert.deepEqual(parseTarget("2026-12-01T09:04:05"), { y: 2026, mo: 12, d: 1, h: 9, mi: 4, s: 5 });
  for (const e of Z.epochs) {
    const w = parseTarget(e.target);
    assert.equal(zoneClock(e.zone).epoch(w.y, w.mo, w.d, w.h, w.mi, w.s), e.epoch, `${e.target} in ${e.zone}`);
  }
});

// ---------------------------------------------------------------------------------------------------------------- FE-107

test("FE-107: the text of a count in the three units", () => {
  for (const v of C.counts) {
    for (const unit of ["dtdurations", "dthms", "dtdhms"]) assert.equal(countText(unit, v.seconds), v[unit], `${v.seconds} s in ${unit}`);
  }
});

test("FE-107: a countdown rounds up and a count-up rounds down, with the edges", () => {
  for (const e of C.edges) assert.deepEqual(countOf(e.mode, e.now, e.t), e.expect, JSON.stringify(e));
});

// ---------------------------------------------------------------------------------------------------------------- the lines

const BASE = {
  mode: "time", timezone: "Europe/Paris", tick: "second", time_format: "HH:mm:ss", time_size: null, time_bold: false, date_format: null, date_size: null, date_bold: false,
  zone_format: null, caption: null, target: null, count_unit: "dtdurations", edge_text: "00:00:00", font_mono: false, background: null,
};
const NOW = Date.UTC(2026, 6, 15, 13, 5, 9);
const view = (o, extra = {}) => {
  const cache = new Map();
  return clockView({ ...BASE, ...o }, { now: NOW, pageZone: "utc", expand: (t) => t, clockOf: (z) => cache.get(z) || cache.set(z, zoneClock(z)).get(z), memo: {}, ...extra });
};
const texts = (v) => v.lines.map((l) => `${l.role}:${l.text}`);

test("the lines come in the order date, time, zone, caption", () => {
  const v = view({ date_format: "YYYY-MM-DD", zone_format: "name_offset", caption: "Paris", date_bold: true, time_size: 40 });
  assert.deepEqual(texts(v), ["date:2026-07-15", "time:15:05:09", "zone:Europe/Paris", "zone:(UTC+02:00)", "caption:Paris"]);
  assert.deepEqual(v.lines.map((l) => l.size), [20, 40, 12, 12, 12]);
  assert.equal(v.lines[0].bold, true);
  assert.deepEqual(texts(view({ zone_format: "offset" })), ["time:15:05:09", "zone:UTC+02:00"]);
  assert.deepEqual(texts(view({ zone_format: "name", timezone: "utc" })), ["time:13:05:09", "zone:UTC"]);
});

test("an unknown zone shows the message in place of the time lines and keeps the caption", () => {
  const v = view({ timezone: "Mars/Olympus", date_format: "YYYY", zone_format: "name", caption: "c" });
  assert.deepEqual(texts(v), ["note:Time zone Mars/Olympus is not known.", "caption:c"]);
  assert.equal(v.zone, null);
});

test("a countdown and a count-up show the count, the edge text or a message", () => {
  const down = (o) => texts(view({ mode: "countdown", timezone: "utc", count_unit: "dthms", edge_text: "Done", ...o }));
  assert.deepEqual(down({ target: "2026-07-15 14:05:09" }), ["time:01:00:00"]);
  assert.deepEqual(down({ target: "2026-07-15 13:05:09" }), ["time:Done"]);
  assert.deepEqual(down({ target: "2026-07-15 12:00:00" }), ["time:Done"]);
  assert.deepEqual(down({ target: null }), ["note:no value found"]);
  assert.deepEqual(down({ target: "2026-02-30 00:00:00" }), ["note:invalid value"]);
  assert.deepEqual(down({ target: "$x" }), ["note:invalid value"]);
  assert.deepEqual(down({ target: "2026-07-15 14:05:09", edge_text: "" }), ["time:01:00:00"]);
  assert.deepEqual(down({ target: "2026-07-15 12:00:00", edge_text: "" }), []);
  const expand = (t) => t.replace("$t", "2026-07-15 14:05:10");
  assert.deepEqual(texts(view({ mode: "countdown", timezone: "utc", target: "$t", count_unit: "dtdurations" }, { expand })), ["time:1 hour, 0 minutes, 1 second"]);
  const up = (o) => texts(view({ mode: "countup", timezone: "utc", count_unit: "dtdhms", edge_text: "Soon", ...o }));
  assert.deepEqual(up({ target: "2026-07-14 13:05:08" }), ["time:1 d 00:00:01"]);
  assert.deepEqual(up({ target: "2026-07-16 00:00:00" }), ["time:Soon"]);
  // The target is a clock time in the zone of the clock.
  assert.deepEqual(down({ timezone: "Asia/Tokyo", target: "2026-07-15 22:05:09" }), ["time:Done"]);
  assert.deepEqual(down({ timezone: "Asia/Tokyo", target: "2026-07-15 23:05:09" }), ["time:01:00:00"]);
});

test("the time zone of the page serves the value `dashboard`", () => {
  assert.deepEqual(texts(view({ timezone: "dashboard" }, { pageZone: "Asia/Tokyo" })), ["time:22:05:09"]);
  assert.deepEqual(texts(view({ timezone: "dashboard" }, { pageZone: "utc" })), ["time:13:05:09"]);
});

test("the offset of the zone line is the label of the time picker (9.9)", () => {
  for (const zone of ["utc", "Europe/Paris", "America/Los_Angeles", "Asia/Kolkata", "Asia/Kathmandu", "Australia/Lord_Howe", "browser"]) {
    for (const ms of P.instants) assert.equal(offsetLabel(ms, zoneClock(zone).parts(ms)), zoneOffsetLabel(ms, zone), `${zone} at ${ms}`);
  }
  assert.equal(offsetLabel(0, { y: 1970, mo: 1, d: 1, h: 5, mi: 45, s: 0 }), "UTC+05:45");
});

test("the automatic size follows the box, the other lines and the limits", () => {
  assert.equal(autoSize(400, 200, 0, 800), 50);
  assert.equal(autoSize(400, 60, 0, 800), 50);
  assert.equal(autoSize(400, 36, 0, 800), 30);
  assert.equal(autoSize(400, 100, 40, 800), 50);
  assert.equal(autoSize(4000, 4000, 0, 800), 200);
  assert.equal(autoSize(10, 10, 0, 800), 12, "the least size");
  assert.equal(autoSize(0, 100, 0, 800), 12);
  assert.equal(autoSize(100, 100, 0, 0), 12);
  assert.equal(widthText("12:34:56 PM"), "00:00:00 PM");
});

test("the model costs little: 200 clocks for 120 ticks", () => {
  const zones = ["Europe/Paris", "America/New_York", "Asia/Tokyo", "utc", "browser", "Asia/Kolkata", "Australia/Sydney", "America/Los_Angeles"];
  const clocks = Array.from({ length: 200 }, (_, i) => ({ o: { ...BASE, timezone: zones[i % zones.length], date_format: "YYYY-MM-DD", zone_format: "offset" }, cache: new Map(), memo: {} }));
  const run = (t) => {
    for (const c of clocks) clockView(c.o, { now: t, pageZone: "utc", expand: (x) => x, memo: c.memo, clockOf: (z) => c.cache.get(z) || c.cache.set(z, zoneClock(z)).get(z) });
  };
  run(NOW);
  let best = Infinity;
  for (let k = 0; k < 7; k++) {
    const t0 = cpuMs();
    for (let i = 0; i < 120; i++) run(NOW + i * 1000);
    best = Math.min(best, (cpuMs() - t0) / 120);
  }
  console.log(`# clock model: ${best.toFixed(2)} ms for a tick of 200 clocks (best of 7, CPU time)`);
  assert.ok(best < 8, `${best} ms`);
});
