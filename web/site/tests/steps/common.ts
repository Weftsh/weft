// What the site's steps share (specs/features/site): opening a page as a visitor or a reader, reading a file as an
// agent does, and what a scenario's When gathered for its Thens to judge. Playwright runs one scenario at a time in
// each worker, so a worker's module state is one scenario's, cleared before each.

import { expect, type Locator } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { PAGES } from "../../src/content";

export const { Given, When, Then, Before } = createBdd();

/** Every page the site serves, as its own list says. */
export const PATHS = Object.values(PAGES).map((page) => page.path);
export const DESKTOP = { width: 1280, height: 900 };
export const PHONE = { width: 375, height: 844 };
/** The repository, as the site links its files, and where they are in this checkout. */
export const REPO = "https://github.com/weftsh/weft/blob/main/";
/** The Markdown the site serves beside its pages, which agents read. */
export const MARKDOWN = [
  "/llms.txt",
  "/docs/quick-start.md",
  "/docs/guide.md",
  "/docs/self-hosting.md",
  "/docs/reference.md",
];
/** What the placeholder and open-code scenarios read: every page's text, then every Markdown file. */
export const served: { path: string; text: string }[] = [];

export const ROOT = new URL("../../../../", import.meta.url);

export type Recorded = { event: string; properties: Record<string, string> };

/** What a visitor met on one page: gathered by a When, judged by the Thens after it. */
export interface Seen {
  readonly path: string;
  title?: string;
  meta?: { description: string | null; image: string | null; card: string | null };
  footer?: Record<string, string | null>;
  /** The footer's links under each of its headings. */
  columns?: Record<string, string[]>;
  signIn?: { cta: boolean; signup: boolean; href: string }[];
  deploys?: { text: string; header: boolean; around: string }[];
  clicks?: { cta: string | null; sent: Recorded | undefined }[];
  axe?: string[];
  overflow?: number;
  elsewhere?: string[];
}

export const state: {
  seen: Seen[];
  read: string;
  arrivedFrom: string;
  redirect?: { status: number; location: string | null };
} = { seen: [], read: "", arrivedFrom: "" };

Before(() => {
  state.seen = [];
  state.read = "";
  state.arrivedFrom = "";
  state.redirect = undefined;
});

/** What the When before gathered from every page, for a Then: a Then with nothing gathered fails, never passes. */
export function gathered<K extends keyof Seen>(what: K): { path: string; value: NonNullable<Seen[K]> }[] {
  expect(
    state.seen.map((s) => s.path),
    "the scenario's When visits every page",
  ).toEqual(PATHS);
  return state.seen.map((s) => {
    const value = s[what];
    expect(value, `${s.path}: nothing gathered for ${what}`).toBeDefined();
    return { path: s.path, value: value as NonNullable<Seen[K]> };
  });
}

When("a {word} opens {string}", async ({ page }, _who: string, path: string) => {
  await page.goto(path);
});

When("an agent reads {string}", async ({ request }, path: string) => {
  const answer = await request.get(path);
  expect(answer.ok(), `${path}: ${answer.status()}`).toBe(true);
  state.read = await answer.text();
});

/** A value set without `--environment` goes to previews too: every branch's app would run on production's database. */
export async function setsForProduction(commands: Locator) {
  await expect(commands.first()).toBeVisible();
  const sets = (await commands.allInnerTexts()).filter((command) => command.includes("weft env set "));
  expect(sets.length, "it shows how a variable is set").toBeGreaterThan(0);
  for (const set of sets) expect(set).toContain(" --environment production");
}
