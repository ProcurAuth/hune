// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases of Settings > Channels and of the page of one channel (32.17, 30a.18), on the real server `alerts` and the fake receivers of
// lib/fake_channels.mjs (the types portal and webhook with an http URL, telegram and discord with the test CA).
import { alertApi, prepareMetrics, setValues } from "../lib/alerts.mjs";
import { alertDoc, metricSql } from "../lib/alert_fixture.mjs";
import { SECRETS } from "../lib/fake_channels.mjs";
import { botChannel, clearNotices, discordBot, openAlerts, scratchAlerts, sleep, textOf, textsOf, tipOf, waitNotice } from "../lib/alert_h.mjs";

const openChannels = async (t, hash = "#channels", opts = {}) => {
  const p = await openAlerts(t, hash, { width: 1400, height: 1100, ...opts });
  await p.waitSel(hash === "#channels" ? p.tid("channels-page") : `${p.tid("channel-page")} h1`);
  await p.idle();
  return p;
};

export const cases = [
  {
    id: "B769",
    name: "Settings > Channels: the h1 'Settings', the coverage line from last_send of GET /api/channels, a group whose critical alerts reach no channel that can post",
    server: "alerts",
    timeout: 200000,
    async run(t) {
      const p = await openChannels(t);
      t.eq(await textOf(p, `${p.tid("channels-page")} h1`), "Settings", "the h1");
      t.assert(p.requests.some((r) => r.url.endsWith("api/channels")), "the page reads GET /api/channels");
      const line = await textOf(p, `${p.tid("channels-page")} .ch-cov`);
      // report-pager is critical and notifies ops-pager (not in hune.hcl) and portal-oncall, which delivered: the line is the success callout.
      t.eq(line, "Each critical alert reaches at least one channel that can post.", "the success callout");
      t.assert(await p.exists(`${p.tid("channels-page")} .ch-cov.acall--ok`), "a success callout");
      // A group whose critical alert notifies only a channel that failed: the error line, one line for the group.
      await prepareMetrics(t.ch);
      await setValues(t.ch, [["covf", "x", 50]]);
      const cleanup = await scratchAlerts(t, "cov", "Coverage", [alertDoc({ uid: "cov-a", title: "Coverage A", sql: metricSql("covf"), steps: [{ severity: "critical", is: "above", values: [10] }], notify: [{ after: "0m", channels: ["billing-webhook"] }] })]);
      try {
        t.channels.fail("billing-webhook", 400);
        const a = alertApi(t.server);
        await a.waitItem("cov-a", (i) => i.status && i.status.state === "firing");
        const end = Date.now() + 60000;
        for (;;) {
          const c = (await a.channels()).json.items.find((x) => x.name === "billing-webhook");
          if (c.last_send && c.last_send.result === "failed") break;
          if (Date.now() > end) throw new Error("billing-webhook has no failed send");
          await sleep(1000);
        }
        await p.click(p.tid("refresh-now"));
        await p.waitFor(`document.querySelector('[data-testid="channels-page"] .ch-cov').classList.contains("acall--error")`, { what: "the error line" });
        const text = await textOf(p, `${p.tid("channels-page")} .ch-cov`);
        t.assert(/^\d+ groups? (has|have) critical alerts that reach no channel that can post\./.test(text) && text.includes("Coverage: Coverage A notifies only billing-webhook."), "the line of the group: " + text);
      } finally {
        t.channels.ok("billing-webhook");
        await cleanup();
      }
      // A test send does not change the coverage line.
    },
  },

  {
    id: "B770",
    name: "the list of the channels: 'Channel', 'Used by' and 'Last send', '<Type> · <label>', the group chips, 'Delivered, <age> ago', no secret of the configuration in the DOM",
    server: "alerts",
    async run(t) {
      const p = await openChannels(t);
      t.eq(await textsOf(p, `${p.tid("channels-page")} .chl [role=columnheader]`), ["Channel", "Used by", "Last send", "Actions"], "the column heads, Actions for the screen reader");
      const rows = await p.eval(`[...document.querySelectorAll('[data-testid^="channel-row-"]')].map((r) => ({ name: r.dataset.testid.slice(12), sub: r.querySelector(".chl__nm .chl__sub").textContent, chips: [...r.querySelectorAll(".gchip")].map((c) => c.textContent), last: r.querySelectorAll(".chl__cell")[1].textContent.replace("Last send", "").trim() }))`);
      t.eq(rows.map((r) => r.name).sort(), ["billing-webhook", "ops-telegram", "portal-oncall", "team-discord"], "the four channels");
      const by = Object.fromEntries(rows.map((r) => [r.name, r]));
      t.eq(by["ops-telegram"].sub, "Telegram · Ops Telegram", "<Type> · <label>");
      t.eq(by["team-discord"].sub, "Discord · Team <b>Discord</b>", "a label with markup shows as text");
      t.assert(by["portal-oncall"].chips.some((c) => /^API\d+$/.test(c)), "the group chips '<group> <n>': " + JSON.stringify(by["portal-oncall"].chips));
      t.assert(/^Delivered, \d+ (s|min) ago$/.test(by["ops-telegram"].last), "Delivered: " + by["ops-telegram"].last);
      // No token, URL, host, chat id, group or key of the configuration in the DOM.
      const html = await p.eval("document.documentElement.outerHTML");
      // The id of the portal group is "oncall", a part of the channel name portal-oncall: the check looks for it as a member.
      const { group, ...secrets } = SECRETS;
      t.assert(!html.includes(`"${group}"`) && !html.includes(`group=${group}`), "the DOM holds no group of a portal");
      for (const [what, secret] of Object.entries({ ...secrets, http: t.channels.http, https: t.channels.https, port: t.channels.http.split(":").pop() })) t.assert(!html.includes(secret), `the DOM holds no ${what}`);
      t.assert(!/<b>Discord<\/b><\/span>/.test(html.replace(/&lt;/g, "<").replace(/&gt;/g, ">")) || !(await p.exists(".chl b + b")), "no element from a label");
      t.eq(await p.count(`${p.tid("channels-page")} .chl__sub b`), 0, "no element from a label");
    },
  },

  {
    id: "B771",
    name: "coverage and warnings: the table 'Coverage of the groups' with the counts, '·', the tooltips of the cells and heads, the critical column, the legend, the card Warnings with ops-pager",
    server: "alerts",
    async run(t) {
      const p = await openChannels(t);
      const card = p.tid("channel-coverage");
      t.eq(await textOf(p, `${card} .panel__title`), "Coverage of the groups", "the title");
      const heads = await textsOf(p, `${card} thead th`);
      t.eq(heads[0], "Group", "the first head");
      t.eq(heads[heads.length - 1], "Critical alerts", "the last head");
      t.assert(heads.includes("ops-pager"), "a name that hune.hcl does not have is a column: " + JSON.stringify(heads));
      t.eq(heads.slice(1, -1), [...heads.slice(1, -1)].sort(), "the channels in order");
      const headTip = (name) => p.eval(`[...document.querySelectorAll('[data-testid="channel-coverage"] thead th')].find((th) => th.textContent === ${JSON.stringify(name)})?.getAttribute("data-tooltip")`);
      t.eq(await headTip("ops-pager"), "ops-pager is not in hune.hcl: the alert does not run.", "the tooltip of a name not in hune.hcl");
      t.assert(/^The last send was delivered \d+ (s|min) ago\.$/.test(await headTip("ops-telegram")), "the tooltip of a channel that delivered");
      const apiRow = await p.eval(`(() => { const tr = [...document.querySelectorAll('[data-testid="channel-coverage"] tbody tr')].find((r) => r.firstChild.textContent === "API"); return [...tr.children].map((c) => [c.textContent, c.getAttribute("data-tooltip")]); })()`);
      const col = (name) => heads.indexOf(name);
      t.eq(apiRow[col("ops-pager")][0], "·", "a channel that the group does not use: '·'");
      t.eq(apiRow[col("portal-oncall")][0], "2", "the count of the alerts of the group that notify the channel");
      t.assert(/^API notifies portal-oncall: API error rate \(critical\), API latency p95 \(critical\)\. The last send was delivered \d+ (s|min) ago\.$/.test(apiRow[col("portal-oncall")][1]), "the tooltip of a cell: " + apiRow[col("portal-oncall")][1]);
      t.eq(apiRow[apiRow.length - 1][0], "all 3 reach a channel", "the column of the critical alerts");
      t.eq((await textsOf(p, `${card} .cov__legend > span`)).length, 5, "the legend");
      const warn = await p.eval(`(() => { const c = [...document.querySelectorAll('[data-testid="channels-page"] .ws-card')].find((x) => x.querySelector(".panel__title").textContent === "Warnings"); return [c.querySelector(".card__head-note").textContent, [...c.querySelectorAll(".chw__i")].map((w) => w.textContent)]; })()`);
      t.assert(/^\d+ warnings?$/.test(warn[0]), "the count of the warnings: " + warn[0]);
      t.assert(warn[1].includes("Report pager notifies ops-pager, which is not in hune.hcl: the alert does not run."), "the warning of ops-pager: " + JSON.stringify(warn[1]));
    },
  },

  {
    id: "B772",
    name: "the page of a channel: the title row with 'Send a test', a test gives its notice and one TEST message on the fake server, a failed test, 'Used by' and 'Delivery' with its reads, and the Destination of a Discord channel (webhook, and the bot with its selector, Save and errors)",
    server: "alerts",
    timeout: 120000,
    async run(t) {
      const p = await openChannels(t, "#channel=billing-webhook");
      const page = p.tid("channel-page");
      t.eq(await textOf(p, `${page} h1`), "billing-webhook", "the title");
      t.assert((await textOf(p, `${page} .ws__title`)).includes("Webhook") && (await textOf(p, `${page} .ws__title`)).includes("Billing webhook"), "the type and the label");
      t.eq([await textOf(p, p.tid("channel-test")), await tipOf(p, p.tid("channel-test"))], ["Send a test", "Sends a real TEST message"], "Send a test");
      await p.waitFor(`document.querySelector('[data-testid="channel-page"]').textContent.includes("Last 20 sends")`, { what: "the card Delivery" });
      t.assert(p.requests.some((r) => r.url.endsWith("api/channels/billing-webhook/sends?limit=20")), "the sends with limit=20");
      t.assert(p.requests.some((r) => r.url.endsWith("api/channels/billing-webhook/sends?limit=10&result=failed")), "the failures with result=failed and limit=10");
      t.eq(await p.attr(`${page} .chan-strip`, "aria-label"), "The last sends of billing-webhook", "the name of the strip");
      const before = t.channels.of("billing-webhook").length;
      await p.click(p.tid("channel-test"));
      await p.waitFor(`/^Test sent in .+ at \\d\\d:\\d\\d:\\d\\d\\.$/.test(document.querySelector(".chan-test")?.textContent || "")`, { what: "Test sent", timeout: 20000 });
      const got = t.channels.of("billing-webhook").slice(before);
      t.eq(got.length, 1, "the fake server gets one message");
      t.eq([got[0].json.word, got[0].json.kind, got[0].headers["x-api-key"]], ["TEST", "test", SECRETS.webhookHeader], "a TEST message with the header of the channel");
      // A failed test (after the spacing of the tests).
      await sleep(11000);
      t.channels.fail("billing-webhook", 400);
      t.allow(p, /Failed to load resource: the server responded with a status of 502/);
      try {
        await p.click(p.tid("channel-test"));
        await p.waitFor(`/^(Test failed at \\d\\d:\\d\\d:\\d\\d: .+\\.|Wait \\d+ s before the next test\\.)$/.test(document.querySelector(".chan-test")?.textContent || "")`, { what: "Test failed", timeout: 20000 });
        const text = await textOf(p, ".chan-test");
        t.assert(/^Test failed at /.test(text), "the text of a failed test: " + text);
      } finally {
        t.channels.ok("billing-webhook");
      }
      t.assert((await textsOf(p, `${page} .chu thead th`)).join(",") === "Group,Alert,Severity,State,Other channels", "the table of Used by");
      t.eq([await p.exists(p.tid("channel-state")), await p.exists(p.tid("channel-destination"))], [false, false], "a channel that is not Discord has no state line and no Destination");

      // The Destination of a Discord channel with a webhook (30a.18): the real server gives {"kind": "webhook"}. No selector, and the test works.
      const w = await openChannels(t, "#channel=team-discord");
      t.eq(await textsOf(w, `${w.tid("channel-state")} > *`), ["Ready", "Messages go to the webhook."], "the state line of a webhook");
      t.eq(await textsOf(w, `${w.tid("channel-destination")} .panel__head > *`), ["Destination", "", "Discord webhook"], "the head of the card");
      t.eq(await textOf(w, `${w.tid("channel-destination")} .ws-card__body`), "Webhook set by the configuration file", "the lock line");
      t.eq([await w.exists(w.tid("dest-select")), await w.attr(w.tid("channel-test"), "aria-disabled")], [false, null], "no selector, the test is on");
      const wHtml = await w.eval("document.documentElement.outerHTML");
      for (const [what, secret] of Object.entries({ url: SECRETS.discordPath, https: t.channels.https })) t.assert(!wHtml.includes(secret), `the DOM of the Destination holds no ${what}`);

      // The Discord channel with a bot (the answers of the server are fixed: the real server has no bot, and no test reaches Discord).
      const q = await t.page({ width: 1400, height: 1100 });
      t.allow(q, /Failed to load resource: the server responded with a status of (502|503)/);
      const stop = await discordBot(t, q, "none", { pick: "deploys" });
      await q.goto(t.url("alerts#channel=team-discord"));
      await q.waitSel(q.tid("dest-select"));
      await q.waitFor(`document.querySelector('[data-testid="dest-select"]').getAttribute("aria-disabled") === null`, { what: "the list is loaded" });
      t.eq(await textsOf(q, `${q.tid("channel-state")} > *`), ["Not set", "Nothing is sent until a channel is chosen."], "no choice: Not set");
      t.eq(await textOf(q, q.tid("dest-select")), "Choose a channel", "the placeholder");
      // The test is off with its reason, and a click sends nothing.
      const off = await q.eval(`(() => { const b = document.querySelector('[data-testid="channel-test"]'); const why = document.getElementById(b.getAttribute("aria-describedby")); return [b.getAttribute("aria-disabled"), why && why.textContent]; })()`);
      t.eq(off, ["true", "Choose a channel first"], "the test is off and says why");
      await q.click(q.tid("channel-test"));
      await sleep(300);
      t.eq(q.reqs("api/channels/team-discord/test", "POST").length, 0, "a click on the disabled test sends nothing");
      // The keyboard: Down on the selector opens the menu with the focus in the filter; the filter cuts the list; Escape gives the focus back.
      await q.focus(q.tid("dest-select"));
      await q.press("ArrowDown");
      await q.waitSel(q.tid("dest-menu"));
      t.eq(await q.eval(`document.activeElement.dataset.testid`), "dest-filter", "the filter has the focus");
      t.eq(await textsOf(q, `${q.tid("dest-menu")} .dst__head`), ["Ops Alerts", "Staging"], "the servers are the headings");
      t.eq(await textOf(q, `${q.tid("dest-menu")} .dst__foot`), "Only channels where the bot can send are listed", "the note at the foot");
      await q.send("Input.insertText", { text: "gen" });
      t.eq(await textsOf(q, `${q.tid("dest-menu")} [role=option]`), ["#general", "#general"], "the same name in two servers: both stay, under their server");
      await q.press("Escape");
      await q.waitGone(q.tid("dest-menu"));
      t.eq(await q.eval(`document.activeElement.dataset.testid`), "dest-select", "Escape gives the focus back to the selector");
      // A pick with the arrow keys and Enter, then Save and Discard show, the test says to save or discard, and the state line stays on the saved state.
      await q.press("ArrowDown");
      await q.waitSel(q.tid("dest-menu"));
      await q.press("ArrowDown");
      await q.press("ArrowDown");
      t.eq(await q.eval(`document.activeElement.getAttribute("role") + ":" + document.activeElement.textContent`), "option:#deploys", "two Down keys reach the second option");
      await q.press("Enter");
      await q.waitSel(q.tid("dest-save"));
      t.eq(await textOf(q, q.tid("dest-select")), "Ops Alerts›#deploys", "the selector shows the pick");
      t.eq(await q.eval(`document.activeElement.dataset.testid`), "dest-select", "the focus is on the selector after a pick");
      t.eq(await q.eval(`document.querySelector('[data-testid="dest-save"]').parentNode.textContent.replace(/\\s+/g, " ").trim()`), "SaveDiscardNot saved. Nothing is sent until you save.", "the row of Save and Discard");
      t.eq(await q.eval(`(() => { const b = document.querySelector('[data-testid="channel-test"]'); return [b.getAttribute("aria-disabled"), document.getElementById(b.getAttribute("aria-describedby")).textContent]; })()`), ["true", "Save or discard the change first"], "the test is off until the pick is saved");
      t.eq(await textsOf(q, `${q.tid("channel-state")} > *`), ["Not set", "Nothing is sent until a channel is chosen."], "the state line shows the saved state");
      await q.click(q.tid("dest-discard"));
      await q.waitGone(q.tid("dest-save"));
      t.eq(await textOf(q, q.tid("dest-select")), "Choose a channel", "Discard goes back to the saved state");
      await q.press("ArrowDown");
      await q.waitSel(q.tid("dest-menu"));
      await q.clickText(`${q.tid("dest-menu")} [role=option]`, "#deploys");
      await q.waitSel(q.tid("dest-save"));
      await q.click(q.tid("dest-save"));
      await q.waitGone(q.tid("dest-save"));
      const put = q.reqs("api/channels/team-discord/target", "PUT");
      t.eq(put.length, 1, "one PUT");
      t.eq(JSON.parse(put[0].body), { id: botChannel("deploys").id }, "the body is the id of the pick");
      t.eq(await textsOf(q, `${q.tid("channel-state")} > *`), ["Ready", "Messages go to Ops Alerts, #deploys."], "after the save: Ready and the place");
      t.assert(/^Changed by bob, 2026-12-06 10:00 UTC$/.test(await textOf(q, `${q.tid("channel-destination")} .ws-card__body > p.dch-note`)), "the line Changed by");
      t.eq(await q.attr(q.tid("channel-test"), "aria-disabled"), null, "the test is on after the save");
      stop();
      // A reader with no right, the file that sets the channel, a token that Discord refuses, a bot in no server and a channel that is gone.
      const states = [
        ["readonly", ["Ready", "Messages go to Ops Alerts, #hune-alerts."], "Ops Alerts›#hune-alerts", "true", "You cannot change this channel"],
        ["config", ["Ready", "Messages go to the channel set by the configuration file."], "Set by the configuration file", "true", "Channel id111111111111111111"],
        ["token", ["Error", "Hune cannot read the Discord server list."], "Cannot load the list", "true", "Discord refused the bot token (401)"],
        ["noserver", ["Not set", "Nothing is sent until a channel is chosen."], "No server", "true", "The bot is in no server. Invite it, then reload the list."],
        ["gone", ["Error", "Sends to this channel fail."], "Choose another channel", null, "The chosen channel is gone or the bot lost access. Choose another channel."],
      ];
      for (const [variant, state, selector, disabled, line] of states) {
        const r = await t.page({ width: 1400, height: 1100 });
        t.allow(r, /Failed to load resource: the server responded with a status of (502|503)/);
        const off2 = await discordBot(t, r, variant);
        await r.goto(t.url("alerts#channel=team-discord"));
        await r.waitSel(r.tid("dest-select"));
        await r.waitFor(`!document.querySelector('[data-testid="dest-select"] .selector__text')?.textContent.startsWith("Loading")`, { what: "the list is loaded" });
        t.eq(await textsOf(r, `${r.tid("channel-state")} > *`), state, `${variant}: the state line`);
        t.eq(await textOf(r, r.tid("dest-select")), selector, `${variant}: the selector`);
        t.eq(await r.attr(r.tid("dest-select"), "aria-disabled"), disabled, `${variant}: the selector is ${disabled ? "off" : "on"}`);
        t.assert((await textOf(r, `${r.tid("channel-destination")} .ws-card__body`)).includes(line), `${variant}: ${line}`);
        if (disabled) {
          await r.click(r.tid("dest-select"));
          t.eq(await r.exists(r.tid("dest-menu")), false, `${variant}: a click on an off selector opens nothing`);
          t.eq(await r.eval(`document.getElementById(document.querySelector('[data-testid="dest-select"]').getAttribute("aria-describedby")) !== null`), true, `${variant}: the selector names its reason`);
        }
        if (variant === "token") {
          t.eq(await r.eval(`document.querySelector('[data-testid="channel-test"]').getAttribute("aria-disabled")`), "true", "token: the test is off");
          t.eq(await textOf(r, ".dch-why"), "Fix the destination first", "token: the reason");
          t.eq(await textOf(r, r.tid("dest-retry")), "Retry", "token: Retry");
          const before = r.reqs("api/channels/team-discord/targets", "GET").length;
          await r.click(r.tid("dest-retry"));
          await sleep(500);
          t.eq(r.reqs("api/channels/team-discord/targets", "GET").length, before + 1, "token: Retry reads the list again");
        }
        if (variant === "noserver") t.eq(await textOf(r, r.tid("dest-retry")), "Reload the list", "noserver: Reload the list");
        if (variant === "gone") {
          t.assert(await r.eval(`document.querySelector('[data-testid="dest-select"]').classList.contains("is-invalid")`), "gone: the selector has the red edge");
          t.eq(await r.attr(r.tid("channel-test"), "aria-disabled"), null, "gone: the test stays on");
        }
        off2();
        await r.close();
      }
      await q.close();
      await w.close();
    },
  },
];
