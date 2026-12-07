// SPDX-License-Identifier: MIT OR Apache-2.0
// A fake API of the alert module with the answer shapes of section 30, for the harness page of the alert pages (server.mjs). It is a test tool:
// it is not shipped and it is not the server of section 30. The data is a fixed set of 16 alerts in four groups, made from the time of each request,
// so each age and each chart is fresh. `scenario` changes the whole answer set: "normal", "pgaway" (the alert state database does not answer, 30a.19),
// "noleader", "viewer" (alert.read only), "readonly" (storage.read_only = true) and "off" (alerting.enabled = false). A scenario "discord-<variant>" adds
// the channel ops-discord with a bot (30.17, 30a.18): "set", "none", "config", "readonly", "token" (Discord refuses the token), "noserver", "gone",
// "busy" and "webhook" give the states of its Destination.

const MIN = 60000;
const HOUR = 60 * MIN;
const DAY = 24 * HOUR;

/** A small seeded random number: the same inputs give the same value (no state). */
function rnd(...parts) {
  let h = 2166136261;
  for (const ch of parts.join("|")) h = Math.imul(h ^ ch.charCodeAt(0), 16777619);
  h ^= h >>> 13;
  h = Math.imul(h, 0x5bd1e995);
  h ^= h >>> 15;
  return (h >>> 0) / 4294967296;
}

const iso = (ms) => new Date(ms).toISOString();
const etagOf = (uid, v) => [...`${uid}-${v}`].map((c) => c.charCodeAt(0).toString(16)).join("").padEnd(64, "0").slice(0, 64);

const FOLDERS = [
  { id: "api", title: "API", store: "postgres" },
  { id: "db", title: "Databases", store: "postgres" },
  { id: "ingest", title: "Ingestion", store: "postgres" },
  { id: "reports", title: "Reports", store: "vol", read_only: true },
];

const CHANNELS = [
  { name: "ops-telegram", type: "telegram", label: "Ops on call", last: "sent" },
  { name: "portal-oncall", type: "portal", label: "On-call phones", last: "sent" },
  { name: "team-discord", type: "discord", label: "Team room", last: "failed", inRow: 3 },
  { name: "ops-mail", type: "email", label: "Ops mailbox", last: null },
];
// The channel ops-discord of the scenarios "discord-<variant>", and the servers of its bot (30.17).
const DISCORD = { name: "ops-discord", type: "discord", label: "Ops team", last: "sent" };
const OPS_CHANNELS = ["general", "deploys", "incidents", "on-call", "platform", "database", "backups", "network", "security", "billing", "releases", "support", "hune-test", "hune-alerts", "random", "status"];
const GUILDS = [
  { id: "100", name: "Ops Alerts", channels: OPS_CHANNELS.map((name, i) => ({ id: String(200 + i), name })) },
  { id: "101", name: "Staging", channels: ["general", "hune-staging", "qa"].map((name, i) => ({ id: String(300 + i), name })) },
];
const SAVED = { id: "213", label: "Ops Alerts › #hune-alerts", changed_by: "alice", changed_at: "2026-12-05T14:32:00.000Z" };

// billing-webhook exists in hune.hcl, but the subject of the harness has no channel.notify on it: GET /api/channels does not list it.

const N = (after, ...channels) => ({ after, channels });
const above = (...v) => v.map((x, i) => ({ severity: v.length === 1 ? "critical" : ["warning", "critical", "critical"][i], is: "above", values: [x] }));
const below = (...v) => v.map((x, i) => ({ severity: v.length === 1 ? "critical" : ["warning", "critical"][i], is: "below", values: [x] }));

// The alerts: the document members of the list (30.4) and what the fake state needs.
const ALERTS = [
  { uid: "api-errors", folder: "api", title: "API error rate", unit: "percent", every: "1m", steps: above(5, 20), fire_after: "3m", keep_firing_for: "5m", notify: [N("0m", "ops-telegram"), N("30m", "portal-oncall")],
    keys: ["route=/login", "route=/orders", "route=/search", "route=/users"], base: 2, state: "firing", level: "critical", breach: ["route=/orders", "route=/login"], openedAgo: 34 * MIN },
  { uid: "api-latency", folder: "api", title: "p95 latency", unit: "ms", every: "1m", steps: above(300, 800), fire_after: "10m", keep_firing_for: null, notify: [N("0m", "ops-telegram")],
    keys: ["region=eu", "region=us"], base: 180, state: "ok", fireIn: 7 * MIN },
  { uid: "api-5xx-burst", folder: "api", title: "5xx burst", unit: "none", every: "1m", steps: above(50), fire_after: null, keep_firing_for: null, if_error: "keep_state", notify: [N("0m", "ops-telegram", "billing-webhook")],
    keys: [""], base: 10, state: "ok", failing: { code: "timeout", ref: "A", since: 22 * MIN } },
  { uid: "cert-expiry", folder: "api", title: "TLS certificate expiry", unit: "d", every: "1h", steps: below(14, 3), fire_after: null, keep_firing_for: null, notify: [N("0m", "ops-mail")],
    keys: ["host=api", "host=www"], base: 40, state: "ok" },
  { uid: "disk-free", folder: "db", title: "Disk free under 15%", unit: "percent", every: "5m", steps: below(15, 10), fire_after: null, keep_firing_for: "30m", notify: [N("0m", "ops-telegram"), N("10m", "portal-oncall")],
    keys: ["host=ch-1", "host=ch-2", "host=ch-3", "host=ch-4", "host=ch-5", "host=ch-6", "host=ch-7", "host=ch-8"], base: 40, state: "firing", level: "critical", breach: ["host=ch-5", "host=ch-3"], openedAgo: 52 * MIN, clearIn: 12 * MIN },
  { uid: "replication-delay", folder: "db", title: "Replication delay", unit: "s", every: "1m", steps: above(30, 120), fire_after: null, keep_firing_for: null, notify: [N("0m", "team-discord"), N("15m", "ops-telegram")],
    keys: ["replica=r1", "replica=r2"], base: 4, state: "error", level: "critical", reason: "Query A failed: timeout", openedAgo: 18 * MIN },
  { uid: "pg-connections", folder: "db", title: "Connections", unit: "none", every: "1m", steps: [{ severity: "warning", is: "outside", values: [10, 200] }], fire_after: null, keep_firing_for: null, notify: [N("0m", "ops-telegram")],
    keys: ["db=main"], base: 80, state: "ok" },
  { uid: "db-backup", folder: "db", title: "Backup age", unit: "h", every: "10m", steps: above(26), fire_after: null, keep_firing_for: null, notify: [N("0m", "ops-mail")],
    keys: [""], base: 12, state: "disabled", enabled: false, disabledAgo: 5 * HOUR },
  { uid: "kafka-lag", folder: "ingest", title: "Kafka consumer lag", unit: "none", every: "1m", steps: [{ severity: "warning", is: "above", values: [50000] }], fire_after: null, keep_firing_for: null, notify: [N("0m", "team-discord")],
    keys: [""], base: 20000, state: "firing", level: "warning", breach: [""], openedAgo: 4 * MIN },
  { uid: "insert-errors", folder: "ingest", title: "Insert errors per minute", unit: "none", every: "1m", steps: above(20), fire_after: null, keep_firing_for: null,
    notify: [N("0m", "ops-telegram"), N("10m", "portal-oncall"), N("30m", "ops-mail")], keys: ["table=events", "table=sessions", "table=metrics"], base: 4, state: "firing", level: "critical",
    breach: ["table=events"], openedAgo: 23 * MIN, silencedFor: 40 * MIN, stoppedBySilence: true },
  { uid: "mv-lag", folder: "ingest", title: "Materialized view lag", unit: "s", every: "1m", steps: [{ severity: "warning", is: "above", values: [60] }], fire_after: null, keep_firing_for: null, notify: [N("0m", "ops-telegram")],
    keys: ["view=events_mv", "view=sessions_mv"], base: 20, state: "ok" },
  { uid: "parts-per-partition", folder: "ingest", title: "Parts per partition", unit: "none", every: "5m", steps: [{ severity: "warning", is: "above", values: [300] }], fire_after: null, keep_firing_for: null,
    notify: [N("0m", "ops-telegram", "ops-pager")], unknown: ["ops-pager"], keys: ["table=events"], base: 120, state: "error", level: "critical", reason: "Not run: notify names ops-pager, which is not in hune.hcl", scheduled: false, openedAgo: 3 * HOUR },
  { uid: "ingest-rate", folder: "ingest", title: "Insert rate out of range", unit: "none", every: "1m", steps: [{ severity: "info", is: "outside", values: [1000, 90000] }], fire_after: null, keep_firing_for: null, notify: [N("0m", "team-discord")],
    keys: ["shard=1", "shard=2", "shard=3"], base: 30000, state: "ok", newAgo: 9 * HOUR },
  { uid: "nightly-export", folder: "reports", title: "Nightly export", unit: "none", every: "1h", steps: above(1), fire_after: null, keep_firing_for: null, notify: [N("0m", "ops-mail")],
    keys: [""], base: 0, state: "disabled", enabled: false, readOnly: true },
  { uid: "report-size", folder: "reports", title: "Report size", unit: "bytes", every: "1h", steps: above(5e9), fire_after: null, keep_firing_for: null, notify: [N("0m", "ops-mail")],
    keys: ["report=daily"], base: 2e9, state: "ok", readOnly: true },
  { uid: "queue-depth", folder: "api", title: "Queue depth <b>x</b>", unit: "none", every: "1m", steps: above(1000, 5000), fire_after: null, keep_firing_for: null, notify: [N("0m", "ops-telegram"), N("5m", "portal-oncall")],
    keys: ["queue=<img src=x onerror=alert(1)>", "queue=mail"], base: 200, state: "ok" },
];

const LEVEL_RANK = { critical: 3, warning: 2, info: 1 };

/** The level of a value for the steps of an alert (23.19), or null. */
function levelOf(steps, v) {
  let best = null;
  for (const s of steps) {
    const [a, b] = s.values;
    const hit = s.is === "above" ? v > a : s.is === "below" ? v < a : s.is === "within" ? v > a && v < b : v < a || v > b;
    if (hit && (!best || LEVEL_RANK[s.severity] > LEVEL_RANK[best])) best = s.severity;
  }
  return best;
}

export function createFakeApi() {
  const state = {
    scenario: "normal",
    silences: [],
    enabled: Object.fromEntries(ALERTS.map((a) => [a.uid, a.enabled !== false])),
    versions: Object.fromEntries(ALERTS.map((a) => [a.uid, a.readOnly ? 0 : 6])),
    deleted: new Set(),
    folderTitles: Object.fromEntries(FOLDERS.map((f) => [f.id, f.title])),
    seq: 0,
    log: [],
    saved: {}, // the documents of the saves (PUT), by uid
  };
  const t0 = Date.now();
  // The silence of the fixture: an active uid silence of insert-errors.
  state.silences.push({ id: "01a2317c-0000-7000-8000-000000000001", uid: "insert-errors", folder: null, series: null, start_ms: t0 - 5 * MIN, end_ms: t0 + 40 * MIN, note: "Disk change on ch-5", created_by: "user:bob", created_at: iso(t0 - 5 * MIN), cancelled_at: null, cancelled_by: null });

  const visible = () => ALERTS.filter((a) => !state.deleted.has(a.uid));
  const readOnlyAll = () => state.scenario === "readonly";
  const viewer = () => state.scenario === "viewer";
  const pgAway = () => state.scenario === "pgaway";
  const discord = () => (state.scenario.startsWith("discord-") ? state.scenario.slice(8) : null);
  const channelList = () => (discord() ? [...CHANNELS, DISCORD] : CHANNELS);
  /** The member `destination` of ops-discord for the variant of the scenario (30.17). A save (PUT) replaces the saved choice. */
  function destination() {
    const v = discord();
    if (v === "webhook") return { kind: "webhook" };
    if (v === "config") return { kind: "bot", source: "config", id: "111111111111111111", label: null, changed_by: null, changed_at: null, writable: false };
    const saved = state.discordChoice || (["set", "readonly", "busy"].includes(v) ? SAVED : v === "gone" ? { ...SAVED, id: "999", label: "Old Server › #old-alerts" } : null);
    const writable = v !== "readonly";
    return saved ? { kind: "bot", source: "state", id: saved.id, label: saved.label, changed_by: saved.changed_by, changed_at: saved.changed_at, writable }
      : { kind: "bot", source: "none", id: null, label: null, changed_by: null, changed_at: null, writable };
  }

  function silenceState(s, now) {
    if (s.cancelled_at || s.end_ms <= now) return "ended";
    return s.start_ms > now ? "pending" : "active";
  }

  function activeSilences(a, now) {
    return state.silences.filter((s) => silenceState(s, now) === "active" && (s.uid === a.uid || s.folder === a.folder)).sort((x, y) => x.end_ms - y.end_ms)
      .map((s) => ({ id: s.id, folder: s.folder, series: s.series, end_ms: s.end_ms }));
  }

  function escalation(a, opened, now) {
    const steps = a.notify.map((n, i) => {
      const due = opened + 30000 + (i === 0 ? 0 : (Number.parseInt(n.after, 10) || 0) * MIN);
      const silenced = activeSilences(a, now).length > 0;
      const st = due > now ? "later" : silenced && i > 0 ? "skipped" : "sent";
      return { step: i + 1, due_at: iso(due), state: st, channels: n.channels.map((c) => ({ name: c, notified: st === "sent" })) };
    });
    const next = steps.find((s) => s.state === "later");
    return { steps, next_step: next ? next.step : null, next_due_at: next ? next.due_at : null, stopped_by_silence: Boolean(next && a.stoppedBySilence) };
  }

  function seriesNow(a, now) {
    return a.keys.map((key, i) => {
      const inBreach = (a.breach || []).includes(key);
      const first = a.steps[0];
      let v;
      if (inBreach) v = first.is === "below" ? first.values[0] * (0.55 + 0.1 * i) : first.values[first.values.length - 1] * (1.2 + 0.25 * i);
      else v = a.base * (0.8 + 0.4 * rnd(a.uid, key, "now"));
      return { key, value: Math.round(v * 100) / 100, level: levelOf(a.steps, v) };
    });
  }

  function statusOf(a, now) {
    if (pgAway()) return null;
    const enabled = state.enabled[a.uid];
    const s = seriesNow(a, now);
    const breach = s.filter((x) => x.level).sort((x, y) => LEVEL_RANK[y.level] - LEVEL_RANK[x.level] || (x.key < y.key ? -1 : 1));
    const every = { "1m": MIN, "5m": 5 * MIN, "10m": 10 * MIN, "1h": HOUR }[a.every] || MIN;
    const lastAt = Math.floor(now / every) * every;
    const st = !enabled ? "disabled" : a.state;
    const incidents = [];
    if (enabled && (a.state === "firing" || a.state === "error")) {
      const opened = now - a.openedAgo;
      if (a.state === "firing") incidents.push({ id: `inc-${a.uid}-f`, kind: "firing", level: a.level, opened_at: iso(opened), reason: null, members_open: breach.length, members: breach.slice(0, 5), escalation: escalation(a, opened, now) });
      else incidents.push({ id: `inc-${a.uid}-e`, kind: "error", level: a.level, opened_at: iso(opened), reason: a.reason, members_open: 1, members: [{ key: "run", value: null, level: a.level }], escalation: escalation(a, opened, now) });
    }
    const worst = breach[0] || (s.length ? s[0] : null);
    const failing = a.failing;
    return {
      state: st, level: incidents.length ? a.level : null,
      since: !enabled ? (a.readOnly ? null : iso(now - (a.disabledAgo || HOUR))) : incidents.length ? incidents[0].opened_at : iso(now - 6 * HOUR),
      reason: st === "error" ? a.reason : null, scheduled: enabled && a.scheduled !== false,
      series_total: enabled ? s.length : 0, series_in_breach: enabled ? breach.length : 0,
      worst: enabled && a.state !== "error" && worst ? { key: worst.key, value: worst.value, level: worst.level } : null,
      series: enabled ? breach.slice(0, 5) : [],
      fire_in_ms: enabled && a.fireIn ? a.fireIn : null, clear_in_ms: enabled && a.clearIn ? a.clearIn : null,
      next_run_at: enabled && a.scheduled !== false ? iso(lastAt + every) : null,
      last_run: enabled ? { at: iso(lastAt), class: failing ? "error" : a.state === "error" && a.scheduled !== false ? "error" : "decided", code: failing ? failing.code : a.state === "error" ? "timeout" : null,
        ref: failing ? failing.ref : a.state === "error" ? "A" : null, duration_ms: 40 + Math.round(rnd(a.uid, "d") * 80), failing_since: failing ? iso(now - failing.since) : null } : null,
      incidents, silenced: activeSilences(a, now),
    };
  }

  function access(a) {
    const ro = a.readOnly || readOnlyAll();
    return { write: !ro && !viewer(), control: !ro && !viewer(), silence: !viewer(), history: !ro };
  }

  function item(a, now) {
    const ro = a.readOnly || readOnlyAll();
    return {
      uid: a.uid, folder: a.folder, title: a.title, enabled: state.enabled[a.uid], unit: a.unit, every: a.every, fire_after: a.fire_after, keep_firing_for: a.keep_firing_for,
      if_no_data: a.if_no_data || "error", if_error: a.if_error || "error", unknown_channels: a.unknown || [], version: ro ? 0 : state.versions[a.uid], updated_at: iso(now - 3 * DAY),
      steps: a.steps, notify: a.notify, etag: etagOf(a.uid, state.versions[a.uid] + (state.enabled[a.uid] ? 0 : 100)), updated_by: ro ? "external" : "user:bob", state: "valid",
      access: access(a), read_only: ro, store: ro ? (a.readOnly ? "vol" : "postgres") : "postgres", status: statusOf(a, now),
    };
  }

  function folders() {
    return FOLDERS.map((f) => {
      const ro = f.read_only || readOnlyAll();
      return { id: f.id, title: state.folderTitles[f.id], access: { write: !ro && !viewer(), silence: !viewer(), rename: !ro && !viewer() }, read_only: ro, store: f.store };
    }).sort((x, y) => (x.id < y.id ? -1 : 1));
  }

  const alerting = () => {
    if (pgAway()) return { running: false, reason: "state_unavailable", since: iso(Date.now() - 7 * MIN) };
    if (state.scenario === "noleader") return { running: false, reason: "no_leader", since: iso(Date.now() - 3 * MIN) };
    return { running: true, reason: null, since: null };
  };

  // --- the values, the spans and the runs (30.14) ----------------------------------------------------------------------------------------

  function episodes(a, from, to, now) {
    const spans = [];
    if (!state.enabled[a.uid]) spans.push({ kind: "disabled", from_ms: a.readOnly ? from : now - (a.disabledAgo || HOUR), to_ms: null });
    if (a.newAgo && now - a.newAgo > from) spans.push({ kind: "no_run", from_ms: from, to_ms: now - a.newAgo });
    if (a.state === "firing" && state.enabled[a.uid]) spans.push({ kind: "firing", level: a.level, from_ms: now - a.openedAgo, to_ms: null });
    if (a.state === "error" && state.enabled[a.uid]) spans.push({ kind: "error", level: a.level, from_ms: now - a.openedAgo, to_ms: null });
    // Two older episodes for the alerts that fire, and a silence of 1 h six hours ago for each alert of the ingest group.
    if (a.state === "firing") for (const back of [7 * HOUR, 15 * HOUR]) spans.push({ kind: "firing", level: "warning", from_ms: now - back, to_ms: now - back + 50 * MIN });
    if (a.folder === "ingest") spans.push({ kind: "silenced", from_ms: now - 11 * HOUR, to_ms: now - 10 * HOUR });
    for (const s of state.silences) if ((s.uid === a.uid || s.folder === a.folder) && s.start_ms < to) spans.push({ kind: "silenced", from_ms: s.start_ms, to_ms: s.cancelled_at ? Date.parse(s.cancelled_at) : s.end_ms > now ? null : s.end_ms });
    return spans.filter((s) => (s.to_ms === null ? now : s.to_ms) > from && s.from_ms < to).sort((x, y) => y.from_ms - x.from_ms);
  }

  function valueAt(a, key, t, spans) {
    const first = a.steps[0];
    const inSpan = spans.some((s) => s.kind === "firing" && t >= s.from_ms && t < (s.to_ms === null ? Infinity : s.to_ms));
    const breachKey = (a.breach || []).includes(key) || (!(a.breach || []).length && key === a.keys[0]);
    const wave = Math.sin(t / (2.3 * HOUR) + rnd(a.uid, key) * 6) * 0.15 + (rnd(a.uid, key, Math.floor(t / (5 * MIN))) - 0.5) * 0.12;
    if (inSpan && breachKey) return first.is === "below" ? first.values[0] * (0.6 + wave / 2) : first.values[first.values.length - 1] * (1.25 + wave);
    return Math.max(0, a.base * (1 + wave) * (0.7 + 0.6 * rnd(a.uid, key)));
  }

  function values(a, q, now) {
    const from = Number(q.get("from_ms"));
    const to = Number(q.get("to_ms"));
    const maxPoints = Number(q.get("max_points"));
    const maxSeries = Number(q.get("max_series"));
    const w = Math.ceil((to - from) / maxPoints);
    const every = { "1m": MIN, "5m": 5 * MIN, "10m": 10 * MIN, "1h": HOUR }[a.every] || MIN;
    const spans = episodes(a, from, to, now);
    const start = Math.max(from, a.newAgo ? now - a.newAgo : from);
    const runs = [];
    if (state.enabled[a.uid]) for (let t = Math.ceil(start / every) * every; t < Math.min(to, now); t += every) runs.push(t);
    const series = a.keys.map((key) => {
      const byBucket = new Map();
      for (const t of runs) {
        const i = Math.floor((t - from) / w);
        const v = Math.round(valueAt(a, key, t, spans) * 100) / 100;
        const lv = levelOf(a.steps, v);
        const old = byBucket.get(i);
        if (!old || (LEVEL_RANK[lv] || 0) >= (LEVEL_RANK[old[2]] || 0)) byBucket.set(i, [t, v, lv]);
      }
      return { key, points: [...byBucket.entries()].sort((x, y) => x[0] - y[0]).map(([, p]) => p) };
    });
    const rank = (s) => Math.max(0, ...s.points.map((p) => LEVEL_RANK[p[2]] || 0));
    series.sort((x, y) => rank(y) - rank(x) || (x.key < y.key ? -1 : 1));
    return { from_ms: from, to_ms: to, bucket_ms: w, more: Math.max(0, series.length - maxSeries), truncated: false, read_from_ms: null, series: series.slice(0, maxSeries), spans, spans_truncated: false };
  }

  function runs(a, q, now) {
    const from = Number(q.get("from_ms"));
    const to = Number(q.get("to_ms"));
    const w = Math.ceil((to - from) / Number(q.get("max_points")));
    const every = { "1m": MIN, "5m": 5 * MIN, "10m": 10 * MIN, "1h": HOUR }[a.every] || MIN;
    const buckets = new Map();
    if (state.enabled[a.uid] && a.scheduled !== false) {
      const start = Math.max(from, a.newAgo ? now - a.newAgo : from);
      for (let t = Math.ceil(start / every) * every; t < Math.min(to, now); t += every) {
        const i = Math.floor((t - from) / w);
        const r = rnd(a.uid, "run", t);
        const failed = (a.failing && t > now - a.failing.since) || (a.state === "error" && t > now - a.openedAgo) || r > 0.985;
        const d = Math.round(30 + r * 120 + (r > 0.97 ? 16000 : 0));
        const b = buckets.get(i) || { start_ms: from + i * w, count: 0, first_ms: t, last_ms: t, ds: [], failed: 0, failed_code: null, slow: 0 };
        b.count += 1;
        b.last_ms = t;
        b.ds.push(d);
        if (failed) {
          b.failed += 1;
          b.failed_code = a.failing ? a.failing.code : "timeout";
        } else if (d > 15000) b.slow += 1;
        buckets.set(i, b);
      }
    }
    return {
      from_ms: from, to_ms: to, bucket_ms: w, slow_ms: 15000, truncated: false, read_from_ms: null,
      buckets: [...buckets.values()].map((b) => {
        const ds = b.ds.sort((x, y) => x - y);
        return { start_ms: b.start_ms, count: b.count, first_ms: b.first_ms, last_ms: b.last_ms, max_ms: ds[ds.length - 1], median_ms: ds[Math.floor((ds.length - 1) / 2)], failed: b.failed, failed_code: b.failed_code, slow: b.slow };
      }),
    };
  }

  function folderValues(q, now) {
    const folder = q.get("folder");
    const list = visible().filter((a) => a.folder === folder);
    const alerts = list.map((a) => {
      const v = values(a, new URLSearchParams({ from_ms: q.get("from_ms"), to_ms: q.get("to_ms"), max_points: q.get("max_points"), max_series: "50" }), now);
      const first = a.steps[0];
      const dist = (x) => (first.is === "above" ? x - first.values[0] : first.is === "below" ? first.values[0] - x : 0);
      const byBucket = new Map();
      for (const s of v.series) for (const p of s.points) {
        const i = Math.floor((p[0] - v.from_ms) / v.bucket_ms);
        const old = byBucket.get(i);
        if (!old || (LEVEL_RANK[p[2]] || 0) > (LEVEL_RANK[old[2]] || 0) || ((LEVEL_RANK[p[2]] || 0) === (LEVEL_RANK[old[2]] || 0) && dist(p[1]) > dist(old[1]))) byBucket.set(i, p);
      }
      return { uid: a.uid, points: [...byBucket.entries()].sort((x, y) => x[0] - y[0]).map(([, p]) => p), spans: v.spans, spans_truncated: false };
    });
    return { folder, from_ms: Number(q.get("from_ms")), to_ms: Number(q.get("to_ms")), bucket_ms: Math.ceil((Number(q.get("to_ms")) - Number(q.get("from_ms"))) / Number(q.get("max_points"))), more: 0, truncated: false, read_from_ms: null, alerts };
  }

  // --- documents, incidents, messages ------------------------------------------------------------------------------------------------------

  function document(a) {
    if (state.saved[a.uid]) return { ...state.saved[a.uid], enabled: state.enabled[a.uid] };
    return {
      format_version: 1, uid: a.uid, title: a.title, enabled: state.enabled[a.uid], unit: a.unit, every: a.every,
      queries: [{ ref: "A", source: "logs", format: "time_series", sql: ["SELECT $__timeInterval(ts) AS t, avg(v) AS value", "FROM metrics", "WHERE $__timeFilter(ts)", "GROUP BY t ORDER BY t"], time_from: "now-10m", min_interval: "1m", max_data_points: 60 }],
      expressions: [{ ref: "B", kind: "reduce", input: "A", function: "last", mode: "drop_non_numeric" }, { ref: "C", kind: "threshold", input: "B", steps: a.steps }],
      condition: "C", fire_after: a.fire_after, keep_firing_for: a.keep_firing_for, if_no_data: a.if_no_data || "error", if_error: a.if_error || "error", notify: a.notify,
    };
  }

  function incidentItems(a, now) {
    const st = statusOf(a, now);
    const out = [];
    for (const inc of (st && st.incidents) || []) out.push({ id: inc.id, uid: a.uid, folder: a.folder, kind: inc.kind, level: inc.level, open: true, opened_at: inc.opened_at, closed_at: null, reason: inc.reason, members_total: inc.members_open, members: inc.members.map((m) => m.key) });
    if (a.state === "firing") {
      for (const back of [7 * HOUR, 15 * HOUR]) out.push({ id: `inc-${a.uid}-old-${back}`, uid: a.uid, folder: a.folder, kind: "firing", level: "warning", open: false, opened_at: iso(now - back), closed_at: iso(now - back + 50 * MIN), reason: null, members_total: 1, members: [a.keys[0]] });
    }
    return out;
  }

  function incidentDetail(id, now) {
    for (const a of visible()) {
      const found = incidentItems(a, now).find((i) => i.id === id);
      if (!found) continue;
      const opened = Date.parse(found.opened_at);
      const messages = [];
      const word = found.kind === "error" ? "ERROR" : "FIRING";
      a.notify.forEach((n, i) => {
        const due = opened + 30000 + (i === 0 ? 0 : (Number.parseInt(n.after, 10) || 0) * MIN);
        if (due > now) return;
        for (const c of n.channels) {
          const hidden = !CHANNELS.some((x) => x.name === c);
          const failed = c === "team-discord";
          messages.push({ kind: "opened", seq: 0, step: i + 1, channel: c, level: found.level, state: "done", reason: null, created_at: iso(due),
            text: `[${found.level}] ${word} ${a.title} (${a.uid})\nstep: ${i + 1} of ${a.notify.length}\nseries: ${found.members.join(", ")}`,
            delivery: hidden ? null : { result: failed ? "failed" : "sent", attempts: failed ? 3 : 1, first_attempt_at: iso(due + 1000), last_attempt_at: iso(due + 4000), due_at: null, class: failed ? "http_status" : null, status: failed ? 403 : 200, remote_code: null, targets: null, detail: failed ? "status 403, 3 attempts: final" : "status 200, 1 attempt" } });
        }
      });
      if (!found.open) for (const c of a.notify[0].channels) messages.push({ kind: "recovered", seq: 1, step: 1, channel: c, level: found.level, state: "done", reason: null, created_at: found.closed_at, text: `[${found.level}] RECOVERED ${a.title} (${a.uid})`, delivery: null });
      const st = statusOf(a, now);
      const esc = st && st.incidents.find((x) => x.id === id);
      const next = esc && esc.escalation.next_step ? { step: esc.escalation.next_step, due_at: esc.escalation.next_due_at, channels: a.notify[esc.escalation.next_step - 1].channels, stopped_by_silence: esc.escalation.stopped_by_silence } : null;
      return { ...found, transitions_total: 2, messages_total: messages.length,
        members: found.members.map((k, i) => ({ key: k, level: found.level, value: found.kind === "error" ? null : 10 + i, joined_at: found.opened_at, left_at: found.open ? null : found.closed_at, leave_reason: found.open ? null : "recovered" })),
        transitions: [{ at: found.opened_at, kind: "incident_open", key: null, level: found.level, detail: null }, ...(found.level === "critical" && found.open ? [{ at: iso(opened + 5 * MIN), kind: "level_rise", key: null, level: "critical", detail: null }] : [])],
        messages, next_step: next };
    }
    return null;
  }

  // --- the router ---------------------------------------------------------------------------------------------------------------------------

  const ok = (body, status = 200) => ({ status, body });
  const err = (status, code, message, extra = {}) => ({ status, body: { error: { code, message, retryable: status === 503, ...extra } } });

  function session() {
    const enabled = state.scenario !== "off";
    return {
      mode: "authzen", subject: viewer() ? "user:viewer" : "user:bob", editing: !readOnlyAll(),
      stores: readOnlyAll() ? [{ id: "vol", kind: "volume", title: null, primary: true, read_only: true }] : [{ id: "postgres", kind: "postgres", title: null, primary: true, read_only: false }, { id: "vol", kind: "volume", title: "Reports", primary: false, read_only: true }],
      query_inspect: false, repeat_limits: { panel: 24, section: 12, dashboard: 120 }, transform_max_cells: 10000000, list_filters_min_dashboards: 6, geomap: null,
      alerting: enabled ? { enabled: true, min_interval_ms: 30000, max_evaluation_time_ms: 30000, group_window_ms: 30000, repeat_interval_ms: 14400000, max_silence_ms: 604800000, quick_silence_ms: 3600000, max_series: 1000,
        value_retention_ms: 2592000000, incident_retention_ms: 7776000000, transition_retention_ms: 2592000000,
        parse_limits: { queries: 8, expressions: 16, math_bytes: 1024, math_tokens: 256, math_depth: 32, threshold_steps: 4, notify_steps: 4, step_channels: 8, alert_bytes: 1048576, sql_bytes: 262144, title_chars: 128, series_key_bytes: 512, note_chars: 500, errors: 200, warnings: 200 } } : { enabled: false },
      version: "0.7.0-dev", build: "harness", refresh_choices: ["10s", "30s", "1m", "5m", "15m", "30m", "1h", "2h", "1d"],
      limits: { document_bytes: 4194304, sql_bytes: 262144, variable_values: 10000, value_bytes: 1024, max_data_points: 10000, query_body_bytes: 262144 },
    };
  }

  /** Answers one request: `{ status, body }`, or null for a path that this fake does not know. `headers` has the names in lower case. */
  function handle(method, path, query, body, headers = {}) {
    const now = Date.now();
    state.log.push({ at: now, method, path: `${path}${query.toString() ? `?${query}` : ""}` });
    if (path === "/api/session") return ok(session());
    if (path === "/api/folders") return ok({ items: [] });
    if (path === "/api/dashboards") return ok({ items: [], next: null });
    if (state.scenario === "off" && path.startsWith("/api/")) return err(404, "alerting_disabled", "Alerting is off.");
    const alertsList = () => visible().map((a) => item(a, now)).sort((x, y) => (x.folder + x.title < y.folder + y.title ? -1 : 1));
    if (path === "/api/alerts" && method === "GET") return ok({ alerting: alerting(), folders: folders(), items: alertsList(), next: null });
    if (path === "/api/channels" && method === "GET") {
      return ok({ alerting: alerting(), items: channelList().map((c) => ({ name: c.name, type: c.type, label: c.label, ...(c === DISCORD ? { destination: destination() } : {}),
        last_send: pgAway() || !c.last ? null : { word: "FIRING", result: c.last, ended_at: iso(now - (c.last === "sent" ? 9 : 31) * MIN), detail: c.last === "sent" ? "status 200, 1 attempt" : "status 403, 3 attempts: final", failed_in_a_row: c.inRow || 0 } })) });
    }
    // The targets and the choice of the Discord channel (30.17). The fake has no check of the right: "readonly" gives writable = false and 403.
    const target = /^\/api\/channels\/ops-discord\/(targets|target)$/.exec(path);
    if (target && discord()) {
      const v = discord();
      if (v === "readonly") return err(403, "forbidden", "No right.", { action: "alert.channel.write" });
      if (v === "config") return err(409, "target_fixed", "The file fixes the channel.");
      if (target[1] === "targets" && method === "GET") {
        if (v === "token") return err(502, "channel_failed", "The list of the Discord channels was not read: status 401, class status.", { channel: DISCORD.name, reason: "status", status: 401, remote_code: null });
        if (v === "busy") return err(503, "server_busy", "Wait.");
        return ok({ guilds: v === "noserver" ? [] : GUILDS });
      }
      if (target[1] === "target" && method === "PUT") {
        const found = GUILDS.flatMap((g) => g.channels.map((c) => ({ id: c.id, label: `${g.name} › #${c.name}` }))).find((c) => c.id === (body && body.id));
        if (!found) return err(422, "bad_target", "The bot cannot send to this Discord channel.");
        state.discordChoice = { ...found, changed_by: "bob", changed_at: iso(now) };
        return ok({ channel: DISCORD.name, destination: destination() });
      }
    }
    let m = /^\/api\/channels\/([a-z0-9-]+)\/(sends|test)$/.exec(path);
    if (m) {
      const c = channelList().find((x) => x.name === m[1]);
      if (!c) return err(404, "not_found", "Not found.");
      if (m[2] === "test" && c === DISCORD && destination().source === "none") return err(409, "no_destination", "No destination.");
      if (m[2] === "test") return c.last === "failed" ? err(502, "channel_failed", "status 403: final", { channel: c.name, reason: "http_status", status: 403, remote_code: null }) : ok({ channel: c.name, type: c.type, sent: true, at: iso(now), elapsed_ms: 412 });
      if (pgAway()) return err(503, "alerting_unavailable", "The alert state database does not answer.");
      const failedOnly = query.get("result") === "failed";
      const n = Number(query.get("limit"));
      const items = [];
      for (let i = 0; i < 14; i++) {
        const st = c.last === "failed" && i < 3 ? "failed" : i % 6 === 4 ? "suppressed" : c.last ? "sent" : "cancelled";
        if (failedOnly && st !== "failed") continue;
        items.push({ ended_at: iso(now - (31 + i * 47) * MIN), status: st, uid: "api-errors", title: "API error rate", word: st === "suppressed" ? null : "FIRING", detail: st === "failed" ? "status 403, 3 attempts: final" : st === "sent" ? "status 200, 1 attempt" : "silenced", text: null });
      }
      return ok({ channel: c.name, items: items.slice(0, n) });
    }
    if (path === "/api/sources") return ok({ items: [{ id: "logs", kind: "clickhouse", label: "Logs", state: "up" }] });
    // Validate (30.11): this fake finds no problem. The builder needs the answer to make Save active (30a.13).
    if (path === "/api/alerts/validate" && method === "POST") return ok({ valid: true, etag: null, canonical: null, warnings: [], errors: [] });
    // Dry run (30.12): two series of query A for 10 min, then Reduce B and Threshold C. A frame time is in Unix seconds (7.16).
    if (path === "/api/alerts/dry-run" && method === "POST") {
      const at = now - (now % 60000);
      const times = [];
      const hosts = [];
      const vals = [];
      for (const [h, base] of [["ch-1", 2], ["ch-2", 8]]) {
        for (let i = 0; i < 10; i++) {
          times.push((at - 600000 + i * 60000) / 1000);
          hosts.push(h);
          vals.push(base + (i % 4));
        }
      }
      return ok({ at: iso(at), duration_ms: 120, class: "decided", code: null, ref: null, reason: null, option: null, truncated: false,
        condition: [{ key: "host=ch-1", value: 3, verdict: "clear", level: null }, { key: "host=ch-2", value: 9, verdict: "breach", level: "warning" }],
        refs: [{ ref: "A", kind: "query", type: "series", result: "ok", code: null, from_ms: at - 600000, to_ms: at, frame: { query_id: "019a6b3c-6f1e-7d2a-9b4c-1e2f3a4b5c6d", interval_ms: 60000, rows: 20,
          columns: [{ name: "t", type: "DateTime64(3)", kind: "time" }, { name: "host", type: "String", kind: "text" }, { name: "value", type: "Float64", kind: "number" }], values: [times, hosts, vals],
          stats: { elapsed_ms: 40, read_rows: 20, read_bytes: 640, result_bytes: 320 } } },
        { ref: "B", kind: "reduce", type: "numbers", result: "ok", code: null, items: [{ labels: { host: "ch-1" }, value: 3 }, { labels: { host: "ch-2" }, value: 9 }] },
        { ref: "C", kind: "threshold", type: "numbers", result: "ok", code: null, items: [{ labels: { host: "ch-1" }, value: 0, level: null }, { labels: { host: "ch-2" }, value: 1, level: "warning" }] }] });
    }
    if (path === "/api/alert-values") return pgAway() ? err(503, "alerting_unavailable", "The alert state database does not answer.") : ok(folderValues(query, now));
    if (path === "/api/incidents" && method === "GET") {
      if (pgAway()) return err(503, "alerting_unavailable", "The alert state database does not answer.");
      let items = visible().flatMap((a) => incidentItems(a, now));
      if (query.get("uid")) items = items.filter((i) => i.uid === query.get("uid"));
      if (query.get("open") === "false") items = items.filter((i) => !i.open);
      items.sort((x, y) => (query.get("order") === "closed" ? Date.parse(y.closed_at) - Date.parse(x.closed_at) : Date.parse(y.opened_at) - Date.parse(x.opened_at)));
      return ok({ items: items.slice(0, Number(query.get("limit") || 100)), next: null });
    }
    m = /^\/api\/incidents\/([^/]+)$/.exec(path);
    if (m) {
      const d = incidentDetail(decodeURIComponent(m[1]), now);
      return d ? ok(d) : err(404, "not_found", "Not found.");
    }
    if (path === "/api/silences" && method === "GET") {
      if (pgAway()) return err(503, "alerting_unavailable", "The alert state database does not answer.");
      const uid = query.get("uid");
      const a = ALERTS.find((x) => x.uid === uid);
      const items = state.silences.filter((s) => !uid || s.uid === uid || (a && s.folder === a.folder)).map((s) => ({ ...s, state: silenceState(s, now) })).sort((x, y) => y.end_ms - x.end_ms);
      return ok({ items, next: null });
    }
    if (path === "/api/silences" && method === "POST") {
      if (viewer()) return err(403, "forbidden", "Forbidden.", { action: "alert.control" });
      if (!body || !(typeof body.note === "string" && body.note.length)) return err(400, "bad_request", "The note is missing.");
      if (body.end_ms <= now) return err(422, "invalid_silence", "The end is in the past.", { reason: "ended" });
      const s = { id: `01a2317c-0000-7000-8000-${String(++state.seq).padStart(12, "0")}`, uid: body.uid || null, folder: body.folder || null, series: body.series ?? null, start_ms: body.start_ms, end_ms: body.end_ms, note: body.note,
        created_at: iso(now), created_by: "user:bob", cancelled_at: null, cancelled_by: null };
      state.silences.push(s);
      return ok({ ...s, state: silenceState(s, now) }, 201);
    }
    m = /^\/api\/silences\/([^/]+)$/.exec(path);
    if (m && method === "DELETE") {
      const s = state.silences.find((x) => x.id === m[1]);
      if (!s) return err(404, "not_found", "Not found.");
      if (!s.cancelled_at && s.end_ms > now) {
        s.cancelled_at = iso(now);
        s.cancelled_by = "user:bob";
      }
      return ok({ id: s.id, state: "ended", cancelled_at: s.cancelled_at, cancelled_by: s.cancelled_by });
    }
    m = /^\/api\/folders\/([a-z0-9-]+)$/.exec(path);
    if (m && method === "PUT") {
      if (Object.values(state.folderTitles).includes(body.title)) return err(409, "conflict", "A folder has this title.");
      state.folderTitles[m[1]] = body.title;
      return ok({ id: m[1], title: body.title });
    }
    m = /^\/api\/alerts\/([a-z0-9-]+)(?:\/(values|runs|history|control|move|restore)(?:\/(\d+))?)?$/.exec(path);
    if (m) {
      const a = visible().find((x) => x.uid === m[1]);
      if (!a) return err(404, "not_found", "Not found.");
      const sub = m[2];
      if (!sub && method === "GET") return ok({ ...item(a, now), document: document(a) });
      if (!sub && method === "PUT") {
        if (a.readOnly || readOnlyAll()) return err(403, "read_only_store", "This instance is read-only. It cannot be changed.");
        const current = item(a, now);
        if (headers["if-match"] !== `"${current.etag}"`) return err(409, "conflict", "The alert changed.", { current_etag: current.etag, current_version: current.version, current_folder: a.folder });
        state.versions[a.uid] += 1;
        state.saved[a.uid] = body.document;
        const next = item(a, now);
        return ok({ uid: a.uid, folder: a.folder, etag: next.etag, version: next.version, saved_at: iso(now), saved_by: "user:bob", noop: false, warnings: [] });
      }
      if (!sub && method === "DELETE") {
        state.deleted.add(a.uid);
        return ok({ uid: a.uid, version: state.versions[a.uid] + 1, deleted: true, saved_at: iso(now), saved_by: "user:bob" });
      }
      if (sub === "values") return pgAway() ? err(503, "alerting_unavailable", "The alert state database does not answer.") : ok(values(a, query, now));
      if (sub === "runs") return pgAway() ? err(503, "alerting_unavailable", "The alert state database does not answer.") : ok(runs(a, query, now));
      if (sub === "control" && method === "POST") {
        if (a.readOnly || readOnlyAll()) return err(403, "read_only_store", "This instance is read-only. It cannot be changed.");
        if (viewer()) return err(403, "forbidden", "Forbidden.", { action: "alert.control" });
        state.enabled[a.uid] = body.enabled === true;
        state.versions[a.uid] += 1;
        return ok({ uid: a.uid, enabled: state.enabled[a.uid], etag: etagOf(a.uid, state.versions[a.uid]), version: state.versions[a.uid], saved_at: iso(now), saved_by: "user:bob", noop: false });
      }
      if (sub === "history" && m[3]) {
        const n = Number(m[3]);
        return ok({ version: n, kind: n === 1 ? "create" : "save", etag: etagOf(a.uid, n), saved_at: iso(now - (7 - n) * DAY), saved_by: "user:bob", message: "", folder: a.folder, size: 1700,
          document: { ...document(a), every: n % 2 ? a.every : "2m", notify: n < 4 ? [a.notify[0]] : a.notify } });
      }
      if (sub === "history") {
        const items = [];
        for (let n = state.versions[a.uid]; n >= 1; n--) items.push({ version: n, kind: n === 1 ? "create" : n === 5 ? "disable" : n === 6 && a.uid === "db-backup" ? "disable" : "save", etag: etagOf(a.uid, n), saved_at: iso(now - (7 - n) * DAY), saved_by: n % 2 ? "user:bob" : "user:carol", message: n === 3 ? "Raise the limit" : "", folder: a.folder, size: 1700 });
        return ok({ items, next: null });
      }
    }
    return null;
  }

  return { state, handle, setScenario: (name) => { state.scenario = name; state.discordChoice = null; } };
}
