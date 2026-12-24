// Steps for specs/features/dashboard/project-page.feature: what a project's page shows before the project's own answer,
// which slow-reads.ts holds back.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { projectHref, TABS } from "../../src/links.ts";
import { GOOD_SHIFT, layoutShift } from "../layout-shift.ts";
import { test } from "./fixtures.ts";
import { holdBack, letCome, openComing } from "./slow-reads.ts";

const { Given, When, Then } = createBdd(test);

const tabs = (page: Page) => page.getByRole("navigation", { name: /'s pages$/ }).getByRole("link");

Given("the window is {int} pixels wide", async ({ page }, width: number) => {
  await page.setViewportSize({ width, height: 844 });
});

When(
  "I open the project {string} signed in as {string}, and it is still coming",
  async ({ page }, name: string, login: string) => {
    await openComing(page, `/project/?name=${name}`, login, `Loading ${name}…`);
  },
);

When(
  "I open the {string} tab of {string} signed in as {string}, and it is still coming",
  async ({ page }, tab: string, name: string, login: string) => {
    await openComing(page, `/project/?name=${name}&tab=${tab}`, login, `Loading ${name}…`);
  },
);

When("I move to the tab {string}", async ({ page }, tab: string) => {
  await tabs(page).filter({ hasText: tab }).click();
});

When("I follow an address that names the project {string}", async ({ page }, name: string) => {
  await page.goto(`/project/?name=${encodeURIComponent(name)}`);
});

Then("the page leads back to the projects", async ({ page }) => {
  await expect(page.getByRole("link", { name: "← Projects" })).toHaveAttribute("href", "/");
});

Then("the tabs are {string}", async ({ page }, labels: string) => {
  await expect(tabs(page)).toHaveText(labels.split(", "));
});

Then("the open tab is {string}", async ({ page }, tab: string) => {
  await expect(tabs(page).and(page.locator('[aria-current="page"]'))).toHaveText([tab]);
});

Then("one line says that {string} loads, which no screen reader is interrupted for", async ({ page }, name: string) => {
  const line = page.locator("main").locator('[aria-busy="true"]');
  await expect(line).toHaveText([`Loading ${name}…`]);
  const live = "[aria-live], [role=status], [role=alert], [role=log]";
  expect(await line.evaluate((element, regions) => element.closest(regions) !== null, live)).toBe(false);
});

Then("the page shows neither the name {string} nor its tabs", async ({ page }, name: string) => {
  await expect(page.getByRole("heading", { name })).toHaveCount(0);
  await expect(tabs(page)).toHaveCount(0);
});

Then("the line under the name takes at least {int} line(s)", async ({ page }, lines: number) => {
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
  const line = page.getByRole("heading", { level: 1 }).locator("xpath=following-sibling::p");
  // The least a line of it takes: 20 pixels of small text.
  expect(await line.evaluate((element) => element.getBoundingClientRect().height)).toBeGreaterThanOrEqual(20 * lines);
});

Then("nothing on the page has jumped since it was first drawn", async ({ page }) => {
  expect(await layoutShift(page)).toBeLessThanOrEqual(GOOD_SHIFT);
});

// Each tab by its address, as a link or a reload opens it; every one measured, so a failure names all that jump.
Then("no tab of {string} jumps when the project comes late", async ({ page }, name: string) => {
  const shifts: Record<string, number> = {};
  for (const { id } of TABS) {
    await holdBack(page, "project");
    await page.goto(projectHref(name, id));
    await expect(page.getByText(`Loading ${name}…`)).toBeVisible();
    await letCome(page, "project");
    await expect(page.getByText(`Loading ${name}…`)).toHaveCount(0);
    await expect(page.locator('main [aria-busy="true"]')).toHaveCount(0);
    shifts[id] = await layoutShift(page, 200);
  }
  const jumped = Object.entries(shifts).filter(([, shift]) => shift > GOOD_SHIFT);
  expect(jumped, `the tabs that jump, of ${JSON.stringify(shifts)}`).toEqual([]);
});
