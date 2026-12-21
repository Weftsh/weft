// Steps for the Networks page (decision 0167): making a network, putting projects in it and taking them out, letting
// its previews reach production and deleting it, each read back from the API, and the ways the list of projects and a
// project's Access tab lead there. A network is found on the page as the region its card names.

import { expect, type APIRequestContext, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { startConfirming, staysShutUntilTyped, typeAndConfirm } from "./confirm.ts";
import { asOperator, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

type NetworkView = {
  readonly name: string;
  readonly projects: readonly string[];
  readonly previews_reach_production: boolean;
};

const card = (page: Page, name: string) => page.getByRole("region", { name, exact: true });

const shown = async (request: APIRequestContext, name: string) =>
  (await asOperator(request, "GET", `/v1/networks/${name}`)) as NetworkView;

Given(
  "the team has a network {string} holding {string} and {string}",
  async ({ request }, name: string, first: string, second: string) => {
    const projects = [first, second];
    await Promise.all(
      projects.map((project) => asOperator(request, "POST", "/v1/projects", { name: project, repo: "acme/x" }, [409])),
    );
    await asOperator(request, "POST", "/v1/networks", { name }, [409]);
    await Promise.all(
      projects.map((project) => asOperator(request, "POST", `/v1/networks/${name}/projects`, { project })),
    );
  },
);

// Once the page has read the networks and the team's projects, so a step after it never races the list.
When("I open the networks signed in as {string}", async ({ page }, login: string) => {
  await page.goto("/networks/");
  await page.getByRole("link", { name: "Continue with GitHub" }).click();
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("heading", { name: "Networks", level: 1 })).toBeVisible();
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
});

When("I make the network {string}", async ({ page }, name: string) => {
  const form = page.getByRole("form", { name: "Make a network" });
  const open = page.getByRole("button", { name: "New network" });
  // Open from the start while the team has none; otherwise "New network" opens it.
  if ((await open.getAttribute("aria-expanded")) !== "true") await open.click();
  await form.getByLabel("Name").fill(name);
  await form.getByRole("button", { name: "Make network" }).click();
  await expect(card(page, name)).toBeVisible();
});

Then("the network {string} says {string}", async ({ page }, name: string, words: string) => {
  await expect(card(page, name)).toContainText(words);
});

When("I put {string} in {string}", async ({ page }, project: string, name: string) => {
  const form = page.getByRole("form", { name: `Put a project in ${name}` });
  await form.getByLabel("Project").selectOption(project);
  await form.getByRole("button", { name: "Put in" }).click();
  const held = page.getByRole("list", { name: `Projects in ${name}` });
  await expect(held.getByRole("link", { name: project, exact: true })).toBeVisible();
});

Then("the API says {string} holds {string}", async ({ request }, name: string, projects: string) => {
  expect((await shown(request, name)).projects.join(", ")).toBe(projects);
});

When("I follow {string}", async ({ page }, words: string) => {
  await page.getByRole("link", { name: words, exact: true }).click();
});

Then("the list of projects leads to the networks", async ({ page }) => {
  const networks = page.getByRole("link", { name: "Networks", exact: true });
  await expect(networks).toHaveAttribute("href", "/networks/");
  await networks.click();
  await expect(page.getByRole("heading", { name: "Networks", level: 1 })).toBeVisible();
});

// Deleting opens a dialog that asks for the network's name, whose own button is marked: see the steps below.
Then("every button that changes {string} at once is marked for a person to confirm", async ({ page }, name: string) => {
  await expect(card(page, name).getByRole("button", { name: "Let previews reach production" })).toBeVisible();
  const marked = await card(page, name)
    .getByRole("button")
    .evaluateAll((all) =>
      all
        .filter((button) => !button.getAttribute("aria-label")?.startsWith("Delete "))
        .map((button) => button.getAttribute("data-agent-confirm") ?? ""),
    );
  // Taking out each of its two projects and its previews, and putting another in where the team has one.
  expect(marked.length).toBeGreaterThanOrEqual(3);
  for (const consequence of marked) expect(consequence).toMatch(/\w/);
});

When("I let the previews of {string} reach production", async ({ page }, name: string) => {
  await card(page, name).getByRole("button", { name: "Let previews reach production" }).click();
  await expect(card(page, name).getByRole("button", { name: "Keep previews to their branch" })).toBeVisible();
});

Then("the API says previews in {string} reach production", async ({ request }, name: string) => {
  expect((await shown(request, name)).previews_reach_production).toBe(true);
});

When("I take {string} out of {string}", async ({ page }, project: string, name: string) => {
  await page.getByRole("button", { name: `Take out ${project} from ${name}` }).click();
  await expect(page.getByRole("button", { name: `Take out ${project} from ${name}` })).toHaveCount(0);
});

When("I start deleting the network {string}", async ({ page }, name: string) => {
  await startConfirming(page, "Delete", name);
});

Then("deleting stays shut until {string} is typed", async ({ page }, name: string) => {
  await staysShutUntilTyped(page, "Delete", name);
});

Then("deleting is marked for a person to confirm", async ({ page }) => {
  const remove = page.getByRole("alertdialog").getByRole("button", { name: /^Delete / });
  await expect(remove).toHaveAttribute("data-agent-confirm", /\w/);
});

When("I type {string} and delete it", async ({ page }, name: string) => {
  await typeAndConfirm(page, "Delete", name);
});

Then("the network {string} is gone from the page", async ({ page }, name: string) => {
  await expect(card(page, name)).toHaveCount(0);
});

Then("the API has no network {string}", async ({ request }, name: string) => {
  const networks = (await asOperator(request, "GET", "/v1/networks")) as readonly NetworkView[];
  expect(networks.map((network) => network.name)).not.toContain(name);
});
