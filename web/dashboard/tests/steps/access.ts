// Steps for specs/features/dashboard/access.feature: a project's Access tab, who its previews let in, production's
// sign-in, and share links. Who may open previews and the share links open from their rows first.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { startConfirming, typeAndConfirm } from "./confirm.ts";
import { advanced, asOperator, reveal, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

interface AccessView {
  readonly allowed: readonly string[];
  readonly protect_production: boolean;
}

const access = async (request: Parameters<typeof asOperator>[0], name: string) =>
  (await asOperator(request, "GET", `/v1/projects/${name}/access`)) as AccessView;

Given("the team has a project {string} that lets in {string}", async ({ request }, name: string, who: string) => {
  await asOperator(request, "POST", "/v1/projects", { name, repo: "acme/gate" }, [409]);
  await asOperator(request, "POST", `/v1/projects/${name}/access/allow`, { who });
});

When("I let in {string}", async ({ page }, who: string) => {
  await reveal(page, "Change who may open previews");
  const form = page.getByRole("form", { name: "Let someone in" });
  await form.getByRole("textbox", { name: "Who" }).fill(who);
  await form.getByRole("button", { name: "Let in" }).click();
});

When("I stop letting in {string}", async ({ page }, who: string) => {
  await reveal(page, "Change who may open previews");
  await startConfirming(page, "Stop letting in", who);
  await typeAndConfirm(page, "Stop letting in", who);
});

When("I press {string}", async ({ page }, name: string) => {
  if (name === "Turn share links off") {
    await startConfirming(page, "Turn share links off", "share-links", "Turn share links off");
    await typeAndConfirm(page, "Turn share links off", "share-links", "Turn share links off");
    return;
  }
  await page.getByRole("button", { name, exact: true }).click();
});

const SHARE_LINKS = "Manage share links";

When("I make a share link for {string} lasting {string} days", async ({ page }, branch: string, days: string) => {
  await reveal(page, SHARE_LINKS);
  const form = page.getByRole("form", { name: "Make a share link" });
  await form.getByRole("textbox", { name: "Branch" }).fill(branch);
  await advanced(form);
  await form.getByRole("textbox", { name: "Days" }).fill(days);
  await form.getByRole("button", { name: "Make a link" }).click();
});

Then("the page no longer lists {string}", async ({ page }, who: string) => {
  await expect(page.getByRole("list", { name: "Let in" }).getByText(who, { exact: true })).toHaveCount(0);
});

Then("the API lets {string} into {string}", async ({ request }, who: string, name: string) => {
  expect((await access(request, name)).allowed).toContain(who);
});

Then("the API does not let {string} into {string}", async ({ request }, who: string, name: string) => {
  expect((await access(request, name)).allowed).not.toContain(who);
});

Then("the button {string} is marked for a person to confirm", async ({ page }, name: string) => {
  await expect(page.getByRole("button", { name, exact: true })).toHaveAttribute("data-agent-confirm", /\w/);
});

Then("the API says Cloudflare is in front of {string}", async ({ request }, name: string) => {
  const view = (await asOperator(request, "GET", `/v1/projects/${name}/firewall`)) as { readonly cloudflare?: boolean };
  expect(view.cloudflare).toBe(true);
});

Then("the page no longer says {string}", async ({ page }, words: string) => {
  await expect(page.getByText(words)).toHaveCount(0);
});

Then("the API says production of {string} asks for sign-in", async ({ request }, name: string) => {
  expect((await access(request, name)).protect_production).toBe(true);
});

Then("the link opens the preview of {string} of {string}", async ({ page }, branch: string, name: string) => {
  const text = await page.getByRole("form", { name: "Make a share link" }).locator("pre").innerText();
  const url = new URL(text.trim());
  // Scoped free hosts are `<branch>--<project>-<scope>.…` (decision 0195); unscoped `<branch>--<project>.…` is left for
  // older fixtures. Either form is the preview of this branch and project.
  const label = `${branch.replaceAll("/", "-")}--${name}`;
  expect(url.hostname.startsWith(`${label}.`) || url.hostname.startsWith(`${label}-`), url.hostname).toBe(true);
  expect(url.pathname).toBe("/.weft/share");
  expect(url.searchParams.get("link")).toMatch(/^[0-9a-f]+\.[0-9a-f]+$/);
});

// Each share link the project made (decision 0186), listed under the form by its branch, never by the link itself.

Given("{string} has a share link for {string}", async ({ request }, name: string, branch: string) => {
  await asOperator(request, "POST", `/v1/projects/${name}/share`, { branch });
});

const MOST_SHARE_LINKS = 750;

Given("{string} has all the share links it may have", async ({ request }, name: string) => {
  const one = () => asOperator(request, "POST", `/v1/projects/${name}/share`, { branch: "feature/cart" }, [409]);
  for (let made = 0; made < MOST_SHARE_LINKS; made += 50) await Promise.all(Array.from({ length: 50 }, one));
});

/** On how many lines the first time in the page's refusals is drawn; 0 while there is none. */
const linesOfTime = (page: Page) =>
  page.getByRole("alert").evaluateAll((alerts) => {
    const texts = document.createTreeWalker(alerts[0] ?? document.createElement("p"), NodeFilter.SHOW_TEXT);
    while (texts.nextNode()) {
      const found = /\d{4}-\d{2}-\d{2}[T ]\S+( UTC)?/.exec(texts.currentNode.textContent ?? "");
      if (!found) continue;
      const range = document.createRange();
      range.setStart(texts.currentNode, found.index);
      range.setEnd(texts.currentNode, found.index + found[0].length);
      return new Set([...range.getClientRects()].map((rect) => Math.round(rect.top))).size;
    }
    return 0;
  });

Then(
  "the refusal says {string} a time to the minute, on one line at every width of a phone",
  async ({ page }, words: string) => {
    const refusal = page.getByRole("alert").filter({ hasText: words });
    await expect(refusal).toContainText(new RegExp(`${words} \\d{4}-\\d{2}-\\d{2} \\d{2}:\\d{2} UTC\\.`));
    for (let width = 320; width <= 430; width += 5) {
      await page.setViewportSize({ width, height: 844 });
      expect(await linesOfTime(page), `lines of the time at ${width}px`).toBe(1);
    }
  },
);

const linkRow = (page: Page, branch: string) =>
  page
    .getByRole("list", { name: "Share links" })
    .getByRole("listitem")
    .filter({ hasText: `${branch} · ` });

Then("the share link for {string} says {string}", async ({ page }, branch: string, words: string) => {
  await reveal(page, SHARE_LINKS);
  await expect(linkRow(page, branch)).toContainText(words);
});

When("I revoke the share link for {string}, typing its id", async ({ page }, branch: string) => {
  await reveal(page, SHARE_LINKS);
  const id = /\bshl_\w+/.exec(await linkRow(page, branch).innerText())?.[0];
  expect(id, `the share link for ${branch} shows its id`).toBeDefined();
  await startConfirming(page, "Revoke", id ?? "");
  await typeAndConfirm(page, "Revoke", id ?? "");
});

Then("the page no longer shows the link it made", async ({ page }) => {
  await expect(page.getByRole("form", { name: "Make a share link" }).locator("pre")).toHaveCount(0);
});

Then(
  "the API says the share link for {string} of {string} was revoked by {string}, and not the one for {string}",
  async ({ request }, branch: string, name: string, by: string, other: string) => {
    const { links } = (await asOperator(request, "GET", `/v1/projects/${name}/share-links`)) as {
      readonly links: readonly { readonly branch: string; readonly revoked_by?: string }[];
    };
    expect(links.find((link) => link.branch === branch)?.revoked_by).toBe(by);
    const kept = links.find((link) => link.branch === other);
    expect(kept, `${name} lists the link for ${other}`).toBeDefined();
    expect(kept?.revoked_by).toBeUndefined();
  },
);

// The firewall's two rows (decision 0056): its addresses and its rate limit, each opened from its row first.

interface FirewallView {
  readonly rules: readonly { readonly range: string; readonly action: string }[];
  readonly rate_limit?: { readonly requests: number; readonly per_seconds: number };
}

const firewall = async (request: Parameters<typeof asOperator>[0], name: string) =>
  (await asOperator(request, "GET", `/v1/projects/${name}/firewall`)) as FirewallView;

const ADDRESSES = "Change which addresses reach it";
const RATE_LIMIT = "Change the rate limit";

Given(
  "{string} blocks {string} and lets in {string}",
  async ({ request }, name: string, blocked: string, allowed: string) => {
    await asOperator(request, "POST", `/v1/projects/${name}/firewall/block`, { range: blocked });
    await asOperator(request, "POST", `/v1/projects/${name}/firewall/allow`, { range: allowed });
  },
);

const addRule = async (page: Page, range: string, button: string) => {
  await reveal(page, ADDRESSES);
  const form = page.getByRole("form", { name: "Add a firewall rule" });
  await form.getByRole("textbox", { name: "Address or range" }).fill(range);
  await form.getByRole("button", { name: button, exact: true }).click();
};

When("I block {string}", async ({ page }, range: string) => addRule(page, range, "Block"));

When("I let in {string} alone", async ({ page }, range: string) => addRule(page, range, "Let in"));

When("I take away the rule for {string}", async ({ page }, range: string) => {
  await reveal(page, ADDRESSES);
  await page.getByRole("button", { name: `Take away the rule for ${range}` }).click();
});

When(
  "I hold each address to {string} requests in {string} seconds",
  async ({ page }, requests: string, per: string) => {
    await reveal(page, RATE_LIMIT);
    const form = page.getByRole("form", { name: "Set the rate limit" });
    await form.getByRole("textbox", { name: "Requests" }).fill(requests);
    await form.getByRole("textbox", { name: "In seconds" }).fill(per);
    await form.getByRole("button", { name: "Set the limit" }).click();
  },
);

When("I turn the rate limit off", async ({ page }) => {
  await reveal(page, RATE_LIMIT);
  await page.getByRole("button", { name: "Turn it off" }).click();
});

When("I open the firewall's addresses and its rate limit", async ({ page }) => {
  await reveal(page, ADDRESSES);
  await reveal(page, RATE_LIMIT);
  await expect(page.getByRole("list", { name: "Firewall rules" })).toBeVisible();
});

Then("the buttons that change the firewall are marked for a person to confirm", async ({ page }) => {
  await reveal(page, ADDRESSES);
  await reveal(page, RATE_LIMIT);
  for (const name of ["Block", "Let in", "Set the limit"]) {
    await expect(page.getByRole("button", { name, exact: true })).toHaveAttribute("data-agent-confirm", /\w/);
  }
});

Then("the API's firewall of {string} lets in {string}", async ({ request }, name: string, range: string) => {
  expect((await firewall(request, name)).rules).toContainEqual({ range, action: "allow" });
});

Then(
  "the API's firewall of {string} holds each address to {int} requests in {int} seconds",
  async ({ request }, name: string, requests: number, per: number) => {
    expect((await firewall(request, name)).rate_limit).toEqual({ requests, per_seconds: per });
  },
);
