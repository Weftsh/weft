// A page set in its web fonts, and in what stands in for them: `font-display: optional` leaves a visitor whose fonts
// came late with the stand-ins for the whole page, so a page has to hold in either.

import type { Page } from "@playwright/test";

/** Sets the page in its web fonts, all of them loaded, however late they came for the first paint. */
export async function inWebFonts(page: Page): Promise<void> {
  await page.evaluate(async () => {
    const faces = [...document.styleSheets].flatMap((sheet) =>
      [...sheet.cssRules].filter((rule) => rule instanceof CSSFontFaceRule && rule.cssText.includes("url(")),
    ) as CSSFontFaceRule[];
    const asked = (face: CSSFontFaceRule, name: string) => face.style.getPropertyValue(name);
    await Promise.all(
      faces.map((face) => {
        face.style.setProperty("font-display", "block");
        const font = `${asked(face, "font-style")} ${asked(face, "font-weight")} 16px ${asked(face, "font-family")}`;
        return document.fonts.load(font);
      }),
    );
    await document.fonts.ready;
  });
}

/** Sets the page as a visitor sees it whose web fonts came too late: every face fetched from the site is taken away. */
export async function inStandIns(page: Page): Promise<void> {
  await page.evaluate(async () => {
    for (const sheet of document.styleSheets) {
      for (let i = sheet.cssRules.length - 1; i >= 0; i--) {
        const rule = sheet.cssRules[i];
        if (rule instanceof CSSFontFaceRule && rule.cssText.includes("url(")) sheet.deleteRule(i);
      }
    }
    document.body.getBoundingClientRect();
    await document.fonts.ready;
  });
}

/** How much room the page's words take in all, in pixels, by the font each asks for first. */
export async function roomOfWords(page: Page): Promise<Record<string, number>> {
  return page.evaluate(() => {
    const room: Record<string, number> = {};
    const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    while (walk.nextNode()) {
      const family = getComputedStyle(walk.currentNode.parentElement!).fontFamily.split(",")[0]!.replaceAll('"', "");
      const range = document.createRange();
      range.selectNodeContents(walk.currentNode);
      for (const { width } of range.getClientRects()) room[family] = (room[family] ?? 0) + width;
    }
    return room;
  });
}
