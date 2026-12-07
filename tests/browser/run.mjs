#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser suite of 16.10, against the real server and a real ClickHouse.
// Use: node tests/browser/run.mjs [--only B01,B05] [--keep-going]
//
// The runner starts a ClickHouse container, two servers (a writable instance and a read-only instance, each with one store), a third server behind the strip proxy
// under two prefixes when a case asks for it (lib/prefix.mjs), the alert servers when a case asks for them (lib/alerts.mjs),
// one Chrome, and runs the cases. The servers with a PostgreSQL store share one PostgreSQL container (lib/store_pg.mjs).
// It stops all of them on every path.
import { mkdirSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { sleep } from "./lib/cdp.mjs";
// The browser: Chrome by default (CDP). HUNE_BROWSER=firefox selects the WebDriver BiDi client (lib/bidi.mjs).
const BROWSER = process.env.HUNE_BROWSER || "chrome";
if (BROWSER !== "chrome" && BROWSER !== "firefox") throw new Error(`HUNE_BROWSER must be "chrome" or "firefox", got "${BROWSER}"`);
const { Browser } = await import(BROWSER === "firefox" ? "./lib/bidi.mjs" : "./lib/cdp.mjs");
import { procurauthTools, startAuthzen } from "./lib/authzen.mjs";
import { WORK, ROOT, api, SEED_FROM, SEED_TO, sh, startClickHouse, startServer, DOCKER, seedDocument } from "./lib/env.mjs";
import { startPrefixServer } from "./lib/prefix.mjs";
import { alertPolicy, seedAlerts, startAlertServer } from "./lib/alerts.mjs";
import { startFakeChannels } from "./lib/fake_channels.mjs";
import { startStorePostgres } from "./lib/store_pg.mjs";

const args = process.argv.slice(2);
const only = (() => {
  const i = args.indexOf("--only");
  return i >= 0 ? new Set(args[i + 1].split(",")) : null;
})();

const CASE_TIMEOUT_MS = 120000;

// ---------- cleanup on every path ----------
const cleanups = [];
let cleaned = false;
async function cleanup() {
  if (cleaned) return;
  cleaned = true;
  for (const f of cleanups.reverse()) {
    try {
      await f();
    } catch (e) {
      console.error("cleanup error:", e.message);
    }
  }
}
function cleanupSync() {
  // Last resort at exit: the sync calls only.
  for (const f of syncCleanups) {
    try {
      f();
    } catch {
      // ignore
    }
  }
}
const syncCleanups = [];
process.on("exit", cleanupSync);
for (const sig of ["SIGINT", "SIGTERM", "SIGHUP"]) {
  process.on(sig, async () => {
    console.error(`signal ${sig}: cleanup`);
    await cleanup();
    process.exit(130);
  });
}
process.on("uncaughtException", async (e) => {
  console.error("uncaught:", e);
  await cleanup();
  process.exit(1);
});
process.on("unhandledRejection", async (e) => {
  console.error("unhandled rejection:", e);
  await cleanup();
  process.exit(1);
});

/** A case throws this to report "not run" with a reason. */
class Skip extends Error {}

// ---------- case context ----------
class T {
  constructor(env, browser, def) {
    this.env = env;
    this.browser = browser;
    this.def = def;
    this.server = env.servers[def.server || "main"];
    this.servers = env.servers;
    this.ch = env.ch;
    this.pg = env.pg;
    this.channels = env.channels;
    this.authz = env.authz || null;
    this.api = api(this.server);
    this.contexts = [];
    this.pages = [];
    this.range = `from=${SEED_FROM}&to=${SEED_TO}`;
    this.notes = [];
    this.own = [];
    this.downloads = join(WORK, "downloads", def.id);
    rmSync(this.downloads, { recursive: true, force: true });
  }
  /** A server of the case alone (own volume). It stops at the end of the case. */
  async ownServer(name, opts = {}) {
    const s = await startServer(`own-${this.def.id}-${name}`, this.env.ch, opts);
    this.own.push(s);
    syncCleanups.push(() => s.killNow());
    return s;
  }
  /** A server in mode authzen with fake-pdp, of the case alone. It stops at the end of the case. */
  async authzen(opts = {}) {
    const tools = procurauthTools();
    if (!tools) throw new Skip("fake-pdp and access-token not found: build ProcurAuth and set PROCURAUTH_DIR");
    const a = await startAuthzen(this.env.ch, `own-${this.def.id}-authzen`, tools, opts);
    this.own.push(a);
    syncCleanups.push(() => a.killNow());
    return a;
  }
  /** An alert server of the case alone (lib/alerts.mjs), on a new database of the shared PostgreSQL: the case needs `storePg: true`. */
  async ownAlertServer(name, opts = {}) {
    if (!this.env.pg) throw new Error(`${this.def.id}: an own alert server needs storePg: true`);
    const s = await startAlertServer(this.env.ch, this.env.pg, this.env.channels, { ...opts, name: `own-${this.def.id}-${name}`.toLowerCase() });
    this.own.push(s);
    syncCleanups.push(() => s.killNow());
    return s;
  }
  /** An alert server in mode authzen with fake-pdp, of the case alone. `makePolicy(actionDocument)` gives the policy. */
  async alertAuthzen(makePolicy, opts = {}) {
    if (!this.env.pg) throw new Error(`${this.def.id}: an alert server needs storePg: true`);
    const tools = procurauthTools();
    if (!tools) throw new Skip("fake-pdp and access-token not found: build ProcurAuth and set PROCURAUTH_DIR");
    const start = (name, accessBlock) => startAlertServer(this.env.ch, this.env.pg, this.env.channels, { ...opts, name: name.toLowerCase(), accessBlock });
    const a = await startAuthzen(this.env.ch, `own-${this.def.id}-az`, tools, { start, makePolicy });
    this.own.push(a);
    syncCleanups.push(() => a.killNow());
    return a;
  }
  /** The URL of a path under the root of Hune of the server of the case: its origin, or the origin of the proxy and a prefix. */
  url(path = "") {
    return this.server.url + path;
  }
  /** The URL of a dashboard page with the seed time range. */
  dash(uid, query = "") {
    const q = [this.range, query].filter(Boolean).join("&");
    return this.url(`d/${uid}?${q}`);
  }
  async context() {
    const c = await this.browser.newContext(this.downloads);
    this.contexts.push(c);
    return c;
  }
  /** A new page in a new context (own localStorage). */
  async page(opts = {}) {
    const c = opts.context || (await this.context());
    const p = await c.newPage(opts);
    this.pages.push(p);
    return p;
  }
  /** Open a page, load the URL, wait for the idle state. */
  async open(url, opts = {}) {
    const p = await this.page(opts);
    await p.goto(url);
    await p.idle();
    return p;
  }
  assert(cond, msg) {
    if (!cond) throw new Error(msg);
  }
  eq(actual, expected, msg = "") {
    const a = JSON.stringify(actual);
    const e = JSON.stringify(expected);
    if (a !== e) throw new Error(`${msg} expected ${e}, got ${a}`);
  }
  /** Cases that provoke errors on purpose allow a pattern of the console log. */
  allow(page, re) {
    page.allow.push(re);
  }
  note(text) {
    this.notes.push(text);
  }
  async finish(failed) {
    const problems = [];
    for (const p of this.pages) problems.push(...p.unexpectedProblems());
    if (failed) {
      mkdirSync(join(WORK, "artifacts"), { recursive: true });
      let i = 0;
      for (const p of this.pages) {
        try {
          await p.screenshot(join(WORK, "artifacts", `${this.def.id}-${i}.png`));
          writeFileSync(join(WORK, "artifacts", `${this.def.id}-${i}.console.txt`), p.problems.join("\n") + "\n");
        } catch {
          // page gone
        }
        i++;
      }
    }
    for (const p of this.pages) await p.close();
    for (const c of this.contexts) await c.dispose();
    for (const s of this.own) await s.stop();
    return problems;
  }
}

function withTimeout(promise, ms, what) {
  let timer;
  return Promise.race([
    promise,
    new Promise((_, rej) => {
      timer = setTimeout(() => rej(new Error(`timeout of ${ms} ms in ${what}`)), ms);
    }),
  ]).finally(() => clearTimeout(timer));
}

async function loadCases() {
  const i = args.indexOf("--cases-dir");
  const dir = i >= 0 ? args[i + 1] : join(ROOT, "tests/browser/cases");
  const out = [];
  for (const f of readdirSync(dir).filter((x) => x.endsWith(".mjs")).sort()) {
    const mod = await import(pathToFileURL(join(dir, f)).href);
    for (const c of mod.cases) out.push(c);
  }
  out.sort((a, b) => a.id.localeCompare(b.id));
  return out;
}

async function main() {
  mkdirSync(WORK, { recursive: true });
  // The cases of the alert servers run first, in the order of the files. The alerts of the fixture keep going while the server
  // runs (an escalation step is due 15 minutes and one hour after the first fire), so a late case would read a later state than
  // the case expects (B712, B719, B720, B728, B767). The sort is stable: each other case keeps its place.
  const alertServerNames = new Set(["alerts", "alertsro", "alertsaz"]);
  const usesAlerts = (c) => alertServerNames.has(c.server || "main") || (c.servers || []).some((n) => alertServerNames.has(n));
  const defs = (await loadCases()).filter((c) => !only || only.has(c.id)).sort((a, b) => usesAlerts(b) - usesAlerts(a));
  const env = { servers: {} };

  // (a) ClickHouse
  console.error("starting ClickHouse ...");
  syncCleanups.push(() => sh(DOCKER, ["rm", "-f", "-v", `hune-test-browser-ch-${process.pid}`]));
  env.ch = await startClickHouse();
  cleanups.push(async () => env.ch.stop());

  // (b to d) the servers
  // A case names its server with `server`, and more servers that it reads with `servers` (B700: `alerts` and `alertsaz`).
  const wanted = new Set(defs.flatMap((d) => [d.server || "main", ...(d.servers || [])]));
  wanted.add("main");
  // The shared servers set the threshold of the filters of the list to 0, so the sort and the tag filter show on a volume of two items.
  // B228 starts a server with the default of 6.
  const filters = ["list_filters_min_dashboards = 0"];
  const specs = {
    main: { serverLines: filters },
    readonly: { readOnly: true, serverLines: filters },
  };
  // One PostgreSQL container for the servers with a PostgreSQL store or an alert state database: one database for each server.
  const alertServers = ["alerts", "alertsro"].filter((n) => wanted.has(n));
  const alertAuthz = wanted.has("alertsaz") ? procurauthTools() : null;
  if (wanted.has("alertsaz") && !alertAuthz) console.error("server alertsaz: fake-pdp and access-token not found (PROCURAUTH_DIR): its cases do not run");
  if (wanted.has("prefix") || wanted.has("grafana") || alertServers.length || alertAuthz || defs.some((d) => d.storePg)) {
    console.error("starting PostgreSQL of the stores ...");
    env.pg = await startStorePostgres("store");
    syncCleanups.push(() => env.pg.stop());
    cleanups.push(async () => env.pg.stop());
  }
  // The fake receivers of the channels of the alert servers (lib/fake_channels.mjs).
  if (alertServers.length || alertAuthz || defs.some((d) => d.storePg)) {
    env.channels = await startFakeChannels();
    cleanups.push(async () => env.channels.stop());
  }
  // The alert servers of B700 to B797 (32.16): `alerts` with a PostgreSQL store and the fixture, `alertsro` with a read-only volume and `alerting.postgres`.
  for (const name of alertServers) {
    console.error(`starting server ${name} ...`);
    const s = await startAlertServer(env.ch, env.pg, env.channels, { name, readOnly: name === "alertsro" });
    env.servers[name] = s;
    syncCleanups.push(() => s.killNow());
    cleanups.push(async () => {
      const r = await s.stop();
      env.exits = env.exits || {};
      env.exits[name] = r;
    });
    if (name === "alerts") {
      console.error("seeding the alerts ...");
      await seedAlerts(s, env.ch);
    }
  }
  // The alert server in mode authzen (`alertsaz`): fake-pdp with the subjects of `alertPolicy`, and the fixture made by the subject `author`.
  if (alertAuthz) {
    console.error("starting server alertsaz (mode authzen) ...");
    const start = (name, accessBlock) => startAlertServer(env.ch, env.pg, env.channels, { name, accessBlock });
    const a = await startAuthzen(env.ch, "alertsaz", alertAuthz, { start, makePolicy: alertPolicy });
    env.servers.alertsaz = a.server;
    env.authz = a;
    syncCleanups.push(() => a.killNow());
    cleanups.push(async () => a.stop());
    console.error("seeding the alerts of alertsaz ...");
    await seedAlerts(a.server, env.ch, { headers: a.headers("author") });
  }
  // The server `prefix` (B26, B573, B786): one Hune behind the strip proxy, under `/hune/` (the server `prefix`) and `/grafana/` (the
  // server `grafana`) at the same time (12.6a). It has a PostgreSQL store and the alert module on.
  if (wanted.has("prefix") || wanted.has("grafana")) {
    console.error("starting server prefix behind the strip proxy ...");
    const pfx = await startPrefixServer(env.ch, env.pg, { serverLines: filters });
    env.prefix = pfx;
    env.servers.prefix = pfx.hune;
    env.servers.grafana = pfx.grafana;
    syncCleanups.push(() => pfx.killNow());
    cleanups.push(async () => {
      const r = await pfx.stop();
      env.exits = env.exits || {};
      env.exits.prefix = r;
    });
  }
  for (const [name, opts] of Object.entries(specs)) {
    if (!wanted.has(name)) continue;
    console.error(`starting server ${name} ...`);
    const s = await startServer(name, env.ch, opts);
    env.servers[name] = s;
    syncCleanups.push(() => s.killNow());
    cleanups.push(async () => {
      const r = await s.stop();
      if (r && !(r.code === 0 || r.sig === "SIGTERM")) console.error(`server ${name} exit: ${JSON.stringify(r)}`);
      env.exits = env.exits || {};
      env.exits[name] = r;
    });
  }

  // Chrome
  const browser = await Browser.launch({ profileDir: join(WORK, "profile-1") });
  syncCleanups.push(() => browser.kill());
  cleanups.push(async () => browser.close());

  // (e) cases
  const results = [];
  for (const def of defs) {
    if (def.skip) {
      console.log(`skip ${def.id} ${def.name}: ${def.skip}`);
      results.push({ id: def.id, ok: true, skipped: true, ms: 0 });
      continue;
    }
    const missing = [def.server || "main", ...(def.servers || [])].filter((n) => !env.servers[n]);
    if (missing.length) {
      console.log(`skip ${def.id} ${def.name}: the server ${missing.join(", ")} did not start (see above)`);
      results.push({ id: def.id, ok: true, skipped: true, ms: 0 });
      continue;
    }
    const t = new T(env, browser, def);
    let reason = null;
    let skipReason = null;
    const t0 = Date.now();
    try {
      await withTimeout(def.run(t), def.timeout || CASE_TIMEOUT_MS, def.id);
    } catch (e) {
      if (e instanceof Skip) skipReason = e.message;
      else reason = (e && e.message) || String(e);
    }
    let problems = [];
    try {
      problems = await t.finish(!!reason);
    } catch (e) {
      problems = [`finish: ${e.message}`];
    }
    if (skipReason) {
      console.log(`skip ${def.id} ${def.name}: ${skipReason}`);
      results.push({ id: def.id, ok: true, skipped: true, ms: 0 });
      continue;
    }
    if (!reason && problems.length) reason = "page problems: " + problems.slice(0, 4).join(" | ");
    if (reason && problems.length && !reason.startsWith("page problems")) reason += " [console: " + problems.slice(0, 2).join(" | ") + "]";
    const status = reason ? "not ok" : "ok";
    console.log(reason ? `not ok ${def.id} ${def.name}: ${reason}` : `ok ${def.id} ${def.name}`);
    for (const n of t.notes) console.log(`# ${def.id}: ${n}`);
    results.push({ id: def.id, ok: !reason, ms: Date.now() - t0 });
    void status;
  }

  const bad = results.filter((r) => !r.ok);
  const skipped = results.filter((r) => r.skipped).length;
  console.log(`# ${results.length - bad.length - skipped} of ${results.length} cases ok, ${skipped} not run${bad.length ? "; failed: " + bad.map((r) => r.id).join(", ") : ""}`);
  await cleanup();
  // Server exit: SIGTERM must stop it with code 0 (14).
  for (const [name, r] of Object.entries(env.exits || {})) {
    if (r && r.code !== 0) console.log(`# server ${name} stopped with ${JSON.stringify(r)}`);
  }
  process.exit(bad.length ? 1 : 0);
}

main().catch(async (e) => {
  console.error("runner error:", e.message);
  await cleanup();
  process.exit(1);
});

export { sleep, seedDocument };
