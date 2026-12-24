import assert from "node:assert/strict";
import { test } from "node:test";

import { ApiError } from "./client.ts";
import { readLink } from "./router-link.ts";

const LINK = "https://shop.weft.app/.weft/metrics?grant=g";

test("a router's refusal, and an answer of its that is no JSON, each say what they are", async () => {
  globalThis.fetch = (async () => new Response("no", { status: 403 })) as typeof fetch;
  await assert.rejects(readLink(LINK), { name: "ApiError", status: 403, message: "its router answered 403" });
  globalThis.fetch = (async () => new Response("<h1>Sign in to this Wi-Fi</h1>", { status: 200 })) as typeof fetch;
  await assert.rejects(readLink(LINK), { name: "ApiError", message: "its router's answer could not be read" });
});

test("a router out of reach is whatever fetch throws, and no answer of its", async () => {
  globalThis.fetch = (async () => {
    throw new TypeError("Failed to fetch");
  }) as typeof fetch;
  await assert.rejects(readLink(LINK), (error: unknown) => error instanceof TypeError && !(error instanceof ApiError));
});
