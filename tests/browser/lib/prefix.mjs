// SPDX-License-Identifier: MIT OR Apache-2.0
// The server `prefix` of B26, B573 and B786 (12.6a): one Hune behind the strip proxy, under `/hune/` and `/grafana/` at
// the same time. Hune has no key for a prefix (6.1). The alert module is on, so its primary store is PostgreSQL (C90):
// a disposable PostgreSQL 18 with the two roles of 5.25. The seed volume stays as a read-only store. The data is synthetic.
import { chmodSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { randomBytes } from "node:crypto";
import { join } from "node:path";
import { DOCKER, PG_IMAGE, WORK, freePort, pgContainerName, sh, startServer } from "./env.mjs";
import { startStripProxy } from "./strip_proxy.mjs";

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** The prefixes of the proxy. */
export const PREFIXES = ["/hune/", "/grafana/"];

/** A disposable PostgreSQL 18 with an empty database `hune` of the owner role, and the application role (5.25). */
async function startStorePostgres(tag) {
  const port = await freePort();
  const name = pgContainerName(tag);
  process.on("exit", () => sh(DOCKER, ["rm", "-f", "-v", name]));
  const dir = join(WORK, `pg-${tag}`);
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  const secret = (file, value) => {
    const path = join(dir, file);
    writeFileSync(path, value + "\n", { mode: 0o600 });
    chmodSync(path, 0o600);
    return path;
  };
  const pw = () => randomBytes(16).toString("hex");
  const admin = pw();
  const owner = pw();
  const app = pw();
  const envFile = secret("env", `POSTGRES_PASSWORD=${admin}`);
  sh(DOCKER, ["rm", "-f", "-v", name]);
  const r = sh(DOCKER, ["run", "-d", "--name", name, "-p", `127.0.0.1:${port}:5432`, "--env-file", envFile, "--tmpfs", "/var/lib/postgresql:size=1g", PG_IMAGE, "-c", "fsync=off", "-c", "full_page_writes=off"]);
  if (r.status !== 0) throw new Error("docker run (postgres) failed: " + r.stderr);
  const stop = () => sh(DOCKER, ["rm", "-f", "-v", name]);
  const psql = (sql) => sh(DOCKER, ["exec", name, "psql", "-h", "127.0.0.1", "-U", "postgres", "-d", "postgres", "-v", "ON_ERROR_STOP=1", "-tAc", sql]);
  let ready = false;
  for (let i = 0; i < 180 && !ready; i++) {
    ready = psql("SELECT 1").status === 0;
    if (!ready) await sleep(1000);
  }
  if (!ready) {
    const logs = sh(DOCKER, ["logs", name]).stderr.slice(-1500);
    stop();
    throw new Error("PostgreSQL did not become ready\n" + logs);
  }
  for (const sql of [`CREATE ROLE hune_owner LOGIN PASSWORD '${owner}'`, `CREATE ROLE hune_app LOGIN PASSWORD '${app}'`, "CREATE DATABASE hune OWNER hune_owner"]) {
    const q = psql(sql);
    if (q.status !== 0) {
      stop();
      throw new Error(`psql ${sql.split(" ").slice(0, 3).join(" ")}: ${q.stderr.slice(0, 300)}`);
    }
  }
  return {
    name,
    port,
    files: { appUser: secret("app-user", "hune_app"), appPassword: secret("app-password", app), ownerUser: secret("owner-user", "hune_owner"), ownerPassword: secret("owner-password", owner) },
    stop,
  };
}

/** The block `storage`: the PostgreSQL primary store, and the seed volume as a read-only store with a title. */
function storageBlock(pg) {
  return (volume) =>
    [
      "storage {",
      "  postgres {",
      '    host                = "127.0.0.1"',
      `    port                = ${pg.port}`,
      '    database            = "hune"',
      `    user_file           = ${JSON.stringify(pg.files.appUser)}`,
      `    password_file       = ${JSON.stringify(pg.files.appPassword)}`,
      '    sslmode             = "disable"',
      "    max_connections     = 4",
      '    connect_timeout     = "5s"',
      '    statement_timeout   = "10s"',
      '    poll_interval       = "1s"',
      '    schema_lock_timeout = "60s"',
      "    primary             = true",
      "    history_keep        = 100",
      "",
      "    owner {",
      '      host              = "127.0.0.1"',
      `      port              = ${pg.port}`,
      `      user_file         = ${JSON.stringify(pg.files.ownerUser)}`,
      `      password_file     = ${JSON.stringify(pg.files.ownerPassword)}`,
      '      statement_timeout = "120s"',
      "    }",
      "  }",
      "",
      '  volume "main" {',
      '    title           = "Transit"',
      `    path            = ${JSON.stringify(volume)}`,
      '    rescan_interval = "1s"',
      "  }",
      "}",
    ].join("\n");
}

/** The block `alerting`: the module on, with the values of the reference. `alerting.public_url` is the one absolute URL (6.1, 29.4). */
function alertingBlock(publicUrl) {
  return [
    "alerting {",
    "  enabled                    = true",
    '  min_interval               = "30s"',
    '  max_evaluation_time        = "30s"',
    "  max_concurrent_evaluations = 8",
    "  max_series                 = 1000",
    "  max_cells                  = 1000000",
    '  max_silence                = "168h"',
    '  quick_silence              = "1h"',
    '  value_retention            = "720h"',
    '  incident_retention         = "2160h"',
    '  transition_retention       = "720h"',
    '  repeat_interval            = "4h"',
    '  group_window               = "30s"',
    "  max_series_listed          = 20",
    `  public_url                 = ${JSON.stringify(publicUrl)}`,
    "}",
  ].join("\n");
}

/**
 * A view of a server under one prefix of the proxy: the same server with the origin of the proxy. `url` is the root of Hune
 * under the prefix, and `direct` is the server itself.
 */
export function behind(server, proxy, prefix) {
  return Object.create(server, {
    origin: { value: proxy.origin },
    url: { value: proxy.origin + prefix },
    prefix: { value: prefix },
    proxy: { value: proxy },
    direct: { value: server },
  });
}

/**
 * Start the server `prefix`: PostgreSQL, Hune and the proxy. The result has the views `hune` and `grafana`, and `stop()`.
 * The proxy listens before Hune starts, so `alerting.public_url` names its origin.
 */
export async function startPrefixServer(ch, opts = {}) {
  const pg = await startStorePostgres("prefix");
  let server = null;
  let proxy = null;
  try {
    // The port of the proxy is known before the start of Hune: the proxy starts first with a placeholder target.
    const target = { origin: null };
    proxy = await startStripProxy(() => target.origin, PREFIXES);
    server = await startServer("prefix", ch, { ...opts, storageBlock: storageBlock(pg), alertingBlock: alertingBlock(proxy.origin + "/hune") });
    target.origin = server.origin;
  } catch (e) {
    if (server) server.killNow();
    if (proxy) await proxy.close();
    pg.stop();
    throw e;
  }
  return {
    server,
    proxy,
    pg,
    hune: behind(server, proxy, "/hune/"),
    grafana: behind(server, proxy, "/grafana/"),
    killNow() {
      server.killNow();
      pg.stop();
    },
    async stop() {
      const r = await server.stop();
      await proxy.close();
      pg.stop();
      return r;
    },
  };
}
