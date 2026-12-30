// What every step shares: the control plane's address and the operator's token for this run (made in
// playwright.config.ts), and calls to the API as the operator, for what a scenario's Given sets up and its Then
// checks behind the page.

import { expect, type APIRequestContext, type BrowserContext, type Locator, type Page } from "@playwright/test";
import { test as base } from "playwright-bdd";

import { refusal } from "../pages-opened.ts";
import { autoscalerDid, clearClouds, type Call } from "../scenario-clouds.ts";
import { listening, type Program } from "./program.ts";
import { NOTHING_KEPT, routersKeep } from "./routers.ts";

export const URL = process.env.WEFT_TEST_URL ?? "";
const TOKEN = process.env.WEFT_TEST_TOKEN ?? "";
const AGENT_TOKEN = process.env.WEFT_TEST_AGENT_TOKEN ?? "";
export const SERVER = "srv_browser";
/** Where the test server says it is reached (decision 0050): what a custom domain's A record points at. */
export const SERVER_ADDRESS = "203.0.113.20";
/** The S3 stand-in's endpoint (tools/e2e/s3.mjs). */
export const S3 = process.env.WEFT_TEST_S3 ?? "";

/** What a page's Content-Security-Policy refused (decision 0120), and whether the scenario slipped a script in itself. */
export interface Refused {
  readonly said: string[];
  slipped: boolean;
}

export interface Fixtures {
  /** The control plane at `URL` is a new one that holds nothing, in every scenario. */
  readonly anew: void;
  /** Every page runs under its policy: a scenario fails on anything it refused, unless the scenario slipped it in. */
  readonly policy: Refused;
  /** What a page draws first is what its file holds: a scenario fails once React had to throw that away, in any tab. */
  readonly hydrated: void;
  /** How much the scenario opened, in every tab and browser context: it fails at its end on too much for one limit of
   * 30 s (tests/pages-opened.ts). The pages are counted by themselves; axe is run, and counted, in
   * common.ts alone (tests/pages-opened.test.ts). */
  readonly opened: { pages: number; axe: number };
  /** Narrows what the test server takes ("preview,build") for this scenario alone. */
  readonly narrowServer: (labels: string) => Promise<void>;
  /** Leaves the team without a cloud account, the test server just called in: call it before connecting one. */
  readonly noClouds: () => Promise<void>;
  /** Every server's router, as the metrics tab fetches it: keeping nothing, unless a scenario says it does. */
  readonly routers: void;
  /** A program on this computer waiting for its sign-in, closed once the scenario ends. */
  readonly program: Program;
}

export const test = base.extend<Fixtures>({
  // First, as Playwright sets the automatic fixtures up in this order and before all others: whatever a fixture or a
  // step asks the API, the new control plane answers.
  anew: [
    async ({ request }, use) => {
      await keeper("POST");
      const [projects, servers] = (await Promise.all(
        ["/v1/projects", "/v1/servers"].map((path) => asOperator(request, "GET", path)),
      )) as [unknown[], unknown[]];
      if (projects.length + servers.length > 0) {
        throw new Error(
          `The control plane was not started anew before this scenario: it holds ${projects.length} project(s) and ` +
            `${servers.length} server(s) already. The fixture \`anew\` (tests/steps/fixtures.ts) has tests/anew.mjs do that.`,
        );
      }
      await use();
      // One that ended by itself fails the scenario it ended in: the next starts another, and would hide it.
      await keeper("GET");
    },
    { auto: true },
  ],
  policy: [
    async ({ page }, use) => {
      const refused: Refused = { said: [], slipped: false };
      page.on("console", (message) => {
        if (message.type() === "error" && message.text().includes("Content Security Policy"))
          refused.said.push(message.text());
      });
      await use(refused);
      if (!refused.slipped) expect(refused.said, "what the dashboard's policy refused").toEqual([]);
    },
    { auto: true },
  ],
  hydrated: [
    async ({ context }, use) => {
      const thrown: string[] = [];
      const hear = (said: string) => {
        // As the built React says it: by number.
        if (/hydrat|React error #4(18|19|2[0-5])\b/i.test(said)) thrown.push(said);
      };
      context.on("weberror", (error) => hear(error.error().message));
      context.on("console", (message) => message.type() === "error" && hear(message.text()));
      await use();
      expect(thrown, "what React threw away of a page's file").toEqual([]);
    },
    { auto: true },
  ],
  opened: [
    async ({ browser, context }, use, testInfo) => {
      const opened = { pages: 0, axe: 0 };
      const countPage = (page: Page) => page.on("domcontentloaded", () => (opened.pages += 1));
      const count = (made: BrowserContext) => {
        made.pages().forEach(countPage);
        made.on("page", countPage);
        return made;
      };
      count(context);
      // The browser outlives the scenario, so it gets its own way of making a context back.
      const { newContext } = browser;
      browser.newContext = async (options) => count(await newContext.call(browser, options));
      await use(opened);
      browser.newContext = newContext;
      const refused = refusal({ titles: testInfo.titlePath, ...opened, passed: testInfo.status === "passed" });
      if (refused) throw new Error(refused);
    },
    { auto: true },
  ],
  // Whatever a scenario narrows the test server to, it takes everything it took before once the scenario ends,
  // passed or failed. No other scenario meets that server, as each has a control plane of its own (`anew`).
  narrowServer: async ({ request }, use) => {
    let before: string | undefined;
    await use(async (labels) => {
      // It calls in (building whatever waits) so it is there to narrow.
      await buildEverything(request);
      const servers = (await asOperator(request, "GET", "/v1/servers")) as { id: string; labels?: string[] }[];
      before ??= servers.find((server) => server.id === SERVER)?.labels?.join(",");
      await asOperator(request, "PUT", `/v1/servers/${SERVER}/labels`, { labels });
    });
    if (before) await asOperator(request, "PUT", `/v1/servers/${SERVER}/labels`, { labels: before });
  },
  // An account starts with its autoscaler on, whose pass comes every half minute and adds a server whenever none is
  // online with room, which the test server is only for the minute after it called in. So it calls in before a
  // scenario connects an account, and the account goes when the scenario ends, sooner than that minute (a scenario has
  // 30 s): no pass ever reads one it would add a server to. As the control plane is started anew (`anew`) and its first
  // pass comes 30 s later, only one that falls in this clean-up, which has 30 s of its own, still meets an account. The
  // check after it stays for that one, and for an autoscaler that would look sooner.
  noClouds: async ({ request }, use) => {
    const began = Date.now();
    const call: Call = (method, path) => asOperator(request, method, path);
    const clear = async () => {
      await buildEverything(request);
      await clearClouds(call);
    };
    await use(clear);
    await clear();
    expect(await autoscalerDid(call, began), "what the autoscaler did while the scenario had a cloud account").toEqual(
      [],
    );
  },
  routers: [
    async ({ page }, use) => {
      await routersKeep(page, NOTHING_KEPT);
      await use();
    },
    { auto: true },
  ],
  program: async ({}, use) => {
    const program = await listening();
    await use(program);
    await program.close();
  },
});

/** Asks tests/anew.mjs for a new control plane (POST), or whether the one it started still runs (GET). */
async function keeper(method: "GET" | "POST"): Promise<void> {
  const response = await fetch(process.env.WEFT_TEST_ANEW ?? "", { method });
  if (!response.ok) throw new Error(await response.text());
}

/** The operator calls `method path` with `body`; what it answered, failing on anything but success or `ok`. */
export async function asOperator(
  request: APIRequestContext,
  method: "GET" | "POST" | "PUT" | "DELETE",
  path: string,
  body?: unknown,
  ok: readonly number[] = [],
): Promise<unknown> {
  const response = await request.fetch(`${URL}${path}`, {
    method,
    headers: { authorization: `Bearer ${TOKEN}` },
    ...(body === undefined ? {} : { data: body }),
  });
  if (!response.ok() && !ok.includes(response.status())) {
    throw new Error(`${method} ${path} answered ${response.status()}: ${await response.text()}`);
  }
  const text = await response.text();
  return text ? (JSON.parse(text) as unknown) : null;
}

/** Whether `text` holds the operator's token or the test server's agent token, without either leaving this file. */
export function holdsAToken(text: string): boolean {
  return [TOKEN, AGENT_TOKEN].some((token) => token !== "" && text.includes(token));
}

/** The test server's agent posts `body` to `path`, failing on anything but success. */
export async function asAgent(request: APIRequestContext, path: string, body: unknown): Promise<unknown> {
  const response = await request.post(`${URL}${path}`, {
    headers: { authorization: `Bearer ${AGENT_TOKEN}` },
    data: body,
  });
  if (!response.ok()) throw new Error(`POST ${path} answered ${response.status()}: ${await response.text()}`);
  return (await response.json()) as unknown;
}

/** A build job a server has claimed: its id, and the project and deployment it builds. */
export interface Claimed {
  readonly id: string;
  readonly work: { readonly project: string; readonly revision: string };
}

/** What the test server says it has: room for every app a scenario places on it, 512 MB a production. */
export const MEMORY_MB = 65_536;

/** Plays a server's agent, as today's is, claiming the next waiting build, if there is one. */
export async function claim(request: APIRequestContext): Promise<Claimed | undefined> {
  const hello = { server: SERVER, memory_mb: MEMORY_MB, address: SERVER_ADDRESS, takes_memory: true };
  const { job } = (await asAgent(request, "/v1/agent/claim", hello)) as { job?: Claimed };
  return job;
}

/** Plays a server's agent reporting how a claimed build went. */
export async function report(request: APIRequestContext, job: Claimed, how: Record<string, unknown>): Promise<void> {
  await asAgent(request, `/v1/agent/jobs/${job.id}/report`, { server: SERVER, ...how });
}

/** Plays a server's agent: claims every waiting build and reports it built, at a made-up commit. */
export async function buildEverything(request: APIRequestContext): Promise<number> {
  let built = 0;
  for (let job = await claim(request); job; job = await claim(request)) {
    built += 1;
    await report(request, job, { succeeded: true, commit: built.toString(16).padStart(40, "a") });
  }
  return built;
}

/** Whether any field on the page holds `value` as typed: a secret is never kept in one once it is sent. */
export async function heldByAField(page: Page, value: string): Promise<boolean> {
  return page.evaluate(
    (v) => [...document.querySelectorAll("input, textarea")].some((f) => (f as HTMLInputElement).value === v),
    value,
  );
}

/** Waits until a page just opened or loaded again, for whoever is signed in, has drawn all it reads. That nothing on it
 * is busy says so only once React has started: the file of a project's page and of the team's holds nothing at all, and
 * a look at it found no button to check (#2302). "Sign out" and what is busy are drawn together. */
export async function drawn(page: Page): Promise<void> {
  await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
}

/** Opens the form a page's action button (`Reveal`) offers, unless it is open already: "New project". */
export async function reveal(page: Page, action: string): Promise<void> {
  const button = page.getByRole("button", { name: action, exact: true });
  // A form still being sent closes once it is answered, under whoever began to fill it in again: its answer comes first.
  const opens = await button.getAttribute("aria-controls");
  await expect(page.locator(`[id="${opens}"] button[type="submit"][aria-disabled="true"]`)).toHaveCount(0);
  // A form that opens by itself once its list loads empty (`openAtFirst`) can do so between reading the button and
  // clicking it, and the click then closes it: click again until it stays open.
  await expect(async () => {
    if ((await button.getAttribute("aria-expanded")) === "false") await button.click();
    await expect(button).toHaveAttribute("aria-expanded", "true", { timeout: 2_000 });
  }).toPass({ timeout: 15_000 });
}

/** Opens a form's "Advanced", where its settings with a working default wait, unless it is open already. */
export async function advanced(form: Locator): Promise<void> {
  // `has` is matched inside each details, so its locator starts from the page, not the form.
  const details = form.locator("details").filter({ has: form.page().locator("summary", { hasText: /^Advanced:/ }) });
  if ((await details.getAttribute("open")) === null) await details.locator("summary").click();
  await expect(details).toHaveAttribute("open", "");
}

/** What the control plane answers a client of MCP's newest revision (decision 0238) that asks `method` at `path`. */
export async function asMcpClient(
  request: APIRequestContext,
  path: "/v1/mcp" | "/v1/mcp/keyless",
  method: "resources/read" | "tools/call",
  params: Record<string, unknown>,
): Promise<unknown> {
  const version = "2026-07-28";
  const said = {
    "io.modelcontextprotocol/protocolVersion": version,
    "io.modelcontextprotocol/clientCapabilities": {},
  };
  const response = await request.post(`${URL}${path}`, {
    headers: {
      ...(path === "/v1/mcp" ? { authorization: `Bearer ${TOKEN}` } : {}),
      "mcp-protocol-version": version,
      "mcp-method": method,
      "mcp-name": String(params.uri ?? params.name),
    },
    data: { jsonrpc: "2.0", id: 1, method, params: { ...params, _meta: said } },
  });
  const answered = (await response.json()) as { result?: unknown };
  if (answered.result === undefined) throw new Error(`${method} answered ${JSON.stringify(answered)}`);
  return answered.result;
}
