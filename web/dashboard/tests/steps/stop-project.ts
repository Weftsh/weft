// Steps for stopping a project and starting it again (specs/features/dashboard/project-page.feature and
// projects.feature, decision 1829): the Settings tab's line and what it asks, the notice under the name on every tab,
// and the test server, played through the agent API, that says once nothing of the project runs on it.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { startConfirming } from "./confirm.ts";
import { rows } from "./deployment-details.ts";
import { asAgent, asOperator, SERVER, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

const dialog = (page: Page) => page.getByRole("alertdialog");
const line = (page: Page, label: string) => page.getByRole("listitem", { name: label, exact: true });
/** The notice a person sees, not the line beside it that a screen reader is told. */
const notice = (page: Page) => page.getByRole("status").filter({ has: page.getByRole("button", { name: /^Start / }) });
const projectOf = async (request: Parameters<typeof asOperator>[0], name: string) =>
  (await asOperator(request, "GET", `/v1/projects/${name}`)) as { id: string; stopped?: { state: string } };

Given("{string} is stopped", async ({ request }, name: string) => {
  await asOperator(request, "POST", `/v1/projects/${name}/stop`);
});

// The first stop of a project is its number 1, which is what a server's word is about.
When("the server says that nothing of {string} runs on it", async ({ request }, name: string) => {
  const { id } = await projectOf(request, name);
  await asAgent(request, "/v1/agent/apps", { server: SERVER, apps: [], stopped: [{ project: id, number: 1 }] });
  expect((await projectOf(request, name)).stopped?.state).toBe("stopped");
});

When("I start stopping the project {string}", async ({ page }, name: string) => {
  await startConfirming(page, "Stop", name);
});

Then("the dialog says {string}, and asks for no name", async ({ page }, words: string) => {
  await expect(dialog(page).getByText(words, { exact: true })).toBeVisible();
  await expect(dialog(page).getByRole("textbox")).toHaveCount(0);
});

When("I say yes to {string} with the keyboard", async ({ page }, verb: string) => {
  const yes = dialog(page).getByRole("button", { name: verb, exact: true });
  await expect(yes).toHaveAttribute("data-agent-confirm", /\w/);
  // Nothing goes by one careless press: Cancel has the focus first.
  await expect(dialog(page).getByRole("button", { name: "Cancel" })).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(yes).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(dialog(page)).toHaveCount(0);
});

Then("the button of the line {string} has the focus", async ({ page }, label: string) => {
  await expect(line(page, label).getByRole("button")).toBeFocused();
});

When("I press the button of the line {string}", async ({ page }, label: string) => {
  await line(page, label).getByRole("button").click();
});

Then("the line {string} is refused with {string}", async ({ page }, label: string, words: string) => {
  await expect(line(page, label).getByRole("alert")).toContainText(words);
});

Then("the notice under the name says {string}", async ({ page }, words: string) => {
  // It is read again every three seconds, by itself.
  await expect(notice(page)).toContainText(words, { timeout: 10_000 });
  const [name, said, tabs] = await Promise.all([
    page.getByRole("heading", { level: 1 }).boundingBox(),
    notice(page).boundingBox(),
    page.getByRole("navigation", { name: /'s pages$/ }).boundingBox(),
  ]);
  if (!name || !said || !tabs) throw new Error("the page does not show all three");
  expect(said.y).toBeGreaterThan(name.y);
  expect(said.y + said.height).toBeLessThanOrEqual(tabs.y);
});

Then("no notice says that it is stopped", async ({ page }) => {
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  await expect(notice(page)).toHaveCount(0, { timeout: 10_000 });
});

When("I follow {string} in the notice", async ({ page }, name: string) => {
  await notice(page).getByRole("link", { name, exact: true }).click();
});

When("I press Start in the notice with the keyboard", async ({ page }) => {
  const start = notice(page).getByRole("button", { name: /^Start / });
  await expect(start).toHaveAttribute("data-agent-confirm", /\w/);
  await start.focus();
  await page.keyboard.press("Enter");
});

Then("a screen reader hears {string}", async ({ page }, words: string) => {
  await expect(page.getByRole("status").and(page.getByText(words, { exact: true }))).toBeAttached({ timeout: 10_000 });
});

Then("whoever pressed it carries on before the tabs", async ({ page }) => {
  await page.keyboard.press("Tab");
  await expect(
    page
      .getByRole("navigation", { name: /'s pages$/ })
      .getByRole("link")
      .first(),
  ).toBeFocused();
});

const header = (page: Page) => page.getByRole("heading", { level: 1 }).locator("xpath=following-sibling::p");

// No address, and no word of whether checks from outside find it up.
Then("the header says {string} and no more", async ({ page }, repo: string) => {
  await expect(header(page)).toHaveText(repo, { timeout: 10_000 });
});

Then("the header has production's address", async ({ page }) => {
  await expect(header(page).getByRole("link").filter({ hasText: "↗" })).toBeVisible({ timeout: 10_000 });
});

Then("no deployment shows an address", async ({ page }) => {
  await expect(rows(page).first()).toBeVisible();
  await expect(rows(page).getByRole("link").filter({ hasText: "↗" })).toHaveCount(0);
});

Then("the API says {string} is still stopped", async ({ request }, name: string) => {
  expect((await projectOf(request, name)).stopped).toBeDefined();
});
