// The workspace of one alert (30a.8, 30a.9, 30a.17): the title row, the chart of the alert with its levels, the state strip and the lane of
// the runs, the tabs Builder and History, and the form of a silence. The tab Builder is the module `builder.js` (30a.9 to 30a.15): it loads with
// import() when the tab opens (30a.1 rule 4), and it gets the host object of `builderHost` below.
//
// The host points of the builder (for `builder.js`):
// - `mountBuilder(panel, host)` is the one export that the workspace calls. `panel` is the empty element of the tab Builder. It returns
//   `{ destroy(), dirty(), applyControl(answer), focus() }`: `dirty()` is true while the draft has changes; `applyControl` gets the answer of the
//   control route (30.9: `enabled`, `etag`, `version`) and writes `enabled` into the draft and its base (30a.15).
// - `host` holds `uid` (null for a new alert), `folder` (the folder of `#new=<id>`, or the folder of the alert), `item` (the list item of 30.4, or
//   null), `alert` (the answer of `GET /api/alerts/{uid}` with `document` and `etag`, or null), `session`, `folders` (the folders of the primary
//   store with `access.write`), `channels` (the items of `GET /api/channels`), `api` (alert/api.js), `range()` (the period in epoch ms),
//   `model` (alert/model.js), `drawPlot` and `seriesKey` (alert/chart.js), `showDryRun(answer, hidden)` and `clearDryRun()` (the chart of a new
//   alert draws the Dry run, 30a.14 rule 10), `notify`, `onSaved(answer)` (after a create, a save, a move or a restore), `onDeleted(title)`,
//   `onDirty()` (a change of the state of the draft), and `controlled(answer)` (the workspace calls the builder through `applyControl`).

import { append, badge, button, clear, el, emptyState, icon, notify, uniqueId } from "../ui.js";
import * as A from "./api.js";
import { actionError, alertSpec, controlButton, escalationNode, lineNode, marksNode, readOnlyMarks, silencedMark, stateWords, unknownChart } from "./cards.js";
import { createChart, drawPlot, KIND_WORDS, seriesKey } from "./chart.js";
import { createHistory } from "./history.js";
import * as model from "./model.js";

const { age, durationText, keyText, lengthText, levelWords, moreSeries, seriesWords, stateLine, stateOf, stateWord, utcText, valueText, wordIncident, worstWord } = model;

/** The lengths of the field Until of the form of a silence (30a.21). */
const LENGTHS = [1800000, 3600000, 7200000, 14400000, 28800000, 86400000, 259200000, 604800000];

/** The input of the condition of a document: `{ condition, input }`, or null (30a.8). */
function conditionOf(doc) {
  if (!doc || typeof doc.condition !== "string") return null;
  const thr = (doc.expressions || []).find((e) => e && e.ref === doc.condition);
  return { condition: doc.condition, input: thr && typeof thr.input === "string" ? thr.input : null };
}

/** The workspace of `#alert=<uid>` or `#new[=<folder>]`. */
export function createWorkspace(S, hash) {
  const isNew = hash.view === "new";
  const uid = isNew ? null : hash.uid;
  const root = el("div", { class: "ws", dataset: { testid: "alert-workspace" } });
  const nameNode = el("h1", { class: "page-name", id: uniqueId("ws-name") });
  const top = el("div", { class: "ws__top", dataset: { testid: "alert-title-row" } });
  const silHost = el("div", { class: "sil-host" });
  const chartPanel = el("section", { class: "panel ws-chart" });
  const tabsBox = el("div", { class: "ws-tabs" });
  const tabPanel = el("div", { class: "ws-tp" });
  root.append(nameNode, top, chartPanel, tabsBox, tabPanel);
  top.after(silHost);
  let alertAnswer = null;
  let builder = null;
  let history = null;
  let tab = isNew ? "builder" : hash.tab;
  let chart = null;
  let silenceForm = null;
  let ask = null; // the inline question of the title row: "delete" or "leave"
  let leaveGo = null;
  let destroyed = false;
  let dryChart = null;
  const item = () => (uid ? S.byUid.get(uid) : null);
  const folderOf = () => (isNew ? hash.folder : item() && item().folder);

  // --- the title row (30a.8) ---------------------------------------------------------------------------------------------------------------

  function paintTop() {
    clear(top);
    const it = item();
    const title = isNew ? "New alert" : it.title;
    nameNode.textContent = title;
    const row = el("div", { class: "ws__title" });
    if (!isNew) {
      const words = seriesWords(it);
      append(row, [stateWords(it), silencedMark(it), words ? el("span", { class: "ws__ser", text: words }) : null, ...readOnlyMarks(it).slice(0, 1)]);
      if (stateOf(it) === "error" && it.status.reason) row.append(el("span", { class: "ws__why", text: it.status.reason }));
    }
    const acts = el("div", { class: "ws__acts" });
    if (ask === "delete") {
      acts.append(button("Confirm delete", { class: "btn btn--danger btn--sm", dataset: { testid: "alert-delete-confirm" }, on: { click: doDelete } }),
        button("Cancel", { class: "btn btn--sm", on: { click: () => { ask = null; paintTop(); } } }));
    } else if (ask === "leave") {
      acts.append(el("span", { class: "ed-bar__ask", text: isNew ? "The new alert is not saved." : "The changes are not saved." }),
        button("Discard and leave", { class: "btn btn--danger btn--sm", on: { click: () => { const go = leaveGo; ask = null; leaveGo = null; if (builder && builder.discard) builder.discard(); if (go) go(); } } }),
        button("Stay", { class: "btn btn--sm", on: { click: () => { ask = null; leaveGo = null; paintTop(); } } }));
    } else if (!isNew) {
      if (it.access && it.access.silence && it.status) {
        const sil = button("Silence", { "aria-expanded": String(Boolean(silenceForm)), dataset: { testid: "alert-silence" } }, "bell-off", { size: "sm" });
        sil.addEventListener("click", () => toggleSilence(sil));
        acts.append(sil);
      }
      const ctl = controlButton(S, it, (answer) => {
        if (builder && builder.applyControl) builder.applyControl(answer);
        S.reload();
      }, "alert-control");
      if (ctl) acts.append(ctl);
      if (!it.read_only && it.access && it.access.write) acts.append(button("Delete", { class: "btn btn--sm", dataset: { testid: "alert-delete" }, on: { click: () => { ask = "delete"; paintTop(); } } }, "trash", { size: "sm" }));
      const ro = readOnlyMarks(it);
      if (ro.length) acts.append(ro[1]);
    }
    row.append(acts);
    top.append(row);
    // A new alert has no state: its title row shows only for the question of a leave (30a.15).
    top.hidden = isNew && ask === null;
    if (!isNew) {
      append(top, [lineNode(lineFor(it), "ws__rec"), escalationNode(S, it), marksNode(S, it, wordIncident(it))]);
    }
  }

  const lineFor = (it) => {
    const line = stateLine(it, S.now(), S.readAt);
    if (!line || line.kind === "error") return null;
    return { ...line, kind: line.kind === "fail" ? "fail" : line.kind === "pend" ? "pend" : "ok" };
  };

  async function doDelete() {
    const it = item();
    try {
      const saveId = await A.newSaveId();
      await A.deleteAlert(it.uid, it.etag, saveId);
      notify({ level: "info", text: `The alert ${it.title} is deleted.` });
      ask = null;
      if (builder && builder.discard) builder.discard();
      await S.reload();
      S.go("", { replace: true });
    } catch (error) {
      notify({ level: "error", text: error && error.status === 409 ? "The alert changed. Read it again and try again." : actionError(error, { what: "delete" }) });
    }
  }

  // --- the form of a silence (30a.17 rules 4 to 7) -----------------------------------------------------------------------------------------

  function toggleSilence(anchor) {
    if (silenceForm) {
      silenceForm.close();
      return;
    }
    silenceForm = silenceFormFor(S, item(), () => {
      silenceForm = null;
      paintTop();
      top.querySelector("[data-testid='alert-silence']")?.focus();
    });
    silHost.append(silenceForm.el);
    anchor.setAttribute("aria-expanded", "true");
    silenceForm.focus();
  }

  // --- the chart of the alert (30a.8) -----------------------------------------------------------------------------------------------------

  function paintChart() {
    if (chart) chart.destroy();
    chart = null;
    clear(chartPanel);
    const it = item();
    const doc = alertAnswer && alertAnswer.document;
    const cond = conditionOf(doc);
    const head = el("div", { class: "ws-chart__head" });
    const titleNode = el("h2", { class: "panel__title" });
    if (isNew || !cond) titleNode.append(dryChart ? dryChart.title : "Values");
    else titleNode.append("Value of ", el("code", { text: cond.input || "?" }), ", input of ", el("code", { text: cond.condition }));
    const period = S.view.to === "now" && /^now-/.test(S.view.from) ? `last ${S.view.from.slice(4)}` : `${utcText(S.range().from, "mdhm")} to ${utcText(S.range().to, "mdhm")} UTC`;
    const note = isNew ? (dryChart ? dryChart.note : "the Dry run shows the series here") : `every ${it.every || "-"} · ${period.toLowerCase()}`;
    head.append(titleNode, el("span", { class: "card__head-note", text: note }));
    if (!isNew) head.append(factsList(S, it));
    chartPanel.append(head);
    if (isNew) {
      if (dryChart) {
        const host = el("div", { class: "achart panel__plot" });
        const box = el("div", { class: "ws-chart__body", dataset: { testid: "alert-chart" } }, host);
        chartPanel.append(box);
        drawPlot(host, dryChart.spec);
      } else chartPanel.append(el("div", { class: "ws-chart__empty", dataset: { testid: "alert-chart" } }, el("p", { class: "muted-note", text: "No values yet" })));
      return;
    }
    if (!it.status) {
      chartPanel.append(unknownChart());
      return;
    }
    const body = el("div", { class: "ws-chart__body" });
    const key = el("div", { class: "legend-row", dataset: { testid: "alert-key" } });
    chart = createChart(S.set, {
      testid: "alert-chart",
      lane: true,
      load: async (signal) => {
        const range = S.range();
        const points = Math.min(10000, Math.max(60, Math.round(body.clientWidth || 800)));
        const [values, runs] = await Promise.all([
          A.alertValues(it.uid, { from_ms: range.from, to_ms: range.to, max_points: points, max_series: 5 }, signal),
          A.alertRuns(it.uid, { from_ms: range.from, to_ms: range.to, max_points: points }, signal),
        ]);
        const spec = alertSpec(S, it, values, range);
        spec.onZoom = (from, to) => S.zoom(from, to);
        spec.runs = runs;
        const off = stateOf(it) === "disabled" ? "No run in the period: the alert is disabled." : it.status && !it.status.scheduled ? "No run in the period: the alert is not scheduled." : "No run in the period.";
        spec.laneText = { none: off, maxMs: S.session.alerting.max_evaluation_time_ms || 0 };
        paintKey(key, it, spec, values, runs);
        return spec;
      },
    });
    chart.el.querySelector(".astrips").dataset.testid = "alert-strip";
    body.append(chart.el, key);
    chartPanel.append(body);
  }

  // The key under the chart (30a.8): the drawn series, "+<n> series", the levels, the marks of the runs and the states.
  function paintKey(key, it, spec, values) {
    clear(key);
    const newest = new Map((values.series || []).map((s) => [s.key, (s.points || []).length ? s.points[s.points.length - 1][2] : null]));
    spec.series.forEach((s, i) => key.append(seriesKey(s.key, i, newest.get(s.key) || null)));
    const more = moreSeries(spec.more);
    if (more) key.append(el("span", { class: "chartCore__legendItem", tabIndex: 0, "data-tooltip": "Not drawn: the chart draws 5 series", text: more.text }));
    for (const step of it.steps || []) {
      key.append(el("span", { class: "chartCore__legendItem" }, el("i", { class: `lg lg-limit lg-limit--${step.severity}` }), el("span", { text: levelWords([step], it.unit) })));
    }
    const max = S.session.alerting.max_evaluation_time_ms || 0;
    key.append(el("span", { class: "chartCore__legendItem lg-runs" }, el("b"), el("span", { text: "runs (height: duration)" })),
      el("span", { class: "chartCore__legendItem lg-runs" }, el("b", { class: "lg-run--inc" }), el("span", { text: "failed run" })),
      el("span", { class: "chartCore__legendItem lg-runs", tabIndex: 0, "data-tooltip": `More than half of alerting.max_evaluation_time (${durationText(max)})` }, el("b", { class: "lg-run--slow" }), el("span", { text: "slow" })));
    const states = el("span", { class: "legend-row__states" });
    for (const [kind, cls] of [["firing", "firing"], ["error", "error"], ["silenced", "silenced"], ["disabled", "off"], ["no_run", "none"]]) {
      states.append(el("span", { class: "chartCore__legendItem" }, el("i", { class: `lg lg--${cls}` }), el("span", { text: KIND_WORDS[kind] })));
    }
    key.append(states);
  }

  // --- the tabs (30a.9) ---------------------------------------------------------------------------------------------------------------------

  function paintTabs() {
    clear(tabsBox);
    const it = item();
    const open = it && it.status ? (it.status.incidents || []).length : 0;
    const list = el("div", { class: "tabs", role: "tablist", "aria-label": "Alert", dataset: { testid: "alert-tabs" } });
    const make = (name, label, extra = null) => {
      const node = el("button", { type: "button", class: "tab ws-tab", role: "tab", id: `ws-tab-${name}`, "aria-selected": String(tab === name), "aria-controls": "ws-tabpanel", tabIndex: tab === name ? 0 : -1, dataset: { testid: `alert-tab-${name}` } }, label, extra);
      node.addEventListener("click", () => selectTab(name));
      return node;
    };
    const builderTab = make("builder", "Builder");
    const historyTab = make("history", "History", open ? badge(`${open} open`, "error") : null);
    if (isNew) {
      historyTab.setAttribute("aria-disabled", "true");
      historyTab.setAttribute("data-tooltip", "No history yet: the alert is not saved");
    }
    list.append(builderTab, historyTab);
    list.addEventListener("keydown", (event) => {
      const tabs = [builderTab, historyTab].filter((t) => t.getAttribute("aria-disabled") !== "true");
      const at = tabs.indexOf(document.activeElement);
      const go = { ArrowRight: at + 1, ArrowLeft: at - 1, Home: 0, End: tabs.length - 1 }[event.key];
      if (go === undefined) return;
      event.preventDefault();
      const next = tabs[(go + tabs.length) % tabs.length];
      next.focus();
      next.click();
    });
    tabsBox.append(list);
  }

  function selectTab(name) {
    if (name === "history" && isNew) return;
    if (name === tab && tabPanel.firstChild) return;
    tab = name;
    const url = new URL(window.location.href);
    url.hash = `#alert=${uid}${name === "history" ? "&tab=history" : ""}`;
    if (!isNew) window.history.replaceState(window.history.state, "", url);
    paintTabs();
    paintPanel();
    tabsBox.querySelector(`#ws-tab-${name}`)?.focus();
  }

  function paintPanel() {
    // A change of tab keeps the draft (30a.15): the builder stays mounted and hides.
    for (const child of [...tabPanel.children]) child.hidden = true;
    tabPanel.id = "ws-tabpanel";
    tabPanel.setAttribute("role", "tabpanel");
    tabPanel.setAttribute("aria-labelledby", `ws-tab-${tab}`);
    if (tab === "builder") {
      if (!builder) mountBuilder();
      else builder.panel.hidden = false;
    } else {
      if (!history) {
        history = createHistory(S, { uid, item: item, alert: () => alertAnswer });
        tabPanel.append(history.el);
      }
      history.el.hidden = false;
    }
  }

  function builderHost() {
    const it = item();
    return {
      uid,
      folder: folderOf(),
      item: it || null,
      alert: alertAnswer,
      session: S.session,
      folders: S.groups().filter((f) => f.access && f.access.write && !f.read_only),
      channels: S.channels.items || [],
      api: A,
      model,
      range: () => S.range(),
      drawPlot,
      seriesKey,
      notify,
      showDryRun(answer, spec) {
        if (!isNew) return;
        dryChart = { spec, title: spec.title, note: `Dry run at ${utcText(answer.at_ms || Date.now(), "hms")} UTC, not stored` };
        paintChart();
      },
      clearDryRun() {
        dryChart = null;
        if (isNew) paintChart();
      },
      async onSaved(answer) {
        await S.reload();
        if (isNew && answer && answer.uid) {
          S.go(`alert=${answer.uid}`, { replace: true });
          return;
        }
        alertAnswer = await A.alert(uid).catch(() => alertAnswer);
        paintAll();
      },
      onDeleted: () => S.reload().then(() => S.go("", { replace: true })),
      onDirty: () => {},
    };
  }

  async function mountBuilder() {
    const panel = el("div", { class: "ws-builder", dataset: { testid: "alert-builder" } });
    tabPanel.append(panel);
    builder = { panel, dirty: () => false };
    try {
      const mod = await import("./builder.js");
      if (destroyed) return;
      const made = mod.mountBuilder(panel, builderHost());
      builder = { ...made, panel };
    } catch (error) {
      if (destroyed) return;
      console.error(error);
      clear(panel);
      panel.append(emptyState({ icon: "error", title: "The builder did not load.", inline: true, actions: [button("Retry", { class: "btn btn--sm", on: { click: () => { panel.remove(); builder = null; mountBuilder(); } } })] }));
    }
  }

  function paintAll() {
    if (destroyed) return;
    if (!isNew && !item()) return;
    paintTop();
    paintChart();
    paintTabs();
  }

  // --- start -----------------------------------------------------------------------------------------------------------------------------

  paintAll();
  paintPanel();
  if (!isNew) {
    A.alert(uid).then((answer) => {
      if (destroyed) return;
      alertAnswer = answer;
      paintChart();
      if (builder && builder.setAlert) builder.setAlert(answer);
    }).catch((error) => {
      if (destroyed || (error && error.code === "aborted")) return;
      if (error && (error.status === 404 || error.status === 403)) {
        notify({ level: "info", text: "This alert does not exist, or you cannot see it." });
        S.go("", { replace: true });
      }
    });
  }

  // Escape closes, in this order, the form of a silence and a confirmation (30a.20).
  const onKey = (event) => {
    if (event.key !== "Escape" || event.defaultPrevented) return;
    if (silenceForm && root.contains(document.activeElement)) {
      silenceForm.close();
      event.preventDefault();
    } else if (ask) {
      ask = null;
      leaveGo = null;
      paintTop();
      event.preventDefault();
    }
  };
  document.addEventListener("keydown", onKey);

  return {
    el: root,
    folder: folderOf(),
    setTab: (name) => selectTab(name),
    dirty: () => Boolean(builder && builder.dirty && builder.dirty()),
    confirmLeave(go) {
      ask = "leave";
      leaveGo = go;
      paintTop();
      top.querySelector(".btn--danger")?.focus();
    },
    refresh() {
      if (!isNew && !item()) {
        notify({ level: "info", text: "This alert does not exist, or you cannot see it." });
        S.go("", { replace: true });
        return;
      }
      paintTop();
      paintTabs();
      if (chart) chart.reload();
      else paintChart();
      if (history && history.refresh) history.refresh();
      if (silenceForm && silenceForm.refresh) silenceForm.refresh();
    },
    destroy() {
      destroyed = true;
      document.removeEventListener("keydown", onKey);
      if (chart) chart.destroy();
      if (builder && builder.destroy) builder.destroy();
      if (history) history.destroy();
    },
  };
}

/** The facts at the right of the chart title (30a.8, 30a.21): the worst value now, the time in the state word, and the next run. */
function factsList(S, it) {
  const s = it.status;
  const list = el("dl", { class: "ws-facts" });
  const fact = (title, value, sub, bad = false) => list.append(el("div", { class: `gfact ws-fact${bad ? " gfact--bad" : ""}` }, el("dt", { text: title }), el("dd", { text: value }), sub ? el("dd", { class: "ws-fact__s", text: sub }) : null));
  if (!s) return list;
  const key = stateOf(it);
  const now = S.now();
  if (key === "error") fact("Now", "no value", s.reason || "", true);
  else if (key !== "disabled") {
    const word = worstWord(it);
    const title = word === "highest" ? "Highest now" : word === "lowest" ? "Lowest now" : "Now";
    fact(title, s.worst ? valueText(s.worst.value, it.unit) : "-", seriesWords(it) || (it.steps ? levelWords(it.steps, it.unit) : ""), key === "firing");
  }
  if (s.since) {
    const since = Date.parse(s.since);
    fact(`${stateWord(it)} for`, age(now - since), `since ${utcText(since, "mdhm")} UTC`);
  }
  const run = s.last_run;
  const leads = S.list.alerting && S.list.alerting.reason === "no_leader";
  let value = "none";
  let sub = "";
  if (key === "disabled") sub = "no run while the alert is disabled";
  else if (!s.scheduled) sub = "not scheduled: a check of the configuration fails";
  else {
    value = leads ? "no pod leads" : s.next_run_at ? `in ${age(Date.parse(s.next_run_at) - now)}` : "none";
    if (run) sub = `last run ${run.class === "decided" ? "decided" : "failed"}, ${age(now - Date.parse(run.at))} ago, ${durationText(run.duration_ms)}`;
  }
  fact("Next run", value, sub);
  return list;
}

/** The form of a silence of an alert (30a.17 rules 4 to 7). `onClose` runs after Cancel, Escape or a silence. */
function silenceFormFor(S, it, onClose) {
  const maxMs = S.session.alerting.max_silence_ms;
  const lengths = LENGTHS.filter((l) => l <= maxMs);
  const series = el("select", { class: "input", "aria-label": "Series", dataset: { testid: "silence-series" } }, el("option", { value: "", text: "Each series" }));
  const until = el("select", { class: "input", "aria-label": "Until", dataset: { testid: "silence-until" } }, ...lengths.map((l) => el("option", { value: String(l), text: lengthText(l), selected: l === 3600000 })));
  const ends = el("span", { class: "muted-note" });
  const note = el("input", { class: "input", "aria-label": "Note", maxlength: 500, dataset: { testid: "silence-note" } });
  const noteError = el("p", { class: "field-error", role: "alert", hidden: true, text: "Write a note: 1 to 500 characters." });
  const preview = el("p", { class: "sil-strip__prev muted-note", role: "status" });
  const cancel = button("Cancel", { class: "btn btn--sm" });
  const send = button("Silence", { class: "btn btn--primary btn--sm", dataset: { testid: "silence-send" } });
  const field = (label, control, extra = null, cls = "sil-strip__f") => el("label", { class: `field ${cls}` }, el("span", { class: "field__label", text: label }), control, extra);
  const node = el("div", { class: "sil-strip", dataset: { testid: "alert-silence-form" } },
    el("div", { class: "sil-strip__head" }, icon("bell-off", 16), el("strong", { text: "New silence" })),
    el("div", { class: "sil-strip__fields" }, field("Series", series), field("Until", until, ends), field("Note", note, noteError, "sil-strip__note")),
    el("div", { class: "sil-strip__foot" }, preview, el("div", { class: "sil-strip__btns" }, cancel, send)));
  const paintEnds = () => {
    ends.textContent = `Ends ${utcText(S.now() + Number(until.value), "mdhm")} UTC`;
  };
  paintEnds();
  until.addEventListener("change", paintEnds);
  const firing = (it.status.incidents || []).find((i) => i.kind === "firing") || null;
  const errorInc = (it.status.incidents || []).find((i) => i.kind === "error") || null;
  let detail = null;
  const paintPreview = () => {
    const key = series.value;
    if (!series.selectedIndex) {
      const keys = firing ? (firing.members || []).map((m) => keyText(m.key)) : [];
      const n = (firing ? firing.members_open : 0) + (errorInc ? 1 : 0);
      const names = [...keys, ...(errorInc ? ["the Error incident"] : [])];
      preview.textContent = `Affected open series: ${n}${names.length ? ` · ${names.join(", ")}` : ""}`;
      return;
    }
    if (!firing) {
      preview.textContent = "Affected open series: 0";
      return;
    }
    const known = (firing.members || []).some((m) => m.key === key);
    if (known) {
      preview.textContent = `Affected open series: 1 · ${keyText(key)}`;
      return;
    }
    const finish = () => {
      const member = (detail.members || []).find((m) => m.key === key && m.left_at === null);
      if (member) preview.textContent = `Affected open series: 1 · ${keyText(key)}`;
      else if ((firing.members_open || 0) > 100 && (detail.members || []).length >= 100) preview.textContent = "Affected open series: not known";
      else preview.textContent = "Affected open series: 0";
    };
    // For one key, the page reads the firing incident one time (30a.17 rule 6).
    if (detail) finish();
    else A.incident(firing.id).then((answer) => {
      detail = answer;
      finish();
    }).catch(() => {
      preview.textContent = "Affected open series: not known";
    });
  };
  series.addEventListener("change", paintPreview);
  paintPreview();
  // The keys of one values read with max_series = MAX_VALUE_SERIES and max_points = 1, in byte order (30a.17 rule 5).
  const range = S.range();
  A.alertValues(it.uid, { from_ms: range.from, to_ms: range.to, max_points: 1, max_series: 50 }).then((answer) => {
    const enc = new TextEncoder();
    const keys = (answer.series || []).map((s) => s.key).sort((a, b) => {
      const x = enc.encode(a);
      const y = enc.encode(b);
      for (let i = 0; i < Math.min(x.length, y.length); i++) if (x[i] !== y[i]) return x[i] - y[i];
      return x.length - y.length;
    });
    for (const k of keys) series.append(el("option", { value: k, text: keyText(k) }));
    if (answer.more > 0) series.append(el("option", { disabled: true, text: `${answer.more} more series: not listed` }));
  }).catch(() => {});
  const close = () => {
    node.remove();
    onClose();
  };
  cancel.addEventListener("click", close);
  node.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      close();
    }
  });
  send.addEventListener("click", async () => {
    const text = note.value;
    if ([...text].length < 1 || [...text].length > 500) {
      noteError.hidden = false;
      note.setAttribute("aria-invalid", "true");
      note.focus();
      return;
    }
    const start = S.now();
    const body = { uid: it.uid, start_ms: start, end_ms: start + Number(until.value), note: text };
    if (series.selectedIndex > 0) body.series = series.value;
    try {
      const answer = await A.createSilence(body);
      notify({ level: "info", text: `Silenced until ${utcText(answer.end_ms)} UTC.` });
      close();
      S.reload();
    } catch (error) {
      notify({ level: "error", text: actionError(error, { title: it.title, what: "silence" }) });
    }
  });
  return { el: node, close, focus: () => series.focus(), refresh: paintEnds };
}

