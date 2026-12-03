// Steps for removing anything behind `Confirm` (a variable, a domain): its name typed before it goes, and the
// button marked for a person when a browser agent drives the page.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { test } from "./fixtures.ts";

const { When, Then } = createBdd(test);

const dialog = (page: Page) => page.getByRole("alertdialog");

When("I start removing {string}", async ({ page }, subject: string) => {
  await page.getByRole("button", { name: `Remove ${subject}` }).click();
  await expect(dialog(page)).toBeVisible();
});

When("I type {string} and remove it", async ({ page }, subject: string) => {
  await dialog(page).getByLabel(`Type ${subject} to confirm`).fill(subject);
  await dialog(page).getByRole("button", { name: `Remove ${subject}` }).click();
  await expect(dialog(page)).toHaveCount(0);
});

Then("removing stays shut until {string} is typed", async ({ page }, subject: string) => {
  const remove = dialog(page).getByRole("button", { name: `Remove ${subject}` });
  const typed = dialog(page).getByLabel(`Type ${subject} to confirm`);
  await expect(remove).toBeDisabled();
  await typed.fill(subject.slice(0, -1));
  await expect(remove).toBeDisabled();
  await typed.fill(subject);
  await expect(remove).toBeEnabled();
  await typed.fill("");
});

Then("removing is marked for a person to confirm", async ({ page }) => {
  const remove = dialog(page).getByRole("button", { name: /^Remove / });
  await expect(remove).toHaveAttribute("data-agent-confirm", /\w/);
});
