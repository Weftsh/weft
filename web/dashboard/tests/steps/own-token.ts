// A member's own token, as `weft login` gets one: what a scenario asks the API with where a browser's session is refused.

import { randomBytes } from "node:crypto";

import { expect, type APIRequestContext, type Page } from "@playwright/test";

import { URL } from "./fixtures.ts";
import { challengeOf, listening } from "./program.ts";

/** A token of whoever `page` is signed in as: the CLI's page in another tab, confirmed at GitHub (decision 0013). */
export async function ownToken(page: Page, request: APIRequestContext): Promise<string> {
  const verifier = randomBytes(32).toString("hex");
  const state = randomBytes(16).toString("hex");
  const me = await page.request.get(`${URL}/v1/me`);
  expect(me.status(), "GET /v1/me as the browser").toBe(200);
  const { login } = (await me.json()) as { login: string };
  const cli = await listening();
  const tab = await page.context().newPage();
  try {
    await tab.goto(`${URL}/v1/auth/cli?port=${cli.port}&state=${state}&challenge=${challengeOf(verifier)}`);
    await tab.getByRole("button", { name: "Sign the CLI in" }).click();
    await tab.getByLabel("GitHub login").fill(login);
    await tab.getByRole("button", { name: "Sign in" }).click();
    await expect.poll(() => cli.heard.length, { message: "requests the CLI heard" }).toBe(1);
  } finally {
    await tab.close();
    await cli.close();
  }
  // From outside the browser, as the CLI asks: with none of its cookies.
  const data = { code: cli.heard[0]?.get("code"), verifier };
  const exchanged = await request.post(`${URL}/v1/auth/cli/token`, { data });
  expect(exchanged.status(), "the exchange").toBe(200);
  return ((await exchanged.json()) as { token: string }).token;
}
