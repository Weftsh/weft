// Steps for a private project in the dashboard (decision 0167): its address is the name its networks reach it at,
// shown as words where a public project's link would be, it has no domains, and the API says whether it is private.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, test } from "./fixtures.ts";

const { Given, Then } = createBdd(test);

const newest = (page: Page) => page.getByRole("list", { name: "Deployments" }).getByRole("listitem").first();

Given("{string} is private", async ({ request }, name: string) => {
  await asOperator(request, "PUT", `/v1/projects/${name}/access/private`, { private: "on" });
});

Then(
  "the page shows {string} marked {string}, and links to no address",
  async ({ page }, address: string, mark: string) => {
    const header = page.getByRole("heading", { level: 1 }).locator("..");
    await expect(header.getByText(address, { exact: true })).toBeVisible();
    await expect(header.getByText(mark, { exact: true })).toBeVisible();
    await expect(page.locator(`a[href*="${new URL(address).host}"]`)).toHaveCount(0);
  },
);

Then("the newest deployment shows {string} as words, and no link", async ({ page }, address: string) => {
  await expect(newest(page).getByText(address, { exact: true })).toBeVisible();
  await expect(newest(page).getByRole("link")).toHaveCount(0);
});

Then("the API says {string} is private", async ({ request }, name: string) => {
  const access = (await asOperator(request, "GET", `/v1/projects/${name}/access`)) as { private?: boolean };
  expect(access.private).toBe(true);
});

Then("the API says {string} is public", async ({ request }, name: string) => {
  const access = (await asOperator(request, "GET", `/v1/projects/${name}/access`)) as { private?: boolean };
  expect(access.private ?? false).toBe(false);
});

// Its tab has loaded (its heading is up): a control counted then is one the tab would have shown.
Then("nothing offers to add a domain", async ({ page }) => {
  await expect(page.getByRole("heading", { name: "Domains", exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: /add a domain/i })).toHaveCount(0);
  await expect(page.getByRole("form", { name: /domain/i })).toHaveCount(0);
});
