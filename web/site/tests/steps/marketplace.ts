// Marketplace landing page (specs/features/site/marketplace.feature): catalog from held JSON, search, filter.

import { expect, type Page } from "@playwright/test";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { DESKTOP, PHONE, Then, When } from "./common";
import type { MarketplaceCatalog } from "../../src/data/marketplace";

const catalogPath = fileURLToPath(new URL("../../src/data/marketplace-catalog.json", import.meta.url));
const catalog = JSON.parse(readFileSync(catalogPath, "utf8")) as MarketplaceCatalog;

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

Then("the marketplace shows every catalog app from the held JSON, under the need it answers", async ({ page }) => {
  const ids = await page
    .locator("[data-marketplace-app]")
    .evaluateAll((nodes) => nodes.map((n) => (n as HTMLElement).id));
  expect(ids).toEqual(catalog.apps.map((app) => app.id));
  for (const app of catalog.apps) {
    const need = page.getByRole("region", { name: app.category_label, exact: true });
    await expect(need.locator(`#${app.id}`)).toContainText(app.name);
    await expect(need.locator(`#${app.id}`)).toContainText(app.summary);
  }
});

Then("it says once that none can be installed yet, and gives none a button", async ({ page }) => {
  expect(catalog.apps.filter((app) => app.status === "available")).toEqual([]);
  await expect(page.getByText("None can be installed yet")).toHaveCount(1);
  await expect(page.locator("main").getByText("Coming soon")).toHaveCount(0);
  await expect(page.locator("[data-marketplace-app]").locator("a, button")).toHaveCount(0);
});

Then("Postgres is said to be first, with its backups in the visitor's own bucket", async ({ page }) => {
  await expect(page.getByText("Postgres comes first")).toBeVisible();
  await expect(page.locator("#neon")).toContainText("backed up to your own bucket");
  await expect(page.getByRole("img", { name: /Dashed, as planned and not built: a Postgres 16/ })).toBeVisible();
});

/** The list's height, shared out over its apps, the names of their needs included. */
async function heightAnApp(page: Page): Promise<number> {
  const needs = page.locator("[data-marketplace-need]");
  const heights = await needs.evaluateAll((all) => all.map((need) => need.getBoundingClientRect().height));
  return heights.reduce((sum, height) => sum + height, 0) / catalog.apps.length;
}

Then("each app takes a line of the list and not a screen of it", async ({ page }) => {
  expect(await heightAnApp(page)).toBeLessThanOrEqual(64);
});

Then("each app takes a few lines of the list and not a screen of it", async ({ page }) => {
  expect(await heightAnApp(page)).toBeLessThanOrEqual(130);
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
  await expect(page.locator("[data-marketplace-need]:not([hidden]) h2")).toHaveText(["Cache & Queues"]);
});

Then("no app stays visible, and the page says that nothing matches", async ({ page }) => {
  expect(await visibleAppIds(page)).toEqual([]);
  await expect(page.locator("[data-marketplace-need]:not([hidden])")).toHaveCount(0);
  await expect(page.locator("[data-marketplace-empty]")).toBeVisible();
  await expect(page.locator("[data-marketplace-count]")).toHaveText("0 apps");
});

Then("every app is back", async ({ page }) => {
  expect(await visibleAppIds(page)).toEqual(catalog.apps.map((app) => app.id));
  await expect(page.locator("[data-marketplace-empty]")).toBeHidden();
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
