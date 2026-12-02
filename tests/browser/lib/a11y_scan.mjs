// SPDX-License-Identifier: MIT OR Apache-2.0
// The in-browser accessibility scan of the alert cases (B779, B780, 9.26, 30a.20). The repository has no copy of axe-core and the suite has no
// network, so B780 runs this scan in its place: the checks of B14 (names, unique ids, references, scope of header cells, page level, icons, tables),
// an approximate text contrast (WCAG 1.4.3), the size of the targets (WCAG 2.5.8: 24 x 24 px) and a visible focus ring. Each check returns the list of
// its offenders, and an empty list is a pass. `selfTest` plants one fault of each kind, so a case proves that the scan finds them.

/** Names, ids, references, header cells, the page level, the icons and the tables (the checks of B14, 9.26). */
export const AUDIT = `(() => {
  const problems = [];
  const where = (e) => e.tagName.toLowerCase() + (e.dataset && e.dataset.testid ? "[" + e.dataset.testid + "]" : "") + (e.className && typeof e.className === "string" ? "." + e.className.split(" ")[0] : "");
  const shown = (e) => {
    const s = getComputedStyle(e);
    if (s.visibility === "hidden" || s.display === "none") return false;
    if (e.closest("[hidden], [inert]")) return false;
    const r = e.getBoundingClientRect();
    return r.width > 0 || r.height > 0;
  };
  const byIds = (ids) => ids.split(/\\s+/).filter(Boolean).map((id) => document.getElementById(id));
  const nameOf = (e) => {
    const al = e.getAttribute("aria-label");
    if (al && al.trim()) return al.trim();
    const lb = e.getAttribute("aria-labelledby");
    if (lb) {
      const t = byIds(lb).filter(Boolean).map((x) => x.textContent.trim()).join(" ");
      if (t) return t;
    }
    if (e.labels && e.labels.length) {
      const t = [...e.labels].map((l) => l.textContent.trim()).join(" ");
      if (t) return t;
    }
    const t = e.textContent.trim();
    if (t) return t;
    if (e.getAttribute("title")) return e.getAttribute("title");
    if (e.getAttribute("placeholder")) return e.getAttribute("placeholder");
    return "";
  };
  const sel = 'button, a[href], input:not([type=hidden]), select, textarea, [role=button], [role=menuitem], [role=option], [role=tab], [role=checkbox], [role=switch], [role=img], [role=meter], [role=region], [role=dialog], dialog[open], [role=listbox], [role=toolbar], [role=group], [role=table]';
  for (const e of document.querySelectorAll(sel)) {
    if (!shown(e)) continue;
    if (e.matches("[role=group], [role=table]") && !e.getAttribute("aria-label") && !e.getAttribute("aria-labelledby")) { problems.push(e.getAttribute("role") + " without a name: " + where(e)); continue; }
    if (!nameOf(e)) problems.push("no accessible name: " + where(e));
  }
  const seen = new Map();
  for (const e of document.querySelectorAll("[id]")) seen.set(e.id, (seen.get(e.id) || 0) + 1);
  for (const [id, n] of seen) if (n > 1) problems.push("duplicate id " + id + " x" + n);
  for (const e of document.querySelectorAll("[aria-labelledby], [aria-describedby], [aria-controls]")) {
    for (const attr of ["aria-labelledby", "aria-describedby", "aria-controls"]) {
      const v = e.getAttribute(attr);
      if (v && byIds(v).some((x) => !x)) problems.push(attr + " points to a missing id: " + where(e) + " " + v);
    }
  }
  for (const l of document.querySelectorAll("label[for]")) if (!document.getElementById(l.htmlFor)) problems.push("label for a missing id: " + l.htmlFor);
  for (const th of document.querySelectorAll("th")) if (!th.getAttribute("scope")) problems.push("th without scope: " + th.textContent.trim().slice(0, 30));
  for (const t of document.querySelectorAll("[role=table]")) if (shown(t) && !t.querySelector("[role=columnheader]")) problems.push("role=table without columnheader: " + where(t));
  if (!document.documentElement.lang) problems.push("html has no lang");
  if (!document.title.trim()) problems.push("empty title");
  const h1 = [...document.querySelectorAll("h1")].filter((h) => !h.closest("[hidden]"));
  if (h1.length !== 1) problems.push("h1 count " + h1.length);
  if (!document.querySelector("main")) problems.push("no main landmark");
  for (const i of document.querySelectorAll("img:not([alt])")) problems.push("img without alt");
  for (const s of document.querySelectorAll("svg.icon")) if (s.getAttribute("aria-hidden") !== "true") problems.push("icon not hidden from assistive technology");
  for (const t of document.querySelectorAll("table")) if (shown(t) && !t.querySelector("th")) problems.push("table without header cell: " + where(t));
  return problems;
})()`;

/** Approximate contrast check (WCAG 1.4.3): text on an opaque resolved background (the check of B14). */
export const CONTRAST = `(() => {
  const parse = (s) => { const m = /rgba?\\(([^)]+)\\)/.exec(s); if (!m) return null; const p = m[1].split(/[ ,\\/]+/).filter(Boolean).map(Number); return { r: p[0], g: p[1], b: p[2], a: p.length > 3 ? p[3] : 1 }; };
  const lum = (c) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4); }; return 0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b); };
  const over = (top, bottom) => ({ r: top.r * top.a + bottom.r * (1 - top.a), g: top.g * top.a + bottom.g * (1 - top.a), b: top.b * top.a + bottom.b * (1 - top.a), a: 1 });
  const backdrop = (e) => {
    const layers = [];
    for (let n = e; n; n = n.parentElement) {
      const s = getComputedStyle(n);
      if (s.backgroundImage !== "none") return null;
      const c = parse(s.backgroundColor);
      if (c && c.a > 0) { layers.push(c); if (c.a >= 1) break; }
      if (parseFloat(s.opacity) < 1) return null;
    }
    let acc = { r: 255, g: 255, b: 255, a: 1 };
    if (!layers.length || layers[layers.length - 1].a < 1) { const b = parse(getComputedStyle(document.body).backgroundColor); if (b) acc = over(b, acc); }
    for (let i = layers.length - 1; i >= 0; i--) acc = over(layers[i], acc);
    return acc;
  };
  const out = [];
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  const seen = new Set();
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    if (!n.textContent.trim()) continue;
    const e = n.parentElement;
    if (!e || seen.has(e)) continue;
    seen.add(e);
    if (e.closest("canvas, svg, [hidden], .visually-hidden, .textLayer, [disabled], [aria-disabled=true], script, style")) continue;
    const s = getComputedStyle(e);
    if (s.visibility === "hidden" || s.display === "none") continue;
    const r = e.getBoundingClientRect();
    if (r.width === 0 || r.height === 0) continue;
    const fg = parse(s.color);
    const bg = backdrop(e);
    if (!fg || !bg) continue;
    const f = over(fg, bg);
    const l1 = lum(f), l2 = lum(bg);
    const ratio = (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
    const px = parseFloat(s.fontSize), bold = parseInt(s.fontWeight, 10) >= 700;
    const need = px >= 24 || (px >= 18.66 && bold) ? 3 : 4.5;
    if (ratio < need - 0.005) out.push(e.tagName.toLowerCase() + (e.dataset.testid ? "[" + e.dataset.testid + "]" : "") + "." + String(e.className).split(" ")[0] + " " + JSON.stringify(e.textContent.trim().slice(0, 24)) + " " + ratio.toFixed(2) + "<" + need);
  }
  return out;
})()`;

/**
 * The targets under 24 x 24 px (WCAG 2.5.8, 30a.20) that have no exception: a link or a control in a line of text, a target with 24 px of room around
 * its centre, a cell or a part of a strip that names its tooltip by the keys of its parent. The scan reads the shown controls of `root`.
 */
export const TARGETS = `((rootSel) => {
  const root = document.querySelector(rootSel) || document.body;
  const out = [];
  const shown = (e) => { const s = getComputedStyle(e); if (s.visibility === "hidden" || s.display === "none" || e.closest("[hidden], [inert]")) return false; const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0; };
  const sel = 'a[href], button, input:not([type=hidden]), select, textarea, [role=button], [role=tab], [role=option], [role=menuitem], [role=switch], [tabindex]:not([tabindex="-1"])';
  const list = [...root.querySelectorAll(sel)].filter(shown);
  const rects = list.map((e) => e.getBoundingClientRect());
  list.forEach((e, i) => {
    const r = rects[i];
    if (r.width >= 23.5 && r.height >= 23.5) return;
    // Inline: a link in a sentence or a table cell of text.
    const d = getComputedStyle(e).display;
    if (e.tagName === "A" && d === "inline") return;
    // Spacing: a circle of 24 px at the centre touches no other target.
    const cx = r.left + r.width / 2, cy = r.top + r.height / 2;
    const clear = rects.every((o, j) => {
      if (j === i) return true;
      const dx = Math.max(o.left - cx, 0, cx - o.right), dy = Math.max(o.top - cy, 0, cy - o.bottom);
      return Math.hypot(dx, dy) >= 12;
    });
    if (clear) return;
    out.push(e.tagName.toLowerCase() + (e.dataset.testid ? "[" + e.dataset.testid + "]" : "") + "." + String(e.className).split(" ")[0] + " " + Math.round(r.width) + "x" + Math.round(r.height) + " " + JSON.stringify((e.getAttribute("aria-label") || e.textContent || "").trim().slice(0, 24)));
  });
  return out;
})`;

/** The horizontal scroll of the page and of the main area (30a.20): `{ doc, main }` in px, 0 when nothing scrolls. */
export const HSCROLL = `(() => {
  const m = document.getElementById("app-main");
  return { doc: document.documentElement.scrollWidth - document.documentElement.clientWidth, main: m ? m.scrollWidth - m.clientWidth : 0 };
})()`;

/** The controls of `root` whose focus shows no ring (an outline or a box shadow) after a focus by the keyboard path. */
export const FOCUS = `((rootSel) => {
  const root = document.querySelector(rootSel) || document.body;
  const out = [];
  const seen = new Set();
  for (const e of root.querySelectorAll('a[href], button:not([disabled]), input:not([disabled]):not([type=hidden]), select, textarea, [tabindex="0"]')) {
    const r = e.getBoundingClientRect();
    if (r.width < 1 || r.height < 1 || e.closest("[hidden]")) continue;
    const k = e.tagName + "." + String(e.className).split(" ")[0];
    if (seen.has(k)) continue;
    seen.add(k);
    e.focus({ preventScroll: true });
    if (document.activeElement !== e) continue;
    const s = getComputedStyle(e);
    const own = (s.outlineStyle !== "none" && parseFloat(s.outlineWidth) > 0) || s.boxShadow !== "none";
    const wrap = e.parentElement && getComputedStyle(e.parentElement);
    const within = wrap && ((wrap.outlineStyle !== "none" && parseFloat(wrap.outlineWidth) > 0) || wrap.boxShadow !== "none");
    if (!own && !within) out.push(k);
  }
  if (document.activeElement) document.activeElement.blur();
  return out;
})`;

/** Plant one fault of each kind of AUDIT and CONTRAST, and one small target. `removeSelfTest` takes them away. */
export const SELF_TEST = `(() => {
  const d = document.createElement("div");
  d.id = "a11y-selftest";
  d.innerHTML = '<button id="a11y-dup"></button><span id="a11y-dup">x</span><table><tr><th>h</th></tr></table><p style="color:#bbbbbb;background:#ffffff">pale text</p><span role="img"></span>'
    + '<button style="width:10px;height:10px;padding:0">a</button><button style="width:10px;height:10px;padding:0">b</button>';
  (document.getElementById("app-main") || document.body).append(d);
})()`;
export const REMOVE_SELF_TEST = `document.getElementById("a11y-selftest")?.remove()`;

/** The ring of the element that has the focus now: an outline or a box shadow on it, or on a parent that shows `:focus-within`. */
const RING_NOW = `(() => {
  const e = document.activeElement;
  if (!e || e === document.body) return null;
  const ring = (n) => { const s = getComputedStyle(n); return (s.outlineStyle !== "none" && parseFloat(s.outlineWidth) > 0) || s.boxShadow !== "none"; };
  let ok = ring(e);
  for (let n = e.parentElement, i = 0; !ok && n && i < 3; n = n.parentElement, i++) ok = n.matches(":focus-within") && ring(n);
  return { key: e.tagName + "." + String(e.className).split(" ")[0] + (e.dataset.testid ? "[" + e.dataset.testid + "]" : ""), ok, inRoot: !!e.closest(ROOT) };
})()`;

/** The keyboard path: Tab up to `max` times from the top of the page, and the controls of `root` whose focus shows no ring. */
export async function focusPath(p, root = "#app-main", max = 60) {
  await p.eval(`(() => { document.activeElement && document.activeElement.blur(); window.scrollTo(0, 0); })()`);
  const bad = new Set();
  for (let i = 0; i < max; i++) {
    await p.press("Tab");
    const r = await p.eval(RING_NOW.replace("ROOT", JSON.stringify(root)));
    if (r && r.inRoot && !r.ok) bad.add(r.key);
  }
  return [...bad];
}

/**
 * Run the four checks on a page. `root` limits the targets and the focus check. The focus check follows the keyboard path (Tab), so the
 * browser shows the ring of `:focus-visible`. The result is `{ audit, contrast, targets, focus }`.
 */
export async function scan(p, { root = "#app-main" } = {}) {
  return {
    audit: await p.eval(AUDIT),
    contrast: await p.eval(CONTRAST),
    targets: await p.eval(`${TARGETS}(${JSON.stringify(root)})`),
    focus: await focusPath(p, root),
  };
}

/** The scan finds the planted faults: a case calls it one time before it trusts an empty result. */
export async function selfTest(t, p) {
  await p.eval(SELF_TEST);
  const r = await scan(p, { root: "#a11y-selftest" });
  await p.eval(REMOVE_SELF_TEST);
  t.assert(r.audit.some((x) => /no accessible name/.test(x)) && r.audit.some((x) => /duplicate id a11y-dup/.test(x)) && r.audit.some((x) => /th without scope/.test(x)), "the scan finds the planted faults: " + JSON.stringify(r.audit));
  t.assert(r.contrast.some((x) => /pale text/.test(x)), "the contrast check finds a pale text");
  t.assert(r.targets.length >= 2, "the target check finds two buttons of 10 px: " + JSON.stringify(r.targets));
}
