// Form building blocks of the editor: fields, collapsible option groups, the type list, colour choices and the stub
// frame of a panel with a type that the page cannot draw. Markup only: no document text goes in with innerHTML.

import { PANEL_TYPES } from "./draft.js";
import { assetUrl } from "../config.js";
import { clear, el, icon, uniqueId } from "../ui.js";

let cssLoaded = null;
// The style sheets of the editor, in the order of the cascade: the copied SQL styles come before editor.css, as the old @import did.
const EDITOR_CSS = ["css/vendor/chdash/sql.css", "css/editor.css"];
// Loads css/editor.css and its SQL styles once. The dialogs of the list page need them too (fields, file input, spacing).
// The promise ends when both style sheets have loaded (or fail, or after 1.5 s): an editor view shows only after it (10.2a, rule 2).
export function loadEditorCss() {
  if (cssLoaded) return cssLoaded;
  cssLoaded = new Promise((resolve) => {
    let waiting = EDITOR_CSS.length;
    for (const path of EDITOR_CSS) {
      const link = el("link", { rel: "stylesheet", href: assetUrl(path) });
      const done = () => {
        if (--waiting === 0) resolve();
      };
      link.addEventListener("load", done, { once: true });
      link.addEventListener("error", done, { once: true });
      document.head.append(link);
    }
    setTimeout(resolve, 1500);
  });
  return cssLoaded;
}

export function ensureCss() {
  loadEditorCss();
}

export const debounced = (fn, ms) => {
  let timer = 0;
  const run = (...args) => {
    clearTimeout(timer);
    timer = setTimeout(() => fn(...args), ms);
  };
  run.flush = () => clearTimeout(timer);
  return run;
};

// A field: label, control, hint and an error line that the control refers to with aria-describedby.
export function field(label, control, { hint = null, inline = false } = {}) {
  const id = uniqueId("fld");
  const err = el("p", { class: "field-error", id: `${id}-err`, role: "alert", hidden: true });
  control.id = id;
  control.setAttribute("aria-describedby", `${id}-err`);
  const node = el("div", { class: `field${inline ? " field--inline" : ""}` },
    el("label", { class: "field__label", for: id, text: label }),
    control,
    ...(hint ? [el("span", { class: "field__hint", text: hint })] : []),
    err);
  return {
    node,
    control,
    error(text) {
      err.textContent = text || "";
      err.hidden = !text;
      if (text) control.setAttribute("aria-invalid", "true");
      else control.removeAttribute("aria-invalid");
    },
  };
}

// The controls that each error line marks with aria-invalid now.
const MARKED = new WeakMap();

/**
 * Links an error line to its controls, as `field()` above does (9.26, 10.3a). The line gets an id, and each control names it in
 * aria-describedby (the old ids stay). It returns `show(text, at)`: it writes the text, shows the line while it has a text, and sets
 * aria-invalid on `at` only. `at` is a control or a list, all the controls by default. A shared line gives the control that has the fault.
 */
export function linkError(controls, err) {
  if (!err.id) err.id = uniqueId("err");
  const link = (control) => {
    const ids = (control.getAttribute("aria-describedby") || "").split(" ").filter(Boolean);
    if (!ids.includes(err.id)) control.setAttribute("aria-describedby", [...ids, err.id].join(" "));
  };
  const all = [controls].flat();
  all.forEach(link);
  return (text, at = all) => {
    err.textContent = text || "";
    err.hidden = !text;
    for (const control of MARKED.get(err) || []) control.removeAttribute("aria-invalid");
    const marked = text ? [at].flat() : [];
    for (const control of marked) {
      link(control);
      control.setAttribute("aria-invalid", "true");
    }
    MARKED.set(err, marked);
  };
}

// A label around an existing control for a dialog: it keeps the id and the aria-describedby of the control.
export function labelled(label, control, hint = null) {
  if (!control.id) control.id = uniqueId("fld");
  return el("div", { class: "field" }, el("label", { class: "field__label", for: control.id, text: label }), control, ...(hint ? [hint] : []));
}

// An error line: only the place (a JSON pointer, or a line and a column) is a link. The rest is plain text.
export function errorLink(place, rest, onClick) {
  const link = el("button", { type: "button", class: "link-button error-link" }, el("code", { text: place }));
  link.addEventListener("click", onClick);
  return el("span", { class: "error-line" }, link, rest ? ` ${rest}` : "");
}

export function selectOf(options, value) {
  const s = el("select", { class: "input" });
  for (const [v, text] of options) s.append(el("option", { value: v, text }));
  s.value = value;
  return s;
}

// A segmented control: one pressed button in a group. Returns { el, set(value), value() }.
// segmented({ label, items: [{ value, label, icon, testid }], value, onChange(value) })
export function segmented({ label, items, value = null, onChange = null }) {
  let current = value;
  const nodes = new Map();
  const group = el("div", { class: "seg", role: "group", "aria-label": label || null });
  const paint = () => nodes.forEach((node, key) => node.setAttribute("aria-pressed", String(key === current)));
  for (const item of items) {
    const node = el("button", {
      type: "button",
      class: "seg__item",
      dataset: item.testid ? { testid: item.testid } : {},
      on: {
        click: () => {
          if (current === item.value) return;
          current = item.value;
          paint();
          if (onChange) onChange(current);
        },
      },
    }, item.icon ? icon(item.icon, 14) : null, item.label ? el("span", { text: item.label }) : null);
    if (!item.label) node.setAttribute("aria-label", item.title || String(item.value));
    nodes.set(item.value, node);
    group.append(node);
  }
  paint();
  return { el: group, set(next) { current = next; paint(); }, value: () => current };
}

// A labelled segmented control (a group of two to four exclusive choices). The group has the name, not a `for`.
export function segmentedField(label, items, value, onChange) {
  const seg = segmented({ label, items, value, onChange });
  const node = el("div", { class: "field" },
    el("span", { class: "field__label", "aria-hidden": "true", text: label }), seg.el);
  return { node, seg };
}

// A collapsible group of options. `open` is a Map that keeps the state of each group across redraws.
// The badge shows a count. `section.setBadge(text)` changes it (an empty text hides it), so a form can keep it right while the person edits.
export function optionGroup({ key, title, open, defaultOpen = false, badge = null, children }) {
  const isOpen = open.has(key) ? open.get(key) : defaultOpen;
  const bodyId = uniqueId("og");
  const badgeEl = el("span", { class: "badge", text: badge || "", hidden: !badge });
  const head = el("button", { type: "button", class: "ogroup__head", "aria-expanded": String(isOpen), "aria-controls": bodyId, dataset: { group: key } },
    icon("chevron-right", 16), el("span", { class: "ogroup__title", text: title }), badgeEl);
  const body = el("div", { class: "ogroup__body", id: bodyId, hidden: !isOpen }, ...children);
  head.addEventListener("click", () => {
    const next = head.getAttribute("aria-expanded") !== "true";
    head.setAttribute("aria-expanded", String(next));
    body.hidden = !next;
    open.set(key, next);
  });
  // The head button is inside a heading, so a screen reader can go from group to group (WAI-ARIA accordion).
  const section = el("section", { class: "ogroup" }, el("h3", { class: "ogroup__h" }, head), body);
  section.setBadge = (text) => {
    badgeEl.textContent = text || "";
    badgeEl.hidden = !text;
  };
  return section;
}

// --- the type list ---------------------------------------------------------------------------------------------------

export const TYPE_INFO = {
  table: ["Table", "Rows and columns"],
  timeseries: ["Time series", "Lines, bars and points over time"],
  stat: ["Stat", "One big value"],
  barchart: ["Bar chart", "Bars by category"],
  piechart: ["Pie chart", "Shares of a total"],
  xychart: ["XY chart", "Two numbers as points"],
  bargauge: ["Bar gauge", "Values as horizontal bars"],
  gauge: ["Gauge", "Values on a round scale"],
  state_timeline: ["State timeline", "States of each row over time"],
  status_history: ["Status history", "One cell for each sample"],
  heatmap: ["Heatmap", "Counts in a grid of time and value"],
  histogram: ["Histogram", "Counts of values in buckets"],
  logs: ["Logs", "Lines of text with time and level"],
  geomap: ["Geomap", "Markers on a map"],
  status: ["Status", "One card for the worst item"],
  treemap: ["Treemap", "Tiles sized by a number"],
  service_graph: ["Service graph", "Arrows between connected services"],
  calendar_heatmap: ["Calendar heatmap", "One cell for each day"],
  xyzchart: ["3-D chart", "Three numbers as points in a cube"],
  text: ["Text", "Markdown text, no query"],
  clock: ["Clock", "Time, countdown or count-up, no query"],
};

// A small picture of a type, drawn with CSS only (the rules are in css/editor.css).
export const glyph = (type) => el("span", { class: `tglyph tglyph--${type}`, "aria-hidden": "true" }, ...(type === "barchart" || type === "xychart" || type === "bargauge" || type === "state_timeline" || type === "status_history" || type === "heatmap" || type === "histogram" || type === "logs" ? [el("i"), el("i"), el("i"), el("i")] : []), ...(type === "stat" ? [el("b", { text: "42" })] : []));

// A visual list of the panel types. One item is pressed. `onPick(type)` runs for a new choice.
export function typeList(value, onPick) {
  const list = el("div", { class: "typelist", role: "group", "aria-label": "Visualisation", dataset: { testid: "type-list" } });
  const known = PANEL_TYPES.includes(value);
  for (const type of PANEL_TYPES) {
    const [name, text] = TYPE_INFO[type];
    const item = el("button", { type: "button", class: "typelist__item", "aria-pressed": String(type === value), title: text, dataset: { type } },
      glyph(type), el("span", { class: "typelist__text" }, el("span", { class: "typelist__name", text: name }), el("span", { class: "typelist__desc", text })));
    item.addEventListener("click", () => {
      if (type !== value) onPick(type);
    });
    list.append(item);
  }
  if (!known) list.append(el("p", { class: "field-error", role: "alert", text: `The type ${JSON.stringify(String(value))} is not a panel type. Pick one of the list.` }));
  return list;
}

// --- colours -------------------------------------------------------------------------------------------------------------

// A row of small swatches for the main named colours. A swatch is a button with the colour name as its label.
export function swatches(names, value, onPick) {
  const wrap = el("div", { class: "swatches", role: "group", "aria-label": "Named colours" });
  for (const name of names) {
    const b = el("button", { type: "button", class: "swatch", "aria-label": name, "aria-pressed": String(name === value), title: name, dataset: { color: name } });
    b.style.setProperty("--swatch-color", `var(--viz-${name})`);
    b.addEventListener("click", () => onPick(name));
    wrap.append(b);
  }
  return {
    el: wrap,
    set(next) {
      wrap.querySelectorAll(".swatch").forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.color === next)));
    },
  };
}

// The stub that stands in for a panel frame when the type is not one that the page can draw.
export function stubFrame(panel) {
  const root = el("section", { class: "panel panel--stub", dataset: { testid: `panel-${panel.id}`, state: "error", type: String(panel.type) } },
    el("div", { class: "panel__head" }, el("h3", { class: "panel__title", text: panel.title || "Untitled" })),
    el("div", { class: "panel__body" }, el("div", { class: "panel__overlay", dataset: { kind: "error" } },
      el("div", { class: "panel__error" },
        el("div", { class: "panel__error-head" }, icon("error", 14), el("span", { text: "Type not valid" })),
        el("p", { class: "panel__error-text", text: `The type ${JSON.stringify(String(panel.type))} is not a panel type. Open the panel editor and pick a type.` })))));
  return { el: root, update() {}, destroy() {}, width: () => 0 };
}

export { clear };
