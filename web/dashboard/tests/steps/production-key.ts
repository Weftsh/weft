// Steps for the production key's line in specs/features/dashboard/settings.feature (decision 0187): rotated behind
// `Confirm`, the project's name typed first, and read back from the API.

import { expect } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { staysShutUntilTyped, startConfirming, typeAndConfirm } from "./confirm.ts";
import { asOperator, test } from "./fixtures.ts";

const { When, Then } = createBdd(test);

When("I start rotating the production key of {string}", async ({ page }, name: string) => {
  await startConfirming(page, "Rotate", name);
});

Then("rotating stays shut until {string} is typed", async ({ page }, name: string) => {
  await staysShutUntilTyped(page, "Rotate", name);
});

Then("rotating is marked for a person to confirm", async ({ page }) => {
  const rotate = page.getByRole("alertdialog").getByRole("button", { name: /^Rotate / });
  await expect(rotate).toHaveAttribute("data-agent-confirm", /WEFT_TOKEN/);
});

When("I type {string} and rotate its production key", async ({ page }, name: string) => {
  await typeAndConfirm(page, "Rotate", name);
});

Then(
  "the API says the production key of {string} was rotated once, by {string}",
  async ({ request }, name: string, by: string) => {
    const key = await asOperator(request, "GET", `/v1/projects/${name}/app-key`);
    expect(key).toMatchObject({ project: name, rotations: 1, rotated_by: by });
  },
);
