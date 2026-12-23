// Steps for specs/features/dashboard/variables.feature: setting, editing, copying, exporting and removing
// a project's variables (decision 0200). Values are never revealed in the browser.

import { mkdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { expect, type Page } from "@playwright/test";
import type { EnvExported } from "@weft/sdk";
import { createBdd } from "playwright-bdd";

import { asOperator, buildEverything, reveal, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

/** Screenshots for visual checks: use tmpdir (Cursor VM artifact dirs fail with EACCES on CI). */
const artifactsDir = () => process.env.WEFT_ARTIFACTS_DIR?.trim() || join(tmpdir(), "weft-dashboard-artifacts");

interface EnvList {
  readonly variables: readonly {
    readonly name: string;
    readonly environments: readonly string[];
  }[];
}

const variables = async (request: Parameters<typeof asOperator>[0], name: string) =>
  ((await asOperator(request, "GET", `/v1/projects/${name}/env`)) as EnvList).variables;

const row = (page: Page, key: string) =>
  page.getByRole("list", { name: "Variables" }).getByRole("listitem").filter({ hasText: key });

async function putVariable(
  request: Parameters<typeof asOperator>[0],
  name: string,
  key: string,
  value: string,
  options: { environments?: string } = {},
): Promise<void> {
  await asOperator(request, "PUT", `/v1/projects/${name}/env/${key}`, {
    value,
    environments: options.environments ?? "production,preview",
    no_redeploy: true,
  });
}

Given("the team has a project {string} with a variable {string}", async ({ request }, name: string, key: string) => {
  await asOperator(request, "POST", "/v1/projects", { name, repo: "acme/vars" }, [409]);
  await putVariable(request, name, key, "kept-sealed");
});

Given(
  "the team has a project {string} with a variable {string} for production only",
  async ({ request }, name: string, key: string) => {
    await asOperator(request, "POST", "/v1/projects", { name, repo: "acme/vars" }, [409]);
    await putVariable(request, name, key, "kept-sealed", { environments: "production" });
  },
);

Given(
  "the team has a project {string} with a variable {string} valued {string}",
  async ({ request }, name: string, key: string, value: string) => {
    await asOperator(request, "POST", "/v1/projects", { name, repo: "acme/vars" }, [409]);
    await putVariable(request, name, key, value, { environments: "production" });
  },
);

When("I set {string} to {string} for production only", async ({ page }, key: string, value: string) => {
  await reveal(page, "Set a variable");
  await page.getByLabel("Name").fill(key);
  await page.getByLabel("Value").fill(value);
  await page.getByRole("checkbox", { name: "Previews" }).click();
  await page.getByRole("button", { name: "Save variable" }).click();
});

When("I edit the variable {string}", async ({ page }, key: string) => {
  await row(page, key)
    .getByRole("button", { name: `Edit ${key}` })
    .click();
  await expect(page.getByRole("form", { name: `Edit ${key}` })).toBeVisible();
});

Then("the edit form for {string} is open with production only", async ({ page }, key: string) => {
  const form = page.getByRole("form", { name: `Edit ${key}` });
  await expect(form).toBeVisible();
  await expect(form.getByText(key, { exact: true })).toBeVisible();
  await expect(form.getByRole("checkbox", { name: "Production" })).toBeChecked();
  await expect(form.getByRole("checkbox", { name: "Previews" })).not.toBeChecked();
});

When(
  "I save the edit of {string} with value {string} and both environments",
  async ({ page }, key: string, value: string) => {
    const form = page.getByRole("form", { name: `Edit ${key}` });
    await form.getByLabel("Value").fill(value);
    await form.getByRole("checkbox", { name: "Previews" }).check();
    await form.getByRole("button", { name: "Save changes" }).click();
    await expect(form).toHaveCount(0);
  },
);

When("I save the edit of {string} with previews unticked and no new value", async ({ page }, key: string) => {
  const form = page.getByRole("form", { name: `Edit ${key}` });
  await form.getByRole("checkbox", { name: "Previews" }).uncheck();
  await form.getByRole("button", { name: "Save changes" }).click();
  await expect(form).toHaveCount(0);
});

When("I open copy from project", async ({ page }) => {
  await reveal(page, "Copy from project");
  await expect(page.getByRole("form", { name: "Copy variables from another project" })).toBeVisible();
});

When("I preview copying variables from {string} for production without overwrite", async ({ page }, from: string) => {
  const form = page.getByRole("form", { name: "Copy variables from another project" });
  await form.getByLabel("Source project").selectOption(from);
  await form.getByLabel("Environment").selectOption("production");
  const overwrite = form.getByRole("checkbox", { name: "Overwrite existing names" });
  if (await overwrite.isChecked()) await overwrite.uncheck();
  await form.getByRole("button", { name: "Preview" }).click();
  await expect(page.getByLabel("Copy preview")).toBeVisible();
});

When("I preview copying variables from {string} for production with overwrite", async ({ page }, from: string) => {
  const form = page.getByRole("form", { name: "Copy variables from another project" });
  await form.getByLabel("Source project").selectOption(from);
  await form.getByLabel("Environment").selectOption("production");
  await form.getByRole("checkbox", { name: "Overwrite existing names" }).check();
  await form.getByRole("button", { name: "Preview" }).click();
  await expect(page.getByLabel("Copy preview")).toBeVisible();
});

When("I copy variables from {string} for production with overwrite", async ({ page }, from: string) => {
  const form = page.getByRole("form", { name: "Copy variables from another project" });
  await form.getByLabel("Source project").selectOption(from);
  await form.getByLabel("Environment").selectOption("production");
  await form.getByRole("checkbox", { name: "Overwrite existing names" }).check();
  await form.getByRole("button", { name: "Copy variables" }).click();
});

/** The control plane runs on the real clock, and an address is exported to 12 hours after it is confirmed at the
 * soonest, so the answer is the test's: what `env.export` says once one is old enough. */
Given("an export of {string} is mailed to an address confirmed long enough ago", async ({ page }, name: string) => {
  const filename = `${name}-production.env.enc`;
  const key = "made-up-one-time-key-for-the-test-0123456789";
  const exported: EnvExported = {
    key,
    decrypt_command: `openssl enc -d -aes-256-cbc -pbkdf2 -iter 600000 -in ${filename} -out .env -pass pass:${key}`,
    sent_to_masked_email: "o***@example.test",
    variable_count: 1,
    filename,
  };
  await page.route(`**/v1/projects/${name}/env/export`, (route) => route.fulfill({ json: exported }));
});

When("I export encrypted env for production", async ({ page }) => {
  await reveal(page, "Export encrypted .env");
  const form = page.getByRole("form", { name: "Export encrypted environment variables" });
  await expect(form).toBeVisible();
  await form.getByLabel("Environment").selectOption("production");
  await form.getByRole("button", { name: "Email encrypted .env" }).click();
});

Then("I see the one-time export key panel", async ({ page }) => {
  const panel = page.getByRole("region", { name: "One-time export key" });
  await expect(panel).toBeVisible();
  await expect(panel.getByRole("button", { name: "Copy the one-time key" })).toBeVisible();
  await expect(panel.getByRole("button", { name: "Copy the decrypt command" })).toBeVisible();
});

Then("I see no one-time export key panel", async ({ page }) => {
  await expect(page.getByRole("region", { name: "One-time export key" })).toHaveCount(0);
});

Then("I see the variable {string} set for {string} only", async ({ page }, key: string, place: string) => {
  const found = row(page, key);
  await expect(found).toBeVisible();
  await expect(found.getByText(place, { exact: false })).toBeVisible();
  await expect(found.getByText("Previews")).toHaveCount(0);
});

Then("I see the variable {string} set for production and previews", async ({ page }, key: string) => {
  const found = row(page, key);
  await expect(found).toBeVisible();
  await expect(found.getByText("Production and previews")).toBeVisible();
});

Then("the copy preview lists {string} as existing", async ({ page }, key: string) => {
  const preview = page.getByLabel("Copy preview");
  await expect(preview.getByText(key, { exact: true })).toBeVisible();
  await expect(preview.getByText("Exists")).toBeVisible();
});

Then("the copy preview lists {string} as will overwrite", async ({ page }, key: string) => {
  const preview = page.getByLabel("Copy preview");
  await expect(preview.getByText(key, { exact: true })).toBeVisible();
  await expect(preview.getByText("Will overwrite")).toBeVisible();
});

Then("the page does not show {string}", async ({ page }, text: string) => {
  await expect(page.getByText(text)).toHaveCount(0);
  expect(await page.content()).not.toContain(text);
});

Then("the API has {string} on {string} for production only", async ({ request }, key: string, name: string) => {
  const found = (await variables(request, name)).find((v) => v.name === key);
  expect(found?.environments).toEqual(["production"]);
});

Then("the API has {string} on {string}", async ({ request }, key: string, name: string) => {
  expect((await variables(request, name)).map((v) => v.name)).toContain(key);
});

Then("the API has no variable {string} on {string}", async ({ request }, key: string, name: string) => {
  expect((await variables(request, name)).map((v) => v.name)).not.toContain(key);
});

Then("the value field is marked secret for browser agents", async ({ page }) => {
  await reveal(page, "Set a variable");
  await expect(page.getByLabel("Value")).toHaveAttribute("data-agent-secret", "");
});

When("{string} deploys {string} again, and it is built", async ({ request }, name: string, branch: string) => {
  await asOperator(request, "POST", `/v1/projects/${name}/deployments`, { branch });
  await buildEverything(request);
});

Then("the variable {string} says {string}", async ({ page }, key: string, words: string) => {
  await expect(row(page, key).getByText(words)).toBeVisible();
});

Then("the variable {string} no longer says {string}", async ({ page }, key: string, words: string) => {
  await expect(row(page, key)).toBeVisible();
  await expect(row(page, key).getByText(words)).toHaveCount(0);
});

Then("nothing scrolls sideways at the variables widths", async ({ page }) => {
  const widths = [375, 390, 414, 768, 1280] as const;
  for (const width of widths) {
    await page.setViewportSize({ width, height: 900 });
    const overflow = await page.evaluate(() => {
      const root = document.documentElement;
      return root.scrollWidth > root.clientWidth;
    });
    expect(overflow, `sideways scroll at ${width}px`).toBe(false);
  }
});

When("I capture the variables screen as {string}", async ({ page }, name: string) => {
  const dir = artifactsDir();
  mkdirSync(dir, { recursive: true });
  for (const width of [1280, 375] as const) {
    await page.setViewportSize({ width, height: 900 });
    await page.screenshot({
      path: join(dir, `${name}-${width}.png`),
      fullPage: true,
    });
  }
});
