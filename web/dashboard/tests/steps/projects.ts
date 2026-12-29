// Steps for specs/features/dashboard/projects.feature: the projects list, what each row says, and making a project.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, reveal, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

const row = (page: Page, name: string) =>
  page
    .getByRole("list", { name: "Projects" })
    .getByRole("listitem")
    .filter({ has: page.getByRole("link", { name, exact: true }) });

Given("{string} is building {string}", async ({ request }, name: string, branch: string) => {
  await asOperator(request, "POST", `/v1/projects/${name}/deployments`, { branch });
});

When("I make a project {string} from {string}", async ({ page }, name: string, repo: string) => {
  await reveal(page, "New project");
  await page.getByLabel("Name").fill(name);
  await page.getByLabel("GitHub repository").fill(repo);
  await page.getByRole("button", { name: "Deploy", exact: true }).click();
});

Then("I am on the project {string}", async ({ page }, name: string) => {
  await expect(page).toHaveURL(new RegExp(`/project/\\?name=${name}$`));
  await expect(page.getByRole("heading", { level: 1, name, exact: true })).toBeVisible();
});

Then("I see the project {string}", async ({ page }, name: string) => {
  const list = page.getByRole("list", { name: "Projects" });
  await expect(list.getByText(name, { exact: true })).toBeVisible();
});

const names = async (request: Parameters<typeof asOperator>[0]) =>
  ((await asOperator(request, "GET", "/v1/projects")) as { name: string }[]).map((p) => p.name);

Then("the API lists the project {string}", async ({ request }, name: string) => {
  expect(await names(request)).toContain(name);
});

Then("the API does not list the project {string}", async ({ request }, name: string) => {
  expect(await names(request)).not.toContain(name);
});

Then("the project {string} says {string}", async ({ page }, name: string, text: string) => {
  await expect(row(page, name)).toContainText(text);
});

// In whichever words the time has by then: "just now" is over within five seconds, which a busy machine takes to show the
// list, and it does not come back.
Then("the project {string} says {string}, and how long ago", async ({ page }, name: string, words: string) => {
  await expect(row(page, name).getByText(words)).toHaveText(/ · (just now|.+ ago)$/);
});

Then("the project {string} leads to the servers", async ({ page }, name: string) => {
  await expect(row(page, name).getByRole("link", { name: "See servers", exact: true })).toHaveAttribute(
    "href",
    "/servers/",
  );
});

Given("the operator took {string} down for {string}", async ({ request }, name: string, reason: string) => {
  await asOperator(request, "POST", `/v1/abuse/takedowns/${name}`, { reason });
});

// Its only link is its name's, which opens it: nothing points at the address that serves nothing now.
Then("the project {string} links to no address", async ({ page }, name: string) => {
  await expect(row(page, name).getByRole("link")).toHaveCount(1);
});

// Its page has loaded (the banner is up): a button counted then is one the page would have shown.
Then("nothing offers to deploy it", async ({ page }) => {
  await expect(page.getByRole("heading", { name: "Deployments", exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: /deploy/i })).toHaveCount(0);
});

// The list reads itself again while a build is under way: nobody reloads the page.
Then("the project {string} no longer says {string}", async ({ page }, name: string, text: string) => {
  await expect(row(page, name)).not.toContainText(text, { timeout: 10_000 });
});

// Weft's GitHub App, as the GitHub stand-in plays it (tools/e2e/github-app.mjs): its install page, then GitHub's
// sign-in, which links the installation to the team and lands back on the dashboard (decision 0045).
When(
  "I install Weft's GitHub App on octocat's own repository {string} from the new project form",
  async ({ page }, repository: string) => {
    await reveal(page, "New project");
    // Fresh install vs already linked: both copy lead to the stand-in's install page.
    const install = page
      .getByRole("link", { name: "Install Weft's GitHub App" })
      .or(page.getByRole("link", { name: "Install it on more" }));
    await install.click();
    await page.getByLabel("Account").fill("octocat");
    await page.getByLabel("Private repositories, by name, separated by spaces").fill(repository);
    await page.getByRole("button", { name: "Install" }).click();
    await page.getByLabel("GitHub login").fill("octocat");
    await page.getByRole("button", { name: "Sign in" }).click();
    await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
  },
);

Then("the new project form offers {string}", async ({ page }, repo: string) => {
  await reveal(page, "New project");
  const list = page.getByRole("listbox", { name: "Repositories Weft can read" });
  // The list fills once the App's answer has come back, which on a slow runner is after the form shows.
  await expect(list.getByRole("option").filter({ hasText: repo })).toHaveCount(1);
  await expect(page.getByRole("link", { name: "Install it on more" })).toBeVisible();
});
