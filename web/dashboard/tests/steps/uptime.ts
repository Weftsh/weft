// Steps for specs/features/dashboard/uptime.feature: whether production is up, beside its address. Weft checks once
// a minute, a second into it, so a scenario that needs a check answers the page's read of `uptime.get` itself, with
// what the control plane would say after one; the project and its production are the real control plane's.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { test } from "./fixtures.ts";

const { Given, Then } = createBdd(test);

async function checksSay(page: Page, name: string, said: object): Promise<void> {
  const view = { url: `https://${name}.weft.localhost/`, answered: 0, checked: 0, checks: [], outages: [], ...said };
  await page.route(`**/v1/projects/${name}/uptime`, (route) => route.fulfill({ json: view }));
}

/** Today at `hh:mm` in this machine's time zone, which the browser it starts shares. */
function today(hhmm: string): number {
  const [hours, minutes] = hhmm.split(":").map(Number);
  const at = new Date();
  at.setHours(hours ?? 0, minutes ?? 0, 0, 0);
  return at.getTime();
}

Given("Weft has not checked {string} yet", async ({ page }, name: string) => {
  await checksSay(page, name, {});
});

Given("Weft's checks find {string} up", async ({ page }, name: string) => {
  await checksSay(page, name, { status: "up", since: Date.now() - 3_600_000, answered: 60, checked: 60 });
});

Given(
  "Weft's checks have found {string} down since {word} with {string}",
  async ({ page }, name: string, hhmm: string, reason: string) => {
    const since = today(hhmm);
    const outages = [{ started: since, reason }];
    await checksSay(page, name, { status: "down", since, answered: 58, checked: 60, outages });
  },
);

/** The address and what is said beside it. */
const besideTheAddress = (page: Page) => page.locator("span", { has: page.getByRole("link", { name: /↗$/ }) });

Then("beside production's address I see {string}", async ({ page }, text: string) => {
  await expect(besideTheAddress(page)).toContainText(text);
});

Then("beside production's address I see nothing of uptime", async ({ page }) => {
  await expect(besideTheAddress(page)).toBeVisible();
  await expect(besideTheAddress(page)).not.toContainText(/\bUp\b|Down since/);
});

Then("pointing at it says {string}", async ({ page }, text: string) => {
  await expect(page.locator("[title^='Production']")).toHaveAttribute("title", new RegExp(text));
});
