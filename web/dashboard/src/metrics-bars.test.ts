import assert from "node:assert/strict";
import { test } from "node:test";

import {
  foldRoutes,
  latencyRange,
  OTHER_ROUTE,
  proportionalShare,
  routeShare,
  statusTone,
  TOP_ROUTES,
  type RouteCount,
} from "./metrics-bars.ts";

function route(name: string, requests: number, extra: Partial<RouteCount> = {}): RouteCount {
  return {
    route: name,
    requests,
    clientErrors: 0,
    serverErrors: 0,
    p95: 1_000,
    ...extra,
  };
}

test("a slow request's bar is proportional to the slowest in the list", () => {
  assert.equal(proportionalShare(0, 1_000), 0);
  assert.equal(proportionalShare(500, 0), 0);
  assert.equal(proportionalShare(500, 1_000), 50);
  assert.equal(proportionalShare(1_000, 1_000), 100);
  assert.equal(proportionalShare(2_000, 1_000), 100, "never past the track");
});

test("tints a slow request's bar from its HTTP status", () => {
  assert.equal(statusTone(200), "neutral");
  assert.equal(statusTone(301), "neutral");
  assert.equal(statusTone(404), "client");
  assert.equal(statusTone(499), "client");
  assert.equal(statusTone(500), "server");
  assert.equal(statusTone(503), "server");
});

test("folds the top six named routes and merges the router's (other) into Other", () => {
  const routes = [
    route("/a", 100),
    route("/b", 90),
    route("/c", 80),
    route("/d", 70),
    route("/e", 60),
    route("/f", 50),
    route("/g", 40),
    route("/h", 30),
    route(OTHER_ROUTE, 25, { clientErrors: 2, serverErrors: 1, p95: 9_000 }),
  ];
  const folded = foldRoutes(routes);
  assert.equal(folded.total, 545);
  assert.equal(folded.compact.length, TOP_ROUTES + 1);
  assert.deepEqual(
    folded.compact.map((row) => row.route),
    ["/a", "/b", "/c", "/d", "/e", "/f", "Other"],
  );
  const other = folded.compact.at(-1);
  assert.ok(other?.folded);
  assert.equal(other?.requests, 40 + 30 + 25);
  assert.equal(other?.clientErrors, 2);
  assert.equal(other?.serverErrors, 1);
  assert.equal(other?.p95, 9_000);
  assert.equal(other?.ofTotal, 95 / 545);
  assert.equal(folded.all.length, routes.length);
  assert.equal(folded.all.find((row) => row.folded)?.route, "Other");
});

test("an empty list, a lone route, and a lone (other) stay calm", () => {
  assert.deepEqual(foldRoutes([]), { total: 0, compact: [], all: [] });
  const one = foldRoutes([route("/", 12)]);
  assert.equal(one.total, 12);
  assert.equal(one.compact.length, 1);
  assert.equal(one.compact[0]?.folded, false);
  assert.equal(one.compact[0]?.ofTotal, 1);
  const onlyOther = foldRoutes([route(OTHER_ROUTE, 7, { p95: 4_000 })]);
  assert.equal(onlyOther.compact.length, 1);
  assert.equal(onlyOther.compact[0]?.route, "Other");
  assert.equal(onlyOther.compact[0]?.requests, 7);
  assert.equal(onlyOther.compact[0]?.folded, true);
});

test("fewer than six routes never invents an empty Other", () => {
  const folded = foldRoutes([route("/a", 5), route("/b", 3)]);
  assert.deepEqual(
    folded.compact.map((row) => row.route),
    ["/a", "/b"],
  );
});

test("a p50 → p95 range sits on the scale, including equal and empty cases", () => {
  assert.equal(latencyRange(undefined, 1_000, 2_000), undefined);
  assert.equal(latencyRange(500, undefined, 2_000), undefined);
  assert.equal(latencyRange(500, 1_000, 0), undefined);
  assert.deepEqual(latencyRange(500, 1_000, 2_000), { from: 0.25, to: 0.5 });
  assert.deepEqual(latencyRange(1_000, 1_000, 1_000), { from: 1, to: 1 }, "a hairline when they match");
  assert.deepEqual(latencyRange(800, 200, 1_000), { from: 0.2, to: 0.8 }, "order never matters");
  assert.deepEqual(latencyRange(0, 0, 1), { from: 0, to: 0 }, "zero latency is still a point");
});

test("says a route's share of the period the way a person reads it", () => {
  assert.equal(routeShare(0), "none");
  assert.equal(routeShare(0.75), "75%");
  assert.equal(routeShare(0.004), "0.4%");
  assert.equal(routeShare(0.0004), "under 0.1%");
});
