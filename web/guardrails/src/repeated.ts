// Fails a page that puts the same button beside everything on it: a list of twenty-one apps said "Sign in to browse"
// twenty-one times, and a visitor scrolled five screens of one button. An action every row shares is said once, over the
// list or under it.

import type { Page } from "@playwright/test";

/** The most times one page says the same words on a button: its header, its hero, its close, and one between. */
export const MOST_ALIKE = 4;

/** The words of each button the page shows more than `most` times, and how often. */
export async function repeatedButtons(page: Page, most = MOST_ALIKE): Promise<string[]> {
  const words = await page.locator("button, a.btn, a.cta, a.button-quiet").evaluateAll((all) =>
    all
      .filter((one) => one.getBoundingClientRect().height > 0)
      .map((one) => (one.getAttribute("aria-label") ?? one.textContent ?? "").replace(/\s+/g, " ").trim())
      .filter((said) => said !== ""),
  );
  const often = new Map<string, number>();
  for (const said of words) often.set(said, (often.get(said) ?? 0) + 1);
  return [...often].filter(([, times]) => times > most).map(([said, times]) => `"${said}" ${times} times`);
}
