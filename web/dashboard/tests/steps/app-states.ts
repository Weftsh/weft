// Steps for whether each deployment's app runs, idles or sleeps, and how many more fit on a server
// (specs/features/dashboard/deployments.feature and servers.feature, decision 0097): the test server, played through
// the agent API, says what its apps are doing, as a server's agent does when that changes (`POST /v1/agent/apps`).

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asAgent, asOperator, SERVER, test } from "./fixtures.ts";
import { row } from "./servers.ts";

const { Given, Then } = createBdd(test);

const rows = (page: Page) => page.getByRole("list", { name: "Deployments" }).getByRole("listitem");
const MINUTE = 60_000;

Given(
  "the server says the newest deployment of {string} was last opened {int} minutes ago and freezes after {int}, and the one before it is frozen",
  async ({ request }, name: string, ago: number, after: number) => {
    const project = (await asOperator(request, "GET", `/v1/projects/${name}`)) as { id: string };
    const [newest, before] = (await asOperator(request, "GET", `/v1/projects/${name}/deployments`)) as { id: string }[];
    if (!newest || !before) throw new Error(`${name} has fewer than two deployments`);
    const freeze_after_seconds = after * 60;
    const apps = [
      {
        project: project.id,
        revision: newest.id,
        state: "running",
        last_visit: Date.now() - ago * MINUTE,
        freeze_after_seconds,
      },
      {
        project: project.id,
        revision: before.id,
        state: "frozen",
        last_visit: Date.now() - 2 * after * MINUTE,
        freeze_after_seconds,
      },
    ];
    await asAgent(request, "/v1/agent/apps", { server: SERVER, apps });
  },
);

Then("the newest deployment is {string}, and says {string}", async ({ page }, state: string, words: string) => {
  const newest = rows(page).first();
  await expect(newest.getByText(state, { exact: true })).toBeVisible();
  await expect(newest.getByText(words, { exact: true })).toBeVisible();
});

Then(
  "the deployment before the newest is {string}, and says {string}",
  async ({ page }, state: string, words: string) => {
    const before = rows(page).nth(1);
    await expect(before.getByText(state, { exact: true })).toBeVisible();
    await expect(before.getByText(words, { exact: true })).toBeVisible();
  },
);

Then("the server {string} says how many more productions and projects' previews fit", async ({ page }, id: string) => {
  await expect(row(page, id)).toContainText(/ · room for [\d,]+ more productions or [\d,]+ more projects' previews/);
});
