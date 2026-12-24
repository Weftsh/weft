// Steps for specs/features/dashboard/advanced.feature: a form shows what it cannot do without, and keeps what has a
// working default under a closed "Advanced" that says what it comes to.

import { expect, type Locator, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { advanced, reveal, test } from "./fixtures.ts";

const { When, Then } = createBdd(test);

const DESKTOP = { width: 1280, height: 800 };
const PHONE = { width: 375, height: 844 };

const summary = (page: Page) => page.locator("summary", { hasText: /^Advanced:/ });

/** The fields a person sees in `form` before opening anything, each by its label and nothing else. */
async function asksFor(form: Locator, labels: readonly string[]): Promise<void> {
  for (const label of labels) await expect(form.getByLabel(label, { exact: true })).toBeVisible();
  const shown = form.locator("input:not([type=hidden]):visible, select:visible, textarea:visible");
  await expect(shown).toHaveCount(labels.length);
  await expect(form.locator("details").filter({ has: summary(form.page()) })).not.toHaveAttribute("open", "");
}

When("I open the new project form", async ({ page }) => {
  await reveal(page, "New project");
});

When("I open the deploy form", async ({ page }) => {
  await reveal(page, "Deploy a branch");
});

Then(
  "the form {string} asks for {string} and {string}, and keeps the rest under {string}",
  async ({ page }, name: string, first: string, second: string, _advanced: string) => {
    await asksFor(page.getByRole("form", { name }), [first, second]);
  },
);

Then(
  "the form {string} asks for {string}, and keeps the rest under {string}",
  async ({ page }, name: string, field: string, _advanced: string) => {
    await asksFor(page.getByRole("form", { name }), [field]);
  },
);

Then("its {string} says {string}", async ({ page }, _advanced: string, text: string) => {
  await expect(summary(page)).toContainText(text);
});

Then("the line that opens {string} is big enough for a thumb", async ({ page }, _advanced: string) => {
  // On a phone its words may take two lines, which are tall enough whatever one line is.
  for (const size of [DESKTOP, PHONE]) {
    await page.setViewportSize(size);
    const line = await summary(page).boundingBox();
    expect(line?.height, `pixels to tap at ${size.width}px`).toBeGreaterThanOrEqual(24);
  }
});

When("I open its {string}", async ({ page }, _advanced: string) => {
  await advanced(
    page
      .locator("form")
      .filter({ has: summary(page) })
      .first(),
  );
});

When(
  "I make a project {string} from {string} in {string}, deploying {string} to production",
  async ({ page }, name: string, repo: string, root: string, branch: string) => {
    await reveal(page, "New project");
    const form = page.getByRole("form", { name: "New project" });
    await form.getByLabel("Name").fill(name);
    await form.getByLabel("GitHub repository").fill(repo);
    await advanced(form);
    await form.getByRole("textbox", { name: "Root directory" }).fill(root);
    await form.getByRole("textbox", { name: "Production branch" }).fill(branch);
    await form.getByRole("button", { name: "Deploy", exact: true }).click();
  },
);
