// List/picker rows must read left-aligned, never centred (WEF-84; repo picker regression).

import { expect, type Locator, type Page } from "@playwright/test";

/** Interactive rows inside a listbox (options or nested buttons). */
export async function assertListboxRowsLeftAligned(page: Page, listbox?: Locator): Promise<void> {
  const list = listbox ?? page.locator('[role="listbox"]').first();
  await expect(list).toBeVisible();
  const rows = list.locator('[role="option"], button');
  const count = await rows.count();
  expect(count, "listbox should expose at least one row").toBeGreaterThan(0);
  for (let i = 0; i < count; i++) {
    const row = rows.nth(i);
    if (!(await row.isVisible())) continue;
    const layout = await row.evaluate((el) => {
      const style = getComputedStyle(el);
      const listEl = el.closest('[role="listbox"]');
      const listBox = listEl?.getBoundingClientRect();
      const rowBox = el.getBoundingClientRect();
      return {
        textAlign: style.textAlign,
        justifyContent: style.justifyContent,
        rowLeft: listBox ? rowBox.left - listBox.left : 0,
        listWidth: listBox?.width ?? 0,
      };
    });
    expect(layout.textAlign, `row ${i} text-align`).not.toBe("center");
    if (layout.listWidth > 0) {
      expect(layout.rowLeft, `row ${i} should sit flush-left in the list`).toBeLessThan(layout.listWidth / 4);
    }
  }
}
