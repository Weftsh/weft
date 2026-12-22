// The bill calculator: what a visitor runs, priced on four sides.

import { expect, type Page } from "@playwright/test";

import { DESKTOP, PHONE, Then, When } from "./common";

/** The cells of the row whose name holds `label`, as numbers: Railway, Render, Heroku, Weft. */
async function amounts(page: Page, label: string): Promise<number[]> {
  const row = page.locator("#bill-rows tr", { has: page.locator("th", { hasText: label }) });
  const cells = await row.locator("td").allInnerTexts();
  return cells.map((cell) => Number(cell.replace(/[$,]/g, "")));
}

When(
  "a visitor prices {int} apps with {string} and {string} on a desktop",
  async ({ page }, apps: number, first: string, second: string) => {
    await page.setViewportSize(DESKTOP);
    await page.goto("/tools/paas-bill-calculator");
    await expect(page.locator("#bill-verdict")).not.toBeEmpty();
    await page.getByLabel("Web apps").fill(String(apps - 1));
    await page.getByLabel("Background workers").fill("1");
    for (const name of [first, second]) await page.getByLabel(name, { exact: true }).check();
    await expect(page.locator("#bill-rows th").nth(1)).toContainText(`${apps} apps`);
  },
);

When("a visitor prices one small app with no database", async ({ page }) => {
  await page.goto("/tools/paas-bill-calculator");
  await page.getByLabel("Web apps").fill("1");
  await page.getByLabel("Background workers").fill("0");
  await page.getByLabel("Postgres", { exact: true }).uncheck();
});

When("they open the same bill on a phone", async ({ page }) => {
  await page.setViewportSize(PHONE);
  await page.reload();
});

Then("every side of the bill pays for {string} and {string}", async ({ page }, first: string, second: string) => {
  for (const name of [first, second]) {
    const paid = await amounts(page, name);
    expect(paid).toHaveLength(4);
    for (const amount of paid) expect(amount, `${name}: ${paid.join(", ")}`).toBeGreaterThan(0);
  }
});

Then("each side adds up to its total", async ({ page }) => {
  const rows = await page.locator("#bill-rows tr").count();
  const sums = [0, 0, 0, 0];
  for (let i = 0; i < rows - 1; i += 1) {
    const cells = await page.locator("#bill-rows tr").nth(i).locator("td").allInnerTexts();
    cells.forEach((cell, side) => (sums[side] = (sums[side] ?? 0) + Number(cell.replace(/[$,]/g, ""))));
  }
  expect(sums.map((sum) => sum.toFixed(2))).toEqual((await amounts(page, "A month")).map((sum) => sum.toFixed(2)));
});

Then("the page says when the prices were read and links to {string}", async ({ page }, companies: string) => {
  const said = page.locator(".tool-says", { hasText: "The prices were read on" });
  await expect(said).toContainText(/\d{1,2} [A-Z][a-z]+ 20\d\d/);
  await expect(said.getByRole("link")).toHaveText(companies.split(", "));
});

Then("the bill says Weft costs more than {string}", async ({ page }, company: string) => {
  await expect(page.locator("#bill-verdict")).toContainText(
    new RegExp(`Weft costs \\$[\\d.]+ a month more than ${company}`),
  );
});
