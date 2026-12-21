// Steps for the Marketplace page (decision 0214): provision Self-Hosted Neon, link a project, read the API.

import { mkdirSync } from "node:fs";

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, test } from "./fixtures.ts";

const { When, Then } = createBdd(test);

type MarketplaceServiceView = {
  readonly name: string;
  readonly template: string;
  readonly status: string;
  readonly projects: readonly string[];
};

const card = (page: Page, name: string) => page.getByRole("region", { name, exact: true });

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

When("I provision Self-Hosted Neon as {string}", async ({ page }, name: string) => {
  const form = page.getByRole("form", { name: "Provision Self-Hosted Neon" });
  const open = page.getByRole("button", { name: "New Neon" });
  // Open from the start while the team has none; otherwise "New Neon" opens it.
  if ((await open.getAttribute("aria-expanded")) !== "true") await open.click();
  await form.getByLabel("Name").fill(name);
  await form.getByRole("button", { name: "Provision Neon" }).click();
  await expect(card(page, name)).toBeVisible();
});

Then("the marketplace service {string} is on the page", async ({ page }, name: string) => {
  await expect(card(page, name)).toBeVisible();
});

When("I link {string} to {string}", async ({ page }, project: string, service: string) => {
  const form = page.getByRole("form", { name: `Link a project to ${service}` });
  await form.getByLabel("Project").selectOption(project);
  await form.getByRole("button", { name: "Link & wire env" }).click();
  await expect(card(page, service)).toContainText(project);
});

Then("the marketplace service {string} says {string}", async ({ page }, name: string, words: string) => {
  await expect(card(page, name)).toContainText(words);
});

Then("the API says {string} is linked to {string}", async ({ request }, service: string, project: string) => {
  const view = (await asOperator(request, "GET", `/v1/marketplace/services/${service}`)) as MarketplaceServiceView;
  expect(view.projects).toContain(project);
});

Then("the list of projects leads to the marketplace", async ({ page }) => {
  const marketplace = page.getByRole("link", { name: "Marketplace", exact: true });
  await expect(marketplace).toHaveAttribute("href", "/marketplace/");
  await marketplace.click();
  await expect(page.getByRole("heading", { name: "Marketplace", level: 1 })).toBeVisible();
});

Then("the marketplace page fits desktop and phone widths", async ({ page }) => {
  const dir = "/opt/cursor/artifacts";
  mkdirSync(dir, { recursive: true });
  for (const width of [1280, 375] as const) {
    await page.setViewportSize({ width, height: width === 1280 ? 800 : 844 });
    await expect(page.getByRole("heading", { name: "Marketplace", level: 1 })).toBeVisible();
    await expect(card(page, "shop-db")).toBeVisible();
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow, `sideways scroll at ${width}px`).toBeLessThanOrEqual(0);
    await page.screenshot({ path: `${dir}/marketplace-${width}.png`, fullPage: true });
  }
});
