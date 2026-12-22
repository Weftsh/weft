// Wave 2 client-side tools (paas bill, compose→Weft, env linter, cron/healthcheck).

import { expect, type Page } from "@playwright/test";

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

When("a visitor opens the compose-to-Weft tool with preset {string} on a desktop", async ({ page }, preset: string) => {
  await page.setViewportSize(DESKTOP);
  await page.goto(`/tools/compose-to-weft?preset=${preset}`);
  await expect(page.locator("#compose-results")).toBeVisible({ timeout: 15_000 });
});

When("they open the same compose-to-Weft URL on a phone", async ({ page }) => {
  const url = page.url();
  await page.setViewportSize(PHONE);
  await page.goto(url);
  await expect(page.locator("#compose-results")).toBeVisible({ timeout: 15_000 });
});

Then("the compose results show weft projects create and a data service note", async ({ page }) => {
  await expect(page.locator("#compose-commands")).toContainText("weft projects create");
  await expect(page.locator("#compose-commands")).toContainText("--repo");
  await expect(page.locator("#compose-commands")).toContainText("weft env set");
  await expect(page.locator("#compose-commands")).not.toContainText("--project");
  await expect(page.locator("#compose-services")).toContainText("data");
  await expect(page.locator("#compose-platform")).toContainText("$schema");
});

When("a visitor opens the env linter on a desktop", async ({ page }) => {
  await page.setViewportSize(DESKTOP);
  await page.goto("/tools/env-linter");
  await expect(page.locator("#env-results")).toBeVisible({ timeout: 15_000 });
});

When("they open the same env linter URL on a phone", async ({ page }) => {
  const url = page.url();
  await page.setViewportSize(PHONE);
  await page.goto(url);
  await expect(page.locator("#env-results")).toBeVisible({ timeout: 15_000 });
});

Then("the env linter shows a SESSION_SECRET error and weft env set commands", async ({ page }) => {
  await expect(page.locator("#env-issues")).toContainText("SESSION_SECRET");
  await expect(page.locator("#env-commands")).toContainText("weft env set");
  await expect(page.locator("#env-commands")).not.toContainText("--project");
  const lead = await page.locator(".lead").innerText();
  expect(lead).toMatch(/ready-to-run weft env set/);
  expect(lead).not.toMatch(/readyweft|ready weftenv/i);
});

Then("the page says nothing was uploaded", async ({ page }) => {
  await expect(page.locator("#env-status")).toContainText("Nothing left this browser");
  await expect(page.locator(".privacy")).toContainText("never posts");
});

When("a visitor opens the cron healthcheck tool on a desktop", async ({ page }) => {
  await page.setViewportSize(DESKTOP);
  await page.goto("/tools/cron-healthcheck#cron=0+3+*+*+*");
  await expect(page.locator("#cron-summary")).not.toBeEmpty({ timeout: 15_000 });
});

When("they open the same cron healthcheck URL on a phone", async ({ page }) => {
  const url = page.url();
  await page.setViewportSize(PHONE);
  await page.goto(url);
  await expect(page.locator("#cron-summary")).not.toBeEmpty({ timeout: 15_000 });
});

Then("the cron summary and next runs are visible", async ({ page }) => {
  await expect(page.locator("#cron-summary")).not.toBeEmpty();
  await expect(page.locator("#cron-next li").first()).toBeVisible();
});

Then("the healthcheck curl snippet is visible", async ({ page }) => {
  await expect(page.locator("#health-curl")).toContainText("curl");
  await expect(page.locator("#health-platform")).toContainText("/health");
  await expect(page.locator("#health-platform")).toContainText("0 3 * * *");
});

When(
  "a visitor types {string} into {string} on {string}",
  async ({ page }, typed: string, field: string, at: string) => {
    await page.goto(at);
    await page.locator(field).fill(typed);
  },
);

/** The address as the page has it now: Playwright's own `page.url()` hears of a `replaceState` a moment later. */
const addressOf = (page: Page) => page.evaluate(() => location.href);

When("another visitor opens the link to that page", async ({ page }) => {
  const link = await addressOf(page);
  // By way of another page: an address that differs in its fragment alone loads nothing.
  await page.goto("about:blank");
  await page.goto(link);
});

Then("the page's {string} says {string}", async ({ page }, part: string, words: string) => {
  await expect(page.locator(part)).toContainText(words);
});

Then("the page's address holds {string} in its fragment at most", async ({ page }, typed: string) => {
  const { pathname, searchParams } = new URL(await addressOf(page));
  expect([pathname, ...searchParams.keys(), ...searchParams.values()].join("\n")).not.toContain(typed);
});

// PostHog records no click and draws no replay of what is inside `ph-no-capture` (decision 0211).
Then("everything on the page that shows {string} is kept out of analytics", async ({ page }, typed: string) => {
  const shown = await page.evaluate((words) => {
    const holds = (el: Element) =>
      [...el.childNodes].some((node) => node.nodeType === Node.TEXT_NODE && node.textContent?.includes(words)) ||
      [...el.attributes].some((attribute) => attribute.value.includes(words)) ||
      ("value" in el && String(el.value).includes(words));
    return [...document.body.querySelectorAll("*")]
      .filter((el) => holds(el))
      .map((el) => ({ el: `${el.tagName.toLowerCase()}#${el.id}`, kept: el.closest(".ph-no-capture") !== null }));
  }, typed);
  expect(shown.length, "places that show it, the field itself among them").toBeGreaterThan(0);
  expect(shown.filter(({ kept }) => !kept).map(({ el }) => el)).toEqual([]);
});
