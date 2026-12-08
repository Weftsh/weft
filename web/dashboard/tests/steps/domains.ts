// Steps for specs/features/dashboard/domains.feature: adding and removing a project's custom domains.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, reveal, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

interface DomainList {
  readonly domains: readonly {
    readonly domain: string;
    readonly records?: readonly { readonly type: string; readonly name: string; readonly value: string }[];
  }[];
}

const row = (page: Page, domain: string) =>
  page.getByRole("list", { name: "Domains" }).getByRole("listitem", { name: domain, exact: true });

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

Then(
  "{string} says to make the record {string} {string} {string}, as the API does for {string}",
  async ({ page, request }, domain: string, type: string, name: string, value: string, project: string) => {
    await expect(row(page, domain).getByRole("row").nth(1).getByRole("cell")).toHaveText([type, name, value]);
    const listed = (await asOperator(request, "GET", `/v1/projects/${project}/domains`)) as DomainList;
    expect(listed.domains.find((d) => d.domain === domain)?.records).toEqual([
      expect.objectContaining({ type, name, value }),
    ]);
  },
);

Then("{string} says {string}", async ({ page }, domain: string, words: string) => {
  await expect(row(page, domain)).toContainText(words);
});

Given("DNS points {string} at {string}", async ({ request }, domain: string, name: string) => {
  // The DNS stand-in the control plane checks domains against (decision 0098), as the domain's own provider answers.
  const made = await request.post(`${process.env.WEFT_TEST_DNS}/_stand-in/records`, {
    data: { name: domain, cname: name },
  });
  expect(made.status()).toBe(200);
});

Given("DNS answers {string} with the address {string}", async ({ request }, domain: string, address: string) => {
  const made = await request.post(`${process.env.WEFT_TEST_DNS}/_stand-in/records`, {
    data: { name: domain, a: [address] },
  });
  expect(made.status()).toBe(200);
});

Then("{string} stands {string} and says {string}", async ({ page }, domain: string, badge: string, words: string) => {
  await expect(row(page, domain).getByText(badge, { exact: true })).toBeVisible();
  await expect(row(page, domain)).toContainText(words);
});
