// SPDX-License-Identifier: MIT OR Apache-2.0
// The PostgreSQL 18 of the stores and of the alert state (12.6a, 26.1a, 32.16): one disposable container for the whole run, with the two roles of
// 5.25. Each server of the suite that needs a database gets its own database in this container (`createDatabase`), so the runner starts one
// PostgreSQL container at most. The passwords are random and live under target/browser/ only. The data is synthetic.
import { chmodSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { randomBytes } from "node:crypto";
import { join } from "node:path";
import { DOCKER, PG_IMAGE, WORK, freePort, pgContainerName, sh } from "./env.mjs";

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/**
 * Start the container: an empty cluster with the owner role `hune_owner` and the application role `hune_app` (5.25). The result has `port`,
 * `files` (the paths of the user and password files of the two roles), `createDatabase(name)`, `psql(sql, database)`, `pause()`, `unpause()`
 * and `stop()`.
 */
export async function startStorePostgres(tag) {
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
  const psql = (sql, database = "postgres") => sh(DOCKER, ["exec", name, "psql", "-h", "127.0.0.1", "-U", "postgres", "-d", database, "-v", "ON_ERROR_STOP=1", "-tAc", sql]);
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
  for (const sql of [`CREATE ROLE hune_owner LOGIN PASSWORD '${owner}'`, `CREATE ROLE hune_app LOGIN PASSWORD '${app}'`]) {
    const q = psql(sql);
    if (q.status !== 0) {
      stop();
      throw new Error(`psql ${sql.split(" ").slice(0, 3).join(" ")}: ${q.stderr.slice(0, 300)}`);
    }
  }
  const databases = new Set();
  return {
    name,
    port,
    files: { appUser: secret("app-user", "hune_app"), appPassword: secret("app-password", app), ownerUser: secret("owner-user", "hune_owner"), ownerPassword: secret("owner-password", owner) },
    /** An empty database of the owner role. A name is used once in a run. */
    createDatabase(db) {
      if (!/^[a-z][a-z0-9_]{0,40}$/.test(db)) throw new Error(`createDatabase: bad name ${db}`);
      if (databases.has(db)) throw new Error(`createDatabase: ${db} is already in use in this run`);
      databases.add(db);
      const q = psql(`CREATE DATABASE ${db} OWNER hune_owner`);
      if (q.status !== 0) throw new Error(`CREATE DATABASE ${db}: ${q.stderr.slice(0, 300)}`);
      return db;
    },
    /** Run one SQL text as the superuser in a database, and give the output. */
    query(sql, database) {
      const q = psql(sql, database);
      if (q.status !== 0) throw new Error(`psql: ${(q.stderr || "").slice(0, 400)}`);
      return q.stdout.trim();
    },
    /** Stop the processes of the container (PostgreSQL does not answer), and let them go on. */
    pause: () => sh(DOCKER, ["pause", name]),
    unpause: () => sh(DOCKER, ["unpause", name]),
    stop,
  };
}

/** The connection keys of a database of the container (13.10, 29.4a), with the files of the two roles, for a block `storage.postgres` or `alerting.postgres`. */
export function pgConnectionLines(pg, database, { indent = "    ", store = true } = {}) {
  const lines = [
    'host                = "127.0.0.1"',
    `port                = ${pg.port}`,
    `database            = ${JSON.stringify(database)}`,
    `user_file           = ${JSON.stringify(pg.files.appUser)}`,
    `password_file       = ${JSON.stringify(pg.files.appPassword)}`,
    'tls_mode            = "disable"',
    "max_connections     = 4",
    'connect_timeout     = "5s"',
    'statement_timeout   = "10s"',
    ...(store ? ['poll_interval       = "1s"'] : []),
    'schema_lock_timeout = "60s"',
  ];
  const owner = [
    "owner {",
    '  host              = "127.0.0.1"',
    `  port              = ${pg.port}`,
    `  user_file         = ${JSON.stringify(pg.files.ownerUser)}`,
    `  password_file     = ${JSON.stringify(pg.files.ownerPassword)}`,
    '  statement_timeout = "120s"',
    "}",
  ];
  return { lines: lines.map((l) => indent + l), owner: owner.map((l) => indent + l) };
}
