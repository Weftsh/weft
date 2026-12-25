import assert from "node:assert/strict";
import { test } from "node:test";

import { ago, at, clock, dayOf, iso } from "./when.ts";

// The API's times are milliseconds since the Unix epoch (`Timestamp::as_millis`), as `Date.now()` is.
const NOW = Date.UTC(2026, 11, 3, 12, 0, 0);

test("says how long ago a time the API gave was, in the unit a person would use", () => {
  assert.equal(ago(NOW - 30_000, NOW), "30 seconds ago");
  assert.equal(ago(NOW - 5 * 60_000, NOW), "5 minutes ago");
  assert.equal(ago(NOW - 3 * 3_600_000, NOW), "3 hours ago");
  assert.equal(ago(NOW - 86_400_000, NOW), "yesterday");
});

test('says a time in the last few seconds was just now, which reads after a verb ("set just now")', () => {
  assert.equal(ago(NOW, NOW), "just now");
  assert.equal(ago(NOW - 4_000, NOW), "just now");
  assert.equal(ago(NOW + 2_000, NOW), "just now", "a server's clock a little ahead of the browser's");
  assert.equal(ago(NOW - 5_000, NOW), "5 seconds ago");
});

test("gives a log line's time of day to the second, on a 24-hour clock", () => {
  assert.equal(clock(NOW + 3 * 3_600_000 + 7_000, "UTC"), "15:00:07");
  assert.equal(clock(NOW - 12 * 3_600_000, "UTC"), "00:00:00");
});

test("says the day of a time in the reader's own time zone", () => {
  const late = Date.UTC(2026, 11, 29, 23, 30, 0);
  assert.equal(dayOf(late, "UTC"), "29 December");
  assert.equal(dayOf(late, "Europe/Stockholm"), "30 December");
  assert.equal(dayOf(late, "America/New_York"), "29 December");
});

test("gives a time as a program reads it, and nothing for one no Date holds, where toISOString throws", () => {
  assert.equal(iso(0), "1970-01-01T00:00:00.000Z");
  assert.equal(iso(NOW), "2026-12-03T12:00:00.000Z");
  assert.equal(iso(8_640_000_000_000_001), undefined);
  assert.equal(iso(Number.MAX_SAFE_INTEGER), undefined);
});

test("says times written by hand as Intl says them", () => {
  const relative = new Intl.RelativeTimeFormat("en", { numeric: "auto" });
  const units = { second: 1, minute: 60, hour: 3600, day: 86_400, month: 30 * 86_400, year: 360 * 86_400 };
  const counts = {
    second: [5, 59],
    minute: [1, 2, 59],
    hour: [1, 23],
    day: [1, 2, 29],
    month: [1, 11],
    year: [1, 2, 50],
  };
  for (const [unit, seconds] of Object.entries(units) as [keyof typeof units, number][])
    for (const count of counts[unit].flatMap((some) => [some, -some]))
      assert.equal(ago(NOW + count * seconds * 1000, NOW), relative.format(count, unit));
  // Some versions of Intl put a narrow space before AM and PM.
  const full = (millis: number) =>
    new Date(millis).toLocaleString("en", { dateStyle: "medium", timeStyle: "short" }).replace(/\s/g, " ");
  for (let hour = 0; hour < 24 * 366; hour += 25) {
    const millis = NOW + hour * 3_600_000 + hour * 60_000;
    assert.equal(at(millis), full(millis));
  }
});

test("a time no Date holds is said without failing the page", () => {
  assert.equal(at(Number.NaN), "Invalid Date");
  assert.equal(ago(Number.NaN, NOW), "some time ago");
});
