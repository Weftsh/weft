// Weft is open code, source-available under FSL-1.1-ALv2 (specs/features/site/pages.feature, "Weft is open code, and
// nothing calls it open source"): what weft.sh says, and the repository's copy, never call it open source.

import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { expect } from "@playwright/test";

import { PAGES } from "../../src/content";
import { MARKDOWN, PATHS, ROOT, served, Then } from "./common";

/**
 * "Open source" / "open-source" in any case or spacing. Weft is source-available under FSL-1.1-ALv2, not OSI open
 * source, so its copy says "open code" instead.
 */
const OPEN_SOURCE = /open[\s\u00a0-]+source/i;

Then(
  "nothing weft.sh says, in its pages, its meta tags or the Markdown it serves, calls Weft open source",
  async ({ page, request }) => {
    expect(
      served.map((s) => s.path),
      "every page and every Markdown file was read",
    ).toEqual([...PATHS, ...MARKDOWN]);
    const said = [...served];
    for (const path of PATHS) {
      await page.goto(path);
      const metas = await page
        .locator("meta[content], img[alt]")
        .evaluateAll((all) => all.map((el) => el.getAttribute("content") ?? el.getAttribute("alt") ?? ""));
      said.push({ path: `${path} (title and meta)`, text: [await page.title(), ...metas].join("\n") });
    }
    for (const path of MARKDOWN) said.push({ path, text: await (await request.get(path)).text() });
    for (const { path, text } of said) {
      expect(
        text.match(OPEN_SOURCE) ?? [],
        `${path}: calls Weft open source; say "open code" (source-available, FSL-1.1-ALv2)`,
      ).toEqual([]);
    }
  },
);

/** The repository's copy that people and agents read: the site's words, the README, the guides, the skill, the working guide. */
const COPY_DIRS = ["web/site/src", "web/dashboard/src", "docs", "skills"];
const COPY_FILES = ["README.md", "CONTRIBUTING.md", "CLAUDE.md", "ROADMAP.md"];
const COPY_EXT = /\.(ts|tsx|astro|mjs|js|md|txt|json|svg)$/;

function copyFiles(dir: string): string[] {
  const out: string[] = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = join(dir, entry.name);
    if (entry.isDirectory()) out.push(...copyFiles(full));
    else if (COPY_EXT.test(entry.name)) out.push(full);
  }
  return out;
}

Then("no copy in the repository that weft.sh or its readers see calls Weft open source", () => {
  const root = fileURLToPath(ROOT);
  const files = [
    ...COPY_FILES.map((f) => join(root, f)).filter((f) => existsSync(f)),
    ...COPY_DIRS.flatMap((d) => copyFiles(join(root, d))),
  ];
  expect(files.length, "the repository's copy was found").toBeGreaterThan(COPY_FILES.length);
  for (const must of ["web/site/src/content.ts", "web/site/src/pages/llms.txt.ts", "README.md"]) {
    expect(files, `${must} is checked`).toContain(join(root, must));
  }
  for (const file of files) {
    const text = readFileSync(file, "utf8");
    const hits = text
      .split("\n")
      .map((line, i) => (new RegExp(OPEN_SOURCE.source, "i").test(line) ? `${i + 1}: ${line.trim()}` : ""))
      .filter(Boolean);
    expect(
      hits,
      `${file.slice(root.length)}: calls Weft open source; say "open code" (source-available, FSL-1.1-ALv2)`,
    ).toEqual([]);
  }
});

Then("the home page's description and badge, and llms.txt, call Weft open code", async ({ page, request }) => {
  expect(PAGES.home.description).toMatch(/\bopen code\b/i);
  await page.goto("/");
  await expect(page.locator(".eyebrow")).toContainText(/open code/i);
  expect(await (await request.get("/llms.txt")).text()).toMatch(/\bopen code\b/i);
});
