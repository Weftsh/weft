// Steps for whether each deployment's app runs, idles or sleeps, and how many more fit on a server
// (specs/features/dashboard/deployments.feature and servers.feature, decision 0097): the test server, played through
// the agent API, says what its apps are doing, as a server's agent does when that changes (`POST /v1/agent/apps`).

import { type APIRequestContext, expect, type Page } from "@playwright/test";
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

Given(
  "the server says it serves the one before the newest deployment of {string}, for the build of the newest failed with a word of {int} letters",
  async ({ request }, name: string, letters: number) => {
    const project = (await asOperator(request, "GET", `/v1/projects/${name}`)) as { id: string };
    const [newest, before] = (await asOperator(request, "GET", `/v1/projects/${name}/deployments`)) as { id: string }[];
    if (!newest || !before) throw new Error(`${name} has fewer than two deployments`);
    const stands_in_for = { revision: newest.id, failed: `the checksum is not ${"a".repeat(letters)}` };
    const apps = [{ project: project.id, revision: before.id, state: "running", stands_in_for }];
    await asAgent(request, "/v1/agent/apps", { server: SERVER, apps });
  },
);

Then(
  "the newest deployment says it could not be built, and the whole of why is inside its row at desktop and phone widths",
  async ({ page }) => {
    const newest = rows(page).first();
    const why = newest.getByText("could not build it, and tries again.");
    await expect(why).toBeVisible();
    for (const width of [1280, 375]) {
      await page.setViewportSize({ width, height: 844 });
      // The row hides what runs past it, so the page never scrolls: what is cut off is measured on the row, and the
      // button beside the words may not sit on them.
      const cut = await newest.evaluate((row) => row.scrollWidth - row.clientWidth);
      expect(cut, `cut off at ${width}px`).toBeLessThanOrEqual(0);
      const words = await why.evaluate((said) => {
        const range = document.createRange();
        range.selectNodeContents(said);
        const { right, bottom } = range.getBoundingClientRect();
        return { right, bottom };
      });
      const button = await newest.getByRole("button", { name: "Roll back" }).boundingBox();
      if (!button) throw new Error("the row has no Roll back");
      expect(words.right <= button.x || words.bottom <= button.y, `under the button at ${width}px`).toBe(true);
    }
  },
);

/** The test server says it has yet to build the newest deployment of `name` and serves the one before. Only the
 * autoscaler spreads a production, after minutes of load, so the servers it runs on, and that its `home` is behind too
 * where it is, are put into the control plane's answer here (`spreads_tests.rs` there holds a real spread). */
async function spreadAndBehind(page: Page, request: APIRequestContext, name: string, home: string, homeToo: boolean) {
  const project = (await asOperator(request, "GET", `/v1/projects/${name}`)) as { id: string };
  const [newest, before] = (await asOperator(request, "GET", `/v1/projects/${name}/deployments`)) as { id: string }[];
  if (!newest || !before) throw new Error(`${name} has fewer than two deployments`);
  const stands_in_for = { revision: newest.id };
  const apps = [{ project: project.id, revision: before.id, state: "running", stands_in_for }];
  await asAgent(request, "/v1/agent/apps", { server: SERVER, apps });
  const spread = {
    runs_on: [
      { server: home, runs_as: "home" },
      { server: SERVER, runs_as: "catching up" },
    ],
    ...(homeToo ? { also_moving_over: [{ server: home, serves: before.id }] } : {}),
  };
  await page.route(`**/v1/projects/${name}/deployments`, async (route) => {
    const response = await route.fetch();
    // Asked for before the person signs in, it is refused.
    if (!response.ok()) return route.fulfill({ response });
    const list = (await response.json()) as { id: string }[];
    const json = list.map((deployment) => (deployment.id === newest.id ? { ...deployment, ...spread } : deployment));
    return route.fulfill({ response, json });
  });
}

Given(
  "production of {string} runs on {string} and the test server, which says it has yet to build the newest and serves the one before",
  ({ page, request }, name: string, home: string) => spreadAndBehind(page, request, name, home, false),
);

Given(
  "production of {string} runs on {string} and the test server, which both say they have yet to build the newest and serve the one before",
  ({ page, request }, name: string, home: string) => spreadAndBehind(page, request, name, home, true),
);

Then(
  "the newest deployment says that until the test server has built it, only its visitors get the one before",
  async ({ page }) => {
    const said = rows(page).first().getByText(`Not built on ${SERVER} yet.`);
    await expect(said).toHaveText(
      new RegExp(`^Not built on ${SERVER} yet\\. Until it is, ${SERVER}'s visitors get main@[0-9a-f]{7}\\.$`),
    );
  },
);

Then(
  "the newest deployment says that until {string} and the test server have built it, visitors get the one before",
  async ({ page }, home: string) => {
    const both = `Not built on ${SERVER} and ${home} yet.`;
    await expect(rows(page).first().getByText(both)).toHaveText(
      new RegExp(`^${both.replace(".", "\\.")} Until it is, visitors get main@[0-9a-f]{7}\\.$`),
    );
  },
);

Then("the server {string} says how many more productions and projects' previews fit", async ({ page }, id: string) => {
  await expect(row(page, id)).toContainText(/ · room for [\d,]+ more productions or [\d,]+ more projects' previews/);
});
