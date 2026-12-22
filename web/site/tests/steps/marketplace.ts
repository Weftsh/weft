// Marketplace landing page (specs/features/site/marketplace.feature): catalog from held JSON, search, filter.

import { expect, type Page } from "@playwright/test";

import { SITE } from "../../src/content";
import { APP_PAGES, catalog } from "../site-pages";
import { DESKTOP, PHONE, Then, When } from "./common";

const WIDTHS = [1280, 768, 414, 390, 375] as const;

async function visibleAppIds(page: Page): Promise<string[]> {
  return page
    .locator("[data-marketplace-app]:not([hidden])")
    .evaluateAll((nodes) => nodes.map((n) => (n as HTMLElement).id));
}

When("a visitor opens the marketplace catalog on a desktop", async ({ page }) => {
  await page.setViewportSize(DESKTOP);
  await page.goto("/marketplace");
});

When("a visitor opens the marketplace catalog on a phone", async ({ page }) => {
  await page.setViewportSize(PHONE);
  await page.goto("/marketplace");
});

When("they search the marketplace for {string}", async ({ page }, query: string) => {
  await page.getByLabel("Search apps").fill(query);
});

When("they clear the marketplace search and choose category {string}", async ({ page }, label: string) => {
  await page.getByLabel("Search apps").fill("");
  await page.getByLabel("Category").selectOption({ label });
});

Then("the marketplace shows every catalog app from the held JSON", async ({ page }) => {
  const ids = await page
    .locator("[data-marketplace-app]")
    .evaluateAll((nodes) => nodes.map((n) => (n as HTMLElement).id));
  expect(ids).toEqual(catalog.apps.map((app) => app.id));
  for (const app of catalog.apps) {
    await expect(page.locator(`#${app.id}`)).toContainText(app.name);
    await expect(page.locator(`#${app.id}`)).toContainText(app.summary);
  }
});

Then("each listed app shows its category badge and availability status", async ({ page }) => {
  for (const app of catalog.apps) {
    const card = page.locator(`#${app.id}`);
    await expect(card.locator(".mkt-badge").filter({ hasText: app.category_label })).toBeVisible();
    await expect(card.locator(".mkt-badge").filter({ hasText: app.status_label })).toBeVisible();
  }
});

Then("Self-Hosted Neon is Coming soon with BYO-S3 backup highlight and no provision command", async ({ page }) => {
  const neon = page.locator("#neon");
  await expect(neon).toContainText("Coming soon");
  await expect(neon).not.toContainText("weft marketplace provision");
  await expect(neon).toContainText("BYO-S3 backup & one-click restore");
  await expect(neon).toContainText("DATABASE_URL");
});

Then("only apps matching {string} stay visible", async ({ page }, query: string) => {
  const q = query.toLowerCase();
  const expected = catalog.apps
    .filter((app) => {
      const hay = [
        app.name,
        app.summary,
        app.category_label,
        app.status_label,
        ...app.highlights,
        ...app.exports.map((e) => `${e.name} ${e.summary}`),
        ...app.config.map((c) => `${c.key} ${c.summary}`),
      ]
        .join(" ")
        .toLowerCase();
      return hay.includes(q);
    })
    .map((app) => app.id);
  expect(await visibleAppIds(page)).toEqual(expected);
});

Then("only Cache & Queues apps stay visible", async ({ page }) => {
  const expected = catalog.apps.filter((app) => app.category === "cache_queues").map((app) => app.id);
  expect(await visibleAppIds(page)).toEqual(expected);
});

Then("the marketplace fits without scrolling sideways", async ({ page }) => {
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  expect(overflow).toBeLessThanOrEqual(0);
});

Then("the marketplace fits without scrolling sideways at 1280, 768, 414, 390 and 375", async ({ page }) => {
  for (const width of WIDTHS) {
    await page.setViewportSize({ width, height: 900 });
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow, `overflow at ${width}px`).toBeLessThanOrEqual(0);
  }
});

// One page for each app gave eighteen that said the same thing with the name changed, and steps for what is not built.
Then(
  "only an app with a page of its own links to one, and llms.txt and the sitemap name the same pages",
  async ({ page, request }) => {
    const paths = APP_PAGES.map(({ path }) => path);
    const linked = await page
      .locator("[data-marketplace-app] a")
      .evaluateAll((all) => all.map((a) => new URL((a as HTMLAnchorElement).href).pathname));
    expect(linked, "the marketplace's links").toEqual(paths);
    for (const at of ["/llms.txt", "/sitemap-0.xml"]) {
      const text = await (await request.get(at)).text();
      const named = [...text.matchAll(/https:\/\/weft\.sh(\/marketplace\/[a-z0-9-]+)/g)].map((m) => m[1]);
      expect(named, at).toEqual(paths);
    }
    for (const app of catalog.apps) {
      const answer = await request.get(`/marketplace/${app.id}`);
      expect(answer.ok(), `${SITE.url}/marketplace/${app.id}`).toBe(paths.includes(`/marketplace/${app.id}`));
    }
  },
);

Then("no app that is still coming gives a command to install it", async ({ page }) => {
  for (const { path, available } of APP_PAGES.filter((each) => !each.available)) {
    await page.goto(path);
    expect(available, path).toBe(false);
    await expect(page.locator("main"), path).not.toContainText(/weft marketplace/);
  }
});
