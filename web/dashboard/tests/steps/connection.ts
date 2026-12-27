// Steps for specs/features/dashboard/connection.feature: brief GET retries, no mutation retries, and
// in-memory client-error buffering until the connection recovers.

import { expect, type Page } from "@playwright/test";
import { createBdd, type DataTable } from "playwright-bdd";

import { test } from "./fixtures.ts";

const { Before, Given, When, Then } = createBdd(test);

const DESKTOP = { width: 1280, height: 800 };
const PHONE = { width: 375, height: 844 };

const state = {
  whoamiHits: 0,
  envPuts: 0,
  clientErrorPosts: 0,
  clientErrorAborts: 0,
  whoamiMode: "live" as "live" | "once-503" | "always-down",
  clientErrorsDown: false,
  lastClientError: undefined as { message?: string } | undefined,
};

Before(() => {
  state.whoamiHits = 0;
  state.envPuts = 0;
  state.clientErrorPosts = 0;
  state.clientErrorAborts = 0;
  state.whoamiMode = "live";
  state.clientErrorsDown = false;
  state.lastClientError = undefined;
});

When("the next GET to whoami answers 503 once, then succeeds", async ({ page }) => {
  state.whoamiMode = "once-503";
  state.whoamiHits = 0;
  await page.route("**/v1/me", async (route) => {
    if (route.request().method() !== "GET") {
      await route.continue();
      return;
    }
    state.whoamiHits += 1;
    if (state.whoamiMode === "once-503" && state.whoamiHits === 1) {
      await route.fulfill({
        status: 503,
        contentType: "application/json",
        body: JSON.stringify({ code: "unavailable", message: "restarting" }),
      });
      return;
    }
    await route.continue();
  });
});

When("every GET to whoami fails to connect", async ({ page }) => {
  state.whoamiMode = "always-down";
  await page.route("**/v1/me", async (route) => {
    if (route.request().method() !== "GET") {
      await route.continue();
      return;
    }
    state.whoamiHits += 1;
    await route.abort("connectionrefused");
  });
});

Given("a gateway answers 502, and no word, for the list of servers", async ({ page }) => {
  await page.route("**/v1/servers", (route) => route.fulfill({ status: 502 }));
});

Given("a Wi-Fi's sign-in page comes in place of the list of servers", async ({ page }) => {
  await page.route("**/v1/servers", (route) =>
    route.fulfill({ status: 200, contentType: "text/html", body: "<h1>Sign in to this Wi-Fi</h1>" }),
  );
});

When("posting client errors fails", async ({ page }) => {
  state.clientErrorsDown = true;
  await page.route("**/v1/client-errors", async (route) => {
    state.clientErrorPosts += 1;
    if (state.clientErrorsDown) {
      state.clientErrorAborts += 1;
      await route.abort("connectionrefused");
      return;
    }
    state.lastClientError = route.request().postDataJSON() as { message?: string };
    await route.fulfill({ status: 204 });
  });
});

When("PUTs to set a variable answer 503 once, then would succeed", async ({ page }) => {
  state.envPuts = 0;
  await page.route("**/v1/projects/*/env/*", async (route) => {
    if (route.request().method() !== "PUT") {
      await route.continue();
      return;
    }
    state.envPuts += 1;
    if (state.envPuts === 1) {
      await route.fulfill({
        status: 503,
        contentType: "application/json",
        body: JSON.stringify({ code: "unavailable", message: "restarting" }),
      });
      return;
    }
    await route.continue();
  });
});

When("I sign in with GitHub as {string} while the control plane is unreachable", async ({ page }, login: string) => {
  await page.getByRole("link", { name: "Continue with GitHub" }).click();
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
  // whoami keeps answering 503: the session cookie is set, but the shell shows the connection refusal.
  await expect(page.getByRole("alert").filter({ hasText: /check your connection|restarting/i })).toBeVisible({
    timeout: 15_000,
  });
});

When("whoami and client errors recover", async ({ page }) => {
  state.whoamiMode = "live";
  state.clientErrorsDown = false;
  await page.unroute("**/v1/me");
  // Keep the client-errors route so we can record the flushed post; only stop aborting.
});

When("the browser comes online", async ({ page }) => {
  await page.evaluate(() => window.dispatchEvent(new Event("online")));
});

Then("setting a variable was attempted once", async () => {
  expect(state.envPuts).toBe(1);
});

Then("a client error is waiting to be posted", async () => {
  // report() tried to post, the route aborted, and the payload stayed in memory for a later flush.
  await expect.poll(() => state.clientErrorAborts).toBeGreaterThan(0);
});

Then("the buffered client error was posted to client-errors", async () => {
  await expect.poll(() => state.lastClientError?.message ?? "").not.toEqual("");
  expect(state.lastClientError?.message).toMatch(/restarting|check your connection|did not answer/i);
});

Then("the connection recovery fits desktop and phone widths", async ({ page }) => {
  for (const size of [DESKTOP, PHONE]) {
    await page.setViewportSize(size);
    await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
    await expect(page.getByText("check your connection")).toHaveCount(0);
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow, `at ${size.width}px`).toBeLessThanOrEqual(0);
  }
  await page.setViewportSize(DESKTOP);
});

Then("the refusal fits desktop and phone widths", async ({ page }) => {
  for (const size of [DESKTOP, PHONE]) {
    await page.setViewportSize(size);
    await expect(page.getByRole("alert").filter({ hasText: "did not answer (502)" })).toBeVisible();
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow, `at ${size.width}px`).toBeLessThanOrEqual(0);
  }
  await page.setViewportSize(DESKTOP);
});

Then("the connection failure fits desktop and phone widths", async ({ page }) => {
  for (const size of [DESKTOP, PHONE]) {
    await page.setViewportSize(size);
    await expect(page.getByRole("alert").filter({ hasText: /check your connection|restarting/i })).toBeVisible();
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow, `at ${size.width}px`).toBeLessThanOrEqual(0);
  }
  await page.setViewportSize(DESKTOP);
});

Then("the button that says {string} cannot be pressed again", async ({ page }, words: string) => {
  await expect(page.getByRole("button").filter({ hasText: words })).toHaveAttribute("aria-disabled", "true");
});

const CANNOT = "the database did not answer";

/** Opens `path` with its `read` refused, presses `button` once the API answers again, and sees the page go on. */
async function readAgainInPlace(page: Page, path: string, read: string, button: string): Promise<void> {
  let refused = true;
  const asked = (url: URL) => url.pathname === read;
  await page.route(asked, (route) =>
    refused ? route.fulfill({ status: 500, json: { code: "internal", message: CANNOT } }) : route.fallback(),
  );
  await page.goto(new URL(path, page.url()).href);
  const again = page.getByRole("button", { name: `Try again to read ${button}`, exact: true });
  await expect(again, `${path} offers to read ${button} again`).toBeVisible();
  await expect(page.getByRole("alert").filter({ hasText: CANNOT })).toBeVisible();
  // A page loaded anew would have lost this.
  await page.evaluate(() => (document.body.dataset.same = "yes"));
  // The page's own next read waits, or it could answer before the press.
  await page.clock.pauseAt((await page.evaluate(() => Date.now())) + 1000);
  refused = false;
  await again.click();
  await expect(page.getByText(CANNOT), `${path} once ${button} answered`).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Try again" })).toHaveCount(0);
  await expect(page.locator("body")).toHaveAttribute("data-same", "yes");
  await page.clock.resume();
  await page.unroute(asked);
}

Then(
  "each page whose own read is refused reads it again in place, once asked to:",
  async ({ page }, table: DataTable) => {
    for (const { page: path = "", read = "", button = "" } of table.hashes()) {
      await readAgainInPlace(page, path, read, button);
    }
  },
);
