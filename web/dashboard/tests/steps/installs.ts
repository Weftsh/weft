// Steps for the installs in specs/features/dashboard/live-run-timeline.feature that go on while somebody leaves the
// servers or presses the other install button. "That server" is the one the scenario's Given connected.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { minutesPass } from "../page-clock.ts";
import { test } from "./fixtures.ts";
import { holdTheAnswer, letTheAnswerGo, row, thatServer } from "./servers.ts";
import { installWithPassword } from "./ssh-keys.ts";

const { When, Then } = createBdd(test);

const thatRow = (page: Page) => row(page, thatServer().id);

/** By the header's links, as a person does: the page is never loaded again. */
async function goTo(page: Page, name: "Projects" | "Servers"): Promise<void> {
  const link = page.getByRole("banner").getByRole("link", { name, exact: true });
  await link.click();
  await expect(link).toHaveAttribute("aria-current", "page");
  await expect(page.getByRole("heading", { name, level: 1 })).toBeVisible();
}

When("I go to the projects and come back to the servers", async ({ page }) => {
  await goTo(page, "Projects");
  await goTo(page, "Servers");
});

When("I go to the projects for {int} minutes and come back to the servers", async ({ page }, minutes: number) => {
  await goTo(page, "Projects");
  await minutesPass(page, minutes);
  await goTo(page, "Servers");
});

When("I go to the projects and Weft gives up before I come back to the servers", async ({ page }) => {
  await goTo(page, "Projects");
  const answered = page.waitForResponse(`**/v1/servers/${thatServer().id}/install`, { timeout: 30_000 });
  letTheAnswerGo();
  await (await answered).finished();
  await goTo(page, "Servers");
});

When("I install Weft on that server with a password, and Weft takes its time", async ({ page }) => {
  await holdTheAnswer(page);
  await installWithPassword(page, "not its password");
});

Then("its timer counts the {int} minutes I was away", async ({ page }, minutes: number) => {
  await expect(thatRow(page).locator("[data-elapsed]")).toHaveText(new RegExp(`^${minutes}m\\b`));
});

const WAYS = ["Install over SSH", "Install with the password"];

/** The install buttons on that server's row, by the words each shows while it can be pressed. */
function ways(page: Page) {
  const form = thatRow(page).getByRole("form", { name: "with a password" });
  return {
    "Install over SSH": thatRow(page).getByRole("button", { name: /^(Installing…|Install over SSH) on srv_/ }),
    "Install with the password": form.getByRole("button", { name: /^(Installing…|Install with the password)$/ }),
  };
}

Then("both ways to install that server wait for the one under way, {string}", async ({ page }, underWay: string) => {
  expect(WAYS).toContain(underWay);
  for (const [words, button] of Object.entries(ways(page))) {
    // The password's button is there only once its form is open.
    if (words !== underWay && (await button.count()) === 0) continue;
    await expect(button).toHaveText(words === underWay ? "Installing…" : words);
    await expect(button).toHaveAttribute("aria-disabled", "true");
  }
});

Then("either way to install that server can be pressed", async ({ page }) => {
  for (const [words, button] of Object.entries(ways(page))) {
    await expect(button).toHaveText(words);
    await expect(button).not.toHaveAttribute("aria-disabled", "true");
    await expect(button).toBeEnabled();
  }
});
