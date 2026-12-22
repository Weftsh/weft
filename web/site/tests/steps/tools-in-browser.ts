// Wave 2 client-side tools (paas bill, compose→Weft, env linter, cron/healthcheck).

import { expect } from "@playwright/test";

import { DESKTOP, PHONE, Then, When } from "./common";

When("a visitor opens the PaaS bill calculator on a desktop", async ({ page }) => {
  await page.setViewportSize(DESKTOP);
  await page.goto("/tools/paas-bill-calculator?web_services=2&workers=1&team_seats=3");
  await expect(page.locator("#paas-compare")).toBeVisible({ timeout: 15_000 });
});

When("they open the same PaaS bill calculator URL on a phone", async ({ page }) => {
  const url = page.url();
  await page.setViewportSize(PHONE);
  await page.goto(url);
  await expect(page.locator("#paas-compare")).toBeVisible({ timeout: 15_000 });
});

Then("the PaaS comparison shows Railway Render Heroku and Weft totals", async ({ page }) => {
  await expect(page.locator("#paas-compare")).toBeVisible();
  await expect(page.locator("#railway-total")).not.toHaveText("$0");
  await expect(page.locator("#render-total")).not.toHaveText("$0");
  await expect(page.locator("#heroku-total")).not.toHaveText("$0");
  await expect(page.locator("#weft-total")).not.toHaveText("$0");
  await expect(page.locator("#paas-savings")).toBeVisible();
  const savingsText = (await page.locator(".savings-line").innerText()).replace(/\s+/g, " ").trim();
  expect(savingsText).toMatch(/\$[\d,.]+ saved \/ month vs (Railway|Render|Heroku)/);
  expect(savingsText).not.toMatch(/\$[\d,.]+saved/);
  expect(savingsText).not.toMatch(/vs (railway|render|heroku)\b/);
});

