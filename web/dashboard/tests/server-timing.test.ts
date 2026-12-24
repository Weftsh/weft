import assert from "node:assert/strict";
import { test } from "node:test";

import { durations } from "../scripts/server-timing.mjs";

test("reads each duration of a Server-Timing header by its name", () => {
  assert.deepEqual(durations("db;dur=140.2, total;dur=151"), { db: 140.2, total: 151 });
  assert.deepEqual(durations('db;desc="3 trips, 1 ping; all";dur=70,auth;dur=0'), { db: 70, auth: 0 });
});

test("leaves out what has no duration, and answers an absent header with nothing", () => {
  assert.deepEqual(durations("miss, cache;desc=hit"), {});
  assert.deepEqual(durations(null), {});
});
