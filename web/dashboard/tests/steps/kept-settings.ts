// Steps for settings drawn from what the browser kept (specs/features/dashboard/moving-around.feature, decision 0263):
// changed elsewhere since, a choice follows the API's answer, and a form is not there before it.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { projectHref, SERVERS_HREF } from "../../src/links.ts";
import { asOperator, reveal, test } from "./fixtures.ts";
import { asksWho, kept, slowOf, visit } from "./kept.ts";
import { row } from "./servers.ts";

const { Given, When, Then } = createBdd(test);

const choice = (page: Page, mode: string) =>
  page.getByRole("radiogroup", { name: "Autoscaling in Hetzner" }).getByRole("radio", { name: mode, exact: true });

/** Opens `path` afresh, as far as it is drawn before anything has answered. */
async function drawnFromBefore(page: Page, path: string): Promise<void> {
  await page.goto(path);
  await page.reload();
  await asksWho(page);
}

const unanswered = (page: Page) => expect(slowOf(page).letGo, "the API has answered").toBe(false);

Given("I have seen the servers, with autoscaling in hetzner {string}", async ({ page }, mode: string) => {
  await visit(page, SERVERS_HREF);
  await expect(choice(page, mode)).toBeChecked();
  const accounts = async () => JSON.stringify((await kept(page))?.answers["clouds.list {}"] ?? null);
  await expect.poll(accounts).toContain("hetzner");
});

When("autoscaling in hetzner is set to {string} elsewhere", async ({ request }, mode: string) => {
  await asOperator(request, "PUT", "/v1/clouds/hetzner/scaling", { mode });
});

Then(
  "autoscaling in hetzner shows {string} after a reload, before the API has answered",
  async ({ page }, mode: string) => {
    await drawnFromBefore(page, SERVERS_HREF);
    await expect(choice(page, mode)).toBeChecked();
    unanswered(page);
  },
);

Then("autoscaling in hetzner shows {string}", async ({ page }, mode: string) => {
  await expect(choice(page, mode)).toBeChecked();
});

When(
  "I set autoscaling in hetzner to {string}, which the API refuses with {string}",
  async ({ page }, mode: string, message: string) => {
    let refuse = () => {};
    const seen = new Promise<void>((resolve) => (refuse = resolve));
    await page.route("**/v1/clouds/hetzner/scaling", async (route) => {
      await seen;
      await route.fulfill({ status: 500, json: { code: "internal", message } });
    });
    await choice(page, mode).click();
    // Shown from the moment it is made.
    await expect(choice(page, mode)).toBeChecked();
    refuse();
  },
);

When("{string} is set to take {string} elsewhere", async ({ request }, id: string, labels: string) => {
  await asOperator(request, "PUT", `/v1/servers/${id}/labels`, { labels });
});

Then(
  "what {string} takes, opened after a reload, is not there to change before the API has answered",
  async ({ page }, id: string) => {
    await drawnFromBefore(page, SERVERS_HREF);
    await row(page, id)
      .getByRole("button", { name: `Change what ${id} takes` })
      .click();
    await expect(row(page, id).getByText("Asking how it is set now…")).toBeVisible();
    await expect(row(page, id).getByRole("form", { name: `What ${id} takes` })).toHaveCount(0);
    unanswered(page);
  },
);

Then(
  "what {string} takes is there to change, with only {string} chosen",
  async ({ page }, id: string, chosen: string) => {
    const form = row(page, id).getByRole("form", { name: `What ${id} takes` });
    await expect(form.getByRole("checkbox", { name: chosen })).toBeChecked();
    await expect(form.getByRole("checkbox", { checked: true })).toHaveCount(1);
  },
);

Given("I have seen the settings of {string}", async ({ page }, project: string) => {
  await visit(page, projectHref(project, "settings"));
});

When(
  "the production branch of {string} is set to {string} elsewhere",
  async ({ request }, name: string, to: string) => {
    await asOperator(request, "PUT", `/v1/projects/${name}`, { production_branch: to });
  },
);

const branchForm = (page: Page) => page.getByRole("form", { name: "Production branch" });

Then(
  "the production branch of {string}, opened after a reload, is not there to change before the API has answered",
  async ({ page }, name: string) => {
    await drawnFromBefore(page, projectHref(name, "settings"));
    await reveal(page, "Change the production branch");
    const setting = page.getByRole("listitem", { name: "Production branch" });
    await expect(setting.getByText("Asking how it is set now…")).toBeVisible();
    await expect(branchForm(page)).toHaveCount(0);
    unanswered(page);
  },
);

Then("the production branch is there to change, from {string}", async ({ page }, branch: string) => {
  await expect(branchForm(page).getByRole("textbox", { name: "Production branch" })).toHaveValue(branch);
});
