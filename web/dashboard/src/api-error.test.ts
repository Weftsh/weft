// Which failed reads a page offers to make again (`mends`).

import assert from "node:assert/strict";
import { test } from "node:test";

import { ApiError } from "@weft/sdk";

import { mends } from "./api-error.ts";

const failed = (status: number) => mends(new ApiError(status, "code", "why"));

test("no answer, one that cannot be read, a fault of the server's, a wait too long and one read too many are worth another try", () => {
  assert.deepEqual(
    [0, 200, 408, 429, 500, 502, 503, 504].filter((status) => !failed(status)),
    [],
  );
});

test("what the API said no to is not", () => {
  assert.deepEqual([400, 401, 402, 403, 404, 409, 410, 422].filter(failed), []);
});
