// The items of a step of the escalation (22.2, 30a.12c, 30a.18a): a fixed channel as a chip, a destination of a bot as a row, the inline area "Add a
// destination" with its two steps (the bot, then the picker of the places), the gone state of a destination and the test of an item. The options pane
// (options.js) mounts one field of items for each step. The module loads with the builder, with import() only (30a.1 rule 4).
//
// A step item is a text (a fixed channel) or an object `{ channel, to, label }` (a destination of a bot). The page never writes a text item that
// names a bot (22.2 rule 8): the area offers the fixed channels as text and the bots through the picker.
//
//   const dests = createDestinations({ api, channels, draft, onGone });   // one for each builder
//   dests.field(ctx, k)       // the field of the step k; call dests.reset() before each new draw of the options pane
//   dests.load()              // reads the places of the bots of the draft and the failed sends, for the gone state
//   dests.goneCount()         // the count of the destinations that are gone
//   dests.destroy()

import { button, clear, el, icon, uniqueId } from "../ui.js";
import { iconBtn, setInactive } from "../editor/forms/controls.js";
import { LIMITS, addItem, destinationItem, holdsDestination, isDestination, itemKey, itemName, removeItem, stepItems, stepOfItem, testBody } from "./builder_model.js";
import { pathParts, testResult } from "./bot.js";
import { createPicker, createTargetSource, guildChannels } from "./picker.js";

/** The icon of a channel type (28.1, 30a.21). */
export const TYPE_ICONS = { telegram: "send", discord: "message", portal: "shield-check", webhook: "link", email: "mail" };
const TYPE_WORDS = { telegram: "Telegram", discord: "Discord", portal: "Portal", webhook: "Webhook", email: "Email" };

/** The reason that a destination cannot be chosen without the right (30a.12c). The text has an -ing word, so the spec keeps it as it is. */
export const NO_CHANNEL_WRITE = "Choosing a Discord or Telegram destination needs alert.channel.write.";
/** The text of a test that runs (30a.12c, 30a.21). */
export const SENDING_TEST = "Sending a test…";
/** The line of a gone destination (30a.12c, 30a.21). */
export const GONE_TEXTS = Object.freeze({
  discord: "This Discord channel is gone or the bot lost access. Choose another channel.",
  telegram: "This chat is gone or the bot lost access. Choose another chat.",
});
const GONE_ACTIONS = Object.freeze({ discord: "Choose another channel", telegram: "Choose another chat" });

// --- pure functions ---------------------------------------------------------------------------------------------------------------------

/** The ids of the places in an answer of the targets (30.17): the channels of the servers of a Discord bot, or the chats of a Telegram bot. */
export function targetIds(answer) {
  if (!answer || typeof answer !== "object") return new Set();
  if (answer.kind === "telegram") return new Set((Array.isArray(answer.chats) ? answer.chats : []).map((c) => String(c.id)));
  return new Set((Array.isArray(answer.guilds) ? answer.guilds : []).flatMap((g) => guildChannels(g).map((c) => String(c.id))));
}

/**
 * True when a destination is gone (30a.12c): the list that the page read has no such id, or the newest failed send of the destination has the class
 * `destination_gone`. `answer` is the answer of the targets, or null when the page read none. `failed` is the list of `GET /api/channels/{name}/sends`
 * with `result=failed` (newest first), or null. The class is the first word of the delivery text `detail` (28.9 rule 8).
 */
export function isGone(item, { answer = null, failed = null } = {}) {
  if (!isDestination(item) || typeof item.to !== "string") return false;
  // A Telegram list that Hune read in part (`partial`) proves nothing about an id that it lacks.
  if (answer && answer.partial !== true && !targetIds(answer).has(item.to)) return true;
  const newest = (Array.isArray(failed) ? failed : []).find((s) => s && s.destination && s.destination.to === item.to);
  return Boolean(newest && typeof newest.detail === "string" && /^destination_gone\b/.test(newest.detail));
}

/** The text of the row of a destination: the last part of the label (bold), and the rest of the path with the bot (grey), as `{ main, rest }`. */
export function rowParts(item, botLabel) {
  const label = typeof item.label === "string" && item.label !== "" ? item.label : item.to;
  const parts = pathParts(label, botLabel);
  const main = parts.length ? parts[parts.length - 1] : String(item.to);
  const path = parts.slice(0, -1).join(" › ");
  return { main, rest: `${path ? `${path} · ` : ""}via ${botLabel || item.channel}` };
}

// --- the controller -----------------------------------------------------------------------------------------------------------------------

/**
 * The state that the builder keeps for the items of the steps. `api` has `testChannel` and `channelSends`, and the sources have `api.channelTargets`
 * through `createTargetSource`. `channels()` is the answer of `GET /api/channels` (items). `draft()` gives the draft. `repaint()` asks the builder to draw
 * the options pane again after a read that ended.
 */
export function createDestinations({ api, channels, draft, onGone = () => {}, now = () => Date.now() }) {
  const sources = new Map();
  const sends = new Map();
  const areas = new Map();
  const tests = new Map();
  const painters = new Set();
  let destroyed = false;

  // A read that ends changes the gone state only, so the rows draw again and the area stays as it is.
  const repaint = () => {
    for (const paint of [...painters]) paint();
    onGone();
  };

  const channelOf = (name) => channels().find((c) => c.name === name) || null;
  const botLabel = (name) => {
    const c = channelOf(name);
    return c && c.label ? c.label : name;
  };

  // One source for each bot for the whole page (30a.18a): the area, the picker of each step and the gone state share its one read.
  function source(name) {
    if (!sources.has(name)) {
      const s = createTargetSource(name, { now });
      s.subscribe(() => {
        if (!destroyed && s.state().status !== "loading") repaint();
      });
      sources.set(name, s);
    }
    return sources.get(name);
  }

  const goneOf = (item) => {
    if (!isDestination(item)) return false;
    const src = sources.get(item.channel);
    const answer = src && src.state().status === "ok" ? src.state().answer : null;
    return isGone(item, { answer, failed: sends.get(item.channel) || null });
  };

  const items = () => (Array.isArray(draft().notify) ? draft().notify : []).flatMap((s, k) => stepItems(draft(), k).map((item, j) => ({ item, k, j })));

  return {
    source,
    goneOf,
    /** Forgets the painters of the fields of the last draw, and the pickers of the open areas. The builder calls it before it draws the options pane again. */
    reset() {
      painters.clear();
      for (const a of areas.values()) {
        if (a.picker) a.picker.destroy();
        a.picker = null;
      }
    },
    /** The count of the destinations that are gone, for the chip of the toolbar (30a.12c). */
    goneCount: () => items().filter(({ item }) => goneOf(item)).length,
    /** The reads at the open of the alert: the places of each bot of the draft (`writable` bots only) and its failed sends (`channel.notify`). */
    async load() {
      const bots = [...new Set(items().filter(({ item }) => isDestination(item)).map(({ item }) => item.channel))];
      await Promise.all(bots.map(async (name) => {
        const c = channelOf(name);
        if (!c) return;
        // The picker routes need `alert.channel.write`: a reader without it makes no request to them (30a.12c).
        if (c.writable === true && source(name).state().status === "idle") source(name).load();
        if (sends.has(name)) return;
        try {
          const answer = await api.channelSends(name, { limit: 100, result: "failed" });
          if (!destroyed) sends.set(name, Array.isArray(answer.items) ? answer.items : []);
        } catch (error) {
          // The page shows no gone state from the sends of a channel that it cannot read.
        }
      }));
      if (!destroyed) repaint();
    },
    destroy() {
      destroyed = true;
      for (const s of sources.values()) s.destroy();
      sources.clear();
    },
    /** The field of the items of the step `k` (30a.12c). `ctx` is the context of the builder. */
    field(ctx, k) {
      return stepField({ ctx, k, api, channels, channelOf, source, goneOf, areas, tests, draft, now, painters });
    },
  };
}

// --- the field of a step ------------------------------------------------------------------------------------------------------------------

function stepField({ ctx, k, api, channels, channelOf, source, goneOf, areas, tests, draft, now, painters }) {
  const n = k + 1;
  const readOnly = ctx.readOnly;
  const root = el("div", { class: "field ab-items", dataset: { testid: `alert-step-${n}-channels` } });
  const list = el("ul", { class: "dests", "aria-label": `Items of step ${n}`, dataset: { testid: `alert-destinations-${n}` } });
  const msg = el("p", { class: "ab-msg", id: uniqueId("ab-msg"), hidden: true });
  const slot = el("div", { class: "ab-items__area" });
  const items = () => stepItems(draft(), k);
  const full = () => items().length >= LIMITS.channels;

  const addButton = el("button", { type: "button", class: "btn btn--sm", "aria-expanded": "false", dataset: { testid: `alert-add-destination-${n}`, focus: `add-destination-${n}` } },
    icon("plus", 16), el("span", { class: "btn__label", text: "Add a destination" }));
  setInactive(addButton, full(), "8 items at most");

  // --- the test of an item (28.10, 30a.12c) ---
  async function runTest(item, key) {
    const t = tests.get(key);
    if (t && t.busy) return;
    const body = testBody(draft(), item);
    const name = itemName(item);
    const c = channelOf(name);
    const label = typeof item === "string" ? (c && c.label) || name : item.label || item.to;
    if (body === null) {
      tests.set(key, { busy: false, result: { tone: "error", text: "Write a title for the alert first: the test uses it.", wait: null } });
      paintRows();
      return;
    }
    tests.set(key, { busy: true, result: { tone: "info", text: SENDING_TEST, wait: null } });
    paintRows();
    let result;
    try {
      result = testResult({ answer: await api.testChannel(name, body), label, now: now() });
    } catch (error) {
      result = error && error.code === "alerting_unavailable" ? { tone: "error", text: "The alert state database does not answer. Try again.", wait: null } : testResult({ error });
    }
    tests.set(key, { busy: false, result, at: now() });
    paintRows();
  }

  const resultChip = (key) => {
    const t = tests.get(key);
    if (!t || !t.result) return null;
    const tone = t.result.tone === "info" ? null : t.result.tone;
    return el("span", { class: "ab-chip tst", role: "status", "data-tone": tone, dataset: { testid: "alert-test-result" } },
      icon(t.busy ? "spinner" : tone === "ok" ? "check" : tone === "warn" ? "clock" : "warning", 14), el("span", { text: t.result.text }));
  };

  const testButton = (item, key, j, labelText) => {
    const name = itemName(item);
    const known = Boolean(channelOf(name));
    const t = tests.get(key);
    const b = iconBtn(`Send a test to ${labelText}`, "send", () => {
      if (b.getAttribute("aria-disabled") === "true") return;
      runTest(item, key);
    }, { testid: `alert-test-${n}-${j}`, tooltip: known ? "Send a test. Needs channel.notify." : `${name}: you have no channel.notify on it` });
    b.dataset.focus = `test-${n}-${j}`;
    if (!known || (t && t.busy)) b.setAttribute("aria-disabled", "true");
    if (t && t.busy) b.setAttribute("aria-busy", "true");
    return b;
  };

  // --- the rows ---
  function chipRow(item, j) {
    const name = item;
    const c = channelOf(name);
    const key = itemKey(item);
    const text = el("span", { class: "tags__text", text: name });
    const chip = el("span", { class: "tags__chip", dataset: { testid: `alert-step-${n}-channels-${j}` } }, text);
    if (!c) {
      const unknown = ctx.unknownChannels().includes(name);
      chip.classList.add(unknown ? "ab-chip--unknown" : "ab-chip--hidden");
      chip.prepend(icon(unknown ? "warning" : "link", 14));
      chip.setAttribute("data-tooltip", unknown ? `${name}: not in hune.hcl` : `${name}: you have no channel.notify on it`);
    } else {
      chip.prepend(icon(c.locked ? "lock" : TYPE_ICONS[c.type] || "link", 14));
      if (c.label && c.label !== name) chip.append(el("span", { class: "tch__lab", text: c.label }));
      const last = c.last_send;
      if (last && last.result === "failed") {
        chip.append(el("span", { class: "ab-chip__warn", tabindex: "0", "aria-label": `The last send failed: ${last.detail}`, "data-tooltip": `The last send failed: ${last.detail}` }, icon("warning", 14)));
      }
      if (c.locked) chip.setAttribute("title", "Fixed by the configuration file. The author cannot change it.");
    }
    if (!readOnly) {
      chip.append(testButton(item, key, j, name), iconBtn(`Remove ${name} from step ${n}`, "close", () => remove(j), { testid: `alert-step-${n}-channels-${j}-remove` }));
    }
    const li = el("li", { class: "tch", dataset: { testid: `alert-item-${n}-${j}` } }, chip);
    const res = resultChip(key);
    if (res) li.append(el("div", { class: "tch__res" }, res));
    return li;
  }

  function destRow(item, j) {
    const key = itemKey(item);
    const c = channelOf(item.channel);
    const type = c ? c.type : null;
    const gone = goneOf(item);
    const { main, rest } = rowParts(item, c ? c.label : item.channel);
    const ic = el("span", { class: `dest__ic dest__ic--${type === "discord" || type === "telegram" ? type : "other"}`, "aria-hidden": "true" }, icon(TYPE_ICONS[type] || "message", 14));
    const text = el("span", { class: "dest__p" }, el("b", { text: main }), " ", el("span", { class: "dest__via", text: rest }));
    const label = item.label || item.to;
    const li = el("li", { class: `dest${gone ? " dest--gone" : ""}`, dataset: { testid: `alert-item-${n}-${j}`, gone: gone ? "true" : "false" } });
    if (readOnly) {
      li.className = "dtx";
      li.append(ic, text);
      return li;
    }
    const acts = el("span", { class: "dest__acts" }, testButton(item, key, j, label), iconBtn(`Remove ${label} from step ${n}`, "close", () => remove(j), { testid: `alert-step-${n}-channels-${j}-remove` }));
    li.append(el("div", { class: "dest__main" }, ic, text, acts));
    const res = resultChip(key);
    if (res) li.append(el("div", { class: "dest__res2" }, res));
    if (gone) {
      const kind = type === "telegram" ? "telegram" : "discord";
      const again = button(GONE_ACTIONS[kind], { dataset: { testid: `alert-gone-choose-${n}-${j}` }, on: { click: () => openArea({ bot: item.channel, replace: j }) } }, null, { size: "sm" });
      if (!c || c.writable !== true) setInactive(again, true, NO_CHANNEL_WRITE);
      li.append(el("div", { class: "dest__why", role: "status" }, icon("error", 16), el("span", { text: GONE_TEXTS[kind] }), again));
    }
    return li;
  }

  function paintRows() {
    const focusKey = document.activeElement && root.contains(document.activeElement) ? document.activeElement.dataset.focus : null;
    list.replaceChildren(...items().map((item, j) => {
      const li = isDestination(item) ? destRow(item, j) : typeof item === "string" ? chipRow(item, j) : el("li", { class: "tch" }, el("span", { class: "tags__chip ab-chip--unknown", text: "Not valid" }));
      // The place of the item shows its problems (30a.13): the dashed or red edge and one line under the row.
      const line = el("p", { class: "ab-msg", id: uniqueId("ab-msg"), hidden: true });
      li.append(line);
      ctx.register(`step/${k}/item/${j}`, li, line);
      return li;
    }));
    if (focusKey) {
      const target = [...root.querySelectorAll("[data-focus]")].find((x) => x.dataset.focus === focusKey);
      if (target) target.focus();
    }
    if (ready) ctx.paintProblems();
  }

  function remove(j) {
    ctx.scope.flush();
    ctx.change((d) => removeItem(d, k, j), { redraw: true, focus: `add-destination-${n}` });
  }

  // --- the area "Add a destination" (30a.12c, 30a.18a) ---
  function openArea(state) {
    areas.set(k, { ...state });
    paintArea();
    const target = slot.querySelector("[role=radio][aria-checked=true]") || slot.querySelector("[role=radio]:not([aria-disabled=true])");
    if (target) target.focus();
  }

  function closeArea(refocus = true) {
    const a = areas.get(k);
    if (a && a.picker) a.picker.destroy();
    areas.delete(k);
    paintArea();
    if (refocus) addButton.focus();
  }

  function add(item, replace = null) {
    ctx.scope.flush();
    areas.delete(k);
    ctx.change((d) => {
      const base = replace === null ? d : removeItem(d, k, replace);
      return addItem(base, k, item);
    }, { redraw: true, focus: `add-destination-${n}` });
  }

  function radio({ iconName, type, title, sub, hint, on, off, lock, testid, name }) {
    const node = el("div", { class: `snd snd--a${on ? " is-on" : ""}${off ? " snd--off" : ""}`, role: "radio", tabindex: off ? "-1" : "0", "aria-checked": String(Boolean(on)), "aria-disabled": off ? "true" : null, dataset: { testid, name } },
      el("span", { class: "snd__dot" }), el("span", { class: `dest__ic dest__ic--${type === "discord" || type === "telegram" ? type : "other"}`, "aria-hidden": "true" }, icon(iconName, 14)),
      el("span", { class: "snd__t" }, el("b", { text: title }), el("span", { class: "snd__sub", text: sub })),
      ...(hint ? [el("span", { class: "snd__h" }, ...(lock ? [icon("lock", 12)] : []), hint)] : []));
    return node;
  }

  function paintArea() {
    const a = areas.get(k);
    clear(slot);
    addButton.setAttribute("aria-expanded", String(Boolean(a)));
    if (!a) return;
    if (a.picker) {
      a.picker.destroy();
      a.picker = null;
    }
    const all = channels();
    const bots = all.filter((c) => c.role === "bot");
    const fixed = all.filter((c) => c.role === "fixed");
    const selected = a.bot ? channelOf(a.bot) : null;
    const anyLocked = bots.some((c) => c.writable !== true);
    const group = (title, nodes) => el("div", { class: "snds__g", role: "group", "aria-label": title }, el("span", { class: "snds__gl", text: title }), ...nodes);
    const botNodes = bots.map((c) => {
      const off = c.writable !== true;
      const node = radio({ iconName: TYPE_ICONS[c.type] || "message", type: c.type, title: c.label || c.name, sub: TYPE_WORDS[c.type] || c.type, hint: off ? "Locked" : null, lock: off, on: !off && selected && selected.name === c.name, off, testid: "alert-add-bot", name: c.name });
      if (!off) {
        node.addEventListener("click", () => openArea({ bot: c.name, replace: a.replace ?? null }));
        node.addEventListener("keydown", (e) => radioKey(e, node, () => openArea({ bot: c.name, replace: a.replace ?? null })));
      } else node.setAttribute("data-tooltip", NO_CHANNEL_WRITE);
      return node;
    });
    const fixedNodes = fixed.map((c) => {
      const at = stepOfItem(draft(), c.name);
      const off = at >= 0;
      const hint = off ? (at === k ? "Added" : `In step ${at + 1}`) : "Adds at once";
      const node = radio({ iconName: c.locked ? "lock" : TYPE_ICONS[c.type] || "link", type: c.type, title: c.name, sub: c.locked ? `${TYPE_WORDS[c.type] || c.type}, fixed to ${c.label || c.name}` : c.label && c.label !== c.name ? `${TYPE_WORDS[c.type] || c.type}, ${c.label}` : TYPE_WORDS[c.type] || c.type,
        hint, off, lock: false, on: false, testid: "alert-add-channel", name: c.name });
      if (!off) {
        node.addEventListener("click", () => add(c.name));
        node.addEventListener("keydown", (e) => radioKey(e, node, () => add(c.name)));
      }
      return node;
    });
    const groups = [];
    if (bots.length) groups.push(group("Bots", botNodes));
    groups.push(group("Channels", fixedNodes));
    const radios = el("div", { class: "snds", role: "radiogroup", "aria-label": "Bot", dataset: { testid: "alert-add-step1" } }, ...groups);
    const lock = anyLocked ? el("p", { class: "adest__lock", dataset: { testid: "alert-add-lock" } }, icon("lock", 16), el("span", { text: NO_CHANNEL_WRITE })) : null;
    const will = el("p", { class: "adest__will", "aria-live": "polite", dataset: { testid: "alert-add-will" } });
    const use = el("button", { type: "button", class: "btn btn--primary btn--sm", "aria-disabled": "true", dataset: { testid: "alert-add-use" } }, "Use this channel");
    const cancel = button("Cancel", { dataset: { testid: "alert-add-cancel" }, on: { click: () => closeArea() } }, null, { size: "sm" });
    const head = el("div", { class: "adest__head" }, el("b", { text: "Add a destination" }), iconBtn("Cancel", "close", () => closeArea(), { testid: "alert-add-close" }));
    const area = el("section", { class: "adest", "aria-label": `Add a destination to step ${n}`, dataset: { testid: `alert-add-area-${n}` } }, head, ...(lock ? [lock] : []),
      el("span", { class: "adest__lab" }, el("i", { class: "adest__n", text: "1" }), "Bot"), radios);
    area.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        closeArea();
      }
    });
    if (selected && selected.writable === true && (selected.type === "discord" || selected.type === "telegram")) {
      const type = selected.type;
      area.append(el("span", { class: "adest__lab" }, el("i", { class: "adest__n", text: "2" }), type === "telegram" ? "Chat" : "Server, category and channel"));
      const picker = createPicker({ source: source(selected.name), type, mini: true, now,
        added: (id) => holdsDestination(draft(), selected.name, String(id)),
        onPick: () => paintWill(), onEscape: () => closeArea() });
      a.picker = picker;
      area.append(picker.el);
    }
    area.append(el("div", { class: "adest__foot" }, will, el("div", { class: "adest__btns" }, use, cancel)));
    function paintWill() {
      const t = a.picker ? a.picker.chosen() : null;
      clear(will);
      if (t) {
        const parts = pathParts(t.label, selected ? selected.label : null);
        will.append("Will add: ", el("b", { text: parts.length ? parts[parts.length - 1] : t.id }), ` · via ${selected ? selected.label || selected.name : ""}`);
      } else will.textContent = selected && selected.writable === true ? "Choose a place for the messages." : "Choose a bot, or a channel that adds at once.";
      use.setAttribute("aria-disabled", t ? "false" : "true");
    }
    use.addEventListener("click", () => {
      const t = a.picker ? a.picker.chosen() : null;
      if (!t || use.getAttribute("aria-disabled") === "true") return;
      add(destinationItem(selected.name, t), a.replace ?? null);
    });
    paintWill();
    slot.append(area);
  }

  addButton.addEventListener("click", () => {
    if (full()) return ctx.notice("A step has 8 items at most.");
    if (areas.has(k)) return closeArea();
    return openArea({ bot: null, replace: null });
  });
  addButton.hidden = readOnly;

  root.append(el("span", { class: "field__label", text: "Destinations" }), list, addButton, slot, msg);
  ctx.register(`step/${k}/channels`, addButton.hidden ? list : addButton, msg);
  let ready = false;
  paintRows();
  ready = true;
  painters.add(paintRows);
  if (areas.has(k)) paintArea();
  return root;
}

// The keys of a radio of the area: Enter or Space picks, Down and Up move to the next radio that is active.
function radioKey(event, node, pick) {
  if (event.key === "Enter" || event.key === " ") {
    event.preventDefault();
    pick();
  } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
    event.preventDefault();
    const all = [...node.closest("[role=radiogroup]").querySelectorAll("[role=radio]:not([aria-disabled=true])")];
    const next = all[(all.indexOf(node) + (event.key === "ArrowDown" ? 1 : -1) + all.length) % all.length];
    if (next) next.focus();
  }
}

