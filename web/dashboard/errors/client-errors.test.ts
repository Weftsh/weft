import assert from "node:assert/strict";
import { test } from "node:test";

import { CLIENT_ERRORS, reportOf } from "./client-errors.ts";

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
