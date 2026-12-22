// The marketing site's promises (specs/features/site/pages.feature), in a real browser against the built pages.

import { existsSync, readFileSync } from "node:fs";

import AxeBuilder from "@axe-core/playwright";
import { expect, type Page } from "@playwright/test";

import { fileURLToPath } from "node:url";

import { CTA_EVENT, CTA_LABEL, EXPERIMENTS, NO_CARD, PAGES, SHARE_IMAGE, SITE } from "../../src/content";
import { marketplaceAppPages } from "../../src/content-marketplace-details";
import type { MarketplaceCatalog } from "../../src/data/marketplace";
import {
  DESKTOP,
  gathered,
  Given,
  MARKDOWN,
  PATHS,
  PHONE,
  REPO,
  ROOT,
  served,
  state,
  Then,
  When,
  type Recorded,
} from "./common";

const DEPLOY = '[data-cta="deploy-with-github"]';

const catalog = JSON.parse(
  readFileSync(fileURLToPath(new URL("../../src/data/marketplace-catalog.json", import.meta.url)), "utf8"),
) as MarketplaceCatalog;

const marketplaceSeoPages = () => marketplaceAppPages(catalog.apps);
const recorded = (page: Page) => page.evaluate(() => (window.weftEvents ?? []) as Recorded[]);

/** What a page says of itself, its footer's links, its links to sign-in and its calls to action to deploy. */
async function look(page: Page, path: string) {
  await page.goto(path);
  const meta = (selector: string) => page.locator(selector).getAttribute("content");
  const footer: Record<string, string | null> = {};
  for (const name of ["Report abuse", "Changelog", "Roadmap", "Marketplace", "Starter"]) {
    footer[name] = await page.locator("footer").getByRole("link", { name, exact: true }).getAttribute("href");
  }
  state.seen.push({
    path,
    title: await page.title(),
    meta: {
      description: await meta('meta[name="description"]'),
      image: await meta('meta[property="og:image"]'),
      card: await meta('meta[name="twitter:card"]'),
    },
    footer,
    // A link to sign-in by where it goes, not by its words: a guide links its own section on GitHub sign-in.
    signIn: await page
      .locator("a")
      .evaluateAll((all) =>
        all
          .filter((a) => new URL(a.href).pathname.endsWith("/sign-in"))
          .map((a) => ({ cta: a.hasAttribute("data-cta"), signup: a.hasAttribute("data-signup"), href: a.href })),
      ),
    deploys: await page.locator(DEPLOY).evaluateAll((all) =>
      all.map((a) => ({
        text: (a.textContent ?? "").replace(/\s+/g, " ").trim(),
        header: a.getAttribute("data-position") === "header",
        around: a.closest("section, article")?.textContent ?? "",
      })),
    ),
  });
}

Then("no two pages share a title or a description", () => {
  const pages = [...Object.values(PAGES), ...marketplaceSeoPages()];
  expect(new Set(pages.map((p) => p.title)).size).toBe(pages.length);
  expect(new Set(pages.map((p) => p.description)).size).toBe(pages.length);
});

Then("every title is at most 65 characters, and every description 70 to 160", () => {
  for (const { path, title, description } of [...Object.values(PAGES), ...marketplaceSeoPages()]) {
    expect(title.length, `${path}: title`).toBeLessThanOrEqual(65);
    expect(description.length, `${path}: description`).toBeGreaterThanOrEqual(70);
    expect(description.length, `${path}: description`).toBeLessThanOrEqual(160);
  }
});

When("a visitor opens each page", async ({ page }) => {
  for (const path of PATHS) await look(page, path);
});

When("a visitor asks for {string} without following redirects", async ({ request }, path: string) => {
  const answer = await request.fetch(path, { maxRedirects: 0 });
  state.redirect = { status: answer.status(), location: answer.headers().location ?? null };
});

Then("they are sent to {string} with status {int}", async ({}, location: string, status: number) => {
  expect(state.redirect, "the scenario's When asked without following redirects").toBeDefined();
  expect(state.redirect?.status, `status for redirect to ${location}`).toBe(status);
  expect(state.redirect?.location, `Location for status ${status}`).toBe(location);
});

Then("each page carries its own title and description", () => {
  const titles = gathered("title");
  for (const { path, value: meta } of gathered("meta")) {
    const own = Object.values(PAGES).find((p) => p.path === path);
    expect(titles.find((t) => t.path === path)?.value, `${path}: title`).toBe(own?.title);
    expect(meta.description, `${path}: description`).toBe(own?.description);
  }
});

Then("each page is shared as a large card with the share picture", () => {
  for (const { path, value: meta } of gathered("meta")) {
    expect(meta.image, path).toBe(`${SITE.url}${SHARE_IMAGE.path}`);
    expect(meta.card, path).toBe("summary_large_image");
  }
});

Then("the share picture is a PNG of the width and height its tags say", () => {
  const png = readFileSync(new URL(`../../dist${SHARE_IMAGE.path}`, import.meta.url));
  expect(png.subarray(1, 4).toString()).toBe("PNG");
  expect([png.readUInt32BE(16), png.readUInt32BE(20)]).toEqual([SHARE_IMAGE.width, SHARE_IMAGE.height]);
});

Then("each page asks for every font it names before its words need them", async ({ request }) => {
  for (const path of PATHS) {
    const html = await (await request.get(path)).text();
    const named = [...html.matchAll(/@font-face\{[^}]*?url\(([^)]+)\)/g)].map((face) => face[1]);
    const asked = [...html.matchAll(/<link rel="preload" href="([^"]+)" as="font"/g)].map((link) => link[1]);
    expect(named.length, `${path}: fonts named`).toBeGreaterThan(0);
    expect(asked, `${path}: fonts asked for in the head`).toEqual(expect.arrayContaining(named));
  }
});

When("a visitor clicks each call to action on each page", async ({ page }) => {
  for (const path of PATHS) {
    await page.goto(path);
    // The site's own click handler records the event; this one then keeps the browser on the page.
    await page.evaluate(() => document.addEventListener("click", (event) => event.preventDefault()));
    const ctas = page.locator("[data-cta]");
    const clicks = [];
    for (let i = 0; i < (await ctas.count()); i++) {
      const cta = ctas.nth(i);
      await cta.click();
      clicks.push({ cta: await cta.getAttribute("data-cta"), sent: (await recorded(page)).at(-1) });
    }
    state.seen.push({ path, clicks });
  }
});

Then("each click sent the call to action's event, saying which page and where on it", () => {
  for (const { path, value: clicks } of gathered("clicks")) {
    expect(clicks.length, `${path}: calls to action`).toBeGreaterThan(1);
    for (const { cta, sent } of clicks) {
      expect(sent?.event, `${path}: ${cta} sent nothing`).toBe(CTA_EVENT);
      expect(sent?.properties.cta).toBe(cta);
      expect(sent?.properties.page).toBe(path);
      expect(sent?.properties.position, `${path}: ${cta} said nothing of where`).not.toBe("");
    }
  }
});

// Anyone sent a link to an app on Weft's domains may need it, account or none (decision 0089).
Then("each page's footer links {string} to {string}", ({}, name: string, href: string) => {
  for (const { path, value: footer } of gathered("footer")) expect(footer[name], path).toBe(href);
});

// PRD: "a public changelog and roadmap" (decision 0110), files in the repository the footer leads to.
Then("each page's footer links the changelog and the roadmap, files the repository has", () => {
  for (const { path, value: footer } of gathered("footer")) {
    for (const [name, file] of [
      ["Changelog", "CHANGELOG.md"],
      ["Roadmap", "ROADMAP.md"],
    ] as const) {
      expect(footer[name], `${path}: ${name}`).toBe(`${REPO}${file}`);
      expect(existsSync(new URL(file, ROOT)), file).toBe(true);
    }
  }
});

Then("every link on it to sign-in is a call to action that counts a sign-up", () => {
  for (const { path, value: links } of gathered("signIn")) {
    expect(links.length, `${path}: links to sign-in`).toBeGreaterThan(0);
    for (const link of links) expect(link, link.href).toEqual({ cta: true, signup: true, href: link.href });
  }
});

Then("every call to action to deploy says the same words, with the no-card line beside it but in the header", () => {
  for (const { path, value: deploys } of gathered("deploys")) {
    expect(deploys.length, `${path}: calls to action to deploy`).toBeGreaterThanOrEqual(2);
    for (const { text, header, around } of deploys) {
      expect(text, path).toBe(CTA_LABEL);
      if (!header) expect(around, `${path}: no-card line missing beside a call to action`).toContain(NO_CARD);
    }
  }
});

// Three tabs side by side: one after another this took 18 to 30 s on GitHub's runner, most of it axe's own work on one
// processor of four, and ran into its limit there.
When("a visitor opens each page on a desktop and on a phone", async ({ page }) => {
  const found = new Map(PATHS.map((path) => [path, [] as string[]]));
  const left = PATHS.flatMap((path) => [DESKTOP, PHONE].map((size) => ({ path, size })));
  const visitor = async (tab: Page) => {
    for (let next = left.shift(); next; next = left.shift()) {
      const { path, size } = next;
      await tab.setViewportSize(size);
      await tab.goto(path);
      const { violations } = await new AxeBuilder({ page: tab }).analyze();
      for (const v of violations) {
        found.get(path)?.push(`at ${size.width}px, ${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`);
      }
    }
  };
  const tabs = [page, await page.context().newPage(), await page.context().newPage()];
  await Promise.all(tabs.map(visitor));
  for (const [path, axe] of found) state.seen.push({ path, axe });
});

Then("axe finds nothing wrong on any of them", () => {
  for (const { path, value: axe } of gathered("axe")) expect(axe, path).toEqual([]);
});

When("a visitor opens each page on a phone", async ({ page }) => {
  await page.setViewportSize(PHONE);
  for (const path of PATHS) {
    await page.goto(path);
    state.seen.push({
      path,
      overflow: await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth),
      layout: await page.evaluate(() => {
        const hero = document.querySelector("main .hero");
        const style = hero && getComputedStyle(hero);
        const halves = [...document.querySelectorAll("main .split")];
        return {
          hero: style && { above: style.paddingTop, below: style.paddingBottom },
          whole: halves.filter((section) => getComputedStyle(section).display !== "grid").length,
        };
      }),
    });
  }
});

Then("no page scrolls sideways", () => {
  for (const { path, value: overflow } of gathered("overflow")) expect(overflow, path).toBeLessThanOrEqual(0);
});

// /starter, /server-hygiene and /tools were built with site.css after home.css: `.wrap` took their heroes' room away
// and `.section` put the halves of a split one under the other, where the home page, built the other way round, had both.
Then("every page's hero has the room the home page's has, and no section meant in two halves is one", () => {
  const layouts = gathered("layout");
  const home = layouts.find(({ path }) => path === "/")?.value.hero;
  expect(parseFloat(home?.above ?? "0"), "the home page's hero: room above").toBeGreaterThan(0);
  expect(parseFloat(home?.below ?? "0"), "the home page's hero: room below").toBeGreaterThan(0);
  for (const { path, value } of layouts) {
    if (value.hero) expect(value.hero, `${path}: room around its hero`).toEqual(home);
    expect(value.whole, `${path}: sections meant in two halves`).toBe(0);
  }
});

When("a visitor opens each page and waits for it to settle", async ({ page, baseURL }) => {
  for (const path of PATHS) {
    const elsewhere: string[] = [];
    const note = (request: { url(): string }) => {
      if (!request.url().startsWith(baseURL ?? "")) elsewhere.push(request.url());
    };
    page.on("request", note);
    await page.goto(path, { waitUntil: "networkidle" });
    page.off("request", note);
    state.seen.push({ path, elsewhere });
  }
});

Then("nothing was fetched from anywhere but the site", () => {
  for (const { path, value: elsewhere } of gathered("elsewhere")) expect(elsewhere, path).toEqual([]);
});

Then("it starts by saying what Weft Deploy is", () => {
  expect(state.read.startsWith("# Weft Deploy\n\n> ")).toBe(true);
});

Then("every doc it links is served, the reference with each command's MCP tool", async ({ request }) => {
  const links = [...state.read.matchAll(/\]\((https:\/\/weft\.sh[^)]*)\)/g)].map((m) => m[1]?.replace(SITE.url, ""));
  expect(links).toEqual(
    expect.arrayContaining(["/docs/agents.md", "/docs/reference.md", "/docs/guide.md", "/docs/self-hosting.md"]),
  );
  for (const path of links) expect((await request.get(path ?? "")).ok(), path).toBe(true);
  const reference = await (await request.get("/docs/reference.md")).text();
  expect(reference).toContain("## `weft deploy`");
  expect(reference).toContain("- MCP tool: `deploy`");
});

Then("platform.json's schema is served at its $id", async ({ request }) => {
  const schema = await (await request.get("/schema/platform.json")).json();
  expect(schema.$id).toBe(`${SITE.url}/schema/platform.json`);
});

Then("the page says {string}", async ({ page }, words: string) => {
  await expect(page.locator("main")).toContainText(words);
});

Then("its questions answer SSH, Weft going away, DigitalOcean, Next.js and what you pay in total", async ({ page }) => {
  const questions = await page.locator("#faq summary").allTextContents();
  expect(questions).toHaveLength(5);
  for (const topic of [/SSH/, /Weft goes away/, /DigitalOcean/, /Next\.js/, /pay in total/]) {
    expect(
      questions.some((q) => topic.test(q)),
      `no question about ${topic}`,
    ).toBe(true);
  }
});

Then("there is no section on who deploys with Weft", async ({ page }) => {
  await expect(page.getByRole("region", { name: "Who deploys with Weft" })).toHaveCount(0);
});

Given("a visitor arrived from {string} with {string}", async ({ page }, referer: string, query: string) => {
  state.arrivedFrom = referer;
  await page.goto(`/${query}`, { referer });
});

When("they go on to {string}", async ({ page }, path: string) => {
  await page.goto(path);
});

Then(
  "every sign-up link carries their source {string}, campaign {string} and where they came from",
  async ({ page }, source: string, campaign: string) => {
    const links = await page.locator("a[data-signup]").all();
    expect(links.length).toBeGreaterThan(0);
    for (const link of links) {
      const href = new URL((await link.getAttribute("href")) ?? "", "http://site");
      expect(href.searchParams.get("utm_source")).toBe(source);
      expect(href.searchParams.get("utm_campaign")).toBe(campaign);
      expect(href.searchParams.get("ref")).toBe(state.arrivedFrom);
    }
  },
);

Given(
  "the flags re-word the hero as {string} and the call to action as {string}",
  async ({ page }, hero: string, cta: string) => {
    const flags = { [EXPERIMENTS.heroHeadline]: { text: hero }, [EXPERIMENTS.ctaLabel]: { text: cta } };
    await page.addInitScript((given) => {
      window.__WEFT_FLAGS__ = given;
    }, flags);
  },
);

Then("the hero says {string}", async ({ page }, words: string) => {
  await expect(page.locator("h1")).toHaveText(words);
});

Then("every call to action to deploy says {string}", async ({ page }, words: string) => {
  const ctas = await page.locator(DEPLOY).all();
  expect(ctas.length).toBeGreaterThan(0);
  for (const cta of ctas) await expect(cta).toHaveText(words);
});

/**
 * Placeholder copy left in brackets, as the mockups wrote the undecided Teams price ("[Team price]"): a capital, then
 * letters, spaces or hyphens. A Markdown link's label is followed by "(", and code (a route's "[id]", a flag's
 * "[--user deploy]") is left out by the callers, so neither counts.
 */
const PLACEHOLDER = /\[[A-Z][A-Za-z]*(?:[ -][A-Za-z]+)*\](?!\()/g;

When("a visitor opens each page and an agent reads the Markdown the site serves", async ({ page, request }) => {
  served.length = 0;
  for (const path of PATHS) {
    await page.goto(path);
    served.push({ path, text: await page.locator("body").innerText() });
  }
  for (const path of MARKDOWN) {
    const answer = await request.get(path);
    expect(answer.ok(), path + ": " + answer.status()).toBe(true);
    const text = (await answer.text()).replace(/```[\s\S]*?```/g, "").replace(/`[^`\n]*`/g, "");
    served.push({ path, text });
  }
});

Then("no page shows bracketed placeholder copy such as {string}", async ({}, example: string) => {
  expect(example.match(PLACEHOLDER), "the example is placeholder copy as the check knows it").toEqual([example]);
  expect(
    served.map((s) => s.path),
    "every page and every Markdown file was read",
  ).toEqual([...PATHS, ...MARKDOWN]);
  for (const { path, text } of served) {
    expect(text.match(PLACEHOLDER) ?? [], path + ": bracketed placeholder copy").toEqual([]);
  }
});

Then("the Teams plan on {string} says {string}", async ({ page }, path: string, words: string) => {
  await page.goto(path);
  await expect(page.locator("article[aria-labelledby='plan-teams'] .price")).toHaveText(words);
});
