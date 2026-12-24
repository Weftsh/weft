import assert from "node:assert/strict";
import { test } from "node:test";

import type { Deployment } from "@weft/sdk";

import { isRemoved, removedBy } from "./removed.ts";

const deployment: Deployment = {
  id: "rev_1",
  branch: "login",
  status: "ready",
  production: false,
  url: "https://login--shop.preview.weft.sh",
  created_at: 0,
};

test("a deployment is removed with its preview, unless production serves it", () => {
  assert.equal(isRemoved(deployment), false);
  assert.equal(isRemoved({ ...deployment, removed_at: 9, removed_by: "ada" }), true);
  assert.equal(isRemoved({ ...deployment, removed_at: 9, removed_by: "ada", production: true }), false);
});

test("its line says who removed it, and why where nobody did", () => {
  assert.equal(removedBy("ada"), "Removed by ada");
  assert.equal(removedBy("github"), "Removed: its branch was deleted");
  assert.equal(removedBy(undefined), "Removed by someone");
});
