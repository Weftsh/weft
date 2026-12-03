import assert from "node:assert/strict";
import { test } from "node:test";

import { ago } from "./when.ts";

// The API's times are milliseconds since the Unix epoch (`Timestamp::as_millis`), as `Date.now()` is.
const NOW = Date.UTC(2026, 11, 3, 12, 0, 0);

test("says how long ago a time the API gave was, in the unit a person would use", () => {
  assert.equal(ago(NOW - 30_000, NOW), "30 seconds ago");
  assert.equal(ago(NOW - 5 * 60_000, NOW), "5 minutes ago");
  assert.equal(ago(NOW - 3 * 3_600_000, NOW), "3 hours ago");
  assert.equal(ago(NOW - 86_400_000, NOW), "yesterday");
  assert.equal(ago(NOW, NOW), "now");
});
