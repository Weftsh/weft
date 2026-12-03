// Steps for specs/features/dashboard/projects.feature: the projects list, what each row says, and making a project.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, reveal, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

const row = (page: Page, name: string) =>
  page
    .getByRole("list", { name: "Projects" })
    .getByRole("listitem")
    .filter({ has: page.getByRole("link", { name, exact: true }) });

Given("{string} is building {string}", async ({ request }, name: string, branch: string) => {
  await asOperator(request, "POST", `/v1/projects/${name}/deployments`, { branch });
});

When("I make a project {string} from {string}", async ({ page }, name: string, repo: string) => {
  await reveal(page, "New project");
  await page.getByLabel("Name").fill(name);
  await page.getByLabel("GitHub repository").fill(repo);
  await page.getByRole("button", { name: "Make project" }).click();
});

Then("I see the project {string}", async ({ page }, name: string) => {
  const list = page.getByRole("list", { name: "Projects" });
  await expect(list.getByText(name, { exact: true })).toBeVisible();
});

const names = async (request: Parameters<typeof asOperator>[0]) =>
  ((await asOperator(request, "GET", "/v1/projects")) as { name: string }[]).map((p) => p.name);

Then("the API lists the project {string}", async ({ request }, name: string) => {
  expect(await names(request)).toContain(name);
});

Then("the API does not list the project {string}", async ({ request }, name: string) => {
  expect(await names(request)).not.toContain(name);
});

Then("the project {string} says {string}", async ({ page }, name: string, text: string) => {
  await expect(row(page, name)).toContainText(text);
});

// The list reads itself again while a build is under way: nobody reloads the page.
Then("the project {string} no longer says {string}", async ({ page }, name: string, text: string) => {
  await expect(row(page, name)).not.toContainText(text, { timeout: 10_000 });
});
