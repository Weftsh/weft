import assert from "node:assert/strict";
import { test } from "node:test";

import type { UptimeView } from "@weft/sdk";

import { duration, localTime, standing } from "./uptime-words.ts";

const view: UptimeView = {
  url: "https://shop-1757ems0.weft.cx/",
  answered: 1439,
  checked: 1440,
  checks: [],
  outages: [],
};
const MINUTE = 60_000;
// 22:52 UTC on 20 December 2026, which is 17:52 in New York.
const SINCE = Date.UTC(2026, 11, 20, 22, 52);

test("says nothing before the first check", () => {
  assert.equal(standing(view, SINCE), undefined);
});

test("says up, and what the day's checks found when pointed at", () => {
  assert.deepEqual(standing({ ...view, status: "up", since: 5 }, SINCE), {
    tone: "good",
    text: "Up",
    title: "Production answers: 1439 of 1440 checks in the last 24 hours found it up.",
  });
});

test("says how long it has been down, and since when in the reader's time zone, and why", () => {
  const outages = [{ started: SINCE, reason: "502" }];
  const said = standing({ ...view, status: "down", since: SINCE, outages }, SINCE + 7 * MINUTE);
  assert.equal(said?.text, "Down for 7m");
  assert.equal(said?.tone, "bad");
  assert.match(said?.detail ?? "", /^Production is down: checks find 502, since \d\d:\d\d .+/);
  assert.equal(said?.title, said?.detail);
  assert.equal(localTime(SINCE, SINCE, "America/New_York"), "17:52 GMT-5");
  assert.equal(localTime(SINCE, SINCE, "UTC"), "22:52 UTC");
  assert.equal(localTime(SINCE, SINCE + 2 * 24 * 60 * MINUTE, "UTC"), "20 Dec, 22:52 UTC");
  // Seven minutes later and another day: midnight is what counts, in the reader's zone.
  const late = Date.UTC(2026, 11, 20, 23, 55);
  assert.equal(localTime(late, late + 7 * MINUTE, "UTC"), "20 Dec, 23:55 UTC");
  assert.equal(localTime(late, late + 7 * MINUTE, "America/New_York"), "18:55 GMT-5");
});

test("says how long in minutes, hours and days", () => {
  assert.equal(duration(0, 30_000), "under a minute");
  assert.equal(duration(0, 59 * MINUTE), "59m");
  assert.equal(duration(0, 60 * MINUTE), "1h");
  assert.equal(duration(0, 49 * 60 * MINUTE), "2d");
  assert.equal(duration(MINUTE, 0), "under a minute");
});
