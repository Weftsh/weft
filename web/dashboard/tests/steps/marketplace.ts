// Steps for the Marketplace page (decision 0214): the team's services, then the catalog, all of it Coming soon.

import { mkdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

export function screenshotDir(): string {
  return process.env.WEFT_SCREENSHOT_DIR ?? join(tmpdir(), "weft-dashboard-screenshots");
}

When("I open the marketplace signed in as {string}", async ({ page }, login: string) => {
  await page.goto("/marketplace/");
  await page.getByRole("link", { name: "Continue with GitHub" }).click();
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("heading", { name: "Marketplace", level: 1 })).toBeVisible();
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
});

When("I open the dashboard signed in as {string}", async ({ page }, login: string) => {
  await page.goto("/");
  await page.getByRole("link", { name: "Continue with GitHub" }).click();
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("heading", { name: "Projects", level: 1 })).toBeVisible();
});

Then("the main nav leads to the marketplace", async ({ page }) => {
  const marketplace = page.getByRole("navigation", { name: "Main" }).getByRole("link", {
    name: "Marketplace",
    exact: true,
  });
  await expect(marketplace).toHaveAttribute("href", "/marketplace/");
  await marketplace.click();
  await expect(page.getByRole("heading", { name: "Marketplace", level: 1 })).toBeVisible();
  await expect(marketplace).toHaveAttribute("aria-current", "page");
  await page.getByRole("navigation", { name: "Main" }).getByRole("link", { name: "Projects", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Projects", level: 1 })).toBeVisible();
});

Then("the team's services come before the catalog", async ({ page }) => {
  await expect(page.getByRole("main").getByRole("heading", { level: 2 })).toHaveText(["Your services", "Coming soon"]);
});

Then("the catalog says of {string} {string}", async ({ page }, name: string, summary: string) => {
  const app = page.getByRole("listitem").filter({ has: page.getByRole("heading", { name, exact: true, level: 4 }) });
  await expect(app.getByText(summary, { exact: true })).toBeVisible();
});

// With no service made and none that can be, a button, a field or a slider here would be a picture of one.
Then("the page offers no control for what it cannot do yet", async ({ page }) => {
  await expect(page.getByRole("main").locator("button, input, select, textarea")).toHaveCount(0);
});

Then("the marketplace page fits desktop and phone widths", async ({ page }) => {
  const dir = screenshotDir();
  mkdirSync(dir, { recursive: true });
  const navLabels = ["Projects", "Servers", "Marketplace", "Team"] as const;
  for (const [width, height] of [
    [1280, 800],
    [390, 844],
    [375, 844],
  ] as const) {
    await page.setViewportSize({ width, height });
    await expect(page.getByRole("heading", { name: "Marketplace", level: 1 })).toBeVisible();
    await expect(page.getByRole("heading", { name: "Coming soon", level: 2 })).toBeVisible();
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow, `sideways scroll at ${width}px`).toBeLessThanOrEqual(0);

    const nav = page.getByRole("navigation", { name: "Main" });
    for (const label of navLabels) {
      await expect(nav.getByRole("link", { name: label, exact: true }), `${label} visible at ${width}px`).toBeVisible();
    }
    const navOverflow = await nav.evaluate((el) => el.scrollWidth - el.clientWidth);
    expect(navOverflow, `main nav internal overflow at ${width}px`).toBeLessThanOrEqual(0);

    await page.screenshot({ path: join(dir, `marketplace-${width}.png`), fullPage: true });
  }
});

// The API's answers for one running service, as nothing in the catalog can be installed yet: what the page does with
// them is what these steps hold.
let backups: { id: string; status: string }[] = [];
/** The team's bucket, and what the control plane was last asked to back a service up to. */
let connected: string | undefined;
let sent: unknown;
/** What the control plane says of where the one service is backed up. */
let backedUp: {
  backup_bucket: string | undefined;
  own_bucket: boolean;
  bucket_changed: boolean;
  backup_schedule: string | undefined;
};

async function runningService(page: Page, name: string, projects: readonly string[]) {
  backups = [];
  const service = {
    id: "svc_1",
    name,
    template: "neon",
    status: "running",
    server: "srv_1",
    port: 5432,
    projects,
    has_backup_config: true,
    detail: null,
  };
  backedUp = { backup_bucket: "dumps", own_bucket: false, bucket_changed: false, backup_schedule: undefined };
  sent = undefined;
  await page.route(`**/v1/marketplace/services/${name}/backup`, (route) => {
    const asked = route.request().postDataJSON() as { schedule?: string };
    sent = asked;
    backedUp = {
      backup_bucket: connected,
      own_bucket: true,
      bucket_changed: false,
      backup_schedule: asked.schedule,
    };
    return route.fulfill({ json: { ...service, ...backedUp } });
  });
  const kept = (backup: { id: string; status: string }) => ({
    ...backup,
    service: service.id,
    service_name: name,
    bucket: "dumps",
    object_key: backup.id,
    bytes: 1,
    created_at: Date.now(),
    finished_at: null,
    detail: null,
  });
  await page.route("**/v1/marketplace/services", (route) => route.fulfill({ json: [{ ...service, ...backedUp }] }));
  await page.route(`**/v1/marketplace/services/${name}/backups`, (route) => {
    if (route.request().method() !== "POST") return route.fulfill({ json: backups.map(kept) });
    const asked = { id: "bkp_1", status: "pending" };
    backups = [asked];
    return route.fulfill({ status: 202, json: kept(asked) });
  });
}

Given("the team has the service {string} with no backup yet", async ({ page }, name: string) => {
  await runningService(page, name, []);
});

Given("the team has the service {string} linked to {string}", async ({ page }, name: string, project: string) => {
  await runningService(page, name, [project]);
});

export const serviceCard = (page: Page, name: string) => page.getByRole("region", { name });

Then("{string} leads to the variables of {string}", async ({ page }, name: string, project: string) => {
  const linked = serviceCard(page, name).getByRole("list", { name: `Projects linked to ${name}` });
  const link = linked.getByRole("link", { name: project, exact: true });
  await expect(link).toHaveAttribute("href", `/project/?name=${project}&tab=variables`);
});

When("I back up {string}", async ({ page }, name: string) => {
  await serviceCard(page, name).getByRole("button", { name: "Back up now" }).click();
});

When("the backup of {string} is done", async ({ page }, name: string) => {
  await expect(serviceCard(page, name).getByRole("button", { name: "Refresh backups" })).toBeEnabled();
  backups = backups.map((backup) => ({ ...backup, status: "complete" }));
});

When("I refresh the backups of {string}", async ({ page }, name: string) => {
  await serviceCard(page, name).getByRole("button", { name: "Refresh backups" }).click();
});

Then("the newest backup of {string} is {string}", async ({ page }, name: string, status: string) => {
  const newest = page
    .getByRole("list", { name: `Backups for ${name}` })
    .getByRole("listitem")
    .first();
  await expect(newest).toContainText(status);
  await expect(newest.getByRole("button", { name: /^Restore/ })).toHaveCount(0);
});

Then("{string} can be restored from its newest backup", async ({ page }, name: string) => {
  const newest = page
    .getByRole("list", { name: `Backups for ${name}` })
    .getByRole("listitem")
    .first();
  await expect(newest.getByRole("button", { name: /^Restore/ })).toBeEnabled();
});

Then("the form for where {string} is backed up is open", async ({ page }, name: string) => {
  await expect(page.getByRole("form", { name: `Where ${name} is backed up` })).toBeVisible();
});

Given("{string} is backed up at {string}", ({}, _name: string, at: string) => {
  backedUp.backup_schedule = at;
});

Given(
  "{string} was backed up to the team's bucket {string}, which the team has no more",
  ({}, _name: string, bucket: string) => {
    Object.assign(backedUp, { backup_bucket: bucket, own_bucket: true, bucket_changed: true });
  },
);

async function teamsBucket(page: Page, bucket?: string) {
  connected = bucket;
  const at = {
    endpoint: "https://s3.example.com",
    region: "auto",
    prefix: "weft",
    access_key_id: "AKIA",
    connected_at: 1,
  };
  await page.route("**/v1/storage", (route) =>
    route.fulfill({ json: { bucket: bucket ? { ...at, bucket } : null, degraded: [] } }),
  );
}

Given("the team has connected the bucket {string}", async ({ page }, bucket: string) => {
  await teamsBucket(page, bucket);
});

Given("the team has connected no bucket", async ({ page }) => {
  await teamsBucket(page);
});

const teamsForm = (page: Page, name: string) =>
  page.getByRole("form", { name: `Back up ${name} to the team's bucket` });

Then("{string} is backed up to {string}", async ({ page }, name: string, where: string) => {
  const row = serviceCard(page, name).getByRole("listitem", { name: "Backup bucket" });
  await expect(row).toContainText(where);
});

Then(
  "the team's bucket {string} is offered for {string} before the form for another",
  async ({ page }, bucket: string, name: string) => {
    await expect(teamsForm(page, name)).toContainText(bucket);
    await expect(teamsForm(page, name)).toContainText("Whoever can read that bucket can read these backups.");
    const row = serviceCard(page, name).getByRole("listitem", { name: "Backup bucket" });
    const forms = row.getByRole("form");
    await expect(forms).toHaveCount(2);
    await expect(forms.first()).toHaveAccessibleName(`Back up ${name} to the team's bucket`);
  },
);

Then("the team's bucket is not offered for {string}", async ({ page }, name: string) => {
  await expect(teamsForm(page, name)).toHaveCount(0);
});

When("I have {string} backed up to the team's bucket at {string}", async ({ page }, name: string, at: string) => {
  await teamsForm(page, name).getByLabel("Schedule (cron)").fill(at);
  await teamsForm(page, name).getByRole("button", { name: "Use the team's bucket" }).click();
});

When("I have {string} backed up to the team's bucket", async ({ page }, name: string) => {
  await teamsForm(page, name).getByRole("button", { name: "Use the team's bucket" }).click();
});

Then("the card of {string} does not say {string}", async ({ page }, name: string, words: string) => {
  await expect(serviceCard(page, name)).not.toContainText(words);
});

Then("the team's bucket form for {string} says {string}", async ({ page }, name: string, words: string) => {
  await expect(teamsForm(page, name)).toContainText(words);
});

Then("the control plane is asked for the team's own bucket at {string}, and is sent no key", async ({}, at: string) => {
  await expect.poll(() => sent).toEqual({ own_bucket: true, schedule: at });
});
