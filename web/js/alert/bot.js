// The page of a bot (30a.18): `#channel=<name>` for a channel with `role` = `bot`. It has the title row, the state line and the cards "Used by", "Delivery"
// and "Test". The bot names no destination (D189), so the page has no card "Destination" and no selector. The test chooses a destination now, in an inline
// picker, and saves nothing. The module loads with import() from channels.js, so the picker stays out of the static closure of the alert page (30a.20).
//
// The page reads the list of the targets one time when it opens, and again at "Reload the list" and "Retry" only. The state line and the picker share one
// target source, so a refresh of the page never reads the route (30.21 gives a minimum time between two reads).

import { badge, button, clear, el, icon, uniqueId } from "../ui.js";
import * as A from "./api.js";
import { createDelivery } from "./channels.js";
import { age, channelType } from "./model.js";
import { answerCounts, createPicker, createTargetSource, emptyState, readError, retrySeconds, SERVICE_WORD, stateText } from "./picker.js";

const plural = (n, one, many) => (n === 1 ? one : many);
/** The separator of the parts of a label, as the server writes it (30.17). */
const PATH_SEPARATOR = " › ";
/** The minimum time between two tests of one channel, in seconds (26.2, `TEST_MIN_SPACING`). */
const TEST_SPACING_S = 10;

/** The text that tells why the picker is not available (30a.18). */
export const NEEDS_WRITE = "Choosing a destination needs alert.channel.write";

const stateDown = (S) => Boolean(S.channels.alerting && S.channels.alerting.reason === "state_unavailable");

/**
 * The state line of a bot (30a.18): `{ badge, tone, text }`. `badge` is `Ready`, `Not set`, `Error` or `Unknown`. `channel` is the item of the list of channels.
 * `read` is the state of the target source, or null when the person cannot write (`writable` = `false`): the text then comes from `last_send` only.
 * `stateDown` is true when the state database does not answer.
 */
export function botState(channel, read, down) {
  if (down) return { badge: "Unknown", tone: null, text: "The alert state database does not answer." };
  const type = channel.type;
  const word = SERVICE_WORD[type] || "The service";
  if (channel.writable !== true || !read) {
    const ls = channel.last_send;
    if (!ls) return { badge: "Unknown", tone: null, text: "No send in the kept rows: the bot is not checked yet." };
    return ls.result === "sent" ? { badge: "Ready", tone: "ok", text: "The last send was delivered." } : { badge: "Error", tone: "error", text: `The last send failed: ${ls.detail}.` };
  }
  if (read.status === "error") {
    const e = readError(read.error, type);
    const code = read.error && read.error.code;
    if (code === "server_busy" || code === "alerting_unavailable") return { badge: "Unknown", tone: null, text: stateText(e) };
    if (e.updates) return { badge: "Not set", tone: "warn", text: stateText(e) };
    return { badge: "Error", tone: "error", text: stateText(e) };
  }
  if (!read.answer) return { badge: "Unknown", tone: null, text: `Reading the list from ${word}…` };
  const empty = emptyState(read.answer);
  if (empty) return { badge: "Not set", tone: "warn", text: stateText(empty) };
  const n = answerCounts(read.answer);
  if (type === "telegram") {
    const name = read.answer.bot && read.answer.bot.name ? `@${read.answer.bot.name}` : "a bot";
    return { badge: "Ready", tone: "ok", text: `The bot is ${name}. It can post in ${n.usable} of the ${n.total} chats that it saw in 24 hours.` };
  }
  return { badge: "Ready", tone: "ok", text: `The bot is in ${n.servers} ${plural(n.servers, "server", "servers")}. ${n.usable} of ${n.total} ${plural(n.total, "channel", "channels")} can take a message.` };
}

/**
 * The destinations in use of a bot, from the member `used_by` of 30.17: `[{ to, label, alerts: [{ uid, title }] }]` in the order of the answer. An alert that
 * has two items for one destination counts one time. A text item has `to` = `null`. A Telegram label has the label of the bot first: `botLabel` removes it.
 */
export function usedPaths(usedBy, botLabel = null) {
  const out = [];
  const byKey = new Map();
  for (const item of Array.isArray(usedBy) ? usedBy : []) {
    const key = item.to === null || item.to === undefined ? "" : String(item.to);
    let row = byKey.get(key);
    if (!row) {
      row = { to: item.to ?? null, label: item.label ?? null, alerts: [] };
      byKey.set(key, row);
      out.push(row);
    }
    if (!row.alerts.some((a) => a.uid === item.uid)) row.alerts.push({ uid: item.uid, title: item.title });
  }
  for (const row of out) row.parts = pathParts(row.label, botLabel);
  return out;
}

/** The parts of a label for the path of a row: the label split at its separator. The label of the bot at the start of a Telegram label goes away. */
export function pathParts(label, botLabel = null) {
  if (typeof label !== "string" || label === "") return [];
  const prefix = botLabel ? `${botLabel}${PATH_SEPARATOR}` : null;
  const text = prefix && label.startsWith(prefix) && label.length > prefix.length ? label.slice(prefix.length) : label;
  return botLabel && text !== label ? [text] : text.split(PATH_SEPARATOR);
}

/** The text of the result of a test (30a.18): `{ tone, text, wait }`. `error` is the ApiError, or null for a success. */
export function testResult({ error = null, answer = null, label = "", now = 0 } = {}) {
  if (!error) {
    const at = Date.parse(answer && answer.at);
    return { tone: "ok", text: `Delivered to ${label}, ${age(Math.max(0, now - (Number.isFinite(at) ? at : now)))} ago`, wait: null };
  }
  const extra = error.extra || {};
  if (error.code === "server_busy") {
    const wait = retrySeconds(error);
    return { tone: "warn", text: `Wait ${wait} s before another test`, wait };
  }
  if (error.code === "channel_failed") {
    const head = Number.isFinite(extra.status) ? `status ${extra.status}, class ${extra.reason || "unknown"}` : `class ${extra.reason || "unknown"}`;
    const code = extra.remote_code !== null && extra.remote_code !== undefined ? `, code ${extra.remote_code}` : "";
    return { tone: "error", text: `Test failed: ${head}${code}.`, wait: null };
  }
  if (error.code === "forbidden") return { tone: "error", text: "Test failed: you have no right to test this bot.", wait: null };
  if (error.code === "not_found") return { tone: "error", text: "Test failed: the bot is not in the configuration file.", wait: null };
  return { tone: "error", text: `The request failed: ${error.code || "network_error"}.`, wait: null };
}

/** The path of a label as nodes: the parts with a separator mark, the last part in bold. */
function pathNodes(parts) {
  const nodes = [];
  parts.forEach((part, i) => {
    if (i > 0) nodes.push(el("span", { class: "upath__c", "aria-hidden": "true" }));
    nodes.push(i === parts.length - 1 ? el("b", { text: part }) : el("span", { text: part }));
  });
  return nodes;
}

/** The page of a bot. The result has `el`, `refresh()` and `destroy()`, as the other views of page.js. */
export function createBotPage(S, name) {
  const root = el("div", { class: "alerts-stack ch", dataset: { testid: "channel-page" } });
  const delivery = createDelivery(S, name, { onChange: () => paintBody() });
  const channel = () => (S.channels.items || []).find((c) => c.name === name);
  const first = channel();
  const source = first && first.writable === true ? createTargetSource(name, { now: () => S.now() }) : null;
  let unsubscribe = null;
  let destroyed = false;
  const test = { open: false, busy: false, result: null, picker: null, area: null, paintAction: () => {} };
  let slots = {};

  // --- the state line --------------------------------------------------------------------------------------------------------------------------
  function paintState() {
    const c = channel();
    if (!c || !slots.state) return;
    const st = botState(c, source ? source.state() : null, stateDown(S));
    clear(slots.state);
    slots.state.append(badge(st.badge, st.tone === "warn" ? "warning" : st.tone), el("span", { class: "dch-state__text", text: st.text }));
    slots.state.dataset.state = st.badge;
  }

  // --- the card "Used by" ----------------------------------------------------------------------------------------------------------------------
  function usedByCard(c) {
    const card = el("section", { class: "panel ws-card chu", dataset: { testid: "bot-used-by" } });
    const m = Number.isInteger(c.used_by_destinations) ? c.used_by_destinations : 0;
    const n = Number.isInteger(c.used_by_alerts) ? c.used_by_alerts : 0;
    card.append(el("header", { class: "panel__head" }, el("h2", { class: "panel__title", text: "Used by" }), el("span", { class: "panel__spacer" }),
      el("span", { class: "card__head-note muted-note", text: `${m} ${plural(m, "destination", "destinations")} · ${n} ${plural(n, "alert", "alerts")}` })));
    const body = el("div", { class: "ws-card__body card__body--stack" });
    card.append(body);
    const rows = usedPaths(c.used_by, c.type === "telegram" ? c.label : null);
    if (!rows.length) body.append(el("p", { class: "muted-note", text: "No alert uses this bot." }));
    else {
      const ul = el("ul", { class: "upath", "aria-label": "Destinations in use" });
      for (const row of rows) {
        const links = row.alerts.flatMap((a, i) => [i ? ", " : "", el("a", { href: `alerts#alert=${a.uid}`, text: a.title })]);
        const path = row.parts.length ? pathNodes(row.parts) : [el("span", { class: "muted-note", text: "No destination" })];
        ul.append(el("li", { class: "upath__i", dataset: { testid: "bot-used-row" } }, el("span", { class: "upath__ic" }, icon(c.type === "telegram" ? "message" : "hash", 14)),
          el("span", { class: "upath__t" }, el("span", { class: "upath__p" }, ...path),
            el("span", { class: "upath__n" }, `${row.alerts.length} ${plural(row.alerts.length, "alert", "alerts")}: `, ...links))));
      }
      body.append(ul);
      if (c.used_by_more > 0) body.append(el("p", { class: "muted-note", text: `${c.used_by_more} more ${plural(c.used_by_more, "use is", "uses are")} not shown.` }));
    }
    body.append(el("p", { class: "muted-note", text: "A rename of the bot in the file breaks these alerts." }));
    return card;
  }

  // --- the card "Test" -------------------------------------------------------------------------------------------------------------------------
  function closeArea(refocus = true) {
    if (test.picker) test.picker.destroy();
    test.picker = null;
    test.area = null;
    test.open = false;
    paintTest();
    if (refocus) slots.testBtn?.focus();
  }

  async function sendTest(target) {
    if (test.busy) return;
    test.busy = true;
    paintTest();
    let result;
    try {
      result = testResult({ answer: await A.testChannel(name, { to: target.id }), label: target.label || target.title || target.name, now: S.now() });
    } catch (error) {
      if (destroyed || (error && error.code === "aborted")) return;
      result = testResult({ error });
    }
    if (destroyed) return;
    test.busy = false;
    test.result = result;
    closeArea();
  }

  function areaNode(c) {
    const type = c.type;
    const label = type === "telegram" ? "Chat" : "Server, category and channel";
    const picker = createPicker({ source, type, mini: true, now: () => S.now(), onPick: () => paintAction(), onEscape: () => closeArea() });
    test.picker = picker;
    const will = el("p", { class: "adest__will", dataset: { testid: "bot-test-will" } });
    const send = el("button", { type: "button", class: "btn btn--primary btn--sm", dataset: { testid: "bot-test-send" }, on: { click: () => {
      const t = picker.chosen();
      if (t && !test.busy) sendTest(t);
    } } });
    const cancel = button("Cancel", { dataset: { testid: "bot-test-cancel" }, on: { click: () => closeArea() } }, null, { size: "sm" });
    function paintAction() {
      const t = picker.chosen();
      clear(will);
      if (t) {
        will.append("The test goes to: ", ...pathNodes(pathParts(t.label, type === "telegram" ? c.label : null)));
        send.textContent = `Send test to ${t.kind === "discord" ? `#${t.name}` : t.title}`;
      } else {
        will.textContent = "Choose a destination for the test.";
        send.textContent = "Send test";
      }
      send.setAttribute("aria-disabled", t && !test.busy ? "false" : "true");
      if (test.busy) send.setAttribute("aria-busy", "true");
      else send.removeAttribute("aria-busy");
      cancel.disabled = false;
    }
    test.paintAction = paintAction;
    paintAction();
    test.area = el("div", { class: "tarea", role: "group", "aria-label": "Choose a destination for the test", dataset: { testid: "bot-test-area" } },
      el("span", { class: "adest__lab", text: label }), picker.el, will, el("div", { class: "adest__btns" }, send, cancel));
    return test.area;
  }

  function resultNode() {
    const r = test.result;
    if (!r) return null;
    const chip = el("span", { class: "ab-chip tst", role: "status", dataset: { tone: r.tone, testid: "bot-test-result" } }, el("span", { text: r.text }));
    if (r.wait) chip.append(el("span", { class: "tst__bar", "aria-hidden": "true" }, el("i", { style: { width: `${Math.min(100, Math.round((r.wait / TEST_SPACING_S) * 100))}%` } })));
    return el("div", { class: "tres" }, chip);
  }

  function paintTest() {
    const c = channel();
    if (!c || !slots.test) return;
    const writable = c.writable === true;
    const body = el("div", { class: "ws-card__body card__body--stack" });
    body.append(el("p", { class: "muted-note", text: "Send the fixed TEST text to a destination that you choose now. Needs channel.notify. The picker needs alert.channel.write." }));
    const btn = el("button", { type: "button", class: "btn btn--sm", "aria-expanded": String(test.open && writable), "aria-disabled": writable ? null : "true", dataset: { testid: "bot-test" } },
      el("span", { class: "btn__label", text: "Send a test" }));
    const row = el("div", { class: "tbtn" });
    if (!writable) {
      const id = uniqueId("bot-why");
      btn.setAttribute("aria-describedby", id);
      row.append(el("span", { class: "muted-note", id, dataset: { testid: "bot-test-why" }, text: NEEDS_WRITE }));
    }
    btn.addEventListener("click", () => {
      if (!writable || test.busy) return;
      if (test.open) closeArea();
      else {
        test.open = true;
        test.result = null;
        paintTest();
        test.picker?.focus();
      }
    });
    row.append(btn);
    body.append(row);
    slots.testBtn = btn;
    if (writable && test.open) {
      // The area keeps its picker while a test runs, so the pick stays.
      if (test.area) test.paintAction();
      body.append(test.area || areaNode(c));
    }
    const res = resultNode();
    if (res) body.append(res);
    clear(slots.test);
    slots.test.append(el("header", { class: "panel__head" }, el("h2", { class: "panel__title", text: "Test" }), el("span", { class: "panel__spacer" }),
      el("span", { class: "card__head-note muted-note", text: `${channelType(c.type).word} bot` })), body);
  }

  // --- the whole page --------------------------------------------------------------------------------------------------------------------------
  function paintBody() {
    if (destroyed) return;
    const c = channel();
    if (!c || !slots.left) return;
    clear(slots.left);
    slots.left.append(usedByCard(c), delivery.card(c));
  }

  function paintHead(c) {
    const t = channelType(c.type);
    clear(slots.head);
    slots.head.append(
      el("p", { class: "acc-crumb" }, el("a", { href: "alerts#channels", text: "Settings" }), el("span", { class: "upath__c", "aria-hidden": "true" }), el("span", { text: "Bots" }),
        el("span", { class: "upath__c", "aria-hidden": "true" }), el("b", { text: name })),
      el("div", { class: "ws__title" }, el("span", { class: "chan chan--lg", "aria-hidden": "true" }, icon(t.icon, 18)), el("h1", { class: "ch-title", text: name }), badge(t.word),
        c.label ? el("span", { class: "muted-note", text: c.label }) : null));
  }

  function build() {
    clear(root);
    slots = { head: el("div"), state: el("div", { class: "dch-state", role: "status", dataset: { testid: "bot-state" } }), left: el("div", { class: "acc-col" }),
      test: el("section", { class: "panel ws-card", dataset: { testid: "bot-test-card" } }) };
    const c = channel();
    if (!c) return;
    paintHead(c);
    root.append(slots.head, slots.state, el("div", { class: "ws__cols" }, slots.left, el("div", { class: "acc-col" }, slots.test)));
    paintState();
    paintBody();
    paintTest();
  }

  build();
  if (source) {
    unsubscribe = source.subscribe(() => paintState());
    source.load();
  }
  delivery.load();

  return {
    el: root,
    /** The refresh of the page. It never reads the targets. It keeps the test area, so a pick is not lost. */
    refresh() {
      if (destroyed) return;
      const c = channel();
      if (!c) return;
      paintHead(c);
      paintState();
      paintBody();
      if (!test.open && !test.busy) paintTest();
      delivery.load();
    },
    destroy() {
      destroyed = true;
      if (unsubscribe) unsubscribe();
      if (test.picker) test.picker.destroy();
      if (source) source.destroy();
      delivery.destroy();
    },
  };
}
