// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-210: the Message section of the alert editor (28.3 rules 20 to 31, 30a.12b). The pure functions of alert/message.js run the shared vector file
// FE-210-alert-message.json: the Rust renderer reads the same file. The file is closed: a member that the runner does not know, a case with no
// expected value and a repeated id fail the test (32.4 rule 3). A second part runs the section with a fake DOM.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { installFakeDom } from "./fake_dom.mjs";
import * as M from "../../web/js/alert/message.js";

installFakeDom();

const FILE = JSON.parse(readFileSync(new URL("./vectors/FE-210-alert-message.json", import.meta.url), "utf8"));
const FILE_MEMBERS = ["id", "paragraph", "note", "limits", "stay", "bounds", "sizes", "refusals", "grammar", "render"];
const CASE_MEMBERS = {
  sizes: ["id", "vector", "member", "template", "type", "size"],
  refusals: ["id", "vector", "member", "template", "channels", "error", "note"],
  grammar: ["id", "vector", "member", "template", "errors", "note"],
  render: ["id", "vector", "type", "message", "series_line", "input", "subject", "expect", "note"],
};

test("FE-210 the vector file is closed: no unknown member, no case without an expected value, no repeated id", () => {
  assert.deepEqual(Object.keys(FILE).sort(), [...FILE_MEMBERS].sort());
  const ids = new Set();
  for (const [group, members] of Object.entries(CASE_MEMBERS)) {
    assert.ok(Array.isArray(FILE[group]) && FILE[group].length > 0, `${group} has no case`);
    for (const c of FILE[group]) {
      for (const key of Object.keys(c)) assert.ok(members.includes(key), `${c.id}: unknown member ${key}`);
      for (const key of members.filter((k) => !["note", "subject", "vector"].includes(k))) assert.ok(Object.hasOwn(c, key), `${c.id}: no ${key}`);
      assert.ok(c.id.startsWith("FE-210-") && !ids.has(c.id), `bad or repeated id ${c.id}`);
      ids.add(c.id);
    }
  }
});

test("FE-210 the bounds, the limits and the 501 units equal the table of 28.3 rule 27", () => {
  assert.deepEqual(M.BOUNDS.discord, FILE.bounds.discord);
  assert.deepEqual(M.BOUNDS.telegram, FILE.bounds.telegram);
  assert.deepEqual(M.TYPE_LIMITS, FILE.limits);
  assert.equal(M.STAY_UNITS, FILE.stay);
  assert.equal(M.STAY_UNITS, 31 + 22 + 408 + 29 + 4 + 7, "until, closed, reason, and M more, 4 line ends and [TEST] ");
  assert.equal(M.variableBound("discord", "label.team"), 1024);
  assert.equal(M.variableBound("telegram", "label.team"), 512);
  assert.equal(M.variableBound("discord", "nothing"), 0);
  assert.equal(M.variableBound("email", "title"), 0);
});

test("FE-210 the worst-case size of a template is the size of the server (AL-V73 to AL-V76)", () => {
  for (const c of FILE.sizes) assert.equal(M.worstSize(c.member, c.template, c.type), c.size, `${c.id} ${c.vector || ""}`);
});

test("FE-210 the length check gives out_of_range with the sentence of the server, for the first breach in the order of notify (28.3 rule 28)", () => {
  for (const c of FILE.refusals) {
    const got = M.lengthProblems({ [c.member]: c.template }, c.channels);
    if (c.error === null) assert.deepEqual(got, [], c.id);
    else {
      assert.equal(got.length, 1, c.id);
      assert.deepEqual({ code: got[0].code, pointer: got[0].pointer, message: got[0].message }, c.error, c.id);
    }
  }
});

test("FE-210 the grammar and the names of 28.3 rules 21 to 23: bad_format with the line and the column of the {{, out_of_range for the length", () => {
  for (const c of FILE.grammar) {
    const got = M.templateProblems(c.member, c.template);
    assert.deepEqual(got.map((p) => ({ code: p.code, line: p.line, column: p.column })), c.errors, c.id);
    for (const p of got) assert.equal(p.pointer, `/${c.member}`);
  }
  const first = M.templateProblems("message", "{{lag}}{{ title}}");
  assert.deepEqual(first.map((p) => [p.line, p.column]), [[1, 1], [1, 8]], "the first problem is the first fault of the text, as the server gives it");
  const unknown = M.templateProblems("message", "{{lag}}")[0];
  assert.equal(unknown.message, "Unknown variable lag. Variables: title, uid, level, word, step, since, at, link, count, max, max_key.");
  assert.match(M.templateProblems("series_line", "{{lag}}")[0].message, /Variables: title, uid, level, word, step, since, at, link, count, max, max_key, key, value, raw, unit, label\.<name>\.$/);
});

test("FE-210 the preview renders the texts of AL-N23 to AL-N30 and the fixed text of AL-N01, AL-N02 and AL-N25 byte for byte", () => {
  for (const c of FILE.render) {
    const out = M.renderText({ type: c.type, message: c.message, series_line: c.series_line, row: c.input });
    assert.equal(out.text, c.expect, c.id);
    if (c.subject) assert.equal(out.subject, c.subject, c.id);
    if (c.type !== "email") assert.equal(out.subject, null);
  }
});

test("FE-210 the rule of fit lists fewer series down to 0, never cuts a key, and counts the text after the escape (28.3 rules 14 and 15, AL-N12)", () => {
  const key = (i) => `k=${String(i).padStart(2, "0")}${"a".repeat(496)}`;
  const series = Array.from({ length: 10 }, (_, i) => ({ key: key(i), value_text: "61.2%", raw: 61.2, level: "critical", clearing: false }));
  const row = { kind: "firing", row: "opened", word: "FIRING", level: "critical", step: { k: 1, n: 2 }, since: "2026-12-01T12:03:00.000Z", at: "2026-12-01T12:03:30.000Z",
    title: "API error rate while the API answers", uid: "api-errors", unit: "percent", link: "https://hune.example.org/alerts#alert=api-errors", max_listed: 10, series };
  const tg = M.renderText({ type: "telegram", row });
  assert.equal(tg.listed, 7);
  assert.equal(tg.more, 3);
  assert.equal(tg.units, 3865);
  const dc = M.renderText({ type: "discord", row });
  assert.equal(dc.listed, 3);
  assert.equal(dc.more, 7);
  assert.equal(dc.units, 1782);
  assert.ok(dc.text.includes(key(0)) && !dc.text.includes(key(5)));
  assert.equal(M.renderText({ type: "email", row }).listed, 10, "email has no limit");
});

test("FE-210 the Discord escape is the set of 28.7 rule 4 and the link is never escaped", () => {
  assert.equal(M.escapeDiscord("a\\*_~`|><#-[]()@:b=/."), "a\\\\\\*\\_\\~\\`\\|\\>\\<\\#\\-\\[\\]\\(\\)\\@\\:b=/.");
  const row = { kind: "firing", row: "opened", word: "FIRING", level: "critical", step: { k: 1, n: 1 }, since: "s", at: "a", title: "T", uid: "ch_1", unit: "none",
    link: "https://x.example/alerts#alert=ch_1", max_listed: 5, series: [{ key: "host=ch_1", value_text: "ch*2", raw: 1, level: "critical", clearing: false }] };
  const dc = M.renderText({ type: "discord", row }).text;
  assert.ok(dc.includes("host=ch\\_1: ch\\*2 (critical)") && dc.includes("link: https://x.example/alerts#alert=ch_1"));
  const tg = M.renderText({ type: "telegram", row }).text;
  assert.ok(tg.includes("host=ch_1: ch*2 (critical)"));
});

test("FE-210 the tone of the counter: green below 90 %, amber from 90 %, red above the limit (30a.12b)", () => {
  assert.equal(M.toneOf(1799, 2000), "ok");
  assert.equal(M.toneOf(1800, 2000), "warn");
  assert.equal(M.toneOf(2000, 2000), "warn");
  assert.equal(M.toneOf(2001, 2000), "error");
  assert.deepEqual(M.strictestChannel("message", "{{title}}", [{ name: "t", type: "telegram" }, { name: "d", type: "discord" }, { name: "m", type: "email" }]), { name: "d", type: "discord", size: 757, limit: 2000 });
  assert.equal(M.strictestChannel("message", "x", [{ name: "m", type: "email" }]), null);
});

test("FE-210 the preview row: the sample series of 28.10 rule 6 with no result, the series in breach of a Dry run else", () => {
  const draft = { title: "Orders backlog", uid: "orders-backlog", unit: "percent", notify: [{}, {}] };
  const sample = M.previewRow({ draft, result: null, link: "https://h.example/alerts#alert=orders-backlog", now: Date.UTC(2026, 11, 1, 12, 3, 30) });
  assert.equal(sample.sample, true);
  assert.equal(M.renderText({ type: "telegram", row: sample.row }).text,
    "[warning] TEST Orders backlog (orders-backlog)\nstep: 1 of 2\nsince: 2026-12-01T12:03:30.000Z\nat: 2026-12-01T12:03:30.000Z\n1 series:\n- sample=1: 42% (warning)\nlink: https://h.example/alerts#alert=orders-backlog");
  const result = { class: "decided", at: "2026-12-01T12:00:00.000Z", condition: [{ key: "host=a", verdict: "breach", value: 5, level: "warning" }, { key: "host=b", verdict: "breach", value: 9, level: "critical" }, { key: "host=c", verdict: "ok", value: 1 }] };
  const live = M.previewRow({ draft, result, link: "l", now: 0 });
  assert.equal(live.sample, false);
  assert.deepEqual(live.row.series.map((s) => s.key), ["host=b", "host=a"]);
  assert.equal(live.row.level, "critical");
  assert.deepEqual(M.resultLabelNames({ condition: [{ key: "host=a, team=x" }, { key: "host=b" }] }), ["host", "team"]);
  assert.deepEqual(M.labelsOfKey("host=a, team=x"), { host: "a", team: "x" });
});
