// How far what is on a page has jumped since it was first drawn, as Chrome counts it: its `layout-shift` entries, added
// up. 0.1 or less is good (https://web.dev/articles/cls). What moves within half a second of a click or a key is left
// out, as Chrome's own score leaves it out: whoever pressed something expects the page to change.

import type { Page } from "@playwright/test";

export const GOOD_SHIFT = 0.1;

interface Shift extends PerformanceEntry {
  readonly value: number;
  readonly hadRecentInput: boolean;
}

/** The shift of the page as it is now, from its first draw until `settleMs` from now. */
export function layoutShift(page: Page, settleMs = 500): Promise<number> {
  return page.evaluate(async (ms) => {
    let sum = 0;
    const add = (entries: PerformanceEntryList) => {
      for (const shift of entries as Shift[]) if (!shift.hadRecentInput) sum += shift.value;
    };
    const observer = new PerformanceObserver((list) => add(list.getEntries()));
    // `buffered`: what came before the observer too, from the first draw on.
    observer.observe({ type: "layout-shift", buffered: true });
    await new Promise((resolve) => setTimeout(resolve, ms));
    add(observer.takeRecords());
    observer.disconnect();
    return sum;
  }, settleMs);
}
