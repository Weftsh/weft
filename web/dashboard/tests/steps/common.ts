// Steps every dashboard feature shares: opening it, signing in and out through the GitHub stand-in, reading the
// page, and the checks every page passes (axe at desktop and phone widths, nothing scrolling sideways).

import AxeBuilder from "@axe-core/playwright";
import { expect } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

const DESKTOP = { width: 1280, height: 800 };
const PHONE = { width: 390, height: 844 };

Given("octocat is a member of the team", async ({ request }) => {
  await asOperator(request, "POST", "/v1/members", { login: "octocat" });
});

Given("the team has a project {string} from {string}", async ({ request }, name: string, repo: string) => {
  await asOperator(request, "POST", "/v1/projects", { name, repo }, [409]);
});

// "I open the variables of …": a project's page at one tab, signed in through the GitHub stand-in, once the tab
// has read what it shows.
When("I open the {word} of {string} signed in as {string}", async ({ page }, tab: string, name: string, login: string) => {
  await page.goto(`/project/?name=${encodeURIComponent(name)}&tab=${tab}`);
  await page.getByRole("link", { name: "Sign in with GitHub" }).click();
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
  const label = tab.charAt(0).toUpperCase() + tab.slice(1);
  await expect(page.getByRole("link", { name: label, exact: true })).toHaveAttribute("aria-current", "page");
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
});

When("I open the dashboard", async ({ page }) => {
  await page.goto("/");
});

When("I sign in with GitHub as {string}", async ({ page }, login: string) => {
  await page.getByRole("link", { name: "Sign in with GitHub" }).click();
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
});

When("I open the project {string} signed in as {string}", async ({ page }, name: string, login: string) => {
  await page.goto(`/project/?name=${encodeURIComponent(name)}`);
  await page.getByRole("link", { name: "Sign in with GitHub" }).click();
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
});

When("I sign out", async ({ page }) => {
  await page.getByRole("button", { name: "Sign out" }).click();
});

Then("I see {string}", async ({ page }, text: string) => {
  await expect(page.getByText(text).first()).toBeVisible();
});

Then("the refusal shows {string} as code, as the API wrote it between backticks", async ({ page }, text: string) => {
  const refusal = page.getByRole("alert").filter({ hasText: text });
  await expect(refusal.locator("code", { hasText: text })).toBeVisible();
  await expect(refusal).not.toContainText("`");
});

Then("axe finds nothing wrong at desktop and phone widths", async ({ page }) => {
  for (const size of [DESKTOP, PHONE]) {
    await page.setViewportSize(size);
    const { violations } = await new AxeBuilder({ page }).analyze();
    const found = violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`);
    expect(found, `at ${size.width}px`).toEqual([]);
  }
});

Then("nothing scrolls sideways on a phone", async ({ page }) => {
  await page.setViewportSize(PHONE);
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  expect(overflow).toBeLessThanOrEqual(0);
});
