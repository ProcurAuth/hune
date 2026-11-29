// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-106 (4.33i, rules 4, 5 and 6; 10.3h): the readers of the text rows of the clock form. A reader gives { value } or { error }. It never trims,
// repairs or changes a text: the text that a person writes is the text that applies, or it is refused with an error.
import test from "node:test";
import assert from "node:assert/strict";
import { CLOCK_PARSERS } from "../../web/js/editor/forms/clock_parse.js";

const refused = (reader, text) => {
  const r = CLOCK_PARSERS[reader](text);
  assert.ok("error" in r && !("value" in r), `${reader} ${JSON.stringify(text)} gives ${JSON.stringify(r)}`);
  return r.error;
};

test("FE-106: the readers of the zone, the target, the colour and the size refuse a text with spaces around it", () => {
  assert.deepEqual(CLOCK_PARSERS.zone("utc"), { value: "utc" });
  assert.deepEqual(CLOCK_PARSERS.zone("Europe/Paris"), { value: "Europe/Paris" });
  assert.deepEqual(CLOCK_PARSERS.zone("$tz"), { value: "$tz" });
  for (const text of [" utc", "utc ", " Europe/Paris", "Europe/Paris\t", " $tz", " browser"]) refused("zone", text);
  assert.deepEqual(CLOCK_PARSERS.target("2026-12-01 09:00:00"), { value: "2026-12-01 09:00:00" });
  assert.deepEqual(CLOCK_PARSERS.target(""), { value: null });
  for (const text of [" 2026-12-01 09:00:00", "2026-12-01 09:00:00 ", " "]) refused("target", text);
  // A text with a placeholder is valid as it is written: the reader keeps its spaces and never trims them.
  assert.deepEqual(CLOCK_PARSERS.target(" $release "), { value: " $release " });
  assert.deepEqual(CLOCK_PARSERS.colour("semi-dark-blue"), { value: "semi-dark-blue" });
  assert.deepEqual(CLOCK_PARSERS.colour("#336699"), { value: "#336699" });
  assert.deepEqual(CLOCK_PARSERS.colour(""), { value: null });
  for (const text of [" semi-dark-blue", "#336699 ", " #336699", "  "]) refused("colour", text);
  assert.deepEqual(CLOCK_PARSERS.size("40"), { value: 40 });
  assert.deepEqual(CLOCK_PARSERS.size(""), { value: null });
  for (const text of [" 40", "40 ", "  "]) refused("size", text);
});

test("FE-106: the reader of the target refuses a control character in a text with a placeholder", () => {
  assert.deepEqual(CLOCK_PARSERS.target("$release"), { value: "$release" });
  assert.deepEqual(CLOCK_PARSERS.target("${a} ${b}"), { value: "${a} ${b}" });
  for (const bad of ["$a\n", "$a\tb", "\u0000$a", "$a\u007f", "a\r\n$b", "$a\u001fb"]) assert.match(refused("target", bad), /control character/i, JSON.stringify(bad));
});
