// Steps for specs/features/dashboard/team.feature: the Team page's members, tokens and activity, each change read
// back from the API. A token the scenario made (with the command the page wrote, or as the operator) waits here for the
// steps after it: scenarios run one at a time (workers: 1).

import { randomBytes } from "node:crypto";

import { expect, type APIRequestContext, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { staysShutUntilTyped, startConfirming, typeAndConfirm } from "./confirm.ts";
import { advanced, asOperator, reveal, test, URL } from "./fixtures.ts";
import { challengeOf, type Program } from "./program.ts";

const { Given, When, Then } = createBdd(test);

interface Token {
  readonly id: string;
  readonly name?: string;
  readonly project?: string;
}

let made: { id: string; token: string } | undefined;

const tokenForm = (page: Page) => page.getByRole("form", { name: "Make a token for an agent" });

/** The CLI's own token for octocat, signed in at `page`: `weft login`, confirmed at GitHub in another tab (decision 0013). */
async function signedInToTheCli(page: Page, program: Program, request: APIRequestContext): Promise<string> {
  const verifier = randomBytes(32).toString("hex");
  const state = randomBytes(16).toString("hex");
  const tab = await page.context().newPage();
  await tab.goto(`${URL}/v1/auth/cli?port=${program.port}&state=${state}&challenge=${challengeOf(verifier)}`);
  await tab.getByRole("button", { name: "Sign the CLI in" }).click();
  await tab.getByLabel("GitHub login").fill("octocat");
  await tab.getByRole("button", { name: "Sign in" }).click();
  await expect.poll(() => program.heard.length, { message: "requests the CLI heard" }).toBe(1);
  await tab.close();
  const code = program.heard[0]?.get("code");
  // From outside the browser, as the CLI asks: with none of its cookies.
  const exchanged = await request.post(`${URL}/v1/auth/cli/token`, { data: { code, verifier } });
  expect(exchanged.status(), "the exchange").toBe(200);
  return ((await exchanged.json()) as { token: string }).token;
}

/** What `weft tokens create` sends for the flags of `command`, each by its operation's own input. */
function inputsOf(command: string): Record<string, string> {
  const [weft, tokens, create, ...flags] = command.split(" ");
  expect([weft, tokens, create]).toEqual(["weft", "tokens", "create"]);
  const inputs: Record<string, string> = {};
  for (let at = 0; at < flags.length; at += 2) inputs[(flags[at] ?? "").replace(/^--/, "")] = flags[at + 1] ?? "";
  return inputs;
}

function thatToken(): { id: string; token: string } {
  if (!made) throw new Error("no token was made in this scenario");
  return made;
}

async function signIn(page: import("@playwright/test").Page, login: string): Promise<void> {
  await page.getByRole("link", { name: "Continue with GitHub" }).click();
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
}

async function openTab(page: import("@playwright/test").Page, tab: string): Promise<void> {
  const label = tab.charAt(0).toUpperCase() + tab.slice(1);
  await expect(page.getByRole("link", { name: label, exact: true })).toHaveAttribute("aria-current", "page");
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
}

const members = async (request: APIRequestContext) =>
  ((await asOperator(request, "GET", "/v1/members")) as { members: { login: string }[] }).members.map((m) => m.login);

const tokenNamed = async (request: APIRequestContext, name: string) =>
  ((await asOperator(request, "GET", "/v1/tokens")) as Token[]).find((t) => t.name === name);

/** What the API takes `token` to be: the agent's name, or the status it refused with. */
async function whoIs(request: APIRequestContext, token: string): Promise<string | number> {
  const response = await request.get(`${URL}/v1/me`, { headers: { authorization: `Bearer ${token}` } });
  if (!response.ok()) return response.status();
  return ((await response.json()) as { agent?: { name?: string } }).agent?.name ?? "";
}

Given("{string} is a member of the team", async ({ request }, login: string) => {
  await asOperator(request, "POST", "/v1/members", { login });
});

Given("the team has a token {string} for the project {string}", async ({ request }, name: string, project: string) => {
  await asOperator(request, "POST", "/v1/projects", { name: project, repo: `acme/${project}` }, [409]);
  made = (await asOperator(request, "POST", "/v1/tokens", { name, project })) as { id: string; token: string };
});

Given("the token {string} tries to roll its project back", async ({ request }, name: string) => {
  // An agent's token reaches its project's previews alone: production's rollback is refused (decision 0040).
  const project = (await tokenNamed(request, name))?.project ?? "";
  const response = await request.post(`${URL}/v1/projects/${project}/rollback`, {
    headers: { authorization: `Bearer ${thatToken().token}` },
  });
  expect(response.status()).toBe(403);
});

When("I open the team's {word} signed in as {string}", async ({ page }, tab: string, login: string) => {
  await page.goto(`/team/?tab=${tab}`);
  await signIn(page, login);
  await openTab(page, tab);
});

// Only the first list asked for ever comes, and only after the page has had time to ask twice more. A page that lets go
// of a read for the next one shows nothing, for good. The page's clock is the test's, so nothing waits those seconds.
let lists: { asked: number; letTheFirstCome: () => void } | undefined;
const LONGER_THAN_IT_WAITS_MS = 11_000;

Given("the tokens list takes longer to come than the page waits before it reads it again", async ({ page }) => {
  let letTheFirstCome = () => {};
  const first = new Promise<void>((resolve) => (letTheFirstCome = resolve));
  const held = { asked: 0, letTheFirstCome };
  lists = held;
  await page.clock.install();
  await page.route("**/v1/tokens", async (route) => {
    // The page asks before anyone has signed in too, and is refused at once.
    if (!route.request().headers()["cookie"]) return route.continue();
    held.asked += 1;
    if (held.asked > 1) return;
    await first;
    await route.continue();
  });
});

When(
  "I open the team's tokens signed in as {string}, and the first list asked for comes",
  async ({ page }, login: string) => {
    await page.goto("/team/?tab=tokens");
    await signIn(page, login);
    await expect(page.getByText("Loading tokens…")).toBeVisible();
    await expect.poll(() => lists?.asked).toBe(1);
    await page.clock.runFor(LONGER_THAN_IT_WAITS_MS);
    lists?.letTheFirstCome();
  },
);

Then("the page asks for the tokens list again", async ({ page }) => {
  const before = lists?.asked ?? 0;
  await page.clock.runFor(LONGER_THAN_IT_WAITS_MS);
  await expect.poll(() => lists?.asked).toBeGreaterThan(before);
});

When("I open the team's {word}", async ({ page }, tab: string) => {
  await page.getByRole("link", { name: tab.charAt(0).toUpperCase() + tab.slice(1), exact: true }).click();
  await openTab(page, tab);
});

When("I add {string} to the team", async ({ page }, login: string) => {
  await reveal(page, "Add a member");
  const form = page.getByRole("form", { name: "Add a member" });
  await form.getByRole("textbox", { name: "GitHub login" }).fill(login);
  await form.getByRole("button", { name: "Add" }).click();
  await expect(form.getByRole("status").or(form.getByRole("alert"))).toBeVisible();
});

When("I ask for a token {string} for {string}", async ({ page }, name: string, project: string) => {
  await reveal(page, "New token");
  await tokenForm(page).getByRole("textbox", { name: "Name" }).fill(name);
  await tokenForm(page).getByRole("combobox", { name: "Project" }).selectOption(project);
});

When("I name the token {string}", async ({ page }, name: string) => {
  await reveal(page, "New token");
  await tokenForm(page).getByRole("textbox", { name: "Name" }).fill(name);
});

When("I ask for it to last {int} days", async ({ page }, days: number) => {
  await advanced(tokenForm(page));
  await tokenForm(page).getByRole("textbox", { name: "Days" }).fill(String(days));
});

When("I try to close {string}", async ({ page }, words: string) => {
  await tokenForm(page).locator("summary", { hasText: words }).click();
});

When("I ask for production too", async ({ page }) => {
  await tokenForm(page).getByRole("checkbox", { name: "Production too" }).click();
});

When("I run the command the page wrote with a token of my own", async ({ page, program, request }) => {
  const command = (await tokenForm(page).locator("pre").innerText()).trim();
  const answer = await request.post(`${URL}/v1/tokens`, {
    headers: { authorization: `Bearer ${await signedInToTheCli(page, program, request)}` },
    data: inputsOf(command),
  });
  expect(answer.status(), await answer.text()).toBe(201);
  made = (await answer.json()) as { id: string; token: string };
});

When("I start revoking the token {string}", async ({ page }, _name: string) => {
  await startConfirming(page, "Revoke", thatToken().id);
});

When("I type its id and revoke it", async ({ page }) => {
  await typeAndConfirm(page, "Revoke", thatToken().id);
});

Then("revoking stays shut until its id is typed", async ({ page }) => {
  await staysShutUntilTyped(page, "Revoke", thatToken().id);
});

Then("the members list has {string}", async ({ page }, login: string) => {
  await expect(
    page.getByRole("list", { name: "Members" }).getByRole("listitem").filter({ hasText: login }),
  ).toBeVisible();
});

Then("the API lists {string} as a member", async ({ request }, login: string) => {
  expect(await members(request)).toContain(login);
});

Then("the API does not list {string} as a member", async ({ request }, login: string) => {
  expect(await members(request)).not.toContain(login);
});

Then("the token it made is taken by the API as {string}", async ({ request }, name: string) => {
  expect(await whoIs(request, thatToken().token)).toBe(name);
});

Then("the tokens list has {string} reaching {string}", async ({ page }, name: string, reach: string) => {
  const row = page.getByRole("list", { name: "Tokens" }).getByRole("listitem").filter({ hasText: name });
  await expect(row).toContainText(reach);
});

// The CLI makes the token, so nothing on the page is told of it: the list reads itself again every few seconds.
Then("the open page lists {string} reaching {string}", async ({ page }, name: string, reach: string) => {
  const row = page.getByRole("list", { name: "Tokens" }).getByRole("listitem").filter({ hasText: name });
  await expect(row).toContainText(reach, { timeout: 10_000 });
});

Then("I do not see the token's days", async ({ page }) => {
  await expect(tokenForm(page).locator("input[name=days]")).toBeHidden();
});

Then("the page does not show the token it made", async ({ page }) => {
  await expect(page.getByText(thatToken().token)).toHaveCount(0);
});

Then("the token's project is picked from a list that has {string}", async ({ page }, project: string) => {
  await reveal(page, "New token");
  const list = tokenForm(page).getByRole("combobox", { name: "Project" });
  await expect(list.getByRole("option", { name: project, exact: true })).toHaveCount(1);
});

Then("the list has no project the team does not have", async ({ page, request }) => {
  const list = tokenForm(page).getByRole("combobox", { name: "Project" });
  const offered = await list.locator("option:not([disabled])").allInnerTexts();
  const ours = ((await asOperator(request, "GET", "/v1/projects")) as { name: string }[]).map((p) => p.name);
  expect(offered.length).toBeGreaterThan(0);
  expect(offered.filter((name) => !ours.includes(name))).toEqual([]);
});

Then("the page writes the command {string}", async ({ page }, command: string) => {
  await expect(tokenForm(page).locator("pre")).toHaveText(command);
  await expect(tokenForm(page).getByRole("button", { name: /^Copy the command/ })).toBeVisible();
});

Then("the page writes no command", async ({ page }) => {
  await expect(tokenForm(page).locator("pre")).toHaveCount(0);
});

Then("the page has no button that makes a token", async ({ page }) => {
  await expect(tokenForm(page).getByRole("button", { name: /^make/i })).toHaveCount(0);
});

Then("the API refuses the token {string}", async ({ request }, name: string) => {
  expect(await whoIs(request, thatToken().token)).toBe(401);
  expect(await tokenNamed(request, name)).toBeUndefined();
});

/**
 * The newest entry a person or their token made. The scenarios share a team, and Weft logs its own changes as they
 * happen (a server another scenario made, quiet for a minute, goes offline): the newest a person made is the one meant.
 */
function newestByAPerson(page: import("@playwright/test").Page) {
  const byWeft = page.locator("span.font-medium", { hasText: /^weft$/ });
  return page.getByRole("list", { name: "Activity" }).getByRole("listitem").filter({ hasNot: byWeft }).first();
}

Then("the newest change in the activity log reads {string}", async ({ page }, sentence: string) => {
  await expect(newestByAPerson(page)).toContainText(sentence);
});

Then("it is marked refused, saying {string}", async ({ page }, why: string) => {
  const newest = newestByAPerson(page);
  await expect(newest.getByText("refused", { exact: true })).toBeVisible();
  await expect(newest).toContainText(why);
});
