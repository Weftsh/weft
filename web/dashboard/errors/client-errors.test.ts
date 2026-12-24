import assert from "node:assert/strict";
import { test } from "node:test";

import { ApiError, call } from "@weft/sdk";

import {
  CLIENT_ERRORS,
  QUEUE_MAX,
  bufferReportForTests,
  bufferedCount,
  flushBuffered,
  report,
  reportOf,
  resetClientErrorsForTests,
} from "./client-errors.ts";

test("a browser error is reported same origin, to the control plane's client errors", () => {
  assert.equal(CLIENT_ERRORS, "/v1/client-errors");
});

test("an error's report carries its type, message and stack, and the page's path without its query", () => {
  const error = new TypeError("x is undefined");
  const report = reportOf(error, "", "/project/?token=secret#tab");
  assert.equal(report.type, "TypeError");
  assert.equal(report.message, "x is undefined");
  assert.ok(report.stack.includes("TypeError"));
  assert.equal(report.path, "/project/");
});

test("a refused call's report carries its status, 0 included, and its code, cut; no other error's does", () => {
  const of = (status: number, code: string) => {
    const { status: sent, code: named } = reportOf(new ApiError(status, code, "not now"), "", "/");
    return [sent, named];
  };
  assert.deepEqual(of(502, "internal"), [502, "internal"]);
  assert.deepEqual(of(0, "unreachable"), [0, "unreachable"]);
  assert.deepEqual(of(503, "c".repeat(5000)), [503, "c".repeat(100)]);
  assert.deepEqual(of(503, 14 as unknown as string), [503, "14"]);
  const other = reportOf(new TypeError("x is undefined"), "", "/");
  assert.ok(!("status" in other) && !("code" in other));
});

test("a gateway's bare answer is reported with its status, and neither what was asked nor the page's query", async () => {
  for (const status of [502, 503, 504]) {
    globalThis.fetch = (async () => new Response(null, { status })) as typeof fetch;
    const thrown = await call("projects.delete", { name: "asked-for" }).catch((error: unknown) => error);
    const { stack, ...sent } = reportOf(thrown, "", "/servers/?token=secret#tab");
    const message = `the control plane did not answer (${status}): try again in a moment`;
    assert.deepEqual(sent, { type: "ApiError", message, path: "/servers/", status, code: "internal" });
    assert.doesNotMatch(stack, /asked-for|secret/);
  }
});

test("what is thrown that is no error is still reported, in words", () => {
  assert.deepEqual(reportOf("nope", "", "/"), { type: "string", message: "nope", stack: "", path: "/" });
  assert.equal(reportOf(undefined, "Script error.", "/servers/").message, "Script error.");
  assert.equal(reportOf(undefined, "", "/").message, "error");
});

test("a long message and stack are cut to what the control plane keeps", () => {
  const error = new Error("m".repeat(5000));
  error.stack = "s".repeat(20000);
  const report = reportOf(error, "", "/");
  assert.equal(report.message.length, 1000);
  assert.equal(report.stack.length, 8000);
});

test("a failed post is buffered in memory and flushed once the connection recovers", async () => {
  resetClientErrorsForTests();
  const posted: unknown[] = [];
  let down = true;
  globalThis.fetch = (async (url: string | URL | Request, init?: RequestInit) => {
    assert.equal(String(url), CLIENT_ERRORS);
    assert.equal(init?.method, "POST");
    if (down) throw new TypeError("Failed to fetch");
    posted.push(JSON.parse(String(init?.body ?? "{}")));
    return new Response(null, { status: 204 });
  }) as typeof fetch;

  report(new Error("connection lost after retries"));
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(bufferedCount(), 1);
  assert.equal(posted.length, 0);

  down = false;
  flushBuffered();
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(bufferedCount(), 0);
  assert.equal(posted.length, 1);
  assert.equal((posted[0] as { message: string }).message, "connection lost after retries");
});

test("flushing while still down caps attempts and never re-queues endlessly", async () => {
  resetClientErrorsForTests();
  let posts = 0;
  globalThis.fetch = (async () => {
    posts += 1;
    throw new TypeError("Failed to fetch");
  }) as typeof fetch;

  report(new Error("still down"));
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(bufferedCount(), 1);

  for (let i = 0; i < 5; i++) {
    flushBuffered();
    await new Promise((resolve) => setTimeout(resolve, 0));
  }
  // One report attempt plus three flush attempts, then the item is dropped.
  assert.equal(posts, 1 + 3);
  assert.equal(bufferedCount(), 0);
});

test("the buffer holds a bounded number of undelivered reports", () => {
  resetClientErrorsForTests();
  for (let i = 0; i < QUEUE_MAX + 10; i++) {
    bufferReportForTests({
      type: "Error",
      message: `blip-${i}`,
      stack: "",
      path: "/",
    });
  }
  assert.equal(bufferedCount(), QUEUE_MAX);
});
