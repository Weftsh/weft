import assert from "node:assert/strict";
import { test } from "node:test";

import { signInUrl } from "./auth.ts";

test("signs in and comes back to the page it started on, and only to a page of this control plane", () => {
  assert.equal(signInUrl("/project/?name=shop"), "/v1/auth/github?next=%2Fproject%2F%3Fname%3Dshop");
  assert.equal(signInUrl(), "/v1/auth/github?next=%2F");
  assert.equal(signInUrl("https://evil.example/"), "/v1/auth/github?next=%2F");
  assert.equal(signInUrl("//evil.example/"), "/v1/auth/github?next=%2F");
});
