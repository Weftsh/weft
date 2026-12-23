import assert from "node:assert/strict";
import { test } from "node:test";

import { forPeriodShown } from "./period-shown.ts";

const page = "http://127.0.0.1:4710/project/?name=metrics-silent&tab=metrics";
const router = "https://srv.example/.weft/metrics?grant=made-up";

// CI run 51357539896: the last hour's read, given up a moment before, was taken for the 14 days', so the scenario's
// 11 seconds passed before the page had asked the router it was to call slow.
test("a router still asked for the last hour is not the one asked for the 14 days just chosen", () => {
  assert.equal(forPeriodShown(`${router}&minutes=60`, `${page}&hours=336`), false);
  assert.equal(forPeriodShown(`${router}&minutes=20160`, `${page}&hours=336`), true);
});

test("a page whose address names no period shows the last hour", () => {
  assert.equal(forPeriodShown(`${router}&minutes=60`, page), true);
  assert.equal(forPeriodShown(`${router}&minutes=20160`, page), false);
});

test("a read that names no period is for whatever the page shows", () => {
  assert.equal(forPeriodShown("http://127.0.0.1:4710/v1/servers", "http://127.0.0.1:4710/servers/"), true);
  assert.equal(forPeriodShown("http://127.0.0.1:4710/v1/projects/a/metrics/full", `${page}&hours=336`), true);
});
