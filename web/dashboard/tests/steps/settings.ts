// Steps for specs/features/dashboard/settings.feature: a project's production branch, its root directory, its own
// build settings and when its apps freeze, set on the page and read back from the API. Each opens from its line on the
// tab first.

import { mkdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { expect, type Page } from "@playwright/test";
import { createBdd, type DataTable } from "playwright-bdd";

import { asOperator, reveal, test } from "./fixtures.ts";

/** Screenshots for visual checks: use tmpdir (Cursor VM artifact dirs fail with EACCES on CI). */
const artifactsDir = () => process.env.WEFT_ARTIFACTS_DIR?.trim() || join(tmpdir(), "weft-dashboard-artifacts");

const { Given, When, Then } = createBdd(test);

const rootOf = async (request: Parameters<typeof asOperator>[0], name: string) =>
  ((await asOperator(request, "GET", `/v1/projects/${name}`)) as { root_directory?: string }).root_directory;

Given(
  "the team has a project {string} from {string} in {string}",
  async ({ request }, name: string, repo: string, root: string) => {
    await asOperator(request, "POST", "/v1/projects", { name, repo, root_directory: root }, [409]);
  },
);

When("I set the root directory to {string}", async ({ page }, root: string) => {
  await reveal(page, "Change the root directory");
  const form = page.getByRole("form", { name: "Root directory" });
  await form.getByRole("textbox", { name: "Root directory" }).fill(root);
  await form.getByRole("button", { name: "Save" }).click();
});

Then("the root directory field holds {string}", async ({ page }, root: string) => {
  await reveal(page, "Change the root directory");
  await expect(page.getByRole("textbox", { name: "Root directory" })).toHaveValue(root);
});

Then("the API says {string} lives in {string}", async ({ request }, name: string, root: string) => {
  expect(await rootOf(request, name)).toBe(root);
});

Then("the API says {string} lives at the repository's root", async ({ request }, name: string) => {
  expect(await rootOf(request, name)).toBeUndefined();
});

When("I set the production branch to {string}", async ({ page }, branch: string) => {
  await reveal(page, "Change the production branch");
  const form = page.getByRole("form", { name: "Production branch" });
  await form.getByRole("textbox", { name: "Production branch" }).fill(branch);
  await form.getByRole("button", { name: "Save" }).click();
});

Then("the API says {string} deploys {string} to production", async ({ request }, name: string, branch: string) => {
  const project = (await asOperator(request, "GET", `/v1/projects/${name}`)) as { production_branch: string };
  expect(project.production_branch).toBe(branch);
});

Then("the deploy form offers the branch {string}", async ({ page }, branch: string) => {
  await reveal(page, "Deploy a branch");
  await expect(page.getByRole("form", { name: "Deploy" }).getByRole("textbox", { name: "Branch" })).toHaveValue(branch);
});

When("I open the production branch and the root directory", async ({ page }) => {
  await reveal(page, "Change the production branch");
  await reveal(page, "Change the root directory");
});

Then("the page's header says {string}", async ({ page }, words: string) => {
  await expect(page.locator("main p").first()).toContainText(words);
});

// When the project's apps freeze: the form under the "Freezes" line, one group of choices per environment.
const freezeForm = async (page: Page) => {
  await reveal(page, "Change when apps freeze");
  return page.getByRole("form", { name: "When apps freeze" });
};

const ENVIRONMENTS: Record<string, string> = { previews: "Previews", production: "Production" };

Then("the line {string} says {string}", async ({ page }, label: string, words: string) => {
  await expect(page.getByRole("listitem", { name: label })).toContainText(words);
});

// In whichever words the time has by then: "just now" is over within five seconds, and does not come back.
Then(
  "the line {string} says {string}, how long ago, and {string}",
  async ({ page }, label: string, before: string, after: string) => {
    const [start, end] = [before, after].map((words) => words.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
    const said = new RegExp(`${start} (just now|[^.]+ ago)\\. ${end}`);
    await expect(page.getByRole("listitem", { name: label })).toHaveText(said);
  },
);

Then("the settings stand under these headings, and nothing else does:", async ({ page }, table: DataTable) => {
  const groups = page.getByRole("region").filter({ has: page.getByRole("heading", { level: 2 }) });
  await expect(groups.getByRole("heading", { level: 2 })).toHaveText(table.raw().map(([heading = ""]) => heading));
  for (const [heading = "", names = ""] of table.raw()) {
    const rows = page.getByRole("region", { name: heading, exact: true }).locator("li[aria-label]");
    const labels = await rows.evaluateAll((all) => all.map((row) => row.getAttribute("aria-label")));
    expect(labels, `the settings under ${heading}`).toEqual(names.split(", "));
  }
});

Then("{string} is the last setting, in a box of its own", async ({ page }, label: string) => {
  await expect(page.getByRole("main").locator("li[aria-label]").last()).toHaveAccessibleName(label);
  const box = page.getByRole("list").filter({ has: page.getByRole("listitem", { name: label, exact: true }) });
  await expect(box.getByRole("listitem")).toHaveCount(1);
});

When("I choose {string} for {word} and save", async ({ page }, choice: string, environment: string) => {
  const form = await freezeForm(page);
  await form.getByRole("radiogroup", { name: ENVIRONMENTS[environment] }).getByRole("radio", { name: choice }).click();
  await form.getByRole("button", { name: "Save" }).click();
});

When("I freeze {word} after {string} idle minutes and save", async ({ page }, environment: string, minutes: string) => {
  const form = await freezeForm(page);
  await form
    .getByRole("radiogroup", { name: ENVIRONMENTS[environment] })
    .getByRole("radio", { name: "Freeze after…" })
    .click();
  await form.getByRole("textbox", { name: `Idle minutes for ${environment}` }).fill(minutes);
  await form.getByRole("button", { name: "Save" }).click();
});

// With production's minutes showing too, so axe reads every control the form has.
When("I open when the project's apps freeze", async ({ page }) => {
  const form = await freezeForm(page);
  await form.getByRole("radiogroup", { name: "Production" }).getByRole("radio", { name: "Freeze after…" }).click();
  await expect(form.getByRole("textbox", { name: "Idle minutes for production" })).toBeVisible();
});

Then(
  "the API says {string} keeps previews {string} and production {string}",
  async ({ request }, name: string, previews: string, production: string) => {
    const project = (await asOperator(request, "GET", `/v1/projects/${name}`)) as {
      freeze?: { previews: string; production: string };
    };
    expect(project.freeze).toMatchObject({ previews, production });
  },
);

// The project's own build settings: one form for the four, under the "Builds with" line.
const buildForm = async (page: Page) => {
  await reveal(page, "Change the build settings");
  return page.getByRole("form", { name: "Build settings" });
};

const buildOf = async (request: Parameters<typeof asOperator>[0], name: string) =>
  ((await asOperator(request, "GET", `/v1/projects/${name}`)) as { build?: Record<string, string> }).build;

When(
  "I set the build command to {string} and the output directory to {string}",
  async ({ page }, command: string, output: string) => {
    const form = await buildForm(page);
    await form.getByRole("textbox", { name: "Build command" }).fill(command);
    await form.getByRole("textbox", { name: "Output directory" }).fill(output);
    await form.getByRole("button", { name: "Save" }).click();
  },
);

When("I clear the build settings", async ({ page }) => {
  const form = await buildForm(page);
  for (const field of await form.getByRole("textbox").all()) await field.fill("");
  await form.getByRole("button", { name: "Save" }).click();
});

When("I open the build settings", async ({ page }) => {
  await expect((await buildForm(page)).getByRole("textbox", { name: "Install command" })).toBeVisible();
});

Then(
  "the API says {string} builds with {string} into {string}",
  async ({ request }, name: string, command: string, output: string) => {
    expect(await buildOf(request, name)).toEqual({ build_command: command, output_directory: output });
  },
);

Then("the API says {string} sets no build settings of its own", async ({ request }, name: string) => {
  expect(await buildOf(request, name)).toBeUndefined();
});

When("I set the Dockerfile path to {string}", async ({ page }, path: string) => {
  const form = await buildForm(page);
  await form.getByRole("radio", { name: "Custom path" }).click();
  await form.getByRole("textbox", { name: "Dockerfile path" }).fill(path);
  await form.getByRole("button", { name: "Save" }).click();
});

When("I switch the Dockerfile setting to native builder", async ({ page }) => {
  const form = await buildForm(page);
  await form.getByRole("radio", { name: "Native builder (skip Dockerfile)" }).click();
  await form.getByRole("button", { name: "Save" }).click();
});

When("I switch the Dockerfile setting to auto-detect", async ({ page }) => {
  const form = await buildForm(page);
  await form.getByRole("radio", { name: "Auto-detect", exact: true }).click();
  await form.getByRole("button", { name: "Save" }).click();
});

Then("the API says {string} uses Dockerfile path {string}", async ({ request }, name: string, path: string) => {
  expect(await buildOf(request, name)).toEqual({ dockerfile_path: path });
});

When("I set the Node version to {string}", async ({ page }, version: string) => {
  const form = await buildForm(page);
  await form.getByRole("radio", { name: "Override" }).click();
  await form.getByRole("textbox", { name: "Node version" }).fill(version);
  await form.getByRole("button", { name: "Save" }).click();
});

When("I switch the Node version to auto-detect", async ({ page }) => {
  const form = await buildForm(page);
  await form.getByRole("radio", { name: "Auto-detect (Node 22 LTS)" }).click();
  await form.getByRole("button", { name: "Save" }).click();
});

Then("the API says {string} uses Node version {string}", async ({ request }, name: string, version: string) => {
  expect(await buildOf(request, name)).toEqual({ node_version: version });
});

When("I turn off branch previews", async ({ page }) => {
  await page.getByRole("button", { name: "Turn off branch previews" }).click();
  await expect(page.getByRole("listitem", { name: "Branch previews" })).toContainText(
    "Off: only main deploys on push.",
  );
});

When("I turn on branch previews", async ({ page }) => {
  await page.getByRole("button", { name: "Turn on branch previews" }).click();
  await expect(page.getByRole("listitem", { name: "Branch previews" })).toContainText(
    "On: every other branch gets a preview on push.",
  );
});

Then("the API says {string} has branch previews on", async ({ request }, name: string) => {
  const project = (await asOperator(request, "GET", `/v1/projects/${name}`)) as {
    branch_previews_enabled?: boolean;
  };
  expect(project.branch_previews_enabled).not.toBe(false);
});

Then("the API says {string} has branch previews off", async ({ request }, name: string) => {
  const project = (await asOperator(request, "GET", `/v1/projects/${name}`)) as {
    branch_previews_enabled?: boolean;
  };
  expect(project.branch_previews_enabled).toBe(false);
});

When("I turn off auto-deploy", async ({ page }) => {
  await page.getByRole("button", { name: "Turn off auto-deploy" }).click();
  await expect(page.getByRole("listitem", { name: "Auto-deploy" })).toContainText(
    "Off: pushes do nothing; deploy a branch or commit by hand.",
  );
});

When("I turn on auto-deploy", async ({ page }) => {
  await page.getByRole("button", { name: "Turn on auto-deploy" }).click();
  await expect(page.getByRole("listitem", { name: "Auto-deploy" })).toContainText(
    "On: GitHub pushes deploy automatically.",
  );
});

Then("the API says {string} has auto-deploy on", async ({ request }, name: string) => {
  const project = (await asOperator(request, "GET", `/v1/projects/${name}`)) as { auto_deploy?: boolean };
  expect(project.auto_deploy).not.toBe(false);
});

Then("the API says {string} has auto-deploy off", async ({ request }, name: string) => {
  const project = (await asOperator(request, "GET", `/v1/projects/${name}`)) as { auto_deploy?: boolean };
  expect(project.auto_deploy).toBe(false);
});

Then("the project header shows {string}", async ({ page }, words: string) => {
  await expect(page.locator("main").getByText(words, { exact: true })).toBeVisible();
});

Then("the page offers {string}", async ({ page }, words: string) => {
  await expect(page.getByRole("button", { name: words })).toBeVisible();
});

Then("auto-deploy off fits desktop and phone widths", async ({ page }) => {
  const dir = artifactsDir();
  mkdirSync(dir, { recursive: true });
  for (const width of [1280, 375] as const) {
    await page.setViewportSize({ width, height: width === 1280 ? 800 : 844 });
    await expect(page.getByRole("listitem", { name: "Auto-deploy" })).toBeVisible();
    await expect(page.getByText("Auto-deploy off", { exact: true })).toBeVisible();
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow, `sideways scroll at ${width}px`).toBeLessThanOrEqual(0);
    await page.screenshot({ path: join(dir, `auto-deploy-off-${width}.png`), fullPage: true });
  }
});

When("I turn on worker-only", async ({ page }) => {
  await page.getByRole("button", { name: "Turn on worker-only" }).click();
  await expect(page.getByRole("listitem", { name: "Worker-only" })).toContainText(
    "On: the next Dockerfile deploy is a background worker with no HTTP PORT.",
  );
});

When("I turn off worker-only", async ({ page }) => {
  await page.getByRole("button", { name: "Turn off worker-only" }).click();
  await expect(page.getByRole("listitem", { name: "Worker-only" })).toContainText(
    "Off: a Dockerfile deploy is a web process that listens on PORT.",
  );
});

Then("the API says {string} has worker-only on", async ({ request }, name: string) => {
  const project = (await asOperator(request, "GET", `/v1/projects/${name}`)) as { worker_only?: boolean };
  expect(project.worker_only).toBe(true);
});

Then("the API says {string} has worker-only off", async ({ request }, name: string) => {
  const project = (await asOperator(request, "GET", `/v1/projects/${name}`)) as { worker_only?: boolean };
  expect(project.worker_only).not.toBe(true);
});

Then("worker-only on fits desktop and phone widths", async ({ page }) => {
  const dir = artifactsDir();
  mkdirSync(dir, { recursive: true });
  for (const width of [1280, 375] as const) {
    await page.setViewportSize({ width, height: width === 1280 ? 800 : 844 });
    await expect(page.getByRole("listitem", { name: "Worker-only" })).toBeVisible();
    await expect(page.getByRole("listitem", { name: "Worker-only" })).toContainText(
      "On: the next Dockerfile deploy is a background worker with no HTTP PORT.",
    );
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow, `sideways scroll at ${width}px`).toBeLessThanOrEqual(0);
    await page.screenshot({ path: join(dir, `worker-only-on-${width}.png`), fullPage: true });
  }
});

Then("the Node version override fits desktop and phone widths", async ({ page }) => {
  for (const width of [1280, 375] as const) {
    await page.setViewportSize({ width, height: width === 1280 ? 800 : 844 });
    const form = await buildForm(page);
    await expect(form.getByRole("group", { name: "Runtime" })).toBeVisible();
    await expect(form.getByRole("radio", { name: "Override" })).toBeChecked();
    const field = form.getByRole("textbox", { name: "Node version" });
    await expect(field).toBeVisible();
    await expect(field).toBeInViewport();
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow, `sideways scroll at ${width}px`).toBeLessThanOrEqual(0);
  }
});
