// SPDX-License-Identifier: MIT OR Apache-2.0
// Screenshots of the alert pages on the harness (server.mjs), for a person to look at: OUT=<dir> node tests/alert_harness/shots.mjs
// "<address>|<width>|<theme>|<name>[|<scenario>[|<script>]]" ... The address is relative to the root (for example "alerts#alert=disk-free").
// The theme is dark or light. A name with "full" takes the whole height of the content. The script runs in the page before the shot.
// The tool prints the console problems of each page. A test tool: it is not shipped.
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Browser, sleep } from "../browser/lib/cdp.mjs";
import { startHarness } from "./server.mjs";

const OUT = process.env.OUT || tmpdir();
const specs = process.argv.slice(2);
const { server, port } = await startHarness(0);
const base = `http://127.0.0.1:${port}/`;
const b = await Browser.launch({ profileDir: mkdtempSync(join(process.env.PROFILE_ROOT || tmpdir(), "alert-shots-")), width: 1920, height: 1080 });
try {
  for (const spec of specs) {
    const [address, w, theme, name, scenario = "normal", script = ""] = spec.split("|");
    await fetch(`${base}__scenario?name=${scenario}`);
    const ctx = await b.newContext();
    let height = 1080;
    let page = await ctx.newPage({ width: Number(w), height });
    await page.emulateColorScheme(theme);
    await page.goto(base + address);
    await sleep(1500);
    if (script) {
      await page.eval(script);
      await sleep(1000);
    }
    if (/full/.test(name)) {
      height = Math.min(9000, Number(await page.eval(`Math.max(document.getElementById("app-main").scrollHeight + 80, 1080)`)));
      await page.close();
      page = await ctx.newPage({ width: Number(w), height });
      await page.emulateColorScheme(theme);
      await page.goto(base + address);
      await sleep(1800);
      if (script) {
        await page.eval(script);
        await sleep(1000);
      }
    }
    await page.screenshot(join(OUT, `${name}.png`));
    const scroll = await page.eval(`document.documentElement.scrollWidth - document.documentElement.clientWidth`);
    console.log(name, scroll > 0 ? `HORIZONTAL SCROLL ${scroll}px` : "", page.problems.filter((p) => !/favicon/.test(p)).join(" | "));
    await page.close();
    await ctx.dispose();
  }
} finally {
  await b.close();
  server.close();
}
