// SPDX-License-Identifier: MIT OR Apache-2.0
// Page helpers of the alert cases B700 to B794: open a view, read the hooks of 32.16 (`data-chart`, `data-spans`, `data-runs`), read the notices,
// the tooltips and the texts of a card.
import { alertApi } from "./alerts.mjs";
import { alertDoc, metricSql } from "./alert_fixture.mjs";
import { BOT_GUILDS } from "./fake_channels.mjs";

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Open the alerts page of the server of the case with a query text (`"?open=all"`) and a hash (`"#channels"`). */
export async function openAlerts(t, query = "", opts = {}) {
  const p = opts.page || (await t.page(opts));
  await p.goto(t.url("alerts" + query));
  await p.waitSel(p.tid("alerts-page"));
  await p.idle();
  return p;
}

/** Open the workspace of one alert. */
export async function openAlert(t, uid, opts = {}) {
  const p = await openAlerts(t, `${opts.query || ""}#alert=${uid}${opts.tab ? `&tab=${opts.tab}` : ""}`, opts);
  await p.waitSel(p.tid("alert-workspace"));
  return p;
}

/** Wait for the builder of the workspace. */
export async function waitBuilder(p) {
  await p.waitSel(`${p.tid("alert-builder")} ${p.tid("alert-actions")}`, { timeout: 20000 });
  await p.idle();
}

/** The parsed attribute `data-chart` of a chart box, or null. */
export const chartOf = (p, testid) => p.eval(`(() => { const e = document.querySelector('[data-testid=${JSON.stringify(testid)}]'); return e && e.dataset.chart ? JSON.parse(e.dataset.chart) : null; })()`);

/** Wait until the chart box `testid` has a draw (and `pred`, an expression on `c`, holds). */
export async function waitChart(p, testid, pred = "true", timeout = 20000) {
  await p.waitFor(`(() => { const e = document.querySelector('[data-testid=${JSON.stringify(testid)}]'); if (!e || !e.dataset.chart) return false; const c = JSON.parse(e.dataset.chart); return (c.draws > 0 || c.empty) && (${pred}); })()`, { what: `the chart ${testid}`, timeout });
  return chartOf(p, testid);
}

/** The texts of the notices that show now. */
export const notices = (p) => p.eval(`[...document.querySelectorAll('[data-testid="notice"] .notice__text')].map((e) => e.textContent)`);

/** Wait for a notice whose text matches `re`, and give its text. */
export async function waitNotice(p, re, timeout = 15000) {
  await p.waitFor(`[...document.querySelectorAll('[data-testid="notice"] .notice__text')].some((e) => ${re}.test(e.textContent))`, { what: `a notice ${re}`, timeout });
  return (await notices(p)).find((x) => re.test(x));
}

/** Remove each notice (a case that looks for a new notice starts clean). */
export const clearNotices = (p) => p.eval(`document.querySelectorAll('[data-testid="notice"]').forEach((n) => n.remove())`);

/** The normalised text of the first element of `sel`, or null. */
export const textOf = (p, sel) => p.eval(`(() => { const e = document.querySelector(${JSON.stringify(sel)}); return e ? e.textContent.replace(/\\s+/g, " ").trim() : null; })()`);

/** The `data-tooltip` of the first element of `sel`, or null. */
export const tipOf = (p, sel) => p.attr(sel, "data-tooltip");

/** The texts of each element of `sel`, normalised. */
export const textsOf = (p, sel) => p.eval(`[...document.querySelectorAll(${JSON.stringify(sel)})].map((e) => e.textContent.replace(/\\s+/g, " ").trim())`);

/** The requests of the page to a route of section 30 (the path after the origin, with the query). */
export function alertRequests(p, t) {
  const base = t.url("");
  return p.requests.filter((r) => r.url.startsWith(base)).map((r) => ({ method: r.method, path: r.url.slice(base.length), status: r.status, t: r.t, body: r.body, headers: r.headers }))
    .filter((r) => /^api\/(alerts|alert-values|incidents|silences|channels)/.test(r.path));
}

/** Open a group card (its toggle) and wait for its cards. */
export async function openGroup(p, folder) {
  const toggle = p.tid(`alert-group-${folder}-toggle`);
  await p.waitSel(toggle);
  await p.idle();
  for (let i = 0; i < 3; i++) {
    if ((await p.attr(toggle, "aria-expanded")) !== "true") await p.click(toggle);
    try {
      await p.waitFor(`document.querySelector('[data-testid="alert-group-${folder}"] .agrid')?.children.length > 0`, { what: `the cards of ${folder}`, timeout: 5000 });
      return;
    } catch (e) {
      if (i === 2) throw e;
    }
  }
}

/** The list item of an alert from the server of the case. */
export const itemOf = (t, uid) => alertApi(t.server).item(uid);

/**
 * Make a folder and alerts of a case alone, and give a function that removes them (the alerts, then the folder). `headers` is the identity of the
 * mode authzen (a function that gives the headers).
 */
export async function scratchAlerts(t, folder, title, docs, { server = t.server, headers = {} } = {}) {
  const a = alertApi(server, headers);
  const f = await a.createFolder(folder, title);
  t.assert(f.status === 201, `folder ${folder}: ${f.status} ${f.text.slice(0, 200)}`);
  for (const d of docs) {
    const r = await a.create(folder, d);
    t.assert(r.status === 201, `create ${d.uid}: ${r.status} ${r.text.slice(0, 400)}`);
  }
  return async () => {
    for (const d of docs) {
      const g = await a.get(d.uid);
      if (g.status === 200) await a.del(d.uid, g.etag);
    }
    await a.call("DELETE", `api/folders/${folder}`);
  };
}

/** Set the theme of the page as the theme button does (9.25), and reload. */
export async function setTheme(p, theme) {
  await p.eval(`localStorage.setItem("hune.theme", ${JSON.stringify(theme)})`);
  await p.reload();
  await p.idle();
}

/** The four cells of the line of a card: `{ k, v, tip }` for highest, interval, last and next (30a.7 rules 7 and 8). */
export const cardCells = (p, uid) => p.eval(`[...document.querySelectorAll('[data-testid="alert-card-${uid}"] .acard__facts > .acell')].map((c) => { const k = c.querySelector(".acell__k").textContent; return { k: k.replace(/:$/, ""), v: c.textContent.replace(k, "").trim(), tip: c.getAttribute("data-tooltip") }; })`);

/** The tooltip of the state badge of a card: the full state words, then the state line and the escalation line (30a.7 rule 5). */
export const stateTip = (p, uid) => p.attr(`[data-testid="alert-card-${uid}"] .acard__name .state`, "data-tooltip");

// The data of the fake Discord and of the fake Telegram of the fixture: lib/fake_channels.mjs holds them, and the real routes of 30.17 give them to the page.
export { BOT_CHATS, BOT_FOUND, BOT_GUILDS } from "./fake_channels.mjs";

/** The channel of `BOT_GUILDS` by its name, in the server `guild` (the first by default): `{ id, name, type, label }`. */
export const botChannel = (name, guild = 0) => {
  const g = BOT_GUILDS[guild];
  return [...g.channels, ...g.categories.flatMap((k) => k.channels)].find((c) => c.name === name);
};

/** Answers each request for which `fn(request)` gives `{ status, headers, body }`; a request for which it gives null goes on. It returns the function that removes the rule. */
export function answerWhen(p, fn) {
  const h = (req) => {
    const r = fn(req);
    return r ? { fulfill: r } : null;
  };
  p.pausedHandlers.push(h);
  return () => {
    p.pausedHandlers = p.pausedHandlers.filter((x) => x !== h);
  };
}

/** The modes of the fake Discord and of the fake Telegram that a variant of `botsFixture` selects (lib/fake_channels.mjs). */
const VARIANT_MODES = {
  noserver: ["discord", "noserver"], nochannel: ["discord", "nochannel"], failed: ["discord", "failed"], toolarge: ["discord", "toolarge"], busy: ["discord", "busy"],
  nochat: ["telegram", "nochat"], unavail: ["telegram", "unavail"],
};

/**
 * Sets the scenario of the bots of the fixture and counts what they get. The pages of the bots (`ops-bot`, `ops-chat`, `dev-bot`, `alerts-bot`) are real:
 * the server reads the fake Discord and the fake Telegram of `t.channels` (lib/fake_channels.mjs). `variant` selects the answers of the fake services:
 * "set" (the lists of `BOT_GUILDS` and `BOT_CHATS`), "noserver", "nochannel", "failed" (the connection breaks), "toolarge" (an answer above 2 MiB), "busy"
 * (Discord answers 429 with Retry-After 7), "nochat" and "unavail" (Telegram answers 409 to `getUpdates`). The refused token is the bot `dev-bot`.
 * A subject with no `alert.channel.write` is the subject `limited` of the server `alertsaz` (B802). The call waits for the spacing of the reads of 26.2, so the first read of the page is accepted. Call it before the page opens.
 * It returns `{ stop, tests, reads }`: `tests` lists the messages that the fake services got after the call (`{ channel, to, text }`), and `reads[name]`
 * counts the reads of the targets of a bot after the call.
 */
export async function botsFixture(t, variant = "set") {
  const bots = t.channels.bots;
  await bots.settle();
  bots.reset();
  if (VARIANT_MODES[variant]) bots.mode(...VARIANT_MODES[variant]);
  const names = ["ops-bot", "ops-chat", "dev-bot", "alerts-bot"];
  const base = Object.fromEntries(names.map((n) => [n, bots.reads(n)]));
  const sent = Object.fromEntries(names.map((n) => [n, bots.sends(n).length]));
  const reads = {};
  for (const n of names) Object.defineProperty(reads, n, { get: () => bots.reads(n) - base[n], enumerable: true });
  return {
    stop: () => bots.reset(),
    reads,
    get tests() {
      return names.flatMap((n) => bots.sends(n).slice(sent[n]).map((x) => ({ channel: n, to: x.to, text: x.text })));
    },
  };
}

/**
 * Make the folder `botx-<tag>` and four alerts `bot-errors-<tag>`, `bot-latency-<tag>`, `bot-insert-<tag>` and `bot-chat-<tag>` that name destinations
 * (format 2, 22.2), and give the function that removes them. A removed uid cannot be used again in a store, so each case gives its own `tag`. The alerts never fire (their
 * query has no row and `if_no_data` is `ok`), so the fake services get no send from them. `ops-bot` has two destinations (the channels 211 and 221 of
 * `BOT_GUILDS`) and three alerts, `ops-chat` has one destination (a chat of `BOT_CHATS`) and one alert. The page of a bot lists them in "Used by"
 * (`used_by` of 30.17).
 */
export async function botAlerts(t, tag) {
  const dest = (channel, to, label) => [{ after: "0m", channels: [{ channel, to, label }] }];
  const doc = (uid, title, notify) => ({ ...alertDoc({ uid, title, sql: metricSql("botnone"), steps: [{ severity: "warning", is: "above", values: [10] }], ifNoData: "ok", notify }), format_version: 2 });
  const docs = [
    doc(`bot-errors-${tag}`, "Bot error rate", dest("ops-bot", "211", "Ops Alerts › Incidents › #incidents")),
    doc(`bot-latency-${tag}`, "Bot latency p95", dest("ops-bot", "211", "Ops Alerts › Incidents › #incidents")),
    doc(`bot-insert-${tag}`, "Bot insert errors", dest("ops-bot", "221", "Ops Alerts › On-call › #pager")),
    doc(`bot-chat-${tag}`, "Bot chat alert", dest("ops-chat", "-1001234567890", "Ops Telegram › Ops alerts")),
  ];
  return scratchAlerts(t, `botx-${tag}`, "Bot alerts", docs);
}
