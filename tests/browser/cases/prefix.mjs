// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser cases B26, B573 and B786 (6.1, 6.25, 9.5, 9.6, 12.6a, 30a.2): one Hune behind the strip proxy of lib/strip_proxy.mjs, under the
// prefixes `/hune/` (the server `prefix`) and `/grafana/` (the server `grafana`) at the same time. Hune has no key for a prefix. The
// server has a PostgreSQL store and the alert module on (lib/prefix.mjs). B573 also runs in Firefox (HUNE_BROWSER=firefox).
import { doc, panel, section, SQL } from "../lib/docs.mjs";
import { api } from "../lib/env.mjs";
import { moreItem } from "../lib/ed.mjs";
import { sleep, waitPanelsReady } from "../lib/h.mjs";

const IDS = [1, 2];

/** A small dashboard with a stat, a table, and a dashboard link `./d/<other>` (4.5a, 4.23 rule 5). */
function prefixDoc(uid, title, other) {
  const g = (x, y, w, h) => ({ x, y, w, h });
  return doc(uid, title, [
    section("Overview", [
      panel(1, "stat", "Stat one", "SELECT 7 AS value", { grid: g(0, 0, 6, 4) }),
      panel(2, "table", "Table", SQL.table, { grid: g(6, 0, 12, 8) }),
    ]),
  ], {
    links: [{ kind: "link", title: "Other board", url: `./d/${other}`, target_blank: false, include_vars: false, keep_time: false }],
  });
}

async function ensure(t, server, document, folder = "") {
  const a = api(server);
  if ((await a.dashboard(document.uid)).status === 200) return;
  if (folder && (await a.call("GET", "api/folders")).json.items.every((f) => f.id !== folder)) {
    const f = await a.createFolder(folder, "Prefix desk");
    t.assert(f.status === 201, `folder ${folder}: ${f.status} ${f.text.slice(0, 200)}`);
  }
  const r = await a.create(folder || null, document);
  t.assert(r.status === 201, `create ${document.uid}: ${r.status} ${r.text.slice(0, 300)}`);
}

/** The facts of the address of a page: the path, the base URL, the history state, and the view. */
const where = (p) =>
  p.eval(`({ path: location.pathname, href: location.href, base: document.baseURI, baseAttr: document.querySelector("base").getAttribute("href"),
    state: JSON.stringify(history.state), view: document.documentElement.getAttribute("data-hune-view") })`);

/** Each path of the address bar, of the base URL and of `history.state` is under the prefix (6.25, 9.5). */
async function underPrefix(t, p, server, what) {
  const w = await where(p);
  const root = server.origin + server.prefix;
  t.assert(w.path.startsWith(server.prefix), `${what}: the address ${w.path} is not under ${server.prefix}`);
  t.eq(w.base, root, `${what}: document.baseURI`);
  t.eq(w.baseAttr, root, `${what}: the pinned base (9.6 step 2)`);
  for (const m of (w.state || "").matchAll(/"(\/[^"]*)"/g)) t.assert(m[1].startsWith(server.prefix), `${what}: history.state names ${m[1]}`);
  return w;
}

/** No request of the page leaves the prefix of its address, and the proxy saw no path with no prefix. `expected` lists the URLs of an
 *  expected status 404: the page "This address does not exist." */
function requestsUnderPrefix(t, p, server, what, expected = []) {
  const root = server.origin + server.prefix;
  const outside = p.requests.filter((r) => /^https?:/.test(r.url) && !r.url.startsWith(root)).map((r) => r.url);
  t.eq(outside, [], `${what}: requests outside ${server.prefix}`);
  const failed = p.requests.filter((r) => r.url.startsWith(root) && r.status !== null && r.status >= 400 && !(r.status === 404 && expected.includes(r.url))).map((r) => [r.url, r.status]);
  t.eq(failed, [], `${what}: failed requests`);
  t.eq(server.proxy.outside, [], `${what}: the proxy got a path with no prefix`);
}

const back = async (p) => {
  const before = await p.eval("location.href");
  await p.eval("history.back()");
  await p.waitFor(`location.href !== ${JSON.stringify(before)}`, { what: "Back" });
  await p.idle();
};
const forward = async (p) => {
  const before = await p.eval("location.href");
  await p.eval("history.forward()");
  await p.waitFor(`location.href !== ${JSON.stringify(before)}`, { what: "Forward" });
  await p.idle();
};
const view = (p, name) => p.waitFor(`document.documentElement.getAttribute("data-hune-view") === ${JSON.stringify(name)}`, { what: `view ${name}`, timeout: 15000 });

async function panelMenuItem(p, id, item) {
  await p.click(p.tid(`panel-${id}-menu`));
  await p.waitSel(`.menu ${p.tid(`panel-${id}-${item}`)}`);
  await p.click(`.menu ${p.tid(`panel-${id}-${item}`)}`);
}

export const cases = [
  {
    id: "B26",
    name: "the application works through a proxy that removes the prefix, under /hune/ and /grafana/ at the same time",
    server: "prefix",
    timeout: 240000,
    async run(t) {
      const hune = t.servers.prefix;
      const grafana = t.servers.grafana;
      await ensure(t, hune, prefixDoc("pfx-one", "Prefix one", "pfx-two"));
      for (const server of [hune, grafana]) {
        const what = server.prefix;
        const p = await t.open(server.url);
        await p.waitSel(p.tid("app-header"));
        t.eq((await underPrefix(t, p, server, `${what} list`)).path, server.prefix, `${what}: the list`);
        t.eq(await p.eval(`document.querySelector(".brand").href`), server.url, `${what}: the brand link`);
        // A dashboard, its panels and the panel editor.
        await p.goto(server.url + `d/pfx-one?${t.range}`);
        await p.idle();
        await waitPanelsReady(p, IDS);
        await underPrefix(t, p, server, `${what} dashboard`);
        await panelMenuItem(p, 1, "edit");
        await view(p, "panel-edit");
        await p.idle();
        await underPrefix(t, p, server, `${what} panel editor`);
        // The alerts page.
        await p.goto(server.url + "alerts");
        await p.waitSel(p.tid("alerts-page"));
        await p.idle();
        await underPrefix(t, p, server, `${what} alerts page`);
        requestsUnderPrefix(t, p, server, what);
      }
      // A create under /grafana/: the Location is relative to the target (6.4), and the list under /hune/ shows the dashboard.
      const r = await api(grafana).create(null, prefixDoc("pfx-made", "Made under grafana", "pfx-one"));
      t.eq([r.status, r.headers.get("location")], [201, "dashboards/pfx-made"], "the create under /grafana/");
      const item = new URL(r.headers.get("location"), grafana.url + "api/dashboards");
      t.eq(item.pathname, "/grafana/api/dashboards/pfx-made", "the Location resolves under the prefix");
      t.eq((await fetch(item)).status, 200, "the item of the Location");
      const p = await t.open(hune.url);
      await p.waitSel(p.tid("app-header"));
      await p.waitFor(`!!document.querySelector('a[href*="d/pfx-made"]')`, { what: "the new dashboard in the list under /hune/" });
      t.eq(await p.eval(`new URL(document.querySelector('a[href*="d/pfx-made"]').href).pathname.startsWith("/hune/d/pfx-made")`), true, "its link is under /hune/");
      requestsUnderPrefix(t, p, hune, "/hune/ after the create");
      // Hune never answers a redirect or sets a cookie (6.2), and the proxy saw only paths with a prefix.
      const direct = await fetch(hune.direct.origin + "/hune/api/session");
      t.eq([direct.status, direct.headers.get("content-type")], [404, "text/html; charset=utf-8"], "a prefix that the proxy did not remove");
      t.eq(t.env.prefix.proxy.outside, [], "the proxy got a path with no prefix");
    },
  },

  {
    id: "B573",
    name: "the history of the page stays under the prefix: views, links, the selector, Back, Forward and reloads",
    server: "prefix",
    timeout: 300000,
    async run(t) {
      const hune = t.servers.prefix;
      const grafana = t.servers.grafana;
      await ensure(t, hune, prefixDoc("pfx-one", "Prefix one", "pfx-two"));
      await ensure(t, hune, prefixDoc("pfx-two", "Prefix two", "pfx-one"));
      const p = await t.page({ width: 1400, height: 900 });
      const visited = [];
      const step = async (what) => {
        await p.idle();
        const w = await underPrefix(t, p, hune, what);
        visited.push(w.href);
        return w;
      };
      // The dashboard with its slug, opened directly.
      await p.goto(hune.url + `d/pfx-one/prefix-one?${t.range}`);
      await p.idle();
      await waitPanelsReady(p, IDS);
      await step("dashboard");
      // The panel view, the panel editor, the history and the settings.
      await panelMenuItem(p, 2, "view");
      await view(p, "panel-view");
      await step("panel view");
      await back(p);
      await view(p, "view");
      await panelMenuItem(p, 1, "edit");
      await view(p, "panel-edit");
      await step("panel editor");
      await back(p);
      await view(p, "view");
      await moreItem(p, "history-button");
      await view(p, "history");
      await step("history");
      await back(p);
      await view(p, "view");
      await p.click(p.tid("edit-toggle"));
      await p.waitSel(p.tid("edit-bar"));
      await moreItem(p, "dash-settings");
      await view(p, "settings");
      await step("settings");
      await back(p);
      await back(p);
      await view(p, "view");
      // The list by the brand link, a second dashboard by the selector, and the alerts page by its row of the selector.
      await p.click(".brand");
      await view(p, "list");
      await step("list");
      await back(p);
      await view(p, "view");
      await p.click(p.tid("header-switcher"));
      await p.waitSel(p.tid("switcher-item-pfx-two"));
      await p.click(p.tid("switcher-item-pfx-two"));
      await p.waitFor(`location.pathname.startsWith("/hune/d/pfx-two")`, { what: "the second dashboard" });
      await waitPanelsReady(p, IDS);
      await step("second dashboard");
      await p.click(p.tid("header-switcher"));
      await p.waitSel(p.tid("switcher-alerts"));
      await p.click(p.tid("switcher-alerts"));
      await p.waitSel(p.tid("alerts-page"));
      const alerts = await step("alerts page");
      t.eq(alerts.path, "/hune/alerts", "the alerts page");
      // Back and Forward over the entries of the page: the first dashboard, the second one and the alerts page. Each address stays
      // under /hune/, and the base never moves.
      for (let i = 0; i < 2; i++) {
        await back(p);
        await step(`Back ${i + 1}`);
      }
      t.eq(await p.eval("location.pathname"), "/hune/d/pfx-one/prefix-one", "Back ends on the first dashboard");
      for (let i = 0; i < 2; i++) {
        await forward(p);
        await step(`Forward ${i + 1}`);
      }
      t.eq(await p.eval("location.pathname"), "/hune/alerts", "Forward ends on the alerts page");
      // A reload of each address gives the same page under /hune/ (6.25: the base of the depth of the address).
      const reloads = [...new Set(visited)].slice(0, 8);
      for (const href of reloads) {
        await p.goto(href);
        await p.idle();
        await p.reload();
        await p.idle();
        t.eq(await p.eval("location.href"), href, "the address after a reload");
        await underPrefix(t, p, hune, `reload of ${new URL(href).pathname}`);
      }
      requestsUnderPrefix(t, p, hune, "B573 /hune/");
      // The dashboard link `./d/<uid>` opens the dashboard under the prefix of the page, with no reload.
      for (const server of [hune, grafana]) {
        const q = await t.open(server.url + `d/pfx-one?${t.range}`);
        await q.waitSel(q.tid("dash-link-0"));
        t.eq(new URL(await q.eval(`document.querySelector('[data-testid="dash-link-0"]').href`)).pathname, `${server.prefix}d/pfx-two`, `${server.prefix}: the link ./d/pfx-two`);
        await q.eval("window.__same = 1");
        await q.click(q.tid("dash-link-0"));
        await q.waitFor(`location.pathname.startsWith(${JSON.stringify(server.prefix + "d/pfx-two")})`, { what: "the link" });
        await q.idle();
        t.eq(await q.eval("window.__same"), 1, `${server.prefix}: the link changes the view with no reload`);
        await underPrefix(t, q, server, `${server.prefix} after the link`);
        requestsUnderPrefix(t, q, server, `${server.prefix} link`);
      }
      // The page "This address does not exist." at depth 3, with its style sheet and its icons; "Go to the list" opens /hune/.
      const nf = await t.page();
      const missing = hune.url + "d/pfx-one/prefix-one/x";
      t.allow(nf, /Failed to load resource: the server responded with a status of 404/);
      await nf.goto(missing);
      await nf.waitSel(nf.tid("not-found"));
      await nf.idle();
      t.assert(/This address does not exist\./.test(await nf.text(nf.tid("not-found"))), "the text of the page");
      t.eq(await nf.eval(`document.querySelector("base").getAttribute("href")`), hune.url, "the pinned base of the 404 page");
      const sheet = nf.requests.find((r) => /\/static\/[0-9a-f]{16}\/css\/page\.css$/.test(r.url));
      t.assert(sheet && sheet.status === 200 && sheet.url.startsWith(hune.url + "static/"), "the style sheet of the 404 page");
      const icons = nf.requests.find((r) => r.url.endsWith("/icons.svg"));
      t.assert(icons && icons.status === 200 && icons.url.startsWith(hune.url + "static/"), "the icons of the 404 page");
      t.assert(await nf.eval(`getComputedStyle(document.body).fontFamily.includes("Inter")`), "the style sheet applies");
      await nf.click(`${nf.tid("not-found")} a`);
      await nf.waitFor(`location.pathname === "/hune/"`, { what: "Go to the list" });
      await view(nf, "list");
      await underPrefix(t, nf, hune, "the list after the 404 page");
      requestsUnderPrefix(t, nf, hune, "the 404 page", [missing]);
      await sleep(10);
    },
  },

  {
    id: "B786",
    name: "the alerts page, its views and its links work under /hune/ and /grafana/ through the proxy",
    server: "prefix",
    timeout: 240000,
    async run(t) {
      // "New alert" needs a folder with `alert.write` (30a.2 rule 4).
      const a = api(t.servers.prefix);
      if ((await a.call("GET", "api/folders")).json.items.every((f) => f.id !== "prefix-desk")) {
        const f = await a.createFolder("prefix-desk", "Prefix desk");
        t.assert(f.status === 201, `folder: ${f.status} ${f.text.slice(0, 200)}`);
      }
      for (const server of [t.servers.prefix, t.servers.grafana]) {
        const what = server.prefix;
        const p = await t.page({ width: 1400, height: 900 });
        await p.goto(server.url + "alerts");
        await p.waitSel(p.tid("alerts-page"));
        await p.idle();
        await underPrefix(t, p, server, `${what} alerts`);
        // The builder of a new alert: the button "New alert" is a relative link (30a.2).
        t.eq(new URL(await p.eval(`document.querySelector('[data-testid="alerts-new"]').href`)).pathname, `${server.prefix}alerts`, `${what}: the link New alert`);
        await p.click(p.tid("alerts-new"));
        await p.waitSel(p.tid("alert-workspace"));
        await p.idle();
        t.eq(await p.eval("location.pathname + location.hash"), `${server.prefix}alerts#new`, `${what}: the builder`);
        await underPrefix(t, p, server, `${what} builder`);
        // Settings > Channels, then Back and Forward.
        await p.goto(server.url + "alerts#channels");
        await p.idle();
        await underPrefix(t, p, server, `${what} channels`);
        await p.goto(server.url + "alerts");
        await p.waitSel(p.tid("alerts-page"));
        await p.click(p.tid("alerts-new"));
        await p.waitSel(p.tid("alert-workspace"));
        await back(p);
        await p.waitSel(p.tid("alerts-page"));
        await underPrefix(t, p, server, `${what} Back`);
        await forward(p);
        await p.waitSel(p.tid("alert-workspace"));
        await underPrefix(t, p, server, `${what} Forward`);
        // The reload of the builder, and the way back to the list of dashboards by the brand.
        await p.reload();
        await p.waitSel(p.tid("alert-workspace"));
        await p.idle();
        await underPrefix(t, p, server, `${what} reload of the builder`);
        await p.click(".brand");
        await p.waitFor(`location.pathname === ${JSON.stringify(server.prefix)}`, { what: "the brand" });
        await p.idle();
        await underPrefix(t, p, server, `${what} list`);
        requestsUnderPrefix(t, p, server, what);
      }
    },
  },
];
