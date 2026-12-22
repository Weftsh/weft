// The compose converter: a file pasted, and what the page makes of it. Nothing here asks a server.

import { expect, type Page } from "@playwright/test";

import { DESKTOP, PHONE, Then, When } from "./common";

let file = "";
let asked: string[] = [];

async function paste(page: Page, size: typeof DESKTOP, text: string): Promise<void> {
  await page.setViewportSize(size);
  await page.goto("/tools/compose-to-weft");
  await expect(page.locator("#compose-commands")).not.toBeEmpty();
  await page.locator("#compose-source").fill(text);
}

When("a visitor pastes into the compose converter on a desktop:", async ({ page }, text: string) => {
  file = text;
  await paste(page, DESKTOP, file);
});

When("they paste the same file on a phone", async ({ page }) => {
  await paste(page, PHONE, file);
});

Then("the commands in one paste are:", async ({ page }, commands: string) => {
  await expect(page.locator("#compose-commands")).toHaveText(commands, { useInnerText: true });
});

Then("the file to commit starts the app with {string}", async ({ page }, program: string) => {
  await expect(page.locator("#compose-files pre")).toContainText(`CMD ["${program}"`);
});

Then("{string} stays where it is", async ({ page }, service: string) => {
  const name = page.locator("#compose-services dt", { hasText: service });
  await expect(name.locator("+ dd")).toContainText("Stays where it is");
});

When("a visitor names the repository {string} in the compose converter", async ({ page }, repo: string) => {
  asked = [];
  page.on("request", (request) => asked.push(`${request.url()} ${request.postData() ?? ""}`));
  await page.goto("/tools/compose-to-weft");
  await page.locator("#compose-repo").fill(repo);
  await expect(page.locator("#compose-commands")).toContainText(`--repo ${repo}`);
});

Then("the page's address keeps {string} in its fragment alone", async ({ page }, typed: string) => {
  const address = new URL(page.url());
  expect(new URLSearchParams(address.hash.slice(1)).get("repo")).toBe(typed);
  expect(address.search).toBe("");
  await page.reload();
  await expect(page.locator("#compose-repo")).toHaveValue(typed);
});

Then("no request carried {string}", async ({}, typed: string) => {
  expect(asked.length).toBeGreaterThan(0);
  expect(asked.filter((request) => request.includes(typed))).toEqual([]);
});

When("a visitor pastes 5 MB into the compose converter", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await page.goto("/tools/compose-to-weft");
  await page.evaluate(() => navigator.clipboard.writeText(`services:\n${"  a: {image: b}\n".repeat(330_000)}`));
  await page.locator("#compose-source").focus();
  await page.keyboard.press("Control+V");
});

Then("the compose converter says {string}", async ({ page }, words: string) => {
  await expect(page.locator("#compose-status")).toContainText(words);
  await expect(page.locator("#compose-results")).toBeHidden();
  const held = await page.locator("#compose-source").evaluate((box: HTMLTextAreaElement) => box.value.length);
  expect(held, "the browser lays out no more than the page needs to tell").toBeLessThan(270_000);
});
