// SPDX-License-Identifier: MIT OR Apache-2.0
// The load of the style sheet of a panel type (9.11, 9.2): web/js/panel_sheet.js. A fake document gives the `head` and the events of the `link`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { FakeNode, installFakeDom } from "./fake_dom.mjs";

installFakeDom();
let fresh = 0;
let head = null;
// A new copy of the module has no known sheet, and a new head has no link.
async function module() {
  head = new FakeNode("head");
  globalThis.document.head = head;
  return import(`../../web/js/panel_sheet.js?case-${fresh++}`);
}
const links = () => head.children.filter((n) => n.tag === "link");
// The state of a promise after the pending jobs ran: "pending", "resolved" or "rejected".
const settle = async (promise) => Promise.race([promise.then(() => "resolved", () => "rejected"), new Promise((r) => setTimeout(() => r("pending"), 5))]);

test("one link element for each sheet file, with the rel and the URL of the static file", async () => {
  const { loadSheet } = await module();
  loadSheet("css/panel-status.css");
  assert.equal(links().length, 1);
  assert.equal(links()[0].getAttribute("rel"), "stylesheet");
  assert.match(links()[0].getAttribute("href"), /^static\/.*css\/panel-status\.css$/);
  loadSheet("css/panel-clock.css");
  assert.equal(links().length, 2, "a second file has its own link");
});

test("a second call for a file gives the same promise and makes no second link", async () => {
  const { loadSheet } = await module();
  const first = loadSheet("css/panel-status.css");
  assert.equal(loadSheet("css/panel-status.css"), first);
  assert.equal(links().length, 1);
  links()[0].dispatch("load");
  assert.equal(await settle(first), "resolved");
  assert.equal(loadSheet("css/panel-status.css"), first, "a loaded sheet keeps its promise");
  assert.equal(links().length, 1);
});

test("the promise waits for the event load and has no time limit", async () => {
  const { loadSheet } = await module();
  const promise = loadSheet("css/panel-status.css");
  assert.equal(await settle(promise), "pending");
  await new Promise((r) => setTimeout(r, 60));
  assert.equal(await settle(promise), "pending", "no timer ends the wait");
  links()[0].dispatch("load");
  assert.equal(await settle(promise), "resolved");
});

test("the event error rejects the promise and removes the link, and a later call tries again", async () => {
  const { loadSheet } = await module();
  const first = loadSheet("css/panel-status.css");
  links()[0].dispatch("error");
  assert.equal(await settle(first), "rejected");
  await assert.rejects(first, /css\/panel-status\.css/);
  assert.equal(links().length, 0, "the failed link leaves the page");
  const second = loadSheet("css/panel-status.css");
  assert.notEqual(second, first, "a failed promise is forgotten");
  assert.equal(links().length, 1, "the new call makes a new link");
  links()[0].dispatch("load");
  assert.equal(await settle(second), "resolved");
});

test("withSheet gives the module when the module and the sheet have loaded, and not before", async () => {
  const { withSheet } = await module();
  const mod = { render() {} };
  const joined = withSheet(Promise.resolve(mod), "css/panel-status.css");
  assert.equal(await settle(joined), "pending", "the sheet has not loaded");
  links()[0].dispatch("load");
  assert.equal(await joined, mod);
});

test("a failed sheet and a failed module both reject the joined promise with an Error, so the frame shows its state error", async () => {
  const { withSheet } = await module();
  const sheetFailed = withSheet(Promise.resolve({}), "css/panel-status.css");
  links()[0].dispatch("error");
  await assert.rejects(sheetFailed, (error) => error instanceof Error && typeof error.message === "string" && error.message.length > 0);
  const moduleFailed = withSheet(Promise.reject(new Error("Failed to fetch the module")), "css/panel-clock.css");
  links()[0].dispatch("load");
  await assert.rejects(moduleFailed, /Failed to fetch the module/);
});

test("Retry loads the sheet again: the next call of the joined loader makes a new link and gives the module", async () => {
  const { withSheet } = await module();
  const mod = { render() {} };
  const line = () => withSheet(Promise.resolve(mod), "css/panel-status.css");
  const failed = line();
  links()[0].dispatch("error");
  await assert.rejects(failed);
  const retried = line();
  assert.equal(links().length, 1, "one new link");
  links()[0].dispatch("load");
  assert.equal(await retried, mod);
});

test("the frame imports the helper, and the helper has no timer", () => {
  const frame = readFileSync(new URL("../../web/js/panel_frame.js", import.meta.url), "utf8");
  assert.match(frame, /import \{ withSheet \} from "\.\/panel_sheet\.js";/);
  const code = readFileSync(new URL("../../web/js/panel_sheet.js", import.meta.url), "utf8").replace(/\/\/.*$/gm, "");
  assert.ok(!/setTimeout|setInterval|requestAnimationFrame/.test(code));
});
