// Settings (30a.18): the sections "Bots" and "Channels", the names that the reader cannot see, the coverage of the groups and the warnings; and the page of
// one channel with "Send a test", "Used by" and "Delivery". The page of a bot (state line, destinations in use, test with a picker) loads with import()
// from bot.js, so the picker stays out of the static closure of the alert page (30a.20). The pages never read or write hune.hcl and never show a secret:
// they show the members of `GET /api/channels` and of the sends route (30.17), which hold none. The page has no side panel and no button "Add a channel".

import { badge, button, clear, copyText, el, icon, notify, tooltip } from "../ui.js";
import * as A from "./api.js";
import { stateWords } from "./cards.js";
import { age, channelType, durationText, utcText } from "./model.js";

const SEV_RANK = { info: 1, warning: 2, critical: 3 };
const plural = (n, one, many) => (n === 1 ? one : many);

/** The name of the channel of a step item (22.2): a text item is the name, an object item has `channel`. */
export const itemChannel = (item) => (typeof item === "string" ? item : item && typeof item === "object" && typeof item.channel === "string" ? item.channel : null);

/** The distinct channel names of one alert, in the order of `notify`. A text item and a destination alike count for their channel (30a.18). */
export const channelsOf = (item) => [...new Set((item.notify || []).flatMap((s) => (s.channels || []).map(itemChannel)).filter((n) => n !== null))];
const isCritical = (item) => item.enabled === true && (item.steps || []).some((s) => s.severity === "critical");
const highest = (item) => (item.steps || []).reduce((m, s) => ((SEV_RANK[s.severity] || 0) > (SEV_RANK[m] || 0) ? s.severity : m), null);
/** True for a bot (28.1): a block with a bot token and no lock. An item with no `role` is a fixed channel. */
export const isBot = (c) => Boolean(c) && c.role === "bot";
const stateDown = (S) => Boolean(S.channels.alerting && S.channels.alerting.reason === "state_unavailable");

/** The state of a channel for the coverage (30a.18): "ok" (can post), "bad" (cannot post), "unk" (not checked yet), "gone", "hidden" or "pg". */
export function channelState(S, name) {
  const unknownNames = new Set(S.list.items.flatMap((i) => i.unknown_channels || []));
  if (unknownNames.has(name)) return "gone";
  const c = (S.channels.items || []).find((x) => x.name === name);
  if (!c) return "hidden";
  if (stateDown(S)) return "pg";
  if (!c.last_send) return "unk";
  return c.last_send.result === "sent" ? "ok" : "bad";
}

/** The reason of a cell or a column head of the coverage (30a.21). */
function reasonText(S, name) {
  const st = channelState(S, name);
  const c = (S.channels.items || []).find((x) => x.name === name);
  if (st === "ok") return `The last send was delivered ${age(S.now() - Date.parse(c.last_send.ended_at))} ago.`;
  if (st === "bad") return `The last send failed: ${c.last_send.detail}.`;
  if (st === "gone") return `${name} is not in hune.hcl: the alert does not run.`;
  if (st === "hidden") return `You have no channel.notify on ${name}: not known.`;
  if (st === "pg") return "Unknown: the alert state database does not answer.";
  return "No send in the kept rows: not checked yet.";
}

/** The mark of a channel: the icon of its type, the warning of a name not in hune.hcl, or the generic icon of a hidden channel (30a.21). */
export function chanMark(S, name, large = false) {
  const st = channelState(S, name);
  const c = (S.channels.items || []).find((x) => x.name === name);
  const glyph = st === "gone" ? "warning" : c ? channelType(c.type).icon : "bell";
  return el("span", { class: `chan${large ? " chan--lg" : ""}${st === "gone" ? " chan--gone" : ""}`, "aria-hidden": "true" }, icon(glyph, large ? 18 : 14));
}

/** The text of the last send of a channel (30a.21). */
function lastSendNode(S, c) {
  if (stateDown(S)) return el("span", { class: "chl__sub", text: "Unknown: the alert state database does not answer" });
  const ls = c.last_send;
  if (!ls) return el("span", { class: "chl__sub", text: "No send in the kept rows" });
  const ago = age(S.now() - Date.parse(ls.ended_at));
  if (ls.result === "sent") return el("span", { class: "chl__ok", text: `Delivered, ${ago} ago` });
  return el("span", {}, el("span", { class: "chl__bad", text: `Failed, ${ago} ago` }), el("span", { class: "chl__sub", text: ` ${ls.word || "-"} · ${ls.detail}` }));
}

/** The warnings of the channels (30a.18): `[{ level, name, text }]`. */
export function warnings(S) {
  const out = [];
  const byName = new Map();
  for (const item of S.list.items) for (const n of item.unknown_channels || []) {
    if (!byName.has(n)) byName.set(n, []);
    byName.get(n).push(item.title);
  }
  for (const [name, titles] of byName) out.push({ level: "error", name, text: `${titles.join(", ")} ${plural(titles.length, "notifies", "notify")} ${name}, which is not in hune.hcl: the alert does not run.` });
  for (const c of S.channels.items || []) {
    if (c.last_send && c.last_send.result === "failed" && c.last_send.failed_in_a_row > 0) out.push({ level: "warning", name: c.name, text: `${c.name}: the last ${c.last_send.failed_in_a_row} sends failed (${c.last_send.detail}).` });
  }
  const used = new Set(S.list.items.flatMap(channelsOf));
  for (const c of S.channels.items || []) if (!used.has(c.name)) out.push({ level: "info", name: c.name, text: `${c.name}: no alert notifies this channel.` });
  return out;
}

export function warningList(list) {
  const ul = el("ul", { class: "chw" });
  for (const w of list) ul.append(el("li", { class: `callout${w.level === "error" ? " acall--error" : w.level === "warning" ? " callout--warning" : ""} chw__i` }, icon(w.level === "info" ? "info" : w.level === "error" ? "error" : "warning", 16), el("span", { class: "callout__text", text: w.text })));
  return ul;
}

/** The coverage line of #channels (30a.18, 30a.21). */
function coverageLine(S) {
  const critical = S.list.items.filter(isCritical);
  const bad = new Map();
  let unchecked = 0;
  for (const item of critical) {
    const states = channelsOf(item).map((n) => channelState(S, n));
    if (states.includes("ok")) continue;
    if (states.every((s) => s === "bad" || s === "gone")) {
      const g = S.folderTitle(item.folder);
      if (!bad.has(g)) bad.set(g, []);
      bad.get(g).push(item);
    } else unchecked += 1;
  }
  if (bad.size) {
    const lines = [...bad.entries()].map(([g, items]) => `${g}: ${items.map((i) => i.title).join(", ")} ${plural(items.length, "notifies", "notify")} only ${[...new Set(items.flatMap(channelsOf))].join(", ")}.`);
    return el("div", { class: "callout acall--error ch-cov", role: "status" }, icon("error", 16), el("div", { class: "callout__text" },
      el("p", { text: `${bad.size} ${plural(bad.size, "group has", "groups have")} critical alerts that reach no channel that can post.` }), ...lines.map((t) => el("p", { class: "muted-note", text: t }))));
  }
  if (unchecked) return el("div", { class: "callout ch-cov", role: "status" }, icon("info", 16), el("span", { class: "callout__text", text: `${unchecked} critical ${plural(unchecked, "alert reaches", "alerts reach")} only channels that are not checked yet.` }));
  return el("div", { class: "callout acall--ok ch-cov", role: "status" }, icon("success", 16), el("span", { class: "callout__text", text: "Each critical alert reaches at least one channel that can post." }));
}

/** The groups that use a channel, with their counts. */
function usedBy(S, name) {
  const groups = new Map();
  for (const item of S.list.items) if (channelsOf(item).includes(name)) groups.set(item.folder, (groups.get(item.folder) || 0) + 1);
  return groups;
}

// --- the section "Bots" -----------------------------------------------------------------------------------------------------------------------

/** The block of a bot that the operator copies into the configuration file (29.11). It names no server, no category, no channel and no chat. */
export const BOT_BLOCK = [
  "// A bot of Discord. The token is the only secret.",
  "// No server, no category, no channel.",
  'channel "team-discord" {',
  '  type           = "discord"',
  '  label          = "Team Discord"',
  '  timeout        = "10s"',
  '  base_url       = "https://discord.com/api/v10"',
  '  bot_token_file = "/run/secrets/discord/bot-token"',
  "}",
].join("\n");

/** The status of a bot in the list (30a.18): `{ tone, word, text }`. The list makes no request to Discord or Telegram, so it reads `last_send` only. */
export function botStatus(S, c) {
  if (stateDown(S)) return { tone: null, word: "Unknown", text: "The alert state database does not answer" };
  const ls = c.last_send;
  if (!ls) return { tone: null, word: "Not checked yet", text: "No send in the kept rows" };
  if (ls.result === "sent") return { tone: "ok", word: "Ready", text: "The last send was delivered" };
  return { tone: "error", word: "Error", text: ls.detail || "The last send failed" };
}

/** The text of the column "Used by" of a bot (30a.18): "<n> alerts · <m> destinations", or "No alert". */
export function botUsedText(c) {
  const n = Number.isInteger(c.used_by_alerts) ? c.used_by_alerts : 0;
  const m = Number.isInteger(c.used_by_destinations) ? c.used_by_destinations : 0;
  return n === 0 ? null : { alerts: n, destinations: m, text: `${n} ${plural(n, "alert", "alerts")} · ${m} ${plural(m, "destination", "destinations")}` };
}

function botsList(S, bots) {
  const table = el("div", { class: "panel chl chl--acc", role: "table", "aria-label": "Bots", dataset: { testid: "bots-list" } });
  table.append(el("div", { class: "chl__head", role: "row" }, ...["Bot", "Status", "Used by", "Last send"].map((t) => el("span", { role: "columnheader", text: t })),
    el("span", { role: "columnheader" }, el("span", { class: "visually-hidden", text: "Actions" }))));
  for (const c of bots) {
    const t = channelType(c.type);
    const st = botStatus(S, c);
    const used = botUsedText(c);
    table.append(el("div", { class: "chl__row", role: "row", dataset: { acc: st.tone === "error" ? "cannot" : "ok", testid: `bot-row-${c.name}` } },
      el("span", { class: "chl__ch", role: "cell" }, chanMark(S, c.name), el("span", { class: "chl__nm" }, el("b", { text: c.name }), el("span", { class: "chl__sub", text: `${t.word}${c.label ? ` · ${c.label}` : ""}` }))),
      el("span", { class: "chl__cell", role: "cell" }, el("span", { class: "chl__k", text: "Status" }), el("span", { class: "chl__st" }, badge(st.word, st.tone), el("span", { class: "chl__sub chl__sub--t", text: st.text }))),
      el("span", { class: "chl__cell", role: "cell" }, el("span", { class: "chl__k", text: "Used by" }),
        used ? el("span", { class: "chl__used" }, el("b", { text: String(used.alerts) }), ` ${plural(used.alerts, "alert", "alerts")} · `, el("b", { text: String(used.destinations) }), ` ${plural(used.destinations, "destination", "destinations")}`)
          : el("span", { class: "chl__sub", text: "No alert" })),
      el("span", { class: "chl__cell", role: "cell" }, el("span", { class: "chl__k", text: "Last send" }), lastSendNode(S, c)),
      el("span", { class: "chl__acts", role: "cell" }, el("a", { class: "btn btn--sm", href: `alerts#channel=${c.name}`, text: "Open", "aria-label": `Open the bot ${c.name}` }))));
  }
  return table;
}

/** The block to copy, with its Copy button (29.11). The page cannot write the file. */
function blockToCopy() {
  const copy = button("Copy", { dataset: { testid: "bot-block-copy" } }, "copy", { size: "sm" });
  copy.addEventListener("click", async () => {
    const ok = await copyText(BOT_BLOCK);
    notify({ level: ok ? "success" : "error", key: "bot-block-copy", text: ok ? "The block is copied." : "Hune cannot copy to the clipboard." });
  });
  const pre = el("pre", { class: "hcl__pre" });
  for (const line of BOT_BLOCK.split("\n")) pre.append(el("span", { class: line.startsWith("//") ? "k" : null, text: line }), "\n");
  return el("div", { class: "hcl", dataset: { testid: "bot-block" } }, el("div", { class: "hcl__bar" }, el("span", { class: "hcl__n", text: "Configuration file: hune.hcl" }), copy), pre);
}

function botsSection(S) {
  const bots = (S.channels.items || []).filter(isBot);
  const sec = el("section", { class: "chs", dataset: { testid: "channels-bots" } },
    el("header", { class: "chs__h" }, el("h2", { class: "chs__t", text: "Bots" }),
      el("p", { class: "chs__s", text: "A bot token that Hune can use. The operator sets it in the configuration file. The author chooses the destination in each alert." })));
  if (bots.length) sec.append(botsList(S, bots));
  else {
    sec.append(el("div", { class: "acc-empty" }, el("span", { class: "acc-empty__ic" }, icon("plug-off", 18)),
      el("div", { class: "acc-empty__t" }, el("b", { text: "No bot yet." }), " ", el("span", { text: "A bot is the name of a bot token that Hune can use. The operator adds it to the configuration file." }))), blockToCopy());
  }
  return sec;
}

// --- the section "Channels" -------------------------------------------------------------------------------------------------------------------

/** The text of the notice of a test of a fixed channel from its row (30a.21). */
function rowTestText(name, error, answer) {
  if (!error) return `Test sent to ${name} in ${durationText(answer.elapsed_ms)}.`;
  if (error.code === "server_busy") return `Wait ${error.extra && error.extra.retry_after ? error.extra.retry_after : 1} s before the next test.`;
  if (error.code === "channel_failed") return `Test of ${name} failed: ${error.message}.`;
  return `The request failed: ${error.code || "network_error"}.`;
}

async function rowTest(name, btn) {
  if (btn.getAttribute("aria-busy") === "true") return;
  btn.setAttribute("aria-busy", "true");
  try {
    const answer = await A.testChannel(name, {});
    notify({ level: "success", key: `channel-test-${name}`, text: rowTestText(name, null, answer) });
  } catch (error) {
    notify({ level: "error", key: `channel-test-${name}`, text: rowTestText(name, error) });
  } finally {
    btn.removeAttribute("aria-busy");
  }
}

function fixedList(S, fixed) {
  const table = el("div", { class: "panel chl chl--ch", role: "table", "aria-label": "Channels", dataset: { testid: "fixed-list" } });
  table.append(el("div", { class: "chl__head", role: "row" }, el("span", { role: "columnheader", text: "Channel" }), el("span", { role: "columnheader", text: "Used by" }),
    el("span", { role: "columnheader", text: "Last send" }), el("span", { role: "columnheader" }, el("span", { class: "visually-hidden", text: "Actions" }))));
  for (const c of fixed) {
    const t = channelType(c.type);
    const groups = usedBy(S, c.name);
    const total = [...groups.values()].reduce((a, b) => a + b, 0);
    const chips = el("span", { class: "gchips" }, ...[...groups.entries()].map(([g, n]) => el("span", { class: "gchip", "data-tooltip": S.folderTitle(g) }, el("span", { text: S.folderTitle(g) }), el("b", { text: String(n) }))));
    const st = channelState(S, c.name);
    const test = button(`Send a test message to ${c.name}`, { "data-tooltip-align": "end", dataset: { testid: `row-test-${c.name}` } }, "send", { iconOnly: true, size: "sm" });
    test.addEventListener("click", () => rowTest(c.name, test));
    table.append(el("div", { class: "chl__row", role: "row", dataset: { acc: st === "bad" ? "cannot" : st, testid: `channel-row-${c.name}` } },
      el("span", { class: "chl__ch", role: "cell" }, chanMark(S, c.name), el("span", { class: "chl__nm" }, el("b", { text: c.name }), el("span", { class: "chl__sub", text: `${t.word}${c.label ? ` · ${c.label}` : ""}` }))),
      el("span", { class: "chl__cell", role: "cell" }, el("span", { class: "chl__k", text: "Used by" }), total ? chips : null, el("span", { class: "chl__sub", text: total ? `${total} ${plural(total, "alert", "alerts")}` : "No alert" })),
      el("span", { class: "chl__cell", role: "cell" }, el("span", { class: "chl__k", text: "Last send" }), lastSendNode(S, c)),
      el("span", { class: "chl__acts", role: "cell" }, test, el("a", { class: "btn btn--sm", href: `alerts#channel=${c.name}`, text: "Open", "aria-label": `Open the channel ${c.name}` }))));
  }
  return table;
}

function fixedSection(S) {
  const fixed = (S.channels.items || []).filter((c) => !isBot(c));
  const sec = el("section", { class: "chs", dataset: { testid: "channels-fixed" } },
    el("header", { class: "chs__h" }, el("h2", { class: "chs__t", text: "Channels" }), el("p", { class: "chs__s", text: "A channel has a fixed target. The URL or the address in the configuration file sets it." })));
  if (fixed.length) sec.append(fixedList(S, fixed));
  else sec.append(el("p", { class: "muted-note", text: "No channel with a fixed target." }));
  return sec;
}

function coverageCard(S) {
  const card = el("section", { class: "panel ws-card", dataset: { testid: "channel-coverage" } });
  card.append(el("header", { class: "panel__head" }, el("h2", { class: "panel__title", text: "Coverage of the groups" })));
  const names = [...new Set([...(S.channels.items || []).map((c) => c.name), ...S.list.items.flatMap(channelsOf)])].sort();
  const table = el("table", { class: "table cov" });
  const headRow = el("tr", {}, el("th", { scope: "col", class: "cov__g", text: "Group" }));
  for (const n of names) {
    const st = channelState(S, n);
    headRow.append(el("th", { scope: "col", class: "cov__h", tabIndex: 0, "data-tooltip": reasonText(S, n) }, el("span", { class: "cov__hn" }, el("span", { class: `cov__dot cov__dot--${st === "pg" ? "unk" : st}` })), el("span", { text: n })));
  }
  headRow.append(el("th", { scope: "col", class: "cov__crit", text: "Critical alerts" }));
  table.append(el("thead", {}, headRow));
  const tbody = el("tbody");
  for (const folder of S.groups()) {
    const items = S.list.items.filter((i) => i.folder === folder.id);
    if (!items.length) continue;
    const row = el("tr", {}, el("th", { scope: "row", class: "cov__g", text: folder.title }));
    for (const n of names) {
      const using = items.filter((i) => channelsOf(i).includes(n));
      if (!using.length) {
        row.append(el("td", { class: "cov__c cov__c--empty", text: "·" }));
        continue;
      }
      const st = channelState(S, n);
      const tip = `${folder.title} notifies ${n}: ${using.map((i) => `${i.title}${highest(i) ? ` (${highest(i)})` : ""}`).join(", ")}. ${reasonText(S, n)}`;
      row.append(el("td", { class: `cov__c cov__c--${st === "pg" ? "unk" : st}`, tabIndex: 0, "data-tooltip": tip }, el("b", { text: String(using.length) })));
    }
    const crit = items.filter(isCritical);
    const none = crit.filter((i) => !channelsOf(i).some((n) => channelState(S, n) === "ok"));
    const text = !crit.length ? "no critical alert" : none.length ? `${none.length} of ${crit.length} reach no channel` : crit.length === 1 ? "1 reaches a channel" : `all ${crit.length} reach a channel`;
    row.append(el("td", { class: `cov__crit${none.length ? " cov__gap" : crit.length ? " cov__fine" : ""}`, text }));
    tbody.append(row);
  }
  table.append(tbody);
  const legend = el("div", { class: "chan-legend cov__legend" });
  for (const [cls, text] of [["ok", "The last send was delivered"], ["bad", "The last send failed"], ["unk", "Not checked yet"], ["hidden", "No channel.notify: not known"], ["gone", "Not in hune.hcl"]]) {
    legend.append(el("span", {}, el("i", { class: `cov__sw cov__c--${cls}` }), text));
  }
  card.append(el("div", { class: "ws-card__body card__body--stack" }, el("div", { class: "cov-wrap" }, table), legend));
  return card;
}

/** The page `#channels` (30a.18). */
export function createChannelsPage(S) {
  const root = el("div", { class: "alerts-stack", dataset: { testid: "channels-page" } });
  const paint = () => {
    clear(root);
    root.append(el("h1", { class: "ch-title", text: "Settings" }), coverageLine(S), botsSection(S), fixedSection(S));
    const visible = new Set((S.channels.items || []).map((c) => c.name));
    const unknownNames = new Set(S.list.items.flatMap((i) => i.unknown_channels || []));
    const hidden = [...new Set(S.list.items.flatMap(channelsOf))].filter((n) => !visible.has(n) && !unknownNames.has(n)).sort();
    if (hidden.length) {
      root.append(el("div", { class: "chan-hidden" }, el("p", { text: "Not listed: no channel.notify" }), el("div", { class: "chan-names" }, ...hidden.map((n) => el("span", {}, icon("bell", 14), el("code", { text: n }))))));
    }
    root.append(coverageCard(S));
    const list = warnings(S);
    const card = el("section", { class: "panel ws-card" }, el("header", { class: "panel__head" }, el("h2", { class: "panel__title", text: "Warnings" }),
      el("span", { class: "card__head-note", text: list.length ? `${list.length} ${plural(list.length, "warning", "warnings")}` : "No warning." })));
    if (list.length) card.append(el("div", { class: "ws-card__body" }, warningList(list)));
    root.append(card);
  };
  paint();
  return { el: root, refresh: paint, destroy() {} };
}

// --- the page of one channel --------------------------------------------------------------------------------------------------------------

/**
 * The card "Delivery" (30a.18): the last send, the strip of the last 20 sends and the table "Last failures". The page of a fixed channel and the page of a
 * bot both use it. `onChange()` runs when the sends arrive. `load()` reads the two lists.
 */
export function createDelivery(S, name, { onChange }) {
  let sends = null;
  let failures = null;
  const ctl = new AbortController();
  async function load() {
    try {
      const [last, failed] = await Promise.all([A.channelSends(name, { limit: 20 }, ctl.signal), A.channelSends(name, { limit: 10, result: "failed" }, ctl.signal)]);
      sends = last.items || [];
      failures = failed.items || [];
    } catch (error) {
      if (error && error.code === "aborted") return;
      sends = [];
      failures = [];
    }
    onChange();
  }

  function card(c) {
    const section = el("section", { class: "panel ws-card", dataset: { testid: "channel-delivery" } }, el("header", { class: "panel__head" }, el("h2", { class: "panel__title", text: "Delivery" })));
    const body = el("div", { class: "ws-card__body card__body--stack" });
    section.append(body);
    if (stateDown(S)) {
      body.append(el("p", { class: "muted-note", text: "Unknown: the sends are in the alert state database, which does not answer." }));
      return section;
    }
    const ls = c.last_send;
    const lastBox = el("div", { class: "chan-last" }, el("span", { class: "res-sub", text: "Last send" }));
    if (!ls) lastBox.append(el("p", { text: "No send in the kept rows." }));
    else {
      const at = Date.parse(ls.ended_at);
      lastBox.classList.toggle("chan-last--bad", ls.result === "failed");
      lastBox.append(el("p", { text: `${ls.word || "-"}, ${ls.result === "sent" ? "delivered" : "failed"}` }), el("small", { text: `${utcText(at, "mdhm")} UTC, ${age(S.now() - at)} ago · ${ls.detail}` }));
    }
    body.append(lastBox);
    // The strip of the last 20 sends: the oldest at the left, "now" at the right; a cell with no row is empty. A status `suppressed` or `cancelled` is "not sent".
    const rows = sends ? [...sends].reverse() : [];
    const kinds = rows.map((r) => (r.status === "sent" ? "sent" : r.status === "failed" ? "failed" : "none"));
    const sent = kinds.filter((k) => k === "sent").length;
    const failed = kinds.filter((k) => k === "failed").length;
    const notSent = kinds.filter((k) => k === "none").length;
    const strip = el("div", { class: "chan-strip", role: "img", "aria-label": `The last sends of ${name}` });
    for (let i = 0; i < 20 - rows.length; i++) strip.append(el("i", { class: "chan-s--empty" }));
    rows.forEach((r, i) => {
      const word = `Send ${i + 1} of ${rows.length}: ${kinds[i] === "none" ? "not sent" : kinds[i]}`;
      strip.append(el("i", { class: `chan-s--${kinds[i]}`, tabIndex: 0, role: "img", "aria-label": word, "data-tooltip": word }));
    });
    const first = rows.length ? utcText(Date.parse(rows[0].ended_at), "md") : null;
    body.append(el("div", { class: "chan-sends" },
      el("div", { class: "chan-sends__head" }, el("b", { text: "Last 20 sends" }), el("span", { text: rows.length ? `${sent} sent · ${failed} failed · ${notSent} not sent` : "none" })),
      strip, el("div", { class: "chan-axis" }, el("span", { text: first ? `first row ${first}` : "" }), el("span", { text: "now" })),
      el("div", { class: "chan-legend" }, ...[["sent", "Sent"], ["failed", "Failed"], ["none", "Not sent"], ["empty", "No row"]].map(([k, t]) => el("span", {}, el("i", { class: `chan-s--${k}` }), t)))));
    body.append(el("p", { class: "res-sub", text: "Last failures" }));
    if (failures && failures.length) {
      const table = el("table", { class: "table ws-table" }, el("thead", {}, el("tr", {}, ...["When (UTC)", "Message", "Delivery"].map((t) => el("th", { scope: "col", text: t })))));
      const tbody = el("tbody");
      for (const f of failures) {
        const label = f.destination && f.destination.label ? f.destination.label : null;
        tbody.append(el("tr", {}, el("td", { text: utcText(Date.parse(f.ended_at), "mdhm") }),
          el("td", {}, el("b", { text: f.word || "-" }), " ", el("code", { text: f.uid || "" }), f.title ? el("span", { text: ` ${f.title}` }) : null, label ? el("span", { class: "chl__sub", text: ` · ${label}` }) : null),
          el("td", { text: f.detail || "" })));
      }
      table.append(tbody);
      body.append(el("div", { class: "tbl-x" }, table));
    } else body.append(el("p", { class: "muted-note", text: failures ? "No failure in the kept rows." : "…" }));
    return section;
  }

  return { card, load, destroy: () => ctl.abort() };
}

/** The state line of a fixed channel with a lock or a Discord webhook (30a.18): one badge and one short text, or null for another channel. */
export function fixedState(S, c) {
  if (c.type !== "telegram" && c.type !== "discord") return null;
  const text = c.locked === true ? "Messages go to the target that the configuration file sets." : "Webhook set by the configuration file.";
  if (stateDown(S)) return { tone: null, word: "Unknown", text };
  const ls = c.last_send;
  return ls && ls.result === "failed" ? { tone: "error", word: "Error", text } : { tone: "ok", word: "Ready", text };
}

/** The text of the result of the test of a fixed channel (30a.21). */
function fixedTestText(S, error, answer) {
  if (!error) return `Test sent in ${durationText(answer.elapsed_ms)} at ${utcText(Date.parse(answer.at), "hms")}.`;
  const now = utcText(S.now(), "hms");
  if (error.code === "server_busy") return `Wait ${error.extra && error.extra.retry_after ? error.extra.retry_after : 1} s before the next test.`;
  if (error.code === "channel_failed") return `Test failed at ${now}: ${error.message}.`;
  if (error.code === "alerting_unavailable") return "The alert state database does not answer. Try again.";
  return `The request failed: ${error.code || "network_error"}.`;
}

function createFixedPage(S, name) {
  const root = el("div", { class: "alerts-stack ch", dataset: { testid: "channel-page" } });
  let testResult = null;
  let destroyed = false;
  const channel = () => (S.channels.items || []).find((c) => c.name === name);
  const delivery = createDelivery(S, name, { onChange: () => paint() });

  async function sendTest(btn) {
    btn.setAttribute("aria-busy", "true");
    try {
      testResult = { ok: true, text: fixedTestText(S, null, await A.testChannel(name, {})) };
    } catch (error) {
      testResult = { ok: false, text: fixedTestText(S, error) };
    } finally {
      btn.removeAttribute("aria-busy");
    }
    paint();
  }

  function usedByCard() {
    const card = el("section", { class: "panel ws-card chu" }, el("header", { class: "panel__head" }, el("h2", { class: "panel__title", text: "Used by" })));
    const body = el("div", { class: "ws-card__body card__body--stack" });
    card.append(body);
    const mine = warnings(S).filter((w) => w.name === name);
    if (mine.length) body.append(warningList(mine));
    const items = S.list.items.filter((i) => channelsOf(i).includes(name));
    if (!items.length) {
      body.append(el("p", { class: "muted-note", text: "No alert notifies this channel." }));
      return card;
    }
    const table = el("table", { class: "table ws-table" }, el("thead", {}, el("tr", {}, ...["Group", "Alert", "Severity", "State", "Other channels"].map((t) => el("th", { scope: "col", text: t })))));
    const tbody = el("tbody");
    for (const item of items) {
      const others = channelsOf(item).filter((n) => n !== name);
      const cell = el("td");
      if (!others.length) cell.append(el("span", { class: "muted-note", text: "Only this channel" }));
      else {
        const chips = el("span", { class: "chips-ch" });
        for (const n of others) {
          const st = channelState(S, n);
          const chip = el("span", { class: `chip-ch${st === "ok" ? " chip-ch--ok" : st === "bad" ? " chip-ch--bad" : st === "gone" ? " chip-ch--gone" : ""}` }, chanMark(S, n), el("code", { text: n }));
          if (st === "gone") tooltip(chip, `${n}: not in hune.hcl`);
          chips.append(chip);
        }
        cell.append(chips);
        if (!others.some((n) => channelState(S, n) === "ok")) cell.append(el("span", { class: "ch-warn", text: "No other channel can post" }));
      }
      tbody.append(el("tr", {}, el("td", { class: "chu__g", text: S.folderTitle(item.folder) }), el("td", {}, el("a", { href: `alerts#alert=${item.uid}`, text: item.title })),
        el("td", { text: highest(item) || "-" }), el("td", {}, stateWords(item)), cell));
    }
    table.append(tbody);
    body.append(el("div", { class: "tbl-x" }, table), el("p", { class: "muted-note", text: "A rename breaks these alerts." }));
    return card;
  }

  function paint() {
    if (destroyed) return;
    const c = channel();
    clear(root);
    if (!c) return;
    const t = channelType(c.type);
    const test = button("Send a test", { class: "btn btn--sm", dataset: { testid: "channel-test" } }, "send", { size: "sm" });
    tooltip(test, c.type === "portal" ? "Sends a real TEST message: the phones of the group get it" : "Sends a real TEST message");
    test.addEventListener("click", () => {
      if (test.getAttribute("aria-busy") !== "true") sendTest(test);
    });
    const acts = el("div", { class: "ws__acts" }, test);
    root.append(el("div", { class: "ws__title" }, chanMark(S, name, true), el("h1", { class: "ch-title", text: name }), badge(t.word), c.label ? el("span", { class: "muted-note", text: c.label }) : null, acts));
    if (testResult) root.append(el("p", { class: `chan-test chan-test--${testResult.ok ? "ok" : "bad"}`, role: "status", text: testResult.text }));
    const st = fixedState(S, c);
    if (st) root.append(el("div", { class: "dch-state", role: "status", dataset: { testid: "channel-state" } }, badge(st.word, st.tone), el("span", { class: "dch-state__text", text: st.text })));
    root.append(el("div", { class: "ws__cols" }, usedByCard(), delivery.card(c)));
  }

  paint();
  delivery.load();
  return {
    el: root,
    refresh: () => {
      paint();
      delivery.load();
    },
    destroy() {
      destroyed = true;
      delivery.destroy();
    },
  };
}

/**
 * The page `#channel=<name>` (30a.18). A bot loads its page with a lazy import of bot.js, so the picker is not in the static closure of the alert page.
 * The result has `el`, `refresh()` and `destroy()`, as the other views of page.js.
 */
export function createChannelPage(S, name) {
  const c = (S.channels.items || []).find((x) => x.name === name);
  if (!isBot(c)) return createFixedPage(S, name);
  const root = el("div", { class: "alerts-stack ch", dataset: { testid: "channel-page" } });
  let inner = null;
  let destroyed = false;
  import("./bot.js").then((mod) => {
    if (destroyed) return;
    inner = mod.createBotPage(S, name);
    root.append(inner.el);
  });
  return {
    el: root,
    refresh: () => inner && inner.refresh(),
    destroy() {
      destroyed = true;
      if (inner) inner.destroy();
    },
  };
}
