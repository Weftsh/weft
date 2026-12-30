// Steps for specs/features/dashboard/onboarding.feature: sign-in promise, first-run checklist, repo picker
// prefill, first-deploy build output and live URL Copy/Open, at phone and desktop widths in light and dark.

import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { expect, type Page, type Route } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, claim, drawn, report, reveal, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

const BUILT = "out/_next/static";

Given("onboarding guidance is fresh", async ({ page }) => {
  // Other scenarios may have skipped or dismissed in this browser; first-run keys are per login.
  await page.goto("/");
  await page.evaluate(() => {
    for (const key of Object.keys(localStorage)) {
      if (key.startsWith("weft:first-run:") || key.startsWith("weft:worth-next:")) localStorage.removeItem(key);
    }
  });
});

// For a cold first-run screen, whatever the scenario itself has made: the page alone sees empty lists (the API still
// answers with what is there).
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

// Real checklist progression needs no live production in the team (first-run hides once any is live).
Given("the team has no projects for onboarding", async ({ request }) => {
  const projects = (await asOperator(request, "GET", "/v1/projects")) as { name: string }[];
  for (const project of projects) {
    await asOperator(request, "DELETE", `/v1/projects/${encodeURIComponent(project.name)}`, undefined, [404]);
  }
});

// The sign-in picture's file has a name made by the build, so it is found there by the picture's own label.
async function pictureCode(page: Page, answer: (route: Route) => Promise<void>): Promise<void> {
  const files = readdirSync(BUILT, { recursive: true, encoding: "utf8" }).filter(
    (name) => name.endsWith(".js") && readFileSync(join(BUILT, name), "utf8").includes("How a first deploy looks"),
  );
  expect(files, "the build's file with the sign-in picture").not.toEqual([]);
  for (const name of files) await page.route(`**/_next/static/${name}`, answer);
}

export const picture = (page: Page) => page.getByRole("complementary", { name: "How a first deploy looks" });

/** What a page asked for once its picture was refused: the refusals, and the errors it reported. */
const refusals = new WeakMap<Page, { refused: number; reported: string[] }>();

Given("the code of the sign-in picture does not load", async ({ page }) => {
  const seen = { refused: 0, reported: [] as string[] };
  refusals.set(page, seen);
  page.on("request", (request) => {
    if (request.url().endsWith("/v1/client-errors")) seen.reported.push(request.postData() ?? "");
  });
  await pictureCode(page, async (route) => {
    await route.abort("connectionrefused");
    seen.refused += 1;
  });
});

Then("the sign-in screen says nothing of its missing picture", async ({ page }) => {
  const seen = refusals.get(page);
  await expect.poll(() => seen?.refused, "the picture's code was asked for and refused").toBeGreaterThan(0);
  await page.evaluate(() => new Promise((done) => setTimeout(done, 200))); // an error is reported just after it
  await expect(picture(page)).toHaveCount(0);
  await expect(page.getByRole("main").locator('[role="alert"], [aria-busy="true"]')).toHaveCount(0);
  await expect(page.getByRole("link", { name: "Continue with GitHub" })).toBeVisible();
  expect(seen?.reported, "errors the page reported").toEqual([]);
});

/** The dashboard at `at`, whose sign-in picture comes only once the rest is drawn. */
export async function staysAsThePictureComes(page: Page, at: string): Promise<void> {
  // The page's height too: one that grows past the window gets a scrollbar, which moves everything.
  const places = async () => ({
    title: await page.getByRole("heading", { level: 1 }).boundingBox(),
    button: await page.getByRole("link", { name: "Continue with GitHub" }).boundingBox(),
    height: await page.evaluate(() => document.documentElement.scrollHeight),
  });
  for (const width of [320, 375, 1280]) {
    await page.setViewportSize({ width, height: 400 });
    let bring = () => {};
    const held = new Promise<void>((done) => (bring = done));
    await pictureCode(page, async (route) => held.then(() => route.fallback()));
    await page.goto(at, { waitUntil: "commit" });
    await expect(page.getByRole("link", { name: "Continue with GitHub" })).toBeVisible();
    await expect(picture(page)).toHaveCount(0);
    // Only at the hosted Weft has the line on the demo its room before it is known that there is one.
    if (at === "/") await expect(page.getByRole("link", { name: "Look around the demo" })).toBeVisible();
    const before = await places();
    bring();
    await expect(picture(page)).toBeVisible();
    expect(await places(), `at ${width}px`).toEqual(before);
    await page.unrouteAll();
  }
}

When(
  "the code of the sign-in picture comes late, nothing on the sign-in screen moves at 320, 375 and 1280",
  async ({ page }) => staysAsThePictureComes(page, "/"),
);

When("I reload the dashboard", async ({ page }) => {
  await page.goto("/");
  await drawn(page);
});

When("I reload the project page", async ({ page }) => {
  await page.reload();
  await drawn(page);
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

const worthNext = (page: Page) =>
  page.locator("section").filter({ has: page.getByRole("heading", { name: "Worth doing next", exact: true }) });

Then("worth doing next lists {string}", async ({ page }, titles: string) => {
  // Each a link: a line that cannot be pressed is not one of them.
  await expect(worthNext(page).getByRole("listitem").getByRole("link")).toHaveText(titles.split(", "));
  await expect(worthNext(page).getByRole("listitem")).toHaveCount(titles.split(", ").length);
});

Then(
  "under worth doing next, {string} leads to the {string} tab of {string}",
  async ({ page }, title: string, tab: string, project: string) => {
    await page.goto("/");
    await worthNext(page).getByRole("link", { name: title, exact: true }).click();
    await expect(page.getByRole("heading", { name: project, level: 1 })).toBeVisible();
    await expect(page.getByRole("link", { name: tab, exact: true })).toHaveAttribute("aria-current", "page");
  },
);

Then("under worth doing next, {string} leads to the team's members", async ({ page }, title: string) => {
  await page.goto("/");
  await worthNext(page).getByRole("link", { name: title, exact: true }).click();
  await expect(page.getByRole("link", { name: "Members", exact: true })).toHaveAttribute("aria-current", "page");
});

Given("production of {string} freezes after {int} idle minutes", async ({ request }, name: string, minutes: number) => {
  await asOperator(request, "PUT", `/v1/projects/${name}`, { freeze_production: String(minutes) });
});

Given("{string} runs only a worker", async ({ request }, name: string) => {
  await asOperator(request, "PUT", `/v1/projects/${name}`, { worker_only: "on" });
});

// What it runs is in the build's report, as a server's agent says it, so the page reads it from the control plane.
Given(
  "{string} was built from {string} as static files with no functions",
  async ({ request }, name: string, branch: string) => {
    await asOperator(request, "POST", `/v1/projects/${name}/deployments`, { branch });
    const job = await claim(request);
    if (!job) throw new Error("no build was waiting");
    await report(request, job, { succeeded: true, commit: "f".repeat(40), running: { site: { kind: "files" } } });
  },
);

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
      await expect(option.locator("[data-repo-name]")).toHaveText(name);
      await expect(option.locator("[data-repo-owner]")).toHaveText(`${owner}/`);
      // Contiguous owner/name remains in the option's text and title (for hasText, screen readers, hover).
      await expect(option).toContainText(full);
      await expect(option).toHaveAttribute("title", full);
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

// WEF-83: each row must be a full-width left path / right badges line, never centred in the listbox.
const PICKER_WIDTHS = [375, 390, 414, 768, 1280] as const;
const EDGE_SLACK_PX = 24;

Then(
  "every repository picker row spans the listbox with path left and badges right at 375, 390, 414, 768 and 1280",
  async ({ page }) => {
    await reveal(page, "New project");
    const list = page.getByRole("listbox", { name: "Repositories Weft can read" });
    await expect(list.getByRole("option").first()).toBeVisible();
    for (const width of PICKER_WIDTHS) {
      await page.setViewportSize({ width, height: 800 });
      await expect(list.getByRole("option").first()).toBeVisible();
      const layouts = await list.getByRole("option").evaluateAll((nodes) =>
        nodes.map((el) => {
          const style = getComputedStyle(el);
          const listEl = el.closest('[role="listbox"]')!;
          const listBox = listEl.getBoundingClientRect();
          const rowBox = el.getBoundingClientRect();
          const pathBox = el.querySelector("[data-repo-path]")!.getBoundingClientRect();
          const badgesBox = el.querySelector("[data-repo-badges]")!.getBoundingClientRect();
          const listStyle = getComputedStyle(listEl);
          const padLeft = Number.parseFloat(listStyle.paddingLeft) || 0;
          const padRight = Number.parseFloat(listStyle.paddingRight) || 0;
          return {
            textAlign: style.textAlign,
            justifyContent: style.justifyContent,
            display: style.display,
            rowWidth: rowBox.width,
            listInnerWidth: listBox.width - padLeft - padRight,
            pathLeft: pathBox.left - listBox.left,
            badgesRight: listBox.right - badgesBox.right,
            pathNotCentered: pathBox.left < listBox.left + listBox.width / 3,
          };
        }),
      );
      expect(layouts.length, `no options at ${width}px`).toBeGreaterThan(0);
      for (const [i, layout] of layouts.entries()) {
        const where = `option ${i} at ${width}px`;
        expect(layout.display, `${where} display`).toMatch(/^flex$/);
        expect(layout.textAlign, `${where} text-align`).toBe("left");
        expect(layout.justifyContent, `${where} justify`).toBe("space-between");
        // Row spans the listbox's content box (scrollbar may shave a few px).
        expect(layout.rowWidth, `${where} full width`).toBeGreaterThan(layout.listInnerWidth - 8);
        expect(layout.pathLeft, `${where} path flush-left`).toBeLessThanOrEqual(EDGE_SLACK_PX);
        expect(layout.badgesRight, `${where} badges flush-right`).toBeLessThanOrEqual(EDGE_SLACK_PX);
        expect(layout.pathNotCentered, `${where} path must not be centred`).toBe(true);
      }
    }
  },
);

Then("the repository picker fits without sideways scroll at 375, 390, 414, 768 and 1280", async ({ page }) => {
  await reveal(page, "New project");
  const list = page.getByRole("listbox", { name: "Repositories Weft can read" });
  await expect(list).toBeVisible();
  for (const width of PICKER_WIDTHS) {
    await page.setViewportSize({ width, height: 800 });
    const overflow = await list.evaluate((el) => ({
      list: el.scrollWidth - el.clientWidth,
      page: document.documentElement.scrollWidth - document.documentElement.clientWidth,
    }));
    expect(overflow.list, `listbox scrollWidth at ${width}px`).toBeLessThanOrEqual(0);
    expect(overflow.page, `page scrollWidth at ${width}px`).toBeLessThanOrEqual(0);
  }
});

// `whoami` as this control plane answers it, but for the domain: an older one says none, and another has its own.
async function saysDomain(page: Page, domain: string | undefined): Promise<void> {
  await page.route("**/v1/me", async (route) => {
    const response = await route.fetch();
    if (!response.ok()) return route.fulfill({ response });
    const { apps_domain: own, ...me } = (await response.json()) as Record<string, unknown>;
    expect(own, "the test control plane's own domain").toBe("weft.localhost");
    await route.fulfill({ response, json: domain ? { ...me, apps_domain: domain } : me });
  });
}

Given("the control plane does not say the domain apps answer under", async ({ page }) => saysDomain(page, undefined));

Given("the control plane says apps answer under {string}", async ({ page }, domain: string) =>
  saysDomain(page, domain),
);

When("I name the new project {string}", async ({ page }, name: string) => {
  await reveal(page, "New project");
  await page.getByLabel("Name", { exact: true }).fill(name);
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

export async function noSideways(page: import("@playwright/test").Page, widths: readonly number[]) {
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
