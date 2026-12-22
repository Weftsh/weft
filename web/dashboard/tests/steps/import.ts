// Steps for specs/features/dashboard/import.feature: importing a project from Vercel on the Projects page, against
// the Vercel stand-in (tools/e2e/vercel.mjs) the browser tests' control plane is pointed at.

import { randomBytes } from "node:crypto";

import { expect, type APIRequestContext, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { advanced, asOperator, reveal, test } from "./fixtures.ts";

const { When, Then } = createBdd(test);

// A token the stand-in takes, fresh each import; one that starts with `bad-` it refuses.
let token = "";

async function importFromVercel(page: Page, project: string, into: string, secret: string): Promise<void> {
  token = secret;
  await reveal(page, "New project");
  const instead = page.getByRole("button", { name: "Import from Vercel instead" });
  const form = page.getByRole("form", { name: "Import from Vercel" });
  // The form opens on a GitHub repository, or on Vercel when a refusal left it there; either waits for its code,
  // which a busy machine may still be fetching when the button is pressed.
  await expect(instead.or(form).first()).toBeVisible();
  if (await instead.isVisible()) await instead.click();
  await form.getByRole("textbox", { name: "Vercel project" }).fill(project);
  await form.getByRole("textbox", { name: "Vercel token" }).fill(secret);
  await advanced(form);
  await form.getByRole("textbox", { name: "Weft project" }).fill(into);
  await form.getByRole("button", { name: "Import" }).click();
  await expect(form.getByRole("status").or(form.getByRole("alert"))).toBeVisible();
}

const fresh = () => randomBytes(16).toString("hex");

When("I import {string} from Vercel", async ({ page }, project: string) => {
  await importFromVercel(page, project, "", fresh());
});

When("I import {string} from Vercel into {string}", async ({ page }, project: string, into: string) => {
  await importFromVercel(page, project, into, fresh());
});

When(
  "I import {string} from Vercel into {string} with a token Vercel refuses",
  async ({ page }, project: string, into: string) => {
    await importFromVercel(page, project, into, `bad-${fresh()}`);
  },
);

const variables = async (request: APIRequestContext, name: string) =>
  ((await asOperator(request, "GET", `/v1/projects/${name}/env`)) as { variables: { name: string }[] }).variables.map(
    (v) => v.name,
  );

Then(
  "the API has {string} from {string} with the variable {string} and the domain {string}",
  async ({ request }, name: string, repo: string, variable: string, domain: string) => {
    expect(((await asOperator(request, "GET", `/v1/projects/${name}`)) as { repo: string }).repo).toBe(repo);
    expect(await variables(request, name)).toContain(variable);
    const domains = (await asOperator(request, "GET", `/v1/projects/${name}/domains`)) as {
      domains: { domain: string }[];
    };
    expect(domains.domains.map((d) => d.domain)).toContain(domain);
  },
);

Then("the API has the variable {string} on {string}", async ({ request }, variable: string, name: string) => {
  expect(await variables(request, name)).toContain(variable);
});

Then("the import names {string} among what it did not carry over", async ({ page }, what: string) => {
  await expect(page.getByRole("list", { name: "Not carried over" })).toContainText(what);
});

Then("the page does not show the Vercel token", async ({ page }) => {
  await expect(page.getByText(token)).toHaveCount(0);
  await expect(page.getByRole("textbox", { name: "Vercel token" })).toHaveValue("");
});

Then("the Vercel token field is marked secret for a browser agent", async ({ page }) => {
  await expect(page.getByRole("textbox", { name: "Vercel token" })).toHaveAttribute("data-agent-secret", /.*/);
});

Then("the API says {string} builds with the command {string}", async ({ request }, name: string, command: string) => {
  const project = (await asOperator(request, "GET", `/v1/projects/${name}`)) as { build?: { build_command?: string } };
  expect(project.build?.build_command).toBe(command);
});

Then("the switch from Vercel says {string}", async ({ page }, words: string) => {
  await expect(page.getByRole("list", { name: "The switch from Vercel" })).toContainText(words);
});
