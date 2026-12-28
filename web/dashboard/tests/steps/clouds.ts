// Steps for specs/features/dashboard/clouds.feature: a team's cloud accounts on the Servers page, against the
// Hetzner stand-in (tools/e2e/cloud.mjs) the browser tests' control plane is pointed at. Each scenario starts with
// none, on a control plane of its own, and leaves none (`noClouds`), as the stand-in goes on.

import { randomBytes } from "node:crypto";

import { expect, type APIRequestContext, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { removes } from "../scenario-clouds.ts";
import { staysShutUntilTyped, startConfirming, typeAndConfirm } from "./confirm.ts";
import { advanced, asOperator, heldByAField, reveal, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

interface Cloud {
  readonly provider: string;
  readonly region: string;
  readonly max_servers: number;
  readonly servers: readonly string[];
  readonly scaling: string;
  readonly firewall_tags?: readonly string[];
}

// A token the stand-in takes, fresh each run; one that starts with `bad-` it refuses.
export let token = "";
let newServer = "";

const clouds = async (request: APIRequestContext) => (await asOperator(request, "GET", "/v1/clouds")) as Cloud[];
export const hetzner = async (request: APIRequestContext) =>
  (await clouds(request)).find((c) => c.provider === "hetzner");

export async function connectAs(request: APIRequestContext, region: string): Promise<void> {
  token = randomBytes(16).toString("hex");
  await asOperator(request, "POST", "/v1/clouds", { provider: "hetzner", region, max_servers: "2", token });
  // Its autoscaler off, as the scenarios find it. A pass between the two calls adds no server: `noClouds` sees to that.
  await asOperator(request, "PUT", "/v1/clouds/hetzner/scaling", { mode: "off" });
}

Given("the team has no cloud accounts", async ({ noClouds }) => {
  await noClouds();
});

Given("the team has a Hetzner account in {string}", async ({ request, noClouds }, region: string) => {
  await noClouds();
  await connectAs(request, region);
});

Given(
  "the team has a Hetzner account in {string} with a server in it",
  async ({ request, noClouds }, region: string) => {
    await noClouds();
    await connectAs(request, region);
    newServer = ((await asOperator(request, "POST", "/v1/clouds/hetzner/servers", {})) as { id: string }).id;
  },
);

async function connectDigitalOcean(request: APIRequestContext, region: string): Promise<void> {
  token = randomBytes(16).toString("hex");
  await asOperator(request, "POST", "/v1/clouds", {
    provider: "digitalocean",
    region,
    max_servers: "2",
    token,
  });
  await asOperator(request, "PUT", "/v1/clouds/digitalocean/scaling", { mode: "off" });
}

Given("the team has a DigitalOcean account in {string}", async ({ request, noClouds }, region: string) => {
  await noClouds();
  await connectDigitalOcean(request, region);
});

// Beside the account an earlier step connected, which stays: a name that says too little is told apart only with two.
Given("the team has a DigitalOcean account in {string} too", async ({ request }, region: string) => {
  await connectDigitalOcean(request, region);
});

export const cloudForm = (page: Page) => page.getByRole("form", { name: "Connect a cloud account" });

async function choose(page: Page, provider: string) {
  if (!(await cloudForm(page).isVisible())) {
    await reveal(page, "Add a server");
    await page.getByRole("radio", { name: "Servers Weft makes in your cloud" }).click();
  }
  await cloudForm(page).getByRole("radio", { name: provider }).click();
}

async function connect(page: Page, region: string, max: number, secret: string) {
  await choose(page, "Hetzner");
  const form = cloudForm(page);
  await form.getByRole("textbox", { name: "Region" }).fill(region);
  await advanced(form);
  await form.getByRole("textbox", { name: "Most servers" }).fill(String(max));
  await form.getByRole("textbox", { name: "API token" }).fill(secret);
  await form.getByRole("button", { name: "Connect the account" }).click();
  // What the API answered: the notice that it connected, where the form was, or its refusal in the form.
  await expect(page.getByText(/^Connected /).or(form.getByRole("alert"))).toBeVisible();
}

When("I connect Hetzner in {string} with up to {int} servers", async ({ page }, region: string, max: number) => {
  token = randomBytes(16).toString("hex");
  await connect(page, region, max, token);
});

When("I connect Hetzner in {string} with a token the provider refuses", async ({ page }, region: string) => {
  await connect(page, region, 2, `bad-${randomBytes(8).toString("hex")}`);
});

When("I choose {string} to connect", async ({ page }, provider: string) => {
  await choose(page, provider);
});

// The form's own words, as a screen reader reads them with the field, not the same words elsewhere on the page.
Then("the token field says {string}", async ({ page }, words: string) => {
  const field = cloudForm(page).getByRole("textbox", { name: "API token" });
  await expect(field).toHaveAccessibleDescription(new RegExp(words.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")));
});

Then("the region field suggests {string}", async ({ page }, region: string) => {
  await expect(cloudForm(page).getByRole("textbox", { name: "Region" })).toHaveAttribute("placeholder", region);
});

Then("the cloud form refuses, saying {string}", async ({ page }, words: string) => {
  await expect(cloudForm(page).getByRole("alert")).toContainText(words);
});

Then("the cloud form refuses a token that does not see the server", async ({ page }) => {
  await expect(cloudForm(page).getByRole("alert")).toContainText(`this token does not see ${newServer}`);
});

When("I connect it all the same, leaving those servers", async ({ page }) => {
  await page.getByRole("button", { name: "Connect all the same, leaving those servers" }).click();
  const dialog = page.getByRole("alertdialog");
  await expect(dialog.getByText(/billed by Hetzner until you remove it there/)).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Connect and leave them" })).toBeDisabled();
  await dialog.getByLabel("Type hetzner to confirm").fill("hetzner");
  await dialog.getByRole("button", { name: "Connect and leave them" }).click();
});

export const account = (page: Page, provider: string) =>
  page.getByRole("list", { name: "Cloud accounts" }).getByRole("listitem", { name: provider });

Then("hetzner's account says {string}", async ({ page }, words: string) => {
  await expect(account(page, "hetzner").getByText(words, { exact: true })).toBeVisible();
});

When("I click {string} in hetzner's account", async ({ page }, name: string) => {
  await account(page, "hetzner").getByRole("button", { name }).click();
});

When("I set autoscaling in hetzner to {string}", async ({ page }, mode: string) => {
  await account(page, "hetzner")
    .getByRole("radiogroup", { name: "Autoscaling in Hetzner" })
    .getByRole("radio", { name: mode })
    .click();
});

Then("one choice each is named {string} and {string}", async ({ page }, one: string, other: string) => {
  for (const name of [one, other]) await expect(page.getByRole("radiogroup", { name, exact: true })).toHaveCount(1);
});

When("I make a server in hetzner", async ({ page, request }) => {
  const before = new Set((await hetzner(request))?.servers);
  await page.getByRole("button", { name: "Make a server in hetzner" }).click();
  await expect(page.getByText("It installs Weft as it first boots")).toBeVisible();
  newServer = (await hetzner(request))?.servers.find((id) => !before.has(id)) ?? "";
});

// DELETE /v1/servers/{id} hits while the dialog is open: Destroy must never fire until the id is typed.
let destroyHits = 0;

When("I start destroying the new server", async ({ page }) => {
  destroyHits = 0;
  await page.route(`**/v1/servers/${newServer}`, async (route) => {
    if (route.request().method() === "DELETE") destroyHits += 1;
    await route.continue();
  });
  await startConfirming(page, "Destroy", newServer);
});

When("I type the new server's id and destroy it", async ({ page }) => {
  removes(newServer);
  await typeAndConfirm(page, "Destroy", newServer, "Destroy server");
});

Then("destroying does not call the API yet", async () => {
  expect(destroyHits).toBe(0);
});

Then("the destroy dialog names the impact on apps, the cloud VM and billing", async ({ page }) => {
  const dialog = page.getByRole("alertdialog");
  await expect(dialog.getByText("Hosted apps")).toBeVisible();
  await expect(dialog.getByText("Runs no apps right now.")).toBeVisible();
  await expect(dialog.getByText("Infrastructure")).toBeVisible();
  await expect(dialog.getByText(/permanently deletes the cloud VM/)).toBeVisible();
  await expect(dialog.getByText("Billing")).toBeVisible();
  await expect(dialog.getByText(/goes from \d+ to \d+ servers Weft made/)).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Destroy server" })).toBeDisabled();
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeVisible();
});

Then("Destroy is a danger action, apart from Diagnose, at desktop and phone widths", async ({ page }) => {
  const sizes = [
    { width: 1280, height: 800 },
    { width: 375, height: 844 },
  ];
  for (const size of sizes) {
    await page.setViewportSize(size);
    const row = page.getByRole("list", { name: "Servers" }).getByRole("listitem", { name: newServer });
    await expect(row.getByRole("button", { name: `Destroy ${newServer}` })).toBeVisible();
    await expect(row.getByRole("button", { name: `Diagnose ${newServer}` })).toBeVisible();
    const destroy = row.getByRole("button", { name: `Destroy ${newServer}` });
    const diagnose = row.getByRole("button", { name: `Diagnose ${newServer}` });
    const destroyBox = await destroy.boundingBox();
    const diagnoseBox = await diagnose.boundingBox();
    expect(destroyBox, `Destroy box at ${size.width}px`).toBeTruthy();
    expect(diagnoseBox, `Diagnose box at ${size.width}px`).toBeTruthy();
    // Apart: Destroy sits on its own row on a phone, or past Diagnose on a desktop.
    const apart =
      size.width <= 375
        ? (destroyBox?.y ?? 0) > (diagnoseBox?.y ?? 0) + (diagnoseBox?.height ?? 0) - 1
        : (destroyBox?.x ?? 0) >= (diagnoseBox?.x ?? 0) + (diagnoseBox?.width ?? 0) - 1;
    expect(apart, `Destroy apart from Diagnose at ${size.width}px`).toBe(true);
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow, `sideways scroll at ${size.width}px`).toBeLessThanOrEqual(0);
  }
  await page.setViewportSize({ width: 1280, height: 800 });
});

When("I try to disconnect hetzner", async ({ page }) => {
  await startConfirming(page, "Disconnect", "hetzner");
  const dialog = page.getByRole("alertdialog");
  await dialog.getByLabel("Type hetzner to confirm").fill("hetzner");
  await dialog.getByRole("button", { name: "Disconnect hetzner" }).click();
});

Then("destroying stays shut until the new server's id is typed", async ({ page }) => {
  await staysShutUntilTyped(page, "Destroy", newServer, "Destroy server");
});

Then("the dialog says {string}", async ({ page }, words: string) => {
  await expect(page.getByRole("alertdialog")).toContainText(words);
});

Then("the dialog shows {string} as code, as the API wrote it between backticks", async ({ page }, text: string) => {
  const refusal = page.getByRole("alertdialog").getByRole("alert");
  await expect(refusal.locator("code", { hasText: text })).toBeVisible();
  await expect(refusal).not.toContainText("`");
});

Then("the API lists hetzner in {string} with up to {int} servers", async ({ request }, region: string, max: number) => {
  const account = await hetzner(request);
  expect(account?.region).toBe(region);
  expect(account?.max_servers).toBe(max);
});

Then("the API lists no cloud accounts", async ({ request }) => {
  expect(await clouds(request)).toHaveLength(0);
});

Then("the API says autoscaling in hetzner is {string}", async ({ request }, mode: string) => {
  await expect.poll(async () => (await hetzner(request))?.scaling).toBe(mode);
});

Then("the API lists no servers in hetzner", async ({ request }) => {
  expect((await hetzner(request))?.servers).toEqual([]);
});

Then("I see that the new server was destroyed in hetzner", async ({ page }) => {
  await expect(page.getByText(`Destroyed ${newServer} in hetzner.`)).toBeVisible();
});

Then("the new server is listed as {string}, made in hetzner", async ({ page }, status: string) => {
  const row = page.getByRole("list", { name: "Servers" }).getByRole("listitem", { name: newServer });
  await expect(row).toContainText(status);
  await expect(row).toContainText("Made in");
});

Then("the page does not show the cloud's token", async ({ page }) => {
  await expect(page.getByText(token)).toHaveCount(0);
  expect(await heldByAField(page, token)).toBe(false);
});

Then("the token field is marked secret for a browser agent", async ({ page }) => {
  // The form closed once the account connected: the field is the same when it is opened again.
  if ((await page.getByRole("textbox", { name: "API token" }).count()) === 0) {
    await reveal(page, "Add a server");
    await page.getByRole("radio", { name: "Servers Weft makes in your cloud" }).click();
  }
  await expect(page.getByRole("textbox", { name: "API token" })).toHaveAttribute("data-agent-secret", /.*/);
});

Then(
  "digitalocean's account shows the firewall tags {string} and {string}",
  async ({ page }, first: string, second: string) => {
    const tags = account(page, "digitalocean").getByLabel("DigitalOcean firewall tags");
    await expect(tags).toContainText(
      "Add these tags to DigitalOcean Managed Postgres, Redis/Valkey, or Cloud Firewall trusted sources",
    );
    await expect(tags.getByText(first, { exact: true })).toBeVisible();
    await expect(tags.getByText(second, { exact: true })).toBeVisible();
    await expect(tags.getByRole("button", { name: `Copy DigitalOcean tag ${first}`, exact: true })).toBeVisible();
    await expect(tags.getByRole("button", { name: `Copy DigitalOcean tag ${second}`, exact: true })).toBeVisible();
  },
);

Then("copying each DigitalOcean firewall tag puts it on the clipboard", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  const tags = account(page, "digitalocean").getByLabel("DigitalOcean firewall tags");
  for (const tag of ["weft", "weft-team-team_default"]) {
    await tags.getByRole("button", { name: `Copy DigitalOcean tag ${tag}`, exact: true }).click();
    await expect(tags.getByText("Copied.", { exact: true }).first()).toBeVisible();
    expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(tag);
  }
});

Then(
  "the API lists digitalocean firewall tags {string} and {string}",
  async ({ request }, first: string, second: string) => {
    const cloud = (await clouds(request)).find((c) => c.provider === "digitalocean");
    expect(cloud?.firewall_tags).toEqual([first, second]);
  },
);

// What the API said of the apps that stay, a sentence each. The stand-in's servers never call
// in, so the API says none of its own, and the answer is the API's with this in it; the CLI's scenarios hold what the
// API says.
let stays: readonly string[] = [];

Given("the API says that hetzner is at its limit, and why its apps stay:", async ({ page }, sentences: string) => {
  stays = sentences
    .trim()
    .split("\n")
    .map((sentence) => sentence.trim());
  await page.route("**/v1/clouds", async (route) => {
    if (route.request().method() !== "GET") return route.continue();
    const response = await route.fetch();
    // Before the sign-in it is refused.
    if (!response.ok()) return route.fulfill({ response });
    const [hetzners] = (await response.json()) as Cloud[];
    await route.fulfill({
      response,
      json: [{ ...hetzners, max_servers: 1, headroom: "at-limit", raise_to: 3, stays }],
    });
  });
});

Then("under it is each of those sentences, on a line of its own, with its commands as code", async ({ page }) => {
  expect(stays.length).toBeGreaterThan(1);
  let above = await account(page, "hetzner")
    .getByText("At its limit: Weft adds no servers.", { exact: true })
    .boundingBox();
  for (const sentence of stays) {
    const line = account(page, "hetzner")
      .getByRole("paragraph")
      .filter({ hasText: sentence.replaceAll("`", "") });
    await expect(line).toHaveText(sentence.replaceAll("`", ""));
    await expect(line.locator("code")).toHaveText(sentence.split("`").filter((_, at) => at % 2 === 1));
    const box = await line.boundingBox();
    expect(box?.y ?? 0).toBeGreaterThanOrEqual((above?.y ?? Infinity) + (above?.height ?? 0));
    above = box;
  }
});

Then("the button that raises the limit is at their right at 1280 pixels, and below them at 375", async ({ page }) => {
  const last = account(page, "hetzner")
    .getByRole("paragraph")
    .filter({ hasText: stays.at(-1)?.replaceAll("`", "") });
  const button = account(page, "hetzner").getByRole("button", { name: /^Raise to 3/ });
  const boxes = async (width: number) => {
    await page.setViewportSize({ width, height: 800 });
    const [text, raise] = [await last.boundingBox(), await button.boundingBox()];
    if (!text || !raise) throw new Error(`the sentences or the button are not shown at ${width} pixels`);
    return { text, raise };
  };
  const wide = await boxes(1280);
  expect(wide.raise.x).toBeGreaterThanOrEqual(wide.text.x + wide.text.width);
  const narrow = await boxes(375);
  expect(narrow.raise.y).toBeGreaterThanOrEqual(narrow.text.y + narrow.text.height);
  await page.setViewportSize({ width: 1280, height: 800 });
});
