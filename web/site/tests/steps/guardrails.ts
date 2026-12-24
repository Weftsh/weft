// Site UI/API/visual guardrails (specs/features/site/guardrails.feature, WEF-84).

import {
  GUARDRAIL_VIEWPORTS,
  headerLines,
  inStandIns,
  inWebFonts,
  repeatedButtons,
  roomOfWords,
  runTogether,
  sidewaysScroll,
  smallTargets,
  stretchedButtons,
  uaStyledButtons,
  watchPage,
  type PageHealth,
} from "@weft/guardrails";
import { expect, type Page } from "@playwright/test";

import { PATHS, Then, When } from "./common";

const CALC = "/tools/vercel-calculator?team_seats=3&monthly_bandwidth_gb=200";

/** Paths opened under the gate, including a calculator URL that hits the live tools API. */
/** An app's plan of each of its two shapes: they are kept out of PAGES, so out of PATHS. */
const PLANS = ["/marketplace/neon", "/marketplace/logto"];
/** What an address with no page answers, asked for by its own file, so that its 404 is no fault of the page. */
const NOWHERE = "/404.html";
const GUARD_PATHS = [...PATHS, ...PLANS, NOWHERE, CALC];

/** The narrowest window the header is one line in (`.site-header` in src/styles/site.css); below, it is two rows. */
const ONE_LINE_FROM = 1180;

/** Between a phone and a tablet, where the header's links went past the edge (561 to 630px). */
const LARGE_PHONE = 600;

interface Tour {
  health: PageHealth;
  uaButtons: string[];
  repeated: string[];
  proseBackticks: string[];
  runTogether: string[];
  stretched: string[];
  small: string[];
  heroes: number;
  laidOut: string[];
  sideways: string[];
  wrappedHeaders: string[];
  /** What the words of every page take together, in pixels: in the web fonts, and in their stand-ins. */
  room: { web: Record<string, number>; standIns: Record<string, number> };
}

const tour: { current: Tour | undefined } = { current: undefined };

/** Elements whose text may hold backticks (code, markup, form controls). */
const CODE_OR_RAW = new Set(["PRE", "CODE", "KBD", "SAMP", "SCRIPT", "STYLE", "TEXTAREA", "NOSCRIPT"]);

/** Markdown inline-code span or a stray backtick in rendered prose (PR #88 Round 2). */
const PROSE_BACKTICK = /`[^`\n]+`|`/;

/** One page at every width and in both its fonts, resized rather than opened again: the tour is most of the gate. */
async function walk(page: Page, path: string, seen: Tour) {
  const at = (width: number) => page.setViewportSize({ width, height: 900 });
  const sideways = async (width: number) => {
    const past = await sidewaysScroll(page);
    if (past > 0) seen.sideways.push(`${path}: ${past}px past the edge at ${width}px`);
  };
  const controls = async (width: number) => {
    for (const found of await stretchedButtons(page)) seen.stretched.push(`${path} at ${width}px: ${found}`);
    for (const found of await smallTargets(page)) seen.small.push(`${path} at ${width}px: ${found}`);
  };
  const header = async (width: number, fonts: string) => {
    const lines = await headerLines(page);
    if (lines.length !== 1) seen.wrappedHeaders.push(`${path} at ${width}px, ${fonts}: ${lines.join(" / ")}`);
  };
  const add = (room: Record<string, number>, more: Record<string, number>) => {
    for (const [family, width] of Object.entries(more)) room[family] = (room[family] ?? 0) + width;
  };

  await inWebFonts(page);
  await header(1280, "web fonts");
  for (const width of [...GUARDRAIL_VIEWPORTS, LARGE_PHONE]) {
    await at(width);
    await sideways(width);
    if (width === 375) await controls(width);
  }
  await at(ONE_LINE_FROM);
  await header(ONE_LINE_FROM, "web fonts");
  add(seen.room.web, await roomOfWords(page));
  await inStandIns(page);
  await header(ONE_LINE_FROM, "without them");
  add(seen.room.standIns, await roomOfWords(page));
  await at(1280);
  await header(1280, "without them");
  // The rest of the page's requests end meanwhile, in place of waiting for them first; then what they drew is judged.
  await page.waitForLoadState("networkidle");
  await controls(1280);
  await layout(page, path, seen);
  for (const words of await runTogether(page)) seen.runTogether.push(`${path}: "${words}"`);
}

/** The room around a page's hero, and whether its splits are two columns, on a laptop. */
async function layout(page: Page, path: string, seen: Tour) {
  // The bundler may put site.css after a page's own styles, where `.wrap` and `.section` undo a lone class of theirs.
  const laid = await page.evaluate(() => {
    const styles = (selector: string) => [...document.querySelectorAll(selector)].map((one) => getComputedStyle(one));
    return {
      heroes: styles("main .hero").map((hero) => [parseFloat(hero.paddingTop), parseFloat(hero.paddingBottom)]),
      splits: styles("main .split").map((split) => split.display),
    };
  });
  seen.heroes += laid.heroes.length;
  for (const [top = 0, bottom = 0] of laid.heroes) {
    if (top < 32 || bottom < 56) seen.laidOut.push(`${path}: its hero has ${top}px over it and ${bottom}px under it`);
  }
  if (laid.splits.some((display) => display !== "grid")) seen.laidOut.push(`${path}: a split is one column`);
}

When("a visitor opens each marketing and tools page under the guardrails", async ({ page }) => {
  const seen: Tour = {
    health: watchPage(page),
    uaButtons: [],
    repeated: [],
    proseBackticks: [],
    runTogether: [],
    stretched: [],
    small: [],
    heroes: 0,
    laidOut: [],
    sideways: [],
    wrappedHeaders: [],
    room: { web: {}, standIns: {} },
  };
  await page.setViewportSize({ width: 1280, height: 900 });
  for (const path of GUARD_PATHS) {
    await page.goto(path);
    // Calculator restores URL state and POSTs; wait for its status line when on that page.
    if (path.startsWith("/tools/vercel-calculator")) {
      await expect(page.locator("#calc-compare")).toBeVisible({ timeout: 15_000 });
    }
    if (path === "/tools/vercel-json-check") {
      await expect(page.locator("#vj-card")).toBeVisible({ timeout: 15_000 });
    }
    if (path === "/tools/vps-size") {
      await expect(page.locator("#vps-stack")).toBeVisible({ timeout: 15_000 });
    }
    if (path === "/tools/nextjs-dockerfile") {
      await expect(page.locator("#df-out")).toBeVisible({ timeout: 15_000 });
    }
    await walk(page, path, seen);
    for (const finding of await uaStyledButtons(page)) {
      seen.uaButtons.push(`${path}: ${finding.html} (bg=${finding.backgroundColor}, border=${finding.borderTopStyle})`);
    }
    for (const said of await repeatedButtons(page)) {
      seen.repeated.push(`${path}: ${said}`);
    }
    for (const finding of await proseBacktickFindings(page)) {
      seen.proseBackticks.push(`${path}: ${finding}`);
    }
  }
  tour.current = seen;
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

// What the tour's walk found is judged softly, so that one run names every fault and not the first kind alone.
Then("no page scrolls sideways at the guardrail widths", () => {
  expect(tour.current, "the guardrails When ran").toBeDefined();
  expect.soft(tour.current!.sideways, "pages that scroll sideways").toEqual([]);
});

Then("the header stands on one line, in the web fonts and in what stands in for them", () => {
  expect(tour.current, "the guardrails When ran").toBeDefined();
  expect.soft(tour.current!.wrappedHeaders, "headers on more than one line").toEqual([]);
});

// The stand-ins are local fonts (src/fonts.ts): Arial and Times, or Liberation, which Chrome brings on Linux.
Then("what stands in for the web fonts takes the room they do, so no line breaks elsewhere", () => {
  expect(tour.current, "the guardrails When ran").toBeDefined();
  const { web, standIns } = tour.current!.room;
  for (const family of ["Newsreader", "Schibsted Grotesk"]) {
    const ratio = (standIns[family] ?? 0) / (web[family] ?? 0);
    expect.soft(Math.abs(ratio - 1), `${family}'s stand-in takes ${ratio.toFixed(3)} of its room`).toBeLessThan(0.02);
  }
});

Then("no word runs into the code or the link beside it", () => {
  expect(tour.current, "the guardrails When ran").toBeDefined();
  expect.soft(tour.current!.runTogether, "words set with no space between them").toEqual([]);
});

Then("no button is stretched past its own words, but a plan's, which fills its column", () => {
  expect(tour.current, "the guardrails When ran").toBeDefined();
  expect.soft(tour.current!.stretched, "stretched buttons").toEqual([]);
});

Then("everything a visitor taps by itself is at least 24 pixels each way", () => {
  expect(tour.current, "the guardrails When ran").toBeDefined();
  expect.soft(tour.current!.small, "too small to tap").toEqual([]);
});

Then("no hero touches what is around it, and what is laid out side by side is so on a laptop", () => {
  expect(tour.current, "the guardrails When ran").toBeDefined();
  expect(tour.current!.heroes, "pages with a hero").toBeGreaterThan(0);
  expect(tour.current!.laidOut).toEqual([]);
});

Then("no visible prose holds a Markdown backtick", () => {
  expect(tour.current, "the guardrails When ran").toBeDefined();
  expect(tour.current!.proseBackticks, "Markdown backticks in prose outside code/raw").toEqual([]);
});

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
