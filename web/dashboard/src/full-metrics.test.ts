import assert from "node:assert/strict";
import { test } from "node:test";

import { ApiError, type FullMetrics, type MinuteTotals, type SlowRequest } from "@weft/sdk";

import { asMinutes, forMinutes, plus, routersSlow, together, whyMissing } from "./full-metrics.ts";

const HOUR = 3_600_000;

function totals(requests: number, p95_us = 1_000, extra: Partial<MinuteTotals> = {}): MinuteTotals {
  return {
    requests,
    ok: requests,
    redirects: 0,
    client_errors: 0,
    server_errors: 0,
    p50_us: p95_us / 2,
    p95_us,
    bytes_out: requests * 10,
    ...extra,
  };
}

function slow(micros: number, at = 0): SlowRequest {
  return { at, deployment: "dpl_1", method: "GET", path: `/took/${micros}`, status: 200, micros };
}

function answer(parts: Partial<FullMetrics>): FullMetrics {
  return { from: 0, to: 14 * 24 * HOUR, step: HOUR, points: [], routes: [], slowest: [], ...parts };
}

test("adds two minutes up: counts and bytes add, latencies take the higher, CPU only where one was measured", () => {
  const sum = plus(totals(3, 2_000, { cpu_ms: 5 }), totals(4, 9_000));
  assert.equal(sum.requests, 7);
  assert.equal(sum.bytes_out, 70);
  assert.equal(sum.p95_us, 9_000);
  assert.equal(sum.p50_us, 4_500);
  assert.equal(sum.cpu_ms, 5);
  assert.equal("memory_mb" in sum, false, "nobody measured it");
});

test("adds servers' answers up as weft metrics --full does", () => {
  const a = answer({
    from: 10,
    points: [
      { at: 2 * HOUR, totals: totals(5, 4_000) },
      { at: 0, totals: totals(1) },
    ],
    routes: [
      { route: "/orders/:id", totals: totals(5, 4_000) },
      { route: "/", totals: totals(1) },
    ],
    slowest: [slow(900, 2), slow(30)],
  });
  const b = answer({
    from: 5,
    step: 2 * HOUR,
    points: [{ at: 2 * HOUR, totals: totals(2, 7_000) }],
    routes: [
      { route: "/", totals: totals(6) },
      { route: "/about", totals: totals(1) },
    ],
    slowest: [slow(900, 1), slow(400)],
  });
  const both = together([a, b]);
  assert.ok(both);
  assert.equal(both.from, 5);
  assert.equal(both.step, 2 * HOUR);
  assert.deepEqual(
    both.points.map((p) => [p.at, p.totals.requests, p.totals.p95_us]),
    [
      [0, 1, 1_000],
      [2 * HOUR, 7, 7_000],
    ],
  );
  assert.deepEqual(
    both.routes.map((r) => [r.route, r.totals.requests]),
    [
      ["/", 7],
      ["/orders/:id", 5],
      ["/about", 1],
    ],
  );
  assert.deepEqual(
    both.slowest.map((s) => [s.micros, s.at]),
    [
      [900, 1],
      [900, 2],
      [400, 0],
      [30, 0],
    ],
    "slowest first, the earlier first where two took as long",
  );
});

test("holds the lists to what one answer names: 50 routes and 20 requests", () => {
  const routes = Array.from({ length: 40 }, (_, i) => ({ route: `/r${i}`, totals: totals(i + 1) }));
  const both = together([
    answer({ routes: routes.slice(0, 30), slowest: Array.from({ length: 15 }, (_, i) => slow(i)) }),
    answer({ routes: routes.slice(10), slowest: Array.from({ length: 15 }, (_, i) => slow(100 + i)) }),
  ]);
  assert.ok(both);
  assert.equal(both.routes.length, 40, "the 20 both named once each");
  assert.deepEqual([both.routes[0]?.route, both.routes[0]?.totals.requests], ["/r29", 60], "added up across both");
  assert.equal(both.slowest.length, 20);
  assert.equal(both.slowest[0]?.micros, 114);
  assert.equal(both.slowest.at(-1)?.micros, 10);
  const many = together([
    answer({ routes: Array.from({ length: 60 }, (_, i) => ({ route: `/m${i}`, totals: totals(1) })) }),
  ]);
  assert.equal(many?.routes.length, 50);
});

test("has nothing to add up when no server answered", () => {
  assert.equal(together([]), undefined);
});

test("draws points as the minutes they start, and asks a link for a period", () => {
  const [first] = asMinutes(answer({ points: [{ at: HOUR, totals: totals(3) }] }));
  assert.equal(first?.at, HOUR);
  assert.equal(first?.requests, 3);
  assert.equal(
    forMinutes("https://shop.weft.app/.weft/metrics?grant=g", 20_160),
    "https://shop.weft.app/.weft/metrics?grant=g&minutes=20160",
  );
});

test("says why a server's part is missing", () => {
  assert.equal(whyMissing(new ApiError(404, "router", "its router answered 404")), "its router answered 404");
  const unreadable = "its router's answer could not be read";
  assert.equal(whyMissing(new ApiError(0, "unreadable", unreadable)), unreadable);
  assert.equal(whyMissing(new TypeError("Failed to fetch")), "its router did not answer");
});

test("names the servers whose routers are slow, however many", () => {
  assert.equal(routersSlow(["srv_a"]), "The router of srv_a is slow to answer.");
  assert.equal(routersSlow(["srv_a", "srv_b"]), "The routers of srv_a and srv_b are slow to answer.");
  assert.equal(routersSlow(["srv_a", "srv_b", "srv_c"]), "The routers of srv_a, srv_b and srv_c are slow to answer.");
});
