// A tool's answers that come late, held back in the browser until a step lets them go (decision 0211). They are made up
// here: the control plane answers a visitor 30 times a minute, which all scenarios share. The walk of `website` asks it.

import { expect, type Page } from "@playwright/test";

import { Then, When, state } from "./common";

const title = (productions: number) => `Next.js ×${productions} on Weft`;
const answer = (productions: number) => ({
  stack: { title: title(productions), lines: [`${productions} productions`] },
  total_usd: productions,
  fit: { rationale: `Room for ${productions}.` },
});
/** All the card says on the page, and the picture of it that is downloaded. */
const card = async (page: Page) =>
  (await page.locator("#vps-stack").innerText()) +
  (await page.locator("#vps-canvas").evaluate((drawn) => (drawn as HTMLCanvasElement).toDataURL("image/png")));

/** Holds back the answer for `productions`. What it gives lets that answer go, and returns once the page has read it. */
async function held(page: Page, productions: number): Promise<() => Promise<void>> {
  await page.evaluate(() => {
    const read = Response.prototype.json;
    const titles: string[] = [];
    Response.prototype.json = async function () {
      const body = await read.call(this);
      titles.push(body.stack?.title);
      return body;
    };
    Object.assign(window, { titlesRead: titles });
  });
  const gate = Promise.withResolvers<void>();
  await page.route("**/api/tools/vps-size*", async (route) => {
    const asked = route.request().postDataJSON().productions;
    if (asked === productions) await gate.promise;
    await route.fulfill({ json: answer(asked) });
  });
  return async () => {
    gate.resolve();
    await page.waitForFunction(
      (late) => (window as unknown as { titlesRead: string[] }).titlesRead.includes(late),
      title(productions),
    );
  };
}

/** Changes the productions, and returns once the page has asked for them. */
async function ask(page: Page, productions: number): Promise<void> {
  const asked = page.waitForRequest((request) => request.postDataJSON()?.productions === productions);
  await page.getByLabel("Productions").fill(String(productions));
  await asked;
}

When(
  "they change its productions to {int} and then to {int}, and the first change is answered last",
  async ({ page }, first: number, second: number) => {
    const letGo = await held(page, first);
    await ask(page, first);
    await ask(page, second);
    await expect(page.locator("#stack-title")).toHaveText(title(second));
    state.read = await card(page);
    await letGo();
  },
);

When(
  "they change its productions to {int} and then to {int}, and the first change is answered before the second is asked",
  async ({ page }, first: number, second: number) => {
    const letGo = await held(page, first);
    await ask(page, first);
    // The page's own clock stands still, so it does not ask again until a step says so.
    await page.clock.install();
    await page.clock.pauseAt(Date.now() + 60_000);
    await page.getByLabel("Productions").fill(String(second));
    await expect(page.locator("#vps-status")).toHaveText("Calculating…");
    await letGo();
  },
);

Then(
  "the stack card is still the one for {int} productions, under {string}",
  async ({ page }, productions: number, status: string) => {
    expect(await page.locator("#stack-title").innerText()).toBe(title(productions));
    expect(await page.locator("#vps-status").innerText()).toBe(status);
    await expect(page.locator("#vps-stack")).toBeVisible();
  },
);

Then("all of that card, and the picture they download, is as before the late answer came", async ({ page }) => {
  const saved = page.waitForEvent("download");
  await page.getByRole("button", { name: "Download stack card" }).click();
  await saved;
  expect(await card(page)).toBe(state.read);
});

Then(
  "the stack card becomes the one for {int} productions once the page has asked",
  async ({ page }, productions: number) => {
    await page.clock.resume();
    await expect(page.locator("#stack-title")).toHaveText(title(productions));
    await expect(page.locator("#vps-status")).toHaveText("Updated.");
  },
);
