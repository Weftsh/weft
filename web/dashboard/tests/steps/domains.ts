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

Given(
  "putting Cloudflare in front of {string} is refused: {string}",
  async ({ page }, name: string, message: string) => {
    await page.route(`**/v1/projects/${name}/firewall/cloudflare`, (route) =>
      route.fulfill({ status: 429, json: { code: "rate_limited", message } }),
    );
  },
);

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
    const cells = row(page, domain).getByRole("table").getByRole("row").nth(1).getByRole("cell");
    await expect(cells).toHaveCount(3);
    for (const [nth, text] of [type, name, value].entries()) {
      await expect(cells.nth(nth).locator(".font-mono").first()).toHaveText(text);
    }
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

Then(
  "{string} has Copy buttons for the {string} {string} {string} record, and copying each says so",
  async ({ page, context }, domain: string, type: string, name: string, value: string) => {
    await context.grantPermissions(["clipboard-read", "clipboard-write"]);
    const table = row(page, domain).getByRole("table");
    await expect(table).toContainText(`at the DNS provider for`);
    for (const [field, text] of [
      ["name", name],
      ["value", value],
    ] as const) {
      const button = table.getByRole("button", {
        name: `Copy the ${field} of the ${type} record for ${domain}`,
        exact: true,
      });
      await button.click();
      // The status beside this button: an earlier Copy's "Copied." stays beside its own button.
      await expect(button.locator("xpath=following-sibling::*[@role='status']")).toHaveText("Copied.");
      expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(text);
    }
  },
);

Then(
  "{string} checks say DNS {string} and HTTPS {string}",
  async ({ page }, domain: string, dns: string, https: string) => {
    const checks = row(page, domain).locator(`dl[aria-label="Checks for ${domain}"]`);
    await expect(checks).toBeVisible();
    const terms = await checks.locator("dt").allTextContents();
    expect(terms).toEqual(["DNS", "HTTPS"]);
    const said = await checks.locator("dd").allTextContents();
    expect(said[0]).toContain(dns);
    expect(said[1]).toContain(https);
  },
);

Then("the domains to add say where custom domains point, with Copy buttons", async ({ page, context, request }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  const target = page.getByRole("region", { name: "Where custom domains point" });
  await expect(target).toBeVisible();
  const listed = (await asOperator(request, "GET", `/v1/projects/doms-none/domains`)) as {
    target?: { host: string; published: boolean; addresses: readonly string[] };
  };
  expect(listed.target).toBeDefined();
  const values = [...(listed.target?.published ? [listed.target.host] : []), ...(listed.target?.addresses ?? [])];
  expect(values.length).toBeGreaterThan(0);
  for (const value of values) {
    await expect(target.getByText(value, { exact: true })).toBeVisible();
  }
  await target
    .getByRole("button", { name: /^Copy the / })
    .first()
    .click();
  await expect(target.getByRole("status").filter({ hasText: "Copied." })).toHaveCount(1);
  expect(values).toContain(await page.evaluate(() => navigator.clipboard.readText()));
});
