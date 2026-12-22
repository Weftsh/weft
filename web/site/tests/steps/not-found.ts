// What an address with no page answers (specs/features/site/not-found.feature). The 404, its page and what is never
// served are Caddy's to give in production (`.github/deploy/Caddyfile`), which serve.mjs reads its own rules from.

import AxeBuilder from "@axe-core/playwright";
import { sidewaysScroll, stretchedButtons } from "@weft/guardrails";
import { expect, type Response } from "@playwright/test";

import { NOT_FOUND, SITE } from "../../src/content";
import { marketplaceAppPages } from "../../src/content-marketplace-details";
import { DESKTOP, PATHS, PHONE, Then, When } from "./common";
import { catalog } from "./marketplace";

const met: { answer: Response | null } = { answer: null };

When("a visitor opens {string}, which does not exist", async ({ page }, path: string) => {
  met.answer = await page.goto(path);
});

Then("the answer is 404, with a page that says there is no such page", async ({ page }) => {
  expect(met.answer?.status()).toBe(404);
  expect(met.answer?.headers()["content-type"]).toContain("text/html");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(NOT_FOUND.headline);
  await expect(page).toHaveTitle(NOT_FOUND.page.title);
});

Then("it leads to the home page, the docs and the tools", async ({ page, request }) => {
  const links = await page.locator("main a").evaluateAll((all) => all.map((a) => a.getAttribute("href") ?? ""));
  expect(links).toEqual(["/", "/docs", "/tools"]);
  for (const path of links) expect((await request.get(path)).status(), path).toBe(200);
});

Then("axe finds nothing wrong with it, and it fits, on a desktop and on a phone", async ({ page }) => {
  for (const size of [DESKTOP, PHONE]) {
    await page.setViewportSize(size);
    const { violations } = await new AxeBuilder({ page }).analyze();
    expect(violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`)).toEqual([]);
    expect(await sidewaysScroll(page), `sideways at ${size.width}px`).toBe(0);
    expect(await stretchedButtons(page), `buttons at ${size.width}px`).toEqual([]);
  }
});

Then(
  "the page for an address that does not exist asks not to be indexed, and claims no address of its own",
  async ({ request }) => {
    const html = await (await request.get("/no-such-page")).text();
    expect(html).toContain('<meta name="robots" content="noindex">');
    expect(html).not.toContain('rel="canonical"');
    expect(html).not.toContain("og:url");
    const home = await (await request.get("/")).text();
    expect(home, "a page there is stays in the search results").not.toContain("noindex");
    expect(home).toContain(`<link rel="canonical" href="${SITE.url}/">`);
  },
);

Then("the sitemap lists every page but that one, and llms.txt does not name it", async ({ request }) => {
  const sitemap = await (await request.get("/sitemap-0.xml")).text();
  const listed = [...sitemap.matchAll(/<loc>([^<]*)<\/loc>/g)].map((m) => new URL(m[1] ?? "").pathname);
  // The marketplace's plans are made from its catalog, not listed in PAGES.
  const plans = marketplaceAppPages(catalog.apps).map((plan) => plan.path);
  expect(listed.sort()).toEqual([...PATHS, ...plans].sort());
  expect(await (await request.get("/llms.txt")).text()).not.toContain("/404");
});

Then("{string} and {string} answer a bare 404", async ({ request }, one: string, other: string) => {
  for (const path of [one, other]) {
    const answer = await request.get(path);
    expect(answer.status(), path).toBe(404);
    expect(await answer.text(), path).toBe("");
  }
});
