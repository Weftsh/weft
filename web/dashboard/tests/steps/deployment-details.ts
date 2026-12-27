// Steps for the one line a deployment's row has to open (specs/features/dashboard/deployments.feature): what it runs,
// its run steps and its build output are all under it.

import { expect, type Locator, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { report, test } from "./fixtures.ts";
import { getRunningBuild } from "./live-run-timeline-job.ts";

const { Given, When, Then } = createBdd(test);

/** The deployments listed, the newest first. Direct children only: a row holds lists of its own, such as its run steps,
 * and they are drawn a moment after it. Behind an open dialog the list is hidden, and found only with `includeHidden`. */
export const rows = (page: Page, hidden: { readonly includeHidden?: true } = {}) =>
  page.getByRole("list", { name: "Deployments", ...hidden }).locator(":scope > li");
const row = (page: Page, nth: number) => rows(page).nth(nth);

/** The row's folded line and all under it; its configuration warnings are a line of their own. */
export const detailsOf = (deployment: Locator) =>
  deployment.locator("details").filter({ hasNot: deployment.page().getByText(/configuration warnings?$/) });

const hasOneLine = async (deployment: Locator, words: string) => {
  await expect(deployment.locator("summary")).toHaveText([words]);
};

const LOGS = /\/v1\/projects\/[^/]+\/deployments\/[^/]+\/logs/;
let logsRead = 0;

Given("the build logs the page reads are counted", ({ page }) => {
  logsRead = 0;
  page.on("request", (request) => {
    if (LOGS.test(request.url())) logsRead += 1;
  });
});

Given("the build logs of {string} cannot be read", async ({ page }, name: string) => {
  await page.route(`**/v1/projects/${name}/deployments/*/logs*`, (route) =>
    route.fulfill({ status: 500, json: { code: "internal", message: "the build's log is not to be had" } }),
  );
});

When(
  "the running build succeeds, running a web process and a cron calling {string}",
  async ({ request }, path: string) => {
    const job = getRunningBuild();
    if (!job) throw new Error("no build is running");
    const running = {
      site: { kind: "server", command: "python3 server.py" },
      crons: [{ path, schedule: "0 3 * * *" }],
    };
    await report(request, job, { succeeded: true, commit: "d".repeat(40), running });
  },
);

When("I open the newest deployment's line", async ({ page }) => {
  await detailsOf(row(page, 0)).locator("summary").click();
});

Then("the newest deployment has one line to open, {string}", async ({ page }, words: string) => {
  await hasOneLine(row(page, 0), words);
});

Then("the deployment before the newest has one line to open, {string}", async ({ page }, words: string) => {
  await hasOneLine(row(page, 1), words);
});

Then("the deployment before the newest says why it failed, {string}", async ({ page }, why: string) => {
  await expect(row(page, 1).locator("pre").filter({ hasText: why })).toBeVisible();
});

Then("the page has read no build log", () => {
  expect(logsRead).toBe(0);
});

Then("the newest deployment has no {string} button", async ({ page }, name: string) => {
  await expect(row(page, 0).getByRole("button", { name, exact: true })).toHaveCount(0);
});

Then("the newest deployment says its build log could not be read", async ({ page }) => {
  await expect(detailsOf(row(page, 0)).getByRole("alert")).toContainText("the build's log is not to be had");
});
