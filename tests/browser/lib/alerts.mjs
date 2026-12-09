// SPDX-License-Identifier: MIT OR Apache-2.0
// The servers of the alert cases B700 to B794 (32.16): the real `hune` with the alert module on, the shared PostgreSQL 18 of lib/store_pg.mjs, the
// runner ClickHouse as the source of the alert queries, and the fake receivers of lib/fake_channels.mjs.
//
// One instance has one store (0.10.0).
// - `alerts`: a writable PostgreSQL store (database `hune_alerts`). `storage.postgres.seed_path` is the seed volume, so the store holds the dashboards
//   of the volume and the folder `reports` with its two alerts (the files of tests/fixtures/alerts/browser/reports/), made at the start. The 14 alerts
//   of lib/alert_fixture.mjs are made through the API after the start.
// - `alertsro`: a second instance. Its store is the same volume, read-only (`storage.read_only = true`), with `alerting.postgres` on a second
//   database for the state (26.1a). The two alerts of `reports` are files that Hune never writes. The cases of the read-only alerts use it.
// A case can start a server of its own with `startAlertServer` (a new database in the same container).
import { cpSync, mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { ROOT, startServer } from "./env.mjs";
import { ALERTS, FOLDERS, METRIC_DDL, METRIC_TABLE, START_VALUES, metricSql } from "./alert_fixture.mjs";
import { FAKE_CA, LOCKED_CHANNEL_ID, SECRETS } from "./fake_channels.mjs";
import { pgConnectionLines } from "./store_pg.mjs";

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** The keys of the block `alerting` of the alert servers. The runs are fast: `min_interval` 5 s and a grouping window of 1 s. */
export const ALERTING = {
  min_interval: "5s",
  max_evaluation_time: "5s",
  quick_silence: "1h",
  max_silence: "168h",
  incident_retention: "2160h",
};

/**
 * The block `alerting`, with `alerting.postgres` when `statePg` is given, and the channel blocks (28.4 to 28.7, 29.5 to 29.11): the four fixed channels,
 * the bots `ops-bot` (Discord) and `ops-chat` (Telegram) with no lock, the bot `dev-bot` whose token the fake Discord refuses, and the bot `alerts-bot`
 * with a `channel_id`, which is a fixed channel. Each bot token is a file (`bot_token_file`).
 */
export function alertingText({ publicUrl, channels, dir, statePg = null, bots = true }) {
  const secret = (name, value) => {
    const path = join(dir, name);
    writeFileSync(path, value + "\n", { mode: 0o600 });
    return JSON.stringify(path);
  };
  const lines = [
    "alerting {",
    "  enabled                    = true",
    `  min_interval               = "${ALERTING.min_interval}"`,
    `  max_evaluation_time        = "${ALERTING.max_evaluation_time}"`,
    "  max_concurrent_evaluations = 8",
    "  max_series                 = 1000",
    "  max_cells                  = 1000000",
    `  max_silence                = "${ALERTING.max_silence}"`,
    `  quick_silence              = "${ALERTING.quick_silence}"`,
    '  value_retention            = "720h"',
    `  incident_retention         = "${ALERTING.incident_retention}"`,
    '  transition_retention       = "720h"',
    '  repeat_interval            = "4h"',
    '  group_window               = "1s"',
    "  max_series_listed          = 20",
    `  public_url                 = ${JSON.stringify(publicUrl)}`,
    `  ca_file                    = ${JSON.stringify(FAKE_CA)}`,
  ];
  if (statePg) {
    const c = pgConnectionLines(statePg.pg, statePg.database, { indent: "    ", store: false });
    lines.push("", "  postgres {", ...c.lines, "", ...c.owner, "  }");
  }
  lines.push("}", "");
  lines.push(
    'channel "ops-telegram" {',
    '  type           = "telegram"',
    '  label          = "Ops Telegram"',
    '  timeout        = "5s"',
    `  base_url       = ${JSON.stringify(channels.https)}`,
    `  bot_token_file = ${secret("telegram-token", SECRETS.telegramToken)}`,
    `  chat_id        = ${JSON.stringify(SECRETS.chatId)}`,
    "}",
    "",
    'channel "portal-oncall" {',
    '  type         = "portal"',
    '  label        = "Portal on-call"',
    '  timeout      = "5s"',
    `  base_url     = ${JSON.stringify(channels.http)}`,
    `  api_key_file = ${secret("portal-key", SECRETS.portalKey)}`,
    `  group        = ${JSON.stringify(SECRETS.group)}`,
    "}",
    "",
    'channel "billing-webhook" {',
    '  type              = "webhook"',
    '  label             = "Billing webhook"',
    '  timeout           = "5s"',
    `  url               = ${JSON.stringify(channels.http + "/hooks/billing")}`,
    '  header_name       = "X-Api-Key"',
    `  header_value_file = ${secret("webhook-header", SECRETS.webhookHeader)}`,
    "}",
    "",
    'channel "team-discord" {',
    '  type             = "discord"',
    '  label            = "Team <b>Discord</b>"',
    '  timeout          = "5s"',
    `  webhook_url_file = ${secret("discord-url", channels.https + SECRETS.discordPath)}`,
    "}",
  );
  if (!bots) return lines.join("\n") + "\n";
  const discordBot = (name, label, token, lock = null) => [
    "",
    `channel "${name}" {`,
    '  type           = "discord"',
    `  label          = ${JSON.stringify(label)}`,
    '  timeout        = "5s"',
    `  base_url       = ${JSON.stringify(channels.https + "/api/v10")}`,
    `  bot_token_file = ${secret(`${name}-token`, token)}`,
    ...(lock ? [`  channel_id     = ${JSON.stringify(lock)}`] : []),
    "}",
  ];
  lines.push(
    ...discordBot("ops-bot", "Ops bot", SECRETS.discordBot),
    ...discordBot("dev-bot", "Dev bot", SECRETS.discordDevBot),
    ...discordBot("alerts-bot", "Alerts bot", SECRETS.discordLockedBot, LOCKED_CHANNEL_ID),
    "",
    'channel "ops-chat" {',
    '  type           = "telegram"',
    '  label          = "Ops Telegram"',
    '  timeout        = "5s"',
    `  base_url       = ${JSON.stringify(channels.https)}`,
    `  bot_token_file = ${secret("ops-chat-token", SECRETS.telegramBot)}`,
    "}",
  );
  return lines.join("\n") + "\n";
}

/**
 * The block `storage`: the writable PostgreSQL store with the seed volume (`seed_path`), or a read-only volume. The key `history_keep` is not
 * in the block when `server.history = false` (C16).
 */
function storageText(pg, database, readOnly, history = true) {
  return (volume) => {
    if (readOnly) return ["storage {", "  read_only = true", "", "  volume {", `    path            = ${JSON.stringify(volume)}`, '    rescan_interval = "1s"', "  }", "}"].join("\n");
    const c = pgConnectionLines(pg, database);
    const keep = history ? ["    history_keep        = 100"] : [];
    return ["storage {", "  read_only = false", "", "  postgres {", ...c.lines, ...keep, `    seed_path           = ${JSON.stringify(volume)}`, "", ...c.owner, "  }", "}"].join("\n");
  };
}

/** Copy the folder `reports` of the fixture into the seed volume (the seed of the store `alerts`, the volume of the instance `alertsro`). */
export function addVolumeAlerts(volume) {
  const to = join(volume, "reports");
  mkdirSync(to, { recursive: true });
  cpSync(join(ROOT, "tests/fixtures/alerts/browser/reports"), to, { recursive: true });
}

/**
 * Start one alert server. `opts`: `name`, `readOnly` (the read-only instance of B794: a volume), `accessBlock`, `history`, `serverLines`, `volumeAlerts` (false: no
 * folder `reports`), `bots` (false: no bot and no locked bot, the four fixed channels only), `prepare(volume)`, `startFn` (another start function with the signature of `startServer`). The result is the server of
 * env.mjs with `database`.
 */
export async function startAlertServer(ch, pg, channels, opts = {}) {
  const name = opts.name || "alerts";
  const database = pg.createDatabase(`hune_${name.replace(/[^a-z0-9]/g, "_")}`);
  const dir = join(ROOT, "target/browser", `${name}-alerting`);
  mkdirSync(dir, { recursive: true });
  const readOnly = Boolean(opts.readOnly);
  const statePg = readOnly ? { pg, database } : null;
  const serverOpts = {
    serverLines: opts.serverLines || ["list_filters_min_dashboards = 0"],
    readOnly,
    history: readOnly ? true : opts.history ?? true,
    storageBlock: storageText(pg, database, readOnly, opts.history ?? true),
    alertingBlock: alertingText({ publicUrl: opts.publicUrl || "http://hune.test", channels, dir, statePg, bots: opts.bots !== false }),
    prepare: (volume) => {
      if (opts.volumeAlerts !== false) addVolumeAlerts(volume);
      if (opts.prepare) opts.prepare(volume);
    },
    accessBlock: opts.accessBlock ?? null,
  };
  const server = await (opts.startFn || startServer)(name, ch, serverOpts);
  server.database = database;
  return server;
}

/**
 * The JSON API of the alert routes (section 30) for the setup and the checks of the cases. `headers` adds headers to each call (an identity token):
 * an object, or a function that gives a new object at each call (a token has a short life).
 */
export function alertApi(server, headers = {}) {
  const base = server.url;
  async function call(method, path, { body, headers: more = {} } = {}) {
    const h = { ...(typeof headers === "function" ? headers() : headers), ...more };
    let payload;
    if (body !== undefined) {
      h["Content-Type"] = "application/json";
      payload = typeof body === "string" ? body : JSON.stringify(body);
    }
    const res = await fetch(base + path, { method, headers: h, body: payload });
    const text = await res.text();
    let json = null;
    try {
      json = JSON.parse(text);
    } catch {
      json = null;
    }
    return { status: res.status, headers: res.headers, text, json, etag: (res.headers.get("etag") || "").replaceAll('"', "") };
  }
  const key = () => ({ "Idempotency-Key": crypto.randomUUID() });
  const ifMatch = (etag) => ({ "If-Match": `"${etag}"` });
  const api = {
    call,
    list: () => call("GET", "api/alerts?limit=500"),
    get: (uid) => call("GET", `api/alerts/${uid}`),
    create: (folder, document, message = "") => call("POST", "api/alerts", { body: { folder, message, document }, headers: key() }),
    save: (uid, etag, document, message = "") => call("PUT", `api/alerts/${uid}`, { body: { message, document }, headers: { ...key(), ...ifMatch(etag) } }),
    del: (uid, etag) => call("DELETE", `api/alerts/${uid}`, { headers: { ...key(), ...ifMatch(etag) } }),
    move: (uid, etag, folder) => call("POST", `api/alerts/${uid}/move`, { body: { folder, message: "" }, headers: { ...key(), ...ifMatch(etag) } }),
    control: (uid, etag, enabled) => call("POST", `api/alerts/${uid}/control`, { body: { enabled, message: "" }, headers: { ...key(), ...ifMatch(etag) } }),
    history: (uid) => call("GET", `api/alerts/${uid}/history?limit=50`),
    silence: (body) => call("POST", "api/silences", { body }),
    silences: (q = "") => call("GET", `api/silences${q}`),
    cancelSilence: (id) => call("DELETE", `api/silences/${id}`),
    incidents: (q) => call("GET", `api/incidents${q}`),
    incident: (id) => call("GET", `api/incidents/${id}`),
    channels: () => call("GET", "api/channels"),
    createFolder: (id, title) => call("POST", "api/folders", { body: { id, title } }),
    /** The list item of one alert, or null. */
    async item(uid) {
      const r = await api.list();
      if (r.status !== 200) throw new Error(`GET api/alerts: ${r.status} ${r.text.slice(0, 200)}`);
      return r.json.items.find((i) => i.uid === uid) || null;
    },
    /** Wait until `pred(item)` holds for the list item of `uid`. */
    async waitItem(uid, pred, { timeout = 60000, what = uid } = {}) {
      const end = Date.now() + timeout;
      let last = null;
      for (;;) {
        last = await api.item(uid).catch(() => null);
        if (last && pred(last)) return last;
        if (Date.now() > end) throw new Error(`timeout waiting for ${what}: ${JSON.stringify(last && last.status).slice(0, 600)}`);
        await sleep(500);
      }
    },
  };
  return api;
}

/** Insert values into the table of the metrics: `[[metric, host, value], ...]`. */
export async function setValues(ch, rows) {
  if (!rows.length) return;
  const values = rows.map(([m, h, v]) => `(${sqlText(m)}, ${sqlText(h)}, ${Number(v)})`).join(", ");
  await ch.query(`INSERT INTO ${METRIC_TABLE} (name, host, value) VALUES ${values}`);
}

const sqlText = (s) => `'${String(s).replaceAll("\\", "\\\\").replaceAll("'", "\\'")}'`;

/** Make the table of the metrics with its first values. It runs one time for each ClickHouse. */
export async function prepareMetrics(ch) {
  if (ch.alertMetrics) return;
  await ch.query(METRIC_DDL);
  await setValues(ch, START_VALUES);
  ch.alertMetrics = true;
}

/**
 * Seed a writable alert server: the folders and the alerts of the fixture, then wait for the states of the fixture. `headers` gives an identity
 * token in the mode authzen. The harness then lowers `tput` (Back to normal) and silences `ingest-lag`.
 */
export async function seedAlerts(server, ch, { headers = {}, wait = true } = {}) {
  await prepareMetrics(ch);
  const a = alertApi(server, headers);
  for (const [id, title] of FOLDERS) {
    const r = await a.createFolder(id, title);
    if (r.status !== 201) throw new Error(`folder ${id}: ${r.status} ${r.text.slice(0, 300)}`);
  }
  // The values of ingest-recover and db-keep change during the seed: each server reads its own metrics, so a second seed leaves the first
  // server as it is.
  const own = (metric) => `${metric}_${server.database || "main"}`;
  const tput = own("tput");
  const keep = own("keep");
  await setValues(ch, [[tput, "i1", 500], [keep, "r1", 5]]);
  const OWN = { "ingest-recover": "tput", "db-keep": "keep" };
  for (const [folder, fixed] of ALERTS) {
    const m = OWN[fixed.uid];
    const doc = m ? { ...fixed, queries: [{ ...fixed.queries[0], sql: [fixed.queries[0].sql[0].replace(`name = '${m}'`, `name = '${own(m)}'`)] }] } : fixed;
    const r = await a.create(folder, doc);
    if (r.status !== 201) throw new Error(`create ${doc.uid}: ${r.status} ${r.text.slice(0, 600)}`);
  }
  if (!wait) return a;
  const st = (i) => i.status && i.status.state;
  await a.waitItem("api-latency", (i) => st(i) === "firing" && i.status.series_in_breach === 3, { timeout: 90000, what: "api-latency firing" });
  await a.waitItem("db-lag", (i) => st(i) === "error", { timeout: 60000, what: "db-lag error" });
  await a.waitItem("ingest-lag", (i) => st(i) === "firing", { what: "ingest-lag firing" });
  await a.waitItem("ingest-recover", (i) => st(i) === "firing", { what: "ingest-recover firing" });
  await a.waitItem("db-disk", (i) => st(i) === "firing", { what: "db-disk firing" });
  await a.waitItem("db-hostile", (i) => st(i) === "firing", { what: "db-hostile firing" });
  await a.waitItem("ingest-batch", (i) => st(i) === "firing", { what: "ingest-batch firing" });
  await a.waitItem("api-burst", (i) => i.status && i.status.fire_in_ms !== null, { what: "api-burst in breach" });
  // Back to normal: the value drops under the level, and the incident stays open for `keep_firing_for`.
  await setValues(ch, [[tput, "i1", 10]]);
  await a.waitItem("ingest-recover", (i) => i.status && i.status.clear_in_ms !== null, { what: "ingest-recover clearing" });
  // keep_state: one decided run, then each run fails.
  await a.waitItem("db-keep", (i) => i.status && i.status.last_run && i.status.last_run.class === "decided", { what: "db-keep decided" });
  await setValues(ch, [[keep, "r1", -1]]);
  await a.waitItem("db-keep", (i) => i.status && i.status.last_run && i.status.last_run.class === "error", { what: "db-keep failing" });
  // A uid silence of two hours on ingest-lag.
  const now = Date.now();
  const s = await a.silence({ uid: "ingest-lag", start_ms: now, end_ms: now + 7200000, note: "Planned maintenance of the consumers" });
  if (s.status !== 201) throw new Error(`silence: ${s.status} ${s.text.slice(0, 300)}`);
  // The first step of api-latency is sent.
  await a.waitItem("api-latency", (i) => i.status.incidents[0] && i.status.incidents[0].escalation.steps[0].state === "sent", { what: "api-latency step 1 sent" });
  return a;
}

/** The grants of one subject: `{ action: [resource paths below the service] }` (lib/authzen.mjs). */
function grants(service, spec) {
  const out = [];
  for (const [action, paths] of Object.entries(spec)) for (const p of paths) out.push({ action, resource: p ? `service:${service}/${p}` : `service:${service}` });
  return out;
}

/**
 * The policy of the server `alertsaz` (27.2 to 27.15a). The service id is `actionDocument`'s audience of lib/authzen.mjs.
 * - author: each action on the service, with `alert.channel.write` (the pickers of the bots, 27.12).
 * - viewer: `alert.read` and `dashboard.read` only (B735, B767, B774).
 * - limited: `alert.read` on the service; `alert.write` and `alert.control` on the four folders of the fixture (not `reports`); `dashboard.write` on `api`
 *   only (B713); `source.query` on `prod` only (B754); `channel.notify` on `ops-telegram`, `portal-oncall`, `team-discord` and the bot `ops-bot` (B720, B773, B802); no `alert.channel.write`, so `ops-bot` is not writable for it.
 * - apionly: `alert.read` on the folder `api` only: the alerts of the other folders are hidden, and `#new` gives the list (B700).
 * - nobody: no grant (B711).
 */
export function alertPolicy(actionDocument) {
  const service = "hune-browser";
  const folders = FOLDERS.map(([id]) => `folder:${id}`);
  return {
    services: [{ id: service, document: actionDocument }],
    subjects: [
      { id: "author", grants: grants(service, { "dashboard.read": [""], "dashboard.write": [""], "source.query": [""], "alert.read": [""], "alert.write": [""], "alert.control": [""], "channel.notify": [""], "alert.channel.write": [""] }) },
      { id: "viewer", grants: grants(service, { "dashboard.read": [""], "alert.read": [""] }) },
      {
        id: "limited",
        grants: grants(service, {
          "dashboard.read": [""], "dashboard.write": ["folder:api"], "source.query": ["source:prod"], "alert.read": [""], "alert.write": folders, "alert.control": folders,
          "channel.notify": ["channel:ops-telegram", "channel:portal-oncall", "channel:team-discord", "channel:ops-bot"],
        }),
      },
      { id: "apionly", grants: grants(service, { "alert.read": ["folder:api"] }) },
      { id: "nobody", grants: [] },
    ],
  };
}
