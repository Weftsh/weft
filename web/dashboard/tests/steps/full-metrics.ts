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

/** Eight named routes plus the router's `(other)`, with slow requests of each status class, for the three upgrades. */
Given("the server's router kept a rich hour for the metrics upgrades", async ({ page }) => {
  const at = Date.now() - 120_000;
  const minute = at - (at % 60_000);
  const named = [
    ["/orders/:id", 120, 42_000],
    ["/", 80, 12_000],
    ["/cart", 60, 18_000],
    ["/search", 45, 22_000],
    ["/account", 30, 9_000],
    ["/api/pay", 25, 55_000],
    ["/about", 12, 4_000],
    ["/health", 8, 1_000],
  ] as const;
  await routersKeep(page, {
    points: [
      {
        at: minute,
        totals: {
          ...totals(380, 42_000),
          client_errors: 4,
          server_errors: 2,
          p50_us: 8_000,
          p95_us: 42_000,
        },
      },
      {
        at: minute - 60_000,
        totals: { ...totals(40, 20_000), p50_us: 5_000, p95_us: 20_000 },
      },
    ],
    routes: [
      ...named.map(([route, requests, p95]) => ({ route, totals: totals(requests, p95) })),
      { route: "(other)", totals: totals(15, 30_000, 1) },
    ],
    slowest: [
      { at, deployment: "dpl_stand_in", method: "GET", path: "/orders/1234", status: 200, micros: 640_000 },
      { at, deployment: "dpl_stand_in", method: "POST", path: "/api/pay", status: 500, micros: 420_000 },
      { at, deployment: "dpl_stand_in", method: "GET", path: "/missing", status: 404, micros: 180_000 },
    ],
  });
});

Then(
  "the busiest routes are {string} with {int} requests and {string} with {int}",
  async ({ page }, first: string, firstCount: number, second: string, secondCount: number) => {
    const rows = page.getByRole("region", { name: /'s busiest routes$/ }).locator("li");
    await expect(rows.nth(0)).toContainText(first);
    await expect(rows.nth(0)).toContainText(String(firstCount));
    await expect(rows.nth(1)).toContainText(second);
    await expect(rows.nth(1)).toContainText(String(secondCount));
  },
);

Then("the slowest request is {string}, which took {string}", async ({ page }, request: string, took: string) => {
  const slowest = page
    .getByRole("region", { name: /'s slowest requests$/ })
    .locator("li")
    .first();
  await expect(slowest).toContainText(request);
  await expect(slowest).toContainText(took);
  await expect(slowest.getByRole("meter")).toBeVisible();
});

Then("the page asked the server's router for the last {int} minutes", async ({ page }, minutes: number) => {
  await expect.poll(() => minutesAsked(page)).toContain(minutes);
});

Then("the metrics upgrades stay calm at desktop and phone widths in light and dark", async ({ page }) => {
  const widths = [1280, 768, 414, 390, 375];
  const until = Date.now() + 100_000;
  let [loads, resizes] = [0, 0];
  while (Date.now() < until) {
    await page.setViewportSize({ width: 1280, height: 720 });
    await page.emulateMedia({ colorScheme: null });
    await page.reload();
    await expect(page.getByText("Answer latency (p50 → p95)")).toBeVisible();
    loads++;
    for (const colorScheme of ["light", "dark"] as const) {
      await page.emulateMedia({ colorScheme });
      for (const width of widths) {
        await page.setViewportSize({ width, height: 900 });
        await expect(page.getByText("Other")).toBeVisible();
        await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
        resizes++;
      }
    }
  }
  console.log(`TRIED ${loads} loads ${resizes} resizes`);
  for (const colorScheme of ["light", "dark"] as const) {
    await page.emulateMedia({ colorScheme });
    for (const width of widths) {
      await page.setViewportSize({ width, height: 900 });
      await expect(page.getByText("Answer latency (p50 → p95)")).toBeVisible();
      await expect(page.getByRole("img", { name: /busiest routes by share/ })).toBeVisible();
      await expect(page.getByText("Other")).toBeVisible();
      await expect(page.getByRole("button", { name: /Show all \d+ routes/ })).toBeVisible();
      const slowest = page.getByRole("region", { name: /'s slowest requests$/ });
      await expect(slowest.getByRole("meter")).toHaveCount(3);
      const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
      expect(overflow, `sideways scroll at ${width}px ${colorScheme}`).toBeLessThanOrEqual(0);
    }
  }
  await page.getByRole("button", { name: /Show all \d+ routes/ }).click();
  await expect(page.getByRole("region", { name: /every route$/ })).toBeVisible();
  await expect(page.getByRole("button", { name: "Hide full table" })).toHaveAttribute("aria-expanded", "true");
});
