// Steps for specs/features/dashboard/settings.feature: a project's root directory, set on the page and read back
// from the API. The field opens from its line on the tab first.

import { expect } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, reveal, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

const rootOf = async (request: Parameters<typeof asOperator>[0], name: string) =>
  ((await asOperator(request, "GET", `/v1/projects/${name}`)) as { root_directory?: string }).root_directory;

Given("the team has a project {string} from {string} in {string}", async ({ request }, name: string, repo: string, root: string) => {
  await asOperator(request, "POST", "/v1/projects", { name, repo, root_directory: root }, [409]);
});

When("I set the root directory to {string}", async ({ page }, root: string) => {
  await reveal(page, "Change the root directory");
  const form = page.getByRole("form", { name: "Root directory" });
  await form.getByRole("textbox", { name: "Root directory" }).fill(root);
  await form.getByRole("button", { name: "Save" }).click();
});

Then("the root directory field holds {string}", async ({ page }, root: string) => {
  await reveal(page, "Change the root directory");
  await expect(page.getByRole("textbox", { name: "Root directory" })).toHaveValue(root);
});

Then("the API says {string} lives in {string}", async ({ request }, name: string, root: string) => {
  expect(await rootOf(request, name)).toBe(root);
});

Then("the API says {string} lives at the repository's root", async ({ request }, name: string) => {
  expect(await rootOf(request, name)).toBeUndefined();
});

Then("the page's header says {string}", async ({ page }, words: string) => {
  await expect(page.locator("main p").first()).toContainText(words);
});
