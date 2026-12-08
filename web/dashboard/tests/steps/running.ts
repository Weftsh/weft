// Steps for what each deployment runs (specs/features/dashboard/deployments.feature, decision 0080): the test server,
// played through the agent API, builds a deployment and says what it runs in its report, as a server's agent does.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, claim, report, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

const rows = (page: Page) => page.getByRole("list", { name: "Deployments" }).getByRole("listitem");
const newest = (page: Page) => rows(page).first();
const runs = (page: Page) => newest(page).getByRole("list", { name: "What it runs" });

Given(
  "a server built {string} and said it runs a web process, the worker {string} and a cron calling {string}",
  async ({ request }, name: string, worker: string, path: string) => {
    await asOperator(request, "POST", `/v1/projects/${name}/deployments`, { branch: "main" });
    const job = await claim(request);
    if (!job) throw new Error("no build was waiting");
    const running = {
      site: { kind: "server", command: "python3 server.py" },
      workers: [
        { name: worker, command: `python3 ${worker}.py --queue=transactional-and-marketing-email-for-every-customer` },
      ],
      crons: [{ path, schedule: "0 3 * * *" }],
    };
    await report(request, job, { succeeded: true, commit: "c".repeat(40), running });
  },
);

Then("the newest deployment says {string}", async ({ page }, text: string) => {
  await expect(newest(page).locator("summary").filter({ hasText: text })).toBeVisible();
});

Then("the deployment before the newest says nothing of what it runs", async ({ page }) => {
  await expect(
    newest(page)
      .locator("summary")
      .filter({ hasText: /^Runs / }),
  ).toBeVisible();
  await expect(
    rows(page)
      .nth(1)
      .locator("summary")
      .filter({ hasText: /^(Runs|Serves) / }),
  ).toHaveCount(0);
});

When("I open what the newest deployment runs", async ({ page }) => {
  await newest(page)
    .locator("summary")
    .filter({ hasText: /^(Runs|Serves) / })
    .click();
});

Then("it lists {string}", async ({ page }, text: string) => {
  await expect(runs(page).getByRole("listitem").filter({ hasText: text })).toBeVisible();
});
