// Steps for specs/features/dashboard/live-run-timeline.feature: the Live Run Timeline card on
// active deploys and provisioning servers, driven by `weft:progress` lines the agent posts.

import { expect, type Locator, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { minutesPass } from "../page-clock.ts";
import { rows } from "./deployment-details.ts";
import { asAgent, type Claimed, SERVER, test } from "./fixtures.ts";
import { getRunningBuild } from "./live-run-timeline-job.ts";
import { installOverSsh, row as serverRow, thatServer } from "./servers.ts";

const { When, Then } = createBdd(test);

const newestDeploy = (page: Page) => rows(page).first();
const deployTimeline = (page: Page) => newestDeploy(page).locator('[data-live-run-timeline="deploy"]');

const serverRows = (page: Page) => page.getByRole("list", { name: "Servers" }).getByRole("listitem");

const provisionTimeline = (page: Page) =>
  page.getByRole("list", { name: "Servers" }).locator('[data-live-run-timeline="provision"]');

async function printBuild(request: Parameters<typeof asAgent>[0], job: Claimed, texts: readonly string[]) {
  const { project, revision } = job.work;
  const lines = texts.map((text) => ({ project, revision, process: "build", at: Date.now(), text }));
  await asAgent(request, "/v1/agent/logs", { server: SERVER, lines });
}

function runningJob(): Claimed {
  const job = getRunningBuild();
  if (!job) throw new Error("no build is running");
  return job;
}

When("the build prints the progress {string}", async ({ request }, text: string) => {
  await printBuild(request, runningJob(), [text]);
});

When("the build prints the progress {string} then {string}", async ({ request }, first: string, second: string) => {
  await printBuild(request, runningJob(), [first, second]);
});

When("the build prints the line {string}", async ({ request }, text: string) => {
  await printBuild(request, runningJob(), [text]);
});

Then("the newest deployment's build output is {string} and no other line", async ({ page }, text: string) => {
  const lines = newestDeploy(page).getByRole("log").getByRole("listitem");
  await expect(lines.filter({ hasText: text })).toBeVisible();
  await expect(lines).toHaveCount(1);
});

Then("the live deploy timeline is on the newest deployment", async ({ page }) => {
  await expect(deployTimeline(page)).toBeVisible();
});

Then("the live deploy timeline says {string}", async ({ page }, words: string) => {
  await expect(deployTimeline(page).getByText(words, { exact: false })).toBeVisible();
});

/** How long the newest deployment's card says its run has taken. */
const deployTimer = (page: Page) => deployTimeline(page).locator("[data-elapsed]");

// Both need "the page's timers run as the scenario says": the page's clock moves only here.
Then("the newest deployment's timer counts on", async ({ page }) => {
  const before = await deployTimer(page).innerText();
  await page.clock.runFor(2000);
  await expect(deployTimer(page)).not.toHaveText(before);
});

Then("the newest deployment's timer stands still, however long no list comes", async ({ page }) => {
  const before = await deployTimer(page).innerText();
  await minutesPass(page, 3);
  await expect(deployTimer(page)).toHaveText(before);
});

// Drawn, not seen: they come with their code, a moment after the row, in a panel that is still closed.
Then("the newest deployment's run steps are drawn", async ({ page }) => {
  await expect(newestDeploy(page).getByRole("list", { name: "Run steps" }).getByRole("listitem")).not.toHaveCount(0);
});

When("I expand the live deploy timeline on the newest deployment", async ({ page }) => {
  await expand(deployTimeline(page));
});

Then(
  "the live deploy timeline lists the steps {string}, {string}, {string}, {string}",
  async ({ page }, a: string, b: string, c: string, d: string) => {
    const steps = deployTimeline(page).getByRole("list", { name: "Run steps" });
    for (const name of [a, b, c, d]) {
      await expect(steps.getByText(name, { exact: true }).first()).toBeVisible();
    }
  },
);

Then(
  "the live deploy timeline shows the step {string} as active with {string}",
  async ({ page }, step: string, detail: string) => {
    const item = deployTimeline(page)
      .getByRole("list", { name: "Run steps" })
      .getByRole("listitem")
      .filter({ hasText: step });
    await expect(item.getByText(detail, { exact: false })).toBeVisible();
  },
);

Then("the live deploy timeline shows a retry {string}", async ({ page }, words: string) => {
  await expect(deployTimeline(page).getByText(words, { exact: false })).toBeVisible();
});

Then(
  "the live deploy timeline shows the step {string} complete with retries {string}",
  async ({ page }, step: string, pill: string) => {
    const item = deployTimeline(page)
      .getByRole("list", { name: "Run steps" })
      .getByRole("listitem")
      .filter({ hasText: step });
    await expect(item.getByText(pill, { exact: false })).toBeVisible();
  },
);

When("I open raw logs from the live deploy timeline on the newest deployment", async ({ page }) => {
  await deployTimeline(page).getByRole("button", { name: "Raw logs", exact: true }).click();
});

Then("the newest deployment's build output is open", async ({ page }) => {
  await expect(newestDeploy(page).getByRole("log")).toBeVisible();
});

Then("no live run timeline is on the deployments list", async ({ page }) => {
  await expect(rows(page).locator("[data-live-run-timeline]")).toHaveCount(0);
});

When("I open Run details on the newest deployment", async ({ page }) => {
  await newestDeploy(page).getByText("Run details", { exact: true }).click();
  await expect(deployTimeline(page)).toBeVisible();
});

Then("the live deploy timeline has no nested Details toggle", async ({ page }) => {
  const card = deployTimeline(page);
  await expect(card.getByText("Details", { exact: true })).toHaveCount(0);
  await expect(card.getByText("Hide", { exact: true })).toHaveCount(0);
  await expect(card.getByRole("button", { name: /^(Details|Hide)$/ })).toHaveCount(0);
});

Then("the live deploy timeline has no production chip", async ({ page }) => {
  const card = deployTimeline(page);
  await expect(card.getByText("production", { exact: true })).toHaveCount(0);
  await expect(card.getByText("Production", { exact: true })).toHaveCount(0);
  // The row header may still show Production; that sits outside the timeline.
  await expect(
    newestDeploy(page).locator("[data-deploy-header]").getByText("Production", { exact: true }),
  ).toBeVisible();
});

Then("the live deploy timeline omits a ticking elapsed timer", async ({ page }) => {
  // Historical ready rows have no finished_at: the card must not invent a live Date.now() timer.
  await expect(deployTimeline(page).locator("[data-elapsed]")).toHaveCount(0);
});

Then("the live deploy timeline is a single flush hairline surface", async ({ page }) => {
  const card = deployTimeline(page);
  await expect(card).toHaveAttribute("data-surface", "hairline");
  // Card from @weft/ui is a <section>; the timeline must not nest one.
  await expect(card.locator("section")).toHaveCount(0);
});

Then("the live deploy timeline's header lines up with the steps under it", async ({ page }) => {
  // The header is a Button given `px-0`: it kept its own side padding while the control's class won over the page's.
  const words = await deployTimeline(page).evaluate((card) => {
    const header = card.querySelector("button");
    const steps = card.querySelector("[role=region]");
    if (!header || !steps) return null;
    const style = getComputedStyle(header);
    const box = header.getBoundingClientRect();
    return {
      left: box.left + parseFloat(style.paddingLeft) - steps.getBoundingClientRect().left,
      right: steps.getBoundingClientRect().right - box.right + parseFloat(style.paddingRight),
    };
  });
  expect(words, "how far the header's words sit inside the steps").toEqual({ left: 0, right: 0 });
});

async function assertTopAligned(row: ReturnType<typeof newestDeploy>, buttonName: RegExp, label: string) {
  const header = row.locator("[data-deploy-header]");
  const button = row.getByRole("button", { name: buttonName });
  await expect(button).toBeVisible();
  const headerBox = await header.boundingBox();
  const buttonBox = await button.boundingBox();
  expect(headerBox, `${label} header box`).toBeTruthy();
  expect(buttonBox, `${label} button box`).toBeTruthy();
  expect(
    Math.abs((buttonBox?.y ?? 0) - (headerBox?.y ?? 0)),
    `${label} should share the header's top`,
  ).toBeLessThanOrEqual(8);
}

Then("Roll back on the newest deployment is top-aligned with the row header", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await assertTopAligned(newestDeploy(page), /^Roll back$/, "Roll back");
});

Then("Promote on the older deployment is top-aligned with the row header", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await assertTopAligned(rows(page).nth(1), /^Promote /, "Promote");
});

Then(
  "the finished live deploy timeline fits without sideways scroll at 375, 390 and 1280 in light and dark",
  async ({ page }) => {
    const widths = [375, 390, 1280];
    for (const scheme of ["light", "dark"] as const) {
      await page.emulateMedia({ colorScheme: scheme });
      for (const width of widths) {
        await page.setViewportSize({ width, height: 900 });
        await expect(deployTimeline(page)).toBeVisible();
        const overflow = await page.evaluate(
          () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
        );
        expect(overflow, `${scheme} at ${width}px`).toBeLessThanOrEqual(0);
      }
    }
  },
);

Then("the live provision timeline is on the new server", async ({ page }) => {
  await expect(provisionTimeline(page)).toBeVisible();
});

Then("the live provision timeline on the new server says {string}", async ({ page }, words: string) => {
  await expect(provisionTimeline(page).getByText(words, { exact: false })).toBeVisible();
});

async function expand(card: Locator) {
  const toggle = card.getByRole("button").first();
  if ((await toggle.getAttribute("aria-expanded")) !== "true") await toggle.click();
  await expect(toggle).toHaveAttribute("aria-expanded", "true");
}

async function listsSteps(card: Locator, names: string) {
  const steps = card.getByRole("list", { name: "Run steps" }).getByRole("listitem");
  await expect(steps.locator("p:first-child > span:first-child")).toHaveText(names.split(", "));
}

When("I expand the live provision timeline on the new server", async ({ page }) => {
  await expand(provisionTimeline(page));
});

Then("the live provision timeline on the new server lists the steps {string}", async ({ page }, names: string) => {
  await listsSteps(provisionTimeline(page), names);
});

Then("the new server's row says {string}, and its id once", async ({ page }, words: string) => {
  const row = serverRows(page).filter({ has: page.locator('[data-live-run-timeline="provision"]') });
  await expect(row).toContainText(words);
  const id = (await row.getAttribute("aria-label")) ?? "";
  expect(id).toMatch(/^srv_/);
  expect((await row.innerText()).split(id), `how often the row says ${id}`).toHaveLength(2);
});

let calledIn = "";

When("the new server's agent calls in", async ({ page, request }) => {
  const row = serverRows(page).filter({ has: page.locator('[data-live-run-timeline="provision"]') });
  calledIn = (await row.getAttribute("aria-label")) ?? "";
  // With so little memory it is given no work.
  await asAgent(request, "/v1/agent/claim", { server: calledIn, memory_mb: 256 });
});

Then(
  "the new server's row says it is online, {string} with no region, and shows no timeline",
  async ({ page }, words: string) => {
    const row = serverRow(page, calledIn);
    await expect(row.getByText("online", { exact: true })).toBeVisible({ timeout: 15_000 });
    await expect(row.getByText(new RegExp(`^${words}( · agent .*)?$`))).toBeVisible();
    await expect(row.locator("[data-live-run-timeline]")).toHaveCount(0);
  },
);

const thatRow = (page: Page) => serverRow(page, thatServer().id);

Then("no live run timeline is on that server", async ({ page }) => {
  // The install box is there once the row is drawn, so an absent timeline is not one still to come.
  await expect(thatRow(page).getByRole("button", { name: /^Install over SSH on / })).toBeVisible();
  await expect(thatRow(page).locator("[data-live-run-timeline], [data-elapsed], .animate-spin")).toHaveCount(0);
});

Then(
  "right under that server's name and host stands the command that adds its key, then its install button",
  async ({ page }) => {
    const { add_key: addKey } = thatServer();
    const command = thatRow(page).getByRole("figure").filter({ hasText: addKey });
    await expect(command).toBeVisible();
    const said = await thatRow(page).innerText();
    const places = ["not installed", "root@127.0.0.1", "First add Weft's key", addKey, "Install over SSH", "Diagnose"];
    const at = places.map((words) => said.indexOf(words));
    expect(at, said).not.toContain(-1);
    expect(at, said).toEqual([...at].sort((one, other) => one - other));
  },
);

const thatTimeline = (page: Page) => thatRow(page).locator('[data-live-run-timeline="provision"]');

Then("the live provision timeline on that server says {string}", async ({ page }, words: string) => {
  await expect(thatTimeline(page)).toContainText(words);
});

When("I expand the live provision timeline on that server", async ({ page }) => {
  await expand(thatTimeline(page));
});

Then("the live provision timeline on that server lists the steps {string}", async ({ page }, names: string) => {
  await listsSteps(thatTimeline(page), names);
});

When("{int} minutes pass before I install Weft on that server over SSH", async ({ page }, minutes: number) => {
  await minutesPass(page, minutes);
  await installOverSsh(page);
});

Then("its timer counts from the press, not from when the server was connected", async ({ page }) => {
  const timer = thatTimeline(page).locator("[data-elapsed]");
  // Seconds alone: from when it was connected it would say minutes.
  await expect(timer).toHaveText(/^\d+s$/);
  const before = await timer.innerText();
  await page.clock.runFor(2000);
  await expect(timer).not.toHaveText(before);
});

Then("no live run timeline is on the server {string}", async ({ page }, id: string) => {
  const row = page.getByRole("list", { name: "Servers" }).getByRole("listitem", { name: id });
  await expect(row.locator("[data-live-run-timeline]")).toHaveCount(0);
});

Then(
  "the live deploy timeline fits without sideways scroll at 375, 390, 414, 768 and 1280 in light and dark",
  async ({ page }) => {
    const widths = [375, 390, 414, 768, 1280];
    for (const scheme of ["light", "dark"] as const) {
      await page.emulateMedia({ colorScheme: scheme });
      for (const width of widths) {
        await page.setViewportSize({ width, height: 800 });
        await expect(deployTimeline(page)).toBeVisible();
        const overflow = await page.evaluate(
          () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
        );
        expect(overflow, `${scheme} at ${width}px`).toBeLessThanOrEqual(0);
      }
    }
  },
);
