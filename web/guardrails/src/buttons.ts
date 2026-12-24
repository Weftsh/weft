// Fails a page when a visible <button> still shows the browser's default face (WEF-84): the gray
// ButtonFace fill Chromium paints as rgb(239, 239, 239), or a UA outset/inset border. And when a control is not drawn
// as its own classes say, which is how a reset that beat them all took every button's look away (#55).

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

/** The buttons that fill their column on purpose: a plan's, each level with the next plan's. */
const PLAN_BUTTONS = ".plan .cta, .plan .button-quiet";

/**
 * Visible buttons, and links drawn as buttons, that are wider than their own words and padding need: "Copy" stretched
 * across a page. `mayFill` names the few that fill their column on purpose.
 */
export async function stretchedButtons(page: Page, mayFill = PLAN_BUTTONS): Promise<string[]> {
  return page.evaluate((mayFill) => {
    const found: string[] = [];
    for (const el of document.querySelectorAll<HTMLElement>("button, .btn, .cta, .button-quiet")) {
      if (!el.checkVisibility() || el.matches(mayFill)) continue;
      const { width } = el.getBoundingClientRect();
      const own = el.getAttribute("style");
      for (const [name, value] of [
        ["width", "max-content"],
        ["min-width", "0"],
        ["flex", "none"],
        ["align-self", "start"],
        ["justify-self", "start"],
      ]) {
        el.style.setProperty(name!, value!, "important");
      }
      const needs = el.getBoundingClientRect().width;
      if (own === null) el.removeAttribute("style");
      else el.setAttribute("style", own);
      const words = (el.textContent ?? "").replace(/\s+/g, " ").trim();
      if (width > needs + 2) found.push(`"${words}" is ${Math.round(width)}px wide and needs ${Math.round(needs)}px`);
    }
    return found;
  }, mayFill);
}

/** Everything a person ticks or picks: ours, drawn by @weft/ui, and the browser's own. */
const TICKS = '[role="checkbox"], [role="radio"], input[type="checkbox"], input[type="radio"]';

/** What a page's controls look like: how many were there to judge, and each that is not drawn as it says. */
export interface Drawn {
  /** Visible buttons and links whose classes give them a background. */
  readonly filled: number;
  /** Visible checkboxes and radio buttons. */
  readonly ticks: number;
  readonly lost: string[];
}

/** Holds each visible control to its own look: one with a `bg-` class has a background, and a box to tick is seen. */
export async function drawnAsTheySay(page: Page): Promise<Drawn> {
  return page.evaluate((boxes) => {
    const seen = (el: Element) => {
      const box = el.getBoundingClientRect();
      const { visibility, opacity } = getComputedStyle(el);
      // A box a pixel wide is one kept for screen readers and for the form, behind the one people see.
      return box.width > 1 && box.height > 1 && visibility !== "hidden" && opacity !== "0";
    };
    const clear = (style: CSSStyleDeclaration) =>
      /^(transparent|rgba\(.*, 0\)|.*\/ 0\))$/.test(style.backgroundColor) && style.backgroundImage === "none";
    const words = (el: Element) => {
      const said = el.getAttribute("aria-label") ?? (el.textContent || (el.closest("label")?.textContent ?? ""));
      return `"${said.trim()}" (${el.getAttribute("role") ?? el.tagName.toLowerCase()})`;
    };

    const filled = [...document.querySelectorAll("button, a, [role=button]")].filter(
      (el) => seen(el) && [...el.classList].some((name) => /^(own:)?bg-(?!transparent$)/.test(name)),
    );
    const ticks = [...document.querySelectorAll(boxes)].filter(seen);
    const lost = filled
      .filter((el) => clear(getComputedStyle(el)))
      .map((el) => `${words(el)} has no background, and its classes give it one`);
    for (const el of ticks) {
      const style = getComputedStyle(el);
      const native = el.tagName === "INPUT" && style.appearance !== "none";
      const outlined = style.borderTopStyle !== "none" && parseFloat(style.borderTopWidth) > 0;
      if (!native && !outlined && clear(style)) lost.push(`${words(el)} cannot be seen`);
    }
    return { filled: filled.length, ticks: ticks.length, lost };
  }, TICKS);
}

/** The least a thumb needs, in pixels, each way (REVIEW.md, "Design review"). */
const THUMB = 24;

/** Everything else a person taps by itself: buttons, folded lines and links. */
const TAPS = 'button, summary, a[href], [role="button"], [role="link"]';

/**
 * What a person taps by itself and a thumb misses: visible boxes to tick, buttons, folded lines and links that a tap
 * reaches on less than 24 by 24. The label around a box ticks it too, and a link may be stretched over its card by a
 * `::before` or `::after`: either counts as its size. A link among words of its own line is as tall as they are, and is
 * left out; one that a "·" parts from them, as in "Tools · Badge", stands by itself.
 */
export async function smallTargets(page: Page): Promise<string[]> {
  return page.evaluate(
    ({ least, ticks, taps }) => {
      const display = (el: Element) => getComputedStyle(el).display;
      const flows = (el: Element) => /^(inline|contents)$/.test(display(el));
      /** Neither words of the line nor the end of it: not drawn, a badge or an icon, or lifted out of the line. */
      const beside = (el: Element) =>
        /^(none|inline-.+)$/.test(display(el)) || /^(absolute|fixed)$/.test(getComputedStyle(el).position);

      /** Whether words that are no link or button stand on the link's own line of text, however often it wraps, with no
       * "·" between them and it. */
      const amongWords = (link: Element) => {
        if (!display(link).startsWith("inline")) return false;
        let block = link.parentElement;
        while (block && flows(block)) block = block.parentElement;
        let words = false;
        let here = false;
        /** Reads on until the line that holds the link has ended, and says whether it has. */
        const read = (within: Element): boolean => {
          for (const node of within.childNodes) {
            if (node === link) here = true;
            if (node instanceof Text) {
              const parts = node.data.split("·");
              const parted = parts.length > 1;
              const near = (here ? parts[0] : parts.at(-1)) ?? "";
              words = (words && (here || !parted)) || /\p{L}/u.test(near);
              if (here && parted) return true;
            }
            if (!(node instanceof Element) || node.matches(taps) || beside(node)) continue;
            if (node.tagName !== "BR" && flows(node)) {
              if (read(node)) return true;
              continue;
            }
            // A line break or a block: the line ends here.
            if (here) return true;
            words = false;
          }
          return false;
        };
        if (block) read(block);
        return words;
      };

      /** The sizes of what a tap on `el` lands on: itself, what it holds, and what it is stretched by. */
      const sizes = (el: Element) => [
        ...[el, ...el.querySelectorAll("*")].map((part) => part.getBoundingClientRect()),
        ...["::before", "::after"]
          .map((part) => getComputedStyle(el, part))
          .filter((part) => part.content !== "none" && part.position === "absolute" && part.pointerEvents !== "none")
          .map((part) => ({ width: parseFloat(part.width), height: parseFloat(part.height) })),
      ];

      const found: string[] = [];
      for (const el of document.querySelectorAll(`${ticks}, ${taps}`)) {
        const own = el.getBoundingClientRect();
        // A box a pixel wide is one kept for the form, behind the one people see, or a link for the keyboard alone.
        if (own.width <= 1 || own.height <= 1 || !el.checkVisibility({ visibilityProperty: true })) continue;
        const target = (el.matches(ticks) && el.closest("label")) || el;
        if (sizes(target).some(({ width, height }) => width >= least && height >= least)) continue;
        if (el.matches('a, [role="link"]') && amongWords(el)) continue;
        const { width, height } = target.getBoundingClientRect();
        const words = (el.getAttribute("aria-label") ?? target.textContent ?? "").replace(/\s+/g, " ").trim();
        found.push(`"${words}" is ${Math.round(width)} by ${Math.round(height)}px to tap`);
      }
      return found;
    },
    { least: THUMB, ticks: TICKS, taps: TAPS },
  );
}
