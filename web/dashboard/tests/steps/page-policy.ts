// Steps for specs/features/dashboard/page-policy.feature: a script put into the page after it was served, as an
// injection would, is refused by the page's policy (decision 0120).

import { expect } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { test } from "./fixtures.ts";

const { When, Then } = createBdd(test);

When("a script is slipped into the page", async ({ page, policy }) => {
  policy.slipped = true;
  await page.evaluate(() => {
    const script = document.createElement("script");
    script.textContent = "document.documentElement.dataset.slipped = 'ran'";
    document.body.append(script);
  });
});

Then("the script does not run", async ({ page }) => {
  expect(await page.evaluate(() => document.documentElement.dataset.slipped)).toBeUndefined();
});

Then("the browser says the page's policy refused it", async ({ policy }) => {
  await expect.poll(() => policy.said.some((said) => said.includes("inline script"))).toBe(true);
});
