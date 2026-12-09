// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases of the editor of 0.11.0 (32.17, 30a.12a to 30a.12c, 30a.15): the step Notify with the destinations of the bots, the Folder field, the
// save with a new folder, the Message section and its preview.
// The real server serves the page and every route: the bots of 30.17 (`role`, `writable`, the targets, the test) read the fake Discord and the fake
// Telegram of lib/fake_channels.mjs, `botsFixture` (lib/alert_h.mjs) selects the scenario, and the alerts, the folders, the validate, the Dry run and
// the create are the real routes. A saved alert is a real alert of the case (format 2 when it holds a destination), made in a folder of its own. The
// routes keep their spacings of 26.2 (the read 5 s, the find 2 s, the test 10 s): a case waits for them with `settle` of the fake bots.
import { alertApi, setValues } from "../lib/alerts.mjs";
import { alertDoc, metricSql } from "../lib/alert_fixture.mjs";
import { botChannel, botsFixture, openAlerts, scratchAlerts, sleep, textOf, textsOf, waitBuilder } from "../lib/alert_h.mjs";

const JSON_AREA = '[data-testid="alert-json"]';
const DISCORD = "Ops Alerts › Incidents › #incidents";
const TELEGRAM = "Ops Telegram › Ops alerts";
const THRESHOLD = [{ severity: "warning", is: "above", values: [10] }];

/** The draft that the JSON view shows. */
async function jsonDraft(p) {
  if ((await p.attr('[data-testid="alert-json-switch"]', "aria-pressed")) !== "true") await p.click('[data-testid="alert-json-switch"]');
  await p.waitSel(JSON_AREA);
  return JSON.parse(await p.eval(`document.querySelector('${JSON_AREA}').value`));
}
async function builderView(p) {
  if ((await p.attr('[data-testid="alert-json-switch"]', "aria-pressed")) === "true") await p.click('[data-testid="alert-json-switch"]');
  await p.waitGone(JSON_AREA);
}
const settle = async (p, ms = 1600) => {
  await sleep(ms);
  await p.idle();
};

/** The bodies of the requests of the page to a route, as objects, in their order. */
const sentTo = (p, method, pathRe) => p.requests.filter((r) => r.method === method && pathRe.test(r.url.split("?")[0])).map((r) => ({ status: r.status, body: r.body ? JSON.parse(r.body) : null }));
const validates = (p) => sentTo(p, "POST", /\/api\/alerts\/validate$/);
const lastValidate = (p) => validates(p).pop();

/** A document that never fires (its query has no row, `if_no_data` is `ok`), so the fake services get no send from it. */
const quiet = (uid, title, notify, extra = {}, metric = "botnone") => ({ ...alertDoc({ uid, title, sql: metricSql(metric), steps: THRESHOLD, ifNoData: "ok", notify }), ...extra });

/** The document of a saved alert with the destinations of the fixture: #incidents of Discord and "Ops alerts" of Telegram, format 2. */
const withDestinations = (uid, extra = {}) => ({
  ...quiet(uid, `Destinations ${uid}`, [{ after: "0m", channels: ["portal-oncall", { channel: "ops-bot", to: botChannel("incidents").id, label: DISCORD }, { channel: "ops-chat", to: "-1001234567890", label: TELEGRAM }] }]),
  format_version: 2, ...extra,
});

/**
 * Makes a real alert in a folder of its own (`ed-<uid>`) and gives the function that removes it. A removed uid cannot be used again in a store, so each
 * case has its own uid.
 */
async function saveAlert(t, document, opts = {}) {
  const cleanup = await scratchAlerts(t, `ed-${document.uid}`.slice(0, 40), "Editor", [document], opts);
  t.own.push({ stop: cleanup });
}

/**
 * Opens the builder of the real server with the bots of the fixture. `document` makes a real alert of the case, and the page opens it. Else the page opens
 * a new alert in `folder` (`hash` gives another address). `variant` selects the scenario of the fake Discord and of the fake Telegram.
 */
async function openEditor(t, { variant = "set", document = null, folder = "api", hash = null } = {}) {
  const p = await t.page({ width: 1500, height: 1300 });
  t.allow(p, /Failed to load resource: the server responded with a status of (403|404|409|422|502|503)/);
  const fx = await botsFixture(t, variant);
  t.own.push({ stop: fx.stop });
  if (document) await saveAlert(t, document);
  await openAlerts(t, hash || (document ? `#alert=${document.uid}` : `#new=${folder}`), { page: p });
  await waitBuilder(p);
  return { p, fx };
}

/** Opens the page of the server `alertsaz` as a subject of its policy (lib/alerts.mjs, alertPolicy) at an address: `#alert=<uid>` waits for the builder. */
async function openAs(t, sub, hash) {
  const p = await t.page({ width: 1500, height: 1300 });
  t.allow(p, /Failed to load resource: the server responded with a status of (403|404|409|422|502|503)/);
  await p.setHeaders(t.authz.headers(sub));
  await p.goto(t.servers.alertsaz.url + `alerts${hash}`);
  await p.waitSel(p.tid("alerts-page"));
  await waitBuilder(p);
  return p;
}

const areaOpen = async (p, n = 1) => {
  await p.click(p.tid(`alert-add-destination-${n}`));
  await p.waitSel(p.tid(`alert-add-area-${n}`));
};
const rowTexts = (p, n = 1) => textsOf(p, `${p.tid(`alert-destinations-${n}`)} > li`);

export const cases = [
  {
    id: "B806",
    name: "the editor, step Notify: a chip for a fixed channel, a row with the place and 'via <bot>' for a destination, a test and a remove button on each; the area lists the bots, then Channels with 'Adds at once'; a fixed channel adds as a chip at once",
    server: "alerts",
    timeout: 120000,
    async run(t) {
      const { p, fx } = await openEditor(t, { document: withDestinations("dst-a") });
      const rows = await rowTexts(p);
      t.eq(rows.length, 3, "three items: " + JSON.stringify(rows));
      t.assert(/portal-oncall/.test(rows[0]) && !/via/.test(rows[0]), "a fixed channel is a chip: " + rows[0]);
      t.assert(/#incidents/.test(rows[1]) && /Ops Alerts.*Incidents/.test(rows[1]) && /via Ops bot/.test(rows[1]), "a destination: the place, the path and via <bot>: " + rows[1]);
      t.assert(/Ops alerts/.test(rows[2]) && /via Ops Telegram/.test(rows[2]), "a Telegram destination: " + rows[2]);
      t.eq([await p.count(`${p.tid("alert-destinations-1")} [data-testid^="alert-test-1-"]`), await p.count(`${p.tid("alert-destinations-1")} [data-testid$="-remove"]`)], [3, 3], "a test and a remove button on each item");
      await areaOpen(p);
      t.eq(await textsOf(p, `${p.tid("alert-add-area-1")} .snds__gl`), ["Bots", "Channels"], "the groups of the area");
      // The fixture has three bots with no lock (`dev-bot` has a token that Discord refuses, and it still is a bot) and the locked bot `alerts-bot`, which is a fixed channel.
      t.eq(await p.eval(`[...document.querySelectorAll('${p.tid("alert-add-area-1")} [data-testid="alert-add-bot"]')].map((x) => x.dataset.name)`), ["dev-bot", "ops-bot", "ops-chat"], "the bots with no lock");
      const fixed = await textsOf(p, `${p.tid("alert-add-area-1")} [data-testid="alert-add-channel"]`);
      t.assert(fixed.some((x) => /billing-webhook.*Adds at once/.test(x)) && fixed.some((x) => /portal-oncall.*Added/.test(x)), "the fixed channels, with 'Adds at once' and 'Added': " + JSON.stringify(fixed));
      t.assert(fixed.some((x) => /alerts-bot.*fixed to .*Adds at once/.test(x)), "the locked bot is a fixed channel with its lock: " + JSON.stringify(fixed));
      await p.click(`${p.tid("alert-add-area-1")} [data-testid="alert-add-channel"][data-name="billing-webhook"]`);
      await p.waitFor(`!document.querySelector('[data-testid="alert-add-area-1"]')`, { what: "the area closes" });
      t.eq((await rowTexts(p)).length, 4, "a fixed channel adds as a chip at once");
      t.eq((await jsonDraft(p)).notify[0].channels[3], "billing-webhook", "the item is a text");
      t.eq(await p.count("aside, dialog"), 0, "no side panel and no dialog");
      t.eq(fx.reads["ops-bot"] + fx.reads["ops-chat"], 2, "the page read the places of the two bots of the alert once at the open, and the area read nothing more");
    },
  },

  {
    id: "B807",
    name: "Add a destination for a Discord bot and a Telegram bot: step 2 is the picker, 'Added' on a held destination, 'Will add: <label> via <bot>', Use this channel adds the object {channel, to, label}, Cancel closes",
    server: "alerts",
    timeout: 120000,
    async run(t) {
      const { p } = await openEditor(t);
      await areaOpen(p);
      await p.click(`${p.tid("alert-add-area-1")} [data-testid="alert-add-bot"][data-name="ops-bot"]`);
      await p.waitFor(`!!document.querySelector('[data-testid="alert-add-area-1"] [data-testid="picker-option"]')`, { what: "the picker lists the channels" });
      t.eq(await p.attr(p.tid("alert-add-use"), "aria-disabled"), "true", "Use this channel is not active before a pick");
      await p.click(`${p.tid("alert-add-area-1")} [data-testid="picker-option"][data-id="${botChannel("incidents").id}"]`);
      t.assert(/^Will add: /.test(await textOf(p, p.tid("alert-add-will"))) && /incidents/.test(await textOf(p, p.tid("alert-add-will"))) && /via Ops bot/.test(await textOf(p, p.tid("alert-add-will"))), "Will add: " + (await textOf(p, p.tid("alert-add-will"))));
      await p.click(p.tid("alert-add-use"));
      await p.waitFor(`!document.querySelector('[data-testid="alert-add-area-1"]')`, { what: "the area closes after Use" });
      let draft = await jsonDraft(p);
      t.eq(draft.notify[0].channels, [{ channel: "ops-bot", to: botChannel("incidents").id, label: DISCORD }], "the draft holds the object {channel, to, label}");
      t.eq(draft.format_version, 2, "format_version 2 with a destination");
      await builderView(p);
      await areaOpen(p);
      await p.click(`${p.tid("alert-add-area-1")} [data-testid="alert-add-bot"][data-name="ops-bot"]`);
      await p.waitFor(`!!document.querySelector('[data-testid="alert-add-area-1"] [data-testid="picker-option"]')`, { what: "the picker" });
      t.assert(/Added/.test(await textOf(p, `${p.tid("alert-add-area-1")} [data-testid="picker-option"][data-id="${botChannel("incidents").id}"]`)), "a destination that the step holds shows Added");
      await p.click(p.tid("alert-add-cancel"));
      t.eq(await p.exists(p.tid("alert-add-area-1")), false, "Cancel closes the area");
      t.eq((await rowTexts(p)).length, 1, "Cancel adds nothing");
      await areaOpen(p);
      await p.click(`${p.tid("alert-add-area-1")} [data-testid="alert-add-bot"][data-name="ops-chat"]`);
      await p.waitFor(`!!document.querySelector('[data-testid="alert-add-area-1"] [data-testid="picker-option"]')`, { what: "the Telegram picker" });
      await p.click(`${p.tid("alert-add-area-1")} [data-testid="picker-option"][data-id="-1001234567890"]`);
      await p.click(p.tid("alert-add-use"));
      await p.waitFor(`document.querySelectorAll('[data-testid^="alert-item-1-"]').length === 2`, { what: "two items" });
      draft = await jsonDraft(p);
      t.eq(draft.notify[0].channels[1], { channel: "ops-chat", to: "-1001234567890", label: TELEGRAM }, "the Telegram item");
      // A step with 8 items has the button off.
      const place = (name) => ({ channel: "ops-bot", to: botChannel(name).id, label: `Ops Alerts › #${name}` });
      draft = await jsonDraft(p);
      draft.notify[0].channels = ["general", "random", "alerts", "incidents", "status-updates", "handover", "pager", "platform"].map(place);
      await p.fill(JSON_AREA, JSON.stringify(draft, null, 2));
      await builderView(p);
      await p.waitFor(`document.querySelectorAll('[data-testid^="alert-item-1-"]').length === 8`, { what: "eight items" });
      t.eq([await p.attr(p.tid("alert-add-destination-1"), "aria-disabled"), await p.attr(p.tid("alert-add-destination-1"), "data-tooltip")], ["true", "8 items at most"], "Add a destination is off at 8 items");
      await p.click(p.tid("alert-step-1-channels-7-remove"));
      await p.waitFor(`document.querySelector('[data-testid="alert-add-destination-1"]').getAttribute("aria-disabled") !== "true"`, { what: "the button is on at 7" });
    },
  },

  {
    id: "B808",
    name: "the format written at the save: fixed channels only gives format_version 1, one destination gives 2, the removal of the last destination gives 1 again, and the author sees no format",
    server: "alerts",
    timeout: 120000,
    async run(t) {
      const { p } = await openEditor(t);
      await areaOpen(p);
      await p.click(`${p.tid("alert-add-area-1")} [data-testid="alert-add-channel"][data-name="portal-oncall"]`);
      await settle(p);
      t.eq(lastValidate(p).body.document.format_version, 1, "fixed channels only: format 1");
      await areaOpen(p);
      await p.click(`${p.tid("alert-add-area-1")} [data-testid="alert-add-bot"][data-name="ops-bot"]`);
      await p.waitFor(`!!document.querySelector('[data-testid="alert-add-area-1"] [data-testid="picker-option"]')`, { what: "the picker" });
      await p.click(`${p.tid("alert-add-area-1")} [data-testid="picker-option"][data-id="${botChannel("incidents").id}"]`);
      await p.click(p.tid("alert-add-use"));
      await settle(p);
      t.eq(lastValidate(p).body.document.format_version, 2, "one destination: format 2");
      t.eq(lastValidate(p).status, 200, "the real validate takes the format 2 draft");
      t.eq(await p.count('[data-testid="alert-options"] [data-testid*="format"]'), 0, "no field shows the format");
      await p.click(p.tid("alert-step-1-channels-1-remove"));
      await settle(p);
      const doc = lastValidate(p).body.document;
      t.eq([doc.format_version, doc.notify[0].channels], [1, ["portal-oncall"]], "the last destination removed: format 1 again");
    },
  },

  {
    id: "B809",
    name: "an author with alert.write and no alert.channel.write: the rows stay, the area shows the bots as Locked with the reason, the page reads no target, the save works; a reader with no access.write sees rows with no button",
    server: "alerts",
    servers: ["alertsaz"],
    timeout: 120000,
    async run(t) {
      // The subjects of the mode authzen (lib/alerts.mjs, alertPolicy): `author` makes the alerts, `limited` has alert.write on the folder api and no alert.channel.write,
      // `viewer` has alert.read only.
      const az = t.servers.alertsaz;
      const as = (sub) => alertApi(az, () => t.authz.headers(sub));
      const made = async (document) => {
        const r = await as("author").create("api", document);
        t.assert(r.status === 201, `create ${document.uid}: ${r.status} ${r.text.slice(0, 300)}`);
        t.own.push({ stop: async () => {
          const g = await as("author").get(document.uid);
          if (g.status === 200) await as("author").del(document.uid, g.etag);
        } });
      };
      const fx = await botsFixture(t, "set");
      t.own.push({ stop: fx.stop });
      // A save asks channel.notify on each channel that the document names (27.7): `limited` has it on portal-oncall and ops-bot, so the document of this part names these two.
      const pager = { channel: "ops-bot", to: botChannel("pager").id, label: "Ops Alerts › On-call › #pager" };
      const own = withDestinations("dst-ro");
      own.notify[0].channels = ["portal-oncall", own.notify[0].channels[1], pager];
      await made(own);
      const p = await openAs(t, "limited", "#alert=dst-ro");
      t.eq((await rowTexts(p)).length, 3, "the destinations show as they are saved");
      t.eq(fx.reads["ops-bot"] + fx.reads["ops-chat"], 0, "no read of the targets");
      await areaOpen(p);
      t.eq(await textOf(p, p.tid("alert-add-lock")), "Choosing a Discord or Telegram destination needs alert.channel.write.", "the reason line");
      // `limited` has channel.notify on ops-bot only: the list of the channels holds this one bot, with writable false.
      t.eq(await p.eval(`[...document.querySelectorAll('[data-testid="alert-add-bot"]')].map((x) => [x.dataset.name, x.getAttribute("aria-disabled")])`), [["ops-bot", "true"]], "the bot that the subject sees is off");
      t.assert((await textsOf(p, `${p.tid("alert-add-area-1")} [data-testid="alert-add-bot"]`)).every((x) => /Locked/.test(x)), "the bots show Locked");
      await p.click(`${p.tid("alert-add-area-1")} [data-testid="alert-add-bot"]`);
      t.eq(await p.exists(`${p.tid("alert-add-area-1")} [data-testid="picker"]`), false, "a locked bot opens no picker");
      await p.click(p.tid("alert-add-cancel"));
      await p.fill(p.tid("alert-title"), "Edited by an author without alert.channel.write");
      await settle(p);
      t.eq(await p.attr(p.tid("alert-save"), "aria-disabled"), null, "the author can save");
      await p.click(p.tid("alert-save"));
      await sleep(1500);
      const put = sentTo(p, "PUT", /\/api\/alerts\/dst-ro$/);
      t.eq(put.map((x) => x.status), [200], "the real server takes the save: the destinations are not new");
      t.eq(p.requests.filter((r) => /\/targets|\/test/.test(r.url)).length, 0, "no request to the picker routes and no test");
      t.eq(fx.tests.length, 0, "no message goes to Discord or Telegram");
      await made(withDestinations("dst-view"));
      const r = await openAs(t, "viewer", "#alert=dst-view");
      t.eq((await rowTexts(r)).length, 3, "a reader sees the three rows");
      t.eq(await r.count(`${r.tid("alert-destinations-1")} button`), 0, "a reader has no button in the rows");
      t.eq(await r.eval(`document.querySelector('[data-testid="alert-add-destination-1"]')?.hidden ?? true`), true, "a reader has no Add a destination");
    },
  },

  {
    id: "B810",
    name: "a destination that is gone: a list without the id makes the row red with its line, the toolbar counts it, Choose another channel opens the area for the same bot, Save stays active, no request to Discord at save",
    server: "alerts",
    timeout: 120000,
    async run(t) {
      const doc = withDestinations("dst-gone");
      doc.notify[0].channels[1] = { channel: "ops-bot", to: "299", label: "Ops Alerts › Incidents › #old-room" };
      doc.notify[0].channels[2] = { channel: "ops-chat", to: "-100999", label: "Ops Telegram › Old chat" };
      const { p, fx } = await openEditor(t, { document: doc });
      await p.waitFor(`document.querySelectorAll('[data-testid^="alert-item-1-"][data-gone="true"]').length === 2`, { what: "two rows are gone", timeout: 20000 });
      t.assert(/gone or the bot lost access/.test(await textOf(p, p.tid("alert-item-1-1"))), "the Discord sentence: " + (await textOf(p, p.tid("alert-item-1-1"))));
      t.assert(/This chat is gone or the bot lost access/.test(await textOf(p, p.tid("alert-item-1-2"))), "the Telegram sentence: " + (await textOf(p, p.tid("alert-item-1-2"))));
      t.eq(await textOf(p, p.tid("alert-gone-chip")), "2 destinations gone", "the toolbar chip");
      t.eq(await p.eval(`getComputedStyle(document.querySelector('[data-testid="alert-item-1-1"]')).borderLeftColor !== getComputedStyle(document.querySelector('[data-testid="alert-item-1-0"]')).borderLeftColor`), true, "the gone row has its own edge");
      await p.click(p.tid("alert-gone-choose-1-1"));
      await p.waitSel(p.tid("alert-add-area-1"));
      t.eq(await p.attr(`${p.tid("alert-add-area-1")} [data-testid="alert-add-bot"][data-name="ops-bot"]`, "aria-checked"), "true", "the area opens for the same bot");
      await p.click(p.tid("alert-add-cancel"));
      await p.fill(p.tid("alert-title"), "A gone destination does not block the save");
      await settle(p);
      t.eq(await p.attr(p.tid("alert-save"), "aria-disabled"), null, "Save stays active");
      t.eq(fx.tests.length, 0, "no test goes to Discord at the open or at the save");
      // The second case of 30a.12c: the id is in the list that the page reads, and the newest failed send of the destination has the class destination_gone.
      // The send is real: the fake Discord refuses the place (`denySend`), and a firing alert sends to it. The failed row stays in the outbox of the server, so the
      // cases that read the last send of ops-bot (B770, B800, B802) must run before this one: the runner sorts the cases by their ids.
      const api = alertApi(t.server);
      await setValues(t.ch, [["dstgone", "h1", 50]]);
      t.own.push({ stop: () => setValues(t.ch, [["dstgone", "h1", 0]]) });
      t.channels.bots.denySend(botChannel("incidents").id);
      // This alert fires: its metric has a value above the level.
      await saveAlert(t, quiet("dst-sent", "Destination refused", [{ after: "0m", channels: [{ channel: "ops-bot", to: botChannel("incidents").id, label: DISCORD }] }], { format_version: 2 }, "dstgone"));
      let failed = [];
      for (let i = 0; i < 60 && !failed.length; i++) {
        await sleep(1000);
        failed = ((await api.call("GET", "api/channels/ops-bot/sends?limit=100&result=failed")).json?.items || []).filter((x) => x.uid === "dst-sent" && /^destination_gone/.test(x.detail));
      }
      t.assert(failed.length > 0, "the firing alert sent to the refused place, and the send failed with the class destination_gone");
      const g = await openEditor(t, { hash: "#alert=dst-sent" });
      await g.p.waitFor(`document.querySelectorAll('[data-testid^="alert-item-1-"][data-gone="true"]').length === 1`, { what: "the row is gone by its failed send", timeout: 20000 });
      t.eq(await textOf(g.p, g.p.tid("alert-gone-chip")), "1 destination gone", "the toolbar chip");
      t.assert(/gone or the bot lost access/.test(await textOf(g.p, g.p.tid("alert-item-1-0"))), "the line of the row: " + (await textOf(g.p, g.p.tid("alert-item-1-0"))));
    },
  },

  {
    id: "B811",
    name: "the test of a row: a destination sends {to, alert}, a fixed chip sends {}; the chip shows Sending a test…, Delivered to <label>, the refusal or Wait <n> s; the test works with an unsaved alert",
    server: "alerts",
    timeout: 120000,
    async run(t) {
      const { p, fx } = await openEditor(t, { document: withDestinations("dst-test") });
      await p.fill(p.tid("alert-title"), "An unsaved title");
      await sleep(300);
      await p.click(p.tid("alert-test-1-1"));
      await p.waitFor(`/Delivered to/.test(document.querySelector('[data-testid="alert-test-result"]')?.textContent || "")`, { what: "Delivered" });
      t.eq(fx.tests.length, 1, "one test goes to the fake Discord");
      t.eq([fx.tests[0].channel, fx.tests[0].to], ["ops-bot", botChannel("incidents").id], "the bot and the place");
      t.assert(/TEST/.test(fx.tests[0].text) && fx.tests[0].text.includes("An unsaved title"), "the message of the draft, marked TEST, with the unsaved title: " + fx.tests[0].text);
      const sent = sentTo(p, "POST", /\/api\/channels\/ops-bot\/test$/);
      t.eq([sent.length, sent[0].status], [1, 200], "one request, accepted");
      t.eq([sent[0].body.to, sent[0].body.alert.uid, sent[0].body.alert.title], [botChannel("incidents").id, "dst-test", "An unsaved title"], "the test carries the draft, saved or not");
      t.assert(/Delivered to .*incidents.*ago/.test(await textOf(p, p.tid("alert-test-result"))), "the chip: " + (await textOf(p, p.tid("alert-test-result"))));
      // A second test of the same bot within the spacing of 10 s: the real route answers 503 server_busy with Retry-After.
      await p.click(p.tid("alert-test-1-1"));
      await p.waitFor(`/Wait \\d+ s before another test/.test(document.querySelector('[data-testid="alert-test-result"]')?.textContent || "")`, { what: "Wait <n> s" });
      t.eq(sentTo(p, "POST", /\/api\/channels\/ops-bot\/test$/).map((x) => x.status), [200, 503], "the second test is refused by the spacing");
      t.eq(fx.tests.length, 1, "the refused test sent nothing");
      await p.click(p.tid("alert-test-1-0"));
      await p.waitFor(`document.querySelectorAll('[data-testid="alert-test-result"]').length === 2 && ![...document.querySelectorAll('[data-testid="alert-test-result"]')].some((x) => /Sending a test/.test(x.textContent))`, { what: "the chip of the fixed channel" });
      const fixed = sentTo(p, "POST", /\/api\/channels\/portal-oncall\/test$/);
      t.eq(fixed.length, 1, "the fixed chip sends one test to the real route");
      t.eq(fixed[0].body, {}, "a fixed chip sends {}");
      t.eq(fx.tests.length, 1, "the fixed channel test goes to the receiver of the channel, not to a bot");
      // A refusal: the fake Discord answers 403 with the code 50013 for a destination that it refuses, after the spacing of 10 s of the channel.
      await sleep(10500);
      t.channels.bots.denySend(botChannel("incidents").id);
      await p.click(p.tid("alert-test-1-1"));
      await p.waitFor(`/destination_gone/.test(document.querySelector('[data-testid="alert-test-1-1"]')?.closest("li")?.querySelector('[data-testid="alert-test-result"]')?.textContent || "")`, { what: "the refusal" });
      t.eq(sentTo(p, "POST", /\/api\/channels\/ops-bot\/test$/).map((x) => x.status), [200, 503, 502], "the refused destination gives 502 channel_failed");
      // The fake Discord logs the refused send (403), so `fx.tests` counts it: the chip and the status are the checks here.
      t.eq(fixed[0].status, 200, "the real route accepts the test of the fixed channel");
    },
  },

  {
    id: "B813",
    name: "the Folder field: text with suggestions (title, id, count), 6 rows then a scroll, the filter on the title or the id with no case and the part in bold, the keys, a pick gives the chip and the cross clears it, no select, no Create folder row, the helper text",
    server: "alerts",
    timeout: 120000,
    async run(t) {
      const { p } = await openEditor(t, { hash: "#new" });
      t.eq(await p.count('select[data-testid="alert-folder"]'), 0, "no select");
      t.assert(/An alert needs a folder\./.test(await textOf(p, p.tid("alert-folder-field"))), "the helper text");
      await p.click(p.tid("alert-folder"));
      await p.waitSel(p.tid("alert-folder-option"));
      const options = await textsOf(p, p.tid("alert-folder-option"));
      t.assert(options.every((o) => /\d+ alerts?$/.test(o)), "each row has the count: " + JSON.stringify(options));
      t.assert(options.every((o) => !/create folder/i.test(o)), "no row Create folder");
      await p.fill(p.tid("alert-folder"), "API");
      await p.waitFor(`document.querySelectorAll('[data-testid="alert-folder-option"]').length > 0`, { what: "a match with no case" });
      t.assert(await p.eval(`[...document.querySelectorAll('[data-testid="alert-folder-option"]')].every((o) => /api/i.test(o.textContent))`), "the filter keeps the folders that match");
      t.assert((await p.count(`${p.tid("alert-folder-option")} b`)) > 0, "the matching part is in bold");
      await p.press("ArrowDown");
      await p.press("Escape");
      t.eq(await p.attr(p.tid("alert-folder"), "aria-expanded"), "false", "Escape closes the list");
      await p.fill(p.tid("alert-folder"), "");
      await p.focus(p.tid("alert-folder"));
      await p.press("ArrowDown");
      await p.waitSel(p.tid("alert-folder-option"));
      await p.press("Enter");
      await p.waitSel(p.tid("alert-folder-chip"));
      const chip = await textOf(p, p.tid("alert-folder-chip"));
      t.assert(/·/.test(chip), "the chip shows <title> and <id>: " + chip);
      await p.click(p.tid("alert-folder-clear"));
      t.eq(await p.exists(p.tid("alert-folder-chip")), false, "the cross clears the chip");
    },
  },

  {
    id: "B814",
    name: "a new folder: the name Night shift gives the chip 'Night shift · night-shift' with New and the line, nothing is sent before the save; Équipe réseau & sécurité gives equipe-reseau-securite; the id of an existing folder gives the line and makes no folder",
    server: "alerts",
    timeout: 120000,
    async run(t) {
      const { p } = await openEditor(t, { hash: "#new" });
      const folderPosts = () => sentTo(p, "POST", /\/api\/folders$/).length;
      const type = async (text) => {
        await p.fill(p.tid("alert-folder"), text);
        await p.press("Enter");
        await sleep(300);
      };
      await type("Night shift");
      const chip = await textOf(p, p.tid("alert-folder-chip"));
      t.assert(/Night shift/.test(chip) && /night-shift/.test(chip) && /New/.test(chip), "the chip: " + chip);
      t.assert(/A new folder is made when you save the alert\./.test(await textOf(p, p.tid("alert-folder-field"))), "the line");
      t.eq(folderPosts(), 0, "nothing is sent before the save");
      await p.click(p.tid("alert-folder-clear"));
      await type("Équipe réseau & sécurité");
      t.assert(/equipe-reseau-securite/.test(await textOf(p, p.tid("alert-folder-chip"))), "the id of the accents: " + (await textOf(p, p.tid("alert-folder-chip"))));
      await p.click(p.tid("alert-folder-clear"));
      await type("Api");
      t.assert(/\bapi\b/.test(await textOf(p, p.tid("alert-folder-chip"))) && !/New/.test(await textOf(p, p.tid("alert-folder-chip"))), "a name that matches an id shows the folder that exists: " + (await textOf(p, p.tid("alert-folder-chip"))));
      t.eq(folderPosts(), 0, "no folder is made for a name that exists");
      t.assert(!(await alertApi(t.server).call("GET", "api/folders")).text.includes("night-shift"), "the real server holds no folder night-shift");
    },
  },

  {
    id: "B815",
    name: "the errors of the Folder field: !!! gives 'The name needs a letter or a digit.', a name of 44 characters gives the id too long, the field has aria-invalid, Save is not active",
    server: "alerts",
    timeout: 120000,
    async run(t) {
      const { p } = await openEditor(t, { hash: "#new" });
      await p.fill(p.tid("alert-folder"), "!!!");
      await p.press("Enter");
      await settle(p, 1200);
      t.assert(/The name needs a letter or a digit\./.test(await textOf(p, p.tid("alert-builder"))), "the text of the error");
      t.eq(await p.attr(p.tid("alert-folder"), "aria-invalid"), "true", "aria-invalid");
      t.eq(await p.attr(p.tid("alert-save"), "aria-disabled"), "true", "Save is not active");
      await p.fill(p.tid("alert-folder"), "a".repeat(44));
      await p.press("Enter");
      await settle(p, 1200);
      t.assert(/The id would be longer than 40 characters\. Use a shorter name\./.test(await textOf(p, p.tid("alert-builder"))), "the text of the long id");
    },
  },

  {
    id: "B816",
    name: "the save with a new folder: POST /api/folders then POST /api/alerts in this order; a failure of the second keeps the folder (Created, the callout, the next save sends the alert only); 409 and 403 give their texts",
    server: "alerts",
    servers: ["alertsaz"],
    timeout: 180000,
    async run(t) {
      const api = alertApi(t.server);
      const remove = async () => {
        const g = await api.get("folder-and-alert");
        if (g.status === 200) await api.del("folder-and-alert", g.etag);
        await api.call("DELETE", "api/folders/night-shift");
      };
      t.own.push({ stop: remove });
      const draft = (uid) => JSON.stringify(alertDoc({ uid, title: "Folder and alert", sql: metricSql("fld"), steps: THRESHOLD, notify: [{ after: "0m", channels: ["portal-oncall"] }] }), null, 2);
      const fill = async (p, uid) => {
        await p.fill(p.tid("alert-folder"), "Night shift");
        await p.press("Enter");
        await p.fill(p.tid("alert-title"), "Folder and alert");
        await jsonDraft(p);
        await p.fill(JSON_AREA, draft(uid));
        await builderView(p);
        await settle(p);
      };
      const posts = (p) => p.requests.filter((r) => r.method === "POST" && /\/api\/(folders|alerts)$/.test(r.url)).map((r) => `${r.url.split("/").pop()} ${r.status}`);
      // The create fails with the real answer for a uid that exists (409 already_exists): the folder stays.
      const a = await openEditor(t, { hash: "#new" });
      await fill(a.p, "api-errors");
      await a.p.click(a.p.tid("alert-save"));
      await a.p.waitFor(`/The folder exists now\\. The alert was not saved/.test(document.body.textContent)`, { what: "the callout" });
      t.eq(posts(a.p), ["folders 201", "alerts 409"], "the folder first, then the alert");
      t.eq(sentTo(a.p, "POST", /\/api\/folders$/)[0].body, { id: "night-shift", title: "Night shift" }, "the body of the folder");
      t.assert(/Created/.test(await textOf(a.p, a.p.tid("alert-folder-chip"))), "the chip shows Created");
      t.assert((await api.call("GET", "api/folders")).text.includes("night-shift"), "the real server holds the folder");
      // The author gives the alert a free uid: the next save sends the alert only.
      await jsonDraft(a.p);
      await a.p.fill(JSON_AREA, draft("folder-and-alert"));
      await builderView(a.p);
      await settle(a.p);
      await a.p.click(a.p.tid("alert-save"));
      await a.p.waitFor(`location.hash.includes("folder-and-alert")`, { what: "the saved alert opens" });
      t.eq(posts(a.p), ["folders 201", "alerts 409", "alerts 201"], "the next save sends the alert only");
      t.eq((await api.get("folder-and-alert")).json.folder, "night-shift", "the alert is in the folder that the first save made");
      await remove();
      // 409: another person made the folder first. The page has the folders of its open, so the new folder is not in them.
      const b = await openEditor(t, { hash: "#new" });
      t.eq((await api.createFolder("night-shift", "Night shift")).status, 201, "another person makes the folder");
      await fill(b.p, "folder-and-alert");
      await b.p.click(b.p.tid("alert-save"));
      await b.p.waitFor(`/Another person just created night-shift\\. Choose it\\./.test(document.body.textContent)`, { what: "the 409 text" });
      t.eq(posts(b.p), ["folders 409"], "no alert is created after a 409");
      await remove();
      // 403: the subject `limited` has dashboard.write on the folder api only, so it cannot make a folder.
      const c = await openAs(t, "limited", "#new");
      await fill(c, "folder-and-alert");
      await c.click(c.tid("alert-save"));
      await c.waitFor(`/Creating a folder needs dashboard\\.write\\./.test(document.body.textContent)`, { what: "the 403 text" });
      t.eq(posts(c), ["folders 403"], "no alert is created after a 403");
      t.eq(await c.exists(c.tid("alert-folder-chip")), true, "the draft stays");
    },
  },

  {
    id: "B817",
    name: "the Message section: at the end of the left column, the counters <n> / 500 and <n> / 200, a chip inserts {{name}} at the caret, the series chips are active in the line field only, an empty field is not in the saved document",
    server: "alerts",
    timeout: 120000,
    async run(t) {
      const { p } = await openEditor(t, { document: withDestinations("msg-a") });
      t.eq(await p.exists(p.tid("alert-message-section")), true, "the section exists");
      t.eq([await textOf(p, p.tid("alert-message-count")), await textOf(p, p.tid("alert-series-line-count"))], ["0 / 500", "0 / 200"], "the counters");
      await p.fill(p.tid("alert-message"), "Late: ");
      await settle(p);
      await p.click(p.tid("alert-var-title"));
      t.eq(await p.eval(`document.querySelector('[data-testid="alert-message"]').value`), "Late: {{title}}", "a click on a chip inserts the variable");
      t.eq(await p.attr(p.tid("alert-var-key"), "aria-disabled"), "true", "a series chip is off while the focus is in Message");
      await p.focus(p.tid("alert-series-line"));
      await sleep(200);
      t.eq(await p.attr(p.tid("alert-var-key"), "aria-disabled"), null, "a series chip is active in the line field");
      await p.fill(p.tid("alert-message"), "");
      await settle(p);
      const doc = (await jsonDraft(p));
      t.eq(["message", "series_line"].filter((m) => m in doc), [], "an empty field is not in the document");
    },
  },

  {
    id: "B818",
    name: "the preview: Discord, Telegram and Email change the text, the counter and its limit (2,000, 4,096, none), the escape and the subject; with no result the preview uses the sample series and says so",
    server: "alerts",
    timeout: 120000,
    async run(t) {
      const { p } = await openEditor(t, { document: withDestinations("msg-b") });
      await p.fill(p.tid("alert-message"), "{{title}} is late (-5)");
      await sleep(300);
      t.assert(/sample series/.test(await textOf(p, p.tid("alert-message-from"))), "with no result: the sample series");
      const seg = async (word) => p.eval(`[...document.querySelectorAll('[data-testid="alert-message-type"] button')].find((b) => b.textContent === ${JSON.stringify(word)}).click()`);
      await seg("Discord");
      t.assert(/ \/ 2,000 \(Discord\)/.test(await textOf(p, p.tid("alert-message-counter"))), "the limit of Discord: " + (await textOf(p, p.tid("alert-message-counter"))));
      t.assert(/\\\(-5\\\)|\\-5/.test(await textOf(p, p.tid("alert-message-text"))) || /\(-5\)/.test(await textOf(p, p.tid("alert-message-text"))), "the Discord text: " + (await textOf(p, p.tid("alert-message-text"))));
      await seg("Telegram");
      t.assert(/ \/ 4,096 \(Telegram\)/.test(await textOf(p, p.tid("alert-message-counter"))), "the limit of Telegram");
      await seg("Email");
      t.assert(/no limit/.test(await textOf(p, p.tid("alert-message-counter"))), "Email has no limit");
      t.assert(/Subject/.test(await textOf(p, p.tid("alert-message-bubble"))) || (await p.count(`${p.tid("alert-message-bubble")} dt`)) > 0 || /Subject/.test(await textOf(p, p.tid("alert-message-section"))), "Email shows a subject");
    },
  },

  {
    id: "B819",
    name: "an unknown variable: {{lag}} gives a wavy line and 'Unknown variable lag. Variables: <list>.', the preview says 'No preview: fix the message first.', Save is not active, and the real validate refuses the same text with bad_format at /message",
    server: "alerts",
    timeout: 120000,
    async run(t) {
      // A saved alert is complete, so the message is the only problem (a new draft has the Required problems of 30a.13 too).
      const { p } = await openEditor(t, { document: quiet("msg-unk", "Unknown variable page", [{ after: "0m", channels: ["portal-oncall"] }]) });
      await p.fill(p.tid("alert-message"), "Lag is {{lag}}");
      await settle(p);
      const text = await textOf(p, p.tid("alert-message-section"));
      t.assert(/Unknown variable lag\. Variables: /.test(text), "the text of the error: " + text.slice(0, 300));
      t.eq(await textOf(p, p.tid("alert-message-nopreview")), "No preview: fix the message first.", "no preview");
      t.eq(await p.attr(p.tid("alert-save"), "aria-disabled"), "true", "Save is not active");
      t.assert(/^Fix the 1 problem first:/.test((await p.attr(p.tid("alert-save"), "data-tooltip")) || ""), "the tooltip of Save: " + (await p.attr(p.tid("alert-save"), "data-tooltip")));
      // The real validate gets the draft of the page, and it gives the same fault.
      const v = lastValidate(p);
      t.assert(v && v.body.document.message === "Lag is {{lag}}", "the page sent the draft to the real validate");
      t.eq(v.status, 200, "validate answers");
      const doc = quiet("msg-unknown", "Unknown variable", [{ after: "0m", channels: ["portal-oncall"] }]);
      doc.message = "Lag is {{lag}}";
      const r = await alertApi(t.server).call("POST", "api/alerts/validate", { body: { folder: "api", document: doc } });
      t.eq(r.status, 200, "validate answers");
      t.assert(r.json.errors.some((e) => e.pointer === "/message" && e.code === "bad_format"), "the server gives bad_format at /message: " + JSON.stringify(r.json.errors));
    },
  },

  {
    id: "B820",
    name: "the tones of the counter and the warning: green below 90 %, amber from 90 %, red above the limit; the line 'The longest text is <W> units for <name> (<type>), limit <L>.'; a red counter blocks Save and the server gives the same out_of_range",
    server: "alerts",
    timeout: 120000,
    async run(t) {
      const { p } = await openEditor(t, { document: withDestinations("msg-c") });
      const tone = () => p.attr(p.tid("alert-message-meter"), "data-tone");
      await p.fill(p.tid("alert-message"), "x".repeat(10));
      await sleep(300);
      t.eq(await tone(), "ok", "a short text is green");
      t.assert(/The longest text is \d[\d,]* units for .* \(.*\), limit [\d,]+\./.test(await textOf(p, p.tid("alert-message-strictest"))), "the line of the strictest channel: " + (await textOf(p, p.tid("alert-message-strictest"))));
      // The worst-case sizes (FE-210): {{max_key}}{{title}}{{uid}} is 1,861 units of 2,000 (amber), six {{title}} are 2,037 (red).
      await p.fill(p.tid("alert-message"), "{{max_key}}{{title}}{{uid}}");
      await sleep(300);
      t.eq(await tone(), "warn", "from 90 % the counter is amber: " + (await textOf(p, p.tid("alert-message-counter"))));
      await p.fill(p.tid("alert-message"), "{{title}}".repeat(6));
      await settle(p);
      t.eq(await tone(), "error", "above the limit the counter is red: " + (await textOf(p, p.tid("alert-message-counter"))));
      t.eq(await p.attr(p.tid("alert-save"), "aria-disabled"), "true", "a red counter blocks Save");
      t.assert(/longest text is 2,037 units, above the limit 2,000 of the channel ops-bot/i.test(await textOf(p, p.tid("alert-builder"))), "the error is shown at the field: " + (await textOf(p, p.tid("alert-message-section"))).slice(0, 300));
      // The real validate gets the same draft (a destination of ops-bot, a Discord bot with the limit 2,000) and gives out_of_range at /message.
      const v = lastValidate(p);
      t.assert(v && v.body.document.message === "{{title}}".repeat(6), "the page sent the draft to the real validate");
      const r = await alertApi(t.server).call("POST", "api/alerts/validate", { body: { folder: "api", document: { ...withDestinations("msg-long"), message: "{{title}}".repeat(6) } } });
      t.eq(r.status, 200, "validate answers");
      t.assert(r.json.errors.some((e) => e.pointer === "/message" && e.code === "out_of_range"), "the server gives out_of_range at /message: " + JSON.stringify(r.json.errors));
      t.assert(r.json.errors.every((e) => e.code !== "unknown_member"), "the server knows the member message: " + JSON.stringify(r.json.errors.map((e) => [e.pointer, e.code])));
    },
  },

  {
    id: "B821",
    name: "the escape in the preview: the label values ch_1 and ch*2 of a Dry run show as ch\\_1 and ch\\*2 in the bytes of the Discord preview and as plain values in Telegram and Email; the text of the author keeps its Markdown; the link is not escaped",
    server: "alerts",
    timeout: 180000,
    async run(t) {
      const { p } = await openEditor(t, { hash: "#new=api" });
      // A time series with two series whose host values need the escape of Discord: the real Dry run reads them from the real source.
      // The Threshold is 1: each series is in breach, so the preview lists the series of the Dry run.
      const breach = [{ severity: "warning", is: "above", values: [1] }];
      const doc = alertDoc({ uid: "msg-escape", title: "Escape", sql: "SELECT 1", steps: breach, notify: [{ after: "0m", channels: ["portal-oncall"] }] });
      doc.queries[0].format = "time_series";
      doc.queries[0].sql = ["SELECT toStartOfMinute(now()) - INTERVAL number MINUTE AS t, if(number % 2 = 0, 'ch_1', 'ch*2') AS host, toFloat64(number + 2) AS v FROM numbers(6) ORDER BY t"];
      doc.expressions = [{ ref: "B", kind: "reduce", input: "A", function: "last", mode: "drop_non_numeric" }, { ref: "C", kind: "threshold", input: "B", steps: breach }];
      doc.condition = "C";
      doc.series_line = "{{label.host}}: {{value}}";
      doc.message = "**Late** {{link}}";
      await jsonDraft(p);
      await p.fill(JSON_AREA, JSON.stringify(doc, null, 2));
      await builderView(p);
      await settle(p);
      await p.click(p.tid("alert-dry-run"));
      await p.waitFor(`/last Dry run/.test(document.querySelector('[data-testid="alert-message-from"]')?.textContent || "")`, { what: "the preview uses the Dry run", timeout: 30000 });
      t.eq(await textOf(p, p.tid("alert-message-fit")), "2 of 2 series listed.", "the line of the listed series");
      const seg = async (word) => p.eval(`[...document.querySelectorAll('[data-testid="alert-message-type"] button')].find((b) => b.textContent === ${JSON.stringify(word)}).click()`);
      const bytes = () => p.eval(`document.querySelector('[data-testid="alert-message-text"]').textContent`);
      await seg("Discord");
      const discord = await bytes();
      t.assert(discord.includes("ch\\_1: ") && discord.includes("ch\\*2: "), "Discord escapes _ and * in the values: " + discord);
      t.assert(discord.includes("**Late**"), "the Markdown of the author stays");
      t.assert(/https?:\/\/[^\s]+alerts#alert=msg-escape/.test(discord), "the link is not escaped: " + discord);
      for (const word of ["Telegram", "Email"]) {
        await seg(word);
        const text = await bytes();
        t.assert(text.includes("ch_1: ") && text.includes("ch*2: "), `${word} has the plain values: ` + text);
      }
    },
  },
];
