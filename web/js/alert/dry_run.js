// The Dry run of the tab Builder (30a.14): the button and the chip of the actions row, the body of the request, and the result card under
// the two columns. The Dry run writes no state and sends no message (30.12). Loaded with import().

import { el, icon } from "../ui.js";
import { framesToFields } from "../frame.js";
import { formatNumber, joinParts } from "../units.js";
import { longToWide } from "../transform.js";
import {
  ROWS_STEP, checkBody, clockTime, dryRunButton, dryRunChip, dryRunErrorText, dryRunRefusal, dryRunSummary, feedingQuery, itemRows, keyText,
  missingSources, refNoTable, refTypes, refWords, seriesKey, shownRows, typeWords,
} from "./builder_model.js";

/** The text of a value with the unit of the alert (9.15), or "null", "NaN" and the infinities as the answer gives them (30.1 rule 5). */
export function valueText(v, unit) {
  if (v === null || v === undefined) return "null";
  if (typeof v === "string") return v === "nan" ? "NaN" : v === "inf" ? "+Inf" : v === "-inf" ? "-Inf" : v;
  return joinParts(formatNumber(v, unit || "none"));
}

/** The series of a `time_series` frame after the long-to-wide of 9.22, in its order: [{ key, points: [[ms, value]] }] (30a.14 rules 7 and 9). */
export function frameSeries(frame) {
  const wide = longToWide(framesToFields(frame));
  const time = wide.find((f) => f.kind === "time");
  return wide.filter((f) => f.kind !== "time").map((f) => {
    const points = [];
    for (let i = 0; i < f.values.length; i++) if (!(f.nulls && f.nulls[i])) points.push([time.values[i], f.values[i]]);
    return { key: seriesKey(f.labels ? Object.fromEntries(Object.entries(f.labels).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))) : {}), points };
  });
}

/**
 * The rows of a query ref (30a.14 rule 7). A `time_series` frame goes through the long-to-wide of 9.22: one row for each series, with its last
 * value and its points. A `table` frame gives one row for each row: the text columns are the key, and the number column is the value.
 */
export function frameRows(frame, format) {
  if (format === "time_series") return frameSeries(frame).map(({ key, points }) => ({ key, value: points.length ? points[points.length - 1][1] : null, points: points.length }));
  const fields = framesToFields(frame);
  const texts = fields.filter((f) => f.kind === "text");
  const number = fields.find((f) => f.kind === "number");
  const rows = [];
  const n = number ? number.values.length : 0;
  for (let i = 0; i < n; i++) {
    const labels = Object.fromEntries(texts.map((f) => [f.name, f.values[i] === null ? "" : String(f.values[i])]).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)));
    rows.push({ key: seriesKey(labels), value: number.nulls && number.nulls[i] ? null : number.values[i], points: null });
  }
  return rows;
}

// A table of rows with "Show <n> more" (30a.14 rule 8). `columns` are [title, (row) => text].
function pagedTable({ caption, columns, rows, testid }) {
  let pages = 1;
  const tbody = el("tbody");
  const more = el("button", { type: "button", class: "btn btn--sm", dataset: { testid: `${testid}-more` } });
  const fill = () => {
    const n = shownRows(rows.length, pages);
    tbody.replaceChildren(...rows.slice(0, n).map((r) => el("tr", {}, ...columns.map(([, cell]) => el("td", { class: "ab-cell" }, cell(r))))));
    const left = rows.length - n;
    more.hidden = left <= 0;
    more.textContent = `Show ${Math.min(left, ROWS_STEP)} more`;
  };
  more.addEventListener("click", () => {
    pages += 1;
    fill();
  });
  fill();
  return el("div", { class: "ab-table" },
    el("div", { class: "ab-table__scroll" }, el("table", { class: "table", dataset: { testid } }, el("caption", { class: "visually-hidden", text: caption }),
      el("thead", {}, el("tr", {}, ...columns.map(([title]) => el("th", { scope: "col", text: title })))), tbody)),
    more);
}

/**
 * The Dry run part of the builder. `ctx` gives the draft, the problems, the sources, the eye and the host (builder.js). It gives the button,
 * the chip and the card, and `run()`, `redrawChart()` and `stale()`.
 */
export function createDryRun(ctx) {
  const state = ctx.dryRunState;
  const rights = dryRunButton({ canWrite: ctx.canWrite });
  const button = el("button", { type: "button", class: "btn btn--icon", "aria-label": "Dry run", "data-tooltip": rights.tip, "data-tooltip-align": "end", dataset: { testid: "alert-dry-run" } }, icon("play", 16));
  if (!rights.active) button.setAttribute("aria-disabled", "true");
  const chip = el("button", { type: "button", class: "ab-chip", hidden: true, "data-tooltip-align": "start", dataset: { testid: "alert-dry-run-chip" } });
  const card = el("section", { class: "ab-dry", "aria-live": "polite", "aria-label": "Dry run", dataset: { testid: "alert-dry-run-result" } });
  const chartHost = el("div", { class: "ab-dry__chart" });
  let controller = null;

  function paintChip() {
    const r = state.result;
    chip.hidden = !r;
    if (!r) return;
    chip.textContent = dryRunChip(r);
    const tone = r.refusal || r.error ? "error" : r.class === "decided" ? (r.condition || []).some((x) => x.verdict === "breach") ? "warn" : "ok" : "error";
    chip.dataset.tone = tone;
    const tip = r.refusal || r.errorText
      ? r.refusal || r.errorText
      : `At ${clockTime(r.at)} UTC${state.older ? ", on an older draft" : ""}. Nothing is stored or sent.`;
    chip.setAttribute("data-tooltip", tip);
    chip.setAttribute("aria-label", `${chip.textContent}. ${tip}`);
  }

  // The chart of the Dry run (30a.14 rules 9 to 11): the query that feeds the condition, when it gives time series. The page gives the
  // drawing to the host: the chart of the workspace for a new alert, the result card for a saved alert.
  function redrawChart() {
    const r = state.result;
    const answer = r && !r.refusal && !r.error ? r : null;
    const input = answer ? chartInput(answer) : null;
    if (ctx.isNew) {
      if (ctx.host.onDryRun) ctx.host.onDryRun(input);
      return;
    }
    chartHost.replaceChildren();
    chartHost.hidden = !input;
    if (input && ctx.host.chart) ctx.host.chart.draw(chartHost, input);
  }

  function chartInput(answer) {
    const d = ctx.draft();
    const q = feedingQuery(d);
    if (!q || q.format !== "time_series") return null;
    const item = (answer.refs || []).find((x) => x.ref === q.ref);
    if (!item || !item.frame || ctx.hidden().has(q.ref)) return null;
    const condition = (d.expressions || []).find((x) => x && x.ref === d.condition);
    const series = frameSeries(item.frame);
    return series.length ? { at: answer.at, ref: q.ref, series, unit: d.unit || "none", steps: condition && Array.isArray(condition.steps) ? condition.steps : [] } : null;
  }

  function paintCard() {
    const r = state.result;
    const head = el("div", { class: "ab-dry__head" }, el("h3", { class: "ab-dry__title", text: "Dry run" }));
    if (!r || r.refusal || r.error) {
      head.append(el("span", { class: "ab-muted", text: "Not run" }));
      const parts = [head];
      if (r) parts.push(el("div", { class: "callout ab-callout--error", role: "alert" }, icon("error", 16), el("span", { class: "callout__text", text: r.refusal || r.errorText })));
      card.replaceChildren(...parts);
      card.hidden = !r;
      return;
    }
    const d = ctx.draft();
    head.append(el("span", { class: "ab-muted", text: `At ${clockTime(r.at)} UTC · ${r.duration_ms} ms · nothing stored or sent` }));
    const summary = dryRunSummary(r, d);
    const sum = el("div", { class: "ab-dry__summary" },
      el("span", { class: "ab-dry__label", text: "Result" }),
      el("span", { class: `ab-state ab-state--${summary.state.toLowerCase().replace(/\s+/g, "-")}`, text: summary.level ? `${summary.state}, ${summary.level}` : summary.state }),
      ...summary.lines.map((t) => el("span", { text: t })));
    const parts = [head, sum];
    if (r.class !== "decided") parts.push(el("p", { class: "ab-dry__reason" }, el("span", { text: r.reason || "" }), " ", el("code", { text: `${r.class}: ${r.code}` })));
    const unit = d.unit || "none";
    const condRef = d.condition;
    parts.push(el("h4", { class: "ab-dry__sub", text: `Condition ${condRef} per series` }));
    if (Array.isArray(r.condition)) {
      parts.push(pagedTable({ caption: `Condition ${condRef} per series`, testid: "alert-dry-condition", rows: r.condition, columns: [
        ["Series", (x) => keyText(x.key)],
        ["Value", (x) => `${valueText(x.value, unit)} → ${x.verdict === "breach" ? 1 : 0}`],
        ["Verdict", (x) => (x.verdict === "breach" ? el("span", { class: "ab-breach" }, `In breach`, el("span", { class: `ab-lvl ab-lvl--${x.level}`, text: x.level })) : "Not in breach")],
      ] }));
    } else {
      const item = (r.refs || []).find((x) => x.ref === condRef);
      parts.push(el("p", { class: "ab-muted", text: (item && refNoTable(item)) || `${condRef} did not run: an input failed.` }));
    }
    if (!ctx.isNew) parts.push(chartHost);
    const types = refTypes(d);
    const queries = new Map((d.queries || []).map((q) => [q.ref, q]));
    for (const item of r.refs || []) {
      const type = item.type === "series" || item.type === "numbers" ? item.type : types.get(item.ref);
      parts.push(el("h4", { class: "ab-dry__sub", text: `${item.ref} · ${refWords(d, item.ref, ctx.kindWord)} · ${typeWords(type)}` }));
      const none = refNoTable(item);
      if (none) {
        parts.push(el("p", { class: "ab-muted", text: none }));
        continue;
      }
      let rows = [];
      try {
        rows = item.kind === "query" ? frameRows(item.frame, queries.get(item.ref) ? queries.get(item.ref).format : "table") : itemRows(item);
      } catch (error) {
        parts.push(el("p", { class: "ab-muted", text: error.message }));
        continue;
      }
      const series = type === "series";
      const binary = item.kind === "threshold";
      // The unit of the alert is the unit of the value of the condition (22.2): a table of a ref shows its numbers with no unit.
      const columns = [["Series", (x) => keyText(x.key)], [series ? "Last value" : "Value", (x) => (binary ? String(x.value) : valueText(x.value, "none"))]];
      if (series) columns.push(["Points", (x) => String(x.points ?? "")]);
      parts.push(pagedTable({ caption: `${item.ref} per series`, testid: `alert-dry-ref-${item.ref}`, rows, columns }));
    }
    card.replaceChildren(...parts);
    card.hidden = false;
  }

  function paint() {
    paintChip();
    paintCard();
    redrawChart();
  }

  async function run() {
    if (!rights.active) return;
    ctx.flush();
    const d = ctx.draft();
    const missing = ctx.sources() ? missingSources(d, ctx.sources()) : [];
    const refusal = dryRunRefusal({ json: ctx.jsonError(), problems: ctx.problems(), missing });
    state.older = false;
    if (refusal) {
      state.result = { refusal };
      paint();
      chip.focus();
      return;
    }
    if (controller) controller.abort();
    controller = new AbortController();
    button.setAttribute("aria-busy", "true");
    try {
      const answer = await ctx.api.dryRunAlert(checkBody({ uid: ctx.isNew ? null : ctx.uid, folder: ctx.folder(), document: d }), controller.signal);
      state.result = answer;
      state.draftAt = JSON.stringify(d);
    } catch (error) {
      if (error && error.name === "AbortError") return;
      state.result = { error, errorText: dryRunErrorText(error, missing), refused: error && error.status === 403 };
      if (error && error.code === "invalid_document") ctx.showServerProblems((error.extra && error.extra.errors) || []);
    } finally {
      button.removeAttribute("aria-busy");
    }
    paint();
    // The Message section reads the result for its preview and its label chips (30a.12b).
    if (ctx.changed) ctx.changed();
    chip.focus();
  }

  button.addEventListener("click", run);
  chip.addEventListener("click", () => card.scrollIntoView({ block: "nearest" }));
  if (state.result) paint();
  else card.hidden = true;
  return {
    button,
    chip,
    card,
    run,
    redrawChart,
    // The draft changed after the run: the tooltip of the chip says "on an older draft" (30a.14 rule 4).
    stale() {
      if (!state.result || state.result.refusal || state.result.error) return;
      const older = JSON.stringify(ctx.draft()) !== state.draftAt;
      if (older !== state.older) {
        state.older = older;
        paintChip();
      }
    },
    destroy() {
      if (controller) controller.abort();
    },
  };
}
