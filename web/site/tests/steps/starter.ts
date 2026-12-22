// /starter promises (specs/features/site/pages.feature): apps, packages, clone link, no sideways scroll.

import { assertNoHorizontalOverflow, GUARDRAIL_VIEWPORTS } from "@weft/guardrails";
import { expect } from "@playwright/test";

import { STARTER, STARTER_REPO } from "../../src/content";
import { DESKTOP, PHONE, Then } from "./common";

Then("the page names the three starter apps and seven packages", async ({ page }) => {
  for (const app of STARTER.apps) {
    await expect(page.getByText(app.path, { exact: true })).toBeVisible();
  }
  await expect(page.getByText(/nginx Dockerfile listens on ports 80 and 8080/i)).toBeVisible();
  for (const name of STARTER.packages) {
    await expect(page.getByText(`packages/${name}`, { exact: true })).toBeVisible();
  }
  const quick = page.locator("figure.transcript .log");
  await expect(quick).toContainText("weft login");
  await expect(quick).toContainText("weft projects create");
  await expect(quick).toContainText("weft deploy");
  await expect(quick).not.toContainText("weft up");
  await expect(page.locator("pre.quick")).toHaveCount(0);
  // The commands name YOUR-LOGIN: what to put there, and to fork first, is said over them.
  await expect(page.locator("figure.transcript .quick-lead")).toHaveText(STARTER.quickLead);
  // Without the flag, weft env set gives a branch's preview production's database and queue too.
  await expect(page.locator("figure.transcript .quick-previews code")).toHaveText("--environment production");
  const deployCi = page.locator("p.deploy-ci");
  await expect(deployCi.locator("code", { hasText: "deploy-weft.yml" })).toBeVisible();
  await expect(deployCi.locator("code", { hasText: "WEFT_TOKEN" })).toBeVisible();
  await expect(deployCi.locator("code", { hasText: "WEFT_API_URL" })).toBeVisible();
  expect(await deployCi.innerText()).not.toMatch(/`/);
});

Then("it links to the MIT starter repository on GitHub", async ({ page }) => {
  const clones = page.locator(`a[href="${STARTER_REPO}"]`);
  expect(await clones.count()).toBeGreaterThan(0);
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
