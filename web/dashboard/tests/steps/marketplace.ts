// Steps for the Marketplace page: browse the catalog and Self-Hosted Neon Phase 1 preview.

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

When("I scrub the Neon restore timeline to hour {int}", async ({ page }, hour: number) => {
  const slider = page.getByRole("slider", { name: "Restore point on the preview timeline" });
  await expect(slider).toBeVisible();
  await slider.fill(String(hour));
});

Then("the list of projects leads to the marketplace", async ({ page }) => {
  const marketplace = page.getByRole("main").getByRole("link", { name: "Marketplace", exact: true });
  await expect(marketplace).toHaveAttribute("href", "/marketplace/");
  await marketplace.click();
  await expect(page.getByRole("heading", { name: "Marketplace", level: 1 })).toBeVisible();
});

Then("the main nav leads to the marketplace", async ({ page }) => {
  const marketplace = page.getByRole("navigation", { name: "Main" }).getByRole("link", {
    name: "Marketplace",
    exact: true,
  });
  await expect(marketplace).toHaveAttribute("href", "/marketplace/");
  await marketplace.click();
  await expect(page.getByRole("heading", { name: "Marketplace", level: 1 })).toBeVisible();
  await expect(marketplace).toHaveAttribute("aria-current", "page");
  await page.getByRole("navigation", { name: "Main" }).getByRole("link", { name: "Projects", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Projects", level: 1 })).toBeVisible();
});

Then("the Neon clone action is disabled", async ({ page }) => {
  await expect(page.getByRole("button", { name: /Clone at/ })).toBeDisabled();
});

Then("the marketplace page fits desktop and phone widths", async ({ page }) => {
  const dir = screenshotDir();
  mkdirSync(dir, { recursive: true });
  const navLabels = ["Projects", "Servers", "Marketplace", "Team"] as const;
  for (const [width, height] of [
    [1280, 800],
    [390, 844],
    [375, 844],
  ] as const) {
    await page.setViewportSize({ width, height });
    await expect(page.getByRole("heading", { name: "Marketplace", level: 1 })).toBeVisible();
    await expect(page.getByRole("heading", { name: "Self-Hosted Neon", level: 2 })).toBeVisible();
    await expect(page.getByRole("heading", { name: "Coming soon", level: 2 })).toBeVisible();
    await expect(
      page.getByRole("heading", { name: "Compute on your server. History in your bucket.", level: 2 }),
    ).toBeVisible();
    await expect(page.getByRole("heading", { name: "Point-in-time restore", level: 2 })).toBeVisible();

    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow, `sideways scroll at ${width}px`).toBeLessThanOrEqual(0);

    const nav = page.getByRole("navigation", { name: "Main" });
    for (const label of navLabels) {
      await expect(nav.getByRole("link", { name: label, exact: true }), `${label} visible at ${width}px`).toBeVisible();
    }
    const navOverflow = await nav.evaluate((el) => el.scrollWidth - el.clientWidth);
    expect(navOverflow, `main nav internal overflow at ${width}px`).toBeLessThanOrEqual(0);

    await page.screenshot({ path: join(dir, `marketplace-${width}.png`), fullPage: true });
  }
});
