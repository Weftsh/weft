// Steps for specs/features/dashboard/moving-around.feature: the line over a page that still shows its last answers.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { test } from "./fixtures.ts";
import { row } from "./servers.ts";

const { When, Then } = createBdd(test);

const SAYS = "Showing this page as it was";
const HOUR_MS = 3_600_000;
const WIDTH = { width: 1280, height: 800 };
const PHONE = { width: 375, height: 844 };

/** The line as it is seen; a screen reader has its words from the status beside it. */
const line = (page: Page) => page.locator("main > div[aria-hidden]");
const told = (page: Page) => page.getByRole("main").getByRole("status").filter({ hasText: SAYS });

/** Where the page's title and its list stood before the line could come. */
const stood = new WeakMap<Page, readonly number[]>();

async function whereAll(page: Page): Promise<readonly number[]> {
  await page.setViewportSize(WIDTH);
  const parts = [page.getByRole("heading", { level: 1 }), page.getByRole("list", { name: "Servers" })];
  return Promise.all(parts.map((part) => part.evaluate((at) => at.getBoundingClientRect().top + window.scrollY)));
}

async function goToProjects(page: Page, passMs: number): Promise<void> {
  await page.getByRole("link", { name: "Projects", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Projects", level: 1 })).toBeVisible();
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
  await page.clock.fastForward(passMs);
}

When("I go to the projects, and {int} hours pass", ({ page }, hours: number) => goToProjects(page, hours * HOUR_MS));

When("I go to the projects, and {int} seconds pass", ({ page }, seconds: number) => goToProjects(page, seconds * 1000));

When("I go back to the servers", async ({ page }) => {
  await page.getByRole("link", { name: "Servers", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Servers", level: 1 })).toBeVisible();
});

Then("the page lists the server {string}", async ({ page }, server: string) => {
  await expect(row(page, server)).toBeVisible();
  stood.set(page, await whereAll(page));
});

Then("I am told that the page is as it was {string}, and nothing on it has moved", async ({ page }, ago: string) => {
  const words = `${SAYS} ${ago}. Catching up…`;
  await expect(line(page)).toHaveText(words);
  await expect(told(page)).toHaveText(words);
  expect(await whereAll(page)).toEqual(stood.get(page));
});

Then(
  "on a phone, that line is one line, also with {string} and {string}",
  async ({ page }, one: string, other: string) => {
    await page.setViewportSize(PHONE);
    // What the page itself wrote is put back: React goes on from it.
    const sizes = await line(page).evaluate(
      (drawn, ages) => {
        const text = drawn.firstChild as Text;
        const was = text.data;
        const range = document.createRange();
        range.selectNodeContents(drawn);
        const found = ["", ...ages].map((age) => {
          text.data = age ? `Showing this page as it was ${age}. Catching up…` : was;
          const { right, bottom } = range.getBoundingClientRect();
          return { lines: range.getClientRects().length, right, bottom };
        });
        text.data = was;
        const title = document.querySelector("main h1")?.getBoundingClientRect().top ?? 0;
        return found.map((size) => ({ ...size, title }));
      },
      [one, other],
    );
    for (const { lines, right, bottom, title } of sizes) {
      expect(lines).toBe(1);
      expect(right).toBeLessThanOrEqual(PHONE.width - 16);
      expect(bottom).toBeLessThanOrEqual(title);
    }
  },
);

Then("I am not told that the page is as it was, and nothing on it has moved", async ({ page }) => {
  await expect(page.getByText(SAYS)).toHaveCount(0);
  expect(await whereAll(page)).toEqual(stood.get(page));
});
