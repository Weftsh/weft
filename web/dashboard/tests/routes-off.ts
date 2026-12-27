// What becomes of a browser's routes once a scenario has ended (steps/routes-end.ts, which says why).

import type { Browser } from "@playwright/test";

/** Takes every route off, and has the browser send nothing that one of them still holds. */
export async function routesOff(browser: Browser): Promise<void> {
  const contexts = browser.contexts();
  // First: with its last route off, Chrome sends on what was held, and offline it cannot.
  await Promise.all(contexts.map((context) => context.setOffline(true)));
  const routed = contexts.flatMap((context) => [context, ...context.pages()]);
  await Promise.all(routed.map((one) => one.unrouteAll({ behavior: "ignoreErrors" })));
}
