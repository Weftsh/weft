// Steps for specs/features/dashboard/feedback.feature: verifying the single Feedback button,
// modal submission payload, success/error states, and accessibility at desktop and phone widths.

import { expect } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { test } from "./fixtures.ts";

const { Before, When, Then } = createBdd(test);

const DESKTOP = { width: 1280, height: 800 };
const PHONE = { width: 375, height: 844 };

interface RecordedFeedback {
  readonly category?: string;
  readonly message?: string;
  readonly page?: string;
}

const state: { sent: RecordedFeedback | undefined; status: number } = {
  sent: undefined,
  status: 204,
};

Before(() => {
  state.sent = undefined;
  state.status = 204;
});

When("the feedback endpoint answers {int}", async ({ page }, status: number) => {
  state.status = status;
  await page.route("**/v1/feedback", (route) => route.fulfill({ status }));
});

Then("I see one Feedback button on desktop and on a phone", async ({ page }) => {
  for (const size of [DESKTOP, PHONE]) {
    await page.setViewportSize(size);
    const buttons = page.getByRole("button", { name: "Feedback", exact: true });
    await expect(buttons, `at ${size.width}px`).toHaveCount(1);
    await expect(buttons.first(), `at ${size.width}px`).toBeVisible();
  }
  await page.setViewportSize(DESKTOP);
});

When("I open the Feedback dialog", async ({ page }) => {
  await page.getByRole("button", { name: "Feedback", exact: true }).click();
  await expect(page.getByRole("dialog", { name: "Send feedback" })).toBeVisible();
});

When("I open the Feedback dialog by keyboard", async ({ page }) => {
  await page.getByRole("button", { name: "Feedback", exact: true }).press("Enter");
  await expect(page.getByRole("dialog", { name: "Send feedback" })).toBeVisible();
});

Then("the keyboard is in the Feedback dialog", async ({ page }) => {
  const dialog = page.getByRole("dialog", { name: "Send feedback" });
  await expect(dialog).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(dialog.getByRole("button", { name: "Close feedback dialog" })).toBeFocused();
});

Then("closing it with Escape puts the keyboard back on the Feedback button", async ({ page }) => {
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog", { name: "Send feedback" })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Feedback", exact: true })).toBeFocused();
});

When(
  "I open the Feedback dialog and submit a {string} saying {string}",
  async ({ page }, categoryLabel: string, message: string) => {
    if (state.status === 204) {
      await page.route("**/v1/feedback", async (route) => {
        const body = route.request().postDataJSON() as RecordedFeedback;
        state.sent = body;
        await route.fulfill({ status: 204 });
      });
    }
    await page.getByRole("button", { name: "Feedback", exact: true }).click();
    const dialog = page.getByRole("dialog", { name: "Send feedback" });
    await expect(dialog).toBeVisible();
    await dialog.getByLabel("Category").selectOption({ label: categoryLabel });
    await dialog.getByLabel("Details").fill(message);
    await dialog.getByRole("button", { name: "Send feedback" }).click();
  },
);

Then(
  "the feedback request carried category {string}, message {string}, and page {string}",
  async ({}, category: string, message: string, pagePath: string) => {
    expect(state.sent).toEqual({ category, message, page: pagePath });
  },
);
