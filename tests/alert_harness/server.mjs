// SPDX-License-Identifier: MIT OR Apache-2.0
// The harness of the alert pages: a small HTTP server that serves the shell of web/shell.html, the files of web/ and the fake API of
// fake_api.mjs, so a person or a script can open the page `alerts` in a real browser before the server of section 30 exists. A test tool: it is not
// shipped. Run: node tests/alert_harness/server.mjs [port]. `GET /__scenario?name=<name>[&strict=1]` changes the scenario of the fake API (strict = 1: the fake keeps the minimum spacings of 26.2), and
// `GET /__log` gives the requests that the page sent.
import { createServer } from "node:http";
import { existsSync, readFileSync, statSync } from "node:fs";
import { dirname, extname, join, normalize } from "node:path";
import { fileURLToPath } from "node:url";
import { createFakeApi } from "./fake_api.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const WEB = join(HERE, "../../web");
const BUILD = "harness";
const TYPES = { ".html": "text/html; charset=utf-8", ".js": "text/javascript; charset=utf-8", ".css": "text/css; charset=utf-8", ".svg": "image/svg+xml", ".json": "application/json", ".woff2": "font/woff2", ".png": "image/png" };

export function startHarness(port = 0) {
  const api = createFakeApi();
  // The marker {{base}} becomes the relative path R of the depth of the request path (6.25): "./" for one "/", else "../" for each other "/".
  const baseOf = (path) => {
    const n = path.split("/").length - 1;
    return n <= 1 ? "./" : "../".repeat(n - 1);
  };
  const shell = (path) => readFileSync(join(WEB, "shell.html"), "utf8").replace("{{preload}}\n", "").replaceAll("{{base}}", baseOf(path)).replaceAll("{{build}}", BUILD)
    .replaceAll("{{version_text}}", "0.7.0-dev:harness").replaceAll("{{version_title}}", "Hune 0.7.0-dev (harness)");
  const server = createServer((req, res) => {
    const url = new URL(req.url, "http://localhost");
    const send = (status, type, body) => {
      res.writeHead(status, { "Content-Type": type, "Cache-Control": "no-store", "X-Hune-Build": BUILD });
      res.end(body);
    };
    if (url.pathname === "/__scenario") {
      api.setScenario(url.searchParams.get("name") || "normal");
      api.state.strictSpacing = url.searchParams.get("strict") === "1";
      return send(200, "application/json", "{}");
    }
    if (url.pathname === "/__log") return send(200, "application/json", JSON.stringify(api.state.log));
    if (url.pathname.startsWith(`/static/${BUILD}/`)) {
      const rel = normalize(url.pathname.slice(`/static/${BUILD}/`.length));
      if (rel.startsWith("..")) return send(404, "text/plain", "not found");
      const file = join(WEB, rel);
      if (!existsSync(file) || !statSync(file).isFile()) return send(404, "text/plain", "not found");
      return send(200, TYPES[extname(file)] || "application/octet-stream", readFileSync(file));
    }
    if (url.pathname.startsWith("/api/")) {
      let raw = "";
      req.on("data", (chunk) => { raw += chunk; });
      req.on("end", () => {
        let body = null;
        try { body = raw ? JSON.parse(raw) : null; } catch (error) { body = null; }
        const answer = api.handle(req.method, url.pathname, url.searchParams, body, req.headers);
        if (!answer) return send(404, "application/json", JSON.stringify({ error: { code: "not_found", message: "Not found." } }));
        res.writeHead(answer.status, { "Content-Type": "application/json", "X-Hune-Build": BUILD, ...(answer.status === 503 ? { "Retry-After": "1" } : {}), ...(answer.headers || {}), ...(answer.body && answer.body.etag ? { ETag: `"${answer.body.etag}"` } : {}) });
        res.end(JSON.stringify(answer.body));
      });
      return undefined;
    }
    return send(url.pathname === "/" || url.pathname === "/alerts" ? 200 : 404, "text/html; charset=utf-8", shell(url.pathname));
  });
  return new Promise((resolve) => server.listen(port, "127.0.0.1", () => resolve({ server, api, port: server.address().port })));
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const { port } = await startHarness(Number(process.argv[2] || 8765));
  console.log(`http://127.0.0.1:${port}/alerts`);
}
