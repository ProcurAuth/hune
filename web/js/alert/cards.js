// The alerts page (30a.4 to 30a.7, 30a.17, 30a.19): the band of open incidents, the filter row, the group cards and the alert cards. The page
// state `S` comes from page.js: the list answer of 30.4, the channels of 30.17, the period and the filters, the set of the charts. Each text of the
// page is a text of 30a.21. A text of the server or of a document goes in the DOM with textContent only (9.1).

import { anchorPopup, append, badge, button, clear, el, emptyState, icon, notify, tooltip, uniqueId } from "../ui.js";
import * as A from "./api.js";
import { createChart, seriesColor, SEV_COLORS } from "./chart.js";
import {
  age, channelMarks, drawnSeries, emptyHint, escalationLine, filterValues, groupChartKind, groupCounts, groupSeries, isSilenced,
  keyText, lengthText, levelWords, matches, noFilters, selectorText, stateBadge, stateLine, stateOf, stateWord, totalText,
  utcText, valueText, wordIncident, worstWord, withoutChip,
} from "./model.js";

const LEVEL_RANK = { critical: 0, warning: 1, info: 2 };
const STATE_TONE = { firing: "error", error: "info", ok: "ok", disabled: null, unknown: null };

// --- small parts of a card, shared with the workspace ---------------------------------------------------------------------------------------

/**
 * The badge of the state of an alert (30a.7 rules 1 and 2): a short word with its dot, one width for every word. The full words are its
 * accessible name and its tooltip. `more` is a text that the tooltip adds (a card puts the state line and the escalation there). `focus` makes
 * the badge a stop of the keyboard, for the tooltip.
 */
export function stateWords(item, { more = "", focus = false } = {}) {
  const b = stateBadge(item);
  const word = badge(b.word, b.tone);
  word.classList.add("state", `state--${b.key}`);
  word.setAttribute("role", "img");
  word.setAttribute("aria-label", more ? `${b.label}. ${more}` : b.label);
  tooltip(word, more ? `${b.label}. ${more}` : b.label, "start");
  if (focus) word.tabIndex = 0;
  return el("span", { class: "gcard__st" }, word);
}

/** The muted bell after the state word of a silenced alert (30a.17 rule 9), or null. */
export function silencedMark(item) {
  if (!isSilenced(item)) return null;
  const end = Math.max(...item.status.silenced.map((s) => s.end_ms));
  const text = `Silenced until ${utcText(end)} UTC`;
  return el("span", { class: "amark", role: "img", tabIndex: 0, "aria-label": text, "data-tooltip": text }, icon("bell-off", 16));
}

/** The channel marks of an alert (30a.7 rule 6). `incident` is the incident whose escalation they follow. */
export function marksNode(S, item, incident, title = item.title) {
  const box = el("span", { class: "arow__chans", role: "group", "aria-label": `Channels of ${title}` });
  for (const m of channelMarks(item, S.known, incident)) {
    const cls = ["chan", m.later ? "chan--later" : "", m.kind === "unknown" ? "chan--gone" : ""].filter(Boolean).join(" ");
    box.append(el("span", { class: cls, role: "img", tabIndex: 0, "aria-label": m.tip, "data-tooltip": m.tip, dataset: { channel: m.name } }, icon(m.icon, 14)));
  }
  return box;
}

/** A line of 25.16 or the escalation line: the text, a tooltip and, for "clear" and "pend", the bar of the time spent (30a.7 rules 4 and 5). */
export function lineNode(line, extra = "") {
  if (!line) return null;
  const node = el("div", { class: `rec rec--${line.kind} ${extra}`.trim() }, el("span", { class: "rec__t", text: line.text }));
  if (line.share !== null && line.share !== undefined) node.append(el("span", { class: "rec__bar", "aria-hidden": "true" }, el("i", { style: { width: `${Math.round(line.share * 100)}%` } })));
  if (line.tip) {
    node.tabIndex = 0;
    node.setAttribute("data-tooltip", line.tip);
    node.setAttribute("aria-label", `${line.text} ${line.tip}`);
  }
  return node;
}

/** The kind of a line for its colour: the failed run, back to normal, in breach, an error reason. */
const lineOf = (S, item) => {
  const line = stateLine(item, S.now(), S.readAt);
  if (!line) return null;
  return { ...line, kind: line.kind === "fail" ? "fail" : line.kind === "pend" ? "pend" : line.kind === "error" ? "fail" : "ok" };
};

/** The escalation line of the incident of the state word (30a.7 rule 5), or null. */
export function escalationNode(S, item) {
  const esc = escalationLine(wordIncident(item), item.notify, S.now());
  return esc ? lineNode({ kind: "esc", text: esc.text, tip: esc.tip, share: null }, "rec--sm") : null;
}

const capital = (text) => (text ? text.charAt(0).toUpperCase() + text.slice(1) : text);

/**
 * The four cells of the line of a card (30a.7 rules 7 and 8, 30a.21): highest, interval, last and next. A value that does not exist is "-".
 * Each cell has a tooltip with the full words. The tooltip of the first cell has the conditions of the alert (the levels and the time in the state).
 */
export function cellsOf(S, item) {
  const s = item.status;
  const key = stateOf(item);
  const now = S.now();
  const since = s && s.since ? age(now - Date.parse(s.since)) : null;
  const known = (key === "ok" || key === "firing") && s && s.worst;
  const conditions = [];
  if (key === "error" && s.reason) conditions.push(s.reason);
  if (item.steps) conditions.push(levelWords(item.steps, item.unit));
  if (since && key !== "unknown") conditions.push(key === "disabled" ? `disabled for ${since}` : `${stateWord(item)} for ${since}`);
  const cells = [{ k: worstWord(item), v: known ? valueText(s.worst.value, item.unit) : "-", tip: capital(conditions.join(" · ")) || "No condition." }];
  cells.push({ k: "interval", v: item.every || "-", tip: item.every ? `Interval ${item.every}.` : "The interval is not known." });
  let last = { v: "-", tip: "The runs are unknown." };
  let next = { v: "-", tip: "The runs are unknown." };
  if (s) {
    if (key === "disabled") last = next = { v: "-", tip: "No run: disabled." };
    else if (!s.scheduled) last = next = { v: "-", tip: "No run: not scheduled." };
    else {
      const run = s.last_run;
      const failed = run && (run.class === "error" || run.class === "no_data");
      const ago = run ? age(now - Date.parse(run.at)) : null;
      last = run ? { v: `${ago} ago${failed ? ", error" : ""}`, tip: `Last run ${ago} ago${failed ? `, error, ${run.code}` : ""}.` } : { v: "-", tip: "No run yet." };
      if (S.list.alerting && S.list.alerting.reason === "no_leader") next = { v: "-", tip: "No run while no pod leads." };
      else if (s.next_run_at) {
        const wait = age(Date.parse(s.next_run_at) - now);
        next = { v: wait, tip: `Next run in ${wait}.` };
      } else next = { v: "-", tip: "No next run." };
    }
  }
  cells.push({ k: "last", ...last }, { k: "next", ...next });
  return cells;
}

/** The text of an error answer of an action (30a.21 "Errors of actions"). */
export function actionError(error, { title = "", what = "control" } = {}) {
  const code = error && error.code;
  if (code === "alerting_unavailable") return "PostgreSQL does not answer. Try again.";
  if (what === "silence" && code === "invalid_silence") {
    const reason = error.extra && error.extra.reason;
    if (reason === "ended") return "The end of the silence is in the past.";
    if (reason === "too_long") return `A silence lasts ${lengthText(error.extra.max_ms || 0)} at most.`;
    if (reason === "bad_series") return "This series key cannot have a silence.";
    if (reason === "too_many") return title === "group" ? "This group has too many silences: 16 active, or 60 in one hour." : "This alert has too many silences: 16 active, or 60 in one hour.";
  }
  if (what === "control") {
    if (error && error.status === 403 && code !== "read_only_store") return `${title} is not changed: you have no alert.control.`;
    if (error && error.status === 409) return `${title} changed. Load the page again.`;
    if (code === "invalid_document") {
      const first = error.extra && Array.isArray(error.extra.errors) && error.extra.errors[0];
      return `${title} is not enabled: ${first ? first.message : error.message}.`;
    }
  }
  return `The request failed: ${code || "network_error"}.`;
}

const isAbort = (error) => error && (error.name === "AbortError" || error.code === "aborted");

/** Sends the control route of 30.9 for one alert with the message "" (30a.7 rule 11). It returns the answer, or throws. */
export async function sendControl(item, enabled) {
  const saveId = await A.newSaveId();
  return A.controlAlert(item.uid, { enabled, message: "" }, item.etag, saveId);
}

/** The Silence toggle of an alert card (30a.17 rules 1, 2 and 9). `onDone` runs after a change. */
export function silenceButton(S, item, onDone) {
  const own = item.status ? (item.status.silenced || []).filter((s) => s.folder === null) : [];
  const folderOnly = isSilenced(item) && own.length === 0;
  const on = own.length > 0;
  const length = lengthText(S.quickMs);
  // A button that the reader cannot use stays on the card, dimmed, with its reason (30a.7 rule 12).
  const why = !item.status ? "PostgreSQL does not answer." : !item.access || !item.access.silence ? "You have no alert.silence" : folderOnly ? "Silenced by the group: Unsilence on the group card." : null;
  // A silence of the group shows the button as pressed too (dimmed): the button is the one mark of a silence on the card (30a.17 rule 9).
  const pressed = on || folderOnly;
  const btn = button(pressed ? "Unsilence" : "Silence", { "aria-pressed": String(pressed), dataset: { act: "sil", testid: `alert-card-${item.uid}-silence` } }, pressed ? "bell" : "bell-off", { size: "sm" });
  tooltip(btn, why || (on ? "Cancel the active silences" : `Silence for ${length}. Options: open the alert.`));
  if (why) btn.setAttribute("aria-disabled", "true");
  btn.addEventListener("click", async () => {
    if (why || btn.getAttribute("aria-busy") === "true") return;
    btn.setAttribute("aria-busy", "true");
    try {
      if (on) {
        for (const s of own) await A.cancelSilence(s.id);
        notify({ level: "info", text: `${own.length} silence${own.length === 1 ? "" : "s"} of ${item.title} cancelled.` });
      } else {
        const start = S.now();
        const answer = await A.createSilence({ uid: item.uid, start_ms: start, end_ms: start + S.quickMs, note: "Silenced from the card" });
        notify({ level: "info", text: `${item.title} silenced until ${utcText(answer.end_ms)} UTC.` });
      }
      onDone();
    } catch (error) {
      if (!isAbort(error)) notify({ level: "error", text: actionError(error, { title: item.title, what: "silence" }) });
    } finally {
      btn.removeAttribute("aria-busy");
    }
  });
  return btn;
}

/**
 * Disable or Enable of an alert (30a.7 rule 11). Without the right, for a read-only alert and for an invalid alert, the workspace shows no button
 * (null). The card shows it dimmed with its reason (`dimmed`, 30a.7 rule 12).
 */
export function controlButton(S, item, onDone, testid = `alert-card-${item.uid}-control`, { dimmed = false } = {}) {
  const why = item.read_only ? "Read-only file: change enabled in the file" : !item.access || !item.access.control ? "You have no alert.control" : item.state === "invalid" ? "This alert is not valid." : null;
  if (why && !dimmed) return null;
  const enabled = item.enabled === true;
  const label = enabled ? "Disable" : "Enable";
  const btn = button(label, { dataset: { testid } }, enabled ? "pause" : "play", { size: "sm" });
  tooltip(btn, why || label);
  if (why) btn.setAttribute("aria-disabled", "true");
  btn.addEventListener("click", async () => {
    if (why || btn.getAttribute("aria-busy") === "true") return;
    btn.setAttribute("aria-busy", "true");
    try {
      const answer = await sendControl(item, !enabled);
      onDone(answer);
    } catch (error) {
      if (!isAbort(error)) notify({ level: "error", text: actionError(error, { title: item.title }) });
    } finally {
      btn.removeAttribute("aria-busy");
    }
  });
  return btn;
}

/** The marks of a read-only alert (30a.19): the badge "Read-only" and the lock. The card shows the lock only (30a.7 rule 13). */
export function readOnlyMarks(item) {
  if (!item.read_only) return [];
  const ro = el("span", { class: "badge ro-badge", tabIndex: 0, "data-tooltip": `File of the store ${item.store}: Hune never writes it.` }, icon("lock", 12), el("span", { text: "Read-only" }));
  const text = `Read-only file ${item.folder}/${item.uid}.alert.json: change enabled in the file`;
  const lock = el("span", { class: "amark", role: "img", tabIndex: 0, "aria-label": text, "data-tooltip": text }, icon("lock", 16));
  return [ro, lock];
}

/** The empty state of a chart while PostgreSQL does not answer (30a.19). */
export function unknownChart() {
  return el("div", { class: "avoid" }, el("div", { class: "panel__overlay", dataset: { kind: "empty" } },
    emptyState({ icon: "plug-off", title: "Unknown: PostgreSQL does not answer.", inline: true })));
}

// --- the band of open incidents (30a.4) ----------------------------------------------------------------------------------------------------

const BAND_ROWS = 10;

function bandRows(S, items) {
  const rows = [];
  for (const item of items) {
    if (!item.status || item.status.state === "disabled") continue;
    for (const inc of item.status.incidents || []) rows.push({ item, inc });
  }
  rows.sort((a, b) => (LEVEL_RANK[a.inc.level] ?? 3) - (LEVEL_RANK[b.inc.level] ?? 3) || Date.parse(b.inc.opened_at) - Date.parse(a.inc.opened_at));
  return rows;
}

function bandRow(S, { item, inc }) {
  const href = `alerts#alert=${item.uid}`;
  const folder = S.folderTitle(item.folder);
  const level = inc.level || "critical";
  const what = el("span", { class: "inc-mem", role: "cell" });
  if (inc.kind === "error") what.append(el("span", { class: "inc-reason", text: inc.reason || "" }));
  else {
    for (const m of (inc.members || []).slice(0, 3)) {
      what.append(el("span", { class: "inc-s" }, el("code", { text: keyText(m.key) }), " ", el("b", { text: valueText(m.value, item.unit) }), " ",
        el("span", { class: `lvl lvl--sm lvl--${m.level}`, text: m.level })));
    }
    const rest = (inc.members_open || 0) - Math.min(3, (inc.members || []).length);
    if (rest > 0) what.append(el("span", { class: "inc-more", text: `and ${rest} more` }));
  }
  const opened = Date.parse(inc.opened_at);
  const word = stateWords({ status: { state: inc.kind, level: inc.level } });
  return el("div", { class: "inc-row", role: "row", style: { "--sev": `var(--viz-${SEV_COLORS[level]})` }, dataset: { testid: `inc-${item.uid}-${inc.kind}` } },
    el("span", { class: "inc-sev", role: "cell", text: level }),
    el("span", { class: "inc-name", role: "cell" }, el("a", { class: "inc-link", href, title: `Open ${item.title}`, text: item.title }), el("span", { class: "inc-g", text: folder })),
    el("span", { class: "inc-word", role: "cell" }, word),
    what,
    el("span", { class: "inc-since", role: "cell" }, el("b", { text: age(S.now() - opened) }), el("span", { text: `since ${utcText(opened)}` })),
    el("span", { role: "cell", class: "inc-chans" }, marksNode(S, item, inc)),
    el("span", { class: "inc-chev", "aria-hidden": "true" }, icon("chevron-right", 16)));
}

/** The band of open incidents (30a.4): null when the period does not end at now. */
export function createBand(S) {
  const root = el("section", { class: "alerts-section incs", dataset: { testid: "alerts-band" } });
  // The toggle of the band is a chip of the filter row (30a.4): one node that paint() updates, so a focus on it stays across a paint.
  const chipCount = el("span", { class: "afilters__inc-n" });
  const chip = el("button", { type: "button", class: "btn btn--sm afilters__inc", dataset: { testid: "alerts-band-toggle" } },
    el("span", { class: "afilters__inc-dot", "aria-hidden": "true" }), el("span", { text: "Open incidents" }), chipCount);
  chip.addEventListener("click", () => { open = !open; paint(); });
  let open = true;
  let all = false;
  let lastClosed = undefined;
  let token = 0;
  const paint = () => {
    clear(root);
    root.hidden = S.view.to !== "now";
    chip.hidden = root.hidden;
    if (root.hidden) return;
    const unknown = S.list.alerting && S.list.alerting.reason === "state_unavailable";
    const rows = unknown ? [] : bandRows(S, S.list.items);
    const listId = uniqueId("band");
    const counts = {};
    for (const r of rows) counts[r.inc.level] = (counts[r.inc.level] || 0) + 1;
    const note = ["critical", "warning", "info"].filter((l) => counts[l]).map((l) => `${counts[l]} ${l}`).join(", ");
    const worst = ["critical", "warning", "info"].find((l) => counts[l]);
    chip.setAttribute("aria-expanded", String(open));
    chip.setAttribute("aria-controls", listId);
    tooltip(chip, note || "No open incident");
    chip.style.setProperty("--sev", worst ? `var(--viz-${SEV_COLORS[worst]})` : "var(--success)");
    chipCount.textContent = unknown ? "?" : String(rows.length);
    chipCount.className = `badge ${rows.length ? "badge--error" : unknown ? "badge--unknown" : "badge--ok"} afilters__inc-n`;
    const body = el("div", { class: "section__body", id: listId, hidden: !open });
    root.append(body);
    if (unknown) {
      body.append(el("p", { class: "inc-none inc-none--unknown" }, icon("plug-off", 16), el("span", { text: "Open incidents unknown: PostgreSQL does not answer." })));
      return;
    }
    if (!rows.length) {
      const line = el("p", { class: "inc-none" }, icon("success", 16), el("span", { text: "No open incident." }));
      body.append(line);
      if (lastClosed === undefined) {
        const mine = ++token;
        A.incidents({ open: "false", order: "closed", limit: 1 }).then((answer) => {
          if (mine !== token) return;
          lastClosed = (answer.items || [])[0] || null;
          paint();
        }).catch(() => {
          lastClosed = null;
        });
      } else if (lastClosed) {
        const at = Date.parse(lastClosed.closed_at);
        const title = S.byUid.get(lastClosed.uid)?.title || lastClosed.uid;
        line.append(el("span", { text: ` The last one, ${title}, closed at ${utcText(at)} (${age(S.now() - at)} ago).` }));
      }
      return;
    }
    const table = el("div", { class: "inc-list", role: "table", "aria-label": "Open incidents" },
      el("div", { class: "inc-head", role: "row" }, ...["Severity", "Alert (group)", "State", "Series in breach, or reason", "Open since", "Channels"].map((t) => el("span", { role: "columnheader", text: t })), el("span", { "aria-hidden": "true" })));
    for (const r of all ? rows : rows.slice(0, BAND_ROWS)) table.append(bandRow(S, r));
    if (rows.length > BAND_ROWS) {
      const more = button(all ? "Show the first 10" : `Show all ${rows.length}`, { class: "btn btn--ghost btn--sm", "aria-expanded": String(all), dataset: { testid: "inc-all" } });
      more.addEventListener("click", () => {
        all = !all;
        paint();
        root.querySelector("[data-testid='inc-all']")?.focus();
      });
      table.append(el("div", { class: "inc-foot" }, more));
    }
    body.append(table);
  };
  // A click on a row opens the workspace; a click on a channel mark opens nothing (30a.4, 30a.20).
  root.addEventListener("click", (event) => {
    const row = event.target.closest(".inc-row");
    if (!row || event.target.closest(".chan, a")) return;
    row.querySelector(".inc-link")?.click();
  });
  return { el: root, chip, paint, reset: () => { lastClosed = undefined; } };
}

// --- the filter row (30a.5) --------------------------------------------------------------------------------------------------------------------

const FILTER_ICONS = { state: "bell", group: "folder", channel: "send" };
const FILTER_LABELS = { state: "Filter by state", group: "Filter by group", channel: "Filter by channel" };
const LIST_NAMES = { state: "State", group: "Group", channel: "Channel" };
const STATE_DOTS = { firing: "var(--viz-red)", error: "var(--info)", ok: "var(--success)", disabled: "var(--muted)", unknown: "transparent" };

// The joined menu of a selector with check marks (30a.5 rule 2): a listbox with several choices that stays open while the reader picks values.
function openListbox(anchor, dim, S, onChange) {
  const close = () => {
    stop();
    popup.remove();
    anchor.setAttribute("aria-expanded", "false");
    anchor.classList.remove("is-joined-open");
    document.removeEventListener("pointerdown", outside, true);
  };
  const popup = el("div", { class: "menu menu--joined fmenu", role: "listbox", "aria-multiselectable": "true", "aria-label": LIST_NAMES[dim], tabIndex: -1, dataset: { testid: `filter-${dim}-menu` } });
  const fill = (focusValue = null) => {
    clear(popup);
    for (const v of filterValues(dim, S.list.items, S.groups(), S.view)) {
      const dot = dim === "state" ? el("span", { class: "fdot", style: { background: STATE_DOTS[v.value] } }) : null;
      const opt = el("div", { class: `menu__item${v.off ? " fmenu__off" : ""}`, role: "option", tabIndex: -1, "aria-selected": String(v.checked), dataset: { value: v.value } },
        el("span", { class: "listbox__mark", "aria-hidden": "true" }), el("span", { class: "menu__text" }, dot, dim === "channel" ? el("code", { text: v.label }) : el("span", { text: v.label })),
        v.count === null ? null : el("span", { class: "menu__meta", text: String(v.count) }));
      opt.addEventListener("click", () => toggle(v.value));
      popup.append(opt);
    }
    const target = focusValue !== null ? [...popup.children].find((n) => n.dataset.value === focusValue) : popup.firstElementChild;
    if (target) target.focus();
  };
  const toggle = (value) => {
    const list = S.view[dim];
    S.view[dim] = list.includes(value) ? list.filter((v) => v !== value) : [...list, value];
    onChange();
    fill(value);
  };
  const outside = (event) => {
    if (!popup.contains(event.target) && !anchor.contains(event.target)) close();
  };
  popup.addEventListener("keydown", (event) => {
    const opts = [...popup.querySelectorAll("[role='option']")];
    const at = opts.indexOf(document.activeElement);
    const go = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: opts.length - 1 };
    if (Object.hasOwn(go, event.key)) {
      event.preventDefault();
      opts[(go[event.key] + opts.length) % opts.length]?.focus();
    } else if (event.key === " " || event.key === "Enter") {
      event.preventDefault();
      if (at >= 0) toggle(opts[at].dataset.value);
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      close();
      anchor.focus();
    } else if (event.key === "Tab") close();
  });
  document.body.append(popup);
  popup.style.minWidth = `${Math.round(anchor.getBoundingClientRect().width)}px`;
  const stop = anchorPopup(popup, anchor, { gap: -1 });
  anchor.setAttribute("aria-expanded", "true");
  anchor.classList.add("is-joined-open");
  document.addEventListener("pointerdown", outside, true);
  fill();
  return close;
}

/** The filter row (30a.5): the search, the selectors State, Group and Channel, and the total. `onChange` runs after each change. */
export function createFilters(S, onChange, chip = null) {
  const root = el("div", { class: "afilters", dataset: { testid: "alerts-filters" } });
  const q = el("input", { class: "input", type: "search", placeholder: "Search title or uid", "aria-label": "Search the alerts by title or uid", value: S.view.q, dataset: { testid: "alerts-search" } });
  q.addEventListener("input", () => {
    // 100 bytes at most (30.21): the field keeps the longest prefix of whole characters.
    let text = q.value;
    while (new TextEncoder().encode(text).length > 100) text = [...text].slice(0, -1).join("");
    if (text !== q.value) q.value = text;
    S.view.q = text;
    onChange();
  });
  const selectors = {};
  let closeOpen = null;
  for (const dim of ["state", "group", "channel"]) {
    const sel = el("button", { type: "button", class: "selector afilters__sel", "aria-haspopup": "listbox", "aria-expanded": "false", "aria-label": FILTER_LABELS[dim], dataset: { testid: `filter-${dim}` } },
      icon(FILTER_ICONS[dim], 16), el("span", { class: "selector__text" }), icon("chevron-down", 16));
    sel.addEventListener("click", () => {
      if (closeOpen) {
        const was = closeOpen;
        closeOpen = null;
        was();
        if (sel.getAttribute("aria-expanded") === "false" && was.dim === dim) return;
      }
      const close = openListbox(sel, dim, S, () => {
        paint();
        onChange();
      });
      closeOpen = () => close();
      closeOpen.dim = dim;
    });
    selectors[dim] = sel;
  }
  const total = el("span", { class: "afilters__total afilters__total--end", role: "status", dataset: { testid: "alerts-total" } });
  root.append(el("div", { class: "afilters__bar" }, el("label", { class: "afilters__q" }, icon("search", 16), q), selectors.state, selectors.group, selectors.channel, chip, total));
  const paint = () => {
    const labels = S.groupLabels();
    for (const [dim, sel] of Object.entries(selectors)) {
      sel.querySelector(".selector__text").textContent = selectorText(dim, S.view, labels);
      sel.classList.toggle("is-set", S.view[dim].length > 0);
    }
    if (q.value !== S.view.q) q.value = S.view.q;
    total.textContent = totalText(S.list.items, S.view, S.session.mode);
  };
  paint();
  return { el: root, paint, close: () => closeOpen && closeOpen() };
}

/** The empty state of the filters (30a.5 rule 6). */
export function filterEmpty(S, onChange) {
  const labels = S.groupLabels();
  const hint = emptyHint(S.list.items, S.view, labels);
  const actions = [];
  if (hint.chip) {
    actions.push(button(`Remove ${hint.chip.text}`, { class: "btn btn--sm", on: { click: () => { Object.assign(S.view, withoutChip(S.view, hint.chip)); onChange(); } } }));
  }
  actions.push(button("Clear the filters", { class: "btn btn--sm", on: { click: () => { Object.assign(S.view, noFilters()); onChange(); } } }));
  return emptyState({ icon: "filter", title: hint.title, text: hint.hint, actions, inline: true, testid: "alerts-empty" });
}

// --- the alert cards (30a.7) -------------------------------------------------------------------------------------------------------------------

/** The spans of a values answer as regions of the engine and as the rows of a strip (30a.8). */
export function spansOf(answer) {
  const spans = answer && Array.isArray(answer.spans) ? answer.spans : [];
  return spans;
}

function regionsOf(spans, range) {
  return spans.filter((s) => s.kind === "silenced" || s.kind === "disabled" || s.kind === "no_run").map((s) => ({ kind: s.kind, from: Math.max(range.from, s.from_ms), to: Math.min(range.to, s.to_ms === null ? range.to : s.to_ms) })).filter((r) => r.to > r.from);
}

/** The spec of the chart of one alert from its values answer (30a.7 rule 9, 30a.8). */
export function alertSpec(S, item, answer, range) {
  const drawn = drawnSeries(answer);
  const byKey = new Map((answer.series || []).map((s) => [s.key, s]));
  const series = drawn.series.map((d) => ({ key: d.key, name: keyText(d.key), width: d.width, points: (byKey.get(d.key).points || []).map((p) => [p[0], p[1]]) }));
  const spans = spansOf(answer);
  return {
    title: item.title, key: `a-${item.uid}`, range, bucketMs: answer.bucket_ms, unit: item.unit, mode: "values", series, levels: item.steps || [],
    regions: regionsOf(spans, range), strips: [{ name: item.title, spans }], more: drawn.more,
  };
}

function chartWidth(node) {
  return Math.max(60, Math.min(1000, Math.round((node.clientWidth || 600) / 2)));
}

/**
 * The mark at the right end of the head of a card (30a.7 rule 13): always one icon of the same size, so Silence and Disable stay at one place.
 * A pencil that opens the workspace when the reader can edit the alert, else a lock with the reason.
 */
export function editMark(item) {
  if (!item.read_only && item.access && item.access.write) {
    const text = "Edit the alert";
    return el("a", { class: "amark amark--edit", href: `alerts#alert=${item.uid}`, "aria-label": text, "data-tooltip": text, "data-tooltip-align": "end", dataset: { testid: `alert-card-${item.uid}-edit` } }, icon("edit", 16));
  }
  const text = item.read_only ? `Read-only file ${item.folder}/${item.uid}.alert.json: change enabled in the file` : "Read only: needs alert.write";
  return el("span", { class: "amark", role: "img", tabIndex: 0, "aria-label": text, "data-tooltip": text, "data-tooltip-align": "end", dataset: { testid: `alert-card-${item.uid}-lock` } }, icon("lock", 16));
}

/** A cell of the line of a card: the muted label and the value, one line with an ellipsis, the full words in the tooltip of the cell. */
function cellNode({ k, v, tip }) {
  const attrs = { class: "acell", tabIndex: 0, "data-tooltip": tip };
  if (k === "next") attrs["data-tooltip-align"] = "end";
  else if (k !== "last" && k !== "interval") attrs["data-tooltip-align"] = "start";
  return el("span", attrs,
    el("span", { class: "acell__t" }, el("span", { class: "acell__k", text: `${k}:` }), ` ${v}`));
}

/** One alert card (30a.7). */
export function alertCard(S, item) {
  const key = stateOf(item);
  const href = `alerts#alert=${item.uid}`;
  const card = el("section", { class: "panel acard", dataset: { testid: `alert-card-${item.uid}`, state: key }, "aria-label": item.title });
  // The state line and the escalation line are not on the card: the tooltip of the badge has them (30a.7 rule 5).
  const line = lineOf(S, item);
  const esc = escalationLine(wordIncident(item), item.notify, S.now());
  const more = [line && line.text, esc && esc.text].filter(Boolean).join(" ");
  const name = el("div", { class: "acard__name" }, stateWords(item, { more, focus: true }), el("a", { class: "arow__link panel__title", href, title: `Open ${item.title}`, text: item.title }));
  const reload = () => S.reload();
  const acts = el("div", { class: "acard__acts" });
  acts.append(silenceButton(S, item, reload));
  acts.append(controlButton(S, item, reload, undefined, { dimmed: true }));
  acts.append(editMark(item));
  // One line of four cells, at the same place on each card, and the channels in a slot of one width at its right end.
  const facts = el("div", { class: "acard__facts" });
  for (const cell of cellsOf(S, item)) facts.append(cellNode(cell));
  facts.append(marksNode(S, item, wordIncident(item)));
  const head = el("div", { class: "acard__head" }, name, acts, facts);
  card.append(head);
  const body = el("div", { class: "acard__body" });
  card.append(body);
  if (!item.status) {
    body.append(unknownChart());
    return { el: card, destroy() {} };
  }
  const chart = createChart(S.set, {
    testid: `alert-card-${item.uid}-chart`,
    cls: "acard__plot",
    onOpen: () => S.go(`alert=${item.uid}`),
    load: async (signal) => {
      const range = S.range();
      const answer = await A.alertValues(item.uid, { from_ms: range.from, to_ms: range.to, max_points: chartWidth(body), max_series: 5 }, signal);
      const spec = alertSpec(S, item, answer, range);
      spec.onZoom = (from, to) => S.zoom(from, to);
      return spec;
    },
  });
  body.append(chart.el);
  return { el: card, destroy: () => chart.destroy(), chart };
}

// --- the group cards (30a.6) -------------------------------------------------------------------------------------------------------------------

/** The spec of the merged chart of a group (30a.6). */
function groupSpec(S, folder, items, full, range) {
  const byUid = Object.fromEntries(items.map((i) => [i.uid, i]));
  // The chart draws the alerts that the filters show (30a.5 rule 5): the answer holds each alert of the folder.
  const answer = { ...full, alerts: (full.alerts || []).filter((a) => Object.hasOwn(byUid, a.uid)) };
  const kind = groupChartKind(items);
  const made = groupSeries(answer, byUid, kind);
  const titles = (uids) => uids.map((u) => (byUid[u] ? byUid[u].title : u)).join(", ");
  const marks = { firing: [], error: [] };
  for (const kindName of ["firing", "error"]) {
    const spans = [];
    for (const a of answer.alerts || []) for (const s of a.spans || []) if (s.kind === kindName) spans.push({ uid: a.uid, from: Math.max(range.from, s.from_ms), to: Math.min(range.to, s.to_ms === null ? range.to : s.to_ms) });
    spans.sort((x, y) => x.from - y.from);
    // Overlapping spans make one annotation whose text names each alert.
    for (const s of spans) {
      const last = marks[kindName][marks[kindName].length - 1];
      if (last && s.from <= last.to) {
        last.to = Math.max(last.to, s.to);
        if (!last.uids.includes(s.uid)) last.uids.push(s.uid);
      } else marks[kindName].push({ from: s.from, to: s.to, uids: [s.uid] });
    }
    marks[kindName] = marks[kindName].map((m) => ({ from: m.from, to: m.to, text: titles(m.uids) }));
  }
  const series = kind === "ratio"
    ? made.series.map((s) => ({ key: s.uid, name: byUid[s.uid] ? byUid[s.uid].title : s.uid, width: 1, points: s.points }))
    : [{ key: "count", name: "Alerts that fire or are in error", width: 1, points: made.series[0].points }];
  return {
    title: folder.title, key: `g-${folder.id}`, range, bucketMs: answer.bucket_ms, unit: "none", mode: kind, series, levels: null, countMax: items.length, lines: true,
    regions: [], marks, strips: (answer.alerts || []).map((a, i) => ({ name: byUid[a.uid] ? byUid[a.uid].title : a.uid, spans: a.spans || [], color: kind === "ratio" ? seriesColor(i) : "transparent" })),
    more: answer.more || 0,
  };
}

/** The legend of a group (30a.6): a table with the columns Alert, State, In breach and Last run. */
function legendTable(S, folder, items, kind) {
  const table = el("div", { class: "gcard__legend", role: "table", "aria-label": `Alerts of the group ${folder.title}`, dataset: { testid: `alert-group-${folder.id}-legend` } });
  const inBreach = el("span", { role: "columnheader", tabIndex: 0, "data-tooltip": "Series in breach at the last run, of all series", text: "In breach" });
  table.append(el("div", { class: "gcard__legend-head", role: "row" }, el("span", { role: "columnheader" }, el("span", { class: "visually-hidden", text: "Key" })),
    el("span", { role: "columnheader", text: "Alert" }), el("span", { role: "columnheader", text: "State" }), inBreach, el("span", { role: "columnheader", text: "Last run" })));
  items.forEach((item, i) => {
    const key = stateOf(item);
    const s = item.status;
    const counted = (key === "ok" || key === "firing") && s && s.scheduled;
    const line = stateLine(item, S.now(), S.readAt);
    const row = el("div", { role: "row", dataset: { uid: item.uid }, ...(line ? { title: line.text } : {}) },
      el("span", { role: "cell" }, el("i", { style: { background: kind === "ratio" ? seriesColor(i) : "transparent" } })),
      el("span", { role: "cell", class: "gcard__nmc" }, el("a", { class: "nm", href: `alerts#alert=${item.uid}`, title: `Open ${item.title}`, text: item.title })),
      el("span", { role: "cell" }, stateWords(item)),
      el("span", { role: "cell", class: "lastf", text: counted ? `${s.series_in_breach}/${s.series_total}` : "-" }),
      el("span", { role: "cell", class: "lastr", text: counted && s.last_run ? `${age(S.now() - Date.parse(s.last_run.at))} ago` : "-" }));
    table.append(row);
  });
  return table;
}

/** The Silence of a group (30a.17 rule 3): one `folder` silence, on while a `folder` silence of the folder is active. */
function groupSilence(S, folder, items) {
  const active = new Map();
  for (const item of items) for (const s of (item.status && item.status.silenced) || []) if (s.folder === folder.id) active.set(s.id, s);
  const on = active.size > 0;
  const btn = button(on ? "Unsilence" : "Silence", { "aria-pressed": String(on), dataset: { act: "sil", testid: `alert-group-${folder.id}-silence` } }, on ? "bell" : "bell-off", { size: "sm" });
  tooltip(btn, on ? "Cancel the silence of the group" : `Silence the group for ${lengthText(S.quickMs)}. Options: open an alert.`);
  btn.addEventListener("click", async () => {
    if (btn.getAttribute("aria-busy") === "true") return;
    btn.setAttribute("aria-busy", "true");
    try {
      if (on) {
        for (const id of active.keys()) await A.cancelSilence(id);
        notify({ level: "info", text: `${active.size} silence${active.size === 1 ? "" : "s"} of ${folder.title} cancelled.` });
      } else {
        const start = S.now();
        const answer = await A.createSilence({ folder: folder.id, start_ms: start, end_ms: start + S.quickMs, note: "Silenced from the card" });
        notify({ level: "info", text: `${folder.title} silenced until ${utcText(answer.end_ms)} UTC.` });
      }
      S.reload();
    } catch (error) {
      if (!isAbort(error)) notify({ level: "error", text: actionError(error, { title: "group", what: "silence" }) });
    } finally {
      btn.removeAttribute("aria-busy");
    }
  });
  return btn;
}

/** Disable or Enable of a group (30a.6): one control request at a time for each alert that changes, with the message "". */
function groupControl(S, folder, items) {
  const can = items.filter((i) => !i.read_only && i.access && i.access.control && i.state !== "invalid");
  if (!can.length) return null;
  const disable = can.some((i) => i.enabled === true);
  const targets = can.filter((i) => i.enabled === disable);
  const label = disable ? "Disable" : "Enable";
  const btn = button(label, { dataset: { testid: `alert-group-${folder.id}-control` } }, disable ? "pause" : "play", { size: "sm" });
  tooltip(btn, label);
  btn.addEventListener("click", async () => {
    if (btn.getAttribute("aria-busy") === "true") return;
    btn.setAttribute("aria-busy", "true");
    const failed = [];
    for (const item of targets) {
      try {
        await sendControl(item, !disable);
      } catch (error) {
        failed.push(item.title);
      }
    }
    btn.removeAttribute("aria-busy");
    if (failed.length) notify({ level: "error", text: `${failed.length} alert${failed.length === 1 ? "" : "s"} of ${folder.title} ${failed.length === 1 ? "is" : "are"} not changed: ${failed.join(", ")}.` });
    else notify({ level: "info", text: `Each alert of the group is ${disable ? "disabled" : "enabled"}: one version for each alert.` });
    S.reload();
  });
  return btn;
}

/** The rename of a group in place (30a.6, 10.7): the title becomes an input with Save and Cancel. */
function renameInPlace(S, folder, top, onEnd) {
  const input = el("input", { class: "input gcard__rename", value: folder.title, "aria-label": `New name of the group ${folder.title}`, maxlength: 128 });
  const error = el("p", { class: "field-error", role: "alert", hidden: true });
  const save = button("Save", { class: "btn btn--primary btn--sm" });
  const cancel = button("Cancel", { class: "btn btn--sm" });
  const form = el("div", { class: "gcard__top" }, input, save, cancel, error);
  const end = () => {
    form.replaceWith(top);
    onEnd();
  };
  cancel.addEventListener("click", end);
  input.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.stopPropagation();
      end();
    } else if (event.key === "Enter") save.click();
  });
  save.addEventListener("click", async () => {
    const title = input.value.trim();
    const fail = (text) => {
      error.textContent = text;
      error.hidden = false;
      input.setAttribute("aria-invalid", "true");
      input.focus();
    };
    if (!title) return fail("Give a name.");
    if (title === folder.title) return end();
    if (S.groups().some((f) => f.id !== folder.id && f.title === title)) return fail("A group has this name.");
    try {
      await A.renameGroup(folder.id, title);
      notify({ level: "info", text: `The group ${folder.title} is now ${title}.` });
      S.reload();
    } catch (err) {
      if (err && (err.status === 409 || err.code === "already_exists")) return fail("A group has this name.");
      fail(actionError(err, { what: "rename" }));
    }
  });
  top.replaceWith(form);
  input.focus();
  input.select();
}

/** One group card with the grid of its alert cards (30a.6). `open` is the state of the group at its first draw. */
export function groupCard(S, folder, allItems, open) {
  const section = el("section", { class: "alerts-section agroup", dataset: { testid: `alert-group-${folder.id}`, folder: folder.id } });
  const card = el("div", { class: "panel gcard" });
  const grid = el("div", { class: "agrid", id: uniqueId("grid") });
  section.append(card, grid);
  let isOpen = open;
  let cards = [];
  let chart = null;
  let shownKey = "";
  const shown = () => allItems.filter((i) => matches(i, S.view));
  const paintCards = () => {
    for (const c of cards) c.destroy();
    cards = [];
    clear(grid);
    grid.hidden = !isOpen;
    if (!isOpen) return;
    for (const item of shown()) {
      const c = alertCard(S, item);
      cards.push(c);
      grid.append(c.el);
    }
  };
  const paint = () => {
    const items = shown();
    section.hidden = items.length === 0;
    clear(card);
    const toggle = el("button", { type: "button", class: "gcard__toggle", "aria-expanded": String(isOpen), "aria-controls": grid.id, dataset: { testid: `alert-group-${folder.id}-toggle` } },
      icon(isOpen ? "chevron-down" : "chevron-right", 16), el("h2", { class: "gcard__name panel__title", text: folder.title }));
    toggle.addEventListener("click", () => {
      isOpen = !isOpen;
      toggle.setAttribute("aria-expanded", String(isOpen));
      toggle.replaceChild(icon(isOpen ? "chevron-down" : "chevron-right", 16), toggle.firstChild);
      S.openGroups[folder.id] = isOpen;
      paintCards();
    });
    const counts = groupCounts(items);
    const countBox = el("span", { class: "gcard__counts" });
    for (const c of counts) {
      const b = badge(c.text, c.key === "firing" ? "error" : c.key === "error" ? "info" : null);
      if (c.key === "unknown") b.classList.add("badge--unknown");
      if (c.tip) {
        b.tabIndex = 0;
        b.setAttribute("data-tooltip", c.tip);
      }
      countBox.append(b);
    }
    if (!counts.length) countBox.append(el("span", { class: "gcard__ok", role: "img", tabIndex: 0, "aria-label": "All alerts OK", "data-tooltip": "All alerts OK" }, el("span", { class: "fdot", style: { background: "var(--success)" } })));
    if (folder.read_only) countBox.append(el("span", { class: "badge ro-badge", tabIndex: 0, "data-tooltip": `Files of the store ${folder.store}: Hune never writes them.` }, icon("lock", 12), el("span", { text: "Read-only files" })));
    const acts = el("span", { class: "gcard__acts" });
    if (folder.access && folder.access.write && !folder.read_only) acts.append(el("a", { class: "btn btn--sm", href: `alerts#new=${folder.id}`, dataset: { testid: `alert-group-${folder.id}-add` } }, icon("plus", 16), el("span", { class: "btn__label", text: "Add alert" })));
    const top = el("div", { class: "gcard__top" }, toggle, countBox, acts);
    if (folder.access && folder.access.rename && !folder.read_only) {
      const rename = button(`Rename the group ${folder.title}`, { class: "btn btn--ghost btn--icon btn--sm" }, "edit", { iconOnly: true });
      rename.addEventListener("click", () => renameInPlace(S, folder, top, () => rename.focus()));
      acts.append(rename);
    }
    const ctls = el("div", { class: "gcard__ctls" });
    if (folder.access && folder.access.silence && items.some((i) => i.status)) ctls.append(groupSilence(S, folder, items));
    if (!folder.read_only) {
      const ctl = groupControl(S, folder, items);
      if (ctl) ctls.append(ctl);
    }
    const union = { uid: folder.id, unknown_channels: [...new Set(items.flatMap((i) => i.unknown_channels || []))], notify: [{ after: "0m", channels: [...new Set(items.flatMap((i) => (i.notify || []).flatMap((s) => s.channels || [])))] }] };
    const chans = marksNode(S, union, null, folder.title);
    for (const m of chans.children) {
      const name = m.dataset.channel;
      const tip = union.unknown_channels.includes(name) ? `${name}: not in hune.hcl` : Object.hasOwn(S.known, name) ? name : `${name}: you have no channel.notify on it`;
      m.setAttribute("data-tooltip", tip);
      m.setAttribute("aria-label", tip);
    }
    ctls.append(chans);
    const kind = groupChartKind(items);
    const mode = el("span", { class: "gcard__mode muted-note", tabIndex: 0, text: kind === "ratio" ? "Chart: relative to limit" : "Chart: Firing or Error count",
      "data-tooltip": kind === "ratio" ? "Each line: the worst series of an alert divided by the value of its lowest level. 1× is the first level of each alert." : "The number of alerts of the group that fire or are in error." });
    ctls.append(mode);
    const text = el("div", { class: "gcard__text" }, top, el("div", { class: "gcard__cols" }, ctls, legendTable(S, folder, items, kind)));
    const plot = el("div", { class: "gcard__plot" });
    card.append(text, plot);
    const setKey = items.map((i) => i.uid).join(",");
    if (!S.list.alerting || S.list.alerting.reason !== "state_unavailable") {
      const moreNode = el("p", { class: "acard__more", hidden: true, tabIndex: 0 });
      if (!chart || setKey !== shownKey) {
        if (chart) chart.destroy();
        chart = createChart(S.set, {
          testid: `alert-group-${folder.id}-chart`,
          load: async (signal) => {
            const range = S.range();
            const answer = await A.folderValues({ folder: folder.id, from_ms: range.from, to_ms: range.to, max_points: Math.min(1000, chartWidth(plot)) }, signal);
            const spec = groupSpec(S, folder, shown(), answer, range);
            moreNode.hidden = !(spec.more > 0);
            if (spec.more > 0) {
              moreNode.textContent = `+${spec.more} alerts`;
              moreNode.setAttribute("data-tooltip", `Not drawn: ${spec.more} more alerts of the group`);
            }
            spec.onZoom = (from, to) => S.zoom(from, to);
            return spec;
          },
        });
        shownKey = setKey;
      }
      plot.append(chart.el, moreNode);
    } else plot.append(unknownChart());
  };
  paint();
  paintCards();
  return {
    el: section,
    folder,
    open: (on = true) => {
      if (isOpen === on) return;
      isOpen = on;
      paint();
      paintCards();
    },
    // A change of a filter shows or hides the cards in place. Only a group whose set of alerts changes draws its chart again (30a.5 rule 5).
    filter() {
      const setKey = shown().map((i) => i.uid).join(",");
      if (setKey !== shownKey || section.hidden !== (setKey === "")) paint();
      for (const c of cards) c.el.hidden = !matches(S.byUid.get(c.el.dataset.testid.slice("alert-card-".length)), S.view);
      if (isOpen && cards.length === 0) paintCards();
    },
    destroy() {
      for (const c of cards) c.destroy();
      if (chart) chart.destroy();
    },
  };
}

/** The list view (30a.4 to 30a.7): the filters, the band and the groups. */
export function createListView(S) {
  const root = el("div", { class: "alerts-stack", dataset: { testid: "alerts-list" } });
  const name = el("h1", { class: "page-name", text: "Alerts" });
  let groups = [];
  let empty = null;
  const band = createBand(S);
  const changed = () => {
    S.writeUrl();
    filters.paint();
    for (const g of groups) g.filter();
    paintEmpty();
  };
  const filters = createFilters(S, changed, band.chip);
  const groupsBox = el("div", { class: "alerts-groups" });
  const viewer = el("p", { class: "callout viewer-note", hidden: true }, icon("eye", 16), el("span", { class: "callout__text", text: "View only. Ask for alert.write or alert.control." }));
  root.append(name, viewer, filters.el, band.el, groupsBox);
  const paintEmpty = () => {
    if (empty) empty.remove();
    empty = null;
    const items = S.list.items;
    if (!items.length) empty = emptyState({ icon: "bell", title: totalText(items, noFilters(), S.session.mode), inline: true, testid: "alerts-empty" });
    else if (!items.some((i) => matches(i, S.view))) empty = filterEmpty(S, () => changed());
    if (empty) groupsBox.before(empty);
  };
  const paint = () => {
    for (const g of groups) g.destroy();
    groups = [];
    clear(groupsBox);
    const readOnlyView = S.list.items.length > 0 && S.list.items.every((i) => !i.access || (!i.access.write && !i.access.control)) && !S.groups().some((f) => f.access && f.access.write);
    viewer.hidden = !readOnlyView || S.list.items.every((i) => i.read_only);
    filters.paint();
    band.paint();
    for (const folder of S.groups()) {
      const items = S.list.items.filter((i) => i.folder === folder.id);
      if (!items.length) continue;
      const open = Object.hasOwn(S.openGroups, folder.id) ? S.openGroups[folder.id] : S.view.open === "all" || S.view.open === folder.id;
      const g = groupCard(S, folder, items, open);
      groups.push(g);
      groupsBox.append(g.el);
    }
    paintEmpty();
  };
  paint();
  return {
    el: root,
    paint,
    refresh() {
      band.reset();
      paint();
    },
    // The way back opens the group of the alert and scrolls it into view (30a.3).
    reveal(folderId) {
      const g = groups.find((x) => x.folder.id === folderId);
      if (!g) return;
      S.openGroups[folderId] = true;
      g.open(true);
      g.el.scrollIntoView({ block: "start" });
    },
    closeMenus: () => filters.close(),
    destroy() {
      filters.close();
      for (const g of groups) g.destroy();
    },
  };
}

