import assert from "node:assert/strict";
import { test } from "node:test";

import type { MinuteView } from "@weft/sdk";

import { PERIODS, periodOf } from "./metrics-periods.ts";
import {
  bars,
  count,
  cpu,
  edges,
  latency,
  memoryNote,
  MINUTE_MS,
  per,
  readout,
  share,
  size,
  span,
  totals,
} from "./metrics-words.ts";
import { stamp } from "./stamp.ts";

/** 14:00 UTC on some day. */
const TWO = 29_414_280 * MINUTE_MS;

function minute(at: number, counts: Partial<MinuteView> = {}): MinuteView {
  return {
    at,
    requests: 0,
    ok: 0,
    redirects: 0,
    client_errors: 0,
    server_errors: 0,
    p50_us: 0,
    p95_us: 0,
    bytes_out: 0,
    ...counts,
  };
}

test("takes the period the address names, or the last hour", () => {
  assert.equal(periodOf("6").hours, 6);
  assert.equal(periodOf("24").perBar, 15);
  assert.equal(periodOf(null).hours, 1);
  assert.equal(periodOf("7").hours, 1, "a period nobody offers");
  assert.equal(periodOf("336").fromServers, true, "two weeks, which only the servers keep");
  assert.equal(periodOf("24").fromServers, false);
});

test("gives a time from today alone, and one from before with its day", () => {
  assert.equal(stamp(TWO - 5 * MINUTE_MS, TWO, "UTC"), "13:55");
  assert.equal(stamp(TWO - 15 * 60 * MINUTE_MS, TWO, "UTC"), "Wed 3 Dec 23:00");
});

test("says how long a bar is, in minutes or hours", () => {
  assert.deepEqual(
    ["1", "6", "168", "336"].map((hours) => per(periodOf(hours))),
    ["minute", "5 minutes", "2 hours", "4 hours"],
  );
});

test("gathers two weeks of hours into 84 bars of four hours each, a bar of hours named with its day", () => {
  const fortnight = periodOf("336");
  const hour = (back: number, requests: number) =>
    minute(TWO - back * 60 * MINUTE_MS, { requests, ok: requests, p95_us: 1_000 * back });
  const drawn = bars([hour(1, 4), hour(3, 6), hour(10 * 24, 900), hour(15 * 24, 1)], fortnight, TWO + 30_000);
  assert.equal(drawn.length, 84);
  assert.equal(
    drawn.reduce((sum, bar) => sum + bar.requests, 0),
    910,
    "all but what is older than two weeks",
  );
  const newest = [...drawn].reverse().find((bar) => bar.requests > 0);
  assert.ok(newest);
  assert.equal(newest.requests, 4, "13:00 falls in the bar from 12:00, 11:00 in the one before");
  assert.equal(span(newest, fortnight, "UTC"), "Thu 4 Dec 12:00–16:00");
  assert.equal(drawn[drawn.indexOf(newest) - 1]?.requests, 6);
});

test("gathers a period's minutes into bars up to now, oldest first, empty where nothing was counted", () => {
  const now = TWO + 30_000;
  const counted = [
    minute(TWO - 59 * MINUTE_MS, { requests: 2, ok: 2, p95_us: 900 }),
    minute(TWO - 60 * MINUTE_MS, { requests: 9, ok: 9 }),
    minute(TWO, { requests: 5, ok: 1, redirects: 1, client_errors: 2, server_errors: 1, p95_us: 4_000 }),
  ];
  const hour = bars(counted, periodOf("1"), now);
  assert.equal(hour.length, 60);
  assert.deepEqual(hour[0], {
    at: TWO - 59 * MINUTE_MS,
    requests: 2,
    answered: 2,
    clientErrors: 0,
    serverErrors: 0,
    p50: 0,
    p95: 900,
  });
  assert.deepEqual(hour[59], {
    at: TWO,
    requests: 5,
    answered: 2,
    clientErrors: 2,
    serverErrors: 1,
    p50: 0,
    p95: 4_000,
  });
  assert.equal(hour[30]?.p95, undefined, "no requests, no latency");
  assert.equal(hour[30]?.p50, undefined);
  assert.equal(
    hour.reduce((sum, bar) => sum + bar.requests, 0),
    7,
    "the minute before the period is left out",
  );
});

test("a bar of several minutes adds their counts and keeps the slowest p95", () => {
  const counted = [
    minute(TWO, { requests: 3, ok: 3, p95_us: 2_000 }),
    minute(TWO + 4 * MINUTE_MS, { requests: 1, server_errors: 1, p95_us: 9_000 }),
    minute(TWO + 5 * MINUTE_MS, { requests: 4, ok: 4, p95_us: 100 }),
  ];
  const six = bars(counted, periodOf("6"), TWO + 7 * MINUTE_MS);
  assert.equal(six.length, 72);
  assert.deepEqual(six.slice(-2), [
    { at: TWO, requests: 4, answered: 3, clientErrors: 0, serverErrors: 1, p50: 0, p95: 9_000 },
    { at: TWO + 5 * MINUTE_MS, requests: 4, answered: 4, clientErrors: 0, serverErrors: 0, p50: 0, p95: 100 },
  ]);
});

test("sums the period, with the newest memory and the slowest minute", () => {
  const all = totals([
    minute(TWO, {
      requests: 3,
      client_errors: 1,
      server_errors: 1,
      p95_us: 7_000,
      bytes_out: 2_048,
      cpu_ms: 40,
      memory_mb: 90,
    }),
    minute(TWO + MINUTE_MS, { requests: 2, p95_us: 3_000, bytes_out: 1_024, cpu_ms: 10, memory_mb: 64 }),
    minute(TWO + 2 * MINUTE_MS, { cpu_ms: 0 }),
  ]);
  assert.deepEqual(all, {
    requests: 5,
    clientErrors: 1,
    serverErrors: 1,
    bytesOut: 3_072,
    slowestP95: 7_000,
    cpuMs: 50,
    memoryNow: 64,
  });
  const unmeasured = totals([minute(TWO)]);
  assert.equal(unmeasured.slowestP95, undefined);
  assert.equal(unmeasured.cpuMs, undefined, "a runtime that cannot tell is not a zero");
  assert.equal(unmeasured.memoryNow, undefined);
});

test("says each number the way a person reads it", () => {
  assert.deepEqual([count(0), count(9_999), count(12_900), count(4_200_000)], ["0", "9,999", "12.9K", "4.2M"]);
  assert.deepEqual(
    [latency(640), latency(1_520), latency(120_400), latency(2_100_000)],
    ["640 µs", "1.5 ms", "120 ms", "2.1 s"],
  );
  assert.deepEqual(
    [size(34), size(3_500), size(12_582_912), size(1_288_490_189)],
    ["34 B", "3.4 KB", "12 MB", "1.2 GB"],
  );
  assert.deepEqual([cpu(9), cpu(1_240), cpu(210_000)], ["9 ms", "1.2 s", "3.5 min"]);
  assert.deepEqual([share(0, 10), share(1, 2_000), share(1, 250), share(3, 25)], ["none", "under 0.1%", "0.4%", "12%"]);
});

test("ends the chart at the newest minute counted when it is later than the time the page read", () => {
  // The page reads the time as it opens and again every so often; a minute its next read brings may be newer.
  const drawn = bars(
    [minute(TWO, { requests: 3 }), minute(TWO + MINUTE_MS, { requests: 7 })],
    periodOf("1"),
    TWO + 30_000,
  );
  assert.equal(drawn.length, 60);
  assert.equal(drawn.at(-1)?.at, TWO + MINUTE_MS);
  assert.deepEqual(
    drawn.slice(-2).map((bar) => bar.requests),
    [3, 7],
  );
});

test("charts of current figures go from the period ago to now", () => {
  for (const period of PERIODS) {
    const over = `over ${period.phrase}`;
    assert.deepEqual(edges(bars([], period, TWO), period, TWO), { from: `${period.label} ago`, to: "now", over });
  }
});

test("charts of old figures go between two times, each with its day when that is not today", () => {
  const read = TWO + 7 * MINUTE_MS;
  const drawn = (hours: string, now: number) => {
    const period = periodOf(hours);
    const { from, to, over } = edges(bars([], period, read), period, now, read, "UTC");
    assert.equal(over, `from ${from} to ${to}`);
    return [from, to];
  };
  const soon = read + 10 * MINUTE_MS;
  // The left one is where the first bar begins.
  assert.deepEqual(drawn("1", soon), ["13:08", "14:07"]);
  assert.deepEqual(drawn("6", soon), ["08:10", "14:07"]);
  assert.deepEqual(drawn("24", soon), ["Wed 3 Dec 14:15", "14:07"]);
  assert.deepEqual(drawn("168", soon), ["Thu 27 Nov 16:00", "14:07"]);
  assert.deepEqual(drawn("336", soon), ["Thu 20 Nov 16:00", "14:07"]);
  const nextDay = read + 24 * 60 * MINUTE_MS;
  assert.deepEqual(drawn("1", nextDay), ["Thu 4 Dec 13:08", "Thu 4 Dec 14:07"]);
});

test("names a bar by its time of day, and what was counted in it", () => {
  const [bar] = bars(
    [minute(TWO, { requests: 5, ok: 2, client_errors: 2, server_errors: 1, p95_us: 4_000 })],
    periodOf("1"),
    TWO,
  ).slice(-1);
  assert.ok(bar);
  assert.equal(span(bar, periodOf("1"), "UTC"), "14:00");
  assert.equal(span(bar, periodOf("6"), "UTC"), "14:00–14:05");
  assert.equal(readout(bar, periodOf("1"), "UTC"), "14:00 · 5 requests, 2 4xx, 1 5xx · p50 0 µs → p95 4.0 ms");
  const quiet = { ...bar, requests: 1, answered: 1, clientErrors: 0, serverErrors: 0, p50: 400, p95: 640 };
  assert.equal(readout(quiet, periodOf("1"), "UTC"), "14:00 · 1 request · p50 400 µs → p95 640 µs");
  const none = { ...bar, requests: 0, answered: 0, clientErrors: 0, serverErrors: 0, p50: undefined, p95: undefined };
  assert.equal(readout(none, periodOf("1"), "UTC"), "14:00 · no requests");
});

test("says the fullest instance beside its limit, production's before the previews'", () => {
  const of = (used_mb: number, limit_mb: number) => ({ used_mb, limit_mb, at: TWO });
  const [production, previews] = [of(84, 512), of(61, 256)];
  const note = (fullest: object, memoryNow?: number) => memoryNote({ minutes: [], ...fullest }, memoryNow);
  assert.deepEqual(note({ fullest_production: production, fullest_previews: previews }, 90), {
    text: "fullest instance 84 of 512 MB",
    nearlyFull: false,
  });
  assert.equal(note({ fullest_previews: previews }, 90).text, "fullest preview 61 of 256 MB");
  assert.equal(note({}, 90).text, "latest", "an agent of the release before measured none");
  assert.equal(note({}).text, "not measured on this server");
});

test("calls an instance nearly full from nine tenths of its limit on", () => {
  const note = (used_mb: number) =>
    memoryNote({ minutes: [], fullest_production: { used_mb, limit_mb: 500, at: TWO } }, 90);
  assert.deepEqual(note(449), { text: "fullest instance 449 of 500 MB", nearlyFull: false });
  assert.deepEqual(note(450), { text: "fullest instance 450 of 500 MB, nearly full", nearlyFull: true });
});
