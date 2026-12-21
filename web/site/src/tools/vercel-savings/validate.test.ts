import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { validateVercelSavingsInput } from "./validate.ts";

describe("validateVercelSavingsInput", () => {
  it("accepts a minimal valid body and defaults optional fields to zero", () => {
    const ok = validateVercelSavingsInput({ team_seats: 2, monthly_bandwidth_gb: 40 });
    assert.ok(!("error" in ok));
    assert.deepEqual(ok, {
      team_seats: 2,
      monthly_bandwidth_gb: 40,
      function_gb_hours: 0,
      function_invocations: 0,
      image_optimizations: 0,
      build_minutes: 0,
    });
  });

  it("returns schema hints when required fields are missing", () => {
    const bad = validateVercelSavingsInput({});
    assert.ok("error" in bad);
    assert.equal(bad.fields?.team_seats, "required");
    assert.equal(bad.fields?.monthly_bandwidth_gb, "required");
    assert.equal(bad.schema.required[0], "team_seats");
  });

  it("refuses unknown fields and out-of-range numbers", () => {
    const unknown = validateVercelSavingsInput({ team_seats: 1, monthly_bandwidth_gb: 1, surprise: true });
    assert.ok("error" in unknown);
    assert.match(unknown.error, /Unknown field/);

    const range = validateVercelSavingsInput({ team_seats: 0, monthly_bandwidth_gb: -1 });
    assert.ok("error" in range);
    assert.match(range.fields?.team_seats ?? "", /between/);
  });

  it("refuses non-objects", () => {
    const bad = validateVercelSavingsInput([]);
    assert.ok("error" in bad);
    assert.match(bad.error, /JSON object/);
  });
});
