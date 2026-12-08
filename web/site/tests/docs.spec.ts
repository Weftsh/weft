// The docs at /docs (PRD: "docs stay at /docs"; decision 0104): the guides in docs/ rendered as they are written,
// every link in them leading somewhere real on weft.sh or in the repository, and each served as Markdown too.
import { existsSync } from "node:fs";
import { expect, test } from "@playwright/test";
import { PAGES } from "../src/content";

const ROOT = new URL("../../../", import.meta.url);
const REPO = "https://github.com/weftsh/weft/blob/main/";
const GUIDES = [
  { page: PAGES.guide.path, file: "docs/guide.md", markdown: "/docs/guide.md" },
  { page: PAGES.selfHosting.path, file: "docs/self-hosting.md", markdown: "/docs/self-hosting.md" },
];

for (const guide of GUIDES) {
  test(`${guide.page} renders ${guide.file}, and every link in it leads somewhere real`, async ({ page, request }) => {
    await page.goto(guide.page);
    const title = (await request.get(guide.markdown).then((r) => r.text())).split("\n")[0]?.replace(/^# /, "");
    await expect(page.locator("article h1")).toHaveText(title ?? "");
    const hrefs = await page
      .locator("article a")
      .evaluateAll((links) => links.map((a) => a.getAttribute("href") ?? ""));
    expect(hrefs.length).toBeGreaterThan(0);
    for (const href of hrefs) {
      const [path = "", id] = href.split("#");
      if (href.startsWith(REPO)) {
        expect(
          existsSync(new URL(href.slice(REPO.length).split("#")[0] ?? "", ROOT)),
          `${href}: not in the repository`,
        ).toBe(true);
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
  });

  test(`${guide.page} lists each of its sections, and each list item goes to one`, async ({ page }) => {
    await page.goto(guide.page);
    const sections = await page.locator("article h2").evaluateAll((hs) => hs.map((h) => [h.id, h.textContent]));
    const listed = await page
      .getByRole("navigation", { name: "On this page" })
      .locator("li a")
      .evaluateAll((links) => links.map((a) => [a.getAttribute("href")?.slice(1), a.textContent]));
    expect(listed).toEqual(sections);
  });

  test(`${guide.markdown} is the guide as Markdown, its links where they lead on weft.sh`, async ({ request }) => {
    const markdown = await (await request.get(guide.markdown)).text();
    const targets = [...markdown.matchAll(/\]\(([^)\s]+)\)/g)].map((m) => m[1] ?? "");
    expect(targets.length).toBeGreaterThan(0);
    for (const target of targets) expect(target, target).toMatch(/^(\/|#|https:\/\/)/);
  });
}

test("/docs starts a reader hosted or on their own server, and leads to every guide", async ({ page, request }) => {
  await page.goto(PAGES.docs.path);
  await expect(page.locator("#quick-start")).toBeVisible();
  await expect(page.locator("main code")).toContainText("self-host.sh | sudo bash");
  for (const href of await page
    .locator("main li a")
    .evaluateAll((links) => links.map((a) => a.getAttribute("href") ?? ""))) {
    expect((await request.get(href)).ok(), href).toBe(true);
  }
  await expect(page.getByRole("navigation", { name: "Main" }).getByRole("link", { name: "Docs" })).toHaveAttribute(
    "aria-current",
    "page",
  );
  await page.goto(PAGES.guide.path);
  await expect(page.getByRole("navigation", { name: "Main" }).getByRole("link", { name: "Docs" })).toHaveAttribute(
    "aria-current",
    "page",
  );
});
