// What becomes of a browser's routes once a scenario has ended (steps/routes-end.ts, which says why).

import type { Browser, Page } from "@playwright/test";

/**
 * Takes every route off, and has the browser send nothing that one of them still holds. All but a new tab's first load:
 * Playwright does not know such a tab until that load is answered, and it is sent.
 */
export async function routesOff(browser: Browser): Promise<void> {
  const contexts = browser.contexts();
  const pages = contexts.flatMap((context) => context.pages());
  // First: with its last route off, Chrome sends on what was held, and offline it cannot. A page goes offline only once
  // no load of it is held, so each load is stopped too. Asked for in this order, a page is offline as soon as its load
  // has stopped; the other way round, a page that then begins another load, held as well, would never be.
  const offline = contexts.map((context) => context.setOffline(true));
  await Promise.all([...offline, ...pages.map(stopLoading)]);
  await Promise.all([...contexts, ...pages].map((one) => one.unrouteAll({ behavior: "ignoreErrors" })));
}

async function stopLoading(page: Page): Promise<void> {
  const chrome = await page.context().newCDPSession(page);
  await chrome.send("Page.stopLoading");
}
