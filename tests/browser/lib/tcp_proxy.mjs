// SPDX-License-Identifier: MIT OR Apache-2.0
// A TCP proxy for B776 (30a.19): Hune reaches PostgreSQL through it, and `cut()` closes each connection and refuses the next ones, as a network
// fault does. `restore()` lets the connections go again. A test tool with no dependency: it is not shipped.
import { connect, createServer } from "node:net";

/** Start the proxy on 127.0.0.1 with a free port, to `127.0.0.1:<targetPort>`. The result has `port`, `cut()`, `restore()` and `close()`. */
export async function startTcpProxy(targetPort) {
  const sockets = new Set();
  let refusing = false;
  const server = createServer((client) => {
    if (refusing) {
      client.destroy();
      return;
    }
    const upstream = connect(targetPort, "127.0.0.1");
    for (const s of [client, upstream]) {
      sockets.add(s);
      s.on("close", () => sockets.delete(s));
      s.on("error", () => {
        client.destroy();
        upstream.destroy();
      });
    }
    client.pipe(upstream);
    upstream.pipe(client);
  });
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  return {
    port: server.address().port,
    cut() {
      refusing = true;
      for (const s of sockets) s.destroy();
    },
    restore() {
      refusing = false;
    },
    close() {
      refusing = true;
      for (const s of sockets) s.destroy();
      return new Promise((resolve) => server.close(() => resolve()));
    },
  };
}
