// Steps for specs/features/dashboard/deployments.feature: a project's page, deploying, promoting and rolling back.
// "A server" is the steps playing an agent through the agent API (`buildEverything`).

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, buildEverything, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

const rows = (page: Page) => page.getByRole("list", { name: "Deployments" }).getByRole("listitem");
const newest = (page: Page) => rows(page).first();
const beforeNewest = (page: Page) => rows(page).nth(1);
const production = (row: ReturnType<typeof newest>) => row.getByText("Production", { exact: true });

interface DeploymentView {
  readonly production: boolean;
  readonly rolled_back?: boolean;
}

const deployments = async (request: Parameters<typeof asOperator>[0], name: string) =>
  (await asOperator(request, "GET", `/v1/projects/${name}/deployments`)) as DeploymentView[];

Given("{string} has two ready deployments of {string}", async ({ request }, name: string, branch: string) => {
  for (let i = 0; i < 2; i += 1) {
    await asOperator(request, "POST", `/v1/projects/${name}/deployments`, { branch });
    await buildEverything(request);
  }
});

When("I open the project {string}", async ({ page }, name: string) => {
  await page.getByRole("list", { name: "Projects" }).getByRole("link", { name, exact: true }).click();
});

When("I deploy the branch {string}", async ({ page }, branch: string) => {
  await page.getByLabel("Branch").fill(branch);
  await page.getByRole("button", { name: "Deploy", exact: true }).click();
});

When("a server builds every waiting deployment", async ({ request }) => {
  expect(await buildEverything(request)).toBeGreaterThan(0);
});

When("I roll back production", async ({ page }) => {
  await page.getByRole("button", { name: "Roll back" }).click();
});

When("I promote the newest deployment", async ({ page }) => {
  await newest(page).getByRole("button", { name: "Promote" }).click();
});

Then("I see the heading {string}", async ({ page }, text: string) => {
  await expect(page.getByRole("heading", { level: 1, name: text, exact: true })).toBeVisible();
});

Then("the newest deployment is of {string} and {string}", async ({ page }, branch: string, status: string) => {
  await expect(newest(page)).toContainText(branch);
  await expect(newest(page).getByText(status, { exact: false }).first()).toBeVisible();
});

Then("the newest deployment serves production", async ({ page }) => {
  await expect(production(newest(page))).toBeVisible();
  await expect(production(beforeNewest(page))).toHaveCount(0);
});

Then("the deployment before the newest serves production", async ({ page }) => {
  await expect(production(beforeNewest(page))).toBeVisible();
  await expect(production(newest(page))).toHaveCount(0);
});

Then("the API says {string} was rolled back", async ({ request }, name: string) => {
  const serving = (await deployments(request, name)).find((d) => d.production);
  expect(serving?.rolled_back).toBe(true);
});

Then("the API lists no deployments of {string}", async ({ request }, name: string) => {
  expect(await deployments(request, name)).toEqual([]);
});

Then("every control that moves production is marked for a person to confirm", async ({ page }) => {
  const moves = page.getByRole("button", { name: /^(Promote|Roll back)$/ });
  await expect(moves.first()).toBeVisible();
  expect(await moves.count()).toBeGreaterThanOrEqual(2);
  for (const control of await moves.all()) {
    await expect(control).toHaveAttribute("data-agent-confirm", /production/);
  }
});
