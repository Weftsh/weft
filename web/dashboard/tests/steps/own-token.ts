// A member's own token, as `weft login` gets one: what a scenario asks the API with where a browser's session is refused.

import { randomBytes } from "node:crypto";

import { expect, type APIRequestContext, type Page } from "@playwright/test";

import { URL } from "./fixtures.ts";
import { challengeOf } from "./program.ts";

/** A token of whoever `page` is signed in as. Nothing listens for the CLI's answer: its code is read off the redirect. */
export async function ownToken(page: Page, request: APIRequestContext): Promise<string> {
  const verifier = randomBytes(32).toString("hex");
  const granted = await page.request.post(`${URL}/v1/auth/cli`, {
    form: { port: "4799", state: randomBytes(16).toString("hex"), challenge: challengeOf(verifier) },
    headers: { origin: URL },
    maxRedirects: 0,
  });
  const code = new globalThis.URL(granted.headers()["location"] ?? "", URL).searchParams.get("code");
  // From outside the browser, as the CLI asks: with none of its cookies.
  const exchanged = await request.post(`${URL}/v1/auth/cli/token`, { data: { code, verifier } });
  expect(exchanged.status(), "the exchange").toBe(200);
  return ((await exchanged.json()) as { token: string }).token;
}
