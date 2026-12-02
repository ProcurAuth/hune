// SPDX-License-Identifier: MIT OR Apache-2.0
// The fake receivers of the channels of the alert cases (28.4 to 28.7, 32.16): one HTTP server for the types `portal` and `webhook` (the test
// channels have `plain_http = true`), and one HTTPS server for `telegram` and `discord`, with the synthetic certificate of
// `crates/hune-source/tests/fixtures/tls/` (the names `clickhouse-test` and `127.0.0.1`; `alerting.ca_file` names its CA). Each server keeps the
// requests that it gets. A case sets the answer of a channel with `fail(name, status)` and `ok(name)`. A test tool: it is not shipped.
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
};

/** The channel of a request: by its path. */
function channelOf(path) {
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

/** Start the two servers. The result has `http`, `https` (their origins), `requests`, `of(name)`, `fail(name, status, body)`, `ok(name)` and `stop()`. */
export async function startFakeChannels() {
  const requests = [];
  const replies = new Map();
  const handler = (req, res) => {
    const chunks = [];
    req.on("data", (c) => chunks.push(c));
    req.on("end", () => {
      const body = Buffer.concat(chunks).toString("utf8");
      const channel = channelOf(req.url || "");
      let json = null;
      try {
        json = JSON.parse(body);
      } catch {
        json = null;
      }
      requests.push({ channel, method: req.method, path: req.url, headers: req.headers, body, json, at: Date.now() });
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
    async stop() {
      await close(http);
      await close(https);
    },
  };
}
