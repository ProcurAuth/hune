// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-212: the format of a draft (22.8 rule 3) and the items of a step (22.2, 30a.12c): the text item of a fixed channel and the object item of a
// destination `{ channel, to, label }`. The checks cover the format that the page writes, the identity of an item, the add and the remove of an item,
// the body of the test of an item, the canonical order of a destination and of the optional texts, and the rights that a save needs (27.7).
import test from "node:test";
import assert from "node:assert/strict";
import * as M from "../../web/js/alert/builder_model.js";

const base = () => ({ format_version: 1, uid: "a", title: "A", notify: [{ after: "0m", channels: ["ops"] }, { after: "10m", channels: ["pager"] }] });
const dest = (to = "311", extra = {}) => ({ channel: "chat-bot", to, label: "Ops chat", ...extra });

test("the format is 2 if and only if one item is an object, else 1 (22.8 rule 3)", () => {
  assert.equal(M.formatOf(base()), 1);
  const one = M.addItem(base(), 0, dest());
  assert.equal(M.formatOf(one), 2);
  assert.equal(M.withFormat(one).format_version, 2);
  assert.equal(M.withFormat(M.removeItem(one, 0, 1)).format_version, 1, "the last destination goes: the format is 1 again");
  assert.deepEqual(M.withFormat(base()), base());
  assert.deepEqual(M.withFormat({ ...base(), format_version: undefined }).format_version, 1);
  assert.equal(M.withFormat({ ...base(), format_version: 3 }).format_version, 3, "another value stays: the server says why");
  assert.equal(M.withFormat({ ...one, format_version: 1 }).format_version, 2);
  const { format_version: ignored, ...bare } = one;
  assert.equal(M.withFormat(bare).format_version, 2, "a draft with no format member gets the format of its items");
  assert.equal(M.hasDestination(base()), false);
  assert.equal(M.hasDestination(one), true);
});

test("an item is a text or an object: its name, its identity and its step (22.2 rules 3 and 4)", () => {
  assert.equal(M.itemName("ops"), "ops");
  assert.equal(M.itemName(dest()), "chat-bot");
  assert.equal(M.itemName(5), "");
  assert.equal(M.isDestination(dest()), true);
  assert.equal(M.isDestination("ops"), false);
  assert.notEqual(M.itemKey(dest("1")), M.itemKey(dest("2")), "the pair channel and to is the identity");
  assert.equal(M.itemKey(dest("1", { label: "other" })), M.itemKey(dest("1")), "the label is not part of it");
  const d = M.addItem(M.addItem(base(), 1, dest("1")), 1, dest("2"));
  assert.equal(M.stepOfItem(d, "ops"), 0);
  assert.equal(M.stepOfItem(d, dest("2")), 1);
  assert.equal(M.stepOfItem(d, dest("3")), -1);
  assert.equal(M.holdsDestination(d, "chat-bot", "1"), true);
  assert.equal(M.holdsDestination(d, "chat-bot", "9"), false);
  assert.deepEqual(M.stepItems(d, 1), ["pager", dest("1"), dest("2")]);
  assert.deepEqual(M.stepItems(d, 7), []);
});

test("the destination of a picked target has the object form with the label of the server (30.17)", () => {
  assert.deepEqual(M.destinationItem("team-discord", { id: "311", name: "ops", label: "Hune team › Ops › #alerts" }), { channel: "team-discord", to: "311", label: "Hune team › Ops › #alerts" });
  assert.deepEqual(M.destinationItem("chat-bot", { id: -100123, title: "Ops" }), { channel: "chat-bot", to: "-100123" }, "no label gives no member label");
});

test("the remove of the last item of a step leaves the step with no member channels, and the other steps stay", () => {
  const d = M.removeItem(base(), 0, 0);
  assert.deepEqual(d.notify[0], { after: "0m" });
  assert.deepEqual(d.notify[1], base().notify[1]);
  assert.deepEqual(M.removeItem(M.addItem(base(), 0, dest()), 0, 0).notify[0].channels, [dest()]);
});

test("the body of the test of an item: {} for a fixed channel, { to, alert } for a destination, no free text (28.10, 30a.12c)", () => {
  const draft = { ...base(), unit: "percent", message: "{{title}}", series_line: "{{key}}", notify: [{ after: "0m", channels: ["ops", dest()] }, { after: "5m", channels: ["pager"] }] };
  assert.deepEqual(M.testBody(draft, "ops"), {});
  assert.deepEqual(M.testBody(draft, dest()), { to: "311", alert: { uid: "a", title: "A", steps: 2, unit: "percent", message: "{{title}}", series_line: "{{key}}" } });
  assert.deepEqual(M.testBody({ ...draft, message: undefined, series_line: "", unit: undefined }, dest()), { to: "311", alert: { uid: "a", title: "A", steps: 2 } });
  assert.equal(M.testBody({ ...draft, title: "" }, dest()), null, "the route needs the title");
  assert.equal(M.testBody({ ...draft, uid: undefined }, dest()), null);
  assert.deepEqual(M.testBody({ ...draft, title: "" }, "ops"), {}, "a fixed channel needs no alert");
});

test("the canonical order puts message and series_line after notify and channel, to, label in a destination (22.7)", () => {
  const draft = { series_line: "{{key}}", message: "m", notify: [{ channels: [{ label: "L", to: "1", channel: "chat-bot" }, "ops"], after: "0m" }], title: "A", format_version: 2 };
  const out = M.canonicalOrder(draft);
  assert.deepEqual(Object.keys(out), ["format_version", "title", "notify", "message", "series_line"]);
  assert.deepEqual(Object.keys(out.notify[0]), ["after", "channels"]);
  assert.deepEqual(Object.keys(out.notify[0].channels[0]), ["channel", "to", "label"]);
});

test("a save needs alert.channel.write on the bots with a destination that is new or changed (27.7, 30a.15)", () => {
  const stored = { ...base(), format_version: 2, notify: [{ after: "0m", channels: ["ops", dest("1")] }] };
  const same = M.saveNeeds(stored, stored);
  assert.deepEqual(same.destinations, []);
  assert.deepEqual(same.channels, ["chat-bot", "ops"].sort((a, b) => (stored.notify[0].channels.map(M.itemName).indexOf(a) - stored.notify[0].channels.map(M.itemName).indexOf(b))));
  const added = M.addItem(stored, 0, dest("2"));
  assert.deepEqual(M.saveNeeds(added, stored).destinations, ["chat-bot"]);
  assert.deepEqual(M.saveNeeds(added, null).destinations, ["chat-bot"], "a new alert: each destination is new");
  const moved = { ...stored, notify: [{ after: "0m", channels: ["ops", dest("1", { label: "Renamed" })] }] };
  assert.deepEqual(M.saveNeeds(moved, stored).destinations, [], "a new label with the same pair is not a new destination");
  assert.deepEqual(M.saveNeeds(M.addItem(base(), 0, { channel: "team-discord", to: "9" }), base()).destinations, ["team-discord"]);
});

test("the limits of the texts come from session.alerting.parse_limits, with the values of 22.22 as the fallback (30.18)", () => {
  assert.deepEqual(M.limitsOf({}), { messageChars: 500, seriesLineChars: 200, labelChars: 100, folderIdChars: 40 });
  assert.deepEqual(M.limitsOf({ alerting: { parse_limits: { message_chars: 400, series_line_chars: 100, label_chars: 50, folder_id_chars: 30 } } }),
    { messageChars: 400, seriesLineChars: 100, labelChars: 50, folderIdChars: 30 });
  assert.equal(M.limitsOf({ alerting: { parse_limits: { message_chars: "x" } } }).messageChars, 500, "no coercion: a bad value keeps the fallback");
});

test("a stored draft of format 1 or 2 is read, another format is discarded (22.8)", () => {
  const rec = (v) => JSON.stringify({ base_etag: null, base_version: 0, subject: "user:a", folder: "f", document: { ...base(), format_version: v }, updated_at_ms: 1, json_text: null });
  for (const v of [1, 2]) assert.ok(M.readAlertRecord(rec(v), null, "user:a").draft, `format ${v}`);
  assert.equal(M.readAlertRecord(rec(3), null, "user:a").discard, "format");
});
