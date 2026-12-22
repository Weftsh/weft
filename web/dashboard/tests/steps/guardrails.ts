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
import { expect } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { TABS, TEAM_TABS } from "../../src/links.ts";
import { startConfirming } from "./confirm.ts";
import { reveal, test } from "./fixtures.ts";

const { When, Then } = createBdd(test);

/** Long unbroken path token: `break-words` alone fails in Grid; `wrap-anywhere` must hold (PR #83 / #150). */
const LONG_UNBROKEN = "https://hooks.example.com/wh_0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";

interface Tour {
  health: PageHealth;
  uaButtons: string[];
  drawn: { filled: number; ticks: number; lost: string[] };
  openedPicker: boolean;
}

const tour: { current: Tour | undefined } = { current: undefined };

async function signIn(page: import("@playwright/test").Page, login: string): Promise<void> {
  await page.goto("/");
  await page.getByRole("link", { name: "Continue with GitHub" }).click();
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
}

When("I open each dashboard surface under the guardrails signed in as {string}", async ({ page }, login: string) => {
  // Sign in first: the signed-out shell probes /v1/me with 401 before a session exists.
  await signIn(page, login);
  const health = watchPage(page);
  const uaButtons: string[] = [];
  const drawn = { filled: 0, ticks: 0, lost: [] as string[] };
  const noteButtons = async (label: string) => {
    for (const finding of await uaStyledButtons(page)) {
      uaButtons.push(`${label}: ${finding.html} (bg=${finding.backgroundColor}, border=${finding.borderTopStyle})`);
    }
    const here = await drawnAsTheySay(page);
    drawn.filled += here.filled;
    drawn.ticks += here.ticks;
    drawn.lost.push(...here.lost.map((said) => `${label}: ${said}`));
  };

  await noteButtons("/");

  const surfaces = [
    "/",
    "/servers/",
    "/networks/",
    "/marketplace/",
    // Plan and Alerts are absent on this control plane. Webhooks is always on the Team page, so it stays in the tour.
    ...TEAM_TABS.filter((tab) => tab.id !== "plan" && tab.id !== "alerts").map((tab) => `/team/?tab=${tab.id}`),
    ...TABS.map((tab) => `/project/?name=guard&tab=${tab.id}`),
  ];
  for (const path of surfaces) {
    await page.goto(path);
    await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
    await noteButtons(path);
  }

  await page.goto("/");
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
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

  tour.current = { health, uaButtons, drawn, openedPicker: true };
});

Then("no visible button uses the browser's default face", () => {
  expect(tour.current, "the guardrails When ran").toBeDefined();
  expect(tour.current!.uaButtons, "UA-default buttons").toEqual([]);
});

Then("every button, checkbox and radio button is drawn as its own classes say", () => {
  expect(tour.current, "the guardrails When ran").toBeDefined();
  expect(tour.current!.drawn.lost, "controls that lost their look").toEqual([]);
  // Judged on a page with none, this would hold nothing.
  expect(tour.current!.drawn.filled, "buttons with a background on the tour").toBeGreaterThan(0);
  expect(tour.current!.drawn.ticks, "checkboxes and radio buttons on the tour").toBeGreaterThan(0);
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
  for (const path of ["/", "/servers/", "/networks/", "/marketplace/", "/team/", "/project/?name=guard"]) {
    await page.goto(path);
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

When("I open the team's webhooks at 375px signed in as {string}", async ({ page }, login: string) => {
  await page.setViewportSize({ width: 375, height: 844 });
  await page.goto("/team/?tab=webhooks");
  // Sign in on this URL (do not leave for `/`): the tab query must survive the OAuth round-trip.
  await page.getByRole("link", { name: "Continue with GitHub" }).click();
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
  await expect(page.getByRole("heading", { name: "Webhooks" })).toBeVisible();
});

Then("the one-time secret Command and the page do not scroll sideways", async ({ page }) => {
  const secret = page.getByRole("status").filter({ hasText: "shown once" });
  await expect(secret).toBeVisible();
  await expect(secret).toContainText(LONG_UNBROKEN);
  const figure = secret.locator("figure");
  await expect(figure).toBeVisible();
  const cardOverflow = await figure.evaluate((el) => el.scrollWidth - el.clientWidth);
  expect(cardOverflow, "Command figure horizontal overflow").toBeLessThanOrEqual(0);
  const pageOverflow = await page.evaluate(
    () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
  );
  expect(pageOverflow, "page horizontal overflow at 375px with Command").toBeLessThanOrEqual(0);
});

When("I start removing the long unbroken webhook URL", async ({ page }) => {
  // Accessible name stays `${verb} ${subject}` even when confirmLabel is short (PR #83 overflow).
  await startConfirming(page, "Remove", LONG_UNBROKEN);
});

Then("the open confirm dialog and the page do not scroll sideways", async ({ page }) => {
  const open = page.getByRole("alertdialog");
  await expect(open).toBeVisible();
  await expect(open).toContainText(LONG_UNBROKEN);
  const dialogOverflow = await open.evaluate((el) => el.scrollWidth - el.clientWidth);
  expect(dialogOverflow, "alertdialog horizontal overflow").toBeLessThanOrEqual(0);
  const pageOverflow = await page.evaluate(
    () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
  );
  expect(pageOverflow, "page horizontal overflow at 375px with Confirm").toBeLessThanOrEqual(0);
  // Wrap path keeps single-line confirms at Cancel's 40px (`min-h-10`), not a shorter `h-auto` alone.
  const footerHeights = await open.evaluate((el) =>
    [...el.querySelectorAll("button")].map((b) => Math.round(b.getBoundingClientRect().height)),
  );
  expect(footerHeights.length, "Confirm footer Cancel + confirm").toBe(2);
  for (const height of footerHeights) {
    expect(height, `Confirm footer button height at 375px (${height}px)`).toBeGreaterThanOrEqual(40);
  }
});
