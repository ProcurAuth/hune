// SPDX-License-Identifier: MIT OR Apache-2.0
// A fake of the routes of section 30 for the harness of the tab Builder (tests/alert-builder/index.html). Not shipped: the page never loads it.
// The answers have the shapes of 30.5 to 30.17. The fake validator gives `missing_member` for each absent member of the tables of 22.2 and
// 23.3 to 23.19, and a few rules across members, so that the builder shows its places. The real validator is the server (23.25).

const QUERY = ["ref", "source", "format", "sql", "time_from", "min_interval", "max_data_points"];
const KIND = { reduce: ["ref", "kind", "input", "function", "mode"], math: ["ref", "kind", "expression"], resample: ["ref", "kind", "input", "window", "function"], threshold: ["ref", "kind", "input", "steps"] };
const TOP = ["format_version", "uid", "title", "enabled", "unit", "every", "queries", "expressions", "condition", "fire_after", "keep_firing_for", "if_no_data", "if_error", "notify"];
const RANK = { info: 0, warning: 1, critical: 2 };

const err = (pointer, code, message, column = null) => ({ pointer, code, message, line: null, column });

/** A small copy of the checks of 22.4 for the harness: enough to place each kind of problem. */
export function fakeValidate(doc, { channels = [], sources = [] } = {}) {
  const errors = [];
  const has = (o, k) => o && typeof o === "object" && Object.hasOwn(o, k);
  for (const k of TOP) if (!has(doc, k)) errors.push(err(`/${k}`, "missing_member", `member ${k} is absent`));
  const queries = Array.isArray(doc.queries) ? doc.queries : [];
  const exprs = Array.isArray(doc.expressions) ? doc.expressions : [];
  queries.forEach((q, i) => {
    for (const k of QUERY) if (!has(q, k)) errors.push(err(`/queries/${i}/${k}`, "missing_member", `member ${k} is absent`));
    if (has(q, "max_data_points") && !(Number.isInteger(q.max_data_points) && q.max_data_points >= 1 && q.max_data_points <= 10000)) errors.push(err(`/queries/${i}/max_data_points`, "out_of_range", "max_data_points must be 1 to 10000"));
    if (typeof q.source === "string" && sources.length && !sources.includes(q.source)) errors.push(err(`/queries/${i}/source`, "bad_reference", `source ${q.source} is not in the configuration`));
    if (Array.isArray(q.sql) && q.sql.some((l) => /\$[a-z]+\b/.test(l) && !/\$__/.test(l))) errors.push(err(`/queries/${i}/sql/${q.sql.findIndex((l) => /\$[a-z]+\b/.test(l))}`, "not_permitted", "an alert has no variable"));
  });
  exprs.forEach((e, i) => {
    const fields = KIND[e && e.kind];
    if (!fields) {
      errors.push(has(e, "kind") ? err(`/expressions/${i}/kind`, "bad_format", `kind ${JSON.stringify(e.kind)} is not in its list`) : err(`/expressions/${i}/kind`, "missing_member", "member kind is absent"));
      return;
    }
    for (const k of fields) if (!has(e, k)) errors.push(err(`/expressions/${i}/${k}`, "missing_member", `member ${k} is absent`));
    if (e.kind === "math" && typeof e.expression === "string" && /[-+*/%<>=&|]\s*$/.test(e.expression)) errors.push(err(`/expressions/${i}/expression`, "bad_format", "an operand is absent at the end of the text", e.expression.length + 1));
    if (e.kind === "threshold" && Array.isArray(e.steps)) {
      if (!e.steps.length) errors.push(err(`/expressions/${i}/steps`, "out_of_range", "steps has 1 to 4 levels"));
      e.steps.forEach((l, k) => {
        for (const m of ["severity", "is", "values"]) if (!has(l, m)) errors.push(err(`/expressions/${i}/steps/${k}/${m}`, "missing_member", `member ${m} is absent`));
        const prev = e.steps[k - 1];
        if (k > 0 && prev && l && RANK[l.severity] !== undefined && RANK[prev.severity] !== undefined && RANK[l.severity] <= RANK[prev.severity]) {
          errors.push(err(`/expressions/${i}/steps/${k}/severity`, RANK[l.severity] === RANK[prev.severity] ? "not_unique" : "not_ordered", `steps/${k} must have a higher severity than steps/${k - 1}`));
        }
        if (k > 0 && prev && l && l.is === prev.is && l.is === "above" && Array.isArray(l.values) && Array.isArray(prev.values) && !(l.values[0] > prev.values[0])) {
          errors.push(err(`/expressions/${i}/steps/${k}/values`, "not_stricter", `steps/${k} must be stricter than steps/${k - 1}: a value above ${prev.values[0]}; value ${l.values[0]}`));
        }
      });
    }
  });
  // X1, X2, X6 and X7 in short.
  const refs = [...queries, ...exprs].map((x) => x && x.ref);
  refs.forEach((r, i) => {
    if (typeof r === "string" && refs.indexOf(r) !== i) errors.push(err(i < queries.length ? `/queries/${i}/ref` : `/expressions/${i - queries.length}/ref`, "not_unique", `ref ${r} is used two times`));
  });
  exprs.forEach((e, i) => {
    if (e && typeof e.input === "string" && !refs.slice(0, queries.length + i).includes(e.input)) errors.push(err(`/expressions/${i}/input`, "bad_reference", `input ${e.input} is not an earlier ref`));
  });
  if (typeof doc.condition === "string") {
    const target = exprs.find((e) => e && e.ref === doc.condition);
    if (!target) errors.push(err("/condition", "bad_reference", `condition ${doc.condition} names no ref`));
    else if (target.kind !== "threshold") errors.push(err("/condition", "not_threshold", `condition ${doc.condition} is not a Threshold`));
  }
  const read = new Set();
  for (const e of exprs) {
    if (!e) continue;
    if (typeof e.input === "string") read.add(e.input);
    if (typeof e.expression === "string") for (const m of e.expression.matchAll(/\$([A-Za-z][A-Za-z0-9_]*)/g)) read.add(m[1]);
  }
  refs.forEach((r, i) => {
    if (typeof r === "string" && r !== doc.condition && !read.has(r) && typeof doc.condition === "string") errors.push(err(i < queries.length ? `/queries/${i}/ref` : `/expressions/${i - queries.length}/ref`, "not_used", `ref ${r} is not read by a later expression`));
  });
  (Array.isArray(doc.notify) ? doc.notify : []).forEach((s, k) => {
    for (const m of ["after", "channels"]) if (!has(s, m)) errors.push(err(`/notify/${k}/${m}`, "missing_member", `member ${m} is absent`));
    if (k === 0 && has(s, "after") && s.after !== "0m") errors.push(err("/notify/0/after", "out_of_range", "after of step 1 must be 0m"));
    (Array.isArray(s.channels) ? s.channels : []).forEach((c, j) => {
      // An item is a name, or an object { channel, to, label } of a destination (22.2, 22.8).
      if (c !== null && typeof c === "object") {
        has(c, "channel") || errors.push(err(`/notify/${k}/channels/${j}/channel`, "missing_member", "member channel is absent"));
        has(c, "to") || errors.push(err(`/notify/${k}/channels/${j}/to`, "missing_member", "member to is absent"));
        has(c, "label") || errors.push(err(`/notify/${k}/channels/${j}/label`, "missing_member", "member label is absent"));
        if (channels.length && typeof c.channel === "string" && !channels.includes(c.channel)) errors.push(err(`/notify/${k}/channels/${j}/channel`, "bad_reference", `channel ${c.channel} is not in the configuration`));
        if (typeof c.label === "string" && (c.label.length < 1 || c.label.length > 100)) errors.push(err(`/notify/${k}/channels/${j}/label`, "out_of_range", "label has 1 to 100 characters"));
        return;
      }
      if (channels.length && !channels.includes(c)) errors.push(err(`/notify/${k}/channels/${j}`, "bad_reference", `channel ${c} is not in the configuration`));
    });
  });
  // 22.8 rule 4: format_version is 2 if and only if one item is an object.
  const hasObject = (Array.isArray(doc.notify) ? doc.notify : []).some((s) => Array.isArray(s && s.channels) && s.channels.some((c) => c !== null && typeof c === "object"));
  if (has(doc, "format_version") && doc.format_version !== (hasObject ? 2 : 1)) errors.push(err("/format_version", "bad_format", hasObject ? "an object item needs format_version 2" : "format_version 2 needs one object item"));
  return errors;
}

// A deterministic frame: 3 series of 60 points (time_series), or 3 rows (table). A frame time is in Unix seconds (7.16).
function frameOf(q, at) {
  const t0 = Date.parse(at) - 600000;
  const hosts = ["ch-1", "ch-3", "ch-5"];
  if (q.format === "time_series") {
    const times = [];
    const host = [];
    const values = [];
    hosts.forEach((h, s) => {
      for (let i = 0; i < 60; i++) {
        times.push((t0 + i * 10000) / 1000);
        host.push(h);
        values.push(Math.round((4 + s * 7 + 3 * Math.sin(i / 6 + s) + (s === 2 && i > 45 ? 14 : 0)) * 100) / 100);
      }
    });
    return { query_id: "019a6b3c-6f1e-7d2a-9b4c-1e2f3a4b5c6d", interval_ms: 10000, rows: times.length,
      columns: [{ name: "t", type: "DateTime64(3)", kind: "time" }, { name: "host", type: "String", kind: "text" }, { name: "error_pct", type: "Float64", kind: "number" }],
      values: [times, host, values], stats: { elapsed_ms: 81, read_rows: 1600, read_bytes: 20480, result_bytes: 960 } };
  }
  return { query_id: "019a6b3c-6f1e-7d2a-9b4c-1e2f3a4b5c6e", interval_ms: 300000, rows: 3,
    columns: [{ name: "host", type: "String", kind: "text" }, { name: "up", type: "Float64", kind: "number" }],
    values: [hosts, [1, 1, 0]], stats: { elapsed_ms: 12, read_rows: 3, read_bytes: 96, result_bytes: 48 } };
}

/** A fake Dry run (30.12): the frames of the queries, Reduce `last`/`mean`/`max`/`min` of the series, and the levels `above`/`below`. */
export function fakeDryRun(doc, at = "2026-12-01T12:03:00.000Z") {
  const refs = [];
  const items = new Map();
  for (const q of doc.queries) {
    const frame = frameOf(q, at);
    refs.push({ ref: q.ref, kind: "query", type: q.format === "time_series" ? "series" : "numbers", result: "ok", code: null, from_ms: Date.parse(at) - 600000, to_ms: Date.parse(at), frame });
    if (q.format === "time_series") {
      const per = new Map();
      frame.values[1].forEach((h, i) => {
        if (!per.has(h)) per.set(h, { labels: { host: h }, times: [], values: [] });
        per.get(h).times.push(frame.values[0][i] * 1000);
        per.get(h).values.push(frame.values[2][i]);
      });
      items.set(q.ref, { type: "series", items: [...per.values()] });
    } else items.set(q.ref, { type: "numbers", items: frame.values[0].map((h, i) => ({ labels: { host: h }, value: frame.values[1][i] })) });
  }
  let condition = null;
  for (const e of doc.expressions) {
    const input = items.get(e.input) || items.get(((e.expression || "").match(/\$([A-Za-z][A-Za-z0-9_]*)/) || [])[1]);
    if (!input) {
      refs.push({ ref: e.ref, kind: e.kind, type: null, result: "not_run", code: null });
      continue;
    }
    let out;
    if (e.kind === "reduce" || (e.kind === "math" && input.type === "numbers")) {
      const fn = { last: (v) => v[v.length - 1], mean: (v) => v.reduce((a, b) => a + b, 0) / v.length, max: (v) => Math.max(...v), min: (v) => Math.min(...v), total: (v) => v.reduce((a, b) => a + b, 0), count: (v) => v.length }[e.function] || ((v) => v[v.length - 1]);
      out = { type: "numbers", items: input.items.map((x) => ({ labels: x.labels, value: Math.round((x.values ? fn(x.values) : x.value) * 100) / 100 })) };
    } else if (e.kind === "threshold") {
      const steps = (e.steps || []).filter((l) => l && Array.isArray(l.values));
      out = { type: "numbers", items: input.items.map((x) => {
        let level = null;
        for (const l of steps) if ((l.is === "above" && x.value > l.values[0]) || (l.is === "below" && x.value < l.values[0])) level = l.severity;
        return { labels: x.labels, value: level ? 1 : 0, level };
      }) };
      condition = input.items.map((x, k) => ({ key: Object.entries(x.labels).map(([a, b]) => `${a}=${b}`).join(", "), value: x.value, verdict: out.items[k].level ? "breach" : "clear", level: out.items[k].level }));
    } else out = { type: input.type, items: input.items };
    items.set(e.ref, out);
    refs.push({ ref: e.ref, kind: e.kind, type: out.type, result: "ok", code: null, items: out.items });
  }
  return { at, duration_ms: 214, class: "decided", code: null, ref: null, reason: null, option: null, truncated: false, condition: condition || [], refs };
}

/**
 * A fake Run query (30.12a). The text of the query chooses the answer: `lagg_s` is refused by the source, `no_time` has no time column,
 * `many_rows` has 4,812 rows and gives 1,000 of them, `no_message` is refused with no text of the source. Else 14 minutes of 3 pipelines.
 */
export function fakeRunQuery(query, ran = "2026-12-07T09:14:07.000Z") {
  const sql = Array.isArray(query.sql) ? query.sql.join("\n") : "";
  const base = { ref: query.ref, source: query.source, ran_at: ran, duration_ms: 118, from_ms: Date.parse(ran) - 600000, to_ms: Date.parse(ran), limits: { max_rows: 100000, max_duration_ms: 60000 } };
  if (sql.includes("lagg_s")) {
    return { ...base, result: "failed", code: "query_error", reason: `Query ${query.ref} failed: query_error`, source_message: "Unknown expression identifier `lagg_s` in scope SELECT toStartOfMinute(inserted_at) AS time, pipeline, max(lagg_s) AS lag FROM sales.transactions.",
      row_count: null, truncated: false, frame: null };
  }
  if (sql.includes("no_message")) {
    return { ...base, result: "failed", code: "evaluation_timeout", reason: `Query ${query.ref} failed: evaluation_timeout`, source_message: null, row_count: null, truncated: false, frame: null };
  }
  const t0 = Date.parse("2026-12-07T09:00:00.000Z") / 1000;
  const pipelines = ["ingest", "index", "export"];
  const total = sql.includes("many_rows") ? 4812 : 42;
  const rows = Math.min(total, sql.includes("many_rows") ? 1000 : 42);
  const time = [];
  const pipeline = [];
  const lag = [];
  for (let i = 0; i < rows; i++) {
    const step = Math.floor(i / 3);
    const k = i % 3;
    time.push(t0 + step * 60);
    pipeline.push(pipelines[k]);
    lag.push(Math.round((12 / (k + 1)) * (1 + (step * step) / 6)));
  }
  const columns = [{ name: "time", type: "DateTime", kind: "time" }, { name: "pipeline", type: "String", kind: "text" }, { name: "lag", type: "Float64", kind: "number" }];
  let values = [time, pipeline, lag];
  if (sql.includes("no_time")) {
    columns.shift();
    values = [pipeline, lag];
  }
  return { ...base, duration_ms: total > 1000 ? 1400 : 118, result: "ok", code: null, reason: null, source_message: null, row_count: total, truncated: rows < total,
    frame: { query_id: "019a6b3c-6f1e-7d2a-9b4c-1e2f3a4b5c6f", columns, values, rows, stats: { elapsed_ms: 81, read_rows: rows, read_bytes: rows * 24, result_bytes: rows * 24 } } };
}
