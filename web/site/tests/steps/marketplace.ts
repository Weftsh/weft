// The marketplace (specs/features/site/marketplace.feature): an index of the held JSON catalog, and each app's plan.

import { expect, type Page } from "@playwright/test";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { marketplaceAppPages } from "../../src/content-marketplace-details";
import type { MarketplaceCatalog } from "../../src/data/marketplace";
import { available } from "../first-available";
import { DESKTOP, PHONE, setsForProduction, Then, When } from "./common";

const catalogPath = fileURLToPath(new URL("../../src/data/marketplace-catalog.json", import.meta.url));
export const catalog = JSON.parse(readFileSync(catalogPath, "utf8")) as MarketplaceCatalog;

const WIDTHS = [1280, 768, 414, 390, 375] as const;

When("a visitor opens the marketplace catalog on a desktop", async ({ page }) => {
  await page.setViewportSize(DESKTOP);
  await page.goto("/marketplace");
});

When("a visitor opens the marketplace catalog on a phone", async ({ page }) => {
  await page.setViewportSize(PHONE);
  await page.goto("/marketplace");
});

Then("the marketplace shows every catalog app from the held JSON, under the need it answers", async ({ page }) => {
  const ids = await page
    .locator("[data-marketplace-app]")
    .evaluateAll((nodes) => nodes.map((n) => (n as HTMLElement).id));
  expect(ids).toEqual(catalog.apps.map((app) => app.id));
  for (const app of catalog.apps) {
    const heading = page.getByRole("heading", { level: 2, name: app.category_label, exact: true });
    const need = page.locator("[data-marketplace-need]").filter({ has: heading });
    await expect(need.locator(`#${app.id}`)).toContainText(app.name);
    await expect(need.locator(`#${app.id}`)).toContainText(app.summary);
  }
});

Then("it says once that none can be installed yet, and gives none a button", async ({ page }) => {
  expect(catalog.apps.filter((app) => app.status === "available")).toEqual([]);
  await expect(page.getByText("None can be installed yet")).toHaveCount(1);
  await expect(page.locator("main").getByText("Coming soon")).toHaveCount(0);
  const actions = "button, [role=button], a.btn, a.cta, a.button-quiet, a.link";
  await expect(page.locator("[data-marketplace-app]").locator(actions)).toHaveCount(0);
});

Then("Postgres is said to be first, with its backups in the visitor's own bucket", async ({ page }) => {
  await expect(page.getByText("Postgres comes first")).toBeVisible();
  await expect(page.locator("#neon")).toContainText("backed up to your own bucket");
  await expect(page.getByRole("img", { name: /Dashed, as planned and not built: a Postgres 16/ })).toBeVisible();
});

/** The list's height, shared out over its apps, the names of their needs included. */
async function heightAnApp(page: Page): Promise<number> {
  const needs = page.locator("[data-marketplace-need]");
  const heights = await needs.evaluateAll((all) => all.map((need) => need.getBoundingClientRect().height));
  expect(heights.length, "the list has needs to measure").toBeGreaterThan(0);
  return heights.reduce((sum, height) => sum + height, 0) / catalog.apps.length;
}

Then("each app takes a line of the list and not a screen of it", async ({ page }) => {
  expect(await heightAnApp(page)).toBeLessThanOrEqual(64);
});

Then("each app takes a few lines of the list and not a screen of it", async ({ page }) => {
  expect(await heightAnApp(page)).toBeLessThanOrEqual(130);
});

const fits = async (page: Page) => {
  for (const width of WIDTHS) {
    await page.setViewportSize({ width, height: 900 });
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow, `overflow at ${width}px`).toBeLessThanOrEqual(0);
  }
};

Then("the marketplace fits without scrolling sideways at 1280, 768, 414, 390 and 375", async ({ page }) => fits(page));

Then("each app's name leads to the plan for it, and is the only link beside it", async ({ page }) => {
  for (const app of catalog.apps) {
    const links = page.locator(`#${app.id} a`);
    await expect(links).toHaveCount(1);
    await expect(links).toHaveText(app.name);
    await expect(links).toHaveAttribute("href", `/marketplace/${app.id}`);
  }
});

/** What a plan says beside its app's name, before anything else on the page. */
const saysItIsAPlan = async (page: Page, name: string) => {
  const head = page.locator("main .hero-head");
  await expect(head.getByRole("heading", { level: 1, name, exact: true })).toBeVisible();
  await expect(head.getByText("It cannot be installed yet")).toBeVisible();
};

Then(
  "the page names {string} and says beside its name that it cannot be installed yet",
  async ({ page }, name: string) => saysItIsAPlan(page, name),
);

Then("it says why to run it on your VPS, what will run there and how it will work", async ({ page }) => {
  for (const name of [
    "Why run it on your VPS",
    "Self-hosted vs. managed",
    "What will run on your server",
    "How it will work on Weft",
  ]) {
    await expect(page.getByRole("heading", { level: 2, name, exact: true })).toBeVisible();
  }
  await expect(page.getByText("postgres:16-alpine")).toBeVisible();
  await expect(page.locator("dd code", { hasText: /^DATABASE_URL$/ })).toBeVisible();
});

Then("it gives no command to install it", async ({ page }) => {
  await expect(page.locator("main")).not.toContainText("weft marketplace provision");
});

Then(
  "it shows how to give a project the Postgres you have, for production, and says what a preview gets",
  async ({ page }) => {
    const today = page.locator("section[aria-labelledby=today-title]");
    await setsForProduction(today.locator("figure.transcript .commands span"));
    await expect(today).toContainText(/previews?.*(a database|one) of (its|their) own/i);
  },
);

Then("the plan fits without scrolling sideways at 1280, 768, 414, 390 and 375", async ({ page }) => fits(page));

When("a visitor opens each catalog app's page", async ({ page }) => {
  for (const { path } of marketplaceAppPages(catalog.apps)) {
    expect((await page.request.get(path)).status(), path).toBe(200);
  }
});

Then("each names its app and says beside its name that it cannot be installed yet", async ({ page }) => {
  for (const app of catalog.apps) {
    await page.goto(`/marketplace/${app.id}`);
    await saysItIsAPlan(page, app.name);
    await expect(page.locator("main")).not.toContainText("weft marketplace provision");
  }
});

Then("each has a title and a description of its own, and the description says it is planned", () => {
  const pages = marketplaceAppPages(catalog.apps);
  expect(new Set(pages.map((p) => p.title)).size).toBe(catalog.apps.length);
  expect(new Set(pages.map((p) => p.description)).size).toBe(catalog.apps.length);
  for (const { path, description } of pages) expect(description, path).toContain("planned for Weft");
});

/** Each app's page in turn, once its name says the page is that app's. */
const onEachAppPage = async (page: Page, check: (app: MarketplaceCatalog["apps"][number]) => Promise<void>) => {
  for (const app of catalog.apps) {
    await page.goto(`/marketplace/${app.id}`);
    await expect(page.getByRole("heading", { level: 1, name: app.name, exact: true })).toBeVisible();
    await check(app);
  }
};

Then("each opens on a drawing that names the app and says it is not built", async ({ page }) => {
  await onEachAppPage(page, async (app) => {
    const drawing = page.locator("main .hero figure").getByRole("img", { name: /Dashed, as planned and not built:/ });
    await expect(drawing, app.id).toBeVisible();
    // Neon's own drawing names what it runs.
    await expect(drawing, app.id).toContainText(app.id === "neon" ? "Postgres 16" : app.name);
  });
});

Then("no drawing gives a sentence of the list of what will run on the server", async ({ page }) => {
  await onEachAppPage(page, async (app) => {
    const drawn = await page.locator("main .hero figure").innerText();
    const listed = await page.locator("dl.mkt-tech dd").allInnerTexts();
    expect(listed.length, app.id).toBe(5);
    for (const sentence of listed) expect(drawn, app.id).not.toContain(sentence);
  });
});

Then("none says {string}, {string} or {string}", async ({ page }, one: string, two: string, three: string) => {
  await onEachAppPage(page, async (app) => {
    const text = await page.locator("main").innerText();
    for (const word of [one, two, three]) expect(text, app.id).not.toMatch(new RegExp(`\\b${word}\\b`));
  });
});

/** What a page says of itself to those who only read that. */
const described = async (page: Page) =>
  (await page.locator('meta[name="description"]').getAttribute("content")) ?? "no description";

Then("it says once that {string} can be installed and that the others are planned", async ({ page }, name: string) => {
  await expect(page.getByText(`${name} can be installed today. The others are planned.`)).toHaveCount(1);
  await expect(page.locator("main").getByText(/can be installed|coming soon/i)).toHaveCount(1);
});

Then(
  "the list's description and its line in llms.txt say so too, and none says that nothing can be installed",
  async ({ page }) => {
    const llms = await (await page.request.get("/llms.txt")).text();
    const line = llms.split("\n").find((each) => each.startsWith("- [Marketplace]"));
    for (const said of [await described(page), line, await page.locator("main").innerText()]) {
      expect(said).toMatch(/Self-Hosted Neon can be installed today\W+(and )?the others are planned/i);
      expect(said).not.toMatch(/none can be installed/i);
    }
  },
);

const neon = catalog.apps.find((app) => app.id === "neon");

Then(
  "the page names {string} and says beside its name that it is available, and the memory it needs free",
  async ({ page }, name: string) => {
    const head = page.locator("main .hero-head");
    await expect(head.getByRole("heading", { level: 1, name, exact: true })).toBeVisible();
    expect(neon?.memory_mb, "the held catalog says what memory it needs").toBeGreaterThan(0);
    await expect(head.getByText(/^Available\b/)).toContainText(
      `a server Weft is installed on, with ${neon?.memory_mb} MB of memory free`,
    );
  },
);

Then("it gives the command that installs it and the one that links it", async ({ page }) => {
  await expect(page.locator("main .hero .commands span")).toHaveText([
    "weft marketplace provision neon <name>",
    "weft marketplace link <name> <project>",
  ]);
});

Then("its drawing is solid, and neither the page nor its description speaks of a plan", async ({ page }) => {
  const drawing = page.locator("main .hero figure svg");
  await expect(drawing).toBeVisible();
  const dashes = await drawing
    .locator("rect, path, circle")
    .evaluateAll((all) => all.map((shape) => getComputedStyle(shape).strokeDasharray));
  expect(new Set(dashes)).toEqual(new Set(["none"]));
  // `textContent` has the drawing's title in it, which `innerText` leaves out.
  const said = [await described(page), (await page.locator("main").textContent()) ?? ""].join(" ");
  expect(said).not.toMatch(/\bplan(s|ned)?\b|dashed|\bwill\b|cannot be installed|are building|runs no database/i);
});

Then(
  "it says that a server which runs apps as plain processes, or under gVisor, takes no service",
  async ({ page }) => {
    await expect(
      page.getByText("A server that runs apps as plain processes, or under gVisor, takes no service."),
    ).toBeVisible();
  },
);

Then("it says that it is Postgres 16 and not Neon's own software", async ({ page }) => {
  await expect(page.getByText("Postgres 16, not Neon's own software")).toBeVisible();
});

Then("it says that it is one server with no copies, backed up when you ask or on a schedule", async ({ page }) => {
  await expect(page.getByText("one server, with no copies, and a backup when you ask or on a schedule")).toBeVisible();
});

Then("it says that a lost server leaves the last dump, without what was written since", async ({ page }) => {
  await expect(
    page.getByText("Lose the server and you have the last dump, without what was written since."),
  ).toBeVisible();
});

Then("{string} set to available with no text for it stops the build, and is named", ({}, id: string) => {
  const apps = catalog.apps.filter((app) => app.id === id);
  expect(apps).toHaveLength(1);
  // What each page is made of as the site is built.
  expect(marketplaceAppPages(apps)).toHaveLength(1);
  expect(() => marketplaceAppPages(apps.map(available))).toThrow(id);
});
