// SPDX-License-Identifier: MIT OR Apache-2.0
// The server `prefix` of B26, B573 and B786 (12.6a): one Hune behind the strip proxy, under `/hune/` and `/grafana/` at
// the same time. Hune has no key for a prefix (6.1). The alert module is on, so its store is PostgreSQL:
// a database of the shared PostgreSQL 18 of lib/store_pg.mjs. The seed volume is the seed of the store (`seed_path`). The data is synthetic.
import { startServer } from "./env.mjs";
import { pgConnectionLines } from "./store_pg.mjs";
import { startStripProxy } from "./strip_proxy.mjs";

/** The prefixes of the proxy. */
export const PREFIXES = ["/hune/", "/grafana/"];

/** The block `storage`: the writable PostgreSQL store in the database `database` of the shared container. The seed volume is its `seed_path`: the store
 *  holds the dashboards of the volume. */
export function storageBlock(pg, database) {
  const c = pgConnectionLines(pg, database);
  return (volume) =>
    [
      "storage {",
      "  read_only = false",
      "",
      "  postgres {",
      ...c.lines,
      "    history_keep        = 100",
      `    seed_path           = ${JSON.stringify(volume)}`,
      "",
      ...c.owner,
      "  }",
      "}",
    ].join("\n");
}

/** The block `alerting`: the module on, with the values of the reference. `alerting.public_url` is the one absolute URL (6.1, 29.4). */
function alertingBlock(publicUrl) {
  return [
    "alerting {",
    "  enabled                    = true",
    '  min_interval               = "30s"',
    '  max_evaluation_time        = "30s"',
    "  max_concurrent_evaluations = 8",
    "  max_series                 = 1000",
    "  max_cells                  = 1000000",
    '  max_silence                = "168h"',
    '  quick_silence              = "1h"',
    '  value_retention            = "720h"',
    '  incident_retention         = "2160h"',
    '  transition_retention       = "720h"',
    '  repeat_interval            = "4h"',
    '  group_window               = "30s"',
    "  max_series_listed          = 20",
    `  public_url                 = ${JSON.stringify(publicUrl)}`,
    "}",
  ].join("\n");
}

/**
 * A view of a server under one prefix of the proxy: the same server with the origin of the proxy. `url` is the root of Hune
 * under the prefix, and `direct` is the server itself.
 */
export function behind(server, proxy, prefix) {
  return Object.create(server, {
    origin: { value: proxy.origin },
    url: { value: proxy.origin + prefix },
    prefix: { value: prefix },
    proxy: { value: proxy },
    direct: { value: server },
  });
}

/**
 * Start the server `prefix`: PostgreSQL, Hune and the proxy. The result has the views `hune` and `grafana`, and `stop()`.
 * The proxy listens before Hune starts, so `alerting.public_url` names its origin.
 */
export async function startPrefixServer(ch, pg, opts = {}) {
  const database = pg.createDatabase("hune_prefix");
  let server = null;
  let proxy = null;
  try {
    // The port of the proxy is known before the start of Hune: the proxy starts first with a placeholder target.
    const target = { origin: null };
    proxy = await startStripProxy(() => target.origin, PREFIXES);
    server = await startServer("prefix", ch, { ...opts, storageBlock: storageBlock(pg, database), alertingBlock: alertingBlock(proxy.origin + "/hune") });
    target.origin = server.origin;
  } catch (e) {
    if (server) server.killNow();
    if (proxy) await proxy.close();
    throw e;
  }
  return {
    server,
    proxy,
    pg,
    hune: behind(server, proxy, "/hune/"),
    grafana: behind(server, proxy, "/grafana/"),
    killNow() {
      server.killNow();
    },
    async stop() {
      const r = await server.stop();
      await proxy.close();
      return r;
    },
  };
}
