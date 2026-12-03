import assert from "node:assert/strict";
import { test } from "node:test";

import { describeGrantee } from "./grantees.ts";

test("says who each name in a policy lets in, in words", () => {
  assert.equal(describeGrantee("team-members"), "Your team's members");
  assert.equal(describeGrantee("org:acme"), "Everyone in the GitHub organisation acme");
  assert.equal(describeGrantee("team:acme/design"), "The GitHub team acme/design");
  assert.equal(describeGrantee("user:octocat"), "The GitHub user octocat");
  assert.equal(describeGrantee("share-links"), "Anyone with a share link");
});

test("shows a name it does not know as the API wrote it", () => {
  assert.equal(describeGrantee("robots"), "robots");
  assert.equal(describeGrantee("gpu:big"), "gpu:big");
});
