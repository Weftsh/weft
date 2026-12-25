// Steps for a preview whose branch was deleted on GitHub (specs/features/dashboard/deployments.feature, decision 0258):
// the steps play GitHub, whose delivery is signed with the secret made for this run in playwright.config.ts.

import { createHmac } from "node:crypto";

import { expect, type APIRequestContext, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, test, URL } from "./fixtures.ts";

const { When, Then } = createBdd(test);

const COMMIT = "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d";
const DAY = 24 * 60 * 60 * 1000;
const rows = (page: Page) => page.getByRole("list", { name: "Deployments" }).getByRole("listitem");

async function delivers(request: APIRequestContext, repo: string, branch: string, deleted: boolean) {
  const after = deleted ? "0".repeat(40) : COMMIT;
  const event = { ref: `refs/heads/${branch}`, after, deleted, repository: { full_name: repo } };
  const data = JSON.stringify(event);
  const signed = createHmac("sha256", process.env.WEFT_TEST_GITHUB_WEBHOOK ?? "")
    .update(data)
    .digest("hex");
  const headers = {
    "content-type": "application/json",
    "x-github-event": "push",
    "x-hub-signature-256": `sha256=${signed}`,
  };
  const answer = await request.post(`${URL}/v1/webhooks/github`, { headers, data });
  expect(answer.status(), await answer.text()).toBe(202);
}

When("GitHub says that {string} of {string} was deleted", async ({ request }, branch: string, repo: string) =>
  delivers(request, repo, branch, true),
);

When("GitHub says that {string} of {string} was pushed", async ({ request }, branch: string, repo: string) =>
  delivers(request, repo, branch, false),
);

Then("the newest deployment says the day it goes, 7 days from now, under its address", async ({ page, request }) => {
  const name = new globalThis.URL(page.url()).searchParams.get("name") ?? "";
  const listed = (await asOperator(request, "GET", `/v1/projects/${name}/deployments`)) as { goes_at?: number }[];
  const goes = listed[0]?.goes_at ?? 0;
  expect(Math.abs(goes - (Date.now() + 7 * DAY))).toBeLessThan(5 * 60 * 1000);
  const day = await page.evaluate(
    (at) => new Date(at).toLocaleDateString("en-GB", { day: "numeric", month: "long" }),
    goes,
  );
  const row = rows(page).first();
  const line = row.getByText(`Goes on ${day}: its branch was deleted on GitHub.`, { exact: true });
  await expect(line).toBeVisible();
  const [address, said] = await Promise.all([
    row.getByRole("link", { name: /^Open/ }).boundingBox(),
    line.boundingBox(),
  ]);
  if (!address || !said) throw new Error("the row has no address, or no line");
  expect(said.y).toBeGreaterThanOrEqual(address.y + address.height);
});

Then("the deployment before the newest shows its preview's address", async ({ page }) => {
  const addresses = rows(page).nth(1).getByRole("link");
  await expect(addresses.filter({ hasText: /--.+ ↗/ })).toHaveCount(1);
});

Then("no deployment says a day it goes", async ({ page }) => {
  await expect(rows(page).first()).toBeVisible();
  await expect(rows(page).filter({ hasText: "Goes on" })).toHaveCount(0);
});
