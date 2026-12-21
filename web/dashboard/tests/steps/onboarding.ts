// Steps for specs/features/dashboard/onboarding.feature: sign-in promise, first-run checklist, repo picker
// prefill, first-deploy build output and live URL Copy/Open, at phone and desktop widths in light and dark.

import { expect } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, reveal, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

Given("onboarding guidance is fresh", async ({ page }) => {
  // Other scenarios may have skipped or dismissed in this browser; first-run keys are per login.
  await page.goto("/");
  await page.evaluate(() => {
    for (const key of Object.keys(localStorage)) {
      if (key.startsWith("weft:first-run:") || key.startsWith("weft:worth-next:")) localStorage.removeItem(key);
    }
  });
});

// The shard's team keeps servers and live projects from other features: for a cold first-run screen, the page
// alone sees empty lists (the API is unchanged for the rest of the run).
Given("the dashboard lists no servers or projects", async ({ page }) => {
  await page.route("**/v1/servers", async (route) => {
    if (route.request().method() === "GET") {
      await route.fulfill({ status: 200, contentType: "application/json", body: "[]" });
      return;
    }
    await route.continue();
  });
  await page.route("**/v1/projects", async (route) => {
    if (route.request().method() === "GET") {
      await route.fulfill({ status: 200, contentType: "application/json", body: "[]" });
      return;
    }
    await route.continue();
  });
});

// Real checklist progression needs no live production left on the shared team (first-run hides once any is live).
Given("the team has no projects for onboarding", async ({ request }) => {
  const projects = (await asOperator(request, "GET", "/v1/projects")) as { name: string }[];
  for (const project of projects) {
    await asOperator(request, "DELETE", `/v1/projects/${encodeURIComponent(project.name)}`, undefined, [404]);
  }
});

When("I reload the dashboard", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
});

When("I reload the project page", async ({ page }) => {
  await page.reload();
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
});

Then("the {string} form is closed", async ({ page }, action: string) => {
  await expect(page.getByRole("button", { name: action, exact: true })).toHaveAttribute("aria-expanded", "false");
});

Then("nothing offers a cold empty project form first", async ({ page }) => {
  await expect(page.getByRole("form", { name: "New project", exact: true })).toHaveCount(0);
  await expect(page.getByRole("heading", { name: "Get your first app live", exact: true })).toBeVisible();
});

When("I skip first-run onboarding", async ({ page }) => {
  await expect(page.getByRole("heading", { name: "Get your first app live", exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Skip for now", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Get your first app live", exact: true })).toHaveCount(0);
});

When("I dismiss worth doing next", async ({ page }) => {
  await page.getByRole("button", { name: "Dismiss", exact: true }).click();
});

When("I pick the repository {string} on the new project form", async ({ page }, repo: string) => {
  await reveal(page, "New project");
  await page
    .getByRole("listbox", { name: "Repositories Weft can read" })
    .getByRole("option", { name: new RegExp(repo) })
    .click();
});

// Space-separated repository names under one account, as the GitHub App stand-in's install form takes them.
When(
  "I install Weft's GitHub App on {string}'s repositories {string} from the new project form",
  async ({ page }, account: string, repositories: string) => {
    await reveal(page, "New project");
    const install = page
      .getByRole("link", { name: "Install Weft's GitHub App" })
      .or(page.getByRole("link", { name: "Install it on more" }));
    await install.click();
    await page.getByLabel("Account").fill(account);
    await page.getByLabel("Private repositories, by name, separated by spaces").fill(repositories);
    await page.getByRole("button", { name: "Install" }).click();
    // A User installation can only be connected by that account (decision 0045).
    await page.getByLabel("GitHub login").fill(account);
    await page.getByRole("button", { name: "Sign in" }).click();
    await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
  },
);

Then(
  "the repository picker shows distinguishable names {string}, {string} and {string} for owner {string}",
  async ({ page }, first: string, second: string, third: string, owner: string) => {
    await reveal(page, "New project");
    const list = page.getByRole("listbox", { name: "Repositories Weft can read" });
    await page.setViewportSize({ width: 375, height: 800 });
    for (const name of [first, second, third]) {
      const full = `${owner}/${name}`;
      const option = list.getByRole("option", { name: full });
      await expect(option).toBeVisible();
      const nameEl = option.locator("[data-repo-name]");
      await expect(nameEl).toHaveText(name);
      // The leaf name must not ellipsize: the old single-line owner/repo+badges layout clipped every
      // admin-remix/mes-* to the same admin-remix/mes-… string.
      const clipped = await nameEl.evaluate((el) => el.scrollWidth - el.clientWidth);
      expect(clipped, `${full} name clipped at 375px`).toBeLessThanOrEqual(0);
      await expect(option.locator("[data-repo-owner]")).toHaveText(`${owner}/`);
      // Contiguous owner/name remains in the option's text (for hasText steps and screen readers).
      await expect(option).toContainText(full);
    }
    const names = await list.getByRole("option").evaluateAll((nodes) =>
      nodes.map((n) => {
        const ownerEl = n.querySelector("[data-repo-owner]");
        const nameEl = n.querySelector("[data-repo-name]");
        return `${ownerEl?.textContent ?? ""}${nameEl?.textContent ?? ""}`;
      }),
    );
    expect(names.filter((label) => label.startsWith(`${owner}/`)).sort()).toEqual(
      [`${owner}/${first}`, `${owner}/${second}`, `${owner}/${third}`].sort(),
    );
  },
);

Then("the repository picker rows are left-aligned at 1280", async ({ page }) => {
  await reveal(page, "New project");
  await page.setViewportSize({ width: 1280, height: 800 });
  const list = page.getByRole("listbox", { name: "Repositories Weft can read" });
  const option = list.getByRole("option").first();
  await expect(option).toBeVisible();
  const layout = await option.evaluate((el) => {
    const style = getComputedStyle(el);
    const listBox = el.closest('[role="listbox"]')!.getBoundingClientRect();
    const nameBox = el.querySelector("[data-repo-name]")!.getBoundingClientRect();
    return {
      textAlign: style.textAlign,
      justifyContent: style.justifyContent,
      nameLeft: nameBox.left - listBox.left,
      listWidth: listBox.width,
    };
  });
  expect(layout.textAlign).toBe("left");
  expect(layout.justifyContent).toBe("space-between");
  // Name sits in the left padding of the row, not centred in the list.
  expect(layout.nameLeft, "repo name should sit near the left edge").toBeLessThan(layout.listWidth / 4);
});

Then("the repository picker fits without sideways scroll at 375 and 1280", async ({ page }) => {
  await reveal(page, "New project");
  await expect(page.getByRole("listbox", { name: "Repositories Weft can read" })).toBeVisible();
  await noSideways(page, [375, 1280]);
});

Then("the project name is {string}", async ({ page }, name: string) => {
  await expect(page.getByLabel("Name", { exact: true })).toHaveValue(name);
});

Then("the project header has Copy URL and Open for production", async ({ page }) => {
  const header = page.getByRole("heading", { level: 1 }).locator("..");
  await expect(header.getByRole("button", { name: "Copy URL · production" })).toBeVisible();
  await expect(header.getByRole("link", { name: "Open · production" })).toBeVisible();
  await expect(header.getByRole("link").filter({ hasText: "↗" })).toBeVisible();
});

When("copying the production URL from the header says so", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  const header = page.getByRole("heading", { level: 1 }).locator("..");
  const href = await header.getByRole("link").filter({ hasText: "↗" }).getAttribute("href");
  expect(href).toBeTruthy();
  await header.getByRole("button", { name: "Copy URL · production" }).click();
  await expect(header.getByRole("status").filter({ hasText: "Copied." })).toBeVisible();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(href);
});

async function noSideways(page: import("@playwright/test").Page, widths: readonly number[]) {
  for (const scheme of ["light", "dark"] as const) {
    await page.emulateMedia({ colorScheme: scheme });
    for (const width of widths) {
      await page.setViewportSize({ width, height: 800 });
      const overflow = await page.evaluate(
        () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
      );
      expect(overflow, `${scheme} at ${width}px`).toBeLessThanOrEqual(0);
    }
  }
}

Then("the sign-in screen fits without sideways scroll at 375 and 1280 in light and dark", async ({ page }) => {
  await expect(page.getByRole("link", { name: "Continue with GitHub" })).toBeVisible();
  await noSideways(page, [375, 1280]);
});

Then("the onboarding surfaces fit without sideways scroll at 375 and 1280 in light and dark", async ({ page }) => {
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  await noSideways(page, [375, 1280]);
});
