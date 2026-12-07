// Steps for specs/features/dashboard/alerts.feature: the Team page's Alerts tab, each change read back from the API,
// and the link the SMTP stand-in took for an address (playwright.config.ts) opened as the person it was mailed to.
// A mail's body holds a confirmation token: it is read here and never printed.

import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { expect, type APIRequestContext, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, reveal, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);
const MAIL = process.env.WEFT_TEST_MAIL ?? "";

interface Named {
  readonly address: string;
  readonly confirmed_at?: number;
}

const named = async (request: APIRequestContext, address: string) =>
  ((await asOperator(request, "GET", "/v1/alerts")) as Named[]).find((n) => n.address === address);

/** The body of the newest mail the stand-in took for `address`, decoded. */
function newestMailTo(address: string): string | undefined {
  const files = readdirSync(MAIL)
    .filter((name) => name.endsWith(".eml"))
    .sort((a, b) => Number.parseInt(b, 10) - Number.parseInt(a, 10));
  for (const name of files) {
    const raw = readFileSync(join(MAIL, name), "utf8");
    const split = raw.indexOf("\r\n\r\n");
    const head = raw.slice(0, split);
    if (!head.split("\r\n").some((line) => line.toLowerCase() === `to: ${address}`)) continue;
    const body = raw.slice(split + 4);
    return /^content-transfer-encoding: base64$/im.test(head) ? Buffer.from(body, "base64").toString("utf8") : body;
  }
  return undefined;
}

function row(page: Page, address: string) {
  return page.getByRole("list", { name: "Addresses" }).getByRole("listitem").filter({ hasText: address });
}

Given("{string} is named for the team's alerts", async ({ request }, address: string) => {
  await asOperator(request, "POST", "/v1/alerts", { address });
});

When("I name {string} for the team's alerts", async ({ page }, address: string) => {
  await reveal(page, "Add an address");
  const form = page.getByRole("form", { name: "Mail alerts to an address" });
  await form.getByLabel("Email address").fill(address);
  await form.getByRole("button", { name: "Mail a link" }).click();
});

When("I open the link mailed to {string} and press Confirm", async ({ page }, address: string) => {
  let link: string | undefined;
  await expect
    .poll(() => {
      link = newestMailTo(address)?.match(/https?:\/\/\S+\/alerts\/confirm\?token=\S+/)?.[0];
      return link !== undefined;
    })
    .toBe(true);
  await page.goto(link ?? "");
  await expect(page.getByText(address).first()).toBeVisible();
  await page.getByRole("button", { name: "Confirm" }).click();
});

When("I go back to the team's alerts", async ({ page }) => {
  await page.goto("/team/?tab=alerts");
  await expect(page.getByRole("link", { name: "Alerts", exact: true })).toHaveAttribute("aria-current", "page");
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
});

Then("the addresses list has {string} waiting", async ({ page }, address: string) => {
  await expect(row(page, address)).toContainText("waiting");
});

Then("the addresses list has {string} confirmed", async ({ page }, address: string) => {
  await expect(row(page, address)).toContainText("confirmed");
  await expect(row(page, address)).not.toContainText("waiting");
});

Then("the API lists {string} for alerts, waiting", async ({ request }, address: string) => {
  const found = await named(request, address);
  expect(found?.address).toBe(address);
  expect(found?.confirmed_at).toBeUndefined();
});

Then("the API does not list {string} for alerts", async ({ request }, address: string) => {
  expect(await named(request, address)).toBeUndefined();
});
