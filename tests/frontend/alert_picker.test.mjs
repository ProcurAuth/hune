// SPDX-License-Identifier: MIT OR Apache-2.0
// The settings side of the alert pages (30a.18, 30a.18a): the routes of alert/api.js for the targets, the find and the test; the pure functions of
// alert/picker.js and alert/bot.js; the picker, the page of a bot and the section lists with a fake DOM and a fake fetch. The checks are: the one read
// of the list, the filter, the keys, the pick, Reload and Retry, each empty state and each error of 30a.18a, no request for a reader with no right,
// and no markup for a name from Discord or Telegram.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { installFakeDom } from "./fake_dom.mjs";
import { FakeNode } from "./fake_dom.mjs";
import * as A from "../../web/js/alert/api.js";
import * as P from "../../web/js/alert/picker.js";
import * as B from "../../web/js/alert/bot.js";
import * as C from "../../web/js/alert/channels.js";

installFakeDom();
Object.defineProperty(FakeNode.prototype, "parentNode", { get() { return this.parent; } });
FakeNode.prototype.contains = function contains(other) {
  for (let n = other; n; n = n.parent) if (n === this) return true;
  return false;
};
FakeNode.prototype.click = function click() { this.dispatch("click"); };

const arrow = (key) => ({ key, preventDefault() {}, stopPropagation() {} });
const settle = () => new Promise((resolve) => setTimeout(resolve, 5));
const text = (node) => node.textContent;
const find = (root, id) => root.querySelector(`[data-testid="${id}"]`);
const findAll = (root, id) => root.querySelectorAll(`[data-testid="${id}"]`);
const names = (root) => findAll(root, "picker-option").map((n) => n.dataset.id);

/** A fake fetch: `routes` maps "METHOD path" (the query string cut) to a function that gives `{ status, body, headers }`. It returns the calls. */
function fakeFetch(routes) {
  const calls = [];
  globalThis.fetch = async (url, init) => {
    calls.push({ url, init });
    const path = url.split("?")[0];
    const handler = routes[`${init.method} ${url}`] || routes[`${init.method} ${path}`];
    const r = handler ? await handler(init, url) : { status: 404, body: { error: { code: "not_found", message: "no" } } };
    return new Response(JSON.stringify(r.body), { status: r.status || 200, headers: r.headers || {} });
  };
  return calls;
}
const failure = (status, code, extra = {}, headers = {}) => ({ status, headers, body: { error: { code, message: "no", retryable: status === 503, ...extra } } });

const ch = (id, name, type = 0) => ({ id, name, type, label: `Ops › #${name}` });
const GUILDS = [
  { id: "100", name: "Ops Alerts", hidden: 2, channels: [ch("1", "general"), ch("2", "Random")],
    categories: [{ id: "10", name: "Incidents", channels: [ch("3", "alerts"), ch("4", "status-updates", 5)] }, { id: "11", name: "On-call", channels: [ch("5", "pager")] }] },
  { id: "101", name: "Staging", hidden: 0, channels: [ch("6", "general")], categories: [] },
  { id: "102", name: "Sandbox", hidden: 1, channels: [], categories: [] },
];
const DISCORD = { kind: "discord", bot: { id: "200", name: "hune-ops" }, empty: null, guilds: GUILDS };
const CHATS = [
  { id: "-100", title: "Ops alerts", username: null, type: "channel", can_post: true, reason: null, label: "Ops chat › Ops alerts" },
  { id: "-200", title: "Platform team", username: "platform_team", type: "supergroup", can_post: true, reason: null, label: "Ops chat › Platform team" },
  { id: "-300", title: "Status feed", username: "acme_status", type: "channel", can_post: false, reason: "no_post_right", label: "Ops chat › Status feed" },
  { id: "311", title: "Alice", username: null, type: "private", can_post: true, reason: null, label: "Ops chat › Alice" },
];
const TELEGRAM = { kind: "telegram", bot: { id: "7001", name: "hune_ops_bot" }, empty: null, partial: false, chats: CHATS };
const FOUND = { id: "-900", title: "Shop alerts", username: "shop_alerts", type: "supergroup", can_post: true, reason: null, label: "Ops chat › Shop alerts" };

// --- the routes -------------------------------------------------------------------------------------------------------------------------

test("the routes of the targets, the find and the test (30.17): the path, the method, the body and the query", async () => {
  const calls = fakeFetch({
    "GET api/channels/ops-bot/targets": () => ({ body: DISCORD }),
    "GET api/channels/a%20b/targets": () => ({ body: { kind: "discord", guilds: [] } }),
    "GET api/channels/ops-chat/targets/find": () => ({ body: { kind: "telegram", chat: FOUND } }),
    "POST api/channels/ops-bot/test": () => ({ body: { channel: "ops-bot", form: "to", sent: true, at: "2026-12-01T10:00:00.000Z", elapsed_ms: 300 } }),
    "POST api/channels/ops-mail/test": () => ({ body: { channel: "ops-mail", form: "none", sent: true, at: "2026-12-01T10:00:00.000Z", elapsed_ms: 300 } }),
  });
  assert.deepEqual((await A.channelTargets("ops-bot")).guilds.length, 3);
  assert.deepEqual(await A.channelTargets("a b"), { kind: "discord", guilds: [] });
  assert.equal((await A.findChat("ops-chat", "@shop_alerts")).chat.id, "-900");
  await A.testChannel("ops-bot", { to: "5" });
  await A.testChannel("ops-mail");
  assert.deepEqual(calls.map((c) => [c.init.method, c.url]), [["GET", "api/channels/ops-bot/targets"], ["GET", "api/channels/a%20b/targets"],
    ["GET", "api/channels/ops-chat/targets/find?q=%40shop_alerts"], ["POST", "api/channels/ops-bot/test"], ["POST", "api/channels/ops-mail/test"]]);
  assert.deepEqual(JSON.parse(calls[3].init.body), { to: "5" });
  assert.deepEqual(JSON.parse(calls[4].init.body), {});
  assert.equal(calls[0].init.body, undefined);
});

test("the route that chose a target for a whole bot is removed (D192)", () => {
  assert.equal(A.setChannelTarget, undefined);
  const src = readFileSync(new URL("../../web/js/alert/api.js", import.meta.url), "utf8");
  assert.ok(!/api\/channels\/\$\{enc\(name\)\}\/target`/.test(src));
});

test("an error of the routes keeps the members that the page needs: reason, status, remote code and Retry-After", async () => {
  fakeFetch({
    "GET api/channels/ops-bot/targets": () => failure(502, "channel_failed", { channel: "ops-bot", reason: "status", status: 401, remote_code: null }),
    "POST api/channels/ops-bot/test": () => failure(503, "server_busy", {}, { "Retry-After": "4" }),
  });
  await assert.rejects(A.channelTargets("ops-bot"), (e) => e.code === "channel_failed" && e.extra.status === 401 && e.extra.reason === "status");
  await assert.rejects(A.testChannel("ops-bot", { to: "1" }), (e) => e.code === "server_busy" && e.extra.retry_after === "4" && P.retrySeconds(e) === 4);
});

// --- the pure functions -----------------------------------------------------------------------------------------------------------------

test("initials, hue and counts", () => {
  assert.equal(P.initials("Ops Alerts"), "OA");
  assert.equal(P.initials("staging"), "ST");
  assert.equal(P.initials("  "), "?");
  assert.equal(P.initials("a-b-c"), "AB");
  assert.equal(P.hueOf("100"), P.hueOf("100"));
  assert.ok(P.hueOf("anything") >= 0 && P.hueOf("anything") < 360);
  assert.deepEqual(P.guildCounts(GUILDS[0]), { usable: 5, total: 7 });
  assert.deepEqual(P.guildCounts(GUILDS[2]), { usable: 0, total: 1 });
  assert.deepEqual(P.answerCounts(DISCORD), { servers: 3, usable: 6, total: 9 });
  assert.deepEqual(P.answerCounts(TELEGRAM), { servers: 0, usable: 3, total: 4 });
  assert.deepEqual(P.answerCounts({ kind: "discord", guilds: [] }), { servers: 0, usable: 0, total: 0 });
});

test("the filter box of a picker (30a.18a): the name only, with no case, a first # ignored, an empty category leaves, the same name shows in two servers", () => {
  const f = P.filterGuild(GUILDS[0], "#ALERTS");
  assert.equal(f.count, 1);
  assert.deepEqual(f.categories.map((k) => [k.name, k.channels.map((c) => c.name)]), [["Incidents", ["alerts"]]]);
  assert.deepEqual(f.channels, []);
  assert.equal(P.filterGuild(GUILDS[0], "random").channels.length, 1);
  assert.equal(P.filterGuild(GUILDS[0], "incidents").count, 0, "the name of a category is not matched");
  assert.equal(P.filterGuild(GUILDS[0], "").count, 5);
  assert.equal(P.filterGuild(GUILDS[0], " general ").count, 1);
  const two = P.filterGuilds(GUILDS, "general");
  assert.deepEqual(two.map((g) => g.count), [1, 1, 0]);
  assert.deepEqual(P.filterChats(CHATS, "@PLATFORM").map((c) => c.id), ["-200"]);
  assert.deepEqual(P.filterChats(CHATS, "311").map((c) => c.id), ["311"]);
  assert.deepEqual(P.filterChats(CHATS, "").map((c) => c.id), ["-100", "-200", "-300", "311"], "the order of the answer stays");
});

test("the words of a chat and the texts of the empty states", () => {
  assert.deepEqual(["channel", "group", "supergroup", "private"].map(P.typeWord), ["Channel", "Group", "Supergroup", "Private chat"]);
  assert.equal(P.reasonText("no_post_right"), "The bot is not admin with Post messages");
  assert.match(P.reasonText("something"), /cannot post/);
  assert.equal(P.stateText(P.emptyState({ empty: "no_guilds" })), "The bot is in no server. Invite the bot with the scope bot, then reload.");
  assert.equal(P.stateText(P.emptyState({ empty: "no_channel", guilds: GUILDS })), "3 servers, no usable channel. The bot cannot send. No text or announcement channel where the bot has View Channel and Send Messages. Give these rights in a channel, then reload.");
  assert.equal(P.stateText(P.emptyState({ empty: "no_updates" })), "No chat seen in the last 24 hours. Send a message in the chat, then reload. Or find the chat by @name or id.");
  assert.equal(P.emptyState({ empty: null }), null);
  assert.equal(P.readAgeText(1000, 13000, "discord"), "Read from Discord 12 s ago");
  assert.equal(P.readAgeText(null, 13000, "discord"), null);
});

test("the errors of a read (30a.18a): the class, the status and the code", () => {
  const e = (code, extra) => ({ code, extra });
  const token = P.readError(e("channel_failed", { reason: "status", status: 401, remote_code: null }), "discord");
  assert.equal(token.level, "error");
  assert.equal(P.stateText(token), "Discord refused the bot token (401). Ask the operator to check the token of the block in the configuration file. Hune does not show the token.");
  assert.equal(P.readError(e("channel_failed", { reason: "status", status: 401 }), "telegram").head, "Telegram refused the bot token (401).");
  const upd = P.readError(e("channel_failed", { reason: "updates_unavailable", status: 409 }), "telegram");
  assert.equal(P.stateText(upd), "Telegram gives no list for this bot: it has a webhook, or another program reads its updates. Find the chat by @name or id.");
  assert.equal(P.stateText(P.readError(e("channel_failed", { reason: "too_large" }), "discord")), "The list is too large to read.");
  assert.deepEqual(P.readError(e("channel_failed", { reason: "dns", status: null }), "discord").text, ["class dns"]);
  assert.equal(P.readError(e("channel_failed", { reason: "dns" }), "discord").head, "Hune cannot reach Discord.");
  assert.deepEqual(P.readError(e("channel_failed", { reason: "status", status: 500, remote_code: 7 }), "discord").text, ["class status, status 500, code 7."]);
  const busy = P.readError(e("server_busy", { retry_after: "7" }), "discord");
  assert.equal(busy.level, "warning");
  assert.equal(busy.wait, 7);
  assert.match(busy.text[0], /Wait 7 s/);
  assert.equal(P.readError(e("alerting_unavailable", {}), "discord").level, "warning");
  assert.match(P.stateText(P.readError(e("network_error", {}), "discord")), /network_error/);
});

test("the state line of a bot (30a.18): each badge from the answer of the targets and from last_send", () => {
  const bot = { name: "ops-bot", type: "discord", writable: true, last_send: null };
  const read = (answer, error = null, status = answer ? "ok" : "error") => ({ status, answer, error });
  assert.deepEqual(B.botState(bot, read(DISCORD), false), { badge: "Ready", tone: "ok", text: "The bot is in 3 servers. 6 of 9 channels can take a message." });
  assert.equal(B.botState(bot, read({ ...DISCORD, guilds: [GUILDS[1]] }), false).text, "The bot is in 1 server. 1 of 1 channel can take a message.");
  assert.equal(B.botState({ ...bot, type: "telegram" }, read(TELEGRAM), false).text, "The bot is @hune_ops_bot. It can post in 3 of the 4 chats that it saw in 24 hours.");
  const none = B.botState(bot, read({ kind: "discord", empty: "no_guilds", guilds: [] }), false);
  assert.equal(none.badge, "Not set");
  assert.match(none.text, /^The bot is in no server\./);
  assert.equal(B.botState({ ...bot, type: "telegram" }, read({ kind: "telegram", empty: "no_updates", chats: [] }), false).badge, "Not set");
  assert.deepEqual(B.botState(bot, read(null, { code: "channel_failed", extra: { reason: "status", status: 401 } }), false).badge, "Error");
  assert.equal(B.botState(bot, read(null, { code: "server_busy", extra: { retry_after: "3" } }), false).badge, "Unknown");
  assert.equal(B.botState({ ...bot, type: "telegram" }, read(null, { code: "channel_failed", extra: { reason: "updates_unavailable", status: 409 } }), false).badge, "Not set");
  assert.equal(B.botState(bot, { status: "loading", answer: null }, false).badge, "Unknown");
  assert.equal(B.botState(bot, read(DISCORD), true).badge, "Unknown");
  // A reader with no right: the text comes from last_send only, with no count.
  const ro = { ...bot, writable: false };
  assert.deepEqual(B.botState(ro, null, false), { badge: "Unknown", tone: null, text: "No send in the kept rows: the bot is not checked yet." });
  assert.equal(B.botState({ ...ro, last_send: { result: "sent" } }, null, false).badge, "Ready");
  const failed = B.botState({ ...ro, last_send: { result: "failed", detail: "status 403, 3 attempts: final" } }, null, false);
  assert.deepEqual([failed.badge, failed.text], ["Error", "The last send failed: status 403, 3 attempts: final."]);
});

test("the paths of Used by (30a.18) and the texts of a test", () => {
  const used = [
    { uid: "a", title: "A", folder: { id: "x", title: "X" }, to: "5", label: "Ops › On-call › #pager" },
    { uid: "a", title: "A", folder: { id: "x", title: "X" }, to: "5", label: "Ops › On-call › #pager" },
    { uid: "b", title: "B", folder: { id: "x", title: "X" }, to: "5", label: "Ops › On-call › #pager" },
    { uid: "c", title: "C", folder: { id: "y", title: "Y" }, to: "6", label: "Ops › #general" },
  ];
  const paths = B.usedPaths(used);
  assert.deepEqual(paths.map((p) => [p.to, p.parts, p.alerts.map((a) => a.uid)]), [["5", ["Ops", "On-call", "#pager"], ["a", "b"]], ["6", ["Ops", "#general"], ["c"]]]);
  assert.deepEqual(B.pathParts("Ops chat › Ops alerts", "Ops chat"), ["Ops alerts"]);
  assert.deepEqual(B.pathParts("Ops chat › Ops alerts", null), ["Ops chat", "Ops alerts"]);
  assert.deepEqual(B.pathParts(null), []);
  assert.deepEqual(B.usedPaths([{ uid: "t", title: "T", folder: { id: "x", title: "X" }, to: null, label: null }])[0].parts, []);
  assert.deepEqual(B.testResult({ answer: { at: "2026-12-01T10:00:00.000Z" }, label: "Ops › #pager", now: Date.parse("2026-12-01T10:00:01.000Z") }), { tone: "ok", text: "Delivered to Ops › #pager, 1 s ago", wait: null });
  assert.equal(B.testResult({ error: { code: "channel_failed", extra: { reason: "destination_gone", status: 403, remote_code: 50013 } } }).text, "Test failed: status 403, class destination_gone, code 50013.");
  assert.equal(B.testResult({ error: { code: "channel_failed", extra: { reason: "dns", status: null, remote_code: null } } }).text, "Test failed: class dns.");
  assert.deepEqual(B.testResult({ error: { code: "server_busy", extra: { retry_after: "8" } } }), { tone: "warn", text: "Wait 8 s before another test", wait: 8 });
  assert.equal(B.testResult({ error: { code: "network_error", extra: {} } }).tone, "error");
});

// --- the source and the picker -----------------------------------------------------------------------------------------------------------

test("the source reads one time, reads again at load(), keeps the answer after a failed read and sets the wait after server_busy", async () => {
  let n = 0;
  const calls = fakeFetch({ "GET api/channels/ops-bot/targets": () => {
    n += 1;
    return n === 2 ? failure(503, "server_busy", {}, { "Retry-After": "5" }) : { body: DISCORD };
  } });
  let t = 1000;
  const source = P.createTargetSource("ops-bot", { now: () => t });
  assert.equal(source.state().status, "idle");
  const seen = [];
  source.subscribe((s) => seen.push(s.status));
  const first = source.load();
  assert.equal(source.load(), first, "a read that runs gives its own promise");
  await first;
  assert.equal(calls.length, 1);
  assert.equal(source.state().status, "ok");
  assert.equal(source.state().readAt, 1000);
  t = 2000;
  await source.load();
  assert.equal(source.state().status, "error");
  assert.ok(source.state().answer, "the answer of the first read stays");
  assert.equal(source.state().busyUntil, 7000);
  assert.deepEqual(seen, ["loading", "ok", "loading", "error"]);
  source.destroy();
});

function mountPicker(answer, type = "discord", extra = {}) {
  const calls = fakeFetch({
    "GET api/channels/ops-bot/targets": () => (answer.error ? answer.error : { body: answer }),
    "GET api/channels/ops-bot/targets/find": (init, url) => (url.endsWith("q=%40shop_alerts") ? { body: { kind: "telegram", chat: FOUND } } : failure(404, "chat_not_found")),
  });
  const source = P.createTargetSource("ops-bot", { now: () => Date.now() });
  const picks = [];
  const escapes = [];
  const picker = P.createPicker({ source, type, onPick: (t) => picks.push(t), onEscape: () => escapes.push(1), ...extra });
  return { calls, source, picker, picks, escapes, root: picker.el };
}

test("the Discord picker reads when it opens, shows the rail in the order of the answer and the head with the counts", async () => {
  const m = mountPicker(DISCORD);
  assert.match(text(m.root), /Reading/);
  await settle();
  assert.equal(m.calls.length, 1);
  assert.deepEqual(findAll(m.root, "picker-server").map((n) => n.dataset.id), ["100", "101", "102"]);
  assert.deepEqual(findAll(m.root, "picker-server").map((n) => n.textContent), ["OA", "ST", "SA"]);
  assert.equal(text(find(m.root, "picker-server-name")), "Ops Alerts");
  assert.equal(text(find(m.root, "picker-count")), "5 of 7 usable");
  // The loose channels first, then the categories, with the channels of each.
  assert.deepEqual(names(m.root), ["1", "2", "3", "4", "5"]);
  assert.deepEqual(findAll(m.root, "picker-category").map((n) => text(n)), ["Incidents", "On-call"]);
  assert.match(text(findAll(m.root, "picker-option")[3]), /status-updates.*Announcement/);
  assert.ok(!text(findAll(m.root, "picker-option")[0]).includes("Announcement"));
  assert.match(text(find(m.root, "picker-age")), /Read from Discord 0 s ago/);
  assert.equal(find(m.root, "picker-reload").getAttribute("aria-disabled"), null);
  m.picker.destroy();
});

test("a pick marks the row Selected and calls onPick; a row that the caller holds shows Added and cannot be picked", async () => {
  const m = mountPicker(DISCORD, "discord", { added: (id) => id === "5" });
  await settle();
  const row = (id) => findAll(m.root, "picker-option").find((n) => n.dataset.id === id);
  row("3").click();
  assert.equal(m.picks.length, 1);
  assert.deepEqual([m.picks[0].id, m.picks[0].name, m.picks[0].guild, m.picks[0].category, m.picks[0].kind], ["3", "alerts", "Ops Alerts", "Incidents", "discord"]);
  assert.equal(row("3").getAttribute("aria-selected"), "true");
  assert.match(text(row("3")), /Selected/);
  assert.equal(m.picker.chosen().id, "3");
  row("4").click();
  assert.equal(row("3").getAttribute("aria-selected"), "false");
  assert.equal(m.picks.length, 2);
  assert.match(text(row("5")), /Added/);
  assert.equal(row("5").getAttribute("aria-disabled"), "true");
  row("5").click();
  assert.equal(m.picks.length, 2, "an Added row is not picked");
  m.picker.reset();
  assert.equal(m.picker.chosen(), null);
  m.picker.destroy();
});

test("the filter matches the channel name only; a category with no match leaves; the other server shows its own match", async () => {
  const m = mountPicker(DISCORD);
  await settle();
  const filter = find(m.root, "picker-filter");
  filter.value = "#ALERTS";
  filter.dispatch("input");
  assert.deepEqual(names(m.root), ["3"]);
  assert.deepEqual(findAll(m.root, "picker-category").map((n) => text(n)), ["Incidents"]);
  filter.value = "zzz";
  filter.dispatch("input");
  assert.equal(text(find(m.root, "picker-count")), "5 of 7 usable");
  assert.match(text(m.root), /No channel matches/);
  filter.value = "";
  filter.dispatch("input");
  // The same name in two servers shows in the two servers.
  filter.value = "general";
  filter.dispatch("input");
  assert.deepEqual(names(m.root), ["1"]);
  findAll(m.root, "picker-server")[1].click();
  assert.equal(text(find(m.root, "picker-server-name")), "Staging");
  assert.deepEqual(names(m.root), ["6"]);
  m.picker.destroy();
});

test("a category opens and closes with its button", async () => {
  const m = mountPicker(DISCORD);
  await settle();
  const cat = () => findAll(m.root, "picker-category")[0];
  assert.equal(cat().getAttribute("aria-expanded"), "true");
  cat().click();
  assert.equal(cat().getAttribute("aria-expanded"), "false");
  assert.deepEqual(names(m.root), ["1", "2", "5"]);
  assert.match(text(cat()), /2$/, "a closed category shows its count");
  cat().click();
  assert.deepEqual(names(m.root), ["1", "2", "3", "4", "5"]);
  m.picker.destroy();
});

test("the keys: Down on the filter box, Up back, Home, End, Enter, Space and Escape", async () => {
  const m = mountPicker(DISCORD);
  await settle();
  const filter = find(m.root, "picker-filter");
  filter.focus();
  filter.dispatch("keydown", arrow("ArrowDown"));
  assert.equal(document.activeElement.dataset.key, "opt:1");
  const rows = () => findAll(m.root, "picker-option");
  rows()[0].dispatch("keydown", arrow("End"));
  assert.equal(document.activeElement.dataset.key, "opt:5");
  rows()[4].dispatch("keydown", arrow("Home"));
  assert.equal(document.activeElement.dataset.key, "opt:1");
  rows()[0].dispatch("keydown", arrow("ArrowUp"));
  assert.equal(document.activeElement, filter);
  rows()[1].dispatch("keydown", arrow(" "));
  assert.equal(m.picks.at(-1).id, "2");
  rows()[0].dispatch("keydown", arrow("Enter"));
  assert.equal(m.picks.at(-1).id, "1");
  filter.value = "pager";
  filter.dispatch("input");
  filter.dispatch("keydown", arrow("Enter"));
  assert.equal(m.picks.at(-1).id, "5", "Enter in the filter box picks the first option that shows");
  filter.dispatch("keydown", arrow("Escape"));
  assert.equal(m.escapes.length, 1);
  findAll(m.root, "picker-option")[0].dispatch("keydown", arrow("Escape"));
  assert.equal(m.escapes.length, 2);
  m.picker.destroy();
});

test("the arrow keys of the rail of the servers move the pick of the server", async () => {
  const m = mountPicker(DISCORD);
  await settle();
  const tabs = () => findAll(m.root, "picker-server");
  tabs()[0].dispatch("keydown", arrow("ArrowDown"));
  assert.equal(text(find(m.root, "picker-server-name")), "Staging");
  assert.equal(tabs()[1].getAttribute("aria-selected"), "true");
  tabs()[1].dispatch("keydown", arrow("End"));
  assert.equal(text(find(m.root, "picker-server-name")), "Sandbox");
  assert.match(text(m.root), /No usable channel in this server/);
  tabs()[2].dispatch("keydown", arrow("Home"));
  assert.equal(text(find(m.root, "picker-server-name")), "Ops Alerts");
  m.picker.destroy();
});

test("Reload reads again and the button stays present; it is off while a read runs and during the wait of server_busy", async () => {
  let t = 1000;
  const calls = fakeFetch({ "GET api/channels/ops-bot/targets": () => (calls.length === 2 ? failure(503, "server_busy", {}, { "Retry-After": "5" }) : { body: DISCORD }) });
  const source = P.createTargetSource("ops-bot", { now: () => t });
  const picker = P.createPicker({ source, type: "discord", now: () => t });
  await settle();
  const reload = () => find(picker.el, "picker-reload");
  assert.equal(calls.length, 1);
  reload().click();
  assert.equal(reload().getAttribute("aria-disabled"), "true", "off while the read runs");
  await settle();
  assert.equal(calls.length, 2);
  // The second read gave server_busy: the button says how long to wait and does nothing.
  assert.match(text(reload()), /Wait 5 s/);
  assert.equal(reload().getAttribute("aria-disabled"), "true");
  reload().click();
  await settle();
  assert.equal(calls.length, 2);
  assert.ok(names(picker.el).length > 0, "the list of the first read stays");
  assert.match(text(find(picker.el, "picker-state")), /Wait 5 s/);
  t = 7000;
  picker.destroy();
  source.destroy();
});

test("each empty state and each error of 30a.18a is one row in the place of the list, with Reload or Retry", async () => {
  const cases = [
    [{ ...DISCORD, empty: "no_guilds", guilds: [] }, /The bot is in no server\. Invite the bot with the scope bot, then reload\./, "status"],
    [{ ...DISCORD, empty: "no_channel", guilds: GUILDS }, /3 servers, no usable channel\. The bot cannot send\./, "status"],
    [{ error: failure(502, "channel_failed", { reason: "status", status: 401, remote_code: null }) }, /Discord refused the bot token \(401\)\. Ask the operator to check the token/, "alert"],
    [{ error: failure(502, "channel_failed", { reason: "dns", status: null, remote_code: null }) }, /Hune cannot reach Discord\./, "alert"],
    [{ error: failure(502, "channel_failed", { reason: "status", status: 500, remote_code: 7 }) }, /Cannot load the list\. class status, status 500, code 7\./, "alert"],
    [{ error: failure(502, "channel_failed", { reason: "too_large", status: null, remote_code: null }) }, /The list is too large to read\./, "alert"],
    [{ error: failure(503, "server_busy", {}, { "Retry-After": "7" }) }, /Wait 7 s, then retry\./, "alert"],
    [{ error: failure(503, "alerting_unavailable") }, /The alert state database does not answer\./, "alert"],
  ];
  for (const [answer, pattern, role] of cases) {
    const m = mountPicker(answer);
    await settle();
    const row = find(m.root, "picker-state");
    assert.ok(row, String(pattern));
    assert.match(text(row), pattern);
    assert.equal(row.getAttribute("role"), role);
    assert.equal(findAll(m.root, "picker-option").length, 0);
    assert.ok(find(m.root, "picker-reload"), "the button Reload is always there");
    if (answer.error) assert.ok(find(m.root, "picker-retry"), "an error has the button Retry");
    m.picker.destroy();
  }
  // The token of the block never shows.
  const m = mountPicker({ error: failure(502, "channel_failed", { reason: "status", status: 401, remote_code: null }) });
  await settle();
  assert.ok(!/token=|Authorization|Bearer|\d{6,}:[A-Za-z0-9_-]{20,}/.test(text(m.root)));
  m.picker.destroy();
});

test("Retry reads again, and a good answer replaces the error row", async () => {
  let n = 0;
  const calls = fakeFetch({ "GET api/channels/ops-bot/targets": () => { n += 1; return n === 1 ? failure(502, "channel_failed", { reason: "dns", status: null, remote_code: null }) : { body: DISCORD }; } });
  const source = P.createTargetSource("ops-bot");
  const picker = P.createPicker({ source, type: "discord" });
  await settle();
  assert.equal(findAll(picker.el, "picker-option").length, 0);
  find(picker.el, "picker-retry").click();
  await settle();
  assert.equal(calls.length, 2);
  assert.equal(names(picker.el).length, 5);
  assert.equal(find(picker.el, "picker-state"), null);
  picker.destroy();
  source.destroy();
});

test("a name from Discord or Telegram never goes through markup (9.1)", async () => {
  const bad = '<img src=x onerror="alert(1)">';
  const guilds = [{ id: "1", name: bad, hidden: 0, channels: [{ id: "9", name: bad, type: 0, label: bad }], categories: [{ id: "2", name: bad, channels: [{ id: "8", name: bad, type: 0, label: bad }] }] }];
  const m = mountPicker({ ...DISCORD, guilds });
  await settle();
  assert.equal(m.root.querySelectorAll("img").length, 0);
  assert.ok(text(m.root).includes(bad));
  m.picker.destroy();
  const t = mountPicker({ ...TELEGRAM, chats: [{ ...CHATS[0], title: bad, label: bad }] }, "telegram");
  await settle();
  assert.equal(t.root.querySelectorAll("img").length, 0);
  assert.ok(text(t.root).includes(bad));
  t.picker.destroy();
  for (const file of ["picker.js", "bot.js", "channels.js"]) {
    const src = readFileSync(new URL(`../../web/js/alert/${file}`, import.meta.url), "utf8");
    assert.ok(!/innerHTML|outerHTML|insertAdjacentHTML|document\.write/.test(src), file);
  }
});

test("the Telegram picker: one list in the order of the answer, the type word, @name or id, the reason of a chat that cannot be chosen", async () => {
  const m = mountPicker(TELEGRAM, "telegram");
  await settle();
  assert.deepEqual(names(m.root), ["-100", "-200", "-300", "311"]);
  assert.equal(text(find(m.root, "picker-count")), "3 of 4 can post");
  assert.match(text(m.root), /Chats seen in the last 24 hours/);
  const rows = findAll(m.root, "picker-option");
  assert.match(text(rows[0]), /Ops alerts.*Channel.*-100/);
  assert.match(text(rows[1]), /Platform team.*Supergroup.*@platform_team/);
  assert.match(text(rows[2]), /The bot is not admin with Post messages/);
  assert.match(text(rows[3]), /Alice.*Private chat/);
  assert.match(text(m.root), /Telegram lists only the chats where the bot got an event in the last 24 hours\. Chat not in the list\? Find it by @name or id\./);
  rows[2].click();
  assert.equal(m.picks.length, 0, "a chat with can_post = false cannot be chosen");
  rows[1].click();
  assert.deepEqual([m.picks[0].id, m.picks[0].title, m.picks[0].kind], ["-200", "Platform team", "telegram"]);
  assert.match(text(findAll(m.root, "picker-option")[1]), /Selected/);
  const filter = find(m.root, "picker-filter");
  filter.value = "alice";
  filter.dispatch("input");
  assert.deepEqual(names(m.root), ["311"]);
  m.picker.destroy();
});

test("the Telegram find: a result at the top of the list, chat_not_found, and the note of a partial list", async () => {
  const m = mountPicker({ ...TELEGRAM, partial: true }, "telegram");
  await settle();
  assert.ok(find(m.root, "picker-partial"));
  find(m.root, "picker-find").click();
  const input = find(m.root, "picker-find-input");
  assert.equal(input.getAttribute("maxlength"), "64");
  input.value = "@nobody_here";
  input.dispatch("input");
  find(m.root, "picker-find-go").click();
  await settle();
  assert.equal(text(find(m.root, "picker-find-error")), "No chat found for @nobody_here.");
  const input2 = find(m.root, "picker-find-input");
  input2.value = "@shop_alerts";
  input2.dispatch("input");
  input2.dispatch("keydown", arrow("Enter"));
  await settle();
  assert.equal(names(m.root)[0], "-900", "the result shows at the top");
  assert.match(text(findAll(m.root, "picker-option")[0]), /Shop alerts.*Supergroup.*@shop_alerts/);
  findAll(m.root, "picker-option")[0].click();
  assert.equal(m.picks.at(-1).title, "Shop alerts");
  assert.equal(m.calls.filter((c) => c.url.includes("/find")).length, 2);
  m.picker.destroy();
});

test("the empty states of Telegram keep the find; updates_unavailable says why", async () => {
  const none = mountPicker({ ...TELEGRAM, empty: "no_updates", chats: [] }, "telegram");
  await settle();
  assert.match(text(find(none.root, "picker-state")), /No chat seen in the last 24 hours\./);
  assert.ok(find(none.root, "picker-find"));
  none.picker.destroy();
  const un = mountPicker({ error: failure(502, "channel_failed", { reason: "updates_unavailable", status: 409, remote_code: null }) }, "telegram");
  await settle();
  assert.match(text(find(un.root, "picker-state")), /Telegram gives no list for this bot: it has a webhook, or another program reads its updates\. Find the chat by @name or id\./);
  assert.ok(find(un.root, "picker-find"));
  un.picker.destroy();
});

// --- the page of a bot -------------------------------------------------------------------------------------------------------------------

const BOT = { name: "ops-bot", type: "discord", label: "Ops bot", role: "bot", locked: false, writable: true,
  last_send: { word: "FIRING", result: "sent", ended_at: "2026-12-01T10:00:00.000Z", detail: "status 200, 1 attempt", failed_in_a_row: 0 },
  used_by: [
    { uid: "a1", title: "Transactions are late", folder: { id: "ops", title: "Ops" }, to: "3", label: "Ops Alerts › Incidents › #alerts" },
    { uid: "a2", title: "Disk free", folder: { id: "ops", title: "Ops" }, to: "3", label: "Ops Alerts › Incidents › #alerts" },
    { uid: "a3", title: "Payment queue is stuck", folder: { id: "ops", title: "Ops" }, to: "5", label: "Ops Alerts › On-call › #pager" },
  ], used_by_alerts: 3, used_by_destinations: 2, used_by_more: 0 };

function fakeState(channel) {
  return { channels: { alerting: { running: true, reason: null }, items: [channel] }, list: { items: [] }, now: () => Date.parse("2026-12-01T10:05:00.000Z"),
    folderTitle: (id) => id, groups: () => [], reload: () => {} };
}
function botRoutes(extra = {}) {
  return {
    "GET api/channels/ops-bot/targets": () => ({ body: DISCORD }),
    "GET api/channels/ops-bot/sends": () => ({ body: { channel: "ops-bot", items: [] } }),
    "POST api/channels/ops-bot/test": (init) => ({ body: { channel: "ops-bot", type: "discord", form: "to", sent: true, at: "2026-12-01T10:05:00.000Z", elapsed_ms: 300, to: JSON.parse(init.body).to } }),
    ...extra,
  };
}
const targetReads = (calls) => calls.filter((c) => c.url.endsWith("/targets")).length;

test("the page of a bot (30a.18): the title row, the state line, Used by with paths and no card Destination; one read of the list, and a refresh never reads it", async () => {
  const calls = fakeFetch(botRoutes());
  const S = fakeState(BOT);
  const page = B.createBotPage(S, "ops-bot");
  await settle();
  const root = page.el;
  assert.match(text(root), /ops-bot/);
  assert.match(text(root.querySelector(".acc-crumb")), /Settings.*Bots.*ops-bot/);
  const state = find(root, "bot-state");
  assert.equal(state.getAttribute("role"), "status");
  assert.equal(text(state), "ReadyThe bot is in 3 servers. 6 of 9 channels can take a message.");
  const used = find(root, "bot-used-by");
  assert.match(text(used), /2 destinations · 3 alerts/);
  assert.equal(findAll(used, "bot-used-row").length, 2);
  assert.match(text(findAll(used, "bot-used-row")[0]), /Ops Alerts.*Incidents.*#alerts.*2 alerts: Transactions are late, Disk free/);
  assert.match(text(findAll(used, "bot-used-row")[1]), /On-call.*#pager.*1 alert: Payment queue is stuck/);
  assert.ok(used.querySelectorAll("a").every((a) => /^alerts#alert=a[123]$/.test(a.getAttribute("href"))));
  assert.match(text(used), /A rename of the bot in the file breaks these alerts\./);
  assert.ok(find(root, "channel-delivery"));
  assert.equal(root.querySelectorAll("aside").length + root.querySelectorAll("dialog").length, 0);
  assert.ok(!/Destination\b/.test(Array.from(root.querySelectorAll("h2")).map(text).join("|")));
  assert.equal(targetReads(calls), 1);
  page.refresh();
  page.refresh();
  await settle();
  assert.equal(targetReads(calls), 1, "a refresh of the page never reads the list");
  page.destroy();
});

test("the test on the page of a bot: the area with the picker, the line of the pick, the body { to }, the chip and Cancel", async () => {
  const calls = fakeFetch(botRoutes());
  const page = B.createBotPage(fakeState(BOT), "ops-bot");
  await settle();
  const root = page.el;
  assert.match(text(find(root, "bot-test-card")), /Send the fixed TEST text to a destination that you choose now\. Needs channel\.notify\. The picker needs alert\.channel\.write\./);
  assert.equal(find(root, "bot-test-area"), null);
  find(root, "bot-test").click();
  assert.equal(find(root, "bot-test").getAttribute("aria-expanded"), "true");
  assert.ok(find(root, "bot-test-area"));
  assert.equal(targetReads(calls), 1, "the picker uses the list of the page");
  assert.equal(find(root, "bot-test-send").getAttribute("aria-disabled"), "true");
  find(root, "bot-test-send").click();
  assert.equal(calls.filter((c) => c.init.method === "POST").length, 0, "no pick, no request");
  findAll(root, "picker-option").find((n) => n.dataset.id === "5").click();
  assert.match(text(find(root, "bot-test-will")), /The test goes to: Ops.*#pager/);
  assert.equal(text(find(root, "bot-test-send")), "Send test to #pager");
  find(root, "bot-test-send").click();
  await settle();
  const posts = calls.filter((c) => c.init.method === "POST");
  assert.equal(posts.length, 1);
  assert.deepEqual(JSON.parse(posts[0].init.body), { to: "5" });
  assert.equal(find(root, "bot-test-area"), null, "the area closes after the test");
  const chip = find(root, "bot-test-result");
  assert.equal(chip.dataset.tone, "ok");
  assert.match(text(chip), /^Delivered to Ops Alerts › Incidents › #alerts|^Delivered to Ops › #pager|^Delivered to Ops Alerts.*#pager/);
  assert.equal(targetReads(calls), 1);
  // Cancel closes the area and sends nothing.
  find(root, "bot-test").click();
  assert.ok(find(root, "bot-test-area"));
  find(root, "bot-test-cancel").click();
  assert.equal(find(root, "bot-test-area"), null);
  assert.equal(calls.filter((c) => c.init.method === "POST").length, 1);
  page.destroy();
});

test("a refused test and a test within the spacing show the texts of 30a.18", async () => {
  const calls = fakeFetch(botRoutes({ "POST api/channels/ops-bot/test": () => failure(502, "channel_failed", { channel: "ops-bot", reason: "destination_gone", status: 403, remote_code: null }) }));
  const page = B.createBotPage(fakeState(BOT), "ops-bot");
  await settle();
  const root = page.el;
  find(root, "bot-test").click();
  findAll(root, "picker-option")[0].click();
  find(root, "bot-test-send").click();
  await settle();
  assert.equal(find(root, "bot-test-result").dataset.tone, "error");
  assert.match(text(find(root, "bot-test-result")), /^Test failed: status 403, class destination_gone/);
  fakeFetch(botRoutes({ "POST api/channels/ops-bot/test": () => failure(503, "server_busy", {}, { "Retry-After": "8" }) }));
  find(root, "bot-test").click();
  findAll(root, "picker-option")[0].click();
  find(root, "bot-test-send").click();
  await settle();
  assert.equal(find(root, "bot-test-result").dataset.tone, "warn");
  assert.equal(text(find(root, "bot-test-result")), "Wait 8 s before another test");
  assert.ok(calls.length > 0);
  page.destroy();
});

test("a bot with no alert.channel.write: the button is off with the reason, no request goes to the targets and a click sends nothing", async () => {
  const calls = fakeFetch(botRoutes());
  const page = B.createBotPage(fakeState({ ...BOT, writable: false }), "ops-bot");
  await settle();
  const root = page.el;
  const btn = find(root, "bot-test");
  assert.equal(btn.getAttribute("aria-disabled"), "true");
  assert.equal(text(find(root, "bot-test-why")), "Choosing a destination needs alert.channel.write");
  assert.equal(btn.getAttribute("aria-describedby"), find(root, "bot-test-why").getAttribute("id"));
  btn.click();
  await settle();
  assert.equal(find(root, "bot-test-area"), null);
  assert.equal(calls.filter((c) => c.url.endsWith("/targets") || c.init.method === "POST").length, 0);
  assert.equal(text(find(root, "bot-state")), "ReadyThe last send was delivered.");
  page.destroy();
});

test("a Telegram bot with updates_unavailable shows Not set and keeps the find in the picker", async () => {
  const calls = fakeFetch({ "GET api/channels/ops-chat/targets": () => failure(502, "channel_failed", { reason: "updates_unavailable", status: 409, remote_code: null }),
    "GET api/channels/ops-chat/sends": () => ({ body: { channel: "ops-chat", items: [] } }) });
  const page = B.createBotPage(fakeState({ ...BOT, name: "ops-chat", type: "telegram", used_by: [], used_by_alerts: 0, used_by_destinations: 0 }), "ops-chat");
  await settle();
  assert.equal(find(page.el, "bot-state").dataset.state, "Not set");
  assert.match(text(find(page.el, "bot-used-by")), /No alert uses this bot\./);
  find(page.el, "bot-test").click();
  assert.ok(find(page.el, "picker-find"));
  assert.equal(calls.filter((c) => c.url.endsWith("/targets")).length, 1);
  page.destroy();
});

// --- the section lists --------------------------------------------------------------------------------------------------------------------

const FIXED = { name: "ops-telegram", type: "telegram", label: "Ops on call", role: "fixed", locked: true, writable: false, last_send: null, used_by: [], used_by_alerts: 0, used_by_destinations: 0, used_by_more: 0 };

test("the section Bots has the columns, no test button, no Add a channel and no word Access; with no bot it shows the block to copy", () => {
  const S = fakeState(BOT);
  S.channels.items = [BOT, FIXED];
  const page = C.createChannelsPage(S);
  const root = page.el;
  const bots = find(root, "bots-list");
  assert.deepEqual(bots.querySelectorAll("[role=columnheader]").map(text), ["Bot", "Status", "Used by", "Last send", "Actions"]);
  const row = find(root, "bot-row-ops-bot");
  assert.match(text(row), /Discord · Ops bot/);
  assert.match(text(row), /ReadyThe last send was delivered/);
  assert.match(text(row), /3 alerts · 2 destinations/);
  assert.equal(row.querySelectorAll("button").length, 0, "no test button");
  assert.ok(row.querySelectorAll("a").some((a) => a.getAttribute("href") === "alerts#channel=ops-bot"));
  assert.ok(find(root, "fixed-list"));
  assert.equal(find(root, "row-test-ops-telegram").tag, "button");
  assert.ok(!/Add a channel|Access|Destination/.test(text(root).replace(/Choose a destination/g, "")));
  // The state of the bot with no send, and with a failed send.
  assert.deepEqual(C.botStatus(S, { last_send: null }), { tone: null, word: "Not checked yet", text: "No send in the kept rows" });
  assert.equal(C.botStatus(S, { last_send: { result: "failed", detail: "status 403, 3 attempts: final" } }).tone, "error");
  assert.deepEqual(C.botUsedText({ used_by_alerts: 0, used_by_destinations: 0 }), null);
  assert.equal(C.botUsedText({ used_by_alerts: 1, used_by_destinations: 1 }).text, "1 alert · 1 destination");
  // No bot in the file.
  S.channels.items = [FIXED];
  const empty = C.createChannelsPage(S).el;
  assert.match(text(find(empty, "channels-bots")), /No bot yet\. A bot is the name of a bot token that Hune can use\. The operator adds it to the configuration file\./);
  assert.ok(find(empty, "bot-block"));
  assert.equal(find(empty, "bot-block-copy").tag, "button");
  assert.ok(!/bot_token\s*=\s*"/.test(C.BOT_BLOCK), "the block names no token");
  assert.ok(!/server|category|chat_id|channel_id/.test(C.BOT_BLOCK.replace(/No server, no category, no channel\./, "")), "the block names no destination");
});

test("a destination counts for its bot in the lists of channels (30a.18)", () => {
  assert.deepEqual(C.channelsOf({ notify: [{ channels: ["ops-telegram", { channel: "ops-bot", to: "3" }, { channel: "ops-bot", to: "5" }] }, { channels: [{ channel: "ops-chat", to: "9" }] }] }), ["ops-telegram", "ops-bot", "ops-chat"]);
  assert.equal(C.itemChannel("x"), "x");
  assert.equal(C.itemChannel({ channel: "y", to: "1" }), "y");
  assert.equal(C.itemChannel(5), null);
});

test("the pages hold no side panel, no dialog and none of the words of the closed list", () => {
  for (const file of ["picker.js", "bot.js", "channels.js"]) {
    const src = readFileSync(new URL(`../../web/js/alert/${file}`, import.meta.url), "utf8");
    assert.ok(!/["'`](aside|dialog)["'`]/.test(src), `${file}: no aside and no dialog`);
    assert.ok(!new RegExp(["circ", "ular"].join(""), "i").test(src), `${file}: no forbidden name`);
    const code = src.replace(/\/\/.*$/gm, "").replace(/\/\*[\s\S]*?\*\//g, "");
    assert.ok(!/Add a channel/.test(code), `${file}: no button Add a channel`);
    assert.ok(!/\bAccess\b/.test(code), `${file}: no word Access in the texts`);
  }
});
