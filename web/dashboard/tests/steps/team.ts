// Steps for specs/features/dashboard/team.feature: the Team page's members, tokens and activity, each change read
// back from the API. A token the scenario made (on the page or as the operator) waits here for the steps after it:
// scenarios run one at a time (workers: 1).

import { expect, type APIRequestContext } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { staysShutUntilTyped, startConfirming, typeAndConfirm } from "./confirm.ts";
import { advanced, asOperator, reveal, test, URL } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

interface Token {
  readonly id: string;
  readonly name?: string;
  readonly project?: string;
}

let made: { id: string; token: string } | undefined;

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

When(
  "I make a token {string} for {string} that lasts {int} days",
  async ({ page }, name: string, project: string, days: number) => {
    await reveal(page, "New token");
    const form = page.getByRole("form", { name: "Make a token for an agent" });
    await form.getByRole("textbox", { name: "Name" }).fill(name);
    await form.getByRole("combobox", { name: "Project" }).selectOption(project);
    await advanced(form);
    await form.getByRole("textbox", { name: "Days" }).fill(String(days));
    await form.getByRole("button", { name: "Make a token" }).click();
    await expect(form.locator("pre").or(form.getByRole("alert"))).toBeVisible();
    const shown = form.locator("pre");
    if ((await shown.count()) > 0) made = { id: "", token: (await shown.innerText()).trim() };
  },
);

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

Then("the token the page showed is taken by the API as {string}", async ({ request }, name: string) => {
  expect(await whoIs(request, thatToken().token)).toBe(name);
});

Then("the tokens list has {string} reaching {string}", async ({ page }, name: string, reach: string) => {
  const row = page.getByRole("list", { name: "Tokens" }).getByRole("listitem").filter({ hasText: name });
  await expect(row).toContainText(reach);
});

Then("the page does not show the token it made", async ({ page }) => {
  await expect(page.getByText(thatToken().token)).toHaveCount(0);
});

Then("the token's project is picked from a list that has {string}", async ({ page }, project: string) => {
  await reveal(page, "New token");
  const list = page.getByRole("form", { name: "Make a token for an agent" }).getByRole("combobox", { name: "Project" });
  await expect(list.getByRole("option", { name: project, exact: true })).toHaveCount(1);
});

Then("the list has no project the team does not have", async ({ page, request }) => {
  const list = page.getByRole("form", { name: "Make a token for an agent" }).getByRole("combobox", { name: "Project" });
  const offered = await list.locator("option:not([disabled])").allInnerTexts();
  const ours = ((await asOperator(request, "GET", "/v1/projects")) as { name: string }[]).map((p) => p.name);
  expect(offered.length).toBeGreaterThan(0);
  expect(offered.filter((name) => !ours.includes(name))).toEqual([]);
});

Then("the page shows no token", async ({ page }) => {
  await expect(page.getByRole("form", { name: "Make a token for an agent" }).locator("pre")).toHaveCount(0);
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
