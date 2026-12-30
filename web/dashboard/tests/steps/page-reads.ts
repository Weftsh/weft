// Steps for specs/features/dashboard/page-reads.feature: every page and every tab opened by its address, its answers
// held back and let go in the order the scenario says, and each read it made noted. The page's clock stands still but
// for the moments React waits (`until`), so what a page repeats every few seconds is asked for once.

import { expect, type BrowserContext, type Page, type Request, type Route } from "@playwright/test";
import { ROUTES, type SessionOperationId, type WhoAmI } from "@weft/sdk";
import { createBdd } from "playwright-bdd";

import {
  MARKETPLACE_HREF,
  NETWORKS_HREF,
  projectHref,
  SERVERS_HREF,
  TABS,
  TEAM_TABS,
  teamHref,
} from "../../src/links.ts";
import { ENTRY } from "../../src/kept-draw.ts";
import { test, URL } from "./fixtures.ts";
import { NOTHING_KEPT, routersKeep } from "./routers.ts";

const { When, Then } = createBdd(test);

/** The reads a page may start only once something has answered, and what each waits for. */
const LATER: readonly { readonly read: SessionOperationId; readonly on?: string; readonly waitsFor: string }[] = [
  { read: "deployments.logs", waitsFor: "which deployment" },
  // Asking always would cost every other project a read.
  { read: "firewall.show", on: "Domains", waitsFor: "a domain that stands at Cloudflare" },
  { read: "github.repositories", waitsFor: "the form that needs it to be open" },
  { read: "billing.show", waitsFor: "`me.bills`" },
  { read: "referrals.show", waitsFor: "`me.bills`" },
  { read: "alerts.list", waitsFor: "`me.mails`" },
  { read: "alerts.settings.get", on: "Alerts", waitsFor: "`me.mails`" },
  // Its links last five minutes, so the tab asks for them and a link that is pointed at does not.
  { read: "metrics.full", waitsFor: "nothing: it makes links that last five minutes" },
];

export interface Opened {
  readonly name: string;
  readonly href: string;
  /** Whether it is a tab, which its page's row of tabs says is open. */
  readonly tab?: boolean;
}

/** The pages a scenario names: "every page", "every tab of my team", or every tab of the project it names. */
export function pagesNamed(words: string): readonly Opened[] {
  if (words === "every page") {
    return [
      { name: "Projects", href: "/" },
      { name: "Servers", href: SERVERS_HREF },
      { name: "Networks", href: NETWORKS_HREF },
      { name: "Marketplace", href: MARKETPLACE_HREF },
    ];
  }
  if (words === "every tab of my team") {
    return TEAM_TABS.map(({ id, label }) => ({ name: label, href: teamHref(id), tab: true }));
  }
  const project = /^every tab of "([^"]+)"$/.exec(words)?.[1];
  if (!project) throw new Error(`no pages are known as: ${words}`);
  return TABS.map(({ id, label }) => ({ name: label, href: projectHref(project, id), tab: true }));
}

/** The routes a page reads by, as patterns of a path. */
const READS = (Object.entries(ROUTES) as [SessionOperationId, string][])
  .map(([id, route]) => [id, route.split(" ")] as const)
  .filter(([, [method]]) => method === "GET")
  .map(([id, [, path = ""]]) => ({
    id,
    path: new RegExp(`^${path.replace(/\{\w+\}/g, "[^/]+")}$`),
    plain: !path.includes("{"),
  }))
  // A path with no name in it before one that has: `/v1/x/all` is no `/v1/x/{name}`.
  .sort((a, b) => Number(b.plain) - Number(a.plain));

function readAt(url: string): SessionOperationId {
  const { pathname } = new globalThis.URL(url);
  const read = READS.find(({ path }) => path.test(pathname));
  if (!read) throw new Error(`no read is at ${pathname}`);
  return read.id;
}

/** How long React may keep back a part whose code came late, by a timer: `later.tsx`. It does so before a page's first
 * read too, so on a clock that never moved one page in eight asked for nothing when its scripts came in another order. */
export const REACT_WAITS_MS = 300;
/** A page that has asked for nothing this long, and has all it asked for, is done, or waits for its clock. */
const IDLE_MS = 250;
/** So often a page's clock may go on by that: what a page repeats is asked for again after two seconds at the soonest. */
const REACT_WAITS_AT_MOST = 5;

interface Asked {
  readonly read: SessionOperationId;
  readonly url: string;
  /** Whether nothing had answered yet when the page asked. */
  readonly atOnce: boolean;
}

/** One page whose answers come when the scenario lets them. */
export class Held {
  readonly page: Page;
  asked: Asked[] = [];
  private waiting: { readonly read: SessionOperationId; readonly go: () => Promise<void> }[] = [];
  /** All it asked for and has not got, its code too. */
  private readonly onTheirWay = new Set<Request>();
  private lastSeen = Date.now();
  private answered = false;
  private letGo = false;
  private waits = 0;

  constructor(page: Page) {
    this.page = page;
    const seen = (change: () => void) => {
      change();
      this.lastSeen = Date.now();
    };
    page.on("request", (request) => seen(() => this.onTheirWay.add(request)));
    page.on("requestfinished", (request) => seen(() => this.onTheirWay.delete(request)));
    page.on("requestfailed", (request) => seen(() => this.onTheirWay.delete(request)));
  }

  async hold(): Promise<void> {
    await this.page.route("**/v1/**", async (route) => {
      const read = readAt(route.request().url());
      this.asked.push({ read, url: route.request().url(), atOnce: !this.answered });
      const go = async () => {
        this.answered = true;
        await answer(route, read);
        await (await route.request().response())?.finished();
      };
      if (this.letGo) await go();
      else this.waiting.push({ read, go });
    });
  }

  /** Lets those of the answers held so far come that `only` names, the last asked for first, one after the other. */
  async release(only: (read: SessionOperationId) => boolean): Promise<void> {
    const now = this.waiting.filter(({ read }) => only(read)).reverse();
    this.waiting = this.waiting.filter((held) => !now.includes(held));
    for (const { go } of now) await go();
  }

  async releaseAll(): Promise<void> {
    this.letGo = true;
    await this.release(() => true);
  }

  /** Forgets what was asked so far, for a page that goes on to another. */
  afresh(): void {
    this.asked = [];
    this.waits = 0;
  }

  private idle(): boolean {
    const held = this.waiting.length;
    return this.onTheirWay.size <= held && Date.now() - this.lastSeen >= IDLE_MS;
  }

  /** Waits until the page is as `what` says, moving its clock on only when it is idle and is not. */
  async until(what: string, done: () => boolean | Promise<boolean>): Promise<void> {
    const look = async () => {
      if (await done()) return true;
      if (this.idle() && this.waits < REACT_WAITS_AT_MOST) {
        this.waits += 1;
        await this.page.clock.runFor(REACT_WAITS_MS);
        this.lastSeen = Date.now();
      }
      return false;
    };
    const message = `${this.page.url()} ${what}`;
    await expect.poll(look, { message, intervals: [20], timeout: 15_000 }).toBe(true);
  }

  signedIn(): Promise<void> {
    return this.until("shows who is signed in", () => this.page.getByRole("button", { name: "Sign out" }).isVisible());
  }

  /** Waits until `opened` is what the page shows. It asks for its own as it is drawn, so the page is idle only when it
   * asked for nothing for a while from then on: before, it is the page left that asks for nothing. */
  async shows({ name, tab }: Opened): Promise<void> {
    const says = tab
      ? this.page.getByRole("link", { name, exact: true }).and(this.page.locator('[aria-current="page"]'))
      : this.page.getByRole("heading", { level: 1, name, exact: true });
    // `expect` would look again only a tenth of a second later, at every step of a walk.
    await says.waitFor({ timeout: 5_000 });
    this.lastSeen = Date.now();
  }

  /** Waits until the page has drawn all it has, and asks for nothing more. */
  async quiet(): Promise<void> {
    await this.signedIn();
    const loading = this.page.locator('[aria-busy="true"]');
    await this.until("has drawn all it reads", async () => this.idle() && (await loading.count()) === 0);
  }
}

/** The control plane's answer; to who is asking, that it bills and mails too, so that every tab of the team is shown. */
async function answer(route: Route, read: SessionOperationId): Promise<void> {
  if (read !== "auth.whoami") return route.continue();
  const response = await route.fetch();
  const me = (await response.json()) as WhoAmI;
  await route.fulfill({ response, json: { ...me, bills: true, mails: true } });
}

const isWho = (read: SessionOperationId) => read === "auth.whoami";

/** Opens each of `pages`, a few at a time, and lets its answers come as `order` has it. Each is in a browser of its own
 * that is signed in as `context` is, as the tabs of one browser share its clock. It has seen no page before, unless
 * `before`: one that has draws what it kept, whose parts then ask at once for what the page itself should have asked
 * for. */
async function openEach(
  context: BrowserContext,
  pages: string,
  order: (held: Held) => Promise<void>,
  before = false,
): Promise<ReadonlyMap<Opened, readonly Asked[]>> {
  const stored = async () => JSON.stringify((await context.storageState()).origins);
  // Who I am is written a moment after the page has drawn it.
  if (before) await expect.poll(stored, "what the browser kept").toMatch(new RegExp(`${ENTRY}.*auth\\.whoami`));
  const { cookies, origins } = await context.storageState();
  const storageState = { cookies, origins: before ? origins : [] };
  const made = new Map<Opened, readonly Asked[]>();
  const left = [...pagesNamed(pages)];
  const one = async () => {
    for (let opened = left.shift(); opened; opened = left.shift()) {
      const own = await context.browser()?.newContext({ storageState, baseURL: URL });
      if (!own) throw new Error("the scenario has no browser to open a page in");
      const page = await own.newPage();
      // `install` alone leaves the clock running.
      await page.clock.install();
      await page.clock.pauseAt(Date.now() + 1000);
      await routersKeep(page, NOTHING_KEPT);
      const held = new Held(page);
      await held.hold();
      await page.goto(opened.href);
      // The page asks who I am last of what it asks at once.
      await held.until("asks who I am", () => held.asked.some(({ read }) => isWho(read)));
      await order(held);
      await held.releaseAll();
      await held.quiet();
      await held.shows(opened);
      made.set(opened, held.asked);
      await own.close();
    }
  };
  await Promise.all(Array.from({ length: 4 }, one));
  return made;
}

/** What the scenario's pages asked for. */
const seen = new WeakMap<BrowserContext, ReadonlyMap<Opened, readonly Asked[]>>();

const askedOn = (context: BrowserContext) => [...(seen.get(context) ?? [])];

When(
  /^I open (every .+) by its address, and no answer comes until each has asked$/,
  async ({ context }, pages: string) => {
    seen.set(context, await openEach(context, pages, async () => undefined));
  },
);

When(
  /^I open (every .+) by its address, and who I am is the last answer to come$/,
  async ({ context }, pages: string) => {
    seen.set(context, await openEach(context, pages, (held) => held.release((read) => !isWho(read))));
  },
);

When(/^I open (every .+) by its address, and each draws what I saw before$/, async ({ context }, pages: string) => {
  const order = (held: Held) => held.signedIn();
  seen.set(context, await openEach(context, pages, order, true));
});

When(
  /^I open (every .+) by its address, and who I am is the first answer to come$/,
  async ({ context }, pages: string) => {
    const order = async (held: Held) => {
      await held.release(isWho);
      await held.signedIn();
    };
    seen.set(context, await openEach(context, pages, order));
  },
);

Then("each had asked by then for all it reads", ({ context }) => {
  const late = askedOn(context).flatMap(([{ name }, asked]) =>
    asked
      .filter(({ url, atOnce }) => !atOnce && !asked.some((other) => other.atOnce && other.url === url))
      .filter(({ read }) => !LATER.some((later) => later.read === read && (later.on ?? name) === name))
      .map(({ read }) => `${name}: ${read}`),
  );
  expect(askedOn(context)).not.toHaveLength(0);
  expect(late, "what a page asked for only once something had answered").toEqual([]);
});

Then("none asked for anything twice", ({ context }) => {
  const twice = askedOn(context).flatMap(([{ name }, asked]) =>
    asked
      .filter(({ url }, at) => asked.findIndex((other) => other.url === url) < at)
      .map(({ read }) => `${name}: ${read}`),
  );
  expect(askedOn(context)).not.toHaveLength(0);
  expect(twice, "what a page asked for twice").toEqual([]);
});
