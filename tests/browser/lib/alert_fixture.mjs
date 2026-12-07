// SPDX-License-Identifier: MIT OR Apache-2.0
// The alerts of the fixture of the alert cases (32.16). The values come from the ClickHouse table `analytics.alert_metric` of the runner: a run reads the
// newest value of each host of one metric, so a case changes the state of an alert with one insert. Each alert runs every 5 s, the
// `alerting.min_interval` of the server `alerts`. The two alerts of the folder `reports` are the files of `tests/fixtures/alerts/browser/reports/`. The data is synthetic.

/** The table of the values, made by the admin user of ClickHouse. The user `hune` reads `analytics.*` (tests/fixtures/clickhouse/init.sql). */
export const METRIC_TABLE = "analytics.alert_metric";
export const METRIC_DDL = `CREATE TABLE IF NOT EXISTS ${METRIC_TABLE} (name String, host String, value Float64, at DateTime64(6) DEFAULT now64(6)) ENGINE = MergeTree ORDER BY (name, host, at)`;

/** The SQL of one metric: one row for each host, with the newest value. */
export const metricSql = (name) => `SELECT host, argMax(value, at) AS value FROM ${METRIC_TABLE} WHERE name = '${name}' GROUP BY host ORDER BY host`;

/** A query of the type `table` (23.3). */
export const tableQuery = (sql, { ref = "A", source = "prod" } = {}) => ({ ref, source, format: "table", sql: [sql], time_from: "now-5m", min_interval: null, max_data_points: 1 });

/** An alert document (22.2) with one query A and the Threshold B. */
export function alertDoc({ uid, title, enabled = true, unit = "none", every = "5s", sql, source = "prod", steps, fireAfter = null, keepFiringFor = null, ifNoData = "error", ifError = "error", notify }) {
  return {
    format_version: 1,
    uid,
    title,
    enabled,
    unit,
    every,
    queries: [tableQuery(sql, { source })],
    expressions: [{ ref: "B", kind: "threshold", input: "A", steps }],
    condition: "B",
    fire_after: fireAfter,
    keep_firing_for: keepFiringFor,
    if_no_data: ifNoData,
    if_error: ifError,
    notify,
  };
}

const above = (severity, v) => ({ severity, is: "above", values: [v] });
const below = (severity, v) => ({ severity, is: "below", values: [v] });
const step = (after, ...channels) => ({ after, channels });

/** A title and a series key that hold markup (B784). */
export const HOSTILE = "<img src=x onerror=alert(1)> <b>x</b>";

/** The folders that the fixture makes through the API, in id order. `reports` comes from the seed volume (two alert files). */
export const FOLDERS = [
  ["api", "API"],
  ["db", "Databases"],
  ["ingest", "Ingestion"],
  ["web", "Web"],
];

/** The values of the metrics at the start: `[metric, host, value]`. The metric `slowq` has no row (no data). */
export const START_VALUES = [
  ...[["h1", 620], ["h2", 540], ["h3", 380], ["h4", 120], ["h5", 110], ["h6", 100], ["h7", 90], ["h8", 80]].map(([h, v]) => ["latency", h, v]),
  ["errors", "api", 1.2],
  ["burst", "api", 90],
  ["uptime", "api", 99.9],
  ["conns", "db1", 50],
  ["disk", "d1", 12],
  ["disk", "d2", 40],
  ["hostile", HOSTILE, 7],
  ["lag", "k1", 5000],
  ["lag", "k2", 10],
  ["lag", "k3", 20],
  ["batch", "b1", 15],
  ["batch", "b2", 50],
  ["home", "web1", 100],
];

/** The alerts that the fixture makes through the API: `[folder, document]`. The comment gives the state that the fixture gives each one. */
export const ALERTS = [
  // Firing critical, 3 of 8 series in breach, three steps (Step 1 of 3 sent; next in ...).
  ["api", alertDoc({ uid: "api-latency", title: "API latency p95", unit: "ms", sql: metricSql("latency"), steps: [above("warning", 300), above("critical", 500)],
    notify: [step("0m", "ops-telegram", "portal-oncall"), step("15m", "team-discord"), step("1h", "billing-webhook")] })],
  // OK, one series.
  ["api", alertDoc({ uid: "api-errors", title: "API error rate", unit: "percent", sql: metricSql("errors"), steps: [above("critical", 5)], notify: [step("0m", "portal-oncall")] })],
  // In breach for 30 minutes before it fires: "In breach. Fires in <age>."
  ["api", alertDoc({ uid: "api-burst", title: "API 5xx burst", sql: metricSql("burst"), steps: [above("warning", 50)], fireAfter: "30m", notify: [step("0m", "billing-webhook")] })],
  // OK with the operator below.
  ["api", alertDoc({ uid: "api-uptime", title: "API uptime", unit: "percent", sql: metricSql("uptime"), steps: [below("critical", 99)], notify: [step("0m", "ops-telegram")] })],
  // Error: the source `zdown` does not answer.
  ["db", alertDoc({ uid: "db-lag", title: "Replication lag", source: "zdown", sql: "SELECT host, value FROM analytics.alert_metric", steps: [above("critical", 30)], notify: [step("0m", "ops-telegram")] })],
  // Disabled.
  ["db", alertDoc({ uid: "db-connections", title: "DB connections", enabled: false, sql: metricSql("conns"), steps: [above("critical", 900)], notify: [step("0m", "portal-oncall")] })],
  // Firing warning with the operator below.
  ["db", alertDoc({ uid: "db-disk", title: "Disk free", unit: "percent", sql: metricSql("disk"), steps: [below("warning", 20), below("critical", 5)], notify: [step("0m", "team-discord")] })],
  // No data: `if_no_data` = `ok`.
  ["db", alertDoc({ uid: "db-slow", title: "Slow queries", sql: metricSql("slowq"), steps: [above("warning", 10)], ifNoData: "ok", notify: [step("0m", "portal-oncall")] })],
  // `if_error` = `keep_state` after a decided run: the state stays OK with "Last run failed <age> ago: ..." (25.16, 24.8).
  // The query fails when the value is not positive (an integer division by zero): the seed lets one run decide, then makes the runs fail.
  ["db", alertDoc({ uid: "db-keep", title: "Replica check", sql: `SELECT host, argMax(value, at) + 0 * intDiv(1, toInt64(argMax(value, at) > 0)) AS checked FROM ${METRIC_TABLE} WHERE name = 'keep' GROUP BY host ORDER BY host`, steps: [above("warning", 30)], ifError: "keep_state", notify: [step("0m", "ops-telegram")] })],
  // The source does not answer and `if_error` = `ok`: OK with no line.
  ["db", alertDoc({ uid: "db-ignore", title: "Replica probe", source: "zdown", sql: "SELECT host, value FROM analytics.alert_metric", steps: [above("warning", 30)], ifError: "ok", notify: [step("0m", "ops-telegram")] })],
  // A series key with markup (B784; a title cannot hold `<`, 7.37 rule 9): Firing info.
  ["db", alertDoc({ uid: "db-hostile", title: "Markup keys", sql: metricSql("hostile"), steps: [above("info", 5)], notify: [step("0m", "billing-webhook")] })],
  // Firing critical, then silenced by the harness (uid silence).
  ["ingest", alertDoc({ uid: "ingest-lag", title: "Consumer lag", sql: metricSql("lag"), steps: [above("critical", 1000)], notify: [step("0m", "portal-oncall")] })],
  // The value changes at each run: one incident opens and closes every 10 s (the History has many incidents).
  ["ingest", alertDoc({ uid: "ingest-flap", title: "Ingest flapper", sql: "SELECT 'f1' AS host, if(intDiv($__to, 5000) % 2 = 0, 100, 0) AS value", steps: [above("warning", 50)],
    notify: [step("0m", "portal-oncall")] })],
  // Firing, then the harness lowers the value: "Back to normal. Clears in <age>."
  ["ingest", alertDoc({ uid: "ingest-recover", title: "Ingest throughput", sql: metricSql("tput"), steps: [above("critical", 100)], keepFiringFor: "30m", notify: [step("0m", "ops-telegram")] })],
  // The operator within: the group chart counts the alerts that fire.
  ["ingest", alertDoc({ uid: "ingest-batch", title: "Batch size", sql: metricSql("batch"), steps: [{ severity: "warning", is: "within", values: [10, 20] }], notify: [step("0m", "team-discord")] })],
  // The group Web: all alerts OK.
  ["web", alertDoc({ uid: "web-home", title: "Home page latency", unit: "ms", sql: metricSql("home"), steps: [above("critical", 2000)], notify: [step("0m", "portal-oncall")] })],
];

/** The alerts of the folder `reports` (the seed volume of `alerts`, the read-only volume of `alertsro`): the files of tests/fixtures/alerts/browser/reports/. */
export const VOLUME_ALERTS = ["nightly-export", "report-pager"];
