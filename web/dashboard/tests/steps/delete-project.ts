// Steps for deleting a project from its Settings tab (specs/features/dashboard/settings.feature, decision 0193):
// its name typed first behind `Confirm`, then the list of projects, which says it was deleted.

import { expect } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { startConfirming, typeAndConfirm } from "./confirm.ts";
import { asOperator, test } from "./fixtures.ts";

const { When, Then } = createBdd(test);

When("I start deleting the project {string}", async ({ page }, name: string) => {
  await startConfirming(page, "Delete", name);
});

When("I type {string} and delete the project", async ({ page }, name: string) => {
  await typeAndConfirm(page, "Delete", name);
});

Then("the API no longer has a project {string}", async ({ request }, name: string) => {
  await expect
    .poll(async () => {
      try {
        await asOperator(request, "GET", `/v1/projects/${name}`);
        return "still there";
      } catch {
        return "gone";
      }
    })
    .toBe("gone");
});
