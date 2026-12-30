// Steps for installing an app of the marketplace's catalog (decision 0214). Nothing in Weft's own can be installed yet, so
// the catalog, the servers and what becomes of the service are what these steps say the API answers.

import { mkdirSync } from "node:fs";
import { join } from "node:path";

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { test } from "./fixtures.ts";
import { screenshotDir, serviceCard } from "./marketplace.ts";

const { Given, When, Then } = createBdd(test);

/** The team's services as the control plane says them, and what it was asked to install. */
let installed: Record<string, unknown>[] = [];
let asked: unknown;
let refusesWith: string | undefined;

/** A catalog with one app available, and beside it one that is not. */
Given("one app can be installed from the catalog, {string}", async ({ page }, name: string) => {
  installed = [];
  refusesWith = asked = undefined;
  const app = {
    id: "neon",
    name,
    summary: "Postgres 16, backed up to your own bucket",
    category: "database",
    category_label: "Database",
    status: "available",
    exports: ["DATABASE_URL"],
    backup_byo_s3: true,
    backup_scheduled: true,
    backup_restore: true,
    recommended: true,
    memory_mb: 512,
  };
  const { memory_mb: _, ...coming } = {
    ...app,
    id: "logto",
    name: "Logto",
    summary: "Open-code auth and user management",
    category: "auth",
    category_label: "Auth",
    status: "coming_soon",
    recommended: false,
  };
  await page.route("**/v1/marketplace/catalog", (route) => route.fulfill({ json: [app, coming] }));
  await page.route("**/v1/marketplace/services", (route) => {
    if (route.request().method() !== "POST") return route.fulfill({ json: installed });
    asked = route.request().postDataJSON();
    if (refusesWith) return route.fulfill({ status: 409, json: { code: "conflict", message: refusesWith } });
    installed = [serviceOf((asked as { name: string }).name, "provisioning")];
    return route.fulfill({ status: 201, json: installed[0] });
  });
});

const serviceOf = (name: string, status: string, detail: string | null = null) => ({
  id: "svc_1",
  name,
  template: "neon",
  status,
  server: "srv_1",
  port: status === "provisioning" ? null : 5432,
  projects: [],
  has_backup_config: false,
  detail,
});

/** Beside them are one that runs no services and one that is offline, which no form may offer. */
Given("the servers that can run it are {string}", async ({ page }, ids: string) => {
  const server = (id: string, more: object) => ({
    id,
    agent_version: "0.1.0",
    status: "online",
    first_seen: 1,
    last_seen: Date.now(),
    reserved_mb: 0,
    ...more,
  });
  const able = ids.split(", ").map((id, at) => server(id, { runs_services: true, address: `203.0.113.${at + 1}` }));
  const others = [server("srv_old", {}), server("srv_off", { runs_services: true, status: "offline" })];
  await page.route("**/v1/servers", (route) => route.fulfill({ json: [...able, ...others] }));
});

Given("the control plane refuses to install it: {string}", ({}, why: string) => {
  refusesWith = why;
});

Given("the service {string} is {string}, as its server says: {string}", ({}, name: string, status: string, detail) => {
  installed = [serviceOf(name, status, String(detail))];
});

Given("the server of {string} has been offline for 5 minutes", ({}, name: string) => {
  installed = [{ ...serviceOf(name, "running"), server_silent_since: Date.now() - 5 * 60_000 }];
});

const installForm = (page: Page) => page.getByRole("form", { name: /^Install / });

Then("the form offers the servers {string}", async ({ page }, offered: string) => {
  await expect(installForm(page).getByLabel("Server").getByRole("option")).toHaveText(offered.split(", "));
});

Then("the form asks for no server", async ({ page }) => {
  await expect(installForm(page).getByLabel("Name")).toBeVisible();
  await expect(installForm(page).getByLabel("Server")).toHaveCount(0);
});

Then("the form says before its button {string}", async ({ page }, words: string) => {
  const line = page.getByText(words);
  await expect(line).toBeVisible();
  const button = await installForm(page).getByRole("button", { name: "Install it" }).elementHandle();
  const before = await line.evaluate(
    (said, press) => press !== null && said.compareDocumentPosition(press) === Node.DOCUMENT_POSITION_FOLLOWING,
    button,
  );
  expect(before).toBe(true);
});

When("I name it {string}", async ({ page }, name: string) => {
  await installForm(page).getByLabel("Name").fill(name);
});

When("I choose the server {string}", async ({ page }, server: string) => {
  await installForm(page).getByLabel("Server").selectOption({ label: server });
});

// Its press takes a team's memory, so a browser agent leaves it to a person.
When("I install it", async ({ page }) => {
  const install = installForm(page).getByRole("button", { name: "Install it" });
  await expect(install).toHaveAttribute("data-agent-confirm", /takes 512 MB of its memory/);
  await install.click();
});

Then("the control plane is asked for {string} on {string}", async ({}, name: string, server: string) => {
  await expect.poll(() => asked).toEqual({ template: "neon", name, server });
});

Then("the form still says {string}", async ({ page }, name: string) => {
  await expect(installForm(page).getByLabel("Name")).toHaveValue(name);
});

Then("the card of {string} says {string}", async ({ page }, name: string, words: string) => {
  await expect(serviceCard(page, name)).toContainText(words);
});

When(
  "{string} is {string} 3 seconds later, as its server says: {string}",
  async ({ page }, name: string, status: string, detail: string) => {
    installed = [serviceOf(name, status, detail || null)];
    await page.clock.runFor(3000);
  },
);

Then("the page does not read the services again by itself", async ({ page }) => {
  let reads = 0;
  page.on("request", (request) => {
    if (request.url().endsWith("/v1/marketplace/services")) reads += 1;
  });
  await page.clock.runFor(10_000);
  expect(reads).toBe(0);
});

Then("the first thing to do on the card of {string} is {string}", async ({ page }, name: string, words: string) => {
  await expect(serviceCard(page, name).getByRole("button").first()).toHaveText(words);
});

Then("the card of {string} offers only to delete it", async ({ page }, name: string) => {
  await expect(serviceCard(page, name).getByRole("button")).toHaveText(["Delete"]);
});

Then("{string} stands beside {string} on the card of {string}", async ({ page }, words, button, name) => {
  const row = serviceCard(page, String(name))
    .getByRole("listitem")
    .filter({ hasText: String(words) });
  await expect(row.getByRole("button", { name: String(button) })).toBeVisible();
});

Then("pictures are taken of the marketplace as {string}", async ({ page }, name: string) => {
  const dir = screenshotDir();
  mkdirSync(dir, { recursive: true });
  for (const width of [1280, 375]) {
    await page.setViewportSize({ width, height: 844 });
    await page.screenshot({ path: join(dir, `marketplace-${name}-${width}.png`), fullPage: true });
  }
});
