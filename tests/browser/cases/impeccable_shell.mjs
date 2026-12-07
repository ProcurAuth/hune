// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases B516 to B520 (9.6, 9.7, 9.8, 9.9, 9.25, 9.26): the fixes of the audit of Hune 0.6.1 in the shell and the shared components.
// B516: the tooltip is not part of the accessible name, Escape hides it, a pointer with no hover shows none; Tab in an open menu goes to the
//       control after its button; the tooltip of the range button has the range; the running refresh has aria-busy; the close buttons and the
//       remove buttons of the chips have a tooltip.
// B517: forced colours: each checked, pressed, chosen or selected state of the shared components differs from the state off.
// B518: a dashboard on a touch screen, a narrow screen and paper: the panel menu shows, the label of a variable ends with an ellipsis, a placed
//       variable keeps the height of its rows, a long dialog title wraps, and the skip link does not print.
// B519: the list page: the names and the tooltips of the sort and the tag filter, a long tag, a right-to-left title, the heading levels, the
//       empty place of the header, and the print of the tags.
// B520: the full pages of a refused dashboard, a lost session and a server that does not answer have a heading and a page title.
import { mkdirSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { Browser } from "../lib/cdp.mjs";
import { SQL, doc, panel, section } from "../lib/docs.mjs";
import { WORK, addLabFolders, addRootDashboard, api as apiOf, seedDocument } from "../lib/env.mjs";
import { sleep, waitPanelsReady } from "../lib/h.mjs";

const UID = "imp516";
const tid = (id) => `[data-testid="${id}"]`;
const customVar = (name, label, o = {}) => ({
  kind: "custom", name, label, hide: "none", options: [{ text: "Production", value: "prod" }, { text: "Preproduction", value: "preprod" }],
  multi: o.multi ?? false, include_all: false, all_value: null, default: o.default ?? ["prod"], ...(o.placement ? { placement: o.placement } : {}),
});

// A stat beside a placed variable of 2 rows, a time series, a bar variable with two chosen values and a long label.
function shellDoc(uid) {
  return doc(uid, "Shell fixes", [section(null, [
    panel(1, "stat", "Stat one", "SELECT 7 AS value", { grid: { x: 6, y: 0, w: 6, h: 6 }, description: "The description of the stat." }),
    panel(2, "timeseries", "Series", SQL.series, { grid: { x: 12, y: 0, w: 12, h: 8 } }),
  ])], {
    variables: [
      customVar("env", "Environment of the cluster", { multi: true, default: ["prod", "preprod"] }),
      customVar("zone", "Zone of the data centre", { placement: { section: 0, x: 0, y: 0, w: 6, h: 2 } }),
    ],
  });
}

async function ensure(t, document, server = t.server) {
  const a = apiOf(server);
  if ((await a.dashboard(document.uid)).status === 200) return;
  const r = await a.create("transit", document);
  t.assert(r.status === 201, `create ${document.uid}: ${r.status} ${r.text.slice(0, 400)}`);
}

const panelReady = (p) => p.waitFor(`(() => { const e = document.querySelector('[data-testid="panel-1"]'); return e && e.dataset.state === "ready"; })()`, { what: "panel 1 ready" });

async function openDash(t, { width = 1440, height = 900 } = {}) {
  await ensure(t, shellDoc(UID));
  const p = await t.page({ width, height });
  await p.goto(t.dash(UID));
  await p.idle();
  await panelReady(p);
  return p;
}

// The headless Chrome of the runner has no pointer that can hover: (hover: none) matches, as on a touch screen. A desktop with a mouse is a
// Chrome of the case alone with the primary pointer "fine" and the hover type "hover" (the blink settings of Chrome).
const MOUSE = "--blink-settings=primaryHoverType=2,availableHoverTypes=2,primaryPointerType=4,availablePointerTypes=4";
async function withMouse(t, name, run) {
  const browser = await Browser.launch({ profileDir: join(WORK, `profile-${t.def.id}-${name}`), args: [MOUSE] });
  try {
    const m = await (await browser.newContext()).newPage({ width: 1440, height: 900 });
    await m.goto(t.dash(UID));
    await m.idle();
    await panelReady(m);
    t.eq(await m.eval(`matchMedia("(hover: hover)").matches`), true, "the Chrome of the case has a pointer that can hover");
    return await run(m);
  } finally {
    await browser.close();
  }
}

/** Moves the focus to `sel` with a real Tab key: a hidden button before it takes the focus first. The focus then matches :focus-visible. */
async function keyFocus(p, sel) {
  await p.eval(`(() => { const t = document.querySelector(${JSON.stringify(sel)}); const s = document.createElement("button"); s.id = "b516-sentinel"; s.style.cssText = "position:fixed;left:0;top:0;width:1px;height:1px;opacity:0"; t.before(s); s.focus(); })()`);
  await p.press("Tab");
  await p.eval(`document.getElementById("b516-sentinel").remove()`);
}

/** True when the tooltip of `sel` shows: its ::after box has a text and is not display none. */
const tipShown = (p, sel) => p.eval(`(() => { const s = getComputedStyle(document.querySelector(${JSON.stringify(sel)}), "::after"); return s.display !== "none" && s.content !== "none" && s.content !== "normal"; })()`);
const focusedId = (p) => p.eval(`document.activeElement && document.activeElement.dataset ? document.activeElement.dataset.testid || null : null`);

/** The accessible name of the first node that matches `sel`, from the accessibility tree of the browser. */
async function nameOf(p, sel) {
  await p.send("Accessibility.enable");
  const { root } = await p.send("DOM.getDocument", { depth: 0 });
  const { nodeId } = await p.send("DOM.querySelector", { nodeId: root.nodeId, selector: sel });
  if (!nodeId) throw new Error(`no node for ${sel}`);
  const { nodes } = await p.send("Accessibility.getPartialAXTree", { nodeId, fetchRelatives: false });
  return nodes[0] && nodes[0].name ? nodes[0].name.value : null;
}

async function hover(p, sel) {
  const b = await p.eval(`(() => { const r = document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; })()`);
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: b.x, y: b.y });
  await sleep(50);
}

/** Imports a module of the page (the same instance as the page uses): the URL is the one of main.js with another name. */
const pageModule = (name) => `import([...document.scripts].find((s) => s.type === "module" && /\\/main\\.js$/.test(s.src)).src.replace(/main\\.js$/, ${JSON.stringify(name)}))`;

// The controls of B517: each pair is [state on, state off] of one component, built with the classes of components.css.
const FORCED_FIXTURE = `
<div id="b517" style="padding:8px">
  <input type="checkbox" id="cb-on" checked><input type="checkbox" id="cb-off"><input type="checkbox" id="cb-mixed">
  <input type="radio" name="b517r" id="ra-on" checked><input type="radio" name="b517r" id="ra-off">
  <input type="checkbox" class="toggle" role="switch" id="tg-on" checked><input type="checkbox" class="toggle" role="switch" id="tg-off">
  <div class="seg"><button type="button" class="seg__item" aria-pressed="true" id="seg-on">On</button><button type="button" class="seg__item" aria-pressed="false" id="seg-off">Off</button></div>
  <button type="button" class="btn" aria-pressed="true" id="btn-on">On</button><button type="button" class="btn" aria-pressed="false" id="btn-off">Off</button>
  <div class="tabs"><button type="button" class="tab" aria-selected="true" id="tab-on">On</button><button type="button" class="tab" aria-selected="false" id="tab-off">Off</button></div>
  <div class="dialog__tabs"><button type="button" class="dialog__tab" aria-selected="true" id="dtab-on">On</button><button type="button" class="dialog__tab" aria-selected="false" id="dtab-off">Off</button></div>
  <button type="button" class="btn btn--tb edit-switch is-on" id="sw-on"><span class="edit-switch__track"><span class="edit-switch__thumb"></span></span></button>
  <button type="button" class="btn btn--tb edit-switch" id="sw-off"><span class="edit-switch__track"><span class="edit-switch__thumb"></span></span></button>
  <div class="menu" style="position:static"><button type="button" class="menu__item" role="menuitemradio" aria-checked="true" id="mi-on">1m</button><button type="button" class="menu__item" role="menuitemradio" aria-checked="false" id="mi-off">5m</button></div>
  <ul class="listbox" aria-multiselectable="true"><li class="listbox__item" aria-selected="true"><span class="listbox__mark" id="lb-on"></span>a</li><li class="listbox__item" aria-selected="false"><span class="listbox__mark" id="lb-off"></span>b</li></ul>
</div>`;

// [name, selector of the state on, selector of the state off, pseudo-element]
const FORCED_PAIRS = [
  ["a checked checkbox", "#cb-on", "#cb-off", null],
  ["a mixed checkbox", "#cb-mixed", "#cb-off", null],
  ["a checked radio", "#ra-on", "#ra-off", null],
  ["the thumb of a switch on", "#tg-on", "#tg-off", "::before"],
  ["a pressed segment", "#seg-on", "#seg-off", null],
  ["a pressed button", "#btn-on", "#btn-off", null],
  ["a selected tab", "#tab-on", "#tab-off", null],
  ["a selected tab of a dialog", "#dtab-on", "#dtab-off", "::after"],
  ["the thumb of the switch Edit on", "#sw-on .edit-switch__thumb", "#sw-off .edit-switch__thumb", null],
  ["a checked menu item", "#mi-on", "#mi-off", null],
  ["a chosen value of a list", "#lb-on", "#lb-off", null],
];

const LONG_TAG = "operations-team-north-datacenter-alerts-and-dashboards-x";
const RTL_TITLE = "لوحة القيادة الرئيسية للعمليات اليومية في مركز البيانات الشمالي مع جميع المؤشرات";

/** The volume of B519: four folders (`alpha`, `beta`, `lab-ops` and `lab-archive`) and a dashboard at the root. */
function listVolume(volume) {
  for (const name of readdirSync(volume)) rmSync(join(volume, name), { recursive: true, force: true });
  const write = (folder, title, docs) => {
    mkdirSync(join(volume, folder), { recursive: true });
    writeFileSync(join(volume, folder, "_folder.json"), JSON.stringify({ format_version: 1, title }, null, 2) + "\n");
    for (const [uid, docTitle, tags] of docs) {
      const d = seedDocument(uid, docTitle);
      d.tags = tags;
      writeFileSync(join(volume, folder, `${uid}.json`), JSON.stringify(d, null, 2) + "\n");
    }
  };
  write("alpha", "Alpha", [["rtl-one", RTL_TITLE, ["prod", LONG_TAG]], ["a2", "Second dashboard", ["ops"]]]);
  write("beta", "Beta", [["b1", "Third dashboard", ["prod"]]]);
  addLabFolders(volume);
  addRootDashboard(volume, "root-one", "Root dashboard", ["ops"]);
}

export const cases = [
  {
    id: "B516",
    name: "tooltips leave the accessible name, Escape hides them, no hover shows none; Tab leaves a menu to the next control; the range tooltip; the running refresh; the tooltips of the close and remove buttons (9.9, 9.26)",
    timeout: 180000,
    async run(t) {
      const p = await openDash(t);
      await waitPanelsReady(p, [1, 2]);

      // B02: the tooltip shows on keyboard focus, and the accessible name is the label once. The button "Refresh" has its name from its
      // hidden text, as each icon button of button() in ui.js: the text of the tooltip was added to it.
      await keyFocus(p, tid("refresh-now"));
      t.eq(await focusedId(p), "refresh-now", "B02: the button Refresh has the focus of the Tab key");
      t.eq(await tipShown(p, tid("refresh-now")), true, "B02: the tooltip shows on keyboard focus");
      t.eq(await nameOf(p, tid("refresh-now")), "Refresh", "B02: the accessible name is the label once, with no text of the tooltip");
      await keyFocus(p, tid("theme-toggle"));
      t.eq(await tipShown(p, tid("theme-toggle")), true, "the tooltip of the theme button shows on keyboard focus");

      // A9, B03, C3: Escape hides the tooltip of the focus and keeps the focus; a move of the focus shows a tooltip again.
      await p.press("Escape");
      t.eq(await tipShown(p, tid("theme-toggle")), false, "A9: Escape hides the tooltip of the focused button");
      t.eq(await focusedId(p), "theme-toggle", "A9: Escape keeps the focus");
      await p.press("Tab");
      t.eq(await focusedId(p), "dashboard-menu", "the next control is More actions");
      t.eq(await tipShown(p, tid("dashboard-menu")), true, "A9: the next focus shows its tooltip again");

      // A mouse: a hover shows the tooltip, Escape hides it, a hover of another control shows its tooltip.
      await withMouse(t, "mouse", async (m) => {
        await hover(m, tid("refresh-now"));
        t.eq(await tipShown(m, tid("refresh-now")), true, "a hover with a mouse shows the tooltip");
        await m.press("Escape");
        t.eq(await tipShown(m, tid("refresh-now")), false, "C3: Escape hides the tooltip of the hover");
        await hover(m, tid("theme-toggle"));
        t.eq(await tipShown(m, tid("theme-toggle")), true, "C3: the hover of another control shows its tooltip");
      });

      // C3: a pointer that cannot hover (the Chrome of the runner, as a touch screen) shows no tooltip at the place of a tap.
      await p.eval(`document.activeElement.blur()`);
      t.eq(await p.eval(`matchMedia("(hover: none)").matches`), true, "the Chrome of the runner has no hover");
      await hover(p, tid("refresh-now"));
      t.eq(await tipShown(p, tid("refresh-now")), false, "C3: with no hover, the pointer shows no tooltip");
      await hover(p, tid("panel-2"));

      // C1, D4: Tab in an open menu closes it and moves the focus to the control after the button of the menu.
      await p.focus(tid("refresh-interval"));
      await p.press("Tab");
      await p.eval(`document.activeElement.setAttribute("data-b516-next", "1")`);
      await p.click(tid("refresh-interval"));
      await p.waitFor(`document.activeElement && document.activeElement.closest(".menu") !== null`, { what: "the focus in the menu" });
      await p.press("Tab");
      t.eq(await p.eval(`document.querySelector(".menu")`), null, "C1: Tab closes the menu");
      t.eq(await p.eval(`document.activeElement.hasAttribute("data-b516-next")`), true, "C1: the focus is on the control after the button of the menu, not at the top of the page");
      await p.eval(`document.querySelector("[data-b516-next]").removeAttribute("data-b516-next")`);

      // A10: the tooltip of the range button starts with the range text (9.9: the tooltip gives the whole text).
      const range = await p.eval(`(() => { const b = document.querySelector('[data-testid="time-picker-button"]'); return { tip: b.dataset.tooltip, text: b.querySelector(".picker__text").textContent }; })()`);
      t.assert(range.text.length > 0 && range.tip.startsWith(`${range.text}, `), `A10: the tooltip "${range.tip}" starts with the range "${range.text}"`);

      // D6: the close button of a notice and of a dialog, and the remove button of a chip, have a tooltip.
      await p.eval(`${pageModule("ui.js")}.then((ui) => { ui.notify({ text: "B516 notice", key: "b516" }); ui.openDialog({ title: "B516 dialog", build() {} }); })`);
      await p.waitSel(".dialog[open]");
      t.eq(await p.eval(`[document.querySelector('[data-notice-key="b516"] .notice__close').dataset.tooltip, document.querySelector(".dialog[open] .dialog__close").dataset.tooltip]`), ["Close", "Close"], "D6: the close buttons have a tooltip");
      await p.press("Escape");
      await p.waitGone(".dialog[open]");
      t.eq(await p.eval(`[...document.querySelectorAll('[data-testid="variable-env-remove"]')].map((b) => b.dataset.tooltip)`), ["Remove", "Remove"], "D6: the remove button of each chip has a tooltip");

      // D15: the refresh button has aria-busy while the queries run.
      const hold = p.holdWhen((r) => r.method === "POST" && /\/panels\/\d+\/query$/.test(r.url));
      await p.click(tid("refresh-now"));
      await p.waitFor(`document.querySelector('[data-testid="refresh-now"]').getAttribute("aria-busy") === "true"`, { what: "D15: aria-busy true while the queries run" });
      hold.release();
      await p.waitFor(`document.querySelector('[data-testid="refresh-now"]').getAttribute("aria-busy") === "false"`, { what: "D15: aria-busy false after the queries" });

      // D6: the remove button of an ad hoc filter.
      const s = await t.ownServer("adhoc", { chLines: ['adhoc_columns      = ["node"]'] });
      const adhoc = doc("imp516a", "Ad hoc", [section(null, [panel(1, "table", "Rows", ["SELECT count() AS n", "FROM analytics.seed", "WHERE $__adhocFilters"], { grid: { x: 0, y: 0, w: 12, h: 6 } })])], {
        variables: [{ kind: "adhoc", name: "filters", label: "Filters", hide: "none", source: "prod", keys: ["node"] }],
      });
      await ensure(t, adhoc, s);
      const q = await t.page({ width: 1440, height: 900 });
      await q.goto(`${s.url}d/imp516a?${t.range}&var-filters=node%7C%3D%7Cv1`);
      await q.idle();
      await q.waitSel(`${tid("variable-filters-filter")} .adhoc__remove`);
      t.eq(await q.eval(`document.querySelector('[data-testid="variable-filters-filter"] .adhoc__remove').dataset.tooltip`), "Remove filter", "D6: the remove button of an ad hoc filter has a tooltip");
    },
  },
  {
    id: "B517",
    name: "forced colours: each checked, pressed, chosen or selected state of the shared components differs from the state off (9.26)",
    async run(t) {
      const p = await t.page({ width: 1280, height: 900 });
      await p.goto(t.url());
      await p.idle();
      await p.eval(`document.getElementById("app-main").insertAdjacentHTML("afterbegin", ${JSON.stringify(FORCED_FIXTURE)}); document.getElementById("cb-mixed").indeterminate = true;`);
      for (const scheme of ["light", "dark"]) {
        for (const theme of ["light", "dark"]) {
          await p.eval(`document.documentElement.setAttribute("data-theme", ${JSON.stringify(theme)})`);
          await p.send("Emulation.setEmulatedMedia", { features: [{ name: "forced-colors", value: "active" }, { name: "prefers-color-scheme", value: scheme }] });
          await sleep(100);
          const looks = await p.eval(`(${JSON.stringify(FORCED_PAIRS)}).map(([name, on, off, pe]) => {
            const look = (sel) => { const s = getComputedStyle(document.querySelector(sel), pe); return [s.backgroundColor, s.backgroundImage, s.borderTopColor, s.borderBottomColor, s.outlineStyle === "none" ? "none" : s.outlineColor, s.boxShadow].join(" | "); };
            return [name, look(on), look(off)];
          })`);
          for (const [name, on, off] of looks) t.assert(on !== off, `C5, D3 (${scheme} system, ${theme} theme): ${name} looks like the state off: ${on}`);
        }
      }
      await p.send("Emulation.setEmulatedMedia", { features: [] });
    },
  },
  {
    id: "B518",
    name: "a dashboard on a touch screen, a narrow screen and paper: the panel menu, the ellipsis of a variable label, a placed variable, a long dialog title, no skip link in print (9.8, 9.10, 9.11, 9.26)",
    async run(t) {
      // A2: on a touch screen (touch emulation: no hover, a coarse pointer) the menu button of a panel always shows.
      const p = await openDash(t, { width: 390, height: 844 });
      await p.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
      await sleep(400);
      t.eq(await p.eval(`[matchMedia("(hover: none)").matches, matchMedia("(pointer: coarse)").matches]`), [true, true], "the touch emulation has no hover and a coarse pointer");
      t.eq(await p.eval(`getComputedStyle(document.querySelector('[data-testid="panel-1-menu"]')).opacity`), "1", "A2: on a touch screen, the menu button of a panel shows");
      await p.send("Emulation.setTouchEmulationEnabled", { enabled: false });
      await withMouse(t, "mouse", async (m) => {
        t.eq(await m.eval(`getComputedStyle(document.querySelector('[data-testid="panel-1-menu"]')).opacity`), "0", "with a mouse, the menu button shows only on hover");
        await hover(m, tid("panel-1"));
        await sleep(400);
        t.eq(await m.eval(`getComputedStyle(document.querySelector('[data-testid="panel-1-menu"]')).opacity`), "1", "with a mouse, a hover of the panel shows its menu button");
      });

      // A14: at 390 px a long label of a variable ends with an ellipsis, in the bar and in a placed control.
      const labels = await p.eval(`[...document.querySelectorAll(".var__label")].map((e) => { const s = getComputedStyle(e); return { text: e.textContent, block: s.display === "block", ellipsis: s.textOverflow === "ellipsis" && s.overflow === "hidden", cut: e.scrollWidth > e.clientWidth }; })`);
      for (const name of ["Environment of the cluster", "Zone of the data centre"]) {
        const l = labels.find((x) => x.text === name);
        t.assert(l && l.cut, `the label "${name}" is cut at 390 px: ${JSON.stringify(l)}`);
        t.assert(l.block && l.ellipsis, `A14: the cut label "${name}" ends with an ellipsis: ${JSON.stringify(l)}`);
      }

      // A16: at 768 px a placed variable of 2 rows keeps the height of its rows beside a stat of 6 rows.
      await p.send("Emulation.setDeviceMetricsOverride", { width: 768, height: 1000, deviceScaleFactor: 1, mobile: false });
      await sleep(300);
      const h = await p.eval(`[document.querySelector('[data-testid="placement-zone"]').getBoundingClientRect().height, document.querySelector('[data-testid="panel-1"]').getBoundingClientRect().height, document.querySelector('[data-testid="placement-zone"]').getBoundingClientRect().top === document.querySelector('[data-testid="panel-1"]').getBoundingClientRect().top]`);
      t.assert(h[2], `the placed variable and the stat share a row at 768 px: ${JSON.stringify(h)}`);
      t.assert(Math.abs(h[0] - 68) <= 1 && h[1] > 150, `A16: the placed variable is 68 px high (2 rows), not the height of the stat beside it: ${JSON.stringify(h)}`);

      // B12: a long title with no space wraps in a dialog and in a drawer; the dialog has no horizontal scroll.
      await p.send("Emulation.setDeviceMetricsOverride", { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
      await sleep(200);
      const title = "x".repeat(240);
      for (const drawer of [false, true]) {
        await p.eval(`${pageModule("ui.js")}.then((ui) => ui.openDialog({ title: ${JSON.stringify(title)}, drawer: ${drawer}, build() {} }))`);
        await p.waitSel(".dialog[open]");
        const d = await p.eval(`(() => { const d = document.querySelector(".dialog[open]"); const head = d.querySelector(".dialog__head"); const close = d.querySelector(".dialog__close").getBoundingClientRect(); const box = d.getBoundingClientRect(); return { sw: d.scrollWidth, cw: d.clientWidth, hsw: head.scrollWidth, hcw: head.clientWidth, closeIn: close.right <= box.right + 0.5 && close.top < box.top + 48 }; })()`);
        t.assert(d.sw <= d.cw && d.hsw <= d.hcw, `B12: a long title fits the ${drawer ? "drawer" : "dialog"}: ${JSON.stringify(d)}`);
        t.assert(d.closeIn, `B12: the close button stays at the top right of the ${drawer ? "drawer" : "dialog"}: ${JSON.stringify(d)}`);
        await p.press("Escape");
        await p.waitGone(".dialog[open]");
      }

      // A8: the skip link does not print.
      await p.send("Emulation.setEmulatedMedia", { media: "print" });
      t.eq(await p.eval(`getComputedStyle(document.getElementById("skip-link")).display`), "none", "A8: the skip link does not print");
      await p.send("Emulation.setEmulatedMedia", { media: "" });
    },
  },
  {
    id: "B519",
    name: "the list page: the names and tooltips of the sort and the tag filter, a long tag, a right-to-left title, the heading levels, the empty place, the print of the tags (9.6, 9.7, 9.26)",
    timeout: 180000,
    async run(t) {
      const s = await t.ownServer("list", { prepare: listVolume, serverLines: ["list_filters_min_dashboards = 0"] });
      const p = await t.page({ width: 1440, height: 900 });
      await p.goto(s.url);
      await p.idle();
      await p.waitFor(`document.querySelectorAll('article[data-testid^="row-"]').length === 6`, { what: "six cards" });

      // C14, D5: the names hold the visible text of the sort and of the active tag.
      t.eq(await nameOf(p, tid("list-sort")), "Sort: Alphabetically (A–Z)", "C14: the name of the sort holds A–Z");
      await p.click(`${tid("row-root-one")} .list-tag`);
      await p.waitFor(`document.querySelector('[data-testid="list-tag-filter"]').textContent.includes("ops")`, { what: "the tag filter shows ops" });
      t.eq(await nameOf(p, tid("list-tag-filter")), "Filter by tag: ops", "C14: the name of the tag filter holds the tag");
      await p.click(tid("list-tag-filter"));
      await p.waitSel(tid("list-tag-menu"));
      await p.click(`${tid("tag-filter-ops")}`);
      await p.waitFor(`document.querySelectorAll('article[data-testid^="row-"]').length === 6`, { what: "the filter is off" });

      // C4: the tooltip shows only when the buttons show their icon only.
      await keyFocus(p, tid("list-sort"));
      t.eq(await tipShown(p, tid("list-sort")), false, "C4: at 1440 px the sort shows its text and no tooltip");
      await p.send("Emulation.setDeviceMetricsOverride", { width: 1100, height: 900, deviceScaleFactor: 1, mobile: false });
      await sleep(250);
      await keyFocus(p, tid("list-sort"));
      t.eq(await tipShown(p, tid("list-sort")), true, "C4: at 1100 px the sort shows its icon only and its tooltip");
      t.eq(await p.eval(`document.querySelector('[data-testid="list-sort"]').dataset.tooltip`), "Sort: Alphabetically (A–Z)", "C4: the tooltip is the name");
      await keyFocus(p, tid("list-tag-filter"));
      t.eq(await tipShown(p, tid("list-tag-filter")), true, "C4: at 1100 px the tag filter shows its tooltip");
      await p.eval(`document.activeElement.blur()`);

      // C8: a right-to-left title shows its start; a short one stays at the left edge.
      const rtl = await p.eval(`(() => { const a = document.querySelector('[data-testid="row-rtl-one"] .card__link'); return { dir: getComputedStyle(a).direction, align: getComputedStyle(a).textAlign, cut: a.scrollWidth > a.clientWidth }; })()`);
      t.eq([rtl.dir, rtl.align], ["rtl", "left"], "C8: the title of the card is right to left and stays at the left edge");

      // C13: the headings: h1, then no level is skipped. A folder heading is named by its title only.
      const heads = await p.eval(`[...document.querySelectorAll("#app-main h1, #app-main h2, #app-main h3, #app-main h4, #app-main h5")].map((h) => Number(h.tagName[1]))`);
      t.eq(heads[0], 1, "C13: the first heading is h1");
      for (let i = 1; i < heads.length; i++) t.assert(heads[i] <= heads[i - 1] + 1, `C13: no heading level is skipped: ${heads.join(" ")}`);
      t.assert(heads.includes(3), `C13: a card of a folder is h3, below the folder heading h2 (no wrapper folder): ${heads.join(" ")}`);
      // The heading is in capitals (text-transform), and the accessibility tree gives the text as it shows.
      t.eq((await nameOf(p, `${tid("folder-alpha")} .group__head`)).toLowerCase(), "alpha", "C13: the name of a folder heading is its title, not the name of its menu");

      // C13: the place of the header is empty on the list: it is not a landmark.
      t.eq(await p.eval(`[document.querySelector("nav.location").childElementCount, document.querySelector("nav.location").getAttribute("aria-hidden")]`), [0, "true"], "C13: the empty place is hidden from assistive technology");

      // C7: at 390 px a long tag ends with an ellipsis in its card, and the page does not scroll sideways.
      await p.send("Emulation.setDeviceMetricsOverride", { width: 390, height: 844, deviceScaleFactor: 1, mobile: false });
      await sleep(300);
      const tag = await p.eval(`(() => { const main = document.getElementById("app-main"); const c = [...document.querySelectorAll('[data-testid="row-rtl-one"] .list-tag')].find((x) => x.textContent === ${JSON.stringify(LONG_TAG)}); const card = c.closest(".card").getBoundingClientRect(); const r = c.getBoundingClientRect(); return { sw: main.scrollWidth, cw: main.clientWidth, inside: r.right <= card.right + 0.5, ellipsis: getComputedStyle(c).textOverflow, title: c.title }; })()`);
      t.assert(tag.sw <= tag.cw, `C7: no horizontal scroll at 390 px: ${JSON.stringify(tag)}`);
      t.assert(tag.inside && tag.ellipsis === "ellipsis" && tag.title.includes(LONG_TAG), `C7: the long tag ends with an ellipsis inside its card: ${JSON.stringify(tag)}`);

      // C12: in print, the tag text has 4.5:1 on paper, and the card menus and the skip link do not print.
      await p.send("Emulation.setDeviceMetricsOverride", { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
      await p.eval(`document.documentElement.setAttribute("data-theme", "dark")`);
      await p.send("Emulation.setEmulatedMedia", { media: "print" });
      await sleep(150);
      const print = await p.eval(`(() => {
        const lin = (c) => { const v = c / 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; };
        // A colour of color-mix() computes to color(srgb r g b / a) with parts from 0 to 1; the other colours compute to rgb() or rgba().
        const rgb = (s) => {
          const m = /rgba?\\(([^)]*)\\)/.exec(s);
          if (m) { const n = m[1].split(/[ ,\\/]+/).filter(Boolean).map(Number); return [n[0], n[1], n[2], n.length > 3 ? n[3] : 1]; }
          const [c, a] = /color\\(srgb ([^)]*)\\)/.exec(s)[1].split("/");
          return [...c.trim().split(/\\s+/).map((x) => Number(x) * 255), a === undefined ? 1 : Number(a)];
        };
        const over = (f, b) => [0, 1, 2].map((i) => f[i] * f[3] + b[i] * (1 - f[3]));
        const lum = (c) => 0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2]);
        const ratio = (a, b) => { const x = lum(a); const y = lum(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05); };
        const paper = [255, 255, 255];
        const tags = [...document.querySelectorAll(".list-tag")].map((e) => { const s = getComputedStyle(e); const fill = over(rgb(s.backgroundColor), paper); return ratio(over(rgb(s.color), fill), fill); });
        const shown = (sel) => [...document.querySelectorAll(sel)].some((e) => getComputedStyle(e).display !== "none");
        return { least: Math.min(...tags), more: shown(".card__more"), skip: shown("#skip-link") };
      })()`);
      t.assert(print.least >= 4.5, `C12: the tag text has 4.5:1 on paper in print from the dark theme: ${print.least.toFixed(2)}:1`);
      t.eq([print.more, print.skip], [false, false], "C12: the card menus and the skip link do not print");
      await p.send("Emulation.setEmulatedMedia", { media: "" });
    },
  },
  {
    id: "B520",
    name: "the full pages of a refused dashboard, a lost session and a server that does not answer have a heading and a page title (9.6, 9.26)",
    async run(t) {
      await ensure(t, shellDoc(UID));
      const json = (status, code) => ({ status, headers: { "Content-Type": "application/json" }, body: JSON.stringify({ error: { code, message: "Refused.", retryable: false } }) });
      // A refused dashboard (403).
      const p = await t.page();
      t.allow(p, /Failed to load resource/);
      p.fulfillWhen((r) => r.method === "GET" && new RegExp(`/api/dashboards/${UID}(\\\\?|$)`).test(r.url), json(403, "forbidden"));
      await p.goto(t.dash(UID));
      await p.waitSel(tid("dashboard-forbidden"));
      t.eq(await p.eval(`[document.querySelector('[data-testid="dashboard-forbidden"] h1')?.textContent ?? null, document.title]`), ["You have no access to this dashboard.", "No access - Hune"], "C13: the page of a refused dashboard has a heading and a title");
      // A lost session (401).
      const q = await t.page();
      t.allow(q, /Failed to load resource/);
      q.fulfillWhen((r) => /\/api\/session(\?|$)/.test(r.url), json(401, "unauthenticated"));
      await q.goto(t.dash(UID));
      await q.waitSel(tid("unauthorized"));
      t.eq(await q.eval(`[document.querySelector('[data-testid="unauthorized"] h1')?.textContent ?? null, document.title]`), ["You are not signed in, or your session ended. Reload the page.", "Not signed in - Hune"], "C13: the page of a lost session has a heading and a title");
      // A server that does not answer.
      const r = await t.page();
      t.allow(r, /Failed to load resource|ERR_FAILED|net::/);
      r.failWhen((x) => /\/api\/session(\?|$)/.test(x.url));
      await r.goto(t.url());
      await r.waitSel(tid("no-answer"));
      t.eq(await r.eval(`[document.querySelector('[data-testid="no-answer"] h1')?.textContent ?? null, document.title]`), ["Hune does not answer.", "Hune does not answer - Hune"], "C13: the page of a server that does not answer has a heading and a title");
    },
  },
];
