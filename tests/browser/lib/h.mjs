// SPDX-License-Identifier: MIT OR Apache-2.0
// Small helpers shared by the cases.

/** `{ "1": "ready", ... }` from the `data-state` of each panel frame. */
export async function panelStates(page) {
  return page.eval(`(() => {
    const out = {};
    for (const e of document.querySelectorAll('[data-testid^="panel-"][data-state]')) {
      const m = /^panel-(\\d+)$/.exec(e.dataset.testid);
      if (m) out[m[1]] = e.dataset.state;
    }
    return out;
  })()`);
}

export async function waitPanelsReady(page, ids, state = "ready", root = "") {
  await page.waitFor(
    `(() => ${JSON.stringify(ids)}.every((id) => { const e = document.querySelector(${JSON.stringify(root)} + ' [data-testid="panel-' + id + '"]'); return e && e.dataset.state === ${JSON.stringify(state)}; }))()`,
    { what: `panels ${ids} ${state}` },
  );
  await page.idle();
}

/** Open "View data" of a panel and return `{ headers, rows }` as texts. */
export async function viewData(page, id) {
  await page.click(page.tid(`panel-${id}-menu`));
  await page.click(page.tid(`panel-${id}-view-data`));
  await page.waitSel(page.tid(`view-data-${id}`));
  const data = await page.eval(`(() => {
    const d = document.querySelector('[data-testid="view-data-${id}"]');
    const headers = [...d.querySelectorAll("thead th")].map((e) => e.textContent);
    const rows = [...d.querySelectorAll("tbody tr")].map((r) => [...r.children].map((c) => c.textContent));
    return { headers, rows };
  })()`);
  await page.press("Escape");
  await page.waitGone(page.tid(`view-data-${id}`)).catch(() => {});
  return data;
}

/** Query requests (POST .../panels/<id>/query) seen by a page. */
export function panelQueries(page) {
  return page.requests.filter((r) => r.method === "POST" && /\/panels\/\d+\/query$/.test(r.url));
}

export function optionQueries(page) {
  return page.requests.filter((r) => r.method === "POST" && /\/variables\/[^/]+\/options$/.test(r.url));
}

export const panelIdOf = (r) => Number(/\/panels\/(\d+)\/query$/.exec(r.url)[1]);

/**
 * Opens the popup of the control of a variable with the key Enter on its button. A variable with several values shows chips: under the centre of
 * its control there can be the text or the cross of a chip, so a click at the centre can open the selector or remove a value (9.10). The key
 * opens the selector for every control. The clicks on chips have their own cases.
 */
export async function openVariable(page, name) {
  await page.eval(`document.querySelector('${page.tid(`variable-${name}-button`)}').focus()`);
  await page.press("Enter");
}

export function sleep(ms) {
  return new Promise((r) => setTimeout(r, ms));
}

/** Read a history directory of a volume: the sorted list of file names. */
export async function historyFiles(server, uid) {
  const { readdirSync } = await import("node:fs");
  const { join } = await import("node:path");
  try {
    return readdirSync(join(server.volume, ".history", uid)).sort();
  } catch {
    return [];
  }
}

/** Scroll each panel into view and wait until it is in the state (a panel far from the viewport does not load). */
export async function reveal(page, ids, state = "ready") {
  for (const id of ids) {
    await page.eval(`document.querySelector('[data-testid="panel-${id}"]').scrollIntoView({block: "center"})`);
    await page.waitFor(`(document.querySelector('[data-testid="panel-${id}"]') || {dataset: {}}).dataset.state === ${JSON.stringify(state)}`, { what: `panel ${id} ${state}` });
  }
  await page.idle();
}

/** The texts drawn on the chart canvas of a panel, in draw order (needs `page.recordCanvasText()`): `{ x: [..], y: [..] }`. */
export async function axisTexts(page, id) {
  const all = await page.eval(`(() => {
    const c = document.querySelector('[data-testid="panel-${id}"] canvas.chartCore__canvas');
    return c ? window.__canvasTexts(c) : null;
  })()`);
  if (!all) return null;
  return { y: all.filter((t) => t.align === "right").map((t) => t.text), x: all.filter((t) => t.align === "center" && t.baseline === "top").map((t) => t.text), all };
}

/** The number of opaque pixels of the chart canvas of a panel that have this colour (each channel within `tol`). */
export async function colourPixels(page, id, [r, g, b], tol = 12) {
  return page.eval(`(() => {
    const c = document.querySelector('[data-testid="panel-${id}"] canvas.chartCore__canvas');
    const d = c.getContext("2d").getImageData(0, 0, c.width, c.height).data;
    let n = 0;
    for (let i = 0; i < d.length; i += 4) {
      if (d[i + 3] > 200 && Math.abs(d[i] - ${r}) <= ${tol} && Math.abs(d[i + 1] - ${g}) <= ${tol} && Math.abs(d[i + 2] - ${b}) <= ${tol}) n++;
    }
    return n;
  })()`);
}

/** The tooltip of a chart after a hover at the fraction `fx` of the plot: `{ head, rows: [{label, value}] }`, or null when it is hidden. */
export async function tooltipAt(page, id, fx = 0.5) {
  await page.hover(`[data-testid="panel-${id}"] .chartCore__overlay`, fx, 0.5);
  await page.waitFor(`(() => { const t = document.querySelector('[data-testid="panel-${id}"] .chartCore__tooltip'); return t && !t.hidden; })()`, { what: "tooltip", timeout: 3000 }).catch(() => {});
  return page.eval(`(() => {
    const t = document.querySelector('[data-testid="panel-${id}"] .chartCore__tooltip');
    if (!t || t.hidden) return null;
    return { head: t.querySelector("strong") ? t.querySelector("strong").textContent : "", rows: [...t.querySelectorAll(".chartCore__tipRow")].map((r) => ({ label: r.querySelector("em").textContent, value: r.querySelector("b").textContent })) };
  })()`);
}

/** The data of the threshold hook (`data-thresholds` of the plot element, 9.29) of a panel, or null. */
export async function thresholdSnapshot(page, id) {
  const text = await page.eval(`(() => { const e = document.querySelector('[data-testid="panel-${id}"] .panel__plot'); return e ? e.getAttribute("data-thresholds") : null; })()`);
  return text ? JSON.parse(text) : null;
}

/**
 * Break a file of the volume that the server reads (B01, B241): the file gets text that is not JSON. The server keeps the last valid state and the
 * API gives `stale` for the dashboard. Gives an async function that puts the file back and waits until `stale` is gone.
 */
export async function breakFile(t, uid, { file = "transit/stale-one.json", server = t.server } = {}) {
  const { readFileSync, writeFileSync } = await import("node:fs");
  const { api } = await import("./env.mjs");
  const list = server === t.server ? t.api : api(server);
  const path = `${server.volume}/${file}`;
  const saved = readFileSync(path, "utf8");
  const staleOf = async () => ((await list.list()).json.items.find((i) => i.uid === uid) || {}).stale;
  const wait = async (want) => {
    for (let i = 0; i < 60; i++) {
      if ((await staleOf()) === want) return;
      await sleep(250);
    }
    throw new Error(`the API did not give stale=${want} for ${uid}`);
  };
  writeFileSync(path, "{ \"broken\": ");
  await wait("file_invalid");
  return async () => {
    writeFileSync(path, saved);
    await wait(undefined);
  };
}

/**
 * The marks of a read-only instance that the page must NOT have (the decision of 0.10.0: the page has no badge, no lock and no word "Read-only"; an action
 * that the instance cannot do is not drawn). Gives the list of the faults found in the page: empty when the page is right. The check covers the element
 * `.ro-badge`, the old locks of a dashboard and of a card, the lock of an alert card, and each text node that says "Read-only" (the aria-label
 * "Alert JSON, read-only" of the JSON area is not a text node).
 */
export async function readOnlyMarks(page) {
  return page.eval(`(() => {
    const found = [];
    const css = '.ro-badge, [data-testid="read-only-lock"], [data-testid^="card-lock-"], .card__mark--lock, .amark[aria-label^="Read-only"], [data-tooltip^="Read-only"]';
    for (const e of document.querySelectorAll(css)) found.push("element " + (e.dataset.testid || e.className));
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    for (let n = walker.nextNode(); n; n = walker.nextNode()) {
      const text = n.textContent.trim();
      if (/^Read-only\\b/i.test(text) || /read-only (instance|file)/i.test(text)) found.push("text " + text.slice(0, 60));
    }
    return found;
  })()`);
}

/** The text that the page shows for a refusal of a write on a read-only instance (the UI text of 0.10.0). */
export const READ_ONLY_ERROR = "This instance is read-only. It cannot be changed.";
