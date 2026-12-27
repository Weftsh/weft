// Steps for specs/features/dashboard/deployments.feature: a project's page, deploying, promoting and rolling back,
// and reading a build's output. "A server" is the steps playing an agent through the agent API (`buildEverything`):
// a build prints as an agent sends its lines (`POST /v1/agent/logs`, the process `build`).

import { assertNoHorizontalOverflow, watchPage, type PageHealth } from "@weft/guardrails";
import type { Deployment, Project } from "@weft/sdk";
import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asAgent, asOperator, buildEverything, claim, type Claimed, report, reveal, SERVER, test } from "./fixtures.ts";
import { detailsOf, rows } from "./deployment-details.ts";
import { getRunningBuild, setRunningBuild } from "./live-run-timeline-job.ts";

const { Given, When, Then } = createBdd(test);

const newest = (page: Page) => rows(page).first();
const beforeNewest = (page: Page) => rows(page).nth(1);
const production = (row: ReturnType<typeof newest>) => row.getByText("Production", { exact: true });

const commitWatch: { health: PageHealth | undefined } = { health: undefined };

interface DeploymentView {
  readonly production: boolean;
  readonly rolled_back?: boolean;
}

const deployments = async (request: Parameters<typeof asOperator>[0], name: string) =>
  (await asOperator(request, "GET", `/v1/projects/${name}/deployments`)) as DeploymentView[];

Given("{string} has two ready deployments of {string}", async ({ request }, name: string, branch: string) => {
  for (let i = 0; i < 2; i += 1) {
    await asOperator(request, "POST", `/v1/projects/${name}/deployments`, { branch });
    await buildEverything(request);
  }
});

Given("{string} has a ready deployment of {string}", async ({ request }, name: string, branch: string) => {
  await asOperator(request, "POST", `/v1/projects/${name}/deployments`, { branch });
  await buildEverything(request);
});

When("the preview of {string} in {string} is removed", async ({ request }, branch: string, name: string) => {
  await asOperator(request, "POST", `/v1/projects/${name}/previews/remove`, { branch });
});

When("I load the page again", async ({ page }) => {
  await page.reload();
});

Given(
  "the newest deployment of {string}, of the branch {string}, failed",
  async ({ request }, name: string, branch: string) => {
    // Whatever else was waiting first, so the build it claims next is this one.
    await buildEverything(request);
    await asOperator(request, "POST", `/v1/projects/${name}/deployments`, { branch });
    const job = await claim(request);
    if (!job) throw new Error("no build was waiting");
    await report(request, job, { succeeded: false, detail: "the build exited with 1" });
  },
);

async function printBuild(request: Parameters<typeof asOperator>[0], job: Claimed, texts: readonly string[]) {
  const { project, revision } = job.work;
  const lines = texts.map((text) => ({ project, revision, process: "build", at: Date.now(), text }));
  await asAgent(request, "/v1/agent/logs", { server: SERVER, lines });
}

const buildOutput = (page: Page) => newest(page).getByRole("log");

// A server that has said hello to the control plane, and built whatever was waiting, as a connected one does.
Given("a server is connected", async ({ request }) => {
  await buildEverything(request);
});

Given(
  "a server is building a deployment of {string} that has printed {string} then {string}",
  async ({ request }, name: string, first: string, second: string) => {
    // Whatever else was waiting first, so the build it claims next is this one.
    await buildEverything(request);
    await asOperator(request, "POST", `/v1/projects/${name}/deployments`, { branch: "main" });
    const running = await claim(request);
    if (!running) throw new Error("no build was waiting");
    setRunningBuild(running);
    await printBuild(request, running, [first, second]);
  },
);

When("the build prints {string} and fails", async ({ request }, text: string) => {
  const running = getRunningBuild();
  if (!running) throw new Error("no build is running");
  await printBuild(request, running, [text]);
  await report(request, running, { succeeded: false, detail: text });
});

// A claim already held by "a server is building…": finish it so production gets an address (buildEverything finds none waiting).
When("the running build succeeds", async ({ request }) => {
  const running = getRunningBuild();
  if (!running) throw new Error("no build is running");
  await report(request, running, { succeeded: true, commit: "a".repeat(40) });
});

// The row's own line, the one that leads to the servers: the row's timeline says the same words, and is drawn a moment
// after the row, so the step waits for it and never passes only because it looked first.
Then("the newest deployment waits, for its server {string}", async ({ page }, words: string) => {
  await expect(newest(page).locator('[data-live-run-timeline="deploy"]')).toBeVisible();
  const servers = page.getByRole("link", { name: "See servers", exact: true });
  await expect(newest(page).getByRole("paragraph").filter({ has: servers }).filter({ hasText: words })).toBeVisible();
});

When("I open the newest deployment's build output", async ({ page }) => {
  // First deploy opens its line by itself; only click when it is still closed.
  const details = detailsOf(newest(page));
  if ((await details.getAttribute("open")) === null) await details.locator("summary").click();
  await expect(newest(page).locator('[aria-busy="true"]')).toHaveCount(0);
});

Then("its build output shows {string} then {string}", async ({ page }, first: string, second: string) => {
  await expect(buildOutput(page).getByRole("listitem").filter({ hasText: second })).toBeVisible();
  const texts = await buildOutput(page).getByRole("listitem").allInnerTexts();
  const at = (text: string) => texts.findIndex((t) => t.includes(text));
  expect(at(first)).toBeGreaterThanOrEqual(0);
  expect(at(second)).toBeGreaterThan(at(first));
});

When("I open the project {string}", async ({ page }, name: string) => {
  await page.getByRole("list", { name: "Projects" }).getByRole("link", { name, exact: true }).click();
});

When("I deploy the branch {string}", async ({ page }, branch: string) => {
  await reveal(page, "Deploy a branch");
  await page.getByLabel("Branch").fill(branch);
  await page.getByRole("button", { name: "Deploy", exact: true }).click();
  // As a person, it waits for the page's answer: the form closes once the API has the deploy, or says why it does
  // not. A click returns before its request is sent, so a step after it that plays a server found nothing waiting.
  const taken = page.getByRole("button", { name: "Deploy a branch", exact: true, expanded: false });
  await expect(
    taken.or(page.getByRole("form", { name: "Deploy", exact: true }).getByRole("alert")).first(),
  ).toBeVisible();
});

Given("no server of the team takes production apps", async ({ narrowServer }) => {
  await narrowServer("preview,build");
});

When("I follow the newest deployment's link to the servers", async ({ page }) => {
  await newest(page).getByRole("link", { name: "See servers", exact: true }).click();
});

Then("I am on the servers page", async ({ page }) => {
  await expect(page.getByRole("link", { name: "Servers", exact: true })).toHaveAttribute("aria-current", "page");
});

When("a server builds every waiting deployment", async ({ request }) => {
  expect(await buildEverything(request)).toBeGreaterThan(0);
});

/** The pages on which production is still to move, as the scenario has it. */
const yetToMove = new WeakSet<Page>();

/** Until `production has moved`, each list that has the newest deployment of `name` in production is put as one read
 * between the store keeping its build and production moving to it (`deployment_tests.rs` in the control plane holds what
 * the API says then). The scenario ends it, not the page's next read: a slow machine may look after that one. */
Given("{string} is read as ready before production has moved", async ({ page }, name: string) => {
  const before = (live: Deployment) => ({ ...live, production: false, going_live: true });
  yetToMove.add(page);
  await page.route(`**/v1/projects/${name}/deployments`, async (route) => {
    if (route.request().method() !== "GET") return route.fallback();
    const response = await route.fetch();
    const [newest, ...others] = response.ok() ? ((await response.json()) as Deployment[]) : [];
    if (!newest?.production || !yetToMove.has(page)) return route.fulfill({ response });
    return route.fulfill({ response, json: [before(newest), ...others] });
  });
  await page.route("**/v1/projects", async (route) => {
    if (route.request().method() !== "GET") return route.fallback();
    const response = await route.fetch();
    const all = response.ok() ? ((await response.json()) as Project[]) : [];
    const live = all.find((project) => project.name === name)?.production;
    if (!live || !yetToMove.has(page)) return route.fulfill({ response });
    const json = all.map(({ production, ...project }) =>
      project.name === name ? { ...project, newest: before(live) } : { ...project, production },
    );
    return route.fulfill({ response, json });
  });
});

When("production has moved", ({ page }) => {
  yetToMove.delete(page);
});

When("I roll back production", async ({ page }) => {
  await page.getByRole("button", { name: "Roll back" }).click();
});

When("I promote the newest deployment", async ({ page }) => {
  await newest(page).getByRole("button", { name: "Promote" }).click();
});

Then("I see the heading {string}", async ({ page }, text: string) => {
  await expect(page.getByRole("heading", { level: 1, name: text, exact: true })).toBeVisible();
});

Then("the newest deployment is of {string} and {string}", async ({ page }, branch: string, status: string) => {
  await expect(newest(page)).toContainText(branch);
  await expect(newest(page).getByText(status, { exact: false }).first()).toBeVisible();
});

Then("the newest deployment serves production", async ({ page }) => {
  await expect(production(newest(page))).toBeVisible();
  await expect(production(beforeNewest(page))).toHaveCount(0);
});

Then("the deployment before the newest serves production", async ({ page }) => {
  await expect(production(beforeNewest(page))).toBeVisible();
  await expect(production(newest(page))).toHaveCount(0);
});

Then("the API says {string} was rolled back", async ({ request }, name: string) => {
  const serving = (await deployments(request, name)).find((d) => d.production);
  expect(serving?.rolled_back).toBe(true);
});

Then("the API lists no deployments of {string}", async ({ request }, name: string) => {
  expect(await deployments(request, name)).toEqual([]);
});

Then("every control that moves production is marked for a person to confirm", async ({ page }) => {
  const moves = page.getByRole("button", { name: /^(Promote .+|Roll back)$/ });
  await expect(moves.first()).toBeVisible();
  expect(await moves.count()).toBeGreaterThanOrEqual(2);
  for (const control of await moves.all()) {
    await expect(control).toHaveAttribute("data-agent-confirm", /production/);
  }
});

Given("a server built {string}, warning {string}", async ({ request }, name: string, warning: string) => {
  await buildEverything(request);
  await asOperator(request, "POST", `/v1/projects/${name}/deployments`, { branch: "main" });
  const job = await claim(request);
  if (!job) throw new Error("no build was waiting");
  await report(request, job, { succeeded: true, warnings: [warning] });
});

When("I open the newest deployment's configuration warnings", async ({ page }) => {
  await newest(page)
    .getByText(/configuration warnings?$/)
    .click();
});

Then("its warnings list {string}", async ({ page }, warning: string) => {
  await expect(newest(page).getByRole("listitem").filter({ hasText: warning })).toBeVisible();
});

// An address on a row opens that deployment: production's on the one it serves, a branch's preview on the newest
// ready deployment of that branch, and none on an older one, whose branch's address now shows something newer.
Then("the newest deployment shows production's address", async ({ page }) => {
  await expect(newest(page).getByRole("link").filter({ hasText: "↗" })).toHaveCount(1);
  await expect(newest(page).getByRole("button", { name: /Copy URL · .+ production/ })).toBeVisible();
  await expect(newest(page).getByRole("link", { name: /Open · .+ production/ })).toBeVisible();
});

Then("the newest deployment shows the address of its preview", async ({ page }) => {
  await expect(
    newest(page)
      .getByRole("link")
      .filter({ hasText: /--.+ ↗/ }),
  ).toHaveCount(1);
});

Then("the newest deployment shows no address", async ({ page }) => {
  await expect(newest(page).getByRole("link").filter({ hasText: "↗" })).toHaveCount(0);
});

Then("the deployment before the newest shows production's address", async ({ page }) => {
  await expect(beforeNewest(page).getByRole("link", { name: /Open · .+ production/ })).toBeVisible();
});

Then("the deployment before the newest shows no address", async ({ page }) => {
  await expect(beforeNewest(page).getByRole("link").filter({ hasText: "↗" })).toHaveCount(0);
});

Given(
  "{string} has a ready deployment of {string} whose commit {string} says {string} with description {string}",
  async ({ request }, name: string, branch: string, commit: string, title: string, body: string) => {
    await asOperator(request, "POST", `/v1/projects/${name}/deployments`, { branch });
    const job = await claim(request);
    if (!job) throw new Error("no build was waiting");
    await report(request, job, {
      succeeded: true,
      commit,
      commit_message: `${title}\n\n${body}`,
    });
  },
);

Given(
  "{string} has a ready deployment of {string} whose commit {string} says only {string}",
  async ({ request }, name: string, branch: string, commit: string, title: string) => {
    await asOperator(request, "POST", `/v1/projects/${name}/deployments`, { branch });
    const job = await claim(request);
    if (!job) throw new Error("no build was waiting");
    await report(request, job, { succeeded: true, commit, commit_message: title });
  },
);

When(
  "I open the project {string} signed in as {string} watching for page errors",
  async ({ page }, name: string, login: string) => {
    // Sign in first: the signed-out shell probes /v1/me with 401 before a session exists (WEF-84).
    await page.goto("/");
    await page.getByRole("link", { name: "Continue with GitHub" }).click();
    await page.getByLabel("GitHub login").fill(login);
    await page.getByRole("button", { name: "Sign in" }).click();
    await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
    commitWatch.health = watchPage(page);
    await page.getByRole("list", { name: "Projects" }).getByRole("link", { name, exact: true }).click();
    await expect(page.getByRole("heading", { name, exact: true })).toBeVisible();
    await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
  },
);

Then("the newest deployment shows commit {string} titled {string}", async ({ page }, sha: string, title: string) => {
  await expect(newest(page).getByText(sha, { exact: true })).toBeVisible();
  await expect(newest(page).getByText(title, { exact: true })).toBeVisible();
});

Then(
  "the deployment before the newest shows commit {string} titled {string}",
  async ({ page }, sha: string, title: string) => {
    await expect(beforeNewest(page).getByText(sha, { exact: true })).toBeVisible();
    await expect(beforeNewest(page).getByText(title, { exact: true })).toBeVisible();
  },
);

Then("the newest deployment offers no commit description", async ({ page }) => {
  await expect(newest(page).getByRole("button", { name: /commit description/i })).toHaveCount(0);
});

When("I show the commit description on the deployment before the newest", async ({ page }) => {
  await beforeNewest(page).getByRole("button", { name: "Show description" }).click();
  await expect(beforeNewest(page).getByRole("button", { name: "Hide description" })).toBeVisible();
});

When("I hide the commit description on the deployment before the newest", async ({ page }) => {
  await beforeNewest(page).getByRole("button", { name: "Hide description" }).click();
  await expect(beforeNewest(page).getByRole("button", { name: "Show description" })).toBeVisible();
});

Then("that deployment shows the commit description {string}", async ({ page }, body: string) => {
  await expect(beforeNewest(page).locator("pre").filter({ hasText: body })).toBeVisible();
});

Then("that deployment hides the commit description", async ({ page }) => {
  await expect(beforeNewest(page).locator("pre")).toHaveCount(0);
});

Then("nothing scrolls sideways at 1280px or 375px", async ({ page }) => {
  await assertNoHorizontalOverflow(page, [1280, 375], 800);
});

Then("the page held no console error, threw nothing, and no request answered 4xx or 5xx", () => {
  expect(commitWatch.health, "the watching When ran").toBeDefined();
  const report = commitWatch.health!.report();
  expect(report.consoleErrors, "console.error").toEqual([]);
  expect(report.pageErrors, "pageerror").toEqual([]);
  expect(report.failedResponses, "xhr/fetch 4xx/5xx").toEqual([]);
  commitWatch.health = undefined;
});
