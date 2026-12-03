// Steps for specs/features/dashboard/access.feature: a project's Access tab, who its previews let in, production's
// sign-in, and share links. Who may open previews and the share link form open from their rows first.

import { expect } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, reveal, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

interface AccessView {
  readonly allowed: readonly string[];
  readonly protect_production: boolean;
}

const access = async (request: Parameters<typeof asOperator>[0], name: string) =>
  (await asOperator(request, "GET", `/v1/projects/${name}/access`)) as AccessView;

Given("the team has a project {string} that lets in {string}", async ({ request }, name: string, who: string) => {
  await asOperator(request, "POST", "/v1/projects", { name, repo: "acme/gate" }, [409]);
  await asOperator(request, "POST", `/v1/projects/${name}/access/allow`, { who });
});

When("I let in {string}", async ({ page }, who: string) => {
  await reveal(page, "Change who may open previews");
  const form = page.getByRole("form", { name: "Let someone in" });
  await form.getByRole("textbox", { name: "Who" }).fill(who);
  await form.getByRole("button", { name: "Let in" }).click();
});

When("I stop letting in {string}", async ({ page }, who: string) => {
  await reveal(page, "Change who may open previews");
  await page.getByRole("button", { name: `Stop letting in ${who}` }).click();
});

When("I press {string}", async ({ page }, name: string) => {
  await page.getByRole("button", { name, exact: true }).click();
});

When("I make a share link for {string} lasting {string} days", async ({ page }, branch: string, days: string) => {
  await reveal(page, "Share a preview");
  const form = page.getByRole("form", { name: "Make a share link" });
  await form.getByRole("textbox", { name: "Branch" }).fill(branch);
  await form.getByRole("textbox", { name: "Days" }).fill(days);
  await form.getByRole("button", { name: "Make a link" }).click();
});

Then("the page no longer lists {string}", async ({ page }, who: string) => {
  await expect(page.getByRole("list", { name: "Let in" }).getByText(who, { exact: true })).toHaveCount(0);
});

Then("the API lets {string} into {string}", async ({ request }, who: string, name: string) => {
  expect((await access(request, name)).allowed).toContain(who);
});

Then("the API does not let {string} into {string}", async ({ request }, who: string, name: string) => {
  expect((await access(request, name)).allowed).not.toContain(who);
});

Then("the button {string} is marked for a person to confirm", async ({ page }, name: string) => {
  await expect(page.getByRole("button", { name, exact: true })).toHaveAttribute("data-agent-confirm", /\w/);
});

Then("the API says production of {string} asks for sign-in", async ({ request }, name: string) => {
  expect((await access(request, name)).protect_production).toBe(true);
});

Then("the link opens the preview of {string} of {string}", async ({ page }, branch: string, name: string) => {
  const text = await page.getByRole("form", { name: "Make a share link" }).locator("pre").innerText();
  const url = new URL(text.trim());
  expect(url.hostname.startsWith(`${branch.replaceAll("/", "-")}--${name}.`), url.hostname).toBe(true);
  expect(url.pathname).toBe("/.weft/share");
  expect(url.searchParams.get("link")).toMatch(/^[0-9a-f]+\.[0-9a-f]+$/);
});
