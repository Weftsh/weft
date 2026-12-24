// Steps for the warning of an app that writes to its server's disk (specs/features/dashboard/deployments.feature,
// decision 0082): the test server, played through the agent API, says what a deployment's app wrote to its folder,
// as a server's agent does once a minute (`POST /v1/agent/disk`).

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { detailsOf } from "./deployment-details.ts";
import { asAgent, asOperator, SERVER, test } from "./fixtures.ts";

const { Given, Then } = createBdd(test);

const rows = (page: Page) => page.getByRole("list", { name: "Deployments" }).getByRole("listitem");
const warning = (row: ReturnType<typeof rows>) => row.getByText(/^Writes to its server's disk: /);

Given(
  "the server says the newest deployment of {string} wrote {int} files of {int} bytes, in {string} and {string}",
  async ({ request }, name: string, files: number, bytes: number, one: string, other: string) => {
    const project = (await asOperator(request, "GET", `/v1/projects/${name}`)) as { id: string };
    const [newest] = (await asOperator(request, "GET", `/v1/projects/${name}/deployments`)) as { id: string }[];
    if (!newest) throw new Error(`${name} has no deployment`);
    const writes = { files, bytes, places: [one, other] };
    await asAgent(request, "/v1/agent/disk", {
      server: SERVER,
      apps: [{ project: project.id, revision: newest.id, writes }],
    });
  },
);

Then("the newest deployment warns {string}", async ({ page }, text: string) => {
  await expect(warning(rows(page).first())).toHaveText(text);
});

Then(
  "it says the files are lost when it moves, and to keep them in a database or the team's bucket",
  async ({ page }) => {
    const row = rows(page).first();
    await expect(row.getByText(/lost when it moves to another server or is deployed again/)).toBeVisible();
    await expect(row.getByText(/keep them in a database or the team's bucket/)).toBeVisible();
  },
);

Then("the deployment before the newest says nothing of its server's disk", async ({ page }) => {
  // The newest's warning arrives with its code, late: once it is there, the row before has had the same chance.
  await expect(warning(rows(page).first())).toBeVisible();
  await expect(
    rows(page)
      .nth(1)
      .getByText(/server's disk/),
  ).toHaveCount(0);
});

// Under the line, an opened row's steps and output push it off the screen.
Then("the newest deployment's disk warning stands above its line at desktop and phone widths", async ({ page }) => {
  const row = rows(page).first();
  for (const width of [1280, 375]) {
    await page.setViewportSize({ width, height: 844 });
    await expect(async () => {
      const said = await warning(row).boundingBox();
      const line = await detailsOf(row).locator("summary").boundingBox();
      if (!said || !line) throw new Error("the row does not show both yet");
      expect(said.y + said.height, `at ${width}px`).toBeLessThanOrEqual(line.y);
    }).toPass({ timeout: 5000 });
  }
});
