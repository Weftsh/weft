// Marketplace landing page (specs/features/site/marketplace.feature): an index of the held JSON catalog.

import { expect, type Page } from "@playwright/test";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { DESKTOP, PHONE, Then, When } from "./common";
import type { MarketplaceCatalog } from "../../src/data/marketplace";

const catalogPath = fileURLToPath(new URL("../../src/data/marketplace-catalog.json", import.meta.url));
const catalog = JSON.parse(readFileSync(catalogPath, "utf8")) as MarketplaceCatalog;

const WIDTHS = [1280, 768, 414, 390, 375] as const;

When("a visitor opens the marketplace catalog on a desktop", async ({ page }) => {
  await page.setViewportSize(DESKTOP);
  await page.goto("/marketplace");
});

When("a visitor opens the marketplace catalog on a phone", async ({ page }) => {
  await page.setViewportSize(PHONE);
  await page.goto("/marketplace");
});

Then("the marketplace shows every catalog app from the held JSON, under the need it answers", async ({ page }) => {
  const ids = await page
    .locator("[data-marketplace-app]")
    .evaluateAll((nodes) => nodes.map((n) => (n as HTMLElement).id));
  expect(ids).toEqual(catalog.apps.map((app) => app.id));
  for (const app of catalog.apps) {
    const heading = page.getByRole("heading", { level: 2, name: app.category_label, exact: true });
    const need = page.locator("[data-marketplace-need]").filter({ has: heading });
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
  expect(heights.length, "the list has needs to measure").toBeGreaterThan(0);
  return heights.reduce((sum, height) => sum + height, 0) / catalog.apps.length;
}

Then("each app takes a line of the list and not a screen of it", async ({ page }) => {
  expect(await heightAnApp(page)).toBeLessThanOrEqual(64);
});

Then("each app takes a few lines of the list and not a screen of it", async ({ page }) => {
  expect(await heightAnApp(page)).toBeLessThanOrEqual(130);
});

Then("the marketplace fits without scrolling sideways at 1280, 768, 414, 390 and 375", async ({ page }) => {
  for (const width of WIDTHS) {
    await page.setViewportSize({ width, height: 900 });
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow, `overflow at ${width}px`).toBeLessThanOrEqual(0);
  }
});
