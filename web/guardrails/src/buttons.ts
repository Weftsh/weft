// Fails a page when a visible <button> still shows the browser's default face (WEF-84): the gray
// ButtonFace fill Chromium paints as rgb(239, 239, 239), or a UA outset/inset border.

import type { Page } from "@playwright/test";

/** UA gray Chromium paints on an unstyled button (`ButtonFace`). */
export const UA_BUTTON_FACE = "rgb(239, 239, 239)";

export interface UaButtonFinding {
  readonly html: string;
  readonly backgroundColor: string;
  readonly borderTopStyle: string;
  readonly appearance: string;
}

/** Visible buttons that still look like the browser default. */
export async function uaStyledButtons(page: Page): Promise<UaButtonFinding[]> {
  return page.evaluate((uaFace) => {
    const findings: UaButtonFinding[] = [];
    for (const el of document.querySelectorAll("button")) {
      const style = getComputedStyle(el);
      const box = el.getBoundingClientRect();
      if (box.width < 1 || box.height < 1) continue;
      if (style.visibility === "hidden" || style.display === "none" || style.opacity === "0") continue;
      const backgroundColor = style.backgroundColor;
      const borderTopStyle = style.borderTopStyle;
      const appearance =
        style.appearance || (style as CSSStyleDeclaration & { webkitAppearance?: string }).webkitAppearance || "";
      const uaFaceMatch = backgroundColor === uaFace || backgroundColor === "rgba(239, 239, 239, 1)";
      const uaBorder = borderTopStyle === "outset" || borderTopStyle === "inset";
      if (uaFaceMatch || uaBorder) {
        findings.push({
          html: el.outerHTML.replace(/\s+/g, " ").trim().slice(0, 160),
          backgroundColor,
          borderTopStyle,
          appearance: String(appearance),
        });
      }
    }
    return findings;
  }, UA_BUTTON_FACE);
}
