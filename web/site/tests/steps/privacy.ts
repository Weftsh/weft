// What the privacy page promises (specs/features/site/pages.feature). Its numbers are held to the code's by
// `cargo xtask check` (xtask/src/privacy_page.rs).

import { sidewaysScroll } from "@weft/guardrails";
import { expect } from "@playwright/test";

import { PAGES, SITE } from "../../src/content";
import { state, Then } from "./common";

Then("each of its parts can be linked to", async ({ page }, table: { raw(): string[][] }) => {
  const parts = await page.locator("main h2").evaluateAll((all) => all.map((h) => [h.id, h.textContent?.trim()]));
  expect(parts).toEqual(table.raw());
});

Then("each of these stands beside how long it is kept", async ({ page }, table: { raw(): string[][] }) => {
  expect((await page.locator("main dt").allTextContents()).map((name) => [name.trim()])).toEqual(table.raw());
  const periods = (await page.locator("main dt + dd").allTextContents()).map((period) => period.trim());
  expect(periods).toHaveLength(table.raw().length);
  for (const period of periods) expect(period).not.toBe("");
});

Then("it says the day it was last updated", async ({ page }) => {
  await expect(page.locator("main")).toContainText(/Last updated: \d{1,2} [A-Z][a-z]+ \d{4}/);
});

Then("each address on it to write to opens a mail to it", async ({ page }) => {
  const said = (await page.locator("main").innerText()).match(/[\w.]+@[\w.]+\w/g) ?? [];
  expect(said.length).toBeGreaterThan(0);
  const mails = await page.locator("main a[href^='mailto:']").evaluateAll((all) => all.map((a) => a.outerHTML));
  expect(mails).toHaveLength(said.length);
  for (const [i, address] of said.entries()) expect(mails[i]).toContain(`href="mailto:${address}"`);
});

Then("it fits a phone of 320 pixels and one of 375, even with a longer line than any it has", async ({ page }) => {
  await page
    .locator("main dd")
    .first()
    .evaluate((dd) => (dd.textContent = "The newest 5,000,000 lines ".repeat(4)));
  await page
    .locator("main dt")
    .first()
    .evaluate((dt) => (dt.textContent = "Sign-in".repeat(12)));
  for (const width of [320, 375]) {
    await page.setViewportSize({ width, height: 844 });
    expect(await sidewaysScroll(page), `sideways at ${width}px`).toBe(0);
  }
});

Then("it links the privacy page", () => {
  expect(state.read).toContain(`](${SITE.url}${PAGES.privacy.path})`);
});
