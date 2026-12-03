import assert from "node:assert/strict";
import { test } from "node:test";

import type { Deployment, EnvVar } from "@weft/sdk";

import { appliesIn, awaitsDeploy } from "./variable-words.ts";

const production: Deployment = {
  id: "rev_1",
  branch: "main",
  status: "ready",
  production: true,
  url: "https://shop.weft.sh",
  created_at: 1_000,
};

const variable = (environments: string[], updated_at: number): EnvVar => ({ name: "KEY", environments, updated_at });

test("a variable says where it applies in one phrase, and marks the exception with only", () => {
  assert.equal(appliesIn(["production", "preview"]), "Production and previews");
  assert.equal(appliesIn(["production"]), "Production only");
  assert.equal(appliesIn(["preview"]), "Previews only");
});

test("a variable set for production since its deploy is one production does not have yet", () => {
  assert.equal(awaitsDeploy(variable(["production"], 2_000), production), true);
  assert.equal(awaitsDeploy(variable(["production", "preview"], 500), production), false);
});

test("a variable for previews alone, or a project production has never served, waits on nothing", () => {
  assert.equal(awaitsDeploy(variable(["preview"], 2_000), production), false);
  assert.equal(awaitsDeploy(variable(["production"], 2_000), undefined), false);
});
