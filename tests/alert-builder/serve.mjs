// SPDX-License-Identifier: MIT OR Apache-2.0
// A static server for the harness of the tab Builder, on 127.0.0.1 only. `static/<build>/` maps to `web/`, as the shell of Hune does (9.3).
// Use: node tests/alert-builder/serve.mjs [port]. It prints the port. Not shipped.

import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { extname, join, normalize } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = normalize(join(fileURLToPath(new URL(".", import.meta.url)), "..", ".."));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".woff2": "font/woff2", ".json": "application/json" };

const server = createServer(async (req, res) => {
  const path = decodeURIComponent(new URL(req.url, "http://x").pathname);
  let file = path === "/" ? "tests/alert-builder/index.html" : path.slice(1);
  const m = /^static\/[^/]*\/(.*)$/.exec(file);
  if (m) file = `web/${m[1]}`;
  const full = normalize(join(ROOT, file));
  if (!full.startsWith(ROOT)) {
    res.writeHead(403).end();
    return;
  }
  try {
    const body = await readFile(full);
    res.writeHead(200, { "Content-Type": TYPES[extname(full)] || "application/octet-stream", "Cache-Control": "no-store" });
    res.end(body);
  } catch {
    res.writeHead(404).end();
  }
});
server.listen(Number(process.argv[2] || 0), "127.0.0.1", () => console.log(server.address().port));
