// What every step shares: the control plane's address and the operator's token for this run (made in
// playwright.config.ts), and calls to the API as the operator, for what a scenario's Given sets up and its Then
// checks behind the page.

import { expect, type APIRequestContext, type Page } from "@playwright/test";
import { test } from "playwright-bdd";

export const URL = process.env.WEFT_TEST_URL ?? "";
const TOKEN = process.env.WEFT_TEST_TOKEN ?? "";
const AGENT_TOKEN = process.env.WEFT_TEST_AGENT_TOKEN ?? "";
export const SERVER = "srv_browser";
/** The S3 stand-in's endpoint (tools/e2e/s3.mjs). */
export const S3 = process.env.WEFT_TEST_S3 ?? "";

export { test };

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

/** The test server's agent posts `body` to `path`, failing on anything but success. */
export async function asAgent(request: APIRequestContext, path: string, body: unknown): Promise<unknown> {
  const response = await request.post(`${URL}${path}`, { headers: { authorization: `Bearer ${AGENT_TOKEN}` }, data: body });
  if (!response.ok()) throw new Error(`POST ${path} answered ${response.status()}: ${await response.text()}`);
  return (await response.json()) as unknown;
}

interface Claimed {
  readonly job?: { readonly id: string };
}

/** Plays a server's agent: claims every waiting build and reports it built, at a made-up commit. */
export async function buildEverything(request: APIRequestContext): Promise<number> {
  const headers = { authorization: `Bearer ${AGENT_TOKEN}` };
  let built = 0;
  for (;;) {
    const hello = { server: SERVER, memory_mb: 8192 };
    const claim = await request.post(`${URL}/v1/agent/claim`, { headers, data: hello });
    if (!claim.ok()) throw new Error(`claim answered ${claim.status()}: ${await claim.text()}`);
    const { job } = (await claim.json()) as Claimed;
    if (!job) return built;
    const commit = (built + 1).toString(16).padStart(40, "a");
    const report = { server: SERVER, succeeded: true, commit };
    const done = await request.post(`${URL}/v1/agent/jobs/${job.id}/report`, { headers, data: report });
    if (!done.ok()) throw new Error(`report answered ${done.status()}: ${await done.text()}`);
    built += 1;
  }
}

/** Opens the form a page's action button (`Reveal`) offers, unless it is open already: "New project". */
export async function reveal(page: Page, action: string): Promise<void> {
  const button = page.getByRole("button", { name: action, exact: true });
  if ((await button.getAttribute("aria-expanded")) === "false") await button.click();
  await expect(button).toHaveAttribute("aria-expanded", "true");
}
