// SPDX-License-Identifier: MIT OR Apache-2.0
// The proxy of B26, B573 and B786 (12.6a): it publishes one Hune under several path prefixes at the same time, as the
// nginx example of 12.6a does. For each prefix of the list, it removes the prefix and sends the rest of the request to
// Hune: the method, the headers (Host unchanged), the body. It sends the answer back as it is. The address with the
// prefix and no final "/" gets a 301 to the address with it, as nginx does. Another path gets 404 and goes to the log
// `outside`. A test tool with no dependency: it is not shipped.
import { createServer, request, Agent } from "node:http";

// The headers of one connection (RFC 9110, 7.6.1): the proxy does not pass them.
const HOP = new Set(["connection", "keep-alive", "proxy-connection", "transfer-encoding", "upgrade", "te", "trailer"]);

function endToEnd(headers) {
  const out = {};
  for (const [name, value] of Object.entries(headers)) if (!HOP.has(name.toLowerCase())) out[name] = value;
  return out;
}

/**
 * Start the proxy on 127.0.0.1 with a free port. `target` is the origin of Hune, for example `http://127.0.0.1:8080`, or a
 * function that gives it at each request (the caller can then start Hune after the proxy).
 * `prefixes` is a list of prefixes that start and end with "/", for example ["/hune/", "/grafana/"].
 * The result has `origin`, the logs `seen` (each path that the proxy got) and `outside` (each path with no prefix), and `close()`.
 */
export async function startStripProxy(target, prefixes) {
  for (const p of prefixes) if (!/^\/([A-Za-z0-9._~-]+\/)+$/.test(p)) throw new Error(`startStripProxy: bad prefix ${JSON.stringify(p)}`);
  const targetOf = typeof target === "function" ? target : () => target;
  const agent = new Agent({ keepAlive: true, maxSockets: 64 });
  const seen = [];
  const outside = [];
  const server = createServer((req, res) => {
    const path = req.url || "";
    seen.push(`${req.method} ${path}`);
    const q = path.indexOf("?");
    const bare = q < 0 ? path : path.slice(0, q);
    const query = q < 0 ? "" : path.slice(q);
    const prefix = prefixes.find((p) => bare.startsWith(p));
    if (!prefix) {
      const exact = prefixes.find((p) => bare === p.slice(0, -1));
      if (exact) {
        res.writeHead(301, { Location: exact + query, "Content-Length": "0" });
        res.end();
        return;
      }
      outside.push(`${req.method} ${path}`);
      res.writeHead(404, { "Content-Type": "text/plain", "Content-Length": "10" });
      res.end("not found\n");
      return;
    }
    const origin = targetOf();
    if (!origin) {
      res.writeHead(503, { "Content-Type": "text/plain", "Content-Length": "12" });
      res.end("no upstream\n");
      return;
    }
    const upstream = new URL(origin);
    const forward = request(
      { agent, host: upstream.hostname, port: upstream.port, method: req.method, path: "/" + path.slice(prefix.length), headers: endToEnd(req.headers) },
      (answer) => {
        res.writeHead(answer.statusCode, endToEnd(answer.headers));
        answer.pipe(res);
      },
    );
    forward.on("error", (e) => {
      if (!res.headersSent) res.writeHead(502, { "Content-Type": "text/plain" });
      res.end(`proxy error: ${e.message}\n`);
    });
    req.pipe(forward);
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  return {
    origin: `http://127.0.0.1:${server.address().port}`,
    prefixes,
    seen,
    outside,
    close() {
      agent.destroy();
      server.closeAllConnections();
      return new Promise((resolve) => server.close(() => resolve()));
    },
  };
}
