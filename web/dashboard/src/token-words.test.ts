import assert from "node:assert/strict";
import { test } from "node:test";

import { reaches, stops } from "./token-words.ts";

const NOW = 1_800_000_000_000;
const DAY = 86_400_000;

test("says what a token reaches as the CLI does", () => {
  assert.equal(reaches({ id: "t", created_at: 0, project: "shop" }), "previews of shop");
  assert.equal(reaches({ id: "t", created_at: 0, project: "shop", reach: "previews" }), "previews of shop");
  assert.equal(reaches({ id: "t", created_at: 0, project: "shop", reach: "production" }), "shop, production included");
  assert.equal(reaches({ id: "t", created_at: 0 }), "everything its person may do");
});

test("says how long a token lasts, counting part of a day as a day", () => {
  assert.equal(stops({ id: "t", created_at: 0, expires_at: NOW + 7 * DAY }, NOW), "for 7 more days");
  assert.equal(stops({ id: "t", created_at: 0, expires_at: NOW + 6 * DAY + 1 }, NOW), "for 7 more days");
  assert.equal(stops({ id: "t", created_at: 0, expires_at: NOW + 1 }, NOW), "for 1 more day");
  assert.equal(stops({ id: "t", created_at: 0, expires_at: NOW }, NOW), "stopped");
  assert.equal(stops({ id: "t", created_at: 0 }, NOW), "while its person is a member");
});
