// Steps for specs/features/dashboard/logs.feature: reading a project's logs, and following them. Lines are
// printed as a server's agent sends them (`POST /v1/agent/logs`).

import { expect, type APIRequestContext, type Page, type Request } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asAgent, asOperator, SERVER, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

/** As often as the page reads new lines, in milliseconds (`src/logs.tsx`). */
const EVERY_MS = 2000;

async function print(request: APIRequestContext, name: string, process: string, texts: readonly string[]) {
  const project = (await asOperator(request, "GET", `/v1/projects/${name}`)) as { id: string };
  const lines = texts.map((text) => ({ project: project.id, revision: "dpl_test", process, at: Date.now(), text }));
  await asAgent(request, "/v1/agent/logs", { server: SERVER, lines });
}

const line = (page: Page, text: string) => page.getByRole("log").getByRole("listitem").filter({ hasText: text });

Given(
  "the team has a project {string} whose {string} process printed {string} then {string}",
  async ({ request }, name: string, process: string, first: string, second: string) => {
    await asOperator(request, "POST", "/v1/projects", { name, repo: "acme/logs" }, [409]);
    await print(request, name, process, [first, second]);
  },
);

Given("the first read of the logs never ends", async ({ page }) => {
  let stalled = false;
  await page.route(/\/logs\?lines=\d+$/, (route) => {
    // The page asks before anyone has signed in too, and is refused at once.
    if (stalled || !route.request().headers()["cookie"]) return route.fallback();
    stalled = true;
  });
});

When("its {string} process prints {string}", async ({ page, request }, process: string, text: string) => {
  const name = new URL(page.url()).searchParams.get("name") ?? "";
  await print(request, name, process, [text]);
});

When("I ask for the whole log", async ({ page }) => {
  await page.getByRole("button", { name: "Whole log" }).click();
});

Then(
  "a link opens the whole log of {string} from its production address, in a tab of its own",
  async ({ page }, name: string) => {
    const link = page.getByRole("link", { name: "Open the whole log" });
    const grant = String.raw`[0-9a-f]+\.[0-9a-f]+`;
    // Production's free host is `<project>-<scope>.…` (decision 0195); the grant still signs that host.
    await expect(link).toHaveAttribute(
      "href",
      new RegExp(String.raw`^https://${name}(-[a-z0-9]+)?\.[^/]+/\.weft/logs\?grant=${grant}$`),
    );
    await expect(link).toHaveAttribute("target", "_blank");
    await expect(link).toHaveAttribute("rel", "noreferrer");
  },
);

// This and the two after it need "the page's timers run as the scenario says": a timer that began before the clock was
// installed would not follow it.
When("I pause the logs", async ({ page }) => {
  // The first read is in: one still on its way would bring what is printed after this too.
  await expect(page.getByRole("log")).toBeVisible();
  await page.getByRole("button", { name: "Pause" }).click();
  await expect(page.getByText("Paused: new lines wait until you resume")).toBeVisible();
});

When("I resume the logs", async ({ page }) => {
  await page.getByRole("button", { name: "Resume" }).click();
  await page.clock.runFor(EVERY_MS + 100);
});

Then("the logs do not show {string} however long the page waits", async ({ page }, text: string) => {
  const asked: Request[] = [];
  page.on("request", (request) => asked.push(request));
  // Whatever a wait has the page ask for is answered before the next, so a line that came would be drawn by the last.
  for (let waits = 0; waits < 10; waits += 1) {
    await page.clock.runFor(EVERY_MS);
    for (const request of asked.splice(0)) await (await request.response())?.finished();
  }
  await expect(line(page, text)).toHaveCount(0);
});

Then("I see the log line {string} from {string}", async ({ page }, text: string, process: string) => {
  await expect(line(page, text)).toBeVisible();
  await expect(line(page, text)).toContainText(process);
});

Then(
  "I see the log lines {string} then {string}, from {string}",
  async ({ page }, first: string, second: string, process: string) => {
    const texts = await page.getByRole("log").getByRole("listitem").allInnerTexts();
    const at = (text: string) => texts.findIndex((t) => t.includes(text));
    expect(at(first)).toBeGreaterThanOrEqual(0);
    expect(at(second)).toBeGreaterThan(at(first));
    expect(texts[at(first)]).toContain(process);
  },
);

/** Waits for the lines, then counts: a list given to `toContainText` alone may leave out some of what is there. */
async function showsOnly(page: Page, texts: string[]) {
  const shown = page.getByRole("log").getByRole("listitem");
  await expect(shown).toContainText(texts);
  await expect(shown).toHaveCount(texts.length);
}

Then("the logs show {string} and no other line", async ({ page }, text: string) => {
  await showsOnly(page, [text]);
});

Then("the logs show {string}, then {string}, and no other line", async ({ page }, first: string, second: string) => {
  await showsOnly(page, [first, second]);
});
