// Steps for specs/features/dashboard/projects.feature: the projects list, and making a project.

import { expect } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, reveal, test } from "./fixtures.ts";

const { When, Then } = createBdd(test);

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
