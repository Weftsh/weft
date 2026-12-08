// The marketing site's promises (PRD, "Marketing site"), in a real browser against the built pages.
import { existsSync, readFileSync } from "node:fs";
import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";
import { CTA_EVENT, CTA_LABEL, EXPERIMENTS, NO_CARD, PAGES, SHARE_IMAGE, SITE } from "../src/content";

const PATHS = Object.values(PAGES).map((page) => page.path);
const PHONE = { width: 390, height: 844 };

type Recorded = { event: string; properties: Record<string, string> };
const recorded = (page: Page) => page.evaluate(() => (window.weftEvents ?? []) as Recorded[]);

test("every page has its own title and description, short enough to show whole in a search", () => {
  const pages = Object.values(PAGES);
  expect(new Set(pages.map((p) => p.title)).size).toBe(pages.length);
  expect(new Set(pages.map((p) => p.description)).size).toBe(pages.length);
  for (const { path, title, description } of pages) {
    expect(title.length, `${path}: title`).toBeLessThanOrEqual(65);
    expect(description.length, `${path}: description`).toBeGreaterThanOrEqual(70);
    expect(description.length, `${path}: description`).toBeLessThanOrEqual(160);
  }
});

test("llms.txt says what Weft is, and every doc it links is served, platform.json's schema at its $id", async ({
  request,
}) => {
  const llms = await request.get("/llms.txt");
  expect(llms.ok()).toBe(true);
  const text = await llms.text();
  expect(text.startsWith("# Weft Deploy\n\n> ")).toBe(true);
  const links = [...text.matchAll(/\]\((https:\/\/weft\.sh[^)]*)\)/g)].map((m) => m[1].replace(SITE.url, ""));
  expect(links).toEqual(
    expect.arrayContaining(["/docs/agents.md", "/docs/reference.md", "/docs/guide.md", "/docs/self-hosting.md"]),
  );
  for (const path of links) {
    const doc = await request.get(path);
    expect(doc.ok(), path).toBe(true);
  }
  const schema = await (await request.get("/schema/platform.json")).json();
  expect(schema.$id).toBe(`${SITE.url}/schema/platform.json`);
  const reference = await (await request.get("/docs/reference.md")).text();
  expect(reference).toContain("## `weft deploy`");
  expect(reference).toContain("- MCP tool: `deploy`");
});

test("the share picture is there, at the size its tags say", () => {
  const png = readFileSync(new URL(`../dist${SHARE_IMAGE.path}`, import.meta.url));
  expect(png.subarray(1, 4).toString()).toBe("PNG");
  expect([png.readUInt32BE(16), png.readUInt32BE(20)]).toEqual([SHARE_IMAGE.width, SHARE_IMAGE.height]);
});

for (const path of PATHS) {
  test.describe(`${path}`, () => {
    test("says what it is to search engines and to the places it is shared", async ({ page }) => {
      await page.goto(path);
      const own = Object.values(PAGES).find((p) => p.path === path);
      await expect(page).toHaveTitle(own?.title ?? "");
      const meta = (selector: string) => page.locator(selector).getAttribute("content");
      expect(await meta('meta[name="description"]')).toBe(own?.description);
      expect(await meta('meta[property="og:image"]')).toBe(`${SITE.url}${SHARE_IMAGE.path}`);
      expect(await meta('meta[name="twitter:card"]')).toBe("summary_large_image");
    });

    test("every call to action sends its event", async ({ page }) => {
      await page.goto(path);
      // The site's own click handler records the event; this one then keeps the browser on the page.
      await page.evaluate(() => document.addEventListener("click", (event) => event.preventDefault()));
      const ctas = page.locator("[data-cta]");
      const count = await ctas.count();
      expect(count).toBeGreaterThan(1);
      for (let i = 0; i < count; i++) {
        const cta = ctas.nth(i);
        const id = await cta.getAttribute("data-cta");
        await cta.click();
        const last = (await recorded(page)).at(-1);
        expect(last?.event, `${id} sent nothing`).toBe(CTA_EVENT);
        expect(last?.properties.cta).toBe(id);
        expect(last?.properties.page).toBe(path);
        expect(last?.properties.position).not.toBe("");
      }
    });

    // Anyone sent a link to an app on Weft's domains may need it, account or none (decision 0089).
    test("every page's footer says where to report an app", async ({ page }) => {
      await page.goto(path);
      const report = page.locator("footer").getByRole("link", { name: "Report abuse", exact: true });
      await expect(report).toHaveAttribute("href", "/report");
    });

    // PRD: "a public changelog and roadmap" (decision 0110), files in the repository the footer leads to.
    test("every page's footer leads to the changelog and the roadmap", async ({ page }) => {
      await page.goto(path);
      for (const [name, file] of [
        ["Changelog", "CHANGELOG.md"],
        ["Roadmap", "ROADMAP.md"],
      ]) {
        const link = page.locator("footer").getByRole("link", { name, exact: true });
        await expect(link).toHaveAttribute("href", `https://github.com/weftsh/weft/blob/main/${file}`);
        expect(existsSync(new URL(`../../../${file}`, import.meta.url)), file).toBe(true);
      }
    });

    // A link to sign-in by where it goes, not by its words: a guide links its own section on GitHub sign-in.
    test("every link to sign-in is a tracked call to action", async ({ page }) => {
      await page.goto(path);
      const links = await page
        .locator("a")
        .evaluateAll((all) =>
          all
            .filter((a) => new URL(a.href).pathname.endsWith("/sign-in"))
            .map((a) => ({ cta: a.hasAttribute("data-cta"), signup: a.hasAttribute("data-signup"), href: a.href })),
        );
      expect(links.length).toBeGreaterThan(0);
      for (const link of links) expect(link, link.href).toEqual({ cta: true, signup: true, href: link.href });
    });

    test("the call to action says the same words everywhere, with no card needed beside it", async ({ page }) => {
      await page.goto(path);
      const ctas = page.locator('[data-cta="deploy-with-github"]');
      expect(await ctas.count()).toBeGreaterThanOrEqual(2);
      for (const cta of await ctas.all()) {
        await expect(cta).toHaveText(CTA_LABEL);
        if ((await cta.getAttribute("data-position")) === "header") continue;
        const around = await cta.evaluate((el) => el.closest("section, article")?.textContent ?? "");
        expect(around, "no-card line missing beside a call to action").toContain(NO_CARD);
      }
    });

    test("axe finds nothing wrong, on a desktop and on a phone", async ({ page }) => {
      for (const size of [{ width: 1280, height: 900 }, PHONE]) {
        await page.setViewportSize(size);
        await page.goto(path);
        const { violations } = await new AxeBuilder({ page }).analyze();
        const found = violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`);
        expect(found, `at ${size.width}px`).toEqual([]);
      }
    });

    test("fits a phone without scrolling sideways", async ({ page }) => {
      await page.setViewportSize(PHONE);
      await page.goto(path);
      const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
      expect(overflow).toBeLessThanOrEqual(0);
    });

    test("fetches nothing from anywhere else without an analytics key", async ({ page, baseURL }) => {
      const elsewhere: string[] = [];
      page.on("request", (request) => {
        if (!request.url().startsWith(baseURL ?? "")) elsewhere.push(request.url());
      });
      await page.goto(path, { waitUntil: "networkidle" });
      expect(elsewhere).toEqual([]);
    });
  });
}

test("the home page shows the price and answers the five objections", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("main")).toContainText("$5/month hosted");
  const questions = await page.locator("#faq summary").allTextContents();
  expect(questions).toHaveLength(5);
  for (const topic of [/SSH/, /Weft goes away/, /DigitalOcean/, /Next\.js/, /pay in total/]) {
    expect(
      questions.some((q) => topic.test(q)),
      `no question about ${topic}`,
    ).toBe(true);
  }
});

test("social proof stays out until there is real proof", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("region", { name: "Who deploys with Weft" })).toHaveCount(0);
});

test("where a visitor came from goes with them to sign-in", async ({ page }) => {
  await page.goto("/?utm_source=x&utm_campaign=launch", { referer: "https://x.com/weft/status/1" });
  await page.goto("/pricing");
  for (const cta of await page.locator("a[data-signup]").all()) {
    const href = new URL((await cta.getAttribute("href")) ?? "", "http://site");
    expect(href.searchParams.get("utm_source")).toBe("x");
    expect(href.searchParams.get("utm_campaign")).toBe("launch");
    expect(href.searchParams.get("ref")).toBe("https://x.com/weft/status/1");
  }
});

test("a flag's payload re-words the hero and every call to action", async ({ page }) => {
  const flags = {
    [EXPERIMENTS.heroHeadline]: { text: "Your servers. Vercel's ease." },
    [EXPERIMENTS.ctaLabel]: { text: "Start with GitHub" },
  };
  await page.addInitScript((given) => {
    window.__WEFT_FLAGS__ = given;
  }, flags);
  await page.goto("/");
  await expect(page.locator("h1")).toHaveText("Your servers. Vercel's ease.");
  for (const cta of await page.locator('[data-cta="deploy-with-github"]').all()) {
    await expect(cta).toHaveText("Start with GitHub");
  }
});
