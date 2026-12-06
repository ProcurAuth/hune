// SPDX-License-Identifier: MIT OR Apache-2.0
// The Destination of a Discord channel (30a.18): the two routes of alert/api.js, the page code of alert/destination.js with a fake DOM and a fake
// fetch (the list, a pick, Save, Discard, the errors), and the rule that a name from Discord never goes through markup. The vectors of the view
// are in FE-203 (the file alert_state_words.test.mjs).
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { FakeNode, installFakeDom } from "./fake_dom.mjs";
import * as A from "../../web/js/alert/api.js";
import { createDestination } from "../../web/js/alert/destination.js";

installFakeDom();
// The parts of the DOM that the menu uses and that the fake DOM does not have.
Object.defineProperty(FakeNode.prototype, "parentNode", { get() { return this.parent; } });
Object.defineProperty(FakeNode.prototype, "classList", {
  get() {
    const node = this;
    return {
      add: (c) => { if (!node.className.split(/\s+/).includes(c)) node.className = `${node.className} ${c}`.trim(); },
      remove: (c) => { node.className = node.className.split(/\s+/).filter((x) => x && x !== c).join(" "); },
      contains: (c) => node.className.split(/\s+/).includes(c),
    };
  },
});
FakeNode.prototype.contains = function contains(other) {
  for (let n = other; n; n = n.parent) if (n === this) return true;
  return false;
};

const GUILDS = [{ id: "100", name: "Ops Alerts", channels: [{ id: "311", name: "hune-alerts" }, { id: "312", name: "deploys" }] }, { id: "101", name: "Staging", channels: [{ id: "411", name: "general" }] }];
const SAVED = { kind: "bot", source: "state", id: "311", label: "Ops Alerts › #hune-alerts", changed_by: "alice", changed_at: "2026-12-05T14:32:00.000Z", writable: true };

/** A fake fetch: `routes` maps "METHOD path" to a function that gives `{ status, body, headers }`. It returns the calls. */
function fakeFetch(routes) {
  const calls = [];
  globalThis.fetch = async (url, init) => {
    calls.push({ url, init });
    const handler = routes[`${init.method} ${url}`];
    const r = handler ? await handler(init) : { status: 404, body: { error: { code: "not_found", message: "no" } } };
    return new Response(JSON.stringify(r.body), { status: r.status || 200, headers: r.headers || {} });
  };
  return calls;
}

const channelState = (destination) => ({ channels: { alerting: { running: true }, items: [{ name: "ops-discord", type: "discord", label: "Ops", destination }] }, reload: () => {} });
const settle = () => new Promise((resolve) => setTimeout(resolve, 5));
const text = (node) => node.textContent;
const key = (name) => ({ key: name, preventDefault() {}, stopPropagation() {} });

/** A destination with a page that keeps the last card: `page.card` is the node after the last draw. */
function mount(S, extra = {}) {
  const page = { draws: 0, card: null, saved: 0 };
  const dest = createDestination(S, "ops-discord", { onChange: () => { page.draws += 1; page.card = dest.card(); }, onSaved: () => { page.saved += 1; }, ...extra });
  page.dest = dest;
  page.card = dest.card();
  return page;
}

test("the routes of the targets and of the choice (30.17): the path, the method, the body and the write timeout", async () => {
  const calls = fakeFetch({ "GET api/channels/ops-discord/targets": () => ({ body: { guilds: GUILDS } }), "PUT api/channels/ops-discord/target": () => ({ body: { channel: "ops-discord", destination: SAVED } }) });
  assert.deepEqual((await A.channelTargets("ops-discord")).guilds, GUILDS);
  assert.equal((await A.setChannelTarget("ops-discord", "312")).channel, "ops-discord");
  assert.deepEqual(calls.map((c) => [c.init.method, c.url]), [["GET", "api/channels/ops-discord/targets"], ["PUT", "api/channels/ops-discord/target"]]);
  assert.deepEqual(JSON.parse(calls[1].init.body), { id: "312" });
  assert.equal(calls[1].init.headers["Content-Type"], "application/json");
  assert.equal(calls[0].init.body, undefined);
  fakeFetch({ "GET api/channels/a%20b/targets": () => ({ body: { guilds: [] } }) });
  assert.deepEqual(await A.channelTargets("a b"), { guilds: [] });
});

test("an error of the routes keeps the members that the page needs: reason, status and Retry-After", async () => {
  fakeFetch({
    "GET api/channels/ops-discord/targets": () => ({ status: 502, body: { error: { code: "channel_failed", message: "no", retryable: false, channel: "ops-discord", reason: "status", status: 401, remote_code: null } } }),
    "PUT api/channels/ops-discord/target": () => ({ status: 503, headers: { "Retry-After": "4" }, body: { error: { code: "server_busy", message: "wait", retryable: true } } }),
  });
  await assert.rejects(A.channelTargets("ops-discord"), (e) => e.code === "channel_failed" && e.extra.status === 401 && e.extra.reason === "status");
  await assert.rejects(A.setChannelTarget("ops-discord", "1"), (e) => e.code === "server_busy" && e.extra.retry_after === "4");
});

test("the list loads once for a reader with the right; the selector then shows the saved choice and opens a menu of servers and channels", async () => {
  const calls = fakeFetch({ "GET api/channels/ops-discord/targets": () => ({ body: { guilds: GUILDS } }) });
  const page = mount(channelState(SAVED));
  assert.equal(page.dest.view().mode, "loading");
  await settle();
  assert.equal(calls.length, 1, "one read of the list");
  assert.equal(page.dest.view().mode, "edit");
  assert.ok(page.draws >= 1);
  const sel = page.card.querySelector("[data-testid=dest-select]");
  assert.equal(text(sel), "Ops Alerts›#hune-alerts");
  assert.equal(sel.getAttribute("aria-expanded"), "false");
  sel.dispatch("click");
  assert.equal(sel.getAttribute("aria-expanded"), "true");
  const menu = page.card.querySelector("[data-testid=dest-menu]");
  assert.ok(menu, "the menu is in the card");
  assert.deepEqual(menu.querySelectorAll(".dst__head").map(text), ["Ops Alerts", "Staging"]);
  assert.deepEqual(menu.querySelectorAll("[role=option]").map((o) => text(o).replace(/^#/, "")), ["hune-alerts", "deploys", "general"]);
  assert.equal(menu.querySelectorAll("[aria-selected=true]").length, 1);
  assert.equal(text(menu.querySelector(".dst__foot")), "Only channels where the bot can send are listed");
  assert.equal(page.dest.holdPaint(), true, "the page does not draw again while the menu is open");
  sel.dispatch("click");
  assert.equal(page.card.querySelector("[data-testid=dest-menu]"), null, "a second click closes it");
  page.dest.destroy();
});

test("a pick turns Save and Discard on and the test off; Discard goes back; Save sends the id, then the card shows the new choice and onSaved runs", async () => {
  const S = channelState(SAVED);
  const calls = fakeFetch({
    "GET api/channels/ops-discord/targets": () => ({ body: { guilds: GUILDS } }),
    "PUT api/channels/ops-discord/target": () => ({ body: { channel: "ops-discord", destination: { ...SAVED, id: "312", label: "Ops Alerts › #deploys", changed_by: "bob" } } }),
  });
  const page = mount(S);
  await settle();
  const open = () => {
    page.card.querySelector("[data-testid=dest-select]").dispatch("click");
    return page.card.querySelector("[data-testid=dest-menu]");
  };
  open().querySelectorAll("[role=option]").find((o) => text(o) === "#deploys").dispatch("click");
  assert.equal(page.dest.view().why, "Save or discard the change first");
  assert.equal(text(page.card.querySelector("[data-testid=dest-select]")), "Ops Alerts›#deploys");
  assert.ok(page.card.querySelector("[data-testid=dest-save]") && page.card.querySelector("[data-testid=dest-discard]"));
  assert.ok(text(page.card).includes("Not saved. Hune still sends to #hune-alerts."));
  assert.equal(page.dest.line().querySelector(".badge").textContent, "Ready", "the state line stays on the saved choice");
  assert.equal(document.activeElement, page.card.querySelector("[data-testid=dest-select]"), "the focus goes back to the selector");
  page.card.querySelector("[data-testid=dest-discard]").dispatch("click");
  assert.equal(page.card.querySelector("[data-testid=dest-save]"), null);
  assert.equal(page.dest.view().why, null);
  open().querySelectorAll("[role=option]").find((o) => text(o) === "#deploys").dispatch("click");
  page.card.querySelector("[data-testid=dest-save]").dispatch("click");
  await settle();
  const put = calls.find((c) => c.init.method === "PUT");
  assert.deepEqual(JSON.parse(put.init.body), { id: "312" });
  assert.equal(page.saved, 1);
  assert.equal(S.channels.items[0].destination.id, "312", "the page data holds the answer");
  assert.equal(page.card.querySelector("[data-testid=dest-save]"), null);
  assert.equal(text(page.card.querySelector("[data-testid=dest-select]")), "Ops Alerts›#deploys");
  assert.ok(text(page.card).includes("Changed by bob, "));
  assert.equal(page.dest.view().why, null);
  page.dest.destroy();
});

test("the keys of the menu: Down from the filter goes to the first option, Escape closes and gives the focus to the selector, Enter in the filter picks the first match", async () => {
  fakeFetch({ "GET api/channels/ops-discord/targets": () => ({ body: { guilds: GUILDS } }) });
  const page = mount(channelState(SAVED));
  await settle();
  const sel = page.card.querySelector("[data-testid=dest-select]");
  sel.dispatch("keydown", key("ArrowDown"));
  const menu = page.card.querySelector("[data-testid=dest-menu]");
  const filter = menu.querySelector("[data-testid=dest-filter]");
  assert.equal(document.activeElement, filter, "the filter has the focus at the open");
  menu.dispatch("keydown", key("ArrowDown"));
  assert.equal(text(document.activeElement), "#hune-alerts");
  menu.dispatch("keydown", key("ArrowDown"));
  assert.equal(text(document.activeElement), "#deploys");
  menu.dispatch("keydown", key("ArrowUp"));
  menu.dispatch("keydown", key("ArrowUp"));
  assert.equal(document.activeElement, filter, "Up from the first option goes back to the filter");
  menu.dispatch("keydown", key("Escape"));
  assert.equal(page.card.querySelector("[data-testid=dest-menu]"), null);
  assert.equal(document.activeElement, sel);
  sel.dispatch("keydown", key("ArrowDown"));
  const again = page.card.querySelector("[data-testid=dest-menu]");
  const box = again.querySelector("[data-testid=dest-filter]");
  box.value = "gen";
  box.dispatch("input");
  assert.deepEqual(again.querySelectorAll("[role=option]").map(text), ["#general"]);
  again.dispatch("keydown", key("Enter"));
  assert.equal(page.dest.view().selectedId, "411", "Enter picks the first option that shows");
  page.dest.destroy();
});

test("a name from Discord is text: the card holds a name with markup as text, and the code never writes markup", async () => {
  const bad = [{ id: "7", name: "<img src=x onerror=alert(1)>", channels: [{ id: "8", name: "<b>x</b>" }] }];
  fakeFetch({ "GET api/channels/ops-discord/targets": () => ({ body: { guilds: bad } }) });
  const page = mount(channelState({ ...SAVED, id: "8", label: "<img src=x onerror=alert(1)> › #<b>x</b>" }));
  await settle();
  const sel = page.card.querySelector("[data-testid=dest-select]");
  assert.equal(text(sel), "<img src=x onerror=alert(1)>›#<b>x</b>");
  sel.dispatch("click");
  const head = page.card.querySelector(".dst__head");
  assert.equal(text(head), "<img src=x onerror=alert(1)>");
  assert.equal(page.card.querySelectorAll("img").length + page.card.querySelectorAll("b").length, 0);
  page.dest.destroy();
  const src = readFileSync(new URL("../../web/js/alert/destination.js", import.meta.url), "utf8");
  assert.doesNotMatch(src, /innerHTML|outerHTML|insertAdjacentHTML|document\.write|createContextualFragment/);
});

test("a failed list gives the Retry button and the error; Retry reads again. A save that the server refuses shows its sentence and drops the pick", async () => {
  let fail = true;
  const calls = fakeFetch({
    "GET api/channels/ops-discord/targets": () => (fail ? { status: 502, body: { error: { code: "channel_failed", message: "no", reason: "status", status: 401, remote_code: null } } } : { body: { guilds: GUILDS } }),
    "PUT api/channels/ops-discord/target": () => ({ status: 422, body: { error: { code: "bad_target", message: "no" } } }),
  });
  const page = mount(channelState({ ...SAVED, source: "none", id: null, label: null, changed_by: null, changed_at: null }));
  await settle();
  assert.equal(page.dest.view().mode, "failed");
  assert.equal(page.dest.view().badge.word, "Error");
  assert.equal(page.dest.view().why, "Fix the destination first");
  assert.equal(page.card.querySelector("[data-testid=dest-select]").getAttribute("aria-disabled"), "true");
  assert.ok(text(page.card).includes("Discord refused the bot token (401)"));
  fail = false;
  page.card.querySelector("[data-testid=dest-retry]").dispatch("click");
  await settle();
  assert.equal(page.dest.view().mode, "edit");
  assert.equal(calls.filter((c) => c.init.method === "GET").length, 2);
  page.card.querySelector("[data-testid=dest-select]").dispatch("click");
  page.card.querySelectorAll("[role=option]").find((o) => text(o) === "#general").dispatch("click");
  page.card.querySelector("[data-testid=dest-save]").dispatch("click");
  await settle();
  await settle();
  assert.ok(text(page.card).includes("The bot cannot send to this channel. Reload the list, then choose again"));
  assert.equal(page.dest.view().dirty, false, "the refused pick is dropped");
  page.dest.destroy();
});

test("a channel with no destination member (not a Discord channel) has no view, no card and no state line", () => {
  fakeFetch({});
  const S = { channels: { alerting: { running: true }, items: [{ name: "ops-discord", type: "telegram", label: "x" }] }, reload() {} };
  const page = mount(S);
  assert.equal(page.dest.view(), null);
  assert.equal(page.card, null);
  assert.equal(page.dest.line(), null);
});

test("a reader with no right makes no request, and the file that fixes the channel makes none", async () => {
  const calls = fakeFetch({});
  for (const destination of [{ ...SAVED, writable: false }, { ...SAVED, source: "config", id: "111", label: null, changed_by: null, changed_at: null, writable: false }, { kind: "webhook" }]) {
    const page = mount(channelState(destination));
    await settle();
    page.dest.destroy();
  }
  assert.equal(calls.length, 0);
});
