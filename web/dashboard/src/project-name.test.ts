import assert from "node:assert/strict";
import { test } from "node:test";

import { isProjectName } from "./project-name.ts";

test("isProjectName takes what the API would name a project, and nothing else", () => {
  for (const name of ["a", "shop", "web-app-2", "a".repeat(30)]) assert.ok(isProjectName(name), name);
  for (const name of ["", "2fast", "-a", "a-", "a--b", "Shop", "a b", "a\nb", "é", "a".repeat(31)]) {
    assert.ok(!isProjectName(name), name);
  }
});
