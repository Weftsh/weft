// Steps for specs/features/dashboard/projects-draw.feature: what stands on the Projects page before the servers have
// answered and after, and that nothing on it jumps. The page alone sees the lists a scenario says: the shard's team
// keeps the servers and projects of other features.

import { expect, type Page } from "@playwright/test";
import type { Deployment, Project, Server } from "@weft/sdk";
import { createBdd } from "playwright-bdd";

import { GOOD_SHIFT, layoutShift } from "../layout-shift.ts";
import { test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

const SIZES = [
  { width: 1280, height: 800 },
  { width: 375, height: 844 },
];
const LISTS = { servers: "**/v1/servers", projects: "**/v1/projects" };
type List = keyof typeof LISTS;

const DAY = 86_400_000;

function liveProject(name: string): Project {
  const created_at = Date.now() - DAY;
  const production: Deployment = {
    id: `dep_${name}`,
    branch: "main",
    commit: "a".repeat(40),
    production: true,
    status: "ready",
    url: `https://${name}.weft.test`,
    created_at,
  };
  return {
    id: `prj_${name}`,
    name,
    repo: `acme/${name}`,
    production_branch: "main",
    url: `https://${name}.weft.test`,
    created_at,
    production,
    newest: production,
  };
}

function server(id: string): Server {
  const now = Date.now();
  return { id, agent_version: "0.1.0", status: "online", first_seen: now - DAY, last_seen: now, reserved_mb: 0 };
}

/** The pages whose projects were answered to somebody signed in: the page asks before that too. */
const answeredMember = new WeakSet<Page>();

Given(
  "the dashboard lists {int} live project(s) and {int} server(s)",
  async ({ page }, projects: number, servers: number) => {
    const names = ["shop", "blog", "docs", "mail"].slice(0, projects);
    const answers: Record<List, unknown> = {
      projects: names.map(liveProject),
      servers: Array.from({ length: servers }, (_, i) => server(`srv_${i + 1}`)),
    };
    for (const list of ["projects", "servers"] as const) {
      await page.route(LISTS[list], async (route) => {
        const request = route.request();
        if (request.method() !== "GET") return route.fallback();
        await route.fulfill({ json: answers[list] });
        if (list === "projects" && request.headers()["cookie"]) answeredMember.add(page);
      });
    }
  },
);

Given("octocat skipped the first-run card in this browser", async ({ page }) => {
  await page.goto("/");
  await page.evaluate(() => localStorage.setItem("weft:first-run:skip:octocat", "1"));
});

const title = (page: Page) => page.getByRole("heading", { name: "Projects", level: 1 });
const steps = (page: Page) =>
  page
    .locator("section")
    .filter({ has: page.getByRole("heading", { name: "Get your first app live" }) })
    .getByRole("listitem");

Then("the projects page lists {int} projects", async ({ page }, count: number) => {
  await expect(page.getByRole("list", { name: "Projects" }).getByRole("listitem")).toHaveCount(count);
});

Then(
  "the title and {string} stand above {string} at desktop and phone widths",
  async ({ page }, action: string, card: string) => {
    for (const size of SIZES) {
      await page.setViewportSize(size);
      const under = await page.getByRole("heading", { name: card }).boundingBox();
      for (const above of [title(page), page.getByRole("button", { name: action, exact: true })]) {
        const box = await above.boundingBox();
        expect(box && under && box.y + box.height, `at ${size.width}px`).toBeLessThan(under?.y ?? 0);
      }
    }
  },
);

Then("no step of the first-run card is marked, and none has a button", async ({ page }) => {
  await expect(steps(page)).toHaveCount(4);
  await expect(steps(page).and(page.locator("[aria-current]"))).toHaveCount(0);
  await expect(steps(page).filter({ hasText: "✓" })).toHaveCount(0);
  await expect(steps(page).locator("a, button")).toHaveCount(0);
});

Then("the first-run card is at the step {string}", async ({ page }, step: string) => {
  const current = steps(page).and(page.locator("[aria-current=step]"));
  await expect(current).toHaveCount(1);
  await expect(current).toContainText(step);
  await expect(current.locator("a, button")).toHaveCount(1);
});

Then("the projects have answered, and the page still says they are coming", async ({ page }) => {
  // The first-run card is skipped, so nothing on the page says that the answer is in.
  await expect.poll(() => answeredMember.has(page)).toBe(true);
  await expect(title(page)).toBeVisible();
  await expect(page.getByText("Loading projects…")).toBeVisible();
  await expect(page.getByText("No projects yet")).toHaveCount(0);
  await expect(page.getByRole("form", { name: "New project" })).toHaveCount(0);
});

Then("the {string} form is open", async ({ page }, action: string) => {
  await expect(page.getByRole("button", { name: action, exact: true })).toHaveAttribute("aria-expanded", "true");
  await expect(page.getByRole("form", { name: action, exact: true })).toBeVisible();
});

/** How far the page shifted at each width, opened anew with the answer to `late` held until the rest is drawn. */
async function shiftsWith(page: Page, late: List): Promise<number[]> {
  let letGo = () => {};
  let gate = Promise.resolve();
  await page.route(LISTS[late], async (route) => {
    await gate;
    await route.fallback();
  });
  const shifts: number[] = [];
  for (const size of SIZES) {
    await page.setViewportSize(size);
    // Leaves the page that is open first: it may still be reading, and an answer whose page is left never ends.
    await page.goto("about:blank");
    gate = new Promise((resolve) => (letGo = resolve));
    const first = late === "servers" ? "projects" : "servers";
    const answered = (list: List) => page.waitForResponse(LISTS[list]);
    const others = answered(first);
    await page.goto("/");
    await (await others).finished();
    await expect(title(page)).toBeVisible();
    // What the first answer brings is drawn, and seen by whoever counts the shifts.
    await page.waitForTimeout(500);
    const last = answered(late);
    letGo();
    await (await last).finished();
    await page.waitForLoadState("networkidle");
    shifts.push(await layoutShift(page));
  }
  return shifts;
}

const shifted = new WeakMap<Page, number[]>();

When(
  "I sign in as {string} and open the projects at desktop and phone widths, the {string} coming last",
  async ({ page }, login: string, late: string) => {
    if (late !== "servers" && late !== "projects") throw new Error(`no list is called "${late}"`);
    await page.goto("/");
    await page.getByRole("link", { name: "Continue with GitHub" }).click();
    await page.getByLabel("GitHub login").fill(login);
    await page.getByRole("button", { name: "Sign in" }).click();
    await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
    shifted.set(page, await shiftsWith(page, late));
  },
);

Then("nothing on the page jumped", async ({ page }) => {
  const shifts = shifted.get(page) ?? [];
  expect(shifts).toHaveLength(SIZES.length);
  for (const [i, shift] of shifts.entries()) {
    expect(shift, `layout shift at ${SIZES[i]?.width}px`).toBeLessThanOrEqual(GOOD_SHIFT);
  }
});
