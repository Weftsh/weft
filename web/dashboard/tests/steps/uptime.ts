// Steps for specs/features/dashboard/uptime.feature: whether production is up, beside its address. Weft checks once
// a minute, a second into it, so a scenario that needs a check answers the page's read of `uptime.get` itself, with
// what the control plane would say after one; the project and its production are the real control plane's.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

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

/** The address and what is said beside it (header row: LiveUrl + Uptime; not the nested LiveUrl or deploy list). */
const besideTheAddress = (page: Page) =>
  page.locator("span.flex.min-w-0.flex-wrap.items-center.gap-2", {
    has: page.getByRole("link", { name: /↗$/ }),
  });

Then("beside production's address I see {string}", async ({ page }, text: string) => {
  await expect(besideTheAddress(page)).toContainText(text);
});

Then("beside production's address I see nothing of uptime", async ({ page }) => {
  await expect(besideTheAddress(page)).toBeVisible();
  await expect(besideTheAddress(page)).not.toContainText(/\bUp\b|Down for/);
});

Then("pointing at it says {string}", async ({ page }, text: string) => {
  await expect(page.locator("[title^='Production']")).toHaveAttribute("title", new RegExp(text));
});

Given(
  "Weft's checks have found {string} down for {int} minutes with {string}",
  async ({ page }, name: string, minutes: number, reason: string) => {
    const since = Date.now() - minutes * 60_000 - 5_000;
    await checksSay(page, name, {
      status: "down",
      since,
      answered: 53,
      checked: 60,
      outages: [{ started: since, reason }],
    });
    downSince.set(name, since);
  },
);

const downSince = new Map<string, number>();

const whyDown = (page: Page) => page.locator("details", { has: page.locator("summary[aria-label^='Down for']") });

Then("the reason it is down is not shown until asked", async ({ page }) => {
  await expect(whyDown(page).getByRole("note")).toBeHidden();
});

When("I open why it is down", async ({ page }) => {
  await whyDown(page).locator("summary").click();
});

Then(
  "the reason it is down says {string} and since when in this browser's time zone",
  async ({ page }, text: string) => {
    const note = whyDown(page).getByRole("note");
    await expect(note).toBeVisible();
    await expect(note).toContainText(text);
    const since = [...downSince.values()].at(-1) ?? 0;
    const [date, time] = await page.evaluate((at) => {
      const when = new Date(at);
      return [
        when.toLocaleDateString("en-GB", { day: "numeric", month: "short" }),
        when.toLocaleTimeString("en-GB", {
          hour: "2-digit",
          minute: "2-digit",
          hour12: false,
          timeZoneName: "short",
        }),
      ];
    }, since);
    // With its date once midnight has passed since: `localTime`'s own test holds when.
    const literally = (words = "") => words.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    await expect(note).toContainText(new RegExp(`since (${literally(date)}, )?${literally(time)}`));
  },
);
