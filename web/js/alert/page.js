// The route `alerts` (30a.2, 30a.3, 30a.19): the address and its hash, the header (the selector with its tree and its search, the way back, the
// time control, "New alert", "More actions" with "Settings"), the banners, and the views: the list, the workspace of an alert and the pages of the
// channels. main.js loads this module with import() only when the route is opened, so no module of the dashboard page imports a module of
// `alert/` (30a.1 rule 4). The style sheet of the module loads with it.

import { createTimeControl } from "../pickers.js";
import { loadSheet } from "../panel_sheet.js";
import { REFRESH_CHOICES, refreshToMs, resolveRange, shiftRange, zoomOut } from "../time.js";
import { button, clear, closeMenu, el, icon, notify, openMenu } from "../ui.js";
import * as A from "./api.js";
import { createListView } from "./cards.js";
import { createChartSet } from "./chart.js";
import { createChannelPage, createChannelsPage } from "./channels.js";
import { foldText, parseHash, parseView, stateLine, stateOf, stateWord, utcText, viewSearch } from "./model.js";
import { createWorkspace } from "./workspace.js";

const STATE_DOT = { firing: "var(--viz-red)", error: "var(--info)", ok: "var(--success)", disabled: "var(--muted)", unknown: "transparent" };

/** The notices of an unknown hash (30a.2 rule 3, 30a.21). */
const UNKNOWN_ALERT = "This alert does not exist, or you cannot see it.";
const UNKNOWN_CHANNEL = "This channel does not exist, or you cannot see it.";

/** Mounts the alert pages. `ctx` is the context of main.js: `main`, `header`, `fullPage`, `navigate`, `session`. */
export async function mount(ctx) {
  const session = ctx.session;
  if (!session || !session.alerting || session.alerting.enabled !== true) {
    // Alerting is off (30a.21): the full page of 9.6, and no request to a route of section 30 (B703).
    document.title = "Alerts - Hune";
    ctx.fullPage({ icon: "info", text: "Alerting is off on this server.", testid: "alerting-off" });
    return { destroy() {} };
  }
  await loadSheet("css/alerting.css");
  const page = createPage(ctx);
  await page.start();
  return page.api;
}

function createPage(ctx) {
  const { main, header, session } = ctx;
  const alerting = session.alerting;
  const stack = el("div", { class: "list-page alerts-page", dataset: { testid: "alerts-page" } });
  const bannerBox = el("div", { class: "alerts-banners" });
  const viewBox = el("div", { class: "alerts-view" });
  stack.append(bannerBox, viewBox);
  let destroyed = false;
  let listView = null;
  let other = null; // the view of the workspace or of the channels: { kind, key, el, destroy(), dirty?(), focusTitle? }
  let listScroll = 0;
  let refreshTimer = 0;
  let loadToken = 0;
  let timeControl = null;

  const S = {
    session,
    ctx,
    view: parseView(window.location.search),
    hash: parseHash(window.location.hash),
    list: { alerting: null, folders: [], items: [] },
    channels: { alerting: null, items: [] },
    known: {},
    byUid: new Map(),
    readAt: Date.now(),
    quickMs: alerting.quick_silence_ms,
    openGroups: {},
    set: createChartSet(),
    now: () => Date.now(),
    /** The period of the charts in epoch milliseconds, UTC (30a.2). An invalid text gives the default period. */
    range() {
      const r = resolveRange(S.view.from, S.view.to, Date.now(), "utc");
      if (r.error) {
        const d = resolveRange("now-24h", "now", Date.now(), "utc");
        return { from: d.from_ms, to: d.to_ms };
      }
      return { from: r.from_ms, to: r.to_ms };
    },
    /** The groups: the folders of the list answer, in title order (30a.6). */
    groups() {
      return [...S.list.folders].sort((a, b) => (a.title < b.title ? -1 : a.title > b.title ? 1 : a.id < b.id ? -1 : 1));
    },
    groupLabels: () => Object.fromEntries(S.list.folders.map((f) => [f.id, f.title])),
    folderTitle: (id) => (S.list.folders.find((f) => f.id === id) || { title: id }).title,
    /** Writes the filters and the period with replaceState, in the order of 30a.2 (rule 1). */
    writeUrl() {
      const url = new URL(window.location.href);
      url.search = viewSearch(S.view);
      window.history.replaceState(window.history.state, "", url);
    },
    /** Opens a view of the page with pushState (30a.2 rule 1): `hash` is "alert=<uid>", "channels" and so on, or "" for the list. */
    go(hash, { replace = false } = {}) {
      const url = new URL(window.location.href);
      url.hash = hash ? `#${hash}` : "";
      if (!hash) url.hash = "";
      return ctx.navigate(url, { replace });
    },
    zoom(from, to) {
      S.view.from = String(Math.round(from));
      S.view.to = String(Math.round(to));
      S.writeUrl();
      if (timeControl) timeControl.time.update();
      paintAll();
    },
    /** Reads the list and the channels again, then draws the views again. */
    reload: () => load().then(paintAll).catch(showLoadError),
    alertingReason: () => (S.list.alerting && S.list.alerting.running === false ? S.list.alerting.reason : null),
  };

  // --- data --------------------------------------------------------------------------------------------------------------------------------

  async function load() {
    const mine = ++loadToken;
    const [list, chans] = await Promise.all([A.allAlerts(), A.channels().catch((error) => ({ alerting: null, items: [], error }))]);
    if (mine !== loadToken || destroyed) return;
    S.list = list;
    S.readAt = Date.now();
    S.byUid = new Map(list.items.map((i) => [i.uid, i]));
    S.channels = chans;
    S.known = Object.fromEntries((chans.items || []).map((c) => [c.name, c.type]));
  }

  function showLoadError(error) {
    if (!error || error.code === "aborted") return;
    notify({ level: "error", key: "alerts-load", text: `The request failed: ${error.code || "network_error"}.` });
  }

  // --- the header (30a.3) ---------------------------------------------------------------------------------------------------------------

  // The tree of the selector: "Alerts", each group as a folder row with its alerts, then "New alert"; in Settings: "Alerts", then "Settings"
  // with the channels. A search text keeps the rows that hold it and opens their folders.
  function selectorItems(text) {
    const q = foldText(text);
    const has = (t) => !q || foldText(t).includes(q);
    const settings = S.hash.view === "channels" || S.hash.view === "channel";
    const items = [];
    items.push({ key: "alerts", label: "Alerts", icon: "bell", href: "alerts", current: S.hash.view === "list", testid: "sw-alerts", onSelect: () => leaveTo("") });
    if (settings) {
      const chans = (S.channels.items || []).filter((c) => has(c.name));
      const open = Boolean(q) || S.hash.view === "channels" || S.hash.view === "channel";
      items.push({ group: true, key: "settings", label: "Settings", icon: "settings", open, children: [
        { key: "channels", label: "Channels", href: "alerts#channels", current: S.hash.view === "channels", onSelect: () => leaveTo("channels") },
        ...chans.map((c) => ({ key: `ch:${c.name}`, label: c.name, href: `alerts#channel=${c.name}`, current: S.hash.channel === c.name, onSelect: () => leaveTo(`channel=${c.name}`) })),
      ] });
      return items;
    }
    for (const folder of S.groups()) {
      const alerts = S.list.items.filter((i) => i.folder === folder.id && has(i.title));
      if (!alerts.length) continue;
      const open = Boolean(q) || alerts.some((i) => i.uid === S.hash.uid);
      items.push({ group: true, key: `f:${folder.id}`, label: folder.title, icon: "folder", open, children: alerts.map((i) => {
        const line = stateLine(i, S.now(), S.readAt);
        return { key: `a:${i.uid}`, label: i.title, title: `${i.title}: ${stateWord(i)}${line ? `. ${line.text}` : ""}`, href: `alerts#alert=${i.uid}`, current: i.uid === S.hash.uid,
          node: el("span", { class: "sw-row" }, el("span", { class: "fdot", style: { background: STATE_DOT[stateOf(i)] } }), el("span", { text: i.title })), onSelect: () => leaveTo(`alert=${i.uid}`) };
      }) });
    }
    if (canCreate()) items.push({ key: "new", label: "New alert", icon: "plus", href: "alerts#new", onSelect: () => leaveTo("new") });
    if (q && items.length <= 1 + (canCreate() ? 1 : 0)) items.push({ key: "none", label: "No match", disabled: true });
    return items;
  }

  function openSelector(anchor) {
    const settings = S.hash.view === "channels" || S.hash.view === "channel";
    const popup = openMenu(anchor, selectorItems(""), { joined: true, fit: true, testid: "header-switcher-menu" });
    if (!popup) return;
    popup.classList.add("swmenu");
    const field = el("input", { class: "input swmenu__q", type: "search", placeholder: settings ? "Search channels" : "Search alerts", "aria-label": settings ? "Search the channels" : "Search the alerts", dataset: { testid: "sw-q" } });
    const search = el("div", { class: "swmenu__search" }, icon("search", 16), field);
    const refill = () => {
      // 100 bytes at most (30a.3).
      while (new TextEncoder().encode(field.value).length > 100) field.value = [...field.value].slice(0, -1).join("");
      popup.update(selectorItems(field.value));
      popup.prepend(search);
    };
    popup.prepend(search);
    field.addEventListener("input", refill);
    field.addEventListener("keydown", (event) => {
      if (event.key.length === 1 || event.key === "Backspace" || event.key === "Delete" || event.key === "Home" || event.key === "End") event.stopPropagation();
      if (event.key === "ArrowDown") {
        event.preventDefault();
        event.stopPropagation();
        popup.querySelector(".menu__item:not([disabled])")?.focus();
      }
    });
    // A typed character on a row goes to the field (30a.3).
    popup.addEventListener("keydown", (event) => {
      if (event.target === field || event.key.length !== 1 || event.key === " " || event.ctrlKey || event.metaKey || event.altKey) return;
      event.preventDefault();
      event.stopPropagation();
      field.focus();
      field.value += event.key;
      refill();
    }, true);
  }

  const canCreate = () => S.groups().some((f) => f.access && f.access.write && !f.read_only);

  // A choice that leaves a workspace with changes asks first (30a.15): the workspace answers with `confirmLeave(go)`.
  function leaveTo(hash) {
    if (other && other.confirmLeave && other.dirty && other.dirty()) {
      other.confirmLeave(() => S.go(hash));
      return;
    }
    if (hash === "" && other && other.folder) S.revealFolder = other.folder;
    S.go(hash);
  }

  function paintHeader() {
    const view = S.hash.view;
    const title = view === "alert" ? (S.byUid.get(S.hash.uid) || { title: S.hash.uid }).title : view === "new" ? "New alert" : view === "channels" ? "Settings" : view === "channel" ? S.hash.channel : "Alerts";
    const item = view === "alert" ? S.byUid.get(S.hash.uid) : null;
    const lead = item ? el("span", { class: "sw-lead" }, el("span", { class: "fdot", style: { background: STATE_DOT[stateOf(item)] } })) : icon(view === "channels" || view === "channel" ? "settings" : view === "new" ? "plus" : "bell", 16);
    const trigger = el("button", { type: "button", class: "selector switcher", title, "aria-haspopup": "menu", "aria-expanded": "false", dataset: { testid: "header-switcher" } },
      lead, el("span", { class: "selector__text", dir: "auto", text: title }), icon("chevron-down", 16));
    trigger.addEventListener("click", () => {
      if (trigger.getAttribute("aria-expanded") === "true") closeMenu();
      else openSelector(trigger);
    });
    trigger.addEventListener("keydown", (event) => {
      if ((event.key === "ArrowDown" || event.key === "ArrowUp") && trigger.getAttribute("aria-expanded") !== "true") {
        event.preventDefault();
        openSelector(trigger);
      }
    });
    const nodes = [trigger];
    if (view !== "list") {
      const back = view === "channel" ? { hash: "channels", label: "Back to the settings" } : { hash: "", label: view === "channels" ? "Back to the alerts" : "Back to the alerts" };
      const link = el("a", { class: "location__back btn btn--ghost btn--icon", href: back.hash ? `alerts#${back.hash}` : "alerts", title: back.label, "aria-label": back.label, "data-tooltip": back.label, dataset: { testid: "header-back" } }, icon("arrow-left", 16));
      link.addEventListener("click", (event) => {
        if (event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey) return;
        event.preventDefault();
        leaveTo(back.hash);
      });
      nodes.push(link);
    }
    header.setLocation(...nodes);
    const newAlert = canCreate() ? el("a", { class: "btn btn--tb btn--tb-primary", href: "alerts#new", dataset: { testid: "alerts-new" } }, icon("plus", 18), el("span", { class: "btn__label", text: "New alert" })) : null;
    if (newAlert) newAlert.addEventListener("click", (event) => {
      if (event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey) return;
      event.preventDefault();
      leaveTo("new");
    });
    header.setActions(timeControl.el, newAlert);
    // "More actions": one item "Settings", and a dot when a channel needs attention (30a.3).
    const attention = channelsNeedingAttention();
    const more = button(attention ? `${attention} channel${attention === 1 ? " needs" : "s need"} attention` : "More actions", { class: "btn btn--tb btn--icon hmore", "aria-haspopup": "menu", "aria-expanded": "false", dataset: { testid: "alerts-more", tooltipAlign: "end" } }, "more", { iconOnly: true, variant: "tb" });
    if (attention) more.append(el("span", { class: "hmore__dot", "aria-hidden": "true" }));
    more.addEventListener("click", () => openMenu(more, [{ label: "Settings", icon: "settings", href: "alerts#channels", testid: "alerts-settings", onSelect: () => leaveTo("channels") }], { align: "end", gap: 8 }));
    header.setMore(more);
    syncPlace();
  }

  // The h1 of each page names it for assistive technology. When the selector of the header is hidden or cuts the name, the h1 shows the name
  // on the screen (9.6, 30a.8).
  function syncPlace() {
    const sel = document.querySelector("[data-testid='header-switcher']");
    const text = sel && sel.querySelector(".selector__text");
    const cut = !sel || sel.offsetParent === null || (text && text.scrollWidth > text.clientWidth + 1);
    stack.classList.toggle("no-place", Boolean(cut));
  }

  /** The count of the channels whose last send failed, and of the names of `notify` that hune.hcl does not have (30a.3). */
  function channelsNeedingAttention() {
    const names = new Set();
    for (const c of S.channels.items || []) if (c.last_send && c.last_send.result === "failed") names.add(c.name);
    for (const i of S.list.items) for (const n of i.unknown_channels || []) names.add(n);
    return names.size;
  }

  function makeTimeControl() {
    timeControl = createTimeControl({
      time: {
        zone: "utc",
        getRange: () => ({ fromText: S.view.from, toText: S.view.to }),
        apply: (fromText, toText) => {
          const r = resolveRange(fromText, toText, Date.now(), "utc");
          if (r.error) return { error: r.error };
          S.view.from = fromText;
          S.view.to = toText;
          S.writeUrl();
          timeControl.time.update();
          paintAll();
          return {};
        },
        onZoomOut: () => {
          const r = S.range();
          const d = zoomOut(r.from, r.to);
          S.zoom(d.from_ms, d.to_ms);
        },
        onShift: (dir) => {
          const r = S.range();
          const d = shiftRange(r.from, r.to, dir);
          S.zoom(d.from_ms, d.to_ms);
        },
      },
      refresh: {
        choices: session.refresh_choices || REFRESH_CHOICES,
        value: S.view.refresh === "off" ? null : S.view.refresh,
        onChange: (value) => {
          S.view.refresh = value || "off";
          S.writeUrl();
          schedule();
        },
        onRefreshNow: () => refreshNow(),
      },
    });
  }

  // The button "Refresh" and each tick of the interval read the list and the charts in view again (30a.6, 9.9).
  function refreshNow() {
    timeControl.refresh.setRunning(true);
    return load().then(paintAll).catch(showLoadError).finally(() => timeControl.refresh.setRunning(false));
  }

  function schedule() {
    clearInterval(refreshTimer);
    const ms = S.view.refresh && S.view.refresh !== "off" ? refreshToMs(S.view.refresh) : 0;
    if (ms > 0) refreshTimer = setInterval(() => {
      if (!document.hidden) refreshNow();
    }, ms);
  }

  // --- the banners (30a.19) ---------------------------------------------------------------------------------------------------------------

  function paintBanner() {
    clear(bannerBox);
    const a = S.list.alerting;
    if (!a || a.running !== false) return;
    const since = a.since ? ` since ${utcText(Date.parse(a.since))}` : "";
    const text = a.reason === "state_unavailable" ? `Alerting does not run: PostgreSQL does not answer${since}.` : `Alerting does not run: no Hune pod leads${since}.`;
    bannerBox.append(el("div", { class: "callout acall--error abanner", role: "alert", dataset: { testid: "alerts-banner" } }, icon("error", 16), el("div", { class: "callout__text" }, el("span", { text }))));
  }

  // --- the views ----------------------------------------------------------------------------------------------------------------------------

  function paintAll() {
    if (destroyed) return;
    // A repaint replaces the nodes: a control that had the focus (Disable, Enable of an alert or a group) gets it back (WCAG 2.4.3).
    const kept = document.activeElement && document.activeElement.dataset ? document.activeElement.dataset.testid : null;
    paintHeader();
    paintBanner();
    if (listView) listView.refresh();
    if (other && other.refresh) other.refresh();
    if (kept && (!document.activeElement || document.activeElement === document.body)) document.querySelector(`[data-testid="${CSS.escape(kept)}"]`)?.focus();
  }

  function showView() {
    S.hash = parseHash(window.location.hash);
    const h = S.hash;
    const key = h.view === "alert" ? `alert:${h.uid}` : h.view === "channel" ? `channel:${h.channel}` : h.view === "new" ? `new:${h.folder || ""}` : h.view;
    if (other && other.key === key) {
      if (other.setTab && h.tab) other.setTab(h.tab);
      paintHeader();
      return;
    }
    if (other) {
      other.destroy();
      other.el.remove();
      other = null;
    }
    if (h.view === "alert" && !S.byUid.has(h.uid)) {
      notify({ level: "info", text: UNKNOWN_ALERT });
      S.go("", { replace: true });
      return;
    }
    if (h.view === "new" && !canCreate()) {
      S.go("", { replace: true });
      return;
    }
    if (h.view === "channel" && !(S.channels.items || []).some((c) => c.name === h.channel)) {
      notify({ level: "info", text: UNKNOWN_CHANNEL });
      S.go("channels", { replace: true });
      return;
    }
    if (h.view === "list") {
      listView.el.hidden = false;
      document.title = "Alerts - Hune";
      paintHeader();
      const reveal = S.revealFolder;
      S.revealFolder = null;
      if (reveal) listView.reveal(reveal);
      else main.scrollTop = listScroll;
      return;
    }
    if (!listView.el.hidden) listScroll = main.scrollTop;
    listView.el.hidden = true;
    listView.closeMenus();
    main.scrollTop = 0;
    paintHeader();
    if (h.view === "alert" || h.view === "new") {
      other = createWorkspace(S, h);
      document.title = `${h.view === "new" ? "New alert" : S.byUid.get(h.uid).title} - Hune`;
    } else {
      other = h.view === "channels" ? createChannelsPage(S) : createChannelPage(S, h.channel);
      document.title = `${h.view === "channels" ? "Settings" : h.channel} - Hune`;
    }
    other.key = key;
    viewBox.append(other.el);
  }

  const onHash = () => showView();

  return {
    async start() {
      clear(main);
      main.append(stack);
      makeTimeControl();
      await load();
      listView = createListView(S);
      viewBox.append(listView.el);
      paintBanner();
      showView();
      schedule();
      window.addEventListener("hashchange", onHash);
      window.addEventListener("resize", syncPlace);
      document.documentElement.setAttribute("data-hune-view", "alerts");
    },
    api: {
      locationChanged() {
        const next = parseView(window.location.search);
        const periodChanged = next.from !== S.view.from || next.to !== S.view.to;
        S.view = next;
        if (periodChanged && timeControl) timeControl.time.update();
        showView();
      },
      destroy() {
        destroyed = true;
        clearInterval(refreshTimer);
        window.removeEventListener("hashchange", onHash);
        window.removeEventListener("resize", syncPlace);
        if (other) other.destroy();
        if (listView) listView.destroy();
        S.set.destroy();
      },
    },
  };
}
