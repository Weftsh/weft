// Fails a page that puts the same button beside everything on it: a list of twenty-one apps said "Sign in to browse"
// twenty-one times, and a visitor scrolled five screens of one button. An action every row shares is said once, over the
// list or under it.

import type { Page } from "@playwright/test";

/** The most times one page shows the same action: its header, its hero, its close, and one between. */
export const MOST_ALIKE = 4;

/** What a page may show beside each thing it has: it acts on that one thing, and nothing over the list could. */
const ON_WHAT_IS_BESIDE_IT = new Set(["Copy"]);

/** Everything that reads as an action to take, where a link in a sentence is not one. */
const ACTIONS = "button, [role=button], input[type=submit], a.btn, a.cta, a.button-quiet, a.link";

export interface Action {
  /** What it says. */
  said: string;
  /** Where it leads, for a link: rows whose buttons lead to different places have each a reason to be there. */
  leads: string;
}

/** Each action shown more than `most` times, and how often. */
export function repeated(actions: readonly Action[], most = MOST_ALIKE): string[] {
  const often = new Map<string, number>();
  for (const { said, leads } of actions) {
    if (said === "" || ON_WHAT_IS_BESIDE_IT.has(said)) continue;
    const key = JSON.stringify([said, leads]);
    often.set(key, (often.get(key) ?? 0) + 1);
  }
  return [...often]
    .filter(([, times]) => times > most)
    .map(([key, times]) => `"${(JSON.parse(key) as string[])[0]}" ${times} times`);
}

/** The actions the page shows more than `most` times. */
export async function repeatedButtons(page: Page, most = MOST_ALIKE): Promise<string[]> {
  const actions = await page.locator(ACTIONS).evaluateAll((all) =>
    all
      .filter((one) => one.getBoundingClientRect().height > 0)
      .map((one) => ({
        said: (one.getAttribute("aria-label") ?? (one as HTMLInputElement).value ?? "").trim() || one.textContent || "",
        leads: one.getAttribute("href") ?? "",
      }))
      .map(({ said, leads }) => ({ said: said.replace(/\s+/g, " ").trim(), leads })),
  );
  return repeated(actions, most);
}
