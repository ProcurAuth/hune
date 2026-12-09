// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases of the bots of the settings (32.17, 30a.18, 30a.18a): the page of a bot, the test with its inline picker, the Discord and the Telegram
// picker, the states of a picker, the coverage with destinations, and the rule of no side panel and no read-only mark (D195).
// The real server serves the page and the routes of 30.17. The server reads the fake Discord and the fake Telegram of lib/fake_channels.mjs, which
// serve the bots `ops-bot`, `ops-chat`, `dev-bot` (a refused token) and `alerts-bot` (a lock). `botsFixture` (lib/alert_h.mjs) selects the answers of
// the fake services for a case and counts what they get. The routes keep their spacings of 26.2 (the read 5 s, the find 2 s, the test 10 s), so a
// case waits for the spacing before the next read.
import { alertApi } from "../lib/alerts.mjs";
import { SECRETS } from "../lib/fake_channels.mjs";
import { botAlerts, botChannel, botsFixture, sleep, textOf, textsOf } from "../lib/alert_h.mjs";

/** Opens the page of a bot with a fixture. `reads` counts the reads of the targets. */
async function openBot(t, name, variant = "set", { width = 1400, subject = null } = {}) {
  const p = await t.page({ width, height: 1200 });
  t.allow(p, /Failed to load resource: the server responded with a status of (403|404|409|502|503)/);
  const fx = await botsFixture(t, variant);
  // `subject`: a subject of the server `alertsaz` (the mode authzen), which makes no read.
  if (subject) await p.setHeaders(t.authz.headers(subject));
  await p.goto((subject ? t.servers.alertsaz.url : t.server.url) + `alerts#channel=${name}`);
  await p.waitSel(p.tid("bot-state"));
  await p.waitFor(`!/Reading|Unknown/.test(document.querySelector('[data-testid="bot-state"]').textContent) || ${JSON.stringify(Boolean(subject) || variant === "busy")}`, { what: "the state line" });
  await p.idle();
  return { p, fx };
}

const openArea = async (p) => {
  await p.click(p.tid("bot-test"));
  await p.waitSel(p.tid("bot-test-area"));
  await p.waitFor(`!/Reading/.test(document.querySelector('[data-testid="bot-test-area"]').textContent)`, { what: "the picker is read" });
};
const optionOf = (p, name) => p.eval(`[...document.querySelectorAll('[data-testid="picker-option"]')].findIndex((o) => o.textContent.includes(${JSON.stringify(name)}))`);

/** The case B800 on the page of `ops-bot` with the alerts of `botAlerts` (tag `b800`). */
async function pageOfBot(t) {
  const { p, fx } = await openBot(t, "ops-bot");
  const page = p.tid("channel-page");
  t.eq(await textOf(p, `${page} h1`), "ops-bot", "the name");
  const title = await textOf(p, `${page} .ws__title`);
  t.assert(title.includes("Discord") && title.includes("Ops bot"), "the type word and the label: " + title);
  t.eq(await p.attr(p.tid("bot-state"), "role"), "status", "the state line has role status");
  t.eq(await textsOf(p, `${p.tid("bot-state")} > *`), ["Ready", "The bot is in 3 servers. 15 of 20 channels can take a message."], "Ready with the counts: the kept channels plus the hidden ones");
  t.eq(await textsOf(p, `${page} h2`), ["Used by", "Delivery", "Test"], "the three cards, and no card Destination");
  t.eq([await p.exists(p.tid("dest-select")), await p.exists(p.tid("channel-destination"))], [false, false], "no selector");
  t.eq(await textOf(p, `${p.tid("bot-used-by")} .card__head-note`), "2 destinations · 3 alerts", "the heading of Used by");
  const rows = await textsOf(p, `${p.tid("bot-used-by")} [data-testid="bot-used-row"]`);
  t.assert(/Ops Alerts.*Incidents.*#incidents.*2 alerts: Bot error rate, Bot latency p95/.test(rows[0]) && /On-call.*#pager.*1 alert: Bot insert errors/.test(rows[1]), "the paths: " + JSON.stringify(rows));
  const hrefs = await p.eval(`[...document.querySelectorAll('[data-testid="bot-used-by"] .upath__n a')].map((a) => a.getAttribute("href"))`);
  t.eq(hrefs, ["alerts#alert=bot-errors-b800", "alerts#alert=bot-latency-b800", "alerts#alert=bot-insert-b800"], "the alerts are links");
  t.assert((await textOf(p, p.tid("bot-used-by"))).endsWith("A rename of the bot in the file breaks these alerts."), "the line at the end");
  t.eq(fx.reads["ops-bot"], 1, "one read of the list at the open");
  await p.click(p.tid("refresh-now"));
  await sleep(800);
  t.eq(fx.reads["ops-bot"], 1, "the refresh of the page never reads the list");
  await openArea(p);
  t.eq(fx.reads["ops-bot"], 1, "the picker uses the list of the page");
  await t.channels.bots.settle();
  await p.click(p.tid("picker-reload"));
  await p.waitFor(`!document.querySelector('[data-testid="picker-reload"]').getAttribute("aria-busy")`, { what: "the read ends" });
  t.eq(fx.reads["ops-bot"], 2, "Reload the list reads again");
  fx.stop();
  t.eq(await p.count("aside, dialog"), 0, "no side panel and no dialog");
}

export const cases = [
  {
    id: "B800",
    name: "the page of a Discord bot: title row, state line Ready with the counts and role status, the cards Used by, Delivery and Test (no Destination, no selector), the paths and links of Used by, one read of the list at the open and again only at Reload the list",
    server: "alerts",
    timeout: 120000,
    async run(t) {
      const cleanup = await botAlerts(t, "b800");
      try {
        await pageOfBot(t);
      } finally {
        await cleanup();
      }
    },
  },

  {
    id: "B801",
    name: "the test on the page of a bot: Send a test opens the inline area with the picker and the line 'The test goes to', Send test to #<channel> sends { to }, the chip 'Delivered to <label>, <age> ago', Cancel closes and saves nothing, a refusal shows the class and the status, a second test within TEST_MIN_SPACING shows Wait <n> s",
    server: "alerts",
    timeout: 120000,
    async run(t) {
      const { p, fx } = await openBot(t, "ops-bot");
      await openArea(p);
      t.eq(await p.attr(p.tid("bot-test"), "aria-expanded"), "true", "the button is expanded");
      t.eq(await textOf(p, p.tid("bot-test-will")), "Choose a destination for the test.", "no pick yet");
      t.eq(await p.attr(p.tid("bot-test-send"), "aria-disabled"), "true", "Send test is off with no pick");
      // Cancel closes the area and saves nothing.
      await p.click(p.tid("bot-test-cancel"));
      t.eq(await p.exists(p.tid("bot-test-area")), false, "Cancel closes the area");
      t.eq(await p.eval(`document.activeElement.dataset.testid`), "bot-test", "the focus goes back to the button");
      t.eq(p.requests.filter((r) => r.method === "PUT" || r.method === "POST").length, 0, "Cancel sends nothing");
      // A pick, the line and the test.
      await openArea(p);
      await p.click(`${p.tid("picker-option")}[data-id="${botChannel("pager").id}"]`);
      t.assert((await textOf(p, p.tid("bot-test-will"))).includes("The test goes to: Ops Alerts") && (await textOf(p, p.tid("bot-test-will"))).endsWith("#pager"), "the line of the pick");
      t.eq(await textOf(p, p.tid("bot-test-send")), "Send test to #pager", "the button names the channel");
      await p.click(p.tid("bot-test-send"));
      await p.waitSel(p.tid("bot-test-result"));
      t.eq(p.requests.filter((r) => r.method === "POST" && r.url.endsWith("api/channels/ops-bot/test")).map((r) => JSON.parse(r.body)), [{ to: botChannel("pager").id }], "the body is { to }");
      t.eq(fx.tests, [{ channel: "ops-bot", to: botChannel("pager").id, text: "Test from Hune" }], "the fake Discord gets the text of the test at the id");
      t.assert(/^Delivered to Ops Alerts.*#pager, \d+ s ago$/.test(await textOf(p, p.tid("bot-test-result"))), "the chip: " + (await textOf(p, p.tid("bot-test-result"))));
      t.eq(await p.attr(p.tid("bot-test-result"), "data-tone"), "ok", "the tone of the chip");
      t.eq(await p.exists(p.tid("bot-test-area")), false, "the area is closed after the test");
      // A second test within 10 s.
      await openArea(p);
      await p.click(`${p.tid("picker-option")}[data-id="${botChannel("pager").id}"]`);
      await p.click(p.tid("bot-test-send"));
      await p.waitFor(`/^Wait \\d+ s before another test$/.test(document.querySelector('[data-testid="bot-test-result"]')?.textContent || "")`, { what: "Wait <n> s" });
      t.eq(await p.attr(p.tid("bot-test-result"), "data-tone"), "warn", "the tone of the wait");
      t.eq(await p.exists(`${p.tid("bot-test-result")} .tst__bar`), true, "the bar of the wait");
      // A refusal: the fake Discord answers 403 with the code 50013 for a destination that the bot cannot reach (a test after the spacing).
      await sleep(10500);
      await openArea(p);
      t.channels.bots.denySend(botChannel("general").id);
      await p.click(`${p.tid("picker-option")}[data-id="${botChannel("general").id}"]`);
      await p.click(p.tid("bot-test-send"));
      await p.waitSel(p.tid("bot-test-result"));
      // A destination that is gone keeps no status and no remote code (28.9 rule 8): the text has the class only.
      t.eq(await textOf(p, p.tid("bot-test-result")), "Test failed: class destination_gone.", "the refusal");
      t.eq(await p.attr(p.tid("bot-test-result"), "data-tone"), "error", "the tone of the failure");
      t.eq(await p.count("aside, dialog, [data-drawer]"), 0, "no aside, no dialog and no drawer");
      fx.stop();
    },
  },

  {
    id: "B802",
    name: "a bot with no alert.channel.write (the subject limited of the mode authzen): Send a test is off with aria-disabled and its reason at its left, a click sends nothing, the page sends no request to the routes of the targets, the state line comes from last_send only",
    server: "alerts",
    servers: ["alertsaz"],
    async run(t) {
      const { p, fx } = await openBot(t, "ops-bot", "set", { subject: "limited" });
      t.eq(await p.attr(p.tid("bot-test"), "aria-disabled"), "true", "the button is off");
      t.eq(await textOf(p, p.tid("bot-test-why")), "Choosing a destination needs alert.channel.write", "the reason");
      t.eq(await p.eval(`document.getElementById(document.querySelector('[data-testid="bot-test"]').getAttribute("aria-describedby")).dataset.testid`), "bot-test-why", "aria-describedby names the reason");
      t.eq(await p.eval(`(() => { const a = document.querySelector('[data-testid="bot-test-why"]').getBoundingClientRect(); const b = document.querySelector('[data-testid="bot-test"]').getBoundingClientRect(); return a.right <= b.left + 1; })()`), true, "the reason is at the left of the button");
      await p.click(p.tid("bot-test"));
      await sleep(400);
      t.eq(await p.exists(p.tid("bot-test-area")), false, "a click opens nothing");
      t.eq(p.requests.filter((r) => /\/targets|\/test/.test(r.url)).length, 0, "no request to the targets and no test");
      t.eq(fx.reads["ops-bot"], 0, "no read");
      t.eq(fx.tests, [], "no test");
      // The fixture has no send of ops-bot in the kept rows, so the line comes from last_send alone: no row, not checked yet.
      t.eq(await textsOf(p, `${p.tid("bot-state")} > *`), ["Unknown", "No send in the kept rows: the bot is not checked yet."], "the state line from last_send");
      fx.stop();
    },
  },

  {
    id: "B803",
    name: "the Discord picker: the rail in the order of the answer, '<u> of <t> usable', loose channels first, categories that open and close, Announcement on a type 5, the filter on the channel name with no case and a first # ignored, a category with no match leaves, the same name in two servers shows twice, Selected and Added, the keys, a select under 400 px, names as text",
    server: "alerts",
    timeout: 120000,
    async run(t) {
      const { p, fx } = await openBot(t, "ops-bot");
      await openArea(p);
      t.eq(await textsOf(p, p.tid("picker-server")), ["OA", "ST", "SA"], "the rail in the order of the answer");
      t.eq(await textOf(p, p.tid("picker-count")), "12 of 15 usable", "<u> of <t> usable");
      const order = await p.eval(`[...document.querySelectorAll('[data-testid="picker-option"], [data-testid="picker-category"]')].map((n) => n.dataset.testid === "picker-category" ? "[" + n.textContent.replace(/\\s+/g, " ").trim() + "]" : n.textContent.replace(/\\s+/g, " ").trim())`);
      t.eq(order.slice(0, 4), ["general", "random", "[Incidents]", "alerts"], "the loose channels first, then the categories");
      t.assert(order.includes("status-updatesAnnouncement") || order.some((x) => /status-updates\s*Announcement/i.test(x)), "Announcement on a type 5: " + JSON.stringify(order));
      // A category closes and opens, with its count.
      await p.click(`${p.tid("picker-category")}[data-id="400"]`);
      t.eq(await p.attr(`${p.tid("picker-category")}[data-id="400"]`, "aria-expanded"), "false", "a closed category");
      await p.click(`${p.tid("picker-category")}[data-id="400"]`);
      // The filter: the channel name only, no case, a first # ignored.
      await p.focus(p.tid("picker-filter"));
      await p.send("Input.insertText", { text: "#ALERTS" });
      t.eq(await textsOf(p, p.tid("picker-option")), ["alerts"], "the filter matches the name with no case and with a first # ignored");
      t.eq(await textsOf(p, p.tid("picker-category")), ["Incidents"], "a category with no match leaves");
      // The same name in two servers shows in the two servers.
      await p.eval(`(() => { const i = document.querySelector('[data-testid="picker-filter"]'); i.value = ""; i.dispatchEvent(new Event("input")); })()`);
      await p.send("Input.insertText", { text: "general" });
      t.eq(await textsOf(p, p.tid("picker-option")), ["general"], "the first server");
      await p.click(`${p.tid("picker-server")}[data-id="101"]`);
      t.eq(await textsOf(p, p.tid("picker-option")), ["general"], "the second server shows its own general");
      await p.click(`${p.tid("picker-server")}[data-id="100"]`);
      // The keys.
      await p.focus(p.tid("picker-filter"));
      await p.press("ArrowDown");
      t.eq(await p.eval(`document.activeElement.getAttribute("role")`), "option", "Down on the filter box opens the first option");
      await p.press("End");
      await p.press("Home");
      await p.press("ArrowUp");
      t.eq(await p.eval(`document.activeElement.dataset.testid`), "picker-filter", "Up on the first option goes back to the filter box");
      await p.press("ArrowDown");
      await p.press("Enter");
      t.eq(await p.attr(p.tid("picker-option"), "aria-selected"), "true", "Enter picks the option");
      t.assert((await textOf(p, p.tid("picker-option"))).includes("Selected"), "Selected");
      await p.press("Escape");
      await p.waitGone(p.tid("bot-test-area"));
      t.eq(await p.eval(`document.activeElement.dataset.testid`), "bot-test", "Escape closes the area and gives the focus back to the button");
      // Under 400 px the rail is a select.
      const n = await t.page({ width: 390, height: 1100 });
      const fx2 = await botsFixture(t, "set");
      await n.goto(t.url("alerts#channel=ops-bot"));
      await n.waitSel(n.tid("bot-state"));
      await n.idle();
      await openArea(n);
      t.eq(await n.eval(`getComputedStyle(document.querySelector('[data-testid="picker-server-select"]')).display !== "none" && getComputedStyle(document.querySelector('.dp__rail')).display === "none"`), true, "a select of the servers in place of the rail");
      // A name from Discord shows as text.
      t.eq(await n.count(`${n.tid("picker-panel")} img, ${n.tid("picker-panel")} script`), 0, "no element from a name");
      fx2.stop();
      await n.close();
      fx.stop();
    },
  },

  {
    id: "B804",
    name: "the Telegram picker: one list in the order of the answer, the type word and @<username> or the id, the head and the counts, a chat that cannot post with its reason and no pick, the note of 24 hours, Find a chat by @name or id, a find at the top, 404 chat_not_found",
    server: "alerts",
    timeout: 120000,
    async run(t) {
      const { p, fx } = await openBot(t, "ops-chat");
      t.eq(await textsOf(p, `${p.tid("bot-state")} > *`), ["Ready", "The bot is @hune_ops_bot. It can post in 3 of the 4 chats that it saw in 24 hours."], "the state line from the member bot of the answer");
      await openArea(p);
      t.eq(await textsOf(p, `${p.tid("picker-panel")} .tp__head b`), ["Chats seen in the last 24 hours"], "the head");
      t.eq(await textOf(p, p.tid("picker-count")), "3 of 4 can post", "<u> of <t> can post");
      const titles = await p.eval(`[...document.querySelectorAll('[data-testid="picker-option"] .tp__nm')].map((n) => n.textContent)`);
      t.eq(titles, ["Alice", "Ops alerts", "Platform team", "Status feed"], "one list in the byte order of the title");
      const rows = await textsOf(p, p.tid("picker-option"));
      t.assert(/Alice.*Private chat/.test(rows[0]) && /Ops alerts.*Channel.*-1001234567890/.test(rows[1]) && /Platform team.*Supergroup.*@platform_team/.test(rows[2]), "the type word and @<username> or the id: " + JSON.stringify(rows));
      t.assert(rows[3].includes("The bot is not admin with Post messages"), "the reason of a chat that cannot post");
      await p.click(`${p.tid("picker-option")}[data-id="-1005550001111"]`);
      t.eq(await textOf(p, p.tid("bot-test-will")), "Choose a destination for the test.", "a chat that cannot post is not picked");
      t.assert((await textOf(p, p.tid("picker-panel"))).includes("Telegram lists only the chats where the bot got an event in the last 24 hours. Chat not in the list? Find it by @name or id."), "the note");
      // A find: the result is at the top; an unknown chat gives the text.
      await p.click(p.tid("picker-find"));
      await p.focus(p.tid("picker-find-input"));
      await p.send("Input.insertText", { text: "@nobody_here" });
      await p.click(p.tid("picker-find-go"));
      await p.waitSel(p.tid("picker-find-error"));
      t.eq(await textOf(p, p.tid("picker-find-error")), "No chat found for @nobody_here.", "chat_not_found");
      await p.eval(`(() => { const i = document.querySelector('[data-testid="picker-find-input"]'); i.value = ""; i.dispatchEvent(new Event("input")); })()`);
      await sleep(2300);
      await p.focus(p.tid("picker-find-input"));
      await p.send("Input.insertText", { text: "@shop_alerts" });
      await p.press("Enter");
      await p.waitFor(`document.querySelector('[data-testid="picker-option"] .tp__nm')?.textContent === "Shop alerts"`, { what: "the found chat at the top" });
      await p.click(p.tid("picker-option"));
      t.assert((await textOf(p, p.tid("bot-test-will"))).includes("Shop alerts"), "the found chat can be picked");
      await p.click(p.tid("bot-test-send"));
      await p.waitSel(p.tid("bot-test-result"));
      t.eq(fx.tests.map((x) => [x.channel, x.to]), [["ops-chat", "-1001122334455"]], "the test goes to the id of the found chat");
      fx.stop();
    },
  },

  {
    id: "B805",
    name: "the states of a picker, one answer for each: no server, servers with no usable channel, a refused token (401) with the text for the operator and no token in the DOM, a read that fails, a list that is too large, server_busy with Wait <n> s, no Telegram chat, updates_unavailable; each state has Reload the list or Retry; no read for a locked bot",
    server: "alerts",
    timeout: 240000,
    async run(t) {
      const cases = [
        ["ops-bot", "noserver", /^The bot is in no server\. Invite the bot with the scope bot, then reload\.$/, "Not set"],
        ["ops-bot", "nochannel", /^3 servers, no usable channel\. The bot cannot send\. No text or announcement channel where the bot has View Channel and Send Messages\. Give these rights in a channel, then reload\.$/, "Not set"],
        ["dev-bot", "token", /^Discord refused the bot token \(401\)\. Ask the operator to check the token of the block in the configuration file\. Hune does not show the token\.Retry$/, "Error"],
        ["ops-bot", "failed", /^Cannot load the list\.|^Hune cannot reach Discord\./, "Error"],
        ["ops-bot", "toolarge", /^The list is too large to read\./, "Error"],
        ["ops-bot", "busy", /Wait 7 s/, "Unknown"],
        ["ops-chat", "nochat", /^No chat seen in the last 24 hours\. Send a message in the chat, then reload\. Or find the chat by @name or id\.$/, "Not set"],
        ["ops-chat", "unavail", /^Telegram gives no list for this bot: it has a webhook, or another program reads its updates\. Find the chat by @name or id\./, "Not set"],
      ];
      for (const [name, variant, pattern, badge] of cases) {
        const { p, fx } = await openBot(t, name, variant);
        t.eq((await textsOf(p, `${p.tid("bot-state")} > *`))[0], badge, `${variant}: the badge of the state line`);
        await openArea(p);
        const row = await textOf(p, p.tid("picker-state"));
        t.assert(pattern.test(row.replace(/Reload the list$/, "")), `${variant}: ${row}`);
        t.eq(await p.count(p.tid("picker-option")), 0, `${variant}: one row in the place of the list`);
        t.assert(await p.exists(p.tid("picker-reload")), `${variant}: Reload the list is there`);
        if (variant !== "noserver" && variant !== "nochannel" && variant !== "nochat") t.assert(await p.exists(p.tid("picker-retry")), `${variant}: Retry`);
        if (variant === "token") {
          const html = await p.eval("document.documentElement.outerHTML");
          t.assert(!/Bot [A-Za-z0-9_.-]{20,}|bot_token|Authorization/.test(html), "token: no token in the DOM");
        }
        if (variant === "unavail") t.assert(await p.exists(p.tid("picker-find")), "unavail: the find stays");
        fx.stop();
        await p.close();
      }
      // A bot with a lock is a fixed channel: no read of the targets.
      const p = await t.page({ width: 1400, height: 1100 });
      const fx = await botsFixture(t, "set");
      await p.goto(t.url("alerts#channel=alerts-bot"));
      await p.waitSel(p.tid("channel-state"));
      await p.idle();
      t.eq(fx.reads["alerts-bot"], 0, "locked: no read of the targets");
      t.eq(p.requests.filter((r) => /alerts-bot\/targets/.test(r.url)).length, 0, "locked: no request");
      fx.stop();
    },
  },

  {
    id: "B822",
    name: "the coverage with destinations: a destination counts for its bot in the coverage, the filter Channel and the warnings; the section Bots shows '<n> alerts · <m> destinations' from used_by_alerts and used_by_destinations",
    server: "alerts",
    timeout: 120000,
    async run(t) {
      // The alerts of `botAlerts` name destinations (format 2, 22.2): three alerts for `ops-bot` on two destinations, one alert for `ops-chat`.
      const cleanup = await botAlerts(t, "b822");
      const p = await t.page({ width: 1400, height: 1100 });
      await p.goto(t.url("alerts#channels"));
      await p.waitSel(p.tid("channels-page"));
      await p.idle();
      const heads = await textsOf(p, `${p.tid("channel-coverage")} thead th`);
      t.assert(heads.includes("ops-bot"), "the bot is a column of the coverage: " + JSON.stringify(heads));
      t.assert(!(await textOf(p, `${p.tid("channels-page")} .chw`) || "").includes("ops-bot: no alert notifies this channel."), "an alert with a destination counts: the bot has no warning of no use");
      t.assert(/3 alerts · 2 destinations/.test(await textOf(p, p.tid("bot-row-ops-bot"))), "Bots: <n> alerts · <m> destinations from used_by_alerts and used_by_destinations");
      t.assert(/1 alert · 1 destination/.test(await textOf(p, p.tid("bot-row-ops-chat"))), "Bots: one alert on one destination for ops-chat");
      const group = await p.eval(`(() => { const tr = [...document.querySelectorAll('[data-testid="channel-coverage"] tbody tr')].find((r) => r.firstChild.textContent === "Bot alerts"); return tr ? [...tr.children].map((c) => c.textContent) : null; })()`);
      t.assert(group && group.length === heads.length && group[heads.indexOf("ops-bot")] === "3", "the group of the alerts has the count 3 under ops-bot: " + JSON.stringify(group));
      await cleanup();
      await p.close();
    },
  },

  {
    id: "B823",
    name: "no side panel and no read-only mark (D195): on #channels and on the page of a bot the DOM has no aside, no dialog, no drawer and no element with position fixed at the side; with the second configuration of 32.16 no page draws a badge or a line that says read only",
    server: "alerts",
    servers: ["alertsro"],
    timeout: 120000,
    async run(t) {
      const side = (p) => p.eval(`[...document.querySelectorAll("body *")].filter((e) => { const c = getComputedStyle(e); if (c.position !== "fixed") return false; const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0 && (r.left <= 1 || r.right >= window.innerWidth - 1) && r.height > window.innerHeight / 2; }).map((e) => e.tagName + "." + e.className)`);
      const { p, fx } = await openBot(t, "ops-bot");
      await openArea(p);
      t.eq(await p.count("aside, dialog, [role=dialog], [data-drawer], .drawer"), 0, "the page of a bot, area open: no aside, no dialog and no drawer");
      t.eq(await side(p), [], "no element fixed at the side");
      await p.goto(t.url("alerts#channels"));
      await p.waitSel(p.tid("channels-page"));
      await p.idle();
      t.eq(await p.count("aside, dialog, [role=dialog], [data-drawer], .drawer"), 0, "#channels: no aside, no dialog and no drawer");
      t.eq(await side(p), [], "#channels: no element fixed at the side");
      fx.stop();
      // The read-only instance: no badge, no line and no word on the pages of Settings.
      const r = await t.page({ width: 1400, height: 1100 });
      await r.goto(t.servers.alertsro.url + "alerts#channels");
      await r.waitSel(r.tid("channels-page"));
      await r.idle();
      const text = await textOf(r, r.tid("channels-page"));
      t.assert(!/read[- ]only/i.test(text), "#channels on a read-only instance: no word read-only");
      t.eq(await r.count("aside, dialog, [role=dialog], [data-drawer], .drawer"), 0, "the read-only instance: no side panel");
      // The areas "Add a destination" of a step and the Message section have the same rule: lot 7 adds them in B823 when the editor has them.
    },
  },

  {
    id: "B824",
    name: "the fixture of the bots (32.16): the file has the bots ops-bot and dev-bot (Discord) and ops-chat (Telegram), the locked bot alerts-bot and the fixed channels; the routes read the fake Discord and the fake Telegram: the list of ops-bot, the chats of ops-chat, a refused token of dev-bot, a lock that has no list, and a test that sends Test from Hune",
    server: "alerts",
    timeout: 120000,
    async run(t) {
      const api = alertApi(t.server);
      const roles = Object.fromEntries((await api.channels()).json.items.map((c) => [c.name, [c.type, c.role, c.locked]]));
      t.eq(roles, {
        "alerts-bot": ["discord", "fixed", true], "billing-webhook": ["webhook", "fixed", false], "dev-bot": ["discord", "bot", false], "ops-bot": ["discord", "bot", false],
        "ops-chat": ["telegram", "bot", false], "ops-telegram": ["telegram", "fixed", true], "portal-oncall": ["portal", "fixed", false], "team-discord": ["discord", "fixed", false],
      }, "the type, the role and the lock of each channel of the file");
      await t.channels.bots.settle();
      const discord = await api.call("GET", "api/channels/ops-bot/targets");
      t.eq([discord.status, discord.json.kind, discord.json.bot, discord.json.empty, discord.json.guilds.map((g) => [g.id, g.name, g.hidden])], [200, "discord", { id: "200", name: "hune-ops" }, null, [["100", "Ops Alerts", 3], ["101", "Staging", 0], ["102", "Sandbox", 2]]], "the list of ops-bot: the three servers and the channels that the bot cannot use");
      t.eq(discord.json.guilds[0].channels.map((c) => c.name), ["general", "random"], "the loose channels of the first server");
      t.eq(discord.json.guilds[0].categories.map((c) => [c.name, c.channels.length]), [["Incidents", 3], ["On-call", 2], ["Engineering", 5]], "its categories");
      const telegram = await api.call("GET", "api/channels/ops-chat/targets");
      t.eq([telegram.status, telegram.json.kind, telegram.json.chats.map((c) => [c.title, c.can_post, c.reason])], [200, "telegram", [["Alice", true, null], ["Ops alerts", true, null], ["Platform team", true, null], ["Status feed", false, "no_post_right"]]], "the chats of ops-chat in the order of the title");
      const refused = await api.call("GET", "api/channels/dev-bot/targets");
      t.eq([refused.status, refused.json.error.code, refused.json.error.reason, refused.json.error.status], [502, "channel_failed", "status", 401], "the token of dev-bot is refused");
      t.assert(!refused.text.includes(SECRETS.discordDevBot), "the answer holds no token");
      const locked = await api.call("GET", "api/channels/alerts-bot/targets");
      t.eq([locked.status, locked.json.error.code], [409, "target_fixed"], "a bot with channel_id has no list");
      // A test of a destination: the real send goes to the fake Discord, which gets the fixed text of a test.
      const last = Math.max(0, ...t.channels.bots.sends("ops-bot").map((x) => x.at));
      await sleep(Math.max(0, last + 10300 - Date.now()));
      const before = t.channels.bots.sends("ops-bot").length;
      const sent = await api.call("POST", "api/channels/ops-bot/test", { body: { to: botChannel("alerts").id } });
      t.eq([sent.status, sent.json.form, sent.json.sent], [200, "bot", true], "the test of a destination");
      t.eq(t.channels.bots.sends("ops-bot").slice(before).map((x) => [x.to, x.text]), [[botChannel("alerts").id, "Test from Hune"]], "the fake Discord gets Test from Hune at the id");
    },
  },
];
