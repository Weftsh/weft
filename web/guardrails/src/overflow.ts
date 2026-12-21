import { expect, type Page } from "@playwright/test";

import { GUARDRAIL_VIEWPORTS, type GuardrailWidth } from "./viewports.ts";

/** Assert document scrollWidth never exceeds clientWidth at each width (WEF-84). */
export async function assertNoHorizontalOverflow(
  page: Page,
  widths: readonly GuardrailWidth[] = GUARDRAIL_VIEWPORTS,
  height = 900,
): Promise<void> {
  for (const width of widths) {
    await page.setViewportSize({ width, height });
    const overflow = await page.evaluate(
      () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
    );
    expect(overflow, `horizontal overflow at ${width}px`).toBeLessThanOrEqual(0);
  }
}
