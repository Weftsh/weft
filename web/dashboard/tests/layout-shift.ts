// How far what a page shows is moved by what comes after it: Chrome's `layout-shift` entries, added up. 0.1 or less is
// good (https://web.dev/articles/cls). A shift within half a second of a click or a key is the person's own doing, and
// is left out.

import type { Page } from "@playwright/test";

/** The most a page may shift while its answers come in. */
export const GOOD_SHIFT = 0.1;

type LayoutShift = PerformanceEntry & { readonly value: number; readonly hadRecentInput: boolean };
type Watched = typeof globalThis & {
  shifts?: { readonly seen: LayoutShift[]; readonly observer: PerformanceObserver };
};

/** Adds up the shift of every page opened after this, each from its first draw. */
export async function watchShift(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const seen: LayoutShift[] = [];
    const observer = new PerformanceObserver((list) => void seen.push(...(list.getEntries() as LayoutShift[])));
    observer.observe({ type: "layout-shift", buffered: true });
    (globalThis as Watched).shifts = { seen, observer };
  });
}

/** How far the page that is open has shifted since its first draw. */
export async function shiftSoFar(page: Page): Promise<number> {
  return page.evaluate(() => {
    const { shifts } = globalThis as Watched;
    if (!shifts) throw new Error("watchShift was not called before this page was opened");
    const all = [...shifts.seen, ...(shifts.observer.takeRecords() as LayoutShift[])];
    shifts.seen.splice(0, shifts.seen.length, ...all);
    return all.reduce((sum, { value, hadRecentInput }) => sum + (hadRecentInput ? 0 : value), 0);
  });
}
