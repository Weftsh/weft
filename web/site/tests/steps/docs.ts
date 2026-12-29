// The docs at /docs (specs/features/site/docs.feature; decision 0104): the guides in docs/ rendered as they are
// written, every link in them leading somewhere real on weft.sh or in the repository, and each served as Markdown.

import { existsSync } from "node:fs";

import { expect } from "@playwright/test";
import type { DataTable } from "playwright-bdd";

import { SITE, STARTER_PUBLIC, STARTER_REPO } from "../../src/content";
import { REPO, ROOT, state, Then } from "./common";

/** The hosted Weft, which the look at the live site after each deploy asks for (.github/deploy/verify-live.sh). */
const HOSTED = "https://app.weft.sh";

Then("its heading is the first line of {string}", async ({ page, request }, markdown: string) => {
  const title = (await request.get(markdown).then((r) => r.text())).split("\n")[0]?.replace(/^# /, "");
  await expect(page.locator("article h1")).toHaveText(title ?? "");
});

Then(
  "every link in it leads to a page or section weft.sh serves, a file the repository has, or the hosted Weft",
  async ({ page, request }) => {
    const hrefs = await page
      .locator("article a")
      .evaluateAll((links) => links.map((a) => a.getAttribute("href") ?? ""));
    expect(hrefs.length).toBeGreaterThan(0);
    for (const href of hrefs) {
      const [path = "", id] = href.split("#");
      if (href.startsWith(REPO)) {
        const file = href.slice(REPO.length).split("#")[0] ?? "";
        expect(existsSync(new URL(file, ROOT)), `${href}: not in the repository`).toBe(true);
        continue;
      }
      // Where the quick start sends a reader to sign in: its first page, and no deeper address, which nothing here holds.
      if (href === HOSTED) continue;
      expect(href.startsWith("/") || href.startsWith("#"), `${href}: a link the site cannot follow`).toBe(true);
      const html =
        path === ""
          ? await page.content()
          : await request.get(path).then(async (r) => {
              expect(r.ok(), `${href}: ${r.status()}`).toBe(true);
              return r.text();
            });
      if (id) expect(html, `${href}: no such section`).toContain(`id="${id}"`);
    }
  },
);

Then('"On this page" lists every section, in order, each linked to its heading', async ({ page }) => {
  const sections = await page.locator("article h2").evaluateAll((hs) => hs.map((h) => [h.id, h.textContent]));
  expect(sections.length, "a page with sections").toBeGreaterThan(0);
  const listed = await page
    .getByRole("navigation", { name: "On this page" })
    .locator("li a")
    .evaluateAll((links) => links.map((a) => [a.getAttribute("href")?.slice(1), a.textContent]));
  expect(listed).toEqual(sections);
});

Then("every link in it is to weft.sh, to a section of it, or to another site over HTTPS", () => {
  const targets = [...state.read.matchAll(/\]\(([^)\s]+)\)/g)].map((m) => m[1] ?? "");
  expect(targets.length).toBeGreaterThan(0);
  for (const target of targets) expect(target, target).toMatch(/^(\/|#|https:\/\/)/);
});

Then("the quick start is there, with the command that self-hosts", async ({ page }) => {
  await expect(page.locator("#quick-start")).toBeVisible();
  await expect(page.locator("main code")).toContainText("self-host.sh | sudo bash");
});

Then("every guide it lists is served", async ({ page, request }) => {
  const hrefs = await page.locator("main li a").evaluateAll((links) => links.map((a) => a.getAttribute("href") ?? ""));
  expect(hrefs.length).toBeGreaterThan(0);
  for (const href of hrefs) expect((await request.get(href)).ok(), href).toBe(true);
});

Then("{string} is the page the main navigation marks", async ({ page }, name: string) => {
  await expect(page.getByRole("navigation", { name: "Main" }).getByRole("link", { name })).toHaveAttribute(
    "aria-current",
    "page",
  );
});

Then("{string} is the first guide it lists, at {string}", async ({ page }, name: string, href: string) => {
  const first = page.getByRole("region", { name: "Guides" }).getByRole("listitem").first().getByRole("link");
  await expect(first).toHaveText(name);
  await expect(first).toHaveAttribute("href", href);
});

Then(
  "{string} of each way leads to that way's section of the quick start:",
  async ({ page }, link: string, ways: DataTable) => {
    for (const { way = "", section = "" } of ways.hashes()) {
      await page.goto("/docs");
      await page.getByRole("article", { name: way, exact: true }).getByRole("link", { name: link }).click();
      await expect(page).toHaveURL(/\/docs\/quick-start#/);
      // The heading the address names: none once its section is renamed, and the link then leads to the page's top.
      await expect(page.locator("article h2:target"), `${way}: no such section`).toHaveText(section);
    }
  },
);

Then("{string} in its first lines leads to {string}", async ({ page }, name: string, href: string) => {
  const link = page.locator("article h1 + p").getByRole("link", { name, exact: true });
  await expect(link).toHaveAttribute("href", href);
});

// The guide is Markdown and cannot read the flag that /starter follows, so the day it is set this names the file to change.
Then(
  "it says the starter is not public yet, and links to it nowhere, only until anyone can open it",
  async ({ page }) => {
    const guide = page.locator("article");
    const why = `docs/quick-start.md and STARTER_PUBLIC (${STARTER_PUBLIC}) say different things about the starter`;
    if (STARTER_PUBLIC) {
      await expect(guide, why).not.toContainText("not public");
    } else {
      await expect(guide, why).toContainText("is not public yet");
      await expect(guide.locator(`a[href^="${STARTER_REPO}"]`), why).toHaveCount(0);
    }
  },
);

Then("the first link under {string} is to {string}", ({}, heading: string, path: string) => {
  const section = state.read.split(`\n## ${heading}\n`)[1] ?? "";
  expect(/\]\(([^)\s]+)\)/.exec(section)?.[1]).toBe(`${SITE.url}${path}`);
});
