import { expect, type Page } from "@playwright/test";

import { GUARDRAIL_VIEWPORTS, type GuardrailWidth } from "./viewports.ts";

/** How many pixels the page scrolls sideways as it is now; none for a page that fits. */
export async function sidewaysScroll(page: Page): Promise<number> {
  return page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
}

/** Assert document scrollWidth never exceeds clientWidth at each width (WEF-84). */
export async function assertNoHorizontalOverflow(
  page: Page,
  widths: readonly GuardrailWidth[] = GUARDRAIL_VIEWPORTS,
  height = 900,
): Promise<void> {
  for (const width of widths) {
    await page.setViewportSize({ width, height });
    expect(await sidewaysScroll(page), `horizontal overflow at ${width}px`).toBeLessThanOrEqual(0);
  }
}
