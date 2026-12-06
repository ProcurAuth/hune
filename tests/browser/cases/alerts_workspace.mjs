// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases of the workspace of an alert (32.17): the chart with its facts and the lines of the levels, the strip and the regions, the lane
// of the runs (30a.8), and the tab History with the incidents, the messages and the events (30a.16), on the real server `alerts`.
import { alertApi, prepareMetrics, setValues } from "../lib/alerts.mjs";
import { alertDoc, metricSql } from "../lib/alert_fixture.mjs";
import { openAlert, openAlerts, scratchAlerts, sleep, textOf, textsOf, waitChart } from "../lib/alert_h.mjs";

const AGE = "\\d+ (s|min|h|d)";
const re = (s) => new RegExp(s);

const scratch = (uid, title, metric, extra = {}) =>
  alertDoc({ uid, title, sql: metricSql(metric), steps: [{ severity: "warning", is: "above", values: [10] }], notify: [{ after: "0m", channels: ["portal-oncall"] }], ...extra });

const facts = (p) => p.eval(`[...document.querySelectorAll(".ws-facts .ws-fact")].map((f) => [...f.children].map((c) => c.textContent))`);
const spansOf = (p) => p.eval(`JSON.parse(document.querySelector('[data-testid="alert-strip"]').dataset.spans || "[]")`);
/** The requests of `list` in flight when `r` starts (with `r`). */
export const inFlight = (list, r) => list.filter((o) => o.t <= r.t && (o.end ?? Infinity) > r.t).length;
const runsOf = (p) => p.eval(`JSON.parse(document.querySelector('[data-testid="alert-runs"]').dataset.runs || "[]")`);

export const cases = [
  {
    id: "B729",
    name: "the chart of the workspace: 'Value of <input>, input of <condition>', 'every <every> · <period>', the facts with their sub texts, 'no value' and the reason in error",
    server: "alerts",
    async run(t) {
      const p = await openAlert(t, "api-latency", { width: 1400, height: 1000 });
      await waitChart(p, "alert-chart");
      await p.waitFor(`document.querySelector(".ws-chart__head .panel__title").textContent.startsWith("Value of")`, { what: "the title after the read" });
      t.eq(await textOf(p, ".ws-chart__head .panel__title"), "Value of A, input of B", "the title");
      t.eq(await textOf(p, ".ws-chart__head .card__head-note"), "every 5s · last 24h", "every and the period");
      const f = await facts(p);
      t.eq(f[0], ["Highest now", "620 ms", "3 of 8 series in breach"], "Highest now");
      t.assert(f[1][0] === "Firing for" && re(`^${AGE}$`).test(f[1][1]) && /^since \d\d-\d\d \d\d:\d\d UTC$/.test(f[1][2]), "Firing for: " + JSON.stringify(f[1]));
      t.assert(f[2][0] === "Next run" && re(`^in ${AGE}$`).test(f[2][1]) && re(`^last run decided, ${AGE} ago, \\d+ ms$`).test(f[2][2]), "Next run: " + JSON.stringify(f[2]));
      await p.goto(t.url("alerts?case=b729#alert=db-disk"));
      await p.waitSel(".ws-facts .ws-fact");
      t.eq((await facts(p))[0].slice(0, 2), ["Lowest now", "12%"], "Lowest now for below");
      await p.goto(t.url("alerts?case=b729#alert=api-uptime"));
      await p.waitSel(".ws-facts .ws-fact");
      t.eq((await facts(p))[0].slice(0, 2), ["Now", "99.9%"], "Now for one series");
      await p.goto(t.url("alerts#alert=db-lag"));
      await p.waitSel(".ws-facts .ws-fact");
      const e = await facts(p);
      t.eq(e[0][0] + "|" + e[0][1], "Now|no value", "no value in error");
      t.assert(/^Query A failed: /.test(e[0][2]), "the reason: " + e[0][2]);
      await p.goto(t.url("alerts#alert=db-connections"));
      await p.waitSel(".ws-facts .ws-fact");
      t.eq((await facts(p)).find((x) => x[0] === "Next run"), ["Next run", "none", "no run while the alert is disabled"], "Next run of a disabled alert");
    },
  },

  {
    id: "B795",
    name: "the merged chart of a group, mode ratio, is straight segments: each alert is one run of 6 values or more, with one dot at its start when the start is in the range, and values 360 s apart in a bucket of 200 s are joined (30a.6)",
    server: "alerts",
    async run(t) {
      const stats = (p) => p.eval(`(() => { const e = document.querySelector('[data-testid="alert-group-api-chart"] [data-series-stats]'); return e ? { marked: Number(e.dataset.pointsMarked), series: JSON.parse(e.dataset.seriesStats) } : null; })()`);
      // The fixture alerts run every 5 s and are a few minutes old. A dot series is named "<alert> ·".
      const enough = `c.ratios && c.ratios.length > 0 && c.ratios.every((r) => r.points.length >= 6)`;
      // The chart reads the runs once at the start: open the page again until the server has 6 values for each alert (60 s).
      const open = async (query) => {
        for (let i = 0; i < 12; i++) {
          const p = await openAlerts(t, query, { width: 1400, height: 2400 });
          await waitChart(p, "alert-group-api-chart");
          if (await p.eval(`(() => { const c = JSON.parse(document.querySelector('[data-testid="alert-group-api-chart"]').dataset.chart); return ${enough}; })()`)) return p;
          await sleep(5000);
        }
        throw new Error("the group api has fewer than 6 values for each alert after 60 s");
      };
      for (const [query, label] of [["?from=now-30m&to=now", "30 minutes"], ["?from=now-3m&to=now", "3 minutes"]]) {
        const s = await stats(await open(query));
        t.eq(s.marked, 0, `no mark on a range of ${label}`);
        const lines = Object.entries(s.series).filter(([k]) => !k.endsWith(" \u00b7"));
        const dots = Object.entries(s.series).filter(([k]) => k.endsWith(" \u00b7"));
        t.assert(lines.length >= 2, `lines on a range of ${label}: ` + JSON.stringify(s.series));
        t.assert(lines.every(([, v]) => v.points >= 6), `each line has 6 values or more on a range of ${label}: ` + JSON.stringify(lines));
        // A dot marks the start of a run that begins inside the range. The server is a few minutes old: the start is in a range of 30 minutes, and before a range of 3 minutes when the server is older.
        const most = 1;
        const least = query.includes("30m") ? 1 : 0;
        t.assert(dots.length === lines.length && dots.every(([, v]) => v.points >= least && v.points <= most), `at most one dot at the start of each alert on a range of ${label}: ` + JSON.stringify(dots));
      }
      // The server keeps the worst value of each bucket, so two neighbour values are 180 s or 360 s apart in a bucket of 200 s (a read of the homelab on 24 hours).
      // No run is missing there: the chart joins them, with no dot (rule 4: a floor of 2 buckets).
      const p = await t.page({ width: 1400, height: 2400 });
      const uids = ["api-latency", "api-errors", "api-burst", "api-uptime"];
      const answer = { status: 200, headers: { "Content-Type": "application/json" }, body: "" };
      p.fulfillWhen((r) => {
        if (!/\/api\/alert-values\?/.test(r.url) || !/folder=api(&|$)/.test(r.url)) return false;
        const q = new URL(r.url).searchParams;
        const from = Number(q.get("from_ms")), to = Number(q.get("to_ms"));
        const points = [];
        for (let at = from + 60000, i = 0; at < to - 60000; at += i++ % 2 ? 360000 : 180000) points.push([at, 40 + (i % 5), null]);
        answer.body = JSON.stringify({ folder: "api", from_ms: from, to_ms: to, bucket_ms: 200000, more: 0, truncated: false, read_from_ms: null,
          alerts: uids.map((uid) => ({ uid, points, spans: [], spans_truncated: false })) });
        return true;
      }, answer);
      await p.goto(t.url("alerts?from=now-24h&to=now"));
      await p.waitSel(p.tid("alerts-page"));
      await waitChart(p, "alert-group-api-chart");
      await sleep(1000);
      const j = await stats(p);
      const jl = Object.entries(j.series).filter(([k]) => !k.endsWith(" \u00b7"));
      const jd = Object.entries(j.series).filter(([k]) => k.endsWith(" \u00b7"));
      t.assert(jl.length === 4 && jl.every(([, v]) => v.points >= 300), "four lines with the values of the answer: " + JSON.stringify(j.series));
      t.assert(jd.every(([, v]) => v.points === 0), "no dot for values 180 s and 360 s apart in a bucket of 200 s: " + JSON.stringify(jd));
    },
  },

  {
    id: "B796",
    name: "the segments of the strip have a colour: No run yet before the first run is not the colour of OK (30a.8)",
    server: "alerts",
    async run(t) {
      const style = (p, sel) => p.eval(`(() => { const e = document.querySelector(${JSON.stringify(sel)}); if (!e) return null; const s = getComputedStyle(e); return { color: s.backgroundColor, image: s.backgroundImage }; })()`);
      // api-latency is a few minutes old, so its strip over 24 hours starts with No run yet.
      const p = await openAlert(t, "api-latency", { width: 1400, height: 1000 });
      await waitChart(p, "alert-chart", "c.series && c.series.length === 5");
      await p.waitSel(`${p.tid("alert-strip")} .astrip__seg--none`);
      const bar = await style(p, `${p.tid("alert-strip")} .astrip__bar`);
      const none = await style(p, `${p.tid("alert-strip")} .astrip__seg--none`);
      t.assert(none.color !== "rgba(0, 0, 0, 0)" && none.color !== bar.color, "No run yet has its own colour: " + JSON.stringify({ bar, none }));
    },
  },

  {
    id: "B730",
    name: "the lines of the levels: one dashed line for each value of each level in the colour of its severity, two for within; the key with the series and '+<n> series' under the strip, the levels and the states at the left, the marks of the runs under the lane",
    server: "alerts",
    async run(t) {
      const p = await openAlert(t, "api-latency", { width: 1400, height: 1000 });
      const c = await waitChart(p, "alert-chart", "c.series && c.series.length === 5");
      t.eq(c.levels, [{ severity: "warning", value: 300, dashed: true }, { severity: "critical", value: 500, dashed: true }], "the lines of the levels");
      const key = await textsOf(p, `${p.tid("alert-key")} .chartCore__legendItem`);
      t.assert(key.slice(0, 5).every((k, i) => k.startsWith(c.series[i].key)), "the key lists the drawn series: " + JSON.stringify(key));
      t.assert(key[0].endsWith("in breach, critical"), "a series in breach in the key: " + key[0]);
      t.assert(key.includes("+3 series"), `the key has +3 series: ${JSON.stringify(key)}`);
      t.eq(key.length, 6, "the row of the series has the 5 series and '+3 series' only");
      // The column at the left has the Levels and the States, with their titles; the marks of the runs are under the lane.
      const side = await textsOf(p, `${p.tid("alert-key-side")} .legend-col__h, ${p.tid("alert-key-side")} .chartCore__legendItem`);
      t.eq(side, ["Levels", "warning above 300 ms", "critical above 500 ms", "States", "Firing", "Error", "Silenced", "Disabled", "No run yet"], "the column of the levels and the states");
      t.eq(await textsOf(p, `${p.tid("alert-key-runs")} .chartCore__legendItem`), ["runs (height: duration)", "failed run", "slow"], "the marks of the runs");
      // The colours of the severities: the threshold colours of the panels (yellow, red).
      const colours = await p.eval(`[...document.querySelectorAll('[data-testid="alert-key-side"] .lg-limit')].map((e) => e.className)`);
      t.eq(colours, ["lg lg-limit lg-limit--warning", "lg lg-limit lg-limit--critical"], "the keys of the levels");
      // The places: the column of the levels and the states is at the left of the plot; under the plot, in this order, the strip, the row of the series,
      // the lane and the row of the marks of the runs. The row of the series has the offset of the plot.
      const place = (sel) => p.eval(`(() => { const e = document.querySelector(${JSON.stringify(sel)}); const b = e.getBoundingClientRect(); return { left: Math.round(b.left), right: Math.round(b.right), top: Math.round(b.top), bottom: Math.round(b.bottom) }; })()`);
      const [sideBox, plot, strip, series, lane, marks] = await Promise.all([p.tid("alert-key-side"), `${p.tid("alert-chart")} .achart`, p.tid("alert-strip"), p.tid("alert-key"), p.tid("alert-runs"), p.tid("alert-key-runs")].map(place));
      t.assert(sideBox.right <= plot.left, "the column of the key is at the left of the plot: " + JSON.stringify({ sideBox, plot }));
      t.assert(plot.bottom <= strip.top + 1 && strip.bottom <= series.top + 1 && series.bottom <= lane.top + 1 && lane.bottom <= marks.top + 1, "the strip, the series, the lane and the marks of the runs go down in this order: " + JSON.stringify({ plot, strip, series, lane, marks }));
      t.assert(series.left === plot.left && lane.left === plot.left, "the rows under the plot start at the left edge of the plot column");
      t.eq(await p.eval(`getComputedStyle(document.querySelector('[data-testid="alert-key"]')).paddingLeft === getComputedStyle(document.querySelector('[data-testid="alert-strip"]')).paddingLeft`), true, "the row of the series has the offset of the strip");
      // 1024 px or less: the column of the key goes above the chart.
      const narrow = await openAlert(t, "api-latency", { width: 1024, height: 900 });
      await waitChart(narrow, "alert-chart");
      const above = await narrow.eval(`(() => { const s = document.querySelector('[data-testid="alert-key-side"]').getBoundingClientRect(); const c = document.querySelector('[data-testid="alert-chart"] .achart').getBoundingClientRect(); return { sideBottom: Math.round(s.bottom), chartTop: Math.round(c.top), sideLeft: Math.round(s.left), chartLeft: Math.round(c.left) }; })()`);
      t.assert(above.sideBottom <= above.chartTop && above.sideLeft === above.chartLeft, "the column of the key is above the chart at 1024 px: " + JSON.stringify(above));
      await p.goto(t.url("alerts#alert=ingest-batch"));
      const w = await waitChart(p, "alert-chart");
      t.eq(w.levels, [{ severity: "warning", value: 10, dashed: true }, { severity: "warning", value: 20, dashed: true }], "two lines for within");
    },
  },

  {
    id: "B731",
    name: "the strip and the regions: the segments of data-spans, their tooltips, a Disabled segment after a disable and an enable, the regions, role img and the name of the strip",
    server: "alerts",
    timeout: 200000,
    async run(t) {
      await prepareMetrics(t.ch);
      await setValues(t.ch, [["strip", "x", 50]]);
      const cleanup = await scratchAlerts(t, "strip", "Strip", [scratch("strip-a", "Strip A", "strip")]);
      const a = alertApi(t.server);
      try {
        await a.waitItem("strip-a", (i) => i.status && i.status.state === "firing");
        await sleep(6000);
        let g = await a.get("strip-a");
        t.eq((await a.control("strip-a", g.etag, false)).status, 200, "disable");
        await sleep(12000);
        g = await a.get("strip-a");
        t.eq((await a.control("strip-a", g.etag, true)).status, 200, "enable");
        await setValues(t.ch, [["strip", "x", 1]]);
        await a.waitItem("strip-a", (i) => i.status && i.status.state === "ok" && i.status.last_run);
        const from = Date.now() - 600000;
        const p = await openAlert(t, "strip-a", { query: `?from=${from}&to=now`, width: 1400, height: 1000 });
        await waitChart(p, "alert-chart");
        await p.waitFor(`!!document.querySelector('[data-testid="alert-strip"]').dataset.spans`, { what: "the strip" });
        const segs = await spansOf(p);
        const kinds = segs.map((s) => s.kind);
        t.eq(kinds[0], "no_run", "No run yet before the first run: " + JSON.stringify(kinds));
        t.assert(kinds.includes("firing") && kinds.includes("disabled") && kinds[kinds.length - 1] === "ok", "the kinds of the spans: " + JSON.stringify(kinds));
        t.assert(kinds.indexOf("disabled") > kinds.indexOf("firing"), "the Disabled segment comes between the disable and the enable");
        for (let i = 1; i < segs.length; i++) t.eq(segs[i].from, segs[i - 1].to, "the segments touch");
        const off = await p.eval(`(() => { const e = document.querySelector('[data-testid="alert-strip"] .astrip__seg--off'); return e ? getComputedStyle(e).backgroundImage : null; })()`);
        t.assert(off && off.includes("repeating-linear-gradient"), "the segment Disabled is hatched: " + off);
        const bar = `${p.tid("alert-strip")} .astrip__bar`;
        t.eq([await p.attr(bar, "role"), await p.attr(bar, "aria-label")], ["img", "Strip A: states over the period"], "role img and the name");
        // The tooltip of a segment: by the keyboard.
        await p.focus(bar);
        await p.press("Home");
        const tip = await textOf(p, `${p.tid("alert-strip")} .atip`);
        t.assert(/^No run yet, \d\d-\d\d \d\d:\d\d to \d\d-\d\d \d\d:\d\d$/.test(tip), "the tooltip of a segment: " + tip);
        // The regions: Disabled and No run yet, with their hatch.
        const c = await waitChart(p, "alert-chart");
        t.assert(c.regions.some((r) => r.kind === "disabled") && c.regions.some((r) => r.kind === "no_run"), "the regions: " + JSON.stringify(c.regions));
        t.assert(await p.exists(`${p.tid("alert-chart")} .ar--off`) && await p.exists(`${p.tid("alert-chart")} .ar--none`), "the regions are drawn with their classes");
      } finally {
        await cleanup();
      }
    },
  },

  {
    id: "B732",
    name: "the lane of the runs: one bar for each run, a failed run, the last run, the tooltip of one run, 'No run in the period.' and its two other forms, at most one bar for each 3 px",
    server: "alerts",
    async run(t) {
      const from = Date.now() - 120000;
      const p = await openAlert(t, "db-lag", { query: `?from=${from}&to=now`, width: 1400, height: 1000 });
      await waitChart(p, "alert-chart");
      await p.waitFor(`JSON.parse(document.querySelector('[data-testid="alert-runs"]').dataset.runs || "[]").length > 3`, { what: "the bars" });
      const bars = await runsOf(p);
      t.assert(bars.every((b) => b.count === 1), "one bar for each run over 2 minutes");
      t.assert(bars.every((b) => b.failed), "each run of db-lag failed");
      t.eq(bars.filter((b) => b.last).length, 1, "one last run");
      t.assert(bars[bars.length - 1].last, "the last bar is the last run");
      t.eq(await p.count(`${p.tid("alert-runs")} rect.inc`), bars.length, "the failed runs have the class inc");
      t.assert((await p.count(`${p.tid("alert-runs")} circle`)) === bars.length, "a dot on each failed run");
      // A failed run is red: the bar, the dot and the mark of the key have the colour of --danger (the state Error stays blue).
      const red = await p.eval(`(() => {
        const probe = document.createElement("i");
        probe.style.color = "var(--danger)";
        document.body.append(probe);
        const danger = getComputedStyle(probe).color;
        probe.remove();
        const fill = (sel) => getComputedStyle(document.querySelector(sel)).fill;
        const mark = getComputedStyle(document.querySelector('[data-testid="alert-key-runs"] .lg-run--inc')).backgroundColor;
        const error = getComputedStyle(document.querySelector('[data-testid="alert-key-side"] .lg--error')).backgroundColor;
        return { danger, bar: fill('[data-testid="alert-runs"] rect.inc'), dot: fill('[data-testid="alert-runs"] circle'), mark, error };
      })()`);
      t.eq([red.bar, red.dot, red.mark], [red.danger, red.danger, red.danger], "a failed run is red in the lane and in the key: " + JSON.stringify(red));
      t.assert(red.error !== red.danger, "the state Error stays blue: " + JSON.stringify(red));
      t.eq(await p.count(`${p.tid("alert-runs")} rect.now`), 1, "the outline of the last run");
      await p.focus(`${p.tid("alert-runs")} .aruns__area`);
      await p.press("End");
      const tip = await textOf(p, `${p.tid("alert-runs")} .atip`);
      t.assert(/^\d\d:\d\d:\d\d UTC .*failed \(source_down\).*The last run\.$/.test(tip), "the tooltip of one run: " + tip);
      // Over 7 days: at most one bar for each 3 px.
      await p.goto(t.url("alerts?from=now-7d&to=now#alert=api-latency"));
      await waitChart(p, "alert-chart");
      await p.waitFor(`JSON.parse(document.querySelector('[data-testid="alert-runs"]').dataset.runs || "[]").length > 0`, { what: "the bars of 7 days" });
      const week = await runsOf(p);
      for (let i = 1; i < week.length; i++) t.assert(week[i].x - week[i - 1].x >= 3, "one bar for each 3 px");
      const many = week.find((b) => b.count > 1);
      if (many) {
        await p.focus(`${p.tid("alert-runs")} .aruns__area`);
        await p.press("End");
        const text = await textOf(p, `${p.tid("alert-runs")} .atip`);
        t.assert(/^\d+ runs, \d\d:\d\d to \d\d:\d\d UTC.*longest .+, median /.test(text), "the tooltip of a bar of many runs: " + text);
      } else t.assert(false, "a bar of 7 days holds many runs: " + JSON.stringify(week.slice(-2)));
      // No run: a period before the server started, a disabled alert, an alert that is not scheduled.
      const old = `?from=${Date.now() - 30 * 86400000}&to=${Date.now() - 29 * 86400000}`;
      const none = async (uid) => {
        await p.goto(t.url(`alerts${old}#alert=${uid}`));
        await waitChart(p, "alert-chart");
        await p.waitSel(`${p.tid("alert-runs")} .aruns__none`);
        return textOf(p, `${p.tid("alert-runs")} .aruns__none`);
      };
      t.eq(await none("api-latency"), "No run in the period.", "no run in the period");
      t.eq(await none("db-connections"), "No run in the period: the alert is disabled.", "a disabled alert");
      t.eq(await none("report-pager"), "No run in the period: the alert is not scheduled.", "an alert that is not scheduled");
    },
  },

  {
    id: "B766",
    name: "the incidents of the History: GET /api/incidents?uid=, the newest first, 12 rows then 'Show <n> more', 'Last <retention>', the columns, a row is a button, the band of its events",
    server: "alerts",
    timeout: 200000,
    async run(t) {
      const a = alertApi(t.server);
      // ingest-flap opens and closes one incident every 10 s.
      const end = Date.now() + 150000;
      for (;;) {
        const r = await a.incidents("?uid=ingest-flap&limit=100");
        if (r.json.items.length >= 14) break;
        if (Date.now() > end) throw new Error("ingest-flap has fewer than 14 incidents: " + r.json.items.length);
        await sleep(3000);
      }
      const p = await openAlert(t, "ingest-flap", { tab: "history", width: 1400, height: 1200 });
      await p.waitSel(`${p.tid("alert-history")} .ws-table tbody tr`);
      t.assert(p.requests.some((r) => /api\/incidents\?uid=ingest-flap(&|$)/.test(r.url)), "GET /api/incidents?uid=ingest-flap");
      t.eq(await textsOf(p, `${p.tid("alert-history")} .ws-table thead th`), ["Incident", "Kind", "Series or reason", "Opened (UTC)", "Duration"], "the columns");
      t.eq(await textOf(p, `${p.tid("alert-history")} .ws-card .card__head-note`), "Last 90 days", "Last <retention> from incident_retention_ms");
      t.eq(await p.count(`${p.tid("alert-history")} .ws-table tbody tr`), 12, "12 rows");
      const more = await textOf(p, `${p.tid("alert-history")} .ws-more`);
      t.assert(/^Show \d+ more$/.test(more), "Show <n> more: " + more);
      const opened = await textsOf(p, `${p.tid("alert-history")} .ws-table tbody td:nth-child(4)`);
      t.eq(opened, [...opened].sort().reverse(), "the newest first");
      await p.clickText(`${p.tid("alert-history")} button`, more);
      t.assert((await p.count(`${p.tid("alert-history")} .ws-table tbody tr`)) > 12, "Show more");
      // A row is a button for Enter: the events of the selected incident get a band.
      const row = `${p.tid("alert-history")} .ws-table tbody tr:nth-child(2)`;
      await p.focus(row);
      await p.press("Enter");
      await p.waitFor(`document.querySelector('${p.tid("alert-history")} .ws-table tbody tr:nth-child(2)').getAttribute("aria-selected") === "true"`, { what: "Enter selects" });
      t.assert(await p.exists(`${p.tid("alert-history")} .ev.is-hl`), "the events of the selected incident get a band");
      await p.focus(`${p.tid("alert-history")} .ws-table tbody tr:nth-child(3)`);
      await p.press(" ");
      await p.waitFor(`document.querySelector('${p.tid("alert-history")} .ws-table tbody tr:nth-child(3)').getAttribute("aria-selected") === "true"`, { what: "Space selects" });
      await p.click(`${p.tid("alert-history")} .ws-table tbody tr:nth-child(4) td:nth-child(3)`);
      await p.waitFor(`document.querySelector('${p.tid("alert-history")} .ws-table tbody tr:nth-child(4)').getAttribute("aria-selected") === "true"`, { what: "a click selects" });
      // "<keys> and <n> more" and an alert with no incident.
      await p.goto(t.url("alerts#alert=api-latency&tab=history"));
      await p.waitSel(`${p.tid("alert-history")} .ws-table tbody tr`);
      t.assert(/^host=h1, host=h2, host=h3/.test(await textOf(p, `${p.tid("alert-history")} .ws-table tbody tr td:nth-child(3)`)), "the keys of a row");
      await p.goto(t.url("alerts#alert=web-home&tab=history"));
      await p.waitFor(`document.querySelector('[data-testid="alert-history"]')?.textContent.includes("No incident in the last 90 days.")`, { what: "no incident" });
      // At 1100 px the two cards are one under the other.
      const q = await openAlert(t, "ingest-flap", { tab: "history", width: 1100, height: 1000 });
      await q.waitSel(`${q.tid("alert-history")} .ws-card + .ws-card`);
      const boxes = await q.eval(`[...document.querySelectorAll('[data-testid="alert-history"] > .ws-card')].map((c) => { const r = c.getBoundingClientRect(); return [Math.round(r.left), Math.round(r.top)]; })`);
      t.assert(boxes.length === 2 && boxes[0][0] === boxes[1][0] && boxes[1][1] > boxes[0][1], "one card under the other at 1100 px: " + JSON.stringify(boxes));
    },
  },

  {
    id: "B767",
    name: "the messages of the History: one block for each step, the text of 28.3 equal to the incident read, 'Step <k> goes to ...', a failed delivery, the viewer sees no result of a send",
    server: "alerts",
    servers: ["alertsaz"],
    timeout: 200000,
    async run(t) {
      const a = alertApi(t.server);
      const p = await openAlert(t, "api-latency", { tab: "history", width: 1400, height: 1200 });
      await p.waitSel(`${p.tid("alert-history")} .bmsg .bmsg__i`);
      const inc = (await a.incidents("?uid=api-latency&open=true")).json.items[0];
      const detail = (await a.incident(inc.id)).json;
      const blocks = await p.eval(`[...document.querySelectorAll('[data-testid="alert-history"] .bmsg__i')].map((b) => ({ head: b.querySelector(".bmsg__h b").textContent, chans: [...b.querySelectorAll(".chip-ch code")].map((c) => c.textContent), text: b.querySelector(".bmsg__t")?.textContent ?? null }))`);
      const steps = [...new Set(detail.messages.filter((m) => m.kind === "opened").map((m) => m.step))];
      t.eq(blocks.filter((b) => /^Step \d$/.test(b.head)).map((b) => b.head).sort(), steps.map((k) => `Step ${k}`).sort(), "one block for each step of the opened rows");
      const one = blocks.find((b) => b.head === "Step 1");
      t.eq(one.chans.sort(), detail.messages.filter((m) => m.kind === "opened" && m.step === 1).map((m) => m.channel).sort(), "the channels of step 1");
      t.eq(one.text, detail.messages.find((m) => m.kind === "opened" && m.step === 1).text, "the text of 28.3 as the incident read gives it");
      t.assert(/^\[critical\] FIRING API latency p95 \(api-latency\)/.test(one.text), "the first line of the text: " + one.text.split("\n")[0]);
      t.assert(/^Step 2 goes to team-discord at \d\d:\d\d\.$/.test(await textOf(p, `${p.tid("alert-history")} .bmsg > .muted-note`)), "the next step");
      t.eq(await p.attr(`${p.tid("alert-history")} .bmsg`, "aria-live"), "polite", "the messages are a polite live region");
      // A closed incident of ingest-flap: the block Recovered and the event "Repeat sent" or "Step 1 sent".
      await p.goto(t.url("alerts#alert=ingest-flap&tab=history"));
      await p.waitSel(`${p.tid("alert-history")} .ws-table tbody tr`);
      const closedRow = await p.eval(`[...document.querySelectorAll('[data-testid="alert-history"] .ws-table tbody tr')].findIndex((r) => r.firstChild.textContent === "Closed") + 1`);
      t.assert(closedRow > 0, "a closed incident");
      await p.click(`${p.tid("alert-history")} .ws-table tbody tr:nth-child(${closedRow}) td:nth-child(3)`);
      await p.waitFor(`[...document.querySelectorAll('[data-testid="alert-history"] .bmsg__h b')].some((b) => b.textContent === "Recovered")`, { what: "the block Recovered", timeout: 20000 });
      t.eq(await textOf(p, `${p.tid("alert-history")} .bmsg .res-sub`), "The messages of the selected incident", "the head of the messages");
      // A failed delivery: billing-webhook answers 400 (a final status of 28.9), and the chip has its warning mark.
      await prepareMetrics(t.ch);
      await setValues(t.ch, [["msgf", "x", 1]]);
      const cleanup = await scratchAlerts(t, "msgf", "Messages", [alertDoc({ uid: "msg-fail", title: "Message fail", sql: metricSql("msgf"), steps: [{ severity: "warning", is: "above", values: [10] }], notify: [{ after: "0m", channels: ["billing-webhook"] }] })]);
      try {
        t.channels.fail("billing-webhook", 400, '{"error":{"code":"bad_request"}}');
        await a.waitItem("msg-fail", (i) => i.status && i.status.last_run);
        await setValues(t.ch, [["msgf", "x", 50]]);
        await a.waitItem("msg-fail", (i) => i.status && i.status.state === "firing");
        const id = (await a.incidents("?uid=msg-fail&open=true")).json.items[0].id;
        const end = Date.now() + 60000;
        while (!((await a.incident(id)).json.messages || []).some((m) => m.delivery && m.delivery.result === "failed")) {
          if (Date.now() > end) throw new Error("no failed delivery");
          await sleep(1000);
        }
        await p.goto(t.url("alerts?case=b767#alert=msg-fail&tab=history"));
        await p.waitSel(`${p.tid("alert-history")} .chip-ch--bad`);
        t.assert(await p.exists(`${p.tid("alert-history")} .chip-ch--bad svg.icon`), "the warning mark of a failed delivery");
        t.assert(/400/.test(await p.attr(`${p.tid("alert-history")} .chip-ch--bad`, "data-tooltip")), "the delivery text in the tooltip");
      } finally {
        t.channels.ok("billing-webhook");
        await cleanup();
      }
      // The viewer of alertsaz sees the texts and no result of a send.
      const v = await t.page({ width: 1400, height: 1200 });
      await v.setHeaders(t.authz.headers("viewer"));
      await v.goto(t.servers.alertsaz.url + "alerts#alert=api-latency&tab=history");
      await v.waitSel(`${v.tid("alert-history")} .bmsg__t`);
      t.assert(/FIRING API latency p95/.test(await textOf(v, `${v.tid("alert-history")} .bmsg__t`)), "the viewer sees the text");
      const vid = (await alertApi(t.servers.alertsaz, () => t.authz.headers("viewer")).incidents("?uid=api-latency&open=true")).json.items[0].id;
      const vread = (await alertApi(t.servers.alertsaz, () => t.authz.headers("viewer")).incident(vid)).json;
      t.assert(vread.messages.length > 0 && vread.messages.every((m) => m.delivery === null), "no delivery for a reader with no channel.notify");
    },
  },

  {
    id: "B768",
    name: "the alert events: the reads 2 at a time, the filter with counts, the version events, 'Runs fail', 40 rows then 'Show <n> more', the save details, 'No event of this kind'",
    server: "alerts",
    timeout: 200000,
    async run(t) {
      // Save details: a scratch alert saved with a new channel, a second step, a new level and a new every.
      await prepareMetrics(t.ch);
      await setValues(t.ch, [["evt", "x", 1]]);
      const doc = alertDoc({ uid: "evt-a", title: "Events A", sql: metricSql("evt"), steps: [{ severity: "warning", is: "above", values: [10] }], notify: [{ after: "0m", channels: ["portal-oncall", "billing-webhook"] }] });
      const cleanup = await scratchAlerts(t, "evt", "Events", [doc]);
      const a = alertApi(t.server);
      try {
        let g = await a.get("evt-a");
        const next = { ...doc, every: "10s", expressions: [{ ...doc.expressions[0], steps: [{ severity: "warning", is: "above", values: [20] }] }], notify: [{ after: "0m", channels: ["portal-oncall", "ops-telegram"] }, { after: "15m", channels: ["team-discord"] }] };
        t.eq((await a.save("evt-a", g.etag, next)).status, 200, "save");
        g = await a.get("evt-a");
        t.eq((await a.control("evt-a", g.etag, false)).status, 200, "disable");
        g = await a.get("evt-a");
        t.eq((await a.control("evt-a", g.etag, true)).status, 200, "enable");
        const p = await openAlert(t, "evt-a", { tab: "history", width: 1400, height: 1200 });
        await p.waitSel(`${p.tid("alert-history")} .ev`);
        const chips = await textsOf(p, `${p.tid("alert-history")} .ev-chips .seg__item`);
        t.eq(chips.map((c) => c.replace(/ \d+$/, "")), ["All", "Incidents", "Silences", "Saves", "States"], "the filter");
        const ev = await p.eval(`[...document.querySelectorAll('[data-testid="alert-history"] .ev')].map((e) => ({ title: e.querySelector(".ev__b b").textContent, details: [...e.querySelectorAll(".ev__d")].map((d) => d.textContent) }))`);
        t.eq(ev.map((e) => e.title).slice(0, 4), ["Enabled · version 4", "Disabled · version 3", "Saved · version 2", "Created · version 1"], "the version events, the newest first");
        t.eq(ev[2].details, ["Channels: + ops-telegram, team-discord, - billing-webhook", "Escalation: 1 → 2 steps", "Threshold B: warning above 10 → warning above 20", "every: 5s → 10s"], "the save details");
        const count = (name) => Number(chips.find((c) => c.startsWith(name)).split(" ").pop());
        t.eq([count("Saves"), count("States")], [2, 2], "the counts: enable and disable are in States");
        await p.clickText(`${p.tid("alert-history")} .ev-chips .seg__item`, `Silences ${count("Silences")}`);
        await p.waitFor(`document.querySelector('[data-testid="alert-history"]').textContent.includes("No event of this kind in the last 30 days.")`, { what: "no silence event" });
        // At most 2 detail reads at a time.
        const reads = p.requests.filter((r) => /api\/alerts\/evt-a\/history\/\d+$/.test(r.url));
        t.assert(reads.length >= 2, "the reads of the versions");
      } finally {
        await cleanup();
      }
      // Runs fail, from failing_since.
      const q = await openAlert(t, "db-lag", { tab: "history", width: 1400, height: 1200 });
      await q.waitFor(`[...document.querySelectorAll('[data-testid="alert-history"] .ev')].some((e) => e.textContent.includes("Runs fail"))`, { what: "Runs fail" });
      const runs = await q.eval(`[...document.querySelectorAll('[data-testid="alert-history"] .ev')].find((e) => e.textContent.includes("Runs fail")).querySelector(".ev__b").textContent`);
      t.eq(runs, "Runs fail source_down query A; if the run fails: Show Error", "the event Runs fail");
      // 40 rows, then "Show <n> more" (ingest-flap has many events).
      const f = await openAlert(t, "ingest-flap", { tab: "history", width: 1400, height: 1200 });
      await f.waitSel(`${f.tid("alert-history")} .ev`);
      await f.waitFor(`document.querySelectorAll('[data-testid="alert-history"] .ev').length === 40`, { what: "40 rows" });
      t.assert(/^Show \d+ more$/.test(await f.eval(`[...document.querySelectorAll('[data-testid="alert-history"] .ws-more')].pop().textContent`)), "Show <n> more under the events");
      // The detail reads go 2 at a time at most.
      const detailReads = f.requests.filter((r) => /api\/incidents\/[0-9a-f-]{36}$/.test(r.url));
      t.eq(detailReads.length, 12, "one detail read for each of the 12 first incidents");
      t.eq(Math.max(...detailReads.map((r) => inFlight(detailReads, r))), 2, "2 detail reads at a time at most");
    },
  },
];
