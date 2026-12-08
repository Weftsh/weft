// The docs at /docs (specs/features/site/docs.feature; decision 0104): the guides in docs/ rendered as they are
// written, every link in them leading somewhere real on weft.sh or in the repository, and each served as Markdown.

import { existsSync } from "node:fs";

import { expect } from "@playwright/test";

import { REPO, ROOT, state, Then } from "./common";

Then("its heading is the first line of {string}", async ({ page, request }, markdown: string) => {
  const title = (await request.get(markdown).then((r) => r.text())).split("\n")[0]?.replace(/^# /, "");
  await expect(page.locator("article h1")).toHaveText(title ?? "");
});

Then(
  "every link in it leads to a page or section weft.sh serves, or to a file the repository has",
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
