// SPDX-License-Identifier: MIT OR Apache-2.0
// Driver of the alert load test (32.13, AL-L01 to AL-L04). `tests/load/alerting.sh` starts the containers and the server, then runs one
// scenario with this driver.
//
// Scenarios:
//   main       1,000 alerts, 10 series each, 100 of them firing. The viewers of 16.16 load the dashboard `load45` for the whole steady state,
//              after a reference run of the same viewers with no alert (AL-L03).
//   step250, step500, step1000   the same alerts, 250, 500 and 1,000, with no viewer.
//   burst      1,000 alerts that are all OK, then one insert makes all of them breach (T175).
//   series100  1,000 alerts with 100 series each, 100 of them firing.
//   series1000 1,000 alerts with 1,000 series each (`alerting.max_series` of the reference), 100 of them firing. It finds the bound of one lock session.
//   ref30      the same alerts with `every` = `"30s"`: the reference load of 26.9 (A = 1,000, S = 1,000, E = 30 s, so 33,333 value rows each second).
// Each alert has one query of the format `time_series` on the ClickHouse table `analytics.alert_metric`, a Reduce (`last`) and a Threshold
// (`above 55`), `every` = `"1m"`, and one escalation step with the two fake channels.
//
// Use: node tests/load/alerting.mjs --scenario NAME --hune URL --ops URL --clickhouse URL --ch-admin-user U --ch-admin-password P
//        --ch-password-file F --pid PID --pg-container NAME --database NAME --fake-port N --out DIR [--duration S] [--warmup S] [--noalert S]
//        [--viewers N] [--refresh S] [--pg-log 0|1]
// Output: DIR/NAME.json (all numbers), DIR/NAME.txt (the report). Exit code 0 on pass, 1 on fail, 2 for a set-up error.
import http from "node:http";
import { spawn, spawnSync } from "node:child_process";
import { createInterface } from "node:readline";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { performance } from "node:perf_hooks";
import { createHash, randomUUID } from "node:crypto";

const HERE = dirname(fileURLToPath(import.meta.url));
const SCENARIOS = {
  main: { alerts: 1000, series: 10, fire: 100, viewers: true },
  step250: { alerts: 250, series: 10, fire: 25, viewers: false },
  step500: { alerts: 500, series: 10, fire: 50, viewers: false },
  step1000: { alerts: 1000, series: 10, fire: 100, viewers: false },
  burst: { alerts: 1000, series: 10, fire: 0, viewers: false, flip: true },
  series100: { alerts: 1000, series: 100, fire: 100, viewers: false },
  series1000: { alerts: 1000, series: 1000, fire: 100, viewers: false },
  ref30: { alerts: 1000, series: 1000, fire: 100, viewers: false, every: 30 },
};
const MAX_CONCURRENT_EVALUATIONS = 8; // the key in the configuration of alerting-config.mjs
const LIMITS = { lagP95S: 5, writeP95S: 1, panelOverheadMs: 50, memGrowthPct: 5, listP95Ms: 500 };

const OPTIONS = ["scenario", "hune", "ops", "clickhouse", "ch-admin-user", "ch-admin-password", "ch-password-file", "pid", "pg-container", "database", "fake-port", "out", "duration", "warmup", "noalert", "viewers", "refresh", "pg-log"];
const opt = {};
{
  const argv = process.argv.slice(2);
  for (let i = 0; i < argv.length; i += 2) {
    const name = argv[i].replace(/^--/, "");
    if (!OPTIONS.includes(name) || argv[i + 1] === undefined) {
      console.error(`alerting.mjs: bad argument ${argv[i]}`);
      process.exit(2);
    }
    opt[name] = argv[i + 1];
  }
  for (const n of OPTIONS) {
    if (opt[n] === undefined) {
      console.error(`alerting.mjs: --${n} is necessary`);
      process.exit(2);
    }
  }
}
const scenario = SCENARIOS[opt.scenario];
if (!scenario) {
  console.error(`alerting.mjs: unknown scenario ${opt.scenario}`);
  process.exit(2);
}
const EVERY_S = scenario.every ?? 60;
const steadyS = Number(opt.duration);
const warmupS = Number(opt.warmup);
const noalertS = Number(opt.noalert);
const pid = Number(opt.pid);
const pgLog = opt["pg-log"] === "1";

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const log = (...a) => console.log(new Date().toISOString().slice(11, 19), ...a);

// ---- Small helpers ---------------------------------------------------------------------------------------

function percentile(values, p) {
  if (values.length === 0) return NaN;
  const s = [...values].sort((a, b) => a - b);
  return s[Math.max(1, Math.ceil((p / 100) * s.length)) - 1];
}
const f = (x, d = 2) => (Number.isFinite(x) ? x.toFixed(d) : "n/a");

async function hune(method, path, { body, headers = {}, base = opt.hune } = {}) {
  const t0 = performance.now();
  const res = await fetch(`${base}${path}`, {
    method,
    headers: body === undefined ? headers : { "content-type": "application/json", ...headers },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const text = await res.text();
  return { status: res.status, text, ms: performance.now() - t0 };
}

async function ch(sql, body) {
  const url = `${opt.clickhouse}/?${new URLSearchParams({ query: sql })}`;
  const res = await fetch(url, { method: "POST", headers: { "x-clickhouse-user": opt["ch-admin-user"], "x-clickhouse-key": opt["ch-admin-password"] }, body });
  const text = await res.text();
  if (res.status !== 200) throw new Error(`ClickHouse ${res.status}: ${text.slice(0, 300)}`);
  return text;
}

// ---- Prometheus text -------------------------------------------------------------------------------------

/** Parse the text of /metrics into a Map from `name{labels}` (labels as written) to a number. */
function parseMetrics(text) {
  const m = new Map();
  for (const line of text.split("\n")) {
    if (line === "" || line[0] === "#") continue;
    const i = line.lastIndexOf(" ");
    if (i < 0) continue;
    m.set(line.slice(0, i), Number(line.slice(i + 1)));
  }
  return m;
}

async function scrape() {
  const r = await hune("GET", "/metrics", { base: opt.ops });
  if (r.status !== 200) throw new Error(`/metrics: ${r.status}`);
  return parseMetrics(r.text);
}

/** The buckets of a histogram, summed over its labels except `le`, as sorted `[le, cumulative]`. */
function buckets(m, name) {
  const sums = new Map();
  const prefix = `${name}_bucket{`;
  for (const [k, v] of m) {
    if (!k.startsWith(prefix)) continue;
    const mm = /le="([^"]+)"/.exec(k);
    if (!mm) continue;
    const le = mm[1] === "+Inf" ? Infinity : Number(mm[1]);
    sums.set(le, (sums.get(le) ?? 0) + v);
  }
  return [...sums].sort((x, y) => x[0] - y[0]);
}

/** The percentile of the observations between two scrapes: the upper bound of the bucket (a histogram gives no more). */
function histogramPercentile(m0, m1, name, p) {
  const b0 = buckets(m0, name);
  const b1 = buckets(m1, name);
  if (b1.length === 0) return { n: 0, p: NaN, bound: NaN };
  const delta = b1.map(([le, v], i) => [le, v - (b0[i] ? b0[i][1] : 0)]);
  const total = delta[delta.length - 1][1];
  if (total <= 0) return { n: 0, p: NaN, bound: NaN };
  const want = Math.ceil((p / 100) * total);
  let prev = 0;
  for (const [le, v] of delta) {
    if (v >= want) return { n: total, p: le, lower: prev };
    prev = le;
  }
  return { n: total, p: Infinity, lower: prev };
}

/** The sum of the series `name` and `name{...}`, by prefix on the key. */
function sumOf(m, name) {
  let s = 0;
  for (const [k, v] of m) if (k === name || k.startsWith(`${name}{`)) s += v;
  return s;
}

// ---- Fake receivers of the channels ----------------------------------------------------------------------

function startFake(port) {
  const counts = { portal: 0, webhook: 0, other: 0 };
  const times = [];
  const server = http.createServer((req, res) => {
    req.resume();
    req.on("end", () => {
      let reply = { status: 404, body: "{}" };
      if (req.url.startsWith("/api/v1/alerts")) {
        counts.portal += 1;
        reply = { status: 201, body: '{"targets":1}' };
      } else if (req.url.startsWith("/hooks/billing")) {
        counts.webhook += 1;
        reply = { status: 200, body: "{}" };
      } else counts.other += 1;
      times.push(Date.now());
      res.writeHead(reply.status, { "content-type": "application/json", "content-length": Buffer.byteLength(reply.body) });
      res.end(reply.body);
    });
  });
  return new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(port, "127.0.0.1", () => resolve({ counts, times, stop: () => new Promise((r) => { server.closeAllConnections?.(); server.close(r); }) }));
  });
}

// ---- The data and the alerts -----------------------------------------------------------------------------

const metricName = (i) => `a${i}`;

/**
 * The value of the series k of S: from 0 to 10 for an alert that does not fire, so no series passes the threshold 55. An alert that fires has
 * 50 more, so the upper half of its series is above the threshold (S = 10: the series 6 to 9).
 */
const valueOf = (firing, k, series) => (k * 10) / series + (firing ? 50 : 0);

async function insertValues(alerts, series, fireOf) {
  const rows = [];
  for (let i = 0; i < alerts; i += 1) {
    for (let k = 0; k < series; k += 1) rows.push(JSON.stringify({ name: metricName(i), host: `h${String(k).padStart(3, "0")}`, value: valueOf(fireOf(i), k, series) }));
  }
  await ch("INSERT INTO analytics.alert_metric (name, host, value) FORMAT JSONEachRow", rows.join("\n") + "\n");
  return rows.length;
}

function alertDoc(i) {
  const sql = `SELECT now64(3) AS t, host, argMax(value, at) AS value FROM analytics.alert_metric WHERE name = '${metricName(i)}' GROUP BY host ORDER BY host`;
  return {
    format_version: 1,
    uid: `load-${i}`,
    title: `Load alert ${i}`,
    enabled: true,
    unit: "none",
    every: EVERY_S === 60 ? "1m" : `${EVERY_S}s`,
    queries: [{ ref: "A", source: "prod", format: "time_series", sql: [sql], time_from: "now-5m", min_interval: null, max_data_points: 10000 }],
    expressions: [
      { ref: "B", kind: "reduce", input: "A", function: "last", mode: "drop_non_numeric" },
      { ref: "C", kind: "threshold", input: "B", steps: [{ severity: "critical", is: "above", values: [55] }] },
    ],
    condition: "C",
    fire_after: null,
    keep_firing_for: null,
    if_no_data: "error",
    if_error: "error",
    notify: [{ after: "0m", channels: ["portal-oncall", "billing-webhook"] }],
  };
}

async function createAlerts(n) {
  const r = await hune("POST", "/api/folders", { body: { id: "alert-load", title: "Alert load" } });
  if (r.status !== 201 && r.status !== 200) throw new Error(`POST /api/folders: ${r.status} ${r.text.slice(0, 300)}`);
  let next = 0;
  let failed = null;
  const t0 = performance.now();
  const worker = async () => {
    while (next < n && !failed) {
      const i = next++;
      const res = await hune("POST", "/api/alerts", { body: { folder: "alert-load", message: "", document: alertDoc(i) }, headers: { "idempotency-key": randomUUID() } });
      if (res.status !== 201 && res.status !== 200) failed = `POST /api/alerts (alert ${i}): ${res.status} ${res.text.slice(0, 600)}`;
    }
  };
  await Promise.all(Array.from({ length: 8 }, worker));
  if (failed) throw new Error(failed);
  return (performance.now() - t0) / 1000;
}

// ---- PostgreSQL ------------------------------------------------------------------------------------------

function psql(sql, { sep = "|" } = {}) {
  const r = spawnSync("docker", ["exec", opt["pg-container"], "psql", "-h", "127.0.0.1", "-U", "postgres", "-d", opt.database, "-v", "ON_ERROR_STOP=1", "-tA", "-F", sep, "-c", sql], { encoding: "utf8", maxBuffer: 1 << 28 });
  if (r.status !== 0) throw new Error(`psql: ${r.stderr.slice(0, 300)}`);
  return r.stdout.trim();
}

const PG_STATS_SQL = `SELECT 'T', relname, n_tup_ins, n_tup_upd, n_tup_del FROM pg_stat_user_tables WHERE relname LIKE 'hune_alert%' ORDER BY relname;
SELECT 'A', coalesce(nullif(application_name, ''), '-'), state, count(*) FROM pg_stat_activity WHERE datname = current_database() GROUP BY 1, 2, 3 ORDER BY 2, 3;
SELECT 'X', xact_commit, xact_rollback, extract(epoch from now()) FROM pg_stat_database WHERE datname = current_database();`;

function pgStats() {
  const r = spawnSync("docker", ["exec", "-i", opt["pg-container"], "psql", "-h", "127.0.0.1", "-U", "postgres", "-d", opt.database, "-v", "ON_ERROR_STOP=1", "-tA", "-F", "|", "-f", "-"], { input: PG_STATS_SQL, encoding: "utf8" });
  if (r.status !== 0) return null;
  const tables = {};
  const activity = {};
  let xact = null;
  for (const line of r.stdout.split("\n")) {
    const c = line.split("|");
    if (c[0] === "T") tables[c[1]] = { ins: Number(c[2]), upd: Number(c[3]), del: Number(c[4]) };
    else if (c[0] === "A") activity[`${c[1]}/${c[2]}`] = Number(c[3]);
    else if (c[0] === "X") xact = { commit: Number(c[1]), rollback: Number(c[2]) };
  }
  return { at: Date.now(), tables, activity, xact };
}

// ---- The time of a write of a run, from the log of PostgreSQL --------------------------------------------

/** The log has `log_min_duration_statement = 0` and the prefix `%m_[%p]_%a_`. A transaction of the lock session is from its BEGIN to its COMMIT. */
async function writeTimes(fromMs, toMs) {
  const child = spawn("docker", ["logs", opt["pg-container"]], { stdio: ["ignore", "pipe", "pipe"] });
  const rl = createInterface({ input: child.stderr });
  const head = /^(\d{4}-\d\d-\d\d \d\d:\d\d:\d\d\.\d+) (\S+)_\[(\d+)\]_(.*?)_(?:LOG|DETAIL|STATEMENT):\s+(.*)$/;
  const runTx = [];
  const otherTx = [];
  const open = new Map(); // pid -> { start, isRun }
  let last = null;
  const durRe = /^duration: ([\d.]+) ms\s+(?:statement|execute [^:]*|parse [^:]*|bind [^:]*): (.*)$/s;
  let lines = 0;
  for await (const line of rl) {
    lines += 1;
    const m = head.exec(line);
    if (!m) {
      if (last && last.tx && /hune_alert_run_log/.test(line)) last.tx.isRun = true;
      continue;
    }
    if (m[4] !== "hune-alerting") {
      last = null;
      continue;
    }
    const d = durRe.exec(m[5]);
    if (!d) {
      last = null;
      continue;
    }
    const ts = Date.parse(m[1].replace(" ", "T") + "Z");
    const dur = Number(d[1]);
    const text = d[2];
    const key = m[3];
    last = null;
    const stmt = text.trim().toUpperCase();
    if (stmt === "BEGIN" || stmt.startsWith("BEGIN ") || stmt.startsWith("START TRANSACTION")) {
      open.set(key, { start: ts - dur, isRun: false, rows: 0 });
    } else if (stmt === "COMMIT" || stmt === "ROLLBACK") {
      const tx = open.get(key);
      open.delete(key);
      if (tx && stmt === "COMMIT" && tx.start >= fromMs && ts <= toMs) (tx.isRun ? runTx : otherTx).push(ts - tx.start);
    } else {
      const tx = open.get(key);
      if (tx && /hune_alert_run_log/.test(text)) tx.isRun = true;
      last = { tx };
    }
  }
  child.stdout.resume();
  return { lines, run: runTx, other: otherTx };
}

// ---- Viewers (16.16) --------------------------------------------------------------------------------------

function startViewers(label, durationS) {
  const args = [
    join(HERE, "dashboard.mjs"), "--hune", opt.hune, "--clickhouse", opt.clickhouse, "--pid", String(pid), "--out", opt.out, "--label", label,
    "--viewers", opt.viewers, "--refresh", opt.refresh, "--duration", String(Math.max(30, Math.round(durationS))), "--baseline-duration", "30",
    "--ch-password-file", opt["ch-password-file"],
  ];
  const child = spawn(process.execPath, args, { stdio: ["ignore", "pipe", "pipe"] });
  let out = "";
  child.stdout.on("data", (c) => (out += c));
  child.stderr.on("data", (c) => (out += c));
  const done = new Promise((resolve) => child.on("exit", () => resolve(out)));
  return { child, done, label };
}

function readViewers(label) {
  try {
    const j = JSON.parse(readFileSync(join(opt.out, `${label}.json`), "utf8"));
    return { n: j.hune.n, p50: j.hune.p50, p95: j.hune.p95, p99: j.hune.p99, errors: j.hune.errors, direct_p95: j.baseline.p95, loads: j.hune.page_loads };
  } catch {
    return null;
  }
}

// ---- The run ---------------------------------------------------------------------------------------------

function rssKb() {
  try {
    return Number(/^VmRSS:\s+(\d+) kB/m.exec(readFileSync(`/proc/${pid}/status`, "utf8"))[1]);
  } catch {
    return null;
  }
}

async function main() {
  mkdirSync(opt.out, { recursive: true });
  const cores = Number(spawnSync("nproc", { encoding: "utf8" }).stdout.trim());
  const loadBefore = readFileSync("/proc/loadavg", "utf8").split(" ").slice(0, 3).join(" ");
  log(`scenario ${opt.scenario}: ${scenario.alerts} alerts, ${scenario.series} series, ${scenario.fire} firing, steady ${steadyS} s, warm-up ${warmupS} s; host ${cores} cores, load ${loadBefore}`);

  // The leader.
  for (let i = 0; i < 60; i += 1) {
    const m = await scrape().catch(() => null);
    if (m && m.get("hune_alert_leader") === 1) break;
    if (i === 59) throw new Error("the pod is not the leader after 60 s");
    await sleep(1000);
  }
  const fake = await startFake(Number(opt["fake-port"]));

  await ch("CREATE TABLE IF NOT EXISTS analytics.alert_metric (name String, host String, value Float64, at DateTime64(6) DEFAULT now64(6)) ENGINE = MergeTree ORDER BY (name, host, at)");
  await ch("TRUNCATE TABLE analytics.alert_metric");
  const fireOf = (i) => i < scenario.fire;
  const rows = await insertValues(scenario.alerts, scenario.series, fireOf);
  log(`inserted ${rows} metric rows`);

  // The reference run of the viewers with no alert.
  let reference = null;
  if (scenario.viewers && noalertS > 0) {
    log(`reference run of ${opt.viewers} viewers with no alert, ${noalertS} s`);
    const v = startViewers("viewers-noalert", noalertS);
    await v.done;
    reference = readViewers("viewers-noalert");
    log(`reference: ${JSON.stringify(reference)}`);
  }

  const createS = await createAlerts(scenario.alerts);
  const tCreated = Date.now();
  log(`created ${scenario.alerts} alerts in ${f(createS, 1)} s (${f(scenario.alerts / createS, 1)} per second)`);

  // Warm-up.
  log(`warm-up ${warmupS} s`);
  await sleep(warmupS * 1000);

  // The steady state starts here.
  const t0 = Date.now();
  const m0 = await scrape();
  const pg0 = pgStats();
  const rssStart = rssKb();
  const fake0 = { ...fake.counts };
  const series = { flight: [], inFlight: [], rss: [], list: [], pending: [], oldestPending: [], incidents: [], pgActivity: [], lagMax: [] };
  const samples = [];
  let stop = false;
  const viewersRun = scenario.viewers ? startViewers("viewers-alerts", steadyS - 45) : null;

  const fast = (async () => {
    while (!stop) {
      const t = Date.now();
      try {
        const m = await scrape();
        series.inFlight.push([t, m.get("hune_alert_runs_in_flight") ?? 0]);
        series.pending.push([t, m.get("hune_alert_outbox_pending") ?? 0]);
        series.oldestPending.push([t, m.get("hune_alert_outbox_oldest_pending_seconds") ?? 0]);
        series.incidents.push([t, m.get('hune_alert_incidents_open{kind="firing"}') ?? 0]);
        const r = rssKb();
        if (r !== null) series.rss.push([t, r]);
      } catch (e) {
        log(`scrape failed: ${e.message}`);
      }
      await sleep(Math.max(0, 1000 - (Date.now() - t)));
    }
  })();
  const flight = (async () => {
    // The runs are short: a sample each second misses them. Sample the gauge each 250 ms.
    while (!stop) {
      const t = Date.now();
      try {
        const r = await hune("GET", "/metrics", { base: opt.ops });
        const mm = /^hune_alert_runs_in_flight (\S+)$/m.exec(r.text);
        if (mm) series.flight.push([t, Number(mm[1])]);
      } catch {
        // the next sample tries again
      }
      await sleep(Math.max(0, 250 - (Date.now() - t)));
    }
  })();
  const listing = (async () => {
    while (!stop) {
      const t = Date.now();
      const r = await hune("GET", "/api/alerts?limit=500").catch(() => null);
      if (r) series.list.push([t, r.ms, r.status, r.text.length]);
      await sleep(Math.max(0, 5000 - (Date.now() - t)));
    }
  })();
  const pgLoop = (async () => {
    while (!stop) {
      const t = Date.now();
      const s = pgStats();
      if (s) samples.push(s);
      await sleep(Math.max(0, 10000 - (Date.now() - t)));
    }
  })();

  let flip = null;
  if (scenario.flip) {
    // T175: all alerts breach at one time. One insert gives each metric newer rows above the threshold.
    await sleep(Math.min(60, steadyS / 4) * 1000);
    const tf = Date.now();
    await insertValues(scenario.alerts, scenario.series, () => true);
    log(`flipped ${scenario.alerts} alerts to breach`);
    flip = { at: tf };
  }

  const end = t0 + steadyS * 1000;
  while (Date.now() < end) {
    await sleep(Math.min(30000, Math.max(0, end - Date.now())));
    const m = await scrape().catch(() => null);
    if (m) log(`in_flight ${m.get("hune_alert_runs_in_flight")}, incidents ${m.get('hune_alert_incidents_open{kind="firing"}')}, pending ${m.get("hune_alert_outbox_pending")}, rss ${rssKb()} kB, fake ${fake.counts.portal + fake.counts.webhook}`);
  }
  const t1 = Date.now();
  const m1 = await scrape();
  const pg1 = pgStats();
  stop = true;
  await Promise.all([fast, flight, listing, pgLoop]);
  let viewersLog = "";
  if (viewersRun) {
    viewersLog = await Promise.race([viewersRun.done, sleep(120000).then(() => "viewers did not end: killed")]);
    viewersRun.child.kill("SIGTERM");
  }

  // ---- Numbers ----
  const windowS = (t1 - t0) / 1000;
  const lag = histogramPercentile(m0, m1, "hune_alert_run_lag_seconds", 95);
  const lag50 = histogramPercentile(m0, m1, "hune_alert_run_lag_seconds", 50);
  const lag99 = histogramPercentile(m0, m1, "hune_alert_run_lag_seconds", 99);
  const dur95 = histogramPercentile(m0, m1, "hune_alert_run_duration_seconds", 95);
  const runs = sumOf(m1, "hune_alert_runs_total") - sumOf(m0, "hune_alert_runs_total");
  const expectedRuns = (scenario.alerts * windowS) / EVERY_S;
  const flightAll = [...series.flight, ...series.inFlight].map((x) => x[1]);
  const maxInFlight = Math.max(...flightAll);
  const meanInFlight = series.flight.reduce((a, x) => a + x[1], 0) / (series.flight.length || 1);
  // Little's law: the mean number of slots in use is the run rate times the mean time that a run holds a slot (query, compute and write).
  const meanSlotS = runs > 0 ? meanInFlight / (runs / ((t1 - t0) / 1000)) : NaN;
  const failures = (m1.get("hune_alert_state_write_failures_total") ?? 0) - (m0.get("hune_alert_state_write_failures_total") ?? 0);
  const clockSkew = sumOf(m1, "hune_alert_clock_skew_total") - sumOf(m0, "hune_alert_clock_skew_total");

  // Skipped due times: the gaps between two runs of one alert in the run log. A run at the grid gives a gap of `every`; two gaps mean a skip.
  const gaps = psql(`WITH r AS (SELECT uid, run_at, lag(run_at) OVER (PARTITION BY uid ORDER BY run_at) AS p FROM hune_alert_run_log WHERE run_at >= to_timestamp(${t0 / 1000}) AND run_at < to_timestamp(${t1 / 1000}))
    SELECT count(*), count(*) FILTER (WHERE run_at - p > interval '${Math.round(EVERY_S * 1.5)} seconds'), coalesce(max(extract(epoch from run_at - p)), 0), count(DISTINCT uid) FROM r WHERE p IS NOT NULL`).split("|").map(Number);
  const [gapPairs, skipped, maxGapS, aliveAlerts] = gaps;

  // The lag of each run after the first run of its alert, exact: the run log holds the start time t of each run, and the grid of 26.11 rule 5
  // gives next_run_at as offset + k x every, with the offset = the first 8 bytes of SHA-256(uid) modulo every. The lag is (t - offset) modulo
  // every. It is valid when no run is late by `every` or more: then it wraps, and the histogram bound of the report is the figure to read.
  const lagRows = psql(`SELECT uid, (extract(epoch from run_at) * 1000)::bigint FROM (SELECT uid, run_at, row_number() OVER (PARTITION BY uid ORDER BY run_at) AS n FROM hune_alert_run_log) r WHERE n > 1 AND run_at >= to_timestamp(${t0 / 1000}) AND run_at < to_timestamp(${t1 / 1000})`).split("\n").filter(Boolean);
  writeFileSync(join(opt.out, "run_log.txt"), lagRows.join("\n") + "\n");
  const offsets = new Map();
  const lagsMs = [];
  for (const row of lagRows) {
    const [uid, ms] = row.split("|");
    if (!offsets.has(uid)) offsets.set(uid, Number(BigInt("0x" + createHash("sha256").update(uid).digest("hex").slice(0, 16)) % BigInt(EVERY_S * 1000)));
    lagsMs.push((((Number(ms) - offsets.get(uid)) % (EVERY_S * 1000)) + EVERY_S * 1000) % (EVERY_S * 1000));
  }
  const lagExact = { n: lagsMs.length, p50_s: percentile(lagsMs, 50) / 1000, p95_s: percentile(lagsMs, 95) / 1000, p99_s: percentile(lagsMs, 99) / 1000, max_s: Math.max(...lagsMs, 0) / 1000 };

  // Rows written each second for each table.
  const tables = {};
  if (pg0 && pg1) {
    const dt = (pg1.at - pg0.at) / 1000;
    for (const name of Object.keys(pg1.tables)) {
      const a = pg0.tables[name] ?? { ins: 0, upd: 0, del: 0 };
      const b = pg1.tables[name];
      let peak = 0;
      for (let i = 1; i < samples.length; i += 1) {
        const x = samples[i - 1].tables[name] ?? { ins: 0, upd: 0, del: 0 };
        const y = samples[i].tables[name] ?? { ins: 0, upd: 0, del: 0 };
        const span = (samples[i].at - samples[i - 1].at) / 1000;
        if (span > 0) peak = Math.max(peak, (y.ins + y.upd + y.del - x.ins - x.upd - x.del) / span);
      }
      tables[name] = { ins_s: (b.ins - a.ins) / dt, upd_s: (b.upd - a.upd) / dt, del_s: (b.del - a.del) / dt, peak_total_s: peak };
    }
  }
  const totalRowsS = Object.values(tables).reduce((s, t) => s + t.ins_s + t.upd_s + t.del_s, 0);
  const xactS = pg0 && pg1 ? (pg1.xact.commit - pg0.xact.commit) / ((pg1.at - pg0.at) / 1000) : NaN;

  // The use of the pool: the connections of PostgreSQL by state, over the samples.
  const poolActive = [];
  const poolTotal = [];
  const lockActive = [];
  for (const s of samples) {
    let active = 0;
    let total = 0;
    let lock = 0;
    for (const [k, v] of Object.entries(s.activity)) {
      const [app, state] = k.split("/");
      if (app === "hune-alerting") {
        if (state === "active") lock += v;
      } else if (app.startsWith("hune")) {
        total += v;
        if (state === "active") active += v;
      }
    }
    poolActive.push(active);
    poolTotal.push(total);
    lockActive.push(lock);
  }
  const lockBusy = lockActive.length ? lockActive.reduce((a, b) => a + b, 0) / lockActive.length : NaN;

  // The write of a run.
  let write = null;
  if (pgLog) {
    const w = await writeTimes(t0, t1);
    write = {
      log_lines: w.lines,
      runs: w.run.length,
      run_p50_ms: percentile(w.run, 50),
      run_p95_ms: percentile(w.run, 95),
      run_p99_ms: percentile(w.run, 99),
      run_max_ms: Math.max(...w.run, 0),
      other_n: w.other.length,
      other_p95_ms: percentile(w.other, 95),
    };
  }

  // The panel query of the viewers.
  const viewers = viewersRun ? readViewers("viewers-alerts") : null;

  // The listing.
  const listMs = series.list.filter((x) => x[0] >= t0 && x[2] === 200).map((x) => x[1]);
  const listBad = series.list.filter((x) => x[2] !== 200).length;

  // The memory: the last 20 minutes (or the whole steady state when it is shorter).
  const tailS = Math.min(1200, windowS);
  const tail = series.rss.filter((x) => x[0] >= t1 - tailS * 1000);
  const mean = (a) => a.reduce((s, x) => s + x[1], 0) / (a.length || 1);
  const head60 = tail.filter((x) => x[0] < t1 - tailS * 1000 + 60000);
  const last60 = tail.filter((x) => x[0] >= t1 - 60000);
  const memGrowth = ((mean(last60) - mean(head60)) / mean(head60)) * 100;
  const rssSlopeKbPerMin = (() => {
    if (tail.length < 2) return NaN;
    const x0 = tail[0][0];
    const xs = tail.map((p) => (p[0] - x0) / 60000);
    const ys = tail.map((p) => p[1]);
    const mx = xs.reduce((a, b) => a + b, 0) / xs.length;
    const my = ys.reduce((a, b) => a + b, 0) / ys.length;
    return xs.reduce((s, x, i) => s + (x - mx) * (ys[i] - my), 0) / xs.reduce((s, x) => s + (x - mx) ** 2, 0);
  })();

  // The burst.
  let burst = null;
  if (flip) {
    const opened = series.incidents.find((x) => x[0] >= flip.at && x[1] >= scenario.alerts);
    const want = scenario.alerts * 2;
    const delivered = fake.times.length >= want + 0 ? fake.times[want - 1] : null;
    burst = {
      time_to_all_incidents_s: opened ? (opened[0] - flip.at) / 1000 : null,
      time_to_all_sends_s: delivered ? (delivered - flip.at) / 1000 : null,
      sends: fake.counts.portal + fake.counts.webhook - fake0.portal - fake0.webhook,
      peak_pending: Math.max(...series.pending.map((x) => x[1])),
      peak_oldest_pending_s: Math.max(...series.oldestPending.map((x) => x[1])),
    };
  }

  const diskKb = psql("SELECT pg_database_size(current_database()) / 1024");
  const loadAfter = readFileSync("/proc/loadavg", "utf8").split(" ").slice(0, 3).join(" ");
  const tablesSize = psql("SELECT relname, (xpath('/row/c/text()', query_to_xml(format('SELECT count(*) AS c FROM %I.%I', schemaname, relname), false, true, '')))[1]::text FROM pg_stat_user_tables WHERE relname LIKE 'hune_alert%' ORDER BY relname").split("\n").map((l) => l.split("|"));

  const criteria = {
    "AL-L01 lag p95": lag.p <= LIMITS.lagP95S,
    "AL-L01 no skipped due time": skipped === 0 && aliveAlerts === scenario.alerts,
    "AL-L01 in flight within key": maxInFlight <= MAX_CONCURRENT_EVALUATIONS,
    "AL-L02 write p95": write ? write.run_p95_ms / 1000 <= LIMITS.writeP95S : null,
    "AL-L04 list p95": percentile(listMs, 95) <= LIMITS.listP95Ms && listBad === 0,
  };
  if (scenario.viewers) {
    criteria["AL-L03 panel p95"] = viewers && reference ? viewers.p95 - reference.p95 <= LIMITS.panelOverheadMs && viewers.errors === 0 : null;
    criteria["AL-L03 memory"] = memGrowth < LIMITS.memGrowthPct;
  }
  const pass = Object.values(criteria).every((v) => v === true);

  const result = {
    scenario: opt.scenario,
    host: { cores, load_before: loadBefore, load_after: loadAfter },
    params: { ...scenario, steady_s: steadyS, warmup_s: warmupS, window_s: windowS, every_s: EVERY_S, max_concurrent_evaluations: MAX_CONCURRENT_EVALUATIONS, metric_rows: rows },
    create: { seconds: createS, per_second: scenario.alerts / createS, at: tCreated },
    al_l01: {
      lag_exact: lagExact, mean_in_flight: meanInFlight, mean_slot_s: meanSlotS, lag_buckets: Object.fromEntries(buckets(m1, "hune_alert_run_lag_seconds").map(([le, v], i) => [le, v - (buckets(m0, "hune_alert_run_lag_seconds")[i]?.[1] ?? 0)])),
      lag_p50_s_bound: lag50.p, lag_p95_s_bound: lag.p, lag_p95_lower_s: lag.lower, lag_p99_s_bound: lag99.p, lag_n: lag.n,
      run_duration_p95_s_bound: dur95.p, runs, expected_runs: expectedRuns, run_gap_pairs: gapPairs, skipped_due_times: skipped, max_gap_s: maxGapS,
      alerts_with_runs: aliveAlerts, max_in_flight: maxInFlight, state_write_failures: failures, clock_skew: clockSkew,
    },
    al_l02: { rows_per_second_by_table: tables, total_rows_per_second: totalRowsS, commits_per_second: xactS, pool_active_mean: poolActive.length ? poolActive.reduce((a, b) => a + b, 0) / poolActive.length : NaN,
      pool_active_max: Math.max(...poolActive, 0), pool_connections_max: Math.max(...poolTotal, 0), pool_size_key: 8, lock_session_active_fraction: lockBusy, write },
    al_l03: { reference, viewers, memory: { rss_start_kb: rssStart, rss_end_kb: rssKb(), tail_s: tailS, mean_first_min_kb: mean(head60), mean_last_min_kb: mean(last60), growth_pct: memGrowth, slope_kb_per_min: rssSlopeKbPerMin, peak_kb: Math.max(...series.rss.map((x) => x[1])) } },
    al_l04: { list_n: listMs.length, list_p50_ms: percentile(listMs, 50), list_p95_ms: percentile(listMs, 95), list_p99_ms: percentile(listMs, 99), list_max_ms: Math.max(...listMs, 0), list_bytes: series.list.at(-1)?.[3], list_non_200: listBad },
    notifications: { portal: fake.counts.portal - fake0.portal, webhook: fake.counts.webhook - fake0.webhook, other: fake.counts.other },
    outbox: { max_pending: Math.max(...series.pending.map((x) => x[1])), max_oldest_pending_s: Math.max(...series.oldestPending.map((x) => x[1])) },
    incidents_open_end: series.incidents.at(-1)?.[1],
    burst,
    database_kb: Number(diskKb),
    table_rows_end: Object.fromEntries(tablesSize),
    criteria,
    pass,
  };
  writeFileSync(join(opt.out, `${opt.scenario}.json`), JSON.stringify(result, null, 2) + "\n");
  if (viewersLog) writeFileSync(join(opt.out, "viewers.log"), viewersLog);

  const L = [];
  L.push(`scenario ${opt.scenario}: ${scenario.alerts} alerts x ${scenario.series} series, ${scenario.fire} firing, every ${EVERY_S} s; window ${f(windowS, 0)} s after a warm-up of ${warmupS} s`);
  L.push(`host: ${cores} cores, load average ${loadBefore} before, ${loadAfter} after`);
  L.push(`AL-L01 lag (exact, from the run log, ${lagExact.n} runs): p50 ${f(lagExact.p50_s, 3)} s, p95 ${f(lagExact.p95_s, 3)} s, p99 ${f(lagExact.p99_s, 3)} s, max ${f(lagExact.max_s, 3)} s`);
  L.push(`AL-L01 mean runs in flight ${f(meanInFlight, 2)}, so a run holds its slot ${f(meanSlotS, 3)} s on average`);
  L.push(`AL-L01 lag p95 <= ${f(lag.p, 3)} s (bucket bound; p50 ${f(lag50.p, 3)}, p99 ${f(lag99.p, 3)}, ${lag.n} runs); runs ${runs} for ${f(expectedRuns, 0)} expected; skipped due times ${skipped} of ${gapPairs} gaps (max gap ${f(maxGapS, 1)} s, ${aliveAlerts} alerts); max runs in flight ${maxInFlight} (key ${MAX_CONCURRENT_EVALUATIONS}); write failures ${failures}`);
  L.push(`AL-L01 run duration p95 <= ${f(dur95.p, 3)} s (bucket bound)`);
  L.push(`AL-L02 rows each second (ins+upd+del), total ${f(totalRowsS, 1)}; commits ${f(xactS, 1)} per second; pool: ${f(result.al_l02.pool_active_mean, 2)} active of ${result.al_l02.pool_size_key} on average, peak ${result.al_l02.pool_active_max}, ${result.al_l02.pool_connections_max} connections at most; lock session active ${f(lockBusy * 100, 1)} % of the samples`);
  for (const [name, t] of Object.entries(tables)) L.push(`  ${name.padEnd(28)} ins ${f(t.ins_s, 1).padStart(9)}  upd ${f(t.upd_s, 1).padStart(9)}  del ${f(t.del_s, 1).padStart(8)}`);
  if (write) L.push(`AL-L02 write of a run (BEGIN to COMMIT of the lock session, ${write.runs} transactions): p50 ${f(write.run_p50_ms, 1)} ms, p95 ${f(write.run_p95_ms, 1)} ms, p99 ${f(write.run_p99_ms, 1)} ms, max ${f(write.run_max_ms, 1)} ms; other transactions ${write.other_n}, p95 ${f(write.other_p95_ms, 1)} ms`);
  if (scenario.viewers) {
    L.push(`AL-L03 panel query, ${opt.viewers} viewers: with no alert p95 ${f(reference?.p95)} ms (p50 ${f(reference?.p50)}), with alerts p95 ${f(viewers?.p95)} ms (p50 ${f(viewers?.p50)}); difference ${f((viewers?.p95 ?? NaN) - (reference?.p95 ?? NaN))} ms (limit ${LIMITS.panelOverheadMs}); errors ${viewers?.errors}`);
    L.push(`AL-L03 memory VmRSS: ${f(rssStart / 1024, 1)} MiB at the start, last ${f(tailS / 60, 0)} minutes: ${f(mean(head60) / 1024, 1)} MiB to ${f(mean(last60) / 1024, 1)} MiB, growth ${f(memGrowth, 2)} % (limit ${LIMITS.memGrowthPct}), slope ${f(rssSlopeKbPerMin, 1)} kB per minute, peak ${f(result.al_l03.memory.peak_kb / 1024, 1)} MiB`);
  }
  L.push(`AL-L04 GET /api/alerts?limit=500: n ${listMs.length}, p50 ${f(percentile(listMs, 50), 1)} ms, p95 ${f(percentile(listMs, 95), 1)} ms, p99 ${f(percentile(listMs, 99), 1)} ms, max ${f(Math.max(...listMs, 0), 1)} ms, ${result.al_l04.list_bytes} bytes, non-200 ${listBad}`);
  L.push(`notifications at the fake channels: portal ${result.notifications.portal}, webhook ${result.notifications.webhook}; outbox pending max ${result.outbox.max_pending}, oldest pending max ${f(result.outbox.max_oldest_pending_s, 1)} s; incidents open at the end ${result.incidents_open_end}`);
  if (burst) L.push(`burst: all incidents open after ${f(burst.time_to_all_incidents_s, 1)} s, all ${scenario.alerts * 2} sends after ${f(burst.time_to_all_sends_s, 1)} s (sends seen ${burst.sends}), peak pending ${burst.peak_pending}`);
  L.push(`database ${f(Number(diskKb) / 1024, 1)} MiB at the end; rows: ${tablesSize.map((r) => `${r[0].replace("hune_alert_", "")}=${r[1]}`).join(", ")}`);
  for (const [k, v] of Object.entries(criteria)) L.push(`criterion ${k}: ${v === null ? "NOT MEASURED" : v ? "PASS" : "FAIL"}`);
  L.push(`result ${opt.scenario}: ${pass ? "PASS" : "FAIL"}`);
  const report = L.join("\n") + "\n";
  writeFileSync(join(opt.out, `${opt.scenario}.txt`), report);
  console.log("\n" + report);
  await fake.stop();
  return pass ? 0 : 1;
}

main().then(
  (code) => process.exit(code),
  (e) => {
    console.error(`alerting.mjs: ${e.stack ?? e.message}`);
    process.exit(2);
  },
);
