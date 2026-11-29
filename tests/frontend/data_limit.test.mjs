// SPDX-License-Identifier: MIT OR Apache-2.0
// The state `data-limit` of the panel frame (9.11): it is a kept state, and its message has the look of the message of the map.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { KEPT_STATES } from "../../web/js/panel_wait.js";

const read = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), "utf8");
// The declarations of the rule `selector` in a sheet, as a list of "name: value" texts.
const rule = (sheet, selector) => {
  const start = sheet.indexOf(`${selector} {`);
  assert.ok(start >= 0, `${selector} is in the sheet`);
  return sheet.slice(sheet.indexOf("{", start) + 1, sheet.indexOf("}", start)).split(";").map((d) => d.trim()).filter(Boolean);
};

test("data-limit is a kept state, with the other states of a cap, the empty state and the error", () => {
  for (const state of ["empty", "error", "timeline-limit", "bucket-limit", "geo-limit", "data-limit"]) assert.ok(KEPT_STATES.includes(state), state);
  for (const state of ["idle", "queued", "loading", "ready", "text-limit"]) assert.ok(!KEPT_STATES.includes(state), `${state} is not kept`);
});

test("the frame reads the kept states from the list, and no other list of states is in the frame", () => {
  const frame = read("web/js/panel_frame.js");
  assert.ok(frame.includes("KEPT_STATES.includes(root.dataset.state)"));
  assert.ok(!frame.includes('"geo-limit"'), "the frame holds no copy of the list");
});

test("the message of data-limit has the declarations of .geo__limit in a sheet that every page loads", () => {
  const shell = read("web/shell.html");
  assert.ok(shell.includes("/css/dashboard.css"), "the shell links the sheet");
  assert.deepEqual(rule(read("web/css/dashboard.css"), ".panel-limit"), rule(read("web/css/panel-geomap.css"), ".geo__limit"));
});
