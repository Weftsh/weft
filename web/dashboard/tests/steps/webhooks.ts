// Steps for specs/features/dashboard/webhooks.feature: the Team page's Webhooks tab. Adding an endpoint shows its
// signing secret once; the list and the API afterwards hold the address and its events, and no secret.

import { expect } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, reveal, test } from "./fixtures.ts";

const { When, Then } = createBdd(test);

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
});

Then("I see a signing secret shown once", async ({ page }) => {
  const note = page.getByRole("status").filter({ hasText: "shown once" });
  await expect(note).toBeVisible();
  await expect(note).toContainText(/whsec_/);
});

Then("the webhooks list has {string} for {string} with no secret", async ({ page }, url: string, event: string) => {
  const row = page.getByRole("list", { name: "Webhooks" }).getByRole("listitem").filter({ hasText: url });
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

/** Long unbroken URL used by the overflow scenario; keep in sync with webhooks.feature. */
const LONG_HOOK =
  "https://hooks.example.com/weft/very/long/path/that/should/wrap/at/mobile/widths/without/overflowing-the-dialog-or-page";

Then("the one-time secret and Remove confirm do not scroll sideways at 375px or 390px", async ({ page }) => {
  const secret = page.getByRole("status").filter({ hasText: "shown once" });
  await expect(secret).toContainText(LONG_HOOK);

  for (const width of [375, 390] as const) {
    await page.setViewportSize({ width, height: 844 });
    await expect(secret).toBeVisible();
    const secretOverflow = await page.evaluate(
      () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
    );
    expect(secretOverflow, `secret sideways scroll at ${width}px`).toBeLessThanOrEqual(0);
  }

  await page.getByRole("button", { name: `Remove ${LONG_HOOK}` }).click();
  const dialog = page.getByRole("alertdialog");
  await expect(dialog).toBeVisible();
  await expect(dialog).toContainText(LONG_HOOK);

  for (const width of [375, 390] as const) {
    await page.setViewportSize({ width, height: 844 });
    await expect(dialog).toBeVisible();
    const dialogOverflow = await page.evaluate(
      () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
    );
    expect(dialogOverflow, `Confirm sideways scroll at ${width}px`).toBeLessThanOrEqual(0);
    const box = await dialog.boundingBox();
    expect(box, `Confirm box at ${width}px`).not.toBeNull();
    expect(box!.width, `Confirm wider than viewport at ${width}px`).toBeLessThanOrEqual(width);
  }
});
