// Site UI/API/visual guardrails (specs/features/site/guardrails.feature, WEF-84).

import {
  assertNoHorizontalOverflow,
  GUARDRAIL_VIEWPORTS,
  uaStyledButtons,
  watchPage,
  type PageHealth,
} from "@weft/guardrails";
import { expect, type Page } from "@playwright/test";

import { PATHS, Then, When } from "./common";

const CALC = "/tools/vercel-calculator?team_seats=3&monthly_bandwidth_gb=200";

/** Paths opened under the gate, including a calculator URL that hits the live tools API. */
const GUARD_PATHS = [...PATHS, CALC];

interface Tour {
  health: PageHealth;
  uaButtons: string[];
}

const tour: { current: Tour | undefined } = { current: undefined };

When("a visitor opens each marketing and tools page under the guardrails", async ({ page }) => {
  const health = watchPage(page);
  const uaButtons: string[] = [];
  for (const path of GUARD_PATHS) {
    await page.goto(path, { waitUntil: "networkidle" });
    // Calculator restores URL state and POSTs; wait for its status line when on that page.
    if (path.startsWith("/tools/vercel-calculator")) {
      await expect(page.locator("#calc-compare")).toBeVisible({ timeout: 15_000 });
    }
    if (path === "/tools/vps-size") {
      await expect(page.locator("#vps-stack")).toBeVisible({ timeout: 15_000 });
    }
    if (path === "/tools/nextjs-dockerfile") {
      await expect(page.locator("#df-out")).toBeVisible({ timeout: 15_000 });
    }
    for (const finding of await uaStyledButtons(page)) {
      uaButtons.push(`${path}: ${finding.html} (bg=${finding.backgroundColor}, border=${finding.borderTopStyle})`);
    }
  }
  tour.current = { health, uaButtons };
});

Then("no visible button uses the browser's default face", () => {
  expect(tour.current, "the guardrails When ran").toBeDefined();
  expect(tour.current!.uaButtons, "UA-default buttons").toEqual([]);
});

Then("no page request answered 4xx or 5xx", () => {
  expect(tour.current, "the guardrails When ran").toBeDefined();
  expect(tour.current!.health.failedResponses, "xhr/fetch 4xx/5xx").toEqual([]);
});

Then("the console held no error and no page threw", () => {
  expect(tour.current, "the guardrails When ran").toBeDefined();
  expect(tour.current!.health.consoleErrors, "console.error").toEqual([]);
  expect(tour.current!.health.pageErrors, "pageerror").toEqual([]);
});

Then("no page scrolls sideways at the guardrail widths", async ({ page }) => {
  expect(tour.current, "the guardrails When ran").toBeDefined();
  for (const path of GUARD_PATHS) {
    await page.goto(path);
    await assertNoHorizontalOverflow(page, GUARDRAIL_VIEWPORTS);
  }
});

/** Exported for unit-style reuse in other site steps if needed. */
export async function collectUaButtons(page: Page, path: string): Promise<string[]> {
  const found = await uaStyledButtons(page);
  return found.map((f) => `${path}: ${f.html}`);
}
