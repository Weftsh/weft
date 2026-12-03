// Steps for specs/features/dashboard/variables.feature: setting and removing a project's variables.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

interface EnvList {
  readonly variables: readonly { readonly name: string; readonly environments: readonly string[] }[];
}

const variables = async (request: Parameters<typeof asOperator>[0], name: string) =>
  ((await asOperator(request, "GET", `/v1/projects/${name}/env`)) as EnvList).variables;

const row = (page: Page, key: string) =>
  page.getByRole("list", { name: "Variables" }).getByRole("listitem").filter({ hasText: key });
const dialog = (page: Page) => page.getByRole("alertdialog");

Given("the team has a project {string} with a variable {string}", async ({ request }, name: string, key: string) => {
  await asOperator(request, "POST", "/v1/projects", { name, repo: "acme/vars" }, [409]);
  await asOperator(request, "PUT", `/v1/projects/${name}/env/${key}`, { value: "kept-sealed" });
});

When("I open the variables of {string} signed in as {string}", async ({ page }, name: string, login: string) => {
  await page.goto(`/project/?name=${encodeURIComponent(name)}&tab=variables`);
  await page.getByRole("link", { name: "Sign in with GitHub" }).click();
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("heading", { name: "Set a variable" })).toBeVisible();
});

When("I set {string} to {string} for production only", async ({ page }, key: string, value: string) => {
  await page.getByLabel("Name").fill(key);
  await page.getByLabel("Value").fill(value);
  await page.getByRole("checkbox", { name: "Previews" }).click();
  await page.getByRole("button", { name: "Save variable" }).click();
});

When("I start removing {string}", async ({ page }, key: string) => {
  await page.getByRole("button", { name: `Remove ${key}` }).click();
  await expect(dialog(page)).toBeVisible();
});

When("I type {string} and remove it", async ({ page }, key: string) => {
  await dialog(page).getByLabel(`Type ${key} to confirm`).fill(key);
  await dialog(page).getByRole("button", { name: `Remove ${key}` }).click();
  await expect(dialog(page)).toHaveCount(0);
});

Then("I see the variable {string} set for {string} only", async ({ page }, key: string, place: string) => {
  const found = row(page, key);
  await expect(found).toBeVisible();
  await expect(found.getByText(place, { exact: false })).toBeVisible();
  await expect(found.getByText("Previews")).toHaveCount(0);
});

Then("the page does not show {string}", async ({ page }, text: string) => {
  await expect(page.getByText(text)).toHaveCount(0);
  expect(await page.content()).not.toContain(text);
});

Then("the API has {string} on {string} for production only", async ({ request }, key: string, name: string) => {
  const found = (await variables(request, name)).find((v) => v.name === key);
  expect(found?.environments).toEqual(["production"]);
});

Then("the API has no variable {string} on {string}", async ({ request }, key: string, name: string) => {
  expect((await variables(request, name)).map((v) => v.name)).not.toContain(key);
});

Then("removing stays shut until {string} is typed", async ({ page }, key: string) => {
  const remove = dialog(page).getByRole("button", { name: `Remove ${key}` });
  await expect(remove).toBeDisabled();
  await dialog(page).getByLabel(`Type ${key} to confirm`).fill(key.slice(0, -1));
  await expect(remove).toBeDisabled();
  await dialog(page).getByLabel(`Type ${key} to confirm`).fill(key);
  await expect(remove).toBeEnabled();
  await dialog(page).getByLabel(`Type ${key} to confirm`).fill("");
});

Then("the value field is marked secret for browser agents", async ({ page }) => {
  await expect(page.getByLabel("Value")).toHaveAttribute("data-agent-secret", "");
});

Then("removing is marked for a person to confirm", async ({ page }) => {
  const remove = dialog(page).getByRole("button", { name: /^Remove / });
  await expect(remove).toHaveAttribute("data-agent-confirm", /cannot be undone/);
});
