// Steps for specs/features/dashboard/servers-draw.feature: which parts of the Servers page are drawn before the others
// have answered, and that nothing on it jumps. The page alone sees the answers a scenario says: the shard's team keeps
// the servers, accounts and bucket of other features.

import { expect, type Locator, type Page } from "@playwright/test";
import type { Cloud, Outputs, Server } from "@weft/sdk";
import { createBdd } from "playwright-bdd";

import { GOOD_SHIFT, layoutShift } from "../layout-shift.ts";
import { test } from "./fixtures.ts";
import { heldOn, holdBack, letCome } from "./slow-reads.ts";

const { Given, When, Then } = createBdd(test);

const SIZES = [
  { width: 1280, height: 800 },
  { width: 375, height: 844 },
];

/** The page's four reads, by the names `slow-reads.ts` holds them back under. */
const PATHS = {
  "servers list": "/v1/servers",
  "cloud accounts": "/v1/clouds",
  "edge address": "/v1/edge",
  storage: "/v1/storage",
} as const;
type Answers = Readonly<Record<keyof typeof PATHS, unknown>>;
const READS = Object.keys(PATHS) as (keyof typeof PATHS)[];

const DAY = 86_400_000;

function server(id: string): Server {
  const now = Date.now();
  return {
    id,
    host: "203.0.113.10",
    agent_version: "0.1.0",
    status: "online",
    first_seen: now - DAY,
    last_seen: now,
    memory_mb: 4096,
    reserved_mb: 512,
    apps: ["shop", "blog"],
    labels: ["prod", "preview", "build"],
  };
}

function answersFor(servers: number, clouds: number): Answers {
  // As long as the ids Weft makes: beside a shorter one the time of the last call fits on the same line, until it grows.
  const ids = Array.from({ length: servers }, (_, i) => `srv_mshp2pdxtn6zrv9${i + 1}`);
  const account: Cloud = {
    provider: "hetzner",
    region: "fsn1",
    max_servers: 3,
    servers: ids.slice(0, 1),
    scaling: "off",
    headroom: "room",
  };
  const edge: Outputs["edge.show"] = {};
  const storage: Outputs["storage.show"] = { bucket: null, degraded: [] };
  return {
    "servers list": ids.map(server),
    "cloud accounts": Array.from({ length: clouds }, () => account),
    "edge address": edge,
    storage,
  };
}

/** What each page has been answered while somebody was signed in: it asks before that too. */
const answered = new WeakMap<Page, Set<string>>();

Given(
  "the servers page has {int} server(s) and {int} cloud account(s)",
  async ({ page }, servers: number, clouds: number) => {
    const answers = answersFor(servers, clouds);
    const came = new Set<string>();
    answered.set(page, came);
    for (const read of READS) {
      await page.route(`**${PATHS[read]}`, async (route) => {
        const request = route.request();
        if (request.method() !== "GET") return route.fallback();
        await route.fulfill({ json: answers[read] });
        if (request.headers()["cookie"]) came.add(read);
      });
    }
  },
);

/** The code of a part, by words that only its file holds. */
const CODE: Readonly<Record<string, string>> = {
  "form that adds a server": "Any Linux box Weft can reach over SSH",
  "cloud accounts": "clouds-heading",
};
const codeComes = new WeakMap<Page, () => void>();

/** Runs `then` before the code of `part` is answered; it says whether it is. */
async function holdCode(page: Page, part: string, then: () => Promise<boolean>): Promise<void> {
  const words = CODE[part];
  if (!words) throw new Error(`no code is known for "${part}"`);
  await page.route("**/*.js", async (route) => {
    const response = await route.fetch();
    const body = await response.text();
    if (body.includes(words) && !(await then())) return route.abort();
    await route.fulfill({ response, body });
  });
}

Given("the code of the {string} is slow to come", async ({ page }, part: string) => {
  const gate = new Promise<boolean>((resolve) => codeComes.set(page, () => resolve(true)));
  await holdCode(page, part, () => gate);
});

Given("the code of the {string} cannot be fetched", async ({ page }, part: string) => {
  await holdCode(page, part, () => Promise.resolve(false));
});

When("the code comes", ({ page }) => codeComes.get(page)?.());

async function signIn(page: Page, login: string): Promise<void> {
  await page.goto("/servers/");
  await page.getByRole("link", { name: "Continue with GitHub" }).click();
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
}

When("I open the servers page as {string}", async ({ page }, login: string) => {
  await signIn(page, login);
  await has(page, "title");
});

/** The parts of the page, from the top. */
const PARTS: Readonly<Record<string, (page: Page) => Locator>> = {
  title: (page) => page.getByRole("heading", { name: "Servers", level: 1 }),
  servers: (page) => page.getByRole("list", { name: "Servers" }),
  "no servers": (page) => page.getByText("No servers yet"),
  "cloud accounts": (page) => page.getByRole("list", { name: "Cloud accounts" }),
  "edge address": (page) => page.getByRole("heading", { name: "Edge address" }),
  storage: (page) => page.getByRole("heading", { name: "Storage" }),
};

function partsOf(page: Page, names: string): Locator[] {
  return names
    .split(", ")
    .filter(Boolean)
    .map((name) => {
      const part = PARTS[name];
      if (!part) throw new Error(`the servers page has no part called "${name}"`);
      return part(page);
    });
}

async function has(page: Page, names: string): Promise<void> {
  for (const part of partsOf(page, names)) await expect(part).toBeVisible();
}

/** That none of `names` is drawn, once all that is not held back has answered and had half a second to be drawn. */
async function hasNotYet(page: Page, names: string): Promise<void> {
  await has(page, "title");
  const coming = () => READS.filter((read) => !heldOn(page).includes(read) && !answered.get(page)?.has(read));
  await expect.poll(coming, { message: "what is not held back has answered" }).toEqual([]);
  await page.waitForTimeout(500);
  for (const part of partsOf(page, names)) await expect(part).toHaveCount(0);
}

Then("the page has {string}", async ({ page }, names: string) => has(page, names));

Then("the page does not yet have {string}", async ({ page }, names: string) => hasNotYet(page, names));

Then("the page has {string}, and not yet {string}", async ({ page }, there: string, coming: string) => {
  await has(page, there);
  await hasNotYet(page, coming);
});

Then("the one line that says it loads is {string}", async ({ page }, line: string) => {
  await expect(page.locator('[aria-busy="true"]')).toHaveText([line]);
});

Then("the form that adds a server is open", async ({ page }) => {
  await expect(page.getByRole("button", { name: "Add a server" })).toHaveAttribute("aria-expanded", "true");
  await expect(page.getByRole("form", { name: "Connect a server" })).toBeVisible();
});

Then(
  "{string} stands under {string} and over {string}",
  async ({ page }, text: string, above: string, below: string) => {
    await has(page, `${above}, ${below}`);
    const top = async (part: Locator) => (await part.boundingBox())?.y ?? NaN;
    await expect(page.getByText(text)).toBeVisible();
    const error = await top(page.getByText(text));
    for (const part of partsOf(page, above)) expect(await top(part)).toBeLessThan(error);
    for (const part of partsOf(page, below)) expect(await top(part)).toBeGreaterThan(error);
  },
);

/** How far the page shifted at each width, opened anew with `late` held back until the rest is drawn. */
async function shiftsWith(page: Page, late: string): Promise<number[]> {
  const shifts: number[] = [];
  for (const size of SIZES) {
    await page.setViewportSize(size);
    // Leaves the page that is open first: it may still be reading, and an answer whose page is left never ends.
    await page.goto("about:blank");
    await holdBack(page, late);
    const comes = (read: keyof typeof PATHS) => page.waitForResponse(`**${PATHS[read]}`);
    const others = READS.filter((read) => read !== late).map(comes);
    await page.goto("/servers/");
    for (const other of others) await (await other).finished();
    // What they bring is drawn, and seen by whoever counts the shifts.
    await page.waitForTimeout(500);
    const last = comes(late as keyof typeof PATHS);
    await letCome(page, late);
    await (await last).finished();
    // What it brings may load code of its own, which takes its time on a busy machine.
    await expect(page.getByRole("heading", { name: "Storage" })).toBeVisible();
    await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
    shifts.push(await layoutShift(page));
  }
  return shifts;
}

const shifted = new WeakMap<Page, number[]>();

When(
  "I sign in as {string} and open the servers at desktop and phone widths, the {string} coming last",
  async ({ page }, login: string, late: string) => {
    await signIn(page, login);
    await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
    shifted.set(page, await shiftsWith(page, late));
  },
);

Then("nothing on the servers page jumped", ({ page }) => {
  const shifts = shifted.get(page) ?? [];
  expect(shifts).toHaveLength(SIZES.length);
  for (const [i, shift] of shifts.entries()) {
    expect(shift, `layout shift at ${SIZES[i]?.width}px`).toBeLessThanOrEqual(GOOD_SHIFT);
  }
});
