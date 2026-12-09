// SPDX-License-Identifier: MIT OR Apache-2.0
// The fake receivers of the channels of the alert cases (28.4 to 28.7, 32.16): one HTTP server for the types `portal` and `webhook` (the test
// channels have an `http` URL), and one HTTPS server for `telegram` and `discord`, with the synthetic certificate of
// `crates/hune-source/tests/fixtures/tls/` (the names `clickhouse-test` and `127.0.0.1`; `alerting.ca_file` names its CA). Each server keeps the
// requests that it gets. A case sets the answer of a channel with `fail(name, status)` and `ok(name)`. A test tool: it is not shipped.
//
// The HTTPS server also plays the two bot services (28.6, 28.7). The fake Discord answers the calls of the discovery (`GET /users/@me`, `GET
// /users/@me/guilds` with the paging by `after`, and for each guild `/channels`, `/roles` and `/members/<bot>`) and the send (`POST
// /channels/<id>/messages`). The permission data come from `BOT_GUILDS`, so the real algorithm of 28.7 rule 13 gives the lists. The fake Telegram
// answers `getMe`, `getUpdates`, `getChat`, `getChatMember` and `sendMessage` for `BOT_CHATS`. The bot of a request is the bot whose token the
// request holds. `fake.bots` sets the scenario of a case (`mode`, `denySend`) and reads what the bots got (`reads`, `sends`, `settle`).
import { createServer as createHttp } from "node:http";
import { createServer as createHttps } from "node:https";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { ROOT } from "./env.mjs";

const TLS = join(ROOT, "crates/hune-source/tests/fixtures/tls");
export const FAKE_CA = join(TLS, "ca.pem");

/** The secrets of the fake channels: synthetic values that a case looks for in the DOM (B770). */
export const SECRETS = {
  portalKey: "api_browser-portal-key-0001",
  webhookHeader: "browser-webhook-secret-0001",
  telegramToken: "1234567:browser-telegram-token",
  discordPath: "/api/webhooks/1000/browser-discord-token",
  chatId: "-1001234567890",
  group: "oncall",
  // The bots (no `chat_id` and no `channel_id`, except the locked bot): the token of each one.
  discordBot: "browser-discord-bot-token-ops-0001",
  discordDevBot: "browser-discord-bot-token-dev-0001",
  discordLockedBot: "browser-discord-bot-token-locked-0001",
  telegramBot: "7001:browser-telegram-bot-token",
};

/** The id of the Discord channel of the locked bot (`channel_id` of the block `alerts-bot`). */
export const LOCKED_CHANNEL_ID = "1000000000000000001";

/** The bots of the fixture by token: the name of the block. */
const DISCORD_BOTS = new Map([
  [SECRETS.discordBot, "ops-bot"],
  [SECRETS.discordDevBot, "dev-bot"],
  [SECRETS.discordLockedBot, "alerts-bot"],
]);
const TELEGRAM_BOT = "ops-chat";
const DISCORD_API = "/api/v10";

const VIEW_CHANNEL = 1 << 10;
const SEND_MESSAGES = 1 << 11;

const named = (id, name, category, guild, type = 0) => ({ id: String(id), name, type, label: `${guild} \u203a ${category ? `${category} \u203a ` : ""}#${name}` });
/**
 * The servers of the fake Discord, in the shape of 30.17: the first has loose channels, three categories and three channels that the bot cannot use
 * (`hidden`). The fake writes for each one the permission data that the real algorithm reads. A channel of type 5 is an announcement channel.
 */
export const BOT_GUILDS = [
  { id: "100", name: "Ops Alerts", hidden: 3, channels: [named(200, "general", null, "Ops Alerts"), named(201, "random", null, "Ops Alerts")],
    categories: [
      { id: "400", name: "Incidents", channels: [named(210, "alerts", "Incidents", "Ops Alerts"), named(211, "incidents", "Incidents", "Ops Alerts"), named(212, "status-updates", "Incidents", "Ops Alerts", 5)] },
      { id: "401", name: "On-call", channels: [named(220, "handover", "On-call", "Ops Alerts"), named(221, "pager", "On-call", "Ops Alerts")] },
      { id: "402", name: "Engineering", channels: ["platform", "database", "backups", "network", "security"].map((n, i) => named(230 + i, n, "Engineering", "Ops Alerts")) },
    ] },
  { id: "101", name: "Staging", hidden: 0, channels: ["general", "hune-staging", "qa"].map((n, i) => named(300 + i, n, null, "Staging")), categories: [] },
  { id: "102", name: "Sandbox", hidden: 2, channels: [], categories: [] },
];
/** The chats of the fake Telegram bot, in the order of the title (28.6 rule 16: the byte order of the title, then the id). */
export const BOT_CHATS = [
  { id: "311", title: "Alice", username: null, type: "private", can_post: true, reason: null },
  { id: "-1001234567890", title: "Ops alerts", username: null, type: "channel", can_post: true, reason: null },
  { id: "-1009876543210", title: "Platform team", username: "platform_team", type: "supergroup", can_post: true, reason: null },
  { id: "-1005550001111", title: "Status feed", username: "acme_status", type: "channel", can_post: false, reason: "no_post_right" },
].map((c) => ({ ...c, label: `Ops Telegram \u203a ${c.title}` }));
/** A chat that the list does not hold and that the find reaches by `@shop_alerts` or by its id. */
export const BOT_FOUND = { id: "-1001122334455", title: "Shop alerts", username: "shop_alerts", type: "supergroup", can_post: true, reason: null, label: "Ops Telegram \u203a Shop alerts" };

/** The channels of a guild in the shape of the answer of Discord, with the permission overwrites that make `hidden` channels and a voice channel. */
function discordChannels(g, mode) {
  const out = [];
  const everyone = (allow, deny) => ({ id: g.id, type: 0, allow: String(allow), deny: String(deny) });
  const closed = mode === "nochannel" ? [everyone(0, VIEW_CHANNEL)] : [];
  let position = 0;
  const text = (c, parent) => out.push({ id: c.id, type: c.type, name: c.name, position: position++, parent_id: parent, permission_overwrites: closed });
  g.channels.forEach((c) => text(c, null));
  for (const k of g.categories) {
    out.push({ id: k.id, type: 4, name: k.name, position: position++, parent_id: null, permission_overwrites: [] });
    k.channels.forEach((c) => text(c, k.id));
  }
  // The channels that the bot cannot use: no View Channel for @everyone, no Send Messages for @everyone, a deny of the bot itself.
  const hiddenOverwrites = [[everyone(0, VIEW_CHANNEL)], [everyone(0, SEND_MESSAGES)], [{ id: "200", type: 1, allow: "0", deny: String(VIEW_CHANNEL) }]];
  const all = mode === "nochannel" ? 0 : g.hidden;
  for (let i = 0; i < all; i++) {
    out.push({ id: String(900 + Number(g.id) * 10 + i), type: 0, name: `staff-${i}`, position: position++, parent_id: null, permission_overwrites: hiddenOverwrites[i % 3] });
  }
  if (g.id === "100") out.push({ id: "950", type: 2, name: "Voice", position: position++, parent_id: null, permission_overwrites: [] });
  return out;
}

/** The ids of the Discord channels where a bot can send, and the ids of the Telegram chats where it can post. */
const usableChannelIds = () => new Set(BOT_GUILDS.flatMap((g) => [...g.channels, ...g.categories.flatMap((k) => k.channels)]).map((c) => c.id));
const postableChatIds = () => new Set([...BOT_CHATS, BOT_FOUND].filter((c) => c.can_post).map((c) => c.id));

/** The chat object of Telegram and the status of the bot in it (28.6 rule 15). */
function telegramChat(c) {
  const kind = c.type;
  if (kind === "private") return { id: Number(c.id), type: kind, first_name: c.title };
  return { id: Number(c.id), type: kind, title: c.title, ...(c.username ? { username: c.username } : {}) };
}
function telegramMember(c) {
  if (c.id === BOT_CHATS[1].id) return { status: "administrator", can_post_messages: true };
  return { status: "member" };
}

/** The channel of a request: by its path, and for a Discord bot by its token. */
function channelOf(path, headers = {}) {
  if (path.startsWith(`${DISCORD_API}/`)) return DISCORD_BOTS.get((headers.authorization || "").replace(/^Bot /, "")) || "discord-unknown";
  if (path.startsWith(`/bot${SECRETS.telegramBot}/`)) return TELEGRAM_BOT;
  if (path.startsWith("/api/v1/alerts")) return "portal-oncall";
  if (path.startsWith("/hooks/billing")) return "billing-webhook";
  if (path.startsWith(`/bot${SECRETS.telegramToken}/`)) return "ops-telegram";
  if (path.startsWith(SECRETS.discordPath)) return "team-discord";
  return null;
}

/** The answer of a working receiver of each type. */
const OK = {
  "portal-oncall": { status: 201, body: '{"targets":1}' },
  "billing-webhook": { status: 200, body: "{}" },
  "ops-telegram": { status: 200, body: '{"ok":true,"result":{}}' },
  "team-discord": { status: 204, body: "" },
};

const json = (status, value, headers = {}) => ({ status, body: JSON.stringify(value), headers });

/** The answer of the fake Discord to one request of a bot (28.7). `state` holds the mode of the scenario and the ids that refuse a send. */
function discordReply(req, bot, body, state) {
  const [path, query = ""] = req.url.slice(DISCORD_API.length).split("?");
  const params = new URLSearchParams(query);
  if (bot === "discord-unknown" || bot === "dev-bot") return json(401, { message: "401: Unauthorized", code: 0 });
  if (req.method === "POST") {
    const m = /^\/channels\/(\d+)\/messages$/.exec(path);
    if (!m) return json(404, { message: "404: Not Found", code: 0 });
    if (state.denySend.has(m[1])) return json(403, { message: "Missing Permissions", code: 50013 });
    if (bot === "alerts-bot" ? m[1] !== LOCKED_CHANNEL_ID : !usableChannelIds().has(m[1])) return json(404, { message: "Unknown Channel", code: 10003 });
    return json(200, { id: "9000000000000000001", channel_id: m[1], content: String(JSON.parse(body || "{}").content || "") });
  }
  if (state.discord === "failed") return { destroy: true };
  if (state.discord === "busy") return json(429, { message: "You are being rate limited.", retry_after: 7, global: false }, { "Retry-After": "7" });
  if (path === "/users/@me") return json(200, { id: "200", username: "hune-ops" });
  if (path === "/users/@me/guilds") {
    // 28.7 rule 14: the pages hold at most `limit` guilds, and `after` is the id of the last guild of the page before.
    if (state.discord === "toolarge") return { status: 200, body: Buffer.alloc(2_200_000, 0x20).toString("latin1") + "[]", headers: {} };
    const all = state.discord === "noserver" ? [] : BOT_GUILDS.map((g) => ({ id: g.id, name: g.name, owner: false }));
    const after = params.get("after");
    const from = after === null ? 0 : all.findIndex((g) => g.id === after) + 1;
    return json(200, all.slice(from, from + Number(params.get("limit") || 200)));
  }
  const g = /^\/guilds\/(\d+)\/(channels|roles|members\/200)$/.exec(path);
  const guild = g && BOT_GUILDS.find((x) => x.id === g[1]);
  if (!guild) return json(404, { message: "Unknown Guild", code: 10004 });
  if (g[2] === "channels") return json(200, discordChannels(guild, state.discord));
  if (g[2] === "roles") return json(200, [{ id: guild.id, permissions: String(VIEW_CHANNEL | SEND_MESSAGES) }]);
  return json(200, { roles: [] });
}

/** The answer of the fake Telegram to one method of the Bot API (28.6). */
function telegramReply(method, body, state) {
  const ok = (result) => json(200, { ok: true, result });
  const refuse = (code, description) => json(code, { ok: false, error_code: code, description });
  let b = {};
  try {
    b = JSON.parse(body || "{}");
  } catch {
    return refuse(400, "Bad Request: invalid JSON");
  }
  if (method === "sendMessage") {
    const to = String(b.chat_id);
    if (state.denySend.has(to) || !postableChatIds().has(to)) return refuse(403, "Forbidden: bot is not a member of the chat");
    return ok({ message_id: 1 });
  }
  if (state.telegram === "failed") return { destroy: true };
  if (method === "getMe") return ok({ id: 7001, is_bot: true, first_name: "Hune ops", username: "hune_ops_bot" });
  if (method === "getUpdates") {
    if (state.telegram === "unavail") return refuse(409, "Conflict: can't use getUpdates method while webhook is active");
    const chats = state.telegram === "nochat" ? [] : BOT_CHATS;
    const now = Math.floor(Date.now() / 1000);
    return ok(chats.map((c, i) => ({ update_id: 500 + i, [c.type === "channel" ? "channel_post" : "message"]: { message_id: 10 + i, date: now - 3600 * (i + 1), chat: telegramChat(c), text: "hello" } })));
  }
  const chats = [...BOT_CHATS, BOT_FOUND];
  if (method === "getChat") {
    const c = chats.find((x) => x.id === String(b.chat_id) || (x.username && `@${x.username}` === String(b.chat_id)));
    return c ? ok(telegramChat(c)) : refuse(400, "Bad Request: chat not found");
  }
  if (method === "getChatMember") {
    const c = chats.find((x) => x.id === String(b.chat_id));
    return c ? ok(telegramMember(c)) : refuse(400, "Bad Request: chat not found");
  }
  return refuse(404, "Not Found");
}

/** Start the two servers. The result has `http`, `https` (their origins), `requests`, `of(name)`, `fail(name, status, body)`, `ok(name)` and `stop()`. */
export async function startFakeChannels() {
  const requests = [];
  const replies = new Map();
  // The scenario of the bots: the mode of the fake Discord (`set`, `noserver`, `nochannel`, `failed`, `toolarge`, `busy`) and of the fake Telegram
  // (`set`, `nochat`, `unavail`, `failed`), and the ids that refuse a send.
  const state = { discord: "set", telegram: "set", denySend: new Set() };
  const handler = (req, res) => {
    const chunks = [];
    req.on("data", (c) => chunks.push(c));
    req.on("end", () => {
      const body = Buffer.concat(chunks).toString("utf8");
      const channel = channelOf(req.url || "", req.headers);
      let json = null;
      try {
        json = JSON.parse(body);
      } catch {
        json = null;
      }
      requests.push({ channel, method: req.method, path: req.url, headers: req.headers, body, json, at: Date.now() });
      let bot = null;
      if (channel === TELEGRAM_BOT) bot = telegramReply((req.url || "").split("/").pop().split("?")[0], body, state);
      else if (req.url.startsWith(`${DISCORD_API}/`)) bot = discordReply(req, channel, body, state);
      if (bot && bot.destroy) {
        req.socket.destroy();
        return;
      }
      if (bot) {
        res.writeHead(bot.status, { "Content-Type": "application/json", "Content-Length": Buffer.byteLength(bot.body), ...bot.headers });
        res.end(bot.body);
        return;
      }
      const reply = channel ? replies.get(channel) || OK[channel] : { status: 404, body: '{"error":{"code":"not_found"}}' };
      res.writeHead(reply.status, { "Content-Type": "application/json", "Content-Length": Buffer.byteLength(reply.body) });
      res.end(reply.body);
    });
  };
  const listen = (server) => new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => resolve(server.address().port));
  });
  const http = createHttp(handler);
  const https = createHttps({ cert: readFileSync(join(TLS, "server.pem")), key: readFileSync(join(TLS, "server.key")) }, handler);
  const httpPort = await listen(http);
  const httpsPort = await listen(https);
  const close = (server) => new Promise((resolve) => {
    server.closeAllConnections?.();
    server.close(() => resolve());
  });
  return {
    http: `http://127.0.0.1:${httpPort}`,
    https: `https://127.0.0.1:${httpsPort}`,
    requests,
    /** The requests of one channel. */
    of: (name) => requests.filter((r) => r.channel === name),
    /** The next requests of the channel get this status. */
    fail(name, status = 500, body = '{"error":{"code":"broken"}}') {
      replies.set(name, { status, body });
    },
    ok(name) {
      replies.delete(name);
    },
    /**
     * The scenario and the log of the bots. `mode("discord" | "telegram", name)` sets the mode, `reset()` goes back to `set` and clears `denySend`.
     * `denySend(id)` makes each send to this destination fail with the answer of a destination that is gone (403 with code 50013 for Discord, 403 for
     * Telegram). `reads(name)` counts the reads of the targets of a bot (`GET /users/@me/guilds`, `getUpdates`) and `sends(name)` lists the messages that
     * the bot got: `{ to, text }`. `settle()` waits until the spacing of the reads of 26.2 (5 s) has passed for each bot, so the next read is accepted.
     */
    bots: {
      mode(kind, name) {
        state[kind] = name;
      },
      reset() {
        state.discord = "set";
        state.telegram = "set";
        state.denySend.clear();
      },
      denySend(id) {
        state.denySend.add(String(id));
      },
      reads(name) {
        return requests.filter((r) => r.channel === name && (/\/users\/@me\/guilds(\?|$)/.test(r.path) || r.path.endsWith("/getUpdates"))).length;
      },
      sends(name) {
        return requests
          .filter((r) => r.channel === name && r.method === "POST" && (r.path.endsWith("/messages") || r.path.endsWith("/sendMessage")))
          .map((r) => ({ to: String(name === TELEGRAM_BOT ? r.json.chat_id : r.path.split("/").slice(-2)[0]), text: r.json.content ?? r.json.text, at: r.at }));
      },
      async settle(ms = 5300) {
        const last = Math.max(0, ...requests.filter((r) => r.channel === TELEGRAM_BOT || DISCORD_BOTS.has(String(r.headers.authorization || "").replace(/^Bot /, ""))).map((r) => r.at));
        const wait = last + ms - Date.now();
        if (wait > 0) await new Promise((resolve) => setTimeout(resolve, wait));
      },
    },
    async stop() {
      await close(http);
      await close(https);
    },
  };
}
