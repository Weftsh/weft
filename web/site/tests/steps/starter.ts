// /starter promises (specs/features/site/pages.feature): apps, packages, the commands, the clone link, no sideways scroll.

import { assertNoHorizontalOverflow, GUARDRAIL_VIEWPORTS } from "@weft/guardrails";
import { expect } from "@playwright/test";

import { STARTER, STARTER_PUBLIC, STARTER_REPO } from "../../src/content";
import { DESKTOP, PHONE, setsForProduction, Then } from "./common";

Then("the page names the three starter apps and seven packages", async ({ page }) => {
  for (const app of STARTER.apps) {
    await expect(page.getByText(app.path, { exact: true })).toBeVisible();
  }
  const packages = page.locator("dl.gates dd").first();
  for (const name of ["domain", "config", "db", "billing", "webhooks", "queue", "ui"]) {
    await expect(packages).toContainText(new RegExp(`\\b${name}\\b`));
  }
  const commands = page.locator("figure.annotated");
  await expect(commands).toContainText("weft login");
  await expect(commands).toContainText("weft projects create");
  await expect(commands).toContainText("--worker-only on");
  await expect(commands).toContainText("weft deploy");
  await expect(commands).not.toContainText("weft up");
  const deployCi = page.locator("p.deploy-ci");
  await expect(deployCi.locator("code", { hasText: "deploy-weft.yml" })).toBeVisible();
  await expect(deployCi.locator("code", { hasText: "WEFT_TOKEN" })).toBeVisible();
  await expect(deployCi.locator("code", { hasText: "WEFT_API_URL" })).toBeVisible();
  expect(await deployCi.innerText()).not.toMatch(/`/);
});

// The page told visitors to clone a repository GitHub answered 404 for: it was private.
Then("it links to the starter's repository only once anyone can open it", async ({ page }) => {
  const clones = page.locator(`a[href^="${STARTER_REPO}"]`);
  if (STARTER_PUBLIC) {
    expect(await clones.count()).toBeGreaterThan(0);
  } else {
    await expect(clones).toHaveCount(0);
    await expect(page.locator("main")).toContainText("repository is not public yet");
  }
  await expect(page.getByText(/MIT-licensed/i).first()).toBeVisible();
  await expect(page.locator("body")).not.toContainText(/open[\s\u00a0-]+source/i);
});

Then("it fits a phone and a desktop without scrolling sideways", async ({ page }) => {
  for (const size of [PHONE, DESKTOP]) {
    await page.setViewportSize(size);
    await page.goto("/starter");
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow, `at ${size.width}px`).toBeLessThanOrEqual(0);
  }
  await page.setViewportSize(DESKTOP);
  await page.goto("/starter");
  await assertNoHorizontalOverflow(page, GUARDRAIL_VIEWPORTS);
});

Then("it promises no variable that Weft or its Marketplace sets", async ({ page }) => {
  const text = await page.locator("main").innerText();
  expect(text).not.toMatch(/hand-copied|Marketplace env/i);
});

Then("each variable it sets is for production, and it says what a preview gets", async ({ page }) => {
  await setsForProduction(page.locator("figure.annotated .commands span"));
  const deploy = page.locator("section#deploy");
  await expect(deploy).toContainText("--environment preview");
  await expect(deploy).toContainText("--branch-previews off");
});
