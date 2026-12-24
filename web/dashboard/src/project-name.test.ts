import assert from "node:assert/strict";
import { test } from "node:test";

import { futureHost, isProjectName, slugifyRepo } from "./project-name.ts";

test("slugifyRepo takes the repository leaf and keeps a valid project name", () => {
  assert.equal(slugifyRepo("acme/web-app"), "web-app");
  assert.equal(slugifyRepo("acme/Web_App"), "web-app");
  assert.equal(slugifyRepo("notes"), "notes");
  assert.equal(slugifyRepo("acme/My Cool App!!"), "my-cool-app");
});

test("isProjectName takes what the API would name a project, and nothing else", () => {
  for (const name of ["a", "shop", "web-app-2", "a".repeat(30)]) assert.ok(isProjectName(name), name);
  for (const name of ["", "2fast", "-a", "a-", "a--b", "Shop", "a b", "a\nb", "é", "a".repeat(31)]) {
    assert.ok(!isProjectName(name), name);
  }
});

test("futureHost is empty until a name is typed, then shows the free-host pattern", () => {
  assert.equal(futureHost("", "apps.example.com"), undefined);
  assert.equal(futureHost("  ", "apps.example.com"), undefined);
  assert.equal(futureHost("journal", "apps.example.com"), "journal-…….apps.example.com");
});

test("futureHost guesses no domain where the control plane has not said its own", () => {
  assert.equal(futureHost("journal", undefined), undefined);
});
