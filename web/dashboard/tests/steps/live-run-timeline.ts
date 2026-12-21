// Steps for specs/features/dashboard/live-run-timeline.feature: the Live Run Timeline card on
// active deploys and provisioning servers, driven by `weft:progress` lines the agent posts.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asAgent, type Claimed, SERVER, test } from "./fixtures.ts";
import { getRunningBuild } from "./live-run-timeline-job.ts";

const { When, Then } = createBdd(test);

const deployRows = (page: Page) => page.getByRole("list", { name: "Deployments" }).getByRole("listitem");
const newestDeploy = (page: Page) => deployRows(page).first();
const deployTimeline = (page: Page) => newestDeploy(page).locator('[data-live-run-timeline="deploy"]');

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

Then("the live deploy timeline is on the newest deployment", async ({ page }) => {
  await expect(deployTimeline(page)).toBeVisible();
});

Then("the live deploy timeline says {string}", async ({ page }, words: string) => {
  await expect(deployTimeline(page).getByText(words, { exact: false })).toBeVisible();
});

When("I expand the live deploy timeline on the newest deployment", async ({ page }) => {
  const card = deployTimeline(page);
  const toggle = card.getByRole("button").first();
  if ((await toggle.getAttribute("aria-expanded")) !== "true") await toggle.click();
  await expect(toggle).toHaveAttribute("aria-expanded", "true");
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
  await expect(page.getByRole("list", { name: "Deployments" }).locator("[data-live-run-timeline]")).toHaveCount(0);
});

When("I open Run details on the newest deployment", async ({ page }) => {
  await newestDeploy(page).getByText("Run details", { exact: true }).click();
  await expect(deployTimeline(page)).toBeVisible();
});

Then("the live provision timeline is on the new server", async ({ page }) => {
  await expect(provisionTimeline(page)).toBeVisible();
});

Then("the live provision timeline on the new server says {string}", async ({ page }, words: string) => {
  await expect(provisionTimeline(page).getByText(words, { exact: false })).toBeVisible();
});

When("I expand the live provision timeline on the new server", async ({ page }) => {
  const card = provisionTimeline(page);
  const toggle = card.getByRole("button").first();
  if ((await toggle.getAttribute("aria-expanded")) !== "true") await toggle.click();
  await expect(toggle).toHaveAttribute("aria-expanded", "true");
});

Then(
  "the live provision timeline on the new server lists the steps {string}, {string}, {string}, {string}",
  async ({ page }, a: string, b: string, c: string, d: string) => {
    const steps = provisionTimeline(page).getByRole("list", { name: "Run steps" });
    for (const name of [a, b, c, d]) {
      await expect(steps.getByText(name, { exact: true }).first()).toBeVisible();
    }
  },
);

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
