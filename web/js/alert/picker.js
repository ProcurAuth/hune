// The picker of a destination (30a.18a): the inline area where a person chooses where a bot sends. The page of a bot (30a.18) and the step of an alert
// (30a.12c) both mount it. It never opens as a side panel or a dialog. The names come from Discord and Telegram, so the code sets them with
// textContent only (9.1). The Discord and Telegram palettes (the rules ".dp" and ".tp") show inside the picker only.
//
// The module has two parts. The pure functions (counts, filter, texts of the states and of the errors) have no DOM access. The view makes the DOM.
//
//   const source = createTargetSource(name);            // one read of the list; `source.load()` reads again
//   const picker = createPicker({ source, type, onPick, added, onEscape });
//   parent.append(picker.el);                           // the picker reads the list when it opens, if the source has not read it
//   picker.chosen();                                    // the target that the person picked: { id, label, ... } or null
//   picker.destroy();                                   // stops the timer and the requests
//
// A target has `id`, `label` and `kind` ("discord" or "telegram"). A Discord target also has `name`, `guild` and `category`. A Telegram target has
// `title`, `chat_type` and `username`. `targetName(target)` gives the short name for a button: "#<channel>" or the title of the chat.

import { button, clear, el, icon, uniqueId } from "../ui.js";
import * as A from "./api.js";
import { age } from "./model.js";

/** The word of each service. */
export const SERVICE_WORD = Object.freeze({ discord: "Discord", telegram: "Telegram" });
/** The most characters of the text of a find (26.2, `FIND_QUERY_MAX`). */
export const FIND_QUERY_MAX = 64;

const TYPE_WORDS = Object.freeze({ channel: "Channel", group: "Group", supergroup: "Supergroup", private: "Private chat" });
const REASON_TEXTS = Object.freeze({
  no_post_right: "The bot is not admin with Post messages",
  restricted: "The bot is restricted from sending",
  not_member: "The bot is not a member of this chat",
});
const NETWORK_CLASSES = new Set(["dns", "connect", "tls"]);

const arr = (v) => (Array.isArray(v) ? v : []);
/** The first descendant of `parent` whose `data-key` is `key`: the keys are free text, so no selector holds them. */
const byKey = (parent, key) => (parent && key ? [...parent.querySelectorAll("[data-key]")].find((n) => n.dataset.key === key) || null : null);
/** The `data-key` of the node that has the focus, when it is inside `parent`. */
const focusKey = (parent) => (parent && document.activeElement && parent.contains(document.activeElement) ? document.activeElement.dataset.key || null : null);
const plural = (n, one, many) => (n === 1 ? one : many);

// --- pure functions ---------------------------------------------------------------------------------------------------------------------

/** The initials of a name: the first letter of two words, or the first two letters of one word. An empty name gives "?". */
export function initials(name) {
  const words = [...String(name ?? "").trim()].length ? String(name).trim().split(/[\s\-_.]+/).filter(Boolean) : [];
  if (!words.length) return "?";
  const letters = words.length > 1 ? [words[0], words[1]].map((w) => [...w][0]) : [...words[0]].slice(0, 2);
  return letters.join("").toUpperCase();
}

/** A hue from 0 to 359 for the avatar of a name: the same text gives the same hue. */
export function hueOf(text) {
  let h = 0;
  for (const ch of String(text ?? "")) h = (h * 31 + ch.codePointAt(0)) % 360;
  return h;
}

/** The kept channels of a Discord guild: the loose ones and the ones of its categories. */
export function guildChannels(guild) {
  return [...arr(guild && guild.channels), ...arr(guild && guild.categories).flatMap((c) => arr(c.channels))];
}

/** The counts of a Discord guild: `usable` (the kept channels) and `total` (the kept channels and the `hidden` ones, 30.17). */
export function guildCounts(guild) {
  const usable = guildChannels(guild).length;
  const hidden = Number.isInteger(guild && guild.hidden) && guild.hidden > 0 ? guild.hidden : 0;
  return { usable, total: usable + hidden };
}

/** The counts of an answer of the targets: `servers`, `usable` and `total` for Discord, `usable` and `total` for Telegram (30a.18). */
export function answerCounts(answer) {
  if (answer && answer.kind === "telegram") {
    const chats = arr(answer.chats);
    return { servers: 0, usable: chats.filter((c) => c.can_post === true).length, total: chats.length };
  }
  const guilds = arr(answer && answer.guilds);
  return guilds.reduce((sum, g) => {
    const c = guildCounts(g);
    return { servers: sum.servers + 1, usable: sum.usable + c.usable, total: sum.total + c.total };
  }, { servers: 0, usable: 0, total: 0 });
}

/** The text of a filter box as the page matches it: no case, no space at the ends, and a first "#" does not count (30a.18a). */
export function filterText(text) {
  return String(text ?? "").trim().replace(/^#/, "").toLowerCase();
}

/** One guild after a filter: the loose channels and the categories that hold a match, and the count of the matches. An empty text keeps all. */
export function filterGuild(guild, text) {
  const q = filterText(text);
  const loose = arr(guild && guild.channels);
  const categories = arr(guild && guild.categories);
  if (!q) return { channels: loose, categories, count: guildChannels(guild).length };
  const has = (c) => String(c.name ?? "").toLowerCase().includes(q);
  const kept = categories.map((c) => ({ ...c, channels: arr(c.channels).filter(has) })).filter((c) => c.channels.length);
  const channels = loose.filter(has);
  return { channels, categories: kept, count: channels.length + kept.reduce((n, c) => n + c.channels.length, 0) };
}

/** The guilds of an answer with a filter applied: each guild keeps its place and its id, so the same name in two servers shows in the two (30a.18a). */
export function filterGuilds(guilds, text) {
  return arr(guilds).map((g) => ({ ...g, ...filterGuild(g, text) }));
}

/** The chats that hold the text in the title, in the `@name` or in the id (no case). An empty text keeps all, in the same order. */
export function filterChats(chats, text) {
  const q = String(text ?? "").trim().replace(/^@/, "").toLowerCase();
  if (!q) return arr(chats);
  return arr(chats).filter((c) => [c.title, c.username, c.id].some((v) => typeof v === "string" && v.toLowerCase().includes(q)));
}

/** The word of a chat type (30a.18a): "Channel", "Group", "Supergroup" or "Private chat". */
export function typeWord(type) {
  return Object.hasOwn(TYPE_WORDS, type) ? TYPE_WORDS[type] : String(type ?? "");
}

/** The text of the reason that a chat cannot be chosen (28.6 rule 15). */
export function reasonText(reason) {
  return Object.hasOwn(REASON_TEXTS, reason) ? REASON_TEXTS[reason] : "The bot cannot post here";
}

/**
 * The state of an answer with no list to show (30a.18a): `{ level, head, text }` or null. `text` is a list of strings and `{ code }` parts.
 * `answer` is the answer of the targets. A Discord answer with servers and no kept channel has `empty` = `no_channel`.
 */
export function emptyState(answer) {
  const empty = answer && answer.empty;
  if (empty === "no_guilds") return { level: "info", head: "The bot is in no server.", text: ["Invite the bot with the scope ", { code: "bot" }, ", then reload."] };
  if (empty === "no_channel") {
    const n = arr(answer.guilds).length;
    return { level: "warning", head: `${n} ${plural(n, "server", "servers")}, no usable channel.`,
      text: ["The bot cannot send. No text or announcement channel where the bot has ", { code: "View Channel" }, " and ", { code: "Send Messages" }, ". Give these rights in a channel, then reload."] };
  }
  if (empty === "no_updates") {
    return { level: "info", head: "No chat seen in the last 24 hours.", text: ["Send a message in the chat, then reload. Or find the chat by @name or id."] };
  }
  return null;
}

/** The seconds to wait after a `503 server_busy`: the `Retry-After` of the error (a text of digits), rounded up, or 1 when the error has none. */
export function retrySeconds(error) {
  const n = Number(error && error.extra && error.extra.retry_after);
  return Number.isFinite(n) && n > 0 ? Math.ceil(n) : 1;
}

/** The plain text of a state: its head, then its text with the code parts as they are. */
export function stateText(s) {
  const body = arr(s.text).map((p) => (typeof p === "string" ? p : p.code)).join("");
  return body ? `${s.head} ${body}` : s.head;
}

/** The detail of a failed read: the class, the status and the remote code (30a.18a). */
function failureDetail(extra) {
  const parts = [`class ${extra.reason || "unknown"}`];
  if (Number.isFinite(extra.status)) parts.push(`status ${extra.status}`);
  if (extra.remote_code !== null && extra.remote_code !== undefined) parts.push(`code ${extra.remote_code}`);
  return parts.join(", ");
}

/**
 * The state of a failed read (30a.18a): `{ level, head, text, wait }`. `level` is `error` for a refused token, else `warning`. `wait` is the
 * seconds of `Retry-After` for `server_busy`, else null. `error` has `code` and `extra` (`reason`, `status`, `remote_code`, `retry_after`).
 */
export function readError(error, type) {
  const service = SERVICE_WORD[type] || "The service";
  const code = error && error.code;
  const extra = (error && error.extra) || {};
  if (code === "server_busy") {
    const wait = retrySeconds(error);
    return { level: "warning", head: "Cannot load the list.", text: [`${service} reads need a pause. Wait ${wait} s, then retry.`], wait };
  }
  if (code === "alerting_unavailable") return { level: "warning", head: "Cannot load the list.", text: ["The alert state database does not answer."], wait: null };
  if (code === "forbidden") return { level: "warning", head: "Cannot load the list.", text: ["The list needs alert.channel.write."], wait: null };
  if (code === "target_fixed") return { level: "warning", head: "Cannot load the list.", text: ["The configuration file fixes the target of this bot."], wait: null };
  if (code === "channel_failed") {
    if (extra.status === 401) {
      return { level: "error", head: `${service} refused the bot token (401).`, wait: null,
        text: ["Ask the operator to check the token of the block in the configuration file. Hune does not show the token."] };
    }
    if (extra.reason === "updates_unavailable") {
      return { level: "warning", head: `${service} gives no list for this bot: it has a webhook, or another program reads its updates.`, text: ["Find the chat by @name or id."], wait: null, updates: true };
    }
    if (extra.reason === "too_large") return { level: "warning", head: "The list is too large to read.", text: [], wait: null };
    if (NETWORK_CLASSES.has(extra.reason)) return { level: "warning", head: `Hune cannot reach ${service}.`, text: [failureDetail(extra)], wait: null };
    return { level: "warning", head: "Cannot load the list.", text: [`${failureDetail(extra)}.`], wait: null };
  }
  return { level: "warning", head: "Cannot load the list.", text: [`The request failed: ${code || "network_error"}.`], wait: null };
}

/** The text of the age of a read (30a.18a): "Read from Discord 12 s ago", or null when nothing was read. */
export function readAgeText(readAt, now, type) {
  if (!Number.isFinite(readAt)) return null;
  return `Read from ${SERVICE_WORD[type] || "the service"} ${age(now - readAt)} ago`;
}

/** The name of a target for a button: "#<channel>" for Discord, the title for Telegram. */
export function targetName(target) {
  if (!target) return "";
  return target.kind === "discord" ? `#${target.name}` : String(target.title ?? target.label ?? "");
}

// --- the source of a list -------------------------------------------------------------------------------------------------------------

/**
 * One read of the list of a bot (30.17). The state is `{ status, answer, error, readAt, busyUntil }`. `status` is `idle`, `loading`, `ok` or
 * `error`. A failed read keeps the answer of the read before. `load()` reads and `find(q)` finds one Telegram chat. A caller that needs the list
 * in two places (the state line and the picker of a bot page) gives the same source to both, so the page reads the route one time.
 */
export function createTargetSource(name, { now = () => Date.now() } = {}) {
  const listeners = new Set();
  const ctl = new AbortController();
  let state = { status: "idle", answer: null, error: null, readAt: null, busyUntil: null };
  let pending = null;
  let destroyed = false;
  const set = (next) => {
    state = { ...state, ...next };
    for (const fn of [...listeners]) fn(state);
  };
  return {
    state: () => state,
    subscribe(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    /** Reads the list. A read that runs gives its own promise. The promise never rejects: the state holds the error. */
    load() {
      if (pending) return pending;
      set({ status: "loading" });
      pending = A.channelTargets(name, ctl.signal).then((answer) => {
        set({ status: "ok", answer, error: null, readAt: now(), busyUntil: null });
      }, (error) => {
        if (destroyed || (error && error.code === "aborted")) return;
        const busy = error && error.code === "server_busy";
        const wait = busy ? retrySeconds(error) : 1;
        set({ status: "error", error, busyUntil: busy ? now() + wait * 1000 : null });
      }).finally(() => {
        pending = null;
      });
      return pending;
    },
    /** `GET .../targets/find?q=` (30.17). It gives the chat of the answer, or throws the error of the route. */
    async find(q) {
      return (await A.findChat(name, q, ctl.signal)).chat;
    },
    destroy() {
      destroyed = true;
      ctl.abort();
      listeners.clear();
    },
  };
}

// --- the view ---------------------------------------------------------------------------------------------------------------------------

/** The nodes of a list of texts and `{ code }` parts. */
const partsNodes = (parts) => arr(parts).map((p) => (typeof p === "string" ? p : el("code", { text: p.code })));

/**
 * Makes a picker. `source` is `createTargetSource(name)`. `type` is `discord` or `telegram`. `onPick(target)` runs at a pick. `added(id)` tells that the
 * caller already holds the id: the row shows "Added" and cannot be picked. `onEscape()` runs at Escape, so the caller closes its area and gives the
 * focus back to its button. `now()` gives the time in milliseconds.
 */
export function createPicker({ source, type, mini = false, onPick = () => {}, added = () => false, onEscape = () => {}, now = () => Date.now() }) {
  const word = SERVICE_WORD[type];
  const root = el("div", { class: `dpw${mini ? " dpw--wide" : ""}`, dataset: { testid: "picker", kind: type } });
  const mod = mini ? (type === "telegram" ? " tp--mini" : " dp--mini") : "";
  const ui = { server: null, query: "", collapsed: new Set(), chosen: null, found: [], find: { open: false, text: "", busy: false, error: null } };
  let refs = {};
  let destroyed = false;

  const state = () => source.state();
  const isAdded = (id) => Boolean(added(id));

  // --- the line above the panel: the age of the read and the button that reads again -------------------------------------------------------
  function waitLeft() {
    const until = state().busyUntil;
    return Number.isFinite(until) && until > now() ? Math.ceil((until - now()) / 1000) : 0;
  }

  function toolsNode() {
    const st = state();
    const reading = st.status === "loading";
    const line = el("span", { class: "dp-tools__age", dataset: { testid: "picker-age" } });
    if (reading) {
      const spin = icon("spinner", 14);
      spin.setAttribute("class", "icon icon--spin");
      line.append(spin, `Reading from ${word}…`);
    } else if (Number.isFinite(st.readAt)) line.append(icon("clock", 14), el("span", { text: readAgeText(st.readAt, now(), type) }));
    const wait = waitLeft();
    const off = reading || wait > 0;
    const label = wait > 0 ? `Wait ${wait} s` : "Reload the list";
    const btn = button(label, { "aria-disabled": off ? "true" : null, "aria-busy": reading ? "true" : null, dataset: { testid: "picker-reload", key: "reload" },
      on: { click: () => { if (!off) source.load(); } } }, "refresh", { size: "sm" });
    return el("div", { class: "dp-tools" }, line, btn);
  }

  // --- a row in the place of the list (empty states and errors) ----------------------------------------------------------------------------
  function stateRow(s, { retry = false, glyph = "info" } = {}) {
    const tone = s.level === "error" ? "error" : s.level === "warning" ? "warning" : "info";
    const body = el("span", { class: "srow__t" }, el("b", { text: s.head }), s.text && s.text.length ? " " : null, s.text && s.text.length ? el("span", {}, ...partsNodes(s.text)) : null);
    const row = el("div", { class: "srow", role: retry ? "alert" : "status", dataset: { testid: "picker-state", tone } },
      el("span", { class: "srow__ic" }, icon(tone === "error" ? "error" : tone === "warning" ? "warning" : glyph, 18)), body);
    if (retry) {
      const wait = waitLeft();
      row.append(el("span", { class: "srow__b" }, button(wait > 0 ? `Wait ${wait} s` : "Retry", { "aria-disabled": wait > 0 ? "true" : null, dataset: { testid: "picker-retry", key: "retry" },
        on: { click: () => { if (waitLeft() === 0) source.load(); } } }, null, { size: "sm" })));
    }
    return row;
  }

  const readingRow = () => el("div", { class: "srow", role: "status", "aria-busy": "true", dataset: { testid: "picker-state", tone: "info" } },
    el("span", { class: "srow__ic" }, icon("spinner", 18)), el("span", { class: "srow__t" }, el("b", { text: `Reading the list from ${word}…` })));

  // --- the pick ---------------------------------------------------------------------------------------------------------------------------------
  function pick(target) {
    if (isAdded(target.id)) return;
    ui.chosen = target;
    paintList();
    onPick(target);
  }

  // --- the Discord panel -------------------------------------------------------------------------------------------------------------------
  const guildsOf = () => arr(state().answer && state().answer.guilds);

  function currentGuild() {
    const guilds = guildsOf();
    if (!guilds.length) return null;
    let g = guilds.find((x) => x.id === ui.server);
    if (!g) {
      const holding = ui.chosen ? guilds.find((x) => guildChannels(x).some((c) => c.id === ui.chosen.id)) : null;
      g = holding || guilds.find((x) => guildChannels(x).length) || guilds[0];
      ui.server = g.id;
    }
    return g;
  }

  function chooseServer(id, refocus = false) {
    ui.server = id;
    paintList();
    if (refocus) byKey(refs.rail, `srv:${id}`)?.focus();
  }

  function railNode() {
    const guilds = guildsOf();
    const rail = el("div", { class: "dp__rail", role: "tablist", "aria-orientation": "vertical", "aria-label": "Servers" });
    refs.tabs = [];
    refs.wraps = [];
    guilds.forEach((g, i) => {
      const tab = el("button", { type: "button", class: "dp__srv", role: "tab", "aria-selected": "false", tabIndex: -1, "aria-label": g.name, title: g.name, style: { "--h": hueOf(g.id) },
        dataset: { testid: "picker-server", key: `srv:${g.id}`, id: g.id }, text: initials(g.name),
        on: {
          click: () => chooseServer(g.id),
          keydown: (event) => {
            const last = guilds.length - 1;
            const to = event.key === "ArrowDown" ? Math.min(last, i + 1) : event.key === "ArrowUp" ? Math.max(0, i - 1) : event.key === "Home" ? 0 : event.key === "End" ? last : null;
            if (to === null) return;
            event.preventDefault();
            chooseServer(guilds[to].id, true);
          },
        } });
      const wrap = el("span", { class: "dp__sw" }, tab);
      rail.append(wrap);
      refs.tabs.push(tab);
      refs.wraps.push(wrap);
    });
    return rail;
  }

  function serverSelectNode() {
    const guilds = guildsOf();
    const sel = el("select", { class: "dp__srvsel", "aria-label": "Server", dataset: { testid: "picker-server-select", key: "srvsel" },
      on: { change: () => chooseServer(sel.value) } }, ...guilds.map((g) => el("option", { value: g.id, text: g.name })));
    refs.srvsel = sel;
    return sel;
  }

  function optionNode(c, guild, category) {
    const id = c.id;
    const isChosen = ui.chosen && ui.chosen.id === id;
    const off = isAdded(id);
    const target = { kind: "discord", id, name: c.name, label: c.label, guild: guild.name, category: category ? category.name : null };
    const marks = [];
    if (c.type === 5) marks.push(el("span", { class: "dp__tag", text: "Announcement" }));
    if (off) marks.push(el("span", { class: "dp__mark" }, icon("check", 12), "Added"));
    else if (isChosen) marks.push(el("span", { class: "dp__mark dp__mark--new" }, icon("check", 12), "Selected"));
    const node = el("div", { class: `dp__ch${isChosen ? " is-draft" : ""}${off ? " is-added" : ""}`, role: "option", tabIndex: -1, "aria-selected": String(Boolean(isChosen)), "aria-disabled": off ? "true" : null,
      dataset: { testid: "picker-option", key: `opt:${id}`, id },
      on: { click: () => { if (!off) pick(target); }, keydown: (event) => optionKey(event, node, off ? null : target) } },
      icon(c.type === 5 ? "megaphone" : "hash", 18), el("span", { class: "dp__nm", text: c.name }), ...marks);
    return node;
  }

  function categoryNode(k, open, guild) {
    const id = uniqueId("pk-c");
    const head = el("button", { type: "button", class: "dp__cat", id, tabIndex: -1, "aria-expanded": String(open), dataset: { testid: "picker-category", key: `cat:${k.id}`, id: k.id },
      on: { click: () => toggle(k.id), keydown: (event) => optionKey(event, head, null, k.id) } },
      icon(open ? "chevron-down" : "chevron-right", 12), el("span", { text: k.name }), open ? null : el("span", { class: "dp__cat__n", text: String(arr(k.channels).length) }));
    const group = el("div", { role: "group", "aria-labelledby": id }, head);
    if (open) for (const c of arr(k.channels)) group.append(optionNode(c, guild, k));
    return group;
  }

  function toggle(id) {
    if (ui.collapsed.has(id)) ui.collapsed.delete(id);
    else ui.collapsed.add(id);
    paintList();
    byKey(refs.list, `cat:${id}`)?.focus();
  }

  /** The items that the arrow keys visit, in the order of the page: the categories and the options. */
  const navItems = () => (refs.list ? [...refs.list.querySelectorAll("[data-key]")] : []);
  const optionItems = () => (refs.list ? [...refs.list.querySelectorAll("[role=option]")] : []);

  function optionKey(event, node, target, categoryId = null) {
    const items = navItems();
    const at = items.indexOf(node);
    const key = event.key;
    if (key === "ArrowDown") items[Math.min(items.length - 1, at + 1)]?.focus();
    else if (key === "ArrowUp") (at <= 0 ? refs.filter : items[at - 1])?.focus();
    else if (key === "Home" || key === "End") {
      const opts = optionItems();
      opts[key === "Home" ? 0 : opts.length - 1]?.focus();
    } else if (key === "Enter" || key === " ") {
      if (categoryId !== null) toggle(categoryId);
      else if (target) pick(target);
    } else if (key === "Escape") {
      event.stopPropagation();
      onEscape();
    } else if (key.length === 1 && !(event.ctrlKey || event.metaKey || event.altKey)) {
      // A letter goes to the filter box, so the person can type at once.
      refs.filter?.focus();
      return;
    } else return;
    event.preventDefault();
  }

  function filterKey(event) {
    const key = event.key;
    if (key === "ArrowDown") {
      const first = optionItems()[0];
      if (first) {
        event.preventDefault();
        first.focus();
      }
    } else if (key === "Enter") {
      event.preventDefault();
      const first = optionItems().find((n) => n.getAttribute("aria-disabled") !== "true");
      if (first) first.click();
    } else if (key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onEscape();
    }
  }

  function filterBox(label) {
    const input = el("input", { type: "search", placeholder: label, "aria-label": label, autocomplete: "off", value: ui.query, dataset: { testid: "picker-filter", key: "filter" },
      on: { input: () => { ui.query = input.value; paintList(); }, keydown: filterKey } });
    refs.filter = input;
    return el("label", { class: type === "telegram" ? "tp__q" : "dp__q" }, icon("search", 16), input);
  }

  /** Draws the list of the Discord panel again: the rail marks, the head and the options. The filter box stays, so a key never loses its caret. */
  function paintDiscordList() {
    const guild = currentGuild();
    if (!guild || !refs.list) return;
    const kept = focusKey(refs.list);
    const f = filterGuild(guild, ui.query);
    const c = guildCounts(guild);
    (refs.tabs || []).forEach((tab, i) => {
      const on = tab.dataset.id === guild.id;
      tab.setAttribute("aria-selected", String(on));
      tab.tabIndex = on ? 0 : -1;
      refs.wraps[i].classList.toggle("is-on", on);
      refs.wraps[i].classList.toggle("is-empty", !guildCounts(guildsOf()[i]).usable);
    });
    if (refs.srvsel) refs.srvsel.value = guild.id;
    refs.headName.textContent = guild.name;
    refs.headCount.textContent = `${c.usable} of ${c.total} usable`;
    clear(refs.list);
    const filtering = filterText(ui.query) !== "";
    for (const ch of f.channels) refs.list.append(optionNode(ch, guild, null));
    for (const k of f.categories) refs.list.append(categoryNode(k, filtering || !ui.collapsed.has(k.id), guild));
    if (!f.count) refs.list.append(el("div", { class: "dp__none", role: "presentation", text: filtering ? "No channel matches" : "No usable channel in this server" }));
    byKey(refs.list, kept)?.focus();
  }

  function discordPanel(top = null) {
    const rail = railNode();
    refs.headName = el("b", { dataset: { testid: "picker-server-name" } });
    refs.headCount = el("span", { class: "dp__count", dataset: { testid: "picker-count" } });
    const head = el("div", { class: "dp__head" }, refs.headName, refs.headCount);
    refs.rail = rail;
    refs.list = el("div", { class: "dp__list", role: "listbox", "aria-label": "Discord channels" });
    const col = el("div", { class: "dp__col" }, serverSelectNode(), head, filterBox("Filter the channels"), refs.list);
    const panel = el("div", { class: `dp${mod}`, dataset: { testid: "picker-panel" } }, top, el("div", { class: "dp__shell" }, rail, col));
    return panel;
  }

  // --- the Telegram panel ----------------------------------------------------------------------------------------------------------------------
  function chatRow(c, found = false) {
    const id = c.id;
    const isChosen = ui.chosen && ui.chosen.id === id;
    const off = c.can_post !== true || isAdded(id);
    const added2 = isAdded(id);
    const target = { kind: "telegram", id, title: c.title, label: c.label, chat_type: c.type, username: c.username };
    const sub = el("span", { class: "tp__sub" }, el("span", { class: "tp__ty", text: typeWord(c.type) }), el("span", { "aria-hidden": "true", text: "·" }),
      c.username ? el("span", { class: "tp__id", text: `@${c.username}` }) : el("span", { class: "tp__id tp__id--n", text: String(id) }));
    const txt = el("span", { class: "tp__txt" }, el("span", { class: "tp__nm", text: c.title }), sub);
    if (c.can_post !== true) txt.append(el("span", { class: "tp__why" }, icon("lock", 13), el("span", { text: reasonText(c.reason) })));
    const mark = added2 ? el("span", { class: "tp__mark" }, icon("check", 12), "Added")
      : isChosen ? el("span", { class: "tp__mark tp__mark--new" }, icon("check", 12), "Selected")
      : c.can_post === true ? el("span", { class: "tp__quiet", text: "Can post" }) : el("span", { class: "tp__quiet tp__quiet--no", text: "Cannot post" });
    const node = el("div", { class: `tp__row${isChosen ? " is-draft" : ""}${off ? " is-blocked" : ""}${found ? " is-found" : ""}`, role: "option", tabIndex: -1, "aria-selected": String(Boolean(isChosen)),
      "aria-disabled": off ? "true" : null, dataset: { testid: "picker-option", key: `opt:${id}`, id },
      on: { click: () => { if (!off) pick(target); }, keydown: (event) => optionKey(event, node, off ? null : target) } },
      el("span", { class: "tp__av", style: { "--h": hueOf(id) }, "aria-hidden": "true", text: initials(c.title) }), txt, mark);
    return node;
  }

  function paintTelegramList() {
    if (!refs.list) return;
    const kept = focusKey(refs.list);
    const answer = state().answer;
    const chats = arr(answer && answer.chats);
    const foundIds = new Set(ui.found.map((c) => c.id));
    const shown = [...ui.found, ...filterChats(chats, ui.query).filter((c) => !foundIds.has(c.id))];
    clear(refs.list);
    ui.found.forEach((c) => refs.list.append(chatRow(c, true)));
    for (const c of shown.filter((x) => !foundIds.has(x.id))) refs.list.append(chatRow(c));
    if (!shown.length) refs.list.append(el("div", { class: "tp__none", role: "presentation", text: chats.length ? "No chat matches" : "No chat in the list" }));
    const counts = answerCounts(answer);
    if (refs.headCount) refs.headCount.textContent = `${counts.usable} of ${counts.total} can post`;
    byKey(refs.list, kept)?.focus();
  }

  async function runFind() {
    const text = ui.find.text.trim();
    if (!text || ui.find.busy) return;
    ui.find = { ...ui.find, busy: true, error: null };
    paintFind();
    try {
      const chat = await source.find(text);
      if (destroyed) return;
      ui.found = [chat, ...ui.found.filter((c) => c.id !== chat.id)];
      ui.find = { ...ui.find, busy: false, error: null };
    } catch (error) {
      if (destroyed || (error && error.code === "aborted")) return;
      ui.find = { ...ui.find, busy: false, error: findError(error, text) };
    }
    paintFind();
    paintList();
  }

  /** The text of a failed find (30a.18a). */
  function findError(error, text) {
    const code = error && error.code;
    if (code === "chat_not_found") return `No chat found for ${text}.`;
    if (code === "bad_request") return "Write the public @name of a channel or a group, or the numeric id of a chat.";
    if (code === "server_busy") return `Wait ${retrySeconds(error)} s`;
    const r = readError(error, type);
    return `${r.head} ${arr(r.text).filter((t) => typeof t === "string").join("")}`.trim();
  }

  function paintFind() {
    if (!refs.foot) return;
    const kept = focusKey(refs.foot);
    clear(refs.foot);
    const answer = state().answer;
    if (answer && answer.partial === true) {
      refs.foot.append(el("p", { class: "tp__info", dataset: { testid: "picker-partial" } }, icon("info", 14), el("span", { text: "The list can miss chats: Telegram gave only the oldest 100 updates." })));
    }
    refs.foot.append(el("p", { class: "tp__info" }, icon("info", 14), el("span", { text: "Telegram lists only the chats where the bot got an event in the last 24 hours. Chat not in the list? Find it by @name or id." })));
    if (!ui.find.open) {
      refs.foot.append(el("button", { type: "button", class: "tp__find", dataset: { testid: "picker-find", key: "find" }, on: { click: () => { ui.find.open = true; paintFind(); byKey(refs.foot, "findq")?.focus(); } } },
        icon("search", 16), el("span", { text: "Find a chat by @name or id" })));
    } else {
      const input = el("input", { type: "text", maxlength: String(FIND_QUERY_MAX), placeholder: "@ops_alerts or -1001234567890", "aria-label": "Chat by @name or id", autocomplete: "off", value: ui.find.text,
        disabled: ui.find.busy, class: ui.find.error ? "is-bad" : null, dataset: { testid: "picker-find-input", key: "findq" },
        on: { input: () => { ui.find.text = input.value; }, keydown: (event) => {
          if (event.key === "Enter") {
            event.preventDefault();
            runFind();
          } else if (event.key === "Escape") {
            event.preventDefault();
            event.stopPropagation();
            onEscape();
          }
        } } });
      const go = el("button", { type: "button", class: "tp__btn", disabled: ui.find.busy, dataset: { testid: "picker-find-go", key: "findgo" }, on: { click: runFind }, text: "Find" });
      const area = el("div", { class: "tp__fa" }, el("p", { class: "tp__fl", text: "Find a chat" }), el("div", { class: "tp__fr" }, el("span", { class: "tp__fi" }, input), go));
      if (ui.find.busy) area.append(el("p", { class: "tp__busy", role: "status", text: "Asking Telegram…" }));
      if (ui.find.error) area.append(el("div", { class: "tp__err", role: "alert", dataset: { testid: "picker-find-error" } }, icon("error", 16), el("span", { text: ui.find.error })));
      refs.foot.append(area);
    }
    byKey(refs.foot, kept)?.focus();
  }

  function telegramPanel(top = null) {
    refs.headCount = el("span", { class: "tp__count", dataset: { testid: "picker-count" } });
    const head = el("div", { class: "tp__head" }, el("b", { text: "Chats seen in the last 24 hours" }), refs.headCount);
    refs.list = el("div", { class: "tp__list", role: "listbox", "aria-label": "Telegram chats" });
    refs.foot = el("div", { class: "tp__foot" });
    const panel = el("div", { class: `tp${mod}`, dataset: { testid: "picker-panel" } }, top, head, filterBox("Filter the chats"), refs.list, refs.foot);
    return panel;
  }

  const paintList = () => (type === "telegram" ? paintTelegramList() : paintDiscordList());

  // --- the whole draw ----------------------------------------------------------------------------------------------------------------------
  function bodyNodes() {
    const st = state();
    refs = {};
    if (st.status === "idle" || (st.status === "loading" && !st.answer)) return [readingRow()];
    const answer = st.answer;
    if (!answer) {
      const e = readError(st.error, type);
      if (type !== "telegram") return [el("div", { class: `dp dp--row${mod}`, dataset: { testid: "picker-panel" } }, stateRow(e, { retry: true }))];
      refs.foot = el("div", { class: "tp__foot" });
      return [el("div", { class: `tp dp--row${mod}`, dataset: { testid: "picker-panel" } }, stateRow(e, { retry: true }), refs.foot)];
    }
    const nodes = [];
    const top = st.status === "error" ? stateRow(readError(st.error, type), { retry: true }) : null;
    const empty = emptyState(answer);
    if (type === "telegram") {
      if (empty) {
        refs.foot = el("div", { class: "tp__foot" });
        nodes.push(el("div", { class: `tp dp--row${mod}`, dataset: { testid: "picker-panel" } }, top, stateRow(empty), refs.foot));
      } else nodes.push(telegramPanel(top));
    } else if (empty) nodes.push(el("div", { class: `dp dp--row${mod}`, dataset: { testid: "picker-panel" } }, top, stateRow(empty)));
    else nodes.push(discordPanel(top));
    return nodes;
  }

  function render() {
    if (destroyed) return;
    const kept = focusKey(root);
    clear(root);
    root.append(toolsNode(), ...bodyNodes());
    if (refs.list) paintList();
    if (refs.foot) paintFind();
    byKey(root, kept)?.focus();
  }

  // The age and the wait of the button change at each second, and nothing asks the service.
  let lastSecond = null;
  const timer = setInterval(() => {
    if (destroyed) return;
    const st = state();
    const sig = `${Number.isFinite(st.readAt) ? age(now() - st.readAt) : ""}|${waitLeft()}|${st.status}`;
    if (sig === lastSecond) return;
    lastSecond = sig;
    const tools = root.querySelector(".dp-tools");
    if (tools) {
      const fresh = toolsNode();
      clear(tools);
      for (const child of [...fresh.children]) tools.append(child);
    }
    const retry = root.querySelector("[data-key=retry]");
    if (retry && waitLeft() === 0 && retry.getAttribute("aria-disabled") === "true") render();
  }, 1000);
  if (typeof timer === "object" && timer && typeof timer.unref === "function") timer.unref();

  const unsubscribe = source.subscribe(render);
  render();
  if (state().status === "idle") source.load();

  return {
    el: root,
    /** The target that the person picked, or null. */
    chosen: () => ui.chosen,
    /** Clears the pick, for example after a test or when the caller closes its area. */
    reset() {
      ui.chosen = null;
      paintList();
    },
    /** Gives the focus to the filter box. */
    focus: () => refs.filter?.focus(),
    destroy() {
      destroyed = true;
      clearInterval(timer);
      unsubscribe();
    },
  };
}
