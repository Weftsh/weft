// Steps for specs/features/dashboard/mcp-pages.feature: one of Weft's pages for a chat (`ui://`, decision 0238), read
// from the control plane and shown as a chat shows it: in a frame whose sandbox runs scripts and allows nothing else.
// The chat here passes the page's calls on to the control plane, so what a page draws is what a tool really answers.

import { expect, type APIRequestContext, type FrameLocator, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asMcpClient, buildEverything, asOperator, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

/** The tools whose answers a page shows to someone who has not signed in. */
const CALCULATORS = ["vercel-savings.html", "vps-size.html", "domain-check.html"];
const CHAT = "https://chat.example/";
/** Words that would draw an image, and run, were they ever taken for markup. */
const MARKUP = `<img src="x" onerror="parent.postMessage('ran', '*')"><b>bold</b>`;

/** What the chat has heard from the page in it, and what a tool answered last. */
interface Chat {
  readonly heard: unknown[];
  last?: unknown;
}

const chats = new WeakMap<Page, { chat: Chat; reached: string[] }>();

function shown(page: Page): FrameLocator {
  return page.frameLocator("iframe");
}

function of(page: Page) {
  const held = chats.get(page);
  if (!held) throw new Error("no chat shows a page");
  return held;
}

/** `value` with the markup before every word in it, however deep. */
function markedUp(value: unknown): unknown {
  if (typeof value === "string") return `${MARKUP}${value}`;
  if (Array.isArray(value)) return value.map(markedUp);
  if (typeof value === "object" && value !== null) {
    return Object.fromEntries(Object.entries(value).map(([key, held]) => [key, markedUp(held)]));
  }
  return value;
}

async function open(page: Page, request: APIRequestContext, name: string): Promise<void> {
  const path = CALCULATORS.includes(name) ? "/v1/mcp/keyless" : "/v1/mcp";
  const read = (await asMcpClient(request, path, "resources/read", { uri: `ui://weft/${name}` })) as {
    contents: { text: string }[];
  };
  const chat: Chat = { heard: [] };
  const reached: string[] = [];
  chats.set(page, { chat, reached });
  await page.exposeFunction("hear", (said: unknown) => void chat.heard.push(said));
  await page.exposeFunction("passOn", async (params: Record<string, unknown>) => {
    chat.last = await asMcpClient(request, path, "tools/call", params);
    return chat.last;
  });
  // At an address, as any chat is: Chrome (from 158) aborts on a sandboxed frame in a page that is of no site.
  await page.route(CHAT, (route) =>
    route.fulfill({
      contentType: "text/html",
      // An icon of its own, so the browser asks no such site for one.
      body: `<title>A chat</title><link rel="icon" href="data:," /><style>body { margin: 0 } iframe { border: 0; width: 100%; height: 900px }</style>
        <iframe title="What Weft answered" sandbox="allow-scripts"></iframe>`,
    }),
  );
  await page.goto(CHAT);
  page.on("request", (asked) => reached.push(asked.url()));
  await page.evaluate((html) => {
    interface Said {
      id?: number;
      method?: string;
      params?: Record<string, unknown>;
    }
    const chat = window as unknown as {
      hear: (said: unknown) => Promise<void>;
      passOn: (params: unknown) => Promise<unknown>;
    };
    const frame = document.querySelector("iframe")!;
    const say = (message: object) => frame.contentWindow!.postMessage({ jsonrpc: "2.0", ...message }, "*");
    window.addEventListener("message", (event: MessageEvent<Said>) => {
      if (event.source !== frame.contentWindow) return;
      void chat.hear(event.data);
      const { id, method, params } = event.data;
      if (method === "ui/initialize") {
        const host = {
          hostInfo: { name: "chat", version: "1" },
          hostCapabilities: { serverTools: {} },
          hostContext: {},
        };
        say({ id, result: { protocolVersion: "2026-01-26", ...host } });
      }
      if (method === "tools/call") void chat.passOn(params).then((result) => say({ id, result }));
    });
    frame.srcdoc = html;
  }, read.contents[0]!.text);
  await expect.poll(() => JSON.stringify(chat.heard)).toContain("ui/notifications/initialized");
}

Given("the project {string} is deployed", async ({ request }, project: string) => {
  await asOperator(request, "POST", `/v1/projects/${project}/deployments`, {});
  await buildEverything(request);
});

Given("a chat shows Weft's page {string}", async ({ page, request }, name: string) => {
  await open(page, request, name);
});

When(
  "its reader fills in {string} with {string} and presses {string}",
  async ({ page }, field: string, value: string, button: string) => {
    if (field !== "") await shown(page).getByLabel(field).fill(value);
    await shown(page).getByRole("button", { name: button }).click();
  },
);

Then("the page shows {string}", async ({ page }, text: string) => {
  await expect(shown(page).locator("#out")).toContainText(text);
});

When("the tool answers the same with markup in its every word", async ({ page }) => {
  const { chat } = of(page);
  const answer = chat.last as { content: { type: string; text: string }[] };
  const said: unknown = JSON.parse(answer.content[0]!.text);
  const result = { ...answer, content: [{ type: "text", text: JSON.stringify(markedUp(said)) }] };
  await page.evaluate((params) => {
    const frame = document.querySelector("iframe")!;
    const method = "ui/notifications/tool-result";
    frame.contentWindow!.postMessage({ jsonrpc: "2.0", method, params }, "*");
  }, result);
});

Then("the page shows the markup as words", async ({ page }) => {
  await expect(shown(page).locator("#out")).toContainText(MARKUP);
  await expect(shown(page).locator("#out").locator("img, b, a, script, iframe, form")).toHaveCount(0);
});

Then("the page ran none of it and reached for nothing", async ({ page }) => {
  const { chat, reached } = of(page);
  expect(chat.heard).not.toContain("ran");
  expect(reached.filter((url) => !url.startsWith("about:"))).toEqual([]);
});

Then("the page fits a phone", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 900 });
  const wide = () =>
    shown(page)
      .locator("html")
      .evaluate((html) => html.scrollWidth - html.clientWidth);
  await expect.poll(wide).toBe(0);
});
