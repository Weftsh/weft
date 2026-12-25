// Steps for specs/features/dashboard/first-draw.feature: what a page draws while the API answers nothing, or all but who
// is signed in, and what it never draws. The answers are held back as in `kept.ts`.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { ENTRY } from "../../src/kept-draw.ts";
import { GOOD_SHIFT, layoutShift } from "../layout-shift.ts";
import { test } from "./fixtures.ts";
import { asksWho, slowOf } from "./kept.ts";

const { When, Then } = createBdd(test);

const SIZES = [
  { width: 375, height: 844 },
  { width: 1280, height: 800 },
];

const header = (page: Page) => page.getByRole("banner");
const links = (page: Page) => header(page).getByRole("navigation", { name: "Main" }).getByRole("link");
const signOut = (page: Page) => header(page).getByRole("button", { name: "Sign out" });
const title = (page: Page, name: string) => page.getByRole("heading", { name, level: 1, exact: true });
const errors = (page: Page) => page.getByRole("alert").filter({ hasText: /\S/ });
const loads = (page: Page) => page.getByRole("status").filter({ hasText: "Loading…" });

/** What was ever on the page since it was opened, though it is gone: an error, or the dashboard's links. */
const EVER = "__weftEver";
const SEEN = { error: '[role="alert"]', links: 'nav[aria-label="Main"]' };

const ever = (page: Page) =>
  page.evaluate((at) => (window as unknown as Record<string, Record<string, string>>)[at]!, EVER);

When("the browser keeps no answers", async ({ context }) => {
  await context.addInitScript((entry) => localStorage.removeItem(entry), ENTRY);
});

/** Where each thing in the header stood at each width before an answer had come. */
const stood = new WeakMap<Page, unknown>();
async function places(page: Page): Promise<unknown[]> {
  const found: unknown[] = [];
  for (const size of SIZES) {
    await page.setViewportSize(size);
    for (const part of [...(await links(page).all()), signOut(page)]) found.push(await part.boundingBox());
  }
  return found;
}

When("I open {string} anew", async ({ page }, path: string) => {
  await page.addInitScript(
    ([at, seen]) => {
      const found: Record<string, string> = {};
      Object.assign(window, { [at]: found });
      new MutationObserver(() => {
        for (const [what, where] of Object.entries(seen)) {
          const there = document.querySelector(where)?.textContent;
          if (there) found[what] = there;
        }
      }).observe(document, { childList: true, subtree: true, characterData: true });
    },
    [EVER, SEEN] as const,
  );
  await page.goto(path);
  await asksWho(page);
});

Then(
  "the page has its header, the title {string} and the button {string}, and nothing of who I am",
  async ({ page }, name: string, button: string) => {
    await expect(links(page)).toHaveText(["Projects", "Servers", "Marketplace", "Team"]);
    await expect(signOut(page)).toBeVisible();
    await expect(title(page, name)).toBeVisible();
    if (button) await expect(page.getByRole("main").getByRole("button", { name: button, exact: true })).toBeVisible();
    await expect(page.locator("body")).not.toContainText("octocat");
    stood.set(page, await places(page));
  },
);

Then("a screen reader alone is told that it loads", async ({ page }) => {
  await expect(loads(page)).toHaveCount(1);
  const box = await loads(page).boundingBox();
  expect(box && box.width * box.height, "square pixels it is drawn on").toBeLessThanOrEqual(1);
  expect(await page.locator('[aria-busy="true"]').count(), "what says that it waits").toBeGreaterThan(0);
});

Then("nothing says any more that it loads", async ({ page }) => {
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
  await expect(loads(page)).toHaveCount(0);
});

Then("the header names {string}", async ({ page }, login: string) => {
  await expect(header(page).getByText(login, { exact: true })).toBeVisible();
});

Then("the header names {string}, and nothing in it has moved", async ({ page }, login: string) => {
  await expect(header(page).getByText(login, { exact: true })).toBeVisible();
  expect(await places(page)).toEqual(stood.get(page));
});

/** Lets what the page asked for and `which` names come, and all it asks for after that. */
async function answer(page: Page, which: (path: string) => boolean): Promise<void> {
  const { waiting } = slowOf(page);
  for (const route of [...waiting].filter((held) => which(new URL(held.request().url()).pathname))) {
    waiting.splice(waiting.indexOf(route), 1);
    await route.fallback();
    await (await route.request().response())?.finished();
  }
  // Drawn, and seen by whoever looks for what must not be.
  await page.waitForTimeout(300);
}

const who = (path: string) => path === "/v1/me";
const rest = (path: string) => !who(path);

When("everything answers but who I am", async ({ page }) => {
  await answer(page, rest);
});

When(/^(who I am|all but that) answers, and then the rest$/, async ({ page }, first: string) => {
  await answer(page, first === "who I am" ? who : rest);
  const slow = slowOf(page);
  slow.letGo = true;
  await answer(page, () => true);
});

When("the servers are refused, saying {string}", async ({ page }, message: string) => {
  const { waiting } = slowOf(page);
  const at = waiting.findIndex((route) => route.request().url().endsWith("/v1/servers"));
  const [route] = waiting.splice(at, 1);
  await route!.fulfill({ status: 500, json: { code: "internal", message } });
  await page.waitForTimeout(300);
});

Then("no error is on the page", async ({ page }) => {
  await expect(title(page, "Servers")).toBeVisible();
  await expect(errors(page)).toHaveCount(0);
});

Then("no error was ever on the page", async ({ page }) => {
  expect((await ever(page)).error).toBeUndefined();
});

Then("the dashboard's header was never drawn", async ({ page }) => {
  expect((await ever(page)).links).toBeUndefined();
});

Then("nothing has jumped since the page was opened", async ({ page }) => {
  expect(await layoutShift(page)).toBeLessThanOrEqual(GOOD_SHIFT);
});

const nameField = (page: Page) => page.getByRole("form", { name: "New project" }).getByLabel("Name", { exact: true });

When("I press {string} and type {string} as its name", async ({ page }, button: string, name: string) => {
  await page.getByRole("button", { name: button, exact: true }).click();
  await nameField(page).fill(name);
});

Then("the {string} form is open, with {string} as its name", async ({ page }, button: string, name: string) => {
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
  await expect(page.getByRole("button", { name: button, exact: true })).toHaveAttribute("aria-expanded", "true");
  await expect(nameField(page)).toHaveValue(name);
});

Then("the page has its title {string}", async ({ page }, name: string) => {
  await expect(title(page, name)).toBeVisible();
});

Then("the page has its title {string} alone", async ({ page }, name: string) => {
  await expect(title(page, name)).toBeVisible();
  await expect(page.getByRole("main").locator("p, a, button").filter({ hasNotText: "Loading…" })).toHaveCount(0);
});
