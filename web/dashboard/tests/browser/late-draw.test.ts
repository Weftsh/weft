// Run by tests/shards.mjs once its first shard has ended: it starts a browser of its own. A read that a page makes
// belongs to that page, however late its browser draws it (steps/page-returns.ts), and a page that has not begun to draw
// is not one that has drawn all (`drawn`, steps/fixtures.ts).

import assert from "node:assert/strict";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { after, before, test } from "node:test";

import { chromium, type Browser } from "@playwright/test";

import { drawn } from "../steps/fixtures.ts";
import { Held, type Opened } from "../steps/page-reads.ts";
import { Walk } from "../steps/page-returns.ts";

const MEMBERS: Opened = { name: "Members", href: "/team/?tab=members", tab: true };
const TOKENS: Opened = { name: "Tokens", href: "/team/?tab=tokens", tab: true };

/** Two tabs, as the team's page has them: a click changes the address at once, and `draw` draws the tab, which reads. */
const PAGE = `<button>Sign out</button>
  <a href="${MEMBERS.href}">Members</a> <a href="${TOKENS.href}">Tokens</a>
  <script>
    const links = [...document.querySelectorAll("a")];
    for (const link of links) link.onclick = () => (history.pushState(null, "", link.href), false);
    function draw() {
      for (const link of links) {
        if (link.href === location.href) link.setAttribute("aria-current", "page");
        else link.removeAttribute("aria-current");
      }
      fetch("/v1/" + new URLSearchParams(location.search).get("tab"));
    }
    draw();
  </script>`;

const site = createServer((request, response) => {
  if (request.url?.startsWith("/v1/")) response.setHeader("content-type", "application/json").end("{}");
  else response.setHeader("content-type", "text/html").end(PAGE);
});
let browser: Browser;

before(async () => {
  await new Promise<void>((resolve) => site.listen(0, "127.0.0.1", resolve));
  browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || undefined, args: ["--no-sandbox"] });
});
after(async () => {
  await browser.close();
  site.closeAllConnections();
  site.close();
});

test("a tab drawn long after the click is still the one its reads are counted to", async () => {
  const baseURL = `http://127.0.0.1:${(site.address() as AddressInfo).port}`;
  const page = await browser.newPage({ baseURL });
  await page.clock.install();
  const held = new Held(page);
  await held.hold();
  await held.releaseAll();
  await page.goto(MEMBERS.href);
  await held.quiet();
  const walk = new Walk(held);

  /** Draws the tab only once the page has asked for nothing for twice as long as makes it idle. */
  const drawnLate = async (to: Opened) => {
    await page.waitForURL(to.href);
    // Nothing is waited for: the page is slow on purpose, and a busy machine only makes it slower.
    // ast-grep-ignore: test-sleeps-a-fixed-time-typescript
    await new Promise((resolve) => setTimeout(resolve, 500));
    await page.evaluate("draw()");
  };
  const [tokens] = await Promise.all([walk.click(TOKENS), drawnLate(TOKENS)]);
  assert.deepEqual([...tokens], [`${baseURL}/v1/tokens`]);
  const [members] = await Promise.all([walk.back(MEMBERS), drawnLate(MEMBERS)]);
  assert.deepEqual([...members], [`${baseURL}/v1/members`]);
});

test("a page is not drawn while its file holds nothing, nor while anything on it is busy", async () => {
  const page = await browser.newPage();
  // As a project's page is written: nothing, not even that it waits.
  await page.setContent("<main></main>");
  let done = false;
  const waits = drawn(page).then(() => (done = true));
  /** Looks as often as `expect` does, twice over, at what the page says now. */
  const stillWaits = async (what: string) => {
    // Nothing is waited for: the page is slow on purpose, and a busy machine only makes it slower.
    // ast-grep-ignore: test-sleeps-a-fixed-time-typescript
    await new Promise((resolve) => setTimeout(resolve, 500));
    assert.equal(done, false, what);
  };
  await stillWaits("React has not started");
  await page.evaluate(() => {
    document.body.innerHTML = '<button>Sign out</button><p aria-busy="true">Loading…</p>';
  });
  await stillWaits("the page reads");
  await page.evaluate(() => document.querySelector("p")?.remove());
  await waits;
});
