// Steps for a button on a server's row while Weft works on what it asked for (specs/features/dashboard: servers and
// ssh-keys): its words say so then, and its name must hold them, or nobody who speaks the words they see can press it.
// The answer is held until the scenario says it comes, so the button is looked at while it works.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { test } from "./fixtures.ts";
import { row, thatServer } from "./servers.ts";

const { When, Then } = createBdd(test);

/** What each button asks of Weft, by the words it shows before it is pressed. */
const ASKS: Readonly<Record<string, string>> = {
  Diagnose: "diagnose",
  "Stop draining": "undrain",
  "Rotate key": "rotate-key",
};

const answers = new WeakMap<Page, () => void>();

async function press(page: Page, words: string, id: string): Promise<void> {
  const asks = ASKS[words];
  if (!asks) throw new Error(`no button is known to say "${words}"`);
  const held = new Promise<void>((resolve) => answers.set(page, resolve));
  await page.route(`**/v1/servers/${id}/${asks}`, async (route) => held.then(() => route.continue()), { times: 1 });
  await row(page, id).getByRole("button").filter({ hasText: words }).click();
}

When("I press {string} on {string}, and Weft takes its time", async ({ page }, words: string, id: string) => {
  await press(page, words, id);
});

When("I press {string} on that server, and Weft takes its time", async ({ page }, words: string) => {
  await press(page, words, thatServer().id);
});

// Found by what it shows, so that a name without those words is what fails.
const atWork = (page: Page, words: string) => page.getByRole("button").filter({ hasText: words });

Then("the button says {string} while Weft works", async ({ page }, words: string) => {
  await expect(atWork(page, words)).toHaveText(words);
  await expect(atWork(page, words)).toHaveAttribute("aria-busy", "true");
});

async function named(page: Page, words: string, id: string): Promise<void> {
  await expect(atWork(page, words)).toHaveAccessibleName(new RegExp(`^${words} .*\\b${id}$`));
}

Then("the name of the button that says {string} holds {string} too", async ({ page }, words: string, id: string) => {
  await named(page, words, id);
});

Then("the name of the button that says {string} holds that server's id too", async ({ page }, words: string) => {
  await named(page, words, thatServer().id);
});

When("Weft answers", ({ page }) => {
  const answer = answers.get(page);
  if (!answer) throw new Error("the scenario held no answer back");
  answer();
});
