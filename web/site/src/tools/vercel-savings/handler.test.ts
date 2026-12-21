import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { handleVercelSavings, toolSource } from "./handler.ts";
import { IpRateLimiter } from "./rate-limit.ts";

function post(body: unknown, headers: Record<string, string> = {}): Request {
  return new Request("https://weft.sh/api/tools/vercel-savings", {
    method: "POST",
    headers: { "content-type": "application/json", ...headers },
    body: JSON.stringify(body),
  });
}

describe("handleVercelSavings", () => {
  it("answers OPTIONS with CORS headers", async () => {
    const response = await handleVercelSavings(
      new Request("https://weft.sh/api/tools/vercel-savings", { method: "OPTIONS" }),
    );
    assert.equal(response.status, 204);
    assert.equal(response.headers.get("access-control-allow-origin"), "*");
  });

  it("returns 400 with schema hints for a bad body", async () => {
    const response = await handleVercelSavings(post({ team_seats: "x" }), {
      track: async () => undefined,
    });
    assert.equal(response.status, 400);
    const body = await response.json();
    assert.ok(body.schema?.properties?.team_seats);
  });

  it("returns a savings breakdown and tags agent-api by default", async () => {
    let tracked: { source: string; user_agent: string } | undefined;
    const response = await handleVercelSavings(
      post({ team_seats: 2, monthly_bandwidth_gb: 50 }, { "user-agent": "curl/8" }),
      {
        track: async (event) => {
          tracked = event;
        },
      },
    );
    assert.equal(response.status, 200);
    const body = await response.json();
    assert.equal(body.source, "agent-api");
    assert.ok(typeof body.savings.monthly_usd === "number");
    assert.equal(tracked?.source, "agent-api");
    assert.equal(tracked?.user_agent, "curl/8");
  });

  it("tags web-widget from the header", async () => {
    const response = await handleVercelSavings(
      post({ team_seats: 1, monthly_bandwidth_gb: 10 }, { "x-weft-tool-source": "web-widget" }),
      { track: async () => undefined },
    );
    assert.equal((await response.json()).source, "web-widget");
  });

  it("rate-limits a chatty IP", async () => {
    const limiter = new IpRateLimiter({ requests: 2, windowMs: 60_000 });
    const opts = { limiter, track: async () => undefined, now: () => 5_000 };
    assert.equal(
      (await handleVercelSavings(post({ team_seats: 1, monthly_bandwidth_gb: 1 }, { "x-real-ip": "9.9.9.9" }), opts))
        .status,
      200,
    );
    assert.equal(
      (await handleVercelSavings(post({ team_seats: 1, monthly_bandwidth_gb: 1 }, { "x-real-ip": "9.9.9.9" }), opts))
        .status,
      200,
    );
    const refused = await handleVercelSavings(
      post({ team_seats: 1, monthly_bandwidth_gb: 1 }, { "x-real-ip": "9.9.9.9" }),
      opts,
    );
    assert.equal(refused.status, 429);
    assert.ok(refused.headers.get("retry-after"));
  });
});

describe("toolSource", () => {
  it("defaults to agent-api", () => {
    assert.equal(toolSource(new Request("https://weft.sh/api/tools/vercel-savings")), "agent-api");
  });
});
