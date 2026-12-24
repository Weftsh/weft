// The page's own clock, for a scenario that passes minutes ("the page's timers run as the scenario says").

import type { Page } from "@playwright/test";

/**
 * Passes `minutes` on the page's clock, a minute at a time: each timer that is due fires once a minute, with the clock
 * already there. `runFor` fires every one of them in turn and waits a few real milliseconds after each. A row that
 * counts seconds fires 180 times in three minutes, and each server is a row, so one step took 6 seconds of its
 * scenario's 30 where many servers were listed, and 0.2 where few were (issue 733).
 */
export async function minutesPass(page: Page, minutes: number): Promise<void> {
  for (let passed = 0; passed < minutes; passed += 1) await page.clock.fastForward(60_000);
}
