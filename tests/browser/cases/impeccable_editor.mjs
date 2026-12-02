// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases B528 to B532: the fixes of the editor from the Impeccable audit of Hune 0.6.1 (lot E of 0.6.2).
// Each check names its finding (B01 to B24 of the audit of the editor). The forms that a fake DOM can build have their checks in
// tests/frontend/impeccable_editor_forms.test.mjs.
import { SQL, doc, panel, section } from "../lib/docs.mjs";
import { addItem, byLabel, draftOf, enterEdit, makeSeed, moreItem, setPanelTitle, waitDraft } from "../lib/ed.mjs";
import { sleep, waitPanelsReady } from "../lib/h.mjs";

/**
 * A collector of checks: a failed check does not stop the case, so one run gives the line of each finding. `done()` fails the case with
 * every failed check.
 */
function soft(t) {
  const fails = [];
  return {
    assert(cond, msg) {
      if (!cond) fails.push(msg);
    },
    eq(actual, expected, msg = "") {
      const a = JSON.stringify(actual);
      const e = JSON.stringify(expected);
      if (a !== e) fails.push(`${msg} expected ${e}, got ${a}`);
    },
    done() {
      t.assert(fails.length === 0, `${fails.length} failed: ${fails.join(" | ")}`);
    },
  };
}

/** Waits for two painted frames. */
const painted = (p) => p.eval("new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)))");

async function setSize(p, width, height) {
  await p.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false });
  await sleep(350);
}

// The page code: the texts of the nodes that `aria-describedby` of the element names.
const DESCRIBED = (sel) => `(() => {
  const e = document.querySelector(${JSON.stringify(sel)});
  if (!e) return null;
  return (e.getAttribute("aria-describedby") || "").split(" ").filter(Boolean).map((id) => { const d = document.getElementById(id); return d ? d.textContent.trim() : "<missing " + id + ">"; });
})()`;

/** Checks that the control `sel` has `aria-invalid="true"` and names an error line with the text `text` (B06). */
async function linkedError(t, p, sel, text, what) {
  const invalid = await p.attr(sel, "aria-invalid");
  const described = await p.eval(DESCRIBED(sel));
  t.assert(invalid === "true", `B06 ${what}: aria-invalid is "true", got ${JSON.stringify(invalid)}`);
  t.assert(Array.isArray(described) && described.includes(text), `B06 ${what}: aria-describedby names the line "${text}": ${JSON.stringify(described)}`);
}

// The page code: what has the focus (its test id, else its tag and class).
const FOCUS = `(() => { const e = document.activeElement; if (!e || e === document.body) return "BODY"; return e.dataset.testid || (e.tagName + "." + e.className); })()`;

// The page code: the tabs of a tab list and their panel (B07).
const TABS = (list) => `(() => {
  const tabs = [...document.querySelectorAll(${JSON.stringify(list)} + ' [role="tab"]')];
  const sel = tabs.find((x) => x.getAttribute("aria-selected") === "true");
  const panels = tabs.map((x) => x.getAttribute("aria-controls")).filter(Boolean).map((id) => document.getElementById(id));
  const shown = panels.find((x) => x && !x.hidden) || null;
  return {
    ids: tabs.map((x) => x.id || null),
    controls: tabs.map((x) => x.getAttribute("aria-controls")),
    tabIndex: tabs.map((x) => x.tabIndex),
    selected: sel ? sel.id || null : null,
    panelRole: shown ? shown.getAttribute("role") : null,
    panelLabel: shown ? shown.getAttribute("aria-labelledby") : null,
  };
})()`;

function checkTabs(t, tabs, what, { roving = true } = {}) {
  t.assert(tabs.ids.every(Boolean), `B07 ${what}: each tab has an id: ${JSON.stringify(tabs.ids)}`);
  t.assert(tabs.controls.every(Boolean), `B07 ${what}: each tab has aria-controls: ${JSON.stringify(tabs.controls)}`);
  t.eq(tabs.panelRole, "tabpanel", `B07 ${what}: the panel of the selected tab has role="tabpanel"`);
  t.eq(tabs.panelLabel, tabs.selected, `B07 ${what}: the panel is labelled by the selected tab`);
  if (roving) t.eq(tabs.tabIndex.filter((n) => n === 0).length, 1, `B07 ${what}: one tab is a stop of the Tab key: ${JSON.stringify(tabs.tabIndex)}`);
}

// The page code: the box of the tab strip of the settings view (B01).
const STRIP = `(() => {
  const s = document.querySelector(".settings__tabs");
  const r = s.getBoundingClientRect();
  const cs = getComputedStyle(s);
  const tabs = [...s.querySelectorAll('[role="tab"]')].map((x) => { const b = x.getBoundingClientRect(); return { h: Math.round(b.height), visible: b.top >= r.top - 1 && b.bottom <= r.bottom + 1 }; });
  // A vertical scroll bar takes width from the box: the width of the box less its borders and its client width.
  const bar = Math.round(s.offsetWidth - parseFloat(cs.borderLeftWidth) - parseFloat(cs.borderRightWidth) - s.clientWidth);
  return { height: Math.round(r.height * 10) / 10, client: s.clientHeight, scroll: s.scrollHeight, overflowY: cs.overflowY, bar, tabs };
})()`;
// The strip has no vertical scroll: no scroll bar, and the browser does not let the person scroll it (B01).
const noScroll = (x) => x.bar === 0 && (x.overflowY === "hidden" || x.overflowY === "clip" || x.scroll <= x.client);

// Opens the menu of a panel or of a section in the edit grid, and selects one item.
async function menuItem(p, menu, item) {
  await p.click(p.tid(menu));
  await p.waitSel(`.menu ${p.tid(item)}`);
  await p.click(`.menu ${p.tid(item)}`);
  await p.idle();
}

// Confirms the open dialog with its button "Delete" and waits for the end of the dialog.
async function confirmDelete(p, testid) {
  await p.waitSel(p.tid(testid));
  await p.clickText(`[data-testid="${testid}"] button`, "Delete");
  await p.waitGone(p.tid(testid));
  await p.idle();
  await painted(p);
}

export const cases = [
  {
    id: "B528",
    name: "settings view: the tab strip stays 40 px on each tab with no vertical scroll (B01), tab panels (B07), linked errors of the cycle line and of the panels of an annotation (B06); the JSON view: its back control (B19) and aria-invalid (B06)",
    async run(t) {
      const c = soft(t);
      const uid = "ie528";
      await makeSeed(t, uid);
      const p = await t.open(t.dash(uid));
      // A draft with a cycle of references fails the check of the server (422): the JSON view checks the draft when it opens.
      t.allow(p, /Failed to load resource/);
      await waitPanelsReady(p, [1, 2, 3]);
      await enterEdit(p);
      await moreItem(p, "dash-settings");
      await p.waitSel(p.tid("settings-view"));
      await painted(p);

      // B01 on General: 40 px and no scroll.
      const general = await p.eval(STRIP);
      c.eq(Math.round(general.height), 40, `B01 General: the strip is 40 px: ${JSON.stringify(general)}`);
      c.assert(noScroll(general), `B01 General: no vertical scroll in the strip: ${JSON.stringify(general)}`);
      // B07: the six tabs control the body, a tab panel labelled by the selected tab.
      checkTabs(c, await p.eval(TABS(".settings__tabs")), "settings General");

      // B06: a variable in a cycle of references. The SQL area of the query has the fault.
      await p.click(p.tid("settings-tab-variables"));
      await p.waitSel(p.tid("variable-0-open"));
      checkTabs(c, await p.eval(TABS(".settings__tabs")), "settings Variables");
      await p.click(p.tid("variable-0-open"));
      await p.waitSel('[data-testid="settings-view"] [data-testid="sql-input"]');
      await p.fill('[data-testid="settings-view"] [data-testid="sql-input"]', "SELECT DISTINCT node FROM analytics.nodes WHERE node = $node");
      await p.waitFor(`(() => { const c = document.querySelector('[data-testid="variables-cycle"]'); return c && !c.hidden; })()`, { what: "the cycle line" });
      const cycle = await p.eval(`document.querySelector('[data-testid="variables-cycle"]').textContent.trim()`);
      await linkedError(c, p, '[data-testid="settings-view"] [data-testid="sql-input"]', cycle, "the SQL of a variable in a cycle");
      await p.click(p.tid("variable-back"));

      // B06: the panels of an annotation keep one panel at least. The box that the person clears has the fault.
      await p.click(p.tid("settings-tab-annotations"));
      await p.waitSel(p.tid("annotation-add"));
      await p.click(p.tid("annotation-add"));
      await p.waitSel(p.tid("annotation-form-panels-some"));
      await p.click(p.tid("annotation-form-panels-some"));
      await p.waitSel(p.tid("annotation-form-panel-1"));
      await p.click(p.tid("annotation-form-panel-1"));
      await p.waitFor(`!document.querySelector('[data-testid="annotation-form-panels-error"]').hidden`, { what: "the error of the panels" });
      await linkedError(c, p, p.tid("annotation-form-panel-1"), "Choose one panel at least.", "the last box of the panels of an annotation");
      await p.click(p.tid("annotation-back"));

      // B01 on JSON: the strip keeps its 40 px and shows its six tabs, and the JSON area still fits the window.
      await p.click(p.tid("settings-tab-json"));
      await p.waitSel(p.tid("json-text"));
      await sleep(300);
      const json = await p.eval(STRIP);
      c.eq(Math.round(json.height), 40, `B01 JSON: the strip is 40 px: ${JSON.stringify(json)}`);
      c.assert(noScroll(json), `B01 JSON: no vertical scroll in the strip: ${JSON.stringify(json)}`);
      c.assert(json.tabs.every((x) => x.visible && x.h >= 30), `B01 JSON: each tab shows in the strip: ${JSON.stringify(json.tabs)}`);
      const fit = await p.eval(`(() => { const f = document.querySelector(".jframe").getBoundingClientRect(); const m = document.getElementById("app-main"); return { bottom: f.bottom, win: innerHeight, scroll: m.scrollHeight - m.clientHeight }; })()`);
      c.assert(fit.bottom <= fit.win && fit.scroll <= 0, `B01 JSON: the JSON area fits the window: ${JSON.stringify(fit)}`);
      checkTabs(c, await p.eval(TABS(".settings__tabs")), "settings JSON");

      // The JSON view of the dashboard: B19 (the name of the back control) and B06 (aria-invalid of the area with a syntax error).
      await moreItem(p, "json-tab");
      await p.waitSel('[data-testid="json-editor"] [data-testid="editor-back"]');
      c.eq((await p.text(p.tid("editor-back"))).trim(), "Back to dashboard", "B19: the back control of the JSON view says Back to dashboard (10.2a)");
      await p.waitSel(p.tid("json-text"));
      await p.fill(p.tid("json-text"), "{");
      await p.waitFor(`document.querySelector('.ebar__status').textContent === "The JSON is not valid."`, { what: "the syntax error", timeout: 5000 });
      await linkedError(c, p, p.tid("json-text"), "The JSON is not valid.", "the dashboard JSON with a syntax error");
      c.done();
    },
  },
  {
    id: "B529",
    name: "edit grid: the focus after Move down, Move up, Duplicate and Delete of a panel and after Delete section (B04); the rename row of a section at 390 px (B18) and its linked error (B06)",
    async run(t) {
      const c = soft(t);
      const uid = "ie529";
      await makeSeed(t, uid);
      const p = await t.open(t.dash(uid));
      await waitPanelsReady(p, [1, 2, 3]);
      await enterEdit(p);
      // The panels of a section in the reading order of 10.5 (y, then x, then id).
      const ids = async (s) => [...(await draftOf(p, uid)).document.sections[s].panels].sort((a, b) => a.grid.y - b.grid.y || a.grid.x - b.grid.x || a.id - b.id).map((x) => x.id);
      const gridOf1 = (d) => d.document.sections[0].panels.find((x) => x.id === 1).grid;

      // Move down, then Move up: the focus stays on the menu button of the panel that moved.
      await menuItem(p, "panel-1-menu", "panel-1-down");
      await waitDraft(p, uid, (d) => gridOf1(d).x !== 0 || gridOf1(d).y !== 0);
      c.eq(await p.eval(FOCUS), "panel-1-menu", "B04: after Move down the focus is on the menu button of the panel");
      await menuItem(p, "panel-1-menu", "panel-1-up");
      await p.waitFor(`(() => { const d = JSON.parse(localStorage.getItem("hune.draft.v1.${uid}") || "null"); const g = d && d.document.sections[0].panels.find((x) => x.id === 1).grid; return !d || (g.x === 0 && g.y === 0); })()`, { what: "panel 1 is first again" });
      c.eq(await p.eval(FOCUS), "panel-1-menu", "B04: after Move up the focus is on the menu button of the panel");

      // Duplicate: the focus goes to the menu button of the copy.
      await menuItem(p, "panel-1-menu", "panel-1-duplicate");
      const after = (await waitDraft(p, uid, (d) => d.document.sections[0].panels.length === 3)).document.sections[0].panels.map((x) => x.id);
      const copy = after.find((id) => id !== 1 && id !== 3);
      c.eq(await p.eval(FOCUS), `panel-${copy}-menu`, "B04: after Duplicate the focus is on the menu button of the copy");

      // Delete a panel: the menu button of the next panel of the section.
      const order = await ids(0);
      const next = order[order.indexOf(3) + 1];
      t.assert(next !== undefined, `panel 3 has a next panel: ${JSON.stringify(order)}`);
      await menuItem(p, "panel-3-menu", "panel-3-delete");
      await confirmDelete(p, "delete-panel-dialog");
      c.eq(await p.eval(FOCUS), `panel-${next}-menu`, "B04: after Delete the focus is on the menu button of the next panel of the section");
      // The last panel of a section: "Add panel here" of the section.
      await menuItem(p, "panel-2-menu", "panel-2-delete");
      await confirmDelete(p, "delete-panel-dialog");
      c.eq(await p.eval(FOCUS), "section-1-add-panel", "B04: after Delete of the last panel the focus is on Add panel here of the section");

      // Delete section: the toggle of the next section.
      await addItem(p, "add-section");
      await p.waitSel('[data-testid="section-2"] .section__toggle');
      await p.idle();
      await menuItem(p, "section-1-menu", "section-1-delete");
      await confirmDelete(p, "delete-section-dialog");
      c.eq(await p.eval(`document.activeElement === document.querySelector('[data-testid="section-1"] .section__toggle')`), true, `B04: after Delete section the focus is on the toggle of the next section, not ${await p.eval(FOCUS)}`);

      // B18 and B06: the rename row of a section at 390 px. The hint and the error go under the input, and the input names the error.
      await setSize(p, 390, 844);
      await p.click(p.tid("section-1-rename"));
      const input = p.tid("section-1-title-input");
      await p.waitSel(input);
      await p.fill(input, "");
      await p.press("Enter");
      await p.waitFor(`(() => { const e = document.querySelector('[data-testid="section-1"] .section__head .field-error'); return e && !e.hidden; })()`, { what: "the error of an empty title" });
      await linkedError(c, p, input, "The title cannot be empty.", "the rename of a section");
      const row = await p.eval(`(() => {
        const head = document.querySelector('[data-testid="section-1"] .section__head');
        const box = (e) => { const r = e.getBoundingClientRect(); return { top: Math.round(r.top), bottom: Math.round(r.bottom), w: Math.round(r.width) }; };
        return { head: box(head), input: box(head.querySelector(".input")), hint: box(head.querySelector(".section__hint")), err: box(head.querySelector(".field-error")), scroll: document.documentElement.scrollWidth - document.documentElement.clientWidth };
      })()`);
      c.assert(row.hint.top >= row.input.bottom && row.err.top >= row.input.bottom, `B18 390: the hint and the error are under the input: ${JSON.stringify(row)}`);
      c.assert(row.hint.w >= row.input.w && row.err.w >= row.input.w, `B18 390: the hint and the error take the width of the row: ${JSON.stringify(row)}`);
      c.assert(row.scroll <= 0, `B18 390: no horizontal scroll: ${JSON.stringify(row)}`);
      await p.press("Escape");
      c.done();
    },
  },
  {
    id: "B530",
    name: "panel editor: tab panels (B07), the eye of a chip (B08), the note of Query options (B09), the status line (B17), the targets of the chips and of Instant (B21), linked errors of Reuse, Position and the panel JSON (B06)",
    async run(t) {
      const c = soft(t);
      const uid = "ie530";
      const d = doc(uid, "Panel editor fixes", [section(null, [panel(1, "table", "Only query", SQL.table, { grid: { x: 0, y: 0, w: 12, h: 8 } })])]);
      const created = await t.api.create("transit", d);
      t.assert(created.status === 201, `create ${uid}: ${created.status} ${created.text.slice(0, 300)}`);
      const p = await t.page({ width: 1440, height: 900 });
      await p.goto(t.dash(uid, "refresh=off&edit=1&editPanel=1"));
      await p.idle();
      await p.waitSel(p.tid("query-options"));
      await painted(p);

      // B07: Query, Panel and JSON control the lower body, a tab panel labelled by the selected tab.
      checkTabs(c, await p.eval(TABS(".peditor__tabs")), "panel editor Query");

      // B17: the status line has no key hint (the Run button keeps its tooltip).
      const status = (await p.text(`${p.tid("query-status")} .qstatus__text`)).trim();
      c.eq(status, "Run the query to see the data.", "B17: the status line under the SQL area");

      // B09: the button "Query options" is described by its hidden note, and has no title that repeats its name.
      c.eq(await p.attr(p.tid("query-options"), "title"), null, "B09: no title on Query options");
      const noteId = await p.attr(p.tid("query-options-note"), "id");
      c.assert(noteId, "B09: the note has an id");
      c.eq(await p.attr(p.tid("query-options"), "aria-describedby"), noteId, "B09: the button names its note in aria-describedby");

      // B21: each part of a chip and the check "Instant" are 24 px high at least.
      const chips = await p.eval(`[...document.querySelectorAll(".qchip button")].map((b) => Math.round(b.getBoundingClientRect().height * 10) / 10)`);
      c.assert(chips.length >= 2 && chips.every((h) => h >= 24), `B21: the buttons of the chip are 24 px high at least: ${JSON.stringify(chips)}`);
      const instant = await p.eval(`(() => { const item = document.querySelector(".qbar__item--check"); item.hidden = false; const h = item.querySelector(".check").getBoundingClientRect().height; item.hidden = true; return Math.round(h * 10) / 10; })()`);
      c.assert(instant >= 24, `B21: the check Instant is 24 px high at least: ${instant}`);

      // B08: the eye keeps its name; aria-pressed gives the state.
      const eye = p.tid("query-hide-A");
      c.eq([await p.attr(eye, "aria-label"), await p.attr(eye, "aria-pressed")], ["Hide query A", "false"], "B08: a shown query");
      await p.click(eye);
      await p.waitFor(`document.querySelector('[data-testid="query-hide-A"]').getAttribute("aria-pressed") === "true"`, { what: "the query is hidden" });
      c.eq(await p.attr(eye, "aria-label"), "Hide query A", "B08: a hidden query keeps the name Hide query A");
      await p.click(eye);
      await p.waitFor(`document.querySelector('[data-testid="query-hide-A"]').getAttribute("aria-pressed") === "false"`, { what: "the query is shown again" });

      // B06: "Reuse a panel" with no other panel that has a query. The error names the choice.
      await p.click(p.tid("query-options"));
      await p.clickText('[data-testid="query-options-pop"] .seg__item', "Reuse a panel");
      await p.waitFor(`[...document.querySelectorAll('.qarea > .field-error')].some((e) => !e.hidden)`, { what: "the error of Reuse" });
      await p.eval(`[...document.querySelectorAll('[data-testid="query-options-pop"] .seg__item')].find((b) => b.textContent.trim() === "Reuse a panel").setAttribute("data-probe", "reuse")`);
      await linkedError(c, p, '[data-probe="reuse"]', "No other panel has a query.", "the choice Reuse a panel");
      await p.press("Escape");

      // B06: Position. The number with the fault is invalid and names the shared line.
      const x = await byLabel(p, "x", ".peditor__options");
      await p.fill(x, "30");
      await sleep(450);
      await linkedError(c, p, x, "x must be a whole number from 0 to 23. x + w must be 24 or less.", "the field x of Position");
      await p.fill(x, "0");
      await sleep(450);
      c.eq(await p.attr(x, "aria-invalid"), null, "B06: a valid position clears aria-invalid");

      // B06: the panel JSON with a syntax error; B07 on the tab JSON.
      await p.click(p.tid("tab-json"));
      await p.waitSel(p.tid("panel-json"));
      checkTabs(c, await p.eval(TABS(".peditor__tabs")), "panel editor JSON");
      await p.fill(p.tid("panel-json"), '{"id": 1,');
      await p.waitFor(`[...document.querySelectorAll('[data-testid="panel-editor"] .jarea + .field-error, [data-testid="panel-editor"] .field-error')].some((e) => !e.hidden && /Line \\d+, column \\d+/.test(e.textContent))`, { what: "the syntax error" });
      const syntax = await p.eval(`[...document.querySelectorAll('[data-testid="panel-editor"] .field-error')].find((e) => !e.hidden && /Line \\d+, column \\d+/.test(e.textContent)).textContent.trim()`);
      await linkedError(c, p, p.tid("panel-json"), syntax, "the panel JSON with a syntax error");
      c.done();
    },
  },
  {
    id: "B531",
    name: "save drawer: tab panels and one tab stop (B07); conflict screen: each choice names its hint (B22), the copy icon of the draft panel (B19)",
    async run(t) {
      const c = soft(t);
      const uid = "ie531";
      const seed = await makeSeed(t, uid);
      const p = await t.open(t.dash(uid));
      await waitPanelsReady(p, [1, 2, 3]);
      await enterEdit(p);
      await setPanelTitle(p, 2, "Mine");
      await waitDraft(p, uid, (d) => d.document.sections[1].panels[0].title === "Mine");

      // B07: the drawer has two tabs, one stop of the Tab key, and tab panels labelled by their tab.
      await p.click(p.tid("save-button"));
      await p.waitSel(p.tid("save-dialog"));
      checkTabs(c, await p.eval(TABS('[data-testid="save-dialog"]')), "save drawer Details");
      await p.focus(p.tid("save-tab-details"));
      await p.press("ArrowRight");
      await p.waitFor(`document.querySelector('[data-testid="save-tab-changes"]').getAttribute("aria-selected") === "true"`, { what: "the tab Changes" });
      checkTabs(c, await p.eval(TABS('[data-testid="save-dialog"]')), "save drawer Changes");
      await p.press("ArrowLeft");
      await p.press("Escape");
      await p.waitGone(p.tid("save-dialog"));

      // A second writer saves first: the save gives the conflict screen.
      const theirs = (await t.api.dashboard(uid)).json.document;
      theirs.sections[1].panels[0].title = "Theirs";
      const r = await t.api.save(uid, seed.etag, theirs, "their change");
      t.assert(r.status === 200, `their save: ${r.status} ${r.text.slice(0, 200)}`);
      t.allow(p, /Failed to load resource/);
      await p.click(p.tid("save-button"));
      await p.waitSel(p.tid("save-dialog"));
      await p.click(p.tid("save-confirm"));
      await p.waitSel(p.tid("conflict-screen"));
      await p.idle();
      const hints = await p.eval(`[...document.querySelectorAll('[data-testid="conflict-screen"] .conflict__choice > button')].map((b) => ({ id: b.dataset.testid, hint: (b.parentElement.querySelector(".conflict__hint") || {}).textContent || null, described: (b.getAttribute("aria-describedby") || "").split(" ").filter(Boolean).map((id) => (document.getElementById(id) || {}).textContent || null) }))`);
      t.assert(hints.length === 3, `three choices: ${JSON.stringify(hints)}`);
      for (const h of hints) c.assert(h.hint && h.described.includes(h.hint), `B22: the choice ${h.id} names its hint: ${JSON.stringify(h)}`);

      // B19: the button Copy of the draft panel has the copy glyph.
      await p.click(p.tid("conflict-load-theirs"));
      await p.waitSel(p.tid("draft-panel"));
      const glyph = await p.eval(`(() => { const b = [...document.querySelectorAll('[data-testid="draft-panel"] button')].find((x) => x.textContent.trim() === "Copy"); return b ? b.querySelector("use").getAttribute("href") : null; })()`);
      c.assert(/copy$/.test(glyph || ""), `B19: the Copy button of the draft panel has the glyph copy: ${glyph}`);
      c.done();
    },
  },
  {
    id: "B532",
    name: "list page dialogs: the necessary title (B23), the error lines linked to their control (B06), the focus on the file of the import (B24)",
    async run(t) {
      const c = soft(t);
      await makeSeed(t, "ie532");
      const p = await t.open(t.url(""));
      await p.waitSel(p.tid("list-new-menu"));
      const menu = async (id) => {
        await p.click(p.tid("list-new-menu"));
        await p.waitSel(`.menu ${p.tid(id)}`);
        await p.click(`.menu ${p.tid(id)}`);
      };

      // New dashboard: the title is necessary, and its error names the title.
      await menu("new-dashboard");
      await p.waitSel(p.tid("new-dashboard-dialog"));
      c.eq(await p.attr(p.tid("new-title"), "aria-required"), "true", "B23: the title of New dashboard has aria-required");
      await p.clickText('[data-testid="new-dashboard-dialog"] button', "Create");
      await p.waitFor(`[...document.querySelectorAll('[data-testid="new-dashboard-dialog"] .field-error')].some((e) => !e.hidden)`, { what: "the error of an empty title" });
      await linkedError(c, p, p.tid("new-title"), "The title is necessary and has 256 characters at most.", "the title of New dashboard");
      await p.press("Escape");
      await p.waitGone(p.tid("new-dashboard-dialog"));

      // New folder: the same rules.
      await menu("new-folder");
      await p.waitSel(p.tid("new-folder-dialog"));
      c.eq(await p.attr(p.tid("folder-title"), "aria-required"), "true", "B23: the title of New folder has aria-required");
      await p.clickText('[data-testid="new-folder-dialog"] button', "Create");
      await p.waitFor(`[...document.querySelectorAll('[data-testid="new-folder-dialog"] .field-error')].some((e) => !e.hidden)`, { what: "the error of an empty title" });
      await linkedError(c, p, p.tid("folder-title"), "The title is necessary and has 256 characters at most.", "the title of New folder");
      await p.press("Escape");
      await p.waitGone(p.tid("new-folder-dialog"));

      // Move: the select of the folder names the error line of the dialog.
      await p.click(p.tid("row-menu-ie532"));
      await p.waitSel(".menu");
      await p.clickText(".menu [role=menuitem], .menu button", "Move");
      await p.waitSel('dialog[open] [data-testid="folder-select"]');
      const moveDescribed = await p.eval(DESCRIBED('dialog[open] [data-testid="folder-select"]'));
      c.assert(Array.isArray(moveDescribed) && moveDescribed.length === 1, `B06: the select of Move names the error line of the dialog: ${JSON.stringify(moveDescribed)}`);
      await p.press("Escape");
      await p.waitGone('dialog[open] [data-testid="folder-select"]');

      // B24: the import dialog opens on its first step, the file.
      await menu("import");
      await p.waitSel(p.tid("import-dialog"));
      await p.idle();
      c.eq(await p.eval(FOCUS), "import-file", "B24: the focus is on the file input of the import dialog");
      c.done();
    },
  },
];
