// Steps for specs/features/dashboard/projects.feature: a project with a verified custom domain is shown at that
// domain, in the projects list, in its page's header and on its production deployment, never at its free
// `<project>-<scope>.weft.…` host (decision 0195).

import { expect, type Locator, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, test } from "./fixtures.ts";

const { Given, Then } = createBdd(test);

Given("DNS answers {string} with production's address", async ({ request }, domain: string) => {
  const target = (await asOperator(request, "GET", `/v1/projects/${domain.split(".")[0]}/domains`)) as {
    target?: { addresses: readonly string[] };
  };
  const address = target.target?.addresses[0];
  expect(address, "production runs on a server").toBeTruthy();
  const made = await request.post(`${process.env.WEFT_TEST_DNS}/_stand-in/records`, {
    data: { name: domain, a: [address] },
  });
  expect(made.status()).toBe(200);
});

const row = (page: Page, name: string) =>
  page
    .getByRole("list", { name: "Projects" })
    .getByRole("listitem")
    .filter({ has: page.getByRole("link", { name, exact: true }) });

async function links(where: Locator, href: string, shown: string) {
  const link = where.getByRole("link").filter({ hasText: `${shown} ↗` });
  await expect(link).toBeVisible();
  await expect(link).toHaveAttribute("href", href);
}

Then(
  "the project {string} links to {string} showing {string}",
  async ({ page }, name: string, href: string, shown: string) => {
    await links(row(page, name), href, shown);
  },
);

Then("the project {string} does not show {string}", async ({ page }, name: string, text: string) => {
  await expect(row(page, name)).toBeVisible();
  await expect(row(page, name)).not.toContainText(text);
  await expect(row(page, name).locator(`a[href*="${text}"]`)).toHaveCount(0);
});

Then("the API shows {string} at {string}", async ({ request }, name: string, url: string) => {
  const project = (await asOperator(request, "GET", `/v1/projects/${name}`)) as {
    url: string;
    production?: { url: string };
  };
  expect(project.url).toBe(url);
  expect(project.production?.url).toBe(url);
  const uptime = (await asOperator(request, "GET", `/v1/projects/${name}/uptime`)) as { url?: string };
  if (uptime.url !== undefined) expect(uptime.url).toBe(`${url}/`);
});

Then("the project header links to {string} showing {string}", async ({ page }, href: string, shown: string) => {
  await links(page.getByRole("heading", { level: 1 }).locator(".."), href, shown);
});

Then("the production deployment links to {string} showing {string}", async ({ page }, href: string, shown: string) => {
  const production = page
    .getByRole("listitem")
    .filter({ has: page.getByText("Production", { exact: true }) })
    .first();
  await links(production, href, shown);
});

Then("the project page does not show {string}", async ({ page }, text: string) => {
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  await expect(page.locator("main")).not.toContainText(text);
  await expect(page.locator(`a[href*="${text}"]`)).toHaveCount(0);
});

Then("the custom domain links fit desktop and phone widths", async ({ page }) => {
  for (const width of [1280, 375]) {
    await page.setViewportSize({ width, height: 800 });
    await expect(page.getByRole("link").filter({ hasText: "domshop.example ↗" }).first()).toBeVisible();
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow, `sideways scroll at ${width}px`).toBeLessThanOrEqual(0);
  }
  await page.goto("/");
  for (const width of [1280, 375]) {
    await page.setViewportSize({ width, height: 800 });
    await expect(page.getByRole("link").filter({ hasText: "domshop.example ↗" })).toBeVisible();
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow, `sideways scroll at ${width}px`).toBeLessThanOrEqual(0);
  }
});
