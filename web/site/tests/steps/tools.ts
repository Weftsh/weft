// Tools scenarios (specs/features/site/tools.feature): calculator API, URL restore, PNG receipt.

import { expect } from "@playwright/test";

import { DESKTOP, PHONE, Then, When, state } from "./common";

When("an agent posts to {string} with:", async ({ request }, path: string, table: { rawTable: string[][] }) => {
  const body: Record<string, number> = {};
  for (const [key, value] of table.rawTable) {
    body[key] = Number(value);
  }
  const answer = await request.post(path, { data: body });
  state.read = JSON.stringify({
    status: answer.status(),
    body: await answer.json(),
  });
});

Then("the answer is JSON with Weft cheaper than Vercel and source {string}", async ({}, source: string) => {
  const { status, body } = JSON.parse(state.read) as {
    status: number;
    body: {
      source: string;
      vercel: { total_usd: number };
      weft: { total_usd: number };
      savings: { monthly_usd: number; annual_usd: number; percent: number };
    };
  };
  expect(status).toBe(200);
  expect(body.source).toBe(source);
  expect(body.weft.total_usd).toBeLessThan(body.vercel.total_usd);
  expect(body.savings.monthly_usd).toBe(body.vercel.total_usd - body.weft.total_usd);
  expect(body.savings.annual_usd).toBeCloseTo(body.savings.monthly_usd * 12, 2);
  expect(body.savings.percent).toBeGreaterThan(0);
});

Then("the answer is HTTP {int} with a schema hint for {string}", async ({}, status: number, field: string) => {
  const parsed = JSON.parse(state.read) as {
    status: number;
    body: { schema?: { properties?: Record<string, unknown> }; fields?: Record<string, string>; error?: string };
  };
  expect(parsed.status).toBe(status);
  expect(parsed.body.schema?.properties?.[field]).toBeTruthy();
  expect(parsed.body.error).toBeTruthy();
});

When(
  "a visitor opens the Vercel calculator with seats {int} and bandwidth {int} on a desktop",
  async ({ page }, seats: number, bandwidth: number) => {
    await page.setViewportSize(DESKTOP);
    await page.goto(`/tools/vercel-calculator?team_seats=${seats}&monthly_bandwidth_gb=${bandwidth}`);
    await expect(page.locator("#calc-compare")).toBeVisible({ timeout: 15_000 });
  },
);

Then("the form shows seats {int} and bandwidth {int}", async ({ page }, seats: number, bandwidth: number) => {
  await expect(page.locator('input[name="team_seats"]')).toHaveValue(String(seats));
  await expect(page.locator('input[name="monthly_bandwidth_gb"]')).toHaveValue(String(bandwidth));
});

Then("the comparison shows monthly savings", async ({ page }) => {
  await expect(page.locator("#calc-savings")).toBeVisible();
  const text = await page.locator("#savings-monthly").innerText();
  expect(text).toMatch(/\$/);
  await expect(page.locator("#vercel-total")).not.toHaveText("$0");
  await expect(page.locator("#weft-total")).not.toHaveText("$0");
});

Then("downloading the PNG receipt yields an image", async ({ page }) => {
  const downloadPromise = page.waitForEvent("download");
  await page.locator("#download-receipt").click();
  const download = await downloadPromise;
  expect(download.suggestedFilename()).toBe("weft-vercel-savings.png");
  const stream = await download.createReadStream();
  expect(stream).toBeTruthy();
  const chunks: Buffer[] = [];
  for await (const chunk of stream!) chunks.push(Buffer.from(chunk));
  const bytes = Buffer.concat(chunks);
  expect(bytes.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]))).toBe(true);
});

When("they open the same calculator URL on a phone", async ({ page }) => {
  const url = page.url();
  await page.setViewportSize(PHONE);
  await page.goto(url);
  await expect(page.locator("#calc-compare")).toBeVisible({ timeout: 15_000 });
});

Then("the page fits without scrolling sideways", async ({ page }) => {
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  expect(overflow).toBeLessThanOrEqual(1);
});

Then("the page links to {string}", async ({ page }, href: string) => {
  await expect(page.locator(`a[href="${href}"]`).first()).toBeVisible();
});

Then("the page mentions {string}", async ({ page }, text: string) => {
  await expect(page.getByText(text)).toBeVisible();
});

Then("it documents {string}", async ({}, snippet: string) => {
  expect(state.read).toContain(snippet);
});

Then("it says Weft is {string} with {string} for each extra server", async ({}, base: string, extra: string) => {
  expect(state.read).toContain(base);
  expect(state.read).toContain(extra);
});
