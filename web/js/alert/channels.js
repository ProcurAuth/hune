// Settings > Channels (30a.18): the list of the channels, the names that the reader cannot see, the coverage of the groups and the warnings;
// and the page of one channel with "Send a test", the Destination of a Discord channel, "Used by" and "Delivery". The pages never read or write hune.hcl and
// never show a secret: they show the members of `GET /api/channels` and of the sends route (30.17), which hold none.

import { badge, button, clear, el, icon, tooltip, uniqueId } from "../ui.js";
import * as A from "./api.js";
import { stateWords } from "./cards.js";
import { createDestination } from "./destination.js";
import { age, channelType, durationText, utcText } from "./model.js";

const SEV_RANK = { info: 1, warning: 2, critical: 3 };
const plural = (n, one, many) => (n === 1 ? one : many);

/** The state of a channel for the coverage (30a.18): "ok" (can post), "bad" (cannot post), "unk" (not checked yet), "gone", "hidden" or "pg". */
function channelState(S, name) {
  const unknownNames = new Set(S.list.items.flatMap((i) => i.unknown_channels || []));
  if (unknownNames.has(name)) return "gone";
  const c = (S.channels.items || []).find((x) => x.name === name);
  if (!c) return "hidden";
  if (S.channels.alerting && S.channels.alerting.reason === "state_unavailable") return "pg";
  if (!c.last_send) return "unk";
  return c.last_send.result === "sent" ? "ok" : "bad";
}

const channelsOf = (item) => [...new Set((item.notify || []).flatMap((s) => s.channels || []))];
const isCritical = (item) => item.enabled === true && (item.steps || []).some((s) => s.severity === "critical");
const highest = (item) => (item.steps || []).reduce((m, s) => ((SEV_RANK[s.severity] || 0) > (SEV_RANK[m] || 0) ? s.severity : m), null);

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
function chanMark(S, name, large = false) {
  const st = channelState(S, name);
  const c = (S.channels.items || []).find((x) => x.name === name);
  const glyph = st === "gone" ? "warning" : c ? channelType(c.type).icon : "bell";
  return el("span", { class: `chan${large ? " chan--lg" : ""}${st === "gone" ? " chan--gone" : ""}`, "aria-hidden": "true" }, icon(glyph, large ? 18 : 14));
}

/** The text of the last send of a channel (30a.21). */
function lastSendNode(S, c) {
  if (S.channels.alerting && S.channels.alerting.reason === "state_unavailable") return el("span", { class: "chl__sub", text: "Unknown: the alert state database does not answer" });
  const ls = c.last_send;
  if (!ls) return el("span", { class: "chl__sub", text: "No send in the kept rows" });
  const ago = age(S.now() - Date.parse(ls.ended_at));
  if (ls.result === "sent") return el("span", { class: "chl__ok", text: `Delivered, ${ago} ago` });
  return el("span", {}, el("span", { class: "chl__bad", text: `Failed, ${ago} ago` }), el("span", { class: "chl__sub", text: ` ${ls.word || "-"} · ${ls.detail}` }));
}

/** The warnings of the channels (30a.18): `[{ level, name, text }]`. */
function warnings(S) {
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

function warningList(list) {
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

function listTable(S) {
  const table = el("div", { class: "panel chl", role: "table", "aria-label": "Channels" });
  table.append(el("div", { class: "chl__head", role: "row" }, el("span", { role: "columnheader", text: "Channel" }), el("span", { role: "columnheader", text: "Used by" }),
    el("span", { role: "columnheader", text: "Last send" }), el("span", { role: "columnheader" }, el("span", { class: "visually-hidden", text: "Actions" }))));
  for (const c of S.channels.items || []) {
    const t = channelType(c.type);
    const groups = usedBy(S, c.name);
    const total = [...groups.values()].reduce((a, b) => a + b, 0);
    const chips = el("span", { class: "gchips" }, ...[...groups.entries()].map(([g, n]) => el("span", { class: "gchip", "data-tooltip": S.folderTitle(g) }, el("span", { text: S.folderTitle(g) }), el("b", { text: String(n) }))));
    const st = channelState(S, c.name);
    table.append(el("div", { class: "chl__row", role: "row", dataset: { acc: st === "bad" ? "cannot" : st, testid: `channel-row-${c.name}` } },
      el("span", { class: "chl__ch", role: "cell" }, chanMark(S, c.name), el("span", { class: "chl__nm" }, el("b", { text: c.name }), el("span", { class: "chl__sub", text: `${t.word}${c.label ? ` · ${c.label}` : ""}` }))),
      el("span", { class: "chl__cell", role: "cell" }, el("span", { class: "chl__k", text: "Used by" }), total ? chips : null, el("span", { class: "chl__sub", text: total ? `${total} ${plural(total, "alert", "alerts")}` : "No alert" })),
      el("span", { class: "chl__cell", role: "cell" }, el("span", { class: "chl__k", text: "Last send" }), lastSendNode(S, c)),
      el("span", { class: "chl__acts", role: "cell" }, el("a", { class: "btn btn--sm", href: `alerts#channel=${c.name}`, text: "Open" }))));
  }
  return table;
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
    root.append(el("h1", { class: "ch-title", text: "Settings" }), coverageLine(S), listTable(S));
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

/** The page `#channel=<name>` (30a.18). */
export function createChannelPage(S, name) {
  const root = el("div", { class: "alerts-stack ch", dataset: { testid: "channel-page" } });
  let testResult = null;
  let sends = null;
  let failures = null;
  let destroyed = false;
  const channel = () => (S.channels.items || []).find((c) => c.name === name);
  const dest = createDestination(S, name, { onChange: () => paint(), onSaved: () => { testResult = null; } });

  async function sendTest(btn) {
    btn.setAttribute("aria-busy", "true");
    try {
      const answer = await A.testChannel(name);
      testResult = { ok: true, text: `Test sent in ${durationText(answer.elapsed_ms)} at ${utcText(Date.parse(answer.at), "hms")}.` };
    } catch (error) {
      const now = utcText(S.now(), "hms");
      if (error && error.code === "server_busy") testResult = { ok: false, text: `Wait ${error.extra && error.extra.retry_after ? error.extra.retry_after : 1} s before the next test.` };
      else if (error && error.code === "no_destination") testResult = { ok: false, text: "Test not sent: no Discord channel is chosen." };
      else if (error && error.code === "channel_failed") testResult = { ok: false, text: `Test failed at ${now}: ${error.message}.` };
      else testResult = { ok: false, text: `The request failed: ${(error && error.code) || "network_error"}.` };
    } finally {
      btn.removeAttribute("aria-busy");
    }
    paint();
  }

  function usedByCard(c) {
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

  function deliveryCard(c) {
    const card = el("section", { class: "panel ws-card" }, el("header", { class: "panel__head" }, el("h2", { class: "panel__title", text: "Delivery" })));
    const body = el("div", { class: "ws-card__body card__body--stack" });
    card.append(body);
    if (S.channels.alerting && S.channels.alerting.reason === "state_unavailable") {
      body.append(el("p", { class: "muted-note", text: "Unknown: the sends are in the alert state database, which does not answer." }));
      return card;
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
    // The strip of the last 20 sends: the oldest at the left, "now" at the right; a cell with no row is empty.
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
        tbody.append(el("tr", {}, el("td", { text: utcText(Date.parse(f.ended_at), "mdhm") }),
          el("td", {}, el("b", { text: f.word || "-" }), " ", el("code", { text: f.uid || "" }), f.title ? el("span", { text: ` ${f.title}` }) : null),
          el("td", { text: f.detail || "" })));
      }
      table.append(tbody);
      body.append(el("div", { class: "tbl-x" }, table));
    } else body.append(el("p", { class: "muted-note", text: failures ? "No failure in the kept rows." : "…" }));
    return card;
  }

  function paint() {
    if (destroyed || dest.holdPaint()) return;
    const c = channel();
    clear(root);
    if (!c) return;
    const t = channelType(c.type);
    const v = dest.view();
    const test = button("Send a test", { class: "btn btn--sm", dataset: { testid: "channel-test" } }, "send", { size: "sm" });
    tooltip(test, c.type === "portal" ? "Sends a real TEST message: the phones of the group get it" : "Sends a real TEST message");
    test.addEventListener("click", () => {
      if (test.getAttribute("aria-disabled") !== "true") sendTest(test);
    });
    const acts = el("div", { class: "ws__acts" }, test);
    // A choice that is not saved, or no choice, turns the test off. The reason shows at the left of the button (30a.18).
    if (v && v.why) {
      const why = uniqueId("dch-why");
      test.setAttribute("aria-disabled", "true");
      test.setAttribute("aria-describedby", why);
      acts.prepend(el("span", { class: "dch-why", id: why, text: v.why }));
    }
    const title = el("div", { class: "ws__title" }, chanMark(S, name, true), el("h1", { class: "ch-title", text: name }), badge(t.word), c.label ? el("span", { class: "muted-note", text: c.label }) : null, acts);
    root.append(title);
    if (v) root.append(dest.line());
    if (testResult) root.append(el("p", { class: `chan-test chan-test--${testResult.ok ? "ok" : "bad"}`, role: "status", text: testResult.text }));
    if (v) root.append(dest.card());
    root.append(el("div", { class: "ws__cols" }, usedByCard(c), deliveryCard(c)));
  }

  async function loadSends() {
    try {
      const [last, failed] = await Promise.all([A.channelSends(name, { limit: 20 }), A.channelSends(name, { limit: 10, result: "failed" })]);
      sends = last.items || [];
      failures = failed.items || [];
    } catch (error) {
      sends = [];
      failures = [];
    }
    paint();
  }

  paint();
  loadSends();
  return {
    el: root,
    refresh: () => {
      paint();
      loadSends();
    },
    destroy() {
      destroyed = true;
      dest.destroy();
    },
  };
}

