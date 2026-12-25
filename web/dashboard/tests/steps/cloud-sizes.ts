// Steps for specs/features/dashboard/cloud-sizes.feature: the size of the servers Weft makes in a cloud account,
// against the Hetzner stand-in (tools/e2e/cloud.mjs).

import { randomBytes } from "node:crypto";

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { advanced, asOperator, test } from "./fixtures.ts";

const { When, Then } = createBdd(test);

const cloudForm = (page: Page) => page.getByRole("form", { name: "Connect a cloud account" });
/** The row of the team's Hetzner account. */
export const account = (page: Page) =>
  page.getByRole("list", { name: "Cloud accounts" }).getByRole("listitem", { name: "hetzner" });

Then("Advanced says {string}", async ({ page }, words: string) => {
  await expect(cloudForm(page).locator("summary", { hasText: /^Advanced:/ })).toContainText(words);
});

When("I fill in the region {string} and an API token, and open Advanced", async ({ page }, region: string) => {
  const form = cloudForm(page);
  await form.getByRole("textbox", { name: "Region" }).fill(region);
  await form.getByRole("textbox", { name: "API token" }).fill(randomBytes(16).toString("hex"));
  await advanced(form);
});

const formSize = (page: Page) => cloudForm(page).getByRole("combobox", { name: "Server size" });

Then("the server size choice offers {string}", async ({ page }, label: string) => {
  await expect(formSize(page).locator("option", { hasText: label })).toHaveCount(1);
  expect(await formSize(page).locator("option", { hasText: label }).textContent()).toBe(label);
});

Then("the server size choice does not offer {string}", async ({ page }, size: string) => {
  await expect(formSize(page).locator("option")).not.toHaveCount(0);
  const values = await formSize(page)
    .locator("option")
    .evaluateAll((os) => os.map((o) => (o as HTMLOptionElement).value));
  expect(values).not.toContain(size);
});

Then("the server size chosen is {string}", async ({ page }, size: string) => {
  await expect(formSize(page)).toHaveValue(size);
});

When("I choose the server size {string}", async ({ page }, size: string) => {
  await formSize(page).selectOption(size);
});

When("I connect the account", async ({ page }) => {
  await cloudForm(page).getByRole("button", { name: "Connect the account" }).click();
});

Then("the API says hetzner makes servers of {string}", async ({ request }, size: string) => {
  await expect
    .poll(async () => {
      const clouds = (await asOperator(request, "GET", "/v1/clouds")) as { provider: string; size?: string }[];
      return clouds.find((c) => c.provider === "hetzner")?.size;
    })
    .toBe(size);
});

When("I open changing the server size in hetzner", async ({ page }) => {
  await account(page).getByRole("button", { name: "Change size in hetzner" }).click();
  await expect(account(page).getByRole("combobox", { name: "Server size in hetzner" })).toBeVisible();
});

Then("the server size choice in hetzner's account offers {string}", async ({ page }, label: string) => {
  const choice = account(page).getByRole("combobox", { name: "Server size in hetzner" });
  await expect(choice.locator("option", { hasText: label })).toHaveCount(1);
});

When("I choose {string} as the server size in hetzner and save it", async ({ page }, size: string) => {
  await account(page).getByRole("combobox", { name: "Server size in hetzner" }).selectOption(size);
  await account(page).getByRole("button", { name: "Save the size" }).click();
});

When("I reload the servers", async ({ page }) => {
  await page.reload();
  await expect(account(page)).toBeVisible();
});
