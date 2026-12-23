// Which of a metrics page's reads are for the period it shows. Just after another period is chosen, a read for the
// one before may still be on its way: the page has given it up, but the browser says so a moment later.

import { periodOf } from "../src/metrics-periods.ts";

/** Whether `read` is for the period the page at `page` shows; one that names no period is for whatever is shown. */
export function forPeriodShown(read: string, page: string): boolean {
  const minutes = new URL(read).searchParams.get("minutes");
  if (minutes === null) return true;
  return Number(minutes) === periodOf(new URL(page).searchParams.get("hours")).hours * 60;
}
