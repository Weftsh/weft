import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { calculatePaasBill, recommendServers } from "./calculate.ts";
import { DO_DROPLET_USD, WEFT_BASE_USD } from "../vercel-savings/rates.ts";

describe("calculatePaasBill", () => {
  it("prices a small stack and keeps Weft under the cheapest PaaS when seats dominate", () => {
    const result = calculatePaasBill({
      web_services: 1,
      workers: 1,
      service_size: "standard",
      postgres: "starter",
      redis: "none",
      monthly_bandwidth_gb: 50,
      team_seats: 3,
    });
    assert.ok(result.railway.total_usd > 0);
    assert.ok(result.render.total_usd > 0);
    assert.ok(result.heroku.total_usd > 0);
    assert.equal(result.weft.servers, 1);
    assert.equal(result.weft.total_usd, WEFT_BASE_USD + DO_DROPLET_USD);
    const cheapest = Math.min(result.railway.total_usd, result.render.total_usd, result.heroku.total_usd);
    assert.equal(result.savings_vs_cheapest.monthly_usd, Math.round((cheapest - result.weft.total_usd) * 100) / 100);
    assert.ok(result.weft.total_usd < cheapest);
  });

  it("recommends more servers for heavy bandwidth and honour overrides", () => {
    const heavy = recommendServers({
      web_services: 1,
      workers: 0,
      service_size: "starter",
      postgres: "none",
      redis: "none",
      monthly_bandwidth_gb: 2000,
      team_seats: 1,
    });
    assert.equal(heavy.count, 4);
    const overridden = calculatePaasBill({
      web_services: 1,
      workers: 0,
      service_size: "starter",
      postgres: "none",
      redis: "none",
      monthly_bandwidth_gb: 10,
      team_seats: 1,
      server_count: 3,
    });
    assert.equal(overridden.weft.servers, 3);
    assert.match(overridden.weft.droplet_rationale, /override of 3 servers/);
    const light = recommendServers({
      web_services: 1,
      workers: 0,
      service_size: "starter",
      postgres: "none",
      redis: "none",
      monthly_bandwidth_gb: 10,
      team_seats: 1,
    });
    assert.equal(light.count, 1);
    assert.match(light.rationale, /1 server covers/);
  });

  it("adds managed data lines only when selected", () => {
    const none = calculatePaasBill({
      web_services: 1,
      workers: 0,
      service_size: "starter",
      postgres: "none",
      redis: "none",
      monthly_bandwidth_gb: 10,
      team_seats: 1,
    });
    assert.ok(!none.railway.lines.some((l) => l.label.startsWith("Postgres")));
    const withData = calculatePaasBill({
      web_services: 1,
      workers: 0,
      service_size: "starter",
      postgres: "pro",
      redis: "standard",
      monthly_bandwidth_gb: 10,
      team_seats: 1,
    });
    assert.ok(withData.railway.lines.some((l) => l.label.startsWith("Postgres")));
    assert.ok(withData.railway.lines.some((l) => l.label.startsWith("Redis")));
  });
});
