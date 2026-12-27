// Steps for a page whose reads are slow or fail (specs/features/dashboard: servers, metrics, projects and deployments): the scenario holds an
// operation's answers back, then gives or refuses them. The page's clock is the test's ("the page's timers run as the
// scenario says"), so nothing waits the seconds that pass.

import { expect, type Page, type Route } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { lastRead, oldLine, stillAt } from "../last-read.ts";
import { minutesPass } from "../page-clock.ts";
import { forPeriodShown } from "../period-shown.ts";
import { longWord } from "./common.ts";
import { test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

/** What the page reads, as the scenarios name it. */
const READS: Readonly<Record<string, RegExp>> = {
  "servers list": /\/v1\/servers$/,
  "projects list": /\/v1\/projects$/,
  project: /\/v1\/projects\/[^/]+$/,
  "jobs list": /\/v1\/projects\/[^/]+\/jobs$/,
  "deployments list": /\/v1\/projects\/[^/]+\/deployments$/,
  "domains list": /\/v1\/projects\/[^/]+\/domains$/,
  "variables list": /\/v1\/projects\/[^/]+\/env$/,
  "cloud accounts": /\/v1\/clouds$/,
  "edge address": /\/v1\/edge$/,
  "marketplace catalog": /\/v1\/marketplace\/catalog$/,
  "endpoint's deliveries": /\/v1\/hooks\/[^/]+\/deliveries$/,
  storage: /\/v1\/storage$/,
  "first lines of the log": /\/v1\/projects\/[^/]+\/logs\?lines=\d+$/,
  metrics: /\/v1\/projects\/[^/]+\/metrics(\?|$)/,
  "links to the servers": /\/v1\/projects\/[^/]+\/metrics\/full$/,
  "router's answer": /\/\.weft\/metrics\?/,
};

interface Held {
  /** The reads on their way, oldest first. */
  waiting: Route[];
  /** The address of each asked for since the answers were held back: a link pointed at asks for its own period too. */
  asked: string[];
  /** The most of one address that were ever on their way at once. */
  most: number;
  letGo: boolean;
}

const held = new WeakMap<Page, Map<string, Held>>();

function heldBack(page: Page, what: string): Held {
  const found = held.get(page)?.get(what);
  if (!found) throw new Error(`the scenario never held the ${what} back`);
  return found;
}

/** What the scenario holds back, or has. */
export const heldOn = (page: Page): readonly string[] => [...(held.get(page)?.keys() ?? [])];

/** The reads on their way to the address asked for last, oldest first. */
function sameAsLast({ waiting, asked }: Held): Route[] {
  return waiting.filter((route) => route.request().url() === asked.at(-1));
}

/** The reads on their way for what the page shows now, oldest first: none for a period it showed before. */
function forWhatIsShown(page: Page, { waiting }: Held): Route[] {
  return waiting.filter((route) => forPeriodShown(route.request().url(), page.url()));
}

export async function holdBack(page: Page, what: string): Promise<void> {
  const url = READS[what];
  if (!url) throw new Error(`no read is called "${what}"`);
  // Held back again: what the last time still held is let go.
  const before = held.get(page)?.get(what);
  if (before) {
    before.letGo = true;
    for (const route of before.waiting.splice(0)) await route.fallback();
  }
  const now: Held = { waiting: [], asked: [], most: 0, letGo: false };
  held.set(page, (held.get(page) ?? new Map<string, Held>()).set(what, now));
  await page.route(url, async (route) => {
    const request = route.request();
    // The page asks before anyone has signed in too, and is refused at once; a router is asked with no cookie.
    const signedOut = !request.headers()["cookie"] && what !== "router's answer";
    if (now.letGo || request.method() !== "GET" || signedOut) return route.fallback();
    now.asked.push(request.url());
    now.waiting.push(route);
    // One the page gave up on is on its way no more.
    const gone = () => void (now.waiting = now.waiting.filter((other) => other !== route));
    request.response().then((answer) => answer ?? gone(), gone);
    now.most = Math.max(now.most, sameAsLast(now).length);
  });
}

/**
 * The oldest read on its way, once there is one. Those after it stay held: each takes as long as it did. The page's
 * time goes on until then, in steps too short for the page to give a read up between two: it gives one up after a
 * minute, and asks again a while after.
 */
async function oldest(page: Page, what: string): Promise<Route> {
  const now = heldBack(page, what);
  const onItsWay = async () => {
    if (forWhatIsShown(page, now).length === 0) await page.clock.runFor(5000);
    return forWhatIsShown(page, now).length;
  };
  await expect
    .poll(onItsWay, { message: `the page asks for the ${what}`, intervals: [100], timeout: 15_000 })
    .toBeGreaterThan(0);
  const [route] = forWhatIsShown(page, now);
  if (!route) throw new Error(`no ${what} is on its way`);
  now.waiting = now.waiting.filter((other) => other !== route);
  return route;
}

Given("the {string} is/are slow to come", async ({ page }, what: string) => {
  await holdBack(page, what);
});

Given(
  "the team has a cloud account whose edge address is {string}, both slow to come",
  async ({ page }, address: string) => {
    const cloud = {
      provider: "hetzner",
      region: "fsn1",
      max_servers: 3,
      servers: [],
      scaling: "off",
      headroom: "room",
    };
    await page.route(READS["cloud accounts"] ?? "", (route) => route.fulfill({ json: [cloud] }));
    await page.route(READS["edge address"] ?? "", (route) =>
      route.fulfill({ json: { edge: { cloud: "hetzner", address, holder: "srv_browser", since: 1 } } }),
    );
    await holdBack(page, "cloud accounts");
    await holdBack(page, "edge address");
  },
);

Given("my browser is older than {string}", async ({ page }, name: string) => {
  await page.addInitScript((missing) => {
    const [type = "", method = ""] = missing.split(".");
    Reflect.deleteProperty((globalThis as unknown as Record<string, object>)[type] ?? {}, method);
  }, name);
});

Given("the team has no server", async ({ page }) => {
  await page.route(READS["servers list"] ?? "", (route) => route.fulfill({ json: [] }));
});

/** Opens the page at `path` signed in as `login`, and waits for no more than `loading`, what it says until its list is in. */
export async function openComing(page: Page, path: string, login: string, loading: string): Promise<void> {
  await page.goto(path);
  await page.getByRole("link", { name: "Continue with GitHub" }).click();
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByText(loading)).toBeVisible();
}

When("I open the servers signed in as {string}, and they are still coming", async ({ page }, login: string) => {
  await openComing(page, "/servers/", login, "Loading servers…");
});

When(
  "I open the project {string} signed in as {string}, and its deployments are still coming",
  async ({ page }, name: string, login: string) => {
    await openComing(page, `/project/?name=${encodeURIComponent(name)}`, login, "Loading deployments…");
  },
);

When(
  "I open the logs of {string} signed in as {string}, and they are still coming",
  async ({ page }, name: string, login: string) => {
    await openComing(page, `/project/?name=${encodeURIComponent(name)}&tab=logs`, login, "Loading logs…");
  },
);

When("I go to the projects and back to the servers", async ({ page }) => {
  await page.getByRole("link", { name: "Projects", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Projects", level: 1 })).toBeVisible();
  await page.getByRole("link", { name: "Servers", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Servers", level: 1 })).toBeVisible();
});

When("{int} seconds pass", async ({ page }, seconds: number) => {
  await page.clock.runFor(seconds * 1000);
});

When("the page asks for the {string}", async ({ page }, what: string) => {
  await expect.poll(() => forWhatIsShown(page, heldBack(page, what)).length).toBeGreaterThan(0);
});

/** Lets the oldest read on its way go on to its answer. */
export async function letCome(page: Page, what: string): Promise<void> {
  await (await oldest(page, what)).fallback();
}

When("the {string} come(s)", async ({ page }, what: string) => {
  await letCome(page, what);
});

async function refuse(page: Page, what: string, message: string): Promise<void> {
  const route = await oldest(page, what);
  await route.fulfill({ status: 500, json: { code: "internal", message } });
  await (await route.request().response())?.finished();
}

When("the {string} is/are refused, saying {string}", async ({ page }, what: string, message: string) => {
  await refuse(page, what, message);
});

When(
  "the {string} is/are refused, saying a word of {int} characters",
  async ({ page }, what: string, characters: number) => {
    await refuse(page, what, longWord(characters));
  },
);

Then("the page has asked for the {string} once", ({ page }, what: string) => {
  const { asked } = heldBack(page, what);
  expect(asked.filter((url) => url === asked.at(-1))).toHaveLength(1);
});

Then("the page has not asked for the {string}", ({ page }, what: string) => {
  expect(heldBack(page, what).asked).toEqual([]);
});

Then("the page asks for the {string} afresh, beside the one on its way", async ({ page }, what: string) => {
  await expect.poll(() => heldBack(page, what).waiting.length).toBe(2);
});

Then("the page never had two of the {string} on their way", ({ page }, what: string) => {
  const { asked, most } = heldBack(page, what);
  expect(asked, `the ${what} asked for`).not.toHaveLength(0);
  expect(most).toBe(1);
});

/** The line that says `what` is old. */
const saidOld = (page: Page, what: string) => page.getByText(oldLine(what));

/** When that line says it was last read, as the page's reader has it: "14:05", or "Sun 6 Dec 23:10". */
const readAt = async (page: Page, what: string) => lastRead(await saidOld(page, what).innerText(), what);

Then("I am told {string} old, and when it was last read", async ({ page }, what: string) => {
  await expect(saidOld(page, what)).toBeVisible();
  const before = await readAt(page, what);
  // The time is the last answer's, however long the page goes on without another: over midnight it gains its day.
  await minutesPass(page, 3);
  await expect.poll(() => readAt(page, what)).toMatch(stillAt(before));
});

Then("I am told {string} old", async ({ page }, what: string) => {
  await expect(saidOld(page, what)).toBeVisible();
});

Then("I am not told {string} old", async ({ page }, what: string) => {
  await expect(saidOld(page, what)).toHaveCount(0);
});

/** What stands under the charts, at their left and right ends. */
const chartEnds = (page: Page) => page.locator("figure > div[aria-hidden] > span");

Then("the charts go from {string} to {string}", async ({ page }, from: string, to: string) => {
  await expect(chartEnds(page)).toHaveText([from, to]);
});

/** The charts of old figures end at the time the line about `what` gives, and begin at one that reads as `from`. */
async function endAtLastRead(page: Page, what: string, from: RegExp): Promise<void> {
  await expect(chartEnds(page)).toHaveText([from, stillAt(await readAt(page, what))]);
}

// Just after midnight the hour before began yesterday, and says so.
Then("the charts end when {string} said to be last read, and begin at a time too", async ({ page }, what: string) =>
  endAtLastRead(page, what, /^(\w{3} \d+ \w+ )?\d\d:\d\d$/),
);

Then("the charts end when {string} said to be last read, and begin on a day before", async ({ page }, what: string) =>
  endAtLastRead(page, what, /^\w{3} \d+ \w+ \d\d:\d\d$/),
);

Then("{string} is on the page once", async ({ page }, text: string) => {
  // Once every read refused has been drawn: a second notice would come with the second refusal. The refusals are all in
  // by now ("is refused" waits for that), and the page never goes quiet while the reads after them are held.
  await expect(page.getByText(text).first()).toBeVisible();
  await page.clock.runFor(500);
  await expect(page.getByText(text)).toHaveCount(1);
});
