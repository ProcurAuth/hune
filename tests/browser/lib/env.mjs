// SPDX-License-Identifier: MIT OR Apache-2.0
// Test environment of the browser suite (16.10): ClickHouse container, volume, configuration, server.
// Every resource that this file starts has a stop function, and the runner calls it on every path.
import { spawn, spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { chmodSync, cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

export const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../../..");
export const WORK = join(ROOT, "target/browser");
export const DOCKER = process.env.DOCKER || "docker";
export const BINARY = join(ROOT, "target/debug/hune");
export const IMAGE = "clickhouse/clickhouse-server:26.8.34.13";

export const CH_ADMIN_USER = "hune_admin";
export const CH_ADMIN_PASSWORD = "hune-test-admin-password";
export const CH_USER = "hune";
export const CH_PASSWORD = "hune-test-password";

/** Seed range of the fixture table: 30 rows from 1794211200 s, step 20 s. */
export const SEED_FROM = 1794211200000;
export const SEED_TO = 1794212400000;

export function freePort() {
  return new Promise((res, rej) => {
    const s = createServer();
    s.once("error", rej);
    s.listen(0, "127.0.0.1", () => {
      const { port } = s.address();
      s.close(() => res(port));
    });
  });
}

export function sh(cmd, args, opts = {}) {
  return spawnSync(cmd, args, { encoding: "utf8", ...opts });
}

/** Start the ClickHouse container the way `tests/ci/source.sh` does (no TLS). */
export async function startClickHouse() {
  const port = await freePort();
  const name = `hune-test-browser-ch-${process.pid}`;
  sh(DOCKER, ["rm", "-f", "-v", name]);
  const r = sh(DOCKER, [
    "run", "-d", "--name", name,
    "-p", `127.0.0.1:${port}:8123`,
    "-e", `CLICKHOUSE_USER=${CH_ADMIN_USER}`,
    "-e", `CLICKHOUSE_PASSWORD=${CH_ADMIN_PASSWORD}`,
    "-e", "CLICKHOUSE_DEFAULT_ACCESS_MANAGEMENT=1",
    "-v", `${ROOT}/tests/fixtures/clickhouse/init.sql:/docker-entrypoint-initdb.d/init.sql:ro`,
    "-v", `${ROOT}/tests/fixtures/clickhouse/config.d/keepalive.xml:/etc/clickhouse-server/config.d/keepalive.xml:ro`,
    IMAGE,
  ]);
  if (r.status !== 0) throw new Error("docker run failed: " + r.stderr);
  const ch = {
    name,
    port,
    url: `http://127.0.0.1:${port}`,
    stop() {
      sh(DOCKER, ["rm", "-f", "-v", name]);
    },
    async query(sql, user = CH_ADMIN_USER, password = CH_ADMIN_PASSWORD) {
      const res = await fetch(ch.url + "/", {
        method: "POST",
        body: sql,
        headers: { Authorization: "Basic " + Buffer.from(`${user}:${password}`).toString("base64") },
      });
      if (!res.ok) throw new Error(`ClickHouse ${res.status}: ${(await res.text()).slice(0, 200)}`);
      return res.text();
    },
  };
  // The init script runs on a first temporary server: wait for the seed table on the final one.
  for (let i = 0; i < 120; i++) {
    try {
      const n = await ch.query("SELECT count() FROM analytics.seed");
      if (n.trim() === "30") return ch;
    } catch {
      // not ready
    }
    await sleep(1000);
  }
  const logs = sh(DOCKER, ["logs", name]).stdout.slice(-1500);
  ch.stop();
  throw new Error("ClickHouse did not become ready\n" + logs);
}

export const PG_IMAGE = "postgres:18";
export const PG_ID = "pg";
/** The window of the synthetic table `metrics.node_load`: 720 minutes from 2026-01-01T00:00:00Z. */
export const PG_FROM = 1767225600000;
export const PG_TO = 1767268800000;

/**
 * Start a disposable PostgreSQL 18 container (the local image `postgres:18`) on 127.0.0.1 and wait for the fixture
 * `tests/fixtures/postgres-source/init.sql`, which `apply.sh` runs at the first start. The passwords are random and
 * live under target/browser/pg/ only. `stop()` removes the container with `docker rm -f -v`.
 * `block` is the configuration block `postgres "pg"` of the role `hune_ro` (8a.13).
 *
 * The container name and the folder come from `tag`. Two callers in one run MUST give two different tags: the call
 * removes a container of the same name first, so a second call with the same tag would remove the container of the
 * first call (B135 did this to B44 and B45). A second call with the same tag throws.
 */
const pgTags = new Set();
export function pgContainerName(tag = "") {
  return `hune-test-browser-pg-${process.pid}${tag ? `-${tag}` : ""}`;
}
export async function startPostgres(tag = "") {
  if (!/^[a-z0-9]*$/.test(tag)) throw new Error(`startPostgres: the tag must match [a-z0-9]*, got ${JSON.stringify(tag)}`);
  if (pgTags.has(tag)) throw new Error(`startPostgres: the tag ${JSON.stringify(tag)} is already in use in this run`);
  pgTags.add(tag);
  const port = await freePort();
  const name = pgContainerName(tag);
  // The container goes away at exit on every path, also when the runner stops in the middle of a case.
  process.on("exit", () => sh(DOCKER, ["rm", "-f", "-v", name]));
  const dir = join(WORK, tag ? `pg-${tag}` : "pg");
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  const pw = () => randomBytes(16).toString("hex");
  const admin = pw();
  const ro = pw();
  const envFile = join(dir, "env");
  writeFileSync(
    envFile,
    [`POSTGRES_PASSWORD=${admin}`, `PGS_RO_PASSWORD=${ro}`, `PGS_RW_PASSWORD=${pw()}`, `PGS_BAD_PASSWORD=${pw()}`, `PGS_LEGACY_PASSWORD=${pw()}`].join("\n") + "\n",
    { mode: 0o600 },
  );
  chmodSync(envFile, 0o600);
  const passwordFile = join(dir, "hune_ro.password");
  writeFileSync(passwordFile, ro + "\n", { mode: 0o600 });
  chmodSync(passwordFile, 0o600);
  sh(DOCKER, ["rm", "-f", "-v", name]);
  const fixtures = `${ROOT}/tests/fixtures/postgres-source`;
  const r = sh(DOCKER, [
    "run", "-d", "--name", name,
    "-p", `127.0.0.1:${port}:5432`,
    "--env-file", envFile,
    "-v", `${fixtures}:/fixtures:ro`,
    "-v", `${fixtures}/apply.sh:/docker-entrypoint-initdb.d/10-hune-apply.sh:ro`,
    "--tmpfs", "/var/lib/postgresql:size=2g",
    PG_IMAGE,
    "-c", "fsync=off", "-c", "full_page_writes=off",
  ]);
  if (r.status !== 0) throw new Error("docker run (postgres) failed: " + r.stderr);
  const pg = {
    name,
    port,
    passwordFile,
    block: [
      `postgres "${PG_ID}" {`,
      '  label              = "Metrics"',
      '  host               = "127.0.0.1"',
      `  port               = ${port}`,
      '  database           = "analytics"',
      '  user               = "hune_ro"',
      `  password_file      = ${JSON.stringify(passwordFile)}`,
      '  search_path        = "metrics"',
      '  sslmode            = "disable"',
      '  connect_timeout    = "5s"',
      '  max_execution_time = "1m"',
      "  max_result_rows    = 100000",
      "  max_result_bytes   = 33554432",
      "  max_query_size     = 1048576",
      "  max_concurrent     = 16",
      '  queue_wait         = "5s"',
      "}",
    ].join("\n"),
    stop() {
      sh(DOCKER, ["rm", "-f", "-v", name]);
    },
    /** Run one SQL text as the superuser inside the container. */
    query(sql) {
      const q = sh(DOCKER, ["exec", name, "psql", "-h", "127.0.0.1", "-U", "postgres", "-d", "analytics", "-tAc", sql]);
      if (q.status !== 0) throw new Error("psql: " + q.stderr.slice(0, 300));
      return q.stdout.trim();
    },
  };
  // The first temporary server of the entrypoint has no TCP port: wait for the marker table on the final one.
  for (let i = 0; i < 180; i++) {
    const q = sh(DOCKER, ["exec", name, "psql", "-h", "127.0.0.1", "-U", "postgres", "-d", "analytics", "-tAc", "SELECT count(*) FROM metrics.fixture_marker"]);
    if (q.status === 0 && q.stdout.trim() === "1") return pg;
    await sleep(1000);
  }
  const logs = sh(DOCKER, ["logs", name]).stderr.slice(-1500);
  pg.stop();
  throw new Error("PostgreSQL did not become ready\n" + logs);
}

export const MG_ID = "mongo";
export const MG_IMAGE = "mongo:8.0";
/** The window of the synthetic collection `analytics.node_load` of the light fixture: 2000 s from 2026-01-01T00:00:00Z. */
export const MG_FROM = 1767225600000;
export const MG_TO = 1767227600000;

/** The collections that the block `mongodb "mongo"` lists by default (7.33). */
export const MG_COLLECTIONS = ["node_load", "node_events", "types"];

/**
 * The block `mongodb "mongo"` of the role `hune_ro` (8b.13). The URI holds the password, so the function writes it in
 * the file `<passwordFile>.uri` (mode 600) and the block names this file with `uri_file` (8b.4, 13.12b). `caFile` is
 * null for a URI with no TLS. `collections` is the list of the key `collections` (7.33). A case that reads a collection
 * of its own adds it here (B570 to B572).
 */
export function mongoBlockText({ port, passwordFile, caFile = null, collections = MG_COLLECTIONS }) {
  const password = readFileSync(passwordFile, "utf8").trim();
  const tls = caFile ? `&tls=true&tlsCAFile=${caFile}` : "";
  const uriFile = passwordFile + ".uri";
  writeFileSync(uriFile, `mongodb://hune_ro:${password}@localhost:${port}/?authSource=admin&directConnection=true${tls}\n`, { mode: 0o600 });
  chmodSync(uriFile, 0o600);
  return [
    `mongodb "${MG_ID}" {`,
    '  label              = "Events"',
    `  uri_file           = ${JSON.stringify(uriFile)}`,
    '  databases          = ["analytics"]',
    `  collections        = [${collections.map((c) => JSON.stringify(c)).join(", ")}]`,
    '  read_preference    = "primary"',
    '  connect_timeout    = "5s"',
    '  max_execution_time = "1m"',
    "  max_result_rows    = 100000",
    "  max_result_bytes   = 33554432",
    "  max_query_size     = 1048576",
    "  max_concurrent     = 16",
    '  queue_wait         = "5s"',
    "}",
  ].join("\n");
}

/**
 * Ask the binary whether this build accepts a `mongodb` block. A build with no MongoDB driver refuses the block at
 * stage 2 (8b.2), so `hune check-config` fails with a message that names the driver. No container is needed.
 * Gives `{ driver: true }`, `{ driver: false, message }` (the refusal) or `{ error }` (any other failure).
 */
export function probeMongoDriver() {
  const dir = join(WORK, "mongo-probe");
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  const passwordFile = join(dir, "password");
  writeFileSync(passwordFile, "probe\n", { mode: 0o600 });
  const volume = join(dir, "volume");
  makeVolume(volume);
  const config = makeConfig({
    listen: "127.0.0.1:1",
    ops: "127.0.0.1:2",
    volume,
    chUrl: "http://127.0.0.1:1",
    passwordFile,
    mongoBlock: mongoBlockText({ port: 27017, passwordFile }),
  });
  const configPath = join(dir, "hune.hcl");
  writeFileSync(configPath, config);
  const r = sh(BINARY, ["check-config", "-c", configPath]);
  rmSync(dir, { recursive: true, force: true });
  if (r.error) return { error: r.error.message };
  if (r.status === 0) return { driver: true };
  const message = ((r.stdout || "") + (r.stderr || "")).trim();
  if (/no MongoDB driver/i.test(message)) return { driver: false, message };
  return { error: "check-config failed for a reason other than the missing driver: " + message.slice(0, 600) };
}

/**
 * Start a disposable MongoDB 8 container on 127.0.0.1 the way `tests/ci/mongosource.sh` does: a CA and a certificate
 * for the name `localhost` (made with `openssl`), TLS only, authorization on, and the light data of
 * `tests/fixtures/mongo-source/init.js` (2000 documents in `node_load`). The entrypoint is `start.sh`. The passwords are
 * random and live under target/browser/mongo/ only. `stop()` removes the container with `docker rm -f -v`.
 * `block` is the configuration block of the role `hune_ro`.
 *
 * The container name and the folder come from `tag`, as for `startPostgres`: two callers in one run MUST give two
 * different tags (B47 and B48 use no tag, B217 uses `an217`, B570 to B572 use `lj`).
 */
export async function startMongo(tag = "") {
  if (!/^[a-z0-9]*$/.test(tag)) throw new Error(`startMongo: the tag must match [a-z0-9]*, got ${JSON.stringify(tag)}`);
  const port = await freePort();
  const name = `hune-test-browser-mongo-${process.pid}${tag ? `-${tag}` : ""}`;
  const dir = join(WORK, tag ? `mongo-${tag}` : "mongo");
  rmSync(dir, { recursive: true, force: true });
  const tls = join(dir, "tls");
  mkdirSync(tls, { recursive: true });
  const run = (cmd, args) => {
    const r = sh(cmd, args);
    if (r.status !== 0) throw new Error(`${cmd} ${args[0]} failed: ${(r.stderr || "").slice(0, 300)}`);
  };
  run("openssl", ["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", join(tls, "ca.key"), "-out", join(tls, "ca.pem"), "-days", "2", "-subj", "/CN=hune-test-ca"]);
  run("openssl", ["req", "-newkey", "rsa:2048", "-nodes", "-keyout", join(tls, "server.key"), "-out", join(tls, "server.csr"), "-subj", "/CN=localhost"]);
  writeFileSync(join(tls, "server.ext"), "subjectAltName=DNS:localhost\nbasicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth\n");
  run("openssl", ["x509", "-req", "-in", join(tls, "server.csr"), "-CA", join(tls, "ca.pem"), "-CAkey", join(tls, "ca.key"), "-CAcreateserial", "-out", join(tls, "server.crt"), "-days", "2", "-extfile", join(tls, "server.ext")]);
  writeFileSync(join(tls, "server.pem"), readFileSync(join(tls, "server.crt"), "utf8") + readFileSync(join(tls, "server.key"), "utf8"));
  // The container reads the files as another user. They hold test keys only.
  chmodSync(dir, 0o755);
  chmodSync(tls, 0o755);
  for (const f of ["ca.pem", "server.pem"]) chmodSync(join(tls, f), 0o644);
  const pw = () => randomBytes(16).toString("hex");
  const admin = pw();
  const ro = pw();
  const passwordFile = join(dir, "hune_ro.password");
  writeFileSync(passwordFile, ro + "\n", { mode: 0o600 });
  chmodSync(passwordFile, 0o600);
  sh(DOCKER, ["rm", "-f", "-v", name]);
  const fixtures = `${ROOT}/tests/fixtures/mongo-source`;
  const env = {
    MGS_PORT: String(port),
    MGS_ADMIN_PASSWORD: admin,
    MGS_RO_PASSWORD: ro,
    MGS_RW_PASSWORD: pw(),
    MGS_BAD_PASSWORD: pw(),
    MGS_LEGACY_PASSWORD: pw(),
    MGS_NODE_LOAD_DOCS: "2000",
    MGS_BIG_BYTES: "1048576",
    MGS_CACHE_GB: "0.25",
  };
  const r = sh(DOCKER, [
    "run", "-d", "--name", name,
    "-p", `127.0.0.1:${port}:${port}`,
    ...Object.entries(env).flatMap(([k, v]) => ["-e", `${k}=${v}`]),
    "-v", `${tls}:/tls:ro`,
    "-v", `${fixtures}:/fixtures:ro`,
    "--tmpfs", "/data/db:size=1g",
    "--entrypoint", "/bin/sh",
    MG_IMAGE,
    "/fixtures/start.sh",
  ]);
  if (r.status !== 0) throw new Error("docker run (mongo) failed: " + r.stderr);
  const mg = {
    name,
    port,
    passwordFile,
    caFile: join(tls, "ca.pem"),
    block: mongoBlockText({ port, passwordFile, caFile: join(tls, "ca.pem") }),
    stop() {
      sh(DOCKER, ["rm", "-f", "-v", name]);
    },
    /**
     * Run a mongosh script as the user `root` inside the container, and give its output (B570 to B572 write their data with it).
     * The shell of the container reads the password from its own environment, so no argument on the host holds it.
     */
    root(script) {
      const q = sh(DOCKER, [
        "exec", name, "sh", "-c",
        'exec mongosh --quiet --norc --host localhost --port "$MGS_PORT" --tls --tlsCAFile /tls/ca.pem --authenticationDatabase admin -u root -p "$MGS_ADMIN_PASSWORD" --eval "$1"',
        "sh", script,
      ]);
      if (q.status !== 0) throw new Error("mongosh as root: " + ((q.stderr || "") + (q.stdout || "")).slice(0, 400));
      return q.stdout.trim();
    },
  };
  // The temporary server of the first start has no TLS: wait for the marker collection on the final one.
  for (let i = 0; i < 180; i++) {
    const q = sh(DOCKER, [
      "exec", name, "mongosh", "--quiet", "--norc", "--host", "localhost", "--port", String(port), "--tls", "--tlsCAFile", "/tls/ca.pem",
      "--authenticationDatabase", "admin", "-u", "root", "-p", admin,
      "--eval", 'print(db.getSiblingDB("analytics").fixture_marker.countDocuments({}))',
    ]);
    if (q.status === 0 && q.stdout.trim() === "1") return mg;
    await sleep(1000);
  }
  const logs = ((sh(DOCKER, ["logs", name]).stderr || "") + "").slice(-1500);
  mg.stop();
  throw new Error("MongoDB did not become ready\n" + logs);
}

export const KF_ID = "kafka";
/** The topics that the block lists. `secret` exists on the broker but the source does not list it and `hune_ro` has no ACL on it. */
export const KF_TOPICS = ["events", "quiet"];
export const KF_GROUP = "g1";
/** The data of the topic `events`: `KF_RECORDS` records, and the group `g1` has committed the first `KF_COMMITTED` of them. */
export const KF_RECORDS = 40;
export const KF_COMMITTED = 25;

/** The reference of the image line `name` of tests/images.lock (the digest is part of it). */
export function lockedImage(name) {
  for (const line of readFileSync(join(ROOT, "tests/images.lock"), "utf8").split("\n")) {
    const [n, ref] = line.trim().split(/\s+/);
    if (n === name && ref) return ref;
  }
  throw new Error(`no line ${name} in tests/images.lock`);
}

/** The block `kafka "kafka"` of the user `hune_ro` (8c.14, 13.12d). `caFile` is null with `tls_mode = "disable"`. */
export function kafkaBlockText({ port, passwordFile, caFile = null, user = "hune_ro" }) {
  return [
    `kafka "${KF_ID}" {`,
    '  label                = "Stream"',
    `  brokers              = ["localhost:${port}"]`,
    `  tls_mode             = "${caFile ? "verify-full" : "disable"}"`,
    '  sasl_mechanism       = "scram-sha-512"',
    `  user                 = ${JSON.stringify(user)}`,
    `  password_file        = ${JSON.stringify(passwordFile)}`,
    '  client_id            = "hune"',
    `  topics               = ${JSON.stringify(KF_TOPICS)}`,
    `  groups               = [${JSON.stringify(KF_GROUP)}]`,
    '  isolation            = "read_committed"',
    '  connect_timeout      = "5s"',
    '  max_execution_time   = "1m"',
    "  max_result_rows      = 100000",
    "  max_result_bytes     = 33554432",
    "  max_scan_offsets     = 1000000",
    "  max_fetch_bytes      = 268435456",
    "  max_batch_bytes      = 8388608",
    "  max_partitions       = 256",
    "  max_concurrent       = 16",
    '  queue_wait           = "5s"',
    ...(caFile ? ["", "  tls {", `    ca_file = ${JSON.stringify(caFile)}`, "  }"] : []),
    "}",
  ].join("\n");
}

/**
 * Start a disposable Redpanda container on 127.0.0.1 the way `tests/ci/kafkasource.sh` does, with one node and a smaller
 * fixture: a CA and a certificate for the name `localhost` (made with `openssl`), a listener with SASL and TLS (the only
 * port that the container publishes), a listener with SASL and no TLS (inside the container, for the fixture), ACLs on and
 * no automatic topic creation. The entrypoint is `redpanda-start.sh` of `tests/fixtures/kafka-source/`, and the tool of
 * the fixture is `rp.sh` of the same folder (run with `docker exec`). The image is the line `redpanda` of tests/images.lock.
 * The passwords are random and live under target/browser/redpanda/ only.
 *
 * The fixture. The user `hune_ro` (SCRAM-SHA-512) has Read on the topics `events` and `quiet` and Describe on the group `g1`.
 * `events` has one partition and `KF_RECORDS` JSON records (key `k<i>`, value `{"id","level","msg","ts","n"}`, `ts` = `t0` + 30000 * `id` in epoch
 * milliseconds, so it spans the 20 minutes before the start (`rp.t0` is `t0`), and `n` = 1.5 * `id`). `quiet` has no record. `secret` has one record
 * and no ACL. The group `g1` has committed `KF_COMMITTED` offsets of `events`. The record times are the times of the
 * producer, so `from` and `to` of the result give a range of one hour on each side of the start.
 *
 * The container name and the folder come from `tag`, as for `startMongo`: two callers in one run MUST give two different tags.
 * `stop()` removes the container with `docker rm -f -v`. `block` is the configuration block of the user `hune_ro`.
 */
export async function startRedpanda(tag = "") {
  if (!/^[a-z0-9]*$/.test(tag)) throw new Error(`startRedpanda: the tag must match [a-z0-9]*, got ${JSON.stringify(tag)}`);
  const tlsPort = await freePort();
  const plainPort = await freePort();
  const name = `hune-test-browser-redpanda-${process.pid}${tag ? `-${tag}` : ""}`;
  const dir = join(WORK, tag ? `redpanda-${tag}` : "redpanda");
  rmSync(dir, { recursive: true, force: true });
  const tls = join(dir, "tls");
  mkdirSync(tls, { recursive: true });
  const run = (cmd, args) => {
    const r = sh(cmd, args);
    if (r.status !== 0) throw new Error(`${cmd} ${args[0]} failed: ${(r.stderr || "").slice(0, 300)}`);
  };
  run("openssl", ["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", join(tls, "ca.key"), "-out", join(tls, "ca.pem"), "-days", "2", "-subj", "/CN=hune-test-ca"]);
  run("openssl", ["req", "-newkey", "rsa:2048", "-nodes", "-keyout", join(tls, "server.key"), "-out", join(tls, "server.csr"), "-subj", "/CN=localhost"]);
  writeFileSync(join(tls, "server.ext"), "subjectAltName=DNS:localhost\nbasicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth,clientAuth\n");
  run("openssl", ["x509", "-req", "-in", join(tls, "server.csr"), "-CA", join(tls, "ca.pem"), "-CAkey", join(tls, "ca.key"), "-CAcreateserial", "-out", join(tls, "server.crt"), "-days", "2", "-extfile", join(tls, "server.ext")]);
  // The container reads the files as another user. They hold test keys only.
  chmodSync(dir, 0o755);
  chmodSync(tls, 0o755);
  for (const f of ["ca.pem", "server.crt", "server.key"]) chmodSync(join(tls, f), 0o644);
  const pw = () => randomBytes(16).toString("hex");
  const admin = pw();
  const ro = pw();
  const passwordFile = join(dir, "hune_ro.password");
  writeFileSync(passwordFile, ro + "\n", { mode: 0o600 });
  chmodSync(passwordFile, 0o600);
  sh(DOCKER, ["rm", "-f", "-v", name]);
  const fixtures = `${ROOT}/tests/fixtures/kafka-source`;
  // The values go to the container and to its tools in the environment of the process, never in an argument that `ps` shows.
  const env = {
    ...process.env,
    KFS_TLS_PORT: String(tlsPort),
    KFS_PLAIN_PORT: String(plainPort),
    KFS_ADMIN_PASSWORD: admin,
    KFS_RO_PASSWORD: ro,
    RP_BOOTSTRAP_USER: `admin:${admin}:SCRAM-SHA-512`,
  };
  const r = sh(
    DOCKER,
    [
      "run", "-d", "--name", name,
      "-p", `127.0.0.1:${tlsPort}:${tlsPort}`,
      "-e", "KFS_TLS_PORT", "-e", "KFS_PLAIN_PORT", "-e", "KFS_ADMIN_PASSWORD", "-e", "RP_BOOTSTRAP_USER",
      "-v", `${tls}:/tls:ro`,
      "-v", `${fixtures}:/fixtures:ro`,
      "--entrypoint", "/bin/sh",
      lockedImage("redpanda"),
      "/fixtures/redpanda-start.sh",
    ],
    { env },
  );
  if (r.status !== 0) throw new Error("docker run (redpanda) failed: " + r.stderr);
  const rp = {
    name,
    tlsPort,
    passwordFile,
    caFile: join(tls, "ca.pem"),
    block: kafkaBlockText({ port: tlsPort, passwordFile, caFile: join(tls, "ca.pem") }),
    /** The range of one hour on each side of the start: the record times are the times of the producer. */
    from: Date.now() - 3600000,
    to: Date.now() + 3600000,
    stop() {
      sh(DOCKER, ["rm", "-f", "-v", name]);
    },
  };
  // `rpk` with the login of the administrator on the listener with no TLS, inside the container.
  // `args` is the list of arguments of rpk. A word `$VAR` in the list stays text for the host: with `shell` the container expands it.
  const rpk = (args, opts = {}) =>
    sh(
      DOCKER,
      [
        "exec", "-i", "-e", "KFS_PLAIN_PORT", "-e", "KFS_ADMIN_PASSWORD", "-e", "KFS_RO_PASSWORD", ...(opts.admin ? ["-e", "KFS_RP_ADMIN=1"] : []),
        name, ...(opts.shell ? ["sh", "-c", `/fixtures/rp.sh ${args.join(" ")}`] : ["/fixtures/rp.sh", ...args]),
      ],
      { env, input: opts.input },
    );
  const step = (what, args, opts) => {
    const q = rpk(args, opts);
    if (q.status !== 0) {
      const logs = ((sh(DOCKER, ["logs", name]).stderr || "") + "").slice(-800);
      rp.stop();
      throw new Error(`Redpanda fixture: ${what} failed: ${(q.stderr || "").slice(0, 400)}\n${logs}`);
    }
    return q.stdout;
  };
  let ready = false;
  for (let i = 0; i < 120 && !ready; i++) {
    ready = rpk(["cluster", "info"]).status === 0;
    if (!ready) await sleep(1000);
  }
  if (!ready) {
    const logs = ((sh(DOCKER, ["logs", name]).stderr || "") + "").slice(-1500);
    rp.stop();
    throw new Error("Redpanda did not become ready\n" + logs);
  }

  // The user, its ACLs and the topics.
  step("user hune_ro", ["security", "user", "create", "hune_ro", "-p", '"$KFS_RO_PASSWORD"', "--mechanism", "SCRAM-SHA-512"], { admin: true, shell: true });
  step("ACL read", ["security", "acl", "create", "--allow-principal", "User:hune_ro", "--operation", "read", "--topic", [...KF_TOPICS].join(",")]);
  step("ACL describe", ["security", "acl", "create", "--allow-principal", "User:hune_ro", "--operation", "describe", "--group", KF_GROUP]);
  for (const topic of [...KF_TOPICS, "secret"]) step(`topic ${topic}`, ["topic", "create", topic, "-p", "1", "-r", "1"]);

  // The records of `events`: one line `key<TAB>value` each.
  const levels = ["info", "warn", "error"];
  const t0 = Date.now() - 1200000;
  const lines = [];
  for (let i = 1; i <= KF_RECORDS; i++) {
    const v = { id: i, level: levels[i % 3], msg: `event ${i}`, ts: t0 + i * 30000, n: i * 1.5 };
    lines.push(`k${i}\t${JSON.stringify(v)}`);
  }
  step("produce events", ["topic", "produce", "events", "-f", "%k\\t%v\\n", "-z", "none"], { input: lines.join("\n") + "\n" });
  step("produce secret", ["topic", "produce", "secret", "-f", "%k\\t%v\\n", "-z", "none"], { input: 'k1\t{"hidden":true}\n' });
  // The group `g1` commits `KF_COMMITTED` offsets, as the fixture of the job `kafkasource` does for `orders`.
  step("commit g1", ["topic", "consume", "events", "-g", KF_GROUP, "-o", "start", "-n", String(KF_COMMITTED)]);
  const group = step("describe g1", ["group", "describe", KF_GROUP]);
  const lag = /TOTAL-LAG\s+(\d+)/.exec(group);
  if (!lag || Number(lag[1]) !== KF_RECORDS - KF_COMMITTED) {
    rp.stop();
    throw new Error(`Redpanda fixture: the group ${KF_GROUP} has the wrong lag (want ${KF_RECORDS - KF_COMMITTED}): ${group.slice(0, 400)}`);
  }
  rp.from = Date.now() - 3600000;
  rp.to = Date.now() + 3600000;
  rp.t0 = t0;
  return rp;
}

export const PROM_ID = "prom";
/** The time of the first sample of `tests/fixtures/prometheus-source/backfill.om`, in epoch milliseconds (T0 of its README). */
export const PROM_T0 = 1794211200000;

/**
 * The block `prometheus "prom"` (8d, 13.12p) for a server of 127.0.0.1 with the scheme `http`: no `tls` block (C60), `auth = "none"`
 * (C62), and a loopback host, so the start gives no warning W12 and no W14. The block has each other key of 13.12p with its
 * reference value, except the keys of `basic`, of `bearer` and of the extra header, which `auth = "none"` forbids or which are optional.
 */
export function prometheusBlockText({ url, label = "Metrics" }) {
  return [
    `prometheus "${PROM_ID}" {`,
    `  label              = ${JSON.stringify(label)}`,
    `  url                = ${JSON.stringify(url)}`,
    '  auth               = "none"',
    '  scrape_interval    = "15s"',
    '  flags_check        = "required"',
    '  connect_timeout    = "5s"',
    '  max_execution_time = "1m"',
    "  max_result_rows    = 100000",
    "  max_result_bytes   = 33554432",
    "  max_series         = 2000",
    "  max_query_size     = 16384",
    "  max_concurrent     = 16",
    '  queue_wait         = "5s"',
    "}",
  ].join("\n");
}

/** The name of the container of `startPrometheus(tag)`. */
export function promContainerName(tag = "") {
  return `hune-test-browser-prom-${process.pid}${tag ? `-${tag}` : ""}`;
}

/**
 * Start a disposable Prometheus on 127.0.0.1 the way `tests/ci/promsource.sh` starts its first server, with no exporter and no
 * proxy. The image is the line `prometheus` of tests/images.lock. Before the start, `promtool tsdb create-blocks-from openmetrics`
 * of the same image writes the samples of `tests/fixtures/prometheus-source/backfill.om` to the data folder (fixed times from
 * `PROM_T0`). The retention is 10 years, so the server keeps these old blocks. The configuration is `prometheus-self.yml`: the server
 * scrapes itself every 5 s as `job="prometheus"`. The data folder is under target/browser/prom/. The call waits for the backfill and
 * for the first scrape. It sets no write route on, so the probe P2 (8d.11) passes. The data is synthetic.
 *
 * The container name and the folder come from `tag`, as for `startPostgres`: two callers in one run MUST give two different tags.
 * `stop()` removes the container with `docker rm -f -v`. `block` is the configuration block of the source.
 */
const promTags = new Set();
export async function startPrometheus(tag = "") {
  if (!/^[a-z0-9]*$/.test(tag)) throw new Error(`startPrometheus: the tag must match [a-z0-9]*, got ${JSON.stringify(tag)}`);
  if (promTags.has(tag)) throw new Error(`startPrometheus: the tag ${JSON.stringify(tag)} is already in use in this run`);
  promTags.add(tag);
  const port = await freePort();
  const name = promContainerName(tag);
  // The container goes away at exit on every path, also when the runner stops in the middle of a case.
  process.on("exit", () => {
    sh(DOCKER, ["rm", "-f", "-v", name]);
    sh(DOCKER, ["rm", "-f", "-v", `${name}-promtool`]);
  });
  const dir = join(WORK, tag ? `prom-${tag}` : "prom");
  rmSync(dir, { recursive: true, force: true });
  const data = join(dir, "data");
  mkdirSync(data, { recursive: true });
  const image = lockedImage("prometheus");
  const fixtures = `${ROOT}/tests/fixtures/prometheus-source`;
  // The container runs as the user of the runner, so the files of the data folder stay removable by the runner.
  const user = `${process.getuid()}:${process.getgid()}`;
  sh(DOCKER, ["rm", "-f", "-v", name]);
  const fill = sh(DOCKER, [
    "run", "--rm", "--name", `${name}-promtool`, "--user", user, "--entrypoint", "promtool",
    "-v", `${fixtures}/backfill.om:/in/backfill.om:ro`, "-v", `${data}:/data`,
    image, "tsdb", "create-blocks-from", "openmetrics", "/in/backfill.om", "/data",
  ]);
  if (fill.status !== 0) throw new Error("promtool (backfill) failed: " + (fill.stderr || "").slice(-800));
  const r = sh(DOCKER, [
    "run", "-d", "--name", name, "--user", user,
    "-p", `127.0.0.1:${port}:9090`,
    "-v", `${fixtures}/prometheus-self.yml:/etc/prometheus/prometheus.yml:ro`, "-v", `${data}:/data`,
    image, "--config.file=/etc/prometheus/prometheus.yml", "--storage.tsdb.path=/data", "--storage.tsdb.retention.time=10y",
  ]);
  if (r.status !== 0) throw new Error("docker run (prometheus) failed: " + r.stderr);
  const url = `http://127.0.0.1:${port}`;
  const prom = {
    name,
    port,
    url,
    block: prometheusBlockText({ url }),
    /** The `data` member of an answer of the HTTP API of the server, for a GET path with its query (the checks of the cases). */
    async api(path) {
      const res = await fetch(url + path);
      const body = await res.json();
      if (res.status !== 200 || body.status !== "success") throw new Error(`Prometheus ${path}: ${res.status} ${JSON.stringify(body).slice(0, 300)}`);
      return body.data;
    },
    /** Stop the server and keep the container: a query then finds no server (B515). */
    halt() {
      const q = sh(DOCKER, ["stop", "-t", "2", name]);
      if (q.status !== 0) throw new Error("docker stop (prometheus) failed: " + q.stderr);
    },
    stop() {
      sh(DOCKER, ["rm", "-f", "-v", name]);
    },
  };
  // Ready, then the backfill (two series of fx_load at T0 + 5 min) and the first scrape (the series up).
  const t5 = (PROM_T0 + 300000) / 1000;
  for (let i = 0; i < 120; i++) {
    try {
      const ready = await fetch(url + "/-/ready");
      if (ready.status === 200) {
        const fx = await prom.api(`/api/v1/query?query=fx_load&time=${t5}`);
        const up = await prom.api("/api/v1/query?query=up");
        if (fx.result.length === 2 && up.result.length === 1) return prom;
      }
    } catch {
      // not ready
    }
    await sleep(500);
  }
  const logs = ((sh(DOCKER, ["logs", name]).stderr || "") + "").slice(-1500);
  prom.stop();
  throw new Error("Prometheus did not become ready\n" + logs);
}

export const RD_ID = "cache";
/** The key patterns of the block and of the account `hune_ro` (8f.14), with the same texts. No key has the prefix `void:`. */
export const RD_KEYS = ["ban:*", "board:daily", "cfg:*", "tok:*", "void:*"];
/** The patterns of the key `redact`: Hune never reads the value of a key of `tok:*` (7.83). */
export const RD_REDACT = ["tok:*"];
/** The keys of `ban:*` and their time to live in seconds; `null` is a key with no expiry. */
export const RD_BANS = [
  ["ban:10.0.0.1", 3600],
  ["ban:10.0.0.2", 86400],
  ["ban:10.0.0.3", null],
];
/** The members of the sorted set `board:daily` and their scores. */
export const RD_BOARD = [
  ["alice", 42],
  ["bob", 17],
  ["carol", 99.5],
  ["dave", 5],
];
/** The value of the string `cfg:motd`, and the value of the redacted key `tok:alpha`, which never leaves the server. */
export const RD_MOTD = "hello from the cache";
export const RD_SECRET = "SECRET-TOKEN-0001";
/** The commands of a full account with `acl|getuser` (8f.14). */
const RD_COMMANDS = "+info +dbsize +slowlog|get +scan +type +pttl +getrange +hmget +hscan +lrange +sscan +zrange +acl|getuser";

/** The block `redis "cache"` of the user `hune_ro` (8f.14, 13.12r). `caFile` is null with `tls_mode = "disable"`. */
export function redisBlockText({ port, passwordFile, caFile = null, user = "hune_ro" }) {
  return [
    `redis "${RD_ID}" {`,
    '  label              = "Cache"',
    '  host               = "localhost"',
    `  port               = ${port}`,
    `  tls_mode           = "${caFile ? "verify-full" : "disable"}"`,
    `  user               = ${JSON.stringify(user)}`,
    `  password_file      = ${JSON.stringify(passwordFile)}`,
    '  account_check      = "acl"',
    `  keys               = ${JSON.stringify(RD_KEYS)}`,
    `  redact             = ${JSON.stringify(RD_REDACT)}`,
    '  connect_timeout    = "5s"',
    '  max_execution_time = "30s"',
    "  max_result_rows    = 10000",
    "  max_result_bytes   = 16777216",
    "  max_value_bytes    = 1048576",
    "  max_scan_steps     = 10000",
    "  scan_count         = 100",
    "  max_concurrent     = 4",
    '  queue_wait         = "5s"',
    ...(caFile ? ["", "  tls {", `    ca_file = ${JSON.stringify(caFile)}`, "  }"] : []),
    "}",
  ].join("\n");
}

/** The reason to skip the cases of a Redis source, or null: Docker does not answer, or the image of the line `redis-8` is not in the local cache. */
export function redisSkipReason() {
  const v = sh(DOCKER, ["version", "--format", "{{.Server.Version}}"]);
  if (v.error || v.status !== 0) return `Docker is absent (${DOCKER} version failed)`;
  let image;
  try {
    image = lockedImage("redis-8");
  } catch (e) {
    return e.message;
  }
  if (sh(DOCKER, ["image", "inspect", image]).status !== 0) return `the image ${image} (line redis-8 of tests/images.lock) is not in the local cache`;
  return null;
}

/**
 * Start a disposable Redis 8 container on 127.0.0.1, the way `tests/ci/redissource.sh` starts it, with a smaller fixture for
 * the cases B550 and B551. The image is the line `redis-8` of tests/images.lock. `openssl` makes a CA and a certificate for the
 * name `localhost`. The server has a port with TLS (the only port that the container publishes) and a port with no TLS inside
 * the container, for the fixture. It saves nothing to disk. The user `default` has a random password in an ACL file.
 *
 * The fixture. The user `hune_ro` is the account of 8f.14: the commands of a full account with `acl|getuser`, the key patterns
 * `RD_KEYS` and no other pattern. The keys: the string `cfg:motd`, the keys of `RD_BANS` (two with a time to live), the sorted
 * set `board:daily` (`RD_BOARD`), the redacted string `tok:alpha`, and the string `outside:1`, which no pattern of the block holds.
 *
 * The passwords are random and live under target/browser/redis/ only. They go to the container in the environment of the
 * process and to the client on its standard input, never in an argument. The container name is `hune-redis-b-<pid>`, with
 * `-<tag>` when `tag` is not empty. `stop()` removes the container with `docker rm -f -v`. `block` is the block of `hune_ro`.
 * `admin(input)` gives the replies of the commands of `input`, one on each line, as the user `default`.
 */
export async function startRedis(tag = "") {
  if (!/^[a-z0-9]*$/.test(tag)) throw new Error(`startRedis: the tag must match [a-z0-9]*, got ${JSON.stringify(tag)}`);
  const tlsPort = await freePort();
  const name = `hune-redis-b-${process.pid}${tag ? `-${tag}` : ""}`;
  const dir = join(WORK, tag ? `redis-${tag}` : "redis");
  rmSync(dir, { recursive: true, force: true });
  const tls = join(dir, "tls");
  mkdirSync(tls, { recursive: true });
  const run = (cmd, args) => {
    const r = sh(cmd, args);
    if (r.status !== 0) throw new Error(`${cmd} ${args[0]} failed: ${(r.stderr || "").slice(0, 300)}`);
  };
  run("openssl", ["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", join(tls, "ca.key"), "-out", join(tls, "ca.pem"), "-days", "2", "-subj", "/CN=hune-test-ca"]);
  run("openssl", ["req", "-newkey", "rsa:2048", "-nodes", "-keyout", join(tls, "server.key"), "-out", join(tls, "server.csr"), "-subj", "/CN=localhost"]);
  writeFileSync(join(tls, "server.ext"), "subjectAltName=DNS:localhost\nbasicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth,clientAuth\n");
  run("openssl", ["x509", "-req", "-in", join(tls, "server.csr"), "-CA", join(tls, "ca.pem"), "-CAkey", join(tls, "ca.key"), "-CAcreateserial", "-out", join(tls, "server.crt"), "-days", "2", "-extfile", join(tls, "server.ext")]);
  // The container reads the files as another user. They hold test keys only.
  chmodSync(dir, 0o755);
  chmodSync(tls, 0o755);
  for (const f of ["ca.pem", "server.crt", "server.key"]) chmodSync(join(tls, f), 0o644);
  const pw = () => randomBytes(16).toString("hex");
  const admin = pw();
  const ro = pw();
  const passwordFile = join(dir, "hune_ro.password");
  writeFileSync(passwordFile, ro + "\n", { mode: 0o600 });
  chmodSync(passwordFile, 0o600);
  sh(DOCKER, ["rm", "-f", "-v", name]);
  // The values go to the container and to its client in the environment of the process, never in an argument that `ps` shows.
  const env = { ...process.env, RDB_ADMIN_PASSWORD: admin, REDISCLI_AUTH: admin };
  // The start command of the job `redissource`: the user `default` in an ACL file, TLS on 6380, no TLS on 6379 (not published).
  const script =
    "printf 'user default on #%s ~* &* +@all\\n' \"$(printf %s \"$RDB_ADMIN_PASSWORD\" | sha256sum | cut -d' ' -f1)\" >/tmp/users.acl; " +
    "exec redis-server --aclfile /tmp/users.acl --port 6379 --tls-port 6380 --tls-cert-file /tls/server.crt --tls-key-file /tls/server.key " +
    "--tls-ca-cert-file /tls/ca.pem --tls-auth-clients no --protected-mode no --save '' --appendonly no";
  const r = sh(
    DOCKER,
    ["run", "-d", "--name", name, "-p", `127.0.0.1:${tlsPort}:6380`, "-e", "RDB_ADMIN_PASSWORD", "-v", `${tls}:/tls:ro`, "--entrypoint", "sh", lockedImage("redis-8"), "-c", script],
    { env },
  );
  if (r.status !== 0) throw new Error("docker run (redis) failed: " + r.stderr);
  const rd = {
    name,
    tlsPort,
    passwordFile,
    caFile: join(tls, "ca.pem"),
    block: redisBlockText({ port: tlsPort, passwordFile, caFile: join(tls, "ca.pem") }),
    stop() {
      sh(DOCKER, ["rm", "-f", "-v", name]);
    },
  };
  // The client of the image as the user `default`, on the port with no TLS inside the container. One command on each line of `input`.
  const cli = (input) => sh(DOCKER, ["exec", "-i", "-e", "REDISCLI_AUTH", name, "redis-cli", "--no-auth-warning"], { env, input });
  /** The replies of the commands of `input` as the user `default`, for the checks of a case. */
  rd.admin = (input) => {
    const q = cli(input);
    if (q.status !== 0) throw new Error(`redis-cli failed: ${(q.stderr || "").slice(0, 300)}`);
    return q.stdout;
  };
  const fail = (what, detail) => {
    const logs = ((sh(DOCKER, ["logs", "--tail", "30", name]).stdout || "") + "").slice(-800);
    rd.stop();
    throw new Error(`Redis fixture: ${what}: ${String(detail).slice(0, 400)}\n${logs}`);
  };
  let ready = false;
  for (let i = 0; i < 100 && !ready; i++) {
    ready = /^PONG$/m.test(cli("PING\n").stdout || "");
    if (!ready) await sleep(300);
  }
  if (!ready) fail("the server does not answer PING", "");

  // The account of 8f.14 and the keys. Each command gives one reply line: OK, or an integer.
  const commands = [
    `ACL SETUSER hune_ro reset on >${ro} ${RD_KEYS.map((k) => "~" + k).join(" ")} resetchannels -@all ${RD_COMMANDS}`,
    `SET cfg:motd "${RD_MOTD}"`,
    ...RD_BANS.map(([key, ttl]) => (ttl === null ? `SET ${key} 1` : `SET ${key} 1 EX ${ttl}`)),
    `ZADD board:daily ${RD_BOARD.map(([m, s]) => `${s} ${m}`).join(" ")}`,
    `SET tok:alpha ${RD_SECRET}`,
    "SET outside:1 outside-value",
  ];
  const want = commands.map((c) => (c.startsWith("ZADD") ? String(RD_BOARD.length) : "OK"));
  const out = cli(commands.join("\n") + "\n");
  const got = (out.stdout || "").trim().split("\n");
  if (out.status !== 0 || JSON.stringify(got) !== JSON.stringify(want)) fail("the setup gave other replies", `want ${JSON.stringify(want)}, got ${JSON.stringify(got)} ${out.stderr || ""}`);
  return rd;
}

/** The dashboard of the fixture with its SQL on the seed table (as `seed_dashboard()` in real_ch.rs). */
export function seedDashboardText() {
  return readFileSync(join(ROOT, "tests/fixtures/dashboards/nodes.json"), "utf8")
    .replace(/\b[a-z]+\.node_weight\b/g, "analytics.seed")
    .replaceAll("$__timeInterval(ts)", "$__timeInterval(event_time)")
    .replaceAll("$__timeFilter(ts)", "$__timeFilter(event_time)")
    .replaceAll('"SELECT node, name, weight, ratio, status"', '"SELECT node, weight, blocks, active"')
    .replace(/"FROM [a-z]+\.nodes"/g, '"FROM analytics.seed"')
    .replaceAll("OR account = '${account}'", "OR node = '${account}'")
    .replaceAll("AND env = '${env}'", "AND '${env}' = 'prod'");
}

/** Make a volume with the folder `transit` and the dashboard `nodes`. */
export function makeVolume(dir) {
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(join(dir, "transit"), { recursive: true });
  writeFileSync(join(dir, "transit/_folder.json"), JSON.stringify({ format_version: 1, title: "Transit desk" }, null, 2) + "\n");
  writeFileSync(join(dir, "transit/nodes.json"), seedDashboardText());
  // A second dashboard, valid, with no tag: the list has two cards (the filters and the sort show with the threshold 0). A volume has no file that is not
  // valid at the start (5.41): the cases of a file that is not valid (B01) break this file after the start, and the page shows a stale card.
  const spare = JSON.parse(seedDashboardText());
  spare.uid = "stale-one";
  spare.title = "Stale one";
  spare.tags = [];
  writeFileSync(join(dir, "transit/stale-one.json"), JSON.stringify(spare, null, 2) + "\n");
}

/** Make a read-only volume `lab` with two folders: `lab-ops` (the dashboard `lab-traffic`) and `lab-archive` (the dashboard `lab-inventory`). */
export function makeLabVolume(dir) {
  rmSync(dir, { recursive: true, force: true });
  for (const [folder, title, uid, docTitle] of [["lab-ops", "Lab operations", "lab-traffic", "Lab traffic"], ["lab-archive", "Lab archive", "lab-inventory", "Lab inventory"]]) {
    mkdirSync(join(dir, folder), { recursive: true });
    writeFileSync(join(dir, folder, "_folder.json"), JSON.stringify({ format_version: 1, title }, null, 2) + "\n");
    const doc = JSON.parse(seedDashboardText());
    doc.uid = uid;
    doc.title = docTitle;
    doc.tags = [];
    writeFileSync(join(dir, folder, `${uid}.json`), JSON.stringify(doc, null, 2) + "\n");
  }
}

/** Add a dashboard with no folder to a volume: the file `<uid>.json` at the root of the volume path (5.9). The seed volumes have none, so the cases that
 *  count cards keep their numbers; a case that needs root dashboards asks for them with the options `prepare` (the primary) and `labPrepare` (the store lab). */
export function addRootDashboard(dir, uid, title, tags = []) {
  const doc = JSON.parse(seedDashboardText());
  doc.uid = uid;
  doc.title = title;
  doc.tags = tags;
  writeFileSync(join(dir, `${uid}.json`), JSON.stringify(doc, null, 2) + "\n");
}

/** Build the configuration text from `print-reference` with the values of this run. */
export function makeConfig({ listen, ops, volume, labVolume = null, chUrl, passwordFile, editing = true, scratchVolume = null, readOnlyStore = false, history = true, export: exportKey = true, accessBlock = null, pgBlock = null, mongoBlock = null, kafkaBlock = null, promBlock = null, redisBlock = null, queryInspect = null, serverLines = [], geomapBlock = null, chLines = [], storageBlock = null, alertingBlock = null }) {
  const ref = sh(BINARY, ["print-reference", "--format", "hcl", "--profile", "local"]);
  if (ref.status !== 0) throw new Error("print-reference failed: " + ref.stderr);
  let t = ref.stdout;
  const set = (key, value, once = true) => {
    const re = new RegExp(`^(\\s*${key}\\s*=\\s*).*$`, "m");
    if (!re.test(t)) throw new Error("key not in the reference: " + key);
    t = t.replace(re, (_, p) => p + value);
    return once;
  };
  set("listen", JSON.stringify(listen));
  set("ops_listen", JSON.stringify(ops));
  // The keys `server.history` and `server.export` are mandatory (13.8): the reference has them with `true`.
  set("history", String(history));
  set("export", String(exportKey));
  // A file needs exactly one primary store (13.10). `editing = false` makes the seed volume a read-only store, with a title, and adds a second,
  // empty volume `scratch` as the primary store. The cases of this mode look at the dashboards of the seed volume, which have no edit and no history.
  if (!editing) {
    if (!scratchVolume) throw new Error("editing = false needs the path of the scratch volume");
    if (!/^\s*primary\s*=\s*true\n/m.test(t)) throw new Error("no primary store in the reference");
    t = t.replace(/^(\s*)primary\s*=\s*true\n/m, (m, a) => `${a}title           = "Transit"\n`);
    t = t.replace(/^\s*history_keep\s*=\s*\d+\n/m, "");
    const re = /^(storage \{[\s\S]*?)^\}/m;
    t = t.replace(re, (m, body) => `${body}\n  volume "scratch" {\n    path            = ${JSON.stringify(scratchVolume)}\n    primary         = true\n    rescan_interval = "1s"\n    history_keep    = 100\n  }\n}`);
  }
  // `readOnlyStore` makes a file with no primary store: the one volume is read-only, `storage.read_only = true` says it, and nothing is recorded
  // (`server.history = false`, C35), so the volume has no `history_keep` (C31).
  if (readOnlyStore) {
    if (!editing) throw new Error("readOnlyStore and editing = false exclude each other");
    t = t.replace(/^(\s*)primary\s*=\s*true\n/m, (m, a) => `${a}title           = "Transit"\n`);
    t = t.replace(/^\s*history_keep\s*=\s*\d+\n/m, "");
    t = t.replace(/^storage \{\n/m, "storage {\n  read_only = true\n\n");
    t = t.replace(/^(\s*history\s*=\s*).*$/m, "$1false");
  }
  // `server.query_inspect` has no line in the reference (its default is `false`): the line is added after `ops_listen` (B46).
  if (queryInspect !== null) {
    if (/^\s*query_inspect\s*=/m.test(t)) throw new Error("query_inspect is already in the reference");
    t = t.replace(/^(\s*)(ops_listen\s*=.*)$/m, (m, a) => `${m}\n${a}query_inspect = ${queryInspect ? "true" : "false"}`);
  }
  // More keys of the block `server` (B101: `repeat_max_per_*`): each line is added after `ops_listen`. A key that the reference has is an error.
  for (const line of serverLines) {
    const key = line.split("=")[0].trim();
    if (new RegExp(`^\\s*${key}\\s*=`, "m").test(t)) throw new Error(`${key} is already in the reference`);
    t = t.replace(/^(\s*)(ops_listen\s*=.*)$/m, (m, a) => `${m}\n${a}${line}`);
  }
  set("path", JSON.stringify(volume));
  set("rescan_interval", JSON.stringify("1s"));
  // A read-only volume (B241): a block `volume "lab"` with a title is added at the end of the block `storage`.
  if (labVolume) {
    const re = /^(storage \{[\s\S]*?)^\}/m;
    if (!re.test(t)) throw new Error("no storage block in the reference");
    t = t.replace(re, (m, body) => `${body}\n  volume "lab" {\n    title           = "Lab"\n    path            = ${JSON.stringify(labVolume)}\n    rescan_interval = "1s"\n  }\n}`);
  }
  set("url", JSON.stringify(chUrl));
  set("user", JSON.stringify(CH_USER));
  set("password_file", JSON.stringify(passwordFile));
  // Another access mode (B23): the block `access { ... }` of the reference is replaced.
  if (accessBlock) {
    const re = /^access \{[\s\S]*?^\}\n/m;
    if (!re.test(t)) throw new Error("no access block in the reference");
    t = t.replace(re, () => accessBlock.trimEnd() + "\n");
  }
  // Remove the `tls` block of the source.
  t = t.replace(/\n[ \t]*tls \{[^}]*\}\n/, "\n");
  if (/\btls\b/.test(t.replace(/#.*$/gm, ""))) throw new Error("the tls block is still in the configuration");
  // A second source that is always down (nothing listens on port 1): B24. The match stops at the end of the block: the
  // block `alerting` of the reference comes after it (29.11).
  const block = t.match(/clickhouse "prod" \{[\s\S]*?\n\}\n?/);
  if (!block) throw new Error("no source block in the reference");
  const down = block[0]
    .replace('clickhouse "prod"', 'clickhouse "zdown"')
    .replace(/label\s*=\s*".*"/, 'label              = "Down"')
    .replace(/url\s*=\s*".*"/, 'url                = "http://127.0.0.1:1"')
    .replace(/connect_timeout\s*=\s*".*"/, 'connect_timeout    = "1s"');
  t = t.trimEnd() + "\n\n" + down;
  // More keys of the block `clickhouse "prod"` only (B218: `adhoc_columns`): each line goes after the first line of the block.
  for (const line of chLines) t = t.replace(/^clickhouse "prod" \{\n/m, (m) => `${m}  ${line}\n`);
  // The mode authzen needs the limit for each subject on each source (11.22).
  if (accessBlock) t = t.replace(/^(\s*)queue_wait(\s*)=\s*(.*)$/gm, (m, a, b, v) => `${m}\n${a}max_concurrent_per_subject = 6`);
  // A PostgreSQL source (B44, B45): the block is added at the end, after the ClickHouse sources.
  if (pgBlock) t = t.trimEnd() + "\n\n" + pgBlock.trimEnd() + "\n";
  // A MongoDB source (B47, B48): the block is added after the other sources.
  if (mongoBlock) t = t.trimEnd() + "\n\n" + mongoBlock.trimEnd() + "\n";
  // A Kafka source (B401, B402): the block is added after the other sources.
  if (kafkaBlock) t = t.trimEnd() + "\n\n" + kafkaBlock.trimEnd() + "\n";
  // A Prometheus source (B510 to B515): the block is added after the other sources.
  if (promBlock) t = t.trimEnd() + "\n\n" + promBlock.trimEnd() + "\n";
  // A Redis source (B550, B551): the block is added after the other sources.
  if (redisBlock) t = t.trimEnd() + "\n\n" + redisBlock.trimEnd() + "\n";
  // A block `geomap` (B227, 13.12c): it goes at the end of the file.
  if (geomapBlock) t = t.trimEnd() + "\n\n" + geomapBlock.trimEnd() + "\n";
  // With `server.history = false` the primary store keeps no earlier version and has no `history_keep` (C31).
  if (!history) t = t.replace(/^\s*history_keep\s*=\s*\d+\n/gm, "");
  // Another block `storage` (B26, B573, B786: a PostgreSQL primary store): it replaces the block of the reference.
  if (storageBlock) {
    const re = /^storage \{[\s\S]*?^\}\n/m;
    if (!re.test(t)) throw new Error("no storage block in the reference");
    t = t.replace(re, () => storageBlock.trimEnd() + "\n");
  }
  // Another block `alerting` (B786: the alert module on): it replaces the block `alerting { enabled = false }` of the reference.
  if (alertingBlock) {
    const re = /^alerting \{[\s\S]*?^\}\n?/m;
    if (!re.test(t)) throw new Error("no alerting block in the reference");
    t = t.replace(re, () => alertingBlock.trimEnd() + "\n");
  }
  return t;
}

/**
 * Start `hune serve` with a volume and a configuration.
 * `name` names the files under target/browser/<name>/.
 */
export async function startServer(name, ch, opts = {}) {
  const dir = join(WORK, name);
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  const volume = join(dir, "volume");
  makeVolume(volume);
  if (opts.prepare) opts.prepare(volume);
  const scratchVolume = (opts.editing ?? true) ? null : join(dir, "scratch");
  if (scratchVolume) mkdirSync(scratchVolume, { recursive: true });
  const labVolume = opts.lab ? join(dir, "lab") : null;
  if (labVolume) {
    makeLabVolume(labVolume);
    if (opts.labPrepare) opts.labPrepare(labVolume);
  }
  const passwordFile = join(dir, "ch-password");
  writeFileSync(passwordFile, CH_PASSWORD + "\n");
  const port = await freePort();
  const opsPort = await freePort();
  const config = makeConfig({
    listen: `127.0.0.1:${port}`,
    ops: `127.0.0.1:${opsPort}`,
    volume,
    labVolume,
    chUrl: ch.url,
    passwordFile,
    editing: opts.editing ?? true,
    scratchVolume,
    readOnlyStore: opts.readOnlyStore ?? false,
    history: opts.readOnlyStore ? false : opts.history ?? true,
    export: opts.export ?? true,
    accessBlock: opts.accessBlock ?? null,
    pgBlock: opts.postgres ? opts.postgres.block : null,
    mongoBlock: opts.mongodb ? opts.mongodb.block : null,
    kafkaBlock: opts.kafka ? opts.kafka.block : null,
    promBlock: opts.prometheus ? opts.prometheus.block : null,
    redisBlock: opts.redis ? opts.redis.block : null,
    geomapBlock: opts.geomapBlock ?? null,
    queryInspect: opts.queryInspect ?? null,
    serverLines: opts.serverLines || [],
    chLines: opts.chLines || [],
    storageBlock: opts.storageBlock ? opts.storageBlock(volume) : null,
    alertingBlock: opts.alertingBlock ?? null,
  });
  const configPath = join(dir, "hune.hcl");
  writeFileSync(configPath, config);
  const check = sh(BINARY, ["check-config", "-c", configPath]);
  if (check.status !== 0) throw new Error("check-config failed: " + check.stdout + check.stderr);
  const logPath = join(dir, "server.log");
  const { openSync } = await import("node:fs");
  let proc = null;
  let exited = null;
  const launch = () => {
    const fd = openSync(logPath, "a");
    exited = null;
    const child = spawn(BINARY, ["serve", "-c", configPath], { stdio: ["ignore", fd, fd], env: {}, detached: true });
    child.on("exit", (code, sig) => {
      if (child === proc) exited = { code, sig };
    });
    proc = child;
    server.proc = child;
  };
  const waitReady = async () => {
    for (let i = 0; i < 150; i++) {
      if (exited) throw new Error(`server exited at start: ${JSON.stringify(exited)}\n${server.log().slice(-1500)}`);
      try {
        const r = await fetch(server.opsOrigin + "/readyz");
        if (r.status === 200) return;
      } catch {
        // not listening yet
      }
      await sleep(100);
    }
    server.killNow();
    throw new Error("/readyz did not answer 200\n" + server.log().slice(-1500));
  };
  const server = {
    name,
    dir,
    volume,
    logPath,
    configPath,
    origin: `http://127.0.0.1:${port}`,
    opsOrigin: `http://127.0.0.1:${opsPort}`,
    proc: null,
    // Hune serves from the root (6.1). A server behind the strip proxy has another origin and a prefix (lib/prefix.mjs).
    get url() {
      return server.origin + "/";
    },
    async stop() {
      if (!proc) return null;
      if (exited) return exited;
      proc.kill("SIGTERM");
      for (let i = 0; i < 100 && !exited; i++) await sleep(100);
      if (!exited) {
        proc.kill("SIGKILL");
        for (let i = 0; i < 20 && !exited; i++) await sleep(100);
      }
      return exited;
    },
    /** Start again on the same volume and configuration (after stop). */
    async restart() {
      launch();
      await waitReady();
    },
    killNow() {
      try {
        process.kill(-proc.pid, "SIGKILL");
      } catch {
        // ignore
      }
    },
    log() {
      return readFileSync(logPath, "utf8");
    },
  };
  launch();
  await waitReady();
  return server;
}

/** The JSON API of a server for the setup and the checks of the cases. */
export function api(server) {
  const base = server.url;
  const uuid = () => crypto.randomUUID();
  async function call(method, path, { body, headers = {}, raw = false } = {}) {
    const h = { ...headers };
    let payload;
    if (body !== undefined) {
      h["Content-Type"] = "application/json";
      payload = typeof body === "string" ? body : JSON.stringify(body);
    }
    const res = await fetch(base + path, { method, headers: h, body: payload });
    const text = await res.text();
    let json = null;
    if (!raw) {
      try {
        json = JSON.parse(text);
      } catch {
        json = null;
      }
    }
    return { status: res.status, headers: res.headers, text, json, etag: (res.headers.get("etag") || "").replaceAll('"', "") };
  }
  return {
    call,
    uuid,
    get: (path) => call("GET", path),
    session: () => call("GET", "api/session"),
    dashboard: (uid) => call("GET", `api/dashboards/${uid}`),
    download: (uid) => call("GET", `api/dashboards/${uid}?download=true`, { raw: true }),
    history: (uid) => call("GET", `api/dashboards/${uid}/history`),
    list: () => call("GET", "api/dashboards?limit=500"),
    create: (folder, document, message = "") =>
      call("POST", "api/dashboards", { body: { folder, message, document }, headers: { "Idempotency-Key": uuid() } }),
    save: (uid, etag, document, message = "") =>
      call("PUT", `api/dashboards/${uid}`, { body: { message, document }, headers: { "If-Match": `"${etag}"`, "Idempotency-Key": uuid() } }),
    del: (uid, etag) => call("DELETE", `api/dashboards/${uid}`, { headers: { "If-Match": `"${etag}"`, "Idempotency-Key": uuid() } }),
    createFolder: (id, title) => call("POST", "api/folders", { body: { id, title } }),
  };
}

/** A copy of the seed dashboard under another uid and title, as an object. */
export function seedDocument(uid, title = null) {
  const d = JSON.parse(seedDashboardText());
  d.uid = uid;
  if (title) d.title = title;
  return d;
}

export { cpSync };
