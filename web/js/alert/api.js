// The routes of the alert module (section 30). One function for each route, on the request of api.js (6.2 to 6.8). All paths are relative:
// the browser resolves them against <base href>. editor/api_editor.js does not change (2a). The reads of values, runs and folder values go
// through one queue: at most 4 in flight, and one more try after `503 server_busy` with its `Retry-After` (30a.20).

import { query, request, enc } from "../api.js";

const WRITE_TIMEOUT_MS = 30000;
const quoted = (etag) => `"${etag}"`;

/** A new save_id for `Idempotency-Key` (6.6). The function of the editor makes it; its module loads with import() (30a.1 rule 4). */
export async function newSaveId() {
  const { makeSaveId } = await import("../editor/draft.js");
  return makeSaveId((bytes) => crypto.getRandomValues(bytes));
}

// A write of 30.2: `If-Match` with double quotes and `Idempotency-Key` when the route needs them.
const write = (method, path, { body, etag = null, saveId = null, signal } = {}) =>
  request(method, path, {
    body,
    signal,
    timeoutMs: WRITE_TIMEOUT_MS,
    headers: { ...(etag ? { "If-Match": quoted(etag) } : {}), ...(saveId ? { "Idempotency-Key": saveId } : {}) },
  });

// --- the queue of the chart reads (30.14, 30a.20) ------------------------------------------------------------------------------------------

/** The most reads of values, runs or folder values in flight (30a.20). */
export const MAX_CHART_READS = 4;
let inFlight = 0;
const waiting = [];

function nextRead() {
  while (inFlight < MAX_CHART_READS && waiting.length) {
    const job = waiting.shift();
    if (job.signal && job.signal.aborted) {
      job.reject(new DOMException("aborted", "AbortError"));
      continue;
    }
    inFlight += 1;
    job.run().then(job.resolve, job.reject).finally(() => {
      inFlight -= 1;
      nextRead();
    });
  }
}

const sleep = (ms, signal) => new Promise((resolve, reject) => {
  const timer = setTimeout(resolve, ms);
  if (signal) signal.addEventListener("abort", () => {
    clearTimeout(timer);
    reject(new DOMException("aborted", "AbortError"));
  }, { once: true });
});

/** The wait of a `503 server_busy`: its `Retry-After` in seconds (6.8), 1 s when the answer has none. */
function retryAfterMs(error) {
  const s = Number(error && error.extra && error.extra.retry_after);
  return Number.isFinite(s) && s > 0 ? Math.min(30, s) * 1000 : 1000;
}

function chartRead(path, signal) {
  const once = () => request("GET", path, { signal });
  const run = async () => {
    try {
      return await once();
    } catch (error) {
      if (!error || error.code !== "server_busy") throw error;
      await sleep(retryAfterMs(error), signal);
      return once();
    }
  };
  return new Promise((resolve, reject) => {
    waiting.push({ run, resolve, reject, signal });
    nextRead();
  });
}

// --- alerts (30.4 to 30.12) -------------------------------------------------------------------------------------------------------------

/** One page of `GET /api/alerts` (30.4). */
export const alertsPage = (params, signal) => request("GET", `api/alerts${query(params)}`, { signal });

/**
 * All the pages of `GET /api/alerts` (`limit=500`, then each `next`), as 9.7 reads the dashboards (30a.6). The result has the members `alerting`
 * and `folders` of the first page and the items of all pages.
 */
export async function allAlerts(signal) {
  const first = await alertsPage({ limit: 500 }, signal);
  const items = [...(first.items || [])];
  let next = first.next;
  while (next) {
    const page = await alertsPage({ limit: 500, after: next }, signal);
    items.push(...(page.items || []));
    next = page.next;
  }
  return { alerting: first.alerting || null, folders: first.folders || [], items };
}

/** `GET /api/alerts/{uid}` (30.6): the document, its metadata and its state, with `ETag`. */
export const alert = (uid, signal) => request("GET", `api/alerts/${enc(uid)}`, { signal });

/** `POST /api/alerts` (30.5). */
export const createAlert = (body, saveId, signal) => write("POST", "api/alerts", { body, saveId, signal });

/** `PUT /api/alerts/{uid}` (30.7). */
export const saveAlert = (uid, body, etag, saveId, signal) => write("PUT", `api/alerts/${enc(uid)}`, { body, etag, saveId, signal });

/** `DELETE /api/alerts/{uid}` (30.7). */
export const deleteAlert = (uid, etag, saveId, signal) => write("DELETE", `api/alerts/${enc(uid)}`, { etag, saveId, signal });

/** `POST /api/alerts/{uid}/restore` (30.7): `{ version, message }`. */
export const restoreAlert = (uid, body, etag, saveId, signal) => write("POST", `api/alerts/${enc(uid)}/restore`, { body, etag, saveId, signal });

/** `POST /api/alerts/{uid}/move` (30.7): `{ folder, message }`. */
export const moveAlert = (uid, body, etag, saveId, signal) => write("POST", `api/alerts/${enc(uid)}/move`, { body, etag, saveId, signal });

/** `POST /api/alerts/{uid}/control` (30.9): `{ enabled, message }`. */
export const controlAlert = (uid, body, etag, saveId, signal) => write("POST", `api/alerts/${enc(uid)}/control`, { body, etag, saveId, signal });

/** `GET /api/alerts/{uid}/history` (30.8), a page of `limit` versions. */
export const alertVersions = (uid, params, signal) => request("GET", `api/alerts/${enc(uid)}/history${query(params || {})}`, { signal });

/** `GET /api/alerts/{uid}/history/{n}` (30.8): one version with its document. */
export const alertVersion = (uid, n, signal) => request("GET", `api/alerts/${enc(uid)}/history/${enc(n)}`, { signal });

/** `POST /api/alerts/validate` (30.11): `{ uid or folder, document }`. */
export const validateAlert = (body, signal) => request("POST", "api/alerts/validate", { body, signal });

/** `POST /api/alerts/dry-run` (30.12): `{ uid or folder, document }`. */
export const dryRunAlert = (body, signal) => request("POST", "api/alerts/dry-run", { body, signal, timeoutMs: 0 });

/** `POST /api/alerts/run-query` (30.12a): `{ uid or folder, query }`. The answer is `200` also when the source refuses the query. */
export const runQuery = (body, signal) => request("POST", "api/alerts/run-query", { body, signal, timeoutMs: 0 });

// --- values and runs (30.14) ----------------------------------------------------------------------------------------------------------------

/** `GET /api/alerts/{uid}/values` (30.14), through the queue of the chart reads. */
export const alertValues = (uid, { from_ms, to_ms, max_points, max_series }, signal) =>
  chartRead(`api/alerts/${enc(uid)}/values${query({ from_ms, to_ms, max_points, max_series })}`, signal);

/** `GET /api/alerts/{uid}/runs` (30.14), through the queue of the chart reads. */
export const alertRuns = (uid, { from_ms, to_ms, max_points }, signal) => chartRead(`api/alerts/${enc(uid)}/runs${query({ from_ms, to_ms, max_points })}`, signal);

/** `GET /api/alert-values` (30.14): the merged chart of one group card, through the queue of the chart reads. */
export const folderValues = ({ folder, from_ms, to_ms, max_points }, signal) => chartRead(`api/alert-values${query({ folder, from_ms, to_ms, max_points })}`, signal);

// --- incidents and silences (30.15, 30.16) --------------------------------------------------------------------------------------------------

/** `GET /api/incidents` (30.15). */
export const incidents = (params, signal) => request("GET", `api/incidents${query(params)}`, { signal });

/** `GET /api/incidents/{id}` (30.15): one incident with its members, its transitions, its messages and its next step. */
export const incident = (id, signal) => request("GET", `api/incidents/${enc(id)}`, { signal });

/** `GET /api/silences` (30.16). */
export const silences = (params, signal) => request("GET", `api/silences${query(params)}`, { signal });

/** `POST /api/silences` (30.16): `{ uid or folder, series?, start_ms, end_ms, note }`. */
export const createSilence = (body, signal) => request("POST", "api/silences", { body, signal, timeoutMs: WRITE_TIMEOUT_MS });

/** `DELETE /api/silences/{id}` (30.16). */
export const cancelSilence = (id, signal) => request("DELETE", `api/silences/${enc(id)}`, { signal, timeoutMs: WRITE_TIMEOUT_MS });

// --- channels (30.17) -------------------------------------------------------------------------------------------------------------------------

/** `GET /api/channels` (30.17): the channels that the reader has `channel.notify` on, and the member `alerting`. */
export const channels = (signal) => request("GET", "api/channels", { signal });

/** `GET /api/channels/{name}/sends` (30.17): `limit` is necessary; `result` is `failed` or absent. */
export const channelSends = (name, { limit, result }, signal) => request("GET", `api/channels/${enc(name)}/sends${query({ limit, result })}`, { signal });

/**
 * `POST /api/channels/{name}/test` (30.17, 28.10). The body has one of the three forms of 28.10: `{}` for a fixed channel, `{ to }` for the test
 * of a bot page, and `{ to, alert }` or `{ alert }` for the test of the editor. The answer is `{ channel, type, form, sent, at, elapsed_ms }`.
 */
export const testChannel = (name, body = {}, signal) => request("POST", `api/channels/${enc(name)}/test`, { body, signal, timeoutMs: WRITE_TIMEOUT_MS });

/**
 * `GET /api/channels/{name}/targets` (30.17): the places where a bot can send. A Discord answer has `guilds` (each with `channels`, `categories`
 * and `hidden`) and a Telegram answer has `chats`. Both have `kind`, `bot` and `empty`. The route needs `alert.channel.write`. Two reads of one
 * channel need `DISCOVERY_MIN_SPACING` between them, so a page reads it one time and reads again only when the person asks.
 */
export const channelTargets = (name, signal) => request("GET", `api/channels/${enc(name)}/targets`, { signal });

/** `GET /api/channels/{name}/targets/find?q=<text>` (30.17): one Telegram chat by `@name` or id. The answer is `{ kind, chat }`. */
export const findChat = (name, q, signal) => request("GET", `api/channels/${enc(name)}/targets/find${query({ q })}`, { signal });

// --- folders and sources (10.7, 6.22) -------------------------------------------------------------------------------------------------------

/** `PUT api/folders/{id}`: the rename of a group (30a.6, 10.7). The editor keeps its own route, which a page module cannot import (9.30). */
export const renameGroup = (id, title, signal) => request("PUT", `api/folders/${enc(id)}`, { body: { title }, signal, timeoutMs: WRITE_TIMEOUT_MS });

/** `POST /api/folders` (22.17, 6.11): makes a folder. The body is `{ id, title }`. The answer is `201` with `{ id, title }`. */
export const makeFolder = (body, signal) => request("POST", "api/folders", { body, signal, timeoutMs: WRITE_TIMEOUT_MS });

/** `GET api/sources` (6.22): the sources with `source.query`, for the query cards and the Dry run of the builder (30a.14 rule 1). */
export const querySources = (signal) => request("GET", "api/sources", { signal });
