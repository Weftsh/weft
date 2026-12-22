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
  assert.equal(reaches({ id: "t", created_at: 0, client: "Claude", access: "full" }), "everything its person may do");
});

test("says what a client that only reads may read, as the CLI does", () => {
  const read = (reads?: readonly string[]) =>
    reaches({ id: "t", created_at: 0, client: "Claude", access: "read", reads });
  assert.equal(read(), "every project, to read alone");
  assert.equal(read(["shop"]), "shop, to read alone");
  assert.equal(read(["blog", "shop"]), "blog and shop, to read alone");
  assert.equal(read(["a", "b", "c", "d", "e"]), "a, b, c and 2 more, to read alone");
  assert.equal(read([]), "no project any more, to read alone");
});

test("says how long a token lasts, counting part of a day as a day", () => {
  assert.equal(stops({ id: "t", created_at: 0, expires_at: NOW + 7 * DAY }, NOW), "for 7 more days");
  assert.equal(stops({ id: "t", created_at: 0, expires_at: NOW + 6 * DAY + 1 }, NOW), "for 7 more days");
  assert.equal(stops({ id: "t", created_at: 0, expires_at: NOW + 1 }, NOW), "for 1 more day");
  assert.equal(stops({ id: "t", created_at: 0, expires_at: NOW }, NOW), "stopped");
  assert.equal(stops({ id: "t", created_at: 0 }, NOW), "while its person is a member");
});
