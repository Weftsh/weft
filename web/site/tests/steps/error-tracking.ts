// What weft.sh sends to error tracking (specs/features/site/error-tracking.feature): a site of its own, built with a
// made-up key, the real `posthog-js` in a real browser, and a stand-in for PostHog that keeps what it is sent.

import { execFile } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer, type IncomingMessage, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { gunzipSync } from "node:zlib";

import { type BrowserContext, expect, type Page } from "@playwright/test";
import { createBdd, type DataTable } from "playwright-bdd";

import { serve } from "../serve.mjs";
import { Before, Given, Then, When } from "./common";

const SITE = fileURLToPath(new URL("../../", import.meta.url));
const KEY = `phc_${"a".repeat(43)}`;
/** The page opened: a tool's, whose own script comes after the one every page has. */
const TOOL = "/tools/vps-size";
/** A browser somebody uses: `posthog-js` sends nothing at all from one that says it is a robot, as a test's does. */
const SOMEBODYS = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143 Safari/537.36";

interface Sent {
  readonly event: string;
  readonly properties: Record<string, unknown> & { $exception_list?: { type: string; value: string }[] };
}

/** The site and the stand-in, made once for the worker that runs this feature. */
let made: Promise<{ readonly origin: string; addToTool(script: string): void; close(): void }> | undefined;
/** What the stand-in was sent in this scenario. */
let sent: Sent[] = [];
let context: BrowserContext | undefined;
let page: Page;
/** What the page's storage held once PostHog had started, as the visitor left. */
let stored: Record<string, string>[] = [];

const portOf = (server: Server) => (server.address() as AddressInfo).port;

async function eventsOf(request: IncomingMessage): Promise<Sent[]> {
  const chunks: Buffer[] = [];
  for await (const chunk of request) chunks.push(chunk as Buffer);
  const body = Buffer.concat(chunks);
  // It comes as it is, compressed, or in base64 as a page is left.
  const zipped = body[0] === 0x1f && body[1] === 0x8b;
  const inBase64 = request.url?.includes("compression=base64");
  const text = String(zipped ? gunzipSync(body) : inBase64 ? Buffer.from(body.toString(), "base64") : body);
  return (JSON.parse(text) as { batch: Sent[] }).batch;
}

async function make() {
  const posthog = createServer(async (request, response) => {
    response.setHeader("access-control-allow-origin", "*");
    response.setHeader("access-control-allow-headers", "*");
    // Events alone go to `/e/`; the rest asks for settings and flags, of which there are none.
    if (request.method === "POST" && request.url?.startsWith("/e/")) sent.push(...(await eventsOf(request)));
    const script = request.url?.split("?")[0]?.endsWith(".js");
    response.setHeader("content-type", script ? "text/javascript" : "application/json");
    response.end(script ? "" : "{}");
  });
  await new Promise<void>((up) => posthog.listen(0, "127.0.0.1", up));
  // Inside the site: for a folder outside it Astro keeps what it works with in `.astro/.prerender`, one for every build,
  // and two workers that build at once (`--repeat-each`) take each other's files away.
  mkdirSync(join(SITE, ".astro"), { recursive: true });
  const root = mkdtempSync(join(SITE, ".astro/with-key-"));
  await promisify(execFile)(join(SITE, "node_modules/.bin/astro"), ["build", "--outDir", root], {
    cwd: SITE,
    env: {
      ...process.env,
      NODE_ENV: "production",
      PUBLIC_POSTHOG_KEY: KEY,
      PUBLIC_POSTHOG_HOST: `http://127.0.0.1:${portOf(posthog)}`,
    },
  });
  const tool = join(root, TOOL, "index.html");
  const built = readFileSync(tool, "utf8");
  const site = (await serve(0, { root: `${root}/` })) as Server;
  return {
    origin: `http://127.0.0.1:${portOf(site)}`,
    addToTool: (script: string) =>
      writeFileSync(
        tool,
        built.replace("</body>", () => `<script type="module">${script}</script></body>`),
      ),
    close() {
      for (const server of [site, posthog]) {
        server.closeAllConnections();
        server.close();
      }
      rmSync(root, { recursive: true, force: true });
    },
  };
}

Before(() => {
  sent = [];
});

const { After, AfterWorker } = createBdd();

After(async () => {
  await context?.close();
  context = undefined;
});

AfterWorker(async () => (await made)?.close());

Given("a site built with a key for PostHog, and a stand-in that keeps what PostHog is sent", async () => {
  await (made ??= make());
});

Given("a visitor in the time zone {string}", async ({ browser }, timezoneId: string) => {
  const { origin } = await (made ??= make());
  context = await browser.newContext({ baseURL: origin, timezoneId, userAgent: SOMEBODYS });
  await context.addInitScript(() => {
    Object.defineProperty(navigator, "webdriver", { get: () => false });
    Object.defineProperty(navigator, "userAgentData", { get: () => undefined });
  });
  page = await context.newPage();
});

/** Opens the tool's page with one script more at its end, as a tool's own stands there. */
async function openWith(script: string) {
  // Served by the site itself: Chrome lets no page that Playwright answered for ask anything of this machine.
  (await made)?.addToTool(script);
  await page.goto(TOOL);
}

/** The type of the error that ends a scenario. */
const LAST = "Last";
/** Every error that arrived, and what each says it comes from. */
const errors = () =>
  sent
    .filter((one) => one.event === "$exception")
    .map(({ properties: { product, source, surface, app, $exception_list: [error] = [] } }) => ({
      from: { product, source, surface, app },
      type: error?.type,
      message: error?.value,
    }));

/** Waits until PostHog has started, which its first event says. */
const started = () => expect.poll(() => sent.some((one) => one.event === "$pageview"), { timeout: 15_000 }).toBe(true);

const failing = (name: string, message: string) =>
  `Object.assign(new Error(${JSON.stringify(message)}), { name: ${JSON.stringify(name)} })`;

/** Has one more error thrown and leaves the page, at which PostHog sends all it still holds: errors go in the order they
 *  came, so once that last one is here, so are all before it. */
async function leave() {
  await started();
  stored = await page.evaluate(() => [{ ...localStorage }, { ...sessionStorage }]);
  await page.addScriptTag({ content: `throw ${failing(LAST, "nothing comes after it")};` });
  await page.goto("about:blank");
  await expect.poll(() => errors().some((error) => error.type === LAST)).toBe(true);
}

When("they open a page whose own script rejects a promise and then fails, and both happen again later", async () => {
  await openWith(
    `void Promise.reject(${failing("EarlyRejection", "a promise the tool rejected")});
     throw ${failing("EarlyError", "the tool did not start")};`,
  );
  await started();
  await page.addScriptTag({
    content: `void Promise.reject(${failing("LateRejection", "a promise rejected afterwards")});
              throw ${failing("LateError", "the tool failed afterwards")};`,
  });
  await leave();
});

When("they open a page where something fails while PostHog is fetched, as it starts and right after", async () => {
  // PostHog takes `window.onerror` as it starts: what is thrown in a microtask from there comes in the same task, right
  // after the step that starts it, and what a timer throws in the next one.
  await openWith(
    `const idle = window.requestIdleCallback;
     window.requestIdleCallback = (run) => idle(() => {
       run();
       throw ${failing("Fetching", "while it was fetched")};
     });
     const { get, set } = Object.getOwnPropertyDescriptor(window, "onerror");
     Object.defineProperty(window, "onerror", { configurable: true, get, set(handler) {
       Object.defineProperty(window, "onerror", { configurable: true, get, set });
       window.onerror = handler;
       queueMicrotask(() => { throw ${failing("Starting", "in the step it started")}; });
       setTimeout(() => { throw ${failing("Started", "right after it started")}; });
     } });`,
  );
  await leave();
});

When("they open a page whose own script fails over {string}", async ({}, over: string) => {
  await openWith(`throw ${failing("EarlyError", `cannot read ${over}`)};`);
  await leave();
});

Then("these arrived once each, as errors of weft.sh", ({}, table: DataTable) => {
  const from = { product: "weft", source: "weft-frontend", surface: "site", app: "weft" };
  const byType = (a: { type: unknown }, b: { type: unknown }) => String(a.type).localeCompare(String(b.type));
  const wanted = table.hashes().map(({ type, message }) => ({ from, type: type as unknown, message }));
  expect(
    errors()
      .filter((error) => error.type !== LAST)
      .sort(byType),
  ).toEqual(wanted.sort(byType));
});

Then("nothing that arrived holds {string}", ({}, typed: string) => {
  expect(JSON.stringify(sent)).not.toContain(typed);
});

Then("their browser keeps no cookie and nothing in its storage", async () => {
  expect(await context?.cookies()).toEqual([]);
  expect(stored).toEqual([{}, {}]);
});
