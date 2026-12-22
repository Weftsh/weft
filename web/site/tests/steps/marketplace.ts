// Marketplace landing page (specs/features/site/marketplace.feature): catalog from held JSON, search, filter.

import { expect, type Page } from "@playwright/test";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { marketplaceAppPages } from "../../src/content-marketplace-details";
import type { MarketplaceCatalog } from "../../src/data/marketplace";
import { DESKTOP, PHONE, Then, When } from "./common";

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

Then("every catalog app links to its marketplace detail page", async ({ page }) => {
  for (const app of catalog.apps) {
    const link = page.locator(`#${app.id} a.mkt-card-link`);
    await expect(link).toHaveAttribute("href", `/marketplace/${app.id}`);
  }
});

Then("the marketplace detail page names {string}", async ({ page }, name: string) => {
  await expect(page.getByRole("heading", { level: 1, name })).toBeVisible();
});

Then("the marketplace detail page says why it fits a boring VPS", async ({ page }) => {
  await expect(page.getByRole("heading", { name: "Why it fits a boring VPS" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "When to pick this vs managed" })).toBeVisible();
});

Then("the marketplace detail page covers technical detail and getting started", async ({ page }) => {
  await expect(page.getByRole("heading", { name: "What runs on your server" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Getting started on Weft" })).toBeVisible();
  await expect(page.getByText("postgres:16-alpine")).toBeVisible();
  await expect(page.getByText("DATABASE_URL", { exact: true }).first()).toBeVisible();
});

Then("the marketplace detail fits without scrolling sideways at 1280 and 390", async ({ page }) => {
  for (const width of [1280, 390] as const) {
    await page.setViewportSize({ width, height: width === 1280 ? 800 : 844 });
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow, `overflow at ${width}px`).toBeLessThanOrEqual(0);
  }
});

Then("every catalog app has a marketplace detail page with its own title and description", () => {
  const pages = marketplaceAppPages(catalog.apps);
  expect(pages).toHaveLength(catalog.apps.length);
  expect(new Set(pages.map((p) => p.path)).size).toBe(pages.length);
  expect(new Set(pages.map((p) => p.title)).size).toBe(pages.length);
  expect(new Set(pages.map((p) => p.description)).size).toBe(pages.length);
  for (const { path, title, description } of pages) {
    expect(path.startsWith("/marketplace/")).toBe(true);
    expect(title.length, path).toBeLessThanOrEqual(65);
    expect(description.length, path).toBeGreaterThanOrEqual(70);
    expect(description.length, path).toBeLessThanOrEqual(160);
  }
});
