// Run by tests/shards.mjs once its first shard has ended: it starts a browser of its own.

import assert from "node:assert/strict";
import { EventEmitter, once } from "node:events";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { after, before, test } from "node:test";

import { chromium, type Route } from "@playwright/test";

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

test("a write still held when a scenario ends is never sent, whether its page or its context holds it", async () => {
  const browser = await chromium.launch({
    executablePath: process.env.CHROME_PATH || undefined,
    args: ["--no-sandbox"],
  });
  try {
    const baseURL = `http://127.0.0.1:${(site.address() as AddressInfo).port}`;
    // Two contexts, as a scenario with a second person has them. Each handler says that it has the write, and never
    // answers it.
    const [one, other] = [await browser.newPage({ baseURL }), await browser.newPage({ baseURL })];
    await Promise.all([one.goto("/"), other.goto("/")]);
    const holding = new EventEmitter();
    const hold = (route: Route) => void holding.emit(route.request().method());
    await one.route("**/by-page", hold);
    await other.context().route("**/by-context", hold);
    const held = Promise.all([once(holding, "DELETE"), once(holding, "POST")]);
    await one.evaluate(() => void fetch("/by-page", { method: "DELETE" }).catch(() => {}));
    await other.evaluate(() => void fetch("/by-context", { method: "POST", body: "made up" }).catch(() => {}));
    await held;
    await routesOff(browser);
  } finally {
    await browser.close();
  }
  const writes = got.filter((one) => !one.startsWith("GET "));
  assert.deepEqual(writes, [], "what the server was still asked to do as the scenario ended");
});
