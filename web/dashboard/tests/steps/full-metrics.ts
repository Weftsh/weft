// Steps for specs/features/dashboard/metrics.feature that read what each server's router keeps (decision 0099): the
// router's answers come from the stand-in in `routers.ts`.

import { expect } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { test } from "./fixtures.ts";
import { minutesAsked, routersDoNotAnswer, routersKeep, totals } from "./routers.ts";

const { Given, Then } = createBdd(test);

const HOUR_MS = 3_600_000;

Given(
  "the server's router kept {int} requests to {string} and {int} to {string} in the last hour, the slowest {string} in {int} ms",
  async ({ page }, busy: number, busyRoute: string, quiet: number, quietRoute: string, request: string, ms: number) => {
    const [method = "GET", path = "/"] = request.split(" ");
    const at = Date.now() - 120_000;
    await routersKeep(page, {
      points: [{ at: at - (at % 60_000), totals: totals(busy + quiet) }],
      routes: [
        { route: busyRoute, totals: totals(busy, ms * 1_000) },
        { route: quietRoute, totals: totals(quiet) },
      ],
      slowest: [
        { at, deployment: "dpl_stand_in", method, path, status: 200, micros: ms * 1_000 },
        { at, deployment: "dpl_stand_in", method: "GET", path: quietRoute, status: 503, micros: 9_000 },
      ],
    });
  },
);

Given("the server's router kept {int} requests ten days ago", async ({ page }, requests: number) => {
  const tenDaysAgo = Math.floor(Date.now() / HOUR_MS) * HOUR_MS - 240 * HOUR_MS;
  await routersKeep(page, {
    points: [{ at: tenDaysAgo, totals: totals(requests) }],
    routes: [{ route: "/", totals: totals(requests) }],
    slowest: [
      { at: tenDaysAgo + 1_000, deployment: "dpl_stand_in", method: "GET", path: "/", status: 200, micros: 8_000 },
    ],
  });
});

Given("the server's router does not answer", async ({ page }) => {
  await routersDoNotAnswer(page);
});

Then(
  "the busiest routes are {string} with {int} requests and {string} with {int}",
  async ({ page }, first: string, firstCount: number, second: string, secondCount: number) => {
    const rows = page.getByRole("region", { name: /'s busiest routes$/ }).getByRole("row");
    await expect(rows.nth(1).getByRole("rowheader")).toHaveText(first);
    await expect(rows.nth(1).getByRole("cell").first()).toHaveText(String(firstCount));
    await expect(rows.nth(2).getByRole("rowheader")).toHaveText(second);
    await expect(rows.nth(2).getByRole("cell").first()).toHaveText(String(secondCount));
  },
);

Then("the slowest request is {string}, which took {string}", async ({ page }, request: string, took: string) => {
  const slowest = page
    .getByRole("region", { name: /'s slowest requests$/ })
    .getByRole("row")
    .nth(1);
  await expect(slowest.getByRole("rowheader")).toHaveText(request);
  await expect(slowest.getByRole("cell").first()).toHaveText(took);
});

Then("the page asked the server's router for the last {int} minutes", async ({ page }, minutes: number) => {
  await expect.poll(() => minutesAsked(page)).toContain(minutes);
});
