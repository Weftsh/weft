// Steps for specs/features/dashboard/edge.feature: the team's edge address on the Servers page, under the cloud
// accounts that clouds.ts connects to the Hetzner stand-in.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, test } from "./fixtures.ts";

const { When, Then } = createBdd(test);

const edge = (page: Page) => page.getByRole("region", { name: "Edge address" });

Then("the edge address says {string}", async ({ page }, words: string) => {
  await expect(edge(page).getByText(words, { exact: true })).toBeVisible();
});

Then("the edge address offers {string}", async ({ page }, name: string) => {
  await expect(edge(page).getByRole("button", { name, exact: true })).toBeEnabled();
});

When("I click {string} in the edge address", async ({ page }, name: string) => {
  await edge(page).getByRole("button", { name, exact: true }).click();
});

Then("the API says the team has no edge", async ({ request }) => {
  const shown = (await asOperator(request, "GET", "/v1/edge")) as { edge?: unknown };
  expect(shown.edge).toBeUndefined();
});
