// The tab History of the workspace (30a.16): the card "Incidents" with the messages of an incident, and the card "Alert events" with its
// segmented filter. The events come from the versions (30.8), the incidents with their transitions and their messages (30.15), the silences
// (30.16) and `status.last_run` (30.4). The state keeps no other change of state as an event (25.15 rule 1).

import { badge, button, clear, el, emptyState, icon, notify } from "../ui.js";
import * as A from "./api.js";
import { stateWords } from "./cards.js";
import { age, keptPeriod, keyText, utcText } from "./model.js";

const INCIDENT_ROWS = 12;
const EVENT_ROWS = 40;
const MAX_DETAIL_READS = 2;
const VERSION_WORDS = { create: "Created", save: "Saved", restore: "Restored", move: "Moved", enable: "Enabled", disable: "Disabled", delete: "Deleted" };
const FILTERS = [["all", "All"], ["incidents", "Incidents"], ["silences", "Silences"], ["saves", "Saves"], ["states", "States"]];
const OPTION_WORDS = { error: "Show Error", firing: "Fire", ok: "Count as OK", keep_state: "Keep the last state" };

/** Runs the functions `jobs` with at most `n` in flight (30a.16: at most 2 reads of a detail at a time). */
async function limited(jobs, n) {
  const out = new Array(jobs.length);
  let next = 0;
  const worker = async () => {
    while (next < jobs.length) {
      const i = next++;
      try {
        out[i] = await jobs[i]();
      } catch (error) {
        out[i] = null;
      }
    }
  };
  await Promise.all(Array.from({ length: Math.min(n, jobs.length) }, worker));
  return out;
}

/** The details of a save event (30a.16): the channels added and removed, the steps, the levels of the Threshold and the changed members. */
function saveDetails(before, after) {
  if (!before || !after) return [];
  const lines = [];
  // An item is the name of a fixed channel, or a destination of a bot (22.2): the destination counts as `<bot> → <label or id>`.
  const name = (c) => (typeof c === "string" ? c : c && typeof c === "object" && typeof c.channel === "string" ? `${c.channel} → ${c.label || c.to}` : "");
  const chans = (doc) => new Set((doc.notify || []).flatMap((s) => (s.channels || []).map(name)).filter((n) => n !== ""));
  const a = chans(before);
  const b = chans(after);
  const added = [...b].filter((c) => !a.has(c));
  const removed = [...a].filter((c) => !b.has(c));
  if (added.length || removed.length) lines.push(`Channels: ${[added.length ? `+ ${added.join(", ")}` : "", removed.length ? `- ${removed.join(", ")}` : ""].filter(Boolean).join(", ")}`);
  const steps = (doc) => (doc.notify || []).length;
  if (steps(before) !== steps(after)) lines.push(`Escalation: ${steps(before)} → ${steps(after)} steps`);
  const thr = (doc) => (doc.expressions || []).find((e) => e && e.ref === doc.condition);
  const levels = (t) => (t && Array.isArray(t.steps) ? t.steps.map((s) => `${s.severity} ${s.is} ${(s.values || []).join(" and ")}`).join(", ") : "-");
  const t0 = thr(before);
  const t1 = thr(after);
  if (levels(t0) !== levels(t1)) lines.push(`Threshold ${(t1 || t0 || {}).ref || "?"}: ${levels(t0)} → ${levels(t1)}`);
  for (const m of ["every", "fire_after", "keep_firing_for", "if_no_data", "if_error"]) {
    if (before[m] !== after[m]) lines.push(`${m}: ${before[m] === null ? "None" : before[m]} → ${after[m] === null ? "None" : after[m]}`);
  }
  return lines;
}

/** The tab History of the alert `uid`. `item()` gives the list item, `alert()` the answer of `GET /api/alerts/{uid}`. */
export function createHistory(S, { uid, item }) {
  const root = el("div", { class: "ws-hist", dataset: { testid: "alert-history" } });
  let data = null;
  let selected = null;
  let filter = "all";
  let shownIncidents = INCIDENT_ROWS;
  let shownEvents = EVENT_ROWS;
  let askCancel = null;
  let token = 0;
  let destroyed = false;
  const it = () => item();
  const incKept = keptPeriod(S.session.alerting.incident_retention_ms);
  const evKept = keptPeriod(S.session.alerting.transition_retention_ms);

  async function load() {
    const mine = ++token;
    const access = it() && it().access;
    const readVersions = access && access.history === true && !it().read_only;
    const [incidents, versions, silences] = await Promise.all([
      A.incidents({ uid, limit: 100 }),
      readVersions ? A.alertVersions(uid, { limit: 50 }).catch(() => ({ items: [] })) : Promise.resolve({ items: [] }),
      A.silences({ uid, limit: 100 }),
    ]);
    const list = incidents.items || [];
    const details = await limited(list.slice(0, INCIDENT_ROWS).map((inc) => () => A.incident(inc.id)), MAX_DETAIL_READS);
    const detailById = new Map();
    details.forEach((d) => d && detailById.set(d.id, d));
    // The documents of the save events and of the version before each (30a.16), 2 reads at a time.
    const saves = (versions.items || []).filter((v) => v.kind === "save" || v.kind === "restore");
    const wanted = [...new Set(saves.flatMap((v) => [v.version, v.version - 1]).filter((n) => n >= 1))];
    const docs = await limited(wanted.map((n) => () => A.alertVersion(uid, n)), MAX_DETAIL_READS);
    const docByVersion = new Map();
    docs.forEach((d, i) => d && docByVersion.set(wanted[i], d.document));
    if (mine !== token || destroyed) return;
    data = { incidents: list, detailById, versions: versions.items || [], silences: silences.items || [], docByVersion, readVersions };
    paint();
  }

  // --- the events (30a.16) -----------------------------------------------------------------------------------------------------------------

  function events() {
    const out = [];
    const add = (at, kind, glyph, tone, title, extra = {}) => out.push({ at, kind, glyph, tone, title, code: null, text: "", details: [], by: null, silence: null, incident: null, ...extra });
    for (const v of data.versions) {
      const at = Date.parse(v.saved_at);
      const kind = v.kind === "enable" || v.kind === "disable" ? "states" : "saves";
      const details = v.kind === "save" || v.kind === "restore" ? saveDetails(data.docByVersion.get(v.version - 1), data.docByVersion.get(v.version)) : [];
      add(at, kind, kind === "states" ? (v.kind === "enable" ? "play" : "pause") : "save", "info", `${VERSION_WORDS[v.kind] || v.kind} · version ${v.version}`, { text: v.message || "", details, by: v.saved_by });
    }
    for (const inc of data.incidents) {
      const word = inc.kind === "error" ? "Error" : "Firing";
      const detail = data.detailById.get(inc.id);
      const what = inc.kind === "error" ? inc.reason || "" : (inc.members || []).map(keyText).join(", ");
      add(Date.parse(inc.opened_at), "incidents", "warning", "bad", `${word} incident opened`, { text: what, incident: inc.id });
      if (detail) {
        for (const tr of detail.transitions || []) {
          if (tr.kind === "level_rise") add(Date.parse(tr.at), "incidents", "arrow-up", "bad", `Raised to ${tr.level}`, { incident: inc.id });
          else if (tr.kind === "level_fall") add(Date.parse(tr.at), "incidents", "arrow-down", "info", `Lowered to ${tr.level}`, { incident: inc.id });
        }
        const seen = new Set();
        for (const m of detail.messages || []) {
          const key = `${m.kind}:${m.step}:${m.created_at}`;
          if (seen.has(key) || (m.kind !== "opened" && m.kind !== "repeat")) continue;
          seen.add(key);
          const chans = (detail.messages || []).filter((x) => x.kind === m.kind && x.step === m.step && x.created_at === m.created_at).map((x) => x.channel);
          add(Date.parse(m.created_at), "incidents", "send", "info", m.kind === "repeat" ? "Repeat sent" : `Step ${m.step} sent`, { text: chans.join(", "), incident: inc.id });
        }
      }
      if (!inc.open && inc.closed_at) {
        const closed = Date.parse(inc.closed_at);
        const rec = detail ? (detail.messages || []).filter((m) => m.kind === "recovered").map((m) => m.channel) : [];
        add(closed, "incidents", "success", "ok", `${word} incident closed`, { text: `after ${age(closed - Date.parse(inc.opened_at))}${rec.length ? `; RECOVERED sent to ${rec.join(", ")}` : ""}`, incident: inc.id });
      }
    }
    for (const s of data.silences) {
      const scope = s.folder ? `the group ${S.folderTitle(s.folder)}` : s.series !== null && s.series !== undefined ? `series ${keyText(s.series)}` : "each series";
      add(s.start_ms, "silences", "bell-off", "info", "Silence started", { text: `${scope} · until ${utcText(s.end_ms, "mdhm")} UTC`, by: s.created_by, silence: s, code: null, details: s.note ? [s.note] : [] });
      if (s.cancelled_at) add(Date.parse(s.cancelled_at), "silences", "bell", "info", "Silence cancelled", { by: s.cancelled_by });
      else if (s.state === "ended") add(s.end_ms, "silences", "bell", "info", "Silence ended");
    }
    const st = it() && it().status;
    const run = st && st.last_run;
    if (run && run.failing_since) {
      const option = run.class === "no_data" ? it().if_no_data : it().if_error;
      add(Date.parse(run.failing_since), "states", "error", "bad", "Runs fail", { code: run.code, text: `${run.ref ? `query ${run.ref}; ` : ""}if the run fails: ${OPTION_WORDS[option] || option}` });
    }
    return out.sort((a, b) => b.at - a.at);
  }

  function eventRow(ev) {
    const row = el("li", { class: `ev ev--${ev.tone}${selected && ev.incident === selected ? " is-hl" : ""}` },
      el("span", { class: "ev__t", text: utcText(ev.at, "mdhm") }),
      el("span", { class: "ev__i", "aria-hidden": "true" }, icon(ev.glyph, 14)),
      el("span", { class: "ev__b" }, el("b", { text: ev.title }), ev.code ? el("code", { class: "bdiag__code", text: ` ${ev.code}` }) : null, ev.text ? el("span", { class: "ev__x", text: ` ${ev.text}` }) : null,
        ...ev.details.map((d) => el("span", { class: "ev__d", text: d }))),
      el("span", { class: "ev__by", text: ev.by || "" }));
    const acts = el("span", { class: "ev__act" });
    const s = ev.silence;
    if (s && s.state === "active" && !s.cancelled_at && it() && it().access && it().access.silence) {
      if (askCancel === s.id) {
        acts.append(el("span", { class: "ev__ask", text: "Cancel this silence?" }),
          button("Cancel the silence", { class: "btn btn--danger btn--sm", on: { click: () => cancelSilence(s.id) } }),
          button("Keep", { class: "btn btn--sm", on: { click: () => { askCancel = null; paint(); } } }));
      } else acts.append(badge("Active", "info"), button("Cancel", { class: "btn btn--sm", on: { click: () => { askCancel = s.id; paint(); } } }));
    }
    row.append(acts);
    return row;
  }

  async function cancelSilence(id) {
    try {
      await A.cancelSilence(id);
      notify({ level: "info", text: "The silence is cancelled." });
      askCancel = null;
      S.reload();
      load();
    } catch (error) {
      notify({ level: "error", text: `The request failed: ${(error && error.code) || "network_error"}.` });
    }
  }

  // --- the incidents and the messages (30a.16) ---------------------------------------------------------------------------------------------

  function incidentsCard() {
    const card = el("section", { class: "panel ws-card" });
    card.append(el("header", { class: "panel__head" }, el("h3", { class: "panel__title", text: "Incidents" }), el("span", { class: "card__head-note", text: `Last ${incKept}` })));
    const body = el("div", { class: "card__body--stack ws-card__body" });
    card.append(body);
    if (!data.incidents.length) {
      body.append(el("p", { class: "muted-note", text: `No incident in the last ${incKept}.` }));
      return card;
    }
    const table = el("table", { class: "table ws-table" });
    table.append(el("thead", {}, el("tr", {}, ...["Incident", "Kind", "Series or reason", "Opened (UTC)", "Duration"].map((t) => el("th", { scope: "col", text: t })))));
    const tbody = el("tbody");
    for (const inc of data.incidents.slice(0, shownIncidents)) {
      const fake = { status: { state: inc.kind, level: inc.level } };
      const keys = (inc.members || []).map(keyText);
      const rest = (inc.members_total || 0) - keys.length;
      const what = inc.kind === "error" ? inc.reason || "" : `${keys.join(", ")}${rest > 0 ? ` and ${rest} more` : ""}`;
      const opened = Date.parse(inc.opened_at);
      const end = inc.closed_at ? Date.parse(inc.closed_at) : S.now();
      const tr = el("tr", { class: `inc-tr${selected === inc.id ? " is-on" : ""}`, tabIndex: 0, "aria-selected": String(selected === inc.id), dataset: { incident: inc.id } },
        el("td", { text: inc.open ? "Open" : "Closed" }), el("td", {}, stateWords(fake)), el("td", { text: what }), el("td", { text: utcText(opened, "mdhm") }),
        el("td", { text: inc.open ? `${age(end - opened)}, open` : age(end - opened) }));
      const pick = () => {
        selected = inc.id;
        paint();
        root.querySelector(`tr[data-incident="${inc.id}"]`)?.focus();
      };
      tr.addEventListener("click", pick);
      tr.addEventListener("keydown", (event) => {
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          pick();
        }
      });
      tbody.append(tr);
    }
    table.append(tbody);
    body.append(el("div", { class: "tbl-x" }, table));
    if (data.incidents.length > shownIncidents) {
      const n = Math.min(INCIDENT_ROWS, data.incidents.length - shownIncidents);
      body.append(button(`Show ${n} more`, { class: "btn btn--ghost btn--sm ws-more", on: { click: () => { shownIncidents += INCIDENT_ROWS; paint(); } } }));
    }
    const focus = selected || (data.incidents.find((i) => i.open) || {}).id;
    const detail = focus ? data.detailById.get(focus) : null;
    if (detail) body.append(messages(detail, Boolean(selected)));
    return card;
  }

  function messages(detail, isSelected) {
    const box = el("div", { class: "bmsg", "aria-live": "polite" }, el("p", { class: "res-sub", text: isSelected ? "The messages of the selected incident" : "The messages of the open incident" }));
    const blocks = [];
    for (const m of detail.messages || []) {
      const key = m.kind === "opened" ? `opened:${m.step}` : `${m.kind}:${m.created_at}`;
      let b = blocks.find((x) => x.key === key);
      if (!b) {
        b = { key, m, rows: [] };
        blocks.push(b);
      }
      b.rows.push(m);
    }
    for (const b of blocks) {
      const head = b.m.kind === "opened" ? `Step ${b.m.step}` : b.m.kind === "raised" ? `Raised to ${b.m.level}` : b.m.kind === "repeat" ? "Repeat" : "Recovered";
      const chans = el("span", { class: "chips-ch" });
      for (const r of b.rows) {
        const failed = r.delivery && r.delivery.result === "failed";
        chans.append(el("span", { class: `chip-ch${failed ? " chip-ch--bad" : ""}`, tabIndex: failed ? 0 : null, "data-tooltip": failed ? r.delivery.detail : null },
          failed ? icon("warning", 12) : null, el("code", { text: r.channel })));
      }
      const block = el("div", { class: "bmsg__i" }, el("p", { class: "bmsg__h" }, el("b", { text: head }), ` ${utcText(Date.parse(b.m.created_at))} `, b.rows.length ? chans : "no channel"));
      if (b.m.text) block.append(el("pre", { class: "bmsg__t", text: b.m.text }));
      box.append(block);
    }
    const next = detail.next_step;
    if (next) {
      const at = utcText(Date.parse(next.due_at));
      box.append(el("p", { class: "muted-note", text: next.stopped_by_silence ? `Step ${next.step} to ${next.channels.join(", ")} at ${at}: a silence stops it.` : `Step ${next.step} goes to ${next.channels.join(", ")} at ${at}.` }));
    }
    return box;
  }

  function eventsCard() {
    const card = el("section", { class: "panel ws-card" });
    card.append(el("header", { class: "panel__head" }, el("h3", { class: "panel__title", text: "Alert events" }), el("span", { class: "card__head-note", text: `Last ${evKept}` })));
    const body = el("div", { class: "card__body--stack ws-card__body" });
    card.append(body);
    const all = events();
    const counts = Object.fromEntries(FILTERS.map(([k]) => [k, k === "all" ? all.length : all.filter((e) => e.kind === k).length]));
    const seg = el("div", { class: "seg ev-chips", role: "group", "aria-label": "Kinds of event" });
    for (const [k, label] of FILTERS) {
      seg.append(el("button", { type: "button", class: "seg__item", "aria-pressed": String(filter === k), on: { click: () => { filter = k; shownEvents = EVENT_ROWS; paint(); } } },
        label, " ", el("span", { class: "ev-chips__n", text: String(counts[k]) })));
    }
    body.append(seg);
    const list = all.filter((e) => filter === "all" || e.kind === filter);
    if (!list.length) {
      body.append(el("p", { class: "muted-note", text: `No event of this kind in the last ${evKept}.` }));
      return card;
    }
    const ul = el("ul", { class: "ev-list" });
    for (const ev of list.slice(0, shownEvents)) ul.append(eventRow(ev));
    body.append(ul);
    if (list.length > shownEvents) {
      const n = Math.min(EVENT_ROWS, list.length - shownEvents);
      body.append(button(`Show ${n} more`, { class: "btn btn--ghost btn--sm ws-more", on: { click: () => { shownEvents += EVENT_ROWS; paint(); } } }));
    }
    return card;
  }

  function paint() {
    if (destroyed) return;
    clear(root);
    if (!data) {
      root.append(el("p", { class: "muted-note", text: "Loading…" }));
      return;
    }
    root.append(incidentsCard(), eventsCard());
  }

  function unknown(error) {
    if (destroyed || (error && error.code === "aborted")) return;
    clear(root);
    const text = error && error.code === "alerting_unavailable" ? "Unknown: the incidents and events are in the alert state database, which does not answer." : `The request failed: ${(error && error.code) || "network_error"}.`;
    root.append(emptyState({ icon: "plug-off", title: text, inline: true }));
  }

  paint();
  load().catch(unknown);
  return {
    el: root,
    refresh: () => load().catch(unknown),
    destroy() {
      destroyed = true;
      token += 1;
    },
  };
}
