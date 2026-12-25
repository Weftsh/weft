// Steps for specs/features/dashboard/project-page.feature: what a project's page shows before the project's own answer,
// which slow-reads.ts holds back.

import { expect, type Page, type Route } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { projectHref, type Tab, TABS } from "../../src/links.ts";
import { ENTRY } from "../../src/kept-draw.ts";
import { GOOD_SHIFT, layoutShift } from "../layout-shift.ts";
import { test } from "./fixtures.ts";
import { holdBack, letCome, openComing } from "./slow-reads.ts";

const { Given, When, Then } = createBdd(test);

const tabs = (page: Page) => page.getByRole("navigation", { name: /'s pages$/ }).getByRole("link");

Given("the window is {int} pixels wide", async ({ page }, width: number) => {
  await page.setViewportSize({ width, height: 844 });
});

Given("the window is {int} by {int} pixels", async ({ page }, width: number, height: number) => {
  await page.setViewportSize({ width, height });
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

function noneJumped(shifts: Readonly<Record<string, number>>): void {
  const jumped = Object.entries(shifts).filter(([, shift]) => shift > GOOD_SHIFT);
  expect(jumped, `the tabs that jump, of ${JSON.stringify(shifts)}`).toEqual([]);
}

/** Has every page be one this browser has never seen: what it kept of the answers is gone before the page's own code
 * runs, so the page waits for each of them. */
const neverSeen = (page: Page) =>
  page.addInitScript((entry) => location.protocol === "about:" || localStorage.removeItem(entry), ENTRY);

// Each tab by its address, as a link or a reload opens it; every one measured, so a failure names all that jump.
Then("no tab of {string} jumps when the project comes late", async ({ page }, name: string) => {
  await neverSeen(page);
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
  noneJumped(shifts);
});

// The project first: the tab then waits for its code and its answers with the page's foot under it.
Then(
  "no tab of {string} jumps when its code and answers come one by one after the project, the {word} first",
  async ({ page }, name: string, first: string) => {
    if (first !== "code" && first !== "answers") throw new Error(`"${first}" is neither code nor answers`);
    await neverSeen(page);
    const shifts: Record<string, number> = {};
    for (const { id } of TABS) {
      await comeOneByOne(page, { name, tab: id, first });
      shifts[id] = await layoutShift(page, 100);
    }
    noneJumped(shifts);
  },
);

/** Opens a tab and gives what it waits for one at a time, each drawn before the next: the project, then its other
 * answers in the order they were asked for, with the code the page's HTML does not name (the open tab's, its forms')
 * in one step before or after them. */
async function comeOneByOne(
  page: Page,
  { name, tab, first }: { name: string; tab: Tab; first: "code" | "answers" },
): Promise<void> {
  const address = projectHref(name, tab);
  const html = await (await page.request.get(address)).text();
  const pathOf = (route: Route) => new URL(route.request().url()).pathname;
  const isCode = (route: Route) => route.request().resourceType() === "script" && !html.includes(pathOf(route));
  // Not who is signed in: a project's page draws nothing by it (first-draw.feature has what does).
  const isAnswer = (route: Route) => /^\/v1\/(?!auth\/|me$)/.test(pathOf(route));
  const isProject = (route: Route) => /^\/v1\/projects\/[^/]+$/.test(pathOf(route));
  let waiting: Route[] = [];
  const hold = async (route: Route) => {
    if (isAnswer(route) || isCode(route)) waiting.push(route);
    else await route.fallback();
  };
  const give = async (which: (route: Route) => boolean) => {
    const given = waiting.filter(which);
    waiting = waiting.filter((route) => !given.includes(route));
    await Promise.all(
      given.map((route) => Promise.all([page.waitForResponse(route.request().url()), route.fallback()])),
    );
    // Long enough for what came to be drawn: what is drawn together is counted as one move.
    await page.waitForTimeout(60);
  };
  // Leaves the page before first: what it still asks for would be held too, and never answered once it is gone.
  await page.goto("about:blank");
  await page.route("**/*", hold);
  // Not until all has loaded: the page asks for the tab's code before that, and it is held.
  await page.goto(address, { waitUntil: "domcontentloaded" });
  const loading = page.getByText(`Loading ${name}…`);
  await expect(loading).toBeVisible();
  await expect.poll(() => waiting.some(isProject), { intervals: [20] }).toBe(true);
  await give(isProject);
  await expect(loading).toHaveCount(0);
  await page.waitForTimeout(60);
  const busy = page.locator('main [aria-busy="true"]');
  await expect(async () => {
    const next = waiting.find(first === "code" ? isCode : isAnswer) ?? waiting[0];
    await give((route) => route === next || (next !== undefined && isCode(next) && isCode(route)));
    expect(waiting).toHaveLength(0);
    expect(await busy.count()).toBe(0);
  }).toPass({ intervals: [1], timeout: 15_000 });
  await page.unroute("**/*", hold);
}
