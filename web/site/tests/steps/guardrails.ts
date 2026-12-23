// Site UI/API/visual guardrails (specs/features/site/guardrails.feature, WEF-84).

import {
  assertNoHorizontalOverflow,
  GUARDRAIL_VIEWPORTS,
  repeatedButtons,
  uaStyledButtons,
  watchPage,
  type PageHealth,
} from "@weft/guardrails";
import { expect, type Page } from "@playwright/test";

import { DESKTOP, PATHS, Then, When } from "./common";

const CALC = "/tools/vercel-calculator?team_seats=3&monthly_bandwidth_gb=200";

/** Paths opened under the gate, including a calculator URL that hits the live tools API. */
/** An app's plan of each of its two shapes: they are kept out of PAGES, so out of PATHS. */
const PLANS = ["/marketplace/neon", "/marketplace/logto"];
const GUARD_PATHS = [...PATHS, ...PLANS, CALC];

interface Tour {
  health: PageHealth;
  uaButtons: string[];
  repeated: string[];
  proseBackticks: string[];
}

const tour: { current: Tour | undefined } = { current: undefined };

/** Elements whose text may hold backticks (code, markup, form controls). */
const CODE_OR_RAW = new Set(["PRE", "CODE", "KBD", "SAMP", "SCRIPT", "STYLE", "TEXTAREA", "NOSCRIPT"]);

/** Markdown inline-code span or a stray backtick in rendered prose (PR #88 Round 2). */
const PROSE_BACKTICK = /`[^`\n]+`|`/;

When("a visitor opens each marketing and tools page under the guardrails", async ({ page }) => {
  const health = watchPage(page);
  const uaButtons: string[] = [];
  const repeated: string[] = [];
  const proseBackticks: string[] = [];
  for (const path of GUARD_PATHS) {
    await page.goto(path, { waitUntil: "networkidle" });
    // Calculator restores URL state and POSTs; wait for its status line when on that page.
    if (path.startsWith("/tools/vercel-calculator")) {
      await expect(page.locator("#calc-compare")).toBeVisible({ timeout: 15_000 });
    }
    if (path === "/tools/vps-size") {
      await expect(page.locator("#vps-stack")).toBeVisible({ timeout: 15_000 });
    }
    if (path === "/tools/nextjs-dockerfile") {
      await expect(page.locator("#df-out")).toBeVisible({ timeout: 15_000 });
    }
    for (const finding of await uaStyledButtons(page)) {
      uaButtons.push(`${path}: ${finding.html} (bg=${finding.backgroundColor}, border=${finding.borderTopStyle})`);
    }
    for (const said of await repeatedButtons(page)) {
      repeated.push(`${path}: ${said}`);
    }
    for (const finding of await proseBacktickFindings(page)) {
      proseBackticks.push(`${path}: ${finding}`);
    }
  }
  tour.current = { health, uaButtons, repeated, proseBackticks };
});

Then("no visible button uses the browser's default face", () => {
  expect(tour.current, "the guardrails When ran").toBeDefined();
  expect(tour.current!.uaButtons, "UA-default buttons").toEqual([]);
});

Then("no page puts the same button beside everything on it", () => {
  expect(tour.current, "the guardrails When ran").toBeDefined();
  expect(tour.current?.repeated).toEqual([]);
});

Then("no page request answered 4xx or 5xx", () => {
  expect(tour.current, "the guardrails When ran").toBeDefined();
  expect(tour.current!.health.failedResponses, "xhr/fetch 4xx/5xx").toEqual([]);
});

Then("the console held no error and no page threw", () => {
  expect(tour.current, "the guardrails When ran").toBeDefined();
  expect(tour.current!.health.consoleErrors, "console.error").toEqual([]);
  expect(tour.current!.health.pageErrors, "pageerror").toEqual([]);
});

Then("no page scrolls sideways at the guardrail widths", async ({ page }) => {
  expect(tour.current, "the guardrails When ran").toBeDefined();
  for (const path of GUARD_PATHS) {
    await page.goto(path);
    await assertNoHorizontalOverflow(page, GUARDRAIL_VIEWPORTS);
  }
});

// The fallback font is wider than Weft's own, and stays where that arrives late: the button dropped to a row of its own
// on some loads of the live site and on none here.
Then("the header is one row on a laptop, whether or not its fonts arrived", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  for (const fonts of ["there", "blocked"]) {
    if (fonts === "blocked") await page.route("**/*.woff2", (route) => route.abort());
    await page.goto("/docs", { waitUntil: "networkidle" });
    expect(await headerRows(page), `rows of the header, its fonts ${fonts}`).toBe(1);
  }
});

Then("no hero touches what is around it, and what is laid out side by side is so on a laptop", async ({ page }) => {
  await page.setViewportSize(DESKTOP);
  const found: string[] = [];
  let heroes = 0;
  for (const path of GUARD_PATHS) {
    await page.goto(path);
    // The bundler may put site.css after a page's own styles, where `.wrap` and `.section` undo a lone class of theirs.
    const laid = await page.evaluate(() => {
      const styles = (selector: string) => [...document.querySelectorAll(selector)].map((one) => getComputedStyle(one));
      return {
        heroes: styles("main .hero").map((hero) => [parseFloat(hero.paddingTop), parseFloat(hero.paddingBottom)]),
        splits: styles("main .split").map((split) => split.display),
      };
    });
    heroes += laid.heroes.length;
    for (const [top = 0, bottom = 0] of laid.heroes) {
      if (top < 32 || bottom < 56) found.push(`${path}: its hero has ${top}px over it and ${bottom}px under it`);
    }
    if (laid.splits.some((display) => display !== "grid")) found.push(`${path}: a split is one column`);
  }
  expect(heroes, "pages with a hero").toBeGreaterThan(0);
  expect(found).toEqual([]);
});

Then("no visible prose holds a Markdown backtick", () => {
  expect(tour.current, "the guardrails When ran").toBeDefined();
  expect(tour.current!.proseBackticks, "Markdown backticks in prose outside code/raw").toEqual([]);
});

/** How many rows the header's parts (the name, the links, the button) take: each that starts below another ends one. */
async function headerRows(page: Page): Promise<number> {
  return page.locator(".site-header").evaluate((header) => {
    const parts = [...header.children].map((part) => part.getBoundingClientRect());
    const below = parts.filter((part) => parts.some((other) => part.top >= other.bottom));
    return below.length > 0 ? 2 : 1;
  });
}

/** Visible text nodes outside code/raw containers that still hold a Markdown backtick. */
async function proseBacktickFindings(page: Page): Promise<string[]> {
  return page.evaluate(
    ({ codeOrRaw, patternSource }) => {
      const pattern = new RegExp(patternSource);
      const skip = new Set(codeOrRaw);
      const out: string[] = [];
      const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
      let node: Node | null = walk.nextNode();
      while (node) {
        const text = node.textContent ?? "";
        if (text.includes("`")) {
          let el = node.parentElement;
          let inside = false;
          while (el) {
            if (skip.has(el.tagName)) {
              inside = true;
              break;
            }
            el = el.parentElement;
          }
          if (!inside && pattern.test(text)) {
            const snippet = text.trim().replace(/\s+/g, " ").slice(0, 80);
            out.push(`\`${snippet}\``);
          }
        }
        node = walk.nextNode();
      }
      return out;
    },
    { codeOrRaw: [...CODE_OR_RAW], patternSource: PROSE_BACKTICK.source },
  );
}

/** Exported for unit-style reuse in other site steps if needed. */
export async function collectUaButtons(page: Page, path: string): Promise<string[]> {
  const found = await uaStyledButtons(page);
  return found.map((f) => `${path}: ${f.html}`);
}
