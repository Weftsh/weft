// The .env checker: a file pasted, what is said of it and the commands it becomes, with every request the page makes
// written down to see that none carries it.

import { expect, type Page } from "@playwright/test";

import { DESKTOP, PHONE, Then, When } from "./common";

let file = "";
let asked: string[] = [];

async function paste(page: Page, size: typeof DESKTOP): Promise<void> {
  await page.setViewportSize(size);
  await page.goto("/tools/env-linter");
  await expect(page.locator("#env-commands")).not.toBeEmpty();
  await page.locator("#env-source").fill(file);
}

When("a visitor pastes into the .env checker on a desktop:", async ({ page }, text: string) => {
  file = text;
  asked = [];
  page.on("request", (request) => asked.push(`${request.url()} ${request.postData() ?? ""}`));
  await paste(page, DESKTOP);
});

When("they paste the same .env on a phone", async ({ page }) => {
  await paste(page, PHONE);
});

Then("the .env checker says {string} of {string}", async ({ page }, words: string, name: string) => {
  const head = page.locator("#env-findings dt", { hasText: `, ${name}` });
  await expect(head.locator("+ dd")).toContainText(words);
});

Then("its commands set {string} and hold none of {string}", async ({ page }, set: string, none: string) => {
  const commands = await page.locator("#env-commands").innerText();
  const names = [...commands.matchAll(/weft env set \S+ (\S+)/g)].map(([, name]) => name);
  expect(names).toEqual(set.split(", "));
  for (const left of none.split(", ")) expect(commands).not.toContain(left);
});

Then("neither the page's address nor any request holds {string}", async ({ page }, value: string) => {
  expect(page.url()).not.toContain(value);
  expect(asked.length).toBeGreaterThan(0);
  expect(asked.filter((request) => request.includes(value))).toEqual([]);
});
