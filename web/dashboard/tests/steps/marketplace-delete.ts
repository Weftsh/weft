// Steps for deleting a service of the marketplace (decision 0214). Nothing in Weft's own catalog can be installed yet, so
// the one service, what is refused and what becomes of its last backup are what these steps say the API answers.

import { expect, type Page, type Route } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { onScreen, startConfirming, typeAndConfirm } from "./confirm.ts";
import { test } from "./fixtures.ts";
import { serviceCard } from "./marketplace.ts";

const { Given, When, Then } = createBdd(test);

const NAME = "shop-db";

/** The team's services as the control plane says them, and each delete it was asked for that was no dry run. */
let services: Record<string, unknown>[] = [];
let deletes: Record<string, string>[] = [];
/** What it refuses a delete without `without_backup` with, and a dry run with it. */
let refused: string | undefined;
/** What it refuses a delete with `without_backup` with. */
let refusedWithout: string | undefined;
let unread: string | undefined;
/** The dry runs not answered yet: `undefined` once they are answered as they come. */
let waiting: Route[] | undefined;
let loses = "It has no complete backup, so all it holds is lost.";

const no = (status: number, message: string) => ({ status, json: { code: "conflict", message } });

function deleted(route: Route) {
  const asked = Object.fromEntries(new URL(route.request().url()).searchParams);
  if (asked.dry_run === "true") {
    if (unread) return route.fulfill(no(503, unread));
    if (waiting) return void waiting.push(route);
    return route.fulfill({ json: { service: NAME, deleted: false, dry_run: true, loses } });
  }
  deletes.push(asked);
  const without = asked.without_backup === "true";
  if (refused && !without) return route.fulfill(no(409, refused));
  if (refusedWithout && without) return route.fulfill(no(503, refusedWithout));
  const [service] = services;
  if (without || service?.status !== "running") {
    services = [];
    return route.fulfill({ json: { service: NAME, deleted: true } });
  }
  services = [{ ...service, status: "backing_up", detail: "deleted once this last backup is complete" }];
  return route.fulfill({ status: 202, json: { service: NAME, deleted: false } });
}

async function theService(page: Page, more: object) {
  services = [
    { id: "svc_1", name: NAME, template: "neon", server: "srv_1", has_backup_config: true, detail: null, ...more },
  ];
  deletes = [];
  refused = refusedWithout = unread = waiting = undefined;
  await page.route("**/v1/marketplace/services", (route) => route.fulfill({ json: services }));
  await page.route(`**/v1/marketplace/services/${NAME}?*`, deleted);
  await page.route(`**/v1/marketplace/services/${NAME}`, deleted);
}

Given(
  "the team's {string} service {string} can be deleted, and is linked to {string}",
  async ({ page }, status, _, project) => {
    await theService(page, { status, port: 5432, projects: [project] });
  },
);

Given("the team's {string} service {string} never ran", async ({ page }, status: string, _name: string) => {
  await theService(page, { status, port: null, projects: [] });
});

Given("the control plane refuses to delete it: {string}", ({}, why: string) => {
  refused = why;
});

Given("the control plane refuses to delete it even without a last backup: {string}", ({}, why: string) => {
  refusedWithout = why;
});

Given("the control plane cannot say what is lost: {string}", ({}, why: string) => {
  unread = why;
});

const dialog = (page: Page) => page.getByRole("alertdialog");
const box = (page: Page) => dialog(page).getByRole("checkbox", { name: "Delete it without a last backup" });
const button = (page: Page) => dialog(page).getByRole("button", { name: `Delete ${NAME}` });
const typed = (page: Page) => dialog(page).getByLabel(`Type ${NAME} to confirm`);

When("I ask to delete {string}", async ({ page }, name: string) => {
  await startConfirming(page, "Delete", name);
});

// A browser agent is told the same as a person reads, whatever that is at the moment.
Then("the dialog tells a person and a browser agent {string}", async ({ page }, words: string) => {
  await expect(dialog(page)).toHaveAccessibleDescription(words);
  await expect(dialog(page).getByText(words, { exact: true })).toBeVisible();
  const told = async () => (await button(page).getAttribute("data-agent-confirm"))?.replaceAll("\n", " ");
  await expect.poll(told).toBe(words);
});

Then("the box to delete it without a last backup is not ticked", async ({ page }) => {
  await expect(box(page)).not.toBeChecked();
});

Then("the dialog has no box to tick", async ({ page }) => {
  await expect(dialog(page).getByRole("checkbox")).toHaveCount(0);
});

When("I type {string} and delete the service", async ({ page }, name: string) => {
  await typeAndConfirm(page, "Delete", name);
});

When("I type {string} in the dialog", async ({ page }, name: string) => {
  await typed(page).fill(name);
});

When("I type {string} and press delete", async ({ page }, name: string) => {
  await typed(page).fill(name);
  await button(page).click();
});

When("I press delete", async ({ page }) => {
  await button(page).click();
});

Then("the dialog stays open, saying {string}", async ({ page }, words: string) => {
  await expect(dialog(page).getByRole("alert")).toHaveText(words);
});

Then("the dialog no longer says why a delete was refused", async ({ page }) => {
  await expect(dialog(page).getByRole("alert")).toHaveCount(0);
});

Then("{string} is still typed in it", async ({ page }, name: string) => {
  await expect(typed(page)).toHaveValue(name);
});

When("I tick the box to delete it without a last backup, and what is lost is still being read", async ({ page }) => {
  waiting = [];
  await box(page).click();
  await expect.poll(() => waiting?.length).toBe(1);
});

When("what is lost is read: {string}", async ({ page }, words: string) => {
  loses = words;
  const held = waiting ?? [];
  waiting = undefined;
  const answered = page.waitForResponse((response) => response.url().includes("dry_run=true"));
  await Promise.all(held.map(deleted));
  await (await answered).finished();
});

When("I tick the box to delete it without a last backup", async ({ page }) => {
  await box(page).click();
  await expect(box(page)).toBeChecked();
});

When("I untick the box to delete it without a last backup", async ({ page }) => {
  await box(page).click();
  await expect(box(page)).not.toBeChecked();
});

Then("the delete button is {word}", async ({ page }, how: string) => {
  await expect(typed(page)).toHaveValue(NAME);
  await expect(button(page)).toBeEnabled({ enabled: how === "open" });
  expect(await onScreen(page), "the dialog lies wholly on screen").toBe(true);
});

When("I close the dialog and ask to delete {string} again", async ({ page }, name: string) => {
  await dialog(page).getByRole("button", { name: "Cancel" }).click();
  await expect(dialog(page)).toHaveCount(0);
  await startConfirming(page, "Delete", name);
});

Then(
  /^the dialog has closed, and the control plane was asked to delete "[^"]+" (with a last backup|without one)$/,
  async ({ page }, how: string) => {
    await expect(dialog(page)).toHaveCount(0);
    expect(deletes.at(-1)?.without_backup === "true").toBe(how === "without one");
  },
);

Then(
  /^on the card of "([^"]+)" "Delete" can be pressed and "Back up now" (cannot|can too)$/,
  async ({ page }, name: string, how: string) => {
    const card = serviceCard(page, name);
    await expect(card.getByRole("button", { name: `Delete ${name}` })).toBeEnabled();
    await expect(card.getByRole("button", { name: "Back up now" })).toBeEnabled({ enabled: how === "can too" });
  },
);

When("5 seconds later its last backup is complete and {string} is gone", async ({ page }, _name: string) => {
  services = [];
  await page.clock.runFor(5000);
});

When("5 seconds later the last backup of {string} has failed: {string}", async ({ page }, _name, why) => {
  const detail = `not deleted, as its last backup failed: ${why}`;
  services = services.map((service) => ({ ...service, status: "running", detail }));
  await page.clock.runFor(5000);
});

Then("the page has no card of {string}", async ({ page }, name: string) => {
  await expect(serviceCard(page, name)).toHaveCount(0);
});
