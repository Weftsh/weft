// Steps for specs/features/dashboard/jobs.feature: a project's background jobs, queued through the real control plane
// as the operator and delivered by the test server played through the agent API, as a server's agent delivers them.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asAgent, asOperator, SERVER, test } from "./fixtures.ts";

const { Given, Then } = createBdd(test);

Given(
  "{string} queued a job for {string} with {string}",
  async ({ request }, name: string, path: string, payload: string) => {
    await asOperator(request, "POST", `/v1/projects/${name}/jobs`, { path, payload });
  },
);

Given(
  "{string} queued a job for {string} with {int} attempt(s)",
  async ({ request }, name: string, path: string, attempts: number) => {
    await asOperator(request, "POST", `/v1/projects/${name}/jobs`, { path, attempts: String(attempts) });
  },
);

Given("{string} queued a job for {string} in an hour", async ({ request }, name: string, path: string) => {
  await asOperator(request, "POST", `/v1/projects/${name}/jobs`, { path, delay: "3600" });
});

interface Delivery {
  readonly job: string;
  readonly path: string;
  readonly attempt: number;
}

// The server the project's production runs on claims every job that is due and reports each answered: 500 at
// `failing`, 200 anywhere else.
Given(
  "the server delivered the jobs that were due, {string} answering {int}",
  async ({ request }, failing: string, status: number) => {
    for (;;) {
      const { deliveries } = (await asAgent(request, "/v1/agent/deliveries/claim", { server: SERVER, most: 8 })) as {
        deliveries: Delivery[];
      };
      if (deliveries.length === 0) return;
      for (const delivery of deliveries) {
        const answered = delivery.path === failing ? status : 200;
        const report = { server: SERVER, attempt: delivery.attempt, status: answered };
        await asAgent(request, `/v1/agent/deliveries/${delivery.job}/report`, report);
      }
    }
  },
);

const jobAt = (page: Page, path: string) =>
  page
    .getByRole("list", { name: "Jobs" })
    .getByRole("listitem")
    .filter({ has: page.getByText(path, { exact: true }) });

Then(
  "the job at {string} says {string} and {string}",
  async ({ page }, path: string, first: string, second: string) => {
    await expect(jobAt(page, path)).toContainText(first);
    await expect(jobAt(page, path)).toContainText(second);
  },
);

Then("I do not see {string}", async ({ page }, text: string) => {
  await expect(page.locator("main")).not.toContainText(text);
});

// Once every read the page made has been answered, so a tab that comes with an answer has had its chance to appear.
Then("there is no tab {string}", async ({ page }, label: string) => {
  await expect(page.getByRole("link", { name: "Deployments", exact: true })).toBeVisible();
  await page.waitForLoadState("networkidle");
  await expect(page.getByRole("link", { name: label, exact: true })).toHaveCount(0);
});
