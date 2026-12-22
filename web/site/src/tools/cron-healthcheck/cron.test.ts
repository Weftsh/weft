import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { fieldsToExpression, parseCron } from "./cron.ts";
import { buildHealthcheck } from "./healthcheck.ts";

describe("parseCron", () => {
  it("summarises weekday mornings and returns five future runs", () => {
    const result = parseCron("0 9 * * 1-5", new Date("2026-03-02T08:00:00Z"));
    assert.equal(result.ok, true);
    assert.match(result.summary ?? "", /09:00/);
    assert.equal(result.next_runs?.length, 5);
    assert.ok(result.next_runs![0]!.includes("T09:00:00Z"));
  });

  it("rejects the wrong number of fields", () => {
    const result = parseCron("* * *");
    assert.equal(result.ok, false);
    assert.match(result.error ?? "", /five fields/);
  });

  it("round-trips fieldsToExpression", () => {
    assert.equal(
      fieldsToExpression({ minute: "*/15", hour: "*", dayOfMonth: "*", month: "*", dayOfWeek: "*" }),
      "*/15 * * * *",
    );
  });
});

describe("buildHealthcheck", () => {
  it("emits curl and platform.json for GET /health", () => {
    const result = buildHealthcheck({
      method: "GET",
      path: "health",
      expected_status: 200,
      timeout_seconds: 5,
      host: "https://shop.example.com",
      schedule: "0 3 * * *",
    });
    assert.equal(result.path, "/health");
    assert.match(result.curl, /curl/);
    assert.match(result.curl, /'https:\/\/shop\.example\.com\/health'/);
    assert.match(result.platform_json, /"\/health"/);
    assert.match(result.platform_json, /"0 3 \* \* \*"/);
  });

  it("shell-quotes URLs so query ampersands do not background curl", () => {
    const result = buildHealthcheck({
      method: "GET",
      path: "/health?token=a&verbose=1",
      expected_status: 200,
      timeout_seconds: 5,
      host: "https://shop.example.com",
    });
    assert.match(result.curl, /'https:\/\/shop\.example\.com\/health\?token=a&verbose=1'/);
  });
});
