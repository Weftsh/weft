import assert from "node:assert/strict";
import { test } from "node:test";

import type { Deployment, EnvVar } from "@weft/sdk";

import { afterSet, appliesIn, awaitsDeploy } from "./variable-words.ts";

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

test("setting a variable says what it deployed again so it takes effect", () => {
  const redeploy = (environment: "production" | "preview", branch: string) => ({
    environment,
    branch,
    commit: "abc123",
    url: "https://shop.weft.sh",
  });
  const changed = { name: "KEY", environments: ["production", "preview"] };
  assert.equal(
    afterSet({ ...changed, redeploys: [redeploy("production", "main"), redeploy("preview", "feature/login")] }),
    "Set KEY for production and previews. Deploying production and the preview of feature/login again so they take it.",
  );
  assert.equal(
    afterSet({ ...changed, environments: ["production"], redeploys: [redeploy("production", "main")] }),
    "Set KEY for production. Deploying production again so it takes it.",
  );
});

test("setting a variable with nothing to deploy again says when it applies, or why it waits", () => {
  assert.equal(
    afterSet({ name: "KEY", environments: ["preview"] }),
    "Set KEY for previews. It applies from the next deploy.",
  );
  assert.equal(
    afterSet({ name: "KEY", environments: ["production"], kept: ["Nothing was deployed again: the plan is needed"] }),
    "Set KEY for production. Nothing was deployed again: the plan is needed.",
  );
});

test("an edit says where it removed the value, or that nothing changed", () => {
  assert.equal(
    afterSet({ name: "KEY", environments: ["production"], unchanged: ["production"], removed_from: ["preview"] }),
    "Set KEY for production and removed it from previews. It applies from the next deploy.",
  );
  assert.equal(
    afterSet({ name: "KEY", environments: ["production", "preview"], unchanged: ["production", "preview"] }),
    "KEY is as it was: it keeps its value for production and previews.",
  );
});
