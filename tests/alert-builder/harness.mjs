// SPDX-License-Identifier: MIT OR Apache-2.0
// The harness of the tab Builder: a fake workspace that mounts `web/js/alert/builder.js` with the fake routes of fake_api.mjs. The fake
// routes have the names of web/js/alert/api.js, the member `api` of the host (the head of builder.js gives the interface).
// Use: node tests/alert-builder/serve.mjs, then open http://127.0.0.1:<port>/?case=<case>. Cases: new, new-folder, saved, errors, volume,
// viewer, readonly-deploy. Options: conflict=1 (the next save gives 409), json=1 (the JSON view), dry=1 (a Dry run at the load), runq=403|503|422 (the error of Run query), rundelay=<ms>.
// Not shipped: the page of Hune never loads this file.

import { fakeDryRun, fakeRunQuery, fakeValidate } from "./fake_api.mjs";

const params = new URLSearchParams(location.search);
const kase = params.get("case") || "saved";
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const clone = (v) => structuredClone(v);
const fail = (status, code, message, extra = {}) => Object.assign(new Error(message), { status, code, message, extra });

const SOURCES = [
  { id: "logs", kind: "clickhouse", label: "Logs", state: "up" },
  { id: "metrics", kind: "prometheus", label: "Metrics", state: "up" },
  { id: "billing", kind: "postgres", label: "Billing", state: "up" },
];
const CHANNELS = [
  { name: "ops-bot", type: "discord", label: "Ops bot", role: "bot", locked: false, writable: kase !== "viewer", last_send: null },
  { name: "ops-telegram", type: "telegram", role: "fixed", locked: false, writable: false, label: "Ops on call", last_send: { word: "FIRING", result: "sent", ended_at: "2026-12-01T11:50:31.000Z", detail: "status 200, 1 attempt", failed_in_a_row: 0 } },
  { name: "portal-oncall", type: "portal", role: "fixed", locked: false, writable: false, label: "Portal on call", last_send: null },
  { name: "team-discord", type: "discord", role: "fixed", locked: false, writable: false, label: "Team", last_send: { word: "ERROR", result: "failed", ended_at: "2026-12-01T11:32:31.000Z", detail: "status 403, 1 attempt: final", failed_in_a_row: 3 } },
  { name: "billing-webhook", type: "webhook", role: "fixed", locked: false, writable: false, label: "Billing hook", last_send: null },
  { name: "mail-data", type: "email", role: "fixed", locked: false, writable: false, label: "Data team", last_send: null },
];
const FOLDERS = [
  { id: "api", title: "API", access: { write: true, silence: true, rename: true }, read_only: false, store: "postgres" },
  { id: "db", title: "Databases", access: { write: true, silence: true, rename: true }, read_only: false, store: "postgres" },
  { id: "reports", title: "Reports", access: { write: false, silence: true, rename: false }, read_only: true, store: "files" },
];
const BASE_DOC = {
  format_version: 1, uid: "api-errors", title: "API error rate while the API answers", enabled: true, unit: "percent", every: "1m",
  queries: [
    { ref: "A", source: "logs", format: "time_series", sql: ["SELECT $__timeInterval(ts) AS t, host, 100 * countIf(status >= 500) / count() AS error_pct", "FROM http_log", "WHERE $__timeFilter(ts) AND service = 'api'", "GROUP BY t, host ORDER BY t"], time_from: "now-10m", min_interval: "1m", max_data_points: 60 },
    { ref: "B", source: "metrics", format: "table", sql: ['min(up{job="api"})'], instant: true, time_from: "now-5m", min_interval: null, max_data_points: 60 },
  ],
  expressions: [
    { ref: "C", kind: "reduce", input: "A", function: "mean", mode: "drop_non_numeric" },
    { ref: "D", kind: "math", expression: "$C * ($B == 1)" },
    { ref: "E", kind: "threshold", input: "D", steps: [{ severity: "warning", is: "above", values: [5] }, { severity: "critical", is: "above", values: [20] }] },
  ],
  condition: "E", fire_after: "3m", keep_firing_for: "5m", if_no_data: "error", if_error: "error",
  notify: [{ after: "0m", channels: ["ops-telegram"] }, { after: "30m", channels: ["portal-oncall"] }],
};
const ERRORS_DOC = {
  ...clone(BASE_DOC), uid: "db-lag", title: "Replication lag",
  expressions: [
    { ref: "C", kind: "reduce", input: "A", function: "max" },
    { ref: "D", kind: "math", expression: "$C *" },
    { ref: "E", kind: "threshold", input: "C", steps: [{ severity: "critical", is: "above", values: [5] }, { severity: "warning", is: "above", values: [2] }] },
  ],
  notify: [{ after: "0m", channels: ["ops-telegram", "team-discord"] }, { after: "30m", channels: ["portal-oncall", "ops-pager"] }],
};
const ACCESS = { write: true, control: true, silence: true, history: true };
const session = { subject: "user:alice", editing: kase !== "readonly-deploy", alerting: { enabled: true, min_interval_ms: 30000, parse_limits: { message_chars: 500, series_line_chars: 200, label_chars: 100, folder_id_chars: 40, queries: 8, expressions: 16 } } };

function alertOf() {
  if (kase.startsWith("new")) return null;
  if (kase === "errors") return { uid: "db-lag", folder: "db", etag: "e".repeat(64), version: 3, updated_at: "2026-11-30T08:12:40.000Z", updated_by: "user:bob", access: ACCESS, read_only: false, store: "postgres", document: clone(ERRORS_DOC), status: null };
  if (kase === "volume" || kase === "readonly-deploy") {
    return { uid: "nightly-export", folder: "reports", etag: "f".repeat(64), version: 0, updated_at: "2026-11-30T08:12:40.000Z", updated_by: "external", access: { write: false, control: false, silence: true, history: false }, read_only: true, store: "files",
      document: { ...clone(BASE_DOC), uid: "nightly-export", title: "Nightly export", enabled: false }, status: null };
  }
  const access = kase === "viewer" ? { write: false, control: false, silence: false, history: true } : ACCESS;
  return { uid: "api-errors", folder: "api", etag: "1b4f0e9870cf6b5e3a5b8c2d6e7f8a9b0c1d2e3f4a5b6c7d8e9f0a1b2c3d4e5f", version: 6, updated_at: "2026-11-30T08:12:40.000Z", updated_by: "user:bob", access, read_only: false, store: "postgres", document: clone(BASE_DOC), status: null };
}

// The stored alert of the fake server, and its versions (30.8).
let stored = alertOf();
const versions = stored && !stored.read_only ? [
  { version: 6, kind: "disable", etag: stored.etag, saved_at: "2026-11-30T08:12:40.000Z", saved_by: "user:carol", message: "", folder: "api", size: 1874 },
  { version: 5, kind: "save", etag: "9".repeat(64), saved_at: "2026-11-29T17:02:11.000Z", saved_by: "user:bob", message: "Raise the critical level", folder: "api", size: 1870 },
  { version: 4, kind: "move", etag: "8".repeat(64), saved_at: "2026-11-28T09:40:00.000Z", saved_by: "user:bob", message: "", folder: "api", size: 1860 },
  { version: 3, kind: "save", etag: "7".repeat(64), saved_at: "2026-11-27T09:40:00.000Z", saved_by: "user:alice", message: "", folder: "infra", size: 1850 },
  { version: 1, kind: "create", etag: "6".repeat(64), saved_at: "2026-11-20T09:40:00.000Z", saved_by: "user:alice", message: "First version", folder: "infra", size: 1700 },
] : [];
const oldDoc = (n) => {
  const d = clone(BASE_DOC);
  if (n <= 5) d.expressions[2].steps[1].values = [15];
  if (n <= 3) d.notify = [{ after: "0m", channels: ["ops-telegram"] }];
  return d;
};
let conflictOnce = params.get("conflict") === "1";
window.requests = [];
const log = (name, body) => window.requests.push({ name, body, at: Date.now() });

const api = {
  async validateAlert(body, signal) {
    log("validate", body);
    await sleep(60);
    if (signal && signal.aborted) throw Object.assign(new Error("aborted"), { name: "AbortError" });
    if (params.get("validate") === "down") throw fail(0, "network_error", "no answer");
    const errors = fakeValidate(body.document, { channels: CHANNELS.map((c) => c.name), sources: SOURCES.map((s) => s.id) });
    return { valid: errors.length === 0, etag: errors.length ? null : "c".repeat(64), canonical: errors.length ? null : `${JSON.stringify(body.document, null, 2)}\n`, warnings: [], errors };
  },
  async dryRunAlert(body) {
    log("dry-run", body);
    await sleep(150);
    return fakeDryRun(body.document);
  },
  async runQuery(body, signal) {
    log("run-query", body);
    await sleep(Number(params.get("rundelay") || 150));
    if (signal && signal.aborted) throw Object.assign(new Error("aborted"), { name: "AbortError" });
    const bad = params.get("runq");
    if (bad === "403") throw fail(403, "forbidden", "no right", { action: "source.query" });
    if (bad === "503") throw fail(503, "server_busy", "busy", { retry_after: "2" });
    if (bad === "422") throw fail(422, "invalid_document", "invalid", { errors: [{ pointer: "/query/sql/0", code: "bad_format", message: "the query text is not valid", line: null, column: null }] });
    return fakeRunQuery(body.query);
  },
  async createAlert(body) {
    log("create", body);
    await sleep(80);
    stored = { uid: body.document.uid, folder: body.folder, etag: "a".repeat(64), version: 1, updated_at: new Date().toISOString(), updated_by: "user:alice", access: ACCESS, read_only: false, store: "postgres", document: clone(body.document), status: null };
    return { uid: stored.uid, folder: stored.folder, etag: stored.etag, version: 1, saved_at: stored.updated_at, saved_by: "user:alice", noop: false, warnings: [] };
  },
  async saveAlert(uid, body, etag) {
    log("save", { uid, etag, body });
    await sleep(80);
    if (conflictOnce) {
      conflictOnce = false;
      stored = { ...stored, etag: "d".repeat(64), version: stored.version + 1, updated_by: "user:carol", document: { ...stored.document, every: "2m" } };
      throw fail(409, "conflict", "the alert changed", { current_etag: stored.etag, current_version: stored.version, saved_by: "user:carol", saved_at: "2026-12-01T12:00:00.000Z", current_folder: stored.folder });
    }
    if (etag !== stored.etag) throw fail(409, "conflict", "the alert changed", { current_etag: stored.etag, current_version: stored.version, current_folder: stored.folder });
    stored = { ...stored, etag: `${stored.version + 1}`.padStart(64, "b"), version: stored.version + 1, document: clone(body.document), updated_at: new Date().toISOString(), updated_by: "user:alice" };
    return { uid, folder: stored.folder, etag: stored.etag, version: stored.version, saved_at: stored.updated_at, saved_by: "user:alice", noop: false, warnings: [] };
  },
  async moveAlert(uid, body, etag) {
    log("move", { uid, etag, body });
    stored = { ...stored, folder: body.folder, version: stored.version + 1 };
    return { uid, folder: body.folder, etag: stored.etag, version: stored.version, saved_at: new Date().toISOString(), saved_by: "user:alice", noop: false };
  },
  async restoreAlert(uid, body, etag) {
    log("restore", { uid, etag, body });
    stored = { ...stored, etag: "r".repeat(64), version: stored.version + 1, document: oldDoc(body.version) };
    return { uid, folder: stored.folder, etag: stored.etag, version: stored.version, saved_at: new Date().toISOString(), saved_by: "user:alice", noop: false, warnings: [] };
  },
  async controlAlert(uid, body, etag) {
    log("control", { uid, etag, body });
    stored = { ...stored, etag: "k".repeat(64), version: stored.version + 1, document: { ...stored.document, enabled: body.enabled } };
    return { uid, enabled: body.enabled, etag: stored.etag, version: stored.version, saved_at: new Date().toISOString(), saved_by: "user:alice", noop: false };
  },
  async alert() {
    log("read");
    if (!stored) throw fail(404, "not_found", "no alert");
    return clone(stored);
  },
  async alertVersions(uid, q) {
    log("versions", q);
    await sleep(50);
    return { items: versions, next: null };
  },
  async alertVersion(uid, n) {
    log("version", n);
    return { version: n, document: oldDoc(n) };
  },
  async querySources() {
    return { items: kase === "nosource" ? SOURCES.slice(1) : SOURCES };
  },
  // The bot ops-bot (30.17): one server with one channel. The fake test answers at once.
  async channelTargets(name) {
    log("targets", name);
    await sleep(60);
    return { kind: "discord", bot: { id: "200", name: "hune-ops" }, empty: null, guilds: [{ id: "100", name: "Ops Alerts", hidden: 0, channels: [], categories: [{ id: "400", name: "Incidents", channels: [{ id: "211", name: "incidents", label: "Ops Alerts \u203a Incidents \u203a #incidents", can_post: true, category: "Incidents" }] }] }] };
  },
  async testChannel(name, body) {
    log("test", { name, body });
    await sleep(60);
    return { channel: name, type: "discord", form: body && body.alert ? "alert" : body && "to" in body ? "to" : "fixed", sent: true, at: new Date().toISOString(), elapsed_ms: 200 };
  },
  async channelSends(name, q) {
    log("sends", { name, q });
    return { channel: name, items: [] };
  },
  // The creation of a folder (22.17): the harness keeps the folders that the page made.
  async makeFolder(body) {
    log("make-folder", body);
    await sleep(60);
    if (params.get("folder") === "403") throw fail(403, "forbidden", "no right", { action: "dashboard.write" });
    if (params.get("folder") === "409") throw fail(409, "already_exists", "The folder exists.");
    FOLDERS.push({ id: body.id, title: body.title, access: { write: true, silence: true, rename: true }, read_only: false, store: "postgres" });
    return { id: body.id, title: body.title };
  },
  async folders() {
    return { items: clone(FOLDERS) };
  },
  async channels() {
    return { alerting: { running: true, reason: null, since: null }, items: CHANNELS };
  },
};

// A small chart for the Dry run: one line for each series of the query that feeds the condition. The workspace of Hune draws it with the
// chart engine (alert/workspace.js); this drawing only shows the place.
function drawChart(node, input) {
  node.replaceChildren();
  if (!input) return;
  const series = new Map(input.series.map((s) => [s.key, s.points]));
  const t = input.series.flatMap((s) => s.points.map((p) => p[0]));
  const all = input.series.flatMap((s) => s.points.map((p) => p[1])).filter((x) => typeof x === "number");
  const levels = input.steps.flatMap((s) => s.values || []);
  const max = Math.max(...all, ...levels) * 1.1;
  const t0 = Math.min(...t);
  const t1 = Math.max(...t);
  const W = 800;
  const H = 160;
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("viewBox", `0 0 ${W} ${H}`);
  svg.setAttribute("class", "harness-chart");
  svg.setAttribute("role", "img");
  svg.setAttribute("aria-label", `Dry run: query ${input.ref}`);
  const colours = ["var(--viz-blue)", "var(--viz-orange)", "var(--viz-green)"];
  [...series.values()].forEach((pts, k) => {
    const p = document.createElementNS(ns, "polyline");
    p.setAttribute("points", pts.map(([x, y]) => `${((x - t0) / (t1 - t0)) * W},${H - (y / max) * H}`).join(" "));
    p.setAttribute("fill", "none");
    p.setAttribute("stroke", colours[k % 3]);
    p.setAttribute("stroke-width", "1.5");
    svg.append(p);
  });
  input.steps.forEach((s) => (s.values || []).forEach((val) => {
    const l = document.createElementNS(ns, "line");
    l.setAttribute("x1", "0");
    l.setAttribute("x2", String(W));
    l.setAttribute("y1", String(H - (val / max) * H));
    l.setAttribute("y2", String(H - (val / max) * H));
    l.setAttribute("stroke", s.severity === "critical" ? "var(--viz-red)" : "var(--viz-yellow)");
    l.setAttribute("stroke-dasharray", "6 4");
    svg.append(l);
  }));
  node.append(svg);
}

async function loadSprite() {
  const text = await (await fetch("static/h/icons.svg")).text();
  const doc = new DOMParser().parseFromString(text, "image/svg+xml");
  const sprite = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  sprite.setAttribute("width", "0");
  sprite.setAttribute("height", "0");
  sprite.style.position = "absolute";
  for (const symbol of doc.querySelectorAll("symbol")) {
    const node = document.importNode(symbol, true);
    node.id = `hune-icon-${symbol.id}`;
    sprite.append(node);
  }
  document.body.prepend(sprite);
}

// The picker of the bots reads `GET api/channels/<name>/targets` with the request of web/js/api.js, not with the `api` of the host: this fetch gives it the answer of the fake.
const realFetch = window.fetch.bind(window);
window.fetch = async (input, init) => {
  const url = typeof input === "string" ? input : input.url;
  const m = /api\/channels\/([a-z0-9-]+)\/targets$/.exec(url.split("?")[0]);
  if (!m) return realFetch(input, init);
  const body = await api.channelTargets(m[1]);
  return new Response(JSON.stringify(body), { status: 200, headers: { "Content-Type": "application/json" } });
};
const { mountBuilder } = await import("../../web/js/alert/builder.js");
// main.js keeps the session in `app.session` (9.6); the long-to-wide of the Dry run reads its cell cap there (9.21a).
const { app } = await import("../../web/js/config.js");
app.session = { ...session, transform_max_cells: 1000000 };
await loadSprite();
// `?realchart=1` draws the chart of a Dry run and of Run query with the chart engine of Hune, as the workspace does (alert/workspace.js).
let realDraw = null;
if (params.get("realchart") === "1") {
  const { loadSheet } = await import("../../web/js/panel_sheet.js");
  await Promise.all(["css/alerting.css", "css/panel-chart.css", "css/vendor/chdash/chart.css"].map(loadSheet));
  const { drawPlot, seriesKey } = await import("../../web/js/alert/chart.js");
  const { MAX_DRAWN, keyText, moreSeries } = await import("../../web/js/alert/model.js");
  const { el } = await import("../../web/js/ui.js");
  realDraw = (node, input) => {
    const series = input.series.slice(0, MAX_DRAWN).map((x) => ({ key: x.key, name: keyText(x.key), width: 1, points: x.points }));
    const times = series.flatMap((x) => x.points.map((p) => p[0]));
    const host = el("div", { class: "achart panel__plot" });
    const key = el("div", { class: "legend-row" }, ...series.map((x, i) => seriesKey(x.key, i)));
    const more = moreSeries(input.series.length - series.length);
    if (more) key.append(el("span", { class: "chartCore__legendItem", text: more.text }));
    node.append(host, key);
    drawPlot(host, { title: `Query ${input.ref}`, key: "dry-run", range: { from: Math.min(...times), to: Math.max(...times) }, unit: input.unit, mode: "values", series, levels: input.steps });
  };
}
const workspaceChart = document.getElementById("ws-chart");
let builder = null;
function mount(alert) {
  if (builder) builder.destroy();
  document.getElementById("ws-title").textContent = alert ? alert.document.title : "New alert";
  builder = mountBuilder({
    alert,
    item: alert ? { unknown_channels: alert.document.notify.flatMap((s) => (s.channels || []).map((c) => (typeof c === "string" ? c : c.channel))).filter((c) => !CHANNELS.some((x) => x.name === c)) } : null,
    newFolder: kase === "new-folder" ? "api" : null,
    session,
    folders: FOLDERS,
    api,
    chart: { draw: realDraw || drawChart },
    onDryRun: (input) => {
      workspaceChart.replaceChildren();
      if (input) drawChart(workspaceChart, input);
      else workspaceChart.append(Object.assign(document.createElement("p"), { className: "harness-empty", textContent: "No values yet" }));
    },
    onSaved: (info) => {
      if (info.created) {
        history.replaceState(null, "", `?case=saved#alert=${info.uid}`);
        api.alert(info.uid).then(mount);
      }
    },
    onControl: () => {},
    onLeave: () => {
      document.getElementById("ws-title").textContent = "The alerts page";
    },
  });
  document.getElementById("ws-builder").replaceChildren(builder.el);
  window.builder = builder;
}
mount(stored);
if (params.get("json") === "1") document.querySelector("[data-testid=alert-json-switch]").click();
if (params.get("dry") === "1") setTimeout(() => document.querySelector("[data-testid=alert-dry-run]").click(), 400);
window.harnessReady = true;
