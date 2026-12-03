// Steps for specs/features/dashboard/domains.feature: adding and removing a project's custom domains.

import { expect } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, reveal, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

interface DomainList {
  readonly domains: readonly { readonly domain: string }[];
}

const domains = async (request: Parameters<typeof asOperator>[0], name: string) =>
  ((await asOperator(request, "GET", `/v1/projects/${name}/domains`)) as DomainList).domains.map((d) => d.domain);

Given("the team has a project {string} with the domain {string}", async ({ request }, name: string, domain: string) => {
  await asOperator(request, "POST", "/v1/projects", { name, repo: "acme/doms" }, [409]);
  await asOperator(request, "POST", `/v1/projects/${name}/domains`, { domain }, [409]);
});

When("I add the domain {string}", async ({ page }, domain: string) => {
  await reveal(page, "Add a domain");
  await page.getByRole("textbox", { name: "Domain", exact: true }).fill(domain);
  await page.getByRole("button", { name: "Add domain", exact: true }).click();
});

Then("I see the domain {string}", async ({ page }, domain: string) => {
  await expect(page.getByRole("list", { name: "Domains" }).getByRole("link", { name: domain })).toBeVisible();
});

Then("the API has the domain {string} on {string}", async ({ request }, domain: string, name: string) => {
  expect(await domains(request, name)).toContain(domain);
});

Then("the API has no domain {string} on {string}", async ({ request }, domain: string, name: string) => {
  expect(await domains(request, name)).not.toContain(domain);
});
