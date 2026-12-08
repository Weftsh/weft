// Steps for specs/features/dashboard/bypass.feature: a project's bypass tokens, made and seen once, and revoked.
// "That token" is the one the scenario made, through the page or through the API. The tokens open from their row on
// the Access tab first.

import { expect } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { staysShutUntilTyped, startConfirming, typeAndConfirm } from "./confirm.ts";
import { asOperator, reveal, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

interface Listed {
  readonly tokens: readonly { readonly id: string; readonly scope: string }[];
}

// Scenarios run one at a time (workers: 1), so the token a step made can wait here for the steps after it.
let made: { id: string; token: string } | undefined;

function thatToken(): { id: string; token: string } {
  if (!made) throw new Error("no bypass token was made in this scenario");
  return made;
}

const tokens = async (request: Parameters<typeof asOperator>[0], name: string) =>
  ((await asOperator(request, "GET", `/v1/projects/${name}/bypass-tokens`)) as Listed).tokens;

Given("the team has a project {string} with a bypass token", async ({ request }, name: string) => {
  await asOperator(request, "POST", "/v1/projects", { name, repo: "acme/ci" }, [409]);
  made = (await asOperator(request, "POST", `/v1/projects/${name}/bypass-tokens`, {})) as { id: string; token: string };
});

const manage = (page: Parameters<typeof reveal>[0]) => reveal(page, "Manage bypass tokens");

When("I make a bypass token that opens production too", async ({ page }) => {
  await manage(page);
  const form = page.getByRole("form", { name: "Make a bypass token" });
  await form.getByRole("checkbox", { name: "Open production too" }).click();
  await form.getByRole("button", { name: "Make a token" }).click();
});

When("I reload the page", async ({ page }) => {
  await page.reload();
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
});

When("I start revoking that token", async ({ page }) => {
  await manage(page);
  await startConfirming(page, "Revoke", thatToken().id);
});

When("I type that token's id and revoke it", async ({ page }) => {
  await typeAndConfirm(page, "Revoke", thatToken().id);
});

Then("the page shows the token the API made, once", async ({ page, request }) => {
  const token = (await page.getByRole("form", { name: "Make a bypass token" }).locator("pre").innerText()).trim();
  const name = new URL(page.url()).searchParams.get("name") ?? "";
  const listed = await tokens(request, name);
  expect(listed).toHaveLength(1);
  made = { id: listed[0]?.id ?? "", token };
  expect(token.length).toBeGreaterThan(20);
  await expect(page.getByText(token, { exact: true })).toHaveCount(1);
});

Then("the list has that token's id, for {string}", async ({ page }, scope: string) => {
  const row = page
    .getByRole("list", { name: "Bypass tokens" })
    .getByRole("listitem")
    .filter({ hasText: thatToken().id });
  await expect(row).toContainText(scope);
});

Then("the page does not show that token", async ({ page }) => {
  await manage(page);
  await expect(page.getByText(thatToken().id)).toBeVisible();
  await expect(page.getByText(thatToken().token)).toHaveCount(0);
});

Then("the page no longer shows the token itself", async ({ page }) => {
  await expect(page.getByText(thatToken().token)).toHaveCount(0);
});

Then("revoking stays shut until that token's id is typed", async ({ page }) => {
  await staysShutUntilTyped(page, "Revoke", thatToken().id);
});

Then("the API lists no bypass tokens on {string}", async ({ request }, name: string) => {
  expect(await tokens(request, name)).toHaveLength(0);
});
