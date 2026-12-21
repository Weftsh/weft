import assert from "node:assert/strict";
import { test } from "node:test";

import { isTransientNetworkError, mayRetryGet } from "./get-retry.ts";

test("only GET answers of 502, 503 or 504 may be tried again", () => {
  assert.equal(mayRetryGet("GET", 503), true);
  assert.equal(mayRetryGet("GET", 502), true);
  assert.equal(mayRetryGet("GET", 504), true);
  assert.equal(mayRetryGet("GET", 500), false);
  assert.equal(mayRetryGet("GET", 404), false);
  assert.equal(mayRetryGet("GET", 401), false);
  assert.equal(mayRetryGet("POST", 503), false);
  assert.equal(mayRetryGet("PUT", 502), false);
  assert.equal(mayRetryGet("DELETE", 504), false);
  assert.equal(mayRetryGet("PATCH", 503), false);
});

test("an aborted fetch is not a transient network error", () => {
  const signal = AbortSignal.abort();
  assert.equal(isTransientNetworkError(new TypeError("Failed to fetch"), signal), false);
  const abort = new Error("aborted");
  abort.name = "AbortError";
  assert.equal(isTransientNetworkError(abort), false);
  assert.equal(isTransientNetworkError(new TypeError("Failed to fetch")), true);
});
