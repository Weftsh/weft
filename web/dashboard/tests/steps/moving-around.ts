// Steps for specs/features/dashboard/moving-around.feature: moving between pages without loading them again, and
// what a page seen before shows while the API is slow.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, test } from "./fixtures.ts";

const { When, Then } = createBdd(test);

/** A mark the page loses if it loads again. */
const MARK = "__weftStillTheSamePage";

When("I open the project {string} from the list", async ({ page }, name: string) => {
  await page.evaluate((mark) => Object.assign(window, { [mark]: true }), MARK);
  await page.getByRole("list", { name: "Projects" }).getByRole("link", { name, exact: true }).click();
  await expect(page.getByRole("heading", { name: "Deployments" })).toBeVisible();
});

When("I open its {string} tab", async ({ page }, tab: string) => {
  await page.getByRole("link", { name: tab, exact: true }).click();
  await expect(page.getByRole("link", { name: tab, exact: true })).toHaveAttribute("aria-current", "page");
  // Exactly: a project's own name, in the page's first heading, may hold the tab's ("jobs-list").
  await expect(page.getByRole("heading", { name: tab, exact: true })).toBeVisible();
});

When("I go back to the projects", async ({ page }) => {
  await page.getByRole("link", { name: "← Projects" }).click();
  await expect(page).toHaveURL(/\/$/);
});

Then("the page never loaded again", async ({ page }) => {
  await expect(page.getByRole("list", { name: "Projects" })).toBeVisible();
  expect(await page.evaluate((mark) => (window as unknown as Record<string, unknown>)[mark], MARK)).toBe(true);
});

Then("the browser's back button shows the domains of {string}", async ({ page }, name: string) => {
  await page.goBack();
  await expect(page).toHaveURL(new RegExp(`name=${name}&tab=domains`));
  await expect(page.getByRole("heading", { name: "Domains" })).toBeVisible();
});

When(
  "the team gets a project {string} from {string} while the API is slow to answer",
  async ({ page, request }, name: string, repo: string) => {
    await asOperator(request, "POST", "/v1/projects", { name, repo }, [409]);
    await page.route("**/v1/projects", async (route) => {
      await new Promise((resolve) => setTimeout(resolve, 3_000));
      await route.continue();
    });
  },
);

Then("I see the project {string} before the API has answered", async ({ page }, name: string) => {
  const list = page.getByRole("list", { name: "Projects" });
  await expect(list.getByText(name, { exact: true })).toBeVisible({ timeout: 1_000 });
});

Then("then I see the project {string}", async ({ page }, name: string) => {
  const list = page.getByRole("list", { name: "Projects" });
  await expect(list.getByText(name, { exact: true })).toBeVisible({ timeout: 10_000 });
});

/** The pages that were told of the other team. */
const told = new WeakSet<Page>();

// `auth.whoami` alone answers for the other team, and once: whoever is moved for real is told so by any answer.
When("the control plane next says I am on another team, whose projects are slow to come", async ({ page }) => {
  await page.route("**/v1/projects", async (route) => {
    await new Promise((resolve) => setTimeout(resolve, 10_000));
    await route.continue().catch(() => undefined);
  });
  await page.route(
    "**/v1/me",
    async (route) => {
      await route.fulfill({ json: { login: "octocat", operator: false, team: "the-other-team" } });
      told.add(page);
    },
    { times: 1 },
  );
});

Then("I am not shown the project {string} once I am on the other team", async ({ page }, name: string) => {
  // The list has another ten seconds to come.
  await expect.poll(() => told.has(page)).toBe(true);
  await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
  const list = page.getByRole("list", { name: "Projects" });
  await expect(list.getByText(name, { exact: true })).toBeHidden({ timeout: 3_000 });
  await expect(page.locator("main [aria-busy='true']").first()).toBeVisible();
});

When("I open the project {string} from the list in a new tab", async ({ page, context }, name: string) => {
  const link = page.getByRole("list", { name: "Projects" }).getByRole("link", { name, exact: true });
  const opened = context.waitForEvent("page");
  await link.click({ modifiers: [process.platform === "darwin" ? "Meta" : "Control"] });
  await (await opened).waitForLoadState();
});

Then("the new tab shows the deployments of {string}", async ({ page, context }, name: string) => {
  const tab = context.pages().find((other) => other !== page);
  if (!tab) throw new Error("no new tab was opened");
  await expect(tab).toHaveURL(new RegExp(`/project/\\?name=${name}`));
  await expect(tab.getByRole("heading", { name: "Deployments" })).toBeVisible();
});

Then("this tab still shows the projects", async ({ page }) => {
  await expect(page).toHaveURL(/\/$/);
  await expect(page.getByRole("list", { name: "Projects" })).toBeVisible();
});
