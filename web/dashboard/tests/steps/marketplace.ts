// Steps for the Marketplace page (decision 0214): browse the catalog while Self-Hosted Neon is Coming soon.

import { mkdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { expect } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { test } from "./fixtures.ts";

const { When, Then } = createBdd(test);

function screenshotDir(): string {
  return process.env.WEFT_SCREENSHOT_DIR ?? join(tmpdir(), "weft-dashboard-screenshots");
}

When("I open the marketplace signed in as {string}", async ({ page }, login: string) => {
  await page.goto("/marketplace/");
  await page.getByRole("link", { name: "Continue with GitHub" }).click();
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("heading", { name: "Marketplace", level: 1 })).toBeVisible();
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
});

When("I open the dashboard signed in as {string}", async ({ page }, login: string) => {
  await page.goto("/");
  await page.getByRole("link", { name: "Continue with GitHub" }).click();
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("heading", { name: "Projects", level: 1 })).toBeVisible();
});

Then("the list of projects leads to the marketplace", async ({ page }) => {
  const marketplace = page.getByRole("link", { name: "Marketplace", exact: true });
  await expect(marketplace).toHaveAttribute("href", "/marketplace/");
  await marketplace.click();
  await expect(page.getByRole("heading", { name: "Marketplace", level: 1 })).toBeVisible();
});

Then("the marketplace page fits desktop and phone widths", async ({ page }) => {
  const dir = screenshotDir();
  mkdirSync(dir, { recursive: true });
  for (const width of [1280, 375] as const) {
    await page.setViewportSize({ width, height: width === 1280 ? 800 : 844 });
    await expect(page.getByRole("heading", { name: "Marketplace", level: 1 })).toBeVisible();
    await expect(page.getByText("Self-Hosted Neon", { exact: false }).first()).toBeVisible();
    await expect(page.getByRole("heading", { name: "Coming soon", level: 2 })).toBeVisible();
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow, `sideways scroll at ${width}px`).toBeLessThanOrEqual(0);
    await page.screenshot({ path: join(dir, `marketplace-${width}.png`), fullPage: true });
  }
});
