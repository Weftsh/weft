import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { calculateVercelSavings, recommendServers } from "./calculate.ts";
import {
  DO_DROPLET_USD,
  VERCEL_SEAT_USD,
  VERCEL_USAGE_CREDIT_USD,
  WEFT_BASE_USD,
  WEFT_EXTRA_SERVER_USD,
} from "./rates.ts";

describe("calculateVercelSavings", () => {
  it("prices a small team under Vercel credit with Weft cheaper when seats dominate", () => {
    const result = calculateVercelSavings({
      team_seats: 3,
      monthly_bandwidth_gb: 100,
      function_gb_hours: 10,
      function_invocations: 100_000,
      image_optimizations: 100,
      build_minutes: 30,
    });
    assert.equal(result.vercel.seats_usd, 3 * VERCEL_SEAT_USD);
    assert.equal(result.vercel.bandwidth_usd, 0);
    assert.ok(result.vercel.usage_credit_applied_usd <= VERCEL_USAGE_CREDIT_USD);
    assert.equal(result.weft.servers, 1);
    assert.equal(result.weft.platform_usd, WEFT_BASE_USD);
    assert.equal(result.weft.droplet.total_usd, DO_DROPLET_USD);
    assert.equal(result.weft.total_usd, WEFT_BASE_USD + DO_DROPLET_USD);
    assert.equal(result.savings.monthly_usd, result.vercel.total_usd - result.weft.total_usd);
    assert.equal(result.savings.annual_usd, Math.round(result.savings.monthly_usd * 12 * 100) / 100);
  });

  it("charges bandwidth overage past 1 TB and recommends more servers for heavy transfer", () => {
    const result = calculateVercelSavings({
      team_seats: 1,
      monthly_bandwidth_gb: 2048,
      function_gb_hours: 0,
      function_invocations: 0,
      image_optimizations: 0,
      build_minutes: 0,
    });
    assert.equal(result.vercel.bandwidth_usd, 1024 * 0.15);
    assert.equal(result.weft.servers, 5);
    assert.equal(result.weft.platform_usd, WEFT_BASE_USD + 3 * WEFT_EXTRA_SERVER_USD);
  });

  it("honours server_count overrides", () => {
    const result = calculateVercelSavings({
      team_seats: 1,
      monthly_bandwidth_gb: 10,
      function_gb_hours: 0,
      function_invocations: 0,
      image_optimizations: 0,
      build_minutes: 0,
      server_count: 4,
    });
    assert.equal(result.weft.servers, 4);
    assert.match(result.weft.droplet.rationale, /server_count=4/);
  });

  it("is deterministic for the same input", () => {
    const input = {
      team_seats: 2,
      monthly_bandwidth_gb: 1500,
      function_gb_hours: 200,
      function_invocations: 5_000_000,
      image_optimizations: 20_000,
      build_minutes: 120,
    };
    assert.deepEqual(calculateVercelSavings(input), calculateVercelSavings(input));
  });
});

describe("recommendServers", () => {
  it("never recommends fewer than one server", () => {
    assert.equal(
      recommendServers({
        team_seats: 1,
        monthly_bandwidth_gb: 0,
        function_gb_hours: 0,
        function_invocations: 0,
        image_optimizations: 0,
        build_minutes: 0,
      }).count,
      1,
    );
  });
});
