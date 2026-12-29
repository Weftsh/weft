import assert from "node:assert/strict";
import { test } from "node:test";

import type { Deployment, OverMemory } from "@weft/sdk";

import { canHaveMore, overMemoryOf, startedAgain, wentOver } from "./over-memory-words.ts";

const over: OverMemory = { last: 1_796_580_000_000, limit_mb: 128, times: 3 };

test("says which limit the app went over, and names production above the list", () => {
  assert.equal(wentOver(over, true), "Production went over its 128 MB of memory");
  assert.equal(wentOver({ ...over, limit_mb: 65_536 }, false), "Went over its 65,536 MB of memory");
});

test("says how often it was started again only when that is more than once", () => {
  assert.equal(startedAgain(over), "and was started again (3 times in the last 24 hours).");
  assert.equal(startedAgain({ ...over, times: 1200 }), "and was started again (1,200 times in the last 24 hours).");
  assert.equal(startedAgain({ ...over, times: 1 }), "and was started again.");
});

test("offers more memory only below the most there is", () => {
  assert.equal(canHaveMore({ ...over, limit_mb: 65_535 }), true);
  assert.equal(canHaveMore({ ...over, limit_mb: 65_536 }), false);
});

const deployment: Deployment = {
  id: "dep_1",
  branch: "main",
  status: "ready",
  production: false,
  url: "https://shop.weft.test",
  created_at: 1,
  app: { state: "running", server: "srv_a", over_memory: over },
};

test("says nothing of a removed deployment, unless production serves it, nor of an app that kept to its memory", () => {
  assert.equal(overMemoryOf({}, deployment), over);
  assert.equal(overMemoryOf({}, { ...deployment, removed_at: 2 }), undefined);
  assert.equal(overMemoryOf({}, { ...deployment, removed_at: 2, production: true }), over);
  assert.equal(overMemoryOf({}, { ...deployment, app: { state: "running", server: "srv_a" } }), undefined);
  assert.equal(overMemoryOf({}, { ...deployment, app: undefined }), undefined);
});

test("says nothing for a project that is taken down", () => {
  const taken_down = {
    project: "shop",
    team: "acme",
    reason: "Phishing",
    by: "operator" as const,
    at: 2,
    said: "Taken down.",
  };
  assert.equal(overMemoryOf({ taken_down }, { ...deployment, production: true }), undefined);
});
