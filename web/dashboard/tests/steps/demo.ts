// Steps for specs/features/dashboard/demo.feature: a browser that looks around the demo (decision 2439). The dashboard
// draws what the demo answers. What it has no samples of yet these steps answer in its place, and only that: an operation
// that is not in `SAMPLES` is refused as it is, and the scenario says so.

import { expect, type BrowserContext, type Page } from "@playwright/test";
import { DEMO_URL, type Outputs, signInUrl } from "@weft/sdk";
import { createBdd, type DataTable } from "playwright-bdd";

import { MARKETPLACE_HREF, NETWORKS_HREF } from "../../src/links.ts";
import { test } from "./fixtures.ts";
import { kept } from "./kept.ts";
import { answeredAt } from "./sign-in-address.ts";

const { When, Then } = createBdd(test);

const WITHOUT = process.env.WEFT_TEST_BILLED_URL ?? "";
const LINK = "Look around the demo";
const SAID = "This is sample data";
/** The domain of every sample's address (`APPS_DOMAIN` of the contracts), which Projects shows for each. */
const SAMPLE = "weft-demo.example";

const now = Date.now();
const minute: Outputs["metrics.get"]["minutes"][number] = {
  at: now - 600_000,
  requests: 120,
  ok: 120,
  redirects: 0,
  client_errors: 0,
  server_errors: 0,
  p50_us: 20_000,
  p95_us: 60_000,
  bytes_out: 90_000,
};
const server = {
  id: "srv_sample",
  agent_version: "0.1.0",
  status: "online",
  first_seen: now - 900_000_000,
  last_seen: now,
  reserved_mb: 256,
};
/** What the demo is to answer (epic #2430), by path. */
const SAMPLES: readonly (readonly [RegExp, unknown])[] = [
  [/\/logs$/, { lines: [], next: 0 } satisfies Outputs["logs.get"]],
  [/\/metrics$/, { minutes: [minute] } satisfies Outputs["metrics.get"]],
  [/\/uptime$/, { status: "up", answered: 60, checked: 60, checks: [], outages: [] } satisfies Outputs["uptime.get"]],
  [/\/jobs$/, { project: "shop", jobs: [] } satisfies Outputs["jobs.list"]],
  [/^\/v1\/servers$/, [server]],
  [/^\/v1\/clouds$/, [] satisfies Outputs["clouds.list"]],
  [/^\/v1\/edge$/, {} satisfies Outputs["edge.show"]],
  [/^\/v1\/storage$/, { bucket: null, degraded: [] } satisfies Outputs["storage.show"]],
];

/** What the demo refused the pages of a browser. */
const refused = new WeakMap<BrowserContext, string[]>();

async function withSamples(context: BrowserContext): Promise<void> {
  if (refused.has(context)) return;
  const told: string[] = [];
  refused.set(context, told);
  await context.route(/\/v1\/(?!auth\/)/, async (route) => {
    const { pathname } = new URL(route.request().url());
    const answer = await route.fetch();
    const sample = SAMPLES.find(([path]) => path.test(pathname))?.[1];
    const demos = answer.headers()["x-weft-team"] === "demo";
    if (demos && answer.status() === 403 && sample !== undefined) {
      return route.fulfill({ status: 200, headers: { "x-weft-team": "demo" }, json: sample });
    }
    if (demos && !answer.ok()) told.push(`${route.request().method()} ${pathname}: ${answer.status()}`);
    return route.fulfill({ response: answer });
  });
}

const bar = (page: Page) => page.getByRole("banner").getByText(SAID);
const toGitHub = (page: Page) => page.getByRole("banner").getByRole("link", { name: "Continue with GitHub" });
const main = (page: Page) => page.getByRole("main");

/** Waits until a page of the demo has drawn all it reads. */
async function drawnInDemo(page: Page): Promise<void> {
  await expect(bar(page)).toBeVisible();
  await expect(page.getByRole("button", { name: "Leave the demo" })).toBeVisible();
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
}

When("I look around the demo", async ({ page, context }) => {
  await withSamples(context);
  if (!page.url().startsWith("http")) await page.goto("/");
  await page.getByRole("link", { name: LINK }).click();
  await drawnInDemo(page);
});

/** The other tab of a scenario. It has drawn the projects and waits at the marketplace, which reads on no timer: a page
 * that does finds out by itself that who is signed in has changed, before the scenario goes on in it or in between. */
const others = new WeakMap<BrowserContext, Page>();

async function toMarketplace(tab: Page): Promise<void> {
  await tab.getByRole("navigation", { name: "Main" }).getByRole("link", { name: "Marketplace" }).click();
  await expect(tab).toHaveURL((url) => url.pathname === MARKETPLACE_HREF);
  await expect(tab.getByRole("heading", { level: 1, name: "Marketplace" })).toBeVisible();
  await expect(tab.locator('[aria-busy="true"]')).toHaveCount(0);
}

async function anotherTab(context: BrowserContext, project: string): Promise<void> {
  const other = await context.newPage();
  others.set(context, other);
  await other.goto("/");
  await expect(main(other).getByText(project).first()).toBeVisible();
  await toMarketplace(other);
}

When("I look around the demo in two tabs", async ({ page, context }) => {
  await withSamples(context);
  await page.goto(DEMO_URL);
  await drawnInDemo(page);
  await expect(main(page).getByText(SAMPLE).first()).toBeVisible();
  await anotherTab(context, SAMPLE);
  // Something is there to be left.
  await expect.poll(async () => (await kept(page))?.team).toBe("demo");
});

When("another tab has drawn {string} and waits at the marketplace", async ({ context }, project: string) => {
  await anotherTab(context, project);
  await expect(others.get(context)!.getByRole("button", { name: "Sign out" })).toBeVisible();
});

When("the other tab waits at the marketplace again", async ({ context }) => {
  await toMarketplace(others.get(context)!);
});

When("I go on from the demo to GitHub as {string}", async ({ page }, login: string) => {
  await toGitHub(page).click();
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
});

When("I leave the demo", async ({ page }) => {
  await page.getByRole("button", { name: "Leave the demo" }).click();
});

When("somebody sends me the link into the demo", async ({ page }) => {
  await page.goto(DEMO_URL);
});

When("I go to {string} in the demo", async ({ page }, name: string) => {
  await page.getByRole("navigation", { name: "Main" }).getByRole("link", { name }).click();
  await expect(page.getByRole("heading", { level: 1, name })).toBeVisible();
  await drawnInDemo(page);
});

When("I open its first project", async ({ page }) => {
  await page.getByRole("list", { name: "Projects" }).getByRole("link").first().click();
  await expect(page.getByRole("list", { name: "Deployments" })).toBeVisible();
  await drawnInDemo(page);
});

When("I open the sign-in page of a control plane without a demo", async ({ page }) => {
  const told = page.waitForResponse((answer) => answer.url().endsWith("/v1/me"));
  await page.goto(`${WITHOUT}/`);
  await told;
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
});

Then("it does not offer the demo, and its link into the demo leads to {string}", async ({ page }, title: string) => {
  await expect(page.getByRole("link", { name: "Continue with GitHub" })).toBeVisible();
  await expect(page.getByText("demo")).toHaveCount(0);
  expect((await page.goto(`${WITHOUT}${DEMO_URL}`))?.status()).toBe(404);
  await expect(page.getByRole("heading", { name: title })).toBeVisible();
});

When(
  "it is slow to say that there is a demo at {string}, nothing on the sign-in page moves as the link comes",
  async ({ page }, host: string) => {
    const at = await answeredAt(page, host);
    let answer = () => {};
    const held = new Promise<void>((done) => (answer = done));
    await page.route("**/v1/me", async (route) => held.then(() => route.fallback()));
    await page.goto(at);
    const under = page.getByText("By signing in you agree to the terms");
    await expect(under).toBeVisible();
    const before = await under.boundingBox();
    await expect(page.getByRole("link", { name: LINK })).toHaveCount(0);
    answer();
    await expect(page.getByRole("link", { name: LINK })).toBeVisible();
    expect(await under.boundingBox()).toEqual(before);
  },
);

const fill = (element: Element) => getComputedStyle(element).backgroundColor;

Then("the sign-in page offers the demo, more quietly than {string}", async ({ page }, button: string) => {
  const link = page.getByRole("link", { name: LINK });
  const first = page.getByRole("link", { name: button });
  await expect(link).toBeVisible();
  expect(await link.evaluate(fill), "the link's background").toBe("rgba(0, 0, 0, 0)");
  expect(await first.evaluate(fill), "the button's background").not.toBe("rgba(0, 0, 0, 0)");
  expect((await link.boundingBox())!.y).toBeGreaterThan((await first.boundingBox())!.y);
});

Then(
  "the page says that it is sample data, with {string} in reach at desktop and phone widths",
  async ({ page }, button: string) => {
    for (const width of [1280, 1024, 320, 375]) {
      await page.setViewportSize({ width, height: 800 });
      // At the foot of the page too, whose last line the bar does not cover.
      await page.evaluate(() => window.scrollTo(0, document.documentElement.scrollHeight));
      await expect(bar(page)).toBeInViewport();
      const link = page.getByRole("banner").getByRole("link", { name: button });
      await expect(link).toBeInViewport({ ratio: 1 });
      await expect(link).toHaveAttribute("href", signInUrl("/", "demo"));
    }
    const last = await main(page).evaluate((element) => element.lastElementChild!.getBoundingClientRect().bottom);
    expect(last, "where the page's last line ends").toBeLessThanOrEqual((await toGitHub(page).boundingBox())!.y);
  },
);

Then("nothing on it needs a person, and {string} is its one main button", async ({ page }, button: string) => {
  for (const name of ["Sign out", "Feedback", "Skip for now"]) {
    await expect(page.getByRole("button", { name })).toHaveCount(0);
  }
  await expect(page.getByText("Worth doing next")).toHaveCount(0);
  const colour = await toGitHub(page).evaluate(fill);
  const same = await page
    .locator("a, button")
    .evaluateAll(
      (all, c) => all.filter((e) => getComputedStyle(e).backgroundColor === c).map((e) => e.textContent),
      colour,
    );
  expect(same).toEqual([button]);
});

/** That the page or tab says `what`, once, with a way to GitHub of its own beside the bar's. */
async function saysWhatFor(page: Page, title: string, what: string): Promise<void> {
  await expect(main(page).getByRole("heading", { name: title, exact: true })).toBeVisible();
  await expect(main(page).getByText(what)).toBeVisible();
  const own = main(page).getByRole("link", { name: "Continue with GitHub" });
  await expect(own).toHaveAttribute("href", signInUrl("/", "demo"));
  await drawnInDemo(page);
}

/** Opens all that `table` names, holds each to what it says, and gives what each asked the API for. The first is opened
 * once more at the end, and only that time counts: the demo is always building something, so the page that led here reads
 * again every few seconds, and what it asks until it is gone would count as the first one's. */
async function askedByEach(page: Page, table: DataTable, open: (title: string) => Promise<void>) {
  const show = async ([title, what]: [string, string]) => {
    await open(title);
    await saysWhatFor(page, title, what);
  };
  const [first, ...others] = table.raw() as [[string, string], ...[string, string][]];
  await show(first);
  let asked = new Set<string>();
  page.on("request", (request) => request.url().includes("/v1/") && asked.add(new URL(request.url()).pathname));
  const each: { title: string; asked: string[] }[] = [];
  for (const one of [...others, first]) {
    asked = new Set();
    await show(one);
    each.push({ title: one[0], asked: [...asked] });
  }
  return each;
}

Then("each page the demo leaves out says what it is for:", async ({ page }, pages: DataTable) => {
  const each = await askedByEach(page, pages, async (title) => {
    // Networks is reached from Projects alone. Opened by its address, it is a page just loaded.
    if (title === "Networks") await page.goto(NETWORKS_HREF);
    else await page.getByRole("navigation", { name: "Main" }).getByRole("link", { name: title }).click();
  });
  for (const { title, asked } of each) expect(asked, `what ${title} asks`).toEqual(["/v1/me"]);
});

Then("each tab the demo leaves out says what it is for:", async ({ page }, tabs: DataTable) => {
  const each = await askedByEach(page, tabs, (title) =>
    main(page).getByRole("link", { name: title, exact: true }).click(),
  );
  // What the page around the tab reads, and nothing of the tab's.
  const around = /^\/v1\/(me|projects\/[^/]+(\/(uptime|jobs))?)$/;
  for (const { title, asked } of each) {
    expect(
      asked.filter((path) => !around.test(path)),
      `what ${title} asks`,
    ).toEqual([]);
  }
});

Then("the demo refused nothing", async ({ context }) => {
  expect(refused.get(context)).toEqual([]);
});

Then("I am still signed in as {string}", async ({ page }, login: string) => {
  await expect(page.getByRole("banner").getByText(login)).toBeVisible();
  await expect(bar(page)).toHaveCount(0);
});

/** Goes on to the projects in the other tab, and holds both to `shows` and to nothing of `gone`, kept or on the screen. */
async function bothTabs(page: Page, shows: (tab: Page) => Promise<void>, gone: readonly string[]): Promise<void> {
  const other = others.get(page.context())!;
  await shows(page);
  // The press alone, without the pointer coming over the link first: that fetches the page ahead, which finds out that who
  // is signed in has changed and may take the link away before it is pressed.
  await other.getByRole("navigation", { name: "Main" }).getByRole("link", { name: "Projects" }).dispatchEvent("click");
  for (const tab of [other, page]) {
    await shows(tab);
    const said = await tab.evaluate(() => document.body.innerText);
    for (const words of gone) {
      expect(said).not.toContain(words);
      await expect.poll(async () => JSON.stringify(await kept(tab))).not.toContain(words);
    }
  }
}

Then(
  "this tab, and the other as I go on in it, shows {string} and nothing of the demo",
  async ({ page }, project: string) => {
    const mine = (tab: Page) => expect(main(tab).getByText(project, { exact: true })).toBeVisible();
    await bothTabs(page, mine, [SAMPLE, SAID, "made-up sample data"]);
  },
);

Then(
  "this tab, and the other as I go on in it, shows the demo and nothing of {string}",
  async ({ page }, project: string) => {
    const demo = async (tab: Page) => {
      await drawnInDemo(tab);
      await expect(main(tab).getByText(SAMPLE).first()).toBeVisible();
    };
    await bothTabs(page, demo, [project, "octocat"]);
  },
);

Then("this tab, and the other as I go on in it, shows the sign-in page and nothing of the demo", async ({ page }) => {
  const signIn = (tab: Page) => expect(tab.getByRole("link", { name: LINK })).toBeVisible();
  await bothTabs(page, signIn, [SAMPLE, SAID, "made-up sample data"]);
});
