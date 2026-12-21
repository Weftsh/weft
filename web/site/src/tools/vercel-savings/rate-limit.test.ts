import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { IpRateLimiter } from "./rate-limit.ts";

describe("IpRateLimiter", () => {
  it("allows a burst up to the configured requests then refuses with Retry-After", () => {
    const limiter = new IpRateLimiter({ requests: 3, windowMs: 60_000 });
    const start = 1_000_000;
    assert.equal(limiter.take("1.1.1.1", start).allowed, true);
    assert.equal(limiter.take("1.1.1.1", start + 1).allowed, true);
    assert.equal(limiter.take("1.1.1.1", start + 2).allowed, true);
    const refused = limiter.take("1.1.1.1", start + 3);
    assert.equal(refused.allowed, false);
    assert.ok(refused.retryAfterSeconds >= 1);
    assert.equal(limiter.take("2.2.2.2", start + 3).allowed, true, "other IPs stay free");
  });

  it("clears between tests", () => {
    const limiter = new IpRateLimiter({ requests: 1, windowMs: 60_000 });
    assert.equal(limiter.take("a", 0).allowed, true);
    assert.equal(limiter.take("a", 1).allowed, false);
    limiter.clear();
    assert.equal(limiter.take("a", 2).allowed, true);
  });
});
