// Steps for specs/features/dashboard/plan.feature: the Team page's Plan tab, on the second control plane, which bills
// through the Stripe stand-in (playwright.config.ts). Each scenario there signs in as someone new, whose team open
// sign-up makes, so its plan starts from nothing. Paying and cancelling are done on the stand-in's own pages.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

/** The control plane that bills. */
const BILLED = process.env.WEFT_TEST_BILLED_URL ?? "";

async function signedIn(page: Page, path: string, login: string): Promise<void> {
  await page.goto(`${BILLED}${path}`);
  await page.getByRole("link", { name: "Continue with GitHub" }).click();
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
}

/** The Plan tab is the open one, and has read the plan. */
async function onThePlan(page: Page): Promise<void> {
  await expect(page.getByRole("link", { name: "Plan", exact: true })).toHaveAttribute("aria-current", "page");
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
}

/** Pays at the stand-in's checkout page, which sends the person back to the Plan tab. */
async function addACardAndPay(page: Page): Promise<void> {
  await page.getByRole("button", { name: "Add a card" }).click();
  await expect(page.getByRole("heading", { name: "Weft plan" })).toBeVisible();
  await page.getByRole("button", { name: "Pay" }).click();
  await onThePlan(page);
}

Then("the team's tabs are {string}", async ({ page }, tabs: string) => {
  const row = page.getByRole("navigation", { name: "The team's pages" });
  await expect(row.getByRole("link")).toHaveText(tabs.split(", "));
});

When("I open the plan where the control plane bills, signed in as {string}", async ({ page }, login: string) => {
  await signedIn(page, "/team/?tab=plan", login);
  await onThePlan(page);
});

When("I open the servers where the control plane bills, signed in as {string}", async ({ page }, login: string) => {
  await signedIn(page, "/servers/", login);
});

When("I add a card and pay at Stripe", async ({ page }) => {
  await addACardAndPay(page);
});

Given("{string} is on a plan where the control plane bills", async ({ page }, login: string) => {
  await signedIn(page, "/team/?tab=plan", login);
  await addACardAndPay(page);
  await expect(page.getByText("On: 1 server, $5.00 a month")).toBeVisible();
});

When("I cancel the plan in Stripe's portal", async ({ page }) => {
  await page.getByRole("button", { name: "Manage at Stripe" }).click();
  await expect(page.getByRole("heading", { name: "Your plan" })).toBeVisible();
  await page.getByRole("button", { name: "Cancel plan" }).click();
  await onThePlan(page);
});

Then("the plan offers {string}", async ({ page }, action: string) => {
  await expect(page.getByRole("button", { name: action })).toBeVisible();
});

// The checkout the person came back from wrote it, before Stripe's own event: the page read Stripe's word at once.
Then("the team's activity says Stripe put the plan on, once", async ({ page }) => {
  await page.getByRole("link", { name: "Activity", exact: true }).click();
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
  const entries = page.getByRole("listitem").filter({ hasText: "stripe plan on: 1 server, $5.00 a month" });
  await expect(entries).toHaveCount(1);
});

When("I follow {string} beside it", async ({ page }, link: string) => {
  await page.getByRole("alert").getByRole("link", { name: link }).click();
});

Then("the Plan tab is open, saying {string}", async ({ page }, text: string) => {
  await onThePlan(page);
  await expect(page.getByText(text)).toBeVisible();
});

When("I start checkout with promo code {string}", async ({ page }, code: string) => {
  await page.getByLabel("Promo code").fill(code);
  await page.getByRole("button", { name: "Add a card" }).click();
});

Then("Stripe asks for a card at checkout", async ({ page }) => {
  await expect(page.getByRole("heading", { name: "Weft plan" })).toBeVisible();
  await expect(page.getByText("card 4242 4242 4242 4242.")).toBeVisible();
});

Then("Stripe skips asking for a card at checkout", async ({ page }) => {
  await expect(page.getByRole("heading", { name: "Weft plan" })).toBeVisible();
  await expect(page.getByText("no card required ($0 forever).")).toBeVisible();
});

When("I go back to Weft from Stripe", async ({ page }) => {
  await page.getByRole("link", { name: "Back to Weft" }).click();
  await onThePlan(page);
});

When("I finish checkout at Stripe", async ({ page }) => {
  await page.getByRole("button", { name: "Pay" }).click();
  await onThePlan(page);
});

When("I apply the promotion code {string} in Stripe's portal", async ({ page }, code: string) => {
  await page.getByRole("button", { name: "Manage at Stripe" }).click();
  await expect(page.getByRole("heading", { name: "Your plan" })).toBeVisible();
  await page.getByLabel("Promotion code").fill(code);
  await page.getByRole("button", { name: "Apply promotion code" }).click();
  await onThePlan(page);
});

When("I remove the discount in Stripe's portal", async ({ page }) => {
  await page.getByRole("button", { name: "Manage at Stripe" }).click();
  await expect(page.getByRole("heading", { name: "Your plan" })).toBeVisible();
  await page.getByRole("button", { name: "Remove discount" }).click();
  await onThePlan(page);
});

// The heading as a person reads it at each width: the discounted price and the discount, whole and in view.
Then("the plan heading reads {string} at 1280px and at 375px", async ({ page }, text: string) => {
  for (const size of [
    { width: 1280, height: 800 },
    { width: 375, height: 844 },
  ]) {
    await page.setViewportSize(size);
    const heading = page.locator("#plan-heading");
    await expect(heading, "at " + size.width + "px").toHaveText(text);
    await expect(heading, "at " + size.width + "px").toBeInViewport({ ratio: 1 });
    const clipped = await heading.evaluate((el) => el.scrollWidth - el.clientWidth);
    expect(clipped, "the heading is clipped at " + size.width + "px").toBeLessThanOrEqual(0);
  }
  await page.setViewportSize({ width: 1280, height: 800 });
});
