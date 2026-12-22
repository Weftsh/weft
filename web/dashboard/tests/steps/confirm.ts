// Steps for removing anything behind `Confirm` (a variable, a domain, a bypass token): its name typed before it
// goes, and the button marked for a person when a browser agent drives the page. The helpers take the dialog's verb
// ("Remove", "Revoke") for steps elsewhere whose subject is not in the scenario's words (a token's made-up id).

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { test } from "./fixtures.ts";

const { When, Then } = createBdd(test);

const dialog = (page: Page) => page.getByRole("alertdialog");

export async function startConfirming(
  page: Page,
  verb: string,
  subject: string,
  triggerName = `${verb} ${subject}`,
): Promise<void> {
  await page.getByRole("button", { name: triggerName }).click();
  await expect(dialog(page)).toBeVisible();
  await expect.poll(() => onScreen(page), { message: "the dialog lies wholly on screen" }).toBe(true);
}

// A person reads what they confirm: the dialog lies wholly inside the window and does not scroll sideways
// (PR #83: a long URL subject + `whitespace-nowrap` confirm label overflowed at 375px). The UI SDK's
// `@layer ui-sdk`, declared after Tailwind's layers, once undid its centring and left it at the top left
// with its title above the page.
async function onScreen(page: Page): Promise<boolean> {
  const open = dialog(page);
  const box = await open.boundingBox();
  const window = page.viewportSize();
  if (!box || !window) return false;
  // Sub-pixel rounding on transformed dialogs: allow 1px of slack on each edge.
  const slack = 1;
  const inView =
    box.x >= -slack &&
    box.y >= -slack &&
    box.x + box.width <= window.width + slack &&
    box.y + box.height <= window.height + slack;
  if (!inView) return false;
  const overflow = await open.evaluate((el) => el.scrollWidth - el.clientWidth);
  return overflow <= 0;
}

export async function typeAndConfirm(
  page: Page,
  verb: string,
  subject: string,
  confirmName = `${verb} ${subject}`,
): Promise<void> {
  await dialog(page).getByLabel(`Type ${subject} to confirm`).fill(subject);
  await dialog(page).getByRole("button", { name: confirmName }).click();
  await expect(dialog(page)).toHaveCount(0);
}

export async function staysShutUntilTyped(
  page: Page,
  verb: string,
  subject: string,
  confirmName = `${verb} ${subject}`,
): Promise<void> {
  const button = dialog(page).getByRole("button", { name: confirmName });
  const typed = dialog(page).getByLabel(`Type ${subject} to confirm`);
  await expect(button).toBeDisabled();
  await typed.fill(subject.slice(0, -1));
  await expect(button).toBeDisabled();
  await typed.fill(subject);
  await expect(button).toBeEnabled();
  await typed.fill("");
}

When("I start removing {string}", async ({ page }, subject: string) => {
  await startConfirming(page, "Remove", subject);
});

When("I type {string} and remove it", async ({ page }, subject: string) => {
  await typeAndConfirm(page, "Remove", subject);
});

Then("removing stays shut until {string} is typed", async ({ page }, subject: string) => {
  await staysShutUntilTyped(page, "Remove", subject);
});

Then("removing is marked for a person to confirm", async ({ page }) => {
  const remove = dialog(page).getByRole("button", { name: /^Remove / });
  await expect(remove).toHaveAttribute("data-agent-confirm", /\w/);
});

Then("the remove dialog says Weft leaves the machine and only takes itself off", async ({ page }) => {
  const open = dialog(page);
  await expect(open.getByText("Infrastructure")).toBeVisible();
  await expect(open.getByText(/does not delete the VM/)).toBeVisible();
  await expect(open.getByText("Billing")).toBeVisible();
});
