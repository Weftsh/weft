// The name woven across the end of every page (src/scripts/woven-name.ts), as visitors meet it. What is on the screen
// is read as a visitor sees it: in pixels, never by the classes the script sets.

import { expect, type Browser, type Page } from "@playwright/test";

import { DESKTOP, Then, When } from "./common";

const met: { page?: Page } = {};

const nameOf = (page: Page) => page.locator("footer > [aria-hidden=true]");
const comeToIt = (page: Page) => page.evaluate(() => scrollTo(0, document.documentElement.scrollHeight));

/** The name as it stands on the screen. */
async function look(page: Page): Promise<string> {
  return (await nameOf(page).screenshot()).toString("base64");
}

/** The name as it is served, with nothing to move it: what every other visitor's must come to. */
async function whole(browser: Browser, page: Page): Promise<string> {
  const context = await browser.newContext({ javaScriptEnabled: false, viewport: page.viewportSize() });
  const still = await context.newPage();
  await still.goto(page.url());
  await comeToIt(still);
  const picture = await look(still);
  await context.close();
  return picture;
}

When(
  /^a visitor (who asks for less motion|whose browser runs no script|who sees it at once) opens "(.*)"$/,
  async ({ browser, baseURL }, who: string, path: string) => {
    const context = await browser.newContext({
      reducedMotion: who === "who asks for less motion" ? "reduce" : "no-preference",
      javaScriptEnabled: who !== "whose browser runs no script",
      viewport: who === "who sees it at once" ? { width: 1280, height: 1600 } : DESKTOP,
    });
    met.page = await context.newPage();
    await met.page.goto(new URL(path, baseURL).href);
  },
);

Then("the name at its end is whole, and stays so when they come to it", async ({ browser }) => {
  const { page } = met;
  if (!page) throw new Error("the scenario's When opens a page of its own");
  const wanted = await whole(browser, page);
  await comeToIt(page);
  // Longer than a name that weaves itself would take to begin and to end.
  for (let looks = 0; looks < 5; looks++) {
    expect((await look(page)) === wanted, `look ${looks}: the name is not as it was served`).toBe(true);
    await page.waitForTimeout(500);
  }
  await page.context().close();
});

Then("the name at its end is bare warp, and no screen reader reads it out", async ({ page }) => {
  const name = nameOf(page);
  await expect(name).toHaveCount(1);
  await expect(name.locator("svg:visible .weft").first()).toBeHidden();
  await expect(name.locator("svg:visible .warp").first()).toBeVisible();
  await expect(page.getByRole("contentinfo").getByRole("img")).toHaveCount(0);
});

When("they come to the end of the page", async ({ page }) => {
  // The canvas is there only while the name weaves: noted as it comes, since a busy machine may look too late to see it.
  await nameOf(page).evaluate((name) => {
    new MutationObserver((changes) => {
      if (changes.some((each) => [...each.addedNodes].some((node) => node.nodeName === "CANVAS")))
        document.documentElement.dataset.wove = "yes";
    }).observe(name, { childList: true });
    scrollTo(0, document.documentElement.scrollHeight);
  });
});

Then("the name weaves itself, and then stands still", async ({ page, browser }) => {
  await expect(page.locator("html")).toHaveAttribute("data-wove", "yes");
  await expect(nameOf(page).locator("canvas")).toHaveCount(0);
  expect((await look(page)) === (await whole(browser, page)), "it is whole, as it was served").toBe(true);
});

Then("it does not weave again when they leave it and come back", async ({ page, browser }) => {
  const wanted = await whole(browser, page);
  await page.evaluate(() => scrollTo(0, 0));
  await expect(nameOf(page)).not.toBeInViewport();
  await comeToIt(page);
  for (let looks = 0; looks < 3; looks++) {
    expect((await look(page)) === wanted, `look ${looks}: it came undone`).toBe(true);
    await page.waitForTimeout(200);
  }
});

Then("its threads part under the pointer, and close when it leaves", async ({ page, browser }) => {
  const wanted = await whole(browser, page);
  const box = await nameOf(page).boundingBox();
  if (!box) throw new Error("the name is not drawn");
  // On the W's first stroke.
  await page.mouse.move(box.x + box.width * 0.1, box.y + box.height * 0.6);
  await expect.poll(async () => (await look(page)) === wanted, { message: "the threads never parted" }).toBe(false);
  await page.mouse.move(box.x + box.width * 0.1, box.y - 300);
  await expect(nameOf(page).locator("canvas")).toHaveCount(0);
  expect((await look(page)) === wanted, "they closed again").toBe(true);
});
