// Steps for specs/features/dashboard/webhooks.feature: the Team page's Webhooks tab. Adding an endpoint shows its
// signing secret once; the list and the API afterwards hold the address and its events, and no secret.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { onScreen, startConfirming } from "./confirm.ts";
import { asOperator, reveal, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

interface Hook {
  readonly url: string;
  readonly events: readonly string[];
}

When("I add the webhook {string} for {string}", async ({ page }, url: string, events: string) => {
  await reveal(page, "Add an endpoint");
  const form = page.getByRole("form", { name: "Add a webhook" });
  await form.getByLabel("URL").fill(url);
  for (const event of events.split(",")) {
    await form.getByRole("checkbox", { name: event.trim() }).check();
  }
  await form.getByRole("button", { name: "Add endpoint" }).click();
  // As a person, it waits for the page's answer: the form closes once the API has the endpoint. A step after it that
  // adds another would begin in this form, and lose it as it closes.
  await expect(form).toHaveCount(0);
});

Then("I see a signing secret shown once", async ({ page }) => {
  const note = page.getByRole("status").filter({ hasText: "shown once" });
  await expect(note).toBeVisible();
  await expect(note).toContainText(/whsec_/);
});

Then("the webhooks list has {string} for {string} with no secret", async ({ page }, url: string, event: string) => {
  const row = rowOf(page, url);
  await expect(row).toContainText(event);
  await expect(row).not.toContainText("whsec_");
  await expect(row).not.toContainText("shown once");
});

Then("the API lists {string} for {string} with no secret", async ({ request }, url: string, event: string) => {
  const hooks = (await asOperator(request, "GET", "/v1/hooks")) as Hook[];
  const found = hooks.find((hook) => hook.url === url);
  expect(found?.events).toContain(event);
  expect(JSON.stringify(found)).not.toMatch(/secret|whsec_/);
});

// What an endpoint answered is what it chose to say; a scenario's delivery never leaves for one, so the page is told.
Given("every delivery failed, saying {string}", async ({ page }, reason: string) => {
  const at = Date.now();
  const failed = {
    id: 1,
    event: "deploy.succeeded",
    msg_id: "msg_1",
    status: "failed",
    tries: 1,
    last_error: reason,
    created_at: at,
    due: at,
  };
  await page.route(/\/v1\/hooks\/[^/]+\/deliveries$/, (route) => route.fulfill({ json: [failed] }));
});

// A thousand deliveries would have to wait for it first: the page is told what the API answers once they do.
Given("the webhook {string} left an event out {int} hours ago", async ({ page }, url: string, hours: number) => {
  const left_out_at = Date.now() - hours * 3_600_000;
  await page.route(/\/v1\/hooks$/, async (route) => {
    if (route.request().method() !== "GET") return route.fallback();
    const response = await route.fetch();
    // Asked before anybody has signed in, it is refused.
    if (!response.ok()) return route.fulfill({ response });
    const hooks = (await response.json()) as Hook[];
    await route.fulfill({ response, json: hooks.map((hook) => (hook.url === url ? { ...hook, left_out_at } : hook)) });
  });
});

// Longer than a next step takes to begin: one that does not wait for this add then finds its form still open.
Given("the first webhook I add is slow to be answered", async ({ page }) => {
  let first = true;
  await page.route(/\/v1\/hooks$/, async (route) => {
    if (first && route.request().method() === "POST") {
      first = false;
      await new Promise((resolve) => setTimeout(resolve, 500));
    }
    await route.fallback();
  });
});

const rowOf = (page: Page, url: string) =>
  page.getByRole("list", { name: "Webhooks" }).getByRole("listitem").filter({ hasText: url });

Then("the webhook {string} says {string}", async ({ page }, url: string, words: string) => {
  await expect(rowOf(page, url)).toContainText(words);
  await expect(rowOf(page, url).getByText("hours ago")).toHaveAttribute("title", /, \d{4}, \d+:\d\d [AP]M$/);
});

Then("the webhook {string} says nothing was left out", async ({ page }, url: string) => {
  await expect(rowOf(page, url)).toBeVisible();
  await expect(rowOf(page, url)).not.toContainText("left out");
});

When("I open the deliveries of {string}", async ({ page }, url: string) => {
  await page.getByRole("button", { name: `Show deliveries for ${url}`, exact: true }).click();
});

/** An address with nowhere to break it, but anywhere; as webhooks.feature adds it. */
const LONG_HOOK = "https://hooks.example.com/wh_0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";

Then("the one-time secret and Remove confirm do not scroll sideways at 375px or 390px", async ({ page }) => {
  const secret = page.getByRole("status").filter({ hasText: "shown once" });
  await expect(secret).toContainText(LONG_HOOK);
  const overflow = (el: Element) => el.scrollWidth - el.clientWidth;

  for (const width of [375, 390]) {
    await page.setViewportSize({ width, height: 844 });
    const [inPage, inCard] = [page.locator("html"), secret.locator("figure")];
    expect(await inPage.evaluate(overflow), `the page scrolls sideways at ${width}px`).toBeLessThanOrEqual(0);
    expect(await inCard.evaluate(overflow), `the secret scrolls sideways at ${width}px`).toBeLessThanOrEqual(0);
  }

  await startConfirming(page, "Remove", LONG_HOOK);
  await expect(page.getByRole("alertdialog")).toContainText(LONG_HOOK);
  for (const width of [375, 390]) {
    await page.setViewportSize({ width, height: 844 });
    await expect.poll(() => onScreen(page), { message: `the dialog at ${width}px` }).toBe(true);
  }
});
