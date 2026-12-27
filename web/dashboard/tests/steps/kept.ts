// Steps for what the browser keeps of the answers between visits (specs/features/dashboard/moving-around.feature,
// decision 0263): what a page just loaded draws while the API answers nothing, and what is left in the browser's storage.

import { randomBytes } from "node:crypto";

import { expect, type BrowserContext, type Page, type Route } from "@playwright/test";
import { signInUrl } from "@weft/sdk";
import { createBdd } from "playwright-bdd";

import { ENTRY, type Kept } from "../../src/kept-draw.ts";
import { projectHref, SERVERS_HREF } from "../../src/links.ts";
import { asOperator, S3, test } from "./fixtures.ts";
import { pagesNamed } from "./page-reads.ts";
import { connect, row, thatServer } from "./servers.ts";

const { Given, When, Then } = createBdd(test);

const ready = (page: Page) => expect(page.locator('[aria-busy="true"]')).toHaveCount(0);

const keptText = (page: Page) => page.evaluate((entry) => localStorage.getItem(entry), ENTRY);
export const kept = async (page: Page) => JSON.parse((await keptText(page)) ?? "null") as Kept | null;

/** All that the browser keeps for the dashboard, whichever way: cookies, both storages, databases and caches. */
async function everythingStored(page: Page): Promise<string> {
  const { cookies, origins } = await page.context().storageState({ indexedDB: true });
  const others = await page.evaluate(async () => [{ ...sessionStorage }, { ...localStorage }, await caches.keys()]);
  expect(others[2], "caches, which this does not look into").toEqual([]);
  return JSON.stringify([cookies, origins, others]);
}

/** The API's answers to a browser, held back until the scenario lets them go. */
interface Slow {
  waiting: Route[];
  letGo: boolean;
  answered: number;
}
const slow = new WeakMap<BrowserContext, Slow>();

export function slowOf(page: Page): Slow {
  const now = slow.get(page.context());
  if (!now) throw new Error("the scenario never made the API slow");
  return now;
}

/** Holds back what the pages of `where` ask the API, not where a person goes to sign in. */
async function holdBack(where: BrowserContext | Page): Promise<Slow> {
  const now: Slow = { waiting: [], letGo: false, answered: 0 };
  await where.route(/\/v1\//, async (route) => {
    if (now.letGo || route.request().resourceType() !== "fetch") return route.fallback();
    now.waiting.push(route);
  });
  return now;
}

async function letGo(now: Slow): Promise<void> {
  now.letGo = true;
  // Those of a page that is gone wait for nothing.
  await Promise.all(now.waiting.splice(0).map((route) => route.fallback().catch(() => undefined)));
}

/** Once the page asks who is signed in: it has drawn all it draws before an answer. */
export const asksWho = async (page: Page): Promise<Route> => {
  const mine = () =>
    slowOf(page).waiting.find(
      (route) => route.request().frame().page() === page && route.request().url().endsWith("/v1/me"),
    );
  await expect.poll(() => mine() !== undefined, { message: "the page asks who is signed in" }).toBe(true);
  return mine()!;
};

/** The pages of `project`, and what each has the browser keep. */
const seenOn = (project: string): readonly (readonly [path: string, ...reads: string[]])[] => {
  const name = JSON.stringify({ name: project });
  return [
    [SERVERS_HREF, "auth.whoami {}", "servers.list {}"],
    [projectHref(project), `projects.get ${name}`, `deployments.list ${name}`],
    ["/", "projects.list {}"],
  ];
};

export async function visit(page: Page, path: string): Promise<void> {
  await page.goto(path);
  await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
  await ready(page);
}

When("I have seen the servers, the project {string} and the projects", async ({ page }, project: string) => {
  for (const [path, ...reads] of seenOn(project)) {
    await visit(page, path);
    // Kept a moment after it is drawn: a page left sooner than that keeps less.
    const keys = async () => Object.keys((await kept(page))?.answers ?? {});
    await expect.poll(keys).toEqual(expect.arrayContaining(reads));
  }
});

When("I have seen the servers, the project {string} and the projects again", async ({ page }, project: string) => {
  for (const [path] of seenOn(project)) await visit(page, path);
});

Then("what the browser keeps is under the team that the API named", async ({ page }) => {
  const answer = page.waitForResponse((response) => response.url().endsWith("/v1/projects"));
  await page.reload();
  const team = await (await answer).headerValue("x-weft-team");
  expect(team).toBeTruthy();
  expect((await kept(page))?.team).toBe(team);
});

When("the API is slow to answer", async ({ context }) => {
  slow.set(context, await holdBack(context));
});

When("the API is slow to answer, and the team gets a project {string}", async ({ context, request }, name: string) => {
  slow.set(context, await holdBack(context));
  await asOperator(request, "POST", "/v1/projects", { name, repo: `acme/${name}` });
});

When("the API answers", async ({ page }) => {
  await letGo(slowOf(page));
});

const LISTS: Readonly<Record<string, string>> = { projects: "/", servers: SERVERS_HREF };

async function shows(page: Page, words: string): Promise<void> {
  await asksWho(page);
  await expect(page.getByRole("main").getByText(words, { exact: true }).first()).toBeVisible();
  expect(slowOf(page).letGo, "the API has answered").toBe(false);
}

async function reloadedAndBeside(page: Page, path: string, words: string): Promise<void> {
  await page.goto(path);
  await page.reload();
  await shows(page, words);
  const beside = await page.context().newPage();
  await beside.goto(path);
  await shows(beside, words);
  await beside.close();
}

Then(
  /^the (projects|servers) show "([^"]+)" after a reload and in a new tab, before the API has answered$/,
  async ({ page }, list: string, words: string) => {
    await reloadedAndBeside(page, LISTS[list]!, words);
  },
);

Then(
  "the page of {string} shows {string} after a reload and in a new tab, before the API has answered",
  async ({ page }, name: string, words: string) => {
    await reloadedAndBeside(page, projectHref(name), words);
  },
);

Then("the projects show {string} after a reload, before the API has answered", async ({ page }, words: string) => {
  await page.reload();
  await shows(page, words);
});

When("I open the projects again", async ({ page }) => {
  await page.goto("/");
});

Then("I am asked to sign in", async ({ page }) => {
  await expect(page.getByRole("link", { name: "Continue with GitHub" })).toBeVisible();
});

Then("nothing of the team is left in the browser's storage", async ({ page }) => {
  // What removes it is loaded once the page is drawn. The word that the sign-in is on another team may stay (rule 10).
  await expect.poll(async () => (await kept(page))?.answers["projects.list {}"]).toBeUndefined();
  const left = await everythingStored(page);
  for (const word of ["shop", "srv_seen"]) expect(left).not.toContain(word);
});

/** The lock of kept-write.ts. Exported there, the build no longer writes its name where it is asked for, by which "the
 * code that keeps the answers cannot be loaded" finds that code. */
const LOCK = "weft_kept";

/** Keeps `text` from `tab` as the dashboard does, alone under its lock, and waits until `other` sees it: a tab may see
 * what another wrote a moment later. */
async function keepFrom(tab: Page, text: string, other: Page): Promise<void> {
  await tab.evaluate(([lock, entry, kept]) => navigator.locks.request(lock, () => localStorage.setItem(entry, kept)), [
    LOCK,
    ENTRY,
    text,
  ] as const);
  await expect.poll(() => keptText(other), { message: "the other tab sees what was kept" }).toBe(text);
}

When("a second tab waits for its answers as I sign out, and keeps one just after that", async ({ page, context }) => {
  const second = await context.newPage();
  const answers = await holdBack(second);
  await second.goto("/");
  await expect.poll(() => answers.waiting.length).toBeGreaterThan(0);
  const before = (await keptText(second)) ?? "";
  expect(before).toContain("shop");
  await page.getByRole("button", { name: "Sign out" }).click();
  await expect(page.getByRole("link", { name: "Continue with GitHub" })).toBeVisible();
  await expect.poll(() => keptText(page)).toBeNull();
  // The second tab removes what is kept as it learns of the sign-out, a moment after it says so. It is given something
  // to remove, so that this can be waited for: a write before that would be removed at once (#1107).
  await keepFrom(second, before, page);
  await letGo(answers);
  await expect(second.getByRole("link", { name: "Continue with GitHub" })).toBeVisible();
  await expect.poll(() => keptText(second)).toBeNull();
  await expect.poll(() => keptText(page)).toBeNull();
  // Its answer came too late to be kept. One that looked at the mark just before the sign-out writes just after it.
  await keepFrom(second, before, page);
});

/** The words of every frame a page of this browser drew since, as its body held them. */
const DRAWN = "__weftDrawn";

When("{string} signs in on the same browser", async ({ page, context }, login: string) => {
  await context.addInitScript((drawn) => {
    const said: string[] = [];
    Object.assign(window, { [drawn]: said });
    new MutationObserver(() => said.push(document.body?.innerText ?? "")).observe(document, {
      childList: true,
      subtree: true,
      characterData: true,
    });
  }, DRAWN);
  // The first one's session is gone and nobody signed out, so no page has removed what was kept.
  await context.clearCookies({ name: "weft_session" });
  expect(await keptText(page)).toContain("octocat");
  await page.goto(signInUrl("/"));
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
  await asksWho(page);
});

Then("nothing drawn since names {string}", async ({ page }, words: string) => {
  await expect(page.getByText("Loading…")).toBeVisible();
  const said = await page.evaluate((drawn) => (window as unknown as Record<string, string[]>)[drawn]!, DRAWN);
  expect(said.length, "what was drawn was looked at").toBeGreaterThan(0);
  expect(said.join("\n")).not.toContain(words);
});

When(/^the first answer to come says that I am on (another team|no team)$/, async ({ page }, team: string) => {
  const none = { status: 403, json: { code: "forbidden", message: "you are on no team" } };
  const other = {
    json: { login: "octocat", operator: false, team: "the-other-team" },
    headers: { "x-weft-team": "the-other-team" },
  };
  const says = team === "no team" ? none : other;
  const first = await asksWho(page);
  // Asked again it says the same, and nothing else has answered yet.
  await page.route("**/v1/me", (route) => route.fulfill(says));
  await first.fulfill(says);
});

Then("the project {string} goes at once", async ({ page }, name: string) => {
  await expect(page.getByText(name, { exact: true })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
  expect(slowOf(page).letGo, "another answer has come").toBe(false);
});

When("my session ends elsewhere", async ({ context }) => {
  // The mark stays: only the control plane's answer clears it.
  await context.clearCookies({ name: "weft_session" });
});

When("the browser has no mark of its sign-in", async ({ context }) => {
  await context.clearCookies({ name: "weft_mark" });
});

let refused = 0;
/** Called with a chunk that has come, once the scenario has nothing left to do: it goes on when the browser is closed. */
let atTheEnd: (() => Promise<void>) | undefined;

Given("the code that keeps the answers cannot be loaded", async ({ context }) => {
  refused = 0;
  atTheEnd = undefined;
  await context.route("**/_next/static/chunks/*.js", async (route) => {
    const response = await route.fetch();
    await atTheEnd?.();
    // It alone takes the lock.
    if (!/\.request\("weft_kept"/.test(await response.text())) return route.fulfill({ response });
    refused += 1;
    await route.abort();
  });
});

Then("the page says nothing went wrong", async ({ page }) => {
  expect(refused, "the page asked for that code").toBeGreaterThan(0);
  await expect(page.getByRole("alert").filter({ hasText: /\S/ })).toHaveCount(0);
});

// The last step: the chunk's handler is still at work when the scenario ends (routes-end.ts).
Then("nobody is told of code that is still on its way as I leave", async ({ page, context }) => {
  const closed = new Promise<void>((resolve) => context.once("close", () => resolve()));
  const cameLate = new Promise<void>((resolve) => {
    atTheEnd = () => {
      resolve();
      return closed;
    };
  });
  await page.evaluate(() => {
    const { src } = document.querySelector<HTMLScriptElement>('script[src*="/_next/static/chunks/"]')!;
    void fetch(src, { cache: "no-store" }).catch(() => undefined);
  });
  await cameLate;
});

/** What the scenario's team has that no browser may keep, by what it is. */
let secrets: Readonly<Record<string, string>> = {};

Given(
  "the team has a project {string} with a variable, a token, a bucket and a server that is not installed yet",
  async ({ request }, name: string) => {
    const made = () => randomBytes(16).toString("hex");
    const [variable, bucket] = [made(), made()];
    await asOperator(request, "POST", "/v1/projects", { name, repo: `acme/${name}` });
    const env = { value: variable, environments: "production,preview", no_redeploy: true };
    await asOperator(request, "PUT", `/v1/projects/${name}/env/API_KEY`, env);
    const { token } = (await asOperator(request, "POST", "/v1/tokens", { name: "ci", project: name })) as {
      token: string;
    };
    const key = { access_key_id: "AKIAWEFT", secret_access_key: bucket };
    await asOperator(request, "PUT", "/v1/storage", {
      endpoint: S3,
      region: "eu-central-1",
      bucket: "acme-weft",
      ...key,
    });
    await connect(request, "203.0.113.9");
    const servers = (await asOperator(request, "GET", "/v1/servers")) as { id: string; add_key?: string }[];
    const added = servers.find(({ id }) => id === thatServer().id)?.add_key;
    const publicKey = /ssh-ed25519 ([\w+/=]+)/.exec(added ?? "")?.[1];
    expect(publicKey, "the server's key, as its command adds it").toBeTruthy();
    secrets = {
      "the variable's value": variable,
      "the token": token,
      "the bucket's key": bucket,
      "the id of the bucket's key": key.access_key_id,
      "the server's key": publicKey!,
    };
  },
);

/** What the browser keeps, among others, of the pages a scenario names: the answers a secret could be in. */
const LOOKED_THROUGH: Readonly<Record<string, readonly string[]>> = {
  "every page": ["servers.list", "storage.show"],
  'every tab of "shop"': ["env.list", "projects.get"],
  "every tab of my team": ["storage.show"],
};

let visited = "";
let found: string[] = [];

When(/^I visit (every .+)$/, async ({ page }, pages: string) => {
  visited = pages;
  found = [];
  for (const { name, href } of pagesNamed(pages)) {
    await visit(page, href);
    // Whatever waits to be written is, once this has had its turn with the lock.
    await page.evaluate((lock) => navigator.locks.request(lock, () => undefined), ENTRY);
    const stored = await everythingStored(page);
    for (const [what, secret] of Object.entries(secrets)) if (stored.includes(secret)) found.push(`${name}: ${what}`);
  }
});

Then("none of them left a secret in the browser's storage", async ({ page }) => {
  const answers = Object.keys((await kept(page))?.answers ?? {}).map((key) => key.split(" ")[0]);
  expect(answers, "what was looked through").toEqual(expect.arrayContaining([...LOOKED_THROUGH[visited]!]));
  expect(Object.keys(secrets)).toHaveLength(5);
  expect(found).toEqual([]);
});

const bucket = (page: Page) => page.getByRole("group", { name: "The team's bucket" });

Then(
  "the servers, reloaded, show that server without its key and its install, and the bucket without its key's id",
  async ({ page }) => {
    await page.goto(SERVERS_HREF);
    await page.reload();
    await asksWho(page);
    const server = row(page, thatServer().id);
    await expect(server).toContainText("not installed");
    await expect(server).not.toContainText("Weft holds an SSH key");
    await expect(server.getByRole("button", { name: /key/i })).toHaveCount(0);
    await expect(server.getByRole("button", { name: /install/i })).toHaveCount(0);
    await expect(bucket(page)).toContainText("acme-weft");
    await expect(bucket(page)).not.toContainText("Access key");
  },
);

Then("the servers show how to install that server, and the id of the bucket's key", async ({ page }) => {
  await expect(
    row(page, thatServer().id)
      .getByRole("button", { name: /install/i })
      .first(),
  ).toBeVisible();
  await expect(bucket(page)).toContainText("AKIAWEFT");
});
