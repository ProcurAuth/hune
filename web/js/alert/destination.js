// The Destination of a Discord channel (30a.18): the state line and the card with the selector of the Discord channel. The card reads
// `destination` of `GET /api/channels`, and for a bot that the reader can write it reads the targets of the bot (30.17). The names of the servers
// and of the channels come from Discord, so the code sets them with textContent only (9.1). The rules of the texts are in `destinationView`.

import { badge, button, clear, el, icon, uniqueId } from "../ui.js";
import * as A from "./api.js";
import { destinationError, destinationView, filterTargets, findTarget } from "./model.js";

/** The nodes of the selector value: the server, a separator and the channel, a placeholder, or a plain text. */
function choiceNodes(choice) {
  if (choice.placeholder !== undefined) return [choice.placeholder];
  if (choice.text !== undefined) return [choice.text];
  if (choice.plain) return [choice.channel];
  return [el("span", { class: "dst__srv", text: choice.guild }), el("span", { class: "dst__chev", "aria-hidden": "true", text: "›" }), `#${choice.channel}`];
}

/** A callout of the card, `level` is "error" or "warning". */
const calloutNode = (level, text, id) => el("div", { class: `callout ${level === "error" ? "acall--error" : "callout--warning"}`, role: "alert", id }, icon(level === "error" ? "error" : "warning", 16), el("span", { class: "callout__text" }, el("span", { text })));

/**
 * The destination of the channel `name`. `onChange` runs when the page must draw again. `onSaved` runs after a save.
 * It returns `view()` (the view of `destinationView`, or null when the channel has no destination), `line()` (the state line, one node that stays in
 * the page), `card()`, `holdPaint()` (true while the menu is open, then the page draws again at the close) and `destroy()`.
 */
export function createDestination(S, name, { onChange, onSaved }) {
  const ctl = new AbortController();
  const stateNode = el("div", { class: "dch-state", role: "status", dataset: { testid: "channel-state" } });
  let targets = { status: "idle" };
  let draft = null;
  let saving = false;
  let saveError = null;
  let menu = null;
  let late = false;
  let sel = null;
  let token = 0;
  let destroyed = false;
  const destination = () => {
    const c = (S.channels.items || []).find((x) => x.name === name);
    return c ? c.destination || null : null;
  };
  const gone = (error) => destroyed || (error && error.code === "aborted");

  async function loadTargets(refocus = false) {
    const mine = ++token;
    targets = { status: "loading" };
    try {
      const answer = await A.channelTargets(name, ctl.signal);
      if (mine !== token || destroyed) return;
      targets = { status: "ok", guilds: answer.guilds || [] };
    } catch (error) {
      if (mine !== token || gone(error)) return;
      targets = { status: "error", error };
    }
    if (draft !== null && !findTarget(targets.guilds, draft)) draft = null;
    onChange();
    if (refocus && sel) sel.focus();
  }

  function view() {
    const d = destination();
    if (!d) return null;
    if (d.kind === "bot" && d.source !== "config" && d.writable && targets.status === "idle") {
      targets = { status: "loading" };
      Promise.resolve().then(() => loadTargets());
    }
    const down = Boolean(S.channels.alerting && S.channels.alerting.reason === "state_unavailable");
    return destinationView({ destination: d, targets, draft, stateDown: down });
  }

  /** Draws the page again, then gives the focus back to the selector: the control that had it can be gone. */
  function settle() {
    if (destroyed) return;
    onChange();
    if (sel) sel.focus();
  }

  async function save() {
    if (saving || draft === null) return;
    saving = true;
    saveError = null;
    onChange();
    try {
      const answer = await A.setChannelTarget(name, draft, ctl.signal);
      const c = (S.channels.items || []).find((x) => x.name === name);
      if (c) c.destination = answer.destination;
      draft = null;
      onSaved();
    } catch (error) {
      if (gone(error)) return;
      saveError = destinationError(error);
      if (error.code === "bad_target") {
        draft = null;
        loadTargets();
      } else if (error.code === "target_fixed" || error.code === "forbidden") S.reload();
    }
    saving = false;
    settle();
  }

  /** Opens the joined menu under the selector: a filter box, the servers as headings and their channels as options (30a.18). */
  function openMenu(v) {
    const listId = uniqueId("dst-lb");
    const q = el("input", { class: "input", type: "search", role: "combobox", "aria-expanded": "true", "aria-controls": listId, "aria-label": "Filter the channels", placeholder: "Filter the channels", autocomplete: "off", dataset: { testid: "dest-filter" } });
    const list = el("div", { class: "dst__list", role: "listbox", id: listId, "aria-label": "Discord channels" });
    const popup = el("div", { class: "menu menu--joined fmenu dst__menu", dataset: { testid: "dest-menu" } },
      el("label", { class: "dst__q" }, icon("search", 16), q), list, el("div", { class: "dst__foot", role: "note" }, icon("info", 16), el("span", { text: "Only channels where the bot can send are listed" })));
    const options = () => [...list.querySelectorAll("[role=option]")];
    const fill = () => {
      clear(list);
      const guilds = filterTargets(targets.guilds, q.value);
      if (!guilds.length) list.append(el("div", { class: "dst__empty", role: "presentation", text: "No channel matches" }));
      for (const g of guilds) {
        const headId = uniqueId("dst-g");
        const group = el("div", { role: "group", "aria-labelledby": headId }, el("div", { class: "menu__label dst__head", id: headId, role: "presentation", text: g.name }));
        for (const c of g.channels) {
          const chosen = c.id === v.selectedId;
          group.append(el("div", { class: "menu__item", role: "option", tabIndex: -1, "aria-selected": String(chosen), dataset: { value: c.id }, on: { click: () => pick(c.id) } },
            el("span", { class: "menu__text" }, el("span", { class: "dst__hash", "aria-hidden": "true", text: "#" }), c.name), chosen ? el("span", { class: "menu__check" }, icon("check", 16)) : null));
        }
        list.append(group);
      }
    };
    const outside = (event) => {
      if (!popup.contains(event.target) && !sel.contains(event.target)) close(false);
    };
    function close(refocus) {
      document.removeEventListener("pointerdown", outside, true);
      popup.remove();
      sel.setAttribute("aria-expanded", "false");
      sel.classList.remove("is-joined-open");
      menu = null;
      if (late) {
        late = false;
        onChange();
      }
      if (refocus && sel) sel.focus();
    }
    function pick(id) {
      close(false);
      draft = id;
      saveError = null;
      settle();
    }
    popup.addEventListener("keydown", (event) => {
      const items = options();
      const nodes = [q, ...items];
      const at = nodes.indexOf(document.activeElement);
      const onOption = at > 0;
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        close(true);
      } else if (event.key === "Tab") {
        // The focus goes back to the selector, then Tab moves it to the next control (WCAG 2.4.3).
        sel.focus();
        close(false);
      } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        event.preventDefault();
        nodes[Math.max(0, Math.min(nodes.length - 1, at + (event.key === "ArrowDown" ? 1 : -1)))].focus();
      } else if (onOption && (event.key === "Home" || event.key === "End")) {
        event.preventDefault();
        items[event.key === "Home" ? 0 : items.length - 1].focus();
      } else if (event.key === "Enter" || (event.key === " " && onOption)) {
        event.preventDefault();
        const target = onOption ? items[at - 1] : items[0];
        if (target) pick(target.dataset.value);
      } else if (onOption && event.key.length === 1 && !(event.ctrlKey || event.metaKey || event.altKey)) q.focus();
    });
    q.addEventListener("input", fill);
    sel.parentNode.append(popup);
    sel.setAttribute("aria-expanded", "true");
    sel.classList.add("is-joined-open");
    document.addEventListener("pointerdown", outside, true);
    menu = { close };
    fill();
    const chosen = list.querySelector("[aria-selected=true]");
    if (chosen && chosen.scrollIntoView) chosen.scrollIntoView({ block: "nearest" });
    q.focus();
  }

  /** The selector button. A selector that the reader cannot use stays in the tab order, so the reason that it names can be read. */
  function selectorNode(v, labelId, off) {
    const id = uniqueId("dst-s");
    const s = v.selector;
    const text = el("span", { class: `selector__text${s.choice.placeholder !== undefined ? " selector__text--placeholder" : ""}` }, ...choiceNodes(s.choice));
    const node = el("button", { type: "button", id, class: `selector dst__sel${s.invalid ? " is-invalid" : ""}`, "aria-haspopup": "listbox", "aria-expanded": "false", "aria-labelledby": `${labelId} ${id}`, "aria-disabled": off ? "true" : null, "aria-busy": saving ? "true" : null, dataset: { testid: "dest-select" } },
      icon(s.lock ? "lock" : "message", 16), text, icon("chevron-down", 16));
    node.addEventListener("click", () => {
      if (off) return;
      if (menu) menu.close(false);
      else openMenu(v);
    });
    node.addEventListener("keydown", (event) => {
      if (off || menu || (event.key !== "ArrowDown" && event.key !== "ArrowUp")) return;
      event.preventDefault();
      openMenu(v);
    });
    return node;
  }

  return {
    view,
    /** The state line: a badge and one short text. The node stays in the page, so a screen reader reads each change (role status). */
    line() {
      const v = view();
      clear(stateNode);
      if (!v) return null;
      stateNode.append(badge(v.badge.word, v.badge.tone), el("span", { class: "dch-state__text", text: v.line }));
      return stateNode;
    },
    card() {
      const v = view();
      if (!v) return null;
      const headId = uniqueId("dst-h");
      const labelId = uniqueId("dst-l");
      const body = el("div", { class: "ws-card__body" });
      const section = el("section", { class: "panel ws-card dst", "aria-labelledby": headId, dataset: { testid: "channel-destination" } },
        el("header", { class: "panel__head" }, el("h2", { class: "panel__title", id: headId, text: "Destination" }), el("span", { class: "panel__spacer" }), el("span", { class: "card__head-note muted-note", text: v.head })), body);
      if (v.mode === "webhook") {
        body.append(el("p", { class: "dst__line" }, icon("lock", 16), el("span", { text: "Webhook set by the configuration file" })));
        return section;
      }
      const reasons = [];
      const named = (node) => {
        node.id = uniqueId("dst-n");
        reasons.push(node.id);
        return node;
      };
      const off = v.selector.off || saving;
      sel = selectorNode(v, labelId, off);
      const row = el("div", { class: "dst__row" }, el("div", { class: "dst__pick" }, sel));
      if (v.retry) row.append(button(v.retry, { class: "btn btn--sm", dataset: { testid: "dest-retry" }, on: { click: () => {
        saveError = null;
        onChange();
        loadTargets(true);
      } } }, "refresh", { size: "sm" }));
      body.append(el("span", { class: "dst__label", id: labelId, text: "Discord channel" }), row);
      if (v.callout) body.append(named(calloutNode(v.callout.level, v.callout.text)));
      if (v.fixedId) body.append(named(el("p", { class: "dst__id" }, el("span", { class: "dch-note", text: "Channel id" }), el("code", { text: v.fixedId }))));
      if (v.readOnly) body.append(named(el("p", { class: "dst__line" }, icon("lock", 16), el("span", { text: "You cannot change this channel" }))));
      if (v.dirty) {
        const busy = saving ? { "aria-busy": "true", "aria-disabled": "true" } : {};
        body.append(el("div", { class: "dst__row" },
          button("Save", { ...busy, dataset: { testid: "dest-save" }, on: { click: () => save() } }, null, { variant: "primary", size: "sm" }),
          button("Discard", { ...(saving ? { "aria-disabled": "true" } : {}), dataset: { testid: "dest-discard" }, on: { click: () => { if (saving) return; draft = null; saveError = null; settle(); } } }, null, { size: "sm" }),
          el("span", { class: "dch-note", text: v.note })));
      }
      if (saveError) body.append(calloutNode("error", saveError));
      if (v.changed) body.append(el("p", { class: "dch-note", text: v.changed }));
      if (reasons.length) sel.setAttribute("aria-describedby", reasons.join(" "));
      return section;
    },
    holdPaint() {
      if (!menu) return false;
      late = true;
      return true;
    },
    destroy() {
      destroyed = true;
      ctl.abort();
      if (menu) menu.close(false);
    },
  };
}
