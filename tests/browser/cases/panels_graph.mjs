// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases B603 to B607: the nodes frame, the bands, the columns, the width and the fit of the service graph (9.19m), and the scale, the
// tile values and the header strips of the treemap (9.19l). The fixtures copy two panels of a homelab dashboard with synthetic data: the
// "Traffic map" (a proxy, the backends, three pods of Hune, ClickHouse, three replicas, S3 and Keeper) and "Memory by pod" (three Kubernetes
// nodes, their namespaces and their pods). The names of the hosts are synthetic. B603 and B607 write screenshots of both themes.
// B603 the Traffic map with a nodes query. B604 the errors of the nodes frame. B605 the fit to the width, touch and forced colours.
// B606 the form of the graph. B607 the scale and the tile values of the treemap.
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { doc, section } from "../lib/docs.mjs";
import { draftOf, enterEdit, openPanelEditor, waitDraft } from "../lib/ed.mjs";
import { sleep } from "../lib/h.mjs";

// The folder of the screenshots. HUNE_GRAPH_SHOTS overrides it.
const SHOTS = process.env.HUNE_GRAPH_SHOTS || join(process.cwd(), "target", "browser", "panels-graph");
const EVIL = "<img src=x onerror=window.__alerted=1>";
const RANGE = { from: "now-6h", to: "now", timezone: "utc", refresh: null };

// The rows of a synthetic table: each row is one SELECT of literals, and the column `n` keeps the order of the lines.
// A name is quoted, because `group` is a word of SQL.
const rows = (cols, list) => [
  `SELECT ${cols.map((c) => `\`${c}\``).join(", ")} FROM (`,
  ...list.map((r, i) => `  SELECT ${i + 1} AS n, ${r.map((v, k) => `${v === null ? "NULL" : typeof v === "number" ? v : `'${v}'`}${i === 0 ? ` AS \`${cols[k]}\`` : ""}`).join(", ")}${i < list.length - 1 ? " UNION ALL" : ""}`),
  ") ORDER BY n",
];

// --- the Traffic map --------------------------------------------------------------------------------------------------------------
const PODS = [["node-a", "hune-0"], ["node-b", "hune-1"], ["node-c", "hune-2"]];
const REPLICAS = [["node-a", "chi-clickhouse-home-0-0-0", "replica 0"], ["node-b", "chi-clickhouse-home-0-1-0", "replica 1"], ["node-c", "chi-clickhouse-home-0-2-0", "replica 2"]];
const EDGE_ROWS = [
  ["Traefik", "apps-hune", 12400, 0.2], ["Traefik", "apps-portal", 3100, 0], ["Traefik", "apps-stowr", 260, 100],
  ...PODS.map(([n, p], i) => ["apps-hune", `${n} · ${p}`, [5200, 4100, 3100][i], [0.1, 0.4, 2.5][i]]),
  ...PODS.map(([n, p], i) => [`${n} · ${p}`, "ClickHouse (otel)", [900, 760, 620][i], [0, 0.3, 1.2][i]]),
  ...REPLICAS.map(([, r], i) => ["ClickHouse (otel)", r, [1100, 700, 480][i], [0, 0, 6.2][i]]),
  ...REPLICAS.map(([, r], i) => [r, "S3 (SeaweedFS)", [8800, 7600, 5100][i], [0, 0.2, 0][i]]),
  ...REPLICAS.map(([, r], i) => [r, "ClickHouse Keeper", [2400, 2300, 2350][i], 0]),
];
const NODE_ROWS = [
  ["Traefik", "Traefik", "", 0, "Traefik", 0.2],
  ["apps-hune", "hune", "", 1, "Backends", 0.2], ["apps-portal", "portal", "", 1, "Backends", 0], ["apps-stowr", "stowr", "", 1, "Backends", 100],
  ["apps-idle", "idle", "", 1, "Backends", null],
  ...PODS.map(([n, p], i) => [`${n} · ${p}`, p, n, 2, "Hune", [0.1, 0.4, 2.5][i]]),
  ["ClickHouse (otel)", "ClickHouse", "", 3, "ClickHouse", 0.4],
  ...REPLICAS.map(([n, r, title], i) => [r, title, n, 4, "Replicas", [0, 0, 6.2][i]]),
  ["S3 (SeaweedFS)", "S3", "", 5, "S3 and Keeper", 0.1], ["ClickHouse Keeper", "Keeper", "", 5, "S3 and Keeper", 0],
];
const EDGES_SQL = rows(["source", "target", "requests", "errors_pct"], EDGE_ROWS);
const NODES_SQL = rows(["id", "title", "group", "rank", "rank_title", "errors_pct"], NODE_ROWS);
// The field settings of the panel of the operator: the requests as a count, the share of errors with the steps 1 % and 5 %.
const TRAFFIC_FIELDS = {
  defaults: {},
  overrides: [
    { match: { by: "name", value: "requests" }, set: { unit: "short", decimals: 0 } },
    { match: { by: "name", value: "errors_pct" }, set: { unit: "percent", decimals: 1, color: { mode: "thresholds", fixed: null }, thresholds: { mode: "absolute", steps: [{ value: null, color: "green" }, { value: 1, color: "yellow" }, { value: 5, color: "red" }] } } },
  ],
};
const query = (sql, extra = {}) => ({ source: "prod", format: "table", sql, ...extra });
const graph = (id, title, edges, nodes, options, grid = { x: 0, y: 0, w: 24, h: 16 }, fields = TRAFFIC_FIELDS) => ({
  id, type: "service_graph", title, description: "", transparent: false, grid,
  data: { query: { ...query(edges), min_interval: null, max_data_points: null }, ...(nodes ? { extra_queries: [{ ref: "B", ...query(nodes) }] } : {}) },
  transforms: [], fields, options, links: [],
});
const OPTIONS = (over = {}) => ({ source_field: null, target_field: null, color_field: "errors_pct", label_field: "requests", ...over });

// --- Memory by pod ----------------------------------------------------------------------------------------------------------------
const MIB = 1048576;
const PODS_MEM = [
  ["node-a", "apps", "hune-0", 410, 41.2], ["node-a", "apps", "portal-0", 180, 36.5], ["node-a", "monitoring", "otel-collector-0", 620, 77.4],
  ["node-a", "monitoring", "otel-agent-a", 140, 28], ["node-a", "kube-system", "coredns-a", 60, 30.1], ["node-a", "storage", "seaweedfs-volume-0", 900, 45],
  ["node-b", "apps", "hune-1", 395, 39.5], ["node-b", "apps", "stowr-0", 230, 92.3], ["node-b", "databases", "chi-clickhouse-home-0-1-0", 2900, 72.5],
  ["node-b", "monitoring", "otel-agent-b", 150, 30], ["node-b", "storage", "seaweedfs-volume-1", 880, 44], ["node-b", "storage", "seaweedfs-master-0", 120, 24],
  ["node-c", "apps", "hune-2", 420, 42], ["node-c", "databases", "chi-clickhouse-home-0-2-0", 3100, 77.5], ["node-c", "databases", "chi-keeper-0", 310, 31],
  ["node-c", "monitoring", "otel-agent-c", 145, 29], ["node-c", "storage", "seaweedfs-volume-2", 870, 43.5], ["node-c", "kube-system", "metrics-server", 70, 0],
  ["node-a", "databases", "chi-clickhouse-home-0-0-0", 2800, 70.1], ["node-b", "kube-system", "coredns-b", 58, 29],
];
const TREE_SQL = rows(["node", "workload", "memory", "of_limit"], PODS_MEM.map(([n, ns, pod, mib, share]) => [n, `${ns} / ${pod}`, mib * MIB, share]));
const TREE_FIELDS = {
  defaults: {},
  overrides: [
    { match: { by: "name", value: "memory" }, set: { unit: "bytes", decimals: 1 } },
    { match: { by: "name", value: "of_limit" }, set: { unit: "percent", decimals: 1, min: 0, max: 100, color: { mode: "thresholds", fixed: null }, thresholds: { mode: "absolute", steps: [{ value: null, color: "green" }, { value: 70, color: "yellow" }, { value: 90, color: "red" }] } } },
  ],
};
const treemap = (id) => ({
  id, type: "treemap", title: "Memory by pod", description: "", transparent: false, grid: { x: 0, y: 0, w: 24, h: 12 },
  data: { query: { ...query(TREE_SQL), min_interval: null, max_data_points: null } }, transforms: [], fields: TREE_FIELDS,
  options: { tiling: "squarify", label_field: "workload", size_field: "memory", color_field: "of_limit", group_field: "node", label_fields: ["of_limit"], path_separator: " / " },
  links: [],
});

// --- the helpers ------------------------------------------------------------------------------------------------------------------
const create = async (t, uid, title, panels) => {
  if ((await t.api.dashboard(uid)).status === 200) return;
  const r = await t.api.create("transit", doc(uid, title, [section(null, panels)], { time: RANGE }));
  t.assert(r.status === 201, `create ${uid}: ${r.status} ${r.text.slice(0, 600)}`);
};
const ready = (p, ids, state = "ready") => p.waitFor(`${JSON.stringify(ids)}.every((id) => document.querySelector('[data-testid="panel-' + id + '"]')?.dataset.state === ${JSON.stringify(state)})`, { what: `panels ${ids} ${state}`, timeout: 30000 });
const hook = (p, id, name = "graph") => p.eval(`JSON.parse(document.querySelector('[data-testid="panel-${id}"] .panel__plot').dataset.${name} || "null")`);
// The rgb of a CSS colour, also of a color-mix: a canvas paints it.
const PAINT = `(c) => { const k = document.createElement("canvas"); k.width = k.height = 1; const x = k.getContext("2d"); x.fillStyle = "#000"; x.fillStyle = c; x.fillRect(0, 0, 1, 1); const d = x.getImageData(0, 0, 1, 1).data; return \`rgb(\${d[0]}, \${d[1]}, \${d[2]})\`; }`;
const paint = (p, expr) => p.eval(`(${PAINT})(${expr})`);
const lum = (rgb) => {
  const [r, g, b] = /rgba?\((\d+), (\d+), (\d+)/.exec(rgb).slice(1).map((n) => Number(n) / 255).map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const contrast = (a, b) => {
  const [x, y] = [lum(a), lum(b)].sort((m, n) => n - m);
  return (x + 0.05) / (y + 0.05);
};
const shot = async (p, name) => {
  mkdirSync(SHOTS, { recursive: true });
  await p.screenshot(join(SHOTS, `${name}.png`));
};
const NODE_SEL = (id) => `[data-testid^="graph-${id}-node-"]`;

export const cases = [
  {
    id: "B603",
    name: "service graph: the Traffic map with a nodes query in both themes: the boxes of the Kubernetes nodes, the column titles, an idle backend, a down source, the widths and the contrast",
    timeout: 240000,
    async run(t) {
      const uid = "b603-traffic";
      // Panel 1: the Traffic map with the nodes query. Panel 2: the panel of the operator as it is today, with one query: it draws as before.
      const oldEdges = rows(["source", "target", "requests", "errors_pct"], EDGE_ROWS);
      await create(t, uid, "Edge & Telemetry", [
        graph(1, "Traffic map", EDGES_SQL, NODES_SQL, OPTIONS({ width_field: "requests", fit_width: true }), { x: 0, y: 0, w: 24, h: 26 }),
        graph(2, "Traffic map (one query)", oldEdges, null, OPTIONS(), { x: 0, y: 26, w: 24, h: 14 }),
      ]);
      for (const [scheme, vw] of [["dark", 1400], ["light", 1400], ["dark", 390]]) {
        const p = await t.page({ width: vw, height: 1500 });
        await p.emulateColorScheme(scheme);
        await p.goto(t.dash(uid));
        await ready(p, [1, 2]);
        await shot(p, `traffic-map-${scheme}-${vw}`);
        t.eq(await p.eval("document.documentElement.scrollWidth - document.documentElement.clientWidth"), 0, `${scheme} ${vw}: the page has no horizontal scroll`);
        const h = await hook(p, 1);
        t.eq([h.nodes, h.edges, h.layers, h.limit, h.fit], [14, 18, 6, null, true], `${scheme}: the counts of the map`);
        t.eq(h.bands, ["node-a", "node-b", "node-c"], `${scheme}: one box for each Kubernetes node`);
        t.eq(h.titles, ["Traefik", "Backends", "Hune", "ClickHouse", "Replicas", "S3 and Keeper"], `${scheme}: the titles of the columns`);
        // The facts of the picture: each node in the box of its group, each column title over its column.
        const facts = await p.eval(`(() => {
          const root = document.querySelector('[data-testid="graph-1"]');
          const r = (e) => { const b = e.getBoundingClientRect(); return { left: b.left, right: b.right, top: b.top, bottom: b.bottom, width: b.width }; };
          const boxes = [...root.querySelectorAll(".sg__band")].map((b) => ({ name: b.querySelector(".sg__band-title").textContent, box: r(b.querySelector(".sg__band-box")) }));
          const nodes = [...root.querySelectorAll('${NODE_SEL(1)}')].map((n) => ({ name: n.getAttribute("aria-label"), text: n.querySelector(".sg__id").textContent, c: r(n.querySelector(".sg__circle")), t: r(n.querySelector(".sg__id")) }));
          const columns = [...root.querySelectorAll(".sg__column")].map((c) => ({ text: c.textContent, x: r(c).left + r(c).width / 2, bottom: r(c).bottom }));
          return { boxes, nodes, columns };
        })()`);
        for (const n of facts.nodes) {
          const g = /, group (node-[abc]),/.exec(n.name);
          const inside = facts.boxes.filter((b) => n.c.left >= b.box.left && n.c.right <= b.box.right && n.c.top >= b.box.top && n.t.bottom <= b.box.bottom).map((b) => b.name);
          t.eq(inside, g ? [g[1]] : [], `${scheme}: ${n.name}: the box that holds the node and its text`);
        }
        const xs = [...new Set(facts.nodes.map((n) => Math.round(n.c.left + n.c.width / 2)))].sort((a, b) => a - b);
        t.eq(xs.length, 6, `${scheme}: six columns`);
        facts.columns.forEach((c, i) => t.assert(Math.abs(c.x - xs[i]) <= 1, `${scheme}: the title ${c.text} is over its column: ${c.x} ${xs[i]}`));
        t.assert(facts.columns.every((c) => c.bottom <= Math.min(...facts.nodes.map((n) => n.c.top))), `${scheme}: the titles are above the nodes`);
        t.assert(facts.nodes.some((n) => n.text === "replica 0") && !facts.nodes.some((n) => n.text.startsWith("chi-clickhouse")), `${scheme}: the title replaces the id of 25 code points`);
        // The idle backend has no edge and no value: the dashed neutral circle. The down source is red, from its own value.
        const idle = facts.nodes.findIndex((n) => n.name.startsWith("idle, "));
        const down = facts.nodes.findIndex((n) => n.name.startsWith("stowr, "));
        t.eq(facts.nodes[idle].name, "idle, no value, 0 in, 0 out", `${scheme}: the name of the idle backend`);
        const style = (i, prop) => p.eval(`getComputedStyle(document.querySelectorAll('${NODE_SEL(1)}')[${i}].querySelector(".sg__circle"))[${JSON.stringify(prop)}]`);
        t.eq(await style(idle, "stroke"), await paint(p, `getComputedStyle(document.body).getPropertyValue("--muted")`), `${scheme}: the idle backend has the neutral colour`);
        t.eq((await style(idle, "strokeDasharray")).replace(/px/g, ""), "6, 3", `${scheme}: the idle backend has the dashed circle`);
        t.eq(await style(down, "stroke"), await paint(p, `getComputedStyle(document.querySelector('[data-testid="graph-1"]')).getPropertyValue("--viz-red") || "red"`), `${scheme}: the down source is red`);
        // The width of an edge grows with its requests: the edge with the most requests is 3.5 px.
        const widths = await p.eval(`[...document.querySelectorAll('[data-testid^="graph-1-edge-"] .sg__line')].map((l) => parseFloat(getComputedStyle(l).strokeWidth))`);
        const order = EDGE_ROWS.map((r, i) => [r[2], widths[i]]).sort((a, b) => a[0] - b[0]);
        t.assert(order.every((x, i) => i === 0 || x[1] >= order[i - 1][1]), `${scheme}: the widths follow the requests: ${JSON.stringify(order)}`);
        t.eq(Math.max(...widths), 3.5, `${scheme}: the largest width`);
        // The contrast of the texts: a node text on the box, a box title on the box, a column title on the panel.
        const ink = await paint(p, `getComputedStyle(document.querySelector('[data-testid="graph-1"] .sg__id')).fill`);
        const box = await paint(p, `getComputedStyle(document.querySelector('[data-testid="graph-1"] .sg__band-box')).fill`);
        const panelBg = await paint(p, `getComputedStyle(document.body).getPropertyValue("--surface-panel")`);
        const titleInk = await paint(p, `getComputedStyle(document.querySelector('[data-testid="graph-1"] .sg__band-title')).fill`);
        const colInk = await paint(p, `getComputedStyle(document.querySelector('[data-testid="graph-1"] .sg__column')).fill`);
        t.assert(contrast(ink, box) >= 4.5, `${scheme}: a node text on a box: ${contrast(ink, box).toFixed(2)}`);
        t.assert(contrast(titleInk, box) >= 4.5, `${scheme}: a box title: ${contrast(titleInk, box).toFixed(2)}`);
        t.assert(contrast(colInk, panelBg) >= 4.5, `${scheme}: a column title: ${contrast(colInk, panelBg).toFixed(2)}`);
        t.eq(await p.eval(`document.querySelector('[data-testid="graph-1"] .sg__bands').getAttribute("aria-hidden")`), "true", `${scheme}: the boxes are hidden from the tree`);
        // The panel of one query still draws as before: the ids are the texts, and no box.
        const old = await hook(p, 2);
        t.eq([old.nodes, old.bands, old.titles, old.fit], [13, [], [], false], `${scheme}: the panel with one query`);
        await p.close();
      }
    },
  },
  {
    id: "B604",
    name: "service graph: each error of the nodes frame has its exact text, a hostile group stays text, and a hidden nodes query gives the graph of one query",
    timeout: 180000,
    async run(t) {
      const uid = "b604-nodes";
      const edges = ["SELECT 'a' AS source, 'b' AS target, 1 AS errors"];
      const o = { source_field: null, target_field: null, color_field: "errors", label_field: null };
      const list = [
        ["SELECT 'a' AS id, 'x' AS label", "The nodes frame has the field label. Its fields can be id, title, group, rank, rank_title and errors."],
        ["SELECT 'a' AS id, 'b' AS ID", "The nodes frame has two fields id."],
        ["SELECT 'a' AS title", "The nodes frame has no field id."],
        ["SELECT 1 AS id", "The field id of the nodes frame must be a text field. Its kind is number."],
        ["SELECT 'a' AS id, 'x' AS rank_title", "The field rank_title of the nodes frame needs the field rank."],
        ["SELECT '' AS id", "Row 1 of the nodes: the field id is empty."],
        ["SELECT id FROM (SELECT 1 AS n, 'a' AS id UNION ALL SELECT 2, 'b' UNION ALL SELECT 3, 'a') ORDER BY n", "Row 3 of the nodes: the node a is a second node. Row 1 has it."],
        ["SELECT 'a' AS id, CAST(NULL AS Nullable(Float64)) AS rank", "Row 1 of the nodes: the field rank is empty."],
        ["SELECT 'a' AS id, 1.5 AS rank", "Row 1 of the nodes: the field rank has the value 1.5. A rank is a whole number from 0 to 199."],
        ["SELECT 'a' AS id, 200 AS rank", "Row 1 of the nodes: the field rank has the value 200. A rank is a whole number from 0 to 199."],
        ["SELECT id, rank, rank_title FROM (SELECT 1 AS n, 'a' AS id, 1 AS rank, 'Hune' AS rank_title UNION ALL SELECT 2, 'b', 1, 'Pods') ORDER BY n", "Row 2 of the nodes: the rank 1 has the title Pods. Row 1 gives it the title Hune."],
        ["SELECT 'a' AS id, nan AS errors", "Row 1 of the nodes: the field errors has the value NaN. It is not a number."],
        ["SELECT 'a' AS id", "Row 1: the edge a -> b names the node b, and the nodes frame has no row for it."],
      ];
      const panels = list.map(([nodes], i) => graph(i + 1, `case ${i + 1}`, edges, [nodes], o, { x: (i % 3) * 8, y: Math.floor(i / 3) * 6, w: 8, h: 6 }, { defaults: {}, overrides: [] }));
      const hostile = `SELECT id, \`group\` FROM (SELECT 1 AS n, 'a' AS id, '${EVIL}' AS \`group\` UNION ALL SELECT 2, 'b', '') ORDER BY n`;
      panels.push(graph(20, "hostile", edges, [hostile], o, { x: 0, y: 40, w: 12, h: 8 }, { defaults: {}, overrides: [] }));
      const hidden = graph(21, "hidden nodes", edges, ["SELECT 'zzz' AS nope"], o, { x: 12, y: 40, w: 12, h: 8 }, { defaults: {}, overrides: [] });
      hidden.data.extra_queries[0].hide = true;
      panels.push(hidden);
      await create(t, uid, "Nodes frame errors", panels);
      const p = await t.page({ width: 1400, height: 1600 });
      t.allow(p, /console\.error: Error: (The nodes frame|The field|Row \d)/);
      await p.eval("window.__alerted = 0");
      await p.goto(t.dash(uid));
      await ready(p, list.map((_, i) => i + 1), "error");
      for (const [i, [, want]] of list.entries()) t.eq(await p.text(`[data-testid="panel-${i + 1}-error"] .panel__error-text`), want, `case ${i + 1}: the text of the error`);
      await ready(p, [20, 21]);
      t.eq(await p.text('[data-testid="graph-20"] .sg__band-title'), EVIL, "the hostile group is text");
      t.eq(await p.count('[data-testid="graph-20"] img'), 0, "no element from the text");
      t.eq(await p.eval("window.__alerted || 0"), 0, "no script from the text");
      const h = await hook(p, 21);
      t.eq([h.nodes, h.bands], [2, []], "a hidden nodes query gives the graph of one query");
    },
  },
  {
    id: "B605",
    name: "service graph: fit_width at 1400, 768 and 390 px with the smallest scale 0.75, a focus card at the node, a tap on a touch screen, and forced colours",
    timeout: 240000,
    async run(t) {
      const uid = "b605-fit";
      // Five columns: the natural width is 880 px.
      const five = rows(["source", "target"], [["a", "b"], ["b", "c"], ["c", "d"], ["d", "e"], ["a", "f"]]);
      await create(t, uid, "Fit", [graph(1, "Five columns", five, null, { source_field: null, target_field: null, color_field: null, label_field: null, fit_width: true }, { x: 0, y: 0, w: 24, h: 10 }, { defaults: {}, overrides: [] })]);
      const measure = (p) => p.eval(`(() => { const root = document.querySelector('[data-testid="graph-1"]'); const s = root.querySelector("svg"); const c = root.querySelector(".sg__circle").getBoundingClientRect();
        return { region: root.clientWidth, width: s.getBoundingClientRect().width, natural: Number(s.getAttribute("width")), scroll: root.scrollWidth > root.clientWidth, node: c.width, page: document.documentElement.scrollWidth - document.documentElement.clientWidth }; })()`);
      for (const [vw, want] of [[1400, "natural"], [768, "region"], [390, "floor"]]) {
        const p = await t.page({ width: vw, height: 900 });
        await p.goto(t.dash(uid));
        await ready(p, [1]);
        const m = await measure(p);
        t.eq(m.natural, 880, `${vw}: the natural width`);
        if (want === "natural") t.assert(Math.abs(m.width - 880) < 0.5 && !m.scroll, `${vw}: the natural size: ${JSON.stringify(m)}`);
        if (want === "region") t.assert(Math.abs(m.width - m.region) < 1 && m.width < 880 && m.width >= 660 && !m.scroll, `${vw}: the width of the region: ${JSON.stringify(m)}`);
        if (want === "floor") t.assert(Math.abs(m.width - 660) < 0.5 && m.scroll, `${vw}: the scale 0.75 and the region scrolls: ${JSON.stringify(m)}`);
        t.assert(m.node >= 24 - 0.01, `${vw}: a node is 24 px wide or more: ${m.node}`);
        t.eq(m.page, 0, `${vw}: the page has no horizontal scroll`);
        // A focus card is at its node at each scale: 12 px right of the circle, inside the region.
        await p.eval(`document.querySelector('[data-testid="graph-1-node-1"]').focus()`);
        const at = await p.eval(`(() => { const c = document.querySelector('[data-testid="graph-1-node-1"] .sg__circle').getBoundingClientRect(); const k = document.querySelector('[data-testid="graph-1-card"]'); const r = k.getBoundingClientRect(); return { hidden: k.hidden, dx: r.left - c.right, top: r.top - c.top }; })()`);
        t.assert(!at.hidden && Math.abs(at.dx - 12) <= 2, `${vw}: the focus card follows the scale: ${JSON.stringify(at)}`);
        await p.close();
      }
      // A tap on a node pins its card on a touch screen.
      const p = await t.page({ width: 768, height: 900 });
      await p.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
      await p.goto(t.dash(uid));
      await ready(p, [1]);
      const c = await p.eval(`(() => { const r = document.querySelector('[data-testid="graph-1-node-2"] .sg__circle').getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; })()`);
      await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [c] });
      await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
      await p.waitFor(`document.querySelector('[data-testid="graph-1-node-2"]').getAttribute("aria-expanded") === "true"`, { what: "the pinned card of a tap" });
      t.eq(await p.eval(`document.querySelector('[data-testid="graph-1-card"]').hidden`), false, "the card of the tap shows");
      await p.send("Emulation.setTouchEmulationEnabled", { enabled: false });
      await p.close();
      // Forced colours: the boxes, the titles and the lines take the system colours.
      const uid2 = "b605-forced";
      await create(t, uid2, "Forced", [graph(1, "Traffic map", EDGES_SQL, NODES_SQL, OPTIONS({ width_field: "requests" }), undefined)]);
      const q = await t.page({ width: 1400, height: 1100 });
      await q.send("Emulation.setEmulatedMedia", { features: [{ name: "forced-colors", value: "active" }] });
      await q.goto(t.dash(uid2));
      await ready(q, [1]);
      const sys = await q.eval(`(() => { const d = document.createElement("i"); d.style.color = "CanvasText"; document.body.append(d); const c = getComputedStyle(d).color; d.remove(); return c; })()`);
      const look = await q.eval(`(() => { const g = (s, p) => getComputedStyle(document.querySelector('[data-testid="graph-1"] ' + s))[p]; return [g(".sg__band-box", "stroke"), g(".sg__band-title", "fill"), g(".sg__column", "fill"), g(".sg__line", "stroke")]; })()`);
      t.eq(look, [sys, sys, sys, sys], "forced colours: the box line, the titles and the lines are CanvasText");
      await q.close();
    },
  },
  {
    id: "B606",
    name: "service graph: the form writes and removes width_field and fit_width in the order of 4.33k, and Add query adds the nodes query and stops at two queries",
    timeout: 180000,
    async run(t) {
      const uid = "b606-form";
      await create(t, uid, "Form", [graph(1, "Traffic map", EDGES_SQL, null, OPTIONS())]);
      const p = await t.page({ width: 1500, height: 1100 });
      await p.goto(t.dash(uid));
      await ready(p, [1]);
      await enterEdit(p);
      await openPanelEditor(p, 1);
      await p.waitSel('[data-testid="graph-width-field"]', { timeout: 30000 });
      await p.waitFor(`document.querySelector('[data-testid="graph-width-field"]').options.length > 1`, { what: "the field names" });
      t.eq(await p.eval(`document.querySelector('[data-testid="graph-width-field"]').options[0].text`), "No width field", "the first item of the width field");
      const options = async () => (await draftOf(p, uid))?.document.sections[0].panels[0].options ?? OPTIONS();
      const until = async (pred) => {
        for (let i = 0; i < 50 && !pred(await options()); i++) await sleep(100);
        return options();
      };
      await p.select('[data-testid="graph-width-field"]', "requests");
      let o = await until((x) => x.width_field === "requests");
      t.eq(o.width_field, "requests", "the width field is written");
      await p.click('[data-testid="graph-fit-width"]');
      o = await until((x) => x.fit_width === true);
      t.eq(Object.keys(o), ["source_field", "target_field", "color_field", "label_field", "width_field", "fit_width"], "the order of 4.33k");
      await p.click('[data-testid="graph-fit-width"]');
      o = await until((x) => !("fit_width" in x));
      t.assert(!("fit_width" in o), "off removes fit_width");
      await p.select('[data-testid="graph-width-field"]', "");
      o = await until((x) => !("width_field" in x));
      t.assert(!("width_field" in o), "the first item removes width_field");
      // "Add query" adds the nodes query once.
      t.eq(await p.eval(`document.querySelector('[data-testid="query-add"]').getAttribute("aria-disabled")`), "false", "Add query is active with one query");
      await p.click('[data-testid="query-add"]');
      await p.waitFor(`document.querySelector('[data-testid="query-add"]').getAttribute("aria-disabled") === "true"`, { what: "Add query stops at two queries" });
      t.eq(await p.eval(`document.querySelector('[data-testid="query-add"]').getAttribute("title")`), "A service graph has two queries at most: the edges and the nodes.", "the tooltip of Add query");
      const d = await waitDraft(p, uid, (x) => (x.document.sections[0].panels[0].data.extra_queries || []).length === 1);
      t.eq(d.document.sections[0].panels[0].data.extra_queries.length, 1, "the draft has the nodes query");
      await p.close();
      // The preview of the editor draws the nodes of the second query, as the dashboard does (9.22a).
      const uid2 = "b606-preview";
      await create(t, uid2, "Preview", [graph(1, "Traffic map", EDGES_SQL, NODES_SQL, OPTIONS())]);
      const q = await t.page({ width: 1500, height: 1100 });
      await q.goto(t.dash(uid2));
      await ready(q, [1]);
      await enterEdit(q);
      await openPanelEditor(q, 1);
      await q.waitFor(`(() => { const h = document.querySelector('[data-testid="panel-editor"] .panel__plot')?.dataset.graph; return h && JSON.parse(h).nodes > 0; })()`, { what: "the preview of the graph", timeout: 30000 });
      const h = await q.eval(`JSON.parse(document.querySelector('[data-testid="panel-editor"] .panel__plot').dataset.graph)`);
      t.eq([h.nodes, h.bands], [14, ["node-a", "node-b", "node-c"]], "the preview has the nodes and the boxes of the nodes query");
      await q.close();
    },
  },
  {
    id: "B607",
    name: "treemap: Memory by pod in both themes at 1400 and 390 px: the scale of the thresholds, the share of the limit in the tiles, the header strips and their contrast",
    timeout: 240000,
    async run(t) {
      const uid = "b607-memory";
      await create(t, uid, "Compute & Workloads", [treemap(1)]);
      for (const scheme of ["dark", "light"]) {
        for (const vw of [1400, 390]) {
          const p = await t.page({ width: vw, height: 1000 });
          await p.emulateColorScheme(scheme);
          await p.goto(t.dash(uid));
          await ready(p, [1]);
          const h = await hook(p, 1, "treemap");
          t.eq(h.scale, ["< 70.0%", "70.0%+", "90.0%+"], `${scheme} ${vw}: the scale in the hook`);
          t.eq(await p.eval(`[...document.querySelectorAll('[data-testid="treemap-1-scale"]')].map((e) => e.textContent)`), ["< 70.0%", "70.0%+", "90.0%+"], `${scheme} ${vw}: the legend`);
          // Each swatch has the tint of a tile of its step: the same colour as a tile with a value of that step.
          const sw = await p.eval(`[...document.querySelectorAll('[data-testid="treemap-1-scale"] .tm__swatch')].map((s) => getComputedStyle(s).backgroundColor)`);
          t.eq(new Set(sw).size, 3, `${scheme} ${vw}: three colours in the scale`);
          // A tile of the full or the compact form shows its memory and its share of the limit.
          const tiles = await p.eval(`[...document.querySelectorAll('[data-testid="treemap-1"] .tm__node.is-tile')].map((c) => ({ name: c.querySelector(".tm__name").textContent, size: c.querySelector(".tm__size").textContent, meta: c.querySelector(".tm__meta") ? [c.querySelector(".tm__meta").textContent, !c.querySelector(".tm__meta").hidden] : null, form: c.querySelector(".tm__label").className }))`);
          const shown = tiles.filter((x) => x.meta && x.meta[1]);
          t.assert(shown.length >= 3, `${scheme} ${vw}: tiles show their share: ${JSON.stringify(tiles.slice(0, 6))}`);
          const ch = tiles.find((x) => x.name === "chi-clickhouse-home-0-2-0");
          t.assert(ch && ch.size === "3.0 GiB" && ch.meta && ch.meta[0] === "77.5%", `${scheme} ${vw}: the largest replica: ${JSON.stringify(ch)}`);
          // The header strips: the first level is stronger, and the text of each header has 4.5:1 on its strip.
          const strips = await p.eval(`[...document.querySelectorAll('[data-testid="treemap-1"] .tm__node.has-head')].map((g) => ({ top: g.classList.contains("is-top"), name: g.querySelector(".tm__name").textContent, ink: getComputedStyle(g.querySelector(".tm__name")).color, fill: getComputedStyle(g, "::before").backgroundColor }))`);
          t.assert(strips.some((s) => s.top) && strips.some((s) => !s.top), `${scheme} ${vw}: a first level and a next level: ${JSON.stringify(strips.map((s) => [s.name, s.top]))}`);
          for (const s of strips) {
            const fill = await paint(p, JSON.stringify(s.fill));
            t.assert(contrast(await paint(p, JSON.stringify(s.ink)), fill) >= 4.5, `${scheme} ${vw}: the header ${s.name}: ${contrast(await paint(p, JSON.stringify(s.ink)), fill).toFixed(2)}`);
          }
          const tops = new Set(strips.filter((s) => s.top).map((s) => s.fill));
          const inner = new Set(strips.filter((s) => !s.top).map((s) => s.fill));
          t.assert([...tops].every((f) => !inner.has(f)), `${scheme} ${vw}: the first level has another strip than the next level`);
          t.eq(await p.eval("document.documentElement.scrollWidth - document.documentElement.clientWidth"), 0, `${scheme} ${vw}: no horizontal scroll`);
          await shot(p, `memory-by-pod-${scheme}-${vw}`);
          await p.close();
        }
      }
      // A new theme gives the swatches the shade of the other theme.
      const p = await t.page({ width: 1400, height: 1000 });
      await p.emulateColorScheme("dark");
      await p.goto(t.dash(uid));
      await ready(p, [1]);
      const before = await p.eval(`getComputedStyle(document.querySelector('[data-testid="treemap-1-scale"] .tm__swatch')).backgroundColor`);
      await p.emulateColorScheme("light");
      await p.waitFor(`getComputedStyle(document.querySelector('[data-testid="treemap-1-scale"] .tm__swatch')).backgroundColor !== ${JSON.stringify(before)}`, { what: "the new shade of the swatch" });
      await p.close();
    },
  },
];
