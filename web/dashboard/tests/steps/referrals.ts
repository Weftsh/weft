// Steps for specs/features/dashboard/referrals.feature: the Team page's Referrals tab on the billed control plane.

import { expect, type Page, type Route } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

const DESKTOP = { width: 1280, height: 800 };
const PHONE = { width: 375, height: 844 };

/** The control plane that bills. */
const BILLED = process.env.WEFT_TEST_BILLED_URL ?? "";

let copiedRequest = false;

async function signedIn(page: Page, path: string, login: string): Promise<void> {
  await page.goto(`${BILLED}${path}`);
  await page.getByRole("link", { name: "Continue with GitHub" }).click();
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
}

Given("I am signed in on a control plane that bills", async ({ page }) => {
  await signedIn(page, "/team/?tab=referrals", `ref-${Date.now()}`);
});

When("I open the team's Referrals tab", async ({ page }) => {
  await page.getByRole("link", { name: "Referrals", exact: true }).click();
  await expect(page.getByRole("link", { name: "Referrals", exact: true })).toHaveAttribute("aria-current", "page");
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
});

Then("I see my referral link starting with {string}", async ({ page }, prefix: string) => {
  const link = page.locator("p.font-mono");
  await expect(link).toBeVisible();
  await expect(link).toContainText(prefix);
});

Then("I see {string}, {string} and {string}", async ({ page }, a: string, b: string, c: string) => {
  for (const label of [a, b, c]) {
    await expect(page.getByText(label, { exact: true })).toBeVisible();
  }
});

Then("the referrals heading reads at 1280px and at 375px", async ({ page }) => {
  for (const size of [DESKTOP, PHONE]) {
    await page.setViewportSize(size);
    await expect(page.getByRole("heading", { name: "Your referral link" })).toBeVisible();
  }
});

Given("the referrals copied endpoint answers", async ({ page }) => {
  copiedRequest = false;
  await page.route("**/v1/referrals/copied", async (route: Route) => {
    copiedRequest = true;
    await route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({
        code: "abcdefghjk",
        link: "https://weft.sh/r/abcdefghjk",
        signed_up: 0,
        converted: 0,
        free_months: 0,
        earned_cents: 0,
      }),
    });
  });
});

When("I copy my referral link", async ({ page }) => {
  await page.context().grantPermissions(["clipboard-write", "clipboard-read"]);
  await page.getByRole("button", { name: "Copy link" }).click();
  await expect(page.getByRole("button", { name: "Copied" })).toBeVisible();
});

Then("the referrals copied request was sent", async () => {
  // The page does not wait for this request, so the button may say "Copied" before it leaves.
  await expect.poll(() => copiedRequest).toBe(true);
});
