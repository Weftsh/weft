// Dashboard UI/API/visual guardrails (specs/features/dashboard/guardrails.feature, WEF-84).

import {
  assertListboxRowsLeftAligned,
  assertNoHorizontalOverflow,
  drawnAsTheySay,
  GUARDRAIL_VIEWPORTS,
  uaStyledButtons,
  watchPage,
  type PageHealth,
} from "@weft/guardrails";
import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { reveal, test } from "./fixtures.ts";
import { type Opened, pagesNamed } from "./page-reads.ts";

const { When, Then } = createBdd(test);

interface Tour {
  health: PageHealth;
  uaButtons: string[];
  drawn: { filled: number; ticks: number; lost: string[] };
  /** The pages it opened, a page's first tab for all of them: what is looked at for sideways scroll. */
  pages: readonly Opened[];
  openedPicker: boolean;
}

const tour: { current: Tour | undefined } = { current: undefined };

async function signIn(page: Page, login: string): Promise<void> {
  await page.goto("/");
  await page.getByRole("link", { name: "Continue with GitHub" }).click();
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
}

/** Signs in and watches the page from there. */
async function begin(
  page: Page,
  login: string,
): Promise<{ made: Tour; noteButtons: (label: string) => Promise<void> }> {
  // Sign in first: the signed-out shell probes /v1/me with 401 before a session exists.
  await signIn(page, login);
  const made: Tour = {
    health: watchPage(page),
    uaButtons: [],
    drawn: { filled: 0, ticks: 0, lost: [] },
    pages: [],
    openedPicker: false,
  };
  const noteButtons = async (label: string) => {
    for (const finding of await uaStyledButtons(page)) {
      made.uaButtons.push(
        `${label}: ${finding.html} (bg=${finding.backgroundColor}, border=${finding.borderTopStyle})`,
      );
    }
    const here = await drawnAsTheySay(page);
    made.drawn.filled += here.filled;
    made.drawn.ticks += here.ticks;
    made.drawn.lost.push(...here.lost.map((said) => `${label}: ${said}`));
  };
  return { made, noteButtons };
}

When(
  /^I open (every .+) under the guardrails signed in as "([^"]+)"$/,
  async ({ page }, pages: string, login: string) => {
    const { made, noteButtons } = await begin(page, login);
    // Plan and Alerts are absent on this control plane. Webhooks is always on the Team page, so it stays in the tour.
    const surfaces = pagesNamed(pages).filter(({ tab, name }) => !tab || (name !== "Plan" && name !== "Alerts"));
    for (const { href } of surfaces) {
      await page.goto(href);
      await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
      await noteButtons(href);
    }
    tour.current = { ...made, pages: surfaces.filter(({ tab }, at) => !tab || at === 0) };
  },
);

When(
  "I open the picker of repositories under the guardrails signed in as {string}",
  async ({ page }, login: string) => {
    const { made, noteButtons } = await begin(page, login);
    await noteButtons("/");
    await reveal(page, "New project");
    const install = page
      .getByRole("link", { name: "Install Weft's GitHub App" })
      .or(page.getByRole("link", { name: "Install it on more" }));
    await expect(install.first()).toBeVisible({ timeout: 15_000 });
    await install.first().click();
    await page.getByLabel("Account").fill(login);
    await page.getByLabel("Private repositories, by name, separated by spaces").fill("guardrail-notes");
    await page.getByRole("button", { name: "Install" }).click();
    await page.getByLabel("GitHub login").fill(login);
    await page.getByRole("button", { name: "Sign in" }).click();
    await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
    await reveal(page, "New project");
    const list = page.getByRole("listbox", { name: "Repositories Weft can read" });
    await expect(list.getByRole("option").filter({ hasText: "guardrail-notes" })).toHaveCount(1, {
      timeout: 15_000,
    });
    await noteButtons("new-project");

    tour.current = { ...made, openedPicker: true };
  },
);

Then("no visible button uses the browser's default face", () => {
  expect(tour.current, "the guardrails When ran").toBeDefined();
  expect(tour.current!.uaButtons, "UA-default buttons").toEqual([]);
});

// The pages themselves have no checkbox or radio button as they open, and nor has the picker: there it says "button".
Then(/^every button(, checkbox and radio button)? is drawn as its own classes say$/, ({}, ticks?: string) => {
  expect(tour.current, "the guardrails When ran").toBeDefined();
  expect(tour.current!.drawn.lost, "controls that lost their look").toEqual([]);
  // Judged on a page with none, this would hold nothing.
  expect(tour.current!.drawn.filled, "buttons with a background on the tour").toBeGreaterThan(0);
  if (ticks) expect(tour.current!.drawn.ticks, "checkboxes and radio buttons on the tour").toBeGreaterThan(0);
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
  expect(tour.current!.pages, "pages to look at").not.toEqual([]);
  for (const { href } of tour.current!.pages) {
    await page.goto(href);
    await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
    await assertNoHorizontalOverflow(page, GUARDRAIL_VIEWPORTS, 800);
  }
});

Then("list and picker rows stay left-aligned", async ({ page }) => {
  expect(tour.current?.openedPicker, "picker was opened with options").toBe(true);
  await page.goto("/");
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
  await reveal(page, "New project");
  const list = page.getByRole("listbox", { name: "Repositories Weft can read" });
  await expect(list.getByRole("option").first()).toBeVisible({ timeout: 15_000 });
  await assertListboxRowsLeftAligned(page, list);
});
