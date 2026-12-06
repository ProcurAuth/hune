// SPDX-License-Identifier: MIT OR Apache-2.0
// Page helpers of the alert cases B700 to B794: open a view, read the hooks of 32.16 (`data-chart`, `data-spans`, `data-runs`), read the notices,
// the tooltips and the texts of a card.
import { alertApi } from "./alerts.mjs";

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

/** The servers of the fake bot of `discordBot`: the first has 16 channels, so its list scrolls. */
export const BOT_GUILDS = [
  { id: "100", name: "Ops Alerts", channels: ["general", "deploys", "incidents", "on-call", "platform", "database", "backups", "network", "security", "billing", "releases", "support", "hune-test", "hune-alerts", "random", "status"].map((name, i) => ({ id: String(200 + i), name })) },
  { id: "101", name: "Staging", channels: ["general", "hune-staging", "qa"].map((name, i) => ({ id: String(300 + i), name })) },
];

/** The id of a channel of `BOT_GUILDS` by its name, in the server `guild` (the first by default). */
export const botChannel = (name, guild = 0) => BOT_GUILDS[guild].channels.find((c) => c.name === name);

/**
 * Makes the channel team-discord a Discord channel with a bot for the page `p`, as 30.17 gives it: the list of the channels, the targets and the
 * choice answer with fixed bodies. The real server has the webhook form only, and a test never connects to Discord. Call it before `p.goto`.
 * `variant`: "set" (the choice is #hune-alerts), "none", "config", "readonly", "token" (Discord refuses the token), "noserver", "gone" (the
 * saved channel left the list) or "busy". The choice of `pick` (a name of the first server) gets the answer 200. It returns the function that
 * removes the rules.
 */
export async function discordBot(t, p, variant, { pick = "deploys" } = {}) {
  const real = (await alertApi(t.server).channels()).json;
  const saved = (name, id, guild = "Ops Alerts") => ({ kind: "bot", source: "state", id, label: `${guild} › #${name}`, changed_by: "alice", changed_at: "2026-12-05T14:32:00.000Z", writable: variant !== "readonly" });
  const destination = {
    set: saved("hune-alerts", botChannel("hune-alerts").id), readonly: saved("hune-alerts", botChannel("hune-alerts").id), busy: saved("hune-alerts", botChannel("hune-alerts").id),
    gone: saved("old-alerts", "999", "Old Server"),
    config: { kind: "bot", source: "config", id: "111111111111111111", label: null, changed_by: null, changed_at: null, writable: false },
  }[variant] || { kind: "bot", source: "none", id: null, label: null, changed_by: null, changed_at: null, writable: true };
  const answer = (status, body, headers = {}) => ({ status, headers: { "Content-Type": "application/json", ...headers }, body: JSON.stringify(body) });
  const fail = (status, code, extra = {}, headers = {}) => answer(status, { error: { code, message: "x", retryable: status === 503, ...extra } }, headers);
  const list = { ...real, items: real.items.map((i) => (i.name === "team-discord" ? { ...i, destination } : i)) };
  const targets = variant === "token" ? fail(502, "channel_failed", { channel: "team-discord", reason: "status", status: 401, remote_code: null })
    : variant === "busy" ? fail(503, "server_busy", {}, { "Retry-After": "3" }) : answer(200, { guilds: variant === "noserver" ? [] : BOT_GUILDS });
  const chosen = botChannel(pick);
  const put = answer(200, { channel: "team-discord", destination: { ...saved(pick, chosen.id), changed_by: "bob", changed_at: "2026-12-06T10:00:00.000Z" } });
  const stops = [
    p.fulfillWhen((r) => r.method === "GET" && r.url.endsWith("api/channels"), answer(200, list)),
    p.fulfillWhen((r) => r.method === "GET" && r.url.endsWith("api/channels/team-discord/targets"), targets),
    p.fulfillWhen((r) => r.method === "PUT" && r.url.endsWith("api/channels/team-discord/target"), put),
  ];
  return () => stops.forEach((stop) => stop());
}
