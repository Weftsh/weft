// Run by tests/shards.mjs once its first shard has ended: it starts a browser of its own.

import assert from "node:assert/strict";
import { EventEmitter, once } from "node:events";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { after, before, test, type TestContext } from "node:test";

import { chromium, type Page, type Route } from "@playwright/test";

import { routesOff } from "../routes-off.ts";

// Serves an empty page, and says what it was asked to do.
const got: string[] = [];
const site = createServer((request, response) => {
  got.push(`${request.method} ${request.url}`);
  response.setHeader("content-type", "text/html").end("<title>made to write</title>");
});

before(() => new Promise<void>((resolve) => site.listen(0, "127.0.0.1", resolve)));
after(() => {
  site.closeAllConnections();
  site.close();
});

/**
 * What the server was still asked to do as a scenario ended with `paths` held in two contexts, as a scenario with a
 * second person has them: `write` asks for them, the first page's own route holds what is `by-page`, and the second's
 * context what is `by-context`. Neither ever answers.
 */
async function sentAtTheEnd(t: TestContext, paths: string[], write: (one: Page, other: Page) => Promise<unknown>) {
  const browser = await chromium.launch({
    executablePath: process.env.CHROME_PATH || undefined,
    args: ["--no-sandbox"],
  });
  // Also when the test ran out of its time: what hangs then ends with the browser.
  t.after(() => browser.close());
  const baseURL = `http://127.0.0.1:${(site.address() as AddressInfo).port}`;
  const [one, other] = [await browser.newPage({ baseURL }), await browser.newPage({ baseURL })];
  await Promise.all([one.goto("/"), other.goto("/")]);
  got.length = 0;
  const holding = new EventEmitter();
  const hold = (route: Route) => void holding.emit(new URL(route.request().url()).pathname);
  await one.route("**/by-page*", hold);
  await other.context().route("**/by-context*", hold);
  const held = Promise.all(paths.map((path) => once(holding, path)));
  await write(one, other);
  await held;
  await routesOff(browser);
  await browser.close();
  return got.filter((one) => one !== "GET /favicon.ico");
}

// `node:test` has no time limit of its own: a hook that hangs would hold up the whole run.
const timeout = 20_000;

test(
  "a write still held when a scenario ends is never sent, whether its page or its context holds it",
  { timeout },
  async (t) => {
    const sent = await sentAtTheEnd(t, ["/by-page", "/by-context"], async (one, other) => {
      await one.evaluate(() => void fetch("/by-page", { method: "DELETE" }).catch(() => {}));
      await other.evaluate(() => void fetch("/by-context", { method: "POST", body: "made up" }).catch(() => {}));
    });
    assert.deepEqual(sent, []);
  },
);

// As Sign out and Add a member are sent. Each page submits its form again once its other request fails, as the hook
// makes it: a load that begins while the hook is at work may not hold it up either.
test("a form still held when a scenario ends is never sent, and holds nothing up", { timeout }, async (t) => {
  const paths = ["/by-page", "/by-page-read", "/by-context", "/by-context-read"];
  const sent = await sentAtTheEnd(t, paths, async (one, other) => {
    const submit = (action: string) => {
      const form = Object.assign(document.createElement("form"), { method: "post", action });
      document.body.append(form);
      form.submit();
      fetch(`${action}-read`).catch(() => form.submit());
    };
    await Promise.all([one.evaluate(submit, "/by-page"), other.evaluate(submit, "/by-context")]);
  });
  assert.deepEqual(sent, []);
});
