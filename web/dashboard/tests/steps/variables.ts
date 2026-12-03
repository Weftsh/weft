// Steps for specs/features/dashboard/variables.feature: setting and removing a project's variables.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, buildEverything, reveal, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

interface EnvList {
  readonly variables: readonly { readonly name: string; readonly environments: readonly string[] }[];
}

const variables = async (request: Parameters<typeof asOperator>[0], name: string) =>
  ((await asOperator(request, "GET", `/v1/projects/${name}/env`)) as EnvList).variables;

const row = (page: Page, key: string) =>
  page.getByRole("list", { name: "Variables" }).getByRole("listitem").filter({ hasText: key });

Given("the team has a project {string} with a variable {string}", async ({ request }, name: string, key: string) => {
  await asOperator(request, "POST", "/v1/projects", { name, repo: "acme/vars" }, [409]);
  await asOperator(request, "PUT", `/v1/projects/${name}/env/${key}`, { value: "kept-sealed" });
});

When("I set {string} to {string} for production only", async ({ page }, key: string, value: string) => {
  await reveal(page, "Set a variable");
  await page.getByLabel("Name").fill(key);
  await page.getByLabel("Value").fill(value);
  await page.getByRole("checkbox", { name: "Previews" }).click();
  await page.getByRole("button", { name: "Save variable" }).click();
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

Then("the value field is marked secret for browser agents", async ({ page }) => {
  await reveal(page, "Set a variable");
  await expect(page.getByLabel("Value")).toHaveAttribute("data-agent-secret", "");
});

When("{string} deploys {string} again, and it is built", async ({ request }, name: string, branch: string) => {
  await asOperator(request, "POST", `/v1/projects/${name}/deployments`, { branch });
  await buildEverything(request);
});

Then("the variable {string} says {string}", async ({ page }, key: string, words: string) => {
  await expect(row(page, key).getByText(words)).toBeVisible();
});

Then("the variable {string} no longer says {string}", async ({ page }, key: string, words: string) => {
  await expect(row(page, key)).toBeVisible();
  await expect(row(page, key).getByText(words)).toHaveCount(0);
});
