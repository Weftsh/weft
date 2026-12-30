// Steps for whether each deployment's app runs, idles or sleeps, and how many more fit on a server
// (specs/features/dashboard/deployments.feature and servers.feature, decision 0097): the test server, played through
// the agent API, says what its apps are doing and that one went over its memory, as a server's agent does when that changes (`POST /v1/agent/apps`).

import { type APIRequestContext, expect, type Page } from "@playwright/test";
import { createBdd, type DataTable } from "playwright-bdd";

import { rows } from "./deployment-details.ts";
import { drawnAsLines } from "./drain.ts";
import { asAgent, asOperator, SERVER, test } from "./fixtures.ts";
import { row } from "./servers.ts";

const { Given, When, Then } = createBdd(test);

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
  "the server says production of {string} went over its {int} MB of memory {int} minutes ago, {int} times in a day, and the preview over its {int} MB {int} minutes ago, once",
  async (
    { request },
    name: string,
    limit: number,
    ago: number,
    times: number,
    previewLimit: number,
    previewAgo: number,
  ) => {
    const project = (await asOperator(request, "GET", `/v1/projects/${name}`)) as { id: string };
    const deployments = (await asOperator(request, "GET", `/v1/projects/${name}/deployments`)) as {
      id: string;
      production: boolean;
    }[];
    const now = Date.now();
    const apps = deployments.map(({ id, production }) => ({
      project: project.id,
      revision: id,
      state: "running",
      over_memory: production
        ? { last: now - ago * MINUTE, limit_mb: limit, times }
        : { last: now - previewAgo * MINUTE, limit_mb: previewLimit, times: 1 },
    }));
    await asAgent(request, "/v1/agent/apps", { server: SERVER, apps });
  },
);

/** The line about production's memory, above the list. */
const aboveTheList = (page: Page) => page.getByRole("status").filter({ hasText: "of memory" });

/** Whether that line was there when the list was first drawn, on the page's window. */
const CAME_WITH = "__weftCameWithTheList";

Given("what stands above the list of deployments is noted as the list is first drawn", async ({ page }) => {
  await page.addInitScript((at) => {
    const seen = new MutationObserver(() => {
      if (!document.querySelector('ul[aria-label="Deployments"]')) return;
      const lines = [...document.querySelectorAll('[role="status"]')];
      (window as unknown as Record<string, boolean>)[at] = lines.some((line) =>
        line.textContent?.includes("of memory"),
      );
      seen.disconnect();
    });
    seen.observe(document, { childList: true, subtree: true });
  }, CAME_WITH);
});

Then("above the list it says {string}", async ({ page }, words: string) => {
  const line = aboveTheList(page);
  await expect(line).toHaveText(words);
  await expect(line.locator("time")).toHaveAttribute("title", /^\w{3} \d+, \d{4}, \d+:\d\d [AP]M$/);
  const said = await line.boundingBox();
  const list = await page.getByRole("list", { name: "Deployments" }).boundingBox();
  if (!said || !list) throw new Error("the page does not show both");
  expect(said.y + said.height).toBeLessThanOrEqual(list.y);
  expect(said.width).toBe(list.width);
});

Then("that line came with the list, not after it", async ({ page }) => {
  expect(await page.evaluate((at) => (window as unknown as Record<string, boolean>)[at], CAME_WITH)).toBe(true);
});

Then("production's own row is {string}, and says nothing of its memory", async ({ page }, state: string) => {
  const own = rows(page).filter({ has: page.getByText("Production", { exact: true }) });
  await expect(own.getByText(state, { exact: true })).toBeVisible();
  await expect(own.getByText(/of memory/)).toHaveCount(0);
});

When("I follow {string} on the newest deployment's row with the keyboard", async ({ page }, name: string) => {
  const link = rows(page).first().getByRole("link", { name, exact: true });
  // From the link before it: Tab has to reach it, as it does for whoever has no mouse.
  await rows(page).first().getByRole("link").first().focus();
  await expect(async () => {
    await page.keyboard.press("Tab");
    await expect(link).toBeFocused({ timeout: 100 });
  }).toPass({ timeout: 5000 });
  await page.keyboard.press("Enter");
});

When("I follow {string} above the list of deployments", async ({ page }, name: string) => {
  await aboveTheList(page).getByRole("link", { name, exact: true }).click();
});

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
 * where `homeBehind` is given, with what that holds, are put into the control plane's answer here (`spreads_tests.rs`
 * there holds a real spread). */
async function spreadAndBehind(
  page: Page,
  request: APIRequestContext,
  name: string,
  home: string,
  homeBehind?: { failed?: string },
) {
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
    ...(homeBehind ? { also_moving_over: [{ server: home, serves: before.id, ...homeBehind }] } : {}),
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
  ({ page, request }, name: string, home: string) => spreadAndBehind(page, request, name, home),
);

Given(
  "production of {string} runs on {string} and the test server, which both say they have yet to build the newest and serve the one before",
  ({ page, request }, name: string, home: string) => spreadAndBehind(page, request, name, home, {}),
);

Given(
  "production of {string} runs on {string}, which could not build the newest for {string}, and the test server, which has yet to, and both serve the one before",
  ({ page, request }, name: string, home: string, failed: string) =>
    spreadAndBehind(page, request, name, home, { failed }),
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

Then(
  "the newest deployment's row says these of production's servers, each on a line of its own, at desktop and phone widths:",
  async ({ page }, table: DataTable) => {
    const lines = table.raw().map(([line]) => line ?? "");
    await drawnAsLines(page, rows(page).first().locator("p").filter({ hasText: lines[0] }), lines);
  },
);

Then("the server {string} says how many more productions and projects' previews fit", async ({ page }, id: string) => {
  await expect(row(page, id)).toContainText(
    / · [\d,]+ MB free: room for \d+ more productions \(512 MB each\) or \d+ more projects' previews \(256 MB each\)/,
  );
});
