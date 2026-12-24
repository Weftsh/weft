// Steps for the last scenario of specs/features/dashboard/page-reads.feature: every page and every tab left within the
// second in which its answers still count for the page opened next, and come back to when they no longer do.

import { expect, type BrowserContext, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { test, URL } from "./fixtures.ts";
import { Held, type Opened, pagesOf } from "./page-reads.ts";
import { NOTHING_KEPT, routersKeep } from "./routers.ts";

const { When, Then } = createBdd(test);

/** No link leads to it while the project has no jobs; it reads only what every tab of a project does. */
const WITHOUT_A_LINK = "Jobs";

interface CameBack {
  readonly name: string;
  readonly way: "the back button" | "the forward button" | "a link";
  /** The addresses it read for that. */
  readonly again: ReadonlySet<string>;
}

interface Walked {
  /** The addresses each page read as a link opened it first, by its name. */
  readonly first: ReadonlyMap<string, ReadonlySet<string>>;
  readonly came: readonly CameBack[];
}

/** One browser page that goes from one of the dashboard's pages to another without loading. */
export class Walk {
  private readonly held: Held;
  private readonly page: Page;

  constructor(held: Held) {
    this.held = held;
    this.page = held.page;
  }

  /** Goes there, and says which addresses were read for it. */
  private async go(to: Opened, how: () => Promise<unknown>): Promise<ReadonlySet<string>> {
    this.held.afresh();
    await how();
    await this.held.shows(to);
    await expect(this.page).toHaveURL(to.href);
    await this.held.quiet();
    return new Set(this.held.asked.map(({ url }) => url));
  }

  click(to: Opened): Promise<ReadonlySet<string>> {
    return this.go(to, () => this.page.locator(`a[href="${to.href}"]`).first().click());
  }

  back(to: Opened): Promise<ReadonlySet<string>> {
    return this.go(to, () => this.page.goBack());
  }

  forward(to: Opened): Promise<ReadonlySet<string>> {
    return this.go(to, () => this.page.goForward());
  }

  /** The clock says so, and no timer fires: what a page repeats by itself is not what it reads for being opened. */
  async secondsPass(): Promise<void> {
    await this.page.clock.setSystemTime((await this.page.evaluate(() => Date.now())) + 3000);
  }
}

/** Opens `from` by its address, and leaves each of `pages`, which it has links to, for it and comes back. */
async function comeBackToEach(context: BrowserContext, from: Opened, pages: readonly Opened[]): Promise<Walked> {
  const own = await context.browser()?.newContext({ storageState: await context.storageState(), baseURL: URL });
  if (!own) throw new Error("the scenario has no browser to open a page in");
  const page = await own.newPage();
  await page.clock.install();
  await page.clock.pauseAt(Date.now() + 1000);
  await routersKeep(page, NOTHING_KEPT);
  const held = new Held(page);
  await held.hold();
  await held.releaseAll();
  await page.goto(from.href);
  await held.quiet();
  const walk = new Walk(held);
  const first = new Map<string, ReadonlySet<string>>();
  const came: CameBack[] = [];
  for (const here of pages) {
    const { name } = here;
    await walk.secondsPass();
    first.set(name, await walk.click(here));
    await walk.click(from);
    await walk.secondsPass();
    came.push({ name, way: "the back button", again: await walk.back(here) });
    await walk.back(from);
    await walk.secondsPass();
    came.push({ name, way: "the forward button", again: await walk.forward(here) });
    await walk.click(from);
  }
  // By a link a page is opened the same way each time: once for each walk is enough.
  const last = pages.at(-1);
  if (last) {
    await walk.secondsPass();
    came.push({ name: last.name, way: "a link", again: await walk.click(last) });
  }
  await own.close();
  return { first, came };
}

/** What the scenario's pages read, which link to each other. */
const seen = new WeakMap<BrowserContext, readonly Walked[]>();

async function comeBackTo(context: BrowserContext, pages: readonly Opened[]): Promise<void> {
  const [home, second, ...others] = pages.filter(({ name }) => name !== WITHOUT_A_LINK);
  if (!home || !second) throw new Error("a page alone cannot be left for another");
  // The longest walk is what the scenario takes: of tabs, which all link to each other, the last walk has two as well.
  const fromSecond = Math.floor(others.length / 4);
  const fromHome = others.slice(fromSecond);
  const half = Math.floor(fromHome.length / 2);
  const walks = [
    // Every page has a link on the first one, which has none to itself.
    comeBackToEach(context, home, [second, ...fromHome.slice(0, half)]),
    comeBackToEach(context, home, fromHome.slice(half)),
    comeBackToEach(context, second, [...others.slice(0, fromSecond), home]),
  ];
  seen.set(context, await Promise.all(walks));
}

const AND_COME_BACK = "as soon as it has drawn, and come back to each 3 seconds later";
/** Whose tabs are walked matters only to a project's; the others are the same whichever it is. */
const isTabOf = ({ href, tab }: Opened, page: string): boolean => tab === true && href.startsWith(page);

When(`I leave every page ${AND_COME_BACK}`, async ({ context }) => {
  await comeBackTo(
    context,
    pagesOf("reads").filter(({ tab }) => !tab),
  );
});

When(`I leave every tab of {string} ${AND_COME_BACK}`, async ({ context }, project: string) => {
  await comeBackTo(
    context,
    pagesOf(project).filter((one) => isTabOf(one, "/project/")),
  );
});

When(`I leave every tab of my team ${AND_COME_BACK}`, async ({ context }) => {
  await comeBackTo(
    context,
    pagesOf("reads").filter((one) => isTabOf(one, "/team/")),
  );
});

Then(
  "each asked again for all that is its own, by the back button, by the forward button and by a link",
  ({ context }) => {
    const walks = seen.get(context) ?? [];
    const first = new Map(walks.flatMap((walk) => [...walk.first]));
    expect(first.size, "pages walked").toBeGreaterThanOrEqual(4);
    // What all of them read is the page's around the tabs, which stays as a tab is left.
    const itsOwn = (name: string) =>
      [...(first.get(name) ?? [])].filter((url) => ![...first.values()].every((read) => read.has(url)));
    const notAsked = walks.flatMap(({ came }) =>
      came.flatMap(({ name, way, again }) =>
        itsOwn(name)
          .filter((url) => !again.has(url))
          .map((url) => `${name}, by ${way}: ${url.slice(URL.length)}`),
      ),
    );
    expect(notAsked, "what a page did not ask for again").toEqual([]);
  },
);
