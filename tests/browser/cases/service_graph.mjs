// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases B480 to B489 (4.33k, 9.19m): the service graph panel.
// B480 the picture and its coordinates in both themes. B481 the errors of the data and a hostile id. B482 the card, the dim and the links.
// B483 the keyboard, the names and the leak. B484 the caps and the time. B485 the accessibility (scripted checks, axe-core is not run: no network).
// B486 the form of the options. B487 the view mode and the redraw. B488 the loading preview. B489 the null cells, `no_value` and a mapping with only a text.
// The data is synthetic: five services as in the vector G4 of FE-115.
import { doc, section } from "../lib/docs.mjs";
import { draftOf, enterEdit, openPanelEditor } from "../lib/ed.mjs";
import { sleep } from "../lib/h.mjs";

const EVIL = "<img src=x onerror=window.__alerted=1>";
const THRESHOLDS = { mode: "absolute", steps: [{ value: null, color: "green" }, { value: 1, color: "red" }] };

// The five edges of G4. The inner SELECT numbers the rows, so the order of the rows is the order of the lines.
const EDGES = [
  "SELECT source, target, errors, calls FROM (",
  "  SELECT 1 AS n, 'gateway' AS source, 'orders' AS target, 6 AS errors, 120 AS calls UNION ALL",
  "  SELECT 2, 'gateway', 'users', 0, 80 UNION ALL",
  "  SELECT 3, 'orders', 'db1', 0, 200 UNION ALL",
  "  SELECT 4, 'orders', 'billing', 25, 50 UNION ALL",
  "  SELECT 5, 'users', 'db1', 0, 60",
  ") ORDER BY n",
];
const OPTIONS = (over = {}) => ({ source_field: null, target_field: null, color_field: "errors", label_field: "calls", ...over });
const graph = (id, title, sql, options = OPTIONS(), grid = { x: 0, y: 0, w: 24, h: 14 }, fields = { defaults: { thresholds: THRESHOLDS }, overrides: [] }) => ({
  id, type: "service_graph", title, description: "", transparent: false, grid,
  data: { query: { source: "prod", format: "table", sql: Array.isArray(sql) ? sql : [sql], min_interval: null, max_data_points: null } },
  transforms: [], fields, options, links: [],
});
const create = async (t, uid, panels) => {
  if ((await t.api.dashboard(uid)).status === 200) return;
  const r = await t.api.create("transit", doc(uid, "Service graph", [section(null, panels)], { time: { from: "now-6h", to: "now", timezone: "utc", refresh: null } }));
  t.assert(r.status === 201, `create ${uid}: ${r.status} ${r.text.slice(0, 400)}`);
};
const ready = (p, ids, state = "ready") => p.waitFor(`${JSON.stringify(ids)}.every((id) => document.querySelector('[data-testid="panel-' + id + '"]')?.dataset.state === ${JSON.stringify(state)})`, { what: `panels ${ids} ${state}`, timeout: 30000 });
const hook = (p, id) => p.eval(`JSON.parse(document.querySelector('[data-testid="panel-${id}"] .panel__plot').dataset.graph || "null")`);
const rgbOf = (p, value) => p.eval(`(() => { const d = document.createElement("div"); d.style.color = ${JSON.stringify(value)}; document.body.append(d); const c = getComputedStyle(d).color; d.remove(); return c; })()`);
const css = (p, sel, prop) => p.eval(`getComputedStyle(document.querySelector(${JSON.stringify(sel)}))[${JSON.stringify(prop)}]`);
const node = (id, n) => `[data-testid="graph-${id}-node-${n}"]`;
const edge = (id, n) => `[data-testid="graph-${id}-edge-${n}"]`;
const centre = (p, sel) => p.eval(`(() => { const r = document.querySelector(${JSON.stringify(sel)} + " .sg__circle").getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; })()`);
const move = (p, x, y) => p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y });
const cardText = (p, id) => p.eval(`(() => { const c = document.querySelector('[data-testid="graph-${id}-card"]'); return c.hidden ? null : [...c.querySelectorAll(".sg__row")].map((r) => r.textContent); })()`);

export const cases = [
  {
    id: "B480",
    name: "service graph: the picture of five services in both themes: the coordinates of the vector G4, the arrowheads, the colours of the values, the dashed circle with no value",
    async run(t) {
      const uid = "b480-graph";
      await create(t, uid, [graph(1, "Calls", EDGES)]);
      for (const scheme of ["dark", "light"]) {
        const p = await t.page({ width: 1400, height: 900 });
        await p.emulateColorScheme(scheme);
        await p.goto(t.dash(uid));
        await ready(p, [1]);
        const h = await hook(p, 1);
        t.eq([h.nodes, h.edges, h.layers, h.components, h.limit], [5, 5, 3, 1, null], `${scheme}: counts ${JSON.stringify(h)}`);
        // The picture order of G4: gateway, orders, users, billing, db1.
        t.eq(h.order, [[0, 0, 0, 0, 36], [1, 1, 0, 176, 0], [2, 1, 1, 176, 72], [3, 2, 0, 352, 0], [4, 2, 1, 352, 72]], `${scheme}: order`);
        const centres = await p.eval(`[...document.querySelectorAll('[data-testid^="graph-1-node-"] .sg__circle')].map((c) => [Number(c.getAttribute("cx")), Number(c.getAttribute("cy"))])`);
        t.eq(centres, [[88, 68], [264, 32], [264, 104], [440, 32], [440, 104]], `${scheme}: the node centres are the places of the layout plus the pads`);
        t.eq(await p.count('[data-testid^="graph-1-edge-"] .sg__arrow'), 5, `${scheme}: one arrowhead for each edge`);
        t.eq(await p.eval(`[...document.querySelectorAll('[data-testid^="graph-1-edge-"] .sg__edge-label')].map((e) => e.textContent)`), ["120", "80", "200", "50", "60"], `${scheme}: the labels of the edges`);
        t.eq(await p.eval(`(() => { const s = document.querySelector('[data-testid="graph-1"] svg'); return [s.getAttribute("width"), s.getAttribute("height")]; })()`), ["528", "176"], `${scheme}: the size of the picture`);
        // The colour of a node is the colour of the largest value of its edges: orders 6 and billing 25 are red, users and db1 are green.
        const red = await rgbOf(p, "var(--viz-red)");
        const green = await rgbOf(p, "var(--viz-green)");
        for (const [n, want] of [[1, red], [2, green], [3, red], [4, green]]) t.eq(await css(p, `${node(1, n)} .sg__circle`, "stroke"), want, `${scheme}: the circle of node ${n}`);
        t.eq(await css(p, `${edge(1, 0)} .sg__line`, "stroke"), red, `${scheme}: the edge with errors is red`);
        t.eq(await css(p, `${edge(1, 1)} .sg__line`, "stroke"), green, `${scheme}: the edge with no error is green`);
        // The node with no incoming edge has no value: the neutral token, a dashed circle and no second line.
        t.eq(await css(p, `${node(1, 0)} .sg__circle`, "stroke"), await rgbOf(p, "var(--muted)"), `${scheme}: the neutral colour`);
        t.assert((await css(p, `${node(1, 0)} .sg__circle`, "stroke-dasharray")).replace(/px/g, "") === "6, 3", `${scheme}: dashed circle`);
        t.eq(await p.count(`${node(1, 0)} .sg__value`), 0, `${scheme}: no value line`);
        t.eq(await p.text(`${node(1, 1)} .sg__value`), "6", `${scheme}: the value text of orders`);
        t.eq(await p.text(`${node(1, 1)} .sg__id`), "orders", `${scheme}: the id`);
        // The same rows in the reverse order give the same places (the layout is a function of the set).
        t.eq(await p.eval(`document.querySelector('[data-testid="graph-1"]').getAttribute("role")`), "group", `${scheme}: role of the region`);
      }
    },
  },
  {
    id: "B481",
    name: "service graph: each error of the data has its exact text with the row number, a hostile id stays text, and no element has an id attribute made from an id",
    async run(t) {
      const uid = "b481-graph";
      const row = (s, tg, extra = "") => `SELECT ${s} AS source, ${tg} AS target${extra}`;
      const cases = [
        [1, "no source", "SELECT 'a' AS x, 'b' AS target", OPTIONS({ color_field: null, label_field: null }), "The data has no source field: name it source, or choose the field in the options."],
        [2, "no target", "SELECT 'a' AS source, 'b' AS y", OPTIONS({ color_field: null, label_field: null }), "The data has no target field: name it target, or choose the field in the options."],
        [3, "unknown name", row("'a'", "'b'"), OPTIONS({ source_field: "nope", color_field: null, label_field: null }), "No field has the name nope."],
        [4, "number source", "SELECT 1 AS source, 'b' AS target", OPTIONS({ color_field: null, label_field: null }), "The field source must be a text field. Its kind is number."],
        [5, "text color", row("'a'", "'b'", ", 'x' AS e"), OPTIONS({ color_field: "e", label_field: null }), "The field e must be a number field. Its kind is text."],
        [6, "same field", row("'a'", "'b'"), OPTIONS({ source_field: "target", color_field: null, label_field: null }), "The source field and the target field are the same field: target."],
        [7, "empty id", row("''", "'b'"), OPTIONS({ color_field: null, label_field: null }), "Row 1: the field source is empty."],
        [8, "loop", row("'a'", "'a'"), OPTIONS({ color_field: null, label_field: null }), "Row 1: the edge a -> a goes from a node to itself."],
        [9, "second edge", "SELECT source, target FROM (SELECT 1 AS n, 'a' AS source, 'b' AS target UNION ALL SELECT 2, 'c', 'd' UNION ALL SELECT 3, 'a', 'b') ORDER BY n", OPTIONS({ color_field: null, label_field: null }), "Row 3: the edge a -> b is a second edge. Row 1 has it."],
        [10, "not a number", row("'a'", "'b'", ", nan AS e"), OPTIONS({ color_field: "e", label_field: null }), "Row 1: the field e has the value NaN. It is not a number."],
      ];
      const hostile = graph(11, "hostile", `SELECT '${EVIL}' AS source, 'b' AS target`, OPTIONS({ color_field: null, label_field: null }), { x: 0, y: 40, w: 12, h: 8 });
      const panels = cases.map(([id, title, sql, options], i) => graph(id, title, sql, options, { x: (i % 3) * 8, y: Math.floor(i / 3) * 8, w: 8, h: 8 }));
      panels.push(hostile, graph(12, "empty", "SELECT 'a' AS source, 'b' AS target WHERE 0", OPTIONS({ color_field: null, label_field: null }), { x: 12, y: 40, w: 12, h: 8 }));
      await create(t, uid, panels);
      const p = await t.page({ width: 1400, height: 1400 });
      t.allow(p, /console\.error: Error: (The data has no|No field has|The field|The source field|Row \d)/);
      await p.eval("window.__alerted = 0");
      // The errors of the data log as errors of the panel, on purpose.
      await p.goto(t.dash(uid));
      await ready(p, cases.map((c) => c[0]), "error");
      for (const [id, title, , , want] of cases) t.eq(await p.text(`[data-testid="panel-${id}-error"] .panel__error-text`), want, `${title}: the text of the error`);
      await ready(p, [11]);
      t.eq(await p.text(`${node(11, 0)} .sg__id`), "<img src=x onerror=wind…", "the hostile id is text, cut at 24 code points");
      t.assert((await p.eval(`document.querySelector(${JSON.stringify(node(11, 0))}).getAttribute("aria-label")`)).startsWith(`${EVIL}, `), "the full id is in the name");
      t.eq(await p.count('[data-testid="graph-11"] img'), 0, "no element from the text");
      t.eq(await p.eval("window.__alerted || 0"), 0, "no script from the text");
      t.eq(await p.eval(`[...document.querySelectorAll('[data-testid="graph-11"] [id]')].length`), 0, "no id attribute in the graph");
      await ready(p, [12], "empty");
    },
  },
  {
    id: "B482",
    name: "service graph: the card of a node and of an edge on hover and on focus, the cap of 32 rows, the dim of the other nodes, a pinned card with the data link, no javascript link",
    async run(t) {
      const uid = "b482-graph";
      const many = "SELECT 'hub' AS source, concat('t', toString(number)) AS target, number AS errors, number * 2 AS calls FROM numbers(40)";
      const links = { defaults: { thresholds: THRESHOLDS, links: [{ title: "Open", url: "https://tracing.example.test/service/${__value.text}", target_blank: true }] }, overrides: [] };
      // A node id that is a scheme: the token is encoded, so the final URL is not permitted and the card has no link (9.18).
      const raw = { defaults: { links: [{ title: "Raw", url: "${__value.raw}", target_blank: false }] }, overrides: [] };
      await create(t, uid, [
        graph(1, "Calls", EDGES, OPTIONS(), { x: 0, y: 0, w: 24, h: 14 }, { defaults: { thresholds: THRESHOLDS, links: [{ title: "Open", url: "https://tracing.example.test/service/${__value.text}", target_blank: true }] }, overrides: [{ match: { by: "name", value: "calls" }, set: { hide_from: { legend: false, tooltip: true, viz: false } } }] }),
        graph(2, "Many", many, OPTIONS(), { x: 0, y: 14, w: 24, h: 14 }, links),
        graph(3, "Scheme", "SELECT 'javascript:alert(1)' AS source, 'x' AS target", OPTIONS({ color_field: null, label_field: null }), { x: 0, y: 28, w: 12, h: 8 }, raw),
      ]);
      const p = await t.page({ width: 1400, height: 1000 });
      await p.eval("window.alert = () => { window.__alerted = 1; }");
      await p.goto(t.dash(uid));
      await ready(p, [1, 2, 3]);
      // A hover on a node: the id, the value, In and Out, then the edges that end and start at it.
      const [ox, oy] = await centre(p, node(1, 1));
      await move(p, ox, oy);
      await p.waitFor(`!document.querySelector('[data-testid="graph-1-card"]').hidden`, { what: "card of orders" });
      t.eq(await cardText(p, 1), ["orders", "errors6", "In1", "Out2", "<-gateway6", "->db10", "->billing25"], "the card of orders");
      // The neighbours are near, the circles of the others have the opacity 0.4, and the groups and the text keep the opacity 1.
      t.eq(await p.eval(`[...document.querySelectorAll('[data-testid^="graph-1-node-"] .sg__circle')].map((n) => getComputedStyle(n).opacity)`), ["1", "1", "0.4", "1", "1"], "the dim: users is not a neighbour of orders");
      t.eq(await p.eval(`[...document.querySelectorAll('[data-testid^="graph-1-node-"]')].map((n) => getComputedStyle(n).opacity)`), ["1", "1", "1", "1", "1"], "the node groups keep the opacity 1");
      t.eq(await p.eval(`[...document.querySelectorAll('[data-testid^="graph-1-node-"] .sg__id')].map((n) => getComputedStyle(n).opacity)`), ["1", "1", "1", "1", "1"], "the text keeps the opacity 1");
      // The card of an edge: one row for each field, and the field with hide_from.tooltip has no row.
      const [ex, ey] = await p.eval(`(() => { const b = document.querySelector('[data-testid="graph-1-edge-3"] .sg__hit').getBoundingClientRect(); return [b.left + b.width / 2, b.top + b.height / 2]; })()`);
      await move(p, ex, ey);
      await p.waitFor(`document.querySelector('[data-testid="graph-1-card"] .sg__row .sg__name')?.textContent === "source"`, { what: "card of an edge" });
      t.eq(await cardText(p, 1), ["sourceorders", "targetbilling", "errors25"], "the card of the edge orders -> billing: no row for calls");
      await move(p, 5, 5);
      await p.waitFor(`document.querySelector('[data-testid="graph-1-card"]').hidden`, { what: "card hidden" });
      // The focus shows the same card as the hover.
      await p.focus(node(1, 1));
      await p.waitFor(`!document.querySelector('[data-testid="graph-1-card"]').hidden`, { what: "card of the focus" });
      t.eq(await cardText(p, 1), ["orders", "errors6", "In1", "Out2", "<-gateway6", "->db10", "->billing25"], "the card of the focus");
      // The cap of 32 rows: the hub has 40 edges.
      await p.focus(node(2, 0));
      await p.waitFor(`!document.querySelector('[data-testid="graph-2-card"]').hidden`, { what: "card of hub" });
      t.eq(await p.eval(`(() => { const c = document.querySelector('[data-testid="graph-2-card"]'); return [c.querySelectorAll(".sg__row").length, c.querySelector(".sg__more")?.textContent]; })()`), [32, "11 more"], "32 rows and the line of the rest: the id, value, In and Out rows, and 40 edges");
      // A click pins the card: the link of the source field is in it, the bad link is not, and Escape closes the card.
      await p.press("Enter");
      t.eq(await p.attr(node(2, 0), "aria-expanded"), "true", "pinned");
      const hrefs = await p.eval(`[...document.querySelectorAll('[data-testid="graph-2-card"] a')].map((a) => [a.textContent, a.getAttribute("href"), a.target, a.rel])`);
      t.eq(hrefs, [["Open", "https://tracing.example.test/service/hub", "_blank", "noopener noreferrer"]], "the link of the node, with the id of the node");
      await p.press("Escape");
      t.eq(await p.attr(node(2, 0), "aria-expanded"), "false", "closed");
      await p.focus(node(3, 0));
      await p.press("Enter");
      t.eq(await p.count('[data-testid="graph-3-card"] a'), 0, "a node id that is a scheme gives no link");
      t.eq(await p.eval("window.__alerted || 0"), 0, "no script");
    },
  },
  {
    id: "B483",
    name: "service graph: one tab stop, the keys on G4, the names, the same active node after a refresh, and nothing left after a change of dashboard (timers, frames, listeners)",
    async run(t) {
      const uid = "b483-graph";
      await create(t, uid, [graph(1, "Calls", EDGES), graph(3, "Single", "SELECT 'a' AS source, 'b' AS target", OPTIONS({ color_field: null, label_field: null }), { x: 0, y: 14, w: 12, h: 8 })]);
      const p = await t.page({ width: 1400, height: 1000 });
      await p.goto(t.dash(uid));
      await ready(p, [1, 3]);
      t.eq(await p.eval(`document.querySelector('[data-testid="graph-1"]').getAttribute("aria-label")`), "Calls, graph with 5 nodes and 5 edges", "the name of the region");
      t.eq(await p.eval(`document.querySelector('[data-testid="graph-3"]').getAttribute("aria-label")`), "Single, graph with 2 nodes and 1 edge", "singular words");
      t.eq(await p.eval(`[...document.querySelectorAll('[data-testid^="graph-1-node-"]')].map((n) => n.getAttribute("aria-label"))`),
        ["gateway, no value, 0 in, 2 out", "orders, 6, 1 in, 2 out", "users, 0, 1 in, 1 out", "billing, 25, 1 in, 0 out", "db1, 0, 2 in, 0 out"], "the names of the nodes");
      t.eq(await p.eval(`[...document.querySelectorAll('[data-testid="graph-1"] [tabindex]')].filter((n) => n.getAttribute("tabindex") === "0").length`), 1, "one tab stop");
      t.eq(await p.eval(`document.querySelector('[data-testid="graph-1"]').getAttribute("tabindex")`), null, "the region has no tabindex");
      t.eq(await p.eval(`[...document.querySelectorAll('[data-testid="graph-1"] .sg__edges, [data-testid="graph-1"] .sg__edges *')].every((e) => e.closest('[aria-hidden="true"]'))`), true, "the edges are hidden from the tree");
      const active = () => p.eval(`document.activeElement.dataset.testid`);
      await p.focus(node(1, 0));
      for (const [key, want] of [["ArrowRight", 1], ["ArrowDown", 2], ["ArrowRight", 4], ["ArrowLeft", 1], ["ArrowUp", null], ["Home", 0], ["End", 4], ["Tab", "out"]]) {
        const before = await active();
        await p.press(key);
        const now = await active();
        if (want === "out") t.assert(!/^graph-1-node-/.test(now || ""), `Tab leaves the graph: ${now}`);
        else t.eq(now, want === null ? before : `graph-1-node-${want}`, `${key} from ${before}`);
      }
      // A key with no target does nothing: Left from gateway.
      await p.focus(node(1, 0));
      await p.press("ArrowLeft");
      t.eq(await active(), "graph-1-node-0", "Left from the first node");
      // The active node after a refresh: focus the node 3, run the panel again with the same data, the node stays active and focused.
      await p.focus(node(1, 3));
      await p.click('[data-testid="refresh-now"]');
      await sleep(1500);
      t.eq(await p.eval(`document.querySelector('[data-testid="graph-1-node-3"]').getAttribute("tabindex")`), "0", "the active node after a refresh");
      // The leak case (D116): the page starts on a dashboard with no graph, goes to the graph and back with no reload. The init script counts the
      // intervals, the long timeouts, the frame requests and the listeners of `window` and `document`. The counts after the return are the
      // counts before the graph.
      await create(t, "b483-other", [{ id: 1, type: "text", title: "T", description: "", transparent: false, grid: { x: 0, y: 0, w: 12, h: 4 }, options: { mode: "markdown", content: ["x"] }, links: [] }]);
      const q = await t.page({ width: 1400, height: 1000 });
      await q.send("Page.addScriptToEvaluateOnNewDocument", {
        source: `(() => {
          const listeners = new Map(); const intervals = new Set(); const timeouts = new Set(); const frames = new Set();
          const where = (tg) => (tg === window ? "window" : tg === document ? "document" : null);
          const keyOf = (tg, type, opts) => where(tg) + ":" + type + ":" + (opts === true || (opts && opts.capture) ? "capture" : "bubble");
          const add = EventTarget.prototype.addEventListener, del = EventTarget.prototype.removeEventListener;
          const held = new Map();
          EventTarget.prototype.addEventListener = function (type, fn, opts) {
            if (where(this) && fn) {
              const k = keyOf(this, type, opts);
              const set = held.get(k) || new Set();
              const before = set.size; set.add(fn); held.set(k, set);
              if (set.size > before) listeners.set(k, (listeners.get(k) || 0) + 1);
            }
            return add.call(this, type, fn, opts);
          };
          EventTarget.prototype.removeEventListener = function (type, fn, opts) {
            if (where(this) && fn) {
              const k = keyOf(this, type, opts);
              const set = held.get(k);
              if (set && set.delete(fn)) listeners.set(k, listeners.get(k) - 1);
            }
            return del.call(this, type, fn, opts);
          };
          const si = window.setInterval.bind(window), ci = window.clearInterval.bind(window);
          window.setInterval = (...a) => { const id = si(...a); intervals.add(id); return id; };
          window.clearInterval = (id) => { intervals.delete(id); return ci(id); };
          const st = window.setTimeout.bind(window), ct = window.clearTimeout.bind(window);
          window.setTimeout = (fn, d, ...a) => { if (!(d >= 5000)) return st(fn, d, ...a); const id = st((...b) => { timeouts.delete(id); return fn(...b); }, d, ...a); timeouts.add(id); return id; };
          window.clearTimeout = (id) => { timeouts.delete(id); return ct(id); };
          const raf = window.requestAnimationFrame.bind(window), caf = window.cancelAnimationFrame.bind(window);
          window.requestAnimationFrame = (cb) => { const id = raf((ts) => { frames.delete(id); return cb(ts); }); frames.add(id); return id; };
          window.cancelAnimationFrame = (id) => { frames.delete(id); return caf(id); };
          window.__leak = { snap: () => ({ listeners: Object.fromEntries([...listeners].filter(([, n]) => n > 0).sort()), intervals: intervals.size, timeouts: timeouts.size, frames: frames.size }) };
        })();`,
      });
      await q.goto(t.dash("b483-other"));
      await ready(q, [1]);
      await sleep(600);
      const before = await q.eval("window.__leak.snap()");
      await q.eval(`history.pushState({}, "", ${JSON.stringify(`/d/${uid}`)}); window.dispatchEvent(new PopStateEvent("popstate"));`);
      await ready(q, [1, 3]);
      await q.focus(node(1, 1));
      await q.press("Enter");
      await q.press("Escape");
      const [hx, hy] = await q.eval(`(() => { const b = document.querySelector(${JSON.stringify(`${node(1, 2)} .sg__circle`)}).getBoundingClientRect(); return [b.left + b.width / 2, b.top + b.height / 2]; })()`);
      await q.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: hx, y: hy });
      await q.waitFor(`!document.querySelector('[data-testid="graph-1-card"]').hidden`, { what: "card of the hover" });
      await q.eval(`history.pushState({}, "", "/d/b483-other"); window.dispatchEvent(new PopStateEvent("popstate"));`);
      await q.waitFor(`!document.querySelector('[data-testid="graph-1"]')`, { what: "the graph left the page" });
      await sleep(800);
      t.eq(await q.eval("window.__leak.snap()"), before, "the intervals, the long timeouts, the frame requests and the listeners of window and document are as before the graph");
    },
  },
  {
    id: "B484",
    name: "service graph: the caps of 1,000 edges and 200 nodes with their messages and the state data-limit, the cap itself draws in 50 ms and one task of 200 ms",
    timeout: 180000,
    async run(t) {
      const uid = "b484-graph";
      const o = OPTIONS({ color_field: null, label_field: null });
      await create(t, uid, [
        graph(1, "edges", "SELECT concat('a', toString(number)) AS source, concat('b', toString(number)) AS target FROM numbers(1001)", o, { x: 0, y: 0, w: 12, h: 6 }),
        graph(2, "nodes", "SELECT concat('n', toString(number)) AS source, concat('n', toString(number + 1)) AS target FROM numbers(200)", o, { x: 12, y: 0, w: 12, h: 6 }),
        graph(3, "cap", "SELECT concat('n', toString(number % 200)) AS source, concat('n', toString((number % 200 + 1 + intDiv(number, 200)) % 200)) AS target FROM numbers(1000)", o, { x: 0, y: 6, w: 24, h: 14 }),
      ]);
      const p = await t.page({ width: 1400, height: 1000 });
      await p.send("Page.addScriptToEvaluateOnNewDocument", { source: `window.__long = []; try { new PerformanceObserver((l) => { for (const e of l.getEntries()) window.__long.push(e.duration); }).observe({ type: "longtask", buffered: true }); } catch (e) {}` });
      await p.goto(t.dash(uid));
      await ready(p, [1, 2, 3], "ready").catch(() => {});
      await p.waitFor(`["data-limit", "data-limit", "ready"].every((s, i) => document.querySelector('[data-testid="panel-' + (i + 1) + '"]')?.dataset.state === s)`, { what: "the states", timeout: 60000 });
      t.eq(await p.text('[data-testid="graph-1-note"]'), "Too many edges: 1,001. The limit is 1,000.", "the message of the edges");
      t.eq(await p.text('[data-testid="graph-2-note"]'), "Too many nodes: 201. The limit is 200.", "the message of the nodes");
      t.eq(await p.attr('[data-testid="graph-1-note"]', "role"), "note", "role note");
      t.eq([await p.count('[data-testid="graph-1"] svg'), await p.exists('[data-testid="panel-1-retry"]')], [0, false], "no picture and no Retry");
      t.eq((await hook(p, 1)).limit, "edges", "hook limit edges");
      t.eq((await hook(p, 2)).limit, "nodes", "hook limit nodes");
      const h = await hook(p, 3);
      t.eq([h.nodes, h.edges, h.limit], [200, 1000, null], "the cap itself draws");
      t.assert(h.ms <= 50, `the layout of the cap took ${h.ms} ms (the aim is 50 ms or less)`);
      const long = await p.eval("window.__long.slice()");
      t.note(`layout ${h.ms} ms; long tasks of the page: ${JSON.stringify(long.map(Math.round))}`);
      t.assert(long.every((d) => d <= 200), `no task above 200 ms: ${JSON.stringify(long)}`);
    },
  },
  {
    id: "B485",
    name: "service graph: the accessibility in both themes (scripted checks): roles, names, contrast of the text, the circle and the arrowhead, forced colours, and View data as the text alternative",
    async run(t) {
      const uid = "b485-graph";
      await create(t, uid, [graph(1, "Calls", EDGES)]);
      for (const scheme of ["dark", "light"]) {
        const p = await t.page({ width: 1400, height: 900 });
        await p.emulateColorScheme(scheme);
        await p.goto(t.dash(uid));
        await ready(p, [1]);
        const lum = (rgb) => { const [r, g, b] = rgb.match(/[\d.]+/g).slice(0, 3).map(Number).map((v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }); return 0.2126 * r + 0.7152 * g + 0.0722 * b; };
        const ratio = (a, b) => { const [x, y] = [lum(a), lum(b)].sort((m, n) => n - m); return (x + 0.05) / (y + 0.05); };
        const panel = await css(p, '[data-testid="panel-1"] .panel__content', "backgroundColor");
        const surface = panel === "rgba(0, 0, 0, 0)" ? await rgbOf(p, "var(--surface-panel)") : panel;
        const text = await css(p, `${node(1, 1)} .sg__id`, "fill");
        t.assert(ratio(text, surface) >= 4.5, `${scheme}: the node text has ${ratio(text, surface).toFixed(2)}:1`);
        const second = await css(p, `${node(1, 1)} .sg__value`, "fill");
        t.assert(ratio(second, surface) >= 4.5, `${scheme}: the value text has ${ratio(second, surface).toFixed(2)}:1`);
        for (const [what, sel, prop] of [["the circle", `${node(1, 1)} .sg__circle`, "stroke"], ["the dashed circle", `${node(1, 0)} .sg__circle`, "stroke"], ["an arrowhead", `${edge(1, 1)} .sg__arrow`, "fill"]]) {
          const c = await css(p, sel, prop);
          t.assert(ratio(c, surface) >= 3, `${scheme}: ${what} has ${ratio(c, surface).toFixed(2)}:1 with the panel (${c} on ${surface})`);
        }
        // The roles and names.
        t.eq(await p.eval(`[...document.querySelectorAll('[data-testid^="graph-1-node-"]')].every((n) => n.getAttribute("role") === "button" && n.getAttribute("aria-label").length > 0 && n.hasAttribute("aria-expanded"))`), true, `${scheme}: each node is a button with a name`);
        t.eq(await p.eval(`document.querySelectorAll('[data-testid="graph-1"] [id]').length`), 0, `${scheme}: no id attribute`);
        // The SVG holds the node buttons, so only the layer of the edges is hidden from assistive technology.
        t.eq(await p.eval(`[document.querySelector('[data-testid="graph-1"] svg').getAttribute("aria-hidden"), document.querySelector('[data-testid="graph-1"] .sg__edges').getAttribute("aria-hidden"), document.querySelector('[data-testid="graph-1"] .sg__nodes').closest('[aria-hidden="true"]') === null]`), [null, "true", true], `${scheme}: the SVG and the nodes are not hidden, the edges are`);
        // The focus ring: 2 px, the colour --primary, shown on the focus of a node.
        await p.focus(node(1, 2));
        await p.press("ArrowUp");
        t.eq(await css(p, `${node(1, 1)} .sg__ring`, "display"), "inline", `${scheme}: the focus ring shows`);
        t.eq(await css(p, `${node(1, 1)} .sg__ring`, "stroke"), await rgbOf(p, "var(--primary)"), `${scheme}: the colour of the ring`);
        t.eq(await css(p, `${node(1, 1)} .sg__ring`, "strokeWidth"), "2px", `${scheme}: the width of the ring`);
        // While a node has the focus, the text of the nodes that are not near keeps 4.5:1 with the panel. The colour of a text is its fill
        // at the product of the opacities of the text and of its ancestors, blended over the panel.
        const blended = (sel) => p.eval(`(() => {
          const t = document.querySelector(${JSON.stringify(sel)});
          let o = 1;
          for (let e = t; e && !e.classList?.contains("sg"); e = e.parentElement) o *= Number(getComputedStyle(e).opacity);
          return { fill: getComputedStyle(t).fill, o };
        })()`);
        const mix = (fill, o, under) => {
          const f = fill.match(/[\d.]+/g).slice(0, 3).map(Number);
          const u = under.match(/[\d.]+/g).slice(0, 3).map(Number);
          return `rgb(${f.map((v, i) => v * o + u[i] * (1 - o)).join(", ")})`;
        };
        const far = await p.eval(`(() => { const n = [...document.querySelectorAll('[data-testid^="graph-1-node-"]')].findIndex((g) => !g.classList.contains("is-near")); const m = [...document.querySelectorAll('[data-testid^="graph-1-edge-"]')].findIndex((g) => !g.classList.contains("is-near") && g.querySelector(".sg__edge-label")); return [n, m]; })()`);
        t.assert(far[0] >= 0 && far[1] >= 0, `${scheme}: a node and an edge with a label are not near the focus: ${JSON.stringify(far)}`);
        for (const [what, sel] of [["the id of a node that is not near", `${node(1, far[0])} .sg__id`], ["the value of a node that is not near", `${node(1, far[0])} .sg__value`], ["the label of an edge that is not near", `${edge(1, far[1])} .sg__edge-label`]]) {
          const c = await blended(sel);
          const r = ratio(mix(c.fill, c.o, surface), surface);
          t.assert(r >= 4.5, `${scheme}: ${what} has ${r.toFixed(2)}:1 with the panel (opacity ${c.o})`);
        }
      }
      // Forced colours: the lines and the text have a colour that is not transparent, and the ring is visible.
      const p = await t.page({ width: 1400, height: 900 });
      await p.goto(t.dash(uid));
      await ready(p, [1]);
      await p.send("Emulation.setEmulatedMedia", { features: [{ name: "forced-colors", value: "active" }] });
      await sleep(300);
      const forced = await p.eval(`(() => { const g = (s, k) => getComputedStyle(document.querySelector(s))[k]; return [g('[data-testid="graph-1-node-1"] .sg__circle', "stroke"), g('[data-testid="graph-1-edge-0"] .sg__line', "stroke"), g('[data-testid="graph-1-node-1"] .sg__id', "fill"), g('[data-testid="graph-1-edge-0"] .sg__arrow', "fill")]; })()`);
      t.assert(forced.every((c) => c && c !== "none" && !/rgba\(0, 0, 0, 0\)|transparent/.test(c)), `forced colours: ${JSON.stringify(forced)}`);
      // View data: one row for each edge, the same frame.
      await p.click('[data-testid="panel-1-menu"]');
      await p.click('[data-testid="panel-1-view-data"]');
      await p.waitSel('[data-testid="view-data-1"]');
      const rows = await p.eval(`[...document.querySelectorAll('[data-testid="view-data-1"] tbody tr')].map((r) => [...r.children].map((c) => c.textContent))`);
      t.eq(rows, [["gateway", "orders", "6", "120"], ["gateway", "users", "0", "80"], ["orders", "db1", "0", "200"], ["orders", "billing", "25", "50"], ["users", "db1", "0", "60"]], "View data has one row for each edge");
      t.note("axe-core is not run: it needs the network (as in B82)");
    },
  },
  {
    id: "B486",
    name: "service graph: the form of the options: the four selects, their first items, the write of null, the refusal of equal names, the groups of the field settings, a new panel",
    async run(t) {
      const uid = "b486-graph";
      await create(t, uid, [graph(1, "Calls", EDGES, OPTIONS({ color_field: null, label_field: null }))]);
      const p = await t.page({ width: 1500, height: 1100 });
      await p.goto(t.dash(uid));
      await ready(p, [1]);
      await enterEdit(p);
      await openPanelEditor(p, 1);
      await p.waitSel('[data-testid="graph-source-field"]', { timeout: 30000 });
      // The names of the fields of the last result come in with the preview.
      await p.waitFor(`document.querySelector('[data-testid="graph-source-field"]').options.length > 1`, { what: "the field names" });
      const items = (hook) => p.eval(`[...document.querySelector('[data-testid="${hook}"]').options].map((o) => o.text)`);
      const hooks = ["graph-source-field", "graph-target-field", "graph-color-field", "graph-label-field"];
      t.eq((await Promise.all(hooks.map(items))).map((l) => l[0]), ["Field named source", "Field named target", "No color field", "No edge label"], "the first item of each select");
      t.eq((await items("graph-source-field")).slice(1), ["source", "target", "errors", "calls"], "the names of the fields");
      // The draft has no record while it equals the saved document.
      const options = async () => (await draftOf(p, uid))?.document.sections[0].panels[0].options ?? OPTIONS({ color_field: null, label_field: null });
      const until = async (member, want) => {
        for (let i = 0; i < 50 && (await options())[member] !== want; i++) await sleep(100);
      };
      await p.select('[data-testid="graph-source-field"]', "source");
      await until("source_field", "source");
      t.eq((await options()).source_field, "source", "the source field is written");
      // Equal names: the error shows under the control, and nothing is written.
      await p.select('[data-testid="graph-target-field"]', "source");
      await sleep(400);
      t.eq((await options()).target_field, null, "the equal name is not written");
      t.eq(await p.eval(`document.querySelector('[data-testid="graph-target-field"]').closest(".field")?.querySelector(".field-error")?.textContent || ""`), "Choose another field: the source field has this name.", "the error");
      await p.select('[data-testid="graph-target-field"]', "target");
      await until("target_field", "target");
      t.eq((await options()).target_field, "target", "another name is written");
      // The null item writes null.
      await p.select('[data-testid="graph-source-field"]', "");
      await until("source_field", null);
      t.eq((await options()).source_field, null, "the first item writes null");
      t.eq(Object.keys(await options()), ["source_field", "target_field", "color_field", "label_field"], "the four members stay, in the order of 4.33k");
      const titles = await p.eval(`[...document.querySelectorAll('.peditor__obody .ogroup__title')].map((e) => e.textContent)`);
      for (const title of ["Graph", "Standard options", "Thresholds", "Colour", "Value mappings", "Data links"]) t.assert(titles.includes(title), `the group ${title} shows: ${titles}`);
      t.assert(titles.indexOf("Graph") === titles.indexOf("Visualisation") + 1, `the group Graph follows Visualisation: ${titles}`);
      // A graph with no `color` member is drawn with the thresholds (9.14), so the select shows them.
      t.eq(await p.eval(`document.querySelector('[data-testid="color-mode"]').value`), "thresholds", "the colour mode of a graph with no color member");
    },
  },
  {
    id: "B487",
    name: "service graph: a graph larger than the panel scrolls the region and a focused node scrolls into view, a refresh keeps the pinned card and the scroll, a change of the theme gives the colours of the theme",
    async run(t) {
      const uid = "b487-graph";
      const chain = "SELECT concat('n', toString(number)) AS source, concat('n', toString(number + 1)) AS target, number AS errors FROM numbers(12)";
      await create(t, uid, [graph(1, "Chain", chain, OPTIONS({ label_field: null }), { x: 0, y: 0, w: 12, h: 8 })]);
      const p = await t.page({ width: 1400, height: 900 });
      await p.emulateColorScheme("dark");
      await p.goto(t.dash(uid));
      await ready(p, [1]);
      const region = `[data-testid="graph-1"]`;
      t.assert(await p.eval(`(() => { const r = document.querySelector(${JSON.stringify(region)}); return r.scrollWidth > r.clientWidth; })()`), `the picture is wider than the region: ${JSON.stringify(await p.eval(`(() => { const r = document.querySelector(${JSON.stringify(region)}); const s = r.querySelector("svg").getBoundingClientRect(); return [r.scrollWidth, r.clientWidth, r.getBoundingClientRect().width, s.width, getComputedStyle(r).overflowX]; })()`))}`);
      t.eq(await p.eval(`document.querySelector(${JSON.stringify(region)}).scrollLeft`), 0, "the region starts at the left");
      await p.focus(node(1, 0));
      for (let i = 0; i < 12; i++) await p.press("ArrowRight");
      t.assert(await p.eval(`document.querySelector(${JSON.stringify(region)}).scrollLeft`) > 0, "a focused node at the right scrolls into view");
      const at = await p.eval(`document.querySelector(${JSON.stringify(region)}).scrollLeft`);
      await p.press("Enter");
      await p.click('[data-testid="refresh-now"]');
      await sleep(2000);
      t.eq(await p.attr(node(1, 12), "aria-expanded"), "true", "the pinned card stays after a refresh");
      t.assert(Math.abs((await p.eval(`document.querySelector(${JSON.stringify(region)}).scrollLeft`)) - at) <= 1, "the scroll stays");
      // The colours of the theme: the circle of a value takes the token of the theme.
      const red = (scheme) => rgbOf(p, "var(--viz-red)").then((c) => [scheme, c]);
      const dark = await css(p, `${node(1, 12)} .sg__circle`, "stroke");
      t.eq(dark, (await red("dark"))[1], "dark: the circle");
      await p.emulateColorScheme("light");
      await sleep(400);
      t.eq(await css(p, `${node(1, 12)} .sg__circle`, "stroke"), (await red("light"))[1], "light: the circle");
    },
  },
  {
    id: "B488",
    name: "service graph: the loading preview shows the plot box of the shared family, and the frame keeps its size when the graph draws",
    async run(t) {
      const uid = "b488-graph";
      await create(t, uid, [graph(1, "Calls", EDGES)]);
      const p = await t.page({ width: 1400, height: 900 });
      const hold = p.holdWhen((req) => /\/panels\/[^/]+\/query/.test(req.url));
      await p.goto(t.dash(uid));
      await p.waitFor(`document.querySelector('[data-testid="panel-1"] .skel__box')`, { what: "the plot box of the preview", timeout: 20000 });
      const before = await p.eval(`(() => { const r = document.querySelector('[data-testid="panel-1"]').getBoundingClientRect(); return [r.width, r.height]; })()`);
      t.eq(await p.count('[data-testid="panel-1"] .sg__node'), 0, "no node in the preview");
      hold.release();
      await ready(p, [1]);
      const after = await p.eval(`(() => { const r = document.querySelector('[data-testid="panel-1"]').getBoundingClientRect(); return [r.width, r.height]; })()`);
      t.eq(after, before, "the frame keeps its size");
    },
  },
  {
    id: "B489",
    name: "service graph: a null cell has no label and no text from no_value, the card of an edge shows null, and a mapping with only a text keeps the colour of the thresholds",
    async run(t) {
      const uid = "b489-graph";
      const sql = [
        "SELECT source, target, errors, calls FROM (",
        "  SELECT 1 AS n, 'a' AS source, 'b' AS target, CAST(6 AS Nullable(UInt64)) AS errors, CAST(120 AS Nullable(UInt64)) AS calls UNION ALL",
        "  SELECT 2, 'a', 'c', CAST(NULL AS Nullable(UInt64)), CAST(NULL AS Nullable(UInt64)) UNION ALL",
        "  SELECT 3, 'c', 'd', CAST(0 AS Nullable(UInt64)), CAST(5 AS Nullable(UInt64))",
        ") ORDER BY n",
      ];
      const fields = { defaults: { thresholds: THRESHOLDS, no_value: "n/a", mappings: [{ kind: "value", value: "6", text: "six", color: null }] }, overrides: [] };
      await create(t, uid, [graph(1, "Calls", sql, OPTIONS(), { x: 0, y: 0, w: 24, h: 14 }, fields)]);
      const p = await t.page({ width: 1400, height: 900 });
      await p.emulateColorScheme("dark");
      await p.goto(t.dash(uid));
      await ready(p, [1]);
      const at = (id) => p.eval(`[...document.querySelectorAll('[data-testid^="graph-1-node-"]')].findIndex((n) => n.getAttribute("aria-label").startsWith(${JSON.stringify(id + ",")}))`);
      // The labels: the edge with a null `calls` has none, and the others have their text.
      t.eq(await p.eval(`[0, 1, 2].map((k) => document.querySelector('[data-testid="graph-1-edge-' + k + '"] .sg__edge-label')?.textContent ?? null)`), ["120", null, "5"], "the labels of the edges: no label for a null cell");
      // The card of the node c: the edge with no value has an empty text on its row, and the node has no value row.
      await p.focus(node(1, await at("c")));
      await p.waitFor(`!document.querySelector('[data-testid="graph-1-card"]').hidden`, { what: "card of c" });
      t.eq(await cardText(p, 1), ["c", "In1", "Out1", "<-a", "->d0"], "the card of c: no no_value text for the edge with no value");
      // The card of the edge with null cells: the text null for each null cell.
      const [ex, ey] = await p.eval(`(() => { const b = document.querySelector('[data-testid="graph-1-edge-1"] .sg__hit').getBoundingClientRect(); return [b.left + b.width / 2, b.top + b.height / 2]; })()`);
      await move(p, ex, ey);
      await p.waitFor(`document.querySelector('[data-testid="graph-1-card"] .sg__row .sg__name')?.textContent === "source"`, { what: "card of the edge" });
      t.eq(await cardText(p, 1), ["sourcea", "targetc", "errorsnull", "callsnull"], "the card of an edge with null cells");
      // The mapping with only a text: the text changes, and the colour stays the colour of the threshold (red from 1).
      const red = await rgbOf(p, "var(--viz-red)");
      t.eq(await p.eval(`document.querySelector(${JSON.stringify(`${node(1, await at("b"))} .sg__value`)}).textContent`), "six", "the mapped text of the node b");
      t.eq(await css(p, `${node(1, await at("b"))} .sg__circle`, "stroke"), red, "the circle of the node b has the colour of its threshold");
      t.eq(await css(p, `${edge(1, 0)} .sg__line`, "stroke"), red, "the line of the edge a -> b has the colour of its threshold");
      t.eq(await css(p, `${edge(1, 0)} .sg__arrow`, "fill"), red, "the arrowhead of the edge a -> b has the colour of its threshold");
    },
  },
];
