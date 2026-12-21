import assert from "node:assert/strict";
import { test } from "node:test";

import type { BillingView } from "@weft/sdk";

import { details, headline, next, PRICE, waitsForPlan, withoutCommand } from "./plan-words.ts";

const JANUARY_3 = Date.UTC(2027, 0, 3, 12);
const on: BillingView = {
  bills: true,
  says: "on: 3 servers, $8.00 a month",
  standing: "active",
  servers: 3,
  monthly_cents: 800,
  currency: "USD",
  period_end: JANUARY_3,
  may_deploy: true,
};

test("heads the tab with the line weft billing prints, less the command the CLI runs next", () => {
  assert.equal(headline("on: 1 server, $5.00 a month"), "On: 1 server, $5.00 a month");
  assert.equal(
    headline("lapsed: new deploys and servers wait for a card (weft billing checkout)"),
    "Lapsed: new deploys and servers wait for a card",
  );
});

test("offers Stripe's portal while the plan is on, and checkout while it is not", () => {
  assert.equal(next(on), "portal");
  assert.equal(next({ ...on, standing: "past_due" }), "portal");
  for (const standing of ["none", "incomplete", "lapsed"] as const) assert.equal(next({ ...on, standing }), "checkout");
});

test("says what the plan counts and when it renews or ends, or what it costs while it is off", () => {
  assert.equal(details(on, "UTC"), "3 servers connected · renews January 3, 2027");
  assert.equal(
    details({ ...on, servers: 1, ends_at_period_end: true }, "UTC"),
    "1 server connected · ends January 3, 2027",
  );
  assert.equal(details({ ...on, standing: "past_due", period_end: undefined }), "3 servers connected");
  assert.equal(details({ ...on, standing: "lapsed" }), PRICE);
});

test("tells a refusal that waits for the plan from the rest", () => {
  const third = "A third server needs a plan: $5 a month with 2 servers, $3 for each after (weft billing checkout)";
  assert.equal(waitsForPlan(third), true);
  assert.equal(withoutCommand(third), "A third server needs a plan: $5 a month with 2 servers, $3 for each after");
  assert.equal(waitsForPlan("there is no project shop"), false);
  assert.equal(withoutCommand("there is no project shop"), "there is no project shop");
});

test("heads the tab with the discounted price and the discount, as weft billing says them", () => {
  assert.equal(
    headline("on: 2 servers, $0.00 a month (100% off forever)"),
    "On: 2 servers, $0.00 a month (100% off forever)",
  );
  assert.equal(
    headline("on: 3 servers, $1.60 a month (80% off forever)"),
    "On: 3 servers, $1.60 a month (80% off forever)",
  );
  assert.equal(
    headline("on until the period ends, then off: 2 servers, $1.00 a month (80% off forever)"),
    "On until the period ends, then off: 2 servers, $1.00 a month (80% off forever)",
  );
});
