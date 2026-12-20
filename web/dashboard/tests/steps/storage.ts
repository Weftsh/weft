// Steps for specs/features/dashboard/storage.feature: the team's own bucket on the Servers page, against the S3
// stand-in (tools/e2e/s3.mjs) the browser tests' control plane is pointed at. It knows the bucket `acme-weft`, the
// key `AKIAWEFT`, which may do everything, and `AKIANODELETE`, which may not delete. Each scenario starts with no
// bucket, so what one connects never leaks into the next. The secret is made fresh each run, to look for on the page.

import { randomBytes } from "node:crypto";

import { expect, type APIRequestContext, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { staysShutUntilTyped, startConfirming, typeAndConfirm } from "./confirm.ts";
import {
  advanced,
  asAgent,
  asOperator,
  type Claimed,
  heldByAField,
  MEMORY_MB,
  report,
  reveal,
  S3,
  SERVER,
  SERVER_ADDRESS,
  test,
} from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

interface Status {
  readonly bucket: { readonly bucket: string; readonly prefix: string; readonly access_key_id: string } | null;
}

let secret = "";

const status = async (request: APIRequestContext) => (await asOperator(request, "GET", "/v1/storage")) as Status;

const form = (page: Page) => page.getByRole("form", { name: "Connect a bucket" });

async function fill(page: Page, bucket: string, prefix: string, key: string): Promise<void> {
  await reveal(page, "Connect a bucket");
  await form(page).getByRole("textbox", { name: "Endpoint" }).fill(S3);
  await form(page).getByRole("textbox", { name: "Bucket", exact: true }).fill(bucket);
  await form(page).getByRole("textbox", { name: "Bucket region" }).fill("eu-central-1");
  await advanced(form(page));
  await form(page).getByRole("textbox", { name: "Prefix" }).fill(prefix);
  await form(page).getByRole("textbox", { name: "Access key id" }).fill(key);
  secret = randomBytes(16).toString("hex");
  await form(page).getByLabel("Secret access key").fill(secret);
}

Given("the team has no bucket", async ({ request }) => {
  await asOperator(request, "DELETE", "/v1/storage", undefined, [404]);
});

Given("the team's bucket is {string}", async ({ request }, bucket: string) => {
  secret = randomBytes(16).toString("hex");
  const body = { endpoint: S3, region: "eu-central-1", bucket, access_key_id: "AKIAWEFT", secret_access_key: secret };
  await asOperator(request, "PUT", "/v1/storage", body);
});

When("I connect the bucket {string} with the key {string}", async ({ page }, bucket: string, key: string) => {
  await fill(page, bucket, "weft", key);
  await form(page).getByRole("button", { name: "Connect the bucket" }).click();
  // What the API answered: the notice that it connected, where the form was, or its refusal in the form.
  await expect(page.getByText(/^Connected |^the credentials /)).toBeVisible();
});

When("I start connecting the bucket {string} under {string}", async ({ page }, bucket: string, prefix: string) => {
  await fill(page, bucket, prefix, "AKIAWEFT");
});

When("I open the key's policy", async ({ page }) => {
  await form(page).getByText("The policy the key needs").click();
});

When("I start disconnecting the bucket {string}", async ({ page }, bucket: string) => {
  await startConfirming(page, "Disconnect", bucket);
});

When("I type {string} and disconnect it", async ({ page }, bucket: string) => {
  await typeAndConfirm(page, "Disconnect", bucket);
});

Then("disconnecting stays shut until {string} is typed", async ({ page }, bucket: string) => {
  await staysShutUntilTyped(page, "Disconnect", bucket);
});

Then("the policy reads {string}", async ({ page }, words: string) => {
  await expect(form(page).getByRole("figure")).toContainText(words);
});

Then("the page says servers keep their builds in {string}", async ({ page }, place: string) => {
  await expect(page.getByText(`Servers keep their builds in ${place}`)).toBeVisible();
  await expect(page.getByRole("group", { name: "The team's bucket" })).toContainText(place);
});

Then(
  "the API says the team's bucket is {string} under {string}",
  async ({ request }, bucket: string, prefix: string) => {
    const kept = (await status(request)).bucket;
    expect(kept?.bucket).toBe(bucket);
    expect(kept?.prefix).toBe(prefix);
  },
);

Then("the API says the team has no bucket", async ({ request }) => {
  expect((await status(request)).bucket).toBeNull();
});

Then("the page does not show the bucket's secret", async ({ page }) => {
  await expect(page.getByText(secret)).toHaveCount(0);
  expect(await heldByAField(page, secret)).toBe(false);
});

Then("the secret field is marked secret for a browser agent", async ({ page }) => {
  // The form closed once the bucket connected: the field is the same when it is opened again.
  if ((await form(page).count()) === 0) await reveal(page, "Use another bucket");
  await expect(form(page).getByLabel("Secret access key")).toHaveAttribute("data-agent-secret", /.*/);
});

/** Plays the test server's agent saying, on its claims, why the bucket does not answer it, or that it does. A build
 * waiting for the server is reported built, as `buildEverything` does, so none is left held; the last claim says it. */
async function sayOfTheBucket(request: APIRequestContext, away: string | undefined): Promise<void> {
  const hello = { server: SERVER, memory_mb: MEMORY_MB, address: SERVER_ADDRESS, bucket_away: away };
  for (let built = 1; ; built += 1) {
    const { job } = (await asAgent(request, "/v1/agent/claim", hello)) as { job?: Claimed };
    if (!job) return;
    await report(request, job, { succeeded: true, commit: built.toString(16).padStart(40, "b") });
  }
}

Given("the server says the bucket does not answer it: {string}", async ({ request }, why: string) => {
  await sayOfTheBucket(request, why);
});

When("the server says the bucket answers it again", async ({ request }) => {
  await sayOfTheBucket(request, undefined);
});

const notice = (page: Page) => page.getByRole("group", { name: "Servers the bucket does not answer" });

Then("the bucket's notice says {string}", async ({ page }, words: string) => {
  await expect(notice(page)).toContainText(words);
});

Then("the bucket's notice names the server and {string}", async ({ page }, why: string) => {
  await expect(notice(page).getByRole("listitem")).toHaveCount(1);
  await expect(notice(page).getByRole("listitem")).toContainText(SERVER);
  await expect(notice(page).getByRole("listitem")).toContainText(why);
});

// Steps for the Team page's Storage tab in specs/features/dashboard/storage.feature. The tab draws the Servers page's
// storage section, so the steps that connect, read the policy in the form and disconnect are those above.

Then("the Storage tab is the open one", async ({ page }) => {
  await expect(page).toHaveURL(/\/team\/\?tab=storage$/);
  await expect(page.getByRole("link", { name: "Storage", exact: true })).toHaveAttribute("aria-current", "page");
});

Then(
  "the team's bucket shows the endpoint, the region {string} and the access key {string}",
  async ({ page }, region: string, key: string) => {
    const shown = page.getByRole("group", { name: "The team's bucket" });
    await expect(shown).toContainText(S3);
    await expect(shown).toContainText(region);
    await expect(shown).toContainText(key);
  },
);

Then("the secret field is empty", async ({ page }) => {
  await expect(form(page).getByLabel("Secret access key")).toHaveValue("");
});

const connectedPolicy = (page: Page) =>
  page.getByRole("region", { name: "Storage" }).locator("details").filter({ hasText: "The policy the key needs" });

When("I open the connected bucket's policy", async ({ page }) => {
  await expect(form(page)).toHaveCount(0);
  await connectedPolicy(page).getByText("The policy the key needs").click();
});

Then("the connected bucket's policy reads {string}", async ({ page }, words: string) => {
  await expect(connectedPolicy(page).getByRole("figure")).toContainText(words);
  await expect(connectedPolicy(page).getByRole("list", { name: "Elsewhere" })).toBeVisible();
});
