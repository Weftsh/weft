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

/** Goes to the page called `name` and lets time pass there, once what this page and that one read has come. */
async function goTo(page: Page, name: string, passMs: number): Promise<void> {
  const quiet = () => expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
  await quiet();
  await page.getByRole("link", { name, exact: true }).click();
  await expect(page.getByRole("heading", { name, level: 1 })).toBeVisible();
  await quiet();
  await page.clock.fastForward(passMs);
}

// The marketplace reads nothing that the servers show, so what they are opened on again is as old as the scenario says.
When("I go to the marketplace, and {int} hours pass", ({ page }, hours: number) =>
  goTo(page, "Marketplace", hours * HOUR_MS),
);

When("I go to the marketplace, and {int} seconds pass", ({ page }, seconds: number) =>
  goTo(page, "Marketplace", seconds * 1000),
);

When("I go to the servers, and {int} hours pass", ({ page }, hours: number) => goTo(page, "Servers", hours * HOUR_MS));

When("I go to the projects, and {int} hours pass", ({ page }, hours: number) =>
  goTo(page, "Projects", hours * HOUR_MS),
);

When("I go to the projects, and {int} seconds pass", async ({ page }, seconds: number) => {
  const read = page.waitForResponse((answer) => new URL(answer.url()).pathname === "/v1/servers");
  await goTo(page, "Projects", 0);
  await (await read).finished();
  await page.clock.fastForward(seconds * 1000);
});

When("I open its variables, and {int} seconds pass once they have come", async ({ page }, seconds: number) => {
  const read = page.waitForResponse((answer) => new URL(answer.url()).pathname.endsWith("/env"));
  await page.getByRole("link", { name: "Variables", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Variables", exact: true })).toBeVisible();
  await (await read).finished();
  await page.clock.fastForward(seconds * 1000);
});

When("I go to the marketplace, whose catalog is still coming", async ({ page }) => {
  await page.getByRole("link", { name: "Marketplace", exact: true }).click();
  await expect(page.getByText("Loading catalog…")).toBeVisible();
});

When("I go back to the servers", async ({ page }) => {
  await page.getByRole("link", { name: "Servers", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Servers", level: 1 })).toBeVisible();
});

Then("the page lists the server {string}", async ({ page }, server: string) => {
  await expect(row(page, server)).toBeVisible();
  stood.set(page, await whereAll(page));
});

Then("I am told that the page is as it was {string}", async ({ page }, ago: string) => {
  await expect(line(page)).toHaveText(`${SAYS} ${ago}. Catching up…`);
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

Then("I am not told that the page is as it was", async ({ page }) => {
  await expect(page.getByText(SAYS)).toHaveCount(0);
});
