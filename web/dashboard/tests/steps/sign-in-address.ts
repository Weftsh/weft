// Steps for specs/features/dashboard/onboarding.feature: what the sign-in screen says at the hosted Weft's address, and
// at one that is not it. The browser is at that address, and this run's control plane answers every request
// it makes there, never the real one.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { test, URL as HERE } from "./fixtures.ts";
import { noSideways, picture, staysAsThePictureComes } from "./onboarding.ts";

const { When, Then } = createBdd(test);

/** The page of this run's control plane, at `host`. For the whole context, so what a step routes in the page is first. */
async function answeredAt(page: Page, host: string): Promise<string> {
  const at = `https://${host}`;
  await page.context().route(`${at}/**`, async (route) => {
    const response = await route.fetch({ url: route.request().url().replace(at, HERE) });
    await route.fulfill({ response });
  });
  return `${at}/`;
}

When("I open the dashboard at {string}", async ({ page }, host: string) => {
  await page.goto(await answeredAt(page, host));
});

When(
  "the code of the sign-in picture comes late at {string}, nothing on the sign-in screen moves",
  async ({ page }, host: string) => staysAsThePictureComes(page, await answeredAt(page, host)),
);

Then("right under {string} is {string}", async ({ page }, button: string, line: string) => {
  const below = page.getByText(line, { exact: true });
  await expect(below).toBeVisible();
  const [over, under] = [
    await page.getByRole("link", { name: button, exact: true }).boundingBox(),
    await below.boundingBox(),
  ];
  if (!over || !under) throw new Error(`"${button}" or "${line}" is not drawn`);
  expect(under.y - (over.y + over.height), "pixels between them").toBeCloseTo(12, 0);
});

Then("on the sign-in screen {string} leads to {string}", async ({ page }, link: string, href: string) => {
  await expect(page.getByRole("link", { name: link, exact: true })).toHaveAttribute("href", href);
});

Then("the sign-in screen has nothing to tick", async ({ page }) => {
  await expect(page.getByRole("link", { name: "Continue with GitHub", exact: true })).toBeVisible();
  await expect(page.getByRole("checkbox")).toHaveCount(0);
});

Then("the sign-in screen fits without sideways scroll at 320, 375 and 1280 in light and dark", async ({ page }) => {
  await expect(page.getByRole("link", { name: "Continue with GitHub", exact: true })).toBeVisible();
  await noSideways(page, [320, 375, 1280]);
});

// What fades is half there on its way, with too little contrast to read, as axe says: the picture's lines as they come
// in one after the other, and the button from one theme's colours to the other's.
async function stoodStill(page: Page): Promise<void> {
  await page.evaluate(() => Promise.all(document.getAnimations().map((animation) => animation.finished)));
}

When("the sign-in picture has come in", async ({ page }) => {
  await expect(picture(page)).toBeVisible();
  await stoodStill(page);
});

When("the browser asks for the dark theme", async ({ page }) => {
  await page.emulateMedia({ colorScheme: "dark" });
  await stoodStill(page);
});
