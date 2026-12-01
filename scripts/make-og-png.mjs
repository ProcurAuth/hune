#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Make the social preview picture docs/assets/og.png from docs/assets/og.svg.
//
// Use:  node scripts/make-og-png.mjs            write docs/assets/og.png
//       node scripts/make-og-png.mjs --check    make the picture in target/og/ and compare it with docs/assets/og.png
//
// The script builds nothing and uses no network. It needs:
//   - Node 22. It has no npm dependency.
//   - Google Chrome at /usr/bin/google-chrome (set CHROME for another path), as the browser suite (16.10).
//   - Python 3 with Pillow, as scripts/demo-screenshots.mjs. The script uses it to make a PNG with a palette.
//
// What the script does:
//   1. It writes a page in the work folder target/og/. The page holds the SVG text and the font tools/font/InterVariable-source.woff2
//      with the family name of the SVG ("Inter"), so the picture does not depend on the fonts of the host.
//   2. Chrome shows the page at 1200 by 630 CSS pixels, with a device scale factor of 1, and waits for the font.
//   3. Chrome gives a PNG of the 1200 by 630 pixels. Pillow reduces it to 256 colours with a dither, so the file stays
//      under the limit of a picture of the site (250 KB, scripts/check-docs.py).
//   4. The script adds the text chunk `og-svg-sha256` with the SHA-256 of og.svg. scripts/check-docs.py compares it with
//      og.svg, so a change of og.svg without a new og.png stops the check.
// The size 1200 by 630 is the size of the tags og:image:width and og:image:height of scripts/build-site.py.
// The same Chrome and the same Pillow give the same bytes.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { crc32 } from "node:zlib";
import { Browser } from "../tests/browser/lib/cdp.mjs";

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const SVG = join(REPO, "docs/assets/og.svg");
const PNG = join(REPO, "docs/assets/og.png");
const FONT = join(REPO, "tools/font/InterVariable-source.woff2");
const WIDTH = 1200;
const HEIGHT = 630;
const KEY = "og-svg-sha256";

const args = process.argv.slice(2);
for (const a of args) if (a !== "--check") throw new Error(`unknown option ${a} (use --check or no option)`);
const check = args.includes("--check");

// Step 3: the palette of 256 colours with the dither of Floyd and Steinberg, and the best zlib level.
const QUANTIZE = `
import sys
from PIL import Image
src, dst = sys.argv[1], sys.argv[2]
im = Image.open(src).convert("RGB")
if im.size != (${WIDTH}, ${HEIGHT}):
    sys.exit(f"the screenshot is {im.size[0]} by {im.size[1]} pixels, not ${WIDTH} by ${HEIGHT}")
im.quantize(colors=256, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.FLOYDSTEINBERG).save(dst, optimize=True)
`;

/** The PNG `png` with a tEXt chunk `KEY` = `value` after the chunk IHDR. */
function withText(png, value) {
  const ihdrEnd = 8 + 4 + 4 + 13 + 4;
  if (png.toString("latin1", 12, 16) !== "IHDR") throw new Error("the PNG does not start with IHDR");
  const data = Buffer.from(`${KEY}\0${value}`, "latin1");
  const head = Buffer.alloc(8);
  head.writeUInt32BE(data.length, 0);
  head.write("tEXt", 4, "latin1");
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(Buffer.concat([head.subarray(4), data])) >>> 0, 0);
  return Buffer.concat([png.subarray(0, ihdrEnd), head, data, crc, png.subarray(ihdrEnd)]);
}

const svg = readFileSync(SVG, "utf8");
const sha = createHash("sha256").update(readFileSync(SVG)).digest("hex");
const work = join(REPO, "target/og");
rmSync(work, { recursive: true, force: true });
mkdirSync(work, { recursive: true });
let browser = null;
try {
  const page = join(work, "og.html");
  writeFileSync(
    page,
    [
      "<!doctype html>",
      '<html><head><meta charset="utf-8"><style>',
      `@font-face { font-family: "Inter"; font-weight: 100 900; src: url("${pathToFileURL(FONT).href}") format("woff2"); }`,
      "html, body { margin: 0; padding: 0; overflow: hidden; }",
      "svg { display: block; }",
      "</style></head><body>",
      svg,
      "</body></html>",
    ].join("\n"),
  );
  browser = await Browser.launch({ profileDir: join(work, "profile"), width: WIDTH, height: HEIGHT, args: ["--hide-scrollbars", "--force-color-profile=srgb"] });
  const ctx = await browser.newContext();
  const p = await ctx.newPage({ width: WIDTH, height: HEIGHT });
  await p.send("Page.navigate", { url: pathToFileURL(page).href });
  await p.waitFor("document.readyState === 'complete' && !!document.querySelector('svg')", { what: "the page of the picture" });
  // The text of the SVG uses the weights 500, 600 and 800 of the font: wait until each one is ready.
  const ready = await p.eval(`(async () => {
    await Promise.all(["500", "600", "800", "400"].map((w) => document.fonts.load(w + ' 24px "Inter"')));
    await document.fonts.ready;
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    return [...document.fonts].filter((f) => f.family.replace(/"/g, "") === "Inter").map((f) => f.status);
  })()`);
  if (!ready.length || ready.some((s) => s !== "loaded")) throw new Error(`the font did not load: ${JSON.stringify(ready)}`);
  const shot = await p.send("Page.captureScreenshot", { format: "png", clip: { x: 0, y: 0, width: WIDTH, height: HEIGHT, scale: 1 } });
  const raw = join(work, "raw.png");
  const small = join(work, "small.png");
  writeFileSync(raw, Buffer.from(shot.data, "base64"));
  const q = spawnSync("python3", ["-c", QUANTIZE, raw, small], { encoding: "utf8", cwd: work });
  if (q.status !== 0) throw new Error(`Pillow failed: ${q.stderr || q.stdout}`);
  const out = withText(readFileSync(small), sha);
  if (check) {
    const now = readFileSync(PNG);
    if (!now.equals(out)) {
      console.error(`docs/assets/og.png differs from the output of the generator (${now.length} and ${out.length} bytes).`);
      console.error("Run: node scripts/make-og-png.mjs");
      process.exitCode = 1;
    } else {
      console.error(`docs/assets/og.png is the output of the generator (${out.length} bytes).`);
    }
  } else {
    writeFileSync(PNG, out);
    console.error(`wrote docs/assets/og.png: ${WIDTH} by ${HEIGHT} pixels, ${out.length} bytes, og.svg ${sha.slice(0, 12)}`);
  }
} finally {
  if (browser) await browser.close();
  rmSync(work, { recursive: true, force: true });
}
