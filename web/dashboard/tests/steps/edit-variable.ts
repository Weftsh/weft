// Steps for an edit of a variable that takes its value away from production or from previews
// (specs/features/dashboard/variables.feature): the question it asks first, and what is sent once it is answered.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { staysShutUntilTyped, typeAndConfirm } from "./confirm.ts";
import { test } from "./fixtures.ts";

const { When, Then } = createBdd(test);

const dialog = (page: Page) => page.getByRole("alertdialog");
const form = (page: Page, key: string) => page.getByRole("form", { name: `Edit ${key}` });
const save = (page: Page, key: string) => form(page, key).getByRole("button", { name: "Save changes" });
const from = (key: string, place: string) => `Remove ${key} from ${place}`;

/** What each page sent to change a variable, from the first time its edit was saved. */
const changes = new WeakMap<Page, { readonly path: string; readonly body: unknown }[]>();

function watched(page: Page) {
  const known = changes.get(page);
  if (known) return known;
  const sent: { path: string; body: unknown }[] = [];
  changes.set(page, sent);
  page.on("request", (request) => {
    const path = new globalThis.URL(request.url()).pathname;
    if (request.method() === "PUT" && path.includes("/env/")) sent.push({ path, body: request.postDataJSON() });
  });
  return sent;
}

const sentFor = (page: Page, project: string) =>
  watched(page).filter(({ path }) => path.startsWith(`/v1/projects/${project}/env/`));

When("I type the new value {string} for {string}", async ({ page }, value: string, key: string) => {
  await form(page, key).getByLabel("Value").fill(value);
});

When(
  /^I press Save changes on "([^"]*)" with "([^"]*)" (ticked|unticked)$/,
  async ({ page }, key: string, box: string, state: string) => {
    watched(page);
    await form(page, key)
      .getByRole("checkbox", { name: box })
      .setChecked(state === "ticked");
    await save(page, key).click();
  },
);

When(
  "I tick {string}, untick {string} and press Save changes on {string}",
  async ({ page }, on: string, off: string, key: string) => {
    await form(page, key).getByRole("checkbox", { name: on }).check();
    await form(page, key).getByRole("checkbox", { name: off }).uncheck();
    await save(page, key).click();
  },
);

When("I press Save changes on {string} again", async ({ page }, key: string) => {
  await save(page, key).click();
  await expect(dialog(page)).toBeVisible();
});

Then(
  "I am asked whether to remove {string} from production of {string}",
  async ({ page }, key: string, project: string) => {
    await expect(dialog(page).getByRole("heading", { name: `${from(key, "production")}?`, exact: true })).toBeVisible();
    const words = `Saves your changes, removes the value ${key} has in production of ${project}, and deploys again what runs there so it goes without it. This cannot be undone.`;
    await expect(dialog(page).getByText(words, { exact: true })).toBeVisible();
  },
);

Then("removing {string} from production stays shut until the name is typed", async ({ page }, key: string) => {
  await staysShutUntilTyped(page, "Remove", key, from(key, "production"));
});

When(/^I type "([^"]*)" and remove it from (production|previews)$/, async ({ page }, key: string, place: string) => {
  await typeAndConfirm(page, "Remove", key, from(key, place));
  await expect(form(page, key)).toHaveCount(0);
});

When("I type {string} to remove it from production and am refused", async ({ page }, key: string) => {
  await dialog(page).getByLabel(`Type ${key} to confirm`).fill(key);
  await dialog(page)
    .getByRole("button", { name: from(key, "production") })
    .click();
  await expect(dialog(page).getByRole("alert")).toBeVisible();
});

When("the changes of {string} are refused once, saying {string}", async ({ page }, name: string, message: string) => {
  await page.route(
    `**/v1/projects/${name}/env/*`,
    (route) => route.fulfill({ status: 409, json: { code: "conflict", message } }),
    { times: 1 },
  );
});

When("I press Escape in the dialog", async ({ page }) => {
  await page.keyboard.press("Escape");
  await expect(dialog(page)).toHaveCount(0);
});

Then(
  "the edit of {string} is as I left it, with {string} for previews only",
  async ({ page }, key: string, value: string) => {
    await expect(form(page, key).getByLabel("Value")).toHaveValue(value);
    await expect(form(page, key).getByRole("checkbox", { name: "Production" })).not.toBeChecked();
    await expect(form(page, key).getByRole("checkbox", { name: "Previews" })).toBeChecked();
    await expect(save(page, key)).toBeFocused();
  },
);

Then("the edit of {string} is saved without a question", async ({ page }, key: string) => {
  // A question would keep the form open behind it.
  await expect(form(page, key)).toHaveCount(0);
  await expect(dialog(page)).toHaveCount(0);
});

Then("no dialog is open", async ({ page }) => {
  await expect(dialog(page)).toHaveCount(0);
});

Then("the dialog no longer says {string}", async ({ page }, words: string) => {
  await expect(dialog(page).getByText(words)).toHaveCount(0);
});

Then("the focus is on the button that edits {string}", async ({ page }, key: string) => {
  await expect(page.getByRole("button", { name: `Edit ${key}`, exact: true })).toBeFocused();
});

Then("no change of {string} was sent", ({ page }, project: string) => {
  expect(sentFor(page, project)).toEqual([]);
});

Then(
  "one change of {string} was sent, for {string} only, with the value {string}",
  ({ page }, project: string, environments: string, value: string) => {
    expect(sentFor(page, project).map(({ body }) => body)).toEqual([{ value, environments, only: true }]);
  },
);
