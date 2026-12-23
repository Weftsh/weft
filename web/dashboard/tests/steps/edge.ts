// Steps for specs/features/dashboard/edge.feature: the team's edge address on the Servers page, under the cloud
// accounts that clouds.ts connects to the Hetzner stand-in.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

const edge = (page: Page) => page.getByRole("region", { name: "Edge address" });

Given(
  "the edge endpoint reports single-server edge {string} held by {string}",
  async ({ page }, address: string, holder: string) => {
    await page.route("**/v1/edge", (route) =>
      route.fulfill({
        json: { edge: { cloud: "hetzner", address, holder, since: 1 } },
      }),
    );
  },
);

Given(
  "the edge endpoint reports HA edge {string} held by {string} with standby {string}",
  async ({ page }, address: string, holder: string, standby: string) => {
    await page.route("**/v1/edge", (route) =>
      route.fulfill({
        json: { edge: { cloud: "hetzner", address, holder, standby, since: 1 } },
      }),
    );
  },
);

Then("the edge address says {string}", async ({ page }, words: string) => {
  await expect(edge(page).getByText(words, { exact: true })).toBeVisible();
});

Then("the edge address shows the badge {string}", async ({ page }, label: string) => {
  await expect(edge(page).getByText(label, { exact: true })).toBeVisible();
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

Then("the edge address is {string}", async ({ page }, address: string) => {
  await expect(edge(page)).toContainText(address);
});
