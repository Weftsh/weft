// The tools' answers that come late, held back in the browser until a step lets them go (decision 0211). They are made
// up here: the control plane answers a visitor 30 times a minute, which all scenarios share. The walk of `website` asks
// it.

import { expect, type Page } from "@playwright/test";

import { Then, When, state } from "./common";

/** What the tools are asked, of which each request holds its own tool's part. */
interface Asked {
  readonly productions: number;
  readonly team_seats: number;
  readonly domain: string;
  readonly package_manager: string;
  readonly node_major: number;
  readonly vercel_json: Record<string, unknown>;
}

/** A page that asks the control plane. What is asked for is named in a scenario's words, which every answer holds. */
interface Tool {
  /** Fills in what is asked for, and presses what asks for it where the page has such a button. */
  readonly ask: (page: Page, words: string) => Promise<void>;
  /** The words for what a request asks. */
  readonly asked: (body: Asked) => string;
  readonly answer: (words: string) => object;
  /** All the page shows of an answer, and what copies or downloads it. */
  readonly shown: string;
  readonly take: string;
}

const first = (words: string) => words.split(" ")[0];
const note = (words: string) => [{ path: words, message: words }];
const bill = (words: string) => ({ total_usd: Number(first(words)), lines: [{ label: words, amount_usd: 1 }] });

const TOOLS: Record<string, Tool> = {
  "/tools/vps-size": {
    ask: (page, words) => page.getByLabel("Productions", { exact: true }).fill(first(words)),
    asked: (body) => `${body.productions} productions`,
    answer: (words) => ({
      stack: { title: words, lines: [words] },
      total_usd: Number(first(words)),
      fit: { rationale: words },
    }),
    shown: "#vps-stack",
    take: "Download stack card",
  },
  "/tools/vercel-calculator": {
    ask: (page, words) => page.getByLabel("Team seats").fill(first(words)),
    asked: (body) => `${body.team_seats} seats`,
    answer: (words) => ({
      vercel: bill(words),
      weft: { ...bill(words), droplet: { slug: words, count: 1, rationale: words } },
      savings: { monthly_usd: Number(first(words)), annual_usd: Number(first(words)) * 12, percent: 1 },
    }),
    shown: "#calc-compare, #calc-savings",
    take: "Download PNG receipt",
  },
  "/tools/domain-check": {
    ask: async (page, words) => {
      // A link opened over the page changes the fragment alone.
      if (words.startsWith("#")) return page.evaluate((link) => void (location.hash = link), words);
      await page.getByLabel("Domain", { exact: true }).fill(words);
      await page.getByRole("button", { name: "Check readiness" }).click();
    },
    asked: (body) => body.domain,
    answer: (words) => ({
      domain: words,
      zone: words,
      apex: false,
      can_have_public_certificate: true,
      recommended: {
        dns: { type: "CNAME", name: words, zone: words, value: words, note: words },
        caa: [{ tag: "issue", value: words }],
      },
      https: words,
    }),
    shown: "#dc-card",
    take: "Copy shareable summary",
  },
  "/tools/nextjs-dockerfile": {
    ask: async (page, words) => {
      const [manager, node] = words.split(" on Node ");
      await page.getByLabel("Package manager").selectOption(manager);
      await page.getByLabel("Node major").selectOption(node);
      await page.getByRole("button", { name: "Generate" }).click();
    },
    asked: (body) => `${body.package_manager} on Node ${body.node_major}`,
    answer: (words) => ({ dockerfile: words, next_config_snippet: words, notes: [words] }),
    shown: "#df-out",
    take: "Copy",
  },
  "/tools/vercel-json-check": {
    ask: (page, words) => page.getByRole("button", { name: words }).click(),
    asked: ({ vercel_json: file }) =>
      file.crons ? "Redirects / crons" : file.kv ? "Unsupported Edge / KV" : "Next.js rewrites / headers",
    answer: (words) => ({
      supported: note(words),
      mapped: note(words),
      warnings: note(words),
      unsupported: note(words),
      fatal: null,
      grade: words,
      summary: words,
    }),
    shown: "#vj-card",
    take: "Copy shareable summary",
  },
};

const toolOn = (page: Page) => TOOLS[new URL(page.url()).pathname];
/** What a link to a domain names, and any other words as they are. */
const named = (words: string) => words.replace("#domain=", "");
const status = (page: Page) => page.locator("main [role=status]");
/** All the page says of an answer, and the picture of it that is downloaded where there is one. */
const shown = async (page: Page) =>
  [
    ...(await page.locator(toolOn(page).shown).allInnerTexts()),
    ...(await page
      .locator("canvas")
      .evaluateAll((drawn) => drawn.map((canvas) => (canvas as HTMLCanvasElement).toDataURL("image/png")))),
  ].join("\n");

/** Opens the page with the answer for `words` held back: what it gives lets it go, and returns once the page read it. */
async function opened(page: Page, path: string, words: string): Promise<() => Promise<void>> {
  await page.addInitScript(() => {
    const read = Response.prototype.json;
    const answers: string[] = [];
    Response.prototype.json = async function () {
      const body = await read.call(this);
      answers.push(JSON.stringify(body));
      return body;
    };
    Object.assign(window, { answersRead: answers });
  });
  const gate = Promise.withResolvers<void>();
  await page.route("**/api/tools/*", async (route) => {
    const { asked, answer } = toolOn(page);
    const about = asked(route.request().postDataJSON());
    if (about === words) await gate.promise;
    await route.fulfill({ json: answer(about) });
  });
  await page.goto(path);
  // Every one but the domain check, which waits for a name, asks as it opens.
  await expect(status(page)).toHaveText(/^(Updated|Enter a domain)\.$/);
  return async () => {
    gate.resolve();
    await page.waitForFunction(
      (late) => (window as unknown as { answersRead: string[] }).answersRead.some((read) => read.includes(late)),
      words,
    );
  };
}

/** Asks for `words`, and returns once the page has sent the request. */
async function ask(page: Page, words: string): Promise<void> {
  const tool = toolOn(page);
  const sent = page.waitForRequest(
    (request) => request.url().includes("/api/tools/") && tool.asked(request.postDataJSON()) === named(words),
  );
  await tool.ask(page, words);
  await sent;
}

When(
  "a visitor opens {string} and asks for {string} and then for {string}, and the first is answered last",
  async ({ page }, path: string, early: string, newest: string) => {
    const letGo = await opened(page, path, early);
    await ask(page, early);
    await ask(page, newest);
    await expect(status(page)).toHaveText("Updated.");
    state.read = await shown(page);
    await letGo();
  },
);

When(
  "a visitor opens {string} and asks for {string} and then for {string}, and the first is answered before the second is asked",
  async ({ page }, path: string, early: string, newest: string) => {
    const letGo = await opened(page, path, early);
    await ask(page, early);
    // The page's own clock stands still, so it does not ask again until a step says so.
    await page.clock.install();
    await page.clock.pauseAt(Date.now() + 60_000);
    await toolOn(page).ask(page, newest);
    await expect(status(page)).toHaveText("Calculating…");
    await letGo();
  },
);

Then("the page still shows the answer for {string}, under {string}", async ({ page }, words: string, said: string) => {
  expect(await shown(page)).toContain(named(words));
  expect(await status(page).innerText()).toBe(said);
  for (const part of await page.locator(toolOn(page).shown).all()) await expect(part).toBeVisible();
});

Then(
  "all of that answer is as before the late one came, and what they copy or download is of {string}",
  async ({ page, context }, words: string) => {
    expect(await shown(page)).toBe(state.read);
    const button = page.getByRole("button", { name: toolOn(page).take }).first();
    if (await page.locator("canvas").count()) {
      const saved = page.waitForEvent("download");
      await button.click();
      await saved;
      expect(await shown(page)).toBe(state.read);
      return;
    }
    await context.grantPermissions(["clipboard-read", "clipboard-write"]);
    await button.click();
    await expect(status(page)).toHaveText(/ copied\.$/);
    expect(await page.evaluate(() => navigator.clipboard.readText())).toContain(named(words));
  },
);

Then("the page shows the answer for {string} once it has asked", async ({ page }, words: string) => {
  await page.clock.resume();
  await expect(status(page)).toHaveText("Updated.");
  expect(await shown(page)).toContain(words);
});

let answerPreset: () => Promise<void>;

When(
  "a visitor presses {string}, and then checks {string} before that is answered",
  async ({ page }, preset: string, text: string) => {
    answerPreset = await opened(page, "/tools/vercel-json-check", preset);
    await ask(page, preset);
    state.read = await shown(page);
    await page.getByLabel("vercel.json", { exact: true }).fill(text);
    await page.getByRole("button", { name: "Check compatibility" }).click();
  },
);

Then(
  "the checker says {string}, and still does once the answer to the preset has come",
  async ({ page }, words: string) => {
    await expect(status(page)).toHaveText(words);
    await answerPreset();
    expect(await status(page).innerText()).toBe(words);
    expect(await shown(page)).toBe(state.read);
  },
);
