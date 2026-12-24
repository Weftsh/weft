// Steps for removing a branch's preview from the list of deployments (specs/features/dashboard/deployments.feature,
// decision 0258): the branch typed first behind `Confirm`, then rows that say who removed them and offer nothing more.

import { expect, type Locator, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { onScreen, startConfirming, staysShutUntilTyped, typeAndConfirm } from "./confirm.ts";
import { asOperator, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

const VERB = "Remove preview";
const rows = (page: Page) => page.getByRole("list", { name: "Deployments" }).getByRole("listitem");
const offers = (at: Page | Locator) => at.getByRole("button", { name: /^Remove preview / });
const dialog = (page: Page) => page.getByRole("alertdialog");

Given("the production branch of {string} becomes {string}", async ({ request }, name: string, branch: string) => {
  await asOperator(request, "PUT", `/v1/projects/${name}`, { production_branch: branch });
});

When("I start removing the preview of {string}", async ({ page }, branch: string) => {
  await startConfirming(page, VERB, branch);
});

Then("the dialog asks {string}", async ({ page }, question: string) => {
  await expect(dialog(page).getByRole("heading", { name: question, exact: true })).toBeVisible();
});

Then("removing the preview stays shut until {string} is typed", async ({ page }, branch: string) => {
  await staysShutUntilTyped(page, VERB, branch, VERB);
});

When("I type {string} and remove the preview", async ({ page }, branch: string) => {
  await typeAndConfirm(page, VERB, branch, VERB);
});

When("I type {string} and am refused", async ({ page }, branch: string) => {
  await typedFor(page, branch).fill(branch);
  await dialog(page).getByRole("button", { name: VERB }).click();
  await expect(dialog(page).getByRole("alert")).toBeVisible();
  await expect.poll(() => onScreen(page)).toBe(true);
});

const typedFor = (page: Page, branch: string) => dialog(page).getByLabel(`Type ${branch} to confirm`);

When("I type {string} to confirm {string}", async ({ page }, text: string, branch: string) => {
  await typedFor(page, branch).fill(text);
});

Then("the dialog still has {string} typed to confirm {string}", async ({ page }, text: string, branch: string) => {
  await expect(typedFor(page, branch)).toHaveValue(text);
});

// The page behind an open dialog is hidden from a screen reader, so the rows are looked for as hidden ones.
Then("the newest deployment has the preview's address and its button, behind the dialog", async ({ page }) => {
  const list = page.getByRole("list", { name: "Deployments", includeHidden: true });
  const offered = (at: Locator) => at.getByRole("button", { name: /^Remove preview /, includeHidden: true });
  await expect(offered(list.getByRole("listitem", { includeHidden: true }).first())).toHaveCount(1);
  await expect(offered(list)).toHaveCount(1);
});

When("I cancel", async ({ page }) => {
  await dialog(page).getByRole("button", { name: "Cancel" }).click();
  await expect(dialog(page)).toHaveCount(0);
});

Then("the button that removes the preview of {string} has the focus", async ({ page }, branch: string) => {
  await expect(page.getByRole("button", { name: `${VERB} ${branch}`, exact: true })).toBeFocused();
});

Then("only the newest deployment offers to remove its preview", async ({ page }) => {
  await expect(offers(rows(page).first())).toBeVisible();
  await expect(offers(page)).toHaveCount(1);
});

Then("no deployment offers to remove its preview", async ({ page }) => {
  await expect(rows(page).first()).toBeVisible();
  await expect(offers(page)).toHaveCount(0);
});

async function wasRemoved(row: Locator, by: string) {
  await expect(row.getByText("Removed", { exact: true })).toBeVisible();
  await expect(row.getByText(`Removed by ${by} · `)).toBeVisible();
  await expect(row.getByRole("link").filter({ hasText: "↗" })).toHaveCount(0);
  await expect(row.getByRole("button", { name: /^(Promote|Remove preview) / })).toHaveCount(0);
}

Then(
  "the newest deployment was removed by {string}, with no address and nothing to promote",
  async ({ page }, by: string) => wasRemoved(rows(page).first(), by),
);

Then(
  "the deployment before the newest was removed by {string}, with no address and nothing to promote",
  async ({ page }, by: string) => wasRemoved(rows(page).nth(1), by),
);

Then("production is served by the oldest deployment, at production's address", async ({ page }) => {
  const oldest = rows(page).last();
  await expect(oldest.getByText("Production", { exact: true })).toBeVisible();
  await expect(oldest.getByRole("link", { name: /Open · .+ production/ })).toBeVisible();
});

Then("the newest deployment offers {string}", async ({ page }, name: string) => {
  await expect(rows(page).first().getByRole("button", { name, exact: true })).toBeVisible();
});

Then("the API says no deployment of {string} was removed", async ({ request }, name: string) => {
  const listed = (await asOperator(request, "GET", `/v1/projects/${name}/deployments`)) as { removed_at?: number }[];
  expect(listed.length).toBeGreaterThan(0);
  expect(listed.filter((d) => d.removed_at !== undefined)).toEqual([]);
});

Then("on a phone, the newest deployment's buttons stand under its text, side by side", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const row = rows(page).first();
  const [promote, remove, line] = await Promise.all([
    row.getByRole("button", { name: /^Promote / }).boundingBox(),
    offers(row).boundingBox(),
    row.locator("summary").boundingBox(),
  ]);
  if (!promote || !remove || !line) throw new Error("the row has no line to open, or not both buttons");
  expect(promote.y, "under the text").toBeGreaterThanOrEqual(line.y + line.height);
  expect(remove.y, "side by side").toBe(promote.y);
  expect(remove.x).toBeGreaterThanOrEqual(promote.x + promote.width);
});
