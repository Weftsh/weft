// What the terms and support pages promise (specs/features/site/pages.feature) beside what they share with the privacy
// page, whose steps are in privacy.ts.

import { sidewaysScroll } from "@weft/guardrails";
import { expect } from "@playwright/test";

import { SITE } from "../../src/content";
import { state, Then } from "./common";

Then("it says no day it was last updated", async ({ page }) => {
  await expect(page.locator("main")).not.toContainText("Last updated");
});

// A full stop or a comma after an address ends the sentence, not the address.
Then("each web address on it is a link to exactly that address", async ({ page }) => {
  const said = (await page.locator("main").innerText()).match(/https:\/\/\S*[^\s.,]/g) ?? [];
  expect(said.length).toBeGreaterThan(0);
  const links = page.locator("main a[href^='http']");
  expect(await links.evaluateAll((all) => all.map((a) => a.getAttribute("href")))).toEqual(said);
  expect((await links.allTextContents()).map((text) => text.trim())).toEqual(said);
});

Then("it fits a phone of 320 pixels and one of 375", async ({ page }) => {
  for (const width of [320, 375]) {
    await page.setViewportSize({ width, height: 844 });
    expect(await sidewaysScroll(page), `sideways at ${width}px`).toBe(0);
  }
});

Then("what it says the plan costs is what {string} says", async ({ page }, pricing: string) => {
  const costs = /\$(\d+) a month with (\d+) servers, and \$(\d+) a month for each server more/g;
  const said = [...(await page.locator("main").innerText()).matchAll(costs)].map((amounts) => amounts.slice(1));
  await page.goto(pricing);
  const plan = await page.locator("article[aria-labelledby='plan-hosted']").innerText();
  const priced = /\$(\d+)\s*\/month[^]*Includes (\d+) servers\. \$(\d+) a month for each extra server/
    .exec(plan)
    ?.slice(1);
  expect(priced, `${pricing} says what the hosted plan costs`).toHaveLength(3);
  expect(said, "in short, and under Paying").toEqual([priced, priced]);
});

Then("it links the site's page {string}", ({}, path: string) => {
  expect(state.read).toContain(`](${SITE.url}${path})`);
});
