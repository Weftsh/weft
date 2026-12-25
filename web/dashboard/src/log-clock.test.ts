import assert from "node:assert/strict";
import { test } from "node:test";

import { clock } from "./log-clock.ts";

const NOW = Date.UTC(2026, 11, 3, 12, 0, 0);

test("gives a log line's time of day to the second, on a 24-hour clock", () => {
  assert.equal(clock(NOW + 3 * 3_600_000 + 7_000, "UTC"), "15:00:07");
  assert.equal(clock(NOW - 12 * 3_600_000, "UTC"), "00:00:00");
});
