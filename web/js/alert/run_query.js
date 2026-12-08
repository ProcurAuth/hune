// Run query of the tab Builder (30a.14, 30.12a): the button in the header of the SQL area of each query card, and the result card under the two
// columns. A click sends the draft text of one query to `POST /api/alerts/run-query`. The route runs that query only: no expression, no
// condition, no run record, no message. Loaded with builder.js (import()).

import { clear, el, icon } from "../ui.js";
import {
  RUN_ROWS_SHOWN, queryProblems, runCanChart, runChartNote, runLimitsNote, runQueryBody, runQueryButton, runQueryErrorText, runRefusal, runRowsNote, runState,
  runStrip, runTable,
} from "./builder_model.js";
import { frameSeries } from "./dry_run.js";

const NOTHING_RAN = "Nothing ran past the source: no condition, no run record, no message.";

// The table of a result: a sticky header, the first rows (50 at most), numbers at the right.
function resultTable(answer) {
  const table = runTable(answer.frame, RUN_ROWS_SHOWN);
  const head = el("tr", {}, ...table.columns.map((c) => el("th", { scope: "col", class: c.num ? "num" : "", text: c.name })));
  const body = table.rows.map((row) => el("tr", {}, ...row.map((text, k) => el("td", { class: `ab-cell${table.columns[k].num ? " num" : ""}`, text }))));
  const node = el("div", { class: "ab-table" },
    el("div", { class: "ab-table__scroll" },
      el("table", { class: "table", dataset: { testid: "run-table" } }, el("caption", { class: "visually-hidden", text: `Result of query ${answer.ref}` }), el("thead", {}, head), el("tbody", {}, ...body))));
  return { node, shown: table.shown };
}

/**
 * The Run query part of the builder. `ctx` gives the state `runState` ({ answer, error, running, tab, controller, repaint }), the draft, the
 * sources, the rights (`canWrite`), the saved uid or the folder, and the hooks of builder.js: `flush()`, `showQueryProblems(index, errors)`.
 * It gives `buttons(index)` (the nodes for the header of the SQL area of the query at `index`), `card` and `abort()`.
 * The state outlives a redraw of the builder: the run goes on, and the newest instance of this module paints its end.
 */
export function createRunQuery(ctx) {
  const state = ctx.runState;
  const card = el("section", { class: "ab-dry ab-run", "aria-live": "polite", "aria-label": "Result of Run query", hidden: true, dataset: { testid: "alert-run-result" } });
  const buttons = [];

  function paintButtons() {
    for (const { node, index, slot } of buttons) {
      const query = (ctx.draft().queries || [])[index];
      const right = runQueryButton({ canWrite: ctx.canWrite, query, sources: ctx.sources(), running: Boolean(state.running) });
      node.setAttribute("data-tooltip", right.tip);
      node.setAttribute("aria-label", right.active ? "Run query" : right.busy ? "Run query. The query runs now." : `${right.tip}.`);
      if (right.active) node.removeAttribute("aria-disabled");
      else node.setAttribute("aria-disabled", "true");
      const mine = state.running && state.running.ref === (query && query.ref);
      if (mine) node.setAttribute("aria-busy", "true");
      else node.removeAttribute("aria-busy");
      const glyph = mine ? icon("spinner", 16) : icon("play", 16);
      if (mine) glyph.classList.add("icon--spin");
      slot.replaceChildren(glyph);
    }
  }

  function chartBody(answer) {
    const box = el("div", { class: "ab-run__chart", dataset: { testid: "run-chart" } });
    let series;
    try {
      series = frameSeries(answer.frame);
    } catch (error) {
      box.append(el("p", { class: "ab-muted ab-run__none", text: `The chart cannot draw this result: ${error.message}` }));
      return box;
    }
    const d = ctx.draft();
    if (!series.length || !ctx.host.chart) {
      box.append(el("p", { class: "ab-muted ab-run__none", text: "The result has no value to draw." }));
      return box;
    }
    // Same drawing as the chart of the Dry run (30a.14 rule 9): 5 series at most with the key, and no level.
    try {
      ctx.host.chart.draw(box, { at: answer.ran_at, ref: answer.ref, series, unit: d.unit || "none", steps: [] });
    } catch (error) {
      box.replaceChildren(el("p", { class: "ab-muted ab-run__none", text: `The chart cannot draw this result: ${error.message}` }));
    }
    return box;
  }

  function tabs(chartable) {
    const item = (name, label, iconName) => el("button", {
      type: "button", class: `seg__item${state.tab === name ? " is-active" : ""}`, role: "tab", "aria-selected": String(state.tab === name), tabindex: state.tab === name ? "0" : "-1",
      dataset: { testid: `run-tab-${name}` }, on: { click: () => choose(name) },
    }, icon(iconName, 14), el("span", { text: label }));
    const group = el("div", { class: "seg ab-run__tabs", role: "tablist", "aria-label": "Result view" }, item("table", "Table", "table"), ...(chartable ? [item("chart", "Chart", "chart")] : []));
    group.addEventListener("keydown", (event) => {
      if (!chartable || (event.key !== "ArrowLeft" && event.key !== "ArrowRight")) return;
      event.preventDefault();
      choose(state.tab === "table" ? "chart" : "table", true);
    });
    return group;
  }

  function choose(name, focus = false) {
    state.tab = name;
    paintCard();
    if (focus) card.querySelector(`[data-testid=run-tab-${name}]`)?.focus();
  }

  function paintCard() {
    const kind = runState(state);
    card.hidden = !kind;
    card.classList.toggle("is-running", Boolean(state.running) && kind !== "running");
    if (state.running) card.setAttribute("aria-busy", "true");
    else card.removeAttribute("aria-busy");
    if (!kind) {
      clear(card);
      return;
    }
    const title = el("h3", { class: "ab-dry__title", text: "Result" });
    const head = el("div", { class: "ab-dry__head" }, title);
    if (kind === "running") {
      const glyph = icon("spinner", 14);
      glyph.classList.add("icon--spin");
      head.append(glyph, el("span", { class: "ab-muted", text: `Running query ${state.running.ref}…` }));
      card.replaceChildren(head);
      return;
    }
    if (kind === "error") {
      head.append(el("span", { class: "ab-muted", text: `Query ${state.error.ref}, not run` }));
      card.replaceChildren(head, el("div", { class: "callout ab-callout--error", role: "alert", dataset: { testid: "run-error" } }, icon("error", 16), el("span", { class: "callout__text", text: state.error.text })));
      return;
    }
    const answer = state.answer;
    if (kind === "refused") {
      const r = runRefusal(answer);
      head.append(el("span", { class: "ab-muted", text: `Query ${answer.ref}, not run` }));
      card.replaceChildren(head,
        el("div", { class: "callout ab-callout--error", role: "alert", dataset: { testid: "run-refusal" } }, icon("error", 16),
          el("span", { class: "callout__text" }, el("b", { text: r.head }), el("br"), r.detail, ...(r.code ? [" ", el("code", { text: r.code })] : []))),
        el("p", { class: "run-note", text: NOTHING_RAN }));
      return;
    }
    const strip = runStrip(answer);
    const sep = () => el("span", { class: "ab-run__sep", "aria-hidden": "true" });
    head.append(el("div", { class: "ab-run__strip", dataset: { testid: "run-strip" } },
      el("b", { text: strip.rows }), sep(), el("span", { text: strip.time }), sep(), el("span", {}, "source ", el("b", { text: strip.source })), sep(), el("span", { text: strip.at })));
    const chartable = runCanChart(answer.frame) && Boolean(ctx.host.chart);
    if (!chartable) state.tab = "table";
    head.append(tabs(chartable));
    const parts = [head];
    if (state.tab === "chart" && chartable) parts.push(chartBody(answer), el("p", { class: "run-note", dataset: { testid: "run-chart-note" }, text: runChartNote(answer.frame) }));
    else {
      const { node, shown } = resultTable(answer);
      parts.push(node, el("p", { class: "run-note", dataset: { testid: "run-rows-note" }, text: runRowsNote(answer, shown) }));
    }
    const limits = runLimitsNote(answer.limits);
    if (limits) parts.push(el("p", { class: "run-note", dataset: { testid: "run-limits" }, text: limits }));
    card.replaceChildren(...parts);
  }

  function paint() {
    paintCard();
    paintButtons();
  }

  async function run(index) {
    const query = (ctx.draft().queries || [])[index];
    if (!query || state.running) return;
    const right = runQueryButton({ canWrite: ctx.canWrite, query, sources: ctx.sources() });
    if (!right.active) return;
    ctx.flush();
    const fresh = (ctx.draft().queries || [])[index];
    const controller = new AbortController();
    state.controller = controller;
    state.running = { ref: fresh.ref };
    state.repaint();
    try {
      const answer = await ctx.api.runQuery(runQueryBody({ uid: ctx.isNew ? null : ctx.uid, folder: ctx.folder(), query: fresh }), controller.signal);
      state.answer = answer;
      state.error = null;
      state.tab = "table";
    } catch (error) {
      if (error && (error.name === "AbortError" || error.code === "aborted")) {
        state.running = null;
        state.repaint();
        return;
      }
      state.error = { ref: fresh.ref, text: runQueryErrorText(error, { ref: fresh.ref, source: fresh.source }), error };
      if (error && error.code === "invalid_document") ctx.showQueryProblems(index, queryProblems((error.extra && error.extra.errors) || [], index));
    }
    state.running = null;
    state.controller = null;
    state.repaint();
  }

  state.repaint = paint;
  paint();
  return {
    card,
    /** The nodes that the header of the SQL area of the query at `index` gets after Format. None in read mode (30a.9). */
    buttons(index) {
      const query = (ctx.draft().queries || [])[index];
      if (!runQueryButton({ canWrite: ctx.canWrite, query, sources: ctx.sources() }).drawn) return [];
      const slot = el("span", { class: "btn__icon-slot" });
      const node = el("button", { type: "button", class: "btn btn--sm ab-runbtn", "data-tooltip-align": "end", dataset: { testid: "alert-run-query" }, on: { click: () => run(index) } }, slot, el("span", { class: "btn__label", text: "Run query" }));
      buttons.push({ node, index, slot });
      paintButtons();
      return [node];
    },
    /** The sources or the draft changed: the tooltips and the rights of the buttons are read again. */
    refresh: paintButtons,
    /** The builder ends: the request in flight stops. */
    abort() {
      if (state.controller) state.controller.abort();
      state.repaint = () => {};
    },
    /** A redraw of the builder: the next instance paints the end of a run that goes on. */
    destroy() {
      if (state.repaint === paint) state.repaint = () => {};
    },
  };
}
