import assert from "node:assert/strict";
import { test } from "node:test";

import { within } from "./within.ts";

/** A read that never answers, and fails once its signal is aborted, as `fetch` does. */
const never = (signal: AbortSignal) =>
  new Promise<string>((_, reject) => {
    if (signal.aborted) reject(new Error("cut short"));
    signal.addEventListener("abort", () => reject(new Error("cut short")));
  });

test("a read that answers in time answers", async () => {
  assert.equal(await within(1000, new AbortController().signal, async () => "answer"), "answer");
});

test("a read that never ends is cut short once its time is up", async () => {
  await assert.rejects(within(5, new AbortController().signal, never), /cut short/);
});

test("a read is cut short with what asked for it, before its time is up or before it began", async () => {
  const stop = new AbortController();
  const asked = within(60_000, stop.signal, never);
  stop.abort();
  await assert.rejects(asked, /cut short/);
  await assert.rejects(within(60_000, stop.signal, never), /cut short/);
});
