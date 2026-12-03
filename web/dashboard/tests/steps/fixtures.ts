// What every step shares: the control plane's address and the operator's token for this run (made in
// playwright.config.ts), and calls to the API as the operator, for what a scenario's Given sets up and its Then
// checks behind the page.

import type { APIRequestContext } from "@playwright/test";
import { test } from "playwright-bdd";

export const URL = process.env.WEFT_TEST_URL ?? "";
const TOKEN = process.env.WEFT_TEST_TOKEN ?? "";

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
